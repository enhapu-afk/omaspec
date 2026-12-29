//! Alignment, fan-out spines, orthogonal wire routing, hops, and arrowheads.

use super::*;

/// `(this wire's lane, how many wires share the two nodes)`.
pub(super) fn lane_of(
    wires: &[Wire],
    index: usize,
    ends: (usize, usize),
    pair: impl Fn(&Wire) -> (usize, usize),
) -> (usize, usize) {
    let mut lane = 0;
    let mut lanes = 0;
    for (at, wire) in wires.iter().enumerate() {
        if pair(wire) == ends {
            if at < index {
                lane += 1;
            }
            lanes += 1;
        }
    }
    (lane, lanes)
}

/// Pulls each child onto the ports it shares with an already placed child,
/// so a bundle of signals runs level. A child that would then cover another
/// in the same column stays where the rank put it.
pub(super) fn align_children(block: &Block, children: &mut [ChildAt]) {
    if children.is_empty() {
        return;
    }
    let mut y: Vec<f32> = children.iter().map(|child| child.y).collect();
    let h: Vec<f32> = children.iter().map(|child| child.layout.height).collect();
    let x: Vec<f32> = children.iter().map(|child| child.x).collect();
    let w: Vec<f32> = children.iter().map(|child| child.layout.width).collect();
    let mut links = Vec::new();
    for wire in &block.wires {
        let End::Port {
            block: from_name,
            port: from_port,
        } = &wire.from
        else {
            continue;
        };
        let End::Port {
            block: to_name,
            port: to_port,
        } = &wire.to
        else {
            continue;
        };
        let Some(from) = block
            .blocks
            .iter()
            .position(|child| child.name == from_name.as_str())
        else {
            continue;
        };
        let Some(to) = block
            .blocks
            .iter()
            .position(|child| child.name == to_name.as_str())
        else {
            continue;
        };
        if from == to {
            continue;
        }
        let from_y = port_dot(
            &block.blocks[from],
            &children[from].layout,
            (0.0, 0.0),
            from_port,
            true,
        )
        .1;
        let to_y = port_dot(
            &block.blocks[to],
            &children[to].layout,
            (0.0, 0.0),
            to_port,
            false,
        )
        .1;
        links.push((from, from_y, to, to_y));
    }
    align_ports(&mut y, &h, &x, &w, &links, 0);
    for (child, y) in children.iter_mut().zip(y) {
        child.y = y;
    }
}

/// Puts a frame port on the inner port its wire meets, so that wire is level.
pub(super) fn snap_frame_dots(
    block: &Block,
    children: &[ChildAt],
    input_at: &mut [(f32, f32)],
    output_at: &mut [(f32, f32)],
) {
    for wire in &block.wires {
        match (&wire.from, &wire.to) {
            (End::Boundary(name), End::Port { block: child, port }) => {
                if let Some(y) = child_pin_y(block, children, child, port, false) {
                    set_dot(&block.inputs, input_at, name, y);
                }
            }
            (End::Port { block: child, port }, End::Boundary(name)) => {
                if let Some(y) = child_pin_y(block, children, child, port, true) {
                    set_dot(&block.outputs, output_at, name, y);
                }
            }
            (End::Boundary(src), End::Boundary(dst)) => {
                if let Some(index) = block
                    .inputs
                    .iter()
                    .position(|port| port.name == src.as_str())
                {
                    set_dot(&block.outputs, output_at, dst, input_at[index].1);
                }
            }
            (End::Port { .. }, End::Port { .. }) => {}
        }
    }
}

fn child_pin_y(
    block: &Block,
    children: &[ChildAt],
    name: &str,
    port: &str,
    source: bool,
) -> Option<f32> {
    let index = block.blocks.iter().position(|child| child.name == name)?;
    let child = &children[index];
    Some(
        port_dot(
            &block.blocks[index],
            &child.layout,
            (child.x, child.y),
            port,
            source,
        )
        .1,
    )
}

