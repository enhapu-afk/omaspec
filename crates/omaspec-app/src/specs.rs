//! The state machines of a project folder (in diagram files and in
//! Markdown documents), which sequence diagrams are checked against
//! (`omaspec_model::Spec`), and all its diagram files, which
//! maps show and states link to (`omaspec_render::Atlas`). The folder is
//! scanned as the file picker scans it; a file larger than 1 MB is not
//! read, as for `!include`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use omaspec_core::Language;
use omaspec_model::{Spec, Specs};
use omaspec_render::anchors::Anchor;
use omaspec_render::{Atlas, Place, RenderError, Rendered, Renderer};

use crate::editor::folder::scan_for;

/// A recorded trace may hold at most this many bytes, as the command line
/// reads it.
const MAX_TRACE: u64 = 16 << 20;

/// The state machines in the project folder `root`, and all its diagrams
/// with the main one its project file names; each file read once
/// ([`crate::index::Index`] keeps them up to date).
pub fn read_project(root: &Path) -> (Specs, Atlas) {
    crate::index::Index::read(root).into_parts()
}

/// The path of the file at `path` in the project at `root`, as maps show
/// it; `None` outside the project.
pub fn path_in(root: &Path, path: &Path) -> Option<String> {
    let path = std::path::absolute(path).ok()?;
    path.strip_prefix(root).ok().map(file_name)
}

/// The projects' diagrams, which a project's map is made from and its
/// states link to (`docs/adr/0018`, `0026`), each project read once: `omaspec render` and the MCP server keep one for all their
/// diagrams.
#[derive(Default)]
pub struct Maps(HashMap<PathBuf, Arc<Atlas>>);

impl Maps {
    /// The diagrams of the project at `root`, read once.
    pub fn project(&mut self, root: &Path) -> Arc<Atlas> {
        Arc::clone(
            self.0
                .entry(root.to_path_buf())
                .or_insert_with(|| Arc::new(read_project(root).1)),
        )
    }

    /// Maps that know the project at `root` already.
    pub fn with(root: PathBuf, atlas: Arc<Atlas>) -> Maps {
        Maps(HashMap::from([(root, atlas)]))
    }

    /// The project a diagram links into, with its own path there: only in
    /// a project, where a state that names a diagram links to it.
    fn linked(
        &mut self,
        path: Option<&Path>,
        place: Option<&Place>,
    ) -> Option<(Arc<Atlas>, Option<String>)> {
        let place = place?;
        let root = omaspec_render::project_root(&place.dir).filter(|root| *root == place.root)?;
        let atlas = self
            .0
            .entry(root.clone())
            .or_insert_with(|| Arc::new(read_project(&root).1));
        let own = path.and_then(|p| path_in(&root, p));
        Some((Arc::clone(atlas), own))
    }

    /// Draws a diagram at `place` as its project shows it: a state that
    /// names a diagram of the project links to it; anything else as it
    /// is. The project's map is made ([`crate::look::render_map`]).
    pub fn render(
        &mut self,
        renderer: &mut Renderer,
        text: &str,
        language: Language,
        path: Option<&Path>,
        place: Option<&Place>,
    ) -> Result<Rendered, RenderError> {
        match self.linked(path, place) {
            Some((atlas, own)) => {
                renderer.render_linked(text, language, place, own.as_deref(), &atlas)
            }
            None => renderer.render_at(text, language, place),
        }
    }
}

/// What the map of a folder is called in an export of its project, in
/// that folder: the map is made, so it has no file to be named after.
pub const MAP_OF_A_FOLDER: &str = "index.svg";

/// The SVG of the diagram at `file`, a path in the project, beside it:
/// `orders/orders.puml` is drawn into `orders/orders.svg`.
pub fn svg_of(file: &str) -> String {
    let (folder, name) = file.rsplit_once('/').map_or(("", file), |(f, n)| (f, n));
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    if folder.is_empty() {
        format!("{stem}.svg")
    } else {
        format!("{folder}/{stem}.svg")
    }
}

/// How many folders below its project's root the file at `own`, a path in
/// the project, lies: how far up its export's links may lead.
pub fn depth(own: &str) -> usize {
    own.matches('/').count()
}

