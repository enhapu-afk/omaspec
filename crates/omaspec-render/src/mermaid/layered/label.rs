//! Label text as Mermaid shows it: the HTML it allows in a label (`<br>`,
//! `<b>`, `<i>`, …), entity codes (`#quot;`, `#9829;`, `&amp;`) and
//! markdown strings (`` "`**bold** words`" ``). Nothing else is markup:
//! `--`, `//` or `**` outside a markdown string are drawn as written.

use omaspec_uml::{Block, Family, Font, Link, Style, measure_run, measure_styled_linked};

type Piece = (String, Style, Option<Link>);

/// `raw` in `font`, each line broken at its spaces so it is no wider than
/// `wrap`, when that is set. A word wider than that keeps its own line.
pub(super) fn measure(raw: &str, font: Font, family: Family, wrap: Option<f32>) -> Block {
    if raw.trim().is_empty() {
        return Block::empty();
    }
    let base = Style::from(font);
    let trimmed = raw.trim();
    let lines = match trimmed
        .strip_prefix('`')
        .and_then(|rest| rest.strip_suffix('`'))
    {
        Some(inner) => markdown(inner, base),
        None => html(raw, base),
    };
    let lines = match wrap {
        Some(width) => lines
            .into_iter()
            .flat_map(|line| wrapped(line, width, family))
            .collect(),
        None => lines,
    };
    measure_styled_linked(lines, font, family)
}

/// Lines of `text` with its tags read and its entities decoded. A tag
/// this does not know is left out and its content shown, as a browser
/// shows an unknown element. Also reads inline Markdown links `[text](url)`
/// and images `![alt](url)` (REQ-198).
fn html(text: &str, base: Style) -> Vec<Vec<Piece>> {
    let mut lines = vec![Vec::new()];
    let mut style = base;
    let mut link: Option<Link> = None;
    // Open tags: the name, and the style and link before it.
    let mut open: Vec<(String, Style, Option<Link>)> = Vec::new();
    let mut buf = String::new();
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        if rest.starts_with('\n') {
            flush(&mut lines, &mut buf, style, &link);
            lines.push(Vec::new());
            i += 1;
            continue;
        }
        if let Some(md) = markdown_link(rest) {
            flush(&mut lines, &mut buf, style, &link);
            push_md_link(&mut lines, md, style, false);
            i += md.len;
            continue;
        }
        if let Some(tag) = tag(rest) {
            flush(&mut lines, &mut buf, style, &link);
            i += tag.len;
            if tag.name == "br" {
                lines.push(Vec::new());
            } else if tag.name == "img" && !tag.closing {
                let alt = attr_value(&tag.arg, "alt").unwrap_or("").trim();
                push_image_alt(&mut lines, alt, style);
            } else if tag.closing {
                if let Some(at) = open.iter().rposition(|(name, _, _)| *name == tag.name) {
                    style = open[at].1;
                    link = open[at].2.clone();
                    open.truncate(at);
                }
            } else if !tag.empty {
                open.push((tag.name.clone(), style, link.clone()));
                apply(&mut style, &mut link, &tag);
            }
            continue;
        }
        if let Some((len, c)) = entity(rest) {
            buf.push(c);
            i += len;
            continue;
        }
        let c = rest.chars().next().unwrap_or(' ');
        buf.push(c);
        i += c.len_utf8();
    }
    flush(&mut lines, &mut buf, style, &link);
    lines
}

fn flush(lines: &mut [Vec<Piece>], buf: &mut String, style: Style, link: &Option<Link>) {
    if buf.is_empty() {
        return;
    }
    if let Some(line) = lines.last_mut() {
        line.push((std::mem::take(buf), style, link.clone()));
    }
}

