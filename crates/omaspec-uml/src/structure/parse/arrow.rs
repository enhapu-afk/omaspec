//! Relation lines, arrow tokens, direction qualifiers, cardinalities and
//! inline arrow bracket styles (`-[#red,dashed,thickness=2]->`).

use super::super::{Dash, Head, LineStyle, MidCircle, Shape, Text};
use super::{ArrowBits, BESIDE, RawName, RawRel, raw_name, strip_wrap};
use crate::Declined;
use crate::color::Inline;
use crate::common::snippet;
use crate::source::offset_in;

/// The line `text`, which starts at the byte `at` of the source's line
/// `line`.
pub(super) fn relation(
    text: &str,
    line: usize,
    at: usize,
    classes: bool,
) -> Result<RawRel, Declined> {
    let (lead, label) = split_label(text);
    let (start, end) = find_arrow(lead)
        .ok_or_else(|| Declined::at(line, format!("`{}` is not supported yet", snippet(text))))?;
    let left = lead[..start].trim();
    let arrow = &lead[start..end];
    let right = lead[end..].trim();
    if left.is_empty() || right.is_empty() {
        return Err(Declined::at(line, "a line needs two elements"));
    }
    let (from, from_card, near_style, from_qualifier) = side(left, true, line, classes)?;
    let (to, to_card, style, to_qualifier) = side(right, false, line, classes)?;
    // A qualifier touching the arrow (`A [k]--> B`, `A -->[k] B`), or of
    // no words (`[]`, `[ ]`), is left to PlantUML.
    let touches = (from_qualifier.is_some() && lead[..start].ends_with(']'))
        || (to_qualifier.is_some() && lead[end..].starts_with('['));
    if touches
        || [&from_qualifier, &to_qualifier]
            .iter()
            .any(|q| q.as_ref().is_some_and(|(value, _)| value.is_empty()))
    {
        return Err(Declined::at(
            line,
            "a qualifier written so is not supported yet",
        ));
    }
    if let Some(style) = near_style {
        return Err(Declined::at(
            line,
            format!(
                "a line's own style before it (`{}`) is not supported yet",
                snippet(&style)
            ),
        ));
    }
    let mut arrow = parse_arrow(arrow, line)?;
    // Its words stand amid the line's: where they start is kept.
    let qualifier = |(value, found): (String, Option<usize>), side: &str| Text {
        col: found.map(|found| at + offset_in(text, side) + found),
        value,
        line,
    };
    arrow.qualifiers = [
        from_qualifier.map(|found| qualifier(found, left)),
        to_qualifier.map(|found| qualifier(found, right)),
    ];
    // `A --> B #line:red;line.bold;text:red`: the line's own style, but
    // beside an association's pair, as PlantUML takes it.
    if let Some(style) = style {
        if style.starts_with("##") {
            return Err(Declined::refused(
                line,
                format!("`{}` is no line's style", snippet(&style)),
            ));
        }
        // `header:` changes nothing on a line, as in PlantUML.
        Inline::read(&style).map_err(|err| Declined::at(line, err))?;
        if from.pair().is_none() && to.pair().is_none() {
            arrow.own = Some(style);
        }
    }
    // Where each multiplicity stands: the one before the arrow ends its
    // side, the one after it begins its side. A line turned keeps them
    // where they were written.
    let card = |value: String, side: &str, last: bool| {
        let quoted = format!("\"{value}\"");
        let found_quoted = if last {
            side.rfind(&quoted)
        } else {
            side.find(&quoted)
        };
        let col = match found_quoted {
            Some(found) => Some(at + offset_in(text, side) + found + 1),
            None => {
                let bare = if last {
                    side.rfind(&value)
                } else {
                    side.find(&value)
                };
                bare.map(|found| at + offset_in(text, side) + found)
            }
        };
        Text { col, value, line }
    };
    Ok(RawRel {
        from,
        to,
        from_card: from_card.map(|value| card(value, left, true)),
        to_card: to_card.map(|value| card(value, right, false)),
        arrow,
        label: label.map(str::to_owned),
    })
}

