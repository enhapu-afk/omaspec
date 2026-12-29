//! A chart drawn: the plot with its grid, its series and their values,
//! the axes with their ticks and titles around it, the annotations at
//! their places, and the legend at its side. One mapping takes a place
//! along the categories and a value to the page, so a horizontal chart is
//! the same chart turned: its bars lie across, its categories run down.

use super::axis::{Scale, said};
use super::legend::Legend;
use super::look::{Class, Look, Shape};
use super::{Axis, Diagram, Kind, Place, Series, Side, Values};
use crate::Declined;
use crate::annotations::Annotations;
use crate::chart::words;
use crate::color::Color;
use crate::map::Map;
use crate::svg::{Align, Canvas, Layer, Stroke};
use crate::text::{Block, Font};

/// The plot's least room, across and down.
const PLOT_W: f32 = 440.0;
const PLOT_H: f32 = 300.0;
/// The least room a category takes along its axis.
const SLOT: f32 = 48.0;
/// A tick's length, out from its axis.
const TICK: f32 = 5.0;
const GAP: f32 = 8.0;
const MARGIN: f32 = 10.0;
/// The room between the chart and its legend.
const LEGEND_GAP: f32 = 16.0;
/// A scatter's points across, and a line's thickness, unless styled.
pub(super) const MARKER: f32 = 8.0;
pub(super) const LINE: f32 = 2.0;
/// How far below its place an annotation with an arrow stands.
const ARROW: f32 = 30.0;

/// A series as it is drawn: its color, what its class and its part give
/// it, and for each value where it starts and ends along its axis.
pub(super) struct Drawn<'a> {
    pub series: &'a Series,
    pub color: Color,
    pub style: Class,
    pub spans: Vec<(f64, f64)>,
}

pub fn draw(d: &Diagram) -> Result<String, Declined> {
    draw_mapped(d).map(|(svg, _)| svg)
}

