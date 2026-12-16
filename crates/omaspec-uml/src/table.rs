//! A table drawn in a diagram's look: the columns named in a head row,
//! the rows in a head column, each cell a few lines. The state-event
//! matrix of a state machine (`omaspec matrix -o`, the pane's table view)
//! is drawn with it in the look of the machine's states
//! ([`crate::state::draw_table`]): the heads filled as a state is, the
//! words in its ink, the grid in its border.
//!
//! Each line of a cell may stand for a line of the source, the
//! transition it says; the map holds where ([`crate::map::Cell`]), so the
//! pane can land on it.

use crate::color::{Color, Paint};
use crate::graph::Rect;
use crate::map;
use crate::svg::{Align, Canvas, Layer, Stroke, n};
use crate::text::{Block, Family, Font, Style, measure, styled};

/// Room around the words of a cell.
const PAD_X: f32 = 10.0;
const PAD_Y: f32 = 6.0;
/// How far a row's head steps in for each state around it.
const INDENT: f32 = 14.0;
/// The contrast muted words keep with their ground (WCAG AA).
const LEGIBLE: f32 = 4.5;
const MUTED: Color = Color::hex(0x888888);

/// A framed rectangular region over contiguous data rows and columns
/// (used to highlight coupled cycle blocks in a DSM, REQ-208).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// First table row index (inclusive, in [`Table::rows`]).
    pub row_start: usize,
    /// Last table row index (inclusive, in [`Table::rows`]).
    pub row_end: usize,
    /// First data column index (inclusive, in [`Table::columns`]).
    pub col_start: usize,
    /// Last data column index (inclusive, in [`Table::columns`]).
    pub col_end: usize,
}

/// A table to draw.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    /// What the head column holds, over it.
    pub corner: String,
    pub columns: Vec<String>,
    pub rows: Vec<Row>,
    /// Tighter cell padding for large (e.g. 30×30) dependency matrices.
    pub compact: bool,
    /// Framed rectangular sub-blocks (e.g. coupled cycle blocks in a DSM).
    pub frames: Vec<Frame>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub head: String,
    /// How deep it sits among the rows: its head steps in so far.
    pub depth: usize,
    /// Subgraph or package group banner spanning across all columns (REQ-207).
    pub group: bool,
    /// One for each column (empty for a `group` header row).
    pub cells: Vec<Cell>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cell {
    pub tone: Tone,
    /// Its lines, each with the line of the source it stands for.
    pub lines: Vec<(String, Option<usize>)>,
    /// A last line in gray that says where the lines come from.
    pub from: Option<String>,
}

/// How a cell reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Plain,
    /// Its lines are another row's, in italics.
    Borrowed,
    /// Its lines contradict each other or form a feedback edge: framed in `warn`.
    Warned,
    /// Diagonal cell (`row == col`) of an adjacency / N² matrix.
    Diagonal,
}

/// The colors and the font a table is drawn in.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub font: Font,
    /// The heads' fill; the cells lie on the page.
    pub head: Paint,
    pub page: Paint,
    pub grid: Color,
    pub round: f32,
    /// The frame of a warned cell.
    pub warn: Color,
}

