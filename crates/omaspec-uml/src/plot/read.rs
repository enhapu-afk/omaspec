//! A chart's lines read: the axes, the series, the layout's few words, and
//! the frame's lines around them. A number no chart can draw (`Infinity`,
//! `NaN`, `1e999`) and an axis that runs nowhere or backwards are mistakes
//! on their lines, which PlantUML refuses too; a line Omaspec does not
//! read is left to the Java PlantUML.

use super::date;
use super::{Annotation, Axis, Diagram, Kind, Place, Series, Side, Values};
use crate::common::Frame;
use crate::source::Line;
use crate::style::{Element, Prop};
use crate::{Declined, color};

/// What `<style>` reaches in a chart.
pub(super) const STYLE: &[Element] = &[
    Element::new(
        &["document", "chartDiagram"],
        "Chart",
        &[Prop::BackGroundColor, Prop::FontColor, Prop::FontSize],
    ),
    Element::new(
        &["document", "chartDiagram", "bar"],
        "ChartBar",
        &[Prop::BackGroundColor, Prop::LineColor, Prop::LineThickness],
    )
    .own(&[(Prop::BarWidth, "ChartBarWidth")]),
    Element::new(
        &["document", "chartDiagram", "line"],
        "ChartLine",
        &[Prop::LineColor, Prop::LineThickness],
    ),
    Element::new(
        &["document", "chartDiagram", "area"],
        "ChartArea",
        &[Prop::BackGroundColor, Prop::LineColor, Prop::LineThickness],
    ),
    Element::new(
        &["document", "chartDiagram", "scatter"],
        "ChartScatter",
        &[],
    )
    .own(&[
        (Prop::MarkerShape, "ChartScatterMarkerShape"),
        (Prop::MarkerSize, "ChartScatterMarkerSize"),
        (Prop::MarkerColor, "ChartScatterMarkerColor"),
    ]),
    Element::new(
        &["document", "chartDiagram", "axis"],
        "ChartAxis",
        &[
            Prop::LineColor,
            Prop::LineThickness,
            Prop::FontColor,
            Prop::FontSize,
        ],
    ),
    Element::new(
        &["document", "chartDiagram", "grid"],
        "ChartGrid",
        &[Prop::LineColor, Prop::LineThickness],
    ),
    Element::new(
        &["document", "chartDiagram", "legend"],
        "ChartLegend",
        &[
            Prop::BackGroundColor,
            Prop::LineColor,
            Prop::FontColor,
            Prop::FontSize,
        ],
    )
    .own(&[
        (Prop::Padding, "ChartLegendPadding"),
        (Prop::Margin, "ChartLegendMargin"),
    ]),
    Element::new(
        &["document", "chartDiagram", "annotation"],
        "ChartAnnotation",
        &[Prop::LineColor, Prop::FontColor, Prop::FontSize],
    ),
    // A series by its class (`<<highlights>>` under `.highlights { … }`).
    Element::new(
        &["document", "chartDiagram", "series"],
        "ChartSeries",
        &[Prop::BackGroundColor, Prop::LineColor, Prop::LineThickness],
    )
    .own(&[
        (Prop::MarkerShape, "ChartSeriesMarkerShape"),
        (Prop::MarkerSize, "ChartSeriesMarkerSize"),
        (Prop::MarkerColor, "ChartSeriesMarkerColor"),
    ])
    .varied(),
];

/// The most ticks an axis takes: a `spacing` finer than this is a mistake.
pub(super) const MOST_TICKS: f64 = 200.0;

