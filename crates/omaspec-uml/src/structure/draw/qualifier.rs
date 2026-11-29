//! A qualifier at a line's end (`Shop [customerId: long] --> Customer`):
//! a little box with its words on the border of the box the line meets,
//! the line ending on its outer side, as PlantUML draws it.

use super::Scene;
use crate::color::Paint;
use crate::graph::Rect;
use crate::svg::{Align, Canvas, Layer, Stroke};
use crate::text::Block;

/// The room around a qualifier's words, across and up and down.
const PAD: (f32, f32) = (2.0, 1.0);
/// How far past a qualifier a line runs on before it bends.
const RUN: f32 = 8.0;
/// The room a line's end without a qualifier keeps beside those on its
/// side.
pub(super) const BARE: f32 = 8.0;

/// A qualifier where it stands, in the colors of the box it is on.
#[derive(Debug, Clone)]
pub(super) struct Placed {
    pub rect: Rect,
    fill: Paint,
    border: Stroke,
}

/// The side of a box an end meets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

/// How wide and high the box of a qualifier with `block`, its words, is.
pub(super) fn size(block: &Block) -> (f32, f32) {
    (block.width + 2.0 * PAD.0, block.height + 2.0 * PAD.1)
}

/// Places the qualifiers of every line in `scene`, each line's end moved
/// onto the outer side of its qualifier; those on one side of a box stand
/// side by side, their lines' ends moved with them.
pub(super) fn fit(scene: &mut Scene) {
    let mut boxes = Vec::new();
    collect(scene, &mut boxes);
    let mut spots = Vec::new();
    find(scene, &boxes, &mut Vec::new(), &mut spots);
    spread(&mut spots);
    for spot in spots {
        apply(scene, spot);
    }
}

/// A box where it stands, and its colors.
type Boxed = (Rect, Paint, Stroke);

fn collect(scene: &Scene, out: &mut Vec<Boxed>) {
    for node in &scene.nodes {
        out.push((node.rect, node.item.fill, node.item.border));
        collect(&node.children, out);
    }
}

/// One qualifier to place: its line (by the path to its scene and its
/// place there), its end, the box it is on and the side, and its box,
/// first in the middle of the line's end.
struct Spot {
    path: Vec<usize>,
    edge: usize,
    end: usize,
    boxed: Boxed,
    side: Side,
    rect: Rect,
    /// How far along the side it moved from the line's end.
    shift: f32,
    /// A line's end without a qualifier, which only keeps out of the way
    /// of those on its side.
    bare: bool,
}

fn find(scene: &Scene, boxes: &[Boxed], path: &mut Vec<usize>, out: &mut Vec<Spot>) {
    for (index, edge) in scene.edges.iter().enumerate() {
        let n = edge.points.len();
        if n < 2 || edge.look.hidden {
            continue;
        }
        for end in [0, 1] {
            let block = &edge.look.qualifiers[end];
            let bare = block.is_empty();
            let (at, before) = if end == 0 { (0, 1) } else { (n - 1, n - 2) };
            let (p, q) = (edge.points[at], edge.points[before]);
            let Some((boxed, side)) = met(boxes, p, q) else {
                continue;
            };
            let rect = boxed.0;
            let (w, h) = match bare {
                true => (BARE, BARE),
                false => size(block),
            };
            let qualifier = match side {
                Side::Top => Rect {
                    x: p.0 - w / 2.0,
                    y: rect.y - h,
                    w,
                    h,
                },
                Side::Bottom => Rect {
                    x: p.0 - w / 2.0,
                    y: rect.y + rect.h,
                    w,
                    h,
                },
                Side::Left => Rect {
                    x: rect.x - w,
                    y: p.1 - h / 2.0,
                    w,
                    h,
                },
                Side::Right => Rect {
                    x: rect.x + rect.w,
                    y: p.1 - h / 2.0,
                    w,
                    h,
                },
            };
            out.push(Spot {
                path: path.clone(),
                edge: index,
                end,
                boxed,
                side,
                rect: qualifier,
                shift: 0.0,
                bare,
            });
        }
    }
    for (index, node) in scene.nodes.iter().enumerate() {
        path.push(index);
        find(&node.children, boxes, path, out);
        path.pop();
    }
}

/// Where a side runs: across for one at the top or bottom, down for one
/// left or right.
fn across(side: Side) -> bool {
    matches!(side, Side::Top | Side::Bottom)
}