/// [`draw`], and the words each line alone writes, tied to it: an axis's
/// title, a series' name in the legend, an annotation.
pub fn draw_mapped(d: &Diagram) -> Result<(String, Map), Declined> {
    let look = Look::read(&d.frame.skinparams)?;
    let mut canvas = Canvas::new(&look.font_name, false);
    canvas.sketch(look.sketch);
    let family = canvas.family();
    let muted = Font::new(10.0, look.ink.mix(look.page.unwrap_or(Color::WHITE), 0.35));
    let annotations = Annotations::new(&d.frame, [look.title, muted, muted, look.font], family)?;
    if d.horizontal && (d.v2.is_some() || d.series.iter().any(|s| s.v2)) {
        return Err(Declined::at(
            d.v2.as_ref().map_or(d.series[0].line, |axis| axis.line),
            "a second axis on a horizontal chart is not supported yet",
        ));
    }
    let drawn = drawn(d, &look)?;
    // Each series named by its kind and its name (`bar-Sales`, `line`;
    // docs/adr/0037), the chart drawn as a whole.
    canvas.whole();
    let mut given = crate::svg::Given::default();
    let names: Vec<String> = drawn
        .iter()
        .map(|s| {
            let kind = match s.series.kind {
                Kind::Bar => "bar",
                Kind::Line => "line",
                Kind::Area => "area",
                Kind::Scatter => "scatter",
            };
            let name = s.series.name.as_deref().map_or("", crate::svg::first_line);
            given.unique(crate::svg::element(kind, name))
        })
        .collect();
    let part = |k: usize| names.get(k).map_or("", String::as_str);
    let (cat_axis, val_axis) = if d.horizontal {
        (&d.v, &d.h)
    } else {
        (&d.h, &d.v)
    };
    // The scales: the values on each value axis, the points' places.
    let values = |second: bool| -> Vec<f64> {
        let mut all: Vec<f64> = drawn
            .iter()
            .filter(|s| s.series.v2 == second)
            .flat_map(|s| match &s.series.values {
                Values::Each(_) => s
                    .spans
                    .iter()
                    .flat_map(|&(a, b)| [a, b])
                    .collect::<Vec<_>>(),
                Values::Points(points) => points.iter().map(|p| p.1).collect(),
            })
            .collect();
        if !second {
            all.extend(d.annotations.iter().map(|a| a.value));
        }
        all
    };
    let primary = Scale::of(val_axis, &values(false));
    let second =
        d.v2.as_ref()
            .map(|axis| Scale::of(axis, &values(true)))
            .or_else(|| {
                d.series
                    .iter()
                    .any(|s| s.v2)
                    .then(|| Scale::of(&Axis::default(), &values(true)))
            });
    // Values too far apart (or collapsing to zero span at huge magnitudes)
    // give an axis no width to draw on.
    let spread = |scale: &Scale, second: bool| -> Result<(), Declined> {
        if scale.high > scale.low && (scale.high - scale.low).is_finite() {
            return Ok(());
        }
        let line = d
            .series
            .iter()
            .find(|s| s.v2 == second)
            .map_or(val_axis.line, |s| s.line);
        Err(Declined::refused(
            line,
            "these values lie too far apart for a chart to draw",
        ))
    };
    spread(&primary, false)?;
    if let Some(scale) = &second {
        spread(scale, true)?;
    }
    let points = d
        .series
        .iter()
        .any(|s| matches!(s.values, Values::Points(_)));
    let has_places = points || !cat_axis.date_places.is_empty() || cat_axis.dates;
    let places = has_places.then(|| {
        let mut xs: Vec<f64> = if !cat_axis.date_places.is_empty() {
            cat_axis.date_places.clone()
        } else {
            d.series
                .iter()
                .flat_map(|s| match &s.values {
                    Values::Points(points) => points.iter().map(|p| p.0).collect(),
                    Values::Each(_) => Vec::new(),
                })
                .collect()
        };
        if cat_axis.range.is_none() {
            xs.extend(d.annotations.iter().filter_map(|a| match a.at {
                Place::At(x) => Some(x),
                _ => None,
            }));
        }
        Scale::of_x(cat_axis, &xs)
    });
    if let Some(scale) = &places
        && !(scale.high > scale.low && (scale.high - scale.low).is_finite())
    {
        return Err(Declined::refused(
            cat_axis.line,
            "these values lie too far apart for a chart to draw",
        ));
    }
    let count = d
        .series
        .iter()
        .map(|s| match &s.values {
            Values::Each(values) => values.len(),
            Values::Points(_) => 0,
        })
        .max()
        .unwrap_or(0)
        .max(cat_axis.categories.len())
        .max(cat_axis.date_places.len())
        .max(1);
    let label = |text: &str, font: Font| words(text, font, family);
    let multiline = |text: &str, font: Font| multiline_words(text, font, family);
    // What each axis says along it: its place (0 to 1) and its words.
    let category_labels: Vec<(f32, Block)> = match &places {
        Some(scale) => scale
            .ticks
            .iter()
            .map(|(v, t)| (scale.at(*v), multiline(t, look.tick_font)))
            .collect(),
        None => (0..count)
            .map(|i| {
                let name = cat_axis.categories.get(i).map_or("", String::as_str);
                (
                    (i as f32 + 0.5) / count as f32,
                    multiline(name, look.tick_font),
                )
            })
            .collect(),
    };
    let ticks_of = |scale: &Scale| -> Vec<(f32, Block)> {
        scale
            .ticks
            .iter()
            .map(|(v, t)| (scale.at(*v), multiline(t, look.tick_font)))
            .collect()
    };
    let value_labels = ticks_of(&primary);
    let second_labels = second.as_ref().map(ticks_of).unwrap_or_default();
    let (left_labels, bottom_labels) = if d.horizontal {
        (&category_labels, &value_labels)
    } else {
        (&value_labels, &category_labels)
    };
    let note_blocks: Vec<Block> = d
        .annotations
        .iter()
        .map(|note| {
            crate::text::block(&note.text, look.note_font, family)
                .map(|block| block.written_on(note.line))
                .map_err(|reason| Declined::at(note.line, reason))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let widest = |labels: &[(f32, Block)]| labels.iter().map(|l| l.1.width).fold(0.0, f32::max);
    let tallest = |labels: &[(f32, Block)]| labels.iter().map(|l| l.1.height).fold(0.0, f32::max);
    // The plot's room: each category room for its words, and enough width on
    // continuous axes so adjacent tick labels (such as `YYYY-MM-DD`) never
    // overlap. On horizontal charts, also give category rows enough height for
    // multi-line annotations so neighboring annotations do not stack (REQ-242).
    let (width, height) = if d.horizontal {
        let note_slot = d
            .annotations
            .iter()
            .zip(&note_blocks)
            .filter(|(n, b)| !n.arrow && b.lines.len() > 1)
            .map(|(_, b)| b.height + 10.0)
            .fold(0.0f32, f32::max);
        let slot = (tallest(&category_labels) + 14.0).max(36.0).max(note_slot);
        (PLOT_W, (slot * count as f32).max(PLOT_H))
    } else if places.is_none() {
        let slot = (widest(&category_labels) + 12.0).max(SLOT);
        ((slot * count as f32).max(PLOT_W), PLOT_H)
    } else {
        (PLOT_W.max(min_tick_width(&category_labels)), PLOT_H)
    };
    let title_of = |axis: &Axis| {
        axis.title
            .as_deref()
            .map(|t| label(t, look.font).written_on(axis.line))
    };
    let (left_title, bottom_title) = (title_of(&d.v), title_of(&d.h));
    let right_title = d.v2.as_ref().and_then(title_of);
    let legend = Legend::of(d, &drawn, &look, family);
    // The room around the plot.
    let along = |title: &Option<Block>, top: bool| match title {
        Some(t) if !top => t.height + GAP,
        _ => 0.0,
    };
    let mut left = widest(left_labels) + TICK + GAP + along(&left_title, d.v.label_top);
    let right_axis = if second.is_some() {
        widest(&second_labels)
            + TICK
            + GAP
            + along(&right_title, d.v2.as_ref().is_some_and(|a| a.label_top))
    } else {
        0.0
    };
    let beside = match (&bottom_title, d.h.label_right) {
        (Some(t), true) => t.width + GAP,
        _ => 0.0,
    };
    // Reserve headroom above `y0` when an `<<arrow>>` annotation targets a
    // data point near the top of the plot so its label and downward arrow
    // fit cleanly below any title or top legend without flipping upward
    // (REQ-202).
    let arrow_headroom = d
        .annotations
        .iter()
        .zip(&note_blocks)
        .filter(|(note, _)| note.arrow)
        .filter_map(|(note, block)| {
            let c = match (&note.at, &places) {
                (Place::Category(i), _) => Some((*i as f32 + 0.5) / count as f32),
                (Place::At(x), Some(scale)) => Some(within(scale, *x)),
                _ => None,
            }?;
            let v = within(&primary, note.value);
            let dy_from_top = if d.horizontal {
                c * height
            } else {
                (1.0 - v) * height
            };
            let needed = ARROW + block.height + 6.0;
            Some((needed - dy_from_top).max(0.0))
        })
        .fold(0.0f32, f32::max);
    let above = [
        (&left_title, d.v.label_top),
        (&right_title, d.v2.as_ref().is_some_and(|a| a.label_top)),
    ]
    .into_iter()
    .filter_map(|(t, top)| t.as_ref().filter(|_| top))
    .map(|t| t.height + GAP)
    .fold(0.0, f32::max)
    .max(if drawn.iter().any(|s| s.series.labels) {
        16.0
    } else {
        6.0
    })
    .max(arrow_headroom);
    let below = tallest(bottom_labels)
        + TICK
        + GAP / 2.0
        + match (&bottom_title, d.h.label_right) {
            (Some(t), false) => t.height + GAP,
            _ => 0.0,
        };
    let mut top = annotations.top() + above;
    match (&legend, d.legend) {
        (Some(l), Some(Side::Top)) => top += l.height + LEGEND_GAP,
        (Some(l), Some(Side::Left)) => left += l.width + LEGEND_GAP,
        _ => {}
    }
    let (x0, y0) = (left, top);
    let pos = |c: f32, v: f32| -> (f32, f32) {
        if d.horizontal {
            (x0 + v * width, y0 + c * height)
        } else {
            (x0 + c * width, y0 + height - v * height)
        }
    };
    let plot = Plot { count };

    // The grid, faint, behind everything.
    canvas.begin_group(Layer::Background, crate::svg::GRID);
    let grid = |canvas: &mut Canvas, at: f32, across_values: bool| {
        // A line across the values stands at a place along the categories.
        let (a, b) = if across_values {
            (pos(at, 0.0), pos(at, 1.0))
        } else {
            (pos(0.0, at), pos(1.0, at))
        };
        canvas.line(Layer::Background, a, b, look.grid);
    };
    if val_axis.grid {
        for (at, _) in &value_labels {
            grid(&mut canvas, *at, false);
        }
    }
    if cat_axis.grid {
        for (at, _) in &category_labels {
            grid(&mut canvas, *at, true);
        }
    }
    if let (Some(axis), Some(scale)) = (&d.v2, &second)
        && axis.grid
    {
        for (v, _) in &scale.ticks {
            grid(&mut canvas, scale.at(*v), false);
        }
    }
    canvas.end_group(Layer::Background);

    // The series: areas at the back, then bars, lines and points.
    let scale_of = |s: &Series| match (&second, s.v2) {
        (Some(second), true) => second,
        _ => &primary,
    };
    let place_of = |i: usize, x: Option<f64>| -> f32 {
        match (x, &places) {
            (Some(x), Some(scale)) => scale.at(x),
            (None, Some(scale)) if i < cat_axis.date_places.len() => {
                scale.at(cat_axis.date_places[i])
            }
            _ => (i as f32 + 0.5) / count as f32,
        }
    };
    let date_slot = places
        .as_ref()
        .filter(|_| !cat_axis.date_places.is_empty())
        .map(|scale| {
            let mut sorted: Vec<f32> = cat_axis
                .date_places
                .iter()
                .map(|&day| scale.at(day))
                .collect();
            sorted.sort_by(f32::total_cmp);
            let min_gap = sorted
                .windows(2)
                .map(|w| w[1] - w[0])
                .filter(|&g| g > 1e-5)
                .fold(f32::INFINITY, f32::min);
            let raw = if min_gap.is_finite() { min_gap } else { 0.25 };
            let max_slot = (1.0 / count.max(2) as f32).min(60.0 / width);
            raw.clamp(4.0 / width, max_slot.max(4.0 / width))
        });
    let bar_span = |i: usize, lane: usize, of: usize| -> (f32, f32) {
        if let Some(slot) = date_slot {
            let group = (slot * look.bar_width).min(1.0);
            let each = group / of.max(1) as f32;
            let center = place_of(i, None);
            let group_start = (center - group / 2.0).clamp(0.0, (1.0 - group).max(0.0));
            let start = group_start + each * lane as f32;
            (start, (start + each).min(1.0))
        } else {
            plot.lane(i, lane, of, look.bar_width)
        }
    };
    for (k, s) in drawn
        .iter()
        .enumerate()
        .filter(|(_, s)| s.series.kind == Kind::Area)
    {
        let scale = scale_of(s.series);
        let tops: Vec<(f32, f32)> = s
            .spans
            .iter()
            .enumerate()
            .map(|(i, span)| pos(place_of(i, None), within(scale, span.1)))
            .collect();
        let mut outline = tops.clone();
        outline.extend(
            s.spans
                .iter()
                .enumerate()
                .rev()
                .map(|(i, span)| pos(place_of(i, None), within(scale, span.0))),
        );
        let stroke = s
            .style
            .line
            .map(|c| Stroke::new(c, s.style.thickness.unwrap_or(1.0)));
        canvas.part_at(part(k), Some(s.series.line), |canvas| {
            canvas.polygon(Layer::Frames, &outline, Some(s.color), stroke);
        });
    }
    let mut bar_boxes: Vec<BarBox> = Vec::new();
    let lanes = bar_lanes(d, &drawn);
    for (k, (s, lane)) in drawn.iter().zip(&lanes).enumerate() {
        let Some((lane, of)) = lane else { continue };
        let scale = scale_of(s.series);
        canvas.part_at(part(k), Some(s.series.line), |canvas| {
            for (i, span) in s.spans.iter().enumerate() {
                let from = if d.stacked { span.0 } else { scale.base() };
                let (c0, c1) = bar_span(i, *lane, *of);
                let a = pos(c0, scale.at(from).clamp(0.0, 1.0));
                let b = pos(c1, scale.at(span.1).clamp(0.0, 1.0));
                let rect = (
                    a.0.min(b.0),
                    a.1.min(b.1),
                    (a.0 - b.0).abs(),
                    (a.1 - b.1).abs(),
                );
                if rect.2 > 0.0 && rect.3 > 0.0 {
                    bar_boxes.push(BarBox {
                        category: places.is_none().then_some(i),
                        x: rect.0,
                        y: rect.1,
                        w: rect.2,
                        h: rect.3,
                    });
                }
                canvas.rect(Layer::Frames, rect, 0.0, Some(s.color), look.bar_border);
            }
        });
    }
    for (k, s) in drawn
        .iter()
        .enumerate()
        .filter(|(_, s)| s.series.kind == Kind::Line)
    {
        let scale = scale_of(s.series);
        let points = series_points(s, scale, &place_of, &pos);
        let width = s.style.thickness.unwrap_or(LINE);
        canvas.part_at(part(k), Some(s.series.line), |canvas| {
            canvas.polyline(Layer::Lines, &points, Stroke::new(s.color, width));
        });
    }
    for (k, s) in drawn
        .iter()
        .enumerate()
        .filter(|(_, s)| s.series.kind == Kind::Scatter)
    {
        let scale = scale_of(s.series);
        let shape = s.style.shape.unwrap_or(Shape::Circle);
        let size = s.style.size.unwrap_or(MARKER);
        canvas.part_at(part(k), Some(s.series.line), |canvas| {
            for point in series_points(s, scale, &place_of, &pos) {
                marker(canvas, Layer::Lines, point, shape, size, s.color);
            }
        });
    }
    // The values the series write at them.
    let mut val_boxes: Vec<(f32, f32, f32, f32)> = Vec::new();
    for (k, s) in drawn.iter().enumerate().filter(|(_, s)| s.series.labels) {
        let scale = scale_of(s.series);
        let lanes = lanes_of(&lanes, &drawn, s);
        canvas.part_at(part(k), Some(s.series.line), |canvas| {
            for (i, span) in s.spans.iter().enumerate() {
                let value = span.1
                    - if s.series.kind == Kind::Area || d.stacked && lanes.is_some() {
                        span.0
                    } else {
                        0.0
                    };
                let x = match &s.series.values {
                    Values::Points(points) => points.get(i).map(|p| p.0),
                    Values::Each(_) => None,
                };
                let c = match lanes {
                    Some((lane, of)) => {
                        let (c0, c1) = bar_span(i, lane, of);
                        (c0 + c1) / 2.0
                    }
                    None => place_of(i, x),
                };
                let end = pos(c, scale.at(span.1).clamp(0.0, 1.0));
                let block = label(&said(value), look.label_font);
                let marker_pad = if s.series.kind == Kind::Scatter {
                    s.style.size.unwrap_or(MARKER) / 2.0
                } else {
                    0.0
                };
                let at = if d.horizontal {
                    (end.0 + 4.0 + marker_pad, end.1 - block.height / 2.0)
                } else if value < 0.0 && lanes.is_some() {
                    (end.0, end.1 + 3.0)
                } else {
                    (end.0, end.1 - block.height - 3.0 - marker_pad)
                };
                let align = if d.horizontal {
                    Align::Left
                } else {
                    Align::Center
                };
                let vx = match align {
                    Align::Left => at.0,
                    Align::Center => at.0 - block.width / 2.0,
                    Align::Right => at.0 - block.width,
                };
                val_boxes.push((vx, at.1, block.width, block.height));
                canvas.text(Layer::Front, &block, at, align);
            }
        });
    }

    // The axes: their lines, where 0 lies, the ticks and their words.
    let (x1, y1) = (x0 + width, y0 + height);
    canvas.line(Layer::Frames, (x0, y0), (x0, y1), look.axis);
    canvas.line(Layer::Frames, (x0, y1), (x1, y1), look.axis);
    if second.is_some() {
        canvas.line(Layer::Frames, (x1, y0), (x1, y1), look.axis);
    }
    if primary.crosses_zero() {
        canvas.line(
            Layer::Frames,
            pos(0.0, primary.at(0.0)),
            pos(1.0, primary.at(0.0)),
            look.axis,
        );
    }
    if let Some(scale) = places.as_ref().filter(|s| s.crosses_zero()) {
        canvas.line(
            Layer::Frames,
            pos(scale.at(0.0), 0.0),
            pos(scale.at(0.0), 1.0),
            look.axis,
        );
    }
    for (at, block) in left_labels {
        let y = if d.horizontal {
            y0 + at * height
        } else {
            y1 - at * height
        };
        canvas.line(Layer::Frames, (x0 - TICK, y), (x0, y), look.axis);
        canvas.text(
            Layer::Front,
            block,
            (x0 - TICK - 3.0, y - block.height / 2.0),
            Align::Right,
        );
    }
    for (at, block) in bottom_labels {
        let x = x0 + at * width;
        canvas.line(Layer::Frames, (x, y1), (x, y1 + TICK), look.axis);
        canvas.text(Layer::Front, block, (x, y1 + TICK + 2.0), Align::Center);
    }
    for (at, block) in &second_labels {
        let y = y1 - at * height;
        canvas.line(Layer::Frames, (x1, y), (x1 + TICK, y), look.axis);
        canvas.text(
            Layer::Front,
            block,
            (x1 + TICK + 3.0, y - block.height / 2.0),
            Align::Left,
        );
    }
    // The titles: along their axes, or across the far end.
    if let Some(t) = &left_title {
        if d.v.label_top {
            canvas.text(
                Layer::Front,
                t,
                (x0, y0 - t.height - GAP / 2.0),
                Align::Center,
            );
        } else {
            let x = x0 - TICK - GAP - widest(left_labels) - t.height;
            canvas.text_turned(
                Layer::Front,
                t,
                (x, y0 + height / 2.0),
                Align::Center,
                -90.0,
            );
        }
    }
    if let Some(t) = &right_title {
        if d.v2.as_ref().is_some_and(|a| a.label_top) {
            canvas.text(
                Layer::Front,
                t,
                (x1, y0 - t.height - GAP / 2.0),
                Align::Center,
            );
        } else {
            let x = x1 + TICK + GAP + widest(&second_labels) + t.height;
            canvas.text_turned(Layer::Front, t, (x, y0 + height / 2.0), Align::Center, 90.0);
        }
    }
    if let Some(t) = &bottom_title {
        if d.h.label_right {
            let title_x = x1 + GAP;
            let title_y = y1 - t.height / 2.0;
            canvas.text(Layer::Front, t, (title_x, title_y), Align::Left);
            if d.horizontal {
                val_boxes.push((title_x, title_y, t.width, t.height));
            }
        } else {
            let y = y1 + TICK + GAP / 2.0 + tallest(bottom_labels) + GAP / 2.0;
            canvas.text(Layer::Front, t, (x0 + width / 2.0, y), Align::Center);
        }
    }

    // The annotations, at their places.
    let mut note_overhang = 0.0_f32;
    let mut placed_notes: Vec<(f32, f32, f32, f32)> = Vec::new();
    for (note, block) in d.annotations.iter().zip(&note_blocks) {
        let c = match (&note.at, &places) {
            (Place::Category(i), _) => place_of(*i, None),
            (Place::At(x), Some(scale)) => within(scale, *x),
            (Place::At(_), None) | (Place::Named(_), _) => {
                return Err(Declined::at(
                    note.line,
                    "on a chart of categories an annotation stands at a category",
                ));
            }
        };
        let point = pos(c, within(&primary, note.value));
        let half_w = block.width / 2.0 + 3.0;
        let min_cx = x0 + half_w + 1.0;
        let (label_x, text_y) = if d.horizontal && !note.arrow {
            place_horizontal_annotation(
                point,
                block,
                (x0, y0, x1, y1),
                &bar_boxes,
                &val_boxes,
                &placed_notes,
            )
        } else {
            let text_y = if note.arrow {
                // Always place above the data point with the arrow pointing down
                // toward it (`arrow_headroom` guarantees room above `y0` even at
                // peak values, REQ-202 / REQ-203).
                let tip_y = point.1 - 3.0;
                let tail_y = point.1 - ARROW;
                canvas.line(
                    Layer::Front,
                    (point.0, tail_y),
                    (point.0, tip_y - 7.0),
                    Stroke::new(look.note_line, 1.0),
                );
                canvas.polygon(
                    Layer::Front,
                    &[
                        (point.0, tip_y),
                        (point.0 - 4.0, tip_y - 8.0),
                        (point.0 + 4.0, tip_y - 8.0),
                    ],
                    Some(look.note_line),
                    None,
                );
                tail_y - block.height - 2.0
            } else {
                let above_y = point.1 - block.height - 4.0;
                if above_y >= y0 + 1.0 {
                    above_y
                } else {
                    (point.1 + 4.0).min((y1 - block.height - 2.0).max(y0 + 1.0))
                }
            };
            let box_y = (text_y - 1.0, text_y + block.height + 1.0);
            // Always stay clear of the left y-axis at `x0`. Only clamp against
            // `x1` when a right axis (`v2`) or a right-end `h-axis` title stands
            // there; otherwise leave the right edge open (matching PlantUML) so an
            // edge annotation is not pushed left into a neighboring bar (REQ-237).
            let max_cx = if second.is_some() {
                Some(x1 - half_w - 1.0)
            } else if d.h.label_right
                && let Some(bt) = &bottom_title
                && box_y.1 > y1 - bt.height / 2.0 - 2.0
            {
                Some(x1 + GAP - half_w - 2.0)
            } else {
                None
            };
            let initial_x = match max_cx {
                Some(max) if min_cx <= max => point.0.clamp(min_cx, max),
                Some(_) => point.0,
                None => point.0.max(min_cx),
            };
            let label_x = if d.horizontal {
                initial_x
            } else {
                let neighbors: Vec<&BarBox> = bar_boxes
                    .iter()
                    .filter(|b| {
                        let own = match note.at {
                            Place::Category(cat) => b.category == Some(cat),
                            _ => b.x - 0.5 <= point.0 && point.0 <= b.x + b.w + 0.5,
                        };
                        !own && b.y < box_y.1 + 1.0 && b.y + b.h > box_y.0 - 1.0
                    })
                    .collect();
                avoid_neighbor_bars(
                    initial_x,
                    point.0,
                    half_w,
                    (min_cx, max_cx),
                    note.arrow,
                    &neighbors,
                )
            };
            (label_x, text_y)
        };
        let box_y = (text_y - 1.0, text_y + block.height + 1.0);
        note_overhang = note_overhang.max((label_x + half_w - x1).max(0.0));
        // The words on the page's color, so they read over a bar or grid line.
        let ground = look.page.unwrap_or(Color::WHITE);
        let room = (
            label_x - half_w,
            box_y.0,
            block.width + 6.0,
            block.height + 2.0,
        );
        placed_notes.push(room);
        canvas.rect(Layer::Front, room, 3.0, Some(ground), None);
        canvas.text(Layer::Front, block, (label_x, text_y), Align::Center);
    }

    // The legend, at its side.
    if let (Some(legend), Some(side)) = (&legend, d.legend) {
        let chart_left = x0 - widest(left_labels) - TICK - GAP - along(&left_title, d.v.label_top);
        let tick_overhang = bottom_labels
            .iter()
            .map(|(at, b)| (*at * width + b.width / 2.0 - width).max(0.0))
            .fold(0.0f32, f32::max);
        let at = match side {
            Side::Right => (
                x1 + right_axis.max(tick_overhang).max(note_overhang) + beside + LEGEND_GAP,
                y0,
            ),
            Side::Left => (chart_left - LEGEND_GAP - legend.width, y0),
            Side::Top => (
                x0 + (width - legend.width) / 2.0,
                y0 - above - legend.height - LEGEND_GAP,
            ),
            Side::Bottom => (
                x0 + (width - legend.width) / 2.0,
                y1 + below + LEGEND_GAP / 2.0,
            ),
        };
        legend.draw(&mut canvas, (&look, &names), at);
    }
    annotations.draw(&mut canvas);
    let map = canvas.place(Map::default(), MARGIN);
    Ok((canvas.finish(MARGIN, look.page), map))
}

/// Plain text split on real line breaks and unescaped `\n` (REQ-243); `\\n`
/// stays literal `\n`, and Creole inline markup is not interpreted.
fn multiline_words(text: &str, font: Font, family: crate::text::Family) -> Block {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let mut current = String::with_capacity(raw.len());
        let bytes = raw.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'\\' {
                let mut slashes = 0;
                while i + slashes < bytes.len() && bytes[i + slashes] == b'\\' {
                    slashes += 1;
                }
                if i + slashes < bytes.len() && bytes[i + slashes] == b'n' {
                    if slashes % 2 == 1 {
                        // Odd number of backslashes before `n`: `(slashes - 1)/2`
                        // literal backslashes followed by a real line break.
                        for _ in 0..(slashes - 1) / 2 {
                            current.push('\\');
                        }
                        lines.push(std::mem::take(&mut current));
                    } else {
                        // Even number of backslashes before `n`: escaped literal `\n`.
                        for _ in 0..slashes / 2 {
                            current.push('\\');
                        }
                        current.push('n');
                    }
                    i += slashes + 1;
                    continue;
                }
                for _ in 0..slashes {
                    current.push('\\');
                }
                i += slashes;
                continue;
            }
            let ch = raw[i..].chars().next().unwrap();
            current.push(ch);
            i += ch.len_utf8();
        }
        lines.push(current);
    }
    let style = crate::text::Style::from(font);
    let styled_lines: Vec<Vec<(String, crate::text::Style)>> =
        lines.into_iter().map(|line| vec![(line, style)]).collect();
    crate::text::styled(styled_lines, font, family)
}

