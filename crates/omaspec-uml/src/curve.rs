//! Lines that bend in curves. The routers lay a line out as straight runs
//! that keep clear of the boxes; drawn, each corner turns in a curve, so
//! a jog becomes an S and a detour an arc, as PlantUML (through Graphviz)
//! and Mermaid draw their lines. A curve starts no further from its corner
//! than half of either run, the first and the last run whole, so it never
//! leaves the corridor the router found, and the ends keep their direction:
//! an arrowhead still sits on the line. Where the last run is short, a line
//! keeps its head's length straight ([`path_arriving`]), or the head would
//! sit on the curve.

use crate::Declined;
use crate::common::Skinparam;
use crate::graph::Rect;
use crate::svg::n;

type Point = (f32, f32);

/// How far a corner's curve reaches along each run, at most.
pub const RADIUS: f32 = 48.0;

/// How PlantUML's `skinparam linetype` draws edges (REQ-212, REQ-213).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineType {
    /// Default smooth curves (`curved`, `spline`, or unset).
    #[default]
    Curved,
    /// Orthogonal horizontal and vertical runs with right-angle corners (`ortho`).
    Ortho,
    /// Straight polygonal segments that may run diagonally without curves or
    /// right-angle corners (`polyline`, REQ-213).
    Polyline,
}

impl LineType {
    pub const fn radius(self) -> f32 {
        match self {
            LineType::Curved => RADIUS,
            LineType::Ortho | LineType::Polyline => 0.0,
        }
    }
}

/// Parses `skinparam linetype`: `curved` and `spline` draw like the default
/// (REQ-212), `ortho` keeps orthogonal corners, and `polyline` draws straight
/// diagonal segments (REQ-213).
pub(crate) fn linetype_kind(p: &Skinparam) -> Result<LineType, Declined> {
    match p.value.trim().to_ascii_lowercase().as_str() {
        "curved" | "spline" => Ok(LineType::Curved),
        "ortho" => Ok(LineType::Ortho),
        "polyline" => Ok(LineType::Polyline),
        _ => Err(p.unsupported()),
    }
}

/// How far a curve reaches along a cubic's handles: a quarter circle for a
/// right angle.
const ROUND: f32 = 0.552_284_8;

/// Points the curve of one corner is drawn with, for [`flatten`].
const STEPS: usize = 6;

/// One rounded corner: where its curve leaves the run before, the two
/// handles, and where it joins the run after.
struct Bend {
    from: Point,
    first: Point,
    second: Point,
    to: Point,
}

/// How far the curve of the corner at `points[i]` reaches along each of
/// its runs, drawn with [`RADIUS`]: a run between two corners is shared,
/// the first and the last belong to one corner each; zero at an end and
/// where the line runs straight on.
pub fn radius_at(points: &[Point], i: usize) -> f32 {
    let last = points.len().saturating_sub(1);
    if i == 0 || i >= last {
        return 0.0;
    }
    let (a, p, b) = (points[i - 1], points[i], points[i + 1]);
    let (before, after) = (dist(a, p), dist(p, b));
    if before < 0.01 || after < 0.01 {
        return 0.0;
    }
    let (u, v) = (unit(a, p), unit(p, b));
    if (u.0 * v.0 + u.1 * v.1) > 0.999 {
        return 0.0;
    }
    let room_before = if i == 1 { before } else { before / 2.0 };
    let room_after = if i + 1 == last { after } else { after / 2.0 };
    RADIUS.min(room_before).min(room_after)
}

