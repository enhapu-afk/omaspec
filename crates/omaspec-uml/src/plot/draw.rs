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
    // What each axis says along it: its place (0 to 1) and its words.
    let category_labels: Vec<(f32, Block)> = match &places {
        Some(scale) => scale
            .ticks
            .iter()
            .map(|(v, t)| (scale.at(*v), label(t, look.tick_font)))
            .collect(),
        None => (0..count)
            .map(|i| {
                let name = cat_axis.categories.get(i).map_or("", String::as_str);
                ((i as f32 + 0.5) / count as f32, label(name, look.tick_font))
            })
            .collect(),
    };
    let ticks_of = |scale: &Scale| -> Vec<(f32, Block)> {
        scale
            .ticks
            .iter()
            .map(|(v, t)| (scale.at(*v), label(t, look.tick_font)))
            .collect()
    };
    let value_labels = ticks_of(&primary);
    let second_labels = second.as_ref().map(ticks_of).unwrap_or_default();
    let (left_labels, bottom_labels) = if d.horizontal {
        (&category_labels, &value_labels)
    } else {
        (&value_labels, &category_labels)
    };
    let widest = |labels: &[(f32, Block)]| labels.iter().map(|l| l.1.width).fold(0.0, f32::max);
    let tallest = |labels: &[(f32, Block)]| labels.iter().map(|l| l.1.height).fold(0.0, f32::max);
    // The plot's room: each category room for its words, and enough width on
    // continuous axes so adjacent tick labels (such as `YYYY-MM-DD`) never
    // overlap.
    let (width, height) = if d.horizontal {
        let slot = (tallest(&category_labels) + 14.0).max(36.0);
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
        .filter(|note| note.arrow)
        .filter_map(|note| {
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
            let block = label(&note.text, look.note_font);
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
        canvas.part(part(k), |canvas| {
            canvas.polygon(Layer::Frames, &outline, Some(s.color), stroke);
        });
    }
    let lanes = bar_lanes(d, &drawn);
    for (k, (s, lane)) in drawn.iter().zip(&lanes).enumerate() {
        let Some((lane, of)) = lane else { continue };
        let scale = scale_of(s.series);
        canvas.part(part(k), |canvas| {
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
        canvas.part(part(k), |canvas| {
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
        canvas.part(part(k), |canvas| {
            for point in series_points(s, scale, &place_of, &pos) {
                marker(canvas, Layer::Lines, point, shape, size, s.color);
            }
        });
    }
    // The values the series write at them.
    for (k, s) in drawn.iter().enumerate().filter(|(_, s)| s.series.labels) {
        let scale = scale_of(s.series);
        let lanes = lanes_of(&lanes, &drawn, s);
        canvas.part(part(k), |canvas| {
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
            canvas.text(
                Layer::Front,
                t,
                (x1 + GAP, y1 - t.height / 2.0),
                Align::Left,
            );
        } else {
            let y = y1 + TICK + GAP / 2.0 + tallest(bottom_labels) + GAP / 2.0;
            canvas.text(Layer::Front, t, (x0 + width / 2.0, y), Align::Center);
        }
    }

    // The annotations, at their places.
    for note in &d.annotations {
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
        let block = label(&note.text, look.note_font).written_on(note.line);
        // The words on the page's color, so they read over a bar.
        let backed = |canvas: &mut Canvas, (x, y): (f32, f32)| {
            let ground = look.page.unwrap_or(Color::WHITE);
            let room = (
                x - block.width / 2.0 - 3.0,
                y - 1.0,
                block.width + 6.0,
                block.height + 2.0,
            );
            canvas.rect(Layer::Front, room, 3.0, Some(ground), None);
            canvas.text(Layer::Front, &block, (x, y), Align::Center);
        };
        let pad_x = block.width / 2.0 + 4.0;
        let label_x = if width > pad_x * 2.0 {
            point.0.clamp(x0 + pad_x, x1 - pad_x)
        } else {
            point.0
        };
        if note.arrow {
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
            let text_y = tail_y - block.height - 2.0;
            backed(&mut canvas, (label_x, text_y));
        } else {
            let above_y = point.1 - block.height - 4.0;
            let text_y = if above_y >= y0 + 1.0 {
                above_y
            } else {
                (point.1 + 4.0).min((y1 - block.height - 2.0).max(y0 + 1.0))
            };
            backed(&mut canvas, (label_x, text_y));
        }
    }

    // The legend, at its side.
    if let (Some(legend), Some(side)) = (&legend, d.legend) {
        let chart_left = x0 - widest(left_labels) - TICK - GAP - along(&left_title, d.v.label_top);
        let tick_overhang = bottom_labels
            .iter()
            .map(|(at, b)| (*at * width + b.width / 2.0 - width).max(0.0))
            .fold(0.0f32, f32::max);
        let at = match side {
            Side::Right => (x1 + right_axis.max(tick_overhang) + beside + LEGEND_GAP, y0),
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
}
