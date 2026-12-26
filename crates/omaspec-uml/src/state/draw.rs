//! Draws a state diagram, top to bottom or left to right. A nested state a
//! transition runs into from outside is laid out with the container
//! around it ([`open`]); any other is laid out on its own and becomes a
//! box around its children's layout. Notes are placed afterwards, in
//! screen space, so "right of" stays on the right, and they do not change
//! the box the parent measured.
//!
//! Concurrent regions are laid out one by one and stacked, a dashed line
//! between two. A transition into a state laid out on its own is ranked
//! in the container that holds both ends, as if it joined the boxes there,
//! and routed around everything once the whole diagram is placed.

use super::skin::Skin;
use super::{Container, Dash, Diagram, Direction, Kind, Node, Side, Transition};
use crate::Declined;
use crate::annotations::Annotations;
use crate::color::{self, Color, Paint};
use crate::graph::{self, Rect};
use crate::map::{Map, Route, Shape, Spot};
use crate::sheet::GAP as NOTE_GAP;
use crate::svg::{Align, Canvas, Layer, Stroke, n};
use crate::text::{self, Block, Family, Font};

mod actions;
#[cfg(test)]
mod bars;
mod choices;
mod data;
mod names;
mod nest;
mod open;
mod points;
#[cfg(test)]
mod tests;

use names::Names;
pub use nest::label_by_hand;
use nest::{arrows, fill_regions, lay_by_hand, layout_regions, link_crossings, separators, wires};
use open::layout_open;

/// Space around the drawing.
const MARGIN: f32 = 10.0;
/// Inside a state's box, left and right of the name.
const PAD_X: f32 = 14.0;
/// Inside a state's box, above and below the name.
const PAD_Y: f32 = 8.0;
const MIN_W: f32 = 40.0;
const MIN_H: f32 = 28.0;
/// Inside a nested state's frame.
const COMP_PAD: f32 = 12.0;
/// Between a nested state's title and its children.
const COMP_GAP: f32 = 8.0;
/// Above a nested state's title and below it, down to the line under it.
/// The words stand in the middle of their band as the eye has it: a line
/// of text has more room above its letters than below.
const HEAD_TOP: f32 = 8.0;
const HEAD_FOOT: f32 = 11.0;
const START: f32 = 22.0;
const END: f32 = 26.0;
/// A fork or join, long side then short side. The long side crosses the flow.
const BAR_LONG: f32 = 80.0;
const BAR_SHORT: f32 = 8.0;
/// A choice's diamond, as PlantUML draws it: its name is not written in
/// it, a name being mostly what the source calls it by.
const CHOICE: f32 = 24.0;
/// The room a choice takes in the layout: that of a larger diamond, so
/// the lines keep as clear of it as of one with words ([`choices`]).
const CHOICE_ROOM: f32 = 34.0;
const NOTE_PAD: f32 = 6.0;
/// Arrow heads, the same size as on an activity diagram.
const HEAD_LENGTH: f32 = 10.0;
/// How far a composite state's fill steps toward the paper.
const FRAME_LIGHT: f32 = 0.7;
/// The tab of a folder, as PlantUML draws a partition of the old activity
/// syntax: the room left of its name and right of it, above and below it,
/// and how far its slant runs down to the box.
const FOLDER: (f32, f32, f32, f32) = (4.0, 2.0, 3.0, 7.0);
const HEAD_HALF: f32 = 4.0;

pub fn draw(diagram: &Diagram) -> Result<String, Declined> {
    draw_mapped(diagram).map(|(svg, _)| svg)
}

/// The SVG, and where its states and transitions are in it.
pub fn draw_mapped(diagram: &Diagram) -> Result<(String, Map), Declined> {
    let mut skin = match diagram.activity {
        true => Skin::from_activity_params(&diagram.frame.skinparams)?,
        false => Skin::from_params(&diagram.frame.skinparams)?,
    };
    skin.choice_words |= diagram.mermaid;
    let mut canvas = Canvas::new(&skin.font_name, skin.monochrome);
    canvas.page_gradient(skin.page_gradient);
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
    let mut scene = layout_container(&diagram.root, &skin, family, true)?;
    // Points on their borders; the lines between boxes at them laid anew.
    points::onto_borders(&diagram.root, &mut scene);
    link_crossings(&diagram.root, &mut scene, &skin, family)?;
    let arrows = arrows(&diagram.root);
    let misses = lay_by_hand(&arrows, &mut scene, &diagram.frame.by_hand);
    link_notes(&diagram.root, &mut scene, &skin, family)?;
    choices::reach(&diagram.root, &mut scene);
    if skin.polyline && diagram.frame.by_hand.is_empty() {
        scene.apply_polyline();
    }
    // The names of points, then room above for any that stand out over
    // the top, and for notes over the top state, so none reaches the
    // title.
    points::place_names(&diagram.root, &mut scene);
    let down = annotations.top() + points::rise(&scene).max(scene.rise());
    scene.offset(0.0, down);
    points::lower_names(&mut scene, down);
    // Every part by its name from the source (docs/adr/0037).
    let names = Names::of(&diagram.root);
    paint(&mut canvas, &skin, &diagram.root, &scene, &names);
    annotations.draw(&mut canvas);
    let mut map = Map::default();
    chart(
        &diagram.root,
        &scene,
        None,
        (skin.round, skin.curve),
        (&mut Vec::new(), &names),
        &mut map,
    );
    map.wires = wires(&arrows, &scene, &diagram.frame.by_hand, &skin, &names);
    map.places = nest::places(&diagram.root, &scene, &diagram.frame.held);
    map.quiet = choices::names(&diagram.root);
    notes_inside(&scene, &names, &mut map.inside);
    map.misses = misses;
    map.misses.extend(crate::hand::said(
        &diagram.frame.held,
        &diagram.frame.unplaced,
        &scene.all_unheld(),
    ));
    map.misses.sort();
    let map = canvas.place(map, MARGIN);
    Ok((canvas.finish(MARGIN, skin.background), map))
}

/// Puts the states and transitions of `container`, laid out as `scene`
/// and held by the state named `parent`, on `map`. The scene holds the
/// container's nodes in their order, and its edges, then its crossings.
/// `round` is how round the states are and how far the lines curve.
fn chart(
    container: &Container,
    scene: &Scene,
    parent: Option<&str>,
    (round, curve): (f32, f32),
    (path, names): (&mut Vec<usize>, &Names),
    map: &mut Map,
) {
    for (index, (node, placed)) in container.nodes.iter().zip(&scene.nodes).enumerate() {
        path.push(index);
        chart_node(node, placed, parent, (round, curve), (path, names), map);
        path.pop();
    }
    let arrows = container
        .edges
        .iter()
        .chain(container.crossings.iter().map(|c| &c.arrow));
    for (arrow, edge) in arrows.zip(&scene.edges) {
        if hidden(edge) {
            continue;
        }
        map.transitions.push(Route {
            line: arrow.line,
            points: drawn_route(&edge.points, curve),
        });
    }
}

/// Puts the state `node`, placed as `placed` at `path` in the scene's
/// tree, on `map`, and what it holds.
fn chart_node(
    node: &super::Node,
    placed: &Placed,
    parent: Option<&str>,
    (round, curve): (f32, f32),
    (path, names): (&mut Vec<usize>, &Names),
    map: &mut Map,
) {
    let shape = match node.kind {
        // Words and data beside the machine, no place of it.
        Kind::Note | Kind::Data => return,
        Kind::State => Shape::State,
        Kind::Start => Shape::Start,
        Kind::End => Shape::End,
        Kind::Choice => Shape::Choice,
        Kind::Fork | Kind::Join => Shape::Bar,
        Kind::History | Kind::DeepHistory => Shape::History,
        Kind::Entry | Kind::Exit => Shape::Point,
        Kind::Region => {
            chart(
                &node.children,
                &placed.children,
                parent,
                (round, curve),
                (path, names),
                map,
            );
            return;
        }
    };
    let rect = placed.rect;
    let radius = match shape {
        Shape::State => round.min(rect.w / 2.0).min(rect.h / 2.0),
        Shape::Start | Shape::End | Shape::History => rect.w.min(rect.h) / 2.0,
        Shape::Bar => 2.0,
        Shape::Choice => 0.0,
        Shape::Point => match node.point() {
            Some(super::Point::Circle) => rect.w.min(rect.h) / 2.0,
            _ => 0.0,
        },
    };
    map.states.push(Spot {
        name: node.key.clone(),
        shape,
        line: node.line,
        parent: parent.map(str::to_owned),
        rect,
        radius,
        part: names.node(path),
    });
    chart(
        &node.children,
        &placed.children,
        Some(&node.key),
        (round, curve),
        (path, names),
        map,
    );
}

