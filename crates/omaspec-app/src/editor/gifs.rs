//! Frames as a GIF that stays small: one table of colors for the whole
//! picture, and of each frame only the part that differs from the one
//! before it, the pixels that stayed left clear in it.
//!
//! A table per frame, as `gif::Frame::from_rgba` makes one, costs its
//! bytes each time and lets a color flicker from frame to frame; a whole
//! frame each time is most of a file in which only a light moves.
//!
//! [`Quality`] makes it smaller still, at a cost the writer chooses: fewer
//! colors, each pixel's code shorter, and a pixel drawn again only when
//! its color goes into another step.
//!
//! The frames wait in [`Frames`] as they are drawn, each deflated, their
//! colors counted for the table as each comes: a play of some hundred
//! frames 1,400 pixels wide held them as they were, gigabytes (REQ-074).

use std::borrow::Cow;
use std::collections::HashMap;

use anyhow::{Context, Result};
use color_quant::NeuQuant;

/// How many pixels of the first frame the table of colors learns from, at
/// most: every one of a frame up to a megapixel.
const LEARNED: usize = 1 << 20;
/// How many of the pixels that changed it learns from in each later frame,
/// at most: a light, its glow, a fade, where the colors the first frame
/// lacks come.
const CHANGED: usize = 1 << 16;
/// How hard a frame is deflated while it waits: the fastest, which still
/// packs a diagram's even colors some fifty times.
const PACKED: u8 = 1;

/// How a GIF trades its size for its look. The default keeps 256 places
/// in its table and draws every change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quality {
    /// The places of its table, 2 to 256, one of them for a pixel that
    /// stays as it was: so 32 places are 31 colors and codes of 5 bits.
    /// Fewer make each pixel's code shorter and the file smaller; a
    /// light's glow and the veil's shades come out in steps.
    pub colors: u16,
    /// How far each of red, green and blue may stray from what a pixel
    /// shows: it is drawn again when its color goes into another step of
    /// this many and one. 0 draws every change; a fade then moves in a few
    /// even steps, and the file is much smaller.
    pub lossy: u8,
}

impl Default for Quality {
    fn default() -> Self {
        Quality {
            colors: 256,
            lossy: 0,
        }
    }
}

/// How long a hold stays at least when a film is made shorter.
const LEAST_HOLD: f32 = 0.3;

/// Where a film holds the picture it starts again from: at its end (a
/// play's last state), or at its start (a sweep's first theme, which the
/// last sweeps back into).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rest {
    First,
    Last,
}

/// How long a film lasts and how long it holds the picture it starts
/// again from, in seconds, where asked (`--duration`, `--hold`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Timing {
    pub duration: Option<f32>,
    pub hold: Option<f32>,
}

/// One kept frame: its deflated pixels in `Frames::packed`, the rectangle
/// `(left, top, right, bottom)` it replaces on the frame before it (the whole
/// frame for the first), and how long it stays (`0` when [`Frames::retime`]
/// skips emitting it while keeping its patch to reconstruct later frames).
#[derive(Clone)]
struct Kept {
    range: std::ops::Range<usize>,
    rect: (usize, usize, usize, usize),
    stay: u16,
}

/// The frames of a picture that moves, as they are drawn: of the first frame
/// the whole picture, and of each later one unlike the one before it only the
/// box that changed, deflated, with how long it stays; and the colors seen,
/// from pixels spread over them, for its table. One frame at a time is held
/// as it is.
#[derive(Default)]
pub struct Frames {
    width: usize,
    height: usize,
    /// Each frame unlike the one before it: its deflated patch in `packed`,
    /// the rectangle it covers, and how long it stays.
    kept: Vec<Kept>,
    /// The deflated patches, one after another, in one buffer. A buffer
    /// each, small and kept, lay between the large ones a frame drawn
    /// without a GPU takes and frees, and glibc's heap grew past them by
    /// megabytes a frame (REQ-074); one buffer that grows by doubling
    /// does not.
    packed: Vec<u8>,
    /// The last frame as it is, to know one like it.
    last: Vec<u8>,
    /// Each color counted, how often: of the first frame, and of what
    /// changed in each one after it.
    seen: HashMap<[u8; 3], u32>,
    /// A frame of another size than the first came.
    mixed: bool,
    /// The frame each is set in (`--size WxH`), where one is asked for.
    canvas: Option<(usize, usize)>,
    /// A frame as it is set in the canvas, its buffer kept for the next.
    placed: Vec<u8>,
    /// Reused scratch buffer for the changed rectangle before deflation.
    patch: Vec<u8>,
}

