//! Cross-flow and along-flow coordinate placement, rank tracks and
//! dead-end tucking.

use super::*;

/// Places every slot across the flow.
pub(super) fn place_across(
    nodes: &[Node],
    slots: &mut [Slot],
    rows: &[Vec<usize>],
    held_real: &[bool],
) {
    let flat: Vec<bool> = slots
        .iter()
        .map(|slot| slot.real.is_some_and(|real| nodes[real].flat))
        .collect();
    let widths: Vec<f32> = rows.iter().map(|row| row_width(slots, row)).collect();
    let max_width = widths.iter().copied().fold(0.0, f32::max);
    for (row, width) in rows.iter().zip(widths) {
        let mut cursor = (max_width - width) / 2.0;
        for (index, &slot) in row.iter().enumerate() {
            slots[slot].cross = cursor;
            cursor += slots[slot].pack_cross;
            if let Some(&next) = row.get(index + 1) {
                cursor += gap(slots, slot, next);
            }
        }
    }
    straighten(slots, rows, held_real, &flat);
}

/// The same with frames, which keep their padding and stay apart on every
/// rank they share ([`nest::Placer`]); the frames' borders across the
/// flow.
pub(super) fn place_framed(
    nodes: &[Node],
    slots: &mut [Slot],
    rows: &[Vec<usize>],
    frames: &[Vec<usize>],
    tree: &nest::Tree,
    cross_gaps: &[(usize, usize, f32)],
    held_real: &[bool],
) -> Vec<(f32, f32)> {
    let flat: Vec<bool> = slots
        .iter()
        .map(|slot| slot.real.is_some_and(|real| nodes[real].flat))
        .collect();
    // A box of no size is a point on a line (where an association class
    // meets its pair's line): it follows the lines of its own frame, so a
    // line out of the frame does not bend the one it lies on.
    let follows: Vec<Option<Vec<usize>>> = slots
        .iter()
        .enumerate()
        .map(|(at, slot)| {
            let point = slot
                .real
                .is_some_and(|real| nodes[real].width == 0.0 && nodes[real].height == 0.0);
            let neighbors: Vec<usize> = slot.preds.iter().chain(&slot.succs).copied().collect();
            let own: Vec<usize> = neighbors
                .iter()
                .copied()
                .filter(|&n| frames[n] == frames[at])
                .collect();
            (point && !own.is_empty() && own.len() < neighbors.len()).then_some(own)
        })
        .collect();
    let sep = |slots: &[Slot], a: usize, b: usize| nest::sep(slots, frames, tree, cross_gaps, a, b);
    let widths: Vec<f32> = rows
        .iter()
        .map(|row| {
            let packed: f32 = row.iter().map(|&slot| slots[slot].pack_cross).sum();
            packed + row.windows(2).map(|w| sep(slots, w[0], w[1])).sum::<f32>()
        })
        .collect();
    let max_width = widths.iter().copied().fold(0.0, f32::max);
    for (row, width) in rows.iter().zip(widths) {
        let mut cursor = (max_width - width) / 2.0;
        for (index, &slot) in row.iter().enumerate() {
            slots[slot].cross = cursor;
            cursor += slots[slot].pack_cross;
            if let Some(&next) = row.get(index + 1) {
                cursor += sep(slots, slot, next);
            }
        }
    }
    let placer = nest::Placer::new(slots, rows, frames, tree, cross_gaps);
    let mut borders = placer.settle(slots, 1.0);
    for pass in 0..STRAIGHTEN_PASSES {
        let down = pass % 2 == 0;
        let ranks: Vec<usize> = if down {
            (1..rows.len()).collect()
        } else {
            (0..rows.len().saturating_sub(1)).rev().collect()
        };
        for rank in ranks {
            let mut wants = row_wants(slots, &rows[rank], down, &flat, &follows, held_real);
            nest::clamp_in_frame_dummies(&mut wants, slots, frames, tree.count());
            placer.fit(slots, &mut borders, &wants);
        }
    }
    tuck_dead_ends_framed(
        slots,
        rows,
        frames,
        tree,
        cross_gaps,
        &placer,
        &mut borders,
        held_real,
    );
    let settled = placer.settle(slots, nest::HELD);
    placer.compact(slots, &settled, rows)
}

