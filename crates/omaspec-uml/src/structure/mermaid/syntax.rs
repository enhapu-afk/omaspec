//! Mermaid class diagram declaration, member, relation, style, and token parsers.

use super::*;

pub(super) fn parse_decl(input: &str, line: usize) -> Result<Decl, Reason> {
    let input = input.trim();
    let unknown = Reason {
        line,
        what: "an unknown line",
    };
    let (short, mut rest) = if let Some(rest) = input.strip_prefix('`') {
        let end = rest.find('`').ok_or(unknown)?;
        (
            rest[..end].to_owned(),
            rest[end + 1..].trim_start().to_owned(),
        )
    } else {
        let (ident, after) = take_ident(input).ok_or(Reason {
            line,
            what: "an unknown line",
        })?;
        (ident, after.trim_start().to_owned())
    };
    let mut generic = String::new();
    if rest.starts_with('~') {
        let len = generic_len(&rest).ok_or(Reason {
            line,
            what: "an unknown line",
        })?;
        generic = rest[..len].to_owned();
        rest = rest[len..].trim_start().to_owned();
    }
    let mut label = None;
    if rest.starts_with('[') {
        let (text, after) = bracket_label(&rest, line)?;
        label = Some(text);
        rest = after;
    }
    let mut stereotypes = Vec::new();
    while rest.starts_with("<<") {
        let Some(end) = rest.find(">>") else {
            return Err(Reason {
                line,
                what: "an unknown line",
            });
        };
        let stereo = rest[2..end].trim();
        if stereo.is_empty() {
            return Err(Reason {
                line,
                what: "an unknown line",
            });
        }
        stereotypes.push(stereo.to_owned());
        rest = rest[end + 2..].trim_start().to_owned();
    }
    let mut css = Vec::new();
    if let Some(after) = rest.strip_prefix(":::") {
        let end = after
            .find(|c: char| c.is_whitespace() || c == '{')
            .unwrap_or(after.len());
        css = after[..end]
            .split(',')
            .map(|name| name.trim().trim_end_matches(';').to_owned())
            .filter(|name| !name.is_empty())
            .collect();
        if css.is_empty() {
            return Err(Reason {
                line,
                what: "a style",
            });
        }
        rest = after[end..].trim_start().to_owned();
    }
    let (inline, open) = split_body(&rest, line)?;
    Ok(Decl {
        short,
        generic,
        label,
        stereotypes,
        css,
        inline,
        open,
    })
}

fn split_body(rest: &str, line: usize) -> Result<(Option<String>, bool), Reason> {
    let rest = rest.trim();
    if rest.is_empty() {
        return Ok((None, false));
    }
    let Some(inner) = rest.strip_prefix('{') else {
        return Err(Reason {
            line,
            what: "an unknown line",
        });
    };
    let inner = inner.trim();
    if let Some(body) = inner.strip_suffix('}') {
        if body.contains(['{', '}']) {
            return Err(Reason {
                line,
                what: "an unknown line",
            });
        }
        let body = body.trim();
        return Ok(((!body.is_empty()).then(|| body.to_owned()), false));
    }
    if inner.contains(['{', '}']) {
        return Err(Reason {
            line,
            what: "an unknown line",
        });
    }
    Ok(((!inner.is_empty()).then(|| inner.to_owned()), true))
}

pub(super) fn bracket_label(rest: &str, line: usize) -> Result<(String, String), Reason> {
    let Some(after) = rest.trim_start().strip_prefix('[') else {
        return Err(Reason {
            line,
            what: "an unknown line",
        });
    };
    let (text, after) = quoted(after.trim_start()).ok_or(Reason {
        line,
        what: "an unknown line",
    })?;
    let Some(after) = after.trim_start().strip_prefix(']') else {
        return Err(Reason {
            line,
            what: "an unknown line",
        });
    };
    Ok((text, after.trim_start().to_owned()))
}

pub(super) fn member_of(text: &str, line: usize) -> Result<Member, Reason> {
    let (italic, underline, rest) = classifiers(text);
    if rest.is_empty() {
        return Err(Reason {
            line,
            what: "an unknown line",
        });
    }
    let slot = if rest.contains('(') {
        Slot::Method
    } else {
        Slot::Attribute
    };
    // Keep a leading visibility marker (`+`, `-`, `#`, `~`) separate from
    // Mermaid `~T~` generic conversion so `~List~int~ items` converts `~int~`
    // to `<int>` while keeping its leading `~` (REQ-218).
    let formatted = match crate::structure::sign_of(&rest) {
        Some(sign) if !rest[1..].trim_start().is_empty() => {
            format!("{sign}{}", angled(&rest[1..]))
        }
        _ => angled(&rest),
    };
    Ok(Member::Text {
        text: text_at(&formatted, line),
        italic,
        underline,
        slot,
    })
}

