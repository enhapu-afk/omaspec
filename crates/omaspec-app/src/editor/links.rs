//! Diagrams that link (`docs/adr/0018-diagrams-that-link.md`): a click on
//! a tile of a map, or on a state that has a diagram of its own, zooms
//! into it and opens that diagram. The trail of diagrams followed sits
//! over the diagram, `shop › Orders › Checkout`; a click on one of them,
//! or Alt+Left, zooms back out.

use std::path::PathBuf;
use std::sync::Arc;

use iced::widget::{button, container, row};
use iced::{Alignment, Element, Length, Padding, Point, Rectangle, Task, Theme};
use omaspec_core::Language;
use omaspec_render::Atlas;

use super::doc::Doc;
use super::{App, Message};
use crate::paper::{self, Showing, View};

/// How long a zoom into a link waits at most for the diagram it leads to
/// to be drawn, so that it runs on one way. Its size is enough for that:
/// its picture fades in on the way when it comes later.
const DIVE_WAIT: std::time::Duration = std::time::Duration::from_millis(160);
use crate::worker::{Alarm, Linked};

/// A diagram on the trail.
#[derive(Debug, Clone)]
pub struct Step {
    pub path: PathBuf,
    /// What the trail calls it: the words of the box it was entered by.
    pub name: String,
    /// Where it was entered, in the diagram before it, and the view that
    /// diagram had: zooming out ends there.
    pub from: Option<(Rectangle, View)>,
}

/// A link being followed: the zoom into it runs, and the diagram it
/// leads to is open in a tab of its own, drawn in the background.
#[derive(Debug, Clone)]
pub struct Following {
    from: u64,
    to: PathBuf,
    /// The tab of the diagram it leads to.
    target: u64,
    /// Whether the zoom runs: it waits for that diagram to be drawn, so it
    /// runs on one way from start to end.
    started: bool,
    name: String,
    rect: Rectangle,
    view: View,
}

impl App {
    /// The project document `doc` links into, with its own path there.
    pub(super) fn linked_of(&mut self, doc: u64) -> Option<Linked> {
        let found = self.docs.iter().find(|d| d.key == doc)?;
        let root = self.project_of(found)?;
        let own = found
            .path
            .as_deref()
            .and_then(|p| crate::specs::path_in(&root, p));
        let atlas = self.themed_atlas(&root)?;
        Some((atlas, own))
    }

    /// The diagrams of the project at `root` as the diagram pane draws
    /// them: each as its tab holds it, saved or not, so a map's tile shows
    /// what the tab it opens shows; and in the Omarchy colors when the
    /// diagram follows them.
    fn themed_atlas(&mut self, root: &PathBuf) -> Option<Arc<Atlas>> {
        if let Some(found) = self.themed_atlases.get(root) {
            return Some(Arc::clone(found));
        }
        let raw = self.atlases.get(root)?;
        let open: Vec<(String, String, Language)> = self
            .docs
            .iter()
            .filter(|d| !d.is_document() && self.project_of(d).as_ref() == Some(root))
            .filter_map(|d| {
                let own = crate::specs::path_in(root, d.path.as_deref()?)?;
                Some((own, d.text(), d.language))
            })
            .collect();
        let themed = if !open.is_empty() || self.pane_skin(Some(root)).is_some() {
            let mut atlas = Atlas::clone(raw);
            for entry in &mut atlas.diagrams {
                let tab = open.iter().find(|(file, ..)| *file == entry.file);
                *entry = self.themed_entry(
                    root,
                    entry,
                    tab.map(|(_, text, language)| (text.as_str(), *language)),
                );
            }
            Arc::new(atlas)
        } else {
            Arc::clone(raw)
        };
        self.themed_atlases
            .insert(root.clone(), Arc::clone(&themed));
        Some(themed)
    }

