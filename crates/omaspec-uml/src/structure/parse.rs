//! From the body's lines to a [`Diagram`]. A line the parser does not
//! understand declines the whole diagram, naming that line.
//!
//! Names belong to the whole diagram, as in PlantUML. A name a line uses
//! before it is declared is created where the line is; a later declaration
//! of that name fills the same element in.

use super::{
    Crossing, Dash, Diagram, Direction, Element, Group, Head, Link, Member, Note, Robust, Shape,
    Side, Slot, Spot, SpotKind, Text, UNNAMED,
};
use crate::Declined;
use crate::common::{Frame, block_text, keyword, snippet, squeezed_eq, text_at};
use crate::graph::across::holding;
use crate::source::{Line, offset_in};
use std::collections::HashSet;

mod arrow;
mod association;
mod decl;
mod declare;
mod described;
mod detect;
mod finish;
mod member;
mod note;
mod resolve;
#[cfg(test)]
mod tests;

use arrow::*;
use association::Association;

use decl::*;
pub(super) use detect::is_described as described;
pub use detect::is_structure;
use detect::*;
use finish::*;
pub(crate) use member::SIGNED_KINDS;
pub(super) use member::member_is;
use member::*;
use note::side_of;

/// How deep `text` leaves the braces and brackets open, from `depth`,
/// those in its strings not counted.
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

/// `page 2x2`, `page 2 x 3`: how many pages across and down; whether each
/// count is one PlantUML takes (1 to 2147483647). `None` for no such line.
fn pages(text: &str) -> Option<bool> {
    let rest = crate::common::keyword(text, "page")?;
    let (across, down) = rest.split_once(['x', 'X'])?;
    let digits = |n: &str| {
        let n = n.trim();
        !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())
    };
    if !digits(across) || !digits(down) {
        return None;
    }
    let count = |n: &str| n.trim().parse::<i32>().is_ok_and(|n| n > 0);
    Some(count(across) && count(down))
}

/// Parses a structure diagram from the lines [`crate::source::body`] gives.
pub fn parse(lines: &[Line]) -> Result<Diagram, Declined> {
    let deciding = crate::common::deciding(lines);
    let is_described = described(&deciding);
    let has_class_only =
        deciding.iter().any(|line| class_only(line.text.trim())) || mixing(&deciding);

    let make_parser = |prev: Option<&Parser>| {
        let mut p = Parser::default();
        p.frame.boxes_by_stereotype = true;
        if is_described {
            p.classes = false;
            p.frame.colons = crate::common::Colons::Both;
        }
        p.class_only = has_class_only;
        if let Some(prev) = prev {
            p.frame.skinparams.clone_from(&prev.frame.skinparams);
            p.frame.scale = prev.frame.scale;
            p.frame.flat_packages = prev.frame.flat_packages;
            p.direction = prev.direction;
            p.separator.clone_from(&prev.separator);
        }
        p
    };

    let mut parser = make_parser(None);
    let mut first: Option<Diagram> = None;
    let mut more_pages: Vec<Group> = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let trimmed = lines[at].text.trim();
        if keyword(trimmed, "newpage").is_some_and(|r| r.trim().is_empty())
            && !names_an_end(trimmed, "newpage")
        {
            if parser.members.is_some() || !parser.open.is_empty() || !parser.together.is_empty() {
                return Err(Declined::at(
                    lines[at].no,
                    "a new page inside an open block is not supported",
                ));
            }
            let next_parser = make_parser(Some(&parser));
            let finished = parser.finish()?;
            match &mut first {
                None => first = Some(finished),
                Some(d) => {
                    d.frame.skinparams = finished.frame.skinparams;
                    d.page_names.push(finished.names);
                    more_pages.push(finished.root);
                }
            }
            parser = next_parser;
            at += 1;
            continue;
        }
        at = match parser.frame.line(lines, at)? {
            Some(next) => next,
            None => parser.line(lines, at)?,
        };
    }
    let last = parser.finish()?;
    let mut diagram = match first {
        None => last,
        Some(mut d) => {
            d.frame.skinparams = last.frame.skinparams;
            if d.frame.footer.is_none() {
                d.frame.footer = last.frame.footer;
            }
            d.page_names.push(last.names);
            more_pages.push(last.root);
            d.more_pages = more_pages;
            d.frame.pages = 1 + d.more_pages.len();
            d
        }
    };
    if diagram.more_pages.is_empty() {
        diagram.frame.pages = diagram.frame.pages.max(1);
    }
    Ok(diagram)
}

