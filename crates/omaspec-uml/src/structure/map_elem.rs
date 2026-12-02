//! PlantUML `map` elements (`map Name { key => value, key *-> Target }`).
//!
//! A `map` is stored as an [`Element`] of [`Shape::Object`] with
//! `data = Some("map")` and one [`Member`] per row, so member links
//! (`key *-> Target`, `Other --> Map::key`) and notes (`note right of
//! Map::key`) resolve to the exact row through the existing member-routing
//! pass.

use super::skin::Look;
use super::{Dash, Element, Member, Slot};
use crate::Declined;
use crate::common::{Text, text_at};
use crate::svg::{Align, Canvas, Layer, Stroke};
use crate::text::{self, Block, Family};

/// Stored in [`Element::data`] to mark a `map` element without altering
/// public AST types.
pub(super) const MARKER: &str = "map";

/// Padding on either side of the vertical rule inside a `map` row.
const CELL_PAD: f32 = 7.0;

/// Extra vertical padding per `map` row (top + bottom).
const ROW_PAD_Y: f32 = 4.0;

/// Radius of the bullet dot drawn in a pointer row's right cell (`*->`).
const DOT_R: f32 = 2.5;

/// Minimum width of a pointer row's right cell when no value text is wider.
const DOT_CELL_W: f32 = 14.0;

/// Whether `el` is a `map` element.
pub(super) fn is_map(el: &Element) -> bool {
    el.data.as_deref() == Some(MARKER)
}

/// A parsed line inside `map { … }`.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum BodyLine<'a> {
    /// `key => value` (value may be empty).
    Entry { key: String, value: String },
    /// `key *-> Target [: label]` (`arrow_and_target` starts right after `*`,
    /// e.g. `"-> Target : label"`).
    Pointer {
        key: String,
        arrow_and_target: &'a str,
    },
    /// A single-cell row without `=>` or `*->`.
    Single(String),
    /// A horizontal separator (`--`, `==`, `..`, `__`).
    Rule(Dash),
}

/// Decoded form of a [`Member::Text`] belonging to a `map` element.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum StoredRow<'a> {
    Entry(&'a str, &'a str),
    Pointer(&'a str),
    Single(&'a str),
}

/// Measured cells for a single `map` row in `draw.rs`.
pub(super) struct MeasuredMapRow {
    pub(super) key: Block,
    pub(super) value: Option<Block>,
    pub(super) pointer: bool,
    pub(super) split: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) last: bool,
}

/// Parses one trimmed body line inside `map { … }`.
pub(super) fn parse_body_line(text: &str) -> Option<BodyLine<'_>> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(dash) = rule_dash(text) {
        return Some(BodyLine::Rule(dash));
    }
    let kv_pos = find_outside_quotes(text, "=>");
    let ptr = find_pointer(text);
    match (kv_pos, ptr) {
        (Some(kv), Some((star, _))) if kv < star => {
            let key = clean_cell(&text[..kv]);
            let value = clean_cell(&text[kv + 2..]);
            Some(BodyLine::Entry { key, value })
        }
        (_, Some((star, rest))) => {
            let key = clean_cell(&text[..star]);
            Some(BodyLine::Pointer {
                key,
                arrow_and_target: rest,
            })
        }
        (Some(kv), None) => {
            let key = clean_cell(&text[..kv]);
            let value = clean_cell(&text[kv + 2..]);
            Some(BodyLine::Entry { key, value })
        }
        (None, None) => Some(BodyLine::Single(clean_cell(text))),
    }
}

/// Encodes a non-rule [`BodyLine`] into a [`Member`] on `Element`.
pub(super) fn member_for(row: &BodyLine<'_>, line: usize) -> Option<(Option<String>, Member)> {
    match row {
        BodyLine::Entry { key, value } => Some((
            Some(key.clone()),
            Member::Text {
                text: text_at(&format!("{key} => {value}"), line),
                italic: false,
                underline: false,
                slot: Slot::Attribute,
            },
        )),
        BodyLine::Pointer { key, .. } => Some((
            Some(key.clone()),
            Member::Text {
                text: text_at(&format!("{key} *->"), line),
                italic: false,
                underline: false,
                slot: Slot::Attribute,
            },
        )),
        BodyLine::Single(key) => Some((
            Some(key.clone()),
            Member::Text {
                text: text_at(key, line),
                italic: false,
                underline: false,
                slot: Slot::Attribute,
            },
        )),
        BodyLine::Rule(dash) => Some((None, Member::Rule(*dash))),
    }
}