impl Frames {
    /// Frames each set in the middle of a frame `size` pixels large
    /// (`--size WxH`), or kept as they come where it is `None`.
    pub fn within(size: Option<(u32, u32)>) -> Self {
        Self {
            canvas: size.map(|(w, h)| (w as usize, h as usize)),
            ..Self::default()
        }
    }

    /// Adds a frame `width` by `height` pixels (RGBA) that stays `stay`:
    /// hundredths of a second for a GIF ([`Self::encode`]), ticks for a
    /// picture in full color ([`super::films`]). One like the frame before
    /// only makes that one stay longer. In a canvas ([`Self::within`]) it
    /// is set amid it first.
    pub fn push(&mut self, width: usize, height: usize, rgba: &[u8], stay: u16) {
        match self.canvas {
            Some(canvas)
                if canvas != (width, height)
                    && width * height > 0
                    && rgba.len() == width * height * 4 =>
            {
                let mut placed = std::mem::take(&mut self.placed);
                amid(&mut placed, canvas, (width, height), rgba);
                self.keep(canvas.0, canvas.1, &placed, stay);
                self.placed = placed;
            }
            _ => self.keep(width, height, rgba, stay),
        }
    }

    /// Frees the recording scratch buffers (`last`, `placed`, `patch`) once
    /// every frame has been pushed, before encoding allocates its own buffers.
    pub fn release_scratch(&mut self) {
        self.last = Vec::new();
        self.placed = Vec::new();
        self.patch = Vec::new();
    }

    /// Adds a frame as [`Self::push`] does, as it is.
    fn keep(&mut self, width: usize, height: usize, rgba: &[u8], stay: u16) {
        if self.kept.is_empty() {
            (self.width, self.height) = (width, height);
            if rgba.len() != width * height * 4 {
                self.mixed = true;
                return;
            }
            self.count_first(rgba);
            let deflated = miniz_oxide::deflate::compress_to_vec(rgba, PACKED);
            let at = self.packed.len();
            self.packed.extend_from_slice(&deflated);
            self.kept.push(Kept {
                range: at..self.packed.len(),
                rect: (0, 0, width, height),
                stay,
            });
            self.last.clear();
            self.last.extend_from_slice(rgba);
            return;
        }
        if (width, height) != (self.width, self.height) || rgba.len() != width * height * 4 {
            self.mixed = true;
            return;
        }
        // Only the box that changed since the frame before: none makes that
        // one stay longer.
        let Some((left, top, right, bottom)) = changed(&self.last, rgba, width, height, 0) else {
            if let Some(last) = self.kept.last_mut() {
                last.stay = last.stay.saturating_add(stay);
            }
            return;
        };
        self.count_rect(rgba, (left, top, right, bottom));
        let row_bytes = (right - left) * 4;
        self.patch.clear();
        self.patch.reserve((bottom - top) * row_bytes);
        for y in top..bottom {
            let start = (y * width + left) * 4;
            let slice = &rgba[start..start + row_bytes];
            self.patch.extend_from_slice(slice);
            self.last[start..start + row_bytes].copy_from_slice(slice);
        }
        let deflated = miniz_oxide::deflate::compress_to_vec(&self.patch, PACKED);
        let at = self.packed.len();
        self.packed.extend_from_slice(&deflated);
        self.kept.push(Kept {
            range: at..self.packed.len(),
            rect: (left, top, right, bottom),
            stay,
        });
    }

    /// Counts the colors of the first frame for the table, at most [`LEARNED`]
    /// pixels spread evenly over it.
    fn count_first(&mut self, rgba: &[u8]) {
        let pixels = rgba.as_chunks::<4>().0;
        let step = pixels.len().div_ceil(LEARNED).max(1);
        for pixel in pixels.iter().step_by(step) {
            *self.seen.entry([pixel[0], pixel[1], pixel[2]]).or_default() += 1;
        }
    }

    /// Counts the colors of pixels that changed inside `rect`, at most
    /// [`CHANGED`] of them spread evenly across the changed pixels.
    fn count_rect(
        &mut self,
        rgba: &[u8],
        (left, top, right, bottom): (usize, usize, usize, usize),
    ) {
        let mut changed_count = 0usize;
        for y in top..bottom {
            let start = (y * self.width + left) * 4;
            let end = (y * self.width + right) * 4;
            let before = self.last[start..end].as_chunks::<4>().0;
            let now = rgba[start..end].as_chunks::<4>().0;
            changed_count += now.iter().zip(before).filter(|(a, b)| a != b).count();
        }
        let step = changed_count.div_ceil(CHANGED).max(1);
        let mut index = 0usize;
        for y in top..bottom {
            let start = (y * self.width + left) * 4;
            let end = (y * self.width + right) * 4;
            let before = self.last[start..end].as_chunks::<4>().0;
            let now = rgba[start..end].as_chunks::<4>().0;
            for (pixel, was) in now.iter().zip(before) {
                if pixel != was {
                    if index.is_multiple_of(step) {
                        *self.seen.entry([pixel[0], pixel[1], pixel[2]]).or_default() += 1;
                    }
                    index += 1;
                }
            }
        }
    }

