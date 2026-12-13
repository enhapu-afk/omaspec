//! State diagrams: states, nested states, concurrent regions, choices,
//! forks and history, laid out by [`crate::graph`].
//!
//! Names are shared by the whole diagram, as in PlantUML: a transition may
//! join states in different containers. The container that holds both ends
//! keeps it as a [`Crossing`]; the nested states it runs into are laid out
//! with that container, and it runs through their ranks like any other.
//!
//! Mermaid state diagrams have a reader of their own ([`mermaid`]), and
//! [`from_mermaid`] lowers what it reads into this tree, so this drawer
//! draws them too.

mod draw;
pub mod legacy;
mod lower;
mod marks;
pub mod mermaid;
mod orbit;
mod parse;
mod skin;
mod table;

pub use crate::common::{Frame, Skinparam, Text};
pub use draw::{draw, draw_mapped, label_by_hand};
pub use lower::from_mermaid;
pub use marks::{CHANGED, Ghost, MISSED, Mark, Marks, TAKEN};
pub use orbit::draw_orbit;
pub use parse::{is_state, parse};
pub use table::draw_table;

/// A parsed state diagram. The root is the diagram itself: it has no box.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    pub root: Container,
    pub frame: Frame,
    /// Each state's name where a line declares, describes or joins it, in
    /// the order written, with the states around that line.
    pub names: Vec<crate::Mention>,
    /// An activity diagram in PlantUML's old syntax ([`legacy`]), drawn
    /// in an activity's look: plain names, a choice's test beside it.
    pub activity: bool,
    /// Mermaid wrote it ([`from_mermaid`]): a choice's label stands beside
    /// its diamond, as Mermaid shows it; PlantUML shows none.
    pub mermaid: bool,
}

/// The states and transitions written directly inside one state (or the
/// diagram). Nested states keep their own container.
#[derive(Debug, Clone, PartialEq)]
pub struct Container {
    pub nodes: Vec<Node>,
    pub edges: Vec<Transition>,
    /// Transitions between states held by different boxes of this
    /// container.
    pub crossings: Vec<Crossing>,
    pub notes: Vec<Note>,
    pub direction: Direction,
    /// The writer set the direction here (`left to right direction` inside
    /// the state); else it takes the one of the container around it.
    pub own_direction: bool,
    /// Laid out against its direction: up for `Down`, leftwards for
    /// `Right` (Mermaid's `BT` and `RL`).
    pub mirrored: bool,
    /// Set when the state is split into concurrent regions: then every
    /// node here is a [`Kind::Region`].
    pub split: Option<Split>,
    /// Its states the writer held beside others ([`Container::hold`]).
    pub held: Vec<crate::graph::hold::Held>,
    /// When false, no line here bundles
    /// ([0022](../../../docs/adr/0022-lines-bundled.md)).
    pub bundled: bool,
    /// Members whose lines stay out of a bundle.
    pub apart: Vec<usize>,
}

impl Container {
    /// Gives each container the states of `held` it holds both of
    /// ([0021](../../../docs/adr/0021-boxes-held-in-place.md)), by their
    /// keys; returns the entries that name no state, or two in different
    /// containers. A start, an end or a history has no key to hold it by.
    pub fn hold(&mut self, held: &[(usize, crate::hand::Hold)]) -> Vec<(usize, String)> {
        crate::hand::boxes::hold(self, held)
    }

    /// Keeps the lines of `entries` apart
    /// ([0022](../../../docs/adr/0022-lines-bundled.md)). An entry that
    /// names no state is returned, to be said. A start, an end or a
    /// history has no key to keep apart.
    pub fn part(&mut self, entries: &[(usize, crate::hand::Apart)]) -> Vec<(usize, String)> {
        crate::hand::boxes::part(self, entries)
    }
}

impl Diagram {
    /// Folds the composite states named in `names` to their box
    /// (docs/adr/0024); the lines into them end on its border.
    pub fn fold(&mut self, names: &[String]) {
        crate::fold::fold(&mut self.root, &mut self.frame, names);
    }
}

impl Node {
    /// How an entry or an exit point is drawn; `None` for anything else.
    pub fn point(&self) -> Option<Point> {
        if !matches!(self.kind, Kind::Entry | Kind::Exit) {
            return None;
        }
        let stereotype = self.stereotype.as_deref().unwrap_or_default();
        Some(match stereotype.to_ascii_lowercase().as_str() {
            "inputpin" | "outputpin" => Point::Pin,
            "expansioninput" | "expansionoutput" => Point::Expansion,
            _ => Point::Circle,
        })
    }

    /// A state that receives a signal (`<<sdlreceive>>`, SDL's input): drawn
    /// with a tab in its top left corner, a state of the machine as any.
    pub fn receives(&self) -> bool {
        self.kind == Kind::State
            && !self.composite
            && self
                .stereotype
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case("sdlreceive"))
    }
}

