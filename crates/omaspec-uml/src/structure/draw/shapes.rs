//! The outlines of a person, a queue, an action, a process and a
//! collection, as PlantUML's `person`, `queue`, `action`, `process` and
//! `collections` draw them, and where their words go.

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
