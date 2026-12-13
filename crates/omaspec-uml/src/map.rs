//! Where the parts of a drawn diagram are, in the units of the finished
//! picture: the boxes of states, the routes of transitions, the arrows of
//! messages. A viewer lights them up while a specification runs. It also
//! names every line a writer can shape by hand ([`Wire`]), and says which
//! entries of the block of lines by hand did not hold.

use crate::graph::Rect;
use crate::hand::{self, Corner, End, Key};
use crate::svg::Stroke;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Map {
    pub states: Vec<Spot>,
    pub transitions: Vec<Route>,
    pub messages: Vec<Step>,
    /// A sequence diagram's notes of their own (`note over A`), each a
    /// step of a play between the messages, without an arrow (REQ-106):
    /// [`Self::steps`] has both in order.
    pub notes: Vec<Step>,
    /// Which way the steps of [`Self::messages`] follow one another.
    pub run: Run,
    pub wires: Vec<Wire>,
    /// The boxes a writer may hold in place ([`Place`]).
    pub places: Vec<Place>,
    /// The names of those whose name is not drawn (a choice's diamond):
    /// the caret's light finds them by their name in the source.
    pub quiet: Vec<String>,
    /// The boxes of a map drawn as tiles that show other diagrams.
    pub tiles: Vec<Tile>,
    /// The lines of a table's cells that say a line of the source
    /// ([`crate::table`]).
    pub cells: Vec<Cell>,
    /// Entries of the block of lines by hand that did not hold: the
    /// zero-based line of each, and why.
    pub misses: Vec<(usize, String)>,
    /// Areas filled with a color of their own under what is drawn on
    /// them: a sequence diagram's boxes.
    pub grounds: Vec<Ground>,
    /// Bands a pane keeps in sight as it scrolls past them (REQ-073): a
    /// sequence diagram's participants across its top, a Gantt chart's
    /// tasks down its left. What is drawn is the picture's; the pane only
    /// holds them at its edge.
    pub bands: Vec<Band>,
    /// What of the first band across the top a pane holds, where it is
    /// not the whole band: a sequence diagram's participants, each on its
    /// own and small, so that what scrolls by is seen between them. Empty
    /// where the band is held whole.
    pub heads: Vec<Heading>,
    /// Words the drawer ties to the line that writes them
    /// ([`crate::svg::Canvas::tie`]): what one line alone draws, as a
    /// sequence diagram's message, note or divider. A click on them lands
    /// on that line and that line's light on them, whatever else reads the
    /// same; words tied to no line are found by counting.
    pub tied: Vec<Tied>,
    /// Shapes without words the drawer ties to the line that draws them
    /// ([`crate::svg::Canvas::shape_of`]): the bar on a sequence diagram's
    /// lifeline, for the line that opens it. A click on one lands there.
    pub shapes: Vec<Tied>,
    /// Where words are drawn a second time for what is drawn already
    /// ([`crate::svg::Canvas::echo`]): the name at the foot of a sequence
    /// diagram's lifeline, which repeats its head. They are no mention's
    /// own: every mention of the name is the first one drawn.
    pub echoes: Vec<Rect>,
    /// Parts one line writes alone, each part's name and that line, as a
    /// git graph's commit ([`crate::svg::Canvas::part_on`]): a build sets
    /// each down at its line.
    pub written: Vec<(String, usize)>,
    /// Parts of their own that lie inside a box, as a note inside a state:
    /// each part's name and that of the box's part. A glide draws such a
    /// part over its box, not under it.
    pub inside: Vec<(String, String)>,
    /// How the drawing's units became the picture's.
    pub fit: Fit,
}

/// A band of the picture a pane keeps in sight ([`Map::bands`]): where it
/// lies, the edge of the pane it stays at, and what it heads, which it
/// stays over until that has gone by too.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    pub rect: Rect,
    pub edge: Edge,
    /// What the band heads: a sequence diagram's lifelines under its
    /// participants, a Gantt chart's rows beside its names and under its
    /// dates; not what comes after them, a footer or the feet.
    pub over: Rect,
}

