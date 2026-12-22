//! Active palette, skin packs, live skin previews and editor font updates.

use iced::{Font, Task};
use omaspec_core::skin::{self, Pack};
use omaspec_theme::{Palette, Theme as Omarchy};

use super::doc::Look;
use super::{App, Command, Message, menu};
use crate::icons::Icons;
use crate::look::Hex;
use crate::ui;

/// The icons in the colors the window draws them in, at its `scale`.
pub(super) fn icons_for(p: &Palette, scale: f32) -> Icons {
    Icons::new(&[p.accent, p.magenta, ui::quiet(p), p.foreground], scale)
}

impl App {
    /// The skin the menu points at, shown in the pane before it is chosen.
    pub(super) fn preview_pointed(&mut self) {
        let pointed = self.menu.as_ref().and_then(menu::Open::chosen);
        let Some(Command::Skin(pack)) = pointed else {
            self.end_preview();
            return;
        };
        if self.doc().is_project() || self.doc().is_document() {
            return;
        }
        let hex = self.hex_colors();
        let colors = hex.colors();
        let doc = self.doc();
        let (key, language) = (doc.key, doc.language);
        let mut text = doc.text();
        let Some((range, new)) = skin::edit(&text, language, pack, &colors) else {
            self.end_preview();
            return;
        };
        text.replace_range(range, &new);
        self.previewing = Some(key);
        self.dispatch(key, &text, language);
    }

    /// The pane shows its diagram's own picture again, if a skin was
    /// previewed in it.
    pub(super) fn end_preview(&mut self) {
        let Some(key) = self.previewing.take() else {
            return;
        };
        let Some(doc) = self.find(key) else {
            return;
        };
        let (text, language) = (doc.text(), doc.language);
        self.dispatch(key, &text, language);
    }

    /// Puts `pack` into the source (one undo step), replacing a pack
    /// there, or takes it out.
    pub(super) fn skin(&mut self, pack: Option<Pack>) -> Task<Message> {
        let hex = self.hex_colors();
        let colors = hex.colors();
        let doc = self.doc();
        let key = doc.key;
        let Some(edit) = skin::edit(&doc.text(), doc.language, pack, &colors) else {
            self.notice = Some(match pack {
                Some(p) => format!("the {} skin is in already", p.name()),
                None => "no skin to remove".into(),
            });
            return Task::none();
        };
        self.doc_mut().replace(vec![edit]);
        self.edited(key);
        self.notice = Some(match pack {
            Some(p) => format!("skin: {} (Ctrl+Z undoes it)", p.name()),
            None => "skin removed".into(),
        });
        self.render(key, false)
    }

    pub(super) fn reload_theme(&mut self) {
        let omarchy = match &self.chosen_theme {
            Some(name) => Omarchy::bundled(name).unwrap_or_else(Omarchy::load_current),
            None => {
                let current = Omarchy::load_current();
                match &current.source {
                    omaspec_theme::Source::Omarchy { .. } => current,
                    omaspec_theme::Source::Fallback { .. } => Omarchy::for_system(self.system_mode),
                }
            }
        };
        self.apply_omarchy(omarchy);
    }

    pub(super) fn set_system_theme(&mut self, mode: iced::theme::Mode) -> Task<Message> {
        self.system_mode = match mode {
            iced::theme::Mode::Light => omaspec_theme::Mode::Light,
            _ => omaspec_theme::Mode::Dark,
        };
        if self.chosen_theme.is_none() && omaspec_theme::current_dir().is_none_or(|d| !d.is_dir()) {
            self.apply_omarchy(Omarchy::for_system(self.system_mode));
            return self.draw_thumbs();
        }
        Task::none()
    }

    pub(super) fn choose_theme(&mut self, chosen: Option<String>) -> Task<Message> {
        self.chosen_theme = chosen;
        self.keep_session();
        self.reload_theme();
        self.draw_thumbs()
    }

    fn apply_omarchy(&mut self, omarchy: Omarchy) {
        let palette = omarchy.palette.legible();
        self.theme_name = omarchy.name.unwrap_or_else(|| "built-in".into());
        self.theme = ui::iced_theme(&self.theme_name, &palette);
        self.look = Look {
            motion: self.look.motion,
            word_wrap: self.look.word_wrap,
            bands: self.look.bands,
            views: self.look.views,
            ..Look::new(&palette, &omarchy.tweaks, self.font)
        };
        self.icons = icons_for(&palette, self.main_scale);
        self.palette = palette;
        for doc in &mut self.docs {
            doc.set_look(&self.look);
        }
        if self.follow_theme {
            self.rerender_all();
        }
    }

    /// Writes in `font` from now on (`omarchy font set` changed `monospace`).
    pub(super) fn set_font(&mut self, font: Font) {
        if font == self.font {
            return;
        }
        self.font = font;
        self.look.font = font;
        for doc in &mut self.docs {
            doc.set_font(font);
        }
    }

    /// Omarchy colors as `#rrggbb`, for a skin block.
    pub(super) fn hex_colors(&self) -> Hex {
        Hex::of(&self.palette)
    }
}