    /// Unpacks one kept patch onto `canvas` in place.
    fn apply_patch(&self, frame: &Kept, canvas: &mut Vec<u8>) -> Result<()> {
        let (left, top, right, bottom) = frame.rect;
        let expected = (right - left) * (bottom - top) * 4;
        let patch = miniz_oxide::inflate::decompress_to_vec_with_limit(
            &self.packed[frame.range.clone()],
            expected,
        )
        .map_err(|e| anyhow::anyhow!("a frame does not unpack: {e}"))?;
        anyhow::ensure!(patch.len() == expected, "a frame unpacks to the wrong size");
        if left == 0 && top == 0 && right == self.width && bottom == self.height {
            *canvas = patch;
        } else {
            let row_bytes = (right - left) * 4;
            for (row, y) in (top..bottom).enumerate() {
                let dst = (y * self.width + left) * 4;
                let src = row * row_bytes;
                canvas[dst..dst + row_bytes].copy_from_slice(&patch[src..src + row_bytes]);
            }
        }
        Ok(())
    }

    /// How many frames are kept to emit: each unlike the one before it.
    pub fn len(&self) -> usize {
        self.kept.iter().filter(|frame| frame.stay > 0).count()
    }

    /// Hands each frame kept to `take` as it was drawn (RGBA), with how
    /// long it stays, in order.
    pub fn each(&self, mut take: impl FnMut(&[u8], u16) -> Result<()>) -> Result<()> {
        anyhow::ensure!(!self.mixed, "a frame of another size");
        let mut canvas = Vec::new();
        for frame in &self.kept {
            self.apply_patch(frame, &mut canvas)?;
            if frame.stay > 0 {
                take(&canvas, frame.stay)?;
            }
        }
        Ok(())
    }

