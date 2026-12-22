//! The editor window: diagram source in the middle, the diagram on the
//! right, the project folder as a tree on the left. Lint findings show in
//! the text while typing; the diagram is drawn again after a short pause,
//! or at once with Ctrl+Enter. Ctrl+Shift+[ folds the block at the caret,
//! Ctrl+Shift+] unfolds it. Ctrl+click in the diagram jumps to its line.
//! The label at the caret lights on the sheet in the theme accent and glides
//! there, the way a zoom does.
//!
//! Ctrl+Shift+P opens every command as a list, in the window whose keys
//! asked, so typing starts in its field. Ctrl+Shift+N moves the diagram
//! into a window of its own (a second monitor), with the keys of the
//! preview window; closing it brings the diagram back. Super+F is left
//! to Omarchy, which fullscreens the whole window.
//!
//! The window keeps its session (tabs, unsaved text, folder) and brings it
//! back on the next start, so closing it loses nothing.
//!
//! Keys: Ctrl+S save, Ctrl+Shift+S save as, Ctrl+O open a file, folder or
//! image with a diagram inside, Ctrl+P find a diagram, Ctrl+Shift+E browse
//! the examples, Ctrl+Shift+F find
//! in all tabs, Ctrl+Shift+H replace in all tabs, Ctrl+Shift+D compare
//! with another tab or a git commit, Ctrl+Shift+I format, Ctrl+Shift+C
//! copy the diagram as PNG, Ctrl+Enter render now, Ctrl+N new tab, Ctrl+W
//! close tab, Ctrl+PageDown/PageUp next/previous tab, Ctrl+B sidebar
//! on/off, Ctrl+Alt+arrows move between the project, the editor and the
//! diagram, Ctrl+Q quit, Alt+= / Alt+- zoom the diagram, Alt+0 100 %,
//! Alt+F fit, Alt+Z word wrap. The
//! editor's own: Ctrl+F find, Ctrl+H replace, Ctrl+/ comment, F8 next
//! finding, Ctrl+Z undo.

mod anchored;
mod animate;
mod assist;
mod beside;
mod building;
pub(crate) mod compare;
mod dialogs;
mod dispatch;
mod doc;
mod files;
pub(crate) mod films;
mod flight;
mod fold;
pub(crate) mod folder;
mod follow;
mod gallery;
pub(crate) mod gifs;
mod hand;
mod help;
mod ink;
mod keys;
mod links;
mod lockstep;
mod menu;
mod message;
pub mod moving;
mod panes;
mod picker;
mod places;
mod play;
mod present;
mod prompt;
mod rename;
mod reveal;
mod screen;
mod search;
mod session;
mod settings;
pub(crate) mod site;
mod sweep;
mod syntax;
pub mod table;
mod tabs;
mod takes;
mod theme;
mod tidy;
mod timelapse;
mod tools;
mod traffic;
mod update;
mod view;
mod views;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iced::keyboard::{Key, Modifiers, key::Named};
use iced::time::Instant;
use iced::widget::pane_grid;
use iced::{Animation, Font, Size, Subscription, Task, Theme, window};
use omaspec_core::Language;
#[cfg(test)]
use omaspec_core::skin::Pack;
use omaspec_model::Specs;
#[cfg(test)]
use omaspec_render::export::Format;
use omaspec_theme::{Palette, Theme as Omarchy};

use crate::icons::Icons;
use crate::paper;
use crate::ui;
#[cfg(test)]
use crate::worker::Alarm;
use crate::worker::{self, Worker};
use compare::Compare;
#[cfg(test)]
use compare::Target;
use dispatch::Pending;
use doc::{Doc, Look};
use help::Help;
pub use message::{Command, Message, Mode};
use message::{blocks_while_asking, shortcut};
#[cfg(test)]
use picker::Kind;
use picker::Picker;
use prompt::{Asking, ExportLook, Prompt};
use reveal::Reveal;
use session::{Store, WindowBounds};
use theme::icons_for;

