//! Draws a Gantt chart on a day scale. Names stay on the left, bars on
//! the right. The axis shows day numbers, or the day of the month when
//! the chart has a real date; the origin date is the only full date drawn.
//! An excluded day keeps its column, shaded, so that date stays the real one.
//!
//! On a coarser scale (`printscale weekly`, `monthly`, `quarterly`,
//! `yearly`) a column is a week from Monday, a month, a quarter or a year:
//! the axis names each, with the months or years they fall in above, and
//! runs from the first column's start to the last one's end.
//!
//! A Mermaid chart's `axisFormat` and `tickInterval` name its ticks and
//! set them apart ([`super::axis`]); a `vert` is a dashed line down the
//! rows, its name under them.

use super::skin::Skin;
use super::{Bar, Diagram, LabelColumn, Language, LinkEdge, Row, Scale};
use super::{axis, date};
use crate::Declined;
use crate::annotations::Annotations;
use crate::color::Color;
use crate::svg::{Align, Canvas, Layer, Stroke};
use crate::text::{self, Block, Family, Font};

const MARGIN: f32 = 10.0;
const ROW: f32 = 22.0;
const BAR: f32 = 14.0;
const GAP: f32 = 16.0;
const HEAD: f32 = 5.5;
const TABLE_PAD: f32 = 6.0;

pub fn draw(diagram: &Diagram) -> Result<String, Declined> {
    draw_mapped(diagram).map(|(svg, _)| svg)
}

/// [`draw`], and the map: the axis across the top and the tasks' names
/// down the left, which a pane keeps in sight as it scrolls past them
/// ([`crate::map::Map::bands`], REQ-073).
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
    let mut bands = Vec::new();
    if !diagram.rows.is_empty() || !diagram.verts.is_empty() {
        bands = paint(&mut canvas, diagram, &skin, family, notes.top())?;
    }
    notes.draw(&mut canvas);
    let map = canvas.place(
        crate::map::Map {
            bands,
            ..crate::map::Map::default()
        },
        MARGIN,
    );
    Ok((canvas.finish(MARGIN, skin.background), map))
}

struct TableCols {
    /// Left X of the Start, End, Duration columns.
    x: [f32; 3],
    /// Total table width.
    total: f32,
}

struct Geom {
    axis_x: f32,
    label_x: f32,
    label_w: f32,
    label_align: Align,
    table: Option<TableCols>,
    t0: i64,
    t1: i64,
    day: f32,
}

/// A column of a coarse scale: its first day and the day after its last,
/// from day 0, and what the axis calls it.
struct Column {
    start: i64,
    end: i64,
    name: String,
}

