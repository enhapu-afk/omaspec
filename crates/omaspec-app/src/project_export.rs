//! A project as files anyone can open (`omaspec export`, and the
//! palette's *Export the project*): every diagram as an SVG with its source,
//! beside one another as the diagrams are, the project's map as
//! `index.svg` (and the map of a folder that is a tile on a map as the
//! `index.svg` in that folder), each tile and linked state a link to the
//! SVG it opens, and all of it once more as one ZIP. A browser is enough to
//! follow the links; dropping any of the pictures on Omaspec opens its
//! source.
//!
//! Nothing is written outside the export's folder (`export` in the project
//! unless another is named), and an SVG left there from an earlier export
//! stays; the ZIP holds this export only.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result};
use omaspec_render::Renderer;
use omaspec_render::export::{self, Format, Options, Source};
use serde::Serialize;

use crate::files::write_atomic;
use crate::look::Look;
use crate::specs::{Maps, export_links, path_in, read_project, svg_of};

/// The export's folder in the project unless another is named.
pub const FOLDER: &str = "export";

/// The project's map, at the top of the folder, for a browser to start
/// at.
pub const INDEX: &str = crate::specs::MAP_OF_A_FOLDER;

/// What an export wrote.
#[derive(Debug, Serialize)]
pub struct Exported {
    pub folder: PathBuf,
    pub zip: PathBuf,
    /// Each diagram written: its path in the project, and its SVG's in the
    /// folder.
    #[serde(serialize_with = "pairs")]
    pub written: Vec<(String, String)>,
    /// Whether the project's map is there, as `index.svg`.
    pub index: bool,
    /// The diagrams that did not draw; a tile or a state that opens one
    /// links to nothing.
    pub failed: Vec<Failed>,
}

#[derive(Debug, Serialize)]
pub struct Failed {
    /// Its path in the project.
    pub file: String,
    /// One-based.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<&'static str>,
    pub message: String,
}

impl Exported {
    /// One line for the editor's status bar.
    pub fn summary(&self) -> String {
        let count = self.written.len();
        let mut line = format!(
            "{count} {} in {}",
            if count == 1 { "diagram" } else { "diagrams" },
            self.folder.display()
        );
        if self.index {
            line.push_str(&format!(", start at {INDEX}"));
        }
        let zip = self.zip.file_name().unwrap_or_default().to_string_lossy();
        line.push_str(&format!(", all of it in {zip}"));
        if let Some(first) = self.failed.first() {
            let at = first.line.map(|l| format!(":{l}")).unwrap_or_default();
            line.push_str(&format!(
                "; {} did not draw, first {}{at}",
                self.failed.len(),
                first.file
            ));
        }
        line
    }
}