/// One container after layout ([`graph::open::Scene`]); a transition keeps its
/// stroke.
type Scene = graph::open::Scene<Item, Look>;
type Placed = graph::open::Placed<Item, Look>;
type PlacedEdge = graph::open::Wire<Look>;

/// How a transition is drawn: its stroke, and whether its color is its
/// own (`-[#red]->`), which its head keeps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Look {
    pub(super) stroke: Stroke,
    pub(super) own_color: bool,
    pub(super) line: usize,
}
type PlacedNote = graph::open::Note;
type Measured = graph::open::Measured<Item, Look>;

/// What a state keeps for painting.
struct Item {
    /// Its key: what the sketch look seeds its strokes with.
    name: String,
    /// Zero-based line of the source that declares or first mentions it.
    line: usize,
    kind: Kind,
    fill: Paint,
    border: Stroke,
    /// Start, end and bars. A color of their own, else the state border,
    /// so a dark theme's accent stays visible.
    mark: Color,
    title: Block,
    description: Vec<Block>,
    /// The words in the title band of a nested state; 0 for a leaf.
    header_h: f32,
    /// A folder ([`super::Node::folder`]): its title in a tab, the band.
    folder: bool,
    /// Between the title band and what a nested state holds.
    gap: f32,
    composite: bool,
    /// Followed on a click on the state and its words.
    link: Option<crate::text::Link>,
    /// A state that receives a signal: a tab in its corner
    /// ([`super::Node::receives`]), its words below it.
    receives: bool,
    /// How an entry or an exit point is drawn.
    point: Option<super::Point>,
    /// How far a nested state's title stands right of its middle, off the
    /// lines from its entry points ([`points::onto_borders`]).
    title_shift: f32,
    /// An entry or an exit point of a state whose states run left to
    /// right: on its left or right border, not on the top or bottom one.
    sideways: bool,
    /// Where a point's name stands, once a free spot is found for it
    /// ([`points::place_names`]); else where [`point_name`] puts it first.
    name_at: Option<(f32, f32)>,
    /// Its fill runs from one color into another (`#red-green`); `fill`
    /// is the first.
    gradient: Option<color::Gradient>,
}

/// How large an entry or an exit point is, or a cell of an expansion's
/// row, as PlantUML draws them.
const POINT: f32 = 12.0;

/// How high and wide the tab of a state that receives a signal is, as
/// PlantUML draws it, and where its slant starts.
const TAB: (f32, f32, f32) = (12.0, 33.0, 26.0);

impl Item {
    /// How high the title band of a nested state is, from its top border
    /// to the line under its words; a folder's, its tab.
    fn band(&self) -> f32 {
        match self.folder {
            true => folder_band(self.header_h),
            false => band(self.header_h),
        }
    }

    /// How wide a folder's tab is along its top, and with its slant.
    fn tab(&self) -> (f32, f32) {
        folder_tab(self.title.width)
    }
}

/// How high a folder's tab is for words `header_h` high.
fn folder_band(header_h: f32) -> f32 {
    header_h + FOLDER.2 * 2.0
}

/// How wide a folder's tab is for a name `width` wide: along its top, and
/// to the end of its slant.
fn folder_tab(width: f32) -> (f32, f32) {
    let top = FOLDER.0 + width + FOLDER.1;
    (top, top + FOLDER.3)
}

/// [`Item::band`] for words `header_h` high.
fn band(header_h: f32) -> f32 {
    HEAD_TOP + header_h + HEAD_FOOT
}

/// `outer`: the diagram's own, over which nothing lies but its title.
fn layout_container(
    container: &Container,
    skin: &Skin,
    family: Family,
    outer: bool,
) -> Result<Scene, Declined> {
    if container.nodes.is_empty() {
        return Ok(Scene::empty());
    }
    if let Some(split) = container.split {
        return layout_regions(container, split, skin, family);
    }
    layout_open(container, skin, family, outer)
}

/// A nested state the layout around it opens holds no layout of its own;
/// it is measured as if it held something.
fn measure_node(
    node: &Node,
    direction: Direction,
    every: &Skin,
    family: Family,
    open: bool,
) -> Result<Measured, Declined> {
    // A state of a stereotype has its own look; the states inside keep theirs.
    let skin = &*every.stereotyped(node.stereotype.as_deref());
    let (fill, border, mark) = match node.kind {
        Kind::Note => {
            let fill = match &node.fill {
                Some(_) if let Some(g) = gradient_of(node, skin)? => Some(g.from),
                Some(v) => color::parse(v).map_err(|err| Declined::at(node.line, err))?,
                None => skin.note.fill,
            };
            let border_color = match &node.line_color {
                Some(v) => color::parse(v)
                    .map_err(|err| Declined::at(node.line, err))?
                    .unwrap_or(skin.note.border),
                None => skin.note.border,
            };
            let border = Stroke::new(border_color, skin.note.thickness);
            (fill, border, border_color)
        }
        _ => paints(node, skin)?,
    };
    if node.composite {
        // A state that holds others is a frame around them: its fill
        // steps toward the paper, so the states inside stand out on it. A
        // color written on the state, or for its stereotype, stays as
        // written.
        let own = node.fill.is_some() || skin.state.fill != every.state.fill;
        let fill = if !own && !node.children.nodes.is_empty() {
            fill.map(|color| color.mix(skin.background.unwrap_or(Color::WHITE), FRAME_LIGHT))
        } else {
            fill
        };
        let children = if open {
            Scene::empty()
        } else {
            layout_container(&node.children, every, family, false)?
        };
        // A folder's name is bold, as PlantUML writes a partition's.
        let font = match node.folder {
            true => title_font(skin, node)?.bold(),
            false => title_font(skin, node)?,
        };
        let title = node.label.measure(font, family)?;
        let description = text_blocks(&node.description, desc_font(skin), family)?;
        let header_h = stack_height(&title, &description);
        let header_w = stack_width(&title, &description);
        let gap = if !open && children.width == 0.0 && children.height == 0.0 {
            0.0
        } else {
            COMP_GAP
        };
        // A folder keeps its tab and some of its top beside it.
        let (width, band) = match node.folder {
            true => (
                (children.width + COMP_PAD * 2.0).max(folder_tab(header_w).1 + COMP_PAD),
                folder_band(header_h),
            ),
            false => (
                header_w.max(children.width) + COMP_PAD * 2.0,
                band(header_h),
            ),
        };
        return Ok(Measured {
            width,
            height: band + gap + children.height + COMP_PAD,
            flat: flat(node.kind),
            children,
            item: Item {
                name: node.key.clone(),
                line: node.line,
                kind: node.kind,
                fill,
                border,
                mark,
                title,
                description,
                header_h,
                folder: node.folder,
                gap,
                composite: true,
                link: node.link.clone(),
                receives: false,
                point: None,
                title_shift: 0.0,
                sideways: false,
                name_at: None,
                gradient: gradient_of(node, skin)?,
            },
        });
    }

    let (width, height, title, description) = match node.kind {
        Kind::State => {
            let mut title = node.label.measure(title_font(skin, node)?, family)?;
            if !skin.bold_names {
                actions::from_left(&mut title);
            }
            let description = text_blocks(&node.description, desc_font(skin), family)?;
            let width = (stack_width(&title, &description) + PAD_X * 2.0).max(MIN_W);
            let mut height = (stack_height(&title, &description) + PAD_Y * 2.0).max(MIN_H);
            // Its words keep below its tab, and the tab inside its box.
            let width = if node.receives() {
                height += TAB.0;
                width.max(TAB.1 + PAD_X)
            } else {
                width
            };
            (width, height, title, description)
        }
        // An activity's test stands beside its diamond, and so does a
        // Mermaid choice's label; a PlantUML state's choice shows no name,
        // as PlantUML draws it.
        Kind::Choice => {
            let test = match skin.choice_words {
                false => Block::empty(),
                true => node.label.measure_written(skin.arrow_font, family)?,
            };
            let (w, h) = actions::test_room(&test);
            (w, h, test, Vec::new())
        }
        Kind::History | Kind::DeepHistory => {
            let word = if node.kind == Kind::DeepHistory {
                "H*"
            } else {
                "H"
            };
            let title = text::block(word, name_font(skin), family)
                .map_err(|err| Declined::at(node.line, err))?;
            let diameter = title.width.max(title.height).max(12.0) + 16.0;
            (diameter, diameter, title, Vec::new())
        }
        Kind::Fork | Kind::Join => {
            // As long as what they split and join, once laid out
            // (`graph::span`).
            let (width, height) = match direction {
                Direction::Down => (BAR_LONG, BAR_SHORT),
                Direction::Right => (BAR_SHORT, BAR_LONG),
            };
            (width, height, Block::empty(), Vec::new())
        }
        Kind::Start => (START, START, Block::empty(), Vec::new()),
        Kind::End => (END, END, Block::empty(), Vec::new()),
        // Its shape alone; its name stands outside the state around it,
        // over or under it once it is on that state's border
        // ([`onto_borders`]).
        Kind::Entry | Kind::Exit => {
            let title = node.label.measure(skin.state.font, family)?;
            let (width, height) = match node.point() {
                Some(super::Point::Expansion) => (POINT * 4.0, POINT),
                _ => (POINT, POINT),
            };
            (width, height, title, Vec::new())
        }
        Kind::Data => data::measure(node, skin, family)?,
        // Its words are its own line's, or its block's.
        Kind::Note => {
            let mut font = skin.note.font;
            if let Some(ink) = node.text_color.as_deref() {
                if let Some(c) = color::parse(ink).map_err(|err| Declined::at(node.line, err))? {
                    font.color = c;
                }
            } else if node.fill.is_some() {
                let gradient = gradient_of(node, skin)?;
                font.color = contrast_ink(font.color, fill, gradient);
            }
            let text = node.label.measure_written(font, family)?;
            let (width, height) = note_size(&text);
            (width, height, text, Vec::new())
        }
        // A region is laid out by its state, never as a node of its own.
        Kind::Region => (0.0, 0.0, Block::empty(), Vec::new()),
    };
    Ok(Measured {
        width,
        height,
        flat: flat(node.kind),
        children: Scene::empty(),
        item: Item {
            name: node.key.clone(),
            line: node.line,
            kind: node.kind,
            fill,
            border,
            mark,
            title,
            description,
            header_h: 0.0,
            folder: false,
            gap: 0.0,
            composite: false,
            link: node.link.clone(),
            receives: node.receives(),
            point: node.point(),
            title_shift: 0.0,
            sideways: direction == Direction::Right,
            name_at: None,
            gradient: gradient_of(node, skin)?,
        },
    })
}

