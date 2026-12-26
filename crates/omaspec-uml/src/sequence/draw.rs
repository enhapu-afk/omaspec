//! Lays out a parsed sequence diagram and draws it as SVG.
//!
//! First every text is measured. The columns' places then follow from
//! the space each element needs between two lifelines or beside one, in
//! a single pass from left to right. Last the items are drawn from top to
//! bottom; frames, lifelines and activation bars are closed as their end
//! comes, dividers and titles once the width is known.

use super::skin::{Look, MessageAlign, Skin};
use super::{
    Diagram, End, GroupKind, Head, Item, Mark, Message, Note, NotePlace, NoteShape, Shape, Side,
    Text,
};
use crate::Declined;
use crate::annotations::Annotations;
use crate::color::{self, Color, Paint};
use crate::map::{Map, Step};
use crate::svg::{Align, Canvas, Layer, Stroke, n};
use crate::text::{self, Block, Family, Font};

mod layout;
mod message;
mod names;
mod paint;
mod parts;
mod room;
mod shapes;
#[cfg(test)]
mod tests;

use shapes::*;

/// Space around the drawing.
const MARGIN: f32 = 10.0;
/// Between two heads.
const HEAD_GAP: f32 = 10.0;
/// Inside a participant box, around its text.
const HEAD_PAD: f32 = 7.0;
/// A message's text starts this far from the arrow's left end.
const TEXT_INSET: f32 = 7.0;
/// What a message between two lifelines needs besides its text.
const MESSAGE_ROOM: f32 = 26.0;
/// Width of a self message's loop and its height.
const LOOP_WIDTH: f32 = 30.0;
const LOOP_HEIGHT: f32 = 13.0;
/// Width of an activation bar and the shift of a nested one.
const BAR: f32 = 10.0;
const BAR_SHIFT: f32 = 5.0;
/// How far a note or reference over participants reaches past their lifelines.
const OVER: f32 = 15.0;
/// A frame's margin around what it holds.
const FRAME: f32 = 10.0;
/// What the words of a delay keep from a lifeline beside them.
const DELAY_ROOM: f32 = 8.0;
/// Between a page's feet and the next page's title or heads.
const PAGE_GAP: f32 = 30.0;

/// How far the boxes around `b` (Teoz's box inside a box) keep it in on
/// the left and on the right: their padding, where they end at the same
/// column as it does.
fn inset(boxes: &[BoxPlace], b: &BoxPlace, padding: f32) -> (f32, f32) {
    let count = |same: &dyn Fn(&BoxPlace) -> bool| {
        boxes
            .iter()
            .filter(|o| o.depth < b.depth && same(o))
            .count() as f32
            * padding
    };
    (count(&|o| o.first == b.first), count(&|o| o.last == b.last))
}

/// Where one page ends and the next begins (`newpage`), from the top down.
#[derive(Clone, Copy)]
struct PageBreak {
    /// Where the lifelines stop.
    end: f32,
    /// Under the feet of the page that ends.
    below: f32,
    /// Where the next page's boxes start, under its title.
    top: f32,
    /// Where the lifelines start again, under the heads.
    resume: f32,
}

/// What interrupts a lifeline.
#[derive(Clone, Copy)]
enum Break {
    /// A delay, dotted, with where its words stand over the lifelines.
    Delay(Option<[f32; 4]>),
    /// The gap between two pages, where it does not run.
    Page,
}
/// How far a `rect` reaches past what it holds.
const RECT_PAD: f32 = 8.0;
/// Between two notes at one height.
const NOTE_GAP: f32 = 10.0;
/// Arrow heads.
const HEAD_LENGTH: f32 = 10.0;
const HEAD_HALF: f32 = 4.0;

pub fn draw(d: &Diagram) -> Result<String, Declined> {
    draw_mapped(d).map(|(svg, _)| svg)
}

