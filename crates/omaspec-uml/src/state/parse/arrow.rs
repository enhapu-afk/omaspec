//! Transition arrows, note headers, descriptions, and low-level text scanners.

use super::*;

pub(super) fn transition(text: &str, line: usize) -> Option<Result<RawArrow, Declined>> {
    if let Some(parsed) = bracket_arrow(text, line) {
        return Some(parsed);
    }
    let (start, end) = arrow_run(text)?;
    let run = &text[start..end];
    let left = text[..start].trim();
    let right = text[end..].trim();
    // A label comes after the arrow: `A : text --> B` describes `A`.
    if label_colon(left).is_some() {
        return None;
    }
    if head_marker(text, start, end) {
        return Some(Err(Declined::at(line, "this arrow is not supported yet")));
    }
    let forward = run.contains('>');
    let backward = run.contains('<');
    if forward && backward {
        return Some(Err(Declined::at(
            line,
            "bidirectional arrows are not supported yet",
        )));
    }
    if !forward && !backward {
        return None;
    }
    // `A -left-> B`, `A <-up- B`, with as many dashes as PlantUML takes
    // (`A --left-> B`): the word between them turns the arrow
    // (docs/adr/0027).
    // A word turns the arrow only where it holds on to it, no space
    // between: `A-B --> C` names `A-B`.
    let attached = match forward {
        true => !text[..start].ends_with(char::is_whitespace),
        false => !text[end..].starts_with(char::is_whitespace),
    };
    let word = match forward {
        true => left.rsplit_once('-').map(|(_, word)| word),
        false => right.split_once('-').map(|(word, _)| word),
    }
    .filter(|_| attached);
    if let Some(word) = word
        && !word.is_empty()
        && word.chars().all(|c| c.is_ascii_alphabetic())
        && Toward::of(word).is_none()
    {
        return Some(Err(Declined::refused(
            line,
            format!(
                "`{word}` turns no arrow: PlantUML takes up, down, left and right, and u, d, do, l, le, r and ri"
            ),
        )));
    }
    let (left, right, toward) = match forward {
        true => match left.rsplit_once('-').filter(|_| attached) {
            Some((name, word)) if Toward::of(word).is_some() => {
                let name = name.trim_end_matches('-').trim_end();
                (name, right, Toward::of(word))
            }
            _ => (left, right, None),
        },
        false => match right.split_once('-').filter(|_| attached) {
            Some((word, name)) if Toward::of(word).is_some() => {
                // `A <-up- B` sets B above A, and the transition runs from
                // B: down to A.
                let name = name.trim_start_matches('-').trim_start();
                (left, name, Toward::of(word).map(Toward::opposite))
            }
            _ => (left, right, None),
        },
    };
    let dashes = |run: &str| !run.is_empty() && run.chars().all(|c| c == '-');
    let shaped = match forward {
        true => run.strip_suffix('>').is_some_and(dashes),
        false => run.strip_prefix('<').is_some_and(dashes),
    };
    if !shaped {
        return Some(Err(Declined::at(
            line,
            format!("`{run}` is no arrow for PlantUML, which takes `->`, `-->` or `<--`"),
        )));
    }
    // One dash and no word (`A -> B`) stands the second state beside the
    // first, in its rank, as PlantUML lays it; the states keep the order
    // they are written in, `A <- B` too (docs/adr/0027).
    let toward = toward.or_else(|| {
        (run.matches('-').count() == 1).then_some(match backward {
            true => Toward::Left,
            false => Toward::Right,
        })
    });
    Some(
        raw_arrow(left, right, backward, None, Dash::Solid, false, line)
            .map(|raw| RawArrow { toward, ..raw }),
    )
}

