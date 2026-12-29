//! Onion layout for hexagonal, clean and onion architectures (REQ-147,
//! [0039](../../../../../docs/adr/0039-an-onion-layout.md)).
//!
//! Nested subgraphs that form a concentric chain (`Adapters > Application >
//! Domain`) are drawn as rings around the core, with driving adapters and
//! inbound ports on the left and driven adapters, repositories and outbound
//! ports on the right.

use std::collections::HashMap;

use mermaid_rs_renderer::EdgeStyle;
use omaspec_uml::graph::Rect;
use omaspec_uml::graph::across::{self, Drawn, Link};
use omaspec_uml::{Family, Font};

use super::shape::{self, Kind, Shape};
use super::{
    COMP_GAP, COMP_PAD, Look, Measured, Member, Palette, Placed, PlacedEdge, Scene, Spot, Tree,
    caps, edge_look, measure_edge, measure_group, measure_leaf, nest, open,
};

const COL_GAP: f32 = 44.0;
const ROW_GAP: f32 = 22.0;
const RING_PAD: f32 = 20.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

/// Lays `tree` out as concentric shells when `explicit` (`layout: onion`) is
/// set or `tree` has concentric rings with inbound and outbound adapters.
pub(super) fn try_layout(
    tree: &Tree,
    palette: &Palette,
    family: Family,
    explicit: bool,
) -> Option<Scene> {
    let chain = concentric_chain(tree)?;
    let k = chain.len();
    let core_sub = *chain.last()?;
    let core_leaves = leaf_ids(tree, Spot::In(core_sub));
    if core_leaves.is_empty() {
        return None;
    }

    let depth_of = build_depths(tree, &chain);
    let sides = classify_sides(tree, &chain, &depth_of);
    if !explicit && !qualifies_automatically(tree, &chain, &depth_of, &sides) {
        return None;
    }

    // Lay out the innermost core subgraph with the standard graph layout.
    let mut core_group = measure_group(tree, core_sub, palette, family, false)?;
    if core_group.children.nodes.is_empty() {
        let inner = open::layout_open(tree, Spot::In(core_sub), palette, family)?;
        let header_w = core_group.item.title.width;
        let gap = COMP_GAP;
        core_group.width = header_w.max(inner.width) + COMP_PAD * 2.0;
        core_group.height = COMP_PAD + core_group.item.header_h + gap + inner.height + COMP_PAD;
        core_group.item.gap = gap;
        core_group.children = inner;
    }

    // Measure every outer ring shell (`0..k-1`) and all non-core leaf boxes.
    let mut ring_shells: Vec<Option<Measured>> = Vec::with_capacity(k);
    for &sub in &chain[..k - 1] {
        ring_shells.push(Some(measure_group(tree, sub, palette, family, true)?));
    }
    ring_shells.push(Some(core_group));

    let mut leaves: HashMap<String, Measured> = HashMap::new();
    for id in leaf_ids(tree, Spot::Root) {
        leaves.insert(id.clone(), measure_leaf(tree, &id, palette, family)?);
    }
    for &sub in &chain[..k - 1] {
        for id in leaf_ids(tree, Spot::In(sub)) {
            leaves.insert(id.clone(), measure_leaf(tree, &id, palette, family)?);
        }
    }

    // Extra horizontal room between adjacent rings for labels on crossing arrows.
    let label_gap = max_crossing_label_width(tree, &depth_of, palette, family);
    let band_gap = (COL_GAP + label_gap * 0.6).max(COL_GAP);

    // Size rings inside-out around `(0, 0)` center, storing local offsets and
    // final sizes, then shift everything so top-left is `(0, 0)`.
    let mut ring_rects = vec![Rect::default(); k];
    let core_ref = ring_shells[k - 1].as_ref()?;
    ring_rects[k - 1] = Rect {
        x: -core_ref.width / 2.0,
        y: -core_ref.height / 2.0,
        w: core_ref.width,
        h: core_ref.height,
    };

    let mut leaf_rects: HashMap<String, Rect> = HashMap::new();
    for d in (0..k - 1).rev() {
        let sub = chain[d];
        let inner = ring_rects[d + 1];
        let shell = ring_shells[d].as_ref()?;
        let (left_ids, right_ids) = split_spot_leaves(tree, Spot::In(sub), &sides);
        let (lw, lh) = column_size(&left_ids, &leaves);
        let (rw, rh) = column_size(&right_ids, &leaves);

        let left_space = if lw > 0.0 { lw + band_gap } else { 0.0 };
        let right_space = if rw > 0.0 { rw + band_gap } else { 0.0 };
        let content_h = inner.h.max(lh).max(rh);
        let top_band = COMP_PAD + shell.item.header_h + RING_PAD;
        let min_w = shell.item.title.width + COMP_PAD * 2.0;

        let mut x_left = inner.x - left_space - RING_PAD;
        let mut x_right = inner.x + inner.w + right_space + RING_PAD;
        if x_right - x_left < min_w {
            let extra = (min_w - (x_right - x_left)) / 2.0;
            x_left -= extra;
            x_right += extra;
        }
        let mid_y = inner.y + inner.h / 2.0;
        let body_top = mid_y - content_h / 2.0;
        let y_top = body_top - top_band;
        let h = top_band + content_h + RING_PAD;

        place_column(
            &left_ids,
            &leaves,
            inner.x - band_gap - lw,
            mid_y,
            &mut leaf_rects,
        );
        place_column(
            &right_ids,
            &leaves,
            inner.x + inner.w + band_gap,
            mid_y,
            &mut leaf_rects,
        );

        ring_rects[d] = Rect {
            x: x_left,
            y: y_top,
            w: x_right - x_left,
            h,
        };
    }

    // Place root external columns outside `ring_rects[0]`.
    let outer = ring_rects[0];
    let outer_mid_y = outer.y + outer.h / 2.0;
    let (ext_left, ext_right) = split_spot_leaves(tree, Spot::Root, &sides);
    let (el_w, _) = column_size(&ext_left, &leaves);
    place_column(
        &ext_left,
        &leaves,
        outer.x - band_gap - el_w,
        outer_mid_y,
        &mut leaf_rects,
    );
    place_column(
        &ext_right,
        &leaves,
        outer.x + outer.w + band_gap,
        outer_mid_y,
        &mut leaf_rects,
    );

    // Normalize all coordinates so minimum `(x, y)` is `(0, 0)`.
    let mut min_x = ring_rects[0].x;
    let mut min_y = ring_rects[0].y;
    let mut max_x = ring_rects[0].x + ring_rects[0].w;
    let mut max_y = ring_rects[0].y + ring_rects[0].h;
    for r in leaf_rects.values() {
        min_x = min_x.min(r.x);
        min_y = min_y.min(r.y);
        max_x = max_x.max(r.x + r.w);
        max_y = max_y.max(r.y + r.h);
    }
    let (dx, dy) = (-min_x, -min_y);
    for r in &mut ring_rects {
        r.x += dx;
        r.y += dy;
    }
    for r in leaf_rects.values_mut() {
        r.x += dx;
        r.y += dy;
    }

    // Shift core children into global coordinates inside `ring_rects[k - 1]`.
    if let Some(core_measured) = &mut ring_shells[k - 1] {
        let cr = ring_rects[k - 1];
        let ox = cr.x + (cr.w - core_measured.children.width) / 2.0;
        let oy = cr.y + COMP_PAD + core_measured.item.header_h + core_measured.item.gap;
        core_measured.children.offset(ox, oy);
    }

    let mut scene = assemble_spot(
        tree,
        Spot::Root,
        &chain,
        &ring_rects,
        &mut ring_shells,
        &mut leaves,
        &leaf_rects,
        (max_x - min_x, max_y - min_y),
    )?;
    route_onion_edges(tree, &mut scene, palette, family)?;
    Some(scene)
}

