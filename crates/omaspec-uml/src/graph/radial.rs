//! Radial layout for trees and component graphs (`layout: elk.radial`, REQ-210).
//!
//! Each weakly connected component is laid out around its root at `(0, 0)`:
//! - Depth `d >= 1` sits on its own concentric ring of radius `R_d`.
//! - Every node's children occupy contiguous sub-wedges inside their parent's
//!   angular sector, clamped to Eades' convex chord bound (`< π`, bounded by
//!   `2 * acos(R_d / R_{d+1})`) so spanning-tree edges never cross.
//! - Ring radii grow to satisfy both radial clearance between adjacent rings
//!   and circumferential chord clearance between neighboring boxes on the same
//!   ring.
//! - Disconnected components are packed side by side with generous spacing so
//!   separate parts never overlap.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use super::{Rect, Spacing};

const MIN_RADIAL_GAP: f32 = 52.0;
const MIN_NODE_GAP: f32 = 24.0;
const COMPONENT_GAP: f32 = 72.0;

#[derive(Debug, Clone)]
pub struct RadialLayout {
    pub rects: Vec<Rect>,
    /// For each input edge `(from, to)`, whether it belongs to the radial
    /// spanning forest (so a straight center-to-center segment is guaranteed
    /// crossing-free and obstacle-free).
    pub tree_edge: Vec<bool>,
    pub width: f32,
    pub height: f32,
}

