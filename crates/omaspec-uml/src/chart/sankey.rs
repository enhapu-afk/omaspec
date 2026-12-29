//! A sankey (`sankey-beta`): what flows from where to where, a line of
//! `source,target,value` each. The nodes stand in columns by how far
//! they are from where the flows start, each as tall as what passes
//! through it; a flow is a band as wide as its value, in the color of
//! where it comes from, let through to what lies under it. A node's name
//! stands right of it, in the last column left of it; the columns stand
//! as far apart as their names need, so no name runs over a node or
//! another name.

use super::{Look, body, number, said, title, words};
use crate::Declined;
use crate::svg::{Align, Canvas, Layer, n};
use crate::text::Font;

const WIDTH: f32 = 640.0;
const HEIGHT: f32 = 380.0;
/// A node's width, and the room between two nodes of a column.
const NODE: f32 = 12.0;
const GAP: f32 = 14.0;
/// From a node to its name's backing, the backing's margin round the
/// words, and the least room between a name and the next node.
const LABEL_OFF: f32 = 3.0;
const LABEL_PAD: f32 = 3.0;
const CLEAR: f32 = 6.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    pub title: Option<String>,
    pub title_line: Option<usize>,
    pub nodes: Vec<String>,
    pub node_lines: Vec<usize>,
    /// From, to, how much.
    pub flows: Vec<(usize, usize, f64)>,
    pub flow_lines: Vec<usize>,
}

/// The sankey of `source`; `None` when it is none this drawer reads, or
/// its flows run in a circle.
pub fn from_mermaid(source: &str) -> Option<Diagram> {
    let (title, lines) = body(source, "sankey-beta").or_else(|| body(source, "sankey"))?;
    let (title, title_line) = title.unzip();
    let mut nodes: Vec<String> = Vec::new();
    let mut node_lines: Vec<usize> = Vec::new();
    let mut flows = Vec::new();
    let mut flow_lines = Vec::new();
    let index =
        |name: String, no: usize, nodes: &mut Vec<String>, node_lines: &mut Vec<usize>| match nodes
            .iter()
            .position(|n| *n == name)
        {
            Some(at) => at,
            None => {
                nodes.push(name);
                node_lines.push(no);
                nodes.len() - 1
            }
        };
    for (no, line) in lines {
        let fields = csv(line)?;
        let [from, to, value] = <[String; 3]>::try_from(fields).ok()?;
        let value = number(&value).filter(|v| *v >= 0.0)?;
        let from = index(from, no, &mut nodes, &mut node_lines);
        let to = index(to, no, &mut nodes, &mut node_lines);
        if from == to {
            return None;
        }
        flows.push((from, to, value));
        flow_lines.push(no);
    }
    let d = Diagram {
        title,
        title_line,
        nodes,
        node_lines,
        flows,
        flow_lines,
    };
    (!d.flows.is_empty() && columns(&d).is_some()).then_some(d)
}

/// Each node's column: how many flows lead to it at most from a node
/// nothing flows into. `None` for flows in a circle.
fn columns(d: &Diagram) -> Option<Vec<usize>> {
    let mut column = vec![0usize; d.nodes.len()];
    for _ in 0..=d.nodes.len() {
        let mut moved = false;
        for &(from, to, _) in &d.flows {
            if column[to] < column[from] + 1 {
                column[to] = column[from] + 1;
                moved = true;
            }
        }
        if !moved {
            return Some(column);
        }
    }
    None
}

