//! Port assignment along box faces, forward/orthogonal edge routing and
//! layout normalization.

use super::*;

/// Where a line meets the boxes at the two ends of its chain, across the
/// flow from the middle of each side.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Ports {
    pub(super) start: f32,
    pub(super) end: f32,
}

/// A line on one side of a slot, for [`ports`]: the edge, the slot at the
/// other end of its step, the box at the other end of the line, and the
/// slot it heads for.
pub(super) type Meeting = (usize, usize, usize, usize);

/// Where every line meets its boxes. The lines that meet one side of a
/// box share it in the order of their other ends, so none crosses another
/// there, [`PORT_STEP`] apart where the side is long enough; their labels
/// lie in the ranks between, not at the box. Each lies as near as that
/// order allows to where it heads: where the box at its other end is flat
/// too and the two overlap across the flow, the middle of the overlap, so
/// the line runs straight; otherwise the point facing its other end. A
/// circle or a diamond is met in the middle of its side; only lines
/// between the same two boxes lie side by side there. An ellipse whose
/// lines share its sides ([`Node::shares`]) is met as a flat box is, near
/// its middle. A few more passes
/// then move each end toward where the other end of its line lies, so a
/// pair squeezed onto a short side runs straight to a long one too.
pub(super) fn ports(
    nodes: &[Node],
    slots: &[Slot],
    chains: &[Vec<usize>],
    edges: &[Edge],
    labels: &[Option<usize>],
) -> Vec<Ports> {
    let mut ports = vec![Ports::default(); chains.len()];
    let flat: Vec<bool> = slots
        .iter()
        .map(|slot| slot.real.is_some_and(|real| nodes[real].flat))
        .collect();
    // An ellipse whose lines share the side that faces the flow.
    let shares: Vec<bool> = slots.iter().map(|slot| shared(nodes, slot)).collect();
    let sides = meetings(slots.len(), chains, edges, labels, |slot| {
        center(&slots[slot])
    });
    let steps: Vec<[Vec<f32>; 2]> = sides
        .iter()
        .zip(flat.iter().zip(&shares))
        .map(|(pair, (&flat, &shares))| {
            pair.each_ref()
                .map(|side| port_steps(side, flat || shares, slots, (chains, edges), labels))
        })
        .collect();
    // How far from its middle a line may meet each side.
    let reach: Vec<f32> = slots
        .iter()
        .zip(&flat)
        .map(|(slot, &flat)| {
            if flat {
                let along = slot.box_cross;
                (along / 2.0 - PORT_CORNER.min(along / 4.0)).max(0.0)
            } else if shared(nodes, slot) {
                share_reach(slot)
            } else {
                // Lines side by side on a circle or a diamond keep where
                // it is, so their ends move onto its outline.
                slot.box_cross * OUTLINE_REACH
            }
        })
        .collect();
    // Short sides first, which have the least room, so the long ones
    // follow them.
    let mut order: Vec<usize> = (0..slots.len())
        .filter(|&slot| slots[slot].real.is_some())
        .collect();
    order.sort_by(|&a, &b| slots[a].box_cross.total_cmp(&slots[b].box_cross));
    for pass in 0..PORT_PASSES {
        for &slot in &order {
            let own = center(&slots[slot]);
            for (end, side) in sides[slot].iter().enumerate() {
                // The lines leaving a box meet the side behind it, those
                // arriving the side ahead; where its outline is.
                let (face, far) = match end {
                    0 => (Face::Behind, Face::Ahead),
                    _ => (Face::Ahead, Face::Behind),
                };
                let (mid, half) = outline(nodes, &slots[slot], face).unwrap_or((0.0, reach[slot]));
                let wants: Vec<f32> = side
                    .iter()
                    .map(|&(index, .., other)| {
                        let far_flat = flat[other];
                        let at = center(&slots[other]);
                        if !flat[slot] && !shares[slot] {
                            0.0
                        } else if !far_flat {
                            at - own
                        } else if pass > 0 {
                            // Where the other end lies now.
                            let there = if end == 0 {
                                ports[index].end
                            } else {
                                ports[index].start
                            };
                            at + there - own
                        } else {
                            let (there, reach) =
                                outline(nodes, &slots[other], far).unwrap_or((0.0, reach[other]));
                            let (lo, hi) = (
                                (own + mid - half).max(at + there - reach),
                                (own + mid + half).min(at + there + reach),
                            );
                            if lo <= hi {
                                ((own + at) / 2.0).clamp(lo, hi) - own
                            } else {
                                at - own
                            }
                        }
                    })
                    .map(|want| want - mid)
                    .collect();
                let offsets = share(&wants, &steps[slot][end], half)
                    .into_iter()
                    .map(|offset| offset + mid);
                for (&(index, ..), offset) in side.iter().zip(offsets) {
                    if end == 0 {
                        ports[index].start = offset;
                    } else {
                        ports[index].end = offset;
                    }
                }
            }
        }
    }
    ports
}

