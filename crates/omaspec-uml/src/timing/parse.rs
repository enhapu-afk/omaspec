//! From the body's lines to a [`Diagram`]. A line the parser does not
//! understand declines the whole diagram, naming that line.
//!
//! `@` moves a cursor. A state written before any `@` is the row's initial
//! state. `Name@time` and `@time` are absolute, `@+time` is relative to the
//! cursor (or to the row's last state, in a `@Name` block).

use super::time::{self, TimeKind};
use super::{
    Clock, Constraint, Diagram, Highlight, Mark, Message, Note, Row, RowKind, State, StateKind,
};
use crate::Declined;
use crate::color::{self, Color};
use crate::common::{Frame, block_text, keyword, snippet, squeezed_eq};
use crate::source::Line;

/// Whether these `@startuml` lines are a timing diagram: one of them
/// declares a row as `robust`, `concise`, `clock`, `binary` or `analog`
/// (optionally preceded by `compact`, and not as `rectangle`). The word has
/// to be followed by a name, so `clock -> server` stays a message and
/// `Analog : on` a state.
pub fn is_timing(lines: &[Line]) -> bool {
    lines.iter().any(|line| {
        let text = keyword(line.text, "compact").unwrap_or(line.text);
        ["robust", "concise", "clock", "binary", "analog"]
            .iter()
            .filter_map(|word| keyword(text, word))
            .any(declares_row)
    })
}

/// Whether `rest`, after a row's word, starts like a declaration: a quoted
/// label, or a name followed by nothing, a word, a color, a stereotype or
/// `{`.
fn declares_row(rest: &str) -> bool {
    if rest.starts_with('"') {
        return true;
    }
    let Some((_, after)) = ident(rest) else {
        return false;
    };
    after.is_empty()
        || after.starts_with(|c: char| c.is_alphabetic() || matches!(c, '#' | '{' | '"'))
        || (after.starts_with("<<") && !after.starts_with("<<-"))
}

pub fn parse(lines: &[Line]) -> Result<Diagram, Declined> {
    let mut builder = Builder::new();
    let mut at = 0;
    while at < lines.len() {
        if let Some(next) = builder.frame.line(lines, at)? {
            at = next;
            continue;
        }
        at = builder.line(lines, at)?;
    }
    builder.finish()
}

struct Builder {
    rows: Vec<Row>,
    /// Last timed state of each row.
    last: Vec<Option<f64>>,
    messages: Vec<Message>,
    constraints: Vec<Constraint>,
    highlights: Vec<Highlight>,
    notes: Vec<Note>,
    anchors: Vec<(String, f64)>,
    visited: Vec<f64>,
    cursor: f64,
    /// Period of the active clock when the cursor was placed via `@clk*N`,
    /// so `@+N` advances by `N` periods of that clock.
    clock_period: Option<f64>,
    /// Set by a global `@time`, so a later `Name is` lands on the cursor
    /// instead of in the preamble.
    timed: bool,
    focus: Option<String>,
    hide_axis: bool,
    manual_axis: bool,
    compact: bool,
    scale: Option<(f64, f64)>,
    time_kind: TimeKind,
    date_format: Option<String>,
    frame: Frame,
}

enum At {
    Time(TimeExpr),
    Focus(String),
}

enum TimeExpr {
    Abs(f64, TimeKind),
    Rel {
        delta: f64,
        scaled: bool,
    },
    RelClock {
        name: String,
        count: f64,
    },
    Anchor {
        name: String,
        delta: f64,
    },
    Clock {
        name: String,
        count: f64,
        delta: f64,
    },
}

struct End {
    name: String,
    time: Option<TimeExpr>,
}

enum ParsedState {
    Single(String),
    Simultaneous(Vec<String>),
    HighZ,
    Unknown,
    Hidden,
}

impl Builder {
    fn new() -> Self {
        Self {
            rows: Vec::new(),
            last: Vec::new(),
            messages: Vec::new(),
            constraints: Vec::new(),
            highlights: Vec::new(),
            notes: Vec::new(),
            anchors: Vec::new(),
            visited: Vec::new(),
            cursor: 0.0,
            clock_period: None,
            timed: false,
            focus: None,
            hide_axis: false,
            manual_axis: false,
            compact: false,
            scale: None,
            time_kind: TimeKind::Number,
            date_format: None,
            frame: Frame::styled(super::skin::ELEMENTS),
        }
    }

    fn line(&mut self, lines: &[Line], at: usize) -> Result<usize, Declined> {
        let Line { no, text, .. } = lines[at];
        self.banned(text, no)?;
        if let Some(rest) = keyword(text, "note") {
            return self.note(lines, at, rest);
        }
        self.statement(text, no)?;
        Ok(at + 1)
    }

    fn banned(&self, text: &str, no: usize) -> Result<(), Declined> {
        if text.contains("<<") {
            return Err(fail(no, "stereotypes are not supported yet"));
        }
        if text.to_ascii_lowercase().contains("pixels height") {
            return Err(fail(no, "an analog pixel height is not supported yet"));
        }
        Ok(())
    }