pub fn draw(d: &Diagram, look: &Look) -> Result<String, Declined> {
    let mut canvas = Canvas::new(&look.font_name, false);
    canvas.sketch(look.sketch);
    let family = canvas.family();
    let n_real = d.nodes.len();
    let Some(mut column) = columns(d) else {
        return Err(Declined::at(0, "sankey flows cannot form a cycle"));
    };
    let last = column.iter().copied().max().unwrap_or(0).max(1);
    let mut through: Vec<f64> = (0..n_real)
        .map(|i| {
            let into: f64 = d.flows.iter().filter(|f| f.1 == i).map(|f| f.2).sum();
            let out: f64 = d.flows.iter().filter(|f| f.0 == i).map(|f| f.2).sum();
            into.max(out)
        })
        .collect();
    if through.iter().any(|v| !v.is_finite()) {
        return Err(Declined::at(0, "sankey flow total overflows"));
    }

    // Insert invisible dummy nodes in skipped columns so multi-column bands
    // route cleanly around intermediate bars instead of cutting across them.
    let mut segments: Vec<Seg> = Vec::new();
    for (flow_idx, &(from, to, value)) in d.flows.iter().enumerate() {
        let mut chain = vec![from];
        for c in (column[from] + 1)..column[to] {
            let dummy = column.len();
            column.push(c);
            through.push(value);
            chain.push(dummy);
        }
        chain.push(to);
        for pair in chain.windows(2) {
            segments.push(Seg {
                from: pair[0],
                to: pair[1],
                value,
                flow: flow_idx,
                col: column[pair[0]],
            });
        }
    }
    let n_all = column.len();

    // Order each column (real and dummy nodes together) to minimize crossings.
    let mut cols: Vec<Vec<usize>> = vec![Vec::new(); last + 1];
    for i in 0..n_all {
        cols[column[i]].push(i);
    }
    order_columns(&mut cols, &segments, n_all);

    // One scale for all columns: the fullest (including dummy pass-throughs) fits.
    let mut scale = f64::MAX;
    for members in &cols {
        let sum: f64 = members.iter().map(|&i| through[i]).sum();
        if sum.is_finite() && sum > 0.0 {
            let room = HEIGHT as f64 - GAP as f64 * (members.len().saturating_sub(1)) as f64;
            scale = scale.min(room.max(10.0) / sum);
        }
    }
    if scale == f64::MAX || !scale.is_finite() {
        scale = 1.0;
    }

    // Vertical placement down each column in the crossing-minimized order.
    let font = Font::new(look.size - 1.0, look.ink);
    let mut down = vec![(0.0f32, 0.0f32); n_all];
    for members in &cols {
        let mut y = 0.0;
        for &i in members {
            let h = (through[i] * scale) as f32;
            down[i] = (y, h);
            y += h + GAP;
        }
    }

    // Sort ports on every node by the neighbor's vertical center so adjacent
    // bands do not twist unnecessarily.
    let (seg_out_y, seg_in_y) = assign_ports(&segments, &down, scale, n_all);

    let labels: Vec<_> = d
        .nodes
        .iter()
        .enumerate()
        .map(|(i, name)| words(&format!("{name} {}", said(through[i])), font, family))
        .collect();
    let label_y = |i: usize| down[i].0 + (down[i].1 - labels[i].height) / 2.0;
    let room = |i: usize| labels[i].width + 2.0 * LABEL_PAD + LABEL_OFF;
    let even = (WIDTH - NODE) / last as f32 - NODE;

    // Pick each node's label side: first column right, last column left,
    // interior columns right unless a foreign band overlaps it and the left
    // side has fewer foreign band overlaps.
    let mut label_left = vec![false; n_real];
    for i in 0..n_real {
        let c = column[i];
        if c == last {
            label_left[i] = true;
        } else if c > 0 {
            let ly = label_y(i);
            let lh = labels[i].height;
            let gap_r = even.max(room(i) + CLEAR);
            let t_r_end = ((LABEL_OFF + 2.0 * LABEL_PAD + labels[i].width) / gap_r).min(1.0);
            let t_r_start = (LABEL_OFF / gap_r).min(t_r_end);
            let right_hits = foreign_band_hits(
                i,
                c,
                (ly, ly + lh),
                (t_r_start, t_r_end),
                &segments,
                &d.flows,
                &seg_out_y,
                &seg_in_y,
                scale,
            );
            if right_hits > 0 {
                let gap_l = even.max(room(i) + CLEAR);
                let t_l_start =
                    (1.0 - (LABEL_OFF + 2.0 * LABEL_PAD + labels[i].width) / gap_l).max(0.0);
                let t_l_end = (1.0 - LABEL_OFF / gap_l).max(t_l_start);
                let left_hits = foreign_band_hits(
                    i,
                    c - 1,
                    (ly, ly + lh),
                    (t_l_start, t_l_end),
                    &segments,
                    &d.flows,
                    &seg_out_y,
                    &seg_in_y,
                    scale,
                );
                if left_hits < right_hits {
                    label_left[i] = true;
                }
            }
        }
    }

    // Across: each gap between two columns as wide as the labels facing into it.
    let mut x_of = vec![0.0f32; last + 1];
    for c in 0..last {
        let right: Vec<usize> = cols[c]
            .iter()
            .copied()
            .filter(|&i| i < n_real && !label_left[i])
            .collect();
        let left: Vec<usize> = cols[c + 1]
            .iter()
            .copied()
            .filter(|&i| i < n_real && label_left[i])
            .collect();
        let mut need = right
            .iter()
            .chain(&left)
            .map(|&i| room(i))
            .fold(0.0, f32::max);
        // A name on each side of the gap, at one height, share it.
        for &r in &right {
            for &l in &left {
                let (ra, la) = (label_y(r), label_y(l));
                if ra < la + labels[l].height && la < ra + labels[r].height {
                    need = need.max(room(r) + room(l));
                }
            }
        }
        x_of[c + 1] = x_of[c] + NODE + even.max(need + CLEAR);
    }
    let width = x_of[last] + NODE;
    let top = title(
        &mut canvas,
        d.title.as_deref(),
        d.title_line,
        look,
        width / 2.0,
    );
    let place: Vec<(f32, f32, f32)> = (0..n_all)
        .map(|i| (x_of[column[i]], top + down[i].0, down[i].1))
        .collect();

    // Map each flow's ordered chain segments to their exact port y coordinates.
    let mut flow_segs: Vec<Vec<usize>> = vec![Vec::new(); d.flows.len()];
    for (si, seg) in segments.iter().enumerate() {
        flow_segs[seg.flow].push(si);
    }

    // Each node named by its name, each flow by what it joins
    // (docs/adr/0037).
    let nodes = super::names(&mut canvas, "node", d.nodes.iter().map(String::as_str));
    let mut given = crate::svg::Given::default();
    let flows: Vec<String> = d
        .flows
        .iter()
        .map(|&(from, to, _)| {
            let name = |at: usize| d.nodes.get(at).map_or("", String::as_str);
            given.unique(crate::svg::link_name(name(from), name(to), ""))
        })
        .collect();
    for (f, &(from, _, value)) in d.flows.iter().enumerate() {
        let w = (value * scale) as f32;
        let segs = &flow_segs[f];
        if segs.is_empty() {
            continue;
        }
        let first_seg = &segments[segs[0]];
        let last_seg = &segments[*segs.last().unwrap()];
        let x_start = place[first_seg.from].0 + NODE;
        let x_end = place[last_seg.to].0;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut path = String::new();

        // Top edge left-to-right across all columns in the chain.
        let y_first = top + seg_out_y[segs[0]];
        min_y = min_y.min(y_first);
        max_y = max_y.max(y_first + w);
        path.push_str(&format!("M{} {}", n(x_start), n(y_first)));
        for (pos, &si) in segs.iter().enumerate() {
            let seg = &segments[si];
            let x0 = place[seg.from].0 + NODE;
            let x1 = place[seg.to].0;
            let a = top + seg_out_y[si];
            let b = top + seg_in_y[si];
            min_y = min_y.min(a).min(b);
            max_y = max_y.max(a + w).max(b + w);
            let mid = (x0 + x1) / 2.0;
            path.push_str(&format!(
                "C{} {} {} {} {} {}",
                n(mid),
                n(a),
                n(mid),
                n(b),
                n(x1),
                n(b)
            ));
            if pos + 1 < segs.len() {
                path.push_str(&format!("L{} {}", n(x1 + NODE), n(b)));
            }
        }
        // Right cap at target.
        let y_last = top + seg_in_y[*segs.last().unwrap()];
        path.push_str(&format!("L{} {}", n(x_end), n(y_last + w)));
        // Bottom edge right-to-left.
        for (pos, &si) in segs.iter().enumerate().rev() {
            let seg = &segments[si];
            let x0 = place[seg.from].0 + NODE;
            let x1 = place[seg.to].0;
            let a = top + seg_out_y[si];
            let b = top + seg_in_y[si];
            let mid = (x0 + x1) / 2.0;
            path.push_str(&format!(
                "C{} {} {} {} {} {}",
                n(mid),
                n(b + w),
                n(mid),
                n(a + w),
                n(x0),
                n(a + w)
            ));
            if pos > 0 {
                path.push_str(&format!("L{} {}", n(x0 - NODE), n(a + w)));
            }
        }
        path.push('Z');
        canvas.part_at(
            super::at(&flows, f),
            d.flow_lines.get(f).copied(),
            |canvas| {
                canvas.glaze(
                    Layer::Background,
                    &path,
                    (x_start, min_y, x_end, max_y),
                    look.color(from),
                    0.4,
                );
            },
        );
    }
    // The real nodes over them, and what they are called.
    for (i, label) in labels.iter().enumerate() {
        let (x, y, h) = place[i];
        let color = look.color(i);
        canvas.part_at(
            super::at(&nodes, i),
            d.node_lines.get(i).copied(),
            |canvas| {
                canvas.rect(
                    Layer::Frames,
                    (x, y, NODE, h.max(1.0)),
                    0.0,
                    Some(color),
                    // Drawn by hand, a node has its line.
                    look.sketch.then(|| crate::svg::Stroke::new(color, 1.0)),
                );
                let ly = y + (h - label.height) / 2.0;
                let (lx, align, from) = if label_left[i] {
                    (
                        x - LABEL_OFF - LABEL_PAD,
                        Align::Right,
                        x - LABEL_OFF - 2.0 * LABEL_PAD - label.width,
                    )
                } else {
                    (
                        x + NODE + LABEL_OFF + LABEL_PAD,
                        Align::Left,
                        x + NODE + LABEL_OFF,
                    )
                };
                // On the page's color, so it reads over the bands under it.
                canvas.rect(
                    Layer::Bars,
                    (from, ly, label.width + 2.0 * LABEL_PAD, label.height),
                    3.0,
                    Some(look.ground()),
                    None,
                );
                canvas.text(Layer::Front, label, (lx, ly), align);
            },
        );
    }
    Ok(canvas.finish(10.0, look.page))
}

