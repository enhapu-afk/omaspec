//! Mermaid flowcharts on the shared graph layout. (State diagrams are
//! drawn by the engine PlantUML's are drawn with, [`super::state`].)
//!
//! The graph is mmdr's: mmdr parses the flowchart, and this lays it out
//! and draws it. A subgraph a line runs into from outside is laid out with
//! the container around it ([`open`]); any other lays its own members out,
//! in its own direction, and is placed as one box. Lines into a box laid
//! out on its own are in [`nest`]. Anything this drawer does not know (a
//! shape or an image it cannot draw, a color it cannot read) leaves the
//! diagram to mmdr, which still draws it.

use std::collections::{HashMap, HashSet};

use mermaid_rs_renderer::{DiagramKind, Direction as Flow, Edge, EdgeDecoration, Graph, Theme};
use omaspec_uml::graph::across::{Drawn, meeting};
use omaspec_uml::graph::by_hand::{self, Arrow, Dress, Laid, LineMut};
use omaspec_uml::graph::{self, Rect};
use omaspec_uml::hand::{self, Key};
use omaspec_uml::map::Map;
use omaspec_uml::{Block, Canvas, Family, Font, Link, Paint, Stroke};

pub(in crate::mermaid) use dsm::dsm_graph;
pub(super) use flowchart::Decline;
pub(in crate::mermaid) use flowchart::collapsed_ids;
use look::{Palette, edge_look, look_for, palette, styled_node};
pub(super) use reading::{read, readable, restore, unmasked};
use shape::{Kind, Shape};

mod dsm;
mod flowchart;
mod fold;
mod forms;
mod grid;
mod label;
mod lanes;
mod look;
mod nest;
mod onion;
mod open;
mod paint;
mod radial;
mod reading;
mod shape;
mod written;

#[cfg(test)]
mod tests;

const MARGIN: f32 = 10.0;
const COMP_PAD: f32 = 12.0;
const COMP_GAP: f32 = 8.0;
/// What a subgraph keeps more under its title for a line from it to a
/// node it holds, past the words on that line: the line starts under the
/// title (REQ-079).
const INWARD_ROOM: f32 = 20.0;
/// What a subgraph keeps more right of what it holds where such a line
/// passes another node it holds: with its padding, room for the line as
/// far from the nodes as from the border.
const INWARD_ASIDE: f32 = 12.0;
const HEAD_LENGTH: f32 = 10.0;
const HEAD_HALF: f32 = 4.0;
/// Where Mermaid wraps a flowchart label, at its default 16 px font.
const WRAP: f32 = 200.0;

/// The SVG and its map: its lines, which `hands` may have drawn by hand
/// (docs/adr/0016), and its boxes, which `held` may hold in place
/// (docs/adr/0021). `None` when this drawer leaves the diagram to mmdr.
/// `source` is what mmdr parsed, for what its graph does not keep;
/// `asked` what its configuration asks of the drawing.
#[cfg(test)]
pub fn try_draw(
    graph: &Graph,
    theme: &Theme,
    source: &str,
    hands: &[(usize, hand::Line)],
    held: &[(usize, hand::Hold)],
    asked: Asked,
) -> Option<(String, Map)> {
    draw(graph, theme, source, hands, held, asked, None).ok()
}

/// Like [`try_draw`], returning the line and reason when the drawer leaves
/// the diagram to mmdr.
pub(super) fn try_draw_or_decline(
    graph: &Graph,
    theme: &Theme,
    source: &str,
    hands: &[(usize, hand::Line)],
    held: &[(usize, hand::Hold)],
    asked: Asked,
) -> Result<(String, Map), Decline> {
    draw(graph, theme, source, hands, held, asked, None)
}

/// What a flowchart's configuration asks of its drawing (REQ-111).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Asked {
    /// How far the lines' corners curve.
    pub curve: f32,
    /// The room around a box's words, as a share of Omaspec's own
    /// (`flowchart.padding` over Mermaid's 15).
    pub padding: f32,
    /// The room around the diagram (`flowchart.diagramPadding`);
    /// Omaspec's own [`MARGIN`] where none is asked for.
    pub margin: Option<f32>,
    /// How far apart the boxes stand (`flowchart.nodeSpacing` and
    /// `rankSpacing`, REQ-110).
    pub spacing: omaspec_uml::graph::Spacing,
    /// `layout: onion` asked explicitly in the diagram's configuration
    /// (REQ-147, docs/adr/0039).
    pub onion: bool,
    /// `layout: grid` asked explicitly in the diagram's configuration (REQ-199).
    pub grid: bool,
    /// `layout: elk.radial` asked explicitly in the diagram's configuration (REQ-210).
    pub radial: bool,
    /// Maximum line width for wrapping flowchart labels
    /// (`flowchart.wrappingWidth`, REQ-183).
    pub wrap: Option<f32>,
}

#[cfg(test)]
impl Asked {
    /// What a flowchart asks without a configuration, its lines at right
    /// angles.
    pub(crate) fn straight() -> Asked {
        Asked {
            curve: 0.0,
            padding: 1.0,
            margin: None,
            spacing: omaspec_uml::graph::Spacing::default(),
            onion: false,
            grid: false,
            radial: false,
            wrap: None,
        }
    }
}

/// A swimlane diagram (REQ-089): the flowchart `graph`, read from
/// `source` without its lanes, laid out as [`try_draw`] lays it out and
/// placed in the bands of `lanes` ([`lanes`]). Lines by hand are laid
/// in the bands; a box is placed by its lane, so none is held, and there
/// is no subgraph to fold.
pub(super) fn try_draw_lanes(
    graph: &Graph,
    theme: &Theme,
    source: &str,
    hands: &[(usize, hand::Line)],
    asked: Asked,
    lanes: &super::swimlane::Lanes,
) -> Option<(String, Map)> {
    draw(graph, theme, source, hands, &[], asked, Some(lanes)).ok()
}

fn decline(line: Option<usize>, reason: impl Into<String>) -> Decline {
    Decline {
        line,
        reason: reason.into(),
    }
}