/// A line's own style after its far end, as PlantUML reads it: its color
/// (`#red`, `#line:red`, the first of `#green;line.dashed`), dashed,
/// dotted or bold, and its words' color (`text:red`).
pub(super) fn own_style(
    style: &str,
    (color, dash, bold): (&mut Option<String>, &mut Dash, &mut bool),
    look: &mut LineStyle,
) {
    let Ok(read) = Inline::read(style) else {
        return;
    };
    // The arrow's color first, then `line:`, then a color alone before
    // the rest (`#red;back:green`); `back:` is no line's.
    let parts: Vec<&str> = style
        .trim_start_matches('#')
        .split([';', ','])
        .map(str::trim)
        .collect();
    if color.is_none() {
        let alone = parts
            .first()
            .filter(|part| !part.contains(':') && !part.to_ascii_lowercase().starts_with("line."))
            .map(|part| (*part).to_owned());
        *color = read.line.or(alone);
    }
    // Its `line.…` in place of the arrow's dash, boldness and width: a
    // dash before dots before boldness, whatever their order, and one
    // pixel wide but bold, as PlantUML takes them.
    let kinds: Vec<String> = parts
        .iter()
        .filter_map(|part| {
            part.to_ascii_lowercase()
                .strip_prefix("line.")
                .map(str::to_owned)
        })
        .map(|kind| kind.split(':').next().unwrap_or_default().trim().to_owned())
        .collect();
    let has = |word: &str| kinds.iter().any(|kind| kind == word);
    if !kinds.is_empty() {
        (*dash, *bold) = if has("dashed") {
            (Dash::Dashed, false)
        } else if has("dotted") {
            (Dash::Dotted, false)
        } else {
            (Dash::Solid, has("bold"))
        };
        look.thickness = (!*bold).then_some(1.0);
    }
    if read.text.is_some() {
        look.text = read.text;
    }
}

/// One end of a line: its name, its multiplicity, the line's own style
/// written after it (`#line:red;line.bold`), and its qualifier
/// (`[customerId: long]`) with where its words start in the end's text.
pub(super) type Side_ = (
    RawName,
    Option<String>,
    Option<String>,
    Option<(String, Option<usize>)>,
);

pub(super) fn side(
    text: &str,
    card_last: bool,
    line: usize,
    classes: bool,
) -> Result<Side_, Declined> {
    let mut tokens = tokens_of(text, line)?;
    // `:A:/` and `(U)/`: a business actor or use case.
    let business = tokens.windows(2).position(|pair| {
        pair[1] == "/"
            && (strip_wrap(&pair[0], '(', ')').is_some()
                || strip_wrap(&pair[0], ':', ':').is_some())
    });
    if let Some(at) = business {
        tokens.remove(at + 1);
    }
    // `() "Clipboard"`: the interface a component diagram draws as a
    // circle, `()` before its name.
    // `bar ()- foo`: after the name, beside the line, too.
    let circle = tokens
        .iter()
        .position(|token| token == "()")
        .filter(|&at| at + 1 < tokens.len() || (classes && card_last && at > 0));
    if let Some(at) = circle {
        tokens.remove(at);
    }
    // A style after the line's far end (`(bar) #line:red;line.bold`); a
    // `#` alone is an end the arrow did not take in.
    let style = tokens
        .iter()
        .skip(1)
        .position(|token| token.starts_with('#') && token.len() > 1)
        .map(|at| tokens.remove(at + 1));
    // A qualifier beside the name, on the line's side of it, as PlantUML
    // reads it: right after the first end's name (`Shop [customerId:
    // long] "1" -->`), right before the second's and apart from it (`-->
    // "1" [key] Map`; `[key]Map` is a name). Its words' place in `text`
    // is kept.
    let bracketed =
        |token: &String| token.len() > 1 && token.starts_with('[') && token.ends_with(']');
    let at = match card_last {
        true => (tokens.len() > 1 && bracketed(&tokens[1])).then_some(1),
        false => tokens
            .len()
            .checked_sub(2)
            .filter(|&at| bracketed(&tokens[at]))
            .filter(|&at| {
                let token = tokens[at].as_str();
                text.find(token).is_some_and(|found| {
                    text[found + token.len()..].starts_with(char::is_whitespace)
                })
            }),
    };
    let qualifier = at.map(|at| {
        let token = tokens.remove(at);
        let found = match card_last {
            true => text.rfind(token.as_str()),
            false => text.find(token.as_str()),
        };
        let inner = &token[1..token.len() - 1];
        let lead = inner.len() - inner.trim_start().len();
        (inner.trim().to_owned(), found.map(|found| found + 1 + lead))
    });
    let (mut name, card) = match tokens.as_slice() {
        [name] => (raw_name(name, line)?, None),
        [name, card] if card_last => (raw_name(name, line)?, Some(cardinality(card, line)?)),
        [card, name] if !card_last => (raw_name(name, line)?, Some(cardinality(card, line)?)),
        _ => {
            return Err(Declined::at(
                line,
                format!("`{}` is not supported yet", snippet(text)),
            ));
        }
    };
    if circle.is_some() {
        name.shape = Some(Shape::Lollipop);
    }
    name.business = business.is_some();
    Ok((name, card, style, qualifier))
}

