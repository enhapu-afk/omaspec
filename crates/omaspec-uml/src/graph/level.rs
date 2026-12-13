//! Same-rank (level) lines, their horizontal lanes and label clearance.

use super::*;

/// The room the lanes of lines within a rank take, which pass boxes
/// between their two: above a frame's first rank, under its name and the
/// lines that pass it, and below its last, and in the gaps between ranks
/// (after the rank of the same index).
pub(super) struct Lanes {
    pub(super) above: Vec<f32>,
    pub(super) below: Vec<f32>,
    pub(super) gaps: Vec<f32>,
}

pub(super) type LaneFrames<'a> = (
    &'a [Option<usize>],
    &'a [Frame],
    &'a [nest::Span],
    Option<&'a nest::Tree>,
);

impl Lanes {
    /// A note along the flow of a box in a frame's first or last rank lies
    /// inside the frame: the frame keeps its room there, as the lanes'.
    pub(super) fn keep_notes(
        &mut self,
        (nodes, slots, rows): (&[Node], &[Slot], &[Vec<usize>]),
        (within, spans): (&[Option<usize>], &[nest::Span]),
    ) {
        let frames = spans.len();
        self.above.resize(frames.max(self.above.len()), 0.0);
        self.below.resize(frames.max(self.below.len()), 0.0);
        for (frame, span) in spans.iter().enumerate() {
            let Some((first, last)) = *span else {
                continue;
            };
            let room = |rank: usize, pick: fn(&Node) -> f32| {
                rows.get(rank)
                    .into_iter()
                    .flatten()
                    .filter_map(|&slot| slots[slot].real)
                    .filter(|&node| within.get(node).copied().flatten() == Some(frame))
                    .filter_map(|node| nodes.get(node))
                    .map(pick)
                    .fold(0.0, f32::max)
            };
            self.above[frame] = self.above[frame].max(room(first, |node| node.ahead));
            self.below[frame] = self.below[frame].max(room(last, |node| node.behind));
        }
    }

    pub(super) fn of(
        level: &[Option<Level>],
        written: &[Edge],
        (rank, rows, slots): (&[usize], &[Vec<usize>], &[Slot]),
        (within, frames, spans, tree): LaneFrames<'_>,
        direction: Direction,
    ) -> Lanes {
        let mut lanes = Lanes {
            above: vec![0.0; frames.len()],
            below: vec![0.0; frames.len()],
            gaps: vec![0.0; rows.len().saturating_sub(1)],
        };
        for (index, edge) in written.iter().enumerate() {
            let same = |at: usize| level[at].is_some() && same_pair(&written[at], edge);
            // Once for the two: at their first line within the rank.
            if !same(index) || (0..index).any(same) {
                continue;
            }
            let Some(&r) = rank.get(edge.from) else {
                continue;
            };
            let Some(row) = rows.get(r) else { continue };
            let at = |node: usize| row.iter().position(|&slot| slots[slot].real == Some(node));
            let (Some(i), Some(j)) = (at(edge.from), at(edge.to)) else {
                continue;
            };
            let (i, j) = (i.min(j), i.max(j));
            if !row[i + 1..j].iter().any(|&slot| slots[slot].real.is_some()) {
                continue;
            }
            // As `level_route` lays them: in turns over and under, each
            // lane a label and room further out.
            let count = (0..written.len()).filter(|&at| same(at)).count();
            let widest = (0..written.len())
                .filter(|&at| same(at))
                .map(|at| match direction {
                    Direction::Down => written[at].label_height,
                    Direction::Right => written[at].label_width,
                })
                .fold(0.0, f32::max);
            let reach = widest + LEVEL_LABEL;
            let step = (reach + LEVEL_LABEL).max(LEVEL_STEP);
            let need = |lanes: usize| match lanes {
                0 => 0.0,
                _ => LEVEL_OVER + (lanes - 1) as f32 * step + reach,
            };
            let (over, under) = (need(count.div_ceil(2)), need(count / 2));
            let frame = if within.get(edge.from) == within.get(edge.to) {
                within.get(edge.from).copied().flatten()
            } else {
                tree.and_then(|t| nest::common_frame(t, edge.from, edge.to))
            };
            let span = frame.and_then(|f| Some((f, spans.get(f).copied().flatten()?)));
            match span {
                Some((f, (first, _))) if first == r => {
                    lanes.above[f] = lanes.above[f].max(over);
                }
                _ if r > 0 && over > 0.0 => {
                    lanes.gaps[r - 1] = lanes.gaps[r - 1].max(over + LEVEL_OVER);
                }
                _ => {}
            }
            match span {
                Some((f, (_, last))) if last == r => {
                    lanes.below[f] = lanes.below[f].max(under);
                }
                _ if r < lanes.gaps.len() && under > 0.0 => {
                    lanes.gaps[r] = lanes.gaps[r].max(under + LEVEL_OVER);
                }
                _ => {}
            }
        }
        lanes
    }
}

