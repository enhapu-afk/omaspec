//! Painting structure edges, labels, arrowheads, and multiplicities.

use super::super::Head;
use super::super::skin::Skin;
use super::notes::{note_parts, on_hidden};
use super::{
    Dress, HEAD_HALF, HEAD_LENGTH, MARK_LENGTH, NOTCH, NOTE_PAD, Names, PlacedEdge, Scene,
    link_note, marks, qualifier,
};
use crate::color::Color;
use crate::graph::Rect;
use crate::map::{self, HeadFill};
use crate::svg::{Align, Canvas, Layer, Stroke};
use crate::text::Block;

/// Each line in its part (docs/adr/0037), which its words and its heads
/// are drawn in too; `path` is where `scene` is in the tree.
pub(super) fn paint_edges(
    canvas: &mut Canvas,
    skin: &Skin,
    scene: &Scene,
    (path, names): (&mut Vec<usize>, &Names),
) {
    let curve = skin.curve;
    for (slot, edge) in scene.edges.iter().enumerate() {
        if edge.points.len() < 2 || edge.look.hidden {
            continue;
        }
        canvas.part_at(&names.edge(path, slot), Some(edge.look.line), |canvas| {
            let line = shortened(&edge.points, (edge.look.from_head, edge.look.to_head));
            canvas.curve(Layer::Lines, &line, curve, edge.look.stroke);
            marks::paint_extra_colors(canvas, &line, curve, edge.look.stroke, &edge.look.colors);
            if let Some(middle) = edge.look.middle {
                marks::paint_middle(canvas, skin, &edge.points, middle, edge.look.stroke);
            }
            for (placed, block) in edge.look.qualified.iter().zip(&edge.look.qualifiers) {
                if let Some(placed) = placed {
                    qualifier::paint(canvas, placed, block);
                }
            }
        });
    }
    for (index, node) in scene.nodes.iter().enumerate() {
        path.push(index);
        paint_edges(canvas, skin, &node.children, (path, names));
        path.pop();
    }
}

/// Each line's words and each note's in a part of their own.
/// `containers` are those of the whole diagram, whose borders the
/// multiplicities keep off; `path` is where `scene` is in the tree.
pub(super) fn paint_labels(
    canvas: &mut Canvas,
    scene: &Scene,
    containers: &[Rect],
    (path, names): (&mut Vec<usize>, &Names),
) {
    for (slot, edge) in scene.edges.iter().enumerate() {
        let words = names.edge(path, slot);
        canvas.part_at(&words, Some(edge.look.line), |canvas| {
            match &edge.look.note {
                Some(note) => link_note::paint(canvas, note, edge.label_at),
                None => canvas.text(Layer::Front, &edge.label, edge.label_at, Align::Left),
            }
        });
        // Each multiplicity a part of its own, by its end: it travels
        // with that end, not with the words in the middle.
        for (card, at, at_start) in ends_cards(edge, containers) {
            canvas.part_at(
                &names.card(path, slot, at_start),
                Some(edge.look.line),
                |canvas| {
                    canvas.text(Layer::Front, card, at, Align::Left);
                },
            );
        }
    }
    for (note, part) in scene.notes.iter().zip(note_parts(scene, path, names)) {
        if on_hidden(scene, note) {
            continue;
        }
        canvas.part_at(&part, Some(note.line), |canvas| {
            canvas.text(
                Layer::Front,
                &note.text,
                (note.x + NOTE_PAD, note.y + NOTE_PAD),
                Align::Left,
            );
        });
    }
    for (index, node) in scene.nodes.iter().enumerate() {
        path.push(index);
        paint_labels(canvas, &node.children, containers, (path, names));
        path.pop();
    }
}