/// Paints the chart; the bands of its axis and of its names.
fn paint(
    canvas: &mut Canvas,
    diagram: &Diagram,
    skin: &Skin,
    family: Family,
    top: f32,
) -> Result<Vec<crate::map::Band>, Declined> {
    let mut name_w: f32 = 0.0;
    for row in &diagram.rows {
        let (text, font, line) = match row {
            Row::Section { text, line } => (text.as_str(), skin.section, *line),
            Row::Bar(bar) => (bar.label.as_str(), skin.label, bar.line),
        };
        let label = block(text, font, family, line)?;
        name_w = name_w.max(label.width);
    }
    let resource_names = collect_resources(diagram);
    if !resource_names.is_empty() && !diagram.hide_resource_footbox {
        for rname in &resource_names {
            let label = block(rname, skin.label, family, 0)?;
            name_w = name_w.max(label.width);
        }
    }
    let (t0, t1) = bounds(diagram);
    let columns = columns(
        diagram.scale,
        diagram.origin,
        diagram.language,
        diagram.week_numbering,
        t0,
        t1,
    );
    let (t0, t1) = match (columns.first(), columns.last()) {
        (Some(first), Some(last)) => (first.start, last.end),
        _ => (t0, t1),
    };
    let day_w = if diagram.axis.minutes {
        let span = (t1 - t0).max(1) as f32;
        (480.0 / span).clamp(0.25, 16.0) * diagram.zoom
    } else {
        diagram.scale.day_width() * diagram.zoom
    };
    let span_w = (t1 - t0) as f32 * day_w;
    let table_font = Font::new((skin.label.size - 1.0).max(9.5), skin.label.color);
    let table_widths = if diagram.show_table
        && let Some(origin) = diagram.origin
    {
        let mut w = [
            block("Start", skin.header, family, 0)?.width,
            block("End", skin.header, family, 0)?.width,
            block("Duration", skin.header, family, 0)?.width,
        ];
        for row in &diagram.rows {
            if let Row::Bar(bar) = row
                && bar.same_row_as.is_none()
            {
                let (s, e, d) = bar_table_cells(diagram, bar, origin);
                w[0] = w[0].max(block(&s, table_font, family, bar.line)?.width);
                w[1] = w[1].max(block(&e, table_font, family, bar.line)?.width);
                w[2] = w[2].max(block(&d, table_font, family, bar.line)?.width);
            }
        }
        let cols = [
            w[0] + 2.0 * TABLE_PAD,
            w[1] + 2.0 * TABLE_PAD,
            w[2] + 2.0 * TABLE_PAD,
        ];
        Some(cols)
    } else {
        None
    };
    let table_total = table_widths.map_or(0.0, |w| w[0] + w[1] + w[2]);
    let (axis_x, label_x, table_x) = match diagram.label_column {
        LabelColumn::First => {
            if table_total > 0.0 {
                let tx = name_w + GAP / 2.0;
                (tx + table_total, 0.0, tx)
            } else {
                (name_w + GAP, 0.0, 0.0)
            }
        }
        LabelColumn::Last => (table_total, table_total + span_w + GAP, 0.0),
    };
    let table = table_widths.map(|w| TableCols {
        x: [table_x, table_x + w[0], table_x + w[0] + w[1]],
        total: table_total,
    });
    let geom = Geom {
        axis_x,
        label_x,
        label_w: name_w,
        label_align: diagram.label_align,
        table,
        t0,
        t1,
        day: day_w,
    };
    let line = block("0", skin.header, family, 0)?.height;
    let label_h = block("0", skin.label, family, 0)?.height;
    let section_h = block("0", skin.section, family, 0)?.height;
    // The classic row is 22. A larger theme font grows it, or the names stack.
    let row_h = ROW.max(label_h.max(section_h) + 4.0);
    let groups = groups(diagram.scale, diagram.origin, diagram.language, &columns);
    let header_lines = if columns.is_empty() {
        if diagram.axis.minutes {
            1
        } else if diagram.calendar && diagram.origin.is_some() {
            3
        } else if diagram.origin.is_some() {
            2
        } else {
            1
        }
    } else if !groups.is_empty() {
        2
    } else {
        1
    };
    let rows_top = top + band(header_lines, line);
    if columns.is_empty() {
        if diagram.calendar && diagram.origin.is_some() {
            paint_calendar(canvas, diagram, skin, family, &geom, top, line)?;
        } else {
            paint_axis(canvas, diagram, skin, family, &geom, top, line)?;
        }
    } else {
        paint_columns(canvas, skin, family, &geom, &columns, &groups, top, line)?;
    }
    let right = x_of(&geom, geom.t1);

    // Pre-compute visual Y coordinates for every row (honoring `same_row_as` and note cards).
    let mut row_ys = Vec::with_capacity(diagram.rows.len());
    let mut note_blocks: Vec<Option<Block>> = Vec::with_capacity(diagram.rows.len());
    let mut cursor_y = rows_top;
    for (index, row) in diagram.rows.iter().enumerate() {
        let shared_y = match row {
            Row::Bar(bar) => bar.same_row_as.as_deref().and_then(|target| {
                diagram.rows[..index]
                    .iter()
                    .enumerate()
                    .find_map(|(prev_i, prev)| match prev {
                        Row::Bar(b) if b.key == target || b.label == target => Some(row_ys[prev_i]),
                        _ => None,
                    })
            }),
            Row::Section { .. } => None,
        };
        let note_block = match row {
            Row::Bar(bar) => match &bar.note {
                Some(note) => Some(block(&note.value, skin.note_font, family, note.line)?),
                None => None,
            },
            Row::Section { .. } => None,
        };
        let y = if let Some(y) = shared_y {
            y
        } else {
            let y = cursor_y;
            cursor_y += row_h;
            y
        };
        if let Some(ref nb) = note_block {
            let needed_bottom = y + row_h + nb.height + 12.0;
            if needed_bottom > cursor_y {
                cursor_y = needed_bottom;
            }
        }
        row_ys.push(y);
        note_blocks.push(note_block);
    }
    // A row at least, so a `vert` alone has a line to draw.
    let bottom = if diagram.rows.is_empty() {
        rows_top + row_h
    } else {
        cursor_y
    };
    let chart_right = right.max(geom.label_x + geom.label_w);
    let grid = Stroke::new(skin.grid, 1.0);
    canvas.begin_group(Layer::Background, crate::GRID);
    if let Some(tbl) = &geom.table {
        let header_y = rows_top - line - 4.0;
        let table_top = top.min(header_y);
        for &cx in &tbl.x {
            canvas.line(Layer::Background, (cx, table_top), (cx, bottom), grid);
        }
        let tbl_right = tbl.x[0] + tbl.total;
        canvas.line(
            Layer::Background,
            (tbl.x[0], table_top),
            (tbl_right, table_top),
            grid,
        );
        canvas.line(
            Layer::Background,
            (tbl.x[0], rows_top),
            (tbl_right, rows_top),
            grid,
        );
        canvas.line(
            Layer::Background,
            (tbl.x[0], bottom),
            (tbl_right, bottom),
            grid,
        );
    }
    if columns.is_empty() {
        if diagram.axis.minutes {
            let origin = diagram.origin.unwrap_or(0);
            let mut ticks = named_ticks(diagram, skin, family, &geom, origin)?;
            for end in [origin + geom.t0, origin + geom.t1] {
                if !ticks.contains(&end) {
                    ticks.push(end);
                }
            }
            ticks.sort_unstable();
            for tick in ticks {
                let x = x_of(&geom, tick - origin);
                canvas.line(Layer::Background, (x, rows_top), (x, bottom), grid);
            }
        } else {
            for day in geom.t0..=geom.t1 {
                let x = x_of(&geom, day);
                canvas.line(Layer::Background, (x, rows_top), (x, bottom), grid);
            }
        }
    } else {
        for day in columns.iter().map(|c| c.start).chain([geom.t1]) {
            let x = x_of(&geom, day);
            canvas.line(Layer::Background, (x, rows_top), (x, bottom), grid);
        }
    }
    canvas.line(
        Layer::Background,
        (geom.axis_x, rows_top),
        (right, rows_top),
        grid,
    );
    canvas.end_group(Layer::Background);
    if let Some(tbl) = &geom.table {
        let header_y = rows_top - line - 3.0;
        for (i, title) in ["Start", "End", "Duration"].iter().enumerate() {
            let lbl = block(title, skin.header, family, 0)?;
            canvas.text(
                Layer::Front,
                &lbl,
                (tbl.x[i] + TABLE_PAD, header_y),
                Align::Left,
            );
        }
    }
    // Each section, task, milestone, line and link named from the
    // source (docs/adr/0037), the chart drawn as a whole.
    canvas.whole();
    let mut given = crate::svg::Given::default();
    for (index, row) in diagram.rows.iter().enumerate() {
        let y = row_ys[index];
        match row {
            Row::Section { text, line } => {
                let part = crate::svg::element("section", crate::svg::first_line(text));
                canvas.part_at(
                    &given.unique(part),
                    Some(*line),
                    |canvas| -> Result<(), Declined> {
                        canvas.plain(|canvas| {
                            canvas.rect(
                                Layer::Background,
                                (0.0, y, chart_right, row_h),
                                0.0,
                                Some(skin.section_fill),
                                None,
                            );
                        });
                        let label = block(text, skin.section, family, *line)?;
                        canvas.text(
                            Layer::Front,
                            &label,
                            (label_anchor_x(&geom), y + (row_h - label.height) / 2.0),
                            geom.label_align,
                        );
                        Ok(())
                    },
                )?;
            }
            Row::Bar(bar) => {
                let kind = if bar.milestone { "milestone" } else { "task" };
                // By the name the source gives it, else by its words: a
                // key made up by counting moves with the tasks before it.
                let name = match bar.written {
                    true => bar.key.as_str(),
                    false => crate::svg::first_line(&bar.label),
                };
                let part = given.unique(crate::svg::element(kind, name));
                let shared = bar.same_row_as.is_some();
                canvas.part_at(&part, Some(bar.line), |canvas| {
                    paint_bar(canvas, diagram, skin, family, &geom, bar, y, row_h, shared)
                })?;
                if !shared
                    && let Some(tbl) = &geom.table
                    && let Some(origin) = diagram.origin
                {
                    let (s, e, d) = bar_table_cells(diagram, bar, origin);
                    for (i, cell) in [s, e, d].iter().enumerate() {
                        let txt = block(cell, table_font, family, bar.line)?;
                        canvas.text(
                            Layer::Front,
                            &txt,
                            (tbl.x[i] + TABLE_PAD, y + (row_h - txt.height) / 2.0),
                            Align::Left,
                        );
                    }
                }
                if let Some(nb) = &note_blocks[index] {
                    paint_note(canvas, skin, &geom, bar, nb, y + row_h + 2.0);
                }
            }
        }
    }
    if let Some(origin) = diagram.origin {
        for day in geom.t0..geom.t1 {
            let absolute = origin.saturating_add(day);
            if diagram.closed.binary_search(&absolute).is_ok() {
                canvas.plain(|canvas| {
                    canvas.rect(
                        Layer::Background,
                        (x_of(&geom, day), rows_top, geom.day, bottom - rows_top),
                        0.0,
                        Some(skin.closed),
                        None,
                    );
                });
            }
        }
    } else if !diagram.closed.is_empty() {
        for day in geom.t0..geom.t1 {
            if diagram.closed.binary_search(&day).is_ok() {
                canvas.plain(|canvas| {
                    canvas.rect(
                        Layer::Background,
                        (x_of(&geom, day), rows_top, geom.day, bottom - rows_top),
                        0.0,
                        Some(skin.closed),
                        None,
                    );
                });
            }
        }
    }
    // Mermaid's `vert`: a dashed line down the rows, its name under them.
    for vert in &diagram.verts {
        let x = x_of(&geom, vert.day);
        let stroke = Stroke {
            dash: Some((4.0, 3.0)),
            ..Stroke::new(skin.label.color, 1.0)
        };
        let label = block(&vert.label, skin.label, family, vert.line)?;
        let name = vert
            .key
            .as_deref()
            .unwrap_or_else(|| crate::svg::first_line(&vert.label));
        let part = crate::svg::element("vert", name);
        canvas.part_at(&given.unique(part), Some(vert.line), |canvas| {
            canvas.line(Layer::Front, (x, rows_top), (x, bottom), stroke);
            canvas.text(Layer::Front, &label, (x, bottom + 2.0), Align::Center);
        });
    }
    for (index, row) in diagram.rows.iter().enumerate() {
        let Row::Bar(bar) = row else { continue };
        let mut preds: Vec<(&str, LinkEdge, usize)> = bar
            .deps
            .iter()
            .map(|d| (d.from.as_str(), d.edge, d.line))
            .collect();
        if preds.is_empty()
            && let Some(pred) = bar.link_from.as_deref()
        {
            preds.push((pred, LinkEdge::End, bar.line));
        }
        for (pred, edge, dep_line) in preds {
            let Some((from_index, from)) = find_bar(diagram, pred) else {
                continue;
            };
            let y0_top = row_ys[from_index];
            let y1_top = row_ys[index];
            let part = given.unique(crate::svg::link_name(&from.key, &bar.key, ""));
            canvas.part_at(&part, Some(dep_line), |canvas| {
                paint_dep(
                    canvas,
                    skin,
                    &geom,
                    (from, y0_top),
                    (bar, y1_top),
                    edge,
                    row_h,
                );
            });
        }
    }
    let mut foot_y = bottom;
    if !resource_names.is_empty() && !diagram.hide_resource_footbox {
        foot_y = paint_resource_footbox(
            canvas,
            diagram,
            skin,
            family,
            &geom,
            &resource_names,
            foot_y + 6.0,
            row_h,
        )?;
    }
    if diagram.calendar && diagram.show_footbox && diagram.origin.is_some() && columns.is_empty() {
        canvas.begin_group(Layer::Background, crate::GRID);
        canvas.line(
            Layer::Background,
            (geom.axis_x, foot_y),
            (right, foot_y),
            grid,
        );
        canvas.end_group(Layer::Background);
        paint_calendar(canvas, diagram, skin, family, &geom, foot_y + 4.0, line)?;
    }
    // Both head the rows: the dates over them, the names beside them; a
    // `vert`'s name under them and a footer are not theirs.
    let rows = crate::graph::Rect {
        x: geom.axis_x,
        y: rows_top,
        w: right - geom.axis_x,
        h: bottom - rows_top,
    };
    let heading = |x: f32, y: f32, w: f32, h: f32, edge| crate::map::Band {
        rect: crate::graph::Rect { x, y, w, h },
        edge,
        over: rows,
    };
    Ok(vec![
        heading(
            geom.axis_x,
            top,
            right - geom.axis_x,
            rows_top - top,
            crate::map::Edge::Top,
        ),
        heading(
            geom.label_x,
            rows_top,
            if diagram.label_column == LabelColumn::First {
                geom.axis_x - geom.label_x
            } else {
                geom.label_w + GAP
            },
            bottom - rows_top,
            crate::map::Edge::Left,
        ),
    ])
}