fn apply(style: &mut Style, link: &mut Option<Link>, tag: &Tag) {
    match tag.name.as_str() {
        "b" | "strong" => style.bold = true,
        "i" | "em" => style.italic = true,
        "u" | "ins" => style.underline = true,
        "s" | "del" | "strike" => style.strike = true,
        "code" | "tt" | "kbd" | "samp" => style.mono = true,
        "small" => style.size = (style.size * 0.8).max(style.size.min(5.0)),
        "a" => {
            if let Some(href) = attr_value(&tag.arg, "href") {
                let url = decode_entities(href.trim());
                if !url.is_empty() {
                    let tooltip = attr_value(&tag.arg, "title")
                        .map(|t| decode_entities(t.trim()))
                        .filter(|t| !t.is_empty());
                    *link = Some(Link { url, tooltip });
                    style.underline = true;
                }
            }
        }
        "color" => {
            let value = tag
                .arg
                .trim_start_matches([':', '=', ' ', '\t'])
                .trim()
                .trim_matches(['"', '\''])
                .trim();
            if let Ok(Some(color)) = omaspec_uml::parse_color(value) {
                style.color = color;
            }
        }
        "font" => {
            if let Some(value) = attr_value(&tag.arg, "color")
                && let Ok(Some(color)) = omaspec_uml::parse_color(value.trim())
            {
                style.color = color;
            }
        }
        "span" => {
            if let Some(css) = attr_value(&tag.arg, "style")
                && let Some(value) = css_color(css)
                && let Ok(Some(color)) = omaspec_uml::parse_color(value)
            {
                style.color = color;
            }
        }
        _ => {}
    }
}

/// A parsed inline Markdown link `[text](url)` or image `![alt](url)`.
#[derive(Clone, Copy)]
struct MdLink<'a> {
    len: usize,
    image: bool,
    label: &'a str,
    url: &'a str,
    title: Option<&'a str>,
}

/// Parses `[text](url)` or `![alt](url)` (with optional `"title"`) at the start
/// of `rest` (REQ-198).
fn markdown_link(rest: &str) -> Option<MdLink<'_>> {
    let (image, after_bang, prefix) = if let Some(after) = rest.strip_prefix("![") {
        (true, after, 2)
    } else {
        let after = rest.strip_prefix('[')?;
        // Leave PlantUML `[[url]]` untouched.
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
    let after_bracket = &after_bang[close_bracket + 1..];
    let after_open_paren = after_bracket.strip_prefix('(')?;
    // Walk to matching `)`, allowing balanced `(...)` inside URLs and quoted titles.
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
    let len = prefix + close_bracket + 2 + close_paren + 1;
    Some(MdLink {
        len,
        image,
        label,
        url,
        title,
    })
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        if let Some((len, c)) = entity(rest) {
            out.push(c);
            i += len;
        } else {
            let c = rest.chars().next().unwrap_or(' ');
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

fn push_image_alt(lines: &mut [Vec<Piece>], alt: &str, style: Style) {
    let decoded = decode_entities(alt.trim());
    let shown = if decoded.is_empty() {
        "[image]".to_owned()
    } else {
        format!("[image: {decoded}]")
    };
    let mut alt_style = style;
    alt_style.italic = true;
    if let Some(line) = lines.last_mut() {
        line.push((shown, alt_style, None));
    }
}

fn push_md_link(lines: &mut [Vec<Piece>], md: MdLink<'_>, style: Style, is_markdown: bool) {
    if md.image {
        push_image_alt(lines, md.label, style);
        return;
    }
    let url = decode_entities(md.url);
    let tooltip = md.title.map(decode_entities).filter(|t| !t.is_empty());
    let link = Some(Link {
        url: url.clone(),
        tooltip,
    });
    let mut link_style = style;
    link_style.underline = true;
    if md.label.is_empty() {
        if let Some(line) = lines.last_mut() {
            line.push((url, link_style, link));
        }
        return;
    }
    let inner_pieces = if is_markdown {
        markdown_inline(md.label, link_style)
    } else {
        vec![(decode_entities(md.label), link_style, None)]
    };
    if let Some(line) = lines.last_mut() {
        for (text, st, _) in inner_pieces {
            if !text.is_empty() {
                line.push((text, st, link.clone()));
            }
        }
    }
}

/// The value of HTML attribute `wanted` (`key="val"`, `key=val`, or `key:val`).
fn attr_value<'a>(attrs: &'a str, wanted: &str) -> Option<&'a str> {
    let mut rest = attrs.trim();
    while let Some(sep) = rest.find(['=', ':']) {
        let key = rest[..sep].trim();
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
        if key.eq_ignore_ascii_case(wanted) {
            return Some(value);
        }
        rest = next.trim_start();
    }
    None
}

