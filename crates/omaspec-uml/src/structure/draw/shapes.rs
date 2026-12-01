//! The outlines of a person, a queue, an action, a process and a
//! collection, as PlantUML's `person`, `queue`, `action`, `process` and
//! `collections` draw them, and where their words go; the figures of a
//! boundary, a control and an entity, and a business actor's and use
//! case's stroke.

use super::super::Robust;
use super::{Rect, Stroke};
use crate::color::Paint;
use crate::svg::{Canvas, Layer};

/// The head over a person's box: its diameter, and how far it reaches
/// into the box.
pub(super) const HEAD: f32 = 26.0;
const HEAD_IN: f32 = 4.0;
/// How far a queue's round ends bow out.
pub(super) const BOW: f32 = 10.0;

/// The room above a person's box its head takes.
pub(super) fn head_room() -> f32 {
    HEAD - HEAD_IN
}

/// A person: a round head over a box rounder than the others.
pub(super) fn paint_person(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Stroke) {
    let body = body_of(rect);
    let round = (body.h / 2.5).min(body.w / 4.0).clamp(8.0, 24.0);
    let r = HEAD / 2.0;
    canvas.ellipse(
        Layer::Frames,
        (rect.x + rect.w / 2.0, rect.y + r),
        (r, r),
        fill,
        Some(stroke),
    );
    canvas.rect(
        Layer::Frames,
        (body.x, body.y, body.w, body.h),
        round,
        fill,
        Some(stroke),
    );
}

/// The box of a person, under its head.
pub(super) fn body_of(rect: Rect) -> Rect {
    let top = head_room();
    Rect {
        x: rect.x,
        y: rect.y + top,
        w: rect.w,
        h: (rect.h - top).max(1.0),
    }
}

/// A queue: a cylinder on its side, its round end facing right; drawn
/// as the upright one is, turned.
pub(super) fn paint_queue(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Stroke) {
    let rx = BOW.min(rect.w * 0.2).max(1.0);
    let ry = rect.h / 2.0;
    let cy = rect.y + ry;
    let (left, right) = (rect.x + rx, rect.x + rect.w - rx);
    canvas.ellipse(Layer::Frames, (left, cy), (rx, ry), fill, Some(stroke));
    if right > left {
        canvas.plain(|canvas| {
            canvas.rect(
                Layer::Frames,
                (left, rect.y, right - left, rect.h),
                0.0,
                fill,
                None,
            );
        });
        canvas.line(Layer::Frames, (left, rect.y), (right, rect.y), stroke);
        let bottom = rect.y + rect.h;
        canvas.line(Layer::Frames, (left, bottom), (right, bottom), stroke);
    }
    canvas.ellipse(Layer::Frames, (right, cy), (rx, ry), fill, Some(stroke));
}

/// A line's end on a queue's side moved onto its round end there, where
/// it meets the side off its middle: the end bows back from the box.
pub(super) fn onto_queue(rect: Rect, points: &mut [(f32, f32)], at_start: bool) {
    let n = points.len();
    if n < 2 {
        return;
    }
    let (at, next) = if at_start { (0, 1) } else { (n - 1, n - 2) };
    let (x, y) = points[at];
    if (points[next].1 - y).abs() > 0.5 {
        return;
    }
    let rx = BOW.min(rect.w * 0.2).max(1.0);
    let ry = rect.h / 2.0;
    let dy = (y - (rect.y + ry)) / ry;
    if dy.abs() >= 1.0 {
        return;
    }
    let bow = rx * (1.0 - dy * dy).sqrt();
    if (x - (rect.x + rect.w)).abs() < 0.5 {
        points[at].0 = rect.x + rect.w - rx + bow;
    } else if (x - rect.x).abs() < 0.5 {
        points[at].0 = rect.x + rx - bow;
    }
}

/// The words of a queue stay between its round ends.
pub(super) fn queue_area(rect: Rect) -> Rect {
    let rx = BOW.min(rect.w * 0.2).max(1.0);
    Rect {
        x: rect.x + rx,
        y: rect.y,
        w: (rect.w - 3.0 * rx).max(1.0),
        h: rect.h,
    }
}

/// How far an action's and a process's right side comes to a point, and
/// how far a process's left side takes one in.
pub(super) const NOTCH: f32 = 10.0;
/// How far a collection's second box lies behind the first, down and to
/// the right.
pub(super) const BEHIND: f32 = 4.0;

/// An action's outline: a box whose right side comes to a point.
pub(super) fn action(rect: Rect) -> [(f32, f32); 5] {
    let (x, y, r, b) = (rect.x, rect.y, rect.x + rect.w, rect.y + rect.h);
    let tip = (r - NOTCH).max(x);
    let cy = y + rect.h / 2.0;
    [(x, y), (tip, y), (r, cy), (tip, b), (x, b)]
}

/// A process's outline: an action's, its left side taking a point in.
pub(super) fn process(rect: Rect) -> [(f32, f32); 6] {
    let [a, b, c, d, e] = action(rect);
    let notch = NOTCH.min(rect.w / 2.0);
    [a, b, c, d, e, (rect.x + notch, rect.y + rect.h / 2.0)]
}

