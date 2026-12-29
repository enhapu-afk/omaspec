//! Obstacle-avoiding orthogonal channel router for `@startflow` wires.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use super::route::simplify;
use super::*;

type Point = (f32, f32);
type Routed = (Vec<Point>, Point);

pub(super) struct WireSpec {
    pub(super) from: (f32, f32),
    pub(super) to: (f32, f32),
    pub(super) from_i: usize,
    pub(super) to_i: usize,
    pub(super) bump: f32,
    pub(super) lane: usize,
    pub(super) lanes: usize,
    pub(super) spine: Option<f32>,
}

/// Routes every wire orthogonally around all obstacles, preferring direct
/// obstacle-free links first and then choosing the channel with the fewest
/// crossings and overlaps for detours and backward wires.
pub(super) fn route_all(
    specs: &[WireSpec],
    rects: &[graph::Rect],
    gutter: f32,
) -> Vec<Vec<(f32, f32)>> {
    let mut results: Vec<Option<Vec<(f32, f32)>>> = vec![None; specs.len()];
    let mut routed: Vec<Routed> = Vec::with_capacity(specs.len());

    // Pass 1: self-loops and clean direct forward links that hit no obstacle.
    for (index, spec) in specs.iter().enumerate() {
        if spec.from_i == spec.to_i && spec.from_i != BOUNDARY {
            let Some(&rect) = rects.get(spec.from_i) else {
                continue;
            };
            let right = rect.x + rect.w + FORK + spec.bump;
            let left = rect.x - FORK - spec.bump;
            let y = rect.y - 16.0 - spec.bump;
            let pts = simplify(vec![
                spec.from,
                (right, spec.from.1),
                (right, y),
                (left, y),
                (left, spec.to.1),
                spec.to,
            ]);
            if !path_hits_obstacles(&pts, rects, spec.from_i, spec.to_i) {
                routed.push((pts.clone(), spec.from));
                results[index] = Some(pts);
            }
            continue;
        }
        if let Some(pts) = try_direct(spec, rects, &routed) {
            routed.push((pts.clone(), spec.from));
            results[index] = Some(pts);
        }
    }

    // Pass 2: detours around obstacles and backward wires, picking the
    // channel with the fewest crossings against all already-routed wires.
    let mut deferred: Vec<usize> = (0..specs.len()).filter(|&i| results[i].is_none()).collect();
    deferred.sort_by(|&a, &b| {
        let da = (specs[a].to.0 - specs[a].from.0).abs() + (specs[a].to.1 - specs[a].from.1).abs();
        let db = (specs[b].to.0 - specs[b].from.0).abs() + (specs[b].to.1 - specs[b].from.1).abs();
        da.total_cmp(&db)
    });
    for index in deferred {
        let spec = &specs[index];
        let pts = route_detour(spec, rects, gutter, &routed);
        routed.push((pts.clone(), spec.from));
        results[index] = Some(pts);
    }

    results
        .into_iter()
        .map(|pts| pts.expect("every wire was routed"))
        .collect()
}

fn try_direct(
    spec: &WireSpec,
    rects: &[graph::Rect],
    routed: &[Routed],
) -> Option<Vec<(f32, f32)>> {
    if spec.to.0 <= spec.from.0 + FORK {
        return None;
    }
    let gap_left = spec.from.0 + 6.0;
    let gap_right = spec.to.0 - 6.0;
    if gap_right <= gap_left {
        return None;
    }
    if (spec.from.1 - spec.to.1).abs() < 0.5 {
        let pts = vec![spec.from, spec.to];
        if !path_hits_obstacles(&pts, rects, spec.from_i, spec.to_i) {
            return Some(pts);
        }
        return None;
    }
    let mid = if let Some(spine) = spec.spine {
        spine.clamp(gap_left, gap_right)
    } else if spec.lanes <= 1 {
        ((spec.from.0 + spec.to.0) / 2.0 + spec.bump).clamp(gap_left, gap_right)
    } else {
        let span = gap_right - gap_left;
        gap_left + span * (spec.lane as f32 + 0.5) / spec.lanes as f32
    };
    let pts = simplify(vec![
        spec.from,
        (mid, spec.from.1),
        (mid, spec.to.1),
        spec.to,
    ]);
    if path_hits_obstacles(&pts, rects, spec.from_i, spec.to_i) {
        return None;
    }
    let (_, overlap, _) = wire_interactions(&pts, spec.from, routed);
    if overlap > 0.5 {
        return None;
    }
    Some(pts)
}

