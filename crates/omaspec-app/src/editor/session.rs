//! The session: open tabs with their unsaved text, the folder, the active
//! tab. Kept in `$XDG_STATE_HOME/omaspec/session.json` (readable by the
//! user only, it may hold unsaved diagrams), so closing the window loses
//! nothing and the next start picks up where this one stopped.
//!
//! One window owns the session at a time; a second one works without.

use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use iced::Task;
use omaspec_core::Language;
use serde::{Deserialize, Serialize};

use super::doc::Doc;
use super::{App, Message, SESSION_PAUSE};
use crate::worker::Alarm;

const FILE: &str = "session.json";
const LOCK: &str = "session.lock";
const INBOX: &str = "inbox";
/// A session file larger than this is not read.
const MAX_SIZE: u64 = 64 << 20;
/// A single-instance handoff file is small: a few paths at most.
const MAX_HANDOFF: u64 = 1 << 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    #[serde(default)]
    pub folder: Option<PathBuf>,
    #[serde(default)]
    pub active: usize,
    #[serde(default = "shown")]
    pub sidebar: bool,
    /// The diagram takes the active Omarchy colors when drawn: on unless
    /// switched off. Saved under a name of its own since it is on by
    /// default, so the `follow_theme: false` every earlier session saved
    /// does not keep it off.
    #[serde(default = "shown", rename = "theme_colors")]
    pub follow_theme: bool,
    /// The file picker has been used once.
    #[serde(default)]
    pub picked: bool,
    /// The menu bar is shown (docs/adr/0025); hidden by default on Omarchy
    /// (a tap on Alt or the View menu shows it), shown by default on Windows.
    /// Saved under a name of its own on Windows so earlier sessions where
    /// `menu_bar: false` or an Alt+Tab-triggered `win_menu_bar: false` was
    /// recorded still start with the menu bar visible.
    #[cfg_attr(not(windows), serde(default))]
    #[cfg_attr(windows, serde(default = "shown", rename = "windows_menu_bar"))]
    pub menu_bar: bool,
    /// The toolbar over the diagram is shown, with the menu bar.
    #[serde(default = "shown")]
    pub toolbar: bool,
    /// The caret glides and the list of what could be written arrives.
    #[serde(default = "shown")]
    pub motion: bool,
    /// Long lines wrap to the text editor's pane width.
    #[serde(default)]
    pub word_wrap: bool,
    /// The headings of a long diagram stay in sight at the pane's edge as
    /// it scrolls past them (REQ-073).
    #[serde(default = "shown")]
    pub bands: bool,
    /// JSON and YAML diagrams drawn nested, not as a tree.
    #[serde(default)]
    pub nested: bool,
    /// State machines drawn as their tables of states and events.
    #[serde(default)]
    pub table: bool,
    /// State machines drawn as their life cycles on a ring.
    #[serde(default)]
    pub orbit: bool,
    /// The outline stands beside the source.
    #[serde(default)]
    pub outline: bool,
    /// A bundled theme chosen in Settings when no Omarchy theme is active;
    /// `None` follows Omarchy or the desktop's light/dark preference.
    #[serde(default)]
    pub theme: Option<String>,
    /// Expanded subfolders in the sidebar tree, relative to `folder`.
    #[serde(default)]
    pub open_dirs: Vec<PathBuf>,
    /// Optional default export folder applied to all files; `None` defaults to
    /// each diagram file's own folder.
    #[serde(default)]
    pub export_dir: Option<PathBuf>,
    /// Saved logical size, position and maximized state of the main window.
    #[serde(default)]
    pub main_window: Option<WindowBounds>,
    /// Saved logical size, position and maximized state of the detached diagram window.
    #[serde(default)]
    pub detached_window: Option<WindowBounds>,
    #[serde(default)]
    pub docs: Vec<SavedDoc>,
    /// The files opened last, the newest first.
    #[serde(default)]
    pub recent: Vec<PathBuf>,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            folder: None,
            active: 0,
            sidebar: true,
            follow_theme: true,
            picked: false,
            menu_bar: cfg!(windows),
            toolbar: true,
            motion: true,
            word_wrap: false,
            bands: true,
            nested: false,
            table: false,
            orbit: false,
            outline: false,
            theme: None,
            open_dirs: Vec::new(),
            export_dir: None,
            main_window: None,
            detached_window: None,
            docs: Vec::new(),
            recent: Vec::new(),
        }
    }
}

