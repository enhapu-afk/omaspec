//! Reading Salt: the lines are cut into blocks that open with `{` and
//! close with `}`, on lines of their own, around a row, or in a row's
//! last cell, and rows of cells apart by `|`.

use super::{Diagram, Item, Lines, Row, Rule, Scroll, Widget};
use crate::Declined;
use crate::common::{Frame, keyword, squeezed_eq};
use crate::source::{Line, offset_in};
use crate::text::Written;

/// How deep blocks may stand in each other.
const MAX_DEPTH: usize = 64;
/// Stands in a row's text for the block that opens in that cell.
const SLOT: &str = "\u{1}";

/// Whether `lines` are Salt in an `@startuml`: the first says `salt`.
pub fn is_salt(lines: &[Line]) -> bool {
    lines.first().is_some_and(|line| {
        squeezed_eq(line.text, "salt")
            || keyword(line.text, "salt")
                .is_some_and(|rest| rest.starts_with('{') || squeezed_eq(rest, "listopeniconic"))
    })
}

/// A piece of the body: a block opened, one closed, or a row's text.
#[derive(Debug, Clone, PartialEq)]
enum Unit {
    Opens {
        kind: char,
        /// A tree's lines, as a grid's kind names them: `{T#`.
        lines: char,
        title: Option<String>,
        no: usize,
    },
    Closes(usize),
    Row(Piece),
    /// The rest of a row after the block in it closed: `} | 3 files`.
    More(Piece),
}

/// A row's words as one line writes them: the line, and the byte its
/// words start at there.
#[derive(Debug, Clone, PartialEq)]
struct Piece {
    text: String,
    line: usize,
    col: usize,
}

/// Where `text`, a slice of the line `whole` whose words start at its
/// byte `at` in the source, is written there.
fn piece(whole: &str, at: usize, line: usize, text: &str) -> Piece {
    Piece {
        text: text.to_owned(),
        line,
        col: at + offset_in(whole, text),
    }
}

/// A row as a block reads it: its text, joined from the pieces after a
/// block in it closes, and where each piece starts in that text.
struct RowText {
    text: String,
    line: usize,
    pieces: Vec<(usize, Written)>,
}

impl RowText {
    fn new(piece: Piece) -> Self {
        let at = Written {
            line: piece.line,
            col: Some(piece.col),
        };
        Self {
            text: piece.text,
            line: piece.line,
            pieces: vec![(0, at)],
        }
    }

    /// Where each of its cells is written: the line, and the byte its
    /// words start at, so words amid others on a line say where they
    /// stand (`Block::written_at`).
    fn spots(&self) -> Vec<Written> {
        cells(&self.text)
            .into_iter()
            .map(|cell| {
                let at = offset_in(&self.text, cell) + (cell.len() - cell.trim_start().len());
                match self.pieces.iter().rev().find(|(start, _)| *start <= at) {
                    Some(&(start, piece)) => Written {
                        line: piece.line,
                        col: piece.col.map(|col| col + at - start),
                    },
                    None => Written {
                        line: self.line,
                        col: None,
                    },
                }
            })
            .collect()
    }

    /// Its cells, trimmed, each with where it is written.
    fn placed(&self) -> Vec<(String, Written)> {
        cells(&self.text)
            .into_iter()
            .map(|cell| cell.trim().to_owned())
            .zip(self.spots())
            .collect()
    }
}

pub fn parse(lines: &[Line]) -> Result<Diagram, Declined> {
    let mut frame = Frame::default();
    let mut units = Vec::new();
    let mut at = 0;
    let mut started = false;
    let mut standalone_icons = false;
    while at < lines.len() {
        let Line {
            no, text, at: col, ..
        } = lines[at];
        if !started && squeezed_eq(text, "salt") {
            at += 1;
            continue;
        }
        // The frame's lines stand outside the window.
        if (!started || standalone_icons || units_closed(&units))
            && let Some(next) = frame.line(lines, at)?
        {
            at = next;
            continue;
        }
        if !started {
            if squeezed_eq(text, "listopeniconic") {
                standalone_icons = true;
                started = true;
                at += 1;
                continue;
            }
            if let Some(rest) = keyword(text, "salt") {
                if squeezed_eq(rest, "listopeniconic") {
                    standalone_icons = true;
                    started = true;
                    at += 1;
                    continue;
                }
                if rest.starts_with('{') {
                    started = true;
                    cut(rest, no, col + offset_in(text, rest), &mut units)?;
                    at += 1;
                    continue;
                }
            }
        }
        if standalone_icons {
            return Err(Declined::at(no, "a Salt diagram has one window"));
        }
        started = true;
        cut(text, no, col, &mut units)?;
        at += 1;
    }
    if standalone_icons {
        return Ok(Diagram {
            root: open_iconic_grid(),
            frame,
        });
    }
    let mut cursor = 0;
    let root = match units.first() {
        Some(Unit::Opens { .. }) => block(&units, &mut cursor, 0)?,
        Some(
            Unit::Row(Piece { line: no, .. })
            | Unit::More(Piece { line: no, .. })
            | Unit::Closes(no),
        ) => {
            return Err(Declined::at(*no, "a Salt window starts with `{`"));
        }
        None => {
            return Err(Declined {
                line: None,
                reason: "a Salt diagram needs a window: `{ … }`".into(),
                refused: true,
            });
        }
    };
    if let Some(unit) = units.get(cursor) {
        let no = match unit {
            Unit::Opens { no, .. }
            | Unit::Closes(no)
            | Unit::Row(Piece { line: no, .. })
            | Unit::More(Piece { line: no, .. }) => *no,
        };
        return Err(Declined::at(no, "a Salt diagram has one window"));
    }
    Ok(Diagram { root, frame })
}

