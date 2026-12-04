//! Sequence diagram shape primitives: stereotypes, participant icons,
//! note cards, destroy crosses, group tabs and span helpers.

use super::*;

/// A column's spot and stereotype, side by side and centered on `cx`, with
/// their top at `top`.
pub(super) fn stereotype(canvas: &mut Canvas, col: &Column, cx: f32, top: f32) {
    let Some(spot) = &col.spot else {
        canvas.text(Layer::Front, &col.stereo, (cx, top), Align::Center);
        return;
    };
    let left = cx - col.stereo_w / 2.0;
    let r = spot.size / 2.0;
    let middle = top + col.stereo_h / 2.0;
    canvas.ellipse(
        Layer::Front,
        (left + r, middle),
        (r, r),
        spot.fill,
        Some(Stroke::new(col.look.border, 1.0)),
    );
    canvas.text(
        Layer::Front,
        &spot.letter,
        (left + r, middle - spot.letter.height / 2.0),
        Align::Center,
    );
    canvas.text(
        Layer::Front,
        &col.stereo,
        (
            left + spot.size + SPOT_GAP,
            middle - col.stereo.height / 2.0,
        ),
        Align::Left,
    );
}

/// Room for something `width` wide over columns `lo..=hi`.
pub(super) fn over(space: &mut Space, lo: usize, hi: usize, width: f32) {
    if lo == hi {
        space.before(lo, width / 2.0 + 5.0);
        space.after(lo, width / 2.0 + 5.0);
    } else {
        space.need(lo, hi, width - 2.0 * OVER);
        space.before(lo, OVER + 5.0);
        space.after(hi, OVER + 5.0);
    }
}

/// Left edge and width of something `width` wide over columns `lo..=hi`.
pub(super) fn over_span(x: &[f32], lo: usize, hi: usize, width: f32) -> (f32, f32) {
    if lo == hi {
        (x[lo] - width / 2.0, width)
    } else {
        let span = x[hi] - x[lo] + 2.0 * OVER;
        let w = span.max(width);
        ((x[lo] + x[hi]) / 2.0 - w / 2.0, w)
    }
}

/// The tab with a cut corner that names a frame.
pub(super) fn tab(x: f32, y: f32, w: f32, h: f32) -> [(f32, f32); 5] {
    [
        (x, y),
        (x + w, y),
        (x + w, y + h - 6.0),
        (x + w - 6.0, y + h),
        (x, y + h),
    ]
}

pub(super) fn cross(canvas: &mut Canvas, (x, y): (f32, f32), stroke: Stroke) {
    let s = Stroke {
        dash: None,
        ..stroke
    };
    canvas.line(Layer::Front, (x - 4.0, y - 4.0), (x + 4.0, y + 4.0), s);
    canvas.line(Layer::Front, (x - 4.0, y + 4.0), (x + 4.0, y - 4.0), s);
}

pub(super) fn keyword(kind: GroupKind, line: usize) -> Text {
    Text {
        value: kind.keyword().into(),
        line,
        col: None,
    }
}

pub(super) fn note_size(shape: NoteShape, text: &Block) -> (f32, f32) {
    let h = text.height + 10.0;
    match shape {
        NoteShape::Note => (text.width + 22.0, h),
        NoteShape::Hexagon => (text.width + 26.0, h),
        NoteShape::Rectangle => (text.width + 12.0, h),
    }
}

pub(super) fn draw_note(
    canvas: &mut Canvas,
    skin: &Skin,
    shape: NoteShape,
    (x, y, w, h): (f32, f32, f32, f32),
    text: &Block,
    fill: Paint,
    gradient: Option<color::Gradient>,
) {
    let look = &skin.note;
    let stroke = Some(Stroke::new(look.border, look.thickness));
    let text_x = canvas.gradient(gradient, |canvas| match shape {
        NoteShape::Note => {
            let fold = 10.0;
            let d = format!(
                "M{},{} L{},{} L{},{} L{},{} L{},{} Z",
                n(x),
                n(y),
                n(x),
                n(y + h),
                n(x + w),
                n(y + h),
                n(x + w),
                n(y + fold),
                n(x + w - fold),
                n(y)
            );
            canvas.path(Layer::Front, &d, (x, y, x + w, y + h), fill, stroke);
            let corner = format!(
                "M{},{} L{},{} L{},{}",
                n(x + w - fold),
                n(y),
                n(x + w - fold),
                n(y + fold),
                n(x + w),
                n(y + fold)
            );
            canvas.path(Layer::Front, &corner, (x, y, x + w, y + h), fill, stroke);
            x + 6.0
        }
        NoteShape::Hexagon => {
            let inset = 8.0;
            canvas.polygon(
                Layer::Front,
                &[
                    (x, y + h / 2.0),
                    (x + inset, y),
                    (x + w - inset, y),
                    (x + w, y + h / 2.0),
                    (x + w - inset, y + h),
                    (x + inset, y + h),
                ],
                fill,
                stroke,
            );
            x + 13.0
        }
        NoteShape::Rectangle => {
            canvas.rect(Layer::Front, (x, y, w, h), 0.0, fill, stroke);
            x + 6.0
        }
    });
    canvas.text_across(
        Layer::Front,
        text,
        (text_x, y + 5.0),
        Align::Left,
        (x + 1.0, x + w - 1.0),
    );
}

