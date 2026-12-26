//! The tools of `omaspec mcp`: what the command line does, each with the
//! schema and the description an agent reads before it calls it. Results
//! are the command line's JSON, as text and as structured content.

use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use base64::Engine as _;
use omaspec_core::Language;
use omaspec_core::lint::{Finding, Severity};
use omaspec_render::export::{self, Format};
use omaspec_render::{Place, Renderer};
use serde_json::{Map, Value, json};

use crate::commands::{
    failure, inspection, language, millis, one_based, other, render_config, reported,
    reported_changes, versions,
};
use crate::editor::folder::scan_for;
use crate::files::{Input, MAX_SOURCE, read_input, write_atomic};
use crate::look::Look;
use crate::specs::Projects;

/// The largest picture `render` returns for the agent to look at; a file
/// through `output` may be larger.
const MAX_LOOK_PIXELS: f64 = 25_000_000.0;

/// The tools, in the order they are listed.
const NAMES: [&str; 11] = [
    "lint", "trace", "coverage", "matrix", "refs", "inspect", "outline", "diff", "convert",
    "format", "render",
];

pub fn exists(name: &str) -> bool {
    NAMES.contains(&name)
}

/// What a tool call gives back.
pub struct Answer {
    content: Vec<Value>,
    structured: Option<Value>,
    is_error: bool,
}

impl Answer {
    /// `data` as JSON text, for every client, and as structured content,
    /// for those that read it.
    fn data(data: Value) -> Answer {
        Answer {
            content: vec![text(&pretty(&data))],
            structured: Some(data),
            is_error: false,
        }
    }

    /// A failure the agent reads, to try again otherwise.
    pub fn failed(message: &str) -> Answer {
        Answer {
            content: vec![text(message)],
            structured: None,
            is_error: true,
        }
    }

    pub fn into_json(self) -> Value {
        let mut result = json!({ "content": self.content });
        if let Some(structured) = self.structured {
            result["structuredContent"] = structured;
        }
        if self.is_error {
            result["isError"] = Value::Bool(true);
        }
        result
    }
}

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