const MAX_DEPTH: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    None,
    Members,
    Group,
}

/// The word of a line `together` makes: across the flow, whichever way
/// the flow runs, the second box after the first.
const ACROSS: &str = "across";

/// The word of a line of one dash or dot and no word (`A <|- B`): its
/// second box beside its first, as `-right->` holds it, the two in the
/// order written, as PlantUML ranks them; between boxes of different
/// packages a line like any other.
const BESIDE: &str = "beside";

struct RawName {
    key: String,
    label: String,
    shape: Option<Shape>,
    /// Written in quotes: one name, whatever it holds (`"ns::Impl"`).
    quoted: bool,
    /// `:A:/` or `(U)/` at a line's end: business.
    business: bool,
}

struct Inherit {
    raw: RawName,
    dash: Dash,
}

struct Decl {
    key: String,
    label: String,
    shape: Shape,
    stereotypes: Vec<String>,
    /// The circle its keyword gives it (`protocol`: `P`), or the one its
    /// stereotype writes (`<< (S,#FF7700) >>`); else its shape's.
    spot: Option<Spot>,
    /// A stereotype wrote its circle.
    spotted: bool,
    fill: Option<String>,
    line_color: Option<String>,
    /// The rest of an inline style (`#fill;line.dashed;text:navy`).
    more: More,
    open: Open,
    parents: Vec<Inherit>,
    link: Option<crate::text::Link>,
    /// `-class`: its visibility.
    visibility: Option<char>,
    /// `<> D`: its name is the whole diagram's, as PlantUML reads the
    /// short form: another box of it anywhere is refused.
    global: bool,
    /// `actor/`, `:A:/`, `usecase/`, `(U)/`: business.
    business: bool,
    line: usize,
}

struct ArrowBits {
    from_head: Head,
    to_head: Head,
    dash: Dash,
    bold: bool,
    hidden: bool,
    /// The word of a hidden line that says where its second box goes
    /// (`-[hidden]right-`).
    toward: Option<&'static str>,
    color: Option<String>,
    /// Its width and its words' color, written in its bracket.
    style: super::LineStyle,
    /// Its own style after its far end (`#line:red;line.bold`), laid over
    /// the rest once its ends are found ([`own_style`]).
    own: Option<String>,
    /// The qualifier beside each end (`Shop [customerId: long] -->`).
    qualifiers: [Option<Text>; 2],
    /// A direction in short with no more of the arrow's body after it
    /// (`-r>`, `--d`), which PlantUML reads in a class diagram alone.
    loose: bool,
    /// Its body dotted by tildes (`~~`), which only a description diagram
    /// draws.
    tilde: bool,
}

struct RawRel {
    from: RawName,
    to: RawName,
    from_card: Option<Text>,
    to_card: Option<Text>,
    arrow: ArrowBits,
    label: Option<String>,
}

struct Pending {
    from: RawName,
    to: RawName,
    /// The members its ends are at (`Foo::field1 --> Bar::field3`), found
    /// on their boxes as the line is placed.
    members: MemberEnds,
    /// Its own width and words' color.
    style: super::LineStyle,
    /// Its own style after its far end ([`ArrowBits::own`]).
    own: Option<String>,
    /// The qualifier beside each end ([`ArrowBits::qualifiers`]).
    qualifiers: [Option<Text>; 2],
    /// `note on link` after it.
    note: Option<super::LinkNote>,
    from_card: Option<Text>,
    to_card: Option<Text>,
    from_head: Head,
    to_head: Head,
    dash: Dash,
    bold: bool,
    hidden: bool,
    toward: Option<&'static str>,
    color: Option<String>,
    label: Option<String>,
    line: usize,
    home: Vec<usize>,
    /// Whether each end names its box by its key alone: one a line names
    /// before any box of that name stood (PlantUML makes it then), or a
    /// declaration's parent (`extends Socket`), is not a class made from
    /// `net.Socket`.
    strict: [bool; 2],
    /// The box each end found where the line stands, by a short name
    /// (`C` of `a.b.C`): a `C` declared later is not the line's.
    found: [Option<Vec<usize>>; 2],
}

