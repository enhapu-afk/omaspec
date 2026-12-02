//! From the body's lines to a [`Diagram`]. A line the parser does not
//! understand declines the whole diagram, naming that line.
//!
//! Names belong to the whole diagram, as in PlantUML: a name already used
//! inside another state is that state, and `state Name {` opens it where
//! it is. A new name is made in the state that is open. Transitions are
//! sorted into containers at the end, since a split into concurrent
//! regions moves the states it held one step down.
//!
//! `[H]` and `[H*]` are the history of the open state, `Name[H]` and
//! `Name[H*]` that of the state `Name`: one mark per state and kind, made
//! inside it at its first mention. `A.X` is the state `X` inside `A`.

use std::collections::{HashMap, HashSet};

use super::{
    Container, Crossing, Dash, Diagram, Direction, Kind, Node, Note, Side, Split, Text, Toward,
    Transition,
};
use crate::Declined;
use crate::color::{Inline, InlineDash};
use crate::common::{Frame, block, keyword, snippet, squeezed_eq, take_link, text_at};
use crate::graph::across::holding;
use crate::source::Line;

/// Whether the lines of an `@startuml` diagram are a state diagram.
/// Notes are skipped, so a note that mentions `[*]` does not decide it.
/// An activity diagram is detected first and wins when both match.
pub fn is_state(lines: &[Line]) -> bool {
    lines
        .iter()
        .any(|line| keyword(line.text, "note").is_none() && marks_state(line.text))
}

fn marks_state(text: &str) -> bool {
    // A start or an end at an arrow, not in its label: `A --> B : x[*]`
    // is a message, as PlantUML reads it.
    let ends = &text[..label_colon(text).unwrap_or(text.len())];
    if ends.contains("[*]") || keyword(text, "state").is_some() {
        return true;
    }
    if squeezed_eq(text, "hideemptydescription") {
        return true;
    }
    let lower = text.to_ascii_lowercase();
    [
        "<<choice>>",
        "<<fork>>",
        "<<join>>",
        "<<history>>",
        "<<history*>>",
        "<<deephistory>>",
    ]
    .iter()
    .any(|mark| lower.contains(mark))
}

/// Parses a state diagram from the lines [`crate::source::body`] gives.
pub fn parse(lines: &[Line]) -> Result<Diagram, Declined> {
    let mut parser = Parser {
        // A state diagram reads `title: x` as a state named so.
        frame: Frame {
            colons: crate::common::Colons::Neither,
            ..Frame::styled(super::skin::STYLE)
        },
        ..Parser::default()
    };
    let mut at = 0;
    while at < lines.len() {
        at = match parser.frame.line(lines, at)? {
            Some(next) => next,
            None => parser.line(lines, at)?,
        };
    }
    parser.finish()
}

const MAX_DEPTH: usize = 100;

#[derive(Default)]
struct Parser {
    frame: Frame,
    root: Container,
    /// Open states: the path to the node being filled (a region once its
    /// state is split), and the line of the `{`.
    open: Vec<(Vec<usize>, usize)>,
    /// The region of the diagram being filled outside any state, once a
    /// `--` or `||` there split the diagram; empty before.
    top: Vec<usize>,
    /// Every transition with the paths of its ends. They go into their
    /// containers at the end, after every split has moved its states.
    arrows: Vec<(Vec<usize>, Vec<usize>, Transition)>,
    /// Each named state's path, so a name is found without walking the
    /// whole diagram.
    names: HashMap<String, Vec<usize>>,
    /// States opened with `{` so far. A history mark may make a state a
    /// composite before its body is written.
    opened: HashSet<String>,
    /// States only a transition named so far. PlantUML moves one into the
    /// state where it is declared or described next.
    implicit: HashSet<String>,
    /// Every name as its line writes it ([`Diagram::names`]).
    written: Vec<crate::Mention>,
    /// The states open around the line being read, by the names they were
    /// opened with, each with its region.
    place: Vec<(String, usize)>,
}

struct Decl {
    key: String,
    label: String,
    /// A quoted name or an `as` alias, so it replaces a name already shown.
    labeled: bool,
    kind: Option<Kind>,
    stereotype: Option<String>,
    fill: Option<String>,
    line_color: Option<String>,
    border_dash: Dash,
    border_bold: bool,
    text_color: Option<String>,
    description: Option<String>,
    open: bool,
    link: Option<crate::text::Link>,
    line: usize,
}

struct RawArrow {
    from: String,
    to: String,
    label: Option<String>,
    color: Option<String>,
    dash: Dash,
    bold: bool,
    /// The way the arrow was turned (`-right->`), as written.
    toward: Option<Toward>,
}

/// Gives every state and region inside `container` its direction where
/// the writer set none there: `left to right direction` at the top lays
/// out the regions and states inside too, as PlantUML lays them (REQ-075).
fn inherit_direction(container: &mut Container) {
    let direction = container.direction;
    for node in &mut container.nodes {
        if !node.children.own_direction {
            node.children.direction = direction;
        }
        inherit_direction(&mut node.children);
    }
}

impl Parser {
    fn finish(mut self) -> Result<Diagram, Declined> {
        // A state without its `}` ends with the diagram, as PlantUML has
        // it; lint names it.
        self.open.clear();
        empty_region(&self.root)?;
        inherit_direction(&mut self.root);
        for (from, to, mut arrow) in std::mem::take(&mut self.arrows) {
            let (home, rest) = from.split_at(from.len() - 1);
            if to.len() == from.len() && to.starts_with(home) {
                arrow.from = rest[0];
                arrow.to = to[to.len() - 1];
                self.container_mut(home).edges.push(arrow);
                continue;
            }
            // Where one end holds the other, the container around the
            // outer one holds the transition, which runs to its title or
            // from it once everything is placed (REQ-072).
            let (depth, a, b) = holding(&from, &to).expect("a transition has two ends");
            arrow.from = a;
            arrow.to = b;
            self.container_mut(&from[..depth]).crossings.push(Crossing {
                from: from[depth..].to_vec(),
                to: to[depth..].to_vec(),
                arrow,
            });
        }
        on_borders(&self.root, None)?;
        Ok(Diagram {
            root: self.root,
            frame: self.frame,
            names: self.written,
            activity: false,
            mermaid: false,
        })
    }

    /// The path of the node whose children are being filled; empty for
    /// the diagram itself.
    fn here(&self) -> Vec<usize> {
        self.open
            .last()
            .map_or_else(|| self.top.clone(), |(path, _)| path.clone())
    }

    /// The children of the node at `path`, or the diagram for an empty
    /// path.
    fn container(&self, path: &[usize]) -> &Container {
        let mut container = &self.root;
        for &index in path {
            container = &container.nodes[index].children;
        }
        container
    }

    fn container_mut(&mut self, path: &[usize]) -> &mut Container {
        let mut container = &mut self.root;
        for &index in path {
            container = &mut container.nodes[index].children;
        }
        container
    }

    fn current_mut(&mut self) -> &mut Container {
        let here = self.here();
        self.container_mut(&here)
    }

    fn node(&self, path: &[usize]) -> &Node {
        let (last, home) = path.split_last().expect("a node has a path");
        &self.container(home).nodes[*last]
    }

    fn node_mut(&mut self, path: &[usize]) -> &mut Node {
        let (last, home) = path.split_last().expect("a node has a path");
        &mut self.container_mut(home).nodes[*last]
    }

    fn line(&mut self, lines: &[Line], at: usize) -> Result<usize, Declined> {
        let Line { no, text, .. } = lines[at];
        for (words, direction) in [
            ("lefttorightdirection", Direction::Right),
            ("toptobottomdirection", Direction::Down),
        ] {
            if squeezed_eq(text, words) {
                let here = self.current_mut();
                (here.direction, here.own_direction) = (direction, true);
                return Ok(at + 1);
            }
        }
        if squeezed_eq(text, "hideemptydescription") {
            return Ok(at + 1);
        }
        if text == "}" {
            self.close(no)?;
            return Ok(at + 1);
        }
        if keyword(text, "state").is_some() {
            let decl = declaration(text, no)?;
            self.declare(decl)?;
            return Ok(at + 1);
        }
        if keyword(text, "note").is_some() {
            return self.note(lines, at);
        }
        if is_separator(text) {
            self.split(text, no)?;
            return Ok(at + 1);
        }
        if let Some(arrow) = transition(text, no) {
            self.arrow(arrow?, no)?;
            return Ok(at + 1);
        }
        // `json name {`; `json : words` describes a state named so.
        if let Some(rest) = keyword(text, "json").filter(|rest| rest.trim_end().ends_with('{')) {
            return self.json(lines, at, rest);
        }
        if let Some(word) = refused(text) {
            return Err(Declined::at(no, format!("`{word}` is not supported yet")));
        }
        if let Some((name, body)) = description(text, no) {
            let name = name?;
            // `: words` or `:Clerk:` (an actor's): no state to describe.
            if name.is_empty() {
                return Err(Declined::at(
                    no,
                    format!(
                        "`{}` describes no state: its name goes before the `:`",
                        snippet(text)
                    ),
                ));
            }
            self.describe(&name, &body, no)?;
            return Ok(at + 1);
        }
        Err(Declined::at(
            no,
            format!("`{}` is not supported yet", snippet(text)),
        ))
    }

    fn close(&mut self, line: usize) -> Result<(), Declined> {
        if self.open.pop().is_none() {
            return Err(Declined::at(line, "a `}` has no state to close"));
        }
        self.place.pop();
        Ok(())
    }

    fn declare(&mut self, mut decl: Decl) -> Result<(), Declined> {
        if decl.key == "[*]" || decl.key.is_empty() {
            return Err(Declined::at(
                decl.line,
                "`[*]` is the start or the end, not a state name",
            ));
        }
        let written = decl.key.clone();
        self.written
            .push(crate::Mention::declared(&written, &decl.label, decl.line).within(&self.place));
        // A state written again, here or inside another, is the same state.
        let path = match self.find(&decl.key) {
            Some(path) => {
                self.not_a_note(&path, decl.line)?;
                self.settle(&decl.key, path, decl.line)?
            }
            None if !decl.labeled && decl.key.contains('.') => {
                let path = self.dotted(&decl.key, decl.line)?;
                self.not_a_note(&path, decl.line)?;
                let last = decl.key.rsplit('.').next().unwrap_or_default().to_owned();
                decl.label.clone_from(&last);
                decl.key = last;
                path
            }
            None => self.push(plain_node(&decl.key, &decl.label, decl.line)),
        };
        apply(self.node_mut(&path), &decl)?;
        if !decl.open {
            return Ok(());
        }
        if self.node_mut(&path).kind != Kind::State {
            return Err(Declined::at(
                decl.line,
                "only a state can contain other states",
            ));
        }
        if self.opened.contains(&decl.key) {
            return Err(Declined::at(
                decl.line,
                format!("`{}` is already defined", decl.key),
            ));
        }
        if self.open.len() >= MAX_DEPTH || path.len() >= MAX_DEPTH {
            return Err(Declined::at(decl.line, "states nest more than 100 deep"));
        }
        self.node_mut(&path).composite = true;
        self.opened.insert(decl.key.clone());
        self.open.push((path, decl.line));
        self.place.push((written, 0));
        Ok(())
    }

