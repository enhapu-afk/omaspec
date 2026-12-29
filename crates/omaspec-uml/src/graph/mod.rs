//! One container of a layered graph, and the containers laid out with it.
//!
//! Ranks come from the longest path after a depth-first search has turned
//! edges into an acyclic set (an edge into a node still on the stack is a
//! back edge). A barycenter sweep orders each rank. Edges that skip a rank
//! get dummy nodes, and every route is an orthogonal polyline.
//!
//! The flow is top to bottom or left to right. A container a line runs
//! into from outside is a frame of the layout around it ([`framed`],
//! `nest`); any other is laid out on its own and passed upward as a
//! finished box, so a nested state's own direction stays inside it.
//!
//! Ranks are doubled, as `dot` doubles them where lines have labels
//! (docs/adr/0020): a box of rank *r* takes rank *2r*, so every line
//! passes a rank between the boxes it joins, where it has a point of its
//! own. A labelled line's point there is a box as big as its label, which
//! ordering and placement keep free like any box, so the label lies
//! beside its line and nothing else lies on it.
//!
//! Every bend sits in a gap between two ranks, never inside a rank, so no
//! line cuts through a box, however tall its neighbors are. A line bends a
//! little after the rank it leaves, each on a track of its own where its
//! run across the gap overlaps another's, so none lies on another; runs
//! that lie apart share a track, and the gap is made tall enough for the
//! tracks. A back edge runs the same way, through the
//! ranks between its boxes, and is drawn backward, as Graphviz draws it:
//! a transition and the one back lie side by side, not around the
//! diagram. Lines that meet one side of a box share it, in the order of
//! their other ends, each as near as that allows to the point facing its
//! other end ([`ports`]). Lines that then arrive together at one side of a
//! box, and carry no words, share the last stem ([`bundle`]), so many
//! lines into one box meet it once. Self-loops sit on the free side (right when the
//! flow is downward, below when it goes right) and reserve that room while
//! the rank is packed; the drawn box stays the size the caller measured.
//!
//! Containers can be laid out with everything around them, as Graphviz
//! lays out clusters ([`framed`]): their boxes take the ranks of the whole
//! diagram, and a line between two of them runs through the ranks like
//! any other, into a container through the side the flow enters by. A
//! line between two containers laid out on their own is not this layout's
//! to draw; [`across`] runs it around the boxes once everything is placed,
//! on [`route`].

pub mod across;
mod bundle;
pub mod by_hand;
mod corner;
mod doubled;
pub mod hold;
mod join;
mod level;
mod loops;
mod nest;
pub mod open;
mod order;
mod place;
mod ports;
pub mod radial;
pub mod route;
mod span;
mod straight;

#[cfg(test)]
mod tests;
pub use join::Tree;
use loops::{LOOP_WORDS, Loops, self_loop};

use level::*;
use place::*;
use ports::*;
/// A box the layout places, with empty room kept on either side across
/// the flow: `before` it (left when the flow runs down) for a note there,
/// and `loop_extra` after it for a self-loop and its label, or a note. The
/// room is packed with the box, so nothing else lands in it. `flat` when
/// lines may meet the box anywhere along a side, as on a state; otherwise
/// only in the middle of a side, as on a circle or a diamond.
#[derive(Debug, Clone, Copy)]
pub struct Node {
    pub width: f32,
    pub height: f32,
    pub before: f32,
    pub loop_extra: f32,
    /// Room kept across the flow for words over or under the box (a
    /// lollipop's name, REQ-190): unlike `before` and `loop_extra`, these
    /// do not sit in the path of a line within the rank, so they never
    /// break a level hold while still keeping neighboring labels apart.
    pub overhang_before: f32,
    pub overhang_after: f32,
    /// Room kept along the flow for a note: `ahead` of the box (over it
    /// when the flow runs down), `behind` it (under it). The gap to the
    /// rank before it, or after it, grows by it ([`note_room`]).
    pub ahead: f32,
    pub behind: f32,
    pub flat: bool,
    /// Its outline reaches the middle of each side of its box (a diamond,
    /// a circle, a stadium): a line back against the flow may leave or
    /// reach it there ([`corner`]).
    pub round: bool,
    /// Not `flat`, yet its lines share its long side as on a flat box,
    /// each heading for its other end, within [`OUTLINE_REACH`] of the
    /// side's middle; the drawer moves their ends onto its outline: an
    /// ellipse wide enough for them (a use case). Its short sides are met
    /// in the middle, as a circle is.
    pub shares: bool,
    /// A side of its box whose outline does not run its whole length:
    /// lines meet it only where its outline is ([`Short`]).
    pub short: Option<Short>,
}

/// A side of a box, as laid out: `Ahead` of it along the flow (over it
/// when the flow runs down), `Behind` it, `Before` it across the flow
/// (left of it when the flow runs down, over it when across), `After` it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    Ahead,
    Behind,
    Before,
    After,
}

/// Where a side of a box holds no outline: how far from its start (its
/// left or its top end, as laid out) and from its end; a closed package's
/// right side begins under its tab.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Short {
    pub side: Face,
    pub start: f32,
    pub end: f32,
}

impl Short {
    /// The part of `side` of a box, from `low` to `high`, where its
    /// outline is.
    fn span(short: Option<Short>, side: Face, (low, high): (f32, f32)) -> (f32, f32) {
        match short {
            Some(short) if short.side == side && short.start + short.end < high - low => {
                (low + short.start, high - short.end)
            }
            _ => (low, high),
        }
    }
}

/// A connection. `from == to` is a self-loop and takes no rank.
#[derive(Debug, Clone, Copy)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub label_width: f32,
    pub label_height: f32,
    /// Ranks and orders the nodes like any other edge, but gets no route
    /// and no room of its own: a line between containers, which is routed
    /// once everything is placed.
    pub hidden: bool,
    /// Stays out of a bundle ([`bundle`]): the writer kept this line, or
    /// a box it meets, apart.
    pub apart: bool,
    /// A mark at an end, a multiplicity. It sits on the stem, so the line
    /// stays out of a trunk.
    pub marked: bool,
    /// How wide the wider mark at its ends stands across it (a circle
    /// against the box), in whole units, so an edge stays small: the lines
    /// beside it keep that apart ([`port_steps`]).
    pub mark: u8,
    /// How the line looks where it arrives ([`arrival`]). A trunk is
    /// shared only by lines of one key, so it never stacks two kinds of
    /// head, or a dashed line under a solid one.
    pub arrival: u32,
    /// How it looks where it leaves, where it has a head there, as
    /// `Base <|-- Kind` writes a subclass: such lines share a trunk into
    /// the box they leave as lines that end in their heads do into theirs
    /// ([`bundle`]). 0 where it has no head at its start.
    pub departure: u32,
    /// The side of the line its label takes, where the writer chose one:
    /// before the line across the flow (left of a line running down,
    /// above one running across) or after it. `None` lets the layout
    /// choose ([`doubled::label_sides`]).
    pub label_before: Option<bool>,
    /// A line within a rank
    /// ([0027](../../../../docs/adr/0027-a-line-within-a-rank.md)): its
    /// second box stands in the rank of its first, right after it across
    /// the flow (`Some(true)`) or right before it, and the line runs
    /// straight between the two. `None` is a line from rank to rank.
    pub level: Option<bool>,
    /// A line of a tree: the lines of one key that meet one box share one
    /// stem into it ([`join`]), as subclasses under one triangle.
    pub tree: Option<Tree>,
    /// The room a mark beside each end takes along the line, past its
    /// box (a class diagram's qualifier): the gap there, or the run
    /// within a rank, keeps it besides its own.
    pub ends: [f32; 2],
    /// Minimum number of ranks the line spans along the flow (Mermaid's
    /// extra dashes `---->`, REQ-174). 0 and 1 both mean one rank.
    pub ranks: u8,
}

/// Widens each gap a line leaves or reaches a box across by the room its
/// end's mark takes there ([`Edge::ends`]); a line across one gap alone
/// keeps both. `chains` are the slots each line passes, its first and
/// last its boxes, `rows` the slots of each rank.
/// Room for the notes along the flow: a gap holds those behind the boxes
/// of the rank before it and those ahead of the boxes of the rank after
/// it, each as far as its note reaches, and [`NOTE_AIR`] to the boxes
/// past them: without it a note lay on the next box or a line into it.
fn note_room(gaps: &mut [f32], nodes: &[Node], slots: &[Slot], rows: &[Vec<usize>]) {
    let reach = |row: &[usize], pick: fn(&Node) -> f32| {
        row.iter()
            .filter_map(|&slot| slots[slot].real)
            .filter_map(|node| nodes.get(node))
            .map(pick)
            .fold(0.0, f32::max)
    };
    for (index, gap) in gaps.iter_mut().enumerate() {
        let (Some(this), Some(next)) = (rows.get(index), rows.get(index + 1)) else {
            continue;
        };
        let room = reach(this, |node| node.behind) + reach(next, |node| node.ahead);
        if room > 0.0 {
            *gap = gap.max(room + NOTE_AIR);
        }
    }
}

/// Between a note along the flow and the boxes of the next rank.
const NOTE_AIR: f32 = 16.0;

