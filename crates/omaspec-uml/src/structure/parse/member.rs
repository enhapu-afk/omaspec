//! Class, enum, object and member line parsing (`+int count`, `{static}`,
//! `{abstract}`, rules, headings and note member lookups).

use super::super::{Dash, Member, Slot};
use super::{RawName, find_arrow, raw_name, split_label};
use crate::Declined;
use crate::common::{keyword, snippet, text_at};

/// Whether `member` is the one a note names: by its quoted words, or by
/// its [`member_name`].
pub(in crate::structure) fn member_is(member: &Member, quoted: bool, wanted: &str) -> bool {
    match member {
        Member::Text { text, .. } if quoted => text.value.contains(wanted),
        Member::Text { text, .. } => member_name(&text.value) == wanted,
        _ => false,
    }
}

/// The name of a member as a note names it: a method's before its `(`,
/// an attribute's before its `:` type (one colon, not a `::` of its type)
/// or after its own type (`int counter`, `std::string name`), its value
/// (`= 0`) and its visibility left out.
pub(super) fn member_name(text: &str) -> &str {
    let head = text.split("<<").next().unwrap_or(text);
    let head = head.split('(').next().unwrap_or(head);
    let head = head.split('=').next().unwrap_or(head);
    let single = head
        .match_indices(':')
        .map(|(at, _)| at)
        .find(|&at| !head[at + 1..].starts_with(':') && !head[..at].ends_with(':'));
    let head = match single {
        Some(at) if !text.contains('(') => &head[..at],
        _ => head,
    };
    head.split_whitespace()
        .last()
        .unwrap_or("")
        .trim_start_matches(['+', '-', '#', '~', '*'])
}

/// What follows a class's visibility before its kind (`-class C`, `#
/// struct S`), as PlantUML reads it: the declaration.
/// The kinds of class a visibility's sign may stand before (`-class C`,
/// `+enum E`), as PlantUML reads them.
pub(crate) const SIGNED_KINDS: [&str; 13] = [
    "class",
    "abstract",
    "interface",
    "enum",
    "protocol",
    "struct",
    "exception",
    "record",
    "dataclass",
    "metaclass",
    "entity",
    "annotation",
    "stereotype",
];

pub(super) fn signed_kind(text: &str) -> Option<&str> {
    let rest = text.strip_prefix(['-', '#', '~', '+'])?.trim_start();
    SIGNED_KINDS
        .iter()
        .any(|word| keyword(rest, word).is_some())
        .then_some(rest)
}

pub(super) fn field_line(text: &str, line: usize) -> Result<Option<(RawName, Member)>, Declined> {
    if find_arrow(text).is_some() {
        return Ok(None);
    }
    let (left, label) = split_label(text);
    let Some(body) = label else {
        return Ok(None);
    };
    if body.is_empty() {
        return Err(Declined::at(line, "a member needs a text"));
    }
    if left.split_whitespace().count() != 1 {
        return Ok(None);
    }
    let mut slot = Slot::Attribute;
    let Some(member) = member_from(body, line, &mut slot)? else {
        return Err(Declined::at(line, "a member needs a text"));
    };
    Ok(Some((raw_name(left, line)?, member)))
}

pub(super) fn member_from(
    text: &str,
    line: usize,
    slot: &mut Slot,
) -> Result<Option<Member>, Declined> {
    // `+{static} count`: the visibility may stand before the marks too,
    // as PlantUML reads it; it is shown before the name all the same.
    let trimmed = text.trim_start();
    let (visibility, marked) = match trimmed.chars().next() {
        Some(v @ ('+' | '-' | '#' | '~')) if trimmed[1..].trim_start().starts_with('{') => {
            (Some(v), &trimmed[1..])
        }
        _ => (None, trimmed),
    };
    // `{field}` and `{method}` say what this member is, before its
    // parentheses, and nothing of the members after it.
    let (mut italic, mut underline, forced, rest) = classifiers(marked, line)?;
    // `{static}` and `{abstract}` may stand anywhere in the member, as
    // PlantUML reads them (`+void {abstract} start()`): taken out, the
    // words around them close up.
    let (rest, (inner_italic, inner_underline)) = marks_within(rest);
    italic |= inner_italic;
    underline |= inner_underline;
    let rest = match visibility {
        Some(v) => format!("{v}{}", rest.trim_start()),
        None => rest,
    };
    let rest = rest.trim();
    if rest.is_empty() {
        return Ok(None);
    }
    if rest.contains(['{', '}']) {
        return Err(Declined::at(
            line,
            format!("`{}` is not supported yet", snippet(text)),
        ));
    }
    if let Some(dash) = rule_of(rest) {
        return Ok(Some(Member::Rule(dash)));
    }
    if let Some(title) = heading_of(rest) {
        return Ok(Some(Member::Heading(text_at(title, line))));
    }
    let use_slot = match forced {
        Some(forced) => forced,
        None if rest.contains('(') => Slot::Method,
        None => *slot,
    };
    Ok(Some(Member::Text {
        text: text_at(rest, line),
        italic,
        underline,
        slot: use_slot,
    }))
}

