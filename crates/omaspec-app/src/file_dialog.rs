//! The desktop's own dialogs to save and to open, as other programs show
//! them: on Linux the FileChooser of xdg-desktop-portal, which Omarchy's
//! GTK portal answers. Saving asks where, under which name, and the
//! choices given (an export's colors), and confirms before it replaces a
//! file; opening asks for a file of the kinds given, or for a folder.
//!
//! Where no portal answers (another desktop, a system without one), the
//! answer is [`Answer::Unavailable`] and the editor asks in its bottom line.

use std::path::PathBuf;

/// What the dialog asks.
#[derive(Debug, Clone)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct Asked {
    pub title: String,
    /// The button that saves (`Export`).
    pub accept: String,
    /// The folder it opens in, and the name it suggests.
    pub folder: PathBuf,
    pub name: String,
    /// The kind of file: its label, MIME type (or none) and pattern
    /// (`*.svg`), or patterns with spaces between them.
    pub kind: (String, String, String),
    pub choices: Vec<Choice>,
}

/// What the dialog to open asks.
#[derive(Debug, Clone)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct Opening {
    pub title: String,
    /// The button that opens (`Open`).
    pub accept: String,
    /// The folder it opens in.
    pub folder: PathBuf,
    /// The kinds of file offered, each its label and patterns (`*.puml`);
    /// none when a folder is asked for.
    pub kinds: Vec<(String, Vec<String>)>,
    /// A folder is asked for, not a file.
    pub directory: bool,
}

/// A choice beside the file's name: an id, a label, the options as keys
/// and labels, and the key chosen at first.
#[derive(Debug, Clone)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub options: Vec<(String, String)>,
    pub initial: String,
}

/// What the dialog answered.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// The file to write, and the key of each choice made.
    Chosen {
        path: PathBuf,
        choices: Vec<(String, String)>,
    },
    Cancelled,
    /// No dialog could be shown, and why.
    Unavailable(String),
}

impl Answer {
    /// The key chosen for the choice `id`.
    pub fn choice(&self, id: &str) -> Option<&str> {
        match self {
            Answer::Chosen { choices, .. } => choices
                .iter()
                .find(|(chosen, _)| chosen == id)
                .map(|(_, key)| key.as_str()),
            _ => None,
        }
    }

    /// Records `(id, key)` when the dialog returned a path without that choice
    /// (for native dialogs that do not carry custom choice widgets).
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub fn with_default_choice(self, id: &str, key: String) -> Self {
        match self {
            Answer::Chosen { path, mut choices } => {
                if !choices.iter().any(|(chosen, _)| chosen == id) {
                    choices.push((id.into(), key));
                }
                Answer::Chosen { path, choices }
            }
            other => other,
        }
    }
}

/// Whether the desktop's save dialog shows extra choices (export colors,
/// container to fold) beside the file name.
pub const fn supports_choices() -> bool {
    cfg!(target_os = "linux")
}

/// Opens the dialog and waits for its answer.
#[cfg(target_os = "linux")]
pub async fn save(asked: Asked) -> Answer {
    use ashpd::desktop::ResponseError;
    use ashpd::desktop::file_chooser::{FileFilter, SelectedFiles};

    let (label, mime, pattern) = &asked.kind;
    let mut filter = pattern
        .split_whitespace()
        .fold(FileFilter::new(label), |filter, one| filter.glob(one));
    if !mime.is_empty() {
        filter = filter.mimetype(mime);
    }
    let choices = asked.choices.iter().map(|choice| {
        choice.options.iter().fold(
            ashpd::desktop::file_chooser::Choice::new(&choice.id, &choice.label, &choice.initial),
            |made, (key, label)| made.insert(key, label),
        )
    });
    let request = SelectedFiles::save_file()
        .title(asked.title.as_str())
        .accept_label(asked.accept.as_str())
        .modal(true)
        .current_name(asked.name.as_str())
        .filter(filter.clone())
        .current_filter(filter)
        .choices(choices);
    // A folder that is gone opens where the portal likes.
    let request = match request.current_folder::<&std::path::Path>(Some(asked.folder.as_path())) {
        Ok(request) => request,
        Err(why) => return Answer::Unavailable(why.to_string()),
    };
    let response = match request.send().await {
        Ok(sent) => sent.response(),
        Err(why) => return Answer::Unavailable(why.to_string()),
    };
    match response {
        Ok(files) => {
            let Some(path) = files.uris().first().and_then(|uri| file_path(uri.as_str())) else {
                return Answer::Unavailable("the dialog named no local file".into());
            };
            Answer::Chosen {
                path,
                choices: files.choices().to_vec(),
            }
        }
        Err(ashpd::Error::Response(ResponseError::Cancelled)) => Answer::Cancelled,
        Err(why) => Answer::Unavailable(why.to_string()),
    }
}

