//! Laying out and painting Salt: each widget measured, then painted in
//! the room its grid gives it, in thin lines in the ink on the page.

use super::{Diagram, Item, Lines, Row, Rule, Scroll, Widget};
use crate::Declined;
use crate::annotations::Annotations;
use crate::color::{self, Color, Paint};
use crate::common::{Skinparam, normalize_key};
use crate::map::Map;
use crate::svg::{Align, Canvas, Layer, Stroke};
use crate::text::{self, Block, Family, Font, Written};

const MARGIN: f32 = 10.0;
/// Between two columns of a grid, and between two rows.
const GAP: (f32, f32) = (8.0, 3.0);
/// Inside a grid's lines.
const PAD: f32 = 4.0;
/// A check box's side, a radio button's width.
const MARK: f32 = 11.0;
/// How far a tree's level steps in.
const INDENT: f32 = 14.0;
/// Thickness of a scrollbar track.
const SCROLL_BAR: f32 = 10.0;

pub fn draw(d: &Diagram) -> Result<String, Declined> {
    draw_mapped(d).map(|(svg, _)| svg)
}

/// [`draw`], and the map: each row's words tied to the line it is
/// written on, so a build uncovers the window row by row.
pub fn draw_mapped(d: &Diagram) -> Result<(String, Map), Declined> {
    let look = Look::read(&d.frame.skinparams)?;
    let mut canvas = Canvas::new(&look.font_name, false);
    canvas.sketch(look.sketch);
    let family = canvas.family();
    let annotations = Annotations::new(
        &d.frame,
        [
            look.font.bold(),
            Font::new(10.0, look.muted),
            Font::new(10.0, look.muted),
            look.font,
        ],
        family,
    )?;
    let painter = Painter {
        look: &look,
        family,
    };
    let size = painter.size(&d.root)?;
    painter.paint(&mut canvas, &d.root, (0.0, annotations.top()), size, None)?;
    annotations.draw(&mut canvas);
    let map = canvas.place(Map::default(), MARGIN);
    Ok((canvas.finish(MARGIN, look.page), map))
}

struct Painter<'a> {
    look: &'a Look,
    family: Family,
}