fn route_detour(
    spec: &WireSpec,
    rects: &[graph::Rect],
    gutter: f32,
    routed: &[Routed],
) -> Vec<(f32, f32)> {
    let x_exits = exit_candidates(spec, rects);
    let x_enters = enter_candidates(spec, rects);
    let y_chans = horizontal_channels(spec, rects, gutter, routed);

    let mut best: Option<(f32, Vec<(f32, f32)>)> = None;
    for &x_exit in &x_exits {
        for &x_enter in &x_enters {
            for &y_chan in &y_chans {
                let pts = simplify(vec![
                    spec.from,
                    (x_exit, spec.from.1),
                    (x_exit, y_chan),
                    (x_enter, y_chan),
                    (x_enter, spec.to.1),
                    spec.to,
                ]);
                if path_hits_obstacles(&pts, rects, spec.from_i, spec.to_i) {
                    continue;
                }
                let score = path_score(&pts, spec, routed);
                if best.as_ref().is_none_or(|(b, _)| score < *b) {
                    best = Some((score, pts));
                }
            }
        }
    }
    if let Some((_, pts)) = best {
        return pts;
    }
    if let Some(pts) = route_grid_astar(spec, rects, gutter, routed) {
        return pts;
    }
    let y = gutter - spec.bump;
    simplify(vec![
        spec.from,
        (spec.from.0 + 12.0, spec.from.1),
        (spec.from.0 + 12.0, y),
        (spec.to.0 - 12.0, y),
        (spec.to.0 - 12.0, spec.to.1),
        spec.to,
    ])
}

fn exit_candidates(spec: &WireSpec, rects: &[graph::Rect]) -> Vec<f32> {
    let mut xs = Vec::new();
    if let Some(spine) = spec.spine
        && spine > spec.from.0 + 4.0
    {
        xs.push(spine);
    }
    let next_left = rects
        .iter()
        .enumerate()
        .filter(|&(i, r)| i != spec.from_i && r.x > spec.from.0 + 1.0)
        .map(|(_, r)| r.x)
        .fold(f32::INFINITY, f32::min);
    if next_left.is_finite() && next_left > spec.from.0 + 12.0 {
        let mid = (spec.from.0 + next_left) / 2.0;
        xs.push(mid);
        if mid - spec.from.0 >= 14.0 {
            xs.push(spec.from.0 + 8.0);
            xs.push(next_left - 8.0);
        }
    }
    for offset in [12.0, 8.0, 16.0, 20.0] {
        xs.push(spec.from.0 + offset);
    }
    dedup_coords(xs, 2.0)
}

fn enter_candidates(spec: &WireSpec, rects: &[graph::Rect]) -> Vec<f32> {
    let mut xs = Vec::new();
    let prev_right = rects
        .iter()
        .enumerate()
        .filter(|&(i, r)| i != spec.to_i && r.x + r.w < spec.to.0 - 1.0)
        .map(|(_, r)| r.x + r.w)
        .fold(f32::NEG_INFINITY, f32::max);
    if prev_right.is_finite() && spec.to.0 > prev_right + 14.0 {
        let mid = (prev_right + spec.to.0) / 2.0;
        if spec.to.0 - mid >= 10.0 {
            xs.push(mid);
        }
        if prev_right + 8.0 <= spec.to.0 - 10.0 {
            xs.push(prev_right + 8.0);
        }
    }
    for offset in [12.0, 10.0, 16.0, 20.0] {
        xs.push(spec.to.0 - offset);
    }
    dedup_coords(xs, 2.0)
}

