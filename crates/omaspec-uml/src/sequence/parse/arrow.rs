//! Message arrow, anchor, slant, and lifecycle parsing for sequence diagrams.

use super::*;

pub(super) enum RawEnd {
    /// A participant, with the name it shows if it is new.
    Name {
        code: String,
        label: Option<String>,
    },
    Edge,
    Short,
}

#[derive(Default)]
pub(super) struct ArrowParts {
    pub(super) left_mark: Mark,
    pub(super) left_head: Head,
    pub(super) right_head: Head,
    pub(super) right_mark: Mark,
    pub(super) dashed: bool,
    pub(super) color: Option<String>,
    pub(super) bold: bool,
}

pub(super) fn plain_arrow() -> Arrow {
    Arrow {
        dashed: false,
        head: Head::Filled,
        tail: Head::None,
        end_mark: Mark::None,
        start_mark: Mark::None,
        color: None,
        bold: false,
    }
}

pub(super) struct RawMessage<'a> {
    pub(super) left: RawEnd,
    pub(super) arrow: ArrowParts,
    pub(super) right: RawEnd,
    /// `(10)` before or after the arrow.
    pub(super) slant: f32,
    /// After the second end: `++` and the like, `: text`.
    pub(super) rest: &'a str,
}

/// Whether a sequence diagram takes `text` for a message, one it draws
/// or one it declines. PlantUML tries the sequence diagram first, so a
/// line between two names that is no message here makes another type.
pub(crate) fn reads_as_message(text: &str) -> bool {
    let text = anchor_of(text).map_or(text, |(_, rest)| rest);
    split_message(text).is_some()
}

/// `{name}` at the start of `text`, Teoz's anchor, and the rest.
pub(super) fn anchor_of(text: &str) -> Option<(&str, &str)> {
    let inner = text.strip_prefix('{')?;
    let close = inner.find('}')?;
    let name = &inner[..close];
    (!name.is_empty() && name.chars().all(is_name_char))
        .then(|| (name, inner[close + 1..].trim_start()))
}

/// A message line taken apart: `None` if `text` does not look like a
/// message, an error if it does but uses something not supported.
pub(super) fn split_message(text: &str) -> Option<Result<RawMessage<'_>, String>> {
    // `[` and `?` touch the arrow; after a participant, a mark needs a
    // space before it.
    let (left, arrow_text, may_mark) = if let Some(rest) = text.strip_prefix('[') {
        (RawEnd::Edge, rest, true)
    } else if let Some(rest) = text.strip_prefix('?') {
        (RawEnd::Short, rest, true)
    } else {
        let (code, label, rest) = message_end(text)?;
        let spaced = rest.starts_with(char::is_whitespace);
        (RawEnd::Name { code, label }, rest.trim_start(), spaced)
    };
    if !matches!(left, RawEnd::Name { .. }) && arrow_text.starts_with(char::is_whitespace) {
        return arrow(arrow_text.trim_start(), true)
            .map(|_| Err("`[` and `?` go right before the arrow, without a space".into()));
    }
    let (before, arrow_text) = match slant(arrow_text) {
        Some((fall, rest)) => (Some(fall), rest),
        None => (None, arrow_text),
    };
    let (arrow, rest) = match arrow(arrow_text, may_mark || before.is_some())? {
        Ok(found) => found,
        Err(reason) => return Some(Err(reason)),
    };
    let (after, rest) = match slant(rest) {
        Some((fall, rest)) => (Some(fall), rest),
        None => (None, rest),
    };
    // As PlantUML takes it: right after a head on the right, or right
    // before one on the left.
    let headed =
        |head: Head, mark: Mark| matches!(head, Head::Filled | Head::Open) && mark == Mark::None;
    let placed = match (&before, &after) {
        (Some(_), Some(_)) => {
            return Some(Err(
                "a slant goes before the arrow or after it, not both".into()
            ));
        }
        (Some(_), None) => headed(arrow.left_head, arrow.left_mark),
        (None, Some(_)) => headed(arrow.right_head, arrow.right_mark),
        (None, None) => true,
    };
    let slant = match (before, after) {
        (Some(Err(reason)), _) | (_, Some(Err(reason))) => return Some(Err(reason)),
        (Some(Ok(fall)), _) | (_, Some(Ok(fall))) => fall,
        (None, None) => 0.0,
    };
    if !placed {
        return Some(Err(SLANT_PLACE.into()));
    }
    // PlantUML draws a slant level between two open heads.
    let slant = if arrow.left_head == Head::Open && arrow.right_head == Head::Open {
        0.0
    } else {
        slant
    };
    let (right, rest) = if let Some(rest) = rest.strip_prefix(']') {
        (RawEnd::Edge, rest)
    } else if let Some(rest) = rest.strip_prefix('?') {
        (RawEnd::Short, rest)
    } else if rest.trim_start().starts_with([']', '?']) {
        return Some(Err(
            "`]` and `?` go right after the arrow, without a space".into()
        ));
    } else {
        match message_end(rest) {
            Some((code, label, rest)) => (RawEnd::Name { code, label }, rest),
            None => return Some(Err("a message needs something at both ends".into())),
        }
    };
    // PlantUML takes `"Long name" as L` only between two participants.
    let named = |end: &RawEnd| matches!(end, RawEnd::Name { .. });
    if slant != 0.0 && !(named(&left) && named(&right)) {
        return Some(Err(SLANT_PLACE.into()));
    }
    let labelled = |end: &RawEnd| matches!(end, RawEnd::Name { label: Some(_), .. });
    if (labelled(&left) || labelled(&right)) && !(named(&left) && named(&right)) {
        return Some(Err(
            "`as` in a message works only between two participants".into()
        ));
    }
    Some(Ok(RawMessage {
        left,
        arrow,
        right,
        slant,
        rest,
    }))
}

