//! `omaspec preview FILE`: a window that shows a diagram and follows the
//! file; a Markdown document's diagrams one under another.
//!
//! Made for editing in Neovim (or any editor) with the preview tiled next to
//! it: every save renders again, an error shows in the status bar while the
//! last good picture stays, and the window follows Omarchy theme switches.
//!
//! Keys: `+`/`-` zoom, `0` 100 %, `f` fit, `h j k l` or arrows pan,
//! `c` copy PNG, `C` copy SVG, `r` render again, `q` quit.

use std::path::{Path, PathBuf};
use std::time::Duration;

use iced::keyboard::{self, Key, key::Named};
use iced::widget::{column, container, row, text};
use iced::{Element, Font, Length, Subscription, Task, Theme, window};
use omaspec_core::{Language, detect};
use omaspec_render::Place;
use omaspec_render::export::Format;
use omaspec_theme::{Palette, Rgb, Theme as Omarchy};

use crate::index::Index;
use crate::paper::{self, Ask, Paper, Status};
use crate::ui;
use crate::worker::{self, Alarm, Worker};

/// Whether `a` and `b` name one file, as the watcher may name it otherwise.
fn same(a: &std::path::Path, b: &std::path::Path) -> bool {
    a == b
        || std::fs::canonicalize(a)
            .ok()
            .zip(std::fs::canonicalize(b).ok())
            .is_some_and(|(a, b)| a == b)
}

/// Editors write a file in several steps; read it once they are done.
const FILE_SETTLE: Duration = Duration::from_millis(50);
/// A theme switch replaces several files.
const THEME_SETTLE: Duration = Duration::from_millis(200);
const KEY_PAN: f32 = 80.0;
const KEY_ZOOM: f32 = 1.25;
/// The status bar's note while a play runs.
const PLAY_KEYS: &str = "playing: 1–9 a step, Space next, Backspace back, Esc stops";
/// While a trace is followed as it is written.
const FOLLOW_KEYS: &str = "following a trace as it is written: Esc stops";

pub fn run(path: PathBuf, forced: Option<Language>, trace: Option<PathBuf>) -> iced::Result {
    iced::application(
        move || Preview::new(path.clone(), forced, trace.clone()),
        Preview::update,
        Preview::view,
    )
    .title(Preview::title)
    .theme(Preview::theme)
    .subscription(Preview::subscription)
    .default_font(ui::mono_font())
    .window(window::Settings {
        platform_specific: ui::app_id("omaspec-preview"),
        ..Default::default()
    })
    .run()
}

#[derive(Clone)]
pub struct IndexedProject(std::sync::Arc<std::sync::Mutex<Option<Index>>>);

impl std::fmt::Debug for IndexedProject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("IndexedProject")
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Worker(worker::Event),
    Paper(paper::Message),
    ScaleFactor(f32),
    SystemTheme(iced::theme::Mode),
    Key(keyboard::Event),
    Copied(Result<&'static str, String>),
    ProjectIndexed(Option<(IndexedProject, crate::index::Snapshot)>),
}

struct Preview {
    path: PathBuf,
    name: String,
    forced: Option<Language>,
    worker: Option<Worker>,

    theme_name: String,
    palette: Palette,
    theme: Theme,
    font: Font,

    paper: Paper,
    notice: Option<String>,
    /// The folder of the project whose map is shown, by its path there:
    /// the project itself when empty; a click on a folder's tile goes
    /// into it.
    folder: String,
    /// The files shown before a click on a link brought this one, each
    /// with the folder of its map, to go back to with Backspace.
    back: Vec<(PathBuf, String)>,
    /// The index of the project whose map is shown: a change in it draws
    /// the map again, and only the files that changed are read.
    index: Option<Index>,
    project_dirs: std::sync::Arc<Vec<PathBuf>>,
    /// The trace followed while it is written (`--follow`), until Esc.
    trace: Option<PathBuf>,
}