fn horizontal_channels(
    spec: &WireSpec,
    rects: &[graph::Rect],
    gutter: f32,
    routed: &[Routed],
) -> Vec<f32> {
    let mut ys = vec![spec.from.1, spec.to.1];
    let min_y = rects.iter().map(|r| r.y).fold(f32::INFINITY, f32::min);
    let max_y = rects
        .iter()
        .map(|r| r.y + r.h)
        .fold(f32::NEG_INFINITY, f32::max);
    let top_base = if min_y.is_finite() {
        gutter.min(min_y - GUTTER)
    } else {
        gutter
    };
    let bot_base = if max_y.is_finite() {
        max_y + GUTTER
    } else {
        spec.from.1.max(spec.to.1) + GUTTER
    };
    for step in 0..8 {
        ys.push(top_base - step as f32 * FORK);
        ys.push(bot_base + step as f32 * FORK);
    }
    let span_left = spec.from.0.min(spec.to.0) - 24.0;
    let span_right = spec.from.0.max(spec.to.0) + 24.0;
    let mut intervals: Vec<(f32, f32)> = rects
        .iter()
        .filter(|r| r.x + r.w + BOX_PAD > span_left && r.x - BOX_PAD < span_right)
        .map(|r| (r.y - BOX_PAD, r.y + r.h + BOX_PAD))
        .collect();
    intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f32, f32)> = Vec::new();
    for (top, bot) in intervals {
        if let Some(last) = merged.last_mut()
            && top <= last.1 + 1.0
        {
            last.1 = last.1.max(bot);
            continue;
        }
        merged.push((top, bot));
    }
    if let Some(&(first_top, _)) = merged.first() {
        ys.push(first_top - 10.0);
        ys.push(first_top - 18.0);
    }
    if let Some(&(_, last_bot)) = merged.last() {
        ys.push(last_bot + 10.0);
        ys.push(last_bot + 18.0);
    }
    for pair in merged.windows(2) {
        let gap_top = pair[0].1;
        let gap_bot = pair[1].0;
        let span = gap_bot - gap_top;
        if span >= 6.0 {
            ys.push((gap_top + gap_bot) / 2.0);
        }
        if span >= 16.0 {
            // Cap lanes per gap so huge vertical gaps in sparse or fuzzed
            // diagrams never explode the channel set.
            let inner = (gap_bot - 6.0) - (gap_top + 6.0);
            let step = (inner / 7.0).max(FORK);
            let mut y = gap_top + 6.0;
            for _ in 0..8 {
                if y > gap_bot - 6.0 + 0.1 {
                    break;
                }
                ys.push(y);
                y += step;
            }
            ys.push(gap_bot - 6.0);
        }
    }
    for (wire, _) in routed {
        for pair in wire.windows(2) {
            if (pair[0].1 - pair[1].1).abs() < 0.5 && (pair[0].0 - pair[1].0).abs() > 20.0 {
                ys.push(pair[0].1 - FORK);
                ys.push(pair[0].1 + FORK);
            }
        }
    }
    let mut ys = dedup_coords_keeping(ys, 1.5, &[spec.from.1, spec.to.1]);
    // Keep total horizontal channels bounded for large diagrams while always
    // retaining the endpoint ys and top/bottom gutters.
    const MAX_Y_CHANS: usize = 64;
    if ys.len() > MAX_Y_CHANS {
        let must = [spec.from.1, spec.to.1, top_base, bot_base];
        let mid_y = (spec.from.1 + spec.to.1) * 0.5;
        ys.sort_by(|a, b| {
            let ma = must.iter().any(|m| (a - m).abs() < 0.5);
            let mb = must.iter().any(|m| (b - m).abs() < 0.5);
            mb.cmp(&ma)
                .then_with(|| (a - mid_y).abs().total_cmp(&(b - mid_y).abs()))
        });
        ys.truncate(MAX_Y_CHANS);
        ys.sort_by(|a, b| a.total_cmp(b));
    }
    ys
}

fn dedup_coords(mut coords: Vec<f32>, tol: f32) -> Vec<f32> {
    coords.retain(|v| v.is_finite());
    coords.sort_by(|a, b| a.total_cmp(b));
    let mut out: Vec<f32> = Vec::with_capacity(coords.len());
    for v in coords {
        if out.last().is_some_and(|prev| (v - *prev).abs() < tol) {
            continue;
        }
        out.push(v);
    }
    out
}

/// Like [`dedup_coords`], but guarantees every finite coordinate in `keep`
/// appears verbatim so endpoints stay strictly axis-aligned.
fn dedup_coords_keeping(mut coords: Vec<f32>, tol: f32, keep: &[f32]) -> Vec<f32> {
    coords.retain(|v| v.is_finite());
    coords.retain(|v| !keep.iter().any(|k| k.is_finite() && (v - k).abs() < tol));
    let mut out = dedup_coords(coords, tol);
    for &k in keep {
        if k.is_finite() && !out.iter().any(|v| (v - k).abs() < 0.01) {
            out.push(k);
        }
    }
    out.sort_by(|a, b| a.total_cmp(b));
    out
}

