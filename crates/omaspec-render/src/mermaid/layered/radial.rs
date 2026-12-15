//! Radial layout for Mermaid flowcharts (`layout: elk.radial`, REQ-210).
//!
//! Each weakly connected component is placed around its root at the center,
//! with each depth level on its own concentric ring, children inside their
//! parent's angular sector, and disconnected components packed apart.

use std::collections::HashMap;

use omaspec_uml::graph::across::{self, Drawn, Link};
use omaspec_uml::graph::radial;
use omaspec_uml::{Family, Font};

use super::shape;
use super::{
    COMP_GAP, COMP_PAD, Look, Measured, Member, Palette, Placed, PlacedEdge, Scene, Spot, Tree,
    caps, edge_look, measure_edge, measure_group, measure_leaf, nest, open,
};

pub(super) fn try_layout(
    tree: &Tree,
    palette: &Palette,
    family: Family,
    explicit: bool,
) -> Option<Scene> {
    if !explicit {
        return None;
    }
    let members = tree.members(Spot::Root);
    if members.is_empty() {
        return None;
    }

    let mut measured: Vec<Measured> = Vec::with_capacity(members.len());
    for member in &members {
        let m = match member {
            Member::Leaf(id) => measure_leaf(tree, id, palette, family)?,
            Member::Group(sub) => {
                let mut group = measure_group(tree, *sub, palette, family, false)?;
                if group.children.nodes.is_empty() && !tree.members(Spot::In(*sub)).is_empty() {
                    let inner = open::layout_open(tree, Spot::In(*sub), palette, family)?;
                    let header_w = group.item.title.width;
                    let gap = COMP_GAP;
                    group.width = header_w.max(inner.width) + COMP_PAD * 2.0;
                    group.height = COMP_PAD + group.item.header_h + gap + inner.height + COMP_PAD;
                    group.item.gap = gap;
                    group.children = inner;
                }
                group
            }
        };
        measured.push(m);
    }

    let sizes: Vec<(f32, f32)> = measured.iter().map(|m| (m.width, m.height)).collect();

    // Collect directed top-level edges for radial spanning-tree construction.
    let mut radial_edges: Vec<(usize, usize)> = Vec::new();
    let mut edge_slot_in_radial: HashMap<usize, usize> = HashMap::new();
    for (index, (edge, meet)) in tree.graph.edges.iter().zip(&tree.meets).enumerate() {
        if meet.hidden || meet.inward {
            continue;
        }
        let Some(&u) = tree.paths.get(&edge.from).and_then(|p| p.first()) else {
            continue;
        };
        let Some(&v) = tree.paths.get(&edge.to).and_then(|p| p.first()) else {
            continue;
        };
        if u == v || u >= members.len() || v >= members.len() {
            continue;
        }
        let backward = edge.arrow_start && !edge.arrow_end;
        let pair = if backward { (v, u) } else { (u, v) };
        edge_slot_in_radial.insert(index, radial_edges.len());
        radial_edges.push(pair);
    }

    let laid = radial::layout(&sizes, &radial_edges, palette.spacing);

    let mut nodes = Vec::with_capacity(measured.len());
    for (mut m, rect) in measured.into_iter().zip(laid.rects.iter().copied()) {
        if m.item.nested {
            let ox = rect.x + (rect.w - m.children.width) * 0.5;
            let oy = rect.y + COMP_PAD + m.item.header_h + m.item.gap;
            m.children.offset(ox, oy);
        }
        nodes.push(Placed {
            rect,
            item: m.item,
            children: m.children,
            opened: false,
        });
    }

    let mut scene = Scene {
        nodes,
        edges: Vec::new(),
        notes: Vec::new(),
        width: laid.width,
        height: laid.height,
        unheld: Vec::new(),
    };
    route_radial_edges(
        tree,
        &mut scene,
        &laid,
        &edge_slot_in_radial,
        palette,
        family,
    )?;
    Some(scene)
}

