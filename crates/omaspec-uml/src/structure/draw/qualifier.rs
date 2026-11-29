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
/// onto the outer side of its qualifier.
pub(super) fn fit(scene: &mut Scene) {
    let mut boxes = Vec::new();
    collect(scene, &mut boxes);
    place(scene, &boxes);
}

/// A box where it stands, and its colors.
type Boxed = (Rect, Paint, Stroke);

fn collect(scene: &Scene, out: &mut Vec<Boxed>) {
    for node in &scene.nodes {
        out.push((node.rect, node.item.fill, node.item.border));
        collect(&node.children, out);
    }
}

fn place(scene: &mut Scene, boxes: &[Boxed]) {
    for edge in &mut scene.edges {
        let n = edge.points.len();
        if n < 2 || edge.look.hidden {
            continue;
        }
        for (end, at_start) in [(0, true), (1, false)] {
            let block = &edge.look.qualifiers[end];
            if block.is_empty() {
                continue;
            }
            let (at, before) = if at_start { (0, 1) } else { (n - 1, n - 2) };
            let (p, q) = (edge.points[at], edge.points[before]);
            let Some(((rect, fill, border), side)) = met(boxes, p, q) else {
                continue;
            };
            let (w, h) = size(block);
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
            past(&mut edge.points, at_start, side, qualifier);
            let q = edge.points[before];
            if let Some(out) = leaves(qualifier, p, q) {
                edge.points[at] = out;
            }
            edge.look.qualified[end] = Some(Placed {
                rect: qualifier,
                fill,
                border,
            });
        }
    }
    for node in &mut scene.nodes {
        place(&mut node.children, boxes);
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
}