/// Returns the single nested subgraph chain `[outermost .. innermost]`, or
/// `None` when the diagram has zero subgraphs or branching sibling subgraphs.
fn concentric_chain(tree: &Tree) -> Option<Vec<usize>> {
    if tree.graph.subgraphs.is_empty() {
        return None;
    }
    let mut roots = tree
        .parent
        .iter()
        .enumerate()
        .filter_map(|(idx, p)| p.is_none().then_some(idx));
    let first = roots.next()?;
    if roots.next().is_some() {
        return None;
    }
    let mut chain = vec![first];
    let mut cur = first;
    while chain.len() <= tree.graph.subgraphs.len() {
        let mut children = tree
            .parent
            .iter()
            .enumerate()
            .filter_map(|(idx, p)| (*p == Some(cur)).then_some(idx));
        match (children.next(), children.next()) {
            (None, _) => break,
            (Some(sole), None) => {
                if chain.contains(&sole) {
                    return None;
                }
                chain.push(sole);
                cur = sole;
            }
            (Some(_), Some(_)) => return None,
        }
    }
    (chain.len() == tree.graph.subgraphs.len()).then_some(chain)
}

fn leaf_ids(tree: &Tree, spot: Spot) -> Vec<String> {
    tree.members(spot)
        .into_iter()
        .filter_map(|m| match m {
            Member::Leaf(id) => Some(id),
            Member::Group(_) => None,
        })
        .collect()
}