fn path_score(pts: &[(f32, f32)], spec: &WireSpec, routed: &[Routed]) -> f32 {
    let (crossings, overlap, near_parallel) = wire_interactions(pts, spec.from, routed);
    let bends = pts.len().saturating_sub(2) as f32;
    let length: f32 = pts
        .windows(2)
        .map(|p| (p[1].0 - p[0].0).abs() + (p[1].1 - p[0].1).abs())
        .sum();
    let spine_penalty = match spec.spine {
        Some(spine) if pts.len() >= 2 && (pts[1].0 - spine).abs() < 0.5 => 0.0,
        Some(_) => 15.0,
        None => 0.0,
    };
    overlap * 500.0
        + crossings as f32 * 1000.0
        + near_parallel * 120.0
        + bends * 20.0
        + spine_penalty
        + length
}

/// `(proper crossings, collinear overlap length, near-parallel overlap count)`
/// against all already-routed wires. Branches sharing the exact same source
/// pin may share their stem without overlap penalty.
fn wire_interactions(
    pts: &[(f32, f32)],
    from_pin: (f32, f32),
    routed: &[Routed],
) -> (usize, f32, f32) {
    let mut crossings = 0usize;
    let mut overlap = 0.0f32;
    let mut near = 0.0f32;
    for (other, other_from) in routed {
        let same_net =
            (from_pin.0 - other_from.0).abs() < 0.5 && (from_pin.1 - other_from.1).abs() < 0.5;
        for s1 in pts.windows(2) {
            let (a, b) = (s1[0], s1[1]);
            let h1 = (a.1 - b.1).abs() < 0.25;
            let v1 = (a.0 - b.0).abs() < 0.25;
            for s2 in other.windows(2) {
                let (c, d) = (s2[0], s2[1]);
                let h2 = (c.1 - d.1).abs() < 0.25;
                let v2 = (c.0 - d.0).abs() < 0.25;
                if h1 && v2 {
                    let (hx0, hx1) = (a.0.min(b.0), a.0.max(b.0));
                    let (vy0, vy1) = (c.1.min(d.1), c.1.max(d.1));
                    if c.0 > hx0 + 0.25 && c.0 < hx1 - 0.25 && a.1 > vy0 + 0.25 && a.1 < vy1 - 0.25
                    {
                        crossings += 1;
                    }
                } else if v1 && h2 {
                    let (vx, vy0, vy1) = (a.0, a.1.min(b.1), a.1.max(b.1));
                    let (hy, hx0, hx1) = (c.1, c.0.min(d.0), c.0.max(d.0));
                    if vx > hx0 + 0.25 && vx < hx1 - 0.25 && hy > vy0 + 0.25 && hy < vy1 - 0.25 {
                        crossings += 1;
                    }
                } else if !same_net && h1 && h2 {
                    let dist = (a.1 - c.1).abs();
                    let span = a.0.max(b.0).min(c.0.max(d.0)) - a.0.min(b.0).max(c.0.min(d.0));
                    if span > 0.5 {
                        if dist < 0.5 {
                            overlap += span;
                        } else if dist < FORK - 0.5 {
                            near += 1.0;
                        }
                    }
                } else if !same_net && v1 && v2 {
                    let dist = (a.0 - c.0).abs();
                    let span = a.1.max(b.1).min(c.1.max(d.1)) - a.1.min(b.1).max(c.1.min(d.1));
                    if span > 0.5 {
                        if dist < 0.5 {
                            overlap += span;
                        } else if dist < FORK - 0.5 {
                            near += 1.0;
                        }
                    }
                }
            }
        }
    }
    (crossings, overlap, near)
}

fn path_hits_obstacles(
    pts: &[(f32, f32)],
    rects: &[graph::Rect],
    from_i: usize,
    to_i: usize,
) -> bool {
    pts.windows(2)
        .any(|seg| segment_hits_obstacles(seg[0], seg[1], rects, from_i, to_i))
}