/// Each line's heads, in its part; `path` is where `scene` is in the tree.
pub(super) fn paint_heads(
    canvas: &mut Canvas,
    skin: &Skin,
    scene: &Scene,
    (path, names): (&mut Vec<usize>, &Names),
) {
    for (slot, edge) in scene.edges.iter().enumerate() {
        if edge.points.len() < 2 {
            continue;
        }
        let last = edge.points.len() - 1;
        let fit = fit(&edge.points, (edge.look.from_head, edge.look.to_head));
        canvas.part_at(&names.edge(path, slot), Some(edge.look.line), |canvas| {
            let look = (edge.look.stroke, edge.look.own_color);
            draw_head(
                canvas,
                skin,
                (edge.points[0], edge.points[1]),
                (edge.look.from_head, fit),
                look,
            );
            draw_head(
                canvas,
                skin,
                (edge.points[last], edge.points[last - 1]),
                (edge.look.to_head, fit),
                look,
            );
        });
    }
    for (index, node) in scene.nodes.iter().enumerate() {
        path.push(index);
        paint_heads(canvas, skin, &node.children, (path, names));
        path.pop();
    }
}

pub(super) fn shortened(points: &[(f32, f32)], (from, to): (Head, Head)) -> Vec<(f32, f32)> {
    let fit = fit(points, (from, to));
    let mut line = points.to_vec();
    pull(&mut line, true, reach(from) * fit);
    pull(&mut line, false, reach(to) * fit);
    line
}

/// How much smaller the marks at both ends of `points` are drawn, where
/// the line is too short for both: they would lie on each other.
pub(super) fn fit(points: &[(f32, f32)], (from, to): (Head, Head)) -> f32 {
    let need = head_span(from) + head_span(to);
    let length: f32 = points
        .windows(2)
        .map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt())
        .sum();
    if need > 0.0 && length < need + 4.0 {
        ((length - 4.0).max(0.0) / need).clamp(0.4, 1.0)
    } else {
        1.0
    }
}

/// How far back from its end a line stops for `head`: into an
/// arrowhead's notch, as PlantUML draws it, so a wide line meets it; at
/// another mark's back.
pub(super) fn reach(head: Head) -> f32 {
    match head {
        Head::Arrow => HEAD_LENGTH * NOTCH,
        _ => head_span(head),
    }
}

pub(super) fn pull(points: &mut [(f32, f32)], at_start: bool, amount: f32) {
    if amount <= 0.0 || points.len() < 2 {
        return;
    }
    let (tip_i, from_i) = if at_start {
        (0, 1)
    } else {
        (points.len() - 1, points.len() - 2)
    };
    let tip = points[tip_i];
    let from = points[from_i];
    let (vx, vy) = (tip.0 - from.0, tip.1 - from.1);
    let len = (vx * vx + vy * vy).sqrt();
    if len < 0.5 {
        return;
    }
    let scale = (amount / len).min(0.8);
    points[tip_i] = (tip.0 - vx * scale, tip.1 - vy * scale);
}

/// How far a head reaches along its line. A wide line's head keeps its
/// size, drawn in the line's width, as PlantUML draws it.
pub(super) fn head_span(head: Head) -> f32 {
    match head {
        Head::None => 0.0,
        Head::Arrow => HEAD_LENGTH,
        Head::Triangle | Head::Diamond | Head::DiamondFilled => MARK_LENGTH,
        // Half a square that stands on the border; a cross and a crow's
        // foot as far as their middle; a circle and a caret whole.
        Head::Square => 5.0,
        Head::Cross | Head::Crowfoot | Head::ExactlyOne | Head::OneOrMany => 8.0,
        Head::CirclePlus | Head::ZeroOrOne | Head::ZeroOrMany => 16.0,
        Head::Caret => 18.0,
        Head::Wedge => 8.0,
        // A circle against the box, and its arc around it.
        Head::Ball => 2.0 * BALL,
        Head::Dot => 2.0 * DOT,
        Head::Socket => BALL + SOCKET,
    }
}

/// The radius of the circle a line ends in (`--0`), of a filled ArchiMate
/// assignment dot (`@--`), and of the arc around an interface (`--(0`), as
/// PlantUML draws them.
pub(super) const BALL: f32 = 6.0;
pub(super) const DOT: f32 = 4.5;
pub(super) const SOCKET: f32 = 10.0;

