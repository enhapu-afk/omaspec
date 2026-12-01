//! Draws a structure diagram. A package, node or frame a line runs into
//! from outside is laid out with what is around it ([`open`]); any other
//! is laid out on its own and becomes a box around its children's layout.
//!
//! Notes keep the side that was asked for. "Right" stays on the right,
//! including when the group runs left to right.

use std::fmt::Write as _;

use super::skin::{ComponentStyle, Skin};
use super::{Crossing, Dash, Direction, Element, Group, Head, Link, Member, Shape, Side};
use crate::Declined;
use crate::annotations::Annotations;
use crate::color::{self, Color, Paint};
use crate::graph::across::{self, Drawn, Placement};
use crate::graph::by_hand::{self, Arrow, Dress, Laid, LineMut};
use crate::graph::{self, Rect};
use crate::hand::Key;
use crate::map::{self, HeadFill, Map};
use crate::sheet::GAP as NOTE_GAP;
use crate::svg::{Align, Canvas, Layer, Stroke, n};
use crate::text::{self, Block, Family, Font, Style};

mod link_note;
mod mark;
mod member_line;
mod names;
mod open;
mod qualifier;
mod shapes;
mod spot;

use names::Names;
use open::layout_group;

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
const ACTOR_H: f32 = 50.0;
const ACTOR_W: f32 = 40.0;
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
    let mut scene = layout_group(&diagram.root, &skin, family, true)?;
    circles_beside(&diagram.root, &scene)?;
    link_crossings(&diagram.root, &mut scene, &skin, family)?;
    member_line::link(&diagram.root, &mut scene);
    ports(&diagram.root, &mut scene)?;
    let hands = &diagram.frame.by_hand;
    let mut arrows = if mapped || !hands.is_empty() {
        arrows(&diagram.root)
    } else {
        Vec::new()
    };
    member_line::lead(&diagram.root, &scene, &mut arrows);
    let misses = if hands.is_empty() {
        Vec::new()
    } else {
        by_hand::lay(&placements(&scene.nodes), &arrows, &mut scene, hands)
    };
    qualifier::fit(&mut scene);
    // Room above for notes over the top box, so none reaches the title.
    scene.offset(0.0, annotations.top() + scene.rise());
    // Every part by its name from the source (docs/adr/0037).
    let names = Names::of(&diagram.root);
    paint(&mut canvas, &skin, &scene, &names);
    annotations.draw(&mut canvas);
    let map = if mapped {
        let top = placements(&scene.nodes);
        canvas.place(
            Map {
                places: places(&diagram.root, &top, &diagram.frame.held, &names),
                wires: by_hand::wires(
                    &top,
                    &arrows,
                    &scene,
                    hands,
                    |points| crate::curve::flatten(points, skin.curve),
                    |path, slot, drawn| dress(&scene, (path, slot), drawn, &skin, &names),
                ),
                misses: {
                    let mut misses = misses;
                    misses.extend(crate::hand::said(
                        &diagram.frame.held,
                        &diagram.frame.unplaced,
                        &scene.all_unheld(),
                    ));
                    misses.sort();
                    misses
                },
                inside: {
                    let mut inside = Vec::new();
                    notes_inside(&scene, &names, &mut inside);
                    inside
                },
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
}

/// What a line keeps for painting, besides its label.
struct Look {
    from_card: Block,
    to_card: Block,
    from_head: Head,
    to_head: Head,
    stroke: Stroke,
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
            from_card: blocks_from,
            to_card: blocks_to,
            from_head: head(arrow.from_head),
            to_head: head(arrow.to_head),
            stroke,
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

fn child_origin(rect: Rect, item: &Measured) -> (f32, f32) {
    let (x, w) = match item.item.shape {
        Shape::Node => (rect.x, rect.w - DEPTH),
        Shape::Stack => (rect.x + shapes::WING, rect.w - 2.0 * shapes::WING),
        // Between its round ends.
        Shape::Queue => (rect.x + shapes::BOW, rect.w - 3.0 * shapes::BOW),
        // Clear of its point, and of a process's; within a hexagon's
        // slanted sides.
        Shape::Hexagon => (rect.x + HEX_INSET, rect.w - 2.0 * HEX_INSET),
        Shape::Action => (rect.x, rect.w - shapes::NOTCH),
        Shape::Process => (rect.x + shapes::NOTCH, rect.w - 2.0 * shapes::NOTCH),
        _ => (rect.x, rect.w),
    };
    let ox = x + (w - item.children.width) / 2.0;
    let oy = rect.y + item.item.banner + item.item.gap;
    (ox, oy)
}

/// How many points an action's (one) and a process's (two) sides take.
fn notches(shape: Shape) -> f32 {
    match shape {
        Shape::Action => 1.0,
        Shape::Process => 2.0,
        _ => 0.0,
    }
}

/// Whether `el` holds others, drawn open: a container with nothing in
/// it is drawn as a box, as PlantUML draws one.
fn holds(el: &Element) -> bool {
    el.composite && !(el.children.nodes.is_empty() && el.children.notes.is_empty())
}

/// A container the layout around it opens holds no layout of its own; it
/// is measured as if it held something.
fn measure_element(
    el: &Element,
    skin: &Skin,
    family: Family,
    open: bool,
    direction: Direction,
) -> Result<Measured, Declined> {
    let stereotypes = el
        .stereotypes
        .iter()
        .map(|s| s.value.as_str())
        .chain(el.hidden_stereotypes.iter().map(String::as_str));
    // Data among the boxes takes no rectangle's skinparams or styles, as
    // in PlantUML: what every box takes, its own colors over it.
    let mut look = match el.data {
        Some(_) => skin.data,
        None => skin.look(el.shape, holds(el), stereotypes),
    };
    // An interface's name is italic, as an abstract class's, whatever
    // style its font has, as PlantUML writes it: a protocol's not, nor
    // one Mermaid wrote.
    let protocol = el
        .spot
        .as_ref()
        .is_some_and(|spot| spot.kind == super::SpotKind::Protocol);
    if el.shape == Shape::Interface && !protocol && !skin.upright {
        look.font = look.font.italic();
    }
    if let Some(value) = &el.text_color {
        let color = match color::parse(value).map_err(|err| Declined::at(el.line, err))? {
            Some(color) => color,
            None => {
                return Err(Declined::at(
                    el.line,
                    "a text color must not be transparent",
                ));
            }
        };
        look.font.color = color;
        look.member.color = color;
        look.stereo.color = color;
    }
    let (fill, gradient, border) = paints(el, &look)?;
    let header = header_of(el)?;
    // `skinparam packageStyle`: a package drawn as another shape, in its
    // own look.
    let shape = match el.shape {
        Shape::Package => skin.package_style.unwrap_or(Shape::Package),
        other => other,
    };
    // A fill the writer gave a box may be anything under the skin's text:
    // light under the light text of a dark look. The words are moved
    // towards black or white, whichever reads better there, until they
    // read. An actor's name stands under the figure, a circle's and a
    // port's beside it, on the page; a label has no box for its fill.
    // Over a gradient they read on both its ends.
    let (name_font, stereo_font) = (look.font, look.stereo);
    let measured = el.text_color.is_none()
        && el.fill.is_some()
        && !matches!(
            el.shape,
            Shape::Actor
                | Shape::Lollipop
                | Shape::PortIn
                | Shape::PortOut
                | Shape::Robust(_)
                | Shape::Label
        );
    if measured {
        let grounds = color::grounds(fill, gradient);
        for font in [&mut look.font, &mut look.member, &mut look.stereo] {
            legible_on(font, &grounds);
        }
    }
    // Whether its words read on both ends of its own gradient, so a look
    // may leave that gradient as written ([`Canvas::gradient_read_over`]).
    // Not a box that holds others, whose words were not measured, nor a
    // gradient of the skin's, which the looks turn with the skin's words.
    let reads = |fonts: &[Font], grounds: &[Color]| {
        fonts.iter().all(|font| {
            grounds
                .iter()
                .all(|ground| font.color.contrast(*ground) >= 4.5)
        })
    };
    let read = measured
        && !el.composite
        && reads(
            &[look.font, look.member, look.stereo],
            &color::grounds(fill, gradient),
        );
    // A name and its stereotypes on the header's own fill read there,
    // from the skin's colors.
    let mut band_read = false;
    if let Some((band, band_gradient)) = header
        && el.text_color.is_none()
    {
        let grounds = color::grounds(band, band_gradient);
        (look.font, look.stereo) = (name_font, stereo_font);
        for font in [&mut look.font, &mut look.stereo] {
            legible_on(font, &grounds);
        }
        band_read = reads(&[look.font, look.stereo], &grounds);
    }
    // An actor's and a use case's words belong to their figure.
    let left = skin.left
        && !matches!(
            el.shape,
            Shape::Actor | Shape::UseCase | Shape::Lollipop | Shape::Robust(_)
        );
    // The marks of visibility, where the skin draws them, on the box's
    // fill.
    let grounds = match color::grounds(fill, gradient) {
        grounds if grounds.is_empty() => vec![skin.background.unwrap_or(Color::WHITE)],
        grounds => grounds,
    };
    let marks = (skin.icon_size > 0.0).then_some((grounds.as_slice(), skin.icon_size));
    let (mut rows, mut body) = if matches!(el.shape, Shape::Point | Shape::Diamond) {
        (Vec::new(), 0)
    } else if let Some(data) = &el.data {
        data_rows(
            el,
            data,
            &look,
            (fill, border.color),
            (skin.monochrome, family),
        )?
    } else {
        rows_of(el, &look, family, left, marks)?
    };
    // A figure's band between its stereotypes and its name, as PlantUML
    // 1.2026 draws an actor's and a boundary's.
    let band = match shape {
        Shape::Robust(_) => Some(shapes::FIGURE),
        Shape::Actor if !el.composite => Some(ACTOR_H),
        _ => None,
    };
    let figure = match band {
        Some(band) => {
            let at = el.stereotypes.len().min(rows.len());
            rows.insert(at, Row::Space(band));
            body += 1;
            Some(at)
        }
        None if shape == Shape::Lollipop => Some(el.stereotypes.len().min(rows.len())),
        None => None,
    };
    // A package holding nothing has its name in the tab and its
    // stereotypes, or what a fold says it holds, in the body, as
    // PlantUML draws one.
    let tabbed = matches!(shape, Shape::Package | Shape::Folder) && !el.composite;
    // Words in brackets are no name: they stand in the body, under a tab
    // of its own, as PlantUML draws them: a folder's empty, a package's
    // with the package's name.
    // A folder's tab is empty, its name in its body, as PlantUML 1.2026
    // draws one.
    if tabbed && (el.described || shape == Shape::Folder) {
        let tab = match shape == Shape::Package && !super::unnamed(el) {
            true => Row::Center(
                text::block(&el.key, look.font, family)
                    .map_err(|err| Declined::at(el.label.line, err))?,
            ),
            false => Row::Space(look.font.size),
        };
        rows.insert(0, tab);
        body = 1;
    }
    if tabbed && body > el.stereotypes.len() {
        rows[..body].rotate_left(el.stereotypes.len());
        body -= el.stereotypes.len();
    }
    let spot = spot::measure(el, skin, family)?;
    let named = el
        .visibility
        .zip(marks)
        .map(|(sign, (grounds, size))| mark::Mark::new(sign, true, grounds, size));
    if let Some(spot) = &spot {
        body = spot::beside(&mut rows, body, spot, named);
    } else if let (Some(mark), Some(at)) = (named, body.checked_sub(1)) {
        // Without its circle, the class's mark before its name all the
        // same.
        let row = std::mem::replace(&mut rows[at], Row::Space(0.0));
        rows[at] = match row {
            Row::Center(block) => Row::Spotted {
                block,
                left: false,
                room: 0.0,
                mark: Some(mark),
            },
            Row::Left(block) => Row::Spotted {
                block,
                left: true,
                room: 0.0,
                mark: Some(mark),
            },
            other => other,
        };
    }
    let children = if el.composite && !open {
        layout_group(&el.children, skin, family, false)?
    } else {
        Scene::empty()
    };
    let header_w = rows[..body].iter().map(Row::width).fold(0.0, f32::max);
    let header_h = rows[..body].iter().map(Row::height).sum::<f32>();
    let all_w = rows.iter().map(Row::width).fold(0.0, f32::max);
    let all_h = rows.iter().map(Row::height).sum::<f32>();
    let min_w = min_width(shape, skin);
    let divider = if !el.composite && body < rows.len() {
        RULE
    } else {
        0.0
    };
    // The room a component's icon takes at its right, kept at its left
    // as well where its name stands in the middle.
    let icon = if shape == Shape::Component && skin.component_style != ComponentStyle::Rectangle {
        (2.0 * (ICON_W + ICON_EDGE + ICON_AIR) - 2.0 * PAD_X).max(0.0)
    } else {
        0.0
    };
    let empty = !open && children.width == 0.0 && children.height == 0.0;
    // A box without a name (`cloud {`) has no band over what it holds;
    // one with a mark in its corner (a component's icon, the fold of an
    // artifact or a file) keeps the room that mark takes.
    let marked = matches!(shape, Shape::Component | Shape::Artifact | Shape::File);
    let bare = header_h == 0.0;
    let gap = if empty || (bare && !marked) {
        0.0
    } else {
        COMP_GAP
    };

    let (width, height, banner, gap) = if el.composite {
        match shape {
            Shape::Node => {
                let banner = DEPTH + COMP_PAD + header_h;
                let width = (header_w.max(children.width) + COMP_PAD * 2.0).max(min_w) + DEPTH;
                let height = banner + gap + children.height + COMP_PAD;
                (width, height, banner, gap)
            }
            Shape::Stack => {
                let banner = COMP_PAD + header_h;
                let width =
                    (header_w.max(children.width) + COMP_PAD * 2.0).max(min_w) + 2.0 * shapes::WING;
                let height = banner + gap + children.height + COMP_PAD;
                (width, height, banner, gap)
            }
            Shape::Package | Shape::Folder => {
                let banner = header_h + 8.0;
                let below = if empty || bare { COMP_PAD } else { gap };
                let width = (children.width + COMP_PAD * 2.0)
                    .max(header_w + PAD_X * 2.0 + SHOULDER)
                    .max(min_w);
                let height = banner + below + children.height + COMP_PAD;
                (width, height, banner, below)
            }
            // What it holds within its slanted sides.
            Shape::Hexagon => {
                let banner = COMP_PAD + header_h;
                let width =
                    (header_w.max(children.width) + COMP_PAD * 2.0).max(min_w) + 2.0 * HEX_INSET;
                let height = banner + gap + children.height + COMP_PAD;
                (width, height, banner, gap)
            }
            // What it holds clear of its point, and of a process's.
            Shape::Action | Shape::Process => {
                let banner = COMP_PAD + header_h;
                let width = (header_w.max(children.width) + COMP_PAD * 2.0).max(min_w)
                    + notches(shape) * shapes::NOTCH;
                let height = banner + gap + children.height + COMP_PAD;
                (width, height, banner, gap)
            }
            // What it holds between its round ends, its name over it.
            Shape::Queue => {
                let banner = COMP_PAD + header_h;
                let width =
                    (header_w.max(children.width) + COMP_PAD * 2.0 + 3.0 * shapes::BOW).max(min_w);
                let height = banner + gap + children.height + COMP_PAD;
                (width, height, banner, gap)
            }
            Shape::Database => {
                // Its name under the cap, whose lower arc lies two caps
                // down in the middle.
                let banner = CAP * 2.0 + PAD_Y + header_h;
                let width = (header_w.max(children.width) + COMP_PAD * 2.0).max(min_w);
                let height = banner + gap + children.height + COMP_PAD + CAP;
                (width, height, banner, gap)
            }
            _ => {
                let banner = COMP_PAD + header_h;
                // Its name clear of its icon, also where it holds
                // nothing (`component "A" { }`).
                let width = ((header_w + icon).max(children.width) + COMP_PAD * 2.0).max(min_w);
                let height = banner + gap + children.height + COMP_PAD;
                (width, height, banner, gap)
            }
        }
    } else {
        match shape {
            // Its figure is a row of its own ([`Item::figure`]).
            Shape::Actor => {
                let width = all_w.max(ACTOR_W).max(min_w);
                (width, all_h + 2.0, 0.0, 0.0)
            }
            // Its stereotypes over its figure, its name under it: the
            // figure is a row of its own.
            Shape::Robust(kind) => (all_w.max(shapes::figure_width(kind)), all_h + 2.0, 0.0, 0.0),
            // The circle alone: its name has the room beside it.
            Shape::Lollipop => (LOLLIPOP, LOLLIPOP, 0.0, 0.0),
            // A port's square, with room for its name beside it, but for
            // what the room beside the box takes ([`port_name`]).
            Shape::PortIn | Shape::PortOut => {
                let name =
                    (all_w + PORT / 2.0 + PORT_GAP - PORT_NAME_ROOM).clamp(0.0, PORT_NAME_CAP);
                (PORT + 2.0 * name, PORT, 0.0, 0.0)
            }
            // A point on a line, no box: the lines meet there.
            Shape::Point => (0.0, 0.0, 0.0, 0.0),
            Shape::Diamond => (DIAMOND, DIAMOND, 0.0, 0.0),
            Shape::UseCase => {
                let mut width = (all_w + PAD_X * 3.0).max(min_w.max(84.0));
                let mut height = (all_h + PAD_Y * 3.0).max(40.0);
                if width < height * 1.7 {
                    width = height * 1.7;
                }
                // Words of several lines stay inside the ellipse at their
                // corners too: it grows until they do.
                let reach = ((all_w / width).powi(2) + (all_h / height).powi(2)).sqrt();
                if reach > 1.0 {
                    width *= reach;
                    height *= reach;
                }
                (width, height, 0.0, 0.0)
            }
            Shape::Cloud | Shape::Hexagon => {
                let width = (all_w + PAD_X * 3.0).max(min_w.max(76.0));
                let height = (all_h + PAD_Y * 3.0).max(44.0);
                (width, height, 0.0, 0.0)
            }
            Shape::Database => {
                // Its words between the caps: under the upper one's lower
                // arc, over the lower one's.
                let width = (all_w + PAD_X * 2.0).max(min_w.max(70.0));
                let height = all_h + PAD_Y * 2.0 + CAP * 3.0;
                (width, height, 0.0, 0.0)
            }
            Shape::Node => {
                let width = (all_w + PAD_X * 2.0).max(min_w) + DEPTH;
                let height = (all_h + PAD_Y * 2.0).max(MIN_H) + DEPTH;
                (width, height, 0.0, 0.0)
            }
            Shape::Stack => {
                let width = (all_w + PAD_X * 2.0).max(min_w) + 2.0 * shapes::WING;
                let height = (all_h + PAD_Y * 2.0).max(MIN_H);
                (width, height, 0.0, 0.0)
            }
            // Its words under its corner.
            Shape::Frame => {
                let width = (all_w + PAD_X * 2.0).max(min_w);
                let height = (all_h + divider + PAD_Y * 2.0).max(MIN_H) + shapes::CORNER;
                (width, height, 0.0, 0.0)
            }
            Shape::Person => {
                let width = (all_w + PAD_X * 3.0).max(min_w.max(shapes::HEAD * 2.5));
                let height = (all_h + PAD_Y * 3.0).max(MIN_H) + shapes::head_room();
                (width, height, 0.0, 0.0)
            }
            Shape::Queue => {
                let width = (all_w + PAD_X * 2.0).max(min_w) + 3.0 * shapes::BOW;
                let height = (all_h + PAD_Y * 2.0).max(MIN_H);
                (width, height, 0.0, 0.0)
            }
            // Its words clear of its point, and of a process's.
            Shape::Action | Shape::Process => {
                let width = (all_w + PAD_X * 2.0).max(min_w) + notches(shape) * shapes::NOTCH;
                let height = (all_h + PAD_Y * 2.0).max(MIN_H);
                (width, height, 0.0, 0.0)
            }
            // Its words on the front box, the other behind it.
            Shape::Collections => {
                let width = (all_w + PAD_X * 2.0).max(min_w) + shapes::BEHIND;
                let height = (all_h + PAD_Y * 2.0).max(MIN_H) + shapes::BEHIND;
                (width, height, 0.0, 0.0)
            }
            Shape::Package | Shape::Folder => {
                let banner = header_h + 8.0;
                let under_w = rows[body..].iter().map(Row::width).fold(0.0, f32::max);
                let under_h = rows[body..].iter().map(Row::height).sum::<f32>();
                // A folder's empty tab as wide as PlantUML draws it, its
                // foot slanting out onto the body.
                let tab = match shape == Shape::Folder && header_w == 0.0 {
                    true => FOLDER_TAB - 2.0 * PAD_X + SLANT,
                    false => header_w,
                };
                let width = (tab + PAD_X * 2.0 + SHOULDER)
                    .max(under_w + PAD_X * 2.0)
                    .max(min_w);
                let height = banner + (under_h + PAD_Y * 2.0).max(20.0);
                (width, height, banner, 0.0)
            }
            Shape::Note => {
                let width = (all_w + NOTE_PAD * 2.0 + 6.0).max(24.0);
                let height = (all_h + NOTE_PAD * 2.0).max(20.0);
                (width, height, 0.0, 0.0)
            }
            _ => {
                let width = (all_w + icon + PAD_X * 2.0).max(min_w);
                let height = (all_h + divider + PAD_Y * 2.0).max(MIN_H);
                (width, height, 0.0, 0.0)
            }
        }
    };

    Ok(Measured {
        width,
        height,
        flat: is_flat(shape),
        children,
        item: Item {
            name: el.key.clone(),
            shape,
            business: el.business,
            figure,
            fill,
            gradient,
            border,
            rows,
            body,
            banner,
            gap,
            composite: el.composite,
            link: el.link.clone(),
            beside: direction == Direction::Down,
            name_before: false,
            hidden: el.hidden,
            spot,
            header,
            across: el.described && rules_across(el.shape),
            read,
            band_read,
            name_dx: 0.0,
            name_right: false,
        },
    })
}

/// Whether the rules among words in brackets reach across a box of
/// `shape`: not in a use case, a circle, a hexagon or a diamond, where the
/// words stand in its middle, their rules as wide as they are.
fn rules_across(shape: Shape) -> bool {
    !matches!(
        shape,
        Shape::UseCase | Shape::Lollipop | Shape::Hexagon | Shape::Diamond | Shape::Point
    )
}

/// Whether words in brackets stand at the left of a box of `shape`, as
/// PlantUML writes them in every box their rules cross (a cloud, a queue,
/// a person, an actor's words under its figure too) but a package, where
/// they stand in the middle under its tab.
fn words_left(shape: Shape) -> bool {
    rules_across(shape) && shape != Shape::Package
}

/// The room an opened container keeps around what it holds, as
/// [`measure_element`] sizes one around a layout of its own.
fn frame_of(item: &Item, skin: &Skin) -> graph::Frame {
    let header_w = item.rows[..item.body]
        .iter()
        .map(Row::width)
        .fold(0.0, f32::max);
    let min_w = min_width(item.shape, skin);
    let top = item.banner + item.gap;
    // A queue's round ends, the one at its right showing whole; the point
    // a process's left side takes in.
    let left = match item.shape {
        Shape::Queue => COMP_PAD + shapes::BOW,
        Shape::Process => COMP_PAD + shapes::NOTCH,
        Shape::Hexagon => COMP_PAD + HEX_INSET,
        Shape::Stack => COMP_PAD + shapes::WING,
        _ => COMP_PAD,
    };
    let (bottom, right, min_width) = match item.shape {
        Shape::Node => (
            COMP_PAD,
            COMP_PAD + DEPTH,
            (header_w + COMP_PAD * 2.0).max(min_w) + DEPTH,
        ),
        Shape::Stack => (
            COMP_PAD,
            COMP_PAD + shapes::WING,
            (header_w + COMP_PAD * 2.0).max(min_w) + 2.0 * shapes::WING,
        ),
        Shape::Package | Shape::Folder => (
            COMP_PAD,
            COMP_PAD,
            (header_w + PAD_X * 2.0 + SHOULDER).max(min_w),
        ),
        Shape::Database => (
            COMP_PAD + CAP,
            COMP_PAD,
            (header_w + COMP_PAD * 2.0).max(min_w),
        ),
        Shape::Queue => (
            COMP_PAD,
            COMP_PAD + 2.0 * shapes::BOW,
            (header_w + COMP_PAD * 2.0 + 3.0 * shapes::BOW).max(min_w),
        ),
        Shape::Action | Shape::Process => (
            COMP_PAD,
            COMP_PAD + shapes::NOTCH,
            (header_w + COMP_PAD * 2.0).max(min_w) + notches(item.shape) * shapes::NOTCH,
        ),
        Shape::Hexagon => (
            COMP_PAD,
            COMP_PAD + HEX_INSET,
            (header_w + COMP_PAD * 2.0).max(min_w) + 2.0 * HEX_INSET,
        ),
        _ => (COMP_PAD, COMP_PAD, (header_w + COMP_PAD * 2.0).max(min_w)),
    };
    // Lines from above pass beside the name: a package's tab, or the
    // middle of the band of the others.
    let name = match item.shape {
        Shape::Package | Shape::Folder => graph::Name {
            share: 0.0,
            offset: 0.0,
            width: (header_w + PAD_X * 2.0).max(28.0),
            height: item.banner,
        },
        _ => {
            let width = header_w + 8.0;
            graph::Name {
                share: 0.5,
                offset: -(right - COMP_PAD + width) / 2.0,
                width,
                height: item.banner,
            }
        }
    };
    graph::Frame {
        parent: None,
        top,
        bottom,
        left,
        right,
        min_width,
        name,
    }
}

fn min_width(shape: Shape, skin: &Skin) -> f32 {
    let class = matches!(
        shape,
        Shape::Class
            | Shape::Abstract
            | Shape::Interface
            | Shape::Enum
            | Shape::Entity
            | Shape::Annotation
            | Shape::Object
    );
    if class {
        MIN_W.max(skin.min_class)
    } else {
        MIN_W
    }
}

/// The rows of a box: what it is, its name, its members. `left` starts
/// the first two at the box's left edge instead of its middle.
/// `marks`: the grounds and the size the marks of visibility are drawn
/// on and at, where they are drawn; else the signs are written.
fn rows_of(
    el: &Element,
    look: &super::skin::Look,
    family: Family,
    left: bool,
    marks: Option<(&[Color], f32)>,
) -> Result<(Vec<Row>, usize), Declined> {
    let head = |block| {
        if left {
            Row::Left(block)
        } else {
            Row::Center(block)
        }
    };
    let mut rows = Vec::new();
    // What one line alone writes is tied to it: a stereotype, a member,
    // a heading, the words of a note. The name, which lines mention
    // again and again, is not.
    for stereotype in &el.stereotypes {
        let shown = format!("«{}»", stereotype.value);
        let block = text::block(&shown, look.stereo, family)
            .map_err(|err| Declined::at(stereotype.line, err))?;
        rows.push(head(block.written_on(stereotype.line)));
    }
    let name_font = if el.shape == Shape::Abstract {
        look.font.italic()
    } else {
        look.font
    };
    let mut name = if el.shape == Shape::Note || el.described {
        el.label.measure_written(name_font, family)?
    } else {
        el.label.measure(name_font, family)?
    };
    // Words in brackets (`node n [ … ]`): their rules in the border's
    // color, and at the box's left where the box has straight sides.
    if el.described {
        for line in &mut name.lines {
            if let Some((_, color)) = &mut line.rule {
                *color = look.border;
            }
        }
    }
    if !name.is_empty() {
        rows.push(match el.described && words_left(el.shape) {
            true => Row::Left(name),
            false => head(name),
        });
    }
    let body = rows.len();
    // Where a member has a sign, the fields or the methods stand beside
    // the column of the marks; where separators part the members, the
    // whole block of it does (between rules, headings and titled
    // separators), as PlantUML draws them.
    let breaks = |member: &Member| match member {
        Member::Rule(_) | Member::Heading(_) => true,
        Member::Text { text, .. } => mark::titled_rule(&text.value),
    };
    let parted = el.members.iter().any(breaks);
    let key = |block: usize, slot: super::Slot| (block, (!parted).then_some(slot));
    let mut block = 0;
    let mut signed_in = Vec::new();
    for member in &el.members {
        if breaks(member) {
            block += 1;
        } else if let Member::Text { text, slot, .. } = member
            && mark::split(text).is_some()
        {
            signed_in.push(key(block, *slot));
        }
    }
    let mut block = 0;
    for member in &el.members {
        if breaks(member) {
            block += 1;
        }
        // A separator itself stands where it would without marks.
        let signed = marks.filter(|_| match member {
            _ if breaks(member) => false,
            Member::Text { slot, .. } => signed_in.contains(&key(block, *slot)),
            _ => false,
        });
        match member {
            Member::Text {
                text,
                italic,
                underline,
                slot,
            } => {
                let split = signed.and_then(|_| mark::split(text));
                let written = split.as_ref().map_or(text, |(_, rest)| rest);
                let block = written.measure_written(look.member, family)?;
                let block = restyle(block, look.member, family, *italic, *underline);
                let block = ruled(block, look.border);
                if block.is_empty() {
                    continue;
                }
                rows.push(match signed {
                    Some((grounds, size)) => {
                        let method = *slot == super::Slot::Method;
                        let mark =
                            split.map(|(sign, _)| mark::Mark::new(sign, method, grounds, size));
                        Row::Marked {
                            block,
                            mark,
                            room: size + 4.0,
                        }
                    }
                    None => Row::Left(block),
                });
            }
            Member::Rule(dash) => rows.push(Row::Rule(*dash)),
            // `== Title ==`: the title amid a double rule across the box,
            // as PlantUML draws it.
            Member::Heading(text) => {
                let titled = crate::common::Text {
                    value: format!("== {} ==", text.value),
                    ..text.clone()
                };
                let block = ruled(titled.measure_written(look.member, family)?, look.border);
                if !block.is_empty() {
                    rows.push(Row::Left(block));
                }
            }
        }
    }
    Ok((rows, body))
}

/// The rules among a box's members (`-- Title --`) in the color of its
/// border, as the rules between them are, and none thicker than they
/// are, as PlantUML draws them.
fn ruled(mut block: Block, border: Color) -> Block {
    for line in &mut block.lines {
        if let Some((rule, color)) = &mut line.rule {
            *color = border;
            if *rule == crate::text::Rule::Strong {
                *rule = crate::text::Rule::Single;
            }
        }
    }
    block
}

/// The rows of data among the boxes (`json name { … }`), as PlantUML
/// draws it: its name over its value, drawn nested as a table by the
/// engine's JSON drawer in the box's look, as a state diagram's data is.
/// A value it cannot draw declines on its line.
fn data_rows(
    el: &Element,
    data: &str,
    look: &super::skin::Look,
    (fill, border): (Paint, Color),
    (monochrome, family): (bool, Family),
) -> Result<(Vec<Row>, usize), Declined> {
    let name = el.label.measure_written(look.font, family)?;
    // In gray as the box is, where the diagram is: the table's drawer
    // takes its colors as they are written.
    let gray = |color: Color| if monochrome { color.gray() } else { color };
    let mut lines = vec![
        "skinparam jsonLayout nested".to_owned(),
        "<style>".to_owned(),
        "jsonDiagram {".to_owned(),
        "  node {".to_owned(),
        format!("    LineColor {}", gray(border)),
        format!("    FontColor {}", gray(look.member.color)),
    ];
    if let Some(fill) = fill {
        lines.push(format!("    BackGroundColor {}", gray(fill)));
    }
    lines.extend(["  }".to_owned(), "}".to_owned(), "</style>".to_owned()]);
    lines.extend(data.lines().map(str::to_owned));
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let table = crate::embedded::picture_or_why("json", &lines).map_err(|why| {
        Declined::at(
            el.line,
            format!("the data of `{}` is not drawn: {why}", el.key),
        )
    })?;
    let table = text::picture_block(table, look.member, family);
    Ok((vec![Row::Center(name), Row::Center(table)], 1))
}

/// `block` in italics or underlined; the line that writes it stays its
/// line.
fn restyle(block: Block, font: Font, family: Family, italic: bool, underline: bool) -> Block {
    if block.is_empty() || (!italic && !underline) {
        return block;
    }
    let written = block.written;
    let lines = block
        .lines
        .into_iter()
        .map(|line| {
            line.runs
                .into_iter()
                .map(|run| {
                    let mut style = run.style;
                    if italic {
                        style.italic = true;
                    }
                    if underline {
                        style.underline = true;
                    }
                    (run.text, style)
                })
                .collect::<Vec<(String, Style)>>()
        })
        .collect();
    Block {
        written,
        ..text::styled(lines, font, family)
    }
}

/// An element's fill, the gradient it runs as where it is one (its plain
/// fill is then the gradient's first color), and its border.
fn paints(
    el: &Element,
    look: &super::skin::Look,
) -> Result<(Paint, Option<color::Gradient>, Stroke), Declined> {
    let (fill, gradient) = match &el.fill {
        Some(value) => fill_of(value, el.line)?,
        None => (look.fill, look.gradient),
    };
    let border = match &el.line_color {
        Some(value) => border_of(value, el.line)?,
        None => look.border,
    };
    let mut stroke = Stroke::new(border, el.thickness.unwrap_or(look.thickness));
    stroke.dash = el.border_dash;
    Ok((fill, gradient, stroke))
}

/// The fill of a class's name band (`#header:blue/red`), as PlantUML
/// paints it: an object is refused, and every other box takes none;
/// `header:none` paints none.
fn header_of(el: &Element) -> Result<Option<(Paint, Option<color::Gradient>)>, Declined> {
    let Some(value) = &el.header else {
        return Ok(None);
    };
    match el.shape {
        Shape::Class
        | Shape::Abstract
        | Shape::Interface
        | Shape::Enum
        | Shape::Entity
        | Shape::Annotation
            if !el.composite =>
        {
            let (fill, gradient) = fill_of(value, el.line)?;
            Ok((fill.is_some() || gradient.is_some()).then_some((fill, gradient)))
        }
        Shape::Object => Err(Declined::refused(
            el.line,
            "PlantUML draws no `header:` on an object",
        )),
        _ => Ok(None),
    }
}

/// A fill written on `line`, and the gradient it runs as where it is one
/// (`#red-green`): its plain fill is then the gradient's first color.
fn fill_of(value: &str, line: usize) -> Result<(Paint, Option<color::Gradient>), Declined> {
    color::parse_fill(value).map_err(|err| Declined::at(line, err))
}

/// A border's color written on `line`.
fn border_of(value: &str, line: usize) -> Result<Color, Declined> {
    color::parse(value)
        .map_err(|err| Declined::at(line, err))?
        .ok_or_else(|| Declined::at(line, "a border must not be transparent"))
}

/// The colors `note` was given itself, over its skin's `look`; none
/// where it was given none.
fn note_colors(
    note: &super::Note,
    look: &super::skin::Look,
) -> Result<Option<graph::open::NoteColors>, Declined> {
    if note.fill.is_none() && note.line_color.is_none() {
        return Ok(None);
    }
    let (fill, gradient) = match &note.fill {
        Some(value) => fill_of(value, note.line)?,
        None => (look.fill, look.gradient),
    };
    let border = match &note.line_color {
        Some(value) => border_of(value, note.line)?,
        None => look.border,
    };
    Ok(Some(graph::open::NoteColors {
        fill,
        gradient,
        border,
    }))
}

/// `font` moved towards black or white, whichever reads better on all of
/// `grounds` (a gradient's two ends, where the words may lie on either),
/// until it reads on each: words on a fill the writer chose.
fn legible_on(font: &mut Font, grounds: &[Color]) {
    let worst = |color: Color| {
        grounds
            .iter()
            .map(|ground| color.contrast(*ground))
            .fold(f32::INFINITY, f32::min)
    };
    let far = if worst(Color::WHITE) > worst(Color::BLACK) {
        Color::WHITE
    } else {
        Color::BLACK
    };
    for ground in grounds {
        font.color = font.color.legible_on(*ground, far, 4.5);
    }
    // A step for one end may leave another short: then all the way.
    if grounds
        .iter()
        .any(|ground| font.color.contrast(*ground) < 4.5)
    {
        font.color = far;
    }
}

/// A line's label and multiplicities, each the words its line alone
/// writes: tied to it, so a `"1"` of one line is not taken for another's.
fn link_blocks(link: &Link, skin: &Skin, family: Family) -> Result<Labeled, Declined> {
    // A hidden line says nothing: no label keeps room beside it. Its
    // label takes a color of its own (`text:red`), its multiplicities
    // not, as PlantUML draws them.
    let plain = skin.arrow_font;
    let mut font = plain;
    if let Some(value) = &link.style.text {
        font.color = match color::parse(value).map_err(|err| Declined::at(link.line, err))? {
            Some(color) => color,
            None => {
                return Err(Declined::at(
                    link.line,
                    "a line's words must not be transparent",
                ));
            }
        };
    }
    let block = |text: &Option<crate::common::Text>, font| match text {
        Some(text) if !link.hidden => text.measure_written(font, family),
        _ => Ok(Block::empty()),
    };
    let words = block(&link.label, font)?;
    let (label, note) = match &link.note {
        Some(note) if !link.hidden => {
            let (room, drawn) = link_note::measure(note, words, skin, family)?;
            (room, Some(drawn))
        }
        _ => (words, None),
    };
    Ok(Labeled {
        label,
        from_card: block(&link.from_card, plain)?,
        to_card: block(&link.to_card, plain)?,
        note,
        qualifiers: [
            block(&link.qualifiers[0], skin.class_box.member)?,
            block(&link.qualifiers[1], skin.class_box.member)?,
        ],
    })
}

fn arrow_stroke(skin: &Skin, edge: &Link) -> Result<Stroke, Declined> {
    let color = match &edge.color {
        Some(value) => match color::parse(value).map_err(|err| Declined::at(edge.line, err))? {
            Some(color) => color,
            None => {
                return Err(Declined::at(
                    edge.line,
                    "an arrow color must not be transparent",
                ));
            }
        },
        None => skin.arrow.color,
    };
    // Bold two pixels wide, before a width of its own and the skin's;
    // `[thickness=4]` that wide, as PlantUML draws them.
    let width = match edge.style.thickness {
        _ if edge.bold => 2.0,
        Some(width) => width,
        None => skin.arrow.width,
    };
    let mut stroke = Stroke::new(color, width);
    stroke.dash = match edge.dash {
        Dash::Dashed => Some((7.0, 7.0)),
        Dash::Dotted => Some((1.0, 3.0)),
        Dash::Solid => skin.arrow.dash,
    };
    Ok(stroke)
}

struct Draft {
    target: usize,
    /// The row of its element's member it is about, where it is about one,
    /// among the members' rows.
    row: Option<usize>,
    side: Side,
    w: f32,
    h: f32,
    text: Block,
    line: usize,
    colors: Option<graph::open::NoteColors>,
}

fn note_size(text: &Block) -> (f32, f32) {
    (
        (text.width + NOTE_PAD * 2.0 + 4.0).max(18.0),
        (text.height + NOTE_PAD * 2.0).max(18.0),
    )
}

/// Where a note's dashed line to its member leaves it: the middle of the
/// side that faces its element.
fn note_side(x: f32, y: f32, w: f32, h: f32, side: Side) -> (f32, f32) {
    match side {
        Side::Right => (x, y + h / 2.0),
        Side::Left => (x + w, y + h / 2.0),
        Side::Top => (x + w / 2.0, y + h),
        Side::Bottom => (x + w / 2.0, y),
    }
}

/// Where the dashed line of a note on `side` ends at the member in `row`
/// of `node`: beside the end of its words, or of their start for a note
/// on the left; at their middle from above or below.
fn member_end(node: &Placed, member: usize, side: Side) -> Option<(f32, f32)> {
    let (area, place) = text_area(node);
    let rows = &node.item.rows;
    let row = node.item.body + member;
    let words = rows.get(row)?;
    let pad_y = if node.item.shape == Shape::Note {
        NOTE_PAD
    } else {
        PAD_Y
    };
    let extra = if node.item.body < rows.len() {
        RULE
    } else {
        0.0
    };
    let content = rows.iter().map(Row::height).sum::<f32>() + extra;
    let mut y = match place {
        Place::Top => area.y + pad_y,
        Place::Center => area.y + (area.h - content) / 2.0,
    };
    y += rows[..row].iter().map(Row::height).sum::<f32>();
    if row >= node.item.body {
        y += extra;
    }
    let y = y + words.height() / 2.0;
    let (start, end) = (area.x + PAD_X, area.x + PAD_X + words.width());
    Some(match side {
        Side::Right => (end + 2.0, y),
        Side::Left => (start - 2.0, y),
        Side::Top | Side::Bottom => ((start + end) / 2.0, y),
    })
}

/// `rows` are the placed elements, for a note on a member to find its row.
/// `top`: how high the notes beside a box may reach, the top of its
/// highest box where a container's head lies above it.
/// `around` are the lines of the whole layout, which the notes keep off.
fn place_notes(
    drafts: &mut [Draft],
    (rects, top): (&[Rect], f32),
    rows: &[&Placed],
    edges: &[PlacedEdge],
    around: &crate::graph::open::Around,
) -> Vec<PlacedNote> {
    let mut groups: Vec<(usize, Side, Vec<usize>)> = Vec::new();
    for (index, note) in drafts.iter().enumerate() {
        if let Some(group) = groups
            .iter_mut()
            .find(|group| group.0 == note.target && group.1 == note.side)
        {
            group.2.push(index);
        } else {
            groups.push((note.target, note.side, vec![index]));
        }
    }
    // The lines of the whole layout as drawn, their corners curved.
    let drawn: Vec<Vec<(f32, f32)>> = around
        .lines
        .iter()
        .map(|line| crate::curve::flatten(line, crate::curve::RADIUS))
        .collect();
    let mut placed = Vec::with_capacity(drafts.len());
    for (target, side, indices) in groups {
        let Some(rect) = rects.get(target) else {
            continue;
        };
        let sizes: Vec<(f32, f32)> = indices
            .iter()
            .map(|&i| (drafts[i].w, drafts[i].h))
            .collect();
        let spots = crate::sheet::beside(*rect, side, &sizes, top);
        for (nth, (index, (x, y))) in indices.into_iter().zip(spots).enumerate() {
            let note = &mut drafts[index];
            // A note on a member leads to its row with a dashed line.
            let tether = note
                .row
                .and_then(|row| member_end(rows.get(target)?, row, side))
                .map(|end| (note_side(x, y, note.w, note.h, side), end));
            placed.push(PlacedNote {
                x,
                y,
                w: note.w,
                h: note.h,
                target,
                side,
                nth,
                text: std::mem::replace(&mut note.text, Block::empty()),
                tether,
                on: None,
                line: note.line,
                colors: note.colors,
            });
            nudge(placed.last_mut().expect("just pushed"), side, edges);
            // Off the lines as drawn and the boxes, along its side.
            let (last, before) = placed.split_last_mut().expect("just pushed");
            let sheet = Rect {
                x: last.x,
                y: last.y,
                w: last.w,
                h: last.h,
            };
            let clear = |at: Rect| {
                let near = Rect {
                    x: at.x - LINE_CLEAR,
                    y: at.y - LINE_CLEAR,
                    w: at.w + 2.0 * LINE_CLEAR,
                    h: at.h + 2.0 * LINE_CLEAR,
                };
                !drawn.iter().any(|line| {
                    line.windows(2)
                        .any(|w| crate::sheet::crosses(w[0], w[1], near))
                }) && !rects
                    .iter()
                    .chain(around.boxes)
                    .any(|r| crate::sheet::overlap(*r, at))
                    && !around.labels.iter().any(|r| crate::sheet::overlap(*r, at))
                    && !before.iter().any(|other| {
                        // As far apart as the notes of one side stand.
                        let other = Rect {
                            x: other.x - crate::sheet::APART,
                            y: other.y - crate::sheet::APART,
                            w: other.w + 2.0 * crate::sheet::APART,
                            h: other.h + 2.0 * crate::sheet::APART,
                        };
                        crate::sheet::overlap(other, at)
                    })
            };
            // Inside the frame it stands in where it can be, else past it.
            let inside = crate::sheet::shifted(sheet, side, |at| clear(at) && around.holds(at));
            let moved = match clear(inside) && around.holds(inside) {
                true => inside,
                false => crate::sheet::shifted(sheet, side, clear),
            };
            (last.x, last.y) = (moved.x, moved.y);
            // A note on a member leads to its row from where it stands now.
            if let Some((from, _)) = &mut last.tether {
                *from = note_side(last.x, last.y, last.w, last.h, side);
            }
        }
    }
    placed
}

/// How far a note keeps off a line along its edge.
const LINE_CLEAR: f32 = 3.0;

/// Steps a note off an edge label, away from its element.
fn nudge(note: &mut PlacedNote, side: Side, edges: &[PlacedEdge]) {
    for _ in 0..4 {
        let text = (
            note.x + NOTE_PAD,
            note.y + NOTE_PAD,
            note.text.width,
            note.text.height,
        );
        let hit = edges
            .iter()
            .any(|edge| has_room(&edge.label) && overlap(text, label_box(edge)));
        if !hit {
            break;
        }
        match side {
            Side::Left => note.x -= 8.0,
            Side::Right => note.x += 8.0,
            Side::Top => note.y -= 8.0,
            Side::Bottom => note.y += 8.0,
        }
    }
}

fn overlap(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
    let (x, y, w, h) = a;
    let (ox, oy, ow, oh) = b;
    x < ox + ow && ox < x + w && y < oy + oh && oy < y + h
}

fn label_box(edge: &PlacedEdge) -> (f32, f32, f32, f32) {
    (
        edge.label_at.0,
        edge.label_at.1,
        edge.label.width,
        edge.label.height,
    )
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
    for (((path, slot, crossing), blocks), linked) in found.into_iter().zip(labels).zip(routed) {
        let Some(linked) = linked else {
            return Err(Declined::at(
                crossing.arrow.line,
                "no way was found for this line between the elements",
            ));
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
        *edge = PlacedEdge {
            points: linked.points,
            label: blocks.label,
            label_at: linked.label_at,
            look: Look {
                note: blocks.note,
                qualifiers: blocks.qualifiers,
                ..Look::of(
                    &crossing.arrow,
                    blocks.from_card,
                    blocks.to_card,
                    arrow_stroke(skin, &crossing.arrow)?,
                )
            },
        };
    }
    Ok(())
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

fn paint(canvas: &mut Canvas, skin: &Skin, scene: &Scene, names: &Names) {
    paint_shapes(canvas, skin, scene, (&mut Vec::new(), names));
    paint_edges(canvas, scene, skin.curve, (&mut Vec::new(), names));
    let ways = Ways::of(scene);
    paint_notes(canvas, skin, scene, (&mut Vec::new(), names), &ways);
    paint_labels(canvas, scene, &containers(scene), (&mut Vec::new(), names));
    paint_heads(canvas, skin, scene, (&mut Vec::new(), names));
}

/// Each element in its part (docs/adr/0029): its shape and its words;
/// `path` is where `scene` is in the tree.
fn paint_shapes(
    canvas: &mut Canvas,
    skin: &Skin,
    scene: &Scene,
    (path, names): (&mut Vec<usize>, &Names),
) {
    for (index, node) in scene.nodes.iter().enumerate() {
        path.push(index);
        // An association class's point is drawn as nothing: the lines
        // that meet there are.
        if !node.item.hidden && node.item.shape != Shape::Point {
            canvas.part(&names.node(path), |canvas| {
                paint_shape(canvas, skin, node);
            });
        }
        if node.item.composite {
            paint_shapes(canvas, skin, &node.children, (path, names));
        }
        path.pop();
    }
}

fn paint_shape(canvas: &mut Canvas, skin: &Skin, node: &Placed) {
    canvas.named(&node.item.name, |canvas| {
        canvas.linked(
            node.item.link.as_ref(),
            &[Layer::Frames, Layer::Front],
            |canvas| paint_box(canvas, skin, node),
        );
    });
}

/// An element's shape and its words.
fn paint_box(canvas: &mut Canvas, skin: &Skin, node: &Placed) {
    let rect = node.rect;
    let round = skin.round.min(rect.w / 2.0).min(rect.h / 2.0).max(0.0);
    let stroke = Some(node.item.border);
    // The gradient fills the shape alone, over its box as a whole, so a
    // shape of several parts (a node's faces) is filled as one; its
    // words and its border keep their colors.
    let span = (rect.x, rect.y, rect.w, rect.h);
    // Where its words were made to read on its gradient
    // ([`measure_element`]), a look leaves it.
    let read = node.item.read;
    canvas.gradient_read_over(node.item.gradient, span, read, |canvas| {
        match node.item.shape {
            Shape::UseCase => {
                canvas.ellipse(
                    Layer::Frames,
                    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0),
                    (rect.w / 2.0, rect.h / 2.0),
                    node.item.fill,
                    stroke,
                );
                if node.item.business {
                    shapes::end_stroke(canvas, rect, node.item.border);
                }
            }
            Shape::Actor => {
                let figure = actor_figure(node);
                paint_actor(canvas, figure, node.item.fill, node.item.border);
                if node.item.business {
                    let (head, r) = actor_head(figure);
                    shapes::head_stroke(canvas, head, r, node.item.border);
                }
            }
            Shape::Robust(kind) => {
                let top = figure_top(node);
                shapes::paint_figure(canvas, kind, rect, top, node.item.fill, node.item.border);
            }
            Shape::Lollipop => paint_lollipop(canvas, rect, node.item.fill, node.item.border),
            // Its square, on the border its lines meet ([`ports`]).
            Shape::PortIn | Shape::PortOut => canvas.rect(
                Layer::Frames,
                (rect.x, rect.y, rect.w, rect.h),
                0.0,
                node.item.fill,
                stroke,
            ),
            Shape::Point => {}
            Shape::Node => paint_node(canvas, rect, node.item.fill, node.item.border),
            Shape::Database => paint_cylinder(canvas, rect, node.item.fill, node.item.border),
            Shape::Storage => shapes::paint_storage(canvas, rect, node.item.fill, stroke),
            Shape::Cloud => {
                canvas.path(
                    Layer::Frames,
                    &cloud_path(rect),
                    (rect.x, rect.y, rect.x + rect.w, rect.y + rect.h),
                    node.item.fill,
                    stroke,
                );
            }
            Shape::Hexagon => {
                canvas.polygon(Layer::Frames, &hexagon(rect), node.item.fill, stroke);
            }
            Shape::Action => {
                canvas.polygon(Layer::Frames, &shapes::action(rect), node.item.fill, stroke);
            }
            Shape::Process => {
                canvas.polygon(
                    Layer::Frames,
                    &shapes::process(rect),
                    node.item.fill,
                    stroke,
                );
            }
            Shape::Collections => {
                shapes::paint_collections(canvas, rect, round, node.item.fill, node.item.border)
            }
            // Words alone.
            Shape::Label => {}
            Shape::Diamond => {
                canvas.polygon(Layer::Frames, &diamond(rect), node.item.fill, stroke);
            }
            Shape::Package | Shape::Folder => {
                paint_tab(
                    canvas,
                    rect,
                    node.item.banner,
                    header_width(node),
                    round,
                    node.item.fill,
                    node.item.border,
                );
            }
            Shape::Stack => {
                shapes::paint_stack(canvas, rect, round, node.item.fill, node.item.border)
            }
            Shape::Person => shapes::paint_person(canvas, rect, node.item.fill, node.item.border),
            Shape::Queue => shapes::paint_queue(canvas, rect, node.item.fill, node.item.border),
            Shape::Note | Shape::Artifact | Shape::File => {
                dog_ear(canvas, rect, node.item.fill, node.item.border);
            }
            Shape::Class
            | Shape::Abstract
            | Shape::Interface
            | Shape::Enum
            | Shape::Entity
            | Shape::Annotation
            | Shape::Object
            | Shape::Component
            | Shape::Rectangle
            | Shape::Frame
            | Shape::Agent
            | Shape::Card => {
                canvas.rect(
                    Layer::Frames,
                    (rect.x, rect.y, rect.w, rect.h),
                    round,
                    node.item.fill,
                    stroke,
                );
            }
        }
        // A UML 2 component's mark, in its box's fill and gradient.
        if node.item.shape == Shape::Component && skin.component_style == ComponentStyle::Uml2 {
            component_icon(canvas, rect, node.item.fill, node.item.border);
        }
    });
    // The name band in its own fill, within the border, which keeps its
    // place, as PlantUML paints it.
    if let Some((fill, gradient)) = node.item.header {
        // A sketched border wanders: the band keeps off it.
        let half = node.item.border.width / 2.0;
        let inset = if canvas.sketched() {
            half.max(3.0)
        } else {
            half
        };
        let band = (
            rect.x + inset,
            rect.y + inset,
            (rect.w - 2.0 * inset).max(0.0),
            (band_bottom(node) - rect.y - inset).max(0.0),
        );
        let round = (round - inset).max(0.0);
        canvas.gradient_read_over(gradient, band, node.item.band_read, |canvas| {
            let lower = (band.3 - round).max(0.0);
            canvas.rect(Layer::Frames, band, round, fill, None);
            if round > 0.0 && band.3 > round {
                canvas.rect(
                    Layer::Frames,
                    (band.0, band.1 + lower, band.2, round),
                    0.0,
                    fill,
                    None,
                );
            }
        });
    }
    // A frame holding nothing has its corner all the same, empty.
    if node.item.shape == Shape::Frame && !node.item.composite {
        shapes::frame_corner(canvas, rect, node.item.border);
    }
    if node.item.shape == Shape::Component {
        match skin.component_style {
            // Drawn with its box ([`component_icon`]).
            ComponentStyle::Uml2 => {}
            // The marks are filled as the box is, where it is.
            ComponentStyle::Uml1 => canvas.gradient_over(node.item.gradient, span, |canvas| {
                uml1_marks(canvas, rect, node.item.fill, node.item.border)
            }),
            ComponentStyle::Rectangle => {}
        }
    }
    paint_rows(canvas, node);
}

/// Where a box's name band ends: at the rule under it, as [`paint_rows`]
/// draws it, or at the box's foot where it has no members.
fn band_bottom(node: &Placed) -> f32 {
    let rows = &node.item.rows;
    if node.item.body >= rows.len() {
        return node.rect.y + node.rect.h;
    }
    let (area, place) = text_area(node);
    let content = rows.iter().map(Row::height).sum::<f32>() + RULE;
    let top = match place {
        Place::Top => area.y + PAD_Y,
        Place::Center => area.y + (area.h - content) / 2.0,
    };
    top + rows[..node.item.body].iter().map(Row::height).sum::<f32>() + RULE / 2.0
}

/// The outline of `shape` in `rect`, as a box of a structure diagram is
/// drawn, without its words: what a network diagram's servers take. A
/// package's tab is half its width.
pub(crate) fn paint_outline(
    canvas: &mut Canvas,
    shape: Shape,
    rect: Rect,
    round: f32,
    fill: Paint,
    stroke: Stroke,
) {
    let round = round.min(rect.w / 2.0).min(rect.h / 2.0).max(0.0);
    match shape {
        Shape::UseCase => canvas.ellipse(
            Layer::Frames,
            (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0),
            (rect.w / 2.0, rect.h / 2.0),
            fill,
            Some(stroke),
        ),
        Shape::Actor => paint_actor(canvas, rect, fill, stroke),
        Shape::Lollipop => paint_lollipop(canvas, rect, fill, stroke),
        Shape::Node => paint_node(canvas, rect, fill, stroke),
        Shape::Database => paint_cylinder(canvas, rect, fill, stroke),
        Shape::Storage => shapes::paint_storage(canvas, rect, fill, Some(stroke)),
        Shape::Cloud => canvas.path(
            Layer::Frames,
            &cloud_path(rect),
            (rect.x, rect.y, rect.x + rect.w, rect.y + rect.h),
            fill,
            Some(stroke),
        ),
        Shape::Hexagon => canvas.polygon(Layer::Frames, &hexagon(rect), fill, Some(stroke)),
        Shape::Action => canvas.polygon(Layer::Frames, &shapes::action(rect), fill, Some(stroke)),
        Shape::Process => canvas.polygon(Layer::Frames, &shapes::process(rect), fill, Some(stroke)),
        Shape::Collections => shapes::paint_collections(canvas, rect, round, fill, stroke),
        Shape::Label => {}
        Shape::Diamond => canvas.polygon(Layer::Frames, &diamond(rect), fill, Some(stroke)),
        Shape::Package | Shape::Folder => {
            paint_tab(canvas, rect, 0.0, rect.w / 2.0, round, fill, stroke);
        }
        Shape::Stack => shapes::paint_stack(canvas, rect, round, fill, stroke),
        Shape::Person => shapes::paint_person(canvas, rect, fill, stroke),
        Shape::Queue => shapes::paint_queue(canvas, rect, fill, stroke),
        Shape::Note | Shape::Artifact | Shape::File => dog_ear(canvas, rect, fill, stroke),
        _ => {
            canvas.rect(
                Layer::Frames,
                (rect.x, rect.y, rect.w, rect.h),
                round,
                fill,
                Some(stroke),
            );
            if shape == Shape::Component {
                component_icon(canvas, rect, fill, stroke);
            }
        }
    }
}

/// Where the words of `shape` stand in `rect`: below an actor's figure,
/// in a person's body, between a cylinder's caps, between a stack's
/// wings.
pub(crate) fn words_area(shape: Shape, rect: Rect) -> Rect {
    match shape {
        Shape::Actor => Rect {
            y: rect.y + ACTOR_FIGURE,
            h: (rect.h - ACTOR_FIGURE).max(1.0),
            ..rect
        },
        Shape::Lollipop => Rect {
            y: rect.y + LOLLIPOP + LOLLIPOP_GAP,
            h: (rect.h - LOLLIPOP - LOLLIPOP_GAP).max(1.0),
            ..rect
        },
        Shape::Person => shapes::body_of(rect),
        Shape::Queue => shapes::queue_area(rect),
        Shape::Action | Shape::Process => shapes::arrow_area(rect, shape == Shape::Process),
        Shape::Collections => shapes::front_of(rect),
        Shape::Stack => shapes::stack_body(rect),
        // Clear of its mark in its top right corner.
        Shape::Component => Rect {
            w: (rect.w - 2.0 * (ICON_W + ICON_EDGE)).max(1.0),
            x: rect.x + ICON_W + ICON_EDGE,
            ..rect
        },
        Shape::Database => {
            let ry = CAP.min(rect.h * 0.22).max(1.0);
            Rect {
                y: rect.y + 2.0 * ry,
                h: (rect.h - 3.0 * ry).max(1.0),
                ..rect
            }
        }
        _ => rect,
    }
}

/// How far the rules among words in brackets reach across `area` of a
/// box of `shape`: to its edges, in a cloud to where its scallops dip,
/// so none cuts a bump.
fn rule_span(shape: Shape, area: Rect) -> (f32, f32) {
    let inset = match shape {
        Shape::Cloud => CLOUD_DIP,
        _ => 0.0,
    };
    (area.x + inset, area.x + area.w - inset)
}

/// The height of an actor's stick figure above its words.
pub(crate) const ACTOR_FIGURE: f32 = 46.0;
/// How far an actor's arms reach across, the widest of its figure.
const ACTOR_ARMS: f32 = 22.0;

/// An actor's head in `rect`: its middle and its radius.
fn actor_head(rect: Rect) -> ((f32, f32), f32) {
    let r = 7.0;
    ((rect.x + rect.w / 2.0, rect.y + r + 1.0), r)
}

/// Where a figure's band starts in `node`: under its stereotypes, as its
/// rows are drawn ([`paint_rows`]); at its top where it has none.
fn figure_top(node: &Placed) -> f32 {
    let Some(at) = node.item.figure else {
        return node.rect.y;
    };
    let (area, place) = text_area(node);
    let rows = &node.item.rows;
    let content = rows.iter().map(Row::height).sum::<f32>();
    let top = match place {
        Place::Top => area.y + PAD_Y,
        Place::Center => area.y + (area.h - content) / 2.0,
    };
    top + rows[..at].iter().map(Row::height).sum::<f32>()
}

/// An actor's figure in `node`: its band, between its stereotypes and
/// its name.
fn actor_figure(node: &Placed) -> Rect {
    Rect {
        y: figure_top(node),
        h: ACTOR_H.min(node.rect.h),
        ..node.rect
    }
}

fn paint_actor(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Stroke) {
    let ((cx, head_y), head_r) = actor_head(rect);
    canvas.ellipse(
        Layer::Frames,
        (cx, head_y),
        (head_r, head_r),
        fill,
        Some(stroke),
    );
    let neck = head_y + head_r;
    let hip = neck + 16.0;
    canvas.line(Layer::Frames, (cx, neck), (cx, hip), stroke);
    canvas.line(
        Layer::Frames,
        (cx - ACTOR_ARMS / 2.0, neck + 6.0),
        (cx + ACTOR_ARMS / 2.0, neck + 6.0),
        stroke,
    );
    canvas.line(Layer::Frames, (cx, hip), (cx - 10.0, hip + 14.0), stroke);
    canvas.line(Layer::Frames, (cx, hip), (cx + 10.0, hip + 14.0), stroke);
}

/// The corners of a diamond in `rect`, from its top round.
fn diamond(rect: Rect) -> [(f32, f32); 4] {
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    [
        (cx, rect.y),
        (rect.x + rect.w, cy),
        (cx, rect.y + rect.h),
        (rect.x, cy),
    ]
}

/// A lollipop's circle at the top of `rect`, its name under it.
fn paint_lollipop(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Stroke) {
    let r = rect.w.min(rect.h) / 2.0;
    canvas.ellipse(
        Layer::Frames,
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0),
        (r, r),
        fill,
        Some(stroke),
    );
}

/// Where a port's name stands: over its square on the top border, under
/// it on the bottom one, left of the square, so the line that meets the
/// square and its head pass it.
fn port_name(node: &Placed) -> Rect {
    let rect = node.rect;
    let w = header_width(node);
    let h: f32 = node.item.rows.iter().map(Row::height).sum();
    Rect {
        x: match node.item.name_right {
            true => rect.x + rect.w + PORT_GAP,
            false => rect.x - PORT_GAP - w,
        },
        y: match node.item.shape {
            Shape::PortOut => rect.y + rect.h + PORT_GAP,
            _ => rect.y - PORT_GAP - h,
        },
        w,
        h,
    }
}

/// Sets each port on the border of the box that holds it, the top one or
/// the bottom one, as PlantUML draws it: the layout laid it as a small
/// box inside, in the box's first rank or its last; the ends of its lines
/// run on to its square. One outside a box, or in a diagram left to
/// right, is left to PlantUML.
fn ports(group: &Group, scene: &mut Scene) -> Result<(), Declined> {
    let mut moved = Vec::new();
    if let Some(node) = group
        .nodes
        .iter()
        .find(|node| matches!(node.shape, Shape::PortIn | Shape::PortOut))
    {
        return Err(Declined::at(
            node.line,
            "a port outside a component is not supported yet",
        ));
    }
    set_ports(group, scene, &mut moved)?;
    if moved.is_empty() {
        return Ok(());
    }
    if group.direction == super::Direction::Right {
        return Err(Declined::at(
            moved[0].line,
            "a port in a diagram left to right is not supported yet",
        ));
    }
    if let Some(line) = note_on_port(group) {
        return Err(Declined::at(line, "a note on a port is not supported yet"));
    }
    if let Some(line) = loop_on_port(group) {
        return Err(Declined::at(
            line,
            "a line from a port to itself is not supported yet",
        ));
    }
    let mut wrong = None;
    every_wire(scene, &mut |points| {
        for port in &moved {
            for at_start in [true, false] {
                if let Err(why) = onto_port(points, port, at_start) {
                    wrong.get_or_insert((port.line, why));
                }
            }
        }
    });
    if let Some((line, why)) = wrong {
        return Err(Declined::at(line, format!("{why} is not supported yet")));
    }
    // The names of the ports on the side their lines from outside do not
    // come from; those of the boxes with ports on their top off the lines
    // that cross their bands.
    let mut wires = Vec::new();
    every_wire(scene, &mut |points| wires.push(points.clone()));
    let mut taken = Vec::new();
    obstacles(scene, &mut taken);
    let squares: Vec<Rect> = moved.iter().map(|port| port.square).collect();
    port_sides(
        &mut scene.nodes,
        &wires,
        (&taken, &mut Vec::new()),
        &squares,
    );
    names_off_lines(&mut scene.nodes, &wires, &squares);
    Ok(())
}

/// What a port's name keeps off: every line's words, every box but a
/// port and one that holds others, and the names of those.
fn obstacles(scene: &Scene, out: &mut Vec<Rect>) {
    for edge in &scene.edges {
        if edge.label.width > 0.0 && edge.label.height > 0.0 {
            out.push(Rect {
                x: edge.label_at.0,
                y: edge.label_at.1,
                w: edge.label.width,
                h: edge.label.height,
            });
        }
    }
    for node in &scene.nodes {
        match node.item.shape {
            Shape::PortIn | Shape::PortOut => {}
            _ if node.item.composite => out.push(name_band(node)),
            _ => out.push(node.rect),
        }
        obstacles(&node.children, out);
    }
}

/// Puts each port's name on the side of its square where it overlaps no
/// other port's name, fewer of the things `taken` (a box, a line's
/// words) and fewer lines cross it; of two as free, the side with more
/// room to the next square on its border, then the side the line meeting
/// its outer side (the top of one on the top border) does not come from.
/// Each name set is kept in `names`.
fn port_sides(
    nodes: &mut [Placed],
    wires: &[Vec<crate::graph::route::Point>],
    (taken, names): (&[Rect], &mut Vec<Rect>),
    squares: &[Rect],
) {
    for node in nodes {
        port_sides(&mut node.children.nodes, wires, (taken, names), squares);
        let edge = match node.item.shape {
            Shape::PortIn => node.rect.y,
            Shape::PortOut => node.rect.y + node.rect.h,
            _ => continue,
        };
        let cx = node.rect.x + node.rect.w / 2.0;
        let mut from_left = false;
        for points in wires {
            for line in [points.clone(), points.iter().rev().copied().collect()] {
                let Some(&(x, y)) = line.last() else {
                    continue;
                };
                if (x - cx).abs() > 0.5 || (y - edge).abs() > 0.5 {
                    continue;
                }
                if let Some(&(from, _)) = line.iter().rev().find(|p| (p.0 - cx).abs() > 0.5) {
                    from_left = from < cx;
                }
            }
        }
        let mut crossings = |right: bool| {
            node.item.name_right = right;
            let r = port_name(node);
            let lines = wires
                .iter()
                .flat_map(|points| points.windows(2))
                .filter(|pair| {
                    let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
                    x0.max(x1) > r.x
                        && x0.min(x1) < r.x + r.w
                        && y0.max(y1) > r.y
                        && y0.min(y1) < r.y + r.h
                })
                .count();
            let meets = |t: &&Rect| {
                t.x < r.x + r.w && r.x < t.x + t.w && t.y < r.y + r.h && r.y < t.y + t.h
            };
            let over = taken.iter().filter(meets).count();
            let named = names.iter().filter(meets).count();
            lines + 3 * over + 100 * named
        };
        let (left, right) = (crossings(false), crossings(true));
        // The room to the next square on the same border, either side.
        let square = node.rect;
        let room = |right: bool| {
            squares
                .iter()
                .filter(|other| {
                    (other.y - square.y).abs() < 0.5 && (other.x - square.x).abs() > 0.5
                })
                .filter_map(|other| match right {
                    true => (other.x > square.x).then_some(other.x - (square.x + square.w)),
                    false => (other.x < square.x).then_some(square.x - (other.x + other.w)),
                })
                .fold(f32::INFINITY, f32::min)
        };
        node.item.name_right = match left.cmp(&right) {
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Greater => true,
            std::cmp::Ordering::Equal => match room(true).total_cmp(&room(false)) {
                std::cmp::Ordering::Greater => true,
                std::cmp::Ordering::Less => false,
                std::cmp::Ordering::Equal => from_left,
            },
        };
        names.push(port_name(node));
    }
}

/// Moves the name of each box that holds a port on its top border to the
/// free place in its band nearest the middle, where a line from a port,
/// or one passing, would cross it; left where none is free.
fn names_off_lines(
    nodes: &mut [Placed],
    wires: &[Vec<crate::graph::route::Point>],
    squares: &[Rect],
) {
    for node in nodes {
        names_off_lines(&mut node.children.nodes, wires, squares);
        if !node.item.composite || matches!(node.item.shape, Shape::Package | Shape::Folder) {
            continue;
        }
        let rect = node.rect;
        let ported = squares.iter().any(|sq| {
            (sq.y + sq.h / 2.0 - rect.y).abs() < 0.5
                && sq.x >= rect.x - 1.0
                && sq.x <= rect.x + rect.w
        });
        if !ported {
            continue;
        }
        let band = name_band(node);
        // What crosses the band: lines running down through it, and the
        // squares on the border over it.
        let mut taken: Vec<(f32, f32)> = squares
            .iter()
            .filter(|sq| (sq.y + sq.h / 2.0 - rect.y).abs() < 0.5)
            .map(|sq| (sq.x - PORT_GAP, sq.x + sq.w + PORT_GAP))
            .collect();
        for points in wires {
            for pair in points.windows(2) {
                let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
                if (x0 - x1).abs() < 0.5
                    && y0.min(y1) < band.y + band.h
                    && y0.max(y1) > band.y
                    && x0 > rect.x
                    && x0 < rect.x + rect.w
                {
                    taken.push((x0 - PORT_GAP, x0 + PORT_GAP));
                }
            }
        }
        // The name's words, a little room around them, in the middle of
        // the band.
        let w = header_width(node) + 2.0 * PORT_GAP;
        let at = band.x + (band.w - w) / 2.0;
        let free = |x: f32| taken.iter().all(|&(lo, hi)| x + w <= lo || x >= hi);
        if free(at) {
            continue;
        }
        // Beside each thing taken, inside the box and off its corner's
        // mark.
        let mark = if node.item.shape == Shape::Component {
            COMPONENT_MARK
        } else {
            0.0
        };
        let (low, high) = (rect.x + PORT_GAP, rect.x + rect.w - PORT_GAP - mark - w);
        let best = taken
            .iter()
            .flat_map(|&(lo, hi)| [hi, lo - w])
            .filter(|&x| x >= low && x <= high && free(x))
            .min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()));
        if let Some(x) = best {
            node.item.name_dx = x - at;
        }
    }
}

/// A port set on the border of the box that holds it.
struct Port {
    /// Where the layout laid it, its square now, and its line.
    old: Rect,
    square: Rect,
    line: usize,
    /// The box that holds it.
    border: Rect,
    /// On the bottom border.
    out: bool,
}

/// The line of a note on a port in `group` or what it holds.
fn note_on_port(group: &Group) -> Option<usize> {
    group
        .notes
        .iter()
        .find(|note| {
            group
                .nodes
                .get(note.target)
                .is_some_and(|node| matches!(node.shape, Shape::PortIn | Shape::PortOut))
        })
        .map(|note| note.line)
        .or_else(|| {
            group
                .nodes
                .iter()
                .find_map(|node| note_on_port(&node.children))
        })
}

/// The line of a line from a port to itself in `group` or what it holds.
fn loop_on_port(group: &Group) -> Option<usize> {
    group
        .edges
        .iter()
        .find(|edge| {
            edge.from == edge.to
                && !edge.hidden
                && group
                    .nodes
                    .get(edge.from)
                    .is_some_and(|node| matches!(node.shape, Shape::PortIn | Shape::PortOut))
        })
        .map(|edge| edge.line)
        .or_else(|| {
            group
                .nodes
                .iter()
                .find_map(|node| loop_on_port(&node.children))
        })
}

/// The ports in the boxes of `scene`, set on their borders.
fn set_ports(group: &Group, scene: &mut Scene, moved: &mut Vec<Port>) -> Result<(), Declined> {
    for (node, placed) in group.nodes.iter().zip(scene.nodes.iter_mut()) {
        let border = placed.rect;
        // Beside a package's or a folder's tab its top is the body's.
        let tab = matches!(node.shape, Shape::Package | Shape::Folder).then(|| drawn_tab(placed));
        for (inner, port) in node
            .children
            .nodes
            .iter()
            .zip(placed.children.nodes.iter_mut())
        {
            let out = match inner.shape {
                Shape::PortIn => false,
                Shape::PortOut => true,
                _ => continue,
            };
            let old = port.rect;
            let cx = old.x + old.w / 2.0;
            let y = match (out, tab) {
                (true, _) => border.y + border.h,
                (false, Some(tab)) if cx > tab.x + tab.w => border.y + tab.h,
                (false, _) => border.y,
            };
            port.rect = Rect {
                x: cx - PORT / 2.0,
                y: y - PORT / 2.0,
                w: PORT,
                h: PORT,
            };
            moved.push(Port {
                old,
                square: port.rect,
                line: inner.line,
                border,
                out,
            });
        }
        set_ports(&node.children, &mut placed.children, moved)?;
    }
    Ok(())
}

/// Every line of `scene` and of what its boxes hold that is drawn.
fn every_wire(scene: &mut Scene, each: &mut impl FnMut(&mut Vec<crate::graph::route::Point>)) {
    for edge in scene.edges.iter_mut().filter(|edge| !edge.look.hidden) {
        each(&mut edge.points);
    }
    for node in &mut scene.nodes {
        every_wire(&mut node.children, each);
    }
}

/// A line's end where a port was laid, run on to its square: down from
/// above or up from below where the square lies past the end, cut back
/// where it lies before it, a step over the square, so the line meets it
/// straight.
fn onto_port(
    points: &mut Vec<crate::graph::route::Point>,
    port: &Port,
    at_start: bool,
) -> Result<(), &'static str> {
    if points.len() < 2 {
        return Ok(());
    }
    if at_start {
        points.reverse();
    }
    let done = run_onto(points, port);
    if at_start {
        points.reverse();
    }
    done
}

