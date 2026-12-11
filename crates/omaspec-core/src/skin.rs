//! Skin packs: a look for the diagram as visible source, not a hidden
//! theme, so it travels with the file, exports and copies. PlantUML gets a
//! block of `skinparam` lines after `@startuml`, Mermaid an `%%{init}%%`
//! line at the top (after front matter). A marker line names the pack;
//! putting in another pack replaces the one there.

use std::ops::Range;

use crate::lang::Language;
use crate::text::line_ranges;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pack {
    /// Black lines, no fills.
    Plain,
    /// Black and white, strict UML, a serif font: for documents.
    Spec,
    /// Larger type and round corners: for slides.
    Presentation,
    /// The colors of the active Omarchy theme, written out.
    Omarchy,
    /// Shapes drawn by hand: PlantUML's `handwritten`, Mermaid's
    /// `handDrawn` look (docs/adr/0023), in pastel colors on warm paper.
    Sketch,
    /// A palette by kind: blue boxes, violet interfaces, green stores,
    /// amber actors, yellow notes, on white.
    Vivid,
    /// Hairline borders, no shadows, neutral base on white, with at most one
    /// accent color reserved for marked elements (REQ-195).
    Editorial,
}

impl Pack {
    pub const ALL: [Pack; 7] = [
        Pack::Plain,
        Pack::Spec,
        Pack::Presentation,
        Pack::Omarchy,
        Pack::Sketch,
        Pack::Vivid,
        Pack::Editorial,
    ];

    /// The paper a pack draws on: what a presentation veils in.
    pub fn paper(self) -> &'static str {
        match self {
            Pack::Plain => PLAIN.paper,
            Pack::Sketch => SKETCH.paper,
            Pack::Vivid => VIVID.paper,
            Pack::Editorial => EDITORIAL.paper,
            Pack::Presentation => PRESENTATION.paper,
            Pack::Spec | Pack::Omarchy => "#FFFFFF",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Pack::Plain => "plain",
            Pack::Spec => "spec",
            Pack::Presentation => "presentation",
            Pack::Omarchy => "omarchy",
            Pack::Sketch => "sketch",
            Pack::Vivid => "vivid",
            Pack::Editorial => "editorial",
        }
    }
}

/// The colors of a pack with a palette of its own, by the kind of element.
struct Swatch {
    paper: &'static str,
    text: &'static str,
    /// Lines, arrows and the bars of an activity.
    line: &'static str,
    /// Lifelines, frames of groups, partitions.
    muted: &'static str,
    /// Fill and border of boxes: states, classes, activities, components…
    boxes: (&'static str, &'static str),
    interface: (&'static str, &'static str),
    diamond: (&'static str, &'static str),
    /// Containers: packages, nodes, frames, folders.
    containers: (&'static str, &'static str),
    /// People and participants of a sequence.
    people: (&'static str, &'static str),
    /// Databases, queues, collections.
    stores: (&'static str, &'static str),
    note: (&'static str, &'static str),
    /// Start and end marks.
    marks: &'static str,
}

/// Black lines and frames on white, nothing filled: for print and for
/// documents, with `monochrome` for whatever else carries a color.
const PLAIN: Swatch = Swatch {
    paper: "#FFFFFF",
    text: "#000000",
    line: "#000000",
    muted: "#000000",
    boxes: ("#FFFFFF", "#000000"),
    interface: ("#FFFFFF", "#000000"),
    diamond: ("#FFFFFF", "#000000"),
    containers: ("#FFFFFF", "#000000"),
    people: ("#FFFFFF", "#000000"),
    stores: ("#FFFFFF", "#000000"),
    note: ("#FFFFFF", "#000000"),
    marks: "#000000",
};

/// Pastel fills in dark ink on warm paper, as a sketch on a whiteboard.
const SKETCH: Swatch = Swatch {
    paper: "#FFFDF6",
    text: "#1E1E1E",
    line: "#1E1E1E",
    muted: "#6C757D",
    boxes: ("#D0EBFF", "#1E1E1E"),
    interface: ("#E5DBFF", "#1E1E1E"),
    diamond: ("#FFD6E7", "#1E1E1E"),
    containers: ("#F8F9FA", "#1E1E1E"),
    people: ("#FFE8CC", "#1E1E1E"),
    stores: ("#D3F9D8", "#1E1E1E"),
    note: ("#FFF3BF", "#1E1E1E"),
    marks: "#1E1E1E",
};

/// Clear colors by kind on white: blue boxes, violet interfaces, pink
/// diamonds, green stores, amber people, yellow notes, slate lines.
const VIVID: Swatch = Swatch {
    paper: "#FFFFFF",
    text: "#1F2328",
    line: "#475569",
    muted: "#64748B",
    boxes: ("#DBEAFE", "#2563EB"),
    interface: ("#EDE9FE", "#7C3AED"),
    diamond: ("#FCE7F3", "#DB2777"),
    containers: ("#F8FAFC", "#64748B"),
    people: ("#FEF3C7", "#B45309"),
    stores: ("#DCFCE7", "#16A34A"),
    note: ("#FEF9C3", "#A16207"),
    marks: "#1F2328",
};

/// Neutral hairlines on crisp white paper with no shadows and no chromatic
/// accent until an element is explicitly marked (REQ-195). Every base color
/// is true achromatic neutral (`R == G == B`).
const EDITORIAL: Swatch = Swatch {
    paper: "#FFFFFF",
    text: "#171717",
    line: "#262626",
    muted: "#525252",
    boxes: ("#FFFFFF", "#262626"),
    interface: ("#FFFFFF", "#262626"),
    diamond: ("#FFFFFF", "#262626"),
    containers: ("#FAFAFA", "#525252"),
    people: ("#FFFFFF", "#262626"),
    stores: ("#F5F5F5", "#262626"),
    note: ("#FAFAFA", "#525252"),
    marks: "#171717",
};

/// Single accent palette for marked elements (`<<accent>>`/`<<highlight>>`,
/// `:::accent`/`:::highlight`) in [`Pack::Editorial`] (REQ-195).
/// Text `#1E3A8A` on fill `#EFF6FF` has 9.4:1 contrast; border `#1D4ED8`
/// on white has 6.7:1 contrast.
pub const EDITORIAL_ACCENT_FILL: &str = "#EFF6FF";
pub const EDITORIAL_ACCENT_BORDER: &str = "#1D4ED8";
pub const EDITORIAL_ACCENT_TEXT: &str = "#1E3A8A";

/// Neutral class spots for [`Pack::Editorial`]: zero stray chromatic circles
/// when no element is marked.
const EDITORIAL_SPOTS: Spots<'static> = Spots {
    class: "#F5F5F5",
    interface: "#F5F5F5",
    abstract_class: "#F5F5F5",
    enumeration: "#F5F5F5",
    annotation: "#F5F5F5",
    letter: "#171717",
};

const EDITORIAL_COLORS: Colors<'static> = Colors {
    background: EDITORIAL.paper,
    surface: EDITORIAL.boxes.0,
    text: EDITORIAL.text,
    accent: EDITORIAL.line,
    muted: EDITORIAL.muted,
    note: EDITORIAL.note.0,
    destroy: EDITORIAL.line,
    spots: EDITORIAL_SPOTS,
};

/// One blue on white, as the presentation pack draws in Mermaid.
const PRESENTATION: Swatch = Swatch {
    paper: "#FFFFFF",
    text: "#1F2328",
    line: "#3367D6",
    muted: "#5B7FC7",
    boxes: ("#E8F0FE", "#3367D6"),
    interface: ("#E8F0FE", "#3367D6"),
    diamond: ("#E8F0FE", "#3367D6"),
    containers: ("#F5F8FD", "#5B7FC7"),
    people: ("#E8F0FE", "#3367D6"),
    stores: ("#E8F0FE", "#3367D6"),
    note: ("#FFF8DC", "#A17C0F"),
    marks: "#1F2328",
};