pub fn layout(sizes: &[(f32, f32)], edges: &[(usize, usize)], spacing: Spacing) -> RadialLayout {
    let n = sizes.len();
    if n == 0 {
        return RadialLayout {
            rects: Vec::new(),
            tree_edge: vec![false; edges.len()],
            width: 0.0,
            height: 0.0,
        };
    }

    let radial_gap = spacing.along.max(MIN_RADIAL_GAP);
    let node_gap = spacing.cross.max(MIN_NODE_GAP);

    // Build undirected adjacency to partition into weakly connected components.
    let mut undirected = vec![Vec::new(); n];
    let mut out_adj = vec![Vec::new(); n];
    let mut in_adj = vec![Vec::new(); n];
    let mut in_deg = vec![0usize; n];
    for (ei, &(u, v)) in edges.iter().enumerate() {
        if u < n && v < n && u != v {
            undirected[u].push(v);
            undirected[v].push(u);
            out_adj[u].push((v, ei));
            in_adj[v].push((u, ei));
            in_deg[v] += 1;
        }
    }

    let mut comp_of = vec![None; n];
    let mut components: Vec<Vec<usize>> = Vec::new();
    for start in 0..n {
        if comp_of[start].is_some() {
            continue;
        }
        let cid = components.len();
        let mut comp = Vec::new();
        let mut q = VecDeque::from([start]);
        comp_of[start] = Some(cid);
        while let Some(u) = q.pop_front() {
            comp.push(u);
            for &v in &undirected[u] {
                if comp_of[v].is_none() {
                    comp_of[v] = Some(cid);
                    q.push_back(v);
                }
            }
        }
        components.push(comp);
    }

    let mut centers = vec![(0.0f32, 0.0f32); n];
    let mut is_tree_edge = vec![false; edges.len()];
    let mut comp_boxes: Vec<(Vec<usize>, Rect)> = Vec::with_capacity(components.len());

    for comp in components {
        layout_component(
            &comp,
            sizes,
            &out_adj,
            &in_adj,
            &in_deg,
            (radial_gap, node_gap),
            &mut centers,
            &mut is_tree_edge,
        );
        // Compute local bounding box of this component and normalize to (0, 0).
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &u in &comp {
            let (w, h) = sizes[u];
            min_x = min_x.min(centers[u].0 - w * 0.5);
            min_y = min_y.min(centers[u].1 - h * 0.5);
            max_x = max_x.max(centers[u].0 + w * 0.5);
            max_y = max_y.max(centers[u].1 + h * 0.5);
        }
        for &u in &comp {
            centers[u].0 -= min_x;
            centers[u].1 -= min_y;
        }
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            w: (max_x - min_x).max(1.0),
            h: (max_y - min_y).max(1.0),
        };
        comp_boxes.push((comp, rect));
    }

    // Pack disconnected components side by side, wrapping into rows when many.
    let max_comp_h = comp_boxes.iter().map(|(_, r)| r.h).fold(0.0f32, f32::max);
    let total_single_row_w: f32 = comp_boxes.iter().map(|(_, r)| r.w).sum::<f32>()
        + COMPONENT_GAP * comp_boxes.len().saturating_sub(1) as f32;
    let wrap_w = if comp_boxes.len() <= 3 {
        f32::INFINITY
    } else {
        (total_single_row_w * max_comp_h).sqrt().max(600.0)
    };

    let mut cursor_x = 0.0f32;
    let mut cursor_y = 0.0f32;
    let mut row_h = 0.0f32;
    let mut total_w = 0.0f32;
    let mut row_items: Vec<(usize, f32, f32)> = Vec::new();

    let flush_row = |items: &mut Vec<(usize, f32, f32)>,
                     row_y: f32,
                     rh: f32,
                     boxes: &[(Vec<usize>, Rect)],
                     centers: &mut [(f32, f32)]| {
        for &(idx, x, _) in items.iter() {
            let (ref nodes, rect) = boxes[idx];
            let dy = row_y + (rh - rect.h) * 0.5;
            for &u in nodes {
                centers[u].0 += x;
                centers[u].1 += dy;
            }
        }
        items.clear();
    };

    for (idx, (_, rect)) in comp_boxes.iter().enumerate() {
        if !row_items.is_empty() && cursor_x + rect.w > wrap_w {
            flush_row(&mut row_items, cursor_y, row_h, &comp_boxes, &mut centers);
            cursor_y += row_h + COMPONENT_GAP;
            cursor_x = 0.0;
            row_h = 0.0;
        }
        row_items.push((idx, cursor_x, rect.h));
        cursor_x += rect.w + COMPONENT_GAP;
        row_h = row_h.max(rect.h);
        total_w = total_w.max(cursor_x - COMPONENT_GAP);
    }
    if !row_items.is_empty() {
        flush_row(&mut row_items, cursor_y, row_h, &comp_boxes, &mut centers);
    }
    let total_h = cursor_y + row_h;

    let rects: Vec<Rect> = (0..n)
        .map(|u| {
            let (w, h) = sizes[u];
            Rect {
                x: centers[u].0 - w * 0.5,
                y: centers[u].1 - h * 0.5,
                w,
                h,
            }
        })
        .collect();

    RadialLayout {
        rects,
        tree_edge: is_tree_edge,
        width: total_w,
        height: total_h,
    }
}

