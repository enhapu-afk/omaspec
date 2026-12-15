//! Containers laid out with what is around them (docs/adr/0013), once for
//! every drawer.
//!
//! A container a line runs into from outside is opened: its members take
//! the ranks of the container around it, as Graphviz lays out a cluster,
//! and the line runs through the ranks like any other, in through the side
//! the flow enters by ([`super::framed`]). A container stays a box laid out
//! on its own when no line runs into it, when it has a line from itself to
//! itself, or when its drawer says it cannot open (concurrent regions, a
//! direction of its own); a line into one of those is ranked where both
//! ends meet and left without points, for [`super::across`].
//!
//! The drawer says what its containers hold and how big each box, frame
//! and label is ([`Nested`]); gathering the boxes into one layout,
//! building the nested [`Scene`] from it, mirroring it and placing the
//! labels happens here.

use std::collections::{HashMap, HashSet};

use super::hold::{Held, Hold, Unheld};
use super::{Direction, Edge, Face, Frame, Layout, Node, Rect, Short, route, span};
use crate::text::Block;

type Point = (f32, f32);

/// One container after layout: its boxes in the order of its members, its
/// lines in the order the drawer gave them, and its notes. `width` and
/// `height` are the graph's, which is what a box around it is sized from:
/// a container's take its notes in, the diagram's own do not ([`layout`]).
/// `N` is what the drawer keeps for a box, `E` for a line.
#[derive(Debug)]
pub struct Scene<N, E> {
    pub nodes: Vec<Placed<N, E>>,
    pub edges: Vec<Wire<E>>,
    pub notes: Vec<Note>,
    pub width: f32,
    pub height: f32,
    /// The boxes held ([`Nested::holds`]) that this layout could not keep,
    /// by the line of each entry, and why; the scenes of the boxes laid
    /// out on their own inside hold their own ([`Scene::unheld`]).
    pub unheld: Vec<(usize, Unheld)>,
}

/// A box placed, or a frame around what an opened container holds.
#[derive(Debug)]
pub struct Placed<N, E> {
    pub rect: Rect,
    /// Laid out with the container around it, so its members and lines are
    /// that container's too.
    pub opened: bool,
    pub children: Scene<N, E>,
    pub item: N,
}

/// A line placed. A line into a container laid out on its own has no
/// points until [`super::across`] routes it.
#[derive(Debug)]
pub struct Wire<E> {
    pub points: Vec<Point>,
    pub label: Block,
    pub label_at: Point,
    /// Side the writer chose for the label (`Some(true)` left/above,
    /// `Some(false)` right/below); `None` leaves it to the layout.
    pub label_before: Option<bool>,
    pub look: E,
}

/// A note placed beside its box.
#[derive(Debug)]
pub struct Note {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// The member it is about, by its index in its container.
    pub target: usize,
    /// The side of the member it stands on, and its place among the notes
    /// on that side: what names it from one picture to the next.
    pub side: NoteSide,
    pub nth: usize,
    pub text: Block,
    /// A dashed line to its box, when it stands off it.
    pub tether: Option<(Point, Point)>,
    /// The line it is on (`note on link`), by its index among the
    /// container's lines; it is named after that line's words then, not
    /// after `target`.
    pub on: Option<usize>,
    /// The zero-based line of the source that writes it: its words are
    /// that line's ([`crate::svg::Canvas::tie`]).
    pub line: usize,
    /// The colors it was given itself (`note left of A #pink`), in place
    /// of its skin's.
    pub colors: Option<NoteColors>,
}

/// The colors a note was given itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoteColors {
    pub fill: crate::color::Paint,
    /// The gradient its fill runs as, where it is one; [`Self::fill`] is
    /// then its first color.
    pub gradient: Option<crate::color::Gradient>,
    pub border: crate::color::Color,
}

/// Where a note sits relative to its box, in a state diagram or a
/// structure. "Right" stays on the right of the drawn box, including when
/// the container runs left to right.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoteSide {
    Left,
    Right,
    Top,
    Bottom,
}

impl NoteSide {
    /// The side as a note's part names it ([`crate::svg::note_part`]).
    pub fn name(self) -> &'static str {
        match self {
            NoteSide::Left => "left",
            NoteSide::Right => "right",
            NoteSide::Top => "top",
            NoteSide::Bottom => "bottom",
        }
    }
}

/// A box measured, before it is placed: a box of `children` laid out on
/// its own, or none. `flat` when lines may meet it anywhere along a side
/// ([`Node::flat`]).
#[derive(Debug)]
pub struct Measured<N, E> {
    pub width: f32,
    pub height: f32,
    pub flat: bool,
    pub children: Scene<N, E>,
    pub item: N,
}

/// A line of a container, by the steps from it down to each end: one step
/// for a line between two of its members, more for one into a member's
/// container (a crossing). `hidden` ranks the boxes and is not drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub from: Vec<usize>,
    pub to: Vec<usize>,
    pub hidden: bool,
    /// Ranked from its second box to its first, against the way it is
    /// drawn: `-up->` where the flow runs down
    /// ([0027](../../../../docs/adr/0027-a-line-within-a-rank.md)). It is
    /// drawn from its first box to its second all the same, and stays out
    /// of a bundle, its head at the end the layout takes for its start.
    pub against: bool,
}

impl Line {
    fn direct(&self) -> bool {
        self.from.len() == 1 && self.to.len() == 1
    }

    /// One end holds the other, a state and a state inside it: the line
    /// opens nothing and ranks nothing, and [`super::across`] routes it once
    /// everything is placed, to the outer box's title or from it.
    fn nested(&self) -> bool {
        !self.direct() && (self.from.starts_with(&self.to) || self.to.starts_with(&self.from))
    }
}

/// What the notes of a container keep off, of the whole layout: every
/// line drawn and its words, every box, and the frame the container
/// stands in, where it is laid out with what is around it.
#[derive(Debug, Clone, Copy)]
pub struct Around<'a> {
    pub lines: &'a [Vec<Point>],
    pub labels: &'a [Rect],
    pub boxes: &'a [Rect],
    pub frame: Option<Rect>,
}

impl Around<'_> {
    /// Whether `note` lies inside the frame, where there is one.
    pub fn holds(&self, note: Rect) -> bool {
        self.frame.is_none_or(|f| {
            note.x >= f.x
                && note.y >= f.y
                && note.x + note.w <= f.x + f.w
                && note.y + note.h <= f.y + f.h
        })
    }
}

/// Room a box keeps for a note: across the flow `Before` it, or `After`
/// it, past its self-loops; along the flow `Ahead` of it (over it when the
/// flow runs down), or `Behind` it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Room {
    Before(f32),
    After(f32),
    OverhangBefore(f32),
    OverhangAfter(f32),
    Ahead(f32),
    Behind(f32),
}