pub(super) fn cardinality(token: &str, line: usize) -> Result<String, Declined> {
    let token = token.trim();
    // What stands beside a name and is no cardinality: a style after the
    // line's ends, or an end the arrow did not take in.
    if token.starts_with('#') {
        return Err(Declined::at(
            line,
            format!(
                "a line's own style (`{}`) is not supported yet",
                snippet(token)
            ),
        ));
    }
    if !token.is_empty() && token.chars().all(|c| "}{|o#x+^<>*".contains(c)) {
        return Err(Declined::at(
            line,
            format!("the line end `{token}` is not drawn yet"),
        ));
    }
    if let Some(quoted) = token
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .filter(|s| !s.is_empty())
    {
        return Ok(quoted.to_owned());
    }
    // An unquoted multiplicity (`1`, `*`, `0..1`, `1..*`) is drawn as well;
    // anything else beside an end is a part of the line not drawn yet.
    let multiplicity = !token.is_empty()
        && token
            .chars()
            .all(|c| c.is_ascii_digit() || "*.,n".contains(c));
    if multiplicity {
        return Ok(token.to_owned());
    }
    Err(Declined::at(
        line,
        format!(
            "`{}` beside a line's end is not supported yet",
            snippet(token)
        ),
    ))
}

pub(super) fn tokens_of(text: &str, line: usize) -> Result<Vec<String>, Declined> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let (start, c) = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '"' || c == '(' || c == '[' || c == ':' {
            let close = match c {
                '"' => '"',
                '(' => ')',
                '[' => ']',
                _ => ':',
            };
            i += 1;
            let mut end = None;
            while i < chars.len() {
                if chars[i].1 == close {
                    end = Some(chars[i].0 + chars[i].1.len_utf8());
                    i += 1;
                    break;
                }
                i += 1;
            }
            let Some(end) = end else {
                return Err(Declined::at(line, "a name is not closed"));
            };
            out.push(text[start..end].to_owned());
            continue;
        }
        i += 1;
        while i < chars.len() {
            let ch = chars[i].1;
            if ch.is_whitespace() {
                break;
            }
            if ch == '<' {
                i += 1;
                while i < chars.len() && chars[i].1 != '>' {
                    i += 1;
                }
                if i < chars.len() {
                    i += 1;
                }
                continue;
            }
            i += 1;
        }
        let end = if i < chars.len() {
            chars[i].0
        } else {
            text.len()
        };
        out.push(text[start..end].to_owned());
    }
    Ok(out)
}

pub(super) fn split_label(text: &str) -> (&str, Option<&str>) {
    let mut quote = false;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (b, c) = chars[i];
        if c == '"' {
            quote = !quote;
            i += 1;
            continue;
        }
        // `:User:` where a name starts is an actor, not the label's colon.
        if !quote
            && c == ':'
            && name_starts_after(&text[..b])
            && let Some(end) = chars[i + 1..].iter().position(|(_, ch)| *ch == ':')
            && end > 0
        {
            i += end + 2;
            continue;
        }
        // `[customerId: long]`, a qualifier or a component's name, holds
        // its colon.
        if !quote
            && c == '['
            && let Some(end) = chars[i + 1..].iter().position(|(_, ch)| *ch == ']')
        {
            i += end + 2;
            continue;
        }
        // Inline `<color:red>` / `<back:…>` tags hold their own colons.
        if !quote
            && c == '<'
            && chars
                .get(i + 1)
                .is_some_and(|(_, ch)| ch.is_ascii_alphabetic() || matches!(ch, '/' | '&' | '$'))
            && let Some(end) = chars[i + 1..].iter().position(|(_, ch)| *ch == '>')
        {
            i += end + 2;
            continue;
        }
        // `#line:red` is a line's own style, not its label.
        // After the space before it, whatever its width (`\u{a0}`).
        let word = text[..b]
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(0, |(at, space)| at + space.len_utf8());
        if !quote && c == ':' && text[word..b].starts_with('#') {
            i += 1;
            continue;
        }
        // `A::count` names a member, not a label: both colons go by.
        if !quote && c == ':' && chars.get(i + 1).is_some_and(|(_, n)| *n == ':') {
            i += 2;
            continue;
        }
        if !quote && c == ':' && chars.get(i + 1).is_none_or(|(_, n)| *n != ':') {
            let label = text[b + 1..].trim();
            return (text[..b].trim(), Some(label));
        }
        i += 1;
    }
    (text.trim(), None)
}

/// Whether a name may start after `before`: at the start of the line or
/// right after an arrow. Elsewhere a colon starts the label, so
/// `A --> B : at 10:30` keeps its time.
pub(super) fn name_starts_after(before: &str) -> bool {
    let mut chars = before.trim_end().chars().rev();
    match chars.next() {
        None | Some('-' | '.' | '>') => true,
        Some('|' | '*' | 'o' | 'O' | 'x' | 'X' | '#' | '+' | '^' | '}' | '{' | '\\' | '/') => {
            matches!(chars.next(), Some('-' | '.'))
        }
        _ => false,
    }
}

