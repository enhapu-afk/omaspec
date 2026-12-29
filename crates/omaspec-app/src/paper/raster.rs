//! The diagram as pixels for the screen, in two layers. The overview shows
//! the whole diagram, at most [`OVERVIEW_PIXELS`] large; that is sharp
//! unless a large diagram is zoomed in. Then the detail shows the visible
//! part at full resolution on top of it, with a margin so short pans need
//! nothing new. Rasterizing runs in the background; until it is done, the
//! layers on screen are drawn scaled. New pixels are shown only once they
//! are on the GPU: iced uploads large images in the background and draws
//! nothing meanwhile, so the paper would flash empty after every save.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use iced::widget::image;
use iced::{Color, Point, Rectangle, Size, Task, Vector};
use iced_runtime::image::Allocation;
use omaspec_render::export::{self, tiny_skia::IntRect, usvg};

use super::Message;
use super::sheet::{Cutouts, Sheet};
use crate::worker::blocking;

/// Largest overview, in pixels.
pub(super) const OVERVIEW_PIXELS: f32 = 16_000_000.0;
/// The detail reaches up to this share of the visible size beyond each edge.
const MARGIN: f32 = 0.25;
/// Soft pixel ceiling for the pan margin around [`Plan::detail`]: the visible
/// viewport itself is always rasterized at full `scale`, while the extra
/// margin shrinks on very large or HiDPI viewports to keep CPU rasterization
/// and GPU upload fast.
const DETAIL_MARGIN_BUDGET: f32 = 8_000_000.0;
/// Step factor when growing a large diagram's overview on zoom-in, so
/// consecutive zoom steps reuse it without re-rasterizing on every notch.
const OVERVIEW_STEP: f32 = 1.5;

/// Pixels to draw: `part` of the diagram drawn at `scale` pixels per unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    pub scale: f32,
    pub part: IntRect,
}

impl Plan {
    /// The whole diagram, as sharp as `scale` asks but at most
    /// [`OVERVIEW_PIXELS`].
    pub fn overview(diagram: Size, scale: f32) -> Option<Self> {
        let scale = scale.min(overview_limit(diagram));
        let part = pixels(Rectangle::with_size(diagram), diagram, scale)?;
        Some(Self { scale, part })
    }

    /// The whole diagram for an interactive view at `scale`, keeping `current`
    /// on large diagrams whenever it is already sharp enough and not more than
    /// twice as dense as the view (so bilinear GPU downscaling stays crisp and
    /// zooming in or out avoids redundant multi-megapixel re-rasterizations).
    pub fn overview_for(
        diagram: Size,
        scale: f32,
        sharper_pixels: f32,
        current: Option<Self>,
    ) -> Option<Self> {
        let sharper = scale * 2.0;
        let pixels = diagram.width * diagram.height * sharper * sharper;
        if pixels <= sharper_pixels {
            return Self::overview(diagram, sharper);
        }
        let limit = overview_limit(diagram);
        let wanted = scale.min(limit);
        if let Some(current) = current {
            if current.scale >= wanted && current.scale <= sharper {
                return Some(current);
            }
            if current.scale < wanted {
                return Self::overview(diagram, (scale * OVERVIEW_STEP).min(limit));
            }
        }
        Self::overview(diagram, wanted)
    }

    /// The `visible` part of the diagram at `scale`, when the overview is
    /// not sharp there. Keeps `current` while it still covers what is
    /// visible.
    pub fn detail(
        diagram: Size,
        scale: f32,
        visible: Rectangle,
        current: Option<Self>,
    ) -> Option<Self> {
        if scale <= overview_limit(diagram) {
            return None;
        }
        let seen = pixels(visible, diagram, scale)?;
        if let Some(current) = current
            && current.scale == scale
            && current.part.contains(&seen)
        {
            return Some(current);
        }
        let seen_area = seen.width() as f32 * seen.height() as f32;
        let max_linear = (DETAIL_MARGIN_BUDGET / seen_area.max(1.0)).sqrt();
        let margin_share = ((max_linear - 1.0) * 0.5).clamp(0.0, MARGIN);
        let margin = Vector::new(visible.width * margin_share, visible.height * margin_share);
        let wide = Rectangle::new(
            visible.position() - margin,
            visible.size() + Size::new(margin.x, margin.y) * 2.0,
        );
        Some(Self {
            scale,
            part: pixels(wide, diagram, scale)?,
        })
    }

