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
mod described;
mod detect;
mod member;
#[cfg(test)]
mod tests;

use arrow::*;
use association::Association;

use decl::*;
pub(super) use detect::is_described as described;
pub use detect::is_structure;
use detect::*;
pub(crate) use member::SIGNED_KINDS;
pub(super) use member::member_is;
use member::*;

/// A box with a qualifier on one of its lines meets all its lines at its
/// sides, none at a member's row, as PlantUML lays them.
fn unanchored(root: &mut Group) {
    fn qualified(group: &Group, path: &mut Vec<usize>, out: &mut HashSet<Vec<usize>>) {
        let mut mark = |ends: [&[usize]; 2], link: &Link| {
            for (end, at) in ends.into_iter().enumerate() {
                if link.qualifiers[end].is_some() {
                    let mut box_path = path.clone();
                    box_path.extend_from_slice(at);
                    out.insert(box_path);
                }
            }
        };
        for edge in &group.edges {
            mark([&[edge.from], &[edge.to]], edge);
        }
        for crossing in &group.crossings {
            mark([&crossing.from, &crossing.to], &crossing.arrow);
        }
        for (index, node) in group.nodes.iter().enumerate() {
            path.push(index);
            qualified(&node.children, path, out);
            path.pop();
        }
    }
    fn clear(group: &mut Group, path: &mut Vec<usize>, boxes: &HashSet<Vec<usize>>) {
        let at = |path: &[usize], end: &[usize]| {
            let mut box_path = path.to_vec();
            box_path.extend_from_slice(end);
            boxes.contains(&box_path)
        };
        for edge in &mut group.edges {
            for (end, index) in [edge.from, edge.to].into_iter().enumerate() {
                if at(path, &[index]) {
                    edge.members[end] = None;
                }
            }
        }
        for crossing in &mut group.crossings {
            let ends = [crossing.from.clone(), crossing.to.clone()];
            for (end, within) in ends.iter().enumerate() {
                if at(path, within) {
                    crossing.arrow.members[end] = None;
                }
            }
        }
        for (index, node) in group.nodes.iter_mut().enumerate() {
            path.push(index);
            clear(&mut node.children, path, boxes);
            path.pop();
        }
    }
    let mut boxes = HashSet::new();
    qualified(root, &mut Vec::new(), &mut boxes);
    if !boxes.is_empty() {
        clear(root, &mut Vec::new(), &boxes);
    }
}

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

/// Under `!pragma useIntermediatePackages false`: each package made for a
/// name's parts that holds nothing but one package is that package, their
/// names joined (`a.b`), as PlantUML makes them; the lines that run
/// through it keep their ends.
/// Only the classes of a class diagram (or of one under `allowmixing`)
/// have a circle before their name, as PlantUML draws them: not an
/// interface drawn as a lollipop, nor anything of a description diagram.
fn keep_spots(group: &mut Group, classes: bool) {
    for node in &mut group.nodes {
        if !classes || SpotKind::of_shape(node.shape).is_none() {
            node.spot = None;
        }
        keep_spots(&mut node.children, classes);
    }
}