pub(super) fn find_arrow(text: &str) -> Option<(usize, usize)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    let mut quote = false;
    // Past a `:` that closes nothing or stands before a space: a label,
    // or a member's words (`A : x : y`); an actor's (`:User:`) is a name.
    let mut words = false;
    while i < chars.len() {
        let (b, c) = chars[i];
        if quote {
            if c == '"' {
                quote = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            quote = true;
            i += 1;
            continue;
        }
        if c == ':' && chars.get(i + 1).is_none_or(|(_, ch)| ch.is_whitespace()) {
            words = true;
        }
        if c == '(' || (c == '[' && !bracket_is_arrow(&chars, i)) || c == ':' {
            let close = match c {
                '(' => ')',
                '[' => ']',
                _ => ':',
            };
            if let Some(end) = chars[i + 1..].iter().position(|(_, ch)| *ch == close) {
                i += end + 2;
                continue;
            }
            words |= c == ':';
        }
        // A dot alone between two names is a dotted line (`A . B`), as
        // one in a name is not (`net.Socket`).
        let lone = c == '.'
            && !words
            && i > 0
            && chars[i - 1].1.is_whitespace()
            && chars.get(i + 1).is_some_and(|(_, ch)| ch.is_whitespace());
        if lone {
            return Some((b, b + 1));
        }
        // A tilde or an equals sign among words is theirs (`A : x = 1`).
        if words && matches!(c, '~' | '=') {
            i += 1;
            continue;
        }
        if arrow_at(&chars, i) {
            return Some((b, consume_arrow(text, &chars, i)));
        }
        i += 1;
    }
    None
}

/// Whether the `[` at `i` is an arrow's own (`-[#red]->`): within the
/// arrow, after its dash; one apart from it is a name's or a qualifier's
/// (`[x-coord] -->`).
pub(super) fn bracket_is_arrow(chars: &[(usize, char)], i: usize) -> bool {
    i > 0
        && matches!(chars[i - 1].1, '-' | '.' | '~' | '=')
        && matches!(
            chars.get(i + 1).map(|(_, c)| *c),
            Some('#' | '-' | '.' | '~' | '=' | '<' | '>' | 'o' | 'O' | 'x' | 'X')
        )
}

pub(super) fn arrow_at(chars: &[(usize, char)], i: usize) -> bool {
    let c = chars[i].1;
    let next = chars.get(i + 1).map(|(_, ch)| *ch);
    match c {
        // A dash, a tilde (dotted) and an equals sign (bold), as PlantUML
        // reads a line's body; a tilde or an equals sign before anything
        // else is a name's (`~/src`).
        '-' => true,
        '~' | '=' => next.is_none_or(|n| {
            n.is_whitespace()
                || matches!(
                    n,
                    '-' | '.'
                        | '~'
                        | '='
                        | '<'
                        | '>'
                        | '|'
                        | '*'
                        | 'o'
                        | 'O'
                        | 'x'
                        | 'X'
                        | '#'
                        | '+'
                        | '^'
                        | '{'
                        | '}'
                        | '['
                        | '('
                        | '0'
                        | '@'
                )
        }),
        '.' => matches!(next, Some('.' | '-' | '~' | '=' | '>')) || dotted_direction(chars, i + 1),
        '<' => {
            matches!(next, Some('-' | '|' | '.' | '>'))
                // A wedge at the line's start (`<<--`).
                || (next == Some('<')
                    && chars
                        .get(i + 2)
                        .is_some_and(|(_, ch)| matches!(ch, '-' | '.' | '~' | '=')))
        }
        // A letter right after a name is the name's (`Dino-->`, `Box-->`),
        // as PlantUML reads it; a mark of another sign is a head there.
        'o' | 'O' => {
            let body = match next {
                Some('|' | '{') => chars.get(i + 2).map(|(_, ch)| *ch),
                other => other,
            };
            matches!(body, Some('-' | '.' | '~' | '='))
                && (i == 0 || chars[i - 1].1.is_whitespace() || chars[i - 1].1 == ']')
        }
        'x' | 'X' => {
            matches!(next, Some('-' | '.' | '~' | '='))
                && (i == 0 || chars[i - 1].1.is_whitespace() || chars[i - 1].1 == ']')
        }
        // A circle at a line's start (`0--`, `0)--`), not a name's digit.
        '0' => {
            let body = match next {
                Some(')') => chars.get(i + 2).map(|(_, ch)| *ch),
                other => other,
            };
            matches!(body, Some('-' | '.' | '~' | '='))
                && (i == 0 || chars[i - 1].1.is_whitespace() || chars[i - 1].1 == ']')
        }
        '}' => {
            let body = match next {
                Some('o' | 'O' | '|') => chars.get(i + 2).map(|(_, ch)| *ch),
                other => other,
            };
            matches!(body, Some('-' | '.' | '~' | '='))
        }
        '|' => {
            let body = match next {
                Some('|' | 'o' | 'O' | '{') => chars.get(i + 2).map(|(_, ch)| *ch),
                _ => None,
            };
            matches!(body, Some('-' | '.' | '~' | '='))
        }
        '*' | '#' | '+' | '^' | '@' => matches!(next, Some('-' | '.' | '~' | '=')),
        _ => false,
    }
}