/// `*` and `$` at the end of a member mark it abstract or static.
fn classifiers(text: &str) -> (bool, bool, String) {
    let mut italic = false;
    let mut underline = false;
    let mut rest = text.trim().to_owned();
    loop {
        let trimmed = rest.trim_end();
        if trimmed.len() > 1 && trimmed.ends_with('*') {
            italic = true;
            rest = trimmed[..trimmed.len() - 1].trim_end().to_owned();
            continue;
        }
        if trimmed.len() > 1 && trimmed.ends_with('$') {
            underline = true;
            rest = trimmed[..trimmed.len() - 1].trim_end().to_owned();
            continue;
        }
        break;
    }
    (italic, underline, rest)
}

pub(super) fn shape_of(stereotypes: &[String]) -> Shape {
    let mut shape = Shape::Class;
    for stereo in stereotypes {
        let next = match stereo.to_ascii_lowercase().as_str() {
            "interface" => Shape::Interface,
            "enumeration" | "enum" => Shape::Enum,
            "abstract" => Shape::Abstract,
            _ => continue,
        };
        shape = richer(shape, next);
    }
    shape
}

pub(super) fn richer(old: Shape, new: Shape) -> Shape {
    if rank(new) > rank(old) { new } else { old }
}

fn rank(shape: Shape) -> u8 {
    match shape {
        Shape::Interface => 3,
        Shape::Enum => 2,
        Shape::Abstract => 1,
        _ => 0,
    }
}

pub(in crate::structure) fn paint_style(text: &str, line: usize) -> Result<PaintStyle, Reason> {
    let mut style = PaintStyle::default();
    let mut any = false;
    // A dash array is `5 5` or `5,5`. The comma is the style separator
    // too, so a bare number stays with the dash that came before it.
    let mut parts: Vec<String> = Vec::new();
    for part in text.split(',') {
        let part = part.trim().trim_end_matches(';').trim();
        if part.is_empty() {
            continue;
        }
        let continues_dash = !part.contains(':')
            && parts.last().is_some_and(|prev| {
                prev.split_once(':')
                    .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case("stroke-dasharray"))
            });
        if continues_dash {
            let index = parts.len() - 1;
            parts[index].push(' ');
            parts[index].push_str(part);
        } else {
            parts.push(part.to_owned());
        }
    }
    for part in &parts {
        any = true;
        let Some((key, value)) = part.split_once(':') else {
            return Err(Reason {
                line,
                what: "a style",
            });
        };
        let value = value.trim().trim_end_matches(';').trim();
        if value.is_empty() {
            return Err(Reason {
                line,
                what: "a style",
            });
        }
        match key.trim().to_ascii_lowercase().as_str() {
            "fill" => {
                if crate::color::parse(value).is_err() {
                    return Err(Reason {
                        line,
                        what: "a color",
                    });
                }
                style.fill = Some(value.to_owned());
            }
            "stroke" => {
                if !matches!(crate::color::parse(value), Ok(Some(_))) {
                    return Err(Reason {
                        line,
                        what: "a color",
                    });
                }
                style.stroke = Some(value.to_owned());
            }
            "stroke-width" => {
                style.thickness = Some(px(value).ok_or(Reason {
                    line,
                    what: "a style",
                })?);
            }
            "color" => {
                if !matches!(crate::color::parse(value), Ok(Some(_))) {
                    return Err(Reason {
                        line,
                        what: "a color",
                    });
                }
                style.text = Some(value.to_owned());
            }
            "stroke-dasharray" => {
                style.dash = Some(dash_of(value).ok_or(Reason {
                    line,
                    what: "a style",
                })?);
            }
            _ => {
                return Err(Reason {
                    line,
                    what: "a style",
                });
            }
        }
    }
    if !any {
        return Err(Reason {
            line,
            what: "a style",
        });
    }
    Ok(style)
}

/// A length in pixels, from `4` or `4px`. Zero is a hairline. Wider than
/// the skin's thickest border is refused, so a style cannot paint over
/// the next box.
fn px(value: &str) -> Option<f32> {
    let value = value.trim();
    let value = value
        .strip_suffix("px")
        .or_else(|| value.strip_suffix("PX"))
        .unwrap_or(value)
        .trim();
    let n: f32 = value.parse().ok()?;
    (n.is_finite() && (0.0..=20.0).contains(&n)).then_some(n)
}