/// A line's ends at members: for each, whether the member is named by its
/// quoted words, and the name or the words.
type MemberEnds = [Option<(bool, String)>; 2];

struct RawNote {
    target: String,
    /// Its target was written as a line writes a box (`[Web Server]`,
    /// `(Log in)`, `:Admin:`, `() HTTP`): found by its name alone, as
    /// PlantUML finds it, not by the words of one named otherwise.
    keyed: bool,
    /// The package it is written in, where its target is looked for
    /// first.
    home: Vec<usize>,
    /// The box it is on, where the note named none and that box is known.
    at: Option<Vec<usize>>,
    side: Side,
    text: Text,
    line: usize,
    fill: Option<String>,
    line_color: Option<String>,
}

/// How a name finds its box ([`Parser::find_by`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lookup {
    /// By its key alone.
    Key,
    /// As a declaration finds it.
    Declared,
    /// As a line finds it.
    Line,
}

/// The label of a box made in packages from a whole name: its last part,
/// with what was written after the name (`<T>`), or the label written of
/// its own.
fn short_label(label: &str, key: &str, last: &str) -> String {
    match label.strip_prefix(key) {
        Some(rest) => format!("{last}{rest}"),
        None => label.to_owned(),
    }
}

/// What a parser made last ([`Parser::recent`]).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Recent {
    Nothing,
    /// A box by its name, and where it stands when that is known.
    Element(String, Option<Vec<usize>>),
    Note,
    /// An association's point (`(A, B) .. C`).
    Point,
}

struct Parser {
    frame: Frame,
    root: Group,
    open: Vec<(Vec<usize>, usize)>,
    members: Option<(Vec<usize>, usize)>,
    slot: Slot,
    last: Option<Vec<usize>>,
    /// What was made last, as PlantUML counts it for a note without `of`:
    /// an element declared or first named (by a line, by a member line),
    /// or a note.
    recent: Recent,
    /// The names declared or named so far, for [`Parser::recent`].
    named: HashSet<String>,
    pending: Vec<Pending>,
    raw_notes: Vec<RawNote>,
    /// The notes on members, resolved once `hide` has taken members and
    /// boxes out: by the line of each note, its member's name or quoted
    /// words.
    on_members: Vec<(usize, bool, String)>,
    /// What parts a class's name into the packages it stands in (`a.b.C`):
    /// `.`, or `set separator ::`; none after `set separator none`.
    separator: Option<String>,
    /// A class (or object) diagram, whose names part so; a description
    /// diagram's do not ([`described`]).
    classes: bool,
    /// The diagram has a line only a class diagram has ([`class_only`]):
    /// PlantUML reads it as one, whatever else it holds.
    class_only: bool,
    /// The circles of `()` on lines made so far ([`Parser::add_relation`]).
    circles: HashSet<String>,
    /// The boxes declared by a name and a stereotype alone (`User <<
    /// Human >>`): actors in a description diagram, as PlantUML makes
    /// them.
    bare_named: Vec<String>,
    notes_made: usize,
    /// The boxes without a name made so far (`cloud {`).
    unnamed: usize,

    /// The last `left to right direction` or `top to bottom direction`,
    /// which holds for the whole diagram, inside packages too, as in
    /// PlantUML.
    direction: Option<Direction>,
    /// `together { … }` blocks open: the boxes declared right in each,
    /// with its line and how many packages were open around it.
    together: Vec<(Vec<RawName>, usize, usize)>,
    /// `hide`, `show`, `remove` and `restore`, laid on the boxes once all
    /// are known.
    hides: Vec<super::hide::Directive>,
    /// Each `$tag` a declaration carries, by its box's path: a name may
    /// stand in two packages.
    tags: Vec<(Vec<usize>, String)>,
    /// Each element name declared or used in the diagram, in source order.
    mentions: Vec<crate::Mention>,
}

