//! What the editor window shows: tabs, the project tree, the editors, the
//! diagram, the bottom line and the file picker.

use iced::widget::{
    Image, Space, button, column, container, keyed_column, pane_grid, responsive, row, scrollable,
    stack, text,
};
use iced::{Alignment, Element, Length, Padding, Theme};
use omaspec_theme::{Palette, Rgb, tokens};

use omaspec_core::Language;
use omaspec_core::lint::Severity;
use omaspec_model::{Change, ChangeKind};

use super::compare::{self, Compare, Row};
use super::table;
use super::{
    App, Asking, Command, ExportLook, Message, Mode, PICKER, PROMPT, Pane, Prompt, REPLACE, TABS,
    keys, plural, shortcut,
};
use crate::icons::{self, Icon};
use crate::ui;

mod bars;
mod picker;
mod project;
mod widgets;

use widgets::{SplitGrips, detached_key, diagram_key, side};

/// from the corner it is `AREA_RADIUS * (√2 − 1) + FRAME` away, across.
/// Width of the focus frame. Content is inset by the same amount: the editor
/// and the diagram paint their own background across every pixel they are
/// given, and a border drawn underneath would disappear.
const FRAME: f32 = 1.0;
/// How round the corners of an area and of its focus frame are: as the
/// pills and the cards of the window.
const AREA_RADIUS: f32 = 8.0;
/// How far an area's content keeps from its edge, so that the corners it
/// paints stay inside the round frame: where the frame's arc is furthest
const AREA_INSET: f32 = 3.0;
/// How much of the accent the focus frame takes: a hint, not a fence.
const FOCUS: f32 = 0.6;

/// The focus frame's color on an area of `quiet`: that share of the accent,
/// or more of it, then of the text color, until it stands out from the area
/// and from the line between areas as much as a control has to (3:1).
pub(super) fn focus_color(p: &Palette, quiet: Rgb) -> Rgb {
    let around = [quiet, p.dark_background];
    ui::mix(quiet, p.accent, FOCUS)
        .legible_on(&around, p.accent, tokens::MIN_CONTRAST)
        .legible_on(&around, p.foreground, tokens::MIN_CONTRAST)
}

/// The size of the sidebar's heading.
const HEADING: f32 = ui::TYPE_CAPTION;