    fn statement(&mut self, text: &str, no: usize) -> Result<(), Declined> {
        if let Some(rest) = keyword(text, "mode") {
            if rest.eq_ignore_ascii_case("compact") {
                self.compact = true;
                for row in &mut self.rows {
                    row.compact = true;
                }
                return Ok(());
            }
            return Err(fail(
                no,
                format!("`{}` is not supported yet", snippet(text)),
            ));
        }
        if let Some(rest) = keyword(text, "use") {
            return self.use_clause(rest, text, no);
        }
        if let Some(rest) = keyword(text, "manual") {
            if is_time_axis(rest) {
                self.manual_axis = true;
                return Ok(());
            }
            return Err(fail(
                no,
                format!("`{}` is not supported yet", snippet(text)),
            ));
        }
        if let Some(rest) = keyword(text, "highlight") {
            return self.highlight(rest, no);
        }
        if let Some(rest) = keyword(text, "hide") {
            if is_time_axis(rest) {
                self.hide_axis = true;
                return Ok(());
            }
            return Err(fail(
                no,
                format!("`{}` is not supported yet", snippet(text)),
            ));
        }
        if let Some(rest) = keyword(text, "scale") {
            self.scale = Some(parse_scale(rest, no)?);
            return Ok(());
        }
        if text.contains("<->") {
            return self.constraint(text, no);
        }
        if text.starts_with('@') {
            return self.at_line(text, no);
        }
        if self.participant(text, no)? {
            return Ok(());
        }
        if self.try_ticks(text, no)? {
            return Ok(());
        }
        if text.contains("->") {
            return self.message(text, no);
        }
        if self.try_has(text, no)? || self.try_state(text, no)? {
            return Ok(());
        }
        Err(fail(
            no,
            format!("`{}` is not supported yet", snippet(text)),
        ))
    }