/// Lint this long after the last keystroke.
const LINT_PAUSE: Duration = Duration::from_millis(150);
/// Render this long after the last keystroke.
const RENDER_PAUSE: Duration = Duration::from_millis(400);
/// Write the session this long after the last change.
const SESSION_PAUSE: Duration = Duration::from_secs(1);
/// A line jumped to stays lit this long.
const FLASH: Duration = Duration::from_millis(700);
/// Editors write a file in several steps; read it once they are done.
const FILE_SETTLE: Duration = Duration::from_millis(100);
/// A theme switch replaces several files.
const THEME_SETTLE: Duration = Duration::from_millis(200);
const KEY_ZOOM: f32 = 1.25;
const PROMPT: &str = "prompt";
const PICKER: &str = "picker";
const REPLACE: &str = "replace";
/// The tab bar, so the active tab can be brought into view.
const TABS: &str = "tabs";

/// The id of the tab of the document with `key`, so the bar can find it.
fn tab_id(key: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("tab-{key}"))
}

/// The sidebar's share of the left half of the window (of all of it while
/// the diagram has its own window: half that).
const SIDEBAR_SHARE: f32 = 0.32;

/// What the editor opens with: files and a folder from the command line.
#[derive(Debug, Default)]
pub struct Start {
    pub files: Vec<PathBuf>,
    pub folder: Option<PathBuf>,
    pub forced: Option<Language>,
}

impl Start {
    /// Command line paths: folders set the folder (the last one wins),
    /// everything else opens as a file.
    pub fn new(paths: Vec<PathBuf>, forced: Option<Language>) -> Self {
        let (folders, files): (Vec<PathBuf>, Vec<PathBuf>) =
            paths.into_iter().partition(|p| p.is_dir());
        Self {
            files,
            folder: folders.into_iter().last(),
            forced,
        }
    }
}

pub fn run(start: Start) -> iced::Result {
    let (store, notice) = match Store::open() {
        Ok(Some(store)) => (Some(store), None),
        Ok(None) => {
            // When another Omaspec window owns the session and the user opened
            // a file or folder (e.g. double-clicking a `.puml` file on Windows),
            // hand it off to the running window instead of spawning a second one.
            if (!start.files.is_empty() || start.folder.is_some())
                && session::send_to_running(&start.files, start.folder.as_deref())
            {
                return Ok(());
            }
            (
                None,
                Some("another Omaspec window keeps the session; this one keeps none".to_owned()),
            )
        }
        Err(err) => (None, Some(format!("no session: {err:#}"))),
    };
    // The boot function may be called more than once; only the first gets
    // the store.
    let boot = Mutex::new(Some((start, store, notice)));
    let mut app = iced::daemon(
        move || {
            let (start, store, notice) = boot
                .lock()
                .ok()
                .and_then(|mut b| b.take())
                .unwrap_or_default();
            let (mut app, task) = App::new(start, store);
            if notice.is_some() {
                app.notice = notice;
            }
            (app, task)
        },
        App::update_timed,
        App::view_timed,
    )
    .title(App::title)
    .theme(App::theme)
    .subscription(App::subscription)
    .default_font(ui::mono_font());
    for font in scrive_iced::required_fonts() {
        app = app.font(*font);
    }
    let ran = app.run();
    // An animation still being drawn is finished and written, not cut
    // off with the GPU under it.
    animate::finish();
    ran
}

/// One area of the grid. The project tree sits left of the source, the
/// diagram on the right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pane {
    Files,
    Source,
    Diagram,
}

/// How long the tab highlight and the area frame take to move over.
const TAB_FADE: Duration = Duration::from_millis(160);

struct App {
    docs: Vec<Doc>,
    active: usize,
    next_key: u64,
    forced: Option<Language>,
    worker: Option<Worker>,
    /// Where the session goes; `None` when another window keeps it.
    store: Option<Store>,