fn draw(
    graph: &Graph,
    theme: &Theme,
    source: &str,
    hands: &[(usize, hand::Line)],
    held: &[(usize, hand::Hold)],
    asked: Asked,
    swimlanes: Option<&super::swimlane::Lanes>,
) -> Result<(String, Map), Decline> {
    let curve = asked.curve;
    let mut repaired = None;
    let (graph, fix) = flowchart::apply(graph, source, &mut repaired)?;
    // Where its parts are written, read before a fold moves them.
    let written = written::read(graph, source, &fix.invisible);
    // Subgraphs the pane folded (docs/adr/0024) or marked `@{ view: collapsed }`
    // in the source (REQ-154), and the entries by hand that name what they hold
    // left out.
    let names = if swimlanes.is_some() {
        Vec::new()
    } else {
        let mut names = omaspec_uml::fold::read(source);
        for id in &fix.collapsed {
            if !names.contains(id) {
                names.push(id.clone());
            }
        }
        names
    };
    let (folded, fix, written, hidden) = match fold::fold(graph, source, &fix, &written, &names) {
        Some(fold::Folded {
            graph,
            fix,
            written,
            hidden,
        }) => (Some(graph), fix, written, hidden),
        None => (None, fix, written, HashSet::new()),
    };
    let graph = folded.as_ref().unwrap_or(graph);
    let (hands, held) = (fold::lines(hands, &hidden), fold::holds(held, &hidden));
    let (hands, held) = (hands.as_slice(), held.as_slice());
    let mut tree = prepare(graph, source, &fix, written)?;
    // Edge label sides chosen by hand (`A -> B label left`, etc.).
    let label_sides = hand::labels(source);
    if !label_sides.is_empty() {
        let keyed = arrows(&tree);
        for label in &label_sides {
            if let Some((arrow, _)) = keyed.iter().find(|(_, key)| *key == label.key)
                && let Some(slot) = tree.labels.get_mut(arrow.slot)
            {
                *slot = Some(label.side.before());
            }
        }
    }
    // Boxes held in place, by the container that holds both.
    let mut unplaced = hold_boxes(&mut tree, held);
    if swimlanes.is_none() {
        unplaced.extend(part_boxes(&mut tree, &hand::apart(source)));
    }
    let palette = Palette {
        padding: asked.padding,
        spacing: asked.spacing,
        wrap: asked.wrap,
        ..palette(theme, source)
            .ok_or_else(|| decline(None, "a theme color is not drawn by Omaspec; mmdr draws it"))?
    };
    let family = Family::of(&theme.font_family);
    let layout_decline = || {
        style_decline(graph, &palette, source)
            .unwrap_or_else(|| decline(None, "Omaspec does not draw this flowchart; mmdr does"))
    };
    let mut scene = if swimlanes.is_none()
        && let Some(scene) = grid::try_layout(&tree, &palette, family, asked.grid)
    {
        scene
    } else if swimlanes.is_none()
        && let Some(scene) = onion::try_layout(&tree, &palette, family, asked.onion)
    {
        scene
    } else if swimlanes.is_none()
        && let Some(scene) = radial::try_layout(&tree, &palette, family, asked.radial)
    {
        scene
    } else {
        layout_spot(&tree, Spot::Root, &palette, family).ok_or_else(layout_decline)?
    };
    let bands = match swimlanes {
        Some(swimlanes) => Some(
            lanes::place(&tree, &mut scene, swimlanes, &palette, family, curve)
                .ok_or_else(layout_decline)?,
        ),
        None => None,
    };
    nest::link_crossings(&tree, &mut scene, &palette, family).ok_or_else(layout_decline)?;
    nest::link_inward(&tree, &mut scene, &palette, family).ok_or_else(layout_decline)?;
    let arrows = arrows(&tree);
    // Lines by hand move no box: one look at where they are does for both.
    let top = nest::placements(&scene.nodes);
    let misses = if hands.is_empty() {
        Vec::new()
    } else {
        let mut laying = Laying {
            tree: &tree,
            scene: &mut scene,
        };
        by_hand::lay(&top, &arrows, &mut laying, hands)
    };
    let mut canvas = Canvas::new(&theme.font_family, false);
    canvas.sketch(super::head::hand_drawn(source));
    if let Some(bands) = &bands {
        lanes::paint(&mut canvas, &palette, bands);
    }
    // Every part by its name from the source (docs/adr/0037).
    let names = Names::of(&tree);
    paint::paint(
        &mut canvas,
        &palette,
        &scene,
        (curve, &names),
        &tree.written.edges,
    );
    if let Some((title_line, title)) = omaspec_uml::front_title(source) {
        paint::title(&mut canvas, &palette, &title, Some(title_line), family);
    }
    let mut map = Map::default();
    if let Some(bands) = &bands {
        let (held_bands, heads, grounds) = lanes::map_headings(bands, &palette, &canvas);
        map.bands = held_bands;
        map.heads = heads;
        map.grounds = grounds;
    }
    let laying = Laying {
        tree: &tree,
        scene: &mut scene,
    };
    map.wires = by_hand::wires(
        &top,
        &arrows,
        &laying,
        hands,
        |points| omaspec_uml::curve::flatten(points, curve),
        |_, slot, drawn| {
            let Some(edge) = edge_in(laying.scene, slot) else {
                return Dress {
                    stroke: Stroke::new(omaspec_uml::Color::BLACK, 1.0),
                    heads: Vec::new(),
                    words: [None, None, None],
                };
            };
            let (start, end) = edge.look.caps;
            let mut heads = paint::cap_shape(drawn, true, start);
            heads.extend(paint::cap_shape(drawn, false, end));
            // The part of its words, where it has some (paint::paint_labels).
            let words = (!edge.label.is_empty()).then(|| names.edge(slot));
            Dress {
                stroke: edge.look.stroke,
                heads,
                words: [words, None, None],
            }
        },
    );
    // In a lane a box stands where its lane puts it: none is offered to
    // hold.
    if swimlanes.is_none() {
        map.places = places(&tree, &top, held, &names);
    }
    map.misses = misses;
    map.misses
        .extend(hand::said(held, &unplaced, &scene.all_unheld()));
    map.misses.sort();
    let margin = asked.margin.unwrap_or(MARGIN);
    let map = canvas.place(map, margin);
    Ok((canvas.finish(margin, Some(palette.background)), map))
}

