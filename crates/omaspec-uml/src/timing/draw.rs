//! Draws a timing diagram on its own axis. One time unit has one width, so
//! a constraint stays as long as the times say.

use super::skin::Skin;
use super::time;
use super::{Constraint, Diagram, Mark, Row, RowKind, StateKind};
use crate::Declined;
use crate::annotations::Annotations;
use crate::color::Color;
use crate::svg::{Align, Canvas, Layer, Stroke};
use crate::text::{self, Block, Family, Font};

const MARGIN: f32 = 10.0;
const ROW_GAP: f32 = 8.0;
const COMPACT_GAP: f32 = 2.0;
const LEVEL: f32 = 20.0;
const COMPACT_LEVEL: f32 = 14.0;
const NAME_GAP: f32 = 14.0;
const INITIAL_STUB: f32 = 24.0;
const HEAD: f32 = 8.0;
/// How wide the axis grows at most so that every state's name fits its
/// box, when no `scale` is set; past it a name is cut short.
const MOST_AXIS: f64 = 2400.0;
/// The room a state's name keeps from its box's ends.
const NAME_AIR: f32 = 4.0;

pub fn draw(diagram: &Diagram) -> Result<String, Declined> {
    draw_mapped(diagram).map(|(svg, _)| svg)
}

pub fn draw_mapped(diagram: &Diagram) -> Result<(String, crate::map::Map), Declined> {
    let skin = Skin::from_params(&diagram.frame.skinparams)?;
    let mut canvas = Canvas::new(&skin.font_name, skin.monochrome);
    canvas.sketch(skin.sketch);
    canvas.shadows(skin.shadow);
    let family = canvas.family();
    let notes = Annotations::new(
        &diagram.frame,
        [skin.title, skin.header, skin.footer, skin.caption],
        family,
    )?;
    let placed = place(diagram, &skin, family, notes.top())?;
    paint(&mut canvas, diagram, &skin, family, &placed)?;
    notes.draw(&mut canvas);
    let mut map = crate::map::Map::default();
    let steps = play_steps(diagram, &placed);
    if !steps.is_empty() {
        map.run = crate::map::Run::Right;
        map.messages = steps;
    }
    let map = canvas.place(map, MARGIN);
    Ok((canvas.finish(MARGIN, skin.background), map))
}

/// Chronological moments along the time axis for playing a timing diagram
/// left to right (REQ-157). Each step spans from one distinct instant to the
/// next (or the end of the axis for the last instant), running its light along
/// the axis while lighting the full height of the lanes for that slice.
fn play_steps(diagram: &Diagram, place: &Place) -> Vec<crate::map::Step> {
    if diagram.rows.is_empty() {
        return Vec::new();
    }
    let mut raw: Vec<(f64, u8, usize)> = Vec::new();
    for row in &diagram.rows {
        for state in &row.states {
            raw.push((state.time, 0, state.mark.line));
        }
    }
    for message in &diagram.messages {
        raw.push((message.time, 1, message.line));
        if (message.to_time - message.time).abs() > 1e-6 {
            raw.push((message.to_time, 2, message.line));
        }
    }
    for highlight in &diagram.highlights {
        raw.push((highlight.start.min(highlight.end), 3, highlight.line));
        raw.push((highlight.start.max(highlight.end), 3, highlight.line));
    }
    for constraint in &diagram.constraints {
        raw.push((constraint.start.min(constraint.end), 3, constraint.line));
        raw.push((constraint.start.max(constraint.end), 3, constraint.line));
    }
    if raw.is_empty() {
        let line = diagram.rows[0].line;
        for &t in &diagram.visited {
            raw.push((t, 4, line));
        }
    }
    if raw.is_empty() {
        return Vec::new();
    }
    raw.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    let mut moments: Vec<(f64, usize)> = Vec::new();
    for (t, _, line) in raw {
        if let Some(last) = moments.last()
            && (t - last.0).abs() <= 1e-6
        {
            continue;
        }
        moments.push((t, line));
    }
    let x_of = |t: f64| place.axis_x + ((t - place.t0) * place.px) as f32;
    let band_top = place.band_top;
    let band_h = (place.axis_y - band_top).max(1.0);
    moments
        .iter()
        .enumerate()
        .map(|(i, &(t, line))| {
            // Each step arrives AT moment `t` from the previous moment (REQ-163),
            // so the playhead stands directly on `t` when the bar displays `@t`,
            // and the final moment never lights the trailing region past the
            // last timestamp (REQ-164).
            let curr_x = x_of(t);
            let (points, left, right) =
                if let Some(&(prev_t, _)) = i.checked_sub(1).and_then(|p| moments.get(p)) {
                    let prev_x = x_of(prev_t);
                    (
                        vec![(prev_x, place.axis_y), (curr_x, place.axis_y)],
                        prev_x.min(curr_x),
                        prev_x.max(curr_x),
                    )
                } else {
                    (vec![(curr_x, place.axis_y)], curr_x, curr_x)
                };
            let label = time::format_tick(t, diagram.time_kind, diagram.date_format.as_deref());
            let states = lane_states_at(diagram, t);
            crate::map::Step {
                line,
                points,
                top: left,
                bottom: right,
                also: vec![[left, band_top, (right - left).max(1.0), band_h]],
                label: Some(label),
                states,
            }
        })
        .collect()
}

/// Active `(lane, state)` pairs across all visible rows at instant `t`
/// (REQ-162).
fn lane_states_at(diagram: &Diagram, t: f64) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for row in &diagram.rows {
        let lane = row.label.split_whitespace().collect::<Vec<_>>().join(" ");
        if row.kind == RowKind::Clock {
            if let Some(clock) = row.clock {
                let state = if clock_high(t + 1e-6, clock) {
                    "high"
                } else {
                    "low"
                };
                out.push((lane, state.to_owned()));
            }
            continue;
        }
        let active = row
            .states
            .iter()
            .rev()
            .find(|s| s.time <= t + 1e-6)
            .map(|s| &s.mark)
            .or(row.initial.as_ref());
        let Some(mark) = active else {
            continue;
        };
        let state = match &mark.kind {
            StateKind::Normal if !mark.name.is_empty() => {
                mark.name.split_whitespace().collect::<Vec<_>>().join(" ")
            }
            StateKind::Simultaneous(items) if !items.is_empty() => items.join(" / "),
            StateKind::HighZ => "-".to_owned(),
            StateKind::Unknown => "?".to_owned(),
            _ => continue,
        };
        out.push((lane, state));
    }
    out
}

struct Lane {
    body: f32,
    height: f32,
    /// Extra room under the waveform for constraints on this row.
    constraints: f32,
}

struct Place {
    lanes: Vec<Lane>,
    name_w: f32,
    axis_x: f32,
    t0: f64,
    t1: f64,
    px: f64,
    axis_y: f32,
    /// Where the highlights begin: above the first row by their captions.
    band_top: f32,
}

fn place(diagram: &Diagram, skin: &Skin, family: Family, top: f32) -> Result<Place, Declined> {
    let (t0, t1, mut px) = axis_of(diagram);
    if diagram.scale.is_none() {
        let most = MOST_AXIS / (t1 - t0).max(1e-6);
        let fit =
            names_fit(diagram, skin, family, t1)?.max(ticks_fit(diagram, skin, family, t0, t1)?);
        px = px.max(fit.min(most));
    }
    let mut name_w: f32 = 0.0;
    let mut preamble: f32 = 0.0;
    for row in &diagram.rows {
        let label = block(&row.label, skin.label, family, row.line)?;
        name_w = name_w.max(label.width);
        let state_font = skin.row_style(row.kind).apply_font(skin.state);
        if row.kind == RowKind::Robust {
            let mut widest: f32 = 0.0;
            for name in &row.order {
                let text = block(name, state_font, family, row.line)?;
                widest = widest.max(text.width);
            }
            let stub = if row
                .initial
                .as_ref()
                .is_some_and(|mark| !matches!(mark.kind, StateKind::Hidden))
            {
                INITIAL_STUB
            } else {
                0.0
            };
            if widest > 0.0 || stub > 0.0 {
                preamble = preamble.max(widest + stub + 10.0);
            }
        } else if row.kind != RowKind::Binary
            && let Some(mark) = &row.initial
            && !matches!(mark.kind, StateKind::Hidden)
        {
            let text = block(&mark.name, state_font, family, mark.line)?;
            let pad = if row.kind == RowKind::Concise {
                24.0
            } else {
                16.0
            };
            preamble = preamble.max(text.width + pad);
        }
        if row.kind == RowKind::Analog
            && let Some(mult) = row.ticks
        {
            let (low, high) = analog_bounds(row);
            for val in analog_tick_values(low, high, mult) {
                let tick = block(&time::format_number(val), skin.header, family, row.line)?;
                preamble = preamble.max(tick.width + 10.0);
            }
        }
    }
    name_w += 4.0;
    let axis_x = name_w + NAME_GAP + if preamble > 0.0 { preamble + 8.0 } else { 0.0 };
    let mut captions: f32 = 0.0;
    for highlight in &diagram.highlights {
        if !highlight.caption.is_empty() {
            let width = ((highlight.end - highlight.start).abs() * px) as f32;
            if let Some(caption) = highlight_caption(
                &highlight.caption,
                width - 2.0 * NAME_AIR,
                skin.highlight_font,
                family,
                highlight.line,
            )? {
                captions = captions.max(caption.height + 6.0);
            }
        }
    }
    let band_top = top;
    let mut y = top + captions;
    let mut lanes = Vec::new();
    for row in &diagram.rows {
        let above = note_height(diagram, &row.key, true, skin, family)?;
        if above > 0.0 {
            y += above + 4.0;
        }
        let constraints = diagram
            .constraints
            .iter()
            .filter(|constraint| constraint.row.as_deref() == Some(row.key.as_str()))
            .count() as f32
            * 16.0;
        let height = body_height(row) + constraints;
        lanes.push(Lane {
            body: y,
            height,
            constraints,
        });
        let gap = if row.compact || diagram.compact {
            COMPACT_GAP
        } else {
            ROW_GAP
        };
        y += height + gap;
        let below = note_height(diagram, &row.key, false, skin, family)?;
        if below > 0.0 {
            y += below + 4.0;
        }
    }
    Ok(Place {
        lanes,
        name_w,
        axis_x,
        t0,
        t1,
        px,
        axis_y: y + 4.0,
        band_top,
    })
}