/// Whether every block opened so far is closed again.
fn units_closed(units: &[Unit]) -> bool {
    let opened = units
        .iter()
        .filter(|u| matches!(u, Unit::Opens { .. }))
        .count();
    let closed = units
        .iter()
        .filter(|u| matches!(u, Unit::Closes(_)))
        .count();
    !units.is_empty() && opened == closed
}

/// A line cut into units; its words start at the byte `col` of the
/// source's line.
fn cut(text: &str, no: usize, col: usize, units: &mut Vec<Unit>) -> Result<(), Declined> {
    let whole = text;
    let mut rest = text.trim();
    // One or more blocks in a row close, and the row goes on.
    if rest.starts_with('}') {
        let mut probe = rest;
        let mut count = 0usize;
        while let Some(after) = probe.strip_prefix('}') {
            count += 1;
            probe = after.trim_start();
        }
        if probe.starts_with('|') {
            for _ in 0..count {
                units.push(Unit::Closes(no));
            }
            if let Some(pos) = unmatched_close_before_pipe(probe) {
                let before = probe[..pos].trim_end();
                if !before.is_empty() {
                    row_text(before, (whole, no, col), units, true)?;
                }
                let tail = &probe[pos..];
                return cut(tail, no, col + offset_in(whole, tail), units);
            }
            if let Some((before, trailing)) = closing_many(probe) {
                let before = before.trim_end();
                if !before.is_empty() {
                    row_text(before, (whole, no, col), units, true)?;
                }
                for _ in 0..trailing {
                    units.push(Unit::Closes(no));
                }
                return Ok(());
            }
            return row_text(probe, (whole, no, col), units, true);
        }
    }
    // A block written whole at the start of a row, more cells after it
    // (`{ [4] | [5] } | [OK]`), is that row's cell, not a block that opens.
    let celled = rest.starts_with('{')
        && whole_block(rest).is_some_and(|end| rest[end..].trim_start().starts_with('|'));
    if !celled && let Some(after) = rest.strip_prefix('{') {
        rest = opener(after, no, units)?.trim();
        while rest.starts_with('{') && whole_block(rest).is_none() {
            rest = opener(&rest[1..], no, units)?.trim();
        }
    }
    let rest = rest.trim();
    if rest.is_empty() {
        return Ok(());
    }
    // A row with content before an unmatched `}` that continues with `|` on
    // the same line (`A1 } | { B1`, REQ-152 follow-up).
    if let Some(pos) = unmatched_close_before_pipe(rest) {
        let before = rest[..pos].trim();
        if !before.is_empty() {
            for sub in slash_rows(before) {
                if !sub.is_empty() {
                    units.push(Unit::Row(piece(whole, col, no, sub)));
                }
            }
        }
        let tail = &rest[pos..];
        return cut(tail, no, col + offset_in(whole, tail), units);
    }
    match closing_many(rest) {
        Some((before, count)) => {
            let trimmed = before.trim();
            if !trimmed.is_empty() {
                for sub in slash_rows(trimmed) {
                    if !sub.is_empty() {
                        units.push(Unit::Row(piece(whole, col, no, sub)));
                    }
                }
            }
            for _ in 0..count {
                units.push(Unit::Closes(no));
            }
            Ok(())
        }
        None => row_text(rest, (whole, no, col), units, false),
    }
}

