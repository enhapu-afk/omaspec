//! Concurrent regions, and transitions between containers.

use super::super::{Container, Crossing, Dash, Direction, Kind, Split};
use super::{
    Item, Look, Placed, PlacedEdge, Scene, Skin, arrow_look, drawn_route, edge_label, flat,
    has_room, layout_container,
};
use crate::Declined;
use crate::color::Color;
use crate::graph::Rect;
use crate::graph::across::{self, Drawn, Link, Placement};
use crate::graph::by_hand::{self, Arrow, Dress, Laid, LineMut};
use crate::hand::{self, Key};
use crate::map::{Head, HeadFill, Wire};
use crate::svg::Stroke;
use crate::text::{Block, Family};

/// Between a concurrent region's states and the dashed line.
const REGION_GAP: f32 = 14.0;

/// The regions of a split state, each laid out on its own and stacked
/// along the split, in a row as wide as the widest (or as high as the
/// highest, side by side). A smaller region starts at the row's start,
/// left or at the top, as PlantUML has it, not in its middle.
pub(super) fn layout_regions(
    container: &Container,
    split: Split,
    skin: &Skin,
    family: Family,
) -> Result<Scene, Declined> {
    let mut scenes = Vec::with_capacity(container.nodes.len());
    for node in &container.nodes {
        scenes.push(layout_container(&node.children, skin, family, false)?);
    }
    let across = scenes
        .iter()
        .map(|scene| match split {
            Split::Stacked => scene.width,
            Split::Beside => scene.height,
        })
        .fold(0.0, f32::max);
    let last = scenes.len().saturating_sub(1);
    let mut nodes = Vec::with_capacity(scenes.len());
    let mut cursor = 0.0;
    for (index, mut scene) in scenes.into_iter().enumerate() {
        let before = if index == 0 { 0.0 } else { REGION_GAP };
        let after = if index == last { 0.0 } else { REGION_GAP };
        let (along, rect) = match split {
            Split::Stacked => {
                let along = scene.height;
                scene.offset(0.0, cursor + before);
                let rect = Rect {
                    x: 0.0,
                    y: cursor,
                    w: across,
                    h: before + along + after,
                };
                (along, rect)
            }
            Split::Beside => {
                let along = scene.width;
                scene.offset(cursor + before, 0.0);
                let rect = Rect {
                    x: cursor,
                    y: 0.0,
                    w: before + along + after,
                    h: across,
                };
                (along, rect)
            }
        };
        cursor += before + along + after;
        nodes.push(Placed {
            rect,
            opened: false,
            children: scene,
            item: Item {
                name: String::new(),
                line: container.nodes[index].line,
                kind: Kind::Region,
                fill: None,
                border: Stroke::new(skin.state.border, skin.state.thickness),
                mark: skin.state.border,
                title: Block::empty(),
                description: Vec::new(),
                header_h: 0.0,
                folder: false,
                gap: 0.0,
                composite: true,
                link: None,
                receives: false,
                point: None,
                title_shift: 0.0,
                sideways: false,
                name_at: None,
                gradient: None,
            },
        });
    }
    let (width, height) = match split {
        Split::Stacked => (across, cursor),
        Split::Beside => (cursor, across),
    };
    // Transitions between the regions are routed once everything is
    // placed, each in its place after the container's own.
    let mut edges = Vec::with_capacity(container.edges.len() + container.crossings.len());
    for arrow in container
        .edges
        .iter()
        .chain(container.crossings.iter().map(|crossing| &crossing.arrow))
    {
        edges.push(PlacedEdge {
            points: Vec::new(),
            label: Block::empty(),
            label_at: (0.0, 0.0),
            label_before: arrow.label_before,
            look: arrow_look(skin, arrow)?,
        });
    }
    Ok(Scene {
        nodes,
        edges,
        notes: Vec::new(),
        width,
        height,
        unheld: Vec::new(),
    })
}

