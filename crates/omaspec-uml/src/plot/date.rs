//! ISO dates (`YYYY-MM-DD`) on a chart's horizontal axis: strict calendar
//! parsing, chronological ranges and calendar-aligned ticks.

use super::Axis;
use super::read::MOST_TICKS;
use crate::gantt::date::{checked, civil_from_days, days_from_civil, format};

/// Parses a strict ISO calendar date `YYYY-MM-DD` into days since 1970-01-01.
///
/// Returns:
/// - `Ok(Some(days))` for a valid calendar date,
/// - `Ok(None)` when `text` is not shaped like `YYYY-MM-DD`,
/// - `Err(())` when `text` has the `YYYY-MM-DD` shape but is not a real
///   calendar date (for instance `2024-02-30` or `2023-02-29`).
pub(super) fn parse_iso(text: &str) -> Result<Option<f64>, ()> {
    let text = text.trim();
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return Ok(None);
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
    {
        return Ok(None);
    }
    let y: i32 = text[0..4].parse().map_err(|_| ())?;
    let m: u32 = text[5..7].parse().map_err(|_| ())?;
    let d: u32 = text[8..10].parse().map_err(|_| ())?;
    checked(y, m, d).map(|days| Some(days as f64)).ok_or(())
}

/// Formats a day count as `YYYY-MM-DD`.
pub(super) fn format_day(days: f64) -> String {
    format(days.round() as i64)
}

/// The chronological range for date values when no explicit `h-axis` range
/// was written: snapped to clean calendar boundaries around `[min, max]` so
/// data points sit clearly inside the plot without crowding the axes.
pub(super) fn range_of(values: &[f64]) -> (f64, f64) {
    let Some(least) = values.iter().copied().reduce(f64::min) else {
        return (0.0, 365.0);
    };
    let most = values.iter().copied().reduce(f64::max).unwrap_or(least);
    let span = most - least;
    if span <= 0.0 {
        return (least - 1.0, least + 1.0);
    }
    if span >= 730.0 {
        let (y0, _, _) = civil_from_days(least.floor() as i64);
        let (y1, m1, d1) = civil_from_days(most.ceil() as i64);
        let low = days_from_civil(y0, 1, 1) as f64;
        let end_year = if m1 == 1 && d1 == 1 { y1 } else { y1 + 1 };
        let high = days_from_civil(end_year, 1, 1) as f64;
        if high > low {
            return (low, high);
        }
    }
    if span >= 60.0 {
        let (y0, m0, _) = civil_from_days(least.floor() as i64);
        let (y1, m1, d1) = civil_from_days(most.ceil() as i64);
        let low = days_from_civil(y0, m0, 1) as f64;
        let (ey, em) = if d1 == 1 {
            (y1, m1)
        } else if m1 == 12 {
            (y1 + 1, 1)
        } else {
            (y1, m1 + 1)
        };
        let high = days_from_civil(ey, em, 1) as f64;
        if high > low {
            return (low, high);
        }
    }
    let pad = (span * 0.05).ceil().max(1.0);
    (least - pad, most + pad)
}

/// Calendar-aligned ticks on a date axis from `low` to `high`.
pub(super) fn ticks(axis: &Axis, low: f64, high: f64) -> Vec<(f64, String)> {
    if !axis.ticks.is_empty() {
        return axis
            .ticks
            .iter()
            .filter(|(value, _)| (low..=high).contains(value))
            .cloned()
            .collect();
    }
    if let Some(step) = axis
        .spacing
        .filter(|step| (high - low) / step <= MOST_TICKS)
    {
        let mut out = Vec::new();
        for at in 0.. {
            let value = low + at as f64 * step;
            if value > high + step * 1e-9 || at as f64 > MOST_TICKS {
                break;
            }
            out.push((value, format_day(value)));
        }
        return out;
    }
    let span = high - low;
    if span >= 730.0 {
        let yearly = year_ticks(low, high);
        if yearly.len() >= 3 {
            return yearly;
        }
    }
    if span >= 60.0 {
        let monthly = month_ticks(low, high);
        if monthly.len() >= 3 {
            return monthly;
        }
    }
    day_ticks(low, high)
}

