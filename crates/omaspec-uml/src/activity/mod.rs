//! Activity diagrams in PlantUML's new syntax: actions, `if`, `while`,
//! `repeat`, `fork` and `split`, partitions, notes, arrow labels,
//! swimlanes, and `label` and `goto`.
//!
//! The tree is nested the way the source is: a flow is a list of steps,
//! and a step that branches holds flows of its own. Every step keeps the
//! swimlane it was written in and its zero-based source line.

mod branch;
mod column;
mod draw;
mod goto;
mod layout;
mod parse;
mod parts;
mod skin;
mod tile;
mod words;

pub use crate::common::{Frame, Skinparam, Text};
pub use draw::{draw, draw_mapped};
pub use parse::{is_activity, parse};
pub use words::{action_end, action_start};

/// A parsed activity diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    /// In the order they were first named, left to right; empty without
    /// swimlanes.
    pub lanes: Vec<Lane>,
    pub flow: Flow,
    pub frame: Frame,
    /// The blocks the diagram's end closed, as PlantUML closes them: the
    /// zero-based line each opens at and its keyword, the innermost
    /// first. Lint says so.
    pub unclosed: Vec<(usize, &'static str)>,
}

/// `|Name|`, `|#color|Name|` or `|Name| shown`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lane {
    pub name: String,
    /// What the title shows: the text after the second `|`, else the name.
    pub title: Text,
    pub color: Option<String>,
}

/// Steps one below the other, joined by arrows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Flow {
    pub steps: Vec<Step>,
    /// `-> label;` after the last step: the arrow that leaves the flow.
    pub out: Option<Arrow>,
}

impl Flow {
    /// Its first step; a `label` is a point on the line, no step.
    pub fn first_step(&self) -> Option<&Step> {
        self.steps
            .iter()
            .find(|step| !matches!(step.node, Node::Label { .. }))
    }

    /// Its last step, a `label` passed over.
    pub fn last_step(&self) -> Option<&Step> {
        self.steps
            .iter()
            .rev()
            .find(|step| !matches!(step.node, Node::Label { .. }))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub node: Node,
    /// An index into [`Diagram::lanes`]; 0 without swimlanes.
    pub lane: usize,
    /// `-> label;` before it: the arrow that leads to it.
    pub arrow: Option<Arrow>,
    /// Additional floating notes beside this step (on non-action steps or when
    /// an action carries more than one note).
    pub notes: Vec<Note>,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// `(A)`, `#blue:(A)`: a circle with its name, which the flow leads
    /// to and goes on from, as another of the same name may.
    Connector {
        text: Text,
        color: Option<String>,
    },
    Start,
    /// A circle with a dot: the end of everything.
    Stop,
    /// A circle with a cross: the end of this flow.
    End,
    /// `kill` and `detach`: the flow stops without a symbol.
    Detach,
    /// `label name`: a point in the flow, where the step after it is
    /// entered, that a `goto` leads to.
    Label {
        name: String,
    },
    /// `goto name`: the flow stops here and goes on at the label of that
    /// name, by a line of its own.
    Goto {
        name: String,
    },
    /// `:text;`
    Action {
        text: Text,
        color: Option<String>,
        shape: ActionShape,
        note: Option<Note>,
    },
    /// `if` with its `elseif`s, each a test and the flow it leads to,
    /// and the `else`.
    If {
        branches: Vec<Branch>,
        otherwise: Branch,
        /// Zero-based line of `endif` (for the closing merge diamond/bar).
        end_line: usize,
    },
    /// `switch (test)` … `case (words)` … `endswitch`: one diamond, a
    /// flow below it for each case, its words as the branch's label.
    Switch {
        test: Text,
        cases: Vec<Branch>,
        /// Zero-based line of `endswitch`.
        end_line: usize,
    },
    /// `while (test) is (yes)` … `endwhile (no)`.
    While {
        test: Text,
        yes: Option<Text>,
        body: Flow,
        out: Option<Text>,
        /// `backward :text;`: an action on the way back.
        backward: Option<Box<Backward>>,
    },
    /// `repeat` … `repeat while (test) is (yes) not (no)`.
    Repeat {
        /// `repeat :text;`: an action where the loop starts, which the
        /// way back leads to, in place of the mark where it joins.
        start: Option<Text>,
        body: Flow,
        backward: Option<Box<Backward>>,
        test: Option<Text>,
        yes: Option<Text>,
        out: Option<Text>,
        /// Zero-based line of `repeat while`.
        end_line: usize,
    },
    /// `fork`, `split`: flows side by side.
    Parallel {
        kind: Parallel,
        flows: Vec<Flow>,
        /// `end fork {and}`: words beside the bar that joins the flows.
        label: Option<Text>,
        /// Zero-based line of `end fork` / `end split` / `end merge`.
        end_line: usize,
    },
    /// `partition name {` … `}`, `group name` … `end group`, and
    /// `package`, `rectangle` and `card`: a frame with its name.
    Group {
        title: Text,
        color: Option<String>,
        flow: Flow,
        kind: FrameKind,
    },
}

/// How the frame of a group is drawn, as PlantUML draws each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameKind {
    /// `partition`: the name in a tab at the top left.
    Partition,
    /// `group`: as a partition, in the look of the other frames.
    Group,
    /// `package`: a folder, the name in its tab above the frame.
    Package,
    /// `rectangle`: the name in the middle at the top.
    Rectangle,
    /// `card`: the name in the middle at the top, a line under it.
    Card,
}

/// `(label) backward :text; (label)`: an action on the way back of a
/// `repeat`, with the labels of the lines into it and out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backward {
    pub text: Text,
    pub incoming: Option<Text>,
    pub outgoing: Option<Text>,
    /// `note right: …` after it.
    pub note: Option<Note>,
}

/// One way through an `if`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Branch {
    /// The test in the diamond; `None` for the `else`.
    pub test: Option<Text>,
    /// `then (label)`, `else (label)`: next to the arrow into the flow.
    pub label: Option<Text>,
    /// `(label) elseif`: on the arrow from the diamond before.
    pub incoming: Option<Text>,
    pub flow: Flow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parallel {
    /// `fork` … `end fork`: black bars above and below.
    Fork,
    /// `fork` … `end merge`: a bar above, a diamond below.
    Merge,
    /// `split` … `end split`: plain lines.
    Split,
}

/// `->`, `-[#red,dashed]-> label;`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrow {
    pub label: Option<Text>,
    pub color: Option<String>,
    pub style: LineStyle,
    pub line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineStyle {
    #[default]
    Plain,
    Dashed,
    Dotted,
    Bold,
    /// `-[hidden]->`: the line is not drawn, nor its head or its words.
    Hidden,
}

/// `note left` or `note right` of an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub right: bool,
    pub text: Text,
    pub color: Option<String>,
}

/// How an action is drawn: PlantUML's SDL shapes (`; <<input>>` or the
/// mark that ends it, `:text<`) and UML's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActionShape {
    /// The rounded box.
    #[default]
    Plain,
    /// `<`, a notch on the right.
    Input,
    /// `>`, a point on the right.
    Output,
    /// `|`, a line inside either side.
    Procedure,
    /// `/`, leaning right.
    Save,
    /// `\`, leaning left.
    Load,
    /// `}`, braces for sides.
    Continuous,
    /// `]`, square corners.
    Task,
    /// UML's object node: square corners.
    Object,
    /// UML's accept event: a notch on the left.
    AcceptEvent,
    /// UML's send signal: a point on the right.
    SendSignal,
}