/// The qualifiers on one side of a box that would overlap, or stand past
/// its side, stand side by side, in the order of their lines' ends, within
/// the side where they fit and about its middle where not, as PlantUML
/// widens a box for them.
fn spread(spots: &mut [Spot]) {
    let mut done = vec![false; spots.len()];
    for first in 0..spots.len() {
        if done[first] {
            continue;
        }
        let key = (spots[first].boxed.0, spots[first].side);
        let mut group: Vec<usize> = (first..spots.len())
            .filter(|&at| (spots[at].boxed.0, spots[at].side) == key)
            .collect();
        for &at in &group {
            done[at] = true;
        }
        if group.iter().all(|&at| spots[at].bare) {
            continue;
        }
        let row = across(key.1);
        let start = |r: Rect| if row { r.x } else { r.y };
        let length = |r: Rect| if row { r.w } else { r.h };
        group.sort_by(|&a, &b| {
            let middle = |r: Rect| start(r) + length(r) / 2.0;
            middle(spots[a].rect).total_cmp(&middle(spots[b].rect))
        });
        let overlap = group.windows(2).any(|pair| {
            let (a, b) = (spots[pair[0]].rect, spots[pair[1]].rect);
            start(a) + length(a) > start(b) + 0.01
        });
        let edge = key.0;
        let outside = group.iter().any(|&at| {
            let r = spots[at].rect;
            start(r) < start(edge) - 0.01
                || start(r) + length(r) > start(edge) + length(edge) + 0.01
        });
        if !overlap && !outside {
            continue;
        }
        let total: f32 = group.iter().map(|&at| length(spots[at].rect)).sum();
        let middles: f32 = group
            .iter()
            .map(|&at| start(spots[at].rect) + length(spots[at].rect) / 2.0)
            .sum::<f32>()
            / group.len() as f32;
        let side = key.0;
        // Within the side where they fit; else about its middle.
        let mut from = middles - total / 2.0;
        if total <= length(side) {
            let last = (start(side) + length(side) - total).max(start(side));
            from = from.clamp(start(side), last);
        } else {
            from = start(side) + (length(side) - total) / 2.0;
        }
        for &at in &group {
            let rect = &mut spots[at].rect;
            let shift = from - start(*rect);
            if row {
                rect.x += shift;
            } else {
                rect.y += shift;
            }
            spots[at].shift = shift;
            from += length(*rect);
        }
    }
}

/// Moves the line of `spot` onto its qualifier and keeps where it stands;
/// a bare end only along its side.
fn apply(scene: &mut Scene, spot: Spot) {
    if spot.bare && spot.shift.abs() < 0.01 {
        return;
    }
    let mut here = scene;
    for &index in &spot.path {
        here = &mut here.nodes[index].children;
    }
    let edge = &mut here.edges[spot.edge];
    let at_start = spot.end == 0;
    slide(&mut edge.points, at_start, spot.side, spot.shift);
    let n = edge.points.len();
    let (at, before) = if at_start { (0, 1) } else { (n - 1, n - 2) };
    if spot.bare {
        return;
    }
    past(&mut edge.points, at_start, spot.side, spot.rect);
    let (p, q) = (edge.points[at], edge.points[before]);
    if let Some(out) = leaves(spot.rect, p, q) {
        edge.points[at] = out;
    }
    let (_, fill, border) = spot.boxed;
    edge.look.qualified[spot.end] = Some(Placed {
        rect: spot.rect,
        fill,
        border,
    });
}

/// The end of a line moved `shift` along `side`, with the run off the box
/// where it leaves straight up to its bend; a straight line between two
/// boxes takes a jog in its middle, both its ends on their boxes.
fn slide(points: &mut Vec<(f32, f32)>, at_start: bool, side: Side, shift: f32) {
    if shift.abs() < 0.01 {
        return;
    }
    let n = points.len();
    let (p, q) = if at_start { (0, 1) } else { (n - 1, n - 2) };
    let row = across(side);
    let along = |point: (f32, f32)| if row { point.0 } else { point.1 };
    let straight = (along(points[p]) - along(points[q])).abs() < 0.01;
    let moved = |point: (f32, f32)| match row {
        true => (point.0 + shift, point.1),
        false => (point.0, point.1 + shift),
    };
    if n == 2 && straight {
        let (end, other) = (points[p], points[q]);
        let start = moved(end);
        // Halfway along the line, across to where the other end stands.
        let (a, b) = match row {
            true => {
                let mid = (end.1 + other.1) / 2.0;
                ((start.0, mid), (other.0, mid))
            }
            false => {
                let mid = (end.0 + other.0) / 2.0;
                ((mid, start.1), (mid, other.1))
            }
        };
        *points = match at_start {
            true => vec![start, a, b, other],
            false => vec![other, b, a, start],
        };
        return;
    }
    points[p] = moved(points[p]);
    if straight && n > 2 {
        points[q] = moved(points[q]);
    }
}