/// Checks whether a node, subgraph or edge style holds a color or stroke
/// Omaspec cannot read, reporting the source line that writes that style.
fn style_decline(graph: &Graph, palette: &Palette, source: &str) -> Option<Decline> {
    let find_line = |prefix: &str, target: Option<&str>| {
        source.lines().enumerate().find_map(|(no, raw)| {
            let trimmed = raw.trim_start();
            let rest = trimmed.strip_prefix(prefix)?;
            if !rest.starts_with(char::is_whitespace) {
                return None;
            }
            let first = rest.split_whitespace().next()?;
            let ok =
                target.is_none_or(|t| first.trim_end_matches(';').split(',').any(|part| part == t));
            ok.then_some(no)
        })
    };
    let bad_class_line = |id: &str, fill: omaspec_uml::Paint, border: omaspec_uml::Color| {
        let mut classes: Vec<&str> = Vec::new();
        if let Some(list) = graph.node_classes.get(id) {
            classes.extend(list.iter().map(String::as_str));
        }
        if let Some(list) = graph.subgraph_classes.get(id) {
            classes.extend(list.iter().map(String::as_str));
        }
        classes.push("default");
        for class in classes {
            if let Some(def) = graph.class_defs.get(class)
                && look_for(def, fill, border, palette.text).is_none()
            {
                return find_line("classDef", Some(class));
            }
        }
        None
    };
    for id in graph.nodes.keys() {
        let style = styled_node(graph, id, palette.editorial);
        if look_for(&style, palette.fill, palette.border, palette.text).is_none() {
            let own_bad = graph
                .node_styles
                .get(id)
                .is_some_and(|s| look_for(s, palette.fill, palette.border, palette.text).is_none());
            let line = if own_bad {
                find_line("style", Some(id))
            } else {
                bad_class_line(id, palette.fill, palette.border)
                    .or_else(|| find_line("style", Some(id)))
                    .or_else(|| find_line("classDef", None))
            };
            return Some(decline(
                line,
                format!("a style on `{id}` is not drawn by Omaspec; mmdr draws it"),
            ));
        }
    }
    for sub in &graph.subgraphs {
        let id = sub.id.as_deref().unwrap_or("");
        let style = styled_node(graph, id, palette.editorial);
        if look_for(
            &style,
            palette.cluster_fill,
            palette.cluster_border,
            palette.cluster_text,
        )
        .is_none()
        {
            let own_bad = graph
                .subgraph_styles
                .get(id)
                .or_else(|| graph.node_styles.get(id))
                .is_some_and(|s| {
                    look_for(
                        s,
                        palette.cluster_fill,
                        palette.cluster_border,
                        palette.cluster_text,
                    )
                    .is_none()
                });
            let line = if own_bad {
                find_line("style", Some(id))
            } else {
                bad_class_line(id, palette.cluster_fill, palette.cluster_border)
                    .or_else(|| find_line("style", Some(id)))
                    .or_else(|| find_line("classDef", None))
            };
            return Some(decline(
                line,
                format!("a style on subgraph `{id}` is not drawn by Omaspec; mmdr draws it"),
            ));
        }
    }
    for index in 0..graph.edges.len() {
        if edge_look(graph, index, palette).is_none() {
            let idx = index.to_string();
            let line = if graph.edge_styles.contains_key(&index) {
                find_line("linkStyle", Some(&idx))
            } else {
                None
            }
            .or_else(|| find_line("linkStyle", Some("default")))
            .or_else(|| find_line("linkStyle", None));
            return Some(decline(
                line,
                "a `linkStyle` color or width is not drawn by Omaspec; mmdr draws it",
            ));
        }
    }
    None
}

/// Every box a writer may hold in place, for the map (docs/adr/0021): a
/// node or a subgraph, by its id.
fn places(
    tree: &Tree,
    top: &[omaspec_uml::graph::across::Placement],
    held: &[(usize, hand::Hold)],
    parts: &Names,
) -> Vec<omaspec_uml::map::Place> {
    let names: HashMap<&Vec<usize>, &String> =
        tree.paths.iter().map(|(id, path)| (path, id)).collect();
    let across = |within: &[usize]| {
        let spot = if within.is_empty() {
            Some(Spot::Root)
        } else {
            tree.spots.get(within).copied()
        };
        spot.is_some_and(|spot| axes(tree.flow(spot)).0 == graph::Direction::Right)
    };
    by_hand::places(
        top,
        |path| {
            names
                .get(&path.to_vec())
                .map_or_else(String::new, |id| (*id).clone())
        },
        across,
        held,
        |path| Some(parts.node(path)),
    )
}

/// The parts of a flowchart's picture by name, from the source
/// (docs/adr/0037): a node by its id (`node-A`), a subgraph by its
/// (`subgraph-Back`), a line's words by its ends and what it says
/// (`link-A-B-pays`); a name given twice takes `-2`.
pub(super) struct Names {
    nodes: HashMap<Vec<usize>, String>,
    edges: Vec<String>,
}

impl Names {
    fn of(tree: &Tree) -> Names {
        let mut given = omaspec_uml::Given::default();
        let mut placed: Vec<(&Vec<usize>, &String)> =
            tree.paths.iter().map(|(id, path)| (path, id)).collect();
        placed.sort();
        let sub = |id: &str| {
            tree.graph
                .subgraphs
                .iter()
                .any(|s| s.id.as_deref() == Some(id))
        };
        let nodes = placed
            .into_iter()
            .map(|(path, id)| {
                let kind = if sub(id) { "subgraph" } else { "node" };
                (path.clone(), given.unique(omaspec_uml::element(kind, id)))
            })
            .collect();
        let edges = tree
            .graph
            .edges
            .iter()
            .map(|edge| {
                let mut name = String::from("link");
                for end in [&edge.from, &edge.to] {
                    name.push('-');
                    omaspec_uml::push_written(&mut name, end);
                }
                let said = edge.label.as_deref().unwrap_or_default();
                let said = said.lines().next().unwrap_or_default().trim();
                if !said.is_empty() {
                    name.push('-');
                    omaspec_uml::push_written(&mut name, said);
                }
                given.unique(name)
            })
            .collect();
        Names { nodes, edges }
    }

    /// The part of the node or subgraph at `path`.
    pub(super) fn node(&self, path: &[usize]) -> String {
        self.nodes.get(path).cloned().unwrap_or_default()
    }

    /// The part of the words of edge `index` of the graph.
    pub(super) fn edge(&self, index: usize) -> String {
        self.edges.get(index).cloned().unwrap_or_default()
    }
}

/// Gives each container of `tree` the boxes of `held` it holds both of,
/// by their ids; returns the entries that name no box, or two in
/// different containers.
fn hold_boxes(tree: &mut Tree, held: &[(usize, hand::Hold)]) -> Vec<(usize, String)> {
    if held.is_empty() {
        return Vec::new();
    }
    let places: HashMap<String, (Vec<usize>, usize)> = tree
        .paths
        .iter()
        .filter_map(|(id, path)| {
            let (&index, container) = path.split_last()?;
            Some((id.clone(), (container.to_vec(), index)))
        })
        .collect();
    let (sorted, misses) = omaspec_uml::graph::hold::sort(held, &places);
    for (path, holds) in sorted {
        let spot = if path.is_empty() {
            Some(Spot::Root)
        } else {
            tree.spots.get(&path).copied()
        };
        if let Some(spot) = spot {
            tree.held.insert(spot, holds);
        }
    }
    misses
}

/// Keeps the lines of `entries` apart. An entry that names no box is
/// returned, to be said.
fn part_boxes(tree: &mut Tree, entries: &[(usize, hand::Apart)]) -> Vec<(usize, String)> {
    if entries.is_empty() {
        return Vec::new();
    }
    let places: HashMap<String, (Vec<usize>, usize)> = tree
        .paths
        .iter()
        .filter_map(|(id, path)| {
            let (&index, container) = path.split_last()?;
            Some((id.clone(), (container.to_vec(), index)))
        })
        .collect();
    let parted = hand::parted(entries, &places);
    tree.bundled = parted.bundled;
    for (path, members) in parted.members {
        let spot = if path.is_empty() {
            Some(Spot::Root)
        } else {
            tree.spots.get(&path).copied()
        };
        if let Some(spot) = spot {
            tree.apart.insert(spot, members);
        }
    }
    parted.misses
}

