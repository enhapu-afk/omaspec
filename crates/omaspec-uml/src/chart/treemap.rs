//! A treemap (`treemap-beta`): each leaf a box as large as its value,
//! each section a box around its own with its name over them, laid out
//! as squares as near as they come (the squarified layout). A section of
//! the top takes a color of the palette, what it holds a lighter one.

use super::{Look, body, number, said, title, unquote, words};
use crate::Declined;
use crate::graph::Rect;
use crate::svg::{Align, Canvas, Layer};
use crate::text::Font;

const WIDTH: f32 = 640.0;
const HEIGHT: f32 = 420.0;
/// A section's band with its name, and the room around what it holds.
const BAND: f32 = 22.0;
const PAD: f32 = 4.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    pub title: Option<String>,
    pub title_line: Option<usize>,
    pub items: Vec<Item>,
    /// Optional Mermaid `treemap.valueFormat` string (`"$0,0"`, `"$,.2f"`,
    /// `",.0f"`, `".1%"`, `"$0.0a"`, …; REQ-185).
    pub value_format: Option<String>,
    /// Mermaid `treemap.showValues` (defaults to `true`).
    pub show_values: bool,
}

/// A section, which holds others, or a leaf with its value.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub name: String,
    pub value: Option<f64>,
    pub children: Vec<Item>,
    pub line: usize,
}

impl Item {
    /// Its value: a leaf's own, a section's the sum of what it holds.
    pub fn total(&self) -> f64 {
        match self.value {
            Some(v) => v.max(0.0),
            None => self.children.iter().map(Item::total).sum(),
        }
    }
}

/// The treemap of `source`; `None` when it is none this drawer reads.
pub fn from_mermaid(source: &str) -> Option<Diagram> {
    let (title, lines) = body(source, "treemap-beta").or_else(|| body(source, "treemap"))?;
    let (title, title_line) = title.unzip();
    // Each item with how far it stands in, read again by its indent.
    let raw_lines: Vec<&str> = source.lines().collect();
    let mut flat: Vec<(usize, Item)> = Vec::new();
    for (no, line) in lines {
        let indent = raw_lines[no].len() - raw_lines[no].trim_start().len();
        let line = line.split(":::").next().unwrap_or(line).trim();
        let item = match line.rsplit_once(':') {
            Some((name, value)) if number(value).is_some() => Item {
                name: unquote(name),
                value: number(value),
                children: Vec::new(),
                line: no,
            },
            _ if line.starts_with('"') => Item {
                name: unquote(line),
                value: None,
                children: Vec::new(),
                line: no,
            },
            _ => return None,
        };
        flat.push((indent, item));
    }
    let mut at = 0;
    let items = nest(&flat, &mut at, None);
    (!items.is_empty() && at == flat.len()).then_some(Diagram {
        title,
        title_line,
        items,
        value_format: None,
        show_values: true,
    })
}

/// The items of `flat` from `*at` on that stand deeper than `parent`.
fn nest(flat: &[(usize, Item)], at: &mut usize, parent: Option<usize>) -> Vec<Item> {
    let mut out = Vec::new();
    while let Some((indent, item)) = flat.get(*at) {
        if parent.is_some_and(|p| *indent <= p) {
            break;
        }
        *at += 1;
        let mut item = item.clone();
        if item.value.is_none() {
            item.children = nest(flat, at, Some(*indent));
        }
        out.push(item);
    }
    out
}

pub fn draw(d: &Diagram, look: &Look) -> Result<String, Declined> {
    let mut canvas = Canvas::new(&look.font_name, false);
    canvas.sketch(look.sketch);
    let top = title(
        &mut canvas,
        d.title.as_deref(),
        d.title_line,
        look,
        WIDTH / 2.0,
    );
    let area = Rect {
        x: 0.0,
        y: top,
        w: WIDTH,
        h: HEIGHT,
    };
    let values: Vec<f64> = d.items.iter().map(Item::total).collect();
    // Each box named by its name (docs/adr/0037), the chart drawn as a
    // whole.
    canvas.whole();
    let mut given = crate::svg::Given::default();
    let fmt = (d.show_values, d.value_format.as_deref());
    for (k, (item, rect)) in d.items.iter().zip(squarify(&values, area)).enumerate() {
        paint(
            &mut canvas,
            (look, &mut given, fmt),
            item,
            rect,
            look.color(k),
            0,
        );
    }
    Ok(canvas.finish(10.0, look.page))
}