/// Every tool's name, title, description, input schema and hints.
pub fn definitions() -> Vec<Value> {
    let path = json!({
        "type": "string",
        "description": "A diagram file (.puml, .plantuml, .mmd, .md and the like), relative to the folder the server was started in.",
    });
    let code = json!({
        "type": "string",
        "description": "The diagram's text, instead of `path`.",
    });
    let lang = json!({
        "type": "string",
        "enum": ["plantuml", "mermaid"],
        "description": "The diagram language; detected from the text and the file name if left out.",
    });
    let project = json!({
        "type": "string",
        "description": "The folder whose state machines are checked against; by default the project the file is in (the nearest folder above it with `omaspec-project.toml`), else its own folder. Without either, `code` is checked on its own.",
    });
    let reading = json!({ "readOnlyHint": true, "openWorldHint": false });
    vec![
        json!({
            "name": "lint",
            "title": "Check diagrams",
            "description": "Checks PlantUML and Mermaid diagrams for syntax problems, likely typos and contradictions in a specification. A state diagram is checked as a state machine: states no path reaches, states nothing leaves, one event leading to two states. A sequence diagram is checked against the state machines of its project: each message a participant receives must be an event its machine takes, in order. Give a file, a Markdown document (each `plantuml` and `mermaid` block in it, lines the document's), a folder (every diagram and document in it, checked against the folder's state machines) or the code. Errors are contradictions or broken syntax; warnings may be meant and say how to make them explicit. A finding that can be put right in one sure way carries its `fix`: `line` (from 1), how many lines it takes out there (`remove`) and the lines it puts in (`insert`); applied, the finding is gone. Make the fixes from the last line up, several at one line in the order the findings come.",
            "inputSchema": schema(&[
                ("path", json!({
                    "type": "string",
                    "description": "A diagram file or a Markdown document, or a folder whose diagrams and documents are all checked; relative to the folder the server was started in.",
                })),
                ("code", code.clone()),
                ("lang", lang.clone()),
                ("project", project.clone()),
                ("require_declared", json!({
                    "type": "boolean",
                    "description": "Report nodes, participants, states, classes, entities and blocks referenced in an edge, message or note without an explicit declaration (also honored when `[lint] require-declared = true` is set in `omaspec-project.toml`).",
                })),
            ]),
            "annotations": reading,
        }),
        json!({
            "name": "trace",
            "title": "Check a recorded trace",
            "description": "Holds a recorded trace against the state machines of its project. The trace is JSON Lines, one event per line: `object` and `event`, optionally `state` (where the object is afterwards), `time`, and `machine` when the object is called otherwise than its state machine. Each object is played through the state machine named like it; an event no state it can be in takes, an unknown event and a state it cannot be in are errors. The project is the trace file's folder, or `project`.",
            "inputSchema": schema(&[
                ("path", json!({
                    "type": "string",
                    "description": "A trace file (.jsonl), relative to the folder the server was started in.",
                })),
                ("code", json!({
                    "type": "string",
                    "description": "The trace's lines, instead of `path`; then `project` names the state machines.",
                })),
                ("project", project.clone()),
                ("timing", json!({
                    "type": "boolean",
                    "description": "Also answer the trace as a PlantUML timing diagram (`timing`): a row for each object and the states it was in over time, each deviation a red band. `render` draws it.",
                })),
            ]),
            "annotations": reading,
        }),
        json!({
            "name": "coverage",
            "title": "Measure what recorded traces cover",
            "description": "How much of a state machine recorded traces take: each transition and each state, how often. The traces are followed as `trace` follows them, object by object, through the machine their objects go by (named like it, or by `machine`). Answers `covered_transitions`, `total_transitions`, `covered_states`, `total_states`, the hits of each transition (one-based line, from, to, trigger) and each state, the objects, and how many lines the machine cannot take (`trace` says which). With `output`, writes the diagram with what was taken drawn bold in green, how often after its label, and what never was dashed in red (.svg, .png or .pdf); the source stays as it is. `passed` is false when fewer transitions than `min` percent were taken.",
            "inputSchema": schema(&[
                ("path", json!({
                    "type": "string",
                    "description": "The state machine, PlantUML or Mermaid, relative to the folder the server was started in.",
                })),
                ("traces", json!({
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Trace files (.jsonl), relative to the folder the server was started in.",
                })),
                ("output", json!({
                    "type": "string",
                    "description": "Where to write the diagram with the coverage drawn over it.",
                })),
                ("min", json!({
                    "type": "number",
                    "description": "The share of transitions in percent below which `passed` is false.",
                })),
            ]),
            "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": true, "openWorldHint": false },
        }),
        json!({
            "name": "matrix",
            "title": "Tabulate a state machine or dependency matrix",
            "description": "A state machine as a state-event table (rows: states, columns: events) or a flowchart, component or structure diagram as a square N×N dependency matrix (DSM / N², rows: sources, columns: targets, with edge labels or counts, subgraphs/packages as group headers, cycle blocks and feedback edges). Also gives the table as Markdown (`markdown`), and with `output` writes `.md`, `.svg`, `.png` or `.pdf`.",
            "inputSchema": schema(&[
                ("path", path.clone()),
                ("code", json!({
                    "type": "string",
                    "description": "The diagram's text, instead of `path`.",
                })),
                ("lang", lang.clone()),
                ("order", json!({
                    "type": "string",
                    "enum": ["source", "group", "flow"],
                    "description": "Ordering for dependency matrices: `source` (default), `group` (by subgraph/package), or `flow` (cycle blocks in topological flow order).",
                })),
                ("output", json!({
                    "type": "string",
                    "description": "Where to write the table: .md, .svg, .png or .pdf.",
                })),
            ]),
            "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": true, "openWorldHint": false },
        }),
        json!({
            "name": "refs",
            "title": "Find where a name is used",
            "description": "Lists every place in a project that uses a name, compared as the project's links compare names (letters and digits, case aside, so `Door control` is `DoorControl`). For a diagram of that name: where it says its name (`diagram`), the scenarios' participants that play its state machine (`participant`), the states of other machines that open it (`link`), the traces of it (`trace`). For a state or an event of a state machine: the lines that declare the state or lead into or out of it (`state`), the transitions the event fires (`event`), the messages that send it to a participant playing the machine (`message`), the traces (`trace`). Each use has its file, line (one-based), kind, the machine a state or event belongs to, and the line's text. Use it before renaming or removing a diagram, a state or an event.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "The name of a diagram, a state or an event.",
                    },
                    "machine": {
                        "type": "string",
                        "description": "Only this state machine's own name, states and events.",
                    },
                    "project": {
                        "type": "string",
                        "description": "The project folder, relative to the folder the server was started in; by default the project that folder is in, else the folder itself.",
                    },
                },
                "required": ["name"],
                "additionalProperties": false,
            },
            "annotations": reading,
        }),
        json!({
            "name": "inspect",
            "title": "Inspect a diagram",
            "description": "Tells the language and kind of a diagram, its findings (as `lint`), its outline, and whether Omaspec draws it itself or leaves it to mmdr or the Java PlantUML, and why. A state machine comes with its states and transitions (`machine`: from, to, events, guard, action, line), a sequence diagram with its participants, messages and notes (`scenario`: from, to, text, reply, the groups it is in, line).",
            "inputSchema": schema(&[
                ("path", path.clone()),
                ("code", code.clone()),
                ("lang", lang.clone()),
                ("project", project.clone()),
                ("require_declared", json!({
                    "type": "boolean",
                    "description": "Report nodes, participants, states, classes, entities and blocks referenced in an edge, message or note without an explicit declaration (also honored when `[lint] require-declared = true` is set in `omaspec-project.toml`).",
                })),
            ]),
            "annotations": reading,
        }),
        json!({
            "name": "outline",
            "title": "Outline a diagram",
            "description": "The structure of a diagram: participants, states, groups, notes and the like, each with its line and depth.",
            "inputSchema": schema(&[
                ("path", path.clone()),
                ("code", code.clone()),
                ("lang", lang.clone()),
            ]),
            "annotations": reading,
        }),
        json!({
            "name": "diff",
            "title": "Compare two versions",
            "description": "Tells what changed in the behavior between two versions of a diagram, also between PlantUML and Mermaid: for a state machine its states (new, removed, moved, of another kind) and transitions (new, removed, another target, other events, guard or action); for a sequence diagram its participants, messages and blocks; then what the specification checks find now, or no longer. Layout, colors and notes do not count. The new version is `path` or `code`; the old one `old_path`, `old_code`, or `rev`, a git revision of `path` (HEAD when nothing else is given). Lines are one-based, each in its own version. With `output`, a state machine's changes are also drawn over its new version (.svg, .png or .pdf): what came in green, what changed in amber, a transition that went dashed in red, its label struck through; when they cannot be drawn (no state machine), `image_error` says why and the changes are still listed.",
            "inputSchema": schema(&[
                ("path", json!({
                    "type": "string",
                    "description": "The new version: a diagram file, relative to the folder the server was started in.",
                })),
                ("code", json!({
                    "type": "string",
                    "description": "The new version's text, instead of `path`.",
                })),
                ("old_path", json!({
                    "type": "string",
                    "description": "The old version: a diagram file.",
                })),
                ("old_code", json!({
                    "type": "string",
                    "description": "The old version's text.",
                })),
                ("rev", json!({
                    "type": "string",
                    "description": "The git revision of `path` that is the old version, such as HEAD or HEAD~2.",
                })),
                ("output", json!({
                    "type": "string",
                    "description": "Where to write the new state machine with its changes drawn over it.",
                })),
                ("markdown", json!({
                    "type": "boolean",
                    "description": "Also give the changes as Markdown in `markdown`, for the description of a pull request: listed with their lines, a state machine that changed drawn as Mermaid below them, what came in green, what changed in amber.",
                })),
                ("lang", lang.clone()),
                ("project", project.clone()),
            ]),
            "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": true, "openWorldHint": false },
        }),
        json!({
            "name": "convert",
            "title": "Convert to the other language",
            "description": "Writes a state machine or a sequence diagram in the other language: PlantUML as Mermaid, Mermaid as PlantUML. It goes through what the diagram means and reads the result back: the states, transitions, participants and messages must come out the same, or nothing is written. Behavior the other language cannot say (a history state, a ref, a message from the edge in Mermaid) refuses with its line. Looks it cannot say (colors, note places, directions, shapes) are left out and listed as notices. Gives the new text back, or writes it to `output`.",
            "inputSchema": schema(&[
                ("path", path.clone()),
                ("code", code.clone()),
                ("lang", json!({
                    "type": "string",
                    "enum": ["plantuml", "mermaid"],
                    "description": "The language the diagram is written in; detected if left out. It is converted to the other one.",
                })),
                ("output", json!({
                    "type": "string",
                    "description": "Write the converted diagram to this file; it is replaced if it exists.",
                })),
            ]),
            "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": true, "openWorldHint": false },
        }),
        json!({
            "name": "format",
            "title": "Format a diagram",
            "description": "Re-indents a diagram: two spaces per block, line breaks kept. Gives the formatted text back; with `write`, rewrites the file instead.",
            "inputSchema": schema(&[
                ("path", path.clone()),
                ("code", code.clone()),
                ("lang", lang.clone()),
                ("write", json!({
                    "type": "boolean",
                    "description": "Rewrite the file at `path` in place.",
                })),
            ]),
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false },
        }),
        json!({
            "name": "render",
            "title": "Render a diagram",
            "description": "Draws a diagram. Without `output`, the picture comes back: a PNG to look at (the default), or the SVG's text. With `output`, it is written to that file instead, in the format its extension names (svg, png, jpeg, pdf, md, zip, html, txt); SVG and PNG files carry the diagram's source. An HTML file is a presentation: one page that plays a state machine by its options or a scenario message by message, with the arrow keys, in a browser and offline. As text (`format: text`, or a .txt output), a state machine or a sequence diagram comes back as its behavior, one fact a line: states, transitions and findings sorted, messages in order. A project's `omaspec-project.toml` as `path` draws the project's map, which is made from its diagrams: each a tile with its picture, and arrows for what plays, opens and includes what. A diagram with an error comes back as an error with its line. In a Markdown document, `diagram` picks one of its `plantuml` and `mermaid` blocks; an image written stores that diagram's source.",
            "inputSchema": schema(&[
                ("path", path),
                ("code", code),
                ("lang", lang),
                ("project", json!({
                    "type": "string",
                    "description": "The folder `!include` may read from; by default the project the file is in, else its own folder.",
                })),
                ("output", json!({
                    "type": "string",
                    "description": "Write the picture to this file; it is replaced if it exists.",
                })),
                ("format", json!({
                    "type": "string",
                    "enum": ["svg", "png", "jpeg", "pdf", "markdown", "zip", "html", "text"],
                    "description": "The format; by default the output's extension, else PNG to look at. text: a state machine's or sequence diagram's behavior, one fact a line.",
                })),
                ("scale", json!({
                    "type": "number",
                    "exclusiveMinimum": 0,
                    "maximum": 16,
                    "description": "PNG and JPEG pixels per diagram unit; 1 for a picture to look at, 2 for a file, by default.",
                })),
                ("source", json!({
                    "type": "boolean",
                    "description": "Store the diagram's source in an SVG or PNG file (the default), so it can be opened again.",
                })),
                ("diagram", json!({
                    "type": "integer",
                    "minimum": 1,
                    "description": "In a Markdown document, which of its `plantuml` and `mermaid` blocks to draw: 1 for the first. Needed when it has more than one.",
                })),
                ("look", json!({
                    "type": "string",
                    "enum": ["plain", "omarchy", "light", "dark", "auto", "file"],
                    "description": "Draw in a look instead of the file's own colors, laid over as the editor lays the Omarchy theme over; the file and the stored source stay as written. plain: black lines; omarchy: the active theme; light, dark: Omaspec's palettes; auto: one SVG, dark under a dark color scheme (SVG only); file: the file's own colors. Without it, a diagram of a project that pins a look (`[look]` in omaspec-project.toml) is drawn in that.",
                })),
                ("fold", json!({
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Containers to fold to their box, as the editor folds them: a composite state, a package or a subgraph, by name. The box says what it holds in numbers and its lines end on it; the stored source stays as written. A name the diagram does not hold is an error that lists the containers it has. Not with text, a presentation or a project's map.",
                })),
            ]),
            "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": true, "openWorldHint": false },
        }),
    ]
}

fn schema(properties: &[(&str, Value)]) -> Value {
    let properties: Map<String, Value> = properties
        .iter()
        .map(|(name, property)| ((*name).to_owned(), property.clone()))
        .collect();
    json!({ "type": "object", "properties": properties, "additionalProperties": false })
}

/// The tools and what they keep between calls.
pub struct Tools {
    renderer: Renderer,
    /// The folder the server runs in: no tool reads or writes outside it.
    root: PathBuf,
}

impl Default for Tools {
    /// The tools confined to the folder the server runs in.
    fn default() -> Self {
        Tools::with_root(PathBuf::new())
    }
}

impl Tools {
    /// The tools confined to the folder `root`; an empty `root` is the
    /// current folder, and a relative path stays relative in what the
    /// tools tell, as the agent wrote it.
    pub fn with_root(root: PathBuf) -> Self {
        Tools {
            renderer: Renderer::new(&render_config()),
            root,
        }
    }
}

impl Tools {
    /// Calls the tool `name`, which [`exists`].
    pub fn call(&mut self, name: &str, arguments: &Map<String, Value>) -> Result<Answer> {
        let definition = definitions()
            .into_iter()
            .find(|d| d["name"] == name)
            .with_context(|| format!("no tool {name}"))?;
        let known = definition["inputSchema"]["properties"]
            .as_object()
            .context("a tool without arguments")?;
        if let Some(unknown) = arguments.keys().find(|key| !known.contains_key(*key)) {
            let names: Vec<&str> = known.keys().map(String::as_str).collect();
            bail!("no argument `{unknown}`; {name} takes {}", names.join(", "));
        }
        let args = Args {
            map: arguments,
            root: &self.root,
        };
        match name {
            "lint" => lint(&args),
            "trace" => trace(&args),
            "coverage" => coverage(&args),
            "matrix" => matrix(&args),
            "refs" => refs(&args),
            "inspect" => inspect(&args),
            "outline" => outline(&args),
            "diff" => diff(&args),
            "convert" => convert(&args),
            "format" => format(&args),
            "render" => Self::render(&mut self.renderer, &args),
            _ => bail!("no tool {name}"),
        }
    }