/// Whether lines may meet a box of `kind` anywhere along a side.
fn flat(kind: Kind) -> bool {
    matches!(kind, Kind::State | Kind::Fork | Kind::Join | Kind::Region)
}

/// The gradient written on the state (`#red-green`), if its color is one,
/// or the skin's gradient for that kind when the state writes no color.
fn gradient_of(node: &Node, skin: &Skin) -> Result<Option<color::Gradient>, Declined> {
    if let Some(fill) = node.fill.as_deref() {
        return color::parse_gradient(fill)
            .transpose()
            .map_err(|err| Declined::at(node.line, err));
    }
    Ok(match node.kind {
        Kind::State => skin.state.gradient,
        Kind::Choice => skin.diamond_gradient.or(skin.state.gradient),
        Kind::Note => skin.note.gradient,
        _ => None,
    })
}

pub(super) fn paints(node: &Node, skin: &Skin) -> Result<(Paint, Stroke, Color), Declined> {
    // A color written on the state, a gradient's first. Start, end and
    // bars use it when it is there; otherwise they use the border, not the
    // pale state fill, so they stay visible on the background.
    let own = match &node.fill {
        Some(_) if let Some(g) = gradient_of(node, skin)? => Some(g.from),
        Some(value) => color::parse(value).map_err(|err| Declined::at(node.line, err))?,
        None => None,
    };
    let fill = match (&node.fill, node.kind) {
        (Some(_), _) => own,
        (None, Kind::Choice) => skin.diamond_fill.unwrap_or(skin.state.fill),
        (None, _) => skin.state.fill,
    };
    let border_color = match &node.line_color {
        Some(value) => match color::parse(value).map_err(|err| Declined::at(node.line, err))? {
            Some(color) => color,
            None => {
                return Err(Declined::at(node.line, "a border must not be transparent"));
            }
        },
        None if node.kind == Kind::Choice => skin.diamond_border.unwrap_or(skin.state.border),
        None => skin.state.border,
    };
    let width = if node.border_bold {
        skin.state.thickness * 2.0
    } else {
        skin.state.thickness
    };
    let mut border = Stroke::new(border_color, width);
    // A state's border is never hidden; `Hidden` is a transition's.
    border.dash = match node.border_dash {
        Dash::Solid | Dash::Hidden => None,
        Dash::Dashed => Some((7.0, 5.0)),
        Dash::Dotted => Some((1.5, 3.0)),
    };
    // Its own color first, then what the skin gives its kind.
    let kind = match node.kind {
        Kind::Start => skin.start,
        Kind::End => skin.end,
        Kind::Fork | Kind::Join => skin.bar,
        _ => None,
    };
    let mark = own.or(kind).unwrap_or(border_color);
    Ok((fill, border, mark))
}

/// A transition's words, and the room the layout keeps for them: a note
/// on it (`note on link`) stands under them ([`link_note`]), so the room
/// grows by the note.
pub(super) fn edge_label(
    edge: &Transition,
    skin: &Skin,
    family: Family,
) -> Result<Block, Declined> {
    // PlantUML draws no words on a hidden arrow.
    if edge.dash == Dash::Hidden {
        return Ok(Block::empty());
    }
    let mut label = match &edge.label {
        Some(text) => text.measure(skin.arrow_font, family)?,
        None => Block::empty(),
    };
    if let Some(note) = &edge.note {
        let (w, h) = note_size(&note.measure(skin.note.font, family)?);
        let gap = if label.is_empty() { 0.0 } else { LINK_NOTE_GAP };
        label.width = label.width.max(w);
        label.height += gap + h;
    }
    Ok(label)
}

/// Between a transition's words and the note on it.
const LINK_NOTE_GAP: f32 = 4.0;

/// The notes on the transitions of `container`, laid out as `scene`, and
/// of every one inside, once each line and the room for its words lie
/// where they end (after lines by hand): each note at the foot of that
/// room ([`edge_label`]), its own words tied to their line. The words then
/// take their own size again, so they are tied, drawn and kept apart as
/// they are; both stand on the side of the room toward the line.
fn link_notes(
    container: &Container,
    scene: &mut Scene,
    skin: &Skin,
    family: Family,
) -> Result<(), Declined> {
    let arrows = container
        .edges
        .iter()
        .chain(container.crossings.iter().map(|crossing| &crossing.arrow));
    for (slot, arrow) in arrows.enumerate() {
        let (Some(note), Some(edge)) = (&arrow.note, scene.edges.get_mut(slot)) else {
            continue;
        };
        if edge.points.len() < 2 {
            continue;
        }
        let (colors, font) = match arrow.note_color.as_deref() {
            Some(raw) => {
                let (c, f) = resolve_note_colors(raw, note.line, skin)?;
                (Some(c), f)
            }
            None => (None, skin.note.font),
        };
        let text = note.measure_written(font, family)?;
        let (w, h) = note_size(&text);
        let words = match &arrow.label {
            Some(label) => label.measure(skin.arrow_font, family)?,
            None => Block::empty(),
        };
        let (at, room) = (edge.label_at, (edge.label.width, edge.label.height));
        let toward = line_after(&edge.points, at, room);
        let x = |width: f32| if toward { at.0 + room.0 - width } else { at.0 };
        edge.label_at = (x(words.width), at.1);
        edge.label = words;
        scene.notes.push(PlacedNote {
            x: x(w),
            y: at.1 + room.1 - h,
            w,
            h,
            target: arrow.from,
            side: Side::Right,
            nth: 0,
            text,
            tether: None,
            on: Some(slot),
            line: note.line,
            colors,
        });
    }
    for (node, placed) in container.nodes.iter().zip(scene.nodes.iter_mut()) {
        link_notes(&node.children, &mut placed.children, skin, family)?;
    }
    Ok(())
}

fn contrast_ink(default: Color, fill: Paint, gradient: Option<color::Gradient>) -> Color {
    let grounds = color::grounds(fill, gradient);
    if !grounds.is_empty() && grounds.iter().any(|g| default.contrast(*g) < 4.5) {
        let white = grounds
            .iter()
            .map(|g| Color::WHITE.contrast(*g))
            .fold(f32::INFINITY, f32::min);
        let black = grounds
            .iter()
            .map(|g| Color::BLACK.contrast(*g))
            .fold(f32::INFINITY, f32::min);
        if white > black {
            Color::WHITE
        } else {
            Color::BLACK
        }
    } else {
        default
    }
}