fn end_room(gaps: &mut [f32], edges: &[Edge], chains: &[Vec<usize>], rows: &[Vec<usize>]) {
    if edges.iter().all(|edge| edge.ends == [0.0; 2]) {
        return;
    }
    let mut row_of = std::collections::HashMap::new();
    for (row, slots) in rows.iter().enumerate() {
        for &slot in slots {
            row_of.insert(slot, row);
        }
    }
    let mut wants = vec![0.0f32; gaps.len()];
    for (edge, chain) in edges.iter().zip(chains) {
        if edge.ends == [0.0; 2] || edge.hidden || edge.level.is_some() || chain.len() < 2 {
            continue;
        }
        let gap = |a: usize, b: usize| {
            let (a, b) = (row_of.get(&a)?, row_of.get(&b)?);
            (a.abs_diff(*b) == 1).then(|| *a.min(b))
        };
        // The chain runs from the line's first box, or back from it.
        let (first, last) = if chain[0] == edge.from {
            (0, chain.len() - 1)
        } else {
            (chain.len() - 1, 0)
        };
        let next = |at: usize| if at == 0 { 1 } else { at - 1 };
        let mut own = vec![0.0f32; gaps.len()];
        for (at, room) in [(first, edge.ends[0]), (last, edge.ends[1])] {
            if let Some(gap) = gap(chain[at], chain[next(at)])
                && let Some(own) = own.get_mut(gap)
            {
                *own += room;
            }
        }
        for (want, own) in wants.iter_mut().zip(own) {
            *want = want.max(own);
        }
    }
    for (gap, want) in gaps.iter_mut().zip(wants) {
        *gap += want;
    }
}

/// The key of a line's arrival ([`Edge::arrival`]): the head it ends in,
/// and its color, width and dash. Half a hash: a diagram's few kinds of
/// line tell apart in it, and an edge stays as small as it was.
pub fn arrival(head: impl std::hash::Hash, stroke: &crate::svg::Stroke) -> u32 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    head.hash(&mut hasher);
    let crate::color::Color(r, g, b) = stroke.color;
    (r, g, b, stroke.width.to_bits()).hash(&mut hasher);
    stroke
        .dash
        .map(|(on, off)| (on.to_bits(), off.to_bits()))
        .hash(&mut hasher);
    hasher.finish() as u32
}

/// A frame around some boxes of a layout: a container laid out with
/// everything around it ([`framed`]).
#[derive(Debug, Clone, Copy, Default)]
pub struct Frame {
    /// The frame around this one; `None` at the top.
    pub parent: Option<usize>,
    /// Room inside the frame around what it holds, on screen. The name
    /// takes the room above.
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
    /// How wide the frame is at least, for its name.
    pub min_width: f32,
    pub name: Name,
}

/// Where a frame's name lies on the band at its top, which lines coming
/// in from above pass beside. Its left edge lies `share` of the frame's
/// width plus `offset` from the frame's left border; a width of zero is
/// no name in the way.
#[derive(Debug, Clone, Copy, Default)]
pub struct Name {
    pub share: f32,
    pub offset: f32,
    pub width: f32,
    /// How far down from the frame's top the band reaches.
    pub height: f32,
}

/// Which way the ranks run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    #[default]
    Down,
    Right,
}

/// A placed box, in the container's own coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn cx(self) -> f32 {
        self.x + self.w / 2.0
    }

    pub fn cy(self) -> f32 {
        self.y + self.h / 2.0
    }
}

/// One edge after layout: the polyline, and the label's top left and size.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub points: Vec<(f32, f32)>,
    pub label_at: (f32, f32),
    pub label_width: f32,
    pub label_height: f32,
}

/// Every node and edge of one container, and the frames of [`framed`].
/// The origin is the top left of what was placed, gutters and labels
/// included.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub nodes: Vec<Rect>,
    pub routes: Vec<Route>,
    pub frames: Vec<Rect>,
    pub width: f32,
    pub height: f32,
    /// The holds not kept, by their index, and why ([`hold`]).
    pub unheld: Vec<(usize, hold::Unheld)>,
}

/// Room between two nodes of one rank, unless a drawer asks for other
/// ([`Spacing`]).
const CROSS_GAP: f32 = 44.0;
/// Between two lines passing through a rank side by side.
const DUMMY_GAP: f32 = 12.0;
/// Down and up passes that straighten the lines.
const STRAIGHTEN_PASSES: usize = 6;
/// Between lines that meet one side of a box, if it is long enough.
const PORT_STEP: f32 = 16.0;
/// How far lines meet a flat side from its corners, which may be round;
/// on a short side a quarter of it.
const PORT_CORNER: f32 = 12.0;
/// Passes that place where lines meet their boxes.
const PORT_PASSES: usize = 3;
/// Room between two ranks of boxes, before labels and tracks ask for
/// more: half before the rank between them, half after; unless a drawer
/// asks for other ([`Spacing`]).
const ALONG_PAD: f32 = 32.0;

/// How far apart boxes stand before lines and labels ask for more: two
/// of one rank across the flow, two ranks along it. A drawer asks for
/// other room than the default where its diagram does (Mermaid's
/// `nodeSpacing` and `rankSpacing`, REQ-110).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spacing {
    pub cross: f32,
    pub along: f32,
}

impl Default for Spacing {
    fn default() -> Self {
        Spacing {
            cross: CROSS_GAP,
            along: ALONG_PAD,
        }
    }
}
/// Where a line bends, past the end of the rank it leaves.
const JOG: f32 = 12.0;
/// Between two lines running across one gap.
const TRACK: f32 = 10.0;
/// Further a line bends from the rank it arrives at across the gap after
/// it, a line back up to a box above: its head and some of the line
/// before it, so the head does not sit on the curve of the bend.
const ARRIVE: f32 = 14.0;
/// Room at each end of a line within a rank, for its head.
const LEVEL_END: f32 = 20.0;
/// Between a line within a rank and its label.
const LEVEL_LABEL: f32 = 4.0;
/// More room at each end that carries a mark: a multiplicity.
const LEVEL_MARK: f32 = 28.0;
/// Between two lines that join the same two boxes within a rank.
const LEVEL_STEP: f32 = 16.0;
/// How far such a line stays from the corners of its boxes.
const LEVEL_CORNER: f32 = 8.0;
/// The straight run a line within a rank keeps before its end, for a head.
const LEVEL_HEAD: f32 = 12.0;
/// Between the words of one line within a rank and the next line.
const LEVEL_WORDS_AIR: f32 = 4.0;
/// Between the ends of two lanes on one side of a box, which run over or
/// under the boxes between their two: a head and room.
const LEVEL_NEST: f32 = 12.0;
/// How far before the boxes a line runs that passes over one between
/// its two.
const LEVEL_OVER: f32 = 14.0;
/// Lays `nodes` out. Edges that name a missing node are dropped.
pub fn layout(nodes: &[Node], edges: &[Edge], direction: Direction) -> Layout {
    framed(nodes, &[], &[], edges, &[], direction)
}

/// Lays `nodes` out with `frames` around some of them, all in one go:
/// `within[i]` is the innermost frame around node `i`, if any. An edge end
/// past the nodes, `nodes.len() + f`, is frame `f` itself: the line ends
/// at its border. Edges that name neither are dropped, and so is an edge
/// between a frame and what it holds. `holds` keep boxes against others
/// ([`hold`]): one held into another rank is a line that ranks and orders
/// the two and is not drawn, as `dot`'s invisible edge; the rest hold a
/// box in its neighbor's rank.
pub fn framed(
    nodes: &[Node],
    frames: &[Frame],
    within: &[Option<usize>],
    edges: &[Edge],
    holds: &[hold::Hold],
    direction: Direction,
) -> Layout {
    spaced(
        nodes,
        frames,
        within,
        edges,
        holds,
        direction,
        Spacing::default(),
    )
}

/// [`framed`], the boxes as far apart as `spacing` asks.
pub fn spaced(
    nodes: &[Node],
    frames: &[Frame],
    within: &[Option<usize>],
    edges: &[Edge],
    holds: &[hold::Hold],
    direction: Direction,
    spacing: Spacing,
) -> Layout {
    let grown = level_room(nodes, edges, direction);
    let nodes = grown.as_slice();
    let n = nodes.len();
    let mut same: Vec<(usize, hold::Same)> = Vec::new();
    let mut along: Vec<(usize, usize, usize)> = Vec::new();
    let mut unheld: Vec<(usize, hold::Unheld)> = Vec::new();
    let mut lines = edges.to_vec();
    // Where the lines lead along the flow, between boxes: a hold into
    // another rank that they lead the other way would turn a line around.
    let mut leads: Vec<Vec<usize>> = vec![Vec::new(); n];
    for edge in edges {
        if edge.from < n && edge.to < n && edge.from != edge.to && edge.level.is_none() {
            leads[edge.from].push(edge.to);
        }
    }
    for (index, held) in holds.iter().enumerate() {
        let after = match held.word.place(direction) {
            hold::Place::Beside { after } => Some(after),
            hold::Place::Level => None,
            hold::Place::Rank { later } => {
                if let Some(why) = hold::ranked_check(n, within, held) {
                    unheld.push((index, why));
                    continue;
                }
                let (upper, lower) = if later {
                    (held.beside, held.node)
                } else {
                    (held.node, held.beside)
                };
                if reaches(&leads, lower, upper) {
                    unheld.push((index, hold::Unheld::Against));
                    continue;
                }
                leads[upper].push(lower);
                lines.push(Edge {
                    ends: [0.0; 2],
                    from: upper,
                    to: lower,
                    label_width: 0.0,
                    label_height: 0.0,
                    hidden: true,
                    apart: true,
                    marked: false,
                    mark: 0,
                    arrival: 0,
                    departure: 0,
                    label_before: None,
                    level: None,
                    tree: None,
                    ranks: 1,
                });
                along.push((index, upper, lower));
                continue;
            }
        };
        same.push((
            index,
            hold::Same {
                node: held.node,
                beside: held.beside,
                after,
            },
        ));
    }
    let kept: Vec<hold::Same> = same.iter().map(|(_, hold)| *hold).collect();
    let mut laid = in_ranks(nodes, frames, within, &lines, &kept, (direction, spacing));
    laid.routes.truncate(edges.len());
    unheld.extend(laid.unheld.iter().map(|&(at, why)| (same[at].0, why)));
    // A box held into another rank that the lines rank the other way.
    let middle = |r: Rect| match direction {
        Direction::Down => r.y + r.h / 2.0,
        Direction::Right => r.x + r.w / 2.0,
    };
    for (index, upper, lower) in along {
        if middle(laid.nodes[lower]) <= middle(laid.nodes[upper]) + 0.5 {
            unheld.push((index, hold::Unheld::Against));
        }
    }
    unheld.sort_by_key(|(index, _)| *index);
    laid.unheld = unheld;
    laid
}