    fn use_clause(&mut self, rest: &str, full: &str, no: usize) -> Result<(), Declined> {
        let Some(rest) = keyword(rest, "date").and_then(|r| keyword(r, "format")) else {
            return Err(fail(
                no,
                format!("`{}` is not supported yet", snippet(full)),
            ));
        };
        let fmt = if rest.starts_with('"') {
            let (val, tail) = quoted(rest, no)?;
            if !tail.is_empty() {
                return Err(fail(
                    no,
                    format!("`{}` is not supported yet", snippet(tail)),
                ));
            }
            val
        } else if let Some(inner) = rest.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
            inner.to_owned()
        } else {
            rest.trim().to_owned()
        };
        if fmt.is_empty() {
            return Err(fail(no, "`use date format` needs a format pattern"));
        }
        self.date_format = Some(fmt);
        Ok(())
    }

    fn at_line(&mut self, text: &str, no: usize) -> Result<(), Declined> {
        let fmt = self.date_format.clone();
        let (at, rest) = split_at(text, fmt.as_deref(), no)?;
        match at {
            At::Focus(name) => {
                self.row_index(&name, no)?;
                self.focus = Some(name);
                if rest.is_empty() {
                    return Ok(());
                }
                self.focused_state(rest, no)
            }
            At::Time(expr) => {
                let (time, step) =
                    self.resolve_with_step(expr, self.cursor, self.clock_period, no)?;
                self.cursor = time;
                self.clock_period = step;
                self.timed = true;
                self.visit(time);
                if let Some(rest) = keyword(rest, "as") {
                    let rest = rest
                        .strip_prefix(':')
                        .ok_or_else(|| fail(no, "an anchor needs `:`"))?;
                    let (name, rest) =
                        ident(rest).ok_or_else(|| fail(no, "an anchor needs a name"))?;
                    if !rest.is_empty() {
                        return Err(fail(
                            no,
                            format!("`{}` is not supported yet", snippet(rest)),
                        ));
                    }
                    if self.anchors.iter().any(|(got, _)| got == &name) {
                        return Err(fail(no, format!("anchor `{name}` is already there")));
                    }
                    self.anchors.push((name, time));
                    return Ok(());
                }
                // A global time leaves a `@Name` block.
                self.focus = None;
                if rest.is_empty() {
                    return Ok(());
                }
                self.statement(rest, no)
            }
        }
    }

    fn focused_state(&mut self, text: &str, no: usize) -> Result<(), Declined> {
        let key = self
            .focus
            .clone()
            .ok_or_else(|| fail(no, "a state needs a participant"))?;
        let fmt = self.date_format.clone();
        let (expr, rest) = loose_time(text, fmt.as_deref(), no)?;
        let rest = keyword(rest, "is")
            .ok_or_else(|| fail(no, format!("`{}` is not supported yet", snippet(text))))?;
        let base = self.last_of(&key).unwrap_or(0.0);
        let (time, step) = self.resolve_with_step(expr, base, self.clock_period, no)?;
        self.clock_period = step;
        self.visit(time);
        self.add_state(&key, time, rest, no)
    }

    fn participant(&mut self, text: &str, no: usize) -> Result<bool, Declined> {
        let (mut row_compact, text) = match keyword(text, "compact") {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let Some((kind, mut rest)) = row_kind(text) else {
            return Ok(false);
        };
        let mut label = None;
        if rest.starts_with('"') {
            let (value, next) = quoted(rest, no)?;
            label = Some(value);
            rest = next;
        } else if let Some((word, next)) = ident(rest)
            && !matches!(
                word.to_ascii_lowercase().as_str(),
                "between" | "as" | "with" | "mode" | "compact"
            )
        {
            label = Some(word);
            rest = next;
        }
        let mut analog = None;
        if let Some(next) = keyword(rest, "between") {
            if kind != RowKind::Analog {
                return Err(fail(no, "`between` is only for an analog row"));
            }
            let (low, next) = number(next, no)?;
            let next = keyword(next, "and").ok_or_else(|| fail(no, "`between` needs `and`"))?;
            let (high, next) = number(next, no)?;
            analog = Some((low, high));
            rest = next;
        }
        let mut key = None;
        if let Some(next) = keyword(rest, "as") {
            let (name, next) = ident(next).ok_or_else(|| fail(no, "`as` needs a name"))?;
            key = Some(name);
            rest = next;
        }
        let mut period = None;
        let mut pulse = None;
        let mut offset = 0.0;
        if let Some(next) = keyword(rest, "with") {
            if kind != RowKind::Clock {
                return Err(fail(no, "only a clock has `with period`"));
            }
            rest = next;
        }
        let mut fill = None;
        while !rest.is_empty() {
            if let Some(next) = keyword(rest, "period") {
                if period.is_some() {
                    return Err(fail(no, "`period` is already set"));
                }
                let (value, next) = number(next, no)?;
                period = Some(value);
                rest = next;
            } else if let Some(next) = keyword(rest, "pulse") {
                if pulse.is_some() {
                    return Err(fail(no, "`pulse` is already set"));
                }
                let (value, next) = number(next, no)?;
                pulse = Some(value);
                rest = next;
            } else if let Some(next) = keyword(rest, "offset") {
                let (value, next) = number(next, no)?;
                offset = value;
                rest = next;
            } else if let Some(next) = keyword(rest, "between") {
                if kind != RowKind::Analog {
                    return Err(fail(no, "`between` is only for an analog row"));
                }
                if analog.is_some() {
                    return Err(fail(no, "`between` is already set"));
                }
                let (low, next) = number(next, no)?;
                let next = keyword(next, "and").ok_or_else(|| fail(no, "`between` needs `and`"))?;
                let (high, next) = number(next, no)?;
                analog = Some((low, high));
                rest = next;
            } else if let Some(next) = keyword(rest, "mode") {
                let next =
                    keyword(next, "compact").ok_or_else(|| fail(no, "`mode` needs `compact`"))?;
                row_compact = true;
                rest = next;
            } else if let Some(next) = keyword(rest, "compact") {
                row_compact = true;
                rest = next;
            } else if rest.starts_with('#') {
                let (color, next) = take_color(rest, no)?;
                fill = Some(color);
                rest = next;
            } else {
                return Err(fail(
                    no,
                    format!("`{}` is not supported yet", snippet(rest)),
                ));
            }
        }
        let clock = if kind == RowKind::Clock {
            let Some(period) = period else {
                return Err(fail(no, "a clock needs `with period`"));
            };
            if period <= 0.0 {
                return Err(fail(no, "a clock period has to be greater than 0"));
            }
            let pulse = pulse.unwrap_or(period / 2.0);
            if !(0.0..=period).contains(&pulse) {
                return Err(fail(no, "the pulse has to be from 0 to the period"));
            }
            Some(Clock {
                period,
                pulse,
                offset,
            })
        } else if period.is_some() || pulse.is_some() || offset != 0.0 {
            return Err(fail(no, "only a clock has a period, a pulse or an offset"));
        } else {
            None
        };
        let Some(label) = label else {
            return Err(fail(no, "a participant needs a name"));
        };
        let key = key.unwrap_or_else(|| label.clone());
        if self.rows.iter().any(|row| row.key == key) {
            return Err(fail(no, format!("participant `{key}` is already there")));
        }
        self.rows.push(Row {
            key,
            label,
            kind,
            compact: self.compact || row_compact,
            states: Vec::new(),
            initial: None,
            order: Vec::new(),
            explicit_order: false,
            aliases: Vec::new(),
            clock,
            analog,
            ticks: None,
            fill,
            line: no,
        });
        self.last.push(None);
        Ok(true)
    }

    fn try_ticks(&mut self, text: &str, no: usize) -> Result<bool, Declined> {
        let Some((name, after)) = named(text, no)? else {
            return Ok(false);
        };
        let Some(rest) = keyword(after, "ticks") else {
            return Ok(false);
        };
        let index = self.row_index(&name, no)?;
        if self.rows[index].kind != RowKind::Analog {
            return Err(fail(no, "`ticks` is only for an analog row"));
        }
        let mult = if let Some(after_num) = keyword(rest, "num") {
            let after_mult = keyword(after_num, "on")
                .and_then(|r| keyword(r, "multiple"))
                .ok_or_else(|| fail(no, "`ticks` needs `on multiple`"))?;
            let (mult, tail) = number(after_mult, no)?;
            if !tail.is_empty() {
                return Err(fail(
                    no,
                    format!("`{}` is not supported yet", snippet(tail)),
                ));
            }
            mult
        } else {
            let (first, tail) = number(rest, no)?;
            if tail.is_empty() {
                first
            } else {
                let after_mult = keyword(tail, "on")
                    .and_then(|r| keyword(r, "multiple"))
                    .ok_or_else(|| fail(no, "`ticks` needs `on multiple`"))?;
                let (mult, tail) = number(after_mult, no)?;
                if !tail.is_empty() {
                    return Err(fail(
                        no,
                        format!("`{}` is not supported yet", snippet(tail)),
                    ));
                }
                mult
            }
        };
        if mult <= 0.0 {
            return Err(fail(no, "an analog tick multiple must be greater than 0"));
        }
        self.rows[index].ticks = Some(mult);
        Ok(true)
    }

    fn constraint(&mut self, text: &str, no: usize) -> Result<(), Declined> {
        let fmt = self.date_format.clone();
        let (left, right) = text
            .split_once("<->")
            .ok_or_else(|| fail(no, "a constraint needs `<->`"))?;
        let (row, start_expr, left_rest) = constraint_point(left, fmt.as_deref(), no)?;
        if !left_rest.trim().is_empty() {
            return Err(fail(
                no,
                format!("`{}` is not supported yet", snippet(left_rest)),
            ));
        }
        let (right_row, end_expr, right_rest) = constraint_point(right, fmt.as_deref(), no)?;
        if right_row.is_some() {
            return Err(fail(
                no,
                "the right side of a constraint must not name a participant",
            ));
        }
        let label = match right_rest.trim_start().strip_prefix(':') {
            Some(text) => text.trim().to_owned(),
            None if right_rest.trim().is_empty() => String::new(),
            None => {
                return Err(fail(
                    no,
                    format!("`{}` is not supported yet", snippet(right_rest)),
                ));
            }
        };
        let (start, left_step) =
            self.resolve_with_step(start_expr, self.cursor, self.clock_period, no)?;
        let (end, right_step) = self.resolve_with_step(end_expr, start, left_step, no)?;
        let row = match row {
            Some(name) => Some(self.rows[self.row_index(&name, no)?].key.clone()),
            None => None,
        };
        self.cursor = end;
        self.clock_period = right_step;
        self.timed = true;
        self.visit(start);
        self.visit(end);
        self.constraints.push(Constraint {
            row,
            start,
            end,
            label,
            line: no,
        });
        Ok(())
    }

    fn message(&mut self, text: &str, no: usize) -> Result<(), Declined> {
        let fmt = self.date_format.clone();
        let (from, rest) = endpoint(text, fmt.as_deref(), no)?;
        let rest = rest
            .strip_prefix("->")
            .ok_or_else(|| fail(no, "a message needs `->`"))?
            .trim_start();
        let (to, rest) = endpoint(rest, fmt.as_deref(), no)?;
        let label = match rest.strip_prefix(':') {
            Some(text) => text.trim().to_owned(),
            None if rest.is_empty() => String::new(),
            None => {
                return Err(fail(
                    no,
                    format!("`{}` is not supported yet", snippet(rest)),
                ));
            }
        };
        let (time, step) = match from.time {
            None => (self.cursor, self.clock_period),
            Some(expr) => {
                let (t, s) = self.resolve_with_step(expr, self.cursor, self.clock_period, no)?;
                self.visit(t);
                (t, s)
            }
        };
        let to_time = match to.time {
            None => time,
            Some(expr) => {
                let (t, _) = self.resolve_with_step(expr, time, step, no)?;
                self.visit(t);
                t
            }
        };
        self.row_index(&from.name, no)?;
        self.row_index(&to.name, no)?;
        self.messages.push(Message {
            from: from.name,
            to: to.name,
            time,
            to_time,
            label,
            line: no,
        });
        Ok(())
    }

    fn try_has(&mut self, text: &str, no: usize) -> Result<bool, Declined> {
        let Some((name, after)) = named(text, no)? else {
            return Ok(false);
        };
        let Some(rest) = keyword(after, "has") else {
            return Ok(false);
        };
        let index = self.row_index(&name, no)?;
        if !matches!(
            self.rows[index].kind,
            RowKind::Robust | RowKind::Concise | RowKind::Rectangle
        ) {
            return Err(fail(
                no,
                "`has` is only for a robust, concise or rectangle row",
            ));
        }
        let items = split_commas_unquoted(rest);
        let mut added = 0;
        for raw_item in items {
            let item = raw_item.trim();
            if item.is_empty() {
                continue;
            }
            let (display, alias) = match split_as_unquoted(item) {
                Some((left, right)) => {
                    let disp = unquote(left.trim());
                    let al = unquote(right.trim());
                    if disp.is_empty() || al.is_empty() {
                        return Err(fail(no, "`has … as` needs both a state name and an alias"));
                    }
                    (disp, Some(al))
                }
                None => (unquote(item), None),
            };
            if display.is_empty() {
                continue;
            }
            if let Some(alias) = alias {
                if let Some(slot) = self.rows[index]
                    .aliases
                    .iter_mut()
                    .find(|(got, _)| *got == alias)
                {
                    slot.1 = display.clone();
                } else {
                    self.rows[index].aliases.push((alias, display.clone()));
                }
            }
            if !self.rows[index].order.contains(&display) {
                self.rows[index].order.push(display);
            }
            added += 1;
        }
        if added == 0 {
            return Err(fail(no, "`has` needs states"));
        }
        self.rows[index].explicit_order = true;
        Ok(true)
    }

    fn try_state(&mut self, text: &str, no: usize) -> Result<bool, Declined> {
        let trimmed = text.trim_start();
        if self.focus.is_some() && looks_focused_time(trimmed, no) {
            self.focused_state(trimmed, no)?;
            return Ok(true);
        }
        let Some((name, after)) = named(trimmed, no)? else {
            return Ok(false);
        };
        let Some(rest) = keyword(after, "is") else {
            return Ok(false);
        };
        if self.timed {
            self.add_state(&name, self.cursor, rest, no)?;
        } else {
            self.add_initial(&name, rest, no)?;
        }
        Ok(true)
    }

    fn highlight(&mut self, rest: &str, no: usize) -> Result<(), Declined> {
        let fmt = self.date_format.clone();
        let rest = rest.trim_start();
        let rest = rest.strip_prefix('@').unwrap_or(rest);
        let (start, rest) = loose_time(rest, fmt.as_deref(), no)?;
        let rest = keyword(rest, "to").ok_or_else(|| fail(no, "`highlight` needs `to`"))?;
        let rest = rest.strip_prefix('@').unwrap_or(rest);
        let (end, mut rest) = loose_time(rest, fmt.as_deref(), no)?;
        let mut color = None;
        if rest.starts_with('#') {
            let (parsed, next) = take_color(rest, no)?;
            color = Some(parsed);
            rest = next;
        }
        let caption = match rest.strip_prefix(':') {
            Some(text) => text.trim().to_owned(),
            None if rest.is_empty() => String::new(),
            None => {
                return Err(fail(
                    no,
                    format!("`{}` is not supported yet", snippet(rest)),
                ));
            }
        };
        let (start, left_step) =
            self.resolve_with_step(start, self.cursor, self.clock_period, no)?;
        let (end, _) = self.resolve_with_step(end, start, left_step, no)?;
        self.highlights.push(Highlight {
            start,
            end,
            color,
            caption,
            line: no,
        });
        Ok(())
    }

    fn note(&mut self, lines: &[Line], at: usize, rest: &str) -> Result<usize, Declined> {
        let no = lines[at].no;
        let (top, rest) = if let Some(rest) = keyword(rest, "top") {
            (true, rest)
        } else if let Some(rest) = keyword(rest, "bottom") {
            (false, rest)
        } else {
            return Err(fail(
                no,
                "only `note top of` and `note bottom of` are supported yet",
            ));
        };
        let rest = keyword(rest, "of").ok_or_else(|| fail(no, "`note` needs `of`"))?;
        let (name, rest) =
            named(rest, no)?.ok_or_else(|| fail(no, "`note` needs a participant"))?;
        let index = self.row_index(&name, no)?;
        if matches!(
            self.rows[index].kind,
            RowKind::Robust | RowKind::Analog | RowKind::Clock
        ) {
            return Err(Declined::refused(
                no,
                "PlantUML does not draw a note on a robust, analog or clock row",
            ));
        }
        let (text, line, next) = if let Some(body) = rest.strip_prefix(':') {
            (body.trim().to_owned(), no, at + 1)
        } else if rest.is_empty() {
            let (blk, next) = block_text(lines, at, "note", |line| squeezed_eq(line, "endnote"))?;
            (blk.value, blk.line, next)
        } else {
            return Err(fail(
                no,
                format!("`{}` is not supported yet", snippet(rest)),
            ));
        };
        if text.is_empty() {
            return Err(fail(no, "`note` needs a text"));
        }
        self.notes.push(Note {
            row: self.rows[index].key.clone(),
            top,
            text,
            line,
        });
        Ok(next)
    }

    fn add_state(&mut self, name: &str, time: f64, tail: &str, no: usize) -> Result<(), Declined> {
        let mark = self.mark(name, tail, no)?;
        let index = self.row_index(name, no)?;
        if let Some(state) = self.rows[index]
            .states
            .iter_mut()
            .find(|state| (state.time - time).abs() < 1e-9)
        {
            state.mark = mark;
        } else {
            self.rows[index].states.push(State { time, mark });
        }
        self.last[index] = Some(time);
        self.cursor = time;
        Ok(())
    }

    fn add_initial(&mut self, name: &str, tail: &str, no: usize) -> Result<(), Declined> {
        let mark = self.mark(name, tail, no)?;
        let index = self.row_index(name, no)?;
        self.rows[index].initial = Some(mark);
        Ok(())
    }

    fn mark(&self, name: &str, tail: &str, no: usize) -> Result<Mark, Declined> {
        let index = self.row_index(name, no)?;
        let row = &self.rows[index];
        let (parsed, color, note) = split_tail(tail, no)?;
        let resolve_alias = |raw: String| -> String {
            row.aliases
                .iter()
                .find(|(alias, _)| *alias == raw)
                .map_or(raw, |(_, full)| full.clone())
        };
        let (state_name, kind) = match parsed {
            ParsedState::HighZ => ("-".to_owned(), StateKind::HighZ),
            ParsedState::Unknown => ("?".to_owned(), StateKind::Unknown),
            ParsedState::Hidden => (String::new(), StateKind::Hidden),
            ParsedState::Single(raw) => (resolve_alias(raw), StateKind::Normal),
            ParsedState::Simultaneous(items) => {
                let resolved: Vec<String> = items.into_iter().map(resolve_alias).collect();
                (resolved.join(", "), StateKind::Simultaneous(resolved))
            }
        };
        match row.kind {
            RowKind::Clock => return Err(fail(no, "a clock has no state")),
            RowKind::Binary => match &kind {
                StateKind::Normal if !binary_level(&state_name) => {
                    return Err(fail(
                        no,
                        "a binary row only has high, low, 1, 0, true or false",
                    ));
                }
                StateKind::Simultaneous(items) if !items.iter().all(|s| binary_level(s)) => {
                    return Err(fail(
                        no,
                        "a binary row only has high, low, 1, 0, true or false",
                    ));
                }
                _ => {}
            },
            RowKind::Analog => match &kind {
                StateKind::Normal
                    if state_name
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .is_none() =>
                {
                    return Err(fail(no, "an analog row needs a number"));
                }
                StateKind::Simultaneous(_) | StateKind::Unknown => {
                    return Err(fail(no, "an analog row needs a number"));
                }
                _ => {}
            },
            _ => {}
        }
        Ok(Mark {
            name: state_name,
            kind,
            color,
            note,
            line: no,
        })
    }

    fn clock_of(&self, name: &str, no: usize) -> Result<Clock, Declined> {
        let index = self.row_index(name, no)?;
        self.rows[index]
            .clock
            .ok_or_else(|| fail(no, format!("`{name}` is not a clock")))
    }

    fn resolve_with_step(
        &mut self,
        expr: TimeExpr,
        base: f64,
        step: Option<f64>,
        no: usize,
    ) -> Result<(f64, Option<f64>), Declined> {
        let (time, next_step) = match expr {
            TimeExpr::Abs(time, kind) => {
                self.time_kind = self.time_kind.merge(kind);
                (time, None)
            }
            TimeExpr::Rel { delta, scaled } => {
                let mult = if scaled { step.unwrap_or(1.0) } else { 1.0 };
                (base + delta * mult, step)
            }
            TimeExpr::RelClock { name, count } => {
                let clk = self.clock_of(&name, no)?;
                (base + count * clk.period, Some(clk.period))
            }
            TimeExpr::Anchor { name, delta } => {
                let Some((_, time)) = self.anchors.iter().find(|(got, _)| got == &name) else {
                    return Err(fail(no, format!("no anchor `{name}`")));
                };
                (*time + delta, None)
            }
            TimeExpr::Clock { name, count, delta } => {
                let clk = self.clock_of(&name, no)?;
                (clk.offset + count * clk.period + delta, Some(clk.period))
            }
        };
        if time.is_finite() {
            Ok((time, next_step))
        } else {
            Err(fail(no, "this time is not a finite number"))
        }
    }

    fn visit(&mut self, time: f64) {
        if !self.visited.iter().any(|&t| (t - time).abs() < 1e-6) {
            self.visited.push(time);
        }
    }

    fn row_index(&self, name: &str, no: usize) -> Result<usize, Declined> {
        super::row_of(&self.rows, name).ok_or_else(|| fail(no, format!("no participant `{name}`")))
    }

    fn last_of(&self, name: &str) -> Option<f64> {
        super::row_of(&self.rows, name).and_then(|index| self.last[index])
    }

    fn finish(mut self) -> Result<Diagram, Declined> {
        for row in &mut self.rows {
            row.states.sort_by(|a, b| a.time.total_cmp(&b.time));
            if row.kind == RowKind::Robust {
                let mut order = std::mem::take(&mut row.order);
                for mark in row
                    .initial
                    .iter()
                    .chain(row.states.iter().map(|state| &state.mark))
                {
                    match &mark.kind {
                        StateKind::Normal if !mark.name.is_empty() => {
                            if !order.contains(&mark.name) {
                                order.push(mark.name.clone());
                            }
                        }
                        StateKind::Simultaneous(items) => {
                            for item in items {
                                if !order.contains(item) {
                                    order.push(item.clone());
                                }
                            }
                        }
                        _ => {}
                    }
                }
                row.order = order;
            }
        }
        Ok(Diagram {
            rows: self.rows,
            messages: self.messages,
            constraints: self.constraints,
            highlights: self.highlights,
            notes: self.notes,
            hide_axis: self.hide_axis,
            manual_axis: self.manual_axis,
            visited: self.visited,
            compact: self.compact,
            scale: self.scale,
            time_kind: self.time_kind,
            date_format: self.date_format,
            frame: self.frame,
        })
    }
}