/// The box whose border the end `p` lies on, the smallest where several
/// do, and the side; else the side the line's last run comes from.
fn met(boxes: &[Boxed], p: (f32, f32), q: (f32, f32)) -> Option<(Boxed, Side)> {
    const NEAR: f32 = 0.75;
    let within = |v: f32, from: f32, to: f32| v >= from - NEAR && v <= to + NEAR;
    let side_of = |r: Rect| {
        let across = within(p.0, r.x, r.x + r.w);
        let along = within(p.1, r.y, r.y + r.h);
        if across && (p.1 - r.y).abs() < NEAR {
            Some(Side::Top)
        } else if across && (p.1 - r.y - r.h).abs() < NEAR {
            Some(Side::Bottom)
        } else if along && (p.0 - r.x).abs() < NEAR {
            Some(Side::Left)
        } else if along && (p.0 - r.x - r.w).abs() < NEAR {
            Some(Side::Right)
        } else {
            None
        }
    };
    let area = |b: &Boxed| b.0.w * b.0.h;
    if let Some(found) = boxes
        .iter()
        .filter_map(|&boxed| Some((boxed, side_of(boxed.0)?)))
        .min_by(|a, b| area(&a.0).total_cmp(&area(&b.0)))
    {
        return Some(found);
    }
    // An end on an outline (a circle's): the box around it, by the side
    // the line comes from.
    let boxed = *boxes
        .iter()
        .filter(|(r, ..)| within(p.0, r.x, r.x + r.w) && within(p.1, r.y, r.y + r.h))
        .min_by(|a, b| area(a).total_cmp(&area(b)))?;
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    let side = if dy.abs() >= dx.abs() {
        if dy < 0.0 { Side::Top } else { Side::Bottom }
    } else if dx < 0.0 {
        Side::Left
    } else {
        Side::Right
    };
    Some((boxed, side))
}

/// A line that leaves its box straight off `side` and bends before it is
/// past `qualifier` bends past it, the run after the bend moved with it.
fn past(points: &mut [(f32, f32)], at_start: bool, side: Side, qualifier: Rect) {
    let n = points.len();
    if n < 3 {
        return;
    }
    let (p, q, r) = if at_start {
        (0, 1, 2)
    } else {
        (n - 1, n - 2, n - 3)
    };
    // Along the side's way out: the first coordinate for a side left or
    // right, the second for one at the top or bottom.
    let (across, outer, out) = match side {
        Side::Top => (false, qualifier.y, -1.0),
        Side::Bottom => (false, qualifier.y + qualifier.h, 1.0),
        Side::Left => (true, qualifier.x, -1.0),
        Side::Right => (true, qualifier.x + qualifier.w, 1.0),
    };
    let along = |point: (f32, f32)| if across { point.0 } else { point.1 };
    let beside = |point: (f32, f32)| if across { point.1 } else { point.0 };
    let set = |point: &mut (f32, f32), v: f32| {
        if across {
            point.0 = v;
        } else {
            point.1 = v;
        }
    };
    let straight = (beside(points[p]) - beside(points[q])).abs() < 0.01;
    let short = (along(points[q]) - outer) * out < RUN;
    if !straight || !short {
        return;
    }
    let old = along(points[q]);
    let new = outer + out * RUN;
    set(&mut points[q], new);
    if (along(points[r]) - old).abs() < 0.01 {
        set(&mut points[r], new);
    }
}

/// Where the run from `p` toward `q` leaves `rect`, which `p` is on;
/// `None` where it ends inside.
fn leaves(rect: Rect, p: (f32, f32), q: (f32, f32)) -> Option<(f32, f32)> {
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    let exit = |d: f32, at: f32, from: f32, to: f32| {
        if d > 1e-6 {
            (to - at) / d
        } else if d < -1e-6 {
            (from - at) / d
        } else {
            f32::INFINITY
        }
    };
    let t = exit(dx, p.0, rect.x, rect.x + rect.w).min(exit(dy, p.1, rect.y, rect.y + rect.h));
    (t.is_finite() && t > 0.0 && t < 1.0).then_some((p.0 + t * dx, p.1 + t * dy))
}