    /// The folder in the sidebar and the picker.
    folder: Option<PathBuf>,
    /// Optional default export folder applied to all diagram exports; `None`
    /// defaults to each diagram file's own folder.
    export_dir: Option<PathBuf>,
    /// The diagrams in it, relative to it. The file picker uses this; the
    /// sidebar draws `tree` instead.
    files: Vec<PathBuf>,
    /// Project folders the tree has open, relative to `folder`.
    open_dirs: HashSet<PathBuf>,
    /// Immediate children of a relative directory. The project root is an
    /// empty path.
    tree: HashMap<PathBuf, folder::Listing>,
    /// The state machines of each project folder an open diagram is in,
    /// which sequence diagrams are checked against.
    specs: HashMap<PathBuf, Arc<Specs>>,
    /// The machines of the participants beside a scenario that plays
    /// ([`beside`]).
    beside: Option<beside::Beside>,
    /// The latest render ticket of a machine's pane beside a scenario,
    /// which the next panes under the same keys take theirs on from.
    beside_tickets: u64,
    /// All diagrams of each such project folder, which maps show and
    /// states link to; and the same in the diagram's colors.
    atlases: HashMap<PathBuf, Arc<omaspec_render::Atlas>>,
    themed_atlases: HashMap<PathBuf, Arc<omaspec_render::Atlas>>,
    /// Each such project folder's index, which reads again only the
    /// files that changed; shared with the refresh under way.
    indexes: HashMap<PathBuf, Arc<Mutex<crate::index::Index>>>,
    /// The folders of each such project, and of all of them those watched.
    project_dirs: HashMap<PathBuf, Arc<Vec<PathBuf>>>,
    /// What the rename prompt renames.
    renaming: Option<rename::Renaming>,
    /// The looks the projects pin.
    looks: crate::look::Pinned,
    /// The Markdown documents of each project open, with their texts, for
    /// the search; its diagrams' texts are in `atlases`.
    documents: HashMap<PathBuf, Arc<Vec<(String, String)>>>,
    watched: Arc<Vec<PathBuf>>,
    /// A link being followed, while the zoom into it runs.
    following: Option<links::Following>,
    /// The diagrams followed into, from the first.
    trail: Vec<links::Step>,
    /// Set while the sidebar shows Help Omaspec.
    help: Option<Help>,
    /// The name `omaspec-project.toml` gives the sidebar's folder, when it
    /// is a project's root.
    project_name: Option<String>,

    theme_name: String,
    chosen_theme: Option<String>,
    system_mode: omaspec_theme::Mode,
    palette: Palette,
    theme: Theme,
    look: Look,
    font: Font,

    panes: pane_grid::State<Pane>,
    /// The area a click or Ctrl+Alt+arrows last chose.
    focus: Pane,
    /// The diagram pane's size, for a document that comes into view.
    paper_size: Size,
    /// The editor window, and the diagram's own window while it has one.
    main: window::Id,
    detached: Option<window::Id>,
    /// The diagram presented, its notes in this window ([`present`]).
    presenting: Option<present::Presenting>,
    main_scale: f32,
    detached_scale: f32,

