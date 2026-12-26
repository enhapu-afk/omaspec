//! An XY chart (`xychart-beta`): bars and lines over categories or a range
//! on the x-axis, a y-axis with its range or the data's, a grid faint as
//! a chart's is. Bars of several series stand side by side in their
//! category; a line has a dot at each value. A horizontal chart is left
//! to mmdr.

use super::{Look, body, header, number, said, title, unquote, words};
use crate::Declined;
use crate::svg::{Align, Canvas, Layer, Stroke};
use crate::text::Font;

const WIDTH: f32 = 560.0;
const HEIGHT: f32 = 320.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    pub title: Option<String>,
    pub title_line: Option<usize>,
    pub x_title: Option<String>,
    /// The categories, or none for a range.
    pub categories: Vec<String>,
    pub x_range: Option<(f64, f64)>,
    pub y_title: Option<String>,
    pub y_range: Option<(f64, f64)>,
    pub series: Vec<Series>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub bar: bool,
    pub name: Option<String>,
    pub values: Vec<f64>,
    /// Zero-based line in the source.
    pub line: usize,
}

/// The chart of `source`; `None` when it is none this drawer reads.
pub fn from_mermaid(source: &str) -> Option<Diagram> {
    read(source, false)
}

/// Data lines of a Mermaid XY chart whose values lie outside its explicit
/// `y-axis` range, each with its zero-based line in `source` and message
/// (REQ-205).
pub fn out_of_range(source: &str) -> Vec<(usize, String)> {
    let Some(diagram) = read(source, true) else {
        return Vec::new();
    };
    let Some((low, high)) = diagram.y_range else {
        return Vec::new();
    };
    let mut findings = Vec::new();
    for series in &diagram.series {
        let outside: Vec<f64> = series
            .values
            .iter()
            .copied()
            .filter(|v| *v < low || *v > high)
            .collect();
        if outside.is_empty() {
            continue;
        }
        let message = match outside.as_slice() {
            [v] => format!(
                "value {} lies outside the y-axis range {} --> {} and is clipped to the plot",
                exact(*v),
                exact(low),
                exact(high),
            ),
            [a, b] => format!(
                "values {} and {} lie outside the y-axis range {} --> {} and are clipped to the plot",
                exact(*a),
                exact(*b),
                exact(low),
                exact(high),
            ),
            [a, b, c] => format!(
                "values {}, {} and {} lie outside the y-axis range {} --> {} and are clipped to the plot",
                exact(*a),
                exact(*b),
                exact(*c),
                exact(low),
                exact(high),
            ),
            many => format!(
                "values {}, {}, {} and {} more lie outside the y-axis range {} --> {} and are clipped to the plot",
                exact(many[0]),
                exact(many[1]),
                exact(many[2]),
                many.len() - 3,
                exact(low),
                exact(high),
            ),
        };
        findings.push((series.line, message));
    }
    findings
}

fn exact(v: f64) -> String {
    let v = if v == 0.0 { 0.0 } else { v };
    format!("{v}")
}

fn read(source: &str, allow_horizontal: bool) -> Option<Diagram> {
    let (title, lines) = body(source, "xychart-beta").or_else(|| body(source, "xychart"))?;
    let (title, title_line) = title.unzip();
    // `xychart-beta horizontal` is left to mmdr when drawing.
    if !allow_horizontal && header(source)?.to_ascii_lowercase().contains("horizontal") {
        return None;
    }
    let mut d = Diagram {
        title,
        title_line,
        x_title: None,
        categories: Vec::new(),
        x_range: None,
        y_title: None,
        y_range: None,
        series: Vec::new(),
    };
    for (line_no, line) in lines {
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        match word {
            "x-axis" => {
                let (axis_title, rest) = titled(rest);
                d.x_title = axis_title;
                if let Some(list) = rest.strip_prefix('[') {
                    d.categories = list
                        .strip_suffix(']')?
                        .split(',')
                        .map(|c| unquote(c.trim()))
                        .filter(|c| !c.is_empty())
                        .collect();
                } else if !rest.is_empty() {
                    d.x_range = Some(range(rest)?);
                }
            }
            "y-axis" => {
                let (axis_title, rest) = titled(rest);
                d.y_title = axis_title;
                if !rest.is_empty() {
                    d.y_range = Some(range(rest)?);
                }
            }
            "bar" | "line" => {
                let (name, rest) = titled(rest);
                let values = rest
                    .strip_prefix('[')?
                    .strip_suffix(']')?
                    .split(',')
                    .map(number)
                    .collect::<Option<Vec<f64>>>()?;
                d.series.push(Series {
                    bar: word == "bar",
                    name,
                    values,
                    line: line_no,
                });
            }
            _ => return None,
        }
    }
    (!d.series.is_empty()).then_some(d)
}