/// Opens the native Windows 10/11 save dialog (Win32 COM `IFileSaveDialog`,
/// no subprocesses or PowerShell) and waits for its answer.
#[cfg(windows)]
pub async fn save(asked: Asked) -> Answer {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title(&asked.title)
        .set_file_name(&asked.name);
    if let Some(dir) = windows_dialog_dir(&asked.folder) {
        dialog = dialog.set_directory(&dir);
    }
    let (label, _, pattern) = &asked.kind;
    let exts = glob_extensions(pattern);
    if !exts.is_empty() {
        dialog = dialog.add_filter(label, &exts);
    }
    match dialog.save_file().await {
        Some(handle) => Answer::Chosen {
            path: handle.path().to_path_buf(),
            choices: Vec::new(),
        },
        None => Answer::Cancelled,
    }
}

/// Opens the dialog and waits for its answer: here there is none.
#[cfg(not(any(target_os = "linux", windows)))]
pub async fn save(_asked: Asked) -> Answer {
    Answer::Unavailable("no save dialog on this system yet".into())
}

/// Opens the dialog to open a file or a folder and waits for its answer.
#[cfg(target_os = "linux")]
pub async fn open(asked: Opening) -> Answer {
    use ashpd::desktop::ResponseError;
    use ashpd::desktop::file_chooser::{FileFilter, SelectedFiles};

    let filters: Vec<FileFilter> = asked
        .kinds
        .iter()
        .map(|(label, patterns)| {
            patterns
                .iter()
                .fold(FileFilter::new(label), |filter, pattern| {
                    filter.glob(pattern)
                })
        })
        .collect();
    let request = SelectedFiles::open_file()
        .title(asked.title.as_str())
        .accept_label(asked.accept.as_str())
        .modal(true)
        .multiple(false)
        .directory(asked.directory)
        .current_filter(filters.first().cloned())
        .filters(filters);
    let request = match request.current_folder::<&std::path::Path>(Some(asked.folder.as_path())) {
        Ok(request) => request,
        Err(why) => return Answer::Unavailable(why.to_string()),
    };
    let response = match request.send().await {
        Ok(sent) => sent.response(),
        Err(why) => return Answer::Unavailable(why.to_string()),
    };
    match response {
        Ok(files) => match files.uris().first().and_then(|uri| file_path(uri.as_str())) {
            Some(path) => Answer::Chosen {
                path,
                choices: Vec::new(),
            },
            None => Answer::Unavailable("the dialog named no local file".into()),
        },
        Err(ashpd::Error::Response(ResponseError::Cancelled)) => Answer::Cancelled,
        Err(why) => Answer::Unavailable(why.to_string()),
    }
}

/// Opens the native Windows 10/11 open/folder dialog (Win32 COM
/// `IFileOpenDialog`, no subprocesses or PowerShell) and waits for its answer.
#[cfg(windows)]
pub async fn open(asked: Opening) -> Answer {
    let mut dialog = rfd::AsyncFileDialog::new().set_title(&asked.title);
    if let Some(dir) = windows_dialog_dir(&asked.folder) {
        dialog = dialog.set_directory(&dir);
    }
    if asked.directory {
        return match dialog.pick_folder().await {
            Some(handle) => Answer::Chosen {
                path: handle.path().to_path_buf(),
                choices: Vec::new(),
            },
            None => Answer::Cancelled,
        };
    }
    for (label, patterns) in &asked.kinds {
        let joined = patterns.join(" ");
        let exts = glob_extensions(&joined);
        if !exts.is_empty() {
            dialog = dialog.add_filter(label, &exts);
        }
    }
    match dialog.pick_file().await {
        Some(handle) => Answer::Chosen {
            path: handle.path().to_path_buf(),
            choices: Vec::new(),
        },
        None => Answer::Cancelled,
    }
}

/// Opens the dialog to open and waits for its answer: here there is none.
#[cfg(not(any(target_os = "linux", windows)))]
pub async fn open(_asked: Opening) -> Answer {
    Answer::Unavailable("no open dialog on this system yet".into())
}

