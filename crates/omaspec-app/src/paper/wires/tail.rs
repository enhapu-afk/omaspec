//! The end of a line inside a container that folds or unfolds
//! ([0024](../../../../../docs/adr/0024-focus-and-collapse.md)). A line
//! into a box the container holds ends on the container once that is
//! folded. Drawn as one stroke from the one route to the other, its end
//! would cross the closing box to where the box inside stood, over
//! nothing by then. So the line is cut where it enters the container:
//! what lies outside travels to the line that ends on the folded box,
//! and ends on the container's rim all the way; what lies inside goes
//! with the boxes inside, tucked as they are, and its mark with it,
//! while the mark on the rim comes. The other way round as a container
//! unfolds.

use iced::widget::canvas::{Frame, Stroke};
use iced::{Color, Point, Rectangle, Size};
use omaspec_uml::map::{Head, Wire};

use super::super::morph::Move;
use super::super::raster::Raster;
use super::{Line, Mark, Shape, Sheets};

/// The stretch of a line inside a container that folds or unfolds.
#[derive(Clone, Debug)]
pub struct Tail {
    /// Its route in its picture's units, from where the line enters the
    /// container to its end inside.
    points: Vec<(f32, f32)>,
    /// It is the picture before that has it: the container folds.
    old: bool,
    /// It is the line's first end, not its last.
    first: bool,
    /// The container, before and after.
    container: (Rectangle, Rectangle),
    /// The marks at its end inside.
    heads: Vec<Head>,
    /// The marks of the other picture's line at its end on the
    /// container's rim, and that end.
    rim: Vec<Head>,
    rim_end: (f32, f32),
}

/// How many points a tail is drawn with.
const SAMPLES: usize = 16;

/// Where a route is cut: the point, and the one of its points the cut
/// comes after. None for a route left whole.
type Cut = Option<(usize, (f32, f32))>;

/// `line`, which travels from `old` to `new`, with the stretches of it
/// inside a container of `moves` that folds or unfolds cut off as tails
/// ([`Line::tails`]). `sheets` are the sheets of the two pictures, whose
/// parts say where a container's own line runs; for a container without
/// one, its rectangle does.
pub fn cut(
    mut line: Line,
    old: &Wire,
    new: &Wire,
    moves: &[Move],
    sheets: (&Raster, &Raster),
) -> Line {
    // Where each picture's route is cut, at its first end and its last:
    // the point, and the one of its points the cut comes after.
    let mut cuts: [[Cut; 2]; 2] = Default::default();
    // The marks left to each picture's line.
    let mut heads = [old.heads.clone(), new.heads.clone()];
    for (end, first) in [true, false].into_iter().enumerate() {
        let rect = |wire: &Wire| rect_of(if first { wire.from.rect } else { wire.to.rect });
        let (was, is) = (rect(old), rect(new));
        // The container the end was in and now is, or is in and was.
        let found = moves
            .iter()
            .filter(|step| step.reshapes())
            .find_map(|step| {
                if super::holds(step.from, was) && same(step.to, is) {
                    Some((step, 0))
                } else if super::holds(step.to, is) && same(step.from, was) {
                    Some((step, 1))
                } else {
                    None
                }
            });
        let Some((step, side)) = found else {
            continue;
        };
        let (inner, outer) = if side == 0 { (old, new) } else { (new, old) };
        let (around, sheet) = match side {
            0 => (step.from, sheets.0),
            _ => (step.to, sheets.1),
        };
        // Walked from its end outside, where it enters the container.
        let mut route = inner.points.clone();
        if first {
            route.reverse();
        }
        let entered = sheet
            .crossing(&step.parts[side], &route)
            .or_else(|| enters(around, &route));
        let Some((after, at)) = entered else {
            continue;
        };
        let mut inside = vec![at];
        inside.extend_from_slice(&route[after + 1..]);
        // In the order of the route itself.
        let after = if first {
            route.len().saturating_sub(2 + after)
        } else {
            after
        };
        cuts[side][end] = Some((after, at));
        // The marks at this end: those of the line with the tail travel
        // with it, those of the other sit on the rim.
        let ends_of = |wire: &Wire| {
            let (a, b) = (
                wire.points.first().copied().unwrap_or_default(),
                wire.points.last().copied().unwrap_or_default(),
            );
            if first { (a, b) } else { (b, a) }
        };
        let mut taken = |side: usize, wire: &Wire| {
            let (here, there) = ends_of(wire);
            let (own, kept) = std::mem::take(&mut heads[side])
                .into_iter()
                .partition(|head| nearer(head, here, there));
            heads[side] = kept;
            own
        };
        let own = taken(side, inner);
        let rim = taken(1 - side, outer);
        line.tails.push(Tail {
            points: super::resample(&inside, SAMPLES),
            old: side == 0,
            first,
            container: (step.from, step.to),
            heads: own,
            rim,
            rim_end: ends_of(outer).0,
        });
    }
    if line.tails.is_empty() {
        return line;
    }
    let [was, is] = heads;
    let shape = |wire: &Wire, cuts: [Cut; 2], heads: Vec<Head>| Shape {
        points: super::resample(&outside(&wire.points, cuts), super::SAMPLES),
        heads,
    };
    line.from = Some(shape(old, cuts[0], was));
    line.to = Some(shape(new, cuts[1], is));
    line
}