/// Where side `face` of the box in `slot` holds its outline, where that
/// does not run the side's whole length ([`Short`]): its middle, from the
/// middle of the box across the flow, and how far from it a line may
/// meet it, its corners kept.
pub(super) fn outline(nodes: &[Node], slot: &Slot, face: Face) -> Option<(f32, f32)> {
    let short = slot.real.and_then(|real| nodes[real].short)?;
    let half = slot.box_cross / 2.0;
    let (low, high) = Short::span(Some(short), face, (-half, half));
    if (low, high) == (-half, half) {
        return None;
    }
    let length = high - low;
    let reach = (length / 2.0 - PORT_CORNER.min(length / 4.0)).max(0.0);
    Some(((low + high) / 2.0, reach))
}

/// The room of the labels that lie between two lines side by side, the
/// line `first` before the line `second` across the flow, with what keeps
/// each off the line that is not its own; nothing where no label lies
/// between them.
pub(super) fn label_between(
    slots: &[Slot],
    chains: &[Vec<usize>],
    labels: &[Option<usize>],
    first: usize,
    second: usize,
) -> f32 {
    let point = |index: usize| labels[index].map(|at| &slots[chains[index][at]]);
    let after = point(first)
        .filter(|slot| slot.before == 0.0)
        .map_or(0.0, |slot| slot.pack_cross);
    let before = point(second).map_or(0.0, |slot| slot.before);
    if after + before > 0.0 {
        after + before + LABEL_CLEAR
    } else {
        0.0
    }
}

/// Widens each box with flat sides to what the lines on one side of it
/// need, where labels lie between lines that run side by side to the same
/// box: [`PORT_STEP`] between two lines, the label's room where one lies
/// between them, and the corners. A box too narrow for that would squeeze
/// its lines together, and a line would bend around the label just before
/// its arrowhead. Once the ranks are ordered and the labels have their
/// sides, before anything is placed.
pub(super) fn room_for_labels(
    nodes: &[Node],
    slots: &mut [Slot],
    rows: &[Vec<usize>],
    chains: &[Vec<usize>],
    edges: &[Edge],
    labels: &[Option<usize>],
) {
    // Nothing is placed yet: a point lies where it stands in its rank.
    let mut place = vec![0.0; slots.len()];
    for row in rows {
        for (at, &slot) in row.iter().enumerate() {
            place[slot] = at as f32;
        }
    }
    let sides = meetings(slots.len(), chains, edges, labels, |slot| place[slot]);
    for (slot, pair) in sides.iter().enumerate() {
        // A circle or a diamond is met wherever its lines ask.
        if !slots[slot].real.is_some_and(|real| nodes[real].flat) {
            continue;
        }
        let mut need: f32 = 0.0;
        for (side, face) in pair.iter().zip([Face::Behind, Face::Ahead]) {
            let steps = port_steps(side, true, slots, (chains, edges), labels);
            // A side whose outline is short needs what it lacks too.
            let lacks = slots[slot]
                .real
                .and_then(|real| nodes[real].short)
                .filter(|short| short.side == face)
                .map_or(0.0, |short| short.start + short.end);
            if steps.iter().any(|&step| step > PORT_STEP) || lacks > 0.0 {
                need = need.max(steps.iter().sum::<f32>() + 2.0 * PORT_CORNER + lacks);
            }
        }
        let more = need - slots[slot].box_cross;
        if more > 0.0 {
            slots[slot].box_cross += more;
            slots[slot].pack_cross += more;
        }
    }
}

