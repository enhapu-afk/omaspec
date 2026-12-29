//! Painting structure shapes, tabs, outlines, icons, and geometric paths.

use std::fmt::Write as _;

use super::super::skin::{ComponentStyle, Skin};
use super::super::{Direction, Shape};
use super::edges::{containers, paint_edges, paint_heads, paint_labels};
use super::notes::{Ways, paint_notes, sheet};
use super::rows::{Place, paint_rows, text_area};
use super::{
    CAP, CLOUD_BUMP, CLOUD_DIP, DEPTH, ICON_EDGE, ICON_H, ICON_W, Item, LOLLIPOP, LOLLIPOP_GAP,
    Names, PAD_X, PAD_Y, Placed, RULE, Row, Scene, shapes,
};
use crate::color::Paint;
use crate::graph::{self, Rect};
use crate::svg::{Canvas, Layer, Stroke, n};

pub(super) fn paint(canvas: &mut Canvas, skin: &Skin, scene: &Scene, names: &Names) {
    paint_shapes(canvas, skin, scene, (&mut Vec::new(), names));
    paint_edges(canvas, skin, scene, (&mut Vec::new(), names));
    let ways = Ways::of(scene);
    paint_notes(canvas, skin, scene, (&mut Vec::new(), names), &ways);
    paint_labels(canvas, scene, &containers(scene), (&mut Vec::new(), names));
    paint_heads(canvas, skin, scene, (&mut Vec::new(), names));
}

/// Each element in its part (docs/adr/0029): its shape and its words;
/// `path` is where `scene` is in the tree.
pub(super) fn paint_shapes(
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
            canvas.part_at(&names.node(path), Some(node.item.line), |canvas| {
                paint_shape(canvas, skin, node);
            });
        }
        if node.item.composite {
            paint_shapes(canvas, skin, &node.children, (path, names));
        }
        path.pop();
    }
}

pub(super) fn paint_shape(canvas: &mut Canvas, skin: &Skin, node: &Placed) {
    canvas.named(&node.item.name, |canvas| {
        canvas.linked(
            node.item.link.as_ref(),
            &[Layer::Frames, Layer::Front],
            |canvas| paint_box(canvas, skin, node),
        );
    });
}