    fn render(renderer: &mut Renderer, args: &Args) -> Result<Answer> {
        let input = diagram(args)?;
        let project = args.project_of(input.path.as_deref())?;
        let pieces = crate::document::pieces(&input, args.lang()?);
        let piece = match (
            crate::document::is_document(&input),
            args.number("diagram")?,
        ) {
            (true, Some(n)) => {
                let at = (n.fract() == 0.0 && n >= 1.0).then(|| n as usize - 1);
                at.and_then(|at| pieces.get(at)).with_context(|| {
                    format!(
                        "`diagram` is from 1 to {}, the document's diagrams",
                        pieces.len()
                    )
                })?
            }
            (true, None) => match pieces.as_slice() {
                [one] => one,
                [] => bail!("the document has no `plantuml` or `mermaid` block"),
                more => bail!(
                    "the document has {} diagrams; give `diagram`, 1 for the first",
                    more.len()
                ),
            },
            (false, Some(_)) => bail!("`diagram` picks a diagram of a Markdown document"),
            (false, None) => &pieces[0],
        };
        let lang = piece.language;
        let output = args.path("output")?;
        let txt = output
            .as_deref()
            .and_then(std::path::Path::extension)
            .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"));
        let folds: Vec<String> = match args.map.get("fold") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => {
                let mut names: Vec<String> = Vec::new();
                for item in items {
                    let Value::String(name) = item else {
                        bail!("`fold` must be a list of names");
                    };
                    let name = name.trim();
                    ensure!(!name.is_empty(), "`fold` names an empty container");
                    if !names.iter().any(|n| n == name) {
                        names.push(name.to_owned());
                    }
                }
                names
            }
            Some(_) => bail!("`fold` must be a list of names"),
        };
        if txt || args.text("format")? == Some("text") {
            ensure!(
                folds.is_empty(),
                "`fold` folds a picture's containers; text is the whole behavior"
            );
            return Self::render_text(&input, piece, output);
        }
        let format = match args.text("format")? {
            Some(name) => Some(Format::from_extension(name).with_context(|| {
                format!("no format `{name}`; take svg, png, jpeg, pdf, markdown, zip, html or text")
            })?),
            None => None,
        };
        let scale = args
            .number("scale")?
            .unwrap_or(if output.is_some() { 2.0 } else { 1.0 }) as f32;
        ensure!(
            scale > 0.0 && scale <= 16.0,
            "`scale` must be more than 0 and at most 16"
        );
        let look = match args.text("look")? {
            Some(name) => Some(Look::from_name(name).with_context(|| {
                format!("no look `{name}`; take plain, omarchy, light, dark, auto or file")
            })?),
            None => None,
        };
        // The format the picture comes out in.
        let shown = format
            .or_else(|| Format::from_extension(output.as_ref()?.extension()?.to_str()?))
            .unwrap_or(if output.is_some() {
                Format::Svg
            } else {
                Format::Png
            });
        ensure!(
            look != Some(Look::Auto) || shown == Format::Svg,
            "the look auto makes an SVG, which a viewer turns dark with its own scheme; ask for `format: svg`, or take light or dark"
        );
        ensure!(
            folds.is_empty() || shown != Format::Html,
            "`fold` folds a picture; a presentation plays the whole machine"
        );
        let place = input
            .path
            .as_deref()
            .and_then(|path| place_in(path, project));
        // `look`, else the one its project pins; a picture without color
        // schemes takes auto's light one.
        let skin =
            crate::look::skin_for(look, place.as_ref().map(|p| p.root.as_path()))?.map(|skin| {
                if shown == Format::Svg {
                    skin
                } else {
                    skin.without_schemes()
                }
            });
        // A project's file is drawn as the project's map, which is made
        // from its diagrams (docs/adr/0026).
        let mut maps = crate::specs::Maps::default();
        let map_root = input.path.as_deref().and_then(crate::look::map_root);
        let is_map = map_root.is_some();
        ensure!(
            folds.is_empty() || !is_map,
            "`fold` folds a diagram's containers; a project's map is drawn whole"
        );
        let drawn = match map_root {
            Some(root) => crate::look::render_map(&mut maps, renderer, &root, "", skin.as_ref())
                .map(|rendered| (rendered, crate::folds::Folded::default())),
            None => crate::folds::render(
                &mut maps,
                renderer,
                &piece.code,
                lang,
                input.path.as_deref(),
                place.as_ref(),
                skin.as_ref(),
                &folds,
            ),
        };
        let (rendered, folded) = match drawn {
            Ok((rendered, folded)) => {
                if let Some(name) = crate::folds::first_unheld(&folds, &folded.held) {
                    bail!(crate::folds::not_held_in(name, &folded));
                }
                (rendered, folded.held)
            }
            Err(err) => {
                let (line, engine, message) = failure(&err);
                let line = line.map(|l| piece.line(l - 1) + 1);
                let mut answer = Answer::data(json!({
                    "line": line,
                    "engine": engine,
                    "message": message,
                }));
                answer.is_error = true;
                return Ok(answer);
            }
        };
        let mut report = json!({
            "engine": rendered.engine.name(),
            "elapsed_ms": millis(rendered.elapsed),
        });
        if !folded.is_empty() {
            report["folded"] = json!(folded);
        }
        if let Some(fence) = &rendered.fence {
            report["fence"] = json!(fence);
        }
        let Some(dest) = output else {
            let format = format.unwrap_or(Format::Png);
            report["format"] = json!(format.extension());
            // The picture is for the agent to look at; the source is no
            // use to it there.
            let options = export::Options {
                scale,
                source: None,
                links: &[],
                up: 0,
                play: None,
                outline: false,
            };
            let picture = match format {
                Format::Png | Format::Jpeg => {
                    // The agent reads this image; keep it small enough to
                    // send, whatever the scale asks.
                    let size = export::parse(&rendered.svg)?.size();
                    let pixels = (f64::from(size.width()) * f64::from(scale)).ceil()
                        * (f64::from(size.height()) * f64::from(scale)).ceil();
                    ensure!(
                        pixels <= MAX_LOOK_PIXELS,
                        "the picture is {pixels:.0} pixels; use a smaller `scale`, or `output` to write a file"
                    );
                    let bytes = export::export(&rendered.svg, format, &options)?;
                    json!({
                        "type": "image",
                        "data": base64::engine::general_purpose::STANDARD.encode(bytes),
                        "mimeType": format.mime(),
                    })
                }
                Format::Svg => text(&rendered.svg),
                _ => bail!("`{}` needs `output`, the file to write", format.extension()),
            };
            let mut answer = Answer::data(report);
            answer.content.insert(0, picture);
            return Ok(answer);
        };
        let format = format
            .or_else(|| Format::from_extension(dest.extension()?.to_str()?))
            .unwrap_or(Format::Svg);
        if let Some(path) = &input.path {
            ensure!(
                std::path::absolute(path)? != std::path::absolute(&dest)?,
                "{} would overwrite the diagram itself",
                dest.display()
            );
        }
        // Each tile or state that opens a diagram links to its export.
        let own = place
            .as_ref()
            .zip(input.path.as_deref())
            .and_then(|(place, path)| crate::specs::path_in(&place.root, path));
        let up = own.as_deref().map_or(0, crate::specs::depth);
        let links = own.map_or_else(Vec::new, |own| {
            crate::specs::export_links(&rendered.links, &own, false)
        });
        let source_name = piece.source_name();
        // A presentation plays the text, whose lines the map's are with a
        // look or without; a project's map plays nothing.
        let played = (format == Format::Html && !is_map).then_some(&*piece.code);
        let (paper, accent) = crate::look::stage(skin.as_ref());
        let options = export::Options {
            outline: false,
            scale,
            // A map has no source of its own: it is made from the project.
            source: (args.flag("source")?.unwrap_or(true) && !is_map).then(|| export::Source {
                code: &piece.code,
                language: lang,
                file: source_name.as_deref(),
                folds: &folded,
            }),
            links: &links,
            up,
            play: (format == Format::Html).then(|| export::Play {
                map: &rendered.map,
                code: played.map(|text| (text, lang)),
                paper,
                accent,
            }),
        };
        let bytes = export::export(&rendered.svg, format, &options)?;
        write_atomic(&dest, &bytes)?;
        report["format"] = json!(format.extension());
        report["output"] = json!(dest.display().to_string());
        Ok(Answer::data(report))
    }

    /// `render` as text: the behavior of a state machine or a sequence
    /// diagram, one fact a line, back to the agent or into `output`.
    fn render_text(
        input: &Input,
        piece: &crate::document::Piece,
        output: Option<std::path::PathBuf>,
    ) -> Result<Answer> {
        let said = crate::render_command::as_text(&piece.code, piece.language)
            .map_err(|why| anyhow::anyhow!(why))?;
        let Some(dest) = output else {
            let mut answer = Answer::data(json!({ "format": "text" }));
            answer.content.insert(0, text(&said));
            return Ok(answer);
        };
        if let Some(path) = &input.path {
            ensure!(
                std::path::absolute(path)? != std::path::absolute(&dest)?,
                "{} would overwrite the diagram itself",
                dest.display()
            );
        }
        write_atomic(&dest, said.as_bytes())?;
        Ok(Answer::data(json!({
            "format": "text",
            "output": dest.display().to_string(),
        })))
    }
}