/// Decodes a `Member::Text` string stored by [`member_for`].
pub(super) fn decode_row(text: &str) -> StoredRow<'_> {
    if let Some(key) = text.strip_suffix(" *->") {
        return StoredRow::Pointer(key);
    }
    if let Some(at) = find_outside_quotes(text, "=>") {
        return StoredRow::Entry(text[..at].trim(), text[at + 2..].trim());
    }
    StoredRow::Single(text.trim())
}

/// Whether `member` in a `map` element has key `wanted`.
pub(super) fn member_key_is(member: &Member, wanted: &str) -> bool {
    let Member::Text { text, .. } = member else {
        return false;
    };
    let key = match decode_row(&text.value) {
        StoredRow::Entry(k, _) | StoredRow::Pointer(k) | StoredRow::Single(k) => k,
    };
    let wanted = unquote(wanted.trim());
    key == wanted || unquote(key) == wanted
}

/// Measures the body rows of a `map` element. Returns `(key_col_w, entries)`
/// for the `Member::Text` items alongside `Member::Rule` items.
pub(super) fn measure_entries(
    el: &Element,
    look: &Look,
    family: Family,
) -> Result<Vec<Result<MeasuredMapRow, Dash>>, Declined> {
    struct Draft {
        key: Block,
        value: Option<Block>,
        pointer: bool,
    }
    enum Item {
        Row(Draft),
        Rule(Dash),
    }

    let mut items = Vec::with_capacity(el.members.len());
    let mut max_key_w: f32 = 0.0;
    let mut max_val_w: f32 = 0.0;
    let mut has_two_cols = false;

    for member in &el.members {
        match member {
            Member::Rule(dash) => items.push(Item::Rule(*dash)),
            Member::Heading(t) => {
                let block = t.measure_written(look.member, family)?;
                max_key_w = max_key_w.max(block.width);
                items.push(Item::Row(Draft {
                    key: block,
                    value: None,
                    pointer: false,
                }));
            }
            Member::Text { text, .. } => match decode_row(&text.value) {
                StoredRow::Entry(k, v) => {
                    has_two_cols = true;
                    let key_block = measure_cell(k, text.line, look, family)?;
                    let val_block = if v.is_empty() {
                        Block::empty()
                    } else {
                        measure_cell(v, text.line, look, family)?
                    };
                    max_key_w = max_key_w.max(key_block.width);
                    max_val_w = max_val_w.max(val_block.width);
                    items.push(Item::Row(Draft {
                        key: key_block,
                        value: Some(val_block),
                        pointer: false,
                    }));
                }
                StoredRow::Pointer(k) => {
                    has_two_cols = true;
                    let key_block = measure_cell(k, text.line, look, family)?;
                    max_key_w = max_key_w.max(key_block.width);
                    max_val_w = max_val_w.max(DOT_CELL_W);
                    items.push(Item::Row(Draft {
                        key: key_block,
                        value: Some(Block::empty()),
                        pointer: true,
                    }));
                }
                StoredRow::Single(k) => {
                    let key_block = measure_cell(k, text.line, look, family)?;
                    max_key_w = max_key_w.max(key_block.width);
                    items.push(Item::Row(Draft {
                        key: key_block,
                        value: None,
                        pointer: false,
                    }));
                }
            },
        }
    }

    let total_w = if has_two_cols {
        max_key_w + CELL_PAD * 2.0 + max_val_w
    } else {
        max_key_w
    };
    let len = items.len();
    let mut out = Vec::with_capacity(len);
    for (idx, item) in items.into_iter().enumerate() {
        let next_is_rule = matches!(items_ahead_rule(&el.members, idx), Some(true));
        let last = idx + 1 == len || next_is_rule;
        match item {
            Item::Rule(dash) => out.push(Err(dash)),
            Item::Row(draft) => {
                let text_h = draft
                    .key
                    .height
                    .max(draft.value.as_ref().map_or(0.0, |v| v.height))
                    .max(look.member.size);
                let height = text_h + ROW_PAD_Y;
                out.push(Ok(MeasuredMapRow {
                    key: draft.key,
                    value: draft.value,
                    pointer: draft.pointer,
                    split: max_key_w + CELL_PAD,
                    width: total_w,
                    height,
                    last,
                }));
            }
        }
    }
    Ok(out)
}

