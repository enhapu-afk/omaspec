//! Where the shapes of a part of a picture run straight, and where they
//! do not: read from their paths for [`super::Fills`]. A box that changes
//! its shape as it glides is drawn longer or shorter where its shapes
//! run straight, and as it is in its corners, at a package's tab, along
//! a node's slanted side.

use crate::export::usvg;

/// How far past a shape's own line a stretch of it is stiff, in diagram
/// units, beside half its stroke: the blur of its edge.
const EDGE: f32 = 0.75;
/// How far a line may run off straight and still run across or down: the
/// hand-drawn look lets each end and each handle of a side stray, and bows
/// the side, the more the longer it is (`omaspec_uml`'s sketch: 2.4 units
/// each way, and a bow of 1.35 times that on 200 units). `STRAY` is in
/// diagram units, `BOW` a share of the line's length; and whatever its
/// length, no line leans more than `LEAN` of it: the slant of a package's
/// tab is no side.
const STRAY: f32 = 5.0;
const BOW: f32 = 0.0165;
const LEAN: f32 = 0.125;

/// Adds to `stiff`, across and down, where `path` does not run straight
/// ([`super::Fills::stiff`]).
pub(super) fn of(path: &usvg::Path, stiff: &mut [Vec<(f32, f32)>; 2]) {
    use usvg::tiny_skia_path::{PathSegment, Point};
    let ts = path.abs_transform();
    let stroke = path
        .stroke()
        .filter(|stroke| stroke.opacity().get() > 0.0)
        .map_or(0.0, |stroke| stroke.width().get());
    let scale = ts.sx.abs().max(ts.sy.abs()).max(1e-3);
    let edge = stroke * scale / 2.0 + EDGE;
    let mut add = |axis: usize, from: f32, to: f32| {
        stiff[axis].push((from.min(to) - edge, from.max(to) + edge));
    };
    if ts.kx != 0.0 || ts.ky != 0.0 {
        // Turned: nothing of it runs across or down.
        let bounds = path.abs_bounding_box();
        add(0, bounds.left(), bounds.right());
        add(1, bounds.top(), bounds.bottom());
        return;
    }
    let onto = |p: Point| (p.x * ts.sx + ts.tx, p.y * ts.sy + ts.ty);
    // A run through `points`, its first and its last where it begins and
    // ends: straight across, it gives across and is stiff only where it
    // ends and as thick as it is; the same down; else stiff all along.
    let mut run = |points: &[(f32, f32)]| {
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return;
        };
        let (left, right) = span(points.iter().map(|p| p.0));
        let (top, bottom) = span(points.iter().map(|p| p.1));
        let (dx, dy) = (right - left, bottom - top);
        if dx < 1e-3 && dy < 1e-3 {
            return;
        }
        let straight = |long: f32, short: f32| short <= (STRAY + long * BOW).min(long * LEAN);
        if straight(dx, dy) {
            add(0, first.0, first.0);
            add(0, last.0, last.0);
            add(1, top, bottom);
        } else if straight(dy, dx) {
            add(1, first.1, first.1);
            add(1, last.1, last.1);
            add(0, left, right);
        } else {
            add(0, left, right);
            add(1, top, bottom);
        }
    };
    let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
    for segment in path.data().segments() {
        match segment {
            PathSegment::MoveTo(p) => (at, start) = (onto(p), onto(p)),
            PathSegment::LineTo(p) => {
                run(&[at, onto(p)]);
                at = onto(p);
            }
            PathSegment::QuadTo(c, p) => {
                run(&[at, onto(c), onto(p)]);
                at = onto(p);
            }
            PathSegment::CubicTo(c1, c2, p) => {
                run(&[at, onto(c1), onto(c2), onto(p)]);
                at = onto(p);
            }
            PathSegment::Close => {
                run(&[at, start]);
                at = start;
            }
        }
    }
}

/// The least and the most of `values`.
fn span(values: impl Iterator<Item = f32>) -> (f32, f32) {
    values.fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| {
        (lo.min(v), hi.max(v))
    })
}

/// `spans` in order, those that meet or overlap as one.
pub(super) fn merged(mut spans: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(spans.len());
    for (from, to) in spans {
        match out.last_mut() {
            Some(last) if from <= last.1 => last.1 = last.1.max(to),
            _ => out.push((from, to)),
        }
    }
    out
}

/// How many points a curve of a shape's line is kept as
/// ([`trace`]).
const CURVE: usize = 6;

