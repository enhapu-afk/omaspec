//! Prompt bar, status bar, trouble/error banners, and empty state view.

use iced::widget::{
    Image, button, column, container, mouse_area, responsive, row, text, text_input,
};
use iced::{Alignment, Element, Length, Padding, Theme};
use omaspec_core::Language;
use omaspec_render::export::Format;

use super::{App, Asking, Command, ExportLook, Message, PROMPT, Prompt, plural};
use crate::icons::{self, Icon};
use crate::ui;

const EXPORT_HINT: &str = "Tab: look · Enter exports · Esc cancels";

fn prompt_text(asking: Asking) -> (&'static str, &'static str, &'static str) {
    match asking {
        Asking::SaveAs => ("Save as", "file to save to", "Enter saves · Esc cancels"),
        Asking::Open => (
            "Open",
            "file or folder to open",
            "Enter opens · Ctrl+P finds a file · Esc cancels",
        ),
        Asking::FollowTrace(_) => (
            "Follow a trace",
            "the trace (JSON Lines) to follow as it is written",
            "Enter follows · Esc cancels",
        ),
        Asking::NewProject { language, git } => (
            match (language, git) {
                (Language::PlantUml, false) => "New PlantUML project",
                (Language::PlantUml, true) => "New PlantUML project with git",
                (Language::Mermaid, false) => "New Mermaid project",
                (Language::Mermaid, true) => "New Mermaid project with git",
            },
            "folder for the project",
            "Enter makes it · a folder that is there keeps its files · Esc cancels",
        ),
        Asking::Animation => (
            "Export an animation",
            "where to write it: .webp, .png, .gif or .html",
            "Enter exports · Tab the next container · Esc cancels",
        ),
        Asking::Export(format) => match format {
            Format::Svg => ("Export SVG", "where to write the SVG", EXPORT_HINT),
            Format::Png => ("Export PNG", "where to write the PNG", EXPORT_HINT),
            Format::Jpeg => ("Export JPEG", "where to write the JPEG", EXPORT_HINT),
            Format::Pdf => ("Export PDF", "where to write the PDF", EXPORT_HINT),
            Format::Markdown => (
                "Export Markdown",
                "where to write the Markdown",
                EXPORT_HINT,
            ),
            Format::Zip => ("Export ZIP", "where to write the ZIP", EXPORT_HINT),
            Format::Html => (
                "Export a presentation",
                "where to write the page",
                EXPORT_HINT,
            ),
        },
        Asking::ExportProject => (
            "Export the project",
            "folder for the SVGs and the ZIP",
            EXPORT_HINT,
        ),
        Asking::ExportDir => (
            "Default export folder",
            "folder for all exports (leave empty to save beside each file)",
            "Enter saves · empty resets to each file's folder · Esc cancels",
        ),
        Asking::Rename => (
            "Rename everywhere",
            "the new name",
            "Enter renames it at every use in the project · open tabs stay unsaved · Esc cancels",
        ),
    }
}

impl App {
    pub(super) fn prompt_bar<'a>(&'a self, prompt: &'a Prompt) -> Element<'a, Message> {
        let p = &self.palette;
        let (title, placeholder, hint) = prompt_text(prompt.asking);
        let input = text_input(placeholder, &prompt.input)
            .id(PROMPT)
            .on_input(Message::PromptInput)
            .on_submit(Message::PromptSubmit)
            .font(self.font)
            .size(13)
            .padding(2);
        let note = self.notice.clone().unwrap_or_else(|| hint.into());
        let mut bar = row![self.label(title, p.accent), input]
            .spacing(10)
            .align_y(Alignment::Center);
        let looks = self.prompt_looks(prompt.asking);
        if looks.len() > 1 {
            bar = bar.push(self.look_chips(&looks, prompt.look));
        }
        if prompt.asking == Asking::Animation
            && let Ok(containers) = self.foldable()
        {
            bar = bar.push(self.fold_chips(containers, &prompt.fold));
        }
        ui::bar(bar.push(self.label(note, p.dark_foreground)).into(), p)
    }