impl Preview {
    fn new(
        path: PathBuf,
        forced: Option<Language>,
        trace: Option<PathBuf>,
    ) -> (Self, Task<Message>) {
        let omarchy = Omarchy::load_current();
        let palette = omarchy.palette.legible();
        let theme_name = omarchy.name.unwrap_or_else(|| "built-in".into());
        let preview = Self {
            name: path.file_name().map_or_else(
                || path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            ),
            path,
            forced,
            worker: None,
            theme: ui::iced_theme(&theme_name, &palette),
            theme_name,
            palette,
            font: ui::mono_font(),
            paper: Paper::foldable(),
            notice: None,
            folder: String::new(),
            back: Vec::new(),
            index: None,
            project_dirs: std::sync::Arc::default(),
            trace,
        };
        let scale = window::latest()
            .and_then(window::scale_factor)
            .map(Message::ScaleFactor);
        let sys_theme =
            if cfg!(not(test)) && omaspec_theme::current_dir().is_none_or(|d| !d.is_dir()) {
                iced_runtime::system::theme().map(Message::SystemTheme)
            } else {
                Task::none()
            };
        (preview, Task::batch([scale, sys_theme]))
    }

    fn title(&self) -> String {
        format!("Omaspec · {}", self.name)
    }

    fn theme(&self) -> Theme {
        self.theme.clone()
    }