/// Draws `table` on `canvas` with its top at `top`, and says where each
/// line of a cell that stands for a line of the source is.
pub fn draw(
    canvas: &mut Canvas,
    table: &Table,
    look: &Look,
    family: Family,
    top: f32,
) -> Vec<map::Cell> {
    let (pad_x, pad_y) = if table.compact {
        (6.0, 4.0)
    } else {
        (PAD_X, PAD_Y)
    };
    let ink = look.font.color;
    let page = look.page.unwrap_or(Color::WHITE);
    let bold = look.font.bold();
    let muted = Font {
        color: MUTED.legible_on(page, ink, LEGIBLE),
        ..look.font
    };
    let borrowed = Font {
        color: muted.color,
        ..look.font.italic()
    };
    let small = Font {
        size: (look.font.size - 2.0).max(8.0),
        ..muted
    };
    let col_max = (look.font.size * 11.0).max(120.0);
    let head_max = (look.font.size * 16.0).max(180.0);
    let cell_max = (look.font.size * 14.0).max(160.0);
    let group_max = (look.font.size * 36.0).max(420.0);

    let corner = wrap_text(&table.corner, muted, family, None);
    let columns: Vec<Block> = table
        .columns
        .iter()
        .map(|c| wrap_text(c, bold, family, Some(col_max)))
        .collect();
    let heads: Vec<Block> = table
        .rows
        .iter()
        .map(|r| {
            let max_w = if r.group { group_max } else { head_max };
            wrap_text(&r.head, bold, family, Some(max_w))
        })
        .collect();
    // Each cell's blocks: its lines, then where they come from.
    let cells: Vec<Vec<(Vec<Block>, Option<Block>)>> = table
        .rows
        .iter()
        .map(|row| {
            row.cells
                .iter()
                .map(|cell| {
                    let font = match cell.tone {
                        Tone::Borrowed => borrowed,
                        _ => look.font,
                    };
                    let lines = cell
                        .lines
                        .iter()
                        .map(|(t, _)| wrap_text(t, font, family, Some(cell_max)))
                        .collect();
                    (
                        lines,
                        cell.from
                            .as_deref()
                            .map(|f| wrap_text(f, small, family, Some(cell_max))),
                    )
                })
                .collect()
        })
        .collect();

    // The widths of the columns, the head column first.
    let mut widths = vec![corner.width];
    widths.extend(columns.iter().map(|b| b.width));
    let mut max_group_w = 0.0f32;
    for (r, row) in table.rows.iter().enumerate() {
        let head_w = heads[r].width + row.depth as f32 * INDENT;
        if row.group {
            max_group_w = max_group_w.max(head_w);
            continue;
        }
        widths[0] = widths[0].max(head_w);
        for (c, (lines, from)) in cells[r].iter().enumerate() {
            let wide = lines
                .iter()
                .chain(from)
                .map(|b| b.width)
                .fold(0.0f32, f32::max);
            if let Some(width) = widths.get_mut(c + 1) {
                *width = width.max(wide);
            }
        }
    }
    let mut widths: Vec<f32> = widths.iter().map(|w| w + 2.0 * pad_x).collect();
    let total_before: f32 = widths.iter().sum();
    if max_group_w + 2.0 * pad_x > total_before {
        widths[0] += (max_group_w + 2.0 * pad_x) - total_before;
    }
    let head_h = columns
        .iter()
        .chain([&corner])
        .map(|b| b.height)
        .fold(0.0f32, f32::max)
        + 2.0 * pad_y;
    let heights: Vec<f32> = (0..table.rows.len())
        .map(|r| {
            let tall = cells[r]
                .iter()
                .map(|(lines, from)| lines.iter().chain(from).map(|b| b.height).sum::<f32>())
                .fold(heads[r].height, f32::max);
            tall + 2.0 * pad_y
        })
        .collect();
    let width: f32 = widths.iter().sum();
    let height = head_h + heights.iter().sum::<f32>();
    let lefts: Vec<f32> = widths
        .iter()
        .scan(0.0, |x, w| {
            let left = *x;
            *x += w;
            Some(left)
        })
        .collect();
    let row_tops: Vec<f32> = heights
        .iter()
        .scan(top + head_h, |y, &h| {
            let start = *y;
            *y += h;
            Some(start)
        })
        .collect();
    let stroke = Stroke::new(look.grid, 1.0);
    let group_fill = look.head.unwrap_or_else(|| page.mix(look.grid, 0.14));
    let diag_fill = page.mix(look.grid, 0.12);
    let warn_fill = page.mix(look.warn, 0.15);
    let block_fill = page.mix(look.warn, 0.06);
    let block_stroke = look.warn.mix(ink, 0.25);

    // Vertical spans `[y_start, y_end]` across contiguous non-group rows so
    // vertical column grid lines don't cut through spanning group headers.
    let mut non_group_spans: Vec<(f32, f32)> = Vec::new();
    {
        let mut span_start = Some(top);
        let mut ry = top + head_h;
        for (r, row) in table.rows.iter().enumerate() {
            let rh = heights[r];
            if row.group {
                if let Some(s) = span_start.take() {
                    non_group_spans.push((s, ry));
                }
            } else if span_start.is_none() {
                span_start = Some(ry);
            }
            ry += rh;
        }
        if let Some(s) = span_start {
            non_group_spans.push((s, ry));
        }
    }

    // The heads filled, the cells on the page: the whole table in the
    // heads' fill with its round corners, the cells' part over it, round
    // only where it meets the table's corner.
    canvas.plain(|canvas| {
        canvas.rect(
            Layer::Background,
            (0.0, top, width, height),
            look.round,
            Some(look.head.unwrap_or(page)),
            None,
        );
        if look.head.is_some() {
            let (left, y0, bottom) = (widths[0], top + head_h, top + height);
            let r = look.round.min(width - left).min(height - head_h).max(0.0);
            let d = format!(
                "M{} {}H{}V{}Q{} {} {} {}H{}Z",
                n(left),
                n(y0),
                n(width),
                n(bottom - r),
                n(width),
                n(bottom),
                n(width - r),
                n(bottom),
                n(left)
            );
            canvas.path(
                Layer::Background,
                &d,
                (left, y0, width, bottom),
                Some(page),
                None,
            );
        }
        // Subtle wash under framed coupled cycle blocks (REQ-208).
        for frame in &table.frames {
            if let Some((fx, fy, fw, fh)) = frame_rect(frame, &lefts, &widths, &row_tops, &heights)
            {
                canvas.rect(
                    Layer::Background,
                    (fx + 0.5, fy + 0.5, (fw - 1.0).max(0.0), (fh - 1.0).max(0.0)),
                    2.0,
                    Some(block_fill),
                    None,
                );
            }
        }
        // Group header banners, diagonal cell tints, and feedback cell tints.
        let mut ry = top + head_h;
        for (r, row) in table.rows.iter().enumerate() {
            let rh = heights[r];
            if row.group {
                let last = r + 1 == table.rows.len();
                let (gh, round) = if last {
                    ((rh - 1.0).max(0.0), (look.round - 1.0).max(0.0))
                } else {
                    (rh, 0.0)
                };
                canvas.rect(
                    Layer::Background,
                    (1.0, ry, (width - 2.0).max(0.0), gh),
                    round,
                    Some(group_fill),
                    None,
                );
            } else {
                for (c, cell) in row.cells.iter().enumerate() {
                    let Some((&left, &cw)) = lefts.get(c + 1).zip(widths.get(c + 1)) else {
                        continue;
                    };
                    match cell.tone {
                        Tone::Diagonal => {
                            canvas.rect(
                                Layer::Background,
                                (
                                    left + 0.5,
                                    ry + 0.5,
                                    (cw - 1.0).max(0.0),
                                    (rh - 1.0).max(0.0),
                                ),
                                0.0,
                                Some(diag_fill),
                                None,
                            );
                        }
                        Tone::Warned => {
                            canvas.rect(
                                Layer::Background,
                                (
                                    left + 1.5,
                                    ry + 1.5,
                                    (cw - 3.0).max(0.0),
                                    (rh - 3.0).max(0.0),
                                ),
                                3.0,
                                Some(warn_fill),
                                None,
                            );
                        }
                        _ => {}
                    }
                }
            }
            ry += rh;
        }
        // The grid, each line once.
        let mut y = top + head_h;
        for h in &heights[..heights.len().saturating_sub(1)] {
            y += h;
            canvas.line(Layer::Frames, (0.0, y), (width, y), stroke);
        }
        for left in lefts.iter().skip(2) {
            for &(sy, ey) in &non_group_spans {
                canvas.line(Layer::Frames, (*left, sy), (*left, ey), stroke);
            }
        }
    });
    let strong = Stroke::new(look.grid, 1.5);
    canvas.line(
        Layer::Frames,
        (0.0, top + head_h),
        (width, top + head_h),
        strong,
    );
    if widths.len() > 1 {
        for &(sy, ey) in &non_group_spans {
            canvas.line(Layer::Frames, (widths[0], sy), (widths[0], ey), strong);
        }
    }
    canvas.rect(
        Layer::Frames,
        (0.0, top, width, height),
        look.round,
        None,
        Some(strong),
    );
    // Bold frames around coupled cycle blocks in a DSM (REQ-208).
    for (idx, frame) in table.frames.iter().enumerate() {
        if let Some((fx, fy, fw, fh)) = frame_rect(frame, &lefts, &widths, &row_tops, &heights) {
            let name = format!("dsm-block-{}", idx + 1);
            canvas.part(&name, |canvas| {
                canvas.rect(
                    Layer::Frames,
                    (
                        fx + 0.75,
                        fy + 0.75,
                        (fw - 1.5).max(0.0),
                        (fh - 1.5).max(0.0),
                    ),
                    3.0,
                    None,
                    Some(Stroke::new(block_stroke, 2.5)),
                );
            });
        }
    }

    // The words.
    let mut out = Vec::new();
    canvas.text(
        Layer::Front,
        &corner,
        (pad_x, top + (head_h - corner.height) / 2.0),
        Align::Left,
    );
    for (c, block) in columns.iter().enumerate() {
        let x = lefts[c + 1] + widths[c + 1] / 2.0;
        canvas.text(
            Layer::Front,
            block,
            (x, top + (head_h - block.height) / 2.0),
            Align::Center,
        );
    }
    let mut y = top + head_h;
    for (r, row) in table.rows.iter().enumerate() {
        let h = heights[r];
        let head = &heads[r];
        canvas.text(
            Layer::Front,
            head,
            (
                pad_x + row.depth as f32 * INDENT,
                y + (h - head.height) / 2.0,
            ),
            Align::Left,
        );
        if row.group {
            y += h;
            continue;
        }
        for (c, cell) in row.cells.iter().enumerate() {
            let Some((lines, from)) = cells[r].get(c) else {
                continue;
            };
            let (left, w) = (lefts[c + 1], widths[c + 1]);
            if cell.tone == Tone::Warned {
                canvas.rect(
                    Layer::Frames,
                    (left + 2.0, y + 2.0, w - 4.0, h - 4.0),
                    3.0,
                    None,
                    Some(Stroke::new(look.warn, 2.0)),
                );
            }
            let mut ly = y + pad_y;
            for (block, (_, line)) in lines.iter().zip(&cell.lines) {
                canvas.text(Layer::Front, block, (left + pad_x, ly), Align::Left);
                if let Some(line) = line {
                    out.push(map::Cell {
                        rect: Rect {
                            x: left,
                            y: ly,
                            w,
                            h: block.height,
                        },
                        line: *line,
                    });
                }
                ly += block.height;
            }
            if let Some(from) = from {
                canvas.text(Layer::Front, from, (left + pad_x, ly), Align::Left);
            }
        }
        y += h;
    }
    out
}