    /// The film lasting `timing.duration` where asked, its frame at `rest`
    /// (the picture it holds as it starts again) staying `timing.hold`
    /// where asked (REQ-092). `frame` is how long one frame stays, in the
    /// stays' units, of which `per_second` make a second.
    ///
    /// A frame that stays longer than one frame holds: it is what came
    /// of a motion, held. The holds take what the motions leave of the
    /// length, each as its share of what they held, at least
    /// [`LEAST_HOLD`]; where they cannot, the motions go quicker, frames
    /// left out evenly (a hold, the first and the last never). A film
    /// without another hold holds its rest as long as is left, or, its
    /// rest's hold asked, moves slower.
    pub fn retime(
        &mut self,
        timing: Timing,
        frame: u16,
        per_second: f32,
        rest: Rest,
    ) -> Result<()> {
        let active: Vec<usize> = (0..self.kept.len())
            .filter(|&i| self.kept[i].stay > 0)
            .collect();
        if active.is_empty() {
            return Ok(());
        }
        let of = |seconds: f32| (seconds * per_second).round().max(0.0) as u32;
        let units = |n: u32| u16::try_from(n).unwrap_or(u16::MAX);
        let frame = u32::from(frame.max(1));
        let rest_pos = match rest {
            Rest::First => 0,
            Rest::Last => active.len() - 1,
        };
        let hold = timing.hold.map(of);
        if let Some(hold) = hold {
            self.kept[active[rest_pos]].stay = units(hold.max(frame));
        }
        let Some(total) = timing.duration.map(of) else {
            return Ok(());
        };
        let stays: Vec<u32> = active
            .iter()
            .map(|&i| u32::from(self.kept[i].stay))
            .collect();
        let fixed = if hold.is_some() { stays[rest_pos] } else { 0 };
        let free = |i: &usize| !(hold.is_some() && *i == rest_pos);
        let motions: Vec<usize> = (0..stays.len())
            .filter(free)
            .filter(|&i| stays[i] <= frame)
            .collect();
        let holds: Vec<(usize, u32)> = (0..stays.len())
            .filter(free)
            .filter(|&i| stays[i] > frame)
            .map(|i| (i, stays[i] - frame))
            .collect();
        let moving = frame * (motions.len() + holds.len()) as u32;
        let held: u32 = holds.iter().map(|(_, extra)| extra).sum();
        let least = of(LEAST_HOLD).saturating_sub(frame);
        let floor = least * holds.len() as u32;
        let room = total.saturating_sub(fixed + moving);
        if room >= floor {
            if held > 0 {
                let share = f64::from(room - floor) / f64::from(held);
                for &(pos, extra) in &holds {
                    let grown = least + (f64::from(extra) * share).round() as u32;
                    self.kept[active[pos]].stay = units(frame + grown);
                }
            } else if hold.is_none() || motions.is_empty() {
                self.kept[active[rest_pos]].stay = units(stays[rest_pos] + room);
            } else {
                // The rest holds as asked: the motions take the time left,
                // each frame a little longer.
                let count = motions.len() as u32;
                for (n, &pos) in motions.iter().enumerate() {
                    let more = room / count + u32::from((n as u32) < room % count);
                    self.kept[active[pos]].stay = units(frame + more);
                }
            }
            return Ok(());
        }
        // The holds at their least, and the motions quicker: of their
        // frames, as many as the time left has room for, evenly, the first
        // and the last of all kept.
        let holding = fixed + (frame + least) * holds.len() as u32;
        let shortest = holding + frame * u32::from(!motions.is_empty());
        anyhow::ensure!(
            total >= shortest,
            "--duration is too short for this film: its holds take {:.1} s at least",
            shortest as f32 / per_second
        );
        let slots = ((total - holding) / frame).clamp(1, motions.len().max(1) as u32) as usize;
        let mut taken = vec![false; stays.len()];
        for (j, &pos) in motions.iter().enumerate() {
            let slot = |j: usize| j * slots / motions.len();
            let ends = pos == 0 || pos + 1 == stays.len();
            taken[pos] = ends || j == 0 || slot(j) != slot(j - 1);
        }
        let mut next_stay = vec![0u16; self.kept.len()];
        for (pos, &idx) in active.iter().enumerate() {
            next_stay[idx] = if !free(&pos) {
                self.kept[idx].stay
            } else if stays[pos] > frame {
                units(frame + least)
            } else if taken[pos] {
                units(frame)
            } else {
                0
            };
        }
        // Two frames alike now side by side are one that stays longer, as when
        // they were drawn: a picture in full color takes no frame like the one
        // before it. Patches of skipped frames stay in `kept` with `stay == 0`
        // so later patches reconstruct the exact pixels.
        let mut canvas = Vec::new();
        let mut last_emitted: Vec<u8> = Vec::new();
        let mut prev_emitted: Option<usize> = None;
        for (i, &stay) in next_stay.iter().enumerate() {
            self.apply_patch(&self.kept[i], &mut canvas)?;
            if stay == 0 {
                self.kept[i].stay = 0;
                continue;
            }
            if let Some(prev) = prev_emitted
                && canvas == last_emitted
            {
                self.kept[prev].stay = self.kept[prev].stay.saturating_add(stay);
                self.kept[i].stay = 0;
            } else {
                self.kept[i].stay = stay;
                last_emitted.clear();
                last_emitted.extend_from_slice(&canvas);
                prev_emitted = Some(i);
            }
        }
        Ok(())
    }

    /// The frames' size in pixels; `None` before the first.
    pub fn size(&self) -> Option<(usize, usize)> {
        self.kept
            .iter()
            .any(|frame| frame.stay > 0)
            .then_some((self.width, self.height))
    }