    prompt: Option<Prompt>,
    picker: Option<Picker>,
    /// The window the picker is drawn in. It has to be the one that has
    /// the keyboard, or typing never reaches the field.
    picker_on: Option<window::Id>,
    /// The window whose keys are running a command, for that call only.
    command_window: Option<window::Id>,
    /// The gallery of examples over the editor window, while it is open.
    gallery: Option<gallery::Gallery>,
    /// Whether the settings dialog (`Ctrl+,`) is open over the main window.
    settings_open: bool,
    /// The pictures of its tiles, kept for the next time.
    thumbs: gallery::Thumbs,
    /// The editor window's size, which sets how many tiles fit in a row,
    /// and whether the diagram stands below the source rather than beside
    /// it ([`stacked`]).
    main_size: Size,
    stacked: bool,
    detached_size: Size,
    /// Persisted non-maximized bounds + maximized flag for main and detached windows.
    main_bounds: Option<WindowBounds>,
    detached_bounds: Option<WindowBounds>,
    /// Single-instance handoff directory watched while this window holds `store`.
    inbox_dir: Option<PathBuf>,
    /// The menu open in one of the windows (docs/adr/0025).
    menu: Option<menu::Open>,
    /// The tab whose pane shows the skin the menu points at, before it is
    /// chosen; its own picture comes back when the menu leaves it.
    previewing: Option<u64>,
    /// The files opened last, the newest first; the session keeps them.
    recent_files: Vec<std::path::PathBuf>,
    /// The menu bar is shown; the session keeps it.
    bar_shown: bool,
    /// The outline stands beside the source; the session keeps it.
    outline_shown: bool,
    /// The toolbar over the diagram is shown with the bar; the session
    /// keeps it.
    toolbar: bool,
    /// Alt went down and no other key since: letting it go shows or hides
    /// the bar.
    alt_armed: bool,
    /// The window that last lost focus and when, so switching between the main
    /// and detached windows does not trigger redundant filesystem rescans.
    last_unfocused: Option<(window::Id, Instant)>,
    /// When a window last changed DPI scale factor, so transient logical-size
    /// jumps during Windows `WM_DPICHANGED` do not flip the pane layout.
    rescaled_at: Option<Instant>,
    /// An example opened to be played: its tab plays once it is drawn.
    play_when_drawn: Option<u64>,
    /// The trace each tab follows as it is written, by its key: watched,
    /// and played again once the tab is drawn anew ([`follow`]).
    traces: HashMap<u64, PathBuf>,
    /// The diagram takes the active Omarchy colors at render time. The
    /// file stays as it is.
    follow_theme: bool,
    /// What a film's `--look` lays over the diagram, over a project's
    /// pinned look and the theme's colors; `Some(None)` the file's own
    /// colors ([`super::moving::colors`]).
    pub(super) look_over: Option<Option<crate::look::Skin>>,
    /// An export asks where in the desktop's own dialog ([`crate::file_dialog`]);
    /// without it, or where none answers, in the bottom line. Tests ask
    /// there.
    pub(super) dialogs: bool,
    /// Render requests whose picture was colored on top of the file, so
    /// the answer can be read back against the file's lines.
    pending: HashMap<(u64, u64), Pending>,
    /// The mark in the status line.
    mark: iced::widget::image::Handle,
    /// The mark, larger, for the diagram pane while it is empty.
    mark_large: iced::widget::image::Handle,
    /// The icons of the tabs, the sidebar and the status line.
    icons: Icons,
    /// The file picker has been used: the sidebar no longer points to it.
    picked: bool,
    /// Commands chosen from the palette lately, the latest first.
    recent: Vec<Command>,
    /// Compare A|B, for one tab.
    compare: Option<Compare>,
    notice: Option<String>,
    /// Files reported changed, read once the writer is done.
    changed: Vec<PathBuf>,
    /// A close was asked with unsaved changes; the next one discards them.
    leaving: bool,
    /// The document a Ctrl+W was refused for; the next one closes it.
    closing: Option<u64>,
    /// The active tab's name takes the accent color from this; the tab it
    /// left (`left_tab`) gives it back at the same time.
    tab_fade: Animation<bool>,
    left_tab: Option<u64>,
    /// The tab under the mouse.
    hovered_tab: Option<usize>,
    /// The focused area's frame takes the accent color from this; the
    /// area it left (`left_focus`) gives it back at the same time.
    focus_fade: Animation<bool>,
    left_focus: Option<Pane>,
}

impl App {
    fn new(start: Start, store: Option<Store>) -> (Self, Task<Message>) {
        Self::themed(start, store, Omarchy::load_current())
    }