/// [`onto_port`] for the line's last end; what it cannot draw, said.
fn run_onto(points: &mut Vec<crate::graph::route::Point>, port: &Port) -> Result<(), &'static str> {
    let Port {
        old,
        square,
        border,
        out,
        ..
    } = *port;
    let within = |(x, y): (f32, f32), r: Rect, by: f32| {
        x >= r.x - by && x <= r.x + r.w + by && y >= r.y - by && y <= r.y + r.h + by
    };
    let n = points.len();
    let (x, y) = points[n - 1];
    if !within((x, y), old, 0.5) {
        return Ok(());
    }
    let near = points[n - 2];
    if (near.1 - y).abs() < 0.5 {
        return Err("a line within a rank to a port");
    }
    if within(points[0], old, 0.5) {
        return Err("a line from a port to itself");
    }
    if (near.0 - x).abs() >= 0.5 {
        return Ok(());
    }
    // A line from inside the box meets the square from inside, one from
    // outside from outside: the layout laid the port where they do.
    let from_above = near.1 < y;
    let far_inside = within(points[0], border, -1.0);
    if (far_inside == from_above) != out {
        return Err("a line that meets a port from the other side of its border");
    }
    let cx = square.x + square.w / 2.0;
    let target = if from_above {
        square.y
    } else {
        square.y + square.h
    };
    // The square lies past the end: the line runs on to it.
    let past = if from_above { target >= y } else { target <= y };
    if past {
        points[n - 1].1 = target;
        return Ok(());
    }
    // Before the end: cut back to where the line is outside, past the
    // port's name, then a step to the square there.
    let beyond = |p: &(f32, f32)| match from_above {
        true => p.1 > target - PORT_STEP_OFF,
        false => p.1 < target + PORT_STEP_OFF,
    };
    while points.len() > 1 && points.last().is_some_and(beyond) {
        points.pop();
    }
    // A run across at the end, outside the name: on to over the square,
    // or gone where the turn before it is over the square already (it led
    // beside a box's name).
    let n = points.len();
    if n >= 2 && (points[n - 1].1 - points[n - 2].1).abs() < 0.5 {
        if (points[n - 2].0 - cx).abs() < 0.5 && n >= 3 {
            points.pop();
        } else {
            points[n - 1].0 = cx;
        }
    }
    // A short run down only a little beside the square, or the line's
    // first, moves onto it.
    let n = points.len();
    if n >= 2
        && (points[n - 1].0 - cx).abs() < PORT
        && (points[n - 2].0 - points[n - 1].0).abs() < 0.5
        && (n == 2 || (points[n - 2].1 - points[n - 1].1).abs() <= 2.0 * PORT_STEP_OFF)
    {
        points[n - 1].0 = cx;
        points[n - 2].0 = cx;
    }
    let q = *points.last().expect("a point");
    if (q.0 - cx).abs() < 0.5 {
        points.push((cx, target));
    } else {
        // Past the port's name, where there is room before the line's last
        // turn; else halfway.
        let past_name = match from_above {
            true => target - PORT_STEP_OFF,
            false => target + PORT_STEP_OFF,
        };
        let room = (q.1 - past_name).abs() >= PORT_GAP && (q.1 < past_name) == from_above;
        let bend = if room {
            past_name
        } else {
            (q.1 + target) / 2.0
        };
        points.extend([(q.0, bend), (cx, bend), (cx, target)]);
    }
    Ok(())
}