/// What a drawer tells the layout about its containers.
pub trait Nested {
    /// One container: the diagram, a nested state, a subgraph.
    type Container: Copy;
    /// What a box keeps for its drawer.
    type Item;
    /// What a line keeps for its drawer.
    type Look;
    type Error;

    /// How many members `container` has.
    fn members(&self, container: Self::Container) -> usize;
    /// The container member `index` holds, when the layout around may
    /// open it. One with a line from itself to itself never opens.
    fn inner(&self, container: Self::Container, index: usize) -> Option<Self::Container>;
    /// Which way its members run, and whether against that way.
    fn flow(&self, container: Self::Container) -> (Direction, bool);
    /// Its lines, in the order they are drawn.
    fn lines(&self, container: Self::Container) -> Vec<Line>;
    /// Member `index`, measured as a frame (`open`) or as a box.
    fn measure(
        &self,
        container: Self::Container,
        index: usize,
        open: bool,
    ) -> Result<Measured<Self::Item, Self::Look>, Self::Error>;
    /// The frame around an opened member (its `parent` is set here).
    fn frame(&self, container: Self::Container, item: &Measured<Self::Item, Self::Look>) -> Frame;
    /// Line `index` of `container`: its label, and how it is drawn.
    fn line(
        &self,
        container: Self::Container,
        index: usize,
    ) -> Result<(Block, Self::Look), Self::Error>;
    /// The boxes of `container` held beside others
    /// ([0021](../../../../docs/adr/0021-boxes-held-in-place.md)), in the
    /// order of their entries.
    fn holds(&self, _container: Self::Container) -> Vec<Held> {
        Vec::new()
    }
    /// Whether the lines of `container` may share a trunk
    /// ([0022](../../../../docs/adr/0022-lines-bundled.md)).
    fn bundled(&self, _container: Self::Container) -> bool {
        true
    }
    /// Member `index` of `container` is a bar across the flow, as long as
    /// the boxes it splits and joins are apart ([`super::span`]): a fork
    /// or a join.
    fn spans(&self, _container: Self::Container, _index: usize) -> bool {
        false
    }
    /// Member `index` of `container`, a box that is not flat, has an
    /// outline that reaches the middle of each side of its box, or is
    /// clipped to it there ([`Nested::clip`]): a diamond, a circle, a
    /// stadium; not an actor, whose box is as wide as its name.
    fn round(&self, _container: Self::Container, _index: usize) -> bool {
        false
    }
    /// Member `index` of `container`, a box that is not flat, lets its
    /// lines share a side as a flat box does, near the side's middle
    /// ([`Node::shares`]): an ellipse, which [`Nested::clip`] moves their
    /// ends onto.
    fn shares(&self, _container: Self::Container, _index: usize) -> bool {
        false
    }
    /// Members of `container` whose lines stay out of a bundle.
    fn apart_at(&self, _container: Self::Container) -> Vec<usize> {
        Vec::new()
    }
    /// Line `index` carries a mark at an end (a multiplicity). The mark
    /// sits on the stem, so the line stays out of a trunk.
    fn marked(&self, _container: Self::Container, _index: usize) -> bool {
        false
    }
    /// The room a mark beside each end of a line drawn as `look` takes
    /// along it ([`Edge::ends`]); `level` where it runs within a rank,
    /// across the flow `axis` says.
    fn ends(&self, _look: &Self::Look, _level: bool, _axis: Direction) -> [f32; 2] {
        [0.0; 2]
    }
    /// The side of line `index` its label takes, where the writer chose
    /// one: before the line across the flow, or after it
    /// ([`Edge::label_before`]).
    fn label_before(&self, _container: Self::Container, _index: usize) -> Option<bool> {
        None
    }
    /// Line `index` runs within a rank ([`Edge::level`]): its second box
    /// right after its first across the flow, or right before it.
    fn level(&self, _container: Self::Container, _index: usize) -> Option<bool> {
        None
    }
    /// Minimum number of ranks line `index` spans along the flow (Mermaid's
    /// extra dashes `---->`, REQ-174); 1 by default.
    fn min_ranks(&self, _container: Self::Container, _index: usize) -> u8 {
        1
    }
    /// The tree line `index` belongs to ([`super::Tree`]): the lines of
    /// one key that meet one box share their stem into it.
    fn tree(&self, _container: Self::Container, _index: usize) -> Option<super::Tree> {
        None
    }
    /// Words a drawer sets outside its boxes (a circle's stereotypes and
    /// name): a container laid out on its own grows around them.
    fn words(&self, _scene: &Scene<Self::Item, Self::Look>) -> Vec<Rect> {
        Vec::new()
    }
    /// How a line drawn as `look` arrives at the box it ends at
    /// ([`super::arrival`]): lines share a trunk only when this is the
    /// same, so the heads that stack on it are one kind.
    fn arrival(&self, _look: &Self::Look) -> u32 {
        0
    }
    /// How wide the wider mark at the ends of a line drawn as `look`
    /// stands across it ([`super::Edge::mark`]).
    fn end_mark(&self, _look: &Self::Look) -> u8 {
        0
    }
    /// How far apart its boxes stand ([`super::Spacing`]); the layout's
    /// own room by default.
    fn spacing(&self) -> super::Spacing {
        super::Spacing::default()
    }
    /// How a line drawn as `look` leaves the box it starts at, where it
    /// has a head there ([`Edge::departure`]); 0 where it has none.
    fn departure(&self, _look: &Self::Look) -> u32 {
        0
    }
    /// The room the members keep for notes.
    fn rooms(&self, _container: Self::Container) -> Result<Vec<(usize, Room)>, Self::Error> {
        Ok(Vec::new())
    }
    /// Moves what a box laid out on its own holds into `rect`.
    fn settle(&self, _item: &mut Measured<Self::Item, Self::Look>, _rect: Rect) {}
    /// How high the tab over the left of the top of `item`'s box stands
    /// (a closed package, a folder): its right side begins under it, and
    /// lines meet it only there ([`Short`]); a line that meets its top
    /// beside the tab ends on the body under it ([`Nested::clip`]).
    fn tab(&self, _item: &Measured<Self::Item, Self::Look>) -> Option<f32> {
        None
    }
    /// Ends a line on the outline of `end` instead of its box.
    fn clip(&self, _end: &Placed<Self::Item, Self::Look>, _points: &mut [Point], _at_start: bool) {}
    /// The band of an opened member's name, which labels keep off.
    fn band(&self, node: &Placed<Self::Item, Self::Look>) -> Rect;
    /// What else in `scene`, the whole layout, labels keep off: marks
    /// beside the ends of its lines, as multiplicities.
    fn marks(&self, _scene: &Scene<Self::Item, Self::Look>) -> Vec<Rect> {
        Vec::new()
    }
    /// Whether `container` is the diagram's own, over which only its title
    /// lies; a container laid out on its own is none, and grows around its
    /// notes.
    fn outer(&self, _container: Self::Container) -> bool {
        true
    }
    /// Whether a line of `look` is drawn unseen (`-[hidden]->`): in no
    /// note's way.
    fn unseen(&self, _look: &Self::Look) -> bool {
        false
    }
    /// Places the notes of `container` once its labels are placed, off
    /// what is `around` them in the whole layout.
    fn noted(
        &self,
        _container: Self::Container,
        _scene: &mut Scene<Self::Item, Self::Look>,
        _around: &Around,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl<N, E> Scene<N, E> {
    /// The part each of its notes is drawn in ([`crate::svg::note_part`]),
    /// by the part of the box it is about, which `part` names for a member
    /// at its path; `path` is where this scene is in the tree.
    pub fn note_parts(
        &self,
        path: &[usize],
        part: impl Fn(&Placed<N, E>, &[usize]) -> String,
        edge: impl Fn(usize) -> String,
    ) -> Vec<String> {
        self.notes
            .iter()
            .map(|note| {
                if let Some(slot) = note.on {
                    return crate::svg::note_part(&edge(slot), "on", 0);
                }
                let mut at = path.to_vec();
                at.push(note.target);
                let of = self
                    .nodes
                    .get(note.target)
                    .map_or_else(String::new, |node| part(node, &at));
                crate::svg::note_part(&of, note.side.name(), note.nth)
            })
            .collect()
    }

    /// Each note's part, here and in every box inside, with the part of
    /// the box it lies inside, into `out` ([`crate::map::Map::inside`]): a
    /// box's own part as `part` names it, or none for one, as a region,
    /// that lies in the part of the box around it; `owner` is that of the
    /// box around this scene, none at the top; `edge` names the part of a
    /// line's words, by the container's path and the line's slot.
    pub fn notes_inside(
        &self,
        (path, owner): (&mut Vec<usize>, Option<&str>),
        part: &impl Fn(&Placed<N, E>, &[usize]) -> Option<String>,
        edge: &impl Fn(&[usize], usize) -> String,
        out: &mut Vec<(String, String)>,
    ) {
        if let Some(owner) = owner {
            let notes = self.note_parts(
                path,
                |node, at| part(node, at).unwrap_or_default(),
                |slot| edge(path, slot),
            );
            out.extend(notes.into_iter().map(|note| (note, owner.to_owned())));
        }
        for (index, node) in self.nodes.iter().enumerate() {
            path.push(index);
            let inner = part(node, path).or_else(|| owner.map(str::to_owned));
            node.children
                .notes_inside((path, inner.as_deref()), part, edge, out);
            path.pop();
        }
    }

    pub fn empty() -> Scene<N, E> {
        Scene {
            nodes: Vec::new(),
            edges: Vec::new(),
            notes: Vec::new(),
            width: 0.0,
            height: 0.0,
            unheld: Vec::new(),
        }
    }

    /// The holds not kept here and in every box laid out inside, by the
    /// line of each entry.
    pub fn all_unheld(&self) -> Vec<(usize, Unheld)> {
        let mut out = self.unheld.clone();
        for node in &self.nodes {
            out.extend(node.children.all_unheld());
        }
        out.sort_by_key(|&(line, _)| line);
        out
    }

    /// How far its notes stand out over its top, through the boxes laid
    /// out in it: notes are placed once the layout's room is known, so a
    /// note over the top box stands above it, where a title would lie.
    pub fn rise(&self) -> f32 {
        fn highest<N, E>(scene: &Scene<N, E>) -> f32 {
            let own = scene
                .notes
                .iter()
                .map(|note| note.y)
                .fold(f32::INFINITY, f32::min);
            scene
                .nodes
                .iter()
                .map(|node| highest(&node.children))
                .fold(own, f32::min)
        }
        (-highest(self)).max(0.0)
    }

    pub fn offset(&mut self, dx: f32, dy: f32) {
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        for node in &mut self.nodes {
            node.rect.x += dx;
            node.rect.y += dy;
            node.children.offset(dx, dy);
        }
        for edge in &mut self.edges {
            for point in &mut edge.points {
                point.0 += dx;
                point.1 += dy;
            }
            edge.label_at.0 += dx;
            edge.label_at.1 += dy;
        }
        for note in &mut self.notes {
            note.x += dx;
            note.y += dy;
            if let Some((from, to)) = &mut note.tether {
                (from.0, from.1, to.0, to.1) = (from.0 + dx, from.1 + dy, to.0 + dx, to.1 + dy);
            }
        }
    }

    /// The box at `path`, down through the boxes' scenes.
    pub fn placed_at(&self, path: &[usize]) -> Option<&Placed<N, E>> {
        let (&last, above) = path.split_last()?;
        let mut scene = self;
        for &index in above {
            scene = &scene.nodes.get(index)?.children;
        }
        scene.nodes.get(last)
    }

    /// Every box in it, through the containers it opened, those laid out
    /// on their own and what they hold: what a note keeps off.
    pub fn boxes(&self) -> Vec<Rect> {
        let mut out = Vec::new();
        for node in &self.nodes {
            if !node.opened {
                out.push(node.rect);
            }
            out.extend(node.children.boxes());
        }
        out
    }

    /// Its notes and those of the containers it opened.
    pub fn all_notes(&self) -> Vec<&Note> {
        let mut out: Vec<&Note> = self.notes.iter().collect();
        for node in &self.nodes {
            if node.opened {
                out.extend(node.children.all_notes());
            }
        }
        out
    }

    /// Converts orthogonal edge routes into straight polygonal segments that
    /// run diagonally where clear of boxes and notes (`skinparam linetype
    /// polyline`, REQ-213). Any indices in `by_hand_edges` at the root are
    /// left untouched.
    pub fn apply_polyline(&mut self) {
        let mut boxes = self.boxes();
        for note in self.all_notes() {
            boxes.push(Rect {
                x: note.x,
                y: note.y,
                w: note.w,
                h: note.h,
            });
        }
        let box_of = |p: Point, rects: &[Rect]| -> Option<usize> {
            rects.iter().position(|r| {
                p.0 >= r.x - 2.0
                    && p.0 <= r.x + r.w + 2.0
                    && p.1 >= r.y - 2.0
                    && p.1 <= r.y + r.h + 2.0
            })
        };
        let endpoints: Vec<Option<(Option<usize>, Option<usize>)>> = self
            .edges
            .iter()
            .map(|e| {
                (e.points.len() >= 2).then(|| {
                    (
                        box_of(e.points[0], &boxes),
                        box_of(e.points[e.points.len() - 1], &boxes),
                    )
                })
            })
            .collect();
        let label_rects: Vec<Option<Rect>> = self
            .edges
            .iter()
            .map(|e| {
                (!e.label.is_empty()).then_some(Rect {
                    x: e.label_at.0,
                    y: e.label_at.1,
                    w: e.label.width,
                    h: e.label.height,
                })
            })
            .collect();

        for i in 0..self.edges.len() {
            if self.edges[i].points.len() < 3 {
                continue;
            }
            let keep_track = match endpoints[i] {
                Some((Some(a), Some(b))) => endpoints.iter().enumerate().any(|(j, other)| {
                    j != i
                        && matches!(
                            *other,
                            Some((Some(oa), Some(ob))) if (oa == a && ob == b) || (oa == b && ob == a)
                        )
                }),
                _ => false,
            };
            let mut obstacles = boxes.clone();
            for (j, lr) in label_rects.iter().enumerate() {
                if j != i
                    && let Some(r) = lr
                {
                    obstacles.push(*r);
                }
            }
            let new_pts = crate::curve::to_polyline(&self.edges[i].points, &obstacles, keep_track);
            self.edges[i].points = new_pts;
            // Keep the edge's own label clear of the new diagonal segment.
            let edge = &mut self.edges[i];
            if !edge.label.is_empty() && edge.points.len() >= 2 {
                let mid = edge.points.len() / 2;
                let (a, b) = (edge.points[mid - 1], edge.points[mid]);
                let mx = (a.0 + b.0) * 0.5;
                let my = (a.1 + b.1) * 0.5;
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let len = (dx * dx + dy * dy).sqrt().max(1.0);
                // Unit normal pointing right/up of the segment.
                let (mut nx, mut ny) = (-dy / len, dx / len);
                if edge.label_before == Some(false) || (edge.label_before.is_none() && ny > 0.0) {
                    nx = -nx;
                    ny = -ny;
                }
                let cx = mx + nx * (edge.label.width * 0.5 + 6.0);
                let cy = my + ny * (edge.label.height * 0.5 + 4.0);
                edge.label_at = (cx - edge.label.width * 0.5, cy - edge.label.height * 0.5);
            }
        }
        for node in &mut self.nodes {
            node.children.apply_polyline();
        }
    }

    /// Every line drawn in it, through every box in it, laid out with it
    /// or on its own: what a note's tail keeps off, wherever the note is.
    pub fn every_wire(&self) -> Vec<&Wire<E>> {
        let mut out: Vec<&Wire<E>> = self.edges.iter().collect();
        for node in &self.nodes {
            out.extend(node.children.every_wire());
        }
        out
    }

    /// Its lines and those of the containers it opened, in the order their
    /// labels are placed; not those of the containers laid out on their own.
    pub fn wires(&self) -> Vec<&Wire<E>> {
        let mut out: Vec<&Wire<E>> = self.edges.iter().collect();
        for node in &self.nodes {
            if node.opened {
                out.extend(node.children.wires());
            }
        }
        out
    }

    /// The scene at `path`, down through the boxes' scenes.
    pub fn scene_at(&mut self, path: &[usize]) -> Option<&mut Scene<N, E>> {
        match path.split_first() {
            Some((&first, rest)) => self.nodes.get_mut(first)?.children.scene_at(rest),
            None => Some(self),
        }
    }
}

impl<N, E> Placed<N, E> {
    pub fn of(item: Measured<N, E>, rect: Rect) -> Placed<N, E> {
        Placed {
            rect,
            opened: false,
            children: item.children,
            item: item.item,
        }
    }
}

impl<E> Wire<E> {
    /// The label's box, when there is a label.
    pub fn label_rect(&self) -> Option<Rect> {
        (self.label.width > 0.0 && self.label.height > 0.0).then_some(Rect {
            x: self.label_at.0,
            y: self.label_at.1,
            w: self.label.width,
            h: self.label.height,
        })
    }
}

/// Lays `top` out, and every container it opens with it.
pub fn layout<C: Nested>(cx: &C, top: C::Container) -> Result<Scene<C::Item, C::Look>, C::Error> {
    let mut open = HashSet::new();
    mark(cx, top, &mut Vec::new(), &mut open);
    let (axis, mirrored) = cx.flow(top);
    let mut flat = Flat {
        open,
        containers: HashMap::from([(Vec::new(), top)]),
        ends: HashMap::new(),
        measured: Vec::new(),
        framed: Vec::new(),
        nodes: Vec::new(),
        spans: Vec::new(),
        frames: Vec::new(),
        within: Vec::new(),
        edges: Vec::new(),
        levels: HashMap::new(),
        flow: (axis, mirrored),
    };
    flat.gather(cx, top, &mut Vec::new(), None)?;
    let apart = flat.apart_nodes(cx);
    flat.join(cx, top, &mut Vec::new(), axis, &apart)?;
    let (mut holds, lines, mut unheld) = flat.holds(cx);
    // The layout is laid unmirrored and turned after: a box below on the
    // page is laid above.
    if mirrored {
        for hold in &mut holds {
            hold.word = hold.word.mirrored(axis);
        }
    }
    let bars = span::Bars {
        bars: &flat.spans,
        edges: &flat.edges,
        within: &flat.within,
        frames: &flat.frames,
        direction: axis,
    };
    let laid = span::laid(&mut flat.nodes, &bars, |nodes| {
        super::spaced(
            nodes,
            &flat.frames,
            &flat.within,
            &flat.edges,
            &holds,
            axis,
            cx.spacing(),
        )
    });
    unheld.extend(laid.unheld.iter().map(|&(at, why)| (lines[at], why)));
    let mut scene = flat.assemble(cx, top, &mut Vec::new(), &laid);
    scene.unheld = unheld;
    if mirrored {
        match axis {
            Direction::Down => flip_y(&mut scene, laid.height),
            Direction::Right => flip_x(&mut scene, laid.width),
        }
    }

    // Labels move off boxes, names, marks and each other, over the whole
    // layout.
    let marks = cx.marks(&scene);
    let (mut boxes, mut frames) = (Vec::new(), Vec::new());
    let mut wires = Vec::new();
    collect(cx, &mut scene, &mut boxes, &mut frames, &mut wires);
    boxes.extend(marks);
    let lines: Vec<Vec<Point>> = wires.iter().map(|wire| wire.points.clone()).collect();
    let prefer: Vec<Option<bool>> = wires.iter().map(|wire| wire.label_before).collect();
    let mut labels: Vec<_> = wires
        .iter()
        .map(|wire| (wire.label_at, (wire.label.width, wire.label.height)))
        .collect();
    let mut room = route::place_labels_sided(
        &lines,
        &mut labels,
        &prefer,
        &boxes,
        &frames,
        (laid.width, laid.height),
    );
    for (wire, (at, _)) in wires.into_iter().zip(labels) {
        wire.label_at = at;
    }
    let seen: Vec<_> = scene
        .every_wire()
        .into_iter()
        .filter(|wire| !cx.unseen(&wire.look))
        .collect();
    let lines: Vec<Vec<Point>> = seen.iter().map(|wire| wire.points.clone()).collect();
    let labels: Vec<Rect> = seen.iter().filter_map(|wire| wire.label_rect()).collect();
    let boxes = scene.boxes();
    let around = Around {
        lines: &lines,
        labels: &labels,
        boxes: &boxes,
        frame: None,
    };
    flat.note(cx, top, &mut scene, (&mut Vec::new(), around))?;
    // A container laid out on its own holds its notes and the words its
    // drawer sets beside its boxes: it grows around them. Over the
    // diagram's own room is made above (`Scene::rise`).
    if !cx.outer(top) {
        let notes = scene.all_notes().into_iter().map(|note| Rect {
            x: note.x,
            y: note.y,
            w: note.w,
            h: note.h,
        });
        for held in notes.chain(cx.words(&scene)) {
            let (x, y) = (room.x.min(held.x), room.y.min(held.y));
            room = Rect {
                x,
                y,
                w: (room.x + room.w).max(held.x + held.w) - x,
                h: (room.y + room.h).max(held.y + held.h) - y,
            };
        }
    }
    scene.width = room.w;
    scene.height = room.h;
    scene.offset(-room.x, -room.y);
    Ok(scene)
}

/// Which containers inside `container` (at `at`) to open, by their paths
/// from the top: every one a line from a container laid out here passes
/// into, when every container on its way can open.
fn mark<C: Nested>(
    cx: &C,
    container: C::Container,
    at: &mut Vec<usize>,
    open: &mut HashSet<Vec<usize>>,
) {
    for line in cx.lines(container) {
        if line.hidden
            || line.nested()
            || !openable(cx, container, &line.from)
            || !openable(cx, container, &line.to)
        {
            continue;
        }
        for path in [&line.from, &line.to] {
            for depth in 1..path.len() {
                open.insert([at.as_slice(), &path[..depth]].concat());
            }
        }
    }
    for index in 0..cx.members(container) {
        at.push(index);
        if open.contains(at.as_slice())
            && let Some(inner) = cx.inner(container, index)
        {
            mark(cx, inner, at, open);
        }
        at.pop();
    }
}

/// Whether every container on the way down `path` can open.
fn openable<C: Nested>(cx: &C, container: C::Container, path: &[usize]) -> bool {
    let mut here = container;
    for &index in &path[..path.len().saturating_sub(1)] {
        let looped = cx
            .lines(here)
            .iter()
            .any(|line| line.from == [index] && line.to == [index]);
        match cx.inner(here, index) {
            Some(inner) if !looped => here = inner,
            _ => return false,
        }
    }
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Node(usize),
    Frame(usize),
}

/// A line of one container on its way through the layout.
struct Pending<E> {
    /// Its edge in the layout.
    at: usize,
    drawn: bool,
    label: Block,
    look: E,
    /// The members at its ends, for a line between two of them.
    ends: Option<(usize, usize)>,
    /// The paths to its ends, for a crossing drawn here.
    paths: Option<(Vec<usize>, Vec<usize>)>,
    /// Ranked the other way ([`Line::against`]): its route runs back.
    against: bool,
}

/// One layout, through the containers it opens.
struct Flat<C: Nested> {
    open: HashSet<Vec<usize>>,
    containers: HashMap<Vec<usize>, C::Container>,
    ends: HashMap<Vec<usize>, End>,
    measured: Vec<Option<Measured<C::Item, C::Look>>>,
    framed: Vec<Option<Measured<C::Item, C::Look>>>,
    nodes: Vec<Node>,
    /// Which nodes are bars across the flow ([`Nested::spans`]).
    spans: Vec<bool>,
    frames: Vec<Frame>,
    within: Vec<Option<usize>>,
    edges: Vec<Edge>,
    levels: HashMap<Vec<usize>, Vec<Pending<C::Look>>>,
    /// Which way the whole layout runs, and whether against it.
    flow: (Direction, bool),
}

impl<C: Nested> Flat<C> {
    /// Every member of `container` at `path` and of the containers it
    /// opens: a box, or a frame around what it holds.
    fn gather(
        &mut self,
        cx: &C,
        container: C::Container,
        path: &mut Vec<usize>,
        frame: Option<usize>,
    ) -> Result<(), C::Error> {
        for index in 0..cx.members(container) {
            path.push(index);
            let inner = if self.open.contains(path.as_slice()) {
                cx.inner(container, index)
            } else {
                None
            };
            if let Some(inner) = inner {
                let item = cx.measure(container, index, true)?;
                let at = self.frames.len();
                self.frames.push(Frame {
                    parent: frame,
                    ..cx.frame(container, &item)
                });
                self.framed.push(Some(item));
                self.ends.insert(path.clone(), End::Frame(at));
                self.containers.insert(path.clone(), inner);
                self.gather(cx, inner, path, Some(at))?;
            } else {
                let item = cx.measure(container, index, false)?;
                self.ends.insert(path.clone(), End::Node(self.nodes.len()));
                self.nodes.push(Node {
                    width: item.width,
                    height: item.height,
                    before: 0.0,
                    loop_extra: 0.0,
                    overhang_before: 0.0,
                    overhang_after: 0.0,
                    ahead: 0.0,
                    behind: 0.0,
                    flat: item.flat,
                    round: !item.flat && cx.round(container, index),
                    shares: !item.flat && cx.shares(container, index),
                    short: cx.tab(&item).map(|tab| beside_tab(self.flow, tab)),
                });
                self.spans.push(cx.spans(container, index));
                self.within.push(frame);
                self.measured.push(Some(item));
            }
            path.pop();
        }
        Ok(())
    }

    /// The holds of every container this layout lays out, as the layout's
    /// boxes, with the line of each; and those that cannot be, a container
    /// laid out here being held.
    fn holds(&self, cx: &C) -> (Vec<Hold>, Vec<usize>, Vec<(usize, Unheld)>) {
        let mut paths: Vec<&Vec<usize>> = self.containers.keys().collect();
        paths.sort();
        let (mut holds, mut lines, mut unheld) = (Vec::new(), Vec::new(), Vec::new());
        for path in paths {
            for held in cx.holds(self.containers[path]) {
                let end = |index: usize| self.ends.get(&[path.as_slice(), &[index]].concat());
                match (end(held.index), end(held.beside)) {
                    (Some(&End::Node(node)), Some(&End::Node(beside))) => {
                        holds.push(Hold {
                            node,
                            beside,
                            word: held.word,
                        });
                        lines.push(held.line);
                    }
                    (Some(_), Some(_)) => unheld.push((held.line, Unheld::Frame)),
                    _ => unheld.push((held.line, Unheld::Missing)),
                }
            }
        }
        (holds, lines, unheld)
    }

    /// The boxes whose lines stay out of a bundle: every box of a
    /// container that bundles nothing, and the members named apart.
    fn apart_nodes(&self, cx: &C) -> HashSet<usize> {
        let mut set = HashSet::new();
        for (path, &container) in &self.containers {
            if !cx.bundled(container) {
                for (at, end) in &self.ends {
                    if at.starts_with(path.as_slice())
                        && let End::Node(node) = end
                    {
                        set.insert(*node);
                    }
                }
            }
            for index in cx.apart_at(container) {
                let mut at = path.clone();
                at.push(index);
                if let Some(End::Node(node)) = self.ends.get(&at) {
                    set.insert(*node);
                }
            }
        }
        set
    }

    /// The layout's index of the member at `path`.
    fn index(&self, path: &[usize]) -> Option<usize> {
        match self.ends.get(path)? {
            End::Node(at) => Some(*at),
            End::Frame(at) => Some(self.nodes.len() + at),
        }
    }

    /// The lines and the room for notes of `container` at `path`, and of
    /// the containers it opens.
    fn join(
        &mut self,
        cx: &C,
        container: C::Container,
        path: &mut Vec<usize>,
        axis: Direction,
        apart: &HashSet<usize>,
    ) -> Result<(), C::Error> {
        let count = cx.members(container);
        let child = |path: &[usize], index: usize| [path, &[index]].concat();
        let mut level = Vec::new();
        let mut loops = vec![super::Loops::default(); count];
        for (index, line) in cx.lines(container).into_iter().enumerate() {
            let (label, look) = cx.line(container, index)?;
            let (ends, drawn, ends_at, paths) = if line.direct() {
                let (from, to) = (line.from[0], line.to[0]);
                let ends = (self.index(&child(path, from)), self.index(&child(path, to)));
                (ends, !line.hidden, Some((from, to)), None)
            } else if line.nested() {
                ((None, None), false, None, None)
            } else {
                let (from, whole_from) = self.resolve(path, &line.from);
                let (to, whole_to) = self.resolve(path, &line.to);
                // Drawn here when both ends are; otherwise it only ranks
                // the boxes that hold them, and is routed later.
                let drawn = whole_from && whole_to && !line.hidden;
                let paths = drawn.then(|| (line.from.clone(), line.to.clone()));
                ((from, to), drawn, None, paths)
            };
            let (from, to) = match ends {
                (Some(from), Some(to)) => (from, to),
                // A line the layout drops: it names no member.
                _ => (usize::MAX, usize::MAX),
            };
            let (from, to) = if line.against { (to, from) } else { (from, to) };
            if let Some((member, _)) = ends_at
                && from == to
                && from < self.nodes.len()
                && member < count
            {
                // Each loop lies around the ones before and their words;
                // a box grows along its free side until all of them end
                // on it, each at a place of its own.
                let marked = cx.marked(container, index);
                let _ = loops[member].next((label.width, label.height), marked, axis);
                let node = &mut self.nodes[from];
                node.loop_extra = node.loop_extra.max(loops[member].room());
                if node.flat {
                    // The part of the side without an outline too.
                    let lacks = node
                        .short
                        .filter(|short| short.side == Face::After)
                        .map_or(0.0, |short| short.start + short.end);
                    let side = loops[member].side() + lacks;
                    match axis {
                        Direction::Down => node.height = node.height.max(side),
                        Direction::Right => node.width = node.width.max(side),
                    }
                }
            }
            let level_of = cx.level(container, index).filter(|_| drawn || line.hidden);
            let mut ends = cx.ends(&look, level_of.is_some(), axis);
            if line.against {
                ends.reverse();
            }
            self.edges.push(Edge {
                ends,
                from,
                to,
                label_width: label.width,
                label_height: label.height,
                hidden: !drawn,
                apart: line.against || apart.contains(&from) || apart.contains(&to),
                marked: cx.marked(container, index),
                mark: cx.end_mark(&look),
                arrival: cx.arrival(&look),
                departure: cx.departure(&look),
                label_before: cx.label_before(container, index),
                // A hidden line within the rank ranks neither box: its
                // drawer holds the second beside the first
                // ([`Nested::holds`]).
                level: level_of,
                tree: cx.tree(container, index).filter(|_| drawn),
                ranks: cx.min_ranks(container, index),
            });
            level.push(Pending {
                at: self.edges.len() - 1,
                drawn,
                label: if drawn { label } else { Block::empty() },
                look,
                ends: ends_at,
                paths,
                against: line.against,
            });
        }
        for (member, room) in cx.rooms(container)? {
            let Some(End::Node(at)) = self.ends.get(&child(path, member)).copied() else {
                continue;
            };
            let node = &mut self.nodes[at];
            match room {
                Room::Before(width) => node.before = node.before.max(width),
                Room::After(width) => node.loop_extra += width,
                Room::OverhangBefore(width) => {
                    node.overhang_before = node.overhang_before.max(width)
                }
                Room::OverhangAfter(width) => node.overhang_after = node.overhang_after.max(width),
                Room::Ahead(length) => node.ahead = node.ahead.max(length),
                Room::Behind(length) => node.behind = node.behind.max(length),
            }
        }
        self.levels.insert(path.clone(), level);
        for index in 0..count {
            path.push(index);
            if let Some(&inner) = self.containers.get(path.as_slice()) {
                self.join(cx, inner, path, axis, apart)?;
            }
            path.pop();
        }
        Ok(())
    }

    /// The layout's index of a crossing's end, down `steps` from the
    /// container at `path`, and whether that is the end itself rather than
    /// the closed box around it.
    fn resolve(&self, path: &[usize], steps: &[usize]) -> (Option<usize>, bool) {
        let mut at = path.to_vec();
        for (depth, &step) in steps.iter().enumerate() {
            at.push(step);
            let last = depth + 1 == steps.len();
            if last || !self.open.contains(&at) {
                return (self.index(&at), last);
            }
        }
        (None, false)
    }

    /// The scene of `container` at `path`, from the layout, with the scenes
    /// of the containers it opened inside. Lines end on the outlines of
    /// their boxes.
    fn assemble(
        &mut self,
        cx: &C,
        container: C::Container,
        path: &mut Vec<usize>,
        laid: &Layout,
    ) -> Scene<C::Item, C::Look> {
        let count = cx.members(container);
        let mut nodes = Vec::with_capacity(count);
        for _ in 0..count {
            path.push(nodes.len());
            let placed = match self.ends.get(path.as_slice()).copied() {
                Some(End::Frame(at)) => {
                    let item = self.framed[at].take().expect("one frame each");
                    let inner = self.containers[path.as_slice()];
                    let children = self.assemble(cx, inner, path, laid);
                    let rect = laid.frames[at];
                    Placed {
                        rect,
                        opened: true,
                        children: Scene {
                            width: rect.w,
                            height: rect.h,
                            ..children
                        },
                        item: item.item,
                    }
                }
                Some(End::Node(at)) => {
                    let mut item = self.measured[at].take().expect("one box each");
                    let rect = laid.nodes[at];
                    cx.settle(&mut item, rect);
                    Placed::of(item, rect)
                }
                None => unreachable!("every member was gathered"),
            };
            nodes.push(placed);
            path.pop();
        }
        let level = self.levels.remove(path.as_slice()).unwrap_or_default();
        let mut edges = Vec::with_capacity(level.len());
        for line in level {
            let mut wire = if line.drawn {
                let route = &laid.routes[line.at];
                let mut points = route.points.clone();
                if line.against {
                    points.reverse();
                }
                Wire {
                    points,
                    label: line.label,
                    label_at: route.label_at,
                    label_before: self.edges[line.at].label_before,
                    look: line.look,
                }
            } else {
                // Routed once everything is placed.
                Wire {
                    points: Vec::new(),
                    label: Block::empty(),
                    label_at: (0.0, 0.0),
                    label_before: self.edges[line.at].label_before,
                    look: line.look,
                }
            };
            if line.drawn {
                let ends = match (&line.ends, &line.paths) {
                    (Some((from, to)), _) => (nodes.get(*from), nodes.get(*to)),
                    (None, Some((from, to))) => (placed_in(&nodes, from), placed_in(&nodes, to)),
                    (None, None) => (None, None),
                };
                if let Some(end) = ends.0 {
                    cx.clip(end, &mut wire.points, true);
                }
                if let Some(end) = ends.1 {
                    cx.clip(end, &mut wire.points, false);
                }
            }
            edges.push(wire);
        }
        Scene {
            nodes,
            edges,
            notes: Vec::new(),
            width: 0.0,
            height: 0.0,
            unheld: Vec::new(),
        }
    }

    /// Notes go beside their boxes once the labels are placed, so they
    /// step off them.
    fn note(
        &self,
        cx: &C,
        container: C::Container,
        scene: &mut Scene<C::Item, C::Look>,
        (path, around): (&mut Vec<usize>, Around),
    ) -> Result<(), C::Error> {
        cx.noted(container, scene, &around)?;
        for (index, node) in scene.nodes.iter_mut().enumerate() {
            path.push(index);
            if node.opened
                && let Some(&inner) = self.containers.get(path.as_slice())
            {
                let within = Around {
                    frame: Some(node.rect),
                    ..around
                };
                self.note(cx, inner, &mut node.children, (path, within))?;
            }
            path.pop();
        }
        Ok(())
    }
}

fn placed_in<'a, N, E>(nodes: &'a [Placed<N, E>], path: &[usize]) -> Option<&'a Placed<N, E>> {
    let (&first, rest) = path.split_first()?;
    let node = nodes.get(first)?;
    if rest.is_empty() {
        Some(node)
    } else {
        node.children.placed_at(rest)
    }
}