fn frame_rect(
    frame: &Frame,
    lefts: &[f32],
    widths: &[f32],
    row_tops: &[f32],
    heights: &[f32],
) -> Option<(f32, f32, f32, f32)> {
    if frame.row_start > frame.row_end || frame.col_start > frame.col_end {
        return None;
    }
    let &fx = lefts.get(frame.col_start + 1)?;
    let &fx_last = lefts.get(frame.col_end + 1)?;
    let &fw_last = widths.get(frame.col_end + 1)?;
    let &fy = row_tops.get(frame.row_start)?;
    let &fy_last = row_tops.get(frame.row_end)?;
    let &fh_last = heights.get(frame.row_end)?;
    Some((
        fx,
        fy,
        (fx_last + fw_last - fx).max(0.0),
        (fy_last + fh_last - fy).max(0.0),
    ))
}

/// Breaks `text` at explicit line breaks (`\n`, `\\n`, `<br>`, `<br/>`,
/// `<br />`) and wraps any line wider than `max_width` so long matrix
/// headers and cell labels stay compact (REQ-224).
fn wrap_text(text: &str, font: Font, family: Family, max_width: Option<f32>) -> Block {
    if text.is_empty() {
        return styled(Vec::new(), font, family);
    }
    let style = Style::from(font);
    let mut lines: Vec<Vec<(String, Style)>> = Vec::new();
    for raw_line in split_explicit_breaks(text) {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some(limit) = max_width else {
            lines.push(vec![(trimmed.to_owned(), style)]);
            continue;
        };
        if measure(trimmed, &style, family) <= limit {
            lines.push(vec![(trimmed.to_owned(), style)]);
            continue;
        }
        let mut current = String::new();
        for word in trimmed.split_whitespace() {
            if current.is_empty() {
                if measure(word, &style, family) <= limit {
                    current.push_str(word);
                } else {
                    for chunk in split_long_token(word, &style, family, limit) {
                        lines.push(vec![(chunk, style)]);
                    }
                }
            } else {
                let candidate = format!("{current} {word}");
                if measure(&candidate, &style, family) <= limit {
                    current = candidate;
                } else {
                    lines.push(vec![(std::mem::take(&mut current), style)]);
                    if measure(word, &style, family) <= limit {
                        current.push_str(word);
                    } else {
                        for chunk in split_long_token(word, &style, family, limit) {
                            lines.push(vec![(chunk, style)]);
                        }
                    }
                }
            }
        }
        if !current.is_empty() {
            lines.push(vec![(current, style)]);
        }
    }
    if lines.is_empty() {
        lines.push(vec![(text.trim().to_owned(), style)]);
    }
    styled(lines, font, family)
}

