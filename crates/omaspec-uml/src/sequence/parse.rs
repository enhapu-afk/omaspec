//! From the body's lines to a [`Diagram`]. A line the parser does not
//! understand declines the whole diagram, naming that line.

use super::{
    Arrow, Diagram, End, GroupKind, Head, Item, Mark, Message, Note, NotePlace, NoteShape,
    Participant, ParticipantBox, Shape, Side, Spot, Text,
};
use crate::Declined;
use crate::common::{Frame, block_text, keyword, snippet, squeezed_eq, take_link, text_at};
use crate::source::{Line, starts_with_ci};

mod arrow;
#[cfg(test)]
mod tests;

pub(crate) use arrow::reads_as_message;
use arrow::{RawEnd, RawMessage, anchor_of, lifecycle, plain_arrow, split_message, spotted};
/// Parses a sequence diagram from the lines [`crate::source::body`] gives.
pub fn parse(lines: &[Line]) -> Result<Diagram, Declined> {
    let mut lines = lines.to_vec();
    let mut parser = Parser::default();
    let mut at = 0;
    while at < lines.len() {
        // `& A -> B` and `/ note over B`: the line is read without its
        // sign. Only a line that begins something has one: a `&` in the
        // text of a note over several lines is its text.
        let together = beside(lines[at].text).map(|text| lines[at].text = text);
        let before = parser.diagram.items.len();
        let next = parser.line(&lines, at)?;
        if together.is_some() {
            parser.together(before, lines[at].no)?;
        }
        at = next;
    }
    parser.finish()
}

/// The rest of a line that puts what it holds at the height of the line
/// before: `&` before anything (PlantUML's teoz), `/` before a note.
fn beside(text: &str) -> Option<&str> {
    if let Some(rest) = text.strip_prefix('&') {
        let rest = rest.trim_start();
        return (!rest.is_empty()).then_some(rest);
    }
    let rest = text.strip_prefix('/')?.trim_start();
    ["note", "hnote", "rnote"]
        .iter()
        .any(|word| keyword(rest, word).is_some())
        .then_some(rest)
}

const SHAPES: [(&str, Shape); 8] = [
    ("participant", Shape::Participant),
    ("actor", Shape::Actor),
    ("boundary", Shape::Boundary),
    ("control", Shape::Control),
    ("entity", Shape::Entity),
    ("database", Shape::Database),
    ("collections", Shape::Collections),
    ("queue", Shape::Queue),
];

const GROUPS: [(&str, GroupKind); 7] = [
    ("alt", GroupKind::Alt),
    ("opt", GroupKind::Opt),
    ("loop", GroupKind::Loop),
    ("par", GroupKind::Par),
    ("break", GroupKind::Break),
    ("critical", GroupKind::Critical),
    ("group", GroupKind::Group),
];

/// The commands that are a diagram of their own, a page of what PlantUML
/// knows, with what that page shows.
const PAGES: [(&str, &str); 6] = [
    ("colors", "PlantUML's named colors"),
    ("skinparameters", "every skinparam"),
    ("listopeniconic", "the OpenIconic icons"),
    ("listsprite", "the sprites"),
    ("listsprites", "the sprites"),
    ("stdlib", "PlantUML's standard library"),
];

/// Keywords of PlantUML that Omaspec does not draw yet, with what to say.
const NOT_YET: [&str; 3] = ["skin", "left to right direction", "top to bottom direction"];

struct Parser {
    diagram: Diagram,
    frame: Frame,
    /// Whether a participant appeared in the diagram's items yet.
    used: Vec<bool>,
    /// Open groups: kind and line.
    groups: Vec<(GroupKind, usize)>,
    /// The open `box`, as an index into the diagram's boxes.
    open_boxes: Vec<usize>,
    autonumber: Autonumber,
    /// `autoactivate on`: a message opens a bar on its receiver, a reply
    /// closes its sender's.
    autoactivate: bool,
    /// Active participants, newest last, with the end whose message
    /// activated them: where `return` goes.
    activations: Vec<(usize, Option<End>)>,
    /// The ends of the last message.
    last_message: Option<(End, End)>,
    /// The participant a `create` made, and its line: like PlantUML, the
    /// next message must go to it, and its arrow draws the head.
    pending_create: Option<(usize, usize)>,
    /// A delay came after the last message: PlantUML takes no `activate`,
    /// `deactivate`, `create` or `destroy` until the next one.
    after_delay: bool,
    /// The participants from left to right: declaring one again moves it
    /// to the end, as in PlantUML.
    order: Vec<usize>,
    /// `participant A order 10`: where it stands among the others, sorted
    /// in a stable way; those without an order count as 0.
    places: std::collections::HashMap<usize, i64>,
    /// Teoz's anchors, `{start} A -> B`, as the messages have named them.
    anchors: std::collections::HashSet<String>,
}

impl Default for Parser {
    fn default() -> Self {
        Self {
            diagram: Diagram {
                participants: Vec::new(),
                items: Vec::new(),
                boxes: Vec::new(),
                footbox: true,
                numbers_circled: false,
                through_notes: true,
                hide_unlinked: false,
                frame: Frame::default(),
                names: Vec::new(),
            },
            frame: Frame::styled(super::skin::STYLE),
            used: Vec::new(),
            groups: Vec::new(),
            open_boxes: Vec::new(),
            autonumber: Autonumber::default(),
            autoactivate: false,
            activations: Vec::new(),
            last_message: None,
            pending_create: None,
            after_delay: false,
            order: Vec::new(),
            places: std::collections::HashMap::new(),
            anchors: std::collections::HashSet::new(),
        }
    }
}

struct Autonumber {
    on: bool,
    /// The levels before the one that counts (`autonumber 1.1.1` has two),
    /// which `autonumber inc A`, `inc B`, … raise.
    levels: Vec<i64>,
    next: i64,
    step: i64,
    format: Option<String>,
}

impl Default for Autonumber {
    fn default() -> Self {
        Self {
            on: false,
            levels: Vec::new(),
            next: 1,
            step: 1,
            format: None,
        }
    }
}

/// What a message does to a life line, after its second end.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    /// `++`: the receiver.
    Activate,
    /// `--`: the sender.
    Deactivate,
    /// `**`: the receiver, before the message.
    Create,
    /// `!!`: the receiver.
    Destroy,
}

/// The six forms PlantUML takes after a message, longest first; the steps
/// run in the order they are written.
const LIFECYCLES: [(&str, &[Step]); 6] = [
    ("++--", &[Step::Activate, Step::Deactivate]),
    ("--++", &[Step::Deactivate, Step::Activate]),
    ("++", &[Step::Activate]),
    ("--", &[Step::Deactivate]),
    ("**", &[Step::Create]),
    ("!!", &[Step::Destroy]),
];

#[derive(Default)]
struct Lifecycle {
    steps: &'static [Step],
    /// For the activation; PlantUML ignores it without `++`.
    color: Option<String>,
}