/// `5`, `5 5` or `5px 3px`. A comma in the source is a space by the time
/// it arrives here. A zero length is not a dash.
fn dash_of(value: &str) -> Option<(f32, f32)> {
    let mut parts = value.split_whitespace();
    let on = px(parts.next()?)?;
    let off = match parts.next() {
        Some(off) => px(off)?,
        None => on,
    };
    if parts.next().is_some() || on == 0.0 || off == 0.0 {
        return None;
    }
    Some((on, off))
}

pub(super) fn dotted(written: &str) -> Option<(Vec<String>, String)> {
    if !written.contains('.') {
        return None;
    }
    let mut parts: Vec<&str> = written.split('.').collect();
    let short = parts.pop()?.to_owned();
    if short.is_empty() || parts.iter().any(|part| part.is_empty()) {
        return None;
    }
    Some((parts.iter().map(|part| (*part).to_owned()).collect(), short))
}

const REL: &[&str] = &[
    "<|--|>", "<|..|>", "<-->", "<..>", "*--*", "*..*", "o--o", "o..o", "()--", "--()", "<|--",
    "--|>", "<|..", "..|>", "*--", "--*", "*..", "..*", "o--", "--o", "o..", "..o", "-->", "<--",
    "..>", "<..", "--", "..",
];

pub(super) fn find_rel(line: &str) -> Option<(usize, &'static str)> {
    let mask = mask_spans(line);
    let mut i = 0;
    while i < mask.len() {
        for token in REL {
            if mask[i..].starts_with(token) {
                return Some((i, token));
            }
        }
        let ch = mask[i..].chars().next().unwrap_or('\u{FFFD}');
        i += ch.len_utf8();
    }
    None
}

pub(super) fn heads(token: &str) -> Option<(Head, Head, Dash)> {
    let dash = if token.contains("..") {
        Dash::Dashed
    } else {
        Dash::Solid
    };
    let glue = if token.contains("..") { ".." } else { "--" };
    let (left, right) = token.split_once(glue)?;
    Some((one_head(left)?, one_head(right)?, dash))
}

fn one_head(text: &str) -> Option<Head> {
    Some(match text {
        "" => Head::None,
        "<|" | "|>" => Head::Triangle,
        "*" => Head::DiamondFilled,
        "o" => Head::Diamond,
        "<" | ">" => Head::Arrow,
        _ => return None,
    })
}

pub(super) fn split_left(text: &str) -> Option<(String, MemberEnd, Option<String>)> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Some((name, card)) = trailing_card(text) {
        let (class, member) = split_member(name)?;
        return Some((class, member, Some(card)));
    }
    let (class, member) = split_member(text)?;
    Some((class, member, None))
}

#[allow(clippy::type_complexity)]
pub(super) fn split_right(
    text: &str,
) -> Option<(String, MemberEnd, Option<String>, Option<String>)> {
    let text = text.trim();
    let (card, rest) = if let Some((card, rest)) = leading_card(text) {
        (Some(card), rest)
    } else {
        (None, text)
    };
    let (name, label) = split_colon_label(rest);
    let (class, member) = split_member(name)?;
    let label = label
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned);
    Some((class, member, card, label))
}

/// Splits `Order::customer_id` or `Order::"start(int ms)"` into its class
/// and member (`::` outside backticks and quotes, not `:::`).
pub(super) fn split_member(text: &str) -> Option<(String, MemberEnd)> {
    let text = text.trim();
    let mut tick = false;
    let mut quote = None;
    let bytes = text.as_bytes();
    let mut split_at = None;
    for (i, ch) in text.char_indices() {
        if tick {
            if ch == '`' {
                tick = false;
            }
            continue;
        }
        if let Some(mark) = quote {
            if ch == mark {
                quote = None;
            }
            continue;
        }
        match ch {
            '`' => tick = true,
            '"' | '\'' => quote = Some(ch),
            ':' if bytes.get(i + 1) == Some(&b':')
                && bytes.get(i + 2) != Some(&b':')
                && (i == 0 || bytes[i - 1] != b':') =>
            {
                split_at = Some(i);
            }
            _ => {}
        }
    }
    let Some(at) = split_at else {
        return Some((bare_name(&token(text)?), None));
    };
    let class = bare_name(&token(text[..at].trim())?);
    let raw_member = text[at + 2..].trim();
    if raw_member.is_empty() {
        return None;
    }
    let member = if let Some(inner) = raw_member
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        if inner.is_empty() || inner.contains('"') {
            return None;
        }
        (true, inner.to_owned())
    } else {
        (false, token(raw_member)?)
    };
    Some((class, Some(member)))
}