/// Whether `leads` (for each box, the boxes its lines lead to) lead from
/// `from` to `to`.
fn reaches(leads: &[Vec<usize>], from: usize, to: usize) -> bool {
    let mut seen = vec![false; leads.len()];
    let mut stack = vec![from];
    while let Some(at) = stack.pop() {
        if at == to {
            return true;
        }
        if std::mem::replace(&mut seen[at], true) {
            continue;
        }
        stack.extend(leads[at].iter().copied().filter(|&next| !seen[next]));
    }
    false
}

/// [`framed`] with every hold in its neighbor's rank.
fn in_ranks(
    nodes: &[Node],
    frames: &[Frame],
    within: &[Option<usize>],
    edges: &[Edge],
    holds: &[hold::Same],
    (direction, spacing): (Direction, Spacing),
) -> Layout {
    let n = nodes.len();
    if n == 0 {
        return Layout {
            nodes: Vec::new(),
            routes: vec![
                Route {
                    points: Vec::new(),
                    label_at: (0.0, 0.0),
                    label_width: 0.0,
                    label_height: 0.0,
                };
                edges.len()
            ],
            frames: vec![Rect::default(); frames.len()],
            width: 0.0,
            height: 0.0,
            unheld: (0..holds.len())
                .map(|i| (i, hold::Unheld::Missing))
                .collect(),
        };
    }

    let mut tree = (!frames.is_empty()).then(|| nest::Tree::new(frames, within, n, direction));
    // A line within a rank holds its second box beside its first, as a
    // hold does. Where that cannot be it is a line like any other: the
    // two are joined by another line, or lie in different frames.
    let wanted: Vec<(usize, hold::Same)> = edges
        .iter()
        .enumerate()
        .filter_map(|(index, edge)| {
            let after = edge.level?;
            let hold = hold::Same {
                node: edge.to,
                beside: edge.from,
                after: Some(after),
            };
            let boxes = edge.from < n && edge.to < n && edge.from != edge.to;
            // Room a box keeps on the side the line would run, for a note
            // or its own loop, is in its way.
            let clear = boxes && {
                let (first, second) = (&nodes[edge.from], &nodes[edge.to]);
                let (leaves, arrives) = if after {
                    (first.loop_extra, second.before)
                } else {
                    (first.before, second.loop_extra)
                };
                leaves == 0.0 && arrives == 0.0
            };
            (clear && !edge.hidden).then_some((index, hold))
        })
        .collect();
    let between: Vec<Edge> = edges
        .iter()
        .filter(|edge| edge.level.is_none())
        .copied()
        .collect();
    let every: Vec<hold::Same> = wanted
        .iter()
        .map(|(_, hold)| *hold)
        .chain(holds.iter().copied())
        .collect();
    // A held box is ranked as one with its neighbor; across frames, their
    // frames share that rank (docs/adr/0038).
    let (mut holds, unheld) = hold::check(n, within, tree.as_ref(), wanted.len(), &between, &every);
    let same_frame =
        |a: usize, b: usize| within.get(a).copied().flatten() == within.get(b).copied().flatten();
    let same_holds: Vec<hold::Same> = holds
        .iter()
        .copied()
        .filter(|h| same_frame(h.node, h.beside))
        .collect();
    let group = hold::groups(n, &same_holds);
    // Each such line that holds, with the room it asks for. One whose
    // hold is not kept runs within the rank all the same where its boxes
    // stand in one already (the same line written twice, or back): as
    // an edge it would join two boxes of one rank, and be lost.
    let mut level: Vec<Option<Level>> = vec![None; edges.len()];
    for (at, (index, hold)) in wanted.iter().enumerate() {
        let kept = !unheld.iter().any(|(not, _)| *not == at);
        if kept || (same_frame(hold.node, hold.beside) && group[hold.node] == group[hold.beside]) {
            level[*index] = Some(Level {
                after: hold.after == Some(true),
                kept,
                span: spacing.cross,
            });
        }
    }
    let unheld: Vec<(usize, hold::Unheld)> = unheld
        .into_iter()
        .filter(|(index, _)| *index >= wanted.len())
        .map(|(index, why)| (index - wanted.len(), why))
        .collect();
    // The ranks know nothing of such a line: it is no edge to them. The
    // box it holds keeps room on the side it is held from, for the line,
    // its heads, its multiplicities and its label; across frames, that
    // room sits in the gap between the frames instead.
    let written = edges;
    let mut roomy = nodes.to_vec();
    let mut inner = edges.to_vec();
    // One whose hold could not be is a line like any other from here on.
    for (edge, line) in inner.iter_mut().zip(&level) {
        if line.is_none() {
            edge.level = None;
        }
    }
    let span_of = |edge: &Edge| {
        let label = match direction {
            Direction::Down => edge.label_width,
            Direction::Right => edge.label_height,
        };
        let marks = if edge.marked { 2.0 * LEVEL_MARK } else { 0.0 };
        (label + 2.0 * LEVEL_END + marks + edge.ends[0] + edge.ends[1]).max(spacing.cross)
    };
    let leveled: Vec<bool> = level.iter().map(Option::is_some).collect();
    for (index, line) in level.iter_mut().enumerate() {
        let Some(line) = line else { continue };
        let edge = written[index];
        // Of the lines between the same two only one holds: the room it
        // asks for is that of the widest label among them, which all
        // stand between the two.
        line.span = written
            .iter()
            .enumerate()
            .filter(|(at, other)| leveled[*at] && same_pair(other, &edge))
            .map(|(_, other)| span_of(other))
            .fold(span_of(&edge), f32::max);
        if same_frame(edge.from, edge.to) {
            let held = &mut roomy[edge.to];
            let side = if line.after {
                &mut held.before
            } else {
                &mut held.loop_extra
            };
            if line.kept {
                *side += line.span - spacing.cross;
            }
        }
        inner[index] = Edge {
            from: usize::MAX,
            to: usize::MAX,
            ..edge
        };
    }
    // Overhangs (a lollipop's label above or below its circle) keep
    // neighboring boxes and notes clear without blocking level holds
    // (REQ-190). A note on that side stands past the overhang; a level
    // line runs along the circle itself and shares the same span.
    for (orig, node) in nodes.iter().zip(&mut roomy) {
        let before = orig.before + orig.overhang_before;
        let after = orig.loop_extra + orig.overhang_after;
        node.before = node.before.max(before);
        node.loop_extra = node.loop_extra.max(after);
    }
    let cross_wanted: Vec<(usize, hold::Same)> = wanted
        .iter()
        .copied()
        .filter(|&(idx, h)| !same_frame(h.node, h.beside) && level[idx].is_some_and(|l| l.kept))
        .collect();
    let cross_only: Vec<hold::Same> = cross_wanted.iter().map(|&(_, h)| h).collect();
    let grouped = hold::ranked(&inner, &group);
    let (rank, back) = match &tree {
        Some(tree) => {
            let (mut r, mut b, cross_kept) = nest::ranks(tree, &grouped, &group, &cross_only);
            if cross_kept.iter().any(|&k| !k) {
                let mut retry_cross = Vec::new();
                for ((edge_idx, ch), ok) in cross_wanted.iter().copied().zip(cross_kept) {
                    if ok {
                        retry_cross.push(ch);
                    } else {
                        level[edge_idx] = None;
                        inner[edge_idx] = Edge {
                            level: None,
                            ..written[edge_idx]
                        };
                        holds.retain(|h| *h != ch);
                    }
                }
                let regrouped = hold::ranked(&inner, &group);
                (r, b, _) = nest::ranks(tree, &regrouped, &group, &retry_cross);
            }
            // A second opposite line across frames between two boxes that
            // share a rank already runs within that rank as well.
            let mut promoted = false;
            for &(idx, ch) in &wanted {
                if level[idx].is_none()
                    && !same_frame(ch.node, ch.beside)
                    && r[group[ch.node]] == r[group[ch.beside]]
                {
                    let edge = written[idx];
                    let span = span_of(&edge);
                    level[idx] = Some(Level {
                        after: ch.after == Some(true),
                        kept: false,
                        span,
                    });
                    for (other_idx, other_line) in level.iter_mut().enumerate() {
                        if let Some(ol) = other_line
                            && same_pair(&written[other_idx], &edge)
                        {
                            ol.span = ol.span.max(span);
                        }
                    }
                    inner[idx] = Edge {
                        from: usize::MAX,
                        to: usize::MAX,
                        ..edge
                    };
                    promoted = true;
                }
            }
            if promoted {
                let active_cross: Vec<hold::Same> = holds
                    .iter()
                    .copied()
                    .filter(|h| !same_frame(h.node, h.beside))
                    .collect();
                let regrouped = hold::ranked(&inner, &group);
                (r, b, _) = nest::ranks(tree, &regrouped, &group, &active_cross);
            }
            (r, b)
        }
        None => ranks(n, &grouped),
    };
    let cross_gaps: Vec<(usize, usize, f32)> = level
        .iter()
        .enumerate()
        .filter_map(|(idx, l)| {
            let l = (*l)?;
            let e = &written[idx];
            (l.kept && !same_frame(e.from, e.to)).then_some((e.from, e.to, l.span))
        })
        .collect();
    let mut held_real = vec![false; n];
    for h in &holds {
        if h.node < n {
            held_real[h.node] = true;
        }
        if h.beside < n {
            held_real[h.beside] = true;
        }
    }
    for (idx, l) in level.iter().enumerate() {
        if l.is_some() {
            let e = &written[idx];
            if e.from < n {
                held_real[e.from] = true;
            }
            if e.to < n {
                held_real[e.to] = true;
            }
        }
    }
    // Keep the original per-node note room before `roomy` folds in level-edge
    // spans and lollipop overhangs so `straight::merge` and frame detours treat
    // only real reserved note rooms as solid obstacles.
    let orig_before: Vec<f32> = nodes.iter().map(|node| node.before).collect();
    let (nodes, edges) = (roomy.as_slice(), inner.as_slice());
    // A box of rank r takes rank 2r: every line passes a rank between its
    // boxes, where a label takes room (docs/adr/0020).
    let rank: Vec<usize> = (0..n).map(|x| 2 * rank[group[x]]).collect();
    let spans = tree
        .as_ref()
        .map_or_else(Vec::new, |tree| nest::spans(tree, &rank));
    let nested = tree.as_ref().map(|tree| (tree, spans.as_slice()));
    let Built {
        mut slots,
        mut rows,
        chains,
        first,
        frames: held,
        labels,
    } = slots_of(nodes, edges, &rank, &back, direction, nested);
    for slot in &mut slots {
        slot.gap = spacing.cross;
    }
    let mut borders = Vec::new();
    let mut ports = Vec::new();
    let mut jogs = nest::Jogs::new();
    let mut room = Vec::new();
    let framing = tree.as_ref().map(|tree| (held.as_slice(), tree.count()));
    let flat: Vec<bool> = slots
        .iter()
        .map(|slot| slot.real.is_some_and(|real| nodes[real].flat))
        .collect();
    doubled::order_ranks(&mut rows, &mut slots, framing, &holds);
    let flips = doubled::label_sides(&mut slots, &rows, &chains, &labels, edges, direction);
    room_for_labels(nodes, &mut slots, &rows, &chains, edges, &labels);
    match &mut tree {
        Some(tree) => {
            // A frame too narrow for the lines to pass its name grows, once.
            for attempt in 0..2 {
                borders = place_framed(
                    nodes,
                    &mut slots,
                    &rows,
                    &held,
                    tree,
                    &cross_gaps,
                    &held_real,
                );
                ports = self::ports(nodes, &slots, &chains, edges, &labels);
                let placer = nest::Placer::new(&slots, &rows, &held, tree, &cross_gaps);
                for mut wants in doubled::point_wants(&slots, &rows, &chains, &ports, &flat) {
                    nest::clamp_in_frame_dummies(&mut wants, &slots, &held, tree.count());
                    placer.fit(&mut slots, &mut borders, &wants);
                }
                // Where a line meets a frame's border follows it.
                for wants in doubled::anchor_wants(&slots, &rows) {
                    placer.fit(&mut slots, &mut borders, &wants);
                }
                ports = self::ports(nodes, &slots, &chains, edges, &labels);
                if direction != Direction::Down {
                    break;
                }
                let lines = nest::Lines {
                    slots: &slots,
                    chains: &chains,
                    first: &first,
                    ports: &ports,
                    frames: &held,
                    edges,
                };
                let short;
                (jogs, room, short) = nest::jogs(tree, &spans, &borders, &lines);
                // A point before a pass beside a frame's name heads for it.
                for wants in doubled::pass_wants(&slots, &rows, &chains, &jogs) {
                    placer.fit(&mut slots, &mut borders, &wants);
                }
                if short.is_empty() || attempt == 1 {
                    break;
                }
                for (frame, width) in short {
                    let pad = &mut tree.pads[frame];
                    pad.min_cross = pad.min_cross.max(width);
                }
            }
        }
        None => {
            place_across(nodes, &mut slots, &rows, &held_real);
            ports = self::ports(nodes, &slots, &chains, edges, &labels);
            for (row, wants) in rows
                .iter()
                .zip(doubled::point_wants(&slots, &rows, &chains, &ports, &flat))
            {
                fit_to(&mut slots, row, &wants);
            }
            ports = self::ports(nodes, &slots, &chains, edges, &labels);
        }
    }
    let gap_count = rows.len().saturating_sub(1);
    let Tracked {
        tracks,
        counts,
        into_box,
        arrive,
    } = tracks(
        &slots, edges, &chains, &ports, &first, &jogs, gap_count, &back,
    );
    let mut gaps = doubled::rank_gaps(&counts, &into_box, spacing.along);
    // A gap a line arrives back up from bends its lines further down.
    for (gap, &arrives) in gaps.iter_mut().zip(&arrive) {
        if arrives {
            *gap += ARRIVE;
        }
    }
    // Lines within a rank that pass boxes between their two run over and
    // under them in lanes (`level_route`): the gaps beside their rank, or
    // the frame they stand in where it begins or ends there, keep room.
    let mut lanes = Lanes::of(
        &level,
        written,
        (&rank, &rows, &slots),
        (within, frames, &spans, tree.as_ref()),
        direction,
    );
    lanes.keep_notes((nodes, &slots, &rows), (within, &spans));
    // Where frames end and begin, a gap grows by their room; lines bend
    // past the frames that end there.
    let stacks = tree
        .as_ref()
        .map(|tree| nest::Stacks::new(tree, &spans, &room, (&lanes.above, &lanes.below)));
    let (ending, beginning) = match &stacks {
        Some(stacks) => stacks.zones(&spans, rows.len()),
        None => (vec![0.0; rows.len()], vec![0.0; rows.len()]),
    };
    for (index, gap) in gaps.iter_mut().enumerate() {
        *gap += ending[index] + beginning[index + 1];
        *gap = gap.max(lanes.gaps.get(index).copied().unwrap_or(0.0));
    }
    join::room(&mut gaps, edges, &chains, &rows, n);
    end_room(&mut gaps, edges, &chains, &rows);
    note_room(&mut gaps, nodes, &slots, &rows);
    let bands = place_along(&mut slots, &rows, &gaps);
    let rects: Vec<Rect> = (0..n).map(|i| rect_of(&slots, i, direction)).collect();
    let frame_rects: Vec<Rect> = match (&tree, &stacks) {
        (Some(tree), Some(stacks)) => (0..tree.count())
            .map(|f| frame_rect(f, &spans, &bands, &borders, stacks, tree, direction))
            .collect(),
        _ => Vec::new(),
    };
    // The lines within a rank, each between its two boxes; those that
    // join the same two run side by side, their labels on either side.
    // Those that pass boxes between stay inside the frame both stand in.
    let mut level_routes: Vec<Option<Route>> = vec![None; written.len()];
    for (index, line) in level.iter().enumerate() {
        let Some(line) = line else { continue };
        let edge = &written[index];
        let same = |at: &usize| level[*at].is_some() && same_pair(&written[*at], edge);
        let count = (0..written.len()).filter(same).count();
        let nth = (0..index).filter(same).count();
        let along = (0..written.len())
            .filter(same)
            .map(|at| match direction {
                Direction::Down => written[at].label_height,
                Direction::Right => written[at].label_width,
            })
            .fold(0.0, f32::max);
        let others: Vec<Rect> = rects
            .iter()
            .enumerate()
            .filter(|(at, _)| *at != edge.from && *at != edge.to)
            .map(|(_, rect)| *rect)
            .collect();
        let shared_frame = if same_frame(edge.from, edge.to) {
            within.get(edge.from).copied().flatten()
        } else {
            tree.as_ref()
                .and_then(|t| nest::common_frame(t, edge.from, edge.to))
        };
        let bound =
            shared_frame.and_then(|f| Some((*frame_rects.get(f)?, frames.get(f)?.name.height)));
        let cross_middle = (!same_frame(edge.from, edge.to))
            .then(|| {
                let t = tree.as_ref()?;
                let (fa, fb) = nest::parting(t.holders.get(edge.from)?, t.holders.get(edge.to)?);
                let turn = |r: Rect| match direction {
                    Direction::Down => (r.x, r.right()),
                    Direction::Right => (r.y, r.bottom()),
                };
                let (ax, ar) = turn(rects[edge.from]);
                let (bx, br) = turn(rects[edge.to]);
                let (lo, hi) = if ax <= bx {
                    let l = fa
                        .and_then(|f| frame_rects.get(f))
                        .map_or(ar, |r| turn(*r).1);
                    let h = fb
                        .and_then(|f| frame_rects.get(f))
                        .map_or(bx, |r| turn(*r).0);
                    (l, h)
                } else {
                    let l = fb
                        .and_then(|f| frame_rects.get(f))
                        .map_or(br, |r| turn(*r).1);
                    let h = fa
                        .and_then(|f| frame_rects.get(f))
                        .map_or(ax, |r| turn(*r).0);
                    (l, h)
                };
                (hi > lo).then_some((lo + hi) / 2.0)
            })
            .flatten();
        level_routes[index] = Some(level_route(
            [
                (rects[edge.from], nodes[edge.from].short),
                (rects[edge.to], nodes[edge.to].short),
            ],
            &others,
            bound,
            cross_middle,
            edge,
            line,
            (nth, count, along),
            direction,
        ));
    }
    // Each end of a chain is a box: a node, or a point on a frame's border
    // where its anchor lies, across the flow.
    let ends: Vec<Option<Rect>> = slots
        .iter()
        .map(|slot| match (slot.real, slot.anchor) {
            (Some(real), _) => Some(rects[real]),
            (None, Some((frame, _))) => frame_rects.get(frame).map(|rect| {
                // Where its line comes in, the border it meets first; where
                // it leaves, the last: a frame of one rank is both.
                let entered = !slot.preds.is_empty();
                let cross = slot.cross;
                match direction {
                    Direction::Down => Rect {
                        x: cross,
                        y: if entered { rect.y } else { rect.bottom() },
                        w: 0.0,
                        h: 0.0,
                    },
                    Direction::Right => Rect {
                        x: if entered { rect.x } else { rect.right() },
                        y: cross,
                        w: 0.0,
                        h: 0.0,
                    },
                }
            }),
            (None, None) => None,
        })
        .collect();
    let valid = |end: usize| end < n + frames.len();
    let mut routes = Vec::with_capacity(edges.len());
    let mut loops = vec![Loops::default(); n];
    for (index, edge) in edges.iter().enumerate() {
        let looped = edge.from == edge.to;
        if edge.hidden || !valid(edge.from) || !valid(edge.to) || looped && edge.from >= n {
            routes.push(Route {
                points: Vec::new(),
                label_at: (0.0, 0.0),
                label_width: 0.0,
                label_height: 0.0,
            });
            continue;
        }
        let (points, label_at) = if looped {
            let (half, reach) = loops[edge.from].next(
                (edge.label_width, edge.label_height),
                edge.marked,
                direction,
            );
            // Around the middle of the side after the box, where its
            // outline is.
            let rect = rects[edge.from];
            let side = match direction {
                Direction::Down => (rect.y, rect.bottom()),
                Direction::Right => (rect.x, rect.right()),
            };
            let (low, high) = Short::span(nodes[edge.from].short, Face::After, side);
            let points = orthogonal(
                &self_loop((rect, (low + high) / 2.0), half, reach, direction),
                direction,
            );
            let label_at = loop_label(&points, edge, direction);
            (points, label_at)
        } else {
            let bends: Vec<f32> = bands[first[index]..]
                .iter()
                .zip(&tracks[index])
                .enumerate()
                .map(|(step, (band, &track))| {
                    let gap = first[index] + step;
                    let arrives = arrive.get(gap).is_some_and(|&a| a);
                    band.1
                        + ending[gap]
                        + JOG
                        + if arrives { ARRIVE } else { 0.0 }
                        + track as f32 * TRACK
                })
                .collect();
            let passes: Vec<Pass> = (0..chains[index].len().saturating_sub(1))
                .flat_map(|step| {
                    jogs.get(&(index, step))
                        .into_iter()
                        .flatten()
                        .map(move |jog| (step, jog))
                })
                .filter_map(|(step, jog)| {
                    let rect = frame_rects.get(jog.frame)?;
                    let name = frames[jog.frame].name;
                    let y = rect.y + name.height + nest::UNDER_NAME + jog.track as f32 * TRACK;
                    Some(Pass {
                        step,
                        beside: jog.above,
                        back: jog.below,
                        y,
                    })
                })
                .collect();
            let mut points = forward_route(
                &chains[index],
                &slots,
                &ends,
                (&bends, &passes),
                ports[index],
                direction,
            );
            // A back edge's chain runs from its target down to its source.
            if back[index] {
                points.reverse();
            }
            // Placed beside its line once the small steps are gone.
            (points, (0.0, 0.0))
        };
        routes.push(Route {
            points,
            label_at,
            label_width: edge.label_width,
            label_height: edge.label_height,
        });
    }

    // The room kept beside each box belongs to what was placed: a note in
    // it stays inside a nested state's frame.
    let kept: Vec<Rect> = slots
        .iter()
        .filter(|slot| slot.real.is_some())
        .map(|slot| match direction {
            Direction::Down => Rect {
                x: slot.cross,
                y: slot.primary,
                w: slot.pack_cross,
                h: slot.box_along,
            },
            Direction::Right => Rect {
                x: slot.primary,
                y: slot.cross,
                w: slot.box_along,
                h: slot.pack_cross,
            },
        })
        .collect();
    // No small steps (`straight`): each line between the boxes it joins.
    let end_of = |at: usize| -> Option<straight::End> {
        if at < n {
            Some(straight::End {
                rect: rects[at],
                flat: nodes[at].flat,
            })
        } else {
            frame_rects
                .get(at - n)
                .map(|&rect| straight::End { rect, flat: true })
        }
    };
    let ends: Vec<_> = edges
        .iter()
        .map(|edge| {
            if edge.from == edge.to || edge.hidden {
                (None, None)
            } else {
                (end_of(edge.from), end_of(edge.to))
            }
        })
        .collect();
    // The labels keep their room: a run moves off them too, and each label
    // then follows its own line.
    let label_rect = |index: usize, points: &[(f32, f32)]| {
        let slot = &slots[chains[index][labels[index]?]];
        let edge = &edges[index];
        let (x, y) = doubled::label_beside(points, slot, edge, flips[index], direction);
        Some(Rect {
            x,
            y,
            w: edge.label_width,
            h: edge.label_height,
        })
    };
    let mut lines: Vec<Vec<(f32, f32)>> = routes.iter().map(|r| r.points.clone()).collect();
    // The names of the frames, which lines keep off.
    let names: Vec<Rect> = frames
        .iter()
        .zip(&frame_rects)
        .filter_map(|(frame, rect)| {
            let name = frame.name;
            (name.width > 0.0).then_some(match direction {
                Direction::Down => Rect {
                    x: rect.x + name.share * rect.w + name.offset,
                    y: rect.y,
                    w: name.width,
                    h: name.height,
                },
                Direction::Right => Rect {
                    x: rect.x,
                    y: rect.y + name.share * rect.h + name.offset,
                    w: name.height,
                    h: name.width,
                },
            })
        })
        .collect();
    // A line back against the flow leaves a diamond's corner another line
    // takes.
    let level_ends: Vec<(f32, f32)> = level_routes
        .iter()
        .flatten()
        .flat_map(|route| route.points.first().into_iter().chain(route.points.last()))
        .copied()
        .collect();
    corner::apart(
        &mut lines,
        &corner::Around {
            edges,
            back: &back,
            nodes,
            rects: &rects,
            frames: &frame_rects,
            names: &names,
            taken: &level_ends,
            label: &label_rect,
            direction,
        },
    );
    straight::unjog(&mut lines, &ends, &rects, &label_rect);
    // Then one step where there were several: a run moved keeps off the
    // boxes and the names of the frames, and out of frames it was not in.
    // The label of a line within a rank is in the way like a box.
    let level_labels: Vec<Rect> = level_routes
        .iter()
        .flatten()
        .filter_map(|route| {
            (route.label_width > 0.0).then_some(Rect {
                x: route.label_at.0,
                y: route.label_at.1,
                w: route.label_width,
                h: route.label_height,
            })
        })
        .collect();
    let note_rooms: Vec<Rect> = orig_before
        .iter()
        .enumerate()
        .filter_map(|(i, &before)| {
            if before <= 0.0 {
                return None;
            }
            let r = rects[i];
            Some(match direction {
                Direction::Down => Rect {
                    x: r.x - before,
                    y: r.y,
                    w: before,
                    h: r.h,
                },
                Direction::Right => Rect {
                    x: r.x,
                    y: r.y - before,
                    w: r.w,
                    h: before,
                },
            })
        })
        .collect();
    let solids: Vec<Rect> = rects
        .iter()
        .copied()
        .chain(note_rooms.iter().copied())
        .chain(names.iter().copied())
        .chain(level_labels.iter().copied())
        .collect();
    straight::merge(
        &mut lines,
        &solids,
        &frame_rects,
        &label_rect,
        direction == Direction::Down,
    );
    bundle::share(&mut bundle::Drawn {
        routes: &mut lines,
        edges,
        chains: &chains,
        rows: &rows,
        slots: &slots,
        rects: &rects,
        nodes,
        back: &back,
        direction,
    });
    join::trees(&mut lines, edges, &rects, direction);
    let mut detoured_labels: Vec<Option<(f32, f32)>> = vec![None; edges.len()];
    if let Some(ref tree) = tree
        && !frame_rects.is_empty()
    {
        detour_foreign_frames(
            &mut lines,
            &mut detoured_labels,
            edges,
            nodes,
            &rects,
            &frame_rects,
            &names,
            &note_rooms,
            &level_routes,
            &level_labels,
            &label_rect,
            tree,
        );
    }
    for (index, (route, line)) in routes.iter_mut().zip(lines).enumerate() {
        if let Some(at) = detoured_labels[index] {
            route.label_at = at;
        } else if let Some(rect) = label_rect(index, &line) {
            route.label_at = (rect.x, rect.y);
        }
        route.points = line;
    }
    for (route, level) in routes.iter_mut().zip(level_routes) {
        if let Some(level) = level {
            *route = level;
        }
    }
    Layout {
        unheld,
        ..normalize(rects, routes, frame_rects, &kept)
    }
}