/// The style that paints a class diagram's diamonds as the swatch's boxes:
/// no skinparam reaches them in PlantUML.
fn diamond_style(s: &Swatch, styled: Styled) -> Option<String> {
    (styled == Styled::Spots).then(|| {
        format!(
            "<style>\ndiamond {{\n  BackgroundColor {}\n  LineColor {}\n}}\n</style>",
            s.boxes.0, s.boxes.1
        )
    })
}

/// The look of an action and a process, which PlantUML colors by a style
/// alone, no skinparam: a pack's colors reach them through one, in a
/// structure diagram that has them (`flows`).
fn flow_style((fill, border): (&str, &str), styled: Styled, flows: bool) -> Option<String> {
    (styled.boxes() && flows).then(|| {
        let block =
            |name: &str| format!("{name} {{\n  BackgroundColor {fill}\n  LineColor {border}\n}}\n");
        format!("<style>\n{}{}</style>", block("action"), block("process"))
    })
}

/// Whether `code` declares an action or a process, which a pack colors by
/// a style alone ([`flow_style`]).
fn flows(code: &str) -> bool {
    code.lines().any(|line| {
        let line = line.trim_start();
        ["action", "process"].iter().any(|word| {
            line.get(..word.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(word))
                && line[word.len()..].starts_with(char::is_whitespace)
        })
    })
}

/// The kinds of box only a structure diagram's reader knows: another's
/// declines their skinparams.
/// What only a structure diagram's engine colors; `Json` (data among its
/// boxes) PlantUML takes without a word and leaves as it is.
const STRUCTURE_ONLY: [&str; 6] = ["Stack", "Hexagon", "Card", "File", "Storage", "Json"];

/// The skinparam lines that paint a swatch, every element kind the native
/// engine colors.
fn painted(s: &Swatch, styled: Styled) -> Vec<String> {
    let mut lines = vec![
        format!("skinparam backgroundColor {}", s.paper),
        format!("skinparam defaultFontColor {}", s.text),
        format!("skinparam ArrowColor {}", s.line),
        format!("skinparam ArrowFontColor {}", s.text),
    ];
    let kinds: [(&[&str], (&str, &str)); 6] = [
        (
            &[
                "Activity",
                "State",
                "Class",
                "Object",
                "Component",
                "Usecase",
                "Rectangle",
                "Legend",
                "Json",
            ],
            s.boxes,
        ),
        (&["Interface"], s.interface),
        (&["ActivityDiamond"], s.diamond),
        (
            &[
                "Node", "Package", "Artifact", "Cloud", "Folder", "Frame", "Stack", "Hexagon",
                "Card", "File",
            ],
            s.containers,
        ),
        (
            &["Participant", "Actor", "Boundary", "Control", "Entity"],
            s.people,
        ),
        (&["Database", "Collections", "Queue", "Storage"], s.stores),
    ];
    for (names, (fill, border)) in kinds {
        for name in names {
            if STRUCTURE_ONLY.contains(name) && !styled.boxes() {
                continue;
            }
            lines.push(format!("skinparam {name}BackgroundColor {fill}"));
            lines.push(format!("skinparam {name}BorderColor {border}"));
        }
    }
    lines.extend([
        format!("skinparam NoteBackgroundColor {}", s.note.0),
        format!("skinparam NoteBorderColor {}", s.note.1),
        format!("skinparam SequenceLifeLineBorderColor {}", s.muted),
        format!("skinparam SequenceLifeLineBackgroundColor {}", s.boxes.0),
        format!("skinparam SequenceGroupBorderColor {}", s.muted),
        format!("skinparam SequenceGroupBackgroundColor {}", s.paper),
        format!(
            "skinparam SequenceDividerBackgroundColor {}",
            s.containers.0
        ),
        format!("skinparam SequenceDividerBorderColor {}", s.muted),
        format!("skinparam SequenceReferenceBackgroundColor {}", s.paper),
        format!(
            "skinparam SequenceReferenceHeaderBackgroundColor {}",
            s.containers.0
        ),
        format!("skinparam SequenceReferenceBorderColor {}", s.muted),
        format!("skinparam SequenceBoxBackgroundColor {}", s.containers.0),
        format!("skinparam SequenceBoxBorderColor {}", s.muted),
        format!("skinparam PartitionBorderColor {}", s.muted),
        format!("skinparam SwimlaneBorderColor {}", s.muted),
        format!("skinparam ActivityStartColor {}", s.marks),
        format!("skinparam ActivityEndColor {}", s.marks),
        format!("skinparam ActivityBarColor {}", s.line),
    ]);
    lines
}

/// The Mermaid theme variables that paint a swatch. Mermaid colors every
/// node of a flowchart alike; Omaspec's drawer takes `secondaryColor` for
/// the decisions, `tertiaryColor` for the stores and `actorBkg` for the
/// terminals when a pack is in the file.
fn mermaid_painted(s: &Swatch) -> String {
    format!(
        r#""theme": "base", "themeVariables": {{"background": "{paper}", "primaryColor": "{fill}", "primaryTextColor": "{text}", "primaryBorderColor": "{border}", "lineColor": "{line}", "secondaryColor": "{decision}", "secondaryBorderColor": "{decision_border}", "tertiaryColor": "{stores}", "tertiaryBorderColor": "{stores_border}", "textColor": "{text}", "clusterBkg": "{cluster}", "clusterBorder": "{cluster_border}", "edgeLabelBackground": "{paper}", "actorBkg": "{people}", "actorBorder": "{people_border}", "actorLine": "{muted}", "activationBkgColor": "{fill}", "activationBorderColor": "{muted}", "noteBkg": "{note}", "noteBorderColor": "{note_border}"}}"#,
        paper = s.paper,
        fill = s.boxes.0,
        text = s.text,
        border = s.boxes.1,
        line = s.line,
        decision = s.diamond.0,
        decision_border = s.diamond.1,
        stores = s.stores.0,
        stores_border = s.stores.1,
        cluster = s.containers.0,
        cluster_border = s.containers.1,
        people = s.people.0,
        people_border = s.people.1,
        muted = s.muted,
        note = s.note.0,
        note_border = s.note.1,
    )
}

/// Omaspec's light palette: dark text on white, a blue accent.
pub const LIGHT: Colors<'static> = Colors {
    background: "#ffffff",
    surface: "#f3f4f6",
    text: "#1f2328",
    accent: "#2f6fdb",
    muted: "#6b7280",
    note: "#fdf6d8",
    destroy: "#cf222e",
    spots: PLANTUML_SPOTS,
};

/// Omaspec's dark palette: light text on near black, a lighter blue.
pub const DARK: Colors<'static> = Colors {
    background: "#16181d",
    surface: "#23272f",
    text: "#e3e5ea",
    accent: "#79a6f0",
    muted: "#8b93a1",
    note: "#3a3526",
    destroy: "#f47067",
    // Light circles, a dark letter in each, read on the dark boxes too.
    spots: PLANTUML_SPOTS,
};

/// The circles before the names of a class diagram's classes, by kind,
/// and their letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spots<'a> {
    pub class: &'a str,
    pub interface: &'a str,
    pub abstract_class: &'a str,
    pub enumeration: &'a str,
    pub annotation: &'a str,
    pub letter: &'a str,
}