/// Takes a `note for` target (`Order`, `` `Order` ``, `Order::customer_id`
/// or `Order::"start(int ms)"`), leaving the quoted note text after it.
pub(super) fn take_note_ref(text: &str) -> Option<(&str, &str)> {
    let text = text.trim();
    let mut tick = false;
    let mut quote = None;
    for (i, ch) in text.char_indices() {
        if tick {
            if ch == '`' {
                tick = false;
            }
            continue;
        }
        if let Some(mark) = quote {
            if ch == mark {
                quote = None;
            }
            continue;
        }
        match ch {
            '`' => tick = true,
            '"' | '\'' if i >= 2 && &text[i - 2..i] == "::" => quote = Some(ch),
            c if c.is_whitespace() || c == '"' || c == '\'' => {
                return (i > 0).then(|| (&text[..i], text[i..].trim_start()));
            }
            _ => {}
        }
    }
    (!text.is_empty()).then_some((text, ""))
}

fn trailing_card(text: &str) -> Option<(&str, String)> {
    let text = text.trim();
    let quote = *text.as_bytes().last()?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let body = &text[..text.len() - 1];
    let open = body.rfind(quote as char)?;
    if open == 0 || !body.as_bytes()[open - 1].is_ascii_whitespace() {
        return None;
    }
    let name = body[..open].trim();
    if name.is_empty() {
        return None;
    }
    Some((name, body[open + 1..].to_owned()))
}

fn leading_card(text: &str) -> Option<(String, &str)> {
    let text = text.trim();
    let quote = text.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let rest = &text[quote.len_utf8()..];
    let end = rest.find(quote)?;
    let after = rest[end + quote.len_utf8()..].trim_start();
    if after.is_empty() {
        return None;
    }
    Some((rest[..end].to_owned(), after))
}

pub(super) fn token(text: &str) -> Option<String> {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix('`') {
        let end = rest.find('`')?;
        if rest[end + 1..].trim().is_empty() {
            return Some(rest[..end].to_owned());
        }
        return None;
    }
    if text.is_empty() || text.chars().any(char::is_whitespace) {
        return None;
    }
    Some(text.to_owned())
}

pub(super) fn bare_name(token: &str) -> String {
    let Some(at) = token.find('~') else {
        return token.to_owned();
    };
    if generic_len(&token[at..]) == Some(token.len() - at) {
        token[..at].to_owned()
    } else {
        token.to_owned()
    }
}

pub(super) fn take_ref(text: &str) -> Option<(String, &str)> {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix('`') {
        let end = rest.find('`')?;
        return Some((bare_name(&rest[..end]), rest[end + 1..].trim_start()));
    }
    let end = text
        .find(|c: char| c.is_whitespace() || c == '"' || c == '\'')
        .unwrap_or(text.len());
    if end == 0 {
        return None;
    }
    Some((bare_name(&text[..end]), text[end..].trim_start()))
}

pub(super) fn take_ident(text: &str) -> Option<(String, &str)> {
    let mut end = 0;
    for (index, ch) in text.char_indices() {
        if ch.is_alphanumeric() || ch == '_' || ch == '-' {
            end = index + ch.len_utf8();
        } else {
            break;
        }
    }
    (end > 0).then(|| (text[..end].to_owned(), &text[end..]))
}

/// `text` with its `~...~` generics in angle brackets, as Mermaid shows
/// them: a `~` before a name opens one, any other closes the one open.
/// Text whose tildes do not pair stays as it is.
pub(super) fn angled(text: &str) -> String {
    if !text.contains('~') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '~' {
            out.push(c);
            continue;
        }
        let opens = chars
            .peek()
            .is_some_and(|next| next.is_alphanumeric() || *next == '_');
        if opens {
            depth += 1;
            out.push('<');
        } else if depth > 0 {
            depth -= 1;
            out.push('>');
        } else {
            return text.to_owned();
        }
    }
    if depth == 0 { out } else { text.to_owned() }
}

/// The byte length of a `~...~` generic, including nested `List~int~`.
fn generic_len(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.first() != Some(&b'~') {
        return None;
    }
    let mut depth = 1;
    let mut index = 1;
    while index < bytes.len() {
        if bytes[index] == b'~' {
            let nested = bytes
                .get(index + 1)
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_');
            if nested {
                depth += 1;
            } else {
                depth -= 1;
                if depth == 0 {
                    return Some(index + 1);
                }
            }
        }
        index += 1;
    }
    None
}

