//! How the shapes of a box that changes its size are drawn along rails
//! ([0029](../../../../../docs/adr/0029-a-glide-by-parts.md), addendum):
//! stiff where they do not run straight, a corner, a package's tab, a
//! node's slanted side, and longer or shorter between, where they do.
//! The picture before and the new one are cut alike ([`rails`]), so what
//! the two share lies on itself the whole way.

use iced::{Rectangle, Vector};

use super::{Fit, HAIR, Part, Piece, Stretch, span};

/// How a box's shapes give along one way, across or down, as it is drawn
/// longer or shorter than its picture has it ([`rails`]): its stretches
/// from its start, each stiff or giving.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Rail {
    spans: Vec<Span>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Span {
    /// How long it is, in the picture's units.
    length: f32,
    /// Every shape runs straight along it: longer or shorter, it is the
    /// same shape.
    gives: bool,
}

/// How far two stiff stretches may lie apart, in diagram units, and be
/// the same one in the picture before and in the new one: a side drawn
/// by hand ends a little off its corner, in each picture another way.
const SAME_STRETCH: f32 = 4.0;

/// How many stretches a rail has at most: each is a piece to draw for
/// every one across it. A shape drawn by hand, each side twice and its
/// ends a little off, is stiff in many places close to one another:
/// past this the shortest stretches between them are stiff too, and the
/// rail gives where its shape runs longest ([`fewer`]).
const MOST_STRETCHES: usize = 9;

/// The rails of a box along one way in the picture before and in the new
/// one, from where each is stiff (`0`, in order and apart, from its
/// start) and how long it is (`1`).
///
/// What the two share from the start, a stiff stretch at the same place,
/// one after another, is stiff in both with all between: a package's tab
/// stays as wide as it is, though its top runs straight. The same from
/// the end. Between the two each picture gives where its own shapes run
/// straight.
pub(in crate::paper) fn rails(old: (&[(f32, f32)], f32), new: (&[(f32, f32)], f32)) -> [Rail; 2] {
    let same = |a: f32, b: f32| (a - b).abs() <= SAME_STRETCH;
    let most = old.0.len().min(new.0.len());
    let lead = (0..most)
        .take_while(|&i| same(old.0[i].0, new.0[i].0) && same(old.0[i].1, new.0[i].1))
        .count();
    let from_end = |(stiff, length): (&[(f32, f32)], f32), i: usize| {
        let (from, to) = stiff[stiff.len() - 1 - i];
        (length - to, length - from)
    };
    let trail = (0..most - lead)
        .take_while(|&i| {
            let (a, b) = (from_end(old, i), from_end(new, i));
            same(a.0, b.0) && same(a.1, b.1)
        })
        .count();
    let rail = |(stiff, length): (&[(f32, f32)], f32)| {
        let mut spans = Vec::new();
        let mut at = 0.0;
        let mut push = |to: f32, gives: bool, at: &mut f32| {
            let to = to.clamp(*at, length);
            if to - *at > 1e-3 {
                spans.push(Span {
                    length: to - *at,
                    gives,
                });
            }
            *at = to;
        };
        if lead > 0 {
            push(stiff[lead - 1].1, false, &mut at);
        }
        let end = stiff.len() - trail;
        for &(from, to) in &stiff[lead..end] {
            push(from, true, &mut at);
            push(to, false, &mut at);
        }
        if trail > 0 {
            push(stiff[end].0, true, &mut at);
            push(length, false, &mut at);
        } else {
            push(length, true, &mut at);
        }
        if let Some(spans) = fewer(spans) {
            return Rail { spans };
        }
        // A side that turns all along, no stretch of it much longer than
        // another: what the two share at its ends, and one stretch
        // between that gives, so it is drawn a little longer or shorter
        // as a whole.
        let from = if lead > 0 { stiff[lead - 1].1 } else { 0.0 };
        let to = if trail > 0 { stiff[end].0 } else { length };
        let (from, to) = (from.clamp(0.0, length), to.clamp(0.0, length));
        let ends = [(from, false), (to - from, true), (length - to, false)];
        Rail {
            spans: ends
                .into_iter()
                .filter(|(length, _)| *length > 1e-3)
                .map(|(length, gives)| Span { length, gives })
                .collect(),
        }
    };
    let (was, is) = (rail(old), rail(new));
    // A picture that gives nowhere beside one that does, as the low box
    // of a folded package drawn by hand, whose short sides lean: the two
    // are one shape, and it is stiff where the other is, at its ends.
    match (was.gives(), is.gives()) {
        (false, true) => [was.with_ends_of(&is), is],
        (true, false) => {
            let is = is.with_ends_of(&was);
            [was, is]
        }
        _ => [was, is],
    }
}