fn year_ticks(low: f64, high: f64) -> Vec<(f64, String)> {
    let (y0, _, _) = civil_from_days(low.floor() as i64);
    let (y1, _, _) = civil_from_days(high.ceil() as i64);
    let span_years = (y1 - y0).max(1);
    let step = [1, 2, 5, 10, 20, 25, 50, 100, 200, 500, 1000]
        .into_iter()
        .find(|&s| span_years / s <= 9)
        .unwrap_or(1000);
    let first = (y0.div_euclid(step)) * step;
    let mut out = Vec::new();
    let mut y = first;
    while y <= y1 + step {
        let day = days_from_civil(y, 1, 1) as f64;
        if day >= low - 1e-6 && day <= high + 1e-6 {
            out.push((day, format!("{y:04}")));
        }
        if out.len() as f64 >= MOST_TICKS {
            break;
        }
        y += step;
    }
    out
}

fn month_ticks(low: f64, high: f64) -> Vec<(f64, String)> {
    let (y0, m0, _) = civil_from_days(low.floor() as i64);
    let (y1, m1, _) = civil_from_days(high.ceil() as i64);
    let start_m = i64::from(y0) * 12 + i64::from(m0 - 1);
    let end_m = i64::from(y1) * 12 + i64::from(m1 - 1);
    let span_months = (end_m - start_m).max(1);
    let step: i64 = [1, 2, 3, 6, 12]
        .into_iter()
        .find(|&s| span_months / s <= 7)
        .unwrap_or(12);
    let first = start_m.div_euclid(step) * step;
    let mut out = Vec::new();
    let mut total = first;
    while total <= end_m + step {
        let y = total.div_euclid(12) as i32;
        let m = (total.rem_euclid(12) + 1) as u32;
        let day = days_from_civil(y, m, 1) as f64;
        if day >= low - 1e-6 && day <= high + 1e-6 {
            let label = if step == 12 {
                format!("{y:04}")
            } else {
                format!("{y:04}-{m:02}")
            };
            out.push((day, label));
        }
        if out.len() as f64 >= MOST_TICKS {
            break;
        }
        total += step;
    }
    out
}