    /// `--` or `||` inside a state: what follows is the next concurrent
    /// region. The first one splits the state; what it held so far becomes
    /// its first region. Outside any state it splits the diagram, whose
    /// regions PlantUML draws side by side either way, without a line
    /// between them.
    fn split(&mut self, text: &str, line: usize) -> Result<(), Declined> {
        let split = if text.trim().chars().all(|c| c == '-') {
            Split::Stacked
        } else if text.trim().chars().all(|c| c == '|') {
            Split::Beside
        } else {
            return Err(Declined::at(line, "a separator mixes `-` and `|`"));
        };
        if let Some((_, region)) = self.place.last_mut() {
            *region += 1;
        }
        let (path, split) = match self.open.last() {
            Some((path, _)) => (path.clone(), split),
            None => (self.top.clone(), Split::Beside),
        };
        let in_region = path
            .split_last()
            .is_some_and(|(_, home)| self.container(home).split.is_some());
        let state = if in_region {
            path[..path.len() - 1].to_vec()
        } else {
            path
        };
        let container = self.container_mut(&state);
        match container.split {
            Some(already) if already != split => {
                return Err(Declined::at(line, "a state mixes `--` and `||` regions"));
            }
            Some(_) => {}
            None => {
                // The state keeps the direction the writer set in it; what
                // it held becomes its first region, which takes the
                // state's, as the regions after it do.
                let mut held = std::mem::take(container);
                (container.direction, container.own_direction) =
                    (held.direction, held.own_direction);
                held.own_direction = false;
                container.split = Some(split);
                let first = region_node(held, line);
                container.nodes.push(first);
                // Every state held so far moved one step down.
                let ends = self.arrows.iter_mut().flat_map(|(from, to, _)| [from, to]);
                for end in ends.chain(self.names.values_mut()) {
                    if end.len() > state.len() && end.starts_with(&state) {
                        end.insert(state.len(), 0);
                    }
                }
            }
        }
        let container = self.container_mut(&state);
        let next = Container {
            direction: container.direction,
            ..Container::default()
        };
        container.nodes.push(region_node(next, line));
        let mut region = state;
        region.push(self.container(&region).nodes.len() - 1);
        match self.open.last_mut() {
            Some(top) => top.0 = region,
            None => self.top = region,
        }
        Ok(())
    }

    fn arrow(&mut self, raw: RawArrow, line: usize) -> Result<(), Declined> {
        for name in [&raw.from, &raw.to] {
            if name != "[*]" && history(name).is_none() {
                self.written
                    .push(crate::Mention::used(name, line).within(&self.place));
            }
        }
        let from = self.endpoint(&raw.from, true, line)?;
        let to = self.endpoint(&raw.to, false, line)?;
        // PlantUML keeps a second or later concurrent region to itself.
        let region = self.late_region(&self.here());
        for (end, name) in [(&from, &raw.from), (&to, &raw.to)] {
            if self.late_region(end) != region {
                let first = crate::common::lines_away(line, self.node_mut(end).line);
                let why = if region.is_empty() || end.starts_with(&region) {
                    format!(
                        "`{name}` stands in a second concurrent region, named there first {first}, and PlantUML takes no transition into one from outside it"
                    )
                } else {
                    format!(
                        "`{name}` stands outside this second concurrent region, named first {first}, and PlantUML takes no transition out of one; a name is one state in the whole diagram, so declare `{name}` inside this region instead (move that line here, before the first transition that names it)"
                    )
                };
                return Err(Declined::refused(line, why));
            }
        }
        let label = raw.label.map(|value| text_at(&value, line));
        self.arrows.push((
            from,
            to,
            Transition {
                from: 0,
                to: 0,
                label,
                color: raw.color,
                dash: raw.dash,
                bold: raw.bold,
                line,
                label_before: None,
                toward: raw.toward,
                weight: None,
                note: None,
            },
        ));
        Ok(())
    }

    /// The innermost second or later concurrent region `path` lies in, or
    /// nothing.
    fn late_region(&self, path: &[usize]) -> Vec<usize> {
        let mut found = Vec::new();
        for depth in 1..=path.len() {
            if path[depth - 1] > 0 && self.container(&path[..depth - 1]).split.is_some() {
                found = path[..depth].to_vec();
            }
        }
        found
    }

    fn note(&mut self, lines: &[Line], at: usize) -> Result<usize, Declined> {
        let no = lines[at].no;
        if let Some(next) = self.free_note(lines, at)? {
            return Ok(next);
        }
        if let Some(next) = self.link_note(lines, at)? {
            return Ok(next);
        }
        let head = note_head(lines[at].text, no)?;
        let (text, next) = if head.one_line {
            let body = head.label.unwrap_or_default();
            if body.is_empty() {
                return Err(Declined::at(no, "a note needs text"));
            }
            (text_at(&body, no), at + 1)
        } else {
            let (body, next) = block(lines, at, "note", |line| squeezed_eq(line, "endnote"))?;
            if body.trim().is_empty() {
                return Err(Declined::at(no, "a note needs text"));
            }
            let line = lines.get(at + 1).map_or(no, |line| line.no);
            (
                Text {
                    value: body,
                    line,
                    col: None,
                },
                next,
            )
        };
        if head.target == "[*]" {
            return Err(Declined::at(no, "a note on `[*]` is not supported yet"));
        }
        self.written
            .push(crate::Mention::used(&head.target, no).within(&self.place));
        let path = self.resolve(&head.target, no);
        self.not_a_note(&path, no)?;
        let (target, home) = path.split_last().expect("a node has a path");
        let target = *target;
        let home = home.to_vec();
        self.container_mut(&home).notes.push(Note {
            target,
            side: head.side,
            text,
            line: no,
            color: head.color,
        });
        Ok(next)
    }

    /// A note of its own: `note "words" as N1` on one line, or `note as N1`
    /// and its words up to `end note`; `None` when the line is another
    /// note.
    fn free_note(&mut self, lines: &[Line], at: usize) -> Result<Option<usize>, Declined> {
        let Line { no, text, .. } = lines[at];
        let rest = keyword(text, "note").unwrap_or_default();
        let (label, alias, next) = if let Some(quoted) = rest.strip_prefix('"') {
            let Some(end) = quoted.find('"') else {
                return Err(Declined::at(no, "a note has no closing `\"`"));
            };
            let words = &quoted[..end];
            if words.trim().is_empty() {
                return Err(Declined::at(no, "a note needs text"));
            }
            let after = quoted[end + 1..].trim();
            let alias = match keyword(after, "as") {
                Some(alias) => alias.trim(),
                // PlantUML takes none without one.
                None if after.is_empty() => {
                    return Err(Declined::at(
                        no,
                        "a note of its own needs a name: `note \"…\" as N1`",
                    ));
                }
                None => {
                    return Err(Declined::at(
                        no,
                        format!("`note \"…\" {}` is not supported yet", snippet(after)),
                    ));
                }
            };
            // Its words stand in the quotes, before its alias.
            let col = lines[at].at + crate::source::offset_in(text, quoted);
            let label = Text {
                value: words.to_owned(),
                line: no,
                col: Some(col),
            };
            (label, alias, at + 1)
        } else if let Some(alias) = keyword(rest, "as") {
            let (body, next) = block(lines, at, "note", |line| squeezed_eq(line, "endnote"))?;
            if body.trim().is_empty() {
                return Err(Declined::at(no, "a note needs text"));
            }
            let line = lines.get(at + 1).map_or(no, |line| line.no);
            let label = Text {
                value: body,
                line,
                col: None,
            };
            (label, alias.trim(), next)
        } else {
            return Ok(None);
        };
        if alias.is_empty() || alias.contains(char::is_whitespace) || alias.contains('"') {
            return Err(Declined::at(no, "a note's `as` needs one name"));
        }
        if self.find(alias).is_some() {
            return Err(Declined::at(no, format!("`{alias}` is declared already")));
        }
        let mut node = plain_node(alias, "", no);
        node.kind = Kind::Note;
        node.label = label;
        self.push(node);
        Ok(Some(next))
    }

    /// A note on the transition written last: `note on link : words`, or
    /// `note on link` and its words up to `end note`; `None` when the line
    /// is another note.
    fn link_note(&mut self, lines: &[Line], at: usize) -> Result<Option<usize>, Declined> {
        let Line { no, text, .. } = lines[at];
        let rest = keyword(text, "note").unwrap_or_default();
        // `link`, or `link:` with its words right after it.
        fn on_link(rest: &str) -> Option<&str> {
            let rest = keyword(rest, "on")?;
            keyword(rest, "link").or_else(|| {
                let (word, after) = rest.split_at_checked(4)?;
                (word.eq_ignore_ascii_case("link") && after.starts_with(':')).then_some(after)
            })
        }
        let Some(after) = on_link(rest) else {
            let mut words = rest.split_whitespace();
            let side = words.next().unwrap_or_default();
            if ["left", "right", "top", "bottom"].contains(&side.to_ascii_lowercase().as_str())
                && keyword(rest, side).and_then(on_link).is_some()
            {
                return Err(Declined::at(
                    no,
                    format!("`note {side} on link` is not supported yet; `note on link` is"),
                ));
            }
            return Ok(None);
        };
        let (note, next) = if let Some(words) = after.strip_prefix(':') {
            let words = words.trim();
            if words.is_empty() {
                return Err(Declined::at(no, "a note needs text"));
            }
            let col = lines[at].at + crate::source::offset_in(text, words);
            let note = Text {
                value: words.to_owned(),
                line: no,
                col: Some(col),
            };
            (note, at + 1)
        } else if after.trim().is_empty() {
            let (body, next) = block(lines, at, "note", |line| squeezed_eq(line, "endnote"))?;
            if body.trim().is_empty() {
                return Err(Declined::at(no, "a note needs text"));
            }
            let line = lines.get(at + 1).map_or(no, |line| line.no);
            let note = Text {
                value: body,
                line,
                col: None,
            };
            (note, next)
        } else {
            return Err(Declined::at(
                no,
                format!("`note on link {}` is not supported yet", snippet(after)),
            ));
        };
        let Some((_, _, arrow)) = self.arrows.last_mut() else {
            return Err(Declined::at(
                no,
                "`note on link` needs a transition before it",
            ));
        };
        if arrow.dash == Dash::Hidden {
            return Err(Declined::at(no, "a hidden arrow takes no note"));
        }
        if arrow.note.is_some() {
            return Err(Declined::at(no, "a transition takes one note"));
        }
        arrow.note = Some(note);
        Ok(Some(next))
    }