fn set_dot(ports: &[Port], dots: &mut [(f32, f32)], name: &str, y: f32) {
    if let Some(index) = ports.iter().position(|port| port.name == name) {
        dots[index].1 = y;
    }
}

/// Same as [`align_children`], for the blocks and boundary signals of the
/// whole diagram. The first block stays; the others slide onto its ports.
pub(super) fn align_placed(diagram: &Diagram, placed: &mut [Placed]) {
    if placed.is_empty() {
        return;
    }
    let mut y: Vec<f32> = placed.iter().map(|item| item.rect.y).collect();
    let h: Vec<f32> = placed.iter().map(|item| item.rect.h).collect();
    let x: Vec<f32> = placed.iter().map(|item| item.rect.x).collect();
    let w: Vec<f32> = placed.iter().map(|item| item.rect.w).collect();
    let mut links = Vec::new();
    for wire in &diagram.wires {
        let from = node_index(diagram, &wire.from);
        let to = node_index(diagram, &wire.to);
        if from == to {
            continue;
        }
        let from_y = pin(diagram, placed, &wire.from, true).1 - placed[from].rect.y;
        let to_y = pin(diagram, placed, &wire.to, false).1 - placed[to].rect.y;
        links.push((from, from_y, to, to_y));
    }
    let anchor = if diagram.blocks.is_empty() {
        0
    } else {
        diagram.inputs.len()
    };
    align_ports(&mut y, &h, &x, &w, &links, anchor);
    for (item, y) in placed.iter_mut().zip(y) {
        item.rect.y = y;
    }
}

/// `links` is `(from node, y in that node, to node, y in that node)`.
fn align_ports(
    y: &mut [f32],
    h: &[f32],
    x: &[f32],
    w: &[f32],
    links: &[(usize, f32, usize, f32)],
    anchor: usize,
) {
    let n = y.len();
    if n == 0 || anchor >= n {
        return;
    }
    let mut fixed = vec![false; n];
    fixed[anchor] = true;
    for _ in 0..n {
        let mut changed = false;
        for node in 0..n {
            if fixed[node] {
                continue;
            }
            let mut wants = Vec::new();
            for &(from, from_y, to, to_y) in links {
                if to == node && from != node && fixed[from] {
                    wants.push(y[from] + from_y - to_y);
                }
                if from == node && to != node && fixed[to] {
                    wants.push(y[to] + to_y - from_y);
                }
            }
            if wants.is_empty() || wants.iter().any(|want| (want - wants[0]).abs() > 0.5) {
                continue;
            }
            let new_y = wants[0];
            let bottom = new_y + h[node];
            // Same column means the boxes overlap horizontally. A narrower
            // block is centered, so its left edge is not the column's edge.
            let hit = (0..n).any(|other| {
                other != node
                    && x[node] < x[other] + w[other] + 1.0
                    && x[other] < x[node] + w[node] + 1.0
                    && new_y < y[other] + h[other] - 0.5
                    && bottom > y[other] + 0.5
            });
            if hit {
                continue;
            }
            y[node] = new_y;
            fixed[node] = true;
            changed = true;
        }
        if !changed {
            break;
        }
    }
}

/// Lines up the left edge of every block that shares a column. The rank
/// centers a narrower block, so its ports would otherwise sit a few pixels
/// off the rest of the column.
pub(super) fn align_left_edges(placed: &mut [Placed]) {
    let mut x: Vec<f32> = placed.iter().map(|item| item.rect.x).collect();
    let w: Vec<f32> = placed.iter().map(|item| item.rect.w).collect();
    share_left_edge(&mut x, &w);
    for (item, x) in placed.iter_mut().zip(x) {
        item.rect.x = x;
    }
}