#[derive(Clone, Copy)]
struct Seg {
    from: usize,
    to: usize,
    value: f64,
    flow: usize,
    col: usize,
}

fn total_crossings(cols: &[Vec<usize>], segments: &[Seg], n_all: usize) -> usize {
    let mut pos = vec![0usize; n_all];
    for col in cols {
        for (p, &v) in col.iter().enumerate() {
            pos[v] = p;
        }
    }
    let mut by_col: Vec<Vec<(usize, usize)>> = vec![Vec::new(); cols.len()];
    for seg in segments {
        by_col[seg.col].push((pos[seg.from], pos[seg.to]));
    }
    let mut total = 0usize;
    for pairs in &by_col {
        for (i, &(a1, b1)) in pairs.iter().enumerate() {
            for &(a2, b2) in &pairs[i + 1..] {
                if (a1 < a2 && b1 > b2) || (a1 > a2 && b1 < b2) {
                    total += 1;
                }
            }
        }
    }
    total
}

/// Orders nodes (including dummy pass-through nodes) inside each column via
/// barycenter sweeps and incremental adjacent-swap polish, preserving
/// declaration order on ties.
fn order_columns(cols: &mut [Vec<usize>], segments: &[Seg], n_all: usize) {
    if cols.len() <= 1 || segments.is_empty() {
        return;
    }
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); n_all];
    let mut succs: Vec<Vec<usize>> = vec![Vec::new(); n_all];
    for seg in segments {
        preds[seg.to].push(seg.from);
        succs[seg.from].push(seg.to);
    }
    let mut best = cols.to_vec();
    let mut best_cross = total_crossings(cols, segments, n_all);
    if best_cross == 0 {
        return;
    }
    let mut work = cols.to_vec();
    let mut pos = vec![0usize; n_all];
    let update_pos = |work: &[Vec<usize>], pos: &mut [usize]| {
        for col in work {
            for (p, &v) in col.iter().enumerate() {
                pos[v] = p;
            }
        }
    };
    let sort_col = |col: &mut [usize], adj: &[Vec<usize>], pos: &[usize]| {
        let mut keys: Vec<(usize, f64, usize)> = col
            .iter()
            .enumerate()
            .map(|(old_idx, &v)| {
                let neighbors = &adj[v];
                if neighbors.is_empty() {
                    (v, old_idx as f64, old_idx)
                } else {
                    let sum: f64 = neighbors.iter().map(|&nb| pos[nb] as f64).sum();
                    (v, sum / neighbors.len() as f64, old_idx)
                }
            })
            .collect();
        keys.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.2.cmp(&b.2)));
        for (dst, (v, _, _)) in col.iter_mut().zip(keys) {
            *dst = v;
        }
    };

    for _ in 0..4 {
        update_pos(&work, &mut pos);
        for c in 1..work.len() {
            sort_col(&mut work[c], &preds, &pos);
            update_pos(&work, &mut pos);
        }
        let cr = total_crossings(&work, segments, n_all);
        if cr < best_cross {
            best_cross = cr;
            best = work.clone();
            if best_cross == 0 {
                break;
            }
        }
        for c in (0..work.len().saturating_sub(1)).rev() {
            sort_col(&mut work[c], &succs, &pos);
            update_pos(&work, &mut pos);
        }
        let cr = total_crossings(&work, segments, n_all);
        if cr < best_cross {
            best_cross = cr;
            best = work.clone();
            if best_cross == 0 {
                break;
            }
        }
    }

    // Incremental local adjacent-swap polish: evaluates only edges incident to
    // the swapped pair `(u, v)` in O(deg(u) * deg(v)) with zero allocations.
    const SWAP_BUDGET: usize = 200_000;
    let pair_cross = |u: usize, v: usize, adj: &[Vec<usize>], pos: &[usize]| -> (usize, usize) {
        let mut now = 0usize;
        let mut swapped = 0usize;
        for &a in &adj[u] {
            let pa = pos[a];
            for &b in &adj[v] {
                let pb = pos[b];
                if pa > pb {
                    now += 1;
                } else if pa < pb {
                    swapped += 1;
                }
            }
        }
        (now, swapped)
    };
    work = best;
    update_pos(&work, &mut pos);
    let mut ops = 0usize;
    for _ in 0..6 {
        let mut improved = false;
        for col in &mut work {
            if ops >= SWAP_BUDGET {
                break;
            }
            for i in 0..col.len().saturating_sub(1) {
                if ops >= SWAP_BUDGET {
                    break;
                }
                let (u, v) = (col[i], col[i + 1]);
                ops += (preds[u].len() * preds[v].len() + succs[u].len() * succs[v].len()).max(1);
                let (p_now, p_swap) = pair_cross(u, v, &preds, &pos);
                let (s_now, s_swap) = pair_cross(u, v, &succs, &pos);
                if p_swap + s_swap < p_now + s_now {
                    col.swap(i, i + 1);
                    (pos[u], pos[v]) = (i + 1, i);
                    best_cross -= (p_now + s_now) - (p_swap + s_swap);
                    improved = true;
                }
            }
        }
        if !improved || best_cross == 0 || ops >= SWAP_BUDGET {
            break;
        }
    }
    cols.clone_from_slice(&work);
}