impl Default for Parser {
    fn default() -> Self {
        Self {
            // `title : x` is a member of a class named `title`.
            frame: Frame {
                colons: crate::common::Colons::Tight,
                ..Frame::styled(super::skin::STYLE)
            },
            root: Group::default(),
            open: Vec::new(),
            members: None,
            slot: Slot::Attribute,
            last: None,
            recent: Recent::Nothing,
            named: HashSet::new(),
            pending: Vec::new(),
            raw_notes: Vec::new(),
            on_members: Vec::new(),
            separator: Some(".".to_owned()),
            classes: true,
            class_only: false,
            circles: HashSet::new(),
            bare_named: Vec::new(),
            notes_made: 0,
            unnamed: 0,

            direction: None,
            together: Vec::new(),
            hides: Vec::new(),
            tags: Vec::new(),
            mentions: Vec::new(),
        }
    }
}

impl Parser {
    fn finish(mut self) -> Result<Diagram, Declined> {
        if let Some((_, line)) = self.members {
            return Err(Declined::at(line, "a declaration has no `}`"));
        }
        if let Some((_, line)) = self.open.last() {
            return Err(Declined::at(*line, "a package has no `}`"));
        }
        if let Some((_, line, _)) = self.together.last() {
            return Err(Declined::at(*line, "`together` has no `}`"));
        }
        let pending = std::mem::take(&mut self.pending);
        // `(A, B)` is an association class's pair where both name boxes
        // of the diagram, declared or at the end of a line.
        let named: HashSet<&str> = pending
            .iter()
            .flat_map(|item| [&item.from, &item.to])
            .filter(|raw| raw.pair().is_none())
            .map(|raw| raw.key.as_str())
            .collect();
        let known = |name: &str| named.contains(name) || self.find(name).is_some();
        let pairs: Vec<[bool; 2]> = pending
            .iter()
            .map(|item| {
                [&item.from, &item.to]
                    .map(|raw| raw.pair().is_some_and(|(a, b)| known(a) && known(b)))
            })
            .collect();
        let mut resolved = Vec::with_capacity(pending.len());
        let mut associations = Vec::new();
        for (item, pair) in pending.into_iter().zip(pairs) {
            let place = self.place_of(&item.home);
            for (at, raw) in [&item.from, &item.to].into_iter().enumerate() {
                if let Some((a, b)) = raw.pair() {
                    if pair[at] {
                        self.mentions
                            .push(crate::Mention::used(a, item.line).within(&place));
                        self.mentions
                            .push(crate::Mention::used(b, item.line).within(&place));
                    } else if !raw.key.starts_with(UNNAMED) {
                        self.mentions
                            .push(crate::Mention::used(&raw.key, item.line).within(&place));
                    }
                }
            }
            match pair {
                [false, false] => {
                    let mut ends = Vec::with_capacity(2);
                    for (at, raw) in [&item.from, &item.to].into_iter().enumerate() {
                        ends.push(match &item.found[at] {
                            Some(path) => {
                                self.upgrade(path, raw, item.line)?;
                                path.clone()
                            }
                            None => self.ensure(raw, &item.home, item.line, item.strict[at])?,
                        });
                    }
                    let to = ends.pop().expect("two ends");
                    let from = ends.pop().expect("two ends");
                    resolved.push((from, to, item));
                }
                [true, true] => {
                    return Err(Declined::at(
                        item.line,
                        "a line between two association classes is not supported yet",
                    ));
                }
                [pair_first, _] => {
                    let (pair, class) = if pair_first {
                        (&item.from, &item.to)
                    } else {
                        (&item.to, &item.from)
                    };
                    let class = self.ensure(class, &item.home, item.line, false)?;
                    let (a, b) = pair.pair().expect("a pair");
                    associations.push(Association {
                        pair: (a.to_owned(), b.to_owned()),
                        class,
                        pair_first,
                        item,
                    });
                }
            }
        }
        for (from, to, item) in resolved {
            self.place_link(from, to, &item)?;
        }
        for association in associations {
            self.associate(association)?;
        }
        unanchored(&mut self.root);
        self.place_notes()?;
        if !self.classes {
            // A name and a stereotype alone declare an actor there.
            for key in std::mem::take(&mut self.bare_named) {
                if let Some(path) = self.find_by(&key, Lookup::Key) {
                    let node = self.node_mut(&path);
                    if node.shape == Shape::Class && !node.composite && node.members.is_empty() {
                        node.shape = Shape::Actor;
                        node.spot = None;
                    }
                }
            }
            // Beside a use case or an actor an actor, as PlantUML makes
            // one; else an interface.
            fn acting(group: &Group) -> bool {
                group.nodes.iter().any(|node| {
                    matches!(node.shape, Shape::UseCase | Shape::Actor) || acting(&node.children)
                })
            }
            let shape = if acting(&self.root) {
                Shape::Actor
            } else {
                Shape::Lollipop
            };
            implied(&mut self.root, shape);
        }
        lollipops(&mut self.root, self.classes);
        if !self.classes {
            entities(&mut self.root)?;
        }
        keep_spots(&mut self.root, self.classes);
        let separator = self.separator.clone().filter(|_| self.classes);
        super::hide::apply(
            &mut self.root,
            &self.hides,
            &self.tags,
            separator.as_deref(),
        )?;
        self.resolve_members();
        if self.frame.flat_packages
            && let Some(sep) = &separator
        {
            flatten(&mut self.root, sep);
        }
        if let Some(direction) = self.direction {
            run_all(&mut self.root, direction);
        }
        // A style for one kind of diagram reaches that kind alone, as
        // PlantUML tells them: a description diagram holds an element of
        // one that is no container; what holds only containers (`node N
        // { }`) is a class diagram.
        let described = !self.classes && leaf_described(&self.root);
        self.frame.skinparams.retain(|p| {
            // Around it, or the selector it stands in itself.
            let Some(diagram) = p.declared.as_ref().and_then(|d| {
                d.diagram.clone().or_else(|| {
                    Some(d.selector.to_ascii_lowercase()).filter(|s| s.ends_with("diagram"))
                })
            }) else {
                return true;
            };
            match diagram.as_str() {
                "classdiagram" => !described,
                "componentdiagram" => described,
                // An object diagram's reaches objects and data alone; data
                // takes what it gives a rectangle (`Skin`).
                "objectdiagram" => {
                    let key = p.key.to_ascii_lowercase();
                    ["object", "json", "map", "rectangle"]
                        .iter()
                        .any(|kind| key.starts_with(kind))
                }
                _ => true,
            }
        });
        Ok(Diagram {
            root: self.root,
            more_pages: Vec::new(),
            frame: self.frame,
            mermaid: false,
            names: self.mentions,
            page_names: Vec::new(),
        })
    }