/// The `color` property from an inline CSS `style` value.
fn css_color(css: &str) -> Option<&str> {
    css.split(';').find_map(|decl| {
        let (prop, val) = decl.split_once(':')?;
        prop.trim()
            .eq_ignore_ascii_case("color")
            .then(|| val.trim())
    })
}

struct Tag {
    len: usize,
    name: String,
    arg: String,
    closing: bool,
    /// Closed where it opens: `<br/>`, `<span/>`.
    empty: bool,
}

/// The tag at the start of `rest`: `<name …>`, `</name>` or `<name/>`.
fn tag(rest: &str) -> Option<Tag> {
    let body = rest.strip_prefix('<')?;
    let (closing, body) = match body.strip_prefix('/') {
        Some(after) => (true, after),
        None => (false, body),
    };
    let name_len = body
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric())
        .count();
    if name_len == 0 || !body.as_bytes()[0].is_ascii_alphabetic() {
        return None;
    }
    let after = &body[name_len..];
    if !after.is_empty() && !after.starts_with(['>', '/', ' ', '\t', ':', '=']) {
        return None;
    }
    let close = after.find('>')?;
    if after[..close].contains(['<', '\n']) {
        return None;
    }
    let raw_arg = &after[..close];
    let empty = raw_arg.trim_end().ends_with('/');
    let arg = if empty {
        raw_arg.trim_end().trim_end_matches('/').trim()
    } else {
        raw_arg.trim()
    };
    let consumed = rest.len() - after.len() + close + 1;
    Some(Tag {
        len: consumed,
        name: body[..name_len].to_ascii_lowercase(),
        arg: arg.to_owned(),
        closing,
        empty,
    })
}

/// The character an entity at the start of `rest` stands for, and its
/// length: Mermaid's `#quot;` and `#9829;`, HTML's `&amp;`, `&#35;` and
/// `&#x2665;`.
fn entity(rest: &str) -> Option<(usize, char)> {
    let html = rest.starts_with('&');
    if !html && !rest.starts_with('#') {
        return None;
    }
    let end = rest.bytes().take(12).position(|b| b == b';')?;
    let body = &rest[1..end];
    let c = if let Some(number) = body.strip_prefix('#').filter(|_| html) {
        code(number)?
    } else if !body.is_empty() && body.bytes().all(|b| b.is_ascii_digit()) {
        char::from_u32(body.parse().ok()?)?
    } else {
        named(body)?
    };
    Some((end + 1, c))
}

fn code(number: &str) -> Option<char> {
    let value = match number.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
        None => number.parse().ok()?,
    };
    char::from_u32(value)
}

fn named(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "deg" => '°',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "laquo" => '«',
        "raquo" => '»',
        "larr" => '←',
        "rarr" => '→',
        "uarr" => '↑',
        "darr" => '↓',
        "harr" => '↔',
        "lArr" => '⇐',
        "rArr" => '⇒',
        "hArr" => '⇔',
        "times" => '×',
        "divide" => '÷',
        "plusmn" => '±',
        "le" => '≤',
        "ge" => '≥',
        "ne" => '≠',
        "infin" => '∞',
        "middot" => '·',
        "bull" => '•',
        "micro" => 'µ',
        "euro" => '€',
        "pound" => '£',
        "sect" => '§',
        "para" => '¶',
        "hearts" => '♥',
        "auml" => 'ä',
        "ouml" => 'ö',
        "uuml" => 'ü',
        "Auml" => 'Ä',
        "Ouml" => 'Ö',
        "Uuml" => 'Ü',
        "szlig" => 'ß',
        _ => return None,
    })
}

/// A markdown string: `**bold**` or `__bold__`, `*italic*` or `_italic_`,
/// `[text](url)` links and `![alt](url)` images (REQ-198).
/// A marker without its partner later on the line is text.
fn markdown(text: &str, base: Style) -> Vec<Vec<Piece>> {
    let mut lines = Vec::new();
    for line in text.split('\n') {
        lines.push(markdown_inline(line, base));
    }
    lines
}