pub(super) fn consume_arrow(text: &str, chars: &[(usize, char)], mut i: usize) -> usize {
    let start = i;
    // A bracket of the arrow came before.
    let mut bracketed = false;
    while i < chars.len() {
        let c = chars[i].1;
        // A bracket is the arrow's within its body (`-[#red]->`); after its
        // head it is the far end's (`[A] -->[B]`).
        // A bracket is the arrow's where more of the arrow follows it
        // (`-[#red]->`, `-[#red]l->`); else it is the far end's (`[A]
        // -->[B]`, `--[B]`, `-[#red]-[B]`).
        if c == '[' {
            let close = chars[i + 1..].iter().position(|(_, ch)| *ch == ']');
            let more = close.is_some_and(|close| {
                let after = i + close + 2;
                // More body, or after the arrow's first bracket a head
                // (`-[#red]|>`, `-[#red]o`): PlantUML reads none after a
                // second (`-[#red]-[hidden]|>`).
                chars.get(after).is_some_and(|(_, next)| {
                    matches!(next, '-' | '.' | '~' | '=' | '>')
                        || (!bracketed
                            && matches!(
                                next,
                                '|' | 'o' | 'O' | '*' | '+' | '#' | '^' | 'x' | 'X' | '{' | '@'
                            ))
                }) || direction_chars(chars, after).is_some()
            });
            if !more {
                break;
            }
            bracketed = true;
        }
        if c == '[' {
            let Some(end) = chars[i + 1..].iter().position(|(_, ch)| *ch == ']') else {
                break;
            };
            i += end + 2;
            continue;
        }
        // An `o` a name goes on from is the name's (`A --oval`), as
        // PlantUML reads it; an `x` is a cross all the same.
        let named = matches!(c, 'o' | 'O' | '0')
            && chars
                .get(i + 1)
                .is_some_and(|(_, next)| next.is_alphanumeric() || *next == '_');
        // A circle against a box, where the line's body ends (`--0`,
        // `--(0`) or starts (`0--`, `0)--`); its arc `(` before its `0`,
        // `)` after it. Past a head it is the far end's (`-->(0)`, `-->0`),
        // and so is a `(0)` the line ends at (`--(0)`).
        let body = |at: usize| at > 0 && matches!(chars[at - 1].1, '-' | '.' | '~' | '=' | ']');
        let at = |k: usize| chars.get(k).map(|(_, ch)| *ch);
        let arc = match c {
            '(' => {
                body(i)
                    && at(i + 1) == Some('0')
                    && (at(i + 2) != Some(')')
                        || at(i + 3).is_some_and(|n| matches!(n, '-' | '.' | '~' | '=')))
            }
            ')' => {
                i > 0
                    && chars[i - 1].1 == '0'
                    && (i == start + 1
                        || at(i + 1).is_some_and(|n| matches!(n, '-' | '.' | '~' | '=')))
            }
            _ => false,
        };
        if arc {
            i += 1;
            continue;
        }
        if c == '0' && !(i == start || body(i) || (i > 0 && chars[i - 1].1 == '(')) {
            break;
        }
        if !named
            && matches!(
                c,
                '-' | '.'
                    | '~'
                    | '='
                    | '<'
                    | '>'
                    | '*'
                    | 'o'
                    | 'O'
                    | 'x'
                    | 'X'
                    | '|'
                    | '#'
                    | '{'
                    | '}'
                    | '+'
                    | '^'
                    | '0'
                    | '@'
            )
        {
            i += 1;
            continue;
        }
        if let Some(n) = direction_chars(chars, i) {
            i += n;
            continue;
        }
        break;
    }
    if i >= chars.len() {
        text.len()
    } else {
        chars[i].0
    }
}