/// How wide a mark at a line's end stands across it, where lines beside
/// it keep that apart: a circle, and the arc around it.
pub(super) fn mark_width(head: Head) -> f32 {
    match head {
        Head::Ball => 2.0 * BALL,
        Head::Dot => 2.0 * DOT,
        Head::Socket => 2.0 * SOCKET * std::f32::consts::FRAC_1_SQRT_2,
        _ => 0.0,
    }
}

pub(super) fn draw_head(
    canvas: &mut Canvas,
    skin: &Skin,
    (tip, from): ((f32, f32), (f32, f32)),
    (head, fit): (Head, f32),
    (stroke, own_color): (Stroke, bool),
) {
    // A line in the diagram's arrow color takes the heads' own, where one
    // is set; one of its own color keeps that in its head.
    let stroke = match head_color(skin, own_color) {
        Some(color) => Stroke { color, ..stroke },
        None => stroke,
    };
    // Drawn in the line's width, as PlantUML draws it; a pen's strokes
    // that wide would blot a head out, so a sketch keeps them thin.
    let solid = Stroke {
        dash: None,
        width: if skin.sketch {
            stroke.width.min(1.5)
        } else {
            stroke.width
        },
        ..stroke
    };
    for shape in head_shape(tip, from, (head, fit), skin.strict) {
        if !shape.closed {
            canvas.polyline(Layer::Lines, &shape.points, solid);
            continue;
        }
        match shape.fill {
            HeadFill::Ink => {
                canvas.polygon(Layer::Lines, &shape.points, Some(stroke.color), Some(solid));
            }
            // An empty mark hides the line under it in the page's color,
            // a gradient's as it runs there.
            HeadFill::Paper => {
                let paper = Some(skin.background.unwrap_or(Color::WHITE));
                canvas.paper(|canvas| {
                    canvas.polygon(Layer::Lines, &shape.points, paper, Some(solid));
                });
            }
            HeadFill::None => canvas.polygon(Layer::Lines, &shape.points, None, Some(solid)),
        }
    }
}

/// The mark `head` at `tip`, on a line coming from `from`, in the parts it
/// is drawn in; `strict` draws an arrowhead as two strokes.
pub(super) fn head_shape(
    tip: (f32, f32),
    from: (f32, f32),
    (head, fit): (Head, f32),
    strict: bool,
) -> Vec<map::Head> {
    if head == Head::None {
        return Vec::new();
    }
    let (vx, vy) = (tip.0 - from.0, tip.1 - from.1);
    let len = (vx * vx + vy * vy).sqrt();
    if len < 0.01 {
        return Vec::new();
    }
    let (ux, uy) = (vx / len, vy / len);
    if let Some(parts) = mark_shape(tip, (ux, uy), head, fit) {
        return parts;
    }
    let length = head_span(head) * fit;
    let half = fit
        * match head {
            Head::Triangle => 7.0,
            Head::Diamond | Head::DiamondFilled => 6.0,
            Head::Wedge => 3.0,
            _ => HEAD_HALF,
        };
    let side = (-uy * half, ux * half);
    let base = (tip.0 - ux * length, tip.1 - uy * length);
    let mid = (tip.0 - ux * length / 2.0, tip.1 - uy * length / 2.0);
    let (left, right) = if matches!(head, Head::Diamond | Head::DiamondFilled) {
        (
            (mid.0 + side.0, mid.1 + side.1),
            (mid.0 - side.0, mid.1 - side.1),
        )
    } else {
        (
            (base.0 + side.0, base.1 + side.1),
            (base.0 - side.0, base.1 - side.1),
        )
    };
    let (points, closed, fill) = match head {
        Head::Arrow if strict => (vec![left, tip, right], false, HeadFill::None),
        Head::Arrow => {
            let inset = (tip.0 - ux * length * NOTCH, tip.1 - uy * length * NOTCH);
            (vec![left, tip, right, inset], true, HeadFill::Ink)
        }
        Head::Triangle => (vec![left, tip, right], true, HeadFill::None),
        Head::Wedge => (vec![left, tip, right], true, HeadFill::Ink),
        Head::Diamond => (vec![tip, left, base, right], true, HeadFill::Paper),
        Head::DiamondFilled => (vec![tip, left, base, right], true, HeadFill::Ink),
        _ => return Vec::new(),
    };
    vec![map::Head {
        points,
        closed,
        fill,
        color: None,
    }]
}