fn markdown_inline(line: &str, base: Style) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut style = base;
    let mut buf = String::new();
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        if let Some(md) = markdown_link(rest) {
            if !buf.is_empty() {
                pieces.push((std::mem::take(&mut buf), style, None));
            }
            let mut single = vec![std::mem::take(&mut pieces)];
            push_md_link(&mut single, md, style, true);
            pieces = single.pop().unwrap_or_default();
            i += md.len;
            continue;
        }
        let marker = ["**", "__", "*", "_"]
            .into_iter()
            .find(|m| rest.starts_with(m));
        if let Some(marker) = marker {
            let bold = marker.len() == 2;
            let on = if bold { style.bold } else { style.italic };
            let inside_word = marker.starts_with('_')
                && !on
                && line[..i]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric);
            if (on || rest[marker.len()..].contains(marker)) && !inside_word {
                if !buf.is_empty() {
                    pieces.push((std::mem::take(&mut buf), style, None));
                }
                if bold {
                    style.bold = !on;
                } else {
                    style.italic = !on;
                }
                i += marker.len();
                continue;
            }
        }
        if let Some((len, c)) = entity(rest) {
            buf.push(c);
            i += len;
            continue;
        }
        let c = rest.chars().next().unwrap_or(' ');
        buf.push(c);
        i += c.len_utf8();
    }
    if !buf.is_empty() {
        pieces.push((buf, style, None));
    }
    pieces
}

/// `line` broken at its spaces into lines no wider than `width`.
fn wrapped(line: Vec<Piece>, width: f32, family: Family) -> Vec<Vec<Piece>> {
    let mut out = Vec::new();
    let mut current: Vec<Piece> = Vec::new();
    let mut used = 0.0;
    let mut space: Option<Piece> = None;
    for (text, style, link) in line {
        for (word, blank) in words(&text) {
            if blank {
                if !current.is_empty() {
                    space = Some((word.to_owned(), style, link.clone()));
                }
                continue;
            }
            let w = measure_run(word, &style, family);
            let gap = space
                .as_ref()
                .map_or(0.0, |(s, style, _)| measure_run(s, style, family));
            if space.is_some() && used + gap + w > width + 0.5 {
                out.push(merged(std::mem::take(&mut current)));
                used = 0.0;
                space = None;
            }
            if let Some(piece) = space.take() {
                current.push(piece);
                used += gap;
            }
            current.push((word.to_owned(), style, link.clone()));
            used += w;
        }
    }
    out.push(merged(current));
    out
}

/// `text` cut into runs of spaces and runs of the rest.
fn words(text: &str) -> impl Iterator<Item = (&str, bool)> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let blank = first == ' ';
        let len = rest
            .find(|c: char| (c == ' ') != blank)
            .unwrap_or(rest.len());
        let (word, after) = rest.split_at(len);
        rest = after;
        Some((word, blank))
    })
}