    /// The stretch of `band`, a heading the pane holds at its `edge`
    /// (REQ-073), that lies along what is `visible`, at `scale`, when the
    /// overview is not sharp there: the band itself has scrolled out of
    /// sight, so the detail never shows it. Keeps `current` while it still
    /// covers that stretch.
    pub fn band(
        diagram: Size,
        scale: f32,
        band: Rectangle,
        top: bool,
        visible: Rectangle,
        current: Option<Self>,
    ) -> Option<Self> {
        if scale <= overview_limit(diagram) {
            return None;
        }
        let along = |margin: f32| match top {
            true => Rectangle::new(
                Point::new(visible.x - margin, band.y),
                Size::new(visible.width + 2.0 * margin, band.height),
            ),
            false => Rectangle::new(
                Point::new(band.x, visible.y - margin),
                Size::new(band.width, visible.height + 2.0 * margin),
            ),
        };
        let seen = pixels(along(0.0).intersection(&band)?, diagram, scale)?;
        if let Some(current) = current
            && current.scale == scale
            && current.part.contains(&seen)
        {
            return Some(current);
        }
        let margin = MARGIN
            * match top {
                true => visible.width,
                false => visible.height,
            };
        Some(Self {
            scale,
            part: pixels(along(margin).intersection(&band)?, diagram, scale)?,
        })
    }

    /// The area of the diagram the pixels show, in diagram units.
    pub fn region(self) -> Rectangle {
        let s = self.scale;
        Rectangle::new(
            Point::new(self.part.x() as f32 / s, self.part.y() as f32 / s),
            Size::new(self.part.width() as f32 / s, self.part.height() as f32 / s),
        )
    }
}

/// The largest scale at which the whole diagram fits the overview.
fn overview_limit(diagram: Size) -> f32 {
    (OVERVIEW_PIXELS / (diagram.width * diagram.height).max(1.0)).sqrt()
}

/// The pixels showing `area` of the diagram at `scale`, rounded outwards;
/// `None` if `area` misses the diagram.
fn pixels(area: Rectangle, diagram: Size, scale: f32) -> Option<IntRect> {
    let area = area.intersection(&Rectangle::with_size(diagram))?;
    IntRect::from_ltrb(
        (area.x * scale).floor() as i32,
        (area.y * scale).floor() as i32,
        ((area.x + area.width) * scale).ceil() as i32,
        ((area.y + area.height) * scale).ceil() as i32,
    )
}

/// Pixels ready for the screen.
#[derive(Debug, Clone)]
pub struct Raster {
    pub handle: image::Handle,
    /// The area of the diagram they show, in diagram units.
    pub region: Rectangle,
    /// The color of the top-left pixel: for the whole diagram, the paper it
    /// lies on, white or what the diagram asks for.
    pub paper: Color,
    /// Keeps the pixels on the GPU while they are shown.
    _allocation: Option<Allocation>,
    /// A sheet's parts: where each of them lies on it ([`super::sheet`]).
    pub parts: Option<Arc<Cutouts>>,
}

impl Raster {
    /// `handle`, the pixels of `region` of a diagram on `paper`, not yet
    /// on the GPU.
    pub(super) fn new(handle: image::Handle, region: Rectangle, paper: Color) -> Raster {
        Raster {
            handle,
            region,
            paper,
            _allocation: None,
            parts: None,
        }
    }