impl Parser {
    /// Parses the line at `at` (and the lines a block takes); returns the
    /// index of the next line.
    fn line(&mut self, lines: &[Line], at: usize) -> Result<usize, Declined> {
        let Line { no, text, .. } = lines[at];
        let squeezed = text
            .split_whitespace()
            .collect::<String>()
            .to_ascii_lowercase();

        if let Some(next) = self.frame.line(lines, at)? {
            return Ok(next);
        }
        match squeezed.as_str() {
            "hidefootbox" => {
                self.diagram.footbox = false;
                return Ok(at + 1);
            }
            "showfootbox" => {
                self.diagram.footbox = true;
                return Ok(at + 1);
            }
            "hideunlinked" => {
                self.diagram.hide_unlinked = true;
                return Ok(at + 1);
            }
            "end" => {
                if self.groups.pop().is_none() {
                    return Err(Declined::refused(no, "`end` without an open group"));
                }
                self.diagram.items.push(Item::GroupEnd { line: no });
                return Ok(at + 1);
            }
            "endbox" => {
                if self.open_boxes.pop().is_none() {
                    return Err(Declined::refused(no, "`end box` without a `box`"));
                }
                return Ok(at + 1);
            }
            _ => {}
        }
        if keyword(text, "hide").is_some() || keyword(text, "show").is_some() {
            return Err(Declined::at(
                no,
                format!("`{}` is not supported yet", snippet(text)),
            ));
        }
        if let Some(rest) = keyword(text, "autonumber") {
            self.autonumber(rest, no)?;
            return Ok(at + 1);
        }
        if let Some(rest) = keyword(text, "newpage").filter(|r| !r.starts_with(['-', '<'])) {
            if let Some(&(kind, _)) = self.groups.last() {
                return Err(Declined::at(
                    no,
                    format!(
                        "a new page inside `{}` is not supported yet: end the group first",
                        kind.keyword()
                    ),
                ));
            }
            let title = rest.trim();
            self.diagram.items.push(Item::NewPage {
                title: (!title.is_empty()).then(|| text_at(title, no)),
                line: no,
            });
            return Ok(at + 1);
        }
        if let Some(rest) = keyword(text, "autoactivate") {
            self.autoactivate = match rest.trim().to_ascii_lowercase().as_str() {
                "on" => true,
                "off" => false,
                _ => return Err(Declined::at(no, "`autoactivate` takes `on` or `off`")),
            };
            return Ok(at + 1);
        }
        if let Some((shape, rest)) = shape_keyword(text) {
            // `participant P [`, its words on the lines up to the `]` that
            // closes it; words before that `]` are left out, as PlantUML
            // leaves them.
            if crate::common::description_opens(text) {
                let head = rest.trim_end().trim_end_matches('[').trim();
                if head.is_empty() || !head.chars().all(is_name_char) {
                    return Err(Declined::at(
                        no,
                        "a participant whose words are in brackets takes a plain name, as PlantUML does",
                    ));
                }
                let end = lines[at + 1..]
                    .iter()
                    .position(|l| crate::common::closes_description(l.text))
                    .map(|i| at + 1 + i)
                    .ok_or_else(|| {
                        Declined::at(no, "the participant's `[` has no `]` to end it")
                    })?;
                let body: Vec<&str> = lines[at + 1..end].iter().map(|l| l.text.trim()).collect();
                if body.iter().all(|l| l.is_empty()) {
                    return Err(Declined::at(
                        no,
                        "nothing stands between the participant's `[` and `]`",
                    ));
                }
                let before = self.diagram.participants.len();
                let index = self.declare(shape, head, no)?;
                // Declared again, it keeps the words it had.
                if self.diagram.participants.len() > before {
                    self.diagram.participants[index].label = body.join("\n");
                }
                return Ok(end + 1);
            }
            self.declare(shape, rest, no)?;
            return Ok(at + 1);
        }
        if let Some(rest) = keyword(text, "create") {
            self.not_after_delay("create", no)?;
            return self.create(rest, no).map(|()| at + 1);
        }
        if let Some(rest) = keyword(text, "activate") {
            self.not_after_delay("activate", no)?;
            let (code, rest) =
                name(rest).ok_or_else(|| Declined::at(no, "`activate` needs a participant"))?;
            let color = color_only(rest.trim(), no)?;
            let participant = self.participant(&code, no);
            self.activate(participant, color, no);
            return Ok(at + 1);
        }
        if let Some(rest) = keyword(text, "deactivate") {
            self.not_after_delay("deactivate", no)?;
            let participant = match name(rest) {
                Some((code, tail)) if tail.trim().is_empty() => self.participant(&code, no),
                Some(_) => {
                    return Err(Declined::at(no, "`deactivate` takes one participant"));
                }
                None => match self.activations.last() {
                    Some(&(participant, _)) => participant,
                    None => return Err(Declined::at(no, "nothing to deactivate")),
                },
            };
            self.deactivate(participant, no);
            return Ok(at + 1);
        }
        if let Some(rest) = keyword(text, "destroy") {
            self.not_after_delay("destroy", no)?;
            let (code, tail) =
                name(rest).ok_or_else(|| Declined::at(no, "`destroy` needs a participant"))?;
            if !tail.trim().is_empty() {
                return Err(Declined::at(no, "`destroy` takes one participant"));
            }
            let participant = self.participant(&code, no);
            self.diagram.items.push(Item::Destroy {
                participant,
                line: no,
            });
            return Ok(at + 1);
        }
        // `return ok` is the reply. `return o<-k` is a message: PlantUML's
        // arrow matches before the `return` command, so `return` and `k`
        // are participants and the arrow points at `return`.
        if let Some(rest) = keyword(text, "return")
            && split_message(text).is_none()
        {
            self.give_back(rest, no)?;
            return Ok(at + 1);
        }
        if let Some(next) = self.note(lines, at)? {
            return Ok(next);
        }
        if let Some(rest) = keyword(text, "ref") {
            return self.reference(lines, at, rest);
        }
        // `Box -> Item` is a message from a participant named Box.
        if let Some(rest) = keyword(text, "box")
            && !rest.starts_with(['-', '<', '.', '=', '\\', '/', '?'])
        {
            self.open_box(rest, no)?;
            return Ok(at + 1);
        }
        if self.group(text, no)? {
            return Ok(at + 1);
        }
        if text.starts_with("==") {
            if text.len() < 4 || !text.ends_with("==") {
                return Err(Declined::at(no, "a divider is written `== text ==`"));
            }
            let label = text.trim_matches('=').trim();
            self.diagram.items.push(Item::Divider {
                label: text_at(label, no),
            });
            return Ok(at + 1);
        }
        if text.starts_with("...") {
            let label = if text.chars().all(|c| c == '.') {
                None
            } else if text.len() > 6 && text.ends_with("...") {
                Some(text_at(text[3..text.len() - 3].trim(), no))
            } else {
                return Err(Declined::at(
                    no,
                    "a delay is written `...` or `... text ...`",
                ));
            };
            self.diagram.items.push(Item::Delay { label, line: no });
            self.after_delay = true;
            return Ok(at + 1);
        }
        if text.starts_with("||") {
            let height = if text.chars().all(|c| c == '|') {
                None
            } else {
                let inner = text
                    .strip_prefix("||")
                    .and_then(|t| t.strip_suffix("||"))
                    .and_then(|t| t.trim().parse::<f32>().ok())
                    .filter(|h| (0.0..=10_000.0).contains(h));
                match inner {
                    Some(h) => Some(h),
                    None => {
                        return Err(Declined::at(no, "a space is written `|||` or `||45||`"));
                    }
                }
            };
            self.diagram.items.push(Item::Space { height, line: no });
            return Ok(at + 1);
        }
        if let Some(word) = NOT_YET.iter().find(|w| {
            starts_with_ci(text, w)
                && text[w.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_alphanumeric())
        }) {
            return Err(Declined::at(no, format!("`{word}` is not supported yet")));
        }
        // Teoz: `{start} A -> B` names a message's height, and
        // `{start} <-> {end} : words` draws how long it takes between two.
        if let Some((anchor, rest)) = anchor_of(text) {
            return self.anchored(anchor, rest, no).map(|()| at + 1);
        }
        match split_message(text) {
            Some(Ok(raw)) => {
                self.message(raw, no)?;
                Ok(at + 1)
            }
            Some(Err(reason)) => Err(Declined::at(no, reason)),
            // Before any participant or message, the diagram is a
            // sequence diagram only because no other type claims it.
            // A command that draws a page of PlantUML's own.
            None if PAGES
                .iter()
                .any(|(word, _)| text.eq_ignore_ascii_case(word)) =>
            {
                let (word, page) = PAGES
                    .iter()
                    .find(|(word, _)| text.eq_ignore_ascii_case(word))
                    .copied()
                    .unwrap_or_default();
                Err(Declined::at(
                    no,
                    format!("`{word}` draws a page of {page}, which Omaspec does not draw yet"),
                ))
            }
            None if self.diagram.participants.is_empty() && self.diagram.items.is_empty() => {
                Err(Declined::at(
                    no,
                    format!(
                        "`{}` starts no diagram the native engine knows",
                        snippet(text)
                    ),
                ))
            }
            None => Err(Declined::at(
                no,
                format!(
                    "`{}` is not part of a sequence diagram the native engine can draw",
                    snippet(text)
                ),
            )),
        }
    }