fn is_time_axis(rest: &str) -> bool {
    rest.eq_ignore_ascii_case("time-axis")
        || keyword(rest, "time").is_some_and(|r| r.eq_ignore_ascii_case("axis"))
}

fn looks_focused_time(trimmed: &str, no: usize) -> bool {
    if trimmed.starts_with(['+', ':']) || trimmed.starts_with(|c: char| c.is_ascii_digit()) {
        return true;
    }
    matches!(named(trimmed, no), Ok(Some((_, after))) if after.starts_with('*'))
}

fn row_kind(text: &str) -> Option<(RowKind, &str)> {
    [
        ("robust", RowKind::Robust),
        ("concise", RowKind::Concise),
        ("binary", RowKind::Binary),
        ("analog", RowKind::Analog),
        ("clock", RowKind::Clock),
        ("rectangle", RowKind::Rectangle),
    ]
    .into_iter()
    .find_map(|(word, kind)| keyword(text, word).map(|rest| (kind, rest)))
}

fn split_at<'a>(
    text: &'a str,
    date_format: Option<&str>,
    no: usize,
) -> Result<(At, &'a str), Declined> {
    let rest = text
        .strip_prefix('@')
        .ok_or_else(|| fail(no, "a time needs `@`"))?;
    let timed = rest.starts_with([':', '+', '-']) || rest.starts_with(|c: char| c.is_ascii_digit());
    if !timed {
        let (name, after) = named(rest, no)?
            .ok_or_else(|| fail(no, format!("`{}` is not supported yet", snippet(text))))?;
        if let Some(after_star) = after.strip_prefix('*') {
            let (count, after_num) = number(after_star, no)?;
            let (delta, after_delta) = glued_delta(after_num, no)?;
            return Ok((
                At::Time(TimeExpr::Clock { name, count, delta }),
                after_delta,
            ));
        }
        return Ok((At::Focus(name), after));
    }
    let (expr, after) = loose_time(rest, date_format, no)?;
    Ok((At::Time(expr), after))
}