/// At each slot, the lines leaving it and those arriving: (edge, the slot
/// at the other end of the step, the box at the other end of the line, the
/// slot it heads for), in the order of the other ends of the steps, each
/// where `at` says it lies. A line from one rank of boxes to the next with
/// no label heads for the box at its other end, as if the point between
/// were not there; that point moves onto the line afterwards
/// ([`point_wants`]). One reading for [`ports`] and for the room they
/// need ([`room_for_labels`]).
pub(super) fn meetings(
    slots: usize,
    chains: &[Vec<usize>],
    edges: &[Edge],
    labels: &[Option<usize>],
    at: impl Fn(usize) -> f32,
) -> Vec<[Vec<Meeting>; 2]> {
    let mut sides: Vec<[Vec<Meeting>; 2]> = (0..slots).map(|_| Default::default()).collect();
    for (index, chain) in chains.iter().enumerate() {
        if chain.len() < 2 || edges[index].hidden {
            continue;
        }
        let last = chain.len() - 1;
        let plain = chain.len() == 3 && labels[index].is_none();
        let (ahead, behind) = if plain {
            (chain[last], chain[0])
        } else {
            (chain[1], chain[last - 1])
        };
        sides[chain[0]][0].push((index, chain[1], chain[last], ahead));
        sides[chain[last]][1].push((index, chain[last - 1], chain[0], behind));
    }
    for side in sides.iter_mut().flatten() {
        side.sort_by(|a, b| at(a.1).total_cmp(&at(b.1)).then(a.0.cmp(&b.0)));
    }
    sides
}

/// How far from the middle of a side, of the side's length, lines side by
/// side on a circle or a diamond may meet it, and the lines that share a
/// use case's ellipse.
pub(super) const OUTLINE_REACH: f32 = 0.3;
/// The same for a use case's narrow end that faces the flow (left to
/// right): its outline stands near upright only around its middle, and a
/// line further off would graze it with its head.
pub(super) const NARROW_REACH: f32 = 0.15;

/// How far from its middle a line may meet the side of the box in `slot`
/// that faces the flow, where its lines share it ([`shared`]).
pub(super) fn share_reach(slot: &Slot) -> f32 {
    match slot.box_cross >= slot.box_along {
        true => slot.box_cross * OUTLINE_REACH,
        false => slot.box_cross * NARROW_REACH,
    }
}

/// Whether the lines of the box in `slot` share the side that faces the
/// flow as they share a flat box's ([`Node::shares`]), each heading for
/// its other end: a use case's long side near its middle, and its narrow
/// end closer to it ([`share_reach`]), so no two heads lie on one another
/// in one point.
pub(super) fn shared(nodes: &[Node], slot: &Slot) -> bool {
    slot.real.is_some_and(|real| nodes[real].shares) && share_reach(slot) >= PORT_STEP / 4.0
}

/// How far apart the neighbors on `side` of a box keep. On a circle or a
/// diamond (not `flat`), lines to other boxes meet in the middle unless
/// lines side by side would cross them. Lines with a mark at an end (a
/// circle against the box) keep its width apart and some air.
pub(super) fn port_steps(
    side: &[Meeting],
    flat: bool,
    slots: &[Slot],
    (chains, edges): (&[Vec<usize>], &[Edge]),
    labels: &[Option<usize>],
) -> Vec<f32> {
    let paired = side.windows(2).any(|lines| lines[0].2 == lines[1].2);
    let mark = |meeting: &Meeting| f32::from(edges[meeting.0].mark);
    side.windows(2)
        .map(|lines| {
            let step = match (flat, lines[0].2 == lines[1].2) {
                // Side by side between the same two boxes, with a label
                // between them: its room, so both run straight past it.
                (_, true) => {
                    PORT_STEP.max(label_between(slots, chains, labels, lines[0].0, lines[1].0))
                }
                (true, false) => PORT_STEP,
                (false, false) if paired => PORT_STEP / 2.0,
                (false, false) => 0.0,
            };
            let marks = (mark(&lines[0]) + mark(&lines[1])) / 2.0;
            match marks > 0.0 && (flat || paired) {
                true => step.max(marks + MARK_AIR),
                false => step,
            }
        })
        .collect()
}

