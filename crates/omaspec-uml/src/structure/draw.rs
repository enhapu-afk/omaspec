//! Draws a structure diagram. A package, node or frame a line runs into
//! from outside is laid out with what is around it ([`open`]); any other
//! is laid out on its own and becomes a box around its children's layout.
//!
//! Notes keep the side that was asked for. "Right" stays on the right,
//! including when the group runs left to right.

use super::skin::Skin;
use super::{Crossing, Dash, Direction, Group, Head, Link, Shape, Side};
use crate::Declined;
use crate::annotations::Annotations;
use crate::color::{self, Color, Paint};
use crate::graph::across::{self, Drawn, Placement};
use crate::graph::by_hand::{self, Arrow, Dress, Laid, LineMut};
use crate::graph::{self, Rect};
use crate::hand::Key;
use crate::map::Map;
use crate::sheet::GAP as NOTE_GAP;
use crate::svg::{Canvas, Stroke};
use crate::text::{Block, Family};

mod edges;
mod link_note;
mod mark;
mod marks;
mod measure;
mod member_line;
mod names;
mod notes;
mod open;
mod paint;
mod ports;
mod qualifier;
mod radial;
mod rows;
mod shapes;
mod spot;
#[cfg(test)]
mod tests;

#[cfg(test)]
use edges::on_border;
use edges::{BALL, SOCKET, card_rects, containers, dress, mark_width};
use measure::{
    arrow_stroke_and_colors, child_origin, fill_of, frame_of, legible_on, link_blocks,
    measure_element, note_colors,
};
use names::Names;
use notes::{Draft, member_end, note_size, notes_inside, place_notes};
use open::layout_group;
pub(crate) use paint::{ACTOR_FIGURE, paint_outline, words_area};
#[cfg(test)]
use paint::{HEX_INSET, SLANT, cloud_path, figure_top};
use paint::{
    dog_ear, drawn_tab, header_width, lollipop_name, lollipop_rooms_of, onto_tab, paint, tab_of,
    tab_width,
};
#[cfg(test)]
use ports::every_wire;
use ports::{port_name, ports};
use rows::text_area;

const MARGIN: f32 = 10.0;
const PAD_X: f32 = 12.0;
const PAD_Y: f32 = 6.0;
const MIN_W: f32 = 54.0;
const MIN_H: f32 = 28.0;
const COMP_PAD: f32 = 12.0;
/// A component's icon in its top right corner: its width, how far it
/// sits from the box's edge, and the air its name keeps from it.
const ICON_W: f32 = 15.0;
const ICON_H: f32 = 10.0;
const ICON_EDGE: f32 = 5.0;
const ICON_AIR: f32 = 6.0;
const COMP_GAP: f32 = 8.0;
const NOTE_PAD: f32 = 6.0;
/// A `--` between members, and the line under a class name.
const RULE: f32 = 10.0;
/// How far a package's body reaches past its tab at the least, so the
/// tab reads as one.
const SHOULDER: f32 = 16.0;
const HEAD_LENGTH: f32 = 10.0;
const HEAD_HALF: f32 = 4.0;
const MARK_LENGTH: f32 = 14.0;
/// Where an arrowhead's notch is, along it from its tip.
const NOTCH: f32 = 0.55;
const DEPTH: f32 = 10.0;
/// Cylinder caps and the stick figure, shared by measuring and painting.
const CAP: f32 = 9.0;
/// How far a cloud's scalloped edge dips into its box, and how long a bump
/// of it is at most.
const CLOUD_DIP: f32 = 6.0;
const CLOUD_BUMP: f32 = 26.0;
/// How wide a lollipop's circle is, and the gap under it to its name.
const LOLLIPOP: f32 = 16.0;
/// The side of a port's square.
const PORT: f32 = 12.0;
/// Between a port's square and its name.
const PORT_GAP: f32 = 3.0;
/// How far from a port's square a line steps across to it: past the
/// port's name beside the square.
const PORT_STEP_OFF: f32 = 24.0;
/// The room a component's mark takes at its top right corner, which its
/// name keeps off.
const COMPONENT_MARK: f32 = 24.0;
/// The most a port keeps for its name on either side: a longer one reaches
/// on into what lies beside, on the side where it overlaps least
/// ([`port_sides`]).
const PORT_NAME_CAP: f32 = 40.0;
/// How far a port's name may reach past its box into the room beside it,
/// which the layout keeps between two boxes anyway.
const PORT_NAME_ROOM: f32 = 20.0;
const LOLLIPOP_GAP: f32 = 3.0;
/// The side of an association's diamond (`<> D`), as PlantUML draws it.
const DIAMOND: f32 = 24.0;