pub(super) fn parse_arrow(token: &str, line: usize) -> Result<ArrowBits, Declined> {
    // A direction says where the second box goes (docs/adr/0027).
    let toward = direction_word(token);
    let mut rest = token.to_owned();
    let mut loose = false;
    if let Some((word, at)) = &toward {
        loose = at.len() < word.len()
            && !token[at.end..].starts_with(['-', '.', '['])
            && !token[..at.start].ends_with('[');
        rest.replace_range(at.clone(), "");
    }
    let toward = toward.map(|(word, _)| word);
    let from_head = take_prefix(&mut rest, line)?;
    let to_head = take_suffix(&mut rest, line)?;
    // Dots dash a line, tildes dot it, equals signs make it bold, the
    // first winning, as PlantUML reads them (`-~>`, `.~.`, `~=>`): its
    // body's, not what its brackets say (`-[thickness=3]->`).
    let mut body = String::new();
    let mut depth = 0usize;
    for c in rest.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => body.push(c),
            _ => {}
        }
    }
    let mut dash = if body.contains('.') {
        Dash::Dashed
    } else if body.contains('~') {
        Dash::Dotted
    } else {
        Dash::Solid
    };
    let mut bold = body.contains('=') && dash == Dash::Solid;
    let mut hidden = false;
    let mut color = None;
    let mut colors = Vec::new();
    let mut thickness = None;
    while let Some(start) = rest.find('[') {
        let Some(end) = rest.find(']') else {
            return Err(Declined::at(line, "an arrow bracket has no `]`"));
        };
        let inside = rest[start + 1..end].to_owned();
        if inside.trim().eq_ignore_ascii_case("hidden") {
            hidden = true;
        } else {
            apply_bracket(
                &inside,
                (&mut dash, &mut bold, &mut thickness),
                (&mut color, &mut colors),
                line,
            )?;
        }
        rest.replace_range(start..end + 1, "");
    }
    let mut middle = None;
    for (pat, kind) in [
        ("(0)", MidCircle::Both),
        ("(0", MidCircle::SocketFrom),
        ("0)", MidCircle::SocketTo),
        ("0", MidCircle::Ball),
    ] {
        if let Some(pos) = rest.find(pat)
            && pos > 0
            && pos + pat.len() < rest.len()
        {
            middle = Some(kind);
            rest.replace_range(pos..pos + pat.len(), "");
            break;
        }
    }
    if rest.chars().any(|c| !matches!(c, '-' | '.' | '~' | '='))
        || (rest.is_empty() && from_head == Head::None && to_head == Head::None)
    {
        return Err(Declined::at(
            line,
            format!("`{token}` is not a line this diagram draws"),
        ));
    }
    // One dash or dot and no word: the two side by side ([`BESIDE`]).
    let toward = toward.or((rest.chars().count() == 1 && middle.is_none()).then_some(BESIDE));
    Ok(ArrowBits {
        from_head,
        to_head,
        dash,
        bold,
        hidden,
        toward,
        color,
        style: LineStyle {
            thickness,
            text: None,
            colors,
            middle,
        },
        own: None,
        qualifiers: [None, None],
        loose,
        tilde: body.contains('~'),
    })
}

/// `.up.>`, `.left.`: a dotted arrow with its direction. What follows the
/// second dot is a head or the end of the arrow, never more of a name:
/// `com.up.Service` is one name.
pub(super) fn dotted_direction(chars: &[(usize, char)], i: usize) -> bool {
    let Some(n) = direction_chars(chars, i) else {
        return false;
    };
    if chars.get(i + n).is_none_or(|(_, c)| *c != '.') {
        return false;
    }
    let at = |k: usize| chars.get(i + n + k).map(|(_, c)| *c);
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    match at(1) {
        // A head of a letter (`.up.o`, `.up.x`) when no name goes on.
        Some('o' | 'O' | 'x' | 'X') => !word(at(2)),
        c => !word(c),
    }
}

pub(super) fn direction_chars(chars: &[(usize, char)], i: usize) -> Option<usize> {
    if let Some(n) = direction_full(chars, i) {
        return Some(n);
    }
    // The short forms (`-r->`, `-do->`, `--d B`, `-r[#red]->`), as
    // PlantUML reads them: in the arrow's body, after a dash, a dot or its
    // bracket (`-[#red]l->`) and before its head, with a name still to come; `-->D` and `-->d.Foo`
    // end in a name.
    let body = i > 0 && matches!(chars[i - 1].1, '-' | '.' | '~' | '=' | ']');
    ["do", "le", "ri", "d", "l", "r", "u"]
        .into_iter()
        .find(|word| {
            let n = word.len();
            let letters = chars.len() >= i + n
                && word
                    .chars()
                    .enumerate()
                    .all(|(k, letter)| chars[i + k].1.eq_ignore_ascii_case(&letter));
            let goes_on = match chars.get(i + n).map(|(_, c)| *c) {
                Some(c) if c.is_whitespace() => {
                    chars[i + n..].iter().any(|(_, c)| !c.is_whitespace())
                }
                Some(c) => matches!(
                    c,
                    '-' | '.'
                        | '~'
                        | '='
                        | '['
                        | '>'
                        | '|'
                        | '*'
                        | '#'
                        | '{'
                        | '}'
                        | '+'
                        | '^'
                        | '@'
                ),
                None => false,
            };
            body && letters && goes_on
        })
        .map(str::len)
}

