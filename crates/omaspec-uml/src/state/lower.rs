//! A Mermaid state diagram, as [`super::mermaid::read`] reads it, lowered
//! into the engine's state diagram: the tree PlantUML's state diagrams
//! are parsed into. One drawer then draws both, as one draws sequence and
//! class diagrams of either language.
//!
//! Mermaid lists every state with the state it sits in and its region;
//! here each composite holds its own container, split into regions side
//! by side where `--` divides it (PlantUML's `||`), and a transition between containers is a crossing of
//! the container that holds both ends. Mermaid lays the whole diagram out
//! in one direction; every container takes it. Classes and `style` lines
//! become the state's colors, and what the tree has no field for (the
//! width of a border, the color of the words) a stereotype of the state's
//! own with its skinparams.

use std::collections::HashMap;

use super::mermaid::{self, Chart};
use super::{
    Container, Crossing, Dash, Diagram, Direction, Kind, Node, Note, Side, Split, Transition,
};
use crate::common::{Frame, Skinparam, Text};
use crate::graph::across::holding;

/// A Mermaid state diagram as the engine's state diagram; `None` when
/// [`mermaid::read`] does not read it.
pub fn from_mermaid(source: &str) -> Option<Diagram> {
    let chart = mermaid::read(source)?;
    let (direction, mirrored) = match chart.direction {
        None | Some(mermaid::Direction::Down) => (Direction::Down, false),
        Some(mermaid::Direction::Up) => (Direction::Down, true),
        Some(mermaid::Direction::Right) => (Direction::Right, false),
        Some(mermaid::Direction::Left) => (Direction::Right, true),
    };
    let mut lowering = Lowering {
        chart: &chart,
        direction,
        mirrored,
        paths: vec![Vec::new(); chart.states.len()],
        frame: Frame {
            title: crate::front_title(source).map(|(no, title)| text(&title, no)),
            ..Frame::default()
        },
        looks: looks(&chart),
    };
    let mut root = lowering.container(None, &mut Vec::new());
    for t in &chart.transitions {
        let (from, to) = (&lowering.paths[t.from], &lowering.paths[t.to]);
        let mut arrow = Transition {
            from: 0,
            to: 0,
            label: (!t.label.is_empty()).then(|| text(&t.label, t.line)),
            color: None,
            dash: Dash::Solid,
            bold: false,
            line: t.line,
            label_before: None,
            toward: None,
            weight: None,
            note: None,
            note_color: None,
        };
        let (home, rest) = from.split_at(from.len().checked_sub(1)?);
        if to.len() == from.len() && to.starts_with(home) {
            arrow.from = rest[0];
            arrow.to = *to.last()?;
            container_mut(&mut root, home)?.edges.push(arrow);
            continue;
        }
        // A state and one inside it: the container around the outer one
        // holds it, and it runs to that state's title or from it.
        let (depth, a, b) = holding(from, to)?;
        arrow.from = a;
        arrow.to = b;
        let crossing = Crossing {
            from: from[depth..].to_vec(),
            to: to[depth..].to_vec(),
            arrow,
        };
        container_mut(&mut root, &from[..depth])?
            .crossings
            .push(crossing);
    }
    for note in &chart.notes {
        let path = &lowering.paths[note.target];
        let (home, at) = path.split_at(path.len().checked_sub(1)?);
        container_mut(&mut root, home)?.notes.push(Note {
            target: at[0],
            side: match note.side {
                mermaid::Side::Left => Side::Left,
                mermaid::Side::Right => Side::Right,
            },
            text: text(&note.text, note.line),
            line: note.line,
            color: None,
        });
    }
    Some(Diagram {
        root,
        frame: lowering.frame,
        names: chart.names.clone(),
        activity: false,
        mermaid: true,
    })
}

struct Lowering<'a> {
    chart: &'a Chart,
    direction: Direction,
    mirrored: bool,
    /// Each state's path from the top: its index in each container on the
    /// way, a region counting as a node.
    paths: Vec<Vec<usize>>,
    frame: Frame,
    /// Each state's own look, by its index.
    looks: HashMap<usize, Look>,
}