    /// `json name { … }`: data among the states, its value from the
    /// opening brace to the one that closes it, which the drawer draws as
    /// a table under its name.
    fn json(&mut self, lines: &[Line], at: usize, rest: &str) -> Result<usize, Declined> {
        let no = lines[at].no;
        let Some(name) = rest.trim().strip_suffix('{').map(str::trim) else {
            return Err(Declined::at(
                no,
                "a `json` element is written `json name {`",
            ));
        };
        if name.is_empty() || name.contains(char::is_whitespace) || name.contains('"') {
            return Err(Declined::at(no, "a `json` element needs one name"));
        }
        if self.find(name).is_some() {
            return Err(Declined::at(no, format!("`{name}` is declared already")));
        }
        let mut value = String::from("{");
        let mut depth = 1usize;
        let mut next = at + 1;
        while depth > 0 {
            let Some(line) = lines.get(next) else {
                return Err(Declined::at(
                    no,
                    "the `json` element has no `}` that closes it",
                ));
            };
            depth = braces(line.text, depth);
            value.push('\n');
            value.push_str(line.text);
            next += 1;
        }
        self.written
            .push(crate::Mention::declared(name, "", no).within(&self.place));
        let mut node = plain_node(name, "", no);
        node.kind = Kind::Data;
        node.label = Text {
            value,
            line: no,
            col: None,
        };
        self.push(node);
        Ok(next)
    }

    /// Declines a line that treats the note at `path` as a state.
    fn not_a_note(&self, path: &[usize], line: usize) -> Result<(), Declined> {
        let node = self.node(path);
        if node.kind == Kind::Data {
            return Err(Declined::at(
                line,
                format!(
                    "`{}` is data, not a state: a line, a note or words for it are not supported yet",
                    node.key
                ),
            ));
        }
        if node.kind == Kind::Note {
            return Err(Declined::at(
                line,
                format!(
                    "`{}` is a note; a line to a note or its words are not supported yet",
                    node.key
                ),
            ));
        }
        Ok(())
    }

    fn describe(&mut self, name: &str, body: &str, line: usize) -> Result<(), Declined> {
        if name == "[*]" {
            return Err(Declined::at(
                line,
                "a description on `[*]` is not supported yet",
            ));
        }
        self.written
            .push(crate::Mention::used(name, line).within(&self.place));
        if let Some(path) = self.find(name) {
            self.not_a_note(&path, line)?;
            self.settle(name, path, line)?;
        }
        let path = self.resolve(name, line);
        self.node_mut(&path).description.push(text_at(body, line));
        Ok(())
    }

    /// Where the state `key`, found at `path`, is once it is declared or
    /// described in the open state. Like PlantUML, a state only a
    /// transition made so far moves here from the state it was made in.
    fn settle(&mut self, key: &str, path: Vec<usize>, line: usize) -> Result<Vec<usize>, Declined> {
        let here = self.here();
        if !self.implicit.remove(key) || path[..path.len() - 1] == here[..] {
            return Ok(path);
        }
        // Into a concurrent region after the first, or out of one, PlantUML
        // does not move it: "The state … cannot be used here" (REQ-140),
        // also within that region, into a state inside it.
        if !self.late_region(&path).is_empty() || !self.late_region(&here).is_empty() {
            let first = self.node(&path).line + 1;
            return Err(Declined::refused(
                line,
                format!(
                    "`{key}`, made on line {first}, cannot move into a concurrent region or out of one, in PlantUML neither: declare it where it was made, or give this one a name of its own"
                ),
            ));
        }
        let (&last, parent) = path.split_last().expect("a state has a path");
        let node = self.container_mut(parent).nodes.remove(last);
        // Paths past it in its state move up one; those to it or inside it
        // get its new place below.
        let fix = |p: &mut Vec<usize>| {
            let inside = p.starts_with(&path);
            if !inside && p.len() > parent.len() && p.starts_with(parent) && p[parent.len()] > last
            {
                p[parent.len()] -= 1;
            }
            inside
        };
        let mut names = Vec::new();
        for (name, p) in &mut self.names {
            if fix(p) {
                names.push(name.clone());
            }
        }
        let mut ends = Vec::new();
        for (index, (from, to, _)) in self.arrows.iter_mut().enumerate() {
            if fix(from) {
                ends.push((index, true));
            }
            if fix(to) {
                ends.push((index, false));
            }
        }
        for (p, _) in &mut self.open {
            fix(p);
        }
        let here = self.here();
        let new = self.push_at(here, node);
        let moved = |p: &mut Vec<usize>| {
            let rest = p.split_off(path.len());
            *p = new.iter().copied().chain(rest).collect();
        };
        for name in names {
            if let Some(p) = self.names.get_mut(&name) {
                moved(p);
            }
        }
        for (index, from) in ends {
            let (a, b, _) = &mut self.arrows[index];
            moved(if from { a } else { b });
        }
        Ok(new)
    }

    /// The path to the state named `key`, wherever it is.
    fn find(&self, key: &str) -> Option<Vec<usize>> {
        self.names.get(key).cloned()
    }

    /// The state named `name`, made in the open state if it is new.
    fn resolve(&mut self, name: &str, line: usize) -> Vec<usize> {
        match self.find(name) {
            Some(path) => path,
            None => self.push(plain_node(name, name, line)),
        }
    }

    /// The mark of `kind` inside the node at `path` (the diagram for an
    /// empty path), made there at its first mention.
    fn marker(&mut self, mut path: Vec<usize>, kind: Kind, line: usize) -> Vec<usize> {
        let nodes = &mut self.container_mut(&path).nodes;
        // `[*]` is the container's one start or end without a name; one
        // with a name (`state s1 <<start>>`) is a node of its own.
        match nodes
            .iter()
            .position(|node| node.kind == kind && node.key.is_empty())
        {
            Some(index) => path.push(index),
            None => {
                path.push(nodes.len());
                nodes.push(marker_node(kind, line));
            }
        }
        path
    }

    fn endpoint(&mut self, name: &str, source: bool, line: usize) -> Result<Vec<usize>, Declined> {
        if name == "[*]" {
            let kind = if source { Kind::Start } else { Kind::End };
            return Ok(self.marker(self.here(), kind, line));
        }
        if let Some((owner, kind)) = history(name) {
            return self.history(owner, kind, line);
        }
        if self.find(name).is_none() && name.contains('.') {
            let path = self.dotted(name, line)?;
            self.not_a_note(&path, line)?;
            return Ok(path);
        }
        if self.find(name).is_none() {
            self.implicit.insert(name.to_owned());
        }
        let path = self.resolve(name, line);
        self.not_a_note(&path, line)?;
        Ok(path)
    }

    /// `A.X`: the state `X` inside `A`, each made where it is missing (`A`
    /// in the open state, `X` inside `A`).
    fn dotted(&mut self, name: &str, line: usize) -> Result<Vec<usize>, Declined> {
        if name.split('.').any(str::is_empty) {
            return Err(Declined::at(line, format!("`{name}` has an empty part")));
        }
        let mut parts = name.split('.');
        let mut path = self.resolve(parts.next().unwrap_or_default(), line);
        for part in parts {
            let node = self.node_mut(&path);
            if node.kind != Kind::State {
                let key = node.key.clone();
                return Err(Declined::at(
                    line,
                    format!("`{key}` is not a state, so nothing is inside it"),
                ));
            }
            if node.children.split.is_some() {
                return Err(Declined::at(
                    line,
                    "a dotted name into concurrent regions is not supported yet",
                ));
            }
            node.composite = true;
            path = match self.find(part) {
                Some(found) if found.len() == path.len() + 1 && found.starts_with(&path) => found,
                Some(_) => {
                    return Err(Declined::at(
                        line,
                        format!("`{part}` is a state elsewhere already"),
                    ));
                }
                None => self.push_at(path, plain_node(part, part, line)),
            };
        }
        Ok(path)
    }

    /// The history mark of the state `owner`, or of the open state when
    /// `owner` is empty.
    fn history(&mut self, owner: &str, kind: Kind, line: usize) -> Result<Vec<usize>, Declined> {
        let state = if owner.is_empty() {
            let here = self.here();
            if here.is_empty() {
                return Err(Declined::at(
                    line,
                    "a history needs a state around it, or `Name[H]`",
                ));
            }
            here
        } else {
            if let Some(path) = self.find(owner)
                && self.here().starts_with(&path)
            {
                return Err(Declined::at(
                    line,
                    format!(
                        "inside `{owner}`, PlantUML makes `{owner}[H]` another `{owner}`; write `[H]`"
                    ),
                ));
            }
            let path = self.resolve(owner, line);
            let node = self.node_mut(&path);
            if node.kind != Kind::State {
                return Err(Declined::at(
                    line,
                    format!("`{owner}` is not a state, so it has no history"),
                ));
            }
            if node.children.split.is_some() {
                return Err(Declined::at(
                    line,
                    "the history of a state with concurrent regions is not supported yet",
                ));
            }
            node.composite = true;
            path
        };
        Ok(self.marker(state, kind, line))
    }

    /// Adds `node` to the open state; its path.
    fn push(&mut self, node: Node) -> Vec<usize> {
        let here = self.here();
        self.push_at(here, node)
    }

    /// Adds `node` inside the node at `path` (the diagram for an empty
    /// path); its path.
    fn push_at(&mut self, mut path: Vec<usize>, node: Node) -> Vec<usize> {
        let key = node.key.clone();
        let nodes = &mut self.container_mut(&path).nodes;
        path.push(nodes.len());
        nodes.push(node);
        if !key.is_empty() {
            self.names.entry(key).or_insert_with(|| path.clone());
        }
        path
    }
}

/// A region with no state in it declines, at its separator.
fn empty_region(container: &Container) -> Result<(), Declined> {
    for node in &container.nodes {
        if node.kind == Kind::Region && node.children.nodes.is_empty() {
            return Err(Declined::at(node.line, "a concurrent region needs a state"));
        }
        empty_region(&node.children)?;
    }
    Ok(())
}

