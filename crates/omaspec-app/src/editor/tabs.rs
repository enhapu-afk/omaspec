//! Switching tabs, jumping from the diagram to its line in the source,
//! folding source blocks and converting a tab to the other language.

use iced::animation::Easing;
use iced::{Animation, Task};
use omaspec_core::Language;

use super::doc::Doc;
use super::reveal::Reveal;
use super::{App, FLASH, LINT_PAUSE, Message, RENDER_PAUSE, TAB_FADE, TABS, tab_id};
use crate::paper;
use crate::worker::Alarm;

impl App {
    /// After a change made by a command: marks, lint and render later.
    pub(super) fn edited(&mut self, key: u64) {
        if let Some(doc) = self.find(key) {
            let _ = doc.editor.take_dirty();
            doc.edited();
        }
        self.after(Alarm::Lint(key), LINT_PAUSE);
        self.after(Alarm::Render(key), RENDER_PAUSE);
        self.keep_session();
    }

    pub(super) fn set_language(&mut self, forced: Option<Language>) -> Task<Message> {
        let doc = self.doc_mut();
        let changed = doc.set_forced(forced);
        let (key, name) = (doc.key, doc.language.name());
        self.notice = Some(match forced {
            Some(_) => format!("language set to {name}"),
            None => format!("language detected: {name}"),
        });
        self.keep_session();
        if changed {
            self.render(key, false)
        } else {
            Task::none()
        }
    }

    pub(super) fn select(&mut self, index: usize) -> Task<Message> {
        if index >= self.docs.len() {
            return Task::none();
        }
        if index != self.active {
            let keep = self.docs[self.active]
                .path
                .as_ref()
                .is_some_and(|path| self.trail.iter().any(|step| &step.path == path));
            if !keep {
                self.docs[self.active].paper.release();
            }
            self.left_tab = Some(self.docs[self.active].key);
            self.tab_fade = Animation::new(false)
                .duration(TAB_FADE)
                .easing(Easing::EaseOut)
                .go(true, crate::clock::now());
            self.active = index;
            self.prompt = None;
            self.keep_session();
        }
        let key = self.doc().key;
        let (size, factor) = (self.paper_size, self.paper_scale());
        let paper = &mut self.doc_mut().paper;
        let shown = Task::batch([
            paper.set_scale_factor(factor),
            paper.update(paper::Message::Viewport(size)),
        ])
        .map(move |m| Message::Paper(key, m));
        Task::batch([
            shown,
            self.render(key, false),
            self.focus_editor(),
            self.reveal_tab(),
        ])
    }

    /// Drops the pictures of diagrams that fell off the trail.
    pub(super) fn release_off_trail(&mut self) {
        let active = self.active;
        let drop: Vec<usize> = self
            .docs
            .iter()
            .enumerate()
            .filter(|(index, doc)| {
                *index != active
                    && !doc
                        .path
                        .as_ref()
                        .is_some_and(|path| self.trail.iter().any(|step| &step.path == path))
            })
            .map(|(index, _)| index)
            .collect();
        for index in drop {
            self.docs[index].paper.release();
        }
    }

    /// Brings the active tab into the bar, scrolling only as far as it takes.
    pub(super) fn reveal_tab(&self) -> Task<Message> {
        let Some(doc) = self.docs.get(self.active) else {
            return Task::none();
        };
        iced::advanced::widget::operate(Reveal::new(TABS.into(), tab_id(doc.key), false))
    }

    /// Ctrl+click in the diagram: to the word that draws what is there.
    pub(super) fn pick_in_diagram(&mut self, key: u64, at: iced::Point) -> Task<Message> {
        if key != self.doc().key {
            return Task::none();
        }
        if self.doc().is_project() {
            return self.follow_link(key, at);
        }
        match self.land_on(at) {
            Ok(task) => {
                self.notice = None;
                task
            }
            Err(why) => {
                self.notice = Some(why);
                Task::none()
            }
        }
    }