    pub(super) fn place(&self) -> Vec<(String, usize)> {
        self.open
            .iter()
            .filter_map(|(path, _)| {
                let key = &self.node(path).key;
                (!key.starts_with(UNNAMED)).then(|| (key.clone(), 0))
            })
            .collect()
    }

    pub(super) fn place_of(&self, home: &[usize]) -> Vec<(String, usize)> {
        let mut out = Vec::with_capacity(home.len());
        let mut group = &self.root;
        for &index in home {
            let node = &group.nodes[index];
            if !node.key.starts_with(UNNAMED) {
                out.push((node.key.clone(), 0));
            }
            group = &node.children;
        }
        out
    }

    fn here(&self) -> Vec<usize> {
        self.open
            .last()
            .map(|(path, _)| path.clone())
            .unwrap_or_default()
    }

    fn container(&self, path: &[usize]) -> &Group {
        let mut group = &self.root;
        for &index in path {
            group = &group.nodes[index].children;
        }
        group
    }

    fn container_mut(&mut self, path: &[usize]) -> &mut Group {
        let mut group = &mut self.root;
        for &index in path {
            group = &mut group.nodes[index].children;
        }
        group
    }

    fn node_mut(&mut self, path: &[usize]) -> &mut Element {
        let (last, home) = path.split_last().expect("an element has a path");
        &mut self.container_mut(home).nodes[*last]
    }

    fn node(&self, path: &[usize]) -> &Element {
        let (last, home) = path.split_last().expect("an element has a path");
        &self.container(home).nodes[*last]
    }

