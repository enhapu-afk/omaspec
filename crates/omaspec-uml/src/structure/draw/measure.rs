//! Measuring structure elements, rows, colors, frames, and link labels.

use super::super::skin::{ComponentStyle, Skin};
use super::super::{Dash, Direction, Element, Link, Member, Shape};
use super::paint::{FOLDER_TAB, HEX_INSET, SLANT};
use super::{
    CAP, COMP_GAP, COMP_PAD, DEPTH, DIAMOND, ICON_AIR, ICON_EDGE, ICON_W, Item, LOLLIPOP, Labeled,
    MIN_H, MIN_W, Measured, NOTE_PAD, PAD_X, PAD_Y, PORT, PORT_GAP, PORT_NAME_CAP, PORT_NAME_ROOM,
    RULE, Row, SHOULDER, Scene, is_flat, layout_group, link_note, mark, shapes, spot,
};
use crate::Declined;
use crate::color::{self, Color, Paint};
use crate::graph::{self, Rect};
use crate::svg::Stroke;
use crate::text::{self, Block, Family, Font, Style};

pub(super) fn child_origin(rect: Rect, item: &Measured) -> (f32, f32) {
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
    let ox = x + (w - item.item.aside - item.children.width) / 2.0;
    let oy = rect.y + item.item.banner + item.item.gap;
    (ox, oy)
}

/// How many points an action's (one) and a process's (two) sides take.
pub(super) fn notches(shape: Shape) -> f32 {
    match shape {
        Shape::Action => 1.0,
        Shape::Process => 2.0,
        _ => 0.0,
    }
}

/// Whether `el` holds others, drawn open: a container with nothing in
/// it is drawn as a box, as PlantUML draws one.
pub(super) fn holds(el: &Element) -> bool {
    el.composite && !(el.children.nodes.is_empty() && el.children.notes.is_empty())
}

/// A container the layout around it opens holds no layout of its own; it
/// is measured as if it held something.
pub(super) fn measure_element(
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
        .is_some_and(|spot| spot.kind == super::super::SpotKind::Protocol);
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
                | Shape::Port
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
        rows_of(
            el,
            &look,
            family,
            left,
            marks,
            skin.upright,
            skin.wrap_width,
        )?
    };
    // A figure's band between its stereotypes and its name, as PlantUML
    // 1.2026 draws an actor's and a boundary's.
    let (_, actor_h) = skin.actor_style.structure_size();
    let band = match shape {
        Shape::Robust(_) => Some(shapes::FIGURE),
        Shape::Actor if !el.composite => Some(actor_h),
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
        let tab = match shape == Shape::Package && !super::super::unnamed(el) {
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
                let (actor_w, _) = skin.actor_style.structure_size();
                let width = all_w.max(actor_w).max(min_w);
                (width, all_h + 2.0, 0.0, 0.0)
            }
            // Its stereotypes over its figure, its name under it: the
            // figure is a row of its own.
            Shape::Robust(kind) => (all_w.max(shapes::figure_width(kind)), all_h + 2.0, 0.0, 0.0),
            // The circle alone: its name has the room beside it.
            Shape::Lollipop => (LOLLIPOP, LOLLIPOP, 0.0, 0.0),
            // A port's square, with room for its name beside it, but for
            // what the room beside the box takes ([`port_name`]).
            Shape::Port | Shape::PortIn | Shape::PortOut => {
                if direction == Direction::Right {
                    let name =
                        (all_h + PORT / 2.0 + PORT_GAP - PORT_NAME_ROOM).clamp(0.0, PORT_NAME_CAP);
                    (PORT, PORT + 2.0 * name, 0.0, 0.0)
                } else {
                    let name =
                        (all_w + PORT / 2.0 + PORT_GAP - PORT_NAME_ROOM).clamp(0.0, PORT_NAME_CAP);
                    (PORT + 2.0 * name, PORT, 0.0, 0.0)
                }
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
            line: el.line,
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
            actor_style: skin.actor_style,
            round: look.round,
            aside: 0.0,
            inward_min_w: 0.0,
        },
    })
}

/// Whether the rules among words in brackets reach across a box of
/// `shape`: not in a use case, a circle, a hexagon or a diamond, where the
/// words stand in its middle, their rules as wide as they are.
pub(super) fn rules_across(shape: Shape) -> bool {
    !matches!(
        shape,
        Shape::UseCase | Shape::Lollipop | Shape::Hexagon | Shape::Diamond | Shape::Point
    )
}

/// Whether words in brackets stand at the left of a box of `shape`, as
/// PlantUML writes them in every box their rules cross (a cloud, a queue,
/// a person, an actor's words under its figure too) but a package, where
/// they stand in the middle under its tab.
pub(super) fn words_left(shape: Shape) -> bool {
    rules_across(shape) && shape != Shape::Package
}