/// Every line drawn, with what the block of lines by hand calls it: a
/// state diagram's starts and ends are `[*]`, anything else goes by its
/// id. Lines between the same two count in the order of the source; a
/// flowchart's are in that order already. A line that only ranks
/// (`~~~`) or runs from a subgraph into it is left alone.
fn arrows(tree: &Tree) -> Vec<(Arrow, Key)> {
    let names: HashMap<&Vec<usize>, &String> =
        tree.paths.iter().map(|(id, path)| (path, id)).collect();
    let mut found = Vec::new();
    for (index, edge) in tree.graph.edges.iter().enumerate() {
        let meet = &tree.meets[index];
        if meet.hidden || meet.inward {
            continue;
        }
        let (Some(from), Some(to)) = (tree.paths.get(&edge.from), tree.paths.get(&edge.to)) else {
            continue;
        };
        found.push(Arrow {
            path: Vec::new(),
            slot: index,
            from: from.clone(),
            to: to.clone(),
            order: index,
            line: tree
                .written
                .edges
                .get(index)
                .copied()
                .flatten()
                .map(|w| w.line),
            lead: [None; 2],
            label_before: tree.labels.get(index).copied().flatten(),
        });
    }
    by_hand::keyed(found, |path| {
        names
            .get(&path.to_vec())
            .map_or_else(String::new, |id| (*id).clone())
    })
}

/// The lines laid out, each found by the edge of mmdr's graph it draws.
struct Laying<'a, 'b> {
    tree: &'a Tree<'b>,
    scene: &'a mut Scene,
}

fn edge_in(scene: &Scene, edge: usize) -> Option<&PlacedEdge> {
    scene
        .edges
        .iter()
        .find(|e| e.look.edge == edge)
        .or_else(|| scene.nodes.iter().find_map(|n| edge_in(&n.children, edge)))
}

fn edge_in_mut(scene: &mut Scene, edge: usize) -> Option<&mut PlacedEdge> {
    if let Some(at) = scene.edges.iter().position(|e| e.look.edge == edge) {
        return scene.edges.get_mut(at);
    }
    scene
        .nodes
        .iter_mut()
        .find_map(|n| edge_in_mut(&mut n.children, edge))
}

impl Laid for Laying<'_, '_> {
    fn points(&self, _path: &[usize], slot: usize) -> Option<&[(f32, f32)]> {
        edge_in(self.scene, slot).map(|e| e.points.as_slice())
    }