    /// The caret lands on what is at `at` of the active tab's diagram.
    pub(super) fn land_on(&mut self, at: iced::Point) -> Result<Task<Message>, String> {
        if let Some(line) = self.doc().paper.cell_at(at) {
            return Ok(self.jump_to(line));
        }
        // A click directly on a wire's label always lands on that wire's label text
        // (so Ctrl+click places the caret on the transition/edge label and lights
        // the label in the diagram, while right-click still targets that wire).
        if let Some(line) = self.doc().paper.wire_label_at(at).and_then(|w| w.line) {
            let column = self
                .doc()
                .paper
                .label_at(at)
                .and_then(|(label, source)| {
                    self.doc()
                        .paper
                        .written_at(&source, &label.text, label.nth)
                        .filter(|&(l, _)| l == line)
                        .map(|(_, col)| col)
                })
                .or_else(|| wire_label_column(&self.doc().text(), line))
                .unwrap_or(0);
            return Ok(self.jump_to_at(line, column));
        }
        // A non-frame box takes precedence over a wire's screen-pixel reach
        // halo: on zoomed-out diagrams or small boxes, the halo around an
        // arrow attached to the box's edge otherwise steals clicks from the
        // box and lands at col 0 of `A --> B` (highlighting/coloring `A`).
        let on_box = self
            .doc()
            .paper
            .place_at(at)
            .filter(|p| !p.frame)
            .map(|p| p.name.clone());
        if on_box.is_none()
            && let Some(line) = self.doc().paper.wire_at(at).and_then(|w| w.line)
        {
            let column = wire_label_column(&self.doc().text(), line).unwrap_or(0);
            return Ok(self.jump_to_at(line, column));
        }
        if let Some((label, source)) = self.doc().paper.label_at(at) {
            // When clicking the header of a box whose name also appears earlier
            // inside another box (e.g. `+customer: Customer` inside `class Order`),
            // prefer the box's own declaration line.
            if label.nth == 0
                && on_box.as_deref() == Some(label.text.as_str())
                && let Some((line, column)) = find_decl_in_source(&source, &label.text)
            {
                return Ok(self.jump_to_at(line, column));
            }
            let written = self.doc().paper.written_at(&source, &label.text, label.nth);
            return match written {
                Some((line, column)) => Ok(self.jump_to_at(line, column)),
                None => Err(format!("“{}” is not in the source", label.text)),
            };
        }
        if let Some(line) = self.doc().paper.shape_at(at) {
            let column = omaspec_core::recolor::bar_sign(&self.doc().text(), line)
                .map_or(0, |sign| sign.start);
            return Ok(self.jump_to_at(line, column));
        }
        if let Some(name) = on_box.or_else(|| self.doc().paper.place_at(at).map(|p| p.name.clone()))
        {
            let text = self.doc().text();
            if let Some((line, column)) = find_name_in_source(&text, &name) {
                return Ok(self.jump_to_at(line, column));
            }
        }
        if let Some(line) = self.doc().paper.wire_at(at).and_then(|w| w.line) {
            return Ok(self.jump_to(line));
        }
        Err("no label there to find in the source".into())
    }

    pub(super) fn jump_to(&mut self, line: usize) -> Task<Message> {
        self.jump_to_at(line, 0)
    }

    pub(super) fn jump_to_at(&mut self, line: usize, column: usize) -> Task<Message> {
        let key = {
            let doc = self.doc_mut();
            doc.jump_to_line_at(line, column);
            doc.key
        };
        self.after(Alarm::Flash(key), FLASH);
        self.follow_caret(key);
        // Keep the detached diagram window active when Ctrl+clicking inside it:
        // the editor still scrolls, moves the caret, and flashes the target line
        // immediately, while the detached window stays smooth and foregrounded
        // so the flying pill animates at full frame rate and Ctrl stays held.
        self.focus_editor()
    }

    /// The active tab written in the other language, in a new tab.
    pub(super) fn convert(&mut self) -> Task<Message> {
        let (from, text) = (self.doc().current_language(), self.doc().text());
        let to = crate::commands::other(from);
        let converted = match omaspec_model::convert(&text, from, to) {
            Ok(converted) => converted,
            Err(refused) => {
                let at = refused
                    .line
                    .map(|l| format!("line {}: ", l + 1))
                    .unwrap_or_default();
                self.notice = Some(format!(
                    "not written in {}: {at}{}",
                    to.name(),
                    refused.reason
                ));
                return Task::none();
            }
        };
        let key = self.take_key();
        self.docs
            .push(Doc::unsaved(key, &converted.code, &self.look));
        let task = self.select(self.docs.len() - 1);
        self.notice = Some(match converted.notices.as_slice() {
            [] => format!("written in {} in a new tab", to.name()),
            [only] => format!("written in {} in a new tab; {}", to.name(), only.message),
            [first, rest @ ..] => format!(
                "written in {} in a new tab; {} (and {} more)",
                to.name(),
                first.message,
                rest.len()
            ),
        });
        task
    }

