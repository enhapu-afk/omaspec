//! Structure diagram detection (`is_structure`, `described`, `mixing`,
//! `class_only`) distinguishing class, component, use case, deployment and
//! object diagrams from sequence, state and activity diagrams.

use super::super::{Shape, hide};
use super::{
    arrow::{find_arrow, relation},
    decl::{leading_shape, phrase},
    described,
    member::signed_kind,
    names_an_end,
};
use crate::common::{brace_delta, keyword, squeezed_eq};
use crate::source::Line;

/// Whether the lines of an `@startuml` diagram are a class, component,
/// use case, deployment or object diagram.
///
/// A sequence keyword (`participant`, `alt`, …) wins, so a login with
/// `actor` and `database` stays a sequence diagram. An activity or a state
/// diagram is detected before this and wins when both match.
pub fn is_structure(lines: &[Line]) -> bool {
    let mut depth: usize = 0;
    let mut saw = false;
    for line in lines {
        let text = line.text;
        if is_note_header(text) {
            continue;
        }
        if depth > 0 {
            depth = depth.saturating_add_signed(brace_delta(text));
            continue;
        }
        if sequence_line(text) {
            return false;
        }
        if marks_structure(text) {
            saw = true;
        }
        depth = depth.saturating_add_signed(brace_delta(text));
    }
    saw
}

pub(super) fn is_note_header(text: &str) -> bool {
    let Some(rest) = keyword(text, "note")
        .or_else(|| keyword(text, "rnote"))
        .or_else(|| keyword(text, "hnote"))
    else {
        return false;
    };
    let head = text[..text.len() - rest.len()].trim_end();
    if names_an_end(text, head) {
        return false;
    }
    let mut after = rest.trim_start();
    loop {
        if let Some(next) = after.strip_prefix('#') {
            let end = next.find(char::is_whitespace).unwrap_or(next.len());
            after = next[end..].trim_start();
        } else if let Some(next) = after.strip_prefix("<<")
            && let Some(close) = next.find(">>")
        {
            after = next[close + 2..].trim_start();
        } else {
            break;
        }
    }
    if after.starts_with('"') {
        return find_arrow(text).is_none();
    }
    super::side_of(after).is_some()
        || keyword(after, "over").is_some()
        || keyword(after, "across").is_some()
        || keyword(after, "as").is_some()
        || keyword(after, "on").is_some_and(|tail| {
            tail.get(..4)
                .is_some_and(|w| w.eq_ignore_ascii_case("link"))
                && matches!(
                    tail[4..].chars().next(),
                    None | Some(' ' | '\t' | ':' | '#')
                )
        })
}

/// A line that only a sequence diagram writes. `actor` and `database` are
/// not here: a use case and a deployment diagram use them too. A keyword
/// before an arrow is a name, as PlantUML reads it: `Box <|-- Crate`
/// relates a class named Box, `Loop -> Bob` a participant named Loop.
pub(super) fn sequence_line(text: &str) -> bool {
    if text.starts_with("==") || text.starts_with("|||") || text.starts_with("...") {
        return true;
    }
    if text.strip_prefix('[').is_some_and(inner_is_arrow) {
        return true;
    }
    [
        "participant",
        "autonumber",
        "activate",
        "deactivate",
        "destroy",
        "return",
        "alt",
        "opt",
        "loop",
        "par",
        "break",
        "critical",
        "box",
        "create",
    ]
    .iter()
    .any(|word| keyword(text, word).is_some() && find_arrow(text).is_none())
        || keyword(text, "ref")
            .is_some_and(|rest| keyword(rest, "over").is_some() || rest.is_empty())
}