/// A styled arrow, `-[#red]->` or `<-[dashed]-`, with as many dashes as
/// PlantUML takes (`--[#red]-->`), perhaps turned before or after its
/// brackets (`-up[#red]->`, `-[#red]up->`); `None` where the line has
/// none before its label or description, whose words may hold a `[`
/// (`time-out[5s]`).
fn bracket_arrow(text: &str, line: usize) -> Option<Result<RawArrow, Declined>> {
    let before_label = &text[..label_colon(text).unwrap_or(text.len())];
    // The first unquoted `[` right after a dash and perhaps a word: a
    // `[*]` or a `[H]` is no style.
    let mut from = 0;
    let (open, start, backward, first) = loop {
        let open = from + find_unquoted(&before_label[from..], "[")?;
        let before = &text[..open];
        let word = before.len()
            - before
                .trim_end_matches(|c: char| c.is_ascii_alphabetic())
                .len();
        let dashes = &before[..before.len() - word];
        let run = dashes.len() - dashes.trim_end_matches('-').len();
        if run > 0 {
            let rest = &dashes[..dashes.len() - run];
            let backward = rest.ends_with('<');
            let start = rest.len() - usize::from(backward);
            break (open, start, backward, &before[before.len() - word..]);
        }
        from = open + 1;
    };
    let Some(close) = text[open..].find(']').map(|at| open + at) else {
        return Some(Err(Declined::at(line, "an arrow has no end")));
    };
    let inside = &text[open + 1..close];
    let after = &text[close + 1..];
    let word = after.len()
        - after
            .trim_start_matches(|c: char| c.is_ascii_alphabetic())
            .len();
    let second = &after[..word];
    let tail = &after[word..];
    let run = tail.len() - tail.trim_start_matches('-').len();
    let head = tail[run..].starts_with('>');
    let end = match (backward, run > 0, head) {
        (true, _, true) => {
            return Some(Err(Declined::at(
                line,
                "bidirectional arrows are not supported yet",
            )));
        }
        (true, true, false) => close + 1 + word + run,
        (false, true, true) => close + 1 + word + run + 1,
        _ => return Some(Err(Declined::at(line, "an arrow has no end"))),
    };
    let mut toward = None;
    for word in [first, second].into_iter().filter(|word| !word.is_empty()) {
        match Toward::of(word) {
            Some(way) => toward = Some(way),
            None => {
                return Some(Err(Declined::refused(
                    line,
                    format!(
                        "`{word}` turns no arrow: PlantUML takes up, down, left and right, and u, d, do, l, le, r and ri"
                    ),
                )));
            }
        }
    }
    let toward = toward.map(|way| if backward { way.opposite() } else { way });
    let left = text[..start].trim();
    let right = text[end..].trim();
    if label_colon(left).is_some() {
        return None;
    }
    if head_marker(text, start, end) {
        return Some(Err(Declined::at(line, "this arrow is not supported yet")));
    }
    Some(styled(left, right, backward, inside, line).map(|raw| RawArrow { toward, ..raw }))
}

fn styled(
    left: &str,
    right: &str,
    backward: bool,
    inside: &str,
    line: usize,
) -> Result<RawArrow, Declined> {
    let (color, dash, bold) = arrow_style(inside, line)?;
    raw_arrow(left, right, backward, color, dash, bold, line)
}

fn arrow_style(inside: &str, line: usize) -> Result<(Option<String>, Dash, bool), Declined> {
    let mut color = None;
    let mut dash = Dash::Solid;
    let mut bold = false;
    // Hidden whatever else the arrow is written as, before or after it
    // (`-[hidden,dashed]->`), as PlantUML hides it.
    let mut hidden = false;
    for part in inside.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        match part.to_ascii_lowercase().as_str() {
            "dashed" => dash = Dash::Dashed,
            "dotted" => dash = Dash::Dotted,
            "bold" => bold = true,
            "solid" => {}
            "hidden" => hidden = true,
            _ => {
                if color.is_some()
                    || part.contains('=')
                    || part.contains(';')
                    || !part.starts_with('#')
                {
                    return Err(Declined::at(
                        line,
                        format!("the arrow style `{part}` is not supported yet"),
                    ));
                }
                let bare = part.strip_prefix('#').unwrap_or(part);
                if bare.is_empty() {
                    return Err(Declined::at(line, "an arrow color is missing"));
                }
                color = Some(part.to_owned());
            }
        }
    }
    if hidden {
        dash = Dash::Hidden;
    }
    Ok((color, dash, bold))
}