    fn line(&mut self, lines: &[Line], at: usize) -> Result<usize, Declined> {
        let Line {
            no,
            text,
            at: start,
            ..
        } = lines[at];
        if self.members.is_some() {
            return self.member_line(text, no, at);
        }
        // What the keys of boxes and notes without a name start with.
        if text.contains(UNNAMED) {
            return Err(Declined::at(
                no,
                "a control character (U+0001) in a line is not supported",
            ));
        }
        if squeezed_eq(text, "lefttorightdirection") {
            self.direction = Some(Direction::Right);
            return Ok(at + 1);
        }
        if squeezed_eq(text, "toptobottomdirection") {
            self.direction = Some(Direction::Down);
            return Ok(at + 1);
        }
        if squeezed_eq(text, "allowmixing") || squeezed_eq(text, "allow_mixing") {
            return Ok(at + 1);
        }
        // `page 2x2`: PlantUML cuts its PNG into so many pages and draws
        // its SVG whole, as Omaspec draws it; no page, or more than it
        // counts, it refuses.
        match pages(text) {
            Some(true) => return Ok(at + 1),
            Some(false) => {
                return Err(Declined::refused(
                    no,
                    "PlantUML counts pages from 1 to 2147483647",
                ));
            }
            None => {}
        }
        // `set separator ::`, `set namespaceSeparator none`; a class named
        // `Set` is no such line.
        if let Some(value) = keyword(text, "set").and_then(|rest| {
            keyword(rest, "separator").or_else(|| keyword(rest, "namespaceSeparator"))
        }) {
            self.separator = match value.trim() {
                "" => return Err(Declined::at(no, "a separator is missing")),
                none if none.eq_ignore_ascii_case("none") => None,
                sep => Some(sep.to_owned()),
            };
            return Ok(at + 1);
        }
        // The boxes of `together` stand in one rank, side by side in the
        // order written: each held after the one before it, as a hidden
        // line across the flow holds it (docs/adr/0021).
        if squeezed_eq(text, "together{") {
            if self.together.len() >= MAX_DEPTH {
                return Err(Declined::at(no, "`together` nests too deep"));
            }
            self.together.push((Vec::new(), no, self.open.len()));
            return Ok(at + 1);
        }
        if text == "}" {
            if self
                .together
                .last()
                .is_some_and(|(_, _, depth)| *depth == self.open.len())
            {
                let (members, line, _) = self.together.pop().expect("a together block");
                let home = self.here();
                for pair in members.windows(2) {
                    self.pending.push(Pending {
                        qualifiers: [None, None],
                        own: None,
                        members: [None, None],
                        style: Default::default(),
                        from: pair[0].clone_name(),
                        to: pair[1].clone_name(),
                        from_card: None,
                        to_card: None,
                        from_head: Head::None,
                        to_head: Head::None,
                        dash: Dash::Solid,
                        bold: false,
                        hidden: true,
                        toward: Some(ACROSS),
                        color: None,
                        label: None,
                        line,
                        home: home.clone(),
                        strict: [false, false],
                        found: [None, None],
                        note: None,
                    });
                }
                return Ok(at + 1);
            }
            self.close(no)?;
            return Ok(at + 1);
        }
        if text == "{" {
            self.open_last(no)?;
            return Ok(at + 1);
        }
        if squeezed_eq(text, "endnote") || squeezed_eq(text, "endrnote") {
            return Err(Declined::at(no, "there is no note for this end line"));
        }
        if let Some(verb) = super::hide::verb(text)
            && !names_an_end(text, verb)
            && let Some(directive) = super::hide::directive(text, no)?
        {
            self.hides.push(directive.written_in(self.here()));
            return Ok(at + 1);
        }
        if let Some(opening) = described::opening(text) {
            return self.described(lines, at, opening);
        }
        if let Some(rest) = crate::common::keyword(text, "json") {
            return self.json(lines, at, rest);
        }
        if let Some(word) = rejected(text) {
            let why = match word {
                "map" => "a `map` (a table of keys and values) is not drawn here yet".to_owned(),
                "json" => {
                    "a `json` element (JSON data in the diagram) is not drawn here yet".to_owned()
                }
                "together" => "`together` is not supported yet".to_owned(),
                _ => format!("`{word}` is not supported yet"),
            };
            return Err(Declined::at(no, why));
        }
        if is_note_header(text) {
            return self.note(lines, at);
        }
        // After a class's visibility too (`-class C $tag`).
        let (untagged, tags) = match leading_shape(signed_kind(text).unwrap_or(text)) {
            // A name may start with `$` (`class $C1`), as PlantUML reads
            // it: the tags follow it.
            Some((_, _, rest)) if text.contains('$') => {
                let named = match rest.starts_with('$') {
                    true => rest.find(char::is_whitespace).unwrap_or(rest.len()),
                    false => 0,
                };
                let head = &text[..text.len() - rest.len() + named];
                // PlantUML refuses an alias of a name of `$` unquoted, and
                // a tag after a color (outside `<<…>>`).
                let after = rest[named..].trim_start();
                let aliased = named > 0 && keyword(after, "as").is_some();
                let mut colored = false;
                let mut stereo_depth = 0usize;
                let tag_after_color = after.split_whitespace().any(|word| {
                    let opens = word.matches("<<").count();
                    let closes = word.matches(">>").count();
                    let in_stereo = stereo_depth > 0 || opens > 0;
                    stereo_depth = (stereo_depth + opens).saturating_sub(closes);
                    if in_stereo {
                        return false;
                    }
                    colored |= word.starts_with('#');
                    colored && word.starts_with('$') && !word.starts_with("$:")
                });
                if aliased || tag_after_color {
                    return Err(Declined::refused(
                        no,
                        format!("`{}` is no declaration PlantUML reads", snippet(text)),
                    ));
                }
                let (kept, tags) = super::hide::take_tags(&rest[named..]);
                let kept = kept.trim();
                let line = match kept.is_empty() {
                    true => head.to_owned(),
                    false if named == 0 => format!("{head}{kept}"),
                    false => format!("{head} {kept}"),
                };
                (line, tags)
            }
            _ => (String::new(), Vec::new()),
        };
        let declared = if tags.is_empty() { text } else { &untagged };
        // `-class "Private" {`: a class with its visibility, its mark
        // before its name.
        let (visibility, declared) = match signed_kind(declared) {
            Some(rest) => (declared.chars().next(), rest),
            None => (None, declared),
        };
        if let Some(mut decl) = declaration(declared, no)? {
            decl.visibility = visibility;
            self.declare(decl)?;
            if let Some(path) = &self.last {
                self.tags
                    .extend(tags.into_iter().map(|tag| (path.clone(), tag)));
            }
            return Ok(at + 1);
        }
        if find_arrow(text).is_some() {
            self.add_relation(relation(text, no, start, self.classes)?, no)?;
            return Ok(at + 1);
        }
        if let Some((name, member)) = field_line(text, no)? {
            self.add_field(name, member, no)?;
            return Ok(at + 1);
        }
        if let Some(decl) = bare(text, no)? {
            let plain = !decl.stereotypes.is_empty()
                && decl.shape == Shape::Class
                && !text.trim_start().starts_with(['(', '[', ':']);
            let key = decl.key.clone();
            self.declare(decl)?;
            if plain {
                self.bare_named.push(key);
            }
            return Ok(at + 1);
        }
        Err(Declined::at(
            no,
            format!("`{}` is not supported yet", snippet(text)),
        ))
    }