    /// The window in the colors of `omarchy`.
    fn themed(start: Start, store: Option<Store>, omarchy: Omarchy) -> (Self, Task<Message>) {
        let inbox_dir = store.as_ref().and_then(Store::ensure_inbox);
        let session = store.as_ref().and_then(Store::load).unwrap_or_default();
        let chosen_theme = session.theme.clone();
        let omarchy = match (&chosen_theme, &omarchy.source) {
            (Some(name), omaspec_theme::Source::Fallback { .. }) => {
                Omarchy::bundled(name).unwrap_or(omarchy)
            }
            _ => omarchy,
        };
        let palette = omarchy.palette.legible();
        let system_mode = palette.mode;
        let theme_name = omarchy.name.unwrap_or_else(|| "built-in".into());
        let font = ui::mono_font();
        let look = Look::new(&palette, &omarchy.tweaks, font);
        let icons = icons_for(&palette, 1.0);
        let main_bounds = session.main_window.and_then(WindowBounds::sanitized);
        let detached_bounds = session.detached_window.and_then(WindowBounds::sanitized);
        let default_size = window::Settings::default().size;
        let (main_size, main_position, main_maximized) = match main_bounds {
            Some(b) => (b.size(), b.position(), b.maximized),
            None => (default_size, window::Position::Default, false),
        };
        let (main, open) = window::open(window::Settings {
            size: main_size,
            position: main_position,
            maximized: main_maximized,
            icon: crate::logo::icon(),
            platform_specific: ui::app_id("omaspec"),
            exit_on_close_request: false,
            ..Default::default()
        });
        let mut app = Self {
            docs: Vec::new(),
            active: 0,
            next_key: 1,
            forced: start.forced,
            worker: None,
            store,
            folder: None,
            export_dir: session.export_dir.clone(),
            files: Vec::new(),
            open_dirs: HashSet::new(),
            tree: HashMap::new(),
            specs: HashMap::new(),
            beside: None,
            beside_tickets: 0,
            atlases: HashMap::new(),
            themed_atlases: HashMap::new(),
            indexes: HashMap::new(),
            project_dirs: HashMap::new(),
            renaming: None,
            looks: crate::look::Pinned::default(),
            documents: HashMap::new(),
            watched: Arc::default(),
            following: None,
            trail: Vec::new(),
            help: None,
            project_name: None,
            theme: ui::iced_theme(&theme_name, &palette),
            theme_name,
            chosen_theme,
            system_mode,
            palette,
            look: Look {
                motion: session.motion,
                word_wrap: session.word_wrap,
                bands: session.bands,
                views: crate::worker::Views {
                    nested: session.nested,
                    table: session.table,
                    orbit: session.orbit && !session.table,
                },
                ..look
            },
            font,
            panes: layout(session.sidebar, true, false),
            stacked: false,
            focus: Pane::Source,
            paper_size: Size::ZERO,
            main,
            detached: None,
            presenting: None,
            main_scale: 1.0,
            detached_scale: 1.0,
            prompt: None,
            picker: None,
            picker_on: None,
            command_window: None,
            gallery: None,
            settings_open: false,
            thumbs: gallery::Thumbs::default(),
            main_size,
            detached_size: detached_bounds.map_or(default_size, WindowBounds::size),
            main_bounds,
            detached_bounds,
            inbox_dir,
            menu: None,
            previewing: None,
            recent_files: session.recent.clone(),
            bar_shown: session.menu_bar,
            outline_shown: session.outline,
            toolbar: session.toolbar,
            alt_armed: false,
            last_unfocused: None,
            rescaled_at: None,
            play_when_drawn: None,
            traces: HashMap::new(),
            follow_theme: session.follow_theme,
            look_over: None,
            dialogs: cfg!(not(test)),
            pending: HashMap::new(),
            mark: crate::logo::handle(),
            mark_large: crate::logo::large(),
            icons,
            picked: session.picked,
            recent: Vec::new(),
            compare: None,
            notice: None,
            changed: Vec::new(),
            leaving: false,
            closing: None,
            tab_fade: Animation::new(true),
            left_tab: None,
            hovered_tab: None,
            focus_fade: Animation::new(true),
            left_focus: None,
        };

        // The active tab, counted among those that come back.
        let mut active = 0;
        for (i, saved) in session.docs.iter().enumerate() {
            if let Some(doc) = app.restore(saved) {
                app.docs.push(doc);
            }
            if i < session.active {
                active = app.docs.len();
            }
        }
        app.active = active.min(app.docs.len().saturating_sub(1));
        let mut problems = Vec::new();
        let mut first = None;
        for file in &start.files {
            match app.open_doc(file) {
                Ok(index) => {
                    first.get_or_insert(index);
                }
                Err(err) => problems.push(format!("{}: {err:#}", file.display())),
            }
        }
        if app.docs.is_empty() {
            let key = app.take_key();
            app.docs.push(Doc::untitled(key, app.forced, &app.look));
        }
        if let Some(index) = first {
            app.active = index;
        }
        if !problems.is_empty() {
            let more = problems.join("; ");
            app.notice = Some(match app.notice.take() {
                Some(earlier) => format!("{earlier}; {more}"),
                None => more,
            });
        }

        let from_files = start
            .files
            .first()
            .and_then(|f| std::path::absolute(f).ok())
            .and_then(|f| f.parent().map(Path::to_owned));
        let start_folder = start.folder.and_then(|f| std::path::absolute(f).ok());
        let restored_folder = session.folder.filter(|d| d.is_dir());
        let restoring_same = start_folder.is_none() && restored_folder.is_some();
        let folder = start_folder
            .clone()
            .or(restored_folder)
            .or(from_files)
            .or_else(|| start.files.is_empty().then(working_folder).flatten());

        let mut focus = Some(app.focus_editor());
        let mut reveal = Some(app.reveal_tab());
        let query_sys = cfg!(not(test))
            && app.chosen_theme.is_none()
            && omaspec_theme::current_dir().is_none_or(|d| !d.is_dir());
        let shown = open.then(move |id| {
            let scale = window::scale_factor(id).map(move |f| Message::ScaleFactor(id, f));
            let sys = if query_sys {
                iced_runtime::system::theme().map(Message::SystemTheme)
            } else {
                Task::none()
            };
            Task::batch([
                scale,
                sys,
                focus.take().unwrap_or_else(Task::none),
                reveal.take().unwrap_or_else(Task::none),
            ])
        });
        let scan = app.set_folder(folder);
        if restoring_same && !session.open_dirs.is_empty() {
            app.open_dirs = session.open_dirs.into_iter().collect();
            app.fill_tree();
        }
        // A session may still name the help folder; leaving it then closes it.
        if let Some(dir) = app.folder.clone().filter(|dir| help::is_help_dir(dir)) {
            app.help = Some(Help { dir, back: None });
        }
        if start_folder.is_some() {
            app.write_session();
        }
        (app, Task::batch([shown, scan]))
    }

