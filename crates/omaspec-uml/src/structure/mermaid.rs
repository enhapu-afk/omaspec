//! Mermaid `classDiagram` read into the structure tree.
//!
//! The class name is the word before a `~generic~`: Mermaid does not treat
//! the parameter as part of the name, so relations say `Square` for
//! `class Square~Shape~`. As in Mermaid, a generic is shown in angle
//! brackets, `Square<Shape>` and `List<List<int>>`; a `~` left as it is
//! would be the escape of the words' markup. A namespace is a package. Its classes are named
//! `Namespace.Class` from the outside and by their short name from
//! anywhere it is unambiguous.
//!
//! A lollipop (`()--`), `direction RL` and `direction BT` are refused:
//! the layout only runs downward or to the right, and a line has no
//! lollipop head. A style may set `fill`, `stroke`, `stroke-width`,
//! `stroke-dasharray` and `color`. Anything else in a style is refused,
//! because a property this drawer drops would be a different picture.
//! `click … href` and `link` make a class a link; a callback is left
//! out, as Mermaid's strict security level leaves it out.

use std::collections::HashMap;

use super::{
    Crossing, Dash, Diagram, Direction, Element, Group, Head, Link, Member, Note, Shape, Side, Slot,
};
use crate::common::{Frame, text_at};
use crate::graph::across::holding;

mod syntax;
#[cfg(test)]
mod tests;

use syntax::{
    angled, bare_name, bracket_label, dotted, find_rel, heads, ignored, member_of, parse_decl,
    quoted, richer, shape_of, split_close, split_colon_label, split_left, split_member,
    split_right, split_semi, stereo_inner, take_ident, take_note_ref, take_ref, word,
};
pub(super) use syntax::{breaks, cut_comment, paint_style, unquote};
/// The class diagram `source` describes, or `None` when it is not a
/// `classDiagram` or it uses a construct this reader refuses.
pub fn from_mermaid(source: &str) -> Option<Diagram> {
    read(source).ok()
}

/// Declarations and uses collected from a Mermaid `classDiagram`, even when
/// a `note`, `style` or `cssClass` names an unknown class that causes
/// [`from_mermaid`] to decline. Returns `None` if `source` is not a
/// `classDiagram` or stops before the body can be read.
pub fn mermaid_mentions(source: &str) -> Option<Vec<crate::Mention>> {
    let src = scan(source);
    let (first, rest) = src.lines.split_first()?;
    let _header = header_rest(&first.1)?;
    let mut parser = Parser::new(src.title, Direction::Down);
    for (line, text) in rest {
        if parser.line(*line, text).is_err() {
            return None;
        }
    }
    Some(parser.names)
}

/// The first construct [`from_mermaid`] refuses by name, and its line.
/// A source that is not a class diagram, and one it accepts, are `None`.
pub fn mermaid_refusal(source: &str) -> Option<(usize, &'static str)> {
    match read(source) {
        Err(Stop::At(reason)) => Some((reason.line, reason.what)),
        _ => None,
    }
}

pub(super) struct Reason {
    pub(super) line: usize,
    pub(super) what: &'static str,
}

enum Stop {
    /// Not a class diagram. The caller leaves it to another drawer.
    Foreign,
    At(Reason),
}

fn read(source: &str) -> Result<Diagram, Stop> {
    let src = scan(source);
    if let Some(line) = src.flat {
        return Err(Stop::At(Reason {
            line,
            what: "flat namespaces",
        }));
    }
    let Some((first, rest)) = src.lines.split_first() else {
        return Err(Stop::Foreign);
    };
    let Some(header) = header_rest(&first.1) else {
        return Err(Stop::Foreign);
    };
    let mut parser = Parser::new(src.title, Direction::Down);
    if !header.is_empty() {
        parser.direction = take_direction(header, first.0).map_err(Stop::At)?;
    }
    for (line, text) in rest {
        parser.line(*line, text).map_err(Stop::At)?;
    }
    parser.finish().map_err(Stop::At)
}

struct Scanned {
    title: Option<crate::common::Text>,
    lines: Vec<(usize, String)>,
    /// `hierarchicalNamespaces: false`, which would flatten packages.
    flat: Option<usize>,
}