/// What of the route `points` lies outside: from the cut at its first
/// end, where it has one, to the cut at its last.
fn outside(points: &[(f32, f32)], [first, last]: [Cut; 2]) -> Vec<(f32, f32)> {
    let from = first.map_or(0, |(after, _)| after + 1);
    let to = last.map_or(points.len(), |(after, _)| after + 1);
    let mut out = Vec::with_capacity(points.len() + 2);
    out.extend(first.map(|(_, at)| at));
    if from < to {
        out.extend_from_slice(&points[from..to.min(points.len())]);
    }
    out.extend(last.map(|(_, at)| at));
    out
}

/// Whether `head` lies nearer to `here` than to `there`.
fn nearer(head: &Head, here: (f32, f32), there: (f32, f32)) -> bool {
    let n = head.points.len().max(1) as f32;
    let (x, y) = head
        .points
        .iter()
        .fold((0.0, 0.0), |(x, y), p| (x + p.0 / n, y + p.1 / n));
    let far = |to: (f32, f32)| (x - to.0).powi(2) + (y - to.1).powi(2);
    far(here) <= far(there)
}

fn rect_of(r: omaspec_uml::graph::Rect) -> Rectangle {
    Rectangle::new(Point::new(r.x, r.y), Size::new(r.w, r.h))
}

fn same(a: Rectangle, b: Rectangle) -> bool {
    (a.x - b.x).abs() < 1.0
        && (a.y - b.y).abs() < 1.0
        && (a.width - b.width).abs() < 1.0
        && (a.height - b.height).abs() < 1.0
}

/// Where the route `points`, walked from its first, enters `rect`: the
/// point, and the one of `points` it comes after.
fn enters(rect: Rectangle, points: &[(f32, f32)]) -> Cut {
    let inside = |p: (f32, f32)| rect.contains(Point::new(p.0, p.1));
    points.windows(2).enumerate().find_map(|(at, pair)| {
        let (a, b) = (pair[0], pair[1]);
        if inside(a) || !inside(b) {
            return None;
        }
        // Halved until it is on the rim.
        let (mut out, mut inn) = (a, b);
        for _ in 0..16 {
            let mid = ((out.0 + inn.0) / 2.0, (out.1 + inn.1) / 2.0);
            if inside(mid) {
                inn = mid;
            } else {
                out = mid;
            }
        }
        Some((at, inn))
    })
}

impl Tail {
    /// Whether the words `piece` of its line stand beside the end it is
    /// ([`Wire::words`]).
    pub(super) fn beside(&self, piece: usize) -> bool {
        piece
            == if self.first {
                omaspec_uml::map::FROM
            } else {
                omaspec_uml::map::TO
            }
    }

    /// The sheet of the picture that has it, the other one's, and how
    /// much of it is there at `s.t`.
    fn sides(&self, s: &Sheets) -> ((Rectangle, Size), (Rectangle, Size), f32) {
        if self.old {
            (s.old, s.new, s.out)
        } else {
            (s.new, s.old, s.inn)
        }
    }

    /// Where the line outside ends at `s.t`, on the container's rim, and
    /// where the other picture has that end.
    fn on_rim(&self, s: &Sheets) -> (Point, Point) {
        let (own, other, _) = self.sides(s);
        let entered = self.points.first().copied().unwrap_or_default();
        let (a, b) = (
            super::onto_all(&[entered], own)[0],
            super::onto_all(&[self.rim_end], other)[0],
        );
        let way = if self.old { s.t } else { 1.0 - s.t };
        (super::lerp_point(a, b, way), b)
    }