fn shown() -> bool {
    true
}

/// Logical geometry of a window persisted across restarts.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowBounds {
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub x: Option<f32>,
    #[serde(default)]
    pub y: Option<f32>,
    #[serde(default)]
    pub maximized: bool,
}

impl WindowBounds {
    pub const MIN_WIDTH: f32 = 400.0;
    pub const MIN_HEIGHT: f32 = 280.0;
    const MAX_EXTENT: f32 = 16_000.0;

    /// Returns `None` if the size is invalid or implausible, and strips
    /// out-of-range coordinates (such as Windows' minimized `-32000` sentinel).
    pub fn sanitized(self) -> Option<Self> {
        if !self.width.is_finite()
            || !self.height.is_finite()
            || self.width < Self::MIN_WIDTH
            || self.height < Self::MIN_HEIGHT
            || self.width > Self::MAX_EXTENT
            || self.height > Self::MAX_EXTENT
        {
            return None;
        }
        let pos_ok = |v: f32| v.is_finite() && v.abs() < Self::MAX_EXTENT;
        let (x, y) = match (self.x, self.y) {
            (Some(x), Some(y)) if pos_ok(x) && pos_ok(y) => (Some(x), Some(y)),
            _ => (None, None),
        };
        Some(Self {
            width: self.width,
            height: self.height,
            x,
            y,
            maximized: self.maximized,
        })
    }

    pub fn size(self) -> iced::Size {
        iced::Size::new(self.width, self.height)
    }

    pub fn position(self) -> iced::window::Position {
        match (self.x, self.y) {
            (Some(x), Some(y)) => iced::window::Position::Specific(iced::Point::new(x, y)),
            _ => iced::window::Position::Default,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedDoc {
    /// The file; `None` for a tab never saved.
    pub path: Option<PathBuf>,
    /// The text, when it differs from the file (or there is none).
    pub text: Option<String>,
    /// The language set by hand (`plantuml`, `mermaid`).
    #[serde(default)]
    pub language: Option<String>,
    /// The caret, zero-based.
    #[serde(default)]
    pub line: usize,
    #[serde(default)]
    pub column: usize,
}

/// Where the session lives, held by this window.
pub struct Store {
    dir: PathBuf,
    /// Locked while this window runs; closing the file unlocks it.
    _lock: File,
}

impl Store {
    /// The user's session store, or `None` if another window holds it.
    pub fn open() -> Result<Option<Self>> {
        let dir = state_dir().context("cannot locate the state directory (HOME is not set)")?;
        Self::at(&dir)
    }

    /// The store in `dir`, or `None` if another window holds it.
    pub fn at(dir: &Path) -> Result<Option<Self>> {
        fs::create_dir_all(dir).with_context(|| dir.display().to_string())?;
        // Only the user may look inside, even while a new file is written.
        crate::files::only_owner(dir, 0o700).with_context(|| dir.display().to_string())?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(LOCK))
            .with_context(|| dir.join(LOCK).display().to_string())?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(Self {
                dir: dir.to_owned(),
                _lock: lock,
            })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(err)) => {
                Err(err).with_context(|| format!("locking {}", dir.join(LOCK).display()))
            }
        }
    }

    /// The saved session; `None` if there is none or it cannot be read.
    pub fn load(&self) -> Option<Session> {
        let path = self.dir.join(FILE);
        if fs::metadata(&path).ok()?.len() > MAX_SIZE {
            return None;
        }
        serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
    }