/// Where a circle's words stand, all of them: over it and under it
/// ([`lollipop_words`]).
fn lollipop_name(node: &Placed) -> Rect {
    let (over, under) = lollipop_words(node);
    match (over.h > 0.0, under.h > 0.0) {
        (true, true) => {
            let (x, y) = (over.x.min(under.x), over.y);
            Rect {
                x,
                y,
                w: (over.x + over.w).max(under.x + under.w) - x,
                h: under.y + under.h - y,
            }
        }
        (true, false) => over,
        _ => under,
    }
}

/// Where a circle's words stand, as PlantUML 1.2026 draws them: its
/// stereotypes over it and its name under it, in the middle of it; all
/// over it in a flow to the right whose line within the rank takes the
/// side under it ([`open::name_before`]).
fn lollipop_words(node: &Placed) -> (Rect, Rect) {
    let rect = node.rect;
    let (over, under) = node.item.rows.split_at(lollipop_split(node));
    let size = |rows: &[Row]| {
        (
            rows.iter().map(Row::width).fold(0.0, f32::max),
            rows.iter().map(Row::height).sum::<f32>(),
        )
    };
    let ((ow, oh), (uw, uh)) = (size(over), size(under));
    let middle = rect.x + rect.w / 2.0;
    let gap = |h: f32| if h > 0.0 { LOLLIPOP_GAP } else { 0.0 };
    (
        Rect {
            x: middle - ow / 2.0,
            y: rect.y - gap(oh) - oh,
            w: ow,
            h: oh,
        },
        Rect {
            x: middle - uw / 2.0,
            y: rect.y + rect.h + gap(uh),
            w: uw,
            h: uh,
        },
    )
}