fn label_anchor_x(geom: &Geom) -> f32 {
    match geom.label_align {
        Align::Left => geom.label_x,
        Align::Center => geom.label_x + geom.label_w / 2.0,
        Align::Right => geom.label_x + geom.label_w,
    }
}

/// A task's name and its bar; a linked task's are links.
#[allow(clippy::too_many_arguments)]
fn paint_bar(
    canvas: &mut Canvas,
    diagram: &Diagram,
    skin: &Skin,
    family: Family,
    geom: &Geom,
    bar: &Bar,
    y: f32,
    row_h: f32,
    shared_row: bool,
) -> Result<(), Declined> {
    canvas.linked(bar.link.as_ref(), &[Layer::Front, Layer::Bars], |canvas| {
        paint_task(
            canvas, diagram, skin, family, geom, bar, y, row_h, shared_row,
        )
    })
}

#[allow(clippy::too_many_arguments)]
fn paint_task(
    canvas: &mut Canvas,
    diagram: &Diagram,
    skin: &Skin,
    family: Family,
    geom: &Geom,
    bar: &Bar,
    y: f32,
    row_h: f32,
    shared_row: bool,
) -> Result<(), Declined> {
    if !shared_row {
        let label = block(&bar.label, skin.label, family, bar.line)?;
        canvas.text(
            Layer::Front,
            &label,
            (label_anchor_x(geom), y + (row_h - label.height) / 2.0),
            geom.label_align,
        );
    }
    let mid = y + row_h / 2.0;
    if bar.milestone || bar.shown_end <= bar.start {
        if bar.start < geom.t0 || bar.start > geom.t1 {
            return Ok(());
        }
        let fill = bar.color.or(skin.milestone).unwrap_or(skin.bar);
        let border = Stroke::new(
            bar.border
                .or(skin.milestone_border)
                .unwrap_or(skin.bar_border),
            1.0,
        );
        let x = x_of(geom, bar.start);
        canvas.polygon(
            Layer::Bars,
            &[
                (x, mid - 8.0),
                (x + 8.0, mid),
                (x, mid + 8.0),
                (x - 8.0, mid),
            ],
            Some(fill),
            Some(border),
        );
        return Ok(());
    }
    let fill = bar.color.unwrap_or(skin.bar);
    let border = Stroke::new(bar.border.unwrap_or(skin.bar_border), 1.0);
    let vis_start = bar.start.max(geom.t0);
    let vis_end = bar.shown_end.min(geom.t1);
    if vis_end <= vis_start {
        return Ok(());
    }
    let x = x_of(geom, vis_start);
    // A day of a year's column is a tenth of a pixel: a bar stays in sight.
    let width = ((vis_end - vis_start) as f32 * geom.day).max(2.0);
    let bar_y = y + (row_h - BAR) / 2.0;
    canvas.rect(
        Layer::Bars,
        (x, bar_y, width, BAR),
        skin.round,
        Some(fill),
        Some(border),
    );
    if let Some(done) = bar.done {
        let part = (width * done).clamp(0.0, width);
        if part > 2.0 {
            // The done part sits a hair inside the bar, so it keeps its form.
            canvas.plain(|canvas| {
                canvas.rect(
                    Layer::Bars,
                    (x + 1.0, bar_y + 1.0, part - 2.0, BAR - 2.0),
                    skin.round,
                    Some(darker(fill)),
                    None,
                );
            });
        }
    }
    if shared_row {
        let label = block(&bar.label, skin.label, family, bar.line)?;
        canvas.text(
            Layer::Front,
            &label,
            (x + width + 4.0, y + (row_h - label.height) / 2.0),
            Align::Left,
        );
    } else if !bar.resources.is_empty() && !diagram.hide_resource_names {
        let names = bar
            .resources
            .iter()
            .map(super::Resource::label)
            .collect::<Vec<_>>()
            .join(" ");
        let res_font = Font::new((skin.label.size - 2.0).max(9.0), skin.label.color);
        let res_label = block(&names, res_font, family, bar.line)?;
        canvas.text(
            Layer::Front,
            &res_label,
            (x + width + 4.0, y + (row_h - res_label.height) / 2.0),
            Align::Left,
        );
    }
    Ok(())
}