/// The room between two lines within a rank that join the same two
/// boxes: [`LEVEL_STEP`], or where they have words, those words' room.
pub(super) fn level_step(words: f32) -> f32 {
    match words > 0.0 {
        true => LEVEL_STEP.max(words + LEVEL_WORDS_AIR),
        false => LEVEL_STEP,
    }
}

/// `nodes`, each grown along the flow where the lines within a rank to
/// one other box need more of its side than it has: each its step apart
/// ([`level_step`]), the corners kept, a short side's missing part too.
/// Not where one end is a figure that lines meet in the middle of a side
/// (a circle, a diamond, an actor): they meet it there, all of them, and
/// neither end grows, so none ends in the air beside it.
pub(super) fn level_room(nodes: &[Node], edges: &[Edge], direction: Direction) -> Vec<Node> {
    let mut grown = nodes.to_vec();
    let n = nodes.len();
    let level: Vec<&Edge> = edges
        .iter()
        .filter(|e| e.level.is_some() && !e.hidden && e.from < n && e.to < n && e.from != e.to)
        .collect();
    for edge in &level {
        let pair: Vec<&&Edge> = level
            .iter()
            .filter(|other| same_pair(other, edge))
            .collect();
        let spread = |at: usize| nodes[at].flat || nodes[at].shares;
        if pair.len() < 2 || !spread(edge.from) || !spread(edge.to) {
            continue;
        }
        let words = pair
            .iter()
            .map(|e| match direction {
                Direction::Down => e.label_height,
                Direction::Right => e.label_width,
            })
            .fold(0.0, f32::max);
        let need = (pair.len() as f32 - 1.0) * level_step(words) + 2.0 * LEVEL_CORNER;
        for at in [edge.from, edge.to] {
            let node = &mut grown[at];
            let lacks = node
                .short
                .filter(|short| matches!(short.side, Face::Before | Face::After))
                .map_or(0.0, |short| short.start + short.end);
            match direction {
                Direction::Down => node.height = node.height.max(need + lacks),
                Direction::Right => node.width = node.width.max(need + lacks),
            }
        }
    }
    grown
}

/// Whether two lines join the same two boxes, either way.
pub(super) fn same_pair(a: &Edge, b: &Edge) -> bool {
    (a.from, a.to) == (b.from, b.to) || (a.from, a.to) == (b.to, b.from)
}

/// A line within a rank as the layout keeps it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Level {
    /// Its second box stands after its first across the flow.
    pub(super) after: bool,
    /// Its hold is kept: the room it asked for is there.
    pub(super) kept: bool,
    /// How far apart the two boxes stand for it, across the flow.
    pub(super) span: f32,
}