/// How many of a circle's rows stand over it ([`lollipop_words`]).
fn lollipop_split(node: &Placed) -> usize {
    let rows = node.item.rows.len();
    match !node.item.beside && node.item.name_before {
        true => rows,
        false => node.item.figure.unwrap_or(0).min(rows),
    }
}

/// The room a circle's words take around it ([`lollipop_words`]): along
/// the flow over and under it (across it in a flow to the right), and
/// across it what they reach past its sides.
fn lollipop_rooms_of(rows: &[Row], split: usize, direction: Direction) -> [graph::open::Room; 4] {
    use graph::open::Room;
    let (over, under) = rows.split_at(split.min(rows.len()));
    let height = |rows: &[Row]| {
        let h = rows.iter().map(Row::height).sum::<f32>();
        if h > 0.0 { h + LOLLIPOP_GAP } else { 0.0 }
    };
    let width = rows.iter().map(Row::width).fold(0.0, f32::max);
    let past = ((width - LOLLIPOP) / 2.0).max(0.0);
    match direction {
        Direction::Down => [
            Room::Ahead(height(over)),
            Room::Behind(height(under)),
            Room::Before(past),
            Room::After(past),
        ],
        Direction::Right => [
            Room::Before(height(over)),
            Room::After(height(under)),
            Room::Ahead(past),
            Room::Behind(past),
        ],
    }
}

fn paint_node(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Stroke) {
    let d = DEPTH.min(rect.w * 0.35).min(rect.h * 0.35).max(0.0);
    let front = Rect {
        x: rect.x,
        y: rect.y + d,
        w: (rect.w - d).max(1.0),
        h: (rect.h - d).max(1.0),
    };
    let top = [
        (front.x, front.y),
        (front.x + d, rect.y),
        (front.x + front.w + d, rect.y),
        (front.x + front.w, front.y),
    ];
    let side = [
        (front.x + front.w, front.y),
        (front.x + front.w + d, rect.y),
        (front.x + front.w + d, rect.y + front.h),
        (front.x + front.w, front.y + front.h),
    ];
    canvas.polygon(Layer::Frames, &top, fill, Some(stroke));
    canvas.polygon(Layer::Frames, &side, fill, Some(stroke));
    canvas.rect(
        Layer::Frames,
        (front.x, front.y, front.w, front.h),
        0.0,
        fill,
        Some(stroke),
    );
}

fn paint_cylinder(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Stroke) {
    let ry = CAP.min(rect.h * 0.22).max(1.0);
    let rx = rect.w / 2.0;
    let cx = rect.x + rx;
    let top = rect.y + ry;
    let bot = rect.y + rect.h - ry;
    canvas.ellipse(Layer::Frames, (cx, bot), (rx, ry), fill, Some(stroke));
    if bot > top {
        // The wall between the caps keeps its form, so the lower rim stays visible.
        canvas.plain(|canvas| {
            canvas.rect(
                Layer::Frames,
                (rect.x, top, rect.w, bot - top),
                0.0,
                fill,
                None,
            );
        });
        canvas.line(Layer::Frames, (rect.x, top), (rect.x, bot), stroke);
        canvas.line(
            Layer::Frames,
            (rect.x + rect.w, top),
            (rect.x + rect.w, bot),
            stroke,
        );
    }
    canvas.ellipse(Layer::Frames, (cx, top), (rx, ry), fill, Some(stroke));
}

/// A package or a folder as one outline. Two rectangles left the tab a
/// pixel over the body, and a sketch drew the shared edge twice.
fn paint_tab(
    canvas: &mut Canvas,
    rect: Rect,
    banner: f32,
    label_w: f32,
    round: f32,
    fill: Paint,
    stroke: Stroke,
) {
    let banner = if banner > 1.0 {
        banner.min(rect.h - 1.0).max(1.0)
    } else {
        (rect.h * 0.4).max(1.0)
    };
    let tab_w = tab_width(rect.w, label_w);
    if tab_w >= rect.w - 0.5 {
        canvas.rect(
            Layer::Frames,
            (rect.x, rect.y, rect.w, rect.h),
            round,
            fill,
            Some(stroke),
        );
        return;
    }
    let body = (rect.h - banner).max(1.0);
    let r = round
        .min(banner / 2.0)
        .min(body / 2.0)
        .min(tab_w / 2.0)
        .min((rect.w - tab_w - tab_slant(rect.w, tab_w)) / 2.0)
        .max(0.0);
    if r < 0.5 {
        let top = rect.y + banner;
        let slant = tab_slant(rect.w, tab_w);
        canvas.polygon(
            Layer::Frames,
            &[
                (rect.x + tab_w + slant, top),
                (rect.x + tab_w, rect.y),
                (rect.x, rect.y),
                (rect.x, rect.y + rect.h),
                (rect.x + rect.w, rect.y + rect.h),
                (rect.x + rect.w, top),
            ],
            fill,
            Some(stroke),
        );
        tab_foot(canvas, rect, (tab_w, banner), stroke);
        return;
    }
    canvas.path(
        Layer::Frames,
        &tab_path(rect, tab_w, banner, r),
        (rect.x, rect.y, rect.x + rect.w, rect.y + rect.h),
        fill,
        Some(stroke),
    );
    tab_foot(canvas, rect, (tab_w, banner), stroke);
}

/// The line under a tab, across it to its foot, as PlantUML 1.2026 draws
/// a package's and a folder's.
fn tab_foot(canvas: &mut Canvas, rect: Rect, (tab_w, banner): (f32, f32), stroke: Stroke) {
    let top = rect.y + banner;
    let foot = rect.x + tab_w + tab_slant(rect.w, tab_w);
    canvas.line(Layer::Frames, (rect.x, top), (foot, top), stroke);
}

/// How far a tab's right side slants out from its top to its foot, as
/// PlantUML 1.2026 draws a package's and a folder's tab; none where the
/// body leaves no room for it.
const SLANT: f32 = 7.0;

fn tab_slant(box_w: f32, tab_w: f32) -> f32 {
    SLANT.min((box_w - tab_w - 1.0).max(0.0))
}

/// The tab and the body in one rounded outline. The foot of the tab,
/// where it slants out onto the body, stays sharp; only the outer
/// corners turn.
fn tab_path(rect: Rect, tab_w: f32, banner: f32, r: f32) -> String {
    let (x, y, w, h) = (rect.x, rect.y, rect.w, rect.h);
    let top = y + banner;
    let right = x + w;
    let bottom = y + h;
    let tab = x + tab_w;
    let mut d = format!("M{},{}", n(x + r), n(y));
    let corner = |d: &mut String, ex: f32, ey: f32| {
        let _ = write!(d, "A{},{} 0 0 1 {},{}", n(r), n(r), n(ex), n(ey));
    };
    let slant = tab_slant(w, tab_w);
    let _ = write!(d, "L{},{}", n(tab - r), n(y));
    corner(&mut d, tab, y + r);
    let _ = write!(
        d,
        "L{},{}L{},{}",
        n(tab + slant),
        n(top),
        n(right - r),
        n(top)
    );
    corner(&mut d, right, top + r);
    let _ = write!(d, "L{},{}", n(right), n(bottom - r));
    corner(&mut d, right - r, bottom);
    let _ = write!(d, "L{},{}", n(x + r), n(bottom));
    corner(&mut d, x, bottom - r);
    let _ = write!(d, "L{},{}", n(x), n(y + r));
    corner(&mut d, x + r, y);
    d.push('Z');
    d
}

/// The name band of a package or folder. Members, when a class has them,
/// start after it.
fn header_width(node: &Placed) -> f32 {
    name_width(&node.item)
}

/// The width of the rows that name `item`.
fn name_width(item: &Item) -> f32 {
    let n = if item.body == 0 {
        item.rows.len()
    } else {
        item.body
    };
    let width = item.rows.iter().take(n).map(Row::width).fold(0.0, f32::max);
    // A folder's empty tab as wide as PlantUML draws one.
    if item.shape == Shape::Folder && !item.composite && width == 0.0 {
        return FOLDER_TAB - 2.0 * PAD_X;
    }
    width
}

/// How wide a folder's empty tab is at its top.
const FOLDER_TAB: f32 = 46.0;

/// How far from a use case's middle, of its width or height, a note's
/// tail meets its ellipse: where the outline still faces the note.
const ELLIPSE_REACH: f32 = 0.3;

/// How far beside a package's tab a note's tail may come down to its
/// body, not over the tab's corner.
const TAB_CLEAR: f32 = 8.0;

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

/// A package's or a folder's tab as [`paint_tab`] draws it.
fn drawn_tab(node: &Placed) -> Rect {
    tab_of(node.rect, &node.item)
}

/// The tab of package or folder `item` drawn in `rect`, as [`paint_tab`]
/// draws it; as wide as `rect` where it draws none.
fn tab_of(rect: Rect, item: &Item) -> Rect {
    let banner = match item.banner > 1.0 {
        true => item.banner.min(rect.h - 1.0).max(1.0),
        false => (rect.h * 0.4).max(1.0),
    };
    let w = tab_width(rect.w, name_width(item));
    Rect {
        // Its foot slants out onto the body: lines meet the body past it.
        w: w + tab_slant(rect.w, w),
        h: banner,
        ..rect
    }
}

/// A line's end on the top of a package or a folder beside its tab,
/// moved down onto the body under it, where its outline is.
fn onto_tab(end: &Placed, points: &mut [crate::graph::route::Point], at_start: bool) {
    let tab = drawn_tab(end);
    let n = points.len();
    if tab.w >= end.rect.w - 0.5 || n < 2 {
        return;
    }
    let (at, next) = if at_start { (0, 1) } else { (n - 1, n - 2) };
    let (x, y) = points[at];
    let down = (points[next].0 - x).abs() < 0.5 && points[next].1 < y;
    if !down || (y - end.rect.y).abs() >= 0.5 {
        return;
    }
    // Past the tab on the body; where its foot slants out, on the slant.
    let top_w = tab_width(end.rect.w, name_width(&end.item));
    let slant = tab_slant(end.rect.w, top_w);
    let corner = tab.x + top_w;
    if x > tab.x + tab.w {
        points[at].1 = end.rect.y + tab.h;
    } else if slant > 0.0 && x > corner {
        points[at].1 = end.rect.y + tab.h * (x - corner) / slant;
    }
}

/// Wide enough for the name, and never wider than the box.
fn tab_width(box_w: f32, label_w: f32) -> f32 {
    let wanted = label_w + PAD_X * 2.0;
    if box_w <= wanted {
        return box_w.max(1.0);
    }
    wanted.max(28.0)
}

/// A UML 2 component's mark in its top right corner: a small box with
/// two smaller ones across its left edge, filled as the component is, as
/// PlantUML 1.2026 draws it.
fn component_icon(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Stroke) {
    let x = rect.x + rect.w - ICON_W - ICON_EDGE;
    let y = rect.y + 5.0;
    canvas.rect(
        Layer::Frames,
        (x, y, ICON_W, ICON_H),
        0.0,
        fill,
        Some(stroke),
    );
    for down in [2.0, 6.0] {
        canvas.rect(
            Layer::Frames,
            (x - 2.0, y + down, 4.0, 2.0),
            0.0,
            fill,
            Some(stroke),
        );
    }
}

/// A UML 1 component's two small boxes across its left edge.
fn uml1_marks(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Stroke) {
    let (w, h) = (ICON_W, 5.0);
    let x = rect.x - w / 2.0;
    for y in [rect.y + 8.0, rect.y + 8.0 + h + 4.0] {
        canvas.rect(Layer::Frames, (x, y, w, h), 0.0, fill, Some(stroke));
    }
}

fn dog_ear(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Stroke) {
    sheet(canvas, rect, fill, stroke, None);
}

/// How far the corner of a sheet in `rect` is folded.
fn fold_of(rect: Rect) -> f32 {
    12.0_f32.min(rect.w / 3.0).min(rect.h / 3.0).max(2.0)
}

/// A sheet with its corner folded, its `tail` out of its outline where it
/// is a note that points at its box.
fn sheet(
    canvas: &mut Canvas,
    rect: Rect,
    fill: Paint,
    stroke: Stroke,
    tail: Option<&crate::sheet::Tail>,
) {
    let fold = fold_of(rect);
    canvas.path(
        Layer::Frames,
        &crate::sheet::outline(rect, fold, tail),
        crate::sheet::reach(rect, tail),
        fill,
        Some(stroke),
    );
    canvas.path(
        Layer::Frames,
        &crate::sheet::corner(rect, fold),
        (rect.x, rect.y, rect.x + rect.w, rect.y + rect.h),
        fill,
        Some(stroke),
    );
}

/// The tail of `note` toward the box it is about, as PlantUML draws one.
/// A note on a member has its dashed line to the member's row, a note on
/// a line stands on that line: neither has a tail.
/// The lines drawn in the whole diagram and their words, which a note's
/// tail keeps off: those that come into a container from outside too. A
/// hidden one is in no tail's way.
struct Ways<'a> {
    lines: Vec<&'a [(f32, f32)]>,
    labels: Vec<Rect>,
}