#[allow(clippy::too_many_arguments)]
fn layout_component(
    comp: &[usize],
    sizes: &[(f32, f32)],
    out_adj: &[Vec<(usize, usize)>],
    in_adj: &[Vec<(usize, usize)>],
    in_deg: &[usize],
    (radial_gap, node_gap): (f32, f32),
    centers: &mut [(f32, f32)],
    is_tree_edge: &mut [bool],
) {
    if comp.len() <= 1 {
        if let Some(&u) = comp.first() {
            centers[u] = (0.0, 0.0);
        }
        return;
    }

    let n_all = sizes.len();
    let mut in_comp = vec![false; n_all];
    for &u in comp {
        in_comp[u] = true;
    }

    // Pick root: prefer nodes with `in_deg == 0` in the component; tie-break by
    // directed forward reachability count, then out-degree, then source order.
    let forward_reach = |start: usize| -> usize {
        let mut seen = vec![false; n_all];
        seen[start] = true;
        let mut q = VecDeque::from([start]);
        let mut count = 0usize;
        while let Some(u) = q.pop_front() {
            count += 1;
            for &(v, _) in &out_adj[u] {
                if in_comp[v] && !seen[v] {
                    seen[v] = true;
                    q.push_back(v);
                }
            }
        }
        count
    };

    let candidates: Vec<usize> = {
        let roots: Vec<usize> = comp.iter().copied().filter(|&u| in_deg[u] == 0).collect();
        if roots.is_empty() {
            comp.to_vec()
        } else {
            roots
        }
    };
    let root = candidates
        .into_iter()
        .max_by_key(|&u| (forward_reach(u), out_adj[u].len(), usize::MAX - u))
        .unwrap_or(comp[0]);

    // Build BFS spanning tree from `root`, preferring outgoing edges first and
    // pulling in any remaining weakly connected nodes via incoming edges.
    let mut visited = vec![false; n_all];
    let mut depth = vec![0usize; n_all];
    let mut children = vec![Vec::<usize>::new(); n_all];
    visited[root] = true;
    let mut frontier = VecDeque::from([root]);
    let mut visited_order = vec![root];

    loop {
        while let Some(u) = frontier.pop_front() {
            for &(v, ei) in &out_adj[u] {
                if in_comp[v] && !visited[v] {
                    visited[v] = true;
                    depth[v] = depth[u] + 1;
                    children[u].push(v);
                    is_tree_edge[ei] = true;
                    visited_order.push(v);
                    frontier.push_back(v);
                }
            }
        }
        if visited_order.len() >= comp.len() {
            break;
        }
        // Pull the earliest unvisited neighbor connected via an incoming edge
        // to an already-visited node.
        let mut attached = false;
        'attach: for &u in &visited_order {
            for &(v, ei) in &in_adj[u] {
                if in_comp[v] && !visited[v] {
                    visited[v] = true;
                    depth[v] = depth[u] + 1;
                    children[u].push(v);
                    is_tree_edge[ei] = true;
                    visited_order.push(v);
                    frontier.push_back(v);
                    attached = true;
                    break 'attach;
                }
            }
        }
        if !attached {
            break;
        }
    }

    let max_depth = comp.iter().map(|&u| depth[u]).max().unwrap_or(0);
    if max_depth == 0 {
        return;
    }

    let diag = |u: usize| -> f32 {
        let (w, h) = sizes[u];
        w.hypot(h)
    };

    // Subtree angular weight bottom-up: each node claims at least its own
    // diameter plus gap, or the sum of its children's weights.
    let mut weight = vec![0.0f32; n_all];
    for &u in visited_order.iter().rev() {
        let own = diag(u) + node_gap;
        let kids_sum: f32 = children[u].iter().map(|&c| weight[c]).sum();
        weight[u] = own.max(kids_sum);
    }

    // Initial ring radii from radial clearance alone.
    let mut max_half_diag = vec![0.0f32; max_depth + 1];
    let mut ring_nodes = vec![Vec::<usize>::new(); max_depth + 1];
    for &u in &visited_order {
        let d = depth[u];
        max_half_diag[d] = max_half_diag[d].max(diag(u) * 0.5);
        ring_nodes[d].push(u);
    }

    let mut radii = vec![0.0f32; max_depth + 1];
    for d in 1..=max_depth {
        radii[d] = radii[d - 1] + max_half_diag[d - 1] + max_half_diag[d] + radial_gap;
    }

    // Two passes: assign angular wedges (clamped to Eades' crossing-free chord
    // angle for d >= 1) and grow ring radii so adjacent nodes on every ring
    // satisfy circumferential chord clearance.
    let mut angle = vec![0.0f32; n_all];
    let mut wedge = vec![(0.0f32, TAU); n_all];

    for _pass in 0..3 {
        wedge[root] = (-FRAC_PI_2, -FRAC_PI_2 + TAU);
        angle[root] = 0.0;
        for &u in &visited_order {
            if children[u].is_empty() {
                continue;
            }
            let d = depth[u];
            let (mut w_start, mut w_end) = wedge[u];
            if d >= 1 {
                // Eades' convex chord bound prevents any child edge from cutting
                // across the inner ring `radii[d]`.
                let ratio = (radii[d] / radii[d + 1].max(radii[d] + 1.0)).clamp(0.0, 0.999);
                let max_span = (2.0 * ratio.acos() * 0.92).min(PI * 0.95);
                if w_end - w_start > max_span {
                    let mid = angle[u];
                    let half = max_span * 0.5;
                    let s = (mid - half).max(w_start);
                    let e = (s + max_span).min(w_end);
                    let s = (e - max_span).max(w_start);
                    w_start = s;
                    w_end = e;
                }
            }
            let span = (w_end - w_start).max(1e-4);
            let total_w: f32 = children[u].iter().map(|&c| weight[c]).sum::<f32>().max(1.0);
            let mut cursor = w_start;
            for &c in &children[u] {
                let share = span * (weight[c] / total_w);
                wedge[c] = (cursor, cursor + share);
                angle[c] = cursor + share * 0.5;
                cursor += share;
            }
        }

        // Grow radii where adjacent nodes on a ring need more chord room or a
        // node's box needs room to stay strictly inside its angular wedge.
        for d in 1..=max_depth {
            let min_from_prev = radii[d - 1] + max_half_diag[d - 1] + max_half_diag[d] + radial_gap;
            let mut needed = radii[d].max(min_from_prev);
            let mut ring = ring_nodes[d].clone();
            if ring.len() >= 2 {
                for &v in &ring {
                    let half_w = ((wedge[v].1 - wedge[v].0) * 0.5).clamp(1e-3, FRAC_PI_2);
                    needed = needed.max((diag(v) * 0.5 + node_gap * 0.25) / half_w.sin());
                }
                ring.sort_by(|&a, &b| angle[a].total_cmp(&angle[b]));
                for idx in 0..ring.len() {
                    let a = ring[idx];
                    let b = ring[(idx + 1) % ring.len()];
                    let raw_diff = if idx + 1 < ring.len() {
                        angle[b] - angle[a]
                    } else {
                        (angle[b] + TAU) - angle[a]
                    };
                    let delta = raw_diff.clamp(1e-3, PI);
                    let min_chord = (diag(a) + diag(b)) * 0.5 + node_gap;
                    let sin_half = (delta * 0.5).sin().max(1e-3);
                    needed = needed.max(min_chord / (2.0 * sin_half));
                }
            }
            radii[d] = needed;
        }
    }

    centers[root] = (0.0, 0.0);
    for &u in &visited_order {
        let d = depth[u];
        if d > 0 {
            let r = radii[d];
            let th = angle[u];
            centers[u] = (r * th.cos(), r * th.sin());
        }
    }
}