/// The transition between the states written `left` and `right` of the
/// arrow; `backward` when it points left. The label comes after the
/// second state as written.
fn raw_arrow(
    left: &str,
    right: &str,
    backward: bool,
    color: Option<String>,
    dash: Dash,
    bold: bool,
    line: usize,
) -> Result<RawArrow, Declined> {
    let left = end_name(left, line)?;
    let (right, label) = second_end(right, line)?;
    if left.is_empty() || right.is_empty() {
        return Err(Declined::at(line, "a transition needs a state"));
    }
    let (from, to) = match backward {
        true => (right, left),
        false => (left, right),
    };
    Ok(RawArrow {
        from,
        to,
        label,
        color,
        dash,
        bold,
        toward: None,
    })
}

/// The state after the arrow and the label: a colon with a space beside it
/// starts the label (`B:x` is a name), and a stereotype after the name
/// (`B <<fork>>`) changes nothing, as PlantUML draws nothing of it.
fn second_end(raw: &str, line: usize) -> Result<(String, Option<String>), Declined> {
    let raw = raw.trim();
    let (name, label) = match label_colon(raw) {
        Some(at) => {
            let label = transition_label(raw[at + 1..].trim());
            (
                raw[..at].trim(),
                (!label.is_empty()).then(|| label.to_owned()),
            )
        }
        None => (raw, None),
    };
    let name = match name.find("<<") {
        Some(at) if name.ends_with(">>") => name[..at].trim(),
        _ => name,
    };
    Ok((end_name(name, line)?, label))
}

/// A state at a transition's end: `[*]`, a history (`[H]`, `Name[H*]`) or
/// a plain name; PlantUML takes no quotes there.
fn end_name(raw: &str, line: usize) -> Result<String, Declined> {
    let raw = raw.trim();
    if raw.starts_with('"') {
        return Err(Declined::refused(
            line,
            "PlantUML takes no quoted name in a transition; declare it: `state \"Long name\" as Name`",
        ));
    }
    let owner = match history(raw) {
        Some((owner, _)) => owner,
        None if raw == "[*]" => "",
        None => raw,
    };
    if !owner.is_empty() && !plain_name(owner) {
        return Err(not_a_name(raw, line));
    }
    Ok(raw.to_owned())
}

/// A state named in a description: quoted, or plain.
pub(super) fn name_of(raw: &str, line: usize) -> Result<String, Declined> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(String::new());
    }
    if let Some(inner) = raw.strip_prefix('"') {
        let Some(inner) = inner.strip_suffix('"') else {
            return Err(Declined::at(line, "a name has no closing `\"`"));
        };
        if inner.is_empty() || inner.contains('"') {
            return Err(Declined::at(line, "this name is not supported yet"));
        }
        return Ok(inner.to_owned());
    }
    if raw != "[*]" && !plain_name(raw) {
        return Err(not_a_name(raw, line));
    }
    Ok(raw.to_owned())
}

/// Whether PlantUML takes `name` unquoted: letters, digits, `_`, `.` (a
/// state inside another) and `:`.
pub(super) fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | ':'))
}

pub(super) fn not_a_name(raw: &str, line: usize) -> Declined {
    Declined::at(
        line,
        format!(
            "`{}` is no state name for PlantUML, which takes letters, digits, `_`, `.` and `:`",
            snippet(raw)
        ),
    )
}

pub(super) fn description(text: &str, line: usize) -> Option<(Result<String, Declined>, String)> {
    let at = unquoted_colon(text)?;
    let body = text[at + 1..].trim();
    if body.is_empty() {
        return None;
    }
    Some((name_of(text[..at].trim(), line), body.to_owned()))
}

pub(super) struct NoteHead {
    pub(super) side: Side,
    pub(super) target: Option<String>,
    pub(super) color: Option<String>,
    pub(super) label: Option<String>,
    pub(super) one_line: bool,
}