    /// `entry`, a diagram of the project at `root` as its file holds it,
    /// as the pane draws it: with the text of its `tab` when one is open,
    /// in the pane's colors.
    fn themed_entry(
        &self,
        root: &std::path::Path,
        entry: &omaspec_render::Entry,
        tab: Option<(&str, Language)>,
    ) -> omaspec_render::Entry {
        let mut themed = match tab {
            Some((text, language)) if text != entry.source || language != entry.language => {
                omaspec_render::Entry::new(
                    &entry.file,
                    text.to_owned(),
                    language,
                    entry.place.clone(),
                )
            }
            _ => entry.clone(),
        };
        let (shown, pending) = self.diagram_source_in(Some(root), &themed.source, themed.language);
        themed.source = shown.to_string();
        themed.shift = pending.map(|p| p.shift.entry_shift());
        themed
    }

    /// The text of document `key` is another now: its project's maps show
    /// its diagram as its tab does, so they, and what else that touches,
    /// are drawn again.
    pub(super) fn retile(&mut self, key: u64) -> Task<Message> {
        let Some(doc) = self.docs.iter().find(|d| d.key == key) else {
            return Task::none();
        };
        if doc.is_document() {
            return Task::none();
        }
        let Some(root) = self.project_of(doc) else {
            return Task::none();
        };
        let Some(own) = doc
            .path
            .as_deref()
            .and_then(|p| crate::specs::path_in(&root, p))
        else {
            return Task::none();
        };
        // Not asked for yet: built with the tabs' texts when it is.
        let (Some(before), Some(raw)) = (
            self.themed_atlases.get(&root).cloned(),
            self.atlases.get(&root).cloned(),
        ) else {
            return Task::none();
        };
        let (Some(at), Some(on_disk)) = (
            before.diagrams.iter().position(|e| e.file == own),
            raw.diagrams.iter().find(|e| e.file == own),
        ) else {
            return Task::none();
        };
        let entry = self.themed_entry(&root, on_disk, Some((&doc.text(), doc.language)));
        if entry == before.diagrams[at] {
            return Task::none();
        }
        let mut after = Atlas::clone(&before);
        after.diagrams[at] = entry;
        let change = Change::between(&before, &after);
        self.themed_atlases.insert(root.clone(), Arc::new(after));
        self.draw_touched(&root, &change, Some(key))
    }

    /// A tab of the project at `root` closed without its changes saved:
    /// the maps show its diagram as its file holds it again.
    pub(super) fn untile(&mut self, root: &PathBuf) -> Task<Message> {
        let Some(before) = self.themed_atlases.remove(root) else {
            return Task::none();
        };
        let Some(after) = self.themed_atlas(root) else {
            return Task::none();
        };
        if *before == *after {
            return Task::none();
        }
        let change = Change::between(&before, &after);
        self.draw_touched(root, &change, None)
    }

    /// Draws the documents of the project at `root` that `change` touches
    /// again, all but `except`.
    fn draw_touched(
        &mut self,
        root: &PathBuf,
        change: &Change,
        except: Option<u64>,
    ) -> Task<Message> {
        let keys: Vec<u64> = self
            .docs
            .iter()
            .filter(|d| Some(d.key) != except)
            .filter(|d| self.project_of(d).as_ref() == Some(root))
            .filter(|d| change.touches(d))
            .map(|d| d.key)
            .collect();
        Task::batch(keys.into_iter().map(|key| self.render(key, true)))
    }

    /// Takes the diagrams read for `root`; the documents of that project
    /// that the change touches are drawn again.
    pub(super) fn found_atlas(&mut self, root: PathBuf, atlas: Arc<Atlas>) -> Task<Message> {
        self.hold_links(&root, &atlas);
        let before = self.atlases.get(&root);
        if before.is_some_and(|a| Arc::ptr_eq(a, &atlas) || **a == *atlas) {
            return Task::none();
        }
        let change = before.map(|before| Change::between(before, &atlas));
        self.atlases.insert(root.clone(), atlas);
        self.themed_atlases.remove(&root);
        let keys: Vec<u64> = self
            .docs
            .iter()
            .filter(|d| self.project_of(d).as_ref() == Some(&root))
            .filter(|d| change.as_ref().is_none_or(|c| c.touches(d)))
            .map(|d| d.key)
            .collect();
        Task::batch(keys.into_iter().map(|key| self.render(key, true)))
    }

