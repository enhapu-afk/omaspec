//! A note's sheet: its corner folded, and the tail that points at the box
//! it is about (`note right of A`), as PlantUML draws one. The tail is
//! part of the sheet's outline, so a look, a sketch and a part take it
//! with the note.

use crate::graph::Rect;
use crate::graph::open::NoteSide as Side;
use crate::svg::n;

/// Between a note and its box: the room its tail runs through.
pub(crate) const GAP: f32 = 16.0;
/// Between two notes beside one box, one under the other.
pub(crate) const APART: f32 = 6.0;
/// Between two notes above or below one box, side by side.
const ACROSS: f32 = 12.0;

/// How wide a tail is where it leaves its note.
const BASE: f32 = 9.0;
/// How far a tail's tip keeps off the corners of the box it points at.
const INSET: f32 = 7.0;
/// The shortest tail drawn: a note that all but touches its box has none.
const SHORTEST: f32 = 4.0;

/// Where the notes of `sizes` (each its width and height) stand on `side`
/// of `rect`, each its top left corner, as PlantUML lays them: beside the
/// box one under the other, above or below it side by side, around the
/// middle of that side and [`GAP`] off it. So each faces the box with no
/// other note between, and its tail meets the box past none. Notes beside
/// a box that are higher than it go no higher than `top`, the top of the
/// highest box beside them: above it lies the head of a container.
pub(crate) fn beside(rect: Rect, side: Side, sizes: &[(f32, f32)], top: f32) -> Vec<(f32, f32)> {
    let count = sizes.len().saturating_sub(1) as f32;
    match side {
        Side::Left | Side::Right => {
            let stack = sizes.iter().map(|size| size.1).sum::<f32>() + APART * count;
            let mut y = (rect.y + (rect.h - stack) / 2.0).max(top.min(rect.y));
            sizes
                .iter()
                .map(|&(w, h)| {
                    let x = match side {
                        Side::Left => rect.x - GAP - w,
                        _ => rect.x + rect.w + GAP,
                    };
                    let at = (x, y);
                    y += h + APART;
                    at
                })
                .collect()
        }
        Side::Top | Side::Bottom => {
            let row = sizes.iter().map(|size| size.0).sum::<f32>() + ACROSS * count;
            let mut x = rect.x + (rect.w - row) / 2.0;
            sizes
                .iter()
                .map(|&(w, h)| {
                    let y = match side {
                        Side::Top => rect.y - GAP - h,
                        _ => rect.y + rect.h + GAP,
                    };
                    let at = (x, y);
                    x += w + ACROSS;
                    at
                })
                .collect()
        }
    }
}

/// How far a note moves along its side to stand off a line, at most, and
/// in what steps.
const SHIFT: f32 = 240.0;
const SHIFT_STEP: f32 = 8.0;

/// The note `note` on `side` of its box where `clear` holds for it: where
/// it stands, else the nearest place along that side, up to [`SHIFT`]
/// away; where none is clear it stays.
pub(crate) fn shifted(note: Rect, side: Side, clear: impl Fn(Rect) -> bool) -> Rect {
    if clear(note) {
        return note;
    }
    let steps = (SHIFT / SHIFT_STEP) as usize;
    (1..=steps)
        .flat_map(|k| [k as f32 * SHIFT_STEP, -(k as f32) * SHIFT_STEP])
        .map(|along| match side {
            Side::Top | Side::Bottom => Rect {
                x: note.x + along,
                ..note
            },
            Side::Left | Side::Right => Rect {
                y: note.y + along,
                ..note
            },
        })
        .find(|&at| clear(at))
        .unwrap_or(note)
}

/// Where the way from `from` to the middle of the ellipse drawn in `rect`
/// meets its outline.
pub(crate) fn onto_ellipse(from: (f32, f32), rect: Rect) -> (f32, f32) {
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    let (a, b) = ((rect.w / 2.0).max(0.5), (rect.h / 2.0).max(0.5));
    let (dx, dy) = (from.0 - cx, from.1 - cy);
    let reach = ((dx / a).powi(2) + (dy / b).powi(2)).sqrt();
    match reach > 1e-6 {
        true => (cx + dx / reach, cy + dy / reach),
        false => (cx, cy),
    }
}