fn paint_note(canvas: &mut Canvas, skin: &Skin, geom: &Geom, bar: &Bar, note: &Block, top: f32) {
    let x = x_of(geom, bar.start.clamp(geom.t0, geom.t1));
    let pad_x = 6.0;
    let pad_y = 4.0;
    let w = note.width + pad_x * 2.0;
    let h = note.height + pad_y * 2.0;
    canvas.rect(
        Layer::Bars,
        (x, top, w, h),
        2.0,
        Some(skin.note_fill),
        Some(Stroke::new(skin.note_border, 1.0)),
    );
    canvas.text(Layer::Front, note, (x + pad_x, top + pad_y), Align::Left);
}

fn collect_resources(diagram: &Diagram) -> Vec<String> {
    let mut names = Vec::new();
    for row in &diagram.rows {
        if let Row::Bar(bar) = row {
            for r in &bar.resources {
                if !names.contains(&r.name) {
                    names.push(r.name.clone());
                }
            }
        }
    }
    for (name, _) in &diagram.resource_off {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    names
}

#[allow(clippy::too_many_arguments)]
fn paint_resource_footbox(
    canvas: &mut Canvas,
    diagram: &Diagram,
    skin: &Skin,
    family: Family,
    geom: &Geom,
    resources: &[String],
    top: f32,
    row_h: f32,
) -> Result<f32, Declined> {
    let base = diagram.origin.unwrap_or(0);
    let grid = Stroke::new(skin.grid, 1.0);
    let right = x_of(geom, geom.t1);
    let small = Font::new((skin.header.size - 1.0).max(8.5), skin.label.color);
    let mut y = top;
    canvas.begin_group(Layer::Background, crate::GRID);
    canvas.line(Layer::Background, (geom.axis_x, y), (right, y), grid);
    canvas.end_group(Layer::Background);
    for name in resources {
        let label = block(name, skin.label, family, 0)?;
        canvas.text(
            Layer::Front,
            &label,
            (label_anchor_x(geom), y + (row_h - label.height) / 2.0),
            geom.label_align,
        );
        let off_days = diagram
            .resource_off
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, d)| d.as_slice())
            .unwrap_or(&[]);
        for day in geom.t0..geom.t1 {
            let abs = base.saturating_add(day);
            let x = x_of(geom, day);
            if off_days.binary_search(&abs).is_ok() || diagram.closed.binary_search(&abs).is_ok() {
                canvas.plain(|canvas| {
                    canvas.rect(
                        Layer::Background,
                        (x, y, geom.day, row_h),
                        0.0,
                        Some(skin.closed),
                        None,
                    );
                });
                continue;
            }
            let mut total: f32 = 0.0;
            for row in &diagram.rows {
                if let Row::Bar(bar) = row
                    && !bar.milestone
                    && day >= bar.start
                    && day < bar.shown_end
                {
                    for r in &bar.resources {
                        if &r.name == name {
                            total += r.share;
                        }
                    }
                }
            }
            if total > 0.0 && geom.day >= 12.0 {
                let text = format!("{}", (total / 100.0 * 8.0).round() as i32);
                let fill = if total > 100.0 {
                    Color::hex(0xE06C75)
                } else {
                    skin.bar
                };
                canvas.plain(|canvas| {
                    canvas.rect(
                        Layer::Bars,
                        (x + 1.0, y + 2.0, (geom.day - 2.0).max(2.0), row_h - 4.0),
                        1.0,
                        Some(fill),
                        None,
                    );
                });
                let num = block(&text, small, family, 0)?;
                canvas.text(
                    Layer::Front,
                    &num,
                    (x + geom.day / 2.0, y + (row_h - num.height) / 2.0),
                    Align::Center,
                );
            }
        }
        y += row_h;
        canvas.begin_group(Layer::Background, crate::GRID);
        canvas.line(Layer::Background, (geom.axis_x, y), (right, y), grid);
        canvas.end_group(Layer::Background);
    }
    Ok(y)
}