/// PlantUML's other marks at a line's end `tip`, the line arriving along
/// `(ux, uy)`, as it draws them: a square on the border, a cross, a
/// crow's foot, a circle with a cross in it, a caret, an empty circle
/// alone or in its arc. None for an arrowhead, a triangle, a wedge or a
/// diamond.
pub(super) fn mark_shape(
    tip: (f32, f32),
    (ux, uy): (f32, f32),
    head: Head,
    fit: f32,
) -> Option<Vec<map::Head>> {
    // Out of the box along the line (`t`), and across it (`s`).
    let at = |t: f32, s: f32| {
        let (t, s) = (t * fit, s * fit);
        (tip.0 - ux * t - uy * s, tip.1 - uy * t + ux * s)
    };
    let part = |points: Vec<(f32, f32)>, closed: bool, fill: HeadFill| map::Head {
        points,
        closed,
        fill,
        color: None,
    };
    let open = |points| part(points, false, HeadFill::None);
    Some(match head {
        Head::Square => vec![part(
            vec![at(-5.0, -5.0), at(-5.0, 5.0), at(5.0, 5.0), at(5.0, -5.0)],
            true,
            HeadFill::Paper,
        )],
        Head::Cross => vec![
            open(vec![at(5.0, -4.0), at(13.0, 4.0)]),
            open(vec![at(5.0, 4.0), at(13.0, -4.0)]),
        ],
        Head::Crowfoot => {
            let heel = at(8.0, 0.0);
            vec![
                open(vec![at(0.0, -8.0), heel, at(0.0, 8.0)]),
                open(vec![heel, at(0.0, 0.0)]),
            ]
        }
        Head::CirclePlus => {
            let round = (0..32)
                .map(|step| {
                    let angle = step as f32 * std::f32::consts::TAU / 32.0;
                    at(8.0 + 8.0 * angle.cos(), 8.0 * angle.sin())
                })
                .collect();
            vec![
                part(round, true, HeadFill::Paper),
                open(vec![at(0.0, 0.0), at(16.0, 0.0)]),
                open(vec![at(8.0, -8.0), at(8.0, 8.0)]),
            ]
        }
        Head::Caret => vec![part(
            vec![at(18.0, -6.0), at(0.0, 0.0), at(18.0, 6.0)],
            true,
            HeadFill::None,
        )],
        // A filled circle against the box (ArchiMate assignment `@--`).
        Head::Dot => {
            let round = (0..32)
                .map(|step| {
                    let angle = step as f32 * std::f32::consts::TAU / 32.0;
                    at(DOT + DOT * angle.cos(), DOT * angle.sin())
                })
                .collect();
            vec![part(round, true, HeadFill::Ink)]
        }
        // An empty circle against the box; in an arc that opens on it.
        Head::Ball | Head::Socket => {
            let round = (0..32)
                .map(|step| {
                    let angle = step as f32 * std::f32::consts::TAU / 32.0;
                    at(BALL + BALL * angle.cos(), BALL * angle.sin())
                })
                .collect();
            let mut parts = vec![part(round, true, HeadFill::Paper)];
            if head == Head::Socket {
                let quarter = std::f32::consts::FRAC_PI_4;
                let arc = (0..=8)
                    .map(|step| {
                        let angle = -quarter + step as f32 * quarter / 4.0;
                        at(BALL + SOCKET * angle.cos(), SOCKET * angle.sin())
                    })
                    .collect();
                parts.push(open(arc));
            }
            parts
        }
        Head::ExactlyOne | Head::OneOrMany | Head::ZeroOrOne | Head::ZeroOrMany => {
            return marks::ie_mark(tip, (ux, uy), head, fit);
        }
        _ => return None,
    })
}