pub(super) fn align_left_edges_at(children: &mut [ChildAt]) {
    let mut x: Vec<f32> = children.iter().map(|child| child.x).collect();
    let w: Vec<f32> = children.iter().map(|child| child.layout.width).collect();
    share_left_edge(&mut x, &w);
    for (child, x) in children.iter_mut().zip(x) {
        child.x = x;
    }
}

fn share_left_edge(x: &mut [f32], w: &[f32]) {
    let n = x.len();
    let mut used = vec![false; n];
    for start in 0..n {
        if used[start] {
            continue;
        }
        let mut group = vec![start];
        used[start] = true;
        let mut left = x[start];
        let mut right = x[start] + w[start];
        let mut grew = true;
        while grew {
            grew = false;
            for other in 0..n {
                if used[other] {
                    continue;
                }
                let other_left = x[other];
                let other_right = other_left + w[other];
                if other_left < right + 1.0 && left < other_right + 1.0 {
                    used[other] = true;
                    group.push(other);
                    left = left.min(other_left);
                    right = right.max(other_right);
                    grew = true;
                }
            }
        }
        for index in group {
            x[index] = left;
        }
    }
}

/// Bend x of each wire that shares its source with another forward wire.
/// `end_at` is `(from pin, to pin, from node)`.
pub(super) fn fan_spines(
    count: usize,
    rects: &[graph::Rect],
    mut end_at: impl FnMut(usize) -> ((f32, f32), (f32, f32), usize),
) -> Vec<Option<f32>> {
    let ends: Vec<_> = (0..count).map(&mut end_at).collect();
    let mut spines = vec![None; count];
    let mut seen = vec![false; count];
    for start in 0..count {
        if seen[start] {
            continue;
        }
        let mut group = vec![start];
        seen[start] = true;
        for other in start + 1..count {
            // Grouping is by the caller: wires are visited in order and the
            // source pin identifies the output. Compared below via the pin.
            if (ends[other].0.0 - ends[start].0.0).abs() < 0.5
                && (ends[other].0.1 - ends[start].0.1).abs() < 0.5
            {
                group.push(other);
                seen[other] = true;
            }
        }
        let from = ends[start].0;
        let forward: Vec<(f32, f32)> = group
            .iter()
            .map(|&index| ends[index].1)
            .filter(|to| to.0 > from.0 + FORK)
            .collect();
        if forward.len() < 2 {
            continue;
        }
        let min_left = forward.iter().map(|to| to.0).fold(f32::MAX, f32::min);
        let gap_left = from.0 + 6.0;
        let gap_right = min_left - 6.0;
        if gap_right <= gap_left {
            continue;
        }
        let spine = (gap_left + gap_right) / 2.0;
        let top = forward.iter().map(|to| to.1).fold(from.1, f32::min);
        let bottom = forward.iter().map(|to| to.1).fold(from.1, f32::max);
        if vertical_hits(spine, top, bottom, rects, ends[start].2, ends[start].2) {
            continue;
        }
        for index in group {
            if ends[index].1.0 > from.0 + FORK {
                spines[index] = Some(spine);
            }
        }
    }
    spines
}

/// One dot where the branches leave the stem. Several wires share the corner.
pub(super) fn paint_junction(
    canvas: &mut Canvas,
    skin: &Skin,
    at: (f32, f32),
    seen: &mut Vec<(f32, f32)>,
) {
    if seen
        .iter()
        .any(|prev| (prev.0 - at.0).abs() < 0.5 && (prev.1 - at.1).abs() < 0.5)
    {
        return;
    }
    seen.push(at);
    canvas.ellipse(Layer::Front, at, (DOT, DOT), Some(skin.arrow.color), None);
}

/// The corner where a fan-out leaves the stem, when this wire is one branch.
pub(super) fn branch_point(spine: Option<f32>, points: &[(f32, f32)]) -> Option<(f32, f32)> {
    let x = spine?;
    if points.len() >= 3 && (points[1].0 - x).abs() < 0.5 && (points[1].1 - points[0].1).abs() < 0.5
    {
        Some((points[1].0, points[1].1))
    } else {
        None
    }
}

