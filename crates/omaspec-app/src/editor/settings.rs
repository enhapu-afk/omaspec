//! The settings dialog (`Ctrl+,` or *Edit → Settings…*): a single card over
//! the window grouping appearance, window areas and default diagram views,
//! all backed by the session's live switches.

use iced::keyboard::{Key, Modifiers, key::Named};
use iced::widget::{Space, button, column, container, mouse_area, opaque, row, scrollable, text};
use iced::{Alignment, Element, Length, Theme};

use super::{App, Command, Message};
use crate::ui;

/// Keys while the settings card is open: Escape or `Ctrl+,` closes it.
pub(super) fn key(key: &Key, mods: Modifiers) -> Option<Command> {
    let ctrl = mods.control() && !mods.alt() && !mods.shift();
    match key.as_ref() {
        Key::Named(Named::Escape) => Some(Command::Cancel),
        Key::Character(c) if ctrl && c == "," => Some(Command::Settings),
        _ => None,
    }
}

impl App {
    pub(super) fn toggle_settings(&mut self) {
        self.settings_open = !self.settings_open;
        if self.settings_open {
            self.menu = None;
            self.gallery = None;
            self.close_picker();
        }
    }

    pub(super) fn settings_view(&self) -> Element<'_, Message> {
        let p = &self.palette;
        let heading = |title: &'static str| -> Element<'_, Message> {
            text(title)
                .font(self.font)
                .size(ui::TYPE_SUBHEAD)
                .color(ui::color(p.accent))
                .into()
        };
        let switch = |label: &'static str,
                      hint: &'static str,
                      on: bool,
                      cmd: Command|
         -> Element<'_, Message> {
            let state_text = if on { "On" } else { "Off" };
            let pill_fill = if on {
                Some(ui::color(p.accent))
            } else {
                Some(ui::color(p.dark_background))
            };
            let pill_ink = if on { p.background } else { ui::quiet(p) };
            let badge = ui::pill(
                text(state_text)
                    .font(self.font)
                    .size(ui::TYPE_SMALL)
                    .color(ui::color(pill_ink)),
                pill_fill,
                Some(ui::alpha(p.accent, if on { 0.8 } else { 0.35 })),
            )
            .padding([2, 10]);
            let left = column![
                text(label)
                    .font(self.font)
                    .size(ui::TYPE_BODY)
                    .color(ui::color(p.foreground)),
                text(hint)
                    .font(self.font)
                    .size(ui::TYPE_SMALL)
                    .color(ui::color(ui::quiet(p))),
            ]
            .spacing(2)
            .width(Length::Fill);
            let hover = ui::alpha(p.lighter_background, 0.55);
            button(
                row![left, badge]
                    .spacing(16)
                    .align_y(Alignment::Center)
                    .width(Length::Fill),
            )
            .width(Length::Fill)
            .padding([8, 12])
            .on_press(Message::Command(cmd))
            .style(move |_: &Theme, status| button::Style {
                background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                    .then(|| hover.into()),
                border: iced::Border {
                    radius: 8.0.into(),
                    ..Default::default()
                },
                ..button::Style::default()
            })
            .into()
        };

        let close_btn = ui::hint(
            button(
                text("×")
                    .font(self.font)
                    .size(ui::TYPE_SUBHEAD)
                    .color(ui::color(p.foreground)),
            )
            .padding([2, 8])
            .on_press(Message::Command(Command::Cancel))
            .style(|_: &Theme, status| button::Style {
                background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                    .then(|| iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08).into()),
                border: iced::Border {
                    radius: 6.0.into(),
                    ..Default::default()
                },
                ..button::Style::default()
            }),
            "Close settings · Esc",
            p,
            self.font,
            iced::widget::tooltip::Position::Bottom,
        );

        let header = row![
            column![
                text("Settings")
                    .font(self.font)
                    .size(ui::TYPE_TITLE)
                    .color(ui::color(p.bright_foreground)),
                text(format!(
                    "{} · Active theme: {}",
                    crate::ABOUT_VERSION,
                    self.theme_name
                ))
                .font(self.font)
                .size(ui::TYPE_SMALL)
                .color(ui::color(ui::quiet(p))),
            ]
            .spacing(2),
            Space::new().width(Length::Fill),
            close_btn,
        ]
        .align_y(Alignment::Center);

        let theme_chip =
            |title: &'static str, value: Option<&'static str>| -> Element<'_, Message> {
                let active = self.chosen_theme.as_deref() == value;
                let fill = if active {
                    Some(ui::color(p.accent))
                } else {
                    Some(ui::color(p.dark_background))
                };
                let ink = if active { p.background } else { p.foreground };
                let edge = Some(ui::alpha(p.accent, if active { 0.85 } else { 0.3 }));
                button(
                    ui::pill(
                        text(title)
                            .font(self.font)
                            .size(ui::TYPE_SMALL)
                            .color(ui::color(ink)),
                        fill,
                        edge,
                    )
                    .padding([3, 10]),
                )
                .padding(0)
                .on_press(Message::ChooseTheme(value.map(str::to_owned)))
                .style(|_: &Theme, _| button::Style::default())
                .into()
            };
        let mut theme_row = row![theme_chip("Auto", None)].spacing(6);
        for bundled in omaspec_theme::BUNDLED_THEMES {
            theme_row = theme_row.push(theme_chip(bundled.title, Some(bundled.name)));
        }
        let theme_row = theme_row.wrap();

        let sections = column![
            heading("Appearance"),
            column![
                text("Window palette")
                    .font(self.font)
                    .size(ui::TYPE_BODY)
                    .color(ui::color(p.foreground)),
                text("Auto follows Omarchy on Linux or system light/dark on other desktops")
                    .font(self.font)
                    .size(ui::TYPE_SMALL)
                    .color(ui::color(ui::quiet(p))),
                theme_row,
            ]
            .spacing(4)
            .padding([6, 12]),
            switch(
                "Follow active theme colors",
                "Tint diagrams on screen with the active palette without changing files",
                self.follow_theme,
                Command::FollowTheme,
            ),
            switch(
                "Smooth motion and glides",
                "Animate caret highlights, folds and diagram transitions",
                self.look.motion,
                Command::Motion,
            ),
            Space::new().height(6),
            heading("Window"),
            switch(
                "Project sidebar",
                "Show the project folder tree beside the editor (Ctrl+B)",
                self.sidebar_open(),
                Command::ToggleSidebar,
            ),
            switch(
                "Menu bar",
                if cfg!(windows) {
                    "Keep File, Edit, View, Diagram, Project and Help visible"
                } else {
                    "Keep File, Edit, View, Diagram, Project and Help visible (Alt)"
                },
                self.bar_shown,
                Command::ToggleMenuBar,
            ),
            switch(
                "Diagram toolbar",
                "Show zoom, play, unfold, copy and export tools with the menu bar",
                self.toolbar,
                Command::ToggleToolbar,
            ),
            switch(
                "Source outline",
                "List participants, states and containers beside the source",
                self.outline_shown,
                Command::Outline,
            ),
            switch(
                "Word wrap",
                "Wrap long lines in the text editor to fit the pane (Alt+Z)",
                self.look.word_wrap,
                Command::WordWrap,
            ),
            Space::new().height(6),
            heading("Diagram defaults"),
            switch(
                "Keep headings in sight",
                "Hold lifelines and headers at the pane edge on long diagrams",
                self.look.bands,
                Command::KeepBands,
            ),
            switch(
                "JSON and YAML nested boxes",
                "Draw data structures as nested cards instead of a tree",
                self.look.views.nested,
                Command::JsonLayout,
            ),
            switch(
                "State machines as tables",
                "Show states down and events across instead of boxes and arrows",
                self.look.views.table,
                Command::StateTable,
            ),
            switch(
                "State machines on an orbit ring",
                "Lay the life cycle around a circle",
                self.look.views.orbit,
                Command::StateOrbit,
            ),
            Space::new().height(6),
            heading("Export"),
            {
                let export_value = match &self.export_dir {
                    Some(dir) => super::home_relative(dir),
                    None => "Same folder as the diagram file (default)".into(),
                };
                let action_btn = |label: &'static str, primary: bool, cmd: Command| {
                    let fill = if primary {
                        Some(ui::color(p.accent))
                    } else {
                        Some(ui::color(p.dark_background))
                    };
                    let ink = if primary { p.background } else { p.foreground };
                    let edge = Some(ui::alpha(p.accent, if primary { 0.85 } else { 0.35 }));
                    button(
                        ui::pill(
                            text(label)
                                .font(self.font)
                                .size(ui::TYPE_SMALL)
                                .color(ui::color(ink)),
                            fill,
                            edge,
                        )
                        .padding([3, 10]),
                    )
                    .padding(0)
                    .on_press(Message::Command(cmd))
                    .style(|_: &Theme, _| button::Style::default())
                };
                let mut actions = row![action_btn("Choose…", true, Command::SetExportDir)]
                    .spacing(6)
                    .align_y(Alignment::Center);
                if self.export_dir.is_some() {
                    actions = actions.push(action_btn("Reset", false, Command::ClearExportDir));
                }
                row![
                    column![
                        text("Default export folder")
                            .font(self.font)
                            .size(ui::TYPE_BODY)
                            .color(ui::color(p.foreground)),
                        text(export_value)
                            .font(self.font)
                            .size(ui::TYPE_SMALL)
                            .color(ui::color(ui::quiet(p))),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    actions,
                ]
                .spacing(12)
                .align_y(Alignment::Center)
                .padding([8, 12])
            },
        ]
        .spacing(4);

        let card_bg = ui::color(p.background);
        let card_edge = ui::alpha(p.accent, 0.45);
        let card =
            container(column![header, scrollable(sections).height(Length::Shrink),].spacing(14))
                .width(Length::Fixed(560.0))
                .max_height(600.0)
                .padding(20)
                .style(move |_: &Theme| {
                    container::Style::default()
                        .background(card_bg)
                        .border(iced::Border {
                            color: card_edge,
                            width: 1.0,
                            radius: 12.0.into(),
                        })
                        .shadow(iced::Shadow {
                            color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.45),
                            offset: iced::Vector::new(0.0, 8.0),
                            blur_radius: 28.0,
                        })
                });

        let scrim = iced::Color::from_rgba(0.0, 0.0, 0.0, 0.42);
        opaque(
            mouse_area(
                container(mouse_area(card).on_press(Message::Noop))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center)
                    .padding(24)
                    .style(move |_: &Theme| container::Style::default().background(scrim)),
            )
            .on_press(Message::Command(Command::Cancel)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_comma_and_escape_close_settings() {
        let comma = Key::Character(",".into());
        assert_eq!(key(&comma, Modifiers::CTRL), Some(Command::Settings));
        assert_eq!(
            key(&Key::Named(Named::Escape), Modifiers::empty()),
            Some(Command::Cancel)
        );
    }
}
