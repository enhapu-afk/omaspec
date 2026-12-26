//! Lays out a flow as tiles, PlantUML's way: every step is a tile with an
//! entry at its top and an exit at its bottom; a flow stacks its tiles and
//! joins them with arrows; `if`, loops and parallels set flows side by
//! side and draw the lines between them (the branching ones in
//! [`super::branch`]). Everything is placed as if there
//! were one swimlane, every point keeping the swimlane it belongs to;
//! [`super::draw`] then moves each swimlane's part into its column.

use super::skin::{Condition, Skin};
use super::tile::{Edge, Pt, Shape, Tile, pt};
use super::{ActionShape, Arrow, Backward, Flow, FrameKind, LineStyle, Node, Note, Step, Text};
use crate::Declined;
use crate::color;
use crate::svg::{Align, Stroke};
use crate::text::{self, Block, Family, Font};

/// The arrow between two steps.
pub(super) const GAP: f32 = 20.0;
/// Half the size of an empty diamond, and the width of a test's pointed ends.
pub(super) const HALF: f32 = 12.0;
/// The least a diamond with its test inside is wider than high.
const DIAMOND_RATIO: f32 = 1.6;
/// The narrowest a branch of an `if` or a parallel is, and the room beside it.
pub(super) const BRANCH_MIN: f32 = 30.0;
pub(super) const BRANCH_MARGIN: f32 = 10.0;
/// Between a loop and the line that leads back.
pub(super) const RAIL: f32 = 15.0;
/// How far a package's tab slants down to the frame, as PlantUML draws it.
pub(super) const PACKAGE_SLANT: f32 = 7.0;
/// Between an action and its note.
const NOTE_GAP: f32 = 15.0;

/// How wide a connector is at least, as PlantUML draws it.
const CONNECTOR: f32 = 22.0;
/// Height of a `fork` bar.
pub(super) const BAR: f32 = 6.0;
/// The least room between the bottom of a tile and the top of the next.
pub(super) const CLEAR: f32 = 10.0;

pub struct Layout<'a> {
    pub skin: &'a Skin,
    pub family: Family,
    /// Room a label takes before the step after it, to stand as low as a
    /// `goto` that leads to it ([`super::goto`]).
    pub spacers: std::collections::HashMap<String, f32>,
}