pub(super) fn split_colon_label(text: &str) -> (&str, Option<&str>) {
    let mut quote = None;
    let mut tick = false;
    let bytes = text.as_bytes();
    for (index, ch) in text.char_indices() {
        if tick {
            if ch == '`' {
                tick = false;
            }
            continue;
        }
        if let Some(mark) = quote {
            if ch == mark {
                quote = None;
            }
            continue;
        }
        match ch {
            '`' => tick = true,
            '"' | '\'' => quote = Some(ch),
            ':' if bytes.get(index + 1) != Some(&b':')
                && (index == 0 || bytes[index - 1] != b':') =>
            {
                return (text[..index].trim(), Some(text[index + 1..].trim()));
            }
            _ => {}
        }
    }
    (text.trim(), None)
}

pub(super) fn split_semi(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut quote = None;
    for (index, ch) in text.char_indices() {
        if let Some(mark) = quote {
            if ch == mark {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' || ch == '`' {
            quote = Some(ch);
            continue;
        }
        if ch == ';' {
            let part = text[start..index].trim();
            if !part.is_empty() {
                out.push(part);
            }
            start = index + 1;
        }
    }
    let part = text[start..].trim();
    if !part.is_empty() {
        out.push(part);
    }
    out
}

pub(super) fn split_close(text: &str) -> (&str, bool) {
    let trimmed = text.trim();
    match trimmed.strip_suffix('}') {
        Some(rest) => (rest.trim(), true),
        None => (trimmed, false),
    }
}

pub(super) fn stereo_inner(text: &str) -> Option<String> {
    let text = text.trim();
    let inner = text.strip_prefix("<<")?.strip_suffix(">>")?.trim();
    if inner.is_empty() || inner.contains(">>") {
        return None;
    }
    Some(inner.to_owned())
}

pub(super) fn word<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    // By `get`: a letter of more than one byte may stand where the key ends.
    if !text
        .get(..key.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(key))
    {
        return None;
    }
    let rest = &text[key.len()..];
    if rest.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
        return None;
    }
    Some(rest.trim_start())
}

pub(super) fn ignored(text: &str) -> bool {
    let Some(first) = text.split_whitespace().next() else {
        return false;
    };
    matches!(
        first.to_ascii_lowercase().as_str(),
        "click" | "link" | "callback" | "acctitle" | "accdescr"
    )
}

pub(super) fn mask_spans(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut quote = None;
    let mut tick = false;
    for ch in line.chars() {
        let hide = if tick {
            if ch == '`' {
                tick = false;
            }
            true
        } else if let Some(mark) = quote {
            if ch == mark {
                quote = None;
            }
            true
        } else if ch == '`' {
            tick = true;
            true
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
            true
        } else {
            false
        };
        if hide {
            for _ in 0..ch.len_utf8() {
                out.push(' ');
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub(super) fn quoted(text: &str) -> Option<(String, &str)> {
    let text = text.trim();
    let quote = text.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let rest = &text[quote.len_utf8()..];
    let mut escape = false;
    let mut end = None;
    for (idx, ch) in rest.char_indices() {
        if quote == '"' {
            if escape {
                escape = false;
                continue;
            }
            if ch == '\\' {
                escape = true;
                continue;
            }
        }
        if ch == quote {
            end = Some(idx);
            break;
        }
    }
    let end = end?;
    let raw = &rest[..end];
    let inner = if quote == '"' {
        crate::unescape_double_quoted(raw)
    } else {
        raw.to_owned()
    };
    Some((breaks(&inner), rest[end + quote.len_utf8()..].trim_start()))
}

pub(in crate::structure) fn unquote(text: &str) -> String {
    crate::unquote_yaml(text)
}

pub(in crate::structure) fn breaks(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::new();
    let mut at = 0;
    while at < text.len() {
        let rest = &lower[at..];
        if let Some(body) = text[at..].strip_prefix("\\n") {
            out.push('\n');
            at = text.len() - body.len();
            continue;
        }
        let size = if rest.starts_with("<br/>") {
            5
        } else if rest.starts_with("<br />") {
            6
        } else if rest.starts_with("<br>") {
            4
        } else {
            0
        };
        if size > 0 {
            out.push('\n');
            at += size;
            continue;
        }
        let ch = text[at..].chars().next().unwrap_or('\u{FFFD}');
        out.push(ch);
        at += ch.len_utf8();
    }
    out
}

pub(in crate::structure) fn cut_comment(text: &str) -> String {
    let mut quote = None;
    let mut chars = text.chars().peekable();
    let mut out = String::new();
    while let Some(ch) = chars.next() {
        if let Some(mark) = quote {
            if ch == mark {
                quote = None;
            }
            out.push(ch);
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            out.push(ch);
            continue;
        }
        if ch == '%' && chars.peek() == Some(&'%') {
            break;
        }
        out.push(ch);
    }
    out.trim().to_owned()
}