    fn line_mut(&mut self, _path: &[usize], slot: usize) -> Option<LineMut<'_>> {
        let edge = edge_in_mut(self.scene, slot)?;
        Some(LineMut {
            label: (edge.label.width, edge.label.height),
            points: &mut edge.points,
            label_at: &mut edge.label_at,
        })
    }

    fn labels(&self, _path: &[usize], slot: usize) -> Vec<Rect> {
        edge_in(self.scene, slot)
            .and_then(PlacedEdge::label_rect)
            .into_iter()
            .collect()
    }

    fn drawn(&self) -> Drawn {
        let mut drawn = Drawn::default();
        nest::drawn_in(self.scene, &mut drawn);
        drawn
    }

    /// Cut to the outline of a round or slanted box, as every line is.
    fn relaid(&mut self, _path: &[usize], slot: usize) {
        let Some(edge) = self.tree.graph.edges.get(slot) else {
            return;
        };
        let mut cuts = Vec::new();
        for (id, at_start) in [(&edge.from, true), (&edge.to, false)] {
            let end = self
                .tree
                .paths
                .get(id)
                .and_then(|path| self.scene.placed_at(path));
            if let Some(outline) = end.and_then(|end| end.item.kind.outline(end.rect)) {
                cuts.push((outline, at_start));
            }
        }
        if let Some(placed) = edge_in_mut(self.scene, slot) {
            for (outline, at_start) in cuts {
                shape::clip(&mut placed.points, &outline, at_start);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Spot {
    Root,
    In(usize),
}

enum Member {
    Leaf(String),
    Group(usize),
}

struct Tree<'a> {
    graph: &'a Graph,
    parent: Vec<Option<usize>>,
    composite_of: HashMap<String, usize>,
    listing: HashMap<String, usize>,
    /// What each node is.
    kinds: HashMap<String, Kind>,
    /// Which way each subgraph runs.
    flows: Vec<Flow>,
    /// Every state's path of member indices from the top.
    paths: HashMap<String, Vec<usize>>,
    /// The container at the end of each path.
    spots: HashMap<Vec<usize>, Spot>,
    /// Where each transition is laid out, by index.
    meets: Vec<Meet>,
    /// `click … href`: the address a click on a node opens, read from the
    /// source, as mmdr takes a callback's name for an address.
    links: HashMap<String, Link>,
    /// The boxes held beside others, by the container that holds both.
    held: HashMap<Spot, Vec<omaspec_uml::graph::hold::Held>>,
    /// When false, no line of the diagram bundles
    /// ([0022](../../../../../docs/adr/0022-lines-bundled.md)).
    bundled: bool,
    /// Members whose lines stay out of a bundle, by the container.
    apart: HashMap<Spot, Vec<usize>>,
    /// The lines that write each edge and each label of their own: their
    /// words are tied to them as they are drawn.
    written: written::Written,
    /// Minimum rank span for each edge of `graph` (`---->`, REQ-174).
    ranks: Vec<u8>,
    /// Label side chosen by hand for each edge of `graph` (`Some(true)` left/above).
    labels: Vec<Option<bool>>,
    /// Explicit `@{ row, column }` grid coordinates per node id (REQ-199).
    grid_cells: HashMap<String, (Option<i32>, Option<i32>)>,
    /// Node ids with `white-space: nowrap` (or `pre`) from `classDef` / `style`
    /// (REQ-027 addendum).
    nowrap: HashSet<String>,
}

/// Where a transition is laid out: the container that holds both ends,
/// and the members there that hold them. A crossing joins states in
/// different members; it is ranked here and routed after the layout.
/// `hidden` ranks and is not drawn (`A ~~~ B`). `inward` joins a
/// flowchart subgraph to a node inside it and is routed after the layout.
struct Meet {
    spot: Spot,
    from: usize,
    to: usize,
    crossing: bool,
    hidden: bool,
    inward: bool,
}

fn prepare<'a>(
    graph: &'a Graph,
    source: &str,
    fix: &flowchart::Fix,
    written: written::Written,
) -> Result<Tree<'a>, Decline> {
    if graph.kind != DiagramKind::Flowchart {
        return Err(decline(
            None,
            "Omaspec does not draw this flowchart; mmdr does",
        ));
    }
    if let Some((index, _)) = graph
        .subgraphs
        .iter()
        .enumerate()
        .find(|(_, sub)| sub.icon.is_some())
    {
        return Err(decline(
            written
                .subgraphs
                .get(index)
                .copied()
                .flatten()
                .map(|w| w.line),
            "a subgraph icon is not drawn by Omaspec; mmdr draws it",
        ));
    }
    let mut doubles = flowchart::double_circles(source);
    doubles.extend(fix.doubles.iter().cloned());
    let mut kinds = HashMap::with_capacity(graph.nodes.len());
    for (id, node) in &graph.nodes {
        if node.icon.is_some() {
            return Err(decline(
                written.nodes.get(id).map(|w| w.line),
                format!("an icon on `{id}` is not drawn by Omaspec; mmdr draws it"),
            ));
        }
        let kind = if fix.bare.contains(id) {
            Kind::Node(Shape::Label)
        } else if let Some(form) = fix.forms.get(id) {
            Kind::Node(Shape::Form(*form))
        } else {
            let shape = Shape::of(node.shape, doubles.contains(id)).ok_or_else(|| {
                decline(
                    written.nodes.get(id).map(|w| w.line),
                    format!("the shape of `{id}` is not drawn by Omaspec; mmdr draws it"),
                )
            })?;
            Kind::Node(shape)
        };
        kinds.insert(id.clone(), kind);
    }
    if let Some((index, _)) = graph
        .edges
        .iter()
        .enumerate()
        .find(|(_, edge)| edge_unsupported(edge))
    {
        return Err(decline(
            written.edges.get(index).copied().flatten().map(|w| w.line),
            "this arrow decoration is not drawn by Omaspec; mmdr draws it",
        ));
    }
    let mut composite_of = HashMap::new();
    for (index, sub) in graph.subgraphs.iter().enumerate() {
        if let Some(id) = &sub.id
            && composite_of.insert(id.clone(), index).is_some()
        {
            return Err(decline(
                written
                    .subgraphs
                    .get(index)
                    .copied()
                    .flatten()
                    .map(|w| w.line),
                format!("duplicate subgraph id `{id}` is not drawn by Omaspec; mmdr draws it"),
            ));
        }
    }
    for (index, edge) in graph.edges.iter().enumerate() {
        let known = |id: &str| graph.nodes.contains_key(id) || composite_of.contains_key(id);
        if !known(&edge.from) || !known(&edge.to) {
            return Err(decline(
                written.edges.get(index).copied().flatten().map(|w| w.line),
                "this flowchart edge is not drawn by Omaspec; mmdr draws it",
            ));
        }
    }
    let mut parent = parents(graph);
    // An empty subgraph lists no nodes, so the set walk above cannot nest
    // it. The source's subgraph/end stack can, when it counts the same.
    let nested = flowchart::empty_nesting(source);
    if nested.len() == parent.len() {
        for (index, up) in nested.into_iter().enumerate() {
            if graph.subgraphs[index].nodes.is_empty() {
                parent[index] = up;
            }
        }
    }
    let mut ranks = written.ranks.clone();
    ranks.resize(graph.edges.len(), 1);
    for (&index, &span) in &fix.ranks {
        if let Some(slot) = ranks.get_mut(index) {
            *slot = span;
        }
    }
    let mut tree = Tree {
        graph,
        listing: listings(graph, &parent),
        flows: flows(graph, &parent),
        parent,
        composite_of,
        kinds,
        paths: HashMap::new(),
        spots: HashMap::new(),
        held: HashMap::new(),
        bundled: true,
        apart: HashMap::new(),
        meets: Vec::new(),
        links: source
            .lines()
            .filter_map(omaspec_uml::click::click)
            .filter_map(|click| Some((click.id, click.link?)))
            .collect(),
        written,
        ranks,
        labels: vec![None; graph.edges.len()],
        grid_cells: fix.grid_cells.clone(),
        nowrap: nowrap_nodes(graph, source),
    };
    tree.walk(Spot::Root, &mut Vec::new());
    let mut meets = Vec::with_capacity(graph.edges.len());
    let miss = |index: usize| {
        decline(
            tree.written
                .edges
                .get(index)
                .copied()
                .flatten()
                .map(|w| w.line),
            "this flowchart edge is not drawn by Omaspec; mmdr draws it",
        )
    };
    for (index, edge) in graph.edges.iter().enumerate() {
        let from = tree.paths.get(&edge.from).ok_or_else(|| miss(index))?;
        let to = tree.paths.get(&edge.to).ok_or_else(|| miss(index))?;
        let hidden = fix.invisible.contains(&index);
        let (from_home, to_home) = (&from[..from.len() - 1], &to[..to.len() - 1]);
        meets.push(if from_home == to_home {
            Meet {
                spot: *tree.spots.get(from_home).ok_or_else(|| miss(index))?,
                from: *from.last().ok_or_else(|| miss(index))?,
                to: *to.last().ok_or_else(|| miss(index))?,
                crossing: false,
                hidden,
                inward: false,
            }
        } else if let Some((depth, from_at, to_at)) = meeting(from, to) {
            Meet {
                spot: *tree
                    .spots
                    .get(&tree.paths[&edge.from][..depth])
                    .ok_or_else(|| miss(index))?,
                from: from_at,
                to: to_at,
                crossing: true,
                hidden,
                inward: false,
            }
        } else {
            // A line between a subgraph and a node inside it.
            let outer = held_by(from, to).ok_or_else(|| miss(index))?;
            let member = *outer.last().ok_or_else(|| miss(index))?;
            Meet {
                spot: *tree
                    .spots
                    .get(&outer[..outer.len() - 1])
                    .ok_or_else(|| miss(index))?,
                from: member,
                to: member,
                crossing: false,
                hidden,
                inward: true,
            }
        });
    }
    tree.meets = meets;
    Ok(tree)
}

/// The path of the end that contains the other, when one is a strict
/// prefix. `None` when the two only share a proper prefix or none.
fn held_by<'a>(from: &'a [usize], to: &'a [usize]) -> Option<&'a [usize]> {
    if to.len() > from.len() && to.starts_with(from) {
        Some(from)
    } else if from.len() > to.len() && from.starts_with(to) {
        Some(to)
    } else {
        None
    }
}

/// A line may end in a circle or a cross; anything else at an end (a
/// diamond, a label at the end) is not drawn here.
fn edge_unsupported(edge: &Edge) -> bool {
    let end = |decoration: Option<EdgeDecoration>| match decoration {
        None | Some(EdgeDecoration::Circle | EdgeDecoration::Cross) => false,
        Some(_) => true,
    };
    end(edge.start_decoration)
        || end(edge.end_decoration)
        || edge.arrow_start_kind.is_some()
        || edge.arrow_end_kind.is_some()
        || edge.start_label.is_some()
        || edge.end_label.is_some()
}

