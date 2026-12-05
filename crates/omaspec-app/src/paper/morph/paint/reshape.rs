//! A box that changes its shape as it glides
//! ([0029](../../../../../../docs/adr/0029-a-glide-by-parts.md),
//! addendum), as a container that folds to its box: its shapes are drawn
//! along rails ([`sprite::railed`]), each run of its words as large as
//! it is on its way from where it stood to where it stands, and the new
//! picture comes over the old one before that goes. The mark of a fold
//! rides on such a box ([`mark_at`]).

use iced::{Point, Rectangle, Size, Vector};

use super::super::super::canvas::Grid;
use super::super::super::raster::Raster;
use super::super::super::sheet::Run;
use super::super::super::sprite;
use super::super::{Move, Word};
use super::{BoxPicture, Paint, Placed, box_at, grow, lerp, onto, placed, smooth};

/// How strongly the picture before and the new one of a box that changes
/// its shape are drawn at `t`: the new one comes over the old one, which
/// stays as it is under it, and only then the old one goes. Where both
/// cover the box nothing of what lies under it shows on the way, as it
/// does through two pictures each half there, and what the old one alone
/// has, a wider rim, fades instead of going at once at the end.
fn over_then_out(t: f32) -> (f32, f32) {
    (
        1.0 - smooth((t - NEW_IN) / (1.0 - NEW_IN)),
        smooth(t / NEW_IN),
    )
}

/// By when the new picture of a box that changes its shape is in
/// ([`over_then_out`]).
const NEW_IN: f32 = 0.6;

/// The pictures of a box that changes its shape ([`Move::reshapes`]): its
/// shapes before and after, drawn along their `rails` into `dest`, and
/// over them each run of its words, as large as it is, on its way from
/// where it stood to where it stands ([`Looks::words`]). Words in one
/// picture alone go and come as the lines do, before the shape is half
/// way and after.
pub(super) fn reshaped_pictures(
    paint: &Paint<'_>,
    step: &Move,
    rails: &[[sprite::Rail; 2]; 2],
    placed: &Placed,
    dest: Rectangle,
) -> Vec<BoxPicture> {
    let (under, over) = over_then_out(placed.t);
    let sheet = |side: usize| if side == 0 { paint.old } else { paint.new };
    let mut out = Vec::new();
    for (side, alpha) in [(0, under), (1, over)] {
        let Some((part, _)) = sheet(side).part(&step.parts[side]) else {
            continue;
        };
        if alpha <= 0.02 {
            continue;
        }
        let src = grow(if side == 0 { step.from } else { step.to });
        out.push(BoxPicture {
            part,
            #[cfg(test)]
            dest,
            fit: sprite::railed(src, dest, placed.scale, &rails[side]),
            swatch: None,
            old: side == 0,
            alpha,
            #[cfg(test)]
            words: false,
        });
    }
    let on_screen = |word: &Word| {
        let from = onto_point(word.middle[0], placed.old_size, placed.old_paper);
        let to = onto_point(word.middle[1], placed.new_size, placed.new_paper);
        Point::new(lerp(from.x, to.x, placed.t), lerp(from.y, to.y, placed.t))
    };
    for side in [0, 1] {
        for word in &step.looks.words {
            let Some(run) = &word.runs[side] else {
                continue;
            };
            let alpha = match (word.runs[1 - side].is_some(), word.same, side) {
                (true, true, 0) => under,
                (true, true, _) => over,
                (true, false, 0) => 1.0 - placed.t,
                (true, false, _) => placed.t,
                (false, _, 0) => placed.out,
                (false, _, _) => placed.inn,
            };
            if alpha <= 0.02 {
                continue;
            }
            let middle = on_screen(word);
            let size = Size::new(
                run.at.width * placed.scale.x,
                run.at.height * placed.scale.y,
            );
            let at = Rectangle::new(
                Point::new(middle.x - size.width / 2.0, middle.y - size.height / 2.0),
                size,
            );
            let Some(limit) = at.intersection(&dest) else {
                continue;
            };
            out.push(BoxPicture {
                part: sheet(side).run(run),
                #[cfg(test)]
                dest,
                fit: sprite::Fit {
                    pieces: vec![sprite::Piece {
                        src: run.at,
                        dest: at,
                        limit,
                        room: false,
                    }],
                },
                swatch: None,
                old: side == 0,
                alpha,
                #[cfg(test)]
                words: true,
            });
        }
    }
    out
}

/// The point `at` of a diagram of `size`, placed on `paper`.
fn onto_point(at: Point, size: Size, paper: Rectangle) -> Point {
    onto(Rectangle::new(at, Size::ZERO), size, paper).position()
}

/// How `step`, a box that changes its shape ([`Move::reshapes`]), is drawn
/// on its way from the sheet `old` to the sheet `new`: the rails of its
/// shapes in each picture, across and down, and its words. None for a box
/// that keeps its shape, and for one whose words a sheet does not have
/// apart from its shapes: that one is drawn whole.
pub(super) fn reshaped(
    step: &Move,
    old: &Raster,
    new: &Raster,
    titled: bool,
) -> Option<([[sprite::Rail; 2]; 2], Vec<Word>)> {
    if !step.reshapes() {
        return None;
    }
    let (was, is) = (old.words(&step.parts[0])?, new.words(&step.parts[1])?);
    let (from, to) = (grow(step.from), grow(step.to));
    let [across_was, down_was] = old.stiff(&step.parts[0], from)?;
    let [across_is, down_is] = new.stiff(&step.parts[1], to)?;
    let [across_old, across_new] = sprite::rails((&across_was, from.width), (&across_is, to.width));
    let [down_old, down_new] = sprite::rails((&down_was, from.height), (&down_is, to.height));
    Some((
        [[across_old, down_old], [across_new, down_new]],
        words_of(step, was, is, titled),
    ))
}