fn names_fit(diagram: &Diagram, skin: &Skin, family: Family, t1: f64) -> Result<f64, Declined> {
    let mut px: f64 = 0.0;
    for row in &diagram.rows {
        if !matches!(row.kind, RowKind::Concise | RowKind::Rectangle) {
            continue;
        }
        let font = skin.row_style(row.kind).apply_font(skin.state);
        let pad = if row.compact { 2.0 } else { 4.0 };
        let bar_h = (body_height(row) - 2.0 * pad).max(1.0);
        for (index, state) in row.states.iter().enumerate() {
            let end = row.states.get(index + 1).map_or(t1, |next| next.time);
            let span = end - state.time;
            if span <= 0.0 {
                continue;
            }
            let is_last = index + 1 == row.states.len();
            let bevel = |h: f32| -> f32 {
                if row.kind != RowKind::Concise {
                    return 0.0;
                }
                let tip = (h / 2.0).min(10.0) * (font.size / h).min(1.0);
                if is_last { tip } else { 2.0 * tip }
            };
            match &state.mark.kind {
                StateKind::Normal if !state.mark.name.is_empty() => {
                    let name = block(&state.mark.name, font, family, state.mark.line)?;
                    px = px.max(f64::from(name.width + bevel(bar_h) + 2.0 * NAME_AIR + 1.0) / span);
                }
                StateKind::Simultaneous(items) => {
                    let band_h = bar_h / items.len().max(1) as f32;
                    for item in items {
                        let name = block(item, font, family, state.mark.line)?;
                        px = px.max(
                            f64::from(name.width + bevel(band_h) + 2.0 * NAME_AIR + 1.0) / span,
                        );
                    }
                }
                _ => {}
            }
        }
    }
    for highlight in &diagram.highlights {
        let span = (highlight.end - highlight.start).abs();
        if !highlight.caption.is_empty() && span > 0.0 {
            let caption = block(
                &highlight.caption,
                skin.highlight_font,
                family,
                highlight.line,
            )?;
            px = px.max(f64::from(caption.width + 2.0 * NAME_AIR + 1.0) / span);
        }
    }
    Ok(px)
}

/// Ensures adjacent axis ticks have room for their labels without colliding
/// when no explicit `scale` is set (REQ-165).
fn ticks_fit(
    diagram: &Diagram,
    skin: &Skin,
    family: Family,
    t0: f64,
    t1: f64,
) -> Result<f64, Declined> {
    if diagram.hide_axis {
        return Ok(0.0);
    }
    let font = skin.timeline_font.unwrap_or(skin.header);
    let ticks = axis_ticks(diagram, t0, t1);
    let mut px: f64 = 0.0;
    let mut prev: Option<(f64, f32)> = None;
    for t in ticks {
        let text = time::format_tick(t, diagram.time_kind, diagram.date_format.as_deref());
        let label = block(&text, font, family, crate::NO_LINE)?;
        if let Some((pt, pw)) = prev {
            let span = t - pt;
            if span > 1e-6 {
                px = px.max(f64::from((pw + label.width) / 2.0 + 4.0) / span);
            }
        }
        prev = Some((t, label.width));
    }
    Ok(px)
}

/// Lays out a highlight zone's caption so it stays within `room` horizontally:
/// wrapping at spaces onto multiple lines where needed, and truncating with
/// an ellipsis if a single word still exceeds the zone (REQ-166).
fn highlight_caption(
    text: &str,
    room: f32,
    font: Font,
    family: Family,
    line: usize,
) -> Result<Option<Block>, Declined> {
    let whole = block(text, font, family, line)?;
    if whole.width <= room + 0.5 {
        return Ok(Some(whole));
    }
    if room <= 0.0 {
        return Ok(None);
    }
    let mut wrapped: Vec<String> = Vec::new();
    for raw_line in text.split('\n') {
        let mut current = String::new();
        for word in raw_line.split_whitespace() {
            let candidate = if current.is_empty() {
                word.to_owned()
            } else {
                format!("{current} {word}")
            };
            let fits =
                block(&candidate, font, family, line).is_ok_and(|measured| measured.width <= room);
            if fits {
                current = candidate;
            } else {
                if !current.is_empty() {
                    wrapped.push(std::mem::take(&mut current));
                }
                if block(word, font, family, line).is_ok_and(|measured| measured.width <= room) {
                    current = word.to_owned();
                } else {
                    // Single word wider than the highlight zone: trim to fit.
                    let letters: Vec<char> = word.chars().collect();
                    let mut shortened = None;
                    for keep in (1..letters.len()).rev() {
                        let s: String = letters[..keep].iter().collect();
                        let s = format!("{}…", s.trim_end());
                        if block(&s, font, family, line)
                            .is_ok_and(|measured| measured.width <= room)
                        {
                            shortened = Some(s);
                            break;
                        }
                    }
                    if let Some(s) = shortened {
                        wrapped.push(s);
                    }
                }
            }
        }
        if !current.is_empty() {
            wrapped.push(current);
        }
    }
    if wrapped.is_empty() {
        return fitted(text, room, font, family, line);
    }
    let joined = wrapped.join("\n");
    match block(&joined, font, family, line) {
        Ok(b) if b.width <= room + 0.5 => Ok(Some(b)),
        _ => fitted(text, room, font, family, line),
    }
}

fn body_height(row: &Row) -> f32 {
    let level = if row.compact { COMPACT_LEVEL } else { LEVEL };
    match row.kind {
        RowKind::Robust => {
            row.order.len().max(1) as f32 * level + if row.compact { 4.0 } else { 8.0 }
        }
        RowKind::Analog => {
            if row.compact {
                36.0
            } else {
                52.0
            }
        }
        RowKind::Concise | RowKind::Rectangle => {
            let base: f32 = if row.compact { 24.0 } else { 36.0 };
            let max_sim = row
                .states
                .iter()
                .map(|s| match &s.mark.kind {
                    StateKind::Simultaneous(items) => items.len(),
                    _ => 1,
                })
                .max()
                .unwrap_or(1);
            if max_sim > 1 {
                let band = if row.compact { 16.0 } else { 20.0 };
                base.max(max_sim as f32 * band + 8.0)
            } else {
                base
            }
        }
        RowKind::Binary | RowKind::Clock => {
            if row.compact {
                20.0
            } else {
                30.0
            }
        }
    }
}

fn note_height(
    diagram: &Diagram,
    key: &str,
    top: bool,
    skin: &Skin,
    family: Family,
) -> Result<f32, Declined> {
    let mut height: f32 = 0.0;
    for note in &diagram.notes {
        if note.row == key && note.top == top {
            let text = block(&note.text, skin.note, family, note.line)?;
            height = height.max(text.height + 8.0);
        }
    }
    Ok(height)
}

fn axis_of(diagram: &Diagram) -> (f64, f64, f64) {
    let mut times = event_times(diagram);
    times.extend_from_slice(&diagram.visited);
    if times.is_empty() {
        times.push(0.0);
    }
    let t0 = times.iter().copied().fold(f64::INFINITY, f64::min);
    let t_max = times.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = (t_max - t0).max(0.0);
    let one = distinct(&times) <= 1;
    if let Some((across, pixels)) = diagram.scale {
        let px = pixels / across;
        let extra = if one {
            across.max(50.0 / px)
        } else {
            (span * 0.15).max(50.0 / px)
        };
        (t0, t_max + extra, px)
    } else if one {
        (t0, t0 + 100.0, 4.8)
    } else {
        let provisional = 480.0 / span.max(1e-6);
        let extra = (span * 0.15).max(50.0 / provisional);
        let full = span + extra;
        (t0, t0 + full, 480.0 / full)
    }
}

fn distinct(times: &[f64]) -> usize {
    let mut sorted = times.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let mut count = 0;
    let mut last = f64::NAN;
    for time in sorted {
        if count == 0 || (time - last).abs() > 1e-9 {
            count += 1;
            last = time;
        }
    }
    count
}

