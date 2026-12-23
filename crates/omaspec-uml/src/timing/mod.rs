//! Timing diagrams. PlantUML lays these out itself, without Graphviz, so
//! this module does not use [`crate::graph`].
//!
//! Time is proportional: a constraint from `@0` to `@50` is as wide as the
//! gap says. Anything the engine does not know declines and names the line.

mod draw;
mod parse;
mod skin;
#[cfg(test)]
mod tests;
mod time;

pub use draw::{draw, draw_mapped};
pub use parse::{is_timing, parse};
pub use time::TimeKind;

use crate::color::Color;
use crate::common::Frame;

/// A parsed timing diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    pub rows: Vec<Row>,
    pub messages: Vec<Message>,
    pub constraints: Vec<Constraint>,
    pub highlights: Vec<Highlight>,
    pub notes: Vec<Note>,
    pub hide_axis: bool,
    /// `manual time-axis`: only explicitly visited `@t` instants receive ticks.
    pub manual_axis: bool,
    /// Explicitly visited `@t` instants, in order.
    pub visited: Vec<f64>,
    /// `mode compact` across the whole diagram.
    pub compact: bool,
    /// `scale X as Y pixels`, so one time unit is `Y/X` pixels and major ticks
    /// stand `X` units apart.
    pub scale: Option<(f64, f64)>,
    /// Whether timestamps are plain numbers, clock times or calendar dates.
    pub time_kind: TimeKind,
    /// `use date format "…"` pattern for tick labels.
    pub date_format: Option<String>,
    pub frame: Frame,
}

/// One participant, top to bottom as written.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub key: String,
    pub label: String,
    pub kind: RowKind,
    /// `compact concise …` or global `mode compact`.
    pub compact: bool,
    /// Timed states, earliest first.
    pub states: Vec<State>,
    /// A state written before any `@`, drawn in a column before the axis.
    pub initial: Option<Mark>,
    /// Robust levels: top to bottom when declared with `has` (`explicit_order`),
    /// otherwise bottom to top in first-use order (matching PlantUML).
    pub order: Vec<String>,
    /// Whether `has` explicitly set the level order for this row.
    pub explicit_order: bool,
    /// `(alias, display)` pairs from `has "Display" as alias`.
    pub aliases: Vec<(String, String)>,
    pub clock: Option<Clock>,
    /// `between A and B` for an analog row. Absent means 0 to the largest value.
    pub analog: Option<(f64, f64)>,
    /// `ticks <num> on multiple <mult>` step for an analog row.
    pub ticks: Option<f64>,
    /// `#color` on the participant line.
    pub fill: Option<Color>,
    pub line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Robust,
    Concise,
    Binary,
    Clock,
    Analog,
    Rectangle,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clock {
    pub period: f64,
    pub pulse: f64,
    pub offset: f64,
}

/// How a state's value is written.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum StateKind {
    /// A single named state (`Idle` or `{Idle}`).
    #[default]
    Normal,
    /// `{A,B}`: two or more simultaneous / superimposed states.
    Simultaneous(Vec<String>),
    /// `{-}`: high-impedance / middle line.
    HighZ,
    /// `{?}`: unknown / undefined hatched state.
    Unknown,
    /// `{hidden}`: omitted waveform segment.
    Hidden,
}

/// Text of one state, without its time.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub name: String,
    pub kind: StateKind,
    pub color: Option<Color>,
    pub note: Option<String>,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub time: f64,
    pub mark: Mark,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub from: String,
    pub to: String,
    pub time: f64,
    pub to_time: f64,
    pub label: String,
    pub line: usize,
}

/// A `<->` constraint. `row` is set when the left time was `Name@…`.
#[derive(Debug, Clone, PartialEq)]
pub struct Constraint {
    pub row: Option<String>,
    pub start: f64,
    pub end: f64,
    pub label: String,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Highlight {
    pub start: f64,
    pub end: f64,
    pub color: Option<Color>,
    pub caption: String,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub row: String,
    /// `note top of`, otherwise bottom.
    pub top: bool,
    pub text: String,
    pub line: usize,
}

/// The row of `rows` that `name` is the key of, else the first it is the
/// label of: PlantUML reads a state's row and a message's ends so
/// (1.2026.8: with `concise "B" as A` and `concise "X" as B`, `B is off`
/// is the second row's).
fn row_of(rows: &[Row], name: &str) -> Option<usize> {
    rows.iter()
        .position(|row| row.key == name)
        .or_else(|| rows.iter().position(|row| row.label == name))
}