/// Byte index of the first unmatched `}` outside quotes that is followed
/// (after optional additional `}` and spaces) by `|`: e.g. `A1 } | { B1`.
fn unmatched_close_before_pipe(text: &str) -> Option<usize> {
    let mut quoted = false;
    let mut depth = 0usize;
    for (i, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '{' if !quoted => depth += 1,
            '}' if !quoted => {
                if depth == 0 {
                    let mut probe = &text[i..];
                    while let Some(after) = probe.strip_prefix('}') {
                        probe = after.trim_start();
                    }
                    return probe.starts_with('|').then_some(i);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

/// The block that opens after a `{`: its kind, a tree's lines or scroll
/// mode and a group's title; the text after them.
fn opener<'a>(after: &'a str, no: usize, units: &mut Vec<Unit>) -> Result<&'a str, Declined> {
    let kind = after
        .chars()
        .next()
        .filter(|c| matches!(c, '+' | '#' | '!' | '-' | '^' | '/' | '*' | 'T' | 'S'))
        .unwrap_or(' ');
    let mut rest = if kind == ' ' {
        after
    } else {
        &after[kind.len_utf8()..]
    };
    let mut lines = ' ';
    if kind == 'T'
        && let Some(c) = rest
            .chars()
            .next()
            .filter(|c| matches!(c, '+' | '#' | '!' | '-'))
    {
        lines = c;
        rest = &rest[c.len_utf8()..];
    } else if kind == 'S' {
        if rest.starts_with('I')
            && rest[1..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_ascii_alphabetic())
        {
            lines = 'I';
            rest = &rest[1..];
        } else if let Some(after_dash) = rest.strip_prefix('-') {
            lines = '-';
            rest = after_dash;
        }
    }
    let mut title = None;
    if kind == '^' {
        let trimmed = rest.trim_start();
        if let Some(quoted) = trimmed.strip_prefix('"') {
            let end = quoted
                .find('"')
                .ok_or_else(|| Declined::at(no, "a group's title needs its closing quote"))?;
            title = Some(quoted[..end].to_owned());
            rest = &quoted[end + 1..];
        }
    }
    units.push(Unit::Opens {
        kind,
        lines,
        title,
        no,
    });
    Ok(rest)
}

/// A row, or the rest of one (`more`). A block that opens in its last
/// cell, `Files | {T`, stands in it as a slot, and opens.
fn row_text(
    text: &str,
    (whole, no, col): (&str, usize, usize),
    units: &mut Vec<Unit>,
    more: bool,
) -> Result<(), Declined> {
    let all = cells(text);
    let opens = all
        .last()
        .filter(|last| all.len() > 1 && last.trim_start().starts_with('{') && balance(last) > 0)
        .copied();
    let mut written = piece(whole, col, no, text);
    if let Some(last) = opens {
        written.text = format!("{}{SLOT}", &text[..text.len() - last.len()]);
    }
    units.push(if more {
        Unit::More(written)
    } else {
        Unit::Row(written)
    });
    if let Some(last) = opens {
        let rest = opener(&last.trim_start()[1..], no, units)?.trim();
        if !rest.is_empty() {
            cut(rest, no, col + offset_in(whole, rest), units)?;
        }
    }
    Ok(())
}

/// The text before one or more `}` that end `text`, outside quotes, where
/// they close blocks around the line: not one a cell writes whole (`A | {
/// [7] | [8] }`).
fn closing_many(text: &str) -> Option<(&str, usize)> {
    let mut cur = text;
    let mut count = 0usize;
    while balance(cur) < 0 {
        let before = cur.trim_end().strip_suffix('}')?;
        if before.matches('"').count() % 2 != 0 {
            break;
        }
        cur = before;
        count += 1;
    }
    (count > 0).then_some((cur, count))
}

/// Splits inline row separators (` / `) outside quotes, brackets, tags and
/// nested blocks (`{ [Top] / [Bottom] }`).
fn slash_rows(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut quoted, mut square, mut angle, mut brace) = (false, 0usize, 0usize, 0usize);
    let bytes = text.as_bytes();
    let mut start = 0;
    for (i, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '[' if !quoted => square += 1,
            ']' if !quoted => square = square.saturating_sub(1),
            '<' if !quoted => angle += 1,
            '>' if !quoted => angle = angle.saturating_sub(1),
            '{' if !quoted => brace += 1,
            '}' if !quoted => brace = brace.saturating_sub(1),
            '/' if !quoted && square == 0 && angle == 0 && brace == 0 => {
                let space_before = i > start && bytes[i - 1].is_ascii_whitespace();
                let space_after = i + 1 < bytes.len() && bytes[i + 1].is_ascii_whitespace();
                if space_before && space_after {
                    out.push(text[start..i].trim());
                    start = i + 1;
                }
            }
            _ => {}
        }
    }
    out.push(text[start..].trim());
    out
}

/// How many more `{` than `}` `text` writes outside quotes.
fn balance(text: &str) -> isize {
    let mut quoted = false;
    let mut depth = 0isize;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            '{' if !quoted => depth += 1,
            '}' if !quoted => depth -= 1,
            _ => {}
        }
    }
    depth
}