    /// A white picture of `width` by `height` pixels, of a diagram as
    /// large in its own units.
    #[cfg(test)]
    pub fn blank(width: u32, height: u32) -> Raster {
        Raster {
            handle: image::Handle::from_rgba(
                width,
                height,
                vec![255u8; width as usize * height as usize * 4],
            ),
            region: Rectangle::with_size(Size::new(width as f32, height as f32)),
            paper: Color::WHITE,
            _allocation: None,
            parts: None,
        }
    }

    /// A picture of `width` by `height` pixels, each `paint`ed by its
    /// column and row, of a diagram as large in its own units.
    #[cfg(test)]
    pub fn painted(width: u32, height: u32, paint: impl Fn(u32, u32) -> [u8; 4]) -> Raster {
        let pixels = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| paint(x, y))
            .collect::<Vec<u8>>();
        Raster {
            handle: image::Handle::from_rgba(width, height, pixels),
            region: Rectangle::with_size(Size::new(width as f32, height as f32)),
            paper: Color::WHITE,
            _allocation: None,
            parts: None,
        }
    }

    /// How many pixels it has, across and down; `None` unless they are
    /// held in memory.
    pub fn pixels(&self) -> Option<(u32, u32)> {
        match &self.handle {
            image::Handle::Rgba { width, height, .. } => Some((*width, *height)),
            _ => None,
        }
    }
}

/// A copy is made while both of its sides have this many pixels.
const SMALLEST: usize = 48;
/// At most this many copies: the last shows a picture at a 64th.
const HALVES: usize = 6;

/// Copies of `raster` for showing it small: each half as wide and as high
/// as the one before. The GPU fills a pixel from the four texels around
/// one point, so a picture drawn at less than half its size loses its
/// thin lines, a few with every step of a zoom; a copy near the size it
/// is shown at keeps them. None for pixels that are not held in memory.
pub fn halves(raster: &Raster) -> Vec<Raster> {
    let image::Handle::Rgba {
        width,
        height,
        pixels,
        ..
    } = &raster.handle
    else {
        return Vec::new();
    };
    let (mut w, mut h) = (*width as usize, *height as usize);
    let mut out: Vec<Raster> = Vec::new();
    let mut last: Option<Vec<u8>> = None;
    while out.len() < HALVES && w >= 2 * SMALLEST && h >= 2 * SMALLEST {
        let from: &[u8] = last.as_deref().unwrap_or(pixels);
        if from.len() < w * h * 4 {
            break;
        }
        let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
        let mut half = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            let (top, bottom) = (2 * y * w, (2 * y + 1).min(h - 1) * w);
            for x in 0..nw {
                let (left, right) = (2 * x, (2 * x + 1).min(w - 1));
                let texels = [top + left, top + right, bottom + left, bottom + right];
                let at = (y * nw + x) * 4;
                for channel in 0..4 {
                    let sum: u32 = texels
                        .iter()
                        .map(|&texel| u32::from(from[texel * 4 + channel]))
                        .sum();
                    half[at + channel] = ((sum + 2) / 4) as u8;
                }
            }
        }
        out.push(Raster {
            handle: image::Handle::from_rgba(nw as u32, nh as u32, half.clone()),
            region: raster.region,
            paper: raster.paper,
            _allocation: None,
            parts: None,
        });
        last = Some(half);
        (w, h) = (nw, nh);
    }
    out
}

/// Makes the [`halves`] of `raster` in the background and uploads them;
/// `done` makes the message for each, with its place among them.
pub fn ask_halves(
    raster: Raster,
    done: impl Fn(usize, Option<Raster>) -> Message + Clone + Send + 'static,
) -> Task<Message> {
    Task::perform(blocking(move || halves(&raster)), Option::unwrap_or_default).then(
        move |copies: Vec<Raster>| {
            let done = done.clone();
            Task::batch(copies.into_iter().enumerate().map(move |(at, copy)| {
                let done = done.clone();
                upload(copy).map(move |copy| done(at, copy))
            }))
        },
    )
}