pub(super) fn note_head(text: &str, line: usize) -> Result<NoteHead, Declined> {
    let Some(rest) = keyword(text, "note") else {
        return Err(Declined::at(line, "`note` is not supported yet"));
    };
    let (side, rest) = if let Some((side, rest)) = [
        ("left", Side::Left),
        ("right", Side::Right),
        ("top", Side::Top),
        ("bottom", Side::Bottom),
    ]
    .into_iter()
    .find_map(|(word, side)| {
        keyword(rest, word).map(|r| (side, r)).or_else(|| {
            let tail = rest.get(word.len()..)?;
            (rest[..word.len()].eq_ignore_ascii_case(word) && tail.starts_with(':'))
                .then_some((side, tail))
        })
    }) {
        (side, rest)
    } else if keyword(rest, "over").is_some() {
        return Err(Declined::at(
            line,
            "PlantUML takes `note left of`, `right of`, `top of` or `bottom of` in a state diagram, not `note over`",
        ));
    } else {
        return Err(Declined::at(
            line,
            format!("`note {}` is not supported yet", snippet(rest)),
        ));
    };
    let Some(rest) = keyword(rest, "of") else {
        let rest = rest.trim_start();
        let (color, tail) = if rest.starts_with('#') {
            let word = &rest[..rest.find(char::is_whitespace).unwrap_or(rest.len())];
            let end = match word.find(':') {
                Some(colon) if !crate::color::Inline::written(word) => colon,
                _ => word.len(),
            };
            (Some(rest[..end].to_owned()), rest[end..].trim_start())
        } else {
            (None, rest)
        };
        let (one_line, label) = if let Some(after) = tail.strip_prefix(':') {
            let text = after.trim();
            (true, (!text.is_empty()).then(|| text.to_owned()))
        } else if tail.is_empty() {
            (false, None)
        } else {
            return Err(Declined::at(
                line,
                format!("`{}` is not supported yet", snippet(text)),
            ));
        };
        return Ok(NoteHead {
            side,
            target: None,
            color,
            label,
            one_line,
        });
    };
    let colon = unquoted_colon(rest);
    let one_line = colon.is_some();
    let (target, label) = match colon {
        Some(at) => {
            let label = rest[at + 1..].trim();
            (&rest[..at], (!label.is_empty()).then(|| label.to_owned()))
        }
        None => (rest, None),
    };
    let (raw_target, color) = split_note_color(target.trim());
    let target = name_of(raw_target, line)?;
    if target.is_empty() {
        return Err(Declined::at(line, "a note needs a state"));
    }
    Ok(NoteHead {
        side,
        target: Some(target),
        color,
        label,
        one_line,
    })
}

/// Splits a trailing `#color` or `#fill;line:…` style off a note target.
fn split_note_color(raw: &str) -> (&str, Option<String>) {
    let mut quoted = false;
    let mut split_at = None;
    let bytes = raw.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'"' => quoted = !quoted,
            b'#' if !quoted && i > 0 && bytes[i - 1].is_ascii_whitespace() => {
                split_at = Some(i);
                break;
            }
            _ => {}
        }
    }
    match split_at {
        Some(at) => (raw[..at].trim_end(), Some(raw[at..].trim().to_owned())),
        None => (raw, None),
    }
}

/// How deep in braces `text`, a line of JSON, leaves it, from `depth`;
/// braces in strings do not count.
pub(super) fn braces(text: &str, mut depth: usize) -> usize {
    let mut quoted = false;
    let mut escaped = false;
    for c in text.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '{' | '[' if !quoted => depth += 1,
            '}' | ']' if !quoted => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    depth
}

pub(super) fn refused(text: &str) -> Option<&str> {
    let word = text.split_whitespace().next()?;
    let lower = word.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "skin"
            | "sprite"
            | "newpage"
            | "allowmixing"
            | "hide"
            | "show"
            | "style"
            | "url"
            | "namespace"
            | "package"
            | "class"
            | "interface"
            | "enum"
            | "component"
            | "node"
            | "usecase"
            | "actor"
            | "rectangle"
            | "card"
            | "object"
    )
    .then_some(word)
}

pub(super) fn is_separator(text: &str) -> bool {
    let text = text.trim();
    text.len() >= 2 && text.chars().all(|c| c == '-' || c == '|')
}