    /// The words beside its end, `[old, new]` where a picture has them:
    /// those of the picture with the tail go with what the container
    /// holds, the other picture's stand by the rim and come as they go.
    pub(super) fn paint_words(
        &self,
        frame: &mut Frame,
        local: Rectangle,
        s: &Sheets<'_>,
        [old, new]: [Option<(Raster, Rectangle)>; 2],
    ) {
        let (own, other, alpha) = self.sides(s);
        let (inner, outer) = if self.old { (old, new) } else { (new, old) };
        let (on_rim, rim_end) = self.on_rim(s);
        let mut draw = |part: (Raster, Rectangle), dest: Rectangle, alpha: f32| {
            let Some(limit) = dest.intersection(&local) else {
                return;
            };
            let blit = super::super::sprite::Blit {
                raster: &part.0,
                src: part.1,
                dest,
                limit,
                alpha,
            };
            super::super::sprite::blit(frame, local, &blit);
        };
        if let Some(part) = inner {
            let at = super::onto_rect(part.1, own);
            let dest = super::tuck_word(at, self.container.0, self.container.1, s, self.old);
            draw(part, dest, alpha);
        }
        if let Some(part) = outer {
            let at = super::onto_rect(part.1, other);
            let dest = Rectangle::new(at.position() + (on_rim - rim_end), at.size());
            draw(part, dest, 1.0 - alpha);
        }
    }
}

/// Draws the tails of `line` where they are at `s.t`, in `ink`: each from
/// the end of what lies outside, on the container's rim, to its own end
/// among the boxes tucked inside. `stroke` is the line's, `rim` a mark's.
pub(super) fn paint(
    frame: &mut Frame,
    line: &Line,
    s: &Sheets,
    ink: Color,
    stroke: Stroke<'_>,
    rim: Stroke<'_>,
) {
    for tail in &line.tails {
        let (own, other, alpha) = tail.sides(s);
        let (on_rim, rim_end) = tail.on_rim(s);
        // Tucked as what the container holds is.
        let (c0, c_now, factor) =
            super::container_step(tail.container.0, tail.container.1, s, tail.old);
        let tucked = |p: Point| {
            Point::new(
                c_now.x + (p.x - c0.x) * factor,
                c_now.y + (p.y - c0.y) * factor,
            )
        };
        let on_screen = super::onto_all(&tail.points, own);
        let Some(&entered) = on_screen.first() else {
            continue;
        };
        // Its start stays on the rim, its end with the box inside.
        let last = (on_screen.len().max(2) - 1) as f32;
        let pull = on_rim - tucked(entered);
        let points: Vec<Point> = on_screen
            .into_iter()
            .enumerate()
            .map(|(i, p)| tucked(p) + pull * (1.0 - i as f32 / last))
            .collect();
        if alpha > 0.02 && points.len() >= 2 {
            let color = Color { a: alpha, ..ink };
            frame.stroke(&super::polyline(&points, false), stroke.with_color(color));
        }
        let mut marks: Vec<Mark> = super::marks_on(&tail.heads, own, alpha)
            .into_iter()
            .map(|mut mark| {
                mark.points = mark.points.into_iter().map(tucked).collect();
                mark
            })
            .collect();
        // The mark on the rim comes as the one inside goes.
        let shift = on_rim - rim_end;
        marks.extend(
            super::marks_on(&tail.rim, other, 1.0 - alpha)
                .into_iter()
                .map(|mut mark| {
                    mark.points = mark.points.into_iter().map(|p| p + shift).collect();
                    mark
                }),
        );
        super::paint_marks(frame, marks, ink, s.paper_color, rim);
    }
}

#[cfg(test)]
mod tests {
    use iced::widget::image;
    use omaspec_uml::graph::Rect;
    use omaspec_uml::map::HeadFill;

    use super::super::super::morph::Role;
    use super::super::tests::{rect, step, wire};
    use super::*;

    /// A sheet without parts: a container's rectangle says where a line
    /// enters it.
    fn bare() -> Raster {
        Raster::new(
            image::Handle::from_rgba(1, 1, vec![0; 4]),
            rect(0.0, 0.0, 1.0, 1.0),
            Color::WHITE,
        )
    }