/// The color of the paper `pixmap` is drawn on (opaque, on white): the one
/// most of the pixels along its sides have. One corner alone may lie on a
/// frame's line, a rounded ground's corner or a title's rule.
pub(super) fn paper_of(pixmap: &export::tiny_skia::Pixmap) -> Color {
    /// How many pixels are looked at along each side.
    const ALONG: u32 = 24;
    let (w, h) = (pixmap.width(), pixmap.height());
    let mut seen: Vec<([u8; 3], u32)> = Vec::new();
    let mut count = |x: u32, y: u32| {
        let Some(p) = pixmap.pixel(x.min(w.saturating_sub(1)), y.min(h.saturating_sub(1))) else {
            return;
        };
        let color = [p.red(), p.green(), p.blue()];
        match seen.iter_mut().find(|(c, _)| *c == color) {
            Some((_, n)) => *n += 1,
            None => seen.push((color, 1)),
        }
    };
    for step in 0..=ALONG {
        let (x, y) = (
            (w.saturating_sub(1)) * step / ALONG,
            (h.saturating_sub(1)) * step / ALONG,
        );
        // A pixel in from each side: a frame may run along the very edge.
        for inset in [0, 2] {
            count(x, inset);
            count(x, h.saturating_sub(1 + inset));
            count(inset, y);
            count(w.saturating_sub(1 + inset), y);
        }
    }
    // The first seen among those seen as often, so the answer is the same
    // each time.
    let mut best: Option<([u8; 3], u32)> = None;
    for (color, n) in seen {
        if best.is_none_or(|(_, most)| n > most) {
            best = Some((color, n));
        }
    }
    best.map_or(Color::WHITE, |([r, g, b], _)| Color::from_rgb8(r, g, b))
}

pub fn render(tree: &usvg::Tree, plan: Plan) -> Option<Raster> {
    let pixmap = export::rasterize_part(tree, plan.scale, plan.part).ok()?;
    let paper = paper_of(&pixmap);
    Some(Raster {
        paper,
        handle: image::Handle::from_rgba(pixmap.width(), pixmap.height(), pixmap.take()),
        region: plan.region(),
        _allocation: None,
        parts: None,
    })
}

/// Uploads the pixels to the GPU; `None` if that failed.
fn upload(raster: Raster) -> Task<Option<Raster>> {
    iced_runtime::image::allocate(raster.handle.clone()).map(move |allocation| {
        Some(Raster {
            _allocation: Some(allocation.ok()?),
            ..raster.clone()
        })
    })
}

/// How long the raster before stays under a new one ([`Layer::under`]).
const UNDER: Duration = Duration::from_millis(400);

/// One layer: the raster on screen and the newest request for it.
#[derive(Default)]
pub struct Layer {
    pub shown: Option<Raster>,
    /// The raster shown before the one on screen, and since when it is
    /// not: drawn under the new one for a moment ([`Self::under`]).
    before: Option<(Raster, iced::time::Instant)>,
    /// The diagram changed since the raster on screen was asked for: the
    /// next one is another picture and takes nothing under it.
    changed: bool,
    /// What the newest request asks for.
    pub asked: Option<Plan>,
    /// Numbers the requests; one that is no longer the newest gives up.
    latest: Arc<AtomicU64>,
}

impl Layer {
    /// Rasterizes `plan` in the background after `delay` (zooming in steps
    /// should not rasterize every step), unless that is asked already.
    /// `None` empties the layer. `done` makes the answer message.
    pub fn ask(
        &mut self,
        plan: Option<Plan>,
        tree: &Arc<usvg::Tree>,
        delay: Duration,
        done: fn(u64, Option<Raster>) -> Message,
    ) -> Task<Message> {
        let tree = Arc::clone(tree);
        self.request(plan, delay, done, move |plan| render(&tree, plan))
    }