fn build_depths(tree: &Tree, chain: &[usize]) -> HashMap<String, usize> {
    let mut map = HashMap::new();
    for id in leaf_ids(tree, Spot::Root) {
        map.insert(id, 0);
    }
    for (i, &sub) in chain.iter().enumerate() {
        for id in leaf_ids(tree, Spot::In(sub)) {
            map.insert(id, i + 1);
        }
    }
    map
}

fn classify_sides(
    tree: &Tree,
    chain: &[usize],
    depth_of: &HashMap<String, usize>,
) -> HashMap<String, Side> {
    let core_depth = chain.len();
    let mut sides = HashMap::new();
    let mut non_core = Vec::new();
    for id in leaf_ids(tree, Spot::Root) {
        non_core.push(id);
    }
    for &sub in &chain[..chain.len().saturating_sub(1)] {
        for id in leaf_ids(tree, Spot::In(sub)) {
            non_core.push(id);
        }
    }
    for id in &non_core {
        let d = depth_of.get(id).copied().unwrap_or(0);
        let mut into_inner = 0usize;
        let mut from_inner = 0usize;
        for (edge, meet) in tree.graph.edges.iter().zip(&tree.meets) {
            if meet.hidden || meet.inward {
                continue;
            }
            if &edge.from == id
                && let Some(&td) = depth_of.get(&edge.to)
                && td > d
            {
                if edge.style == EdgeStyle::Dotted {
                    from_inner += 2;
                } else {
                    into_inner += 2;
                }
            }
            if &edge.to == id
                && let Some(&fd) = depth_of.get(&edge.from)
                && fd > d
            {
                from_inner += 2;
            }
        }
        if into_inner > from_inner {
            sides.insert(id.clone(), Side::Left);
        } else if from_inner > into_inner
            || matches!(tree.kinds.get(id), Some(Kind::Node(Shape::Cylinder)))
        {
            sides.insert(id.clone(), Side::Right);
        }
    }
    // Propagate from already-classified neighbors across outer links.
    for _ in 0..3 {
        for id in &non_core {
            if sides.contains_key(id) {
                continue;
            }
            let mut left_votes = 0usize;
            let mut right_votes = 0usize;
            for (edge, meet) in tree.graph.edges.iter().zip(&tree.meets) {
                if meet.hidden || meet.inward {
                    continue;
                }
                if &edge.from == id
                    && let Some(&s) = sides.get(&edge.to)
                {
                    if edge.style == EdgeStyle::Dotted {
                        right_votes += 1;
                    } else if s == Side::Left {
                        left_votes += 1;
                    } else {
                        right_votes += 1;
                    }
                }
                if &edge.to == id
                    && let Some(&s) = sides.get(&edge.from)
                {
                    if s == Side::Right {
                        right_votes += 1;
                    } else {
                        left_votes += 1;
                    }
                }
            }
            if left_votes > right_votes && core_depth > 0 {
                sides.insert(id.clone(), Side::Left);
            } else if right_votes > left_votes {
                sides.insert(id.clone(), Side::Right);
            }
        }
    }
    for (idx, id) in non_core.into_iter().enumerate() {
        sides.entry(id).or_insert(if idx % 2 == 0 {
            Side::Left
        } else {
            Side::Right
        });
    }
    sides
}