/// `item` in its part, and what it holds in theirs.
fn paint(
    canvas: &mut Canvas,
    (look, given, fmt): (&Look, &mut crate::svg::Given, (bool, Option<&str>)),
    item: &Item,
    rect: Rect,
    color: crate::color::Color,
    depth: usize,
) {
    let part = given.unique(crate::svg::element(
        "node",
        crate::svg::first_line(&item.name),
    ));
    canvas.part_at(&part, Some(item.line), |canvas| {
        paint_in(canvas, (look, given, fmt), item, rect, color, depth)
    });
}

fn paint_in(
    canvas: &mut Canvas,
    (look, given, fmt): (&Look, &mut crate::svg::Given, (bool, Option<&str>)),
    item: &Item,
    rect: Rect,
    color: crate::color::Color,
    depth: usize,
) {
    let family = canvas.family();
    // A section of the top in its color, what it holds lighter, deeper on.
    let fill = color.mix(look.ground(), (0.15 + depth as f32 * 0.25).min(0.75));
    let ink = look.ink_on(fill);
    // Apart from its neighbors by a gap of the page, not by a line.
    canvas.rect(
        Layer::Frames,
        (
            rect.x + 1.0,
            rect.y + 1.0,
            (rect.w - 2.0).max(0.0),
            (rect.h - 2.0).max(0.0),
        ),
        3.0,
        Some(fill),
        // Drawn by hand, a box has its line, in its own color.
        look.sketch
            .then(|| crate::svg::Stroke::new(fill.mix(look.ink, 0.3), 1.0)),
    );
    let font = Font::new(look.size - 1.0, ink);
    if item.value.is_some() {
        // A leaf: its name and its formatted value, where they fit.
        let name = words(&item.name, font, family);
        let (show_values, value_format) = fmt;
        if show_values {
            let formatted = match value_format {
                Some(pattern) => format_value(item.total(), pattern),
                None => said(item.total()),
            };
            let value = words(&formatted, Font::new(look.size - 3.0, ink), family);
            if name.width.max(value.width) + 8.0 <= rect.w
                && name.height + value.height + 6.0 <= rect.h
            {
                let y = rect.y + (rect.h - name.height - value.height) / 2.0;
                canvas.text(
                    Layer::Front,
                    &name,
                    (rect.x + rect.w / 2.0, y),
                    Align::Center,
                );
                canvas.text(
                    Layer::Front,
                    &value,
                    (rect.x + rect.w / 2.0, y + name.height),
                    Align::Center,
                );
                return;
            }
        }
        if name.width + 8.0 <= rect.w && name.height + 6.0 <= rect.h {
            let y = rect.y + (rect.h - name.height) / 2.0;
            canvas.text(
                Layer::Front,
                &name,
                (rect.x + rect.w / 2.0, y),
                Align::Center,
            );
        }
        return;
    }
    let name = words(&item.name, font.bold(), family);
    if name.width + 8.0 <= rect.w && BAND <= rect.h {
        canvas.text(
            Layer::Front,
            &name,
            (rect.x + 6.0, rect.y + 3.0),
            Align::Left,
        );
    }
    let inner = Rect {
        x: rect.x + PAD,
        y: rect.y + BAND,
        w: (rect.w - 2.0 * PAD).max(0.0),
        h: (rect.h - BAND - PAD).max(0.0),
    };
    let values: Vec<f64> = item.children.iter().map(Item::total).collect();
    for (child, place) in item.children.iter().zip(squarify(&values, inner)) {
        paint(canvas, (look, given, fmt), child, place, color, depth + 1);
    }
}

/// Formats a treemap leaf value according to Mermaid's `treemap.valueFormat`
/// (REQ-185), supporting both d3-format specifiers (`"$,.2f"`, `",.0f"`,
/// `"$,d"`, `".1%"`, `".2s"`) and numeral-style templates (`"$0,0"`,
/// `"$0,0.00"`, `"0,0 €"`, `"$0.0a"`, `"0.0%"`).
pub fn format_value(value: f64, fmt: &str) -> String {
    let trimmed = fmt.trim();
    if trimmed.is_empty() {
        return said(value);
    }
    if is_numeral_template(trimmed)
        && let Some(out) = format_numeral(value, trimmed)
    {
        return out;
    }
    if let Some(out) = format_d3(value, trimmed) {
        return out;
    }
    if let Some(out) = format_numeral(value, trimmed) {
        return out;
    }
    said(value)
}