pub(super) fn direction_full(chars: &[(usize, char)], i: usize) -> Option<usize> {
    for word in ["down", "left", "right", "up"] {
        let letters: Vec<char> = word.chars().collect();
        if chars.len() < i + letters.len() {
            continue;
        }
        let matches = letters
            .iter()
            .enumerate()
            .all(|(k, letter)| chars[i + k].1.eq_ignore_ascii_case(letter));
        if !matches {
            continue;
        }
        let after = chars.get(i + letters.len()).map(|(_, c)| *c);
        if after.is_none_or(|c| {
            matches!(
                c,
                '-' | '.'
                    | '~'
                    | '='
                    | '<'
                    | '>'
                    | '['
                    | '|'
                    | '*'
                    | 'o'
                    | 'O'
                    | 'x'
                    | 'X'
                    | '#'
                    | '{'
                    | '+'
                    | '^'
                    | '@'
            )
        }) {
            return Some(letters.len());
        }
    }
    None
}

/// The direction an arrow says, and where its letters stand in it:
/// `-up->`, `.left.>`, `-[down]->`, and the short forms `-r->`, `-do->`,
/// as PlantUML reads them; a bracket's words (`[#red]`) are no direction.
pub(super) fn direction_word(arrow: &str) -> Option<(&'static str, std::ops::Range<usize>)> {
    let lower = arrow.to_ascii_lowercase();
    let word = |letters: &str| -> Option<&'static str> {
        Some(match letters {
            "up" | "u" => "up",
            "down" | "do" | "d" => "down",
            "left" | "le" | "l" => "left",
            "right" | "ri" | "r" => "right",
            _ => return None,
        })
    };
    let bytes = lower.as_bytes();
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'[' => depth += 1,
            b']' => depth = depth.saturating_sub(1),
            c if depth == 0 && c.is_ascii_alphabetic() => {
                let start = i;
                while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                    i += 1;
                }
                if let Some(word) = word(&lower[start..i]) {
                    return Some((word, start..i));
                }
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    // `-[down]->`, `-[down,#red]->`: the direction first in the bracket.
    ["up", "down", "left", "right"]
        .into_iter()
        .find_map(|word| {
            let at = lower.find(&format!("[{word}"))? + 1;
            Some((word, at..at + word.len()))
        })
}

pub(super) fn take_prefix(rest: &mut String, line: usize) -> Result<Head, Declined> {
    // A circle against the box, in an arc or alone, Information Engineering
    // cardinality marks, and a narrow filled triangle.
    for (mark, head) in [
        ("0)", Head::Socket),
        ("0", Head::Ball),
        ("@", Head::Dot),
        ("<<", Head::Wedge),
        ("}o", Head::ZeroOrMany),
        ("}O", Head::ZeroOrMany),
        ("o{", Head::ZeroOrMany),
        ("O{", Head::ZeroOrMany),
        ("}|", Head::OneOrMany),
        ("|{", Head::OneOrMany),
        ("|o", Head::ZeroOrOne),
        ("|O", Head::ZeroOrOne),
        ("o|", Head::ZeroOrOne),
        ("O|", Head::ZeroOrOne),
        ("||", Head::ExactlyOne),
    ] {
        if let Some(tail) = rest.strip_prefix(mark) {
            *rest = tail.to_owned();
            return Ok(head);
        }
    }
    let marks = [
        ('#', Head::Square),
        ('x', Head::Cross),
        ('X', Head::Cross),
        ('}', Head::Crowfoot),
        ('+', Head::CirclePlus),
        ('^', Head::Caret),
    ];
    if let Some(&(mark, head)) = marks.iter().find(|(mark, _)| rest.starts_with(*mark)) {
        rest.drain(..mark.len_utf8());
        return Ok(head);
    }
    let _ = line;
    let head = if let Some(tail) = rest.strip_prefix("<|") {
        *rest = tail.to_owned();
        Head::Triangle
    } else if let Some(tail) = rest.strip_prefix('<') {
        *rest = tail.to_owned();
        Head::Arrow
    } else if let Some(tail) = rest.strip_prefix('*') {
        *rest = tail.to_owned();
        Head::DiamondFilled
    } else if rest.starts_with('o') || rest.starts_with('O') {
        *rest = rest[1..].to_owned();
        Head::Diamond
    } else {
        Head::None
    };
    Ok(head)
}