/// Words, or a shape without any, drawn at `rect` for the zero-based
/// `line` of the source ([`Map::tied`], [`Map::shapes`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tied {
    pub rect: Rect,
    pub line: usize,
    /// The byte on `line` where the words start, where the drawer knows
    /// it ([`crate::Written::col`]); without it they are the last
    /// such words there. None for a shape.
    pub col: Option<usize>,
    /// How many lines the words are drawn on: what a block of the source
    /// writes (a note up to its `end note`) stands on as many lines after
    /// `line`, not on it. None for a shape.
    pub span: usize,
}

/// A participant at the top of a sequence diagram ([`Map::heads`]): a
/// pane that has scrolled past it holds its name at the top, small.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heading {
    /// The whole of it: its box, or its figure with its name.
    pub rect: Rect,
    /// Its name as drawn, all lines of it.
    pub label: Rect,
    /// How high one line of the name is.
    pub line: f32,
    /// What the name stands on: the fill of its box, or none where it
    /// stands on the paper, under a figure.
    pub fill: Option<crate::color::Color>,
    pub border: crate::color::Color,
}

/// An edge of the pane a [`Band`] stays at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// It scrolls up out of sight: the names over what lies under them.
    Top,
    /// It scrolls out to the left: the names beside what lies right of them.
    Left,
}

/// An area a diagram fills with one color under what lies on it, as a
/// sequence diagram's box under its participants and messages. A play's
/// veil dims what lies on it toward that color rather than the paper's, so
/// the area stays as even as the paper.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ground {
    pub rect: Rect,
    pub fill: crate::color::Color,
}

/// A line of a graph diagram, which the writer may shape by hand
/// ([`crate::hand`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Wire {
    /// What the block of lines by hand calls it.
    pub key: Key,
    /// Zero-based line of what draws it, where the drawer knows it.
    pub line: Option<usize>,
    /// As drawn, from the box it leaves to the tip of its head.
    pub points: Vec<(f32, f32)>,
    /// Its straight runs as laid, before their corners were rounded: from
    /// the box it leaves to the one it enters, a point at each corner.
    pub path: Vec<(f32, f32)>,
    /// The boxes it leaves and enters.
    pub from: End,
    pub to: End,
    /// The zero-based line of the entry that shapes it; none when the
    /// layout laid it.
    pub entry: Option<usize>,
    /// Where its words are: its label, and in a class diagram the
    /// multiplicities at its ends.
    pub labels: Vec<Rect>,
    /// Whether `labels[0]` is the wire's middle label (false when `labels` is
    /// empty or holds only end multiplicities).
    pub has_label: bool,
    /// How it is drawn: its color, width and dash.
    pub stroke: Stroke,
    /// The marks at its ends, as drawn.
    pub heads: Vec<Head>,
    /// The layout alone lays it: a link of a mind map or a WBS, which a
    /// pane glides with its boxes and no writer shapes by hand.
    pub fixed: bool,
    /// The parts its words are drawn in (docs/adr/0029), where its drawer
    /// marks them: [`WORDS`] in its middle, [`FROM`] beside its start and
    /// [`TO`] beside its end, a multiplicity's.
    pub words: [Option<String>; 3],
}

/// Which side of `path` a label rectangle `rect` lies on, measured from the
/// straight run of `path` nearest to the rectangle itself (rather than its
/// center, so a wide label sitting cleanly beside a vertical run is not
/// mistaken for belonging to a nearby horizontal run at a corner).
pub fn label_side_of(path: &[(f32, f32)], rect: Rect) -> Option<crate::hand::Side> {
    use crate::hand::Side;
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    let nearest = path.windows(2).min_by(|a, b| {
        let gap = |run: &[(f32, f32)]| rect_segment_distance(rect, run[0], run[1]);
        gap(a).total_cmp(&gap(b))
    })?;
    let (p, q) = (nearest[0], nearest[1]);
    Some(if (q.0 - p.0).abs() <= (q.1 - p.1).abs() {
        if cx < (p.0 + q.0) / 2.0 {
            Side::Left
        } else {
            Side::Right
        }
    } else if cy < (p.1 + q.1) / 2.0 {
        Side::Above
    } else {
        Side::Below
    })
}