/// Pulls any top-level input boundary whose only targets lie two or more
/// columns to the right into the column just before its earliest target
/// (right-aligned to that column's right edge, symmetric with early outputs
/// that sit in the column after their source). This keeps skip-inputs out of
/// earlier columns' wires and avoids avoidable crossings.
pub(super) fn pull_skip_inputs(diagram: &Diagram, placed: &mut [Placed]) {
    let n_in = diagram.inputs.len();
    if n_in == 0 || placed.len() <= n_in {
        return;
    }
    let cols = columns_of(placed);
    if cols.len() < 3 {
        return;
    }
    let mut col_of = vec![0usize; placed.len()];
    for (ci, (_, _, members)) in cols.iter().enumerate() {
        for &m in members {
            col_of[m] = ci;
        }
    }
    let mut col_members: Vec<Vec<usize>> = cols.iter().map(|(_, _, m)| m.clone()).collect();
    for i in 0..n_in {
        if col_of[i] != 0 {
            continue;
        }
        let mut min_target_col = usize::MAX;
        let mut target_ys = Vec::new();
        for wire in &diagram.wires {
            if node_index(diagram, &wire.from) == i {
                let to_i = node_index(diagram, &wire.to);
                min_target_col = min_target_col.min(col_of[to_i]);
                target_ys.push(pin(diagram, placed, &wire.to, false).1);
            }
        }
        if target_ys.is_empty() || min_target_col < 2 || min_target_col == usize::MAX {
            continue;
        }
        let dst_col = min_target_col - 1;
        let new_x = cols[dst_col].1 - placed[i].rect.w;
        if new_x < cols[dst_col - 1].1 + 16.0 {
            continue;
        }
        let avg_y = target_ys.iter().sum::<f32>() / target_ys.len() as f32;
        let h = placed[i].rect.h;
        let want_y = avg_y - h / 2.0;
        let mut occupied: Vec<(f32, f32)> = col_members[dst_col]
            .iter()
            .filter(|&&m| m != i)
            .map(|&m| (placed[m].rect.y, placed[m].rect.y + placed[m].rect.h))
            .collect();
        occupied.sort_by(|a, b| a.0.total_cmp(&b.0));
        let gap = 14.0;
        let mut candidates = Vec::new();
        if !occupied
            .iter()
            .any(|&(top, bot)| want_y < bot + gap && want_y + h > top - gap)
        {
            candidates.push(want_y);
        }
        if let Some(&(first_top, _)) = occupied.first() {
            candidates.push(first_top - gap - h);
        }
        if let Some(&(_, last_bot)) = occupied.last() {
            candidates.push(last_bot + gap);
        }
        for pair in occupied.windows(2) {
            let low = pair[0].1 + gap;
            let high = pair[1].0 - gap - h;
            if high >= low {
                candidates.push(want_y.clamp(low, high));
            }
        }
        let Some(&best_y) = candidates
            .iter()
            .min_by(|a, b| (*a - want_y).abs().total_cmp(&(*b - want_y).abs()))
        else {
            continue;
        };
        placed[i].rect.x = new_x;
        placed[i].rect.y = best_y;
        col_members[0].retain(|&m| m != i);
        col_members[dst_col].push(i);
        col_of[i] = dst_col;
    }
}

fn columns_of(placed: &[Placed]) -> Vec<(f32, f32, Vec<usize>)> {
    let n = placed.len();
    let mut used = vec![false; n];
    let mut cols = Vec::new();
    for start in 0..n {
        if used[start] {
            continue;
        }
        let mut group = vec![start];
        used[start] = true;
        let mut left = placed[start].rect.x;
        let mut right = placed[start].rect.x + placed[start].rect.w;
        let mut grew = true;
        while grew {
            grew = false;
            for other in 0..n {
                if used[other] {
                    continue;
                }
                let ol = placed[other].rect.x;
                let or = ol + placed[other].rect.w;
                if ol < right + 1.0 && left < or + 1.0 {
                    used[other] = true;
                    group.push(other);
                    left = left.min(ol);
                    right = right.max(or);
                    grew = true;
                }
            }
        }
        cols.push((left, right, group));
    }
    cols.sort_by(|a, b| a.0.total_cmp(&b.0));
    cols
}