/// The air between two marks side by side at a box ([`port_steps`]).
pub(super) const MARK_AIR: f32 = 6.0;

/// Offsets from `-half` to `half` for lines along a side, in the order
/// given: at least `steps` apart (squeezed where the side is too short),
/// and as near to `wants` as that allows (least squares).
pub(super) fn share(wants: &[f32], steps: &[f32], half: f32) -> Vec<f32> {
    let total: f32 = steps.iter().sum();
    let squeeze = if total > 2.0 * half {
        2.0 * half / total
    } else {
        1.0
    };
    let mut before = Vec::with_capacity(wants.len());
    let mut sum = 0.0;
    for at in 0..wants.len() {
        before.push(sum);
        sum += steps.get(at).copied().unwrap_or(0.0) * squeeze;
    }
    let targets: Vec<(f32, f32)> = wants
        .iter()
        .zip(&before)
        .map(|(&want, &before)| (want.clamp(-half, half) - before, 1.0))
        .collect();
    monotone(&targets)
        .into_iter()
        .zip(&before)
        .map(|(value, &before)| {
            (value + before)
                .max(before - half)
                .min(half - (sum - before))
        })
        .collect()
}

/// Where a line passes the name of a frame it comes into from above, in
/// the gap after rank `step` of its chain: it comes down `beside` the
/// name and turns back to where it heads at height `y`.
pub(super) struct Pass {
    pub(super) step: usize,
    pub(super) beside: f32,
    pub(super) back: f32,
    pub(super) y: f32,
}

/// Along the chain, bending in each gap at `bends`, a little past the rank
/// before it and on the line's track; `ports` moves the ends across the
/// flow.
pub(super) fn forward_route(
    chain: &[usize],
    slots: &[Slot],
    ends: &[Option<Rect>],
    (bends, passes): (&[f32], &[Pass]),
    ports: Ports,
    direction: Direction,
) -> Vec<(f32, f32)> {
    if chain.len() < 2 {
        return Vec::new();
    }
    let across = |(x, y): (f32, f32), by: f32| match direction {
        Direction::Down => (x + by, y),
        Direction::Right => (x, y + by),
    };
    let point = |index: usize| {
        let slot = &slots[chain[index]];
        match ends[chain[index]] {
            Some(rect) if index == 0 => across(exit_point(rect, direction), ports.start),
            Some(rect) => across(entry_point(rect, direction), ports.end),
            // A dummy is a point the edge passes through, beside its label
            // if it has one.
            None => match direction {
                Direction::Down => (center(slot), slot.primary),
                Direction::Right => (slot.primary, center(slot)),
            },
        }
    };
    let mut points = vec![point(0)];
    for (step, &bend) in bends.iter().enumerate().take(chain.len() - 1) {
        let next = point(step + 1);
        let prev = points[points.len() - 1];
        let way: Vec<&Pass> = passes.iter().filter(|pass| pass.step == step).collect();
        // Beside the name of a frame it comes into, then back below it.
        let heading = way.first().map_or(next.0, |pass| pass.beside);
        match direction {
            Direction::Down => {
                points.push((prev.0, bend));
                points.push((heading, bend));
                for pass in &way {
                    points.push((pass.beside, pass.y));
                    points.push((pass.back, pass.y));
                }
            }
            Direction::Right => {
                points.push((bend, prev.1));
                points.push((bend, next.1));
            }
        }
        points.push(next);
    }
    simplify(points)
}

pub(super) fn exit_point(rect: Rect, direction: Direction) -> (f32, f32) {
    match direction {
        Direction::Down => (rect.cx(), rect.bottom()),
        Direction::Right => (rect.right(), rect.cy()),
    }
}

pub(super) fn entry_point(rect: Rect, direction: Direction) -> (f32, f32) {
    match direction {
        Direction::Down => (rect.cx(), rect.y),
        Direction::Right => (rect.x, rect.cy()),
    }
}