fn resolve_note_colors(
    raw: &str,
    line: usize,
    skin: &Skin,
) -> Result<(graph::open::NoteColors, Font), Declined> {
    let mut font = skin.note.font;
    let inline = color::Inline::read(raw).map_err(|err| Declined::at(line, err))?;
    let (fill, gradient) = match inline.fill.as_deref() {
        Some(v) => color::parse_fill(v).map_err(|err| Declined::at(line, err))?,
        None => (skin.note.fill, skin.note.gradient),
    };
    let border = match inline.line.as_deref() {
        Some(v) => color::parse(v)
            .map_err(|err| Declined::at(line, err))?
            .unwrap_or(skin.note.border),
        None => skin.note.border,
    };
    if let Some(ink) = inline.text.as_deref() {
        if let Some(c) = color::parse(ink).map_err(|err| Declined::at(line, err))? {
            font.color = c;
        }
    } else if inline.fill.is_some() {
        font.color = contrast_ink(font.color, fill, gradient);
    }
    Ok((
        graph::open::NoteColors {
            fill,
            gradient,
            border,
        },
        font,
    ))
}

/// Whether the line `points` runs past the right half of the room at `at`,
/// `room` large, at its middle's height: the room lies left of it.
fn line_after(points: &[(f32, f32)], at: (f32, f32), room: (f32, f32)) -> bool {
    let y = at.1 + room.1 / 2.0;
    points
        .windows(2)
        .find_map(|run| {
            let ((x0, y0), (x1, y1)) = (run[0], run[1]);
            let (low, high) = (y0.min(y1), y0.max(y1));
            if low <= y && y <= high && high > low {
                Some(x0 + (x1 - x0) * (y - y0) / (y1 - y0))
            } else {
                None
            }
        })
        .is_some_and(|x| x >= at.0 + room.0 / 2.0)
}

/// How `edge` is drawn: [`arrow_stroke`], and whether it has a color of
/// its own.
pub(super) fn arrow_look(skin: &Skin, edge: &Transition) -> Result<Look, Declined> {
    Ok(Look {
        stroke: arrow_stroke(skin, edge)?,
        own_color: edge.color.is_some(),
        line: edge.line,
    })
}

pub(super) fn arrow_stroke(skin: &Skin, edge: &Transition) -> Result<Stroke, Declined> {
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
    let width = match edge.weight {
        Some(weight) => skin.arrow.width * weight,
        None if edge.bold => skin.arrow.width * 2.0,
        None => skin.arrow.width,
    };
    // A hidden one has no width: what paints a line, a head or a map
    // entry passes over it ([`hidden`]).
    let width = if edge.dash == Dash::Hidden {
        0.0
    } else {
        width
    };
    let mut stroke = Stroke::new(color, width);
    stroke.dash = match edge.dash {
        Dash::Dashed => Some((7.0, 7.0)),
        Dash::Dotted => Some((1.0, 3.0)),
        Dash::Solid | Dash::Hidden => skin.arrow.dash,
    };
    Ok(stroke)
}

/// Whether a placed transition is a hidden one (`-[hidden]->`).
fn hidden(edge: &PlacedEdge) -> bool {
    edge.look.stroke.width <= 0.0
}

/// `top`: how high the notes beside a state may reach, the top of its
/// highest state where a container's head lies above it.
/// `around` are the transitions of the whole layout, which the notes
/// keep off: those into a nested state from outside too.
fn place_notes(
    container: &Container,
    (rects, top): (&[Rect], f32),
    edges: &[PlacedEdge],
    around: &crate::graph::open::Around,
    skin: &Skin,
    family: Family,
) -> Result<Vec<PlacedNote>, Declined> {
    struct Draft {
        target: usize,
        side: Side,
        w: f32,
        h: f32,
        text: Block,
        line: usize,
        colors: Option<graph::open::NoteColors>,
    }
    let mut sized = Vec::with_capacity(container.notes.len());
    for note in &container.notes {
        if note.target >= rects.len() {
            return Err(Declined::at(note.line, "a note needs a state"));
        }
        let (colors, font) = match note.color.as_deref() {
            Some(raw) => {
                let (c, f) = resolve_note_colors(raw, note.line, skin)?;
                (Some(c), f)
            }
            None => (None, skin.note.font),
        };
        let text = note.text.measure_written(font, family)?;
        let (w, h) = note_size(&text);
        sized.push(Draft {
            target: note.target,
            side: note.side,
            w,
            h,
            text,
            line: note.line,
            colors,
        });
    }
    let mut groups: Vec<(usize, Side, Vec<usize>)> = Vec::new();
    for (index, note) in sized.iter().enumerate() {
        if let Some(group) = groups
            .iter_mut()
            .find(|group| group.0 == note.target && group.1 == note.side)
        {
            group.2.push(index);
        } else {
            groups.push((note.target, note.side, vec![index]));
        }
    }
    // The transitions as drawn, their corners curved; a hidden one is in
    // no note's way (`around` holds none).
    let drawn: Vec<Vec<(f32, f32)>> = around
        .lines
        .iter()
        .map(|line| crate::curve::flatten(line, skin.curve))
        .collect();
    let mut placed = Vec::with_capacity(sized.len());
    for (target, side, indices) in groups {
        // A self-loop sits on the free side of its state. The note keeps
        // off that line, and still on the side that was asked for.
        let rect = note_anchor(rects[target], edges, &container.edges, target);
        let sizes: Vec<(f32, f32)> = indices.iter().map(|&i| (sized[i].w, sized[i].h)).collect();
        let spots = crate::sheet::beside(rect, side, &sizes, top);
        for (nth, (index, (x, y))) in indices.into_iter().zip(spots).enumerate() {
            let note = &mut sized[index];
            placed.push(PlacedNote {
                x,
                y,
                w: note.w,
                h: note.h,
                target,
                side,
                nth,
                text: std::mem::replace(&mut note.text, Block::empty()),
                tether: None,
                on: None,
                line: note.line,
                colors: note.colors,
            });
            let last = placed.len() - 1;
            // An edge label can sit in the same gap. Step the note off it,
            // onto free paper rather than onto another state.
            clear_note(&mut placed[last], side, edges, rects);
            // Lines into the state on that side would run under it.
            let (before, note) = placed.split_at_mut(last);
            let clear = Clear {
                edges,
                drawn: &drawn,
                rects,
                notes: before,
                around,
            };
            clear_lines(&mut note[0], side, rect, &clear);
        }
    }
    Ok(placed)
}

/// Moves a note until its words no longer cover an edge label. Of the
/// steps that stay on the asked-for side, the one that covers the least
/// of another state wins, and a shorter step breaks a tie.
fn clear_note(note: &mut PlacedNote, side: Side, edges: &[PlacedEdge], rects: &[Rect]) {
    for _ in 0..6 {
        let text = note_text_box(note);
        let Some(label) = edges.iter().find_map(|edge| {
            if !has_room(edge) {
                return None;
            }
            let label = label_box(edge);
            boxes_overlap(text, label).then_some(label)
        }) else {
            break;
        };
        let (dx, dy) = note_dodge(side, note, text, label, rects);
        if dx == 0.0 && dy == 0.0 {
            break;
        }
        note.x += dx;
        note.y += dy;
    }
}

/// What a note keeps off as it is placed: the transitions, as laid and as
/// drawn, the states, and the notes placed before it; and what is around
/// it in the whole layout, the frame it stands in.
#[derive(Clone, Copy)]
struct Clear<'a> {
    edges: &'a [PlacedEdge],
    drawn: &'a [Vec<(f32, f32)>],
    rects: &'a [Rect],
    notes: &'a [PlacedNote],
    around: &'a crate::graph::open::Around<'a>,
}