fn flatten(root: &mut Group, sep: &str) {
    // The first such package, by its path.
    fn chain(group: &Group, path: &mut Vec<usize>) -> Option<Vec<usize>> {
        for (index, node) in group.nodes.iter().enumerate() {
            path.push(index);
            let inner = &node.children;
            let only = inner.nodes.len() == 1
                && inner.nodes[0].composite
                && inner.nodes[0].shape == Shape::Package
                && inner.edges.is_empty()
                && inner.crossings.is_empty()
                && inner.notes.is_empty();
            if !node.explicit && node.composite && node.shape == Shape::Package && only {
                return Some(path.clone());
            }
            if let Some(found) = chain(&node.children, path) {
                return Some(found);
            }
            path.pop();
        }
        None
    }
    // The ends of the lines kept above `at` that run through it.
    fn mend(group: &mut Group, above: usize, at: &[usize]) {
        for crossing in &mut group.crossings {
            for end in [&mut crossing.from, &mut crossing.to] {
                let through = at.len() - above;
                if end.len() > through && end[..through] == at[above..] {
                    end.remove(through);
                }
            }
        }
    }
    while let Some(at) = chain(root, &mut Vec::new()) {
        // Every group from the top down to the one holding the package.
        let mut group = &mut *root;
        for depth in 0..at.len() - 1 {
            mend(group, depth, &at);
            group = &mut group.nodes[at[depth]].children;
        }
        mend(group, at.len() - 1, &at);
        let index = at[at.len() - 1];
        let outer = &mut group.nodes[index];
        let mut inner = outer.children.nodes.pop().expect("one package");
        inner.label.value = format!("{}{sep}{}", outer.label.value, inner.label.value);
        group.nodes[index] = inner;
    }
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
        })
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

    fn declare(&mut self, mut decl: Decl) -> Result<(), Declined> {
        // `cloud {`: a box of no name holds others in a description
        // diagram, each such box another; no line names it.
        if decl.key.is_empty() {
            if self.classes {
                return Err(Declined::at(
                    decl.line,
                    "a package without a name in a class diagram is not supported yet",
                ));
            }
            self.unnamed += 1;
            decl.key = format!("{UNNAMED}{}", self.unnamed);
        }
        // `#header:`: a class's name band. On another box PlantUML errors in
        // a class diagram (`No such color`, under `allowmixing`) and
        // ignores it in a description diagram.
        let classy = matches!(
            decl.shape,
            Shape::Class
                | Shape::Abstract
                | Shape::Interface
                | Shape::Enum
                | Shape::Entity
                | Shape::Annotation
                | Shape::Object
                | Shape::Package
                | Shape::Folder
                | Shape::Lollipop
                | Shape::Diamond
                | Shape::Point
        );
        if decl.more.header.is_some() && !classy {
            if self.classes {
                return Err(Declined::at(
                    decl.line,
                    "`header:` on this kind of box is not supported yet",
                ));
            }
            decl.more.header = None;
        }
        // An association's diamond is a class diagram's, and takes no
        // color: PlantUML draws it in its own style only.
        if decl.shape == Shape::Diamond {
            if !self.classes {
                return Err(Declined::refused(
                    decl.line,
                    "a diamond is a class diagram's (`allowmixing` to mix them)",
                ));
            }
            decl.fill = None;
            decl.line_color = None;
            decl.more = More::default();
        }
        // `<> D` where a `D` stands anywhere, or a line named one:
        // PlantUML refuses it.
        // A `D` by its key: a label or a note's words are no box of it.
        if decl.global
            && (self.find_by(&decl.key, Lookup::Key).is_some()
                || self
                    .pending
                    .iter()
                    .any(|item| item.from.key == decl.key || item.to.key == decl.key))
        {
            return Err(Declined::refused(
                decl.line,
                format!("`{}` exists already", decl.key),
            ));
        }
        // A circle or a diamond of a name a line before it named:
        // PlantUML refuses it ([`Self::merge`] where the line made it); a
        // line of another package names another, where names belong to
        // their packages.
        let (namespaced, here) = (self.namespaced(), self.here());
        let named = |raw: &RawName, home: &[usize]| {
            raw.key == decl.key && (!namespaced || home == here.as_slice())
        };
        if matches!(decl.shape, Shape::Diamond | Shape::Lollipop)
            && self
                .pending
                .iter()
                .any(|item| named(&item.from, &item.home) || named(&item.to, &item.home))
        {
            return Err(Declined::refused(
                decl.line,
                format!("`{}` is named by a line already", decl.key),
            ));
        }
        let here = self.here();
        let path =
            if let Some((home, last)) = self.qualified(&decl.key, decl.shape, &here, decl.line)? {
                // `class a.b.C`: in the packages its name gives, called by
                // its last part.
                decl.label = short_label(&decl.label, &decl.key, &last);
                match self.child(&home, &decl.key, &last) {
                    Some(path) => {
                        self.merge(&path, &decl)?;
                        path
                    }
                    None => {
                        let label = decl.label.clone();
                        self.insert_at(&decl, &home, &label)?
                    }
                }
            } else if let Some(path) = if self.namespaced()
                && (SpotKind::of_shape(decl.shape).is_some()
                    || decl.open == Open::Group
                    || matches!(
                        decl.shape,
                        Shape::Package | Shape::Lollipop | Shape::Diamond
                    )) {
                // A class and its kin, a circle and a diamond, and a
                // package or any box that holds others, belong to the
                // package they are declared in.
                self.find_near(&decl.key, Lookup::Declared, &here)
            } else {
                self.find_by(&decl.key, Lookup::Declared)
            } {
                self.merge(&path, &decl)?;
                path
            } else {
                self.insert(&decl)?
            };
        match decl.open {
            Open::Members => {
                if self.open.len() + 1 > MAX_DEPTH {
                    return Err(Declined::at(decl.line, "declarations nest too deep"));
                }
                self.members = Some((path.clone(), decl.line));
                self.slot = Slot::Attribute;
            }
            Open::Group => {
                if self.open.len() >= MAX_DEPTH {
                    return Err(Declined::at(decl.line, "packages nest too deep"));
                }
                self.node_mut(&path).composite = true;
                self.open.push((path.clone(), decl.line));
            }
            Open::None => {}
        }
        // A box declared right in `together` joins its rank.
        let depth = self.open.len() - usize::from(decl.open == Open::Group);
        if let Some((members, _, at)) = self.together.last_mut()
            && *at == depth
            && !members.iter().any(|m| m.key == decl.key)
        {
            members.push(RawName {
                key: decl.key.clone(),
                label: decl.label.clone(),
                shape: None,
                quoted: false,
                business: false,
            });
        }
        let home = self.here();
        for parent in &decl.parents {
            // Where names belong to their packages, a parent is made in
            // the declaration's package as it is read, as PlantUML makes
            // it; a later line finds it.
            let found = if self.near(parent.raw.shape) && parent.raw.pair().is_none() {
                let made = match self.find_near(&parent.raw.key, Lookup::Key, &home) {
                    Some(at) => at,
                    None => self.ensure(&parent.raw, &home, decl.line, true)?,
                };
                [Some(made), Some(path.clone())]
            } else {
                [None, None]
            };
            self.pending.push(Pending {
                qualifiers: [None, None],
                own: None,
                members: [None, None],
                style: Default::default(),
                from: parent.raw.clone_name(),
                to: RawName {
                    key: decl.key.clone(),
                    label: decl.label.clone(),
                    shape: None,
                    quoted: false,
                    business: false,
                },
                from_card: None,
                to_card: None,
                from_head: Head::Triangle,
                to_head: Head::None,
                dash: parent.dash,
                bold: false,
                hidden: false,
                toward: None,
                color: None,
                label: None,
                line: decl.line,
                home: home.clone(),
                strict: [true, false],
                found,
                note: None,
            });
        }
        let key = self.node(&path).key.clone();
        self.named.insert(key.clone());
        self.recent = Recent::Element(key, Some(path.clone()));
        self.last = Some(path);
        Ok(())
    }

    /// A name first named by a line or a member line is made then, as
    /// PlantUML makes it: a note without `of` after it is on it, and on an
    /// association's point after its pair.
    fn named_by_line(&mut self, raw: &RawName, at: Option<&Vec<usize>>) {
        if raw.pair().is_some() {
            self.recent = Recent::Point;
        } else if self.named.insert(raw.key.clone()) {
            self.recent = Recent::Element(raw.key.clone(), at.cloned());
        }
    }

    /// `json name { … }`: data among the boxes, its value from the opening
    /// brace to the one that closes it, which the drawer draws as a table
    /// under its name, as PlantUML draws it.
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
        // Words of letters, digits and `_`, parted by dots (`a.b`), into
        // packages as PlantUML parts them; or a name of no dot, whole
        // (`J-K`, `$J`, `a::b`), as it takes one. Not what PlantUML errors
        // on (`J<T>`, `<<J>>`), nor a dot it might part otherwise (`.J`).
        let worded = name
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '_'))
            || (!name.contains(['.', '<', '>', '{', '}', '[', ']']) && !name.starts_with('#'));
        // Nor a name under a box that holds nothing (`json J.K` after
        // `class J`).
        let under_a_box = name.split_once('.').is_some_and(|(first, _)| {
            self.find_by(first, Lookup::Key)
                .is_some_and(|path| !self.node(&path).composite)
        });
        // A name the separator set parts into packages (`a::b` under
        // `set separator ::`), as PlantUML parts it: left to it.
        let parted = self
            .separator
            .as_deref()
            .is_some_and(|sep| sep != "." && name.contains(sep));
        if !worded || under_a_box || parted {
            return Err(Declined::at(
                no,
                format!("`{name}` as the name of a `json` element is not supported yet"),
            ));
        }
        let named = self
            .pending
            .iter()
            .any(|item| item.from.key == name || item.to.key == name);
        if self.find_by(name, Lookup::Key).is_some() || named {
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
            // Its last `}` stands alone on its line, as PlantUML ends it.
            if depth == 0 && line.text.trim() != "}" {
                return Err(Declined::at(
                    line.no,
                    "a `json` element that does not end with `}` alone on its line is not supported yet",
                ));
            }
            value.push('\n');
            value.push_str(line.text);
            next += 1;
        }
        // Declared as a class is, so a dotted name parts into its packages
        // in a class diagram, as PlantUML parts it; then a box of data.
        let before = self.root.counts().0;
        self.declare(Decl {
            key: name.to_owned(),
            // Its name as written: a `~` is no escape there.
            label: name.replace('~', "~~"),
            shape: Shape::Class,
            stereotypes: Vec::new(),
            spot: None,
            spotted: false,
            fill: None,
            line_color: None,
            more: More::default(),
            open: Open::None,
            parents: Vec::new(),
            link: None,
            visibility: None,
            global: false,
            business: false,
            line: no,
        })?;
        // A box that stood already took the declaration (a class of that
        // label, where names are the diagram's): PlantUML draws the two.
        if self.root.counts().0 == before {
            return Err(Declined::at(no, format!("`{name}` is declared already")));
        }
        if let Some(path) = self.last.clone() {
            let node = self.node_mut(&path);
            node.shape = Shape::Rectangle;
            node.spot = None;
            node.data = Some(value);
        }
        Ok(next)
    }

    fn merge(&mut self, path: &[usize], decl: &Decl) -> Result<(), Declined> {
        let node = self.node_mut(path);
        // Declared again, a box with words in brackets shows its name in
        // PlantUML: left to it.
        if node.described {
            return Err(Declined::at(
                decl.line,
                format!(
                    "`{}` declared again after its words in brackets is not supported yet",
                    decl.key
                ),
            ));
        }
        // The last declaration says the class's mark, or that it has
        // none (`class Alpha` after `-class Alpha`), as PlantUML reads it.
        node.visibility = decl.visibility;
        // A circle or a diamond of a name a line made: PlantUML refuses
        // it.
        if !node.explicit && matches!(decl.shape, Shape::Diamond | Shape::Lollipop) {
            return Err(Declined::refused(
                decl.line,
                format!("`{}` is already a {}", decl.key, shape_word(node.shape)),
            ));
        }
        // `class a` beside the package `a.B` made: PlantUML refuses it too.
        if !node.explicit
            && node.composite
            && node.shape == Shape::Package
            && decl.shape != Shape::Package
        {
            return Err(Declined::at(
                decl.line,
                format!("`{}` is a package already", decl.key),
            ));
        }
        if node.explicit && node.shape != decl.shape && !compatible(node.shape, decl.shape) {
            return Err(Declined::at(
                decl.line,
                format!("`{}` is already a {}", decl.key, shape_word(node.shape)),
            ));
        }
        // `()` is a component diagram's: the interface is its circle.
        if !node.explicit || matches!(decl.shape, Shape::Abstract | Shape::Lollipop) {
            node.shape = decl.shape;
        }
        node.business |= decl.business;
        node.explicit = true;
        if decl.label != decl.key || node.label.value == node.key {
            node.label = text_at(&decl.label, decl.line);
        }
        for stereotype in &decl.stereotypes {
            node.stereotypes.push(text_at(stereotype, decl.line));
        }
        // A box declared again keeps the circle a stereotype wrote it,
        // as another kind too, until a stereotype is written again, and
        // its kind's while its kind stays, as in PlantUML.
        let wanted = decl
            .spot
            .clone()
            .or_else(|| SpotKind::of_shape(node.shape).map(Spot::of));
        let keeps = !decl.spotted
            && decl.stereotypes.is_empty()
            && node.spot.as_ref().is_some_and(|have| {
                have.own || wanted.as_ref().is_some_and(|want| have.kind == want.kind)
            });
        if !keeps {
            node.spot = wanted;
        }
        if let Some(fill) = &decl.fill {
            node.fill = Some(fill.clone());
        }
        if let Some(color) = &decl.line_color {
            node.line_color = Some(color.clone());
        }
        decl.more.lay(node);
        if decl.link.is_some() {
            node.link.clone_from(&decl.link);
        }
        Ok(())
    }

    fn insert(&mut self, decl: &Decl) -> Result<Vec<usize>, Declined> {
        let here = self.here();
        self.insert_at(decl, &here, &decl.label)
    }

    /// The packages a name written with the separator (`a.b.C`) stands
    /// in, from `home`, made where they are missing, and the name's last
    /// part; `None` where the name has no separator, or is no class's,
    /// object's or package's, which are the ones PlantUML parts.
    fn qualified(
        &mut self,
        key: &str,
        shape: Shape,
        home: &[usize],
        line: usize,
    ) -> Result<Option<(Vec<usize>, String)>, Declined> {
        let Some(sep) = self.separator.clone().filter(|_| self.classes) else {
            return Ok(None);
        };
        let parted = matches!(
            shape,
            Shape::Class
                | Shape::Abstract
                | Shape::Interface
                | Shape::Enum
                | Shape::Entity
                | Shape::Annotation
                | Shape::Object
                | Shape::Package
        ) || (shape == Shape::Lollipop && key.contains("()"));
        // `.Base` names a box at the top, `.a.B` one in the top's `a`.
        let (key, from_top) = match key.strip_prefix(sep.as_str()) {
            Some(rest) => (rest, true),
            None => (key, false),
        };
        let parts: Vec<&str> = key.split(sep.as_str()).collect();
        if !parted || parts.iter().any(|part| part.trim().is_empty()) {
            return Ok(None);
        }
        if parts.len() < 2 {
            return Ok(from_top.then(|| (Vec::new(), parts[0].to_owned())));
        }
        let (packages, last) = parts.split_at(parts.len() - 1);
        let packages: Vec<String> = packages.iter().map(|p| (*p).to_owned()).collect();
        // From the top where its first package stands there (`net.dummy.P`
        // inside `namespace net.foo`), else from where it is written.
        let at_top = from_top
            || self.root.nodes.iter().any(|node| {
                node.composite && (node.key == packages[0] || node.label.value == packages[0])
            });
        let mut path = if at_top { Vec::new() } else { home.to_vec() };
        let mut prefix = String::new();
        for part in packages {
            prefix = if prefix.is_empty() {
                part.clone()
            } else {
                format!("{prefix}{sep}{part}")
            };
            let found = self.container(&path).nodes.iter().position(|node| {
                node.composite && (node.key == prefix || node.label.value == part)
            });
            let index = match found {
                Some(index) => index,
                None => {
                    if path.len() >= MAX_DEPTH {
                        return Err(Declined::at(line, "packages nest too deep"));
                    }
                    let index = self.container(&path).nodes.len();
                    self.container_mut(&path).nodes.push(Element {
                        key: prefix.clone(),
                        label: text_at(&part, line),
                        stereotypes: Vec::new(),
                        members: Vec::new(),
                        shape: Shape::Package,
                        fill: None,
                        line_color: None,
                        thickness: None,
                        text_color: None,
                        border_dash: None,
                        header: None,
                        data: None,
                        described: false,
                        visibility: None,
                        hidden_stereotypes: Vec::new(),
                        business: false,
                        explicit: false,
                        composite: true,
                        children: Group::default(),
                        link: None,
                        hidden: false,
                        spot: None,
                        line,
                    });
                    index
                }
            };
            path.push(index);
        }
        Ok(Some((path, last[0].to_owned())))
    }

    /// The box a whole name (`a.b.C`) names through the packages it
    /// stands in, by their labels from the top; none is made.
    fn through_packages(&self, name: &str) -> Option<Vec<usize>> {
        self.through_from(&[], name)
    }

    /// The box a whole name (`a.b.C`) names through the packages from the
    /// one at `home`: each part a package there by its name, the last the
    /// box.
    fn through_from(&self, home: &[usize], name: &str) -> Option<Vec<usize>> {
        let sep = self.separator.as_deref().filter(|_| self.classes)?;
        let parts: Vec<&str> = name.split(sep).collect();
        if parts.len() < 2 {
            return None;
        }
        let mut path = home.to_vec();
        for (at, part) in parts.iter().enumerate() {
            let last = at + 1 == parts.len();
            let index = self.container(&path).nodes.iter().position(|node| {
                (last || node.composite) && (node.label.value == *part || node.key == *part)
            })?;
            path.push(index);
        }
        Some(path)
    }

    /// The element of the package at `home` a qualified name names: by
    /// that name, or by its last part.
    fn child(&self, home: &[usize], key: &str, label: &str) -> Option<Vec<usize>> {
        let index = self
            .container(home)
            .nodes
            .iter()
            .position(|node| node.key == key || node.key == label)?;
        let mut path = home.to_vec();
        path.push(index);
        Some(path)
    }

    fn insert_at(
        &mut self,
        decl: &Decl,
        here: &[usize],
        label: &str,
    ) -> Result<Vec<usize>, Declined> {
        let here = here.to_vec();
        let stereotypes: Vec<Text> = decl
            .stereotypes
            .iter()
            .map(|s| text_at(s, decl.line))
            .collect();
        let spot = decl
            .spot
            .clone()
            .or_else(|| SpotKind::of_shape(decl.shape).map(Spot::of));
        let index = self.container(&here).nodes.len();
        self.container_mut(&here).nodes.push(Element {
            key: decl.key.clone(),
            label: text_at(label, decl.line),
            stereotypes,
            members: Vec::new(),
            shape: decl.shape,
            fill: decl.fill.clone(),
            line_color: decl.line_color.clone(),
            thickness: decl.more.thickness,
            text_color: decl.more.text.clone(),
            border_dash: decl.more.dash,
            header: decl.more.header.clone(),
            data: None,
            described: false,
            explicit: true,
            composite: matches!(decl.open, Open::Group),
            children: Group::default(),
            link: decl.link.clone(),
            hidden: false,
            spot,
            visibility: decl.visibility,
            hidden_stereotypes: Vec::new(),
            business: decl.business,
            line: decl.line,
        });
        let mut path = here;
        path.push(index);
        Ok(path)
    }

    fn add_relation(&mut self, rel: RawRel, line: usize) -> Result<(), Declined> {
        let mut rel = rel;
        // PlantUML draws a dotted line (`~~`) in a description diagram
        // alone, and refuses one in a class diagram, or where a class is
        // declared.
        if rel.arrow.tilde && (self.classes || self.class_only) {
            return Err(Declined::at(
                line,
                "a line of tildes (`~~`) is a description diagram's",
            ));
        }
        if rel.arrow.loose && !self.classes {
            return Err(Declined::refused(
                line,
                "PlantUML reads a direction in short with no more of the arrow (`-r>`) in a class diagram alone",
            ));
        }
        // A qualifier is a class diagram's, and not beside a circle's end,
        // as PlantUML reads it.
        if rel.arrow.qualifiers.iter().any(Option::is_some) {
            if !self.classes {
                return Err(Declined::at(
                    line,
                    "PlantUML reads no qualifier on a line of a description diagram",
                ));
            }
            if [&rel.from, &rel.to]
                .iter()
                .any(|raw| raw.shape == Some(Shape::Lollipop))
            {
                return Err(Declined::at(
                    line,
                    "PlantUML reads no qualifier on a line to a circle",
                ));
            }
        }
        // `foo -() bar`, `bar ()- foo`: in a class diagram each such line
        // makes a circle of its own, named as written and kept under the
        // class at the line's other end, as PlantUML makes it: a class
        // `bar`, or another line's circle, is not it.
        if self.classes {
            let circles = [&rel.from, &rel.to].map(|raw| raw.shape == Some(Shape::Lollipop));
            if circles == [true, true] {
                return Err(Declined::at(
                    line,
                    "PlantUML draws no line from one `()` to another",
                ));
            }
            if let Some(at) = circles.iter().position(|&circle| circle) {
                let other = if at == 0 { &rel.to } else { &rel.from };
                // On a class known by then, by a line of its own: not at a
                // member, nor with a direction, a style or a color, as
                // PlantUML reads it. Anything else is left to it: where its
                // class diagram fails, it may read the file as another.
                let here = self.here();
                let whole = self.find_by(&other.key, Lookup::Key).is_some()
                    || (self.namespaced()
                        && self.find_near(&other.key, Lookup::Line, &here).is_some());
                let member = self.separator.as_deref() != Some("::")
                    && !other.quoted
                    && !whole
                    && other.key.contains("::");
                let styled = rel.arrow.toward.is_some_and(|word| word != BESIDE)
                    || rel.arrow.own.is_some()
                    || rel.arrow.color.is_some()
                    || rel.arrow.hidden
                    || rel.arrow.bold
                    || rel.arrow.dash != Dash::Solid
                    || rel.arrow.style.thickness.is_some();
                let known = whole
                    || self
                        .pending
                        .iter()
                        .any(|item| item.from.key == other.key || item.to.key == other.key);
                // A package in another container than the line: PlantUML
                // draws the circle beside it, a line within a rank that
                // the layout does not lay out of a container.
                let elsewhere = self
                    .find_by(&other.key, Lookup::Key)
                    .or_else(|| self.find_near(&other.key, Lookup::Line, &here))
                    .is_some_and(|path| {
                        self.node(&path).composite && path[..path.len() - 1] != here[..]
                    });
                let why = if member {
                    Some("a circle at a member is not supported yet".to_owned())
                } else if elsewhere {
                    Some("a circle on a package in another package is not supported yet".to_owned())
                } else if styled {
                    Some(
                        "a circle on a line with a direction or a style is not supported yet"
                            .to_owned(),
                    )
                } else if !known {
                    Some(format!(
                        "a circle on `{}`, no class before this line, is not supported yet",
                        other.key
                    ))
                } else {
                    None
                };
                if let Some(why) = why {
                    return Err(Declined::at(line, why));
                }
                // By its class's name as the line writes it, as PlantUML
                // makes it: a whole name (`N.B -() c`) puts it in the
                // class's package, a short one where the line stands.
                let other = other.key.clone();
                let circle = if at == 0 { &mut rel.from } else { &mut rel.to };
                // Named by what it joins (`foo()bar`), a second of the same
                // with `-2`: a line written before it renames none.
                let base = format!("{other}(){}", circle.label);
                let mut key = base.clone();
                let mut n = 1;
                while self.circles.contains(&key) {
                    n += 1;
                    key = format!("{base}-{n}");
                }
                self.circles.insert(key.clone());
                circle.key = key;
                // A quoted name keeps its quotes, as PlantUML shows it.
                if circle.quoted {
                    circle.label = format!("\"{}\"", circle.label);
                }
            }
        }
        // `Foo::field1`: a line to a member of `Foo`, which meets `Foo` at
        // that member's row, unless `::` parts names into packages.
        let mut ends: MemberEnds = [None, None];
        // Not where a box has the whole name (`class std::vector`), nor
        // beside an association's pair.
        let paired = rel.from.pair().is_some() || rel.to.pair().is_some();
        if self.separator.as_deref() != Some("::") && !paired {
            for (at, raw) in [&mut rel.from, &mut rel.to].into_iter().enumerate() {
                // A circle's key is its own (`A::B()x`), no member's.
                if raw.quoted
                    || raw.shape == Some(Shape::Lollipop)
                    || self.find_by(&raw.key, Lookup::Key).is_some()
                {
                    continue;
                }
                // A member by its quoted words is a note's, not a line's:
                // PlantUML refuses the line from one, and reads one at its
                // far end otherwise.
                if raw.key.contains("::\"") {
                    let why = format!(
                        "PlantUML draws no line to a member by its quoted words (`{}`)",
                        snippet(&raw.key)
                    );
                    return Err(match at {
                        0 => Declined::refused(line, why),
                        _ => Declined::at(line, why),
                    });
                }
                // At the last `::`, as PlantUML parts it (`Foo::a::b` is
                // `b` of `Foo::a`).
                let Some((element, member)) = raw.key.rsplit_once("::") else {
                    continue;
                };
                let (element, quoted, wanted) = (element.to_owned(), false, member.to_owned());
                if element.trim().is_empty() || wanted.trim().is_empty() {
                    return Err(Declined::at(
                        line,
                        format!("`{}` names no member", snippet(&raw.key)),
                    ));
                }
                ends[at] = Some((quoted, wanted));
                raw.key.clone_from(&element);
                raw.label = element;
            }
        }
        // A short name finds its class where the line stands, as PlantUML
        // reads it: a `C` declared later is not the line's.
        let here = self.here();
        let (found, strict) = if self.namespaced() {
            // Where names belong to their packages, an end is found, or
            // made in the line's package, as the line is read, as PlantUML
            // does: a later line finds it. A pair and a box written in
            // brackets are found once all is read.
            let mut found = [None, None];
            for (at, raw) in [&rel.from, &rel.to].into_iter().enumerate() {
                // A circle a line makes stands by its class (`N.B()c`).
                let circle = raw.shape == Some(Shape::Lollipop) && raw.key.contains("()");
                if raw.pair().is_some() || !(self.near(raw.shape) || circle) {
                    continue;
                }
                found[at] = match self.find_near(&raw.key, Lookup::Line, &here) {
                    Some(path) => Some(path),
                    None => {
                        let path = self.ensure(raw, &here, line, true)?;
                        // Made by this line: a note without `of` after it
                        // is on it.
                        self.named.remove(&raw.key);
                        Some(path)
                    }
                };
            }
            let strict = [found[0].is_none(), found[1].is_none()];
            (found, strict)
        } else {
            let found = [&rel.from, &rel.to].map(|raw| {
                self.find_by(&raw.key, Lookup::Key)
                    .is_none()
                    .then(|| self.find(&raw.key))
                    .flatten()
            });
            (
                found,
                [&rel.from, &rel.to].map(|raw| self.find(&raw.key).is_none()),
            )
        };
        self.named_by_line(&rel.from, found[0].as_ref());
        self.named_by_line(&rel.to, found[1].as_ref());
        let home = self.here();
        self.pending.push(Pending {
            from: rel.from,
            to: rel.to,
            members: ends,
            style: rel.arrow.style.clone(),
            own: rel.arrow.own.clone(),
            qualifiers: rel.arrow.qualifiers.clone(),
            from_card: rel.from_card,
            to_card: rel.to_card,
            from_head: rel.arrow.from_head,
            to_head: rel.arrow.to_head,
            dash: rel.arrow.dash,
            bold: rel.arrow.bold,
            hidden: rel.arrow.hidden,
            toward: rel.arrow.toward,
            color: rel.arrow.color,
            label: rel.label,
            line,
            home,
            strict,
            found,
            note: None,
        });
        Ok(())
    }

    fn add_field(&mut self, name: RawName, member: Member, line: usize) -> Result<(), Declined> {
        let home = self.here();
        let path = self.ensure(&name, &home, line, false)?;
        self.named_by_line(&name, Some(&path));
        let node = self.node_mut(&path);
        if node.composite {
            return Err(Declined::at(
                line,
                "a member on a package is not supported yet",
            ));
        }
        if node.data.is_some() {
            return Err(Declined::at(
                line,
                "a member on a `json` element is not supported yet",
            ));
        }
        node.members.push(member);
        self.last = Some(path);
        Ok(())
    }

    /// The box `raw` names from a line at `home`, made where there is
    /// none; `strict`, by its key alone ([`Pending::strict`]).
    fn ensure(
        &mut self,
        raw: &RawName,
        home: &[usize],
        line: usize,
        strict: bool,
    ) -> Result<Vec<usize>, Declined> {
        let shape = raw.shape.unwrap_or(Shape::Class);
        // `a.b.C` named by a line: in the packages its name gives.
        let (home, label) = match self.qualified(&raw.key, shape, home, line)? {
            Some((packages, last)) => {
                if let Some(path) = self.child(&packages, &raw.key, &last) {
                    self.upgrade(&path, raw, line)?;
                    return Ok(path);
                }
                (packages, short_label(&raw.label, &raw.key, &last))
            }
            None => {
                let lookup = if strict { Lookup::Key } else { Lookup::Line };
                if let Some(path) = self.find_from(&raw.key, lookup, home, raw.shape) {
                    self.upgrade(&path, raw, line)?;
                    return Ok(path);
                }
                (home.to_vec(), raw.label.clone())
            }
        };
        let home = home.as_slice();
        let index = self.container(home).nodes.len();
        self.container_mut(home).nodes.push(Element {
            key: raw.key.clone(),
            label: text_at(&label, line),
            stereotypes: Vec::new(),
            members: Vec::new(),
            shape,
            fill: None,
            line_color: None,
            thickness: None,
            text_color: None,
            border_dash: None,
            header: None,
            data: None,
            described: false,
            visibility: None,
            hidden_stereotypes: Vec::new(),
            business: raw.business,
            explicit: false,
            composite: false,
            children: Group::default(),
            link: None,
            hidden: false,
            spot: SpotKind::of_shape(shape).map(Spot::of),
            line,
        });
        let mut path = home.to_vec();
        path.push(index);
        Ok(path)
    }

    fn upgrade(&mut self, path: &[usize], raw: &RawName, line: usize) -> Result<(), Declined> {
        self.node_mut(path).business |= raw.business;
        let Some(shape) = raw.shape else {
            return Ok(());
        };
        let classes = self.classes;
        let node = self.node_mut(path);
        // An interface and its circle are one ([`lollipops`]).
        let circle = |s| matches!(s, Shape::Interface | Shape::Lollipop);
        if node.shape == shape || circle(node.shape) && circle(shape) {
            if shape == Shape::Lollipop {
                node.shape = shape;
            }
            return Ok(());
        }
        if node.explicit {
            if !classes {
                return Ok(());
            }
            return Err(Declined::at(
                line,
                format!("`{}` is already a {}", raw.key, shape_word(node.shape)),
            ));
        }
        node.shape = shape;
        node.label = text_at(&raw.label, line);
        node.spot = SpotKind::of_shape(shape).map(Spot::of);
        Ok(())
    }

    fn find(&self, name: &str) -> Option<Vec<usize>> {
        self.find_by(name, Lookup::Line)
    }

    /// Whether names belong to the packages they stand in, as in a class
    /// diagram whose names part (`a.C` and `b.C` are two classes); in a
    /// description diagram, or under `set separator none`, a name is the
    /// whole diagram's.
    fn namespaced(&self) -> bool {
        self.classes && self.separator.is_some()
    }

    /// Whether a box of `shape` (one a line or a note names, a class
    /// unless it says more) belongs to its package: a class, an interface
    /// and their kin of a diagram whose names do; anything else, an actor
    /// or a component under `allowmixing`, is the whole diagram's, as in
    /// PlantUML.
    fn near(&self, shape: Option<Shape>) -> bool {
        self.namespaced() && shape.is_none_or(|shape| SpotKind::of_shape(shape).is_some())
    }

    /// The box `name` names, written in the package at `home`
    /// ([`Self::find_near`] where it belongs to its package, [`Self::near`]).
    fn find_from(
        &self,
        name: &str,
        lookup: Lookup,
        home: &[usize],
        shape: Option<Shape>,
    ) -> Option<Vec<usize>> {
        if self.near(shape) {
            self.find_near(name, lookup, home)
        } else {
            self.find_by(name, lookup)
        }
    }

    /// The box `name` names in the package at `home`, as PlantUML finds
    /// it where names belong to their packages: there, by its key or as
    /// the whole name made there (`a.b.C` in `a.b`); else, for a line that
    /// finds what stands already ([`Lookup::Line`]), the one box of that
    /// name anywhere. A declaration and a line that came first make one
    /// in their own package.
    fn find_near(&self, name: &str, lookup: Lookup, home: &[usize]) -> Option<Vec<usize>> {
        fn every(
            group: &Group,
            path: &mut Vec<usize>,
            named: &dyn Fn(&Element) -> bool,
            found: &mut Vec<Vec<usize>>,
        ) {
            for (index, node) in group.nodes.iter().enumerate() {
                path.push(index);
                if named(node) {
                    found.push(path.clone());
                }
                every(&node.children, path, named, found);
                path.pop();
            }
        }
        let sep = self.separator.as_deref().unwrap_or(".");
        // A whole name (`a.C`): a box of no class's kind by it, as the
        // whole diagram's (`note "x" as a.N`); a class through its
        // packages, from where the line stands, else from the top.
        if name.contains(sep) {
            let mut found = Vec::new();
            fn keyed(
                group: &Group,
                path: &mut Vec<usize>,
                name: &str,
                found: &mut Vec<Vec<usize>>,
            ) {
                for (index, node) in group.nodes.iter().enumerate() {
                    path.push(index);
                    if node.key == name
                        && SpotKind::of_shape(node.shape).is_none()
                        && !node.composite
                    {
                        found.push(path.clone());
                    }
                    keyed(&node.children, path, name, found);
                    path.pop();
                }
            }
            keyed(&self.root, &mut Vec::new(), name, &mut found);
            if let [path] = found.as_slice() {
                return Some(path.clone());
            }
            // From the top where its first package stands there, as
            // PlantUML finds it, else from where it is written.
            let first = name.split(sep).next().unwrap_or(name);
            let at_top = self
                .root
                .nodes
                .iter()
                .any(|node| node.composite && node.key == first);
            return if at_top {
                self.through_from(&[], name)
            } else {
                self.through_from(home, name)
                    .or_else(|| self.through_from(&[], name))
            };
        }
        let whole = format!("{sep}{name}");
        // By its name, or as the whole name made (`a.C` of `C`); an
        // alias's words (`"User" as U1`) name no box.
        let named = |node: &Element| {
            node.key == name || (node.label.value == name && node.key.ends_with(&whole))
        };
        let here = named;
        if let Some(at) = self.container(home).nodes.iter().position(here) {
            return Some([home, &[at]].concat());
        }
        if lookup != Lookup::Line {
            return None;
        }
        let mut found = Vec::new();
        every(&self.root, &mut Vec::new(), &named, &mut found);
        match found.len() {
            1 => found.pop(),
            _ => None,
        }
    }

    /// The box `name` names: by its key; else, unless `lookup` takes keys
    /// alone, by its label where one box alone has it, a class made from
    /// a whole name (`net.Socket`) not for a declaration
    /// ([`Lookup::Declared`]), as PlantUML finds them.
    fn find_by(&self, name: &str, lookup: Lookup) -> Option<Vec<usize>> {
        if let Some(path) = self.find_in(&self.root, &[], name, true) {
            return Some(path);
        }
        if lookup == Lookup::Key {
            return None;
        }
        let mut found = Vec::new();
        self.labeled(&self.root, &mut Vec::new(), name, lookup, &mut found);
        match found.len() {
            1 => found.pop(),
            _ => None,
        }
    }

    fn labeled(
        &self,
        group: &Group,
        path: &mut Vec<usize>,
        name: &str,
        lookup: Lookup,
        found: &mut Vec<Vec<usize>>,
    ) {
        for (index, node) in group.nodes.iter().enumerate() {
            path.push(index);
            let made = self.separator.as_ref().is_some_and(|sep| {
                node.key != node.label.value
                    && node.key.ends_with(&format!("{sep}{}", node.label.value))
            });
            if node.label.value == name && node.key != name && !(made && lookup == Lookup::Declared)
            {
                found.push(path.clone());
            }
            self.labeled(&node.children, path, name, lookup, found);
            path.pop();
        }
    }

    fn find_in(
        &self,
        group: &Group,
        path: &[usize],
        name: &str,
        by_key: bool,
    ) -> Option<Vec<usize>> {
        for (index, node) in group.nodes.iter().enumerate() {
            let hit = if by_key {
                node.key == name
            } else {
                node.label.value == name && node.key != name
            };
            let mut next = path.to_vec();
            next.push(index);
            if hit {
                return Some(next);
            }
            if let Some(found) = self.find_in(&node.children, &next, name, by_key) {
                return Some(found);
            }
        }
        None
    }

    fn place_link(
        &mut self,
        from: Vec<usize>,
        to: Vec<usize>,
        item: &Pending,
    ) -> Result<(), Declined> {
        if from.is_empty() || to.is_empty() {
            return Err(Declined::at(item.line, "a line needs two elements"));
        }
        // Each end's member on its box, by its place there; `hide` keeps
        // the place to the members it leaves.
        let place = |path: &[usize], end: &Option<(bool, String)>| {
            let (quoted, name) = end.as_ref()?;
            self.node(path)
                .members
                .iter()
                .position(|m| member_is(m, *quoted, name))
        };
        let members = [place(&from, &item.members[0]), place(&to, &item.members[1])];
        // A qualifier where the layout keeps no room for it: on a line from
        // a box to itself, at a package, or between packages (below).
        let qualified = item.qualifiers.iter().any(Option::is_some);
        if qualified {
            let why = if from == to {
                Some("a qualifier on a line from a box to itself is not supported yet")
            } else if self.node(&from).composite || self.node(&to).composite {
                Some("a qualifier on a line at a package is not supported yet")
            } else {
                None
            };
            if let Some(why) = why {
                return Err(Declined::at(item.line, why));
            }
        }
        // A line's own style after its far end, but on a line to a note,
        // as PlantUML takes it.
        let (mut color, mut dash, mut bold, mut style) =
            (item.color.clone(), item.dash, item.bold, item.style.clone());
        let noted = [&from, &to]
            .iter()
            .any(|path| self.node(path).shape == Shape::Note);
        if let Some(own) = item.own.as_deref().filter(|_| !noted) {
            own_style(own, (&mut color, &mut dash, &mut bold), &mut style);
        }
        let link = |from: usize, to: usize| Link {
            from,
            to,
            label: item.label.as_ref().map(|text| text_at(text, item.line)),
            from_card: item.from_card.clone(),
            to_card: item.to_card.clone(),
            from_head: item.from_head,
            to_head: item.to_head,
            color: color.clone(),
            dash,
            bold,
            hidden: item.hidden,
            level: None,
            line: item.line,
            label_before: None,
            note: item.note.clone(),
            members,
            style: style.clone(),
            qualifiers: item.qualifiers.clone(),
        };
        if from == to {
            let index = *from.last().expect("a path");
            let home = from[..from.len() - 1].to_vec();
            self.container_mut(&home).edges.push(link(index, index));
            return Ok(());
        }
        // A direction along the flow ranks the two, against it from the
        // second box to the first, heads and multiplicities with it;
        // across it the second box stands in the rank of the first, on
        // that side: held there by a hidden line (docs/adr/0021), joined
        // there by one that is drawn (docs/adr/0027).
        // The words are said as if the flow ran down, and turn with it:
        // where it runs to the right, `-down->` runs along it, as the Java
        // PlantUML lays it.
        let along = match item.toward {
            None => true,
            Some(ACROSS | BESIDE) => false,
            Some(word) => matches!(word, "down" | "up"),
        };
        let forward = item
            .toward
            .is_none_or(|word| matches!(word, "down" | "right" | ACROSS | BESIDE));
        let turned = |from: usize, to: usize| {
            let base = link(to, from);
            let [a, b] = base.qualifiers;
            Link {
                from_head: item.to_head,
                to_head: item.from_head,
                from_card: item.to_card.clone(),
                to_card: item.from_card.clone(),
                members: [members[1], members[0]],
                qualifiers: [b, a],
                style: base.style.reversed(),
                ..base
            }
        };
        let home = &from[..from.len() - 1];
        if to.len() == from.len() && to.starts_with(home) {
            let from_i = *from.last().expect("a path");
            let to_i = *to.last().expect("a path");
            let group = self.container_mut(home);
            match (along, forward) {
                (true, true) => group.edges.push(link(from_i, to_i)),
                (true, false) => group.edges.push(turned(from_i, to_i)),
                (false, after) if item.hidden => group.held.push(crate::graph::hold::Held {
                    line: item.line,
                    index: to_i,
                    beside: from_i,
                    word: crate::graph::hold::Word::beside(after),
                }),
                (false, after) => group.edges.push(Link {
                    level: Some(after),
                    ..link(from_i, to_i)
                }),
            }
            return Ok(());
        }
        if !along && item.toward != Some(BESIDE) && item.hidden && item.toward == Some(ACROSS) {
            // `together` holds the boxes of one package alone; across
            // packages they stand where the layout puts them.
            return Ok(());
        }
        let Some((depth, a, b)) = holding(&from, &to) else {
            return Err(Declined::at(
                item.line,
                "a line between a box and something inside it is not supported yet",
            ));
        };
        if qualified {
            return Err(Declined::at(
                item.line,
                "a qualifier on a line between packages is not supported yet",
            ));
        }
        let crossing = if a == b {
            Crossing {
                from: from[depth..].to_vec(),
                to: to[depth..].to_vec(),
                arrow: link(a, b),
            }
        } else if !along && item.toward != Some(BESIDE) {
            Crossing {
                from: from[depth..].to_vec(),
                to: to[depth..].to_vec(),
                arrow: Link {
                    level: Some(forward),
                    ..link(a, b)
                },
            }
        } else if forward {
            Crossing {
                from: from[depth..].to_vec(),
                to: to[depth..].to_vec(),
                arrow: link(a, b),
            }
        } else {
            Crossing {
                from: to[depth..].to_vec(),
                to: from[depth..].to_vec(),
                arrow: turned(a, b),
            }
        };
        self.container_mut(&from[..depth]).crossings.push(crossing);
        Ok(())
    }

    fn place_notes(&mut self) -> Result<(), Declined> {
        for note in std::mem::take(&mut self.raw_notes) {
            let found = match &note.at {
                Some(at) => Some(at.clone()),
                None if note.keyed => Some(
                    self.find_from(&note.target, Lookup::Key, &note.home, None)
                        .ok_or_else(|| {
                            Declined::at(note.line, format!("`{}` is not an element", note.target))
                        })?,
                ),
                None => self.find_from(&note.target, Lookup::Line, &note.home, None),
            };
            let (path, member) = match found {
                Some(path) => (path, None),
                None => match self.through_packages(&note.target) {
                    Some(path) => (path, None),
                    None => self.member_of(&note.target, &note.home, note.line)?,
                },
            };
            let index = *path.last().expect("a path");
            let home = path[..path.len() - 1].to_vec();
            if let Some((quoted, wanted)) = member {
                self.on_members.push((note.line, quoted, wanted));
            }
            self.container_mut(&home).notes.push(Note {
                target: index,
                member: None,
                side: note.side,
                text: note.text,
                line: note.line,
                fill: note.fill,
                line_color: note.line_color,
            });
        }
        Ok(())
    }

    /// Each note on a member, on the member's place among those `hide`
    /// left; one whose member is hidden is on its element.
    fn resolve_members(&mut self) {
        fn walk(group: &mut Group, wanted: &[(usize, bool, String)]) {
            for note in &mut group.notes {
                let Some((_, quoted, name)) = wanted.iter().find(|(line, ..)| *line == note.line)
                else {
                    continue;
                };
                note.member = group.nodes.get(note.target).and_then(|node| {
                    node.members
                        .iter()
                        .position(|m| member_is(m, *quoted, name))
                });
            }
            for node in &mut group.nodes {
                walk(&mut node.children, wanted);
            }
        }
        let wanted = std::mem::take(&mut self.on_members);
        if !wanted.is_empty() {
            walk(&mut self.root, &wanted);
        }
    }

    /// The element and the member a note's `A::count` or
    /// `A::"start(int ms)"` names, as PlantUML finds it: a member by its
    /// name, or by its words where they are quoted; whether they are, and
    /// the name or the words.
    #[allow(clippy::type_complexity)]
    fn member_of(
        &self,
        target: &str,
        home: &[usize],
        line: usize,
    ) -> Result<(Vec<usize>, Option<(bool, String)>), Declined> {
        let missing = || Declined::at(line, format!("`{target}` is not an element"));
        let (element, member) = match target.find("::\"") {
            Some(at) => (&target[..at], &target[at + 2..]),
            None => target.rsplit_once("::").ok_or_else(missing)?,
        };
        let path = self
            .find_from(element.trim(), Lookup::Line, home, None)
            .ok_or_else(missing)?;
        let (quoted, wanted) = match member.trim().strip_prefix('"') {
            Some(inner) => (true, inner.strip_suffix('"').unwrap_or(inner)),
            None => (false, member.trim()),
        };
        let index = self
            .node(&path)
            .members
            .iter()
            .position(|m| member_is(m, quoted, wanted));
        match index {
            Some(_) => Ok((path, Some((quoted, wanted.to_owned())))),
            None => Err(Declined::at(
                line,
                format!("`{}` has no member `{wanted}`", element.trim()),
            )),
        }
    }

    fn open_last(&mut self, line: usize) -> Result<(), Declined> {
        let Some(path) = self.last.clone() else {
            return Err(Declined::at(line, "there is no declaration for this `{`"));
        };
        let shape = self.node(&path).shape;
        match open_of(shape) {
            Open::None => Err(Declined::at(
                line,
                format!("a {} has no body", shape_word(shape)),
            )),
            Open::Members => {
                self.members = Some((path, line));
                self.slot = Slot::Attribute;
                Ok(())
            }
            Open::Group => {
                if self.open.len() >= MAX_DEPTH {
                    return Err(Declined::at(line, "packages nest too deep"));
                }
                self.node_mut(&path).composite = true;
                self.open.push((path, line));
                Ok(())
            }
        }
    }

    fn close(&mut self, line: usize) -> Result<(), Declined> {
        if self.open.pop().is_none() {
            return Err(Declined::at(line, "there is no `{` for this `}`"));
        }
        Ok(())
    }

    /// `note on link : words`, `note right on link #pink` and its words up
    /// to `end note`: a note on the line written last, as PlantUML reads
    /// it; `None` when the note is another.
    fn link_note(
        &mut self,
        lines: &[Line],
        at: usize,
        rest: &str,
    ) -> Result<Option<usize>, Declined> {
        let Line { no, text, .. } = lines[at];
        let mut words = rest.split_whitespace();
        let first = words.next().unwrap_or_default().to_ascii_lowercase();
        let (side, after) = match first.as_str() {
            "left" => (Some(Side::Left), keyword(rest, "left")),
            "right" => (Some(Side::Right), keyword(rest, "right")),
            "top" => (Some(Side::Top), keyword(rest, "top")),
            "bottom" => (Some(Side::Bottom), keyword(rest, "bottom")),
            _ => (None, Some(rest)),
        };
        // `link`, or `link:` with its words right after it.
        let Some(after) = after
            .and_then(|after| keyword(after, "on"))
            .and_then(|after| {
                keyword(after, "link").or_else(|| {
                    let (word, rest) = after.split_at_checked(4)?;
                    (word.eq_ignore_ascii_case("link") && rest.starts_with(':')).then_some(rest)
                })
            })
        else {
            return Ok(None);
        };
        let mut after = after.trim_start();
        let mut fill = None;
        if after.starts_with('#') {
            let end = after
                .find(|c: char| c.is_whitespace() || c == ':')
                .unwrap_or(after.len());
            fill = Some(after[..end].to_owned());
            after = after[end..].trim_start();
        }
        let (note, next) = if let Some(words) = after.strip_prefix(':') {
            let words = words.trim();
            let col = lines[at].at + offset_in(text, words);
            let note = Text {
                value: words.to_owned(),
                line: no,
                col: Some(col),
            };
            (note, at + 1)
        } else if after.is_empty() {
            let (body, next) = block_text(lines, at, "note", end_note)?;
            (body, next)
        } else {
            return Err(Declined::at(
                no,
                format!("`note on link {}` is not supported yet", snippet(after)),
            ));
        };
        if note.value.trim().is_empty() {
            return Err(Declined::at(no, "a note needs text"));
        }
        // The line written last, as PlantUML takes it: not one to a note,
        // nor one `together` holds its boxes by.
        let notes: Vec<bool> = self
            .pending
            .iter()
            .map(|item| {
                [&item.from, &item.to].iter().any(|end| {
                    self.find_from(&end.key, Lookup::Line, &item.home, end.shape)
                        .is_some_and(|path| self.node(&path).shape == Shape::Note)
                })
            })
            .collect();
        let Some(line) = self
            .pending
            .iter_mut()
            .zip(notes)
            .rev()
            .find(|(item, to_note)| !to_note && !(item.hidden && item.toward == Some(ACROSS)))
            .map(|(item, _)| item)
        else {
            return Err(Declined::at(no, "`note on link` needs a line before it"));
        };
        if line.hidden {
            return Err(Declined::at(no, "a hidden line takes no note"));
        }
        // A second note on it takes the first one's place, as in PlantUML.
        line.note = Some(super::LinkNote {
            side,
            text: note,
            fill,
        });
        // A note without `of` after it is on the box made last still.
        Ok(Some(next))
    }

    fn note(&mut self, lines: &[Line], at: usize) -> Result<usize, Declined> {
        let Line {
            no,
            text,
            at: start,
            ..
        } = lines[at];
        if keyword(text, "hnote").is_some() {
            return Err(Declined::at(no, "`hnote` is not supported yet"));
        }
        let rest = keyword(text, "rnote")
            .or_else(|| keyword(text, "note"))
            .unwrap_or(text);
        if let Some(next) = self.link_note(lines, at, rest)? {
            return Ok(next);
        }
        if keyword(rest, "over").is_some() {
            return Err(Declined::at(
                no,
                "a note over several elements is not supported yet",
            ));
        }
        if rest.starts_with('"') {
            let (body, after) = take_quoted(rest, no)?;
            let (key, colors) = note_alias(after, no, &mut self.notes_made)?;
            // Its words stand in the quotes, before its alias.
            let label = Text {
                value: body,
                line: no,
                col: Some(start + offset_in(text, rest) + 1),
            };
            self.insert_note(&key, label, no)?;
            self.color_note(colors, no)?;
            return Ok(at + 1);
        }
        if keyword(rest, "as").is_some() {
            let (key, colors) = note_alias(rest, no, &mut self.notes_made)?;
            let (label, next) = block_text(lines, at, "note", end_note)?;
            self.insert_note(&key, label, no)?;
            self.color_note(colors, no)?;
            return Ok(next);
        }
        if let Some((side, after)) = side_of(rest) {
            // Without `of`, on what was made last (`note left: …`, or a
            // block), as PlantUML reads it: an element, or a note.
            let words = after.trim_start();
            if keyword(after, "of").is_none() && (words.is_empty() || words.starts_with(':')) {
                let (target, on) = match &self.recent {
                    Recent::Element(key, _) if key.starts_with(UNNAMED) => {
                        return Err(Declined::at(
                            no,
                            "a note on a box without a name is not supported yet",
                        ));
                    }
                    Recent::Element(key, on) => (key.clone(), on.clone()),
                    Recent::Note => {
                        return Err(Declined::at(no, "a note on a note is not supported yet"));
                    }
                    Recent::Point => {
                        return Err(Declined::at(
                            no,
                            "a note on an association's point is not supported yet",
                        ));
                    }
                    Recent::Nothing => {
                        return Err(Declined::at(no, "a note needs an element before it"));
                    }
                };
                let (body, next) = match words.strip_prefix(':') {
                    Some(text) => (text_at(text.trim(), no), at + 1),
                    None => block_text(lines, at, "note", end_note)?,
                };
                self.recent = Recent::Note;
                self.raw_notes.push(RawNote {
                    target,
                    keyed: false,
                    home: self.here(),
                    at: on,
                    side,
                    text: body,
                    line: no,
                    fill: None,
                    line_color: None,
                });
                return Ok(next);
            }
            let Some(after) = keyword(after, "of") else {
                return Err(Declined::at(no, "a note needs `of` and an element"));
            };
            let (name, colors, inline) = note_of(after, no)?;
            let (_, fill, line_color, more) = take_colors(colors, no)?;
            if more != More::default() {
                return Err(Declined::at(
                    no,
                    "a style on a note beyond its colors is not supported yet",
                ));
            }
            let written = name.trim();
            let (name, keyed) = match boxed(written) {
                Some(inner) => (inner, true),
                None => (written.trim_matches('"'), false),
            };
            if name.is_empty() {
                return Err(Declined::at(no, "a note needs an element"));
            }
            // PlantUML takes a note on a member as a block only, where a
            // line only a class diagram has makes it one; else it reads a
            // description diagram, the note's words from the first colon.
            if inline.is_some() && !keyed && name.contains("::") && self.find(name).is_none() {
                return Err(match self.class_only {
                    true => Declined::refused(
                        no,
                        format!(
                            "PlantUML takes a note on a member (`{name}`) as a block only, with `end note`"
                        ),
                    ),
                    false => Declined::at(
                        no,
                        format!("a note's words after `::` (`{name}`) are not supported yet"),
                    ),
                });
            }
            if keyed {
                // A circle's form in a class diagram; a box not made by
                // then: PlantUML errors.
                let odd = self.classes && written.starts_with("()");
                let made = self.named.contains(name)
                    || self
                        .find_from(name, Lookup::Key, &self.here(), None)
                        .is_some();
                if odd || !made {
                    return Err(Declined::at(no, format!("`{name}` is not an element")));
                }
            }
            let (body, next) = if let Some(text) = inline {
                (text_at(text, no), at + 1)
            } else {
                block_text(lines, at, "note", end_note)?
            };
            self.recent = Recent::Note;
            self.raw_notes.push(RawNote {
                target: name.to_owned(),
                keyed,
                home: self.here(),
                at: None,
                side,
                text: body,
                line: no,
                fill,
                line_color,
            });
            return Ok(next);
        }
        Err(Declined::at(
            no,
            format!("`{}` is not supported yet", snippet(text)),
        ))
    }

    /// The colors written after a floating note's alias (`as N #pink`), on
    /// the note just made.
    fn color_note(&mut self, colors: &str, line: usize) -> Result<(), Declined> {
        if colors.is_empty() {
            return Ok(());
        }
        // One color, or a gradient, and no more: PlantUML refuses the
        // rest.
        if colors.contains([';', ':', ' ']) || colors.starts_with("##") {
            return Err(Declined::refused(
                line,
                format!("`{}` is no note's color", snippet(colors)),
            ));
        }
        let (left, fill, line_color, more) = take_colors(colors, line)?;
        if !left.trim().is_empty() || more != More::default() {
            return Err(Declined::at(
                line,
                format!(
                    "`{}` after a note's name is not supported yet",
                    snippet(colors)
                ),
            ));
        }
        let here = self.here();
        if let Some(note) = self.container_mut(&here).nodes.last_mut() {
            note.fill = fill;
            note.line_color = line_color;
        }
        Ok(())
    }

    fn insert_note(&mut self, key: &str, label: Text, line: usize) -> Result<(), Declined> {
        // A box of that name stands already where the note is written:
        // PlantUML refuses it. One of another package is another, where
        // names belong to their packages; else names are the diagram's.
        let here = self.here();
        let taken = if self.namespaced() {
            self.container(&here)
                .nodes
                .iter()
                .any(|node| node.key == key)
        } else {
            self.find_by(key, Lookup::Key).is_some()
        };
        if taken {
            return Err(Declined::refused(
                line,
                format!("`{key}` is an element already, and no note"),
            ));
        }
        self.recent = Recent::Note;
        let here = self.here();
        let index = self.container(&here).nodes.len();
        self.container_mut(&here).nodes.push(Element {
            key: key.to_owned(),
            label,
            stereotypes: Vec::new(),
            members: Vec::new(),
            shape: Shape::Note,
            fill: None,
            line_color: None,
            thickness: None,
            text_color: None,
            border_dash: None,
            header: None,
            data: None,
            described: false,
            visibility: None,
            hidden_stereotypes: Vec::new(),
            business: false,
            explicit: true,
            composite: false,
            children: Group::default(),
            link: None,
            hidden: false,
            spot: None,
            line,
        });
        let mut path = here;
        path.push(index);
        self.last = Some(path);
        Ok(())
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

fn end_note(text: &str) -> bool {
    squeezed_eq(text, "endnote") || squeezed_eq(text, "endrnote")
}

/// A floating note's alias (`as N`), one made where it has none, and the
/// colors after it (`as N #pink`).
fn note_alias<'a>(
    after: &'a str,
    line: usize,
    made: &mut usize,
) -> Result<(String, &'a str), Declined> {
    let after = after.trim();
    if after.is_empty() {
        *made += 1;
        return Ok((format!("\u{1}note{made}"), ""));
    }
    let Some(alias) = keyword(after, "as") else {
        return Err(Declined::at(
            line,
            format!("`{}` is not supported yet", snippet(after)),
        ));
    };
    let (alias, colors) = match alias.find(char::is_whitespace) {
        Some(at) => (&alias[..at], alias[at..].trim()),
        None => (alias, ""),
    };
    if alias.is_empty() || alias.starts_with('#') {
        return Err(Declined::at(line, "`as` needs a name"));
    }
    Ok((alias.to_owned(), colors))
}