/// The subgraph each one sits in. mmdr lists every node in all the
/// subgraphs around it, so the parent is the smallest that holds all of
/// its nodes. Two can list the same: the one opened first holds the
/// other.
fn parents(graph: &Graph) -> Vec<Option<usize>> {
    let sets: Vec<HashSet<&str>> = graph
        .subgraphs
        .iter()
        .map(|sub| sub.nodes.iter().map(String::as_str).collect())
        .collect();
    let inside = |inner: usize, outer: usize| inner > outer;
    let mut parent = vec![None; sets.len()];
    for (i, set) in sets.iter().enumerate() {
        if set.is_empty() {
            continue;
        }
        let mut best: Option<usize> = None;
        for (j, other) in sets.iter().enumerate() {
            let larger = other.len() > set.len() || (other.len() == set.len() && inside(i, j));
            if i == j || !larger || !set.iter().all(|id| other.contains(id)) {
                continue;
            }
            let closer = best.is_none_or(|b| {
                other.len() < sets[b].len() || (other.len() == sets[b].len() && inside(j, b))
            });
            if closer {
                best = Some(j);
            }
        }
        parent[i] = best;
    }
    parent
}

/// The subgraph each node sits in: the deepest that lists it.
fn listings(graph: &Graph, parent: &[Option<usize>]) -> HashMap<String, usize> {
    let depth = |mut index: usize| {
        let mut depth = 0;
        while let Some(up) = parent[index] {
            depth += 1;
            index = up;
            if depth > parent.len() {
                break;
            }
        }
        depth
    };
    let depths: Vec<usize> = (0..graph.subgraphs.len()).map(depth).collect();
    let mut best: HashMap<String, usize> = HashMap::new();
    for (index, sub) in graph.subgraphs.iter().enumerate() {
        for id in &sub.nodes {
            if let Some(&prev) = best.get(id)
                && depths[prev] >= depths[index]
            {
                continue;
            }
            best.insert(id.clone(), index);
        }
    }
    best
}

/// Which way each subgraph runs: its own `direction`, or the way the one
/// around it runs.
fn flows(graph: &Graph, parent: &[Option<usize>]) -> Vec<Flow> {
    let mut flows = vec![graph.direction; graph.subgraphs.len()];
    // A parent opens before its children, so it is settled first.
    for index in 0..flows.len() {
        let around = parent[index]
            .filter(|&up| up < index)
            .map_or(graph.direction, |up| flows[up]);
        flows[index] = graph.subgraphs[index].direction.unwrap_or(around);
    }
    flows
}

impl Tree<'_> {
    /// Records the path of every state below `spot` and the container at
    /// the end of every path.
    fn walk(&mut self, spot: Spot, path: &mut Vec<usize>) {
        self.spots.insert(path.clone(), spot);
        for (index, member) in self.members(spot).into_iter().enumerate() {
            path.push(index);
            match member {
                Member::Leaf(id) => {
                    self.paths.insert(id, path.clone());
                }
                Member::Group(group) => {
                    if let Some(id) = &self.graph.subgraphs[group].id {
                        self.paths.insert(id.clone(), path.clone());
                    }
                    self.walk(Spot::In(group), path);
                }
            }
            path.pop();
        }
    }

    fn home(&self, id: &str) -> Spot {
        if let Some(&index) = self.composite_of.get(id) {
            return match self.parent[index] {
                Some(parent) => Spot::In(parent),
                None => Spot::Root,
            };
        }
        match self.listing.get(id) {
            Some(&index) => Spot::In(index),
            None => Spot::Root,
        }
    }

    fn flow(&self, spot: Spot) -> Flow {
        match spot {
            Spot::Root => self.graph.direction,
            Spot::In(index) => self.flows[index],
        }
    }

    fn members(&self, spot: Spot) -> Vec<Member> {
        let mut members = Vec::new();
        match spot {
            Spot::Root => {
                for id in self.graph.nodes.keys() {
                    if !self.composite_of.contains_key(id) && self.home(id) == Spot::Root {
                        members.push(Member::Leaf(id.clone()));
                    }
                }
                for (index, parent) in self.parent.iter().enumerate() {
                    if parent.is_none() {
                        members.push(Member::Group(index));
                    }
                }
            }
            Spot::In(container) => {
                for id in &self.graph.subgraphs[container].nodes {
                    let seen = members
                        .iter()
                        .any(|member| matches!(member, Member::Leaf(leaf) if leaf == id));
                    if !seen && !self.composite_of.contains_key(id) && self.home(id) == spot {
                        members.push(Member::Leaf(id.clone()));
                    }
                }
                for (index, parent) in self.parent.iter().enumerate() {
                    if *parent == Some(container) {
                        members.push(Member::Group(index));
                    }
                }
            }
        }
        members.sort_by_key(|member| self.order(member));
        members
    }

    fn order(&self, member: &Member) -> (usize, usize) {
        match member {
            Member::Leaf(id) => (
                self.graph.node_order.get(id).copied().unwrap_or(usize::MAX),
                0,
            ),
            Member::Group(index) => (self.group_order(*index), index + 1),
        }
    }

    fn group_order(&self, index: usize) -> usize {
        let sub = &self.graph.subgraphs[index];
        if let Some(id) = &sub.id
            && let Some(order) = self.graph.node_order.get(id)
        {
            return *order;
        }
        sub.nodes
            .iter()
            .filter_map(|id| self.graph.node_order.get(id))
            .copied()
            .min()
            .unwrap_or(usize::MAX)
    }
}

#[derive(Clone, Copy)]
enum Flip {
    No,
    X,
    Y,
}

fn axes(flow: Flow) -> (graph::Direction, Flip) {
    match flow {
        Flow::TopDown => (graph::Direction::Down, Flip::No),
        Flow::BottomTop => (graph::Direction::Down, Flip::Y),
        Flow::LeftRight => (graph::Direction::Right, Flip::No),
        Flow::RightLeft => (graph::Direction::Right, Flip::X),
    }
}

/// One container after layout ([`graph::open::Scene`]).
type Scene = graph::open::Scene<Item, Look>;
type Placed = graph::open::Placed<Item, Look>;
type PlacedEdge = graph::open::Wire<Look>;
type Measured = graph::open::Measured<Item, Look>;

/// What a box keeps for painting.
struct Item {
    /// Its id: what the sketch look seeds its strokes with.
    name: String,
    /// Zero-based line of the source that declares or first mentions it.
    line: Option<usize>,
    kind: Kind,
    fill: Paint,
    border: Option<Stroke>,
    title: Block,
    description: Vec<Block>,
    header_h: f32,
    /// Between the title and what a subgraph holds.
    gap: f32,
    /// Room a subgraph keeps right of what it holds, for a line from its
    /// title past another node to the one it leads into.
    aside: f32,
    nested: bool,
    /// Followed on a click on the node and its words.
    link: Option<Link>,
}

/// How a line is drawn, and the edge of mmdr's graph it draws.
struct Look {
    edge: usize,
    stroke: Stroke,
    /// How the line starts and ends.
    caps: (Cap, Cap),
}

/// What a line ends in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Cap {
    None,
    Arrow,
    Circle,
    Cross,
}