/// The SVG, and where its messages are in it.
pub fn draw_mapped(d: &Diagram) -> Result<(String, Map), Declined> {
    let skin = Skin::from_params(&d.frame.skinparams)?;
    let (mut drawer, mut canvas) = laid(d, &skin)?;
    let map = Map {
        messages: std::mem::take(&mut drawer.steps),
        notes: std::mem::take(&mut drawer.note_steps),
        grounds: std::mem::take(&mut drawer.grounds),
        heads: if drawer.band.is_some() {
            std::mem::take(&mut drawer.heads)
        } else {
            Vec::new()
        },
        bands: drawer.band.into_iter().collect(),
        ..Map::default()
    };
    let map = canvas.place(map, MARGIN);
    Ok((canvas.finish(MARGIN, skin.background), map))
}

/// `d` drawn, and drawn again with the room the drawing found it lacks
/// ([`room`]): the drawer as it last drew, and what it drew on.
fn laid<'a>(d: &'a Diagram, skin: &'a Skin) -> Result<(Drawer<'a>, Canvas), Declined> {
    let canvas = || {
        let mut canvas = Canvas::new(&skin.font_name, skin.monochrome);
        canvas.page_gradient(skin.page_gradient);
        // Its elements named, the picture drawn as a whole: a play lifts
        // its veil message by message, no box glides (docs/adr/0037).
        canvas.whole();
        canvas.sketch(skin.sketch);
        canvas.shadows(skin.shadow);
        canvas.faces(&skin.faces);
        canvas
    };
    // Its words are measured once; each drawing starts from them.
    let measured = Drawer::new(d, skin, canvas().family())?;
    let mut extra = room::Extra::default();
    let mut pass = 1;
    let mut short = f32::INFINITY;
    loop {
        let mut canvas = canvas();
        let mut drawer = measured.clone();
        drawer.extra = extra.clone();
        drawer.place();
        drawer.run(&mut canvas);
        let more = drawer.crowded();
        // Done when nothing lacks room, or when the room asked for last
        // took nothing away from what lacks it.
        if more.is_empty() || pass >= room::PASSES || more.short >= short - 0.01 {
            return Ok((drawer, canvas));
        }
        short = more.short;
        extra.extend(more);
        pass += 1;
    }
}

/// The font of a message's number: the arrows' words'; in a circle
/// (Mermaid's) a little smaller, in the color that reads best on the
/// circle, which the message's arrow color fills.
fn number_font(skin: &Skin, circled: bool, color: Option<Color>) -> Font {
    if !circled {
        return skin.arrow_font;
    }
    let fill = color.unwrap_or(skin.arrow);
    let ink = [Color::WHITE, Color::BLACK]
        .into_iter()
        .max_by(|a, b| a.contrast(fill).total_cmp(&b.contrast(fill)))
        .unwrap_or(Color::WHITE);
    Font {
        size: (skin.arrow_font.size - 2.0).max(8.0),
        color: ink,
        ..skin.arrow_font
    }
}

/// The radius of the circle a message's `number` stands in (Mermaid's).
fn circle_radius(number: &Block) -> f32 {
    (number.width / 2.0 + 3.0).max(number.height / 2.0).max(7.0)
}

fn measure(text: &Text, font: Font, family: Family) -> Result<Block, Declined> {
    text::block(&text.value, font, family).map_err(|e| Declined::at(text.line, e))
}

fn measure_opt(text: Option<&Text>, font: Font, family: Family) -> Result<Block, Declined> {
    text.map_or(Ok(Block::empty()), |t| measure(t, font, family))
}

/// `[label]`, as groups show their condition.
fn bracketed(text: Option<&Text>, font: Font, family: Family) -> Result<Block, Declined> {
    match text {
        Some(t) => measure(
            &Text {
                value: format!("[{}]", t.value),
                line: t.line,
                col: None,
            },
            font,
            family,
        ),
        None => Ok(Block::empty()),
    }
}

fn paint_at(value: Option<&String>, line: usize) -> Result<Option<Paint>, Declined> {
    value
        .map(|v| color::parse(v).map_err(|e| Declined::at(line, e)))
        .transpose()
}

fn fill_at(
    value: Option<&String>,
    line: usize,
) -> Result<Option<(Paint, Option<color::Gradient>)>, Declined> {
    value
        .map(|v| color::parse_fill(v).map_err(|e| Declined::at(line, e)))
        .transpose()
}