/// `tail` with its tip moved onto the outline of the ellipse drawn in
/// `rect`, along the way it points: a tail aimed at the box around it
/// meets the ellipse where the note faces it.
pub(crate) fn onto_outline(mut tail: Tail, rect: Rect) -> Tail {
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    let (a, b) = ((rect.w / 2.0).max(0.5), (rect.h / 2.0).max(0.5));
    let (x, y) = tail.tip;
    tail.tip = match tail.edge {
        Edge::Top | Edge::Bottom => {
            let t = ((x - cx) / a).clamp(-1.0, 1.0);
            let dy = b * (1.0 - t * t).max(0.0).sqrt();
            (x, if y < cy { cy - dy } else { cy + dy })
        }
        Edge::Left | Edge::Right => {
            let t = ((y - cy) / b).clamp(-1.0, 1.0);
            let dx = a * (1.0 - t * t).max(0.0).sqrt();
            (if x < cx { cx - dx } else { cx + dx }, y)
        }
    };
    tail
}

/// Whether the boxes `a` and `b` overlap.
pub(crate) fn overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// A note's dashed line to its box: from the note, to the box.
pub(crate) type Tie = ((f32, f32), (f32, f32));

/// The dashed line that ties the note `note` to `target` where it has no
/// tail (a line runs between the two, it stands aside): from the point of
/// the note nearest the box's middle to the point of the box nearest the
/// note's. None where the two all but touch: a note is never left without
/// a way to its box.
pub(crate) fn tie<'a>(
    note: Rect,
    target: Rect,
    lines: impl IntoIterator<Item = &'a [(f32, f32)]> + Clone,
    labels: &[Rect],
) -> Option<Tie> {
    let nearest =
        |r: Rect, to: (f32, f32)| (to.0.clamp(r.x, r.x + r.w), to.1.clamp(r.y, r.y + r.h));
    let middle = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let way = (nearest(note, middle(target)), nearest(target, middle(note)));
    let (from, to) = way;
    if (to.0 - from.0).hypot(to.1 - from.1) < SHORTEST {
        return None;
    }
    // Through no words where it can: from a corner of the note to the
    // nearest point of its box, else as it is shortest. A line crossed
    // is less in the way than words.
    let cost = |(a, b): ((f32, f32), (f32, f32))| {
        let words = labels.iter().filter(|label| crosses(a, b, **label)).count();
        let crossed = lines
            .clone()
            .into_iter()
            .filter(|line| line.windows(2).any(|w| segment_cross(a, b, w[0], w[1])))
            .count();
        words * 10 + crossed
    };
    let corners = [
        (note.x, note.y),
        (note.x + note.w, note.y),
        (note.x, note.y + note.h),
        (note.x + note.w, note.y + note.h),
    ];
    let ways = std::iter::once(way).chain(corners.map(|corner| (corner, nearest(target, corner))));
    ways.min_by_key(|&way| cost(way))
}

/// Whether `a`–`b` and `c`–`d` cross inside both.
fn segment_cross(a: (f32, f32), b: (f32, f32), c: (f32, f32), d: (f32, f32)) -> bool {
    let side = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| {
        (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
    };
    let (d1, d2) = (side(c, d, a), side(c, d, b));
    let (d3, d4) = (side(a, b, c), side(a, b, d));
    d1 * d2 < 0.0 && d3 * d4 < 0.0
}

/// The edge of a note its tail leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

/// A note's tail: the edge it leaves, where along that edge its middle
/// lies (a `y` on the left and the right edge, an `x` on the others), half
/// its width there, and its tip on the box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Tail {
    pub edge: Edge,
    pub at: f32,
    pub half: f32,
    pub tip: (f32, f32),
}