/// Shortest Euclidean distance between axis-aligned `rect` and segment `p..q`.
fn rect_segment_distance(rect: Rect, p: (f32, f32), q: (f32, f32)) -> f32 {
    let (x0, x1) = (rect.x, rect.x + rect.w);
    let (y0, y1) = (rect.y, rect.y + rect.h);
    if (p.0 - q.0).abs() <= 0.01 {
        let x = (p.0 + q.0) / 2.0;
        let (sy0, sy1) = (p.1.min(q.1), p.1.max(q.1));
        let dx = if x < x0 {
            x0 - x
        } else if x > x1 {
            x - x1
        } else {
            0.0
        };
        let dy = if sy1 < y0 {
            y0 - sy1
        } else if sy0 > y1 {
            sy0 - y1
        } else {
            0.0
        };
        return dx.hypot(dy);
    }
    if (p.1 - q.1).abs() <= 0.01 {
        let y = (p.1 + q.1) / 2.0;
        let (sx0, sx1) = (p.0.min(q.0), p.0.max(q.0));
        let dx = if sx1 < x0 {
            x0 - sx1
        } else if sx0 > x1 {
            sx0 - x1
        } else {
            0.0
        };
        let dy = if y < y0 {
            y0 - y
        } else if y > y1 {
            y - y1
        } else {
            0.0
        };
        return dx.hypot(dy);
    }
    // General (slanted) segment: sample endpoints, box-clamped projections, and midpoint.
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    let len2 = (dx * dx + dy * dy).max(f32::EPSILON);
    let dist_to_box = |pt: (f32, f32)| {
        let cx = pt.0.clamp(x0, x1);
        let cy = pt.1.clamp(y0, y1);
        (pt.0 - cx).hypot(pt.1 - cy)
    };
    let mut best = dist_to_box(p).min(dist_to_box(q));
    for corner in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
        let t = (((corner.0 - p.0) * dx + (corner.1 - p.1) * dy) / len2).clamp(0.0, 1.0);
        best = best.min(dist_to_box((p.0 + dx * t, p.1 + dy * t)));
    }
    best
}

/// Which of a line's [`Wire::words`] are in its middle.
pub const WORDS: usize = 0;
/// Which are beside its start.
pub const FROM: usize = 1;
/// Which are beside its end.
pub const TO: usize = 2;

/// A mark at the end of a line: an arrowhead, a triangle, a diamond, a
/// dot, drawn as a polygon of the picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Head {
    pub points: Vec<(f32, f32)>,
    /// Whether the last point joins the first.
    pub closed: bool,
    pub fill: HeadFill,
    /// Its own color, its outline's and its ink's, where the diagram's
    /// heads have one (`skinparam ArrowHeadColor`, a style's `HeadColor`);
    /// else its line's ([`Head::ink`]).
    pub color: Option<crate::color::Color>,
}

impl Head {
    /// The color it is drawn in, on a line of `line`'s.
    pub fn ink(&self, line: crate::color::Color) -> crate::color::Color {
        self.color.unwrap_or(line)
    }
}

/// What a mark is filled with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadFill {
    /// The color of its line.
    Ink,
    /// The paper's color: an empty diamond hides the line under it.
    Paper,
    /// Nothing: an outline.
    None,
}

impl Wire {
    /// The rectangle of the wire's middle label, if it has one (excluding end
    /// multiplicities).
    pub fn middle_label(&self) -> Option<Rect> {
        self.has_label
            .then(|| self.labels.first().copied())
            .flatten()
    }

    /// Which side of `self.path` the wire's middle label currently lies on.
    pub fn label_side(&self) -> Option<crate::hand::Side> {
        label_side_of(&self.path, self.middle_label()?)
    }

