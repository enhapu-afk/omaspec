//! Lightweight console-subsystem companion for Windows (`omaspec.com`).
//!
//! `omaspec.exe` uses `windows_subsystem = "windows"` so double-clicking it in
//! Explorer never opens a terminal window. On Windows, `PATHEXT` prefers `.COM`
//! over `.EXE`, so placing this ~200 KiB console shim beside `omaspec.exe` as
//! `omaspec.com` gives interactive `cmd.exe` and PowerShell sessions full live
//! stdout/stderr streaming and exit codes for every CLI subcommand (`render`,
//! `lint`, `diff`, `trace`, `mcp`, `--version`, `--help`, …), while launching
//! the GUI (`omaspec` or `omaspec file.puml`) detaches immediately and returns
//! the prompt.

use std::env;
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::thread;

const CLI_SUBCOMMANDS: &[&str] = &[
    "new", "lint", "check", "matrix", "orbit", "coverage", "trace", "refs", "rename", "diff",
    "log", "git", "convert", "fmt", "outline", "inspect", "play", "render", "export", "mcp",
    "example", "extract", "theme", "sandbox", "help",
];

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let Some(target) = sibling_binary() else {
        let _ = writeln!(io::stderr(), "omaspec: cannot locate omaspec executable");
        return ExitCode::from(2);
    };
    if is_gui_launch(&args) {
        return match Command::new(&target)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(_) => ExitCode::SUCCESS,
            Err(err) => {
                let _ = writeln!(
                    io::stderr(),
                    "omaspec: failed to launch {}: {err}",
                    target.display()
                );
                ExitCode::from(2)
            }
        };
    }

    let mut child = match Command::new(&target)
        .args(&args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            let _ = writeln!(
                io::stderr(),
                "omaspec: failed to run {}: {err}",
                target.display()
            );
            return ExitCode::from(2);
        }
    };

    let out_thread = child
        .stdout
        .take()
        .map(|mut reader| thread::spawn(move || pump(&mut reader, &mut io::stdout().lock())));
    let err_thread = child
        .stderr
        .take()
        .map(|mut reader| thread::spawn(move || pump(&mut reader, &mut io::stderr().lock())));

    let status = child.wait();
    if let Some(t) = out_thread {
        let _ = t.join();
    }
    if let Some(t) = err_thread {
        let _ = t.join();
    }

    match status {
        Ok(s) => s
            .code()
            .and_then(|c| u8::try_from(c).ok())
            .map_or(ExitCode::FAILURE, ExitCode::from),
        Err(err) => {
            let _ = writeln!(io::stderr(), "omaspec: wait failed: {err}");
            ExitCode::from(2)
        }
    }
}

/// Streams bytes from `reader` into `writer` with immediate flushes so
/// long-lived commands (`trace --follow`, `mcp`) never buffer output.
fn pump(reader: &mut impl Read, writer: &mut impl Write) {
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if writer.write_all(&buf[..n]).is_err() {
                    break;
                }
                let _ = writer.flush();
            }
        }
    }
}

fn sibling_binary() -> Option<PathBuf> {
    let dir = env::current_exe().ok()?.parent()?.to_path_buf();
    let name = if cfg!(windows) {
        "omaspec.exe"
    } else {
        "omaspec"
    };
    Some(dir.join(name))
}

/// Returns `true` when `args` open a GUI window (`omaspec`, `omaspec a.puml`,
/// `omaspec preview a.puml`) without asking for CLI output, help, or version.
fn is_gui_launch(args: &[OsString]) -> bool {
    let strings: Vec<String> = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if strings
        .iter()
        .any(|a| matches!(a.as_str(), "-h" | "--help" | "-V" | "--version"))
    {
        return false;
    }
    let Some(first) = strings.first().map(String::as_str) else {
        return true;
    };
    if first == "preview" {
        return true;
    }
    if CLI_SUBCOMMANDS.contains(&first) {
        return false;
    }
    // Unknown top-level flags (other than `--lang` / `-l`) belong to CLI error reporting.
    if first.starts_with('-') && first != "--lang" && first != "-l" && !first.starts_with("--lang=")
    {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn distinguishes_gui_launches_from_cli_invocations() {
        assert!(is_gui_launch(&os(&[])));
        assert!(is_gui_launch(&os(&["diagram.puml"])));
        assert!(is_gui_launch(&os(&["--lang", "mermaid", "a.mmd"])));
        assert!(is_gui_launch(&os(&["preview", "diagram.puml"])));

        assert!(!is_gui_launch(&os(&["--version"])));
        assert!(!is_gui_launch(&os(&["-V"])));
        assert!(!is_gui_launch(&os(&["--help"])));
        assert!(!is_gui_launch(&os(&["preview", "--help"])));
        assert!(!is_gui_launch(&os(&["render", "a.puml", "-o", "a.svg"])));
        assert!(!is_gui_launch(&os(&["lint", "a.puml"])));
        assert!(!is_gui_launch(&os(&["mcp"])));
        assert!(!is_gui_launch(&os(&["--unknown-flag"])));
    }
}