/// Places a non-arrow annotation in a horizontal chart so it clears every
/// drawn bar, every bar/series value label, and every previously placed
/// annotation (REQ-242). Single-line annotations that already fit cleanly
/// above their anchor keep their familiar spot; multi-line or colliding
/// annotations center on their category row and slide past bars/value labels
/// and other annotations.
fn place_horizontal_annotation(
    point: (f32, f32),
    block: &Block,
    plot: (f32, f32, f32, f32),
    bars: &[BarBox],
    values: &[(f32, f32, f32, f32)],
    placed: &[(f32, f32, f32, f32)],
) -> (f32, f32) {
    let (x0, y0, _x1, y1) = plot;
    let half_w = block.width / 2.0 + 3.0;
    let box_w = block.width + 6.0;
    let box_h = block.height + 2.0;
    let min_cx = x0 + half_w + 1.0;
    let base_cx = point.0.max(min_cx);
    let rect_at = |cx: f32, text_y: f32| (cx - half_w, text_y - 1.0, box_w, box_h);
    let overlaps = |a: (f32, f32, f32, f32), b: (f32, f32, f32, f32), pad: f32| {
        a.0 < b.0 + b.2 + pad
            && a.0 + a.2 + pad > b.0
            && a.1 < b.1 + b.3 + pad
            && a.1 + a.3 + pad > b.1
    };
    let hits_data = |r: (f32, f32, f32, f32)| {
        bars.iter().any(|b| overlaps(r, (b.x, b.y, b.w, b.h), 3.0))
            || values.iter().any(|&v| overlaps(r, v, 3.0))
    };
    let hits_notes = |r: (f32, f32, f32, f32)| placed.iter().any(|&p| overlaps(r, p, 4.0));
    let clear_x_at = |text_y: f32| -> f32 {
        let band = (0.0, text_y - 1.0, f32::INFINITY, box_h);
        let mut right = x0;
        for b in bars {
            if band.1 < b.y + b.h + 3.0 && band.1 + band.3 + 3.0 > b.y {
                right = right.max(b.x + b.w);
            }
        }
        for &v in values {
            if band.1 < v.1 + v.3 + 3.0 && band.1 + band.3 + 3.0 > v.1 {
                right = right.max(v.0 + v.2);
            }
        }
        if right > x0 {
            (right + 6.0 + half_w).max(base_cx)
        } else {
            base_cx
        }
    };

    // Keep single-line annotations in their existing spot when completely clear.
    if block.lines.len() <= 1 {
        let above_y = point.1 - block.height - 4.0;
        if above_y >= y0 + 1.0 {
            let r = rect_at(base_cx, above_y);
            if !hits_data(r) && !hits_notes(r) {
                return (base_cx, above_y);
            }
        }
    }

    // Preferred vertical position: centered on the category row, clamped inside
    // the plot band so the box never spills past the axes unnecessarily.
    let lo_y = y0 + 1.0;
    let hi_y = (y1 - block.height - 1.0).max(lo_y);
    let centered_y = (point.1 - block.height / 2.0).clamp(lo_y, hi_y);

    // First stay aligned with the annotation's own category row (`centered_y`):
    // at `base_cx` if clear, otherwise directly to the right of all bars and
    // value labels in that row. Only shift vertically when another already-placed
    // annotation occupies that spot.
    let row_cx = if !hits_data(rect_at(base_cx, centered_y)) {
        base_cx
    } else {
        clear_x_at(centered_y)
    };
    if !hits_notes(rect_at(row_cx, centered_y)) {
        return (row_cx, centered_y);
    }

    // Build vertical fallback candidates around colliding already-placed notes,
    // staying strictly inside `[lo_y, hi_y]` so annotations never spill over
    // the chart title, top legend, or x-axis ticks.
    let mut y_cands = Vec::new();
    for &p in placed {
        let below = p.1 + p.3 + 5.5;
        let above = p.1 - box_h - 3.5;
        if below <= hi_y {
            y_cands.push(below);
        }
        if above >= lo_y {
            y_cands.push(above);
        }
    }

    let mut best: Option<((f32, f32), f32)> = None;
    for cand_y in &y_cands {
        let cand_cx = if !hits_data(rect_at(base_cx, *cand_y)) {
            base_cx
        } else {
            clear_x_at(*cand_y)
        };
        let r = rect_at(cand_cx, *cand_y);
        if !hits_data(r) && !hits_notes(r) {
            let dist = ((cand_cx - row_cx).powi(2) + (cand_y - centered_y).powi(2)).sqrt();
            if best.is_none_or(|(_, d)| dist < d) {
                best = Some(((cand_cx, *cand_y), dist));
            }
        }
    }
    if let Some((pos, _)) = best {
        return pos;
    }

    // Fallback: stay at `centered_y`, slide right past every overlapping bar,
    // value label, and previously placed annotation.
    let mut cx = row_cx;
    let max_steps = bars.len() + values.len() + placed.len() + 1;
    for _ in 0..max_steps {
        let r = rect_at(cx, centered_y);
        let mut furthest = None::<f32>;
        for b in bars {
            if overlaps(r, (b.x, b.y, b.w, b.h), 3.0) {
                let next = b.x + b.w + 6.0 + half_w;
                furthest = Some(furthest.map_or(next, |f| f.max(next)));
            }
        }
        for &v in values {
            if overlaps(r, v, 3.0) {
                let next = v.0 + v.2 + 6.0 + half_w;
                furthest = Some(furthest.map_or(next, |f| f.max(next)));
            }
        }
        for &p in placed {
            if overlaps(r, p, 4.0) {
                let next = p.0 + p.2 + 6.0 + half_w;
                furthest = Some(furthest.map_or(next, |f| f.max(next)));
            }
        }
        if let Some(next) = furthest {
            cx = next.max(cx + 1.0);
        } else {
            break;
        }
    }
    (cx, centered_y)
}