/// Three-row PlantUML daily calendar: month+year, weekday initial, day number.
fn paint_calendar(
    canvas: &mut Canvas,
    diagram: &Diagram,
    skin: &Skin,
    family: Family,
    geom: &Geom,
    top: f32,
    line: f32,
) -> Result<(), Declined> {
    let origin = diagram.origin.unwrap_or(0);
    let step_y = (line + 2.0).max(14.0);
    let row_month = top;
    let row_weekday = top + step_y;
    let row_day = top + step_y * 2.0;

    // Month+year banners spanning each month's columns.
    let mut day = geom.t0;
    while day < geom.t1 {
        let (year, month, _) = date::civil_from_days(origin.saturating_add(day));
        let mut end = day + 1;
        while end < geom.t1 {
            let (ny, nm, _) = date::civil_from_days(origin.saturating_add(end));
            if ny != year || nm != month {
                break;
            }
            end += 1;
        }
        let x0 = x_of(geom, day);
        let x1 = x_of(geom, end);
        let title = diagram.language.month_year(year, month);
        let label = block(&title, skin.header, family, 0)?;
        if label.width + 4.0 <= x1 - x0 {
            canvas.text(
                Layer::Front,
                &label,
                ((x0 + x1) / 2.0, row_month),
                Align::Center,
            );
        } else {
            let short = diagram.language.month_short(month);
            let slabel = block(short, skin.header, family, 0)?;
            if slabel.width + 2.0 <= x1 - x0 {
                canvas.text(
                    Layer::Front,
                    &slabel,
                    ((x0 + x1) / 2.0, row_month),
                    Align::Center,
                );
            }
        }
        day = end;
    }

    let span = geom.t1 - geom.t0;
    let mut step = if geom.day >= 12.0 && span <= 60 { 1 } else { 5 };
    if skin.header.size > 10.5 && geom.day > 0.0 {
        let sample = block("30", skin.header, family, 0)?;
        let fit = ((sample.width + 4.0) / geom.day).ceil() as i64;
        if fit > step {
            step = fit;
        }
    }
    let mut d = geom.t0;
    while d < geom.t1 {
        let abs = origin.saturating_add(d);
        let cx = x_of(geom, d) + geom.day / 2.0;
        if step == 1 {
            let iso = date::iso_weekday(abs);
            let wd = block(diagram.language.weekday_short(iso), skin.header, family, 0)?;
            canvas.text(Layer::Front, &wd, (cx, row_weekday), Align::Center);
        }
        let (_, _, dom) = date::civil_from_days(abs);
        let num = block(&dom.to_string(), skin.header, family, 0)?;
        canvas.text(Layer::Front, &num, (cx, row_day), Align::Center);
        d += step;
    }
    Ok(())
}