    pub fn save(&self, session: &Session) -> Result<()> {
        let path = self.dir.join(FILE);
        let json = serde_json::to_string_pretty(session)?;
        crate::files::write_atomic(&path, json.as_bytes())?;
        crate::files::only_owner(&path, 0o600).with_context(|| path.display().to_string())
    }

    /// Creates and returns the single-instance handoff directory (`inbox/`),
    /// removing any stale files left behind from earlier crashed launches.
    pub fn ensure_inbox(&self) -> Option<PathBuf> {
        let dir = self.dir.join(INBOX);
        fs::create_dir_all(&dir).ok()?;
        let _ = crate::files::only_owner(&dir, 0o700);
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("json") {
                    let _ = fs::remove_file(path);
                }
            }
        }
        Some(dir)
    }

    /// Drains all pending single-instance open requests from `inbox/`.
    pub fn take_inbox(&self) -> Vec<Handoff> {
        let dir = self.dir.join(INBOX);
        let Ok(entries) = fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
            .collect();
        paths.sort();
        let mut out = Vec::new();
        for path in paths {
            let ok_size = fs::metadata(&path)
                .map(|m| m.len() <= MAX_HANDOFF)
                .unwrap_or(false);
            let parsed = if ok_size {
                fs::read_to_string(&path)
                    .ok()
                    .and_then(|s| serde_json::from_str::<Handoff>(&s).ok())
            } else {
                None
            };
            let _ = fs::remove_file(&path);
            if let Some(handoff) = parsed {
                out.push(handoff);
            }
        }
        out
    }
}

/// Files or a folder forwarded from a second `omaspec` launch to the running
/// primary window via the private state directory's `inbox/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handoff {
    #[serde(default)]
    pub files: Vec<PathBuf>,
    #[serde(default)]
    pub folder: Option<PathBuf>,
}

/// Forwards `files` and `folder` to an already-running primary Omaspec window.
/// Returns `true` once the primary window has consumed the request.
pub fn send_to_running(files: &[PathBuf], folder: Option<&Path>) -> bool {
    let Some(dir) = state_dir() else {
        return false;
    };
    send_in(&dir, files, folder, std::time::Duration::from_millis(600))
}

pub(crate) fn send_in(
    state_dir: &Path,
    files: &[PathBuf],
    folder: Option<&Path>,
    timeout: std::time::Duration,
) -> bool {
    let inbox = state_dir.join(INBOX);
    if !inbox.is_dir() {
        return false;
    }
    let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_owned());
    let handoff = Handoff {
        files: files.iter().map(|p| abs(p)).collect(),
        folder: folder.map(abs),
    };
    let Ok(json) = serde_json::to_vec(&handoff) else {
        return false;
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let path = inbox.join(format!("open-{}-{stamp}.json", std::process::id()));
    if crate::files::write_atomic(&path, &json).is_err() {
        return false;
    }
    let _ = crate::files::only_owner(&path, 0o600);
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        if !path.exists() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let _ = fs::remove_file(&path);
    false
}

/// `$XDG_STATE_HOME/omaspec` (`%LOCALAPPDATA%\omaspec` on Windows), by default `~/.local/state/omaspec`.
fn state_dir() -> Option<PathBuf> {
    Some(crate::files::user_state_dir()?.join("omaspec"))
}

impl App {
    /// A tab from the session. A file that exists and cannot be read
    /// still comes back from its unsaved text, and the error is shown.
    /// `None` when the file is gone and the tab held nothing unsaved, or
    /// when the file cannot be read and no text was stored.
    pub(super) fn restore(&mut self, saved: &SavedDoc) -> Option<Doc> {
        let forced = saved
            .language
            .as_deref()
            .and_then(Language::from_id)
            .or(self.forced);
        let key = self.take_key();
        let mut doc = match (&saved.path, &saved.text) {
            (Some(path), text) if path.exists() || text.is_some() => {
                match Doc::open(key, path, forced, &self.look) {
                    Ok(doc) => doc,
                    Err(err) if text.is_some() => {
                        self.notice = Some(format!("cannot read {}: {err:#}", path.display()));
                        let mut doc = Doc::unsaved_as(key, path.clone(), "", &self.look);
                        if forced.is_some() {
                            doc.set_forced(forced);
                        }
                        doc
                    }
                    Err(_) => return None,
                }
            }
            (None, Some(_)) => Doc::untitled(key, forced, &self.look),
            _ => return None,
        };
        if let Some(text) = &saved.text {
            doc.restore_text(text);
        }
        doc.place_caret(saved.line, saved.column);
        Some(doc)
    }