    /// Gives each document of the project at `root` its path there and the
    /// project's diagrams, which its links are held against; checks it again
    /// when they changed.
    fn hold_links(&mut self, root: &PathBuf, atlas: &Atlas) {
        let has = Arc::new(crate::document::diagrams_of(atlas));
        let files: Arc<Vec<String>> =
            Arc::new(atlas.diagrams.iter().map(|d| d.file.clone()).collect());
        for index in 0..self.docs.len() {
            if self.project_of(&self.docs[index]).as_ref() != Some(root) {
                continue;
            }
            let doc = &mut self.docs[index];
            let Some(own) = doc
                .path
                .as_deref()
                .and_then(|p| crate::specs::path_in(root, p))
            else {
                continue;
            };
            doc.tell_links(&own, &files);
            let same = doc
                .links
                .as_ref()
                .is_some_and(|(o, h)| *o == own && **h == *has);
            if !same {
                doc.links = Some((own, Arc::clone(&has)));
                doc.analyze();
            }
        }
    }

    /// The colors changed: the tiles are drawn in the new ones.
    pub(super) fn forget_themed_atlases(&mut self) {
        self.themed_atlases.clear();
    }

    /// A click on a link at `at` in the diagram of `key`: zooms into it,
    /// and opens its diagram once there.
    pub(super) fn follow_link(&mut self, key: u64, at: Point) -> Task<Message> {
        let Some(doc) = self.docs.iter().find(|d| d.key == key) else {
            return Task::none();
        };
        if doc.paper.playing() {
            return Task::none();
        }
        let Some(link) = doc.paper.link_at(at).cloned() else {
            return Task::none();
        };
        // A folder's tile: its map, in this tab.
        if let Some(folder) = link.folder.clone() {
            return self.show_folder(key, folder);
        }
        let Some(root) = self.project_of(doc) else {
            return Task::none();
        };
        let file = match link.files.as_slice() {
            [file] => file.clone(),
            [] => {
                self.notice = Some(format!("no diagram of the project is called {}", link.name));
                return Task::none();
            }
            many => {
                self.notice = Some(format!(
                    "{} diagrams are called {}: {}; give one of them another title",
                    many.len(),
                    link.name,
                    many.join(", ")
                ));
                return Task::none();
            }
        };
        let rect = paper::link_room(&link);
        let to = root.join(file);
        let view = doc.paper.view;
        // The linked diagram opens now and is drawn in the pane's size, so
        // the zoom ends where it will show.
        let index = match self.open_doc(&to) {
            Ok(index) => index,
            Err(err) => {
                self.notice = Some(format!("{} did not open: {err:#}", to.display()));
                return Task::none();
            }
        };
        let target = self.docs[index].key;
        if target == key {
            return Task::none();
        }
        let (size, factor) = (self.paper_size, self.paper_scale());
        let paper = &mut self.docs[index].paper;
        paper.view.fit = true;
        let prepared = Task::batch([
            paper.set_scale_factor(factor),
            paper.update(paper::Message::Viewport(size)),
        ])
        .map(move |m| Message::Paper(target, m));
        let drawn = self.render(target, false);
        self.following = Some(Following {
            from: key,
            to,
            target,
            started: false,
            name: link.name.replace('\n', " "),
            rect,
            view,
        });
        // Drawn already, it goes at once; else once it is, or after a while.
        self.after(Alarm::Dive, DIVE_WAIT);
        Task::batch([prepared, drawn, self.arrive()])
    }