fn segment_hits_obstacles(
    a: (f32, f32),
    b: (f32, f32),
    rects: &[graph::Rect],
    from_i: usize,
    to_i: usize,
) -> bool {
    rects.iter().enumerate().any(|(index, rect)| {
        let pad = if index == from_i || index == to_i {
            -0.5
        } else {
            BOX_PAD
        };
        segment_hits_rect(a, b, *rect, pad)
    })
}

fn segment_hits_rect(a: (f32, f32), b: (f32, f32), rect: graph::Rect, pad: f32) -> bool {
    let left = rect.x - pad;
    let right = rect.x + rect.w + pad;
    let top = rect.y - pad;
    let bot = rect.y + rect.h + pad;
    if left >= right || top >= bot {
        return false;
    }
    if (a.1 - b.1).abs() < 0.25 {
        let y = (a.1 + b.1) / 2.0;
        let x0 = a.0.min(b.0);
        let x1 = a.0.max(b.0);
        y > top && y < bot && x1 > left && x0 < right
    } else if (a.0 - b.0).abs() < 0.25 {
        let x = (a.0 + b.0) / 2.0;
        let y0 = a.1.min(b.1);
        let y1 = a.1.max(b.1);
        x > left && x < right && y1 > top && y0 < bot
    } else {
        let min_x = a.0.min(b.0);
        let max_x = a.0.max(b.0);
        let min_y = a.1.min(b.1);
        let max_y = a.1.max(b.1);
        max_x > left && min_x < right && max_y > top && min_y < bot
    }
}