/// A call's arguments, read with the type each one must have. `root` is
/// the folder the server runs in; a path argument is resolved against it
/// and may not leave it.
struct Args<'a> {
    map: &'a Map<String, Value>,
    root: &'a Path,
}

impl Args<'_> {
    fn text(&self, key: &str) -> Result<Option<&str>> {
        match self.map.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            Some(_) => bail!("`{key}` must be a string"),
        }
    }

    /// A path argument, resolved against the folder the server runs in and
    /// kept inside it.
    fn path(&self, key: &str) -> Result<Option<PathBuf>> {
        match self.text(key)? {
            None => Ok(None),
            Some(text) => Ok(Some(confine(self.root, Path::new(text))?)),
        }
    }

    /// The project folder a call works in: `project` when it gives one,
    /// else `found` (the project a diagram or folder is in), but never more
    /// than the folder the server runs in, which it reads nothing outside.
    fn project_or(&self, found: Option<PathBuf>) -> Result<Option<PathBuf>> {
        if let Some(project) = self.path("project")? {
            return Ok(Some(project));
        }
        let Some(found) = found else {
            return Ok(None);
        };
        let base = server_folder(self.root)?;
        let real = found.canonicalize().unwrap_or_else(|_| found.clone());
        Ok(Some(if real.starts_with(&base) { found } else { base }))
    }

    /// The project folder of the diagram at `path`, as [`Self::project_or`].
    fn project_of(&self, path: Option<&Path>) -> Result<Option<PathBuf>> {
        self.project_or(crate::specs::root_of(path, None))
    }

    fn flag(&self, key: &str) -> Result<Option<bool>> {
        match self.map.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Bool(flag)) => Ok(Some(*flag)),
            Some(_) => bail!("`{key}` must be true or false"),
        }
    }

    fn number(&self, key: &str) -> Result<Option<f64>> {
        match self.map.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Number(n)) => Ok(n.as_f64()),
            Some(_) => bail!("`{key}` must be a number"),
        }
    }

    fn lang(&self) -> Result<Option<Language>> {
        Ok(match self.text("lang")? {
            None => None,
            Some(lang) if lang.eq_ignore_ascii_case("plantuml") => Some(Language::PlantUml),
            Some(lang) if lang.eq_ignore_ascii_case("mermaid") => Some(Language::Mermaid),
            Some(lang) => bail!("`lang` is plantuml or mermaid, not {lang}"),
        })
    }
}

/// `path`, resolved against the folder `root` the server runs in and kept
/// inside it. A path that leaves the folder, leads through a hidden folder,
/// or is a symbolic link out of it is refused, so a tool cannot read
/// `~/.ssh/id_ed25519` or write `~/.bashrc`. Works for a file that does not
/// exist yet (an output), whose folder must still be inside `root`. The
/// path comes back as written, joined to `root`.
fn confine(root: &Path, path: &Path) -> Result<PathBuf> {
    let base = server_folder(root)?;
    let joined = base.join(path);
    let name = joined
        .file_name()
        .with_context(|| format!("`{}` is not a file", path.display()))?;
    let parent = joined.parent().unwrap_or(&base);
    let parent = parent
        .canonicalize()
        .map_err(|_| anyhow::anyhow!("`{}` is not in a folder that exists", path.display()))?;
    let full = parent.join(name);
    // Follow it if it is there (including a dangling symbolic link, which
    // must not slip through as a missing output file).
    let real = match std::fs::symlink_metadata(&full) {
        Ok(_) => full.canonicalize().map_err(|_| {
            anyhow::anyhow!(
                "`{}` is outside the folder the server runs in",
                path.display()
            )
        })?,
        Err(_) => full.clone(),
    };
    let inside = real.strip_prefix(&base).map_err(|_| {
        anyhow::anyhow!(
            "`{}` is outside the folder the server runs in",
            path.display()
        )
    })?;
    if inside
        .components()
        .any(|c| matches!(c, Component::Normal(n) if n.to_string_lossy().starts_with('.')))
    {
        bail!("`{}` is hidden or in a hidden folder", path.display());
    }
    Ok(root.join(path))
}

/// The folder the server runs in, `root` or else the current one, with
/// its links followed.
fn server_folder(root: &Path) -> Result<PathBuf> {
    let base = if root.as_os_str().is_empty() {
        std::env::current_dir().context("no current folder")?
    } else {
        root.to_path_buf()
    };
    Ok(base.canonicalize().unwrap_or(base))
}

/// Where the diagram at `path` lives, with `project` as its project folder
/// when the diagram is inside it, else the diagram's own folder.
fn place_in(path: &Path, project: Option<PathBuf>) -> Option<Place> {
    let place = Place::of(path, None)?;
    let Some(project) = project.and_then(|p| std::path::absolute(p).ok()) else {
        return Some(place);
    };
    let root = if place.dir.starts_with(&project) {
        project
    } else {
        place.dir.clone()
    };
    Some(Place { root, ..place })
}

/// The diagram a call names, by `path` or by `code`.
fn diagram(args: &Args) -> Result<Input> {
    match (args.path("path")?, args.text("code")?) {
        (Some(path), None) => read_input(Some(&path)),
        (None, Some(code)) => {
            ensure!(code.len() as u64 <= MAX_SOURCE, "`code` larger than 16 MB");
            Ok(Input {
                path: None,
                text: code.to_owned(),
            })
        }
        (Some(_), Some(_)) => bail!("give `path` or `code`, not both"),
        (None, None) => bail!("give the diagram as `path` (a file) or `code` (its text)"),
    }
}

/// The name findings carry: the file as given, or `<code>`.
fn name(input: &Input) -> String {
    input
        .path
        .as_ref()
        .map_or_else(|| "<code>".into(), |path| path.display().to_string())
}

/// Findings of several files, with how many are errors and warnings.
fn findings(all: &[(String, Vec<Finding>)]) -> Result<Value> {
    let count = |severity| {
        all.iter()
            .flat_map(|(_, findings)| findings)
            .filter(|f| f.severity == severity)
            .count()
    };
    let reported: Vec<_> = all
        .iter()
        .flat_map(|(file, findings)| reported(file, findings))
        .collect();
    Ok(json!({
        "errors": count(Severity::Error),
        "warnings": count(Severity::Warning),
        "findings": serde_json::to_value(reported)?,
    }))
}

fn lint(args: &Args) -> Result<Answer> {
    let lang = args.lang()?;
    let options = omaspec_core::lint::Options {
        require_declared: args.flag("require_declared")?.unwrap_or(false),
    };
    let mut folder = None;
    let inputs = match args.path("path")? {
        Some(dir) if dir.is_dir() => {
            ensure!(
                args.text("code")?.is_none(),
                "give `path` or `code`, not both"
            );
            // A folder is its diagrams' project, or in the project they
            // are in.
            let root = omaspec_render::project_root(&dir).unwrap_or_else(|| dir.clone());
            folder = args.project_or(Some(root))?;
            let mut files = scan_for(&dir, |name| {
                omaspec_core::Language::from_file_name(name).is_some()
                    || omaspec_core::markdown::is_markdown(name)
            });
            files.sort();
            files
                .iter()
                .map(|file| read_input(Some(&dir.join(file))))
                .collect::<Result<Vec<_>>>()?
        }
        _ => vec![diagram(args)?],
    };
    let mut projects = Projects::default();
    let mut all = Vec::new();
    for input in &inputs {
        let project = match &folder {
            Some(folder) => Some(folder.clone()),
            None => args.project_of(input.path.as_deref())?,
        };
        let found = projects.findings_with(input, lang, project.as_deref(), options);
        all.push((name(input), found));
    }
    let mut data = findings(&all)?;
    data["files"] = json!(inputs.len());
    Ok(Answer::data(data))
}

fn trace(args: &Args) -> Result<Answer> {
    let input = diagram(args)?;
    let project = args.project_of(input.path.as_deref())?;
    let mut projects = Projects::default();
    let specs = projects.of(input.path.as_deref(), project.as_deref());
    let found = omaspec_model::check_trace(&input.text, specs);
    let mut data = findings(&[(name(&input), found)])?;
    data["machines"] = json!(specs.len());
    if args.flag("timing")?.unwrap_or(false) {
        let title = input
            .path
            .as_deref()
            .and_then(|path| path.file_stem())
            .map_or_else(
                || "trace".into(),
                |stem| stem.to_string_lossy().into_owned(),
            );
        data["timing"] = json!(crate::trace_timing::timing(&input.text, &title, specs));
    }
    Ok(Answer::data(data))
}