/// A title in quotes or one word before the rest, if one is.
fn titled(text: &str) -> (Option<String>, &str) {
    let text = text.trim();
    if let Some(after) = text.strip_prefix('"') {
        let mut escape = false;
        for (end, ch) in after.char_indices() {
            if escape {
                escape = false;
                continue;
            }
            if ch == '\\' {
                escape = true;
                continue;
            }
            if ch == '"' {
                return (
                    Some(crate::unescape_double_quoted(&after[..end])),
                    after[end + 1..].trim(),
                );
            }
        }
    }
    if text.starts_with('[') || text.is_empty() {
        return (None, text);
    }
    match text.split_once(char::is_whitespace) {
        Some((word, rest))
            if number(word).is_none() && (rest.trim().starts_with('[') || rest.contains("-->")) =>
        {
            (Some(word.to_owned()), rest.trim())
        }
        None if number(text).is_none() && !text.contains("-->") => (Some(text.to_owned()), ""),
        _ => (None, text),
    }
}

/// `4000 --> 11000`.
fn range(text: &str) -> Option<(f64, f64)> {
    let (low, high) = text.split_once("-->")?;
    let (low, high) = (number(low)?, number(high)?);
    (high > low && (high - low).is_finite()).then_some((low, high))
}

/// Ticks a reader takes in: steps of 1, 2 or 5 times a power of ten. Only
/// the ends where a step is too fine for numbers this large.
fn ticks(low: f64, high: f64) -> Vec<f64> {
    let rough = (high - low) / 5.0;
    if !(rough.is_finite() && rough > 0.0) {
        return vec![low, high];
    }
    let power = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .iter()
        .map(|m| m * power)
        .find(|s| *s >= rough)
        .unwrap_or(power * 10.0);
    let mut out = Vec::new();
    let mut v = (low / step).ceil() * step;
    while v <= high + step * 1e-9 {
        out.push(v);
        let next = v + step;
        if next <= v || out.len() > 20 {
            return vec![low, high];
        }
        v = next;
    }
    out
}