    fn subscription(&self) -> Subscription<Message> {
        let theme_dir = omaspec_theme::current_dir().filter(|d| d.is_dir());
        let sys_changes = if theme_dir.is_none() {
            iced_runtime::system::theme_changes().map(Message::SystemTheme)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            sys_changes,
            worker::service(worker::Watched {
                theme_dir,
                font_dir: ui::fontconfig_dir(),
                inbox_dir: None,
            })
            .map(Message::Worker),
            worker::watch(
                std::iter::once(self.path.clone())
                    .chain(self.trace.clone())
                    .collect(),
            )
            .map(Message::Worker),
            worker::watch_projects(
                self.index
                    .as_ref()
                    .map(Index::dirs)
                    .unwrap_or_else(|| std::sync::Arc::clone(&self.project_dirs)),
            )
            .map(Message::Worker),
            keyboard::listen().map(Message::Key),
            window::events().filter_map(|(_, event)| match event {
                window::Event::Rescaled(factor) => Some(Message::ScaleFactor(factor)),
                _ => None,
            }),
        ])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Worker(event) => self.worker_event(event),
            Message::Paper(paper::Message::Pick(at)) => {
                // No editor here to jump in; say where it is.
                self.notice = Some(match self.paper.label_at(at) {
                    Some((label, source)) => {
                        match self.paper.written_at(&source, &label.text, label.nth) {
                            Some((line, _)) => format!("line {}: {}", line + 1, label.text),
                            None => format!("“{}” is not in the source", label.text),
                        }
                    }
                    None => "no label there".into(),
                });
                Task::none()
            }
            Message::Paper(paper::Message::Follow(at)) => self.follow(at),
            Message::Paper(message) => {
                // The bar's ✕ ends following the trace too.
                if matches!(message, paper::Message::StopPlay) {
                    self.stop_following();
                }
                let task = self.paper.update(message).map(Message::Paper);
                // A container folded or unfolded: drawn again.
                if self.paper.take_refold() {
                    return Task::batch([task, self.request_render()]);
                }
                task
            }
            Message::ScaleFactor(factor) => self.paper.set_scale_factor(factor).map(Message::Paper),
            Message::SystemTheme(mode) => {
                if omaspec_theme::current_dir().is_none_or(|d| !d.is_dir()) {
                    let wanted = match mode {
                        iced::theme::Mode::Light => omaspec_theme::Mode::Light,
                        _ => omaspec_theme::Mode::Dark,
                    };
                    let omarchy = Omarchy::for_system(wanted);
                    let palette = omarchy.palette.legible();
                    self.theme_name = omarchy.name.unwrap_or_else(|| "built-in".into());
                    self.theme = ui::iced_theme(&self.theme_name, &palette);
                    self.palette = palette;
                }
                Task::none()
            }
            Message::Key(event) => self.key(event),
            Message::Copied(result) => {
                self.notice = Some(match result {
                    Ok(what) => {
                        ui::notify(
                            "Diagram copied",
                            &format!("as {what}, with its source inside"),
                        );
                        format!("copied {what}")
                    }
                    Err(err) => err,
                });
                Task::none()
            }
            Message::ProjectIndexed(done) => {
                if let Some((holder, snap)) = done {
                    self.index = holder
                        .0
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .take();
                    self.project_dirs = snap.dirs;
                    if self.name == omaspec_core::project::FILE
                        && let Some(worker) = self.worker.clone()
                    {
                        self.paper.request_map(
                            &worker,
                            0,
                            crate::look::MAP_SKIN.into(),
                            snap.atlas,
                            self.folder.clone(),
                        );
                    }
                }
                Task::none()
            }
        }
    }

    fn worker_event(&mut self, event: worker::Event) -> Task<Message> {
        match event {
            worker::Event::Connected(worker) => {
                self.worker = Some(worker);
                return self.request_render();
            }
            // What the trace followed says since moves the play.
            worker::Event::FileChanged(path)
                if self.trace.as_ref().is_some_and(|t| same(t, &path)) =>
            {
                self.paper.follow_more();
            }
            worker::Event::FileChanged(_) | worker::Event::ProjectChanged => {
                self.after(Alarm::File, FILE_SETTLE);
            }
            worker::Event::ThemeChanged => self.after(Alarm::Theme, THEME_SETTLE),
            worker::Event::FontChanged => self.after(Alarm::Font, THEME_SETTLE),
            worker::Event::Due(Alarm::Font) => self.font = ui::current_mono_font(),
            worker::Event::Due(Alarm::File) => return self.request_render(),
            worker::Event::Due(Alarm::Theme) => {
                let omarchy = Omarchy::load_current();
                let palette = omarchy.palette.legible();
                self.theme_name = omarchy.name.unwrap_or_else(|| "built-in".into());
                self.theme = ui::iced_theme(&self.theme_name, &palette);
                self.palette = palette;
            }
            worker::Event::InboxChanged => {}
            worker::Event::Due(_) => {}
            worker::Event::WatchFailed(err) => {
                self.notice = Some(format!("not following the file: {err}"));
            }
            worker::Event::Rendered(answer) => {
                self.notice = None;
                let task = self.paper.rendered(*answer).map(Message::Paper);
                // The trace to follow plays as soon as the machine is drawn,
                // and again after each change to it.
                if let Some(trace) = self.trace.clone()
                    && self.paper.following().is_none()
                    && let Err(why) = self.paper.start_live(trace, &self.name)
                {
                    self.notice = Some(format!("not following the trace: {why}"));
                }
                return task;
            }
        }
        Task::none()
    }

    fn after(&self, alarm: Alarm, delay: Duration) {
        if let Some(worker) = &self.worker {
            worker.after(alarm, delay);
        }
    }

    /// Reads the file and asks the worker to render it.
    fn request_render(&mut self) -> Task<Message> {
        let Some(worker) = self.worker.clone() else {
            return Task::none();
        };
        match crate::files::read_input(Some(&self.path)).map(|input| input.text) {
            // A Markdown document: all its diagrams, one under another.
            Ok(source) if omaspec_core::markdown::is_markdown(&self.name) => {
                let place = Place::of(&self.path, None);
                self.paper
                    .request_document(&worker, 0, source.into(), place);
                Task::none()
            }
            // A project's file: the project's map, in the files' colors.
            Ok(_) if self.name == omaspec_core::project::FILE => self.refresh_project(),
            Ok(source) => {
                self.index = None;
                self.project_dirs = std::sync::Arc::default();
                let hint = Language::from_file_name(&self.name);
                let language = self.forced.unwrap_or_else(|| detect(&source, hint));
                let place = Place::of(&self.path, None);
                self.paper
                    .request_linked(&worker, 0, source.into(), language, place, None);
                Task::none()
            }
            // Mid-save the file can be briefly missing; the next event retries.
            Err(err) => {
                self.paper.status = Status::Unreadable(format!("{err:#}"));
                Task::none()
            }
        }
    }

    /// Refreshes the project's index on the background worker pool so
    /// scanning thousands of files never stalls the preview window.
    fn refresh_project(&mut self) -> Task<Message> {
        let Some(root) = std::path::absolute(&self.path)
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
        else {
            return Task::none();
        };
        let index = self.index.take();
        Task::perform(
            worker::blocking(move || {
                let mut idx = match index {
                    Some(idx) if idx.root() == root => idx,
                    _ => Index::new(&root),
                };
                let _ = idx.refresh();
                let snap = idx.snapshot();
                (
                    IndexedProject(std::sync::Arc::new(std::sync::Mutex::new(Some(idx)))),
                    snap,
                )
            }),
            Message::ProjectIndexed,
        )
    }

    /// A click on a tile of a map or a state with a diagram of its own:
    /// the window follows that diagram from now on; on a folder's tile,
    /// it shows the folder's map.
    fn follow(&mut self, at: iced::Point) -> Task<Message> {
        let Some(link) = self.paper.link_at(at).cloned() else {
            return Task::none();
        };
        let Some(root) = Place::of(&self.path, None).map(|p| p.root) else {
            return Task::none();
        };
        if let Some(folder) = link.folder {
            let was = std::mem::replace(&mut self.folder, folder);
            self.back.push((self.path.clone(), was));
            return self.show_path();
        }
        match link.files.as_slice() {
            [file] => {
                let to = root.join(file);
                let from = std::mem::replace(&mut self.path, to);
                let folder = std::mem::take(&mut self.folder);
                self.back.push((from, folder));
                self.show_path()
            }
            files => {
                self.notice = Some(format!(
                    "{} names {} diagrams: {}",
                    link.name,
                    files.len(),
                    files.join(", ")
                ));
                Task::none()
            }
        }
    }

    /// Shows the file at `self.path`, fitted, as if the window had opened
    /// on it.
    /// Ends following the trace, where the play that stops follows it:
    /// a change to the diagram does not start it again.
    fn stop_following(&mut self) {
        if self.paper.following().is_some() {
            self.trace = None;
        }
    }

    fn show_path(&mut self) -> Task<Message> {
        // The trace is followed on the machine it was asked for, not on
        // the diagrams a link leads to.
        self.notice = self
            .trace
            .take()
            .map(|_| "stopped following the trace: it belongs to the diagram before".to_owned());
        self.name = self.path.file_name().map_or_else(
            || self.path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        self.paper.view = paper::View::default();
        self.request_render()
    }

    fn key(&mut self, event: keyboard::Event) -> Task<Message> {
        let keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
            return Task::none();
        };
        let back = matches!(key.as_ref(), Key::Named(Named::ArrowLeft)) && modifiers.alt()
            || matches!(key.as_ref(), Key::Named(Named::Backspace)) && !self.paper.playing();
        if back && !modifiers.control() {
            if let Some((path, folder)) = self.back.pop() {
                self.path = path;
                self.folder = folder;
                return self.show_path();
            }
            return Task::none();
        }
        if modifiers.control() || modifiers.alt() || modifiers.logo() {
            return Task::none();
        }
        let paper = &mut self.paper;
        let playing = paper.playing();
        let step = |ask| paper::Message::Play(ask);
        let task = match key.as_ref() {
            Key::Named(Named::F5) | Key::Character("p") => {
                // A play by hand ends following the trace, or comes after.
                if paper.following().is_some() || !playing {
                    self.trace = None;
                }
                if playing {
                    paper.update(paper::Message::StopPlay)
                } else if paper.unfold_all() {
                    // A play shows the whole machine.
                    paper.take_refold();
                    self.notice = Some("every container unfolded: press F5 again to play".into());
                    return self.request_render();
                } else {
                    self.notice = paper.start_play().err();
                    Task::none()
                }
            }
            Key::Character("u") if !playing => {
                if paper.unfold_all() {
                    paper.take_refold();
                    return self.request_render();
                }
                Task::none()
            }
            Key::Named(Named::Escape) if !playing && paper.focused().is_some() => {
                paper.set_focus(None);
                Task::none()
            }
            Key::Character(c) if playing && c.len() == 1 && ("1"..="9").contains(&c) => {
                let n = c.parse::<usize>().unwrap_or(1);
                paper.update(step(Ask::Take(n - 1)))
            }
            Key::Named(Named::Space | Named::Enter) if playing => paper.update(step(Ask::Next)),
            Key::Named(Named::Backspace) if playing => paper.update(step(Ask::Back)),
            Key::Named(Named::Home) if playing => paper.update(step(Ask::Restart)),
            Key::Named(Named::Escape) if playing => {
                // Esc ends following the trace too.
                if paper.following().is_some() {
                    self.trace = None;
                }
                paper.update(paper::Message::StopPlay)
            }
            Key::Character("+" | "=") => paper.zoom(KEY_ZOOM),
            Key::Character("-") => paper.zoom(1.0 / KEY_ZOOM),
            Key::Character("0") => paper.actual_size(),
            Key::Character("f") => paper.fit(),
            Key::Character("h") | Key::Named(Named::ArrowLeft) => paper.pan(KEY_PAN, 0.0),
            Key::Character("l") | Key::Named(Named::ArrowRight) => paper.pan(-KEY_PAN, 0.0),
            Key::Character("k") | Key::Named(Named::ArrowUp) => paper.pan(0.0, KEY_PAN),
            Key::Character("j") | Key::Named(Named::ArrowDown) => paper.pan(0.0, -KEY_PAN),
            Key::Character("c") => {
                return self
                    .paper
                    .copy(
                        Format::Png,
                        &self.name,
                        crate::look::palette_stage(&self.palette),
                    )
                    .map(Message::Copied);
            }
            Key::Character("C") => {
                return self
                    .paper
                    .copy(
                        Format::Svg,
                        &self.name,
                        crate::look::palette_stage(&self.palette),
                    )
                    .map(Message::Copied);
            }
            Key::Character("r") => {
                return self.request_render();
            }
            Key::Character("q") => return iced::exit(),
            _ => return Task::none(),
        };
        task.map(Message::Paper)
    }

    fn view(&self) -> Element<'_, Message> {
        column![
            self.paper
                .view(&self.palette, self.font, false)
                .map(Message::Paper),
            self.status_bar()
        ]
        .into()
    }

    /// The notice, else the keys of the play that runs; gone once it stops.
    fn note(&self) -> Option<&str> {
        let keys = match self.paper.following() {
            Some(_) => FOLLOW_KEYS,
            None => PLAY_KEYS,
        };
        self.notice
            .as_deref()
            .or(self.paper.playing().then_some(keys))
    }

    /// One line: file and language, the state (or an error, cut to fit),
    /// the zoom.
    fn status_bar(&self) -> Element<'_, Message> {
        let p = &self.palette;
        let label = |s: String, c: Rgb| {
            text(s)
                .font(self.font)
                .size(13)
                .color(ui::color(c))
                .wrapping(text::Wrapping::None)
        };
        let (state, color) = self.paper.state(p);
        let middle = match (self.note(), &self.paper.status) {
            (Some(notice), _) => row![
                label(state, color),
                label(format!("  {notice}"), p.light_foreground)
            ],
            (None, Status::InSync) => row![
                label(state, color),
                label(
                    "   +/- zoom · f fit · c copy · q quit".into(),
                    p.dark_foreground
                )
            ],
            (None, _) => row![label(state, color)],
        };
        let language = if omaspec_core::markdown::is_markdown(&self.name) {
            "Markdown"
        } else {
            self.paper
                .diagram
                .as_ref()
                .map_or("", |d| d.language.name())
        };
        let bar = row![
            label("󰈸".into(), p.accent),
            label(self.name.clone(), p.foreground),
            label(language.into(), p.dark_foreground),
            container(middle).width(Length::Fill).clip(true),
            label(
                format!("{:.0}%", self.paper.zoom_percent()),
                p.dark_foreground
            ),
        ]
        .spacing(10);
        ui::bar(bar.into(), p)
    }
}