pub fn draw(diagram: &super::Diagram) -> Result<String, Declined> {
    drawn(diagram, false).map(|(svg, _)| svg)
}

/// The SVG, and where its lines are in it: each as a wire the writer may
/// draw by hand.
pub fn draw_mapped(diagram: &super::Diagram) -> Result<(String, Map), Declined> {
    drawn(diagram, true)
}

/// The SVG, and its map when `mapped` asks for one; an empty map else.
fn drawn(diagram: &super::Diagram, mapped: bool) -> Result<(String, Map), Declined> {
    let mut skin = Skin::from_params(&diagram.frame.skinparams)?;
    skin.upright = diagram.mermaid;
    let mut canvas = Canvas::new(&skin.font_name, skin.monochrome);
    // Set first: what takes the page's fill takes its gradient. A
    // picture inside a note has no page of its own: the note's is it.
    canvas.page_gradient(skin.page_gradient.filter(|_| !crate::embedded::inside()));
    canvas.sketch(skin.sketch);
    canvas.shadows(skin.shadow);
    canvas.faces(&skin.faces);
    let family = canvas.family();
    let annotations = Annotations::new(
        &diagram.frame,
        [
            skin.title_font,
            skin.header_font,
            skin.footer_font,
            skin.caption_font,
        ],
        family,
    )?;
    let hands = &diagram.frame.by_hand;
    let mut given = crate::svg::Given::default();
    let mut all_places = Vec::new();
    let mut all_wires = Vec::new();
    let mut all_misses = Vec::new();
    let mut all_inside = Vec::new();
    let mut cursor_y = annotations.top();
    const PAGE_GAP: f32 = 32.0;

    for (page_idx, page) in std::iter::once(&diagram.root)
        .chain(&diagram.more_pages)
        .enumerate()
    {
        let is_radial = diagram.frame.radial || skin.radial;
        let mut scene = if is_radial {
            radial::layout_group(page, &skin, family)?
        } else {
            layout_group(page, &skin, family, true)?
        };
        circles_beside(page, &scene)?;
        link_crossings(page, &mut scene, &skin, family)?;
        member_line::link(page, &mut scene);
        ports(page, &mut scene)?;
        let mut arrows = if mapped || (!hands.is_empty() && page_idx == 0) {
            arrows(page)
        } else {
            Vec::new()
        };
        member_line::lead(page, &scene, &mut arrows);
        let misses = if hands.is_empty() || page_idx > 0 {
            Vec::new()
        } else {
            by_hand::lay(&placements(&scene.nodes), &arrows, &mut scene, hands)
        };
        qualifier::fit(&mut scene);
        if skin.polyline && !is_radial && hands.is_empty() {
            scene.apply_polyline();
        }
        if page_idx > 0 {
            cursor_y += PAGE_GAP;
        }
        let page_top = cursor_y + scene.rise();
        let page_h = scene.height.max(
            scene
                .nodes
                .iter()
                .map(|n| n.rect.y + n.rect.h)
                .fold(0.0, f32::max),
        );
        scene.offset(0.0, page_top);
        let names = Names::of_with(page, &mut given);
        paint(&mut canvas, &skin, &scene, &names);
        cursor_y = page_top + page_h;
        if mapped {
            let top = placements(&scene.nodes);
            let page_hands = if page_idx == 0 { hands.as_slice() } else { &[] };
            all_places.extend(places(page, &top, &diagram.frame.held, &names));
            all_wires.extend(by_hand::wires(
                &top,
                &arrows,
                &scene,
                page_hands,
                |points| crate::curve::flatten(points, skin.curve),
                |path, slot, drawn| dress(&scene, (path, slot), drawn, &skin, &names),
            ));
            if page_idx == 0 {
                all_misses.extend(misses);
                all_misses.extend(crate::hand::said(
                    &diagram.frame.held,
                    &diagram.frame.unplaced,
                    &scene.all_unheld(),
                ));
            }
            notes_inside(&scene, &names, &mut all_inside);
        }
    }
    annotations.draw(&mut canvas);
    let map = if mapped {
        all_misses.sort();
        canvas.place(
            Map {
                places: all_places,
                wires: all_wires,
                misses: all_misses,
                inside: all_inside,
                ..Map::default()
            },
            MARGIN,
        )
    } else {
        Map::default()
    };
    Ok((canvas.finish(MARGIN, skin.background), map))
}