/// A collection: its box, and a second one behind it.
pub(super) fn paint_collections(
    canvas: &mut Canvas,
    rect: Rect,
    round: f32,
    fill: Paint,
    stroke: Stroke,
) {
    let front = front_of(rect);
    canvas.rect(
        Layer::Frames,
        (rect.x + BEHIND, rect.y + BEHIND, front.w, front.h),
        round,
        fill,
        Some(stroke),
    );
    canvas.rect(
        Layer::Frames,
        (front.x, front.y, front.w, front.h),
        round,
        fill,
        Some(stroke),
    );
}

/// A collection's front box, where its words stand.
pub(super) fn front_of(rect: Rect) -> Rect {
    Rect {
        w: (rect.w - BEHIND).max(1.0),
        h: (rect.h - BEHIND).max(1.0),
        ..rect
    }
}

/// Where an action's or a process's words stand: clear of its point and
/// of the point its left side takes in.
pub(super) fn arrow_area(rect: Rect, process: bool) -> Rect {
    let left = if process { NOTCH } else { 0.0 };
    Rect {
        x: rect.x + left,
        w: (rect.w - left - NOTCH).max(1.0),
        ..rect
    }
}

/// A line's end on an action's or a process's side moved onto its
/// outline there, where its right side comes to a point and a process's
/// left side takes one in: off the middle, the end reaches in.
pub(super) fn onto_arrow(rect: Rect, process: bool, points: &mut [(f32, f32)], at_start: bool) {
    let n = points.len();
    if n < 2 {
        return;
    }
    let (at, next) = if at_start { (0, 1) } else { (n - 1, n - 2) };
    let (x, y) = points[at];
    if (points[next].1 - y).abs() > 0.5 {
        return;
    }
    let half = rect.h / 2.0;
    let off = ((y - (rect.y + half)) / half).abs();
    if off >= 1.0 {
        return;
    }
    let notch = NOTCH.min(rect.w / 2.0);
    if (x - (rect.x + rect.w)).abs() < 0.5 {
        points[at].0 = rect.x + rect.w - notch * off;
    } else if process && (x - rect.x).abs() < 0.5 {
        points[at].0 = rect.x + notch * (1.0 - off);
    }
}

/// The band a figure of a description diagram (a boundary, a control, an
/// entity) takes between its stereotypes and its name, and where in it
/// its circle's middle lies.
pub(super) const FIGURE: f32 = 34.0;
const FIGURE_MIDDLE: f32 = 18.0;
const FIGURE_R: f32 = 12.0;
/// How far a boundary's bar stands left of its circle's middle.
const BAR: f32 = 29.0;

/// How wide a figure is: a boundary with its bar, the others a circle.
pub(super) fn figure_width(kind: Robust) -> f32 {
    match kind {
        Robust::Boundary => BAR + FIGURE_R,
        Robust::Control | Robust::Entity => 2.0 * FIGURE_R,
    }
}

/// A figure across `rect`, its band from `top`: a circle, with a bar at
/// its left tied to it (a boundary), an arrow head on its top (a
/// control) or a line under it (an entity), as PlantUML draws them.
pub(super) fn paint_figure(
    canvas: &mut Canvas,
    kind: Robust,
    rect: Rect,
    top: f32,
    fill: Paint,
    stroke: Stroke,
) {
    let left = rect.x + (rect.w - figure_width(kind)) / 2.0;
    let r = FIGURE_R;
    let cy = top + FIGURE_MIDDLE;
    let cx = match kind {
        Robust::Boundary => left + BAR,
        Robust::Control | Robust::Entity => left + r,
    };
    if kind == Robust::Boundary {
        canvas.line(Layer::Frames, (left, cy - r), (left, cy + r), stroke);
        canvas.line(Layer::Frames, (left, cy), (cx - r, cy), stroke);
    }
    canvas.ellipse(Layer::Frames, (cx, cy), (r, r), fill, Some(stroke));
    match kind {
        Robust::Control => {
            let head = [
                (cx - 4.0, cy - r),
                (cx + 2.0, cy - r - 5.0),
                (cx, cy - r),
                (cx + 2.0, cy - r + 5.0),
            ];
            let edge = Stroke::new(stroke.color, 1.0);
            canvas.polygon(Layer::Frames, &head, Some(stroke.color), Some(edge));
        }
        Robust::Entity => {
            let y = cy + r + 2.0;
            canvas.line(Layer::Frames, (cx - r, y), (cx + r, y), stroke);
        }
        Robust::Boundary => {}
    }
}

/// A business actor's stroke across its head, a chord low and to the
/// right, as PlantUML draws it.
pub(super) fn head_stroke(canvas: &mut Canvas, (cx, cy): (f32, f32), r: f32, stroke: Stroke) {
    let (near, far) = (0.243 * r, 0.97 * r);
    canvas.line(
        Layer::Frames,
        (cx - near, cy + far),
        (cx + far, cy - near),
        stroke,
    );
}