/// Stretches the regions of a split state to its border and up to its
/// title, so each owns its whole part of the box.
pub(super) fn fill_regions(children: &mut Scene, rect: Rect, top: f32) {
    let regions = &mut children.nodes;
    if regions
        .first()
        .is_none_or(|node| node.item.kind != Kind::Region)
    {
        return;
    }
    let stacked =
        regions.len() < 2 || regions[1].rect.y >= regions[0].rect.y + regions[0].rect.h - 0.5;
    let last = regions.len() - 1;
    for (index, region) in regions.iter_mut().enumerate() {
        let r = &mut region.rect;
        let (start, end) = if stacked {
            r.x = rect.x;
            r.w = rect.w;
            (r.y, r.y + r.h)
        } else {
            r.y = top;
            r.h = rect.y + rect.h - top;
            (r.x, r.x + r.w)
        };
        let start = if index == 0 {
            if stacked { top } else { rect.x }
        } else {
            start
        };
        let end = if index == last {
            if stacked {
                rect.y + rect.h
            } else {
                rect.x + rect.w
            }
        } else {
            end
        };
        if stacked {
            r.y = start;
            r.h = end - start;
        } else {
            r.x = start;
            r.w = end - start;
        }
    }
}

/// Routes every crossing the layouts left once the diagram is placed, in
/// its place among the edges of the container that holds both its ends.
pub(super) fn link_crossings(
    root: &Container,
    scene: &mut Scene,
    skin: &Skin,
    family: Family,
) -> Result<(), Declined> {
    let mut found = Vec::new();
    gather(root, &mut Vec::new(), &mut found);
    // The transitions laid out with the containers around them are drawn
    // already; a hidden one only ranked the boxes, and is not routed.
    found.retain(|(path, slot, crossing)| {
        crossing.arrow.dash != Dash::Hidden
            && scene
                .scene_at(path)
                .and_then(|scene| scene.edges.get(*slot))
                .is_some_and(|edge| edge.points.len() < 2)
    });
    if found.is_empty() {
        return Ok(());
    }
    let mut labels = Vec::with_capacity(found.len());
    let mut links = Vec::with_capacity(found.len());
    for (path, _, crossing) in &found {
        let label = edge_label(&crossing.arrow, skin, family)?;
        let from = [path.as_slice(), &crossing.from].concat();
        let to = [path.as_slice(), &crossing.to].concat();
        // An end at a point stands where it meets this line, its state
        // closed to the line where it meets it from outside.
        let stand = |end: &[usize], other: &[usize]| {
            super::points::stance(root, scene, end, other)
                .map_or((None, false), |(at, sealed)| (Some(at), sealed))
        };
        let ((from_at, from_sealed), (to_at, to_sealed)) = (stand(&from, &to), stand(&to, &from));
        links.push(Link {
            from,
            to,
            label: (label.width, label.height),
            label_before: crossing.arrow.label_before,
            shape: None,
            stand: [from_at, to_at],
            sealed: [from_sealed, to_sealed],
            closed: [false; 2],
        });
        labels.push(label);
    }
    let top = placements(&scene.nodes);
    let mut drawn = Drawn::default();
    drawn_in(scene, &mut drawn);
    let routed = across::link(&top, &links, &drawn);
    // Each line beside the others, which a short step smoothed out of one
    // keeps off.
    let lines: Vec<Vec<(f32, f32)>> = routed
        .iter()
        .map(|linked| linked.as_ref().map_or_else(Vec::new, |l| l.points.clone()))
        .collect();
    let zipped = found.iter().zip(labels).zip(routed).zip(&links).enumerate();
    for (index, ((((path, slot, crossing), label), linked), link)) in zipped {
        let Some(mut linked) = linked else {
            return Err(Declined::at(
                crossing.arrow.line,
                "no way was found for this transition between the states",
            ));
        };
        // Laid to where a point stood for it, the line now meets the point;
        // two points that face each other across the gap between their
        // states are joined straight.
        let at = |end: &[usize]| super::points::rect_at(root, scene, end);
        let boxes = super::points::all_rects(scene);
        // A point and a box across a gap face each other too.
        let rect_of = |end: &[usize]| scene_rect(scene, end);
        let facing = match (link.stand, at(&link.from), at(&link.to)) {
            ([Some(a), Some(b)], Some(ra), Some(rb)) => super::points::facing((ra, a), (rb, b)),
            ([Some(a), None], Some(ra), None) => {
                rect_of(&link.to).and_then(|other| super::points::faces_box(ra, a, other, &boxes))
            }
            ([None, Some(b)], None, Some(rb)) => rect_of(&link.from).and_then(|other| {
                super::points::faces_box(rb, b, other, &boxes).map(|mut line| {
                    line.reverse();
                    line
                })
            }),
            _ => None,
        };
        match facing {
            Some(straight) => linked.points = straight,
            None => {
                let mut met = false;
                for (start, end, stand) in [
                    (true, &link.from, link.stand[0]),
                    (false, &link.to, link.stand[1]),
                ] {
                    if let Some(stand) = stand
                        && let Some(rect) = at(end)
                    {
                        super::points::meet(&mut linked.points, start, stand, rect);
                        met = true;
                    }
                }
                if met {
                    let others: Vec<Vec<(f32, f32)>> = drawn
                        .lines
                        .iter()
                        .chain(
                            lines
                                .iter()
                                .enumerate()
                                .filter(|(j, _)| *j != index)
                                .map(|(_, l)| l),
                        )
                        .cloned()
                        .collect();
                    super::points::straighten(&mut linked.points, &others);
                }
            }
        }
        // Words the line now runs through, where it was led on to a point,
        // move beside its longest run.
        if link.stand.iter().any(Option::is_some) {
            linked.label_at = super::points::words_clear(
                &linked.points,
                linked.label_at,
                (label.width, label.height),
            );
        }
        let stroke = arrow_look(skin, &crossing.arrow)?;
        if let Some(here) = scene.scene_at(path)
            && let Some(edge) = here.edges.get_mut(*slot)
        {
            *edge = PlacedEdge {
                points: linked.points,
                label,
                label_at: linked.label_at,
                label_before: crossing.arrow.label_before,
                look: stroke,
            };
        }
    }
    Ok(())
}