impl Lowering<'_> {
    /// The container of the state `parent` (the diagram for `None`), at
    /// `path`: its states, or its regions when `--` divides it.
    fn container(&mut self, parent: Option<usize>, path: &mut Vec<usize>) -> Container {
        let mut members: Vec<usize> = (0..self.chart.states.len())
            .filter(|&i| self.chart.states[i].parent == parent)
            .collect();
        // In the order they were named there: a state that moved in comes
        // where it moved.
        members.sort_by_key(|&i| self.chart.states[i].order);
        let mut regions: Vec<usize> = members
            .iter()
            .map(|&i| self.chart.states[i].region)
            .collect();
        regions.sort_unstable();
        regions.dedup();
        let mut container = Container {
            direction: self.direction,
            mirrored: self.mirrored,
            ..Container::default()
        };
        if regions.len() < 2 {
            self.fill(&mut container, &members, path);
            return container;
        }
        // Mermaid draws the regions of `--` side by side.
        container.split = Some(Split::Beside);
        for (at, region) in regions.into_iter().enumerate() {
            let held: Vec<usize> = members
                .iter()
                .copied()
                .filter(|&i| self.chart.states[i].region == region)
                .collect();
            let line = held.first().map_or(0, |&i| self.chart.states[i].line);
            let mut inner = Container {
                direction: self.direction,
                mirrored: self.mirrored,
                ..Container::default()
            };
            path.push(at);
            self.fill(&mut inner, &held, path);
            path.pop();
            container.nodes.push(Node {
                kind: Kind::Region,
                composite: true,
                children: inner,
                ..marker(Kind::Region, line)
            });
        }
        container
    }

    fn fill(&mut self, container: &mut Container, members: &[usize], path: &mut Vec<usize>) {
        for (at, &i) in members.iter().enumerate() {
            path.push(at);
            self.paths[i] = path.clone();
            let children = if self.chart.states[i].composite {
                self.container(Some(i), path)
            } else {
                Container::default()
            };
            container.nodes.push(self.node(i, children));
            path.pop();
        }
    }

    fn node(&mut self, i: usize, children: Container) -> Node {
        let s = &self.chart.states[i];
        let kind = match s.kind {
            mermaid::Kind::State => Kind::State,
            mermaid::Kind::Start => Kind::Start,
            mermaid::Kind::End => Kind::End,
            mermaid::Kind::Choice => Kind::Choice,
            mermaid::Kind::Fork => Kind::Fork,
            mermaid::Kind::Join => Kind::Join,
        };
        let mut node = match kind {
            Kind::Start | Kind::End => marker(kind, s.line),
            Kind::Fork | Kind::Join => Node {
                key: s.id.clone(),
                ..marker(kind, s.line)
            },
            // A choice shows its label alone (`state "x" as c <<choice>>`),
            // never its name.
            Kind::Choice => Node {
                key: s.id.clone(),
                label: text(s.label.as_deref().unwrap_or_default(), s.line),
                ..marker(kind, s.line)
            },
            _ => Node {
                key: s.id.clone(),
                label: text(s.label.as_deref().unwrap_or(&s.id), s.line),
                description: s.descriptions.iter().map(|d| text(d, s.line)).collect(),
                ..marker(kind, s.line)
            },
        };
        node.composite = s.composite;
        node.children = children;
        if let Some(look) = self.looks.get(&i) {
            node.fill.clone_from(&look.fill);
            node.line_color.clone_from(&look.stroke);
            if look.dashed {
                node.border_dash = Dash::Dashed;
            }
            if look.width.is_some() || look.color.is_some() {
                let name = format!("mermaid-style-{i}");
                let mut add = |key: &str, value: &str| {
                    self.frame.skinparams.push(Skinparam {
                        key: format!("{key}<<{name}>>"),
                        value: value.to_owned(),
                        line: s.line,
                        declared: None,
                    });
                };
                if let Some(width) = &look.width {
                    add("StateBorderThickness", width);
                }
                if let Some(color) = &look.color {
                    add("StateFontColor", color);
                }
                node.stereotype = Some(name);
            }
        }
        node
    }
}

fn marker(kind: Kind, line: usize) -> Node {
    Node {
        key: String::new(),
        label: Text {
            value: String::new(),
            line,
            col: None,
        },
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

fn container_mut<'a>(root: &'a mut Container, path: &[usize]) -> Option<&'a mut Container> {
    let mut here = root;
    for &at in path {
        here = &mut here.nodes.get_mut(at)?.children;
    }
    Some(here)
}