fn loose_time<'a>(
    text: &'a str,
    date_format: Option<&str>,
    no: usize,
) -> Result<(TimeExpr, &'a str), Declined> {
    let text = text.trim_start();
    if let Some(rest) = text.strip_prefix(':') {
        let (name, rest) = ident(rest).ok_or_else(|| fail(no, "an anchor needs a name"))?;
        let (delta, rest) = glued_delta(rest, no)?;
        return Ok((TimeExpr::Anchor { name, delta }, rest));
    }
    if let Some(rest) = text.strip_prefix('+') {
        if let Some(res) = time::parse_clock_delta(rest) {
            let (secs, after) = res.map_err(|msg| fail(no, msg))?;
            return Ok((
                TimeExpr::Rel {
                    delta: secs,
                    scaled: false,
                },
                after,
            ));
        }
        if let Some(after_star) = rest.strip_prefix('*') {
            let (value, after) = number(after_star, no)?;
            return Ok((
                TimeExpr::Rel {
                    delta: value,
                    scaled: true,
                },
                after,
            ));
        }
        if let Ok(Some((name, after))) = named(rest, no)
            && let Some(after_star) = after.strip_prefix('*')
        {
            let (count, after) = number(after_star, no)?;
            return Ok((TimeExpr::RelClock { name, count }, after));
        }
        let (value, rest) = number(rest, no)?;
        return Ok((
            TimeExpr::Rel {
                delta: value,
                scaled: true,
            },
            rest,
        ));
    }
    if let Ok(Some((name, after))) = named(text, no)
        && let Some(after_star) = after.strip_prefix('*')
    {
        let (count, after_num) = number(after_star, no)?;
        let (delta, rest) = glued_delta(after_num, no)?;
        return Ok((TimeExpr::Clock { name, count, delta }, rest));
    }
    if let Some(res) = time::parse_timestamp(text, date_format) {
        let (secs, kind, rest) = res.map_err(|msg| fail(no, msg))?;
        return Ok((TimeExpr::Abs(secs, kind), rest));
    }
    let (value, rest) = number(text, no)?;
    Ok((TimeExpr::Abs(value, TimeKind::Number), rest))
}