impl Container {
    /// How many states and how many transitions it holds, at any depth.
    fn counts(&self) -> (usize, usize) {
        let mut states = 0;
        let shown = |arrow: &Transition| arrow.dash != Dash::Hidden;
        let mut transitions = self.edges.iter().filter(|e| shown(e)).count()
            + self.crossings.iter().filter(|c| shown(&c.arrow)).count();
        for node in &self.nodes {
            if node.kind == Kind::State {
                states += 1;
            }
            let (s, t) = node.children.counts();
            states += s;
            transitions += t;
        }
        (states, transitions)
    }
}

impl crate::fold::Folds for Container {
    fn count(&self) -> usize {
        self.nodes.len()
    }

    fn key(&self, index: usize) -> &str {
        &self.nodes[index].key
    }

    fn composite(&self, index: usize) -> bool {
        self.nodes[index].composite
    }

    fn inner(&self, index: usize) -> &Container {
        &self.nodes[index].children
    }

    fn inner_mut(&mut self, index: usize) -> &mut Container {
        &mut self.nodes[index].children
    }

    fn close(&mut self, index: usize) {
        let node = &mut self.nodes[index];
        let (states, transitions) = node.children.counts();
        node.composite = false;
        node.children = Container::default();
        // What the box holds, as a line under its name.
        node.description.push(crate::common::text_at(
            &format!(
                "{} · {}",
                crate::fold::counted(states, "state"),
                crate::fold::counted(transitions, "transition")
            ),
            node.line,
        ));
    }

    fn crossings(&mut self) -> Vec<(&mut Vec<usize>, &mut Vec<usize>)> {
        self.crossings
            .iter_mut()
            .map(|c| (&mut c.from, &mut c.to))
            .collect()
    }

    fn settle(&mut self) {
        // Alike but for the line they were written on.
        let alike = |a: &Transition, b: &Transition| {
            Transition {
                line: 0,
                ..a.clone()
            } == Transition {
                line: 0,
                ..b.clone()
            }
        };
        let (direct, crossing): (Vec<Crossing>, Vec<Crossing>) =
            std::mem::take(&mut self.crossings)
                .into_iter()
                .partition(|c| c.from.len() == 1 && c.to.len() == 1);
        for c in crossing {
            if !self
                .crossings
                .iter()
                .any(|k| k.from == c.from && k.to == c.to && alike(&k.arrow, &c.arrow))
            {
                self.crossings.push(c);
            }
        }
        for c in direct {
            let edge = Transition {
                from: c.from[0],
                to: c.to[0],
                ..c.arrow
            };
            if !self.edges.iter().any(|e| alike(e, &edge)) {
                self.edges.push(edge);
            }
        }
    }
}

impl crate::hand::boxes::Members for Container {
    fn count(&self) -> usize {
        self.nodes.len()
    }

    fn key(&self, index: usize) -> &str {
        &self.nodes[index].key
    }

    fn inner(&self, index: usize) -> &Container {
        &self.nodes[index].children
    }

    fn inner_mut(&mut self, index: usize) -> &mut Container {
        &mut self.nodes[index].children
    }

    fn kept(&mut self) -> crate::hand::boxes::Kept<'_> {
        crate::hand::boxes::Kept {
            held: &mut self.held,
            bundled: &mut self.bundled,
            apart: &mut self.apart,
        }
    }
}

impl Default for Container {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            edges: Vec::new(),
            crossings: Vec::new(),
            notes: Vec::new(),
            direction: Direction::Down,
            own_direction: false,
            mirrored: false,
            split: None,
            held: Vec::new(),
            bundled: true,
            apart: Vec::new(),
        }
    }
}

/// How concurrent regions sit: one under the other (`--`) or side by side
/// (`||`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Split {
    Stacked,
    Beside,
}

/// Which way this container's states run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    #[default]
    Down,
    Right,
}

/// One state, or a pseudo state (`[*]`, a choice, a bar, history).
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// The name transitions use. Empty for `[*]`.
    pub key: String,
    /// What the box shows. A quoted name or an alias's long name.
    pub label: Text,
    pub description: Vec<Text>,
    pub kind: Kind,
    /// `#color` on the state, as written.
    pub fill: Option<String>,
    /// `##color` on the state, as written.
    pub line_color: Option<String>,
    pub border_dash: Dash,
    pub border_bold: bool,
    /// `#…;text:color` on the state, as written: the color of its name.
    pub text_color: Option<String>,
    /// A stereotype of the writer's own (`<<phase>>`), as written. PlantUML
    /// does not show it; skinparams for it color the state.
    pub stereotype: Option<String>,
    /// `state Name { … }`. An empty body is still a composite.
    pub composite: bool,
    /// A partition of the old activity syntax: a folder, its name in a
    /// tab on its top left, as PlantUML draws it.
    pub folder: bool,
    pub children: Container,
    /// `[[url]]` on its declaration: a click on the state follows it.
    pub link: Option<crate::text::Link>,
    pub line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    State,
    Choice,
    Fork,
    Join,
    History,
    DeepHistory,
    Start,
    End,
    /// One concurrent region of a state: no box and no name, only what it
    /// holds.
    Region,
    /// A note of its own (`note "…" as N1`), laid out as a box among the
    /// states; its words are its label. No state of the machine.
    Note,
    /// Data among the states (`json name { … }`): its name over its value
    /// as a table, which its label holds as JSON. No state of the machine.
    Data,
    /// Where a transition enters the state around it (`<<entryPoint>>`,
    /// drawn as `<<inputPin>>` and `<<expansionInput>>` draw it too): on
    /// that state's border, its one way leading on inside.
    Entry,
    /// Where a transition leaves the state around it (`<<exitPoint>>`,
    /// `<<outputPin>>`, `<<expansionOutput>>`).
    Exit,
}