fn coverage(args: &Args) -> Result<Answer> {
    let file = args
        .path("path")?
        .context("give the state machine's `path`")?;
    let traces: Vec<PathBuf> = match args.map.get("traces") {
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::String(text) => confine(args.root, Path::new(text)),
                _ => bail!("`traces` must be a list of paths"),
            })
            .collect::<Result<_>>()?,
        _ => bail!("give the `traces`, a list of paths"),
    };
    let min = match args.map.get("min") {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => n.as_f64().map(|n| n as f32),
        Some(_) => bail!("`min` must be a number"),
    };
    let output = args.path("output")?;
    let report = crate::coverage_command::measure(&crate::coverage_command::Args {
        file: &file,
        traces: &traces,
        output: output.as_deref(),
        json: true,
        min,
        river: false,
    })?;
    Ok(Answer::data(serde_json::to_value(report)?))
}

fn matrix(args: &Args) -> Result<Answer> {
    let input = diagram(args)?;
    let lang = language(&input, args.lang()?);
    let order = match args.text("order")? {
        None => omaspec_model::DsmOrder::Source,
        Some(raw) => omaspec_model::DsmOrder::parse(raw)
            .with_context(|| format!("`order` must be `source`, `group` or `flow`, not `{raw}`"))?,
    };
    if let Some(m) = omaspec_model::Machine::read(&input.text, lang) {
        let table = omaspec_model::matrix(&m);
        let mut data = crate::matrix_command::report(&m, &table);
        data["markdown"] = json!(table.markdown(&m));
        if let Some(output) = args.path("output")? {
            crate::matrix_command::write(
                &m,
                &table,
                (&input.text, lang),
                input.path.as_deref(),
                &output,
                crate::matrix_command::Options::default(),
            )?;
            data["output"] = json!(output.display().to_string());
        }
        return Ok(Answer::data(data));
    }

    let place = input
        .path
        .as_deref()
        .and_then(|p| omaspec_render::Place::of(p, None));
    let graph = omaspec_render::read_dsm(&input.text, lang, place.as_ref())
        .map_err(|err| anyhow::anyhow!("{err}"))?
        .context("this is no state machine, flowchart or structure diagram Omaspec reads, so it has no matrix")?;
    let dsm = omaspec_model::Dsm::of(&graph, order);
    let mut data = dsm.report();
    data["markdown"] = json!(dsm.markdown());
    if let Some(output) = args.path("output")? {
        crate::matrix_command::write_dsm(
            &dsm,
            (&input.text, lang),
            input.path.as_deref(),
            place.as_ref(),
            &output,
            crate::matrix_command::Options::default(),
        )?;
        data["output"] = json!(output.display().to_string());
    }
    Ok(Answer::data(data))
}

fn refs(args: &Args) -> Result<Answer> {
    let name = args.text("name")?.context("give the `name` to look for")?;
    let here = server_folder(args.root)?;
    let found = omaspec_render::project_root(&here).unwrap_or(here);
    let root = args.project_or(Some(found))?.context("no project folder")?;
    let uses = crate::names::refs_in(&root, name, args.text("machine")?)?;
    let all: Vec<Value> = uses.iter().map(crate::names::ref_json).collect();
    Ok(Answer::data(json!({ "name": name, "uses": all })))
}

fn inspect(args: &Args) -> Result<Answer> {
    let input = diagram(args)?;
    let project = args.project_of(input.path.as_deref())?;
    let specs = Projects::default()
        .of(input.path.as_deref(), project.as_deref())
        .clone();
    let mut options = crate::specs::root_of(input.path.as_deref(), project.as_deref())
        .map(|root| crate::project::lint_options(&root))
        .unwrap_or_default();
    if args.flag("require_declared")?.unwrap_or(false) {
        options.require_declared = true;
    }
    if crate::document::is_document(&input) {
        let pieces = crate::document::pieces(&input, None);
        let found: Vec<_> = pieces.iter().map(|p| p.findings(&specs, options)).collect();
        let document = crate::document::inspect_document(&input, &pieces, &found);
        return Ok(Answer::data(serde_json::to_value(document)?));
    }
    let lang = language(&input, args.lang()?);
    let found = crate::document::findings_of(&input.text, lang, &specs, options);
    let inspection = inspection(&name(&input), &input.text, lang, &found);
    Ok(Answer::data(serde_json::to_value(inspection)?))
}

fn outline(args: &Args) -> Result<Answer> {
    let input = diagram(args)?;
    let lang = args.lang()?;
    let entries = one_based(&crate::document::outline(&input, lang));
    // A document's diagrams each have their own language.
    let language = (!crate::document::is_document(&input)).then(|| language(&input, lang));
    let cut = crate::commands::outline_cut(&entries);
    let mut answer = json!({
        "language": language,
        "outline": serde_json::to_value(entries)?,
    });
    if cut {
        answer["cut"] = json!(true);
    }
    Ok(Answer::data(answer))
}

fn diff(args: &Args) -> Result<Answer> {
    let lang = args.lang()?;
    let new = diagram(args)?;
    crate::document::one_diagram(&new, "diff")?;
    let project = args.project_of(new.path.as_deref())?;
    let (old, old_name) = match (
        args.path("old_path")?,
        args.text("old_code")?,
        args.text("rev")?,
    ) {
        (Some(path), None, None) => {
            let input = read_input(Some(&path))?;
            (input, path.display().to_string())
        }
        (None, Some(code), None) => {
            ensure!(
                code.len() as u64 <= MAX_SOURCE,
                "`old_code` larger than 16 MB"
            );
            let input = Input {
                path: None,
                text: code.to_owned(),
            };
            (input, "<old code>".to_owned())
        }
        (None, None, rev) => {
            let path = new
                .path
                .as_deref()
                .context("give the old version as `old_path`, `old_code` or `rev`")?;
            let (old, name, _) = versions(None, path, Some(rev.unwrap_or("HEAD")))?;
            (old, name)
        }
        _ => bail!("give one old version: `old_path`, `old_code` or `rev`"),
    };
    let specs = Projects::default()
        .of(new.path.as_deref(), project.as_deref())
        .clone();
    let changes = omaspec_model::diff(
        &old.text,
        language(&old, lang),
        &new.text,
        language(&new, lang),
        &specs,
    )
    .map_err(|reason| anyhow::anyhow!(reason))?;
    let output = args.path("output")?;
    let mut data = json!({
        "same": changes.is_empty(),
        "changes": serde_json::to_value(reported_changes(&old_name, &name(&new), &changes))?,
    });
    // As a pull request's description says it (docs/ci/).
    if args.flag("markdown")?.unwrap_or(false) {
        let new_name = name(&new);
        let picture = crate::diff_markdown::picture(
            Some((&old.text, language(&old, lang))),
            (&new.text, language(&new, lang)),
            &changes,
        );
        let sections: Vec<crate::diff_markdown::Section> = (!changes.is_empty())
            .then(|| crate::diff_markdown::Section {
                old: &old_name,
                new: &new_name,
                changes: &changes,
                picture,
            })
            .into_iter()
            .collect();
        data["markdown"] = json!(crate::diff_markdown::comment(
            &format!("from {old_name}"),
            &sections
        ));
    }
    // The changes are listed whether or not they can be drawn.
    if let Some(output) = output {
        match crate::diff_picture::draw(
            (&old.text, language(&old, lang)),
            (&new.text, language(&new, lang)),
            new.path.as_deref(),
            &changes,
            &output,
        ) {
            Ok(()) => data["image"] = json!(output.display().to_string()),
            Err(err) => data["image_error"] = json!(format!("{err:#}")),
        }
    }
    Ok(Answer::data(data))
}

fn convert(args: &Args) -> Result<Answer> {
    let input = diagram(args)?;
    crate::document::one_diagram(&input, "convert")?;
    let from = language(&input, args.lang()?);
    let to = other(from);
    let output = args.path("output")?;
    let converted = match omaspec_model::convert(&input.text, from, to) {
        Ok(converted) => converted,
        Err(refused) => {
            let mut answer = Answer::data(json!({
                "line": refused.line.map(|l| l + 1),
                "reason": refused.reason,
            }));
            answer.is_error = true;
            return Ok(answer);
        }
    };
    let notices: Vec<Value> = converted
        .notices
        .iter()
        .map(|n| json!({ "line": n.line.map(|l| l + 1), "message": n.message }))
        .collect();
    let Some(dest) = output else {
        return Ok(Answer::data(json!({
            "language": to,
            "code": converted.code,
            "notices": notices,
        })));
    };
    if let Some(path) = &input.path {
        ensure!(
            std::path::absolute(path)? != std::path::absolute(&dest)?,
            "{} would overwrite the diagram itself",
            dest.display()
        );
    }
    write_atomic(&dest, converted.code.as_bytes())?;
    Ok(Answer::data(json!({
        "language": to,
        "output": dest.display().to_string(),
        "notices": notices,
    })))
}