fn scan(source: &str) -> Scanned {
    let mut front = false;
    let mut title = None;
    let mut flat = None;
    let mut lines = Vec::new();
    for (no, raw) in source.lines().enumerate() {
        let text = raw.trim();
        if text.is_empty() {
            continue;
        }
        if text == "---" {
            front = !front;
            continue;
        }
        if front {
            if title.is_none()
                && !raw.starts_with([' ', '\t'])
                && let Some(rest) = text.strip_prefix("title:")
            {
                let value = unquote(rest.trim());
                if !value.is_empty() {
                    title = Some(text_at(&value, no));
                }
            }
            let flat_key: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            if flat_key
                .to_ascii_lowercase()
                .starts_with("hierarchicalnamespaces:false")
            {
                flat = Some(no);
            }
            continue;
        }
        if text.starts_with("%%") {
            continue;
        }
        let text = cut_comment(text);
        if !text.is_empty() {
            lines.push((no, text));
        }
    }
    Scanned { title, lines, flat }
}

/// The text after `classDiagram`, or `None` when this line is not that header.
fn header_rest(line: &str) -> Option<&str> {
    const MARK: &str = "classdiagram";
    if !line
        .get(..MARK.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(MARK))
    {
        return None;
    }
    let mut rest = &line[MARK.len()..];
    if rest
        .get(..3)
        .is_some_and(|head| head.eq_ignore_ascii_case("-v2"))
    {
        rest = &rest[3..];
    }
    if rest.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
        return None;
    }
    Some(rest.trim())
}

fn take_direction(rest: &str, line: usize) -> Result<Direction, Reason> {
    let mut parts = rest.split_whitespace();
    let Some(token) = parts.next() else {
        return Err(Reason {
            line,
            what: "an unknown line",
        });
    };
    if parts.next().is_some() {
        return Err(Reason {
            line,
            what: "an unknown line",
        });
    }
    direction_of(token, line)
}

fn direction_of(token: &str, line: usize) -> Result<Direction, Reason> {
    match token.to_ascii_lowercase().as_str() {
        "tb" | "td" => Ok(Direction::Down),
        "lr" => Ok(Direction::Right),
        "bt" => Err(Reason {
            line,
            what: "direction BT",
        }),
        "rl" => Err(Reason {
            line,
            what: "direction RL",
        }),
        _ => Err(Reason {
            line,
            what: "an unknown line",
        }),
    }
}

#[derive(Clone, Default)]
pub(super) struct PaintStyle {
    pub(super) fill: Option<String>,
    pub(super) stroke: Option<String>,
    pub(super) thickness: Option<f32>,
    pub(super) text: Option<String>,
    pub(super) dash: Option<(f32, f32)>,
}

type MemberEnd = Option<(bool, String)>;

struct Rel {
    from: Vec<usize>,
    to: Vec<usize>,
    members: [MemberEnd; 2],
    from_card: Option<String>,
    to_card: Option<String>,
    label: Option<String>,
    from_head: Head,
    to_head: Head,
    dash: Dash,
    line: usize,
}

struct ClassNote {
    name: String,
    member: MemberEnd,
    context: Vec<String>,
    body: String,
    line: usize,
}

enum Open {
    Ns { path: Vec<String>, line: usize },
    Class { key: String, line: usize },
}

struct Parser {
    root: Group,
    packages: HashMap<String, Vec<usize>>,
    classes: HashMap<String, Vec<usize>>,
    shorts: HashMap<String, Vec<String>>,
    stack: Vec<Open>,
    direction: Direction,
    rels: Vec<Rel>,
    float_notes: Vec<(String, usize)>,
    class_notes: Vec<ClassNote>,
    styles: HashMap<String, PaintStyle>,
    default_style: Option<PaintStyle>,
    attached: HashMap<String, Vec<(String, usize)>>,
    pending_css: Vec<(String, Vec<String>, String, usize)>,
    pending_direct: Vec<(String, Vec<String>, PaintStyle, usize)>,
    title: Option<crate::common::Text>,
    notes: usize,
    /// `click … href` and `link`: a class, its address and its line.
    clicks: Vec<(String, crate::text::Link, usize)>,
    /// Each class and namespace declared or used, in source order.
    names: Vec<crate::Mention>,
}