/// Checks that `path` names a file the preview can follow.
pub fn check(path: &Path) -> anyhow::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    anyhow::ensure!(path.is_file(), "{}: no such file", path.display());
    Ok(path)
}

#[cfg(test)]
mod tests {
    use iced::Size;
    use iced::keyboard::key::{NativeCode, Physical};
    use iced::keyboard::{Location, Modifiers};
    use omaspec_render::{Engine, RenderError};

    use super::*;
    use crate::paper::testing::{answer, drawn, tall};
    use crate::worker::Drawn;

    const FLOW: &str = "flowchart LR\n  A[Edit] --> B{Saved?}\n  B -->|yes| C[Render]\n";

    /// Runs `task`, one the preview gave, to its end here and now, as the
    /// window's runtime runs it ([`crate::at_once`]).
    fn run(p: &mut Preview, task: Task<Message>) {
        crate::at_once::here(task, |message| p.update(message));
    }

    /// Hands `message` to the preview and runs what it gives ([`run`]).
    fn send(p: &mut Preview, message: Message) {
        let task = p.update(message);
        run(p, task);
    }

    fn rendered(id: u64, result: Result<Drawn, RenderError>) -> Message {
        Message::Worker(worker::Event::Rendered(Box::new(answer(0, id, result))))
    }