/// `spans` as at most [`MOST_STRETCHES`]: the shortest stretch that gives
/// is stiff with those beside it, one after another, as long as it is
/// short beside the longest, which is where the shape gives as it is
/// drawn longer or shorter. None where the stretches left are much of a
/// length and still too many.
fn fewer(spans: Vec<Span>) -> Option<Vec<Span>> {
    let joined = |spans: Vec<Span>| {
        let mut out: Vec<Span> = Vec::with_capacity(spans.len());
        for span in spans {
            match out.last_mut() {
                Some(last) if last.gives == span.gives => last.length += span.length,
                _ => out.push(span),
            }
        }
        out
    };
    let mut spans = joined(spans);
    while spans.len() > MOST_STRETCHES {
        let giving = || spans.iter().enumerate().filter(|(_, span)| span.gives);
        let longest = giving().map(|(_, span)| span.length).fold(0.0, f32::max);
        let (at, shortest) = giving().min_by(|a, b| a.1.length.total_cmp(&b.1.length))?;
        if shortest.length * 2.0 >= longest {
            return None;
        }
        spans[at].gives = false;
        spans = joined(spans);
    }
    Some(spans)
}

impl Rail {
    /// Whether any stretch of it gives.
    fn gives(&self) -> bool {
        self.spans.iter().any(|span| span.gives)
    }

    /// The rail as long as it is, stiff as far as `other` is from its
    /// start and to its end, and giving between. Itself where those
    /// leave no room between them.
    fn with_ends_of(self, other: &Rail) -> Rail {
        let stiff = |spans: &mut dyn Iterator<Item = &Span>| -> f32 {
            spans
                .take_while(|span| !span.gives)
                .map(|span| span.length)
                .sum()
        };
        let length: f32 = self.spans.iter().map(|span| span.length).sum();
        let lead = stiff(&mut other.spans.iter());
        let trail = stiff(&mut other.spans.iter().rev());
        if lead + trail + 1.0 > length {
            return self;
        }
        let ends = [(lead, false), (length - lead - trail, true), (trail, false)];
        Rail {
            spans: ends
                .into_iter()
                .filter(|(length, _)| *length > 1e-3)
                .map(|(length, gives)| Span { length, gives })
                .collect(),
        }
    }

    /// The rail laid from `dest.0` to `dest.1` on screen, where the
    /// picture has `natural` pixels to a unit: each stretch of it, from
    /// `src` on, and where it is drawn.
    ///
    /// Its stiff stretches keep their size. The longest of the others
    /// takes what the box gains, and gives what it loses until it is as
    /// short as the next, then both: a container's body closes under its
    /// title, which stays as it is. A rail that gives nowhere, as a
    /// cloud's, and one with no room for its stiff stretches, is drawn
    /// shorter or longer all along.
    fn lay(&self, src: f32, dest: (f32, f32), natural: f32) -> Vec<Stretch> {
        let room = (dest.1 - dest.0).max(0.0);
        let drawn = |span: &Span| span.length * natural;
        let sum = |gives: bool| -> f32 {
            self.spans
                .iter()
                .filter(|span| span.gives == gives)
                .map(drawn)
                .sum()
        };
        let (stiff, giving) = (sum(false), sum(true));
        if giving <= 1e-3 {
            let all = room / stiff.max(1e-3);
            return self.laid(src, dest.0, |span| drawn(span) * all);
        }
        if room <= stiff {
            let squeezed = room / stiff.max(1e-3);
            return self.laid(src, dest.0, |span| match span.gives {
                true => 0.0,
                false => drawn(span) * squeezed,
            });
        }
        let mut lengths: Vec<f32> = self
            .spans
            .iter()
            .filter(|span| span.gives)
            .map(drawn)
            .collect();
        lengths.sort_by(f32::total_cmp);
        let longest = lengths.last().copied().unwrap_or(0.0);
        let left = room - stiff;
        if left >= giving {
            // What it gains, shared by the longest alone.
            let sharing = lengths
                .iter()
                .filter(|length| **length >= longest - HAIR)
                .count();
            let more = (left - giving) / sharing.max(1) as f32;
            return self.laid(src, dest.0, |span| match span.gives {
                true if drawn(span) >= longest - HAIR => drawn(span) + more,
                _ => drawn(span),
            });
        }
        // The level every longer stretch is cut down to.
        let (mut left, mut level) = (left, 0.0);
        for (i, length) in lengths.iter().enumerate() {
            let rest = (lengths.len() - i) as f32;
            if length * rest >= left {
                level = left / rest;
                break;
            }
            left -= length;
            level = *length;
        }
        self.laid(src, dest.0, |span| match span.gives {
            true => drawn(span).min(level),
            false => drawn(span),
        })
    }