impl Parser {
    fn new(title: Option<crate::common::Text>, direction: Direction) -> Self {
        Self {
            root: Group::default(),
            packages: HashMap::new(),
            classes: HashMap::new(),
            shorts: HashMap::new(),
            stack: Vec::new(),
            direction,
            rels: Vec::new(),
            float_notes: Vec::new(),
            class_notes: Vec::new(),
            styles: HashMap::new(),
            default_style: None,
            attached: HashMap::new(),
            pending_css: Vec::new(),
            pending_direct: Vec::new(),
            title,
            notes: 0,
            clicks: Vec::new(),
            names: Vec::new(),
        }
    }

    fn ns_place(&self) -> Vec<(String, usize)> {
        self.innermost_ns()
            .into_iter()
            .map(|seg| (seg, 0))
            .collect()
    }

    fn finish(mut self) -> Result<Diagram, Reason> {
        if let Some(open) = self.stack.last() {
            let line = match open {
                Open::Ns { line, .. } | Open::Class { line, .. } => *line,
            };
            return Err(Reason {
                line,
                what: "an unclosed `{`",
            });
        }
        self.apply_styles()?;
        let rels = std::mem::take(&mut self.rels);
        for rel in rels {
            self.place(&rel)?;
        }
        let notes = std::mem::take(&mut self.class_notes);
        for note in notes {
            let path = self.resolve(&note.name, &note.context, note.line, false)?;
            let member = note.member.as_ref().and_then(|(quoted, wanted)| {
                self.node_mut(&path)
                    .members
                    .iter()
                    .position(|m| super::parse::member_is(m, *quoted, wanted))
            });
            let index = *path.last().expect("a class has a path");
            let home = path[..path.len() - 1].to_vec();
            self.group_mut(&home).notes.push(Note {
                target: index,
                member,
                side: Side::Right,
                text: text_at(&note.body, note.line),
                line: note.line,
                fill: None,
                line_color: None,
            });
        }
        // A click on a class that is not there does nothing, as in Mermaid.
        for (name, link, line) in std::mem::take(&mut self.clicks) {
            if let Ok(path) = self.resolve(&name, &[], line, false) {
                self.node_mut(&path).link = Some(link);
            }
        }
        for (text, line) in std::mem::take(&mut self.float_notes) {
            let key = format!("__note{}", self.notes);
            self.notes += 1;
            self.root.nodes.push(note_box(key, text, line));
        }
        let direction = self.direction;
        paint_direction(&mut self.root, direction);
        Ok(Diagram {
            root: self.root,
            more_pages: Vec::new(),
            frame: Frame {
                title: self.title,
                ..Frame::default()
            },
            mermaid: true,
            names: self.names,
            page_names: Vec::new(),
        })
    }

    fn line(&mut self, line: usize, text: &str) -> Result<(), Reason> {
        let text = text.trim();
        if text == "}" {
            return self.close(line);
        }
        if let Some(key) = self.class_key() {
            return self.body_line(&key, line, text);
        }
        if let Some(rest) = word(text, "classDef") {
            return self.class_def(line, rest);
        }
        if let Some(rest) = word(text, "cssClass") {
            return self.css_class(line, rest);
        }
        if let Some(rest) = word(text, "style") {
            return self.style_line(line, rest);
        }
        if let Some(click) = crate::click::click(text) {
            let place = self.ns_place();
            self.names
                .push(crate::Mention::used(&click.id, line).within(&place));
            if let Some(link) = click.link {
                self.clicks.push((click.id, link, line));
            }
            return Ok(());
        }
        if ignored(text) {
            return Ok(());
        }
        if let Some(rest) = word(text, "direction") {
            self.direction = take_direction(rest, line)?;
            return Ok(());
        }
        if let Some(rest) = word(text, "note") {
            return self.note(line, rest);
        }
        if let Some(rest) = word(text, "namespace") {
            return self.namespace(line, rest);
        }
        if let Some(rest) = word(text, "title") {
            if self.title.is_none() && !rest.is_empty() {
                self.title = Some(text_at(rest, line));
            }
            return Ok(());
        }
        if self.relation(line, text)? {
            return Ok(());
        }
        if self.annotation(line, text)? {
            return Ok(());
        }
        if let Some(rest) = word(text, "class") {
            return self.class_decl(line, rest);
        }
        if self.member_statement(line, text)? {
            return Ok(());
        }
        Err(Reason {
            line,
            what: "an unknown line",
        })
    }

    fn close(&mut self, line: usize) -> Result<(), Reason> {
        match self.stack.pop() {
            Some(_) => Ok(()),
            None => Err(Reason {
                line,
                what: "a `}`",
            }),
        }
    }