/// The box at `path` in `scene`, where lines may meet it anywhere along a
/// side (a state, a bar), not only in the middle (a circle, a diamond).
fn scene_rect(scene: &Scene, path: &[usize]) -> Option<crate::graph::Rect> {
    let (last, holder) = path.split_last()?;
    let mut laid = scene;
    for &index in holder {
        laid = &laid.nodes.get(index)?.children;
    }
    let node = laid.nodes.get(*last)?;
    flat(node.item.kind).then_some(node.rect)
}

/// Every crossing, with the path to the container that holds it and its
/// place among that container's edges, which come first.
fn gather<'a>(
    container: &'a Container,
    path: &mut Vec<usize>,
    out: &mut Vec<(Vec<usize>, usize, &'a Crossing)>,
) {
    for (index, crossing) in container.crossings.iter().enumerate() {
        out.push((path.clone(), container.edges.len() + index, crossing));
    }
    for (index, node) in container.nodes.iter().enumerate() {
        path.push(index);
        gather(&node.children, path, out);
        path.pop();
    }
}

/// Puts each label whose side the writer chose by hand on that side of
/// its transition ([`crate::hand::Label`]); the entries that name no
/// transition, by their key.
pub fn label_by_hand(root: &mut Container, labels: &[crate::hand::Label]) -> Vec<Key> {
    if labels.is_empty() {
        return Vec::new();
    }
    let keyed = arrows(root);
    let mut missed = Vec::new();
    for label in labels {
        let Some((arrow, _)) = keyed.iter().find(|(_, key)| *key == label.key) else {
            missed.push(label.key.clone());
            continue;
        };
        let mut container = &mut *root;
        for &index in &arrow.path {
            container = &mut container.nodes[index].children;
        }
        let transition = match container.edges.get_mut(arrow.slot) {
            Some(edge) => edge,
            None => &mut container.crossings[arrow.slot - container.edges.len()].arrow,
        };
        transition.label_before = Some(label.side.before());
    }
    missed
}

/// Every transition of the diagram, with what the block of lines by hand
/// calls it ([`by_hand`]).
pub(super) fn arrows(root: &Container) -> Vec<(Arrow, Key)> {
    let mut found = Vec::new();
    collect(root, &mut Vec::new(), &mut found);
    by_hand::keyed(found, |path| name(root, path))
}