fn vertical_hits(
    mid: f32,
    y0: f32,
    y1: f32,
    rects: &[graph::Rect],
    skip_a: usize,
    skip_b: usize,
) -> bool {
    let (top, bot) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
    rects.iter().enumerate().any(|(index, rect)| {
        if index == skip_a || index == skip_b {
            return false;
        }
        let left = rect.x - BOX_PAD;
        let right = rect.x + rect.w + BOX_PAD;
        let rtop = rect.y - BOX_PAD;
        let rbot = rect.y + rect.h + BOX_PAD;
        mid > left && mid < right && bot > rtop && top < rbot
    })
}

pub(super) fn simplify(points: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    for point in points {
        if out.last().is_some_and(|prev: &(f32, f32)| {
            (prev.0 - point.0).abs() < 0.1 && (prev.1 - point.1).abs() < 0.1
        }) {
            continue;
        }
        out.push(point);
    }
    out
}

struct Horiz {
    y: f32,
    x0: f32,
    x1: f32,
}

/// A vertical that crosses a horizontal signal bulges to the right, so the
/// crossing is not a join. Collected from the straight wires: a jump is not
/// itself a signal something else should jump.
pub(super) fn hop_paths(wires: &mut [WirePath]) {
    let mut points: Vec<Vec<(f32, f32)>> = wires.iter().map(|wire| wire.points.clone()).collect();
    hop_wires(&mut points);
    for (wire, points) in wires.iter_mut().zip(points) {
        wire.points = points;
    }
}

pub(super) fn hop_wires(wires: &mut [Vec<(f32, f32)>]) {
    let horiz = horizontals_of(wires);
    for points in wires {
        *points = with_hops(points, &horiz);
    }
}

fn horizontals_of(wires: &[Vec<(f32, f32)>]) -> Vec<Horiz> {
    let mut found = Vec::new();
    for points in wires {
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if (a.1 - b.1).abs() >= 0.5 || (a.0 - b.0).abs() <= HOP * 2.0 {
                continue;
            }
            let (x0, x1) = if a.0 <= b.0 { (a.0, b.0) } else { (b.0, a.0) };
            found.push(Horiz { y: a.1, x0, x1 });
        }
    }
    found
}

/// Interior to both segments, by [`HOP`]. A corner, a fan-out tap and the
/// end of a level run share an endpoint, so none of them jumps.
fn with_hops(points: &[(f32, f32)], horiz: &[Horiz]) -> Vec<(f32, f32)> {
    if points.len() < 2 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(points.len());
    out.push(points[0]);
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() > HOP * 2.0 {
            let x = a.0;
            let (top, bot) = if a.1 <= b.1 { (a.1, b.1) } else { (b.1, a.1) };
            let mut crossings = crossing_ys(x, top, bot, horiz);
            if a.1 > b.1 {
                crossings.reverse();
            }
            for y in crossings {
                for point in hop_arc(x, y, b.1 >= a.1) {
                    push_point(&mut out, point);
                }
            }
        }
        push_point(&mut out, b);
    }
    out
}

fn crossing_ys(x: f32, top: f32, bot: f32, horiz: &[Horiz]) -> Vec<f32> {
    let mut ys: Vec<f32> = horiz
        .iter()
        .filter(|run| {
            run.y > top + HOP && run.y < bot - HOP && x > run.x0 + HOP && x < run.x1 - HOP
        })
        .map(|run| run.y)
        .collect();
    ys.sort_by(|a, b| a.total_cmp(b));
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    let mut kept = Vec::new();
    for y in ys {
        if kept.last().is_some_and(|prev| y - prev < HOP * 2.0) {
            continue;
        }
        kept.push(y);
    }
    kept
}