    /// Ends the program. The session keeps unsaved changes; without one
    /// (another window has it) they are dropped only on the second ask.
    pub(super) fn quit(&mut self) -> Task<Message> {
        if self.store.is_some() {
            match self.save_session() {
                Ok(()) => return iced::exit(),
                Err(err) => self.notice = Some(format!("session not saved: {err:#}")),
            }
        }
        let unsaved: Vec<String> = self
            .docs
            .iter()
            .filter(|d| d.modified)
            .map(Doc::name)
            .collect();
        if unsaved.is_empty() || self.leaving {
            return iced::exit();
        }
        self.leaving = true;
        self.notice = Some(format!(
            "unsaved changes in {}: Ctrl+S saves, closing again discards them",
            unsaved.join(", ")
        ));
        Task::none()
    }

    /// The session as it stands.
    pub(super) fn session(&self) -> Session {
        Session {
            // Help Omaspec is a visit; the project stays the folder.
            folder: match &self.help {
                Some(help) => help.back.clone(),
                None => self.folder.clone(),
            },
            active: self.active,
            sidebar: self.sidebar_open(),
            follow_theme: self.follow_theme,
            picked: self.picked,
            menu_bar: self.bar_shown,
            toolbar: self.toolbar,
            motion: self.look.motion,
            word_wrap: self.look.word_wrap,
            bands: self.look.bands,
            nested: self.look.views.nested,
            table: self.look.views.table,
            orbit: self.look.views.orbit,
            outline: self.outline_shown,
            theme: self.chosen_theme.clone(),
            open_dirs: {
                let mut dirs: Vec<PathBuf> = self.open_dirs.iter().cloned().collect();
                dirs.sort();
                dirs
            },
            export_dir: self.export_dir.clone(),
            main_window: self.main_bounds.and_then(WindowBounds::sanitized),
            detached_window: self.detached_bounds.and_then(WindowBounds::sanitized),
            recent: self.recent_files.clone(),
            docs: self
                .docs
                .iter()
                .map(|doc| {
                    let caret = doc.editor.cursor();
                    SavedDoc {
                        path: doc.path.clone(),
                        text: doc.unsaved_text(),
                        language: doc.forced.map(|l| l.id().to_owned()),
                        line: caret.row as usize,
                        column: caret.col as usize,
                    }
                })
                .collect(),
        }
    }

    pub(super) fn save_session(&self) -> anyhow::Result<()> {
        match &self.store {
            Some(store) => store.save(&self.session()),
            None => Ok(()),
        }
    }

    /// Writes the session after a pause.
    pub(super) fn keep_session(&self) {
        if self.store.is_some() {
            self.after(Alarm::Session, SESSION_PAUSE);
        }
    }