/// Whether `spec` is a numeral-style template (`"$0,0"`, `"$0,0.00"`,
/// `"0.0%"`, `"$0.0a"`, `"0,0 €"`) rather than a d3-format specifier
/// (`",.0f"`, `".1%"`, `"$,.2f"`).
fn is_numeral_template(spec: &str) -> bool {
    spec.contains("0,") || spec.contains("0.0") || spec.ends_with("0%") || spec.ends_with("0a")
}

/// Formats `value` with a d3-format specifier:
/// `[sign][symbol][0][width][,][.precision][type]`.
fn format_d3(value: f64, spec: &str) -> Option<String> {
    let bytes = spec.as_bytes();
    let mut i = 0;
    let sign = if bytes
        .get(i)
        .is_some_and(|&b| matches!(b, b'+' | b'-' | b' '))
    {
        let c = bytes[i] as char;
        i += 1;
        c
    } else {
        '-'
    };
    let currency = if bytes.get(i) == Some(&b'$') {
        i += 1;
        true
    } else {
        false
    };
    let zero_pad = if bytes.get(i) == Some(&b'0') {
        i += 1;
        true
    } else {
        false
    };
    let width_start = i;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    let width: usize = if i > width_start {
        spec[width_start..i].parse().ok()?
    } else {
        0
    };
    let comma = if bytes.get(i) == Some(&b',') {
        i += 1;
        true
    } else {
        false
    };
    let precision = if bytes.get(i) == Some(&b'.') {
        i += 1;
        let p_start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == p_start {
            return None;
        }
        Some(spec[p_start..i].parse::<usize>().ok()?)
    } else {
        None
    };
    let kind = if i < bytes.len() {
        let c = bytes[i] as char;
        i += 1;
        if i != bytes.len() {
            return None;
        }
        Some(c)
    } else {
        None
    };
    if !matches!(kind, None | Some('f' | 'd' | '%' | 's' | 'r' | 'g')) {
        return None;
    }
    // Reject bare `"0"` / `"0,0"` / `"0.0"` which belong to numeral templates
    // (d3 never has `0` before `,` with no type unless it's zero-padded width 0).
    if kind.is_none() && zero_pad && width == 0 {
        return None;
    }
    let prefix = if currency { "$" } else { "" };
    let negative = value < 0.0;
    let abs = value.abs();
    let (body, suffix) = match kind {
        Some('d') => (group_int(abs.round() as u64, comma), ""),
        Some('%') => {
            let p = precision.unwrap_or(0);
            (format_fixed(abs * 100.0, p, comma), "%")
        }
        Some('s') => {
            let (scaled, unit) = si_scale(abs);
            let p = precision.unwrap_or(2).saturating_sub(int_digits(scaled));
            (format_fixed(scaled, p, comma), unit)
        }
        Some('f') => {
            let p = precision.unwrap_or(6);
            (format_fixed(abs, p, comma), "")
        }
        None | Some('g' | 'r') => match precision {
            Some(p) => (format_fixed(abs, p, comma), ""),
            None => {
                let raw = said(abs);
                if comma {
                    (group_decimal(&raw), "")
                } else {
                    (raw, "")
                }
            }
        },
        _ => return None,
    };
    let sign_str = if negative {
        "-"
    } else if sign == '+' {
        "+"
    } else if sign == ' ' {
        " "
    } else {
        ""
    };
    let mut out = format!("{sign_str}{prefix}{body}{suffix}");
    if zero_pad && width > out.len() {
        let pad = "0".repeat(width - out.len());
        out = format!("{sign_str}{prefix}{pad}{body}{suffix}");
    }
    Some(out)
}