/// Neighbors in the same style and link joined into one piece.
fn merged(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::with_capacity(pieces.len());
    for (text, style, link) in pieces {
        match out.last_mut() {
            Some((last, last_style, last_link)) if *last_style == style && *last_link == link => {
                last.push_str(&text)
            }
            _ => out.push((text, style, link)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use omaspec_uml::Color;

    use super::*;

    fn font() -> Font {
        Font::new(16.0, Color(0, 0, 0))
    }

    fn text_of(block: &Block) -> Vec<String> {
        block
            .lines
            .iter()
            .map(|line| line.runs.iter().map(|run| run.text.as_str()).collect())
            .collect()
    }

    #[test]
    fn plantuml_markup_is_text() {
        let block = measure("a -- b // c **d**", font(), Family::Sans, None);
        assert_eq!(text_of(&block), ["a -- b // c **d**"]);
        let style = block.lines[0].runs[0].style;
        assert!(!style.bold && !style.italic && !style.strike);
    }

    #[test]
    fn tags_break_lines_and_style_runs() {
        let block = measure(
            "one<br/>two <b>bold</b> <span class=\"x\">kept</span>",
            font(),
            Family::Sans,
            None,
        );
        assert_eq!(text_of(&block), ["one", "two bold kept"]);
        let runs = &block.lines[1].runs;
        assert!(runs.iter().any(|run| run.text == "bold" && run.style.bold));
        assert!(runs.iter().all(|run| run.text == "bold" || !run.style.bold));
        // Not a tag: shown as written.
        assert_eq!(
            text_of(&measure("a < b > c", font(), Family::Sans, None)),
            ["a < b > c"]
        );
    }

    #[test]
    fn entities_are_decoded() {
        let block = measure(
            "#quot;x#quot; #9829; &amp; &#35; #1 item;",
            font(),
            Family::Sans,
            None,
        );
        assert_eq!(text_of(&block), ["\"x\" ♥ & # #1 item;"]);
    }

    #[test]
    fn markdown_strings_are_styled() {
        let block = measure("`**bold** and _it_ snake_case`", font(), Family::Sans, None);
        assert_eq!(text_of(&block), ["bold and it snake_case"]);
        let runs = &block.lines[0].runs;
        assert!(runs[0].style.bold);
        assert!(runs.iter().any(|run| run.text == "it" && run.style.italic));
    }

    #[test]
    fn long_lines_wrap_at_spaces() {
        let block = measure(
            "Order history with filters, export and paging",
            font(),
            Family::Sans,
            Some(200.0),
        );
        assert!(block.lines.len() > 1, "{:?}", text_of(&block));
        assert!(block.width <= 200.5);
        let joined = text_of(&block).join(" ");
        assert_eq!(joined, "Order history with filters, export and paging");
        let long = measure(
            "Supercalifragilisticexpialidocious",
            font(),
            Family::Sans,
            Some(50.0),
        );
        assert_eq!(long.lines.len(), 1);
    }

    #[test]
    fn color_font_and_span_tags_color_runs() {
        for raw in [
            "<color:red>Hi</color> there",
            "<color:#ff0000>Hi</color> there",
            "<color:'red'>Hi</color> there",
            "<font color='red'>Hi</font> there",
            "<span style='color: #ff0000'>Hi</span> there",
        ] {
            let block = measure(raw, font(), Family::Sans, None);
            assert_eq!(text_of(&block), ["Hi there"], "{raw}");
            let runs = &block.lines[0].runs;
            assert_eq!(runs[0].text, "Hi", "{raw}");
            assert_eq!(runs[0].style.color, omaspec_uml::Color(255, 0, 0), "{raw}");
            assert_eq!(runs[1].text, " there", "{raw}");
            assert_eq!(runs[1].style.color, omaspec_uml::Color::BLACK, "{raw}");
        }
    }

    #[test]
    fn markdown_links_html_anchors_and_images_are_parsed() {
        let md = measure(
            "`See [docs](https://example.com) now`",
            font(),
            Family::Sans,
            None,
        );
        assert_eq!(text_of(&md), ["See docs now"]);
        let runs = &md.lines[0].runs;
        let docs = runs.iter().find(|r| r.text == "docs").unwrap();
        assert_eq!(
            docs.link.as_ref().map(|l| l.url.as_str()),
            Some("https://example.com")
        );
        assert!(docs.style.underline);

        let anchor = measure(
            "See <a href=\"https://example.org\">org</a>",
            font(),
            Family::Sans,
            None,
        );
        assert_eq!(text_of(&anchor), ["See org"]);
        let org = anchor.lines[0]
            .runs
            .iter()
            .find(|r| r.text == "org")
            .unwrap();
        assert_eq!(
            org.link.as_ref().map(|l| l.url.as_str()),
            Some("https://example.org")
        );

        let img = measure(
            "`Logo ![alt](https://example.com/a.png)`",
            font(),
            Family::Sans,
            None,
        );
        let joined = text_of(&img).join(" ");
        assert!(joined.contains("alt") && !joined.contains("]("), "{joined}");

        // End-to-end flowchart SVG rendering checks links and zero raw `](`.
        let src = "flowchart LR\n  A[\"`See [docs](https://example.com) now`\"] --> B[\"See <a href='https://example.org'>org</a>\"]\n  B --> C[\"`Logo ![alt](https://example.com/a.png)`\"]\n";
        let svg = crate::mermaid::render(src).unwrap();
        assert!(svg.contains(r#"<a href="https://example.com">"#), "{svg}");
        assert!(svg.contains(r#"<a href="https://example.org">"#), "{svg}");
        // Strip embedded source metadata before checking visible SVG text.
        let visible = svg.split("</metadata>").nth(1).unwrap_or(&svg);
        assert!(!visible.contains("]("), "raw markdown leaked: {visible}");
    }
}