pub(super) fn orthogonal(points: &[(f32, f32)], direction: Direction) -> Vec<(f32, f32)> {
    let mut out = Vec::with_capacity(points.len() * 2);
    for (index, &point) in points.iter().enumerate() {
        if index == 0 {
            out.push(point);
            continue;
        }
        let prev = *out.last().unwrap();
        if (prev.0 - point.0).abs() > 0.01 && (prev.1 - point.1).abs() > 0.01 {
            match direction {
                Direction::Down => {
                    let y = (prev.1 + point.1) / 2.0;
                    out.push((prev.0, y));
                    out.push((point.0, y));
                }
                Direction::Right => {
                    let x = (prev.0 + point.0) / 2.0;
                    out.push((x, prev.1));
                    out.push((x, point.1));
                }
            }
        }
        if out.last() != Some(&point) {
            out.push(point);
        }
    }
    simplify(out)
}

/// Drops a point that sits on the straight line between its neighbors.
pub(super) fn simplify(points: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(points.len());
    for point in points {
        while out.len() >= 2 && between(out[out.len() - 2], out[out.len() - 1], point) {
            out.pop();
        }
        if out.last() != Some(&point) {
            out.push(point);
        }
    }
    out
}

pub(super) fn between(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let vertical = (a.0 - b.0).abs() < 0.01 && (b.0 - c.0).abs() < 0.01;
    let horizontal = (a.1 - b.1).abs() < 0.01 && (b.1 - c.1).abs() < 0.01;
    if vertical {
        (b.1 - a.1) * (c.1 - b.1) >= -0.01 && (a.1 - c.1).abs() > 0.01
    } else if horizontal {
        (b.0 - a.0) * (c.0 - b.0) >= -0.01 && (a.0 - c.0).abs() > 0.01
    } else {
        false
    }
}

/// Beside a self-loop, on its far side by default, or on the opposite
/// side (`label_before == Some(true)`) clear of the box.
pub(super) fn loop_label(points: &[(f32, f32)], edge: &Edge, direction: Direction) -> (f32, f32) {
    if edge.label_width == 0.0 && edge.label_height == 0.0 || points.len() < 2 {
        return (0.0, 0.0);
    }
    let mid_x = points.iter().map(|p| p.0).sum::<f32>() / points.len() as f32;
    let mid_y = points.iter().map(|p| p.1).sum::<f32>() / points.len() as f32;
    let min_x = points.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
    let far_x = points.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
    let min_y = points.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
    let far_y = points.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
    match (direction, edge.label_before) {
        (Direction::Down, Some(true)) => (min_x + 2.0, min_y - edge.label_height - LOOP_WORDS),
        (Direction::Down, _) => (far_x + LOOP_WORDS, mid_y - edge.label_height / 2.0),
        (Direction::Right, Some(true)) => (min_x - edge.label_width - LOOP_WORDS, min_y + 2.0),
        (Direction::Right, _) => (mid_x - edge.label_width / 2.0, far_y + LOOP_WORDS),
    }
}

pub(super) fn normalize(
    mut nodes: Vec<Rect>,
    mut routes: Vec<Route>,
    mut frames: Vec<Rect>,
    kept: &[Rect],
) -> Layout {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut grow = |x: f32, y: f32| {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    };
    for rect in nodes.iter().chain(&frames).chain(kept) {
        grow(rect.x, rect.y);
        grow(rect.right(), rect.bottom());
    }
    for route in &routes {
        for &(x, y) in &route.points {
            grow(x, y);
        }
        if route.label_width > 0.0 || route.label_height > 0.0 {
            grow(route.label_at.0, route.label_at.1);
            grow(
                route.label_at.0 + route.label_width,
                route.label_at.1 + route.label_height,
            );
        }
    }
    if !min_x.is_finite() {
        return Layout {
            nodes,
            routes,
            frames,
            width: 0.0,
            height: 0.0,
            unheld: Vec::new(),
        };
    }
    let (dx, dy) = (-min_x, -min_y);
    for rect in nodes.iter_mut().chain(&mut frames) {
        rect.x += dx;
        rect.y += dy;
    }
    for route in &mut routes {
        for point in &mut route.points {
            point.0 += dx;
            point.1 += dy;
        }
        route.label_at.0 += dx;
        route.label_at.1 += dy;
    }
    Layout {
        nodes,
        routes,
        frames,
        width: max_x + dx,
        height: max_y + dy,
        unheld: Vec::new(),
    }
}
