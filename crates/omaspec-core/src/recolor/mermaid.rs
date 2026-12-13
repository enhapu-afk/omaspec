//! Mermaid's boxes: a `style Name fill:#…` line in a flowchart, a state,
//! class, ER or block diagram, its other properties kept; in a C4 diagram
//! the `$bgColor` of an `UpdateElementStyle` line.

use std::ops::Range;

use super::{Edit, Target, covering, indent_of, newline, split_newline};
use crate::project::key;
use crate::text::{line_ranges, re};

/// A line after the last line of the diagram, as deep as that one; a
/// comment at the end stays the end.
fn appended(code: &str, text: &str) -> Result<Edit, String> {
    let last = line_ranges(code)
        .into_iter()
        .rfind(|range| {
            let line = code[range.clone()].trim();
            !line.is_empty() && !line.starts_with("%%")
        })
        .ok_or("an empty diagram")?;
    let (line, line_break) = split_newline(&code[last.clone()]);
    let indent = indent_of(line);
    let indent = if indent.is_empty() { "  " } else { indent };
    let nl = newline(code);
    // A last line without a break gets one first.
    let lead = if line_break.is_empty() { nl } else { "" };
    Ok((last.end..last.end, format!("{lead}{indent}{text}{nl}")))
}

pub(super) fn style(code: &str, name: &str, color: Option<&str>) -> Result<Edit, String> {
    let wanted = key(name);
    for range in line_ranges(code) {
        let (line, _) = split_newline(&code[range.clone()]);
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix("style") else {
            continue;
        };
        if !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let rest = rest.trim_start();
        let (ids, props) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        if ids.contains(',') || key(ids) != wanted {
            continue;
        }
        let mut kept: Vec<&str> = props
            .split(',')
            .map(str::trim)
            .filter(|prop| !prop.is_empty() && !prop.starts_with("fill:"))
            .collect();
        let fill = color.map(|color| format!("fill:{color}"));
        if let Some(fill) = &fill {
            kept.insert(0, fill);
        }
        if kept.is_empty() {
            // The line held the fill alone: it goes.
            return Ok((range, String::new()));
        }
        let new = format!("{}style {ids} {}", indent_of(line), kept.join(","));
        if new == line {
            return Err(format!("{name} has that color already"));
        }
        return Ok(super::minimal_edit(range.start, line, &new));
    }
    let Some(color) = color else {
        return Err(format!("{name} has no color of its own"));
    };
    appended(code, &format!("style {name} fill:{color}"))
}

/// The name a line of an ER diagram starts with: a word, or in quotes.
fn entity_name(text: &str) -> Option<&str> {
    if let Some(inner) = text.strip_prefix('"') {
        return inner.find('"').map(|end| &inner[..end]);
    }
    let end = text
        .find(|c: char| c.is_whitespace() || matches!(c, '{' | '[' | ':' | '|' | '}'))
        .unwrap_or(text.len());
    (end > 0).then(|| &text[..end])
}

/// The entity of an ER diagram the caret is on: its name in a
/// relationship, or anywhere in its block of attributes.
pub(super) fn entity_at(code: &str, row: usize, col: usize) -> Option<Target> {
    const WORDS: [&str; 8] = [
        "erDiagram",
        "style",
        "classDef",
        "class",
        "direction",
        "title",
        "accTitle",
        "accDescr",
    ];
    let named = |name: &str| Some(Target::Named(name.to_owned()));
    let mut block: Option<&str> = None;
    for (no, line) in code.split('\n').enumerate() {
        let text = line.trim();
        if let Some(name) = block {
            if no == row {
                return named(name);
            }
            if text.starts_with('}') {
                block = None;
            }
            continue;
        }
        let first = text.split_whitespace().next().unwrap_or("");
        if text.is_empty() || text.starts_with("%%") || WORDS.contains(&first) {
            if no == row {
                return None;
            }
            continue;
        }
        let name = entity_name(text);
        if text.ends_with('{') && !text.contains("--") && !text.contains("..") {
            if no == row {
                return name.and_then(named);
            }
            block = name;
            continue;
        }
        if no == row {
            // `A ||--o{ B : label`: the one the caret is on, else the first.
            let head = text.split(" : ").next().unwrap_or(text);
            let mut words = head.split_whitespace();
            let (a, _, b) = (words.next(), words.next(), words.next());
            let names = [a, b].into_iter().flatten().map(|n| n.trim_matches('"'));
            return covering(line, col, names).or(name).and_then(named);
        }
    }
    None
}