fn glued_delta(text: &str, no: usize) -> Result<(f64, &str), Declined> {
    let signed = matches!(text.as_bytes().first(), Some(b'+' | b'-'))
        && text
            .as_bytes()
            .get(1)
            .is_some_and(|byte| byte.is_ascii_digit());
    if signed {
        number(text, no)
    } else {
        Ok((0.0, text.trim_start()))
    }
}

fn constraint_point<'a>(
    text: &'a str,
    date_format: Option<&str>,
    no: usize,
) -> Result<(Option<String>, TimeExpr, &'a str), Declined> {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix('@') {
        let (expr, rest) = loose_time(rest, date_format, no)?;
        return Ok((None, expr, rest));
    }
    let (name, rest) = named(text, no)?.ok_or_else(|| fail(no, "a constraint needs a time"))?;
    let rest = rest
        .strip_prefix('@')
        .ok_or_else(|| fail(no, "a constraint needs `@`"))?;
    let (expr, rest) = loose_time(rest, date_format, no)?;
    Ok((Some(name), expr, rest))
}

fn endpoint<'a>(
    text: &'a str,
    date_format: Option<&str>,
    no: usize,
) -> Result<(End, &'a str), Declined> {
    let text = text.trim_start();
    let (name, rest) = if text.starts_with('"') {
        quoted(text, no)?
    } else {
        ident(text).ok_or_else(|| fail(no, "a message needs a participant"))?
    };
    if let Some(rest) = rest.strip_prefix('@') {
        let (expr, rest) = loose_time(rest, date_format, no)?;
        return Ok((
            End {
                name,
                time: Some(expr),
            },
            rest.trim_start(),
        ));
    }
    Ok((End { name, time: None }, rest.trim_start()))
}