type LabelRect<'a> = &'a dyn Fn(usize, &[(f32, f32)]) -> Option<Rect>;

/// Re-routes any cross-frame edge whose horizontal track sliced through an
/// unrelated sibling frame (for example a long edge between two packages that
/// shares a rank gap with a third package standing between them) using the
/// obstacle-avoiding orthogonal router (`route::route`).
#[allow(clippy::too_many_arguments)]
fn detour_foreign_frames(
    lines: &mut [Vec<(f32, f32)>],
    label_spots: &mut [Option<(f32, f32)>],
    edges: &[Edge],
    nodes: &[Node],
    rects: &[Rect],
    frame_rects: &[Rect],
    frame_names: &[Rect],
    note_rooms: &[Rect],
    level_routes: &[Option<Route>],
    level_labels: &[Rect],
    label_rect: LabelRect<'_>,
    tree: &nest::Tree,
) {
    const MAX_DETOURS: usize = 24;
    let n = nodes.len();
    let own_frames = |end_idx: usize| -> Vec<usize> {
        let Some(end) = tree.end(end_idx) else {
            return Vec::new();
        };
        let mut owned = tree.around_end(end).to_vec();
        if let nest::End::Frame(f) = end {
            owned.push(f);
        }
        owned
    };
    let ancestor_frames = |end_idx: usize| -> Vec<usize> {
        tree.end(end_idx)
            .map_or_else(Vec::new, |end| tree.around_end(end).to_vec())
    };
    let end_geom = |end_idx: usize| -> Option<route::End> {
        if end_idx < n {
            Some(route::End {
                rect: rects[end_idx],
                flat: nodes[end_idx].flat,
            })
        } else {
            frame_rects
                .get(end_idx - n)
                .map(|&rect| route::End { rect, flat: true })
        }
    };

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    for r in rects {
        min_x = min_x.min(r.x);
        min_y = min_y.min(r.y);
    }
    for r in frame_rects {
        if r.w > 0.0 || r.h > 0.0 {
            min_x = min_x.min(r.x);
            min_y = min_y.min(r.y);
        }
    }
    let origin = (
        if min_x.is_finite() { min_x - 36.0 } else { 0.0 },
        if min_y.is_finite() { min_y - 36.0 } else { 0.0 },
    );

    // Identify offending edges first so re-routing them sees stable geometry.
    let mut offenders: Vec<(usize, Rect)> = Vec::new();
    for (index, edge) in edges.iter().enumerate() {
        if edge.hidden || edge.from == edge.to || lines[index].len() < 2 {
            continue;
        }
        let own_from = own_frames(edge.from);
        let own_to = own_frames(edge.to);
        let cut_frame = frame_rects.iter().enumerate().find_map(|(f, &fr)| {
            if fr.w <= 0.0 || fr.h <= 0.0 || own_from.contains(&f) || own_to.contains(&f) {
                return None;
            }
            lines[index]
                .windows(2)
                .any(|seg| route::cuts(fr, seg[0], seg[1]))
                .then_some(fr)
        });
        if let Some(fr) = cut_frame {
            offenders.push((index, fr));
        }
    }
    if offenders.is_empty() {
        return;
    }
    offenders.truncate(MAX_DETOURS);
    let offending: std::collections::HashSet<usize> = offenders.iter().map(|&(i, _)| i).collect();

    // Seed known labels with level-edge labels and every non-offending edge's
    // label so detoured routes and labels stay clear of existing text.
    let mut placed_labels: Vec<Rect> = level_labels.to_vec();
    for (oi, pts) in lines.iter().enumerate() {
        if !offending.contains(&oi)
            && pts.len() >= 2
            && let Some(r) = label_rect(oi, pts)
        {
            placed_labels.push(r);
        }
    }

    let collinear_overlap = |a: (f32, f32), b: (f32, f32), c: (f32, f32), d: (f32, f32)| -> f32 {
        let ah = (a.1 - b.1).abs() < 0.25;
        let av = (a.0 - b.0).abs() < 0.25;
        let ch = (c.1 - d.1).abs() < 0.25;
        let cv = (c.0 - d.0).abs() < 0.25;
        if ah && ch && (a.1 - c.1).abs() < 0.5 {
            (a.0.max(b.0).min(c.0.max(d.0)) - a.0.min(b.0).max(c.0.min(d.0))).max(0.0)
        } else if av && cv && (a.0 - c.0).abs() < 0.5 {
            (a.1.max(b.1).min(c.1.max(d.1)) - a.1.min(b.1).max(c.1.min(d.1))).max(0.0)
        } else {
            0.0
        }
    };

    for (index, cut_fr) in offenders {
        let edge = &edges[index];
        let (Some(from_end), Some(to_end)) = (end_geom(edge.from), end_geom(edge.to)) else {
            continue;
        };
        let own_from = own_frames(edge.from);
        let own_to = own_frames(edge.to);
        let anc_from = ancestor_frames(edge.from);
        let anc_to = ancestor_frames(edge.to);
        // `route::route` expects the endpoint rects themselves to be present in
        // `obstacles` so paths leave outward from their ports and never cut back
        // through their own source/target boxes (and labels avoid endpoints too).
        let mut obstacles: Vec<Rect> = Vec::with_capacity(
            rects.len() + frame_rects.len() + frame_names.len() + note_rooms.len(),
        );
        for &r in rects {
            if r.w > 0.0 || r.h > 0.0 {
                obstacles.push(r);
            }
        }
        let mut own = Vec::new();
        for (fi, &fr) in frame_rects.iter().enumerate() {
            if fr.w <= 0.0 || fr.h <= 0.0 {
                continue;
            }
            if anc_from.contains(&fi) || anc_to.contains(&fi) {
                own.push(fr);
            } else {
                obstacles.push(fr);
            }
        }
        obstacles.extend(frame_names.iter().copied());
        obstacles.extend(note_rooms.iter().copied());

        let mut other_lines = Vec::new();
        let mut used = Vec::new();
        for (oi, pts) in lines.iter().enumerate() {
            if oi == index || pts.len() < 2 {
                continue;
            }
            for seg in pts.windows(2) {
                other_lines.push((seg[0], seg[1]));
            }
            used.push(pts[0]);
            if let Some(&last) = pts.last() {
                used.push(last);
            }
        }
        for level in level_routes.iter().flatten() {
            if level.points.len() < 2 {
                continue;
            }
            for seg in level.points.windows(2) {
                other_lines.push((seg[0], seg[1]));
            }
            used.push(level.points[0]);
            if let Some(&last) = level.points.last() {
                used.push(last);
            }
        }

        let around = route::Surroundings {
            obstacles,
            frames: own,
            lines: other_lines,
            labels: placed_labels.clone(),
            used,
            origin,
        };
        let still_cuts = |pts: &[(f32, f32)]| -> bool {
            frame_rects.iter().enumerate().any(|(fi, &fr)| {
                if fr.w <= 0.0 || fr.h <= 0.0 || own_from.contains(&fi) || own_to.contains(&fi) {
                    return false;
                }
                pts.windows(2).any(|seg| route::cuts(fr, seg[0], seg[1]))
            })
        };
        let eval = |pts: &[(f32, f32)]| -> (usize, f32, f32) {
            let mut crossings = 0usize;
            let mut overlap = 0.0f32;
            let mut length = 0.0f32;
            for seg in pts.windows(2) {
                length += (seg[1].0 - seg[0].0).abs() + (seg[1].1 - seg[0].1).abs();
                for &(oa, ob) in &around.lines {
                    if bundle::crossed(seg[0], seg[1], oa, ob) {
                        crossings += 1;
                    }
                    overlap += collinear_overlap(seg[0], seg[1], oa, ob);
                }
            }
            let bends = pts.len().saturating_sub(2) as f32;
            let score = crossings as f32 * 350.0 + overlap * 10.0 + bends * 30.0 + length;
            (crossings, overlap, score)
        };

        let mut best: Option<(f32, Vec<(f32, f32)>)> = None;
        let mut try_corners = true;
        if let Some(pts) = route::route(from_end, to_end, &around)
            && !still_cuts(&pts)
        {
            let (crossings, overlap, score) = eval(&pts);
            best = Some((score, pts));
            if crossings == 0 && overlap < 0.5 {
                try_corners = false;
            }
        }
        if try_corners {
            // Compare the direct obstacle-avoiding route against detours around
            // the cut frame's free clearance corners so a slightly longer wrap
            // around a frame beats slicing straight across several lines.
            const PAD: f32 = 14.0;
            let corners = [
                (cut_fr.x - PAD, cut_fr.y - PAD),
                (cut_fr.right() + PAD, cut_fr.y - PAD),
                (cut_fr.x - PAD, cut_fr.bottom() + PAD),
                (cut_fr.right() + PAD, cut_fr.bottom() + PAD),
            ];
            for corner in corners {
                let blocked = around.obstacles.iter().any(|&r| {
                    corner.0 >= r.x
                        && corner.0 <= r.right()
                        && corner.1 >= r.y
                        && corner.1 <= r.bottom()
                });
                if blocked {
                    continue;
                }
                if let Some(pts) = route::route_via(from_end, to_end, &[corner], &around)
                    && !still_cuts(&pts)
                {
                    let (_, _, score) = eval(&pts);
                    if best.as_ref().is_none_or(|(b, _)| score < *b) {
                        best = Some((score, pts));
                    }
                }
            }
        }
        if let Some((_, new_pts)) = best {
            if edge.label_width > 0.0 || edge.label_height > 0.0 {
                let mut solids = around.obstacles.clone();
                solids.extend(placed_labels.iter().copied());
                let room = route::LabelRoom {
                    solids: &solids,
                    frames: &around.frames,
                    lines: &around.lines,
                    origin,
                    on_line: false,
                };
                if let Some(center) = route::label_spot_sided(
                    &new_pts,
                    (edge.label_width, edge.label_height),
                    &room,
                    None,
                    edge.label_before,
                ) {
                    let tl = (
                        center.0 - edge.label_width * 0.5,
                        center.1 - edge.label_height * 0.5,
                    );
                    label_spots[index] = Some(tl);
                    placed_labels.push(Rect {
                        x: tl.0,
                        y: tl.1,
                        w: edge.label_width,
                        h: edge.label_height,
                    });
                }
            }
            lines[index] = new_pts;
        }
    }
}