    /// The line at `no` began with `&` or `/` and gave the items from
    /// `from` on: its message or note stands at the height of the one
    /// before.
    fn together(&mut self, from: usize, no: usize) -> Result<(), Declined> {
        let (earlier, new) = self.diagram.items.split_at_mut(from);
        // Without a message or a note before it there is no height to
        // share: the line is drawn as if it had no sign.
        let follows = earlier
            .iter()
            .any(|item| matches!(item, Item::Message(_) | Item::Note(_)));
        match new.first_mut() {
            Some(Item::Message(message)) => message.together = follows,
            Some(Item::Note(note)) => note.together = follows,
            _ => {
                return Err(Declined::at(
                    no,
                    "`&` and `/` go before a message or a note",
                ));
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Result<Diagram, Declined> {
        // A group or a box left open ends with the diagram, as PlantUML
        // ends it; lint says which one has no `end`.
        while let Some((_, line)) = self.groups.pop() {
            self.diagram.items.push(Item::GroupEnd { line });
        }
        self.open_boxes.clear();
        if let Some((participant, line)) = self.pending_create {
            let code = &self.diagram.participants[participant].code;
            return Err(Declined::at(
                line,
                format!("`create {code}` needs a message to `{code}` after it"),
            ));
        }
        self.frame.pages = 1 + self
            .diagram
            .items
            .iter()
            .filter(|i| matches!(i, Item::NewPage { .. }))
            .count();
        self.diagram.frame = self.frame;
        let places = &self.places;
        self.order
            .sort_by_key(|index| places.get(index).copied().unwrap_or(0));
        Ok(reordered(self.diagram, &self.order))
    }

    /// The participant called `code`, created if new. Like PlantUML, only
    /// the code counts: `"Web app"` is not the participant `"Web app" as
    /// Web`.
    fn participant(&mut self, code: &str, line: usize) -> usize {
        self.participant_as(code, None, line)
    }

    /// Like [`Self::participant`]; a new participant shows `label` if one
    /// is given, one that exists keeps its name.
    fn participant_as(&mut self, code: &str, label: Option<&str>, line: usize) -> usize {
        let index = self.find_or_add(code, label, line);
        self.used[index] = true;
        self.diagram.names.push(crate::Mention::used(code, line));
        index
    }

    /// Like [`Self::participant_as`], without counting it as used.
    fn find_or_add(&mut self, code: &str, label: Option<&str>, line: usize) -> usize {
        let found = self
            .diagram
            .participants
            .iter()
            .position(|p| p.code == code);
        if let Some(index) = found {
            return index;
        }
        self.diagram.participants.push(Participant {
            code: code.to_owned(),
            label: label.unwrap_or(code).to_owned(),
            shape: Shape::Participant,
            stereotype: None,
            stereotype_spaced: false,
            spot: None,
            color: None,
            link: None,
            line,
        });
        self.used.push(false);
        let index = self.diagram.participants.len() - 1;
        self.order.push(index);
        // Named first inside a box, it stands in the box, as in PlantUML,
        // and in those around it.
        for &open in &self.open_boxes {
            self.diagram.boxes[open].participants.push(index);
        }
        index
    }

    fn declare(&mut self, shape: Shape, rest: &str, no: usize) -> Result<usize, Declined> {
        let (first, quoted, mut rest) =
            declared_name(rest).ok_or_else(|| Declined::at(no, "a participant needs a name"))?;
        let mut second = None;
        if let Some(after) = keyword(rest.trim_start(), "as") {
            let (name, second_quoted, after) = declared_name(after)
                .ok_or_else(|| Declined::at(no, "`as` needs a name after it"))?;
            second = Some((name, second_quoted));
            rest = after;
        }
        // Unquoted, a name holds what a message may name.
        for (name, quoted) in [(&first, quoted)]
            .into_iter()
            .chain(second.iter().map(|(n, q)| (n, *q)))
        {
            if !quoted && !name.chars().all(is_name_char) {
                return Err(Declined::at(
                    no,
                    format!(
                        "`{}` is no participant name for PlantUML, which takes letters, digits, `_`, `.` and `@`",
                        snippet(name)
                    ),
                ));
            }
        }
        let (code, label) = match second {
            // "Long name" as L, L as "Long name", Name as N
            Some((alias, _)) if quoted => (alias, first),
            Some((label, true)) => (first, label),
            Some((alias, false)) => (alias, first),
            None => (first.clone(), first),
        };
        let mut stereotype = None;
        let mut stereotype_spaced = false;
        let mut spot = None;
        let mut color = None;
        let mut link = None;
        let mut place = None;
        let mut rest = rest.trim_start();
        while !rest.is_empty() {
            if let Some(after) = keyword(rest, "order") {
                let token = after.split_whitespace().next().unwrap_or("");
                place = Some(i64::from(token.parse::<i32>().map_err(|_| {
                    Declined::at(no, "`order` takes a whole number, as `order 10`")
                })?));
                rest = after.trim_start()[token.len()..].trim_start();
                continue;
            }
            if let Some(after) = rest.strip_prefix("<<") {
                let end = after
                    .find(">>")
                    .ok_or_else(|| Declined::at(no, "a stereotype needs `>>`"))?;
                if end == 0 {
                    return Err(Declined::at(no, "a stereotype needs a text"));
                }
                (spot, stereotype) = spotted(&after[..end]);
                stereotype_spaced = after[..end].starts_with(' ') && after[..end].ends_with(' ');
                rest = after[end + 2..].trim_start();
            } else if rest.starts_with('#') {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                color = Some(rest[..end].to_owned());
                rest = rest[end..].trim_start();
            } else if rest.starts_with("[[")
                && let Some(end) = rest.find("]]")
            {
                let (_, taken) = take_link(&rest[..end + 2], no)?;
                link = taken;
                rest = rest[end + 2..].trim_start();
            } else {
                return Err(Declined::at(
                    no,
                    format!(
                        "`{}` in a participant declaration is not supported yet",
                        snippet(rest)
                    ),
                ));
            }
        }

        self.diagram
            .names
            .push(crate::Mention::declared(&code, &label, no));
        let existing = self
            .diagram
            .participants
            .iter()
            .position(|p| p.code == code);
        let index = match existing {
            // PlantUML keeps how it first appeared and moves it to the
            // end, out of its box (into the open one, below).
            Some(index) => {
                // Only a box it leaves can be emptied by it: one that was
                // empty from the start stays as PlantUML draws it.
                let mut emptied = None;
                for (at, b) in self.diagram.boxes.iter_mut().enumerate() {
                    let held = b.participants.contains(&index);
                    b.participants.retain(|&i| i != index);
                    if held && b.participants.is_empty() && !self.open_boxes.contains(&at) {
                        emptied = Some(b.line);
                    }
                }
                if let Some(line) = emptied {
                    return Err(Declined::at(
                        no,
                        format!(
                            "declaring `{code}` again empties its box, which begins {}; that is not supported yet",
                            crate::common::lines_away(no, line)
                        ),
                    ));
                }
                self.order.retain(|&i| i != index);
                self.order.push(index);
                index
            }
            None => {
                self.diagram.participants.push(Participant {
                    code,
                    label,
                    shape,
                    stereotype,
                    stereotype_spaced,
                    spot,
                    color,
                    link,
                    line: no,
                });
                self.used.push(false);
                self.order.push(self.diagram.participants.len() - 1);
                self.diagram.participants.len() - 1
            }
        };
        for &open in &self.open_boxes {
            let members = &mut self.diagram.boxes[open].participants;
            if !members.contains(&index) {
                members.push(index);
            }
        }
        // Declared again, it keeps the place it was given first.
        if let Some(place) = place
            && existing.is_none()
        {
            self.places.insert(index, place);
        }
        Ok(index)
    }

    /// `create [shape] Name`.
    fn create(&mut self, rest: &str, no: usize) -> Result<(), Declined> {
        let participant = match shape_keyword(rest) {
            Some((shape, rest)) => self.declare(shape, rest, no)?,
            None => {
                let (code, tail) =
                    name(rest).ok_or_else(|| Declined::at(no, "`create` needs a participant"))?;
                if !tail.trim().is_empty() {
                    return Err(Declined::at(no, "`create` takes one participant"));
                }
                // The line that creates a participant declares it, unless
                // one above did.
                let known = self.diagram.participants.iter().any(|p| p.code == code);
                self.diagram.names.push(match known {
                    true => crate::Mention::used(&code, no),
                    false => crate::Mention::declared(&code, &code, no),
                });
                self.find_or_add(&code, None, no)
            }
        };
        self.created(participant, no)
    }

    /// `create` and `**`: the next message must go to `participant`, and
    /// its arrow draws the head. Nothing may use it before.
    fn created(&mut self, participant: usize, no: usize) -> Result<(), Declined> {
        let code = &self.diagram.participants[participant].code;
        if self.used[participant] {
            return Err(Declined::at(
                no,
                format!("`{code}` is created after it was used"),
            ));
        }
        if let Some((waiting, _)) = self.pending_create
            && waiting != participant
        {
            return Err(self.not_created(waiting, no));
        }
        self.pending_create = Some((participant, no));
        Ok(())
    }

    /// Whether the message from `from` to `to` creates the participant a
    /// `create` made; PlantUML takes no other message after `create`.
    fn creates(&mut self, from: End, to: End, no: usize) -> Result<bool, Declined> {
        let Some((created, _)) = self.pending_create.take() else {
            return Ok(false);
        };
        let it = End::Participant(created);
        if to == it && from != it {
            return Ok(true);
        }
        if from == it && !matches!(to, End::Participant(_)) {
            let code = &self.diagram.participants[created].code;
            return Err(Declined::at(
                no,
                format!("`{code}` sending the message that creates it is not supported yet"),
            ));
        }
        Err(self.not_created(created, no))
    }

    fn not_after_delay(&self, what: &str, no: usize) -> Result<(), Declined> {
        if self.after_delay {
            return Err(Declined::refused(
                no,
                format!("after a delay, PlantUML takes no `{what}` before the next message"),
            ));
        }
        Ok(())
    }

    fn not_created(&self, participant: usize, no: usize) -> Declined {
        let code = &self.diagram.participants[participant].code;
        Declined::refused(
            no,
            format!("after `create {code}`, the next message must go to `{code}`"),
        )
    }

    fn activate(&mut self, participant: usize, color: Option<String>, no: usize) {
        let caller = self
            .last_message
            .filter(|(_, to)| *to == End::Participant(participant))
            .map(|(from, _)| from);
        self.activations.push((participant, caller));
        self.diagram.items.push(Item::Activate {
            participant,
            color,
            line: no,
        });
    }

    fn deactivate(&mut self, participant: usize, no: usize) {
        if let Some(at) = self
            .activations
            .iter()
            .rposition(|(p, _)| *p == participant)
        {
            self.activations.remove(at);
        }
        self.diagram.items.push(Item::Deactivate {
            participant,
            line: no,
        });
    }

    /// `return label`: a dashed message from the newest activation back to
    /// whoever started it, which ends the activation.
    fn give_back(&mut self, label: &str, no: usize) -> Result<(), Declined> {
        let Some(&(participant, caller)) = self.activations.last() else {
            return Err(Declined::at(no, "`return` without an active participant"));
        };
        let Some(caller) = caller else {
            return Err(Declined::at(
                no,
                "`return`: no message started the activation it ends",
            ));
        };
        let creates = self.creates(End::Participant(participant), caller, no)?;
        let number = self.next_number();
        self.diagram.items.push(Item::Message(Message {
            from: End::Participant(participant),
            to: caller,
            arrow: Arrow {
                dashed: true,
                ..plain_arrow()
            },
            text: (!label.is_empty()).then(|| text_at(label, no)),
            number,
            creates,
            together: false,
            slant: 0.0,
            anchor: None,
            written_back: false,
            line: no,
        }));
        self.last_message = Some((End::Participant(participant), caller));
        self.after_delay = false;
        self.deactivate(participant, no);
        Ok(())
    }

    fn next_number(&mut self) -> Option<String> {
        let auto = &mut self.autonumber;
        if !auto.on {
            return None;
        }
        let n = auto.next;
        auto.next = auto.next.saturating_add(auto.step);
        let mut shown: Vec<String> = auto.levels.iter().map(i64::to_string).collect();
        shown.push(n.to_string());
        let shown = shown.join(".");
        // PlantUML keeps a number in levels bold, whatever the format.
        Some(match &auto.format {
            Some(format) if auto.levels.is_empty() => number_with(format, &shown),
            _ => format!("<b>{shown}</b>"),
        })
    }

    fn autonumber(&mut self, rest: &str, no: usize) -> Result<(), Declined> {
        if let Some(after) = keyword(rest, "stop") {
            if !after.is_empty() {
                return Err(Declined::at(no, "`autonumber stop` takes nothing after it"));
            }
            self.autonumber.on = false;
            return Ok(());
        }
        if let Some(after) = keyword(rest, "inc") {
            return self.raise_level(after.trim(), no);
        }
        let (resume, mut rest) = match keyword(rest, "resume") {
            Some(after) => (true, after),
            None => (false, rest),
        };
        let mut levels = None;
        let mut numbers = Vec::new();
        let mut format = None;
        loop {
            rest = rest.trim_start();
            if rest.is_empty() {
                break;
            }
            if format.is_some() {
                return Err(Declined::at(no, "nothing may follow the autonumber format"));
            }
            if let Some(quoted) = rest.strip_prefix('"') {
                let end = quoted.find('"').ok_or_else(|| {
                    Declined::at(no, "the autonumber format needs a closing `\"`")
                })?;
                format = Some(quoted[..end].to_owned());
                rest = &quoted[end + 1..];
                continue;
            }
            let token = rest.split_whitespace().next().unwrap_or(rest);
            // `1.1.1`: the start, its levels before the one that counts.
            let leveled = token.contains('.') && numbers.is_empty() && levels.is_none() && !resume;
            if leveled {
                let parts: Option<Vec<i64>> = token.split('.').map(|p| p.parse().ok()).collect();
                let Some(mut parts) = parts.filter(|p| p.len() <= 26) else {
                    return Err(Declined::at(
                        no,
                        format!("`autonumber {}` is not supported yet", snippet(rest)),
                    ));
                };
                numbers.push(parts.pop().unwrap_or(1));
                levels = Some(parts);
                rest = &rest[token.len()..];
                continue;
            }
            match token.parse::<i64>() {
                Ok(n) if numbers.len() < 2 => numbers.push(n),
                _ => {
                    return Err(Declined::at(
                        no,
                        format!("`autonumber {}` is not supported yet", snippet(rest)),
                    ));
                }
            }
            rest = &rest[token.len()..];
        }
        let auto = &mut self.autonumber;
        if resume {
            if numbers.len() > 1 {
                return Err(Declined::at(no, "`autonumber resume` takes one step"));
            }
            if let Some(&step) = numbers.first() {
                auto.step = step;
            }
            if format.is_some() {
                auto.format = format;
            }
        } else {
            auto.next = numbers.first().copied().unwrap_or(1);
            auto.step = numbers.get(1).copied().unwrap_or(1);
            auto.format = format;
            auto.levels = levels.unwrap_or_default();
        }
        auto.on = true;
        Ok(())
    }

    /// `autonumber inc A`: the first level up by one, those after it and
    /// the count back to 1; `B` the second, and so on.
    fn raise_level(&mut self, letter: &str, no: usize) -> Result<(), Declined> {
        let auto = &mut self.autonumber;
        let level = match letter.as_bytes() {
            // Without a letter, the level before the count.
            [] => auto.levels.len().checked_sub(1),
            [b] if b.is_ascii_alphabetic() => Some(usize::from(b.to_ascii_uppercase() - b'A')),
            _ => return Err(Declined::at(no, "`autonumber inc` takes a letter: A, B, …")),
        };
        match level {
            Some(level) if level < auto.levels.len() => {
                auto.levels[level] = auto.levels[level].saturating_add(1);
                for lower in &mut auto.levels[level + 1..] {
                    *lower = 1;
                }
                auto.next = 1;
            }
            // A number without levels skips one, as PlantUML counts; on
            // the count's own level it goes on as it goes.
            _ if auto.levels.is_empty() => auto.next = auto.next.saturating_add(1),
            _ => {}
        }
        Ok(())
    }

    fn message(&mut self, raw: RawMessage, no: usize) -> Result<(), Declined> {
        let (life, text) = lifecycle(raw.rest).map_err(|reason| Declined::at(no, reason))?;
        let starred = life.steps.contains(&Step::Create);
        let parts = raw.arrow;
        // Ends in the order they are written: participants appear in that order.
        let left = self.end(raw.left, Side::Left, no);
        let right = match raw.right {
            RawEnd::Name { code, label } if starred => {
                let index = self.find_or_add(&code, label.as_deref(), no);
                self.created(index, no)?;
                self.used[index] = true;
                self.diagram.names.push(crate::Mention::used(&code, no));
                End::Participant(index)
            }
            other => self.end(other, Side::Right, no),
        };
        let (from, to, head, tail, end_mark, start_mark) = match (parts.left_head, parts.right_head)
        {
            (Head::None, head) => (
                left,
                right,
                head,
                Head::None,
                parts.right_mark,
                parts.left_mark,
            ),
            (head, Head::None) => (
                right,
                left,
                head,
                Head::None,
                parts.left_mark,
                parts.right_mark,
            ),
            (tail, head) => (left, right, head, tail, parts.right_mark, parts.left_mark),
        };
        if !matches!(from, End::Participant(_)) && !matches!(to, End::Participant(_)) {
            return Err(Declined::at(no, "a message needs a participant at one end"));
        }
        if starred && (to != right || !matches!(to, End::Participant(_))) {
            return Err(Declined::at(
                no,
                "`**` needs an arrow pointing right, to the participant it creates",
            ));
        }
        let creates = self.creates(from, to, no)?;
        let number = self.next_number();
        self.diagram.items.push(Item::Message(Message {
            from,
            to,
            arrow: Arrow {
                dashed: parts.dashed,
                head,
                tail,
                end_mark,
                start_mark,
                color: parts.color,
                bold: parts.bold,
            },
            text: text.filter(|t| !t.is_empty()).map(|t| text_at(t, no)),
            number,
            creates,
            together: false,
            slant: raw.slant,
            anchor: None,
            written_back: parts.left_head != Head::None && parts.right_head == Head::None,
            line: no,
        }));
        self.last_message = Some((from, to));
        self.after_delay = false;
        for &step in life.steps {
            let (end, what) = match step {
                Step::Create => continue,
                Step::Deactivate => (from, "`--` needs a participant sending the message"),
                Step::Activate => (to, "`++` needs a participant receiving the message"),
                Step::Destroy => (to, "`!!` needs a participant receiving the message"),
            };
            let End::Participant(participant) = end else {
                return Err(Declined::at(no, what));
            };
            match step {
                Step::Activate => self.activate(participant, life.color.clone(), no),
                Step::Deactivate => self.deactivate(participant, no),
                _ => self.diagram.items.push(Item::Destroy {
                    participant,
                    line: no,
                }),
            }
        }
        // `autoactivate on`, where the message says nothing of bars itself
        // and is not lost (`->x`): a call opens one on its receiver, in the
        // color after it, a reply closes its sender's. Between a participant
        // and the edge, the participant is the one, whichever way it points.
        if self.autoactivate && life.steps.is_empty() && end_mark != Mark::Cross {
            let lone = match (from, to) {
                (End::Participant(_), End::Participant(_)) => None,
                (End::Participant(p), _) | (_, End::Participant(p)) => Some(p),
                _ => None,
            };
            let (opens, closes) = match (lone, from, to) {
                (Some(p), ..) => (Some(p), Some(p)),
                (None, End::Participant(sender), End::Participant(receiver)) => {
                    (Some(receiver), Some(sender))
                }
                _ => (None, None),
            };
            match (parts.dashed, opens, closes) {
                (false, Some(p), _) => self.activate(p, life.color.clone(), no),
                (true, _, Some(p)) if self.activations.iter().any(|(q, _)| *q == p) => {
                    self.deactivate(p, no);
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn end(&mut self, raw: RawEnd, side: Side, no: usize) -> End {
        match raw {
            RawEnd::Name { code, label } => {
                End::Participant(self.participant_as(&code, label.as_deref(), no))
            }
            RawEnd::Edge => End::Edge(side),
            RawEnd::Short => End::Short(side),
        }
    }

    /// `note`, `hnote`, `rnote` in all their places; `None` if `lines[at]`
    /// is not a note.
    fn note(&mut self, lines: &[Line], at: usize) -> Result<Option<usize>, Declined> {
        let Line { no, text, .. } = lines[at];
        // Where a note beside a message goes among the items.
        let mut beside_at = None;
        let Some((shape, rest)) = [
            ("note", NoteShape::Note),
            ("hnote", NoteShape::Hexagon),
            ("rnote", NoteShape::Rectangle),
        ]
        .into_iter()
        .find_map(|(word, shape)| keyword(text, word).map(|rest| (shape, rest))) else {
            return Ok(None);
        };
        let side = word_then(rest, "left")
            .map(|rest| (Side::Left, rest))
            .or_else(|| word_then(rest, "right").map(|rest| (Side::Right, rest)));
        let (place, rest) = if let Some((side, rest)) = side {
            // `note left S1` is `note left of S1`, where S1 is there.
            let beside = keyword(rest, "of").or_else(|| {
                let (code, _) = name(rest.trim_start())?;
                self.diagram
                    .participants
                    .iter()
                    .any(|p| p.code == code)
                    .then_some(rest)
            });
            match beside {
                Some(rest) => {
                    let (code, rest) = name(rest)
                        .ok_or_else(|| Declined::at(no, "`note … of` needs a participant"))?;
                    let p = self.participant(&code, no);
                    let place = match side {
                        Side::Left => NotePlace::LeftOf(p),
                        Side::Right => NotePlace::RightOf(p),
                    };
                    (place, rest)
                }
                None => {
                    // Right after the message, before the bars it opens
                    // or closes: the drawer takes those after the note.
                    let Some(message) = self.last_message_index() else {
                        return Err(Declined::at(
                            no,
                            "a note without `of` must follow a message",
                        ));
                    };
                    beside_at = Some(message + 1);
                    (NotePlace::Message(side), rest)
                }
            }
        } else if let Some(rest) = word_then(rest, "bottom").or_else(|| word_then(rest, "top")) {
            let beside = keyword(rest, "of").or_else(|| {
                let (code, _) = name(rest.trim_start())?;
                self.diagram
                    .participants
                    .iter()
                    .any(|p| p.code == code)
                    .then_some(rest)
            });
            match beside {
                Some(rest) => {
                    let (code, rest) = name(rest)
                        .ok_or_else(|| Declined::at(no, "`note … of` needs a participant"))?;
                    let p = self.participant(&code, no);
                    (NotePlace::Over(p, p), rest)
                }
                None => {
                    let span = self
                        .diagram
                        .items
                        .iter()
                        .rev()
                        .find_map(|item| match item {
                            Item::Message(m) => match (m.from, m.to) {
                                (End::Participant(a), End::Participant(b)) => {
                                    Some((a.min(b), a.max(b)))
                                }
                                (End::Participant(p), _) | (_, End::Participant(p)) => Some((p, p)),
                                _ => None,
                            },
                            _ => None,
                        })
                        .or_else(|| {
                            self.diagram
                                .participants
                                .len()
                                .checked_sub(1)
                                .map(|last| (last, last))
                        });
                    let Some((a, b)) = span else {
                        return Err(Declined::at(
                            no,
                            "a note without participants is not supported yet",
                        ));
                    };
                    (NotePlace::Over(a, b), rest)
                }
            }
        } else if let Some(rest) = keyword(rest, "over") {
            let (over, rest) = self.names(rest, no)?;
            (NotePlace::Over(over[0], over[over.len() - 1]), rest)
        } else if let Some(rest) = word_then(rest, "across") {
            (NotePlace::Across, rest)
        } else {
            return Err(Declined::at(
                no,
                format!("`{}` is not supported yet", snippet(text)),
            ));
        };
        let (color, rest) =
            leading_color(rest.trim_start()).map_err(|reason| Declined::at(no, reason))?;
        let (text, next) = if let Some(single) = rest.trim_start().strip_prefix(':') {
            (text_at(single.trim(), no), at + 1)
        } else if rest.trim().is_empty() {
            block_text(lines, at, "note", |l| {
                matches!(
                    l.split_whitespace()
                        .collect::<String>()
                        .to_ascii_lowercase()
                        .as_str(),
                    "endnote" | "endhnote" | "endrnote"
                )
            })?
        } else {
            return Err(Declined::at(
                no,
                format!("`{}` in a note is not supported yet", snippet(rest.trim())),
            ));
        };
        let note = Item::Note(Note {
            shape,
            place,
            text,
            color,
            together: false,
            line: no,
        });
        match beside_at {
            Some(at) => self.diagram.items.insert(at, note),
            None => self.diagram.items.push(note),
        }
        Ok(Some(next))
    }

    /// A line that starts with an anchor (`{start}`): the message it names,
    /// or a duration from it to another.
    fn anchored(&mut self, anchor: &str, rest: &str, no: usize) -> Result<(), Declined> {
        if let Some(after) = rest.strip_prefix("<->") {
            let Some((to, rest)) = anchor_of(after.trim_start()) else {
                return Err(Declined::at(
                    no,
                    "a duration goes between two anchors, as `{start} <-> {end} : words`",
                ));
            };
            if anchor == to {
                return Err(Declined::at(
                    no,
                    format!("a duration goes between two anchors, not `{{{to}}}` twice"),
                ));
            }
            for name in [anchor, to] {
                if !self.anchors.contains(name) {
                    return Err(Declined::at(
                        no,
                        format!("`{{{name}}}` names no message before this line"),
                    ));
                }
            }
            let label = match rest.trim() {
                "" => None,
                words => match words.strip_prefix(':') {
                    Some(words) => (!words.trim().is_empty()).then(|| text_at(words.trim(), no)),
                    None => {
                        return Err(Declined::at(
                            no,
                            format!("unexpected `{}` after the duration", snippet(words)),
                        ));
                    }
                },
            };
            self.diagram.items.push(Item::Duration {
                from: anchor.to_owned(),
                to: to.to_owned(),
                label,
                line: no,
            });
            return Ok(());
        }
        match split_message(rest) {
            Some(Ok(raw)) => {
                if !self.anchors.insert(anchor.to_owned()) {
                    return Err(Declined::at(
                        no,
                        format!("`{{{anchor}}}` names a message already"),
                    ));
                }
                self.message(raw, no)?;
                let at = self
                    .diagram
                    .items
                    .iter()
                    .rposition(|item| matches!(item, Item::Message(_)));
                if let Some(Item::Message(m)) = at.map(|at| &mut self.diagram.items[at]) {
                    m.anchor = Some(anchor.to_owned());
                }
                Ok(())
            }
            Some(Err(reason)) => Err(Declined::at(no, reason)),
            None => Err(Declined::at(
                no,
                format!("an anchor (`{{{anchor}}}`) goes before a message"),
            )),
        }
    }

    /// The last item if it is a message, or the message the bars after
    /// it belong to (`++`, `--`, `!!`, `autoactivate`).
    fn last_message_index(&self) -> Option<usize> {
        let items = &self.diagram.items;
        let at = items.iter().rposition(|item| {
            !matches!(
                item,
                Item::Activate { .. } | Item::Deactivate { .. } | Item::Destroy { .. }
            )
        })?;
        matches!(items[at], Item::Message(_)).then_some(at)
    }

    /// `ref over A, B : text`, or the text on the lines up to `end ref`.
    fn reference(&mut self, lines: &[Line], at: usize, rest: &str) -> Result<usize, Declined> {
        let no = lines[at].no;
        let rest = keyword(rest, "over")
            .ok_or_else(|| Declined::at(no, "a reference is written `ref over A, B : text`"))?;
        let (over, rest) = self.names(rest, no)?;
        let (color, rest) =
            leading_color(rest.trim_start()).map_err(|reason| Declined::at(no, reason))?;
        let (text, next) = if let Some(single) = rest.trim_start().strip_prefix(':') {
            (text_at(single.trim(), no), at + 1)
        } else if rest.trim().is_empty() {
            block_text(lines, at, "ref", |l| squeezed_eq(l, "endref"))?
        } else {
            return Err(Declined::at(
                no,
                format!(
                    "`{}` in a reference is not supported yet",
                    snippet(rest.trim())
                ),
            ));
        };
        self.diagram.items.push(Item::Ref { over, text, color });
        Ok(next)
    }

    /// One or more participants separated by commas.
    fn names<'a>(&mut self, rest: &'a str, no: usize) -> Result<(Vec<usize>, &'a str), Declined> {
        let mut out = Vec::new();
        let mut rest = rest;
        loop {
            let (code, after) = name(rest.trim_start())
                .ok_or_else(|| Declined::at(no, "a participant is missing"))?;
            out.push(self.participant(&code, no));
            match after.trim_start().strip_prefix(',') {
                Some(more) => rest = more,
                None => return Ok((out, after)),
            }
        }
    }

    fn open_box(&mut self, rest: &str, no: usize) -> Result<(), Declined> {
        let rest = rest.trim();
        let (title, rest) = if let Some(quoted) = rest.strip_prefix('"') {
            let end = quoted
                .find('"')
                .ok_or_else(|| Declined::at(no, "the box title needs a closing `\"`"))?;
            (Some(quoted[..end].to_owned()), quoted[end + 1..].trim())
        } else {
            let end = rest.find('#').unwrap_or(rest.len());
            let title = rest[..end].trim();
            ((!title.is_empty()).then(|| title.to_owned()), &rest[end..])
        };
        let color = color_only(rest, no)?;
        self.diagram.boxes.push(ParticipantBox {
            title: title.map(|t| Text {
                value: t,
                line: no,
                col: None,
            }),
            color,
            line: no,
            participants: Vec::new(),
            depth: self.open_boxes.len(),
        });
        self.open_boxes.push(self.diagram.boxes.len() - 1);
        Ok(())
    }

    /// Group starts and `else`; `false` if the line is neither.
    fn group(&mut self, text: &str, no: usize) -> Result<bool, Declined> {
        for (word, kind) in GROUPS {
            // `alt#Gold`: the tab's color, right after the word.
            let tabbed = starts_with_ci(text, word)
                .then(|| group_color(&text[word.len()..]))
                .flatten();
            let (tab, rest) = if let Some((tab, rest)) = tabbed {
                (Some(tab), rest.trim_start())
            } else if let Some(rest) = keyword(text, word) {
                // `Loop -> Bob` / `Loop <- Bob` is a message from a participant
                // named Loop; `alt <color:red>ok</color>` is markup.
                if rest.starts_with('-') || (rest.starts_with('<') && arrow::reads_as_message(text))
                {
                    continue;
                }
                (None, rest)
            } else {
                continue;
            };
            // `alt #LightBlue`: the color behind its first part.
            let (fill, rest) = match group_color(rest) {
                Some((fill, rest)) => (Some(fill), rest.trim_start()),
                None => (None, rest),
            };
            let (label, secondary) = match rest.strip_suffix(']').and_then(|r| r.rsplit_once('[')) {
                Some((label, secondary)) if kind == GroupKind::Group => {
                    (label.trim(), Some(secondary.trim()))
                }
                _ => (rest, None),
            };
            self.diagram.items.push(Item::GroupStart {
                kind,
                label: (!label.is_empty()).then(|| text_at(label, no)),
                secondary: secondary.filter(|s| !s.is_empty()).map(|s| text_at(s, no)),
                tab,
                fill,
                line: no,
            });
            self.groups.push((kind, no));
            return Ok(true);
        }
        if let Some(rest) = keyword(text, "else") {
            if self.groups.is_empty() {
                return Err(Declined::refused(no, "`else` outside a group"));
            }
            let (fill, rest) = match group_color(rest) {
                Some((fill, rest)) => (Some(fill), rest.trim()),
                None => (None, rest.trim()),
            };
            self.diagram.items.push(Item::GroupElse {
                label: (!rest.is_empty()).then(|| text_at(rest, no)),
                fill,
                line: no,
            });
            return Ok(true);
        }
        Ok(false)
    }
}

/// Like [`keyword`], but the word may also be followed by `:` (`note
/// left: text`), which stays in the rest.
fn word_then<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    keyword(text, word).or_else(|| {
        let rest = text.get(word.len()..)?;
        (starts_with_ci(text, word) && rest.starts_with(':')).then_some(rest)
    })
}

fn shape_keyword(text: &str) -> Option<(Shape, &str)> {
    SHAPES
        .iter()
        .find_map(|&(word, shape)| keyword(text, word).map(|rest| (shape, rest)))
        // `Participant -> Bob` is a message from a participant so named.
        .filter(|(_, rest)| !rest.starts_with(['-', '<']))
}

/// `diagram` with its participants in `order`, every index following.
fn reordered(mut diagram: Diagram, order: &[usize]) -> Diagram {
    if order.iter().enumerate().all(|(at, &i)| at == i) {
        return diagram;
    }
    let mut new = vec![0; order.len()];
    for (at, &old) in order.iter().enumerate() {
        new[old] = at;
    }
    let mut old = std::mem::take(&mut diagram.participants)
        .into_iter()
        .map(Some)
        .collect::<Vec<_>>();
    diagram.participants = order.iter().filter_map(|&i| old[i].take()).collect();
    let end = |e: &mut End| {
        if let End::Participant(i) = e {
            *i = new[*i];
        }
    };
    for item in &mut diagram.items {
        match item {
            Item::Message(m) => {
                end(&mut m.from);
                end(&mut m.to);
            }
            Item::Note(note) => match &mut note.place {
                NotePlace::LeftOf(i) | NotePlace::RightOf(i) => *i = new[*i],
                NotePlace::Over(a, b) => {
                    let (x, y) = (new[*a], new[*b]);
                    (*a, *b) = (x.min(y), x.max(y));
                }
                NotePlace::Across | NotePlace::Message(_) => {}
            },
            Item::Ref { over, .. } => {
                for i in over.iter_mut() {
                    *i = new[*i];
                }
                over.sort_unstable();
            }
            Item::Activate { participant, .. }
            | Item::Deactivate { participant, .. }
            | Item::Destroy { participant, .. } => *participant = new[*participant],
            _ => {}
        }
    }
    for b in &mut diagram.boxes {
        for i in b.participants.iter_mut() {
            *i = new[*i];
        }
    }
    diagram
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '@')
}

/// A participant name at the start of `text` (after spaces): in quotes, or
/// a run of letters, digits, `_`, `.` and `@`. With the rest of the text.
fn name(text: &str) -> Option<(String, &str)> {
    let text = text.trim_start();
    if let Some(quoted) = text.strip_prefix('"') {
        let end = quoted.find('"')?;
        let name = quoted[..end].trim();
        return (!name.is_empty()).then(|| (name.to_owned(), &quoted[end + 1..]));
    }
    let end = text.find(|c| !is_name_char(c)).unwrap_or(text.len());
    (end > 0).then(|| (text[..end].to_owned(), &text[end..]))
}

/// A name in a declaration: quoted, or anything up to a space, `#` or `<`.
/// With whether it was quoted, and the rest.
fn declared_name(text: &str) -> Option<(String, bool, &str)> {
    let text = text.trim_start();
    if text.starts_with('"') {
        let (name, rest) = name(text)?;
        return Some((name, true, rest));
    }
    let end = text
        .find(|c: char| c.is_whitespace() || matches!(c, '#' | '<' | '"'))
        .unwrap_or(text.len());
    (end > 0).then(|| (text[..end].to_owned(), false, &text[end..]))
}

/// A `#color` at the start of `text`, and the rest; `#` alone is none.
fn leading_color(text: &str) -> Result<(Option<String>, &str), &'static str> {
    if !text.starts_with('#') {
        return Ok((None, text));
    }
    let end = text
        .find(|c: char| c.is_whitespace() || c == ':')
        .unwrap_or(text.len());
    if end == 1 {
        return Err("a color is missing after `#`");
    }
    Ok((Some(text[..end].to_owned()), &text[end..]))
}

/// A group's color at the start of `text`, as PlantUML takes it: `#`
/// and word characters (`#Gold`, `#FF0000`); `# of retries` is words.
fn group_color(text: &str) -> Option<(String, &str)> {
    let after = text.strip_prefix('#')?;
    let end = after
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(after.len());
    let rest = &after[end..];
    (end > 0 && (rest.is_empty() || rest.starts_with(char::is_whitespace)))
        .then(|| (text[..end + 1].to_owned(), rest))
}

/// `text` is empty or one `#color`.
fn color_only(text: &str, no: usize) -> Result<Option<String>, Declined> {
    let (color, rest) = leading_color(text).map_err(|reason| Declined::at(no, reason))?;
    if rest.trim().is_empty() {
        Ok(color)
    } else {
        Err(Declined::at(
            no,
            format!("unexpected `{}`", snippet(rest.trim())),
        ))
    }
}

/// `format` (PlantUML's autonumber format) with `n` in place of its first
/// run of `0` and `#`; `0`s pad with zeros. Markup in `<…>` is left alone.
fn number_with(format: &str, n: &str) -> String {
    let mut in_tag = false;
    let mut run: Option<(usize, usize)> = None;
    for (i, b) in format.bytes().enumerate() {
        if in_tag {
            in_tag = b != b'>';
            continue;
        }
        match b {
            b'0' | b'#' => run = Some((run.map_or(i, |(start, _)| start), i + 1)),
            _ if run.is_some() => break,
            b'<' => in_tag = true,
            _ => {}
        }
    }
    let Some((start, end)) = run else {
        return format!("{format}{n}");
    };
    let width = format[start..end].matches('0').count();
    let (sign, digits) = n.strip_prefix('-').map_or(("", n), |digits| ("-", digits));
    let zeros = "0".repeat(width.saturating_sub(digits.len()));
    format!(
        "{}{sign}{zeros}{digits}{}",
        &format[..start],
        &format[end..]
    )
}