/// Where the slots of `row` want to lie, as [`fit_row`] reckons it: the
/// left of the room each packs, and how much it pulls.
///
/// A line passing through heads for where it can still meet the flat box
/// it comes from or goes to, not for the box's middle, so it stays
/// straight where it already reaches the box.
///
/// A slot that `follows` some of its neighbors alone heads for those.
pub(super) fn row_wants(
    slots: &[Slot],
    row: &[usize],
    down: bool,
    flat: &[bool],
    follows: &[Option<Vec<usize>>],
    held_real: &[bool],
) -> Vec<(usize, f32, f32)> {
    row.iter()
        .map(|&slot| {
            let s = &slots[slot];
            let (near, far) = if down {
                (&s.preds, &s.succs)
            } else {
                (&s.succs, &s.preds)
            };
            let only = |list: &[usize]| -> Vec<usize> {
                match &follows[slot] {
                    Some(own) => list.iter().copied().filter(|n| own.contains(n)).collect(),
                    None => list.to_vec(),
                }
            };
            let (near, far) = (only(near), only(far));
            let neighbors = if near.is_empty() { &far } else { &near };
            let own = center(s);
            // The one point of a line from one rank of boxes to the next
            // heads for the boxes' middles, as the boxes did for each other
            // before the ranks were doubled; it moves onto its line later.
            let end = |n: &usize| slots[*n].real.is_some() || slots[*n].anchor.is_some();
            let short = s.real.is_none()
                && s.preds.len() == 1
                && s.succs.len() == 1
                && s.preds.iter().chain(&s.succs).all(end);
            let toward = |n: usize| {
                let other = &slots[n];
                let at = center(other);
                if s.real.is_some() || !flat[n] || short {
                    return at;
                }
                let reach =
                    (other.box_cross / 2.0 - PORT_CORNER.min(other.box_cross / 4.0)).max(0.0);
                own.clamp(at - reach, at + reach)
            };
            let (want, weight) = if neighbors.is_empty() {
                (own, 0.05)
            } else {
                // In upward passes, an unlabelled flat dead-end leaf can follow
                // its parent in the downward pass; pull toward it more gently so
                // adding a leaf box does not drag an established spine sideways
                // (REQ-002).
                let mut sum = 0.0;
                let mut total = 0.0;
                for &n in neighbors {
                    let soft = !down
                        && s.real.is_some()
                        && slots[n].pack_cross == 0.0
                        && dead_end_leaf(slots, held_real, n).is_some_and(|leaf| flat[leaf]);
                    let w = if soft { 0.25 } else { 1.0 };
                    sum += toward(n) * w;
                    total += w;
                }
                let weight = if s.real.is_none() { 2.0 } else { 1.0 };
                (sum / total, weight)
            };
            (slot, want - s.before - s.box_cross / 2.0, weight)
        })
        .collect()
}

/// Places every slot along the flow, the ranks `gaps` apart; where each
/// rank starts and ends.
pub(super) fn place_along(
    slots: &mut [Slot],
    rows: &[Vec<usize>],
    gaps: &[f32],
) -> Vec<(f32, f32)> {
    let mut bands = Vec::with_capacity(rows.len());
    let mut primary = 0.0;
    for (index, row) in rows.iter().enumerate() {
        let along = row
            .iter()
            .map(|&slot| slots[slot].box_along)
            .fold(0.0, f32::max);
        for &slot in row {
            slots[slot].primary = primary + (along - slots[slot].box_along) / 2.0;
        }
        bands.push((primary, primary + along));
        primary += along;
        if index + 1 < rows.len() {
            primary += gaps[index];
        }
    }
    bands
}

/// What [`tracks`] finds: each line's track in each gap it crosses, how
/// many tracks each gap holds, whether a line goes on into a box there,
/// and whether one arrives at the box before it (a line back up).
pub(super) struct Tracked {
    pub(super) tracks: Vec<Vec<usize>>,
    pub(super) counts: Vec<usize>,
    pub(super) into_box: Vec<bool>,
    pub(super) arrive: Vec<bool>,
}