    /// The containers an animation can fold, the chosen one lit; a click
    /// takes one.
    pub(super) fn fold_chips(&self, containers: Vec<String>, chosen: &str) -> Element<'_, Message> {
        let p = &self.palette;
        let chips = containers.into_iter().map(|name| {
            let on = name == chosen;
            let words = self.small(
                name.clone(),
                if on {
                    p.bright_foreground
                } else {
                    p.dark_foreground
                },
            );
            let chip = ui::pill(
                words,
                on.then(|| ui::color(p.lighter_background)),
                on.then(|| ui::alpha(p.accent, 0.7)),
            )
            .padding([1, 8]);
            mouse_area(chip)
                .on_press(Message::PromptFold(name))
                .interaction(iced::mouse::Interaction::Pointer)
                .into()
        });
        row(chips).spacing(4).align_y(Alignment::Center).into()
    }

    /// The looks an export can take, the chosen one lit; a click takes one.
    pub(super) fn look_chips(
        &self,
        looks: &[ExportLook],
        chosen: ExportLook,
    ) -> Element<'_, Message> {
        let p = &self.palette;
        let chips = looks.iter().map(|&look| {
            let on = look == chosen;
            let words = self.small(
                look.label(),
                if on {
                    p.bright_foreground
                } else {
                    p.dark_foreground
                },
            );
            let chip = ui::pill(
                words,
                on.then(|| ui::color(p.lighter_background)),
                on.then(|| ui::alpha(p.accent, 0.7)),
            )
            .padding([1, 8]);
            mouse_area(chip)
                .on_press(Message::PromptLook(look))
                .interaction(iced::mouse::Interaction::Pointer)
                .into()
        });
        row(chips).spacing(4).align_y(Alignment::Center).into()
    }

    /// What the status bar tells in place of the diagram's state: the
    /// notice, else the keys of the play that runs; gone once it stops.
    pub(in crate::editor) fn note(&self) -> Option<&str> {
        let paper = &self.doc().paper;
        self.notice.as_deref().or_else(|| {
            paper
                .playing()
                .then(|| super::super::play::keys(paper.tracing(), paper.following().is_some()))
        })
    }

    /// One line of pills, in the shape of the play bar: the language and
    /// kind of the diagram, the cursor, the findings with their count as a
    /// badge; then the diagram's state (or a notice), the zoom, the theme
    /// and the command palette. What keeps the text from drawing is told at
    /// the diagram.
    pub(super) fn status_bar(&self) -> Element<'_, Message> {
        let p = &self.palette;
        let quiet = ui::quiet(p);
        let doc = self.doc();
        let cursor = doc.editor.cursor();
        let lighter = ui::color(p.lighter_background);
        let language = match doc.forced {
            _ if doc.is_document() && doc.kind.is_some() => {
                format!("Markdown · {}", doc.language.name())
            }
            _ if doc.is_document() => "Markdown".to_owned(),
            // A project's file, with the project's map beside it.
            _ if doc.is_project() => "Project".to_owned(),
            Some(_) => format!("{} •", doc.language.name()),
            None => doc.language.name().to_owned(),
        };
        let mut kind: Vec<Element<'_, Message>> = vec![
            Image::new(self.mark.clone()).width(14).height(14).into(),
            self.small(language, p.bright_foreground).into(),
        ];
        if let Some(k) = &doc.kind {
            kind.push(self.small(icons::label(k), quiet).into());
        }
        let (badge, words) = match doc.counts() {
            (0, 0) => (
                ui::badge("✓", p.green, p.background, self.font),
                "no findings".to_owned(),
            ),
            (0, n) => (
                ui::badge(n.to_string(), p.yellow, p.background, self.font),
                plural(n, "finding"),
            ),
            (e, _) => (
                ui::badge(e.to_string(), p.red, p.background, self.font),
                plural(e, "error"),
            ),
        };
        let middle = match self.note() {
            Some(note) => self.small(note, p.light_foreground),
            None => self.small(doc.paper.summary(), quiet),
        };
        let edge = ui::alpha(p.accent, 0.45);
        let hover = ui::color(p.selection);
        let commands = button(
            row![
                self.small("commands", p.bright_foreground),
                ui::badge("Ctrl+Shift+P", p.accent, p.background, self.font),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .padding(Padding {
            top: 3.0,
            right: 4.0,
            bottom: 3.0,
            left: 10.0,
        })
        .on_press(Message::Command(Command::Palette))
        .style(move |_: &Theme, status| button::Style {
            background: Some(match status {
                button::Status::Hovered | button::Status::Pressed => hover.into(),
                _ => lighter.into(),
            }),
            border: iced::Border {
                color: edge,
                width: 1.0,
                radius: 999.0.into(),
            },
            ..button::Style::default()
        });
        let bar = row![
            ui::pill(
                row(kind).spacing(7).align_y(Alignment::Center),
                Some(lighter),
                None
            )
            .padding([3, 10]),
            ui::pill(
                self.small(
                    format!("{}:{}", cursor.row + 1, cursor.col + 1),
                    p.foreground
                ),
                Some(lighter),
                None
            )
            .padding([3, 10]),
            ui::pill(
                row![badge, self.small(words, p.foreground)]
                    .spacing(7)
                    .align_y(Alignment::Center),
                Some(lighter),
                None
            )
            .padding(Padding {
                top: 3.0,
                right: 10.0,
                bottom: 3.0,
                left: 4.0,
            }),
            container(middle)
                .width(Length::Fill)
                .padding([0, 8])
                .clip(true),
            self.small(format!("{:.0} %", doc.paper.zoom_percent()), quiet),
            self.small(self.theme_name.clone(), quiet),
            commands,
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let bg = ui::color(p.dark_background);
        container(bar)
            .width(Length::Fill)
            .padding([5, 8])
            .style(move |_: &Theme| container::Style::default().background(bg))
            .into()
    }

    /// What keeps the text from drawing, at the foot of the diagram: the
    /// line to blame as a badge, what is wrong, and a button to the line.
    /// It floats like the play bar, edged in red, above it while a play
    /// runs.
    pub(super) fn trouble_note(
        &self,
        (line, what): (Option<usize>, String),
        above_play: bool,
    ) -> Element<'_, Message> {
        responsive(move |size| self.trouble_note_in(line, &what, above_play, size.width)).into()
    }

    /// The note of [`Self::trouble_note`] in a pane `width` wide.
    pub(super) fn trouble_note_in(
        &self,
        line: Option<usize>,
        what: &str,
        above_play: bool,
        width: f32,
    ) -> Element<'_, Message> {
        let p = &self.palette;
        let mut parts: Vec<Element<'_, Message>> = Vec::new();
        let badge = line.map(|line| format!("line {}", line + 1));
        // The text is monospace, so its width is known: it takes what the
        // badge and the button leave and wraps beyond that. Left to iced, a
        // wrapping text takes the whole row and pushes the button out.
        let char_width = 12.0 * 0.6;
        let badge_width = badge
            .as_ref()
            .map_or(0.0, |b| b.chars().count() as f32 * 10.5 * 0.6 + 22.0);
        let button_width = if line.is_some() {
            10.0 * char_width + 30.0
        } else {
            0.0
        };
        let room = (width - 52.0 - badge_width - button_width).clamp(char_width * 12.0, 520.0);
        let text_width = (what.chars().count() as f32 * char_width + 2.0).min(room);
        if let Some(badge) = badge {
            parts.push(ui::badge(badge, p.red, p.background, self.font));
        }
        parts.push(
            container(
                self.small(what.to_owned(), p.bright_foreground)
                    .wrapping(text::Wrapping::WordOrGlyph),
            )
            .width(text_width)
            .into(),
        );
        if let Some(line) = line {
            let (lighter, hover) = (ui::color(p.lighter_background), ui::color(p.selection));
            parts.push(
                button(self.small("go to line", p.bright_foreground))
                    .padding([3, 10])
                    .on_press(Message::JumpTo(line))
                    .style(move |_: &Theme, status| button::Style {
                        background: Some(match status {
                            button::Status::Hovered | button::Status::Pressed => hover.into(),
                            _ => lighter.into(),
                        }),
                        border: iced::Border {
                            radius: 999.0.into(),
                            ..iced::Border::default()
                        },
                        ..button::Style::default()
                    })
                    .into(),
            );
        }
        let (fill, edge) = (ui::alpha(p.dark_background, 0.94), ui::alpha(p.red, 0.8));
        let note = container(row(parts).spacing(10).align_y(Alignment::Center))
            .padding(Padding {
                top: 6.0,
                right: 6.0,
                bottom: 6.0,
                left: 10.0,
            })
            .style(move |_: &Theme| {
                container::Style::default()
                    .background(fill)
                    .border(iced::Border {
                        color: edge,
                        width: 1.0,
                        radius: 14.0.into(),
                    })
                    .shadow(iced::Shadow {
                        color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.35),
                        offset: iced::Vector::new(0.0, 4.0),
                        blur_radius: 18.0,
                    })
            });
        container(note)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::End)
            .padding(Padding {
                top: 0.0,
                right: 18.0,
                bottom: if above_play { 76.0 } else { 20.0 },
                left: 18.0,
            })
            .into()
    }

    /// The diagram pane while it has no picture: on an empty page a start
    /// from a template, else what brings the picture.
    pub(super) fn empty_state(&self, blank: bool) -> Element<'_, Message> {
        let p = &self.palette;
        let quiet = ui::quiet(p);
        let (title, line) = if blank {
            (
                "An empty page",
                "Start from a template or an example, or type a diagram.",
            )
        } else {
            (
                "No picture yet",
                "It comes once the text draws; the note below says what stops it.",
            )
        };
        let key = |keys: &str, what: &'static str| -> Element<'_, Message> {
            row![self.keys(keys), self.small(what, quiet)]
                .spacing(8)
                .align_y(Alignment::Center)
                .into()
        };
        let mut parts: Vec<Element<'_, Message>> = vec![
            Image::new(self.mark_large.clone())
                .width(44)
                .height(44)
                .into(),
            text(title)
                .font(self.font)
                .size(15)
                .color(ui::color(p.bright_foreground))
                .into(),
            self.small(line, quiet).into(),
        ];
        if blank {
            let (lighter, hover, edge) = (
                ui::color(p.lighter_background),
                ui::color(p.selection),
                ui::alpha(p.accent, 0.45),
            );
            let start = |language: Language, icon: Icon| -> Element<'_, Message> {
                button(
                    row![
                        self.icon(icon, p.accent),
                        self.small(language.name(), p.bright_foreground)
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding([5, 14])
                .on_press(Message::Command(Command::StartFrom(language)))
                .style(move |_: &Theme, status| button::Style {
                    background: Some(match status {
                        button::Status::Hovered | button::Status::Pressed => hover.into(),
                        _ => lighter.into(),
                    }),
                    border: iced::Border {
                        color: edge,
                        width: 1.0,
                        radius: 999.0.into(),
                    },
                    ..button::Style::default()
                })
                .into()
            };
            let examples = button(
                row![
                    self.icon(Icon::Gallery, p.accent),
                    self.small("Examples", p.bright_foreground)
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([5, 14])
            .on_press(Message::Command(Command::Gallery))
            .style(move |_: &Theme, status| button::Style {
                background: Some(match status {
                    button::Status::Hovered | button::Status::Pressed => hover.into(),
                    _ => lighter.into(),
                }),
                border: iced::Border {
                    color: edge,
                    width: 1.0,
                    radius: 999.0.into(),
                },
                ..button::Style::default()
            });
            parts.push(
                row![
                    start(Language::PlantUml, Icon::State),
                    start(Language::Mermaid, Icon::Flow),
                    examples,
                ]
                .spacing(10)
                .into(),
            );
            parts.push(
                column![
                    key("Ctrl+O", "opens a file"),
                    key("Ctrl+P", "finds a diagram"),
                    key("Ctrl+Shift+E", "browses the examples"),
                ]
                .spacing(6)
                .into(),
            );
        } else {
            parts.push(
                column![
                    key("F8", "goes to the next finding"),
                    key("Ctrl+Enter", "draws now")
                ]
                .spacing(6)
                .into(),
            );
        }
        container(column(parts).spacing(12).align_x(Alignment::Center))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .into()
    }
}