    fn take_key(&mut self) -> u64 {
        self.next_key += 1;
        self.next_key - 1
    }

    fn doc(&self) -> &Doc {
        &self.docs[self.active]
    }

    fn doc_mut(&mut self) -> &mut Doc {
        &mut self.docs[self.active]
    }

    fn find(&mut self, key: u64) -> Option<&mut Doc> {
        self.docs.iter_mut().find(|d| d.key == key)
    }

    /// What this window's keys are busy with. The picker and the prompt
    /// each belong to one window; the other keeps its editing keys.
    fn mode(&self, window: window::Id) -> Mode {
        if self.gallery.is_some() && window == self.main {
            Mode::Gallery
        } else if self.settings_open && window == self.main {
            Mode::Settings
        } else if self.menu.as_ref().is_some_and(|m| m.on == window) {
            Mode::Menu
        } else if self.picker.is_some() && self.picker_on == Some(window) {
            Mode::Picker
        } else if self.prompt.is_some() && window == self.main {
            Mode::Prompt
        } else if self.presenting.is_some() {
            Mode::Presenting
        } else if self.doc().paper.playing()
            && (self.focus == Pane::Diagram || Some(window) == self.detached)
        {
            Mode::Playing
        } else {
            Mode::Editing
        }
    }

    /// A tap on Alt alone, down and up with no other key, mouse press, or
    /// focus loss between, shows or hides the menu bar on Linux; on Windows
    /// (where the menu bar stays visible by default) it reveals a hidden bar
    /// but never hides a visible one. Alt with a key (Alt+F fits) or Alt+drag
    /// on the diagram does not trigger it.
    fn alt_tap(&mut self, event: &iced::keyboard::Event) {
        use iced::keyboard::Event;
        match event {
            Event::KeyPressed {
                key: Key::Named(Named::Alt),
                modifiers,
                repeat,
                ..
            } => {
                if !repeat {
                    self.alt_armed = (*modifiers - Modifiers::ALT).is_empty();
                }
            }
            Event::KeyPressed { .. } => self.alt_armed = false,
            Event::KeyReleased {
                key: Key::Named(Named::Alt),
                ..
            } if std::mem::take(&mut self.alt_armed) && (!cfg!(windows) || !self.bar_shown) => {
                self.toggle_menu_bar();
            }
            _ => {}
        }
    }