pub(super) fn marks_structure(text: &str) -> bool {
    // A box whose words stand in quotes over several lines (`database
    // DB1 as "`): no sequence diagram writes a participant so.
    if matches!(described::opening(text), Some(described::Opening::Quote(_))) {
        return true;
    }
    // A use case's actor alone (`:First Actor:`, `:Actor: as A`), or
    // declared with one (`actor :Last actor: as P`), and a use case
    // whatever follows the word, a description over several lines too.
    if let Some(end) = actor_span(text) {
        let rest = text[end..].trim_start();
        // `:A:/`: a business actor.
        let rest = rest.strip_prefix('/').map_or(rest, str::trim_start);
        if rest.is_empty()
            || keyword(rest, "as").is_some()
            || rest.starts_with("<<")
            || rest.starts_with('#')
            || rest.starts_with("[[")
        {
            return true;
        }
    }
    if keyword(text, "actor").is_some_and(|rest| rest.starts_with(':'))
        || keyword(text, "usecase").is_some()
        || keyword(text, "action").is_some_and(|rest| !rest.is_empty())
    {
        return true;
    }
    // A class with its visibility before it (`-class "Private" {`).
    if signed_kind(text).is_some() {
        return true;
    }
    if relation_shaped(text) {
        return true;
    }
    let lead = before_label(text);
    // `actor`, `database`, `boundary`, `control` and `collections` are
    // sequence participants as well. They are drawn here once the
    // diagram is a structure diagram, but a line of only those does not
    // make it one; a business actor does (`actor/ A`). `map`, `json` and
    // `port` do: the parser then declines them, and the Java PlantUML
    // draws them.
    if phrase(&lead, "actor/").is_some_and(|rest| !rest.is_empty()) {
        return true;
    }
    if let Some((shape, _, rest)) = leading_shape(&lead)
        && !rest.is_empty()
        && !matches!(
            shape,
            Shape::Actor | Shape::Database | Shape::Collections | Shape::Robust(_)
        )
        // An entity is a participant of a sequence diagram too; one with
        // a body is a class.
        && (shape != Shape::Entity || rest.ends_with('{'))
    {
        return true;
    }
    if ["map", "json", "port", "portin", "portout", "archimate"]
        .iter()
        .any(|word| keyword(&lead, word).is_some_and(|rest| !rest.is_empty()))
    {
        return true;
    }
    // A sequence diagram has no `together`.
    if squeezed_eq(text, "together{") {
        return true;
    }
    if let Some(inner) = starts_wrapped(&lead, '(', ')')
        && inner != "*"
    {
        return true;
    }
    if ends_wrapped(&lead, '(', ')') {
        return true;
    }
    if let Some(inner) = starts_wrapped(&lead, '[', ']')
        && !inner_is_arrow(inner)
    {
        return true;
    }
    ends_wrapped(&lead, '[', ']') || relation_only(text) || hide::marks_structure(text)
}

/// A line between two names whose ends no message has: `#--`, `x--`,
/// `}--`, `+--`, `^--` of a class diagram and an entity relationship's
/// crow's feet (`}|..||`, `|o--o{`). The structure parser says which of
/// them it draws.
pub(super) fn relation_shaped(text: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    let [left, arrow, right, ..] = words[..] else {
        return false;
    };
    let named =
        |word: &str| word.starts_with(|c: char| c.is_alphanumeric() || c == '"' || c == '_');
    let body = arrow.trim_matches(|c: char| "<>|o*#x}{+^".contains(c));
    named(left)
        && named(right)
        && body.len() >= 2
        && (body.chars().all(|c| c == '-') || body.chars().all(|c| c == '.'))
        && body.len() < arrow.len()
        && arrow.chars().any(|c| "|o#x}{+^".contains(c))
        && !crate::sequence::reads_as_message(text)
}

/// A line between two names that no sequence diagram writes:
/// `Usuario <|-- Cliente`, `A *-- B`, `A .. B`. PlantUML tries the
/// sequence diagram first and reads such a line as a class diagram's.
pub(super) fn relation_only(text: &str) -> bool {
    find_arrow(text).is_some()
        && !crate::sequence::reads_as_message(text)
        && relation(text, 0, 0, true).is_ok()
}

/// The part of a line before `: label`. `:User:` is a name, not a label;
/// colons inside `[…]` or inline `<color:…>` tags are not label colons.
pub(super) fn before_label(text: &str) -> String {
    let mut quote = false;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    if let Some(end) = actor_span(text) {
        let mut out = String::from("A");
        out.push_str(&text[end..]);
        return before_label(&out);
    }
    let mut i = 0;
    while i < chars.len() {
        let (b, c) = chars[i];
        if c == '"' {
            quote = !quote;
            i += 1;
            continue;
        }
        if !quote
            && c == '['
            && let Some(end) = chars[i + 1..].iter().position(|(_, ch)| *ch == ']')
        {
            i += end + 2;
            continue;
        }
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
        if !quote && c == ':' && chars.get(i + 1).is_none_or(|(_, n)| *n != ':') {
            return text[..b].trim_end().to_owned();
        }
        i += 1;
    }
    text.to_owned()
}

pub(super) fn actor_span(text: &str) -> Option<usize> {
    let rest = text.strip_prefix(':')?;
    let end = rest.find(':')?;
    if end == 0 {
        return None;
    }
    Some(end + 2)
}