/// Reads the chart in `lines`.
pub fn parse(lines: &[Line]) -> Result<Diagram, Declined> {
    let first = lines.first().map_or(0, |line| line.no);
    let mut d = Diagram {
        h: Axis {
            line: first,
            ..Axis::default()
        },
        v: Axis {
            line: first,
            ..Axis::default()
        },
        v2: None,
        series: Vec::new(),
        horizontal: false,
        stacked: false,
        legend: None,
        annotations: Vec::new(),
        frame: Frame::styled(STYLE),
        swapped_axes: None,
    };
    let mut series_dates: Vec<Option<bool>> = Vec::new();
    let mut written_axes: (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
    let mut at = 0;
    while at < lines.len() {
        let Line { text, .. } = lines[at];
        // `legend right` places the chart's legend; a legend block of the
        // frame's runs on to `endlegend`, before another legend opens.
        if let Some(side) = legend_side(text)
            && !opens_block(&lines[at + 1..])
        {
            d.legend = Some(side);
            at += 1;
            continue;
        }
        if let Some(next) = d.frame.line(lines, at)? {
            at = next;
            continue;
        }
        at = statement(&mut d, &mut series_dates, &mut written_axes, lines, at)?;
    }
    check(&mut d, &series_dates, written_axes)?;
    Ok(d)
}

/// Whether `endlegend` closes a legend opened before `rest`: it comes
/// before the next line that opens a legend.
fn opens_block(rest: &[Line]) -> bool {
    for line in rest {
        let words: String = line.text.split_whitespace().collect();
        if words.eq_ignore_ascii_case("endlegend") {
            return true;
        }
        let first = line.text.split_whitespace().next().unwrap_or("");
        if first.eq_ignore_ascii_case("legend") {
            return false;
        }
    }
    false
}

/// `legend left|right|top|bottom` on its own.
fn legend_side(text: &str) -> Option<Side> {
    let mut words = text.split_whitespace();
    if !words.next()?.eq_ignore_ascii_case("legend") {
        return None;
    }
    let side = match words.next()?.to_ascii_lowercase().as_str() {
        "left" => Side::Left,
        "right" => Side::Right,
        "top" => Side::Top,
        "bottom" => Side::Bottom,
        _ => return None,
    };
    words.next().is_none().then_some(side)
}

fn statement(
    d: &mut Diagram,
    series_dates: &mut Vec<Option<bool>>,
    written_axes: &mut (Vec<usize>, Vec<usize>),
    lines: &[Line],
    at: usize,
) -> Result<usize, Declined> {
    let Line { no, text, .. } = lines[at];
    let (word, rest) = text
        .split_once(char::is_whitespace)
        .map_or((text, ""), |(word, rest)| (word, rest.trim()));
    let word = word.to_ascii_lowercase();
    let kind = match word.as_str() {
        "h-axis" => {
            let parsed = axis(rest, no)?;
            if !parsed.categories.is_empty()
                && parsed.range.is_none()
                && parsed.ticks.is_empty()
                && parsed.spacing.is_none()
            {
                written_axes.0.push(no);
            }
            d.h = parsed;
            return Ok(at + 1);
        }
        "v-axis" => {
            let parsed = axis(rest, no)?;
            if parsed.categories.is_empty()
                && (parsed.range.is_some() || !parsed.ticks.is_empty() || parsed.spacing.is_some())
            {
                written_axes.1.push(no);
            }
            d.v = parsed;
            return Ok(at + 1);
        }
        "v2-axis" => {
            d.v2 = Some(axis(rest, no)?);
            return Ok(at + 1);
        }
        "stackmode" => {
            d.stacked = match rest.to_ascii_lowercase().as_str() {
                "stacked" => true,
                "grouped" => false,
                _ => return Err(unread(text, no)),
            };
            return Ok(at + 1);
        }
        "orientation" => {
            d.horizontal = match rest.to_ascii_lowercase().as_str() {
                "horizontal" => true,
                "vertical" => false,
                _ => return Err(unread(text, no)),
            };
            return Ok(at + 1);
        }
        "annotation" => {
            let note = annotation(rest, no)?;
            d.annotations.push(note);
            return Ok(at + 1);
        }
        "bar" => Kind::Bar,
        "line" => Kind::Line,
        "area" => Kind::Area,
        "scatter" => Kind::Scatter,
        _ => return Err(unread(text, no)),
    };
    let (series, is_date, next) = series(kind, rest, lines, at)?;
    d.series.push(series);
    series_dates.push(is_date);
    Ok(next)
}

fn unread(text: &str, no: usize) -> Declined {
    Declined::at(
        no,
        format!("`{text}` is no line of a chart Omaspec reads yet"),
    )
}

/// A piece of a line: words in quotes, a list in brackets, a class in
/// `<<…>>`, a place in parentheses, a color after `#`, or a word.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Token<'a> {
    Quoted(&'a str),
    List(&'a str),
    Class(&'a str),
    Paren(&'a str),
    Color(&'a str),
    Word(&'a str),
}

fn tokens(text: &str, no: usize) -> Result<Vec<Token<'_>>, Declined> {
    let mut out = Vec::new();
    let mut rest = text.trim_start();
    // The end of a run that opens with `open` and closes with `close`,
    // quotes inside it kept whole.
    let closing = |text: &str, close: char| -> Option<usize> {
        let mut quoted = false;
        for (at, c) in text.char_indices() {
            match c {
                '"' => quoted = !quoted,
                c if c == close && !quoted => return Some(at),
                _ => {}
            }
        }
        None
    };
    let unclosed = |what: &str| Declined::refused(no, format!("this {what} is not closed"));
    while !rest.is_empty() {
        let (token, used) = if let Some(after) = rest.strip_prefix('"') {
            let end = after.find('"').ok_or_else(|| unclosed("quote"))?;
            (Token::Quoted(&after[..end]), end + 2)
        } else if let Some(after) = rest.strip_prefix("<<") {
            let end = after.find(">>").ok_or_else(|| unclosed("`<<`"))?;
            (Token::Class(after[..end].trim()), end + 4)
        } else if let Some(after) = rest.strip_prefix('[') {
            let end = closing(after, ']').ok_or_else(|| unclosed("`[`"))?;
            (Token::List(&after[..end]), end + 2)
        } else if let Some(after) = rest.strip_prefix('(') {
            let end = closing(after, ')').ok_or_else(|| unclosed("`(`"))?;
            (Token::Paren(&after[..end]), end + 2)
        } else if let Some(after) = rest.strip_prefix('#') {
            let end = after.find(char::is_whitespace).unwrap_or(after.len());
            (Token::Color(&after[..end]), end + 1)
        } else {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let word = &rest[..end];
            // `0-->100` is three words.
            match word.find("-->") {
                Some(0) => (Token::Word("-->"), 3),
                Some(at) => (Token::Word(&word[..at]), at),
                None => (Token::Word(word), end),
            }
        };
        out.push(token);
        rest = rest[used.min(rest.len())..].trim_start();
    }
    Ok(out)
}

/// A number a chart can draw; any other is a mistake on the line.
fn number(text: &str, no: usize) -> Result<f64, Declined> {
    let text = text.trim();
    match text.parse::<f64>() {
        Ok(value) if value.is_finite() => Ok(value),
        Ok(_) => Err(Declined::refused(
            no,
            format!("`{text}` is no number a chart can draw"),
        )),
        Err(_) => Err(Declined::refused(no, format!("`{text}` is no number"))),
    }
}

/// An x-coordinate: either an ISO calendar date `YYYY-MM-DD` (returning
/// `(days, true)`) or a finite number (returning `(value, false)`).
fn x_value(text: &str, no: usize) -> Result<(f64, bool), Declined> {
    let text = text.trim();
    match date::parse_iso(text) {
        Ok(Some(days)) => Ok((days, true)),
        Err(()) => Err(Declined::refused(
            no,
            format!("`{text}` is no calendar date"),
        )),
        Ok(None) => number(text, no).map(|v| (v, false)),
    }
}

/// Text without the quotes around it.
fn unquoted(text: &str) -> &str {
    let text = text.trim();
    text.strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .unwrap_or(text)
}

/// The items of a list, split at the commas outside quotes.
fn items(list: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut quoted, mut depth) = (0, false, 0);
    for (at, c) in list.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth -= 1,
            ',' if !quoted && depth == 0 => {
                out.push(list[start..at].trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    out.push(list[start..].trim());
    out.retain(|item| !item.is_empty());
    out
}

fn axis(rest: &str, no: usize) -> Result<Axis, Declined> {
    let mut axis = Axis {
        line: no,
        ..Axis::default()
    };
    let mut range_dates: Option<bool> = None;
    let mut ticks_dates: Option<bool> = None;
    let tokens = tokens(rest, no)?;
    let mut at = 0;
    let wrong = || Declined::at(no, format!("`{rest}` is no axis Omaspec reads yet"));
    while at < tokens.len() {
        match tokens[at] {
            Token::Quoted(title)
                if axis.title.is_none() && tokens.get(at + 1) != Some(&Token::Word("-->")) =>
            {
                axis.title = Some(title.to_owned());
            }
            Token::List(list) if axis.categories.is_empty() && axis.range.is_none() => {
                axis.categories = items(list)
                    .into_iter()
                    .map(|item| unquoted(item).to_owned())
                    .collect();
            }
            Token::Word(low_word) | Token::Quoted(low_word)
                if tokens.get(at + 1) == Some(&Token::Word("-->"))
                    && axis.categories.is_empty()
                    && axis.range.is_none() =>
            {
                let Some(Token::Word(high_word) | Token::Quoted(high_word)) = tokens.get(at + 2)
                else {
                    return Err(wrong());
                };
                let (low, low_is_date) = x_value(low_word, no)?;
                let (high, high_is_date) = x_value(high_word, no)?;
                if low_is_date != high_is_date {
                    return Err(Declined::refused(
                        no,
                        format!(
                            "`{low_word} --> {high_word}`: both ends of a date axis must be dates `YYYY-MM-DD`"
                        ),
                    ));
                }
                if low >= high {
                    let (a, b) = if low_is_date {
                        (date::format_day(low), date::format_day(high))
                    } else {
                        (low.to_string(), high.to_string())
                    };
                    return Err(Declined::refused(
                        no,
                        format!("`{a} --> {b}`: an axis runs from a lower value to a higher one"),
                    ));
                }
                if !(high - low).is_finite() {
                    return Err(Declined::refused(
                        no,
                        "this axis runs too far for a chart to draw",
                    ));
                }
                axis.range = Some((low, high));
                range_dates = Some(low_is_date);
                at += 2;
            }
            Token::Word(word) => match word.to_ascii_lowercase().as_str() {
                "spacing" => {
                    let Some(Token::Word(step)) = tokens.get(at + 1) else {
                        return Err(wrong());
                    };
                    let step = number(step, no)?;
                    if step <= 0.0 {
                        return Err(Declined::refused(
                            no,
                            format!("`spacing {step}`: ticks are a step apart that is more than 0"),
                        ));
                    }
                    axis.spacing = Some(step);
                    at += 1;
                }
                "ticks" => {
                    let Some(Token::List(list)) = tokens.get(at + 1) else {
                        return Err(wrong());
                    };
                    let (parsed, are_dates) = ticks(list, no)?;
                    axis.ticks = parsed;
                    ticks_dates = are_dates;
                    at += 1;
                }
                "label-top" => axis.label_top = true,
                "label-right" => axis.label_right = true,
                "grid" => axis.grid = true,
                _ => return Err(wrong()),
            },
            _ => return Err(wrong()),
        }
        at += 1;
    }
    if let (Some(r), Some(t)) = (range_dates, ticks_dates)
        && r != t
    {
        return Err(Declined::refused(
            no,
            "an axis's ticks must match its range: both dates `YYYY-MM-DD` or both numbers",
        ));
    }
    axis.dates = range_dates.or(ticks_dates).unwrap_or(false);
    let has_time = axis
        .range
        .is_some_and(|(lo, hi)| lo.fract() != 0.0 || hi.fract() != 0.0)
        || axis.ticks.iter().any(|(v, _)| v.fract() != 0.0);
    if axis.dates
        && !has_time
        && let Some(step) = axis.spacing
        && step < 1.0
    {
        return Err(Declined::refused(
            no,
            format!("`spacing {step}` on a date axis must be at least 1 day"),
        ));
    }
    if let (Some((low, high)), Some(step)) = (axis.range, axis.spacing)
        && (high - low) / step > MOST_TICKS
    {
        return Err(Declined::refused(
            no,
            format!("`spacing {step}` sets more ticks than an axis can show"),
        ));
    }
    Ok(axis)
}

type ParsedTicks = (Vec<(f64, String)>, Option<bool>);

/// `[0:"Poor", 50:"Average"]` or `[2026-12-28T07:00:00:"07:00 Start"]`.
fn ticks(list: &str, no: usize) -> Result<ParsedTicks, Declined> {
    let mut out = Vec::new();
    let mut is_date: Option<bool> = None;
    for item in items(list) {
        let Some(at) = last_colon_outside_quotes(item) else {
            return Err(Declined::refused(
                no,
                format!("`{item}`: a tick is a value, `:` and its words"),
            ));
        };
        let (value, words) = (&item[..at], &item[at + 1..]);
        let (val, item_date) = x_value(unquoted(value), no)?;
        if let Some(prev) = is_date
            && prev != item_date
        {
            return Err(Declined::refused(
                no,
                "all ticks on an axis must be dates `YYYY-MM-DD` or all numbers, not both",
            ));
        }
        is_date = Some(item_date);
        out.push((val, unquoted(words).to_owned()));
    }
    Ok((out, is_date))
}

fn last_colon_outside_quotes(text: &str) -> Option<usize> {
    let mut quoted = false;
    let mut split_at = None;
    for (at, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ':' if !quoted => split_at = Some(at),
            _ => {}
        }
    }
    split_at
}

fn series(
    kind: Kind,
    rest: &str,
    lines: &[Line],
    at: usize,
) -> Result<(Series, Option<bool>, usize), Declined> {
    let no = lines[at].no;
    let mut series = Series {
        kind,
        name: None,
        values: Values::Each(Vec::new()),
        color: None,
        v2: false,
        class: None,
        labels: false,
        line: no,
    };
    let mut valued = false;
    let mut x_dates: Option<bool> = None;
    for token in tokens(rest, no)? {
        match token {
            Token::Quoted(name) if series.name.is_none() => series.name = Some(name.to_owned()),
            Token::List(list) if !valued => {
                let (vals, is_date) = values(list, no)?;
                series.values = vals;
                x_dates = is_date;
                valued = true;
            }
            Token::Color(name) => {
                series.color = Some(
                    color::parse(&format!("#{name}"))
                        .map_err(|why| Declined::at(no, why))?
                        .ok_or_else(|| {
                            Declined::at(no, format!("`#{name}`: a series needs a color it shows"))
                        })?,
                );
            }
            Token::Class(class) if series.class.is_none() => {
                series.class = Some(class.to_ascii_lowercase());
            }
            Token::Word(word) if word.eq_ignore_ascii_case("v2") => series.v2 = true,
            Token::Word(word) if word.eq_ignore_ascii_case("labels") => series.labels = true,
            _ => {
                return Err(Declined::at(
                    no,
                    format!("`{rest}` is no {} Omaspec reads yet", kind.keyword()),
                ));
            }
        }
    }
    let mut next = at + 1;
    if !valued && matches!(kind, Kind::Scatter | Kind::Line) {
        let mut points = Vec::new();
        while let Some(line) = lines.get(next) {
            let Some((x, y, item_date)) = bullet_point(line.text, line.no)? else {
                break;
            };
            if let Some(prev) = x_dates
                && prev != item_date
            {
                return Err(Declined::refused(
                    line.no,
                    "all x values must be dates `YYYY-MM-DD` or all numbers, not both",
                ));
            }
            x_dates = Some(item_date);
            points.push((x, y));
            next += 1;
        }
        if !points.is_empty() {
            series.values = Values::Points(points);
            valued = true;
        }
    }
    if !valued {
        return Err(Declined::refused(
            no,
            format!("a {} needs its values in brackets", kind.keyword()),
        ));
    }
    Ok((series, x_dates, next))
}

/// `* 1984-07-20 : 2.07`, `* 2026-12-28T07:20:47 : 42.5`, or `* 1.5 : 3.2`
/// under a `scatter` or `line`.
fn bullet_point(text: &str, no: usize) -> Result<Option<(f64, f64, bool)>, Declined> {
    let Some(rest) = text.strip_prefix('*') else {
        return Ok(None);
    };
    if rest.starts_with('*') {
        return Err(Declined::refused(
            no,
            format!("`{text}` is no point `* x : y`"),
        ));
    }
    // Reject a bare timestamp like `* 2026-12-28T07:20:47` (missing `: y`)
    // before splitting on the last `:` outside quotes.
    if date::parse_iso(unquoted(rest)).is_ok_and(|d| d.is_some()) {
        return Err(Declined::refused(
            no,
            format!("`{text}`: a point is `* x : y`"),
        ));
    }
    let Some(at) = last_colon_outside_quotes(rest) else {
        return Err(Declined::refused(
            no,
            format!("`{text}`: a point is `* x : y`"),
        ));
    };
    let (x, y) = (&rest[..at], &rest[at + 1..]);
    // Do not split a malformed bare timestamp like `* 2026-12-28T07:20:60`
    // into `x = 2026-12-28T07:20` and `y = 60`.
    let tight_colon = !x.ends_with(char::is_whitespace) && !y.starts_with(char::is_whitespace);
    let trimmed_x = x.trim();
    if tight_colon
        && !trimmed_x.starts_with('"')
        && trimmed_x.len() == 16
        && date::parse_iso(trimmed_x).is_ok_and(|d| d.is_some())
    {
        return Err(Declined::refused(
            no,
            format!("`{text}`: a point is `* x : y`"),
        ));
    }
    let (x, is_date) = x_value(unquoted(x), no)?;
    let y = number(y, no)?;
    Ok(Some((x, y, is_date)))
}

/// `45, 62, 58`, or points `(1, 2), (3, 4)` / `(1984-07-20, 2.07)`.
fn values(list: &str, no: usize) -> Result<(Values, Option<bool>), Declined> {
    let items = items(list);
    if items.first().is_some_and(|item| item.starts_with('(')) {
        let mut points = Vec::with_capacity(items.len());
        let mut is_date: Option<bool> = None;
        for item in items {
            let pair = item
                .strip_prefix('(')
                .and_then(|i| i.strip_suffix(')'))
                .and_then(|i| i.split_once(','))
                .ok_or_else(|| Declined::refused(no, format!("`{item}` is no point `(x, y)`")))?;
            let (x, item_date) = x_value(unquoted(pair.0), no)?;
            if let Some(prev) = is_date
                && prev != item_date
            {
                return Err(Declined::refused(
                    no,
                    "all x values must be dates `YYYY-MM-DD` or all numbers, not both",
                ));
            }
            is_date = Some(item_date);
            points.push((x, number(pair.1, no)?));
        }
        return Ok((Values::Points(points), is_date));
    }
    items
        .into_iter()
        .map(|item| number(item, no))
        .collect::<Result<Vec<_>, _>>()
        .map(|vals| (Values::Each(vals), None))
}

/// `"text" at (x, y) <<arrow>>`; `x` a category of the chart, or a number.
fn annotation(rest: &str, no: usize) -> Result<Annotation, Declined> {
    let wrong = || {
        Declined::at(
            no,
            format!("`annotation {rest}` is no annotation Omaspec reads yet"),
        )
    };
    let tokens = tokens(rest, no)?;
    let (Some(Token::Quoted(text)), Some(Token::Word(at)), Some(Token::Paren(place))) =
        (tokens.first(), tokens.get(1), tokens.get(2))
    else {
        return Err(wrong());
    };
    if !at.eq_ignore_ascii_case("at") {
        return Err(wrong());
    }
    let arrow = match tokens.get(3) {
        None => false,
        Some(Token::Class(class)) if class.eq_ignore_ascii_case("arrow") => true,
        Some(_) => return Err(wrong()),
    };
    if tokens.len() > 4 {
        return Err(wrong());
    }
    let (x, y) = place
        .rsplit_once(',')
        .ok_or_else(|| Declined::refused(no, format!("`({place})` is no place `(x, y)`")))?;
    Ok(Annotation {
        text: (*text).to_owned(),
        // A category or a number, once the chart is read.
        at: Place::Named(unquoted(x).to_owned()),
        value: number(y, no)?,
        arrow,
        line: no,
    })
}

/// What the lines say together: date axes and point series agree, date
/// categories promote to chronological positions, annotations resolve to
/// their category, date or number, and points on an explicit range stay
/// within it.
fn check(
    d: &mut Diagram,
    series_dates: &[Option<bool>],
    written_axes: (Vec<usize>, Vec<usize>),
) -> Result<(), Declined> {
    // REQ-244: on `orientation horizontal`, categories belong on `v-axis` and
    // the value range on `h-axis`. When the writer put categories on `h-axis`
    // and/or a numeric range/ticks/spacing on `v-axis`, swap them automatically
    // so the chart draws properly and record the written axis lines for `lint`.
    if d.horizontal {
        let h_is_cat = !d.h.categories.is_empty()
            && d.h.range.is_none()
            && d.h.ticks.is_empty()
            && d.h.spacing.is_none();
        let v_is_val = d.v.categories.is_empty()
            && (d.v.range.is_some() || !d.v.ticks.is_empty() || d.v.spacing.is_some());
        let h_is_empty = d.h.categories.is_empty()
            && d.h.range.is_none()
            && d.h.ticks.is_empty()
            && d.h.spacing.is_none();
        let v_is_empty = d.v.categories.is_empty()
            && d.v.range.is_none()
            && d.v.ticks.is_empty()
            && d.v.spacing.is_none();
        if (h_is_cat && (v_is_val || v_is_empty)) || (h_is_empty && v_is_val) {
            std::mem::swap(&mut d.h, &mut d.v);
            d.swapped_axes = Some(written_axes);
        }
    }
    if d.v.dates {
        return Err(Declined::refused(
            d.v.line,
            "dates `YYYY-MM-DD` are supported on the h-axis, not on the v-axis",
        ));
    }
    if let Some(v2) = &d.v2
        && v2.dates
    {
        return Err(Declined::refused(
            v2.line,
            "dates `YYYY-MM-DD` are supported on the h-axis, not on the v2-axis",
        ));
    }
    if d.horizontal && d.h.dates {
        return Err(Declined::at(
            d.h.line,
            "dates on a horizontal chart are not supported yet",
        ));
    }

    let has_points = d
        .series
        .iter()
        .find(|s| matches!(s.values, Values::Points(_)));

    // Validate point series first, before promoting `h-axis [dates]` categories.
    if let Some(first) = has_points {
        let line = first.line;
        if d.horizontal {
            return Err(Declined::at(
                line,
                "points on a horizontal chart are not supported yet",
            ));
        }
        if let Some(each) = d
            .series
            .iter()
            .find(|s| matches!(s.values, Values::Each(_)))
        {
            return Err(Declined::refused(
                each.line,
                "all series give points `(x, y)`, or all give values, not some of each",
            ));
        }
        if let Some(bar) = d
            .series
            .iter()
            .find(|s| matches!(s.kind, Kind::Bar | Kind::Area))
        {
            return Err(Declined::refused(
                bar.line,
                "points `(x, y)` are for a line or a scatter",
            ));
        }
        if !d.h.categories.is_empty() {
            return Err(Declined::refused(
                line,
                "points `(x, y)` stand on an h-axis with a range, not categories",
            ));
        }
        let mut points_are_dates: Option<bool> = None;
        for (series, &is_date) in d.series.iter().zip(series_dates) {
            let Some(is_date) = is_date else { continue };
            if let Some(prev) = points_are_dates
                && prev != is_date
            {
                return Err(Declined::refused(
                    series.line,
                    "all series must use dates `YYYY-MM-DD` or all numbers on the h-axis, not both",
                ));
            }
            points_are_dates = Some(is_date);
        }
        if let Some(is_date) = points_are_dates {
            if (d.h.range.is_some() || !d.h.ticks.is_empty()) && d.h.dates != is_date {
                let why = if is_date {
                    "this series uses dates on a numeric h-axis"
                } else {
                    "this series uses numbers on a date h-axis"
                };
                return Err(Declined::refused(line, why));
            }
            if is_date {
                d.h.dates = true;
            }
        }
        if let Some((low, high)) = d.h.range {
            for series in &d.series {
                if let Values::Points(points) = &series.values
                    && let Some((x, _)) = points.iter().find(|(x, _)| *x < low || *x > high)
                {
                    let (xs, ls, hs) = if d.h.dates {
                        (
                            date::format_day(*x),
                            date::format_day(low),
                            date::format_day(high),
                        )
                    } else {
                        (x.to_string(), low.to_string(), high.to_string())
                    };
                    return Err(Declined::refused(
                        series.line,
                        format!("{xs} lies outside the h-axis, which runs from {ls} to {hs}"),
                    ));
                }
            }
        }
    } else if !d.horizontal && !d.h.categories.is_empty() && d.h.range.is_none() {
        // When every entry in `h-axis [...]` is shaped like an ISO date
        // `YYYY-MM-DD`, place them chronologically on a real date scale
        // instead of equally spaced category slots.
        let parsed: Vec<Result<Option<f64>, ()>> =
            d.h.categories.iter().map(|c| date::parse_iso(c)).collect();
        let all_date_shaped = parsed.iter().all(|r| !matches!(r, Ok(None)));
        if all_date_shaped {
            let mut days = Vec::with_capacity(parsed.len());
            for (cat, res) in d.h.categories.iter().zip(parsed) {
                match res {
                    Ok(Some(day)) => days.push(day),
                    Err(()) => {
                        return Err(Declined::refused(
                            d.h.line,
                            format!("`{cat}` is no calendar date"),
                        ));
                    }
                    Ok(None) => unreachable!(),
                }
            }
            for series in &d.series {
                if let Values::Each(vals) = &series.values
                    && vals.len() > days.len()
                {
                    return Err(Declined::refused(
                        series.line,
                        format!(
                            "{} values given, but h-axis lists only {} dates",
                            vals.len(),
                            days.len()
                        ),
                    ));
                }
            }
            if !d.h.ticks.is_empty() && !d.h.dates {
                return Err(Declined::refused(
                    d.h.line,
                    "ticks on a date h-axis must use dates `YYYY-MM-DD`",
                ));
            }
            d.h.dates = true;
            d.h.date_places = days;
            d.h.categories.clear();
        } else if d.h.dates {
            return Err(Declined::refused(
                d.h.line,
                "date ticks cannot stand on a category h-axis",
            ));
        }
    }
    let has_time =
        d.h.range
            .is_some_and(|(lo, hi)| lo.fract() != 0.0 || hi.fract() != 0.0)
            || d.h.ticks.iter().any(|(v, _)| v.fract() != 0.0)
            || d.h.date_places.iter().any(|v| v.fract() != 0.0)
            || d.series.iter().any(|s| match &s.values {
                Values::Points(pts) => pts.iter().any(|(x, _)| x.fract() != 0.0),
                Values::Each(_) => false,
            });
    if d.h.dates
        && !has_time
        && let Some(step) = d.h.spacing
        && step < 1.0
    {
        return Err(Declined::refused(
            d.h.line,
            format!("`spacing {step}` on a date axis must be at least 1 day"),
        ));
    }

    let categories = if d.horizontal {
        &d.v.categories
    } else {
        &d.h.categories
    };
    for note in &mut d.annotations {
        if let Place::Named(x) = &note.at {
            if !d.horizontal && d.h.dates {
                note.at = match date::parse_iso(x) {
                    Ok(Some(day)) => Place::At(day),
                    Err(()) => {
                        return Err(Declined::refused(
                            note.line,
                            format!("`{x}` is no calendar date"),
                        ));
                    }
                    Ok(None) => {
                        return Err(Declined::refused(
                            note.line,
                            format!("`{x}` is no date `YYYY-MM-DD` on this date axis"),
                        ));
                    }
                };
            } else {
                note.at = match categories.iter().position(|c| c == x) {
                    Some(index) => Place::Category(index),
                    None => Place::At(number(x, note.line).map_err(|_| {
                        Declined::refused(
                            note.line,
                            format!("`{x}` is no category of the chart, nor a number"),
                        )
                    })?),
                };
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::body;

    fn read(text: &str) -> Result<Diagram, Declined> {
        let source = format!("@startchart\n{text}\n@endchart\n");
        let (_, lines) = body(&source).unwrap();
        parse(&lines)
    }

    #[test]
    fn a_chart_reads_its_axes_and_series() {
        let d = read(
            "title Quarters\nh-axis \"Quarter\" [Q1, Q2, Q3]\nv-axis \"Revenue\" 0 --> 100 spacing 25 label-top grid\nv2-axis 0-->50\nstackMode stacked\nbar \"Sales\" [45, 62, 58] #3498db labels\nline <<trend>> \"Share\" [15, 20, 18] v2\nlegend bottom\nannotation \"Peak\" at (Q2, 62) <<arrow>>",
        )
        .unwrap();
        assert_eq!(d.h.title.as_deref(), Some("Quarter"));
        assert_eq!(d.h.categories, ["Q1", "Q2", "Q3"]);
        assert_eq!(
            (d.v.range, d.v.spacing, d.v.label_top, d.v.grid),
            (Some((0.0, 100.0)), Some(25.0), true, true)
        );
        assert_eq!(d.v2.as_ref().unwrap().range, Some((0.0, 50.0)));
        assert!(d.stacked && d.legend == Some(Side::Bottom));
        let (sales, share) = (&d.series[0], &d.series[1]);
        assert_eq!(sales.values, Values::Each(vec![45.0, 62.0, 58.0]));
        assert!(sales.labels && sales.color.is_some() && !sales.v2);
        assert_eq!(
            (share.kind, share.class.as_deref(), share.v2),
            (Kind::Line, Some("trend"), true)
        );
        assert_eq!(d.annotations[0].at, Place::Category(1));
        assert!(d.annotations[0].arrow && d.annotations[0].value == 62.0);
        assert!(d.frame.title.is_some());
    }

    /// plantuml/plantuml#3030 and #3031: a number no chart draws and an
    /// axis that runs nowhere or backwards hang or fail the Java PlantUML;
    /// here each is a mistake on its line.
    #[test]
    fn what_hangs_the_java_plantuml_is_a_mistake_on_its_line() {
        for (text, line) in [
            ("h-axis [A, B]\nbar [Infinity]", 2),
            ("bar [NaN, 1]", 1),
            ("bar [1e999]", 1),
            ("v-axis 5 --> 5\nline [5, 6]", 1),
            ("v-axis 10 --> 0", 1),
            ("v-axis 0 --> 10 spacing 0", 1),
            ("v-axis 0 --> 1000 spacing 0.001", 1),
            ("h-axis [A]\nannotation \"x\" at (A, Infinity)", 2),
        ] {
            let why = read(text).unwrap_err();
            assert!(why.refused, "{text}: {why:?}");
            assert_eq!(why.line, Some(line), "{text}: {why:?}");
        }
    }

    #[test]
    fn points_stand_on_a_range() {
        let d = read(
            "h-axis \"t\" -10 --> 10 spacing 2 label-right\nline \"Path\" [(-10,0), (2,10)]\nscatter [(1, 12)] #e74c3c",
        )
        .unwrap();
        assert_eq!(
            d.series[0].values,
            Values::Points(vec![(-10.0, 0.0), (2.0, 10.0)])
        );
        assert!(d.h.label_right);
        for text in [
            "h-axis [A, B]\nline [(1, 2)]",
            "h-axis 0 --> 10\nline [(1, 2)]\nline [3]",
            "h-axis 0 --> 10\nbar [(1, 2)]",
            "h-axis 0 --> 10\nscatter [(11, 2)]",
        ] {
            assert!(read(text).unwrap_err().refused, "{text}");
        }
    }

    /// An annotation finds its category however the lines are ordered; a
    /// legend at a side stays the chart's though a legend block follows.
    #[test]
    fn the_order_of_the_lines_changes_nothing() {
        let d = read("annotation \"Peak\" at (Q2, 62)\nh-axis [Q1, Q2]\nbar [1, 62]").unwrap();
        assert_eq!(d.annotations[0].at, Place::Category(1));
        let d =
            read("annotation \"x\" at (B, 1)\nv-axis [A, B]\norientation horizontal\nbar [1, 2]")
                .unwrap();
        assert_eq!(d.annotations[0].at, Place::Category(1));
        let why = read("h-axis [A]\nannotation \"x\" at (Z, 1)").unwrap_err();
        assert!(why.refused && why.reason.contains("no category"), "{why:?}");
        let d = read("legend right\nbar \"A\" [1]\nlegend\n  note\nendlegend").unwrap();
        assert_eq!(d.legend, Some(Side::Right));
        assert_eq!(d.series.len(), 1);
        assert!(d.frame.legend.is_some());
    }

    #[test]
    fn a_line_it_does_not_read_is_left_to_the_java_plantuml() {
        let why = read("bar [1, 2]\nbubble [3]").unwrap_err();
        assert!(!why.refused && why.line == Some(2), "{why:?}");
        // A legend block is the frame's.
        let d = read("bar [1]\nlegend right\n  words\nendlegend").unwrap();
        assert!(d.legend.is_none() && d.frame.legend.is_some());
    }
}