fn format(args: &Args) -> Result<Answer> {
    let input = diagram(args)?;
    let formatted =
        crate::document::formatted(&input, args.lang()?, crate::commands::Also::default());
    let changed = formatted != input.text;
    if !args.flag("write")?.unwrap_or(false) {
        return Ok(Answer::data(json!({
            "changed": changed,
            "formatted": formatted,
        })));
    }
    let path: &Path = input.path.as_deref().context("`write` needs `path`")?;
    if changed {
        write_atomic(path, formatted.as_bytes())?;
    }
    Ok(Answer::data(
        json!({ "changed": changed, "written": changed }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(tool: &str, arguments: Value) -> Value {
        // The scratch folders are under the system temp folder; root the
        // tools there, as the server is rooted in the folder it runs in.
        call_in(std::env::temp_dir(), tool, arguments)
    }

    fn call_in(root: PathBuf, tool: &str, arguments: Value) -> Value {
        let Value::Object(arguments) = arguments else {
            panic!("arguments")
        };
        match Tools::with_root(root).call(tool, &arguments) {
            Ok(answer) => answer.into_json(),
            Err(err) => Answer::failed(&format!("{err:#}")).into_json(),
        }
    }

    /// A fresh folder for one test.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("omaspec-mcp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_project_reaches_no_further_than_the_servers_folder() {
        let dir = scratch("project");
        let orders = dir.join("orders");
        std::fs::create_dir_all(&orders).unwrap();
        std::fs::write(dir.join("omaspec-project.toml"), "name = \"Shop\"\n").unwrap();
        std::fs::write(
            dir.join("door.puml"),
            "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n",
        )
        .unwrap();
        std::fs::write(dir.join("secret.puml"), "participant Secret\n").unwrap();
        std::fs::write(
            orders.join("late.puml"),
            "@startuml\nUser -> Door : open\nUser -> Door : open\n@enduml\n",
        )
        .unwrap();
        std::fs::write(
            orders.join("with.puml"),
            "@startuml\n!include ../secret.puml\nUser -> Secret : hi\n@enduml\n",
        )
        .unwrap();
        let lint = |root: &Path, path: &str| {
            call_in(root.to_path_buf(), "lint", json!({ "path": path }))["structuredContent"]
                .to_string()
        };
        // The folder `!include` may read in.
        let include_root = |root: &Path, path: &str| {
            let map = Map::new();
            let args = Args { map: &map, root };
            let file = root.join(path);
            let project = args.project_of(Some(&file)).unwrap();
            place_in(&file, project).unwrap().root
        };
        // Started in the project's root, the server holds the scenario
        // against the door there, also for a whole folder, and the include
        // reads.
        assert!(lint(&dir, "orders/late.puml").contains("does not take open"));
        assert!(lint(&dir, "orders").contains("does not take open"));
        assert_eq!(include_root(&dir, "orders/with.puml"), dir);
        // Started in `orders`, it reads nothing above it: no door, no secret.
        assert!(!lint(&orders, "late.puml").contains("does not take open"));
        assert!(!lint(&orders, ".").contains("does not take open"));
        assert_eq!(include_root(&orders, "with.puml"), orders);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lint_checks_a_state_machine_given_as_code() {
        let result = call(
            "lint",
            json!({"code": "@startuml\n[*] --> Idle\nIdle --> Busy : go\nIdle --> Done : go\nLost --> Idle : back\n@enduml\n"}),
        );
        assert!(result.get("isError").is_none(), "{result}");
        let data = &result["structuredContent"];
        assert_eq!(data["files"], 1);
        assert!(data["errors"].as_u64().unwrap() >= 1, "{data}");
        let findings = data["findings"].as_array().unwrap();
        let lost = findings
            .iter()
            .find(|f| f["message"].as_str().unwrap().contains("Lost"))
            .unwrap();
        assert_eq!(lost["line"], 5);
        assert_eq!(lost["file"], "<code>");
        // The same JSON, as text, for clients that read no structure.
        let text: Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(&text, data);
    }

    #[test]
    fn lint_checks_a_folder_against_its_state_machines() {
        let dir = scratch("folder");
        std::fs::write(
            dir.join("door.puml"),
            "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("flows")).unwrap();
        std::fs::write(
            dir.join("flows/visit.puml"),
            "@startuml\nparticipant Door\nUser -> Door : open\nUser -> Door : kick\n@enduml\n",
        )
        .unwrap();
        let result = call("lint", json!({"path": dir.to_str().unwrap()}));
        let data = &result["structuredContent"];
        assert_eq!(data["files"], 2, "{result}");
        let kick = data["findings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["message"].as_str().unwrap().contains("kick"))
            .unwrap_or_else(|| panic!("{data}"));
        assert!(kick["file"].as_str().unwrap().ends_with("flows/visit.puml"));
        assert_eq!(kick["line"], 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trace_holds_lines_against_the_project() {
        let dir = scratch("trace");
        std::fs::write(
            dir.join("door.puml"),
            "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n",
        )
        .unwrap();
        let result = call(
            "trace",
            json!({
                "code": "{\"object\":\"door\",\"event\":\"open\"}\n{\"object\":\"door\",\"event\":\"open\"}\n",
                "project": dir.to_str().unwrap(),
                "timing": true,
            }),
        );
        let data = &result["structuredContent"];
        assert_eq!(data["machines"], 1, "{result}");
        assert_eq!(data["errors"], 1, "{data}");
        assert_eq!(data["findings"][0]["line"], 2);
        let timing = data["timing"].as_str().unwrap_or_else(|| panic!("{data}"));
        assert!(
            timing.contains("concise \"door\" as R0") && timing.contains("highlight 2 to"),
            "{timing}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn coverage_answers_the_hits_and_draws_them_when_asked() {
        let dir = scratch("coverage");
        std::fs::write(
            dir.join("door.puml"),
            "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("night.jsonl"),
            "{\"object\":\"door\",\"event\":\"open\"}\n",
        )
        .unwrap();
        let image = dir.join("door-cov.svg");
        let result = call(
            "coverage",
            json!({
                "path": dir.join("door.puml").to_str().unwrap(),
                "traces": [dir.join("night.jsonl").to_str().unwrap()],
                "output": image.to_str().unwrap(),
                "min": 90,
            }),
        );
        let data = &result["structuredContent"];
        assert_eq!(data["covered_transitions"], 2, "{result}");
        assert_eq!(data["total_transitions"], 3, "{data}");
        assert_eq!(data["passed"], false, "{data}");
        assert_eq!(data["transitions"][2]["hits"], 0, "{data}");
        assert!(std::fs::read_to_string(&image).unwrap().contains("open ×1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn matrix_draws_the_table_when_asked() {
        let dir = scratch("matrix");
        let image = dir.join("door-table.png");
        let result = call(
            "matrix",
            json!({
                "code": "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n",
                "output": image.to_str().unwrap(),
            }),
        );
        let data = &result["structuredContent"];
        assert_eq!(data["events"], json!(["open", "close"]), "{result}");
        let png = std::fs::read(&image).unwrap();
        assert!(png.starts_with(b"\x89PNG"), "a picture");
        // Markdown, as the command line writes it.
        let table = dir.join("door-table.md");
        call(
            "matrix",
            json!({
                "code": "@startuml\n[*] --> Closed\nClosed --> Open : open\n@enduml\n",
                "output": table.to_str().unwrap(),
            }),
        );
        let md = std::fs::read_to_string(&table).unwrap();
        assert!(md.starts_with("| state | open |"), "{md}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_document_is_formatted_by_its_diagrams_and_never_converted() {
        let dir = scratch("document-tools");
        let doc = dir.join("notes.md");
        std::fs::write(
            &doc,
            "  - item\n      more\n\n```plantuml\nstate A {\n[*] --> B\n}\n```\n",
        )
        .unwrap();
        let path = doc.to_str().unwrap();
        let result = call("format", json!({"path": path}));
        assert_eq!(
            result["structuredContent"]["formatted"],
            "  - item\n      more\n\n```plantuml\nstate A {\n  [*] --> B\n}\n```\n",
            "{result}"
        );
        let outline = call("outline", json!({"path": path}));
        assert_eq!(
            outline["structuredContent"]["outline"][0]["line"], 5,
            "{outline}"
        );
        assert!(outline["structuredContent"]["language"].is_null());
        let refused = call("convert", json!({"path": path}));
        assert_eq!(refused["isError"], true, "{refused}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refs_lists_where_a_name_is_used() {
        let dir = scratch("refs");
        std::fs::write(
            dir.join("door.puml"),
            "@startuml\ntitle Door\n[*] --> Closed\nClosed --> Open : open\n@enduml\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("visit.puml"),
            "@startuml\nparticipant Guest\nparticipant Door\nGuest -> Door : open\n@enduml\n",
        )
        .unwrap();
        let result = call(
            "refs",
            json!({"name": "open", "project": dir.to_str().unwrap()}),
        );
        let uses = &result["structuredContent"]["uses"];
        let kinds: Vec<(&str, i64, &str)> = uses
            .as_array()
            .unwrap_or_else(|| panic!("{result}"))
            .iter()
            .map(|u| {
                (
                    u["file"].as_str().unwrap(),
                    u["line"].as_i64().unwrap(),
                    u["kind"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            kinds,
            [
                ("door.puml", 4, "state"),
                ("door.puml", 4, "event"),
                ("visit.puml", 4, "message"),
            ]
        );
        assert_eq!(uses[2]["machine"], "door.puml");
        let refused = call("refs", json!({"project": dir.to_str().unwrap()}));
        assert_eq!(refused["isError"], true, "{refused}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn inspect_and_outline_tell_the_structure() {
        let code = "sequenceDiagram\n  Alice->>Bob: hi\n  loop every minute\n    Bob->>Alice: ping\n  end\n";
        let inspected = call("inspect", json!({"code": code}));
        let data = &inspected["structuredContent"];
        assert_eq!(data["language"], "mermaid", "{data}");
        assert_eq!(data["native"], "understood", "{data}");
        // Its messages, the second in its loop (REQ-107).
        assert_eq!(
            data["scenario"]["messages"][1],
            json!({"from": "Bob", "to": "Alice", "text": "ping", "in": ["loop every minute"], "line": 4}),
            "{data}"
        );
        let outline = call("outline", json!({"code": code}));
        let entries = outline["structuredContent"]["outline"].as_array().unwrap();
        assert!(entries.iter().any(|e| e["line"] == 3), "{outline}");

        // `inspect` honours `require_declared` (REQ-241).
        let flow = "flowchart TD\n  A[Start]\n  A --> B_typo\n";
        let plain = call("inspect", json!({"code": flow}));
        assert!(
            plain["structuredContent"]["findings"]
                .as_array()
                .unwrap()
                .is_empty(),
            "{plain}"
        );
        let strict = call("inspect", json!({"code": flow, "require_declared": true}));
        let strict_findings = strict["structuredContent"]["findings"].as_array().unwrap();
        assert_eq!(strict_findings.len(), 1, "{strict}");
        assert_eq!(strict_findings[0]["code"], "undeclared-node", "{strict}");
    }

    #[test]
    fn render_tells_a_machine_as_text() {
        let door = "@startuml\ntitle Door\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n";
        let result = call("render", json!({"code": door, "format": "text"}));
        assert_eq!(result["structuredContent"]["format"], "text", "{result}");
        assert_eq!(
            result["content"][0]["text"],
            "State machine Door\n  state Closed\n  state Open\n  Closed -> Open on open\n  Open -> Closed on close\n  [*] -> Closed\n"
        );
        // Written to a .txt file, and refused for a diagram without behavior.
        let dir = std::env::temp_dir().join(format!("omaspec-mcp-text-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("door.txt");
        let written = call(
            "render",
            json!({"code": door, "output": out.display().to_string()}),
        );
        assert_eq!(
            written["structuredContent"]["output"],
            out.display().to_string(),
            "{written}"
        );
        assert!(
            std::fs::read_to_string(&out)
                .unwrap()
                .starts_with("State machine Door\n")
        );
        let flow = call(
            "render",
            json!({"code": "@startuml\nstart\n:fill;\nstop\n@enduml\n", "format": "text"}),
        );
        assert_eq!(flow["isError"], true, "{flow}");
        assert!(
            flow["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("omaspec outline")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn diff_tells_what_the_behavior_does_now() {
        let old =
            "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n";
        let new =
            "stateDiagram-v2\n[*] --> Closed\nClosed --> Open : open\nOpen --> Jammed : close\n";
        let result = call("diff", json!({"old_code": old, "code": new}));
        let data = &result["structuredContent"];
        assert_eq!(data["same"], false, "{result}");
        let changes = data["changes"].as_array().unwrap();
        let moved = changes
            .iter()
            .find(|c| c["change"] == "changed")
            .unwrap_or_else(|| panic!("{data}"));
        assert_eq!(
            moved["message"],
            "On close, Open now goes to Jammed instead of Closed."
        );
        assert_eq!(moved["old"]["line"], 4);
        assert_eq!(moved["new"]["line"], 4);
        // As a pull request's description, the machine drawn as Mermaid
        // with the state that came in green.
        let marked = call(
            "diff",
            json!({"old_code": old, "code": new, "markdown": true}),
        );
        let markdown = marked["structuredContent"]["markdown"].as_str().unwrap();
        assert!(
            markdown.starts_with("### Behavior changes from \\<old code\\>"),
            "{markdown}"
        );
        assert!(markdown.contains("class Jammed omaspecCame"), "{markdown}");
        let same = call("diff", json!({"old_code": old, "code": old}));
        assert_eq!(same["structuredContent"]["same"], true);
        assert!(same["structuredContent"].get("markdown").is_none());
        let apart = call(
            "diff",
            json!({"old_code": old, "code": "@startuml\nA -> B : x\n@enduml\n"}),
        );
        assert_eq!(apart["isError"], true, "{apart}");
        let unnamed = call("diff", json!({"code": old}));
        assert_eq!(unnamed["isError"], true, "{unnamed}");
    }

    #[test]
    fn convert_writes_the_other_language() {
        let code = "@startuml\n[*] --> Idle\nIdle --> Busy : job\nstate Busy #pink\n@enduml\n";
        let result = call("convert", json!({"code": code}));
        let data = &result["structuredContent"];
        assert_eq!(data["language"], "mermaid", "{result}");
        assert!(
            data["code"]
                .as_str()
                .unwrap()
                .contains("Idle --> Busy : job"),
            "{data}"
        );
        assert!(
            data["notices"][0]["message"]
                .as_str()
                .unwrap()
                .contains("Colors"),
            "{data}"
        );
        let refused = call(
            "convert",
            json!({"code": "@startuml\nA -> B : x\nref over A, B : more\n@enduml\n"}),
        );
        assert_eq!(refused["isError"], true, "{refused}");
        assert_eq!(refused["structuredContent"]["line"], 3, "{refused}");
    }

    #[test]
    fn format_gives_the_text_back_or_rewrites_the_file() {
        let code = "@startuml\nalt yes\nA -> B\nend\n@enduml\n";
        let result = call("format", json!({"code": code}));
        assert_eq!(result["structuredContent"]["changed"], true);
        assert!(
            result["structuredContent"]["formatted"]
                .as_str()
                .unwrap()
                .contains("\n  A -> B\n")
        );
        let refused = call("format", json!({"code": code, "write": true}));
        assert_eq!(refused["isError"], true);

        let dir = scratch("format");
        let file = dir.join("alt.puml");
        std::fs::write(&file, code).unwrap();
        let written = call(
            "format",
            json!({"path": file.to_str().unwrap(), "write": true}),
        );
        assert_eq!(written["structuredContent"]["written"], true, "{written}");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("\n  A -> B\n")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_markdown_document_is_its_diagrams() {
        let dir = scratch("markdown");
        let doc = dir.join("README.md");
        std::fs::write(
            &doc,
            "# Door\n\n```plantuml\n@startuml\ntitle Door\n[*] --> Closed\nClosed --> Open : open\n@enduml\n```\n\n\
             ```mermaid\nsequenceDiagram\n  User->>Door: kick\n```\n",
        )
        .unwrap();
        let path = doc.to_str().unwrap();
        // The scenario is checked against the machine beside it, on the
        // document's line.
        let linted = call("lint", json!({"path": path}));
        let kick = linted["structuredContent"]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["message"].as_str().unwrap().contains("kick"))
            .unwrap_or_else(|| panic!("{linted}"));
        assert_eq!(kick["line"], 13, "{linted}");
        let inspected = call("inspect", json!({"path": path}));
        assert_eq!(
            inspected["structuredContent"]["diagrams"][1]["line"], 11,
            "{inspected}"
        );
        // Two diagrams: `diagram` picks one.
        let refused = call("render", json!({"path": path}));
        assert_eq!(refused["isError"], true, "{refused}");
        assert!(refused.to_string().contains("2 diagrams"), "{refused}");
        let out = dir.join("door.svg");
        let written = call(
            "render",
            json!({"path": path, "diagram": 1, "output": out.to_str().unwrap()}),
        );
        assert_eq!(written["isError"], Value::Null, "{written}");
        let stored =
            omaspec_core::embed::source_from_svg(&std::fs::read_to_string(&out).unwrap()).unwrap();
        assert!(stored.code.starts_with("@startuml\ntitle Door"));
        assert_eq!(stored.file.as_deref(), Some("README-1.puml"));
        let beyond = call("render", json!({"path": path, "diagram": 3}));
        assert_eq!(beyond["isError"], true, "{beyond}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn render_shows_the_picture_or_writes_the_file() {
        let code = "@startuml\nAlice -> Bob : hi\n@enduml\n";
        let shown = call("render", json!({"code": code}));
        let picture = &shown["content"][0];
        assert_eq!(picture["type"], "image", "{shown}");
        assert_eq!(picture["mimeType"], "image/png");
        let png = base64::engine::general_purpose::STANDARD
            .decode(picture["data"].as_str().unwrap())
            .unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        assert_eq!(shown["structuredContent"]["format"], "png");

        let svg = call("render", json!({"code": code, "format": "svg"}));
        assert!(svg["content"][0]["text"].as_str().unwrap().contains("<svg"));
        let pdf = call("render", json!({"code": code, "format": "pdf"}));
        assert_eq!(pdf["isError"], true);

        let dir = scratch("render");
        let out = dir.join("hi.pdf");
        let written = call(
            "render",
            json!({"code": code, "output": out.to_str().unwrap()}),
        );
        assert_eq!(written["structuredContent"]["format"], "pdf", "{written}");
        assert!(std::fs::read(&out).unwrap().starts_with(b"%PDF"));
        let diagram = dir.join("hi.puml");
        std::fs::write(&diagram, code).unwrap();
        let over = call(
            "render",
            json!({"path": diagram.to_str().unwrap(), "output": diagram.to_str().unwrap()}),
        );
        assert_eq!(over["isError"], true, "{over}");
        assert_eq!(std::fs::read_to_string(&diagram).unwrap(), code);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn render_takes_a_look() {
        let code = "@startuml\nAlice -> Bob : hi\n@enduml\n";
        let dark = call(
            "render",
            json!({"code": code, "format": "svg", "look": "dark"}),
        );
        let svg = dark["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_ascii_lowercase();
        assert!(svg.contains("#16181d"), "{dark}");
        let auto = call(
            "render",
            json!({"code": code, "format": "svg", "look": "auto"}),
        );
        assert!(
            auto["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("prefers-color-scheme: dark")
        );
        // A picture to look at is a PNG: auto is not one.
        let png = call("render", json!({"code": code, "look": "auto"}));
        assert_eq!(png["isError"], true, "{png}");
        let none = call("render", json!({"code": code, "look": "sepia"}));
        assert_eq!(none["isError"], true, "{none}");
    }

    /// `fold` folds the containers named, as `render --fold` does; a name
    /// the diagram does not hold is an error that lists those it has.
    #[test]
    fn render_folds_the_containers_named() {
        let code = "@startuml\n[*] --> Idle\nIdle --> Brewing : start\nstate Brewing {\n  [*] --> Heat\n}\n@enduml\n";
        let folded = call(
            "render",
            json!({"code": code, "format": "svg", "fold": ["Brewing"]}),
        );
        let svg = folded["content"][0]["text"].as_str().unwrap();
        assert!(
            !svg.contains(">Heat<") && svg.contains(">Brewing<"),
            "{folded}"
        );
        let wrong = call(
            "render",
            json!({"code": code, "format": "svg", "fold": ["Pantry"]}),
        );
        assert_eq!(wrong["isError"], true, "{wrong}");
        assert!(
            wrong.to_string().contains("the diagram has Brewing"),
            "{wrong}"
        );
        let text = call(
            "render",
            json!({"code": code, "format": "text", "fold": ["Brewing"]}),
        );
        assert_eq!(text["isError"], true, "{text}");
    }

    #[test]
    fn render_draws_a_project_s_map_for_its_file() {
        let dir = scratch("map");
        std::fs::write(dir.join("omaspec-project.toml"), "name = \"house\"\n").unwrap();
        std::fs::write(
            dir.join("door.puml"),
            "@startuml\ntitle Door\n[*] --> Closed\nClosed --> Open : open\n@enduml\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("visit.puml"),
            "@startuml\ntitle Visit\nparticipant Guest\nparticipant Door\nGuest -> Door : open\n@enduml\n",
        )
        .unwrap();
        let path = dir.join("omaspec-project.toml");
        let svg = call(
            "render",
            json!({"path": path.to_str().unwrap(), "format": "svg"}),
        );
        let text = svg["content"][0]["text"].as_str().unwrap_or_default();
        assert!(
            text.contains(">house<") && text.contains(">Door<") && text.contains(">Visit<"),
            "{svg}"
        );
        assert!(text.contains(">plays<"), "{text}");
        // Written, each tile links to the picture of its diagram.
        let out = dir.join("map.svg");
        let written = call(
            "render",
            json!({"path": path.to_str().unwrap(), "output": out.to_str().unwrap()}),
        );
        assert!(written.get("isError").is_none(), "{written}");
        let file = std::fs::read_to_string(&out).unwrap();
        assert!(
            file.contains(r#"<a href="door.svg"><title>Door</title>"#),
            "{file}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_tool_reads_or_writes_outside_the_servers_folder() {
        let root = scratch("confine");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(
            root.join("sub/door.puml"),
            "@startuml\n[*] --> A\n@enduml\n",
        )
        .unwrap();
        // A secret beside the folder, and a hidden one inside it.
        std::fs::write(root.join("secret.txt"), "key").unwrap();
        std::fs::create_dir_all(root.join(".ssh")).unwrap();
        std::fs::write(root.join(".ssh/id"), "private").unwrap();

        // A relative path inside the folder is fine.
        let ok = call_in(root.clone(), "lint", json!({"path": "sub/door.puml"}));
        assert!(ok.get("isError").is_none(), "{ok}");

        for (tool, args, says) in [
            ("format", json!({"path": "/etc/os-release"}), "outside"),
            (
                "format",
                json!({"path": "../../../etc/os-release"}),
                "outside",
            ),
            ("lint", json!({"path": "../secret.txt"}), "outside"),
            (
                "render",
                json!({"code": "@startuml\n[*]-->A\n@enduml\n", "output": "/tmp/pwn.svg"}),
                "outside",
            ),
            (
                "convert",
                json!({"code": "@startuml\n[*]-->A\n@enduml\n", "output": "../pwn.mmd"}),
                "outside",
            ),
            (
                "lint",
                json!({"code": "@startuml\n@enduml\n", "project": "/etc"}),
                "outside",
            ),
        ] {
            let got = call_in(root.join("sub"), tool, args.clone());
            assert_eq!(got["isError"], true, "{tool} {args}: {got}");
            let text = got["content"][0]["text"].as_str().unwrap();
            assert!(text.contains(says), "{tool} {args}: {text}");
        }
        assert!(!std::path::Path::new("/tmp/pwn.svg").exists());
        // A hidden folder inside the running folder is refused too.
        let hidden = call_in(root.clone(), "inspect", json!({"path": ".ssh/id"}));
        assert_eq!(hidden["isError"], true, "{hidden}");
        assert!(
            hidden["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("hidden")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_out_of_the_folder_is_refused() {
        let root = scratch("symlink");
        std::fs::write(root.join("real.puml"), "@startuml\n[*] --> A\n@enduml\n").unwrap();
        let secret = scratch("symlink-secret");
        std::fs::write(secret.join("key"), "@startuml\nsecret\n@enduml\n").unwrap();
        std::os::unix::fs::symlink(secret.join("key"), root.join("link.puml")).unwrap();
        let got = call_in(root.clone(), "format", json!({"path": "link.puml"}));
        assert_eq!(got["isError"], true, "{got}");
        assert!(
            got["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("outside")
        );
        // A dangling symbolic link to an uncreated file outside `root` is
        // refused on output tools too, never followed.
        let escaped = secret.join("created-outside.svg");
        std::os::unix::fs::symlink(&escaped, root.join("dangling.svg")).unwrap();
        let out_try = call_in(
            root.clone(),
            "matrix",
            json!({
                "code": "@startuml\n[*] --> Closed\n@enduml\n",
                "output": "dangling.svg",
            }),
        );
        assert_eq!(out_try["isError"], true, "{out_try}");
        assert!(!escaped.exists());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&secret);
    }

    #[test]
    fn a_huge_picture_to_look_at_is_refused() {
        let code = "@startuml\n[*] --> A\n@enduml\n";
        let huge = call("render", json!({"code": code, "scale": 16}));
        // The tiny diagram at 16x is still small; a real cap needs a large
        // diagram, so check the message path with a wide one.
        assert!(huge.get("isError").is_none(), "{huge}");
        let wide = format!(
            "@startuml\n{}\n@enduml\n",
            (0..400)
                .map(|i| format!("participant P{i}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        let got = call("render", json!({"code": wide, "scale": 16}));
        assert_eq!(got["isError"], true, "{got}");
        assert!(
            got["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("smaller `scale`")
        );
    }

    #[test]
    fn render_reports_a_broken_diagram_with_its_line() {
        let broken = call(
            "render",
            json!({"code": "flowchart TD\n  subgraph S\n  A --> B\n"}),
        );
        assert_eq!(broken["isError"], true, "{broken}");
        assert_eq!(broken["structuredContent"]["line"], 2, "{broken}");
        assert!(
            broken["structuredContent"]["message"].is_string(),
            "{broken}"
        );
    }

    #[test]
    fn lint_supports_require_declared_and_project_lint_config() {
        let code = "flowchart TD\n  A[Start] --> B_typo\n";
        let default_res = call("lint", json!({ "code": code, "lang": "mermaid" }));
        assert_eq!(
            default_res["structuredContent"]["warnings"], 0,
            "{default_res}"
        );

        let strict_res = call(
            "lint",
            json!({ "code": code, "lang": "mermaid", "require_declared": true }),
        );
        assert_eq!(
            strict_res["structuredContent"]["warnings"], 1,
            "{strict_res}"
        );
        assert_eq!(
            strict_res["structuredContent"]["findings"][0]["code"], "undeclared-node",
            "{strict_res}"
        );

        let root = scratch("mcp-req241");
        std::fs::write(
            root.join("omaspec-project.toml"),
            "name = \"Strict\"\n\n[lint]\nrequire-declared = true\n",
        )
        .unwrap();
        std::fs::write(
            root.join("comp.puml"),
            "@startuml\ncomponent A\nA --> B_typo\n@enduml\n",
        )
        .unwrap();
        let proj_res = call_in(root.clone(), "lint", json!({ "path": "comp.puml" }));
        assert_eq!(proj_res["structuredContent"]["warnings"], 1, "{proj_res}");
        assert_eq!(
            proj_res["structuredContent"]["findings"][0]["code"], "undeclared-node",
            "{proj_res}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