/// Normalizes `dir` for Win32 `SHCreateItemFromParsingName` (used by
/// `rfd::AsyncFileDialog::set_directory`), which silently ignores relative
/// paths, forward slashes, or verbatim `\\?\UNC\` prefixes.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_dialog_dir(dir: &std::path::Path) -> Option<PathBuf> {
    if dir.as_os_str().is_empty() || !dir.is_dir() {
        return None;
    }
    let abs = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    let Some(raw) = abs.to_str() else {
        return Some(abs);
    };
    Some(PathBuf::from(normalize_win32_dir(raw)))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn normalize_win32_dir(raw: &str) -> String {
    let replaced = raw.replace('/', "\\");
    if let Some(unc) = replaced
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| replaced.strip_prefix(r"\\?\unc\"))
    {
        format!(r"\\{unc}")
    } else if let Some(rest) = replaced.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        replaced
    }
}

/// Extracts bare file extensions from whitespace-separated glob patterns
/// (`"*.puml *.mmd"` -> `["puml", "mmd"]`) for native Windows file filters.
#[cfg_attr(not(windows), allow(dead_code))]
fn glob_extensions(pattern: &str) -> Vec<&str> {
    pattern
        .split_whitespace()
        .filter_map(|one| one.strip_prefix("*."))
        .filter(|ext| !ext.is_empty() && *ext != "*")
        .collect()
}

/// The local path of a `file://` URI, its `%XX` escapes undone; `None`
/// for any other URI.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn file_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // `file:///home/…`, or `file://localhost/home/…`.
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        let hex = |b: u8| char::from(b).to_digit(16);
        match (byte, bytes.get(at + 1).copied(), bytes.get(at + 2).copied()) {
            (b'%', Some(high), Some(low)) => {
                let (high, low) = (hex(high)?, hex(low)?);
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            _ => {
                out.push(byte);
                at += 1;
            }
        }
    }
    path_of(out)
}

#[cfg(unix)]
fn path_of(bytes: Vec<u8>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

#[cfg(not(unix))]
fn path_of(bytes: Vec<u8>) -> Option<PathBuf> {
    String::from_utf8(bytes).ok().map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_uri_is_its_path_with_its_escapes_undone() {
        assert_eq!(
            file_path("file:///home/me/Diagrams/door%20open.svg"),
            Some(PathBuf::from("/home/me/Diagrams/door open.svg"))
        );
        assert_eq!(
            file_path("file:///tmp/T%C3%BCr.png"),
            Some(PathBuf::from("/tmp/Tür.png"))
        );
        assert_eq!(
            file_path("file://localhost/tmp/a.svg"),
            Some(PathBuf::from("/tmp/a.svg"))
        );
        assert_eq!(file_path("https://example.com/a.svg"), None);
        assert_eq!(file_path("file://server/share/a.svg"), None);
        assert_eq!(file_path("file:///tmp/bad%zz.svg"), None);
    }

    #[test]
    fn an_answer_names_the_key_of_each_choice() {
        let answer = Answer::Chosen {
            path: PathBuf::from("/tmp/a.svg"),
            choices: vec![("look".into(), "dark".into())],
        };
        assert_eq!(answer.choice("look"), Some("dark"));
        assert_eq!(answer.choice("other"), None);
        assert_eq!(Answer::Cancelled.choice("look"), None);

        let fallback = Answer::Chosen {
            path: PathBuf::from("/tmp/a.svg"),
            choices: Vec::new(),
        }
        .with_default_choice("look", "light".into());
        assert_eq!(fallback.choice("look"), Some("light"));
        // An explicit portal choice is never overwritten by the default.
        let preserved = answer.with_default_choice("look", "light".into());
        assert_eq!(preserved.choice("look"), Some("dark"));
        assert_eq!(
            Answer::Cancelled.with_default_choice("look", "light".into()),
            Answer::Cancelled
        );
    }

    #[test]
    fn glob_extensions_extracts_bare_extensions_for_windows_filters() {
        assert_eq!(
            glob_extensions("*.puml *.plantuml *.mmd"),
            vec!["puml", "plantuml", "mmd"]
        );
        assert_eq!(glob_extensions("*.svg"), vec!["svg"]);
        assert!(glob_extensions("*.* *").is_empty());
    }

    #[test]
    fn normalize_win32_dir_strips_verbatim_prefixes_and_fixes_slashes() {
        assert_eq!(
            normalize_win32_dir(r"\\?\C:\Users\me/diagrams"),
            r"C:\Users\me\diagrams"
        );
        assert_eq!(
            normalize_win32_dir(r"\\?\UNC\server\share/docs"),
            r"\\server\share\docs"
        );
        assert_eq!(
            normalize_win32_dir("C:/Work/project/sub"),
            r"C:\Work\project\sub"
        );
    }
}