/// Splits `text` on `\r\n`, `\n`, literal `\n`, and HTML `<br>` / `<br/>` /
/// `<br />` tags (case-insensitive).
fn split_explicit_breaks(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            out.push(&text[start..i]);
            i += 2;
            start = i;
            continue;
        }
        if bytes[i] == b'\n' {
            out.push(&text[start..i]);
            i += 1;
            start = i;
            continue;
        }
        if bytes[i] == b'\\' && bytes.get(i + 1) == Some(&b'n') {
            out.push(&text[start..i]);
            i += 2;
            start = i;
            continue;
        }
        if bytes[i] == b'<'
            && let Some(tag_len) = br_tag_len(&text[i..])
        {
            out.push(&text[start..i]);
            i += tag_len;
            start = i;
            continue;
        }
        i += 1;
    }
    out.push(&text[start..]);
    out
}

fn br_tag_len(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    if bytes.len() < 4
        || bytes[0] != b'<'
        || !bytes[1].eq_ignore_ascii_case(&b'b')
        || !bytes[2].eq_ignore_ascii_case(&b'r')
    {
        return None;
    }
    let mut i = 3;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'/' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
    }
    (i < bytes.len() && bytes[i] == b'>').then_some(i + 1)
}

/// Wraps a single unbroken token wider than `limit`, preferring soft break
/// points (`/`, `_`, `-`, `.`) and falling back to character boundaries.
fn split_long_token(word: &str, style: &Style, family: Family, limit: f32) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut piece = String::new();
    for ch in word.chars() {
        piece.push(ch);
        if matches!(ch, '/' | '_' | '-' | '.') {
            push_piece(&mut chunks, &mut current, &piece, style, family, limit);
            piece.clear();
        }
    }
    if !piece.is_empty() {
        push_piece(&mut chunks, &mut current, &piece, style, family, limit);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn push_piece(
    chunks: &mut Vec<String>,
    current: &mut String,
    piece: &str,
    style: &Style,
    family: Family,
    limit: f32,
) {
    let combined = format!("{current}{piece}");
    if !current.is_empty() && measure(&combined, style, family) <= limit {
        *current = combined;
        return;
    }
    if !current.is_empty() {
        chunks.push(std::mem::take(current));
    }
    if measure(piece, style, family) <= limit {
        current.push_str(piece);
        return;
    }
    for ch in piece.chars() {
        let mut next = current.clone();
        next.push(ch);
        if !current.is_empty() && measure(&next, style, family) > limit {
            chunks.push(std::mem::take(current));
        }
        current.push(ch);
    }
}