fn solid_at(value: Option<&String>, line: usize) -> Result<Option<Color>, Declined> {
    match paint_at(value, line)? {
        Some(None) => Err(Declined::at(line, "an arrow cannot be transparent")),
        Some(Some(c)) => Ok(Some(c)),
        None => Ok(None),
    }
}

/// A fill mixed onto `background` when it is translucent. Opaque colors
/// stay as written; a fully transparent one is no fill. The picture has
/// no fill-opacity, so a Mermaid `rgba` highlight is baked here.
fn blended(value: &str, line: usize, background: Paint) -> Result<Paint, Declined> {
    let (paint, alpha) = color::parse_ink(value).map_err(|e| Declined::at(line, e))?;
    Ok(match paint {
        Some(color) if alpha == 255 => Some(color),
        Some(color) if alpha > 0 => {
            let onto = background.unwrap_or(Color::WHITE);
            Some(onto.mix(color, f32::from(alpha) / 255.0))
        }
        _ => None,
    })
}

/// A participant drawn as a column.
#[derive(Clone)]
struct Column {
    /// Zero-based line of the source that declares or first uses it.
    line: usize,
    shape: Shape,
    label: Block,
    stereo: Block,
    spot: Option<SpotMark>,
    /// The line the spot and the stereotype share.
    stereo_w: f32,
    stereo_h: f32,
    look: Look,
    width: f32,
    height: f32,
    /// The item of the message that creates it, if it is created later.
    created_by: Option<usize>,
    /// Followed on a click on its head.
    link: Option<crate::text::Link>,
}

/// A stereotype's spot as drawn: its letter in a circle.
#[derive(Clone)]
struct SpotMark {
    letter: Block,
    fill: Paint,
    size: f32,
}

/// The spot's green when its color is not written, as PlantUML's.
const SPOT_GREEN: Color = Color::hex(0xADD1B2);
/// Between a spot and its stereotype.
const SPOT_GAP: f32 = 4.0;

impl Column {
    fn half(&self) -> f32 {
        self.width / 2.0
    }
}

/// What was measured for an item.
#[derive(Clone)]
enum Measured {
    Message {
        text: Block,
        number: Block,
        color: Option<Color>,
    },
    Note {
        text: Block,
        width: f32,
        height: f32,
        fill: Paint,
        gradient: Option<color::Gradient>,
    },
    Group {
        header: Block,
        label: Block,
        /// The tab's color, and the one behind the first part.
        tab: Paint,
        fill: Paint,
    },
    Else {
        label: Block,
        /// The color behind this part.
        fill: Paint,
    },
    Label(Block),
    Ref {
        text: Block,
        header: Block,
        fill: Paint,
        gradient: Option<color::Gradient>,
    },
    Activate {
        fill: Paint,
    },
    /// A `rect` highlight, already mixed onto the page background.
    Rect {
        fill: Paint,
    },
    Nothing,
}

/// Size of the drawn icon of the shapes that have one.
fn icon(shape: Shape, actor_style: crate::actors::ActorStyle) -> Option<(f32, f32)> {
    match shape {
        Shape::Actor => Some(actor_style.sequence_size()),
        Shape::Boundary => Some((34.0, 24.0)),
        Shape::Control => Some((24.0, 26.0)),
        Shape::Entity => Some((24.0, 28.0)),
        Shape::Database => Some((30.0, 38.0)),
        _ => None,
    }
}

