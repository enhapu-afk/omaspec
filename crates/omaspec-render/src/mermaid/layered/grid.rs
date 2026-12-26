//! Grid layout for Mermaid flowcharts (`layout: grid` with `@{ row, column }`,
//! REQ-199).
//!
//! Nodes with explicit `row` and/or `column` coordinates are placed in an
//! aligned rectangular grid (both 0-based and 1-based coordinates are
//! normalized to dense row/column tracks). Nodes without explicit coordinates
//! fill the next open cells in row-major order. Edges are routed orthogonally
//! around the boxes with [`omaspec_uml::graph::across`].

use std::collections::{BTreeSet, HashMap, HashSet};

use omaspec_uml::graph::Rect;
use omaspec_uml::graph::across::{self, Drawn, Link};
use omaspec_uml::{Family, Font};

use super::shape;
use super::{
    Look, Measured, Member, Palette, Placed, PlacedEdge, Scene, Spot, Tree, caps, edge_look,
    measure_edge, measure_group, measure_leaf, nest,
};

const MIN_COL_GAP: f32 = 44.0;
const MIN_ROW_GAP: f32 = 36.0;

/// Lays `tree` out on a grid when `explicit` (`layout: grid`) is set or any
/// top-level member carries `@{ row, column }` coordinates.
pub(super) fn try_layout(
    tree: &Tree,
    palette: &Palette,
    family: Family,
    explicit: bool,
) -> Option<Scene> {
    let members = tree.members(Spot::Root);
    if members.is_empty() {
        return None;
    }
    let id_of = |member: &Member| -> Option<String> {
        match member {
            Member::Leaf(id) => Some(id.clone()),
            Member::Group(sub) => tree.graph.subgraphs.get(*sub)?.id.clone(),
        }
    };
    let has_coords = members
        .iter()
        .any(|m| id_of(m).is_some_and(|id| tree.grid_cells.contains_key(&id)));
    if !explicit && !has_coords {
        return None;
    }

    // Measure every top-level member in its exact `tree.members(Spot::Root)` order
    // so `scene.nodes[i]` stays aligned with `tree.paths`.
    let mut measured: Vec<Measured> = Vec::with_capacity(members.len());
    for member in &members {
        let m = match member {
            Member::Leaf(id) => measure_leaf(tree, id, palette, family)?,
            Member::Group(sub) => measure_group(tree, *sub, palette, family, false)?,
        };
        measured.push(m);
    }

    // Resolve (row, column) for every member.
    let mut raw_cells: Vec<Option<(i32, i32)>> = vec![None; members.len()];
    let mut occupied: HashSet<(i32, i32)> = HashSet::new();

    // First pass: members with both row and column set.
    for (idx, member) in members.iter().enumerate() {
        if let Some(id) = id_of(member)
            && let Some(&(Some(r), Some(c))) = tree.grid_cells.get(&id)
        {
            raw_cells[idx] = Some((r, c));
            occupied.insert((r, c));
        }
    }

    let min_row = occupied.iter().map(|&(r, _)| r).min().unwrap_or(0);
    let min_col = occupied.iter().map(|&(_, c)| c).min().unwrap_or(0);

    // Second pass: members with only row or only column set.
    for (idx, member) in members.iter().enumerate() {
        if raw_cells[idx].is_some() {
            continue;
        }
        let Some(id) = id_of(member) else { continue };
        let Some(&(row, col)) = tree.grid_cells.get(&id) else {
            continue;
        };
        match (row, col) {
            (Some(r), None) => {
                let mut c = min_col;
                while occupied.contains(&(r, c)) {
                    c += 1;
                }
                raw_cells[idx] = Some((r, c));
                occupied.insert((r, c));
            }
            (None, Some(c)) => {
                let mut r = min_row;
                while occupied.contains(&(r, c)) {
                    r += 1;
                }
                raw_cells[idx] = Some((r, c));
                occupied.insert((r, c));
            }
            _ => {}
        }
    }

    // Third pass: fill remaining members in row-major order into open cells.
    let target_cols = {
        let explicit_cols: BTreeSet<i32> = occupied.iter().map(|&(_, c)| c).collect();
        if !explicit_cols.is_empty() {
            explicit_cols.len()
        } else {
            (members.len() as f32).sqrt().ceil().max(1.0) as usize
        }
    };
    let mut cursor_r = min_row;
    let mut cursor_c = min_col;
    for slot in &mut raw_cells {
        if slot.is_some() {
            continue;
        }
        while occupied.contains(&(cursor_r, cursor_c)) {
            cursor_c += 1;
            if (cursor_c - min_col) as usize >= target_cols {
                cursor_c = min_col;
                cursor_r += 1;
            }
        }
        *slot = Some((cursor_r, cursor_c));
        occupied.insert((cursor_r, cursor_c));
    }

    // Normalize coordinates onto dense 0..rows, 0..cols indices.
    let rows_sorted: Vec<i32> = raw_cells
        .iter()
        .flatten()
        .map(|&(r, _)| r)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let cols_sorted: Vec<i32> = raw_cells
        .iter()
        .flatten()
        .map(|&(_, c)| c)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let row_index: HashMap<i32, usize> = rows_sorted
        .iter()
        .enumerate()
        .map(|(i, &r)| (r, i))
        .collect();
    let col_index: HashMap<i32, usize> = cols_sorted
        .iter()
        .enumerate()
        .map(|(i, &c)| (c, i))
        .collect();

    let cells: Vec<(usize, usize)> = raw_cells
        .into_iter()
        .map(|rc| {
            let (r, c) = rc.unwrap_or((0, 0));
            (row_index[&r], col_index[&c])
        })
        .collect();

    let mut col_w = vec![0.0f32; cols_sorted.len()];
    let mut row_h = vec![0.0f32; rows_sorted.len()];
    for (m, &(r, c)) in measured.iter().zip(&cells) {
        col_w[c] = col_w[c].max(m.width);
        row_h[r] = row_h[r].max(m.height);
    }

    // Expand grid gaps if edge labels need room between tracks.
    let mut max_label_w = 0.0f32;
    let mut max_label_h = 0.0f32;
    for (index, meet) in tree.meets.iter().enumerate() {
        if meet.hidden || meet.inward {
            continue;
        }
        if let Some((_, color)) = edge_look(tree.graph, index, palette) {
            let label = measure_edge(tree, index, Font::new(palette.size, color), family, palette);
            if !label.is_empty() {
                max_label_w = max_label_w.max(label.width);
                max_label_h = max_label_h.max(label.height);
            }
        }
    }
    let col_gap = palette
        .spacing
        .cross
        .max(MIN_COL_GAP)
        .max(max_label_w + 16.0);
    let row_gap = palette
        .spacing
        .along
        .max(MIN_ROW_GAP)
        .max(max_label_h + 16.0);

    let mut col_x = vec![0.0f32; cols_sorted.len()];
    let mut x = 0.0f32;
    for (c, &w) in col_w.iter().enumerate() {
        col_x[c] = x;
        x += w + col_gap;
    }
    let total_w = (x - col_gap).max(0.0);

    let mut row_y = vec![0.0f32; rows_sorted.len()];
    let mut y = 0.0f32;
    for (r, &h) in row_h.iter().enumerate() {
        row_y[r] = y;
        y += h + row_gap;
    }
    let total_h = (y - row_gap).max(0.0);

    let mut nodes = Vec::with_capacity(measured.len());
    for (mut m, (r, c)) in measured.into_iter().zip(cells) {
        let nx = col_x[c] + (col_w[c] - m.width) / 2.0;
        let ny = row_y[r] + (row_h[r] - m.height) / 2.0;
        let rect = Rect {
            x: nx,
            y: ny,
            w: m.width,
            h: m.height,
        };
        if m.item.nested {
            let ox = rect.x + (rect.w - m.item.aside - m.children.width) * 0.5;
            let oy = rect.y + super::COMP_PAD + m.item.header_h + m.item.gap;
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
        width: total_w,
        height: total_h,
        unheld: Vec::new(),
    };
    route_grid_edges(tree, &mut scene, palette, family)?;
    Some(scene)
}

fn route_grid_edges(
    tree: &Tree,
    scene: &mut Scene,
    palette: &Palette,
    family: Family,
) -> Option<()> {
    let mut links = Vec::new();
    let mut pending = Vec::new();
    for (index, (edge, meet)) in tree.graph.edges.iter().zip(&tree.meets).enumerate() {
        if meet.hidden || meet.inward || meet.spot != Spot::Root {
            continue;
        }
        let (stroke, color) = edge_look(tree.graph, index, palette)?;
        if meet.crossing {
            scene.edges.push(PlacedEdge {
                points: Vec::new(),
                label: omaspec_uml::Block::empty(),
                label_at: (0.0, 0.0),
                label_before: tree.labels.get(index).copied().flatten(),
                look: Look {
                    edge: index,
                    stroke,
                    caps: caps(edge),
                },
            });
            continue;
        }
        let from = tree.paths.get(&edge.from)?;
        let to = tree.paths.get(&edge.to)?;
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
    scene.edges.sort_by_key(|e| e.look.edge);
    Some(())
}

#[cfg(test)]
mod tests {
    use omaspec_core::Language;

    #[test]
    fn grid_layout_places_four_nodes_in_a_2x2_rectangle_without_lint_warning() {
        let source = "\
---
config:
  layout: grid
---
flowchart LR
  A@{ row: 0, column: 0, label: \"A\" } --> B@{ row: 0, column: 1, label: \"B\" }
  A --> C@{ row: 1, column: 0, label: \"C\" }
  B --> D@{ row: 1, column: 1, label: \"D\" }
  C --> D
";
        let findings = omaspec_core::lint::lint(source, Language::Mermaid);
        assert!(
            findings.is_empty(),
            "layout: grid must not trigger unheeded-setting: {findings:?}"
        );

        let svg = crate::mermaid::render(source).unwrap();
        let rect_of = |node: &str| -> (f32, f32, f32, f32) {
            let needle = format!(r#"id="node-{node}""#);
            let at = svg
                .find(&needle)
                .unwrap_or_else(|| panic!("missing {node} in {svg}"));
            let start = svg[at..].find("<rect ").unwrap() + at;
            let tag = &svg[start..svg[start..].find("/>").unwrap() + start];
            let attr = |name: &str| -> f32 {
                let key = format!(r#"{name}=""#);
                let s = tag.find(&key).unwrap() + key.len();
                let e = tag[s..].find('"').unwrap() + s;
                tag[s..e].parse().unwrap()
            };
            (attr("x"), attr("y"), attr("width"), attr("height"))
        };
        let (ax, ay, aw, ah) = rect_of("A");
        let (bx, by, bw, bh) = rect_of("B");
        let (cx, cy, cw, ch) = rect_of("C");
        let (dx, dy, dw, dh) = rect_of("D");
        let center = |x: f32, y: f32, w: f32, h: f32| (x + w / 2.0, y + h / 2.0);
        let a = center(ax, ay, aw, ah);
        let b = center(bx, by, bw, bh);
        let c = center(cx, cy, cw, ch);
        let d = center(dx, dy, dw, dh);
        assert!(
            (a.1 - b.1).abs() < 1.0,
            "A and B should share row 0: {a:?} vs {b:?}"
        );
        assert!(
            (c.1 - d.1).abs() < 1.0,
            "C and D should share row 1: {c:?} vs {d:?}"
        );
        assert!(
            (a.0 - c.0).abs() < 1.0,
            "A and C should share col 0: {a:?} vs {c:?}"
        );
        assert!(
            (b.0 - d.0).abs() < 1.0,
            "B and D should share col 1: {b:?} vs {d:?}"
        );
        assert!(b.0 > a.0 + 20.0, "col 1 right of col 0");
        assert!(c.1 > a.1 + 20.0, "row 1 below row 0");
    }
}
