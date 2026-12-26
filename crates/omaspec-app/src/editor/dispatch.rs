//! Sending diagram source and project maps to the background worker, laying
//! active theme or pinned project colors over the text, and untangling line
//! shifts when answers arrive.

use std::path::Path;
use std::sync::Arc;

use iced::Task;
use omaspec_core::Language;

use super::{App, Message, compare};
use crate::look::LineShift;
use crate::worker::{self, Worker};

/// A render whose source had the Omarchy colors laid over the file.
pub(super) struct Pending {
    pub original: Arc<str>,
    pub shift: LineShift,
}

impl App {
    /// Sends the document's text to the renderer if it changed since it was
    /// last sent, or anyway with `again`.
    pub(super) fn render(&mut self, key: u64, again: bool) -> Task<Message> {
        if self.worker.is_none() {
            return Task::none();
        }
        let Some(doc) = self.find(key) else {
            return Task::none();
        };
        let source = if again {
            Some(doc.source_anyway())
        } else {
            doc.source_if_new()
        };
        let Some(source) = source else {
            return Task::none();
        };
        let language = doc.language;
        doc.paper.document = doc.is_document();
        // The maps of its project show it as this tab does.
        let maps = self.retile(key);
        self.dispatch(key, &source, language);
        maps
    }

    /// Sends `text` for document `doc` (or the compare diagram). When the
    /// diagram follows the Omarchy theme, the renderer sees those colors
    /// and the answer is mapped back onto `text`.
    pub(super) fn dispatch(&mut self, doc: u64, text: &str, language: Language) {
        let Some(worker) = self.worker.clone() else {
            return;
        };
        // A project's file: its map, which is made from the project.
        if doc != compare::KEY && self.docs.iter().any(|d| d.key == doc && d.is_project()) {
            return self.dispatch_map(doc, &worker);
        }
        let beside = App::is_beside(doc);
        let place = if beside {
            self.beside_place(doc)
        } else {
            self.place_of(doc)
        };
        let (source, pending) =
            self.diagram_source_in(place.as_ref().map(|p| p.root.as_path()), text, language);
        let linked = if doc == compare::KEY || beside {
            None
        } else {
            self.linked_of(doc)
        };
        let id = {
            let paper = if beside {
                let Some(pane) = self.beside_pane(doc) else {
                    return;
                };
                &mut pane.paper
            } else if doc == compare::KEY {
                let Some(compare) = &mut self.compare else {
                    return;
                };
                &mut compare.paper
            } else {
                let Some(found) = self.find(doc) else {
                    return;
                };
                &mut found.paper
            };
            paper.request_linked(&worker, doc, source, language, place, linked);
            paper.requested()
        };
        if beside {
            self.beside_tickets = self.beside_tickets.max(id);
        }
        if let Some(pending) = pending {
            self.pending.insert((doc, id), pending);
        }
    }

    /// Asks for the map beside the project's file in document `doc`: of
    /// the folder that document shows, from the project's diagrams as
    /// their tabs hold them, in the pane's colors (docs/adr/0026).
    pub(super) fn dispatch_map(&mut self, doc: u64, worker: &Worker) {
        let Some((atlas, _)) = self.linked_of(doc) else {
            return;
        };
        let root = self.place_of(doc).map(|p| p.root);
        let (skin, _) =
            self.diagram_source_in(root.as_deref(), crate::look::MAP_SKIN, Language::PlantUml);
        if let Some(found) = self.find(doc) {
            let folder = found.folder.clone();
            found.paper.request_map(worker, doc, skin, atlas, folder);
        }
    }

    /// Where the file of document `doc` lives, inside the sidebar's folder
    /// when it is there; the compare diagram lives with its tab.
    pub(super) fn place_of(&self, doc: u64) -> Option<omaspec_render::Place> {
        let doc = match &self.compare {
            Some(compare) if doc == compare::KEY => compare.a,
            _ => doc,
        };
        let path = self.docs.iter().find(|d| d.key == doc)?.path.as_deref()?;
        omaspec_render::Place::of(path, self.folder.as_deref())
    }

    /// The text the renderer should see, and how to read its lines back
    /// when the Omarchy colors were laid over the file.
    pub(super) fn diagram_source(
        &self,
        text: &str,
        language: Language,
    ) -> (Arc<str>, Option<Pending>) {
        self.diagram_source_in(None, text, language)
    }

    /// [`Self::diagram_source`] for a diagram of the project at `root`,
    /// in the look it pins ([`Self::pane_skin`]).
    pub(super) fn diagram_source_in(
        &self,
        root: Option<&Path>,
        text: &str,
        language: Language,
    ) -> (Arc<str>, Option<Pending>) {
        let Some(skin) = self.pane_skin(root) else {
            return (Arc::from(text), None);
        };
        match crate::look::apply(text, language, &skin) {
            (shown, Some(shift)) => (
                Arc::from(shown),
                Some(Pending {
                    original: Arc::from(text),
                    shift,
                }),
            ),
            (_, None) => (Arc::from(text), None),
        }
    }

    /// What the pane draws a diagram of the project at `root` in.
    pub(super) fn pane_skin(&self, root: Option<&Path>) -> Option<crate::look::Skin> {
        if let Some(over) = &self.look_over {
            return over.clone();
        }
        if let Some(pinned) = self.pinned_look(root) {
            let dark = self
                .palette
                .background
                .contrast(omaspec_theme::Rgb::new(255, 255, 255))
                > self
                    .palette
                    .background
                    .contrast(omaspec_theme::Rgb::new(0, 0, 0));
            return Some(pinned.on(dark));
        }
        self.follow_theme
            .then(|| crate::look::Skin::colors(self.hex_colors()))
    }

    /// The look the project at `root` pins, if its file reads.
    pub(super) fn pinned_look(&self, root: Option<&Path>) -> Option<crate::look::Skin> {
        self.looks.of(root)
    }

    /// Puts a render answer back on the file it was drawn from.
    pub(super) fn untangle(&mut self, answer: &mut worker::Answer) {
        let key = (answer.ticket.doc, answer.ticket.id);
        let Some(pending) = self.pending.remove(&key) else {
            return;
        };
        self.pending
            .retain(|&(doc, id), _| doc != key.0 || id > key.1);
        match &mut answer.result {
            Ok(drawn) => {
                drawn.map = Arc::new(pending.shift.map(&drawn.map));
                if pending.shift.added != 0 || pending.shift.replaced != 0 {
                    drawn.svg = Arc::from(pending.shift.svg(&drawn.svg));
                }
            }
            Err(err) => pending.shift.remap(err),
        }
        answer.source = pending.original;
    }

    /// Draws the shown diagram again, and the one beside it.
    pub(super) fn rerender_all(&mut self) {
        self.forget_themed_atlases();
        let active = self.doc().key;
        for doc in &mut self.docs {
            if doc.key != active {
                doc.redraw_later();
            }
        }
        let _ = self.render(active, true);
        let compare = self
            .compare
            .as_ref()
            .map(|compare| (compare.text.clone(), compare.language));
        if let Some((text, language)) = compare {
            self.dispatch(compare::KEY, &text, language);
        }
        let beside: Vec<(u64, String, Language)> = self
            .beside
            .as_ref()
            .map(|b| {
                b.panes
                    .iter()
                    .map(|p| (p.key, p.text(), p.language()))
                    .collect()
            })
            .unwrap_or_default();
        for (key, text, language) in beside {
            self.dispatch(key, &text, language);
        }
    }
}