fn paint_axis(
    canvas: &mut Canvas,
    diagram: &Diagram,
    skin: &Skin,
    family: Family,
    geom: &Geom,
    top: f32,
    line: f32,
) -> Result<(), Declined> {
    if diagram.axis.minutes {
        let origin = diagram.origin.unwrap_or(0);
        return paint_named_ticks(canvas, diagram, skin, family, geom, origin, top);
    }
    if let Some(origin) = diagram.origin {
        let label = block(&date::format(origin), skin.header, family, 0)?;
        canvas.text(Layer::Front, &label, (geom.axis_x, top), Align::Left);
    }
    // 14 keeps the day numbers where the default 10px header puts them.
    let y = top
        + if diagram.origin.is_some() {
            (line + 2.0).max(14.0)
        } else {
            0.0
        };
    if diagram.axis.set()
        && let Some(origin) = diagram.origin
    {
        return paint_named_ticks(canvas, diagram, skin, family, geom, origin, y);
    }
    let span = geom.t1 - geom.t0;
    let mut step = if geom.day >= 14.0 && span <= 40 { 1 } else { 5 };
    // A theme font wider than a column would pile the day numbers up.
    if skin.header.size > 10.5 && geom.day > 0.0 {
        let sample = block("30", skin.header, family, 0)?;
        let fit = ((sample.width + 4.0) / geom.day).ceil() as i64;
        if fit > step {
            step = fit;
        }
    }
    let mut day = geom.t0;
    while day <= geom.t1 {
        let label = block(&tick_text(day, diagram.origin), skin.header, family, 0)?;
        canvas.text(Layer::Front, &label, (x_of(geom, day), y), Align::Center);
        day += step;
    }
    Ok(())
}

fn named_ticks(
    diagram: &Diagram,
    skin: &Skin,
    family: Family,
    geom: &Geom,
    origin: i64,
) -> Result<Vec<i64>, Declined> {
    let (t0, t1) = (origin + geom.t0, origin + geom.t1);
    let stride = ((t1 - t0) / 400).max(1);
    let mut widest: f32 = 0.0;
    let mut day = t0;
    while day <= t1 {
        widest =
            widest.max(block(&axis::name_at(&diagram.axis, day), skin.header, family, 0)?.width);
        day += stride;
    }
    let room = if geom.day > 0.0 {
        (widest + 6.0) / geom.day
    } else {
        1.0
    };
    Ok(axis::ticks(&diagram.axis, t0, t1, room))
}

/// The ticks of a Mermaid axis, each named in its `axisFormat`, as far
/// apart as its `tickInterval` says or its names need.
fn paint_named_ticks(
    canvas: &mut Canvas,
    diagram: &Diagram,
    skin: &Skin,
    family: Family,
    geom: &Geom,
    origin: i64,
    y: f32,
) -> Result<(), Declined> {
    for day in named_ticks(diagram, skin, family, geom, origin)? {
        let label = block(&axis::name_at(&diagram.axis, day), skin.header, family, 0)?;
        canvas.text(
            Layer::Front,
            &label,
            (x_of(geom, day - origin), y),
            Align::Center,
        );
    }
    Ok(())
}

/// The columns of the axis from `t0` to `t1` on a coarse scale, the first
/// starting at or before `t0`, the last ending at or after `t1`; none on a
/// daily scale, which draws its own.
fn columns(
    scale: Scale,
    origin: Option<i64>,
    language: Language,
    week_numbering: Option<i64>,
    t0: i64,
    t1: i64,
) -> Vec<Column> {
    if scale == Scale::Daily {
        return Vec::new();
    }
    let base = origin.unwrap_or(0);
    let mut out = Vec::new();
    let mut start = column_start(scale, origin, t0);
    let mut col_idx: i64 = 0;
    loop {
        let end = column_end(scale, base, start);
        out.push(Column {
            start,
            end,
            name: column_name(scale, origin, language, week_numbering, col_idx, start),
        });
        if end >= t1 {
            return out;
        }
        start = end;
        col_idx += 1;
    }
}

/// The first day of the column `day` falls in, from day 0.
fn column_start(scale: Scale, origin: Option<i64>, day: i64) -> i64 {
    let Some(base) = origin else {
        // No calendar: weeks of seven days from day 0.
        return day.div_euclid(7) * 7;
    };
    let at = base + day;
    let (year, month, _) = date::civil_from_days(at);
    let first = match scale {
        Scale::Daily => at,
        Scale::Weekly { .. } => at - i64::from(date::iso_weekday(at)) + 1,
        Scale::Monthly => date::days_from_civil(year, month, 1),
        Scale::Quarterly => date::days_from_civil(year, (month - 1) / 3 * 3 + 1, 1),
        Scale::Yearly => date::days_from_civil(year, 1, 1),
    };
    first - base
}

/// The day after the last of the column that starts on `start`.
fn column_end(scale: Scale, base: i64, start: i64) -> i64 {
    let (year, month, _) = date::civil_from_days(base + start);
    let months = |n: u32| {
        let index = month - 1 + n;
        date::days_from_civil(year + (index / 12) as i32, index % 12 + 1, 1) - base
    };
    match scale {
        Scale::Daily => start + 1,
        Scale::Weekly { .. } => start + 7,
        Scale::Monthly => months(1),
        Scale::Quarterly => months(3),
        Scale::Yearly => months(12),
    }
}

