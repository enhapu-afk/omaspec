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

mod arrow;
mod decl;
#[cfg(test)]
mod tests;

use arrow::{
    braces, description, description_colon, is_separator, label_colon, not_a_name, note_head,
    plain_name, refused, transition,
};
use decl::{
    apply, declaration, empty_region, history, marker_node, on_borders, plain_node, region_node,
};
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
    /// The last state declared or described, for a `note left/right/top/bottom`
    /// without `of` (which PlantUML attaches to it).
    last_state: Option<String>,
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
        if let Some(rest) = keyword(text, "note")
            && is_state_note_head(rest)
            && transition(text, no).is_none()
        {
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
                let mut cur_place = self.place.clone();
                let parts: Vec<&str> = decl.key.split('.').collect();
                for (i, seg) in parts.iter().enumerate() {
                    if !seg.is_empty() {
                        self.written
                            .push(crate::Mention::declared(seg, seg, decl.line).within(&cur_place));
                        if i + 1 < parts.len() {
                            cur_place.push(((*seg).to_owned(), 0));
                        }
                    }
                }
                let last = parts.last().copied().unwrap_or_default().to_owned();
                decl.label.clone_from(&last);
                decl.key = last;
                path
            }
            None => self.push(plain_node(&decl.key, &decl.label, decl.line)),
        };
        apply(self.node_mut(&path), &decl)?;
        self.last_state = Some(decl.key.clone());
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
            if name == "[*]" {
                continue;
            }
            if let Some((owner, _)) = history(name) {
                if !owner.is_empty() {
                    self.written
                        .push(crate::Mention::used(owner, line).within(&self.place));
                }
            } else {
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
                note_color: None,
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
        let target_name = match head.target {
            Some(target) => {
                if target == "[*]" {
                    return Err(Declined::at(no, "a note on `[*]` is not supported yet"));
                }
                self.written
                    .push(crate::Mention::used(&target, no).within(&self.place));
                target
            }
            None => match &self.last_state {
                Some(last) => last.clone(),
                None => {
                    return Err(Declined::refused(
                        no,
                        "a state note without `of` needs a `state` declaration before it; use `note bottom of <State>` or `legend bottom … end legend`",
                    ));
                }
            },
        };
        let path = self.resolve(&target_name, no);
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
        let (alias, colors) = match alias.find(char::is_whitespace) {
            Some(at) => (&alias[..at], alias[at..].trim()),
            None => (alias, ""),
        };
        if alias.is_empty() || alias.contains('"') || alias.starts_with('#') {
            return Err(Declined::at(no, "a note's `as` needs one name"));
        }
        let inline = if colors.is_empty() {
            None
        } else if colors.starts_with('#') {
            Some(crate::color::Inline::read(colors).map_err(|err| Declined::at(no, err))?)
        } else {
            return Err(Declined::at(no, "a note's `as` needs one name"));
        };
        if self.find(alias).is_some() {
            return Err(Declined::at(no, format!("`{alias}` is declared already")));
        }
        let mut node = plain_node(alias, "", no);
        node.kind = Kind::Note;
        node.label = label;
        if let Some(inline) = inline {
            node.fill = inline.fill;
            node.line_color = inline.line;
            node.text_color = inline.text;
        }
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
        let Some(after) = on_link(rest).or_else(|| {
            let side = rest.split_whitespace().next()?;
            ["left", "right", "top", "bottom"]
                .contains(&side.to_ascii_lowercase().as_str())
                .then(|| keyword(rest, side).and_then(on_link))
                .flatten()
        }) else {
            return Ok(None);
        };
        let mut after = after.trim_start();
        let mut color = None;
        if after.starts_with('#') {
            let word = &after[..after.find(char::is_whitespace).unwrap_or(after.len())];
            let end = match word.find(':') {
                Some(colon) if !crate::color::Inline::written(word) => colon,
                _ => word.len(),
            };
            color = Some(after[..end].to_owned());
            after = after[end..].trim_start();
        }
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
        arrow.note_color = color;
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
        self.last_state = Some(name.to_owned());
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

fn starts_note_word(text: &str, word: &str) -> bool {
    let Some(head) = text.get(..word.len()) else {
        return false;
    };
    if !head.eq_ignore_ascii_case(word) {
        return false;
    }
    matches!(
        text[word.len()..].chars().next(),
        None | Some(' ' | '\t' | ':' | '#')
    )
}

/// Whether `rest` after `note` opens a PlantUML state note (`left`, `right`,
/// `top`, `bottom`, `over`, `on link`, `as`, `"..." as`, or `#color ...`)
/// rather than referencing a state named `Note` (`Note --> Done`, `Note : desc`).
fn is_state_note_head(rest: &str) -> bool {
    let mut after = rest.trim_start();
    if let Some(next) = after.strip_prefix('#') {
        let end = next.find(char::is_whitespace).unwrap_or(next.len());
        after = next[end..].trim_start();
    }
    after.starts_with('"')
        || starts_note_word(after, "left")
        || starts_note_word(after, "right")
        || starts_note_word(after, "top")
        || starts_note_word(after, "bottom")
        || starts_note_word(after, "over")
        || starts_note_word(after, "as")
        || keyword(after, "on").is_some_and(|tail| starts_note_word(tail, "link"))
}