/// Every line of the diagram, with what the block of lines by hand calls
/// it: the names lines use for its ends.
/// Puts each label whose side the writer chose by hand on that side of
/// its line ([`crate::hand::Label`]).
pub fn label_by_hand(root: &mut Group, labels: &[crate::hand::Label]) {
    if labels.is_empty() {
        return;
    }
    let keyed = arrows(root);
    for label in labels {
        let Some((arrow, _)) = keyed.iter().find(|(_, key)| *key == label.key) else {
            continue;
        };
        let mut group = &mut *root;
        for &index in &arrow.path {
            group = &mut group.nodes[index].children;
        }
        let link = match group.edges.get_mut(arrow.slot) {
            Some(edge) => edge,
            None => &mut group.crossings[arrow.slot - group.edges.len()].arrow,
        };
        link.label_before = Some(label.side.before());
    }
}

fn arrows(root: &Group) -> Vec<(Arrow, Key)> {
    fn collect(group: &Group, path: &mut Vec<usize>, out: &mut Vec<Arrow>) {
        let within = |end: &[usize]| [path.as_slice(), end].concat();
        // A hidden line is no line of the picture: not in its map, and
        // not one to shape by hand.
        for (slot, edge) in group.edges.iter().enumerate() {
            if edge.hidden {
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
        for (index, crossing) in group.crossings.iter().enumerate() {
            if crossing.arrow.hidden {
                continue;
            }
            out.push(Arrow {
                path: path.clone(),
                slot: group.edges.len() + index,
                from: within(&crossing.from),
                to: within(&crossing.to),
                order: crossing.arrow.line,
                line: Some(crossing.arrow.line),
                lead: [None; 2],
                label_before: crossing.arrow.label_before,
            });
        }
        for (index, node) in group.nodes.iter().enumerate() {
            path.push(index);
            collect(&node.children, path, out);
            path.pop();
        }
    }
    let mut found = Vec::new();
    collect(root, &mut Vec::new(), &mut found);
    by_hand::keyed(found, |path| key_at(root, path))
}

/// The key of the box at `path`.
fn key_at(root: &Group, path: &[usize]) -> String {
    let mut group = root;
    let mut key = String::new();
    for &index in path {
        let Some(node) = group.nodes.get(index) else {
            break;
        };
        // A box without a name has none to be held by.
        match super::unnamed(node) {
            true => key.clear(),
            false => key.clone_from(&node.key),
        }
        group = &node.children;
    }
    key
}

/// Every box a writer may hold in place, for the map (docs/adr/0021).
fn places(
    root: &Group,
    top: &[Placement],
    held: &[(usize, crate::hand::Hold)],
    names: &Names,
) -> Vec<crate::map::Place> {
    let across = |within: &[usize]| {
        let mut group = root;
        for &index in within {
            match group.nodes.get(index) {
                Some(node) => group = &node.children,
                None => return false,
            }
        }
        group.direction == Direction::Right
    };
    by_hand::places(
        top,
        |path| key_at(root, path),
        across,
        held,
        |path| Some(names.node(path)),
    )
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
        let edge = self.scene_at(path)?.edges.get_mut(slot)?;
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
        let Some(edge) = here.edges.get(slot) else {
            return Vec::new();
        };
        let containers = containers(self);
        edge.label_rect()
            .into_iter()
            .chain(card_rects(edge, &containers))
            .collect()
    }

    fn has_middle_label(&self, path: &[usize], slot: usize) -> bool {
        let mut here = self;
        for &index in path {
            let Some(node) = here.nodes.get(index) else {
                return false;
            };
            here = &node.children;
        }
        here.edges
            .get(slot)
            .and_then(PlacedEdge::label_rect)
            .is_some()
    }

    fn drawn(&self) -> Drawn {
        let mut drawn = Drawn::default();
        drawn_in(self, &mut drawn);
        drawn
    }
}

/// One group after layout. `width` and `height` are the graph, which is
/// what a parent sizes its box from. A note above the first row can sit
/// outside that, and the canvas still grows to hold it.
type Scene = graph::open::Scene<Item, Look>;
type Placed = graph::open::Placed<Item, Look>;
type PlacedEdge = graph::open::Wire<Look>;
type PlacedNote = graph::open::Note;
type Measured = graph::open::Measured<Item, Look>;

/// What a box keeps for painting.
struct Item {
    /// Its key: what the sketch look seeds its strokes with.
    name: String,
    /// Zero-based line of the source that declares or first mentions it.
    line: usize,
    shape: Shape,
    /// A business actor or use case: a stroke across its head or end.
    business: bool,
    /// The row of a figure's band, between its stereotypes and its name:
    /// an actor's, a boundary's, a control's, an entity's; of a circle,
    /// the row its name starts at, its stereotypes over it.
    figure: Option<usize>,
    fill: Paint,
    /// The gradient its shape is filled with, where it is one.
    gradient: Option<color::Gradient>,
    border: Stroke,
    rows: Vec<Row>,
    /// First member row. Equal to `rows.len()` when the box has none.
    body: usize,
    /// How far the title band reaches down from the top of the box.
    /// Lines into a container stay below it. Zero for a leaf that is not a
    /// package; a package uses it as the tab's height.
    banner: f32,
    gap: f32,
    composite: bool,
    /// Followed on a click on the box and its words.
    link: Option<crate::text::Link>,
    /// The flow runs down the page. A lollipop's box is its circle alone,
    /// so the lines end on it; its words stand over it and under it, with
    /// their room kept ([`open::lollipop_rooms`]).
    beside: bool,
    /// In a flow to the right, a lollipop's words all over its circle,
    /// where a line within the rank takes the side under it
    /// ([`open::name_before`]).
    name_before: bool,
    /// `hide Name`: the box keeps its place and is not drawn.
    hidden: bool,
    /// The circle before a class's name.
    spot: Option<spot::Spot>,
    /// `#header:blue/red`: the fill of its name band, and the gradient it
    /// runs as where it is one.
    header: Option<(Paint, Option<color::Gradient>)>,
    /// Its words stand in brackets over lines of their own (`node n [ …
    /// ]`) in a box with straight sides: their rules reach its edges.
    across: bool,
    /// Its words were made to read on its own gradient, on both its ends,
    /// and nothing else lies on it: a look leaves the gradient as written.
    read: bool,
    /// The same of its name band's gradient.
    band_read: bool,
    /// How far a container's name stands off the middle of its band:
    /// beside the lines of the ports on its top border ([`ports`]).
    name_dx: f32,
    /// A port's name stands right of its square, the line from outside
    /// coming from the left ([`ports`]).
    name_right: bool,
    actor_style: crate::actors::ActorStyle,
    round: Option<f32>,
    aside: f32,
    inward_min_w: f32,
}

/// What a line keeps for painting, besides its label.
struct Look {
    /// Zero-based line of the source that writes this link.
    line: usize,
    from_card: Block,
    to_card: Block,
    from_head: Head,
    to_head: Head,
    stroke: Stroke,
    colors: Vec<Color>,
    middle: Option<super::MidCircle>,
    /// `-[#red]->`: a color of its own, which its heads keep.
    own_color: bool,
    /// `-[hidden]-`: laid out, not painted.
    hidden: bool,
    /// `note on link`: the note and the line's words in the room the
    /// layout keeps for the words.
    note: Option<link_note::Drawn>,
    /// Which ends leave their box on a stem at a member's row
    /// ([`member_line`]): a multiplicity there may stand past its bend.
    stems: [bool; 2],
    /// The words of the qualifier at each end, empty where it has none.
    qualifiers: [Block; 2],
    /// Where each qualifier stands, once the line is laid
    /// ([`qualifier::fit`]).
    qualified: [Option<qualifier::Placed>; 2],
}

impl Look {
    /// The look of `arrow` with its measured multiplicities. A hidden line
    /// has no heads, so nothing of it is drawn or listed.
    fn of(arrow: &Link, blocks_from: Block, blocks_to: Block, stroke: Stroke) -> Look {
        let head = |head| if arrow.hidden { Head::None } else { head };
        Look {
            line: arrow.line,
            from_card: blocks_from,
            to_card: blocks_to,
            from_head: head(arrow.from_head),
            to_head: head(arrow.to_head),
            stroke,
            colors: Vec::new(),
            middle: if arrow.hidden {
                None
            } else {
                arrow.style.middle
            },
            own_color: arrow.color.is_some(),
            hidden: arrow.hidden,
            note: None,
            stems: [false; 2],
            qualifiers: [Block::empty(), Block::empty()],
            qualified: [None, None],
        }
    }
}

enum Row {
    Center(Block),
    Left(Block),
    Rule(Dash),
    /// A header row beside the circle before a class's name, which takes
    /// `room` before its words ([`spot`]); the name with the mark of the
    /// class's visibility before it (`-class`).
    Spotted {
        block: Block,
        left: bool,
        room: f32,
        mark: Option<mark::Mark>,
    },
    /// A member with the column of the marks of visibility before it,
    /// `room` wide, its own mark in it where it has one ([`mark`]).
    Marked {
        block: Block,
        mark: Option<mark::Mark>,
        room: f32,
    },
    /// Room above and below a header that holds a circle.
    Space(f32),
}

impl Row {
    fn width(&self) -> f32 {
        match self {
            Row::Center(block) | Row::Left(block) => block.width,
            Row::Spotted {
                block, room, mark, ..
            } => block.width + room + mark.map_or(0.0, |mark| mark.before_name()),
            Row::Marked { block, room, .. } => block.width + room,
            Row::Rule(_) | Row::Space(_) => 0.0,
        }
    }

    fn height(&self) -> f32 {
        match self {
            Row::Center(block)
            | Row::Left(block)
            | Row::Spotted { block, .. }
            | Row::Marked { block, .. } => block.height,
            Row::Rule(_) => RULE,
            Row::Space(height) => *height,
        }
    }

    fn block(&self) -> Option<&Block> {
        match self {
            Row::Center(block)
            | Row::Left(block)
            | Row::Spotted { block, .. }
            | Row::Marked { block, .. } => Some(block),
            Row::Rule(_) | Row::Space(_) => None,
        }
    }
}

struct Labeled {
    /// The room of the line's words, its note's too where it has one.
    label: Block,
    from_card: Block,
    to_card: Block,
    note: Option<link_note::Drawn>,
    /// The words of the qualifier at each end.
    qualifiers: [Block; 2],
}

fn graph_direction(direction: Direction) -> graph::Direction {
    match direction {
        Direction::Down => graph::Direction::Down,
        Direction::Right => graph::Direction::Right,
    }
}

fn link_crossings(
    root: &Group,
    scene: &mut Scene,
    skin: &Skin,
    family: Family,
) -> Result<(), Declined> {
    let mut found = Vec::new();
    gather(root, &mut Vec::new(), &mut found);
    // The lines laid out with the groups around them are drawn already.
    found.retain(|(path, slot, _)| {
        scene
            .scene_at(path)
            .is_some_and(|host| host.edges.get(*slot).is_some_and(|e| e.points.len() < 2))
    });
    if found.is_empty() {
        return Ok(());
    }
    let mut labels = Vec::with_capacity(found.len());
    let mut links = Vec::with_capacity(found.len());
    for (path, _, crossing) in &found {
        let blocks = link_blocks(&crossing.arrow, skin, family)?;
        links.push(across::Link {
            from: [path.as_slice(), crossing.from.as_slice()].concat(),
            to: [path.as_slice(), crossing.to.as_slice()].concat(),
            label: (blocks.label.width, blocks.label.height),
            label_before: crossing.arrow.label_before,
            shape: None,
            stand: [None; 2],
            sealed: [false; 2],
            closed: [false; 2],
        });
        labels.push(blocks);
    }
    let top = placements(&scene.nodes);
    let mut drawn = Drawn::default();
    drawn_in(scene, &mut drawn);
    let routed = across::link(&top, &links, &drawn);
    let mut used_labels = drawn.labels.clone();
    let mut used_lines: Vec<((f32, f32), (f32, f32))> = drawn
        .lines
        .iter()
        .flat_map(|pts| pts.windows(2).map(|w| (w[0], w[1])))
        .collect();
    for (((path, slot, crossing), blocks), linked) in found.into_iter().zip(labels).zip(routed) {
        let from_full = [path.as_slice(), crossing.from.as_slice()].concat();
        let to_full = [path.as_slice(), crossing.to.as_slice()].concat();
        let into_inner = to_full.len() > from_full.len() && to_full.starts_with(&from_full);
        let from_inner = from_full.len() > to_full.len() && from_full.starts_with(&to_full);
        let (points, label_at) = if into_inner || from_inner {
            let (outer_path, inner_path) = if into_inner {
                (&from_full, &to_full)
            } else {
                (&to_full, &from_full)
            };
            let Some(frame) = scene.placed_at(outer_path) else {
                return Err(Declined::at(
                    crossing.arrow.line,
                    "no way was found for this line between the elements",
                ));
            };
            let Some(node) = scene.placed_at(inner_path) else {
                return Err(Declined::at(
                    crossing.arrow.line,
                    "no way was found for this line between the elements",
                ));
            };
            let frame_rect = frame.rect;
            let node_rect = node.rect;
            let title = (frame.item.composite && frame.item.banner > 0.0).then(|| name_band(frame));
            let aside = frame.item.aside;
            let mut others = Vec::new();
            rects_in_excluding(
                &frame.children,
                &inner_path[outer_path.len()..],
                &mut others,
            );
            let own = title.and_then(|title| {
                across::from_title(title, node_rect, &others).or_else(|| {
                    (aside > 0.0).then(|| {
                        across::down_the_side(frame_rect, title, node_rect, &others, COMP_PAD)
                    })?
                })
            });
            let (mut points, preset_label) = match (own, linked) {
                (Some(mut pts), _) => {
                    if !into_inner {
                        pts.reverse();
                    }
                    (pts, None)
                }
                (None, Some(linked)) => (linked.points, Some(linked.label_at)),
                (None, None) => {
                    let mut pts = inward_fallback(frame_rect, node_rect, title);
                    if !into_inner {
                        pts.reverse();
                    }
                    (pts, None)
                }
            };
            if let Some(inner_placed) = scene.placed_at(inner_path) {
                open::clip_end(inner_placed, &mut points, !into_inner);
            }
            let label_at = match preset_label {
                Some(at) => at,
                None => place_inward_label(
                    &points,
                    (blocks.label.width, blocks.label.height),
                    frame_rect,
                    title,
                    node_rect,
                    &others,
                    &used_labels,
                    &used_lines,
                    crossing.arrow.label_before,
                ),
            };
            if blocks.label.width > 0.0 && blocks.label.height > 0.0 {
                used_labels.push(Rect {
                    x: label_at.0,
                    y: label_at.1,
                    w: blocks.label.width,
                    h: blocks.label.height,
                });
            }
            used_lines.extend(points.windows(2).map(|w| (w[0], w[1])));
            (points, label_at)
        } else {
            let Some(mut linked) = linked else {
                return Err(Declined::at(
                    crossing.arrow.line,
                    "no way was found for this line between the elements",
                ));
            };
            if let Some(from_placed) = scene.placed_at(&from_full) {
                open::clip_end(from_placed, &mut linked.points, true);
            }
            if let Some(to_placed) = scene.placed_at(&to_full) {
                open::clip_end(to_placed, &mut linked.points, false);
            }
            (linked.points, linked.label_at)
        };
        let Some(host) = scene.scene_at(&path) else {
            return Err(Declined::at(
                crossing.arrow.line,
                "no way was found for this line between the elements",
            ));
        };
        let Some(edge) = host.edges.get_mut(slot) else {
            continue;
        };
        let (stroke, colors) = arrow_stroke_and_colors(skin, &crossing.arrow)?;
        *edge = PlacedEdge {
            points,
            label: blocks.label,
            label_at,
            label_before: crossing.arrow.label_before,
            look: Look {
                note: blocks.note,
                qualifiers: blocks.qualifiers,
                colors,
                ..Look::of(&crossing.arrow, blocks.from_card, blocks.to_card, stroke)
            },
        };
    }
    Ok(())
}

fn rects_in_excluding(scene: &Scene, target_rel: &[usize], out: &mut Vec<Rect>) {
    for (idx, node) in scene.nodes.iter().enumerate() {
        if target_rel.first() == Some(&idx) {
            if target_rel.len() > 1 {
                if node.item.composite && node.item.banner > 0.0 {
                    out.push(name_band(node));
                }
                rects_in_excluding(&node.children, &target_rel[1..], out);
            }
            continue;
        }
        out.push(node.rect);
    }
}

fn inward_fallback(frame: Rect, node: Rect, title: Option<Rect>) -> Vec<(f32, f32)> {
    let (cx, cy) = (node.x + node.w / 2.0, node.y + node.h / 2.0);
    let top_y = title.map_or(frame.y, |t| t.y + t.h);
    if node.y >= top_y {
        vec![(cx, top_y), (cx, node.y)]
    } else if cx - frame.x <= (frame.x + frame.w) - cx {
        vec![(frame.x, cy), (node.x, cy)]
    } else {
        vec![(frame.x + frame.w, cy), (node.x + node.w, cy)]
    }
}

#[allow(clippy::too_many_arguments)]
type LineSegment = ((f32, f32), (f32, f32));

#[allow(clippy::too_many_arguments)]
fn place_inward_label(
    points: &[(f32, f32)],
    (w, h): (f32, f32),
    frame: Rect,
    title: Option<Rect>,
    node: Rect,
    others: &[Rect],
    used_labels: &[Rect],
    used_lines: &[LineSegment],
    label_before: Option<bool>,
) -> (f32, f32) {
    if w <= 0.0 || h <= 0.0 || points.is_empty() {
        return points.first().copied().unwrap_or((0.0, 0.0));
    }
    let mut solids = Vec::with_capacity(others.len() + used_labels.len() + 2);
    solids.push(node);
    solids.extend(title);
    solids.extend_from_slice(others);
    solids.extend_from_slice(used_labels);
    let frames = [frame];
    let room = crate::graph::route::LabelRoom {
        solids: &solids,
        frames: &frames,
        lines: used_lines,
        origin: (frame.x, frame.y),
        on_line: false,
    };
    if let Some((cx, cy)) =
        crate::graph::route::label_spot_sided(points, (w, h), &room, None, label_before)
    {
        return (cx - w / 2.0, cy - h / 2.0);
    }
    let a = points[0];
    let b = points[points.len() - 1];
    if (a.0 - b.0).abs() < 0.5 {
        (a.0 + 6.0, (a.1 + b.1 - h) / 2.0)
    } else {
        ((a.0 + b.0 - w) / 2.0, a.1 - h - 4.0)
    }
}

/// Every crossing, with the path to its group and its place among the
/// group's edges, which come first.
fn gather<'a>(
    group: &'a Group,
    path: &mut Vec<usize>,
    out: &mut Vec<(Vec<usize>, usize, &'a Crossing)>,
) {
    for (index, crossing) in group.crossings.iter().enumerate() {
        out.push((path.clone(), group.edges.len() + index, crossing));
    }
    for (index, node) in group.nodes.iter().enumerate() {
        path.push(index);
        gather(&node.children, path, out);
        path.pop();
    }
}

fn placements(nodes: &[Placed]) -> Vec<Placement> {
    nodes
        .iter()
        .map(|node| {
            let frame = node.item.composite;
            let title = (frame && node.item.banner > 0.0).then(|| name_band(node));
            Placement {
                rect: node.rect,
                flat: is_flat(node.item.shape),
                frame,
                title,
                children: if node.item.composite {
                    placements(&node.children.nodes)
                } else {
                    Vec::new()
                },
            }
        })
        .collect()
}

/// Where a container's name is, which lines keep off: a package's tab,
/// or the middle of the band over the others. The rest of the band is
/// open, so a line comes in from above where its end is, as in PlantUML.
fn name_band(node: &Placed) -> Rect {
    let rect = node.rect;
    let name = header_width(node);
    match node.item.shape {
        Shape::Package | Shape::Folder => Rect {
            w: tab_width(rect.w, name),
            h: node.item.banner,
            ..rect
        },
        _ => {
            let (area, _) = text_area(node);
            let w = (name + PAD_X * 2.0).min(area.w);
            Rect {
                x: area.x + (area.w - w) / 2.0,
                y: rect.y,
                w,
                h: node.item.banner,
            }
        }
    }
}

fn is_flat(shape: Shape) -> bool {
    !matches!(
        shape,
        Shape::UseCase
            | Shape::Actor
            | Shape::Database
            | Shape::Storage
            | Shape::Hexagon
            | Shape::Lollipop
            | Shape::Port
            | Shape::PortIn
            | Shape::PortOut
            | Shape::Diamond
            | Shape::Point
            | Shape::Robust(_)
    )
}

/// Whether a line's words take room: words, or the room of a note on it
/// with them ([`link_note`]), which has no words of its own.
fn has_room(label: &Block) -> bool {
    label.width > 0.0 && label.height > 0.0
}

fn drawn_in(scene: &Scene, drawn: &mut Drawn) {
    for edge in &scene.edges {
        if edge.points.len() < 2 {
            continue;
        }
        drawn.lines.push(edge.points.clone());
        if has_room(&edge.label) {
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
        drawn_in(&node.children, drawn);
    }
}

/// Declines a circle on a package that opens: PlantUML draws it beside
/// the package, and a line within a rank to a container that opens is
/// laid into the next rank.
fn circles_beside(group: &Group, scene: &Scene) -> Result<(), Declined> {
    for edge in group.edges.iter().filter(|edge| edge.level.is_some()) {
        let ends = [edge.from, edge.to].map(|at| (group.nodes.get(at), scene.nodes.get(at)));
        let circle = ends
            .iter()
            .any(|(node, _)| node.is_some_and(|node| node.shape == Shape::Lollipop));
        let opened = ends
            .iter()
            .any(|(_, placed)| placed.is_some_and(|placed| placed.opened));
        if circle && opened {
            return Err(Declined::at(
                edge.line,
                "a circle on a package that opens is not supported yet",
            ));
        }
    }
    for (node, placed) in group.nodes.iter().zip(&scene.nodes) {
        if placed.opened {
            circles_beside(&node.children, &placed.children)?;
        }
    }
    Ok(())
}