/// A non-empty drawn bar rectangle, tagged with its category index on category
/// charts so an annotation placed on its own category's bar is not treated as
/// colliding with a neighboring bar.
struct BarBox {
    category: Option<usize>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// Nudges an annotation's horizontal center `cx` clear of vertically
/// overlapping neighboring bars while respecting hard axis walls and keeping
/// `anchor_x` inside the annotation box (REQ-237).
fn avoid_neighbor_bars(
    cx: f32,
    anchor_x: f32,
    half_w: f32,
    walls: (f32, Option<f32>),
    arrow: bool,
    neighbors: &[&BarBox],
) -> f32 {
    if neighbors.is_empty() {
        return cx;
    }
    let overlap = |x: f32, margin: f32| -> f32 {
        neighbors
            .iter()
            .map(|b| {
                let lo = (x - half_w).max(b.x - margin);
                let hi = (x + half_w).min(b.x + b.w + margin);
                (hi - lo).max(0.0)
            })
            .sum()
    };
    if overlap(cx, 2.0) == 0.0 {
        return cx;
    }
    let reach = if arrow {
        (half_w - 4.0).max(0.0)
    } else {
        half_w
    };
    let lo = walls.0.max(anchor_x - reach);
    let hi = walls
        .1
        .map_or(anchor_x + reach, |max| max.min(anchor_x + reach));
    if lo > hi {
        return cx;
    }
    for margin in [4.0_f32, 1.0, 0.0] {
        let mut best: Option<(f32, f32)> = None;
        let mut consider = |cand: f32| {
            if cand >= lo && cand <= hi && overlap(cand, margin) == 0.0 {
                let dist = (cand - anchor_x).abs();
                if best.is_none_or(|(_, d)| dist < d) {
                    best = Some((cand, dist));
                }
            }
        };
        consider(lo);
        consider(hi);
        for b in neighbors {
            consider(b.x + b.w + margin + half_w);
            consider(b.x - margin - half_w);
        }
        if let Some((cand, _)) = best {
            return cand;
        }
    }
    let mut best = cx.clamp(lo, hi);
    let mut best_key = (overlap(best, 0.0), (best - anchor_x).abs());
    let mut consider = |cand: f32| {
        let cand = cand.clamp(lo, hi);
        let key = (overlap(cand, 0.0), (cand - anchor_x).abs());
        if key.0 < best_key.0 - 1e-3 || ((key.0 - best_key.0).abs() <= 1e-3 && key.1 < best_key.1) {
            best = cand;
            best_key = key;
        }
    };
    consider(lo);
    consider(hi);
    for b in neighbors {
        consider(b.x + b.w + half_w);
        consider(b.x - half_w);
    }
    best
}

/// Minimum plot width so adjacent continuous x-axis tick labels keep a
/// clean gap between them (capped so extreme custom ticks cannot explode
/// the canvas).
fn min_tick_width(labels: &[(f32, Block)]) -> f32 {
    let mut ordered: Vec<(f32, f32)> = labels.iter().map(|(at, b)| (*at, b.width)).collect();
    ordered.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut need = 0.0f32;
    for pair in ordered.windows(2) {
        let gap = pair[1].0 - pair[0].0;
        if gap > 1e-4 {
            let space = (pair[0].1 + pair[1].1) / 2.0 + 10.0;
            need = need.max(space / gap);
        }
    }
    need.min(1200.0)
}

/// The plot's categories.
struct Plot {
    count: usize,
}

impl Plot {
    /// The room of bar lane `lane` of `of` in category `i`, along the
    /// categories (0 to 1): `share` of the category's room, in its middle.
    fn lane(&self, i: usize, lane: usize, of: usize, share: f32) -> (f32, f32) {
        let slot = 1.0 / self.count as f32;
        let group = slot * share;
        let each = group / of.max(1) as f32;
        let start = i as f32 * slot + (slot - group) / 2.0 + each * lane as f32;
        (start, start + each)
    }
}

/// Each series' place among the bars of a category, and how many share
/// it: every bar its own lane side by side, or, stacked, one lane for
/// each value axis.
fn bar_lanes(d: &Diagram, drawn: &[Drawn]) -> Vec<Option<(usize, usize)>> {
    let bars: Vec<usize> = (0..drawn.len())
        .filter(|&i| drawn[i].series.kind == Kind::Bar)
        .collect();
    let axes = bars.iter().any(|&i| drawn[i].series.v2) as usize
        + bars.iter().any(|&i| !drawn[i].series.v2) as usize;
    (0..drawn.len())
        .map(|i| {
            let lane = bars.iter().position(|&b| b == i)?;
            Some(if d.stacked {
                (usize::from(drawn[i].series.v2 && axes == 2), axes)
            } else {
                (lane, bars.len())
            })
        })
        .collect()
}

fn lanes_of(
    lanes: &[Option<(usize, usize)>],
    drawn: &[Drawn],
    s: &Drawn,
) -> Option<(usize, usize)> {
    let at = drawn.iter().position(|other| std::ptr::eq(other, s))?;
    lanes[at]
}

/// Where `value` lies along `scale`, at its end where it lies beyond: a
/// value off a written range stands at its edge, as a bar's does.
fn within(scale: &Scale, value: f64) -> f32 {
    scale.at(value).clamp(0.0, 1.0)
}

/// The places of a line's or a scatter's values on the page.
fn series_points(
    s: &Drawn,
    scale: &Scale,
    place_of: &dyn Fn(usize, Option<f64>) -> f32,
    pos: &dyn Fn(f32, f32) -> (f32, f32),
) -> Vec<(f32, f32)> {
    match &s.series.values {
        Values::Points(points) => points
            .iter()
            .map(|&(x, y)| pos(place_of(0, Some(x)), within(scale, y)))
            .collect(),
        Values::Each(_) => s
            .spans
            .iter()
            .enumerate()
            .map(|(i, span)| pos(place_of(i, None), within(scale, span.1)))
            .collect(),
    }
}

pub(super) fn marker(
    canvas: &mut Canvas,
    layer: Layer,
    (x, y): (f32, f32),
    shape: Shape,
    size: f32,
    color: Color,
) {
    let r = size / 2.0;
    match shape {
        Shape::Circle => canvas.ellipse(layer, (x, y), (r, r), Some(color), None),
        Shape::Square => canvas.rect(layer, (x - r, y - r, size, size), 0.0, Some(color), None),
        Shape::Triangle => canvas.polygon(
            layer,
            &[(x, y - r), (x + r, y + r * 0.8), (x - r, y + r * 0.8)],
            Some(color),
            None,
        ),
    }
}

/// The series with their colors and their spans: a bar from the value
/// axis's base, or, stacked, from the bars of its category before it; an
/// area always on the areas before it, as PlantUML stacks them.
fn drawn<'a>(d: &'a Diagram, look: &Look) -> Result<Vec<Drawn<'a>>, Declined> {
    use std::collections::HashMap;
    let mut up: HashMap<(bool, usize), f64> = HashMap::new();
    let mut down: HashMap<(bool, usize), f64> = HashMap::new();
    let mut areas: HashMap<(bool, usize), f64> = HashMap::new();
    let mut out = Vec::new();
    for (index, series) in d.series.iter().enumerate() {
        let class = series
            .class
            .as_ref()
            .and_then(|class| look.classes.get(class));
        let part = match series.kind {
            Kind::Bar => &look.bar,
            Kind::Line => &look.line,
            Kind::Area => &look.area,
            Kind::Scatter => &look.scatter,
        };
        let style = merged(class, &merged(Some(part), &look.series));
        let main = |c: &Class| match series.kind {
            Kind::Bar | Kind::Area => c.fill.or(c.line),
            Kind::Line => c.line.or(c.fill),
            Kind::Scatter => c.marker.or(c.fill),
        };
        // A color the chart names stays as written; the palette's, on a
        // line or a point, reads on the page.
        let color = series
            .color
            .or_else(|| class.and_then(main))
            .or_else(|| main(part))
            .or_else(|| main(&look.series))
            .unwrap_or_else(|| match series.kind {
                Kind::Line | Kind::Scatter => {
                    look.color(index).legible_on(look.ground(), look.ink, 3.0)
                }
                Kind::Bar | Kind::Area => look.color(index),
            });
        let spans: Vec<(f64, f64)> = match &series.values {
            Values::Points(points) => points.iter().map(|p| (p.1, p.1)).collect(),
            Values::Each(values) => values
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    let key = (series.v2, i);
                    let on = |stack: &mut HashMap<(bool, usize), f64>| {
                        let from = stack.get(&key).copied().unwrap_or(0.0);
                        stack.insert(key, from + v);
                        (from, from + v)
                    };
                    match series.kind {
                        Kind::Bar if d.stacked && v >= 0.0 => on(&mut up),
                        Kind::Bar if d.stacked => on(&mut down),
                        Kind::Bar => (0.0, v),
                        Kind::Area => on(&mut areas),
                        Kind::Line | Kind::Scatter => (v, v),
                    }
                })
                .collect(),
        };
        if spans.iter().any(|(a, b)| !(a.is_finite() && b.is_finite())) {
            return Err(Declined::refused(
                series.line,
                "these values add up to more than a chart can draw",
            ));
        }
        out.push(Drawn {
            series,
            color,
            style,
            spans,
        });
    }
    Ok(out)
}