/// The right side of a box with a tab `high` over the left of its top, as
/// the layout lays it before it turns it: under the tab its outline
/// begins.
fn beside_tab((axis, mirrored): (Direction, bool), high: f32) -> Short {
    match (axis, mirrored) {
        // Turned upside down after: the tab is laid under the box.
        (Direction::Down, true) => Short {
            side: Face::After,
            start: 0.0,
            end: high,
        },
        (Direction::Down, false) => Short {
            side: Face::After,
            start: high,
            end: 0.0,
        },
        // Turned left for right after: the box's right side is laid ahead.
        (Direction::Right, mirrored) => Short {
            side: if mirrored { Face::Ahead } else { Face::Behind },
            start: high,
            end: 0.0,
        },
    }
}

/// Mirrors the layout top to bottom, through the containers it opened; one
/// laid out on its own moves as a whole.
fn flip_y<N, E>(scene: &mut Scene<N, E>, height: f32) {
    for node in &mut scene.nodes {
        let old = node.rect.y;
        node.rect.y = height - (node.rect.y + node.rect.h);
        if node.opened {
            flip_y(&mut node.children, height);
        } else {
            node.children.offset(0.0, node.rect.y - old);
        }
    }
    for edge in &mut scene.edges {
        for point in &mut edge.points {
            point.1 = height - point.1;
        }
        edge.label_at.1 = height - (edge.label_at.1 + edge.label.height);
    }
}