/// A macro call of a C4 diagram: its name in lower case and its first
/// argument.
fn c4_call(line: &str) -> Option<(String, &str)> {
    let caps = re!(r#"^\s*([A-Za-z_][A-Za-z0-9_]*)\s*\(\s*"?([^,)"\s]+)"#).captures(line)?;
    Some((caps[1].to_ascii_lowercase(), caps.get(2)?.as_str()))
}

fn c4_style(name: &str) -> bool {
    matches!(
        name,
        "updateelementstyle" | "update_el_style" | "updateelstyle"
    )
}

/// Whether the macro `name` draws a box: a person, a system, a container,
/// a boundary. Not a relationship or a change to one.
fn c4_box(name: &str) -> bool {
    !["rel", "birel", "update", "add", "show", "hide", "lay"]
        .iter()
        .any(|word| name.starts_with(word))
}

/// The element of a C4 diagram the caret is on: on its own line, or its
/// alias in a relationship.
pub(super) fn c4_at(code: &str, row: usize, col: usize) -> Option<Target> {
    let line = code.split('\n').nth(row)?.trim_end_matches('\r');
    let col = col.min(line.len());
    match c4_call(line) {
        Some((name, alias)) if c4_box(&name) || c4_style(&name) => {
            return Some(Target::Named(alias.to_owned()));
        }
        _ => {}
    }
    let aliases: Vec<&str> = code
        .lines()
        .filter_map(c4_call)
        .filter(|(name, _)| c4_box(name))
        .map(|(_, alias)| alias)
        .collect();
    covering(line, col, aliases).map(|alias| Target::Named(alias.to_owned()))
}

/// The arguments between the brackets of a call, split at the commas
/// outside quotes: each with its range in `line`.
fn arguments(line: &str) -> Option<(Range<usize>, Vec<Range<usize>>)> {
    let open = line.find('(')?;
    let close = line.rfind(')')?;
    let mut out = Vec::new();
    let mut quoted = false;
    let mut start = open + 1;
    for (at, c) in line[..close]
        .char_indices()
        .skip_while(|(at, _)| *at <= open)
    {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => {
                out.push(start..at);
                start = at + 1;
            }
            _ => {}
        }
    }
    out.push(start..close);
    Some((open + 1..close, out))
}

pub(super) fn c4(code: &str, name: &str, color: Option<&str>) -> Result<Edit, String> {
    for range in line_ranges(code) {
        let (line, _) = split_newline(&code[range.clone()]);
        match c4_call(line) {
            Some((call, alias)) if c4_style(&call) && alias == name => {}
            _ => continue,
        }
        let Some((inside, args)) = arguments(line) else {
            continue;
        };
        let mut texts: Vec<String> = args
            .iter()
            .map(|a| line[a.clone()].trim().to_owned())
            .collect();
        let is_named = |text: &str| text.starts_with('$');
        let named = texts.iter().position(|text| {
            text.split('=')
                .next()
                .is_some_and(|k| k.trim().eq_ignore_ascii_case("$bgcolor"))
        });
        let positional = (texts.len() > 1 && !is_named(&texts[1])).then_some(1);
        match (named.or(positional), color) {
            (Some(at), Some(color)) if is_named(&texts[at]) => {
                texts[at] = format!("$bgColor=\"{color}\"");
            }
            (Some(at), Some(color)) => {
                texts[at] = if texts[at].starts_with('"') {
                    format!("\"{color}\"")
                } else {
                    color.to_owned()
                };
            }
            (Some(at), None) => {
                if !is_named(&texts[at]) && texts.get(at + 1).is_some_and(|next| !is_named(next)) {
                    return Err(format!(
                        "the style of {name} holds more than its color; change it in the source"
                    ));
                }
                texts.remove(at);
            }
            (None, Some(color)) => texts.push(format!("$bgColor=\"{color}\"")),
            (None, None) => return Err(format!("{name} has no color of its own")),
        }
        if texts.len() <= 1 {
            // The line held the color alone: it goes.
            return Ok((range, String::new()));
        }
        let new = format!(
            "{}{}{}",
            &line[..inside.start],
            texts.join(", "),
            &line[inside.end..]
        );
        if new == line {
            return Err(format!("{name} has that color already"));
        }
        return Ok(super::minimal_edit(range.start, line, &new));
    }
    let Some(color) = color else {
        return Err(format!("{name} has no color of its own"));
    };
    appended(
        code,
        &format!("UpdateElementStyle({name}, $bgColor=\"{color}\")"),
    )
}