/// The tiles and states of a drawn diagram as links between exports: each
/// that opens one diagram of the project links to that diagram's SVG
/// beside its file, relative to `own`, this diagram's path in the project
/// (as `omaspec render` writes them, and `omaspec export`). With
/// `folders`, a tile that stands for a folder links to that folder's map,
/// [`MAP_OF_A_FOLDER`] in it, which only an export of the project writes.
pub fn export_links(links: &[omaspec_render::Link], own: &str, folders: bool) -> Vec<Anchor> {
    let from: Vec<&str> = own.split('/').collect();
    let dir = &from[..from.len().saturating_sub(1)];
    links
        .iter()
        .filter_map(|link| {
            let map;
            let target = match (link.files.as_slice(), &link.folder) {
                ([target], _) => target.as_str(),
                ([], Some(folder)) if folders => {
                    map = format!("{folder}/{MAP_OF_A_FOLDER}");
                    map.as_str()
                }
                _ => return None,
            };
            let to: Vec<&str> = target.split('/').collect();
            let (folders, file) = to.split_at(to.len().checked_sub(1)?);
            let shared = dir.iter().zip(folders).take_while(|(a, b)| a == b).count();
            let mut parts: Vec<String> = vec!["..".to_owned(); dir.len() - shared];
            parts.extend(folders[shared..].iter().map(|f| (*f).to_owned()));
            parts.push(svg_of(file[0]));
            Some(Anchor {
                rect: link.rect,
                href: parts.join("/"),
                title: Some(link.name.replace('\n', " ")),
            })
        })
        .collect()
}

/// A path in the project as maps and messages show it: `/` between
/// folders.
pub fn file_name(relative: &Path) -> String {
    relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// The recorded traces in the project folder `root` (JSON Lines, `.jsonl`)
/// with objects that go by `spec`'s machine: for each such object, a
/// label, the trace and the object.
pub fn traces(root: &Path, spec: &Spec) -> Vec<(String, PathBuf, String)> {
    let mut out = Vec::new();
    for relative in scan_for(root, |name| name.ends_with(".jsonl")) {
        let path = root.join(&relative);
        let small = std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MAX_TRACE);
        let Some(text) = small.then(|| std::fs::read_to_string(&path).ok()).flatten() else {
            continue;
        };
        for object in omaspec_model::trace_objects(&text, spec) {
            let label = format!("{object} in {}", relative.display());
            out.push((label, path.clone(), object));
        }
    }
    out
}

/// The project folder of a diagram file: `project` if one is given, else
/// the project the file is in (`omaspec-project.toml` above it), else the
/// file's own folder.
pub fn root_of(file: Option<&Path>, project: Option<&Path>) -> Option<PathBuf> {
    if let Some(project) = project {
        return std::path::absolute(project).ok();
    }
    omaspec_render::Place::of(file?, None).map(|place| place.root)
}

/// The state machines of every project folder one command needs, each
/// folder read once.
#[derive(Default)]
pub struct Projects {
    read: HashMap<PathBuf, (Specs, Atlas)>,
    lint_opts: HashMap<PathBuf, omaspec_core::lint::Options>,
    none: Specs,
}

impl Projects {
    /// The state machines `file` is checked against; none for standard
    /// input without a project.
    pub fn of(&mut self, file: Option<&Path>, project: Option<&Path>) -> &Specs {
        match root_of(file, project) {
            Some(root) => &self.project(root).0,
            None => &self.none,
        }
    }

    /// Every finding of `input`'s diagrams, on its lines: the lint's, the
    /// checks against its project's state machines, and its links to
    /// diagrams the project does not have.
    pub fn findings(
        &mut self,
        input: &crate::files::Input,
        forced: Option<Language>,
        project: Option<&Path>,
    ) -> Vec<omaspec_core::lint::Finding> {
        self.findings_with(
            input,
            forced,
            project,
            omaspec_core::lint::Options::default(),
        )
    }

    /// Like [`Self::findings`], merging `extra` opt-in lint options with
    /// any `[lint]` settings in the project's `omaspec-project.toml`.
    pub fn findings_with(
        &mut self,
        input: &crate::files::Input,
        forced: Option<Language>,
        project: Option<&Path>,
        extra: omaspec_core::lint::Options,
    ) -> Vec<omaspec_core::lint::Finding> {
        // A project's file is no diagram: what is wrong in it, if anything.
        let file = input
            .path
            .as_deref()
            .and_then(Path::file_name)
            .is_some_and(|name| name == omaspec_core::project::FILE);
        if file {
            return match omaspec_core::project::Project::parse(&input.text) {
                Ok(_) => Vec::new(),
                Err(error) => vec![omaspec_core::lint::Finding::new(
                    "project-file",
                    error.line.saturating_sub(1),
                    omaspec_core::lint::Severity::Error,
                    error.message,
                )],
            };
        }
        let Some(root) = root_of(input.path.as_deref(), project) else {
            return crate::document::findings(input, forced, &self.none, extra);
        };
        let proj_opts = *self
            .lint_opts
            .entry(root.clone())
            .or_insert_with(|| crate::project::lint_options(&root));
        let options = omaspec_core::lint::Options {
            require_declared: extra.require_declared || proj_opts.require_declared,
        };
        let (specs, atlas) = self.project(root.clone());
        let mut all = crate::document::findings(input, forced, specs, options);
        all.extend(crate::document::gone_links(input, forced, &root, atlas));
        all.sort_by_key(|f| f.line);
        all
    }