fn assign_ports(
    segments: &[Seg],
    down: &[(f32, f32)],
    scale: f64,
    n_all: usize,
) -> (Vec<f32>, Vec<f32>) {
    let mut out_of: Vec<Vec<usize>> = vec![Vec::new(); n_all];
    let mut in_of: Vec<Vec<usize>> = vec![Vec::new(); n_all];
    for (si, seg) in segments.iter().enumerate() {
        out_of[seg.from].push(si);
        in_of[seg.to].push(si);
    }
    let center = |v: usize| down[v].0 + down[v].1 * 0.5;
    let mut seg_out_y = vec![0.0f32; segments.len()];
    let mut seg_in_y = vec![0.0f32; segments.len()];
    for (u, list) in out_of.iter_mut().enumerate() {
        list.sort_by(|&a, &b| {
            center(segments[a].to)
                .total_cmp(&center(segments[b].to))
                .then_with(|| segments[a].flow.cmp(&segments[b].flow))
        });
        let mut y = down[u].0;
        for &si in list.iter() {
            seg_out_y[si] = y;
            y += (segments[si].value * scale) as f32;
        }
    }
    for (v, list) in in_of.iter_mut().enumerate() {
        list.sort_by(|&a, &b| {
            center(segments[a].from)
                .total_cmp(&center(segments[b].from))
                .then_with(|| segments[a].flow.cmp(&segments[b].flow))
        });
        let mut y = down[v].0;
        for &si in list.iter() {
            seg_in_y[si] = y;
            y += (segments[si].value * scale) as f32;
        }
    }
    (seg_out_y, seg_in_y)
}