impl<'a> Ways<'a> {
    fn of(scene: &'a Scene) -> Ways<'a> {
        let wires: Vec<&PlacedEdge> = scene
            .every_wire()
            .into_iter()
            .filter(|edge| !edge.look.hidden)
            .collect();
        Ways {
            lines: wires.iter().map(|edge| edge.points.as_slice()).collect(),
            labels: wires
                .iter()
                .filter(|edge| has_room(&edge.label))
                .map(|edge| Rect {
                    x: edge.label_at.0,
                    y: edge.label_at.1,
                    w: edge.label.width,
                    h: edge.label.height,
                })
                .collect(),
        }
    }
}

fn note_tail(scene: &Scene, note: &PlacedNote, ways: &Ways) -> Option<crate::sheet::Tail> {
    if note.tether.is_some() || note.on.is_some() {
        return None;
    }
    let node = scene.nodes.get(note.target)?;
    let rect = note_rect(note);
    let target = note_target(scene, note)?;
    // A use case's ellipse is met where the note faces it, not in the
    // middle of a side, where its lines meet it: near the middle as on a
    // box with straight sides, then on its outline.
    let ellipse = node.item.shape == Shape::UseCase && !node.item.composite;
    let tail = match ellipse {
        true => {
            let (cx, cy) = (target.x + target.w / 2.0, target.y + target.h / 2.0);
            let inner = Rect {
                x: cx - target.w * ELLIPSE_REACH,
                y: cy - target.h * ELLIPSE_REACH,
                w: target.w * 2.0 * ELLIPSE_REACH,
                h: target.h * 2.0 * ELLIPSE_REACH,
            };
            crate::sheet::tail(rect, fold_of(rect), inner, true)
                .map(|tail| crate::sheet::onto_outline(tail, target))
        }
        false => crate::sheet::tail(rect, fold_of(rect), target, is_flat(node.item.shape)),
    };
    tail.filter(|tail| {
        tail.clear(
            rect,
            ways.lines.iter().copied(),
            ways.labels.iter().copied(),
        )
    })
}

/// The sheet of `note`.
fn note_rect(note: &PlacedNote) -> Rect {
    Rect {
        x: note.x,
        y: note.y,
        w: note.w,
        h: note.h,
    }
}

/// What a note's tail or its dashed line points at.
fn note_target(scene: &Scene, note: &PlacedNote) -> Option<Rect> {
    let node = scene.nodes.get(note.target)?;
    // What the tail points at: the figure of an actor (its arms), not
    // its name, from below the name under it; a circle with its name,
    // which stands between the two or beyond.
    Some(match node.item.shape {
        // From above or below, the whole of it: its stereotypes over the
        // figure, its name under it.
        Shape::Actor if matches!(note.side, Side::Bottom | Side::Top) => node.rect,
        // From above, a package's tab where the note stands over it, else
        // the top of its body beside the tab: the band beside the tab is
        // open.
        Shape::Package | Shape::Folder if note.side == Side::Top => {
            let tab = drawn_tab(node);
            let middle = note.x + note.w / 2.0;
            // Clear of the tab's corner, which its slanting foot takes
            // the most of.
            match middle <= tab.x + tab.w + (TAB_CLEAR - SLANT).max(0.0) {
                true => tab,
                false => Rect {
                    x: tab.x + tab.w,
                    y: node.rect.y + tab.h,
                    w: node.rect.w - tab.w,
                    h: node.rect.h - tab.h,
                },
            }
        }
        Shape::Actor => Rect {
            x: node.rect.x + (node.rect.w - ACTOR_ARMS) / 2.0,
            y: figure_top(node),
            w: ACTOR_ARMS,
            h: ACTOR_FIGURE.min(node.rect.h),
        },
        // The circle itself: its words stand over it and under it.
        Shape::Lollipop => node.rect,
        _ => node.rect,
    })
}

/// A cloud: the box with a scalloped edge, bumps all round it whose
/// tops touch the box and whose dips stand [`CLOUD_DIP`] inside, as
/// PlantUML draws one, so what it holds stays clear of its edge. A cloud
/// stretched from one outline left its words and boxes poking out of the
/// dips.
fn cloud_path(rect: Rect) -> String {
    let d = CLOUD_DIP.min(rect.w / 4.0).min(rect.h / 4.0);
    let (x0, y0, x1, y1) = (
        rect.x + d,
        rect.y + d,
        rect.x + rect.w - d,
        rect.y + rect.h - d,
    );
    // A cubic bump reaches 3/4 of its handles' offset.
    let reach = d / 0.75;
    let bumps = |len: f32| ((len / CLOUD_BUMP).round() as usize).max(2);
    let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    // Outward along each side: up, right, down, left.
    let outward = [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)];
    let mut d_path = format!("M{},{}", n(x0), n(y0));
    for side in 0..4 {
        let (from, to) = (corners[side], corners[(side + 1) % 4]);
        let (ox, oy) = (outward[side].0 * reach, outward[side].1 * reach);
        let count = bumps((to.0 - from.0).abs() + (to.1 - from.1).abs());
        for k in 0..count {
            let at = |t: f32| (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            let (a, b) = (
                at(k as f32 / count as f32),
                at((k + 1) as f32 / count as f32),
            );
            let _ = write!(
                d_path,
                " C{},{} {},{} {},{}",
                n(a.0 + ox),
                n(a.1 + oy),
                n(b.0 + ox),
                n(b.1 + oy),
                n(b.0),
                n(b.1)
            );
        }
    }
    d_path.push('Z');
    d_path
}

/// How far a hexagon's slanted sides reach in, at most.
const HEX_INSET: f32 = 18.0;

fn hexagon(rect: Rect) -> [(f32, f32); 6] {
    let inset = (rect.w * 0.22).min(HEX_INSET);
    let (x, y, w, h) = (rect.x, rect.y, rect.w, rect.h);
    [
        (x + inset, y),
        (x + w - inset, y),
        (x + w, y + h / 2.0),
        (x + w - inset, y + h),
        (x + inset, y + h),
        (x, y + h / 2.0),
    ]
}

enum Place {
    Top,
    Center,
}

fn paint_rows(canvas: &mut Canvas, node: &Placed) {
    if matches!(node.item.shape, Shape::Package | Shape::Folder) && !node.item.composite {
        paint_tabbed(canvas, node);
        return;
    }
    // A circle's words over it and under it.
    if node.item.shape == Shape::Lollipop {
        let (over, under) = lollipop_words(node);
        let (top, bottom) = node.item.rows.split_at(lollipop_split(node));
        for (area, rows) in [(over, top), (under, bottom)] {
            let mut y = area.y;
            for row in rows {
                paint_row(canvas, area, 0.0, y, row, node.item.shape);
                y += row.height();
            }
        }
        return;
    }
    let (area, place) = text_area(node);
    let pad_y = if node.item.shape == Shape::Note {
        NOTE_PAD
    } else {
        PAD_Y
    };
    let pad_x = if node.item.shape == Shape::Note {
        NOTE_PAD
    } else {
        PAD_X
    };
    let extra = if node.item.body < node.item.rows.len() {
        RULE
    } else {
        0.0
    };
    let content = node.item.rows.iter().map(Row::height).sum::<f32>() + extra;
    let mut y = match place {
        Place::Top => area.y + pad_y,
        Place::Center => area.y + (area.h - content) / 2.0,
    };
    let header = node.item.body.min(node.item.rows.len());
    let top = y;
    // The rules of words in brackets reach the box's edges.
    let edges = node
        .item
        .across
        .then(|| canvas.across(Some(rule_span(node.item.shape, area))));
    for row in &node.item.rows[..header] {
        paint_row(canvas, area, pad_x, y, row, node.item.shape);
        y += row.height();
    }
    if let Some(before) = edges {
        canvas.across(before);
    }
    if let Some(spot) = &node.item.spot {
        spot::paint(
            canvas,
            (spot, &node.item.name),
            &node.item.rows[..header],
            area,
            pad_x,
            (top, y),
        );
    }
    if extra > 0.0 {
        let line_y = y + extra / 2.0;
        canvas.line(
            Layer::Frames,
            (area.x, line_y),
            (area.x + area.w, line_y),
            Stroke::new(node.item.border.color, node.item.border.width.max(0.5)),
        );
        y += extra;
    }
    for row in &node.item.rows[header..] {
        match row {
            Row::Rule(dash) => {
                let line_y = y + RULE / 2.0;
                let mut stroke =
                    Stroke::new(node.item.border.color, node.item.border.width.max(0.5));
                if *dash != Dash::Solid {
                    stroke.dash = Some(if *dash == Dash::Dotted {
                        (1.5, 3.0)
                    } else {
                        (5.0, 4.0)
                    });
                }
                canvas.line(
                    Layer::Frames,
                    (area.x, line_y),
                    (area.x + area.w, line_y),
                    stroke,
                );
                y += RULE;
            }
            // A rule among the words (`-- section --`, `== Title ==`)
            // reaches the box's edges, as the rules between members do.
            other => {
                let before = canvas.across(Some(rule_span(node.item.shape, area)));
                paint_row(canvas, area, pad_x, y, other, node.item.shape);
                canvas.across(before);
                y += other.height();
            }
        }
    }
}

/// A package holding nothing: its name in the middle of the tab, the rest
/// (its stereotypes, what a fold says it holds) in the middle of the body.
fn paint_tabbed(canvas: &mut Canvas, node: &Placed) {
    let (tab, _) = text_area(node);
    let rect = node.rect;
    let header = node.item.body.min(node.item.rows.len());
    let (name, rest) = node.item.rows.split_at(header);
    let body = Rect {
        x: rect.x,
        y: tab.y + tab.h,
        w: rect.w,
        h: (rect.y + rect.h - tab.y - tab.h).max(1.0),
    };
    for (area, rows) in [(tab, name), (body, rest)] {
        let content = rows.iter().map(Row::height).sum::<f32>();
        let mut y = area.y + (area.h - content) / 2.0;
        // The rules of words in brackets reach the body's edges.
        let edges = node
            .item
            .across
            .then(|| canvas.across(Some(rule_span(node.item.shape, area))));
        for row in rows {
            paint_row(canvas, area, PAD_X, y, row, node.item.shape);
            y += row.height();
        }
        if let Some(before) = edges {
            canvas.across(before);
        }
    }
}

fn paint_row(canvas: &mut Canvas, area: Rect, pad_x: f32, y: f32, row: &Row, shape: Shape) {
    let Some(block) = row.block() else {
        return;
    };
    if shape == Shape::Note {
        canvas.text(Layer::Front, block, (area.x + pad_x, y), Align::Left);
        return;
    }
    match row {
        Row::Left(_) => canvas.text(Layer::Front, block, (area.x + pad_x, y), Align::Left),
        Row::Center(_) => {
            canvas.text(
                Layer::Front,
                block,
                (area.x + area.w / 2.0, y),
                Align::Center,
            );
        }
        Row::Spotted {
            left, room, mark, ..
        } => {
            let (x, align) = spot::words_at(area, pad_x, *left, *room);
            match mark {
                None => canvas.text(Layer::Front, block, (x, y), align),
                // The mark and the name, side by side where the name alone
                // would stand.
                Some(mark) => {
                    let ahead = mark.before_name();
                    let start = match align {
                        Align::Center => x - (ahead + block.width) / 2.0,
                        _ => x,
                    };
                    let cy = mark.middle(y, ascent(block));
                    mark.paint(canvas, (start + (ahead + 1.0) / 2.0 - 2.0, cy));
                    canvas.text(Layer::Front, block, (start + ahead, y), Align::Left);
                }
            }
        }
        Row::Marked { mark, room, .. } => {
            let x = area.x + pad_x;
            if let Some(mark) = mark {
                let cy = mark.middle(y, ascent(block));
                mark.paint(canvas, (x + mark.room() / 2.0 - 2.0, cy));
            }
            canvas.text(Layer::Front, block, (x + room, y), Align::Left);
        }
        Row::Rule(_) | Row::Space(_) => {}
    }
}

/// How far below its top `block`'s first line has its baseline.
fn ascent(block: &Block) -> f32 {
    block
        .lines
        .first()
        .map_or(block.height * 0.8, |line| line.ascent)
}

fn text_area(node: &Placed) -> (Rect, Place) {
    let rect = node.rect;
    let place = if node.item.composite {
        Place::Top
    } else {
        match node.item.shape {
            Shape::UseCase
            | Shape::Cloud
            | Shape::Hexagon
            | Shape::Database
            | Shape::Storage
            | Shape::Note
            | Shape::Person
            | Shape::Queue
            | Shape::Actor
            | Shape::Robust(_)
            | Shape::PortIn
            | Shape::PortOut
            | Shape::Lollipop => Place::Center,
            _ => Place::Top,
        }
    };
    let area = match node.item.shape {
        Shape::Node => Rect {
            x: rect.x,
            y: rect.y + DEPTH,
            w: (rect.w - DEPTH).max(1.0),
            h: (rect.h - DEPTH).max(1.0),
        },
        Shape::Stack => shapes::stack_body(rect),
        Shape::Frame if !node.item.composite => Rect {
            y: rect.y + shapes::CORNER,
            h: (rect.h - shapes::CORNER).max(1.0),
            ..rect
        },
        Shape::Lollipop => lollipop_name(node),
        Shape::PortIn | Shape::PortOut => port_name(node),
        Shape::Person => shapes::body_of(rect),
        Shape::Queue => shapes::queue_area(rect),
        Shape::Action | Shape::Process => {
            shapes::arrow_area(rect, node.item.shape == Shape::Process)
        }
        Shape::Collections => shapes::front_of(rect),
        // A cylinder's words stand under its cap, between the two.
        Shape::Database => words_area(node.item.shape, rect),
        // The name is the tab, not the middle of the whole box.
        Shape::Package | Shape::Folder => {
            let h = if node.item.banner > 1.0 {
                node.item.banner.min(rect.h).max(1.0)
            } else {
                rect.h
            };
            return (
                Rect {
                    x: rect.x,
                    y: rect.y,
                    w: tab_width(rect.w, header_width(node)),
                    h,
                },
                Place::Center,
            );
        }
        _ => rect,
    };
    // A container's name beside the lines of its ports.
    let area = Rect {
        x: area.x + node.item.name_dx,
        ..area
    };
    (area, place)
}

/// Each line in its part (docs/adr/0037), which its words and its heads
/// are drawn in too; `path` is where `scene` is in the tree.
fn paint_edges(
    canvas: &mut Canvas,
    scene: &Scene,
    curve: f32,
    (path, names): (&mut Vec<usize>, &Names),
) {
    for (slot, edge) in scene.edges.iter().enumerate() {
        if edge.points.len() < 2 || edge.look.hidden {
            continue;
        }
        canvas.part(&names.edge(path, slot), |canvas| {
            canvas.curve(
                Layer::Lines,
                &shortened(&edge.points, (edge.look.from_head, edge.look.to_head)),
                curve,
                edge.look.stroke,
            );
            for (placed, block) in edge.look.qualified.iter().zip(&edge.look.qualifiers) {
                if let Some(placed) = placed {
                    qualifier::paint(canvas, placed, block);
                }
            }
        });
    }
    for (index, node) in scene.nodes.iter().enumerate() {
        path.push(index);
        paint_edges(canvas, &node.children, curve, (path, names));
        path.pop();
    }
}

/// The part of each of `scene`'s notes, at `path` in the tree: a part of
/// its own by its element's ([`crate::svg::note_part`]).
fn note_parts(scene: &Scene, path: &[usize], names: &Names) -> Vec<String> {
    scene.note_parts(path, |_, at| names.node(at), |slot| names.edge(path, slot))
}

/// Each note's part with the part of the element it lies inside, into
/// `out`.
fn notes_inside(scene: &Scene, names: &Names, out: &mut Vec<(String, String)>) {
    let part = |_: &Placed, at: &[usize]| Some(names.node(at));
    let edge = |at: &[usize], slot: usize| names.edge(at, slot);
    scene.notes_inside((&mut Vec::new(), None), &part, &edge, out);
}

/// Each note, in a part of its own; `path` is where `scene` is in the
/// tree.
fn paint_notes(
    canvas: &mut Canvas,
    skin: &Skin,
    scene: &Scene,
    (path, names): (&mut Vec<usize>, &Names),
    ways: &Ways,
) {
    for (note, part) in scene.notes.iter().zip(note_parts(scene, path, names)) {
        if on_hidden(scene, note) {
            continue;
        }
        let (fill, gradient, border) = match note.colors {
            Some(own) => (own.fill, own.gradient, own.border),
            None => (skin.note.fill, skin.note.gradient, skin.note.border),
        };
        let tail = note_tail(scene, note, ways);
        // Without a tail, a dashed line to its box.
        let tie = note.tether.or_else(|| {
            let target =
                note_target(scene, note).filter(|_| tail.is_none() && note.on.is_none())?;
            let (from, to) = crate::sheet::tie(
                note_rect(note),
                target,
                ways.lines.iter().copied(),
                &ways.labels,
            )?;
            // On to what is drawn: a use case's outline, a node's front
            // face.
            let shape = scene.nodes.get(note.target).map(|node| node.item.shape);
            Some(match shape {
                Some(Shape::UseCase) => (from, crate::sheet::onto_ellipse(from, target)),
                // From below, under its name, as wide as the name is.
                Some(Shape::Actor) if note.side == Side::Bottom => {
                    let node = &scene.nodes[note.target];
                    let half = header_width(node) / 2.0;
                    let middle = target.x + target.w / 2.0;
                    let x = from.0.clamp(middle - half, middle + half);
                    (from, (x, target.y + target.h))
                }
                Some(Shape::Node) => {
                    let face = Rect {
                        y: target.y + DEPTH,
                        w: target.w - DEPTH,
                        h: target.h - DEPTH,
                        ..target
                    };
                    (
                        from,
                        (
                            from.0.clamp(face.x, face.x + face.w),
                            from.1.clamp(face.y, face.y + face.h),
                        ),
                    )
                }
                _ => (from, to),
            })
        });
        canvas.part(&part, |canvas| {
            if let Some((from, to)) = tie {
                let line = Stroke::new(border, skin.note.thickness).dashed(4.0, 3.0);
                canvas.line(Layer::Front, from, to, line);
            }
            let span = (note.x, note.y, note.w, note.h);
            canvas.gradient_over(gradient, span, |canvas| {
                sheet(
                    canvas,
                    Rect {
                        x: note.x,
                        y: note.y,
                        w: note.w,
                        h: note.h,
                    },
                    fill,
                    Stroke::new(border, skin.note.thickness),
                    tail.as_ref(),
                );
            });
        });
    }
    for (index, node) in scene.nodes.iter().enumerate() {
        path.push(index);
        paint_notes(canvas, skin, &node.children, (path, names), ways);
        path.pop();
    }
}

/// Whether `note` is on a box hidden with `hide`: it keeps its place, as
/// the box does, and is not drawn.
fn on_hidden(scene: &Scene, note: &PlacedNote) -> bool {
    scene
        .nodes
        .get(note.target)
        .is_some_and(|node| node.item.hidden)
}

/// Each line's words and each note's in a part of their own.
/// `containers` are those of the whole diagram, whose borders the
/// multiplicities keep off; `path` is where `scene` is in the tree.
fn paint_labels(
    canvas: &mut Canvas,
    scene: &Scene,
    containers: &[Rect],
    (path, names): (&mut Vec<usize>, &Names),
) {
    for (slot, edge) in scene.edges.iter().enumerate() {
        let words = names.edge(path, slot);
        canvas.part(&words, |canvas| match &edge.look.note {
            Some(note) => link_note::paint(canvas, note, edge.label_at),
            None => canvas.text(Layer::Front, &edge.label, edge.label_at, Align::Left),
        });
        // Each multiplicity a part of its own, by its end: it travels
        // with that end, not with the words in the middle.
        for (card, at, at_start) in ends_cards(edge, containers) {
            canvas.part(&names.card(path, slot, at_start), |canvas| {
                canvas.text(Layer::Front, card, at, Align::Left);
            });
        }
    }
    for (note, part) in scene.notes.iter().zip(note_parts(scene, path, names)) {
        if on_hidden(scene, note) {
            continue;
        }
        canvas.part(&part, |canvas| {
            canvas.text(
                Layer::Front,
                &note.text,
                (note.x + NOTE_PAD, note.y + NOTE_PAD),
                Align::Left,
            );
        });
    }
    for (index, node) in scene.nodes.iter().enumerate() {
        path.push(index);
        paint_labels(canvas, &node.children, containers, (path, names));
        path.pop();
    }
}

/// Each line's heads, in its part; `path` is where `scene` is in the tree.
fn paint_heads(
    canvas: &mut Canvas,
    skin: &Skin,
    scene: &Scene,
    (path, names): (&mut Vec<usize>, &Names),
) {
    for (slot, edge) in scene.edges.iter().enumerate() {
        if edge.points.len() < 2 {
            continue;
        }
        let last = edge.points.len() - 1;
        let fit = fit(&edge.points, (edge.look.from_head, edge.look.to_head));
        canvas.part(&names.edge(path, slot), |canvas| {
            let look = (edge.look.stroke, edge.look.own_color);
            draw_head(
                canvas,
                skin,
                (edge.points[0], edge.points[1]),
                (edge.look.from_head, fit),
                look,
            );
            draw_head(
                canvas,
                skin,
                (edge.points[last], edge.points[last - 1]),
                (edge.look.to_head, fit),
                look,
            );
        });
    }
    for (index, node) in scene.nodes.iter().enumerate() {
        path.push(index);
        paint_heads(canvas, skin, &node.children, (path, names));
        path.pop();
    }
}

fn shortened(points: &[(f32, f32)], (from, to): (Head, Head)) -> Vec<(f32, f32)> {
    let fit = fit(points, (from, to));
    let mut line = points.to_vec();
    pull(&mut line, true, reach(from) * fit);
    pull(&mut line, false, reach(to) * fit);
    line
}

/// How much smaller the marks at both ends of `points` are drawn, where
/// the line is too short for both: they would lie on each other.
fn fit(points: &[(f32, f32)], (from, to): (Head, Head)) -> f32 {
    let need = head_span(from) + head_span(to);
    let length: f32 = points
        .windows(2)
        .map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt())
        .sum();
    if need > 0.0 && length < need + 4.0 {
        ((length - 4.0).max(0.0) / need).clamp(0.4, 1.0)
    } else {
        1.0
    }
}

/// How far back from its end a line stops for `head`: into an
/// arrowhead's notch, as PlantUML draws it, so a wide line meets it; at
/// another mark's back.
fn reach(head: Head) -> f32 {
    match head {
        Head::Arrow => HEAD_LENGTH * NOTCH,
        _ => head_span(head),
    }
}

fn pull(points: &mut [(f32, f32)], at_start: bool, amount: f32) {
    if amount <= 0.0 || points.len() < 2 {
        return;
    }
    let (tip_i, from_i) = if at_start {
        (0, 1)
    } else {
        (points.len() - 1, points.len() - 2)
    };
    let tip = points[tip_i];
    let from = points[from_i];
    let (vx, vy) = (tip.0 - from.0, tip.1 - from.1);
    let len = (vx * vx + vy * vy).sqrt();
    if len < 0.5 {
        return;
    }
    let scale = (amount / len).min(0.8);
    points[tip_i] = (tip.0 - vx * scale, tip.1 - vy * scale);
}

/// How far a head reaches along its line. A wide line's head keeps its
/// size, drawn in the line's width, as PlantUML draws it.
fn head_span(head: Head) -> f32 {
    match head {
        Head::None => 0.0,
        Head::Arrow => HEAD_LENGTH,
        Head::Triangle | Head::Diamond | Head::DiamondFilled => MARK_LENGTH,
        // Half a square that stands on the border; a cross and a crow's
        // foot as far as their middle; a circle and a caret whole.
        Head::Square => 5.0,
        Head::Cross | Head::Crowfoot => 8.0,
        Head::CirclePlus => 16.0,
        Head::Caret => 18.0,
        Head::Wedge => 8.0,
        // A circle against the box, and its arc around it.
        Head::Ball => 2.0 * BALL,
        Head::Socket => BALL + SOCKET,
    }
}

/// The radius of the circle a line ends in (`--0`), and of the arc around
/// it (`--(0`), as PlantUML draws them.
const BALL: f32 = 6.0;
const SOCKET: f32 = 10.0;

/// How wide a mark at a line's end stands across it, where lines beside
/// it keep that apart: a circle, and the arc around it.
fn mark_width(head: Head) -> f32 {
    match head {
        Head::Ball => 2.0 * BALL,
        Head::Socket => 2.0 * SOCKET * std::f32::consts::FRAC_1_SQRT_2,
        _ => 0.0,
    }
}

fn draw_head(
    canvas: &mut Canvas,
    skin: &Skin,
    (tip, from): ((f32, f32), (f32, f32)),
    (head, fit): (Head, f32),
    (stroke, own_color): (Stroke, bool),
) {
    // A line in the diagram's arrow color takes the heads' own, where one
    // is set; one of its own color keeps that in its head.
    let stroke = match head_color(skin, own_color) {
        Some(color) => Stroke { color, ..stroke },
        None => stroke,
    };
    // Drawn in the line's width, as PlantUML draws it; a pen's strokes
    // that wide would blot a head out, so a sketch keeps them thin.
    let solid = Stroke {
        dash: None,
        width: if skin.sketch {
            stroke.width.min(1.5)
        } else {
            stroke.width
        },
        ..stroke
    };
    for shape in head_shape(tip, from, (head, fit), skin.strict) {
        if !shape.closed {
            canvas.polyline(Layer::Lines, &shape.points, solid);
            continue;
        }
        match shape.fill {
            HeadFill::Ink => {
                canvas.polygon(Layer::Lines, &shape.points, Some(stroke.color), Some(solid));
            }
            // An empty mark hides the line under it in the page's color,
            // a gradient's as it runs there.
            HeadFill::Paper => {
                let paper = Some(skin.background.unwrap_or(Color::WHITE));
                canvas.paper(|canvas| {
                    canvas.polygon(Layer::Lines, &shape.points, paper, Some(solid));
                });
            }
            HeadFill::None => canvas.polygon(Layer::Lines, &shape.points, None, Some(solid)),
        }
    }
}

/// The mark `head` at `tip`, on a line coming from `from`, in the parts it
/// is drawn in; `strict` draws an arrowhead as two strokes.
fn head_shape(
    tip: (f32, f32),
    from: (f32, f32),
    (head, fit): (Head, f32),
    strict: bool,
) -> Vec<map::Head> {
    if head == Head::None {
        return Vec::new();
    }
    let (vx, vy) = (tip.0 - from.0, tip.1 - from.1);
    let len = (vx * vx + vy * vy).sqrt();
    if len < 0.01 {
        return Vec::new();
    }
    let (ux, uy) = (vx / len, vy / len);
    if let Some(parts) = mark_shape(tip, (ux, uy), head, fit) {
        return parts;
    }
    let length = head_span(head) * fit;
    let half = fit
        * match head {
            Head::Triangle => 7.0,
            Head::Diamond | Head::DiamondFilled => 6.0,
            Head::Wedge => 3.0,
            _ => HEAD_HALF,
        };
    let side = (-uy * half, ux * half);
    let base = (tip.0 - ux * length, tip.1 - uy * length);
    let mid = (tip.0 - ux * length / 2.0, tip.1 - uy * length / 2.0);
    let (left, right) = if matches!(head, Head::Diamond | Head::DiamondFilled) {
        (
            (mid.0 + side.0, mid.1 + side.1),
            (mid.0 - side.0, mid.1 - side.1),
        )
    } else {
        (
            (base.0 + side.0, base.1 + side.1),
            (base.0 - side.0, base.1 - side.1),
        )
    };
    let (points, closed, fill) = match head {
        Head::Arrow if strict => (vec![left, tip, right], false, HeadFill::None),
        Head::Arrow => {
            let inset = (tip.0 - ux * length * NOTCH, tip.1 - uy * length * NOTCH);
            (vec![left, tip, right, inset], true, HeadFill::Ink)
        }
        Head::Triangle => (vec![left, tip, right], true, HeadFill::None),
        Head::Wedge => (vec![left, tip, right], true, HeadFill::Ink),
        Head::Diamond => (vec![tip, left, base, right], true, HeadFill::Paper),
        Head::DiamondFilled => (vec![tip, left, base, right], true, HeadFill::Ink),
        _ => return Vec::new(),
    };
    vec![map::Head {
        points,
        closed,
        fill,
        color: None,
    }]
}

/// PlantUML's other marks at a line's end `tip`, the line arriving along
/// `(ux, uy)`, as it draws them: a square on the border, a cross, a
/// crow's foot, a circle with a cross in it, a caret, an empty circle
/// alone or in its arc. None for an arrowhead, a triangle, a wedge or a
/// diamond.
fn mark_shape(
    tip: (f32, f32),
    (ux, uy): (f32, f32),
    head: Head,
    fit: f32,
) -> Option<Vec<map::Head>> {
    // Out of the box along the line (`t`), and across it (`s`).
    let at = |t: f32, s: f32| {
        let (t, s) = (t * fit, s * fit);
        (tip.0 - ux * t - uy * s, tip.1 - uy * t + ux * s)
    };
    let part = |points: Vec<(f32, f32)>, closed: bool, fill: HeadFill| map::Head {
        points,
        closed,
        fill,
        color: None,
    };
    let open = |points| part(points, false, HeadFill::None);
    Some(match head {
        Head::Square => vec![part(
            vec![at(-5.0, -5.0), at(-5.0, 5.0), at(5.0, 5.0), at(5.0, -5.0)],
            true,
            HeadFill::Paper,
        )],
        Head::Cross => vec![
            open(vec![at(5.0, -4.0), at(13.0, 4.0)]),
            open(vec![at(5.0, 4.0), at(13.0, -4.0)]),
        ],
        Head::Crowfoot => {
            let heel = at(8.0, 0.0);
            vec![
                open(vec![at(0.0, -8.0), heel, at(0.0, 8.0)]),
                open(vec![heel, at(0.0, 0.0)]),
            ]
        }
        Head::CirclePlus => {
            let round = (0..32)
                .map(|step| {
                    let angle = step as f32 * std::f32::consts::TAU / 32.0;
                    at(8.0 + 8.0 * angle.cos(), 8.0 * angle.sin())
                })
                .collect();
            vec![
                part(round, true, HeadFill::Paper),
                open(vec![at(0.0, 0.0), at(16.0, 0.0)]),
                open(vec![at(8.0, -8.0), at(8.0, 8.0)]),
            ]
        }
        Head::Caret => vec![part(
            vec![at(18.0, -6.0), at(0.0, 0.0), at(18.0, 6.0)],
            true,
            HeadFill::None,
        )],
        // An empty circle against the box; in an arc that opens on it.
        Head::Ball | Head::Socket => {
            let round = (0..32)
                .map(|step| {
                    let angle = step as f32 * std::f32::consts::TAU / 32.0;
                    at(BALL + BALL * angle.cos(), BALL * angle.sin())
                })
                .collect();
            let mut parts = vec![part(round, true, HeadFill::Paper)];
            if head == Head::Socket {
                let quarter = std::f32::consts::FRAC_PI_4;
                let arc = (0..=8)
                    .map(|step| {
                        let angle = -quarter + step as f32 * quarter / 4.0;
                        at(BALL + SOCKET * angle.cos(), SOCKET * angle.sin())
                    })
                    .collect();
                parts.push(open(arc));
            }
            parts
        }
        _ => return None,
    })
}

/// The color of the heads of a line drawn so: the heads' own, where one
/// is set and the line has no color of its own (as in PlantUML, the same
/// as the arrows' or not); gray in `monochrome`, as the canvas paints it.
fn head_color(skin: &Skin, own_color: bool) -> Option<Color> {
    let color = skin.arrow_head.filter(|_| !own_color)?;
    Some(if skin.monochrome { color.gray() } else { color })
}

/// How the line at `slot` of the container at `path` is drawn, with the
/// marks at both ends of `drawn`, its points as drawn.
fn dress(
    scene: &Scene,
    (path, slot): (&[usize], usize),
    drawn: &[(f32, f32)],
    skin: &Skin,
    names: &Names,
) -> Dress {
    let mut here = scene;
    for &index in path {
        match here.nodes.get(index) {
            Some(node) => here = &node.children,
            None => break,
        }
    }
    let Some(edge) = here.edges.get(slot).filter(|_| drawn.len() >= 2) else {
        return Dress {
            words: [Some(names.edge(path, slot)), None, None],
            stroke: Stroke::new(Color::BLACK, 1.0),
            heads: Vec::new(),
        };
    };
    let last = drawn.len() - 1;
    let fit = fit(&edge.points, (edge.look.from_head, edge.look.to_head));
    let color = head_color(skin, edge.look.own_color);
    let heads = [
        head_shape(drawn[0], drawn[1], (edge.look.from_head, fit), skin.strict),
        head_shape(
            drawn[last],
            drawn[last - 1],
            (edge.look.to_head, fit),
            skin.strict,
        ),
    ]
    .map(|parts| parts.into_iter().map(|head| map::Head { color, ..head }));
    let words = names.edge(path, slot);
    let card =
        |card: &Block, at_start| (!card.is_empty()).then(|| names.card(path, slot, at_start));
    Dress {
        words: [
            Some(words.clone()),
            card(&edge.look.from_card, true),
            card(&edge.look.to_card, false),
        ],
        stroke: edge.look.stroke,
        heads: heads.into_iter().flatten().collect(),
    }
}

/// The boxes of the containers in `scene`, nested ones too.
fn containers(scene: &Scene) -> Vec<Rect> {
    fn walk(scene: &Scene, out: &mut Vec<Rect>) {
        for node in &scene.nodes {
            if node.item.composite {
                out.push(node.rect);
            }
            walk(&node.children, out);
        }
    }
    let mut out = Vec::new();
    walk(scene, &mut out);
    out
}

