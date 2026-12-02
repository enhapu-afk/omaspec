//! Extra line marks for structure diagrams: Information Engineering crow's
//! feet (`}o`, `|{`, `||`, `|o`), multi-color parallel strokes
//! (`-[#blue;#yellow;#green]->`), and middle circles/sockets (`-0-`, `-(0)-`,
//! `-(0-`, `-0)-`).

use super::super::skin::Skin;
use super::super::{Head, MidCircle};
use super::{BALL, SOCKET};
use crate::color::Color;
use crate::map::{self, HeadFill};
use crate::svg::{Canvas, Layer, Stroke};

/// Information Engineering cardinality marks at `tip` arriving along `(ux, uy)`.
pub(super) fn ie_mark(
    tip: (f32, f32),
    (ux, uy): (f32, f32),
    head: Head,
    fit: f32,
) -> Option<Vec<map::Head>> {
    let at = |t: f32, s: f32| {
        let (t, s) = (t * fit, s * fit);
        (tip.0 - ux * t - uy * s, tip.1 - uy * t + ux * s)
    };
    let open = |points| map::Head {
        points,
        closed: false,
        fill: HeadFill::None,
        color: None,
    };
    let circle = |center_t: f32, r: f32| map::Head {
        points: (0..24)
            .map(|step| {
                let angle = step as f32 * std::f32::consts::TAU / 24.0;
                at(center_t + r * angle.cos(), r * angle.sin())
            })
            .collect(),
        closed: true,
        fill: HeadFill::Paper,
        color: None,
    };
    Some(match head {
        Head::ExactlyOne => vec![
            open(vec![at(8.0, 0.0), at(0.0, 0.0)]),
            open(vec![at(4.0, -4.5), at(4.0, 4.5)]),
            open(vec![at(8.0, -4.5), at(8.0, 4.5)]),
        ],
        Head::OneOrMany => vec![
            open(vec![at(0.0, -6.5), at(8.0, 0.0), at(0.0, 6.5)]),
            open(vec![at(8.0, 0.0), at(0.0, 0.0)]),
            open(vec![at(8.0, -5.0), at(8.0, 5.0)]),
        ],
        Head::ZeroOrOne => vec![
            open(vec![at(8.0, 0.0), at(0.0, 0.0)]),
            open(vec![at(4.0, -4.5), at(4.0, 4.5)]),
            circle(12.0, 4.0),
        ],
        Head::ZeroOrMany => vec![
            open(vec![at(0.0, -6.5), at(8.0, 0.0), at(0.0, 6.5)]),
            open(vec![at(8.0, 0.0), at(0.0, 0.0)]),
            circle(12.0, 4.0),
        ],
        _ => return None,
    })
}

/// Paints additional parallel strokes for a multi-color line (`[#c1;#c2;#c3]`),
/// each shifted by `2.0 * (i + 1)` along the line's normal.
pub(super) fn paint_extra_colors(
    canvas: &mut Canvas,
    points: &[(f32, f32)],
    curve: f32,
    base: Stroke,
    colors: &[Color],
) {
    if colors.is_empty() || points.len() < 2 {
        return;
    }
    for (i, &color) in colors.iter().enumerate() {
        let shift = 2.0 * (i + 1) as f32;
        let shifted = offset_polyline(points, shift);
        canvas.curve(Layer::Lines, &shifted, curve, Stroke { color, ..base });
    }
}

fn offset_polyline(points: &[(f32, f32)], shift: f32) -> Vec<(f32, f32)> {
    let n = points.len();
    let seg_normal = |a: (f32, f32), b: (f32, f32)| -> (f32, f32) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.01 {
            (1.0, 0.0)
        } else {
            // Shift right/down (+x for vertical down, +y for horizontal right).
            (
                dy.abs().signum().max(0.0) * (dy / len).abs(),
                (dx / len).abs(),
            )
        }
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let normal = if i == 0 {
            seg_normal(points[0], points[1])
        } else if i + 1 == n {
            seg_normal(points[n - 2], points[n - 1])
        } else {
            let n0 = seg_normal(points[i - 1], points[i]);
            let n1 = seg_normal(points[i], points[i + 1]);
            (
                if n0.0.abs() > n1.0.abs() { n0.0 } else { n1.0 },
                if n0.1.abs() > n1.1.abs() { n0.1 } else { n1.1 },
            )
        };
        out.push((
            points[i].0 + normal.0 * shift,
            points[i].1 + normal.1 * shift,
        ));
    }
    out
}

/// Paints a ball/socket symbol (`-0-`, `-(0)-`, `-(0-`, `-0)-`) at the
/// midpoint of `points`.
pub(super) fn paint_middle(
    canvas: &mut Canvas,
    skin: &Skin,
    points: &[(f32, f32)],
    middle: MidCircle,
    stroke: Stroke,
) {
    let Some(((mx, my), (ux, uy))) = midpoint_tangent(points) else {
        return;
    };
    let paper = Some(skin.background.unwrap_or(Color::WHITE));
    let solid = Stroke {
        dash: None,
        width: if skin.sketch {
            stroke.width.min(1.5)
        } else {
            stroke.width.max(1.5)
        },
        ..stroke
    };
    if middle == MidCircle::Both {
        canvas.paper(|canvas| {
            canvas.ellipse(Layer::Lines, (mx, my), (SOCKET, SOCKET), paper, None);
        });
    }
    let draw_arc = |canvas: &mut Canvas, dir: f32| {
        // `dir = -1.0` faces the `from` side (`-(0-`); `dir = 1.0` faces the
        // `to` side (`-0)-`), matching PlantUML's 90-degree socket arc.
        let quarter = std::f32::consts::FRAC_PI_4;
        let arc: Vec<(f32, f32)> = (0..=10)
            .map(|step| {
                let angle = -quarter + step as f32 * (2.0 * quarter) / 10.0;
                let along = dir * SOCKET * angle.cos();
                let across = SOCKET * angle.sin();
                (mx + ux * along - uy * across, my + uy * along + ux * across)
            })
            .collect();
        canvas.polyline(Layer::Lines, &arc, solid);
    };
    if matches!(middle, MidCircle::SocketFrom | MidCircle::Both) {
        draw_arc(canvas, -1.0);
    }
    if matches!(middle, MidCircle::SocketTo | MidCircle::Both) {
        draw_arc(canvas, 1.0);
    }
    canvas.paper(|canvas| {
        canvas.ellipse(Layer::Lines, (mx, my), (BALL, BALL), paper, Some(solid));
    });
}

fn midpoint_tangent(points: &[(f32, f32)]) -> Option<((f32, f32), (f32, f32))> {
    if points.len() < 2 {
        return None;
    }
    let total: f32 = points
        .windows(2)
        .map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt())
        .sum();
    if total < 0.5 {
        return None;
    }
    let half = total / 2.0;
    let mut acc = 0.0;
    for w in points.windows(2) {
        let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
        let len = (dx * dx + dy * dy).sqrt();
        if acc + len >= half && len > 0.01 {
            let t = (half - acc) / len;
            return Some(((w[0].0 + dx * t, w[0].1 + dy * t), (dx / len, dy / len)));
        }
        acc += len;
    }
    let n = points.len();
    let (dx, dy) = (
        points[n - 1].0 - points[n - 2].0,
        points[n - 1].1 - points[n - 2].1,
    );
    let len = (dx * dx + dy * dy).sqrt().max(0.01);
    Some((points[n - 1], (dx / len, dy / len)))
}
