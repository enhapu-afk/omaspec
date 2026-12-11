//! Reading diagram sources and writing files without leaving half-written ones.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// Sources larger than this are refused; no diagram is that big.
pub const MAX_SOURCE: u64 = 16 << 20;

/// A diagram source and where it came from.
pub struct Input {
    /// `None` for standard input.
    pub path: Option<PathBuf>,
    pub text: String,
}

impl Input {
    /// The name to show in messages.
    pub fn name(&self) -> String {
        match &self.path {
            Some(p) => p.display().to_string(),
            None => "<stdin>".into(),
        }
    }

    pub fn file_name(&self) -> Option<&str> {
        self.path.as_deref()?.file_name()?.to_str()
    }
}

/// The given files, or standard input for none or `-`.
pub fn read_inputs(files: &[PathBuf]) -> Result<Vec<Input>> {
    if files.is_empty() {
        return Ok(vec![read_input(None)?]);
    }
    files
        .iter()
        .map(|f| read_input((f.as_os_str() != "-").then_some(f.as_path())))
        .collect()
}

pub fn read_input(path: Option<&Path>) -> Result<Input> {
    let text = match path {
        Some(p) => {
            let size = fs::metadata(p)
                .with_context(|| p.display().to_string())?
                .len();
            anyhow::ensure!(size <= MAX_SOURCE, "{}: larger than 16 MB", p.display());
            fs::read_to_string(p).with_context(|| p.display().to_string())?
        }
        None => {
            let mut text = String::new();
            io::stdin()
                .take(MAX_SOURCE + 1)
                .read_to_string(&mut text)
                .context("reading standard input")?;
            anyhow::ensure!(
                text.len() as u64 <= MAX_SOURCE,
                "standard input larger than 16 MB"
            );
            text
        }
    };
    Ok(Input {
        path: path.map(Path::to_owned),
        text,
    })
}

/// Replaces `path` with `contents` atomically: a temporary file in the same
/// directory, flushed, then renamed over the original. Keeps the
/// original's permissions.
/// Lets only the owner at `path`: `mode` is the Unix permission to set,
/// such as `0o700` for a folder or `0o600` for a file. Windows has no mode
/// bits; a file in the user's own folders is theirs already.
#[cfg(unix)]
pub fn only_owner(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
pub fn only_owner(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

/// Whether `a` and `b` refer to the same file or folder.
///
/// On Windows, file-watcher events and user-entered paths can differ in
/// casing, slash direction, or a `\\?\` verbatim prefix; canonicalization
/// resolves links and 8.3 short names where the paths already exist.
pub fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    #[cfg(windows)]
    if let (Some(a_str), Some(b_str)) = (a.to_str(), b.to_str())
        && same_windows_path(a_str, b_str)
    {
        return true;
    }
    if let (Ok(a_abs), Ok(b_abs)) = (std::path::absolute(a), std::path::absolute(b)) {
        if a_abs == b_abs {
            return true;
        }
        #[cfg(windows)]
        if let (Some(a_str), Some(b_str)) = (a_abs.to_str(), b_abs.to_str())
            && same_windows_path(a_str, b_str)
        {
            return true;
        }
    }
    let (Ok(a_real), Ok(b_real)) = (a.canonicalize(), b.canonicalize()) else {
        return false;
    };
    #[cfg(windows)]
    {
        a_real == b_real
            || matches!(
                (a_real.to_str(), b_real.to_str()),
                (Some(a_str), Some(b_str)) if same_windows_path(a_str, b_str)
            )
    }
    #[cfg(not(windows))]
    {
        a_real == b_real
    }
}

/// Lexical Windows path equivalence ignoring `\\?\` / `\\?\UNC\` prefixes,
/// slash direction, trailing slashes, and case.
#[cfg_attr(not(windows), allow(dead_code))]
fn same_windows_path(a: &str, b: &str) -> bool {
    normalize_windows_path(a) == normalize_windows_path(b)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn normalize_windows_path(path: &str) -> String {
    let mut normalized = path.replace('/', "\\");
    if let Some(unc) = normalized
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| normalized.strip_prefix(r"\\?\unc\"))
    {
        normalized = format!(r"\\{unc}");
    } else if let Some(rest) = normalized.strip_prefix(r"\\?\") {
        normalized = rest.to_owned();
    }
    // Keep the trailing slash on drive roots (`C:\`) and root (`\`).
    while normalized.len() > 1 && normalized.ends_with('\\') {
        if normalized.len() == 3 && normalized.as_bytes()[1] == b':' {
            break;
        }
        normalized.pop();
    }
    normalized.to_lowercase()
}

pub fn ensure_not_same(input: Option<&Path>, output: &Path) -> Result<()> {
    let Some(input) = input else {
        return Ok(());
    };
    anyhow::ensure!(
        !same_path(input, output),
        "{} would overwrite {}",
        output.display(),
        input.display()
    );
    Ok(())
}

pub fn write_atomic(path: &Path, contents: &[u8]) -> Result<()> {
    static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .context("not a file path")?
        .to_string_lossy();
    let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dir.join(format!(".{name}.omaspec-{}-{seq}", std::process::id()));
    let mut file =
        fs::File::create_new(&tmp).with_context(|| format!("writing {}", path.display()))?;
    let result = (|| -> Result<()> {
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        if let Ok(meta) = fs::metadata(path) {
            fs::set_permissions(&tmp, meta.permissions())?;
        }
        rename_replacing(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.with_context(|| format!("writing {}", path.display()))
}

/// Renames `tmp` over `path`. On Windows, real-time antivirus / Defender or
/// Search indexing can briefly hold a handle right after a write, so retry a
/// few short intervals on transient access/sharing errors.
fn rename_replacing(tmp: &Path, path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        for delay_ms in [15u64, 30, 60, 120, 200, 300] {
            match fs::rename(tmp, path) {
                Ok(()) => return Ok(()),
                Err(err)
                    if err.kind() == io::ErrorKind::PermissionDenied
                        || matches!(err.raw_os_error(), Some(5 | 32)) =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                }
                Err(err) => return Err(err),
            }
        }
    }
    fs::rename(tmp, path)
}

/// Prevents a background child process (such as `git`) from flashing a
/// console window on Windows 11 (`CREATE_NO_WINDOW`).
pub fn no_window(command: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
}

/// The user's home directory (`HOME`, or `USERPROFILE` on Windows).
pub fn user_home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()))
        .map(PathBuf::from)
}

/// Per-user state root (`$XDG_STATE_HOME`, `%LOCALAPPDATA%` on Windows, or
/// `~/.local/state`).
pub fn user_state_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_STATE_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    #[cfg(windows)]
    if let Some(dir) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    Some(user_home()?.join(".local").join("state"))
}

