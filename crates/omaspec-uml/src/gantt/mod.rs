//! Gantt charts. The days are laid out on one scale, so this module does
//! not use [`crate::graph`].
//!
//! A task's `ends` date is its last day: the bar runs up to the next day,
//! which is where the following task starts. Mermaid `gantt` is read by
//! [`from_mermaid`] into the same chart.

mod axis;
mod closed;
pub(crate) mod date;
mod draw;
mod locale;
mod mermaid;
mod parse;
mod skin;
#[cfg(test)]
mod tests;

pub use crate::common::Skinparam;
pub use axis::{Axis, Every};
pub use draw::{draw, draw_mapped};
pub use locale::Language;
pub use mermaid::{UnknownTask, from_mermaid, mermaid_refusal, mermaid_unknown_tasks};
pub use parse::parse;

use crate::color::Color;
use crate::common::{Frame, Text};
use crate::svg::Align;

/// Where the column of task names stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LabelColumn {
    #[default]
    First,
    Last,
}

/// One resource assigned to a task (`on {Alice}` or `{Alice:50%}`).
#[derive(Debug, Clone, PartialEq)]
pub struct Resource {
    pub name: String,
    /// Allocation percentage (default `100.0`).
    pub share: f32,
    /// Whether `:NN%` was explicitly written in the source.
    pub explicit: bool,
}

impl Resource {
    pub fn label(&self) -> String {
        if self.explicit {
            if (self.share - self.share.round()).abs() < 1e-4 {
                format!("{{{}:{}%}}", self.name, self.share.round() as i32)
            } else {
                format!("{{{}:{:.1}%}}", self.name, self.share)
            }
        } else {
            format!("{{{}}}", self.name)
        }
    }
}

/// A parsed Gantt chart, with every task's dates worked out.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    pub rows: Vec<Row>,
    /// Rata die of day 0 when the chart has a real date. `None` when every
    /// time is `D+n` or a bare duration.
    pub origin: Option<i64>,
    /// Sorted days (`origin.unwrap_or(0) + day`) that durations skip. The
    /// column stays, shaded, so the date on the axis is the real one.
    pub closed: Vec<i64>,
    /// `zoom`, default 1. One day is `16 * zoom` pixels on a daily scale.
    pub zoom: f32,
    /// `printscale`: what a column of the axis is. Mermaid's is daily.
    pub scale: Scale,
    /// Mermaid's `axisFormat` and `tickInterval`: how the days of the axis
    /// are named, and how far apart; PlantUML's charts leave it unset.
    pub axis: Axis,
    /// Mermaid's `vert` tasks: lines down the chart.
    pub verts: Vec<Vert>,
    /// Whether a dated daily chart draws PlantUML's month + weekday + day calendar.
    pub calendar: bool,
    /// Whether the Start / End / Duration table columns are drawn beside the bars.
    pub show_table: bool,
    /// Whether the bottom calendar footbox is drawn (`false` with `hide footbox` or Mermaid).
    pub show_footbox: bool,
    /// Calendar header language (`language de|ja|zh|ko|fr|es|en`).
    pub language: Language,
    /// `Print between <start> and <end>`: `(start_day, end_day_exclusive)`.
    pub print_between: Option<(i64, i64)>,
    /// `printscale weekly with week numbering from <n>`.
    pub week_numbering: Option<i64>,
    /// `Label on first column` or `Label on last column`.
    pub label_column: LabelColumn,
    /// Horizontal alignment of column labels (`left`, `center`, `right`).
    pub label_align: Align,
    /// `hide resources names`.
    pub hide_resource_names: bool,
    /// `hide resources footbox`.
    pub hide_resource_footbox: bool,
    /// Off-days per resource (`(name, sorted_abs_days)`).
    pub resource_off: Vec<(String, Vec<i64>)>,
    pub frame: Frame,
}

/// Mermaid's `vert`: a line down the chart at the start of a day, its
/// name under the chart.
#[derive(Debug, Clone, PartialEq)]
pub struct Vert {
    /// What the source calls it (`f` in `Freeze :vert, f, …`), which
    /// names its part; none where it gives no name.
    pub key: Option<String>,
    pub label: String,
    /// From day 0.
    pub day: i64,
    pub line: usize,
}

/// `printscale` (or `projectscale`): a day, a week, a month, a quarter or a
/// year to a column, as PlantUML draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scale {
    #[default]
    Daily,
    /// Weeks from Monday, by their ISO number, or with `with calendar date`
    /// by the day their Monday falls on.
    Weekly {
        dates: bool,
    },
    Monthly,
    Quarterly,
    Yearly,
}

impl Scale {
    /// How wide a day is at zoom 1: a column about as wide as its label.
    pub(crate) fn day_width(self) -> f32 {
        match self {
            Scale::Daily => 16.0,
            Scale::Weekly { .. } => 4.0,
            Scale::Monthly => 1.0,
            Scale::Quarterly => 1.0 / 3.0,
            Scale::Yearly => 0.1,
        }
    }
}

/// One row, top to bottom as the tasks and separators were first written.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    Section { text: String, line: usize },
    Bar(Bar),
}

/// One task or milestone. `end` is exclusive; a milestone has `start == end`.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub key: String,
    /// Whether the source gives the key (`a1` in Mermaid's
    /// `Sketch :a1, …`, every PlantUML task's); one made up (`task1`) is
    /// no name of it (docs/adr/0037).
    pub written: bool,
    pub label: String,
    pub line: usize,
    pub start: i64,
    /// Where the next task starts. Exclusive.
    pub end: i64,
    /// Where the painted bar stops. Exclusive, and equal to [`Self::end`]
    /// unless a Mermaid duration runs into excluded days: the bar does not
    /// cover those trailing days, and the next task still waits for them.
    pub shown_end: i64,
    pub milestone: bool,
    pub color: Option<Color>,
    /// The color of its border: the second of `is colored in Fill/Line`.
    pub border: Option<Color>,
    /// `is 40% complete`, from 0 to 1. Mermaid's `done` tag is a [`Marks`]
    /// flag, not this share.
    pub done: Option<f32>,
    /// Mermaid `done`, `active` and `crit`. PlantUML leaves them unset.
    /// The drawer ignores them; the Mermaid paint step turns them into
    /// [`Self::color`].
    pub marks: Marks,
    /// The task this one follows with `->`. `then` does not set it, and
    /// neither does Mermaid `after`: Mermaid moves the bar and draws no arrow.
    pub link_from: Option<String>,
    /// Dependency arrows drawn to this bar (from `->`, `starts at [X]'s …`,
    /// and `happens at [X]'s …`). `then` and Mermaid `after` add none.
    pub deps: Vec<Dep>,
    /// Mermaid `click … href`: a click on the bar and its name follows it.
    pub link: Option<crate::text::Link>,
    /// Assigned resources (`on {Alice:50%} {Bob}`).
    pub resources: Vec<Resource>,
    /// `displays on same row as [Target]`.
    pub same_row_as: Option<String>,
    /// `note bottom … end note` attached to this task or milestone.
    pub note: Option<Text>,
}

/// Mermaid status tags on one task. They combine: `crit, done` sets both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Marks {
    pub done: bool,
    pub active: bool,
    pub crit: bool,
}

/// Which end of a predecessor task a dependency arrow leaves from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkEdge {
    Start,
    End,
}

/// A dependency arrow drawn from a predecessor task to this bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dep {
    pub from: String,
    pub edge: LinkEdge,
    pub line: usize,
}
