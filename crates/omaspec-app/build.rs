//! The version Omaspec tells (`--version`, the MCP server): the
//! workspace's, and past it the commit it was built from, as
//! `0.9.8+3b94dc3`, unless that commit is the release's own tag. Built
//! from a source archive, without git, it is the version alone.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let told = match git(&["rev-parse", "--short=7", "HEAD"]) {
        Some(_)
            if git(&["describe", "--tags", "--exact-match", "HEAD"])
                == Some(format!("v{version}")) =>
        {
            version
        }
        Some(commit) => format!("{version}+{commit}"),
        None => version,
    };
    println!("cargo:rustc-env=OMASPEC_VERSION={told}");
    // Told again once the commit, a branch or a tag moves.
    if let Some(dir) = git(&["rev-parse", "--absolute-git-dir"]) {
        let dir = PathBuf::from(dir);
        for watched in ["HEAD", "refs", "packed-refs"] {
            println!("cargo:rerun-if-changed={}", dir.join(watched).display());
        }
    } else {
        println!("cargo:rerun-if-changed=build.rs");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_windows_resources(&std::env::var("CARGO_PKG_VERSION").unwrap_or_default());
    }
}

/// Embeds the Windows application icon, version metadata and PerMonitorV2
/// HiDPI / UTF-8 / asInvoker manifest into `omaspec.exe` when `rc.exe` (MSVC)
/// or `windres` (GNU) is available. Skips cleanly on cross-check hosts without
/// a Windows resource compiler.
fn embed_windows_resources(version: &str) {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let win_dir = manifest_dir.join("../../packaging/windows");
    let ico = win_dir.join("omaspec.ico");
    let manifest = win_dir.join("omaspec.manifest");
    println!("cargo:rerun-if-changed={}", ico.display());
    println!("cargo:rerun-if-changed={}", manifest.display());
    if !ico.is_file() || !manifest.is_file() {
        return;
    }
    let Ok(out_dir) = std::env::var("OUT_DIR").map(PathBuf::from) else {
        return;
    };
    let mut parts = version
        .split(['.', '-', '+'])
        .filter_map(|p| p.parse::<u16>().ok());
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);
    let rc_escape = |p: &std::path::Path| p.to_string_lossy().replace('\\', "\\\\");
    let rc_content = format!(
        "1 ICON \"{}\"\n\
         1 24 \"{}\"\n\
         1 VERSIONINFO\n\
         FILEVERSION {major},{minor},{patch},0\n\
         PRODUCTVERSION {major},{minor},{patch},0\n\
         FILEOS 0x40004\n\
         FILETYPE 0x1\n\
         BEGIN\n\
           BLOCK \"StringFileInfo\"\n\
           BEGIN\n\
             BLOCK \"040904B0\"\n\
             BEGIN\n\
               VALUE \"FileDescription\", \"Omaspec - PlantUML and Mermaid editor and specification checker\"\n\
               VALUE \"FileVersion\", \"{version}\"\n\
               VALUE \"InternalName\", \"omaspec\"\n\
               VALUE \"OriginalFilename\", \"omaspec.exe\"\n\
               VALUE \"ProductName\", \"Omaspec\"\n\
               VALUE \"ProductVersion\", \"{version}\"\n\
             END\n\
           END\n\
           BLOCK \"VarFileInfo\"\n\
           BEGIN\n\
             VALUE \"Translation\", 0x0409, 1200\n\
           END\n\
         END\n",
        rc_escape(&ico),
        rc_escape(&manifest),
    );
    let rc_path = out_dir.join("omaspec.rc");
    if std::fs::write(&rc_path, rc_content).is_err() {
        return;
    }
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if env == "msvc" {
        let Some(rc_exe) = find_rc_exe() else {
            return;
        };
        let res_path = out_dir.join("omaspec.res");
        let ok = Command::new(rc_exe)
            .args(["/nologo", "/fo"])
            .arg(&res_path)
            .arg(&rc_path)
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            println!("cargo:rustc-link-arg-bin=omaspec={}", res_path.display());
        }
    } else {
        let windres = ["x86_64-w64-mingw32-windres", "windres"]
            .into_iter()
            .find(|tool| Command::new(tool).arg("--version").output().is_ok());
        let Some(tool) = windres else {
            return;
        };
        let obj_path = out_dir.join("omaspec-res.o");
        let ok = Command::new(tool)
            .args(["-O", "coff", "-i"])
            .arg(&rc_path)
            .arg("-o")
            .arg(&obj_path)
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            println!("cargo:rustc-link-arg-bin=omaspec={}", obj_path.display());
        }
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(kits)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    versions.sort();
    for dir in versions.into_iter().rev() {
        let candidate = dir.join("x64").join("rc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// What `git args` says, trimmed; `None` without git, outside a
/// repository, or when it fails.
fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    let said = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (out.status.success() && !said.is_empty()).then_some(said)
}
