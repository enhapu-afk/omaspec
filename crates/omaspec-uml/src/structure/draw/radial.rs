//! Radial layout for PlantUML component and structure diagrams
//! (`!pragma layout elk.radial` / `skinparam layout elk.radial`, REQ-210).

use std::collections::HashMap;

use super::super::Head;
use super::open::{clip_end, name_before};
use super::{
    Block, Declined, Drawn, Family, Group, Look, Measured, Placed, PlacedEdge, Rect, Scene, Skin,
    across, arrow_stroke_and_colors, child_origin, drawn_in, link_blocks, measure_element,
    note_colors, note_size, place_notes, placements,
};
use crate::graph::open::Around;
use crate::graph::radial;

pub(super) fn layout_group(group: &Group, skin: &Skin, family: Family) -> Result<Scene, Declined> {
    if group.nodes.is_empty() {
        return Ok(Scene::empty());
    }

    let mut measured: Vec<Measured> = Vec::with_capacity(group.nodes.len());
    for (index, node) in group.nodes.iter().enumerate() {
        let mut m = measure_element(node, skin, family, false, group.direction)?;
        m.item.name_before = name_before(group, index);
        measured.push(m);
    }

    let sizes: Vec<(f32, f32)> = measured.iter().map(|m| (m.width, m.height)).collect();

    let mut radial_edges: Vec<(usize, usize)> = Vec::new();
    let mut edge_slot_in_radial: HashMap<usize, usize> = HashMap::new();
    for (slot, edge) in group.edges.iter().enumerate() {
        if edge.hidden || edge.from >= group.nodes.len() || edge.to >= group.nodes.len() {
            continue;
        }
        if edge.from == edge.to {
            continue;
        }
        let backward = edge.from_head != Head::None && edge.to_head == Head::None;
        let pair = if backward {
            (edge.to, edge.from)
        } else {
            (edge.from, edge.to)
        };
        edge_slot_in_radial.insert(slot, radial_edges.len());
        radial_edges.push(pair);
    }
    for crossing in &group.crossings {
        if crossing.arrow.hidden {
            continue;
        }
        let (Some(&u), Some(&v)) = (crossing.from.first(), crossing.to.first()) else {
            continue;
        };
        if u != v && u < group.nodes.len() && v < group.nodes.len() {
            let backward =
                crossing.arrow.from_head != Head::None && crossing.arrow.to_head == Head::None;
            radial_edges.push(if backward { (v, u) } else { (u, v) });
        }
    }

    let laid = radial::layout(&sizes, &radial_edges, skin.spacing);

    let mut nodes = Vec::with_capacity(measured.len());
    for (mut m, rect) in measured.into_iter().zip(laid.rects.iter().copied()) {
        if m.item.composite {
            let (ox, oy) = child_origin(rect, &m);
            m.children.offset(ox, oy);
        }
        nodes.push(Placed {
            rect,
            item: m.item,
            children: m.children,
            opened: false,
        });
    }

    let mut pair_counts: HashMap<(usize, usize), usize> = HashMap::new();
    for edge in &group.edges {
        if !edge.hidden && edge.from < nodes.len() && edge.to < nodes.len() {
            let key = (edge.from.min(edge.to), edge.from.max(edge.to));
            *pair_counts.entry(key).or_insert(0) += 1;
        }
    }

    let total_slots = group.edges.len() + group.crossings.len();
    let empty_edge = || PlacedEdge {
        points: Vec::new(),
        label: Block::empty(),
        label_at: (0.0, 0.0),
        label_before: None,
        look: Look {
            line: crate::NO_LINE,
            from_card: Block::empty(),
            to_card: Block::empty(),
            from_head: Head::None,
            to_head: Head::None,
            stroke: skin.arrow,
            colors: Vec::new(),
            middle: None,
            own_color: false,
            hidden: true,
            note: None,
            stems: [false; 2],
            qualifiers: [Block::empty(), Block::empty()],
            qualified: [None, None],
        },
    };
    let mut edges: Vec<PlacedEdge> = (0..total_slots).map(|_| empty_edge()).collect();
    let mut fallback_links = Vec::new();
    let mut fallback_slots = Vec::new();
    let mut placed_rays: Vec<((f32, f32), (f32, f32))> = Vec::new();

    for (slot, arrow) in group.edges.iter().enumerate() {
        if arrow.from >= nodes.len() || arrow.to >= nodes.len() {
            return Err(Declined::at(arrow.line, "a line needs two elements"));
        }
        let blocks = link_blocks(arrow, skin, family)?;
        let (stroke, colors) = arrow_stroke_and_colors(skin, arrow)?;
        let look = Look {
            note: blocks.note,
            qualifiers: blocks.qualifiers,
            colors,
            ..Look::of(arrow, blocks.from_card, blocks.to_card, stroke)
        };
        if arrow.hidden {
            edges[slot] = PlacedEdge {
                points: Vec::new(),
                label: blocks.label,
                label_at: (0.0, 0.0),
                label_before: arrow.label_before,
                look,
            };
            continue;
        }

        let (u, v) = (arrow.from, arrow.to);
        let is_tree = edge_slot_in_radial
            .get(&slot)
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
            let non_self: Vec<Rect> = laid
                .rects
                .iter()
                .enumerate()
                .filter(|&(i, _)| i != u && i != v)
                .map(|(_, &r)| r)
                .collect();
            let direct = if is_tree {
                Some(vec![p0, p1])
            } else {
                radial::direct_ray(ru, rv, &non_self, &placed_rays, 6.0)
                    .map(|(s, t)| vec![s, t])
                    .or_else(|| radial::visibility_ray(ru, rv, &non_self, &placed_rays, 6.0))
            };
            if let Some(mut points) = direct {
                clip_end(&nodes[u], &mut points, true);
                clip_end(&nodes[v], &mut points, false);
                for seg in points.windows(2) {
                    placed_rays.push((seg[0], seg[1]));
                }
                let label_at = radial::label_along_path(
                    &points,
                    (blocks.label.width, blocks.label.height),
                    arrow.label_before,
                );
                edges[slot] = PlacedEdge {
                    points,
                    label: blocks.label,
                    label_at,
                    label_before: arrow.label_before,
                    look,
                };
                continue;
            }
        }

        fallback_links.push(across::Link {
            from: vec![u],
            to: vec![v],
            label: (blocks.label.width, blocks.label.height),
            label_before: arrow.label_before,
            shape: None,
            stand: [None; 2],
            sealed: [false; 2],
            closed: [false; 2],
        });
        fallback_slots.push((slot, blocks.label, arrow.label_before, look, arrow.line));
    }

    let mut scene = Scene {
        nodes,
        edges,
        notes: Vec::new(),
        width: laid.width,
        height: laid.height,
        unheld: Vec::new(),
    };

    if !fallback_links.is_empty() {
        let top = placements(&scene.nodes);
        let mut drawn = Drawn::default();
        drawn_in(&scene, &mut drawn);
        let routed = across::link(&top, &fallback_links, &drawn);
        for ((slot, label, label_before, look, line), linked) in
            fallback_slots.into_iter().zip(routed)
        {
            let Some(mut linked) = linked else {
                return Err(Declined::at(
                    line,
                    "no way was found for this line between the elements",
                ));
            };
            let arrow = &group.edges[slot];
            clip_end(&scene.nodes[arrow.from], &mut linked.points, true);
            clip_end(&scene.nodes[arrow.to], &mut linked.points, false);
            scene.edges[slot] = PlacedEdge {
                points: linked.points,
                label,
                label_at: linked.label_at,
                label_before,
                look,
            };
        }
    }

    if !group.notes.is_empty() {
        let mut drafts = Vec::with_capacity(group.notes.len());
        for note in &group.notes {
            if note.target >= group.nodes.len() {
                return Err(Declined::at(note.line, "a note needs an element"));
            }
            let colors = note_colors(note, &skin.note)?;
            let mut font = skin.note.font;
            if note.fill.is_some()
                && let Some(own) = colors
            {
                super::legible_on(&mut font, &crate::color::grounds(own.fill, own.gradient));
            }
            let text = note
                .text
                .measure_written_wrapped(font, family, skin.wrap_width)?;
            let (w, h) = note_size(&text);
            drafts.push(super::Draft {
                target: note.target,
                row: None,
                side: note.side,
                w,
                h,
                text,
                line: note.line,
                colors,
            });
        }
        let rects: Vec<Rect> = scene.nodes.iter().map(|n| n.rect).collect();
        let rows: Vec<&Placed> = scene.nodes.iter().collect();
        let mut drawn = Drawn::default();
        drawn_in(&scene, &mut drawn);
        let around = Around {
            lines: &drawn.lines,
            labels: &drawn.labels,
            boxes: &rects,
            frame: None,
        };
        scene.notes = place_notes(
            &mut drafts,
            (&rects, f32::NEG_INFINITY),
            &rows,
            &scene.edges,
            &around,
        );
    }

    Ok(scene)
}