/// A frame on screen: across the flow between its borders, along it from
/// the room before its first rank to the room after its last.
fn frame_rect(
    frame: usize,
    spans: &[nest::Span],
    bands: &[(f32, f32)],
    borders: &[(f32, f32)],
    stacks: &nest::Stacks,
    tree: &nest::Tree,
    direction: Direction,
) -> Rect {
    let Some((first, last)) = spans[frame] else {
        return Rect::default();
    };
    let mut start = bands[first].0 - stacks.before[frame];
    let mut end = bands[last].1 + stacks.after[frame];
    let short = tree.pads[frame].min_along - (end - start);
    if short > 0.0 {
        start -= short / 2.0;
        end += short / 2.0;
    }
    let (left, right) = borders[frame];
    match direction {
        Direction::Down => Rect {
            x: left,
            y: start,
            w: right - left,
            h: end - start,
        },
        Direction::Right => Rect {
            x: start,
            y: left,
            w: end - start,
            h: right - left,
        },
    }
}

/// Ranks and which edges run backward. A self-loop is neither.
fn ranks(n: usize, edges: &[Edge]) -> (Vec<usize>, Vec<bool>) {
    let mut back = vec![false; edges.len()];
    let mut adj = vec![Vec::new(); n];
    for (index, edge) in edges.iter().enumerate() {
        if edge.from == edge.to || edge.from >= n || edge.to >= n {
            continue;
        }
        adj[edge.from].push((edge.to, index));
    }
    let mut color = vec![0u8; n];
    for start in 0..n {
        if color[start] == 0 {
            mark(start, &adj, &mut color, &mut back);
        }
    }

    let mut succ: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    let mut indeg = vec![0usize; n];
    for (index, edge) in edges.iter().enumerate() {
        if edge.from == edge.to || back[index] || edge.from >= n || edge.to >= n {
            continue;
        }
        let step = usize::from(edge.ranks.max(1));
        succ[edge.from].push((edge.to, step));
        indeg[edge.to] += 1;
    }
    let mut rank = vec![0usize; n];
    let mut queue: std::collections::VecDeque<usize> =
        (0..n).filter(|&node| indeg[node] == 0).collect();
    while let Some(node) = queue.pop_front() {
        for &(next, step) in &succ[node] {
            rank[next] = rank[next].max(rank[node] + step);
            indeg[next] -= 1;
            if indeg[next] == 0 {
                queue.push_back(next);
            }
        }
    }
    (rank, back)
}