/// PlantUML's own colors of the circles, a black letter in each.
pub const PLANTUML_SPOTS: Spots<'static> = Spots {
    class: "#add1b2",
    interface: "#b4a7e5",
    abstract_class: "#a9dcdf",
    enumeration: "#eb937f",
    annotation: "#e3664a",
    letter: "#000000",
};

/// The colors the Omarchy pack writes in, as `#rrggbb`.
#[derive(Debug, Clone, Copy)]
pub struct Colors<'a> {
    pub background: &'a str,
    /// Boxes and other shapes.
    pub surface: &'a str,
    pub text: &'a str,
    /// Lines and borders.
    pub accent: &'a str,
    /// Secondary lines: lifelines, frames.
    pub muted: &'a str,
    /// Notes.
    pub note: &'a str,
    /// The cross of a destroyed participant, red as PlantUML draws it.
    pub destroy: &'a str,
    /// The circles before the names of classes: an entity's is a
    /// class's.
    pub spots: Spots<'a>,
}

/// Default colors for a custom sketch look (`pack = "sketch"` with overrides
/// in `omaspec-project.toml`, REQ-156).
pub const SKETCH_COLORS: Colors<'static> = Colors {
    background: SKETCH.paper,
    surface: SKETCH.boxes.0,
    text: SKETCH.text,
    accent: SKETCH.line,
    muted: SKETCH.muted,
    note: SKETCH.note.0,
    destroy: "#E03131",
    spots: PLANTUML_SPOTS,
};

const PLANTUML_MARK: &str = "' skin: ";
const PLANTUML_END: &str = "' end of skin";
const MERMAID_MARK: &str = "%% skin: ";

/// The edit that puts `pack` into `code` (replacing a pack there), or takes
/// the pack out with `None`: the byte range to replace and its new text.
/// `None` when there is nothing to do.
pub fn edit(
    code: &str,
    language: Language,
    pack: Option<Pack>,
    colors: &Colors,
) -> Option<(Range<usize>, String)> {
    edit_in(code, language, pack, colors, None)
}

/// [`edit`], the pack written in `font` (a name [`is_font`] takes) when
/// one is given: `skinparam defaultFontName` in PlantUML, `fontFamily` in
/// Mermaid.
pub fn edit_in(
    code: &str,
    language: Language,
    pack: Option<Pack>,
    colors: &Colors,
    font: Option<&str>,
) -> Option<(Range<usize>, String)> {
    let font = font.filter(|f| is_font(f));
    let lines = line_ranges(code);
    let block = match language {
        Language::PlantUml => plantuml_block(code, &lines),
        Language::Mermaid => mermaid_block(code, &lines),
    };
    let text = pack.map(|p| match language {
        Language::PlantUml if matches!(p, Pack::Omarchy | Pack::Editorial) => {
            let colors = if p == Pack::Editorial {
                &EDITORIAL_COLORS
            } else {
                colors
            };
            match crate::kind::plantuml_block(code).as_str() {
                "json" => tables_styled("jsonDiagram", p, colors, font),
                "yaml" => tables_styled("yamlDiagram", p, colors, font),
                "nwdiag" => network_styled(p, colors, font),
                // What it destroys is read without a pack already there,
                // which may hold the style itself.
                _ => {
                    let bare = match &block {
                        Some(range) => format!("{}{}", &code[..range.start], &code[range.end..]),
                        None => code.to_owned(),
                    };
                    plantuml(p, colors, font, styled(&bare), self::flows(&bare), &bare)
                }
            }
        }
        // A class diagram's diamonds take their style in every look.
        Language::PlantUml => {
            let bare = match &block {
                Some(range) => format!("{}{}", &code[..range.start], &code[range.end..]),
                None => code.to_owned(),
            };
            let styled = match styled(&bare) {
                Styled::Destroy => Styled::Nothing,
                other => other,
            };
            plantuml(p, colors, font, styled, self::flows(&bare), &bare)
        }
        Language::Mermaid => mermaid(p, colors, font),
    });
    match (block, text) {
        (Some(range), Some(text)) => (code[range.clone()] != text).then_some((range, text)),
        (Some(range), None) => Some((range, String::new())),
        (None, Some(text)) => {
            let at = match language {
                Language::PlantUml => plantuml_spot(code, &lines),
                Language::Mermaid => mermaid_spot(code, &lines),
            };
            Some((at..at, text))
        }
        (None, None) => None,
    }
}

/// Like [`edit_in`] for [`Pack::Sketch`], but using custom `colors` instead
/// of the fixed pastel swatch (used for custom sketch looks such as those
/// imported from Excalidraw, REQ-156).
pub fn edit_sketch_in(
    code: &str,
    language: Language,
    colors: &Colors,
    font: Option<&str>,
) -> Option<(Range<usize>, String)> {
    let font = font.filter(|f| is_font(f));
    let lines = line_ranges(code);
    let block = match language {
        Language::PlantUml => plantuml_block(code, &lines),
        Language::Mermaid => mermaid_block(code, &lines),
    };
    let text = match language {
        Language::PlantUml => {
            let kind = crate::kind::plantuml_block(code);
            let mut rendered = match kind.as_str() {
                "json" => tables_styled("jsonDiagram", Pack::Omarchy, colors, font),
                "yaml" => tables_styled("yamlDiagram", Pack::Omarchy, colors, font),
                "nwdiag" => network_styled(Pack::Omarchy, colors, font),
                _ => {
                    let bare = match &block {
                        Some(range) => format!("{}{}", &code[..range.start], &code[range.end..]),
                        None => code.to_owned(),
                    };
                    let mut out = plantuml(
                        Pack::Omarchy,
                        colors,
                        font,
                        styled(&bare),
                        self::flows(&bare),
                        &bare,
                    );
                    if let Some(nl) = out.find('\n') {
                        out.insert_str(nl + 1, "skinparam handwritten true\n");
                    }
                    out
                }
            };
            let from = format!("{PLANTUML_MARK}{} (Omaspec)", Pack::Omarchy.name());
            let to = format!("{PLANTUML_MARK}{} (Omaspec)", Pack::Sketch.name());
            if let Some(rest) = rendered.strip_prefix(&from) {
                rendered = format!("{to}{rest}");
            }
            rendered
        }
        Language::Mermaid => {
            let mut rendered = mermaid(Pack::Omarchy, colors, font);
            let from = format!("{MERMAID_MARK}{} (Omaspec)", Pack::Omarchy.name());
            let to = format!("{MERMAID_MARK}{} (Omaspec)", Pack::Sketch.name());
            if let Some(rest) = rendered.strip_prefix(&from) {
                rendered = format!("{to}{rest}");
            }
            rendered.replacen("%%{init: {", "%%{init: {\"look\": \"handDrawn\", ", 1)
        }
    };
    match block {
        Some(range) => (code[range.clone()] != text).then_some((range, text)),
        None => {
            let at = match language {
                Language::PlantUml => plantuml_spot(code, &lines),
                Language::Mermaid => mermaid_spot(code, &lines),
            };
            Some((at..at, text))
        }
    }
}

/// Whether `name` can be a font a pack is written in: letters, digits,
/// spaces, `-`, `_` and `.`, at most 64 characters, so it stays one value
/// in a skinparam line and in Mermaid's JSON.
pub fn is_font(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && name.chars().count() <= 64
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
}

/// The pack in `code`, if a marker names one.
pub fn current(code: &str) -> Option<Pack> {
    code.lines().find_map(|line| {
        let name = line
            .trim()
            .strip_prefix(PLANTUML_MARK)
            .or_else(|| line.trim().strip_prefix(MERMAID_MARK))?;
        let name = name.split_whitespace().next()?;
        Pack::ALL.into_iter().find(|p| p.name() == name)
    })
}