    fn class_key(&self) -> Option<String> {
        match self.stack.last() {
            Some(Open::Class { key, .. }) => Some(key.clone()),
            _ => None,
        }
    }

    fn innermost_ns(&self) -> Vec<String> {
        self.stack
            .iter()
            .rev()
            .find_map(|open| match open {
                Open::Ns { path, .. } => Some(path.clone()),
                Open::Class { .. } => None,
            })
            .unwrap_or_default()
    }

    fn body_line(&mut self, key: &str, line: usize, text: &str) -> Result<(), Reason> {
        let (text, close) = split_close(text);
        if !text.is_empty() {
            let path = self.classes.get(key).cloned().ok_or(Reason {
                line,
                what: "an unknown class",
            })?;
            self.add_parts(&path, text, line)?;
        }
        if close {
            self.pop_class(line)?;
        }
        Ok(())
    }

    fn pop_class(&mut self, line: usize) -> Result<(), Reason> {
        match self.stack.pop() {
            Some(Open::Class { .. }) => Ok(()),
            Some(other) => {
                self.stack.push(other);
                Err(Reason {
                    line,
                    what: "a `}`",
                })
            }
            None => Err(Reason {
                line,
                what: "a `}`",
            }),
        }
    }

    fn class_decl(&mut self, line: usize, rest: &str) -> Result<(), Reason> {
        let decl = parse_decl(rest, line)?;
        let ns = self.innermost_ns();
        let place = self.ns_place();
        self.names.push(
            crate::Mention::declared(&decl.short, decl.label.as_deref().unwrap_or(""), line)
                .within(&place),
        );
        let path = self.ensure_class(&ns, &decl.short, decl.label, &decl.generic, line)?;
        self.add_stereotypes(&path, &decl.stereotypes, line);
        let full = self.full_key(&path).expect("the class was just stored");
        for css in decl.css {
            self.attached
                .entry(full.clone())
                .or_default()
                .push((css, line));
        }
        if let Some(body) = decl.inline {
            self.add_parts(&path, &body, line)?;
        }
        if decl.open {
            self.stack.push(Open::Class { key: full, line });
        }
        Ok(())
    }

    fn annotation(&mut self, line: usize, text: &str) -> Result<bool, Reason> {
        let Some(inner) = text.trim().strip_prefix("<<") else {
            return Ok(false);
        };
        let Some(end) = inner.find(">>") else {
            return Err(Reason {
                line,
                what: "an unknown line",
            });
        };
        let stereo = inner[..end].trim();
        let after = inner[end + 2..].trim();
        if stereo.is_empty() || after.is_empty() {
            return Err(Reason {
                line,
                what: "an unknown line",
            });
        }
        let decl = parse_decl(after, line)?;
        if decl.inline.is_some() || decl.open {
            return Err(Reason {
                line,
                what: "an unknown line",
            });
        }
        let ns = self.innermost_ns();
        let place = self.ns_place();
        self.names.push(
            crate::Mention::declared(&decl.short, decl.label.as_deref().unwrap_or(""), line)
                .within(&place),
        );
        let path = self.ensure_class(&ns, &decl.short, decl.label, &decl.generic, line)?;
        let mut stereotypes = vec![stereo.to_owned()];
        stereotypes.extend(decl.stereotypes);
        self.add_stereotypes(&path, &stereotypes, line);
        Ok(true)
    }

    fn member_statement(&mut self, line: usize, text: &str) -> Result<bool, Reason> {
        let (left, member) = split_colon_label(text);
        let Some(member) = member else {
            return Ok(false);
        };
        if left.is_empty() || member.is_empty() || left.chars().any(char::is_whitespace) {
            return Ok(false);
        }
        let name = bare_name(left);
        let ns = self.innermost_ns();
        let place = self.ns_place();
        self.names
            .push(crate::Mention::used(&name, line).within(&place));
        let path = self.resolve(&name, &ns, line, true)?;
        if let Some(stereo) = stereo_inner(member) {
            self.add_stereotypes(&path, &[stereo], line);
        } else {
            for part in split_semi(member) {
                self.add_member(&path, member_of(part, line)?);
            }
        }
        Ok(true)
    }