    /// The diagram a link leads to got drawn or its picture: the zoom into
    /// the link starts, to end where that diagram will show, or, running
    /// already, learns where that is.
    pub(super) fn arrive(&mut self) -> Task<Message> {
        let Some(f) = &self.following else {
            return Task::none();
        };
        let (from, target, started, rect) = (f.from, f.target, f.started, f.rect);
        let linked = self.find(target).and_then(|d| d.paper.showing());
        if started {
            if let (Some(linked), Some(doc)) = (linked, self.find(from)) {
                return doc
                    .paper
                    .arriving(linked)
                    .map(move |m| Message::Paper(from, m));
            }
            return Task::none();
        }
        match linked {
            Some(linked) => self.dive(from, rect, Some(linked)),
            None => Task::none(),
        }
    }

    /// The diagram a link leads to took too long: the zoom starts without
    /// knowing where it will show.
    pub(super) fn dive_anyway(&mut self) -> Task<Message> {
        match &self.following {
            Some(f) if !f.started => {
                let (from, rect) = (f.from, f.rect);
                let linked = self.find(f.target).and_then(|d| d.paper.showing());
                self.dive(from, rect, linked)
            }
            _ => Task::none(),
        }
    }

    /// Starts the zoom from the diagram `from` into its link at `rect`.
    fn dive(&mut self, from: u64, rect: Rectangle, landing: Option<Showing>) -> Task<Message> {
        if let Some(f) = &mut self.following {
            f.started = true;
        }
        let Some(doc) = self.find(from) else {
            return Task::none();
        };
        let (dive, takes) = doc.paper.zoom_into(rect, landing);
        self.after(Alarm::Follow, takes);
        dive.map(move |m| Message::Paper(from, m))
    }

    /// Whether `key` is the diagram a zoom into a link leads to.
    pub(super) fn is_arriving(&self, key: u64) -> bool {
        self.following.as_ref().is_some_and(|f| f.target == key)
    }

    /// The zoom into a link has arrived: its diagram opens, and joins the
    /// trail.
    pub(super) fn followed(&mut self) -> Task<Message> {
        let Some(f) = self.following.take() else {
            return Task::none();
        };
        let Some(from) = self.docs.iter().find(|d| d.key == f.from) else {
            return Task::none();
        };
        let from_path = from.path.clone();
        let from_name = self.trail_name(from);
        // The diagram left keeps the view it had, for a tab click back.
        let landed = match self.find(f.from) {
            Some(doc) => doc
                .paper
                .land(f.view)
                .map(move |m| Message::Paper(f.from, m)),
            None => Task::none(),
        };
        let index = match self.docs.iter().position(|d| d.key == f.target) {
            Some(index) => index,
            None => match self.open_doc(&f.to) {
                Ok(index) => index,
                Err(err) => {
                    self.notice = Some(format!("{} did not open: {err:#}", f.to.display()));
                    return Task::none();
                }
            },
        };
        // The latest step on the trail of the diagram left: a diagram
        // visited twice goes on from where it was left the second time.
        let at = from_path
            .as_ref()
            .and_then(|p| self.trail.iter().rposition(|s| &s.path == p));
        match (at, from_path) {
            (Some(at), _) => self.trail.truncate(at + 1),
            (None, Some(path)) => {
                self.trail.clear();
                self.trail.push(Step {
                    path,
                    name: from_name,
                    from: None,
                });
            }
            (None, None) => self.trail.clear(),
        }
        let to = self.docs[index]
            .path
            .clone()
            .unwrap_or_else(|| f.to.clone());
        self.trail.push(Step {
            path: to,
            name: f.name,
            from: Some((f.rect, f.view)),
        });
        self.notice = None;
        let task = self.select(index);
        self.release_off_trail();
        Task::batch([landed, task])
    }