/// Whether the arrow at `start..end` of `text` carries a head or a tail
/// (`x->`, `o->`, `->o`): a mark written against the arrow, alone.
/// `X --> Y` is the state `X`.
fn head_marker(text: &str, start: usize, end: usize) -> bool {
    const MARKS: [char; 6] = ['x', 'o', 'X', 'O', '/', '\\'];
    let alone = |c: Option<char>| c.is_none_or(char::is_whitespace);
    let mut before = text[..start].chars().rev();
    let mut after = text[end..].chars();
    let on = |c: Option<char>| c.is_some_and(|c| MARKS.contains(&c));
    (on(before.next()) && alone(before.next())) || (on(after.next()) && alone(after.next()))
}

fn arrow_run(text: &str) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut index = 0;
    let mut quote = false;
    while index < bytes.len() {
        if bytes[index] == b'"' {
            quote = !quote;
            index += 1;
            continue;
        }
        if !quote && matches!(bytes[index], b'-' | b'<' | b'>') {
            let start = index;
            while index < bytes.len() && matches!(bytes[index], b'-' | b'<' | b'>') {
                index += 1;
            }
            let run = &text[start..index];
            if run.contains('-') && (run.contains('<') || run.contains('>')) {
                return Some((start, index));
            }
            continue;
        }
        index += 1;
    }
    None
}

fn find_unquoted(text: &str, needle: &str) -> Option<usize> {
    let mut quote = false;
    let mut index = 0;
    for ch in text.chars() {
        if ch == '"' {
            quote = !quote;
        } else if !quote && text[index..].starts_with(needle) {
            return Some(index);
        }
        index += ch.len_utf8();
    }
    None
}

/// A transition label as PlantUML keeps it. One leading `-` that is not
/// the start of `--` is dropped, and the spaces after it: `-go` and
/// `- left->done` are `go` and `left->done`. `--go` and a lone `-` stay.
pub(super) fn transition_label(label: &str) -> &str {
    match label.strip_prefix('-') {
        Some(rest) if !rest.starts_with('-') && !rest.trim_start().is_empty() => rest.trim_start(),
        _ => label,
    }
}

/// Where a transition's label starts: the first colon with a space beside
/// it. One between two other characters is part of a name (`B:x`), and
/// so is one at the end (`B:`).
pub(super) fn label_colon(text: &str) -> Option<usize> {
    let mut quote = false;
    for (index, ch) in text.char_indices() {
        if ch == '"' {
            quote = !quote;
        } else if !quote && ch == ':' {
            let before = text[..index].chars().next_back();
            let after = text[index + 1..].chars().next();
            if before.is_none_or(char::is_whitespace) || after.is_some_and(char::is_whitespace) {
                return Some(index);
            }
        }
    }
    None
}

/// The colon that starts a declaration's description: none in quotes,
/// nor one of a style's words (`#pink;line:red;text:red`).
pub(super) fn description_colon(text: &str) -> Option<usize> {
    let mut quote = false;
    // Where the word that starts with `#` starts, inside one.
    let mut color: Option<usize> = None;
    let mut before = ' ';
    for (index, ch) in text.char_indices() {
        match ch {
            '"' => quote = !quote,
            _ if quote => {}
            _ if ch.is_whitespace() => color = None,
            '#' if before.is_whitespace() => color = Some(index),
            ':' => {
                let key = color.map_or("", |start| {
                    let word = &text[start..index];
                    word.rsplit([';', '#']).next().unwrap_or("")
                });
                // A style's key in any case (`#BACK:pink`).
                let key = key.to_ascii_lowercase();
                if !["line", "text", "back", "header"].contains(&key.as_str()) {
                    return Some(index);
                }
            }
            _ => {}
        }
        before = ch;
    }
    None
}

fn unquoted_colon(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut quote = false;
    for (index, &byte) in bytes.iter().enumerate() {
        if byte == b'"' {
            quote = !quote;
            continue;
        }
        if !quote && byte == b':' {
            return Some(index);
        }
    }
    None
}