/// The corners of `points` rounded by up to `radius`, the last `arrive` of
/// the line kept straight. Straight joins and corners too short to round
/// are left out.
fn bends(points: &[Point], radius: f32, arrive: f32) -> Vec<Option<Bend>> {
    let last = points.len().saturating_sub(1);
    (1..last)
        .map(|i| {
            let (a, p, b) = (points[i - 1], points[i], points[i + 1]);
            let (before, after) = (dist(a, p), dist(p, b));
            if before < 0.01 || after < 0.01 {
                return None;
            }
            let (u, v) = (unit(a, p), unit(p, b));
            // Nearly straight on: no corner to round.
            if (u.0 * v.0 + u.1 * v.1) > 0.999 {
                return None;
            }
            // A run between two corners is shared; the first and the last
            // belong to one corner each.
            let room_before = if i == 1 { before } else { before / 2.0 };
            let room_after = if i + 1 == last {
                after - arrive
            } else {
                after / 2.0
            };
            let r = radius.min(room_before).min(room_after);
            if r < 0.5 {
                return None;
            }
            let from = (p.0 - u.0 * r, p.1 - u.1 * r);
            let to = (p.0 + v.0 * r, p.1 + v.1 * r);
            Some(Bend {
                from,
                first: (from.0 + u.0 * r * ROUND, from.1 + u.1 * r * ROUND),
                second: (to.0 - v.0 * r * ROUND, to.1 - v.1 * r * ROUND),
                to,
            })
        })
        .collect()
}

/// The SVG path of `points` with every corner rounded by up to `radius`.
pub fn path(points: &[Point], radius: f32) -> String {
    path_arriving(points, radius, 0.0)
}

/// [`path`] with the last `arrive` of the line straight: an arrowhead
/// that long sits on it, not on a curve.
pub fn path_arriving(points: &[Point], radius: f32, arrive: f32) -> String {
    let Some(&start) = points.first() else {
        return String::new();
    };
    let mut d = format!("M{},{}", n(start.0), n(start.1));
    for (i, bend) in bends(points, radius, arrive).into_iter().enumerate() {
        match bend {
            Some(b) => d.push_str(&format!(
                " L{},{} C{},{} {},{} {},{}",
                n(b.from.0),
                n(b.from.1),
                n(b.first.0),
                n(b.first.1),
                n(b.second.0),
                n(b.second.1),
                n(b.to.0),
                n(b.to.1)
            )),
            None => {
                let p = points[i + 1];
                d.push_str(&format!(" L{},{}", n(p.0), n(p.1)));
            }
        }
    }
    if points.len() > 1 {
        let end = points[points.len() - 1];
        d.push_str(&format!(" L{},{}", n(end.0), n(end.1)));
    }
    d
}

/// The same line as [`path`] draws, as points close enough together for a
/// light to run along it.
pub fn flatten(points: &[Point], radius: f32) -> Vec<Point> {
    flatten_arriving(points, radius, 0.0)
}

/// The same line as [`path_arriving`] draws, as [`flatten`] gives it.
pub fn flatten_arriving(points: &[Point], radius: f32, arrive: f32) -> Vec<Point> {
    let Some(&start) = points.first() else {
        return Vec::new();
    };
    let mut out = vec![start];
    for (i, bend) in bends(points, radius, arrive).into_iter().enumerate() {
        match bend {
            Some(b) => {
                out.push(b.from);
                for step in 1..=STEPS {
                    let t = step as f32 / STEPS as f32;
                    out.push(cubic(b.from, b.first, b.second, b.to, t));
                }
            }
            None => out.push(points[i + 1]),
        }
    }
    if points.len() > 1 {
        out.push(points[points.len() - 1]);
    }
    out.dedup_by(|a, b| dist(*a, *b) < 0.01);
    out
}

fn cubic(a: Point, b: Point, c: Point, d: Point, t: f32) -> Point {
    let s = 1.0 - t;
    let (w0, w1, w2, w3) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
    (
        w0 * a.0 + w1 * b.0 + w2 * c.0 + w3 * d.0,
        w0 * a.1 + w1 * b.1 + w2 * c.1 + w3 * d.1,
    )
}

fn dist(a: Point, b: Point) -> f32 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
}

fn unit(a: Point, b: Point) -> Point {
    let len = dist(a, b).max(f32::EPSILON);
    ((b.0 - a.0) / len, (b.1 - a.1) / len)
}