    fn relation(&mut self, line: usize, text: &str) -> Result<bool, Reason> {
        let Some((at, token)) = find_rel(text) else {
            return Ok(false);
        };
        if token == "()--" || token == "--()" {
            return Err(Reason {
                line,
                what: "a lollipop",
            });
        }
        let (from_head, to_head, dash) = heads(token).ok_or(Reason {
            line,
            what: "an unknown line",
        })?;
        let (from_name, from_member, from_card) = split_left(text[..at].trim()).ok_or(Reason {
            line,
            what: "an unknown line",
        })?;
        let (to_name, to_member, to_card, label) = split_right(text[at + token.len()..].trim())
            .ok_or(Reason {
                line,
                what: "an unknown line",
            })?;
        let ns = self.innermost_ns();
        let place = self.ns_place();
        self.names
            .push(crate::Mention::used(&from_name, line).within(&place));
        self.names
            .push(crate::Mention::used(&to_name, line).within(&place));
        let from = self.resolve(&from_name, &ns, line, true)?;
        let to = self.resolve(&to_name, &ns, line, true)?;
        self.rels.push(Rel {
            from,
            to,
            members: [from_member, to_member],
            from_card,
            to_card,
            label,
            from_head,
            to_head,
            dash,
            line,
        });
        Ok(true)
    }

    fn note(&mut self, line: usize, rest: &str) -> Result<(), Reason> {
        let (target, rest) = if let Some(rest) = word(rest, "for") {
            let (raw, after) = take_note_ref(rest).ok_or(Reason {
                line,
                what: "an unknown line",
            })?;
            let (name, member) = split_member(raw).ok_or(Reason {
                line,
                what: "an unknown line",
            })?;
            (Some((name, member)), after)
        } else {
            (None, rest)
        };
        let (body, after) = quoted(rest.trim()).ok_or(Reason {
            line,
            what: "an unknown line",
        })?;
        if !after.is_empty() {
            return Err(Reason {
                line,
                what: "an unknown line",
            });
        }
        if let Some((name, member)) = target {
            let place = self.ns_place();
            self.names
                .push(crate::Mention::used(&name, line).within(&place));
            self.class_notes.push(ClassNote {
                name,
                member,
                context: self.innermost_ns(),
                body,
                line,
            });
        } else if !body.is_empty() {
            self.float_notes.push((body, line));
        }
        Ok(())
    }

    fn namespace(&mut self, line: usize, rest: &str) -> Result<(), Reason> {
        let mut rest = rest.trim().to_owned();
        let mut segments = Vec::new();
        loop {
            let (seg, after) = take_ident(&rest).ok_or(Reason {
                line,
                what: "an unknown line",
            })?;
            segments.push(seg);
            rest = after.trim_start().to_owned();
            if let Some(after) = rest.strip_prefix('.') {
                rest = after.trim_start().to_owned();
                continue;
            }
            break;
        }
        let mut label = None;
        if rest.starts_with('[') {
            let (text, after) = bracket_label(&rest, line)?;
            label = Some(text);
            rest = after;
        }
        let mut full = self.innermost_ns();
        let base_len = full.len();
        full.extend(segments);
        for i in base_len..full.len() {
            let parent_place: Vec<(String, usize)> =
                full[..i].iter().map(|s| (s.clone(), 0)).collect();
            let shown = if i + 1 == full.len() {
                label.as_deref().unwrap_or("")
            } else {
                ""
            };
            self.names
                .push(crate::Mention::declared(&full[i], shown, line).within(&parent_place));
        }
        self.ensure_packages(&full, label, line)?;
        let rest = rest.trim();
        if rest == "{" {
            self.stack.push(Open::Ns { path: full, line });
            return Ok(());
        }
        if let Some(inner) = rest.strip_prefix('{') {
            let inner = inner.trim();
            if inner == "}" {
                return Ok(());
            }
        }
        Err(Reason {
            line,
            what: "an unknown line",
        })
    }

    fn class_def(&mut self, line: usize, rest: &str) -> Result<(), Reason> {
        let mut rest = rest.trim().trim_end_matches(';').trim();
        let mut names = Vec::new();
        let props = loop {
            if rest.is_empty() {
                return Err(Reason {
                    line,
                    what: "a style",
                });
            }
            let token = rest.split_whitespace().next().unwrap_or(rest);
            if token.contains(':') {
                break rest;
            }
            for name in token.trim_end_matches(',').split(',') {
                let name = name.trim().trim_end_matches(';');
                if !name.is_empty() {
                    names.push(name.to_owned());
                }
            }
            rest = rest[token.len()..].trim_start();
        };
        if names.is_empty() {
            return Err(Reason {
                line,
                what: "a style",
            });
        }
        let style = paint_style(props, line)?;
        for name in names {
            if name == "default" {
                self.default_style = Some(style.clone());
            } else {
                self.styles.insert(name, style.clone());
            }
        }
        Ok(())
    }