    fn project(&mut self, root: PathBuf) -> &(Specs, Atlas) {
        self.read
            .entry(root.clone())
            .or_insert_with(|| read_project(&root))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_between_exports_are_relative_to_the_diagram_s_folder() {
        let link = |name: &str, files: &[&str]| omaspec_render::Link {
            rect: omaspec_uml::graph::Rect {
                x: 1.0,
                y: 2.0,
                w: 3.0,
                h: 4.0,
            },
            name: name.to_owned(),
            files: files.iter().map(|f| (*f).to_owned()).collect(),
            tile: true,
            room: None,
            folder: None,
        };
        let links = [
            link("Orders", &["orders/orders.puml"]),
            link("Shop", &["shop.mmd"]),
            link("Pay", &["orders/pay/pay.puml"]),
            // Two diagrams by one name: no link to choose.
            link("Twice", &["a.puml", "b.puml"]),
        ];
        let hrefs = |own: &str| -> Vec<String> {
            export_links(&links, own, false)
                .into_iter()
                .map(|a| a.href)
                .collect()
        };
        assert_eq!(
            hrefs("system.puml"),
            ["orders/orders.svg", "shop.svg", "orders/pay/pay.svg"]
        );
        assert_eq!(
            hrefs("orders/checkout.puml"),
            ["orders.svg", "../shop.svg", "pay/pay.svg"]
        );
        assert_eq!(hrefs("maps/deep/map.puml")[1], "../../shop.svg");
        assert_eq!(
            export_links(&links, "system.puml", false)[0]
                .title
                .as_deref(),
            Some("Orders")
        );
    }

    #[test]
    fn a_document_s_state_machines_belong_to_its_project() {
        let root = std::env::temp_dir().join(format!("omaspec-specs-md-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("docs")).unwrap();
        std::fs::write(
            root.join("docs/README.md"),
            "# Door\n\n```plantuml\n@startuml\ntitle Door\n[*] --> Closed\n@enduml\n```\n\n\
             ```plantuml\n[*] --> Untitled\n```\n",
        )
        .unwrap();
        std::fs::write(
            root.join("visit.puml"),
            "@startuml\nA -> Door : open\n@enduml\n",
        )
        .unwrap();
        let (specs, atlas) = read_project(&root);
        assert_eq!(specs.len(), 2);
        assert_eq!(specs[0].names, ["Door"]);
        assert_eq!(specs[0].file, "docs/README.md");
        // Without a title or a name it is no one's machine.
        assert!(specs[1].names.is_empty());
        // A document is no tile of a map.
        assert_eq!(atlas.diagrams.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reads_the_state_machines_of_a_folder() {
        let root = std::env::temp_dir().join(format!("omaspec-specs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("states")).unwrap();
        std::fs::write(
            root.join("states/door.puml"),
            "@startuml\n[*] --> Closed\nClosed --> Open : open\n@enduml\n",
        )
        .unwrap();
        std::fs::write(root.join("login.puml"), "@startuml\nA -> B : hi\n@enduml\n").unwrap();
        std::fs::write(root.join("lamp.mmd"), "stateDiagram-v2\n[*] --> Off\n").unwrap();
        let specs = read_project(&root).0;
        let mut files: Vec<&str> = specs.iter().map(|s| s.file.as_str()).collect();
        files.sort();
        assert_eq!(files, ["lamp.mmd", "states/door.puml"]);

        let mut projects = Projects::default();
        assert_eq!(projects.of(Some(&root.join("login.puml")), None).len(), 2);
        assert!(projects.of(None, None).is_empty());

        // Every diagram is in the atlas, by its path in the project: what
        // the project's map is made from, read once.
        let atlas = read_project(&root).1;
        let files: Vec<&str> = atlas.diagrams.iter().map(|e| e.file.as_str()).collect();
        assert_eq!(files, ["lamp.mmd", "login.puml", "states/door.puml"]);
        let mut maps = Maps::default();
        let found = maps.project(&root);
        assert_eq!(found.diagrams.len(), 3);
        assert!(Arc::ptr_eq(&found, &maps.project(&root)));
        let _ = std::fs::remove_dir_all(&root);
    }
}