    /// Its stretches one after another from `src` in the picture and from
    /// `dest` on screen, each as long there as `length` says.
    fn laid(&self, src: f32, dest: f32, length: impl Fn(&Span) -> f32) -> Vec<Stretch> {
        let (mut from, mut to) = (src, dest);
        self.spans
            .iter()
            .map(|span| {
                let (a, b) = (from, to);
                from += span.length;
                to += length(span);
                Stretch {
                    src: (a, from),
                    dest: (b, to),
                    limit: (b, to),
                    part: Part::Inside,
                }
            })
            .collect()
    }
}

/// How the shapes of a box, the pixels `src`, fill `dest` on screen along
/// its `rails`, across and down, where the picture has `natural` pixels
/// to a unit each way: stiff where they do not run straight, longer or
/// shorter where they do ([`Rail::lay`]). Its words are not among them:
/// they are drawn as large as they are, where they stand by then.
pub(in crate::paper) fn railed(
    src: Rectangle,
    dest: Rectangle,
    natural: Vector,
    rails: &[Rail; 2],
) -> Fit {
    let xs = rails[0].lay(src.x, (dest.x, dest.x + dest.width), natural.x);
    let ys = rails[1].lay(src.y, (dest.y, dest.y + dest.height), natural.y);
    let mut pieces = Vec::with_capacity(xs.len() * ys.len());
    for y in &ys {
        for x in &xs {
            let dest = span(x.dest, y.dest);
            if dest.width < HAIR || dest.height < HAIR {
                continue;
            }
            pieces.push(Piece {
                src: span(x.src, y.src),
                dest,
                limit: dest,
                room: false,
            });
        }
    }
    Fit { pieces }
}