/// The box of `placed` with `block`, its words, in the middle.
pub(super) fn paint(canvas: &mut Canvas, placed: &Placed, block: &Block) {
    let r = placed.rect;
    canvas.rect(
        Layer::Frames,
        (r.x, r.y, r.w, r.h),
        0.0,
        placed.fill,
        Some(placed.border),
    );
    canvas.text(
        Layer::Front,
        block,
        (r.x + r.w / 2.0, r.y + PAD.1),
        Align::Center,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line into a box's top leaves the qualifier above it at its top;
    /// one that ends inside stays.
    #[test]
    fn a_line_leaves_the_qualifier_on_its_outer_side() {
        let rect = Rect {
            x: 10.0,
            y: 80.0,
            w: 20.0,
            h: 18.0,
        };
        assert_eq!(leaves(rect, (20.0, 98.0), (20.0, 0.0)), Some((20.0, 80.0)));
        let slanted = leaves(rect, (20.0, 98.0), (40.0, 78.0)).unwrap();
        assert!((slanted.0 - 30.0).abs() < 0.01 && (slanted.1 - 88.0).abs() < 0.01);
        assert_eq!(leaves(rect, (20.0, 98.0), (20.0, 90.0)), None);
    }

    /// A line that bends inside the qualifier bends past it; one that
    /// bends further out keeps its way.
    #[test]
    fn a_line_bends_past_the_qualifier() {
        let qualifier = Rect {
            x: 50.0,
            y: 10.0,
            w: 30.0,
            h: 18.0,
        };
        let mut points = vec![(50.0, 19.0), (62.0, 19.0), (62.0, 60.0), (120.0, 60.0)];
        past(&mut points, true, Side::Right, qualifier);
        assert_eq!(points[1], (88.0, 19.0));
        assert_eq!(points[2], (88.0, 60.0));
        let mut far = vec![(50.0, 19.0), (100.0, 19.0), (100.0, 60.0)];
        past(&mut far, true, Side::Right, qualifier);
        assert_eq!(far[1], (100.0, 19.0));
    }

    /// A straight line moved at one end takes a jog in its middle, its
    /// other end where it was; a bent one moves its run up to the bend.
    #[test]
    fn a_moved_end_keeps_its_line_orthogonal() {
        let mut points = vec![(10.0, 0.0), (10.0, 40.0)];
        slide(&mut points, true, Side::Bottom, 6.0);
        assert_eq!(
            points,
            [(16.0, 0.0), (16.0, 20.0), (10.0, 20.0), (10.0, 40.0)]
        );
        let mut bent = vec![(10.0, 0.0), (10.0, 12.0), (40.0, 12.0), (40.0, 40.0)];
        slide(&mut bent, true, Side::Bottom, 6.0);
        assert_eq!(bent[..2], [(16.0, 0.0), (16.0, 12.0)]);
    }

    /// One qualifier near a box's corner stands within its side.
    #[test]
    fn a_qualifier_keeps_within_its_side() {
        let svg = crate::render(
            "@startuml\nclass A\nclass B\nclass D\nA [qualifier one] --> B\nA --> D\n@enduml\n",
        )
        .unwrap();
        let found = qualifiers(&svg);
        let a = svg.split("<g class=\"class-A\"").nth(1).unwrap();
        let num = |key: &str| -> f32 {
            let at = a.find(&format!(" {key}=\"")).unwrap() + key.len() + 3;
            a[at..].split('"').next().unwrap().parse().unwrap()
        };
        let (x, w) = (num("x"), num("width"));
        assert!(
            found[0].x >= x - 0.01 && found[0].x + found[0].w <= x + w + 0.01,
            "{svg}"
        );
    }

    /// The rects of an SVG's qualifiers: the boxes in a line's part.
    fn qualifiers(svg: &str) -> Vec<Rect> {
        let num = |rect: &str, key: &str| -> f32 {
            let at = rect.find(&format!(" {key}=\"")).unwrap() + key.len() + 3;
            rect[at..].split('"').next().unwrap().parse().unwrap()
        };
        svg.split("<g class=\"link-")
            .skip(1)
            .filter_map(|part| part.split("</g>").next())
            .flat_map(|part| part.match_indices("<rect").map(move |(at, _)| &part[at..]))
            .map(|rect| Rect {
                x: num(rect, "x"),
                y: num(rect, "y"),
                w: num(rect, "width"),
                h: num(rect, "height"),
            })
            .collect()
    }

    /// Qualifiers on one side of a box stand side by side within it, the
    /// box as wide as they are; a line without one keeps beside them.
    #[test]
    fn qualifiers_on_one_side_stand_side_by_side() {
        let svg = crate::render(
            "@startuml\nclass A\nclass B\nclass C\nA [customerId] --> B\nA [orderNumber] --> C\n@enduml\n",
        )
        .unwrap();
        let found = qualifiers(&svg);
        assert_eq!(found.len(), 2, "{svg}");
        let (a, b) = (found[0], found[1]);
        let apart = a.x + a.w <= b.x + 0.01 || b.x + b.w <= a.x + 0.01;
        assert!(apart, "{a:?} {b:?}");
        let box_w = svg
            .split("<g class=\"class-A\"")
            .nth(1)
            .and_then(|part| part.split(" width=\"").nth(1))
            .and_then(|w| w.split('"').next())
            .and_then(|w| w.parse::<f32>().ok())
            .unwrap();
        assert!(box_w + 0.01 >= a.w + b.w, "{box_w} {a:?} {b:?}");
    }
}
