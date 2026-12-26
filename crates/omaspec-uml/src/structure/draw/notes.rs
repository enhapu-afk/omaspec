//! Sizing, placing, tailing, and painting notes in structure diagrams.

use super::super::skin::Skin;
use super::super::{Shape, Side};
use super::paint::{ELLIPSE_REACH, SLANT, TAB_CLEAR, drawn_tab, figure_top, fold_of, header_width};
use super::rows::{Place, text_area};
use super::{
    DEPTH, NOTE_PAD, Names, PAD_X, PAD_Y, Placed, PlacedEdge, PlacedNote, RULE, Row, Scene,
    has_room, is_flat,
};
use crate::color::Paint;
use crate::graph::{self, Rect};
use crate::svg::{Canvas, Layer, Stroke};
use crate::text::Block;

pub(super) struct Draft {
    pub(super) target: usize,
    /// The row of its element's member it is about, where it is about one,
    /// among the members' rows.
    pub(super) row: Option<usize>,
    pub(super) side: Side,
    pub(super) w: f32,
    pub(super) h: f32,
    pub(super) text: Block,
    pub(super) line: usize,
    pub(super) colors: Option<graph::open::NoteColors>,
}

pub(super) fn note_size(text: &Block) -> (f32, f32) {
    (
        (text.width + NOTE_PAD * 2.0 + 4.0).max(18.0),
        (text.height + NOTE_PAD * 2.0).max(18.0),
    )
}

/// Where a note's dashed line to its member leaves it: the middle of the
/// side that faces its element.
pub(super) fn note_side(x: f32, y: f32, w: f32, h: f32, side: Side) -> (f32, f32) {
    match side {
        Side::Right => (x, y + h / 2.0),
        Side::Left => (x + w, y + h / 2.0),
        Side::Top => (x + w / 2.0, y + h),
        Side::Bottom => (x + w / 2.0, y),
    }
}

/// Where the dashed line of a note on `side` ends at the member in `row`
/// of `node`: beside the end of its words, or of their start for a note
/// on the left; at their middle from above or below.
pub(super) fn member_end(node: &Placed, member: usize, side: Side) -> Option<(f32, f32)> {
    let (area, place) = text_area(node);
    let rows = &node.item.rows;
    let row = node.item.body + member;
    let words = rows.get(row)?;
    let pad_y = if node.item.shape == Shape::Note {
        NOTE_PAD
    } else {
        PAD_Y
    };
    let extra = if node.item.body < rows.len() {
        RULE
    } else {
        0.0
    };
    let content = rows.iter().map(Row::height).sum::<f32>() + extra;
    let mut y = match place {
        Place::Top => area.y + pad_y,
        Place::Center => area.y + (area.h - content) / 2.0,
    };
    y += rows[..row].iter().map(Row::height).sum::<f32>();
    if row >= node.item.body {
        y += extra;
    }
    let y = y + words.height() / 2.0;
    let (start, end) = (area.x + PAD_X, area.x + PAD_X + words.width());
    Some(match side {
        Side::Right => (end + 2.0, y),
        Side::Left => (start - 2.0, y),
        Side::Top | Side::Bottom => ((start + end) / 2.0, y),
    })
}

