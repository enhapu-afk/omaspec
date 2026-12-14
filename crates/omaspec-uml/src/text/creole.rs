//! Creole tables, lists, rules, headings, inline markup, links, and tags.

use super::*;

/// A Creole table row: the first character that is not a space is `|`.
pub(super) fn is_table_line(line: &str) -> bool {
    line.trim_start().starts_with('|')
}

/// The rows of one table, each as wide as the whole grid.
pub(super) fn table_rows(raw: &[&str], font: Font, family: Family) -> Result<Vec<Line>, String> {
    let mut grid = Vec::new();
    for row in raw {
        let mut cells = Vec::new();
        for cell in split_cells(row) {
            let (header, text) = if let Some(rest) = cell.strip_prefix('=') {
                (true, rest.trim())
            } else {
                (false, cell.trim())
            };
            let mut style = Style::from(font);
            if header {
                style.bold = true;
            }
            let lines = cell_lines(text, style, family)?;
            let width = lines.iter().map(|l| l.width).fold(0.0, f32::max);
            cells.push((lines, width));
        }
        if !cells.is_empty() {
            grid.push(cells);
        }
    }
    if grid.is_empty() {
        return Ok(Vec::new());
    }
    let cols = grid.iter().map(Vec::len).max().unwrap_or(0);
    let mut col_w = vec![TABLE_PAD * 2.0; cols];
    for row in &grid {
        for (i, (_, width)) in row.iter().enumerate() {
            col_w[i] = col_w[i].max(width + TABLE_PAD * 2.0);
        }
    }
    let table_w: f32 = col_w.iter().sum();
    let mut out = Vec::new();
    for (r, row) in grid.into_iter().enumerate() {
        let mut height = 0.0_f32;
        let mut cells = Vec::new();
        let mut x = 0.0;
        for (i, (lines, _)) in row.into_iter().enumerate() {
            height = height.max(lines.iter().map(|l| l.height).sum());
            cells.push(TableCell {
                left: x,
                width: col_w[i],
                lines,
            });
            x += col_w[i];
        }
        for &width in &col_w[cells.len()..] {
            cells.push(TableCell {
                left: x,
                width,
                lines: Vec::new(),
            });
            x += width;
        }
        if height == 0.0 {
            height = font.size * LINE;
        }
        out.push(Line {
            runs: Vec::new(),
            width: table_w,
            height,
            ascent: 0.0,
            flush: false,
            rows: 1,
            rule: None,
            table: Some(TableRow {
                cells,
                color: font.color,
                top: r == 0,
            }),
        });
    }
    Ok(out)
}

/// The lines of one cell. `\n` breaks inside the cell, not into a new row.
fn cell_lines(text: &str, style: Style, family: Family) -> Result<Vec<Line>, String> {
    split_lines(text)
        .into_iter()
        .map(|piece| {
            check_other_markup(piece)?;
            Ok(line_of(inline(piece, style)?, style.size, family))
        })
        .collect()
}

/// Cells of one row. `\|` is a bar in the text. A cell of only spaces is
/// kept; `||` drops the empty token, as PlantUML's splitter does.
fn split_cells(line: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let mut buf = String::new();
    let mut chars = line.trim().chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'|') {
            chars.next();
            buf.push('|');
            continue;
        }
        if c == '|' {
            if !buf.is_empty() {
                cells.push(std::mem::take(&mut buf));
            }
            continue;
        }
        buf.push(c);
    }
    if !buf.is_empty() {
        cells.push(buf);
    }
    cells
}

/// An item of a Creole list: how deep it stands (`*` is 1, `**` is 2),
/// whether its list is numbered (`#`), and its words. A line of other
/// marks, or of marks with no space after them, is none: `**bold**`
/// stays bold.
pub(super) fn list_item(line: &str) -> Option<(usize, bool, &str)> {
    let text = line.trim_start();
    let mark = text.chars().next().filter(|c| matches!(c, '*' | '#'))?;
    let depth = text.chars().take_while(|c| *c == mark).count();
    let words = text[depth..].strip_prefix(' ')?;
    Some((depth, mark == '#', words.trim_start()))
}