/// Orthogonal A* fallback on the channel grid when no 5-segment detour is
/// obstacle-free.
fn route_grid_astar(
    spec: &WireSpec,
    rects: &[graph::Rect],
    gutter: f32,
    routed: &[Routed],
) -> Option<Vec<(f32, f32)>> {
    let mut xs = exit_candidates(spec, rects);
    xs.extend(enter_candidates(spec, rects));
    xs.push(spec.from.0);
    xs.push(spec.to.0);
    let min_x = rects.iter().map(|r| r.x).fold(f32::INFINITY, f32::min);
    let max_x = rects
        .iter()
        .map(|r| r.x + r.w)
        .fold(f32::NEG_INFINITY, f32::max);
    if min_x.is_finite() {
        xs.push(min_x - GUTTER);
    }
    if max_x.is_finite() {
        xs.push(max_x + GUTTER);
    }
    for r in rects {
        xs.push(r.x - BOX_PAD - 6.0);
        xs.push(r.x + r.w + BOX_PAD + 6.0);
    }
    let mut xs = dedup_coords_keeping(xs, 2.0, &[spec.from.0, spec.to.0]);
    const MAX_X_CHANS: usize = 64;
    if xs.len() > MAX_X_CHANS {
        let must = [spec.from.0, spec.to.0, min_x - GUTTER, max_x + GUTTER];
        let mid_x = (spec.from.0 + spec.to.0) * 0.5;
        xs.sort_by(|a, b| {
            let ma = must.iter().any(|m| m.is_finite() && (a - m).abs() < 0.5);
            let mb = must.iter().any(|m| m.is_finite() && (b - m).abs() < 0.5);
            mb.cmp(&ma)
                .then_with(|| (a - mid_x).abs().total_cmp(&(b - mid_x).abs()))
        });
        xs.truncate(MAX_X_CHANS);
        xs.sort_by(|a, b| a.total_cmp(b));
    }
    let ys = horizontal_channels(spec, rects, gutter, routed);

    let find_idx = |coords: &[f32], target: f32| -> Option<usize> {
        coords
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| (*a - target).abs().total_cmp(&(*b - target).abs()))
            .map(|(i, _)| i)
    };
    let sx = find_idx(&xs, spec.from.0)?;
    let sy = find_idx(&ys, spec.from.1)?;
    let gx = find_idx(&xs, spec.to.0)?;
    let gy = find_idx(&ys, spec.to.1)?;

    #[derive(Clone, Copy)]
    struct Item {
        f: f32,
        g: f32,
        xi: usize,
        yi: usize,
        dir: u8,
    }
    impl PartialEq for Item {
        fn eq(&self, other: &Self) -> bool {
            self.f.to_bits() == other.f.to_bits()
        }
    }
    impl Eq for Item {}
    impl Ord for Item {
        fn cmp(&self, other: &Self) -> Ordering {
            other.f.total_cmp(&self.f)
        }
    }
    impl PartialOrd for Item {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }

    let nx = xs.len();
    let ny = ys.len();
    let idx = |xi: usize, yi: usize, dir: u8| ((yi * nx + xi) * 2) + dir as usize;
    let mut dist = vec![f32::INFINITY; nx * ny * 2];
    let mut prev: Vec<Option<(usize, usize, u8)>> = vec![None; nx * ny * 2];
    let mut heap = BinaryHeap::new();

    let start_id = idx(sx, sy, 0);
    dist[start_id] = 0.0;
    let h0 = (xs[gx] - xs[sx]).abs() + (ys[gy] - ys[sy]).abs();
    heap.push(Item {
        f: h0,
        g: 0.0,
        xi: sx,
        yi: sy,
        dir: 0,
    });

    const MAX_POPS: usize = 4096;
    let mut pops = 0usize;
    let mut goal_dir = None;
    while let Some(cur) = heap.pop() {
        pops += 1;
        if pops > MAX_POPS {
            break;
        }
        let cur_id = idx(cur.xi, cur.yi, cur.dir);
        if cur.g > dist[cur_id] + 0.01 {
            continue;
        }
        if cur.xi == gx && cur.yi == gy && cur.dir == 0 {
            goal_dir = Some(cur.dir);
            break;
        }
        let p = (xs[cur.xi], ys[cur.yi]);
        let neighbors: [(Option<usize>, Option<usize>, u8); 4] = [
            (cur.xi.checked_sub(1), Some(cur.yi), 0),
            (
                if cur.xi + 1 < nx {
                    Some(cur.xi + 1)
                } else {
                    None
                },
                Some(cur.yi),
                0,
            ),
            (Some(cur.xi), cur.yi.checked_sub(1), 1),
            (
                Some(cur.xi),
                if cur.yi + 1 < ny {
                    Some(cur.yi + 1)
                } else {
                    None
                },
                1,
            ),
        ];
        for (nxi, nyi, ndir) in neighbors {
            let (Some(nxi), Some(nyi)) = (nxi, nyi) else {
                continue;
            };
            if cur.xi == sx && cur.yi == sy && (ndir != 0 || nxi <= sx) {
                continue;
            }
            if nxi == gx && nyi == gy && (ndir != 0 || cur.xi >= gx) {
                continue;
            }
            let q = (xs[nxi], ys[nyi]);
            if segment_hits_obstacles(p, q, rects, spec.from_i, spec.to_i) {
                continue;
            }
            let step = (q.0 - p.0).abs() + (q.1 - p.1).abs();
            let (crossings, overlap, near) = wire_interactions(&[p, q], spec.from, routed);
            let bend = if ndir != cur.dir { 20.0 } else { 0.0 };
            let ng =
                cur.g + step + bend + crossings as f32 * 1000.0 + overlap * 500.0 + near * 120.0;
            let nid = idx(nxi, nyi, ndir);
            if ng < dist[nid] {
                dist[nid] = ng;
                prev[nid] = Some((cur.xi, cur.yi, cur.dir));
                let h = (xs[gx] - q.0).abs() + (ys[gy] - q.1).abs();
                heap.push(Item {
                    f: ng + h,
                    g: ng,
                    xi: nxi,
                    yi: nyi,
                    dir: ndir,
                });
            }
        }
    }

    let mut cur = (gx, gy, goal_dir?);
    let mut raw = vec![(xs[gx], ys[gy])];
    while let Some(p) = prev[idx(cur.0, cur.1, cur.2)] {
        raw.push((xs[p.0], ys[p.1]));
        cur = p;
    }
    raw.reverse();
    if let Some(first) = raw.first_mut() {
        *first = spec.from;
    }
    if let Some(last) = raw.last_mut() {
        *last = spec.to;
    }
    Some(simplify_collinear(simplify(raw)))
}

fn simplify_collinear(pts: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(pts.len());
    for p in pts {
        if out.len() >= 2 {
            let a = out[out.len() - 2];
            let b = out[out.len() - 1];
            let same_x = (a.0 - b.0).abs() < 0.25 && (b.0 - p.0).abs() < 0.25;
            let same_y = (a.1 - b.1).abs() < 0.25 && (b.1 - p.1).abs() < 0.25;
            if same_x || same_y {
                out.pop();
            }
        }
        out.push(p);
    }
    out
}