/// The room each column needs to its neighbours and the edges.
struct Space {
    into: Vec<Vec<(usize, f32)>>,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Space {
    fn new(n: usize) -> Space {
        Space {
            into: vec![Vec::new(); n],
            left: vec![0.0; n],
            right: vec![0.0; n],
        }
    }

    /// Lifelines `a` and `b` at least `d` apart.
    fn need(&mut self, a: usize, b: usize, d: f32) {
        if a != b {
            self.into[a.max(b)].push((a.min(b), d));
        }
    }

    /// `d` free on the left of column `i`.
    fn before(&mut self, i: usize, d: f32) {
        if i > 0 {
            self.need(i - 1, i, d);
        }
        self.left[i] = self.left[i].max(d);
    }

    /// `d` free on the right of column `i`.
    fn after(&mut self, i: usize, d: f32) {
        if i + 1 < self.into.len() {
            self.need(i, i + 1, d);
        }
        self.right[i] = self.right[i].max(d);
    }

    /// The lifelines' places and the right edge.
    fn solve(&self) -> (Vec<f32>, f32) {
        let mut x: Vec<f32> = Vec::with_capacity(self.into.len());
        for (i, into) in self.into.iter().enumerate() {
            let at = into
                .iter()
                .map(|&(j, d)| x[j] + d)
                .fold(self.left[i], f32::max);
            x.push(at);
        }
        let right = x
            .iter()
            .zip(&self.right)
            .map(|(x, r)| x + r)
            .fold(0.0, f32::max);
        (x, right)
    }
}

/// A box around participants, by columns.
#[derive(Clone)]
struct BoxPlace {
    /// Which of the diagram's boxes it is ([`names::Names::group_box`]).
    of: usize,
    /// Zero-based line of the source that opens this box.
    line: usize,
    first: usize,
    last: usize,
    title: Block,
    look: Look,
    /// How many boxes stand around it.
    depth: usize,
}

/// An activation bar.
#[derive(Clone)]
struct Bar {
    column: usize,
    depth: usize,
    start: f32,
    end: f32,
    fill: Paint,
    /// The line that opened it.
    line: usize,
}

#[derive(Clone)]
struct OpenGroup {
    top: f32,
    header: Block,
    label: Block,
    /// The tab's color, and the one behind the first part.
    tab: Paint,
    fill: Paint,
    /// The line that opens it.
    line: usize,
    /// Its element's name ([`names::Names::item`]).
    part: String,
    /// Each `else`: where, its words and its line.
    elses: Vec<(f32, Block, usize)>,
    /// The color behind each `else`'s part.
    else_fills: Vec<Paint>,
    /// What it holds, left and right.
    lo: f32,
    hi: f32,
    /// The lifelines its items stand by, the first and the last.
    cols: Option<(usize, usize)>,
    /// Whether it holds a message from or to the picture's left edge, and
    /// its right edge: there it reaches the edge, no further.
    edge: [bool; 2],
}

#[derive(Clone)]
struct Drawer<'a> {
    d: &'a Diagram,
    skin: &'a Skin,
    /// Each element by its name from the source (docs/adr/0037), and
    /// each column's participant's.
    names: names::Names,
    column_names: Vec<String>,
    cols: Vec<Column>,
    col_of: Vec<Option<usize>>,
    measured: Vec<Measured>,
    boxes: Vec<BoxPlace>,
    /// Extra room beside a column's head, for boxes.
    pad_left: Vec<f32>,
    pad_right: Vec<f32>,
    annotations: Annotations,
    /// Labels that the drawing must be wide enough for.
    min_width: f32,

    x: Vec<f32>,
    right_edge: f32,