fn qualifies_automatically(
    tree: &Tree,
    chain: &[usize],
    depth_of: &HashMap<String, usize>,
    sides: &HashMap<String, Side>,
) -> bool {
    let k = chain.len();
    if k < 2 {
        return false;
    }
    let left_count = sides.values().filter(|&&s| s == Side::Left).count();
    let right_count = sides.values().filter(|&&s| s == Side::Right).count();
    if left_count == 0 || right_count == 0 {
        return false;
    }
    if k >= 3 {
        return true;
    }
    let dotted_inward = tree.graph.edges.iter().zip(&tree.meets).any(|(e, m)| {
        !m.hidden
            && e.style == EdgeStyle::Dotted
            && depth_of
                .get(&e.from)
                .zip(depth_of.get(&e.to))
                .is_some_and(|(fd, td)| td > fd)
    });
    let touches_ring = |id: &str| {
        tree.graph.edges.iter().zip(&tree.meets).any(|(e, m)| {
            !m.hidden
                && !m.inward
                && ((e.from == id && depth_of.get(&e.to).copied().unwrap_or(0) > 0)
                    || (e.to == id && depth_of.get(&e.from).copied().unwrap_or(0) > 0))
        })
    };
    let (ext_left, ext_right) = split_spot_leaves(tree, Spot::Root, sides);
    let ext_left_touch = ext_left.iter().filter(|id| touches_ring(id)).count();
    let ext_right_touch = ext_right.iter().filter(|id| touches_ring(id)).count();
    dotted_inward
        || (ext_left_touch > 0 && ext_right_touch > 0 && ext_left_touch + ext_right_touch >= 3)
}

fn split_spot_leaves(
    tree: &Tree,
    spot: Spot,
    sides: &HashMap<String, Side>,
) -> (Vec<String>, Vec<String>) {
    let mut left = Vec::new();
    let mut right = Vec::new();
    for id in leaf_ids(tree, spot) {
        match sides.get(&id).copied().unwrap_or(Side::Left) {
            Side::Left => left.push(id),
            Side::Right => right.push(id),
        }
    }
    (left, right)
}

fn column_size(ids: &[String], leaves: &HashMap<String, Measured>) -> (f32, f32) {
    if ids.is_empty() {
        return (0.0, 0.0);
    }
    let mut w = 0.0f32;
    let mut h = 0.0f32;
    for (i, id) in ids.iter().enumerate() {
        if let Some(m) = leaves.get(id) {
            w = w.max(m.width);
            h += m.height;
            if i > 0 {
                h += ROW_GAP;
            }
        }
    }
    (w, h)
}

fn place_column(
    ids: &[String],
    leaves: &HashMap<String, Measured>,
    col_x: f32,
    mid_y: f32,
    out: &mut HashMap<String, Rect>,
) {
    let (col_w, total_h) = column_size(ids, leaves);
    let mut y = mid_y - total_h / 2.0;
    for id in ids {
        let Some(m) = leaves.get(id) else { continue };
        out.insert(
            id.clone(),
            Rect {
                x: col_x + (col_w - m.width) / 2.0,
                y,
                w: m.width,
                h: m.height,
            },
        );
        y += m.height + ROW_GAP;
    }
}