/// The room an opened container keeps around what it holds, as
/// [`measure_element`] sizes one around a layout of its own.
pub(super) fn frame_of(item: &Item, skin: &Skin) -> graph::Frame {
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
        right: right + item.aside,
        min_width: min_width.max(item.inward_min_w),
        name,
    }
}

pub(super) fn min_width(shape: Shape, skin: &Skin) -> f32 {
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
pub(super) fn rows_of(
    el: &Element,
    look: &super::super::skin::Look,
    family: Family,
    left: bool,
    marks: Option<(&[Color], f32)>,
    mermaid: bool,
    wrap_width: Option<f32>,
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
        let val = stereotype.value.as_str();
        let is_sprite_tag = val.starts_with("$:")
            || val.starts_with("$archimate/")
            || (val.starts_with('#') && val.contains("$:"));
        let shown = if is_sprite_tag {
            format!("<{val}>")
        } else {
            format!("«{val}»")
        };
        let block = text::block(&shown, look.stereo, family)
            .map_err(|err| Declined::at(stereotype.line, err))?;
        rows.push(head(block.written_on(stereotype.line)));
    }
    let name_font = if el.shape == Shape::Abstract {
        look.font.italic()
    } else {
        look.font
    };
    let wrap =
        wrap_width.filter(|_| !matches!(el.shape, Shape::Port | Shape::PortIn | Shape::PortOut));
    let mut name = if el.shape == Shape::Note || el.described {
        el.label.measure_written_wrapped(name_font, family, wrap)?
    } else {
        el.label.measure_wrapped(name_font, family, wrap)?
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
    let split_compartments = split_compartments(el);
    let key = |block: usize, slot: super::super::Slot| (block, (!parted).then_some(slot));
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
    // Without explicit separators (`--`, `==`), UML classes partition
    // attributes above a solid rule and methods below (as PlantUML does).
    let ordered: Vec<Option<&Member>> = if split_compartments {
        let mut out: Vec<Option<&Member>> = el
            .members
            .iter()
            .filter(|m| {
                matches!(
                    m,
                    Member::Text {
                        slot: super::super::Slot::Attribute,
                        ..
                    }
                )
            })
            .map(Some)
            .collect();
        out.push(None);
        out.extend(
            el.members
                .iter()
                .filter(|m| {
                    matches!(
                        m,
                        Member::Text {
                            slot: super::super::Slot::Method,
                            ..
                        }
                    )
                })
                .map(Some),
        );
        out
    } else {
        el.members.iter().map(Some).collect()
    };
    let mut block = 0;
    for member in ordered {
        let Some(member) = member else {
            rows.push(Row::Rule(Dash::Solid));
            continue;
        };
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
                let block = if mermaid && !breaks(member) {
                    // Mermaid class members are literal text, not PlantUML
                    // Creole: keep `# double price`, `~ pkg`, and `- name`
                    // verbatim instead of Creole lists or tilde escapes (REQ-218).
                    let style = Style::from(look.member);
                    let lines = written
                        .value
                        .split('\n')
                        .map(|line| vec![(line.to_owned(), style)])
                        .collect();
                    text::styled(lines, look.member, family).written_on(written.line)
                } else if signed.is_none() && !breaks(member) && mark::split(text).is_some() {
                    let escaped = crate::common::Text {
                        value: format!("~{}", text.value),
                        ..text.clone()
                    };
                    escaped.measure_written(look.member, family)?
                } else {
                    written.measure_written(look.member, family)?
                };
                let block = restyle(block, look.member, family, *italic, *underline);
                let block = ruled(block, look.border);
                if block.is_empty() {
                    continue;
                }
                rows.push(match signed {
                    Some((grounds, size)) => {
                        let method = *slot == super::super::Slot::Method;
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

/// Whether `el` has no explicit separators (`--`, `==`, titled rules) and
/// contains both attributes and methods on a class-like shape, so an
/// automatic solid separator rule partitions attributes above methods.
pub(super) fn split_compartments(el: &Element) -> bool {
    let breaks = |member: &Member| match member {
        Member::Rule(_) | Member::Heading(_) => true,
        Member::Text { text, .. } => mark::titled_rule(&text.value),
    };
    !el.members.iter().any(breaks)
        && matches!(
            el.shape,
            Shape::Class
                | Shape::Abstract
                | Shape::Interface
                | Shape::Entity
                | Shape::Annotation
                | Shape::Enum
        )
        && el.members.iter().any(|m| {
            matches!(
                m,
                Member::Text {
                    slot: super::super::Slot::Attribute,
                    ..
                }
            )
        })
        && el.members.iter().any(|m| {
            matches!(
                m,
                Member::Text {
                    slot: super::super::Slot::Method,
                    ..
                }
            )
        })
}

/// The row index within `node.item.rows[node.item.body..]` that draws
/// `el.members[member]`, accounting for skipped empty members and any
/// automatic attribute/method separator rule.
pub(super) fn member_row(el: &Element, member: usize) -> Option<usize> {
    if member >= el.members.len() {
        return None;
    }
    let visible = |m: &Member| match m {
        Member::Text { text, .. } | Member::Heading(text) => !text.value.is_empty(),
        Member::Rule(_) => true,
    };
    let mut row = 0;
    if split_compartments(el) {
        for (i, m) in el.members.iter().enumerate() {
            if matches!(
                m,
                Member::Text {
                    slot: super::super::Slot::Attribute,
                    ..
                }
            ) {
                if i == member {
                    return Some(row);
                }
                if visible(m) {
                    row += 1;
                }
            }
        }
        row += 1;
        for (i, m) in el.members.iter().enumerate() {
            if matches!(
                m,
                Member::Text {
                    slot: super::super::Slot::Method,
                    ..
                }
            ) {
                if i == member {
                    return Some(row);
                }
                if visible(m) {
                    row += 1;
                }
            }
        }
        return None;
    }
    for (i, m) in el.members.iter().enumerate() {
        if i == member {
            return Some(row);
        }
        if visible(m) {
            row += 1;
        }
    }
    None
}

/// The rules among a box's members (`-- Title --`) in the color of its
/// border, as the rules between them are, and none thicker than they
/// are, as PlantUML draws them.
pub(super) fn ruled(mut block: Block, border: Color) -> Block {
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
pub(super) fn data_rows(
    el: &Element,
    data: &str,
    look: &super::super::skin::Look,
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
pub(super) fn restyle(
    block: Block,
    font: Font,
    family: Family,
    italic: bool,
    underline: bool,
) -> Block {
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
pub(super) fn paints(
    el: &Element,
    look: &super::super::skin::Look,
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
pub(super) fn header_of(
    el: &Element,
) -> Result<Option<(Paint, Option<color::Gradient>)>, Declined> {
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
pub(super) fn fill_of(
    value: &str,
    line: usize,
) -> Result<(Paint, Option<color::Gradient>), Declined> {
    color::parse_fill(value).map_err(|err| Declined::at(line, err))
}

/// A border's color written on `line`.
pub(super) fn border_of(value: &str, line: usize) -> Result<Color, Declined> {
    color::parse(value)
        .map_err(|err| Declined::at(line, err))?
        .ok_or_else(|| Declined::at(line, "a border must not be transparent"))
}

/// The colors `note` was given itself, over its skin's `look`; none
/// where it was given none.
pub(super) fn note_colors(
    note: &super::super::Note,
    look: &super::super::skin::Look,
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
pub(super) fn legible_on(font: &mut Font, grounds: &[Color]) {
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
pub(super) fn link_blocks(link: &Link, skin: &Skin, family: Family) -> Result<Labeled, Declined> {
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
    let block = |text: &Option<crate::common::Text>, font, wrap: Option<f32>| match text {
        Some(text) if !link.hidden => text.measure_written_wrapped(font, family, wrap),
        _ => Ok(Block::empty()),
    };
    let words = block(&link.label, font, skin.wrap_width)?;
    let (label, note) = match &link.note {
        Some(note) if !link.hidden => {
            let (room, drawn) = link_note::measure(note, words, skin, family)?;
            (room, Some(drawn))
        }
        _ => (words, None),
    };
    Ok(Labeled {
        label,
        from_card: block(&link.from_card, plain, None)?,
        to_card: block(&link.to_card, plain, None)?,
        note,
        qualifiers: [
            block(&link.qualifiers[0], skin.class_box.member, None)?,
            block(&link.qualifiers[1], skin.class_box.member, None)?,
        ],
    })
}

pub(super) fn arrow_stroke_and_colors(
    skin: &Skin,
    edge: &Link,
) -> Result<(Stroke, Vec<Color>), Declined> {
    let parse_one = |value: &str| -> Result<Color, Declined> {
        let parsed = color::parse(value).map_err(|err| Declined::at(edge.line, err))?;
        let Some(c) = parsed else {
            return Err(Declined::at(
                edge.line,
                "an arrow color must not be transparent",
            ));
        };
        Ok(if skin.monochrome { c.gray() } else { c })
    };
    let color = match &edge.color {
        Some(value) => parse_one(value)?,
        None => skin.arrow.color,
    };
    let mut extra = Vec::with_capacity(edge.style.colors.len());
    for value in &edge.style.colors {
        extra.push(parse_one(value)?);
    }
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
    Ok((stroke, extra))
}