    /// [`Self::ask`] for the [`Sheet`] `sheet`, the words of its parts
    /// `apart` on pictures of their own.
    pub fn ask_sheet(
        &mut self,
        plan: Option<Plan>,
        sheet: Sheet,
        apart: std::collections::HashSet<String>,
        done: fn(u64, Option<Raster>) -> Message,
    ) -> Task<Message> {
        self.request(plan, Duration::ZERO, done, move |plan| {
            sheet.draw(plan, &apart)
        })
    }

    fn request(
        &mut self,
        plan: Option<Plan>,
        delay: Duration,
        done: fn(u64, Option<Raster>) -> Message,
        draw: impl FnOnce(Plan) -> Option<Raster> + Send + 'static,
    ) -> Task<Message> {
        if self.under(crate::clock::now()).is_none() {
            self.before = None;
        }
        if plan == self.asked {
            return Task::none();
        }
        self.asked = plan;
        let seq = self.latest.fetch_add(1, Ordering::Relaxed) + 1;
        let Some(plan) = plan else {
            self.shown = None;
            self.before = None;
            return Task::none();
        };
        let latest_worker = Arc::clone(&self.latest);
        let latest_upload = Arc::clone(&self.latest);
        // A recording runs its tasks at once, on a clock of its own: no
        // newer request can come while this one waits.
        let delay = if crate::clock::recording() {
            Duration::ZERO
        } else {
            delay
        };
        Task::perform(
            async move {
                if !crate::worker::wait_while_latest(delay, Arc::clone(&latest_worker), seq).await {
                    return None;
                }
                blocking(move || {
                    if latest_worker.load(Ordering::Relaxed) != seq {
                        return None;
                    }
                    draw(plan)
                })
                .await
                .flatten()
            },
            std::convert::identity,
        )
        .then(move |raster| match raster {
            Some(raster) if latest_upload.load(Ordering::Relaxed) == seq => upload(raster),
            _ => Task::done(None),
        })
        .map(move |raster| done(seq, raster))
    }

    /// Shows a finished raster unless a newer one was asked for since;
    /// says whether it did.
    pub fn receive(&mut self, seq: u64, raster: Option<Raster>) -> bool {
        if let Some(raster) = raster
            && seq == self.latest.load(Ordering::Relaxed)
        {
            let before = self.shown.replace(raster);
            self.before = before
                .filter(|_| !self.changed)
                .map(|before| (before, crate::clock::now()));
            self.changed = false;
            return true;
        }
        false
    }

    /// The raster shown before the one on screen, for [`UNDER`] after it
    /// was replaced: drawn under the new one, which covers it. Sharper
    /// pixels of the same picture come in after a zoom, and for the frame
    /// in which they did not reach the screen yet the pane showed its
    /// paper alone, a flicker with every zoom.
    pub fn under(&self, now: iced::time::Instant) -> Option<&Raster> {
        self.before
            .as_ref()
            .filter(|(_, since)| now.saturating_duration_since(*since) < UNDER)
            .map(|(raster, _)| raster)
    }

    /// Whether `seq` is the raster asked for last.
    pub fn is_latest(&self, seq: u64) -> bool {
        seq == self.latest.load(Ordering::Relaxed)
    }

    /// Forgets what was asked, so the next request renders again: the
    /// diagram changed.
    pub fn forget(&mut self) {
        self.asked = None;
        self.before = None;
        self.changed = true;
    }

    /// Empties the layer; rasters still on their way are dropped.
    pub fn clear(&mut self) {
        self.latest.fetch_add(1, Ordering::Relaxed);
        self.asked = None;
        self.shown = None;
        self.before = None;
        self.changed = false;
    }