/// A series' class over its part's style.
fn merged(class: Option<&Class>, part: &Class) -> Class {
    let class = class.cloned().unwrap_or_default();
    Class {
        fill: class.fill.or(part.fill),
        line: class.line.or(part.line),
        thickness: class.thickness.or(part.thickness),
        shape: class.shape.or(part.shape),
        size: class.size.or(part.size),
        marker: class.marker.or(part.marker),
    }
}

#[cfg(test)]
mod tests {
    /// The chart `text` drawn.
    fn svg(text: &str) -> String {
        crate::render(&format!("@startchart\n{text}\n@endchart\n")).unwrap()
    }

    /// The rectangles of `color`: x, y, width, height.
    fn rects(svg: &str, color: &str) -> Vec<[f32; 4]> {
        svg.split("<rect")
            .skip(1)
            .filter(|rect| rect.contains(&format!("fill=\"{color}\"")))
            .map(|rect| {
                let number = |name: &str| -> f32 {
                    let at = rect.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
                    rect[at..].split('"').next().unwrap().parse().unwrap()
                };
                [number("x"), number("y"), number("width"), number("height")]
            })
            .collect()
    }

    /// Grouped, two bars stand side by side in their category; stacked,
    /// the second stands on the first; turned, they lie across.
    #[test]
    fn bars_stand_side_by_side_on_one_another_or_across() {
        let series = "h-axis [A, B]\nv-axis 0 --> 100\nbar \"x\" [20, 40] #FF0000\nbar \"y\" [30, 10] #0000FF";
        let grouped = svg(series);
        let (red, blue) = (rects(&grouped, "#FF0000"), rects(&grouped, "#0000FF"));
        assert_eq!((red.len(), blue.len()), (2, 2));
        assert!(blue[0][0] > red[0][0] + red[0][2] - 0.5, "{red:?} {blue:?}");
        assert!((red[0][1] + red[0][3] - (blue[0][1] + blue[0][3])).abs() < 0.5);
        let stacked = svg(&format!("stackMode stacked\n{series}"));
        let (red, blue) = (rects(&stacked, "#FF0000"), rects(&stacked, "#0000FF"));
        assert!((red[0][0] - blue[0][0]).abs() < 0.5, "{red:?} {blue:?}");
        assert!(
            (blue[0][1] + blue[0][3] - red[0][1]).abs() < 0.5,
            "{red:?} {blue:?}"
        );
        // Thirty on twenty is half the axis: as high as twenty and thirty.
        assert!((red[0][3] / 20.0 - blue[0][3] / 30.0).abs() < 0.01);
        let turned =
            svg("orientation horizontal\nv-axis [A, B]\nh-axis 0 --> 100\nbar [80, 40] #FF0000");
        let bars = rects(&turned, "#FF0000");
        assert!(
            bars[0][2] > bars[0][3] && bars[0][2] > 2.0 * bars[1][2] - 0.5,
            "{bars:?}"
        );
    }

