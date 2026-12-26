//! From the body's lines to a [`Diagram`], the way PlantUML's activity
//! commands read them: open blocks on a stack, an arrow waiting for the
//! step it leads to, the swimlane of every step. A line the parser does
//! not understand declines the whole diagram, naming that line.

use super::words::{
    ActionEnd, action_end, action_start, backward, else_if, group, repeat_tail, squeezed,
    test_and_label, two_words, until_action_end, until_semicolon, while_tail, word,
};
use super::{
    ActionShape, Arrow, Backward, Branch, Diagram, Flow, FrameKind, Lane, LineStyle, Node, Note,
    Parallel, Step, Text,
};
use crate::Declined;
use crate::common::{Frame, block, keyword, snippet, text_at};
use crate::source::{Line, starts_with_ci};

#[cfg(test)]
mod tests;
/// Whether the lines of an `@startuml` diagram are an activity diagram:
/// one of them is written only there.
pub fn is_activity(lines: &[Line]) -> bool {
    lines.iter().enumerate().any(|(i, l)| {
        marks_activity(l.text) || opens_long_action(l.text, lines[i + 1..].iter().map(|l| l.text))
    })
}

/// Whether `line`, with the lines `after` it, opens a long action:
/// `:Title:` on a line of its own whose action ends with `;` on a later
/// line, not the actor shorthand of a use case diagram.
fn opens_long_action<'a>(line: &str, after: impl IntoIterator<Item = &'a str>) -> bool {
    line.starts_with(':')
        && !line.ends_with(';')
        && after
            .into_iter()
            .take_while(|next| !next.starts_with(':'))
            .any(|next| next.ends_with(';'))
}

/// `- Action` or `* Action`, PlantUML's list of actions: the marks and the
/// text. `None` for anything else, such as an arrow (`->`).
fn list_item(text: &str) -> Option<(usize, &str)> {
    let mark = text.chars().next().filter(|c| matches!(c, '-' | '*'))?;
    let depth = text.chars().take_while(|&c| c == mark).count();
    let rest = &text[depth..];
    let single_dash = mark == '-' && depth == 1;
    (rest.starts_with(char::is_whitespace)
        && !rest.trim().is_empty()
        && (mark == '*' || single_dash))
        .then(|| (depth, rest.trim()))
}

/// An item of a list that marks an activity diagram: `- class C` and the
/// other kinds of class after a sign declare a private class, as
/// PlantUML reads them, where nothing else makes the diagram one; in an
/// activity diagram they are items all the same.
fn marks_list(text: &str) -> bool {
    let Some((depth, rest)) = list_item(text) else {
        return false;
    };
    let kind = |word: &str| {
        rest.strip_prefix(word)
            .is_some_and(|after| after.starts_with(char::is_whitespace))
    };
    let declares =
        text.starts_with('-') && depth == 1 && crate::structure::SIGNED_KINDS.into_iter().any(kind);
    !declares
}

/// `:hello;` is an action. `:User:`, `:User:/` (a business actor) and
/// `:User: --> (Login)` are the actor shorthand of a use case diagram, so
/// they do not count.
fn starts_action(text: &str) -> bool {
    if !text.starts_with(':') {
        return false;
    }
    let Some(end) = text[1..].find(':') else {
        return true;
    };
    if end == 0 {
        return true;
    }
    let after = text[end + 2..].trim_start();
    let after = after.strip_prefix('/').map_or(after, str::trim_start);
    if after.is_empty()
        || starts_with_ci(after, "as ")
        || after.eq_ignore_ascii_case("as")
        || after.starts_with("<<")
        || after.starts_with('#')
        || after.starts_with("[[")
    {
        return false;
    }
    // Skip an optional cardinality (`"1"`, `1`) before a relation arrow.
    let arrow_part = if let Some(rest) = after.strip_prefix('"') {
        rest.find('"').map_or(after, |q| rest[q + 1..].trim_start())
    } else {
        match after.find(char::is_whitespace) {
            Some(sp)
                if after[..sp]
                    .chars()
                    .all(|c| c.is_ascii_digit() || "*.,n".contains(c)) =>
            {
                after[sp..].trim_start()
            }
            _ => after,
        }
    };
    // A use case line never ends like an action.
    text.ends_with(';') || !arrow_ahead(arrow_part)
}

/// Whether `text` starts with a line between two elements: at most two
/// head marks (`<|`, `*`, `o`, `x`, …) and then `-`, `.`, `~` or `=`.
fn arrow_ahead(text: &str) -> bool {
    let body = text
        .char_indices()
        .take(3)
        .find(|&(_, c)| {
            !matches!(
                c,
                '<' | '|' | '*' | 'o' | 'O' | 'x' | 'X' | '#' | '+' | '^' | '}' | '{' | '0' | ')'
            )
        })
        .map_or("", |(at, _)| &text[at..]);
    body.starts_with(['-', '.', '~', '='])
}

fn marks_activity(text: &str) -> bool {
    let words = squeezed(text);
    starts_action(text)
        || marks_list(text)
        || text.starts_with("(*)")
        || text.starts_with("(*top)")
        || text.ends_with("(*)")
        || (text.starts_with('#') && text.contains(':'))
        || (text.starts_with('|') && !text.starts_with("||") && text[1..].contains('|'))
        || [
            "start",
            "stop",
            "kill",
            "detach",
            "endif",
            "endwhile",
            "repeat",
            "fork",
            "forkagain",
            "endfork",
            "endmerge",
            "split",
            "splitagain",
            "endsplit",
        ]
        .contains(&words.as_str())
        || ["if", "elseif", "while", "repeatwhile"]
            .iter()
            .any(|w| words.starts_with(&format!("{w}(")))
}