/// A Creole rule, and the words in its middle (empty for none): a line of
/// two or more of one mark (`--`, `====`, `____`, `....`), or words between
/// two of them on each side (`--title--`, `== Title ==`), as PlantUML
/// reads them.
pub(super) fn rule(line: &str, several: bool) -> Option<(Rule, &str)> {
    let t = line.trim();
    let mark = *t.as_bytes().first()?;
    let rule = match mark {
        b'-' => Rule::Single,
        b'=' => Rule::Double,
        b'_' => Rule::Strong,
        b'.' => Rule::Dotted,
        _ => return None,
    };
    if t.bytes().all(|c| c == mark) {
        return (t.len() >= 4 || (several && t.len() >= 2)).then_some((rule, ""));
    }
    // The marks are one byte each, so the words between them start and
    // end on a character's edge.
    let two = [mark, mark];
    let b = t.as_bytes();
    if b.len() > 4 && b.starts_with(&two) && b.ends_with(&two) {
        let title = t[2..t.len() - 2].trim();
        if !title.is_empty() {
            return Some((rule, title));
        }
    }
    None
}

/// A Creole heading: how deep (`=` is 1, `====` is 4) and its words. A
/// line of `=` alone is a rule ([`rule`]).
pub(super) fn heading(line: &str) -> Option<(usize, &str)> {
    let t = line.trim_start();
    let level = t.chars().take_while(|c| *c == '=').count();
    let words = t[level..].trim();
    (level > 0 && !words.is_empty()).then_some((level.min(4), words))
}

/// How a heading of `level` is set in `font`: larger and bold, the fourth
/// in italics, as PlantUML sets them.
pub(super) fn heading_style(level: usize, font: Font) -> Style {
    let mut style = Style::from(font);
    match level {
        1 => style.size += 4.0,
        2 => style.size += 2.0,
        3 => style.size += 1.0,
        _ => {}
    }
    if level < 4 {
        style.bold = true;
    } else {
        style.italic = true;
    }
    style
}

/// A rule's line, its words in its middle in `font`, with room for a
/// stretch of the rule on either side of them.
pub(super) fn ruled(rule: Rule, title: &str, font: Font, family: Family) -> Result<Line, String> {
    let mut line = if title.is_empty() {
        let mut line = line_of(Vec::new(), font.size, family);
        line.height = rule.height();
        line.ascent = 0.0;
        // As long as PlantUML draws one alone, where no box gives it more.
        line.width = RULE_LEAST;
        line
    } else {
        let mut line = line_of(inline(title, Style::from(font))?, font.size, family);
        line.width += 2.0 * RULE_REACH;
        line.height += 4.0;
        line.ascent += 2.0;
        line
    };
    line.rule = Some((rule, font.color));
    Ok(line)
}

/// How far a rule reaches at least on either side of its words.
pub const RULE_REACH: f32 = 12.0;
/// How long a rule without words is at least.
pub const RULE_LEAST: f32 = 24.0;

/// Creole that works on whole lines, which a cell of a table does not
/// take.
pub(super) fn check_other_markup(line: &str) -> Result<(), String> {
    let t = line.trim();
    let rule = |c: char| t.len() >= 4 && t.chars().all(|x| x == c);
    let what = if ['-', '=', '.', '_'].into_iter().any(rule) {
        Some("horizontal rules")
    } else if t.starts_with('=') && t.trim_start_matches('=').starts_with(' ') {
        Some("headings")
    } else if t.starts_with(['*', '#']) && t.trim_start_matches(['*', '#']).starts_with(' ') {
        Some("lists")
    } else {
        None
    };
    match what {
        Some(what) => Err(format!("Creole {what} (`{}`) are not supported yet", t)),
        None => Ok(()),
    }
}

/// Tags PlantUML knows that the engine does not draw.
const UNSUPPORTED_TAGS: [&str; 0] = [];