/// `rows` are the placed elements, for a note on a member to find its row.
/// `top`: how high the notes beside a box may reach, the top of its
/// highest box where a container's head lies above it.
/// `around` are the lines of the whole layout, which the notes keep off.
pub(super) fn place_notes(
    drafts: &mut [Draft],
    (rects, top): (&[Rect], f32),
    rows: &[&Placed],
    edges: &[PlacedEdge],
    around: &crate::graph::open::Around,
) -> Vec<PlacedNote> {
    let mut groups: Vec<(usize, Side, Vec<usize>)> = Vec::new();
    for (index, note) in drafts.iter().enumerate() {
        if let Some(group) = groups
            .iter_mut()
            .find(|group| group.0 == note.target && group.1 == note.side)
        {
            group.2.push(index);
        } else {
            groups.push((note.target, note.side, vec![index]));
        }
    }
    // The lines of the whole layout as drawn, their corners curved.
    let drawn: Vec<Vec<(f32, f32)>> = around
        .lines
        .iter()
        .map(|line| crate::curve::flatten(line, crate::curve::RADIUS))
        .collect();
    let mut placed = Vec::with_capacity(drafts.len());
    for (target, side, indices) in groups {
        let Some(rect) = rects.get(target) else {
            continue;
        };
        let sizes: Vec<(f32, f32)> = indices
            .iter()
            .map(|&i| (drafts[i].w, drafts[i].h))
            .collect();
        let spots = crate::sheet::beside(*rect, side, &sizes, top);
        for (nth, (index, (x, y))) in indices.into_iter().zip(spots).enumerate() {
            let note = &mut drafts[index];
            // A note on a member leads to its row with a dashed line.
            let tether = note
                .row
                .and_then(|row| member_end(rows.get(target)?, row, side))
                .map(|end| (note_side(x, y, note.w, note.h, side), end));
            placed.push(PlacedNote {
                x,
                y,
                w: note.w,
                h: note.h,
                target,
                side,
                nth,
                text: std::mem::replace(&mut note.text, Block::empty()),
                tether,
                on: None,
                line: note.line,
                colors: note.colors,
            });
            nudge(placed.last_mut().expect("just pushed"), side, edges);
            // Off the lines as drawn and the boxes, along its side.
            let (last, before) = placed.split_last_mut().expect("just pushed");
            let sheet = Rect {
                x: last.x,
                y: last.y,
                w: last.w,
                h: last.h,
            };
            let clear = |at: Rect| {
                let near = Rect {
                    x: at.x - LINE_CLEAR,
                    y: at.y - LINE_CLEAR,
                    w: at.w + 2.0 * LINE_CLEAR,
                    h: at.h + 2.0 * LINE_CLEAR,
                };
                !drawn.iter().any(|line| {
                    line.windows(2)
                        .any(|w| crate::sheet::crosses(w[0], w[1], near))
                }) && !rects
                    .iter()
                    .chain(around.boxes)
                    .any(|r| crate::sheet::overlap(*r, at))
                    && !around.labels.iter().any(|r| crate::sheet::overlap(*r, at))
                    && !before.iter().any(|other| {
                        // As far apart as the notes of one side stand.
                        let other = Rect {
                            x: other.x - crate::sheet::APART,
                            y: other.y - crate::sheet::APART,
                            w: other.w + 2.0 * crate::sheet::APART,
                            h: other.h + 2.0 * crate::sheet::APART,
                        };
                        crate::sheet::overlap(other, at)
                    })
            };
            // Inside the frame it stands in where it can be, else past it.
            let inside = crate::sheet::shifted(sheet, side, |at| clear(at) && around.holds(at));
            let moved = match clear(inside) && around.holds(inside) {
                true => inside,
                false => crate::sheet::shifted(sheet, side, clear),
            };
            (last.x, last.y) = (moved.x, moved.y);
            // A note on a member leads to its row from where it stands now.
            if let Some((from, _)) = &mut last.tether {
                *from = note_side(last.x, last.y, last.w, last.h, side);
            }
        }
    }
    placed
}

/// How far a note keeps off a line along its edge.
pub(super) const LINE_CLEAR: f32 = 3.0;

/// Steps a note off an edge label, away from its element.
pub(super) fn nudge(note: &mut PlacedNote, side: Side, edges: &[PlacedEdge]) {
    for _ in 0..4 {
        let text = (
            note.x + NOTE_PAD,
            note.y + NOTE_PAD,
            note.text.width,
            note.text.height,
        );
        let hit = edges
            .iter()
            .any(|edge| has_room(&edge.label) && overlap(text, label_box(edge)));
        if !hit {
            break;
        }
        match side {
            Side::Left => note.x -= 8.0,
            Side::Right => note.x += 8.0,
            Side::Top => note.y -= 8.0,
            Side::Bottom => note.y += 8.0,
        }
    }
}

pub(super) fn overlap(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
    let (x, y, w, h) = a;
    let (ox, oy, ow, oh) = b;
    x < ox + ow && ox < x + w && y < oy + oh && oy < y + h
}

pub(super) fn label_box(edge: &PlacedEdge) -> (f32, f32, f32, f32) {
    (
        edge.label_at.0,
        edge.label_at.1,
        edge.label.width,
        edge.label.height,
    )
}