/// Adds the lines `path` is drawn along to `rims`, a run of points for
/// each of its pieces ([`super::Fills::rim_near`]).
pub(super) fn trace(path: &usvg::Path, rims: &mut Vec<Vec<(f32, f32)>>) {
    use usvg::tiny_skia_path::{PathSegment, Point};
    let ts = path.abs_transform();
    let onto = |p: Point| {
        (
            p.x * ts.sx + p.y * ts.kx + ts.tx,
            p.x * ts.ky + p.y * ts.sy + ts.ty,
        )
    };
    let mix = |a: (f32, f32), b: (f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    let mut run: Vec<(f32, f32)> = Vec::new();
    for segment in path.data().segments() {
        let at = run.last().copied().unwrap_or_default();
        match segment {
            PathSegment::MoveTo(p) => {
                if run.len() > 1 {
                    rims.push(std::mem::take(&mut run));
                }
                run = vec![onto(p)];
            }
            PathSegment::LineTo(p) => run.push(onto(p)),
            PathSegment::QuadTo(c, p) => {
                let (c, p) = (onto(c), onto(p));
                for i in 1..=CURVE {
                    let t = i as f32 / CURVE as f32;
                    run.push(mix(mix(at, c, t), mix(c, p, t), t));
                }
            }
            PathSegment::CubicTo(c1, c2, p) => {
                let (c1, c2, p) = (onto(c1), onto(c2), onto(p));
                for i in 1..=CURVE {
                    let t = i as f32 / CURVE as f32;
                    let (a, b, c) = (mix(at, c1, t), mix(c1, c2, t), mix(c2, p, t));
                    run.push(mix(mix(a, b, t), mix(b, c, t), t));
                }
            }
            PathSegment::Close => {
                if let Some(&first) = run.first() {
                    run.push(first);
                }
            }
        }
    }
    if run.len() > 1 {
        rims.push(run);
    }
}

/// How far along the way from `a` to `b` it first crosses one of the
/// runs `rims`, as a share of the way.
pub(super) fn crossing(rims: &[Vec<(f32, f32)>], a: (f32, f32), b: (f32, f32)) -> Option<f32> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let mut first: Option<f32> = None;
    for pair in rims.iter().flat_map(|run| run.windows(2)) {
        let (p, q) = (pair[0], pair[1]);
        let (ex, ey) = (q.0 - p.0, q.1 - p.1);
        let across = dx * ey - dy * ex;
        if across.abs() < 1e-6 {
            continue;
        }
        let along = ((p.0 - a.0) * ey - (p.1 - a.1) * ex) / across;
        let on = ((p.0 - a.0) * dy - (p.1 - a.1) * dx) / across;
        if (0.0..=1.0).contains(&along)
            && (0.0..=1.0).contains(&on)
            && first.is_none_or(|have| along < have)
        {
            first = Some(along);
        }
    }
    first
}