/// The color of the heads of a line drawn so: the heads' own, where one
/// is set and the line has no color of its own (as in PlantUML, the same
/// as the arrows' or not); gray in `monochrome`, as the canvas paints it.
pub(super) fn head_color(skin: &Skin, own_color: bool) -> Option<Color> {
    let color = skin.arrow_head.filter(|_| !own_color)?;
    Some(if skin.monochrome { color.gray() } else { color })
}

/// How the line at `slot` of the container at `path` is drawn, with the
/// marks at both ends of `drawn`, its points as drawn.
pub(super) fn dress(
    scene: &Scene,
    (path, slot): (&[usize], usize),
    drawn: &[(f32, f32)],
    skin: &Skin,
    names: &Names,
) -> Dress {
    let mut here = scene;
    for &index in path {
        match here.nodes.get(index) {
            Some(node) => here = &node.children,
            None => break,
        }
    }
    let Some(edge) = here.edges.get(slot).filter(|_| drawn.len() >= 2) else {
        return Dress {
            words: [Some(names.edge(path, slot)), None, None],
            stroke: Stroke::new(Color::BLACK, 1.0),
            heads: Vec::new(),
        };
    };
    let last = drawn.len() - 1;
    let fit = fit(&edge.points, (edge.look.from_head, edge.look.to_head));
    let color = head_color(skin, edge.look.own_color);
    let heads = [
        head_shape(drawn[0], drawn[1], (edge.look.from_head, fit), skin.strict),
        head_shape(
            drawn[last],
            drawn[last - 1],
            (edge.look.to_head, fit),
            skin.strict,
        ),
    ]
    .map(|parts| parts.into_iter().map(|head| map::Head { color, ..head }));
    let words = names.edge(path, slot);
    let card =
        |card: &Block, at_start| (!card.is_empty()).then(|| names.card(path, slot, at_start));
    Dress {
        words: [
            Some(words.clone()),
            card(&edge.look.from_card, true),
            card(&edge.look.to_card, false),
        ],
        stroke: edge.look.stroke,
        heads: heads.into_iter().flatten().collect(),
    }
}

/// The boxes of the containers in `scene`, nested ones too.
pub(super) fn containers(scene: &Scene) -> Vec<Rect> {
    fn walk(scene: &Scene, out: &mut Vec<Rect>) {
        for node in &scene.nodes {
            if node.item.composite {
                out.push(node.rect);
            }
            walk(&node.children, out);
        }
    }
    let mut out = Vec::new();
    walk(scene, &mut out);
    out
}

/// The multiplicities at the ends of `edge`, where each goes, off the
/// borders of `containers`, and whether it stands at the line's start.
pub(super) fn ends_cards<'a>(
    edge: &'a PlacedEdge,
    containers: &'a [Rect],
) -> impl Iterator<Item = (&'a Block, (f32, f32), bool)> + 'a {
    [
        (&edge.look.from_card, true, edge.look.from_head),
        (&edge.look.to_card, false, edge.look.to_head),
    ]
    .into_iter()
    .filter(|(card, ..)| !card.is_empty() && edge.points.len() >= 2)
    .map(move |(card, at_start, head)| {
        let along = head_span(head);
        let stem = edge.look.stems[usize::from(!at_start)];
        // Beside a circle against the box, clear of it.
        let clear = mark_width(head) / 2.0;
        (
            card,
            card_at(
                &edge.points,
                (at_start, stem),
                card,
                (along, clear),
                containers,
            ),
            at_start,
        )
    })
}

/// Where the multiplicities at the ends of `edge` are.
pub(super) fn card_rects<'a>(
    edge: &'a PlacedEdge,
    containers: &'a [Rect],
) -> impl Iterator<Item = Rect> + 'a {
    ends_cards(edge, containers).map(|(block, (x, y), _)| Rect {
        x,
        y,
        w: block.width,
        h: block.height,
    })
}