impl Layout<'_> {
    /// `text` measured: words its line alone writes, an action, a test, a
    /// label, a note, a partition's name. A swimlane's name, which many
    /// lines name, is measured where the lanes are drawn.
    pub(super) fn measure(&self, text: &Text, font: Font) -> Result<Block, Declined> {
        text::block(&text.value, font, self.family)
            .map(|block| block.written_at(text.line, text.col))
            .map_err(|e| Declined::at(text.line, e))
    }

    pub(super) fn measure_opt(&self, text: Option<&Text>, font: Font) -> Result<Block, Declined> {
        text.map_or(Ok(Block::empty()), |t| self.measure(t, font))
    }

    /// The line an arrow is drawn with.
    pub(super) fn stroke(&self, arrow: Option<&Arrow>) -> Result<Stroke, Declined> {
        let mut stroke = self.skin.arrow;
        let Some(arrow) = arrow else {
            return Ok(stroke);
        };
        if let Some(c) = &arrow.color {
            stroke.color = match color::parse(c) {
                Ok(Some(c)) => c,
                Ok(None) => return Err(Declined::at(arrow.line, "an arrow cannot be transparent")),
                Err(e) => return Err(Declined::at(arrow.line, e)),
            };
        }
        match arrow.style {
            LineStyle::Plain => {}
            LineStyle::Dashed => stroke = stroke.dashed(7.0, 7.0),
            LineStyle::Dotted => stroke = stroke.dashed(1.0, 3.0),
            LineStyle::Bold => stroke.width *= 2.0,
            // No width: the painter passes over it ([`super::draw`]).
            LineStyle::Hidden => stroke.width = 0.0,
        }
        Ok(stroke)
    }

    /// An arrow's words, a hidden arrow's too, as PlantUML draws them.
    pub(super) fn arrow_label(&self, arrow: Option<&Arrow>) -> Result<Block, Declined> {
        self.measure_opt(arrow.and_then(|a| a.label.as_ref()), self.skin.arrow_font)
    }

    /// The room the labels on the arrows into `flows` take above them.
    pub(super) fn labels_above(&self, flows: &[&Flow]) -> Result<f32, Declined> {
        let mut room: f32 = 0.0;
        for flow in flows {
            let arrow = flow.first_step().and_then(|s| s.arrow.as_ref());
            let label = self.arrow_label(arrow)?;
            if !label.is_empty() {
                room = room.max(label.height + 4.0);
            }
        }
        Ok(room)
    }

    /// A label beside a line going down from `(x, y)`.
    pub(super) fn beside(&self, text: Block, x: f32, y: f32, lane: usize) -> Option<Shape> {
        (!text.is_empty()).then_some(Shape::Label {
            at: (x + 6.0, y),
            text,
            align: Align::Left,
            lane,
        })
    }

    pub fn flow(&self, flow: &Flow, lane: usize) -> Result<Tile, Declined> {
        let mut tile: Option<Tile> = None;
        let mut before: Option<&Node> = None;
        // Labels that wait for the step after them, where they stand.
        let mut labels: Vec<String> = Vec::new();
        for step in &flow.steps {
            if let Node::Label { name } = &step.node {
                labels.push(name.clone());
                continue;
            }
            let mut next = self.step(step)?;
            if !labels.is_empty() {
                self.labelled(&mut tile, &mut next, &mut labels, step.lane)?;
            }
            tile = Some(match tile {
                None => {
                    next.arrow_in = step.arrow.clone().map(Box::new).or(next.arrow_in.take());
                    next
                }
                Some(mut prev) => {
                    let arrow = step.arrow.clone().map(Box::new).or(next.arrow_in.take());
                    // A `while` goes on by its own way out, which a hidden
                    // arrow after it hides too, as PlantUML draws it: the
                    // one before `detach` in an endless loop as well.
                    let hidden = arrow.as_ref().is_some_and(|a| a.style == LineStyle::Hidden);
                    if hidden
                        && matches!(before, Some(Node::While { .. }))
                        && let Some(out) = prev.exit
                    {
                        for edge in &mut prev.edges {
                            if edge.points.last() == Some(&out) {
                                edge.stroke.width = 0.0;
                            }
                        }
                    }
                    // `kill`, `detach`, `goto`: the flow ends at the step
                    // before it.
                    if matches!(step.node, Node::Goto { .. } | Node::Detach) {
                        Self::stop(&mut prev, &mut next, step)?;
                        prev
                    } else {
                        self.join(prev, next, arrow.as_deref())?
                    }
                }
            });
            before = Some(&step.node);
        }
        let mut tile = tile.unwrap_or_else(|| {
            let mut empty = Tile::new(
                Vec::new(),
                Vec::new(),
                pt(0.0, 0.0, lane),
                Some(pt(0.0, 0.0, lane)),
            );
            empty.empty = true;
            empty
        });
        // Labels last in the flow stand on the line where it goes on.
        if !labels.is_empty() {
            // Below where it stops, if it stops.
            let below = match tile.exit {
                Some(end) => pt(end.x, end.y + GAP / 2.0, end.lane),
                None => pt(tile.entry.x, tile.bounds.3 + GAP / 2.0, tile.entry.lane),
            };
            tile.jumps()
                .marks
                .extend(labels.drain(..).map(|name| (name, below)));
        }
        // A `while` that ends a branch whose last arrow is hidden goes on
        // by no way out either.
        let last = flow.last_step().map(|step| &step.node);
        if flow
            .out
            .as_ref()
            .is_some_and(|a| a.style == LineStyle::Hidden)
            && matches!(last, Some(Node::While { .. }))
            && let Some(out) = tile.exit
        {
            for edge in &mut tile.edges {
                if edge.points.last() == Some(&out) {
                    edge.stroke.width = 0.0;
                }
            }
        }
        tile.arrow_out = flow.out.clone().map(Box::new);
        Ok(tile)
    }

    /// `labels`, which stand halfway along the line into `next`, the step
    /// after them, marked on it; before it, below `tile`, the room a label
    /// takes to come down to its goto ([`super::goto`]). Apart from
    /// [`Self::flow`], whose frame is on the stack at every level of a
    /// nesting.
    #[inline(never)]
    fn labelled(
        &self,
        tile: &mut Option<Tile>,
        next: &mut Tile,
        labels: &mut Vec<String>,
        lane: usize,
    ) -> Result<(), Declined> {
        let room = labels
            .iter()
            .filter_map(|name| self.spacers.get(name))
            .fold(0.0, |a: f32, b| a.max(*b));
        let entry = next.entry;
        let above = pt(entry.x, entry.y - GAP / 2.0, entry.lane);
        next.jumps()
            .marks
            .extend(labels.drain(..).map(|name| (name, above)));
        if room > 0.0 {
            // After a flow that stopped, the room has no line: only a goto
            // leads on.
            let goes_on = tile.as_ref().is_none_or(|prev| prev.exit.is_some());
            let spacer = self.spacer(room, lane, goes_on);
            *tile = Some(match tile.take() {
                None => spacer,
                Some(prev) => self.join(prev, spacer, None)?,
            });
        }
        Ok(())
    }

    /// The flow of `prev` stops at `step`, a `kill`, `detach` or `goto`,
    /// with no arrow on, as PlantUML draws it; a goto goes on from there
    /// to its label. Labels before it, which `next` holds, stand where
    /// the flow stops.
    #[inline(never)]
    fn stop(prev: &mut Tile, next: &mut Tile, step: &Step) -> Result<(), Declined> {
        let out = prev.exit.take();
        let at = match out {
            Some(out) => pt(out.x, out.y + GAP / 2.0, out.lane),
            None => pt(prev.entry.x, prev.bounds.3 + GAP / 2.0, prev.entry.lane),
        };
        if let Some(jumps) = next.jumps.take() {
            let marks = jumps.marks.into_iter().map(|(name, _)| (name, at));
            prev.jumps().marks.extend(marks);
        }
        if let Node::Goto { name } = &step.node {
            // After `stop` or another goto nothing reaches it.
            let out = out.ok_or_else(|| {
                Declined::at(
                    step.line,
                    format!("`goto {name}` stands where its flow has stopped already"),
                )
            })?;
            prev.jumps().gotos.push((name.clone(), out, step.line));
        }
        Ok(())
    }

    /// `next` below `prev`, joined by an arrow if `prev` goes on.
    pub(super) fn join(
        &self,
        mut prev: Tile,
        mut next: Tile,
        arrow: Option<&Arrow>,
    ) -> Result<Tile, Declined> {
        let label = self.arrow_label(arrow)?;
        let (top, bottom) = (next.bounds.1, prev.bounds.3);
        // To a lane on one side, the line leaves from that side where it
        // can ([`Tile::turn_toward`]); the step it leads to stands under the
        // way out all the same.
        let under = prev.exit.map(|out| out.x);
        if let Some(out) = prev.exit
            && out.lane != next.entry.lane
        {
            let toward = match next.entry.lane < out.lane {
                true => f32::NEG_INFINITY,
                false => f32::INFINITY,
            };
            prev.turn_toward(toward, 0.0);
        }
        match prev.exit {
            Some(out) => {
                let turns = out.lane != next.entry.lane;
                // Words on the arrow stand above what `next` has above its
                // entry (a test beside its diamond).
                // A line that turns to another lane has its words at its
                // start, clear of it all.
                let (room, above) = if label.is_empty() {
                    (0.0, 0.0)
                } else if turns {
                    (label.height + 4.0, 0.0)
                } else {
                    (label.height + 4.0, (next.entry.y - next.bounds.1).max(0.0))
                };
                // Words stand below what the line leaves, a frame's bottom
                // too when it leaves a group from inside.
                let from = if label.is_empty() {
                    out.y
                } else {
                    out.y.max(bottom)
                };
                let need = GAP + room + above + if turns { CLEAR } else { 0.0 };
                let dy = (bottom + CLEAR - top).max(from + need - next.entry.y);
                let under = under.unwrap_or(out.x);
                next.translate(under - next.entry.x, dy);
                let entry = pt(under, next.entry.y, next.entry.lane);
                let mut points = vec![out];
                let mut y = from + (entry.y - above - from - label.height) / 2.0;
                if turns {
                    // A line to another swimlane turns across between the
                    // two tiles, below its label.
                    let gap_top = bottom.max(from + room);
                    let turn = (gap_top + next.bounds.1.min(entry.y - GAP / 2.0)) / 2.0;
                    points.push(pt(out.x, turn, out.lane));
                    points.push(pt(entry.x, turn, entry.lane));
                    y = from + 2.0;
                }
                points.push(entry);
                prev.edges
                    .push(Edge::new(points, !next.through, self.stroke(arrow)?).by(arrow));
                prev.shapes.extend(self.beside(label, out.x, y, out.lane));
            }
            None => next.translate(prev.entry.x - next.entry.x, bottom + GAP - top),
        }
        let exit = next.exit;
        prev.absorb(next);
        prev.exit = exit;
        prev.measure();
        Ok(prev)
    }

    fn step(&self, step: &Step) -> Result<Tile, Declined> {
        let lane = step.lane;
        let circle = |shape: Shape, d: f32, goes_on: bool| {
            let exit = goes_on.then_some(pt(d / 2.0, d, lane));
            Tile::new(vec![shape], Vec::new(), pt(d / 2.0, 0.0, lane), exit)
        };
        let mut tile = match &step.node {
            Node::Start => circle(
                Shape::Start {
                    center: (10.0, 10.0),
                    lane,
                    line: step.line,
                },
                20.0,
                true,
            ),
            Node::Stop => circle(
                Shape::Stop {
                    center: (11.0, 11.0),
                    lane,
                    line: step.line,
                },
                22.0,
                false,
            ),
            Node::End => circle(
                Shape::End {
                    center: (10.0, 10.0),
                    lane,
                    line: step.line,
                },
                20.0,
                false,
            ),
            Node::Detach | Node::Label { .. } => {
                Tile::new(Vec::new(), Vec::new(), pt(0.0, 0.0, lane), None)
            }
            // First in its flow, a `goto` leaves where the flow starts:
            // the line into it goes on as its own.
            Node::Goto { name } => {
                let mut tile = Tile::new(Vec::new(), Vec::new(), pt(0.0, 0.0, lane), None);
                let entry = tile.entry;
                tile.jumps().gotos.push((name.clone(), entry, step.line));
                tile.through = true;
                tile
            }
            Node::Connector { text, color } => {
                let block = self.measure(text, self.skin.activity.font)?;
                let d = (block.width.max(block.height) + 10.0).max(CONNECTOR);
                let (fill, gradient) = match color {
                    Some(c) => color::parse_fill(c).map_err(|e| Declined::at(text.line, e))?,
                    None => (self.skin.activity.fill, self.skin.activity.gradient),
                };
                let shape = Shape::Connector {
                    center: (d / 2.0, d / 2.0),
                    radius: d / 2.0,
                    text: block,
                    fill,
                    gradient,
                    lane,
                };
                circle(shape, d, true)
            }
            Node::Action {
                text,
                color,
                shape,
                note,
            } => self.action(text, color.as_deref(), *shape, note.as_ref(), lane)?,
            Node::If {
                branches,
                otherwise,
                end_line,
            } if branches.len() == 1 => {
                self.if_else(&branches[0], otherwise, lane, step.line, *end_line)?
            }
            Node::If {
                branches,
                otherwise,
                end_line,
            } if self.skin.vertical_if && branches.len() > 1 => {
                self.if_column(branches, otherwise, lane, step.line, *end_line)?
            }
            Node::If {
                branches,
                otherwise,
                end_line,
            } => self.if_row(branches, otherwise, lane, step.line, *end_line)?,
            Node::Switch {
                test,
                cases,
                end_line,
            } => self.switch(test, cases, lane, step.line, *end_line)?,
            Node::While {
                test,
                yes,
                body,
                out,
                backward,
            } => self.while_loop(
                test,
                [yes.as_ref(), out.as_ref()],
                body,
                backward.as_deref(),
                lane,
                step.line,
            )?,
            Node::Repeat {
                start,
                body,
                backward,
                test,
                yes,
                out,
                end_line,
            } => {
                let labels = [test.as_ref(), yes.as_ref(), out.as_ref()];
                self.repeat(
                    start.as_ref(),
                    body,
                    backward.as_deref(),
                    labels,
                    lane,
                    step.line,
                    *end_line,
                )?
            }
            Node::Parallel {
                kind,
                flows,
                label,
                end_line,
            } => self.parallel(*kind, flows, label.as_ref(), lane, step.line, *end_line)?,
            Node::Group {
                title,
                color,
                flow,
                kind,
            } => self.group(title, color.as_deref(), flow, *kind, lane, step.line)?,
        };
        if !step.notes.is_empty() {
            self.attach_step_notes(&mut tile, &step.notes, lane)?;
        }
        Ok(tile)
    }

    /// Places floating notes attached to `step` beside its laid-out `tile`,
    /// stacking multiple notes on the same side with a small gap.
    fn attach_step_notes(
        &self,
        tile: &mut Tile,
        notes: &[Note],
        lane: usize,
    ) -> Result<(), Declined> {
        let (bl, bt, br, bb) = tile.bounds;
        let base_w = (br - bl).max(0.0);
        let base_h = (bb - bt).max(0.0);
        let (mut left_y, mut right_y): (Option<f32>, Option<f32>) = (None, None);
        for note in notes {
            let mut shape = self.note_beside(note, (bl, bt, base_w, base_h), lane)?;
            if let Shape::Note { rect, .. } = &mut shape {
                let cursor = if note.right {
                    &mut right_y
                } else {
                    &mut left_y
                };
                if let Some(y) = *cursor {
                    rect.1 = y;
                }
                *cursor = Some(rect.1 + rect.3 + 8.0);
            }
            tile.shapes.push(shape);
        }
        tile.measure();
        Ok(())
    }

    /// `note` beside the box `rect`, its middle level with the box's.
    fn note_beside(
        &self,
        note: &Note,
        (x, y, w, h): (f32, f32, f32, f32),
        lane: usize,
    ) -> Result<Shape, Declined> {
        let skin = self.skin;
        let body = self.measure(&note.text, skin.note.font)?;
        let (nw, nh) = (body.width + 22.0, body.height + 10.0);
        let (fill, gradient) = match &note.color {
            Some(c) => color::parse_fill(c).map_err(|e| Declined::at(note.text.line, e))?,
            None => (skin.note.fill, skin.note.gradient),
        };
        let nx = match note.right {
            true => x + w + NOTE_GAP,
            false => x - NOTE_GAP - nw,
        };
        Ok(Shape::Note {
            rect: (nx, y + (h - nh) / 2.0, nw, nh),
            text: body,
            fill,
            gradient,
            lane,
        })
    }

    fn action(
        &self,
        text: &Text,
        color: Option<&str>,
        shape: ActionShape,
        note: Option<&Note>,
        lane: usize,
    ) -> Result<Tile, Declined> {
        let skin = self.skin;
        let block = self.measure(text, skin.activity.font)?;
        let (fill, gradient) = match color {
            Some(c) => color::parse_fill(c).map_err(|e| Declined::at(text.line, e))?,
            None => (skin.activity.fill, skin.activity.gradient),
        };
        let (w, h) = (
            block.width + 2.0 * skin.padding + room(shape).0,
            block.height + 2.0 * skin.padding,
        );
        let mut shapes = Vec::new();
        let mut top = 0.0;
        if let Some(note) = note {
            let body = self.measure(&note.text, skin.note.font)?;
            let (nw, nh) = (body.width + 22.0, body.height + 10.0);
            let (nfill, ngrad) = match &note.color {
                Some(c) => color::parse_fill(c).map_err(|e| Declined::at(note.text.line, e))?,
                None => (skin.note.fill, skin.note.gradient),
            };
            let nx = if note.right {
                w + NOTE_GAP
            } else {
                -NOTE_GAP - nw
            };
            top = ((nh - h) / 2.0).max(0.0);
            shapes.push(Shape::Note {
                rect: (nx, ((h - nh) / 2.0).max(0.0), nw, nh),
                text: body,
                fill: nfill,
                gradient: ngrad,
                lane,
            });
        }
        shapes.push(Shape::Box {
            rect: (0.0, top, w, h),
            text: block,
            fill,
            gradient,
            shape,
            lane,
        });
        Ok(Tile::new(
            shapes,
            Vec::new(),
            pt(w / 2.0, top, lane),
            Some(pt(w / 2.0, top + h, lane)),
        ))
    }

    /// A test's diamond: its size and measured text; an empty diamond
    /// without a test.
    /// The diamond of an `if`, a `while`, a `repeat` or a `switch`: its
    /// width and height, the words in it and those beside it, which
    /// `conditionStyle diamond` sets beside an empty diamond.
    pub(super) fn test(&self, test: Option<&Text>) -> Result<(f32, f32, Block, Block), Declined> {
        if self.skin.condition == Condition::Beside {
            let text = self.measure_opt(test, self.skin.diamond.font)?;
            return Ok((2.0 * HALF, 2.0 * HALF, Block::empty(), text));
        }
        let (w, h, text) = self.diamond(test)?;
        Ok((w, h, text, Block::empty()))
    }

    /// `conditionStyle diamond`: the words of a test above its diamond,
    /// right of the line in at `x`.
    pub(super) fn test_words(&self, text: Block, x: f32, lane: usize) -> Option<Shape> {
        (!text.is_empty()).then(|| Shape::Test {
            at: (x + 6.0, -text.height - 2.0),
            text,
            lane,
        })
    }

    /// A diamond with its test in it, as `conditionStyle` says; a row of
    /// `elseif`s keeps the hexagons of `inside` for `diamond` too.
    pub(super) fn diamond(&self, test: Option<&Text>) -> Result<(f32, f32, Block), Declined> {
        let text = self.measure_opt(test, self.skin.diamond.font)?;
        if text.is_empty() || text.width == 0.0 {
            return Ok((2.0 * HALF, 2.0 * HALF, Block::empty()));
        }
        if self.skin.condition == Condition::InsideDiamond {
            // Any `t` keeps the corners of the text and its margin on the
            // diamond's sides, which is then `t` times as wide as high: the
            // text's own shape, twice its size each way, but at least
            // [`DIAMOND_RATIO`] as wide as high.
            let (w, h) = (text.width + 8.0, text.height + 4.0);
            let t = (w / h).max(DIAMOND_RATIO);
            return Ok((w + h * t, h + w / t, text));
        }
        let w = text.width.max(2.0 * HALF) + 2.0 * HALF;
        let h = text.height.max(2.0 * HALF);
        Ok((w, h, text))
    }

    /// The line into a branch from `start` (a corner of a diamond or a
    /// point on a bar), with the label of its first arrow; for an empty
    /// branch only the start of the line, which [`Self::merge`] goes on.
    pub(super) fn branch_line(
        &self,
        shapes: &mut Vec<Shape>,
        start: Vec<Pt>,
        tile: &Tile,
    ) -> Result<Option<Edge>, Declined> {
        if tile.empty {
            return Ok(None);
        }
        let arrow = tile.arrow_in.as_deref();
        let last = *start.last().expect("a line starts somewhere");
        let mut points = start;
        points.push(tile.entry);
        // Just above the entry and what the flow has above it (a test
        // beside its diamond), below whatever the line starts at.
        let label = self.arrow_label(arrow)?;
        let above = (tile.entry.y - tile.bounds.1).max(0.0);
        let y = tile.entry.y - above - label.height - 2.0;
        shapes.extend(self.beside(label, last.x, y, tile.entry.lane));
        Ok(Some(
            Edge::new(points, !tile.through, self.stroke(arrow)?).by(arrow),
        ))
    }

    /// `while`: the diamond, the flow below it, the way back on the right,
    /// through its `backward` action if it has one, and the way out on the
    /// left, as PlantUML draws it.
    fn while_loop(
        &self,
        test: &Text,
        [yes, out]: [Option<&Text>; 2],
        body: &Flow,
        backward: Option<&Backward>,
        lane: usize,
        line: usize,
    ) -> Result<Tile, Declined> {
        let font = self.skin.arrow_font;
        let (dw, dh, text, beside) = self.test(Some(test))?;
        let yes = self.measure_opt(yes, font)?;
        let out = self.measure_opt(out, font)?;
        let cy = dh / 2.0;
        let top = dh + GAP.max(yes.height + 8.0) + self.labels_above(&[body])?;
        let mut body = self.flow(body, lane)?;
        body.translate(-body.entry.x, top - body.bounds.1);
        let mut shapes = vec![Shape::Diamond {
            rect: (-dw / 2.0, 0.0, dw, dh),
            text,
            lane,
            line,
        }];
        // `conditionStyle diamond`: the test above, right of the line in.
        shapes.extend(self.test_words(beside, 0.0, lane));
        // How far right the words beside the line into the body reach: its
        // `yes`, the words on its first arrow.
        let words = self.arrow_label(body.arrow_in.as_deref())?;
        let reach = [(&yes, 4.0), (&words, 6.0)]
            .into_iter()
            .filter(|(block, _)| !block.is_empty())
            .map(|(block, x)| x + block.width)
            .fold(0.0, f32::max);
        shapes.extend(self.beside(yes, -2.0, dh + 1.0, lane));
        let mut edges = Vec::new();
        let empty = body.empty;
        let start = vec![pt(0.0, dh, lane)];
        match self.branch_line(&mut shapes, start, &body)? {
            Some(edge) => edges.push(edge),
            None => edges.push(Edge::new(
                vec![pt(0.0, dh, lane), pt(0.0, top, lane)],
                false,
                self.stroke(None)?,
            )),
        }
        let bottom = if empty { top } else { body.bounds.3 };
        let mut back_y = bottom + CLEAR;
        let goes_back = if empty {
            Some(pt(0.0, top, lane))
        } else {
            body.exit
        };
        let back_stroke = self.stroke(body.arrow_out.as_deref())?;
        let plain = self.stroke(None)?;
        // The side the way out takes: right, or left with a `backward`.
        // The way back runs on the right, the way out on the left, as
        // PlantUML draws them.
        match backward {
            None => {
                if let Some(exit) = goes_back {
                    let right = if empty { 0.0 } else { body.bounds.2 };
                    let rail = right.max(dw / 2.0).max(reach + 4.0) + RAIL;
                    edges.push(
                        Edge::new(
                            vec![
                                exit,
                                pt(exit.x, back_y, lane),
                                pt(rail, back_y, lane),
                                pt(rail, cy, lane),
                                pt(dw / 2.0, cy, lane),
                            ],
                            true,
                            back_stroke,
                        )
                        .by(body.arrow_out.as_deref()),
                    );
                }
            }
            Some(back) => {
                let pad = self.skin.padding;
                let text = self.measure(&back.text, self.skin.activity.font)?;
                let incoming = self.measure_opt(back.incoming.as_ref(), font)?;
                let outgoing = self.measure_opt(back.outgoing.as_ref(), font)?;
                let (w, h) = (text.width + 2.0 * pad, text.height + 2.0 * pad);
                // Room on the right for the action and the lines to it.
                back_y = back_y.max(cy + h + 2.0 * GAP + incoming.height + outgoing.height);
                // A note after it is the body's last action's, so it has
                // none of its own.
                let right = if empty { 0.0 } else { body.bounds.2 };
                let right = right.max(dw / 2.0).max(reach + 4.0);
                let x = right + RAIL + w / 2.0;
                let y = (cy + back_y) / 2.0 - h / 2.0;
                shapes.push(Shape::Box {
                    rect: (x - w / 2.0, y, w, h),
                    text,
                    fill: self.skin.activity.fill,
                    gradient: self.skin.activity.gradient,
                    shape: ActionShape::Plain,
                    lane,
                });
                shapes.extend(self.beside(incoming, x, y + h + 2.0, lane));
                shapes.extend(self.beside(outgoing, x, cy + 2.0, lane));
                if let Some(exit) = goes_back {
                    edges.push(
                        Edge::new(
                            vec![
                                exit,
                                pt(exit.x, back_y, lane),
                                pt(x, back_y, lane),
                                pt(x, y + h, lane),
                            ],
                            true,
                            back_stroke,
                        )
                        .by(body.arrow_out.as_deref()),
                    );
                }
                edges.push(Edge::new(
                    vec![pt(x, y, lane), pt(x, cy, lane), pt(dw / 2.0, cy, lane)],
                    true,
                    plain,
                ));
            }
        }
        let corner = -dw / 2.0;
        if !out.is_empty() {
            shapes.push(Shape::Label {
                at: (corner - 2.0, cy - out.height - 1.0),
                text: out.clone(),
                align: Align::Right,
                lane,
            });
        }
        let rail = body.bounds.0.min(corner - out.width - 8.0) - RAIL;
        let exit_y = back_y + RAIL;
        edges.push(Edge::new(
            vec![
                pt(corner, cy, lane),
                pt(rail, cy, lane),
                pt(rail, exit_y, lane),
                pt(0.0, exit_y, lane),
            ],
            false,
            plain,
        ));
        let mut tile = Tile::new(
            shapes,
            edges,
            pt(0.0, 0.0, lane),
            Some(pt(0.0, exit_y, lane)),
        );
        tile.absorb(body);
        Ok(tile)
    }

    /// A loop: where it starts, a mark the ways back join (or the action
    /// it starts with, `start`), its body, its test, and the way back on
    /// the right, through its `backward` action if it has one, as PlantUML
    /// draws it.
    #[allow(clippy::too_many_arguments)]
    fn repeat(
        &self,
        start: Option<&Text>,
        body: &Flow,
        backward: Option<&Backward>,
        [test, yes, out]: [Option<&Text>; 3],
        lane: usize,
        line: usize,
        end_line: usize,
    ) -> Result<Tile, Declined> {
        let font = self.skin.arrow_font;
        let yes = self.measure_opt(yes, font)?;
        let out = self.measure_opt(out, font)?;
        let (dw, dh, text, beside) = self.test(test)?;
        // `conditionStyle diamond` draws no words on the ways out of a
        // `repeat`'s test, as PlantUML draws it.
        let (yes, out) = match beside.is_empty() {
            true => (yes, out),
            false => (Block::empty(), Block::empty()),
        };
        // What the ways back join: its half width, its height, and the
        // height they meet it at, on its sides.
        let (head, half, high) = match start {
            Some(start) => {
                let pad = self.skin.padding;
                let block = self.measure(start, self.skin.activity.font)?;
                let (w, h) = (block.width + 2.0 * pad, block.height + 2.0 * pad);
                let shape = Shape::Box {
                    rect: (-w / 2.0, 0.0, w, h),
                    text: block,
                    fill: self.skin.activity.fill,
                    gradient: self.skin.activity.gradient,
                    shape: ActionShape::Plain,
                    lane,
                };
                (shape, w / 2.0, h)
            }
            None => {
                let shape = Shape::Diamond {
                    rect: (-HALF, 0.0, 2.0 * HALF, 2.0 * HALF),
                    text: Block::empty(),
                    lane,
                    line,
                };
                (shape, HALF, 2.0 * HALF)
            }
        };
        let meet = high / 2.0;
        let back = match backward {
            Some(b) => Some((
                self.measure(&b.text, self.skin.activity.font)?,
                self.measure_opt(b.incoming.as_ref(), font)?,
                self.measure_opt(b.outgoing.as_ref(), font)?,
            )),
            None => None,
        };
        let back_note = backward.and_then(|b| b.note.as_ref());
        let mut shapes = vec![head];
        let mut edges = Vec::new();
        let top = high + GAP + self.labels_above(&[body])?;
        let mut body = self.flow(body, lane)?;
        body.translate(-body.entry.x, top - body.bounds.1);
        let empty = body.empty;
        let mut test_top = if empty { top } else { body.bounds.3 + GAP };
        // `conditionStyle diamond`: the test's words, right of the
        // diamond above its line, keep below the body.
        if !beside.is_empty() {
            let above = if empty { top } else { body.bounds.3 };
            test_top = test_top.max(above + 4.0 + beside.height + 1.0 - dh / 2.0);
        }
        if let Some((text, incoming, outgoing)) = &back {
            // Room on the right for the action and the lines to it.
            let height = text.height + 2.0 * self.skin.padding;
            let room = height + 2.0 * GAP + incoming.height + outgoing.height;
            test_top = test_top.max(meet + room - dh / 2.0);
        }
        let start = vec![pt(0.0, high, lane)];
        match self.branch_line(&mut shapes, start, &body)? {
            Some(edge) => edges.push(edge),
            None => edges.push(Edge::new(
                vec![pt(0.0, high, lane), pt(0.0, test_top, lane)],
                true,
                self.stroke(None)?,
            )),
        }
        if !empty && let Some(exit) = body.exit {
            let mut points = vec![exit];
            if exit.x.abs() > 0.5 {
                let mid = (exit.y + test_top) / 2.0;
                points.extend([pt(exit.x, mid, lane), pt(0.0, mid, lane)]);
            }
            points.push(pt(0.0, test_top, lane));
            edges.push(
                Edge::new(points, true, self.stroke(body.arrow_out.as_deref())?)
                    .by(body.arrow_out.as_deref()),
            );
        }
        shapes.push(Shape::Diamond {
            rect: (-dw / 2.0, test_top, dw, dh),
            text,
            lane,
            line: end_line,
        });
        let cy = test_top + dh / 2.0;
        // `conditionStyle diamond`: the test right of the diamond, above
        // the line from its right corner.
        let beside_w = match beside.is_empty() {
            true => 0.0,
            false => 2.0 + beside.width,
        };
        if !beside.is_empty() {
            shapes.push(Shape::Test {
                at: (dw / 2.0 + 2.0, cy - beside.height - 1.0),
                text: beside,
                lane,
            });
        }
        let plain = self.stroke(None)?;
        match back {
            None => {
                let right = if empty { 0.0 } else { body.bounds.2 };
                let rail = right
                    .max(dw / 2.0 + yes.width + 8.0)
                    .max(dw / 2.0 + beside_w + 8.0)
                    .max(half)
                    + RAIL;
                if !yes.is_empty() {
                    shapes.push(Shape::Label {
                        at: (dw / 2.0 + 2.0, cy - yes.height - 1.0),
                        text: yes,
                        align: Align::Left,
                        lane,
                    });
                }
                edges.push(Edge::new(
                    vec![
                        pt(dw / 2.0, cy, lane),
                        pt(rail, cy, lane),
                        pt(rail, meet, lane),
                        pt(half, meet, lane),
                    ],
                    true,
                    plain,
                ));
            }
            Some((text, incoming, outgoing)) => {
                let pad = self.skin.padding;
                let (w, h) = (text.width + 2.0 * pad, text.height + 2.0 * pad);
                let right = if empty { 0.0 } else { body.bounds.2 };
                let right = right
                    .max(dw / 2.0 + yes.width + 8.0)
                    .max(dw / 2.0 + beside_w + 8.0)
                    .max(half);
                // A note left of the action on the way back takes room
                // between it and the loop, as PlantUML gives it.
                let left_note = match back_note.filter(|note| !note.right) {
                    Some(note) => {
                        self.measure(&note.text, self.skin.note.font)?.width + 22.0 + NOTE_GAP
                    }
                    None => 0.0,
                };
                let x = right + RAIL + left_note + w / 2.0;
                let y = (meet + cy) / 2.0 - h / 2.0;
                shapes.push(Shape::Box {
                    rect: (x - w / 2.0, y, w, h),
                    text,
                    fill: self.skin.activity.fill,
                    gradient: self.skin.activity.gradient,
                    shape: ActionShape::Plain,
                    lane,
                });
                if let Some(note) = back_note {
                    shapes.push(self.note_beside(note, (x - w / 2.0, y, w, h), lane)?);
                }
                if !yes.is_empty() {
                    shapes.push(Shape::Label {
                        at: (dw / 2.0 + 2.0, cy - yes.height - 1.0),
                        text: yes,
                        align: Align::Left,
                        lane,
                    });
                }
                shapes.extend(self.beside(incoming, x, y + h + 2.0, lane));
                shapes.extend(self.beside(outgoing, x, meet + 2.0, lane));
                edges.push(Edge::new(
                    vec![pt(dw / 2.0, cy, lane), pt(x, cy, lane), pt(x, y + h, lane)],
                    true,
                    plain,
                ));
                edges.push(Edge::new(
                    vec![pt(x, y, lane), pt(x, meet, lane), pt(half, meet, lane)],
                    true,
                    plain,
                ));
            }
        }
        let bottom = test_top + dh;
        shapes.extend(self.beside(out, -2.0, bottom + 1.0, lane));
        let mut tile = Tile::new(
            shapes,
            edges,
            pt(0.0, 0.0, lane),
            Some(pt(0.0, bottom, lane)),
        );
        tile.absorb(body);
        Ok(tile)
    }

    /// A partition: a frame around its flow, as wide as the flow and its
    /// name need, the name in a tab at the top left.
    fn group(
        &self,
        title: &Text,
        color: Option<&str>,
        flow: &Flow,
        kind: FrameKind,
        lane: usize,
        line: usize,
    ) -> Result<Tile, Declined> {
        let (look, _) = self.skin.frame_of(kind);
        let name = self.measure(title, look.font)?;
        let (fill, gradient) = match color {
            Some(c) => color::parse_fill(c).map_err(|e| Declined::at(title.line, e))?,
            None => (look.fill, look.gradient),
        };
        let mut inner = self.flow(flow, lane)?;
        // A name in the middle, or a package's tab above the frame, takes
        // more room at the top than a tab in the corner.
        let tab = matches!(kind, FrameKind::Partition | FrameKind::Group);
        let more = if tab { 0.0 } else { 8.0 };
        let head = (name.height + 20.0).max(25.0) + more;
        let mut width = (inner.width() + 2.0 * BRANCH_MARGIN).max(name.width + 20.0);
        inner.place((width - inner.width()) / 2.0, head);
        // The line into the flow passes right of the tab, not through it.
        let tab = match (name.width > 0.0, kind) {
            (false, _) => 0.0,
            (true, FrameKind::Partition | FrameKind::Group) => name.width + 10.0,
            (true, FrameKind::Package) => name.width + 8.0 + PACKAGE_SLANT,
            (true, FrameKind::Rectangle | FrameKind::Card) => 0.0,
        };
        let short = tab + 8.0 - inner.entry.x;
        if tab > 0.0 && short > 0.0 {
            inner.translate(short, 0.0);
            width += short;
        }
        // A name in the middle gives way to the line into the flow: to its
        // left where there is room, else to its right.
        let mut title_at = match kind {
            FrameKind::Partition | FrameKind::Group => 3.0,
            FrameKind::Package => 4.0,
            FrameKind::Rectangle | FrameKind::Card => (width - name.width) / 2.0,
        };
        let entry_x = inner.entry.x;
        if matches!(kind, FrameKind::Rectangle | FrameKind::Card)
            && name.width > 0.0
            && entry_x > title_at - 4.0
            && entry_x < title_at + name.width + 4.0
        {
            title_at = if entry_x - 6.0 - name.width >= 4.0 {
                entry_x - 6.0 - name.width
            } else {
                width = width.max(entry_x + 6.0 + name.width + 4.0);
                entry_x + 6.0
            };
        }
        let height = inner.bounds.3 + 20.0;
        let mut edges = Vec::new();
        let (entry, exit) = if inner.empty {
            // Nothing inside: the line goes straight through.
            let x = inner.entry.x;
            edges.push(Edge::new(
                vec![pt(x, 0.0, lane), pt(x, height, lane)],
                false,
                self.stroke(None)?,
            ));
            (pt(x, 0.0, lane), Some(pt(x, height, lane)))
        } else {
            (inner.entry, inner.exit)
        };
        let mut tile = Tile::new(
            vec![Shape::Frame {
                rect: (0.0, 0.0, width, height),
                title: name,
                title_at,
                fill,
                gradient,
                kind,
                lane,
                line,
            }],
            edges,
            entry,
            exit,
        );
        tile.arrow_in = inner.arrow_in.take();
        tile.absorb(inner);
        Ok(tile)
    }
}

/// What an action's shape adds across its text, and where the text
/// starts in that room: the point, notch, slant or inner lines.
pub(super) fn room(shape: ActionShape) -> (f32, f32) {
    match shape {
        ActionShape::Plain | ActionShape::Task | ActionShape::Object => (0.0, 0.0),
        ActionShape::Input | ActionShape::Output | ActionShape::SendSignal => (SDL_POINT, 0.0),
        ActionShape::AcceptEvent => (SDL_POINT, SDL_POINT),
        ActionShape::Save | ActionShape::Load => (SDL_POINT, SDL_POINT / 2.0),
        ActionShape::Procedure => (2.0 * SDL_LINE, SDL_LINE),
        ActionShape::Continuous => (2.0 * SDL_BRACE, SDL_BRACE),
    }
}

/// How far an SDL point, notch or slant reaches.
pub(super) const SDL_POINT: f32 = 10.0;
/// Where a procedure's inner lines stand in.
pub(super) const SDL_LINE: f32 = 6.0;
/// How far a continuous signal's braces reach.
pub(super) const SDL_BRACE: f32 = 8.0;