    /// Where the active diagram is on the trail, past its first step: its
    /// latest step, where it is there twice (a diagram that leads back to
    /// one before it), so the way back is the way in.
    pub(super) fn on_trail(&self) -> Option<usize> {
        let path = self.doc().path.as_ref()?;
        self.trail
            .iter()
            .rposition(|s| &s.path == path)
            .filter(|&at| at > 0)
    }

    /// Back to the diagram one step up the trail; from the map of a
    /// folder, to the map of the folder around it.
    pub(super) fn back(&mut self) -> Task<Message> {
        if let Some(at) = self.on_trail() {
            return self.back_to(at - 1);
        }
        let doc = self.doc();
        if doc.is_project() && !doc.folder.is_empty() {
            let around = doc
                .folder
                .rsplit_once('/')
                .map_or(String::new(), |(around, _)| around.to_owned());
            let key = doc.key;
            return self.show_folder(key, around);
        }
        Task::none()
    }

    /// Shows the map of `folder`, a folder of the project by its path
    /// there, beside the project's file in document `key`: the map of
    /// another level of the project, fitted to the pane.
    pub(super) fn show_folder(&mut self, key: u64, folder: String) -> Task<Message> {
        let Some(doc) = self.find(key).filter(|d| d.is_project()) else {
            return Task::none();
        };
        if doc.folder == folder {
            return Task::none();
        }
        doc.folder = folder;
        doc.paper.view.fit = true;
        self.notice = None;
        self.render(key, true)
    }

    /// Back to the diagram at `index` on the trail, zooming out of the
    /// link it was left by.
    pub(super) fn back_to(&mut self, index: usize) -> Task<Message> {
        let Some(here) = self.on_trail() else {
            return Task::none();
        };
        if index >= here {
            return Task::none();
        }
        let (path, from) = (self.trail[index].path.clone(), self.trail[index + 1].from);
        // The diagram here, as it shows: it shrinks into its link's box.
        let here_shown = self.doc().paper.showing();
        let opened = match self.open_doc(&path) {
            Ok(opened) => opened,
            Err(err) => {
                self.notice = Some(format!("{} did not open: {err:#}", path.display()));
                return Task::none();
            }
        };
        self.trail.truncate(index + 1);
        let shown = self.select(opened);
        self.release_off_trail();
        let key = self.doc().key;
        let out = match from {
            Some((rect, view)) => self
                .doc_mut()
                .paper
                .zoom_out_of(rect, view, here_shown)
                .map(move |m| Message::Paper(key, m)),
            None => Task::none(),
        };
        Task::batch([shown, out])
    }

    /// The trail over the diagram, up to the diagram on screen; `None`
    /// when it is not on one.
    pub(super) fn trail_view(&self) -> Option<Element<'_, Message>> {
        let p = &self.palette;
        let mut crumbs = row![].spacing(4).align_y(Alignment::Center);
        // Each crumb: its words, and where a click on it leads; the last
        // is where one is.
        let steps: Vec<(String, Option<Message>)> = match self.on_trail() {
            Some(here) => self.trail[..=here]
                .iter()
                .enumerate()
                .map(|(index, step)| {
                    (
                        step.name.clone(),
                        (index < here).then_some(Message::BackTo(index)),
                    )
                })
                .collect(),
            // The map of a folder: the project, then the folders down to it.
            None => {
                let doc = self.doc();
                if !doc.is_project() || doc.folder.is_empty() {
                    return None;
                }
                let mut steps = vec![(self.trail_name_of_project(doc), Some(String::new()))];
                let mut path = String::new();
                for part in doc.folder.split('/') {
                    if !path.is_empty() {
                        path.push('/');
                    }
                    path.push_str(part);
                    steps.push((part.to_owned(), Some(path.clone())));
                }
                let last = steps.len() - 1;
                steps
                    .into_iter()
                    .enumerate()
                    .map(|(index, (name, folder))| {
                        (
                            name,
                            folder.filter(|_| index < last).map(Message::MapFolder),
                        )
                    })
                    .collect()
            }
        };
        for (index, (name, leads)) in steps.into_iter().enumerate() {
            if index > 0 {
                crumbs = crumbs.push(self.label("›", p.dark_foreground));
            }
            let color = if leads.is_some() {
                p.accent
            } else {
                p.foreground
            };
            let crumb = button(self.label(name, color))
                .padding([1, 4])
                .style(|_: &Theme, _| button::Style::default());
            crumbs = crumbs.push(match leads {
                Some(message) => crumb.on_press(message),
                None => crumb,
            });
        }
        let back = crate::ui::color(p.dark_background);
        Some(
            container(
                container(crumbs)
                    .padding(Padding::from([3, 8]))
                    .style(move |_: &Theme| {
                        container::Style::default()
                            .background(back)
                            .border(iced::border::rounded(6))
                    }),
            )
            .padding(8)
            .width(Length::Fill)
            .into(),
        )
    }
}