    /// Its corners: where its runs meet.
    pub fn corners(&self) -> &[(f32, f32)] {
        match self.path.len() {
            0..=2 => &[],
            n => &self.path[1..n - 1],
        }
    }

    /// The line through `corners`, points of the picture that `fit` made
    /// of the drawing, as it will be drawn ([`hand::shape`]): what a drag
    /// shows.
    pub fn shaped(&self, corners: &[(f32, f32)], fit: Fit) -> Vec<(f32, f32)> {
        let back = |end: End| End {
            rect: fit.back_rect(end.rect),
            ..end
        };
        let corners: Vec<(f32, f32)> = corners.iter().map(|&p| fit.back(p)).collect();
        hand::shape(back(self.from), back(self.to), &corners)
            .into_iter()
            .map(|p| fit.point(p))
            .collect()
    }

    /// The fewest of `corners` that shape the same line: one that only
    /// lies on a straight run between two others goes, unless the line
    /// needs it to keep where it runs.
    pub fn simplest(&self, corners: &[(f32, f32)], fit: Fit) -> Vec<(f32, f32)> {
        let close = |a: &[(f32, f32)], b: &[(f32, f32)]| {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(p, q)| (p.0 - q.0).abs() < 0.01 && (p.1 - q.1).abs() < 0.01)
        };
        let full = self.shaped(corners, fit);
        let mut kept = corners.to_vec();
        let mut i = 0;
        while i < kept.len() {
            let mut fewer = kept.clone();
            fewer.remove(i);
            if !fewer.is_empty() && close(&self.shaped(&fewer, fit), &full) {
                kept = fewer;
            } else {
                i += 1;
            }
        }
        kept
    }

    /// The entry for `corners`, points of the picture: each as its share
    /// of the span of the two boxes, which `fit` leaves as it is.
    pub fn entry_for(&self, corners: &[(f32, f32)]) -> hand::Line {
        let span = hand::span(self.from.rect, self.to.rect);
        hand::Line {
            key: self.key.clone(),
            corners: corners.iter().map(|&p| Corner::of(p, span)).collect(),
        }
    }
}

/// A box of a graph diagram, which the writer may hold beside another
/// ([0021](../../../docs/adr/0021-boxes-held-in-place.md)).
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// What the block of lines by hand calls it.
    pub name: String,
    pub rect: Rect,
    /// The container it keeps to, by the indices of its members from the
    /// top: only boxes of the same one stand in a rank with it.
    pub within: Vec<usize>,
    /// The ranks of that container run across the page, left to right,
    /// rather than down it.
    pub across: bool,
    /// The zero-based line of the entry that holds it; none when the
    /// layout places it.
    pub entry: Option<usize>,
    /// It holds others: a composite state, a package, a subgraph, which
    /// the pane may fold to its box
    /// ([0024](../../../docs/adr/0024-focus-and-collapse.md)).
    pub frame: bool,
    /// The layout alone says where it stands: a box of a mind map or a
    /// WBS, which folds and takes the focus and is held beside no other.
    pub fixed: bool,
    /// The part it is drawn in (docs/adr/0029), where its drawer marks its
    /// parts and the name is not enough: two boxes may share a name.
    pub part: Option<String>,
}

/// A state's box, or the mark of a pseudo state.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    /// The name transitions use; empty for a start or an end.
    pub name: String,
    pub shape: Shape,
    /// Zero-based line where the state first appears.
    pub line: usize,
    /// The name of the state it sits in; `None` at the top.
    pub parent: Option<String>,
    pub rect: Rect,
    /// How round its corners are: a circle's radius for a start or an end.
    pub radius: f32,
    /// The part it is drawn in (docs/adr/0029): a state's key, a mark's
    /// place in the diagram's tree.
    pub part: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    State,
    Start,
    End,
    Choice,
    /// A fork or a join.
    Bar,
    History,
    /// An entry or an exit point on a state's border, a circle or a pin.
    Point,
}