/// Where the ray from the center of `rect` toward `toward` exits `rect`.
pub fn border_point(rect: Rect, toward: (f32, f32)) -> (f32, f32) {
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let dx = toward.0 - cx;
    let dy = toward.1 - cy;
    if dx.abs() < 1e-4 && dy.abs() < 1e-4 {
        return (cx, rect.y);
    }
    let hw = (rect.w * 0.5).max(0.5);
    let hh = (rect.h * 0.5).max(0.5);
    let tx = if dx.abs() > 1e-6 {
        hw / dx.abs()
    } else {
        f32::INFINITY
    };
    let ty = if dy.abs() > 1e-6 {
        hh / dy.abs()
    } else {
        f32::INFINITY
    };
    let t = tx.min(ty);
    (cx + dx * t, cy + dy * t)
}

/// Whether the straight segment `a`–`b` avoids all `rects` other than
/// `skip_a` and `skip_b` (expanded by `pad`).
pub fn segment_clear(
    a: (f32, f32),
    b: (f32, f32),
    rects: &[Rect],
    skip_a: usize,
    skip_b: usize,
    pad: f32,
) -> bool {
    for (idx, r) in rects.iter().enumerate() {
        if idx == skip_a || idx == skip_b {
            continue;
        }
        let expanded = Rect {
            x: r.x - pad,
            y: r.y - pad,
            w: r.w + pad * 2.0,
            h: r.h + pad * 2.0,
        };
        if segment_hits_rect(a, b, expanded) {
            return false;
        }
    }
    true
}