/// What the axis calls the column that starts on `start`: a week's ISO
/// number (or the day its Monday falls on), a month, a quarter, a year.
fn column_name(
    scale: Scale,
    origin: Option<i64>,
    language: Language,
    week_numbering: Option<i64>,
    col_idx: i64,
    start: i64,
) -> String {
    let Some(base) = origin else {
        let n = match week_numbering {
            Some(first) => first + col_idx,
            None => start.div_euclid(7) + 1,
        };
        return n.to_string();
    };
    let (year, month, day) = date::civil_from_days(base + start);
    match scale {
        Scale::Daily => day.to_string(),
        Scale::Weekly { dates: true } => day.to_string(),
        Scale::Weekly { dates: false } => match week_numbering {
            Some(first) => (first + col_idx).to_string(),
            None => date::iso_week(base + start).to_string(),
        },
        Scale::Monthly => language.month_short(month).to_owned(),
        Scale::Quarterly => format!("Q{}", (month - 1) / 3 + 1),
        Scale::Yearly => year.to_string(),
    }
}

/// The spans above the columns: the months a week's columns fall in, the
/// years of the months' and quarters'. None for years, nor without dates.
fn groups(
    scale: Scale,
    origin: Option<i64>,
    language: Language,
    columns: &[Column],
) -> Vec<Column> {
    let Some(base) = origin else {
        return Vec::new();
    };
    let of = |column: &Column| {
        let (year, month, _) = date::civil_from_days(base + column.start);
        match scale {
            Scale::Weekly { .. } => Some(language.month_year_short(year, month)),
            Scale::Monthly | Scale::Quarterly => Some(year.to_string()),
            Scale::Daily | Scale::Yearly => None,
        }
    };
    let mut out: Vec<Column> = Vec::new();
    for column in columns {
        let Some(name) = of(column) else {
            return Vec::new();
        };
        match out.last_mut() {
            Some(last) if last.name == name => last.end = column.end,
            _ => out.push(Column {
                start: column.start,
                end: column.end,
                name,
            }),
        }
    }
    out
}

/// The axis of a coarse scale: the groups on the first line, the columns
/// on the second, each name in the middle of its span. A name wider than
/// its span is left out; a column's, every so many so they do not touch.
#[allow(clippy::too_many_arguments)]
fn paint_columns(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    geom: &Geom,
    columns: &[Column],
    groups: &[Column],
    top: f32,
    line: f32,
) -> Result<(), Declined> {
    let middle = |c: &Column| (x_of(geom, c.start) + x_of(geom, c.end)) / 2.0;
    let wide = |c: &Column| x_of(geom, c.end) - x_of(geom, c.start);
    for group in groups {
        let label = block(&group.name, skin.header, family, 0)?;
        if label.width + 4.0 <= wide(group) {
            canvas.text(Layer::Front, &label, (middle(group), top), Align::Center);
        }
    }
    let y = if groups.is_empty() {
        top
    } else {
        top + (line + 2.0).max(14.0)
    };
    let labels = columns
        .iter()
        .map(|c| block(&c.name, skin.header, family, 0))
        .collect::<Result<Vec<_>, _>>()?;
    let widest = labels.iter().map(|l| l.width).fold(0.0, f32::max);
    let narrowest = columns.iter().map(wide).fold(f32::INFINITY, f32::min);
    let step = ((widest + 4.0) / narrowest.max(0.1)).ceil().max(1.0) as usize;
    for (column, label) in columns.iter().zip(&labels).step_by(step) {
        canvas.text(Layer::Front, label, (middle(column), y), Align::Center);
    }
    Ok(())
}

fn bounds(diagram: &Diagram) -> (i64, i64) {
    if let Some((start, end)) = diagram.print_between {
        return (start, end.max(start.saturating_add(1)));
    }
    let mut t0 = 0;
    let mut t1 = 1;
    let mut any = false;
    for row in &diagram.rows {
        let Row::Bar(bar) = row else { continue };
        let end = bar.end.max(bar.start.saturating_add(1));
        if !any {
            t0 = bar.start;
            t1 = end;
            any = true;
        } else {
            t0 = t0.min(bar.start);
            t1 = t1.max(end);
        }
    }
    // A `vert` stands on the chart too, alone if it has no bars.
    for vert in &diagram.verts {
        if any {
            t0 = t0.min(vert.day);
            t1 = t1.max(vert.day);
        } else {
            (t0, t1) = (vert.day, vert.day);
            any = true;
        }
    }
    if t1 <= t0 {
        t1 = t0.saturating_add(1);
    }
    (t0, t1)
}

fn find_bar<'a>(diagram: &'a Diagram, key: &str) -> Option<(usize, &'a Bar)> {
    diagram
        .rows
        .iter()
        .enumerate()
        .find_map(|(index, row)| match row {
            Row::Bar(bar) if bar.key == key || bar.label == key => Some((index, bar)),
            _ => None,
        })
}

fn band(lines: usize, line: f32) -> f32 {
    let needed = line * lines as f32 + 4.0;
    let classic = match lines {
        3 => 44.0,
        2 => 28.0,
        _ => 16.0,
    };
    needed.max(classic)
}

fn x_of(geom: &Geom, day: i64) -> f32 {
    geom.axis_x + (day - geom.t0) as f32 * geom.day
}

fn tick_text(day: i64, origin: Option<i64>) -> String {
    match origin {
        Some(origin) => {
            let (_, _, d) = date::civil_from_days(origin.saturating_add(day));
            d.to_string()
        }
        None => day.to_string(),
    }
}