/// The icons of actor, boundary, control, entity and database, with their
/// top at `top` and their middle at `cx`.
pub(super) fn draw_icon(
    canvas: &mut Canvas,
    shape: Shape,
    actor_style: crate::actors::ActorStyle,
    cx: f32,
    top: f32,
    look: &Look,
) {
    let stroke = Stroke::new(look.border, look.thickness.max(0.5));
    let fill = look.fill;
    let t = top;
    match shape {
        Shape::Actor if actor_style != crate::actors::ActorStyle::Stickman => {
            actor_style.paint(canvas, Layer::Front, cx, t, fill, stroke);
        }
        Shape::Actor => {
            canvas.ellipse(Layer::Front, (cx, t + 8.5), (8.0, 8.0), fill, Some(stroke));
            let d = format!(
                "M{x},{a} L{x},{b} M{l},{c} L{r},{c} M{x},{b} L{l},{e} M{x},{b} L{r},{e}",
                x = n(cx),
                a = n(t + 16.5),
                b = n(t + 35.5),
                c = n(t + 22.5),
                e = n(t + 49.5),
                l = n(cx - 13.0),
                r = n(cx + 13.0),
            );
            canvas.path(
                Layer::Front,
                &d,
                (cx - 13.0, t, cx + 13.0, t + 50.0),
                None,
                Some(stroke),
            );
        }
        Shape::Boundary => {
            let l = cx - 17.0;
            canvas.line(Layer::Front, (l, t + 1.0), (l, t + 23.0), stroke);
            canvas.line(Layer::Front, (l, t + 12.0), (cx - 6.0, t + 12.0), stroke);
            canvas.ellipse(
                Layer::Front,
                (cx + 5.0, t + 12.0),
                (11.0, 11.0),
                fill,
                Some(stroke),
            );
        }
        Shape::Control => {
            canvas.ellipse(
                Layer::Front,
                (cx, t + 14.0),
                (11.0, 11.0),
                fill,
                Some(stroke),
            );
            canvas.polyline(
                Layer::Front,
                &[(cx + 4.0, t), (cx - 2.0, t + 3.0), (cx + 4.0, t + 6.0)],
                stroke,
            );
        }
        Shape::Entity => {
            canvas.ellipse(
                Layer::Front,
                (cx, t + 12.0),
                (11.0, 11.0),
                fill,
                Some(stroke),
            );
            canvas.line(
                Layer::Front,
                (cx - 11.0, t + 26.0),
                (cx + 11.0, t + 26.0),
                stroke,
            );
        }
        Shape::Database => {
            let (l, r) = (cx - 15.0, cx + 15.0);
            let d = format!(
                "M{l},{a} L{l},{b} A15,5 0 0 0 {r},{b} L{r},{a}",
                l = n(l),
                r = n(r),
                a = n(t + 5.0),
                b = n(t + 33.0),
            );
            canvas.path(Layer::Front, &d, (l, t, r, t + 38.0), fill, Some(stroke));
            canvas.ellipse(Layer::Front, (cx, t + 5.0), (15.0, 5.0), fill, Some(stroke));
        }
        _ => {}
    }
}

/// The participants an item refers to.
pub(super) fn participants_of(item: &Item) -> Vec<usize> {
    let ends = |m: &Message| {
        [m.from, m.to]
            .into_iter()
            .filter_map(|e| match e {
                End::Participant(p) => Some(p),
                _ => None,
            })
            .collect()
    };
    match item {
        Item::Message(m) => ends(m),
        Item::Note(note) => match note.place {
            NotePlace::LeftOf(p) | NotePlace::RightOf(p) => vec![p],
            NotePlace::Over(a, b) => vec![a, b],
            _ => Vec::new(),
        },
        Item::Ref { over, .. } => over.clone(),
        Item::Activate { participant, .. }
        | Item::Deactivate { participant, .. }
        | Item::Destroy { participant, .. } => vec![*participant],
        _ => Vec::new(),
    }
}