/// A box of a mind map or a WBS drawn as a tile, which shows a diagram of
/// the project (`docs/adr/0018-diagrams-that-link.md`).
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    /// The key of what it shows: a diagram's file or a folder, as the
    /// map's maker gave it ([`crate::tree::Branch`]).
    pub key: String,
    /// What the tile is called.
    pub name: String,
    /// The whole tile.
    pub frame: Rect,
    /// The room in it for the picture.
    pub picture: Rect,
}

/// A line of a table's cell, and the line of the source it says.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub rect: Rect,
    /// Zero-based.
    pub line: usize,
}

/// The line a transition takes, from its source to the tip of its head.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    /// Zero-based line of the transition.
    pub line: usize,
    pub points: Vec<(f32, f32)>,
}

/// Which way a play's steps follow one another, the veil drawn back that
/// way: down the page (a sequence's messages), or as a git graph's time
/// runs, to the right or up. A step's `top` and `bottom` are where it
/// starts and ends along it: its x to the right, else its y.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Run {
    #[default]
    Down,
    Right,
    Up,
}

/// A message's arrow, and the band of the diagram it takes up; a commit of
/// a git graph; a moment of a timing diagram; or a note of its own, without
/// an arrow.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// Zero-based line of the message, of the commit, of the moment or of
    /// the note.
    pub line: usize,
    /// From the sender to the tip of the head; none for a note.
    pub points: Vec<(f32, f32)>,
    /// Where the step starts and ends along the way the steps run
    /// ([`Map::run`]): its y down or up the page, its x to the right.
    pub top: f32,
    pub bottom: f32,
    /// The boxes lit with it besides its arrow, `[x, y, w, h]`: a note
    /// beside a message, the note that is the step, or the lanes across a
    /// timing diagram's moment.
    pub also: Vec<[f32; 4]>,
    /// Optional label shown in the play bar for this step (a timing diagram's
    /// formatted timestamp).
    pub label: Option<String>,
    /// Active `(lane, state)` pairs at this step for a timing diagram (REQ-162).
    pub states: Vec<(String, String)>,
}

impl Map {
    /// The steps of a play, in order: the messages, and the notes of
    /// their own between them, by the lines they are written on, as the
    /// drawer takes them (a git graph's commits alone). Not by height:
    /// messages side by side (`&`) stand at heights of their own.
    pub fn steps(&self) -> Vec<Step> {
        let mut steps: Vec<Step> = self.messages.iter().chain(&self.notes).cloned().collect();
        if !self.notes.is_empty() {
            steps.sort_by_key(|step| step.line);
        }
        steps
    }
}

/// How a drawing's units become the finished picture's: moved past the
/// margin, then scaled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub dx: f32,
    pub dy: f32,
    pub sx: f32,
    pub sy: f32,
}

impl Default for Fit {
    fn default() -> Self {
        Self {
            dx: 0.0,
            dy: 0.0,
            sx: 1.0,
            sy: 1.0,
        }
    }
}

impl Fit {
    pub fn point(self, (x, y): (f32, f32)) -> (f32, f32) {
        ((x + self.dx) * self.sx, (y + self.dy) * self.sy)
    }

    /// The drawing's point that [`Fit::point`] put at `(x, y)`.
    pub fn back(self, (x, y): (f32, f32)) -> (f32, f32) {
        (x / self.sx - self.dx, y / self.sy - self.dy)
    }

    fn rect(self, r: Rect) -> Rect {
        let (x, y) = self.point((r.x, r.y));
        Rect {
            x,
            y,
            w: r.w * self.sx,
            h: r.h * self.sy,
        }
    }

    /// The drawing's rect that [`Fit::rect`] put at `r`.
    pub fn back_rect(self, r: Rect) -> Rect {
        let (x, y) = self.back((r.x, r.y));
        Rect {
            x,
            y,
            w: r.w / self.sx,
            h: r.h / self.sy,
        }
    }
}