/// `[H]`, `[H*]`, `Name[H]` or `Name[H*]`: whose history (empty for the
/// open state) and which one.
fn history(name: &str) -> Option<(&str, Kind)> {
    let (owner, kind) = match name.strip_suffix("[H*]") {
        Some(owner) => (owner, Kind::DeepHistory),
        None => (name.strip_suffix("[H]")?, Kind::History),
    };
    (!owner.contains(['[', ']'])).then_some((owner, kind))
}

fn region_node(children: Container, line: usize) -> Node {
    Node {
        kind: Kind::Region,
        composite: true,
        children,
        ..marker_node(Kind::Region, line)
    }
}

fn plain_node(key: &str, label: &str, line: usize) -> Node {
    Node {
        key: key.to_owned(),
        label: text_at(label, line),
        description: Vec::new(),
        kind: Kind::State,
        fill: None,
        line_color: None,
        border_dash: Dash::Solid,
        border_bold: false,
        text_color: None,
        stereotype: None,
        composite: false,
        folder: false,
        children: Container::default(),
        link: None,
        line,
    }
}

fn marker_node(kind: Kind, line: usize) -> Node {
    Node {
        key: String::new(),
        label: text_at("", line),
        description: Vec::new(),
        kind,
        fill: None,
        line_color: None,
        border_dash: Dash::Solid,
        border_bold: false,
        text_color: None,
        stereotype: None,
        composite: false,
        folder: false,
        children: Container::default(),
        link: None,
        line,
    }
}

fn apply(node: &mut Node, decl: &Decl) -> Result<(), Declined> {
    if let Some(kind) = decl.kind
        && kind != node.kind
    {
        if node.composite {
            return Err(Declined::at(
                decl.line,
                "a state that contains states cannot change its kind",
            ));
        }
        if node.kind != Kind::State && node.kind != kind {
            return Err(Declined::at(
                decl.line,
                format!("`{}` is already another kind of state", node.key),
            ));
        }
        node.kind = kind;
    }
    if let Some(stereotype) = &decl.stereotype {
        node.stereotype = Some(stereotype.clone());
    }
    if decl.labeled {
        node.label = text_at(&decl.label, decl.line);
    }
    // Each `state` line says the whole look, as PlantUML reads it: one
    // without colors takes them away (`state A #pink`, then `state A {`).
    node.fill.clone_from(&decl.fill);
    node.line_color.clone_from(&decl.line_color);
    node.border_dash = decl.border_dash;
    node.border_bold = decl.border_bold;
    node.text_color.clone_from(&decl.text_color);
    if let Some(text) = &decl.description {
        node.description.push(text_at(text, decl.line));
    }
    if decl.link.is_some() {
        node.link.clone_from(&decl.link);
    }
    Ok(())
}

fn declaration(text: &str, line: usize) -> Result<Decl, Declined> {
    let Some(rest) = keyword(text, "state") else {
        return Err(Declined::at(line, "`state` needs a name"));
    };
    // First, as an address holds a colon and a tooltip a brace.
    let (rest, link) = take_link(rest.trim(), line)?;
    let rest = rest.as_str();
    let (rest, open) = match rest.rfind('{') {
        Some(at) => {
            if !rest[at + 1..].trim().is_empty() || rest[..at].contains('{') {
                return Err(Declined::at(
                    line,
                    "a state body has to start on the next line",
                ));
            }
            (rest[..at].trim(), true)
        }
        None => (rest, false),
    };
    let (spec, description) = match description_colon(rest) {
        Some(at) => {
            let body = rest[at + 1..].trim();
            if body.is_empty() {
                return Err(Declined::at(line, "a description needs text"));
            }
            (rest[..at].trim(), Some(body.to_owned()))
        }
        None => (rest, None),
    };
    let mut decl = Decl {
        key: String::new(),
        label: String::new(),
        labeled: false,
        kind: None,
        stereotype: None,
        fill: None,
        line_color: None,
        border_dash: Dash::Solid,
        border_bold: false,
        text_color: None,
        description,
        open,
        link,
        line,
    };
    let mut label: Option<(String, bool)> = None;
    let mut alias: Option<(String, bool)> = None;
    let mut expect_alias = false;
    for token in tokenize(spec, line)? {
        if expect_alias {
            alias = Some((token.text, token.quoted));
            expect_alias = false;
            continue;
        }
        match token.kind {
            Tok::Name => {
                if label.is_some() {
                    return Err(Declined::at(
                        line,
                        "this state declaration is not supported yet",
                    ));
                }
                label = Some((token.text, token.quoted));
            }
            Tok::As if decl.kind.is_some() || decl.stereotype.is_some() => {
                return Err(Declined::at(
                    line,
                    "PlantUML takes the stereotype after the alias: `state \"Long name\" as Name <<choice>>`",
                ));
            }
            Tok::As => expect_alias = true,
            Tok::Stereo => {
                if decl.kind.is_some() || decl.stereotype.is_some() {
                    return Err(Declined::at(line, "a state has more than one stereotype"));
                }
                match kind_of(&token.text, line)? {
                    // A point keeps its stereotype, which says how it is
                    // drawn ([`Node::point`]).
                    Some(kind @ (Kind::Entry | Kind::Exit)) => {
                        decl.kind = Some(kind);
                        decl.stereotype = Some(token.text);
                    }
                    Some(kind) => decl.kind = Some(kind),
                    None => decl.stereotype = Some(token.text),
                }
            }
            Tok::Color => take_color(&token.text, line, &mut decl)?,
        }
    }
    if expect_alias {
        return Err(Declined::at(line, "`as` needs a name"));
    }
    let Some((text, quoted)) = label else {
        return Err(Declined::at(line, "a state needs a name"));
    };
    decl.labeled = quoted || alias.is_some();
    let key_quoted;
    (decl.key, key_quoted, decl.label) = match alias {
        // `state code as "Long name"`: what is quoted is shown.
        Some((alias, true)) if !quoted => (text, false, alias),
        Some((alias, alias_quoted)) => (alias, alias_quoted, text),
        None => (text.clone(), quoted, text),
    };
    if decl.key.is_empty() {
        return Err(Declined::at(line, "a state needs a name"));
    }
    if !key_quoted && !plain_name(&decl.key) {
        return Err(not_a_name(&decl.key, line));
    }
    Ok(decl)
}

struct Token {
    kind: Tok,
    text: String,
    quoted: bool,
}

enum Tok {
    Name,
    As,
    Stereo,
    Color,
}

fn tokenize(spec: &str, line: usize) -> Result<Vec<Token>, Declined> {
    let bytes = spec.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        if bytes[index] == b'<' && bytes.get(index + 1) == Some(&b'<') {
            let start = index + 2;
            let Some(end) = spec[start..].find(">>") else {
                return Err(Declined::at(line, "a stereotype has no `>>`"));
            };
            out.push(Token {
                kind: Tok::Stereo,
                text: spec[start..start + end].trim().to_owned(),
                quoted: false,
            });
            index = start + end + 2;
            continue;
        }
        if bytes[index] == b'"' {
            let start = index + 1;
            let Some(end) = spec[start..].find('"') else {
                return Err(Declined::at(line, "a name has no closing `\"`"));
            };
            out.push(Token {
                kind: Tok::Name,
                text: spec[start..start + end].to_owned(),
                quoted: true,
            });
            index = start + end + 1;
            continue;
        }
        if bytes[index] == b'#' {
            let start = index;
            while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
                index += 1;
            }
            out.push(Token {
                kind: Tok::Color,
                text: spec[start..index].to_owned(),
                quoted: false,
            });
            continue;
        }
        let start = index;
        while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        let word = spec[start..index].to_owned();
        let kind = if word.eq_ignore_ascii_case("as") {
            Tok::As
        } else {
            Tok::Name
        };
        out.push(Token {
            kind,
            text: word,
            quoted: false,
        });
    }
    Ok(out)
}

/// Declines an entry or an exit point anywhere but among the states of a
/// state with states inside, on whose border it is drawn: at the top, or
/// in a concurrent region. `owner` is the kind of the node `container`
/// belongs to, none at the top.
fn on_borders(container: &Container, owner: Option<Kind>) -> Result<(), Declined> {
    for node in &container.nodes {
        if matches!(node.kind, Kind::Entry | Kind::Exit) && owner != Some(Kind::State) {
            let what = if node.kind == Kind::Entry {
                "an entry"
            } else {
                "an exit"
            };
            let reason = match owner {
                Some(Kind::Region) => {
                    format!("{what} point in a concurrent region is not supported yet")
                }
                _ => format!("{what} point belongs inside the state on whose border it stands"),
            };
            return Err(Declined::at(node.line, reason));
        }
        on_borders(&node.children, Some(node.kind))?;
    }
    Ok(())
}

/// The kind a stereotype makes a state; `None` for one of the writer's own,
/// which only picks colors.
fn kind_of(stereo: &str, line: usize) -> Result<Option<Kind>, Declined> {
    Ok(Some(match stereo.to_ascii_lowercase().as_str() {
        "choice" => Kind::Choice,
        "fork" => Kind::Fork,
        "join" => Kind::Join,
        "history" => Kind::History,
        "history*" | "deephistory" => Kind::DeepHistory,
        // A start or an end with a name of its own (`state s1 <<start>>`).
        "start" => Kind::Start,
        "end" => Kind::End,
        // A state like any other, which PlantUML draws with a tab in its
        // corner ([`Node::receives`]).
        "sdlreceive" => return Ok(None),
        // On the border of the state around them, drawn by their stereotype.
        "entrypoint" | "inputpin" | "expansioninput" => Kind::Entry,
        "exitpoint" | "outputpin" | "expansionoutput" => Kind::Exit,
        "" => return Err(Declined::at(line, "a stereotype needs a text")),
        _ => return Ok(None),
    }))
}