/// The same, left to right.
fn flip_x<N, E>(scene: &mut Scene<N, E>, width: f32) {
    for node in &mut scene.nodes {
        let old = node.rect.x;
        node.rect.x = width - (node.rect.x + node.rect.w);
        if node.opened {
            flip_x(&mut node.children, width);
        } else {
            node.children.offset(node.rect.x - old, 0.0);
        }
    }
    for edge in &mut scene.edges {
        for point in &mut edge.points {
            point.0 = width - point.0;
        }
        edge.label_at.0 = width - (edge.label_at.0 + edge.label.width);
    }
}

/// The boxes labels keep off, the borders of the containers this layout
/// opened, which they keep inside or outside of, and every line of it:
/// through the containers it opened, not into those laid out on their own.
fn collect<'a, C: Nested>(
    cx: &C,
    scene: &'a mut Scene<C::Item, C::Look>,
    boxes: &mut Vec<Rect>,
    frames: &mut Vec<Rect>,
    out: &mut Vec<&'a mut Wire<C::Look>>,
) {
    let Scene { nodes, edges, .. } = scene;
    out.extend(edges.iter_mut());
    for node in nodes.iter_mut() {
        if node.opened {
            frames.push(node.rect);
            boxes.push(cx.band(node));
            collect(cx, &mut node.children, boxes, frames, out);
        } else {
            boxes.push(node.rect);
        }
    }
}