fn parse_scale(rest: &str, no: usize) -> Result<(f64, f64), Declined> {
    let (across, rest) = number(rest, no)?;
    let rest = keyword(rest, "as").ok_or_else(|| fail(no, "`scale` needs `N as M pixels`"))?;
    let (pixels, rest) = number(rest, no)?;
    let rest = keyword(rest, "pixels").ok_or_else(|| fail(no, "`scale` needs `N as M pixels`"))?;
    if !rest.is_empty() {
        return Err(fail(
            no,
            format!("`{}` is not supported yet", snippet(rest)),
        ));
    }
    if across <= 0.0 || pixels <= 0.0 {
        return Err(fail(no, "`scale` needs numbers greater than 0"));
    }
    Ok((across, pixels))
}

fn split_tail(
    tail: &str,
    no: usize,
) -> Result<(ParsedState, Option<Color>, Option<String>), Declined> {
    let tail = tail.trim();
    let (parsed, mut rest) = if let Some(after_open) = tail.strip_prefix('{') {
        let close = find_brace_close(after_open)
            .ok_or_else(|| fail(no, "a state's `{` has no closing `}`"))?;
        let inner = after_open[..close].trim();
        let rest = after_open[close + 1..].trim_start();
        let state = parse_braced_state(inner, no)?;
        (state, rest)
    } else if tail.starts_with('"') {
        let (name, rest) = quoted(tail, no)?;
        (ParsedState::Single(name), rest)
    } else {
        let hash = tail.find(" #").unwrap_or(tail.len());
        let colon = tail.find(':').unwrap_or(tail.len());
        let name = tail[..hash.min(colon)].trim();
        if name.is_empty() {
            return Err(fail(no, "a state needs a name"));
        }
        (
            ParsedState::Single(name.to_owned()),
            tail[hash.min(colon)..].trim_start(),
        )
    };
    let mut color = None;
    if rest.starts_with('#') {
        let (parsed_color, next) = take_color(rest, no)?;
        color = Some(parsed_color);
        rest = next.trim_start();
    }
    let note = if let Some(note) = rest.strip_prefix(':') {
        let note = note.trim();
        (!note.is_empty()).then(|| note.to_owned())
    } else if rest.is_empty() {
        None
    } else {
        return Err(fail(
            no,
            format!("`{}` is not supported yet", snippet(rest)),
        ));
    };
    Ok((parsed, color, note))
}

fn find_brace_close(text: &str) -> Option<usize> {
    let mut in_quotes = false;
    let mut chars = text.char_indices();
    while let Some((idx, c)) = chars.next() {
        if c == '\\' && in_quotes {
            let _ = chars.next();
            continue;
        }
        if c == '"' {
            in_quotes = !in_quotes;
        } else if c == '}' && !in_quotes {
            return Some(idx);
        }
    }
    None
}