/// For every forward edge, the track it runs across each gap on; and how
/// many tracks each gap needs. Only a drawn line that changes place across
/// the flow needs one; a hidden edge only ranks its ends. Lines moving the
/// same way take tracks in the order that keeps one from crossing another:
/// of two heading right, the one that ends further right runs first, and
/// of two that end together the one that starts nearer; to the left the
/// same, mirrored. Lines whose runs across lie apart, [`TRACK`] at least,
/// share a track: each takes the one after the last track of the lines
/// before it whose runs its own overlaps, so every two that overlap keep
/// that order and cross as they did, and a gap is as tall as the most
/// runs that overlap there (a dense diagram's gaps half as tall).
#[allow(clippy::too_many_arguments)]
pub(super) fn tracks(
    slots: &[Slot],
    edges: &[Edge],
    chains: &[Vec<usize>],
    ports: &[Ports],
    first: &[usize],
    jogs: &nest::Jogs,
    gaps: usize,
    back: &[bool],
) -> Tracked {
    let cross = |slot: usize, port: f32| center(&slots[slot]) + port;
    let mut tracks: Vec<Vec<usize>> = chains
        .iter()
        .map(|c| vec![0; c.len().saturating_sub(1)])
        .collect();
    // By gap: (edge, step, start, end) of each line that moves across; and
    // whether one of them goes on into a box there.
    let mut into_box = vec![false; gaps];
    let mut arrive = vec![false; gaps];
    let mut movers: Vec<Vec<(usize, usize, f32, f32)>> = vec![Vec::new(); gaps];
    for (index, chain) in chains.iter().enumerate() {
        if chain.len() < 2 || edges[index].hidden {
            continue;
        }
        let last = chain.len() - 1;
        for step in 0..last {
            let start = cross(
                chain[step],
                if step == 0 { ports[index].start } else { 0.0 },
            );
            // A line passing a frame's name heads beside it first.
            let end = match jogs.get(&(index, step)) {
                Some(way) => way[0].above,
                None => cross(
                    chain[step + 1],
                    if step + 1 == last {
                        ports[index].end
                    } else {
                        0.0
                    },
                ),
            };
            let gap = first[index] + step;
            if (end - start).abs() > 0.5 && gap < gaps {
                movers[gap].push((index, step, start, end));
                into_box[gap] |= step + 1 == last && slots[chain[last]].real.is_some();
                // A line back up runs from its source below to its target
                // above, its chain from the target down: its head is at
                // the box before its first gap. A forward line with a head
                // where it leaves (e.g. ArchiMate realization/inheritance
                // drawn upward) has a head at that same box too.
                // A step the line is straightened by is no bend.
                arrive[gap] |= step == 0
                    && (end - start).abs() >= straight::SNAP
                    && (back.get(index).is_some_and(|&b| b) || edges[index].departure != 0)
                    && slots[chain[0]].real.is_some();
            }
        }
    }
    let mut counts = vec![0; gaps];
    for (gap, mut lines) in movers.into_iter().enumerate() {
        lines.sort_by(|a, b| {
            let (right_a, right_b) = (a.3 > a.2, b.3 > b.2);
            right_b.cmp(&right_a).then_with(|| {
                if right_a {
                    b.3.total_cmp(&a.3).then(b.2.total_cmp(&a.2))
                } else {
                    a.3.total_cmp(&b.3).then(a.2.total_cmp(&b.2))
                }
            })
        });
        // The run of each line given a track so far, and its track.
        let mut runs: Vec<(f32, f32, usize)> = Vec::with_capacity(lines.len());
        for (index, step, start, end) in lines {
            let (low, high) = (start.min(end), start.max(end));
            let track = runs
                .iter()
                .filter(|run| run.0 < high + TRACK && low < run.1 + TRACK)
                .map(|run| run.2 + 1)
                .max()
                .unwrap_or(0);
            runs.push((low, high, track));
            tracks[index][step] = track;
            counts[gap] = counts[gap].max(track + 1);
        }
    }
    Tracked {
        tracks,
        counts,
        into_box,
        arrive,
    }
}

pub(super) fn row_width(slots: &[Slot], row: &[usize]) -> f32 {
    let mut width = 0.0;
    for (index, &slot) in row.iter().enumerate() {
        width += slots[slot].pack_cross;
        if let Some(&next) = row.get(index + 1) {
            width += gap(slots, slot, next);
        }
    }
    width
}

/// Between a label and the line beside it that is not its own, where two
/// lines run together.
pub(super) const LABEL_CLEAR: f32 = 8.0;