fn segment_hits_rect(a: (f32, f32), b: (f32, f32), r: Rect) -> bool {
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    for (p, q) in [
        (-dx, a.0 - r.x),
        (dx, r.right() - a.0),
        (-dy, a.1 - r.y),
        (dy, r.bottom() - a.1),
    ] {
        if p.abs() < 1e-6 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return false;
            }
        }
    }
    true
}

/// Top-left position for an edge label of size `label` placed cleanly beside
/// the midpoint of `p0`–`p1` without touching the segment.
pub fn label_along(
    p0: (f32, f32),
    p1: (f32, f32),
    label: (f32, f32),
    before: Option<bool>,
) -> (f32, f32) {
    let (mx, my) = ((p0.0 + p1.0) * 0.5, (p0.1 + p1.1) * 0.5);
    let (w, h) = label;
    if w <= 0.0 && h <= 0.0 {
        return (mx, my);
    }
    let (dx, dy) = (p1.0 - p0.0, p1.1 - p0.1);
    let len = dx.hypot(dy);
    if len < 1e-3 {
        return (mx - w * 0.5, my - h - 4.0);
    }
    let (ux, uy) = (dx / len, dy / len);
    let (mut nx, mut ny) = (-uy, ux);
    match before {
        Some(true) => {
            nx = uy;
            ny = -ux;
        }
        Some(false) => {}
        None => {
            if ny > 0.0 || (ny.abs() < 1e-4 && nx < 0.0) {
                nx = -nx;
                ny = -ny;
            }
        }
    }
    let offset = (nx.abs() * w + ny.abs() * h) * 0.5 + 4.0;
    (mx + nx * offset - w * 0.5, my + ny * offset - h * 0.5)
}

/// Top-left position for a label placed beside the longest segment of `points`.
pub fn label_along_path(
    points: &[(f32, f32)],
    label: (f32, f32),
    before: Option<bool>,
) -> (f32, f32) {
    if points.len() < 2 {
        return points.first().copied().unwrap_or((0.0, 0.0));
    }
    let best = points
        .windows(2)
        .max_by(|a, b| {
            let la = (a[1].0 - a[0].0).hypot(a[1].1 - a[0].1);
            let lb = (b[1].0 - b[0].0).hypot(b[1].1 - b[0].1);
            la.total_cmp(&lb)
        })
        .unwrap();
    label_along(best[0], best[1], label, before)
}