/// Semicircle to the right. `downward` keeps the points in travel order.
fn hop_arc(x: f32, y: f32, downward: bool) -> Vec<(f32, f32)> {
    const STEPS: u32 = 4;
    let mut arc = Vec::with_capacity(STEPS as usize + 1);
    for step in 0..=STEPS {
        let theta =
            -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (step as f32) / (STEPS as f32);
        arc.push((x + HOP * theta.cos(), y + HOP * theta.sin()));
    }
    if !downward {
        arc.reverse();
    }
    arc
}

fn push_point(out: &mut Vec<(f32, f32)>, point: (f32, f32)) {
    if out
        .last()
        .is_some_and(|prev| (prev.0 - point.0).abs() < 0.05 && (prev.1 - point.1).abs() < 0.05)
    {
        return;
    }
    out.push(point);
}

pub(super) struct Head {
    pub(super) shaft: Vec<(f32, f32)>,
    pub(super) tip: (f32, f32),
    pub(super) dir: (f32, f32),
    pub(super) travel: f32,
}

/// The shaft, stopping where the arrow head starts, plus the tip, the
/// direction into the tip, and the head's length.
pub(super) fn shaft_and_head(points: &[(f32, f32)]) -> Head {
    let tip = points[points.len() - 1];
    let mut prev_at = points.len() - 1;
    let (dir, len) = loop {
        if prev_at == 0 {
            break ((1.0, 0.0), 0.0);
        }
        let prev = points[prev_at - 1];
        let (dx, dy) = (tip.0 - prev.0, tip.1 - prev.1);
        let len = (dx * dx + dy * dy).sqrt();
        if len > 0.5 {
            break ((dx / len, dy / len), len);
        }
        prev_at -= 1;
    };
    let travel = HEAD.min(len * 0.75);
    let base = (tip.0 - dir.0 * travel, tip.1 - dir.1 * travel);
    let mut shaft = points[..points.len() - 1].to_vec();
    shaft.push(base);
    Head {
        shaft,
        tip,
        dir,
        travel,
    }
}

pub(super) fn paint_head(
    canvas: &mut Canvas,
    skin: &Skin,
    tip: (f32, f32),
    dir: (f32, f32),
    travel: f32,
) {
    if travel < 0.5 {
        return;
    }
    let base = (tip.0 - dir.0 * travel, tip.1 - dir.1 * travel);
    let side = (-dir.1 * HEAD_HALF, dir.0 * HEAD_HALF);
    let left = (base.0 + side.0, base.1 + side.1);
    let right = (base.0 - side.0, base.1 - side.1);
    if skin.strict {
        canvas.line(Layer::Front, left, tip, skin.arrow);
        canvas.line(Layer::Front, right, tip, skin.arrow);
    } else {
        canvas.polygon(
            Layer::Front,
            &[left, tip, right],
            Some(skin.arrow.color),
            None,
        );
    }
}

/// The longest horizontal run. Consecutive level pieces count as one, so a
/// kink that does not change `y` does not pull the label toward one end.
pub(super) fn longest_horizontal(points: &[(f32, f32)]) -> Option<((f32, f32), (f32, f32))> {
    let mut best = None;
    let mut best_len = 0.0;
    let mut i = 0;
    while i + 1 < points.len() {
        if (points[i].1 - points[i + 1].1).abs() >= 0.5 {
            i += 1;
            continue;
        }
        let start = points[i];
        let mut end = points[i + 1];
        let mut j = i + 1;
        while j + 1 < points.len() && (points[j].1 - points[j + 1].1).abs() < 0.5 {
            end = points[j + 1];
            j += 1;
        }
        let len = (start.0 - end.0).abs();
        if len > best_len {
            best_len = len;
            best = Some((start, end));
        }
        i = j;
    }
    best
}