/// Moves a note that lies on a line, a label or a state along its side
/// and further out, to where it covers the fewest, and the nearest such
/// place; off its state, a dashed line ties it to it. A note under a state
/// lay on every line that came in from below.
fn clear_lines(note: &mut PlacedNote, side: Side, state: Rect, clear: &Clear) {
    let Clear {
        edges,
        drawn,
        rects,
        notes,
        around,
    } = *clear;
    let (w, h) = (note.w, note.h);
    // A line along its edge lies on it too.
    const LINE_CLEAR: f32 = 3.0;
    let covers = |x: f32, y: f32| -> f32 {
        let area = (x, y, w, h);
        let near = (
            x - LINE_CLEAR,
            y - LINE_CLEAR,
            w + 2.0 * LINE_CLEAR,
            h + 2.0 * LINE_CLEAR,
        );
        let crossed: usize = drawn
            .iter()
            .map(|line| {
                line.windows(2)
                    .filter(|pair| segment_meets(pair[0], pair[1], near))
                    .count()
            })
            .sum();
        let labels = edges
            .iter()
            .filter(|edge| has_room(edge) && boxes_overlap(area, label_box(edge)))
            .count()
            + around
                .labels
                .iter()
                .filter(|r| boxes_overlap(area, (r.x, r.y, r.w, r.h)))
                .count()
            + notes
                .iter()
                .filter(|other| boxes_overlap(area, (other.x, other.y, other.w, other.h)))
                .count();
        // The states of the whole layout, and out of the frame it stands
        // in less than on a line.
        let states: f32 = rects
            .iter()
            .chain(around.boxes)
            .map(|rect| overlap_area(area, (rect.x, rect.y, rect.w, rect.h)))
            .sum();
        let out = match around.holds(Rect { x, y, w, h }) {
            true => 0.0,
            false => 5_000.0,
        };
        (crossed + labels) as f32 * 10_000.0 + states + out
    };
    let (x0, y0) = (note.x, note.y);
    let mut best = (covers(x0, y0), 0.0, x0, y0);
    const STEP: f32 = 12.0;
    // Where it covers nothing it stays; a note moved off a label before
    // may still stand off its state, and is tied to it then.
    let levels = if best.0 > 0.5 { 0..4 } else { 0..0 };
    for level in levels {
        let out = level as f32 * (h.min(w) / 2.0 + NOTE_GAP);
        for k in -40..=40 {
            let along = k as f32 * STEP;
            let (x, y) = match side {
                Side::Bottom => (x0 + along, y0 + out),
                Side::Top => (x0 + along, y0 - out),
                Side::Right => (x0 + out, y0 + along),
                Side::Left => (x0 - out, y0 + along),
            };
            let cost = covers(x, y);
            let far = along.abs() + out;
            if cost < best.0 - 0.5 || ((cost - best.0).abs() <= 0.5 && far < best.1) {
                best = (cost, far, x, y);
            }
        }
    }
    (note.x, note.y) = (best.2, best.3);
    let box_of = (note.x, note.y, w, h);
    if gap(box_of, (state.x, state.y, state.w, state.h)) > NOTE_GAP + 1.0 {
        note.tether = Some((
            nearest(box_of, center(state)),
            nearest(
                (state.x, state.y, state.w, state.h),
                (note.x + w / 2.0, note.y + h / 2.0),
            ),
        ));
    }
}

fn center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

/// The point of the box `(x, y, w, h)` nearest `to`.
fn nearest((x, y, w, h): (f32, f32, f32, f32), to: (f32, f32)) -> (f32, f32) {
    (to.0.clamp(x, x + w), to.1.clamp(y, y + h))
}