fn max_crossing_label_width(
    tree: &Tree,
    depth_of: &HashMap<String, usize>,
    palette: &Palette,
    family: Family,
) -> f32 {
    let mut max_w = 0.0f32;
    for (index, (edge, meet)) in tree.graph.edges.iter().zip(&tree.meets).enumerate() {
        if meet.hidden || meet.inward || edge.label.is_none() {
            continue;
        }
        if depth_of.get(&edge.from) != depth_of.get(&edge.to) {
            let color = edge_look(tree.graph, index, palette).map_or(palette.page_text, |(_, c)| c);
            let block = measure_edge(tree, index, Font::new(palette.size, color), family, palette);
            max_w = max_w.max(block.width);
        }
    }
    max_w
}

#[allow(clippy::too_many_arguments)]
fn assemble_spot(
    tree: &Tree,
    spot: Spot,
    chain: &[usize],
    ring_rects: &[Rect],
    ring_shells: &mut [Option<Measured>],
    leaves: &mut HashMap<String, Measured>,
    leaf_rects: &HashMap<String, Rect>,
    (width, height): (f32, f32),
) -> Option<Scene> {
    let core_sub = *chain.last()?;
    let mut nodes = Vec::new();
    for member in tree.members(spot) {
        match member {
            Member::Leaf(id) => {
                let measured = leaves.remove(&id)?;
                let rect = *leaf_rects.get(&id)?;
                nodes.push(Placed::of(measured, rect));
            }
            Member::Group(sub) => {
                let pos = chain.iter().position(|&s| s == sub)?;
                let rect = ring_rects[pos];
                let mut shell = ring_shells[pos].take()?;
                if sub == core_sub {
                    nodes.push(Placed {
                        rect,
                        opened: true,
                        children: shell.children,
                        item: shell.item,
                    });
                } else {
                    let children = assemble_spot(
                        tree,
                        Spot::In(sub),
                        chain,
                        ring_rects,
                        ring_shells,
                        leaves,
                        leaf_rects,
                        (rect.w, rect.h),
                    )?;
                    shell.children = children;
                    nodes.push(Placed {
                        rect,
                        opened: true,
                        children: shell.children,
                        item: shell.item,
                    });
                }
            }
        }
    }
    Some(Scene {
        nodes,
        edges: Vec::new(),
        notes: Vec::new(),
        width,
        height,
        unheld: Vec::new(),
    })
}