/// Between two neighbors of a rank whose lines run together into a box
/// met in the middle: nothing, but where a label lies between the two
/// lines, what keeps it off the one that is not its own. Without it the
/// label's words read on into the next label's.
pub(super) fn together(slots: &[Slot], a: usize, b: usize) -> f32 {
    let (a, b) = (&slots[a], &slots[b]);
    let after_a = a.real.is_none() && a.pack_cross > 0.0 && a.before == 0.0;
    let before_b = b.real.is_none() && b.before > 0.0;
    if after_a || before_b {
        LABEL_CLEAR
    } else {
        0.0
    }
}

/// Between two neighbors of a rank: less between two lines passing by,
/// none between two that run together into a box met in the middle.
pub(super) fn gap(slots: &[Slot], a: usize, b: usize) -> f32 {
    if slots[a].meets.is_some() && slots[a].meets == slots[b].meets {
        together(slots, a, b)
    } else if slots[a].real.is_none() && slots[b].real.is_none() {
        DUMMY_GAP
    } else {
        slots[a].gap.max(slots[b].gap)
    }
}

/// Moves the slots of every rank across the flow toward the slots they
/// connect to, keeping their order and gaps, so a line between two boxes
/// runs straight where it can. A few passes down and up; each fits one
/// rank by least squares under its order.
pub(super) fn straighten(
    slots: &mut [Slot],
    rows: &[Vec<usize>],
    held_real: &[bool],
    flat: &[bool],
) {
    for pass in 0..STRAIGHTEN_PASSES {
        let down = pass % 2 == 0;
        let ranks: Vec<usize> = if down {
            (1..rows.len()).collect()
        } else {
            (0..rows.len().saturating_sub(1)).rev().collect()
        };
        for rank in ranks {
            fit_row(slots, &rows[rank], down, held_real, flat);
        }
    }
    tuck_dead_ends_unframed(slots, rows, held_real);
}

pub(super) fn center(slot: &Slot) -> f32 {
    slot.cross + slot.before + slot.box_cross / 2.0
}

pub(super) fn dead_end_leaf(slots: &[Slot], held_real: &[bool], mut cur: usize) -> Option<usize> {
    let mut steps = 0usize;
    while slots[cur].real.is_none() && slots[cur].preds.len() == 1 && slots[cur].succs.len() == 1 {
        cur = slots[cur].succs[0];
        steps += 1;
        if steps > slots.len() {
            return None;
        }
    }
    let s = &slots[cur];
    let real = s.real?;
    (!held_real.get(real).copied().unwrap_or(false) && s.succs.is_empty() && s.preds.len() == 1)
        .then_some(cur)
}

/// Finds dead-end chains whose leaf stands stranded in empty room away from
/// its parent (`REQ-069`): far past the parent's reach, with open slack
/// toward the parent in its rank.
pub(super) fn collect_stranded_dead_chains(
    slots: &[Slot],
    rows: &[Vec<usize>],
    held_real: &[bool],
    min_sep: impl Fn(usize, usize) -> f32,
) -> Vec<Option<usize>> {
    let mut row_of = vec![None; slots.len()];
    for (r, row) in rows.iter().enumerate() {
        for (idx, &slot) in row.iter().enumerate() {
            row_of[slot] = Some((r, idx));
        }
    }
    let mut pred_of = vec![None; slots.len()];
    for (p, parent) in slots.iter().enumerate() {
        if parent.real.is_none() || parent.succs.len() < 2 {
            continue;
        }
        let has_continuing = parent
            .succs
            .iter()
            .any(|&n| dead_end_leaf(slots, held_real, n).is_none());
        if !has_continuing {
            continue;
        }
        let parent_c = center(parent);
        for &start in &parent.succs {
            let Some(leaf) = dead_end_leaf(slots, held_real, start) else {
                continue;
            };
            let leaf_c = center(&slots[leaf]);
            let reach =
                parent.box_cross / 2.0 + slots[leaf].box_cross / 2.0 + slots[leaf].gap * 1.5;
            if (leaf_c - parent_c).abs() <= reach {
                continue;
            }
            let Some((r, pos)) = row_of[leaf] else {
                continue;
            };
            let row = &rows[r];
            let slack = if leaf_c < parent_c {
                row.get(pos + 1).map_or(f32::INFINITY, |&next| {
                    slots[next].cross
                        - (slots[leaf].cross + slots[leaf].pack_cross + min_sep(leaf, next))
                })
            } else if pos > 0 {
                let prev_n = row[pos - 1];
                slots[leaf].cross
                    - (slots[prev_n].cross + slots[prev_n].pack_cross + min_sep(prev_n, leaf))
            } else {
                f32::INFINITY
            };
            if slack <= 4.0 {
                continue;
            }
            let mut prev = p;
            let mut cur = start;
            loop {
                pred_of[cur] = Some(prev);
                if slots[cur].real.is_some() {
                    break;
                }
                prev = cur;
                cur = slots[cur].succs[0];
            }
        }
    }
    pred_of
}