/// Converts an orthogonal route `points` into straight polygonal segments that
/// run diagonally where clear of `obstacles` and chamfer any remaining
/// right-angle corners so `skinparam linetype polyline` has neither curves nor
/// 90° orthogonal bends (REQ-213).
///
/// When `keep_track` is true (e.g. parallel edges between the same pair of
/// boxes), shortcutting preserves the intermediate track midpoint so parallel
/// lines never collapse onto one another.
pub fn to_polyline(points: &[Point], obstacles: &[Rect], keep_track: bool) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let start = points[0];
    let end = points[points.len() - 1];
    let clear = |a: Point, b: Point| segment_clear(a, b, start, end, obstacles);

    // Direct diagonal sightline when unobstructed and not a parallel/loop track.
    if !keep_track && dist(start, end) >= 2.0 && clear(start, end) {
        return vec![start, end];
    }

    // Build candidate waypoints including segment midpoints so orthogonal
    // Z-jogs and U-turns shortcut into diagonal segments through the gap.
    let mut candidates = Vec::with_capacity(points.len() * 2);
    for (i, &p) in points.iter().enumerate() {
        candidates.push(p);
        if let Some(&next) = points.get(i + 1)
            && dist(p, next) >= 2.0
        {
            candidates.push(((p.0 + next.0) * 0.5, (p.1 + next.1) * 0.5));
        }
    }

    // For parallel tracks, pin the middle waypoint so parallel edges stay apart.
    let pinned = keep_track.then_some(candidates.len() / 2);

    let mut simplified = vec![candidates[0]];
    let mut i = 0;
    let last_idx = candidates.len() - 1;
    while i < last_idx {
        let limit = match pinned {
            Some(pin) if i < pin => pin,
            _ => last_idx,
        };
        let mut best = i + 1;
        for j in ((i + 2)..=limit).rev() {
            // Avoid collapsing everything to `[start, end]` when `keep_track`
            // or when `start` and `end` coincide (self-loop).
            if i == 0 && j == last_idx && (keep_track || dist(start, end) < 2.0) {
                continue;
            }
            if dist(candidates[i], candidates[j]) >= 1.0 && clear(candidates[i], candidates[j]) {
                best = j;
                break;
            }
        }
        simplified.push(candidates[best]);
        i = best;
    }

    // Chamfer any remaining near-90° corners into oblique 45° straight turns.
    chamfer_right_angles(&simplified)
}

fn chamfer_right_angles(points: &[Point]) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(points.len() + 4);
    out.push(points[0]);
    let last = points.len() - 1;
    for i in 1..last {
        let (a, p, b) = (points[i - 1], points[i], points[i + 1]);
        let (d1, d2) = (dist(a, p), dist(p, b));
        if d1 < 1.0 || d2 < 1.0 {
            out.push(p);
            continue;
        }
        let (u, v) = (unit(a, p), unit(p, b));
        let dot = u.0 * v.0 + u.1 * v.1;
        if dot.abs() < 0.2 {
            let r1 = if i == 1 { d1 * 0.5 } else { d1 * 0.4 };
            let r2 = if i + 1 == last { d2 * 0.5 } else { d2 * 0.4 };
            let r = r1.min(r2);
            if r >= 1.0 {
                let p_in = (p.0 - u.0 * r, p.1 - u.1 * r);
                let p_out = (p.0 + v.0 * r, p.1 + v.1 * r);
                if dist(*out.last().unwrap(), p_in) >= 0.5 {
                    out.push(p_in);
                }
                out.push(p_out);
                continue;
            }
        }
        out.push(p);
    }
    if dist(*out.last().unwrap(), points[last]) >= 0.5 {
        out.push(points[last]);
    } else {
        *out.last_mut().unwrap() = points[last];
    }
    out
}