/// A state's colors from its classes and its `style` lines, in the order
/// Mermaid applies them: the classes as given, then the styles.
#[derive(Default)]
struct Look {
    fill: Option<String>,
    stroke: Option<String>,
    width: Option<String>,
    color: Option<String>,
    dashed: bool,
}

fn looks(chart: &Chart) -> HashMap<usize, Look> {
    let by_id: HashMap<&str, usize> = chart
        .states
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.id.is_empty())
        .map(|(i, s)| (s.id.as_str(), i))
        .collect();
    let mut styles: HashMap<usize, Vec<&str>> = HashMap::new();
    for (id, class) in &chart.classes {
        let def = chart
            .class_defs
            .iter()
            .rev()
            .find(|(name, _)| name == class);
        if let (Some(&i), Some((_, style))) = (by_id.get(id.as_str()), def) {
            styles.entry(i).or_default().push(style);
        }
    }
    for (id, style) in &chart.styles {
        if let Some(&i) = by_id.get(id.as_str()) {
            styles.entry(i).or_default().push(style);
        }
    }
    styles
        .into_iter()
        .map(|(i, list)| {
            let mut look = Look::default();
            for style in list {
                for part in style.split(',') {
                    let Some((key, value)) = part.split_once(':') else {
                        continue;
                    };
                    let (key, value) = (key.trim(), value.trim());
                    if value.is_empty() {
                        continue;
                    }
                    let color = || {
                        if value.eq_ignore_ascii_case("none") {
                            "transparent".to_owned()
                        } else {
                            value.to_owned()
                        }
                    };
                    match key {
                        "fill" => look.fill = Some(color()),
                        "stroke" => look.stroke = Some(color()),
                        "stroke-width" => {
                            look.width = Some(value.trim_end_matches("px").trim().to_owned());
                        }
                        "color" => look.color = Some(color()),
                        "stroke-dasharray" => {
                            look.dashed = !value.eq_ignore_ascii_case("none") && value != "0";
                        }
                        _ => {}
                    }
                }
            }
            (i, look)
        })
        .collect()
}

/// Words as Mermaid writes them, in the engine's markup: `<br>` breaks
/// the line, `<hr>` draws a horizontal rule (`<hr>` on its own line),
/// `<b>` and `<i>` (`<strong>`, `<em>`) are bold and italic, other tags
/// go, entity codes (`#quot;`, `&amp;`, `#9829;`) are their characters,
/// and what is markup to PlantUML (`**`, `//`, `--`, `""`, `__`,
/// `<color>`, `[[…]]`, `\n`) is drawn as it stands.
pub(crate) fn text(raw: &str, line: usize) -> Text {
    Text {
        value: markup(raw),
        line,
        col: None,
    }
}