/// What `text` starts with between `open` and `close`: `Login` in
/// `(Login) -- User`.
pub(super) fn starts_wrapped(text: &str, open: char, close: char) -> Option<&str> {
    let rest = text.trim().strip_prefix(open)?;
    let inner = &rest[..rest.find(close)?];
    (!inner.is_empty()).then_some(inner)
}

pub(super) fn ends_wrapped(text: &str, open: char, close: char) -> bool {
    let text = text.trim_end();
    let Some(start) = text.rfind(open) else {
        return false;
    };
    if start == 0 {
        return false;
    }
    let inner = text[start + open.len_utf8()..].strip_suffix(close);
    let Some(inner) = inner else {
        return false;
    };
    let before = text.as_bytes()[start - 1];
    (before.is_ascii_whitespace() || matches!(before, b'>' | b'-' | b'.'))
        && !inner.is_empty()
        && inner != "*"
        && !inner_is_arrow(inner)
}

/// Whether what follows a `[` is an arrow, as in `[-> A` or `[o-> A`, not
/// a name, as in `[Order]`.
pub(super) fn inner_is_arrow(inner: &str) -> bool {
    let inner = inner.trim_start();
    let inner = inner.strip_prefix(['o', 'O', 'x', 'X']).unwrap_or(inner);
    if inner.starts_with('-') {
        return true;
    }
    let Some(after) = inner.strip_prefix('<') else {
        return false;
    };
    // Sequence incoming arrows `[<-`, `[<<-`, `[</-`, `[<\-`, not markup tags
    // like `[<color:red>Web</color>]` or `[<b>Box</b>]`.
    after.starts_with(['-', '<', '/', '\\'])
}

/// Whether `lines` hold what only PlantUML's description diagrams have,
/// as PlantUML tells one from a class diagram: a component, a use case,
/// an actor, a node or their kin declared alone (`node N`; a block,
/// `node N {`, is a class diagram's package), or a box in brackets
/// (`[Web Server]`, `(Use it)`, `:Main Admin:`) alone on its line or at a
/// line's end, not in a label. A class called `Node` is no node
/// (`Node --> Edge`, `Node : name`). Under `allowmixing` a class diagram
/// holds them all.
pub(in crate::structure) fn is_described(lines: &[Line]) -> bool {
    if mixing(lines) {
        return false;
    }
    // Words in brackets or quotes over several lines (`component c [`)
    // make none: PlantUML reads a class diagram where nothing else does,
    // the box drawn in it as in a description diagram.
    /// What a class diagram never declares alone.
    const LEAVES: [&str; 28] = [
        "action",
        "process",
        "component",
        "usecase",
        "actor",
        "node",
        "cloud",
        "frame",
        "folder",
        "storage",
        "artifact",
        "card",
        "file",
        "stack",
        "hexagon",
        "agent",
        "queue",
        "database",
        "boundary",
        "control",
        "person",
        "collections",
        "port",
        "portin",
        "portout",
        "rectangle",
        "label",
        "archimate",
    ];
    /// What a class diagram takes as a package neither: no container.
    const NO_BLOCK: [&str; 11] = [
        "usecase",
        "actor",
        "agent",
        "boundary",
        "control",
        "person",
        "collections",
        "port",
        "portin",
        "portout",
        "label",
    ];
    lines.iter().any(|line| {
        let text = line.text.trim();
        if described::opening(text).is_some() {
            return false;
        }
        let word: String = text
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect::<String>()
            .to_ascii_lowercase();
        let after = &text[word.len()..];
        // `Node : name` is a member; `actor :User:` an actor.
        let member = after
            .trim_start()
            .strip_prefix(':')
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace));
        let declares = LEAVES.contains(&word.as_str())
            && (after.is_empty()
                || after.starts_with(char::is_whitespace)
                || after.starts_with('/'))
            && !member
            && !names_an_end(text, &word);
        let keyword = declares && (!text.ends_with('{') || NO_BLOCK.contains(&word.as_str()));
        // A line's far end: past an arrow that a name stands before, not
        // one in a note's or a title's words (`note left : x -> (y)`).
        let far_end = find_arrow(text).is_some_and(|(start, end)| {
            let near = text[..start].trim_end();
            // Past the line's multiplicity at its first end.
            let near = match near.strip_suffix('"').and_then(|n| n.rsplit_once('"')) {
                Some((name, _)) => name.trim_end(),
                None => near,
            };
            let named = !near.is_empty()
                && (bracketed(near)
                    || !near.contains(char::is_whitespace)
                    || (near.starts_with('"') && near.ends_with('"')));
            if !named {
                return false;
            }
            let rest = text[end..].trim_start();
            // Past the line's multiplicity at its second end.
            let rest = match rest.strip_prefix('"').and_then(|r| r.split_once('"')) {
                Some((_, rest)) => rest.trim_start(),
                None => rest,
            };
            // `--> [key] Map`: a qualifier before a name, no component
            // (`[Web] as W` is one).
            let qualifier = rest
                .strip_prefix('[')
                .and_then(|r| r.split_once(']'))
                .is_some_and(|(_, after)| {
                    let after = after.trim_start();
                    crate::common::keyword(after, "as").is_none()
                        && after
                            .starts_with(|c: char| c.is_alphanumeric() || matches!(c, '"' | '_'))
                });
            bracketed(rest) && !qualifier
        });
        // A dotted line (`a ~~ b`) only a description diagram draws: one
        // between names, not in a title's or a note's words.
        const WORDS: [&str; 7] = [
            "title",
            "caption",
            "header",
            "footer",
            "legend",
            "note",
            "mainframe",
        ];
        let dotted = !WORDS
            .iter()
            .any(|word| crate::common::keyword(text, word).is_some())
            && find_arrow(text).is_some_and(|(start, end)| {
                let near = text[..start].trim_end();
                text[start..end].contains('~')
                    && !near.is_empty()
                    && (bracketed(near) || !near.contains(char::is_whitespace))
            });
        keyword || bracketed(text) || far_end || dotted
    })
}