/// Per-user data root (`$XDG_DATA_HOME`, `%LOCALAPPDATA%` on Windows, or
/// `~/.local/share`).
pub fn user_data_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    #[cfg(windows)]
    if let Some(dir) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    Some(user_home()?.join(".local").join("share"))
}

/// Puts `bytes` on the Wayland clipboard with `wl-copy`, which keeps
/// serving it after Omaspec exits.
#[cfg(not(windows))]
pub fn copy_to_clipboard(bytes: &[u8], mime: &str) -> Result<()> {
    use std::process::{Command, Stdio};
    let mut child = Command::new("wl-copy")
        .args(["--type", mime])
        .stdin(Stdio::piped())
        .spawn()
        .context("cannot run wl-copy (package wl-clipboard)")?;
    child
        .stdin
        .take()
        .context("wl-copy has no input")?
        .write_all(bytes)?;
    let status = child.wait()?;
    anyhow::ensure!(status.success(), "wl-copy failed: {status}");
    Ok(())
}

/// Puts `bytes` on the Windows clipboard: PNGs as both registered `"PNG"`
/// and `CF_DIB` bitmap data, SVG and text formats as Unicode text (plus
/// `"image/svg+xml"` for vector-aware editors).
#[cfg(windows)]
pub fn copy_to_clipboard(bytes: &[u8], mime: &str) -> Result<()> {
    use clipboard_win::{Clipboard, Setter, formats, raw, register_format};

    let _clip = Clipboard::new_attempts(10)
        .map_err(|code| anyhow::anyhow!("cannot open Windows clipboard: {code}"))?;
    raw::empty().map_err(|code| anyhow::anyhow!("cannot clear Windows clipboard: {code}"))?;

    if mime == "image/png" {
        if let Some(fmt) = register_format("PNG") {
            raw::set_without_clear(fmt.get(), bytes)
                .map_err(|code| anyhow::anyhow!("cannot write PNG to clipboard: {code}"))?;
        }
        if let Some(dib) = png_to_cf_dib(bytes) {
            // CF_DIB = 8
            let _ = raw::set_without_clear(8, &dib);
        }
        return Ok(());
    }

    if mime == "image/svg+xml"
        && let Some(fmt) = register_format("image/svg+xml")
    {
        let _ = raw::set_without_clear(fmt.get(), bytes);
    }

    let text = std::str::from_utf8(bytes).context("clipboard payload is not UTF-8 text")?;
    formats::Unicode
        .write_clipboard(&text)
        .map_err(|code| anyhow::anyhow!("cannot write text to Windows clipboard: {code}"))?;
    Ok(())
}

/// Decodes a PNG into a top-down 32-bit BGRA `BITMAPINFOHEADER` (`CF_DIB`)
/// buffer so classic Win32 programs can paste images alongside `"PNG"`.
#[cfg(windows)]
fn png_to_cf_dib(png_bytes: &[u8]) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let w = i32::try_from(info.width).ok()?;
    let h = i32::try_from(info.height).ok()?;
    let pixels = &buf[..info.buffer_size()];
    let pixel_count = (info.width as usize).checked_mul(info.height as usize)?;
    let mut dib = Vec::with_capacity(40 + pixel_count.checked_mul(4)?);
    // BITMAPINFOHEADER (40 bytes), negative biHeight = top-down scanlines.
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&w.to_le_bytes());
    dib.extend_from_slice(&(-h).to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    dib.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    dib.extend_from_slice(&((pixel_count * 4) as u32).to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    match info.color_type {
        png::ColorType::Rgba => {
            for px in pixels.as_chunks::<4>().0 {
                dib.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            }
        }
        png::ColorType::Rgb => {
            for px in pixels.as_chunks::<3>().0 {
                dib.extend_from_slice(&[px[2], px[1], px[0], 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in pixels.as_chunks::<2>().0 {
                dib.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in pixels {
                dib.extend_from_slice(&[g, g, g, 255]);
            }
        }
        png::ColorType::Indexed => return None,
    }
    Some(dib)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_path_equivalence_ignores_verbatim_slashes_and_case() {
        assert!(same_windows_path(
            r"\\?\C:\Users\Dev\Door.puml",
            r"c:/users/dev/door.puml"
        ));
        assert!(same_windows_path(
            r"\\?\UNC\server\share\Specs\Door.puml",
            r"\\SERVER\Share\specs\door.puml"
        ));
        assert!(same_windows_path(r"C:\Work\", r"c:\work"));
        assert!(same_windows_path(r"C:\", r"c:/"));
        assert!(!same_windows_path(r"C:\Work\a.puml", r"C:\Work\b.puml"));
    }
}