fn parse_braced_state(inner: &str, no: usize) -> Result<ParsedState, Declined> {
    if inner == "-" {
        return Ok(ParsedState::HighZ);
    }
    if inner == "?" || inner.eq_ignore_ascii_case("undefined") {
        return Ok(ParsedState::Unknown);
    }
    if inner.eq_ignore_ascii_case("hidden") {
        return Ok(ParsedState::Hidden);
    }
    let items: Vec<String> = split_commas_unquoted(inner)
        .into_iter()
        .map(|part| unquote(part.trim()))
        .filter(|part| !part.is_empty())
        .collect();
    match items.len() {
        0 => Err(fail(no, "a state needs a name")),
        1 => Ok(ParsedState::Single(
            items.into_iter().next().unwrap_or_default(),
        )),
        _ => Ok(ParsedState::Simultaneous(items)),
    }
}

fn split_commas_unquoted(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut in_quotes = false;
    let mut start = 0;
    let mut chars = text.char_indices();
    while let Some((idx, c)) = chars.next() {
        if c == '\\' && in_quotes {
            let _ = chars.next();
            continue;
        }
        if c == '"' {
            in_quotes = !in_quotes;
        } else if c == ',' && !in_quotes {
            out.push(&text[start..idx]);
            start = idx + 1;
        }
    }
    out.push(&text[start..]);
    out
}

fn split_as_unquoted(text: &str) -> Option<(&str, &str)> {
    let mut in_quotes = false;
    let mut chars = text.char_indices();
    while let Some((idx, c)) = chars.next() {
        if c == '\\' && in_quotes {
            let _ = chars.next();
            continue;
        }
        if c == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if !in_quotes && c.is_whitespace() {
            let after_ws = text[idx..].trim_start();
            if let Some(right) = keyword(after_ws, "as")
                && !right.is_empty()
            {
                return Some((&text[..idx], right));
            }
        }
    }
    None
}

fn take_color(text: &str, no: usize) -> Result<(Color, &str), Declined> {
    let text = text
        .trim_start()
        .strip_prefix('#')
        .ok_or_else(|| fail(no, "a color needs `#`"))?;
    let end = text
        .find(|c: char| c.is_whitespace() || c == ':')
        .unwrap_or(text.len());
    let name = &text[..end];
    if name.contains(';') {
        let word = &text[..text.find(char::is_whitespace).unwrap_or(text.len())];
        return Err(fail(
            no,
            format!("a style (`#{word}`) is not supported yet"),
        ));
    }
    if name.is_empty() {
        return Err(fail(no, "a color is missing after `#`"));
    }
    if name.contains(['/', '|', '\\']) {
        return Err(fail(
            no,
            format!("color gradients (`#{name}`) are not supported yet"),
        ));
    }
    let color = color::parse(name)
        .map_err(|reason| fail(no, reason))?
        .ok_or_else(|| fail(no, "a color must not be transparent"))?;
    Ok((color, text[end..].trim_start()))
}

fn binary_level(name: &str) -> bool {
    ["high", "low", "1", "0", "true", "false"]
        .iter()
        .any(|word| name.eq_ignore_ascii_case(word))
}

fn named(text: &str, no: usize) -> Result<Option<(String, &str)>, Declined> {
    let text = text.trim_start();
    if text.starts_with('"') {
        return Ok(Some(quoted(text, no)?));
    }
    Ok(ident(text))
}

fn ident(text: &str) -> Option<(String, &str)> {
    let text = text.trim_start();
    let mut end = 0;
    for (index, c) in text.char_indices() {
        if index == 0 && c.is_ascii_digit() {
            return None;
        }
        if c.is_ascii_alphanumeric() || c == '_' || c == '.' {
            end = index + c.len_utf8();
        } else {
            break;
        }
    }
    (end > 0).then(|| (text[..end].to_owned(), text[end..].trim_start()))
}

fn quoted(text: &str, no: usize) -> Result<(String, &str), Declined> {
    let text = text.trim_start();
    let rest = text
        .strip_prefix('"')
        .ok_or_else(|| fail(no, "a quote is not closed"))?;
    let mut out = String::new();
    let mut chars = rest.char_indices();
    while let Some((index, c)) = chars.next() {
        if c == '\\' {
            let Some((_, escaped)) = chars.next() else {
                break;
            };
            out.push(escaped);
            continue;
        }
        if c == '"' {
            return Ok((out, rest[index + 1..].trim_start()));
        }
        out.push(c);
    }
    Err(fail(no, "a quote is not closed"))
}

fn number(text: &str, no: usize) -> Result<(f64, &str), Declined> {
    let text = text.trim_start();
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return Err(fail(no, "a number is missing"));
    }
    let mut end = usize::from(bytes[0] == b'+' || bytes[0] == b'-');
    let digits_at = end;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end < bytes.len() && bytes[end] == b'.' {
        end += 1;
        let after_dot = end;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end == after_dot {
            return Err(fail(no, format!("`{}` is not a number", snippet(text))));
        }
    }
    if end == digits_at {
        return Err(fail(no, format!("`{}` is not a number", snippet(text))));
    }
    let value: f64 = text[..end]
        .parse()
        .map_err(|_| fail(no, format!("`{}` is not a number", snippet(text))))?;
    if !value.is_finite() {
        return Err(fail(no, "this number is not finite"));
    }
    Ok((value, text[end..].trim_start()))
}

fn unquote(text: &str) -> String {
    text.strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(text)
        .to_owned()
}

fn fail(line: usize, reason: impl Into<String>) -> Declined {
    Declined::at(line, reason)
}