/// Formats `value` with a numeral-style template such as `"$0,0"`,
/// `"$0,0.00"`, `"0,0 €"`, `"$0.0a"`, or `"0.0%"`.
fn format_numeral(value: f64, template: &str) -> Option<String> {
    let start = template.find('0')?;
    let mut end = start;
    let bytes = template.as_bytes();
    while end < bytes.len() && matches!(bytes[end], b'0' | b',' | b'.') {
        end += 1;
    }
    let prefix = &template[..start];
    let core = &template[start..end];
    let rest = &template[end..];
    let (compact, percent, suffix) = if let Some(after) = rest.strip_prefix('a') {
        (true, false, after)
    } else if let Some(after) = rest.strip_prefix('%') {
        (false, true, after)
    } else {
        (false, false, rest)
    };
    let comma = core.contains(',');
    let precision = core.split_once('.').map(|(_, frac)| frac.len());
    let negative = value < 0.0;
    let abs = value.abs();
    let (body, unit) = if compact {
        let (scaled, u) = compact_scale(abs);
        let p = precision.unwrap_or(1);
        (format_fixed(scaled, p, comma), u)
    } else if percent {
        let p = precision.unwrap_or(0);
        (format_fixed(abs * 100.0, p, comma), "%")
    } else {
        let p = precision.unwrap_or(0);
        (format_fixed(abs, p, comma), "")
    };
    let sign = if negative { "-" } else { "" };
    Some(format!("{sign}{prefix}{body}{unit}{suffix}"))
}

fn format_fixed(value: f64, precision: usize, comma: bool) -> String {
    let raw = format!("{value:.precision$}");
    if comma { group_decimal(&raw) } else { raw }
}

fn group_decimal(raw: &str) -> String {
    match raw.split_once('.') {
        Some((int, frac)) => format!("{}.{frac}", group_digits(int)),
        None => group_digits(raw),
    }
}

fn group_int(value: u64, comma: bool) -> String {
    let raw = value.to_string();
    if comma { group_digits(&raw) } else { raw }
}