pub(super) fn tuck_dead_ends_unframed(slots: &mut [Slot], rows: &[Vec<usize>], held_real: &[bool]) {
    let pred_of = collect_stranded_dead_chains(slots, rows, held_real, |a, b| gap(slots, a, b));
    if pred_of.iter().all(Option::is_none) {
        return;
    }
    for row in rows.iter().skip(1) {
        if !row.iter().any(|&s| pred_of[s].is_some()) {
            continue;
        }
        let wants: Vec<(usize, f32, f32)> = row
            .iter()
            .map(|&slot| {
                let s = &slots[slot];
                match pred_of[slot] {
                    Some(prev) => (
                        slot,
                        center(&slots[prev]) - s.before - s.box_cross / 2.0,
                        1.0,
                    ),
                    None => (slot, s.cross, 5000.0),
                }
            })
            .collect();
        fit_to(slots, row, &wants);
    }
    for row in rows.iter().take(rows.len().saturating_sub(1)).skip(1).rev() {
        if !row
            .iter()
            .any(|&s| pred_of[s].is_some() && slots[s].real.is_none())
        {
            continue;
        }
        let wants: Vec<(usize, f32, f32)> = row
            .iter()
            .map(|&slot| {
                let s = &slots[slot];
                if pred_of[slot].is_some() && s.real.is_none() {
                    let next = s.succs[0];
                    (
                        slot,
                        center(&slots[next]) - s.before - s.box_cross / 2.0,
                        2.0,
                    )
                } else {
                    (slot, s.cross, 5000.0)
                }
            })
            .collect();
        fit_to(slots, row, &wants);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn tuck_dead_ends_framed(
    slots: &mut [Slot],
    rows: &[Vec<usize>],
    frames: &[Vec<usize>],
    tree: &nest::Tree,
    cross_gaps: &[(usize, usize, f32)],
    placer: &nest::Placer,
    borders: &mut [(f32, f32)],
    held_real: &[bool],
) {
    let pred_of = collect_stranded_dead_chains(slots, rows, held_real, |a, b| {
        nest::sep(slots, frames, tree, cross_gaps, a, b)
    });
    if pred_of.iter().all(Option::is_none) {
        return;
    }
    for row in rows.iter().skip(1) {
        if !row.iter().any(|&s| pred_of[s].is_some()) {
            continue;
        }
        let wants: Vec<(usize, f32, f32)> = row
            .iter()
            .map(|&slot| {
                let s = &slots[slot];
                match pred_of[slot] {
                    Some(prev) => (
                        slot,
                        center(&slots[prev]) - s.before - s.box_cross / 2.0,
                        1.0,
                    ),
                    None => (slot, s.cross, 5000.0),
                }
            })
            .collect();
        placer.fit(slots, borders, &wants);
    }
    for row in rows.iter().take(rows.len().saturating_sub(1)).skip(1).rev() {
        if !row
            .iter()
            .any(|&s| pred_of[s].is_some() && slots[s].real.is_none())
        {
            continue;
        }
        let wants: Vec<(usize, f32, f32)> = row
            .iter()
            .map(|&slot| {
                let s = &slots[slot];
                if pred_of[slot].is_some() && s.real.is_none() {
                    let next = s.succs[0];
                    (
                        slot,
                        center(&slots[next]) - s.before - s.box_cross / 2.0,
                        2.0,
                    )
                } else {
                    (slot, s.cross, 5000.0)
                }
            })
            .collect();
        placer.fit(slots, borders, &wants);
    }
}

/// Places `row` as near as its order allows to where its neighbors are:
/// those in the rank before it when going `down`, else those after. A
/// line passing through counts double, so long lines stay straight; a box
/// with no neighbor barely pulls, and wants to stay beside the box it
/// stands next to in its rank, so it goes where that one goes.
pub(super) fn fit_row(
    slots: &mut [Slot],
    row: &[usize],
    down: bool,
    held_real: &[bool],
    flat: &[bool],
) {
    let lone: Vec<bool> = row
        .iter()
        .map(|&slot| slots[slot].preds.is_empty() && slots[slot].succs.is_empty())
        .collect();
    let mut wants: Vec<(usize, f32, f32)> = row
        .iter()
        .map(|&slot| {
            let s = &slots[slot];
            let (near, far) = if down {
                (&s.preds, &s.succs)
            } else {
                (&s.succs, &s.preds)
            };
            let neighbors = if near.is_empty() { far } else { near };
            let (want, weight) = if neighbors.is_empty() {
                (center(s), 0.05)
            } else {
                let mut sum = 0.0;
                let mut total = 0.0;
                for &n in neighbors {
                    let soft = !down
                        && s.real.is_some()
                        && slots[n].pack_cross == 0.0
                        && dead_end_leaf(slots, held_real, n).is_some_and(|leaf| flat[leaf]);
                    let w = if soft { 0.25 } else { 1.0 };
                    sum += center(&slots[n]) * w;
                    total += w;
                }
                let weight = if s.real.is_none() { 2.0 } else { 1.0 };
                (sum / total, weight)
            };
            (slot, want - s.before - s.box_cross / 2.0, weight)
        })
        .collect();
    // After the box before it; those that lead the rank, before the
    // first box that has a neighbor.
    for index in 1..row.len() {
        if lone[index] {
            let before = row[index - 1];
            wants[index].1 =
                wants[index - 1].1 + slots[before].pack_cross + gap(slots, before, row[index]);
        }
    }
    if let Some(first) = lone.iter().position(|lone| !lone) {
        for index in (0..first).rev() {
            let slot = row[index];
            wants[index].1 =
                wants[index + 1].1 - slots[slot].pack_cross - gap(slots, slot, row[index + 1]);
        }
    }
    fit_to(slots, row, &wants);
}

/// Places `row` as near as its order and gaps allow to `wants`: for each
/// slot in turn, where the left of its packed room wants to lie, and how
/// much it pulls.
pub(super) fn fit_to(slots: &mut [Slot], row: &[usize], wants: &[(usize, f32, f32)]) {
    if wants.is_empty() {
        return;
    }
    let mut targets = Vec::with_capacity(row.len());
    let mut offset = 0.0;
    for (index, (&slot, &(_, want, weight))) in row.iter().zip(wants).enumerate() {
        targets.push((want - offset, weight));
        offset += slots[slot].pack_cross;
        if let Some(&next) = row.get(index + 1) {
            offset += gap(slots, slot, next);
        }
    }
    let fitted = monotone(&targets);
    let mut offset = 0.0;
    for (index, &slot) in row.iter().enumerate() {
        slots[slot].cross = fitted[index] + offset;
        offset += slots[slot].pack_cross;
        if let Some(&next) = row.get(index + 1) {
            offset += gap(slots, slot, next);
        }
    }
}

/// The non-decreasing values nearest to the weighted `targets`, by least
/// squares (pool adjacent violators).
pub(super) fn monotone(targets: &[(f32, f32)]) -> Vec<f32> {
    // Pooled runs: value, weight, length.
    let mut pools: Vec<(f32, f32, usize)> = Vec::with_capacity(targets.len());
    for &(value, weight) in targets {
        pools.push((value, weight, 1));
        while pools.len() >= 2 && pools[pools.len() - 2].0 > pools[pools.len() - 1].0 {
            let (v2, w2, n2) = pools.pop().unwrap_or_default();
            let (v1, w1, n1) = pools.pop().unwrap_or_default();
            let weight = w1 + w2;
            pools.push(((v1 * w1 + v2 * w2) / weight, weight, n1 + n2));
        }
    }
    pools
        .into_iter()
        .flat_map(|(value, _, len)| std::iter::repeat_n(value, len))
        .collect()
}

pub(super) fn rect_of(slots: &[Slot], real: usize, direction: Direction) -> Rect {
    let slot = slots.iter().find(|s| s.real == Some(real)).unwrap();
    match direction {
        Direction::Down => Rect {
            x: slot.cross + slot.before,
            y: slot.primary,
            w: slot.box_cross,
            h: slot.box_along,
        },
        Direction::Right => Rect {
            x: slot.primary,
            y: slot.cross + slot.before,
            w: slot.box_along,
            h: slot.box_cross,
        },
    }
}