/// A sheet with its corner folded, its `tail` out of its outline where it
/// is a note that points at its box.
pub(super) fn sheet(
    canvas: &mut Canvas,
    rect: Rect,
    fill: Paint,
    stroke: Stroke,
    tail: Option<&crate::sheet::Tail>,
) {
    let fold = fold_of(rect);
    canvas.path(
        Layer::Frames,
        &crate::sheet::outline(rect, fold, tail),
        crate::sheet::reach(rect, tail),
        fill,
        Some(stroke),
    );
    canvas.path(
        Layer::Frames,
        &crate::sheet::corner(rect, fold),
        (rect.x, rect.y, rect.x + rect.w, rect.y + rect.h),
        fill,
        Some(stroke),
    );
}

/// The tail of `note` toward the box it is about, as PlantUML draws one.
/// A note on a member has its dashed line to the member's row, a note on
/// a line stands on that line: neither has a tail.
/// The lines drawn in the whole diagram and their words, which a note's
/// tail keeps off: those that come into a container from outside too. A
/// hidden one is in no tail's way.
pub(super) struct Ways<'a> {
    lines: Vec<&'a [(f32, f32)]>,
    labels: Vec<Rect>,
}

impl<'a> Ways<'a> {
    pub(super) fn of(scene: &'a Scene) -> Ways<'a> {
        let wires: Vec<&PlacedEdge> = scene
            .every_wire()
            .into_iter()
            .filter(|edge| !edge.look.hidden)
            .collect();
        Ways {
            lines: wires.iter().map(|edge| edge.points.as_slice()).collect(),
            labels: wires
                .iter()
                .filter(|edge| has_room(&edge.label))
                .map(|edge| Rect {
                    x: edge.label_at.0,
                    y: edge.label_at.1,
                    w: edge.label.width,
                    h: edge.label.height,
                })
                .collect(),
        }
    }
}

pub(super) fn note_tail(
    scene: &Scene,
    note: &PlacedNote,
    ways: &Ways,
) -> Option<crate::sheet::Tail> {
    if note.tether.is_some() || note.on.is_some() {
        return None;
    }
    let node = scene.nodes.get(note.target)?;
    let rect = note_rect(note);
    let target = note_target(scene, note)?;
    // A use case's ellipse is met where the note faces it, not in the
    // middle of a side, where its lines meet it: near the middle as on a
    // box with straight sides, then on its outline.
    let ellipse = node.item.shape == Shape::UseCase && !node.item.composite;
    let tail = match ellipse {
        true => {
            let (cx, cy) = (target.x + target.w / 2.0, target.y + target.h / 2.0);
            let inner = Rect {
                x: cx - target.w * ELLIPSE_REACH,
                y: cy - target.h * ELLIPSE_REACH,
                w: target.w * 2.0 * ELLIPSE_REACH,
                h: target.h * 2.0 * ELLIPSE_REACH,
            };
            crate::sheet::tail(rect, fold_of(rect), inner, true)
                .map(|tail| crate::sheet::onto_outline(tail, target))
        }
        false => crate::sheet::tail(rect, fold_of(rect), target, is_flat(node.item.shape)),
    };
    tail.filter(|tail| {
        tail.clear(
            rect,
            ways.lines.iter().copied(),
            ways.labels.iter().copied(),
        )
    })
}

/// The sheet of `note`.
pub(super) fn note_rect(note: &PlacedNote) -> Rect {
    Rect {
        x: note.x,
        y: note.y,
        w: note.w,
        h: note.h,
    }
}

/// What a note's tail or its dashed line points at.
pub(super) fn note_target(scene: &Scene, note: &PlacedNote) -> Option<Rect> {
    let node = scene.nodes.get(note.target)?;
    // What the tail points at: the figure of an actor (its arms), not
    // its name, from below the name under it; a circle with its name,
    // which stands between the two or beyond.
    Some(match node.item.shape {
        // From above or below, the whole of it: its stereotypes over the
        // figure, its name under it.
        Shape::Actor if matches!(note.side, Side::Bottom | Side::Top) => node.rect,
        // From above, a package's tab where the note stands over it, else
        // the top of its body beside the tab: the band beside the tab is
        // open.
        Shape::Package | Shape::Folder if note.side == Side::Top => {
            let tab = drawn_tab(node);
            let middle = note.x + note.w / 2.0;
            // Clear of the tab's corner, which its slanting foot takes
            // the most of.
            match middle <= tab.x + tab.w + (TAB_CLEAR - SLANT).max(0.0) {
                true => tab,
                false => Rect {
                    x: tab.x + tab.w,
                    y: node.rect.y + tab.h,
                    w: node.rect.w - tab.w,
                    h: node.rect.h - tab.h,
                },
            }
        }
        Shape::Actor => {
            let (arms, fig_h) = node.item.actor_style.figure_span();
            Rect {
                x: node.rect.x + (node.rect.w - arms) / 2.0,
                y: figure_top(node),
                w: arms,
                h: fig_h.min(node.rect.h),
            }
        }
        // The circle itself: its words stand over it and under it.
        Shape::Lollipop => node.rect,
        _ => node.rect,
    })
}

/// The part of each of `scene`'s notes, at `path` in the tree: a part of
/// its own by its element's ([`crate::svg::note_part`]).
pub(super) fn note_parts(scene: &Scene, path: &[usize], names: &Names) -> Vec<String> {
    scene.note_parts(path, |_, at| names.node(at), |slot| names.edge(path, slot))
}

/// Each note's part with the part of the element it lies inside, into
/// `out`.
pub(super) fn notes_inside(scene: &Scene, names: &Names, out: &mut Vec<(String, String)>) {
    let part = |_: &Placed, at: &[usize]| Some(names.node(at));
    let edge = |at: &[usize], slot: usize| names.edge(at, slot);
    scene.notes_inside((&mut Vec::new(), None), &part, &edge, out);
}

/// Each note, in a part of its own; `path` is where `scene` is in the
/// tree.
pub(super) fn paint_notes(
    canvas: &mut Canvas,
    skin: &Skin,
    scene: &Scene,
    (path, names): (&mut Vec<usize>, &Names),
    ways: &Ways,
) {
    for (note, part) in scene.notes.iter().zip(note_parts(scene, path, names)) {
        if on_hidden(scene, note) {
            continue;
        }
        let (fill, gradient, border) = match note.colors {
            Some(own) => (own.fill, own.gradient, own.border),
            None => (skin.note.fill, skin.note.gradient, skin.note.border),
        };
        let tail = note_tail(scene, note, ways);
        // Without a tail, a dashed line to its box.
        let tie = note.tether.or_else(|| {
            let target =
                note_target(scene, note).filter(|_| tail.is_none() && note.on.is_none())?;
            let (from, to) = crate::sheet::tie(
                note_rect(note),
                target,
                ways.lines.iter().copied(),
                &ways.labels,
            )?;
            // On to what is drawn: a use case's outline, a node's front
            // face.
            let shape = scene.nodes.get(note.target).map(|node| node.item.shape);
            Some(match shape {
                Some(Shape::UseCase) => (from, crate::sheet::onto_ellipse(from, target)),
                // From below, under its name, as wide as the name is.
                Some(Shape::Actor) if note.side == Side::Bottom => {
                    let node = &scene.nodes[note.target];
                    let half = header_width(node) / 2.0;
                    let middle = target.x + target.w / 2.0;
                    let x = from.0.clamp(middle - half, middle + half);
                    (from, (x, target.y + target.h))
                }
                Some(Shape::Node) => {
                    let face = Rect {
                        y: target.y + DEPTH,
                        w: target.w - DEPTH,
                        h: target.h - DEPTH,
                        ..target
                    };
                    (
                        from,
                        (
                            from.0.clamp(face.x, face.x + face.w),
                            from.1.clamp(face.y, face.y + face.h),
                        ),
                    )
                }
                _ => (from, to),
            })
        });
        canvas.part_at(&part, Some(note.line), |canvas| {
            if let Some((from, to)) = tie {
                let line = Stroke::new(border, skin.note.thickness).dashed(4.0, 3.0);
                canvas.line(Layer::Front, from, to, line);
            }
            let span = (note.x, note.y, note.w, note.h);
            canvas.gradient_over(gradient, span, |canvas| {
                sheet(
                    canvas,
                    Rect {
                        x: note.x,
                        y: note.y,
                        w: note.w,
                        h: note.h,
                    },
                    fill,
                    Stroke::new(border, skin.note.thickness),
                    tail.as_ref(),
                );
            });
        });
    }
    for (index, node) in scene.nodes.iter().enumerate() {
        path.push(index);
        paint_notes(canvas, skin, &node.children, (path, names), ways);
        path.pop();
    }
}

/// Whether `note` is on a box hidden with `hide`: it keeps its place, as
/// the box does, and is not drawn.
pub(super) fn on_hidden(scene: &Scene, note: &PlacedNote) -> bool {
    scene
        .nodes
        .get(note.target)
        .is_some_and(|node| node.item.hidden)
}