/// The point on the runs `rims` nearest to `to`.
pub(super) fn nearest(rims: &[Vec<(f32, f32)>], to: (f32, f32)) -> Option<(f32, f32)> {
    let mut best: Option<((f32, f32), f32)> = None;
    for pair in rims.iter().flat_map(|run| run.windows(2)) {
        let (a, b) = (pair[0], pair[1]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx * dx + dy * dy;
        let along = if length > 0.0 {
            (((to.0 - a.0) * dx + (to.1 - a.1) * dy) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let at = (a.0 + dx * along, a.1 + dy * along);
        let far = (at.0 - to.0).powi(2) + (at.1 - to.1).powi(2);
        if best.is_none_or(|(_, have)| far < have) {
            best = Some((at, far));
        }
    }
    best.map(|(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::super::fills_of;
    use crate::export;

    /// A package's outline is stiff where its tab ends and in its
    /// corners, and gives between them; a line under its tab is stiff
    /// down as thick as it is. A cloud's is stiff all along.
    #[test]
    fn a_shape_is_stiff_where_it_does_not_run_straight() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="600" height="400">
<path d="M12.5,20 L84,20 A2.5,2.5 0 0 1 86.5,22.5 L94,44 L340,44 A2.5,2.5 0 0 1 342.5,46.5 L342.5,270 A2.5,2.5 0 0 1 340,272.5 L12.5,272.5 A2.5,2.5 0 0 1 10,270 L10,22.5 A2.5,2.5 0 0 1 12.5,20 Z" fill="none" stroke="#000000" stroke-width="1.5"/>
<line x1="10" y1="44" x2="94" y2="44" fill="none" stroke="#000000" stroke-width="1.5"/>
</svg>"##;
        let tree = export::parse(svg).unwrap();
        let fills = fills_of([tree.root()]);
        let [across, down] = fills.stiff();
        let gives = |stiff: &[(f32, f32)], at: f32| !stiff.iter().any(|s| s.0 <= at && at <= s.1);
        // Along its top the tab gives, its slant does not, the body does.
        assert!(gives(across, 50.0), "{across:?}");
        assert!(!gives(across, 90.0), "{across:?}");
        assert!(gives(across, 200.0), "{across:?}");
        assert!(!gives(across, 10.0) && !gives(across, 342.5), "{across:?}");
        // Down it, the tab with the line under it is stiff, the body gives.
        assert!(!gives(down, 30.0) && !gives(down, 44.0), "{down:?}");
        assert!(gives(down, 150.0), "{down:?}");
        assert!(!gives(down, 272.0), "{down:?}");
        // In order and apart.
        for stiff in [across, down] {
            assert!(
                stiff.windows(2).all(|pair| pair[0].1 < pair[1].0),
                "{stiff:?}"
            );
        }

        let cloud = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">
<ellipse cx="100" cy="50" rx="80" ry="40" fill="#f1f1f1"/>
</svg>"##;
        let tree = export::parse(cloud).unwrap();
        let fills = fills_of([tree.root()]);
        let [across, down] = fills.stiff();
        for at in [30.0, 100.0, 170.0] {
            assert!(!gives(across, at), "{across:?}");
        }
        assert!(!gives(down, 50.0), "{down:?}");

        // A package drawn by hand: its sides bow and their ends stray, and
        // still its tab's top, its body's top and its sides give; the
        // slant of its tab does not.
        let by_hand = r##"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="800">
<path d="M226.03,523.67C242.09,524.95 256.98,522.45 297.8,524.07C298.3,524.28 300.28,524.89 300.8,525.31C301.32,525.73 300.91,526.36 300.93,526.57C303.93,536.04 305.28,543.91 307.54,549.93C379.14,550.09 451.3,551.01 564.57,548C564.92,548.2 566.16,548.64 566.63,549.21C567.1,549.77 567.27,551.04 567.4,551.41C568.99,599.8 569.03,645.58 567.38,774.98C567.28,775.39 567.17,776.96 566.76,777.46C566.35,777.97 565.22,777.91 564.92,778C458.76,780.63 354.71,779.14 227.27,778.39C226.94,778.18 225.79,777.6 225.24,777.09C224.69,776.59 224.19,775.64 223.99,775.35C225.14,710.44 224.62,644.48 224.21,527.2C224.31,526.86 224.46,525.73 224.77,525.15C225.07,524.56 225.82,523.92 226.03,523.67Z" fill="#F8F9FA" stroke="#1E1E1E"/>
</svg>"##;
        let tree = export::parse(by_hand).unwrap();
        let fills = fills_of([tree.root()]);
        let [across, down] = fills.stiff();
        assert!(gives(across, 260.0) && gives(across, 430.0), "{across:?}");
        assert!(!gives(across, 304.0) && !gives(across, 566.0), "{across:?}");
        assert!(gives(down, 660.0), "{down:?}");
        assert!(!gives(down, 535.0) && !gives(down, 777.0), "{down:?}");
        assert!(across.len() <= 4 && down.len() <= 3, "{across:?} {down:?}");
    }

    /// The corner of a package's box lies in the air beside its tab: its
    /// own line comes nearest to it where its body's corner is. The mark
    /// of a class's kind is none of its box's shapes.
    #[test]
    fn a_part_knows_where_its_own_line_comes_nearest_to_a_point() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="600" height="400">
<path d="M10,20 L86,20 L94,44 L342,44 L342,272 L10,272 Z" fill="none" stroke="#000000" stroke-width="1.5"/>
</svg>"##;
        let tree = export::parse(svg).unwrap();
        let fills = fills_of([tree.root()]);
        let (x, y) = fills.rim_near(342.0, 20.0).unwrap();
        assert!((x - 342.0).abs() < 0.1 && (y - 44.0).abs() < 0.1, "{x} {y}");
        // A line from above into it crosses its body's top, beside the tab.
        let at = fills.crossing((200.0, 0.0), (200.0, 100.0)).unwrap();
        assert!((at - 0.44).abs() < 1e-3, "{at}");
        assert!(fills.crossing((200.0, 60.0), (200.0, 100.0)).is_none());
        assert!(fills_of([]).rim_near(0.0, 0.0).is_none());

        let class = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">
<rect x="10" y="10" width="180" height="80" fill="#f1f1f1" stroke="#000000"/>
<g id="spot-1"><ellipse cx="40" cy="30" rx="9" ry="9" fill="#add1b2"/></g>
</svg>"##;
        let tree = export::parse(class).unwrap();
        let fills = fills_of([tree.root()]);
        let [across, _] = fills.stiff();
        assert!(
            !across.iter().any(|s| s.0 <= 40.0 && 40.0 <= s.1),
            "the mark is no part of the box's shape: {across:?}"
        );
        assert_eq!(fills.colors().count(), 2, "its fill is among the part's");
    }
}
