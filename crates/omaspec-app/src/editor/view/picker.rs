//! Command/file/symbol picker overlay and highlighted match labels.

use iced::widget::{column, container, mouse_area, opaque, rich_text, row, text, text_input};
use iced::{Alignment, Element, Font, Length, Padding, Theme};
use omaspec_theme::Rgb;

use super::super::picker::Kind;
use super::{App, Message, PICKER, REPLACE, plural};
use crate::icons::{self, Icon};
use crate::ui;

impl App {
    /// A field of the picker: a pill on the lighter ground, the text in it
    /// without a frame of its own.
    pub(in crate::editor) fn field<'a>(
        &self,
        input: text_input::TextInput<'a, Message>,
    ) -> text_input::TextInput<'a, Message> {
        let p = &self.palette;
        let (quiet, value, selection) = (
            ui::color(ui::quiet(p)),
            ui::color(p.bright_foreground),
            ui::color(p.selection),
        );
        input
            .font(self.font)
            .size(13)
            .padding([3, 4])
            .style(move |_: &Theme, _| text_input::Style {
                background: iced::Color::TRANSPARENT.into(),
                border: iced::Border::default(),
                icon: quiet,
                placeholder: quiet,
                value,
                selection,
            })
    }

    /// `label` with the typed letters (`lit`) in the accent, and a
    /// command's group (`Skin:`) quiet.
    pub(super) fn lit_label(
        &self,
        label: &str,
        lit: &[usize],
        grouped: bool,
        chosen: bool,
    ) -> Element<'_, Message> {
        let p = &self.palette;
        let quiet = ui::quiet(p);
        let ink = if chosen {
            p.bright_foreground
        } else {
            p.foreground
        };
        let group = if grouped {
            label.find(": ").map_or(0, |i| label[..=i].chars().count())
        } else {
            0
        };
        let bold = Font {
            weight: iced::font::Weight::Bold,
            ..self.font
        };
        let mut spans: Vec<text::Span<'_, (), Font>> = Vec::new();
        let mut run = String::new();
        let mut style: Option<(Rgb, bool)> = None;
        let mut flush = |run: &mut String, style: Option<(Rgb, bool)>| {
            if let Some((color, strong)) = style.filter(|_| !run.is_empty()) {
                let piece = text::Span::new(std::mem::take(run)).color(ui::color(color));
                spans.push(if strong { piece.font(bold) } else { piece });
            }
        };
        for (i, c) in label.chars().enumerate() {
            let now = if lit.contains(&i) {
                (p.accent, true)
            } else if i < group {
                (quiet, false)
            } else {
                (ink, false)
            };
            if style != Some(now) {
                flush(&mut run, style);
                style = Some(now);
            }
            run.push(c);
        }
        flush(&mut run, style);
        rich_text(spans)
            .font(self.font)
            .size(13)
            .wrapping(text::Wrapping::None)
            .into()
    }

    /// A command's keys in a pill outlined in the muted color.
    pub(in crate::editor) fn keys(&self, keys: &str) -> Element<'_, Message> {
        let p = &self.palette;
        ui::pill(
            text(keys.to_owned())
                .font(self.font)
                .size(10.5)
                .color(ui::color(ui::quiet(p)))
                .wrapping(text::Wrapping::None),
            None,
            Some(ui::color(p.muted)),
        )
        .padding([0, 7])
        .into()
    }

    /// The file picker or the command palette over the window, floating
    /// like the play bar; a click beside it closes it. The typed letters
    /// light up in each row, the commands chosen lately lead the list.
    pub(super) fn picker_view(&self) -> Element<'_, Message> {
        let Some(picker) = &self.picker else {
            return column![].into();
        };
        let p = &self.palette;
        let quiet = ui::quiet(p);
        let lighter = ui::color(p.lighter_background);
        let input = self.field(
            text_input(picker.placeholder, &picker.query)
                .id(PICKER)
                .on_input(Message::PickerInput)
                .on_submit(Message::PickerSubmit),
        );
        let search = ui::pill(
            row![self.icon(Icon::Search, quiet), input]
                .spacing(8)
                .align_y(Alignment::Center),
            Some(lighter),
            None,
        )
        .padding([3, 12]);
        let commands = picker.kind == Kind::Commands;
        let list = picker.visible().map(|(row_at, item)| {
            let chosen = row_at == picker.selected;
            let mut parts: Vec<Element<'_, Message>> = vec![
                container(self.lit_label(&item.label, &picker.lit(&item.label), commands, chosen))
                    .width(Length::Fill)
                    .clip(true)
                    .into(),
            ];
            if picker.is_recent(row_at) {
                parts.push(self.small("recent", quiet).into());
            }
            if !item.hint.is_empty() {
                parts.push(if commands {
                    self.keys(&item.hint)
                } else {
                    self.small(item.hint.clone(), quiet).into()
                });
            }
            self.entry(
                row(parts).spacing(10).align_y(Alignment::Center),
                0,
                chosen,
                Message::PickerClick(row_at),
            )
        });
        let rows: Element<'_, Message> = column(list).spacing(1).into();
        let count = match (picker.kind, picker.count()) {
            (Kind::Files, 0) if self.folder.is_none() => "no folder: Ctrl+O opens one".to_owned(),
            (Kind::Search, 0) if picker.query.is_empty() => {
                if picker.placeholder == "find in the project" {
                    "type to search every file of the project, the open tabs first".to_owned()
                } else {
                    "type to search the text of all tabs".to_owned()
                }
            }
            (_, 0) => "no match".to_owned(),
            (Kind::Files, n) => format!("{n} {}", plural(n, "file")),
            (Kind::Commands, n) => format!("{n} {}", plural(n, "command")),
            (Kind::Versions, n) => format!("{n} {}", plural(n, "version")),
            (Kind::Traces, n) => format!("{n} {}", plural(n, "trace")),
            (Kind::Colors, _) => "Enter colors the box; Ctrl+Z undoes it".to_owned(),
            (Kind::Places, n) => format!("{n} {}; Enter goes there", plural(n, "place")),
            (Kind::NewProject, _) => "Enter, then name its folder".to_owned(),
            (Kind::ExportLook, _) => "Enter, then choose where to save".to_owned(),
            (Kind::Fold, n) => format!(
                "{n} {}; Enter, then choose where to save",
                plural(n, "container")
            ),
            (Kind::Search, n) if n >= super::super::search::MAX_HITS => {
                format!("the first {n} hits")
            }
            (Kind::Search, n) => format!("{n} {}", plural(n, "hit")),
            (Kind::Labels, n) => format!("{n} {} · Enter lights it", plural(n, "label")),
            (Kind::Changes, n) => {
                format!(
                    "{n} {} · Enter shows it, next to the version before",
                    plural(n, "change")
                )
            }
        };
        let count = match &picker.replace {
            Some(_) => {
                format!("{count} · Enter in the second field replaces them all · Tab switches")
            }
            None => count,
        };
        let replace: Element<'_, Message> = match &picker.replace {
            // The arrow stands where the field above has its glass: what
            // is typed here is what the hits turn into, not one of them.
            Some(with) => ui::pill(
                row![
                    container(self.label("→", quiet))
                        .width(icons::SIZE)
                        .align_x(Alignment::Center),
                    self.field(
                        text_input("replace with", with)
                            .id(REPLACE)
                            .on_input(Message::ReplaceInput)
                            .on_submit(Message::ReplaceSubmit),
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                Some(lighter),
                None,
            )
            .padding([3, 12])
            .into(),
            None => column![].into(),
        };
        let (fill, edge) = (ui::color(p.dark_background), ui::alpha(p.accent, 0.45));
        let panel = container(
            column![
                search,
                replace,
                rows,
                container(self.small(count, quiet)).padding([2, 12]),
            ]
            .spacing(6),
        )
        .width(Length::Fixed(620.0))
        .padding(10)
        .style(move |_: &Theme| {
            container::Style::default()
                .background(fill)
                .border(iced::Border {
                    color: edge,
                    width: 1.0,
                    radius: 14.0.into(),
                })
                .shadow(iced::Shadow {
                    color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.4),
                    offset: iced::Vector::new(0.0, 8.0),
                    blur_radius: 28.0,
                })
        });
        let backdrop = mouse_area(
            container(opaque(panel))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .padding(Padding {
                    top: 60.0,
                    ..Padding::ZERO
                }),
        )
        .on_press(Message::Command(super::Command::Cancel));
        backdrop.into()
    }
}