pub fn draw(d: &Diagram, look: &Look) -> Result<String, Declined> {
    let mut canvas = Canvas::new(&look.font_name, false);
    canvas.sketch(look.sketch);
    let family = canvas.family();
    let small = Font::new((look.size - 2.0).max(8.0), look.ink);
    let all: Vec<f64> = d
        .series
        .iter()
        .flat_map(|s| s.values.iter().copied())
        .collect();
    let (low, high) = d.y_range.unwrap_or_else(|| {
        let lo = all.iter().copied().fold(f64::MAX, f64::min).min(0.0);
        let hi = all.iter().copied().fold(f64::MIN, f64::max);
        (lo, if hi > lo { hi } else { lo + 1.0 })
    });
    let marks = ticks(low, high);
    let reach = marks
        .iter()
        .map(|v| words(&said(*v), small, family).width)
        .fold(0.0, f32::max);
    let y_title = d.y_title.as_deref().map(|t| words(t, small, family));
    let left = reach + 12.0 + y_title.as_ref().map_or(0.0, |b| b.width + 10.0);
    let top = title(
        &mut canvas,
        d.title.as_deref(),
        d.title_line,
        look,
        left + WIDTH / 2.0,
    ) + 6.0;
    let y_of = |v: f64| {
        (top + HEIGHT - ((v - low) / (high - low)) as f32 * HEIGHT).clamp(top, top + HEIGHT)
    };
    // The grid, faint, then the axes.
    canvas.begin_group(Layer::Background, crate::svg::GRID);
    let grid = Stroke::new(look.line.mix(look.ground(), 0.75), 1.0);
    for v in &marks {
        canvas.line(
            Layer::Background,
            (left, y_of(*v)),
            (left + WIDTH, y_of(*v)),
            grid,
        );
    }
    canvas.end_group(Layer::Background);
    let axis = Stroke::new(look.line, 1.0);
    canvas.line(Layer::Frames, (left, top), (left, top + HEIGHT), axis);
    canvas.line(
        Layer::Frames,
        (left, top + HEIGHT),
        (left + WIDTH, top + HEIGHT),
        axis,
    );
    for v in &marks {
        let label = words(&said(*v), small, family);
        canvas.text(
            Layer::Front,
            &label,
            (left - 6.0, y_of(*v) - label.height / 2.0),
            Align::Right,
        );
    }
    if let Some(block) = &y_title {
        canvas.text(
            Layer::Front,
            block,
            (0.0, top + HEIGHT / 2.0 - block.height / 2.0),
            Align::Left,
        );
    }
    // The categories, or the range's steps, along the x-axis.
    let count = d
        .series
        .iter()
        .map(|s| s.values.len())
        .max()
        .unwrap_or(0)
        .max(d.categories.len())
        .max(1);
    let slot = WIDTH / count as f32;
    let names: Vec<String> = match (d.categories.is_empty(), d.x_range) {
        (false, _) => d.categories.clone(),
        (true, Some((a, b))) => (0..count)
            .map(|i| said(a + (b - a) * i as f64 / (count.max(2) - 1) as f64))
            .collect(),
        _ => (1..=count).map(|i| i.to_string()).collect(),
    };
    for (i, name) in names.iter().enumerate().take(count) {
        let label = words(name, small, family);
        canvas.text(
            Layer::Front,
            &label,
            (left + slot * (i as f32 + 0.5), top + HEIGHT + 6.0),
            Align::Center,
        );
    }
    if let Some(t) = &d.x_title {
        let block = words(t, small, family);
        canvas.text(
            Layer::Front,
            &block,
            (left + WIDTH / 2.0, top + HEIGHT + 26.0),
            Align::Center,
        );
    }
    // Each series named by its kind and its name, the second without one
    // counted (`bar`, `bar-2`, `line-Sales`; docs/adr/0037), the chart
    // drawn as a whole.
    canvas.whole();
    let mut given = crate::svg::Given::default();
    let series: Vec<String> = d
        .series
        .iter()
        .map(|s| {
            let kind = if s.bar { "bar" } else { "line" };
            let name = s.name.as_deref().map_or("", crate::svg::first_line);
            given.unique(crate::svg::element(kind, name))
        })
        .collect();
    // Bars side by side, then lines over them, clipped to the plot's y-range (REQ-205).
    let bars: Vec<usize> = (0..d.series.len()).filter(|&k| d.series[k].bar).collect();
    let bar_w = slot * 0.7 / bars.len().max(1) as f32;
    let base_y = y_of(low.max(0.0).min(high));
    for (b, &k) in bars.iter().enumerate() {
        let color = look.color(k);
        canvas.part_at(super::at(&series, k), Some(d.series[k].line), |canvas| {
            for (i, &v) in d.series[k].values.iter().enumerate() {
                let x = left + slot * i as f32 + slot * 0.15 + bar_w * b as f32;
                let y1 = y_of(v.clamp(low, high));
                let height = (base_y - y1).abs();
                if height == 0.0 && !(low..=high).contains(&v) {
                    continue;
                }
                canvas.rect(
                    Layer::Frames,
                    (x, base_y.min(y1), bar_w * 0.92, height),
                    0.0,
                    Some(color),
                    None,
                );
            }
        });
    }
    for (k, line) in d.series.iter().enumerate().filter(|(_, s)| !s.bar) {
        let color = look.color(k).legible_on(look.ground(), look.ink, 3.0);
        let mut runs: Vec<Vec<(f32, f32)>> = Vec::new();
        for i in 0..line.values.len().saturating_sub(1) {
            let x0 = left + slot * (i as f32 + 0.5);
            let x1 = left + slot * ((i + 1) as f32 + 0.5);
            let Some(((ax, av), (bx, bv))) =
                clip_segment((x0, line.values[i]), (x1, line.values[i + 1]), low, high)
            else {
                continue;
            };
            let start = (ax, y_of(av));
            let end = (bx, y_of(bv));
            if let Some(run) = runs.last_mut()
                && run.last().copied() == Some(start)
            {
                run.push(end);
            } else {
                runs.push(vec![start, end]);
            }
        }
        let dots: Vec<(f32, f32)> = line
            .values
            .iter()
            .enumerate()
            .filter(|&(_, &v)| (low..=high).contains(&v))
            .map(|(i, &v)| (left + slot * (i as f32 + 0.5), y_of(v)))
            .collect();
        canvas.part_at(super::at(&series, k), Some(line.line), |canvas| {
            for run in &runs {
                canvas.polyline(Layer::Lines, run, Stroke::new(color, 2.0));
            }
            for p in &dots {
                canvas.ellipse(Layer::Lines, *p, (3.0, 3.0), Some(color), None);
            }
        });
    }
    Ok(canvas.finish(10.0, look.page))
}