/// A line's end on a diamond or an ellipse in `rect`, where it meets the
/// box around it off the middle of a side (as several lines on one side
/// do), moved along its last run onto the outline.
pub fn onto_outline(rect: Rect, ellipse: bool, points: &mut [Point], at_start: bool) {
    let n = points.len();
    if n < 2 {
        return;
    }
    let (at, before) = if at_start { (0, 1) } else { (n - 1, n - 2) };
    let (p, q) = (points[at], points[before]);
    let r = rect;
    let (cx, cy, a, b) = (r.x + r.w / 2.0, r.y + r.h / 2.0, r.w / 2.0, r.h / 2.0);
    if a <= 0.0 || b <= 0.0 {
        return;
    }
    // How far from the middle the outline lies, across at `t` of the
    // half the box is wide (or high), from 0 at the middle to 1.
    let reach = |t: f32| {
        if ellipse {
            (1.0 - t * t).max(0.0).sqrt()
        } else {
            1.0 - t
        }
    };
    if (p.0 - q.0).abs() < 0.01 {
        let t = ((p.0 - cx) / a).abs();
        if t < 1.0 {
            let dy = b * reach(t);
            points[at].1 = if p.1 < cy { cy - dy } else { cy + dy };
        }
    } else if (p.1 - q.1).abs() < 0.01 {
        let t = ((p.1 - cy) / b).abs();
        if t < 1.0 {
            let dx = a * reach(t);
            points[at].0 = if p.0 < cx { cx - dx } else { cx + dx };
        }
    } else {
        let (dx, dy) = (q.0 - cx, q.1 - cy);
        let denom = if ellipse {
            (dx / a).hypot(dy / b)
        } else {
            (dx.abs() / a) + (dy.abs() / b)
        };
        if denom > 1e-4 {
            points[at] = (cx + dx / denom, cy + dy / denom);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::marker::PhantomData;

    use super::*;

    /// A container of boxes and containers, with its lines.
    struct Group {
        members: Vec<Option<Group>>,
        lines: Vec<Line>,
    }

    /// Boxes 40 by 20; a closed container is its layout and some room.
    struct Boxes<'a>(PhantomData<&'a Group>);

    impl<'a> Nested for Boxes<'a> {
        type Container = &'a Group;
        type Item = ();
        type Look = ();
        type Error = ();

        fn members(&self, group: &'a Group) -> usize {
            group.members.len()
        }

        fn inner(&self, group: &'a Group, index: usize) -> Option<&'a Group> {
            group.members.get(index)?.as_ref()
        }

        fn flow(&self, _group: &'a Group) -> (Direction, bool) {
            (Direction::Down, false)
        }

        fn lines(&self, group: &'a Group) -> Vec<Line> {
            group.lines.clone()
        }

        fn measure(
            &self,
            group: &'a Group,
            index: usize,
            open: bool,
        ) -> Result<Measured<(), ()>, ()> {
            let (width, height, children) = match &group.members[index] {
                Some(inner) if !open => {
                    let children = layout(self, inner)?;
                    (children.width + 24.0, children.height + 32.0, children)
                }
                _ => (40.0, 20.0, Scene::empty()),
            };
            Ok(Measured {
                width,
                height,
                flat: true,
                children,
                item: (),
            })
        }

        fn frame(&self, _group: &'a Group, _item: &Measured<(), ()>) -> Frame {
            Frame {
                top: 20.0,
                bottom: 12.0,
                left: 12.0,
                right: 12.0,
                min_width: 40.0,
                ..Frame::default()
            }
        }

        fn line(&self, _group: &'a Group, _index: usize) -> Result<(Block, ()), ()> {
            Ok((Block::empty(), ()))
        }

        fn settle(&self, item: &mut Measured<(), ()>, rect: Rect) {
            item.children.offset(rect.x + 12.0, rect.y + 20.0);
        }

        fn band(&self, node: &Placed<(), ()>) -> Rect {
            Rect {
                h: 20.0,
                ..node.rect
            }
        }
    }

    fn line(from: &[usize], to: &[usize], hidden: bool) -> Line {
        Line {
            against: false,
            from: from.to_vec(),
            to: to.to_vec(),
            hidden,
        }
    }

    /// A box, and a container holding one box; `lines` between them.
    fn laid(lines: Vec<Line>) -> Scene<(), ()> {
        let top = Group {
            members: vec![
                None,
                Some(Group {
                    members: vec![None],
                    lines: Vec::new(),
                }),
            ],
            lines,
        };
        layout(&Boxes(PhantomData), &top).unwrap()
    }

    #[test]
    fn a_line_from_outside_opens_the_container_and_runs_to_the_box_in_it() {
        let scene = laid(vec![line(&[0], &[1, 0], false)]);
        let (frame, inner) = (&scene.nodes[1], &scene.nodes[1].children.nodes[0]);
        assert!(frame.opened);
        let tip = *scene.edges[0].points.last().unwrap();
        assert!(
            (tip.1 - inner.rect.y).abs() < 0.5,
            "{tip:?} {:?}",
            inner.rect
        );
        let r = frame.rect;
        assert!(inner.rect.x > r.x && inner.rect.x + inner.rect.w < r.x + r.w);
    }

    #[test]
    fn a_container_with_a_line_to_itself_stays_a_box_and_the_line_waits() {
        let scene = laid(vec![line(&[0], &[1, 0], false), line(&[1], &[1], false)]);
        assert!(!scene.nodes[1].opened);
        assert!(scene.edges[0].points.is_empty());
        // What it holds was laid out on its own and moved into its box.
        let (outer, inner) = (scene.nodes[1].rect, scene.nodes[1].children.nodes[0].rect);
        assert!(inner.x >= outer.x && inner.y >= outer.y);
    }

    /// Found in review (2026-11-30): a line out of an opened frame of one
    /// rank started at its top, where lines come in, and ran down
    /// through it.
    #[test]
    fn a_line_leaves_a_frame_of_one_rank_at_its_bottom() {
        let top = Group {
            members: vec![
                None,
                Some(Group {
                    members: vec![None, None],
                    lines: Vec::new(),
                }),
                None,
            ],
            lines: vec![line(&[0], &[1, 0], false), line(&[1], &[2], false)],
        };
        let scene = layout(&Boxes(PhantomData), &top).unwrap();
        let frame = &scene.nodes[1];
        assert!(frame.opened);
        let (_, y) = scene.edges[1].points[0];
        let bottom = frame.rect.y + frame.rect.h;
        assert!((y - bottom).abs() < 0.5, "{y}: {:?}", frame.rect);
    }

    #[test]
    fn a_hidden_line_opens_nothing_and_is_not_drawn() {
        let scene = laid(vec![line(&[0], &[1, 0], true)]);
        assert!(!scene.nodes[1].opened);
        assert!(scene.edges[0].points.is_empty());
    }
}