/// `omaspec export`: status lines on standard error, or the JSON report on
/// standard output. Fails when a diagram did not draw.
pub fn command(
    dir: &Path,
    out: Option<&Path>,
    look: Option<Look>,
    folds: &[String],
    json: bool,
) -> Result<ExitCode> {
    let mut renderer = Renderer::new(&crate::commands::render_config());
    let exported = export(dir, out, look, folds, &mut renderer)?;
    if json {
        let mut stdout = crate::commands::stdout();
        serde_json::to_writer_pretty(&mut stdout, &exported)?;
        writeln!(stdout)?;
    } else {
        for failed in &exported.failed {
            let at = failed.line.map(|l| format!(":{l}")).unwrap_or_default();
            eprintln!(
                "{}{at}: error: {}",
                dir.join(&failed.file).display(),
                failed.message
            );
        }
        let count = exported.written.len();
        eprintln!(
            "{count} {} → {}{}",
            if count == 1 { "diagram" } else { "diagrams" },
            exported.folder.display(),
            if exported.index {
                format!(" (start at {INDEX})")
            } else {
                String::new()
            }
        );
        eprintln!("all of it in {}", exported.zip.display());
    }
    Ok(if exported.failed.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// `omaspec export --html`: the project as one page
/// ([`crate::editor::site`]); what did not draw is told, and fails it.
pub fn page(
    dir: &Path,
    out: Option<&Path>,
    look: Option<Look>,
    folds: &[String],
) -> Result<ExitCode> {
    let mut renderer = Renderer::new(&crate::commands::render_config());
    let written = crate::editor::site::write(dir, out, look, folds, &mut renderer)?;
    for (file, why) in &written.failed {
        eprintln!("{}: error: {why}", dir.join(file).display());
    }
    eprintln!(
        "{} {} → {} (a page in vectors: a click on a tile goes in, Escape back out)",
        written.pictures,
        if written.pictures == 1 {
            "picture"
        } else {
            "pictures"
        },
        written.page.display()
    );
    Ok(if written.failed.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// The diagrams written, as objects in the JSON report.
fn pairs<S: serde::Serializer>(pairs: &[(String, String)], s: S) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct Written<'a> {
        file: &'a str,
        output: &'a str,
    }
    s.collect_seq(pairs.iter().map(|(file, output)| Written { file, output }))
}

/// Exports the project at `root` into `out`, or into its `export` folder,
/// drawn in `look`, else in the look the project pins, else in the files'
/// own colors, the containers of `folds` folded in every diagram that
/// holds them ([`crate::folds`]). A diagram that does
/// not draw is reported and left out; two diagrams that would be one SVG
/// (`a.puml` and `a.mmd`), one that would be the map's `index.svg`, or a
/// name to fold that no diagram holds stop the export before anything is
/// written; where a diagram does not draw, it may hold the name, and is
/// said instead.
pub fn export(
    root: &Path,
    out: Option<&Path>,
    look: Option<Look>,
    folds: &[String],
    renderer: &mut Renderer,
) -> Result<Exported> {
    let root =
        std::path::absolute(root).with_context(|| format!("no folder `{}`", root.display()))?;
    anyhow::ensure!(root.is_dir(), "{} is not a folder", root.display());
    let folder = match out {
        Some(out) => {
            std::path::absolute(out).with_context(|| format!("no folder `{}`", out.display()))?
        }
        None => root.join(FOLDER),
    };
    anyhow::ensure!(!folder.is_file(), "{} is a file", folder.display());
    anyhow::ensure!(
        !std::fs::symlink_metadata(&folder).is_ok_and(|m| m.file_type().is_symlink()),
        "{} is a symbolic link",
        folder.display()
    );
    let (_, atlas) = read_project(&root);
    anyhow::ensure!(
        !atlas.diagrams.is_empty(),
        "{} holds no diagrams",
        root.display()
    );
    let files: Vec<&str> = atlas.diagrams.iter().map(|e| e.file.as_str()).collect();
    let targets = targets(&files)?;
    let name = export_name(atlas.name.as_deref(), &root);
    // `look`, else the one the project pins.
    let skin = crate::look::skin_for(look, Some(&root))?;
    let atlas = Arc::new(atlas);
    let mut maps = Maps::with(root.clone(), Arc::clone(&atlas));

    let mut pictures: Vec<(String, Vec<u8>)> = Vec::new();
    let mut exported = Exported {
        zip: folder.join(format!("{name}.zip")),
        folder,
        written: Vec::new(),
        index: false,
        failed: Vec::new(),
    };
    // The containers of `folds` some diagram held, and every one they have.
    let mut held: Vec<String> = Vec::new();
    let mut offered: Vec<String> = Vec::new();
    for (entry, target) in atlas.diagrams.iter().zip(targets) {
        let path = root.join(&entry.file);
        let drawn = crate::folds::render(
            &mut maps,
            renderer,
            &entry.source,
            entry.language,
            Some(&path),
            entry.place.as_ref(),
            skin.as_ref(),
            folds,
        );
        let (rendered, folded) = match drawn {
            Ok((rendered, folded)) => {
                folded.gather(&mut held, &mut offered);
                (rendered, folded)
            }
            Err(err) => {
                let (line, engine, message) = crate::commands::failure(&err);
                exported.failed.push(Failed {
                    file: entry.file.clone(),
                    line,
                    engine,
                    message,
                });
                continue;
            }
        };
        // Its path in the project it links into: a project inside this
        // one links among its own diagrams, which lie below it here too.
        let own = entry
            .place
            .as_ref()
            .and_then(|place| path_in(&place.root, &path))
            .unwrap_or_else(|| entry.file.clone());
        let file = entry.file.rsplit('/').next().unwrap_or(&entry.file);
        let svg = |own: &str| -> Result<Vec<u8>> {
            let links = export_links(&rendered.links, own, false);
            let options = Options {
                scale: 1.0,
                source: Some(Source {
                    code: &entry.source,
                    language: entry.language,
                    file: Some(file),
                    folds: &folded.held,
                }),
                links: &links,
                up: crate::specs::depth(own),
                play: None,
                outline: false,
            };
            Ok(export::export(&rendered.svg, Format::Svg, &options)?)
        };
        pictures.push((target.clone(), svg(&own)?));
        exported.written.push((entry.file.clone(), target));
    }
    // A diagram that did not draw may hold it: what did not draw is said
    // instead, as without `--fold`.
    if exported.failed.is_empty()
        && let Some(name) = crate::folds::first_unheld(folds, &held)
    {
        anyhow::bail!(crate::folds::held_by_none(name, &offered));
    }
    anyhow::ensure!(
        !exported.written.is_empty(),
        "no diagram of {} drew",
        root.display()
    );

    // The project's map, and the map of each folder that is a tile on one:
    // made from the diagrams, so they carry no source.
    let mut folders = vec![String::new()];
    let mut at = 0;
    while at < folders.len() {
        let folder = folders[at].clone();
        at += 1;
        let own = if folder.is_empty() {
            INDEX.to_owned()
        } else {
            format!("{folder}/{INDEX}")
        };
        let map = crate::look::render_map(&mut maps, renderer, &root, &folder, skin.as_ref())
            .map_err(|err| anyhow::anyhow!("the map of {} did not draw: {err}", root.display()))?;
        let links = export_links(&map.links, &own, true);
        let options = Options {
            scale: 1.0,
            source: None,
            links: &links,
            up: crate::specs::depth(&own),
            play: None,
            outline: false,
        };
        pictures.push((own, export::export(&map.svg, Format::Svg, &options)?));
        for link in &map.links {
            if let Some(below) = &link.folder
                && !folders.contains(below)
            {
                folders.push(below.clone());
            }
        }
    }
    exported.index = true;

    for (target, bytes) in &pictures {
        let dest = exported.folder.join(target);
        if let Some(parent) = dest.parent() {
            ensure_no_symlink_dirs(&exported.folder, parent)?;
            std::fs::create_dir_all(parent)
                .with_context(|| format!("cannot make {}", parent.display()))?;
        }
        write_atomic(&dest, bytes)?;
    }
    // Unpacked, the ZIP is a folder named after the project.
    let named: Vec<(String, &[u8])> = pictures
        .iter()
        .map(|(target, bytes)| (format!("{name}/{target}"), bytes.as_slice()))
        .collect();
    let zip = export::zip(named.iter().map(|(n, b)| (n.as_str(), *b)))?;
    write_atomic(&exported.zip, &zip)?;
    Ok(exported)
}

fn ensure_no_symlink_dirs(base: &Path, dir: &Path) -> Result<()> {
    let Ok(rel) = dir.strip_prefix(base) else {
        anyhow::bail!("{} lies outside {}", dir.display(), base.display());
    };
    let mut cur = base.to_path_buf();
    for part in rel.components() {
        cur.push(part);
        if std::fs::symlink_metadata(&cur).is_ok_and(|m| m.file_type().is_symlink()) {
            anyhow::bail!("{} is a symbolic link", cur.display());
        }
    }
    Ok(())
}

/// Each diagram's SVG in the folder, as [`svg_of`] names it. Two diagrams
/// that would be one SVG are refused, and so is one that would be
/// `index.svg` in any folder: that is the map's name, the project's at
/// the top and a folder's in the folder, decided here before anything
/// is drawn.
fn targets(files: &[&str]) -> Result<Vec<String>> {
    let mut taken: HashMap<String, &str> = HashMap::new();
    let mut targets = Vec::with_capacity(files.len());
    for &file in files {
        let target = svg_of(file);
        if target.rsplit('/').next() == Some(INDEX) {
            anyhow::bail!("{file} would be {target}, which is the map of its folder; rename it");
        }
        if let Some(other) = taken.get(&target).filter(|other| **other != file) {
            anyhow::bail!("{other} and {file} would both be {target}; rename one of them");
        }
        taken.insert(target.clone(), file);
        targets.push(target);
    }
    Ok(targets)
}

/// What an export of the project at `root` is called: its name, else its
/// folder's, without what a file's name may not hold.
pub(crate) fn export_name(name: Option<&str>, root: &Path) -> String {
    let folder = root.file_name().map(|n| n.to_string_lossy().into_owned());
    let name = name.map(str::to_owned).or(folder).unwrap_or_default();
    let clean: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '-'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim_start_matches('.').trim().to_owned();
    if clean.is_empty() {
        "project".to_owned()
    } else {
        clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_diagram_has_an_svg_of_its_own() {
        assert_eq!(
            targets(&["system.puml", "orders/orders.puml", "a.puml.txt"]).unwrap(),
            ["system.svg", "orders/orders.svg", "a.puml.svg"]
        );
        let twice = targets(&["orders/a.puml", "orders/a.mmd"]).unwrap_err();
        assert!(
            twice
                .to_string()
                .contains("orders/a.puml and orders/a.mmd would both be orders/a.svg"),
            "{twice}"
        );
        // No diagram may be called index: that is the project's map.
        let index = targets(&["index.mmd", "map.puml"]).unwrap_err();
        assert!(
            index.to_string().contains("index.mmd would be index.svg"),
            "{index}"
        );
        // Nor in a folder, whose map is index.svg there once it is a tile.
        let below = targets(&["orders/index.puml"]).unwrap_err();
        assert!(below.to_string().contains("orders/index.svg"), "{below}");
    }

    #[test]
    fn the_zip_is_named_after_the_project() {
        let root = Path::new("/work/shop-specs");
        assert_eq!(
            export_name(Some("Shop: orders/pay"), root),
            "Shop- orders-pay"
        );
        assert_eq!(export_name(None, root), "shop-specs");
        assert_eq!(export_name(Some(" .. "), root), "project");
    }
}