/// The most a slanted arrow may fall.
const MOST_SLANT: f32 = 1000.0;

/// Where a slant may stand, as PlantUML takes it.
const SLANT_PLACE: &str = "a slant goes right after a head on the right (`->(10)`) or right before one on the left (`(10)<-`), between two participants";

/// `(10)` at the start of `text`, beside an arrow: how many pixels it
/// falls, and the rest.
fn slant(text: &str) -> Option<(Result<f32, String>, &str)> {
    let inner = text.strip_prefix('(')?;
    let close = inner.find(')')?;
    let digits = &inner[..close];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let fall = digits
        .parse::<f32>()
        .ok()
        .filter(|fall| *fall <= MOST_SLANT)
        .ok_or_else(|| format!("a slant falls {MOST_SLANT} pixels at most"));
    Some((fall, &inner[close + 1..]))
}

/// A participant at one end of a message: `Name` or `"Long name"`, and for
/// one that is new also `"Long name" as L` or `L as "Long name"`. With its
/// code, the name it shows and the rest.
fn message_end(text: &str) -> Option<(String, Option<String>, &str)> {
    let text = text.trim_start();
    let (first, rest) = name(text)?;
    if text.starts_with('"') {
        // `"Long name" as L`: a space after `as`, before it optional.
        if let Some(after) = after_as(rest)
            && after.starts_with(char::is_whitespace)
            && !after.trim_start().starts_with('"')
            && let Some((code, rest)) = name(after)
        {
            return Some((code, Some(first), rest));
        }
    } else if rest.starts_with(char::is_whitespace)
        // `L as "Long name"`: a space before `as`, after it optional.
        && let Some(after) = after_as(rest)
        && after.trim_start().starts_with('"')
        && let Some((label, rest)) = name(after)
    {
        return Some((first, Some(label), rest));
    }
    Some((first, None, rest))
}

/// `text` after spaces and the word `as`, in any case.
fn after_as(text: &str) -> Option<&str> {
    let text = text.trim_start();
    let word = text.get(..2)?;
    word.eq_ignore_ascii_case("as").then(|| &text[2..])
}