fn collect(container: &Container, path: &mut Vec<usize>, out: &mut Vec<Arrow>) {
    let within = |end: &[usize]| [path.as_slice(), end].concat();
    // A hidden one only places its states: no line to draw, glide, light
    // or shape by hand.
    for (slot, edge) in container.edges.iter().enumerate() {
        if edge.dash == Dash::Hidden {
            continue;
        }
        out.push(Arrow {
            path: path.clone(),
            slot,
            from: within(&[edge.from]),
            to: within(&[edge.to]),
            order: edge.line,
            line: Some(edge.line),
            lead: [None; 2],
            label_before: edge.label_before,
        });
    }
    for (index, crossing) in container.crossings.iter().enumerate() {
        if crossing.arrow.dash == Dash::Hidden {
            continue;
        }
        out.push(Arrow {
            path: path.clone(),
            slot: container.edges.len() + index,
            from: within(&crossing.from),
            to: within(&crossing.to),
            order: crossing.arrow.line,
            line: Some(crossing.arrow.line),
            lead: [None; 2],
            label_before: crossing.arrow.label_before,
        });
    }
    for (index, node) in container.nodes.iter().enumerate() {
        path.push(index);
        collect(&node.children, path, out);
        path.pop();
    }
}

/// The name a line by hand gives the state at `path`: its key, `[*]` for a
/// start or an end, `Owner[H]` and `Owner[H*]` for history.
fn name(root: &Container, path: &[usize]) -> String {
    let mut container = root;
    let mut owner = "";
    for (depth, &index) in path.iter().enumerate() {
        let Some(node) = container.nodes.get(index) else {
            break;
        };
        if depth + 1 == path.len() {
            return match node.kind {
                Kind::Start | Kind::End => "[*]".to_owned(),
                Kind::History => format!("{owner}[H]"),
                Kind::DeepHistory => format!("{owner}[H*]"),
                _ => node.key.clone(),
            };
        }
        if node.kind != Kind::Region {
            owner = &node.key;
        }
        container = &node.children;
    }
    String::new()
}

/// Lays the transitions the writer drew by hand again, through their
/// bends; returns the entries that did not hold.
pub(super) fn lay_by_hand(
    arrows: &[(Arrow, Key)],
    scene: &mut Scene,
    hands: &[(usize, hand::Line)],
) -> Vec<(usize, String)> {
    if hands.is_empty() {
        return Vec::new();
    }
    let top = placements(&scene.nodes);
    by_hand::lay(&top, arrows, scene, hands)
}

/// Every state a writer may hold in place, for the map (docs/adr/0021).
pub(super) fn places(
    root: &Container,
    scene: &Scene,
    held: &[(usize, hand::Hold)],
) -> Vec<crate::map::Place> {
    let across = |within: &[usize]| {
        let mut container = root;
        for &index in within {
            match container.nodes.get(index) {
                Some(node) => container = &node.children,
                None => return false,
            }
        }
        container.direction == Direction::Right
    };
    by_hand::places(
        &placements(&scene.nodes),
        |path| name(root, path),
        across,
        held,
        |_| None,
    )
}

/// Every transition drawn, as a [`Wire`] for the map, its lines curving
/// and its heads drawn as `skin` draws them.
pub(super) fn wires(
    arrows: &[(Arrow, Key)],
    scene: &Scene,
    hands: &[(usize, hand::Line)],
    skin: &Skin,
    names: &super::Names,
) -> Vec<Wire> {
    let (curve, strict) = (skin.curve, skin.strict);
    let top = placements(&scene.nodes);
    by_hand::wires(
        &top,
        arrows,
        scene,
        hands,
        |points| drawn_route(points, curve),
        |path, slot, drawn| {
            let look = edge_at(scene, path, slot).map_or(
                Look {
                    stroke: Stroke::new(Color::BLACK, 1.0),
                    own_color: false,
                    line: crate::NO_LINE,
                },
                |e| e.look,
            );
            Dress {
                stroke: look.stroke,
                heads: super::head_shape(drawn, strict)
                    .map(|points| Head {
                        points,
                        closed: true,
                        fill: HeadFill::Ink,
                        color: super::head_color(skin, look),
                    })
                    .into_iter()
                    .collect(),
                words: [Some(names.edge(path, slot)), None, None],
            }
        },
    )
}