/// Source-level fallback for Mermaid flowcharts, state, class, and block
/// diagrams: finds the box/node/subgraph/class ID at `row`/`col` when the
/// caret is on an ID, declaration keyword, `style` line, or inside a node's
/// formatted/multi-line label.
pub(super) fn style_at(code: &str, row: usize, col: usize) -> Option<Target> {
    const SKIP: &[&str] = &[
        "flowchart",
        "graph",
        "statediagram",
        "statediagram-v2",
        "classdiagram",
        "classdiagram-v2",
        "block-beta",
        "block",
        "direction",
        "classdef",
        "linkstyle",
        "end",
        "title",
        "acctitle",
        "accdescr",
        "note",
        "click",
        "columns",
        "space",
    ];
    let line = code.split('\n').nth(row)?.trim_end_matches('\r');
    let col = col.min(line.len());
    let trimmed = line.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("%%")
        || trimmed.starts_with("```")
        || trimmed == "---"
        || trimmed == "}"
        || trimmed == "--"
    {
        return None;
    }
    let first = trimmed.split_whitespace().next().unwrap_or("");
    let first_lower = first.to_ascii_lowercase();
    if SKIP.contains(&first_lower.as_str()) {
        return None;
    }
    // `style ID fill:#...`
    if first_lower == "style" {
        let rest = trimmed[first.len()..].trim_start();
        let id = rest.split_whitespace().next()?;
        if !id.is_empty() && !id.contains(',') {
            return Some(Target::Named(id.to_owned()));
        }
        return None;
    }
    // `subgraph ID [Title]` or `subgraph ID`
    if first_lower == "subgraph" {
        let rest = trimmed[first.len()..].trim_start();
        if rest.starts_with('"') {
            return None;
        }
        let id = rest
            .split(|c: char| c.is_whitespace() || matches!(c, '[' | '(' | '{'))
            .next()?;
        return (!id.is_empty()).then(|| Target::Named(id.to_owned()));
    }
    // `state "Label" as ID` / `state ID {` / `state ID`
    if first_lower == "state" {
        let rest = trimmed[first.len()..].trim_start();
        if let Some(after_quote) = rest.strip_prefix('"')
            && let Some(end) = after_quote.find('"')
        {
            let tail = after_quote[end + 1..].trim_start();
            let after_as = tail
                .get(..2)
                .filter(|w| w.eq_ignore_ascii_case("as"))
                .map(|_| tail[2..].trim_start())?;
            let id = after_as
                .split(|c: char| c.is_whitespace() || matches!(c, '{' | '<' | ':'))
                .next()?;
            return (!id.is_empty()).then(|| Target::Named(id.to_owned()));
        }
        let id = rest
            .split(|c: char| c.is_whitespace() || matches!(c, '{' | '<' | ':'))
            .next()?;
        return (!id.is_empty()).then(|| Target::Named(id.to_owned()));
    }
    // `class Name` / `class Name {` (but not `class A,B styleName` which assigns a class)
    if first_lower == "class" {
        let rest = trimmed[first.len()..].trim_start();
        let mut words = rest.split_whitespace();
        let id = words.next()?;
        let next = words.next();
        if !id.is_empty() && !id.contains(',') && matches!(next, None | Some("{")) {
            let id = id.trim_end_matches('{');
            return (!id.is_empty()).then(|| Target::Named(id.to_owned()));
        }
        return None;
    }
    // State description `ID : text` (no arrow before `:`).
    if let Some((left, _)) = trimmed.split_once(':') {
        let head = left.trim();
        if !head.is_empty()
            && !head.contains("->")
            && !head.contains("--")
            && !head.contains("..")
            && head
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
        {
            return Some(Target::Named(head.to_owned()));
        }
    }
    // Flowchart / state / class edge or node line: scan `ID` or `ID[...]` / `ID(...)` / `ID{...}` / `ID@{...}` spans.
    let mut best: Option<(usize, usize, &str)> = None;
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        // Skip quoted strings and edge labels `|...|` not attached to a node.
        if b == b'"' {
            i += 1;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            continue;
        }
        if b == b'|' {
            i += 1;
            while i < bytes.len() && bytes[i] != b'|' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-'))
            {
                // Stop before an arrow like `-->` or `---` or `-.->`.
                if bytes[i] == b'-'
                    && bytes
                        .get(i + 1)
                        .is_some_and(|&n| matches!(n, b'-' | b'>' | b'.'))
                {
                    break;
                }
                i += 1;
            }
            let id = &line[start..i];
            let mut end = i;
            // Include attached shape delimiters `[...]`, `(...)`, `{...}`, `@{...}`.
            let shape_open = match bytes.get(end) {
                Some(b'@') if bytes.get(end + 1) == Some(&b'{') => {
                    end += 1;
                    Some((b'{', b'}'))
                }
                Some(b'[') => Some((b'[', b']')),
                Some(b'(') => Some((b'(', b')')),
                Some(b'{') => Some((b'{', b'}')),
                _ => None,
            };
            if let Some((open, close)) = shape_open {
                let mut depth = 0usize;
                let mut quoted = false;
                while end < bytes.len() {
                    let c = bytes[end];
                    if c == b'"' {
                        quoted = !quoted;
                    } else if !quoted {
                        if c == open {
                            depth += 1;
                        } else if c == close {
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                end += 1;
                                break;
                            }
                        }
                    }
                    end += 1;
                }
                i = end;
            }
            // Skip `:::className` suffix.
            if line[i..].starts_with(":::") {
                i += 3;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-'))
                {
                    i += 1;
                }
            }
            if start <= col && col <= end {
                best = Some((start, end, id));
                break;
            }
            continue;
        }
        i += 1;
    }
    best.map(|(_, _, id)| Target::Named(id.to_owned()))
}