impl Painter<'_> {
    fn words(&self, text: &str, font: Font) -> Result<Block, Declined> {
        text::block(text, font, self.family).map_err(|e| Declined::at(0, e))
    }

    /// A button's words and its size: each blank before or after them
    /// widens it by two thirds of the font's size, as PlantUML's 8 units
    /// a space at its 12, and they stand in its middle, however many
    /// stand on either side (REQ-135).
    fn button(&self, text: &str, font: Font) -> Result<(Block, (f32, f32)), Declined> {
        let words = text.trim();
        let spaces = text.chars().count() - words.chars().count();
        let b = self.words(words, font)?;
        let width = (b.width + 20.0 + spaces as f32 * font.size * 2.0 / 3.0).max(44.0);
        let height = b.height + 6.0;
        Ok((b, (width, height)))
    }

    /// What a text field holds, as written: `****` is a password, not
    /// Creole.
    fn plain(&self, text: &str, font: Font) -> Block {
        text::styled(
            vec![vec![(text.to_owned(), text::Style::from(font))]],
            font,
            self.family,
        )
    }

    fn line(&self) -> Stroke {
        Stroke::new(self.look.ink, 1.0)
    }

    fn paint_rule(&self, canvas: &mut Canvas, rule: Rule, (x0, x1, mid): (f32, f32, f32)) {
        let line = self.line();
        match rule {
            Rule::Line => canvas.line(Layer::Frames, (x0, mid), (x1, mid), line),
            Rule::Double => {
                canvas.line(Layer::Frames, (x0, mid - 1.5), (x1, mid - 1.5), line);
                canvas.line(Layer::Frames, (x0, mid + 1.5), (x1, mid + 1.5), line);
            }
            Rule::Dotted => canvas.line(Layer::Frames, (x0, mid), (x1, mid), line.dashed(1.0, 2.0)),
            Rule::Dashed => canvas.line(Layer::Frames, (x0, mid), (x1, mid), line.dashed(5.0, 3.0)),
        }
    }

    /// The room `widget` takes.
    fn size(&self, widget: &Widget) -> Result<(f32, f32), Declined> {
        let font = self.look.font;
        Ok(match widget {
            Widget::Empty => (0.0, font.size),
            Widget::Rule(_) => (24.0, 7.0),
            Widget::Text(text) => {
                let b = self.words(text, font)?;
                (b.width, b.height)
            }
            Widget::Button(text) => {
                let (_, size) = self.button(text, font)?;
                size
            }
            Widget::Field(text) => {
                let b = self.plain(text, font);
                (
                    (b.width + 12.0).max(40.0),
                    b.height.max(font.size * 1.164) + 4.0,
                )
            }
            Widget::Check { label, .. } | Widget::Radio { label, .. } => {
                let b = self.words(label, font)?;
                let gap = if label.is_empty() { 0.0 } else { 6.0 };
                (MARK + gap + b.width, b.height.max(MARK + 2.0))
            }
            Widget::Drop(text) => {
                let b = self.words(text, font)?;
                (b.width + 12.0 + 16.0, b.height + 4.0)
            }
            Widget::Group { title, body } => {
                let (w, h) = self.size(body)?;
                let t = self.words(title, font)?;
                (
                    (w + 2.0 * PAD + 4.0).max(t.width + 20.0),
                    h + 2.0 * PAD + t.height,
                )
            }
            Widget::Scroll { bars, body } => {
                let (bw, bh) = self.size(body)?;
                let has_v = matches!(bars, Scroll::Both | Scroll::Vertical);
                let has_h = matches!(bars, Scroll::Both | Scroll::Horizontal);
                let extra_w = if has_v { SCROLL_BAR + 2.0 } else { 0.0 };
                let extra_h = if has_h { SCROLL_BAR + 2.0 } else { 0.0 };
                (
                    (bw + 2.0 * PAD + extra_w).max(if has_h { 48.0 } else { 24.0 }),
                    (bh + 2.0 * PAD + extra_h).max(if has_v { 36.0 } else { 20.0 }),
                )
            }
            Widget::Tabs(tabs) => self.tabs_size(tabs)?,
            Widget::TabPane { tabs, body } => {
                let (mut w, mut h) = if tabs.is_empty() {
                    (0.0, 0.0)
                } else {
                    self.tabs_size(tabs)?
                };
                for sub in body {
                    let (sw, sh) = self.size(sub)?;
                    w = w.max(sw);
                    h += GAP.1 + sh;
                }
                (w, h)
            }
            Widget::Menu(items) => self.menu_size(items)?,
            Widget::MenuPane { bar, sub } => {
                let (mut w, mut h) = if bar.is_empty() {
                    (0.0, 0.0)
                } else {
                    self.menu_size(bar)?
                };
                for panel in sub {
                    let (pw, ph) = self.size(panel)?;
                    w = w.max(pw);
                    h += ph;
                }
                (w, h)
            }
            Widget::Tree { lines, items } => {
                let (widths, heights) = self.tree(*lines, items)?;
                let inner = framed(*lines);
                (
                    widths.iter().sum::<f32>()
                        + GAP.0 * widths.len().saturating_sub(1) as f32
                        + 2.0 * inner,
                    heights.iter().sum::<f32>() + 2.0 * inner,
                )
            }
            Widget::Grid { lines, rows, .. } => {
                let (widths, heights) = self.grid(*lines, rows)?;
                let inner = framed(*lines);
                (
                    widths.iter().sum::<f32>()
                        + GAP.0 * widths.len().saturating_sub(1) as f32
                        + 2.0 * inner,
                    heights.iter().sum::<f32>()
                        + GAP.1 * heights.len().saturating_sub(1) as f32
                        + 2.0 * inner,
                )
            }
        })
    }

    fn tabs_size(&self, tabs: &[(String, Written)]) -> Result<(f32, f32), Declined> {
        let font = self.look.font;
        let mut w = 0.0;
        let mut h: f32 = 0.0;
        for (tab, _) in tabs {
            let b = self.words(tab, font)?;
            w += b.width + 12.0;
            h = h.max(b.height + 4.0);
        }
        Ok((w, h + 2.0))
    }

    fn menu_size(&self, items: &[(String, Written)]) -> Result<(f32, f32), Declined> {
        let font = self.look.font;
        let mut w = 6.0;
        let mut h: f32 = 0.0;
        for (item, _) in items {
            let b = self.words(item, font)?;
            w += b.width + 12.0;
            h = h.max(b.height + 2.0);
        }
        Ok((w, h))
    }

    /// The widths of a grid's columns and the heights of its rows.
    fn grid(&self, lines: Lines, rows: &[Row]) -> Result<(Vec<f32>, Vec<f32>), Declined> {
        let columns = rows
            .iter()
            .map(|row| match row {
                Row::Cells(cells) => cells.len(),
                Row::Rule(_) => 0,
            })
            .max()
            .unwrap_or(0)
            .max(1);
        let pad = if matches!(lines, Lines::All | Lines::Columns) {
            2.0 * PAD
        } else {
            0.0
        };
        let mut widths = vec![0.0f32; columns];
        let mut heights = Vec::with_capacity(rows.len());
        for row in rows {
            match row {
                Row::Rule(_) => heights.push(7.0),
                Row::Cells(cells) => {
                    let mut tall: f32 = 0.0;
                    for (c, cell) in cells.iter().enumerate() {
                        let (w, h) = self.size(cell)?;
                        widths[c] = widths[c].max(w + pad);
                        tall = tall.max(h);
                    }
                    let pad = if matches!(lines, Lines::All | Lines::Rows) {
                        2.0
                    } else {
                        0.0
                    };
                    heights.push(tall + pad);
                }
            }
        }
        Ok((widths, heights))
    }

    /// The widths of a tree's columns, the first its items' words, each
    /// stepped in as deep as it stands, and the heights of its rows, which
    /// stand close, as a list's.
    fn tree(&self, lines: Lines, items: &[Item]) -> Result<(Vec<f32>, Vec<f32>), Declined> {
        let font = self.look.font;
        let columns = items
            .iter()
            .map(|item| 1 + item.cells.len())
            .max()
            .unwrap_or(1);
        let pad = if matches!(lines, Lines::All | Lines::Columns) {
            2.0 * PAD
        } else {
            0.0
        };
        let ruled = if matches!(lines, Lines::All | Lines::Rows) {
            2.0
        } else {
            0.0
        };
        let mut widths = vec![0.0f32; columns];
        let mut heights = Vec::with_capacity(items.len());
        for item in items {
            let (first_w, mut tall) = match item.widgets.first().and_then(Option::as_ref) {
                Some(w) => self.size(w)?,
                None => {
                    let b = self.words(&item.label, font)?;
                    (b.width, b.height)
                }
            };
            let indent = if item.depth == 0 {
                INDENT
            } else {
                INDENT * item.depth as f32 + 2.0
            };
            widths[0] = widths[0].max(indent + first_w + pad);
            for (c, cell) in item.cells.iter().enumerate() {
                let (cw, ch) = match item.widgets.get(c + 1).and_then(Option::as_ref) {
                    Some(w) => self.size(w)?,
                    None => {
                        let b = self.words(cell, font)?;
                        (b.width, b.height)
                    }
                };
                widths[c + 1] = widths[c + 1].max(cw + pad);
                tall = tall.max(ch);
            }
            heights.push(tall + ruled);
        }
        Ok((widths, heights))
    }

    /// Paints `widget` with its top left at `(x, y)` in a room `(w, h)`,
    /// its words tied to where they are written, `at`, where it is a
    /// cell's.
    fn paint(
        &self,
        canvas: &mut Canvas,
        widget: &Widget,
        (x, y): (f32, f32),
        (w, h): (f32, f32),
        at: Option<Written>,
    ) -> Result<(), Declined> {
        let look = self.look;
        let font = look.font;
        let line = self.line();
        match widget {
            Widget::Empty => {}
            Widget::Rule(rule) => {
                self.paint_rule(canvas, *rule, (x, x + w, y + h / 2.0));
            }
            Widget::Text(text) => {
                let b = tied(self.words(text, font)?, at);
                let prev = canvas.across(Some((x, x + w)));
                canvas.text(Layer::Front, &b, (x, y + (h - b.height) / 2.0), Align::Left);
                canvas.across(prev);
            }
            Widget::Button(text) => {
                let (b, (bw, bh)) = self.button(text, font)?;
                let b = tied(b, at);
                let top = y + (h - bh) / 2.0;
                canvas.rect(
                    Layer::Frames,
                    (x, top, bw, bh),
                    6.0,
                    look.button,
                    Some(Stroke::new(look.ink, 1.6)),
                );
                canvas.text(Layer::Front, &b, (x + bw / 2.0, top + 3.0), Align::Center);
            }
            Widget::Field(text) => {
                let b = tied(self.plain(text, font), at);
                let bottom = y + (h + b.height) / 2.0 + 1.0;
                canvas.text(
                    Layer::Front,
                    &b,
                    (x + 6.0, bottom - b.height - 1.0),
                    Align::Left,
                );
                canvas.line(Layer::Frames, (x, bottom), (x + w, bottom), line);
                canvas.line(Layer::Frames, (x, bottom - 4.0), (x, bottom), line);
            }
            Widget::Check { on, label } | Widget::Radio { on, label } => {
                let middle = y + h / 2.0;
                let radio = matches!(widget, Widget::Radio { .. });
                if radio {
                    canvas.ellipse(
                        Layer::Frames,
                        (x + MARK / 2.0, middle),
                        (MARK / 2.0, MARK / 2.0),
                        look.button,
                        Some(line),
                    );
                    if *on {
                        canvas.ellipse(
                            Layer::Frames,
                            (x + MARK / 2.0, middle),
                            (2.5, 2.5),
                            Some(look.ink),
                            None,
                        );
                    }
                } else {
                    let top = middle - MARK / 2.0;
                    canvas.rect(
                        Layer::Frames,
                        (x, top, MARK, MARK),
                        0.0,
                        look.button,
                        Some(line),
                    );
                    if *on {
                        canvas.polyline(
                            Layer::Frames,
                            &[
                                (x + 2.0, top + 5.5),
                                (x + 4.5, top + 8.5),
                                (x + 9.0, top + 2.5),
                            ],
                            Stroke::new(look.ink, 1.8),
                        );
                    }
                }
                if !label.is_empty() {
                    let b = tied(self.words(label, font)?, at);
                    canvas.text(
                        Layer::Front,
                        &b,
                        (x + MARK + 6.0, middle - b.height / 2.0),
                        Align::Left,
                    );
                }
            }
            Widget::Drop(text) => {
                let b = tied(self.words(text, font)?, at);
                let (bw, bh) = (b.width + 12.0 + 16.0, b.height + 4.0);
                let top = y + (h - bh) / 2.0;
                canvas.rect(
                    Layer::Frames,
                    (x, top, bw, bh),
                    0.0,
                    look.button,
                    Some(line),
                );
                let split = x + bw - 16.0;
                canvas.line(Layer::Frames, (split, top), (split, top + bh), line);
                let (cx, cy) = (split + 8.0, top + bh / 2.0);
                canvas.polygon(
                    Layer::Frames,
                    &[(cx - 4.0, cy - 2.5), (cx + 4.0, cy - 2.5), (cx, cy + 3.0)],
                    Some(look.ink),
                    None,
                );
                canvas.text(Layer::Front, &b, (x + 6.0, top + 2.0), Align::Left);
            }
            Widget::Group { title, body } => {
                let t = self.words(title, font)?;
                let top = y + t.height / 2.0;
                canvas.rect(
                    Layer::Frames,
                    (x, top, w, h - t.height / 2.0),
                    0.0,
                    None,
                    Some(line),
                );
                // The title cuts its line.
                if !title.is_empty() {
                    canvas.rect(
                        Layer::Frames,
                        (x + 6.0, y, t.width + 6.0, t.height),
                        0.0,
                        Some(look.page.unwrap_or(Color::WHITE)),
                        None,
                    );
                    canvas.text(Layer::Front, &t, (x + 9.0, y), Align::Left);
                }
                let inner = self.size(body)?;
                self.paint(
                    canvas,
                    body,
                    (x + PAD + 2.0, y + t.height + PAD),
                    inner,
                    None,
                )?;
            }
            Widget::Scroll { bars, body } => {
                let has_v = matches!(bars, Scroll::Both | Scroll::Vertical);
                let has_h = matches!(bars, Scroll::Both | Scroll::Horizontal);
                canvas.rect(Layer::Frames, (x, y, w, h), 0.0, None, Some(line));
                let inner = self.size(body)?;
                self.paint(canvas, body, (x + PAD, y + PAD), inner, None)?;
                if has_v {
                    let track_h = h - if has_h { SCROLL_BAR } else { 0.0 };
                    let sx = x + w - SCROLL_BAR;
                    canvas.rect(
                        Layer::Frames,
                        (sx, y, SCROLL_BAR, track_h),
                        0.0,
                        Some(look.bar),
                        Some(line),
                    );
                    let cx = sx + SCROLL_BAR / 2.0;
                    canvas.polygon(
                        Layer::Frames,
                        &[(cx, y + 2.5), (cx - 2.5, y + 6.5), (cx + 2.5, y + 6.5)],
                        Some(look.ink),
                        None,
                    );
                    let by = y + track_h;
                    canvas.polygon(
                        Layer::Frames,
                        &[(cx, by - 2.5), (cx - 2.5, by - 6.5), (cx + 2.5, by - 6.5)],
                        Some(look.ink),
                        None,
                    );
                }
                if has_h {
                    let track_w = w - if has_v { SCROLL_BAR } else { 0.0 };
                    let sy = y + h - SCROLL_BAR;
                    canvas.rect(
                        Layer::Frames,
                        (x, sy, track_w, SCROLL_BAR),
                        0.0,
                        Some(look.bar),
                        Some(line),
                    );
                    let cy = sy + SCROLL_BAR / 2.0;
                    canvas.polygon(
                        Layer::Frames,
                        &[(x + 2.5, cy), (x + 6.5, cy - 2.5), (x + 6.5, cy + 2.5)],
                        Some(look.ink),
                        None,
                    );
                    let rx = x + track_w;
                    canvas.polygon(
                        Layer::Frames,
                        &[(rx - 2.5, cy), (rx - 6.5, cy - 2.5), (rx - 6.5, cy + 2.5)],
                        Some(look.ink),
                        None,
                    );
                }
            }
            Widget::Tabs(tabs) => {
                self.paint_tabs(canvas, tabs, (x, y), w)?;
            }
            Widget::TabPane { tabs, body } => {
                let mut cy = y;
                if !tabs.is_empty() {
                    self.paint_tabs(canvas, tabs, (x, y), w)?;
                    cy += self.tabs_size(tabs)?.1;
                }
                for sub in body {
                    cy += GAP.1;
                    let (sw, sh) = self.size(sub)?;
                    self.paint(canvas, sub, (x, cy), (sw.max(w), sh), None)?;
                    cy += sh;
                }
            }
            Widget::Menu(items) => {
                self.paint_menu(canvas, items, (x, y), (w, h))?;
            }
            Widget::MenuPane { bar, sub } => {
                let mut cy = y;
                if !bar.is_empty() {
                    let (_, bh) = self.menu_size(bar)?;
                    self.paint_menu(canvas, bar, (x, y), (w, bh))?;
                    cy += bh;
                }
                for panel in sub {
                    let (pw, ph) = self.size(panel)?;
                    self.paint(canvas, panel, (x, cy), (pw, ph), None)?;
                    cy += ph;
                }
            }
            Widget::Tree { lines, items } => {
                let (widths, heights) = self.tree(*lines, items)?;
                let inner = framed(*lines);
                if matches!(lines, Lines::Frame | Lines::All) {
                    canvas.rect(Layer::Frames, (x, y, w, h), 0.0, None, Some(line));
                }
                let pad_x = if matches!(lines, Lines::All | Lines::Columns) {
                    PAD
                } else {
                    0.0
                };
                let mut top = y + inner;
                // Where the last item of each level stood, for the lines.
                let mut last: Vec<f32> = Vec::new();
                for (r, item) in items.iter().enumerate() {
                    let rh = heights[r];
                    let depth = item.depth;
                    let b = tied(self.words(&item.label, font)?, item.at.first().copied());
                    let words_top = top + (rh - b.height) / 2.0;
                    let middle = words_top + b.height / 2.0;
                    let at = x + inner + pad_x + INDENT * depth as f32;
                    // Under the start of the parent's words.
                    let joint = at - INDENT + 4.0;
                    if depth > 1 {
                        let from = last.get(depth - 2).copied().unwrap_or(words_top);
                        canvas.line(Layer::Frames, (joint, from), (joint, middle), line);
                        canvas.line(Layer::Frames, (joint, middle), (at - 2.0, middle), line);
                    } else {
                        canvas.ellipse(
                            Layer::Frames,
                            (at - 6.0, middle),
                            (2.0, 2.0),
                            None,
                            Some(line),
                        );
                    }
                    last.truncate(depth - 1);
                    last.push(words_top + b.height - 1.0);
                    canvas.text(Layer::Front, &b, (at, words_top), Align::Left);
                    // The item's other columns, as a grid's words.
                    let mut left = x + inner + widths[0] + GAP.0;
                    for (c, cell) in item.cells.iter().enumerate() {
                        let b = tied(self.words(cell, font)?, item.at.get(c + 1).copied());
                        canvas.text(
                            Layer::Front,
                            &b,
                            (left + pad_x, top + (rh - b.height) / 2.0),
                            Align::Left,
                        );
                        left += widths[c + 1] + GAP.0;
                    }
                    top += rh;
                    if r + 1 < items.len() && matches!(lines, Lines::All | Lines::Rows) {
                        canvas.line(Layer::Frames, (x, top), (x + w, top), line);
                    }
                }
                if matches!(lines, Lines::All | Lines::Columns) {
                    let mut at = x + inner;
                    for cw in &widths[..widths.len().saturating_sub(1)] {
                        at += cw + GAP.0 / 2.0;
                        canvas.line(Layer::Frames, (at, y), (at, y + h), line);
                        at += GAP.0 / 2.0;
                    }
                }
            }
            Widget::Grid {
                lines,
                rows,
                written,
            } => {
                let (widths, heights) = self.grid(*lines, rows)?;
                let inner = framed(*lines);
                if matches!(lines, Lines::Frame | Lines::All) {
                    canvas.rect(Layer::Frames, (x, y, w, h), 0.0, None, Some(line));
                }
                let pad_x = if matches!(lines, Lines::All | Lines::Columns) {
                    PAD
                } else {
                    0.0
                };
                let mut top = y + inner;
                for (r, row) in rows.iter().enumerate() {
                    let rh = heights[r];
                    match row {
                        Row::Rule(rule) => {
                            let (x0, x1, mid) = (x + inner, x + w - inner, top + rh / 2.0);
                            self.paint_rule(canvas, *rule, (x0, x1, mid));
                        }
                        Row::Cells(cells) => {
                            // Beside a block the other cells stand at the
                            // row's top, by the block's first line, as
                            // PlantUML stands them.
                            let blocked = cells.iter().any(is_block);
                            let mut left = x + inner;
                            for (c, cell) in cells.iter().enumerate() {
                                let cw = widths[c];
                                let room = if blocked && !is_block(cell) {
                                    self.size(cell)?.1.min(rh)
                                } else {
                                    rh
                                };
                                let at = written.get(r).and_then(|row| row.get(c)).copied();
                                self.paint(
                                    canvas,
                                    cell,
                                    (left + pad_x, top),
                                    (cw - 2.0 * pad_x, room),
                                    at,
                                )?;
                                left += cw + GAP.0;
                            }
                        }
                    }
                    top += rh;
                    // The line under a row, but for the last.
                    if r + 1 < rows.len() {
                        if matches!(lines, Lines::All | Lines::Rows) {
                            let at = top + GAP.1 / 2.0;
                            canvas.line(Layer::Frames, (x, at), (x + w, at), line);
                        }
                        top += GAP.1;
                    }
                }
                if matches!(lines, Lines::All | Lines::Columns) {
                    let mut at = x + inner;
                    for cw in &widths[..widths.len().saturating_sub(1)] {
                        at += cw + GAP.0 / 2.0;
                        canvas.line(Layer::Frames, (at, y), (at, y + h), line);
                        at += GAP.0 / 2.0;
                    }
                }
            }
        }
        Ok(())
    }

    fn paint_tabs(
        &self,
        canvas: &mut Canvas,
        tabs: &[(String, Written)],
        (x, y): (f32, f32),
        w: f32,
    ) -> Result<(), Declined> {
        let look = self.look;
        let font = look.font;
        let line = self.line();
        let mut left = x;
        let mut bottom = y;
        for (i, (tab, written)) in tabs.iter().enumerate() {
            let b = tied(self.words(tab, font)?, Some(*written));
            let (tw, th) = (b.width + 12.0, b.height + 4.0);
            let stroke = if i == 0 {
                Stroke::new(look.ink, 1.6)
            } else {
                line
            };
            canvas.rect(Layer::Frames, (left, y, tw, th), 0.0, None, Some(stroke));
            canvas.text(Layer::Front, &b, (left + 6.0, y + 2.0), Align::Left);
            left += tw;
            bottom = y + th;
        }
        canvas.line(
            Layer::Frames,
            (x, bottom + 1.5),
            (x + w, bottom + 1.5),
            line,
        );
        Ok(())
    }

    fn paint_menu(
        &self,
        canvas: &mut Canvas,
        items: &[(String, Written)],
        (x, y): (f32, f32),
        (w, h): (f32, f32),
    ) -> Result<(), Declined> {
        let look = self.look;
        let font = look.font;
        let line = self.line();
        canvas.rect(Layer::Frames, (x, y, w, h), 0.0, Some(look.bar), Some(line));
        let mut left = x + 6.0;
        for (item, written) in items {
            let b = tied(self.words(item, font)?, Some(*written));
            canvas.text(Layer::Front, &b, (left, y + 1.0), Align::Left);
            left += b.width + 12.0;
        }
        Ok(())
    }
}