fn take_color(raw: &str, line: usize, decl: &mut Decl) -> Result<(), Declined> {
    // `#pink;line:red;line.bold;text:red`: what it says, it sets.
    if Inline::written(raw) {
        let style = Inline::read(raw).map_err(|err| Declined::at(line, err))?;
        // `header:` changes nothing on a state, as in PlantUML.
        if style.fill.is_some() {
            decl.fill = style.fill;
        }
        if style.line.is_some() {
            decl.line_color = style.line;
        }
        if style.text.is_some() {
            decl.text_color = style.text;
        }
        match style.dash {
            Some(InlineDash::Dashed) => decl.border_dash = Dash::Dashed,
            Some(InlineDash::Dotted) => decl.border_dash = Dash::Dotted,
            None => {}
        }
        if style.bold {
            decl.border_bold = true;
        }
        return Ok(());
    }
    if raw.contains(';') {
        return Err(Declined::at(line, "this state color is not supported yet"));
    }
    // `##[dashed]blue` says the whole border: `##red` is a solid one, and
    // `##[bold]` a bold one in the border's color.
    if let Some(rest) = raw.strip_prefix("##") {
        let (style, color) = if let Some(rest) = rest.strip_prefix('[') {
            let Some((style, color)) = rest.split_once(']') else {
                return Err(Declined::at(line, "a border color has no `]`"));
            };
            (style, color)
        } else {
            ("", rest)
        };
        if color.is_empty() && style.is_empty() {
            return Err(Declined::at(line, "a border color is missing"));
        }
        decl.border_dash = Dash::Solid;
        decl.border_bold = false;
        match style.to_ascii_lowercase().as_str() {
            "" | "solid" => {}
            "dashed" => decl.border_dash = Dash::Dashed,
            "dotted" => decl.border_dash = Dash::Dotted,
            "bold" => decl.border_bold = true,
            _ => {
                return Err(Declined::at(
                    line,
                    format!("the border style `{style}` is not supported yet"),
                ));
            }
        }
        if !color.is_empty() {
            decl.line_color = Some(color.to_owned());
        }
    } else {
        let color = raw.strip_prefix('#').unwrap_or(raw);
        if color.is_empty() {
            return Err(Declined::at(line, "a color is missing"));
        }
        decl.fill = Some(raw.to_owned());
    }
    Ok(())
}

fn transition(text: &str, line: usize) -> Option<Result<RawArrow, Declined>> {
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
fn name_of(raw: &str, line: usize) -> Result<String, Declined> {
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
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | ':'))
}

fn not_a_name(raw: &str, line: usize) -> Declined {
    Declined::at(
        line,
        format!(
            "`{}` is no state name for PlantUML, which takes letters, digits, `_`, `.` and `:`",
            snippet(raw)
        ),
    )
}

fn description(text: &str, line: usize) -> Option<(Result<String, Declined>, String)> {
    let at = unquoted_colon(text)?;
    let body = text[at + 1..].trim();
    if body.is_empty() {
        return None;
    }
    Some((name_of(text[..at].trim(), line), body.to_owned()))
}

struct NoteHead {
    side: Side,
    target: String,
    color: Option<String>,
    label: Option<String>,
    one_line: bool,
}