/// Parses an activity diagram from the lines [`crate::source::body`] gives.
pub fn parse(lines: &[Line]) -> Result<Diagram, Declined> {
    let mut p = Parser {
        frame: Frame::styled(super::skin::STYLE),
        ..Parser::default()
    };
    let mut at = 0;
    while at < lines.len() {
        at = match p.frame.line(lines, at)? {
            Some(next) => next,
            None => p.line(lines, at)?,
        };
    }
    p.finish()
}

/// The deepest blocks nest; the layout goes down them recursively.
const MAX_DEPTH: usize = 100;

/// Keywords of PlantUML that Omaspec does not draw yet.
const NOT_YET: [&str; 11] = [
    "break",
    "floating",
    "swimlane",
    "skin",
    "sprite",
    "hide",
    "show",
    "newpage",
    "left to right direction",
    "top to bottom direction",
    "allowmixing",
];

#[derive(Default)]
struct Parser {
    frame: Frame,
    /// Each `label` so far, by its name, with its line.
    labels: std::collections::HashMap<String, usize>,
    lanes: Vec<Lane>,
    /// The swimlane new steps go to.
    lane: usize,
    root: Flow,
    /// Open blocks, the innermost last.
    blocks: Vec<Open>,
    /// `->` waiting for the step it leads to.
    pending: Option<Arrow>,
    /// Whether a step came yet: swimlanes must come first.
    any_step: bool,
    /// A note before the first step of its flow, waiting for it, with
    /// its line and whether it was written `floating note`.
    waiting: Option<(Note, usize, bool)>,
}

/// A block that is open, with what it holds so far.
struct Open {
    what: Opened,
    lane: usize,
    /// The arrow that leads to the block.
    arrow: Option<Arrow>,
    notes: Vec<Note>,
    line: usize,
}

enum Opened {
    If {
        branches: Vec<Branch>,
        current: Branch,
        /// After `else`: `current` is the `else` branch.
        otherwise: bool,
    },
    Switch {
        test: Text,
        cases: Vec<Branch>,
        current: Branch,
        /// Whether a `case` came yet: `current` is its flow.
        open: bool,
    },
    While {
        test: Text,
        yes: Option<Text>,
        body: Flow,
        backward: Option<Box<Backward>>,
    },
    Repeat {
        start: Option<Text>,
        body: Flow,
        backward: Option<Box<Backward>>,
    },
    Parallel {
        split: bool,
        flows: Vec<Flow>,
        current: Flow,
    },
    Group {
        /// `partition`, `group`, `package`, `rectangle` or `card`.
        keyword: &'static str,
        kind: FrameKind,
        title: Text,
        color: Option<String>,
        flow: Flow,
    },
}

impl Open {
    fn keyword(&self) -> &'static str {
        match self.what {
            Opened::If { .. } => "if",
            Opened::Switch { .. } => "switch",
            Opened::While { .. } => "while",
            Opened::Repeat { .. } => "repeat",
            Opened::Parallel { split: true, .. } => "split",
            Opened::Parallel { split: false, .. } => "fork",
            Opened::Group { keyword, .. } => keyword,
        }
    }

    fn closer(&self) -> &'static str {
        match self.what {
            Opened::If { .. } => "endif",
            Opened::Switch { .. } => "endswitch",
            Opened::While { .. } => "endwhile",
            Opened::Repeat { .. } => "repeat while",
            Opened::Parallel { split: true, .. } => "end split",
            Opened::Parallel { split: false, .. } => "end fork",
            Opened::Group { .. } => "}",
        }
    }
}