fn caps(edge: &Edge) -> (Cap, Cap) {
    let cap = |arrow: bool, decoration: Option<EdgeDecoration>| match decoration {
        Some(EdgeDecoration::Circle) => Cap::Circle,
        Some(EdgeDecoration::Cross) => Cap::Cross,
        _ if arrow => Cap::Arrow,
        _ => Cap::None,
    };
    (
        cap(edge.arrow_start, edge.start_decoration),
        cap(edge.arrow_end, edge.end_decoration),
    )
}

fn layout_spot(tree: &Tree, spot: Spot, palette: &Palette, family: Family) -> Option<Scene> {
    let members = tree.members(spot);
    if members.is_empty() {
        let stray = tree.meets.iter().any(|meet| meet.spot == spot);
        return if stray { None } else { Some(Scene::empty()) };
    }
    open::layout_open(tree, spot, palette, family)
}

fn measure_member(
    tree: &Tree,
    member: &Member,
    palette: &Palette,
    family: Family,
) -> Option<Measured> {
    match member {
        Member::Group(index) => measure_group(tree, *index, palette, family, false),
        Member::Leaf(id) => measure_leaf(tree, id, palette, family),
    }
}

/// A group the layout around it opens holds no layout of its own; it is
/// measured as if it held something.
fn measure_group(
    tree: &Tree,
    index: usize,
    palette: &Palette,
    family: Family,
    open: bool,
) -> Option<Measured> {
    let children = if open {
        Scene::empty()
    } else {
        layout_spot(tree, Spot::In(index), palette, family)?
    };
    let sub = &tree.graph.subgraphs[index];
    let id = sub.id.as_deref().unwrap_or("");
    let style = styled_node(tree.graph, id, palette.editorial);
    let look = look_for(
        &style,
        palette.cluster_fill,
        palette.cluster_border,
        palette.cluster_text,
    )?;
    let font = Font::new(palette.size, look.text);
    let (kind, title, description) = (
        Kind::Cluster,
        tied(
            label::measure(&sub.label, font, family, None),
            tree.written.subgraphs.get(index).copied().flatten(),
        ),
        Vec::new(),
    );
    let header_h = stack_height(&title, &description);
    let header_w = stack_width(&title, &description);
    // The words of each line between the subgraph and a node inside it,
    // which starts under the title.
    let inward = tree
        .graph
        .edges
        .iter()
        .zip(&tree.meets)
        .enumerate()
        .filter(|(_, (edge, meet))| {
            meet.inward && !meet.hidden && !id.is_empty() && (edge.from == id || edge.to == id)
        })
        .map(|(index, _)| {
            let color = edge_look(tree.graph, index, palette).map_or(palette.page_text, |(_, c)| c);
            measure_edge(tree, index, Font::new(palette.size, color), family, palette).height
        })
        .fold(None, |most: Option<f32>, height| {
            Some(most.unwrap_or(0.0).max(height))
        });
    let gap = if !open && children.width == 0.0 && children.height == 0.0 {
        0.0
    } else {
        COMP_GAP + inward.map_or(0.0, |words| INWARD_ROOM + words)
    };
    // Laid out with what is around it, what it holds is not placed yet:
    // with more than one node, the line may pass one.
    let passes = if open {
        inward.is_some() && tree.members(Spot::In(index)).len() > 1
    } else {
        passes_another(tree, id, &children)
    };
    let aside = if passes { INWARD_ASIDE } else { 0.0 };
    Some(Measured {
        width: header_w.max(children.width) + COMP_PAD * 2.0 + aside,
        height: COMP_PAD + header_h + gap + children.height + COMP_PAD,
        flat: kind.flat(),
        children,
        item: Item {
            name: id.to_owned(),
            line: tree.written.subgraph_lines.get(index).copied().flatten(),
            kind,
            fill: look.fill,
            border: look.border,
            title,
            description,
            header_h,
            gap,
            aside,
            nested: true,
            link: None,
        },
    })
}

/// Whether a line from the subgraph `id` to a node it holds, laid out in
/// `children`, passes another node on its way from the title: one that
/// stands before it along the flow, across from it.
fn passes_another(tree: &Tree, id: &str, children: &Scene) -> bool {
    let Some(own) = tree.paths.get(id).filter(|_| !id.is_empty()) else {
        return false;
    };
    tree.graph
        .edges
        .iter()
        .zip(&tree.meets)
        .filter(|(edge, meet)| meet.inward && !meet.hidden && (edge.from == id || edge.to == id))
        .any(|(edge, _)| {
            let inner = if edge.from == id {
                &edge.to
            } else {
                &edge.from
            };
            let Some(node) = tree
                .paths
                .get(inner)
                .and_then(|path| path.get(own.len()..))
                .and_then(|path| children.placed_at(path))
            else {
                return false;
            };
            let mut others = Vec::new();
            nest::rects_in(children, &mut others);
            let at = node.rect;
            others.iter().any(|r| {
                *r != at && r.y + r.h <= at.y + 0.5 && r.x < at.x + at.w && at.x < r.x + r.w
            })
        })
}

fn measure_leaf(tree: &Tree, id: &str, palette: &Palette, family: Family) -> Option<Measured> {
    let node = tree.graph.nodes.get(id)?;
    let kind = *tree.kinds.get(id)?;
    let style = styled_node(tree.graph, id, palette.editorial);
    let (fill, border) = match kind {
        Kind::Node(shape) => palette.of(shape),
        Kind::Cluster => (palette.fill, palette.border),
    };
    let default_text = match kind {
        Kind::Node(Shape::Label) => palette.page_text,
        _ => palette.text,
    };
    let look = look_for(&style, fill, border, default_text)?;
    let (title, description, width, height) = match kind {
        Kind::Node(shape) => {
            let font = Font::new(palette.size, look.text);
            let wrap_w = (!tree.nowrap.contains(id)).then(|| wrap(palette));
            let title = tied(
                label::measure(&node.label, font, family, wrap_w),
                tree.written.nodes.get(id).copied(),
            );
            let (width, height) = shape.size(title.width, title.height, palette.padding);
            (title, Vec::new(), width, height)
        }
        Kind::Cluster => return None,
    };
    Some(Measured {
        width,
        height,
        flat: kind.flat(),
        children: Scene::empty(),
        item: Item {
            name: id.to_owned(),
            line: tree.written.node_lines.get(id).copied(),
            kind,
            fill: look.fill,
            border: look.border,
            title,
            description,
            header_h: 0.0,
            gap: 0.0,
            aside: 0.0,
            nested: false,
            link: tree.links.get(id).cloned(),
        },
    })
}

/// Where a flowchart label wraps, from `flowchart.wrappingWidth` (REQ-183)
/// or in proportion to the font.
fn wrap(palette: &Palette) -> f32 {
    palette.wrap.unwrap_or(WRAP * palette.size / 16.0)
}