fn note_head(text: &str, line: usize) -> Result<NoteHead, Declined> {
    let Some(rest) = keyword(text, "note") else {
        return Err(Declined::at(line, "`note` is not supported yet"));
    };
    let mut words = rest.split_whitespace();
    let side_word = words.next().unwrap_or("");
    let side = match side_word.to_ascii_lowercase().as_str() {
        "left" => Side::Left,
        "right" => Side::Right,
        "top" => Side::Top,
        "bottom" => Side::Bottom,
        "over" => {
            return Err(Declined::at(
                line,
                "PlantUML takes `note left of`, `right of`, `top of` or `bottom of` in a state diagram, not `note over`",
            ));
        }
        _ => {
            return Err(Declined::at(
                line,
                format!("`note {}` is not supported yet", snippet(rest)),
            ));
        }
    };
    let Some(rest) = keyword(rest, side_word) else {
        return Err(Declined::at(line, "`note` is not supported yet"));
    };
    let Some(rest) = keyword(rest, "of") else {
        return Err(Declined::at(
            line,
            format!("`note {}` is not supported yet", snippet(rest)),
        ));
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
        target,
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
fn braces(text: &str, mut depth: usize) -> usize {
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

fn refused(text: &str) -> Option<&str> {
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

fn is_separator(text: &str) -> bool {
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
fn transition_label(label: &str) -> &str {
    match label.strip_prefix('-') {
        Some(rest) if !rest.starts_with('-') && !rest.trim_start().is_empty() => rest.trim_start(),
        _ => label,
    }
}

/// Where a transition's label starts: the first colon with a space beside
/// it. One between two other characters is part of a name (`B:x`), and
/// so is one at the end (`B:`).
fn label_colon(text: &str) -> Option<usize> {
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
fn description_colon(text: &str) -> Option<usize> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Point;

    fn diagram(source: &str) -> Diagram {
        let (_, lines) = crate::source::body(source).unwrap();
        parse(&lines).unwrap_or_else(|err| panic!("{err:?}"))
    }

    fn declined(source: &str) -> Declined {
        let (_, lines) = crate::source::body(source).unwrap();
        parse(&lines).unwrap_err()
    }

    fn node<'a>(container: &'a Container, key: &str) -> &'a Node {
        container
            .nodes
            .iter()
            .find(|node| node.key == key)
            .unwrap_or_else(|| panic!("no {key}"))
    }

    /// Each edge of the diagram's top as `from -> to : label`, by keys.
    fn edges(diagram: &Diagram) -> Vec<String> {
        let root = &diagram.root;
        root.edges
            .iter()
            .map(|e| {
                let label = e.label.as_ref().map_or("", |l| l.value.as_str());
                format!(
                    "{} -> {} : {label}",
                    root.nodes[e.from].key, root.nodes[e.to].key
                )
            })
            .collect()
    }

    #[test]
    fn names_and_labels_as_plantuml_reads_them() {
        // A colon with a space beside it starts the label; one inside a name
        // or at its end is part of it.
        let d = diagram(
            "@startuml\nA --> B:x\nA --> C: go\nA --> D :go\nA --> E:x : y\nA --> F:\n@enduml\n",
        );
        assert_eq!(
            edges(&d),
            [
                "A -> B:x : ",
                "A -> C : go",
                "A -> D : go",
                "A -> E:x : y",
                "A -> F: : "
            ]
        );
        // A stereotype after the second state draws nothing and changes nothing.
        let d = diagram("@startuml\nA --> B<<fork>>\nA --> B <<x>> : y\n@enduml\n");
        assert_eq!(edges(&d), ["A -> B : ", "A -> B : y"]);
        assert_eq!(node(&d.root, "B").kind, Kind::State);
        // One leading `-` is not part of the label. `--` and a lone `-` are.
        let d = diagram(
            "@startuml\nA --> B : -go\nA --> C : - left->done\nA --> D : --go\nA --> E : -\n@enduml\n",
        );
        assert_eq!(
            edges(&d),
            [
                "A -> B : go",
                "A -> C : left->done",
                "A -> D : --go",
                "A -> E : -"
            ]
        );
        // The label comes after the arrow: before it, the line describes a state.
        let d = diagram("@startuml\nA --> B\nA : waits --> B\nB <-- A : back\n@enduml\n");
        assert_eq!(edges(&d), ["A -> B : ", "A -> B : back"]);
        assert_eq!(node(&d.root, "A").description[0].value, "waits --> B");
        // Letters of any script, digits, `_`, `.` and `:` only, and no quotes in a transition.
        diagram("@startuml\nÄrger_1 --> Ruhe2\n@enduml\n");
        for (source, line, part) in [
            ("A --> B$", 1, "`B$` is no state name"),
            ("A-B --> C", 1, "`A-B` is no state name"),
            ("A --> B[H", 1, "`B[H` is no state name"),
            ("state A$", 1, "`A$` is no state name"),
            ("state \"Long\" as L-1", 1, "`L-1` is no state name"),
            ("A --> \"B x\"", 1, "no quoted name"),
            ("A$ : text", 1, "`A$` is no state name"),
            ("state \"x\" <<join>> as P", 1, "stereotype after the alias"),
        ] {
            let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
            assert_eq!(err.line, Some(line), "{source}: {err:?}");
            assert!(err.reason.contains(part), "{source}: {}", err.reason);
        }
        // Quoted names stay where PlantUML takes them.
        let d = diagram(
            "@startuml\nstate \"B x\" as B <<join>>\nstate \"C y\"\n\"C y\" : text\nA --> B\n@enduml\n",
        );
        assert_eq!(node(&d.root, "C y").description[0].value, "text");
    }

    #[test]
    fn a_stereotype_of_the_writers_own_keeps_a_state_a_state() {
        let d = diagram(
            "@startuml\nstate A <<sub>>\nA : does things\nstate \"Init\" as I <<Phase>> {\n  [*] --> X\n}\n[*] --> I\nI --> A\n@enduml\n",
        );
        let a = node(&d.root, "A");
        assert_eq!(
            (a.kind, a.stereotype.as_deref()),
            (Kind::State, Some("sub"))
        );
        assert_eq!(a.description[0].value, "does things");
        let init = node(&d.root, "I");
        assert!(init.composite);
        assert_eq!(init.stereotype.as_deref(), Some("Phase"));
        assert_eq!(node(&init.children, "X").stereotype, None);
        // A point at the top, and what a declaration may not say.
        for (source, part) in [
            (
                "state E <<entryPoint>>",
                "an entry point belongs inside the state",
            ),
            ("state A <<a>> <<b>>", "more than one stereotype"),
            ("state \"x\" <<sub>> as P", "stereotype after the alias"),
            ("[*] --> A\nnote over A : n", "not `note over`"),
        ] {
            let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
            assert!(err.reason.contains(part), "{source}: {}", err.reason);
        }
    }

    #[test]
    fn a_hidden_arrow_is_a_transition_that_only_places() {
        let d = diagram(
            "@startuml\nA -[hidden]-> B\nA -[#red,dashed]-> C\nA -[hidden,dashed]-> D\nA -[dotted,hidden]-> E\n@enduml\n",
        );
        let dashes: Vec<Dash> = d.root.edges.iter().map(|e| e.dash).collect();
        // Hidden whatever else the arrow is written as, before or after.
        assert_eq!(
            dashes,
            [Dash::Hidden, Dash::Dashed, Dash::Hidden, Dash::Hidden]
        );
    }

    /// A note of its own, on one line or in a block, at the top or inside
    /// a state, is a node of its own kind; a line that treats it as a state
    /// declines.
    #[test]
    fn a_note_of_its_own_is_no_state() {
        let d = diagram(
            "@startuml\nstate foo\nnote \"on its own\" as N1\nstate Busy {\n  note as N2\n    inside\n  end note\n}\n@enduml\n",
        );
        let n1 = node(&d.root, "N1");
        assert_eq!(
            (n1.kind, n1.label.value.as_str()),
            (Kind::Note, "on its own")
        );
        // Its words stand in the quotes.
        assert_eq!((n1.label.line, n1.label.col), (2, Some(6)));
        let n2 = node(&node(&d.root, "Busy").children, "N2");
        assert_eq!(
            (n2.kind, n2.label.value.as_str(), n2.label.line),
            (Kind::Note, "inside", 5)
        );
        for (source, part) in [
            ("note \"a\" as N1\nN1 --> A", "`N1` is a note"),
            ("note \"a\" as N1\nA --> N1", "`N1` is a note"),
            ("note \"a\" as N1\nstate N1 #red", "`N1` is a note"),
            ("note \"a\" as N1\nN1 : words", "`N1` is a note"),
            ("note \"a\" as N1\nnote right of N1 : b", "`N1` is a note"),
            // By its owner's name too.
            (
                "state A {\n  note \"a\" as N1\n}\nA.N1 --> B",
                "`N1` is a note",
            ),
            (
                "state A {\n  note \"a\" as N1\n}\nstate A.N1 #red",
                "`N1` is a note",
            ),
            // PlantUML takes no note of its own without a name.
            ("note \"a\"", "needs a name"),
            ("state A\nnote \"a\" as A", "declared already"),
            ("note \"a\" as", "one name"),
            ("note \"\" as N1", "needs text"),
        ] {
            let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
            assert!(err.reason.contains(part), "{source}: {}", err.reason);
        }
    }

    /// A note on the transition written last, in a block or on its line,
    /// and what it declines.
    #[test]
    fn a_note_on_link_goes_with_the_transition_before_it() {
        let d = diagram(
            "@startuml\n[*] --> A\nA --> B : go\nnote on link\n  counts\nend note\nB --> A\nnote on link : back\nA --> C\nnote on link: on\n@enduml\n",
        );
        let notes: Vec<(&str, usize, Option<usize>)> = d
            .root
            .edges
            .iter()
            .map(|e| {
                e.note
                    .as_ref()
                    .map_or(("", 0, None), |n| (n.value.as_str(), n.line, n.col))
            })
            .collect();
        assert_eq!(
            notes,
            [
                ("", 0, None),
                ("counts", 4, None),
                ("back", 7, Some(15)),
                ("on", 9, Some(14))
            ]
        );
        for (source, part) in [
            ("note on link : n", "needs a transition before it"),
            (
                "A -[hidden]-> B\nnote on link : n",
                "hidden arrow takes no note",
            ),
            ("A --> B\nnote on link : n\nnote on link : m", "one note"),
            (
                "A --> B\nnote left on link : n",
                "`note left on link` is not supported yet",
            ),
            (
                "A --> B\nnote on link #red : n",
                "`note on link #red : n` is not supported yet",
            ),
            ("A --> B\nnote on link :", "needs text"),
        ] {
            let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
            assert!(err.reason.contains(part), "{source}: {}", err.reason);
        }
    }

    /// A state's style in one word (`#pink;line:red;line.bold;text:red`),
    /// before its description, whose colon is not one of the style's.
    #[test]
    fn a_state_takes_its_style_in_one_word() {
        let d = diagram(
            "@startuml\nstate s2 #pink;line:red;line.bold;text:red : s2 description\nstate s3 #line.dotted;line:blue\nstate s4 ##[bold]\nstate s5 #red:said\n@enduml\n",
        );
        let s2 = node(&d.root, "s2");
        assert_eq!(s2.fill.as_deref(), Some("pink"));
        assert_eq!(s2.line_color.as_deref(), Some("red"));
        assert_eq!(s2.text_color.as_deref(), Some("red"));
        assert!(s2.border_bold && s2.border_dash == Dash::Solid);
        assert_eq!(s2.description[0].value, "s2 description");
        let s3 = node(&d.root, "s3");
        assert_eq!((s3.fill.as_deref(), s3.border_dash), (None, Dash::Dotted));
        // A bold border in the border's own color.
        let s4 = node(&d.root, "s4");
        assert!(s4.border_bold && s4.line_color.is_none());
        // A colon after a plain color starts the description.
        assert_eq!(node(&d.root, "s5").description[0].value, "said");
        // Each `state` line says the whole look, as PlantUML reads it.
        let again = diagram(
            "@startuml\nstate A #pink\nstate A {\n  state I\n}\nstate B #line.bold\nstate B #palegreen\nstate C ##[dotted]blue\nstate C #line:red\n@enduml\n",
        );
        let a = node(&again.root, "A");
        assert_eq!(a.fill, None);
        let b = node(&again.root, "B");
        assert_eq!(
            (b.fill.as_deref(), b.border_bold),
            (Some("#palegreen"), false)
        );
        let c = node(&again.root, "C");
        assert_eq!(
            (c.line_color.as_deref(), c.border_dash),
            (Some("red"), Dash::Solid)
        );
        let err = declined("@startuml\nstate s #pink;line.wavy\n@enduml\n");
        assert!(err.reason.contains("`line.wavy`"), "{}", err.reason);
    }

    /// Entry and exit points, drawn as their stereotype says, inside a
    /// state with states only.
    #[test]
    fn a_point_stands_inside_the_state_on_whose_border_it_is() {
        let d = diagram(
            "@startuml\nstate S {\n  state a <<entryPoint>>\n  state b <<exitPoint>>\n  state c <<inputPin>>\n  state e <<expansionOutput>>\n}\n@enduml\n",
        );
        let s = node(&d.root, "S");
        let seen: Vec<(Kind, Option<Point>)> = s
            .children
            .nodes
            .iter()
            .map(|n| (n.kind, n.point()))
            .collect();
        assert_eq!(
            seen,
            [
                (Kind::Entry, Some(Point::Circle)),
                (Kind::Exit, Some(Point::Circle)),
                (Kind::Entry, Some(Point::Pin)),
                (Kind::Exit, Some(Point::Expansion)),
            ]
        );
        for (source, part) in [
            ("state a <<entryPoint>>", "belongs inside the state"),
            (
                "state S {\n  [*] --> A\n  --\n  state b <<exitPoint>>\n}",
                "concurrent region",
            ),
        ] {
            let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
            assert!(err.reason.contains(part), "{source}: {}", err.reason);
        }
    }

    /// A state that receives a signal is a state, its stereotype kept.
    #[test]
    fn a_receiving_state_is_a_state() {
        let d = diagram(
            "@startuml\nstate \"Req(Id)\" as R <<sdlreceive>>\nstate S <<SDLreceive>> {\n  state I\n}\n@enduml\n",
        );
        let r = node(&d.root, "R");
        assert_eq!((r.kind, r.receives()), (Kind::State, true));
        // One with states inside draws no tab.
        assert!(!node(&d.root, "S").receives());
    }

    /// A start or an end with a name (`state s1 <<start>>`) is one of its
    /// own, beside the container's `[*]`.
    #[test]
    fn a_named_start_stands_beside_the_one_without_a_name() {
        let d = diagram(
            "@startuml\nstate s1 <<start>>\nstate e1 <<end>>\n[*] --> A\ns1 --> A\nA --> e1\nA --> [*]\n@enduml\n",
        );
        let kinds = |kind: Kind| d.root.nodes.iter().filter(|n| n.kind == kind).count();
        assert_eq!((kinds(Kind::Start), kinds(Kind::End)), (2, 2));
        // Declared again as what it is, it stays that; as another kind, it
        // says so.
        let again =
            diagram("@startuml\nstate s1 <<start>>\nstate s1 <<start>>\ns1 --> A\n@enduml\n");
        assert_eq!(again.root.nodes[0].kind, Kind::Start);
        let other = declined("@startuml\nstate s1 <<start>>\nstate s1 <<choice>>\n@enduml\n");
        assert!(
            other.reason.contains("already another kind"),
            "{}",
            other.reason
        );
    }

    /// REQ-075: an arrow turned with a word or a start of one, before or
    /// after its style, says where its second state stands; one that
    /// points back runs from that state, the other way.
    #[test]
    fn an_arrow_says_which_way_it_points() {
        for (arrow, from, toward) in [
            ("A -left-> B", "A", Toward::Left),
            ("A -Up-> B", "A", Toward::Up),
            ("A -d-> B", "A", Toward::Down),
            ("A -ri-> B", "A", Toward::Right),
            ("A <-l- B", "B", Toward::Right),
            ("A -[#red]up-> B", "A", Toward::Up),
            ("A -up[#red,dashed]-> B", "A", Toward::Up),
            ("A <-[dashed]right- B", "B", Toward::Left),
        ] {
            let d = diagram(&format!("@startuml\n{arrow}\n@enduml\n"));
            let edge = &d.root.edges[0];
            assert_eq!(d.root.nodes[edge.from].key, from, "{arrow}");
            assert_eq!(edge.toward, Some(toward), "{arrow}");
        }
        // A word after the dashes is a name, not a way.
        let d = diagram("@startuml\nA --> up\nup --> B : left\n@enduml\n");
        assert!(d.root.edges.iter().all(|edge| edge.toward.is_none()));
        // As many dashes as PlantUML takes, around a word or a style.
        for (arrow, from, toward) in [
            ("A --left-> B", "A", Some(Toward::Left)),
            ("A <-up-- B", "B", Some(Toward::Down)),
            ("A -[#red]--> B", "A", None),
            ("A --[#red]-> B", "A", None),
            // One dash holds the second state beside the first, in the
            // order written.
            ("A -> B", "A", Some(Toward::Right)),
            ("A->B", "A", Some(Toward::Right)),
            ("A <- B", "B", Some(Toward::Left)),
            ("A --> B", "A", None),
            ("A <--- B", "B", None),
        ] {
            let d = diagram(&format!("@startuml\n{arrow}\n@enduml\n"));
            let edge = &d.root.edges[0];
            assert_eq!(d.root.nodes[edge.from].key, from, "{arrow}");
            assert_eq!(edge.toward, toward, "{arrow}");
        }
        // A `[` in a label or a description is no style.
        let d = diagram("@startuml\nA --> B : time-out[5s]\nA : entry / re-try[3]\n@enduml\n");
        assert_eq!(
            d.root.edges[0].label.as_ref().unwrap().value,
            "time-out[5s]"
        );
        // A word PlantUML does not take, as it refuses it.
        for arrow in ["A -dow-> B", "A -lef-> B", "A -foo[#red]-> B", "A <-rig- B"] {
            let err = declined(&format!("@startuml\n{arrow}\n@enduml\n"));
            assert!(
                err.refused && err.reason.contains("turns no arrow"),
                "{arrow}: {err:?}"
            );
        }
        // As if the flow ran down, and turned with it.
        assert_eq!(Toward::Right.laid(), (Some(true), false));
        assert_eq!(Toward::Left.laid(), (Some(false), false));
        assert_eq!(Toward::Up.laid(), (None, true));
        assert_eq!(Toward::Down.laid(), (None, false));
    }

    /// The tree holds a name once; where its lines write it is kept
    /// beside it, with the states around each line.
    #[test]
    fn every_line_that_names_a_state_is_kept() {
        let d = diagram(
            "@startuml\nstate \"Long\" as P {\n  [*] --> X\n  --\n  Y <-- X2 : back\n}\nP : busy\n@enduml\n",
        );
        let names: Vec<(&str, usize, bool, String)> = d
            .names
            .iter()
            .map(|m| {
                let place: Vec<String> = m.place.iter().map(|(s, r)| format!("{s}/{r}")).collect();
                (m.name.as_str(), m.line, m.declares, place.join(" "))
            })
            .collect();
        assert_eq!(
            names,
            [
                ("P", 1, true, String::new()),
                ("X", 2, false, "P/0".to_owned()),
                ("X2", 4, false, "P/1".to_owned()),
                ("Y", 4, false, "P/1".to_owned()),
                ("P", 6, false, String::new()),
            ]
        );
        assert_eq!(d.names[0].shown, "Long");
    }

    #[test]
    fn arrows_and_regions_as_plantuml_takes_them() {
        diagram("@startuml\nA -> B\nB ---> C\nA <-- C\nC -[#red,dashed]-> A\n@enduml\n");
        for (source, part) in [
            ("A ->> B", "`->>` is no arrow"),
            ("A -->--> B", "`-->-->` is no arrow"),
            ("A <<- B", "`<<-` is no arrow"),
            ("A -[red]-> B", "arrow style `red`"),
            ("A -[norank]-> B", "arrow style `norank`"),
        ] {
            let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
            assert_eq!(err.line, Some(1), "{source}: {err:?}");
            assert!(err.reason.contains(part), "{source}: {}", err.reason);
        }
        // A second or later region keeps its states to itself; the first is
        // part of the state around it.
        let regions = |inside: &str, after: &str| {
            format!(
                "@startuml\n[*] --> S\nstate A {{\n  [*] --> X\n  X --> S\n  --\n  [*] --> Y\n  {inside}\n}}\n{after}\n@enduml\n"
            )
        };
        diagram(&regions("Y --> Z", "X --> S"));
        for (inside, after, line) in [
            ("Y --> S", "", 7),
            ("Y --> X", "", 7),
            ("[*] --> S", "", 7),
            ("Y --> Z", "Z --> S", 9),
        ] {
            let err = declined(&regions(inside, after));
            assert_eq!(err.line, Some(line), "{inside} / {after}: {err:?}");
            assert!(
                err.reason.contains("second concurrent region"),
                "{}",
                err.reason
            );
        }
        // An alias declared at the top and named in a later region: the
        // refusal says where it was declared and how to keep it there.
        let err = declined(
            "@startuml\nstate \"Engine cut off\" as Cutoff\n[*] --> Flight\nstate Flight {\n  [*] --> Ascent\n  ||\n  [*] --> Idle\n  Idle --> Cutoff\n}\n@enduml\n",
        );
        assert_eq!(err.line, Some(7));
        assert!(
            err.reason.contains("named first 6 lines above")
                && err.reason.contains("declare `Cutoff` inside this region"),
            "{}",
            err.reason
        );
    }

    #[test]
    fn a_separator_outside_any_state_splits_the_diagram() {
        // Side by side either way, as PlantUML draws it; each region has
        // its own start, and a later state lands in the region it is in.
        let d = diagram(
            "@startuml\n[*] --> A\nA --> [*]\n--\n[*] --> X\n||\nstate S {\n  [*] --> In\n}\n[*] --> S\n@enduml\n",
        );
        assert_eq!(d.root.split, Some(Split::Beside));
        assert_eq!(d.root.nodes.len(), 3);
        assert!(d.root.nodes.iter().all(|n| n.kind == Kind::Region));
        for region in &d.root.nodes {
            let kinds: Vec<Kind> = region.children.nodes.iter().map(|n| n.kind).collect();
            assert!(kinds.contains(&Kind::Start), "{kinds:?}");
        }
        assert!(node(&d.root.nodes[2].children, "S").composite);
        // A transition from one of them into another is PlantUML's error.
        let err = declined("@startuml\n[*] --> A\n||\n[*] --> X\nX --> A\n@enduml\n");
        assert!(err.refused, "{err:?}");
        assert_eq!(err.line, Some(4));
    }

    #[test]
    fn a_state_names_its_own_history_without_its_name() {
        // Inside `On`, PlantUML makes `On[H]` the history of another `On` inside it.
        let err =
            declined("@startuml\nstate On {\n  [*] --> A\n  A --> On[H] : back\n}\n@enduml\n");
        assert_eq!(err.line, Some(3), "{err:?}");
        assert!(err.reason.contains("write `[H]`"), "{}", err.reason);
        diagram(
            "@startuml\nstate On {\n  [*] --> A\n  A --> [H] : back\n}\nB --> On[H*]\n@enduml\n",
        );
    }

    #[test]
    fn the_player_is_one_flat_container() {
        let diagram = diagram(include_str!("../../../../examples/player.puml"));
        assert_eq!(diagram.frame.title.unwrap().value, "A media player");
        assert_eq!(diagram.root.nodes.len(), 5);
        assert_eq!(diagram.root.edges.len(), 8);
        assert!(
            diagram
                .root
                .nodes
                .iter()
                .any(|node| node.kind == Kind::Start)
        );
        assert!(diagram.root.nodes.iter().any(|node| node.kind == Kind::End));
        assert!(
            diagram
                .root
                .edges
                .iter()
                .any(|edge| edge.from == edge.to
                    && edge.label.as_ref().unwrap().value == "next track")
        );
        let close = diagram
            .root
            .edges
            .iter()
            .find(|edge| edge.label.as_ref().is_some_and(|t| t.value == "close"))
            .unwrap();
        assert_eq!(diagram.root.nodes[close.to].kind, Kind::End);
    }

    #[test]
    fn a_transition_into_its_own_state_is_held_around_it() {
        // REQ-072: the container around the outer state holds it, as a
        // crossing whose one end holds the other.
        let d = diagram(
            "@startuml\nstate Outer {\n  state Inner\n}\nInner --> Outer\nOuter --> Inner : again\n@enduml\n",
        );
        let ends: Vec<(&[usize], &[usize])> = d
            .root
            .crossings
            .iter()
            .map(|c| (c.from.as_slice(), c.to.as_slice()))
            .collect();
        assert_eq!(ends, [(&[0, 0][..], &[0][..]), (&[0][..], &[0, 0][..])]);
    }

    #[test]
    fn a_name_inside_another_state_is_that_state() {
        let diagram =
            diagram("@startuml\nstate Outer {\n  state Inner\n}\nIdle --> Inner : go\n@enduml\n");
        let root = &diagram.root;
        assert_eq!(root.nodes.len(), 2, "no second Inner at the top");
        assert!(root.edges.is_empty());
        assert_eq!(root.crossings.len(), 1);
        let crossing = &root.crossings[0];
        let outer = root.nodes.iter().position(|n| n.key == "Outer").unwrap();
        let idle = root.nodes.iter().position(|n| n.key == "Idle").unwrap();
        assert_eq!(crossing.from, vec![idle]);
        assert_eq!(crossing.to, vec![outer, 0]);
        assert_eq!((crossing.arrow.from, crossing.arrow.to), (idle, outer));
        assert_eq!(crossing.arrow.label.as_ref().unwrap().value, "go");
    }

    #[test]
    fn a_transition_between_two_inner_states_stays_in_their_state() {
        let diagram =
            diagram("@startuml\nstate Outer {\n  state A\n  state B\n}\nA --> B\n@enduml\n");
        let outer = node(&diagram.root, "Outer");
        assert_eq!(outer.children.edges.len(), 1);
        assert!(diagram.root.crossings.is_empty());
    }

    /// PlantUML's own example: `Configuring` is made inside `NotShooting`,
    /// and `state Configuring {` later opens it there.
    #[test]
    fn a_state_only_a_transition_made_moves_where_it_is_declared() {
        // PlantUML 1.2026.8 draws `Configuring` beside `NotShooting`: a
        // transition inside made it, the body outside places it.
        let d = diagram(
            "@startuml\n[*] --> NotShooting\nstate NotShooting {\n  [*] --> Idle\n  Idle --> Configuring : EvConfig\n}\nstate Configuring {\n  [*] --> NewValueSelection\n}\n@enduml\n",
        );
        let shooting = node(&d.root, "NotShooting");
        assert!(
            shooting
                .children
                .nodes
                .iter()
                .all(|n| n.key != "Configuring")
        );
        let configuring = node(&d.root, "Configuring");
        assert!(configuring.composite);
        node(&configuring.children, "NewValueSelection");
        // A description moves it too, into another state as well; a
        // transition does not, nor a state declared where it is.
        let moved = |source: &str, outer: &str, key: &str| {
            let d = diagram(&format!("@startuml\n{source}\n@enduml\n"));
            let holder = if outer.is_empty() {
                &d.root
            } else {
                &node(&d.root, outer).children
            };
            assert!(holder.nodes.iter().any(|n| n.key == key), "{source}");
        };
        moved(
            "state On {\n  [*] --> Idle\n  Idle --> Playing : play\n}\nPlaying : fault",
            "",
            "Playing",
        );
        moved(
            "state On {\n  [*] --> Idle\n  Idle --> Playing : play\n}\nstate Off {\n  Playing : fault\n}",
            "Off",
            "Playing",
        );
        moved(
            "state On {\n  [*] --> Idle\n  Idle --> Playing : play\n}\nPlaying --> Off : stop",
            "On",
            "Playing",
        );
        moved(
            "state On {\n  state Playing\n}\nPlaying : fault",
            "On",
            "Playing",
        );
        // Across a concurrent region PlantUML refuses it too: "The state C
        // cannot be used here" (REQ-140), a mistake, not a lack.
        let err = declined(
            "@startuml\nstate On {\n  [*] --> A\n  --\n  [*] --> B\n  B --> C\n}\nC : here\n@enduml\n",
        );
        assert!(err.refused, "{err:?}");
        assert_eq!(err.line, Some(7));
        assert!(
            err.reason
                .starts_with("`C`, made on line 6, cannot move into a concurrent region"),
            "{}",
            err.reason
        );
        // So do these, which PlantUML 1.2026.8 refuses alike: made in the
        // first region, declared in the second; made in the second and
        // described in a state inside it; made outside, described in the
        // second.
        for (source, made) in [
            (
                "state M {\n  [*] --> Idle\n  Idle --> BREWING : start\n  --\n  [*] --> Heat\n  state BREWING #LightBlue\n}",
                4,
            ),
            (
                "state On {\n  [*] --> A\n  --\n  [*] --> B\n  state Inner {\n    B : x\n  }\n}",
                5,
            ),
            (
                "[*] --> A\nA --> C\nstate On {\n  [*] --> X\n  --\n  C : here\n}",
                3,
            ),
        ] {
            let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
            assert!(
                err.refused && err.reason.contains(&format!("made on line {made},")),
                "{source}: {err:?}"
            );
        }
    }

    /// PlantUML's own example: a quoted name is shown, on either side of
    /// `as`.
    #[test]
    fn an_alias_on_either_side_of_as() {
        let diagram = diagram(
            "@startuml\nstate alias1\nstate \"alias2\"\nstate \"long name\" as alias3\nstate alias4 as \"long name\"\nalias1 -> alias2\nalias2 -> alias3\nalias3 -> alias4\n@enduml\n",
        );
        let shown: Vec<(&str, &str)> = diagram
            .root
            .nodes
            .iter()
            .map(|n| (n.key.as_str(), n.label.value.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("alias1", "alias1"),
                ("alias2", "alias2"),
                ("alias3", "long name"),
                ("alias4", "long name"),
            ]
        );
        assert_eq!(diagram.root.edges.len(), 3);
    }

    /// PlantUML's own example: `A.X` is `X` inside `A`.
    #[test]
    fn a_dotted_name_is_a_state_inside_another() {
        let diagram = diagram(
            "@startuml\nstate A.X\nstate A.Y\nstate B.Z\nX --> Z\nZ --> Y\nB.Z --> A.Y : back\n@enduml\n",
        );
        let keys: Vec<&str> = diagram.root.nodes.iter().map(|n| n.key.as_str()).collect();
        assert_eq!(keys, ["A", "B"]);
        let a = node(&diagram.root, "A");
        assert!(a.composite);
        let inside: Vec<&str> = a
            .children
            .nodes
            .iter()
            .map(|n| n.label.value.as_str())
            .collect();
        assert_eq!(inside, ["X", "Y"]);
        node(&node(&diagram.root, "B").children, "Z");
        assert_eq!(diagram.root.crossings.len(), 3);
        let err = declined("@startuml\nstate A.\n@enduml\n");
        assert!(err.reason.contains("empty part"), "{}", err.reason);
    }

    #[test]
    fn states_named_x_and_o_are_states_and_heads_still_decline() {
        let diagram = diagram("@startuml\nX --> O\nO -> x : back\n@enduml\n");
        let keys: Vec<&str> = diagram.root.nodes.iter().map(|n| n.key.as_str()).collect();
        assert_eq!(keys, ["X", "O", "x"]);
        assert_eq!(diagram.root.edges.len(), 2);
        for arrow in [
            "a x-> b",
            "a ->o b",
            "a o-> b",
            "a -[#red]->o b",
            "a o-[#red]-> b",
        ] {
            let err = declined(&format!("@startuml\n{arrow}\n@enduml\n"));
            assert!(err.reason.contains("arrow"), "{arrow}: {}", err.reason);
        }
    }

    #[test]
    fn a_history_sits_in_its_state() {
        let diagram = diagram(
            "@startuml\nstate Idle\nstate Busy {\n  [*] --> Work\n  Idle --> [H] : resume\n}\nIdle --> Busy[H*] : deep\nIdle --> Busy[H] : again\n@enduml\n",
        );
        let busy = node(&diagram.root, "Busy");
        let kinds: Vec<Kind> = busy.children.nodes.iter().map(|n| n.kind).collect();
        assert_eq!(
            kinds,
            [Kind::Start, Kind::State, Kind::History, Kind::DeepHistory],
            "`[H]` and `Busy[H]` are one mark"
        );
        let into: Vec<usize> = diagram
            .root
            .crossings
            .iter()
            .map(|c| c.to[c.to.len() - 1])
            .collect();
        assert_eq!(into, [2, 3, 2]);
    }

    #[test]
    fn a_history_may_come_before_its_state() {
        let diagram = diagram(
            "@startuml\n[*] --> Idle\nIdle --> Later[H] : back\nstate Later {\n  [*] --> Work\n}\n@enduml\n",
        );
        let later = node(&diagram.root, "Later");
        assert!(later.composite);
        assert_eq!(later.children.nodes[0].kind, Kind::History);
        node(&later.children, "Work");
    }

    #[test]
    fn a_history_without_its_state_declines() {
        let err = declined("@startuml\n[*] --> A\nA --> [H]\n@enduml\n");
        assert_eq!(err.line, Some(2));
        let err = declined(
            "@startuml\nstate A {\n  [*] --> B\n  --\n  [*] --> C\n}\nAway --> A[H]\n@enduml\n",
        );
        assert!(err.reason.contains("concurrent regions"), "{}", err.reason);
    }

    #[test]
    fn regions_split_a_state_and_move_what_it_held() {
        let diagram = diagram(
            "@startuml\nstate Away\nstate A {\n  state B\n  Away --> B\n  --\n  [*] --> C\n}\n@enduml\n",
        );
        let a = node(&diagram.root, "A");
        assert_eq!(a.children.split, Some(Split::Stacked));
        assert_eq!(a.children.nodes.len(), 2);
        assert!(a.children.nodes.iter().all(|n| n.kind == Kind::Region));
        node(&a.children.nodes[0].children, "B");
        node(&a.children.nodes[1].children, "C");
        let crossing = &diagram.root.crossings[0];
        assert_eq!(crossing.to, vec![1, 0, 0], "B moved into the first region");
    }

    #[test]
    fn regions_side_by_side() {
        let diagram = diagram("@startuml\nstate A {\n  state B\n  ||\n  state C\n}\n@enduml\n");
        assert_eq!(node(&diagram.root, "A").children.split, Some(Split::Beside));
    }

    #[test]
    fn mixed_and_empty_regions_decline() {
        let err = declined(
            "@startuml\nstate A {\n  state B\n  --\n  state C\n  ||\n  state D\n}\n@enduml\n",
        );
        assert_eq!(err.line, Some(5));
        assert!(err.reason.contains("mixes"), "{}", err.reason);
        let err = declined("@startuml\nstate A {\n  state B\n  --\n}\n@enduml\n");
        assert_eq!(err.line, Some(3));
        assert!(err.reason.contains("needs a state"), "{}", err.reason);
    }

    #[test]
    fn aliases_descriptions_notes_and_stereotypes() {
        let diagram = diagram(
            "@startuml\nstate \"Playing track\" as Playing #pink\nPlaying : waits\nstate Pick <<choice>>\nnote right of Playing : here\n[*] --> Playing\n@enduml\n",
        );
        let playing = node(&diagram.root, "Playing");
        assert_eq!(playing.label.value, "Playing track");
        assert_eq!(playing.fill.as_deref(), Some("#pink"));
        assert_eq!(playing.description[0].value, "waits");
        assert_eq!(node(&diagram.root, "Pick").kind, Kind::Choice);
        assert_eq!(diagram.root.notes.len(), 1);
        assert_eq!(diagram.root.notes[0].side, Side::Right);
    }

    #[test]
    fn a_multibyte_character_beside_an_arrow_does_not_panic() {
        let source = "@startuml\nA \u{feff}-[#red]-> B\n@enduml\n";
        let (_, lines) = crate::source::body(source).unwrap();
        let _ = parse(&lines);
    }

    #[test]
    fn a_point_outside_a_state_declines_at_its_line() {
        let err = declined("@startuml\nstate X <<entrypoint>>\n@enduml\n");
        assert_eq!(err.line, Some(1));
        assert!(err.reason.contains("entry point"), "{}", err.reason);
    }

    /// `: words` or `:Clerk:` describes no state, as PlantUML says too
    /// (found by fuzzing: a state without a name, which convert fell on).
    #[test]
    fn a_description_without_a_state_declines() {
        for line in [":Clerk:", ": words"] {
            let err = declined(&format!("@startuml\n[*] --> L\n{line}\n@enduml\n"));
            assert_eq!(err.line, Some(2), "{line}");
            assert!(err.reason.contains("describes no state"), "{}", err.reason);
        }
    }

    #[test]
    fn activity_keeps_a_diagram_that_also_has_a_state_marker() {
        let err = crate::parse("@startuml\nstart\n[*] --> A\nstop\n@enduml").unwrap_err();
        assert!(err.line.is_some(), "{err:?}");
    }

    #[test]
    fn a_sequence_stays_a_sequence_and_a_state_is_a_state() {
        assert!(matches!(
            crate::parse("@startuml\nA -> B\n@enduml"),
            Ok(crate::Diagram::Sequence(_))
        ));
        assert!(matches!(
            crate::parse("@startuml\n[*] --> Idle\n@enduml"),
            Ok(crate::Diagram::State(_))
        ));
    }

    #[test]
    fn left_to_right_is_recorded_on_the_container() {
        let diagram =
            diagram("@startuml\nstate Box {\n  left to right direction\n  [*] --> A\n}\n@enduml\n");
        assert_eq!(diagram.root.direction, Direction::Down);
        assert_eq!(
            node(&diagram.root, "Box").children.direction,
            Direction::Right
        );
        // At the top, it lays out what states and their regions hold too,
        // but for a state that says otherwise.
        let diagram = self::diagram(
            "@startuml\nleft to right direction\nstate Flight {\n  [*] --> Ascent\n  ||\n  [*] --> Idle\n}\nstate Pad {\n  top to bottom direction\n  [*] --> Fuel\n}\n@enduml\n",
        );
        let flight = &node(&diagram.root, "Flight").children;
        assert_eq!(flight.direction, Direction::Right);
        assert!(
            flight
                .nodes
                .iter()
                .all(|region| region.children.direction == Direction::Right)
        );
        assert_eq!(
            node(&diagram.root, "Pad").children.direction,
            Direction::Down
        );
        // A state that sets its own and is split keeps it in every region.
        let diagram = self::diagram(
            "@startuml\nleft to right direction\nstate Flight {\n  top to bottom direction\n  [*] --> A\n  ||\n  [*] --> B\n}\n@enduml\n",
        );
        let flight = &node(&diagram.root, "Flight").children;
        assert_eq!(flight.direction, Direction::Down);
        assert!(
            flight
                .nodes
                .iter()
                .all(|region| region.children.direction == Direction::Down)
        );
    }
}