impl App {
    /// What the trail calls a diagram it starts from: its title or file
    /// name; a project's map by the project or the folder it shows.
    fn trail_name(&self, doc: &Doc) -> String {
        // A project's map: the folder it shows, else the project.
        if doc.is_project() {
            return match doc.folder.rsplit('/').next() {
                Some(folder) if !folder.is_empty() => folder.to_owned(),
                _ => self.trail_name_of_project(doc),
            };
        }
        diagram_name(doc)
    }
}

impl App {
    /// What the trail calls the map of the project whose file `doc` is:
    /// the project's name, else its folder's.
    fn trail_name_of_project(&self, doc: &Doc) -> String {
        // From the project's atlas, read with the project: the view asks
        // for this with every frame.
        let root = self.project_of(doc);
        root.as_deref()
            .and_then(|root| self.atlases.get(root))
            .and_then(|atlas| atlas.name.clone())
            .or_else(|| {
                let name = root.as_deref()?.file_name()?;
                Some(name.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "project".to_owned())
    }
}

/// A diagram's title or its file name.
fn diagram_name(doc: &Doc) -> String {
    let file = doc
        .path
        .as_deref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    omaspec_core::project::names(&doc.text(), doc.language, &file)
        .into_iter()
        .next()
        .unwrap_or_else(|| text_of(&file))
}

fn text_of(file: &str) -> String {
    file.split('.').next().unwrap_or(file).to_owned()
}

/// How a project's diagrams changed, as far as the drawing of a document
/// goes.
#[derive(Debug, PartialEq, Eq)]
struct Change {
    /// A diagram came, went or goes by other names, or the project's main
    /// diagram or name changed: a link may lead elsewhere now.
    names: bool,
    /// The file names of the diagrams that changed otherwise, as an
    /// `!include` writes them.
    files: Vec<String>,
}

impl Change {
    fn between(before: &Atlas, after: &Atlas) -> Change {
        let same = |a: &omaspec_render::Entry, b: &omaspec_render::Entry| {
            a.file == b.file && a.names == b.names
        };
        let names = before.name != after.name
            || before.diagrams.len() != after.diagrams.len()
            || !before
                .diagrams
                .iter()
                .zip(&after.diagrams)
                .all(|(a, b)| same(a, b));
        let files = before
            .diagrams
            .iter()
            .zip(&after.diagrams)
            .filter(|(a, b)| !names && a != b)
            .map(|(_, b)| b.file.rsplit('/').next().unwrap_or(&b.file).to_owned())
            .collect();
        Change { names, files }
    }

    /// Whether `doc` is drawn otherwise now: a project's map shows every
    /// diagram, a Markdown document may hold one; any other diagram only
    /// links to diagrams by their names and includes files.
    fn touches(&self, doc: &Doc) -> bool {
        // A project's map is made from every diagram of the project.
        if self.names || doc.is_document() || doc.is_project() {
            return true;
        }
        let text = doc.text();
        self.files.iter().any(|file| text.contains(file.as_str()))
    }
}