    /// The GIF of the frames, looping, in `quality`; and how many frames
    /// it has.
    pub fn encode(&self, quality: Quality) -> Result<(Vec<u8>, usize)> {
        anyhow::ensure!(!self.mixed, "a frame of another size");
        let (w, h) = (self.width, self.height);
        let width = u16::try_from(w).context("too wide for a GIF")?;
        let height = u16::try_from(h).context("too high for a GIF")?;
        // The last place: a pixel that stays as it was. The table is as
        // long as the places asked for, rounded up to whole bits of a code.
        let places = quality.colors.clamp(2, 256);
        let clear = u8::try_from(places - 1).unwrap_or(u8::MAX);
        let mut flat = table(&self.seen, usize::from(clear));
        flat.resize(usize::from(places).next_power_of_two() * 3, 0);
        let colors = flat[..usize::from(clear) * 3].to_vec();
        let mut near: HashMap<[u8; 3], u8> = HashMap::new();
        let mut index = |pixel: &[u8]| -> u8 {
            *near
                .entry([pixel[0], pixel[1], pixel[2]])
                .or_insert_with(|| nearest(&colors, pixel))
        };

        let mut bytes = Vec::new();
        let mut count = 0;
        let mut encoder = gif::Encoder::new(&mut bytes, width, height, &flat)?;
        encoder.set_repeat(gif::Repeat::Infinite)?;
        // What the picture shows so far, as the frames meant it: a pixel is
        // drawn again once it strays from that, so small steps do not add
        // up.
        let mut shown: Option<Vec<u8>> = None;
        let mut canvas = Vec::new();
        // The frame before, held back until it is known how long it stays.
        let mut held: Option<gif::Frame<'static>> = None;
        for frame in &self.kept {
            self.apply_patch(frame, &mut canvas)?;
            if frame.stay == 0 {
                continue;
            }
            let stay = frame.stay;
            // The part that changed: all of the first frame. A frame with
            // nothing to draw only makes the one before it stay longer.
            let part = match &shown {
                None => Some((0, 0, w, h)),
                Some(shown) => changed(shown, &canvas, w, h, quality.lossy),
            };
            let Some((left, top, right, bottom)) = part else {
                if let Some(last) = held.as_mut() {
                    last.delay = last.delay.saturating_add(stay);
                }
                continue;
            };
            let first = shown.is_none();
            let screen = shown.get_or_insert_with(|| canvas.clone());
            let mut buffer = Vec::with_capacity((right - left) * (bottom - top));
            for y in top..bottom {
                for x in left..right {
                    let at = (y * w + x) * 4;
                    let pixel = &canvas[at..at + 4];
                    if !first && !differs(&screen[at..at + 4], pixel, quality.lossy) {
                        buffer.push(clear);
                    } else {
                        screen[at..at + 4].copy_from_slice(pixel);
                        buffer.push(index(pixel));
                    }
                }
            }
            if let Some(before) = held.take() {
                encoder.write_frame(&before)?;
                count += 1;
            }
            held = Some(gif::Frame {
                delay: stay,
                dispose: gif::DisposalMethod::Keep,
                transparent: (!first).then_some(clear),
                left: u16::try_from(left).context("too wide for a GIF")?,
                top: u16::try_from(top).context("too high for a GIF")?,
                width: u16::try_from(right - left).context("too wide for a GIF")?,
                height: u16::try_from(bottom - top).context("too high for a GIF")?,
                buffer: Cow::Owned(buffer),
                ..gif::Frame::default()
            });
        }
        if let Some(last) = held {
            encoder.write_frame(&last)?;
            count += 1;
        }
        drop(encoder);
        Ok((bytes, count))
    }
}

/// `rgba`, a picture `size` pixels large, in the middle of a frame
/// `frame` large, written to `out`. What lies around it is the color of
/// its top row: above and below it that of the column it stands in, beside
/// it that of the corner, the paper a film's pictures have at their edges.
/// What does not fit is cut off evenly on both sides.
fn amid(out: &mut Vec<u8>, frame: (usize, usize), size: (usize, usize), rgba: &[u8]) {
    // Where the picture starts in the frame, and how much of it is cut
    // off before it.
    let start = |frame: usize, picture: usize| {
        (
            frame.saturating_sub(picture) / 2,
            picture.saturating_sub(frame) / 2,
        )
    };
    let ((left, cut_x), (top, cut_y)) = (start(frame.0, size.0), start(frame.1, size.1));
    let (wide, high) = (size.0.min(frame.0), size.1.min(frame.1));
    let pixel = |x: usize, y: usize| &rgba[(y * size.0 + x) * 4..][..4];
    let (first, last) = (pixel(0, 0), pixel(size.0 - 1, 0));
    out.clear();
    out.reserve(frame.0 * frame.1 * 4);
    for y in 0..frame.1 {
        let row = if (top..top + high).contains(&y) {
            cut_y + y - top
        } else {
            0
        };
        for _ in 0..left {
            out.extend_from_slice(first);
        }
        let at = (row * size.0 + cut_x) * 4;
        out.extend_from_slice(&rgba[at..at + wide * 4]);
        for _ in left + wide..frame.0 {
            out.extend_from_slice(last);
        }
    }
}

/// The GIF of `frames` (RGBA, each with how long it stays, in hundredths
/// of a second), looping, in `quality`; and how many frames it has.
#[cfg(test)]
pub fn encode(
    width: u16,
    height: u16,
    frames: &[(Vec<u8>, u16)],
    quality: Quality,
) -> Result<(Vec<u8>, usize)> {
    let mut kept = Frames::default();
    for (rgba, stay) in frames {
        kept.push(usize::from(width), usize::from(height), rgba, *stay);
    }
    kept.encode(quality)
}

/// Whether `now` is in another step than `was` in a channel, the steps
/// `lossy + 1` wide: then it strays by up to `lossy` at most. A pixel is
/// judged by the step its color is in, not by the color it was drawn in,
/// so pixels of one color change together, whenever each was drawn last,
/// and a fade does not break into patches.
fn differs(was: &[u8], now: &[u8], lossy: u8) -> bool {
    let step = u16::from(lossy) + 1;
    was.iter()
        .zip(now)
        .any(|(a, b)| u16::from(*a) / step != u16::from(*b) / step)
}