    /// The axes' words and titles, the legend's names, the values a
    /// series writes, an annotation and a style all reach the picture; a
    /// sum too large to draw is a mistake on its line.
    #[test]
    fn a_chart_draws_what_it_says() {
        let drawn = svg(
            "<style>\nchartDiagram {\n  scatter {\n    MarkerShape square\n  }\n}\n.hot {\n  MarkerColor #00FF00\n}\n</style>\nh-axis \"Quarter\" [Q1, Q2]\nv-axis \"Revenue\" 0 --> 100 spacing 50\nv2-axis \"Share\" 0 --> 10\nbar \"Sales\" [45, 62] labels\nline \"Share\" [3, 4] v2\nscatter <<hot>> \"Checks\" [40, 50]\narea \"Base\" [10, 10]\nannotation \"Peak\" at (Q2, 62) <<arrow>>\nlegend bottom",
        );
        for words in [
            ">Q1<",
            ">Revenue<",
            ">Share<",
            ">Sales<",
            ">Checks<",
            ">62<",
            ">Peak<",
            ">50<",
            ">10<",
        ] {
            assert!(drawn.contains(words), "{words}: {drawn}");
        }
        // The scatter's points, squares in the class's color.
        assert_eq!(
            rects(&drawn, "#00FF00").len(),
            2 + 1,
            "two points and the legend's"
        );
        let source = "@startchart\nstackMode stacked\nbar [1.7e308]\nbar [1.7e308]\n@endchart\n";
        let why = crate::render(source).unwrap_err();
        assert!(why.refused && why.line == Some(3), "{why:?}");
    }