/// The markers that switch a style on and off, in pairs.
pub(super) const TOGGLES: [(&str, Toggle); 5] = [
    ("**", Toggle::Bold),
    ("//", Toggle::Italic),
    ("__", Toggle::Underline),
    ("--", Toggle::Strike),
    ("\"\"", Toggle::Mono),
];

/// One line with its inline markup, as pieces of text and their style.
pub(super) fn inline(line: &str, base: Style) -> Result<Vec<Piece>, String> {
    let mut out: Vec<Piece> = Vec::new();
    let mut text = String::new();
    let mut style = base;
    // Open tags, to undo on their closing tag: the style before them.
    let mut tags: Vec<(String, Style)> = Vec::new();
    // Markers that are open: the value they replaced.
    let mut open: [Option<bool>; 5] = [None; 5];
    // A wavy underline open with `~~`: the style before it.
    let mut waved: Option<bool> = None;
    // Active `<a href="...">` link in Mermaid labels (REQ-198).
    let mut active_link: Option<(Style, Link)> = None;
    let mut i = 0;
    let flush =
        |out: &mut Vec<Piece>, text: &mut String, style: Style, link: &Option<(Style, Link)>| {
            if !text.is_empty() {
                out.push(Piece {
                    text: std::mem::take(text),
                    style,
                    link: link.as_ref().map(|(_, l)| l.clone()),
                    icon: None,
                });
            }
        };

    while i < line.len() {
        let rest = &line[i..];
        let c = rest.chars().next().unwrap_or(' ');
        // `~~waved~~`; a `~~` that closes nothing is an escaped `~`.
        let mermaid = READING.get() == Reading::Mermaid;
        if rest.starts_with("~~") && (waved.is_some() || rest[2..].contains("~~")) {
            if mermaid {
                return Err("wavy underlines are not supported yet".into());
            }
            flush(&mut out, &mut text, style, &active_link);
            match waved.take() {
                Some(before) => style.wave = before,
                None => {
                    waved = Some(style.wave);
                    style.wave = true;
                }
            }
            i += 2;
            continue;
        }
        if c == '~' {
            // The next character as written.
            match rest[1..].chars().next() {
                Some(n) => {
                    text.push(n);
                    i += 1 + n.len_utf8();
                }
                None => {
                    text.push('~');
                    i += 1;
                }
            }
            continue;
        }
        if rest.starts_with("\\t") {
            text.push('\t');
            i += 2;
            continue;
        }
        if rest.starts_with("\\\\") {
            text.push('\\');
            i += 2;
            continue;
        }
        if rest.starts_with("[[")
            && let Some(end) = rest[2..].find("]]")
        {
            let (link, label) = creole_link(&rest[2..2 + end])?;
            flush(&mut out, &mut text, style, &active_link);
            let mut linked = style;
            linked.underline = true;
            out.push(Piece {
                text: label,
                style: linked,
                link: Some(link),
                icon: None,
            });
            i += end + 4;
            continue;
        }
        // Mermaid inline Markdown links `[text](url)` and images `![alt](url)` (REQ-198).
        if mermaid && let Some((consumed, is_image, label, url, tooltip)) = mermaid_md_link(rest) {
            flush(&mut out, &mut text, style, &active_link);
            if is_image {
                let mut alt_style = style;
                alt_style.italic = true;
                let shown = if label.trim().is_empty() {
                    "[image]".to_owned()
                } else {
                    format!("[image: {}]", label.trim())
                };
                out.push(Piece {
                    text: shown,
                    style: alt_style,
                    link: None,
                    icon: None,
                });
            } else {
                let mut linked = style;
                linked.underline = true;
                let shown = if label.is_empty() { url } else { label };
                out.push(Piece {
                    text: shown.to_owned(),
                    style: linked,
                    link: Some(Link {
                        url: url.to_owned(),
                        tooltip: tooltip.map(str::to_owned),
                    }),
                    icon: None,
                });
            }
            i += consumed;
            continue;
        }
        // Mermaid HTML `<a href="...">...</a>` and `<img ...>` (REQ-198).
        if mermaid
            && c == '<'
            && let Some(close) = rest.find('>')
        {
            let inner = rest[1..close].trim();
            let lower = inner.to_ascii_lowercase();
            if lower == "/a" {
                flush(&mut out, &mut text, style, &active_link);
                if let Some((before, _)) = active_link.take() {
                    style = before;
                }
                i += close + 1;
                continue;
            }
            if (lower == "a" || lower.starts_with("a ") || lower.starts_with("a\t"))
                && let Some(attrs) = inner.get(1..)
            {
                let mut href = None;
                let mut title = None;
                for (k, v) in attributes(attrs.trim()) {
                    if k.eq_ignore_ascii_case("href") && !v.trim().is_empty() {
                        href = Some(v.trim().to_owned());
                    } else if k.eq_ignore_ascii_case("title") && !v.trim().is_empty() {
                        title = Some(v.trim().to_owned());
                    }
                }
                if let Some(url) = href {
                    flush(&mut out, &mut text, style, &active_link);
                    active_link = Some((
                        style,
                        Link {
                            url,
                            tooltip: title,
                        },
                    ));
                    style.underline = true;
                    i += close + 1;
                    continue;
                }
            }
            if lower.starts_with("img ") || lower.starts_with("img\t") || lower == "img" {
                let mut alt = String::new();
                if let Some(attrs) = inner.get(3..) {
                    for (k, v) in attributes(attrs.trim().trim_end_matches('/')) {
                        if k.eq_ignore_ascii_case("alt") {
                            alt = v.trim().to_owned();
                        }
                    }
                }
                flush(&mut out, &mut text, style, &active_link);
                let mut alt_style = style;
                alt_style.italic = true;
                let shown = if alt.is_empty() {
                    "[image]".to_owned()
                } else {
                    format!("[image: {alt}]")
                };
                out.push(Piece {
                    text: shown,
                    style: alt_style,
                    link: None,
                    icon: None,
                });
                i += close + 1;
                continue;
            }
        }
        // A character by its code (`<U+221E>`) or hex emoji (`<:1f600:>`).
        if c == '<'
            && let Some(close) = rest.find('>')
            && let Some(code) = unicode(&rest[1..close])
        {
            if mermaid {
                return Err(format!("`{}` is not supported yet", &rest[..=close]));
            }
            text.push(code);
            i += close + 1;
            continue;
        }
        if c == '<'
            && let Some(close) = rest.find('>')
            && let Some(em) = emoji_tag(&rest[1..close])
        {
            if mermaid {
                return Err(format!("`{}` is not supported yet", &rest[..=close]));
            }
            text.push_str(&em);
            i += close + 1;
            continue;
        }
        // Inline `<math>...</math>` or `<latex>...</latex>` formula.
        if c == '<'
            && !mermaid
            && let Some((kind, expr, consumed)) = formula_tag(rest)
        {
            flush(&mut out, &mut text, style, &active_link);
            let diagram = crate::embedded::picture_or_why(kind, &[expr])?;
            out.push(Piece {
                text: String::new(),
                style,
                link: None,
                icon: Some(Icon {
                    width: diagram.width,
                    height: diagram.height,
                    color: None,
                    picture: Picture::Diagram(diagram),
                }),
            });
            i += consumed;
            continue;
        }
        // Inline `<code>...</code>` or `<plain>...</plain>` (verbatim contents).
        if c == '<'
            && !mermaid
            && let Some((is_code, body, consumed)) = verbatim_tag(rest)
        {
            flush(&mut out, &mut text, style, &active_link);
            let mut inner = style;
            if is_code {
                inner.mono = true;
            }
            out.push(Piece {
                text: body.to_owned(),
                style: inner,
                link: None,
                icon: None,
            });
            i += consumed;
            continue;
        }
        // A picture file (`<img:logo.png>`), or what says it cannot be
        // drawn in its place.
        if c == '<'
            && let Some(close) = rest.find('>')
            && let Some((path, scale)) = crate::icons::raster::tag(&rest[1..close])
        {
            if mermaid {
                return Err(format!("`{}` is not supported yet", &rest[..=close]));
            }
            flush(&mut out, &mut text, style, &active_link);
            match crate::icons::raster::find(path) {
                Ok(raster) => out.push(Piece {
                    text: String::new(),
                    style,
                    link: None,
                    icon: Some(Icon {
                        width: raster.width as f32 * scale,
                        height: raster.height as f32 * scale,
                        color: None,
                        picture: Picture::Raster(raster),
                    }),
                }),
                Err(unread) => {
                    let mut said = style;
                    said.mono = true;
                    let why = match unread {
                        crate::icons::raster::Unread::Missing => "cannot read",
                        crate::icons::raster::Unread::Kind => "cannot draw",
                    };
                    out.push(Piece {
                        text: format!("({why} {path})"),
                        style: said,
                        link: None,
                        icon: None,
                    });
                }
            }
            i += close + 1;
            continue;
        }
        // An icon (`<&heart>`), drawn in the text's color.
        if c == '<'
            && let Some(close) = rest.find('>')
            && let Some(icon) = crate::icons::tag(&rest[1..close], style.size)
        {
            flush(&mut out, &mut text, style, &active_link);
            // A name Open Iconic does not have is drawn as nothing.
            if let Some(icon) = icon? {
                out.push(Piece {
                    text: String::new(),
                    style,
                    link: None,
                    icon: Some(icon),
                });
            }
            i += close + 1;
            continue;
        }
        if c == '<'
            && let Some(close) = rest.find('>')
            && let Some(change) = tag_change(&rest[1..close], style)?
        {
            flush(&mut out, &mut text, style, &active_link);
            match change {
                Tag::Open(name, new) => {
                    tags.push((name, style));
                    style = new;
                }
                Tag::Close(name) => {
                    // It closes the tags opened inside it too.
                    if let Some(at) = tags.iter().rposition(|(n, _)| *n == name) {
                        for (name, before) in tags.drain(at..).rev() {
                            style = undo(&name, before, style);
                        }
                    }
                }
            }
            i += close + 1;
            continue;
        }
        if let Some(k) = TOGGLES.iter().position(|(m, _)| rest.starts_with(m)) {
            let (marker, toggle) = TOGGLES[k];
            let url = toggle == Toggle::Italic && line[..i].ends_with(':');
            if let Some(before) = open[k] {
                flush(&mut out, &mut text, style, &active_link);
                toggle.set(&mut style, before);
                open[k] = None;
                i += 2;
                continue;
            }
            // A pair with nothing between (`----`) marks nothing.
            if !url && rest[2..].contains(marker) && !rest[2..].starts_with(marker) {
                flush(&mut out, &mut text, style, &active_link);
                open[k] = Some(toggle.get(&style));
                toggle.set(&mut style, true);
                i += 2;
                continue;
            }
        }
        text.push(c);
        i += c.len_utf8();
    }
    flush(&mut out, &mut text, style, &active_link);
    Ok(out)
}