fn route_onion_edges(
    tree: &Tree,
    scene: &mut Scene,
    palette: &Palette,
    family: Family,
) -> Option<()> {
    let mut links = Vec::new();
    let mut pending = Vec::new();
    for (index, (edge, meet)) in tree.graph.edges.iter().zip(&tree.meets).enumerate() {
        if meet.hidden || meet.inward {
            continue;
        }
        // Skip edges already routed inside the core subgraph.
        if super::edge_in(scene, index).is_some_and(|w| w.points.len() >= 2) {
            continue;
        }
        let from = tree.paths.get(&edge.from)?;
        let to = tree.paths.get(&edge.to)?;
        let (stroke, color) = edge_look(tree.graph, index, palette)?;
        let label = measure_edge(tree, index, Font::new(palette.size, color), family, palette);
        links.push(Link {
            from: from.clone(),
            to: to.clone(),
            label: (label.width, label.height),
            label_before: tree.labels.get(index).copied().flatten(),
            shape: None,
            stand: [None; 2],
            sealed: [false; 2],
            closed: [false; 2],
        });
        pending.push((index, stroke, label));
    }
    if links.is_empty() {
        return Some(());
    }
    let top = nest::placements(&scene.nodes);
    let mut drawn = Drawn::default();
    nest::drawn_in(scene, &mut drawn);
    let routed = across::link(&top, &links, &drawn);
    for ((index, stroke, label), linked) in pending.into_iter().zip(routed) {
        let linked = linked?;
        let mut points = linked.points;
        let edge = &tree.graph.edges[index];
        for (id, at_start) in [(&edge.from, true), (&edge.to, false)] {
            let end = scene.placed_at(tree.paths.get(id)?)?;
            if let Some(outline) = end.item.kind.outline(end.rect) {
                shape::clip(&mut points, &outline, at_start);
            }
        }
        scene.edges.push(PlacedEdge {
            points,
            label,
            label_at: linked.label_at,
            label_before: tree.labels.get(index).copied().flatten(),
            look: Look {
                edge: index,
                stroke,
                caps: caps(edge),
            },
        });
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use crate::{Config, Renderer};
    use omaspec_core::Language;

    #[test]
    fn hexagonal_and_clean_architecture_draw_as_concentric_onion_rings() {
        let source = "\
flowchart TB
    HTTP[REST Controller] --> UC
    CLI[CLI Adapter] --> UC
    subgraph Adapters[Adapters]
        subgraph Application[Application]
            UC[Place Order]
            Port[OrderRepository]
            subgraph Domain[Domain Core]
                Order[Order Aggregate] --> Money[Money VO]
            end
            UC --> Order
            UC --> Port
        end
        PgAdapter[Postgres Repository] -.->|implements| Port
    end
    PgAdapter --> DB[(PostgreSQL)]
";
        let out = Renderer::new(&Config::default())
            .render(source, Language::Mermaid)
            .unwrap();
        let rect_of = |name: &str| {
            out.map
                .places
                .iter()
                .find(|p| p.name == name)
                .unwrap_or_else(|| panic!("missing {name}: {:?}", out.map.places))
                .rect
        };
        let (adapters, app, domain) = (
            rect_of("Adapters"),
            rect_of("Application"),
            rect_of("Domain"),
        );
        // Concentric containment: Adapters > Application > Domain.
        assert!(
            adapters.x < app.x
                && adapters.y < app.y
                && adapters.right() > app.right()
                && adapters.bottom() > app.bottom(),
            "{adapters:?} wraps {app:?}"
        );
        assert!(
            app.x < domain.x
                && app.y < domain.y
                && app.right() > domain.right()
                && app.bottom() > domain.bottom(),
            "{app:?} wraps {domain:?}"
        );
        // Inbound adapters on the left of Domain, outbound on the right.
        let (http, cli, pg, db) = (
            rect_of("HTTP"),
            rect_of("CLI"),
            rect_of("PgAdapter"),
            rect_of("DB"),
        );
        assert!(
            http.right() < adapters.x,
            "HTTP left of Adapters: {http:?} vs {adapters:?}"
        );
        assert!(
            cli.right() < adapters.x,
            "CLI left of Adapters: {cli:?} vs {adapters:?}"
        );
        assert!(
            pg.x > domain.right(),
            "PgAdapter right of Domain: {pg:?} vs {domain:?}"
        );
        assert!(
            db.x > adapters.right(),
            "DB right of Adapters: {db:?} vs {adapters:?}"
        );
    }

    #[test]
    fn explicit_layout_onion_setting_is_heeded_by_lint_and_render() {
        let source = "\
---
config:
  layout: onion
---
flowchart TB
    Web[Web UI] --> CoreSvc
    subgraph Core[Core]
        CoreSvc[Service]
    end
    CoreSvc --> Store[(DB)]
";
        let findings = omaspec_core::settings::unheeded(source);
        assert!(
            findings.is_empty(),
            "layout: onion has no unheeded warning: {findings:?}"
        );
        let out = Renderer::new(&Config::default())
            .render(source, Language::Mermaid)
            .unwrap();
        let web = out
            .map
            .places
            .iter()
            .find(|p| p.name == "Web")
            .unwrap()
            .rect;
        let core = out
            .map
            .places
            .iter()
            .find(|p| p.name == "Core")
            .unwrap()
            .rect;
        let store = out
            .map
            .places
            .iter()
            .find(|p| p.name == "Store")
            .unwrap()
            .rect;
        assert!(web.right() < core.x && core.right() < store.x);
    }
}