    /// Values too far apart for an axis are a mistake on their line; a
    /// value beyond a written range stands at its edge, the picture whole.
    #[test]
    fn values_beyond_an_axis_keep_the_picture_whole() {
        let source = "@startchart\nh-axis [A, B]\nbar [-1.7e308, 1.7e308]\n@endchart\n";
        let why = crate::render(source).unwrap_err();
        assert!(why.refused && why.line == Some(2), "{why:?}");
        let far = svg(
            "h-axis [A, B]\nv-axis 0 --> 100\nline [1e300, 150]\nscatter [-1e300, 50]\narea [1e300, 1]\nannotation \"x\" at (A, 1e300)",
        );
        assert!(!far.contains("inf") && !far.contains("NaN"), "{far}");
        let plain = svg("h-axis [A, B]\nv-axis 0 --> 100\nline [10, 20]");
        let height = |svg: &str| {
            svg.split("height=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
                .to_owned()
        };
        // As high as a chart within its range, but for the annotation's
        // words over its top.
        let (far, plain) = (
            height(&far).parse::<f32>().unwrap(),
            height(&plain).parse::<f32>().unwrap(),
        );
        assert!((far - plain).abs() < 30.0, "{far} {plain}");
    }

    /// An axis's title, a series' name and an annotation are tied to the
    /// lines that write them, for a click and the caret's light.
    #[test]
    fn its_words_are_tied_to_their_lines() {
        let source = "@startchart\nh-axis \"Quarter\" [Q1]\nbar \"Sales\" [4]\nannotation \"Peak\" at (Q1, 4)\nlegend right\n@endchart\n";
        let (_, map) = crate::render_mapped(source, None).unwrap();
        let mut lines: Vec<usize> = map.tied.iter().map(|tie| tie.line).collect();
        lines.sort_unstable();
        lines.dedup();
        assert_eq!(lines, [1, 2, 3], "{:?}", map.tied);
    }

    /// A chart's own setting on a part that does not draw it is not
    /// supported; in another diagram it changes nothing, as in PlantUML.
    #[test]
    fn a_marker_goes_where_a_chart_draws_it() {
        let style = |part: &str| {
            format!(
                "<style>\nchartDiagram {{\n  {part} {{\n    MarkerShape square\n  }}\n}}\n</style>"
            )
        };
        let source = format!("@startchart\n{}\nbar [1]\n@endchart\n", style("axis"));
        assert!(crate::render(&source).is_err());
        let source = format!(
            "@startchart\n{}\nscatter [1]\n@endchart\n",
            style("scatter")
        );
        assert!(crate::render(&source).is_ok());
        let class = "@startuml\n<style>\nclassDiagram {\n  class {\n    MarkerSize 4\n  }\n}\n</style>\nclass A\n@enduml\n";
        assert!(crate::render(class).is_ok());
    }

    /// REQ-202 & REQ-203: `annotation ... <<arrow>>` always sits above its
    /// data point with the arrow pointing downward toward the point (never
    /// pointing upward, even at peak values), stays below any chart title,
    /// and clears x-axis tick labels at the bottom.
    #[test]
    fn arrow_annotation_points_toward_point_and_clears_x_axis() {
        let out = svg("title Alpine Snow\n\
             h-axis \"Year\" 1955 --> 2025 spacing 10\n\
             v-axis \"Snow\" 0 --> 50 spacing 10\n\
             line \"Depth\" [(1955, 10), (1970, 50), (2010, 2), (2025, 15)]\n\
             annotation \"No snow\" at (2010, 2) <<arrow>>\n\
             annotation \"Peak\" at (1970, 50) <<arrow>>");
        let tspan_y = |text: &str| -> f32 {
            let needle = format!(">{text}</tspan>");
            let end = out.find(&needle).unwrap();
            let open = out[..end].rfind("<tspan ").unwrap();
            let tag = &out[open..end];
            let s = tag.find("y=\"").unwrap() + 3;
            let e = tag[s..].find('"').unwrap() + s;
            tag[s..e].parse().unwrap()
        };
        let title_y = tspan_y("Alpine Snow");
        let peak_y = tspan_y("Peak");
        let year_y = tspan_y("2005");
        let low_y = tspan_y("No snow");
        assert!(
            peak_y > title_y + 12.0,
            "peak annotation (y={peak_y}) must sit cleanly below chart title (y={title_y})"
        );
        assert!(
            low_y < year_y - 20.0,
            "bottom annotation (y={low_y}) must sit well above x-axis year labels (y={year_y})"
        );
        let mut polys = Vec::new();
        let mut rest = out.as_str();
        while let Some(pos) = rest.find("<polygon points=\"") {
            rest = &rest[pos + 17..];
            let end = rest.find('"').unwrap();
            let pts: Vec<(f32, f32)> = rest[..end]
                .split_whitespace()
                .map(|p| {
                    let (x, y) = p.split_once(',').unwrap();
                    (x.parse().unwrap(), y.parse().unwrap())
                })
                .collect();
            polys.push(pts);
        }
        assert_eq!(polys.len(), 2, "expected two arrow heads");
        for (idx, poly) in polys.iter().enumerate() {
            assert!(
                poly[0].1 > poly[1].1,
                "arrow {idx} must point DOWNWARD toward data point (never upward): {poly:?}"
            );
        }
    }

    /// REQ-238: `\n` in `@startchart` annotations creates real multi-line
    /// breaks, `\\n` stays literal `\n`, Creole markup renders, and multi-line
    /// `<<arrow>>` annotations at peak values reserve headroom below the title.
    #[test]
    fn annotation_supports_newline_escapes_and_creole() {
        let tspan_y = |drawn: &str, text: &str| -> f32 {
            let needle = format!(">{text}</tspan>");
            let end = drawn.find(&needle).unwrap_or_else(|| {
                panic!("missing {needle} in:\n{drawn}");
            });
            let open = drawn[..end].rfind("<tspan ").unwrap();
            let tag = &drawn[open..end];
            let s = tag.find("y=\"").unwrap() + 3;
            let e = tag[s..].find('"').unwrap() + s;
            tag[s..e].parse().unwrap()
        };

        let multi = svg("title AI Coding Plan Tiers ($/month, excl. tax)\n\
             h-axis [Free, Pro, Max, \"My wallet\"]\n\
             v-axis 0 --> 90 spacing 15\n\
             bar [0, 14.99, 74.99, 0] labels\n\
             annotation \"please sell\\na kidney\" at (\"My wallet\", 12)");
        assert!(
            !multi.contains("sell\\na"),
            "escaped \\n must split lines instead of rendering literally:\n{multi}"
        );
        let y1 = tspan_y(&multi, "please sell");
        let y2 = tspan_y(&multi, "a kidney");
        assert!(
            y2 > y1 + 8.0,
            "second line (y={y2}) must sit below first line (y={y1})"
        );

        let escaped = svg("h-axis [A, B]\n\
             bar [10, 20]\n\
             annotation \"keep\\\\nliteral\" at (B, 15)");
        assert!(
            escaped.contains(">keep\\nliteral</tspan>"),
            "double backslash \\\\n must render as literal \\n:\n{escaped}"
        );

        let creole = svg("h-axis [A, B]\n\
             bar [10, 20]\n\
             annotation \"**bold** //it//\\n<color:#FF0000>red</color>\" at (B, 15)");
        assert!(creole.contains("font-weight=\"bold\""), "{creole}");
        assert!(creole.contains("font-style=\"italic\""), "{creole}");
        assert!(creole.contains("fill=\"#FF0000\""), "{creole}");
        assert!(tspan_y(&creole, "red") > tspan_y(&creole, "bold") + 8.0);

        let arrow_peak = svg("title Peak Report\n\
             h-axis [A, B]\n\
             v-axis 0 --> 50\n\
             bar [10, 50]\n\
             annotation \"Line one\\nLine two\\nLine three\" at (B, 50) <<arrow>>");
        let title_y = tspan_y(&arrow_peak, "Peak Report");
        let line1_y = tspan_y(&arrow_peak, "Line one");
        let line3_y = tspan_y(&arrow_peak, "Line three");
        assert!(
            line1_y > title_y + 10.0,
            "multi-line peak <<arrow>> top line (y={line1_y}) must stay below title (y={title_y})"
        );
        assert!(line3_y > line1_y + 16.0);
    }

    /// REQ-237: an `@startchart` annotation avoids overlapping neighboring
    /// bars (no white notch cut into an adjacent bar), while an annotation
    /// placed on its own bar stays centered on it, right-side legends clear
    /// overhanging annotations, and `v2` right axes remain respected.
    #[test]
    fn annotation_clears_neighboring_bars_and_respects_axes() {
        // Exact Studio Repro 1 (large font + purple bar) and an even wider label.
        for label in ["sell a kidney?", "maybe sell a kidney today?"] {
            let drawn = svg(&format!(
                "skinparam defaultFontSize 18\n\
                 title AI Coding Plan Tiers ($/month, excl. tax)\n\
                 h-axis [Free, Pro, Max, \"My wallet\"]\n\
                 v-axis 0 --> 90 spacing 15\n\
                 bar [0, 14.99, 74.99, 0] #6C5CE7 labels\n\
                 annotation \"{label}\" at (\"My wallet\", 12)"
            ));
            let bars = rects(&drawn, "#6C5CE7");
            let max_bar = bars
                .iter()
                .max_by(|a, b| a[3].total_cmp(&b[3]))
                .expect("max bar");
            let whites = rects(&drawn, "#FFFFFF");
            let note_box = whites.last().expect("annotation backing rect");
            assert!(
                note_box[0] >= max_bar[0] + max_bar[2] + 1.5,
                "`{label}`: annotation box {note_box:?} overlaps Max bar {max_bar:?}"
            );
        }

        // Middle category with tall neighbor on the right nudges left into open space.
        let mid = svg("skinparam defaultFontSize 18\n\
             h-axis [Free, Pro, Max, \"My wallet\"]\n\
             v-axis 0 --> 90 spacing 15\n\
             bar [0, 0, 74.99, 0] #6C5CE7\n\
             annotation \"very cheap tier here\" at (Pro, 12)");
        let max_bar = rects(&mid, "#6C5CE7")
            .into_iter()
            .max_by(|a, b| a[3].total_cmp(&b[3]))
            .unwrap();
        let note_box = *rects(&mid, "#FFFFFF").last().unwrap();
        assert!(
            note_box[0] + note_box[2] <= max_bar[0] - 1.5,
            "middle annotation {note_box:?} must clear right neighbor Max bar {max_bar:?}"
        );

        // Annotation placed on its own bar stays centered on that bar.
        let own = svg("h-axis [Free, Pro, Max]\n\
             v-axis 0 --> 90\n\
             bar [0, 15, 75] #6C5CE7\n\
             annotation \"Popular\" at (Max, 40)");
        let max_bar = rects(&own, "#6C5CE7")
            .into_iter()
            .max_by(|a, b| a[3].total_cmp(&b[3]))
            .unwrap();
        let note_box = *rects(&own, "#FFFFFF").last().unwrap();
        let bar_mid = max_bar[0] + max_bar[2] / 2.0;
        let note_mid = note_box[0] + note_box[2] / 2.0;
        assert!(
            (note_mid - bar_mid).abs() < 2.0,
            "annotation on its own bar must stay centered: bar_mid={bar_mid}, note_mid={note_mid}"
        );

        // Right legend moves clear of an overhanging annotation.
        let with_legend = svg("skinparam defaultFontSize 18\n\
             h-axis [Free, Pro, Max, \"My wallet\"]\n\
             v-axis 0 --> 90\n\
             bar \"Price\" [0, 15, 75, 0] #6C5CE7\n\
             annotation \"maybe sell a kidney today?\" at (\"My wallet\", 12)\n\
             legend right");
        let note_box = *rects(&with_legend, "#FFFFFF").last().unwrap();
        let legend_swatch = rects(&with_legend, "#6C5CE7")
            .into_iter()
            .max_by(|a, b| a[0].total_cmp(&b[0]))
            .unwrap();
        assert!(
            legend_swatch[0] >= note_box[0] + note_box[2] + 4.0,
            "right legend swatch {legend_swatch:?} overlaps overhanging annotation {note_box:?}"
        );

        // With a v2 right axis, edge annotations stay left of the v2 axis line.
        let with_v2 = svg("skinparam defaultFontSize 18\n\
             h-axis [Free, Pro, Max, \"My wallet\"]\n\
             v-axis 0 --> 90\n\
             v2-axis 0 --> 10\n\
             bar [0, 15, 75, 0] #6C5CE7\n\
             line [1, 2, 3, 4] v2\n\
             annotation \"sell a kidney?\" at (\"My wallet\", 12)");
        let note_box = *rects(&with_v2, "#FFFFFF").last().unwrap();
        // Rightmost vertical axis line is the v2 axis at x1.
        let v2_x = with_v2
            .split("<line ")
            .skip(1)
            .filter_map(|tag| {
                let num = |k: &str| -> Option<f32> {
                    let at = tag.find(&format!("{k}=\""))? + k.len() + 2;
                    tag[at..].split('"').next()?.parse().ok()
                };
                let (x1, y1, x2, y2) = (num("x1")?, num("y1")?, num("x2")?, num("y2")?);
                ((x1 - x2).abs() < 0.1 && (y2 - y1).abs() > 100.0).then_some(x1)
            })
            .fold(0.0_f32, f32::max);
        assert!(
            note_box[0] + note_box[2] <= v2_x - 0.5,
            "annotation {note_box:?} must stay left of v2 axis at x={v2_x}"
        );
    }

    /// REQ-242: multi-line annotations in a horizontal `@startchart` never
    /// cover bars, value labels (such as `41.9`), or one another.
    #[test]
    fn horizontal_multiline_annotations_clear_bars_values_and_each_other() {
        let drawn = svg("orientation horizontal\n\
             v-axis [\"Video in window\\n1080p60\", \"Idle desktop\", \"Scroll heavy\"]\n\
             h-axis \"Watts\" 0 --> 60 spacing 10\n\
             bar \"Before\" [48.2, 18.5, 34.0] #4E79A7 labels\n\
             bar \"After\" [41.9, 12.1, 25.4] #F28E2B labels\n\
             annotation \"-6.3 W\\n(-13%)\" at (\"Video in window\\n1080p60\", 41.9)\n\
             annotation \"-6.4 W\\n(-35%)\" at (\"Idle desktop\", 12.1)\n\
             annotation \"-8.6 W\\n(-25%)\" at (\"Scroll heavy\", 25.4)");
        let bars: Vec<[f32; 4]> = rects(&drawn, "#4E79A7")
            .into_iter()
            .chain(rects(&drawn, "#F28E2B"))
            .collect();
        assert_eq!(bars.len(), 6);
        let whites = rects(&drawn, "#FFFFFF");
        // Last 3 white backing rects are the 3 annotations (page background is first if any).
        let notes = &whites[whites.len() - 3..];
        let overlaps = |a: [f32; 4], b: [f32; 4]| {
            a[0] < b[0] + b[2] - 0.5
                && a[0] + a[2] > b[0] + 0.5
                && a[1] < b[1] + b[3] - 0.5
                && a[1] + a[3] > b[1] + 0.5
        };
        // 1. No annotation overlaps any bar.
        for (ni, &note) in notes.iter().enumerate() {
            for (bi, &bar) in bars.iter().enumerate() {
                assert!(
                    !overlaps(note, bar),
                    "horizontal annotation {ni} ({note:?}) overlaps bar {bi} ({bar:?})"
                );
            }
        }
        // 2. No annotation overlaps any other annotation.
        for i in 0..notes.len() {
            for j in (i + 1)..notes.len() {
                assert!(
                    !overlaps(notes[i], notes[j]),
                    "horizontal annotations {i} ({:?}) and {j} ({:?}) overlap",
                    notes[i],
                    notes[j]
                );
            }
        }
        // 3. No annotation overlaps the `41.9` value label.
        let needle = ">41.9</tspan>";
        let end = drawn.find(needle).expect("41.9 value label");
        let open = drawn[..end].rfind("<tspan ").unwrap();
        let tag = &drawn[open..end];
        let attr = |k: &str| -> f32 {
            let s = tag.find(&format!("{k}=\"")).unwrap() + k.len() + 2;
            tag[s..].split('"').next().unwrap().parse().unwrap()
        };
        let val_box = [attr("x"), attr("y") - 10.0, attr("textLength"), 13.0];
        for (ni, &note) in notes.iter().enumerate() {
            assert!(
                !overlaps(note, val_box),
                "horizontal annotation {ni} ({note:?}) overlaps 41.9 value label ({val_box:?})"
            );
        }
    }

    /// REQ-243: `\n` in `@startchart` category names renders as a real line
    /// break (with `\\n` preserved as literal `\n`) and widens/tallens slots so
    /// adjacent multi-line categories do not overlap.
    #[test]
    fn category_names_support_newline_escapes_without_overlap() {
        let drawn = svg(
            "h-axis [\"Video in window\\n1080p60\", \"Idle desktop\\n4K60\", \"Keep\\\\nliteral\"]\n\
             v-axis 0 --> 60 spacing 10\n\
             bar [41.9, 12.1, 20.0]",
        );
        assert!(
            !drawn.contains("window\\n1080p60"),
            "\\n must split into real lines:\n{drawn}"
        );
        assert!(drawn.contains(">Video in window</tspan>"), "{drawn}");
        assert!(drawn.contains(">1080p60</tspan>"), "{drawn}");
        assert!(drawn.contains(">Keep\\nliteral</tspan>"), "{drawn}");

        let tspan_box = |text: &str| -> [f32; 4] {
            let needle = format!(">{text}</tspan>");
            let end = drawn.find(&needle).unwrap();
            let open = drawn[..end].rfind("<tspan ").unwrap();
            let tag = &drawn[open..end];
            let attr = |k: &str| -> f32 {
                let s = tag.find(&format!("{k}=\"")).unwrap() + k.len() + 2;
                tag[s..].split('"').next().unwrap().parse().unwrap()
            };
            [attr("x"), attr("y") - 10.0, attr("textLength"), 13.0]
        };
        let l1 = tspan_box("Video in window");
        let l2 = tspan_box("1080p60");
        let next = tspan_box("Idle desktop");
        assert!(
            l2[1] > l1[1] + 8.0,
            "second line below first: {l1:?} {l2:?}"
        );
        assert!(
            l1[0] + l1[2] < next[0] - 2.0,
            "adjacent multi-line categories must not overlap: {l1:?} vs {next:?}"
        );
    }

    /// REQ-244: when `orientation horizontal` has categories on `h-axis` and
    /// range `0 --> 60` on `v-axis`, Omaspec swaps them automatically so
    /// category names appear on the vertical axis and the value scale stops at
    /// 60 instead of defaulting to 100.
    #[test]
    fn horizontal_chart_auto_swaps_reversed_axes() {
        let drawn = svg("orientation horizontal\n\
             h-axis [\"Video in window\\n1080p60\", \"Idle\"]\n\
             v-axis 0 --> 60 spacing 10\n\
             bar [41.9, 12.1] #4E79A7 labels\n\
             annotation \"Target\" at (\"Idle\", 12.1)");
        assert!(drawn.contains(">Video in window</tspan>"), "{drawn}");
        assert!(drawn.contains(">1080p60</tspan>"), "{drawn}");
        assert!(drawn.contains(">Idle</tspan>"), "{drawn}");
        assert!(drawn.contains(">60</tspan>"), "{drawn}");
        assert!(
            !drawn.contains(">100</tspan>"),
            "horizontal scale must follow v-axis 0 --> 60, not default to 100:\n{drawn}"
        );
        assert!(drawn.contains(">Target</tspan>"), "{drawn}");
    }
}