    /// The number the newest request carries.
    #[cfg(test)]
    pub fn seq(&self) -> u64 {
        self.latest.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sharper pixels of the same picture come in over the ones before,
    /// which stay under them for a moment; a new picture takes nothing
    /// under it, and an emptied layer keeps nothing.
    #[test]
    fn the_raster_before_stays_under_a_new_one_of_the_same_picture() {
        let raster = || {
            Raster::new(
                image::Handle::from_rgba(1, 1, vec![0, 0, 0, 255]),
                Rectangle::with_size(SMALL),
                Color::WHITE,
            )
        };
        let now = crate::clock::now();
        let mut layer = Layer::default();
        let seq = layer.seq();
        assert!(layer.receive(seq, Some(raster())));
        assert!(layer.under(now).is_none(), "nothing was shown before");
        assert!(layer.receive(seq, Some(raster())));
        assert!(layer.under(now).is_some());
        assert!(layer.under(now + UNDER * 2).is_none(), "only for a moment");
        // The diagram changed: the next raster is another picture.
        layer.forget();
        assert!(layer.under(now).is_none());
        assert!(layer.receive(seq, Some(raster())));
        assert!(layer.under(now).is_none());
        assert!(layer.receive(seq, Some(raster())));
        assert!(layer.under(now).is_some());
        layer.clear();
        assert!(layer.under(now).is_none() && layer.shown.is_none());
    }

    /// The paper's color is the one most of the picture's sides have: a
    /// frame's line in a corner, or along one side, does not give its own.
    #[test]
    fn the_paper_is_what_most_of_the_sides_show() {
        use export::tiny_skia::{Color as Ink, Paint, Pixmap, Rect, Transform};
        let mut pixmap = Pixmap::new(200, 120).unwrap();
        pixmap.fill(Ink::from_rgba8(254, 251, 255, 255));
        let mut line = Paint::default();
        line.set_color_rgba8(30, 30, 30, 255);
        // A rule across the top and a mark in the first corner.
        for rect in [(0.0, 0.0, 200.0, 1.0), (0.0, 0.0, 6.0, 6.0)] {
            pixmap.fill_rect(
                Rect::from_xywh(rect.0, rect.1, rect.2, rect.3).unwrap(),
                &line,
                Transform::identity(),
                None,
            );
        }
        assert_eq!(paper_of(&pixmap), Color::from_rgb8(254, 251, 255));
        let mut dark = Pixmap::new(40, 40).unwrap();
        dark.fill(Ink::from_rgba8(26, 27, 38, 255));
        assert_eq!(paper_of(&dark), Color::from_rgb8(26, 27, 38));
    }

    /// A long sequence diagram: 34 million units², more than the overview holds.
    const TALL: Size = Size::new(2850.0, 12093.0);
    const SMALL: Size = Size::new(400.0, 200.0);

    fn visible(x: f32, y: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(900.0, 500.0))
    }

    #[test]
    fn small_diagrams_need_no_detail() {
        let overview = Plan::overview(SMALL, 8.0).unwrap();
        assert_eq!(overview.scale, 8.0);
        assert_eq!(
            (overview.part.width(), overview.part.height()),
            (3200, 1600)
        );
        assert_eq!(Plan::detail(SMALL, 8.0, visible(0.0, 0.0), None), None);
    }

    #[test]
    fn large_diagrams_get_a_limited_overview_and_a_sharp_detail() {
        let overview = Plan::overview(TALL, 2.0).unwrap();
        assert!(overview.scale < 1.0);
        let pixels = overview.part.width() as f32 * overview.part.height() as f32;
        assert!(pixels <= OVERVIEW_PIXELS * 1.001, "{pixels}");

        let detail = Plan::detail(TALL, 2.0, visible(1000.0, 5000.0), None).unwrap();
        assert_eq!(detail.scale, 2.0);
        // The visible part and a quarter of it beyond each edge.
        let region = detail.region();
        assert_eq!(
            region,
            Rectangle::new(Point::new(775.0, 4875.0), Size::new(1350.0, 750.0))
        );
    }