    pub(super) fn write_session(&mut self) {
        if let Err(err) = self.save_session() {
            self.notice = Some(format!("session not saved: {err:#}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("omaspec-session-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn one_window_holds_the_session() {
        let dir = temp_dir("lock");
        let first = Store::at(&dir).unwrap().expect("free");
        assert!(Store::at(&dir).unwrap().is_none());
        drop(first);
        assert!(Store::at(&dir).unwrap().is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saves_and_loads_privately() {
        let dir = temp_dir("save");
        let store = Store::at(&dir).unwrap().unwrap();
        assert_eq!(store.load(), None);
        let session = Session {
            folder: Some("/work".into()),
            active: 1,
            sidebar: false,
            follow_theme: true,
            picked: true,
            menu_bar: true,
            toolbar: false,
            motion: false,
            word_wrap: true,
            bands: false,
            nested: false,
            table: false,
            orbit: false,
            outline: false,
            theme: Some("catppuccin-mocha".into()),
            open_dirs: vec!["sub".into()],
            export_dir: Some("/exports".into()),
            main_window: Some(WindowBounds {
                width: 1280.0,
                height: 820.0,
                x: Some(100.0),
                y: Some(80.0),
                maximized: false,
            }),
            detached_window: Some(WindowBounds {
                width: 960.0,
                height: 700.0,
                x: Some(1920.0),
                y: Some(40.0),
                maximized: true,
            }),
            docs: vec![SavedDoc {
                path: None,
                text: Some("@startuml\n@enduml\n".into()),
                language: Some("plantuml".into()),
                line: 1,
                column: 0,
            }],
            recent: vec!["/work/door.puml".into()],
        };
        store.save(&session).unwrap();
        assert_eq!(store.load(), Some(session));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join(FILE)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        // A broken file counts as no session; missing fields take defaults.
        fs::write(dir.join(FILE), "{ not json").unwrap();
        assert_eq!(store.load(), None);
        fs::write(dir.join(FILE), "{}").unwrap();
        let loaded = store.load().unwrap();
        assert!(loaded.sidebar);
        assert!(loaded.follow_theme);
        assert!(!loaded.word_wrap);
        // Sessions saved before the Omarchy colors were the default.
        fs::write(dir.join(FILE), r#"{"follow_theme": false}"#).unwrap();
        assert!(store.load().unwrap().follow_theme);
        fs::write(dir.join(FILE), r#"{"theme_colors": false}"#).unwrap();
        assert!(!store.load().unwrap().follow_theme);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn window_bounds_rejects_minimized_or_tiny_geometry() {
        let ok = WindowBounds {
            width: 1200.0,
            height: 800.0,
            x: Some(120.0),
            y: Some(60.0),
            maximized: false,
        };
        assert_eq!(ok.sanitized(), Some(ok));

        // Windows minimized sentinel (-32000, -32000) keeps size but drops bogus position.
        let minimized = WindowBounds {
            width: 1200.0,
            height: 800.0,
            x: Some(-32000.0),
            y: Some(-32000.0),
            maximized: false,
        };
        assert_eq!(
            minimized.sanitized(),
            Some(WindowBounds {
                width: 1200.0,
                height: 800.0,
                x: None,
                y: None,
                maximized: false,
            })
        );

        // Implausibly small or NaN sizes are dropped.
        assert!(
            WindowBounds {
                width: 100.0,
                height: 80.0,
                x: None,
                y: None,
                maximized: false,
            }
            .sanitized()
            .is_none()
        );
        assert!(
            WindowBounds {
                width: f32::NAN,
                height: 800.0,
                x: None,
                y: None,
                maximized: false,
            }
            .sanitized()
            .is_none()
        );
    }

    #[test]
    fn single_instance_inbox_hands_off_files_and_folders() {
        let dir = temp_dir("inbox");
        let store = Store::at(&dir).unwrap().expect("primary holds lock");
        let inbox = store.ensure_inbox().expect("inbox created");
        assert!(inbox.is_dir());

        let dir_clone = dir.clone();
        let file = dir.join("diagram.puml");
        let file_clone = file.clone();
        let sender = std::thread::spawn(move || {
            send_in(
                &dir_clone,
                &[file_clone],
                None,
                std::time::Duration::from_secs(2),
            )
        });

        let mut got = Vec::new();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while got.is_empty() && std::time::Instant::now() < deadline {
            got = store.take_inbox();
            if got.is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        assert!(sender.join().unwrap(), "sender should observe consumption");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].files, vec![file]);
        assert_eq!(got[0].folder, None);
        let _ = fs::remove_dir_all(&dir);
    }
}