/// At most `most` colors for all the frames, as RGB one after another,
/// from the colors `seen` in pixels spread over them: the colors
/// themselves where they are that few, else learned. A color counts by the
/// size of its number, not by the number, so the few pixels of a light
/// keep their color beside the many of the background.
fn table(seen: &HashMap<[u8; 3], u32>, most: usize) -> Vec<u8> {
    // In one order every time, so the same frames give the same file.
    let mut seen: Vec<([u8; 3], u32)> = seen.iter().map(|(c, n)| (*c, *n)).collect();
    seen.sort_unstable();
    if seen.len() <= most {
        return seen.iter().flat_map(|(color, _)| *color).collect();
    }
    let mut sample = Vec::new();
    for (color, count) in &seen {
        for _ in 0..=count.ilog2() {
            sample.extend_from_slice(&[color[0], color[1], color[2], 255]);
        }
    }
    NeuQuant::new(1, most, &sample).color_map_rgb()
}

/// The place of the color of `colors` nearest to `pixel`.
fn nearest(colors: &[u8], pixel: &[u8]) -> u8 {
    let far = |color: &[u8; 3]| -> u32 {
        (0..3)
            .map(|c| u32::from(color[c].abs_diff(pixel[c])).pow(2))
            .sum()
    };
    colors
        .as_chunks::<3>()
        .0
        .iter()
        .enumerate()
        .min_by_key(|(_, color)| far(color))
        .map_or(0, |(place, _)| place as u8)
}