fn markup(raw: &str) -> String {
    let mut out = String::new();
    let mut color_tags: Vec<String> = Vec::new();
    let mut after_hr = false;
    let mut rest = raw;
    let flush_hr = |out: &mut String, after_hr: &mut bool| {
        if *after_hr {
            out.push('\n');
            *after_hr = false;
        }
    };
    while let Some(c) = rest.chars().next() {
        if after_hr && matches!(c, ' ' | '\t') {
            rest = &rest[c.len_utf8()..];
            continue;
        }
        if c == '<'
            && rest[1..].starts_with(|ch: char| ch.is_ascii_alphabetic() || ch == '/')
            && let Some(close) = rest.find('>')
        {
            let inner = rest[1..close].trim();
            let (closing, body) = match inner.strip_prefix('/') {
                Some(after) => (true, after.trim()),
                None => (false, inner),
            };
            let name_len = body
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric())
                .count();
            let after = &body[name_len..];
            let valid_sep = after.is_empty() || after.starts_with(['/', ' ', '\t', ':', '=']);
            if name_len > 0 && body.as_bytes()[0].is_ascii_alphabetic() && valid_sep {
                let name = body[..name_len].to_ascii_lowercase();
                if closing {
                    match name.as_str() {
                        "b" | "strong" => {
                            flush_hr(&mut out, &mut after_hr);
                            out.push_str("**");
                        }
                        "i" | "em" => {
                            flush_hr(&mut out, &mut after_hr);
                            out.push_str("//");
                        }
                        _ => {
                            if let Some(pos) = color_tags.iter().rposition(|t| *t == name) {
                                color_tags.remove(pos);
                                flush_hr(&mut out, &mut after_hr);
                                out.push_str("</color>");
                            }
                        }
                    }
                } else {
                    let arg = after.trim_end().trim_end_matches('/').trim();
                    match name.as_str() {
                        "br" => {
                            out.push('\n');
                            after_hr = false;
                        }
                        "hr" => {
                            while out.ends_with([' ', '\t']) {
                                out.pop();
                            }
                            if !out.is_empty() && !out.ends_with('\n') {
                                out.push('\n');
                            }
                            out.push_str("<hr>");
                            after_hr = true;
                        }
                        "b" | "strong" => {
                            flush_hr(&mut out, &mut after_hr);
                            out.push_str("**");
                        }
                        "i" | "em" => {
                            flush_hr(&mut out, &mut after_hr);
                            out.push_str("//");
                        }
                        "color" | "font" | "span" => {
                            if let Some(color) = tag_color(&name, arg) {
                                flush_hr(&mut out, &mut after_hr);
                                out.push_str(&format!("<color:{color}>"));
                                color_tags.push(name);
                            }
                        }
                        _ => {}
                    }
                }
                rest = &rest[close + 1..];
                continue;
            }
        }
        if c == '\n' {
            after_hr = false;
        } else {
            flush_hr(&mut out, &mut after_hr);
        }
        if let Some((decoded, len)) = entity(rest) {
            escape(decoded, &mut out);
            rest = &rest[len..];
            continue;
        }
        escape(c, &mut out);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Extracts a valid color from `<color:…>`, `<font color=…>`, or `<span style="color:…">`.
fn tag_color(name: &str, arg: &str) -> Option<crate::Color> {
    let raw = match name {
        "color" => arg
            .trim_start_matches([':', '=', ' ', '\t'])
            .trim()
            .trim_matches(['"', '\''])
            .trim(),
        "font" => html_attr(arg, "color")?.trim(),
        "span" => html_attr(arg, "style")?.split(';').find_map(|decl| {
            let (prop, val) = decl.split_once(':')?;
            prop.trim()
                .eq_ignore_ascii_case("color")
                .then(|| val.trim())
        })?,
        _ => return None,
    };
    crate::color::parse(raw).ok().flatten()
}

fn html_attr<'a>(attrs: &'a str, wanted: &str) -> Option<&'a str> {
    let mut rest = attrs.trim();
    while let Some(sep) = rest.find(['=', ':']) {
        let key = rest[..sep].trim();
        let after = rest[sep + 1..].trim_start();
        let (value, next) = match after.chars().next() {
            Some(q @ ('"' | '\'')) => match after[1..].find(q) {
                Some(end) => (&after[1..1 + end], &after[2 + end..]),
                None => (&after[1..], ""),
            },
            _ => {
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                (&after[..end], &after[end..])
            }
        };
        if key.eq_ignore_ascii_case(wanted) {
            return Some(value);
        }
        rest = next.trim_start();
    }
    None
}

/// `c` as written: a character the engine reads as markup gets its `~`,
/// and a `~` is written by its code, which no `~` before it could start a
/// wavy line with.
fn escape(c: char, out: &mut String) {
    if c == '~' {
        out.push_str("<U+007E>");
        return;
    }
    if matches!(c, '*' | '/' | '"' | '-' | '_' | '<' | '[' | '\\') {
        out.push('~');
    }
    out.push(c);
}

