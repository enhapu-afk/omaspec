//! A sheet of parts: the picture of a diagram without its lines and its
//! parts (the ground), and each part below it on its own, drawn in one
//! picture to rasterize and to upload for a glide that takes its parts
//! whole (docs/adr/0029); with a patch of each color its boxes are filled
//! with.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use iced::widget::image;
use iced::{Point, Rectangle, Size};
use omaspec_render::export::{self, tiny_skia::IntRect, usvg};
use omaspec_render::pick;

use super::raster::{Plan, Raster};

mod words;

use words::Loose;

/// Where each part of a picture lies on its sheet ([`sheet`]), by the
/// part's name (docs/adr/0029), and the colors its boxes are filled with.
#[derive(Debug, Default)]
pub struct Cutouts {
    pub parts: HashMap<String, Cutout>,
    /// How large the part of the diagram is that the ground's pixels
    /// cover, from its top left: the diagram, a little more to make whole
    /// pixels, as the overview it is drawn to covers it.
    ground: Size,
    /// A patch of each color the parts' shapes are filled with, by the
    /// color: what a glide fills a box's room with ([`super::sprite::draw`]),
    /// on the GPU with the sheet.
    swatches: HashMap<[u8; 3], Rectangle>,
}

/// How many pixels a side a patch of [`Cutouts::swatches`] is, and between
/// two of them: a glide takes its middle half, which no edge blurs.
const SWATCH: u32 = 8;
const SWATCH_GAP: u32 = 2;

/// A color as the patches of a sheet are told apart.
fn swatch_key(color: [f32; 3]) -> [u8; 3] {
    color.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// One part on a sheet.
#[derive(Debug, Clone)]
pub struct Cutout {
    /// Where its picture lies on the sheet, in the sheet's units.
    pub sheet: Rectangle,
    /// Where it is drawn in the diagram, in diagram units: as large as
    /// `sheet`.
    pub at: Rectangle,
    /// Its own outlines, which say how its box bends and how it is filled.
    pub outlines: pick::Fills,
    /// Its words apart, where a glide asked for them so ([`sheet`]), each
    /// run of them a picture of its own, in the order drawn: `sheet` then
    /// shows its shapes alone. With them the mark of its kind (a class's
    /// circle and letter): what keeps its size and travels as it is while
    /// the box around it changes its shape ([`super::morph`]).
    pub words: Option<Vec<Run>>,
}

/// One run of a part's words: a line of its title, a row, its mark.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// What it says: the same run in the picture before and in the new
    /// one says the same.
    pub text: String,
    /// Where its picture lies on the sheet, in the sheet's units.
    pub sheet: Rectangle,
    /// Where it is drawn in the diagram, in diagram units: as large as
    /// `sheet`, with what its letters reach past their line.
    pub at: Rectangle,
}

impl Raster {
    /// Whether the sheet has a part called `name`.
    pub fn has_part(&self, name: &str) -> bool {
        self.parts
            .as_ref()
            .is_some_and(|parts| parts.parts.contains_key(name))
    }

    /// How the box at `rect` of the part called `name` is filled and how
    /// its outline bends, read from that part's own outlines alone.
    pub fn outline(&self, name: &str, rect: Rectangle) -> (Option<[f32; 3]>, Option<pick::Bend>) {
        let Some(cutout) = self.parts.as_ref().and_then(|parts| parts.parts.get(name)) else {
            return (None, None);
        };
        let (x, y, w, h) = (rect.x, rect.y, rect.width, rect.height);
        (
            cutout.outlines.of(x, y, w, h),
            cutout.outlines.bend(x, y, w, h),
        )
    }

    /// How large the part of the diagram is that a sheet's ground covers,
    /// from its top left ([`Cutouts::ground`]).
    pub fn ground(&self) -> Option<Size> {
        Some(self.parts.as_ref()?.ground)
    }

    /// Where on a sheet its patch of `color` lies, in the units of its
    /// region: a box's own fill, read from its part ([`Self::outline`]).
    pub fn swatch(&self, color: [f32; 3]) -> Option<Rectangle> {
        self.parts
            .as_ref()?
            .swatches
            .get(&swatch_key(color))
            .copied()
    }

    /// The picture of the part `name` of a sheet, as a picture of its own:
    /// the sheet, placed so that the part lies at its place in the diagram.
    /// Its shapes alone where its words were asked for apart
    /// ([`Self::words`]).
    pub fn part(&self, name: &str) -> Option<(Raster, Rectangle)> {
        let cutout = self.parts.as_ref()?.parts.get(name)?;
        Some((self.placed(cutout.sheet, cutout.at), cutout.at))
    }