    pub(super) fn fold_at_caret(&mut self, unfold: bool) -> Task<Message> {
        let before = self.doc().editor.document().fold_map().display_row_count();
        self.doc_mut().editor.collapse_at_caret(unfold);
        let after = self.doc().editor.document().fold_map().display_row_count();
        if before == after {
            self.notice = Some(if unfold {
                "nothing to expand here".into()
            } else {
                "nothing to collapse here".into()
            });
        }
        Task::none()
    }
}

/// Finds the byte column where an edge's label text begins on `row`
/// (`A --> B : label` or Mermaid `A -->|label| B`).
fn wire_label_column(source: &str, row: usize) -> Option<usize> {
    let line = source.split('\n').nth(row)?.trim_end_matches('\r');
    // Mermaid pipe label: `-->|label|`.
    if let Some(open) = line.find('|')
        && let Some(close) = line[open + 1..].find('|')
    {
        let inner = &line[open + 1..open + 1 + close];
        let trimmed = inner.trim_start();
        if !trimmed.is_empty() {
            return Some(open + 1 + (inner.len() - trimmed.len()));
        }
    }
    // PlantUML / Mermaid state transition label after an unquoted `:` outside
    // arrow style brackets (`-[#pink;line:red]->`) and member `::`.
    let bytes = line.as_bytes();
    let mut quoted = false;
    let mut bracket = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'"' => quoted = !quoted,
            b'[' if !quoted => bracket += 1,
            b']' if !quoted => bracket = bracket.saturating_sub(1),
            b':' if !quoted
                && bracket == 0
                && bytes.get(i + 1) != Some(&b':')
                && (i == 0 || bytes[i - 1] != b':') =>
            {
                let after = &line[i + 1..];
                let trimmed = after.trim_start();
                if !trimmed.is_empty() {
                    return Some(i + 1 + (after.len() - trimmed.len()));
                }
            }
            _ => {}
        }
    }
    None
}

/// Finds a declaration line for `name` in `source` (`state …`, `class …`,
/// `component …`, `A[Label]`, etc.).
fn find_decl_in_source(source: &str, name: &str) -> Option<(usize, usize)> {
    find_in_source(source, name, true)
}

/// Finds `name` as a standalone word in `source`, preferring a declaration
/// line over a later reference (used when right-clicking a box body).
fn find_name_in_source(source: &str, name: &str) -> Option<(usize, usize)> {
    find_in_source(source, name, false)
}

fn find_in_source(source: &str, name: &str, decl_only: bool) -> Option<(usize, usize)> {
    if name.is_empty() {
        return None;
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut first: Option<(usize, usize)> = None;
    for (row, raw) in source.split('\n').enumerate() {
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim_start();
        if trimmed.starts_with(['\'', '@']) || trimmed.starts_with("%%") {
            continue;
        }
        for (col, _) in line.match_indices(name) {
            let end = col + name.len();
            let boundary = !(name.starts_with(is_word) && line[..col].ends_with(is_word))
                && !(name.ends_with(is_word) && line[end..].starts_with(is_word));
            if !boundary || in_longer_quote(line, col, end) {
                continue;
            }
            if first.is_none() {
                first = Some((row, col));
            }
            // Prefer a line that declares the box (`state …`, `class …`,
            // `component …`, `subgraph …`, or `A[Label]`).
            let lower = trimmed.to_ascii_lowercase();
            let is_decl = [
                "state ",
                "class ",
                "interface ",
                "component ",
                "package ",
                "node ",
                "rectangle ",
                "database ",
                "actor ",
                "usecase ",
                "subgraph ",
                "participant ",
            ]
            .iter()
            .any(|kw| lower.starts_with(kw))
                || line[end..].starts_with(['[', '(', '{']);
            if is_decl {
                return Some((row, col));
            }
        }
    }
    if decl_only { None } else { first }
}

/// Whether `line[from..to]` is only a word inside a longer quoted string
/// (`"Order History"` when looking for `"Order"`).
fn in_longer_quote(line: &str, from: usize, to: usize) -> bool {
    let mut quoted: Option<usize> = None;
    for (at, ch) in line.char_indices() {
        if ch == '"' {
            match quoted {
                None => quoted = Some(at),
                Some(open) => {
                    if open < from && to <= at {
                        return line[open + 1..at].trim() != &line[from..to];
                    }
                    quoted = None;
                }
            }
        }
    }
    false
}