/// The tail of the note `note`, its corner folded by `fold`, toward
/// `target`: from the edge that faces the box to the box's side. The tip
/// meets a box with straight sides (`straight`) where the note stands
/// beside it, and any other shape in the middle of its side, where its
/// outline is. No tail where the two overlap or all but touch, or where
/// the note has no room for one.
pub(crate) fn tail(note: Rect, fold: f32, target: Rect, straight: bool) -> Option<Tail> {
    // How far the note stands off the box, to each side.
    let right = note.x - (target.x + target.w);
    let left = target.x - (note.x + note.w);
    let below = note.y - (target.y + target.h);
    let above = target.y - (note.y + note.h);
    let (edge, off) = [
        (Edge::Left, right),
        (Edge::Right, left),
        (Edge::Top, below),
        (Edge::Bottom, above),
    ]
    .into_iter()
    .max_by(|a, b| a.1.total_cmp(&b.1))?;
    if off < SHORTEST {
        return None;
    }
    let across = matches!(edge, Edge::Left | Edge::Right);
    // Along the side of the box, and along the note's edge.
    let (side, span) = match across {
        true => ((target.y, target.h), (note.y, note.h)),
        false => ((target.x, target.w), (note.x, note.w)),
    };
    let middle = span.0 + span.1 / 2.0;
    let along = match straight {
        true => {
            let inset = INSET.min(side.1 / 2.0);
            within(middle, side.0 + inset, side.0 + side.1 - inset)
        }
        false => side.0 + side.1 / 2.0,
    };
    let tip = match edge {
        Edge::Left => (target.x + target.w, along),
        Edge::Right => (target.x, along),
        Edge::Top => (along, target.y + target.h),
        Edge::Bottom => (along, target.y),
    };
    // The fold takes the top of the right edge and the right of the top.
    let (from, to) = match edge {
        Edge::Left | Edge::Bottom => (span.0, span.0 + span.1),
        Edge::Right => (span.0 + fold, span.0 + span.1),
        Edge::Top => (span.0, span.0 + span.1 - fold),
    };
    let half = (BASE / 2.0).min((to - from) / 2.0 - 1.0);
    if half < 1.5 {
        return None;
    }
    Some(Tail {
        edge,
        at: within(along, from + half + 1.0, to - half - 1.0),
        half,
        tip,
    })
}

/// `value` between `low` and `high`; their middle where the two have no
/// room between them: a side as short as its insets (a fork's bar), an
/// edge as short as the tail is wide, whose ends rounding may swap.
fn within(value: f32, low: f32, high: f32) -> f32 {
    if low <= high {
        value.clamp(low, high)
    } else {
        (low + high) / 2.0
    }
}

impl Tail {
    /// How far the tail reaches along the edge it leaves: from where it
    /// leaves to its tip, its half width to either side; across the edge it
    /// is no wider than its tip, which [`Tail::clear`] widens to the note.
    fn along(&self) -> Rect {
        let (from, to) = match self.edge {
            Edge::Left | Edge::Right => (
                (self.tip.0, self.at.min(self.tip.1) - self.half),
                (self.tip.0, self.at.max(self.tip.1) + self.half),
            ),
            Edge::Top | Edge::Bottom => (
                (self.at.min(self.tip.0) - self.half, self.tip.1),
                (self.at.max(self.tip.0) + self.half, self.tip.1),
            ),
        };
        Rect {
            x: from.0,
            y: from.1,
            w: to.0 - from.0,
            h: to.1 - from.1,
        }
    }

    /// Whether the tail of the sheet `note` runs over none of `lines` and
    /// none of the words on them (`labels`): a self-loop beside the box,
    /// a line that passes between the two. A tail that would is left out,
    /// and the note stands beside its box as it did.
    pub(crate) fn clear<'a>(
        &self,
        note: Rect,
        lines: impl IntoIterator<Item = &'a [(f32, f32)]>,
        labels: impl IntoIterator<Item = Rect>,
    ) -> bool {
        // From the note's edge to the tip, the tip's own point left out:
        // a line may end on the box right beside it.
        let mut around = self.along();
        match self.edge {
            Edge::Left => (around.x, around.w) = (self.tip.0 + 1.0, note.x - self.tip.0 - 1.0),
            Edge::Right => {
                (around.x, around.w) = (note.x + note.w, self.tip.0 - 1.0 - note.x - note.w)
            }
            Edge::Top => (around.y, around.h) = (self.tip.1 + 1.0, note.y - self.tip.1 - 1.0),
            Edge::Bottom => {
                (around.y, around.h) = (note.y + note.h, self.tip.1 - 1.0 - note.y - note.h);
            }
        }
        if around.w <= 0.0 || around.h <= 0.0 {
            return true;
        }
        let over = |rect: Rect| {
            rect.x < around.x + around.w
                && around.x < rect.x + rect.w
                && rect.y < around.y + around.h
                && around.y < rect.y + rect.h
        };
        !labels.into_iter().any(over)
            && !lines.into_iter().any(|line| {
                line.windows(2)
                    .any(|pair| crosses(pair[0], pair[1], around))
            })
    }
}