fn plantuml_block(code: &str, lines: &[Range<usize>]) -> Option<Range<usize>> {
    let first = lines
        .iter()
        .position(|r| code[r.clone()].trim().starts_with(PLANTUML_MARK))?;
    let last = lines[first..]
        .iter()
        .position(|r| code[r.clone()].trim() == PLANTUML_END)
        .map_or(first, |n| first + n);
    Some(lines[first].start..lines[last].end)
}

/// Right after the `@start…` line, or at the top.
fn plantuml_spot(code: &str, lines: &[Range<usize>]) -> usize {
    lines
        .iter()
        .find(|r| code[(*r).clone()].trim_start().starts_with("@start"))
        .map_or(0, |r| r.end)
}

fn mermaid_block(code: &str, lines: &[Range<usize>]) -> Option<Range<usize>> {
    let first = lines
        .iter()
        .position(|r| code[r.clone()].trim().starts_with(MERMAID_MARK))?;
    let init = lines
        .get(first + 1)
        .filter(|r| code[(*r).clone()].trim_start().starts_with("%%{"));
    Some(lines[first].start..init.map_or(lines[first].end, |r| r.end))
}

/// At the top, after front matter (`---` … `---`) and a code fence.
fn mermaid_spot(code: &str, lines: &[Range<usize>]) -> usize {
    let text = |i: usize| code[lines[i].clone()].trim();
    let mut at = 0;
    if !lines.is_empty() && text(0).starts_with("```") {
        at = 1;
    }
    if at < lines.len()
        && text(at) == "---"
        && let Some(end) = (at + 1..lines.len()).find(|&i| text(i) == "---")
    {
        at = end + 1;
    }
    lines.get(at).map_or(code.len(), |r| r.start)
}

/// What of a diagram the Omarchy pack colors with a style, as no
/// skinparam reaches it; only a diagram whose engine reads the style is
/// given one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Styled {
    Nothing,
    /// A sequence diagram that destroys a participant: its cross.
    Destroy,
    /// A class diagram: the circles before the names.
    Spots,
    /// Another structure diagram: the boxes only its reader knows.
    Boxes,
}

impl Styled {
    /// Whether the diagram is a structure diagram, its boxes of every
    /// kind painted.
    fn boxes(self) -> bool {
        matches!(self, Styled::Spots | Styled::Boxes)
    }
}

/// What of `code` the Omarchy pack styles. A diagram it includes is not
/// read: one made of `!include` lines alone is no sequence diagram here,
/// whatever it holds (a timing diagram's engine would decline the style).
fn styled(code: &str) -> Styled {
    let destroys = code.lines().any(|line| {
        let line = line.trim_start();
        line.get(..7)
            .is_some_and(|word| word.eq_ignore_ascii_case("destroy"))
            || line.contains("!!")
    });
    let kind = crate::classify(code, Language::PlantUml);
    match kind.kind {
        crate::Kind::Sequence if destroys => Styled::Destroy,
        crate::Kind::Structure
            if matches!(
                kind.name.as_ref(),
                "Class diagram" | "Object diagram" | "Structure diagram"
            ) =>
        {
            Styled::Spots
        }
        crate::Kind::Structure => Styled::Boxes,
        _ => Styled::Nothing,
    }
}