/// A business use case's stroke across the right end of its ellipse.
pub(super) fn end_stroke(canvas: &mut Canvas, rect: Rect, stroke: Stroke) {
    let (rx, ry) = (rect.w / 2.0, rect.h / 2.0);
    let (cx, cy) = (rect.x + rx, rect.y + ry);
    canvas.line(
        Layer::Frames,
        (cx + 0.92 * rx, cy - 0.349 * ry),
        (cx + 0.618 * rx, cy + 0.755 * ry),
        stroke,
    );
}

/// How far a stack's top edge reaches past its sides, at each end.
pub(super) const WING: f32 = 15.0;

/// A stack: a box open at its top, its top edge reaching past its sides,
/// as PlantUML 1.2026 draws it.
pub(super) fn paint_stack(
    canvas: &mut Canvas,
    rect: Rect,
    round: f32,
    fill: Paint,
    stroke: Stroke,
) {
    let body = stack_body(rect);
    canvas.plain(|canvas| {
        canvas.rect(
            Layer::Frames,
            (body.x, body.y, body.w, body.h),
            round,
            fill,
            None,
        );
    });
    // A flat bit of each wing stays past its arc.
    let r = round
        .min(body.w / 2.0)
        .min(body.h / 2.0)
        .clamp(0.0, WING / 2.0);
    let (left, top, right, bottom) = (body.x, body.y, body.x + body.w, body.y + body.h);
    let n = crate::svg::n;
    let arc = |sweep: u8, (x, y): (f32, f32)| {
        format!(" A{},{} 0 0 {sweep} {},{}", n(r), n(r), n(x), n(y))
    };
    let d = format!(
        "M{},{} L{},{}{} L{},{}{} L{},{}{} L{},{}{} L{},{}",
        n(rect.x),
        n(top),
        n(left - r),
        n(top),
        arc(1, (left, top + r)),
        n(left),
        n(bottom - r),
        arc(0, (left + r, bottom)),
        n(right - r),
        n(bottom),
        arc(0, (right, bottom - r)),
        n(right),
        n(top + r),
        arc(1, (right + r, top)),
        n(rect.x + rect.w),
        n(top),
    );
    canvas.path(
        Layer::Frames,
        &d,
        (rect.x, rect.y, rect.x + rect.w, rect.y + rect.h),
        None,
        Some(stroke),
    );
}

/// A stack's box, between the ends of its top edge, where its words and
/// what it holds stand.
pub(super) fn stack_body(rect: Rect) -> Rect {
    Rect {
        x: rect.x + WING,
        w: (rect.w - 2.0 * WING).max(1.0),
        ..rect
    }
}

/// A storage: a box whose corners round 35 each way, as far as half its
/// width and half its height allow, apart: a pill, or an ellipse where
/// it is narrow, as PlantUML 1.2026 draws it.
pub(super) fn paint_storage(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Option<Stroke>) {
    let (rx, ry) = (35.0_f32.min(rect.w / 2.0), 35.0_f32.min(rect.h / 2.0));
    let n = crate::svg::n;
    let (left, top, right, bottom) = (rect.x, rect.y, rect.x + rect.w, rect.y + rect.h);
    let arc = |(x, y): (f32, f32)| format!(" A{},{} 0 0 1 {},{}", n(rx), n(ry), n(x), n(y));
    // A side as long as nothing is left out, or a sketch would spike there.
    let side = |from: (f32, f32), to: (f32, f32)| match (to.0 - from.0).abs()
        + (to.1 - from.1).abs()
        > 0.5
    {
        true => format!(" L{},{}", n(to.0), n(to.1)),
        false => String::new(),
    };
    let d = format!(
        "M{},{}{}{}{}{}{}{}{}{} Z",
        n(left + rx),
        n(top),
        side((left + rx, top), (right - rx, top)),
        arc((right, top + ry)),
        side((right, top + ry), (right, bottom - ry)),
        arc((right - rx, bottom)),
        side((right - rx, bottom), (left + rx, bottom)),
        arc((left, bottom - ry)),
        side((left, bottom - ry), (left, top + ry)),
        arc((left + rx, top)),
    );
    canvas.path(Layer::Frames, &d, (left, top, right, bottom), fill, stroke);
}

/// How far down a frame holding nothing keeps its words, under its
/// corner ([`frame_corner`]).
pub(super) const CORNER: f32 = 10.0;

/// A frame's corner, in which its name stands where it holds others: a
/// third of its width, as PlantUML 1.2026 draws it on one holding
/// nothing.
pub(super) fn frame_corner(canvas: &mut Canvas, rect: Rect, stroke: Stroke) {
    let w = rect.w / 3.0;
    let points = [
        (rect.x + w, rect.y),
        (rect.x + w, rect.y + 5.0),
        (rect.x + w - 7.0, rect.y + 12.0),
        (rect.x, rect.y + 12.0),
    ];
    canvas.polyline(Layer::Frames, &points, stroke);
}