#[allow(clippy::too_many_arguments)]
fn foreign_band_hits(
    node: usize,
    gap_col: usize,
    (ly0, ly1): (f32, f32),
    (t0, t1): (f32, f32),
    segments: &[Seg],
    flows: &[(usize, usize, f64)],
    seg_out_y: &[f32],
    seg_in_y: &[f32],
    scale: f64,
) -> usize {
    let mut hits = 0usize;
    for (si, seg) in segments.iter().enumerate() {
        if seg.col != gap_col {
            continue;
        }
        let (orig_from, orig_to, _) = flows[seg.flow];
        if orig_from == node || orig_to == node {
            continue;
        }
        let a = seg_out_y[si];
        let b = seg_in_y[si];
        let w = (seg.value * scale) as f32;
        // Sample the exact SVG cubic Bezier `C (mid, a) (mid, b) (x1, b)`
        // parametrically: X(u) = 1.5u - 1.5u^2 + u^3, Y_frac(u) = 3u^2 - 2u^3.
        let overlaps = (0..=24).any(|step| {
            let u = step as f32 / 24.0;
            let x_frac = 1.5 * u - 1.5 * u * u + u * u * u;
            if x_frac < t0 - 0.02 || x_frac > t1 + 0.02 {
                return false;
            }
            let s = 3.0 * u * u - 2.0 * u * u * u;
            let top = a + (b - a) * s;
            let bot = top + w;
            top < ly1 - 0.5 && bot > ly0 + 0.5
        });
        if overlaps {
            hits += 1;
        }
    }
    hits
}