/// The pack's block for a PlantUML diagram; with what of it the Omarchy
/// colors color through a style.
fn plantuml(
    pack: Pack,
    c: &Colors,
    font: Option<&str>,
    styled: Styled,
    flows: bool,
    bare: &str,
) -> String {
    let mut body: Vec<String> = match pack {
        Pack::Plain => {
            let mut lines = vec![
                "skinparam monochrome true".into(),
                "skinparam shadowing false".into(),
            ];
            lines.extend(painted(&PLAIN, styled));
            lines.extend(diamond_style(&PLAIN, styled));
            lines.extend(flow_style(PLAIN.boxes, styled, flows));
            lines
        }
        Pack::Spec => vec![
            "skinparam style strictuml".into(),
            "skinparam monochrome true".into(),
            "skinparam shadowing false".into(),
            "skinparam roundCorner 0".into(),
            "skinparam defaultFontName serif".into(),
        ],
        Pack::Presentation => {
            let mut lines = vec![
                "skinparam defaultFontSize 16".into(),
                "skinparam roundCorner 12".into(),
                "skinparam shadowing false".into(),
                "skinparam ArrowThickness 1.5".into(),
            ];
            lines.extend(painted(&PRESENTATION, styled));
            lines.extend(diamond_style(&PRESENTATION, styled));
            lines.extend(flow_style(PRESENTATION.boxes, styled, flows));
            lines
        }
        Pack::Sketch => {
            let mut lines = vec![
                "skinparam handwritten true".into(),
                "skinparam shadowing false".into(),
            ];
            lines.extend(painted(&SKETCH, styled));
            lines.extend(diamond_style(&SKETCH, styled));
            lines.extend(flow_style(SKETCH.boxes, styled, flows));
            lines
        }
        Pack::Vivid => {
            let mut lines = vec!["skinparam shadowing false".into()];
            lines.extend(painted(&VIVID, styled));
            lines.extend(diamond_style(&VIVID, styled));
            lines.extend(flow_style(VIVID.boxes, styled, flows));
            lines
        }
        Pack::Editorial => {
            let mut lines = vec![
                "skinparam shadowing false".into(),
                "skinparam ArrowThickness 1".into(),
            ];
            lines.extend(painted(&EDITORIAL, styled));
            // Hairline 1-px borders across all diagram types.
            for name in [
                "State",
                "Note",
                "Activity",
                "ActivityDiamond",
                "Partition",
                "Swimlane",
                "SequenceGroup",
                "SequenceDivider",
                "SequenceReference",
                "SequenceBox",
                "Participant",
                "Actor",
                "Boundary",
                "Control",
                "Entity",
                "Database",
                "Collections",
                "Queue",
                "Class",
                "Interface",
                "Object",
                "Component",
                "Usecase",
                "Rectangle",
                "Node",
                "Package",
                "Artifact",
                "Cloud",
                "Folder",
                "Frame",
                "Legend",
                "Stack",
                "Hexagon",
                "Card",
                "File",
                "Storage",
                "Json",
            ] {
                if STRUCTURE_ONLY.contains(&name) && !styled.boxes() {
                    continue;
                }
                lines.push(format!("skinparam {name}BorderThickness 1"));
            }
            if styled == Styled::Destroy {
                lines.push(format!(
                    "<style>\nsequenceDiagram {{\n  lifeLine {{\n    destroy {{\n      \
                     LineColor {}\n    }}\n  }}\n}}\n</style>",
                    EDITORIAL.line
                ));
            }
            if styled == Styled::Spots {
                lines.push(spots_style(&EDITORIAL_COLORS));
            }
            lines.extend(flow_style(EDITORIAL.boxes, styled, flows));
            // Reserve the single editorial accent color for elements marked
            // with `<<accent>>` or `<<highlight>>`.
            let lower = bare.to_ascii_lowercase();
            let kind = crate::classify(bare, Language::PlantUml).kind;
            for tag in ["accent", "highlight"] {
                if !lower.contains(&format!("<<{tag}>>")) {
                    continue;
                }
                match kind {
                    crate::Kind::State => {
                        lines.push(format!(
                            "skinparam StateBackgroundColor<<{tag}>> {EDITORIAL_ACCENT_FILL}"
                        ));
                        lines.push(format!(
                            "skinparam StateBorderColor<<{tag}>> {EDITORIAL_ACCENT_BORDER}"
                        ));
                        lines.push(format!(
                            "skinparam StateFontColor<<{tag}>> {EDITORIAL_ACCENT_TEXT}"
                        ));
                        lines.push(format!("skinparam StateBorderThickness<<{tag}>> 1"));
                    }
                    crate::Kind::Structure => {
                        lines.push(format!(
                            "skinparam BackgroundColor<<{tag}>> {EDITORIAL_ACCENT_FILL}"
                        ));
                        lines.push(format!(
                            "skinparam BorderColor<<{tag}>> {EDITORIAL_ACCENT_BORDER}"
                        ));
                        lines.push(format!(
                            "skinparam FontColor<<{tag}>> {EDITORIAL_ACCENT_TEXT}"
                        ));
                        lines.push(format!("skinparam BorderThickness<<{tag}>> 1"));
                    }
                    _ => {}
                }
            }
            lines
        }
        Pack::Omarchy => {
            let mut lines = vec![
                format!("skinparam backgroundColor {}", c.background),
                format!("skinparam defaultFontColor {}", c.text),
                format!("skinparam ArrowColor {}", c.accent),
                format!("skinparam ArrowFontColor {}", c.text),
                "skinparam shadowing false".into(),
            ];
            for element in [
                "Participant",
                "Actor",
                "Boundary",
                "Control",
                "Entity",
                "Database",
                "Collections",
                "Queue",
                "Activity",
                "ActivityDiamond",
                "State",
                "Class",
                "Interface",
                "Object",
                "Component",
                "Usecase",
                // Deployment nodes, and the boxes of mind maps and WBS.
                "Node",
                "Stack",
                "Hexagon",
                "Card",
                "File",
                "Storage",
                "Package",
                "Rectangle",
                "Json",
                "Artifact",
                "Cloud",
                "Folder",
                "Frame",
                "Legend",
            ] {
                if STRUCTURE_ONLY.contains(&element) && !styled.boxes() {
                    continue;
                }
                lines.push(format!("skinparam {element}BackgroundColor {}", c.surface));
                lines.push(format!("skinparam {element}BorderColor {}", c.accent));
            }
            lines.extend([
                format!("skinparam SequenceLifeLineBorderColor {}", c.muted),
                format!("skinparam SequenceGroupBorderColor {}", c.muted),
                format!("skinparam SequenceGroupBackgroundColor {}", c.surface),
                format!("skinparam SequenceLifeLineBackgroundColor {}", c.surface),
                format!("skinparam SequenceDividerBackgroundColor {}", c.surface),
                format!("skinparam SequenceDividerBorderColor {}", c.muted),
                format!(
                    "skinparam SequenceReferenceBackgroundColor {}",
                    c.background
                ),
                format!(
                    "skinparam SequenceReferenceHeaderBackgroundColor {}",
                    c.surface
                ),
                format!("skinparam SequenceReferenceBorderColor {}", c.muted),
                format!("skinparam SequenceBoxBackgroundColor {}", c.surface),
                format!("skinparam SequenceBoxBorderColor {}", c.muted),
                format!("skinparam NoteBackgroundColor {}", c.note),
                format!("skinparam NoteBorderColor {}", c.muted),
                format!("skinparam PartitionBorderColor {}", c.muted),
                format!("skinparam SwimlaneBorderColor {}", c.muted),
                // Start and stop are dark circles, on a dark background too.
                format!("skinparam ActivityStartColor {}", c.text),
                format!("skinparam ActivityEndColor {}", c.text),
                format!("skinparam ActivityBarColor {}", c.muted),
            ]);
            // PlantUML has no skinparam for the cross, only a style; the
            // engines that read no `<style>` decline one, so only a
            // sequence diagram is given it. It comes after the lifelines'
            // color, which sets the cross too.
            if styled == Styled::Destroy {
                lines.push(format!(
                    "<style>\nsequenceDiagram {{\n  lifeLine {{\n    destroy {{\n      \
                     LineColor {}\n    }}\n  }}\n}}\n</style>",
                    c.destroy
                ));
            }
            // An entity's circle has no skinparam; a style reaches all.
            if styled == Styled::Spots {
                lines.push(spots_style(c));
            }
            lines.extend(flow_style((c.surface, c.accent), styled, flows));
            lines
        }
    };
    if let Some(font) = font {
        body.retain(|line| !line.starts_with("skinparam defaultFontName "));
        body.push(format!("skinparam defaultFontName {}", font.trim()));
    }
    let mut text = format!("{PLANTUML_MARK}{} (Omaspec)\n", pack.name());
    for line in body {
        text.push_str(&line);
        text.push('\n');
    }
    text.push_str(PLANTUML_END);
    text.push('\n');
    text
}

/// The Omarchy pack for a JSON or a YAML diagram, by the name its styles
/// go by (`jsonDiagram`, `yamlDiagram`). PlantUML draws one from its
/// styles alone, so the colors go into a `<style>` block.
/// The kinds whose circles keep PlantUML's fills in a pack, with a letter
/// that reads on each (4.5:1): black, white on a data class's violet.
const OWN_SPOTS: [(&str, &str); 7] = [
    ("spotProtocol", "#000000"),
    ("spotStruct", "#000000"),
    ("spotException", "#000000"),
    ("spotMetaClass", "#000000"),
    ("spotRecord", "#000000"),
    ("spotDataClass", "#ffffff"),
    ("spotStereotype", "#000000"),
];

/// The style that colors the circles of a class diagram's classes in
/// `c`, their border in its accent; each kind its letter's color, as the
/// diagram's text color would reach the rest; and an association's
/// diamond as the boxes.
fn spots_style(c: &Colors) -> String {
    let s = &c.spots;
    let kinds = [
        ("spotClass", s.class),
        ("spotEntity", s.class),
        ("spotAbstractClass", s.abstract_class),
        ("spotInterface", s.interface),
        ("spotEnum", s.enumeration),
        ("spotAnnotation", s.annotation),
    ];
    let mut style = format!("<style>\nspot {{\n  LineColor {}\n", c.accent);
    for (name, fill) in kinds {
        style.push_str(&format!(
            "  {name} {{\n    BackgroundColor {fill}\n    FontColor {}\n  }}\n",
            s.letter
        ));
    }
    for (name, letter) in OWN_SPOTS {
        style.push_str(&format!("  {name} {{\n    FontColor {letter}\n  }}\n"));
    }
    // An association's diamond takes no skinparam, only its style.
    style.push_str(&format!(
        "}}\ndiamond {{\n  BackgroundColor {}\n  LineColor {}\n}}\n</style>",
        c.surface, c.accent
    ));
    style
}

fn tables_styled(diagram: &str, pack: Pack, c: &Colors, font: Option<&str>) -> String {
    // A font name is read in `root` only.
    let font = font.map_or_else(String::new, |f| {
        format!("root {{\n  FontName {}\n}}\n", f.trim())
    });
    let (hl_bg, hl_fg) = if pack == Pack::Editorial {
        (EDITORIAL_ACCENT_FILL, EDITORIAL_ACCENT_TEXT)
    } else {
        (c.accent, c.background)
    };
    format!(
        "{PLANTUML_MARK}{} (Omaspec)\n\
         <style>\n\
         {font}document {{\n  BackGroundColor {bg}\n  FontColor {text}\n}}\n\
         {diagram} {{\n  \
           node {{\n    BackGroundColor {surface}\n    LineColor {accent}\n    FontColor {text}\n  }}\n  \
           highlight {{\n    BackGroundColor {hl_bg}\n    FontColor {hl_fg}\n  }}\n\
         }}\n\
         </style>\n\
         {PLANTUML_END}\n",
        pack.name(),
        bg = c.background,
        text = c.text,
        surface = c.surface,
        accent = c.accent,
    )
}