/// The top left of a multiplicity beside the end of `points`, `along`
/// past the head there. Beside a level run it sits close below or above
/// it; beside an upright one it stands clear of it, or the line would
/// strike it through. Across the border of one of `containers` the border
/// would: it takes the other side then, or moves on along the line, up to
/// where it would stop anyway.
pub(super) fn card_at(
    points: &[(f32, f32)],
    (at_start, stem): (bool, bool),
    block: &Block,
    (along, clear): (f32, f32),
    containers: &[Rect],
) -> (f32, f32) {
    // From the end inward; the run there goes on through the points on
    // its straight, up to the first that turns.
    let inward: Vec<(f32, f32)> = match at_start {
        true => points.to_vec(),
        false => points.iter().rev().copied().collect(),
    };
    let (tip, inner) = (inward[0], inward[1]);
    let (vx, vy) = (inner.0 - tip.0, inner.1 - tip.1);
    let first_len = (vx * vx + vy * vy).sqrt().max(0.01);
    let (ux, uy) = (vx / first_len, vy / first_len);
    let (px, py) = (-uy, ux);
    let mut far = inner;
    let mut next = None;
    for &(x, y) in &inward[2..] {
        let (dx, dy) = (x - far.0, y - far.1);
        if (dx * px + dy * py).abs() < 0.5 && dx * ux + dy * uy > 0.0 {
            far = (x, y);
        } else {
            next = Some((x, y));
            break;
        }
    }
    let len = ((far.0 - tip.0).powi(2) + (far.1 - tip.1).powi(2))
        .sqrt()
        .max(0.01);
    // Beside a level run it lies along the line: past the head by half
    // its own width too, or the head would stand in its words.
    let needed = along + 8.0 + py.abs() * block.width / 2.0;
    let mut first = needed.min(len * 0.65).max(6.0);
    let off = py.abs() * (block.height * 0.15 + 3.0) + px.abs() * (block.width / 2.0 + 3.0) + clear;
    let at = |travel: f32, side: f32| {
        let cx = tip.0 + ux * travel + side * px * off;
        let cy = tip.1 + uy * travel + side * py * off;
        (cx - block.width / 2.0, cy - block.height / 2.0)
    };
    let across = |(x, y): (f32, f32)| {
        let card = Rect {
            x,
            y,
            w: block.width,
            h: block.height,
        };
        containers.iter().any(|&frame| on_border(frame, card))
    };
    // A loop's other end lies beside its first run, not along it: the
    // multiplicity stands outside the loop, where the loop's words are
    // not, over the run that leaves and under the one that arrives.
    let other = if at_start {
        points[points.len() - 1]
    } else {
        points[0]
    };
    let (ox, oy) = (other.0 - tip.0, other.1 - tip.1);
    let (ahead, beside) = (ox * ux + oy * uy, ox * px + oy * py);
    // A stem too short for its words that turns (a line at a member
    // leaves its row so): they stand on the side it turns away from, as
    // far along as they need, past the bend.
    let turn = next.map_or(0.0, |(nx, ny)| (nx - far.0) * px + (ny - far.1) * py);
    let side = if ahead.abs() < 1.0 && beside.abs() > 1.0 {
        -beside.signum()
    } else if stem && needed > first && turn.abs() > 1.0 {
        first = needed;
        -turn.signum()
    } else {
        1.0
    };
    let last = first.max(len * 0.65);
    (0..)
        .map(|step| first + step as f32 * 4.0)
        .take_while(|&travel| travel <= last)
        .flat_map(|travel| [at(travel, side), at(travel, -side)])
        .find(|&spot| !across(spot))
        .unwrap_or_else(|| at(first, side))
}

/// Whether `rect` lies across the border of `frame`: partly in it.
pub(super) fn on_border(frame: Rect, rect: Rect) -> bool {
    let meets = rect.x < frame.x + frame.w
        && frame.x < rect.x + rect.w
        && rect.y < frame.y + frame.h
        && frame.y < rect.y + rect.h;
    let inside = rect.x >= frame.x - 0.5
        && rect.y >= frame.y - 0.5
        && rect.x + rect.w <= frame.x + frame.w + 0.5
        && rect.y + rect.h <= frame.y + frame.h + 0.5;
    meets && !inside
}