fn items_ahead_rule(members: &[Member], idx: usize) -> Option<bool> {
    members
        .get(idx + 1)
        .map(|m| matches!(m, Member::Rule(_)))
}

fn measure_cell(
    value: &str,
    line: usize,
    look: &Look,
    family: Family,
) -> Result<Block, Declined> {
    let t = Text {
        value: value.to_owned(),
        line,
        col: None,
    };
    let block = text::block(&t.value, look.member, family).map_err(|err| Declined::at(line, err))?;
    Ok(block.written_on(line))
}

/// Paints one `MeasuredMapRow` at `(area_x, area_w, pad_x, y)`, including
/// its vertical column divider and bottom row border.
pub(super) fn paint_entry(
    canvas: &mut Canvas,
    (area_x, area_w, pad_x): (f32, f32, f32),
    (top_y, y, box_bottom): (f32, f32, f32),
    row: &MeasuredMapRow,
    border: Stroke,
) {
    let line_stroke = Stroke::new(border.color, border.width.max(0.5));
    let key_y = y + (row.height - row.key.height) / 2.0;
    canvas.text(
        Layer::Front,
        &row.key,
        (area_x + pad_x, key_y),
        Align::Left,
    );
    let rule_bottom = if row.last { box_bottom } else { y + row.height };
    if let Some(val) = &row.value {
        let split_x = (area_x + pad_x + row.split).min(area_x + area_w - pad_x);
        canvas.line(
            Layer::Frames,
            (split_x, top_y),
            (split_x, rule_bottom),
            line_stroke,
        );
        if row.pointer {
            let cx = (split_x + area_x + area_w) / 2.0;
            let cy = y + row.height / 2.0;
            canvas.ellipse(
                Layer::Front,
                (cx, cy),
                (DOT_R, DOT_R),
                Some(border.color),
                None,
            );
        } else if !val.is_empty() {
            let val_y = y + (row.height - val.height) / 2.0;
            canvas.text(
                Layer::Front,
                val,
                (split_x + CELL_PAD, val_y),
                Align::Left,
            );
        }
    }
    if !row.last {
        let row_bottom = y + row.height;
        canvas.line(
            Layer::Frames,
            (area_x, row_bottom),
            (area_x + area_w, row_bottom),
            line_stroke,
        );
    }
}

fn find_outside_quotes(text: &str, needle: &str) -> Option<usize> {
    let mut quoted = false;
    let mut escaped = false;
    for (at, c) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' && quoted {
            escaped = true;
            continue;
        }
        if c == '"' {
            quoted = !quoted;
            continue;
        }
        if !quoted && text[at..].starts_with(needle) {
            return Some(at);
        }
    }
    None
}

/// Finds `*` followed immediately by an arrow (`*->`, `*-->`, `*-right->`,
/// `*-[#red]->`, `*.>`, `*..>`) before any `:` label outside quotes.
fn find_pointer(text: &str) -> Option<(usize, &str)> {
    let mut quoted = false;
    let mut escaped = false;
    for (at, c) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' && quoted {
            escaped = true;
            continue;
        }
        if c == '"' {
            quoted = !quoted;
            continue;
        }
        if !quoted && c == ':' {
            // Do not stop on `::`, which may appear inside a target `Map::key`.
            if !text[at + 1..].starts_with(':')
                && (at == 0 || !text[..at].ends_with(':'))
            {
                break;
            }
        }
        if !quoted && c == '*' && at > 0 {
            let after = &text[at + 1..];
            if looks_like_arrow(after) {
                return Some((at, after));
            }
        }
    }
    None
}

fn looks_like_arrow(after: &str) -> bool {
    if !after.starts_with(['-', '.']) {
        return false;
    }
    let token_end = after.find(char::is_whitespace).unwrap_or(after.len());
    let token = &after[..token_end];
    token.contains('>')
}

fn clean_cell(raw: &str) -> String {
    let trimmed = raw.trim();
    unquote(trimmed).to_owned()
}

fn unquote(s: &str) -> &str {
    s.strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .filter(|inner| !inner.contains('"'))
        .unwrap_or(s)
}

fn rule_dash(text: &str) -> Option<Dash> {
    if text.chars().count() < 2 || text == "..." {
        return None;
    }
    if text.chars().all(|c| c == '-' || c == '=' || c == '_') {
        Some(Dash::Solid)
    } else if text.chars().all(|c| c == '.') {
        Some(Dash::Dashed)
    } else {
        None
    }
}