/// Proper intersection test between two line segments (ignoring shared
/// endpoints within 1 px).
pub fn segments_cross(a0: (f32, f32), a1: (f32, f32), b0: (f32, f32), b1: (f32, f32)) -> bool {
    let shared = |p: (f32, f32), q: (f32, f32)| (p.0 - q.0).hypot(p.1 - q.1) < 1.0;
    if shared(a0, b0) || shared(a0, b1) || shared(a1, b0) || shared(a1, b1) {
        return false;
    }
    let cross = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| {
        (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
    };
    let d1 = cross(a0, a1, b0);
    let d2 = cross(a0, a1, b1);
    let d3 = cross(b0, b1, a0);
    let d4 = cross(b0, b1, a1);
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

type Segment = ((f32, f32), (f32, f32));
type RayCandidate = (f32, (f32, f32), (f32, f32));

fn count_crossings(a: (f32, f32), b: (f32, f32), existing: &[Segment]) -> usize {
    existing
        .iter()
        .filter(|&&(c, d)| segments_cross(a, b, c, d))
        .count()
}

/// True when the segment `a`–`b` passes through the strict interior of `r`
/// (inset by 0.5 px so touching an endpoint on the border is allowed).
fn cuts_interior(a: (f32, f32), b: (f32, f32), r: Rect) -> bool {
    if r.w <= 1.0 || r.h <= 1.0 {
        return false;
    }
    let inner = Rect {
        x: r.x + 0.5,
        y: r.y + 0.5,
        w: r.w - 1.0,
        h: r.h - 1.0,
    };
    segment_hits_rect(a, b, inner)
}

fn perimeter_samples(r: Rect) -> Vec<(f32, f32)> {
    let mut pts = Vec::with_capacity(40);
    let ix = (r.w * 0.15).min(6.0);
    let iy = (r.h * 0.15).min(6.0);
    let steps = 8usize;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = (r.x + ix) + ((r.right() - ix) - (r.x + ix)).max(0.0) * t;
        let y = (r.y + iy) + ((r.bottom() - iy) - (r.y + iy)).max(0.0) * t;
        pts.push((x, r.y));
        pts.push((x, r.bottom()));
        pts.push((r.x, y));
        pts.push((r.right(), y));
    }
    pts
}

/// Finds the cleanest unobstructed straight radial ray from `ru` (leaving along
/// a ray from `ru`'s center) to the nearest clear border point of `rv`,
/// avoiding all `obstacles` (padded by `pad`) and preferring zero crossings
/// against `existing` segments.
pub fn direct_ray(
    ru: Rect,
    rv: Rect,
    obstacles: &[Rect],
    existing: &[Segment],
    pad: f32,
) -> Option<((f32, f32), (f32, f32))> {
    let cu = (ru.x + ru.w * 0.5, ru.y + ru.h * 0.5);
    let cv = (rv.x + rv.w * 0.5, rv.y + rv.h * 0.5);
    let p0 = border_point(ru, cv);
    let p1 = border_point(rv, cu);
    if segment_clear(p0, p1, obstacles, usize::MAX, usize::MAX, pad)
        && count_crossings(p0, p1, existing) == 0
    {
        return Some((p0, p1));
    }

    let mut best: Option<RayCandidate> = None;
    for q in perimeter_samples(rv) {
        let s = border_point(ru, q);
        if cuts_interior(s, q, ru) || cuts_interior(s, q, rv) {
            continue;
        }
        if !segment_clear(s, q, obstacles, usize::MAX, usize::MAX, pad) {
            continue;
        }
        let crossings = count_crossings(s, q, existing);
        let len = (q.0 - s.0).hypot(q.1 - s.1);
        let off_center = (q.0 - p1.0).hypot(q.1 - p1.1);
        let score = crossings as f32 * 100_000.0 + len + off_center * 0.15;
        if best.as_ref().is_none_or(|(b, _, _)| score < *b) {
            best = Some((score, s, q));
        }
    }
    best.map(|(_, s, q)| (s, q))
}

/// Finds a smooth radial visibility-graph polyline around blocking obstacles
/// when no straight ray clears them (e.g. a node seated behind a sibling inside
/// a subgraph). Prefers 1-bend radial deflections with zero crossings against
/// `existing`, falling back to multi-bend visibility Dijkstra before callers
/// resort to orthogonal routing.
pub fn visibility_ray(
    ru: Rect,
    rv: Rect,
    obstacles: &[Rect],
    existing: &[Segment],
    pad: f32,
) -> Option<Vec<(f32, f32)>> {
    let clearance = pad + 10.0;
    let mut waypoints: Vec<(f32, f32)> = Vec::new();
    for r in obstacles {
        for pt in [
            (r.x - clearance, r.y - clearance),
            (r.right() + clearance, r.y - clearance),
            (r.x - clearance, r.bottom() + clearance),
            (r.right() + clearance, r.bottom() + clearance),
        ] {
            let inside_any = obstacles.iter().any(|o| {
                pt.0 > o.x - pad
                    && pt.0 < o.right() + pad
                    && pt.1 > o.y - pad
                    && pt.1 < o.bottom() + pad
            }) || (pt.0 > ru.x - pad
                && pt.0 < ru.right() + pad
                && pt.1 > ru.y - pad
                && pt.1 < ru.bottom() + pad)
                || (pt.0 > rv.x - pad
                    && pt.0 < rv.right() + pad
                    && pt.1 > rv.y - pad
                    && pt.1 < rv.bottom() + pad);
            if !inside_any {
                waypoints.push(pt);
            }
        }
    }

    // Bound waypoint count before 1-corner and Dijkstra checks so large radial
    // graphs stay fast.
    let cu = (ru.x + ru.w * 0.5, ru.y + ru.h * 0.5);
    let cv = (rv.x + rv.w * 0.5, rv.y + rv.h * 0.5);
    waypoints.sort_by(|a, b| {
        let da = (a.0 - cu.0).hypot(a.1 - cu.1) + (a.0 - cv.0).hypot(a.1 - cv.1);
        let db = (b.0 - cu.0).hypot(b.1 - cu.1) + (b.0 - cv.0).hypot(b.1 - cv.1);
        da.total_cmp(&db)
    });
    waypoints.truncate(64);

    let targets = {
        let mut t = vec![border_point(rv, cu)];
        t.extend([
            (rv.x + rv.w * 0.5, rv.y),
            (rv.x + rv.w * 0.5, rv.bottom()),
            (rv.x, rv.y + rv.h * 0.5),
            (rv.right(), rv.y + rv.h * 0.5),
        ]);
        t
    };

    // Fast path: 1-corner radial deflection `[p0, w, p1]`.
    let mut best_one: Option<(f32, Vec<(f32, f32)>)> = None;
    for &w in &waypoints {
        let p0 = border_point(ru, w);
        if cuts_interior(p0, w, ru)
            || cuts_interior(p0, w, rv)
            || !segment_clear(p0, w, obstacles, usize::MAX, usize::MAX, pad)
        {
            continue;
        }
        let c1 = count_crossings(p0, w, existing);
        let d1 = (w.0 - p0.0).hypot(w.1 - p0.1);
        let p1_auto = border_point(rv, w);
        for &p1 in std::iter::once(&p1_auto).chain(targets.iter()) {
            if cuts_interior(w, p1, ru)
                || cuts_interior(w, p1, rv)
                || !segment_clear(w, p1, obstacles, usize::MAX, usize::MAX, pad)
            {
                continue;
            }
            let c2 = count_crossings(w, p1, existing);
            let d2 = (p1.0 - w.0).hypot(p1.1 - w.1);
            let score = (c1 + c2) as f32 * 100_000.0 + d1 + d2;
            if best_one.as_ref().is_none_or(|(b, _)| score < *b) {
                best_one = Some((score, vec![p0, w, p1]));
            }
        }
    }
    if let Some((score, pts)) = &best_one
        && *score < 100_000.0
    {
        return Some(pts.clone());
    }

    // General multi-corner visibility graph Dijkstra (capped to nearest 48 waypoints).
    waypoints.truncate(48);

    let n_wp = waypoints.len();
    let start_id = n_wp;
    let goal_id = n_wp + 1;
    let total = n_wp + 2;

    #[derive(Clone, Copy)]
    struct State {
        cost: f32,
        node: usize,
    }
    impl PartialEq for State {
        fn eq(&self, other: &Self) -> bool {
            self.cost.to_bits() == other.cost.to_bits()
        }
    }
    impl Eq for State {}
    impl Ord for State {
        fn cmp(&self, other: &Self) -> Ordering {
            other.cost.total_cmp(&self.cost)
        }
    }
    impl PartialOrd for State {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }

    let mut dist = vec![f32::INFINITY; total];
    let mut prev: Vec<Option<usize>> = vec![None; total];
    let mut heap = BinaryHeap::new();
    dist[start_id] = 0.0;
    heap.push(State {
        cost: 0.0,
        node: start_id,
    });

    while let Some(State { cost, node }) = heap.pop() {
        if cost > dist[node] + 0.01 {
            continue;
        }
        if node == goal_id {
            break;
        }
        if node == start_id {
            for (wi, &w) in waypoints.iter().enumerate() {
                let p0 = border_point(ru, w);
                if cuts_interior(p0, w, ru)
                    || cuts_interior(p0, w, rv)
                    || !segment_clear(p0, w, obstacles, usize::MAX, usize::MAX, pad)
                {
                    continue;
                }
                let c = count_crossings(p0, w, existing) as f32 * 100_000.0
                    + (w.0 - p0.0).hypot(w.1 - p0.1)
                    + 25.0;
                if c < dist[wi] {
                    dist[wi] = c;
                    prev[wi] = Some(start_id);
                    heap.push(State { cost: c, node: wi });
                }
            }
        } else {
            let p = waypoints[node];
            // Direct edge to rv border.
            let p1 = border_point(rv, p);
            if !cuts_interior(p, p1, ru)
                && !cuts_interior(p, p1, rv)
                && segment_clear(p, p1, obstacles, usize::MAX, usize::MAX, pad)
            {
                let nc = cost
                    + count_crossings(p, p1, existing) as f32 * 100_000.0
                    + (p1.0 - p.0).hypot(p1.1 - p.1);
                if nc < dist[goal_id] {
                    dist[goal_id] = nc;
                    prev[goal_id] = Some(node);
                    heap.push(State {
                        cost: nc,
                        node: goal_id,
                    });
                }
            }
            for (wi, &q) in waypoints.iter().enumerate() {
                if wi == node {
                    continue;
                }
                if cuts_interior(p, q, ru)
                    || cuts_interior(p, q, rv)
                    || !segment_clear(p, q, obstacles, usize::MAX, usize::MAX, pad)
                {
                    continue;
                }
                let nc = cost
                    + count_crossings(p, q, existing) as f32 * 100_000.0
                    + (q.0 - p.0).hypot(q.1 - p.1)
                    + 25.0;
                if nc < dist[wi] {
                    dist[wi] = nc;
                    prev[wi] = Some(node);
                    heap.push(State { cost: nc, node: wi });
                }
            }
        }
    }

    let dijkstra_path = prev[goal_id].and_then(|mut cur| {
        let mut chain = Vec::new();
        while cur != start_id {
            chain.push(waypoints[cur]);
            cur = prev[cur]?;
        }
        chain.reverse();
        let first = *chain.first()?;
        let last = *chain.last()?;
        let mut out = Vec::with_capacity(chain.len() + 2);
        out.push(border_point(ru, first));
        out.extend(chain);
        out.push(border_point(rv, last));
        Some((dist[goal_id], out))
    });
    match (dijkstra_path, best_one) {
        (Some((d_cost, d_pts)), Some((o_cost, o_pts))) => {
            if o_cost <= d_cost {
                Some(o_pts)
            } else {
                Some(d_pts)
            }
        }
        (Some((_, d_pts)), None) => Some(d_pts),
        (None, Some((_, o_pts))) => Some(o_pts),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radial_tree_places_root_at_center_and_rings_equidistant_without_overlap() {
        // Root (0) -> A(1), B(2), C(3); grandchildren A1(4), A2(5), B1(6), C1(7), C2(8).
        let sizes = vec![(80.0, 36.0); 9];
        let edges = vec![
            (0, 1),
            (0, 2),
            (0, 3),
            (1, 4),
            (1, 5),
            (2, 6),
            (3, 7),
            (3, 8),
        ];
        let laid = layout(&sizes, &edges, Spacing::default());
        let center = |i: usize| {
            let r = laid.rects[i];
            (r.x + r.w * 0.5, r.y + r.h * 0.5)
        };
        let dist = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
        let root_c = center(0);
        let d_a = dist(root_c, center(1));
        let d_b = dist(root_c, center(2));
        let d_c = dist(root_c, center(3));
        assert!((d_a - d_b).abs() <= 0.5 && (d_b - d_c).abs() <= 0.5);
        for g in 4..=8 {
            let dg = dist(root_c, center(g));
            assert!(dg > d_a + 40.0, "grandchild {g} must sit on outer ring");
        }
        // No overlapping node rectangles.
        for i in 0..9 {
            for j in (i + 1)..9 {
                let (a, b) = (laid.rects[i], laid.rects[j]);
                let overlap =
                    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y;
                assert!(!overlap, "nodes {i} and {j} overlap: {a:?} vs {b:?}");
            }
        }
    }
}