fn mark(node: usize, adj: &[Vec<(usize, usize)>], color: &mut [u8], back: &mut [bool]) {
    color[node] = 1;
    for &(next, index) in &adj[node] {
        if color[next] == 1 {
            back[index] = true;
        } else if color[next] == 0 {
            mark(next, adj, color, back);
        }
    }
    color[node] = 2;
}

struct Slot {
    real: Option<usize>,
    /// The drawn box, across the flow.
    box_cross: f32,
    /// The drawn box, along the flow.
    box_along: f32,
    /// The room kept before the box, across the flow.
    before: f32,
    /// `box_cross` plus the room kept on both sides.
    pack_cross: f32,
    preds: Vec<usize>,
    succs: Vec<usize>,
    cross: f32,
    primary: f32,
    /// Where a line ends on a frame's border: a point in the frame's first
    /// rank or its last, which the line stops short of at the border. The
    /// frame, and that rank.
    anchor: Option<(usize, usize)>,
    /// For a point right before the end of its line where that end is met
    /// in the middle of its side (a circle, a diamond): that end's slot.
    /// Two such points of one end keep no room between them, so their
    /// lines run together into it, as they meet it.
    meets: Option<usize>,
    /// The room it keeps to a box beside it in its rank ([`Spacing`]).
    gap: f32,
}