    /// The words of the part `name`, run by run: none where no glide
    /// asked for them apart.
    pub fn words(&self, name: &str) -> Option<&[Run]> {
        self.parts.as_ref()?.parts.get(name)?.words.as_deref()
    }

    /// The picture of `run`, one of [`Self::words`], as a picture of its
    /// own: the sheet, placed so that the run lies at its place in the
    /// diagram.
    pub fn run(&self, run: &Run) -> Raster {
        self.placed(run.sheet, run.at)
    }

    /// Where the part `name` does not run straight, across and down, as
    /// far from the left and the top of `rect` and no further than it
    /// ([`pick::Fills::stiff`]).
    pub fn stiff(&self, name: &str, rect: Rectangle) -> Option<[Vec<(f32, f32)>; 2]> {
        let cutout = self.parts.as_ref()?.parts.get(name)?;
        let within = |stiff: &[(f32, f32)], start: f32, length: f32| -> Vec<(f32, f32)> {
            stiff
                .iter()
                .map(|(from, to)| ((from - start).max(0.0), (to - start).min(length)))
                .filter(|(from, to)| to > from)
                .collect()
        };
        let [across, down] = cutout.outlines.stiff();
        Some([
            within(across, rect.x, rect.width),
            within(down, rect.y, rect.height),
        ])
    }

    /// Where the route `points` first crosses the own lines of the part
    /// `name`, walked from its first point: the point, and the one of
    /// `points` it comes after ([`pick::Fills::crossing`]).
    pub fn crossing(&self, name: &str, points: &[(f32, f32)]) -> Option<(usize, (f32, f32))> {
        let cutout = self.parts.as_ref()?.parts.get(name)?;
        points.windows(2).enumerate().find_map(|(at, pair)| {
            let (a, b) = (pair[0], pair[1]);
            let share = cutout.outlines.crossing(a, b)?;
            Some((at, (a.0 + (b.0 - a.0) * share, a.1 + (b.1 - a.1) * share)))
        })
    }

    /// The sheet placed so that its pixels at `sheet` lie on `at` in the
    /// diagram, at the scale they were drawn at.
    fn placed(&self, sheet: Rectangle, at: Rectangle) -> Raster {
        let k = at.width / sheet.width.max(f32::EPSILON);
        let mut part = self.clone();
        part.region = Rectangle::new(
            Point::new(
                at.x + (self.region.x - sheet.x) * k,
                at.y + (self.region.y - sheet.y) * k,
            ),
            Size::new(self.region.width * k, self.region.height * k),
        );
        part
    }
}

/// How far past a part's own pixels a glide may take it, in diagram
/// units: by its box's rectangle, which reaches this far past the box
/// (`morph::RIM`), a little more than its stroke.
const SHEET_REACH: f32 = 2.0;

/// Space between two parts on a sheet, in pixels at `scale`, so the blur
/// of one does not reach the next and a glide that takes a part a little
/// wider than its pixels takes nothing of another, nor of the ground.
fn sheet_gap(scale: f32) -> u32 {
    (SHEET_REACH * scale).ceil() as u32 + 3
}

/// How large a picture the GPU takes whole, in pixels: a larger one it
/// keeps as tiles of this size and draws them one beside the other
/// (`iced_wgpu`'s atlas). Where two of them meet on the middle of a
/// pixel of the screen, as they do when a glide begins, that pixel may
/// be left out: a hair of what lies under a box, across the box, for one
/// frame. So no part lies across two tiles that fits into one
/// ([`shelves`]).
const TILE: u32 = 2048;

/// What a [`sheet`] is drawn from: the ground of a picture that marks its
/// parts, and the picture itself, whose parts are drawn each on its own
/// (docs/adr/0029).
#[derive(Clone)]
pub struct Sheet {
    pub ground: Arc<usvg::Tree>,
    pub full: Arc<usvg::Tree>,
}

impl Sheet {
    /// The sheet of `drawn`; none when its parts are not marked, or its
    /// ground could not be made, and it fades rather than glides.
    pub fn of(drawn: &crate::worker::Drawn) -> Option<Self> {
        Some(Self {
            ground: Arc::clone(drawn.bare.as_ref().filter(|_| drawn.parts)?),
            full: Arc::clone(&drawn.tree),
        })
    }

