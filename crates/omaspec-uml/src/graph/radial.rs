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

use std::collections::VecDeque;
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