fn bar_table_cells(diagram: &Diagram, bar: &Bar, origin: i64) -> (String, String, String) {
    let fmt_day = |day: i64| {
        let (_, m, d) = date::civil_from_days(origin.saturating_add(day));
        format!("{} {d}", diagram.language.month_short(m))
    };
    if bar.milestone {
        let day = fmt_day(bar.start);
        return (day.clone(), day, "0 days".to_owned());
    }
    let start_str = fmt_day(bar.start);
    let end_day = bar.end.saturating_sub(1).max(bar.start);
    let end_str = fmt_day(end_day);
    let open = (bar.start..bar.end)
        .filter(|&d| {
            diagram
                .closed
                .binary_search(&origin.saturating_add(d))
                .is_err()
        })
        .count()
        .max(1);
    let dur = if open == 1 {
        "1 day".to_owned()
    } else {
        format!("{open} days")
    };
    (start_str, end_str, dur)
}

fn paint_dep(
    canvas: &mut Canvas,
    skin: &Skin,
    geom: &Geom,
    (from, y0_top): (&Bar, f32),
    (to, y1_top): (&Bar, f32),
    edge: LinkEdge,
    row_h: f32,
) {
    let y0 = y0_top + row_h / 2.0;
    let y1 = y1_top + row_h / 2.0;
    let bar_pad = (row_h - BAR) / 2.0;
    let from_top = y0_top + bar_pad;
    let from_bottom = from_top + BAR;
    let from_start_x = x_of(geom, from.start.clamp(geom.t0, geom.t1));
    let from_end_x = x_of(geom, from.end.clamp(geom.t0, geom.t1));
    let to_x = x_of(geom, to.start.clamp(geom.t0, geom.t1));

    // Same-row dependency: straight horizontal arrow.
    if (y1 - y0).abs() < 1.0 {
        let sx = match edge {
            LinkEdge::Start => from_start_x,
            LinkEdge::End => from_end_x,
        };
        let tx = if to.milestone { to_x - 8.0 } else { to_x };
        if tx > sx + 2.0 {
            draw_arrow(canvas, skin, (sx, y0), (tx, y1));
        }
        return;
    }

    let going_down = y1 > y0;
    let start_y = if going_down { from_bottom } else { from_top };

    // Milestone directly below/above the predecessor edge: drop straight into
    // the top or bottom vertex of the diamond.
    if to.milestone {
        let anchor_x = match edge {
            LinkEdge::Start => from_start_x,
            LinkEdge::End => from_end_x,
        };
        if (to_x - anchor_x).abs() < 1.0 {
            let tip_y = if going_down { y1 - 8.0 } else { y1 + 8.0 };
            draw_arrow(canvas, skin, (anchor_x, start_y), (to_x, tip_y));
            return;
        }
        let target_x = to_x - 8.0;
        if target_x > anchor_x + HEAD + 2.0 {
            canvas.line(
                Layer::Front,
                (anchor_x, start_y),
                (anchor_x, y1),
                skin.arrow,
            );
            draw_arrow(canvas, skin, (anchor_x, y1), (target_x, y1));
            return;
        }
    }

    let target_x = if to.milestone { to_x - 8.0 } else { to_x };
    let drop_x = match edge {
        LinkEdge::Start => {
            if from_start_x - 8.0 >= geom.axis_x + 2.0 {
                // Leave the left edge of `from`, step left by 8px, drop to `y1`,
                // then point right into `to`'s left edge.
                let x = from_start_x - 8.0;
                canvas.line(Layer::Front, (from_start_x, y0), (x, y0), skin.arrow);
                canvas.line(Layer::Front, (x, y0), (x, y1), skin.arrow);
                draw_arrow(canvas, skin, (x, y1), (target_x, y1));
                return;
            }
            // Predecessor starts right at the timeline's left edge: drop down
            // inside its left margin into `to`'s top/bottom border so the line
            // never enters the table columns.
            let x = from_start_x + 4.0;
            let to_edge_y = if going_down {
                y1_top + bar_pad
            } else {
                y1_top + bar_pad + BAR
            };
            draw_arrow(canvas, skin, (x, start_y), (x, to_edge_y));
            return;
        }
        LinkEdge::End => {
            if target_x >= from_end_x + HEAD + 4.0 {
                from_end_x
            } else {
                // Drop from slightly inside `from`'s trailing end (matching
                // PlantUML), leaving room for a clean horizontal arrowhead
                // pointing into `to`'s left edge.
                let inset = (from_end_x - from_start_x).clamp(6.0, 8.0);
                (from_end_x - inset)
                    .min(target_x - HEAD - 2.0)
                    .max(geom.axis_x + 2.0)
            }
        }
    };
    canvas.line(Layer::Front, (drop_x, start_y), (drop_x, y1), skin.arrow);
    draw_arrow(canvas, skin, (drop_x, y1), (target_x, y1));
}

fn draw_arrow(canvas: &mut Canvas, skin: &Skin, from: (f32, f32), to: (f32, f32)) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let head_len = HEAD.min(len);
    let back = (to.0 - ux * head_len, to.1 - uy * head_len);
    if len > head_len + 0.2 {
        canvas.line(Layer::Front, from, back, skin.arrow);
    }
    let (px, py) = (-uy * 3.2, ux * 3.2);
    let left = (back.0 + px, back.1 + py);
    let right = (back.0 - px, back.1 - py);
    if skin.strict {
        canvas.line(Layer::Front, left, to, skin.arrow);
        canvas.line(Layer::Front, right, to, skin.arrow);
    } else {
        canvas.polygon(
            Layer::Bars,
            &[to, left, right],
            Some(skin.arrow.color),
            Some(skin.arrow),
        );
    }
}

fn darker(color: Color) -> Color {
    let Color(r, g, b) = color;
    let scale = |channel: u8| (f32::from(channel) * 0.65).round() as u8;
    Color(scale(r), scale(g), scale(b))
}

fn block(text: &str, font: Font, family: Family, line: usize) -> Result<Block, Declined> {
    text::block(text, font, family).map_err(|reason| Declined::at(line, reason))
}