    fn css_class(&mut self, line: usize, rest: &str) -> Result<(), Reason> {
        let rest = rest.trim().trim_end_matches(';').trim();
        let (ids, after) = if let Some((text, after)) = quoted(rest) {
            (text, after)
        } else {
            take_ref(rest).ok_or(Reason {
                line,
                what: "a style",
            })?
        };
        let style_name = after.split_whitespace().next().ok_or(Reason {
            line,
            what: "a style",
        })?;
        if after.split_whitespace().nth(1).is_some() {
            return Err(Reason {
                line,
                what: "a style",
            });
        }
        let style_name = style_name.trim_end_matches(';').to_owned();
        let context = self.innermost_ns();
        let place = self.ns_place();
        for id in ids.split(',') {
            let id = id.trim();
            if id.is_empty() {
                continue;
            }
            let bare = bare_name(id);
            self.names
                .push(crate::Mention::used(&bare, line).within(&place));
            self.pending_css
                .push((bare, context.clone(), style_name.clone(), line));
        }
        Ok(())
    }

    fn style_line(&mut self, line: usize, rest: &str) -> Result<(), Reason> {
        let (name, props) = take_ref(rest.trim()).ok_or(Reason {
            line,
            what: "a style",
        })?;
        if props.is_empty() {
            return Err(Reason {
                line,
                what: "a style",
            });
        }
        let style = paint_style(props, line)?;
        let place = self.ns_place();
        self.names
            .push(crate::Mention::used(&name, line).within(&place));
        self.pending_direct
            .push((name, self.innermost_ns(), style, line));
        Ok(())
    }

    fn apply_styles(&mut self) -> Result<(), Reason> {
        let mut ink: HashMap<String, PaintStyle> = HashMap::new();
        if let Some(style) = &self.default_style {
            for key in self.classes.keys() {
                lay(ink.entry(key.clone()).or_default(), style);
            }
        }
        let attached = std::mem::take(&mut self.attached);
        for (key, names) in attached {
            for (name, line) in names {
                let Some(style) = self.styles.get(&name) else {
                    return Err(Reason {
                        line,
                        what: "a style",
                    });
                };
                lay(ink.entry(key.clone()).or_default(), style);
            }
        }
        let pending_css = std::mem::take(&mut self.pending_css);
        for (name, context, style_name, line) in pending_css {
            let path = self.resolve(&name, &context, line, false)?;
            let key = self.full_key(&path).ok_or(Reason {
                line,
                what: "an unknown class",
            })?;
            let Some(style) = self.styles.get(&style_name) else {
                return Err(Reason {
                    line,
                    what: "a style",
                });
            };
            lay(ink.entry(key).or_default(), style);
        }
        let pending_direct = std::mem::take(&mut self.pending_direct);
        for (name, context, style, line) in pending_direct {
            let path = self.resolve(&name, &context, line, false)?;
            let key = self.full_key(&path).ok_or(Reason {
                line,
                what: "an unknown class",
            })?;
            lay(ink.entry(key).or_default(), &style);
        }
        for (key, style) in ink {
            let Some(path) = self.classes.get(&key).cloned() else {
                continue;
            };
            let node = self.node_mut(&path);
            if style.fill.is_some() {
                node.fill = style.fill;
            }
            if style.stroke.is_some() {
                node.line_color = style.stroke;
            }
            if style.thickness.is_some() {
                node.thickness = style.thickness;
            }
            if style.text.is_some() {
                node.text_color.clone_from(&style.text);
            }
            if style.dash.is_some() {
                node.border_dash = style.dash;
            }
        }
        Ok(())
    }