/// `b`, the words of a cell written at `at`, tied to where they stand.
fn tied(b: Block, at: Option<Written>) -> Block {
    match at {
        Some(at) => b.written_at(at.line, at.col),
        None => b,
    }
}

/// Whether `widget` is a block of rows that a row holds in a cell.
fn is_block(widget: &Widget) -> bool {
    matches!(
        widget,
        Widget::Grid { .. }
            | Widget::Group { .. }
            | Widget::Scroll { .. }
            | Widget::TabPane { .. }
            | Widget::MenuPane { .. }
            | Widget::Tree { .. }
    )
}

/// Room inside a grid's frame.
fn framed(lines: Lines) -> f32 {
    if matches!(lines, Lines::Frame | Lines::All) {
        PAD
    } else {
        0.0
    }
}

/// How Salt looks: black on the page, as PlantUML draws it, or the colors
/// of a pack.
struct Look {
    font_name: String,
    sketch: bool,
    page: Paint,
    ink: Color,
    muted: Color,
    font: Font,
    /// What a button, a field's box and a check box are filled with.
    button: Paint,
    /// A menu bar's fill.
    bar: Color,
}

impl Look {
    fn read(params: &[Skinparam]) -> Result<Look, Declined> {
        let mut page: Paint = None;
        let mut ink = Color::BLACK;
        let mut size = 13.0;
        let mut font_name = crate::FACE.to_owned();
        let mut sketch = false;
        for p in params {
            match normalize_key(&p.key).as_str() {
                "backgroundcolor" => page = color::parse(&p.value).map_err(|e| p.fail(e))?,
                "defaultfontcolor" => ink = p.solid()?,
                "defaultfontsize" => size = p.number(4.0, 100.0)?,
                "defaultfontname" => font_name = p.value.trim().to_owned(),
                "handwritten" => sketch = p.value.trim().eq_ignore_ascii_case("true"),
                _ => {}
            }
        }
        let ground = page.unwrap_or(Color::WHITE);
        Ok(Look {
            font_name,
            sketch,
            page,
            ink,
            muted: ink.mix(ground, 0.45),
            font: Font::new(size, ink),
            button: Some(ground),
            bar: ground.mix(ink, 0.14),
        })
    }
}