fn route_radial_edges(
    tree: &Tree,
    scene: &mut Scene,
    laid: &radial::RadialLayout,
    edge_slot_in_radial: &HashMap<usize, usize>,
    palette: &Palette,
    family: Family,
) -> Option<()> {
    let mut pair_counts: HashMap<(usize, usize), usize> = HashMap::new();
    for (edge, meet) in tree.graph.edges.iter().zip(&tree.meets) {
        if meet.hidden || meet.inward || meet.crossing || meet.spot != Spot::Root {
            continue;
        }
        let u = *tree.paths.get(&edge.from)?.first()?;
        let v = *tree.paths.get(&edge.to)?.first()?;
        let key = (u.min(v), u.max(v));
        *pair_counts.entry(key).or_insert(0) += 1;
    }

    let mut fallback_links = Vec::new();
    let mut fallback_meta = Vec::new();

    for (index, (edge, meet)) in tree.graph.edges.iter().zip(&tree.meets).enumerate() {
        if meet.hidden || meet.inward || meet.crossing || meet.spot != Spot::Root {
            continue;
        }
        let from_path = tree.paths.get(&edge.from)?;
        let to_path = tree.paths.get(&edge.to)?;
        let (u, v) = (*from_path.first()?, *to_path.first()?);
        let (stroke, color) = edge_look(tree.graph, index, palette)?;
        let label = measure_edge(tree, index, Font::new(palette.size, color), family, palette);
        let label_before = tree.labels.get(index).copied().flatten();

        let is_tree = edge_slot_in_radial
            .get(&index)
            .and_then(|&ri| laid.tree_edge.get(ri))
            .copied()
            .unwrap_or(false);
        let pair_key = (u.min(v), u.max(v));
        let single = u != v && pair_counts.get(&pair_key).copied().unwrap_or(0) == 1;

        if single {
            let ru = laid.rects[u];
            let rv = laid.rects[v];
            let cu = (ru.x + ru.w * 0.5, ru.y + ru.h * 0.5);
            let cv = (rv.x + rv.w * 0.5, rv.y + rv.h * 0.5);
            let p0 = radial::border_point(ru, cv);
            let p1 = radial::border_point(rv, cu);
            if is_tree || radial::segment_clear(p0, p1, &laid.rects, u, v, 6.0) {
                let mut points = vec![p0, p1];
                for (id, at_start) in [(&edge.from, true), (&edge.to, false)] {
                    let end = scene.placed_at(tree.paths.get(id)?)?;
                    if let Some(outline) = end.item.kind.outline(end.rect) {
                        shape::clip(&mut points, &outline, at_start);
                    }
                }
                let label_at = radial::label_along(
                    points[0],
                    points[1],
                    (label.width, label.height),
                    label_before,
                );
                scene.edges.push(PlacedEdge {
                    points,
                    label,
                    label_at,
                    label_before,
                    look: Look {
                        edge: index,
                        stroke,
                        caps: caps(edge),
                    },
                });
                continue;
            }
        }

        fallback_links.push(Link {
            from: from_path.clone(),
            to: to_path.clone(),
            label: (label.width, label.height),
            label_before,
            shape: None,
            stand: [None; 2],
            sealed: [false; 2],
            closed: [false; 2],
        });
        fallback_meta.push((index, stroke, label, label_before));
    }

    if !fallback_links.is_empty() {
        let top = nest::placements(&scene.nodes);
        let mut drawn = Drawn::default();
        nest::drawn_in(scene, &mut drawn);
        let routed = across::link(&top, &fallback_links, &drawn);
        for ((index, stroke, label, label_before), linked) in fallback_meta.into_iter().zip(routed)
        {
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
                label_before,
                look: Look {
                    edge: index,
                    stroke,
                    caps: caps(edge),
                },
            });
        }
        scene.edges.sort_by_key(|e| e.look.edge);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use omaspec_core::Language;

    fn node_rect(svg: &str, id: &str) -> (f32, f32, f32, f32) {
        let needle = format!(r#"id="node-{id}"><rect "#);
        let start = svg
            .find(&needle)
            .unwrap_or_else(|| panic!("missing {id} in {svg}"));
        let tag = &svg[start..svg[start..].find("/>").unwrap() + start];
        let attr = |name: &str| -> f32 {
            let key = format!(r#"{name}=""#);
            let s = tag.find(&key).unwrap() + key.len();
            let e = tag[s..].find('"').unwrap() + s;
            tag[s..e].parse().unwrap()
        };
        (attr("x"), attr("y"), attr("width"), attr("height"))
    }

    fn segments_cross(a0: (f32, f32), a1: (f32, f32), b0: (f32, f32), b1: (f32, f32)) -> bool {
        let cross = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| {
            (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
        };
        let shared = |p: (f32, f32), q: (f32, f32)| (p.0 - q.0).hypot(p.1 - q.1) < 1.0;
        if shared(a0, b0) || shared(a0, b1) || shared(a1, b0) || shared(a1, b1) {
            return false;
        }
        let d1 = cross(a0, a1, b0);
        let d2 = cross(a0, a1, b1);
        let d3 = cross(b0, b1, a0);
        let d4 = cross(b0, b1, a1);
        ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
            && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    }

    #[test]
    fn elk_radial_places_rings_equidistant_without_crossings_or_overlaps() {
        let source = "\
---
config:
  layout: elk.radial
---
flowchart TD
  Root --> A
  Root --> B
  Root --> C
  A --> A1
  A --> A2
  B --> B1
  B --> B2
  C --> C1
  C --> C2
";
        let findings = omaspec_core::lint::lint(source, Language::Mermaid);
        assert!(
            findings.is_empty(),
            "elk.radial on flowchart must not warn: {findings:?}"
        );

        let svg = crate::mermaid::render(source).unwrap();
        let ids = ["Root", "A", "B", "C", "A1", "A2", "B1", "B2", "C1", "C2"];
        let rects: Vec<(f32, f32, f32, f32)> = ids.iter().map(|id| node_rect(&svg, id)).collect();
        let center = |i: usize| {
            let (x, y, w, h) = rects[i];
            (x + w * 0.5, y + h * 0.5)
        };
        let dist = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);

        let root_c = center(0);
        let da = dist(root_c, center(1));
        let db = dist(root_c, center(2));
        let dc = dist(root_c, center(3));
        assert!(
            (da - db).abs() <= 2.0 && (db - dc).abs() <= 2.0 && (da - dc).abs() <= 2.0,
            "A, B, C must sit equidistant (±2 px) from center: {da}, {db}, {dc}"
        );
        for (g, id) in ids.iter().enumerate().skip(4) {
            let dg = dist(root_c, center(g));
            assert!(
                dg > da + 40.0,
                "grandchild {id} must sit on second outer ring: {dg} vs {da}",
            );
        }

        // No overlapping node boxes.
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                let (ax, ay, aw, ah) = rects[i];
                let (bx, by, bw, bh) = rects[j];
                let overlap = ax < bx + bw && ax + aw > bx && ay < by + bh && ay + ah > by;
                assert!(
                    !overlap,
                    "{} and {} overlap: {:?} vs {:?}",
                    ids[i], ids[j], rects[i], rects[j]
                );
            }
        }

        // Check straight center-to-center tree edges have zero crossings.
        let edges = [
            (0, 1),
            (0, 2),
            (0, 3),
            (1, 4),
            (1, 5),
            (2, 6),
            (2, 7),
            (3, 8),
            (3, 9),
        ];
        for i in 0..edges.len() {
            for j in (i + 1)..edges.len() {
                let (u1, v1) = edges[i];
                let (u2, v2) = edges[j];
                assert!(
                    !segments_cross(center(u1), center(v1), center(u2), center(v2)),
                    "edges {:?} and {:?} cross",
                    edges[i],
                    edges[j]
                );
            }
        }
    }

    #[test]
    fn elk_radial_keeps_disconnected_pairs_separated() {
        let source = "\
---
config:
  layout: elk.radial
---
flowchart TD
  P1 --> P2
  Q1 --> Q2
";
        let svg = crate::mermaid::render(source).unwrap();
        let p1 = node_rect(&svg, "P1");
        let p2 = node_rect(&svg, "P2");
        let q1 = node_rect(&svg, "Q1");
        let q2 = node_rect(&svg, "Q2");
        let p_right = (p1.0 + p1.2).max(p2.0 + p2.2);
        let q_left = q1.0.min(q2.0);
        assert!(
            q_left >= p_right + 30.0,
            "disconnected pairs must stand clearly separated: P right={p_right}, Q left={q_left}"
        );
    }
}