fn day_ticks(low: f64, high: f64) -> Vec<(f64, String)> {
    let start = low.ceil() as i64;
    let end = high.floor() as i64;
    let span = (end - start).max(1);
    let step: i64 = [1, 2, 5, 7, 10, 14, 15, 30]
        .into_iter()
        .find(|&s| span / s <= 5)
        .unwrap_or(((span + 4) / 5).max(1));
    let mut out = Vec::new();
    let mut day = start;
    while day <= end {
        out.push((day as f64, format(day)));
        if out.len() as f64 >= MOST_TICKS {
            break;
        }
        day += step;
    }
    if out.len() < 2 {
        out.clear();
        out.push((low, format_day(low)));
        if high > low {
            out.push((high, format_day(high)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_strict_iso_dates_and_rejects_impossible_ones() {
        assert_eq!(parse_iso("1970-01-01"), Ok(Some(0.0)));
        assert_eq!(parse_iso("2024-02-29"), Ok(Some(19_782.0)));
        assert_eq!(format_day(19_782.0), "2024-02-29");
        assert!(parse_iso("1960-06-15").unwrap().is_some());
        assert!(parse_iso("2023-02-29").is_err());
        assert!(parse_iso("2024-02-30").is_err());
        assert!(parse_iso("2024-13-01").is_err());
        assert!(parse_iso("2024-00-10").is_err());
        assert_eq!(parse_iso("2024"), Ok(None));
        assert_eq!(parse_iso("42.5"), Ok(None));
        assert_eq!(parse_iso("Q1"), Ok(None));
        assert_eq!(parse_iso("2024-7-5"), Ok(None));
    }

    #[test]
    fn generates_clean_ticks_across_years_months_and_days() {
        let d = |s: &str| parse_iso(s).unwrap().unwrap();
        let (low, high) = range_of(&[d("1984-07-20"), d("2024-07-07")]);
        assert_eq!(format_day(low), "1984-01-01");
        assert_eq!(format_day(high), "2025-01-01");
        let labels: Vec<String> = ticks(&Axis::default(), low, high)
            .into_iter()
            .map(|t| t.1)
            .collect();
        assert_eq!(
            labels,
            [
                "1985", "1990", "1995", "2000", "2005", "2010", "2015", "2020", "2025"
            ]
        );

        let (low, high) = range_of(&[d("2025-01-10"), d("2025-08-20")]);
        let labels: Vec<String> = ticks(&Axis::default(), low, high)
            .into_iter()
            .map(|t| t.1)
            .collect();
        assert_eq!(
            labels,
            ["2025-01", "2025-03", "2025-05", "2025-07", "2025-09"]
        );

        let (low, high) = range_of(&[d("2026-03-01"), d("2026-03-10")]);
        let labels: Vec<String> = ticks(&Axis::default(), low, high)
            .into_iter()
            .map(|t| t.1)
            .collect();
        assert!(labels.len() >= 4 && labels.len() <= 7, "{labels:?}");
        assert!(labels[0].len() == 10, "{labels:?}");

        // Single date pads ±1 day cleanly.
        let (low, high) = range_of(&[d("2024-07-07")]);
        assert_eq!(
            (format_day(low), format_day(high)),
            ("2024-07-06".into(), "2024-07-08".into())
        );
    }

    /// REQ-232 (plantuml/plantuml#3158): bulleted `scatter` items with ISO
    /// dates place points chronologically along the x-axis, format narrow
    /// y-axis ticks cleanly without duplicate rounded labels, and draw no
    /// bogus 1970-01-01 zero axis.
    #[test]
    fn high_jump_bulleted_date_scatter_plots_chronologically() {
        let source = "\
@startchart
title Women's high jump world record progression
v-axis 2.06 --> 2.1
scatter
  * 1984-07-20 : 2.07
  * 1986-05-25 : 2.07
  * 1986-05-31 : 2.08
  * 1987-08-30 : 2.09
  * 2024-07-07 : 2.10
@endchart
";
        let svg = crate::render(source).unwrap();
        let circles: Vec<(f32, f32)> = svg
            .split("<ellipse")
            .skip(1)
            .map(|el| {
                let attr = |name: &str| -> f32 {
                    let at = el.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
                    el[at..].split('"').next().unwrap().parse().unwrap()
                };
                (attr("cx"), attr("cy"))
            })
            .collect();
        assert_eq!(
            circles.len(),
            5,
            "expected five scatter markers: {circles:?}"
        );
        // Strictly chronological from left to right.
        for pair in circles.windows(2) {
            assert!(
                pair[1].0 > pair[0].0,
                "points must increase in x: {circles:?}"
            );
        }
        // 1986-05-25 and 1986-05-31 are 6 days apart; 1987-08-30 to 2024-07-07 is ~37 years.
        let six_days = circles[2].0 - circles[1].0;
        let three_years = circles[3].0 - circles[0].0;
        let thirty_seven_years = circles[4].0 - circles[3].0;
        assert!(six_days < 2.0, "6 days should be tiny: {six_days}");
        assert!(
            thirty_seven_years > three_years * 10.0,
            "37-year gap ({thirty_seven_years}) must dwarf 3-year span ({three_years})"
        );
        // Clean calendar ticks and distinct narrow y-axis labels (no duplicate 2.08).
        for tick in [
            ">1985<", ">2000<", ">2025<", ">2.06<", ">2.068<", ">2.076<", ">2.084<", ">2.092<",
            ">2.1<",
        ] {
            assert!(svg.contains(tick), "missing tick {tick} in {svg}");
        }
    }

    /// REQ-232: `h-axis [YYYY-MM-DD, ...]` places `line`, `scatter`, `area`,
    /// and `bar` series chronologically rather than evenly spaced, and supports
    /// explicit `h-axis DATE --> DATE`, bracketed date points, date
    /// annotations, pre-1970 ranges without a 1970 zero line, and `labels`.
    #[test]
    fn date_axes_support_categories_ranges_annotations_and_labels() {
        let cat_dates = "\
@startchart
h-axis [1984-07-20, 1986-05-25, 2024-07-07]
v-axis 2.06 --> 2.1
line \"Record\" [2.07, 2.07, 2.10] labels
annotation \"Early\" at (1986-05-25, 2.07) <<arrow>>
@endchart
";
        let svg = crate::render(cat_dates).unwrap();
        // Extract polyline points and confirm 1986->2024 is >15x wider than 1984->1986.
        let poly = svg.split("<polyline points=\"").nth(1).unwrap();
        let pts: Vec<(f32, f32)> = poly
            .split('"')
            .next()
            .unwrap()
            .split_whitespace()
            .map(|p| {
                let (x, y) = p.split_once(',').unwrap();
                (x.parse().unwrap(), y.parse().unwrap())
            })
            .collect();
        assert_eq!(pts.len(), 3, "{pts:?}");
        let d01 = pts[1].0 - pts[0].0;
        let d12 = pts[2].0 - pts[1].0;
        assert!(
            d12 > d01 * 15.0,
            "date category spacing must be chronological, not equal: {pts:?}"
        );
        assert!(svg.contains(">Early<") && svg.contains(">2.1<"));

        // Explicit date range + bracketed date points + pre-1970 span (no 1970 zero line).
        let pre1970 = "\
@startchart
h-axis \"Date\" 1960-01-01 --> 1980-01-01
v-axis 0 --> 10
scatter \"Hits\" [(1965-06-15, 3), (1975-06-15, 7)] labels
@endchart
";
        let svg = crate::render(pre1970).unwrap();
        assert!(svg.contains(">1960<") && svg.contains(">1970<") && svg.contains(">1980<"));
        // Verify no vertical zero-axis line was drawn at 1970-01-01 (day 0):
        // only the left y-axis (x1 == x2 == x0) runs the full plot height.
        let vertical_full_lines = svg
            .split("<line ")
            .skip(1)
            .filter(|tag| {
                let attr = |name: &str| -> f32 {
                    let at = tag.find(&format!("{name}=\"")).unwrap() + name.len() + 2;
                    tag[at..].split('"').next().unwrap().parse().unwrap()
                };
                (attr("x1") - attr("x2")).abs() < 0.5 && (attr("y2") - attr("y1")).abs() > 250.0
            })
            .count();
        assert_eq!(
            vertical_full_lines, 1,
            "date axis crossing 1970-01-01 must not draw a bogus zero axis line"
        );
        // Verify labels sit near their actual scatter markers (not stacked at center).
        let label_xs: Vec<f32> = ["3", "7"]
            .into_iter()
            .map(|val| {
                let needle = format!(">{val}</tspan>");
                let end = svg.find(&needle).unwrap();
                let open = svg[..end].rfind("<tspan ").unwrap();
                let tag = &svg[open..end];
                let s = tag.find("x=\"").unwrap() + 3;
                let e = tag[s..].find('"').unwrap() + s;
                tag[s..e].parse().unwrap()
            })
            .collect();
        assert!(
            (label_xs[1] - label_xs[0]).abs() > 150.0,
            "scatter labels must follow their points' x positions: {label_xs:?}"
        );

        // Date categories with bars and areas render cleanly too.
        let bars = "\
@startchart
h-axis [2024-01-01, 2024-01-02, 2024-01-10]
v-axis 0 --> 40
bar [10, 20, 30] #3498db
area [5, 10, 15]
@endchart
";
        let svg = crate::render(bars).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"));

        // Numeric bulleted scatter without explicit h-axis works too.
        let numeric = "\
@startchart
scatter \"Samples\"
  * 1 : 2
  * 5 : 8
@endchart
";
        assert!(crate::render(numeric).is_ok());

        // Invalid calendar dates, mixed dates/numbers, reversed date ranges,
        // out-of-range dates, and empty scatter are refused on their line.
        for (body, line) in [
            ("scatter\n  * 2024-02-30 : 2.07", 2),
            ("scatter\n  * 1984-07-20 : 2.07\n  * 42 : 2.08", 3),
            ("h-axis 2025-01-01 --> 1984-01-01", 1),
            (
                "h-axis 1984-01-01 --> 2000-01-01\nscatter\n  * 2024-07-07 : 2.10",
                2,
            ),
            ("h-axis 0 --> 10\nscatter\n  * 1984-07-20 : 2.07", 2),
            ("v-axis 1984-01-01 --> 2025-01-01", 1),
            ("scatter", 1),
            ("h-axis [2024-01-01, 2024-02-01]\nline [1, 2, 3]", 2),
            ("h-axis 2024-01-01 --> 2024-01-03 spacing 0.5", 1),
            (
                "h-axis [Q1, Q2] ticks [2024-01-01:\"Start\"]\nbar [1, 2]",
                1,
            ),
        ] {
            let src = format!("@startchart\n{body}\n@endchart\n");
            let why = crate::render(&src).unwrap_err();
            assert!(why.refused, "{body}: {why:?}");
            assert_eq!(why.line, Some(line), "{body}: {why:?}");
        }
        // Conflicting categories + range on the same h-axis is declined cleanly.
        let both = crate::render(
            "@startchart\nh-axis [2024-01-01, 2024-06-01] 2024-01-01 --> 2024-12-31\nline [1, 2]\n@endchart\n",
        )
        .unwrap_err();
        assert_eq!(both.line, Some(1), "{both:?}");

        // Grouped bars on Jan-1/1st-of-month dates keep full non-zero width on all 6 bars.
        let grouped_bars = "\
@startchart
h-axis [2024-01-01, 2024-06-01, 2025-01-01]
v-axis 0 --> 100
bar \"A\" [40, 60, 80] #FF0000
bar \"B\" [50, 70, 90] #0000FF
@endchart
";
        let svg = crate::render(grouped_bars).unwrap();
        for color in ["#FF0000", "#0000FF"] {
            let widths: Vec<f32> = svg
                .split("<rect")
                .skip(1)
                .filter(|r| r.contains(&format!("fill=\"{color}\"")))
                .map(|r| {
                    let at = r.find(" width=\"").unwrap() + 8;
                    r[at..].split('"').next().unwrap().parse().unwrap()
                })
                .collect();
            assert_eq!(widths.len(), 3, "{color}: {widths:?}");
            assert!(
                widths.iter().all(|&w| w > 2.0),
                "grouped date bars at axis ends must keep positive width: {color} {widths:?}"
            );
        }

        // Out-of-range annotation on explicit date range stays clamped (no million-px canvas).
        let clamped_note = "\
@startchart
h-axis 2024-01-01 --> 2024-01-10
v-axis 0 --> 10
scatter [(2024-01-02, 4), (2024-01-08, 7)]
annotation \"Far\" at (2099-01-01, 5) <<arrow>>
@endchart
";
        let svg = crate::render(clamped_note).unwrap();
        let w_at = svg.find("width=\"").unwrap() + 7;
        let svg_w: f32 = svg[w_at..].split('"').next().unwrap().parse().unwrap();
        assert!(
            svg_w < 1500.0 && !svg.contains("NaN") && !svg.contains("inf"),
            "svg_w={svg_w}"
        );

        // Single huge point (|x| >= 2^53) renders cleanly with no NaN.
        let huge_pt = "@startchart\nscatter\n  * 1e20 : 5\n@endchart\n";
        let svg = crate::render(huge_pt).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{svg}");

        // Fine y-axis steps (`0.015` and `1e-7`) produce distinct tick labels.
        let fine = "@startchart\nv-axis 0 --> 0.075\nscatter\n  * 1 : 0.03\n@endchart\n";
        let svg = crate::render(fine).unwrap();
        for tick in [">0<", ">0.015<", ">0.03<", ">0.045<", ">0.06<", ">0.075<"] {
            assert!(svg.contains(tick), "missing {tick} in {svg}");
        }
        let tiny = "@startchart\nv-axis 0 --> 1e-7\nscatter\n  * 1 : 5e-8\n@endchart\n";
        let svg = crate::render(tiny).unwrap();
        assert!(
            svg.contains("e-8") || svg.contains("e-7"),
            "tiny ticks must not collapse to 0: {svg}"
        );
    }
}