    y: f32,
    open_bars: Vec<Vec<(f32, Paint, usize)>>,
    bars: Vec<Bar>,
    life_start: Vec<f32>,
    life_end: Vec<Option<f32>>,
    head_drawn: Vec<bool>,
    /// Each delay, from where to where down, and where its words stand
    /// over the lifelines when no room between two holds them: the dotted
    /// lifelines stop at them.
    delays: Vec<(f32, f32, Option<[f32; 4]>)>,
    /// The breaks between pages (`newpage`).
    pages: Vec<PageBreak>,
    /// Teoz's anchors (`{start} A -> B`): the height of each one's arrow
    /// and the middle of it, where a duration from it stands.
    anchors: std::collections::HashMap<String, (f32, f32)>,
    groups: Vec<OpenGroup>,
    dividers: Vec<(f32, Block, usize, String)>,
    /// The arrow height of the last message and its columns, while only
    /// activations follow it.
    last_arrow: Option<(f32, [Option<usize>; 2])>,
    /// Notes stand between the last arrow and here.
    noted: bool,
    /// Where the last message or note began, for the ones a `&` or a `/`
    /// puts beside it.
    level: Option<Level>,
    /// By item: whether it stands at the height of the one before
    /// ([`beside`]).
    beside: Vec<bool>,
    /// Each message's arrow and band, for the map.
    steps: Vec<Step>,
    /// Each note of its own, a step of a play without an arrow, for the
    /// map's [`Map::notes`].
    note_steps: Vec<Step>,
    /// The boxes with a fill, for the map.
    grounds: Vec<crate::map::Ground>,
    /// The participants' heads at the top, and the boxes' titles over
    /// them, over the lifelines: what a pane keeps in sight
    /// ([`crate::map::Map::bands`]).
    band: Option<crate::map::Band>,
    /// The participants at the top and the names of the boxes, each on
    /// its own, for the map.
    heads: Vec<crate::map::Heading>,
    /// `rect` highlights open at the top, closed into [`Self::highlights`].
    open_rects: Vec<OpenRect>,
    /// Closed highlights, inner ones first. Drawn back to front.
    highlights: Vec<Highlight>,
    /// Where the lifelines that are not destroyed end.
    bottom: f32,
    /// The frames and the notes beside lifelines as drawn ([`room`]).
    drawn: room::Drawn,
    /// Room the columns keep beyond what the items ask for, found by
    /// drawing ([`room`]).
    extra: room::Extra,
}

/// The height messages and notes share: one line, and each `&` or `/`
/// line after it.
#[derive(Clone, Copy)]
struct Level {
    /// Where the first of them began.
    top: f32,
    /// From there down to the arrows, under the tallest of their texts.
    drop: f32,
}

/// By item, whether it stands at the height of the one before: a message
/// or a note with `&` or `/`. A note that would lie on a note of that
/// height (both over one participant, or one of them across them all)
/// does not: it stands below, where it can be read.
fn beside(d: &Diagram, col_of: &[Option<usize>], n: usize) -> Vec<bool> {
    let col = |p: usize| col_of.get(p).copied().flatten().unwrap_or(0);
    // Three places to each column: left of its lifeline, on it, right of it.
    let mut row: Vec<(usize, usize)> = Vec::new();
    d.items
        .iter()
        .map(|item| match item {
            Item::Note(note) => {
                let span = match note.place {
                    NotePlace::LeftOf(p) => (3 * col(p), 3 * col(p)),
                    NotePlace::RightOf(p) => (3 * col(p) + 2, 3 * col(p) + 2),
                    NotePlace::Over(a, b) => {
                        let (a, b) = (col(a), col(b));
                        (3 * a.min(b) + 1, 3 * a.max(b) + 1)
                    }
                    NotePlace::Across => (0, 3 * n.saturating_sub(1) + 2),
                    // Beside its message, whose height it has anyway.
                    NotePlace::Message(_) => return note.together,
                };
                let fits = note.together && row.iter().all(|old| old.1 < span.0 || span.1 < old.0);
                if !fits {
                    row.clear();
                }
                row.push(span);
                fits
            }
            Item::Message(m) => {
                if !m.together {
                    row.clear();
                }
                m.together
            }
            Item::Activate { .. } | Item::Deactivate { .. } | Item::Destroy { .. } => false,
            _ => {
                row.clear();
                false
            }
        })
        .collect()
}

/// The columns a note covers, and how far it reaches past the first to
/// the left and past the last to the right.
struct Reach {
    lo: usize,
    hi: usize,
    left: f32,
    right: f32,
}

/// A `rect` waiting for its `end`.
#[derive(Clone)]
struct OpenRect {
    top: f32,
    fill: Paint,
    /// What it holds, left and right.
    lo: f32,
    hi: f32,
}

/// One closed `rect`: as wide as what it holds, with [`RECT_PAD`] around,
/// or across the participant band when it holds nothing.
#[derive(Clone)]
struct Highlight {
    top: f32,
    bottom: f32,
    left: f32,
    right: f32,
    fill: Paint,
}