/// A line within a rank, between the boxes `a` and `b`: straight between
/// the sides that face each other, where the two overlap along the flow;
/// the `nth` of `count` lines between the two, side by side. Its label
/// lies in the room its second box keeps for it, on the side of the line
/// the writer chose, else over it (after it where the flow runs to the
/// right); every second line of several takes the other side. Boxes
/// that do not overlap are joined by one step between them. Where one
/// of `others` stands between the two, the line leaves and arrives
/// before the boxes along the flow and runs over them, its label over
/// that run, or after them and under, in turns, each line of a side in a
/// lane of its own, as wide as the `widest` label along the flow;
/// within `bound`, the frame both stand in and the height of its name,
/// a line takes the side it fits on.
#[allow(clippy::too_many_arguments)]
pub(super) fn level_route(
    [(a, a_short), (b, b_short)]: [(Rect, Option<Short>); 2],
    others: &[Rect],
    bound: Option<(Rect, f32)>,
    cross_middle: Option<f32>,
    edge: &Edge,
    line: &Level,
    (nth, count, widest): (usize, usize, f32),
    direction: Direction,
) -> Route {
    // Turned so the flow runs down: across is x, along is y.
    let turn = |r: Rect| match direction {
        Direction::Down => r,
        Direction::Right => Rect {
            x: r.y,
            y: r.x,
            w: r.h,
            h: r.w,
        },
    };
    let back = |(x, y): (f32, f32)| match direction {
        Direction::Down => (x, y),
        Direction::Right => (y, x),
    };
    let (a, b) = (turn(a), turn(b));
    let (start, end) = if a.x <= b.x {
        (a.right(), b.x)
    } else {
        (a.x, b.right())
    };
    // Each meets the other's side where its outline is.
    let (a_face, b_face) = match a.x <= b.x {
        true => (Face::After, Face::Before),
        false => (Face::Before, Face::After),
    };
    let a_side = Short::span(a_short, a_face, (a.y, a.bottom()));
    let b_side = Short::span(b_short, b_face, (b.y, b.bottom()));
    let (top, bottom) = (a_side.0.max(b_side.0), a_side.1.min(b_side.1));
    // Where a short side leaves too little of the two sides facing each
    // other, the line would meet both near a corner: it steps between
    // their middles instead.
    let cut = a_side != (a.y, a.bottom()) || b_side != (b.y, b.bottom());
    // Lines between the same two boxes lie their step apart, closer
    // where the room between the corners is short, evenly; straight while
    // a head, or their words, fit between them.
    let step = level_step(widest);
    let nth_off = nth as f32 - (count as f32 - 1.0) / 2.0;
    let apart = |length: f32| match count > 1 {
        true => step.min((length - 2.0 * LEVEL_CORNER).max(0.0) / (count as f32 - 1.0)),
        false => 0.0,
    };
    let least = match widest > 0.0 {
        true => widest + 2.0,
        false => LEVEL_STEP / 2.0,
    };
    let straight = top < bottom
        && (!cut || bottom - top >= 2.0 * LEVEL_CORNER)
        && (count < 2 || apart(bottom - top) >= least);
    let (points, at) = if straight {
        let y = (top + bottom) / 2.0 + nth_off * apart(bottom - top);
        (vec![(start, y), (end, y)], y)
    } else {
        // Apart on either side, and where they cross between, turning so
        // that none crosses another: the one below later where they rise;
        // a run before the head is kept for it.
        let place = |(low, high): (f32, f32)| (low + high) / 2.0 + nth_off * apart(high - low);
        let (ay, by) = (place(a_side), place(b_side));
        let room = ((end - start).abs() / 2.0 - LEVEL_CORNER - LEVEL_HEAD).max(0.0);
        let turn = match count > 1 {
            true => nth_off * LEVEL_STEP.min(2.0 * room / (count as f32 - 1.0)),
            false => 0.0,
        };
        let turn = if ay > by { turn } else { -turn } * (end - start).signum();
        let mid = (start + end) / 2.0 + turn;
        (
            vec![(start, ay), (mid, ay), (mid, by), (end, by)],
            ay.min(by),
        )
    };
    // The middle of the room before the second box; where the hold is
    // not kept that room is not there, and the box may stand on the
    // other side: the middle of the line itself.
    let middle = cross_middle.unwrap_or(match (line.kept, line.after) {
        (false, _) => (start + end) / 2.0,
        (true, true) => b.x - line.span / 2.0,
        (true, false) => b.right() + line.span / 2.0,
    });
    let (across, along) = match direction {
        Direction::Down => (edge.label_width, edge.label_height),
        Direction::Right => (edge.label_height, edge.label_width),
    };
    let (low, high) = (start.min(end), start.max(end));
    // The band all the lines between the two take, straight: a box in it
    // is passed by all of them, so all take the lanes.
    let (band_low, band_high) = match straight {
        true => {
            let half = (count as f32 - 1.0) / 2.0 * apart(bottom - top);
            let middle = (top + bottom) / 2.0;
            (middle - half, middle + half)
        }
        false => (at, at),
    };
    let passed: Vec<Rect> = others
        .iter()
        .map(|&other| turn(other))
        .filter(|o| {
            o.x < high && o.right() > low && o.y < band_high + 1.0 && o.bottom() > band_low - 1.0
        })
        .collect();
    if !passed.is_empty() {
        // The lines between the same two take turns over the boxes and
        // under them, each lane further out than the one before on its
        // side by a label and room; a side where a line and its label
        // would leave the frame both stand in (or run over its name) is
        // left to the other.
        let reach = widest.max(along) + LEVEL_LABEL;
        let step = (reach + LEVEL_LABEL).max(LEVEL_STEP);
        let over = passed.iter().map(|o| o.y).fold(a.y.min(b.y), f32::min) - LEVEL_OVER;
        let under = passed
            .iter()
            .map(|o| o.bottom())
            .fold(a.bottom().max(b.bottom()), f32::max)
            + LEVEL_OVER;
        let bound = bound.map(|(frame, name)| {
            let name = if direction == Direction::Down {
                name
            } else {
                0.0
            };
            (turn(frame), name)
        });
        // How far a lane and its label reach past what is above or below
        // the two, or past the frame: next to nothing where it fits, as
        // the room kept for it is just as large (`Lanes`).
        let (low_x, high_x) = (a.x.min(b.x), a.right().max(b.right()));
        let ahead: Vec<Rect> = others
            .iter()
            .map(|&other| turn(other))
            .filter(|o| o.x < high_x && o.right() > low_x)
            .collect();
        let past = |below: bool, lane: usize| {
            let out = lane as f32 * step + reach;
            match below {
                true => {
                    let reached = under + out;
                    let next = ahead
                        .iter()
                        .map(|o| o.y)
                        .filter(|&y| y >= under - LEVEL_OVER)
                        .chain(bound.map(|(frame, _)| frame.bottom()))
                        .fold(f32::INFINITY, f32::min);
                    (reached - next).max(0.0)
                }
                false => {
                    let reached = over - out;
                    let next = ahead
                        .iter()
                        .map(|o| o.bottom())
                        .filter(|&y| y <= over + LEVEL_OVER)
                        .chain(bound.map(|(frame, name)| frame.y + name))
                        .fold(f32::NEG_INFINITY, f32::max);
                    (next - reached).max(0.0)
                }
            }
        };
        let mut lanes = [0usize; 2];
        let mut mine = (false, 0);
        for k in 0..count.max(nth + 1) {
            // Its turn's side where it fits, else the other; where neither
            // does, the one it reaches past the least.
            let wanted = k % 2 == 1;
            let lane = |below: bool| lanes[usize::from(below)];
            let below = [wanted, !wanted]
                .into_iter()
                .find(|&below| past(below, lane(below)) < 0.5)
                .unwrap_or_else(|| {
                    match past(!wanted, lane(!wanted)) < past(wanted, lane(wanted)) {
                        true => !wanted,
                        false => wanted,
                    }
                });
            if k == nth {
                mine = (below, lanes[usize::from(below)]);
            }
            lanes[usize::from(below)] += 1;
        }
        let (below, lane) = mine;
        // The lanes of a side nest: an outer one leaves its box further
        // from the side that faces the other, a head and room apart, off
        // the middle, where the lines along the flow mostly leave, as far
        // as the box reaches.
        let inset = |r: Rect| {
            let first = (r.w / 4.0).min(LEVEL_END);
            let middle = r.w / 2.0;
            let mut at = first;
            for _ in 0..lane {
                at += LEVEL_NEST;
                if (at - middle).abs() < LEVEL_CORNER {
                    at = middle + LEVEL_CORNER;
                }
            }
            at.min((r.w - LEVEL_CORNER).max(first))
        };
        let (leave, arrive) = if a.x <= b.x {
            (a.right() - inset(a), b.x + inset(b))
        } else {
            (a.x + inset(a), b.right() - inset(b))
        };
        let out = lane as f32 * step;
        let (from, to, run) = match below {
            true => (a.bottom(), b.bottom(), under + out),
            false => (a.y, b.y, over - out),
        };
        let label_above = edge.label_before.unwrap_or(!below);
        let words = if label_above {
            run - along - LEVEL_LABEL
        } else {
            run + LEVEL_LABEL
        };
        let points = [(leave, from), (leave, run), (arrive, run), (arrive, to)];
        let label = ((leave + arrive - across) / 2.0, words);
        return Route {
            points: points.into_iter().map(back).collect(),
            label_at: back(label),
            label_width: edge.label_width,
            label_height: edge.label_height,
        };
    }
    // Two lines between the same boxes have their words outside, one
    // over, one under; more have them all on one side, one in each gap.
    // A side chosen by hand stands as asked.
    let before = edge
        .label_before
        .unwrap_or((direction == Direction::Down) != (count <= 2 && nth % 2 == 1));
    let beside = if before {
        at - along - LEVEL_LABEL
    } else {
        at + LEVEL_LABEL
    };
    Route {
        points: points.into_iter().map(back).collect(),
        label_at: back((middle - across / 2.0, beside)),
        label_width: edge.label_width,
        label_height: edge.label_height,
    }
}