/// Parses Mermaid inline Markdown links `[text](url)` and images `![alt](url)`
/// (with optional quoted `"title"`, REQ-198).
fn mermaid_md_link(rest: &str) -> Option<(usize, bool, &str, &str, Option<&str>)> {
    let (is_image, after_bang, prefix) = if let Some(after) = rest.strip_prefix("![") {
        (true, after, 2)
    } else {
        let after = rest.strip_prefix('[')?;
        if after.starts_with('[') {
            return None;
        }
        (false, after, 1)
    };
    let close_bracket = after_bang.find(']')?;
    let label = &after_bang[..close_bracket];
    if label.contains(['[', '\n']) {
        return None;
    }
    let after_open_paren = after_bang[close_bracket + 1..].strip_prefix('(')?;
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut close_paren = None;
    for (idx, c) in after_open_paren.char_indices() {
        if c == '\n' {
            return None;
        }
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '(' => depth += 1,
            ')' => {
                if depth == 0 {
                    close_paren = Some(idx);
                    break;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    let close_paren = close_paren?;
    let inner = after_open_paren[..close_paren].trim();
    if inner.is_empty() {
        return None;
    }
    let (url, title) = match inner.find(char::is_whitespace) {
        Some(ws) => {
            let url = &inner[..ws];
            let tail = inner[ws..].trim();
            let title = tail
                .strip_prefix('"')
                .and_then(|t| t.strip_suffix('"'))
                .or_else(|| tail.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')))?;
            (url, Some(title))
        }
        None => (inner, None),
    };
    let url = url
        .strip_prefix('<')
        .and_then(|u| u.strip_suffix('>'))
        .unwrap_or(url);
    if url.is_empty() {
        return None;
    }
    let consumed = prefix + close_bracket + 2 + close_paren + 1;
    Some((consumed, is_image, label, url, title))
}

/// What is between `[[` and `]]`: an address, quoted if it holds spaces,
/// then an optional `{tooltip}` and an optional label, which is drawn
/// instead of the address.
pub fn creole_link(inner: &str) -> Result<(Link, String), String> {
    let inner = inner.trim();
    let (url, rest) = match inner.strip_prefix('"') {
        Some(quoted) => {
            let end = quoted
                .find('"')
                .ok_or_else(|| format!("the link `[[{inner}]]` has an open quote"))?;
            (&quoted[..end], &quoted[end + 1..])
        }
        None => inner.split_at(
            inner
                .find(|c: char| c.is_whitespace() || c == '{')
                .unwrap_or(inner.len()),
        ),
    };
    let url = url.trim();
    if url.is_empty() {
        return Err(format!("the link `[[{inner}]]` has no address"));
    }
    let mut rest = rest.trim_start();
    let mut tooltip = None;
    if let Some(open) = rest.strip_prefix('{') {
        let end = open
            .find('}')
            .ok_or_else(|| format!("the link `[[{inner}]]` has an open `{{`"))?;
        tooltip = Some(open[..end].trim())
            .filter(|t| !t.is_empty())
            .map(str::to_owned);
        rest = &open[end + 1..];
    }
    let label = match rest.trim() {
        "" => url,
        label => label,
    };
    Ok((
        Link {
            url: url.to_owned(),
            tooltip,
        },
        label.to_owned(),
    ))
}

enum Tag {
    Open(String, Style),
    Close(String),
}

/// What the tag `<tag>` does to `style`; `None` for text that only looks
/// like a tag.
fn tag_change(tag: &str, style: Style) -> Result<Option<Tag>, String> {
    let lower = tag.trim().to_ascii_lowercase();
    if let Some(name) = lower.strip_prefix('/') {
        let name = name.trim();
        return Ok(match name {
            "b" | "i" | "u" | "s" | "strike" | "del" | "color" | "size" | "font" | "back" | "w"
            | "sub" | "sup" | "code" | "plain" | "span" => Some(Tag::Close(canonical(name).into())),
            "small" if READING.get() == Reading::Mermaid => Some(Tag::Close("small".into())),
            _ => None,
        });
    }
    let (name, arg) = match lower.split_once([':', ' ', '=']) {
        Some((name, arg)) => (name.trim(), Some(arg.trim())),
        None => (lower.as_str(), None),
    };
    // What only PlantUML draws, Mermaid's words leave to mmdr; a line in a
    // color of its own they show as written.
    if READING.get() == Reading::Mermaid {
        match (name, arg) {
            ("font" | "back" | "w" | "wave", _) => {
                return Err(format!("`<{tag}>` is not supported yet"));
            }
            ("u" | "s" | "strike" | "del", Some(_)) => return Ok(None),
            _ => {}
        }
    }
    // The value as written: color names ignore case, a face's name keeps it.
    let value = || {
        tag.trim().split_once([':', ' ', '=']).map_or("", |(_, v)| {
            v.trim_start_matches([':', '=', ' ', '\t']).trim()
        })
    };
    let mut new = style;
    match (name, arg) {
        ("b", None) => new.bold = true,
        ("i", None) => new.italic = true,
        ("u", None) => new.underline = true,
        ("s" | "strike" | "del", None) => new.strike = true,
        ("w", None) => new.wave = true,
        ("sub", None) => {
            new.script = Script::Sub;
            new.size = (style.size * 0.72).max(5.0);
        }
        ("sup", None) => {
            new.script = Script::Sup;
            new.size = (style.size * 0.72).max(5.0);
        }
        ("code", None) => new.mono = true,
        ("small", None) if READING.get() == Reading::Mermaid => {
            new.size = (style.size * 0.8).max(5.0);
        }
        ("plain", None) => {}
        ("u" | "s" | "strike" | "del" | "w", Some(_)) => {
            match name {
                "u" => new.underline = true,
                "w" => new.wave = true,
                _ => new.strike = true,
            }
            new.lines = Some(opaque(value(), tag)?);
        }
        ("color", Some(_)) => new.color = opaque(value(), tag)?,
        ("back", Some(_)) => new.back = Some(opaque(value(), tag)?),
        ("size", Some(value)) => new.size = font_size(value, tag)?,
        // `<font:monospaced>`: a face.
        ("font", Some(_)) if tag.trim()[4..].trim_start().starts_with(':') => {
            new.face = Some(Face {
                family: Family::of(value()),
                name: None,
            })
        }
        // `<span style="color: red">`
        ("span", Some(_)) => {
            for (key, value) in attributes(tag.trim()[4..].trim()) {
                if key.eq_ignore_ascii_case("style")
                    && let Some(c) = style_color(&value)
                {
                    new.color = opaque(c, tag)?;
                }
            }
        }
        // `<font color=red size=20>`, a value quoted or not.
        ("font", Some(_)) => {
            for (key, value) in attributes(tag.trim()[4..].trim()) {
                match key.to_ascii_lowercase().as_str() {
                    "color" => new.color = opaque(&value, tag)?,
                    "size" => new.size = font_size(&value, tag)?,
                    "face" => {
                        new.face = Some(Face {
                            family: Family::of(&value),
                            name: None,
                        })
                    }
                    _ => {}
                }
            }
        }
        _ => {
            let unsupported = UNSUPPORTED_TAGS.contains(&name) || lower.starts_with('$');
            if unsupported {
                return Err(format!("`<{tag}>` is not supported yet"));
            }
            return Ok(None);
        }
    }
    Ok(Some(Tag::Open(canonical(name).into(), new)))
}

/// The color `value` of the tag `<tag>`, which may not be transparent.
fn opaque(value: &str, tag: &str) -> Result<Color, String> {
    let value = value.trim().trim_matches(['"', '\'']).trim();
    match color::parse(value)? {
        Some(c) => Ok(c),
        None => Err(format!("`<{tag}>`: transparent text is not supported")),
    }
}

/// The `color` property from an inline CSS `style` attribute, if present.
fn style_color(style: &str) -> Option<&str> {
    style.split(';').find_map(|decl| {
        let (prop, val) = decl.split_once(':')?;
        prop.trim()
            .eq_ignore_ascii_case("color")
            .then(|| val.trim())
    })
}

/// The font size `value` of the tag `<tag>`.
fn font_size(value: &str, tag: &str) -> Result<f32, String> {
    let size: f32 = value
        .trim_matches(['"', '\''])
        .parse()
        .map_err(|_| format!("`<{tag}>` needs a number"))?;
    if !(1.0..=200.0).contains(&size) {
        return Err(format!("`<{tag}>` is out of range"));
    }
    Ok(size)
}

/// The `key=value` (or `key:value`) pairs of an HTML-like tag, a value quoted or not.
fn attributes(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = text.trim();
    while let Some(sep) = rest.find(['=', ':']) {
        let key = rest[..sep].trim().to_owned();
        let after = rest[sep + 1..].trim_start();
        let (value, next) = match after.chars().next() {
            Some(q @ ('"' | '\'')) => match after[1..].find(q) {
                Some(end) => (&after[1..1 + end], &after[2 + end..]),
                None => (&after[1..], ""),
            },
            _ => {
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                (&after[..end], &after[end..])
            }
        };
        out.push((key, value.to_owned()));
        rest = next.trim_start();
    }
    out
}

/// The character a tag `<U+221E>` names, by its code in hex.
fn unicode(tag: &str) -> Option<char> {
    let hex = tag.strip_prefix("U+").or_else(|| tag.strip_prefix("u+"))?;
    if hex.is_empty() || hex.len() > 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
}

/// Hex emoji tag `<:1f600:>` or `<:1f468-200d-1f4bb:>`.
fn emoji_tag(tag: &str) -> Option<String> {
    let inner = tag.strip_prefix(':')?.strip_suffix(':')?;
    if inner.is_empty() {
        return None;
    }
    let mut out = String::new();
    for part in inner.split('-') {
        if part.is_empty() || part.len() > 6 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let cp = u32::from_str_radix(part, 16).ok()?;
        out.push(char::from_u32(cp)?);
    }
    (!out.is_empty()).then_some(out)
}

/// Inline `<math>...</math>` or `<latex>...</latex>`.
fn formula_tag(rest: &str) -> Option<(&'static str, &str, usize)> {
    for (kind, open, close) in [
        ("math", "<math>", "</math>"),
        ("latex", "<latex>", "</latex>"),
    ] {
        if rest
            .as_bytes()
            .get(..open.len())
            .is_some_and(|b| b.eq_ignore_ascii_case(open.as_bytes()))
        {
            let after = &rest[open.len()..];
            let lower = after.to_ascii_lowercase();
            let end = lower.find(close)?;
            return Some((kind, after[..end].trim(), open.len() + end + close.len()));
        }
    }
    None
}

/// Inline `<code>...</code>` or `<plain>...</plain>`.
pub(super) fn verbatim_tag(rest: &str) -> Option<(bool, &str, usize)> {
    for (is_code, open, close) in [(true, "<code>", "</code>"), (false, "<plain>", "</plain>")] {
        if rest
            .as_bytes()
            .get(..open.len())
            .is_some_and(|b| b.eq_ignore_ascii_case(open.as_bytes()))
        {
            let after = &rest[open.len()..];
            let lower = after.to_ascii_lowercase();
            let end = lower.find(close)?;
            return Some((is_code, &after[..end], open.len() + end + close.len()));
        }
    }
    None
}

/// `now` with what the tag `name` changed taken back to `before`, and
/// nothing else: a toggle or another tag that opened or closed inside it
/// keeps its own.
fn undo(name: &str, before: Style, now: Style) -> Style {
    let mut style = now;
    match name {
        "b" => style.bold = before.bold,
        "i" => style.italic = before.italic,
        "u" => (style.underline, style.lines) = (before.underline, before.lines),
        "s" => (style.strike, style.lines) = (before.strike, before.lines),
        "w" => (style.wave, style.lines) = (before.wave, before.lines),
        "sub" | "sup" => (style.script, style.size) = (before.script, before.size),
        "code" => style.mono = before.mono,
        "plain" => {}
        "color" => style.color = before.color,
        "size" | "small" => style.size = before.size,
        "back" => style.back = before.back,
        "font" => {
            (style.color, style.size, style.face) = (before.color, before.size, before.face);
        }
        _ => style = before,
    }
    style
}

fn canonical(name: &str) -> &str {
    match name {
        "strike" | "del" => "s",
        other => other,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Toggle {
    Bold,
    Italic,
    Underline,
    Strike,
    Mono,
}

impl Toggle {
    fn get(self, style: &Style) -> bool {
        match self {
            Toggle::Bold => style.bold,
            Toggle::Italic => style.italic,
            Toggle::Underline => style.underline,
            Toggle::Strike => style.strike,
            Toggle::Mono => style.mono,
        }
    }

    fn set(self, style: &mut Style, on: bool) {
        match self {
            Toggle::Bold => style.bold = on,
            Toggle::Italic => style.italic = on,
            Toggle::Underline => style.underline = on,
            Toggle::Strike => style.strike = on,
            Toggle::Mono => style.mono = on,
        }
    }
}