    /// A preview with `drawn` on screen, on a screen with scale factor 2
    /// like the headless snapshot.
    fn showing(drawn: Drawn) -> Preview {
        let (mut p, _) = Preview::new(PathBuf::from("/tmp/flow.mmd"), None, None);
        let _ = p.update(Message::ScaleFactor(2.0));
        let _ = p.update(Message::Paper(paper::Message::Viewport(Size::new(
            900.0, 520.0,
        ))));
        p.paper.pretend_requested(1);
        send(&mut p, rendered(1, Ok(drawn)));
        // It has faded in, as a reader finds it.
        send(&mut p, Message::Paper(paper::Message::Faded));
        p
    }

    fn showing_flow() -> Preview {
        showing(drawn(FLOW, Language::Mermaid))
    }

    fn press(c: &str) -> Message {
        let key = Key::Character(c.into());
        Message::Key(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location: Location::Standard,
            modifiers: Modifiers::empty(),
            text: Some(c.into()),
            repeat: false,
        })
    }

    #[test]
    fn shows_the_diagram_fitted_and_in_sync() {
        let p = showing_flow();
        assert!(matches!(p.paper.status, Status::InSync));
        // It fills the pane along the side that limits it, but for the
        // margin, or has grown as far as a fit grows.
        let view = p.paper.view;
        let (size, pane) = (p.paper.diagram.as_ref().unwrap().size, p.paper.viewport());
        let shown = size * view.zoom;
        assert!(view.fit && view.zoom > 1.0, "{view:?}");
        assert!(
            view.zoom == crate::paper::view::MAX_FIT
                || (pane.width - shown.width - 48.0).abs() < 0.5
                || (pane.height - shown.height - 48.0).abs() < 0.5,
            "{shown:?} in {pane:?}"
        );
        assert!(p.paper.overview_shown() && p.paper.detail().0.is_none());
        assert_eq!(
            p.paper.diagram.as_ref().unwrap().drawn.engine,
            Engine::NativeMermaid
        );
    }

    #[test]
    fn large_diagrams_stay_sharp_when_zoomed_in() {
        // The zoom to 100 % has arrived before the pan, however slow the
        // machine: the time is the test's own.
        let _clock = crate::clock::Recording::start();
        let mut p = showing(tall());
        assert!(p.paper.overview_shown() && p.paper.detail().0.is_none());

        let zoomed = p.update(press("0"));
        crate::clock::advance(Duration::from_secs(2));
        let detail = p.paper.detail().0.expect("a detail at 100 %");
        assert_eq!(detail.scale, 2.0);
        let (region, seen) = (detail.region(), p.paper.view.visible(p.paper.viewport()));
        assert!(region.x <= seen.x && region.y <= seen.y);
        assert!(region.x + region.width >= seen.x + seen.width);
        assert!(region.y + region.height >= seen.y + seen.height);
        run(&mut p, zoomed);
        assert!(p.paper.detail().1);

        // A short pan needs nothing new, fitting needs no detail.
        let _ = p.update(press("j"));
        assert_eq!(p.paper.detail().0, Some(detail));
        let _ = p.update(press("f"));
        assert_eq!(p.paper.detail(), (None, false));
    }

    #[test]
    fn late_rasters_are_dropped() {
        let mut p = showing(tall());
        let _ = p.update(press("0"));
        let early = p.paper.early_detail();
        let _ = p.update(press("+"));
        let _ = p.update(Message::Paper(paper::Message::Detail(1, early)));
        assert!(!p.paper.detail().1);
    }

    #[test]
    fn keeps_the_last_diagram_when_the_next_fails() {
        let mut p = showing_flow();
        p.paper.pretend_requested(2);
        let err = RenderError::Diagram {
            engine: Engine::Mermaid,
            line: Some(2),
            message: "unexpected token".into(),
        };
        let _ = p.update(rendered(2, Err(err)));
        assert!(matches!(p.paper.status, Status::Failed(_)));
        assert!(p.paper.diagram.is_some() && p.paper.overview_shown());
    }

    #[test]
    fn ignores_answers_older_than_the_shown_one() {
        let mut p = showing_flow();
        p.paper.pretend_requested(3);
        let _ = p.update(rendered(
            3,
            Ok(drawn("pie\n  \"a\": 1\n", Language::Mermaid)),
        ));
        let pie_size = p.paper.diagram.as_ref().unwrap().size;
        let _ = p.update(rendered(2, Ok(drawn(FLOW, Language::Mermaid))));
        assert_eq!(p.paper.diagram.as_ref().unwrap().size, pie_size);
    }

    #[test]
    fn p_plays_a_state_machine() {
        let source = "stateDiagram-v2\n[*] --> Idle\nIdle --> Busy : go\nBusy --> Idle : done\n";
        let (mut p, _) = Preview::new(PathBuf::from("/tmp/machine.mmd"), None, None);
        let _ = p.update(Message::Paper(paper::Message::Viewport(Size::new(
            900.0, 520.0,
        ))));
        p.paper.pretend_requested(1);
        let mut reply = answer(0, 1, Ok(drawn(source, Language::Mermaid)));
        reply.source = source.into();
        send(
            &mut p,
            Message::Worker(worker::Event::Rendered(Box::new(reply))),
        );
        let _ = p.update(press("p"));
        assert!(p.paper.playing(), "{:?}", p.notice);
        assert_eq!(p.note(), Some(PLAY_KEYS));
        let _ = p.update(press("1"));
        let later = std::time::Instant::now() + std::time::Duration::from_secs(10);
        assert_eq!(p.paper.take_jump(later), Some(2));
        let _ = p.update(press("p"));
        assert!(!p.paper.playing());
        // The keys go with the play.
        assert_eq!(p.note(), None);
    }

    #[test]
    fn keys_zoom_pan_and_fit() {
        let mut p = showing_flow();
        let fitted = p.paper.view;
        let _ = p.update(press("+"));
        assert!(p.paper.view.zoom > fitted.zoom && !p.paper.view.fit);
        let _ = p.update(press("l"));
        assert!(p.paper.view.center.x > fitted.center.x);
        let _ = p.update(press("0"));
        assert_eq!(p.paper.view.zoom, 1.0);
        let _ = p.update(press("f"));
        assert_eq!(p.paper.view, fitted);
    }

    /// Writes headless screenshots when OMASPEC_SNAPSHOT_DIR is set:
    /// `preview` fitted and `preview-zoomed`, each with the renderer's name
    /// added (`preview-wgpu.png`).
    #[test]
    fn snapshot() {
        let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
            return;
        };
        let dir = PathBuf::from(dir);
        let mut p = showing_flow();
        shoot(&p, &dir, "preview");
        for _ in 0..8 {
            let _ = p.update(press("+"));
        }
        send(&mut p, press("j"));
        shoot(&p, &dir, "preview-zoomed");
        // A Markdown document: its diagrams one under another.
        let doc = "# Door\n\n```plantuml\n@startuml\ntitle Door\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n```\n\n\
                   A visit:\n\n```mermaid\nsequenceDiagram\n  User->>Door: open\n  User->>Door: close\n```\n";
        let p = showing(crate::paper::testing::drawn_document(doc));
        shoot(&p, &dir, "preview-markdown");
    }

    fn shoot(p: &Preview, dir: &Path, name: &str) {
        let settings = iced::Settings {
            default_font: p.font,
            ..Default::default()
        };
        let mut ui =
            iced_test::simulator::Simulator::with_size(settings, Size::new(900.0, 545.0), p.view());
        ui::snapshot(&mut ui, &p.theme, dir, name);
    }
}