impl Map {
    /// The map in the finished picture's units.
    pub fn placed(mut self, fit: Fit) -> Map {
        for spot in &mut self.states {
            spot.rect = fit.rect(spot.rect);
            spot.radius *= fit.sx;
        }
        for route in &mut self.transitions {
            for point in &mut route.points {
                *point = fit.point(*point);
            }
        }
        for cell in &mut self.cells {
            cell.rect = fit.rect(cell.rect);
        }
        for ground in &mut self.grounds {
            ground.rect = fit.rect(ground.rect);
        }
        for tied in &mut self.tied {
            tied.rect = fit.rect(tied.rect);
        }
        for echo in &mut self.echoes {
            *echo = fit.rect(*echo);
        }
        for shape in &mut self.shapes {
            shape.rect = fit.rect(shape.rect);
        }
        for head in &mut self.heads {
            head.rect = fit.rect(head.rect);
            head.label = fit.rect(head.label);
            head.line *= fit.sy;
        }
        for band in &mut self.bands {
            band.rect = fit.rect(band.rect);
            band.over = fit.rect(band.over);
        }
        for step in self.messages.iter_mut().chain(&mut self.notes) {
            for point in &mut step.points {
                *point = fit.point(*point);
            }
            for [x, y, w, h] in &mut step.also {
                let moved = fit.rect(Rect {
                    x: *x,
                    y: *y,
                    w: *w,
                    h: *h,
                });
                (*x, *y, *w, *h) = (moved.x, moved.y, moved.w, moved.h);
            }
            // Along the way the steps run: across the page, from left to
            // right; else down it.
            if self.run == Run::Right {
                step.top = fit.point((step.top, 0.0)).0;
                step.bottom = fit.point((step.bottom, 0.0)).0;
            } else {
                step.top = fit.point((0.0, step.top)).1;
                step.bottom = fit.point((0.0, step.bottom)).1;
            }
        }
        for wire in &mut self.wires {
            for point in wire.points.iter_mut().chain(&mut wire.path) {
                *point = fit.point(*point);
            }
            wire.from.rect = fit.rect(wire.from.rect);
            wire.to.rect = fit.rect(wire.to.rect);
            for rect in &mut wire.labels {
                *rect = fit.rect(*rect);
            }
            for point in wire.heads.iter_mut().flat_map(|head| &mut head.points) {
                *point = fit.point(*point);
            }
            wire.stroke.width *= fit.sx;
            wire.stroke.dash = wire
                .stroke
                .dash
                .map(|(on, off)| (on * fit.sx, off * fit.sx));
        }
        for place in &mut self.places {
            place.rect = fit.rect(place.rect);
        }
        for tile in &mut self.tiles {
            tile.frame = fit.rect(tile.frame);
            tile.picture = fit.rect(tile.picture);
        }
        self.fit = fit;
        self
    }