/// Clips a segment from `(x0, v0)` to `(x1, v1)` against the vertical band
/// `low..=high` in data space, keeping the true slope and avoiding overflow
/// for extreme outliers (REQ-205).
fn clip_segment(
    (x0, v0): (f32, f64),
    (x1, v1): (f32, f64),
    low: f64,
    high: f64,
) -> Option<((f32, f64), (f32, f64))> {
    if (low..=high).contains(&v0) && (low..=high).contains(&v1) {
        return Some(((x0, v0), (x1, v1)));
    }
    if (v0 < low && v1 < low) || (v0 > high && v1 > high) {
        return None;
    }
    let dv = v1 - v0;
    let (t_low, t_high) = if dv.is_finite() {
        ((low - v0) / dv, (high - v0) / dv)
    } else {
        let half_dv = v1 * 0.5 - v0 * 0.5;
        (
            (low * 0.5 - v0 * 0.5) / half_dv,
            (high * 0.5 - v0 * 0.5) / half_dv,
        )
    };
    let (t_min, t_max) = if v1 > v0 {
        (t_low, t_high)
    } else {
        (t_high, t_low)
    };
    let a = t_min.max(0.0);
    let b = t_max.min(1.0);
    if a >= b {
        return None;
    }
    let p0 = if a == 0.0 {
        (x0, v0)
    } else {
        (
            x0 + (a as f32) * (x1 - x0),
            if v1 > v0 { low } else { high },
        )
    };
    let p1 = if b == 1.0 {
        (x1, v1)
    } else {
        (
            x0 + (b as f32) * (x1 - x0),
            if v1 > v0 { high } else { low },
        )
    };
    Some((p0, p1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_and_lines_are_read_with_their_axes() {
        let d = from_mermaid(
            "xychart-beta\n    title \"Sales\"\n    x-axis [jan, feb, mar]\n    y-axis \"Revenue\" 4000 --> 11000\n    bar [5000, 6000, 7500]\n    line [5000, 6000, 7500]\n",
        )
        .unwrap();
        assert_eq!(d.title.as_deref(), Some("Sales"));
        assert_eq!(d.categories, ["jan", "feb", "mar"]);
        assert_eq!(
            (d.y_title.as_deref(), d.y_range),
            (Some("Revenue"), Some((4000.0, 11000.0)))
        );
        assert!(d.series[0].bar && !d.series[1].bar);
        assert_eq!(ticks(4000.0, 11000.0), [4000.0, 6000.0, 8000.0, 10000.0]);
        // A step finer than the numbers can tell apart ends.
        assert_eq!(ticks(1e17, 1e17 + 16.0), [1e17, 1e17 + 16.0]);
        let svg = draw(&d, &Look::default()).unwrap();
        assert!(svg.contains(">feb<") && svg.contains(">10000<"), "{svg}");
        assert!(from_mermaid("xychart-beta horizontal\nbar [1, 2]\n").is_none());
        assert!(from_mermaid("xychart-beta\nbar [1, x]\n").is_none());
        // Unquoted single-word y-axis title with a range parses cleanly.
        let unquoted =
            from_mermaid("xychart-beta\n    y-axis Latency 0 --> 100\n    line [10, 20]\n")
                .unwrap();
        assert_eq!(unquoted.y_title.as_deref(), Some("Latency"));
        assert_eq!(unquoted.y_range, Some((0.0, 100.0)));
    }

    fn svg_size(svg: &str) -> (f32, f32) {
        let attr = |name: &str| -> f32 {
            let needle = format!(r#"{name}=""#);
            let start = svg.find(&needle).unwrap() + needle.len();
            let end = svg[start..].find('"').unwrap() + start;
            svg[start..end].parse().unwrap()
        };
        (attr("width"), attr("height"))
    }

    fn y_axis_span(svg: &str) -> (f32, f32) {
        let mut rest = svg;
        while let Some(pos) = rest.find("<line ") {
            rest = &rest[pos + 6..];
            let end = rest.find("/>").unwrap();
            let tag = &rest[..end];
            let attr = |name: &str| -> f32 {
                let needle = format!(r#"{name}=""#);
                let s = tag.find(&needle).unwrap() + needle.len();
                let e = tag[s..].find('"').unwrap() + s;
                tag[s..e].parse().unwrap()
            };
            let (x1, y1, x2, y2) = (attr("x1"), attr("y1"), attr("x2"), attr("y2"));
            if (x1 - x2).abs() < 0.01 && (y2 - y1).abs() > 100.0 {
                return (y1.min(y2), y1.max(y2));
            }
        }
        panic!("no y-axis line found in {svg}");
    }

    fn polyline_ys(svg: &str) -> Vec<Vec<f32>> {
        let mut out = Vec::new();
        let mut rest = svg;
        while let Some(pos) = rest.find(r#"<polyline points=""#) {
            rest = &rest[pos + 18..];
            let end = rest.find('"').unwrap();
            let ys = rest[..end]
                .split_whitespace()
                .map(|p| p.split_once(',').unwrap().1.parse::<f32>().unwrap())
                .collect();
            out.push(ys);
        }
        out
    }

    fn ellipse_ys(svg: &str) -> Vec<f32> {
        let mut out = Vec::new();
        let mut rest = svg;
        while let Some(pos) = rest.find("<ellipse ") {
            rest = &rest[pos + 9..];
            let end = rest.find("/>").unwrap();
            let tag = &rest[..end];
            let s = tag.find(r#"cy=""#).unwrap() + 4;
            let e = tag[s..].find('"').unwrap() + s;
            out.push(tag[s..e].parse().unwrap());
        }
        out
    }

    /// REQ-205: out-of-range values in an XY chart are clipped to the plot
    /// area instead of stretching the canvas past the title or axes.
    #[test]
    fn outliers_are_clipped_to_plot_area() {
        let base = from_mermaid(
            "xychart-beta\n    title \"Response\"\n    x-axis [a, b, c, d, e]\n    y-axis \"ms\" 0 --> 100\n    line [20, 32, 45, 38, 25]\n",
        )
        .unwrap();
        let high = from_mermaid(
            "xychart-beta\n    title \"Response\"\n    x-axis [a, b, c, d, e]\n    y-axis \"ms\" 0 --> 100\n    line [20, 320, 45, 38, 25]\n",
        )
        .unwrap();
        let both = from_mermaid(
            "xychart-beta\n    title \"Response\"\n    x-axis [a, b, c, d, e]\n    y-axis \"ms\" 0 --> 100\n    line [20, -50, 320, 100, 25]\n",
        )
        .unwrap();
        let extreme = from_mermaid(
            "xychart-beta\n    title \"Response\"\n    x-axis [a, b, c, d, e]\n    y-axis \"ms\" 0 --> 100\n    line [-1e308, 1e308, 50, 1e40, -1e40]\n",
        )
        .unwrap();

        let look = Look::default();
        let base_svg = draw(&base, &look).unwrap();
        let high_svg = draw(&high, &look).unwrap();
        let both_svg = draw(&both, &look).unwrap();
        let extreme_svg = draw(&extreme, &look).unwrap();

        assert_eq!(svg_size(&high_svg), svg_size(&base_svg));
        assert_eq!(svg_size(&both_svg), svg_size(&base_svg));
        assert_eq!(svg_size(&extreme_svg), svg_size(&base_svg));

        let (plot_top, plot_bottom) = y_axis_span(&high_svg);
        let runs = polyline_ys(&high_svg);
        // The spike leaves and re-enters the top border as two separate runs.
        assert_eq!(runs.len(), 2, "expected 2 clipped runs, got {runs:?}");
        for run in &runs {
            for &y in run {
                assert!(
                    y >= plot_top - 0.02 && y <= plot_bottom + 0.02,
                    "polyline y={y} escaped plot [{plot_top}, {plot_bottom}]"
                );
            }
        }
        // Only the 4 in-range points draw dots; the clipped 320 gets none.
        let dots = ellipse_ys(&high_svg);
        assert_eq!(dots.len(), 4, "expected 4 in-range dots, got {dots:?}");
        for &y in &dots {
            assert!(
                y >= plot_top - 0.02 && y <= plot_bottom + 0.02,
                "dot y={y} escaped plot [{plot_top}, {plot_bottom}]"
            );
        }

        // Direct jump from below low (-50) to above high (320) stays within plot.
        for run in polyline_ys(&both_svg) {
            for y in run {
                assert!(y >= plot_top - 0.02 && y <= plot_bottom + 0.02);
            }
        }
        assert_eq!(ellipse_ys(&both_svg).len(), 3); // 20, 100, 25

        // Bars are also clipped to [plot_top, plot_bottom] without growing canvas.
        let bar_base = from_mermaid(
            "xychart-beta\n    title \"Load\"\n    x-axis [a, b, c]\n    y-axis \"ms\" 0 --> 100\n    bar [20, 32, 45]\n",
        )
        .unwrap();
        let bar_high = from_mermaid(
            "xychart-beta\n    title \"Load\"\n    x-axis [a, b, c]\n    y-axis \"ms\" 0 --> 100\n    bar [20, 320, -50]\n",
        )
        .unwrap();
        let bar_base_svg = draw(&bar_base, &look).unwrap();
        let bar_high_svg = draw(&bar_high, &look).unwrap();
        assert_eq!(svg_size(&bar_high_svg), svg_size(&bar_base_svg));
        // Only 2 bars drawn (20 and clamped 320); -50 below 0..100 is omitted.
        assert_eq!(bar_high_svg.matches("<rect ").count(), 2, "{bar_high_svg}");

        // Hand-drawn look stays the same size too.
        let sketch = Look {
            sketch: true,
            ..Look::default()
        };
        assert_eq!(
            svg_size(&draw(&high, &sketch).unwrap()),
            svg_size(&draw(&base, &sketch).unwrap())
        );
    }

    #[test]
    fn out_of_range_reports_data_lines() {
        let ok = "xychart-beta\n    y-axis 0 --> 100\n    line [0, 32, 100]\n";
        assert!(out_of_range(ok).is_empty());

        let auto = "xychart-beta\n    line [0, 320, 1000]\n";
        assert!(out_of_range(auto).is_empty());

        let one = "%%{init:\n  {\"theme\": \"default\"}\n}%%\nxychart-beta\n    title \"T\"\n    y-axis 0 --> 100\n    line [20, 320, 40]\n";
        let found = out_of_range(one);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, 6);
        assert!(
            found[0].1.contains("320") && found[0].1.contains("0 --> 100"),
            "{}",
            found[0].1
        );

        let many = "xychart-beta horizontal\n    y-axis 0 --> 100\n    bar [-5, 10, 100.001]\n    line [-1, 101, 200, 300]\n";
        let found = out_of_range(many);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].0, 2);
        assert!(found[0].1.contains("-5") && found[0].1.contains("100.001"));
        assert_eq!(found[1].0, 3);
        assert!(found[1].1.contains("1 more"));
    }
}
