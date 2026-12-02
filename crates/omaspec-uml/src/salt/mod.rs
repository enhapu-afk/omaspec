//! Salt: wireframes of windows and forms (`@startsalt`, or `salt` in an
//! `@startuml`), drawn as PlantUML draws them: a grid of widgets in thin
//! black lines on the page.
//!
//! What is read: grids (`{` without lines, `{+` framed, `{#` every line,
//! `{!` the lines between columns, `{-` those between rows), buttons
//! (`[OK]`), text fields (`"name"`), check boxes (`[X] label`, `[]`),
//! radio buttons (`(X) label`, `()`), drop-down lists (`^Pro^`), words,
//! an empty cell (`.`), rules (`--`, `==`, `..`, `~~`), a group box
//! (`{^"Title" … }`), tabs (`{/ a | b }`), a menu bar (`{* File | Edit }`)
//! and a tree (`{T + a ++ b }`), with columns (`+ World | 8 bn`) and a
//! grid's lines (`{T#`). A block may stand in a row's last cell
//! (`Files | {T`), the row going on after its close (`} | 3 files`). The
//! words take Creole and icons. Anything else declines and names the line.

mod draw;
mod parse;

pub use draw::{draw, draw_mapped};
pub use parse::{is_salt, parse};

use crate::common::Frame;
use crate::text::Written;

#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    pub root: Widget,
    pub frame: Frame,
}

/// Which lines a grid draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lines {
    None,
    /// `{+`: a frame around it.
    Frame,
    /// `{#`: every line.
    All,
    /// `{!`: between the columns.
    Columns,
    /// `{-`: between the rows.
    Rows,
}

/// Which scrollbars a `{S` scroll pane draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scroll {
    /// `{S`: both vertical and horizontal scrollbars.
    Both,
    /// `{SI`: vertical scrollbar along the right.
    Vertical,
    /// `{S-`: horizontal scrollbar along the bottom.
    Horizontal,
}

/// A rule across a grid or cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// `--`
    Line,
    /// `==`
    Double,
    /// `..`
    Dotted,
    /// `~~`
    Dashed,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Widget {
    Grid {
        lines: Lines,
        rows: Vec<Row>,
        /// Where each cell of each row is written: its line, and the byte
        /// its words start at there, so they are tied to it
        /// ([`crate::text::Block::written_at`]).
        written: Vec<Vec<Written>>,
    },
    /// `{^"Title" … }`: a frame with its title in its top line.
    Group {
        title: String,
        body: Box<Widget>,
    },
    /// `{S … }`, `{SI … }`, `{S- … }`: a framed scroll pane.
    Scroll {
        bars: Scroll,
        body: Box<Widget>,
    },
    /// `{/ a | b }`: the first is the one shown; each where it is written.
    Tabs(Vec<(String, Written)>),
    /// `{/ a | b … { … } }`: tabs with nested sub-block content.
    TabPane {
        tabs: Vec<(String, Written)>,
        body: Vec<Widget>,
    },
    /// `{* File | Edit }`, each where it is written.
    Menu(Vec<(String, Written)>),
    /// `{* File | Edit … }`: menu bar with nested sub-blocks or pulldown rows.
    MenuPane {
        bar: Vec<(String, Written)>,
        sub: Vec<Widget>,
    },
    /// `{T + a | x ++ b | y }`: its items, and the lines of a grid.
    Tree {
        lines: Lines,
        items: Vec<Item>,
    },
    /// A divider line inside a cell (`--`, `==`, `..`, `~~`).
    Rule(Rule),
    Text(String),
    /// `[OK]`, its words as written between the brackets: a space at
    /// either end widens it ([`draw`]).
    Button(String),
    Field(String),
    Check {
        on: bool,
        label: String,
    },
    Radio {
        on: bool,
        label: String,
    },
    Drop(String),
    Empty,
}

/// An item of a tree: how deep it stands, from 1 (0 for a standalone
/// sub-block row), its words, and the cells of the tree's other columns.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub depth: usize,
    pub label: String,
    pub cells: Vec<String>,
    /// Where its label and each of its cells are written.
    pub at: Vec<Written>,
    /// Nested widgets in the item's columns (0 for the first column, `1 + c`
    /// for `cells[c]`), empty when every column is plain text.
    pub widgets: Vec<Option<Widget>>,
}

/// A row of a grid: its cells, or a rule across it.
#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    Cells(Vec<Widget>),
    Rule(Rule),
}