/// The Omarchy/editorial pack for an `@startnwdiag` diagram, which PlantUML
/// draws from its styles alone (`nwdiagDiagram`).
fn network_styled(pack: Pack, c: &Colors, font: Option<&str>) -> String {
    // A font name is read in `root` only.
    let font = font.map_or_else(String::new, |f| {
        format!("root {{\n  FontName {}\n}}\n", f.trim())
    });
    format!(
        "{PLANTUML_MARK}{} (Omaspec)\n\
         <style>\n\
         {font}document {{\n  BackGroundColor {bg}\n  FontColor {text}\n}}\n\
         nwdiagDiagram {{\n  \
           network {{\n    BackGroundColor {surface}\n    LineColor {accent}\n    FontColor {text}\n  }}\n  \
           server {{\n    BackGroundColor {surface}\n    LineColor {accent}\n    FontColor {text}\n  }}\n  \
           arrow {{\n    LineColor {accent}\n    FontColor {text}\n  }}\n  \
           group {{\n    BackGroundColor {bg}\n    LineColor {muted}\n    FontColor {text}\n  }}\n\
         }}\n\
         </style>\n\
         {PLANTUML_END}\n",
        pack.name(),
        bg = c.background,
        text = c.text,
        surface = c.surface,
        accent = c.accent,
        muted = c.muted,
    )
}