fn segment_clear(
    a: Point,
    b: Point,
    route_start: Point,
    route_end: Point,
    obstacles: &[Rect],
) -> bool {
    for &rect in obstacles {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            continue;
        }
        let on_endpoint =
            point_near_rect(route_start, rect, 1.5) || point_near_rect(route_end, rect, 1.5);
        let box_test = if on_endpoint {
            // Shrink slightly so the border point where the edge leaves or
            // arrives does not trigger, while any cut into the interior does.
            if rect.w <= 2.0 || rect.h <= 2.0 {
                continue;
            }
            Rect {
                x: rect.x + 0.8,
                y: rect.y + 0.8,
                w: rect.w - 1.6,
                h: rect.h - 1.6,
            }
        } else {
            Rect {
                x: rect.x - 2.0,
                y: rect.y - 2.0,
                w: rect.w + 4.0,
                h: rect.h + 4.0,
            }
        };
        if segment_hits_rect(a, b, box_test) {
            return false;
        }
    }
    true
}

fn point_near_rect(p: Point, r: Rect, pad: f32) -> bool {
    p.0 >= r.x - pad && p.0 <= r.x + r.w + pad && p.1 >= r.y - pad && p.1 <= r.y + r.h + pad
}

fn segment_hits_rect(a: Point, b: Point, r: Rect) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let mut t0 = 0.0f32;
    let mut t1 = 1.0f32;
    for (p, q) in [
        (-dx, a.0 - r.x),
        (dx, r.x + r.w - a.0),
        (-dy, a.1 - r.y),
        (dy, r.y + r.h - a.1),
    ] {
        if p.abs() < 1e-6 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                if t > t1 {
                    return false;
                }
                if t > t0 {
                    t0 = t;
                }
            } else {
                if t < t0 {
                    return false;
                }
                if t < t1 {
                    t1 = t;
                }
            }
        }
    }
    t0 < t1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_corner_turns_in_a_quarter_circle_and_the_ends_stay() {
        let points = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)];
        let d = path(&points, 20.0);
        assert_eq!(d, "M0,0 L80,0 C91.05,0 100,8.95 100,20 L100,100");
        let flat = flatten(&points, 20.0);
        assert_eq!(flat.first(), Some(&(0.0, 0.0)));
        assert_eq!(flat.last(), Some(&(100.0, 100.0)));
        // The middle of the curve lies on the quarter circle around (80, 20).
        let mid = cubic((80.0, 0.0), (91.05, 0.0), (100.0, 8.95), (100.0, 20.0), 0.5);
        let r = dist(mid, (80.0, 20.0));
        assert!((r - 20.0).abs() < 0.1, "{r}");
    }

    #[test]
    fn a_short_jog_becomes_an_s_and_straight_lines_stay_straight() {
        // Two corners 10 apart share the run between them: 5 each.
        let jog = [(0.0, 0.0), (50.0, 0.0), (50.0, 10.0), (100.0, 10.0)];
        let d = path(&jog, 20.0);
        assert!(d.starts_with("M0,0 L45,0 C"), "{d}");
        assert!(d.contains(" 50,5 L50,5 C"), "{d}");
        assert!(d.ends_with(" 55,10 L100,10"), "{d}");
        assert_eq!(path(&[(0.0, 0.0), (10.0, 0.0)], 20.0), "M0,0 L10,0");
        assert_eq!(
            path(&[(0.0, 0.0), (10.0, 0.0), (30.0, 0.0)], 20.0),
            "M0,0 L10,0 L30,0"
        );
    }

    #[test]
    fn an_arrowhead_sits_on_a_straight_end() {
        let points = [(0.0, 0.0), (100.0, 0.0), (100.0, 14.0)];
        // Whole, the last run is all curve; arriving, its last 10 stay
        // straight.
        assert!(path(&points, 20.0).ends_with(" 100,14 L100,14"));
        let d = path_arriving(&points, 20.0, 10.0);
        assert!(d.ends_with(" 100,4 L100,14"), "{d}");
        let flat = flatten_arriving(&points, 20.0, 10.0);
        assert_eq!(flat[flat.len() - 2], (100.0, 4.0));
    }

    #[test]
    fn the_first_and_last_runs_may_be_used_whole() {
        let points = [(0.0, 0.0), (8.0, 0.0), (8.0, 100.0)];
        assert!(path(&points, 20.0).starts_with("M0,0 L0,0 C"));
    }
}