/// The multiplicities at the ends of `edge`, where each goes, off the
/// borders of `containers`, and whether it stands at the line's start.
fn ends_cards<'a>(
    edge: &'a PlacedEdge,
    containers: &'a [Rect],
) -> impl Iterator<Item = (&'a Block, (f32, f32), bool)> + 'a {
    [
        (&edge.look.from_card, true, edge.look.from_head),
        (&edge.look.to_card, false, edge.look.to_head),
    ]
    .into_iter()
    .filter(|(card, ..)| !card.is_empty() && edge.points.len() >= 2)
    .map(move |(card, at_start, head)| {
        let along = head_span(head);
        let stem = edge.look.stems[usize::from(!at_start)];
        // Beside a circle against the box, clear of it.
        let clear = mark_width(head) / 2.0;
        (
            card,
            card_at(
                &edge.points,
                (at_start, stem),
                card,
                (along, clear),
                containers,
            ),
            at_start,
        )
    })
}

/// Where the multiplicities at the ends of `edge` are.
fn card_rects<'a>(edge: &'a PlacedEdge, containers: &'a [Rect]) -> impl Iterator<Item = Rect> + 'a {
    ends_cards(edge, containers).map(|(block, (x, y), _)| Rect {
        x,
        y,
        w: block.width,
        h: block.height,
    })
}

/// The top left of a multiplicity beside the end of `points`, `along`
/// past the head there. Beside a level run it sits close below or above
/// it; beside an upright one it stands clear of it, or the line would
/// strike it through. Across the border of one of `containers` the border
/// would: it takes the other side then, or moves on along the line, up to
/// where it would stop anyway.
fn card_at(
    points: &[(f32, f32)],
    (at_start, stem): (bool, bool),
    block: &Block,
    (along, clear): (f32, f32),
    containers: &[Rect],
) -> (f32, f32) {
    // From the end inward; the run there goes on through the points on
    // its straight, up to the first that turns.
    let inward: Vec<(f32, f32)> = match at_start {
        true => points.to_vec(),
        false => points.iter().rev().copied().collect(),
    };
    let (tip, inner) = (inward[0], inward[1]);
    let (vx, vy) = (inner.0 - tip.0, inner.1 - tip.1);
    let first_len = (vx * vx + vy * vy).sqrt().max(0.01);
    let (ux, uy) = (vx / first_len, vy / first_len);
    let (px, py) = (-uy, ux);
    let mut far = inner;
    let mut next = None;
    for &(x, y) in &inward[2..] {
        let (dx, dy) = (x - far.0, y - far.1);
        if (dx * px + dy * py).abs() < 0.5 && dx * ux + dy * uy > 0.0 {
            far = (x, y);
        } else {
            next = Some((x, y));
            break;
        }
    }
    let len = ((far.0 - tip.0).powi(2) + (far.1 - tip.1).powi(2))
        .sqrt()
        .max(0.01);
    // Beside a level run it lies along the line: past the head by half
    // its own width too, or the head would stand in its words.
    let needed = along + 8.0 + py.abs() * block.width / 2.0;
    let mut first = needed.min(len * 0.65).max(6.0);
    let off = py.abs() * (block.height * 0.15 + 3.0) + px.abs() * (block.width / 2.0 + 3.0) + clear;
    let at = |travel: f32, side: f32| {
        let cx = tip.0 + ux * travel + side * px * off;
        let cy = tip.1 + uy * travel + side * py * off;
        (cx - block.width / 2.0, cy - block.height / 2.0)
    };
    let across = |(x, y): (f32, f32)| {
        let card = Rect {
            x,
            y,
            w: block.width,
            h: block.height,
        };
        containers.iter().any(|&frame| on_border(frame, card))
    };
    // A loop's other end lies beside its first run, not along it: the
    // multiplicity stands outside the loop, where the loop's words are
    // not, over the run that leaves and under the one that arrives.
    let other = if at_start {
        points[points.len() - 1]
    } else {
        points[0]
    };
    let (ox, oy) = (other.0 - tip.0, other.1 - tip.1);
    let (ahead, beside) = (ox * ux + oy * uy, ox * px + oy * py);
    // A stem too short for its words that turns (a line at a member
    // leaves its row so): they stand on the side it turns away from, as
    // far along as they need, past the bend.
    let turn = next.map_or(0.0, |(nx, ny)| (nx - far.0) * px + (ny - far.1) * py);
    let side = if ahead.abs() < 1.0 && beside.abs() > 1.0 {
        -beside.signum()
    } else if stem && needed > first && turn.abs() > 1.0 {
        first = needed;
        -turn.signum()
    } else {
        1.0
    };
    let last = first.max(len * 0.65);
    (0..)
        .map(|step| first + step as f32 * 4.0)
        .take_while(|&travel| travel <= last)
        .flat_map(|travel| [at(travel, side), at(travel, -side)])
        .find(|&spot| !across(spot))
        .unwrap_or_else(|| at(first, side))
}

/// Whether `rect` lies across the border of `frame`: partly in it.
fn on_border(frame: Rect, rect: Rect) -> bool {
    let meets = rect.x < frame.x + frame.w
        && frame.x < rect.x + rect.w
        && rect.y < frame.y + frame.h
        && frame.y < rect.y + rect.h;
    let inside = rect.x >= frame.x - 0.5
        && rect.y >= frame.y - 0.5
        && rect.x + rect.w <= frame.x + frame.w + 0.5
        && rect.y + rect.h <= frame.y + frame.h + 0.5;
    meets && !inside
}

#[cfg(test)]
mod tests {
    use super::super::parse::parse;
    use super::*;

    /// A note on a member leads to that member's row with a dashed line:
    /// to the end of its words from the right, to their start from the
    /// left.
    #[test]
    fn a_note_on_a_member_leads_to_its_row() {
        let svg = crate::render(
            "@startuml\nclass A {\n  int counter\n  +void start()\n}\nnote right of A::start\n  x\nend note\nnote left of A::counter\n  y\nend note\n@enduml\n",
        )
        .unwrap();
        let number = |text: &str, name: &str| -> f32 {
            let at = text.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
            text[at..].split('"').next().unwrap().parse().unwrap()
        };
        let words = |word: &str| {
            let at = svg.find(&format!(">{word}</tspan>")).unwrap();
            let tspan = &svg[svg[..at].rfind("<tspan").unwrap()..at];
            (
                number(tspan, "x"),
                number(tspan, "y"),
                number(tspan, "textLength"),
            )
        };
        let tethers: Vec<(f32, f32)> = svg
            .split("<line ")
            .skip(1)
            .filter(|line| line.contains("stroke-dasharray"))
            .map(|line| (number(line, "x2"), number(line, "y2")))
            .collect();
        assert_eq!(tethers.len(), 2, "{svg}");
        // The sign is the mark before the words.
        let (x, baseline, length) = words("void start()");
        assert!(
            (tethers[0].0 - (x + length + 2.0)).abs() < 0.5,
            "{tethers:?}"
        );
        assert!(
            (tethers[0].1 - baseline).abs() < 8.0 && tethers[0].1 < baseline,
            "{tethers:?}"
        );
        // A field without a sign beside a method with one keeps to the
        // edge, as PlantUML draws it.
        let (x, baseline, _) = words("int counter");
        assert!((tethers[1].0 - (x - 2.0)).abs() < 0.5, "{tethers:?}");
        assert!(
            (tethers[1].1 - baseline).abs() < 8.0 && tethers[1].1 < baseline,
            "{tethers:?}"
        );
    }

    /// A lollipop's box is its circle, so its lines end on it, whichever
    /// way the flow runs; its name stands beside it or under it.
    #[test]
    fn a_lollipop_s_lines_end_on_its_circle() {
        for source in [
            "@startuml\n() \"Clipboard service\" --> [Editor]\n@enduml\n",
            "@startuml\nleft to right direction\n() \"Clipboard service\" --> [Editor]\n@enduml\n",
        ] {
            let (svg, map) = crate::render_mapped(source, None).unwrap();
            let circle = map
                .places
                .iter()
                .find(|place| place.name.contains("Clipboard"))
                .expect("the circle's place");
            assert!((circle.rect.w - LOLLIPOP).abs() < 0.5, "{:?}", circle.rect);
            let start = map.wires[0].points[0];
            let (cx, cy) = (
                circle.rect.x + circle.rect.w / 2.0,
                circle.rect.y + circle.rect.h / 2.0,
            );
            let off = ((start.0 - cx).powi(2) + (start.1 - cy).powi(2)).sqrt();
            assert!(
                off <= LOLLIPOP / 2.0 + 1.0,
                "{source}: {start:?} from ({cx}, {cy})"
            );
            assert!(svg.contains(">Clipboard service<"));
        }
    }

    /// `packageStyle` changes a package's outline, not its look.
    #[test]
    fn a_package_drawn_as_a_rectangle_keeps_its_colors() {
        let svg = crate::render(
            "@startuml\nskinparam packageStyle rectangle\nskinparam packageBackgroundColor #FF0000\npackage Shop {\n  [Web]\n}\n@enduml\n",
        )
        .unwrap();
        assert!(svg.contains("fill=\"#FF0000\""), "{svg}");
    }

    /// A box's own fill may run from one color into another, as PlantUML
    /// writes it: the shape alone is filled with it, over its box as a
    /// whole, each box's gradient defined once. A border does not take one,
    /// nor a color PlantUML does not know.
    #[test]
    fn a_gradient_fills_a_box_s_shape() {
        let svg = crate::render(
            "@startuml\nclass Foo #red-green\nclass Bar #red-green\npackage P #white/lightblue {\n  component C #Lavender|LightBlue\n}\nusecase U #yellow\\orange\nnode N #red-green;line:blue\n@enduml\n",
        )
        .unwrap();
        // Each box has its own, over its own box: the node's faces share one.
        for (name, boxes, filled) in [
            ("omaspec-gradient-ff0000-008000-down-", 3, 2 + 3),
            ("omaspec-gradient-ffffff-add8e6-falling-", 1, 1),
            // The component's mark in it too.
            ("omaspec-gradient-e6e6fa-add8e6-across-", 1, 1 + 3),
            ("omaspec-gradient-ffff00-ffa500-rising-", 1, 1),
        ] {
            assert_eq!(
                svg.matches(&format!("id=\"{name}")).count(),
                boxes,
                "{name}: {svg}"
            );
            let fill = format!("fill=\"url(#{name}");
            assert_eq!(svg.matches(&fill).count(), filled, "{name}: {svg}");
        }
        assert_eq!(
            svg.matches(r#"gradientUnits="userSpaceOnUse""#).count(),
            6,
            "{svg}"
        );
        // A gradient in an inline style, beside its border.
        assert!(svg.contains(r##"stroke="#0000FF""##), "{svg}");
        for (source, reason) in [
            ("class A ##red-green", "a gradient as a border"),
            ("class A #red-nocolor", "`nocolor` in the gradient"),
        ] {
            let err = crate::render(&format!("@startuml\n{source}\n@enduml\n")).unwrap_err();
            assert!(err.reason.contains(reason), "{source}: {}", err.reason);
            assert_eq!(err.line, Some(1), "{source}");
        }
    }

    /// A skinparam's fill and the page's may run as gradients too, and a
    /// note takes colors of its own, a gradient among them, as the guide's
    /// example of them writes them; its words are kept legible on them.
    #[test]
    fn gradients_of_the_skin_the_page_and_a_note() {
        let svg = crate::render(
            "@startuml\nskinparam backgroundcolor AntiqueWhite/Gold\nskinparam classBackgroundColor Wheat|CornflowerBlue\nclass Foo\nnote left of Foo #blue\\9932CC\n  dark\nend note\nnote right of Foo #pink ##red : light\n@enduml\n",
        )
        .unwrap();
        assert!(
            svg.contains(r#"fill="url(#omaspec-gradient-faebd7-ffd700-falling)"/>"#),
            "the page: {svg}"
        );
        for name in [
            "omaspec-gradient-f5deb3-6495ed-across-",
            "omaspec-gradient-0000ff-9932cc-rising-",
        ] {
            assert!(
                svg.contains(&format!("fill=\"url(#{name}")),
                "{name}: {svg}"
            );
        }
        assert!(
            svg.contains(r##"fill="#FFC0CB" stroke="#FF0000""##),
            "{svg}"
        );
        // The dark note's words are light; the pink one's stay dark.
        let words = |word: &str| {
            let at = svg.find(&format!(">{word}<")).expect(word);
            let open = svg[..at].rfind("<text").expect("its text");
            svg[open..at].to_owned()
        };
        assert!(
            !words("dark").contains("fill=\"#000000\""),
            "{}",
            words("dark")
        );
        assert!(
            !words("light").contains("fill=\"#FFFFFF\""),
            "{}",
            words("light")
        );
        let err = crate::render(
            "@startuml\nclass Foo\nnote left of Foo #pink;line.dashed : x\n@enduml\n",
        )
        .unwrap_err();
        assert_eq!(err.line, Some(2));
        assert!(err.reason.contains("a style on a note"), "{}", err.reason);
        // A `;` after the words' `:` is the words'.
        let svg =
            crate::render("@startuml\nclass Foo\nnote left of Foo #red:wait;retry\n@enduml\n")
                .unwrap();
        assert!(svg.contains(">wait;retry<"), "{svg}");
        // A note's gradient in an inline style; a `#` in a name is the name's.
        let svg = crate::render(
            "@startuml\nclass \"C#\" as C\nnote left of C #red-green;line:blue : x\n@enduml\n",
        )
        .unwrap();
        assert!(
            svg.contains("url(#omaspec-gradient-ff0000-008000-down-"),
            "{svg}"
        );
        assert!(svg.contains(r##"stroke="#0000FF""##), "{svg}");
    }

    /// An empty diamond hides the line under it in the page's color: on a
    /// page that runs as a gradient, in the gradient as it runs there,
    /// laid over the page as the drawing's coordinates place it.
    #[test]
    fn an_empty_diamond_takes_the_page_s_gradient() {
        let svg = crate::render(
            "@startuml\nskinparam backgroundcolor AntiqueWhite/Gold\nclass A\nclass B\nA o-- B\n@enduml\n",
        )
        .unwrap();
        let paper = "omaspec-gradient-faebd7-ffd700-falling-page";
        assert!(
            svg.contains(&format!(
                r#"<linearGradient id="{paper}" gradientUnits="userSpaceOnUse""#
            )),
            "{svg}"
        );
        let diamond = svg
            .split("<polygon")
            .find(|shape| shape.contains(&format!("url(#{paper})")))
            .expect("the diamond");
        assert_eq!(
            diamond
                .split_whitespace()
                .next()
                .map(|p| p.matches(',').count()),
            Some(1)
        );
        // A picture inside a note has no page of its own: its diamond takes
        // the first color, and the page's gradient is defined once.
        let svg = crate::render(
            "@startuml\nskinparam backgroundcolor AntiqueWhite/Gold\nclass A\nclass B\nA o-- B\nnote right of A\n{{\nskinparam backgroundcolor AntiqueWhite/Gold\nclass X\nclass Y\nX o-- Y\n}}\nend note\n@enduml\n",
        )
        .unwrap();
        assert_eq!(svg.matches(&format!("id=\"{paper}\"")).count(), 1, "{svg}");
        assert_eq!(svg.matches(&format!("url(#{paper})")).count(), 1, "{svg}");
        assert!(svg.contains(r##"fill="#FAEBD7" stroke"##), "{svg}");
    }

    /// Words on a fill read on every end of it, or are black or white.
    #[test]
    fn words_on_a_gradient_read_on_both_its_ends() {
        let ends = [
            (Color::hex(0x000080), Color::hex(0xFFFFE0)),
            (Color::hex(0x0000FF), Color::hex(0xADD8E6)),
            (Color::hex(0xFF0000), Color::hex(0xFFFF00)),
            (Color::hex(0x333333), Color::hex(0x999999)),
        ];
        for (from, to) in ends {
            let mut font = Font::new(14.0, Color::hex(0x808080));
            legible_on(&mut font, &[from, to]);
            let reads = [from, to].iter().all(|g| font.color.contrast(*g) >= 4.5);
            assert!(
                reads || font.color == Color::WHITE || font.color == Color::BLACK,
                "{from} to {to}: {}",
                font.color
            );
        }
    }

    use crate::part_groups;

    /// Asked for its parts, a structure draws each element and each line's
    /// words (its label and multiplicities) in groups of their own, named
    /// as its map names them; a package's groups hold nothing of what it
    /// holds, a note inside it goes with it.
    #[test]
    fn a_structure_s_parts_are_named_as_its_map_names_them() {
        let source = "@startuml\npackage Lending {\n  class Loan\n  class Copy\n  Loan \"1\" --> \"*\" Copy : lends\n  note right of Copy : on the shelf\n}\nclass Member\nMember --> Loan : borrows\n@enduml\n";
        let (svg, map) = crate::render_mapped(source, None).unwrap();
        let groups = part_groups(&svg);
        let named = |name: &str| groups.iter().any(|(n, _)| n == name);
        for place in &map.places {
            let part = place.part.as_deref().unwrap();
            assert!(named(part), "{} ({part}) not drawn: {groups:?}", place.name);
        }
        let lends = map.wires.iter().find(|w| w.key.from == "Loan").unwrap();
        for words in lends.words.iter().flatten() {
            assert!(named(words), "{words} not drawn");
        }
        assert!(lends.words.iter().all(Option::is_some), "{:?}", lends.words);
        let lending = map.places.iter().find(|p| p.name == "Lending").unwrap();
        let lending = lending.part.as_deref().unwrap();
        for (_, group) in groups.iter().filter(|(n, _)| n == lending) {
            assert!(
                !group.contains(">Loan<") && !group.contains(">Copy<"),
                "{group}"
            );
        }
        // The note inside Lending is drawn in a part of its own, by
        // Copy's, and Lending's holds nothing of it.
        assert!(
            groups
                .iter()
                .any(|(n, g)| n == "note-class-Copy-right-1" && g.contains("shelf")),
            "the note in a part of its own: {groups:?}"
        );
        assert!(
            !groups
                .iter()
                .any(|(n, g)| n == lending && g.contains("shelf"))
        );
        let ground = crate::without_parts(&svg).unwrap();
        assert!(!ground.contains("shelf"), "{ground}");
    }

    /// A box's shadow is drawn in its part: it goes where the box goes,
    /// and stays off the ground.
    #[test]
    fn a_shadow_goes_with_its_box() {
        let source =
            "@startuml\nskinparam shadowing true\nclass Loan\nclass Copy\nLoan --> Copy\n@enduml\n";
        let (svg, _) = crate::render_mapped(source, None).unwrap();
        assert!(svg.contains(r##"fill="#000000""##), "shadows drawn: {svg}");
        let ground = crate::without_parts(&svg).unwrap();
        assert!(!ground.contains(r##"fill="#000000""##), "{ground}");
    }

    /// A namespace and a class of one name are two parts, the namespace's
    /// holding nothing of the classes in it.
    #[test]
    fn a_namespace_and_its_class_of_one_name_are_two_parts() {
        let diagram = super::super::mermaid::from_mermaid(
            "classDiagram\nnamespace Order {\n  class Order\n  class Line\n}\n",
        )
        .unwrap();
        let (svg, map) = draw_mapped(&diagram).unwrap();
        let orders: Vec<&str> = map
            .places
            .iter()
            .filter(|p| p.name == "Order")
            .filter_map(|p| p.part.as_deref())
            .collect();
        assert_eq!(orders.len(), 2, "{:?}", map.places);
        assert_ne!(orders[0], orders[1]);
        let groups = part_groups(&svg);
        let space = map
            .places
            .iter()
            .find(|p| p.name == "Order" && p.frame)
            .and_then(|p| p.part.as_deref())
            .unwrap();
        for (_, group) in groups.iter().filter(|(n, _)| n == space) {
            assert!(!group.contains(">Line<"), "{group}");
            assert_eq!(group.matches("<rect").count(), 0, "{group}");
        }
    }

    #[test]
    fn a_cloud_keeps_to_the_edge_of_its_box() {
        let rect = Rect {
            x: 10.0,
            y: 20.0,
            w: 240.0,
            h: 150.0,
        };
        let path = cloud_path(rect);
        let numbers: Vec<f32> = path
            .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter_map(|part| part.parse().ok())
            .collect();
        assert!(numbers.len() > 40, "{path}");
        for pair in numbers.chunks(2) {
            let (x, y) = (pair[0], pair[1]);
            // Handles reach past the box by a third of the dip; the curve
            // itself, three quarters of the way, stays on the box's edge.
            let out = CLOUD_DIP / 0.75 - CLOUD_DIP;
            assert!(
                x >= rect.x - out - 0.01 && x <= rect.x + rect.w + out + 0.01,
                "{x}"
            );
            assert!(
                y >= rect.y - out - 0.01 && y <= rect.y + rect.h + out + 0.01,
                "{y}"
            );
        }
        // Where two bumps meet, each curve's end, the edge dips CLOUD_DIP
        // in from the nearest side, no deeper.
        for end in numbers.chunks(2).skip(3).step_by(3) {
            let (x, y) = (end[0], end[1]);
            let nearest = (x - rect.x)
                .min(rect.x + rect.w - x)
                .min(y - rect.y)
                .min(rect.y + rect.h - y);
            assert!((nearest - CLOUD_DIP).abs() < 0.01, "({x}, {y}): {nearest}");
        }
    }

    fn scene_of(source: &str) -> Scene {
        let (_, lines) = crate::source::body(source).unwrap();
        let diagram = parse(&lines).unwrap_or_else(|err| panic!("{err:?}"));
        let skin = Skin::default();
        let canvas = Canvas::new(&skin.font_name, false);
        layout_group(&diagram.root, &skin, canvas.family(), true).unwrap()
    }

    /// `source` laid out, its lines across boxes linked and its ports set
    /// on their borders, as [`drawn`] does.
    fn ported_scene(source: &str) -> Scene {
        let (_, lines) = crate::source::body(source).unwrap();
        let diagram = parse(&lines).unwrap_or_else(|err| panic!("{err:?}"));
        let skin = Skin::default();
        let canvas = Canvas::new(&skin.font_name, false);
        let mut scene = layout_group(&diagram.root, &skin, canvas.family(), true).unwrap();
        link_crossings(&diagram.root, &mut scene, &skin, canvas.family()).unwrap();
        ports(&diagram.root, &mut scene).unwrap();
        scene
    }

    /// Left to right, the lines into a use case's narrow end meet it near
    /// its middle, each at a point of its own, on the ellipse.
    #[test]
    fn the_lines_into_a_use_case_s_narrow_end_stand_apart() {
        let scene = scene_of(
            "@startuml\nleft to right direction\n:A1:\n:A2:\n:A3:\n(Use it) as U\nA1 --> U\nA2 --> U\nA3 --> U\n@enduml\n",
        );
        let ellipse = scene
            .nodes
            .iter()
            .find(|node| node.item.shape == Shape::UseCase)
            .unwrap()
            .rect;
        let (cx, cy) = (ellipse.x + ellipse.w / 2.0, ellipse.y + ellipse.h / 2.0);
        let mut ends: Vec<(f32, f32)> = scene
            .edges
            .iter()
            .map(|edge| *edge.points.last().unwrap())
            .collect();
        ends.sort_by(|a, b| a.1.total_cmp(&b.1));
        assert!(ends.windows(2).all(|w| w[1].1 - w[0].1 > 2.0), "{ends:?}");
        for (x, y) in ends {
            let on =
                ((x - cx) / (ellipse.w / 2.0)).powi(2) + ((y - cy) / (ellipse.h / 2.0)).powi(2);
            assert!((on - 1.0).abs() < 0.02, "({x}, {y}) on {ellipse:?}: {on}");
            assert!(
                (y - cy).abs() <= ellipse.h * 0.15 + 0.5,
                "({x}, {y}) near the middle"
            );
        }
    }

    /// Lines meet a closed package or folder where its outline is: out of
    /// its right side under the tab, onto its body beside the tab from
    /// above, not in the air over it; a circle stands on a package.
    #[test]
    fn lines_meet_a_package_where_its_outline_is() {
        let scene = scene_of(
            "@startuml\nleft to right direction\nfolder F\n[A]\n[B]\nF --> A\nF --> B\n@enduml\n",
        );
        let folder = scene.nodes.iter().find(|n| n.item.name == "F").unwrap();
        let tab = drawn_tab(folder);
        for edge in &scene.edges {
            let (x, y) = edge.points[0];
            assert!(
                (x - folder.rect.x - folder.rect.w).abs() < 0.5,
                "({x}, {y})"
            );
            assert!(y > tab.y + tab.h + 1.0, "({x}, {y}) under {tab:?}");
        }
        let scene =
            scene_of("@startuml\nfolder F\n[A]\n[B]\n[C]\nA --> F\nB --> F\nC --> F\n@enduml\n");
        let folder = scene.nodes.iter().find(|n| n.item.name == "F").unwrap();
        let tab = drawn_tab(folder);
        for edge in &scene.edges {
            let (x, y) = *edge.points.last().unwrap();
            let on = match x > tab.x + tab.w {
                true => tab.y + tab.h,
                false => tab.y,
            };
            assert!((y - on).abs() < 0.5, "({x}, {y}) on {tab:?}");
        }
        let scene = scene_of("@startuml\nclass A\npackage N {\n}\nN -() c\n@enduml\n");
        let package = scene.nodes.iter().find(|n| n.item.name == "N").unwrap();
        let tab = drawn_tab(package);
        let (_, y) = scene.edges[0].points[0];
        assert!(y > tab.y + tab.h + 1.0, "{y} under {tab:?}");
        assert!(scene.nodes.iter().any(|n| n.item.shape == Shape::Lollipop));
    }

    /// A port stands on its component's border, as PlantUML draws it:
    /// `portin` (and `port`) on the top, `portout` on the bottom, its
    /// name beside the line that meets its square; the lines meet the
    /// square; the component's name keeps off those lines. One outside a
    /// component, or in a diagram left to right, is left to PlantUML.
    #[test]
    fn ports_stand_on_their_component_s_border() {
        let scene = ported_scene(
            "@startuml\n[i]\ncomponent C {\n  portin p1\n  portout po\n  component c1\n}\n[o]\ni --> p1\np1 --> c1\nc1 --> po\npo --> o\n@enduml\n",
        );
        let frame = scene.nodes.iter().find(|n| n.item.name == "C").unwrap();
        let port = |name: &str| {
            frame
                .children
                .nodes
                .iter()
                .find(|n| n.item.name == name)
                .unwrap()
                .rect
        };
        let (p1, po) = (port("p1"), port("po"));
        let r = frame.rect;
        assert!((p1.y + p1.h / 2.0 - r.y).abs() < 0.5, "{p1:?} on {r:?}");
        assert!(
            (po.y + po.h / 2.0 - (r.y + r.h)).abs() < 0.5,
            "{po:?} on {r:?}"
        );
        assert_eq!((p1.w, p1.h), (PORT, PORT));
        // Every end that meets a port meets its square's top or bottom.
        let mut wires = Vec::new();
        let mut scene = scene;
        every_wire(&mut scene, &mut |points| wires.push(points.clone()));
        for square in [p1, po] {
            let cx = square.x + square.w / 2.0;
            let on = |&(x, y): &(f32, f32)| {
                (x - cx).abs() < 0.5
                    && ((y - square.y).abs() < 0.5 || (y - square.y - square.h).abs() < 0.5)
            };
            let ends = wires
                .iter()
                .flat_map(|w| [w[0], w[w.len() - 1]])
                .filter(on)
                .count();
            assert_eq!(ends, 2, "{square:?}: {wires:?}");
        }
        // Lines meet the squares straight, without a step aside left over.
        for w in &wires {
            assert!(w.len() <= 4, "{w:?}");
        }
        // The name over the square stands left of the line into it.
        let frame = scene.nodes.iter().find(|n| n.item.name == "C").unwrap();
        let name = port_name(
            frame
                .children
                .nodes
                .iter()
                .find(|n| n.item.name == "p1")
                .unwrap(),
        );
        assert!(
            name.x + name.w < p1.x + p1.w / 2.0 - 5.0,
            "{name:?} by {p1:?}"
        );
        assert!(name.y + name.h <= p1.y, "{name:?} over {p1:?}");
        for (source, why) in [
            (
                "@startuml\nport p\n[A] --> p\n@enduml\n",
                "outside a component",
            ),
            (
                "@startuml\nleft to right direction\ncomponent C {\n  portin p\n}\n[A] --> p\n@enduml\n",
                "left to right",
            ),
        ] {
            let err = crate::render(source).unwrap_err();
            assert!(err.reason.contains(why), "{source}: {err:?}");
        }
        // A stereotype of a port is not drawn.
        let svg =
            crate::render("@startuml\ncomponent C {\n  portin p <<st>>\n}\n[A] --> p\n@enduml\n")
                .unwrap();
        assert!(!svg.contains("st»"), "{svg}");
    }

    /// Found in review (2026-11-30): a line that meets a port from the
    /// other side of its border would run through the box, one within a
    /// rank would end in the air, and a loop or a note would stand where
    /// the port was laid: they are left to PlantUML.
    #[test]
    fn what_a_port_cannot_take_is_left_to_plantuml() {
        for (body, why) in [
            (
                "component C {\n portin p1\n component c1\n component c2\n}\nc1 --> c2\nc2 --> p1",
                "other side",
            ),
            (
                "component C {\n portout p1\n component c1\n}\np1 --> c1",
                "other side",
            ),
            (
                "component C {\n portin p1\n component c1\n}\n[x] --> p1\np1 -> c1",
                "within a rank",
            ),
            (
                "component C {\n portin p1\n component c1\n}\n[x] --> p1\np1 --> p1",
                "to itself",
            ),
            (
                "component C {\n portin p1\n component c1\n}\n[x] --> p1\np1 --> c1\nnote right of p1 : hi",
                "a note",
            ),
        ] {
            let source = format!("@startuml\n{body}\n@enduml\n");
            let err = crate::render(&source).unwrap_err();
            assert!(err.reason.contains(why), "{body}: {err:?}");
        }
    }

    /// Found in review (2026-11-30): a port's name keeps off another
    /// port's name, a container's name and a line's words; it stands in
    /// the box's look's words, not in a color for its square's fill.
    #[test]
    fn a_port_s_name_keeps_off_other_words() {
        let scene = ported_scene(
            "@startuml\ncomponent A {\n portout aout\n component a1\n}\ncomponent B {\n portin bin\n component b1\n}\na1 --> aout\naout --> bin\nbin --> b1\n@enduml\n",
        );
        let name = |key: &str| {
            fn find<'a>(nodes: &'a [Placed], key: &str) -> Option<&'a Placed> {
                nodes.iter().find_map(|n| match n.item.name == key {
                    true => Some(n),
                    false => find(&n.children.nodes, key),
                })
            }
            port_name(find(&scene.nodes, key).unwrap())
        };
        let (a, b) = (name("aout"), name("bin"));
        let apart = |a: Rect, b: Rect| {
            a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y
        };
        assert!(apart(a, b), "{a:?} {b:?}");
        // Found in review (2026-11-30): long names of ports side by side
        // stood one on the other.
        let scene = ported_scene(
            "@startuml\ncomponent C {\n portin portnameislong\n component c1\n}\ncomponent D {\n portin otherlongname\n component d1\n}\n[x] --> portnameislong\n[x] --> otherlongname\nportnameislong --> c1\notherlongname --> d1\n@enduml\n",
        );
        let named = |key: &str| {
            fn find<'a>(nodes: &'a [Placed], key: &str) -> Option<&'a Placed> {
                nodes.iter().find_map(|n| match n.item.name == key {
                    true => Some(n),
                    false => find(&n.children.nodes, key),
                })
            }
            port_name(find(&scene.nodes, key).unwrap())
        };
        let (a, b) = (named("portnameislong"), named("otherlongname"));
        assert!(apart(a, b), "{a:?} {b:?}");
        // A hidden line from a port to itself is no line.
        assert!(
            crate::render("@startuml\ncomponent C {\n portin p1\n component c1\n}\n[x] --> p1\np1 --> c1\np1 -[hidden]-> p1\n@enduml\n").is_ok()
        );
        let svg = crate::render(
            "@startuml\ncomponent C {\n portin p1 #navy\n component c1\n}\n[x] --> p1\np1 --> c1\n@enduml\n",
        )
        .unwrap();
        let at = svg.find(">p1<").unwrap();
        let fill = svg[..at].rfind("fill=\"").unwrap() + 6;
        assert_eq!(&svg[fill..fill + 7], "#000000", "{svg}");
    }

    /// Found in review (2026-11-30): a line meeting a queue's side off its
    /// middle started in the air beside its round end; it meets the end.
    #[test]
    fn a_line_meets_a_queue_s_round_end() {
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 80.0,
        };
        let mut points = vec![(100.0, 10.0), (150.0, 10.0)];
        shapes::onto_queue(rect, &mut points, true);
        assert!(
            points[0].0 < 100.0 && points[0].0 > 100.0 - shapes::BOW,
            "{points:?}"
        );
        let mut middle = vec![(100.0, 40.0), (150.0, 40.0)];
        shapes::onto_queue(rect, &mut middle, true);
        assert!((middle[0].0 - 100.0).abs() < 0.01, "{middle:?}");
    }

    /// An action's right side comes to a point and a process's left side
    /// takes one in; a line's end off the middle reaches the outline.
    #[test]
    fn a_line_meets_an_action_s_point_and_a_process_s_notch() {
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 40.0,
        };
        let mut right = vec![(100.0, 10.0), (150.0, 10.0)];
        shapes::onto_arrow(rect, false, &mut right, true);
        assert!((right[0].0 - 95.0).abs() < 0.01, "{right:?}");
        let mut tip = vec![(100.0, 20.0), (150.0, 20.0)];
        shapes::onto_arrow(rect, false, &mut tip, true);
        assert!((tip[0].0 - 100.0).abs() < 0.01, "{tip:?}");
        // An action's left side is straight; a process's takes its notch
        // in, deepest in the middle.
        let mut left = vec![(-50.0, 20.0), (0.0, 20.0)];
        shapes::onto_arrow(rect, false, &mut left, false);
        assert!(left[1].0.abs() < 0.01, "{left:?}");
        shapes::onto_arrow(rect, true, &mut left, false);
        assert!((left[1].0 - shapes::NOTCH).abs() < 0.01, "{left:?}");
    }

    /// `action`, `process`, `collections` and `label` are drawn as
    /// PlantUML draws them: a box with a point, one with a point and a
    /// notch, a box with another behind it, and words without a box; an
    /// action and a process hold others, their words clear of the point.
    #[test]
    fn actions_processes_collections_and_labels() {
        let svg = crate::render(
            "@startuml\naction A\nprocess P\ncollections C\nlabel L\nA --> P\nP --> C\nC --> L\n@enduml\n",
        )
        .unwrap();
        let shapes = polygons(&svg);
        assert!(shapes.iter().any(|p| p.len() == 5), "{svg}");
        assert!(shapes.iter().any(|p| p.len() == 6), "{svg}");
        // The collection's two boxes, no box for the label.
        assert_eq!(svg.matches("<rect").count(), 2, "{svg}");
        let scene = scene_of(
            "@startuml\nprocess \"A process\" as P {\n  [inner]\n}\nhexagon H {\n  [inside]\n}\n@enduml\n",
        );
        for (outer, notch) in [(0, shapes::NOTCH), (1, HEX_INSET)] {
            let frame = &scene.nodes[outer];
            let inner = frame.children.nodes[0].rect;
            assert!(
                inner.x >= frame.rect.x + notch
                    && inner.x + inner.w <= frame.rect.x + frame.rect.w - notch,
                "{inner:?} in {:?}",
                frame.rect
            );
        }
    }

    /// A boundary, a control and an entity are drawn as PlantUML draws
    /// them: a circle with its mark, its stereotypes over it and its name
    /// under it; a business actor and use case with a stroke.
    #[test]
    fn figures_have_their_marks() {
        let scene = scene_of("@startuml\n[C]\nboundary B <<edge>>\n@enduml\n");
        let b = scene.nodes.iter().find(|n| n.item.name == "B").unwrap();
        let top = figure_top(b);
        let (area, _) = text_area(b);
        assert!(
            top > area.y + 10.0,
            "the stereotype over the figure: {top} in {area:?}"
        );
        assert!(
            top + shapes::FIGURE < b.rect.y + b.rect.h - 10.0,
            "the name under it"
        );
        let svg =
            crate::render("@startuml\n[C]\nboundary B\ncontrol K\nentity E\n@enduml\n").unwrap();
        assert_eq!(svg.matches("<ellipse").count(), 3, "{svg}");
        // The boundary's bar and its tie, the entity's line.
        assert_eq!(svg.matches("<line").count(), 3, "{svg}");
        // The control's arrow head.
        assert_eq!(
            polygons(&svg).iter().filter(|p| p.len() == 4).count(),
            1,
            "{svg}"
        );
        let plain = crate::render("@startuml\nactor A\n(U)\n@enduml\n").unwrap();
        let business = crate::render("@startuml\nactor/ A\n(U)/\n@enduml\n").unwrap();
        assert_eq!(
            business.matches("<line").count(),
            plain.matches("<line").count() + 2,
            "{business}"
        );
    }

    /// Found in review (2026-12-01): a label's words were turned for the
    /// fill written on it, which it has no box for; they keep their color.
    #[test]
    fn a_label_s_words_keep_their_color() {
        let svg =
            crate::render("@startuml\nlabel \"Dark label\" as L #000000\n[C]\n@enduml\n").unwrap();
        let end = svg.find(">Dark label</tspan>").unwrap();
        let tag = &svg[svg[..end].rfind("<tspan").unwrap()..end];
        assert!(tag.contains("fill=\"#000000\""), "{tag}");
    }

    /// Found in review (2026-12-01): circles against one box merged into
    /// one, lines side by side put theirs against each other, and a
    /// multiplicity stood on a socket's arc. Each line keeps its own,
    /// apart, its multiplicity beside it.
    #[test]
    fn circles_against_a_box_keep_apart() {
        let tips = |source: &str| {
            let scene = scene_of(source);
            let mut xs: Vec<f32> = scene
                .edges
                .iter()
                .map(|edge| edge.points[edge.points.len() - 1].0)
                .collect();
            xs.sort_by(f32::total_cmp);
            xs
        };
        let merged = tips("@startuml\nnode A\nnode B\nnode C\nA --0 C\nB --0 C\n@enduml\n");
        assert!(merged[1] - merged[0] >= 2.0 * BALL, "{merged:?}");
        let side = tips("@startuml\nnode A\nnode B\nA --0 B\nA --0 B\nA --(0 B\n@enduml\n");
        assert!(
            side.windows(2).all(|w| w[1] - w[0] >= 2.0 * BALL + 2.0),
            "{side:?}"
        );
        let scene = scene_of("@startuml\nnode A\nnode B\nA \"1\" --(0 \"many\" B\n@enduml\n");
        let edge = &scene.edges[0];
        let around = containers(&scene);
        let n = edge.points.len();
        let (tip, before) = (edge.points[n - 1], edge.points[n - 2]);
        let len = ((tip.0 - before.0).powi(2) + (tip.1 - before.1).powi(2)).sqrt();
        let ball = (
            tip.0 + (before.0 - tip.0) / len * BALL,
            tip.1 + (before.1 - tip.1) / len * BALL,
        );
        let many = card_rects(edge, &around).last().unwrap();
        let near = (
            ball.0.clamp(many.x, many.x + many.w),
            ball.1.clamp(many.y, many.y + many.h),
        );
        let gap = ((near.0 - ball.0).powi(2) + (near.1 - ball.1).powi(2)).sqrt();
        assert!(gap >= BALL, "{many:?} beside the ball at {ball:?}");
    }

    /// The shapes PlantUML 1.2026 draws: a component's mark of three
    /// boxes, an agent and a card as plain boxes, a stack open at its top
    /// with its top edge past its sides, a storage of round ends, a frame
    /// holding nothing with its corner over its words, a folder's tab
    /// empty over its name.
    #[test]
    fn boxes_have_plantuml_s_shapes_of_today() {
        let part = |source: &str, class: &str| {
            let svg = crate::render(&format!("@startuml\n{source}\n@enduml\n")).unwrap();
            let at = svg
                .find(&format!("class=\"{class}\""))
                .unwrap_or_else(|| panic!("{svg}"));
            let end = at + svg[at..].find("</g>").unwrap();
            svg[at..end].to_owned()
        };
        assert_eq!(
            part("component C", "component-C").matches("<rect").count(),
            4
        );
        let agent = part("agent A", "agent-A");
        assert!(
            agent.matches("<rect").count() == 1 && !agent.contains("<ellipse"),
            "{agent}"
        );
        let stack = part("stack S", "stack-S");
        assert!(stack.contains("<path") && stack.contains(" A"), "{stack}");
        let storage = part("storage D", "storage-D");
        assert!(
            storage.contains("<path") && !storage.contains("<ellipse"),
            "{storage}"
        );
        let frame = part("frame F", "frame-F");
        assert!(frame.contains("<polyline"), "{frame}");
        let scene = scene_of("@startuml\nframe F\nfolder D\n@enduml\n");
        let frame = scene.nodes.iter().find(|n| n.item.name == "F").unwrap();
        let (area, _) = text_area(frame);
        assert!(area.y >= frame.rect.y + shapes::CORNER, "{area:?}");
        let folder = scene.nodes.iter().find(|n| n.item.name == "D").unwrap();
        assert!(
            matches!(folder.item.rows[0], Row::Space(_)),
            "the tab is empty"
        );
    }

    /// Found in review (2026-12-02): a circle's words reached out of a
    /// closed container, an opened stack's boxes past its wall, a note's
    /// tail on a circle into the air beside it and over an actor through
    /// its stereotypes, a folder's tab doubled back at its foot, a stack's
    /// wings left the picture with large corners, a sketched storage
    /// spiked. Each stays where it belongs now.
    #[test]
    fn words_walls_and_tails_stay_where_they_belong() {
        let scene = scene_of(
            "@startuml\npackage P {\n  interface \"Wide name of K\" as K <<inner stereo>>\n  component D\n  K -- D\n}\n@enduml\n",
        );
        let frame = &scene.nodes[0];
        let circle = frame
            .children
            .nodes
            .iter()
            .find(|n| n.item.shape == Shape::Lollipop)
            .expect("a circle");
        let words = lollipop_name(circle);
        assert!(
            words.y >= frame.rect.y && words.y + words.h <= frame.rect.y + frame.rect.h,
            "{words:?} in {:?}",
            frame.rect
        );
        let scene = ported_scene(
            "@startuml\nstack S {\n  component A\n  component X\n}\ncomponent B\nB --> A\n@enduml\n",
        );
        let stack = scene.nodes.iter().find(|n| n.item.name == "S").unwrap();
        let wall = stack.rect.x + shapes::WING;
        let inner = |node: &Placed| {
            node.children
                .nodes
                .iter()
                .map(|n| n.rect.x)
                .fold(f32::INFINITY, f32::min)
        };
        assert!(inner(stack) >= wall, "{} past {wall}", inner(stack));
        let svg = crate::render("@startuml\nfolder D\n@enduml\n").unwrap();
        assert!(!svg.contains("L51.5,") && !svg.contains("L50,22"), "{svg}");
        let svg = crate::render(
            "@startuml\nskinparam roundCorner 40\nstack \"one\\ntwo\\nthree\\nfour\" as S\n@enduml\n",
        )
        .unwrap();
        let at = svg.find("<path d=\"M").unwrap() + "<path d=\"M".len();
        let x: f32 = svg[at..at + svg[at..].find(',').unwrap()].parse().unwrap();
        assert!(x >= -0.01, "the left wing stays in the picture: {svg}");
        // A storage as narrow as its round ends draws no side of no length.
        let svg = crate::render("@startuml\nstorage S\n@enduml\n").unwrap();
        let path = &svg[svg.find("<path d=\"").unwrap() + 9..];
        let d = &path[..path.find('"').unwrap()];
        assert!(d.matches('A').count() == 4 && !d.contains(" L"), "{d}");
    }

    /// The component's name keeps off the line of a port under it.
    #[test]
    fn a_component_s_name_keeps_off_its_ports_lines() {
        let mut scene = ported_scene(
            "@startuml\ncomponent C {\n  portin p1\n  portout p2\n}\np1 --> p2\n@enduml\n",
        );
        let mut wires = Vec::new();
        every_wire(&mut scene, &mut |points| wires.push(points.clone()));
        let frame = scene.nodes.iter().find(|n| n.item.name == "C").unwrap();
        let (area, _) = text_area(frame);
        let w = header_width(frame);
        let (x0, x1) = (area.x + (area.w - w) / 2.0, area.x + (area.w + w) / 2.0);
        for points in &wires {
            for pair in points.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if (a.0 - b.0).abs() < 0.5 {
                    assert!(
                        a.0 < x0 - 1.0 || a.0 > x1 + 1.0,
                        "{a:?} through the name {x0}..{x1}"
                    );
                }
            }
        }
    }

    /// Found in review (2026-11-30): PlantUML draws a circle beside its
    /// package also where the package stands in another or opens; the
    /// layout would lay it into the next rank, so it is left to PlantUML.
    /// Written beside the package, in the same container, it is drawn.
    #[test]
    fn a_circle_stands_beside_its_package_or_is_left_to_plantuml() {
        for (source, why) in [
            (
                "@startuml\npackage Outer {\n  package Inner {\n    class A\n  }\n}\nInner -() c\n@enduml\n",
                "in another package",
            ),
            (
                "@startuml\npackage N {\n  class A\n}\nN -() c\nA --> X\n@enduml\n",
                "that opens",
            ),
        ] {
            let err = crate::render(source).unwrap_err();
            assert!(err.reason.contains(why), "{source}: {err:?}");
        }
        let scene = scene_of(
            "@startuml\npackage Outer {\n  package Inner {\n    class A\n  }\n  Inner -() c\n}\n@enduml\n",
        );
        let outer = &scene.nodes[0].children;
        let inner = outer.nodes.iter().find(|n| n.item.name == "Inner").unwrap();
        let circle = outer
            .nodes
            .iter()
            .find(|n| n.item.shape == Shape::Lollipop)
            .unwrap();
        assert!(circle.rect.x > inner.rect.x + inner.rect.w, "beside it");
    }

    /// A container laid out on its own grows around the notes of what it
    /// holds; a note's dashed line to a use case ends on its ellipse.
    #[test]
    fn a_container_holds_its_notes_and_ties_end_on_what_is_drawn() {
        let scene = scene_of(
            "@startuml\npackage P {\n  class A\n  note right of A\n    one\n    two\n    three\n    four\n    five\n  end note\n}\nclass Q\nP --> Q\n@enduml\n",
        );
        let package = scene.nodes.iter().find(|n| n.item.name == "P").unwrap();
        let note = &package.children.notes[0];
        let r = package.rect;
        assert!(
            note.x >= r.x
                && note.y >= r.y
                && note.x + note.w <= r.x + r.w
                && note.y + note.h <= r.y + r.h,
            "{note:?} in {r:?}"
        );
        let svg = crate::render(
            "@startuml\n:A1:\n:A2:\n:A3:\n(Use the application) as U\nA1 --> U\nA2 --> U\nA3 --> U\nnote top of U : over the use case\n@enduml\n",
        )
        .unwrap();
        let use_case = scene_of(
            "@startuml\n:A1:\n:A2:\n:A3:\n(Use the application) as U\nA1 --> U\nA2 --> U\nA3 --> U\nnote top of U : over the use case\n@enduml\n",
        );
        let ellipse = use_case
            .nodes
            .iter()
            .find(|n| n.item.shape == Shape::UseCase)
            .unwrap()
            .rect;
        let (cx, cy) = (ellipse.x + ellipse.w / 2.0, ellipse.y + ellipse.h / 2.0);
        // The note's part: its dashed line, or its tail, ends on the ellipse.
        let part = &svg[svg
            .find("class=\"note-usecase-U-top-1\"")
            .expect("the note's part")..];
        let part = &part[..part.find("</g>").expect("its end")];
        let numbers: Vec<f32> = part
            .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter_map(|n| n.parse().ok())
            .collect();
        let touches = numbers.windows(2).any(|p| {
            let on = ((p[0] - cx) / (ellipse.w / 2.0)).powi(2)
                + ((p[1] - cy) / (ellipse.h / 2.0)).powi(2);
            (on - 1.0).abs() < 0.03
        });
        assert!(touches, "{part}");
    }

    /// A note along the flow has room of its own between the ranks: on
    /// no box and on no line, in a container too, and when the flow runs
    /// across.
    #[test]
    fn a_note_along_the_flow_has_room_of_its_own() {
        fn gather(scene: &Scene, boxes: &mut Vec<Rect>, notes: &mut Vec<Rect>) {
            for node in &scene.nodes {
                if !node.item.composite {
                    boxes.push(node.rect);
                }
                gather(&node.children, boxes, notes);
            }
            notes.extend(scene.notes.iter().map(|n| Rect {
                x: n.x,
                y: n.y,
                w: n.w,
                h: n.h,
            }));
        }
        for source in [
            "class A\nclass B\nA --> B\nnote bottom of A : under A",
            "package P {\n  class A\n  note bottom of A : under A\n}\nclass B\nA --> B",
            "class A\nclass B\nA -[hidden]--> B\nnote bottom of A : under A",
            "left to right direction\n[A] --> [B]\nnote right of A : beside A",
        ] {
            let scene = scene_of(&format!("@startuml\n{source}\n@enduml\n"));
            let (mut boxes, mut notes) = (Vec::new(), Vec::new());
            gather(&scene, &mut boxes, &mut notes);
            let [note] = notes.as_slice() else {
                panic!("{source}: one note, {notes:?}");
            };
            for rect in &boxes {
                assert!(
                    !crate::sheet::overlap(*note, *rect),
                    "{source}: {note:?} on {rect:?}"
                );
            }
            for wire in scene.every_wire() {
                if wire.look.hidden {
                    continue;
                }
                for pair in wire.points.windows(2) {
                    assert!(
                        !crate::sheet::crosses(pair[0], pair[1], *note),
                        "{source}: {pair:?} through {note:?}"
                    );
                }
            }
        }
    }

    /// Words in brackets (`node n [ … ]`) stand at the box's left, tied
    /// to their lines, their rules from edge to edge, as in a cloud, a
    /// queue and a person; in a use case in its middle; in a folder's
    /// body under an empty tab, in a package's in its middle under a tab
    /// with its name.
    #[test]
    fn words_in_brackets_stand_at_the_left_with_rules_across() {
        let source = "@startuml\n[A]\nnode n [\nfirst\n----\nsecond line\n]\nusecase u [\nfirst\n----\nsecond\n]\nfolder f [\nfirst\n]\ncard k [\nfirst\n]\npackage p [\nfirst\n]\ncloud c [\nfirst\n]\nqueue q [\nfirst\n]\nperson s [\nfirst\n]\n@enduml\n";
        let scene = scene_of(source);
        let item = |key: &str| {
            let node = scene.nodes.iter().find(|n| n.item.name == key).unwrap();
            (&node.item, node.rect)
        };
        let (node, rect) = item("n");
        assert!(node.across && matches!(node.rows[0], Row::Left(_)));
        let (use_case, _) = item("u");
        assert!(!use_case.across && matches!(use_case.rows[0], Row::Center(_)));
        let (folder, _) = item("f");
        assert_eq!(folder.body, 1);
        assert!(matches!(folder.rows[0], Row::Space(_)) && matches!(folder.rows[1], Row::Left(_)));
        let (package, _) = item("p");
        assert_eq!(package.body, 1);
        assert!(package.across);
        assert!(matches!(&package.rows[0], Row::Center(name) if name.width > 0.0));
        assert!(matches!(package.rows[1], Row::Center(_)));
        for key in ["c", "q", "s"] {
            let (round, _) = item(key);
            assert!(
                round.across && matches!(round.rows[0], Row::Left(_)),
                "{key}"
            );
        }
        // The rule reaches the node's front face from edge to edge.
        let svg = crate::render(source).unwrap();
        let rule = format!("<path d=\"M{} ", crate::svg::n(rect.x));
        let end = format!("H{}\"", crate::svg::n(rect.x + rect.w - DEPTH));
        assert!(
            svg.match_indices(&rule).any(|(at, _)| {
                let tag = &svg[at..at + svg[at..].find('>').unwrap()];
                tag.contains(&end)
            }),
            "{rule} … {end}: {svg}"
        );
        // Its words are tied to the lines that write them, from the first.
        let (_, map) = draw_mapped(&match crate::parse(source).unwrap() {
            crate::Diagram::Structure(d) => d,
            _ => panic!("a structure diagram"),
        })
        .unwrap();
        assert!(
            map.tied.iter().any(|tie| tie.line == 3 && tie.span == 3),
            "{:?}",
            map.tied
        );
        // A card has no rule under its name, as PlantUML 1.2026 draws it:
        // as high as a rectangle of the same name.
        let (card, _) = item("k");
        assert!(card.across);
        let height = |kind: &str| {
            let scene = scene_of(&format!("@startuml\n[A]\n{kind} first\n@enduml\n"));
            scene
                .nodes
                .iter()
                .find(|n| n.item.name == "first")
                .unwrap()
                .rect
                .h
        };
        assert_eq!(height("card"), height("rectangle"));
    }

    /// A use case's ellipse grows until words of several lines lie inside
    /// it at their corners too; a name of one line leaves it as it was.
    #[test]
    fn an_ellipse_holds_words_of_several_lines() {
        let scene = scene_of(
            "@startuml\nusecase UC1 as \"You can use\nseveral lines to define your usecase.\nYou can also use separators.\n--\nSeveral separators are possible.\"\nusecase Short\n@enduml\n",
        );
        let of = |key: &str| scene.nodes.iter().find(|n| n.item.name == key).unwrap();
        let wide = of("UC1");
        let (w, h) = (
            wide.item.rows.iter().map(Row::width).fold(0.0, f32::max),
            wide.item.rows.iter().map(Row::height).sum::<f32>(),
        );
        let corner = (w / wide.rect.w).powi(2) + (h / wide.rect.h).powi(2);
        assert!(corner <= 1.001, "{corner}: {w}x{h} in {:?}", wide.rect);
        let short = of("Short");
        assert_eq!(short.rect.h, 40.0);
    }

    /// A database's words stand under its cap, whose lower arc lies two
    /// caps down: its name, and what it holds.
    #[test]
    fn a_database_s_words_stand_under_its_cap() {
        let source = "@startuml\n[X]\ndatabase MySql\ndatabase Outer {\n  [In]\n}\ndatabase {\n  [U]\n}\n@enduml\n";
        let scene = scene_of(source);
        let of = |key: &str| scene.nodes.iter().find(|n| n.item.name == key).unwrap();
        // The name of a database alone: between the caps.
        let alone = of("MySql");
        let (area, _) = text_area(alone);
        assert_eq!(area.y, alone.rect.y + 2.0 * CAP);
        let words: f32 = alone.item.rows.iter().map(Row::height).sum();
        assert!(area.h >= words + 2.0 * PAD_Y - 0.01, "{area:?} {words}");
        // What a database holds starts under the arc, named or not.
        for node in scene.nodes.iter().filter(|n| n.item.composite) {
            let inner = &node.children.nodes[0];
            assert!(
                inner.rect.y >= node.rect.y + 2.0 * CAP + PAD_Y - 0.01,
                "{:?} in {:?}",
                inner.rect,
                node.rect
            );
        }
    }

    /// A gradient is kept as written under a look (its id ends in
    /// `-read`) only where the box's own words were made to read on both
    /// its ends: not on a box that holds others, whose words were not
    /// measured, nor a gradient of the skin's, nor one no words read on.
    #[test]
    fn a_gradient_its_words_read_on_says_so() {
        let read = |body: &str| {
            crate::render(&format!("@startuml\n{body}\n@enduml\n"))
                .unwrap()
                .contains("-read\"")
        };
        assert!(read("class A #pink/lightyellow"));
        assert!(read("class H #header:pink/lightblue {\n  x\n}"));
        assert!(!read("rectangle R #pink/lightyellow {\n  [A]\n}"));
        assert!(!read(
            "skinparam classBackgroundColor #pink/lightyellow\nclass A"
        ));
        assert!(!read("[C] #black/white"));
        // A skinparam's font color on a skinparam's gradient stays as
        // written, as in PlantUML.
        let svg = crate::render(
            "@startuml\nskinparam classBackgroundColor #pink/lightyellow\nskinparam classFontColor red\nclass A\n@enduml\n",
        )
        .unwrap();
        assert!(svg.contains("#FF0000"), "{svg}");
    }

    /// In the sketch look a header's band keeps off the border, which
    /// wanders: three units, where it lies half the border's width in.
    #[test]
    fn a_sketched_header_band_keeps_off_the_border() {
        const BAND: &str = "omaspec-gradient-ffc0cb-add8e6-falling-";
        // The band's gradient is named by where it lies: x, y, w, h.
        let top = |body: &str| -> f32 {
            let svg = crate::render(&format!("@startuml\n{body}\n@enduml\n")).unwrap();
            let rest = &svg[svg.find(BAND).unwrap() + BAND.len()..];
            let place = &rest[..rest.find('"').unwrap()];
            place.split('-').nth(1).unwrap().parse().unwrap()
        };
        let class = "class H #header:pink/lightblue {\n  x\n}";
        let (plain, sketched) = (
            top(class),
            top(&format!("skinparam handwritten true\n{class}")),
        );
        assert!(plain < 1.0, "{plain}");
        assert!(sketched >= plain + 2.0, "{plain} {sketched}");
    }

    /// The lines into a use case share its side in the order of their
    /// other ends, each ending on the ellipse, not all in its middle
    /// (docs/adr/0012).
    #[test]
    fn the_lines_of_a_use_case_share_its_ellipse() {
        let scene = scene_of(
            "@startuml\n:A:\n:B:\n:C:\n(Use the application)\nA --> (Use the application)\nB --> (Use the application)\nC --> (Use the application)\n@enduml\n",
        );
        let ellipse = scene
            .nodes
            .iter()
            .find(|node| node.item.shape == Shape::UseCase)
            .unwrap()
            .rect;
        let (cx, cy) = (ellipse.x + ellipse.w / 2.0, ellipse.y + ellipse.h / 2.0);
        let mut ends: Vec<(f32, f32)> = scene
            .edges
            .iter()
            .map(|edge| *edge.points.last().unwrap())
            .collect();
        ends.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(ends.len(), 3);
        // Apart along the side, around its middle.
        assert!(
            ends[1].0 - ends[0].0 >= 15.0 && ends[2].0 - ends[1].0 >= 15.0,
            "{ends:?}"
        );
        assert!((ends[1].0 - cx).abs() < 0.5, "{ends:?}");
        for (x, y) in ends {
            // On the outline: the ellipse's own equation holds.
            let on =
                ((x - cx) / (ellipse.w / 2.0)).powi(2) + ((y - cy) / (ellipse.h / 2.0)).powi(2);
            assert!((on - 1.0).abs() < 0.02, "({x}, {y}) on {ellipse:?}: {on}");
        }
        // In the order of the actors: no line crosses another there.
        let from_left = |edge: &&PlacedEdge| edge.points[0].0;
        let first = scene
            .edges
            .iter()
            .min_by(|a, b| from_left(a).total_cmp(&from_left(b)));
        let last = scene
            .edges
            .iter()
            .max_by(|a, b| from_left(a).total_cmp(&from_left(b)));
        assert!(
            first.unwrap().points.last().unwrap().0 < last.unwrap().points.last().unwrap().0,
            "{:?}",
            scene.edges.iter().map(|e| &e.points).collect::<Vec<_>>()
        );
        // Two lines whose points before the use case lie on one another
        // (both run two ranks down to it) keep the order of their boxes.
        let scene = scene_of(
            "@startuml\n:Main Admin: as Admin\n(Use)\nUser -> (Start)\nUser --> (Use)\nAdmin ---> (Use)\n@enduml\n",
        );
        let end_of = |from_x: f32| {
            scene
                .edges
                .iter()
                .filter(|edge| edge.points.len() > 1)
                .min_by(|a, b| {
                    (a.points[0].0 - from_x)
                        .abs()
                        .total_cmp(&(b.points[0].0 - from_x).abs())
                })
                .map(|edge| *edge.points.last().unwrap())
                .unwrap()
        };
        let actor = |key: &str| {
            let node = scene
                .nodes
                .iter()
                .find(|node| node.item.name == key)
                .unwrap();
            node.rect.x + node.rect.w / 2.0
        };
        let (admin, user) = (actor("Admin"), actor("User"));
        assert_eq!(admin < user, end_of(admin).0 < end_of(user).0);
    }

    #[test]
    fn a_loop_s_multiplicities_stand_outside_it() {
        let svg = crate::render(
            "@startuml\nclass Usuario\nUsuario \"1\" -- \"0..*\" Usuario : supervisa >\n@enduml\n",
        )
        .unwrap();
        // The baseline of each word, and the middle of the box's side.
        let baseline = |word: &str| -> f32 {
            let at = svg.find(&format!(">{word}</tspan>")).expect("the word");
            let tag = &svg[svg[..at].rfind("<tspan").unwrap()..at];
            let y = tag.split("y=\"").nth(1).unwrap().split('"').next().unwrap();
            y.parse().unwrap()
        };
        let rect = &svg[svg.find("<rect").unwrap()..];
        let number = |name: &str| -> f32 {
            let value = rect.split(&format!(" {name}=\"")).nth(1).unwrap();
            value.split('"').next().unwrap().parse().unwrap()
        };
        let middle = number("y") + number("height") / 2.0;
        // Over the run that leaves, under the one that arrives (its
        // figures, 12 high, rise 8 over their baseline): neither between
        // the two.
        assert!(baseline("1") < middle - 9.0, "{svg}");
        assert!(baseline("0..*") - 8.0 > middle + 9.0, "{svg}");
    }

    #[test]
    fn a_hidden_line_is_laid_out_and_not_drawn() {
        let shown = crate::render("rectangle a\nrectangle b\na --> b : seen\n").unwrap();
        let hidden = crate::render("rectangle a\nrectangle b\na -[hidden]-> b : unseen\n").unwrap();
        assert!(shown.contains("seen") && !hidden.contains("unseen"));
        // The line and its head are gone: only the two boxes are left.
        let shapes = |svg: &str| svg.matches("<p").count() + svg.matches("<line").count();
        assert!(shapes(&shown) >= shapes(&hidden) + 2, "{hidden}");
        // The two boxes stand as with the line: one under the other.
        let scene = scene_of("rectangle a\nrectangle b\na -[hidden]-> b\n");
        assert!(scene.nodes[1].rect.y > scene.nodes[0].rect.y + scene.nodes[0].rect.h);
        // Held to the right of the first, and beside it: no line joins it
        // to anything, and it does not drift from its neighbor.
        let scene = scene_of(
            "rectangle a\nrectangle b\nrectangle c\nrectangle wide_one_below\na --> b\nb --> wide_one_below\na -[hidden]right- c\n",
        );
        let (a, c) = (scene.nodes[0].rect, scene.nodes[2].rect);
        assert!((a.y - c.y).abs() < 0.5, "one rank");
        assert!(c.x > a.x + a.w && c.x - (a.x + a.w) < 80.0, "{a:?} {c:?}");
    }

    #[test]
    fn a_title_and_its_list_start_at_the_left_when_the_skin_says_so() {
        let source = "skinparam defaultTextAlignment left\nrectangle \"Title\\n* a long item of the list\" as r\n";
        let svg = crate::render(source).unwrap();
        let xs: Vec<&str> = svg
            .split("<tspan x=\"")
            .skip(1)
            .map(|rest| rest.split('"').next().unwrap())
            .collect();
        assert_eq!(xs.len(), 2, "{svg}");
        assert_eq!(xs[0], xs[1], "both lines start at one edge: {svg}");
    }

    #[test]
    fn a_class_stays_inside_its_package() {
        let scene = scene_of("@startuml\npackage shop {\n  class Book\n}\n@enduml\n");
        let shop = &scene.nodes[0];
        assert!(shop.item.composite);
        let book = &shop.children.nodes[0];
        assert!(book.rect.x + 0.1 >= shop.rect.x);
        assert!(book.rect.y + 0.1 >= shop.rect.y);
        assert!(book.rect.x + book.rect.w <= shop.rect.x + shop.rect.w + 0.5);
        assert!(book.rect.y + book.rect.h <= shop.rect.y + shop.rect.h + 0.5);
    }

    #[test]
    fn a_multiplicity_keeps_off_a_package_border() {
        // Shelf below the package: beside the line where it leaves the
        // package, `many` sat on the package's border.
        let scene = scene_of(
            "@startuml\npackage catalog {\n  class Book\n}\nclass Shelf\nShelf o-- \"many\" Book\nBook --> Shelf\n@enduml\n",
        );
        let around = containers(&scene);
        assert_eq!(around.len(), 1);
        let edge = scene
            .edges
            .iter()
            .find(|edge| !edge.look.to_card.is_empty())
            .unwrap();
        let on = |cards: Vec<Rect>| cards.iter().any(|&card| on_border(around[0], card));
        assert!(on(card_rects(edge, &[]).collect()), "no longer a case");
        let cards: Vec<Rect> = card_rects(edge, &around).collect();
        assert_eq!(cards.len(), 1);
        assert!(!on(cards));
    }

    /// An interface's name is italic, as an abstract class's, a
    /// protocol's not; an object's name is not underlined: as PlantUML
    /// writes them.
    #[test]
    fn an_interface_s_name_is_italic() {
        let svg = crate::render(
            "@startuml\ninterface Shape\nprotocol Talk\nabstract class Base\nclass Plain\nobject thing\n@enduml\n",
        )
        .unwrap();
        for (name, italic) in [
            ("Shape", true),
            ("Talk", false),
            ("Base", true),
            ("Plain", false),
            ("thing", false),
        ] {
            let end = svg
                .find(&format!(">{name}</tspan>"))
                .unwrap_or_else(|| panic!("{name}: {svg}"));
            let tag = &svg[svg[..end].rfind("<tspan").unwrap()..end];
            assert_eq!(tag.contains("italic"), italic, "{name}: {tag}");
        }
        assert!(!svg.contains("underline"), "{svg}");
    }

    /// Found in review (2026-12-01): a container with nothing in it was
    /// drawn open, under a border of 1 and its name bold; PlantUML draws
    /// it as a box. One that holds a note alone is open.
    #[test]
    fn an_empty_container_is_a_box() {
        let svg = crate::render(
            "@startuml\npackage \"Future work\" {\n}\nnode N {\n}\nrectangle R {\n}\n@enduml\n",
        )
        .unwrap();
        // The boxes, not the line under a tab.
        let shapes: String = svg
            .split('<')
            .filter(|tag| !tag.starts_with("line"))
            .collect::<Vec<_>>()
            .join("<");
        assert!(
            !shapes.contains("fill=\"none\"")
                && !shapes.contains("stroke-width=\"1\"")
                && !shapes.contains("stroke-width=\"1.5\""),
            "{svg}"
        );
        let end = svg.find(">N</tspan>").unwrap();
        assert!(!svg[svg[..end].rfind("<tspan").unwrap()..end].contains("bold"));
        let svg = crate::render("@startuml\npackage P {\n  note \"x\" as N\n}\n@enduml\n").unwrap();
        assert!(svg.contains("stroke-width=\"1.5\""), "{svg}");
    }

    #[test]
    fn a_line_out_of_a_package_is_drawn() {
        let (_, lines) = crate::source::body(
            // Square, so its outline is a polygon to read.
            "@startuml\nskinparam roundCorner 0\npackage shop {\n  class Book\n}\nclass Shelf\nShelf --> Book\n@enduml\n",
        )
        .unwrap();
        let diagram = parse(&lines).unwrap_or_else(|err| panic!("{err:?}"));
        let svg = draw(&diagram).unwrap_or_else(|err| panic!("{err:?}"));
        assert!(svg.contains("Book"), "{svg}");
        assert!(svg.contains("Shelf"), "{svg}");
        assert!(svg.contains("shop"), "{svg}");
        // The line, straight or turning in curves.
        assert!(svg.contains("<polyline") || svg.contains(" C"), "{svg}");
        let (x, w) = tspan(&svg, "shop");
        let outline = polygons(&svg)
            .into_iter()
            .find(|pts| tab_holds(pts, x, w))
            .expect("one outline around the name");
        let top = outline.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
        let tab_right = outline
            .iter()
            .filter(|p| (p.1 - top).abs() < 0.6)
            .map(|p| p.0)
            .fold(f32::NEG_INFINITY, f32::max);
        let tab_left = outline
            .iter()
            .filter(|p| (p.1 - top).abs() < 0.6)
            .map(|p| p.0)
            .fold(f32::INFINITY, f32::min);
        let full = outline
            .iter()
            .map(|p| p.0)
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), x| {
                (lo.min(x), hi.max(x))
            });
        assert!(
            tab_right - tab_left + 0.6 < full.1 - full.0,
            "the tab is the name, not the whole package"
        );
        // The tab's right side slants out onto the body, its foot on the
        // body's top.
        let step = outline
            .iter()
            .filter(|p| p.0 > tab_right + 0.6 && p.0 <= tab_right + SLANT + 0.6 && p.1 > top + 0.6)
            .map(|p| p.1)
            .fold(f32::INFINITY, f32::min);
        let body = outline
            .iter()
            .filter(|p| p.0 > tab_right + SLANT + 0.6)
            .map(|p| p.1)
            .fold(f32::INFINITY, f32::min);
        assert!(
            (step - body).abs() < 0.6,
            "the tab sits on the body: {step} vs {body}"
        );
    }

    /// The smart home of the gallery: lines from the rooms come into the
    /// hub from above, as the flow runs, past its name, and end on top of
    /// the box they go to.
    #[test]
    fn lines_into_a_container_come_in_from_above_past_its_name() {
        let source = include_str!("../../../../examples/gallery/smart-home.puml");
        let (_, lines) = crate::source::body(source).unwrap();
        let diagram = parse(&lines).unwrap();
        let scene = scene_of(source);
        let at = diagram.root.nodes.iter().position(|node| node.key == "Hub");
        let hub = &scene.nodes[at.expect("the hub")];
        assert!(hub.opened, "laid out with the rooms");
        let rules = hub.children.nodes[0].rect;
        let name = name_band(hub);
        let ends: Vec<&PlacedEdge> = scene
            .edges
            .iter()
            .filter(|edge| {
                edge.points
                    .last()
                    .is_some_and(|end| (end.1 - rules.y).abs() < 0.1)
            })
            .collect();
        assert_eq!(ends.len(), 4, "temperature, opened, rang, phone app");
        for edge in &scene.edges {
            for pair in edge.points.windows(2) {
                assert!(
                    !graph::route::cuts(name, pair[0], pair[1]),
                    "{:?} cuts the name {name:?}",
                    edge.points
                );
            }
        }
        let mut xs: Vec<f32> = ends
            .iter()
            .map(|edge| edge.points.last().unwrap().0)
            .collect();
        xs.sort_by(f32::total_cmp);
        // A line with a label keeps its own arrival.
        assert!(xs.windows(2).all(|pair| pair[1] - pair[0] > 4.0), "{xs:?}");
    }

    /// Two multiplicities into one box stay on their own arrivals. On one
    /// trunk the marks would cover each other: the placer knows only its
    /// own line.
    #[test]
    fn multiplicities_into_one_box_stay_apart() {
        let scene = scene_of(
            "@startuml\nclass A\nclass B\nclass C\nA --> \"1\" C\nB --> \"*\" C\n@enduml\n",
        );
        let ends: Vec<f32> = scene
            .edges
            .iter()
            .map(|edge| edge.points.last().unwrap().0)
            .collect();
        assert!(
            (ends[0] - ends[1]).abs() > 4.0,
            "each multiplicity keeps its arrival: {ends:?}"
        );
        let marks: Vec<Rect> = scene
            .edges
            .iter()
            .flat_map(|edge| card_rects(edge, &[]))
            .collect();
        assert_eq!(marks.len(), 2, "{marks:?}");
        let (a, b) = (marks[0], marks[1]);
        let overlaps = a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
        assert!(!overlaps, "{marks:?}");
    }

    /// An arrow, a triangle and a dependency into one box each keep their
    /// arrival: on one trunk the heads would cover each other. Lines that
    /// arrive alike still share one.
    #[test]
    fn lines_that_arrive_differently_stay_apart() {
        let ends = |source: &str| -> Vec<f32> {
            scene_of(source)
                .edges
                .iter()
                .map(|edge| edge.points.last().unwrap().0)
                .collect()
        };
        let mixed = ends(
            "@startuml\nclass A\nclass B\nclass D\nclass C\nA --> C\nB --|> C\nD ..> C\n@enduml\n",
        );
        let mut sorted = mixed.clone();
        sorted.sort_by(f32::total_cmp);
        assert!(
            sorted.windows(2).all(|pair| pair[1] - pair[0] > 4.0),
            "each head keeps its arrival: {mixed:?}"
        );
        let alike = ends(
            "@startuml\nclass A\nclass B\nclass D\nclass C\nA --> C\nB --> C\nD --> C\n@enduml\n",
        );
        assert!(
            alike.windows(2).all(|pair| (pair[1] - pair[0]).abs() < 0.5),
            "alike, they share a trunk: {alike:?}"
        );
    }

    /// Subclasses written parent first (`Shape <|-- Circle`) arrive at the
    /// parent as those written the other way round do: under a narrow box
    /// their five triangles lay on one another, and now share one trunk,
    /// across the flow too. A line with no head where it starts stays on
    /// its own.
    #[test]
    fn subclasses_written_parent_first_share_one_triangle() {
        let starts = |source: &str| -> Vec<(f32, f32)> {
            scene_of(source)
                .edges
                .iter()
                .map(|edge| edge.points[0])
                .collect()
        };
        let kinds = ["Circle", "Square", "Triangle", "Hexagon", "Line"];
        let body: String = kinds.iter().map(|k| format!("Shape <|-- {k}\n")).collect();
        for flow in ["", "left to right direction\n"] {
            let at = starts(&format!("@startuml\n{flow}class Shape\n{body}@enduml\n"));
            assert!(
                at.windows(2).all(|pair| (pair[1].0 - pair[0].0).abs()
                    + (pair[1].1 - pair[0].1).abs()
                    < 0.5),
                "{flow}one trunk: {at:?}"
            );
        }
        let plain: String = kinds.iter().map(|k| format!("Shape -- {k}\n")).collect();
        let at = starts(&format!("@startuml\nclass Shape\n{plain}@enduml\n"));
        let mut across: Vec<f32> = at.iter().map(|point| point.0).collect();
        across.sort_by(f32::total_cmp);
        across.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        assert_eq!(across.len(), kinds.len(), "each plain line its own: {at:?}");
    }

    /// As Graphviz ranks clusters: a package moves down only as far as its
    /// lines ask, so two can share ranks side by side.
    #[test]
    fn packages_share_the_ranks_of_the_page() {
        let scene = scene_of(
            "@startuml\npackage Members {\n  class Member\n  class Level\n  Member --> Level\n}\npackage Lending {\n  class Loan\n}\nMember --> Loan\n@enduml\n",
        );
        let (members, lending) = (&scene.nodes[0], &scene.nodes[1]);
        let (level, loan) = (
            members.children.nodes[1].rect,
            lending.children.nodes[0].rect,
        );
        assert!((level.y - loan.y).abs() < 0.5, "{level:?} {loan:?}");
        let (a, b) = (members.rect, lending.rect);
        assert!(
            a.x + a.w <= b.x + 0.5 || b.x + b.w <= a.x + 0.5,
            "{a:?} {b:?}"
        );
    }

    #[test]
    fn an_interface_keeps_the_word_from_its_line() {
        let svg = draw(
            &parse(
                &crate::source::body("@startuml\ninterface Sellable\n@enduml\n")
                    .unwrap()
                    .1,
            )
            .unwrap(),
        )
        .unwrap();
        assert!(svg.contains("interface"), "{svg}");
        assert!(svg.contains("Sellable"), "{svg}");
    }

    fn tspan(svg: &str, word: &str) -> (f32, f32) {
        let at = svg.find(&format!(">{word}</tspan>")).expect(word);
        let start = svg[..at].rfind("<tspan ").expect("tspan");
        let tag = &svg[start..at];
        (attr(tag, "x"), attr(tag, "textLength"))
    }

    /// The top edge of `pts` covers the run from `x` over `w`.
    fn tab_holds(pts: &[(f32, f32)], x: f32, w: f32) -> bool {
        let top = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
        let mut left = f32::INFINITY;
        let mut right = f32::NEG_INFINITY;
        for p in pts.iter().filter(|p| (p.1 - top).abs() < 0.6) {
            left = left.min(p.0);
            right = right.max(p.0);
        }
        left <= x + 0.6 && right + 0.6 >= x + w
    }

    fn polygons(svg: &str) -> Vec<Vec<(f32, f32)>> {
        svg.match_indices("<polygon ")
            .map(|(at, _)| {
                let tag = &svg[at..svg[at..].find('>').map(|end| at + end).unwrap()];
                let key = "points=\"";
                let start = tag.find(key).expect("points") + key.len();
                tag[start..]
                    .split('"')
                    .next()
                    .unwrap()
                    .split_whitespace()
                    .map(|pair| {
                        let (x, y) = pair.split_once(',').unwrap();
                        (x.parse().unwrap(), y.parse().unwrap())
                    })
                    .collect()
            })
            .collect()
    }

    fn attr(tag: &str, name: &str) -> f32 {
        let key = format!("{name}=\"");
        let at = tag.find(&key).unwrap_or_else(|| panic!("{name} in {tag}"));
        tag[at + key.len()..]
            .split('"')
            .next()
            .unwrap()
            .parse()
            .unwrap()
    }

    /// A line's path carries its id, in the lines' group; its heads and
    /// its words carry its class (docs/adr/0037).
    #[test]
    fn a_line_carries_its_id() {
        let svg = crate::render("@startuml\nclass A\nclass B\nA --> B : uses\nA -- B\n@enduml\n")
            .unwrap();
        let lines_at = svg.find(r#"<g id="lines">"#).unwrap();
        let lines = &svg[lines_at..lines_at + crate::svg::group_length(&svg[lines_at..]).unwrap()];
        for name in ["link-A-B-uses", "link-A-B"] {
            let own = format!(r#"<g class="{name}" id="{name}">"#);
            let at = lines
                .find(&own)
                .unwrap_or_else(|| panic!("{name}: {lines}"));
            let drawn = &lines[at + own.len()..];
            assert!(
                drawn.starts_with("<path") || drawn.starts_with("<polyline"),
                "{name}: {lines}"
            );
            assert_eq!(svg.matches(&format!(r#"id="{name}""#)).count(), 1, "{name}");
        }
        // Its head and its words: the class alone.
        assert!(
            svg.matches(r#"<g class="link-A-B-uses">"#).count() >= 2,
            "{svg}"
        );
    }
}