    fn resolve(
        &mut self,
        written: &str,
        context: &[String],
        line: usize,
        create: bool,
    ) -> Result<Vec<usize>, Reason> {
        let written = written.trim();
        if written.is_empty() {
            return Err(Reason {
                line,
                what: "an unknown line",
            });
        }
        if let Some((ns, short)) = dotted(written) {
            let full = format!("{}.{}", ns.join("."), short);
            if let Some(path) = self.classes.get(&full).cloned() {
                return Ok(path);
            }
            if !create {
                return Err(Reason {
                    line,
                    what: "an unknown class",
                });
            }
            return self.ensure_class(&ns, &short, None, "", line);
        }
        if !context.is_empty() {
            let full = format!("{}.{}", context.join("."), written);
            if let Some(path) = self.classes.get(&full).cloned() {
                return Ok(path);
            }
        }
        if let Some(path) = self.classes.get(written).cloned() {
            return Ok(path);
        }
        let hits = self.shorts.get(written).cloned().unwrap_or_default();
        match (hits.len(), create) {
            (1, _) => Ok(self.classes[&hits[0]].clone()),
            (0, true) => self.ensure_class(context, written, None, "", line),
            (0, false) => Err(Reason {
                line,
                what: "an unknown class",
            }),
            _ => Err(Reason {
                line,
                what: "an ambiguous class name",
            }),
        }
    }