/// An arrow at the start of `text`: marks, heads, a body of dashes with an
/// optional `[style]`. `may_mark` says whether an `o` or `x` may come
/// first: after `[` and `?`, or after a space.
fn arrow(text: &str, may_mark: bool) -> Option<Result<(ArrowParts, &str), String>> {
    let bytes = text.as_bytes();
    let mut parts = ArrowParts::default();
    let mut i = 0;
    let mark = |b: u8| if b == b'x' { Mark::Cross } else { Mark::Circle };
    if may_mark
        && matches!(bytes.first(), Some(b'x' | b'o'))
        && matches!(bytes.get(1), Some(b'<' | b'\\' | b'/' | b'-'))
    {
        parts.left_mark = mark(bytes[0]);
        i = 1;
    }
    for (token, head) in [
        ("<<", Head::Open),
        ("<", Head::Filled),
        ("//", Head::UpperOpen),
        ("/", Head::UpperFilled),
        ("\\\\", Head::LowerOpen),
        ("\\", Head::LowerFilled),
    ] {
        if text[i..].starts_with(token) && text[i + token.len()..].starts_with('-') {
            parts.left_head = head;
            i += token.len();
            break;
        }
    }
    if !text[i..].starts_with('-') {
        return None;
    }
    let mut dashes = 0;
    let mut styled = false;
    loop {
        if text[i..].starts_with('-') {
            dashes += 1;
            i += 1;
        } else if text[i..].starts_with('[') && !styled {
            let close = text[i..].find(']')?;
            if let Err(reason) = style(&mut parts, &text[i + 1..i + close]) {
                return Some(Err(reason));
            }
            styled = true;
            i += close + 1;
        } else {
            break;
        }
    }
    parts.dashed |= dashes >= 2;
    for (token, head) in [
        (">>", Head::Open),
        (">", Head::Filled),
        ("\\\\", Head::UpperOpen),
        ("\\", Head::UpperFilled),
        ("//", Head::LowerOpen),
        ("/", Head::LowerFilled),
    ] {
        if text[i..].starts_with(token) {
            parts.right_head = head;
            i += token.len();
            break;
        }
    }
    // A mark touches the head, then a space and a participant follow, or
    // `]` or `?`. `->x: hi` goes to a participant called `x`.
    if parts.right_head != Head::None
        && matches!(bytes.get(i), Some(b'x' | b'o'))
        && bytes
            .get(i + 1)
            .is_some_and(|b| b.is_ascii_whitespace() || matches!(b, b']' | b'?'))
    {
        parts.right_mark = mark(bytes[i]);
        i += 1;
    }
    if parts.left_head == Head::None && parts.right_head == Head::None {
        return None;
    }
    Some(Ok((parts, &text[i..])))
}

/// The inside of `-[…]->`: colors and `dashed`, `dotted`, `bold`, `plain`.
fn style(parts: &mut ArrowParts, inside: &str) -> Result<(), String> {
    for item in inside.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        match item.to_ascii_lowercase().as_str() {
            "dashed" | "dotted" => parts.dashed = true,
            "bold" => parts.bold = true,
            "plain" => {}
            _ if item.starts_with('#') => parts.color = Some(item.to_owned()),
            _ => return Err(format!("the arrow style `{item}` is not supported yet")),
        }
    }
    Ok(())
}

/// One of [`LIFECYCLES`] and an activation color after a message's second
/// end, then `: text`.
pub(super) fn lifecycle(rest: &str) -> Result<(Lifecycle, Option<&str>), String> {
    let mut life = Lifecycle::default();
    let mut rest = rest.trim_start();
    if let Some(&(spec, steps)) = LIFECYCLES.iter().find(|(spec, _)| rest.starts_with(spec)) {
        life.steps = steps;
        rest = rest[spec.len()..].trim_start();
    }
    let (color, after) = leading_color(rest)?;
    life.color = color;
    let rest = after.trim_start();
    if rest.is_empty() {
        return Ok((life, None));
    }
    match rest.strip_prefix(':') {
        Some(text) => Ok((life, Some(text.trim()))),
        None => Err(format!("unexpected `{}` after the message", snippet(rest))),
    }
}

/// `(C,#ADD1B2) Testable`: the spot and what is left of the stereotype.
pub(super) fn spotted(stereotype: &str) -> (Option<Spot>, Option<String>) {
    let (spot, rest) = crate::common::spotted(stereotype);
    (spot.map(|(letter, color)| Spot { letter, color }), rest)
}