impl Slot {
    fn point(real: Option<usize>, anchor: Option<(usize, usize)>) -> Slot {
        Slot {
            real,
            box_cross: 0.0,
            box_along: 0.0,
            before: 0.0,
            pack_cross: 0.0,
            preds: Vec::new(),
            succs: Vec::new(),
            cross: 0.0,
            primary: 0.0,
            anchor,
            meets: None,
            gap: CROSS_GAP,
        }
    }
}

/// The slots, by rank, and what each edge's line passes through.
struct Built {
    slots: Vec<Slot>,
    rows: Vec<Vec<usize>>,
    /// For every edge the slots its line passes through, down the ranks: a
    /// back edge's from its target to its source. Empty for a self-loop
    /// and a hidden back edge.
    chains: Vec<Vec<usize>>,
    /// The rank each chain starts at.
    first: Vec<usize>,
    /// The frames around each slot, outermost first.
    frames: Vec<Vec<usize>>,
    /// For every labelled edge, where along its chain its label lies: a
    /// point in a rank between two ranks of boxes, the one nearest the
    /// middle, as big as the label.
    labels: Vec<Option<usize>>,
}

fn slots_of(
    nodes: &[Node],
    edges: &[Edge],
    rank: &[usize],
    back: &[bool],
    direction: Direction,
    nested: Option<(&nest::Tree, &[nest::Span])>,
) -> Built {
    let n = nodes.len();
    let rows_len = rank.iter().copied().max().unwrap_or(0) + 1;
    let mut slots = Vec::with_capacity(n);
    let mut frames = Vec::with_capacity(n);
    let mut rows = vec![Vec::new(); rows_len];
    let mut real_slot = vec![0usize; n];
    for (index, node) in nodes.iter().enumerate() {
        real_slot[index] = slots.len();
        let (box_cross, box_along) = match direction {
            Direction::Down => (node.width, node.height),
            Direction::Right => (node.height, node.width),
        };
        slots.push(Slot {
            box_cross,
            box_along,
            before: node.before,
            pack_cross: node.before + box_cross + node.loop_extra,
            ..Slot::point(Some(index), None)
        });
        frames.push(nested.map_or_else(Vec::new, |(tree, _)| tree.holders[index].clone()));
        rows[rank[index]].push(real_slot[index]);
    }

    use nest::End;
    let end_of = |index: usize| match nested {
        Some((tree, _)) => tree.end(index),
        None => (index < n).then_some(End::Node(index)),
    };
    // The rank a line leaves an end at, or enters it at.
    let rank_of = |end: End, leaving: bool| match (end, nested) {
        (End::Node(x), _) => Some(rank[x]),
        (End::Frame(f), Some((_, spans))) => spans[f].map(|(a, b)| if leaving { b } else { a }),
        (End::Frame(_), None) => None,
    };
    let mut chains = vec![Vec::new(); edges.len()];
    let mut first = vec![0; edges.len()];
    let mut labels = vec![None; edges.len()];
    for (index, edge) in edges.iter().enumerate() {
        // A hidden back edge only breaks a cycle; its line is routed later
        // and should not pull the ranks it would pass.
        let (Some(from), Some(to)) = (end_of(edge.from), end_of(edge.to)) else {
            continue;
        };
        if from == to || back[index] && edge.hidden {
            continue;
        }
        let (top, bottom) = if back[index] { (to, from) } else { (from, to) };
        let (Some(upper), Some(lower)) = (rank_of(top, true), rank_of(bottom, false)) else {
            continue;
        };
        if lower <= upper {
            continue;
        }
        // A line to a frame ends at a point of its own in the frame's
        // first rank, or starts at one in its last.
        let slot_of = |end: End,
                       leaving: bool,
                       slots: &mut Vec<Slot>,
                       frames: &mut Vec<Vec<usize>>,
                       rows: &mut Vec<Vec<usize>>| match end {
            End::Node(x) => real_slot[x],
            End::Frame(f) => {
                let slot = slots.len();
                let at = if leaving { upper } else { lower };
                slots.push(Slot::point(None, Some((f, at))));
                frames.push(nested.map_or_else(Vec::new, |(tree, _)| tree.chain(Some(f))));
                rows[at].push(slot);
                slot
            }
        };
        let mut chain = vec![slot_of(top, true, &mut slots, &mut frames, &mut rows)];
        for (at, row) in rows.iter_mut().enumerate().take(lower).skip(upper + 1) {
            let dummy = slots.len();
            slots.push(Slot::point(None, None));
            // A line from one rank of boxes to the next passes between
            // them inside the frames around both ends only, as it did in the
            // gap between them before the ranks were doubled.
            frames.push(nested.map_or_else(Vec::new, |(tree, spans)| {
                if lower == upper + 2 {
                    let (a, b) = (tree.around_end(top), tree.around_end(bottom));
                    let same = a.iter().zip(b).take_while(|(x, y)| x == y).count();
                    a[..same].to_vec()
                } else {
                    tree.chain(nest::passing(
                        tree,
                        spans,
                        (top, bottom),
                        (upper, lower),
                        at,
                    ))
                }
            }));
            row.push(dummy);
            link(&mut slots, *chain.last().unwrap(), dummy);
            chain.push(dummy);
        }
        let end = slot_of(bottom, false, &mut slots, &mut frames, &mut rows);
        let before = *chain.last().unwrap();
        link(&mut slots, before, end);
        // The points before a round end run together into its middle; not
        // where its lines share its side, each with a place of its own.
        if before != chain[0]
            && slots[end].real.is_some_and(|x| !nodes[x].flat)
            && !shared(nodes, &slots[end])
        {
            slots[before].meets = Some(end);
        }
        chain.push(end);
        // The label takes the rank between two ranks of boxes nearest the
        // middle of the line; of two, the lower. A hidden line keeps that
        // room too, for a label its drawer puts there.
        let labelled = edge.label_width > 0.0 || edge.label_height > 0.0;
        if labelled && lower > upper + 1 {
            let at = 2 * ((lower - upper) / 4) + 1;
            let (cross, along) = doubled::label_room(edge, direction);
            let slot = &mut slots[chain[at]];
            slot.pack_cross = cross;
            slot.box_along = along;
            labels[index] = Some(at);
        }
        chains[index] = chain;
        first[index] = upper;
    }
    Built {
        slots,
        rows,
        chains,
        first,
        frames,
        labels,
    }
}