/// How far apart two boxes stand; 0 where they meet.
fn gap(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> f32 {
    let dx = (b.0 - (a.0 + a.2)).max(a.0 - (b.0 + b.2)).max(0.0);
    let dy = (b.1 - (a.1 + a.3)).max(a.1 - (b.1 + b.3)).max(0.0);
    (dx * dx + dy * dy).sqrt()
}

/// Whether the segment from `a` to `b` runs through the box.
fn segment_meets(a: (f32, f32), b: (f32, f32), (x, y, w, h): (f32, f32, f32, f32)) -> bool {
    crate::sheet::crosses(a, b, Rect { x, y, w, h })
}

fn note_text_box(note: &PlacedNote) -> (f32, f32, f32, f32) {
    (
        note.x + NOTE_PAD,
        note.y + NOTE_PAD,
        note.text.width,
        note.text.height,
    )
}

fn boxes_overlap(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
    let (x, y, w, h) = a;
    let (ox, oy, ow, oh) = b;
    x < ox + ow && ox < x + w && y < oy + oh && oy < y + h
}

/// `(dx, dy)` that puts the text box clear of the label box.
fn note_dodge(
    side: Side,
    note: &PlacedNote,
    text: (f32, f32, f32, f32),
    label: (f32, f32, f32, f32),
    rects: &[Rect],
) -> (f32, f32) {
    const GAP: f32 = 4.0;
    let (x, y, w, h) = text;
    let (lx, ly, lw, lh) = label;
    let up = (0.0, -(y + h - ly + GAP));
    let down = (0.0, ly + lh - y + GAP);
    let left = (-(x + w - lx + GAP), 0.0);
    let right = (lx + lw - x + GAP, 0.0);
    let steps = match side {
        Side::Right => [up, down, right],
        Side::Left => [up, down, left],
        Side::Bottom => [left, right, down],
        Side::Top => [left, right, up],
    };
    let mut best = steps[0];
    let mut best_area = f32::MAX;
    let mut best_len = f32::MAX;
    for (dx, dy) in steps {
        let area = rects
            .iter()
            .map(|rect| {
                overlap_area(
                    (note.x + dx, note.y + dy, note.w, note.h),
                    (rect.x, rect.y, rect.w, rect.h),
                )
            })
            .sum::<f32>();
        let len = dx.abs() + dy.abs();
        if area < best_area - 0.5 || ((area - best_area).abs() <= 0.5 && len < best_len) {
            best = (dx, dy);
            best_area = area;
            best_len = len;
        }
    }
    best
}

fn overlap_area(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> f32 {
    let (x, y, w, h) = a;
    let (ox, oy, ow, oh) = b;
    let width = (x + w).min(ox + ow) - x.max(ox);
    let height = (y + h).min(oy + oh) - y.max(oy);
    if width > 0.0 && height > 0.0 {
        width * height
    } else {
        0.0
    }
}

/// The box a note stands off: the state, plus a self-loop and its label
/// on the free side, so the note does not cover that line.
/// A note's sheet around its text.
fn note_size(text: &Block) -> (f32, f32) {
    (
        (text.width + NOTE_PAD * 2.0 + 4.0).max(18.0),
        (text.height + NOTE_PAD * 2.0).max(18.0),
    )
}

fn note_anchor(
    rect: Rect,
    edges: &[PlacedEdge],
    transitions: &[Transition],
    target: usize,
) -> Rect {
    let mut x0 = rect.x;
    let mut y0 = rect.y;
    let mut x1 = rect.x + rect.w;
    let mut y1 = rect.y + rect.h;
    for (edge, transition) in edges.iter().zip(transitions) {
        if transition.from != target || transition.to != target {
            continue;
        }
        for &(x, y) in &edge.points {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        if edge.label.width > 0.0 || edge.label.height > 0.0 {
            x0 = x0.min(edge.label_at.0);
            y0 = y0.min(edge.label_at.1);
            x1 = x1.max(edge.label_at.0 + edge.label.width);
            y1 = y1.max(edge.label_at.1 + edge.label.height);
        }
    }
    Rect {
        x: x0,
        y: y0,
        w: (x1 - x0).max(0.0),
        h: (y1 - y0).max(0.0),
    }
}

/// Whether the layout keeps room for `edge`'s words: they are there, or a
/// note on it is ([`edge_label`]).
pub(super) fn has_room(edge: &PlacedEdge) -> bool {
    edge.label.width > 0.0 && edge.label.height > 0.0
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

fn name_font(skin: &Skin) -> Font {
    match skin.bold_names {
        true => skin.state.font.bold(),
        false => skin.state.font,
    }
}

/// The font of a state's name, in the color of its own text where it has
/// one ([`name_color`]); its description keeps the skin's.
fn title_font(skin: &Skin, node: &Node) -> Result<Font, Declined> {
    let mut font = name_font(skin);
    if let Some(color) = name_color(node)? {
        font.color = color;
    }
    Ok(font)
}

/// The color a state's own text gives its name (`#…;text:red`). PlantUML
/// gives it to a state without a body only, not to the title of one with
/// states inside.
pub(super) fn name_color(node: &Node) -> Result<Option<Color>, Declined> {
    match &node.text_color {
        Some(value) if !node.composite => {
            color::parse(value).map_err(|err| Declined::at(node.line, err))
        }
        _ => Ok(None),
    }
}

fn desc_font(skin: &Skin) -> Font {
    skin.attribute_font()
}

fn text_blocks(items: &[super::Text], font: Font, family: Family) -> Result<Vec<Block>, Declined> {
    items
        .iter()
        .map(|text| text.measure(font, family))
        .collect()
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

fn paint(canvas: &mut Canvas, skin: &Skin, root: &Container, scene: &Scene, names: &Names) {
    paint_shapes(canvas, skin, scene, (&mut Vec::new(), names));
    paint_edges(canvas, scene, skin.curve, (&mut Vec::new(), names));
    let ways = Ways::of(scene);
    paint_notes(canvas, skin, scene, (&mut Vec::new(), names), &ways);
    paint_labels(canvas, Some(root), scene, (&mut Vec::new(), names));
    paint_heads(canvas, skin, scene, (&mut Vec::new(), names));
}

/// The part of each of `scene`'s notes, at `path` in the tree: a part of
/// its own by its state's, or its transition's ([`crate::svg::note_part`]).
fn note_parts(scene: &Scene, path: &[usize], names: &Names) -> Vec<String> {
    scene.note_parts(path, |_, at| names.node(at), |slot| names.edge(path, slot))
}

/// Each state's shape, in its part; `path` is where `scene` is in the
/// tree.
fn paint_shapes(
    canvas: &mut Canvas,
    skin: &Skin,
    scene: &Scene,
    (path, names): (&mut Vec<usize>, &Names),
) {
    for (index, node) in scene.nodes.iter().enumerate() {
        path.push(index);
        canvas.part_at(&names.node(path), Some(node.item.line), |canvas| {
            canvas.named(&node.item.name, |canvas| {
                paint_shape(canvas, skin, node);
                if node.item.composite {
                    paint_divider(canvas, node);
                    for (a, b) in separators(node) {
                        let mut stroke =
                            Stroke::new(node.item.border.color, node.item.border.width.max(0.5));
                        stroke.dash = Some((5.0, 4.0));
                        canvas.line(Layer::Frames, a, b, stroke);
                    }
                }
            });
        });
        if node.item.composite {
            paint_shapes(canvas, skin, &node.children, (path, names));
        }
        path.pop();
    }
}

fn paint_shape(canvas: &mut Canvas, skin: &Skin, node: &Placed) {
    canvas.linked(node.item.link.as_ref(), &[Layer::Frames], |canvas| {
        canvas.gradient(node.item.gradient, |canvas| {
            paint_outline(canvas, skin, node)
        });
    });
}

fn paint_outline(canvas: &mut Canvas, skin: &Skin, node: &Placed) {
    let rect = node.rect;
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    match node.item.kind {
        Kind::State if skin.octagon && !node.item.composite => {
            actions::octagon(canvas, rect, node.item.fill, node.item.border);
        }
        Kind::State if node.item.folder => {
            let (x, y, band) = (rect.x, rect.y, node.item.band());
            let (top, slant) = node.item.tab();
            let outline = [
                (x, y),
                (x + top, y),
                (x + slant, y + band),
                (x + rect.w, y + band),
                (x + rect.w, y + rect.h),
                (x, y + rect.h),
            ];
            canvas.polygon(
                Layer::Frames,
                &outline,
                node.item.fill,
                Some(node.item.border),
            );
            canvas.line(
                Layer::Frames,
                (x, y + band),
                (x + slant, y + band),
                node.item.border,
            );
        }
        Kind::State => {
            let radius = skin.round.min(rect.w / 2.0).min(rect.h / 2.0);
            canvas.rect(
                Layer::Frames,
                (rect.x, rect.y, rect.w, rect.h),
                radius,
                node.item.fill,
                Some(node.item.border),
            );
            if node.item.receives {
                // The tab: down from the top border, a slant, and across to
                // the left border.
                let (high, wide, slant) = TAB;
                let (x, y) = (rect.x, rect.y);
                let tab = format!(
                    "M{},{} L{},{} L{},{} L{},{}",
                    n(x + wide),
                    n(y),
                    n(x + wide),
                    n(y + high - (wide - slant)),
                    n(x + slant),
                    n(y + high),
                    n(x),
                    n(y + high)
                );
                let bounds = (x, y, x + wide, y + high);
                canvas.path(Layer::Frames, &tab, bounds, None, Some(node.item.border));
            }
        }
        Kind::Choice => {
            // The drawn diamond in the middle of the room it takes.
            let half = CHOICE / 2.0;
            let points = [
                (cx, cy - half),
                (cx + half, cy),
                (cx, cy + half),
                (cx - half, cy),
            ];
            canvas.polygon(
                Layer::Frames,
                &points,
                node.item.fill,
                Some(node.item.border),
            );
        }
        Kind::Fork | Kind::Join => {
            canvas.card(
                Layer::Frames,
                (rect.x, rect.y, rect.w, rect.h),
                2.0,
                node.item.mark,
            );
        }
        Kind::History | Kind::DeepHistory => {
            canvas.ellipse(
                Layer::Frames,
                (cx, cy),
                (rect.w / 2.0, rect.h / 2.0),
                node.item.fill,
                Some(node.item.border),
            );
        }
        Kind::Start => {
            let stroke = Stroke::new(node.item.mark, 1.0);
            canvas.ellipse(
                Layer::Frames,
                (cx, cy),
                (rect.w / 2.0, rect.h / 2.0),
                Some(node.item.mark),
                Some(stroke),
            );
        }
        Kind::End => {
            let stroke = Stroke::new(node.item.mark, 1.5);
            canvas.ellipse(
                Layer::Frames,
                (cx, cy),
                (rect.w / 2.0, rect.h / 2.0),
                None,
                Some(stroke),
            );
            canvas.ellipse(
                Layer::Frames,
                (cx, cy),
                (rect.w * 0.21, rect.h * 0.21),
                Some(node.item.mark),
                Some(Stroke::new(node.item.mark, 1.0)),
            );
        }
        Kind::Note => {
            let rect = (rect.x, rect.y, rect.w, rect.h);
            note_shape(canvas, skin, Layer::Frames, rect, None, None);
        }
        Kind::Data => data::paint_outline(canvas, node),
        Kind::Entry | Kind::Exit => paint_point(canvas, node),
        Kind::Region => {}
    }
}

/// Where the name of an entry or an exit point stands. On a top or bottom
/// border: outside the state, as PlantUML puts it, left of the point, over
/// an entry and under an exit. On a left or right border, where states
/// stand close beside each other along the flow: under the point, across
/// the border, so it takes half its width between two states, and the
/// lines that meet the point and their words, which stand over them, keep
/// clear of it. Lines between boxes keep off it too ([`super::nest`]).
fn point_name(node: &Placed) -> Rect {
    let title = &node.item.title;
    if let Some((x, y)) = node.item.name_at {
        return Rect {
            x,
            y,
            w: title.width,
            h: title.height,
        };
    }
    point_names(node)[0]
}

/// The spots a point's name may stand at, the first where it stands
/// unless something is in its way there ([`points::place_names`]): beside
/// the point outside its state first, then beside it the other way, then
/// inside.
fn point_names(node: &Placed) -> Vec<Rect> {
    let (gap, title) = (2.0, &node.item.title);
    let rect = node.rect;
    let (w, h) = (title.width, title.height);
    let middle = rect.y + rect.h / 2.0;
    let entry = node.item.kind == Kind::Entry;
    let left = rect.x - gap - w;
    let right = rect.x + rect.w + gap;
    let centre = rect.x + rect.w / 2.0 - w / 2.0;
    let (over, under) = (middle - gap - h, middle + gap);
    let spots: Vec<(f32, f32)> = match (node.item.sideways, entry) {
        (true, true) => vec![
            (centre, rect.y + rect.h + gap),
            (centre, rect.y - gap - h),
            (left, over),
            (right, under),
        ],
        (true, false) => vec![
            (centre, rect.y + rect.h + gap),
            (centre, rect.y - gap - h),
            (right, under),
            (left, under),
        ],
        (false, true) => vec![(left, over), (right, over), (left, under), (right, under)],
        (false, false) => vec![(left, under), (right, under), (left, over), (right, over)],
    };
    spots
        .into_iter()
        .map(|(x, y)| Rect { x, y, w, h })
        .collect()
}

/// An entry or an exit point, as PlantUML draws it: a circle, a cross in
/// an exit's; a pin's square; an expansion's row of cells.
fn paint_point(canvas: &mut Canvas, node: &Placed) {
    let rect = node.rect;
    let stroke = Stroke::new(node.item.border.color, 1.5);
    let (fill, layer) = (node.item.fill, Layer::Frames);
    match node.item.point {
        Some(super::Point::Circle) | None => {
            let (cx, cy, r) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0, rect.w / 2.0);
            canvas.ellipse(layer, (cx, cy), (r, r), fill, Some(stroke));
            if node.item.kind == Kind::Exit {
                let d = r * std::f32::consts::FRAC_1_SQRT_2;
                canvas.line(layer, (cx - d, cy - d), (cx + d, cy + d), stroke);
                canvas.line(layer, (cx - d, cy + d), (cx + d, cy - d), stroke);
            }
        }
        Some(point) => {
            canvas.rect(
                layer,
                (rect.x, rect.y, rect.w, rect.h),
                0.0,
                fill,
                Some(stroke),
            );
            if point == super::Point::Expansion {
                for cell in 1..4 {
                    let x = rect.x + rect.w * cell as f32 / 4.0;
                    canvas.line(layer, (x, rect.y), (x, rect.y + rect.h), stroke);
                }
            }
        }
    }
}

fn paint_divider(canvas: &mut Canvas, node: &Placed) {
    // A folder's line is under its tab, a part of its outline.
    if node.item.header_h <= 0.0 || node.item.folder {
        return;
    }
    let y = node.rect.y + node.item.band();
    canvas.line(
        Layer::Frames,
        (node.rect.x, y),
        (node.rect.x + node.rect.w, y),
        Stroke::new(node.item.border.color, node.item.border.width.max(0.5)),
    );
}

/// Each transition's line in its part (docs/adr/0037): the group of its
/// shape, which carries its id, in the lines' group; its words and its
/// head carry its class.
fn paint_edges(
    canvas: &mut Canvas,
    scene: &Scene,
    curve: f32,
    (path, names): (&mut Vec<usize>, &Names),
) {
    for (slot, edge) in scene.edges.iter().enumerate() {
        if edge.points.len() < 2 || hidden(edge) {
            continue;
        }
        canvas.part_at(&names.edge(path, slot), Some(edge.look.line), |canvas| {
            canvas.curve(
                Layer::Lines,
                &shortened(&edge.points),
                curve,
                edge.look.stroke,
            );
        });
    }
    for (index, node) in scene.nodes.iter().enumerate() {
        path.push(index);
        paint_edges(canvas, &node.children, curve, (path, names));
        path.pop();
    }
}

/// Each note's part with the part of the state it lies inside, a
/// region's state for a region, into `out`.
fn notes_inside(scene: &Scene, names: &Names, out: &mut Vec<(String, String)>) {
    let part =
        |node: &Placed, at: &[usize]| (node.item.kind != Kind::Region).then(|| names.node(at));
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
        let tail = note_tail(scene, note, ways);
        // Without a tail, a dashed line to its state, to a choice's
        // diamond on to its outline.
        let tie = note.tether.or_else(|| {
            let target =
                note_target(scene, note).filter(|_| tail.is_none() && note.on.is_none())?;
            let (from, to) = crate::sheet::tie(
                note_rect(note),
                target,
                ways.lines.iter().copied(),
                &ways.labels,
            )?;
            let choice = scene
                .nodes
                .get(note.target)
                .is_some_and(|node| node.item.kind == Kind::Choice);
            Some(match choice {
                true => (from, onto_diamond(from, target)),
                false => (from, to),
            })
        });
        canvas.part_at(&part, Some(note.line), |canvas| {
            note_box(canvas, skin, (note, tie), tail.as_ref())
        });
    }
    for (index, node) in scene.nodes.iter().enumerate() {
        path.push(index);
        paint_notes(canvas, skin, &node.children, (path, names), ways);
        path.pop();
    }
}

/// The transitions drawn in the whole diagram and their words, which a
/// note's tail keeps off: those that come into a nested state from
/// outside too. A hidden one is in no tail's way.
struct Ways<'a> {
    lines: Vec<&'a [(f32, f32)]>,
    labels: Vec<Rect>,
}

impl<'a> Ways<'a> {
    fn of(scene: &'a Scene) -> Ways<'a> {
        let wires: Vec<&PlacedEdge> = scene
            .every_wire()
            .into_iter()
            .filter(|edge| !hidden(edge))
            .collect();
        Ways {
            lines: wires.iter().map(|edge| edge.points.as_slice()).collect(),
            labels: wires
                .iter()
                .filter(|edge| has_room(edge))
                .map(|edge| {
                    let (x, y, w, h) = label_box(edge);
                    Rect { x, y, w, h }
                })
                .collect(),
        }
    }
}

fn note_box(
    canvas: &mut Canvas,
    skin: &Skin,
    (note, tie): (&PlacedNote, Option<crate::sheet::Tie>),
    tail: Option<&crate::sheet::Tail>,
) {
    let border = note.colors.map_or(skin.note.border, |c| c.border);
    if let Some((from, to)) = tie {
        let line = Stroke::new(border, skin.note.thickness).dashed(4.0, 3.0);
        canvas.line(Layer::Front, from, to, line);
    }
    let sheet = (note.x, note.y, note.w, note.h);
    note_shape(canvas, skin, Layer::Front, sheet, tail, note.colors);
}

/// How far the corner of a note `w` wide and `h` high is folded.
fn note_fold(w: f32, h: f32) -> f32 {
    10.0_f32.min(w / 2.0).min(h / 2.0)
}

/// The tail of `note` toward the state it is about, as PlantUML draws
/// one. A note that stands off its state has its dashed line, a note on a
/// transition stands under its words: neither has a tail.
fn note_tail(scene: &Scene, note: &PlacedNote, ways: &Ways) -> Option<crate::sheet::Tail> {
    if note.tether.is_some() || note.on.is_some() {
        return None;
    }
    let node = scene.nodes.get(note.target)?;
    let sheet = note_rect(note);
    crate::sheet::tail(
        sheet,
        note_fold(note.w, note.h),
        note_target(scene, note)?,
        flat(node.item.kind),
    )
    .filter(|tail| {
        tail.clear(
            sheet,
            ways.lines.iter().copied(),
            ways.labels.iter().copied(),
        )
    })
}

/// Where the way from `from` to the middle of the diamond drawn in
/// `square` meets its outline.
fn onto_diamond(from: (f32, f32), square: Rect) -> (f32, f32) {
    let (cx, cy) = (square.x + square.w / 2.0, square.y + square.h / 2.0);
    let (dx, dy) = (from.0 - cx, from.1 - cy);
    let reach = dx.abs() / (square.w / 2.0) + dy.abs() / (square.h / 2.0);
    match reach > 1e-6 {
        true => (cx + dx / reach, cy + dy / reach),
        false => (cx, cy),
    }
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

/// What a note's tail or its dashed line points at: its state, a choice's
/// diamond, not the larger room it takes.
fn note_target(scene: &Scene, note: &PlacedNote) -> Option<Rect> {
    let node = scene.nodes.get(note.target)?;
    Some(match node.item.kind {
        Kind::Choice => {
            let r = node.rect;
            Rect {
                x: r.x + (r.w - CHOICE) / 2.0,
                y: r.y + (r.h - CHOICE) / 2.0,
                w: CHOICE,
                h: CHOICE,
            }
        }
        _ => node.rect,
    })
}

/// A note's sheet with its corner folded, in `layer`, its `tail` out of
/// its outline where it points at its state.
fn note_shape(
    canvas: &mut Canvas,
    skin: &Skin,
    layer: Layer,
    (x, y, w, h): (f32, f32, f32, f32),
    tail: Option<&crate::sheet::Tail>,
    colors: Option<graph::open::NoteColors>,
) {
    let (fill, gradient, border) = match colors {
        Some(c) => (c.fill, c.gradient, c.border),
        None => (skin.note.fill, skin.note.gradient, skin.note.border),
    };
    let stroke = Some(Stroke::new(border, skin.note.thickness));
    let fold = note_fold(w, h);
    let sheet = Rect { x, y, w, h };
    canvas.gradient(gradient, |canvas| {
        canvas.path(
            layer,
            &crate::sheet::outline(sheet, fold, tail),
            crate::sheet::reach(sheet, tail),
            fill,
            stroke,
        );
        let corner = crate::sheet::corner(sheet, fold);
        canvas.path(layer, &corner, (x, y, x + w, y + h), fill, stroke);
    });
}

/// Each state's words in its part, each line's and each note's in a part
/// of their own; `path` is where `scene` is in the tree. `container` is
/// what `scene` lays out, its nodes in their order, and its edges, then
/// its crossings ([`chart`]): the lines of the source its words come from.
///
/// What one line alone writes is tied to it ([`Canvas::tie`]): a
/// transition's label, a line of a state's description, a note. A state's
/// name, which many lines mention, is not. Words whose line is not known
/// are drawn all the same, untied.
fn paint_labels(
    canvas: &mut Canvas,
    container: Option<&Container>,
    scene: &Scene,
    (path, names): (&mut Vec<usize>, &Names),
) {
    for (index, node) in scene.nodes.iter().enumerate() {
        path.push(index);
        let written = container.and_then(|container| container.nodes.get(index));
        canvas.part_at(&names.node(path), Some(node.item.line), |canvas| {
            canvas.linked(node.item.link.as_ref(), &[Layer::Front], |canvas| {
                paint_words(canvas, node, written);
            });
        });
        paint_labels(
            canvas,
            written.map(|written| &written.children),
            &node.children,
            (path, names),
        );
        path.pop();
    }
    let lines: Vec<usize> = container.map_or_else(Vec::new, |container| {
        container
            .edges
            .iter()
            .chain(container.crossings.iter().map(|c| &c.arrow))
            .map(|arrow| arrow.line)
            .collect()
    });
    for (slot, edge) in scene.edges.iter().enumerate() {
        if hidden(edge) {
            continue;
        }
        canvas.part_at(&names.edge(path, slot), Some(edge.look.line), |canvas| {
            let before = canvas.tie(lines.get(slot).copied());
            if edge.label.lines.iter().any(|l| l.rule.is_some()) {
                canvas.text(
                    Layer::Front,
                    &edge.label,
                    (edge.label_at.0 + edge.label.width / 2.0, edge.label_at.1),
                    Align::Center,
                );
            } else {
                canvas.text(Layer::Front, &edge.label, edge.label_at, Align::Left);
            }
            canvas.tie(before);
        });
    }
    for (note, part) in scene.notes.iter().zip(note_parts(scene, path, names)) {
        canvas.part_at(&part, Some(note.line), |canvas| {
            canvas.text_across(
                Layer::Front,
                &note.text,
                (note.x + NOTE_PAD, note.y + NOTE_PAD),
                Align::Left,
                (note.x + 1.0, note.x + note.w - 1.0),
            );
        });
    }
}

/// A node's own words: a state's title and description, a choice's label.
/// `written` is the state as read, whose description lines are each one
/// line's.
fn paint_words(canvas: &mut Canvas, node: &Placed, written: Option<&super::Node>) {
    let lines: Vec<Option<usize>> = written.map_or_else(Vec::new, |written| {
        written
            .description
            .iter()
            .map(|text| Some(text.line))
            .collect()
    });
    match node.item.kind {
        // A folder's name stands in its tab, from the left.
        Kind::State if node.item.folder => canvas.text(
            Layer::Front,
            &node.item.title,
            (node.rect.x + FOLDER.0, node.rect.y + FOLDER.2),
            Align::Left,
        ),
        Kind::State if node.item.composite => {
            paint_stack(
                canvas,
                (&node.item.title, &node.item.description, &lines),
                node.rect.x + node.rect.w / 2.0 + node.item.title_shift,
                node.rect.y + HEAD_TOP,
            );
        }
        Kind::State => {
            let height = stack_height(&node.item.title, &node.item.description);
            // Below the tab of a state that receives a signal.
            let tab = if node.item.receives { TAB.0 } else { 0.0 };
            paint_stack(
                canvas,
                (&node.item.title, &node.item.description, &lines),
                node.rect.x + node.rect.w / 2.0,
                node.rect.y + tab + (node.rect.h - tab - height) / 2.0,
            );
        }
        Kind::History | Kind::DeepHistory => {
            let y = node.rect.y + (node.rect.h - node.item.title.height) / 2.0;
            canvas.text(
                Layer::Front,
                &node.item.title,
                (node.rect.x + node.rect.w / 2.0, y),
                Align::Center,
            );
        }
        Kind::Note => canvas.text_across(
            Layer::Front,
            &node.item.title,
            (node.rect.x + NOTE_PAD, node.rect.y + NOTE_PAD),
            Align::Left,
            (node.rect.x + 1.0, node.rect.x + node.rect.w - 1.0),
        ),
        Kind::Entry | Kind::Exit => {
            let at = point_name(node);
            canvas.text(Layer::Front, &node.item.title, (at.x, at.y), Align::Left);
        }
        // An activity's test, to the left above its diamond.
        Kind::Choice => actions::paint_test(canvas, node),
        Kind::Data => data::paint_words(canvas, node),
        Kind::Fork | Kind::Join | Kind::Start | Kind::End | Kind::Region => {}
    }
}

/// A state's title, and under it its description, each block tied to
/// the line of `lines` that writes it.
fn paint_stack(
    canvas: &mut Canvas,
    (title, description, lines): (&Block, &[Block], &[Option<usize>]),
    x: f32,
    mut y: f32,
) {
    if !title.is_empty() {
        canvas.text(Layer::Front, title, (x, y), Align::Center);
        y += title.height;
    }
    for (index, block) in description.iter().enumerate() {
        let before = canvas.tie(lines.get(index).copied().flatten());
        canvas.text(Layer::Front, block, (x, y), Align::Center);
        canvas.tie(before);
        y += block.height;
    }
}

fn paint_heads(
    canvas: &mut Canvas,
    skin: &Skin,
    scene: &Scene,
    (path, names): (&mut Vec<usize>, &Names),
) {
    for (slot, edge) in scene.edges.iter().enumerate() {
        if hidden(edge) {
            continue;
        }
        canvas.part_at(&names.edge(path, slot), Some(edge.look.line), |canvas| {
            arrow_head(canvas, skin, &edge.points, edge.look);
        });
    }
    for (index, node) in scene.nodes.iter().enumerate() {
        path.push(index);
        paint_heads(canvas, skin, &node.children, (path, names));
        path.pop();
    }
}

/// The line stopped short of the border, so the head's tip sits on it.
/// The way a transition is drawn: its curve up to the head, then on to
/// the tip, for a light to run along.
fn drawn_route(points: &[(f32, f32)], curve: f32) -> Vec<(f32, f32)> {
    if points.len() < 2 {
        return points.to_vec();
    }
    let mut route = crate::curve::flatten(&shortened(points), curve);
    route.push(points[points.len() - 1]);
    route.dedup();
    route
}

fn shortened(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut line = points.to_vec();
    let tip = line[line.len() - 1];
    let from = line[line.len() - 2];
    let (vx, vy) = (tip.0 - from.0, tip.1 - from.1);
    let len = (vx * vx + vy * vy).sqrt();
    if len > HEAD_LENGTH + 0.5 {
        let scale = HEAD_LENGTH / len;
        let last = line.len() - 1;
        line[last] = (tip.0 - vx * scale, tip.1 - vy * scale);
    }
    line
}

pub(super) fn arrow_head(canvas: &mut Canvas, skin: &Skin, points: &[(f32, f32)], look: Look) {
    let Some(head) = head_shape(points, skin.strict) else {
        return;
    };
    let stroke = look.stroke;
    let color = head_color(skin, look).unwrap_or(stroke.color);
    let solid = Stroke {
        dash: None,
        width: stroke.width.min(1.5),
        color,
    };
    canvas.polygon(Layer::Lines, &head, Some(color), Some(solid));
}

/// The color of the head of a transition drawn so: the heads' own, where
/// one is set (`ArrowHeadColor`, `HeadColor`) and the transition has no
/// color of its own, as in PlantUML; gray in `monochrome`, as the canvas
/// paints it.
pub(super) fn head_color(skin: &Skin, look: Look) -> Option<Color> {
    let color = skin.arrow_head.filter(|_| !look.own_color)?;
    Some(if skin.monochrome { color.gray() } else { color })
}

/// The arrowhead at the end of `points`: a filled triangle, with a notch
/// in its base unless `strict`.
fn head_shape(points: &[(f32, f32)], strict: bool) -> Option<Vec<(f32, f32)>> {
    if points.len() < 2 {
        return None;
    }
    let tip = points[points.len() - 1];
    let from = points[points.len() - 2];
    let (vx, vy) = (tip.0 - from.0, tip.1 - from.1);
    let len = (vx * vx + vy * vy).sqrt();
    if len < 0.01 {
        return None;
    }
    let (ux, uy) = (vx / len, vy / len);
    let back = (tip.0 - ux * HEAD_LENGTH, tip.1 - uy * HEAD_LENGTH);
    let side = (-uy * HEAD_HALF, ux * HEAD_HALF);
    let mut head = vec![
        (back.0 + side.0, back.1 + side.1),
        tip,
        (back.0 - side.0, back.1 - side.1),
    ];
    if !strict {
        head.push((tip.0 - ux * 6.0, tip.1 - uy * 6.0));
    }
    Some(head)
}