/// Whether the straight line from `a` to `b` runs through `rect` or
/// touches it.
pub(crate) fn crosses(a: (f32, f32), b: (f32, f32), rect: Rect) -> bool {
    // Clipped to the box's slabs, one axis after the other.
    let (mut t0, mut t1) = (0.0_f32, 1.0_f32);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    for (p, q) in [
        (-dx, a.0 - rect.x),
        (dx, rect.x + rect.w - a.0),
        (-dy, a.1 - rect.y),
        (dy, rect.y + rect.h - a.1),
    ] {
        if p.abs() < 1e-6 {
            if q < 0.0 {
                return false;
            }
            continue;
        }
        let r = q / p;
        if p < 0.0 {
            t0 = t0.max(r);
        } else {
            t1 = t1.min(r);
        }
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// The outline of the sheet `note` with its corner folded by `fold`, its
/// tail drawn out of the edge it leaves.
pub(crate) fn outline(note: Rect, fold: f32, tail: Option<&Tail>) -> String {
    let Rect { x, y, w, h } = note;
    let mut path = format!("M{},{}", n(x), n(y));
    let mut to = |point: (f32, f32)| {
        path.push_str(&format!(" L{},{}", n(point.0), n(point.1)));
    };
    // Round the sheet: down its left edge, along its bottom, up its right
    // edge to the fold, and back along its top.
    let out = |edge: Edge| tail.filter(|tail| tail.edge == edge);
    if let Some(tail) = out(Edge::Left) {
        to((x, tail.at - tail.half));
        to(tail.tip);
        to((x, tail.at + tail.half));
    }
    to((x, y + h));
    if let Some(tail) = out(Edge::Bottom) {
        to((tail.at - tail.half, y + h));
        to(tail.tip);
        to((tail.at + tail.half, y + h));
    }
    to((x + w, y + h));
    if let Some(tail) = out(Edge::Right) {
        to((x + w, tail.at + tail.half));
        to(tail.tip);
        to((x + w, tail.at - tail.half));
    }
    to((x + w, y + fold));
    to((x + w - fold, y));
    if let Some(tail) = out(Edge::Top) {
        to((tail.at + tail.half, y));
        to(tail.tip);
        to((tail.at - tail.half, y));
    }
    path.push_str(" Z");
    path
}

/// The folded corner of the sheet `note`: the two lines that close it.
pub(crate) fn corner(note: Rect, fold: f32) -> String {
    let Rect { x, y, w, .. } = note;
    format!(
        "M{},{} L{},{} L{},{}",
        n(x + w - fold),
        n(y),
        n(x + w - fold),
        n(y + fold),
        n(x + w),
        n(y + fold)
    )
}

/// The box around the sheet `note` and its tail's tip: left, top, right,
/// bottom.
pub(crate) fn reach(note: Rect, tail: Option<&Tail>) -> (f32, f32, f32, f32) {
    let (mut x0, mut y0, mut x1, mut y1) = (note.x, note.y, note.x + note.w, note.y + note.h);
    if let Some(tail) = tail {
        x0 = x0.min(tail.tip.0);
        y0 = y0.min(tail.tip.1);
        x1 = x1.max(tail.tip.0);
        y1 = y1.max(tail.tip.1);
    }
    (x0, y0, x1, y1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: Rect = Rect {
        x: 110.0,
        y: 20.0,
        w: 60.0,
        h: 30.0,
    };
    const BOX: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 100.0,
        h: 80.0,
    };

    #[test]
    fn a_tail_runs_from_the_facing_edge_to_the_box() {
        // Right of the box: out of the left edge, level with the note.
        let tail = tail(NOTE, 10.0, BOX, true).unwrap();
        assert_eq!(tail.edge, Edge::Left);
        assert_eq!(tail.tip, (100.0, 35.0));
        assert_eq!(tail.at, 35.0);
        // A shape that is no box is met in the middle of its side.
        let round = super::tail(NOTE, 10.0, BOX, false).unwrap();
        assert_eq!(round.tip, (100.0, 40.0));
        // Under the box, off to its right: the tip keeps off the corner,
        // the tail leaves the top edge left of the fold.
        let under = Rect {
            x: 90.0,
            y: 95.0,
            ..NOTE
        };
        let tail = super::tail(under, 10.0, BOX, true).unwrap();
        assert_eq!(tail.edge, Edge::Top);
        assert_eq!(tail.tip, (93.0, 80.0));
        assert!(tail.at + tail.half <= under.x + under.w - 10.0, "{tail:?}");
        // On the box, or all but touching it: none.
        let on = Rect { x: 50.0, ..NOTE };
        assert_eq!(super::tail(on, 10.0, BOX, true), None);
        let close = Rect { x: 102.0, ..NOTE };
        assert_eq!(super::tail(close, 10.0, BOX, true), None);
    }

    /// Found in review (2026-11-30): a bar eight units thin, a sheet one
    /// thin letter wide, at any place: the ends a tail lies between meet,
    /// and rounding swapped them, which `f32::clamp` takes for a bug.
    #[test]
    fn a_thin_box_and_a_thin_note_have_their_tails() {
        for step in 0..2000 {
            let off = step as f32 * 0.37 + 509.09598;
            // Beside a fork's bar.
            let bar = Rect {
                x: 0.0,
                y: off,
                w: 120.0,
                h: 8.0,
            };
            let note = Rect {
                x: 140.0,
                y: off - 11.0,
                w: 60.0,
                h: 30.0,
            };
            let tail = tail(note, 10.0, bar, true).unwrap();
            assert!(
                tail.tip.1 >= bar.y && tail.tip.1 <= bar.y + bar.h,
                "{tail:?}"
            );
            // Under a state, a sheet too narrow for more than its fold.
            let state = Rect {
                x: off,
                y: 0.0,
                w: 50.0,
                h: 30.0,
            };
            for w in [10.0, 10.9, 11.0, 12.5, 18.0, 21.0] {
                let thin = Rect {
                    x: off + 25.0 - w / 2.0,
                    y: 50.0,
                    w,
                    h: 20.0,
                };
                if let Some(tail) = super::tail(thin, 10.0_f32.min(w / 2.0), state, true) {
                    assert!(
                        tail.at >= thin.x && tail.at <= thin.x + thin.w && tail.half >= 1.5,
                        "{w}: {tail:?}"
                    );
                }
            }
        }
    }

    /// The two diagrams that review found to panic: a note beside a
    /// fork's bar, a note of one thin letter under a state.
    #[test]
    fn a_note_beside_a_bar_and_a_note_of_one_letter_draw() {
        drawn(
            "title Orders\nIdle : entry / start()\nIdle : do / work()\nChecking : entry / start()\nChecking : do / work()\nPacking : entry / start()\nPacking : do / work()\nWaiting : entry / start()\nWaiting : do / work()\nstate bar <<fork>>\n[*] --> Idle : next\nIdle --> Checking : next\nChecking --> Packing : next\nPacking --> Waiting : next\nWaiting --> bar\nbar --> Left\nbar --> Right\nnote right of bar : both at once",
        );
        drawn("[*] --> S\nnote bottom of S : .");
        for side in ["left", "right", "top", "bottom"] {
            drawn(&format!(
                "state bar <<fork>>\n[*] --> bar\nbar --> A\nbar --> B\nnote {side} of bar : x\nnote {side} of A : ."
            ));
        }
    }

    #[test]
    fn the_outline_takes_the_tail_on_its_way_round() {
        let plain = outline(NOTE, 10.0, None);
        assert_eq!(plain, "M110,20 L110,50 L170,50 L170,30 L160,20 Z");
        let tail = tail(NOTE, 10.0, BOX, true).unwrap();
        let with = outline(NOTE, 10.0, Some(&tail));
        assert_eq!(
            with,
            "M110,20 L110,30.5 L100,35 L110,39.5 L110,50 L170,50 L170,30 L160,20 Z"
        );
        assert_eq!(reach(NOTE, Some(&tail)), (100.0, 20.0, 170.0, 50.0));
        assert_eq!(corner(NOTE, 10.0), "M160,20 L160,30 L170,30");
    }

    /// The outlines of the notes with a tail in `svg`: a sheet's five
    /// corners and its tail's three, each a pair of numbers.
    fn tailed(svg: &str) -> Vec<Vec<(f32, f32)>> {
        svg.split(" d=\"M")
            .skip(1)
            .filter_map(|rest| rest.split_once('"'))
            .filter_map(|(d, _)| d.strip_suffix(" Z"))
            .map(|d| {
                d.split(" L")
                    .filter_map(|point| point.split_once(','))
                    .filter_map(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)))
                    .collect::<Vec<(f32, f32)>>()
            })
            .filter(|points| points.len() == 8)
            .collect()
    }

    fn drawn(body: &str) -> String {
        crate::render(&format!("@startuml\n{body}\n@enduml\n")).unwrap()
    }

    #[test]
    fn a_note_points_at_its_box_in_a_structure_diagram() {
        let svg = drawn(
            "class A\nclass B\nA --> B\nnote right of A : r\nnote left of A : l\nnote top of A : t\nnote bottom of B : b",
        );
        assert_eq!(tailed(&svg).len(), 4, "{svg}");
        // Beside its box a note stands around the box's middle: its tail
        // runs level, out of the middle of its edge.
        let svg = drawn("class A {\n  a\n  b\n  c\n  d\n}\nnote right of A : r");
        let sheets = tailed(&svg);
        let [sheet] = sheets.as_slice() else {
            panic!("one note with a tail: {svg}");
        };
        let (top, bottom) = (sheet[0].1, sheet[4].1);
        let tip = sheet[2];
        assert!((tip.1 - (top + bottom) / 2.0).abs() < 0.6, "{sheet:?}");
        assert!(tip.0 < sheet[0].0 - 8.0, "{sheet:?}");
        // A use case, an actor and a circle are pointed at too.
        let svg = drawn(
            "(Use)\n:Act:\n() I\nnote right of (Use) : a\nnote right of :Act: : b\nnote right of I : c",
        );
        assert_eq!(tailed(&svg).len(), 3, "{svg}");
        // A note on a member has its dashed line, a note of its own its
        // lines: no tail.
        let svg = drawn(
            "class A {\n  +x\n}\nnote right of A::x\n  on a member\nend note\nnote \"alone\" as N\nA .. N",
        );
        assert!(tailed(&svg).is_empty(), "{svg}");
    }

    #[test]
    fn a_note_points_at_its_state() {
        let svg = drawn("[*] --> S\nS --> T\nnote right of S : r\nnote left of T : l");
        assert_eq!(tailed(&svg).len(), 2, "{svg}");
        // Past a self-loop the tail would run over the loop: none.
        let svg = drawn("[*] --> S\nS --> S : loop\nnote right of S : here");
        assert!(tailed(&svg).is_empty(), "{svg}");
    }

    /// The tip of a sheet's tail: the one point of its outline outside the
    /// box around the others.
    fn tip(sheet: &[(f32, f32)]) -> (f32, f32) {
        let outside = |at: usize| {
            let others = sheet
                .iter()
                .enumerate()
                .filter(|&(i, _)| i != at)
                .map(|(_, p)| *p);
            let (lo, hi) = others.fold(
                (
                    (f32::INFINITY, f32::INFINITY),
                    (f32::NEG_INFINITY, f32::NEG_INFINITY),
                ),
                |(lo, hi), p| {
                    (
                        (lo.0.min(p.0), lo.1.min(p.1)),
                        (hi.0.max(p.0), hi.1.max(p.1)),
                    )
                },
            );
            let p = sheet[at];
            p.0 < lo.0 - 0.5 || p.0 > hi.0 + 0.5 || p.1 < lo.1 - 0.5 || p.1 > hi.1 + 0.5
        };
        let at = (0..sheet.len()).find(|&at| outside(at)).expect("a tail");
        sheet[at]
    }

    /// The numbers of the attribute `name` in the first element after
    /// `marker`.
    fn numbers_after(svg: &str, marker: &str, name: &str) -> Vec<f32> {
        let rest = &svg[svg
            .find(marker)
            .unwrap_or_else(|| panic!("{marker}: {svg}"))..];
        let value = rest.split(&format!("{name}=\"")).nth(1).unwrap();
        let value = &value[..value.find('"').unwrap()];
        value
            .split([' ', ','])
            .filter_map(|v| v.parse().ok())
            .collect()
    }

    #[test]
    fn notes_on_one_side_stand_apart_each_facing_its_box() {
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 40.0,
        };
        // Above a box side by side around its middle, GAP off it.
        let spots = beside(rect, Side::Top, &[(60.0, 20.0), (40.0, 20.0)], 0.0);
        assert_eq!(spots, [(-6.0, -36.0), (66.0, -36.0)]);
        let spots = beside(rect, Side::Bottom, &[(60.0, 20.0), (40.0, 20.0)], 0.0);
        assert_eq!(spots, [(-6.0, 56.0), (66.0, 56.0)]);
        // Beside it one under the other around its middle.
        let spots = beside(rect, Side::Right, &[(30.0, 10.0), (30.0, 10.0)], 0.0);
        assert_eq!(spots, [(116.0, 7.0), (116.0, 23.0)]);
        // Higher than the box: no higher than the highest box beside it.
        let spots = beside(rect, Side::Left, &[(30.0, 100.0)], 0.0);
        assert_eq!(spots, [(-46.0, 0.0)]);
        let spots = beside(rect, Side::Left, &[(30.0, 100.0)], -50.0);
        assert_eq!(spots, [(-46.0, -30.0)]);
    }

    #[test]
    fn notes_over_and_under_a_box_have_each_their_tail() {
        for body in [
            "class Order\nnote top of Order : one\nnote top of Order : two\nnote bottom of Order : three\nnote bottom of Order : four",
            "[*] --> S\nS --> T\nnote top of S : one\nnote top of S : two\nnote bottom of T : three\nnote bottom of T : four",
            "left to right direction\n[A] --> [B]\nnote top of A : one\nnote top of A : two\nnote bottom of B : three\nnote bottom of B : four",
        ] {
            let svg = drawn(body);
            let sheets = tailed(&svg);
            assert_eq!(sheets.len(), 4, "{body}: {svg}");
            // No tail runs through another note on its way to the box.
            let boxes: Vec<Rect> = sheets
                .iter()
                .map(|sheet| {
                    let at = tip(sheet);
                    let rest = sheet.iter().filter(|p| **p != at);
                    let (lo, hi) = rest.fold(
                        (
                            (f32::INFINITY, f32::INFINITY),
                            (f32::NEG_INFINITY, f32::NEG_INFINITY),
                        ),
                        |(lo, hi), p| {
                            (
                                (lo.0.min(p.0), lo.1.min(p.1)),
                                (hi.0.max(p.0), hi.1.max(p.1)),
                            )
                        },
                    );
                    Rect {
                        x: lo.0,
                        y: lo.1,
                        w: hi.0 - lo.0,
                        h: hi.1 - lo.1,
                    }
                })
                .collect();
            for (i, sheet) in sheets.iter().enumerate() {
                let at = tip(sheet);
                let own = boxes[i];
                let middle = (own.x + own.w / 2.0, own.y + own.h / 2.0);
                for (j, other) in boxes.iter().enumerate().filter(|&(j, _)| j != i) {
                    assert!(
                        !crosses(middle, at, *other),
                        "{body}: tail {i} through note {j}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_hidden_line_keeps_no_tail_away() {
        for body in [
            "class A\nclass B\nA -[hidden]--> B\nnote bottom of A : under A",
            "component A\ncomponent B\ncomponent C\nA -[hidden]down-> B\nB -[hidden]down-> C\nnote bottom of A\n  under A\nend note",
        ] {
            let svg = drawn(body);
            assert_eq!(tailed(&svg).len(), 1, "{body}: {svg}");
        }
    }

    #[test]
    fn a_note_over_the_top_box_stays_under_the_title() {
        for body in [
            "title A title\nstate S\nS --> T\nnote top of S : over",
            "title A title\nclass S\nnote top of S : over",
        ] {
            let svg = drawn(body);
            let sheets = tailed(&svg);
            let [sheet] = sheets.as_slice() else {
                panic!("one note with a tail: {svg}");
            };
            let top = sheet.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
            let baseline = baseline_of(&svg, ">A title<");
            assert!(
                top > baseline,
                "{body}: the note at {top}, the title at {baseline}"
            );
        }
    }

    #[test]
    fn a_tail_meets_a_choice_an_actor_and_a_package_where_they_are_drawn() {
        // A choice's diamond, not the room it takes.
        let svg = drawn("state c <<choice>>\n[*] --> c\nc --> A\nnote right of c : r");
        let sheets = tailed(&svg);
        let [sheet] = sheets.as_slice() else {
            panic!("one note with a tail: {svg}");
        };
        let diamond = numbers_after(&svg, "class=\"choice-c\"", "points");
        let (cx, cy) = (diamond[0], diamond[3]);
        let at = tip(sheet);
        assert!(
            ((at.0 - cx).abs() + (at.1 - cy).abs() - 12.0).abs() < 0.6,
            "{at:?} {diamond:?}"
        );
        // An actor's arms beside it, below it the name under the figure.
        let svg =
            drawn(":Someone with a long name: as A\nnote right of A : r\nnote bottom of A : b");
        let sheets = tailed(&svg);
        assert_eq!(sheets.len(), 2, "{svg}");
        let middle = numbers_after(&svg, "class=\"actor-A\"", "cx")[0];
        let name = baseline_of(&svg, ">Someone with a long name<");
        let tips: Vec<(f32, f32)> = sheets.iter().map(|sheet| tip(sheet)).collect();
        let right = tips.iter().find(|t| t.0 > middle).unwrap();
        assert!(
            (right.0 - (middle + 11.0)).abs() < 0.6,
            "{tips:?} at the arms of {middle}"
        );
        let under = tips.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        assert!(under.1 > name, "{tips:?} below the name at {name}");
        // A folder's body beside its narrow tab, not the air over it.
        // Square, so its outline is a polygon to read.
        let svg =
            drawn("skinparam roundCorner 0\nfolder F {\n  [C]\n}\nnote top of F : over the folder");
        let sheets = tailed(&svg);
        let [sheet] = sheets.as_slice() else {
            panic!("one note with a tail: {svg}");
        };
        // From the tab's right foot, round: its foot is the body's top.
        let outline = numbers_after(&svg, "class=\"folder-F\"", "points");
        let (tab, body) = (outline[0], outline[1]);
        let at = tip(sheet);
        assert!(
            (at.1 - body).abs() < 0.6 && at.0 > tab,
            "{at:?} {outline:?}"
        );
    }

    /// The baseline of the words just before `marker`.
    fn baseline_of(svg: &str, marker: &str) -> f32 {
        let at = svg
            .find(marker)
            .unwrap_or_else(|| panic!("{marker}: {svg}"));
        svg[..at]
            .rsplit(" y=\"")
            .next()
            .and_then(|v| v.split('"').next())
            .and_then(|v| v.parse().ok())
            .unwrap()
    }

    #[test]
    fn a_note_without_a_tail_is_tied_to_its_box() {
        // Shifted off the lines under a choice, a line between: its dashed
        // line, to the diamond.
        let svg = drawn(
            "state c <<choice>>\n[*] --> A\nA --> c\nc --> B : yes\nc --> Wide : no\nstate \"A wide state far to the right\" as Wide\nnote bottom of c : decides",
        );
        assert!(tailed(&svg).is_empty(), "{svg}");
        let part = &svg[svg.find("class=\"note-choice-c-bottom-1\"").unwrap()..];
        let part = &part[..part.find("</g>").unwrap()];
        assert!(part.contains("stroke-dasharray"), "{part}");
    }

    #[test]
    fn a_tail_keeps_off_lines_and_their_words() {
        let tail = tail(NOTE, 10.0, BOX, true).unwrap();
        let none: [&[(f32, f32)]; 0] = [];
        assert!(tail.clear(NOTE, none, []));
        // A line down between the note and its box, and words there.
        let between: &[(f32, f32)] = &[(105.0, 0.0), (105.0, 80.0)];
        assert!(!tail.clear(NOTE, [between], []));
        let words = Rect {
            x: 102.0,
            y: 30.0,
            w: 6.0,
            h: 10.0,
        };
        assert!(!tail.clear(NOTE, none, [words]));
        // A line that ends on the box beside the tip, and one past the
        // note, are none of its business.
        let beside: &[(f32, f32)] = &[(100.0, 35.0), (100.0, 0.0)];
        let past: &[(f32, f32)] = &[(180.0, 0.0), (180.0, 80.0)];
        assert!(tail.clear(NOTE, [beside, past], []));
    }
}