#[cfg(test)]
mod tests {
    /// REQ-135: spaces round a button's words widen it, on either side
    /// alike, as PlantUML's; its words stand in its middle.
    #[test]
    fn spaces_widen_a_button() {
        let svg = crate::render(
            "@startsalt\n{\n  [Touch grass]\n  [Touch grass      ]\n  [      Touch grass]\n  [   Touch grass   ]\n}\n@endsalt\n",
        )
        .unwrap();
        let widths: Vec<f32> = svg
            .split("<rect ")
            .skip(1)
            .filter(|rect| rect.contains(r#"rx="6""#))
            .map(|rect| {
                let at = rect.find(r#"width=""#).unwrap() + 7;
                rect[at..].split('"').next().unwrap().parse().unwrap()
            })
            .collect();
        assert_eq!(widths.len(), 4, "{svg}");
        assert!(widths[1] > widths[0] + 40.0, "{widths:?}");
        assert!((widths[1] - widths[2]).abs() < 0.01 && (widths[1] - widths[3]).abs() < 0.01);
        // Spaces after the words or before them: in the middle alike, as
        // PlantUML 1.2026.8 stands them (x 42.833 in a button of 84 both).
        let xs: Vec<&str> = svg
            .split("<text ")
            .skip(1)
            .map(|text| {
                let at = text.find(r#" x=""#).unwrap() + 4;
                text[at..].split('"').next().unwrap()
            })
            .collect();
        assert_eq!(xs[1], xs[2], "{xs:?}");
        // One ideographic space is one blank, not its three bytes.
        let wide = crate::render("@startsalt\n{\n  [\u{3000}OK]\n  [ OK]\n}\n@endsalt\n").unwrap();
        let rects: Vec<&str> = wide
            .split("<rect ")
            .skip(1)
            .filter(|rect| rect.contains(r#"rx="6""#))
            .map(|rect| {
                let at = rect.find(r#"width=""#).unwrap() + 7;
                rect[at..].split('"').next().unwrap()
            })
            .collect();
        assert_eq!(rects[0], rects[1], "{rects:?}");
    }

    /// Each row's words are tied to the line it is written on, a tree's
    /// items to theirs, so a build and a click find them by their line.
    #[test]
    fn a_row_s_words_are_tied_to_its_line() {
        let source = "@startsalt\n{\n  Login | \"name\"\n  [Cancel] | [OK]\n  {T\n  + a\n  ++ b\n  }\n}\n@endsalt\n";
        let (_, map) = crate::render_mapped(source, None).unwrap();
        let mut lines: Vec<usize> = map.tied.iter().map(|t| t.line).collect();
        lines.sort_unstable();
        lines.dedup();
        assert_eq!(lines, [2, 3, 5, 6], "{:?}", map.tied);
    }
}