    #[test]
    fn the_detail_stays_while_it_covers_the_view() {
        let first = Plan::detail(TALL, 2.0, visible(1000.0, 5000.0), None);
        let nudged = Plan::detail(TALL, 2.0, visible(1100.0, 5050.0), first);
        assert_eq!(nudged, first);
        let moved = Plan::detail(TALL, 2.0, visible(1300.0, 5000.0), first);
        assert_ne!(moved, first);
        let zoomed = Plan::detail(TALL, 3.0, visible(1000.0, 5000.0), first);
        assert_eq!(zoomed.unwrap().scale, 3.0);
    }

    #[test]
    fn the_detail_ends_at_the_diagram() {
        let corner = Plan::detail(TALL, 2.0, visible(-400.0, -300.0), None).unwrap();
        assert_eq!(corner.region().position(), Point::ORIGIN);
        assert_eq!(Plan::detail(TALL, 2.0, visible(-5000.0, 0.0), None), None);
    }

    #[test]
    fn a_picture_is_halved_for_showing_it_small() {
        // A picture of 800 by 400 pixels, white but for a black column.
        let (w, h) = (800usize, 400usize);
        let mut pixels = vec![255u8; w * h * 4];
        for y in 0..h {
            for channel in 0..3 {
                pixels[(y * w + 10) * 4 + channel] = 0;
            }
        }
        let picture = Raster {
            handle: image::Handle::from_rgba(w as u32, h as u32, pixels),
            region: Rectangle::with_size(Size::new(400.0, 200.0)),
            paper: Color::WHITE,
            _allocation: None,
            parts: None,
        };
        let copies = halves(&picture);
        let sizes: Vec<(u32, u32)> = copies.iter().filter_map(Raster::pixels).collect();
        // Down to the last whose sides are both 48 pixels or more.
        assert_eq!(sizes, [(400, 200), (200, 100), (100, 50)]);
        for copy in &copies {
            assert_eq!(copy.region, picture.region);
        }
        // The thin line is still there, fainter: half of one pixel in two.
        let image::Handle::Rgba { pixels, .. } = &copies[0].handle else {
            panic!("pixels in memory");
        };
        assert_eq!(&pixels[5 * 4..5 * 4 + 4], [128, 128, 128, 255]);
        assert_eq!(&pixels[4 * 4..4 * 4 + 4], [255, 255, 255, 255]);
        // A picture too small to halve has no copies.
        assert!(halves(&copies[2]).is_empty());
    }

    #[test]
    fn regions_are_whole_pixels() {
        let plan = Plan::overview(Size::new(100.5, 50.25), 1.0).unwrap();
        assert_eq!((plan.part.width(), plan.part.height()), (101, 51));
        assert_eq!(plan.region().size(), Size::new(101.0, 51.0));
    }

    #[test]
    fn large_diagram_overview_reuses_within_band_and_steps_up() {
        let huge = Size::new(12_534.0, 11_147.0);
        let limit = overview_limit(huge);
        let sharper = 4_000_000.0;
        // Initial fitted view (~0.08): within sharper budget, gets 2× headroom.
        let fitted = Plan::overview_for(huge, 0.08, sharper, None).unwrap();
        assert!((fitted.scale - 0.16).abs() < 1e-4);
        // Zooming in to 0.12 stays inside existing 0.16 overview -> reused!
        let mid = Plan::overview_for(huge, 0.12, sharper, Some(fitted)).unwrap();
        assert_eq!(mid, fitted);
        // Zooming past 0.16 steps up by 1.5× -> 0.27, reused for subsequent steps.
        let grown = Plan::overview_for(huge, 0.18, sharper, Some(mid)).unwrap();
        assert!((grown.scale - 0.27).abs() < 1e-4);
        assert_eq!(
            Plan::overview_for(huge, 0.24, sharper, Some(grown)).unwrap(),
            grown
        );
        // Zooming past overview_limit caps at limit and stays there.
        let capped = Plan::overview_for(huge, 0.5, sharper, Some(grown)).unwrap();
        assert!((capped.scale - limit).abs() < 1e-4);
        assert_eq!(
            Plan::overview_for(huge, 1.5, sharper, Some(capped)).unwrap(),
            capped
        );
        // Zooming back out within 2× (down to limit/2 ≈ 0.17) reuses capped!
        assert_eq!(
            Plan::overview_for(huge, 0.20, sharper, Some(capped)).unwrap(),
            capped
        );
        // Zooming far out (< limit/2) drops cleanly to the smaller scale.
        let far_out = Plan::overview_for(huge, 0.12, sharper, Some(capped)).unwrap();
        assert!((far_out.scale - 0.12).abs() < 1e-4);
        // Small diagrams keep full 2× sharpness on every step.
        let small_a = Plan::overview_for(SMALL, 1.0, sharper, None).unwrap();
        let small_b = Plan::overview_for(SMALL, 1.2, sharper, Some(small_a)).unwrap();
        assert!((small_a.scale - 2.0).abs() < 1e-4);
        assert!((small_b.scale - 2.4).abs() < 1e-4);
    }

