//! Project file tree sidebar and scrollable tab strip.

use std::path::{Path, PathBuf};

use iced::widget::{Image, Space, column, container, mouse_area, responsive, row, scrollable};
use iced::{Alignment, Element, Length, Padding, Theme};
use omaspec_core::Language;

use super::widgets::tab_wheel;
use super::{App, Command, Message, TABS, shortened};
use crate::icons::{self, Icon};
use crate::ui;

impl App {
    pub(super) fn project(&self) -> Element<'_, Message> {
        let p = &self.palette;
        let quiet = ui::quiet(p);
        let hint = |s: &str| -> Element<'_, Message> {
            container(self.small(s, quiet))
                .padding(Padding {
                    top: 0.0,
                    right: 10.0,
                    bottom: 6.0,
                    left: 10.0,
                })
                .into()
        };
        let Some(folder) = &self.folder else {
            return column![self.heading("project"), hint("Ctrl+Shift+O opens a folder")]
                .padding([0, 8])
                .height(Length::Fill)
                .into();
        };
        let name = folder.file_name().map_or_else(
            || folder.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let empty = self
            .tree
            .get(Path::new(""))
            .is_none_or(|listing| listing.children.is_empty() && listing.more == 0);
        let body: Element<'_, Message> = if empty {
            container(hint("this folder is empty"))
                .height(Length::Fill)
                .into()
        } else {
            // The kinds of the files show only where every name fits
            // beside its kind; names wider than the sidebar end in an ellipsis.
            responsive(move |size| {
                let tags = self.widest_row(Path::new(""), 0) <= size.width;
                scrollable(
                    column(self.project_rows(Path::new(""), 0, tags, size.width))
                        .spacing(1)
                        .padding(Padding::ZERO.bottom(4)),
                )
                .height(Length::Fill)
                .into()
            })
            .into()
        };
        let title = match (&self.help, &self.project_name) {
            (Some(_), _) => "Omaspec help",
            (None, Some(project)) => project.as_str(),
            (None, None) => name.as_str(),
        };
        let mut parts = vec![self.heading(title)];
        // In Help Omaspec the line under the heading leads back.
        if let Some(help) = &self.help {
            let back = match &help.back {
                Some(dir) => format!(
                    "← back to {}",
                    dir.file_name().map_or_else(
                        || dir.display().to_string(),
                        |n| n.to_string_lossy().into_owned()
                    )
                ),
                None => "← leave Help Omaspec".into(),
            };
            parts.push(self.entry(
                self.small(back, p.accent),
                0,
                false,
                Message::Command(Command::LeaveHelp),
            ));
        }
        parts.push(body);
        // In a project, point quietly at the file picker from the footer
        // until it has been used once.
        if self.help.is_none() && !empty && !self.picked {
            parts.push(
                container(
                    self.entry(
                        row![self.keys("Ctrl+P"), self.small("find files", quiet)]
                            .spacing(6)
                            .align_y(Alignment::Center),
                        0,
                        false,
                        Message::Command(Command::Pick),
                    ),
                )
                .padding(Padding {
                    top: 4.0,
                    bottom: 8.0,
                    ..Padding::ZERO
                })
                .into(),
            );
        }
        column(parts).padding([0, 8]).height(Length::Fill).into()
    }

    /// How wide the widest file row under `dir` is with its kind beside
    /// the name, about: a monospace character is 0.6 of the text's size.
    pub(super) fn widest_row(&self, dir: &Path, depth: usize) -> f32 {
        let Some(listing) = self.tree.get(dir) else {
            return 0.0;
        };
        let mut widest: f32 = 0.0;
        for child in &listing.children {
            let rel = dir.join(&child.name);
            if child.dir {
                if self.open_dirs.contains(&rel) {
                    widest = widest.max(self.widest_row(&rel, depth + 1));
                }
            } else if let Some(kind) = &child.kind {
                let name = child.name.chars().count() as f32 * 12.0 * 0.6;
                let tag = icons::label(kind).chars().count() as f32 * 10.5 * 0.6 + 14.0;
                let around = 10.0 + 12.0 * depth as f32 + 8.0 + icons::SIZE + 16.0 + 12.0;
                widest = widest.max(around + name + tag);
            }
        }
        widest
    }

    /// The rows under `dir` (relative to the project; empty is the root),
    /// with the files' kinds if `tags`. Names wider than `width` end in an
    /// ellipsis and carry a tooltip with the full name.
    pub(super) fn project_rows(
        &self,
        dir: &Path,
        depth: usize,
        tags: bool,
        width: f32,
    ) -> Vec<Element<'_, Message>> {
        let Some(folder) = &self.folder else {
            return Vec::new();
        };
        let Some(listing) = self.tree.get(dir) else {
            return Vec::new();
        };
        let p = &self.palette;
        let quiet = ui::quiet(p);
        let active = self.doc().path.as_deref();
        let mut rows = Vec::new();
        let pad = 18.0 + 12.0 * depth as f32;
        for child in &listing.children {
            let rel = if dir.as_os_str().is_empty() {
                PathBuf::from(&child.name)
            } else {
                dir.join(&child.name)
            };
            if child.dir {
                let open = self.open_dirs.contains(&rel);
                let mark = if open { "▾" } else { "▸" };
                let avail = (width - pad - 18.0).max(0.0);
                let shown = shortened(&child.name, avail, ui::TYPE_SMALL);
                let clipped = shown != child.name;
                let content = row![self.small(mark, quiet), self.small(shown, p.foreground),]
                    .spacing(6)
                    .align_y(Alignment::Center);
                let row = self.entry(content, depth, false, Message::ToggleDir(rel.clone()));
                rows.push(if clipped {
                    ui::hint(
                        row,
                        child.name.clone(),
                        p,
                        self.font,
                        iced::widget::tooltip::Position::Right,
                    )
                } else {
                    row
                });
                if open {
                    rows.extend(self.project_rows(&rel, depth + 1, tags, width));
                }
            } else {
                let path = folder.join(&rel);
                let front = active == Some(path.as_path());
                let open = self.docs.iter().any(|doc| doc.path.as_ref() == Some(&path));
                let icon = match Language::from_file_name(&child.name) {
                    Some(language) => {
                        self.icon(Icon::of(child.kind.as_ref()), self.tint(language, front))
                    }
                    None => Space::new().width(icons::SIZE).height(icons::SIZE).into(),
                };
                let tag_w = child.kind.as_ref().filter(|_| tags).map_or(0.0, |kind| {
                    icons::label(kind).chars().count() as f32 * ui::TYPE_CAPTION * 0.6 + 14.0 + 8.0
                });
                let avail = (width - pad - icons::SIZE - 8.0 - tag_w - 4.0).max(0.0);
                let shown = shortened(&child.name, avail, ui::TYPE_SMALL);
                let clipped = shown != child.name;
                let name = self.small(
                    shown,
                    if open {
                        p.bright_foreground
                    } else {
                        p.foreground
                    },
                );
                let mut content = vec![icon, container(name).width(Length::Fill).clip(true).into()];
                if let Some(kind) = child.kind.as_ref().filter(|_| tags) {
                    content.push(self.tag(icons::label(kind)));
                }
                let row = self.entry(
                    row(content).spacing(8).align_y(Alignment::Center),
                    depth,
                    front,
                    Message::Open(path),
                );
                rows.push(if clipped {
                    ui::hint(
                        row,
                        child.name.clone(),
                        p,
                        self.font,
                        iced::widget::tooltip::Position::Right,
                    )
                } else {
                    row
                });
            }
        }
        if listing.more > 0 {
            let content = self.small(format!("{} more · Ctrl+P", listing.more), quiet);
            rows.push(self.entry(content, depth, false, Message::Command(Command::Pick)));
        }
        rows
    }

    /// The Omaspec mark, about the height of the status line.
    pub(super) fn mark(&self) -> Element<'_, Message> {
        Image::new(self.mark.clone()).width(18).height(18).into()
    }

    /// The tabs, pills on the bar's background, in the shape of the play
    /// bar's options. The one in front is filled and edged in the accent,
    /// which fades over from the tab before it; a tab under the mouse is
    /// brighter. Each shows the kind of its diagram, its findings as a
    /// badge, and at its end the close button, or a dot while it is unsaved.
    ///
    /// The bar keeps the window's width and scrolls sideways once the tabs
    /// no longer fit, so a narrower window (the diagram beside it, under a
    /// tiling compositor) does not push later tabs out of reach. The wheel
    /// scrolls it, and so does a sideways touchpad gesture.
    pub(super) fn tabs(&self) -> Element<'_, Message> {
        let p = &self.palette;
        let quiet = ui::quiet(p);
        let lit = self.tab_fade.interpolate(0.0, 1.0, crate::clock::now());
        let tabs = self.docs.iter().enumerate().map(|(i, doc)| {
            let active = i == self.active;
            let hovered = self.hovered_tab == Some(i);
            let front = if active {
                lit
            } else if self.left_tab == Some(doc.key) {
                1.0 - lit
            } else {
                0.0
            };
            let rest = if hovered { p.foreground } else { quiet };
            let mut parts: Vec<Element<'_, Message>> = vec![
                self.icon(
                    Icon::of(doc.kind.as_ref()),
                    self.tint(doc.language, front > 0.5),
                ),
                self.small(doc.name(), ui::mix(rest, p.bright_foreground, front))
                    .into(),
            ];
            match doc.counts() {
                (0, 0) => {}
                (0, n) => parts.push(ui::badge(n.to_string(), p.yellow, p.background, self.font)),
                (e, _) => parts.push(ui::badge(e.to_string(), p.red, p.background, self.font)),
            }
            let end: Element<'_, Message> = if hovered || (active && !doc.modified) {
                ui::hint(
                    mouse_area(
                        container(self.small("×", p.foreground))
                            .width(14)
                            .align_x(Alignment::Center),
                    )
                    .on_press(Message::Close(i))
                    .on_middle_press(Message::Close(i))
                    .interaction(iced::mouse::Interaction::Pointer),
                    "Close tab · Ctrl+W",
                    p,
                    self.font,
                    iced::widget::tooltip::Position::Bottom,
                )
            } else if doc.modified {
                container(ui::pill(
                    Space::new().width(7).height(7),
                    Some(ui::color(p.foreground)),
                    None,
                ))
                .width(14)
                .align_x(Alignment::Center)
                .into()
            } else {
                Space::new().width(14).into()
            };
            parts.push(end);
            let pill = ui::pill(
                row(parts).spacing(8).align_y(Alignment::Center),
                Some(ui::alpha(p.lighter_background, front)),
                Some(ui::alpha(p.accent, 0.45 * front)),
            )
            .padding(Padding {
                top: 5.0,
                right: 8.0,
                bottom: 5.0,
                left: 12.0,
            });
            container(
                mouse_area(pill)
                    .on_press(Message::Select(i))
                    .on_middle_press(Message::Close(i))
                    .on_enter(Message::HoverTab(i, true))
                    .on_exit(Message::HoverTab(i, false))
                    .interaction(iced::mouse::Interaction::Pointer),
            )
            .id(super::super::tab_id(doc.key))
            .into()
        });
        let bg = ui::color(p.dark_background);
        // The bar only grows downwards while the tabs overflow, so a short
        // row looks as it did. The scroller then sits under the names.
        container(tab_wheel::TabWheel::new(
            scrollable(
                row(tabs)
                    .spacing(4)
                    .padding([7, 8])
                    .align_y(Alignment::Center),
            )
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new()
                    .width(6)
                    .scroller_width(6)
                    .spacing(2),
            ))
            .id(TABS)
            .width(Length::Fill)
            .anchor_left(),
        ))
        .width(Length::Fill)
        .style(move |_: &Theme| container::Style::default().background(bg))
        .into()
    }
}