    fn title(&self, window: window::Id) -> String {
        let doc = self.doc();
        let dot = if doc.modified { " ●" } else { "" };
        if Some(window) == self.detached {
            format!("Omaspec · {} · diagram", doc.name())
        } else {
            format!("Omaspec · {}{dot}", doc.name())
        }
    }

    fn theme(&self, _window: window::Id) -> Theme {
        self.theme.clone()
    }

    /// The scale factor of the window the diagram is in.
    fn paper_scale(&self) -> f32 {
        if self.detached.is_some() {
            self.detached_scale
        } else {
            self.main_scale
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let theme_dir = omaspec_theme::current_dir().filter(|d| d.is_dir());
        let sys_theme = if theme_dir.is_none() {
            iced_runtime::system::theme_changes().map(Message::SystemTheme)
        } else {
            Subscription::none()
        };
        let mut files: Vec<PathBuf> = self.docs.iter().filter_map(|d| d.path.clone()).collect();
        // A look the project pins is read again when its file changes.
        files.extend(
            self.docs
                .iter()
                .filter_map(|d| self.project_of(d))
                .map(|root| root.join(omaspec_core::project::FILE)),
        );
        // The traces followed, beside the diagrams.
        files.extend(self.followed_files());
        files.sort();
        files.dedup();
        let doc = self.doc();
        Subscription::batch([
            sys_theme,
            worker::service(worker::Watched {
                theme_dir,
                font_dir: ui::fontconfig_dir(),
                inbox_dir: self.inbox_dir.clone(),
            })
            .map(Message::Worker),
            worker::watch(files).map(Message::Worker),
            worker::watch_projects(Arc::clone(&self.watched)).map(Message::Worker),
            doc.editor
                .subscription()
                .with(doc.key)
                .map(|(key, event)| Message::Editor(key, event)),
            iced::event::listen_with(|event, _, window| match event {
                iced::Event::Keyboard(event) => Some(Message::Key(window, event)),
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(_)) => {
                    Some(Message::PointerPressed(window))
                }
                _ => None,
            }),
            window::events().filter_map(|(id, event)| match event {
                window::Event::Rescaled(factor) => Some(Message::ScaleFactor(id, factor)),
                window::Event::Resized(size) => Some(Message::WindowSized(id, size)),
                window::Event::Moved(pos) => Some(Message::WindowMoved(id, pos)),
                window::Event::CloseRequested => Some(Message::CloseRequested(id)),
                window::Event::Focused => Some(Message::Focused(id)),
                window::Event::Unfocused => Some(Message::Unfocused(id)),
                window::Event::FileDropped(path) => Some(Message::Open(path)),
                _ => None,
            }),
            if self.animating(crate::clock::now()) {
                window::frames().map(|_| Message::Frame)
            } else {
                Subscription::none()
            },
        ])
    }