/// How far the rows of two runs may lie apart, from the top or from the
/// foot of their boxes, in diagram units, and be the same row.
const SAME_ROW: f32 = 3.0;
/// How far the middle of a run may lie from the middle of its box, in
/// diagram units, and the run stand in the middle.
const MIDDLE: f32 = 2.0;

/// The words of `step`, a box that changes its shape, from the runs of
/// its part before (`was`) and after (`is`).
///
/// A run that says the same in both is one word, on its way from one
/// place to the other. Of the rest, one before and one after on the same
/// row of the box are one word that changes what it says: a name being
/// typed, a member renamed. What is left goes or comes, beside the word
/// in both pictures it stands nearest to: a folded package's count stays
/// under its name. In a box with no such word it keeps its place from
/// the box's top, in one that holds others or held them (`titled`), or
/// from its middle, and across from its middle or the nearer side.
fn words_of(step: &Move, was: &[Run], is: &[Run], titled: bool) -> Vec<Word> {
    let both = |old: &Run, new: &Run, same: bool| Word {
        runs: [Some(old.clone()), Some(new.clone())],
        middle: [old.at.center(), new.at.center()],
        same,
    };
    let mut taken = vec![false; is.len()];
    let mut words = Vec::with_capacity(was.len().max(is.len()));
    let mut loose: Vec<(usize, &Run)> = Vec::new();
    for old in was {
        let partner = (0..is.len()).find(|&at| !taken[at] && is[at].text == old.text);
        match partner {
            Some(at) => {
                taken[at] = true;
                words.push(both(old, &is[at], true));
            }
            None => loose.push((0, old)),
        }
    }
    // Where a run stands in its box: from its top, from its foot, and
    // across from its middle.
    let stands = |run: &Run, of: Rectangle| {
        (
            run.at.y - of.y,
            of.y + of.height - run.at.y - run.at.height,
            run.at.center_x() - of.center_x(),
        )
    };
    loose.retain(|(_, old)| {
        let (top, foot, across) = stands(old, step.from);
        let partner = (0..is.len())
            .filter(|&at| !taken[at])
            .filter(|&at| {
                let there = stands(&is[at], step.to);
                (there.0 - top).abs() <= SAME_ROW || (there.1 - foot).abs() <= SAME_ROW
            })
            .min_by(|&a, &b| {
                let off = |at: usize| (stands(&is[at], step.to).2 - across).abs();
                off(a).total_cmp(&off(b))
            });
        match partner {
            Some(at) => {
                taken[at] = true;
                words.push(both(old, &is[at], false));
                false
            }
            None => true,
        }
    });
    loose.extend(
        is.iter()
            .enumerate()
            .filter(|(at, _)| !taken[*at])
            .map(|(_, new)| (1, new)),
    );
    let paired = words.len();
    for (side, run) in loose {
        let own = run.at.center();
        let far = |word: &Word| {
            let d = word.middle[side] - own;
            d.x * d.x + d.y * d.y
        };
        let nearest = words[..paired]
            .iter()
            .min_by(|a, b| far(a).total_cmp(&far(b)));
        let other = match nearest {
            Some(word) => word.middle[1 - side] + (own - word.middle[side]),
            None => {
                let (here, there) = match side {
                    0 => (step.from, step.to),
                    _ => (step.to, step.from),
                };
                let across = own.x - here.center_x();
                let x = if across.abs() <= MIDDLE {
                    there.center_x() + across
                } else if across < 0.0 {
                    there.x + (own.x - here.x)
                } else {
                    there.x + there.width - (here.x + here.width - own.x)
                };
                let y = if titled {
                    there.y + (own.y - here.y)
                } else {
                    there.center_y() + (own.y - here.center_y())
                };
                Point::new(x, y)
            }
        };
        let mut word = Word {
            runs: [None, None],
            middle: [own, own],
            same: false,
        };
        word.runs[side] = Some(run.clone());
        word.middle[1 - side] = other;
        words.push(word);
    }
    words
}

/// Where the mark of the folded box `index` sits on screen at `paint.t`,
/// how high the box is there, and how strong the mark: `seats` is how
/// far from the box's top right corner it sits in the picture before and
/// in the new one, none where the box is not folded
/// ([`crate::paper::fold::Riding`]). It comes as the folded box comes
/// over the open one, and goes as the open one comes over it
/// ([`over_then_out`]).
pub fn mark_at(
    grid: Grid,
    local: Rectangle,
    paint: &Paint<'_>,
    index: usize,
    seats: [Option<Vector>; 2],
) -> Option<(Point, f32, f32)> {
    let at = box_at(grid, local, paint, index)?;
    let placed = placed(grid, local, paint);
    let (_, over) = over_then_out(placed.t);
    let (from, to, alpha) = match seats {
        [Some(from), Some(to)] => (from, to, 1.0),
        [None, Some(to)] => (to, to, over),
        [Some(from), None] => (from, from, 1.0 - over),
        [None, None] => return None,
    };
    let seat = Vector::new(lerp(from.x, to.x, placed.t), lerp(from.y, to.y, placed.t));
    Some((
        Point::new(
            at.x + at.width + seat.x * placed.scale.x,
            at.y + seat.y * placed.scale.y,
        ),
        at.height,
        alpha,
    ))
}