fn link(slots: &mut [Slot], from: usize, to: usize) {
    slots[from].succs.push(to);
    slots[to].preds.push(from);
}

/// A few down and up passes. A node with no neighbor keeps its place, and
/// during an up pass on a rank with no crossings below, dead-end real boxes
/// stay between the barycenters of their real siblings so a lone edge on a
/// sibling does not pull it past dead-end siblings (REQ-186). The order that
/// crosses least stays ([`order`]).
fn sweep(rows: &mut [Vec<usize>], slots: &[Slot]) {
    let mut best = (order::crossings(rows, slots), rows.to_vec());
    for _ in 0..4 {
        for rank in 1..rows.len() {
            let pos = positions(rows, slots.len());
            sort_row(&mut rows[rank], slots, &pos, true, false);
        }
        for rank in (0..rows.len().saturating_sub(1)).rev() {
            let pos = positions(rows, slots.len());
            let clamp_dead = order::between_ranks(&rows[rank], &rows[rank + 1], slots) == 0
                && (rank == 0 || order::between_ranks(&rows[rank - 1], &rows[rank], slots) == 0);
            sort_row(&mut rows[rank], slots, &pos, false, clamp_dead);
        }
        order::transpose(rows, slots, |_, _| true);
        let now = order::crossings(rows, slots);
        if now < best.0 {
            best = (now, rows.to_vec());
        }
    }
    if best.0 > 0 && slots.len() <= 200 {
        let mut work = best.1.clone();
        order::sift(&mut work, slots, |_, _| true);
        let now = order::crossings(&work, slots);
        if now < best.0 {
            best = (now, work.clone());
        }
        for round in 0..4 {
            if best.0 == 0 {
                break;
            }
            order::transpose_ties(&mut work, slots, |_, _| true);
            let rev_ties = round % 2 == 1;
            for rank in 1..work.len() {
                let pos = positions(&work, slots.len());
                sort_row_ties(&mut work[rank], slots, &pos, true, false, rev_ties);
            }
            for rank in (0..work.len().saturating_sub(1)).rev() {
                let pos = positions(&work, slots.len());
                sort_row_ties(&mut work[rank], slots, &pos, false, false, rev_ties);
            }
            order::transpose(&mut work, slots, |_, _| true);
            order::sift(&mut work, slots, |_, _| true);
            let now = order::crossings(&work, slots);
            if now < best.0 {
                best = (now, work.clone());
            }
        }
    }
    order::keep_best(rows, slots, best);
    order::transpose(rows, slots, |_, _| true);
    order::reroute(rows, slots, |_, _| true);
    if slots.len() <= 200 && order::crossings(rows, slots) > 0 {
        order::sift(rows, slots, |_, _| true);
    }
}

/// The same with frames: each rank keeps the slots of a frame together,
/// and frames side by side in one order on every rank.
fn sweep_framed(rows: &mut [Vec<usize>], slots: &[Slot], frames: &[Vec<usize>], count: usize) {
    let pos = nest::positions(rows, slots);
    let keys = nest::keys(rows, &pos, frames, count);
    for row in rows.iter_mut() {
        nest::sort_row(
            row,
            slots,
            &pos,
            nest::By::Place,
            frames,
            &keys,
            false,
            false,
        );
    }
    let mut best = (order::crossings(rows, slots), rows.to_vec());
    for _ in 0..4 {
        let pos = nest::positions(rows, slots);
        let keys = nest::keys(rows, &pos, frames, count);
        if let Some(first) = rows.first_mut()
            && nest::frames_disagree(first, frames, &keys)
        {
            nest::sort_row(
                first,
                slots,
                &pos,
                nest::By::Place,
                frames,
                &keys,
                false,
                false,
            );
        }
        for rank in 1..rows.len() {
            let pos = nest::positions(rows, slots);
            nest::sort_row(
                &mut rows[rank],
                slots,
                &pos,
                nest::By::Preds,
                frames,
                &keys,
                false,
                false,
            );
        }
        let pos = nest::positions(rows, slots);
        let keys = nest::keys(rows, &pos, frames, count);
        if let Some(last) = rows.last_mut()
            && nest::frames_disagree(last, frames, &keys)
        {
            nest::sort_row(
                last,
                slots,
                &pos,
                nest::By::Place,
                frames,
                &keys,
                false,
                false,
            );
        }
        let clean = order::crossings(rows, slots) == 0;
        for rank in (0..rows.len().saturating_sub(1)).rev() {
            let pos = nest::positions(rows, slots);
            let clamp_dead = order::between_ranks(&rows[rank], &rows[rank + 1], slots) == 0
                && (rank == 0 || order::between_ranks(&rows[rank - 1], &rows[rank], slots) == 0);
            nest::sort_row(
                &mut rows[rank],
                slots,
                &pos,
                nest::By::Succs,
                frames,
                &keys,
                clamp_dead,
                clean,
            );
        }
        order::transpose(rows, slots, |a, b| frames[a] == frames[b]);
        let now = order::crossings(rows, slots);
        if now < best.0 {
            best = (now, rows.to_vec());
        }
    }
    // Last, by the ranks on both sides, so a line passing through lies
    // between where it comes from and where it goes.
    let pos = nest::positions(rows, slots);
    let keys = nest::keys(rows, &pos, frames, count);
    let clean = order::crossings(rows, slots) == 0;
    for rank in 0..rows.len() {
        let pos = nest::positions(rows, slots);
        let clamp_dead = (rank == 0
            || order::between_ranks(&rows[rank - 1], &rows[rank], slots) == 0)
            && (rank + 1 >= rows.len()
                || order::between_ranks(&rows[rank], &rows[rank + 1], slots) == 0);
        nest::sort_row(
            &mut rows[rank],
            slots,
            &pos,
            nest::By::Both,
            frames,
            &keys,
            clamp_dead,
            clean,
        );
    }
    // The order that crosses least stays, and two neighbors in the same
    // frames swap where that crosses less ([`order`]).
    order::keep_best(rows, slots, best);
    order::transpose(rows, slots, |a, b| frames[a] == frames[b]);
    order::reroute(rows, slots, |a, b| frames[a] == frames[b]);
}

fn positions(rows: &[Vec<usize>], n: usize) -> Vec<f32> {
    let mut pos = vec![0.0; n];
    for row in rows {
        for (index, &slot) in row.iter().enumerate() {
            pos[slot] = index as f32;
        }
    }
    pos
}

fn sort_row(row: &mut [usize], slots: &[Slot], pos: &[f32], by_preds: bool, clamp_dead: bool) {
    sort_row_ties(row, slots, pos, by_preds, clamp_dead, false);
}

fn sort_row_ties(
    row: &mut [usize],
    slots: &[Slot],
    pos: &[f32],
    by_preds: bool,
    clamp_dead: bool,
    rev_ties: bool,
) {
    let mut bary: Vec<(f32, bool)> = row
        .iter()
        .enumerate()
        .map(|(index, &slot)| {
            let neighbors = if by_preds {
                &slots[slot].preds
            } else {
                &slots[slot].succs
            };
            if neighbors.is_empty() {
                (index as f32, false)
            } else {
                let mean = neighbors.iter().map(|&n| pos[n]).sum::<f32>() / neighbors.len() as f32;
                (mean, true)
            }
        })
        .collect();
    if clamp_dead && !by_preds {
        let mut lo = f32::NEG_INFINITY;
        for (i, &slot) in row.iter().enumerate() {
            if slots[slot].real.is_some() {
                if bary[i].1 {
                    lo = lo.max(bary[i].0);
                } else {
                    bary[i].0 = bary[i].0.max(lo);
                }
            }
        }
        let mut hi = f32::INFINITY;
        for (i, &slot) in row.iter().enumerate().rev() {
            if slots[slot].real.is_some() {
                if bary[i].1 {
                    hi = hi.min(bary[i].0);
                } else {
                    bary[i].0 = bary[i].0.min(hi);
                }
            }
        }
    }
    let mut keyed: Vec<(f32, usize, usize)> = row
        .iter()
        .enumerate()
        .map(|(index, &slot)| (bary[index].0, index, slot))
        .collect();
    keyed.sort_by(|a, b| {
        a.0.total_cmp(&b.0).then_with(|| {
            if rev_ties {
                b.1.cmp(&a.1)
            } else {
                a.1.cmp(&b.1)
            }
        })
    });
    for (index, (_, _, slot)) in keyed.into_iter().enumerate() {
        row[index] = slot;
    }
}