impl Parser {
    fn line(&mut self, lines: &[Line], at: usize) -> Result<usize, Declined> {
        let Line { no, text, .. } = lines[at];
        let words = squeezed(text);
        // After a `backward`, its note and the end of its loop.
        let ends = match self.blocks.last().map(|open| &open.what) {
            Some(Opened::Repeat {
                backward: Some(_), ..
            }) => Some(("repeat while", two_words(text, "repeat", "while").is_some())),
            Some(Opened::While {
                backward: Some(_), ..
            }) => Some((
                "endwhile",
                two_words(text, "end", "while")
                    .or_else(|| two_words(text, "while", "end"))
                    .is_some(),
            )),
            _ => None,
        };
        if let Some((end, false)) = ends
            && keyword(text, "note").is_none()
            && word(text, "floating")
                .and_then(|rest| keyword(rest, "note"))
                .is_none()
        {
            return Err(Declined::at(
                no,
                format!("anything but a note or `{end}` after `backward` is not supported yet"),
            ));
        }
        if text.starts_with('|') && !text.starts_with("||") {
            self.swimlane(text, no)?;
            return Ok(at + 1);
        }
        match words.as_str() {
            "start" => return self.add(Node::Start, no).map(|()| at + 1),
            "stop" => return self.add(Node::Stop, no).map(|()| at + 1),
            "end" => return self.add(Node::End, no).map(|()| at + 1),
            "kill" | "detach" => return self.add(Node::Detach, no).map(|()| at + 1),
            "endif" => return self.end_if(no).map(|()| at + 1),
            "repeat" => {
                self.open(
                    Opened::Repeat {
                        start: None,
                        body: Flow::default(),
                        backward: None,
                    },
                    no,
                )?;
                return Ok(at + 1);
            }
            "fork" | "split" => {
                self.open(
                    Opened::Parallel {
                        split: words == "split",
                        flows: Vec::new(),
                        current: Flow::default(),
                    },
                    no,
                )?;
                return Ok(at + 1);
            }
            "forkagain" | "splitagain" => {
                return self.again(words == "splitagain", no).map(|()| at + 1);
            }
            "endfork" | "forkend" => return self.end_parallel(Parallel::Fork, no).map(|()| at + 1),
            "endmerge" => return self.end_parallel(Parallel::Merge, no).map(|()| at + 1),
            "endsplit" | "splitend" => {
                return self.end_parallel(Parallel::Split, no).map(|()| at + 1);
            }
            "}" | "endgroup" | "groupend" => return self.end_group(no).map(|()| at + 1),
            _ => {}
        }
        if text.starts_with("(*") {
            return Err(Declined::at(
                no,
                "the old activity syntax (`(*)`) is not supported yet",
            ));
        }
        fn one<'a>(name: Result<&'a str, &str>, no: usize) -> Result<&'a str, Declined> {
            name.map_err(|name| {
                Declined::at(
                    no,
                    format!(
                        "a connector is named with one letter or digit, as `(A)`, not `({name})`"
                    ),
                )
            })
        }
        // `#red:(A)` is a connector, `:(A);` an action that reads `(A)`, as
        // PlantUML takes them.
        if let Some((color, rest)) = action_start(text) {
            if color.is_some()
                && let Some(name) = connector(rest)
            {
                return self
                    .connector(&lines[at], one(name, no)?, color)
                    .map(|()| at + 1);
            }
            return self.action(lines, at, color, rest);
        }
        if let Some(name) = connector(text) {
            return self
                .connector(&lines[at], one(name, no)?, None)
                .map(|()| at + 1);
        }
        if let Some((depth, rest)) = list_item(text) {
            if depth > 1 {
                return Err(Declined::at(
                    no,
                    "a nested list of actions is not supported yet",
                ));
            }
            let action = Node::Action {
                text: text_at(rest, no),
                color: None,
                shape: ActionShape::Plain,
                note: None,
            };
            return self.add(action, no).map(|()| at + 1);
        }
        if text.starts_with("->") || text.starts_with("-[") {
            return self.arrow(lines, at);
        }
        // `floating note`: Omaspec draws every note as PlantUML draws a
        // floating one, without a tail to its action; a floating note may
        // also stand beside non-action steps (`start`, `stop`, `endif`,
        // `end fork`) or beside another note.
        if let Some(rest) = word(text, "floating").and_then(|rest| word(rest, "note")) {
            return self.note(lines, at, rest, true);
        }
        if let Some(rest) = word(text, "note") {
            return self.note(lines, at, rest, false);
        }
        if self.conditional(text, no)? {
            return Ok(at + 1);
        }
        if let Some(rest) = two_words(text, "repeat", "while") {
            return self.end_repeat(rest, no).map(|()| at + 1);
        }
        if word(text, "backward").is_some() || (text.starts_with('(') && text.contains("backward"))
        {
            return self.backward(text, no).map(|()| at + 1);
        }
        if let Some(rest) = keyword(text, "repeat") {
            return self.repeat_action(lines, at, rest);
        }
        if let Some(rest) =
            two_words(text, "end", "while").or_else(|| two_words(text, "while", "end"))
        {
            return self.end_while(rest, no).map(|()| at + 1);
        }
        if let Some(rest) = word(text, "while") {
            return self.start_while(rest, no).map(|()| at + 1);
        }
        // `endswitch`, as one word with nothing after it, as PlantUML
        // takes it.
        if let Some(rest) = two_words(text, "end", "switch") {
            if !starts_with_ci(text, "endswitch") {
                return Err(Declined::refused(no, "a `switch` ends with `endswitch`"));
            }
            if !rest.trim().is_empty() {
                return Err(Declined::refused(no, "nothing goes after `endswitch`"));
            }
            return self.end_switch(no).map(|()| at + 1);
        }
        if let Some(rest) = word(text, "switch") {
            let test = parenthesized(rest)
                .ok_or_else(|| Declined::refused(no, "a `switch` is written `switch (test)`"))?;
            let current = Branch::default();
            let what = Opened::Switch {
                test: text_at(test, no),
                cases: Vec::new(),
                current,
                open: false,
            };
            return self.open(what, no).map(|()| at + 1);
        }
        if let Some(rest) = word(text, "case") {
            let words = parenthesized(rest)
                .ok_or_else(|| Declined::refused(no, "a `case` is written `case (words)`"))?;
            return self.case(words, no).map(|()| at + 1);
        }
        for (keyword, kind) in [
            ("partition", FrameKind::Partition),
            ("group", FrameKind::Group),
            ("package", FrameKind::Package),
            ("rectangle", FrameKind::Rectangle),
            ("card", FrameKind::Card),
        ] {
            if let Some(rest) = word(text, keyword) {
                return self.start_group(rest, (keyword, kind), no).map(|()| at + 1);
            }
        }
        if let Some(rest) =
            two_words(text, "end", "fork").or_else(|| two_words(text, "fork", "end"))
        {
            let rest = rest.trim();
            let rest = rest.strip_suffix(';').unwrap_or(rest).trim_end();
            if !(rest.starts_with('{') && rest.ends_with('}')) {
                return Err(Declined::at(
                    no,
                    format!(
                        "`end fork {}` is not supported yet; `end fork {{and}}` is",
                        snippet(rest)
                    ),
                ));
            }
            let col = lines[at].at + crate::source::offset_in(text, rest);
            let label = Text {
                value: rest.to_owned(),
                line: no,
                col: Some(col),
            };
            return self
                .end_parallel_with(Parallel::Fork, Some(label), no)
                .map(|()| at + 1);
        }
        // `label name` and `goto name`, a name of one word.
        for (key, goto) in [("label", false), ("goto", true)] {
            let Some(rest) = word(text, key) else {
                continue;
            };
            let name = rest.trim().trim_end_matches(';').trim_end();
            if name.is_empty() || name.contains(char::is_whitespace) {
                return Err(Declined::at(
                    no,
                    format!("`{key}` takes a name of one word, as `{key} again`"),
                ));
            }
            let name = name.to_owned();
            if !goto && let Some(first) = self.labels.insert(name.clone(), no) {
                return Err(Declined::at(
                    no,
                    format!(
                        "`label {name}` is written twice, here and on line {}",
                        first + 1
                    ),
                ));
            }
            if goto {
                self.add(Node::Goto { name }, no)?;
            } else {
                // A label is no step: a note before it and an arrow
                // before it are the next step's.
                self.push(Step {
                    node: Node::Label { name },
                    lane: self.lane,
                    arrow: None,
                    notes: Vec::new(),
                    line: no,
                });
            }
            return Ok(at + 1);
        }
        if let Some(found) = NOT_YET.iter().find(|w| {
            starts_with_ci(text, w)
                && text[w.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_alphanumeric())
        }) {
            return Err(Declined::at(no, format!("`{found}` is not supported yet")));
        }
        Err(Declined::at(
            no,
            format!(
                "`{}` is not part of an activity diagram the native engine can draw",
                snippet(text)
            ),
        ))
    }

    fn finish(mut self) -> Result<Diagram, Declined> {
        if let Some((_, line, _)) = self.waiting {
            return Err(waits(line));
        }
        // A block left open ends with the diagram, the innermost first, as
        // PlantUML ends it: an `if` at its `endif`, a `repeat` back to its
        // start without a test. Lint says which one is not closed.
        let mut unclosed = Vec::new();
        while let Some(open) = self.blocks.last() {
            let no = open.line;
            unclosed.push((no, open.keyword()));
            match open.keyword() {
                "if" => self.end_if(no)?,
                "switch" => self.end_switch(no)?,
                "while" => self.end_while("", no)?,
                "repeat" => self.end_repeat("", no)?,
                "split" => self.end_parallel(Parallel::Split, no)?,
                "fork" => self.end_parallel(Parallel::Fork, no)?,
                _ => self.end_group(no)?,
            }
        }
        if self.root.steps.is_empty() {
            return Err(Declined {
                line: None,
                reason: "an activity diagram needs an activity".into(),
                refused: false,
            });
        }
        self.root.out = self.pending.take();
        Ok(Diagram {
            lanes: self.lanes,
            flow: self.root,
            frame: self.frame,
            unclosed,
        })
    }

    /// The flow new steps go to.
    fn flow(&mut self) -> &mut Flow {
        match self.blocks.last_mut().map(|o| &mut o.what) {
            None => &mut self.root,
            Some(Opened::If { current, .. } | Opened::Switch { current, .. }) => &mut current.flow,
            Some(Opened::While { body, .. } | Opened::Repeat { body, .. }) => body,
            Some(Opened::Parallel { current, .. }) => current,
            Some(Opened::Group { flow, .. }) => flow,
        }
    }

    fn add(&mut self, mut node: Node, no: usize) -> Result<(), Declined> {
        // A note that came before is the action's, as PlantUML puts it; a
        // floating note before `start` or another step attaches to that step.
        let mut notes = Vec::new();
        if let Some((note, line, floating)) = self.waiting.take() {
            if let Node::Action {
                note: slot @ None, ..
            } = &mut node
            {
                *slot = Some(note);
            } else if floating {
                notes.push(note);
            } else {
                return Err(waits(line));
            }
        }
        let arrow = self.pending.take();
        self.push(Step {
            node,
            lane: self.lane,
            arrow,
            notes,
            line: no,
        });
        Ok(())
    }

    fn push(&mut self, step: Step) {
        self.any_step = true;
        self.flow().steps.push(step);
    }

    fn open(&mut self, what: Opened, no: usize) -> Result<(), Declined> {
        let mut notes = Vec::new();
        if let Some((note, line, floating)) = self.waiting.take() {
            if floating {
                notes.push(note);
            } else {
                return Err(waits(line));
            }
        }
        if self.blocks.len() >= MAX_DEPTH {
            return Err(Declined::at(
                no,
                format!("more than {MAX_DEPTH} nested blocks are not supported"),
            ));
        }
        let arrow = self.pending.take();
        self.any_step = true;
        self.blocks.push(Open {
            what,
            lane: self.lane,
            arrow,
            notes,
            line: no,
        });
        Ok(())
    }

    /// Ends the flow the open block is adding to: a waiting arrow leaves it.
    /// Declines where a note still waits for its action: the flow it is
    /// in ends, or the swimlane changes, before one comes.
    fn settled(&self) -> Result<(), Declined> {
        match self.waiting {
            Some((_, line, _)) => Err(waits(line)),
            None => Ok(()),
        }
    }

    fn close_flow(&mut self) -> Result<(), Declined> {
        self.settled()?;
        let out = self.pending.take();
        if out.is_some() {
            self.flow().out = out;
        }
        Ok(())
    }

    /// Takes the innermost block, which `closer` ends; its node goes to the
    /// flow around it.
    fn close(&mut self, node: impl FnOnce(Opened) -> Node, open: Open) {
        let Open {
            what,
            lane,
            arrow,
            notes,
            line,
        } = open;
        self.push(Step {
            node: node(what),
            lane,
            arrow,
            notes,
            line,
        });
    }

    fn innermost(&self, keyword: &str, no: usize) -> Result<&Open, Declined> {
        match self.blocks.last() {
            Some(open) if open.keyword() == keyword => Ok(open),
            // Mistakes PlantUML refuses too.
            Some(open) => Err(Declined::refused(
                no,
                format!("`{}` needs its `{}` first", open.keyword(), open.closer()),
            )),
            None => Err(Declined::refused(
                no,
                format!("no `{keyword}` is open here"),
            )),
        }
    }

    fn swimlane(&mut self, text: &str, no: usize) -> Result<(), Declined> {
        let inner = &text[1..];
        let (color, inner) = match inner.strip_prefix('#') {
            Some(_) => {
                let end = inner
                    .find('|')
                    .ok_or_else(|| Declined::at(no, "a swimlane is written `|name|`"))?;
                (Some(inner[..end].to_owned()), &inner[end + 1..])
            }
            None => (None, inner),
        };
        let (name, title) = inner
            .split_once('|')
            .ok_or_else(|| Declined::at(no, "a swimlane is written `|name|`"))?;
        let (name, title) = (name.trim(), title.trim());
        if name.is_empty() || title.contains('|') {
            return Err(Declined::at(no, "a swimlane is written `|name|`"));
        }
        if self.lanes.is_empty() && self.any_step {
            return Err(Declined::at(
                no,
                "the first swimlane must come before the first activity",
            ));
        }
        let index = match self.lanes.iter().position(|l| l.name == name) {
            Some(index) => index,
            None => {
                self.lanes.push(Lane {
                    name: name.to_owned(),
                    title: text_at(name, no),
                    color: None,
                });
                self.lanes.len() - 1
            }
        };
        if let Some(open) = self.blocks.iter().find(|o| {
            matches!(
                o.what,
                Opened::While { .. } | Opened::Repeat { .. } | Opened::Group { .. }
            )
        }) && index != self.lane
        {
            return Err(Declined::at(
                no,
                format!(
                    "a swimlane change inside `{}` is not supported yet",
                    open.keyword()
                ),
            ));
        }
        if index != self.lane {
            self.settled()?;
        }
        let lane = &mut self.lanes[index];
        if !title.is_empty() {
            lane.title = text_at(title, no);
        }
        if color.is_some() {
            lane.color = color;
        }
        self.lane = index;
        Ok(())
    }

    /// `:text;`, or `:first` up to a line that ends the action: with `;`,
    /// `; <<shape>>`, `; <<#color>>` or an SDL mark (`:text<`).
    fn action(
        &mut self,
        lines: &[Line],
        at: usize,
        color: Option<&str>,
        rest: &str,
    ) -> Result<usize, Declined> {
        let no = lines[at].no;
        let (value, end, next) = match action_end(rest) {
            Some((text, end)) => (text.to_owned(), end, at + 1),
            None => until_action_end(lines, at, rest)?,
        };
        let mut color = color.map(str::to_owned);
        let shape = match end {
            ActionEnd::Plain => ActionShape::Plain,
            ActionEnd::Mark(mark) => shape_of_mark(mark),
            // A color in brackets, and a shape: `; <<input>> <<#pink>>`.
            ActionEnd::Stereotypes(names) => {
                let mut shape = None;
                for name in names {
                    if name.starts_with('#') {
                        color = Some(name);
                        continue;
                    }
                    if shape.is_some() {
                        return Err(Declined::at(no, "an action takes one shape"));
                    }
                    shape = Some(shape_named(&name).ok_or_else(|| {
                        Declined::at(
                            no,
                            format!("the action shape `<<{name}>>` is not supported yet"),
                        )
                    })?);
                }
                shape.unwrap_or(ActionShape::Plain)
            }
        };
        self.add(
            Node::Action {
                text: text_at(&value, no),
                color,
                shape,
                note: None,
            },
            no,
        )?;
        Ok(next)
    }

    /// `(A)`, or `#blue:(A)` in a color of its own.
    fn connector(&mut self, line: &Line, name: &str, color: Option<&str>) -> Result<(), Declined> {
        // Its name stands in the brackets.
        let col = line.at + crate::source::offset_in(line.text, name);
        let text = Text {
            value: name.to_owned(),
            line: line.no,
            col: Some(col),
        };
        let color = color.map(|c| c.trim_end_matches(':').to_owned());
        self.add(Node::Connector { text, color }, line.no)
    }

    /// `repeat :text;`, on its line or on more: a loop that starts with
    /// an action.
    fn repeat_action(&mut self, lines: &[Line], at: usize, rest: &str) -> Result<usize, Declined> {
        let no = lines[at].no;
        let Some(rest) = rest.strip_prefix(':') else {
            return Err(Declined::at(
                no,
                format!("`repeat {}` is not supported yet", snippet(rest)),
            ));
        };
        let (value, end, next) = match action_end(rest) {
            Some((text, end)) => (text.to_owned(), end, at + 1),
            None => until_action_end(lines, at, rest)?,
        };
        if end != ActionEnd::Plain {
            return Err(Declined::at(
                no,
                "a shape or a color on the action of a `repeat` is not supported yet",
            ));
        }
        self.open(
            Opened::Repeat {
                start: Some(text_at(&value, no)),
                body: Flow::default(),
                backward: None,
            },
            no,
        )?;
        Ok(next)
    }

    /// `->`, `-[#red,dashed]->`, with a label up to `;`.
    fn arrow(&mut self, lines: &[Line], at: usize) -> Result<usize, Declined> {
        let Line { no, text, .. } = lines[at];
        let mut arrow = Arrow {
            label: None,
            color: None,
            style: LineStyle::Plain,
            line: no,
        };
        let rest = if let Some(rest) = text.strip_prefix("->") {
            rest
        } else {
            let inner = &text[2..];
            let end = inner
                .find("]->")
                .ok_or_else(|| Declined::at(no, "an arrow is written `->` or `-[#color]->`"))?;
            for part in inner[..end].split([',', ';']).map(str::trim) {
                if part.starts_with('#') && arrow.color.is_none() {
                    arrow.color = Some(part.to_owned());
                    continue;
                }
                arrow.style = match part.to_ascii_lowercase().as_str() {
                    "dashed" => LineStyle::Dashed,
                    "dotted" => LineStyle::Dotted,
                    "bold" => LineStyle::Bold,
                    "plain" => LineStyle::Plain,
                    "hidden" => LineStyle::Hidden,
                    _ => {
                        return Err(Declined::at(
                            no,
                            format!("the arrow style `{part}` is not supported yet"),
                        ));
                    }
                };
            }
            &inner[end + 3..]
        };
        let rest = rest.trim();
        let (label, next) = if rest.is_empty() {
            (String::new(), at + 1)
        } else if let Some(label) = rest.strip_suffix(';') {
            (label.trim().to_owned(), at + 1)
        } else {
            until_semicolon(lines, at, rest, "the arrow's label")?
        };
        if !label.is_empty() {
            arrow.label = Some(text_at(&label, no));
        }
        self.pending = Some(arrow);
        Ok(next)
    }

    /// `note left: text`, `floating note right #color` … `end note`.
    fn note(
        &mut self,
        lines: &[Line],
        at: usize,
        rest: &str,
        floating: bool,
    ) -> Result<usize, Declined> {
        let no = lines[at].no;
        let mut rest = rest;
        let mut right = false;
        for (side, is_right) in [("left", false), ("right", true)] {
            if let Some(after) = word(rest, side) {
                right = is_right;
                rest = after;
            }
        }
        for bad in ["top", "bottom"] {
            if word(rest, bad).is_some() {
                return Err(Declined::refused(
                    no,
                    format!("an activity note takes `left` or `right`, not `{bad}`"),
                ));
            }
        }
        let mut color = None;
        if rest.starts_with('#') {
            let end = rest
                .find(|c: char| c.is_whitespace() || c == ':')
                .unwrap_or(rest.len());
            color = Some(rest[..end].to_owned());
            rest = rest[end..].trim_start();
        }
        let (value, next) = if let Some(text) = rest.strip_prefix(':') {
            (text.trim().to_owned(), at + 1)
        } else if rest.is_empty() {
            block(lines, at, "note", |l| {
                let w = squeezed(l);
                w == "endnote"
            })?
        } else {
            return Err(Declined::at(
                no,
                format!("`note {}` is not supported yet", snippet(rest)),
            ));
        };
        let note = Note {
            right,
            text: text_at(&value, no),
            color,
        };
        // After a `backward` in a `repeat`, the note is its action's; in a
        // `while`, the body's last action's, as PlantUML puts them.
        if let Some(Open {
            what:
                Opened::Repeat {
                    backward: Some(backward),
                    ..
                },
            ..
        }) = self.blocks.last_mut()
        {
            if backward.note.is_some() {
                return Err(Declined::at(no, "a `backward` takes one note"));
            }
            backward.note = Some(note);
            return Ok(next);
        }
        // The action before it, the last one in a group just closed; or,
        // before the first action of its flow, the next one.
        let free = self.waiting.is_none();
        let flow = self.flow();
        let mut depth = 0;
        let mut seen = &flow.steps;
        while let Some(Step {
            node: Node::Group { flow, .. },
            ..
        }) = seen.last()
        {
            seen = &flow.steps;
            depth += 1;
        }
        let mut steps = &mut flow.steps;
        for _ in 0..depth {
            let Some(Step {
                node: Node::Group { flow, .. },
                ..
            }) = steps.last_mut()
            else {
                unreachable!("counted above");
            };
            steps = &mut flow.steps;
        }
        match steps.last_mut() {
            Some(Step {
                node: Node::Action {
                    note: slot @ None, ..
                },
                ..
            }) => {
                *slot = Some(note);
                Ok(next)
            }
            Some(step) if floating => {
                step.notes.push(note);
                Ok(next)
            }
            // Before the first step of its flow, not after a group
            // that holds none.
            None if free && depth == 0 => {
                self.waiting = Some((note, no, floating));
                Ok(next)
            }
            _ => Err(Declined::at(
                no,
                "a note that does not follow an action is not supported yet",
            )),
        }
    }

    /// `if`, `elseif`, `else`; whether the line is one.
    fn conditional(&mut self, text: &str, no: usize) -> Result<bool, Declined> {
        if let Some(rest) = word(text, "if") {
            let (test, label) = test_and_label(rest)
                .ok_or_else(|| Declined::at(no, "an `if` is written `if (test) then (yes)`"))?;
            self.open(
                Opened::If {
                    branches: Vec::new(),
                    current: Branch {
                        test: Some(text_at(test, no)),
                        label: label.map(|l| text_at(l, no)),
                        incoming: None,
                        flow: Flow::default(),
                    },
                    otherwise: false,
                },
                no,
            )?;
            return Ok(true);
        }
        if let Some((incoming, rest)) = else_if(text) {
            let (test, label) = test_and_label(rest).ok_or_else(|| {
                Declined::at(no, "an `elseif` is written `elseif (test) then (yes)`")
            })?;
            let branch = Branch {
                test: Some(text_at(test, no)),
                label: label.map(|l| text_at(l, no)),
                incoming: incoming.map(|l| text_at(l, no)),
                flow: Flow::default(),
            };
            self.next_branch(branch, false, no)?;
            return Ok(true);
        }
        if let Some(rest) = word(text, "else") {
            let rest = rest.strip_suffix(';').unwrap_or(rest).trim();
            let label = if rest.is_empty() {
                None
            } else {
                let inner = rest
                    .strip_prefix('(')
                    .and_then(|r| r.strip_suffix(')'))
                    .ok_or_else(|| Declined::at(no, "an `else` is written `else (no)`"))?;
                Some(text_at(inner.trim(), no)).filter(|t| !t.value.is_empty())
            };
            let branch = Branch {
                label,
                ..Branch::default()
            };
            self.next_branch(branch, true, no)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn next_branch(&mut self, branch: Branch, is_else: bool, no: usize) -> Result<(), Declined> {
        let keyword = if is_else { "else" } else { "elseif" };
        self.innermost("if", no)?;
        self.close_flow()?;
        let Some(Open {
            what:
                Opened::If {
                    branches,
                    current,
                    otherwise,
                },
            ..
        }) = self.blocks.last_mut()
        else {
            unreachable!("checked by innermost");
        };
        if *otherwise {
            return Err(Declined::refused(no, format!("`{keyword}` after `else`")));
        }
        branches.push(std::mem::replace(current, branch));
        *otherwise = is_else;
        Ok(())
    }

    fn end_if(&mut self, no: usize) -> Result<(), Declined> {
        self.innermost("if", no)?;
        self.close_flow()?;
        let open = self.blocks.pop().expect("checked by innermost");
        self.close(
            |what| match what {
                Opened::If {
                    mut branches,
                    current,
                    otherwise,
                } => {
                    let otherwise = if otherwise {
                        current
                    } else {
                        branches.push(current);
                        Branch::default()
                    };
                    Node::If {
                        branches,
                        otherwise,
                        end_line: no,
                    }
                }
                _ => unreachable!("checked by innermost"),
            },
            open,
        );
        Ok(())
    }

    /// `case (words)`: the flow of the case before ends, this one's starts.
    fn case(&mut self, words: &str, no: usize) -> Result<(), Declined> {
        self.innermost("switch", no)?;
        if let Some(Open {
            what: Opened::Switch { open: false, .. },
            ..
        }) = self.blocks.last()
            && self.pending.is_some()
        {
            return Err(Declined::at(
                no,
                "an arrow before the first `case` is not supported yet",
            ));
        }
        self.close_flow()?;
        let Some(Open {
            what:
                Opened::Switch {
                    cases,
                    current,
                    open,
                    ..
                },
            ..
        }) = self.blocks.last_mut()
        else {
            unreachable!("checked by innermost");
        };
        let branch = Branch {
            label: Some(text_at(words, no)).filter(|t| !t.value.is_empty()),
            ..Branch::default()
        };
        let before = std::mem::replace(current, branch);
        if *open {
            cases.push(before);
        } else if !before.flow.steps.is_empty() {
            return Err(Declined::refused(
                no,
                "a step between `switch` and its first `case`",
            ));
        }
        *open = true;
        Ok(())
    }

    fn end_switch(&mut self, no: usize) -> Result<(), Declined> {
        if let Some(Open {
            what: Opened::Switch { open: false, .. },
            line,
            ..
        }) = self.blocks.last()
        {
            return Err(Declined::refused(*line, "a `switch` needs a `case`"));
        }
        self.innermost("switch", no)?;
        self.close_flow()?;
        let open = self.blocks.pop().expect("checked by innermost");
        self.close(
            |what| match what {
                Opened::Switch {
                    test,
                    mut cases,
                    current,
                    ..
                } => {
                    cases.push(current);
                    Node::Switch {
                        test,
                        cases,
                        end_line: no,
                    }
                }
                _ => unreachable!("checked by innermost"),
            },
            open,
        );
        Ok(())
    }

    fn start_while(&mut self, rest: &str, no: usize) -> Result<(), Declined> {
        let bad = || Declined::at(no, "a `while` is written `while (test) is (yes)`");
        let (test, tail) = group(rest, |tail| while_tail(tail).is_some()).ok_or_else(bad)?;
        let yes = while_tail(tail).ok_or_else(bad)?;
        self.open(
            Opened::While {
                test: text_at(test, no),
                yes: yes.map(|y| text_at(y, no)),
                body: Flow::default(),
                backward: None,
            },
            no,
        )
    }

    fn end_while(&mut self, rest: &str, no: usize) -> Result<(), Declined> {
        let rest = rest.strip_suffix(';').unwrap_or(rest).trim();
        let out = if rest.is_empty() {
            None
        } else {
            let inner = rest
                .strip_prefix('(')
                .and_then(|r| r.strip_suffix(')'))
                .ok_or_else(|| Declined::at(no, "an `endwhile` is written `endwhile (no)`"))?;
            Some(text_at(inner, no))
        };
        self.innermost("while", no)?;
        self.close_flow()?;
        let open = self.blocks.pop().expect("checked by innermost");
        self.close(
            |what| match what {
                Opened::While {
                    test,
                    yes,
                    body,
                    backward,
                } => Node::While {
                    test,
                    yes,
                    body,
                    out,
                    backward,
                },
                _ => unreachable!("checked by innermost"),
            },
            open,
        );
        Ok(())
    }

    fn end_repeat(&mut self, rest: &str, no: usize) -> Result<(), Declined> {
        let bad = || {
            Declined::at(
                no,
                "a `repeat while` is written `repeat while (test) is (yes) not (no)`",
            )
        };
        let rest = rest.strip_suffix(';').unwrap_or(rest).trim();
        let (test, yes, out) = if rest.is_empty() {
            (None, None, None)
        } else {
            if rest.contains("->") {
                return Err(Declined::at(
                    no,
                    "an arrow after `repeat while` is not supported yet",
                ));
            }
            let (test, tail) = group(rest, |tail| repeat_tail(tail).is_some()).ok_or_else(bad)?;
            let (yes, out) = repeat_tail(tail).ok_or_else(bad)?;
            (Some(test).filter(|t| !t.trim().is_empty()), yes, out)
        };
        self.innermost("repeat", no)?;
        self.close_flow()?;
        let open = self.blocks.pop().expect("checked by innermost");
        let at = |t: &str| text_at(t, no);
        self.close(
            |what| match what {
                Opened::Repeat {
                    start,
                    body,
                    backward,
                } => Node::Repeat {
                    start,
                    body,
                    backward,
                    test: test.map(at),
                    yes: yes.map(at),
                    out: out.map(at),
                    end_line: no,
                },
                _ => unreachable!("checked by innermost"),
            },
            open,
        );
        Ok(())
    }

    /// `(in) backward :text; (out)`: the action on the way back of the
    /// `repeat` around it.
    fn backward(&mut self, text: &str, no: usize) -> Result<(), Declined> {
        let (incoming, label, outgoing) = backward(text).ok_or_else(|| {
            Declined::at(
                no,
                if text.contains(';') {
                    "a `backward` is written `backward :text;`"
                } else {
                    "a `backward` on several lines is not supported yet"
                },
            )
        })?;
        if [incoming, outgoing]
            .iter()
            .flatten()
            .any(|l| l.starts_with(['-', '#']))
        {
            return Err(Declined::at(
                no,
                "colors on the lines of a `backward` are not supported yet",
            ));
        }
        if self.blocks.last().map(Open::keyword) != Some("while") {
            self.innermost("repeat", no)?;
        }
        self.close_flow()?;
        let at = |l: &str| Some(text_at(l, no)).filter(|t| !t.value.is_empty());
        if let Some(Open {
            what: Opened::Repeat { backward, .. } | Opened::While { backward, .. },
            ..
        }) = self.blocks.last_mut()
        {
            *backward = Some(Box::new(Backward {
                text: text_at(label, no),
                incoming: incoming.and_then(at),
                outgoing: outgoing.and_then(at),
                note: None,
            }));
        }
        Ok(())
    }

    /// `partition #color "name" #color {`, `group name`: the name, quoted
    /// or not, a color before or after it, the `{` optional.
    fn start_group(
        &mut self,
        rest: &str,
        (keyword, kind): (&'static str, FrameKind),
        no: usize,
    ) -> Result<(), Declined> {
        let mut rest = rest.trim();
        if let Some(open) = rest.strip_suffix('{') {
            rest = open.trim_end();
        }
        if rest.contains("<<") {
            return Err(Declined::at(
                no,
                format!("a stereotype on a `{keyword}` is not supported yet"),
            ));
        }
        let mut color = None;
        if rest.starts_with('#') {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            color = Some(rest[..end].to_owned());
            rest = rest[end..].trim_start();
        } else if let Some((at, space)) = rest.char_indices().rev().find(|(_, c)| c.is_whitespace())
            && rest[at + space.len_utf8()..].starts_with('#')
        {
            color = Some(rest[at + space.len_utf8()..].to_owned());
            rest = rest[..at].trim_end();
        }
        let name = rest
            .strip_prefix('"')
            .and_then(|r| r.strip_suffix('"'))
            .unwrap_or(rest);
        self.open(
            Opened::Group {
                keyword,
                kind,
                title: text_at(name, no),
                color,
                flow: Flow::default(),
            },
            no,
        )
    }

    /// `}` or `end group`: the innermost partition or group ends. An arrow
    /// waiting at its end leads on to the step after it.
    fn end_group(&mut self, no: usize) -> Result<(), Declined> {
        let keyword = match self.blocks.last() {
            Some(Open {
                what: Opened::Group { keyword, .. },
                ..
            }) => *keyword,
            _ => "group",
        };
        self.innermost(keyword, no)?;
        self.settled()?;
        let open = self.blocks.pop().expect("checked by innermost");
        self.close(
            |what| match what {
                Opened::Group {
                    title,
                    color,
                    flow,
                    kind,
                    ..
                } => Node::Group {
                    title,
                    color,
                    flow,
                    kind,
                },
                _ => unreachable!("checked by innermost"),
            },
            open,
        );
        Ok(())
    }

    fn again(&mut self, split: bool, no: usize) -> Result<(), Declined> {
        self.innermost(if split { "split" } else { "fork" }, no)?;
        self.close_flow()?;
        if let Some(Open {
            what: Opened::Parallel { flows, current, .. },
            ..
        }) = self.blocks.last_mut()
        {
            flows.push(std::mem::take(current));
        }
        Ok(())
    }

    fn end_parallel(&mut self, kind: Parallel, no: usize) -> Result<(), Declined> {
        self.end_parallel_with(kind, None, no)
    }

    /// The end of a fork or a split, with the words beside its bar.
    fn end_parallel_with(
        &mut self,
        kind: Parallel,
        label: Option<Text>,
        no: usize,
    ) -> Result<(), Declined> {
        self.innermost(
            if kind == Parallel::Split {
                "split"
            } else {
                "fork"
            },
            no,
        )?;
        self.close_flow()?;
        let open = self.blocks.pop().expect("checked by innermost");
        self.close(
            |what| match what {
                Opened::Parallel {
                    mut flows, current, ..
                } => {
                    flows.push(current);
                    Node::Parallel {
                        kind,
                        flows,
                        label,
                        end_line: no,
                    }
                }
                _ => unreachable!("checked by innermost"),
            },
            open,
        );
        Ok(())
    }
}

/// `(words)`: the words. PlantUML takes no `;` after them.
fn parenthesized(rest: &str) -> Option<&str> {
    Some(rest.trim().strip_prefix('(')?.strip_suffix(')')?.trim())
}

/// A note before an action that never came.
fn waits(line: usize) -> Declined {
    Declined::at(
        line,
        "a note that neither follows nor comes before an action of its flow is not supported yet",
    )
}

/// The name of a connector, `(A)` or `(A);`: one letter or digit, as
/// PlantUML takes it; `Err` with the name for one of more, which PlantUML
/// does not take; `None` for any other line.
fn connector(text: &str) -> Option<Result<&str, &str>> {
    let text = text.trim();
    let text = text.strip_suffix(';').unwrap_or(text).trim_end();
    let name = text.strip_prefix('(')?.strip_suffix(')')?;
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    Some(match name.chars().count() {
        1 => Ok(name),
        _ => Err(name),
    })
}

/// The SDL shape an action's last mark names.
fn shape_of_mark(mark: char) -> ActionShape {
    match mark {
        '<' => ActionShape::Input,
        '>' => ActionShape::Output,
        '|' => ActionShape::Procedure,
        '/' => ActionShape::Save,
        '\\' => ActionShape::Load,
        '}' => ActionShape::Continuous,
        _ => ActionShape::Task,
    }
}

/// The shape `<<name>>` asks for, as PlantUML names them.
fn shape_named(name: &str) -> Option<ActionShape> {
    Some(match name.to_ascii_lowercase().as_str() {
        "input" => ActionShape::Input,
        "output" => ActionShape::Output,
        "procedure" => ActionShape::Procedure,
        "save" => ActionShape::Save,
        "load" => ActionShape::Load,
        "continuous" => ActionShape::Continuous,
        "task" => ActionShape::Task,
        "object" => ActionShape::Object,
        "acceptevent" => ActionShape::AcceptEvent,
        "sendsignal" => ActionShape::SendSignal,
        _ => return None,
    })
}