/// `words` as they fit `width` set in the window's monospace face at
/// `size` (a character is 0.6 of the size wide): whole, or cut with an
/// ellipsis in place of what does not fit.
fn shortened(words: &str, width: f32, size: f32) -> String {
    let fit = (width / (size * 0.6)).floor() as usize;
    if words.chars().count() <= fit {
        return words.to_owned();
    }
    let kept: String = words.chars().take(fit.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

impl App {
    pub(super) fn view(&self, window: iced::window::Id) -> Element<'_, Message> {
        if Some(window) == self.detached {
            self.detached_view()
        } else if let Some(presenting) = &self.presenting
            // A question, a list or a menu opened meanwhile is drawn where
            // it always is, with its keys.
            && self.mode(window) == Mode::Presenting
        {
            self.presenter_view(presenting)
        } else {
            self.main_view()
        }
    }

    /// The diagram's own window: the diagram and one line below it. Keys
    /// as in the preview window; Escape brings the diagram back. A list
    /// opened from here is drawn here, and its keys replace those.
    pub(super) fn detached_view(&self) -> Element<'_, Message> {
        let p = &self.palette;
        let doc = self.doc();
        let (state, color) = doc.paper.state(p);
        let bar = row![
            self.mark(),
            self.label(doc.name(), p.foreground),
            container(self.label(state, color))
                .width(Length::Fill)
                .clip(true),
            self.label(
                "+/- zoom · f fit · Ctrl+F finds a label · Ctrl+click finds the line · Esc back",
                p.dark_foreground
            ),
            self.label(
                format!("{:.0}%", doc.paper.zoom_percent()),
                p.dark_foreground
            ),
        ]
        .spacing(12);
        let id = self.detached;
        let mode = id.map(|window| self.mode(window)).unwrap_or(Mode::Editing);
        // Presented, the diagram is all there is.
        let body = if self.presenting.is_some() {
            self.diagram()
        } else {
            column![self.diagram(), ui::bar(bar.into(), p)].into()
        };
        let window = self.with_picker(id, body);
        let window = match id {
            Some(id) => self.with_menu(id, window),
            None => window,
        };
        keys::Guard::new(window, move |key, mods| {
            detached_key(key, mods, mode).map(|command| match id {
                Some(window) => Message::Keyed(window, command),
                None => Message::Command(command),
            })
        })
        .into()
    }

    /// The diagram's pane alone, on the window's background: what
    /// `omaspec play` draws its frames from.
    pub(super) fn diagram_view(&self) -> Element<'_, Message> {
        container(self.diagram())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| container::Style {
                background: Some(ui::color(self.palette.background).into()),
                ..container::Style::default()
            })
            .into()
    }

    /// The diagram panes of the tabs `placed`, each at its place on the
    /// window's darker ground: a scenario beside the machines of its
    /// participants ([`super::lockstep`]).
    pub(super) fn panes_view(
        &self,
        placed: &[(u64, iced::Rectangle)],
        captions: &[super::screen::Caption],
    ) -> Element<'_, Message> {
        let ground = self.palette.background;
        let mut layers: Vec<Element<'_, Message>> = placed
            .iter()
            .filter_map(|&(key, at)| {
                let doc = self.docs.iter().find(|d| d.key == key)?;
                let pane = container(
                    doc.paper
                        .view(&self.palette, self.font, true)
                        .map(move |m| Message::Paper(key, m)),
                )
                .width(at.width)
                .height(at.height)
                .style(move |_| container::Style {
                    background: Some(ui::color(ground).into()),
                    ..container::Style::default()
                });
                Some(iced::widget::pin(pane).x(at.x).y(at.y).into())
            })
            .collect();
        for caption in captions {
            let p = &self.palette;
            let line = row![
                self.label(caption.left.clone(), p.foreground)
                    .size(ui::TYPE_SUBHEAD)
                    .wrapping(text::Wrapping::None),
                iced::widget::Space::new().width(Length::Fill),
                self.label(caption.right.clone(), p.muted)
                    .size(ui::TYPE_BODY)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(16)
            .align_y(iced::Alignment::Center);
            let words = container(line)
                .width(caption.at.width)
                .height(caption.at.height)
                .padding([0, 6])
                .align_y(iced::Alignment::Center)
                .clip(true);
            layers.push(
                iced::widget::pin(words)
                    .x(caption.at.x)
                    .y(caption.at.y)
                    .into(),
            );
        }
        container(iced::widget::Stack::with_children(layers))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| container::Style {
                background: Some(ui::color(self.palette.dark_background).into()),
                ..container::Style::default()
            })
            .into()
    }

    pub(super) fn main_view(&self) -> Element<'_, Message> {
        // The focused area's frame fades in as the one before fades out.
        let lit = self.focus_fade.interpolate(0.0, 1.0, crate::clock::now());
        let p = &self.palette;
        let split_hover = ui::alpha(p.accent, 0.55);
        let split_picked = ui::color(p.accent);
        let region_fill = ui::alpha(p.accent, 0.08);
        let grid = pane_grid::PaneGrid::new(&self.panes, |_, pane, _maximized| {
            let (body, quiet, fill) = match pane {
                Pane::Files => (
                    self.project(),
                    self.palette.dark_background,
                    self.palette.dark_background,
                ),
                Pane::Source => (
                    // The right mouse button opens the editor's menu.
                    keys::Guard::new(self.sources_with_outline(), |_, _| None)
                        .on_right_click(|at| Message::ContextAt(table::Spot::Editor, at))
                        .into(),
                    self.palette.background,
                    self.palette.background,
                ),
                Pane::Diagram => (
                    self.diagram(),
                    self.palette.background,
                    self.palette.background,
                ),
            };
            let accent = if *pane == self.focus {
                lit
            } else if self.left_focus == Some(*pane) {
                1.0 - lit
            } else {
                0.0
            };
            let body = self.area(accent, quiet, fill, body);
            pane_grid::Content::new(body)
        })
        .on_click(Message::Focus)
        .on_resize(8, Message::Resized)
        .spacing(4)
        .style(move |_: &Theme| pane_grid::Style {
            hovered_region: pane_grid::Highlight {
                background: region_fill.into(),
                border: iced::Border {
                    color: split_hover,
                    width: 1.0,
                    radius: AREA_RADIUS.into(),
                },
            },
            picked_split: pane_grid::Line {
                color: split_picked,
                width: 2.0,
            },
            hovered_split: pane_grid::Line {
                color: split_hover,
                width: 2.0,
            },
        });
        // The gap between the panes shows as a line with a centered grip.
        let line = ui::color(self.palette.dark_background);
        let grips = iced::widget::Canvas::new(SplitGrips {
            panes: &self.panes,
            color: ui::alpha(ui::quiet(p), 0.5),
        })
        .width(Length::Fill)
        .height(Length::Fill);
        let grid = container(stack![grid, grips])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_: &Theme| container::Style::default().background(line));
        let bottom = match &self.prompt {
            Some(prompt) => self.prompt_bar(prompt),
            None => self.status_bar(),
        };
        let mode = self.mode(self.main);
        let on_diagram = mode == Mode::Editing && self.focus == Pane::Diagram;
        let window_id = self.main;
        // Keep the menu bar slot in the column whether shown or hidden so
        // toggling it does not shift child indices and reset canvas/editor state.
        let bar: Element<'_, Message> = if self.bar_shown {
            self.bar_view()
        } else {
            Space::new().height(0).into()
        };
        let body = column![bar, self.tabs(), grid, bottom];
        let window = self.with_picker(Some(window_id), body.into());
        let window = self.with_menu(window_id, window);
        // A stack either way, as for the picker.
        let window = match (self.gallery.is_some(), self.settings_open) {
            (true, _) => stack![window, self.gallery_view()],
            (false, true) => stack![window, self.settings_view()],
            (false, false) => stack![window],
        };
        keys::Guard::new(window, move |key, mods| {
            on_diagram
                .then(|| diagram_key(key, mods))
                .flatten()
                .or_else(|| shortcut(key, mods, mode))
                .map(|command| Message::Keyed(window_id, command))
        })
        .into()
    }

    /// The picker over `base` when it belongs to `window`.
    fn with_picker<'a>(
        &'a self,
        window: Option<iced::window::Id>,
        base: Element<'a, Message>,
    ) -> Element<'a, Message> {
        // Always a stack, so the picker coming and going keeps the widgets
        // under it. Built anew, the pane grid builds its panes once more on
        // the next frame, and a new source editor takes the keyboard: what
        // is typed into the prompt that follows would go there too.
        if self.picker.is_some() && window.is_some() && self.picker_on == window {
            stack![base, self.picker_view()].into()
        } else {
            stack![base].into()
        }
    }

    /// The active tab's diagram, or A|B while it is compared.
    fn diagram(&self) -> Element<'_, Message> {
        let key = self.doc().key;
        let paper = &self.doc().paper;
        let a = paper
            .view(&self.palette, self.font, true)
            .map(move |m| Message::Paper(key, m));
        // Without a picture the pane shows what brings one; an empty page
        // gets no note, its template is the way on.
        let a = match paper.trouble() {
            Some(_) if !paper.has_picture() && self.doc().text().trim().is_empty() => {
                stack![a, self.empty_state(true)].into()
            }
            Some(trouble) if !paper.has_picture() => stack![
                a,
                self.empty_state(false),
                self.trouble_note(trouble, paper.playing())
            ]
            .into(),
            Some(trouble) => stack![a, self.trouble_note(trouble, paper.playing())].into(),
            None => a,
        };
        // A stack with the trail or without, so the trail coming and going
        // keeps the diagram's widgets.
        let a: Element<'_, Message> = match self.trail_view() {
            Some(trail) => stack![a, trail].into(),
            None => stack![a].into(),
        };
        // The toolbar over the picture, with the menu bar (docs/adr/0025).
        let a: Element<'_, Message> = if self.toolbar_shown() {
            column![self.toolbar(), a].into()
        } else {
            a
        };
        // The machines beside a scenario that plays, stacked on its right.
        if let Some(beside) = super::beside::shown(self.beside.as_ref(), key) {
            let machines = column(beside.panes.iter().map(|pane| {
                let key = pane.key;
                container(
                    pane.paper
                        .view(&self.palette, self.font, true)
                        .map(move |m| Message::Paper(key, m)),
                )
                .width(Length::Fill)
                .height(Length::FillPortion(1))
                .into()
            }))
            .spacing(1)
            .width(Length::FillPortion(2));
            let a = container(a).width(Length::FillPortion(3));
            return row![a, machines].spacing(1).into();
        }
        let Some(c) = self.compare.as_ref().filter(|c| c.a == key) else {
            return a;
        };
        let p = &self.palette;
        let b: Element<'_, Message> = if c.show_behavior {
            self.behavior_list(c)
        } else if c.show_diff {
            self.diff_list(c)
        } else {
            c.paper
                .view(&self.palette, self.font, false)
                .map(|m| Message::Paper(compare::KEY, m))
        };
        // A switch of the bar: a pill, framed in the accent while it is
        // on, so it reads as something to press and tells what is shown.
        let toggle = |on: bool, label: &'static str, command| {
            let ink = if on { p.accent } else { p.dark_foreground };
            button(
                text(label)
                    .font(self.font)
                    .size(11.0)
                    .color(ui::color(ink))
                    .wrapping(text::Wrapping::None),
            )
            .padding([2, 6])
            .on_press(Message::Command(command))
            .style(move |_: &Theme, status| button::Style {
                background: Some(
                    ui::color(match status {
                        button::Status::Hovered | button::Status::Pressed => p.selection,
                        _ => p.lighter_background,
                    })
                    .into(),
                ),
                border: iced::Border {
                    radius: 9.0.into(),
                    width: if on { 1.0 } else { 0.0 },
                    color: ui::color(p.accent),
                },
                ..button::Style::default()
            })
        };
        let a_title = self.doc().name();
        let a_name = responsive({
            let a_title = a_title.clone();
            move |size| {
                self.small(
                    shortened(&a_title, size.width, ui::TYPE_SMALL),
                    p.foreground,
                )
                .into()
            }
        });
        let a_bar = row![
            self.small("A", p.accent),
            container(a_name)
                .width(Length::Fill)
                .height(ui::TYPE_SMALL * 1.4)
                .clip(true),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        // What B shows is one of three: pressing the one that is on again
        // goes back to the diagram, as the commands do.
        let diagram = !c.show_diff && !c.show_behavior;
        let back = if c.show_behavior {
            Command::CompareBehavior
        } else {
            Command::CompareDiff
        };
        let shows: Element<'_, Message> = if diagram {
            toggle(true, "diagram", Command::CompareSync)
                .on_press_maybe(None)
                .into()
        } else {
            toggle(false, "diagram", back).into()
        };
        let b_title = c.title.clone();
        let b_name = responsive({
            let b_title = b_title.clone();
            move |size| {
                let text = if size.width < 46.0 {
                    String::new()
                } else {
                    shortened(&b_title, size.width, ui::TYPE_SMALL)
                };
                self.small(text, p.foreground).into()
            }
        });
        let b_head = ui::hint(
            row![
                self.small("B", p.accent),
                container(b_name)
                    .width(Length::Fill)
                    .height(ui::TYPE_SMALL * 1.4)
                    .clip(true),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            b_title,
            p,
            self.font,
            iced::widget::tooltip::Position::Bottom,
        );
        let sync_tip = if c.sync {
            "Zoom A and B together (on)"
        } else {
            "Zoom A and B together"
        };
        let b_bar = row![
            container(b_head).width(Length::Fill),
            shows,
            toggle(c.show_diff, "lines", Command::CompareDiff),
            toggle(c.show_behavior, "behavior", Command::CompareBehavior),
            ui::hint(
                toggle(c.sync, "sync", Command::CompareSync),
                sync_tip,
                p,
                self.font,
                iced::widget::tooltip::Position::Bottom,
            ),
            ui::hint(
                toggle(false, "×", Command::StopCompare),
                "Stop comparing",
                p,
                self.font,
                iced::widget::tooltip::Position::Bottom,
            ),
        ]
        .spacing(3)
        .align_y(Alignment::Center);
        let stacked = c.lies_stacked(paper.shape());
        let (a, b) = (
            side(a_bar.into(), a, stacked),
            side(b_bar.into(), b, stacked),
        );
        if stacked {
            column![a, b].spacing(2).into()
        } else {
            row![a, b].spacing(2).into()
        }
    }

    /// B as the lines changed from B to A; a click goes to the line in A.
    fn diff_list(&self, c: &Compare) -> Element<'_, Message> {
        let p = &self.palette;
        let Some(rows) = &c.rows else {
            return container(self.label("too many changes to list", p.dark_foreground))
                .padding([6, 12])
                .into();
        };
        if rows.is_empty() {
            return container(self.label(
                "no changes (blank lines and indentation aside)",
                p.dark_foreground,
            ))
            .padding([6, 12])
            .into();
        }
        let line = |row: &Row| -> Element<'_, Message> {
            let (number, sign, body, color, line) = match row {
                Row::Same { line, text } => {
                    (format!("{}", line + 1), " ", text, p.dark_foreground, *line)
                }
                Row::Added { line, text } => (format!("{}", line + 1), "+", text, p.green, *line),
                Row::Removed { line, text } => (String::new(), "-", text, p.red, *line),
                Row::Gap => {
                    return container(self.label("⋯", p.dark_foreground))
                        .padding([0, 12])
                        .into();
                }
            };
            let content = row![
                container(self.small(number, p.dark_foreground))
                    .width(Length::Fixed(30.0))
                    .align_x(Alignment::End),
                container(self.small(sign, color)).width(Length::Fixed(10.0)),
                container(
                    text(body.clone())
                        .font(self.font)
                        .size(ui::TYPE_SMALL)
                        .color(ui::color(color))
                        .wrapping(text::Wrapping::WordOrGlyph),
                )
                .width(Length::Fill),
            ]
            .spacing(6)
            .align_y(Alignment::Start);
            self.entry(content, 0, false, Message::JumpTo(line))
        };
        let bg = ui::color(p.background);
        container(scrollable(column(rows.iter().map(line)).padding([4, 0])).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_: &Theme| container::Style::default().background(bg))
            .into()
    }

    /// B as what changed in the behavior from B to A, a finding of the
    /// checks among them; a click goes to the line in A.
    fn behavior_list(&self, c: &Compare) -> Element<'_, Message> {
        let p = &self.palette;
        let quiet = |message: String| -> Element<'_, Message> {
            container(self.label(message, p.dark_foreground))
                .padding([6, 12])
                .into()
        };
        let changes = match &c.behavior {
            Err(reason) => return quiet(reason.clone()),
            Ok(changes) if changes.is_empty() => {
                return quiet("the behavior is the same".into());
            }
            Ok(changes) => changes,
        };
        let line = |change: &Change| -> Element<'_, Message> {
            let (sign, color) = match (change.kind, change.severity) {
                (ChangeKind::Added, _) => ("+", p.green),
                (ChangeKind::Removed, _) => ("-", p.red),
                (ChangeKind::Changed, _) => ("~", p.yellow),
                (ChangeKind::Found, Some(Severity::Error)) => ("!", p.red),
                (ChangeKind::Found, _) => ("!", p.yellow),
                (ChangeKind::Resolved, _) => ("✓", p.green),
            };
            let number = change
                .new_line
                .map(|l| format!("{}", l + 1))
                .unwrap_or_default();
            let content = row![
                container(self.label(number, p.dark_foreground))
                    .width(Length::Fixed(40.0))
                    .align_x(Alignment::End),
                text(format!("{sign} {}", change.message))
                    .font(self.font)
                    .size(13)
                    .color(ui::color(color)),
            ]
            .spacing(8);
            match change.new_line {
                Some(at) => self.entry(content, 0, false, Message::JumpTo(at)),
                None => container(content).padding([1, 12]).into(),
            }
        };
        let bg = ui::color(p.background);
        container(scrollable(column(changes.iter().map(line)).padding([4, 0])).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_: &Theme| container::Style::default().background(bg))
            .into()
    }

    pub(super) fn label(&self, s: impl Into<String>, color: Rgb) -> text::Text<'_> {
        text(s.into())
            .font(self.font)
            .size(ui::TYPE_BODY)
            .color(ui::color(color))
            .wrapping(text::Wrapping::None)
    }

    /// Every document's editor, only the active one in sight; the others
    /// keep their scroll position and folds.
    /// The sources, the outline beside them where it is shown. The row
    /// stays when it is hidden, so the editors keep their widgets.
    fn sources_with_outline(&self) -> Element<'_, Message> {
        let shown = self.outline_shown && !self.doc().outline.is_empty();
        let p = &self.palette;
        let doc = self.doc();
        let current = doc.outline_at_caret();
        let rows = doc.outline.iter().enumerate().map(|(i, entry)| {
            let tag_w = if entry.tag.is_empty() {
                0.0
            } else {
                entry.tag.chars().count() as f32 * ui::TYPE_SMALL * 0.6 + 6.0
            };
            let avail = (200.0 - (18.0 + 12.0 * entry.depth as f32) - tag_w - 6.0).max(0.0);
            let shown = shortened(&entry.label, avail, ui::TYPE_SMALL);
            let content = row![
                self.small(shown, p.foreground),
                self.small(entry.tag.clone(), p.dark_foreground),
            ]
            .spacing(6);
            self.entry(
                content,
                entry.depth,
                current == Some(i),
                Message::JumpTo(entry.line),
            )
        });
        let ground = ui::color(p.dark_background);
        let outline = container(scrollable(column(rows).padding([4, 0])).height(Length::Fill))
            .width(Length::Fixed(if shown { 200.0 } else { 0.0 }))
            .height(Length::Fill)
            .clip(true)
            .style(move |_: &Theme| container::Style::default().background(ground));
        row![outline, self.sources()].into()
    }

    fn sources(&self) -> Element<'_, Message> {
        keyed_column(self.docs.iter().enumerate().map(|(i, doc)| {
            let key = doc.key;
            let editor = doc.editor.view().map(move |e| Message::Editor(key, e));
            let height = if i == self.active {
                Length::Fill
            } else {
                Length::Fixed(0.0)
            };
            (key, container(editor).height(height).clip(true).into())
        }))
        .into()
    }

    /// A frame the accent color paints while this area is the one fullscreen
    /// will use; `accent` (0 to 1) is how far it has turned, while the focus
    /// moves. The quiet color matches the area, so the frame is invisible
    /// until then. Padding keeps the stroke in sight: iced draws it before
    /// the child, and the editor and the diagram would otherwise cover it.
    fn area<'a>(
        &self,
        accent: f32,
        quiet: Rgb,
        fill: Rgb,
        body: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let frame = ui::color(ui::mix(quiet, focus_color(&self.palette, quiet), accent));
        let fill = ui::color(fill);
        container(body)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(AREA_INSET)
            .clip(true)
            .style(move |_: &Theme| container::Style {
                background: Some(fill.into()),
                border: iced::Border {
                    color: frame,
                    width: FRAME,
                    radius: AREA_RADIUS.into(),
                },
                ..container::Style::default()
            })
            .into()
    }

    /// Text for the bars and the sidebar, a size under the editor's.
    pub(super) fn small(&self, s: impl Into<String>, color: Rgb) -> text::Text<'_> {
        text(s.into())
            .font(self.font)
            .size(ui::TYPE_SMALL)
            .color(ui::color(color))
            .wrapping(text::Wrapping::None)
    }

    /// A word in a small pill on the sidebar's ground, as a file's kind.
    fn tag(&self, s: impl Into<String>) -> Element<'_, Message> {
        let p = &self.palette;
        ui::pill(
            text(s.into())
                .font(self.font)
                .size(ui::TYPE_CAPTION)
                .color(ui::color(ui::quiet(p)))
                .wrapping(text::Wrapping::None),
            Some(ui::color(p.background)),
            None,
        )
        .padding([0, 7])
        .into()
    }

    /// `icon` in `color`, at the size of the small text.
    pub(super) fn icon(&self, icon: Icon, color: Rgb) -> Element<'_, Message> {
        match self.icons.get(icon, color) {
            Some(handle) => Image::new(handle)
                .width(icons::SIZE)
                .height(icons::SIZE)
                .into(),
            None => Space::new().width(icons::SIZE).height(icons::SIZE).into(),
        }
    }

    /// The color of a document's icon: the accent while it is in front,
    /// else Mermaid's own or a quiet one.
    fn tint(&self, language: Language, front: bool) -> Rgb {
        let p = &self.palette;
        match (front, language) {
            (true, _) => p.accent,
            (false, Language::Mermaid) => p.magenta,
            (false, Language::PlantUml) => ui::quiet(p),
        }
    }

    /// The sidebar's heading: a folder and its name, small and quiet. A
    /// name too long for the sidebar ends in an ellipsis.
    fn heading(&self, title: &str) -> Element<'_, Message> {
        let quiet = ui::quiet(&self.palette);
        let title = title.to_uppercase();
        let name = responsive(move |size| {
            text(shortened(&title, size.width, HEADING))
                .font(self.font)
                .size(HEADING)
                .color(ui::color(quiet))
                .wrapping(text::Wrapping::None)
                .into()
        });
        container(
            row![
                self.icon(Icon::Folder, quiet),
                container(name).height(HEADING * 1.3)
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(Padding {
            top: 12.0,
            right: 10.0,
            bottom: 8.0,
            left: 10.0,
        })
        .clip(true)
        .into()
    }

    /// A row of the sidebar, a pill: `active` stands out, a click sends
    /// `message`.
    pub(super) fn entry<'a>(
        &self,
        content: impl Into<Element<'a, Message>>,
        depth: usize,
        active: bool,
        message: Message,
    ) -> Element<'a, Message> {
        let p = &self.palette;
        let (chosen, hover) = (
            ui::color(p.lighter_background),
            ui::alpha(p.lighter_background, 0.6),
        );
        button(container(content).clip(true))
            .width(Length::Fill)
            .padding(Padding {
                top: 3.0,
                bottom: 3.0,
                left: 10.0 + 12.0 * depth as f32,
                right: 8.0,
            })
            .on_press(message)
            .style(move |_: &Theme, status| button::Style {
                background: match (active, status) {
                    (true, _) => Some(chosen.into()),
                    (false, button::Status::Hovered | button::Status::Pressed) => {
                        Some(hover.into())
                    }
                    _ => None,
                },
                border: iced::Border {
                    radius: 999.0.into(),
                    ..iced::Border::default()
                },
                ..button::Style::default()
            })
            .into()
    }
}