    /// The sheet at `plan`, the words of the parts `apart` on pictures
    /// of their own ([`sheet`]).
    pub fn draw(&self, plan: Plan, apart: &HashSet<String>) -> Option<Raster> {
        sheet(&self.ground, &self.full, plan, apart)
    }
}

/// `ground` at `plan`, and below it each part of `full` on its own, on one
/// sheet: one picture to rasterize and to upload for a glide that takes
/// its parts whole (docs/adr/0029). The parts lie in rows as wide as the
/// ground, each part's own pixels and nothing else, on clear pixels.
///
/// A part named in `apart` is drawn in pieces: its shapes alone, and
/// each run of its words alone ([`Run`]). A box that changes its shape as
/// it glides draws its shapes longer or shorter where they run straight,
/// and its words as large as they are ([`super::sprite::railed`]).
pub fn sheet(
    ground: &usvg::Tree,
    full: &usvg::Tree,
    plan: Plan,
    apart: &HashSet<String>,
) -> Option<Raster> {
    use export::tiny_skia::{Pixmap, Transform};
    let scale = plan.scale;
    let (ground_w, ground_h) = (plan.part.width(), plan.part.height());
    let mut parts: Vec<Part<'_>> = Vec::new();
    gather_parts(full.root(), 1.0, &mut parts);
    // Each part's box in the diagram, its shadow too.
    let bounds: Vec<(usvg::NonZeroRect, &Part<'_>)> = parts
        .iter()
        .filter_map(|part| {
            let bounds = part
                .nodes
                .iter()
                .filter_map(|(node, _)| node.abs_layer_bounding_box())
                .reduce(|a, b| {
                    usvg::NonZeroRect::from_ltrb(
                        a.left().min(b.left()),
                        a.top().min(b.top()),
                        a.right().max(b.right()),
                        a.bottom().max(b.bottom()),
                    )
                    .unwrap_or(a)
                })?;
            Some((bounds, part))
        })
        .collect();
    let most = 4 * super::raster::OVERVIEW_PIXELS as u64;
    // The words of each part asked for apart.
    let apart: Vec<Option<Vec<Loose<'_>>>> = bounds
        .iter()
        .map(|(_, part)| apart.contains(&part.name).then(|| part.words()))
        .collect();
    let mut layout = shelves(&bounds, &apart, scale, ground_w, ground_h);
    // Too large at the ground's scale (packages in packages each as large as
    // all they hold): the parts drawn smaller, to be drawn larger as they
    // glide, rather than not at all.
    if layout.area() > most {
        let room = most.saturating_sub(u64::from(ground_w) * u64::from(ground_h)) as f32;
        let parts = (layout.area() - u64::from(ground_w) * u64::from(ground_h)).max(1) as f32;
        let smaller = scale * (room / parts).sqrt() * 0.9;
        layout = shelves(&bounds, &apart, smaller, ground_w, ground_h);
        if layout.area() > most {
            return None;
        }
    }
    let Shelves {
        part_scale,
        boxes,
        slots,
        words,
        width,
        height,
    } = layout;
    let outlines: Vec<pick::Fills> = boxes
        .iter()
        .map(|(_, part)| {
            pick::fills_of(part.nodes.iter().filter_map(|(node, _)| match node {
                usvg::Node::Group(group) => Some(group.as_ref()),
                _ => None,
            }))
        })
        .collect();
    // Below the parts, a patch of each color they are filled with, in
    // rows as wide as the sheet.
    let mut colors: Vec<[u8; 3]> = outlines
        .iter()
        .flat_map(pick::Fills::colors)
        .map(swatch_key)
        .collect();
    colors.sort_unstable();
    colors.dedup();
    let step = SWATCH + SWATCH_GAP;
    let across = ((width.saturating_sub(SWATCH_GAP)) / step).max(1);
    let rows = (colors.len() as u32).div_ceil(across);
    let patches_at = height + SWATCH_GAP;
    let height = height + rows * step;
    let base = export::rasterize_part(ground, scale, plan.part).ok()?;
    let mut pixmap = Pixmap::new(width.max(step + SWATCH_GAP), height)?;
    pixmap.draw_pixmap(
        0,
        0,
        base.as_ref(),
        &export::tiny_skia::PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    let region = plan.region();
    let mut swatches = HashMap::with_capacity(colors.len());
    for (index, color) in colors.into_iter().enumerate() {
        let index = index as u32;
        let (x, y) = (
            SWATCH_GAP + (index % across) * step,
            patches_at + (index / across) * step,
        );
        let mut paint = export::tiny_skia::Paint::default();
        paint.set_color_rgba8(color[0], color[1], color[2], 255);
        if let Some(rect) =
            export::tiny_skia::Rect::from_xywh(x as f32, y as f32, SWATCH as f32, SWATCH as f32)
        {
            pixmap.fill_rect(rect, &paint, Transform::identity(), None);
        }
        swatches.insert(
            color,
            Rectangle::new(
                Point::new(region.x + x as f32 / scale, region.y + y as f32 / scale),
                Size::new(SWATCH as f32 / scale, SWATCH as f32 / scale),
            ),
        );
    }
    let mut cutouts = HashMap::with_capacity(boxes.len());
    let on_sheet = |(sx, sy): (u32, u32), pixels: &IntRect| {
        Rectangle::new(
            Point::new(region.x + sx as f32 / scale, region.y + sy as f32 / scale),
            Size::new(
                pixels.width() as f32 / scale,
                pixels.height() as f32 / scale,
            ),
        )
    };
    let in_diagram = |pixels: &IntRect| {
        Rectangle::new(
            Point::new(
                pixels.x() as f32 / part_scale,
                pixels.y() as f32 / part_scale,
            ),
            Size::new(
                pixels.width() as f32 / part_scale,
                pixels.height() as f32 / part_scale,
            ),
        )
    };
    let whole = export::tiny_skia::Transform::identity();
    for ((((pixels, part), slot), words), outlines) in
        boxes.iter().zip(&slots).zip(words).zip(outlines)
    {
        let words = match words {
            None => {
                draw(&mut pixmap, &part.nodes, whole, *pixels, part_scale, *slot);
                None
            }
            Some(runs) => {
                draw(
                    &mut pixmap,
                    &part.shapes(),
                    whole,
                    *pixels,
                    part_scale,
                    *slot,
                );
                let runs = runs.into_iter().map(|(loose, pixels, slot)| {
                    let inside = loose.inside;
                    draw(&mut pixmap, &loose.nodes, inside, pixels, part_scale, slot);
                    Run {
                        text: loose.text,
                        sheet: on_sheet(slot, &pixels),
                        at: in_diagram(&pixels),
                    }
                });
                Some(runs.collect())
            }
        };
        cutouts.insert(
            part.name.clone(),
            Cutout {
                sheet: on_sheet(*slot, pixels),
                at: in_diagram(pixels),
                outlines,
                words,
            },
        );
    }
    // As the picture's own overview tells it, so the sheet under a glide
    // has the color the paper has before and after.
    let paper = super::raster::paper_of(&base);
    // The screen takes colors as they are, not multiplied by how much is
    // seen of them: the parts' blurred edges are.
    let (width, height) = (pixmap.width(), pixmap.height());
    let rgba = straight(pixmap, ground_h);
    let mut raster = Raster::new(
        image::Handle::from_rgba(width, height, rgba),
        Rectangle::new(
            region.position(),
            Size::new(width as f32 / scale, height as f32 / scale),
        ),
        paper,
    );
    raster.parts = Some(Arc::new(Cutouts {
        parts: cutouts,
        ground: region.size(),
        swatches,
    }));
    Some(raster)
}

/// One part of a picture: its name, and its groups, each with how much of
/// it the groups around it let be seen.
struct Part<'a> {
    name: String,
    nodes: Vec<(&'a usvg::Node, f32)>,
}

/// Draws `nodes`, each with how much of it is seen, at `slot` of
/// `pixmap`: the pixels `pixels` of the diagram at `part_scale`. `inside`
/// is what lies around them and they do not tell themselves
/// ([`Loose::inside`]).
fn draw(
    pixmap: &mut export::tiny_skia::Pixmap,
    nodes: &[(&usvg::Node, f32)],
    inside: export::tiny_skia::Transform,
    pixels: IntRect,
    part_scale: f32,
    (sx, sy): (u32, u32),
) {
    use export::tiny_skia::{Pixmap, PixmapPaint, Transform};
    // Diagram units onto those pixels, from their top left.
    let local = Transform::from_translate(-pixels.x() as f32, -pixels.y() as f32)
        .pre_scale(part_scale, part_scale)
        .pre_concat(inside);
    for (node, opacity) in nodes {
        // resvg draws a node from where its box begins: start there.
        let Some(bounds) = node.abs_layer_bounding_box() else {
            if let usvg::Node::Path(path) = node {
                let onto = local.post_translate(sx as f32, sy as f32);
                stroke_alone(pixmap, path, onto, *opacity);
            }
            continue;
        };
        let at = |onto: Transform| {
            onto.pre_concat(around(node))
                .pre_translate(bounds.x(), bounds.y())
        };
        if *opacity >= 0.999 {
            let onto = local.post_translate(sx as f32, sy as f32);
            let _ = export::render_node(node, at(onto), &mut pixmap.as_mut());
            continue;
        }
        // Seen through a group around it (a shadow's): drawn alone on a
        // picture of that size, then laid on at that strength.
        let Some(mut alone) = Pixmap::new(pixels.width(), pixels.height()) else {
            continue;
        };
        let _ = export::render_node(node, at(local), &mut alone.as_mut());
        pixmap.draw_pixmap(
            sx as i32,
            sy as i32,
            alone.as_ref(),
            &PixmapPaint {
                opacity: *opacity,
                ..PixmapPaint::default()
            },
            Transform::identity(),
            None,
        );
    }
}

/// Draws the stroke of `path`, a line straight across or straight down,
/// drawn alone: one that covers no area, so resvg, which draws a node
/// into its box, has none to draw it in. Among others in its group it is
/// drawn with them; alone, as the rule under a title is when the words
/// of its box lie apart, it is drawn here, in the one color it has.
fn stroke_alone(
    pixmap: &mut export::tiny_skia::Pixmap,
    path: &usvg::Path,
    onto: export::tiny_skia::Transform,
    opacity: f32,
) {
    let Some(stroke) = path.stroke().filter(|_| path.is_visible()) else {
        return;
    };
    let usvg::Paint::Color(color) = stroke.paint() else {
        return;
    };
    let mut paint = export::tiny_skia::Paint::default();
    let alpha = (stroke.opacity().get() * opacity).clamp(0.0, 1.0);
    paint.set_color_rgba8(
        color.red,
        color.green,
        color.blue,
        (alpha * 255.0).round() as u8,
    );
    paint.anti_alias = true;
    pixmap.stroke_path(
        path.data(),
        &paint,
        &stroke.to_tiny_skia(),
        onto.pre_concat(path.abs_transform()),
        None,
    );
}

/// The transform of what lies around `node`: resvg draws a group with
/// the group's own transform, anything else as it lies in the picture.
fn around(node: &usvg::Node) -> export::tiny_skia::Transform {
    match node {
        usvg::Node::Group(group) => match group.transform().invert() {
            Some(back) => group.abs_transform().pre_concat(back),
            None => group.abs_transform(),
        },
        other => other.abs_transform(),
    }
}

/// A run of words on a sheet: its pixels, and where they lie.
type Placed<'a> = (Loose<'a>, IntRect, (u32, u32));

/// The parts laid out on a sheet below its ground, drawn at `part_scale`.
struct Shelves<'a, 'b> {
    part_scale: f32,
    /// Each part's pixels at that scale, and the part.
    boxes: Vec<(IntRect, &'b Part<'a>)>,
    /// Where each lies on the sheet, in pixels.
    slots: Vec<(u32, u32)>,
    /// For a part whose words lie apart, each run of them: its pixels at
    /// that scale, and where they lie on the sheet.
    words: Vec<Option<Vec<Placed<'a>>>>,
    width: u32,
    height: u32,
}

impl Shelves<'_, '_> {
    fn area(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
}

/// The parts of `bounds` at `part_scale`, in rows as wide as the ground
/// below it, each `sheet_gap` from the next and from the edges, so nothing
/// a glide takes past a part reaches another. A part whose words lie
/// `apart` has a place for each run of them too.
fn shelves<'a, 'b>(
    bounds: &[(usvg::NonZeroRect, &'b Part<'a>)],
    apart: &[Option<Vec<Loose<'a>>>],
    part_scale: f32,
    ground_w: u32,
    ground_h: u32,
) -> Shelves<'a, 'b> {
    let gap = sheet_gap(part_scale);
    // From the pixel its left edge lies in to the one its right edge lies
    // in, a pixel more on each side for its blur.
    let pixels = |left: f32, top: f32, right: f32, bottom: f32| {
        IntRect::from_ltrb(
            (left * part_scale).floor() as i32 - 1,
            (top * part_scale).floor() as i32 - 1,
            (right * part_scale).ceil() as i32 + 1,
            (bottom * part_scale).ceil() as i32 + 1,
        )
    };
    let (boxes, loose): (Vec<(IntRect, &Part<'_>)>, Vec<_>) = bounds
        .iter()
        .zip(apart)
        .filter_map(|((bounds, part), apart)| {
            let at = pixels(bounds.left(), bounds.top(), bounds.right(), bounds.bottom())?;
            let runs = apart.as_ref().map(|runs| {
                runs.iter()
                    .filter_map(|run| {
                        let (left, top, right, bottom) = run.bounds;
                        Some((run.clone(), pixels(left, top, right, bottom)?))
                    })
                    .collect::<Vec<_>>()
            });
            Some(((at, *part), runs))
        })
        .unzip();
    let widest = boxes
        .iter()
        .map(|(b, _)| b.width())
        .chain(loose.iter().flatten().flatten().map(|(_, b)| b.width()))
        .max()
        .unwrap_or(0);
    let width = ground_w.max(widest + 2 * gap);
    let mut slots = Vec::with_capacity(boxes.len());
    let mut words = Vec::with_capacity(boxes.len());
    let (mut x, mut y, mut row) = (gap, ground_h + gap, 0u32);
    let mut place = |pixels: &IntRect| {
        let (w, h) = (pixels.width(), pixels.height());
        // Each turn takes it to the next row or the next tile: within
        // one tile ([`TILE`]) with the gap around it, where it fits.
        for _ in 0..6 {
            if x > gap && x + w + gap > width {
                (x, y, row) = (gap, y + row + gap, 0);
            }
            let (right, below) = ((x / TILE + 1) * TILE, (y / TILE + 1) * TILE);
            if h + 2 * gap <= TILE && y + h + gap > below {
                let free = if row > 0 { y + row + gap } else { y };
                (x, y, row) = (gap, free.max(below + gap), 0);
            } else if w + 2 * gap <= TILE && x + w + gap > right && right + gap + w + gap <= width {
                x = right + gap;
            } else if w + 2 * gap <= TILE && x + w + gap > right && x > gap {
                (x, y, row) = (gap, y + row + gap, 0);
            } else {
                break;
            }
        }
        let at = (x, y);
        x += w + gap;
        row = row.max(h);
        at
    };
    for ((pixels, _), runs) in boxes.iter().zip(loose) {
        slots.push(place(pixels));
        words.push(runs.map(|runs| {
            runs.into_iter()
                .map(|(run, pixels)| {
                    let at = place(&pixels);
                    (run, pixels, at)
                })
                .collect()
        }));
    }
    Shelves {
        part_scale,
        boxes,
        slots,
        words,
        width,
        height: y + row + gap,
    }
}

/// The sheet's pixels as the screen takes them: colors as they are, not
/// multiplied by how much is seen of them, as a part's blurred edges are;
/// and each clear pixel beside a part in its neighbor's color, so a part
/// scaled on the GPU blends its edge with its own color, not with black.
/// The ground, `ground` rows high, is opaque and stays as it is.
fn straight(pixmap: export::tiny_skia::Pixmap, ground: u32) -> Vec<u8> {
    let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
    let ground = ground as usize;
    let mut rgba = pixmap.take();
    for pixel in rgba[ground * w * 4..].as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        if alpha > 0 && alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    // One pass of bleeding: enough for a picture sampled between two
    // pixels.
    let seen: Vec<bool> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel[3] > 0)
        .collect();
    for y in ground..h {
        for x in 0..w {
            let at = y * w + x;
            if seen[at] {
                continue;
            }
            let neighbor = [
                (x > 0).then(|| at - 1),
                (x + 1 < w).then(|| at + 1),
                (y > ground).then(|| at - w),
                (y + 1 < h).then(|| at + w),
            ]
            .into_iter()
            .flatten()
            .find(|&n| seen[n]);
            if let Some(n) = neighbor {
                let color = [rgba[n * 4], rgba[n * 4 + 1], rgba[n * 4 + 2]];
                rgba[at * 4..at * 4 + 3].copy_from_slice(&color);
            }
        }
    }
    rgba
}

/// The own outlines of the parts `names` of the picture `tree`, each by
/// its name: what a mark laid on a box asks its shape, without a sheet
/// ([`super::fold::seats`]).
pub fn outlines_of(tree: &usvg::Tree, names: &HashSet<String>) -> HashMap<String, pick::Fills> {
    let mut parts: Vec<Part<'_>> = Vec::new();
    gather_parts(tree.root(), 1.0, &mut parts);
    parts
        .into_iter()
        .filter(|part| names.contains(&part.name))
        .map(|part| {
            let groups = part.nodes.iter().filter_map(|(node, _)| match node {
                usvg::Node::Group(group) => Some(group.as_ref()),
                _ => None,
            });
            let fills = pick::fills_of(groups);
            (part.name, fills)
        })
        .collect()
}

/// The groups of each part of the picture under `group`, by the part's
/// name, in the order drawn, each with how much of it `seen`, the groups
/// around it, let be seen: a shadow's 0.22.
fn gather_parts<'a>(group: &'a usvg::Group, seen: f32, parts: &mut Vec<Part<'a>>) {
    for node in group.children() {
        let usvg::Node::Group(inner) = node else {
            continue;
        };
        match omaspec_uml::part_of_id(inner.id()) {
            Some(name) => match parts.iter_mut().find(|part| part.name == name) {
                Some(part) => part.nodes.push((node, seen)),
                None => parts.push(Part {
                    name,
                    nodes: vec![(node, seen)],
                }),
            },
            None => gather_parts(inner, seen * inner.opacity().get(), parts),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a sheet drawn sharp, each part lies far enough from every other
    /// and from the ground that a glide taking it a little wider than its
    /// pixels takes nothing of them.
    #[test]
    fn a_sheet_keeps_its_parts_apart_at_any_scale() {
        let source = "@startuml\n[*] --> Idle\nIdle --> Busy : go\nBusy --> Idle : done\n@enduml\n";
        let drawn = super::super::testing::drawn(source, omaspec_core::Language::PlantUml);
        assert!(drawn.parts);
        let size = drawn.tree.size();
        let size = Size::new(size.width(), size.height());
        let plan = Plan::overview(size, 7.0).unwrap();
        let none = HashSet::new();
        let sheet = sheet(drawn.bare.as_ref().unwrap(), &drawn.tree, plan, &none).unwrap();
        let parts = sheet.parts.as_ref().unwrap();
        assert!(parts.parts.contains_key("state-Idle") && parts.parts.contains_key("state-Busy"));
        let reach = |r: Rectangle| {
            Rectangle::new(
                Point::new(r.x - SHEET_REACH, r.y - SHEET_REACH),
                Size::new(r.width + 2.0 * SHEET_REACH, r.height + 2.0 * SHEET_REACH),
            )
        };
        let ground_bottom = sheet.region.y + size.height;
        for (name, cutout) in &parts.parts {
            let wide = reach(cutout.sheet);
            assert!(wide.y >= ground_bottom, "{name} reaches the ground");
            for (other, them) in &parts.parts {
                if other != name {
                    assert!(
                        wide.intersection(&them.sheet).is_none(),
                        "{name} reaches {other}"
                    );
                }
            }
        }
    }

    /// The GPU keeps a sheet larger than its atlas in tiles, each drawn
    /// as a picture of its own, and a part across two of them can lose a
    /// row of pixels where they meet: no part lies across two, and no run
    /// of a part's words.
    #[test]
    fn no_part_lies_across_two_tiles() {
        let mut source = String::from("@startuml\nleft to right direction\n");
        for at in 0..16 {
            source.push_str(&format!(
                "state \"State number {at}\" as S{at}\nS{at} --> S{}\n",
                at + 1
            ));
        }
        source.push_str("@enduml\n");
        let drawn = super::super::testing::drawn(&source, omaspec_core::Language::PlantUml);
        let size = drawn.tree.size();
        let plan = Plan::overview(Size::new(size.width(), size.height()), 4.0).unwrap();
        let apart: HashSet<String> = (0..17).map(|at| format!("state-S{at}")).collect();
        let sheet = sheet(drawn.bare.as_ref().unwrap(), &drawn.tree, plan, &apart).unwrap();
        let image::Handle::Rgba { width, .. } = &sheet.handle else {
            panic!("a sheet is pixels");
        };
        assert!(*width > 2 * TILE, "a sheet of several tiles: {width}");
        let tiles = |rect: Rectangle| {
            let pixel = |at: f32, from: f32| ((at - from) * plan.scale).round() as u32;
            let (left, top) = (pixel(rect.x, sheet.region.x), pixel(rect.y, sheet.region.y));
            let right = pixel(rect.x + rect.width, sheet.region.x) - 1;
            let bottom = pixel(rect.y + rect.height, sheet.region.y) - 1;
            ((left / TILE, top / TILE), (right / TILE, bottom / TILE))
        };
        let (mut past_the_first, mut runs) = (0, 0);
        for (name, cutout) in &sheet.parts.as_ref().unwrap().parts {
            let (from, to) = tiles(cutout.sheet);
            assert_eq!(from, to, "{name} at {:?}", cutout.sheet);
            past_the_first += usize::from(from.0 > 0);
            for run in cutout.words.iter().flatten() {
                let (from, to) = tiles(run.sheet);
                assert_eq!(from, to, "{} of {name} at {:?}", run.text, run.sheet);
                runs += 1;
            }
        }
        assert!(past_the_first > 0 && runs >= 17, "{past_the_first} {runs}");
    }

    /// A sheet carries a patch of each color its parts' shapes are filled
    /// with, the color itself in its middle: a glide fills a box's room
    /// from it, and it is on the GPU with the sheet.
    #[test]
    fn a_sheet_has_a_patch_of_each_fill() {
        let source =
            "@startuml\n[*] --> Idle\nIdle --> Busy : go\nnote right of Busy : hot\n@enduml\n";
        let drawn = super::super::testing::drawn(source, omaspec_core::Language::PlantUml);
        let size = drawn.tree.size();
        let plan = Plan::overview(Size::new(size.width(), size.height()), 2.0).unwrap();
        let sheet = Sheet::of(&drawn)
            .unwrap()
            .draw(plan, &HashSet::new())
            .unwrap();
        let image::Handle::Rgba { width, pixels, .. } = &sheet.handle else {
            panic!("a sheet is pixels");
        };
        let mut colors = 0;
        for cutout in sheet.parts.as_ref().unwrap().parts.values() {
            for color in cutout.outlines.colors() {
                colors += 1;
                let patch = sheet.swatch(color).expect("a patch of each fill");
                let x = ((patch.center_x() - sheet.region.x) * plan.scale) as usize;
                let y = ((patch.center_y() - sheet.region.y) * plan.scale) as usize;
                let at = (y * *width as usize + x) * 4;
                for (channel, value) in color.iter().enumerate() {
                    let want = (value * 255.0).round() as i32;
                    let got = i32::from(pixels[at + channel]);
                    assert!((want - got).abs() <= 1, "{color:?} at {patch:?}");
                }
            }
        }
        assert!(colors > 0, "the states are filled");
        assert!(sheet.swatch([0.123, 0.456, 0.789]).is_none());
    }

    /// A shadow, a group seen at 0.22 around its box's part, is drawn on
    /// the sheet at that strength, not as solid black.
    #[test]
    fn a_part_s_shadow_is_drawn_at_its_strength() {
        let source = "@startuml\nskinparam shadowing true\nclass Loan\n@enduml\n";
        let drawn = super::super::testing::drawn(source, omaspec_core::Language::PlantUml);
        let size = drawn.tree.size();
        let plan = Plan::overview(Size::new(size.width(), size.height()), 2.0).unwrap();
        let none = HashSet::new();
        let sheet = sheet(drawn.bare.as_ref().unwrap(), &drawn.tree, plan, &none).unwrap();
        let cutout = sheet
            .parts
            .as_ref()
            .unwrap()
            .parts
            .values()
            .next()
            .unwrap()
            .clone();
        let image::Handle::Rgba { width, pixels, .. } = &sheet.handle else {
            panic!("a sheet is pixels");
        };
        // The shadow lies past the box's right edge, three units down.
        let k = 2.0;
        let x = ((cutout.sheet.x - sheet.region.x + cutout.sheet.width) * k) as usize - 4;
        let y = ((cutout.sheet.y - sheet.region.y + cutout.sheet.height / 2.0) * k) as usize;
        let alpha = pixels[(y * *width as usize + x) * 4 + 3];
        assert!((30..90).contains(&alpha), "the shadow's alpha {alpha}");
    }

    /// A clear pixel beside a part takes the part's color, so the GPU,
    /// blending the two while it scales the part, blends no black in.
    #[test]
    fn a_part_s_edge_bleeds_its_color_into_the_clear_pixels_beside_it() {
        use export::tiny_skia::{Color as Skia, Pixmap};
        let mut pixmap = Pixmap::new(3, 2).unwrap();
        pixmap.fill(Skia::TRANSPARENT);
        // The ground's row, then a half-seen red pixel and two clear ones.
        let data = pixmap.data_mut();
        data[..12].copy_from_slice(&[255, 255, 255, 255].repeat(3));
        data[12..16].copy_from_slice(&[100, 0, 0, 128]);
        let rgba = straight(pixmap, 1);
        assert_eq!(&rgba[12..16], &[199, 0, 0, 128], "demultiplied");
        assert_eq!(&rgba[16..20], &[199, 0, 0, 0], "bled into its neighbor");
        assert_eq!(&rgba[20..24], &[0, 0, 0, 0], "two pixels off, clear");
        assert_eq!(&rgba[..4], &[255, 255, 255, 255], "the ground as it is");
    }
}