/// The label of the edge `index`, which wraps as the nodes' do: the
/// words of the line that writes the edge. Outer quotes and `\"`/`\\`
/// escapes on quoted edge labels are already stripped in
/// [`reading::restore`].
fn measure_edge(tree: &Tree, index: usize, font: Font, family: Family, palette: &Palette) -> Block {
    let block = match &tree.graph.edges[index].label {
        Some(text) => label::measure(text, font, family, Some(wrap(palette))),
        None => Block::empty(),
    };
    tied(block, tree.written.edges.get(index).copied().flatten())
}

/// `block`, the words one line alone writes, where one does
/// ([`Block::written_at`]).
fn tied(block: Block, at: Option<omaspec_uml::Written>) -> Block {
    match at {
        Some(at) => block.written_at(at.line, at.col),
        None => block,
    }
}

fn stack_width(title: &Block, description: &[Block]) -> f32 {
    description
        .iter()
        .fold(title.width, |width, block| width.max(block.width))
}

fn stack_height(title: &Block, description: &[Block]) -> f32 {
    description
        .iter()
        .fold(title.height, |height, block| height + block.height)
}

/// Resolves `white-space: nowrap` / `pre` / `normal` across `classDef` and
/// `style` statements in `source` using Mermaid's cascade (`classDef default`,
/// node classes, then direct `style`, REQ-027 addendum).
fn nowrap_nodes(graph: &Graph, source: &str) -> HashSet<String> {
    let mut class_ws: HashMap<String, bool> = HashMap::new();
    let mut node_ws: HashMap<String, bool> = HashMap::new();
    let mut lines = source.lines().peekable();
    if lines.peek().is_some_and(|l| l.trim() == "---") {
        lines.next();
        for l in lines.by_ref() {
            if l.trim() == "---" {
                break;
            }
        }
    }
    for raw in lines {
        let stripped = strip_mermaid_comment(raw);
        for stmt in split_outside_quotes(stripped, ';') {
            let stmt = stmt.trim();
            let (is_class_def, rest) = if let Some(r) = strip_keyword(stmt, "classDef") {
                (true, r)
            } else if let Some(r) = strip_keyword(stmt, "style") {
                (false, r)
            } else {
                continue;
            };
            let Some((targets, props)) = split_style_targets(rest) else {
                continue;
            };
            let mut ws: Option<bool> = None;
            for prop in split_css_props(props) {
                let Some((k, v)) = prop.split_once(':') else {
                    continue;
                };
                if k.trim().eq_ignore_ascii_case("white-space") {
                    let val = v.trim().trim_end_matches(';').trim();
                    if val.eq_ignore_ascii_case("nowrap") || val.eq_ignore_ascii_case("pre") {
                        ws = Some(true);
                    } else if val.eq_ignore_ascii_case("normal") {
                        ws = Some(false);
                    }
                }
            }
            if let Some(flag) = ws {
                let map = if is_class_def {
                    &mut class_ws
                } else {
                    &mut node_ws
                };
                for target in targets {
                    map.insert(target, flag);
                }
            }
        }
    }
    if class_ws.is_empty() && node_ws.is_empty() {
        return HashSet::new();
    }
    let default_ws = class_ws.get("default").copied().unwrap_or(false);
    let mut out = HashSet::new();
    for id in graph.nodes.keys() {
        let mut nw = default_ws;
        if let Some(classes) = graph.node_classes.get(id) {
            for cls in classes {
                if let Some(&flag) = class_ws.get(cls) {
                    nw = flag;
                }
            }
        }
        if let Some(&flag) = node_ws.get(id) {
            nw = flag;
        }
        if nw {
            out.insert(id.clone());
        }
    }
    out
}

fn strip_keyword<'a>(stmt: &'a str, kw: &str) -> Option<&'a str> {
    let rest = stmt.strip_prefix(kw)?;
    rest.starts_with(char::is_whitespace)
        .then(|| rest.trim_start())
}

fn strip_mermaid_comment(raw: &str) -> &str {
    let mut quote = None;
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'%' && bytes.get(i + 1) == Some(&b'%') => return &raw[..i],
            None => {}
        }
        i += 1;
    }
    raw
}

fn split_outside_quotes(text: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut quote = None;
    let mut start = 0;
    for (i, ch) in text.char_indices() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => {}
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch == sep => {
                out.push(&text[start..i]);
                start = i + ch.len_utf8();
            }
            None => {}
        }
    }
    out.push(&text[start..]);
    out
}

fn split_style_targets(mut rest: &str) -> Option<(Vec<String>, &str)> {
    let mut targets = Vec::new();
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return None;
        }
        let token = rest.split_whitespace().next()?;
        if token.contains(':') {
            break;
        }
        if !token
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | ',' | '.'))
        {
            return None;
        }
        for part in token.split(',') {
            let part = part.trim();
            if !part.is_empty() {
                targets.push(part.to_owned());
            }
        }
        rest = &rest[token.len()..];
    }
    (!targets.is_empty()).then_some((targets, rest))
}

fn split_css_props(props: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in split_outside_quotes(props, ',') {
        let part = raw.trim().trim_end_matches(';').trim();
        if part.is_empty() {
            continue;
        }
        let continues_dash = !part.contains(':')
            && out.last().is_some_and(|prev| {
                prev.split_once(':')
                    .is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case("stroke-dasharray"))
            });
        if continues_dash {
            if let Some(last) = out.last_mut() {
                last.push(' ');
                last.push_str(part);
            }
        } else {
            out.push(part.to_owned());
        }
    }
    out
}

#[cfg(test)]
mod req_245_tests {
    #[test]
    fn base_theme_light_primary_text_keeps_subgraph_and_edge_labels_readable() {
        let source = "\
---
title: Service Topology
config:
  theme: base
  themeVariables:
    primaryColor: \"#1e3a5f\"
    primaryTextColor: \"#ffffff\"
---
flowchart TD
  subgraph Core [\"Core Services\"]
    A[Gateway] -->|calls| B[Worker]
  end
";
        let svg = crate::mermaid::render(source).unwrap();
        for needle in [">Core Services<", ">Service Topology<", ">calls<"] {
            let at = svg
                .find(needle)
                .unwrap_or_else(|| panic!("missing {needle}"));
            let open = svg[..at].rfind("<text ").unwrap();
            let tag = &svg[open..at];
            assert!(
                !tag.contains("fill=\"#FFFFFF\"") && !tag.contains("fill=\"#ffffff\""),
                "{needle} drawn white on light background: {tag}"
            );
        }
        // Node labels stay white on the dark `#1e3a5f` box fill.
        let at = svg.find(">Gateway<").unwrap();
        let open = svg[..at].rfind("<text ").unwrap();
        let tag = &svg[open..at];
        assert!(
            tag.contains("fill=\"#FFFFFF\"") || tag.contains("fill=\"#ffffff\""),
            "node label should stay white on dark primaryColor: {tag}"
        );
    }
}