/// `text` without the `{static}`, `{classifier}` and `{abstract}` marks
/// it holds, in any case, the words around each closed up with one space;
/// whether any made it abstract (italic) and static (underlined).
pub(super) fn marks_within(text: &str) -> (String, (bool, bool)) {
    let (mut italic, mut underline) = (false, false);
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}').map(|at| open + at) else {
            break;
        };
        let word = rest[open + 1..close].trim().to_ascii_lowercase();
        let mark = match word.as_str() {
            "static" | "classifier" => &mut underline,
            "abstract" => &mut italic,
            _ => {
                out.push_str(&rest[..=close]);
                rest = &rest[close + 1..];
                continue;
            }
        };
        *mark = true;
        let before = rest[..open].trim_end();
        out.push_str(before);
        rest = rest[close + 1..].trim_start();
        if !out.is_empty() && !rest.is_empty() && !out.ends_with(char::is_whitespace) {
            out.push(' ');
        }
    }
    out.push_str(rest);
    (out, (italic, underline))
}

pub(super) fn classifiers(
    text: &str,
    line: usize,
) -> Result<(bool, bool, Option<Slot>, &str), Declined> {
    let mut italic = false;
    let mut underline = false;
    let mut forced = None;
    let mut rest = text;
    loop {
        let trimmed = rest.trim_start();
        let Some(body) = trimmed.strip_prefix('{') else {
            return Ok((italic, underline, forced, trimmed));
        };
        let Some(end) = body.find('}') else {
            return Err(Declined::at(line, "a member mark has no `}`"));
        };
        let word = body[..end].trim().to_ascii_lowercase();
        rest = body[end + 1..].trim_start();
        match word.as_str() {
            "static" | "classifier" => underline = true,
            "abstract" => italic = true,
            "field" => forced = Some(Slot::Attribute),
            "method" => forced = Some(Slot::Method),
            "" => {}
            _ => {
                return Err(Declined::at(
                    line,
                    format!("`{{{word}}}` on a member is not supported yet"),
                ));
            }
        }
    }
}

pub(super) fn rule_of(text: &str) -> Option<Dash> {
    let text = text.trim();
    // `...` is words, as PlantUML reads it; `..` and `....` a rule.
    if text.chars().count() < 2 || text == "..." {
        return None;
    }
    if text.chars().all(|c| c == '-' || c == '=') {
        Some(Dash::Solid)
    } else if text.chars().all(|c| c == '.') {
        Some(Dash::Dashed)
    } else if text.chars().all(|c| c == '_') {
        Some(Dash::Solid)
    } else {
        None
    }
}

pub(super) fn heading_of(text: &str) -> Option<&str> {
    let inner = text.trim().strip_prefix("==")?.strip_suffix("==")?.trim();
    (!inner.is_empty()).then_some(inner)
}

pub(super) fn take_quoted(text: &str, line: usize) -> Result<(String, &str), Declined> {
    let rest = text.trim_start();
    let body = rest
        .strip_prefix('"')
        .ok_or_else(|| Declined::at(line, "a note needs a text"))?;
    let Some(end) = body.find('"') else {
        return Err(Declined::at(line, "a note has no closing quote"));
    };
    Ok((body[..end].to_owned(), body[end + 1..].trim()))
}