/// Whether `lines` let a class diagram hold the elements of a description
/// diagram (`allowmixing`).
pub(super) fn mixing(lines: &[Line]) -> bool {
    lines
        .iter()
        .any(|line| squeezed_eq(line.text, "allowmixing") || squeezed_eq(line.text, "allow_mixing"))
}

/// Whether `text` is a line only a class diagram has, as PlantUML reads
/// one: a class or its kin declared (`class A`, `abstract A`, `enum E`,
/// `object o`), a diamond (`<> D`), or a member after its class's name
/// and a colon (`A : m()`, `Node : name`).
pub(super) fn class_only(text: &str) -> bool {
    const KINDS: [&str; 12] = [
        "stereotype",
        "class",
        "abstract",
        "enum",
        "object",
        "annotation",
        "struct",
        "record",
        "exception",
        "metaclass",
        "protocol",
        "dataclass",
    ];
    /// Words before a colon that are no class's name.
    const NOT_NAMES: [&str; 9] = [
        "mainframe",
        "title",
        "header",
        "footer",
        "caption",
        "legend",
        "note",
        "skinparam",
        "left",
    ];
    let word: String = text
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_lowercase();
    let after = &text[word.len()..];
    if KINDS.contains(&word.as_str()) && after.starts_with(char::is_whitespace) {
        return true;
    }
    if text
        .strip_prefix("<>")
        .is_some_and(|rest| rest.starts_with(char::is_whitespace))
    {
        return true;
    }
    let name = text
        .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.')))
        .map_or(text, |end| &text[..end]);
    let rest = text[name.len()..].trim_start();
    // Not an actor or a use case of colons (`actor :User:`, `usecase :x:
    // as U`): their name stands between the two.
    let colons = rest
        .get(1..)
        .is_some_and(|after| !after.starts_with(char::is_whitespace) && after.contains(':'));
    !name.is_empty()
        && !NOT_NAMES.contains(&name.to_ascii_lowercase().as_str())
        && rest.starts_with(':')
        && !rest.starts_with("::")
        && !colons
        && !rest[1..].trim().is_empty()
        && !rest[1..].trim_start().starts_with(':')
}

/// Whether `text` starts with a box in brackets: `[Web Server]` (not
/// `[*]` nor a link), `(Use it)` (not `(*)` nor a pair `(A, B)`), or
/// `:Main Admin:`.
pub(super) fn bracketed(text: &str) -> bool {
    let inside = |open: char, close: char| {
        text.strip_prefix(open)
            .and_then(|rest| rest.split_once(close))
            .map(|(inside, _)| inside)
            .filter(|inside| !inside.trim().is_empty())
    };
    let component = !text.starts_with("[[") && inside('[', ']').is_some_and(|i| i != "*");
    let use_case = inside('(', ')').is_some_and(|i| !i.starts_with('*') && !i.contains(','));
    let actor = inside(':', ':').is_some_and(|i| !i.starts_with(char::is_whitespace));
    component || use_case || actor
}
