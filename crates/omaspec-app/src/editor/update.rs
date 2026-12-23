//! Editor state transitions, message dispatch, worker events, and command execution.

use std::time::Duration;

use iced::Task;
use iced::time::Instant;
use omaspec_core::Language;
use omaspec_render::export::Format;

use super::compare::Target;
use super::doc::Doc;
use super::picker::{Choice, Item, Kind};
use super::prompt::Asking;
use super::{
    App, Command, FILE_SETTLE, KEY_ZOOM, LINT_PAUSE, Message, RENDER_PAUSE, TABS, THEME_SETTLE,
    blocks_while_asking, compare, gallery, present,
};
use crate::paper;
use crate::ui;
use crate::worker::{self, Alarm};

impl App {
    pub(super) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Editor(key, event) => self.editor_event(key, event),
            Message::Worker(event) => self.worker_event(event),
            Message::Paper(compare::KEY, message) => self.compare_paper(message),
            Message::Paper(key, message) if App::is_beside(key) => self.beside_paper(key, message),
            Message::Paper(key, paper::Message::Pick(at)) => self.pick_in_diagram(key, at),
            Message::Paper(key, paper::Message::Follow(at)) => self.follow_link(key, at),
            Message::Paper(key, paper::Message::Context(at, in_window)) => {
                self.context_in_diagram(key, at, in_window)
            }
            Message::ContextAt(spot, at) => {
                self.context_at(spot, at);
                Task::none()
            }
            Message::OpenMenu(menu) => {
                self.open_bar_menu(menu);
                Task::none()
            }
            Message::HoverMenu(menu) => {
                self.switch_bar_menu(menu);
                Task::none()
            }
            Message::MenuPoint(i) => {
                self.menu_point(i);
                self.preview_pointed();
                Task::none()
            }
            Message::MenuPointChild(i) => {
                self.menu_point_child(i);
                self.preview_pointed();
                Task::none()
            }
            Message::MenuRun(command) => {
                self.close_menu();
                self.run(command)
            }
            Message::Key(window, event) => {
                if window == self.main {
                    self.alt_tap(&event);
                }
                Task::none()
            }
            Message::PointerPressed(window) => {
                if window == self.main {
                    self.alt_armed = false;
                }
                Task::none()
            }
            Message::Paper(key, message) => {
                // The bar's ✕ ends following the trace too.
                if matches!(message, paper::Message::StopPlay) {
                    self.stop_following(key);
                }
                self.paper_event(key, message)
            }
            Message::Resized(event) => {
                self.panes.resize(event.split, event.ratio);
                Task::none()
            }
            Message::Focus(pane) => self.focus_pane(pane),
            Message::ScaleFactor(window, factor) => self.scale_factor(window, factor),
            Message::Command(command) => self.run(command),
            Message::Keyed(window, command) => {
                self.command_window = Some(window);
                let task = self.run(command);
                self.command_window = None;
                task
            }
            Message::Select(index) => self.select(index),
            Message::Close(index) => self.close(index),
            Message::Frame => {
                let now = crate::clock::now();
                for doc in &mut self.docs {
                    doc.fade_flash(now);
                }
                // A play's line lights when the light of its step sets off.
                let waiting: Vec<u64> = self
                    .docs
                    .iter()
                    .filter(|doc| doc.paper.line_waiting())
                    .map(|doc| doc.key)
                    .collect();
                for key in waiting {
                    self.light_played_line(key);
                }
                Task::none()
            }
            Message::HoverTab(index, true) => {
                self.hovered_tab = Some(index);
                Task::none()
            }
            Message::HoverTab(index, false) => {
                // Leaving one tab may come after entering the next.
                if self.hovered_tab == Some(index) {
                    self.hovered_tab = None;
                }
                Task::none()
            }
            Message::ScrollTabs(x) => iced::widget::operation::scroll_by(
                TABS,
                iced::widget::operation::AbsoluteOffset { x, y: 0.0 },
            ),
            Message::WindowSized(window, size) => {
                if Some(window) == self.detached {
                    self.detached_size = size;
                    if size.width >= super::session::WindowBounds::MIN_WIDTH
                        && size.height >= super::session::WindowBounds::MIN_HEIGHT
                    {
                        let entry =
                            self.detached_bounds
                                .get_or_insert(super::session::WindowBounds {
                                    width: size.width,
                                    height: size.height,
                                    x: None,
                                    y: None,
                                    maximized: false,
                                });
                        if !entry.maximized {
                            entry.width = size.width;
                            entry.height = size.height;
                        }
                        self.keep_session();
                    }
                }
                if window == self.main {
                    self.main_size = size;
                    if size.width >= super::session::WindowBounds::MIN_WIDTH
                        && size.height >= super::session::WindowBounds::MIN_HEIGHT
                    {
                        let entry = self
                            .main_bounds
                            .get_or_insert(super::session::WindowBounds {
                                width: size.width,
                                height: size.height,
                                x: None,
                                y: None,
                                maximized: false,
                            });
                        if !entry.maximized {
                            entry.width = size.width;
                            entry.height = size.height;
                        }
                        self.keep_session();
                    }
                    self.gallery_resized();
                    let settling_dpi = self.rescaled_at.is_some_and(|at| {
                        crate::clock::now().saturating_duration_since(at)
                            < Duration::from_millis(200)
                    });
                    if !settling_dpi {
                        self.restack();
                    }
                }
                if cfg!(test) {
                    Task::none()
                } else {
                    iced::window::is_maximized(window)
                        .map(move |m| Message::WindowMaximized(window, m))
                }
            }
            Message::WindowMoved(window, pos) => {
                // Ignore minimized sentinel positions (e.g. Windows `-32000`).
                if pos.x.is_finite()
                    && pos.y.is_finite()
                    && pos.x.abs() < 16_000.0
                    && pos.y.abs() < 16_000.0
                {
                    let slot = if Some(window) == self.detached {
                        let size = self.detached_size;
                        Some(
                            self.detached_bounds
                                .get_or_insert(super::session::WindowBounds {
                                    width: size.width,
                                    height: size.height,
                                    x: None,
                                    y: None,
                                    maximized: false,
                                }),
                        )
                    } else if window == self.main {
                        let size = self.main_size;
                        Some(
                            self.main_bounds
                                .get_or_insert(super::session::WindowBounds {
                                    width: size.width,
                                    height: size.height,
                                    x: None,
                                    y: None,
                                    maximized: false,
                                }),
                        )
                    } else {
                        None
                    };
                    if let Some(bounds) = slot
                        && !bounds.maximized
                    {
                        bounds.x = Some(pos.x);
                        bounds.y = Some(pos.y);
                        self.keep_session();
                    }
                }
                Task::none()
            }
            Message::WindowMaximized(window, maximized) => {
                let slot = if Some(window) == self.detached {
                    self.detached_bounds.as_mut()
                } else if window == self.main {
                    self.main_bounds.as_mut()
                } else {
                    None
                };
                if let Some(bounds) = slot
                    && bounds.maximized != maximized
                {
                    bounds.maximized = maximized;
                    self.keep_session();
                }
                Task::none()
            }
            Message::GalleryInput(query) => {
                if let Some(gallery) = &mut self.gallery {
                    gallery.set_query(query);
                }
                self.reveal_chosen()
            }
            Message::GalleryGroup(group) => {
                if let Some(gallery) = &mut self.gallery {
                    gallery.set_group(group);
                }
                Task::batch([
                    iced::widget::operation::focus(gallery::FIELD),
                    self.reveal_chosen(),
                ])
            }
            Message::GalleryComplex => {
                if let Some(gallery) = &mut self.gallery {
                    gallery.toggle_complex();
                }
                Task::batch([
                    iced::widget::operation::focus(gallery::FIELD),
                    self.reveal_chosen(),
                ])
            }
            Message::GalleryOpen(Some(index), play) => self.open_example(index, play),
            Message::GalleryOpen(None, play) => self.open_chosen(play),
            Message::GalleryHover(index, inside) => {
                if let Some(gallery) = &mut self.gallery {
                    gallery.hover(index, inside);
                }
                Task::none()
            }
            Message::Thumb(look, index, thumb) => {
                self.thumb_came(look, index, thumb);
                Task::none()
            }
            Message::SystemTheme(mode) => self.set_system_theme(mode),
            Message::ChooseTheme(name) => self.choose_theme(name),
            Message::Noop => Task::none(),
            Message::JumpTo(line) => self.jump_to(line),
            Message::Open(path) => {
                if path.is_dir() {
                    self.open_path(path)
                } else {
                    self.open(&path)
                }
            }
            Message::ToggleDir(dir) => {
                self.toggle_dir(dir);
                Task::none()
            }
            Message::Scanned(folder, files) => {
                if self.folder.as_ref() == Some(&folder) {
                    self.files = files;
                    self.fill_tree();
                }
                Task::none()
            }
            Message::Indexed(root, found) => {
                self.found_dirs(root.clone(), found.dirs);
                if self.indexes.contains_key(&root) {
                    self.documents.insert(root.clone(), found.documents);
                }
                self.update(Message::Specs(root, found.specs, found.atlas))
            }
            Message::Specs(root, specs, atlas) => {
                self.found_specs(root.clone(), specs);
                if root.as_os_str().is_empty() {
                    return Task::none();
                }
                self.found_atlas(root, atlas)
            }
            Message::BackTo(index) => self.back_to(index),
            Message::MapFolder(folder) => {
                let key = self.doc().key;
                self.show_folder(key, folder)
            }
            Message::PromptInput(input) => {
                if let Some(prompt) = &mut self.prompt {
                    prompt.input = input;
                    prompt.overwrite = false;
                }
                Task::none()
            }
            Message::PromptLook(look) => {
                self.next_export_look(Some(look));
                Task::none()
            }
            Message::PromptSubmit => match self.prompt.as_ref().map(|p| p.asking) {
                Some(Asking::SaveAs) => self.save_as_submitted(),
                Some(Asking::Open) => self.open_submitted(),
                Some(Asking::NewProject { language, git }) => {
                    self.new_project_submitted(language, git)
                }
                Some(Asking::Export(_)) => self.export_submitted(),
                Some(Asking::Animation) => self.animation_submitted(),
                Some(Asking::ExportProject) => self.export_project_submitted(),
                Some(Asking::ExportDir) => self.export_dir_submitted(),
                Some(Asking::Rename) => self.rename_submitted(),
                Some(Asking::FollowTrace(key)) => self.follow_submitted(key),
                None => Task::none(),
            },
            Message::Past(key, found) => self.past(key, found),
            Message::Pasted(text) => match text {
                Some(text) if !text.is_empty() => self.edit(scrive_iced::Action::Paste {
                    text,
                    entire_line: false,
                }),
                _ => self.focus_editor(),
            },
            Message::PickerInput(query) => {
                let search = self
                    .picker
                    .as_ref()
                    .filter(|p| p.kind == Kind::Search)
                    .map(|p| (p.replace.is_none() && !p.here, p.here));
                let hits = search.map(|(project, here)| self.search_items(&query, project, here));
                if let Some(picker) = &mut self.picker {
                    picker.set_query(query);
                    if let Some(hits) = hits {
                        picker.set_items(hits);
                    }
                }
                Task::none()
            }
            Message::ReplaceInput(with) => {
                if let Some(replace) = self.picker.as_mut().and_then(|p| p.replace.as_mut()) {
                    *replace = with;
                }
                Task::none()
            }
            Message::ReplaceSubmit => self.replace_all(),
            Message::PickerSubmit => self.pick(),
            Message::PickerClick(row) => {
                if let Some(picker) = &mut self.picker {
                    picker.select(row);
                }
                self.pick()
            }
            Message::Focused(window) => {
                // Switching focus between the main and detached Omaspec windows
                // (or clicking the detached diagram window, which has no file
                // tree) must not trigger synchronous disk walks or full project
                // rescans that stall animations like the flying pill.
                let internal = self.last_unfocused.is_some_and(|(other, at)| {
                    other != window
                        && crate::clock::now().saturating_duration_since(at)
                            < Duration::from_millis(500)
                });
                if Some(window) == self.detached || internal {
                    return Task::none();
                }
                self.fill_tree();
                Task::batch([self.rescan(), self.load_specs()])
            }
            Message::Unfocused(window) => {
                self.last_unfocused = Some((window, crate::clock::now()));
                if window == self.main {
                    self.alt_armed = false;
                }
                Task::none()
            }
            Message::Copied(result) => {
                self.notice = Some(match result {
                    Ok(what) => {
                        ui::notify(
                            "Diagram copied",
                            &format!("as {what}, with its source inside"),
                        );
                        format!("copied the diagram as {what}")
                    }
                    Err(err) => format!("not copied: {err}"),
                });
                Task::none()
            }
            Message::ExportAnswered(key, format, answer) => {
                self.export_answered(key, format, answer)
            }
            Message::ExportDirAnswered(answer) => self.export_dir_answered(answer),
            Message::AnimationAnswered(key, answer) => self.animation_answered(key, answer),
            Message::PromptFold(name) => {
                self.next_fold(Some(name));
                Task::none()
            }
            Message::SaveAsAnswered(key, answer) => self.save_as_answered(key, answer),
            Message::OpenAnswered(_, answer) => self.open_answered(answer),
            Message::FollowAnswered(key, answer) => self.follow_answered(key, answer),
            Message::NewProjectAnswered(language, git, answer) => {
                self.new_project_answered(language, git, answer)
            }
            Message::Exported(result) => {
                self.notice = Some(match result {
                    Ok(path) => {
                        ui::notify("Diagram exported", &path);
                        format!("exported {path}")
                    }
                    Err(err) => format!("not exported: {err}"),
                });
                Task::none()
            }
            Message::ProjectExported(result) => {
                self.notice = Some(match result {
                    Ok(summary) => {
                        ui::notify("Project exported", &summary);
                        summary
                    }
                    Err(err) => format!("project not exported: {err}"),
                });
                Task::none()
            }
            Message::Revisions(key, revisions) => {
                let items: Vec<Item> = revisions
                    .into_iter()
                    .map(|(rev, label)| Item {
                        label,
                        hint: "git".into(),
                        choice: Choice::Compare(Target::Commit {
                            label: format!("git {rev}"),
                            rev,
                        }),
                    })
                    .collect();
                let current = self.doc().key == key;
                if let Some(picker) = &mut self.picker
                    && picker.kind == Kind::Versions
                    && current
                {
                    picker.add_items(items);
                }
                Task::none()
            }
            Message::ProjectRevisions(key, root, found) => {
                self.project_revisions(key, root, found);
                Task::none()
            }
            Message::ProjectChanges(root, rev, label, changes) => {
                self.project_changes(&root, &rev, &label, changes)
            }
            Message::Traces(key, found) => self.found_traces(key, found),
            Message::Covered(key, traces) => self.covered(key, traces),
            Message::Version(key, target, text) => {
                match text {
                    Ok(text) => self.start_compare(key, target, text),
                    Err(err) => self.notice = Some(format!("cannot compare: {err}")),
                }
                Task::none()
            }
            Message::CloseRequested(window) if Some(window) == self.detached => self.attach(),
            Message::CloseRequested(_) => self.quit(),
        }
    }

    pub(super) fn editor_event(&mut self, key: u64, event: scrive_iced::Event) -> Task<Message> {
        let worker = self.worker.clone();
        let Some(doc) = self.find(key) else {
            return Task::none();
        };
        let task = doc
            .editor
            .update(event)
            .map(move |e| Message::Editor(key, e));
        // In a Markdown document, the caret picks the diagram shown.
        let moved = doc.caret_moved();
        if doc.editor.take_dirty() {
            doc.edited();
            if let Some(worker) = worker {
                worker.after(Alarm::Lint(key), LINT_PAUSE);
                worker.after(Alarm::Render(key), RENDER_PAUSE);
            }
            self.leaving = false;
            self.closing = None;
            self.keep_session();
        }
        self.follow_caret(key);
        if moved {
            return Task::batch([task, self.render(key, false)]);
        }
        task
    }

    pub(super) fn worker_event(&mut self, event: worker::Event) -> Task<Message> {
        match event {
            worker::Event::Connected(worker) => {
                self.worker = Some(worker);
                return self.render(self.doc().key, false);
            }
            worker::Event::Rendered(answer) => {
                let mut answer = *answer;
                self.untangle(&mut answer);
                let key = answer.ticket.doc;
                if App::is_beside(key) {
                    return self.beside_rendered(key, answer);
                }
                if key == compare::KEY {
                    if let Some(c) = &mut self.compare {
                        return c
                            .paper
                            .rendered(answer)
                            .map(|m| Message::Paper(compare::KEY, m));
                    }
                } else if self.find(key).is_some() {
                    let drawn = answer.result.is_ok();
                    // Whether it followed a trace before this drawing.
                    let followed = self
                        .find(key)
                        .is_some_and(|doc| doc.paper.following().is_some());
                    // What the drawing says about the lines by hand; one
                    // that failed says nothing, and an answer older than
                    // the picture on screen is dropped.
                    let said: Vec<omaspec_core::lint::Finding> = match &answer.result {
                        Ok(d) => d
                            .map
                            .misses
                            .iter()
                            .map(|(line, why)| {
                                omaspec_core::lint::Finding::new(
                                    "by-hand-miss",
                                    *line,
                                    omaspec_core::lint::Severity::Warning,
                                    why.clone(),
                                )
                            })
                            .collect(),
                        Err(_) => Vec::new(),
                    };
                    if let Some(doc) = self.find(key)
                        && answer.ticket.id > doc.paper.shown()
                    {
                        doc.set_drawn_findings(said);
                    }
                    let task = self
                        .find(key)
                        .expect("the document")
                        .paper
                        .rendered(answer)
                        .map(move |m| Message::Paper(key, m));
                    // A changed scenario ends its play, and the machines
                    // beside it go with it.
                    if !self.docs.iter().any(|d| d.key == key && d.paper.playing()) {
                        self.close_beside(key);
                    }
                    self.follow_caret(key);
                    // The diagram a zoom into a link leads to is drawn.
                    let task = if self.is_arriving(key) {
                        Task::batch([task, self.arrive()])
                    } else {
                        task
                    };
                    // A trace followed plays again on what is drawn anew.
                    if drawn {
                        self.follow_again(key, followed);
                    }
                    // An example opened to be played starts once it is drawn.
                    if self.play_when_drawn == Some(key) {
                        self.play_when_drawn = None;
                        if drawn && self.doc().key == key && !self.doc().paper.playing() {
                            return Task::batch([task, self.toggle_play()]);
                        }
                    }
                    return task;
                }
            }
            worker::Event::Due(Alarm::Lint(key)) => {
                let changed = self.find(key).is_some_and(Doc::analyze);
                // Another language draws differently; no need to wait.
                if changed {
                    return self.render(key, false);
                }
            }
            worker::Event::Due(Alarm::Render(key)) => {
                self.compare_edited(key);
                return self.render(key, false);
            }
            worker::Event::Due(Alarm::Flash(key)) => {
                if let Some(doc) = self.find(key) {
                    doc.unflash();
                }
            }
            worker::Event::Due(Alarm::Session) => self.write_session(),
            // The speaker's clock goes on, a second at a time, drawn anew.
            worker::Event::Due(Alarm::Clock) => {
                if self.presenting.is_some() {
                    self.after(Alarm::Clock, present::TICK);
                }
            }
            worker::Event::Due(Alarm::Follow) => return self.followed(),
            worker::Event::Due(Alarm::Dive) => return self.dive_anyway(),
            worker::Event::Due(Alarm::Thumbs) => return self.draw_thumbs(),
            // What a trace followed says since moves its play.
            worker::Event::InboxChanged => {
                let Some(items) = self.store.as_ref().map(super::session::Store::take_inbox) else {
                    return Task::none();
                };
                if items.is_empty() {
                    return Task::none();
                }
                let mut tasks = Vec::new();
                for handoff in items {
                    if let Some(folder) = handoff.folder {
                        tasks.push(self.open_path(folder));
                    }
                    for file in handoff.files {
                        if file.is_dir() {
                            tasks.push(self.open_path(file));
                        } else {
                            tasks.push(self.open(&file));
                        }
                    }
                }
                tasks.push(iced::window::gain_focus(self.main));
                return Task::batch(tasks);
            }
            worker::Event::FileChanged(path) if self.follow_changed(&path) => {}
            worker::Event::FileChanged(path) => {
                if !self.changed.contains(&path) {
                    self.changed.push(path);
                }
                self.after(Alarm::File, FILE_SETTLE);
            }
            worker::Event::Due(Alarm::File) => return self.files_changed(),
            worker::Event::ProjectChanged => self.after(Alarm::Project, FILE_SETTLE),
            worker::Event::Due(Alarm::Project) => return self.load_specs(),
            worker::Event::ThemeChanged => self.after(Alarm::Theme, THEME_SETTLE),
            worker::Event::FontChanged => self.after(Alarm::Font, THEME_SETTLE),
            worker::Event::Due(Alarm::Font) => self.set_font(ui::current_mono_font()),
            worker::Event::Due(Alarm::Theme) => {
                self.reload_theme();
                return self.draw_thumbs();
            }
            worker::Event::WatchFailed(err) => {
                self.notice = Some(format!("not following changes on disk: {err}"));
            }
        }
        Task::none()
    }

    pub(super) fn after(&self, alarm: Alarm, delay: Duration) {
        if let Some(worker) = &self.worker {
            worker.after(alarm, delay);
        }
    }

    pub(super) fn run(&mut self, command: Command) -> Task<Message> {
        if self.prompt.is_some() && blocks_while_asking(command) {
            return Task::none();
        }
        if !matches!(command, Command::Quit) {
            self.leaving = false;
        }
        if !matches!(command, Command::CloseTab) {
            self.closing = None;
        }
        // A presentation keeps to its tab, and ends whatever the tab holds.
        let presenting = self.presenting.is_some();
        if presenting && present::changes_tab(command) {
            return Task::none();
        }
        let ending = presenting && matches!(command, Command::Present | Command::PresentFullScreen);
        if !ending
            && self.doc().is_document()
            && let Err(why) = command.in_a_document()
        {
            self.notice = Some(why.into());
            return Task::none();
        }
        if !ending
            && self.doc().is_project()
            && let Err(why) = command.in_a_project()
        {
            self.notice = Some(why.into());
            return Task::none();
        }
        let key = self.doc().key;
        let paper = |task: Task<paper::Message>| task.map(move |m| Message::Paper(key, m));
        match command {
            Command::Palette => self.open_palette(),
            Command::Save => self.save_tab(),
            Command::SaveAs => self.save_as(),
            Command::Revert => self.revert(),
            Command::Open => self.open_asking(false),
            Command::OpenFolder => self.open_asking(true),
            Command::NewProject => self.ask_project_kind(),
            Command::Pick => {
                self.picked = true;
                self.open_picker()
            }
            Command::Compare => self.open_versions(),
            Command::StopCompare => {
                self.stop_compare();
                Task::none()
            }
            Command::CompareDiff => self.toggle_compare_diff(),
            Command::CompareBehavior => self.toggle_compare_behavior(),
            Command::Convert => self.convert(),
            Command::CompareGlide => self.glide_into_compared(),
            Command::CompareSync => self.toggle_compare_sync(),
            Command::Find => self.open_search(false, true),
            Command::FindAll => self.open_search(false, false),
            Command::ReplaceAll => self.open_search(true, false),
            Command::History => self.history(),
            Command::OpenRecent => self.open_recent(),
            Command::RenameEverywhere => self.start_rename(),
            Command::CheckProject => self.check_project(),
            Command::ShowUses => self.show_uses(),
            Command::Undo => self.edit(scrive_iced::Action::Undo),
            Command::Redo => self.edit(scrive_iced::Action::Redo),
            Command::SelectAll => self.edit(scrive_iced::Action::SelectAll),
            Command::Cut => self.copy(true),
            Command::Copy => self.copy(false),
            Command::Paste => self.paste(),
            Command::FindInDiagram => self.find_in_diagram(),
            Command::SwitchField => self.switch_field(),
            Command::NextLook => {
                self.next_fold(None);
                self.next_export_look(None);
                Task::none()
            }
            Command::Format => self.format_source(),
            Command::Prettify => self.prettify_source(),
            Command::Portable => self.make_portable(),
            Command::Suggest => {
                self.doc_mut().editor.ask_completions();
                Task::none()
            }
            Command::Fix => self.fix_at_caret(),
            Command::FixAll => self.fix_all(),
            Command::Collapse => self.fold_at_caret(false),
            Command::Expand => self.fold_at_caret(true),
            Command::CollapseAll => {
                self.doc_mut().editor.collapse_all();
                Task::none()
            }
            Command::ExpandAll => {
                self.doc_mut().editor.expand_all();
                Task::none()
            }
            Command::LanguageDetected => self.set_language(None),
            Command::LanguagePlantUml => self.set_language(Some(Language::PlantUml)),
            Command::LanguageMermaid => self.set_language(Some(Language::Mermaid)),
            Command::CopyPng | Command::CopySvg => {
                let format = if command == Command::CopyPng {
                    Format::Png
                } else {
                    Format::Svg
                };
                let doc = self.doc();
                let name = doc
                    .shown_diagram()
                    .map_or_else(|| doc.name(), |(_, _, name)| name);
                doc.paper
                    .copy(format, &name, crate::look::palette_stage(&self.palette))
                    .map(Message::Copied)
            }
            Command::ExportSvg => self.export(Format::Svg),
            Command::ExportPng => self.export(Format::Png),
            Command::ExportJpeg => self.export(Format::Jpeg),
            Command::ExportPdf => self.export(Format::Pdf),
            Command::ExportMarkdown => self.export(Format::Markdown),
            Command::ExportZip => self.export(Format::Zip),
            Command::ExportPresentation => self.export(Format::Html),
            Command::ExportAnimation => self.export_animation(),
            Command::ExportProject => self.export_project(),
            Command::SetExportDir => self.set_export_dir_asking(),
            Command::ClearExportDir => {
                self.clear_export_dir();
                Task::none()
            }
            Command::CloseOthers => self.close_others(),
            Command::RenderNow => self.render(key, true),
            Command::NewTab => {
                let key = self.take_key();
                self.docs.push(Doc::untitled(key, self.forced, &self.look));
                self.select(self.docs.len() - 1)
            }
            Command::CloseTab => self.close(self.active),
            Command::NextTab => self.select((self.active + 1) % self.docs.len()),
            Command::PreviousTab => {
                self.select((self.active + self.docs.len() - 1) % self.docs.len())
            }
            Command::ToggleSidebar => {
                self.toggle_sidebar();
                self.keep_session();
                self.apply_keyboard_focus()
            }
            Command::Focus(direction) => self.move_focus(direction),
            Command::Skin(pack) => self.skin(pack),
            Command::ResetLine => self.reset_line(),
            Command::ResetLines => self.reset_lines(),
            Command::FocusBox => self.focus_box(),
            Command::FoldBox => self.fold_box(),
            Command::ColorBox => self.color_box(),
            Command::LabelSide => self.label_side(),
            Command::UnfoldAll => self.unfold_all(),
            Command::StartFrom(language) => {
                if !self.doc().text().trim().is_empty() {
                    return Task::none();
                }
                let key = self.doc().key;
                self.doc_mut().start_from(language);
                self.edited(key);
                self.render(key, false)
            }
            Command::Motion => self.toggle_motion(),
            Command::WordWrap => self.toggle_word_wrap(),
            Command::KeepBands => self.toggle_bands(),
            Command::JsonLayout => self.toggle_json_layout(),
            Command::Outline => self.toggle_outline(),
            Command::StateTable => self.toggle_state_table(),
            Command::StateOrbit => self.toggle_state_orbit(),
            Command::FollowTheme => self.toggle_follow_theme(),
            Command::Gallery => self.toggle_gallery(),
            Command::OpenExample(play) => self.open_chosen(play),
            Command::InsertExample => self.insert_chosen(),
            Command::NextGroup | Command::PreviousGroup => {
                if let Some(gallery) = &mut self.gallery {
                    gallery.step_group(command == Command::PreviousGroup);
                }
                self.reveal_chosen()
            }
            Command::OpenHelp => self.open_help(),
            Command::CopyVersion => {
                self.notice = Some(format!("Copied {}", crate::ABOUT_VERSION));
                iced::clipboard::write(crate::ABOUT_VERSION.to_owned())
            }
            Command::LeaveHelp => self.leave_help(),
            Command::Back => self.back(),
            Command::Detach => match self.detached {
                Some(_) => self.attach(),
                None => self.detach(),
            },
            Command::Quit => self.quit(),
            Command::Cancel if self.menu.is_some() => {
                self.close_menu();
                Task::none()
            }
            Command::Choose => self.menu_choose(),
            Command::ToggleMenuBar => {
                self.toggle_menu_bar();
                Task::none()
            }
            Command::ToggleToolbar => {
                self.toggle_toolbar();
                Task::none()
            }
            Command::Settings => {
                self.toggle_settings();
                Task::none()
            }
            Command::OpenMenu(menu) => {
                self.open_bar_menu(menu);
                Task::none()
            }
            Command::Cancel => {
                self.prompt = None;
                self.renaming = None;
                self.gallery = None;
                self.settings_open = false;
                self.close_picker();
                self.focus_editor()
            }
            Command::Up | Command::Down if self.menu.is_some() => {
                self.menu_move(if command == Command::Up { -1 } else { 1 });
                self.preview_pointed();
                Task::none()
            }
            Command::Left | Command::Right if self.menu.is_some() => {
                self.menu_side(command == Command::Right);
                self.preview_pointed();
                Task::none()
            }
            Command::Up | Command::Down if self.gallery.is_some() => {
                self.gallery_row(command == Command::Down)
            }
            Command::Up | Command::Down => {
                if let Some(picker) = &mut self.picker {
                    picker.move_by(if command == Command::Up { -1 } else { 1 });
                }
                Task::none()
            }
            Command::Left => self.gallery_move(-1),
            Command::Right => self.gallery_move(1),
            Command::ZoomIn => paper(self.doc_mut().paper.zoom(KEY_ZOOM)),
            Command::ZoomOut => paper(self.doc_mut().paper.zoom(1.0 / KEY_ZOOM)),
            Command::ActualSize => paper(self.doc_mut().paper.actual_size()),
            Command::Fit => paper(self.doc_mut().paper.fit()),
            Command::Play => self.toggle_play(),
            Command::Present => self.toggle_present(),
            Command::PresentFullScreen => self.toggle_present_full(),
            Command::PlayTrace => self.open_traces(),
            Command::FollowTrace => self.follow_trace_asking(),
            Command::Coverage => self.toggle_coverage(),
            Command::PlayAsk(ask) => {
                let task = paper(self.doc_mut().paper.update(paper::Message::Play(ask)));
                // From the start again, or a step back: the notes of where
                // the play is now.
                self.presented_after(key, ask);
                self.beside_follow(key, ask);
                self.light_played_line(key);
                task
            }
            Command::StopPlay => {
                self.close_beside(key);
                self.stop_following(key);
                paper(self.doc_mut().paper.update(paper::Message::StopPlay))
            }
        }
    }

    /// Whether something on screen still moves at `now`, so the window
    /// draws frames. The diagram's fade asks for its own. The light on
    /// the caret's name is here, so a frame keeps coming while it glides.
    pub(super) fn animating(&self, now: Instant) -> bool {
        self.tab_fade.is_animating(now)
            || self.focus_fade.is_animating(now)
            || self.gallery_moving(now)
            || self.docs.iter().any(Doc::flash_fading)
            || self.docs.iter().any(|doc| doc.paper.breath_moving(now))
            || self.docs.iter().any(|doc| doc.paper.line_waiting())
    }

    /// Lights, on the sheet, the label the caret is in.
    pub(super) fn follow_caret(&mut self, key: u64) {
        let Some(index) = self.docs.iter().position(|doc| doc.key == key) else {
            return;
        };
        let (text, row, col) = {
            let doc = &self.docs[index];
            let cursor = doc.editor.cursor();
            (doc.shown_source(), cursor.row, cursor.col)
        };
        self.docs[index].paper.follow_source(&text, row, col);
        self.focus_follows(index, &text, row as usize, col as usize);
    }
}