struct Axis<'a> {
    x: &'a dyn Fn(f64) -> f32,
    left: f32,
    right: f32,
    t0: f64,
    t1: f64,
    name_w: f32,
}

fn at(axis: &Axis<'_>, time: f64) -> f32 {
    (axis.x)(time)
}

fn paint(
    canvas: &mut Canvas,
    diagram: &Diagram,
    skin: &Skin,
    family: Family,
    place: &Place,
) -> Result<(), Declined> {
    let x_of = |time: f64| place.axis_x + ((time - place.t0) * place.px) as f32;
    let axis = Axis {
        x: &x_of,
        left: place.axis_x,
        right: x_of(place.t1),
        t0: place.t0,
        t1: place.t1,
        name_w: place.name_w,
    };
    if let Some(last) = place.lanes.last() {
        let top = place.band_top;
        for highlight in &diagram.highlights {
            let left = x_of(highlight.start.min(highlight.end));
            let width = x_of(highlight.start.max(highlight.end)) - left;
            canvas.plain(|canvas| {
                canvas.rect(
                    Layer::Background,
                    (left, top, width.max(1.0), last.body + last.height - top),
                    0.0,
                    Some(highlight.color.unwrap_or(skin.highlight)),
                    skin.highlight_border,
                );
            });
            if !highlight.caption.is_empty()
                && let Some(caption) = highlight_caption(
                    &highlight.caption,
                    width - 2.0 * NAME_AIR,
                    skin.highlight_font,
                    family,
                    highlight.line,
                )?
            {
                let caption = caption.written_on(highlight.line);
                canvas.text(
                    Layer::Front,
                    &caption,
                    (left + width / 2.0, top + 3.0),
                    Align::Center,
                );
            }
        }
    }
    canvas.whole();
    let mut given = crate::svg::Given::default();
    for (index, row) in diagram.rows.iter().enumerate() {
        let lane = &place.lanes[index];
        let part = given.unique(crate::svg::element(kind_word(row.kind), &row.key));
        canvas.part_at(&part, Some(row.line), |canvas| {
            paint_row(canvas, skin, family, lane, &axis, row)
        })?;
        paint_notes(canvas, (diagram, &part), skin, family, row, lane)?;
    }
    let axis_extra = if !diagram.hide_axis {
        paint_axis(canvas, diagram, skin, family, place, &axis)?
    } else {
        0.0
    };
    let mut loose = 0.0;
    for constraint in &diagram.constraints {
        let y = if let Some(name) = &constraint.row {
            let index = diagram
                .rows
                .iter()
                .position(|row| row.key == *name)
                .unwrap_or(0);
            let lane = &place.lanes[index];
            lane.body + lane.height - lane.constraints + loose_index(diagram, constraint) * 16.0
        } else {
            let y = place.axis_y + 22.0 + axis_extra + loose;
            loose += 18.0;
            y
        };
        paint_constraint(canvas, skin, family, constraint, &axis, y)?;
    }
    for message in &diagram.messages {
        let from = row_center(diagram, place, &message.from);
        let to = row_center(diagram, place, &message.to);
        let name = crate::svg::link_name(
            row_key(diagram, &message.from),
            row_key(diagram, &message.to),
            &message.label,
        );
        canvas.part_at(&given.unique(name), Some(message.line), |canvas| {
            let x0 = x_of(message.time);
            let x1 = x_of(message.to_time);
            arrow(
                canvas,
                skin.strict,
                skin.arrow,
                skin.arrow_head,
                (x0, from),
                (x1, to),
            );
            if !message.label.is_empty() {
                let label = block(&message.label, skin.arrow_font, family, message.line)?
                    .written_on(message.line);
                let mid_x = (x0 + x1) / 2.0;
                let mid_y = (from + to) / 2.0;
                if (x1 - x0).abs() < 4.0 {
                    // Vertical message arrow: place the label beside the shaft so
                    // the arrow never strikes through its words (as in PlantUML),
                    // and nudge clear of any horizontal waveform line it touches.
                    let gap = 5.0;
                    let (lx, align, box_x0, box_x1) = if mid_x + gap + label.width <= axis.right {
                        (
                            mid_x + gap,
                            Align::Left,
                            mid_x + gap,
                            mid_x + gap + label.width,
                        )
                    } else {
                        (
                            mid_x - gap,
                            Align::Right,
                            mid_x - gap - label.width,
                            mid_x - gap,
                        )
                    };
                    let ly = clear_vertical_label_y(
                        diagram,
                        place,
                        &axis,
                        (box_x0, box_x1),
                        mid_y - label.height / 2.0,
                        label.height,
                    );
                    canvas.text(Layer::Front, &label, (lx, ly), align);
                } else {
                    canvas.text(
                        Layer::Front,
                        &label,
                        (mid_x, mid_y - label.height - 1.0),
                        Align::Center,
                    );
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn kind_word(kind: super::RowKind) -> &'static str {
    match kind {
        super::RowKind::Robust => "robust",
        super::RowKind::Concise => "concise",
        super::RowKind::Binary => "binary",
        super::RowKind::Clock => "clock",
        super::RowKind::Analog => "analog",
        super::RowKind::Rectangle => "rectangle",
    }
}

fn loose_index(diagram: &Diagram, constraint: &Constraint) -> f32 {
    diagram
        .constraints
        .iter()
        .filter(|other| other.row == constraint.row)
        .position(|other| std::ptr::eq(other, constraint))
        .unwrap_or(0) as f32
}

fn row_key<'a>(diagram: &'a Diagram, name: &'a str) -> &'a str {
    super::row_of(&diagram.rows, name).map_or(name, |at| diagram.rows[at].key.as_str())
}

fn row_center(diagram: &Diagram, place: &Place, name: &str) -> f32 {
    let index = super::row_of(&diagram.rows, name).unwrap_or(0);
    let lane = &place.lanes[index];
    lane.body + (lane.height - lane.constraints) / 2.0
}

fn robust_level_y(row: &Row, lane: &Lane, name: &str) -> f32 {
    let level = if row.compact { COMPACT_LEVEL } else { LEVEL };
    let pad = if row.compact { 2.0 } else { 4.0 };
    let count = row.order.len();
    let index = row.order.iter().position(|got| got == name).unwrap_or(0);
    let slot = if row.explicit_order {
        index
    } else {
        count.saturating_sub(1).saturating_sub(index)
    };
    lane.body + pad + (slot as f32 + 0.5) * level
}

/// Nudges a vertical message arrow's label vertically when its default midpoint
/// would sit on top of a horizontal waveform line spanning `[box_x0, box_x1]`.
fn clear_vertical_label_y(
    diagram: &Diagram,
    place: &Place,
    axis: &Axis<'_>,
    (box_x0, box_x1): (f32, f32),
    wanted_y: f32,
    height: f32,
) -> f32 {
    let mut lines = Vec::new();
    for (row, lane) in diagram.rows.iter().zip(&place.lanes) {
        if row.kind == RowKind::Robust {
            let mut push_mark = |mark: &Mark, sx: f32, ex: f32| {
                if ex < box_x0 || sx > box_x1 {
                    return;
                }
                match &mark.kind {
                    StateKind::Normal => lines.push(robust_level_y(row, lane, &mark.name)),
                    StateKind::Simultaneous(items) => {
                        for item in items {
                            lines.push(robust_level_y(row, lane, item));
                        }
                    }
                    _ => {}
                }
            };
            if let Some(init) = row
                .initial
                .as_ref()
                .filter(|m| !matches!(m.kind, StateKind::Hidden))
            {
                let sx = axis.left - INITIAL_STUB;
                let ex = row.states.first().map_or(axis.right, |s| at(axis, s.time));
                push_mark(init, sx, ex);
            }
            for (i, state) in row.states.iter().enumerate() {
                let sx = at(axis, state.time);
                let ex = row
                    .states
                    .get(i + 1)
                    .map_or(axis.right, |next| at(axis, next.time));
                push_mark(&state.mark, sx, ex);
            }
        } else if row.kind == RowKind::Binary {
            let pad = if row.compact { 3.0 } else { 4.0 };
            let top = lane.body + pad;
            let bottom = lane.body + body_only(lane) - (pad + 2.0);
            let is_high =
                |m: &Mark| matches!(m.name.to_ascii_lowercase().as_str(), "high" | "1" | "true");
            if let Some(init) = row
                .initial
                .as_ref()
                .filter(|m| matches!(m.kind, StateKind::Normal))
            {
                let sx = at(axis, axis.t0);
                let ex = row.states.first().map_or(axis.right, |s| at(axis, s.time));
                if ex >= box_x0 && sx <= box_x1 {
                    lines.push(if is_high(init) { top } else { bottom });
                }
            }
            for (i, state) in row.states.iter().enumerate() {
                if !matches!(state.mark.kind, StateKind::Normal) {
                    continue;
                }
                let sx = at(axis, state.time);
                let ex = row
                    .states
                    .get(i + 1)
                    .map_or(axis.right, |next| at(axis, next.time));
                if ex >= box_x0 && sx <= box_x1 {
                    lines.push(if is_high(&state.mark) { top } else { bottom });
                }
            }
        }
    }
    let hits = |y: f32| {
        lines
            .iter()
            .any(|&hy| hy >= y - 1.5 && hy <= y + height + 1.5)
    };
    if !hits(wanted_y) {
        return wanted_y;
    }
    let mut best = None;
    for &hy in &lines {
        for cand in [hy - height - 2.5, hy + 2.5] {
            if !hits(cand) {
                let dist = (cand - wanted_y).abs();
                if best.is_none_or(|(_, best_d)| dist < best_d) {
                    best = Some((cand, dist));
                }
            }
        }
    }
    best.map_or(wanted_y, |(y, _)| y)
}

fn paint_row(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    lane: &Lane,
    axis: &Axis<'_>,
    row: &Row,
) -> Result<(), Declined> {
    let body = lane.height - lane.constraints;
    let label = block(&row.label, skin.label, family, row.line)?;
    canvas.text(
        Layer::Front,
        &label,
        (0.0, lane.body + (body - label.height) / 2.0),
        Align::Left,
    );
    let ks = skin.row_style(row.kind);
    let state_font = ks.apply_font(skin.state);
    if !matches!(row.kind, RowKind::Robust | RowKind::Binary)
        && let Some(mark) = &row.initial
        && !matches!(mark.kind, StateKind::Hidden)
    {
        let x = axis.name_w + NAME_GAP;
        match &mark.kind {
            StateKind::HighZ => {
                let mid = lane.body + body / 2.0;
                canvas.line(
                    Layer::Frames,
                    (x - 4.0, mid),
                    (axis.left - 4.0, mid),
                    Stroke::new(ks.border.unwrap_or(skin.box_border), 1.5),
                );
            }
            StateKind::Unknown => {
                let border = Stroke {
                    color: ks.border.unwrap_or(skin.box_border),
                    width: ks.width.unwrap_or(1.0),
                    dash: ks.dash,
                };
                let fill = mark.color.or(row.fill).or(ks.fill).unwrap_or(skin.box_fill);
                if row.kind == RowKind::Concise {
                    let pad = if row.compact { 2.0 } else { 4.0 };
                    let y = lane.body + pad;
                    let h = (body - 2.0 * pad).max(1.0);
                    let start = x - 4.0;
                    let end = row
                        .states
                        .first()
                        .map_or(axis.left, |s| at(axis, s.time).max(axis.left));
                    let w = (end - start).max(16.0);
                    let tips =
                        paint_concise_hex(canvas, (start, y, w, h), true, false, fill, border);
                    paint_hatch_hex(
                        canvas,
                        (start, y, w, h),
                        tips,
                        Stroke::new(border.color, 1.0),
                    );
                } else {
                    let w = (axis.left - x).max(16.0);
                    let h = (state_font.size + 6.0).min(body - 2.0);
                    let y = lane.body + (body - h) / 2.0;
                    canvas.rect(
                        Layer::Frames,
                        (x - 4.0, y, w, h),
                        3.0,
                        Some(fill),
                        Some(border),
                    );
                    paint_hatch(canvas, (x - 4.0, y, w, h), border);
                }
            }
            _ => {
                // `mark.color` tints the box fill, not the label ink (REQ-236).
                let fill = mark.color.or(row.fill).or(ks.fill).unwrap_or(skin.box_fill);
                let font = bar_font(state_font, fill, skin);
                let text = block(&mark.name, font, family, mark.line)?;
                let border = Stroke {
                    color: ks.border.unwrap_or(skin.box_border),
                    width: ks.width.unwrap_or(1.0),
                    dash: ks.dash,
                };
                if row.kind == RowKind::Concise {
                    let pad = if row.compact { 2.0 } else { 4.0 };
                    let y = lane.body + pad;
                    let h = (body - 2.0 * pad).max(1.0);
                    let start = x - 4.0;
                    let end = row
                        .states
                        .first()
                        .map_or(axis.left, |s| at(axis, s.time).max(axis.left));
                    let w = (end - start).max(text.width + 16.0);
                    let (_, rt) =
                        paint_concise_hex(canvas, (start, y, w, h), true, false, fill, border);
                    let ty = y + (h - text.height) / 2.0;
                    canvas.text(
                        Layer::Front,
                        &text,
                        (start + (w - rt) / 2.0, ty),
                        Align::Center,
                    );
                } else {
                    let y = lane.body + (body - text.height) / 2.0;
                    canvas.rect(
                        Layer::Frames,
                        (x - 4.0, y - 3.0, text.width + 8.0, text.height + 6.0),
                        3.0,
                        Some(fill),
                        Some(border),
                    );
                    canvas.text(Layer::Front, &text, (x, y), Align::Left);
                }
            }
        }
    }
    match row.kind {
        RowKind::Robust => paint_robust(canvas, skin, family, row, lane, axis)?,
        RowKind::Concise | RowKind::Rectangle => {
            paint_boxes(canvas, skin, family, row, lane, axis)?;
        }
        RowKind::Binary => paint_binary(canvas, skin, family, row, lane, axis)?,
        RowKind::Clock => paint_clock(canvas, skin, row, lane, axis),
        RowKind::Analog => paint_analog(canvas, skin, family, row, lane, axis)?,
    }
    Ok(())
}

fn row_stroke(skin: &Skin, row: &Row) -> Stroke {
    let ks = skin.row_style(row.kind);
    let color = row.fill.or(ks.border).unwrap_or(skin.line);
    let width = ks.width.unwrap_or(skin.line_width);
    Stroke {
        color,
        width,
        dash: ks.dash,
    }
}

fn paint_robust(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    row: &Row,
    lane: &Lane,
    axis: &Axis<'_>,
) -> Result<(), Declined> {
    let stroke = row_stroke(skin, row);
    let ks = skin.row_style(row.kind);
    let state_font = ks.apply_font(skin.state);
    let level = if row.compact { COMPACT_LEVEL } else { LEVEL };
    let pad = if row.compact { 2.0 } else { 4.0 };
    let y_of = |name: &str| robust_level_y(row, lane, name);
    let initial = row
        .initial
        .as_ref()
        .filter(|mark| !matches!(mark.kind, StateKind::Hidden));
    let stub = if initial.is_some() { INITIAL_STUB } else { 0.0 };
    let axis_edge = axis.left - stub;

    // Place each robust state name on the left Y-axis, centered vertically on
    // its level, matching PlantUML so the step line never strikes through it
    // (REQ-054).
    let tick_stroke = Stroke::new(skin.timeline_color.unwrap_or(skin.header.color), 1.0);
    for name in &row.order {
        let ty = y_of(name);
        canvas.line(
            Layer::Lifelines,
            (axis_edge - 4.0, ty),
            (axis_edge, ty),
            tick_stroke,
        );
        let lbl = block(name, state_font, family, row.line)?;
        canvas.text(
            Layer::Front,
            &lbl,
            (axis_edge - 6.0, ty - lbl.height / 2.0),
            Align::Right,
        );
    }

    let top_y = lane.body + pad + 0.3 * level;
    let bottom_y = (lane.body + body_only(lane) - pad - 0.3 * level).max(top_y + 8.0);
    let mid_y = (top_y + bottom_y) / 2.0;
    let ys_of = |kind: &StateKind, name: &str| -> Vec<f32> {
        match kind {
            StateKind::Normal => vec![y_of(name)],
            StateKind::Simultaneous(items) => items.iter().map(|s| y_of(s)).collect(),
            StateKind::HighZ => vec![mid_y],
            StateKind::Unknown => vec![top_y, bottom_y],
            StateKind::Hidden => Vec::new(),
        }
    };

    if row.states.is_empty() {
        if let Some(init) = initial {
            let ys = ys_of(&init.kind, &init.name);
            for &y in &ys {
                canvas.line(Layer::Lifelines, (axis_edge, y), (axis.right, y), stroke);
            }
            paint_robust_hatch(
                canvas, &init.kind, &ys, axis_edge, axis.right, top_y, bottom_y, stroke,
            );
        } else {
            let y = lane.body + body_only(lane) / 2.0;
            canvas.line(
                Layer::Lifelines,
                (at(axis, axis.t0), y),
                (axis.right, y),
                stroke,
            );
        }
        return Ok(());
    }

    let all_normal = initial.is_none_or(|m| matches!(m.kind, StateKind::Normal))
        && row
            .states
            .iter()
            .all(|s| matches!(s.mark.kind, StateKind::Normal));
    if all_normal {
        let mut points = Vec::new();
        if let Some(init) = initial {
            points.push((axis_edge, y_of(&init.name)));
        }
        for state in &row.states {
            let x = at(axis, state.time);
            let y = y_of(&state.mark.name);
            if let Some(&(_, previous)) = points.last() {
                points.push((x, previous));
                points.push((x, y));
            } else {
                points.push((x, y));
            }
        }
        let last_y = points.last().map(|point| point.1).unwrap_or(lane.body);
        points.push((axis.right, last_y));
        canvas.polyline(Layer::Lifelines, &points, stroke);
    } else {
        let mut prev_ys: Vec<f32> = Vec::new();
        if let Some(init) = initial {
            let first_x = at(axis, row.states[0].time);
            let ys = ys_of(&init.kind, &init.name);
            for &y in &ys {
                canvas.line(Layer::Lifelines, (axis_edge, y), (first_x, y), stroke);
            }
            paint_robust_hatch(
                canvas, &init.kind, &ys, axis_edge, first_x, top_y, bottom_y, stroke,
            );
            prev_ys = ys;
        }
        for (index, state) in row.states.iter().enumerate() {
            let start = at(axis, state.time);
            let end = row
                .states
                .get(index + 1)
                .map(|next| at(axis, next.time))
                .unwrap_or(axis.right);
            let curr_ys = ys_of(&state.mark.kind, &state.mark.name);
            if !prev_ys.is_empty() && !curr_ys.is_empty() && prev_ys != curr_ys {
                let low = prev_ys
                    .iter()
                    .chain(&curr_ys)
                    .copied()
                    .fold(f32::INFINITY, f32::min);
                let high = prev_ys
                    .iter()
                    .chain(&curr_ys)
                    .copied()
                    .fold(f32::NEG_INFINITY, f32::max);
                if (high - low).abs() > 0.5 {
                    canvas.line(Layer::Lifelines, (start, low), (start, high), stroke);
                }
            }
            for &y in &curr_ys {
                canvas.line(Layer::Lifelines, (start, y), (end, y), stroke);
            }
            paint_robust_hatch(
                canvas,
                &state.mark.kind,
                &curr_ys,
                start,
                end,
                top_y,
                bottom_y,
                stroke,
            );
            prev_ys = curr_ys;
        }
    }

    let note_font = Font::new((state_font.size - 2.0).max(8.0), state_font.color).italic();
    for (index, state) in row.states.iter().enumerate() {
        let Some(note) = &state.mark.note else {
            continue;
        };
        let end = row
            .states
            .get(index + 1)
            .map(|next| at(axis, next.time))
            .unwrap_or(axis.right);
        let start = at(axis, state.time);
        let mid_x = (start + end) / 2.0;
        let note_block =
            block(note, note_font, family, state.mark.line)?.written_on(state.mark.line);
        let top_level = match &state.mark.kind {
            StateKind::Normal => Some(y_of(&state.mark.name)),
            StateKind::Simultaneous(items) => items.iter().map(|s| y_of(s)).reduce(f32::min),
            _ => None,
        };
        // Place the state comment beside the vertical transition line, not on
        // top of it (REQ-201): left-aligned just right of `start` like Java
        // PlantUML when it fits or clears the right edge, right-aligned before
        // `end` if a wall rises only on the right, or below the step in a
        // narrow trough bounded by vertical walls on both sides.
        let (note_x, note_y, align) = if let Some(level_y) = top_level {
            let prev_ys = if index > 0 {
                let prev = &row.states[index - 1].mark;
                ys_of(&prev.kind, &prev.name)
            } else if let Some(initial) = &row.initial {
                ys_of(&initial.kind, &initial.name)
            } else {
                Vec::new()
            };
            let next_ys = row
                .states
                .get(index + 1)
                .map(|next| ys_of(&next.mark.kind, &next.mark.name))
                .unwrap_or_default();
            let wall_left = prev_ys.iter().any(|&py| py < level_y - 0.5);
            let wall_right = next_ys.iter().any(|&ny| ny < level_y - 0.5);
            let above_y = level_y - note_block.height - 2.0;
            let span = end - start;
            let pad = 4.0;
            if note_block.width + pad * 2.0 <= span || !wall_right {
                (start + pad, above_y, Align::Left)
            } else if !wall_left && end - pad - note_block.width >= axis.left + 2.0 {
                (end - pad, above_y, Align::Right)
            } else {
                (mid_x, level_y + 2.0, Align::Center)
            }
        } else {
            (mid_x, lane.body + 2.0, Align::Center)
        };
        canvas.text(Layer::Front, &note_block, (note_x, note_y), align);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn paint_robust_hatch(
    canvas: &mut Canvas,
    kind: &StateKind,
    ys: &[f32],
    start: f32,
    end: f32,
    top_y: f32,
    bottom_y: f32,
    stroke: Stroke,
) {
    if matches!(kind, StateKind::Unknown) {
        paint_hatch(
            canvas,
            (start, top_y, (end - start).max(1.0), bottom_y - top_y),
            Stroke::new(stroke.color, 1.0),
        );
    } else if matches!(kind, StateKind::Simultaneous(_)) && ys.len() >= 2 {
        let low = ys.iter().copied().fold(f32::INFINITY, f32::min);
        let high = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        if high - low > 2.0 {
            paint_hatch(
                canvas,
                (start, low, (end - start).max(1.0), high - low),
                Stroke::new(stroke.color, 0.75),
            );
        }
    }
}

fn paint_boxes(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    row: &Row,
    lane: &Lane,
    axis: &Axis<'_>,
) -> Result<(), Declined> {
    let ks = skin.row_style(row.kind);
    let state_font = ks.apply_font(skin.state);
    let is_hex = row.kind == RowKind::Concise;
    let radius = ks.round.unwrap_or(skin.round);
    let default_fill = ks.fill.unwrap_or(skin.box_fill);
    let border_stroke = Stroke {
        color: ks.border.unwrap_or(skin.box_border),
        width: ks.width.unwrap_or(1.0),
        dash: ks.dash,
    };
    let pad = if row.compact { 2.0 } else { 4.0 };
    let y = lane.body + pad;
    let height = (body_only(lane) - 2.0 * pad).max(1.0);
    for (index, state) in row.states.iter().enumerate() {
        let start = at(axis, state.time);
        let is_last = index + 1 == row.states.len();
        let end = row
            .states
            .get(index + 1)
            .map(|next| at(axis, next.time))
            .unwrap_or(axis.right);
        let w = (end - start).max(1.0);
        let fill = state.mark.color.or(row.fill).unwrap_or(default_fill);
        match &state.mark.kind {
            StateKind::Hidden => {
                if state.mark.note.is_some() {
                    paint_mark(
                        canvas,
                        state_font,
                        family,
                        &state.mark,
                        (start + end) / 2.0,
                        y + (height - state_font.size) / 2.0,
                        Name::None,
                    )?;
                }
            }
            StateKind::HighZ => {
                let mid_y = y + height / 2.0;
                canvas.line(
                    Layer::Frames,
                    (start, mid_y),
                    (end, mid_y),
                    Stroke::new(border_stroke.color, 1.5),
                );
                if state.mark.note.is_some() {
                    paint_mark(
                        canvas,
                        state_font,
                        family,
                        &state.mark,
                        (start + end) / 2.0,
                        mid_y - state_font.size - 1.0,
                        Name::None,
                    )?;
                }
            }
            StateKind::Unknown => {
                let (lt, rt) = if is_hex {
                    let tips = paint_concise_hex(
                        canvas,
                        (start, y, w, height),
                        false,
                        is_last,
                        fill,
                        border_stroke,
                    );
                    paint_hatch_hex(
                        canvas,
                        (start, y, w, height),
                        tips,
                        Stroke::new(border_stroke.color, 1.0),
                    );
                    tips
                } else {
                    canvas.rect(
                        Layer::Frames,
                        (start, y, w, height),
                        radius,
                        Some(fill),
                        Some(border_stroke),
                    );
                    paint_hatch(
                        canvas,
                        (start, y, w, height),
                        Stroke::new(border_stroke.color, 1.0),
                    );
                    (0.0, 0.0)
                };
                if state.mark.note.is_some() {
                    let font = bar_font(state_font, fill, skin);
                    let cx = start + lt + (w - lt - rt) / 2.0;
                    paint_mark(
                        canvas,
                        font,
                        family,
                        &state.mark,
                        cx,
                        y + (height - font.size) / 2.0,
                        Name::None,
                    )?;
                }
            }
            StateKind::Simultaneous(items) => {
                let n = items.len().max(1) as f32;
                let band_h = height / n;
                // Keep state text ink distinct from the bar fill (REQ-236).
                let font = bar_font(state_font, fill, skin);
                for (i, item) in items.iter().enumerate() {
                    let by = y + i as f32 * band_h;
                    let bh = band_h.max(1.0);
                    let (lt, rt) = if is_hex {
                        paint_concise_hex(
                            canvas,
                            (start, by, w, bh),
                            false,
                            is_last,
                            fill,
                            border_stroke,
                        )
                    } else {
                        canvas.rect(
                            Layer::Frames,
                            (start, by, w, bh),
                            radius.min(band_h / 3.0),
                            Some(fill),
                            Some(border_stroke),
                        );
                        (0.0, 0.0)
                    };
                    let wall_lt = lt * (font.size / bh).min(1.0);
                    let wall_rt = rt * (font.size / bh).min(1.0);
                    let room = (end - start) - wall_lt - wall_rt - 2.0 * NAME_AIR;
                    if let Some(lbl) = fitted(item, room, font, family, state.mark.line)? {
                        let cx = start + wall_lt + (w - wall_lt - wall_rt) / 2.0;
                        canvas.text(
                            Layer::Front,
                            &lbl,
                            (cx, by + (band_h - lbl.height) / 2.0),
                            Align::Center,
                        );
                    }
                }
            }
            StateKind::Normal => {
                let (lt, rt) = if is_hex {
                    paint_concise_hex(
                        canvas,
                        (start, y, w, height),
                        false,
                        is_last,
                        fill,
                        border_stroke,
                    )
                } else {
                    canvas.rect(
                        Layer::Frames,
                        (start, y, w, height),
                        radius,
                        Some(fill),
                        Some(border_stroke),
                    );
                    (0.0, 0.0)
                };
                let font = bar_font(state_font, fill, skin);
                let wall_lt = lt * (font.size / height).min(1.0);
                let wall_rt = rt * (font.size / height).min(1.0);
                let cx = start + wall_lt + (w - wall_lt - wall_rt) / 2.0;
                let room = (end - start) - wall_lt - wall_rt - 2.0 * NAME_AIR;
                paint_mark(
                    canvas,
                    font,
                    family,
                    &state.mark,
                    cx,
                    y + (height - font.size) / 2.0,
                    Name::Within(room),
                )?;
            }
        }
    }
    Ok(())
}

/// Label ink for a colored timing bar: keeps `state_font` on dark pages
/// (where `legible::repair` adapts fills and ink together), and on light
/// pages switches to high-contrast white/black when a dark `#Color` fill
/// would make dark ink unreadable (REQ-236).
fn bar_font(state_font: Font, fill: Color, skin: &Skin) -> Font {
    if skin.background.is_some_and(Color::is_dark) || state_font.color.contrast(fill) >= 4.5 {
        return state_font;
    }
    let mut font = state_font;
    font.color = if Color::WHITE.contrast(fill) >= Color::BLACK.contrast(fill) {
        Color::WHITE
    } else {
        Color::BLACK
    };
    font
}

fn paint_binary(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    row: &Row,
    lane: &Lane,
    axis: &Axis<'_>,
) -> Result<(), Declined> {
    let pad = if row.compact { 3.0 } else { 4.0 };
    let top = lane.body + pad;
    let bottom = lane.body + body_only(lane) - (pad + 2.0);
    let stroke = row_stroke(skin, row);
    let state_font = skin.row_style(row.kind).apply_font(skin.state);
    let high = |mark: &Mark| {
        matches!(
            mark.name.to_ascii_lowercase().as_str(),
            "high" | "1" | "true"
        )
    };
    let initial = row
        .initial
        .as_ref()
        .filter(|mark| !matches!(mark.kind, StateKind::Hidden));
    let start_x = at(axis, axis.t0);
    let mid_y = (top + bottom) / 2.0;
    let ys_of = |mark: &Mark| -> Vec<f32> {
        match &mark.kind {
            StateKind::Normal => vec![if high(mark) { top } else { bottom }],
            StateKind::HighZ => vec![mid_y],
            StateKind::Unknown | StateKind::Simultaneous(_) => vec![top, bottom],
            StateKind::Hidden => Vec::new(),
        }
    };
    if row.states.is_empty() {
        if let Some(init) = initial {
            let ys = ys_of(init);
            for &y in &ys {
                canvas.line(Layer::Lifelines, (start_x, y), (axis.right, y), stroke);
            }
            if matches!(init.kind, StateKind::Unknown | StateKind::Simultaneous(_)) {
                paint_hatch(
                    canvas,
                    (
                        start_x,
                        top,
                        (axis.right - start_x).max(1.0),
                        (bottom - top).max(1.0),
                    ),
                    Stroke::new(stroke.color, 1.0),
                );
            }
        } else {
            canvas.line(
                Layer::Lifelines,
                (start_x, bottom),
                (axis.right, bottom),
                stroke,
            );
        }
        return Ok(());
    }
    let all_normal = initial.is_none_or(|m| matches!(m.kind, StateKind::Normal))
        && row
            .states
            .iter()
            .all(|s| matches!(s.mark.kind, StateKind::Normal));
    if all_normal {
        let mut points = Vec::new();
        if let Some(init) = initial {
            points.push((start_x, if high(init) { top } else { bottom }));
        }
        for state in &row.states {
            let x = at(axis, state.time);
            let y = if high(&state.mark) { top } else { bottom };
            if let Some(&(_, previous)) = points.last() {
                points.push((x, previous));
                points.push((x, y));
            } else {
                points.push((x, y));
            }
        }
        let last_y = points.last().map(|point| point.1).unwrap_or(bottom);
        points.push((axis.right, last_y));
        canvas.polyline(Layer::Lifelines, &points, stroke);
    } else {
        let mut prev_ys: Vec<f32> = Vec::new();
        if let Some(init) = initial {
            let first_x = at(axis, row.states[0].time);
            let ys = ys_of(init);
            if first_x > start_x {
                for &y in &ys {
                    canvas.line(Layer::Lifelines, (start_x, y), (first_x, y), stroke);
                }
                if matches!(init.kind, StateKind::Unknown | StateKind::Simultaneous(_)) {
                    paint_hatch(
                        canvas,
                        (
                            start_x,
                            top,
                            (first_x - start_x).max(1.0),
                            (bottom - top).max(1.0),
                        ),
                        Stroke::new(stroke.color, 1.0),
                    );
                }
            }
            prev_ys = ys;
        }
        for (index, state) in row.states.iter().enumerate() {
            let start = at(axis, state.time);
            let end = row
                .states
                .get(index + 1)
                .map(|next| at(axis, next.time))
                .unwrap_or(axis.right);
            let curr_ys = ys_of(&state.mark);
            if !prev_ys.is_empty() && !curr_ys.is_empty() && prev_ys != curr_ys {
                let low = prev_ys
                    .iter()
                    .chain(&curr_ys)
                    .copied()
                    .fold(f32::INFINITY, f32::min);
                let high_y = prev_ys
                    .iter()
                    .chain(&curr_ys)
                    .copied()
                    .fold(f32::NEG_INFINITY, f32::max);
                if (high_y - low).abs() > 0.5 {
                    canvas.line(Layer::Lifelines, (start, low), (start, high_y), stroke);
                }
            }
            for &y in &curr_ys {
                canvas.line(Layer::Lifelines, (start, y), (end, y), stroke);
            }
            if matches!(
                state.mark.kind,
                StateKind::Unknown | StateKind::Simultaneous(_)
            ) {
                paint_hatch(
                    canvas,
                    (start, top, (end - start).max(1.0), (bottom - top).max(1.0)),
                    Stroke::new(stroke.color, 1.0),
                );
            }
            prev_ys = curr_ys;
        }
    }
    let mid = lane.body + (body_only(lane) - state_font.size) / 2.0;
    for (index, state) in row.states.iter().enumerate() {
        if state.mark.note.is_none() {
            continue;
        }
        let start = at(axis, state.time);
        let end = row
            .states
            .get(index + 1)
            .map(|next| at(axis, next.time))
            .unwrap_or(axis.right);
        paint_mark(
            canvas,
            state_font,
            family,
            &state.mark,
            (start + end) / 2.0,
            mid,
            Name::None,
        )?;
    }
    Ok(())
}

fn paint_clock(canvas: &mut Canvas, skin: &Skin, row: &Row, lane: &Lane, axis: &Axis<'_>) {
    let Some(clock) = row.clock else {
        return;
    };
    let pad = if row.compact { 3.0 } else { 4.0 };
    let top = lane.body + pad;
    let bottom = lane.body + body_only(lane) - (pad + 2.0);
    let edges = clock_edges(axis.t0, axis.t1, clock.period, clock.pulse, clock.offset);
    let mut points: Vec<(f32, f32)> = Vec::new();
    for pair in edges.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        let y = if clock_high((start + end) / 2.0, clock) {
            top
        } else {
            bottom
        };
        if let Some((_, previous)) = points.last().copied() {
            if (previous - y).abs() > 0.1 {
                points.push((at(axis, start), previous));
                points.push((at(axis, start), y));
            }
        } else {
            points.push((at(axis, start), y));
        }
        points.push((at(axis, end), y));
    }
    if points.len() >= 2 {
        canvas.polyline(Layer::Lifelines, &points, row_stroke(skin, row));
    }
}

fn analog_bounds(row: &Row) -> (f64, f64) {
    let values: Vec<f64> = row
        .states
        .iter()
        .filter_map(|state| state.mark.name.parse().ok())
        .collect();
    let (low, high) = row.analog.unwrap_or_else(|| {
        let max = values.iter().copied().fold(0.0, f64::max);
        (0.0, max.max(1.0))
    });
    (low.min(high), low.max(high))
}

fn analog_tick_values(low: f64, high: f64, mult: f64) -> Vec<f64> {
    if mult <= 0.0 || !mult.is_finite() || high < low {
        return Vec::new();
    }
    let k0 = (low / mult - 1e-9).ceil() as i64;
    let k1 = (high / mult + 1e-9).floor() as i64;
    if k1 < k0 || k1.saturating_sub(k0) > 100 {
        return Vec::new();
    }
    (k0..=k1).map(|k| k as f64 * mult).collect()
}

fn paint_analog(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    row: &Row,
    lane: &Lane,
    axis: &Axis<'_>,
) -> Result<(), Declined> {
    let top = lane.body + 4.0;
    let bottom = lane.body + body_only(lane) - 6.0;
    let (low, high) = analog_bounds(row);
    let span = if (high - low).abs() < 1e-9 {
        1.0
    } else {
        high - low
    };
    let y_of = |value: f64| {
        let unit = ((value - low) / span).clamp(0.0, 1.0);
        bottom - (unit as f32) * (bottom - top)
    };
    if let Some(mult) = row.ticks {
        let grid =
            Stroke::new(skin.grid_color.unwrap_or(Color::hex(0xCCCCCC)), 0.75).dashed(3.0, 3.0);
        let tick_stroke = Stroke::new(skin.header.color, 1.0);
        for val in analog_tick_values(low, high, mult) {
            let ty = y_of(val);
            canvas.line(Layer::Background, (axis.left, ty), (axis.right, ty), grid);
            canvas.line(
                Layer::Lifelines,
                (axis.left - 4.0, ty),
                (axis.left, ty),
                tick_stroke,
            );
            let lbl = block(
                &time::format_number(val),
                skin.header,
                family,
                crate::NO_LINE,
            )?;
            canvas.text(
                Layer::Front,
                &lbl,
                (axis.left - 6.0, ty - lbl.height / 2.0),
                Align::Right,
            );
        }
    }
    let stroke = row_stroke(skin, row);
    let state_font = skin.row_style(row.kind).apply_font(skin.state);
    if row.states.is_empty() {
        canvas.line(
            Layer::Lifelines,
            (at(axis, axis.t0), bottom),
            (axis.right, bottom),
            stroke,
        );
        return Ok(());
    }
    let mut points = Vec::new();
    for state in &row.states {
        let value = state.mark.name.parse().unwrap_or(low);
        points.push((at(axis, state.time), y_of(value)));
    }
    if let Some((_, y)) = points.last().copied() {
        points.push((axis.right, y));
    }
    canvas.polyline(Layer::Lifelines, &points, stroke);
    for state in &row.states {
        if !matches!(state.mark.kind, StateKind::Normal) {
            continue;
        }
        let value = state.mark.name.parse().unwrap_or(low);
        paint_mark(
            canvas,
            colored(state_font, state.mark.color),
            family,
            &state.mark,
            at(axis, state.time) + 4.0,
            y_of(value) - state_font.size - 1.0,
            Name::Whole,
        )?;
    }
    Ok(())
}

/// Diagonal hatch strokes inside `(x, y, w, h)` for unknown (`{?}`) or
/// superimposed waveforms.
fn paint_hatch(canvas: &mut Canvas, (x, y, w, h): (f32, f32, f32, f32), stroke: Stroke) {
    paint_hatch_hex(canvas, (x, y, w, h), (0.0, 0.0), stroke);
}

/// Horizontal bevel insets `(left, right)` for a PlantUML `concise` hexagon.
fn hex_tip(height: f32, width: f32, open_left: bool, open_right: bool) -> (f32, f32) {
    let base = (height / 2.0).min(10.0);
    match (open_left, open_right) {
        (true, true) => (0.0, 0.0),
        (true, false) => (0.0, base.min(width)),
        (false, true) => (base.min(width), 0.0),
        (false, false) => {
            let t = base.min(width / 2.0);
            (t, t)
        }
    }
}

/// Draws a PlantUML `concise` hexagon segment (closed on both ends, open on
/// the left for an initial state, or open on the right for the trailing state),
/// returning its horizontal bevel insets `(left, right)`.
fn paint_concise_hex(
    canvas: &mut Canvas,
    (x, y, w, h): (f32, f32, f32, f32),
    open_left: bool,
    open_right: bool,
    fill: Color,
    border: Stroke,
) -> (f32, f32) {
    let (lt, rt) = hex_tip(h, w, open_left, open_right);
    let mid_y = y + h / 2.0;
    let right = x + w;
    let bottom = y + h;
    match (open_left, open_right) {
        (false, false) => {
            let pts = [
                (x + lt, y),
                (right - rt, y),
                (right, mid_y),
                (right - rt, bottom),
                (x + lt, bottom),
                (x, mid_y),
            ];
            canvas.polygon(Layer::Frames, &pts, Some(fill), Some(border));
        }
        (false, true) => {
            let fill_pts = [
                (x + lt, y),
                (right, y),
                (right, bottom),
                (x + lt, bottom),
                (x, mid_y),
            ];
            canvas.polygon(Layer::Frames, &fill_pts, Some(fill), None);
            let stroke_pts = [
                (right, y),
                (x + lt, y),
                (x, mid_y),
                (x + lt, bottom),
                (right, bottom),
            ];
            canvas.polyline(Layer::Frames, &stroke_pts, border);
        }
        (true, false) => {
            let fill_pts = [
                (x, y),
                (right - rt, y),
                (right, mid_y),
                (right - rt, bottom),
                (x, bottom),
            ];
            canvas.polygon(Layer::Frames, &fill_pts, Some(fill), None);
            let stroke_pts = [
                (x, y),
                (right - rt, y),
                (right, mid_y),
                (right - rt, bottom),
                (x, bottom),
            ];
            canvas.polyline(Layer::Frames, &stroke_pts, border);
        }
        (true, true) => {
            canvas.rect(Layer::Frames, (x, y, w, h), 0.0, Some(fill), None);
            canvas.line(Layer::Frames, (x, y), (right, y), border);
            canvas.line(Layer::Frames, (x, bottom), (right, bottom), border);
        }
    }
    (lt, rt)
}

/// Diagonal hatch strokes clipped to the hexagon `(x, y, w, h)` with bevel
/// insets `(lt, rt)`.
fn paint_hatch_hex(
    canvas: &mut Canvas,
    (x, y, w, h): (f32, f32, f32, f32),
    (lt, rt): (f32, f32),
    stroke: Stroke,
) {
    if w <= 1.0 || h <= 1.0 {
        return;
    }
    let half = h / 2.0;
    let clip = |lo: &mut f32, hi: &mut f32, coef: f32, rhs: f32| {
        if coef > 1e-6 {
            *lo = lo.max(rhs / coef);
        } else if coef < -1e-6 {
            *hi = hi.min(rhs / coef);
        } else if rhs > 0.0 {
            *lo = 1.0;
            *hi = 0.0;
        }
    };
    let step = 8.0;
    let mut d = step;
    while d < w + h - 0.5 {
        let mut v_lo = (d - w).max(0.0);
        let mut v_hi = d.min(h);
        if lt > 0.0 {
            clip(&mut v_lo, &mut v_hi, lt - half, half * (lt - d));
            clip(&mut v_lo, &mut v_hi, -(half + lt), -half * (d + lt));
        }
        if rt > 0.0 {
            clip(&mut v_lo, &mut v_hi, half + rt, half * (d - w + rt));
            clip(&mut v_lo, &mut v_hi, half - rt, half * (d - w - rt));
        }
        if v_hi > v_lo + 0.5 {
            canvas.line(
                Layer::Frames,
                (x + d - v_hi, y + v_hi),
                (x + d - v_lo, y + v_lo),
                stroke,
            );
        }
        d += step;
    }
}

#[derive(Clone, Copy)]
enum Name {
    Whole,
    Within(f32),
    None,
}

fn paint_mark(
    canvas: &mut Canvas,
    base_font: Font,
    family: Family,
    mark: &Mark,
    x: f32,
    y: f32,
    name: Name,
) -> Result<(), Declined> {
    let mut y = y;
    let text = match name {
        Name::None => None,
        Name::Whole => Some(block(&mark.name, base_font, family, mark.line)?),
        Name::Within(room) => fitted(&mark.name, room, base_font, family, mark.line)?,
    };
    if let Some(text) = text {
        canvas.text(Layer::Front, &text, (x, y), Align::Center);
        y += text.height;
    }
    if let Some(note) = &mark.note {
        let font = Font::new((base_font.size - 2.0).max(8.0), base_font.color).italic();
        let note = block(note, font, family, mark.line)?.written_on(mark.line);
        canvas.text(Layer::Front, &note, (x, y), Align::Center);
    }
    Ok(())
}

pub(super) fn fitted(
    name: &str,
    room: f32,
    font: Font,
    family: Family,
    line: usize,
) -> Result<Option<Block>, Declined> {
    let whole = block(name, font, family, line)?;
    if whole.width <= room {
        return Ok(Some(whole));
    }
    let letters: Vec<char> = name.chars().collect();
    for keep in (1..letters.len()).rev() {
        let short: String = letters[..keep].iter().collect();
        let short = format!("{}…", short.trim_end());
        let Ok(text) = block(&short, font, family, line) else {
            continue;
        };
        if text.width <= room {
            return Ok(Some(text));
        }
    }
    Ok(None)
}

fn paint_notes(
    canvas: &mut Canvas,
    (diagram, part): (&Diagram, &str),
    skin: &Skin,
    family: Family,
    row: &Row,
    lane: &Lane,
) -> Result<(), Declined> {
    let (mut top, mut bottom) = (0, 0);
    for note in diagram.notes.iter().filter(|note| note.row == row.key) {
        let (side, nth) = if note.top {
            top += 1;
            ("top", top - 1)
        } else {
            bottom += 1;
            ("bottom", bottom - 1)
        };
        let name = crate::svg::note_part(part, side, nth);
        let text = block(&note.text, skin.note, family, note.line)?.written_on(note.line);
        let y = if note.top {
            lane.body - text.height - 10.0
        } else {
            lane.body + lane.height + 4.0
        };
        let border =
            (skin.note_width > 0.0).then(|| Stroke::new(skin.note_border, skin.note_width));
        canvas.part_at(&name, Some(note.line), |canvas| {
            canvas.rect(
                Layer::Frames,
                (0.0, y - 3.0, text.width + 12.0, text.height + 6.0),
                skin.note_round,
                Some(skin.note_fill),
                border,
            );
            canvas.text(Layer::Front, &text, (6.0, y), Align::Left);
        });
    }
    Ok(())
}

fn axis_ticks(diagram: &Diagram, t0: f64, t1: f64) -> Vec<f64> {
    let mut ticks = if diagram.manual_axis {
        diagram.visited.clone()
    } else if let Some((step, _)) = diagram.scale {
        time::scaled_ticks(t0, t1, step)
    } else {
        event_times(diagram)
    };
    if ticks.is_empty() {
        ticks.push(t0);
    }
    ticks.sort_by(|a, b| a.total_cmp(b));
    ticks.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    ticks
}

fn paint_axis(
    canvas: &mut Canvas,
    diagram: &Diagram,
    skin: &Skin,
    family: Family,
    place: &Place,
    axis: &Axis<'_>,
) -> Result<f32, Declined> {
    let y = place.axis_y;
    let font = skin.timeline_font.unwrap_or(skin.header);
    let stroke = Stroke::new(
        skin.timeline_color.unwrap_or(font.color),
        skin.timeline_width,
    );
    canvas.line(Layer::Lifelines, (place.axis_x, y), (axis.right, y), stroke);
    let ticks = axis_ticks(diagram, place.t0, place.t1);
    if let Some(grid_color) = skin.grid_color {
        let grid = Stroke::new(grid_color, 0.75).dashed(2.0, 2.0);
        for &t in &ticks {
            let x = at(axis, t);
            canvas.line(Layer::Background, (x, place.band_top), (x, y), grid);
        }
    }
    // Keep close ticks readable without silently dropping important instants
    // like highlight boundaries or dense scaled ticks (REQ-165): stagger
    // colliding labels across up to 4 rows, and if even 4 rows are saturated,
    // reserve slots for event/highlight instants first.
    const MAX_ROWS: usize = 4;
    const GAP: f32 = 2.0;
    let important = event_times(diagram);
    let is_important = |t: f64| important.iter().any(|&e| (e - t).abs() < 1e-6);
    struct Tick {
        x: f32,
        label: Block,
        important: bool,
    }
    let mut prepared = Vec::with_capacity(ticks.len());
    for t in ticks {
        let x = at(axis, t);
        let text = time::format_tick(t, diagram.time_kind, diagram.date_format.as_deref());
        let label = block(&text, font, family, crate::NO_LINE)?;
        prepared.push(Tick {
            x,
            label,
            important: is_important(t),
        });
    }
    // First pass: regular left-to-right staggering across up to MAX_ROWS.
    let mut rows_end = [f32::NEG_INFINITY; MAX_ROWS];
    let mut placed: Vec<Option<usize>> = vec![None; prepared.len()];
    let mut missed_important = false;
    for (idx, tick) in prepared.iter().enumerate() {
        let left = tick.x - tick.label.width / 2.0;
        let right = tick.x + tick.label.width / 2.0 + GAP;
        if let Some(row) = rows_end.iter().position(|&free| left >= free) {
            rows_end[row] = right;
            placed[idx] = Some(row);
        } else if tick.important {
            missed_important = true;
        }
    }
    // If any highlight/event tick would have been dropped at extreme density,
    // re-place with priority for important instants first.
    if missed_important {
        let mut occupied: [Vec<(f32, f32)>; MAX_ROWS] = Default::default();
        placed.fill(None);
        let try_place =
            |occupied: &mut [Vec<(f32, f32)>; MAX_ROWS], left: f32, right: f32| -> Option<usize> {
                for (row, spans) in occupied.iter_mut().enumerate() {
                    if !spans.iter().any(|&(a, b)| left < b && right > a) {
                        spans.push((left, right));
                        return Some(row);
                    }
                }
                None
            };
        for priority in [true, false] {
            for (idx, tick) in prepared.iter().enumerate() {
                if tick.important != priority {
                    continue;
                }
                let left = tick.x - tick.label.width / 2.0;
                let right = tick.x + tick.label.width / 2.0 + GAP;
                placed[idx] = try_place(&mut occupied, left, right);
            }
        }
    }
    let mut extra: f32 = 0.0;
    for (tick, row) in prepared.into_iter().zip(placed) {
        if let Some(row) = row {
            let row_offset = (tick.label.height + 1.0) * row as f32;
            canvas.line(
                Layer::Lifelines,
                (tick.x, y),
                (tick.x, y + 4.0 + row_offset),
                stroke,
            );
            canvas.text(
                Layer::Front,
                &tick.label,
                (tick.x, y + 5.0 + row_offset),
                Align::Center,
            );
            extra = extra.max(row_offset);
        } else {
            canvas.line(Layer::Lifelines, (tick.x, y), (tick.x, y + 4.0), stroke);
        }
    }
    Ok(extra)
}

fn event_times(diagram: &Diagram) -> Vec<f64> {
    let mut ticks = Vec::new();
    for row in &diagram.rows {
        ticks.extend(row.states.iter().map(|state| state.time));
    }
    for message in &diagram.messages {
        ticks.push(message.time);
        ticks.push(message.to_time);
    }
    for constraint in &diagram.constraints {
        ticks.push(constraint.start);
        ticks.push(constraint.end);
    }
    for highlight in &diagram.highlights {
        ticks.push(highlight.start);
        ticks.push(highlight.end);
    }
    ticks
}

fn paint_constraint(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    constraint: &Constraint,
    axis: &Axis<'_>,
    y: f32,
) -> Result<(), Declined> {
    let left = at(axis, constraint.start.min(constraint.end));
    let right = at(axis, constraint.start.max(constraint.end));
    let stroke = skin.constraint_arrow.unwrap_or(skin.arrow);
    let head = skin.constraint_head.or(skin.arrow_head);
    let font = skin.constraint_font.unwrap_or(skin.arrow_font);
    arrow(canvas, skin.strict, stroke, head, (left, y), (right, y));
    arrow(canvas, skin.strict, stroke, head, (right, y), (left, y));
    if !constraint.label.is_empty() {
        let label =
            block(&constraint.label, font, family, constraint.line)?.written_on(constraint.line);
        canvas.text(
            Layer::Front,
            &label,
            ((left + right) / 2.0, y - label.height - 1.0),
            Align::Center,
        );
    }
    Ok(())
}

fn arrow(
    canvas: &mut Canvas,
    strict: bool,
    stroke: Stroke,
    head_color: Option<Color>,
    from: (f32, f32),
    to: (f32, f32),
) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let tip = (to.0, to.1);
    let start = (from.0 + ux * HEAD, from.1 + uy * HEAD);
    let back = (tip.0 - ux * HEAD, tip.1 - uy * HEAD);
    canvas.line(Layer::Front, start, back, stroke);
    let (px, py) = (-uy * 3.5, ux * 3.5);
    let left = (back.0 + px, back.1 + py);
    let right = (back.0 - px, back.1 - py);
    let head_ink = head_color.unwrap_or(stroke.color);
    let head_stroke = Stroke::new(head_ink, stroke.width);
    if strict {
        canvas.line(Layer::Front, left, tip, head_stroke);
        canvas.line(Layer::Front, right, tip, head_stroke);
    } else {
        canvas.polygon(
            Layer::Front,
            &[tip, left, right],
            Some(head_ink),
            Some(head_stroke),
        );
    }
}

fn body_only(lane: &Lane) -> f32 {
    lane.height - lane.constraints
}

fn colored(font: Font, color: Option<Color>) -> Font {
    match color {
        Some(color) => Font { color, ..font },
        None => font,
    }
}

fn clock_edges(t0: f64, t1: f64, period: f64, pulse: f64, offset: f64) -> Vec<f64> {
    let mut edges = vec![t0];
    if period > 0.0 && t1 > t0 {
        let mut n = ((t0 - offset) / period).floor() as i64 - 1;
        for _ in 0..10_000 {
            let rise = offset + n as f64 * period;
            if rise > t1 + period {
                break;
            }
            for edge in [rise, rise + pulse] {
                if edge > t0 && edge < t1 {
                    edges.push(edge);
                }
            }
            n = n.saturating_add(1);
        }
    }
    edges.push(t1);
    edges.sort_by(|a, b| a.total_cmp(b));
    edges.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    edges
}

fn clock_high(time: f64, clock: super::Clock) -> bool {
    if clock.period <= 0.0 {
        return false;
    }
    (time - clock.offset).rem_euclid(clock.period) < clock.pulse
}

pub(super) fn block(
    text: &str,
    font: Font,
    family: Family,
    line: usize,
) -> Result<Block, Declined> {
    text::block(text, font, family).map_err(|reason| Declined::at(line, reason))
}