    /// [`Self::update`], noted for `OMASPEC_FRAMES` when it takes long.
    fn update_timed(&mut self, message: Message) -> Task<Message> {
        if !paper::frames::on() {
            return self.update(message);
        }
        let what = paper::frames::short(&message);
        let start = Instant::now();
        let task = self.update(message);
        paper::frames::took(|| format!("update of {what}"), start.elapsed());
        task
    }

    /// [`Self::view`], noted for `OMASPEC_FRAMES` when it takes long.
    fn view_timed(&self, window: iced::window::Id) -> iced::Element<'_, Message> {
        let start = Instant::now();
        let view = self.view(window);
        paper::frames::took(|| "the view".to_owned(), start.elapsed());
        view
    }
}

/// Drops the keyboard focus, so typing does not change the source while
/// another area is the one in front.
fn blur() -> Task<Message> {
    iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::unfocus())
}

/// The project tree left of the source, the diagram on the right, or
/// below the source when `stacked`. Without the diagram (in its own
/// window) the other areas take the whole width. Without the sidebar,
/// source and diagram share it.
fn layout(sidebar: bool, diagram: bool, stacked: bool) -> pane_grid::State<Pane> {
    use pane_grid::Configuration;
    let source = Configuration::Pane(Pane::Source);
    let left = if sidebar {
        Configuration::Split {
            axis: pane_grid::Axis::Vertical,
            ratio: if diagram {
                SIDEBAR_SHARE
            } else {
                SIDEBAR_SHARE / 2.0
            },
            a: Box::new(Configuration::Pane(Pane::Files)),
            b: Box::new(source),
        }
    } else {
        source
    };
    if !diagram {
        return pane_grid::State::with_configuration(left);
    }
    pane_grid::State::with_configuration(Configuration::Split {
        axis: if stacked {
            pane_grid::Axis::Horizontal
        } else {
            pane_grid::Axis::Vertical
        },
        ratio: 0.5,
        a: Box::new(left),
        b: Box::new(Configuration::Pane(Pane::Diagram)),
    })
}

/// Whether a window of `size` is one for the diagram below the source: a
/// window taller than wide, as a tiling compositor often gives.
fn stacked(size: Size) -> bool {
    size.height > size.width
}

/// The working directory as the folder, unless it is the home folder or
/// the root (a start from a menu), which hold far more than diagrams.
fn working_folder() -> Option<PathBuf> {
    let dir = std::env::current_dir().ok()?;
    let home = crate::files::user_home();
    (dir.parent().is_some() && Some(&dir) != home.as_ref()).then_some(dir)
}

/// `dir/stem.extension`, or with `-2`, `-3` … when a file or a tab has
/// that name.
fn free_name(dir: &Path, stem: &str, extension: &str, taken: &[&Path]) -> PathBuf {
    (1..)
        .map(|n| {
            let name = match n {
                1 => format!("{stem}.{extension}"),
                n => format!("{stem}-{n}.{extension}"),
            };
            dir.join(name)
        })
        .find(|path| !path.exists() && !taken.contains(&path.as_path()))
        .expect("some number is free")
}

/// `path` with the home folder as `~`.
fn home_relative(path: &Path) -> String {
    let home = crate::files::user_home();
    match home.and_then(|h| path.strip_prefix(h).ok().map(Path::to_owned)) {
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => path.display().to_string(),
    }
}

pub(crate) fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        word.to_owned()
    } else {
        format!("{word}s")
    }
}

#[cfg(test)]
mod legible_tests;
#[cfg(test)]
mod tests;