/// The line at `slot` of the container at `path`.
fn edge_at<'a>(scene: &'a Scene, path: &[usize], slot: usize) -> Option<&'a PlacedEdge> {
    let mut here = scene;
    for &index in path {
        here = &here.nodes.get(index)?.children;
    }
    here.edges.get(slot)
}

impl Laid for Scene {
    fn points(&self, path: &[usize], slot: usize) -> Option<&[(f32, f32)]> {
        let mut here = self;
        for &index in path {
            here = &here.nodes.get(index)?.children;
        }
        here.edges.get(slot).map(|edge| edge.points.as_slice())
    }

    fn line_mut(&mut self, path: &[usize], slot: usize) -> Option<LineMut<'_>> {
        let mut here = self;
        for &index in path {
            here = &mut here.nodes.get_mut(index)?.children;
        }
        let edge = here.edges.get_mut(slot)?;
        Some(LineMut {
            label: (edge.label.width, edge.label.height),
            points: &mut edge.points,
            label_at: &mut edge.label_at,
        })
    }

    fn labels(&self, path: &[usize], slot: usize) -> Vec<Rect> {
        let mut here = self;
        for &index in path {
            let Some(node) = here.nodes.get(index) else {
                return Vec::new();
            };
            here = &node.children;
        }
        here.edges
            .get(slot)
            .and_then(PlacedEdge::label_rect)
            .into_iter()
            .collect()
    }

    fn drawn(&self) -> Drawn {
        let mut drawn = Drawn::default();
        drawn_in(self, &mut drawn);
        drawn
    }
}

fn placements(nodes: &[Placed]) -> Vec<Placement> {
    nodes
        .iter()
        .map(|node| {
            let item = &node.item;
            let frame = item.composite && item.kind != Kind::Region;
            // The whole title band: lines come in below it.
            let title = (frame && item.header_h > 0.0).then_some(Rect {
                h: item.band(),
                ..node.rect
            });
            Placement {
                rect: node.rect,
                flat: flat(item.kind),
                frame,
                title,
                children: if item.composite {
                    placements(&node.children.nodes)
                } else {
                    Vec::new()
                },
            }
        })
        .collect()
}

/// The lines, labels, notes and region separators already drawn.
fn drawn_in(scene: &Scene, drawn: &mut Drawn) {
    for edge in &scene.edges {
        if edge.points.len() < 2 {
            continue;
        }
        drawn.lines.push(edge.points.clone());
        if has_room(edge) {
            drawn.labels.push(Rect {
                x: edge.label_at.0,
                y: edge.label_at.1,
                w: edge.label.width,
                h: edge.label.height,
            });
        }
    }
    for note in &scene.notes {
        drawn.notes.push(Rect {
            x: note.x,
            y: note.y,
            w: note.w,
            h: note.h,
        });
    }
    for node in &scene.nodes {
        for (a, b) in separators(node) {
            drawn.lines.push(vec![a, b]);
        }
        if matches!(node.item.kind, Kind::Entry | Kind::Exit) {
            drawn.labels.push(super::point_name(node));
        }
        drawn_in(&node.children, drawn);
    }
}

/// The dashed lines between the concurrent regions of `node`, border to
/// border.
pub(super) fn separators(node: &Placed) -> Vec<((f32, f32), (f32, f32))> {
    let regions = &node.children.nodes;
    regions
        .windows(2)
        .filter(|pair| pair[1].item.kind == Kind::Region)
        .map(|pair| {
            let (a, b) = (pair[0].rect, pair[1].rect);
            if b.y >= a.y + a.h - 0.5 {
                ((node.rect.x, b.y), (node.rect.x + node.rect.w, b.y))
            } else {
                ((b.x, b.y), (b.x, b.y + b.h))
            }
        })
        .collect()
}