fn side_of(text: &str) -> Option<(Side, &str)> {
    for (word, side) in [
        ("left", Side::Left),
        ("right", Side::Right),
        ("top", Side::Top),
        ("bottom", Side::Bottom),
    ] {
        if let Some(rest) = keyword(text, word) {
            return Some((side, rest));
        }
        // `note left: words`, the colon right after the side.
        if text
            .get(..word.len())
            .is_some_and(|w| w.eq_ignore_ascii_case(word))
            && text[word.len()..].starts_with(':')
        {
            return Some((side, &text[word.len()..]));
        }
    }
    None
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

/// Whether `group` holds, at any depth, an element only a description
/// diagram has that is no container.
fn leaf_described(group: &Group) -> bool {
    group.nodes.iter().any(|node| {
        (!node.composite
            && matches!(
                node.shape,
                Shape::Component
                    | Shape::UseCase
                    | Shape::Actor
                    | Shape::Node
                    | Shape::Artifact
                    | Shape::Cloud
                    | Shape::Database
                    | Shape::Folder
                    | Shape::File
                    | Shape::Card
                    | Shape::Storage
                    | Shape::Stack
                    | Shape::Hexagon
                    | Shape::Agent
                    | Shape::Action
                    | Shape::Process
                    | Shape::Collections
                    | Shape::Label
                    | Shape::Robust(_)
                    | Shape::Queue
                    | Shape::Person
                    | Shape::Lollipop
                    | Shape::Rectangle
                    | Shape::Frame
                    | Shape::PortIn
                    | Shape::PortOut
            ))
            || leaf_described(&node.children)
    })
}

/// What a description diagram's lines alone name (`[A] --> B`) is of
/// `shape`, an interface drawn as its circle or an actor, as PlantUML
/// makes it there; one declared, given members or holding others is what
/// it was made.
fn implied(group: &mut Group, shape: Shape) {
    for node in &mut group.nodes {
        if node.shape == Shape::Class
            && !node.explicit
            && !node.composite
            && node.members.is_empty()
        {
            node.shape = shape;
            node.spot = None;
        }
        implied(&mut node.children, shape);
    }
}

/// The entities of a description diagram as PlantUML draws them there: a
/// circle with a line under it, as a robustness diagram's; one with
/// members is left to PlantUML, which refuses it.
fn entities(group: &mut Group) -> Result<(), Declined> {
    for node in &mut group.nodes {
        if node.shape == Shape::Entity {
            if !node.members.is_empty() {
                return Err(Declined::at(
                    node.line,
                    "an entity of a description diagram has no members",
                ));
            }
            node.shape = Shape::Robust(Robust::Entity);
            node.spot = None;
        }
        entities(&mut node.children)?;
    }
    Ok(())
}

/// The interfaces of a component diagram as PlantUML draws them there: a
/// circle, its name under it. A diagram with a component, a node, an actor
/// or another element only a component, deployment or use case diagram
/// has is one; an interface with members belongs to a class diagram.
fn lollipops(root: &mut Group, classes: bool) {
    fn described(group: &Group) -> bool {
        group.nodes.iter().any(|node| {
            // A circle alone is a class diagram's too (`circle C`).
            matches!(
                node.shape,
                Shape::Component
                    | Shape::UseCase
                    | Shape::Actor
                    | Shape::Node
                    | Shape::Artifact
                    | Shape::Cloud
                    | Shape::Database
                    | Shape::Folder
                    | Shape::File
                    | Shape::Card
                    | Shape::Storage
                    | Shape::Stack
                    | Shape::Hexagon
                    | Shape::Agent
                    | Shape::Action
                    | Shape::Process
                    | Shape::Collections
                    | Shape::Label
                    | Shape::Robust(_)
                    | Shape::Queue
                    | Shape::Person
            ) || described(&node.children)
        })
    }
    fn circles(group: &mut Group) {
        for node in &mut group.nodes {
            if matches!(node.shape, Shape::Interface | Shape::Lollipop)
                && node.members.is_empty()
                && !node.composite
            {
                node.shape = Shape::Lollipop;
                node.stereotypes.retain(|s| s.value != "interface");
            }
            circles(&mut node.children);
        }
    }
    // A description diagram, as its lines tell it (a `rectangle` is
    // one's), or a class diagram mixing in components. In a class
    // diagram `()` and `circle` are a circle all the same.
    if !classes || described(root) {
        circles(root);
    }
    // A circle is drawn with its name alone, its members left out, as
    // PlantUML draws it; a port with its name alone, its stereotypes not
    // drawn but their looks kept.
    fn bare(group: &mut Group) {
        for node in &mut group.nodes {
            if node.shape == Shape::Lollipop {
                node.members.clear();
            }
            if matches!(node.shape, Shape::PortIn | Shape::PortOut) {
                let gone = std::mem::take(&mut node.stereotypes);
                node.hidden_stereotypes
                    .extend(gone.into_iter().map(|text| text.value));
            }
            bare(&mut node.children);
        }
    }
    bare(root);
}

/// `up` inside `-up->`, not a name that merely follows an arrow.
/// Sets the direction of `group` and of every group inside it.
fn run_all(group: &mut Group, direction: Direction) {
    group.direction = direction;
    for node in &mut group.nodes {
        run_all(&mut node.children, direction);
    }
}