    #[test]
    fn detail_margin_tapers_on_large_viewports_without_clipping_visible() {
        let huge = Size::new(12_534.0, 11_147.0);
        // 4K-sized visible area (3840 × 2160 at scale 1.0 = 8.29 MP > budget):
        // margin tapers to 0 so we don't allocate 18.6 MP, while covering 100 % of visible.
        let vis_4k = Rectangle::new(Point::new(2000.0, 2000.0), Size::new(3840.0, 2160.0));
        let detail = Plan::detail(huge, 1.0, vis_4k, None).unwrap();
        let seen = pixels(vis_4k, huge, 1.0).unwrap();
        assert!(detail.part.contains(&seen));
        assert_eq!(detail.part, seen);
        // 1440p visible area (2560 × 1440 = 3.69 MP): keeps most margin within ~8 MP.
        let vis_1440 = Rectangle::new(Point::new(2000.0, 2000.0), Size::new(2560.0, 1440.0));
        let detail = Plan::detail(huge, 1.0, vis_1440, None).unwrap();
        let area = f64::from(detail.part.width()) * f64::from(detail.part.height());
        assert!(
            area <= f64::from(DETAIL_MARGIN_BUDGET) * 1.05,
            "1440p detail area stayed bounded: {area}"
        );
        assert!(detail.part.width() > 2560 && detail.part.height() > 1440);
    }

    #[test]
    fn rapid_requests_coalesce_without_blocking_the_worker_pool() {
        use std::sync::atomic::AtomicUsize;
        let mut layer = Layer::default();
        let draws = Arc::new(AtomicUsize::new(0));
        let delay = Duration::from_millis(60);
        let start = std::time::Instant::now();
        let mut tasks = Vec::new();
        for step in 1..=40u32 {
            let plan = Plan::overview(SMALL, 0.5 + step as f32 * 0.05).unwrap();
            let draws = Arc::clone(&draws);
            tasks.push(
                layer.request(Some(plan), delay, Message::Overview, move |_| {
                    draws.fetch_add(1, Ordering::Relaxed);
                    Some(Raster::blank(4, 4))
                }),
            );
        }
        let mut received = 0usize;
        crate::at_once::here(Task::batch(tasks), |msg| {
            if let Message::Overview(seq, raster) = msg
                && layer.receive(seq, raster)
            {
                received += 1;
            }
            Task::none()
        });
        let elapsed = start.elapsed();
        assert_eq!(received, 1);
        assert_eq!(draws.load(Ordering::Relaxed), 1, "only the final step drew");
        // With the old 4-thread FIFO sleep queue, 40 jobs × 60 ms / 4 = 600 ms+.
        assert!(
            elapsed < Duration::from_millis(300),
            "40 superseded requests stalled for {elapsed:?}"
        );
    }
}