/// The character an entity code at the start of `rest` stands for, and
/// its length: Mermaid's `#name;` and `#123;`, and HTML's `&name;` and
/// `&#123;`.
fn entity(rest: &str) -> Option<(char, usize)> {
    let lead = rest.chars().next()?;
    if lead != '#' && lead != '&' {
        return None;
    }
    let end = rest[..rest.len().min(12)].find(';')?;
    let body = rest[1..end].trim_start_matches('#');
    let c = match body {
        "quot" => '"',
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        digits if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) => {
            char::from_u32(digits.parse().ok()?)?
        }
        _ => return None,
    };
    Some((c, end + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lowered(source: &str) -> Diagram {
        from_mermaid(source).unwrap_or_else(|| panic!("not read: {source}"))
    }

    /// REQ-149: a choice's label (`state "Some::call()" as one <<choice>>`)
    /// stands beside its diamond, as Mermaid shows it, where it had stood
    /// in the picture's source alone; a choice without one shows no name,
    /// and PlantUML's shows none.
    #[test]
    fn a_labelled_choice_shows_its_label() {
        let d = lowered(
            "stateDiagram-v2\n  state \"Some::call()\" as one <<choice>>\n  state pick <<choice>>\n  [*] --> one\n  one --> pick\n  pick --> A\n",
        );
        let svg = crate::state::draw(&d).unwrap();
        assert!(svg.contains(">Some::call()</tspan>"), "{svg}");
        assert!(!svg.contains(">pick</tspan>"), "{svg}");
        let plantuml = crate::render(
            "@startuml\nstate \"Some::call()\" as one <<choice>>\n[*] --> one\none --> A\n@enduml\n",
        )
        .unwrap();
        assert!(!plantuml.contains(">Some::call()</tspan>"), "{plantuml}");
    }

    fn keys(container: &Container) -> Vec<&str> {
        container.nodes.iter().map(|n| n.key.as_str()).collect()
    }

    #[test]
    fn states_nest_and_regions_split_their_state() {
        let d = lowered(
            "stateDiagram-v2\n[*] --> A\nstate A {\n  [*] --> B\n  --\n  [*] --> C\n}\nA --> D\n",
        );
        assert_eq!(keys(&d.root), ["", "A", "D"]);
        let a = &d.root.nodes[1];
        assert!(a.composite);
        assert_eq!(a.children.split, Some(Split::Beside));
        assert!(a.children.nodes.iter().all(|n| n.kind == Kind::Region));
        assert_eq!(keys(&a.children.nodes[0].children), ["", "B"]);
        assert_eq!(keys(&a.children.nodes[1].children), ["", "C"]);
        let edges: Vec<(usize, usize)> = d.root.edges.iter().map(|e| (e.from, e.to)).collect();
        assert_eq!(edges, [(0, 1), (1, 2)]);
        assert_eq!(a.children.nodes[0].children.edges.len(), 1);
    }

    #[test]
    fn a_transition_between_containers_is_a_crossing() {
        let d = lowered(
            "stateDiagram-v2\nstate On {\n  Idle --> Busy\n}\nOff --> Idle : wake\nBusy --> Off\n",
        );
        assert_eq!(keys(&d.root), ["On", "Off"]);
        let crossings: Vec<(&[usize], &[usize])> = d
            .root
            .crossings
            .iter()
            .map(|c| (c.from.as_slice(), c.to.as_slice()))
            .collect();
        assert_eq!(
            crossings,
            [(&[1][..], &[0, 0][..]), (&[0, 1][..], &[1][..])]
        );
        assert_eq!(
            d.root.crossings[0].arrow.label.as_ref().unwrap().value,
            "wake"
        );
        // A state and one it holds: the container around it holds the
        // transition, as PlantUML's reader has it (REQ-072).
        let d = lowered("stateDiagram\nstate S {\n  A --> B\n}\nS --> A\n");
        let nested = d.root.crossings.last().unwrap();
        assert_eq!(
            (nested.from.as_slice(), nested.to.as_slice()),
            (&[0][..], &[0, 0][..])
        );
    }

    /// REQ-072: `state "Extra Ball" as ExtraBall` at the top, the state
    /// then used in `Playing`: it moves there as Mermaid moves it, and
    /// stands among `Playing`'s states where it was first named there, not
    /// before the start's state.
    #[test]
    fn a_state_that_moved_in_stands_where_it_moved() {
        let d = lowered(
            "stateDiagram-v2\nstate \"Extra Ball\" as ExtraBall\n[*] --> Playing\nstate Playing {\n  [*] --> Plunge\n  Plunge --> Live\n  Live --> ExtraBall\n  ExtraBall --> Live\n}\n",
        );
        assert_eq!(keys(&d.root), ["", "Playing"]);
        let playing = &d.root.nodes[1].children;
        assert_eq!(keys(playing), ["", "Plunge", "Live", "ExtraBall"]);
        assert_eq!(playing.nodes[3].label.value, "Extra Ball");
        // Moved on the line that first names another: after that one.
        let d = lowered("stateDiagram-v2\nstate \"M\" as Moved\nstate P {\n  New --> Moved\n}\n");
        assert_eq!(keys(&d.root.nodes[0].children), ["New", "Moved"]);
    }

    #[test]
    fn notes_directions_titles_and_styles_come_along() {
        let d = lowered(
            "---\ntitle: Heater\n---\nstateDiagram-v2\ndirection RL\nclassDef hot fill:#f96,stroke:#333,stroke-width:3px,color:#fff\nCold --> Hot\nHot:::hot\nstyle Cold stroke-dasharray:4 2\nnote left of Cold : brr\n",
        );
        assert_eq!(d.frame.title.as_ref().unwrap().value, "Heater");
        assert_eq!(d.root.direction, Direction::Right);
        assert!(d.root.mirrored);
        let (cold, hot) = (&d.root.nodes[0], &d.root.nodes[1]);
        assert_eq!(cold.border_dash, Dash::Dashed);
        assert_eq!(hot.fill.as_deref(), Some("#f96"));
        assert_eq!(hot.line_color.as_deref(), Some("#333"));
        let stereotype = hot.stereotype.clone().unwrap();
        let params: Vec<(&str, &str)> = d
            .frame
            .skinparams
            .iter()
            .map(|p| (p.key.as_str(), p.value.as_str()))
            .collect();
        assert_eq!(
            params,
            [
                (
                    format!("StateBorderThickness<<{stereotype}>>").as_str(),
                    "3"
                ),
                (format!("StateFontColor<<{stereotype}>>").as_str(), "#fff"),
            ]
        );
        assert_eq!(d.root.notes[0].target, 0);
        assert_eq!(d.root.notes[0].side, Side::Left);
    }

    #[test]
    fn words_keep_what_mermaid_shows() {
        assert_eq!(markup("one<br/>two"), "one\ntwo");
        assert_eq!(markup("<b>bold</b> and <i>it</i>"), "**bold** and //it//");
        assert_eq!(markup("a -- b ** c // d"), "a ~-~- b ~*~* c ~/~/ d");
        // A `~` is a tilde, not Creole's escape.
        assert_eq!(markup("a~b"), "a<U+007E>b");
        assert_eq!(markup("#quot;hi#quot; &amp; #9829;"), "~\"hi~\" & ♥");
        assert_eq!(markup("<span class=\"x\">kept</span>"), "kept");
        assert_eq!(
            markup("<color:red>warn</color>"),
            "<color:#FF0000>warn</color>"
        );
        assert_eq!(
            markup("<font color=\"#00ff00\">ok</font>"),
            "<color:#00FF00>ok</color>"
        );
        assert_eq!(
            markup("<span style=\"color: blue\">info</span>"),
            "<color:#0000FF>info</color>"
        );
        assert_eq!(markup("a < b"), "a ~< b");
        let block = crate::text::block(
            &markup("**a** -- //b//"),
            crate::text::Font::new(12.0, crate::Color::BLACK),
            crate::text::Family::Sans,
        )
        .unwrap();
        let shown: String = block.lines[0]
            .runs
            .iter()
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(shown, "**a** -- //b//");
    }

    /// REQ-233 (mermaid#9493): `<hr>` and its self-closing/case variants draw
    /// as horizontal dividing rules in Mermaid state diagrams instead of being
    /// swallowed (`In<hr>Out` must not collapse into `InOut`).
    #[test]
    fn hr_draws_horizontal_rule_in_mermaid_state_labels() {
        assert_eq!(markup("In<hr>Out"), "In\n<hr>\nOut");
        assert_eq!(markup("In<hr/>Out"), "In\n<hr>\nOut");
        assert_eq!(markup("In<hr />Out"), "In\n<hr>\nOut");
        assert_eq!(markup("In<HR>Out"), "In\n<hr>\nOut");
        assert_eq!(markup("In <hr> Out"), "In\n<hr>\nOut");
        assert_eq!(markup("In<hr><hr/>Out"), "In\n<hr>\n<hr>\nOut");
        assert_eq!(markup("<hr>"), "<hr>");
        assert_eq!(markup("In<br><hr><br>Out"), "In\n<hr>\nOut");
        assert_eq!(markup("In<hr>\nOut"), "In\n<hr>\nOut");
        assert_eq!(markup("<b>In</b><hr><i>Out</i>"), "**In**\n<hr>\n//Out//");
        // Literal four hyphens and escaped `&lt;hr&gt;` stay literal text.
        assert_eq!(markup("----"), "~-~-~-~-");
        assert_eq!(markup("&lt;hr&gt;"), "~<hr>");

        let extract_tspan_y = |svg: &str, word: &str| -> f32 {
            let needle = format!(">{word}</tspan>");
            let pos = svg
                .find(&needle)
                .unwrap_or_else(|| panic!("missing `{word}` in {svg}"));
            let tag_start = svg[..pos].rfind("<tspan ").unwrap();
            let tag = &svg[tag_start..pos];
            let y_at = tag.find("y=\"").unwrap() + 3;
            let y_end = tag[y_at..].find('"').unwrap();
            tag[y_at..y_at + y_end].parse::<f32>().unwrap()
        };
        let horiz_rule_ys = |svg: &str| -> Vec<f32> {
            let mut ys = Vec::new();
            let mut rest = svg;
            while let Some(at) = rest.find("<path d=\"M") {
                rest = &rest[at + 10..];
                let end = rest.find('"').unwrap();
                let d = &rest[..end];
                if let Some((start, _)) = d.split_once('H')
                    && let Some((_, y)) = start.split_once(' ')
                    && let Ok(y) = y.parse::<f32>()
                {
                    ys.push(y);
                }
            }
            ys
        };

        for (tag, expected_rules) in [
            ("<hr>", 1usize),
            ("<hr/>", 1),
            ("<hr />", 1),
            ("<hr><hr/>", 2),
        ] {
            let src = format!("stateDiagram-v2\n    [*] --> Still : In{tag}Out\n");
            let d = lowered(&src);
            let svg = crate::as_mermaid(|| crate::state::draw(&d)).unwrap();
            assert!(!svg.contains("<hr"), "no raw <hr> in SVG: {svg}");
            assert!(!svg.contains(">----<"), "no literal dashes in SVG: {svg}");
            assert!(!svg.contains(">InOut<"), "must not swallow <hr>: {svg}");
            let y_in = extract_tspan_y(&svg, "In");
            let y_out = extract_tspan_y(&svg, "Out");
            assert!(
                y_in < y_out,
                "{tag}: In ({y_in}) should be above Out ({y_out})"
            );
            let between: Vec<f32> = horiz_rule_ys(&svg)
                .into_iter()
                .filter(|&y| y > y_in - 2.0 && y < y_out)
                .collect();
            assert_eq!(
                between.len(),
                expected_rules,
                "{tag}: expected {expected_rules} horizontal rules between In ({y_in}) and Out ({y_out}), got {between:?} in {svg}"
            );
        }

        // Also works inside state labels, descriptions, and notes.
        let all = "\
stateDiagram-v2
    state \"Top<hr>Bottom\" as Still
    Still : Entry<hr/>Exit
    note right of Still : Left<hr />Right
    [*] --> Still : In<hr>Out
";
        let svg = crate::as_mermaid(|| crate::state::draw(&lowered(all))).unwrap();
        assert!(!svg.contains("<hr"), "{svg}");
        assert!(!svg.contains(">----<"), "{svg}");
        for pair in [
            ("Top", "Bottom"),
            ("Entry", "Exit"),
            ("Left", "Right"),
            ("In", "Out"),
        ] {
            assert!(
                svg.contains(&format!(">{}</tspan>", pair.0)),
                "{pair:?}: {svg}"
            );
            assert!(
                svg.contains(&format!(">{}</tspan>", pair.1)),
                "{pair:?}: {svg}"
            );
            assert!(
                !svg.contains(&format!(">{}{}<", pair.0, pair.1)),
                "{pair:?} concatenated: {svg}"
            );
        }
        assert!(
            horiz_rule_ys(&svg).len() >= 4,
            "all four <hr> dividers drawn: {svg}"
        );

        // PlantUML diagrams keep literal `<hr>` (only Mermaid draws `<hr>` as a rule),
        // and guards like `[a < hr && b > c]` with whitespace after `<` stay intact.
        let puml_hr = "@startuml\nBrowser -> DOM : <hr>\n@enduml\n";
        let puml_svg = crate::render(puml_hr).unwrap();
        assert!(
            puml_svg.contains("&lt;hr&gt;"),
            "PlantUML must keep literal <hr>: {puml_svg}"
        );
        let guard = "stateDiagram-v2\n    A --> B : check [a < hr && b > c]\n";
        let guard_svg = crate::as_mermaid(|| crate::state::draw(&lowered(guard))).unwrap();
        assert!(
            guard_svg.contains("&lt; hr &amp;&amp; b &gt;"),
            "guard comparison must not be parsed as <hr>: {guard_svg}"
        );
    }
}