impl<'a> Drawer<'a> {
    fn new(d: &'a Diagram, skin: &'a Skin, family: Family) -> Result<Self, Declined> {
        // Which participants the items use, and the messages that create them.
        let mut used = vec![false; d.participants.len()];
        let mut created_by: Vec<Option<usize>> = vec![None; d.participants.len()];
        for (k, item) in d.items.iter().enumerate() {
            for p in participants_of(item) {
                if let Some(u) = used.get_mut(p) {
                    *u = true;
                }
            }
            if let Item::Message(m) = item
                && m.creates
                && let End::Participant(p) = m.to
                && let Some(slot) = created_by.get_mut(p)
            {
                *slot = Some(k);
            }
        }

        let mut cols = Vec::new();
        let mut col_of = vec![None; d.participants.len()];
        for (i, p) in d.participants.iter().enumerate() {
            if d.hide_unlinked && !used[i] {
                continue;
            }
            let mut look = *skin.look(p.shape);
            if let Some((fill, gradient)) = fill_at(p.color.as_ref(), p.line)? {
                look.fill = fill;
                look.gradient = gradient;
            }
            // `skinparam sequenceParticipant underline`: each line of it.
            let value = if skin.participant_underline {
                // Each line, broken by a line of its own or by `\n`.
                p.label
                    .replace("\\n", "\n")
                    .split('\n')
                    .map(|line| format!("<u>{line}</u>"))
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                p.label.clone()
            };
            let label = measure(
                &Text {
                    value,
                    line: p.line,
                    col: None,
                },
                look.font,
                family,
            )?;
            // In its head's color, where stereotypes have none of their own.
            let stereo_font = match skin.stereotype_colored {
                true => skin.stereotype_font,
                false => Font {
                    color: look.font.color,
                    ..skin.stereotype_font
                },
            };
            let stereo = match &p.stereotype {
                Some(s) => measure(
                    &Text {
                        value: if skin.guillemet {
                            format!("«{s}»")
                        } else if p.stereotype_spaced {
                            format!("<< {s} >>")
                        } else {
                            format!("<<{s}>>")
                        },
                        line: p.line,
                        col: None,
                    },
                    stereo_font,
                    family,
                )?,
                None => Block::empty(),
            };
            let spot = match &p.spot {
                Some(spot) => {
                    let font = Font {
                        italic: false,
                        ..skin.stereotype_font
                    }
                    .bold();
                    let letter = measure(
                        &Text {
                            value: spot.letter.to_string(),
                            line: p.line,
                            col: None,
                        },
                        font,
                        family,
                    )?;
                    let fill = paint_at(spot.color.as_ref(), p.line)?.unwrap_or(Some(SPOT_GREEN));
                    let size = letter.width.max(letter.height) + 4.0;
                    Some(SpotMark { letter, fill, size })
                }
                None => None,
            };
            let (stereo_w, stereo_h) = match &spot {
                Some(spot) if stereo.is_empty() => (spot.size, spot.size),
                Some(spot) => (
                    spot.size + SPOT_GAP + stereo.width,
                    spot.size.max(stereo.height),
                ),
                None => (stereo.width, stereo.height),
            };
            let text_w = label.width.max(stereo_w);
            let text_h = label.height + stereo_h;
            let (width, height) = match (p.shape, icon(p.shape, skin.actor_style)) {
                (_, Some((w, h))) => (w.max(text_w), h + 3.0 + text_h),
                (Shape::Collections, _) => {
                    (text_w + 2.0 * HEAD_PAD + 4.0, text_h + 2.0 * HEAD_PAD + 4.0)
                }
                (Shape::Queue, _) => (text_w + 2.0 * HEAD_PAD + 10.0, text_h + 2.0 * HEAD_PAD),
                _ => (text_w + 2.0 * HEAD_PAD, text_h + 2.0 * HEAD_PAD),
            };
            col_of[i] = Some(cols.len());
            cols.push(Column {
                line: p.line,
                shape: p.shape,
                label,
                stereo,
                spot,
                stereo_w,
                stereo_h,
                look,
                width,
                height,
                created_by: created_by[i],
                link: p.link.clone(),
            });
        }
        if cols.is_empty() {
            // A diagram of nothing is empty, whatever type it would become;
            // PlantUML shows its welcome instead. A title, a header or a
            // legend alone PlantUML draws, so the Java PlantUML may.
            let f = &d.frame;
            let words = f.title.is_some()
                || f.header.is_some()
                || f.footer.is_some()
                || f.caption.is_some()
                || f.legend.is_some()
                || f.mainframe.is_some();
            let (reason, refused) = match (d.items.is_empty(), words) {
                (true, false) => ("the diagram is empty", true),
                (true, true) => (
                    "the diagram has nothing but its title, header or legend yet",
                    false,
                ),
                (false, _) => ("a sequence diagram needs a participant", false),
            };
            return Err(Declined {
                line: None,
                reason: reason.into(),
                refused,
            });
        }

        let mut measured = Vec::with_capacity(d.items.len());
        for item in &d.items {
            measured.push(match item {
                Item::Message(m) => {
                    let color = solid_at(m.arrow.color.as_ref(), m.line)?;
                    Measured::Message {
                        text: match (skin.max_message_size, &m.text) {
                            // `skinparam maxMessageSize`: wrapped at its spaces.
                            (Some(width), Some(t)) => {
                                text::wrapped(&t.value, skin.arrow_font, family, width)
                                    .map_err(|e| Declined::at(t.line, e))?
                            }
                            _ => measure_opt(m.text.as_ref(), skin.arrow_font, family)?,
                        },
                        number: match &m.number {
                            Some(number) => measure(
                                &Text {
                                    value: number.clone(),
                                    line: m.line,
                                    col: None,
                                },
                                number_font(skin, d.numbers_circled, color),
                                family,
                            )?,
                            None => Block::empty(),
                        },
                        color,
                    }
                }
                Item::Note(note) => {
                    let text = measure(&note.text, skin.note.font, family)?;
                    let (width, height) = note_size(note.shape, &text);
                    let (fill, gradient) = fill_at(note.color.as_ref(), note.line)?
                        .unwrap_or((skin.note.fill, skin.note.gradient));
                    Measured::Note {
                        text,
                        width,
                        height,
                        fill,
                        gradient,
                    }
                }
                Item::GroupStart {
                    kind,
                    label,
                    secondary,
                    tab,
                    fill,
                    line,
                } => {
                    let (header, label) = if *kind == GroupKind::Group {
                        let header = match label {
                            Some(l) => measure(l, skin.group_header_font, family)?,
                            None => {
                                measure(&keyword(*kind, *line), skin.group_header_font, family)?
                            }
                        };
                        (
                            header,
                            bracketed(secondary.as_ref(), skin.group_label_font, family)?,
                        )
                    } else {
                        (
                            measure(&keyword(*kind, *line), skin.group_header_font, family)?,
                            bracketed(label.as_ref(), skin.group_label_font, family)?,
                        )
                    };
                    Measured::Group {
                        header,
                        label,
                        tab: paint_at(tab.as_ref(), *line)?.unwrap_or(skin.group_header_fill),
                        fill: paint_at(fill.as_ref(), *line)?.flatten(),
                    }
                }
                Item::GroupElse { label, fill, line } => Measured::Else {
                    label: bracketed(label.as_ref(), skin.group_label_font, family)?,
                    fill: paint_at(fill.as_ref(), *line)?.flatten(),
                },
                Item::Divider { label } => {
                    Measured::Label(measure(label, skin.divider.font, family)?)
                }
                Item::Delay { label, .. } => {
                    Measured::Label(measure_opt(label.as_ref(), skin.delay_font, family)?)
                }
                Item::NewPage { title, .. } => {
                    Measured::Label(measure_opt(title.as_ref(), skin.title_font, family)?)
                }
                Item::Duration { label, .. } => {
                    Measured::Label(measure_opt(label.as_ref(), skin.arrow_font, family)?)
                }
                Item::Ref { text, color, .. } => {
                    let (fill, gradient) = fill_at(color.as_ref(), text.line)?
                        .unwrap_or((skin.reference.fill, skin.reference.gradient));
                    Measured::Ref {
                        text: measure(text, skin.reference.font, family)?,
                        header: measure(
                            &Text {
                                value: "ref".into(),
                                line: text.line,
                                col: None,
                            },
                            skin.group_header_font,
                            family,
                        )?,
                        fill,
                        gradient,
                    }
                }
                Item::Activate { color, line, .. } => Measured::Activate {
                    fill: paint_at(color.as_ref(), *line)?.unwrap_or(skin.activation_fill),
                },
                Item::RectStart { color, line } => Measured::Rect {
                    fill: blended(color, *line, skin.background)?,
                },
                _ => Measured::Nothing,
            });
        }

        let mut boxes = Vec::new();
        let n = cols.len();
        let mut pad_left = vec![0.0; n];
        let mut pad_right = vec![0.0; n];
        for (of, b) in d.boxes.iter().enumerate() {
            let mut members: Vec<usize> = b
                .participants
                .iter()
                .filter_map(|&p| col_of.get(p).copied().flatten())
                .collect();
            members.sort_unstable();
            members.dedup();
            let (Some(&first), Some(&last)) = (members.first(), members.last()) else {
                continue;
            };
            if last - first + 1 != members.len() {
                return Err(Declined::at(
                    b.line,
                    "the participants of a box must stand next to each other",
                ));
            }
            let mut look = skin.box_look;
            if let Some(color) = &b.color {
                look.fill = blended(color, b.line, skin.background)?;
            }
            let title = measure_opt(b.title.as_ref(), look.font, family)?;
            pad_left[first] += skin.box_padding;
            pad_right[last] += skin.box_padding;
            let place = BoxPlace {
                of,
                line: b.line,
                first,
                last,
                title,
                look,
                depth: b.depth,
            };
            // A box of one keeps room for its title, inside those around it.
            if first == last {
                let more =
                    ((place.title.width + 10.0 - cols[first].width) / 2.0).max(skin.box_padding);
                let (left, right) = inset(&boxes, &place, skin.box_padding);
                pad_left[first] = pad_left[first].max(more + left);
                pad_right[first] = pad_right[first].max(more + right);
            }
            boxes.push(place);
        }

        let annotations = Annotations::new(
            &d.frame,
            [
                skin.title_font,
                skin.header_font,
                skin.footer_font,
                skin.caption_font,
            ],
            family,
        )?;
        // Dividers reach as far as the titles, unless a main frame holds
        // them.
        let min_width = if annotations.framed() {
            0.0
        } else {
            annotations.width()
        };

        let beside = beside(d, &col_of, n);
        let names = names::Names::of(d);
        let column_names = (0..cols.len())
            .map(|c| {
                (0..d.participants.len())
                    .find(|&p| col_of[p] == Some(c))
                    .map_or_else(String::new, |p| names.participant(p).to_owned())
            })
            .collect();
        Ok(Drawer {
            d,
            skin,
            names,
            column_names,
            col_of,
            measured,
            boxes,
            pad_left,
            pad_right,
            annotations,
            min_width,
            x: Vec::new(),
            right_edge: 0.0,
            y: 0.0,
            open_bars: vec![Vec::new(); n],
            bars: Vec::new(),
            life_start: vec![0.0; n],
            life_end: vec![None; n],
            head_drawn: vec![false; n],
            delays: Vec::new(),
            pages: Vec::new(),
            anchors: std::collections::HashMap::new(),
            groups: Vec::new(),
            dividers: Vec::new(),
            last_arrow: None,
            noted: false,
            level: None,
            beside,
            steps: Vec::new(),
            note_steps: Vec::new(),
            grounds: Vec::new(),
            band: None,
            heads: Vec::new(),
            open_rects: Vec::new(),
            highlights: Vec::new(),
            bottom: 0.0,
            drawn: room::Drawn::default(),
            extra: room::Extra::default(),
            cols,
        })
    }
}