/// An element's shape and its words.
pub(super) fn paint_box(canvas: &mut Canvas, skin: &Skin, node: &Placed) {
    let rect = node.rect;
    let round = node
        .item
        .round
        .unwrap_or(skin.round)
        .min(rect.w / 2.0)
        .min(rect.h / 2.0)
        .max(0.0);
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
                let top = figure_top(node);
                let cx = rect.x + rect.w / 2.0;
                node.item.actor_style.paint(
                    canvas,
                    Layer::Frames,
                    cx,
                    top,
                    node.item.fill,
                    node.item.border,
                );
                if node.item.business {
                    let (head, r) = node.item.actor_style.head(cx, top);
                    shapes::head_stroke(canvas, head, r, node.item.border);
                }
            }
            Shape::Robust(kind) => {
                let top = figure_top(node);
                shapes::paint_figure(canvas, kind, rect, top, node.item.fill, node.item.border);
            }
            Shape::Lollipop => paint_lollipop(canvas, rect, node.item.fill, node.item.border),
            // Its square, on the border its lines meet ([`ports`]).
            Shape::Port | Shape::PortIn | Shape::PortOut => canvas.rect(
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
pub(super) fn band_bottom(node: &Placed) -> f32 {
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
pub(super) fn rule_span(shape: Shape, area: Rect) -> (f32, f32) {
    let inset = match shape {
        Shape::Cloud => CLOUD_DIP,
        _ => 0.0,
    };
    (area.x + inset, area.x + area.w - inset)
}

/// The height of an actor's stick figure above its words.
pub(crate) const ACTOR_FIGURE: f32 = 46.0;

/// Where a figure's band starts in `node`: under its stereotypes, as its
/// rows are drawn ([`paint_rows`]); at its top where it has none.
pub(super) fn figure_top(node: &Placed) -> f32 {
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

pub(super) fn paint_actor(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Stroke) {
    crate::actors::ActorStyle::Stickman.paint(
        canvas,
        Layer::Frames,
        rect.x + rect.w / 2.0,
        rect.y,
        fill,
        stroke,
    );
}

/// The corners of a diamond in `rect`, from its top round.
pub(super) fn diamond(rect: Rect) -> [(f32, f32); 4] {
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    [
        (cx, rect.y),
        (rect.x + rect.w, cy),
        (cx, rect.y + rect.h),
        (rect.x, cy),
    ]
}

/// A lollipop's circle at the top of `rect`, its name under it.
pub(super) fn paint_lollipop(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Stroke) {
    let r = rect.w.min(rect.h) / 2.0;
    canvas.ellipse(
        Layer::Frames,
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0),
        (r, r),
        fill,
        Some(stroke),
    );
}

/// Where a circle's words stand, all of them: over it and under it
/// ([`lollipop_words`]).
pub(super) fn lollipop_name(node: &Placed) -> Rect {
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
pub(super) fn lollipop_words(node: &Placed) -> (Rect, Rect) {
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
pub(super) fn lollipop_split(node: &Placed) -> usize {
    let rows = node.item.rows.len();
    match !node.item.beside && node.item.name_before {
        true => rows,
        false => node.item.figure.unwrap_or(0).min(rows),
    }
}

/// The room a circle's words take around it ([`lollipop_words`]): along
/// the flow over and under it (across it in a flow to the right), and
/// across it what they reach past its sides.
pub(super) fn lollipop_rooms_of(
    rows: &[Row],
    split: usize,
    direction: Direction,
) -> [graph::open::Room; 4] {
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
            Room::OverhangBefore(past),
            Room::OverhangAfter(past),
        ],
        Direction::Right => [
            Room::OverhangBefore(height(over)),
            Room::OverhangAfter(height(under)),
            Room::Ahead(past),
            Room::Behind(past),
        ],
    }
}

pub(super) fn paint_node(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Stroke) {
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

pub(super) fn paint_cylinder(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Stroke) {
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
pub(super) fn paint_tab(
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
pub(super) fn tab_foot(
    canvas: &mut Canvas,
    rect: Rect,
    (tab_w, banner): (f32, f32),
    stroke: Stroke,
) {
    let top = rect.y + banner;
    let foot = rect.x + tab_w + tab_slant(rect.w, tab_w);
    canvas.line(Layer::Frames, (rect.x, top), (foot, top), stroke);
}

/// How far a tab's right side slants out from its top to its foot, as
/// PlantUML 1.2026 draws a package's and a folder's tab; none where the
/// body leaves no room for it.
pub(super) const SLANT: f32 = 7.0;

pub(super) fn tab_slant(box_w: f32, tab_w: f32) -> f32 {
    SLANT.min((box_w - tab_w - 1.0).max(0.0))
}

/// The tab and the body in one rounded outline. The foot of the tab,
/// where it slants out onto the body, stays sharp; only the outer
/// corners turn.
pub(super) fn tab_path(rect: Rect, tab_w: f32, banner: f32, r: f32) -> String {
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
pub(super) fn header_width(node: &Placed) -> f32 {
    name_width(&node.item)
}

/// The width of the rows that name `item`.
pub(super) fn name_width(item: &Item) -> f32 {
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
pub(super) const FOLDER_TAB: f32 = 46.0;

/// How far from a use case's middle, of its width or height, a note's
/// tail meets its ellipse: where the outline still faces the note.
pub(super) const ELLIPSE_REACH: f32 = 0.3;

/// How far beside a package's tab a note's tail may come down to its
/// body, not over the tab's corner.
pub(super) const TAB_CLEAR: f32 = 8.0;

/// A package's or a folder's tab as [`paint_tab`] draws it.
pub(super) fn drawn_tab(node: &Placed) -> Rect {
    tab_of(node.rect, &node.item)
}

/// The tab of package or folder `item` drawn in `rect`, as [`paint_tab`]
/// draws it; as wide as `rect` where it draws none.
pub(super) fn tab_of(rect: Rect, item: &Item) -> Rect {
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
pub(super) fn onto_tab(end: &Placed, points: &mut [crate::graph::route::Point], at_start: bool) {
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
pub(super) fn tab_width(box_w: f32, label_w: f32) -> f32 {
    let wanted = label_w + PAD_X * 2.0;
    if box_w <= wanted {
        return box_w.max(1.0);
    }
    wanted.max(28.0)
}

/// A UML 2 component's mark in its top right corner: a small box with
/// two smaller ones across its left edge, filled as the component is, as
/// PlantUML 1.2026 draws it.
pub(super) fn component_icon(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Stroke) {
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
pub(super) fn uml1_marks(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Stroke) {
    let (w, h) = (ICON_W, 5.0);
    let x = rect.x - w / 2.0;
    for y in [rect.y + 8.0, rect.y + 8.0 + h + 4.0] {
        canvas.rect(Layer::Frames, (x, y, w, h), 0.0, fill, Some(stroke));
    }
}

pub(super) fn dog_ear(canvas: &mut Canvas, rect: Rect, fill: Paint, stroke: Stroke) {
    sheet(canvas, rect, fill, stroke, None);
}

/// How far the corner of a sheet in `rect` is folded.
pub(super) fn fold_of(rect: Rect) -> f32 {
    12.0_f32.min(rect.w / 3.0).min(rect.h / 3.0).max(2.0)
}

/// A cloud: the box with a scalloped edge, bumps all round it whose
/// tops touch the box and whose dips stand [`CLOUD_DIP`] inside, as
/// PlantUML draws one, so what it holds stays clear of its edge. A cloud
/// stretched from one outline left its words and boxes poking out of the
/// dips.
pub(super) fn cloud_path(rect: Rect) -> String {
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
pub(super) const HEX_INSET: f32 = 18.0;

pub(super) fn hexagon(rect: Rect) -> [(f32, f32); 6] {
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