/// Where the block that opens `text` closes again within it: the byte
/// after its `}`.
fn whole_block(text: &str) -> Option<usize> {
    let mut quoted = false;
    let mut depth = 0usize;
    for (at, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '{' if !quoted => depth += 1,
            '}' if !quoted => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(at + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether `row` ends with a trailing column separator `|` waiting for the
/// next line's cell or block (excluding a bare `|` line, which Java treats as
/// its own row).
fn continues_row(row: &RowText) -> bool {
    let trimmed = row.text.trim();
    trimmed != "|" && trimmed.ends_with('|')
}

/// The block that opens at `units[*at]`, read up to its close.
fn block(units: &[Unit], at: &mut usize, depth: usize) -> Result<Widget, Declined> {
    let Some(Unit::Opens {
        kind,
        lines,
        title,
        no,
    }) = units.get(*at).cloned()
    else {
        return Err(Declined {
            line: None,
            reason: "a Salt block opens with `{`".into(),
            refused: true,
        });
    };
    if depth > MAX_DEPTH {
        return Err(Declined::at(no, "Salt blocks nest too deep"));
    }
    *at += 1;
    let mut rows: Vec<RowText> = Vec::new();
    // The blocks inside, each in its row's slot: a block on a line of its
    // own starts a row of its own, which may go on after its close.
    let mut slotted: Vec<(usize, Widget)> = Vec::new();
    let mut open_slots = 0;
    loop {
        match units.get(*at).cloned() {
            None => return Err(Declined::at(no, "this block has no `}`")),
            Some(Unit::Closes(_)) => {
                *at += 1;
                break;
            }
            Some(Unit::Row(piece)) => {
                // A row ending with a trailing `|` continues onto the next
                // line as its next column, matching Java PlantUML (REQ-168).
                if rows.last().is_some_and(continues_row) {
                    let row = rows.last_mut().unwrap();
                    open_slots += piece.text.matches(SLOT).count();
                    let spot = Written {
                        line: piece.line,
                        col: Some(piece.col),
                    };
                    row.pieces.push((row.text.len(), spot));
                    row.text.push_str(&piece.text);
                } else {
                    open_slots = piece.text.matches(SLOT).count();
                    rows.push(RowText::new(piece));
                }
                *at += 1;
            }
            Some(Unit::More(piece)) => {
                let Some(row) = rows.last_mut() else {
                    return Err(Declined::at(
                        piece.line,
                        "this `}` closes no block in a row",
                    ));
                };
                open_slots += piece.text.matches(SLOT).count();
                // What follows the close is that line's (`} | 3 files`).
                let spot = Written {
                    line: piece.line,
                    col: Some(piece.col),
                };
                row.pieces.push((row.text.len(), spot));
                row.text.push_str(&piece.text);
                *at += 1;
            }
            Some(Unit::Opens { no: opened, .. }) => {
                // A block on a line of its own starts a new row, unless the
                // previous row ended with a trailing `|` waiting for the next
                // column's block (REQ-168).
                if open_slots == 0 {
                    if rows.last().is_some_and(continues_row) {
                        let row = rows.last_mut().unwrap();
                        let spot = Written {
                            line: opened,
                            col: Some(0),
                        };
                        row.pieces.push((row.text.len(), spot));
                        row.text.push_str(SLOT);
                    } else {
                        rows.push(RowText::new(Piece {
                            text: SLOT.to_owned(),
                            line: opened,
                            col: 0,
                        }));
                    }
                    open_slots = 1;
                }
                let inner = block(units, at, depth + 1)?;
                open_slots -= 1;
                slotted.push((rows.len() - 1, inner));
            }
        }
    }
    match kind {
        '/' => tab_block(&rows, slotted, depth),
        '*' => menu_block(&rows, slotted, depth),
        'T' => {
            let mut items = Vec::with_capacity(rows.len());
            let mut slotted = slotted.into_iter().peekable();
            for (i, written) in rows.iter().enumerate() {
                let mut blocks = Vec::new();
                while let Some((_, widget)) = slotted.next_if(|(at, _)| *at == i) {
                    blocks.push(widget);
                }
                items.push(tree_item(written, blocks, depth)?);
            }
            Ok(Widget::Tree {
                lines: lines_of(lines),
                items,
            })
        }
        _ => {
            let mut grid = Vec::with_capacity(rows.len());
            let mut slotted = slotted.into_iter().peekable();
            for (i, written) in rows.iter().enumerate() {
                let mut blocks = Vec::new();
                while let Some((_, widget)) = slotted.next_if(|(at, _)| *at == i) {
                    blocks.push(widget);
                }
                grid.push(row(&written.text, written.line, blocks, depth)?);
            }
            let body = Widget::Grid {
                lines: if kind == 'S' {
                    Lines::None
                } else {
                    lines_of(kind)
                },
                rows: grid,
                written: rows.iter().map(RowText::spots).collect(),
            };
            Ok(match kind {
                '^' => Widget::Group {
                    title: title.unwrap_or_default(),
                    body: Box::new(body),
                },
                'S' => Widget::Scroll {
                    bars: match lines {
                        'I' => Scroll::Vertical,
                        '-' => Scroll::Horizontal,
                        _ => Scroll::Both,
                    },
                    body: Box::new(body),
                },
                _ => body,
            })
        }
    }
}

/// Tabs (`{/ … }`), with optional nested sub-blocks.
fn tab_block(
    rows: &[RowText],
    slotted: Vec<(usize, Widget)>,
    depth: usize,
) -> Result<Widget, Declined> {
    let mut tabs = Vec::new();
    let mut body = Vec::new();
    let mut slotted = slotted.into_iter().peekable();
    for (i, row_text) in rows.iter().enumerate() {
        let mut blocks = Vec::new();
        while let Some((_, w)) = slotted.next_if(|(at, _)| *at == i) {
            blocks.push(w);
        }
        let mut blocks = blocks.into_iter();
        for (cell, spot) in row_text.placed() {
            if cell == SLOT {
                if let Some(w) = blocks.next() {
                    body.push(w);
                }
            } else if cell.starts_with('{') {
                body.push(widget(&cell, row_text.line, depth)?);
            } else if !cell.is_empty() {
                tabs.push((cell, spot));
            }
        }
    }
    if body.is_empty() {
        Ok(Widget::Tabs(tabs))
    } else {
        Ok(Widget::TabPane { tabs, body })
    }
}

/// Menu (`{* … }`), with optional nested sub-blocks or pulldown submenu rows.
fn menu_block(
    rows: &[RowText],
    slotted: Vec<(usize, Widget)>,
    depth: usize,
) -> Result<Widget, Declined> {
    let mut bar = Vec::new();
    let mut sub = Vec::new();
    let mut slotted = slotted.into_iter().peekable();
    for (i, row_text) in rows.iter().enumerate() {
        let mut blocks = Vec::new();
        while let Some((_, w)) = slotted.next_if(|(at, _)| *at == i) {
            blocks.push(w);
        }
        let mut blocks = blocks.into_iter();
        if i == 0 {
            for (cell, spot) in row_text.placed() {
                if cell == SLOT {
                    if let Some(w) = blocks.next() {
                        sub.push(w);
                    }
                } else if cell.starts_with('{') {
                    sub.push(widget(&cell, row_text.line, depth)?);
                } else if !cell.is_empty() {
                    bar.push((cell, spot));
                }
            }
        } else if row_text.text.trim() == SLOT {
            if let Some(w) = blocks.next() {
                sub.push(w);
            }
        } else if row_text.text.trim().starts_with('{') {
            sub.push(widget(row_text.text.trim(), row_text.line, depth)?);
        } else {
            // Pulldown submenu row: `MenuName | Item1 | - | Item2`.
            let entries = row_text.placed();
            let start = usize::from(entries.len() > 1);
            let mut popup_rows = Vec::new();
            for (entry, _) in entries.into_iter().skip(start) {
                if entry == "-" {
                    popup_rows.push(Row::Rule(Rule::Line));
                } else if let Some(rule) = rule_of(&entry) {
                    popup_rows.push(Row::Rule(rule));
                } else if entry == SLOT {
                    if let Some(w) = blocks.next() {
                        popup_rows.push(Row::Cells(vec![w]));
                    }
                } else {
                    popup_rows.push(Row::Cells(vec![widget(&entry, row_text.line, depth)?]));
                }
            }
            if !popup_rows.is_empty() {
                sub.push(Widget::Grid {
                    lines: Lines::Frame,
                    rows: popup_rows,
                    written: Vec::new(),
                });
            }
        }
    }
    if sub.is_empty() {
        Ok(Widget::Menu(bar))
    } else {
        Ok(Widget::MenuPane { bar, sub })
    }
}

/// The lines a grid's kind, or a tree's, names.
fn lines_of(kind: char) -> Lines {
    match kind {
        '+' => Lines::Frame,
        '#' => Lines::All,
        '!' => Lines::Columns,
        '-' => Lines::Rows,
        _ => Lines::None,
    }
}

/// A tree's item: `++ Europe | 744` stands at 2, with a cell beside it;
/// its label written after its `+`s. Cells or standalone rows may hold
/// nested sub-blocks.
fn tree_item(row: &RowText, blocks: Vec<Widget>, depth: usize) -> Result<Item, Declined> {
    let mut blocks = blocks.into_iter();
    if row.text.trim() == SLOT {
        let w = blocks
            .next()
            .ok_or_else(|| Declined::at(row.line, "this row's block has no `}`"))?;
        return Ok(Item {
            depth: 0,
            label: String::new(),
            cells: Vec::new(),
            at: Vec::new(),
            widgets: vec![Some(w)],
        });
    }
    let all = cells(&row.text);
    let first = all.first().copied().unwrap_or_default();
    let mut at = row.spots();
    let marked = first.trim_start();
    let item_depth = marked.chars().take_while(|c| *c == '+').count().max(1);
    let after_plus = marked.trim_start_matches('+');
    if let Some(label) = at.first_mut() {
        let skip = marked.len() - after_plus.trim_start().len();
        label.col = label.col.map(|col| col + skip);
    }
    let raw_label = after_plus.trim();
    let mut widgets: Vec<Option<Widget>> = Vec::with_capacity(all.len());
    let mut has_widget = false;
    let label = if raw_label == SLOT {
        has_widget = true;
        widgets.push(Some(blocks.next().ok_or_else(|| {
            Declined::at(row.line, "this row's block has no `}`")
        })?));
        String::new()
    } else if raw_label.starts_with('{') {
        has_widget = true;
        widgets.push(Some(widget(raw_label, row.line, depth)?));
        String::new()
    } else {
        widgets.push(None);
        raw_label.to_owned()
    };
    let mut extra_cells = Vec::with_capacity(all.len().saturating_sub(1));
    for cell in all.into_iter().skip(1) {
        let trimmed = cell.trim();
        if trimmed == SLOT {
            has_widget = true;
            widgets.push(Some(blocks.next().ok_or_else(|| {
                Declined::at(row.line, "this row's block has no `}`")
            })?));
            extra_cells.push(String::new());
        } else if trimmed.starts_with('{') {
            has_widget = true;
            widgets.push(Some(widget(trimmed, row.line, depth)?));
            extra_cells.push(String::new());
        } else {
            widgets.push(None);
            extra_cells.push(trimmed.to_owned());
        }
    }
    if !has_widget {
        widgets.clear();
    }
    Ok(Item {
        depth: item_depth,
        label,
        cells: extra_cells,
        at,
        widgets,
    })
}

/// Whether `text` is a divider rule (`--`, `==`, `..`, `~~`, two or more
/// of the same mark).
fn rule_of(text: &str) -> Option<Rule> {
    let t = text.trim();
    if t.len() < 2 {
        return None;
    }
    let first = *t.as_bytes().first()?;
    if !t.bytes().all(|b| b == first) {
        return None;
    }
    match first {
        b'-' => Some(Rule::Line),
        b'=' => Some(Rule::Double),
        b'.' => Some(Rule::Dotted),
        b'~' => Some(Rule::Dashed),
        _ => None,
    }
}

/// One row: a rule, or its cells; `blocks` stand in its slots.
fn row(text: &str, no: usize, blocks: Vec<Widget>, depth: usize) -> Result<Row, Declined> {
    let split = cells(text);
    if split.len() == 1
        && let Some(rule) = rule_of(text)
    {
        return Ok(Row::Rule(rule));
    }
    let mut blocks = blocks.into_iter();
    split
        .into_iter()
        .map(|cell| {
            if cell.trim() == SLOT {
                blocks
                    .next()
                    .ok_or_else(|| Declined::at(no, "this row's block has no `}`"))
            } else {
                widget(cell, no, depth)
            }
        })
        .collect::<Result<_, _>>()
        .map(Row::Cells)
}

/// The widget a cell's text writes; a block written whole in it (`{ [7]
/// | [8] }`) a grid of its own, as PlantUML draws one.
fn widget(text: &str, no: usize, depth: usize) -> Result<Widget, Declined> {
    let text = text.trim();
    if text.is_empty() || text == "." || text == "*" {
        return Ok(Widget::Empty);
    }
    if squeezed_eq(text, "listopeniconic") {
        return Ok(open_iconic_grid());
    }
    if let Some(rule) = rule_of(text) {
        return Ok(Widget::Rule(rule));
    }
    let lower = text.to_ascii_lowercase();
    for (mark, on) in [("[x]", true), ("[]", false), ("[ ]", false)] {
        if lower.starts_with(mark) {
            return Ok(Widget::Check {
                on,
                label: text[mark.len()..].trim().to_owned(),
            });
        }
    }
    for (mark, on) in [("(x)", true), ("()", false), ("( )", false)] {
        if lower.starts_with(mark) {
            return Ok(Widget::Radio {
                on,
                label: text[mark.len()..].trim().to_owned(),
            });
        }
    }
    if let Some(inner) = text.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        // Its spaces are kept: they widen the button, as PlantUML's.
        return Ok(Widget::Button(inner.to_owned()));
    }
    if let Some(inner) = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        return Ok(Widget::Field(inner.trim_end().to_owned()));
    }
    if let Some(inner) = text.strip_prefix('^').and_then(|t| t.strip_suffix('^')) {
        return Ok(Widget::Drop(inner.trim().to_owned()));
    }
    if text.starts_with('{') {
        if whole_block(text) != Some(text.len()) {
            return Err(Declined::at(
                no,
                "a block inside a row is not supported yet; give it a row of its own",
            ));
        }
        if depth > MAX_DEPTH {
            return Err(Declined::at(no, "Salt blocks nest too deep"));
        }
        let mut units = Vec::new();
        cut(text, no, 0, &mut units)?;
        let mut at = 0;
        let inner = block(&units, &mut at, depth + 1)?;
        if at < units.len() {
            return Err(Declined::at(no, "a block in a cell holds one block"));
        }
        return Ok(inner);
    }
    Ok(Widget::Text(text.to_owned()))
}

/// Table of every icon in Open Iconic with its `<&name>` tag (`listopeniconic`).
fn open_iconic_grid() -> Widget {
    const COLS: usize = 5;
    let names: Vec<&'static str> = crate::icons::open_iconic_names().collect();
    let mut rows = Vec::with_capacity(names.len().div_ceil(COLS));
    for chunk in names.chunks(COLS) {
        let mut row_cells: Vec<Widget> = chunk
            .iter()
            .map(|name| Widget::Text(format!("<&{name}> ~<&{name}>")))
            .collect();
        while row_cells.len() < COLS {
            row_cells.push(Widget::Empty);
        }
        rows.push(Row::Cells(row_cells));
    }
    Widget::Grid {
        lines: Lines::All,
        rows,
        written: Vec::new(),
    }
}

/// The cells of a row, apart by `|` outside quotes, brackets, tags and
/// blocks written whole in a cell (`{ [7] | [8] }`).
fn cells(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut quoted, mut square, mut angle, mut brace) = (false, 0usize, 0usize, 0usize);
    let mut start = 0;
    for (i, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '[' if !quoted => square += 1,
            ']' if !quoted => square = square.saturating_sub(1),
            '<' if !quoted => angle += 1,
            '>' if !quoted => angle = angle.saturating_sub(1),
            '{' if !quoted => brace += 1,
            '}' if !quoted => brace = brace.saturating_sub(1),
            '|' if !quoted && square == 0 && angle == 0 && brace == 0 => {
                out.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&text[start..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<Line<'_>> {
        text.lines()
            .enumerate()
            .map(|(no, text)| Line {
                no,
                text: text.trim(),
                at: 0,
                indent: 0,
                blank_before: 0,
            })
            .collect()
    }

    /// REQ-152: a block written whole in a cell is a grid of its own, at
    /// the start of a row, among other cells and alone, as PlantUML draws
    /// it, where it had been declined.
    #[test]
    fn a_block_written_whole_in_a_cell_is_a_grid() {
        let d = parse(&lines(
            "{+\nNumber | { [ 7 ] | [ 8 ] | [ 9 ] }\n{ [ 4 ] | [ 5 ] } | [ OK ]\n{ { [ 1 ] | [ 2 ] } }\n}",
        ))
        .unwrap();
        let Widget::Grid { rows, .. } = d.root else {
            panic!("a grid");
        };
        let cells = |row: &Row| match row {
            Row::Cells(cells) => cells.clone(),
            other => panic!("{other:?}"),
        };
        let first = cells(&rows[0]);
        assert!(matches!(first[1], Widget::Grid { .. }), "{first:?}");
        let second = cells(&rows[1]);
        assert!(
            matches!(second[0], Widget::Grid { .. }) && second.len() == 2,
            "{second:?}"
        );
        let third = cells(&rows[2]);
        assert!(matches!(third[0], Widget::Grid { .. }), "{third:?}");
        // Nested deep, it declines rather than run out of stack.
        let deep = format!("{{+\n{}x{}\n}}", "{ ".repeat(200), " }".repeat(200));
        assert!(parse(&lines(&deep)).is_err());
    }

    #[test]
    fn a_window_of_widgets_is_read() {
        let d = parse(&lines(
            "{+\nLogin | \"MyName  \"\n[X] Remember | () Never\n--\n{^\"Box\"\n  Plan | ^Pro^\n}\n{/ General | Fonts }\n{T\n+ a\n++ b\n}\n[Cancel] | [ OK ] }",
        ))
        .unwrap();
        let Widget::Grid {
            lines,
            rows,
            written,
        } = d.root
        else {
            panic!("a grid");
        };
        assert_eq!(lines, Lines::Frame);
        // Each row by the line it starts on: a block's, its opening line;
        // each cell by the byte its words start at.
        let starts: Vec<usize> = written.iter().map(|row| row[0].line).collect();
        assert_eq!(starts, [1, 2, 3, 4, 7, 8, 12]);
        assert_eq!(written[0], [at(1, 0), at(1, 8)]);
        assert_eq!(
            rows[0],
            Row::Cells(vec![
                Widget::Text("Login".into()),
                Widget::Field("MyName".into())
            ])
        );
        assert_eq!(
            rows[1],
            Row::Cells(vec![
                Widget::Check {
                    on: true,
                    label: "Remember".into()
                },
                Widget::Radio {
                    on: false,
                    label: "Never".into()
                }
            ])
        );
        assert_eq!(rows[2], Row::Rule(Rule::Line));
        let Row::Cells(group) = &rows[3] else {
            panic!()
        };
        assert!(matches!(&group[0], Widget::Group { title, .. } if title == "Box"));
        assert_eq!(
            rows[4],
            Row::Cells(vec![Widget::Tabs(vec![
                ("General".into(), at(7, 3)),
                ("Fonts".into(), at(7, 13))
            ])])
        );
        assert_eq!(
            rows[5],
            Row::Cells(vec![Widget::Tree {
                lines: Lines::None,
                items: vec![item(1, "a", &[], 9, &[2]), item(2, "b", &[], 10, &[3])]
            }])
        );
        assert_eq!(
            rows[6],
            Row::Cells(vec![
                Widget::Button("Cancel".into()),
                Widget::Button(" OK ".into())
            ])
        );
    }

    fn at(line: usize, col: usize) -> Written {
        Written {
            line,
            col: Some(col),
        }
    }

    /// An item of a tree on `line`, its label and its cells from the
    /// bytes `cols` on.
    fn item(depth: usize, label: &str, cells: &[&str], line: usize, cols: &[usize]) -> Item {
        Item {
            depth,
            label: label.into(),
            cells: cells.iter().map(|c| (*c).into()).collect(),
            at: cols.iter().map(|&col| at(line, col)).collect(),
            widgets: Vec::new(),
        }
    }

    #[test]
    fn a_tree_keeps_its_columns_and_its_lines() {
        let d = parse(&lines(
            "{#\nName | Value\n{T#\n+ World | Population\n++ Europe | 744\n}\nNotes | 12 KB\n}",
        ))
        .unwrap();
        let Widget::Grid { rows, .. } = d.root else {
            panic!("a grid");
        };
        assert_eq!(
            rows[1],
            Row::Cells(vec![Widget::Tree {
                lines: Lines::All,
                items: vec![
                    item(1, "World", &["Population"], 3, &[2, 10]),
                    item(2, "Europe", &["744"], 4, &[3, 12])
                ]
            }])
        );
        assert_eq!(
            rows[2],
            Row::Cells(vec![
                Widget::Text("Notes".into()),
                Widget::Text("12 KB".into())
            ])
        );
    }

    #[test]
    fn a_block_stands_in_a_row_s_last_cell_and_the_row_goes_on() {
        let d = parse(&lines(
            "{#\nFolder | Size\nFiles | {T\n+ src\n++ main.rs\n} | 3 files\nNotes | {\n[OK] | [Cancel]\n}\nLast | end\n}",
        ))
        .unwrap();
        let Widget::Grid { rows, written, .. } = d.root else {
            panic!("a grid");
        };
        assert_eq!(rows.len(), 4, "{rows:?}");
        // What follows the block's close is that line's.
        assert_eq!(written[1][0], at(2, 0));
        assert_eq!(written[1][2], at(5, 4));
        assert_eq!(
            rows[1],
            Row::Cells(vec![
                Widget::Text("Files".into()),
                Widget::Tree {
                    lines: Lines::None,
                    items: vec![
                        item(1, "src", &[], 3, &[2]),
                        item(2, "main.rs", &[], 4, &[3])
                    ]
                },
                Widget::Text("3 files".into())
            ])
        );
        let Row::Cells(notes) = &rows[2] else {
            panic!("a row");
        };
        assert!(matches!(&notes[1], Widget::Grid { rows, .. } if rows.len() == 1));
        assert_eq!(
            rows[3],
            Row::Cells(vec![
                Widget::Text("Last".into()),
                Widget::Text("end".into())
            ])
        );
        // A block on a line of its own starts its row, which goes on too.
        let d = parse(&lines(
            "{#
{T
+ src
} | 3 files
Notes | 12 KB
}",
        ))
        .unwrap();
        let Widget::Grid { rows, .. } = d.root else {
            panic!("a grid");
        };
        assert_eq!(
            rows[0],
            Row::Cells(vec![
                Widget::Tree {
                    lines: Lines::None,
                    items: vec![item(1, "src", &[], 2, &[2])]
                },
                Widget::Text("3 files".into())
            ])
        );
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn what_it_does_not_read_names_its_line() {
        for (text, line, part) in [
            ("{\nA | B\n", 0, "no `}`"),
            ("A | B", 0, "starts with"),
            ("{\nA\n}\n{\nB\n}", 3, "one window"),
        ] {
            let err = parse(&lines(text)).unwrap_err();
            assert_eq!(err.line, Some(line), "{text}");
            assert!(err.reason.contains(part), "{text}: {}", err.reason);
        }
    }

    /// REQ-168: multiline groups connected with a trailing `|` (`} |\n{^"..."`
    /// or `Left |\n{^"..."`) sit side by side as columns in one row, matching
    /// Java PlantUML instead of stacking vertically.
    #[test]
    fn multiline_groups_connected_by_pipe_sit_side_by_side() {
        let d = parse(&lines(
            "{\n{^\"Left\"\nA1\n} |\n{^\"Middle\"\nB1\n} |\n{^\"Right\"\nC1\n}\n}",
        ))
        .unwrap();
        let Widget::Grid { rows, .. } = d.root else {
            panic!("a grid");
        };
        assert_eq!(
            rows.len(),
            1,
            "all three groups belong to one row: {rows:?}"
        );
        let Row::Cells(cols) = &rows[0] else {
            panic!("a row of cells");
        };
        assert_eq!(cols.len(), 3, "{cols:?}");
        assert!(matches!(&cols[0], Widget::Group { title, .. } if title == "Left"));
        assert!(matches!(&cols[1], Widget::Group { title, .. } if title == "Middle"));
        assert!(matches!(&cols[2], Widget::Group { title, .. } if title == "Right"));

        // Plain cell ending with `|` also places the following multiline group
        // in the next column of the same row.
        let d = parse(&lines("{\nLeft |\n{^\"Right\"\nB1\n}\n}")).unwrap();
        let Widget::Grid { rows, .. } = d.root else {
            panic!("a grid");
        };
        assert_eq!(rows.len(), 1, "{rows:?}");
        let Row::Cells(cols) = &rows[0] else {
            panic!("a row of cells");
        };
        assert_eq!(cols.len(), 2, "{cols:?}");
        assert_eq!(cols[0], Widget::Text("Left".into()));
        assert!(matches!(&cols[1], Widget::Group { title, .. } if title == "Right"));
    }

    /// REQ-152 follow-up: `} | {` on one line — including content before `}`,
    /// trailing `}` closing outer blocks, and nested `{` opening after `|` —
    /// parses cleanly instead of failing with a misleading missing-`}` error.
    #[test]
    fn inline_close_pipe_open_parses_cleanly() {
        // Content before `} | {` on the same line (`a2 } | { b1`).
        let d = parse(&lines("{\n{ a1\na2 } | { b1\nb2 }\n}")).unwrap();
        let Widget::Grid { rows, .. } = d.root else {
            panic!("a grid");
        };
        assert_eq!(rows.len(), 1, "{rows:?}");
        let Row::Cells(cols) = &rows[0] else {
            panic!("cells");
        };
        assert_eq!(cols.len(), 2, "{cols:?}");

        // Trailing `}` closing the outer block on the same line (`} | { [OK] } }`).
        let d = parse(&lines("{\n{\na1\n} | { [OK] } }")).unwrap();
        let Widget::Grid { rows, .. } = d.root else {
            panic!("a grid");
        };
        assert_eq!(rows.len(), 1, "{rows:?}");
        let Row::Cells(cols) = &rows[0] else {
            panic!("cells");
        };
        assert_eq!(cols.len(), 2, "{cols:?}");

        // Nested `{` opening after `} | {` (`} | { {^"B"`).
        let d = parse(&lines("{\n{^\"A\"\na1\n} | { {^\"B\"\nb1\n}\n}\n}")).unwrap();
        let Widget::Grid { rows, .. } = d.root else {
            panic!("a grid");
        };
        assert_eq!(rows.len(), 1, "{rows:?}");
        let Row::Cells(cols) = &rows[0] else {
            panic!("cells");
        };
        assert_eq!(cols.len(), 2, "{cols:?}");
    }
}