    fn head(at: (f32, f32)) -> Head {
        Head {
            points: vec![(at.0 - 4.0, at.1 - 8.0), at, (at.0 + 4.0, at.1 - 8.0)],
            closed: false,
            fill: HeadFill::Ink,
            color: None,
        }
    }

    fn ends_on(wire: &mut Wire, from: Rectangle, to: Rectangle) {
        let rect = |r: Rectangle| Rect {
            x: r.x,
            y: r.y,
            w: r.width,
            h: r.height,
        };
        (wire.from.rect, wire.to.rect) = (rect(from), rect(to));
    }

    /// A line from a box above into a box inside a container, which then
    /// folds: the line is cut on the container's rim, its end inside and
    /// the mark there are the tail's, and the mark of the line onto the
    /// folded box waits on the rim.
    #[test]
    fn a_line_into_a_folding_container_is_cut_where_it_enters_it() {
        let (open, folded) = (
            rect(0.0, 100.0, 200.0, 200.0),
            rect(50.0, 100.0, 100.0, 40.0),
        );
        let (above, inside) = (rect(80.0, 0.0, 40.0, 20.0), rect(80.0, 220.0, 40.0, 20.0));
        let mut container = step("C", open, folded, Role::Stay);
        container.parts = ["c".into(), "c".into()];
        let moves = [
            container,
            step("A", above, above, Role::Stay),
            step("B", inside, inside, Role::Leave),
        ];
        let mut was = wire("A", "B", &[(100.0, 20.0), (100.0, 220.0)]);
        ends_on(&mut was, above, inside);
        was.heads = vec![head((100.0, 220.0))];
        let mut is = wire("A", "C", &[(100.0, 20.0), (100.0, 100.0)]);
        ends_on(&mut is, above, folded);
        is.heads = vec![head((100.0, 100.0))];

        let sheets = (bare(), bare());
        let line = cut(
            Line::between(&was, &is),
            &was,
            &is,
            &moves,
            (&sheets.0, &sheets.1),
        );
        assert_eq!(line.tails.len(), 1);
        let tail = &line.tails[0];
        assert!(tail.old, "the picture before has what lies inside");
        // The words beside the line's last end are the tail's, those
        // beside its first stay with the line.
        assert!(tail.beside(omaspec_uml::map::TO) && !tail.beside(omaspec_uml::map::FROM));
        let near =
            |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.1 && (a.1 - b.1).abs() < 0.1;
        // Outside: from the box above to the rim. Inside: on to the box.
        let outside = &line.from.as_ref().unwrap().points;
        assert!(near(outside[0], (100.0, 20.0)) && near(*outside.last().unwrap(), (100.0, 100.0)));
        assert!(near(tail.points[0], (100.0, 100.0)));
        assert!(near(*tail.points.last().unwrap(), (100.0, 220.0)));
        // The marks: the old one with the tail, the new one on the rim,
        // none left on what travels.
        assert_eq!((tail.heads.len(), tail.rim.len()), (1, 1));
        assert!(near(tail.rim_end, (100.0, 100.0)));
        assert!(line.from.as_ref().unwrap().heads.is_empty());
        assert!(line.to.as_ref().unwrap().heads.is_empty());

        // Unfolding, the new picture has it; a line between boxes that
        // stay outside is left whole.
        let moves = [
            step("C", folded, open, Role::Stay),
            step("A", above, above, Role::Stay),
            step("B", inside, inside, Role::Arrive),
        ];
        let line = cut(
            Line::between(&is, &was),
            &is,
            &was,
            &moves,
            (&sheets.0, &sheets.1),
        );
        assert_eq!(line.tails.len(), 1);
        assert!(!line.tails[0].old);
        let outside = &line.to.as_ref().unwrap().points;
        assert!(
            near(*outside.last().unwrap(), (100.0, 100.0)),
            "{outside:?}"
        );
        let mut apart = wire("A", "D", &[(100.0, 20.0), (300.0, 20.0)]);
        ends_on(&mut apart, above, rect(300.0, 10.0, 40.0, 20.0));
        let line = cut(
            Line::between(&apart, &apart),
            &apart,
            &apart,
            &moves,
            (&sheets.0, &sheets.1),
        );
        assert!(line.tails.is_empty());
    }
}