    fn ensure_class(
        &mut self,
        ns: &[String],
        short: &str,
        label: Option<String>,
        generic: &str,
        line: usize,
    ) -> Result<Vec<usize>, Reason> {
        let full = if ns.is_empty() {
            short.to_owned()
        } else {
            format!("{}.{}", ns.join("."), short)
        };
        let display = match &label {
            Some(label) => label.clone(),
            None if !generic.is_empty() => format!("{short}{}", angled(generic)),
            None => short.to_owned(),
        };
        if let Some(path) = self.classes.get(&full).cloned() {
            let node = self.node_mut(&path);
            let plain = node.label.value == short;
            if label.is_some() || (!generic.is_empty() && plain) {
                node.label = text_at(&display, line);
            }
            return Ok(path);
        }
        let home = if ns.is_empty() {
            Vec::new()
        } else {
            self.ensure_packages(ns, None, line)?;
            self.packages.get(&ns.join(".")).cloned().ok_or(Reason {
                line,
                what: "an unknown line",
            })?
        };
        let index = self.group(&home).nodes.len();
        self.group_mut(&home).nodes.push(Element {
            key: short.to_owned(),
            label: text_at(&display, line),
            stereotypes: Vec::new(),
            members: Vec::new(),
            shape: Shape::Class,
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
        let mut path = home;
        path.push(index);
        self.classes.insert(full.clone(), path.clone());
        self.shorts.entry(short.to_owned()).or_default().push(full);
        Ok(path)
    }

    fn ensure_packages(
        &mut self,
        segments: &[String],
        label: Option<String>,
        line: usize,
    ) -> Result<(), Reason> {
        let mut parent = Vec::new();
        for (i, seg) in segments.iter().enumerate() {
            let key = segments[..=i].join(".");
            if let Some(path) = self.packages.get(&key).cloned() {
                if i + 1 == segments.len()
                    && let Some(label) = &label
                {
                    let node = self.node_mut(&path);
                    if node.label.value == node.key {
                        node.label = text_at(label, line);
                    }
                }
                parent = path;
                continue;
            }
            let display = if i + 1 == segments.len() {
                label.clone().unwrap_or_else(|| seg.clone())
            } else {
                seg.clone()
            };
            let index = self.group(&parent).nodes.len();
            let element = Element {
                key: seg.clone(),
                label: text_at(&display, line),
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
                explicit: true,
                composite: true,
                children: Group {
                    direction: self.direction,
                    ..Group::default()
                },
                link: None,
                hidden: false,
                spot: None,
                line,
            };
            self.group_mut(&parent).nodes.push(element);
            let mut path = parent.clone();
            path.push(index);
            self.packages.insert(key, path.clone());
            parent = path;
        }
        Ok(())
    }

    fn add_parts(&mut self, path: &[usize], body: &str, line: usize) -> Result<(), Reason> {
        let path = path.to_vec();
        for piece in body.split('\n') {
            for part in split_semi(piece) {
                if let Some(stereo) = stereo_inner(part) {
                    self.add_stereotypes(&path, &[stereo], line);
                } else {
                    self.add_member(&path, member_of(part, line)?);
                }
            }
        }
        Ok(())
    }

    fn add_member(&mut self, path: &[usize], member: Member) {
        self.node_mut(path).members.push(member);
    }

    fn add_stereotypes(&mut self, path: &[usize], stereotypes: &[String], line: usize) {
        let shape = richer(self.node_mut(path).shape, shape_of(stereotypes));
        let node = self.node_mut(path);
        node.shape = shape;
        for stereo in stereotypes {
            if !node
                .stereotypes
                .iter()
                .any(|have| have.value.eq_ignore_ascii_case(stereo))
            {
                node.stereotypes.push(text_at(stereo, line));
            }
        }
    }

    fn place(&mut self, rel: &Rel) -> Result<(), Reason> {
        let find_member = |s: &mut Self, path: &[usize], end: &MemberEnd| {
            let (quoted, wanted) = end.as_ref()?;
            s.node_mut(path)
                .members
                .iter()
                .position(|m| super::parse::member_is(m, *quoted, wanted))
        };
        let members = [
            find_member(self, &rel.from, &rel.members[0]),
            find_member(self, &rel.to, &rel.members[1]),
        ];
        let link = |from: usize, to: usize| Link {
            from,
            to,
            label: rel.label.as_deref().map(|text| text_at(text, rel.line)),
            from_card: rel.from_card.as_deref().map(|text| text_at(text, rel.line)),
            to_card: rel.to_card.as_deref().map(|text| text_at(text, rel.line)),
            from_head: rel.from_head,
            to_head: rel.to_head,
            color: None,
            dash: rel.dash,
            bold: false,
            hidden: false,
            level: None,
            line: rel.line,
            label_before: None,
            note: None,
            members,
            style: Default::default(),
            qualifiers: [None, None],
        };
        let from = &rel.from;
        let to = &rel.to;
        if from.is_empty() || to.is_empty() {
            return Err(Reason {
                line: rel.line,
                what: "an unknown line",
            });
        }
        if from == to {
            let index = *from.last().expect("a class has a path");
            self.group_mut(&from[..from.len() - 1])
                .edges
                .push(link(index, index));
            return Ok(());
        }
        let home = from.len() - 1;
        if to.len() == from.len() && to[..home] == from[..home] {
            let from_i = *from.last().expect("a class has a path");
            let to_i = *to.last().expect("a class has a path");
            self.group_mut(&from[..home]).edges.push(link(from_i, to_i));
            return Ok(());
        }
        let Some((depth, a, b)) = holding(from, to) else {
            return Err(Reason {
                line: rel.line,
                what: "a line between a box and something inside it",
            });
        };
        self.group_mut(&from[..depth]).crossings.push(Crossing {
            from: from[depth..].to_vec(),
            to: to[depth..].to_vec(),
            arrow: link(a, b),
        });
        Ok(())
    }

    fn full_key(&self, path: &[usize]) -> Option<String> {
        self.classes
            .iter()
            .find(|(_, found)| found.as_slice() == path)
            .map(|(key, _)| key.clone())
    }

    fn group(&self, path: &[usize]) -> &Group {
        let mut group = &self.root;
        for &index in path {
            group = &group.nodes[index].children;
        }
        group
    }

    fn group_mut(&mut self, path: &[usize]) -> &mut Group {
        let mut group = &mut self.root;
        for &index in path {
            group = &mut group.nodes[index].children;
        }
        group
    }

    fn node_mut(&mut self, path: &[usize]) -> &mut Element {
        let (last, home) = path.split_last().expect("a class has a path");
        &mut self.group_mut(home).nodes[*last]
    }
}

fn paint_direction(group: &mut Group, direction: Direction) {
    group.direction = direction;
    for node in &mut group.nodes {
        if node.composite {
            paint_direction(&mut node.children, direction);
        }
    }
}

fn note_box(key: String, text: String, line: usize) -> Element {
    Element {
        key,
        label: text_at(&text, line),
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
    }
}

pub(super) fn lay(slot: &mut PaintStyle, style: &PaintStyle) {
    if style.fill.is_some() {
        slot.fill.clone_from(&style.fill);
    }
    if style.stroke.is_some() {
        slot.stroke.clone_from(&style.stroke);
    }
    if style.thickness.is_some() {
        slot.thickness = style.thickness;
    }
    if style.text.is_some() {
        slot.text.clone_from(&style.text);
    }
    if style.dash.is_some() {
        slot.dash = style.dash;
    }
}

struct Decl {
    short: String,
    generic: String,
    label: Option<String>,
    stereotypes: Vec<String>,
    css: Vec<String>,
    inline: Option<String>,
    open: bool,
}