/// A line of comma-separated values, a value in quotes keeping its commas
/// (`""` a quote in it).
fn csv(line: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut field = String::new();
    let mut chars = line.chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut field).trim().to_owned()),
            c => field.push(c),
        }
    }
    if quoted {
        return None;
    }
    out.push(field.trim().to_owned());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flows_stand_in_columns_by_their_distance() {
        let d = from_mermaid(
            "sankey-beta\nSolar,Grid,60\nWind,Grid,40\nGrid,Homes,55\nGrid,\"Industry, heavy\",45\n",
        )
        .unwrap();
        assert_eq!(
            d.nodes,
            ["Solar", "Grid", "Wind", "Homes", "Industry, heavy"]
        );
        assert_eq!(columns(&d).unwrap(), [0, 1, 0, 2, 2]);
        let svg = draw(&d, &Look::default()).unwrap();
        assert!(
            svg.contains(">Grid 100<") && svg.contains("fill-opacity"),
            "{svg}"
        );
        assert!(
            from_mermaid("sankey-beta\na,b,1\nb,a,1\n").is_none(),
            "a circle"
        );
        assert!(from_mermaid("sankey-beta\na,b\n").is_none());
    }

    /// The rects of `svg`: its nodes, `NODE` wide, and the backings of
    /// its names, with round corners.
    fn rects(svg: &str) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
        let (mut nodes, mut names) = (Vec::new(), Vec::new());
        for tag in svg.split("<rect ").skip(1) {
            let tag = &tag[..tag.find('>').unwrap()];
            let value = |name: &str| -> f32 {
                tag.split_whitespace()
                    .find_map(|pair| pair.strip_prefix(name)?.strip_prefix("=\""))
                    .and_then(|rest| rest.trim_end_matches(['"', '/']).parse().ok())
                    .unwrap()
            };
            let rect = [value("x"), value("y"), value("width"), value("height")];
            if tag.contains("rx=") {
                names.push(rect);
            } else if rect[2] == NODE {
                nodes.push(rect);
            }
        }
        (nodes, names)
    }

    fn cross(a: [f32; 4], b: [f32; 4]) -> bool {
        a[0] < b[0] + b[2] - 0.5
            && b[0] < a[0] + a[2] - 0.5
            && a[1] < b[1] + b[3] - 0.5
            && b[1] < a[1] + a[3] - 0.5
    }

    #[test]
    fn a_name_runs_over_no_node_and_no_other_name() {
        let d = from_mermaid(
            "sankey-beta\nCoal and lignite mining,Power stations east,500\nNatural gas imports,Power stations east,300\nPower stations east,Transmission grid north,700\nPower stations east,Conversion losses,100\nTransmission grid north,Regional distribution,650\nTransmission grid north,Line losses,50\nRegional distribution,Households and small business,400\nRegional distribution,Industrial customers,250\n",
        )
        .unwrap();
        let svg = draw(&d, &Look::default()).unwrap();
        let (nodes, names) = rects(&svg);
        assert_eq!(nodes.len(), d.nodes.len());
        assert_eq!(names.len(), d.nodes.len());
        for (i, name) in names.iter().enumerate() {
            for node in &nodes {
                assert!(!cross(*name, *node), "name {name:?} over node {node:?}");
            }
            for other in &names[i + 1..] {
                assert!(!cross(*name, *other), "{name:?} over {other:?}");
            }
        }
        // Short names keep the page's width.
        let short = from_mermaid("sankey-beta\nA,B,5\nB,C,3\nB,D,2\n").unwrap();
        let svg = draw(&short, &Look::default()).unwrap();
        let (nodes, _) = rects(&svg);
        let right = nodes.iter().map(|r| r[0] + r[2]).fold(0.0, f32::max);
        assert!((right - WIDTH).abs() < 0.5, "{right}");
    }

    /// Evaluates a Sankey band SVG path `d` at any `x` into `(y_top, y_bot)` if
    /// the band spans `x`.
    fn band_y_at(d: &str, query_x: f32) -> Option<(f32, f32)> {
        // Parse M/L/C commands into top and bottom piecewise segments.
        let mut nums = Vec::new();
        let mut cmds = Vec::new();
        let mut cur = String::new();
        for ch in d.chars() {
            if matches!(ch, 'M' | 'L' | 'C' | 'Z') {
                if !cur.trim().is_empty() {
                    nums.push(cur.trim().parse::<f32>().ok()?);
                    cur.clear();
                }
                cmds.push((ch, nums.len()));
            } else if ch.is_whitespace() || ch == ',' {
                if !cur.trim().is_empty() {
                    nums.push(cur.trim().parse::<f32>().ok()?);
                    cur.clear();
                }
            } else {
                cur.push(ch);
            }
        }
        // Sample every cubic/line segment densely and take min/max y near query_x.
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut pt = (0.0f32, 0.0f32);
        for w in cmds.windows(2) {
            let (cmd, start) = w[0];
            let end = w[1].1;
            let args = &nums[start..end];
            match cmd {
                'M' if args.len() >= 2 => pt = (args[0], args[1]),
                'L' if args.len() >= 2 => {
                    let next = (args[0], args[1]);
                    let (x0, x1) = (pt.0.min(next.0), pt.0.max(next.0));
                    if query_x >= x0 - 0.1 && query_x <= x1 + 0.1 && (next.0 - pt.0).abs() > 0.1 {
                        let t = ((query_x - pt.0) / (next.0 - pt.0)).clamp(0.0, 1.0);
                        let y = pt.1 + (next.1 - pt.1) * t;
                        min_y = min_y.min(y);
                        max_y = max_y.max(y);
                    }
                    pt = next;
                }
                'C' if args.len() >= 6 => {
                    let (p0, p1, p2, p3) = (
                        pt,
                        (args[0], args[1]),
                        (args[2], args[3]),
                        (args[4], args[5]),
                    );
                    let (x0, x1) = (p0.0.min(p3.0), p0.0.max(p3.0));
                    if query_x >= x0 - 0.1 && query_x <= x1 + 0.1 {
                        for step in 0..=40 {
                            let t = step as f32 / 40.0;
                            let u = 1.0 - t;
                            let x = u * u * u * p0.0
                                + 3.0 * u * u * t * p1.0
                                + 3.0 * u * t * t * p2.0
                                + t * t * t * p3.0;
                            if (x - query_x).abs() <= (x1 - x0) / 30.0 + 0.5 {
                                let y = u * u * u * p0.1
                                    + 3.0 * u * u * t * p1.1
                                    + 3.0 * u * t * t * p2.1
                                    + t * t * t * p3.1;
                                min_y = min_y.min(y);
                                max_y = max_y.max(y);
                            }
                        }
                    }
                    pt = p3;
                }
                _ => {}
            }
        }
        (min_y < max_y).then_some((min_y, max_y))
    }

    #[test]
    fn power_budget_skip_band_clears_bars_and_labels_clear_foreign_bands() {
        let source = "\
---
title: Power Budget Sankey
---
sankey-beta
Solar Wing Port,MPPT Bus,14.0
Solar Wing Starboard,MPPT Bus,14.0
MMRTG Core x2,HV Main Bus,0.5
MPPT Bus,HV Main Bus,26.2
MPPT Bus,Conversion Loss,1.8
HV Main Bus,ECLSS & Sabatier,9.4
HV Main Bus,Cryo Boil-Off Cooler,5.2
HV Main Bus,Battery Recharge,4.6
HV Main Bus,Rover & Drone Pad,3.1
HV Main Bus,Ka-Band & Avionics,2.4
HV Main Bus,Thermal Reject,2.0
ECLSS & Sabatier,O2 Electrolyzer,4.8
ECLSS & Sabatier,CH4 Reactor,4.6
";
        let d = from_mermaid(source).unwrap();
        let svg = draw(&d, &Look::default()).unwrap();
        let (node_rects, name_rects) = rects(&svg);
        assert_eq!(node_rects.len(), d.nodes.len());
        assert_eq!(name_rects.len(), d.nodes.len());

        // Extract every band path in flow order.
        let mut band_paths = Vec::new();
        for chunk in svg.split("<path d=\"").skip(1) {
            let path = chunk.split('"').next().unwrap();
            band_paths.push(path);
        }
        assert_eq!(band_paths.len(), d.flows.len());

        // 1. No band overlaps a bar it does not connect.
        for (fi, &(from, to, _)) in d.flows.iter().enumerate() {
            let path = band_paths[fi];
            for (ni, bar) in node_rects.iter().enumerate() {
                if ni == from || ni == to {
                    continue;
                }
                let mid_x = bar[0] + bar[2] * 0.5;
                if let Some((bt, bb)) = band_y_at(path, mid_x) {
                    assert!(
                        bb <= bar[1] + 0.5 || bt >= bar[1] + bar[3] - 0.5,
                        "flow {}->{} overlaps unrelated bar {} ({bar:?}) at x={mid_x}: band {bt}..{bb}",
                        d.nodes[from],
                        d.nodes[to],
                        d.nodes[ni]
                    );
                }
            }
        }

        // 2. No label overlaps any foreign band (a band not incident to its node),
        //    any node bar, or any other label.
        for (ni, label) in name_rects.iter().enumerate() {
            for bar in &node_rects {
                assert!(!cross(*label, *bar), "label {} overlaps bar", d.nodes[ni]);
            }
            for other in &name_rects[ni + 1..] {
                assert!(!cross(*label, *other), "labels overlap");
            }
            for (fi, &(from, to, _)) in d.flows.iter().enumerate() {
                if from == ni || to == ni {
                    continue;
                }
                let path = band_paths[fi];
                for step in 1..8 {
                    let qx = label[0] + label[2] * (step as f32 / 8.0);
                    if let Some((bt, bb)) = band_y_at(path, qx) {
                        assert!(
                            bb <= label[1] + 0.5 || bt >= label[1] + label[3] - 0.5,
                            "label {} ({label:?}) overlaps foreign flow {}->{} at x={qx}: band {bt}..{bb}",
                            d.nodes[ni],
                            d.nodes[from],
                            d.nodes[to]
                        );
                    }
                }
            }
        }
    }
}