#[cfg(test)]
mod tests {
    #[test]
    fn component_radial_layout_places_rings_and_separates_disconnected_pairs() {
        let tree = "\
@startuml
!pragma layout elk.radial
[Root] --> [A]
[Root] --> [B]
[Root] --> [C]
[A] --> [A1]
[A] --> [A2]
[B] --> [B1]
[C] --> [C1]
[C] --> [C2]
@enduml
";
        let (_, map) = crate::render_mapped(tree, None).unwrap();
        let center = |key: &str| -> (f32, f32) {
            let p = map
                .places
                .iter()
                .find(|p| p.name == key)
                .unwrap_or_else(|| panic!("missing {key} in {:?}", map.places));
            (p.rect.x + p.rect.w * 0.5, p.rect.y + p.rect.h * 0.5)
        };
        let dist = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
        let rc = center("Root");
        let (da, db, dc) = (
            dist(rc, center("A")),
            dist(rc, center("B")),
            dist(rc, center("C")),
        );
        assert!(
            (da - db).abs() <= 2.0 && (db - dc).abs() <= 2.0,
            "ring 1 equidistant (±2 px): {da}, {db}, {dc}"
        );
        for g in ["A1", "A2", "B1", "C1", "C2"] {
            assert!(dist(rc, center(g)) > da + 40.0, "{g} must sit on ring 2");
        }

        let pairs = "\
@startuml
skinparam layout elk.radial
[P1] --> [P2]
[Q1] --> [Q2]
@enduml
";
        let (_, pair_map) = crate::render_mapped(pairs, None).unwrap();
        let rect_of = |key: &str| pair_map.places.iter().find(|p| p.name == key).unwrap().rect;
        let p_right = rect_of("P1").right().max(rect_of("P2").right());
        let q_left = rect_of("Q1").x.min(rect_of("Q2").x);
        assert!(
            q_left >= p_right + 30.0,
            "disconnected pairs must stand apart: {p_right} vs {q_left}"
        );
    }
}