#[cfg(test)]
mod tests {
    use iced::{Point, Size};

    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(w, h))
    }

    fn lengths(stretches: &[Stretch]) -> Vec<f32> {
        stretches
            .iter()
            .map(|stretch| stretch.dest.1 - stretch.dest.0)
            .collect()
    }

    fn close(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3)
    }

    /// A package's top runs straight along its tab, but the tab is as
    /// wide in the folded package as in the open one: stiff with its
    /// slant, in both, and only the body beside it gives.
    #[test]
    fn what_two_pictures_share_from_an_end_is_stiff_in_both() {
        let open: &[(f32, f32)] = &[(0.0, 3.0), (74.0, 86.0), (329.0, 335.0)];
        let folded: &[(f32, f32)] = &[(0.0, 3.0), (74.0, 86.0), (125.0, 131.0)];
        let [was, is] = rails((open, 335.0), (folded, 131.0));
        // Half way, each drawn 233 wide: the tab 86, the corner 6.
        for rail in [&was, &is] {
            let laid = rail.lay(10.0, (0.0, 233.0), 1.0);
            let drawn = lengths(&laid);
            assert!(close(&drawn, &[86.0, 141.0, 6.0]), "{drawn:?}");
            assert!((laid[0].src.0 - 10.0).abs() < 1e-3);
        }
        assert!((was.lay(10.0, (0.0, 233.0), 1.0)[2].src.1 - 345.0).abs() < 1e-3);
        // At twice the size on screen the stiff stretches are twice as
        // long, as the picture's pixels are.
        let laid = is.lay(0.0, (0.0, 262.0), 2.0);
        let drawn = lengths(&laid);
        assert!(close(&drawn, &[172.0, 78.0, 12.0]), "{drawn:?}");
    }

    /// Down a state that holds others: its title's room and its body
    /// give, its rim and the rule under the title do not. Folding, the
    /// body closes first, then both; growing, the body alone opens.
    #[test]
    fn the_longest_stretch_gives_first_and_takes_all_a_box_gains() {
        let open: &[(f32, f32)] = &[(0.0, 10.0), (30.0, 32.0), (82.0, 92.0)];
        let folded: &[(f32, f32)] = &[(0.0, 10.0), (36.0, 46.0)];
        let [was, _] = rails((open, 92.0), (folded, 46.0));
        let at = |room: f32| lengths(&was.lay(0.0, (0.0, room), 1.0));
        assert!(close(&at(92.0), &[10.0, 20.0, 2.0, 50.0, 10.0]));
        assert!(close(&at(72.0), &[10.0, 20.0, 2.0, 30.0, 10.0]));
        assert!(close(&at(52.0), &[10.0, 15.0, 2.0, 15.0, 10.0]));
        assert!(close(&at(122.0), &[10.0, 20.0, 2.0, 80.0, 10.0]));
        // No room for what is stiff: that is drawn shorter, the rest not.
        assert!(close(&at(11.0), &[5.0, 0.0, 1.0, 0.0, 5.0]));
    }

    /// A cloud runs straight nowhere: it is drawn longer or shorter as a
    /// whole. A hand-drawn side of many turns keeps its ends and gives
    /// all between.
    #[test]
    fn a_shape_that_gives_nowhere_is_drawn_whole() {
        let cloud: &[(f32, f32)] = &[(0.0, 80.0)];
        let [was, is] = rails((cloud, 80.0), (cloud, 60.0));
        assert_eq!(was.spans.len(), 1);
        assert!(close(&lengths(&was.lay(0.0, (0.0, 40.0), 1.0)), &[40.0]));
        assert!(close(&lengths(&is.lay(0.0, (0.0, 40.0), 1.0)), &[40.0]));

        // Corners of 3 at both ends, and a turn every ten or thirteen.
        let shaken = |step: f32, length: f32| -> Vec<(f32, f32)> {
            let turns = (1..)
                .map(|i| i as f32 * step)
                .take_while(|at| at + 2.0 < length - 4.0)
                .map(|at| (at, at + 2.0));
            std::iter::once((0.0, 3.0))
                .chain(turns)
                .chain([(length - 3.0, length)])
                .collect()
        };
        let (short, long) = (shaken(10.0, 200.0), shaken(13.0, 300.0));
        let [was, is] = rails((&short, 200.0), (&long, 300.0));
        assert!(was.spans.len() == 3 && is.spans.len() == 3, "{was:?}");
        // Its ends, with the turns nearest to them where the two
        // pictures have them alike, keep their size.
        let drawn = lengths(&was.lay(0.0, (0.0, 250.0), 1.0));
        let all: f32 = drawn.iter().sum();
        assert!((all - 250.0).abs() < 1e-3, "{drawn:?}");
        assert!(drawn[0] <= 16.0 && drawn[2] <= 16.0, "{drawn:?}");
        assert!(close(
            &[drawn[0], drawn[2]],
            &[was.spans[0].length, was.spans[2].length]
        ));
    }

    /// A shape drawn by hand is stiff in many places, each a little off
    /// in the other picture: its rails give where it runs longest, and
    /// what lies close together at a corner is stiff as one.
    #[test]
    fn a_shape_drawn_by_hand_gives_where_it_runs_longest() {
        // A package's top: its left corner, its tab's end and slant, its
        // right corner, each drawn three times a little apart.
        let open: &[(f32, f32)] = &[
            (0.0, 2.1),
            (2.6, 4.4),
            (71.0, 73.5),
            (74.2, 84.9),
            (85.6, 87.0),
            (339.0, 341.2),
            (341.9, 344.0),
            (344.6, 346.0),
        ];
        let folded: &[(f32, f32)] = &[
            (0.0, 1.4),
            (2.2, 5.6),
            (72.3, 74.0),
            (74.9, 86.2),
            (87.1, 88.4),
            (126.0, 128.3),
            (129.1, 131.5),
            (132.4, 134.0),
        ];
        let [was, is] = rails((open, 346.0), (folded, 134.0));
        for (rail, length) in [(&was, 346.0), (&is, 134.0)] {
            assert!(rail.spans.len() <= MOST_STRETCHES, "{rail:?}");
            // Half way the tab is as wide as it is, and the body gives.
            let laid = rail.lay(0.0, (0.0, 240.0), 1.0);
            let tab = laid
                .iter()
                .take_while(|stretch| stretch.src.1 < 90.0)
                .map(|stretch| stretch.dest.1 - stretch.dest.0)
                .sum::<f32>();
            let pictured = laid
                .iter()
                .take_while(|stretch| stretch.src.1 < 90.0)
                .map(|stretch| stretch.src.1 - stretch.src.0)
                .sum::<f32>();
            assert!(
                (tab - pictured).abs() < 1e-3 && tab > 80.0,
                "{tab} of {pictured}: {rail:?}"
            );
            let all: f32 = lengths(&laid).iter().sum();
            assert!((all - 240.0).abs() < 1e-3, "{length}: {all}");
        }

        // Down it, the folded package is low: its short sides lean, and
        // nothing of it runs straight. It is stiff where the open one is,
        // its tab above and its foot, and gives between.
        let open: &[(f32, f32)] = &[(0.0, 29.6), (248.7, 253.8)];
        let folded: &[(f32, f32)] = &[(0.0, 52.6)];
        let [was, is] = rails((open, 253.8), (folded, 52.6));
        assert!(close(
            &lengths(&was.lay(0.0, (0.0, 253.8), 1.0)),
            &[29.6, 219.1, 5.1]
        ));
        let drawn = lengths(&is.lay(0.0, (0.0, 150.0), 1.0));
        assert!(close(&drawn, &[29.6, 115.3, 5.1]), "{drawn:?}");
        // A cloud beside a cloud: both are drawn whole.
        let [was, is] = rails((&[(0.0, 80.0)], 80.0), (&[(0.0, 30.0)], 30.0));
        assert!(!was.gives() && !is.gives());
        // And a box too low for the other's ends keeps its own.
        let [_, is] = rails((open, 253.8), (&[(0.0, 30.0)], 30.0));
        assert!(!is.gives());
    }

    /// The pieces of a box drawn along its rails fill its place, each
    /// pixel once.
    #[test]
    fn a_box_along_its_rails_fills_its_place() {
        let across: &[(f32, f32)] = &[(0.0, 3.0), (74.0, 86.0), (329.0, 335.0)];
        let folded: &[(f32, f32)] = &[(0.0, 3.0), (74.0, 86.0), (125.0, 131.0)];
        let down: &[(f32, f32)] = &[(0.0, 26.0), (270.0, 276.0)];
        let low: &[(f32, f32)] = &[(0.0, 26.0), (60.0, 66.0)];
        let [wide, _] = rails((across, 335.0), (folded, 131.0));
        let [high, _] = rails((down, 276.0), (low, 66.0));
        let dest = rect(40.0, 50.0, 200.0, 90.0);
        let fit = railed(
            rect(10.0, 20.0, 335.0, 276.0),
            dest,
            Vector::new(1.0, 1.0),
            &[wide, high],
        );
        let painted: f32 = fit
            .pieces
            .iter()
            .map(|p| p.dest.width * p.dest.height)
            .sum();
        assert!(
            (painted - dest.width * dest.height).abs() < 1e-2,
            "{painted}"
        );
        for (i, a) in fit.pieces.iter().enumerate() {
            assert!(
                a.dest.x >= dest.x - 1e-3 && a.dest.x + a.dest.width <= dest.x + dest.width + 1e-3
            );
            for b in &fit.pieces[i + 1..] {
                let both = a.dest.intersection(&b.dest);
                assert!(
                    both.is_none_or(|r| r.width * r.height < 1e-3),
                    "{a:?} {b:?}"
                );
            }
        }
        // The tab's piece is as large as in the picture.
        let tab = &fit.pieces[0];
        assert!((tab.dest.width - 86.0).abs() < 1e-3 && (tab.dest.height - 26.0).abs() < 1e-3);
    }
}