    fn member_line(&mut self, text: &str, no: usize, at: usize) -> Result<usize, Declined> {
        if text == "}" {
            self.members = None;
            return Ok(at + 1);
        }
        if opens_declaration(text) {
            return Err(Declined::at(
                no,
                "a nested declaration is not supported yet",
            ));
        }
        let path = self.members.as_ref().expect("members").0.clone();
        if let Some(member) = member_from(text, no, &mut self.slot)? {
            self.node_mut(&path).members.push(member);
        }
        Ok(at + 1)
    }
}

impl RawName {
    fn clone_name(&self) -> Self {
        Self {
            key: self.key.clone(),
            label: self.label.clone(),
            shape: self.shape,
            quoted: self.quoted,
            business: self.business,
        }
    }
}

fn rejected(text: &str) -> Option<&'static str> {
    [
        "together", "sprite", "skin", "style", "url", "link", "map", "json",
    ]
    .into_iter()
    .find(|word| keyword(text, word).is_some() && !names_an_end(text, word))
}

/// Whether `text` starts with a line from something called `word`:
/// `Node --> Node : parent` is a line from a class called Node, not a
/// node called `-->`.
fn names_an_end(text: &str, word: &str) -> bool {
    find_arrow(text).is_some_and(|(arrow, _)| text[..arrow].trim().len() == word.len())
}