fn group_digits(digits: &str) -> String {
    let n = digits.len();
    if n <= 3 {
        return digits.to_owned();
    }
    let mut out = String::with_capacity(n + n / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (n - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn si_scale(abs: f64) -> (f64, &'static str) {
    if abs >= 1e12 {
        (abs / 1e12, "T")
    } else if abs >= 1e9 {
        (abs / 1e9, "G")
    } else if abs >= 1e6 {
        (abs / 1e6, "M")
    } else if abs >= 1e3 {
        (abs / 1e3, "k")
    } else {
        (abs, "")
    }
}

fn compact_scale(abs: f64) -> (f64, &'static str) {
    if abs >= 1e12 {
        (abs / 1e12, "T")
    } else if abs >= 1e9 {
        (abs / 1e9, "B")
    } else if abs >= 1e6 {
        (abs / 1e6, "M")
    } else if abs >= 1e3 {
        (abs / 1e3, "K")
    } else {
        (abs, "")
    }
}

fn int_digits(value: f64) -> usize {
    if value < 10.0 {
        1
    } else if value < 100.0 {
        2
    } else {
        3
    }
}

/// The squarified layout: `values` as rectangles in `area`, as near to
/// squares as a row at a time allows, in the order given.
pub fn squarify(values: &[f64], area: Rect) -> Vec<Rect> {
    let total: f64 = values.iter().map(|v| v.max(0.0)).sum();
    let mut out = vec![
        Rect {
            x: area.x,
            y: area.y,
            w: 0.0,
            h: 0.0
        };
        values.len()
    ];
    if total <= 0.0 || area.w <= 0.0 || area.h <= 0.0 {
        return out;
    }
    let scale = (area.w * area.h) as f64 / total;
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|&a, &b| values[b].total_cmp(&values[a]));
    let mut free = area;
    let mut row: Vec<usize> = Vec::new();
    let worst = |row: &[usize], side: f32| -> f32 {
        let areas: Vec<f32> = row
            .iter()
            .map(|&i| (values[i].max(0.0) * scale) as f32)
            .collect();
        let sum: f32 = areas.iter().sum();
        if sum <= 0.0 {
            return f32::MAX;
        }
        let (max, min) = areas
            .iter()
            .fold((0.0f32, f32::MAX), |(hi, lo), &a| (hi.max(a), lo.min(a)));
        let s2 = side * side;
        (s2 * max / (sum * sum)).max(sum * sum / (s2 * min.max(1e-6)))
    };
    let mut i = 0;
    while i < order.len() {
        let side = free.w.min(free.h);
        let mut with = row.clone();
        with.push(order[i]);
        if row.is_empty() || worst(&with, side) <= worst(&row, side) {
            row = with;
            i += 1;
        } else {
            free = lay_row(&row, values, scale, free, &mut out);
            row.clear();
        }
    }
    if !row.is_empty() {
        lay_row(&row, values, scale, free, &mut out);
    }
    out
}

/// Lays `row` along the shorter side of `free`; what is left of it.
fn lay_row(row: &[usize], values: &[f64], scale: f64, free: Rect, out: &mut [Rect]) -> Rect {
    let sum: f32 = row
        .iter()
        .map(|&i| (values[i].max(0.0) * scale) as f32)
        .sum();
    if free.w >= free.h {
        // A column at the left.
        let w = if free.h > 0.0 { sum / free.h } else { 0.0 };
        let mut y = free.y;
        for &i in row {
            let h = if w > 0.0 {
                (values[i].max(0.0) * scale) as f32 / w
            } else {
                0.0
            };
            out[i] = Rect { x: free.x, y, w, h };
            y += h;
        }
        Rect {
            x: free.x + w,
            w: (free.w - w).max(0.0),
            ..free
        }
    } else {
        let h = if free.w > 0.0 { sum / free.w } else { 0.0 };
        let mut x = free.x;
        for &i in row {
            let w = if h > 0.0 {
                (values[i].max(0.0) * scale) as f32 / h
            } else {
                0.0
            };
            out[i] = Rect { x, y: free.y, w, h };
            x += w;
        }
        Rect {
            y: free.y + h,
            h: (free.h - h).max(0.0),
            ..free
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_hold_their_leaves_and_each_takes_its_share() {
        let d = from_mermaid(
            "treemap-beta\n\"Products\"\n    \"Laptops\": 40\n    \"Phones\": 30\n\"Services\"\n    \"Support\": 20\n    \"Cloud\": 10\n",
        )
        .unwrap();
        assert_eq!(d.items.len(), 2);
        assert_eq!(d.items[0].children.len(), 2);
        assert_eq!(d.items[1].total(), 30.0);
        // Each rectangle as large as its share of the area.
        let area = Rect {
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 100.0,
        };
        let rects = squarify(&[40.0, 30.0, 20.0, 10.0], area);
        for (r, share) in rects.iter().zip([0.4, 0.3, 0.2, 0.1]) {
            assert!((r.w * r.h - share * 10_000.0).abs() < 1.0, "{r:?}");
        }
        let svg = draw(&d, &Look::default()).unwrap();
        assert!(
            svg.contains(">Laptops<") && svg.contains(">Services<"),
            "{svg}"
        );
        assert!(from_mermaid("treemap-beta\nLaptops 40\n").is_none());
    }

    /// REQ-185: `treemap.valueFormat` formats leaf values using either
    /// d3-format specifiers or numeral-style templates.
    #[test]
    fn value_format_formats_leaf_values() {
        assert_eq!(format_value(500_000.0, "$0,0"), "$500,000");
        assert_eq!(format_value(1234.5, "$0,0.00"), "$1,234.50");
        assert_eq!(format_value(500_000.0, "0,0 €"), "500,000 €");
        assert_eq!(format_value(1_500_000.0, "$0.0a"), "$1.5M");
        assert_eq!(format_value(0.256, "0.0%"), "25.6%");
        assert_eq!(format_value(1234.5, "$,.2f"), "$1,234.50");
        assert_eq!(format_value(500_000.0, ",.0f"), "500,000");
        assert_eq!(format_value(500_000.0, "$,d"), "$500,000");
        assert_eq!(format_value(0.256, ".1%"), "25.6%");
        assert_eq!(format_value(1_500.0, ".2s"), "1.5k");
        let mut d = from_mermaid(
            "treemap-beta\n\"Budget\"\n    \"Engineering\": 500000\n    \"Marketing\": 250000\n",
        )
        .unwrap();
        d.value_format = Some("$0,0".into());
        let svg = draw(&d, &Look::default()).unwrap();
        assert!(
            svg.contains(">$500,000<") && svg.contains(">$250,000<"),
            "{svg}"
        );
    }
}