/// The box around the pixels in which `now` strays from `before` by more
/// than `lossy`: left, top, right and bottom, the last two past it.
pub(super) fn changed(
    before: &[u8],
    now: &[u8],
    w: usize,
    h: usize,
    lossy: u8,
) -> Option<(usize, usize, usize, usize)> {
    let row = |y: usize| y * w * 4..(y + 1) * w * 4;
    let row_differs = |y: usize| {
        let (a, b) = (&before[row(y)], &now[row(y)]);
        if lossy == 0 {
            a != b
        } else {
            differs(a, b, lossy)
        }
    };
    let top = (0..h).find(|&y| row_differs(y))?;
    let bottom = (top..h).rfind(|&y| row_differs(y))? + 1;
    let (mut left, mut right) = (w, 0);
    for y in top..bottom {
        let (a, b) = (&before[row(y)], &now[row(y)]);
        let strays = |x: &usize| differs(&a[x * 4..x * 4 + 4], &b[x * 4..x * 4 + 4], lossy);
        if let Some(first) = (0..left).find(strays) {
            left = first;
        }
        if let Some(last) = (right..w).rfind(strays) {
            right = last + 1;
        }
    }
    Some((left, top, right, bottom))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: usize, h: usize, color: [u8; 4]) -> Vec<u8> {
        color.repeat(w * h)
    }

    /// A play of two steps at 20 frames a second in a GIF's hundredths:
    /// three frames of a motion, held half a second, four more, held half
    /// a second at the end.
    fn play() -> Frames {
        let mut frames = Frames::default();
        let mut shade = 0u8;
        for (moving, held) in [(3, 10), (4, 10)] {
            for _ in 0..moving {
                shade += 20;
                frames.push(1, 1, &picture(1, 1, [shade, 0, 0, 255]), 5);
            }
            for _ in 0..held {
                frames.push(1, 1, &picture(1, 1, [shade, 0, 0, 255]), 5);
            }
        }
        frames
    }

    fn stays(frames: &Frames) -> Vec<u16> {
        frames
            .kept
            .iter()
            .filter(|frame| frame.stay > 0)
            .map(|frame| frame.stay)
            .collect()
    }

    /// `--size WxH`: a picture is set in the middle of its frame, the
    /// paper of its top row around it; one too large is cut evenly.
    #[test]
    fn a_picture_stands_amid_the_frame_asked_for() {
        // Two by two: a top row of paper, red then blue at its ends, and
        // a diagram's pixel under it.
        let (red, blue, ink) = ([200, 0, 0, 255], [0, 0, 200, 255], [9, 9, 9, 255]);
        let picture = [red, blue, ink, ink].concat();
        let mut out = Vec::new();
        amid(&mut out, (4, 4), (2, 2), &picture);
        let at = |x: usize, y: usize| <[u8; 4]>::try_from(&out[(y * 4 + x) * 4..][..4]).unwrap();
        assert_eq!(out.len(), 4 * 4 * 4);
        assert_eq!(
            (at(1, 1), at(2, 1), at(1, 2), at(2, 2)),
            (red, blue, ink, ink)
        );
        // Above and below, the top row's column; beside, its corners.
        assert_eq!(
            (at(1, 0), at(2, 3), at(0, 2), at(3, 2)),
            (red, blue, red, blue)
        );
        // Too wide for its frame: its middle.
        amid(
            &mut out,
            (1, 2),
            (3, 2),
            &[red, ink, blue, ink, ink, ink].concat(),
        );
        assert_eq!(out, [ink, ink].concat());
        let mut frames = Frames::within(Some((4, 4)));
        frames.push(2, 2, &picture, 5);
        frames.push(4, 4, &picture.repeat(4), 5);
        assert_eq!((frames.size(), frames.mixed), (Some((4, 4)), false));
    }

    /// A film that only moves, made longer with its end held as asked:
    /// the motions take the time, the end keeps its hold. Made much
    /// shorter, its last frame stays, and two frames alike that come side
    /// by side are one.
    #[test]
    fn a_film_without_holds_moves_slower_and_keeps_its_ends() {
        let moving = || {
            let mut frames = Frames::default();
            for shade in [10u8, 20, 10, 20, 30, 40] {
                frames.push(1, 1, &picture(1, 1, [shade, 0, 0, 255]), 5);
            }
            frames
        };
        let mut longer = moving();
        longer
            .retime(
                Timing {
                    duration: Some(1.0),
                    hold: Some(0.1),
                },
                5,
                100.0,
                Rest::Last,
            )
            .unwrap();
        let s = stays(&longer);
        assert_eq!(s[5], 10, "{s:?}");
        assert_eq!(s.iter().map(|&s| u32::from(s)).sum::<u32>(), 100, "{s:?}");
        let mut shorter = moving();
        shorter
            .retime(
                Timing {
                    duration: Some(0.1),
                    hold: None,
                },
                5,
                100.0,
                Rest::Last,
            )
            .unwrap();
        let mut emitted = Vec::new();
        shorter
            .each(|rgba, _| {
                emitted.push(rgba.to_vec());
                Ok(())
            })
            .unwrap();
        assert_eq!(emitted.first(), Some(&picture(1, 1, [10, 0, 0, 255])));
        assert_eq!(emitted.last(), Some(&picture(1, 1, [40, 0, 0, 255])));
        for pair in emitted.windows(2) {
            assert_ne!(pair[0], pair[1]);
        }
    }

    /// `--hold` and `--duration` (REQ-092): the end holds as long as
    /// asked; a longer film holds longer, a shorter one holds shorter and
    /// then moves quicker, a hold never left out; one shorter than its
    /// holds can be is refused.
    #[test]
    fn a_film_is_retimed_by_its_holds_then_its_motions() {
        let natural = play();
        assert_eq!(stays(&natural), [5, 5, 55, 5, 5, 5, 55]);
        let timed = |duration: Option<f32>, hold: Option<f32>| {
            let mut frames = play();
            frames
                .retime(Timing { duration, hold }, 5, 100.0, Rest::Last)
                .map(|()| stays(&frames))
        };
        assert_eq!(timed(None, Some(2.0)).unwrap(), [5, 5, 55, 5, 5, 5, 200]);
        // Longer: the holds share what the motions leave.
        let longer = timed(Some(3.0), None).unwrap();
        let total: u32 = longer.iter().map(|&s| u32::from(s)).sum();
        assert!((total as i32 - 300).abs() <= 2, "{longer:?}");
        assert_eq!(longer[2], longer[6], "{longer:?}");
        // With the end held as asked, the rest takes what is left.
        let held = timed(Some(3.0), Some(2.0)).unwrap();
        assert_eq!(held[6], 200);
        let total: u32 = held.iter().map(|&s| u32::from(s)).sum();
        assert!((total as i32 - 300).abs() <= 2, "{held:?}");
        // Shorter: the holds at their least, then quicker motions.
        let shorter = timed(Some(0.8), None).unwrap();
        let total: u32 = shorter.iter().map(|&s| u32::from(s)).sum();
        assert!((total as i32 - 80).abs() <= 5, "{shorter:?}");
        assert_eq!(
            shorter.iter().filter(|&&s| s == 30).count(),
            2,
            "{shorter:?}"
        );
        assert!(shorter.len() < 7, "{shorter:?}");
        let error = timed(Some(0.5), None).unwrap_err().to_string();
        assert!(error.contains("0.6 s at least"), "{error}");
        // A film that holds its first frame: the hold goes there.
        let mut sweep = play();
        sweep
            .retime(
                Timing {
                    duration: None,
                    hold: Some(2.0),
                },
                5,
                100.0,
                Rest::First,
            )
            .unwrap();
        assert_eq!(stays(&sweep)[0], 200);
        // Nothing asked, nothing changed.
        assert_eq!(timed(None, None).unwrap(), stays(&natural));
    }

    #[test]
    fn only_what_changed_is_written_and_the_picture_comes_back() {
        let (w, h) = (40, 30);
        let first = picture(w, h, [26, 27, 38, 255]);
        let mut second = first.clone();
        for (x, y) in [(10, 12), (17, 20)] {
            let at = (y * w + x) * 4;
            second[at..at + 4].copy_from_slice(&[255, 158, 100, 255]);
        }
        assert_eq!(changed(&first, &second, w, h, 0), Some((10, 12, 18, 21)));
        assert_eq!(changed(&first, &first, w, h, 0), None);

        let frames = vec![(first, 5), (second.clone(), 50), (second.clone(), 5)];
        let (bytes, count) = encode(40, 30, &frames, Quality::default()).unwrap();
        assert_eq!(count, 2);
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::Indexed);
        let mut decoder = options.read_info(bytes.as_slice()).unwrap();
        let palette = decoder.global_palette().unwrap().to_vec();
        let mut screen = vec![0u8; w * h * 3];
        let mut sizes = Vec::new();
        while let Some(frame) = decoder.read_next_frame().unwrap() {
            sizes.push((frame.width, frame.height, frame.delay));
            for (i, &index) in frame.buffer.iter().enumerate() {
                if Some(index) == frame.transparent {
                    continue;
                }
                let x = usize::from(frame.left) + i % usize::from(frame.width);
                let y = usize::from(frame.top) + i / usize::from(frame.width);
                let color = &palette[usize::from(index) * 3..usize::from(index) * 3 + 3];
                screen[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(color);
            }
        }
        // A frame like the one before it makes that one stay longer.
        assert_eq!(sizes, [(40, 30, 5), (8, 9, 55)]);
        // Few colors come back as they were.
        for (shown, meant) in screen.chunks(3).zip(second.chunks(4)) {
            for c in 0..3 {
                assert_eq!(shown[c], meant[c], "{shown:?} for {meant:?}");
            }
        }
    }

    /// Fewer colors make shorter codes, and a pixel that stays in its step
    /// is not drawn again: a slow fade is a few frames, the file smaller,
    /// and nothing drifts further than the steps allow.
    #[test]
    fn colors_and_steps_make_it_smaller() {
        let (w, h) = (64, 48);
        let mut frames = Vec::new();
        for step in 0..40u8 {
            let mut rgba = Vec::with_capacity(w * h * 4);
            for y in 0..h {
                for x in 0..w {
                    let shade = ((x * 3 + y * 2) as u8).wrapping_add(step);
                    rgba.extend_from_slice(&[shade, shade / 2, 255 - shade, 255]);
                }
            }
            frames.push((rgba, 5));
        }
        let size = |quality: Quality| encode(64, 48, &frames, quality).unwrap().0.len();
        let full = size(Quality::default());
        let few = size(Quality {
            colors: 32,
            lossy: 0,
        });
        let steps = size(Quality {
            colors: 256,
            lossy: 12,
        });
        assert!(few < full, "{few} {full}");
        // 32 places are 31 colors and the clear one, in codes of 5 bits.
        let (bytes, _) = encode(
            64,
            48,
            &frames,
            Quality {
                colors: 32,
                lossy: 0,
            },
        )
        .unwrap();
        let decoder = gif::DecodeOptions::new()
            .read_info(bytes.as_slice())
            .unwrap();
        assert_eq!(decoder.global_palette().unwrap().len(), 32 * 3);
        assert!(steps < full * 2 / 3, "{steps} {full}");
        // What the last frame shows strays from it by no more than the steps.
        let (bytes, _) = encode(
            64,
            48,
            &frames,
            Quality {
                colors: 255,
                lossy: 12,
            },
        )
        .unwrap();
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(bytes.as_slice()).unwrap();
        let mut screen = vec![0u8; w * h * 4];
        while let Some(frame) = decoder.read_next_frame().unwrap() {
            let fw = usize::from(frame.width);
            for (i, pixel) in frame.buffer.chunks(4).enumerate() {
                if pixel[3] == 0 {
                    continue;
                }
                let x = usize::from(frame.left) + i % fw;
                let y = usize::from(frame.top) + i / fw;
                screen[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(pixel);
            }
        }
        let last = &frames.last().unwrap().0;
        let worst = screen
            .iter()
            .zip(last)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        // The steps, and what the table's colors are off by.
        assert!(worst <= 12 + 16, "{worst}");
    }
}