/// How an entry or an exit point is drawn, by the stereotype it was
/// declared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Point {
    /// `<<entryPoint>>` and `<<exitPoint>>`, a cross in an exit's.
    Circle,
    /// `<<inputPin>>` and `<<outputPin>>`.
    Pin,
    /// `<<expansionInput>>` and `<<expansionOutput>>`: four cells in a row.
    Expansion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dash {
    #[default]
    Solid,
    Dashed,
    Dotted,
    /// `-[hidden]->`: laid out as a transition, never drawn, and no
    /// transition of the machine.
    Hidden,
}

/// `A --> B : label`.
#[derive(Debug, Clone, PartialEq)]
pub struct Transition {
    pub from: usize,
    pub to: usize,
    pub label: Option<Text>,
    pub color: Option<String>,
    pub dash: Dash,
    pub bold: bool,
    pub line: usize,
    /// The side of the line its label takes, where the writer chose one
    /// by hand ([`crate::hand::Label`]): before the line across the flow,
    /// or after it.
    pub label_before: Option<bool>,
    /// The way the writer turned the arrow (`-right->`, `-up->`), or
    /// one dash (`->`, as `-right->`), which lays its states out
    /// (docs/adr/0027).
    pub toward: Option<Toward>,
    /// How much wider than an arrow it is drawn, where marks say so: a
    /// trace river's way as wide as it was taken ([`Marks::river`]).
    pub weight: Option<f32>,
    /// A note on it (`note on link`), drawn under its words.
    pub note: Option<Text>,
    /// Optional `#color` style on `note on link #color`.
    pub note_color: Option<String>,
}

/// Which way a transition's arrow points on the page, as PlantUML writes
/// it in the arrow: `-up->`, `-down->`, `-left->`, `-right->`, or one of
/// the short forms it takes (`-u->`, `-do->`, `-ri->`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toward {
    Up,
    Down,
    Left,
    Right,
}

impl Toward {
    /// The way a word in an arrow names: PlantUML's words and the short
    /// forms it takes, no other start of them.
    pub fn of(word: &str) -> Option<Toward> {
        match word.to_ascii_lowercase().as_str() {
            "u" | "up" => Some(Toward::Up),
            "d" | "do" | "down" => Some(Toward::Down),
            "l" | "le" | "left" => Some(Toward::Left),
            "r" | "ri" | "right" => Some(Toward::Right),
            _ => None,
        }
    }

    /// The other way: a word in an arrow that points back (`A <-up- B`)
    /// says where the second state written stands, which is where the
    /// transition comes from.
    pub fn opposite(self) -> Toward {
        match self {
            Toward::Up => Toward::Down,
            Toward::Down => Toward::Up,
            Toward::Left => Toward::Right,
            Toward::Right => Toward::Left,
        }
    }

    /// How a line turned so lays out: within the rank right after its
    /// first box across the flow (`Some(true)`) or right before it, ranked
    /// against the way it is drawn (`None`, `true`), or as any other line.
    /// The words are PlantUML's, said as if the flow ran down and turned
    /// with it: where it runs to the right, `-down->` runs along it and
    /// `-right->` across, as the Java PlantUML lays them (docs/adr/0027).
    pub fn laid(self) -> (Option<bool>, bool) {
        match self {
            Toward::Right => (Some(true), false),
            Toward::Left => (Some(false), false),
            Toward::Up => (None, true),
            Toward::Down => (None, false),
        }
    }
}

/// A transition whose ends lie in different boxes of one container. The
/// paths lead from this container down to each end; `arrow.from` and
/// `arrow.to` are their first steps, the boxes here that hold the ends.
#[derive(Debug, Clone, PartialEq)]
pub struct Crossing {
    pub from: Vec<usize>,
    pub to: Vec<usize>,
    pub arrow: Transition,
}

pub use crate::graph::open::NoteSide as Side;

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub target: usize,
    pub side: Side,
    pub text: Text,
    pub line: usize,
    /// Inline color or style written on the note (`note left of A #pink`).
    pub color: Option<String>,
}