    /// Every line moved down by `lines`: for a diagram read from inside a
    /// longer text.
    pub fn shifted(mut self, lines: usize) -> Map {
        for tied in self.tied.iter_mut().chain(&mut self.shapes) {
            tied.line = tied.line.saturating_add(lines);
        }
        for spot in &mut self.states {
            spot.line = spot.line.saturating_add(lines);
        }
        for route in &mut self.transitions {
            route.line = route.line.saturating_add(lines);
        }
        for step in self.messages.iter_mut().chain(&mut self.notes) {
            step.line = step.line.saturating_add(lines);
        }
        for cell in &mut self.cells {
            cell.line = cell.line.saturating_add(lines);
        }
        for wire in &mut self.wires {
            wire.line = wire.line.map(|l| l.saturating_add(lines));
            wire.entry = wire.entry.map(|e| e.saturating_add(lines));
        }
        for place in &mut self.places {
            place.entry = place.entry.map(|e| e.saturating_add(lines));
        }
        for (line, _) in &mut self.misses {
            *line = line.saturating_add(lines);
        }
        for (_, line) in &mut self.written {
            *line = line.saturating_add(lines);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_no_source_has_stays_without_one_when_shifted() {
        // A transition drawn only to show it went (a diff) has no line.
        let map = Map {
            transitions: vec![
                Route {
                    line: usize::MAX,
                    points: Vec::new(),
                },
                Route {
                    line: 3,
                    points: Vec::new(),
                },
            ],
            ..Map::default()
        }
        .shifted(5);
        assert_eq!(map.transitions[0].line, usize::MAX);
        assert_eq!(map.transitions[1].line, 8);
    }

    /// An activity diagram ties its actions, tests, labels, notes and
    /// partitions to their lines; a swimlane's name, which every `|lane|`
    /// line names, is not.
    #[test]
    fn an_activity_diagram_ties_what_one_line_writes() {
        let source = "@startuml\n|Build|\nstart\n:Build;\nif (ok?) then (yes)\n  :ship;\n  note right: Build\nelse (no)\nendif\npartition Wrap {\n  :pack\n  it;\n}\nstop\n@enduml\n";
        let map = crate::render_mapped(source, None).unwrap().1;
        let mut lines: Vec<(usize, usize)> =
            map.tied.iter().map(|tied| (tied.line, tied.span)).collect();
        lines.sort_unstable();
        assert_eq!(
            lines,
            [
                (3, 1),
                (4, 1),
                (4, 1),
                (5, 1),
                (6, 1),
                (7, 1),
                (9, 1),
                (10, 2)
            ]
        );
    }

    /// What one line alone writes is tied to it in a state diagram too, in
    /// PlantUML and in Mermaid: a transition's label, a line of a state's
    /// description, a note. A state's name, which many lines mention, is
    /// not.
    #[test]
    fn a_state_diagram_ties_what_one_line_writes() {
        let lines = |source: &str| {
            let map = crate::render_mapped(source, None).unwrap().1;
            let mut lines: Vec<usize> = map.tied.iter().map(|tied| tied.line).collect();
            lines.sort_unstable();
            lines
        };
        let plantuml = "@startuml\n[*] --> Idle\nIdle --> Busy : Busy\nIdle : Busy\nnote right of Busy : Busy\nBusy --> Idle\n@enduml\n";
        assert_eq!(lines(plantuml), [2, 3, 4]);
        let mermaid = "stateDiagram-v2\n  [*] --> Idle\n  Idle --> Busy : Busy\n  state Outer {\n    A --> B : go\n  }\n";
        let map = crate::state::from_mermaid(mermaid)
            .map(|d| crate::state::draw_mapped(&d).unwrap().1)
            .unwrap();
        let mut found: Vec<usize> = map.tied.iter().map(|tied| tied.line).collect();
        found.sort_unstable();
        assert_eq!(found, [2, 4]);
    }

    /// A class diagram ties what one line writes, in PlantUML and in
    /// Mermaid: a member, a heading among them, a stereotype, a line's
    /// label and its multiplicities, a note, a note of its own, a note's
    /// block from the line its words start on. A class's name, which many
    /// lines mention, is not. Words written amid others say where they
    /// stand: the multiplicities, also of a line turned, and a note's
    /// words before its alias.
    #[test]
    fn a_class_diagram_ties_what_one_line_writes() {
        let lines = |map: Map| {
            let mut lines: Vec<(usize, usize)> =
                map.tied.iter().map(|tied| (tied.line, tied.span)).collect();
            lines.sort_unstable();
            lines
        };
        let plantuml = "@startuml\nclass Order {\n  +id: int\n  == Lines ==\n  +total(): Money\n}\nclass Money <<value>>\nOrder \"1\" --> \"*\" Money : total\nnote right of Money : total\nnote \"free\" as N\nN .. Order\nnote left of Order\n  kept\n  long\nend note\n@enduml\n";
        assert_eq!(
            lines(crate::render_mapped(plantuml, None).unwrap().1),
            [
                (2, 1),
                (3, 1),
                (4, 1),
                (6, 1),
                (7, 1),
                (7, 1),
                (7, 1),
                (8, 1),
                (9, 1),
                (12, 2)
            ]
        );
        let cols = |source: &str| {
            let map = crate::render_mapped(source, None).unwrap().1;
            let mut cols: Vec<(usize, usize)> = map
                .tied
                .iter()
                .filter_map(|tied| Some((tied.line, tied.col?)))
                .collect();
            cols.sort_unstable();
            cols
        };
        assert_eq!(cols(plantuml), [(7, 7), (7, 15), (9, 6)]);
        let turned = "@startuml\nclass A\nclass B\nA \"1\" -up-> \"2\" B\n@enduml\n";
        assert_eq!(cols(turned), [(3, 3), (3, 13)]);
        let mermaid = "classDiagram\n  class Order {\n    +id int\n  }\n  Order \"1\" --> \"*\" Money : total\n";
        let map = crate::structure::from_mermaid(mermaid)
            .map(|d| crate::structure::draw_mapped(&d).unwrap().1)
            .unwrap();
        assert_eq!(lines(map), [(2, 1), (4, 1), (4, 1), (4, 1)]);
    }

    /// REQ-073: a sequence diagram's participants, a swimlane's names and a
    /// Gantt chart's axis and tasks are bands a pane keeps in sight; the
    /// picture is the same with them or without.
    #[test]
    fn long_diagrams_name_the_bands_a_pane_keeps_in_sight() {
        let bands = |source: &str| crate::render_mapped(source, None).unwrap().1.bands;
        let sequence = bands("@startuml\nAlice -> Bob : hello\nBob -> Carol : hi\n@enduml\n");
        assert_eq!(sequence.len(), 1);
        assert_eq!(sequence[0].edge, Edge::Top);
        assert!(
            sequence[0].rect.h > 10.0 && sequence[0].rect.w > 100.0,
            "{sequence:?}"
        );
        // It heads the lifelines under it, not the feet under them.
        let heads = sequence[0];
        assert!(
            (heads.over.y - (heads.rect.y + heads.rect.h)).abs() < 0.5,
            "{heads:?}"
        );
        assert!(heads.over.h > 30.0, "{heads:?}");
        let (_, lanes_map) = crate::render_mapped(
            "@startuml\n|#LightBlue|Shop|\nstart\n:order;\n|Store|\n:pack;\nstop\n@enduml\n",
            None,
        )
        .unwrap();
        assert_eq!(
            lanes_map.bands.iter().map(|b| b.edge).collect::<Vec<_>>(),
            [Edge::Top]
        );
        // Swimlane titles morph into floating pills like sequence participants,
        // and colored lanes expose their ground so the pill's halo matches.
        assert_eq!(lanes_map.heads.len(), 2, "{:?}", lanes_map.heads);
        assert_eq!(lanes_map.grounds.len(), 1, "{:?}", lanes_map.grounds);
        for head in &lanes_map.heads {
            assert!(
                head.rect.x >= lanes_map.bands[0].rect.x
                    && head.rect.x + head.rect.w
                        <= lanes_map.bands[0].rect.x + lanes_map.bands[0].rect.w
                    && head.label.w > 0.0
                    && head.line > 0.0,
                "{head:?}"
            );
        }
        let gantt = bands("@startgantt\n[Design] lasts 3 days\n[Build] lasts 5 days\n@endgantt\n");
        assert_eq!(
            gantt.iter().map(|b| b.edge).collect::<Vec<_>>(),
            [Edge::Top, Edge::Left]
        );
        // The names' band lies left of the axis', under it.
        assert!(
            gantt[1].rect.x + gantt[1].rect.w <= gantt[0].rect.x + 1.0,
            "{gantt:?}"
        );
        assert!(
            gantt[1].rect.y >= gantt[0].rect.y + gantt[0].rect.h - 1.0,
            "{gantt:?}"
        );
        // Without lanes, an activity diagram has none.
        assert!(bands("@startuml\nstart\n:a;\nstop\n@enduml\n").is_empty());
    }
}