pub(super) fn take_suffix(rest: &mut String, line: usize) -> Result<Head, Declined> {
    // A circle against the box, in an arc or alone, Information Engineering
    // cardinality marks, and a narrow filled triangle.
    for (mark, head) in [
        ("(0", Head::Socket),
        ("0", Head::Ball),
        ("@", Head::Dot),
        (">>", Head::Wedge),
        ("o{", Head::ZeroOrMany),
        ("O{", Head::ZeroOrMany),
        ("}o", Head::ZeroOrMany),
        ("}O", Head::ZeroOrMany),
        ("|{", Head::OneOrMany),
        ("}|", Head::OneOrMany),
        ("o|", Head::ZeroOrOne),
        ("O|", Head::ZeroOrOne),
        ("|o", Head::ZeroOrOne),
        ("|O", Head::ZeroOrOne),
        ("||", Head::ExactlyOne),
    ] {
        if let Some(tail) = rest.strip_suffix(mark) {
            *rest = tail.to_owned();
            return Ok(head);
        }
    }
    let marks = [
        ('#', Head::Square),
        ('x', Head::Cross),
        ('X', Head::Cross),
        ('{', Head::Crowfoot),
        ('+', Head::CirclePlus),
        ('^', Head::Caret),
    ];
    if let Some(&(_, head)) = marks.iter().find(|(mark, _)| rest.ends_with(*mark)) {
        rest.pop();
        return Ok(head);
    }
    let _ = line;
    let head = if let Some(tail) = rest.strip_suffix("|>") {
        *rest = tail.to_owned();
        Head::Triangle
    } else if let Some(tail) = rest.strip_suffix('>') {
        *rest = tail.to_owned();
        Head::Arrow
    } else if let Some(tail) = rest.strip_suffix('*') {
        *rest = tail.to_owned();
        Head::DiamondFilled
    } else if rest.ends_with('o') || rest.ends_with('O') {
        rest.pop();
        Head::Diamond
    } else if let Some(tail) = rest.strip_suffix("<|") {
        *rest = tail.to_owned();
        Head::Triangle
    } else if let Some(tail) = rest.strip_suffix('<') {
        *rest = tail.to_owned();
        Head::Arrow
    } else {
        Head::None
    };
    Ok(head)
}

pub(super) fn apply_bracket(
    inside: &str,
    (dash, bold, thickness): (&mut Dash, &mut bool, &mut Option<f32>),
    (color, colors): (&mut Option<String>, &mut Vec<String>),
    line: usize,
) -> Result<(), Declined> {
    if inside.trim().is_empty() {
        return Err(Declined::at(
            line,
            "an empty arrow bracket is not supported",
        ));
    }
    // Word by word, as PlantUML takes them: each of `bold`, `dashed` and
    // `dotted` in place of the one before and of a width before it;
    // `plain` changes nothing.
    for part in inside.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let lower = part.to_ascii_lowercase();
        // `thickness=4`: the line that wide, as PlantUML draws it.
        // A whole number only, right after the `=`, as PlantUML reads it.
        if let Some(value) = lower.strip_prefix("thickness=") {
            // Digits alone: no sign (`+4`), which PlantUML refuses too.
            let whole = !value.is_empty() && value.chars().all(|c| c.is_ascii_digit());
            if !whole {
                return Err(Declined::refused(
                    line,
                    format!("`[{part}]` names no width"),
                ));
            }
            let width: u16 = value
                .parse()
                .map_err(|_| Declined::at(line, format!("`[{part}]` names no width")))?;
            *thickness = Some(f32::from(width));
            continue;
        }
        match lower.as_str() {
            "dashed" | "dotted" | "bold" => {
                *dash = match lower.as_str() {
                    "dashed" => Dash::Dashed,
                    "dotted" => Dash::Dotted,
                    _ => Dash::Solid,
                };
                *bold = lower == "bold";
                *thickness = None;
            }
            "plain" => {}
            "hidden" => {
                return Err(Declined::at(
                    line,
                    "`hidden` beside another word in an arrow's bracket is not supported yet",
                ));
            }
            _ if part.contains(';') => {
                let list: Vec<&str> = part.split(';').map(str::trim).collect();
                if list
                    .iter()
                    .any(|c| c.is_empty() || !crate::color::parse(c).is_ok_and(|p| p.is_some()))
                {
                    return Err(Declined::at(
                        line,
                        format!("`[{part}]` on an arrow is not supported yet"),
                    ));
                }
                *color = Some(list[0].to_owned());
                *colors = list[1..].iter().map(|&c| c.to_owned()).collect();
            }
            _ if crate::color::parse(part).is_ok() => {
                *color = Some(part.to_owned());
                colors.clear();
            }
            _ => {
                return Err(Declined::at(
                    line,
                    format!("`[{part}]` on an arrow is not supported yet"),
                ));
            }
        }
    }
    Ok(())
}