fn mermaid(pack: Pack, c: &Colors, font: Option<&str>) -> String {
    let mut init = match pack {
        Pack::Plain => format!("{{{}}}", mermaid_painted(&PLAIN)),
        Pack::Spec => {
            r#"{"theme": "neutral", "themeVariables": {"fontFamily": "serif"}}"#.to_owned()
        }
        Pack::Presentation => format!(
            r#"{{{}, "themeVariables": {{"fontSize": "18px", {}}}}}"#,
            r#""theme": "base""#,
            mermaid_painted(&PRESENTATION)
                .trim_start_matches(r#""theme": "base", "themeVariables": {"#)
                .trim_end_matches('}')
        ),
        Pack::Sketch => format!(r#"{{"look": "handDrawn", {}}}"#, mermaid_painted(&SKETCH)),
        Pack::Vivid => format!("{{{}}}", mermaid_painted(&VIVID)),
        Pack::Editorial => format!("{{{}}}", mermaid_painted(&EDITORIAL)),
        Pack::Omarchy => format!(
            r#"{{"theme": "base", "themeVariables": {{"background": "{bg}", "primaryColor": "{surface}", "primaryTextColor": "{text}", "primaryBorderColor": "{accent}", "lineColor": "{accent}", "secondaryColor": "{surface}", "tertiaryColor": "{bg}", "textColor": "{text}", "clusterBkg": "{bg}", "clusterBorder": "{muted}", "edgeLabelBackground": "{bg}", "actorBkg": "{surface}", "actorBorder": "{accent}", "actorLine": "{muted}", "activationBkgColor": "{surface}", "activationBorderColor": "{muted}", "noteBkg": "{note}", "noteBorderColor": "{muted}"}}}}"#,
            bg = c.background,
            surface = c.surface,
            text = c.text,
            accent = c.accent,
            muted = c.muted,
            note = c.note,
        ),
    };
    if let Some(font) = font {
        let font = format!("\"fontFamily\": \"{}\"", font.trim());
        init = match init.find("\"fontFamily\": \"") {
            Some(at) => {
                let value = at + "\"fontFamily\": \"".len();
                let end = value + init[value..].find('"').unwrap_or(0) + 1;
                format!("{}{font}{}", &init[..at], &init[end..])
            }
            None if init.contains("\"themeVariables\": {") => init.replacen(
                "\"themeVariables\": {",
                &format!("\"themeVariables\": {{{font}, "),
                1,
            ),
            None => format!(
                "{}, \"themeVariables\": {{{font}}}}}",
                init.trim_end_matches('}')
            ),
        };
    }
    format!(
        "{MERMAID_MARK}{} (Omaspec)\n%%{{init: {init}}}%%\n",
        pack.name()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Found in review (2026-12-01): under a look an action and a process
    /// kept PlantUML's gray, which takes no skinparam, the look's light
    /// words on it unreadable. Every look paints them by a style, in a
    /// structure diagram alone.
    #[test]
    fn every_look_paints_actions_and_processes() {
        for pack in [
            Pack::Plain,
            Pack::Vivid,
            Pack::Editorial,
            Pack::Sketch,
            Pack::Presentation,
            Pack::Omarchy,
        ] {
            let (_, puml) = edit_in(
                "@startuml\naction A\nprocess P\nA --> P\n@enduml\n",
                Language::PlantUml,
                Some(pack),
                &COLORS,
                None,
            )
            .unwrap();
            assert!(
                puml.contains("action {") && puml.contains("process {"),
                "{pack:?}: {puml}"
            );
            let (_, sequence) = edit_in(
                "@startuml\nA -> B\n@enduml\n",
                Language::PlantUml,
                Some(pack),
                &COLORS,
                None,
            )
            .unwrap();
            assert!(!sequence.contains("action {"), "{pack:?}: {sequence}");
        }
        // Drawn by the native engine, in the look's colors.
        let code = "@startuml\naction A\nprocess P\nA --> P\n@enduml\n";
        let (range, block) = edit(code, Language::PlantUml, Some(Pack::Omarchy), &COLORS).unwrap();
        let packed = format!("{}{block}{}", &code[..range.start], &code[range.end..]);
        let svg = omaspec_uml::render(&packed).unwrap();
        assert!(!svg.contains("#F1F1F1"), "{svg}");
    }

    /// Every look paints a class diagram's diamonds as its boxes, by the
    /// style alone that reaches them; a sequence diagram gets none.
    #[test]
    fn every_look_paints_the_diamonds() {
        for pack in [
            Pack::Plain,
            Pack::Vivid,
            Pack::Editorial,
            Pack::Sketch,
            Pack::Presentation,
            Pack::Omarchy,
        ] {
            let (_, puml) = edit_in(
                "@startuml\nclass A\ndiamond D\nA -- D\n@enduml\n",
                Language::PlantUml,
                Some(pack),
                &COLORS,
                None,
            )
            .unwrap();
            assert!(puml.contains("diamond {"), "{pack:?}: {puml}");
            let (_, sequence) = edit_in(
                "@startuml\nA -> B\n@enduml\n",
                Language::PlantUml,
                Some(pack),
                &COLORS,
                None,
            )
            .unwrap();
            assert!(!sequence.contains("diamond {"), "{pack:?}: {sequence}");
        }
    }

    /// The boxes only a structure diagram has (a stack, a storage) are
    /// painted there, and left out of another, whose reader declines them.
    #[test]
    fn every_look_paints_the_structure_boxes_in_structure_diagrams_only() {
        for pack in [
            Pack::Plain,
            Pack::Vivid,
            Pack::Editorial,
            Pack::Sketch,
            Pack::Presentation,
            Pack::Omarchy,
        ] {
            let painted = |code: &str| {
                let (_, puml) =
                    edit_in(code, Language::PlantUml, Some(pack), &COLORS, None).unwrap();
                STRUCTURE_ONLY
                    .iter()
                    .all(|kind| puml.contains(&format!("skinparam {kind}BackgroundColor")))
            };
            assert!(
                painted("@startuml\nstack S\nnode N\nS --> N\n@enduml\n"),
                "{pack:?}"
            );
            assert!(
                painted("@startuml\nclass A\nstack S\nA --> S\n@enduml\n"),
                "{pack:?}"
            );
            assert!(!painted("@startuml\n[*] --> S\n@enduml\n"), "{pack:?}");
            assert!(!painted("@startuml\nA -> B\n@enduml\n"), "{pack:?}");
        }
    }

    #[test]
    fn a_pack_is_written_in_a_font() {
        let font = Some("IBM Plex Sans");
        let (_, puml) = edit_in(
            "@startuml\nA -> B\n@enduml\n",
            Language::PlantUml,
            Some(Pack::Plain),
            &COLORS,
            font,
        )
        .unwrap();
        assert!(
            puml.contains("skinparam defaultFontName IBM Plex Sans\n"),
            "{puml}"
        );
        assert!(!puml.contains("defaultFontName sans-serif"), "{puml}");
        let (_, spec) =
            edit_in("pie\n", Language::Mermaid, Some(Pack::Spec), &COLORS, font).unwrap();
        assert!(
            spec.contains(r#""fontFamily": "IBM Plex Sans""#) && !spec.contains("serif\""),
            "{spec}"
        );
        let (_, colors) = edit_in(
            "pie\n",
            Language::Mermaid,
            Some(Pack::Omarchy),
            &COLORS,
            font,
        )
        .unwrap();
        assert!(
            colors.contains(r#""themeVariables": {"fontFamily": "IBM Plex Sans", "background""#),
            "{colors}"
        );
        let (_, sketch) = edit_in(
            "pie\n",
            Language::Mermaid,
            Some(Pack::Sketch),
            &COLORS,
            font,
        )
        .unwrap();
        assert!(
            sketch.contains(r##"{"look": "handDrawn", "theme": "base", "themeVariables": {"fontFamily": "IBM Plex Sans", "background": "#FFFDF6""##),
            "{sketch}"
        );
        // A name that would break out of its line or its string is left out.
        let (_, plain) = edit_in(
            "pie\n",
            Language::Mermaid,
            Some(Pack::Plain),
            &COLORS,
            Some("x\", \"y"),
        )
        .unwrap();
        assert!(!plain.contains("fontFamily"), "{plain}");
        assert!(is_font("Inter") && !is_font("") && !is_font("a{b}"));
    }

    const COLORS: Colors = Colors {
        background: "#121212",
        surface: "#1e1e1e",
        text: "#bebebe",
        accent: "#e68e0d",
        muted: "#555555",
        note: "#2a2a2a",
        destroy: "#ff5f5f",
        spots: PLANTUML_SPOTS,
    };

    fn apply(code: &str, language: Language, pack: Option<Pack>) -> String {
        match edit(code, language, pack, &COLORS) {
            Some((range, text)) => format!("{}{text}{}", &code[..range.start], &code[range.end..]),
            None => code.to_owned(),
        }
    }

    #[test]
    fn plantuml_packs_follow_the_start_and_replace_each_other() {
        let code = "' a comment\n@startuml\nA -> B\n@enduml\n";
        let spec = apply(code, Language::PlantUml, Some(Pack::Spec));
        assert!(spec.starts_with(
            "' a comment\n@startuml\n' skin: spec (Omaspec)\nskinparam style strictuml\n"
        ));
        assert!(spec.ends_with("' end of skin\nA -> B\n@enduml\n"));
        assert_eq!(current(&spec), Some(Pack::Spec));

        let next = apply(&spec, Language::PlantUml, Some(Pack::Presentation));
        assert!(!next.contains("strictuml") && next.contains("skinparam defaultFontSize 16"));
        assert_eq!(next.matches("' skin:").count(), 1);
        // The same pack again changes nothing; none takes it out.
        assert!(edit(&next, Language::PlantUml, Some(Pack::Presentation), &COLORS).is_none());
        assert_eq!(apply(&next, Language::PlantUml, None), code);
        assert!(edit(code, Language::PlantUml, None, &COLORS).is_none());
    }

    #[test]
    fn mermaid_packs_go_on_top_after_front_matter() {
        let code = "---\ntitle: Flow\n---\nflowchart LR\n  A --> B\n";
        let plain = apply(code, Language::Mermaid, Some(Pack::Plain));
        assert!(plain.starts_with(
            "---\ntitle: Flow\n---\n%% skin: plain (Omaspec)\n%%{init: {\"theme\": \"base\""
        ));
        assert!(plain.ends_with("}}%%\nflowchart LR\n  A --> B\n"));
        let omarchy = apply(&plain, Language::Mermaid, Some(Pack::Omarchy));
        assert!(omarchy.contains("\"background\": \"#121212\"") && !omarchy.contains("#ffffff"));
        assert_eq!(current(&omarchy), Some(Pack::Omarchy));
        assert_eq!(apply(&omarchy, Language::Mermaid, None), code);
        // In a fence, inside it.
        let fenced = apply(
            "```mermaid\npie\n```\n",
            Language::Mermaid,
            Some(Pack::Spec),
        );
        assert!(fenced.starts_with("```mermaid\n%% skin: spec"));
    }

    #[test]
    fn a_json_diagram_takes_the_omarchy_colors_as_a_style() {
        let code = "@startjson\n{\"a\": 1}\n@endjson\n";
        let text = apply(code, Language::PlantUml, Some(Pack::Omarchy));
        assert!(text.starts_with("@startjson\n' skin: omarchy (Omaspec)\n<style>\n"));
        assert!(text.contains("  BackGroundColor #121212\n"));
        assert!(text.contains("    LineColor #e68e0d\n"));
        assert!(text.ends_with("</style>\n' end of skin\n{\"a\": 1}\n@endjson\n"));
        assert!(!text.contains("skinparam"));
        assert_eq!(current(&text), Some(Pack::Omarchy));
        assert_eq!(apply(&text, Language::PlantUml, None), code);
        let yaml = apply(
            "@startyaml\na: 1\n@endyaml\n",
            Language::PlantUml,
            Some(Pack::Omarchy),
        );
        assert!(yaml.contains("\nyamlDiagram {\n") && !yaml.contains("skinparam"));
    }

    #[test]
    fn the_sketch_the_vivid_and_the_presentation_pack_carry_colors() {
        let code = "@startuml\n@enduml\n";
        let plain = apply(code, Language::PlantUml, Some(Pack::Plain));
        assert!(plain.contains("skinparam monochrome true\n"));
        assert!(plain.contains("skinparam StateBackgroundColor #FFFFFF\n"));
        assert!(plain.contains("skinparam NoteBorderColor #000000\n"));
        let sketch = apply(code, Language::PlantUml, Some(Pack::Sketch));
        assert!(sketch.contains("skinparam handwritten true\n"));
        assert!(
            sketch.contains("skinparam backgroundColor #FFFDF6\n"),
            "{sketch}"
        );
        assert!(sketch.contains("skinparam StateBackgroundColor #D0EBFF\n"));
        assert!(sketch.contains("skinparam NoteBackgroundColor #FFF3BF\n"));
        let vivid = apply(code, Language::PlantUml, Some(Pack::Vivid));
        assert!(vivid.contains("skinparam ClassBorderColor #2563EB\n"));
        assert!(vivid.contains("skinparam InterfaceBackgroundColor #EDE9FE\n"));
        assert!(vivid.contains("skinparam DatabaseBackgroundColor #DCFCE7\n"));
        assert!(!vivid.contains("handwritten"));
        let slides = apply(code, Language::PlantUml, Some(Pack::Presentation));
        assert!(slides.contains("skinparam roundCorner 12\n"));
        assert!(slides.contains("skinparam StateBackgroundColor #E8F0FE\n"));
        // Mermaid: the same colors as theme variables, the sketch keeps its look.
        let sketch = apply("pie\n", Language::Mermaid, Some(Pack::Sketch));
        assert!(sketch.contains(r##"{"look": "handDrawn", "theme": "base", "themeVariables": {"background": "#FFFDF6""##), "{sketch}");
        let vivid = apply("pie\n", Language::Mermaid, Some(Pack::Vivid));
        assert!(
            vivid.contains(r##""primaryBorderColor": "#2563EB""##)
                && vivid.ends_with("}}%%\npie\n"),
            "{vivid}"
        );
        let slides = apply("pie\n", Language::Mermaid, Some(Pack::Presentation));
        assert!(
            slides.contains(r##""fontSize": "18px", "background": "#FFFFFF""##)
                && slides.contains(r##""lineColor": "#3367D6""##),
            "{slides}"
        );
    }

    #[test]
    fn the_omarchy_pack_writes_the_colors() {
        let text = apply(
            "@startuml\n@enduml\n",
            Language::PlantUml,
            Some(Pack::Omarchy),
        );
        assert!(text.contains("skinparam backgroundColor #121212"));
        assert!(text.contains("skinparam ParticipantBorderColor #e68e0d"));
    }

    /// A sequence diagram's pack colors a destroyed participant's cross,
    /// by a style after the lifelines' color; any other diagram's has no
    /// `<style>`, which not every engine reads.
    #[test]
    fn the_omarchy_pack_colors_a_destroyed_participant_s_cross() {
        let pack = |code: &str| apply(code, Language::PlantUml, Some(Pack::Omarchy));
        let text = pack("@startuml\nA -> B\ndestroy B\n@enduml\n");
        let style = text.find("<style>").expect("a style");
        assert!(
            text.contains("    destroy {\n      LineColor #ff5f5f\n"),
            "{text}"
        );
        assert!(text.find("SequenceLifeLineBorderColor").unwrap() < style);
        assert!(style < text.find(PLANTUML_END).unwrap());
        for other in [
            // A sequence that destroys no one, and one this text does not
            // hold: what it includes may be a timing diagram.
            "@startuml\nA -> B\n@enduml\n",
            "@startuml\n!include t.iuml\n@enduml\n",
            "@startuml\n[*] --> A\n@enduml\n",
            "@startuml\ncomponent A\n@enduml\n",
            "@startuml\nrobust \"Web\" as W\n@enduml\n",
            "@startgantt\n[Build] lasts 2 days\n@endgantt\n",
        ] {
            assert!(!pack(other).contains("<style>"), "{other}");
        }
        // A pack already there is not what the diagram destroys: once its
        // body is only an include, the style goes.
        let skinned = text.replace("A -> B\ndestroy B\n", "!include t.iuml\n");
        assert!(skinned.contains("<style>") && !skinned.contains("destroy B"));
        assert!(!pack(&skinned).contains("<style>"), "{}", pack(&skinned));
        for other in Pack::ALL.into_iter().filter(|p| *p != Pack::Omarchy) {
            let text = apply(
                "@startuml\nA -> B\n@enduml\n",
                Language::PlantUml,
                Some(other),
            );
            assert!(!text.contains("<style>"), "{other:?}");
        }
    }

    /// A class diagram's circles take the pack's colors by a style, an
    /// entity's a class's, the letter and the border too; the native
    /// engine draws them so.
    #[test]
    fn the_omarchy_pack_colors_the_circles_of_classes() {
        let colors = Colors {
            spots: Spots {
                class: "#00aa00",
                interface: "#aa00aa",
                abstract_class: "#00aaaa",
                enumeration: "#aaaa00",
                annotation: "#aa0000",
                letter: "#111111",
            },
            ..COLORS
        };
        let code = "@startuml\nclass C\ninterface I\nentity E {\n  id\n}\n@enduml\n";
        let (range, block) = edit(code, Language::PlantUml, Some(Pack::Omarchy), &colors).unwrap();
        let text = format!("{}{block}{}", &code[..range.start], &code[range.end..]);
        assert!(
            text.contains("  spotEntity {\n    BackgroundColor #00aa00\n    FontColor #111111\n"),
            "{text}"
        );
        assert!(text.contains("spot {\n  LineColor #e68e0d\n"), "{text}");
        // The kinds that keep PlantUML's fills keep a letter that reads on
        // them, whatever the theme's text.
        let code = "@startuml\nstruct S\ndataclass D\n@enduml\n";
        let (range, block) = edit(code, Language::PlantUml, Some(Pack::Omarchy), &colors).unwrap();
        let packed = format!("{}{block}{}", &code[..range.start], &code[range.end..]);
        let drawn = omaspec_uml::render(&packed).unwrap();
        let spot = |id: &str| {
            let at = drawn.find(&format!("id=\"spot-{id}\"")).expect(id);
            drawn[at..at + drawn[at..].find("</g>").unwrap()].to_owned()
        };
        assert!(
            spot("S").contains("fill=\"#000000\" font-weight=\"bold\""),
            "{drawn}"
        );
        assert!(
            spot("D").contains("fill=\"#FFFFFF\" font-weight=\"bold\""),
            "{drawn}"
        );
        let svg = omaspec_uml::render(&text).unwrap();
        for paint in [
            "fill=\"#00AA00\" stroke=\"#E68E0D\"",
            "fill=\"#AA00AA\"",
            "fill=\"#111111\"",
        ] {
            assert!(svg.contains(paint), "{paint}: {svg}");
        }
        // Lines alone make classes too.
        let lines = apply(
            "@startuml\nA <|-- B\n@enduml\n",
            Language::PlantUml,
            Some(Pack::Omarchy),
        );
        assert!(lines.contains("spotClass"), "{lines}");
    }

    #[test]
    fn custom_sketch_colors_apply_handwritten_look_in_both_languages() {
        let custom = Colors {
            background: "#fffdf6",
            surface: "#a5d8ff",
            text: "#1e1e1e",
            accent: "#1971c2",
            muted: "#868e96",
            note: "#ffec99",
            destroy: "#e03131",
            spots: PLANTUML_SPOTS,
        };
        let puml = "@startuml\n[*] --> Idle\n@enduml\n";
        let (_, block) = edit_sketch_in(puml, Language::PlantUml, &custom, None).unwrap();
        assert!(block.starts_with("' skin: sketch (Omaspec)\n"), "{block}");
        assert!(block.contains("skinparam handwritten true\n"), "{block}");
        assert!(
            block.contains("skinparam backgroundColor #fffdf6\n"),
            "{block}"
        );
        assert!(
            block.contains("skinparam StateBackgroundColor #a5d8ff\n"),
            "{block}"
        );
        assert!(
            block.contains("skinparam StateBorderColor #1971c2\n"),
            "{block}"
        );

        let mmd = "flowchart LR\n  A --> B\n";
        let (_, block) =
            edit_sketch_in(mmd, Language::Mermaid, &custom, Some("sans-serif")).unwrap();
        assert!(block.starts_with("%% skin: sketch (Omaspec)\n"), "{block}");
        assert!(block.contains("\"look\": \"handDrawn\""), "{block}");
        assert!(block.contains("\"primaryColor\": \"#a5d8ff\""), "{block}");
        assert!(
            block.contains("\"primaryBorderColor\": \"#1971c2\""),
            "{block}"
        );
        assert!(block.contains("\"fontFamily\": \"sans-serif\""), "{block}");
    }
}
