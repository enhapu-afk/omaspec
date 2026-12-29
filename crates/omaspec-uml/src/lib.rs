//! Native PlantUML engine: preprocessor, parser with source spans, layout
//! and SVG output, one diagram type at a time: sequence diagrams, activity
//! diagrams, state diagrams, structure diagrams (class, component, use
//! case, deployment and object), timing diagrams, Gantt charts, mind maps,
//! WBS diagrams, JSON diagrams and formulas so far. `@startflow` is Omaspec's own
//! signal-flow diagram, `@startstorymap` its story map and
//! `@startcapabilities` its capability map: PlantUML has no such types, and
//! a line it declines is not sent to the Java PlantUML.
//!
//! It renders a diagram only when it understands every construct in it; for
//! anything else it declines and names the line, so the caller can fall back
//! to the Java PlantUML or show the reason. Filled in track N of the roadmap
//! (see `docs/adr/0004-native-plantuml.md`).

pub mod activity;
pub mod actors;
mod annotations;
pub mod architecture;
pub mod block;
pub mod c4;
pub mod capabilities;
pub mod chart;
pub mod click;
mod color;
mod common;
pub mod curve;
pub mod ditaa;
pub mod embedded;
pub mod er;
pub mod flow;
pub mod fold;
pub mod formula;
pub mod gantt;
mod geom;
pub mod gitgraph;
pub mod graph;
pub mod hand;
mod icons;
pub mod ishikawa;
pub mod journey;
pub mod json;
pub mod kanban;
pub mod map;
pub mod marble;
mod metrics;
pub mod network;
mod own_skin;
pub mod pages;
pub mod pie;
pub mod plot;
mod preprocess;
pub mod railroad;
pub mod repaint;
pub mod salt;
pub mod sequence;
mod sheet;
mod sketch;
mod source;
pub mod state;
pub mod storymap;
pub mod structure;
mod style;
mod svg;
pub mod table;
mod text;
pub mod timeline;
pub mod timing;
pub mod tree;
pub mod yaml;

// The Mermaid drawer in omaspec-render lays out flowcharts on the same
// graph and draws with the same canvas. The modules stay private.
pub use annotations::TITLE_PART;
pub use color::{Color, Paint, parse as parse_color};
pub use common::{Mention, NO_LINE, lines_away, unseen};
pub use icons::{open_iconic_names, unknown_open_iconic};
pub use svg::{
    Align, Canvas, FACE, FRAME_PARTS, GRID, Given, HAND_FONT, ICON, INTER_FACES, LINES, Layer,
    MONO_FACES, NAMED, PART, SANS_FACES, SERIF_FACES, SPOT, Stroke, element, faces,
    glides_by_parts, has_parts, is_icon, notes_part, numbered, part_groups, part_id, part_name,
    part_of_id, prefix_classes, push_written, remap_source_lines, unmarked, without_lines,
    without_parts,
};
pub use text::{
    Block, Family, Font, Link, Style, Written, block as measure_text, creole_link, emoji,
    measure as measure_run, styled as measure_styled, styled_linked as measure_styled_linked,
};

/// Why the engine did not draw a diagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declined {
    /// Zero-based line of the first construct the engine does not know,
    /// when a single line is to blame.
    pub line: Option<usize>,
    pub reason: String,
    /// Whether PlantUML refuses it too: a mistake in the diagram, which no
    /// other engine draws, rather than something this one does not know
    /// yet.
    pub refused: bool,
}

impl Declined {
    pub(crate) fn at(line: usize, reason: impl Into<String>) -> Self {
        Self {
            line: Some(line),
            reason: reason.into(),
            refused: false,
        }
    }

    /// A mistake PlantUML refuses too, at `line`.
    pub(crate) fn refused(line: usize, reason: impl Into<String>) -> Self {
        Self {
            refused: true,
            ..Self::at(line, reason)
        }
    }
}

/// A parsed diagram of one of the types the engine draws.
#[derive(Debug, Clone, PartialEq)]
pub enum Diagram {
    Sequence(sequence::Diagram),
    Activity(activity::Diagram),
    State(state::Diagram),
    MindMap(tree::MindMap),
    Wbs(tree::Wbs),
    Structure(structure::Diagram),
    Timing(timing::Diagram),
    Gantt(gantt::Diagram),
    /// `@startchart`: boxed, as its axes make it the largest.
    Chart(Box<plot::Diagram>),
    Flow(flow::Diagram),
    StoryMap(storymap::Diagram),
    Capabilities(capabilities::Diagram),
    Json(json::Diagram),
    Formula(formula::Diagram),
    Network(network::Diagram),
    Salt(salt::Diagram),
    /// EBNF and regular expressions.
    Railroad(railroad::Diagram),
    Ditaa(ditaa::Diagram),
    /// Standalone reference pages (`colors`, `skinparameters`, `listopeniconic`,
    /// `listsprite`, `stdlib`, `version`) and `@startcreole`.
    Page(pages::Diagram),
}

pub use preprocess::{Included, Includes, library_missing};
pub use source::{Line, front_title, start_words, unescape_double_quoted, unquote_yaml};
pub use text::as_mermaid;

/// Parses `source`, or declines. The preprocessor runs first; `!include`
/// declines, since nothing says where the diagram is.
pub fn parse(source: &str) -> Result<Diagram, Declined> {
    parse_with(source, None)
}

/// Parses `source`, reading its `!include`s through `includes`.
pub fn parse_with(source: &str, includes: Option<&dyn Includes>) -> Result<Diagram, Declined> {
    let (kind, mut raw) = source::body(source)?;
    // C4-PlantUML is known by name, its include taken out before the
    // others are read.
    let c4 = kind == source::Kind::Uml && structure::c4::take(&mut raw)?;
    // So is Archimate-PlantUML.
    let archimate = kind == source::Kind::Uml && !c4 && structure::archimate::take(&mut raw);
    let expanded = preprocess::run(&raw, includes)?;
    let lines: Vec<source::Line> = match &expanded {
        Some(expanded) => expanded.iter().map(preprocess::Owned::line).collect(),
        None => raw,
    };
    // Sprites taken out, each use carrying its pixels; data, a grammar or
    // a drawing in characters has none, so `<$` there is its own text.
    let words = !matches!(
        kind,
        source::Kind::Json
            | source::Kind::Yaml
            | source::Kind::Ebnf
            | source::Kind::Regex
            | source::Kind::Ditaa
            | source::Kind::Latex
            | source::Kind::Math
    );
    let sprited = if words {
        icons::sprite::take(&lines)?
    } else {
        None
    };
    let (lines, sprites) = match &sprited {
        Some((sprited, sprites)) => (
            sprited.iter().map(preprocess::Owned::line).collect(),
            Some(sprites),
        ),
        None => (lines, None),
    };
    Ok(match kind {
        source::Kind::Uml => match if c4 {
            Diagram::Structure(structure::c4::parse(&lines, sprites)?)
        } else if archimate {
            Diagram::Structure(structure::archimate::parse(&lines)?)
        } else {
            uml(&lines, sprites)?
        } {
            Diagram::State(mut d) => {
                d.frame.by_hand = hand::numbered(source);
                d.frame.held = hand::held(source);
                d.frame.unplaced = d.root.hold(&d.frame.held);
                d.frame.unplaced.extend(d.root.part(&hand::apart(source)));
                state::label_by_hand(&mut d.root, &hand::labels(source));
                Diagram::State(d)
            }
            Diagram::Structure(mut d) => {
                d.frame.by_hand = hand::numbered(source);
                d.frame.held = hand::held(source);
                d.frame.unplaced = d.root.hold(&d.frame.held);
                d.frame.unplaced.extend(d.root.part(&hand::apart(source)));
                structure::label_by_hand(&mut d.root, &hand::labels(source));
                Diagram::Structure(d)
            }
            other => other,
        },
        source::Kind::MindMap => Diagram::MindMap(tree::parse_mindmap(&lines)?),
        source::Kind::Wbs => Diagram::Wbs(tree::parse_wbs(&lines)?),
        source::Kind::Gantt => Diagram::Gantt(gantt::parse(&lines)?),
        source::Kind::Chart => Diagram::Chart(Box::new(plot::parse(&lines)?)),
        source::Kind::Flow => Diagram::Flow(flow::parse(&lines)?),
        source::Kind::StoryMap => Diagram::StoryMap(storymap::parse(&lines)?),
        source::Kind::Capabilities => Diagram::Capabilities(capabilities::parse(&lines)?),
        source::Kind::Json => Diagram::Json(json::parse(&lines)?),
        source::Kind::Network => Diagram::Network(network::parse(&lines)?),
        source::Kind::Salt => Diagram::Salt(salt::parse(&lines)?),
        source::Kind::Ebnf => Diagram::Railroad(railroad::ebnf::parse(&lines)?),
        source::Kind::Regex => Diagram::Railroad(railroad::regex::parse(&lines)?),
        source::Kind::Ditaa => Diagram::Ditaa(ditaa::parse(&lines, source)?),
        source::Kind::Yaml => Diagram::Json(yaml::parse(&lines)?),
        source::Kind::Latex => Diagram::Formula(formula::parse(&lines, formula::Notation::Latex)?),
        source::Kind::Math => Diagram::Formula(formula::parse(&lines, formula::Notation::Ascii)?),
        source::Kind::Creole => Diagram::Page(pages::parse_creole(&lines)?),
    })
}

/// The type of an `@startuml` diagram.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UmlType {
    Timing,
    Activity,
    State,
    Structure,
    /// `nwdiag { … }`: a network diagram.
    Network,
    /// `salt` and a window: a wireframe.
    Salt,
    /// Standalone command (`colors`, `skinparameters`, `listopeniconic`, `listsprite`, `stdlib`).
    Page,
    /// What no other type claims, as in PlantUML.
    Sequence,
    /// Nothing but what goes around every diagram: a title, a legend,
    /// skinparams. Drawn as an empty sequence diagram.
    Empty,
}

/// Whether `source` is a C4-PlantUML diagram: an `@startuml` that
/// includes the library (`!include <C4/C4_Container>`).
pub fn is_c4(source: &str) -> bool {
    match source::body(source) {
        Ok((source::Kind::Uml, mut raw)) => structure::c4::take(&mut raw).unwrap_or(true),
        _ => false,
    }
}

/// Whether `source` is an Archimate-PlantUML diagram: an `@startuml` that
/// includes the library (`!include <archimate/Archimate>`).
pub fn is_archimate(source: &str) -> bool {
    match source::body(source) {
        Ok((source::Kind::Uml, mut raw)) => structure::archimate::take(&mut raw),
        _ => false,
    }
}

/// The type the engine parses `source` as; `None` if it is no `@startuml`
/// diagram or its body cannot be read. Lint, outline and the state
/// machines go by this, so they never read a diagram as another type than
/// the picture shows. If the preprocessor declines, the lines as written
/// decide, so a diagram left to the Java PlantUML still has a type.
pub fn uml_type(source: &str) -> Option<UmlType> {
    let (source::Kind::Uml, mut raw) = source::body(source).ok()? else {
        return None;
    };
    if structure::c4::take(&mut raw).unwrap_or(true) || structure::archimate::take(&mut raw) {
        return Some(UmlType::Structure);
    }
    Some(match preprocess::run(&raw, None) {
        Ok(Some(expanded)) => decide(
            &expanded
                .iter()
                .map(preprocess::Owned::line)
                .collect::<Vec<_>>(),
        ),
        _ => decide(&raw),
    })
}

/// Every line of the first diagram in `source` its reader reads, each
/// with its line in `source`: without comments and blank lines, with what
/// [`element_lines`] leaves out. An action's text runs on through them.
/// `None` if the body cannot be read.
pub fn body_lines(source: &str) -> Option<Vec<Line<'_>>> {
    source::body(source).ok().map(|(_, lines)| lines)
}

/// The lines of the first diagram in `source` that may hold its
/// elements, as written, each with its line in `source`: without comments,
/// blank lines, multi-line notes, legends, titles and styles, and without
/// the bodies of classes, objects and skinparams. The engine decides the
/// type by these lines; lint and outline read them so that they skip the
/// same blocks. `None` if the body cannot be read.
pub fn element_lines(source: &str) -> Option<Vec<Line<'_>>> {
    let (_, raw) = source::body(source).ok()?;
    Some(common::deciding(&raw))
}

/// The type of an `@startuml` diagram, by its deciding lines.
/// The lines that decide a diagram's type: neither the words of a note, a
/// legend or a title, nor a one-line title, which stays in the element
/// lines (the outline reads it): `title Sidewa[*] --> Idle` is title text,
/// and PlantUML draws a class diagram.
fn deciding<'a>(lines: &[source::Line<'a>]) -> Vec<source::Line<'a>> {
    common::deciding(lines)
        .into_iter()
        .filter(|line| !common::one_line_frame(line.text))
        .collect()
}

fn decide(lines: &[source::Line]) -> UmlType {
    let deciding = deciding(lines);
    // A timing keyword wins: `rectangle` is a timing row only once the
    // diagram is already a timing diagram, and on its own it stays a
    // structure diagram.
    if network::is_network(&deciding) {
        UmlType::Network
    } else if salt::is_salt(&deciding) {
        UmlType::Salt
    } else if timing::is_timing(&deciding) {
        UmlType::Timing
    } else if activity::is_activity(&deciding) {
        UmlType::Activity
    } else if state::is_state(&deciding) {
        UmlType::State
    } else if structure::is_structure(&deciding) {
        UmlType::Structure
    } else if pages::is_page(&deciding) {
        UmlType::Page
    } else if only_frame(lines) {
        UmlType::Empty
    } else {
        UmlType::Sequence
    }
}

/// Whether `lines` hold nothing but the lines every type takes the same
/// way; it stops at the first other line.
fn only_frame(lines: &[source::Line]) -> bool {
    let mut frame = common::Frame::default();
    let mut at = 0;
    while at < lines.len() {
        match frame.line(lines, at) {
            Ok(Some(next)) => at = next,
            _ => return false,
        }
    }
    true
}

/// Parses an `@startuml` diagram as the type its deciding lines name.
fn uml(
    lines: &[source::Line],
    sprites: Option<&std::collections::HashMap<String, icons::sprite::Sprite>>,
) -> Result<Diagram, Declined> {
    Ok(match decide(lines) {
        UmlType::Timing => Diagram::Timing(timing::parse(lines)?),
        // The old syntax (`(*) --> "Action"`) is a graph, which the state
        // diagram's engine lays out.
        UmlType::Activity if state::legacy::is_legacy(&deciding(lines)) => {
            Diagram::State(state::legacy::parse(lines)?)
        }
        UmlType::Activity => Diagram::Activity(activity::parse(lines)?),
        UmlType::State => Diagram::State(state::parse(lines)?),
        UmlType::Structure => Diagram::Structure(structure::parse(lines)?),
        UmlType::Network => Diagram::Network(network::parse(lines)?),
        UmlType::Salt => Diagram::Salt(salt::parse(lines)?),
        UmlType::Page => Diagram::Page(pages::parse(lines, sprites)?),
        UmlType::Sequence | UmlType::Empty => Diagram::Sequence(sequence::parse(lines)?),
    })
}

/// Draws `source` as SVG, or declines. The renderer uses the Java
/// PlantUML for the other types if it is installed.
pub fn render(source: &str) -> Result<String, Declined> {
    render_with(source, None)
}

/// Draws `source` as SVG, reading its `!include`s through `includes`.
pub fn render_with(source: &str, includes: Option<&dyn Includes>) -> Result<String, Declined> {
    render_mapped(source, includes).map(|(svg, _)| svg)
}

/// Draws the state machine `source` with `marks` over it: what a trace
/// took, and what it never took. Any other diagram declines.
pub fn render_marked(
    source: &str,
    includes: Option<&dyn Includes>,
    marks: &state::Marks,
) -> Result<(String, map::Map), Declined> {
    icons::raster::within(source, includes, || match parse_with(source, includes)? {
        Diagram::State(mut d) => {
            d.fold(&fold::read(source));
            d.mark(marks);
            embedded::within(embedded::skin_of(&d.frame), || state::draw_mapped(&d))
        }
        _ => Err(Declined {
            line: None,
            reason: "only a state diagram has transitions to mark".to_owned(),
            refused: false,
        }),
    })
}

/// The state machine `source` as `table`, its state-event matrix, drawn
/// in the look of its states ([`state::draw_table`]): the title and the
/// skin of the diagram, the table in place of the graph.
pub fn render_table(
    source: &str,
    includes: Option<&dyn Includes>,
    table: &table::Table,
) -> Result<(String, map::Map), Declined> {
    icons::raster::within(source, includes, || match parse_with(source, includes)? {
        Diagram::State(d) => {
            embedded::within(embedded::skin_of(&d.frame), || state::draw_table(&d, table))
        }
        Diagram::Structure(d) => embedded::within(embedded::skin_of(&d.frame), || {
            structure::draw_table(&d, table)
        }),
        Diagram::Flow(d) => {
            embedded::within(embedded::skin_of(&d.frame), || flow::draw_table(&d, table))
        }
        _ => Err(Declined {
            line: None,
            reason: "only a state machine or structure diagram has a matrix table".to_owned(),
            refused: false,
        }),
    })
}

/// Draws the state machine `source` as its life cycle on a ring, reading
/// its `!include`s through `includes` ([`state::draw_orbit`]).
pub fn render_orbit(
    source: &str,
    includes: Option<&dyn Includes>,
) -> Result<(String, map::Map), Declined> {
    icons::raster::within(source, includes, || match parse_with(source, includes)? {
        Diagram::State(mut d) => {
            // What recorded traces cover, marked on the ring as in the
            // diagram.
            if let Some(marks) = state::Marks::read(source) {
                d.mark(&marks);
            }
            embedded::within(embedded::skin_of(&d.frame), || state::draw_orbit(&d))
        }
        _ => Err(Declined {
            line: None,
            reason: "only a state diagram has a life cycle to draw on a ring".to_owned(),
            refused: false,
        }),
    })
}

/// Draws `source` as SVG, reading its `!include`s through `includes`, and
/// says where its states, transitions and messages are in it. The map of
/// the other types is empty.
pub fn render_mapped(
    source: &str,
    includes: Option<&dyn Includes>,
) -> Result<(String, map::Map), Declined> {
    icons::raster::within(source, includes, || {
        let diagram = parse_with(source, includes)?;
        embedded::within(skin_of(&diagram), || draw_mapped(diagram, source))
    })
}

/// The skinparams of `diagram` as lines, for the diagrams inside it.
fn skin_of(diagram: &Diagram) -> Vec<String> {
    let frame = match diagram {
        Diagram::Sequence(d) => &d.frame,
        Diagram::Activity(d) => &d.frame,
        Diagram::State(d) => &d.frame,
        Diagram::MindMap(d) => &d.frame,
        Diagram::Wbs(d) => &d.frame,
        Diagram::Structure(d) => &d.frame,
        Diagram::Timing(d) => &d.frame,
        Diagram::Gantt(d) => &d.frame,
        Diagram::Chart(d) => &d.frame,
        Diagram::Flow(d) => &d.frame,
        Diagram::StoryMap(d) => &d.frame,
        Diagram::Capabilities(d) => &d.frame,
        Diagram::Json(d) => &d.frame,
        Diagram::Network(d) => &d.frame,
        Diagram::Salt(d) => &d.frame,
        Diagram::Railroad(d) => &d.frame,
        Diagram::Ditaa(d) => &d.frame,
        Diagram::Page(d) => &d.frame,
        Diagram::Formula(_) => return Vec::new(),
    };
    embedded::skin_of(frame)
}

/// [`render_mapped`] once `diagram` is read from `source`.
fn draw_mapped(diagram: Diagram, source: &str) -> Result<(String, map::Map), Declined> {
    let unmapped = |svg: Result<String, Declined>| svg.map(|svg| (svg, map::Map::default()));
    match diagram {
        Diagram::Sequence(d) => sequence::draw_mapped(&d),
        Diagram::State(mut d) => {
            d.fold(&fold::read(source));
            // The pane's marks: what recorded traces cover.
            if let Some(marks) = state::Marks::read(source) {
                d.mark(&marks);
            }
            state::draw_mapped(&d)
        }
        Diagram::Activity(d) => activity::draw_mapped(&d),
        Diagram::MindMap(mut d) => {
            d.fold(&fold::read(source));
            tree::draw_mindmap_mapped(&d)
        }
        Diagram::Wbs(mut d) => {
            d.fold(&fold::read(source));
            tree::draw_wbs_mapped(&d)
        }
        Diagram::Structure(mut d) => {
            d.fold(&fold::read(source));
            structure::draw_mapped(&d)
        }
        Diagram::Timing(d) => timing::draw_mapped(&d),
        Diagram::Gantt(d) => gantt::draw_mapped(&d),
        Diagram::Chart(d) => plot::draw_mapped(&d),
        Diagram::Flow(d) => unmapped(flow::draw(&d)),
        Diagram::StoryMap(d) => storymap::draw_mapped(&d),
        Diagram::Capabilities(d) => capabilities::draw_mapped(&d),
        Diagram::Json(mut d) => {
            d.fold(&fold::read(source));
            // The pane's view over the file's skinparam.
            if fold::nested(source) {
                d.frame.skinparams.push(common::Skinparam {
                    key: "jsonLayout".to_owned(),
                    value: "nested".to_owned(),
                    line: 0,
                    declared: None,
                });
            }
            json::draw_mapped(&d)
        }
        Diagram::Formula(d) => unmapped(formula::draw(&d)),
        Diagram::Network(d) => unmapped(network::draw(&d)),
        Diagram::Salt(d) => salt::draw_mapped(&d),
        Diagram::Railroad(d) => unmapped(railroad::draw(&d)),
        Diagram::Ditaa(d) => unmapped(ditaa::draw(&d)),
        Diagram::Page(d) => pages::draw_mapped(&d),
    }
}

/// A map of cards made from `branches`
/// (`docs/adr/0026-the-map-is-made.md`), in the look of `skin`: a WBS
/// whose `skinparam` lines color it, its own boxes left aside. The map
/// says where the cards are.
pub fn render_branches(
    skin: &str,
    branches: &[tree::Branch],
    tiles: &tree::Tiles,
) -> Result<(String, map::Map), Declined> {
    match parse_with(skin, None)? {
        Diagram::Wbs(d) => tree::draw_branches(branches, &d.frame.skinparams, tiles),
        _ => Err(Declined::at(0, "a map takes its look from a WBS")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(source: &str) -> &'static str {
        match parse(source) {
            Ok(Diagram::Sequence(_)) => "sequence",
            Ok(Diagram::Activity(_)) => "activity",
            Ok(Diagram::State(_)) => "state",
            Ok(Diagram::Structure(_)) => "structure",
            Ok(Diagram::Timing(_)) => "timing",
            Ok(Diagram::Flow(_)) => "flow",
            Ok(_) => "other",
            Err(err) => panic!("{source}: {err:?}"),
        }
    }

    #[test]
    fn the_map_lies_on_the_picture_and_grows_with_scale() {
        let mapped = |head: &str| {
            let source = format!(
                "@startuml\n{head}\n[*] --> Idle\nIdle --> Busy : go\nBusy --> [*]\n@enduml\n"
            );
            render_mapped(&source, None).unwrap()
        };
        let (svg, map) = mapped("");
        let size = |svg: &str, attr: &str| -> f32 {
            let at = svg.find(&format!("{attr}=\"")).unwrap() + attr.len() + 2;
            svg[at..].split('"').next().unwrap().parse().unwrap()
        };
        let (w, h) = (size(&svg, "width"), size(&svg, "height"));
        let names: Vec<&str> = map.states.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["", "Idle", "Busy", ""]);
        for spot in &map.states {
            let r = spot.rect;
            assert!(
                r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= w && r.y + r.h <= h,
                "{spot:?}"
            );
        }
        assert_eq!(
            map.transitions.iter().map(|t| t.line).collect::<Vec<_>>(),
            [2, 3, 4]
        );
        // `Idle` lies above `Busy`, and the route between them leads down.
        let go = &map.transitions[1].points;
        assert!(go.first().unwrap().1 < go.last().unwrap().1);

        let (_, double) = mapped("scale 2");
        let (a, b) = (map.states[1].rect, double.states[1].rect);
        assert!((b.x - 2.0 * a.x).abs() < 0.5 && (b.w - 2.0 * a.w).abs() < 0.5);

        let (_, seq) =
            render_mapped("@startuml\nA -> B : hi\nB --> A : ok\n@enduml\n", None).unwrap();
        let lines: Vec<usize> = seq.messages.iter().map(|m| m.line).collect();
        assert_eq!(lines, [1, 2]);
        assert!(seq.messages[0].bottom <= seq.messages[1].top + 0.01);
    }

    /// Reads one picture, `logo.png`, a PNG of 40 by 30 pixels.
    struct Logo;
    impl Includes for Logo {
        fn read(&self, path: &str, _: Option<&str>) -> Result<Included, String> {
            match path {
                "inc.iuml" => Ok(Included {
                    key: path.to_owned(),
                    text: "C -> D : <img:logo.png>".to_owned(),
                }),
                _ => Err(format!("`{path}` is not there")),
            }
        }
        fn picture(&self, path: &str) -> Result<Vec<u8>, String> {
            let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
            png.extend(40u32.to_be_bytes());
            png.extend(30u32.to_be_bytes());
            (path == "logo.png")
                .then_some(png)
                .ok_or_else(|| format!("`{path}` is not there"))
        }
    }

    #[test]
    fn a_picture_in_text_is_embedded_or_said_missing() {
        let source = "@startuml\nA -> B : <img:logo.png> and <img gone.png{scale=2}>\n@enduml\n";
        let (svg, _) = render_mapped(source, Some(&Logo)).unwrap();
        assert_eq!(svg.matches("<image ").count(), 1, "{svg}");
        assert!(
            svg.contains(r#"width="40" height="30" preserveAspectRatio="none" href="data:image/png;base64,iVBORw0KGgo"#),
            "{svg}"
        );
        assert!(svg.contains("(cannot read gone.png)"), "{svg}");
        // Halved, and nothing read where nothing says where the diagram is.
        let half = source.replace("logo.png>", "logo.png{scale=0.5}>");
        let (svg, _) = render_mapped(&half, Some(&Logo)).unwrap();
        assert!(svg.contains(r#"width="20" height="15""#), "{svg}");
        let (svg, _) = render_mapped(source, None).unwrap();
        assert!(!svg.contains("<image "), "{svg}");
        assert!(svg.contains("(cannot read logo.png)"), "{svg}");
        // Named by an included file, and in a diagram inside a note (found
        // in review, 2026-11-24).
        let included = "@startuml\n!include inc.iuml\n@enduml\n";
        let (svg, _) = render_mapped(included, Some(&Logo)).unwrap();
        assert_eq!(svg.matches("<image ").count(), 1, "{svg}");
        let inside = "@startuml\nA -> B : <img:logo.png>\nnote right\n{{\nC -> D : <img:logo.png>\n}}\nend note\n@enduml\n";
        let (svg, _) = render_mapped(inside, Some(&Logo)).unwrap();
        assert!(!svg.contains("cannot read"), "{svg}");
    }

    #[test]
    fn bodies_notes_and_messages_do_not_pick_the_type() {
        for (source, expected) in [
            (
                "class Foo {\n  #id : int\n  state : OrderState\n  Clock clock\n}\nenum Mode {\n  START\n  STOP\n}\nFoo --> Mode",
                "structure",
            ),
            (
                "clock -> server : tick\nserver --> clock : tock",
                "sequence",
            ),
            (
                "Alice -> Bob : hi\nnote over Alice\nbinary data here\nend note",
                "sequence",
            ),
            (
                "[*] --> Analog\nAnalog --> Clock : t\nClock : entry / tick",
                "state",
            ),
            (":Status: OK;\n:Step 2: open the log;", "activity"),
            (":Status: x-ray;", "activity"),
            ("clock clk with period 1\nrobust \"Web\" as W", "timing"),
            ("binary EN\n@0\nEN is high", "timing"),
            (":User: --> (Login)", "structure"),
            (":User: o-- (Login)", "structure"),
        ] {
            let source = format!("@startuml\n{source}\n@enduml\n");
            assert_eq!(kind(&source), expected, "{source}");
        }
    }

    #[test]
    fn a_leading_use_case_or_component_is_a_structure_diagram() {
        for (source, expected) in [
            ("(Login) -- User", "structure"),
            ("[Order] --> [Billing]", "structure"),
            ("[Xserver] ..> [Shop]", "structure"),
            ("[o-> A : in\nA -> B", "sequence"),
            ("[-> A : in", "sequence"),
        ] {
            let source = format!("@startuml\n{source}\n@enduml\n");
            assert_eq!(kind(&source), expected, "{source}");
        }
    }

    #[test]
    fn an_unusual_first_line_is_typed_by_what_it_is() {
        let of = |source: &str| uml_type(&format!("@startuml\n{source}\n@enduml\n"));
        for (source, kind) in [
            (":First Actor:\nactor :Last actor: as P", UmlType::Structure),
            ("Entity01 }|..|| Entity02", UmlType::Structure),
            ("Class21 #-- Class22", UmlType::Structure),
            ("-class \"Private\" {\n}", UmlType::Structure),
            ("- exception Oops", UmlType::Structure),
            ("- first step\n- entity check\n- last", UmlType::Activity),
            ("- class check\n- first step", UmlType::Activity),
            ("- dataclass D\n- stereotype S", UmlType::Structure),
            ("usecase UC1 as \"many\n==\nlines\"\n", UmlType::Structure),
            ("folder f [\n====\nwords\n]", UmlType::Structure),
            (
                ":a: --> (case)\nnewpage\n:b: --> (other)",
                UmlType::Structure,
            ),
        ] {
            assert_eq!(of(source), Some(kind), "{source}");
        }
        // The same `@startuml` twice opens no second diagram.
        assert!(render("@startuml\n@startuml\nA -> B\n@enduml\n").is_ok());
        // Standalone reference pages and `@startcreole` render natively.
        for page in [
            "@startuml\ncolors\n@enduml\n",
            "@startuml\ncolors Chocolate\n@enduml\n",
            "@startuml\nskinparameters\n@enduml\n",
            "@startuml\nlistopeniconic\n@enduml\n",
            "@startuml\nstdlib\n@enduml\n",
            "@startuml\nversion\n@enduml\n",
            "@startcreole\n= Creole\n* **Bold** and //italic//\n----\n| A | B |\n@endcreole\n",
        ] {
            let svg = render(page).unwrap_or_else(|e| panic!("{page}: {e:?}"));
            assert!(svg.contains("<svg"), "{page}");
        }
    }

    #[test]
    fn the_type_without_a_picture() {
        let of = |source: &str| uml_type(&format!("@startuml\n{source}\n@enduml\n"));
        assert_eq!(of("hide empty description\nA --> B"), Some(UmlType::State));
        // The preprocessor declines without the files, the lines still decide.
        assert_eq!(of("!include parts.puml\n[*] --> A"), Some(UmlType::State));
        assert_eq!(of("!$who = \"A\"\n:$who works;"), Some(UmlType::Activity));
        assert_eq!(of(""), Some(UmlType::Empty));
        assert_eq!(
            of("title Soon\nskinparam shadowing false"),
            Some(UmlType::Empty)
        );
        assert_eq!(of("title Soon\nA -> B"), Some(UmlType::Sequence));
        // A `[*]` that only a title holds is the title's text. The arrows
        // beside it are not a state machine; PlantUML draws a class diagram.
        assert_eq!(
            of("left to right direction\ntitle Sidewa[*] --> Idle\nIdle --> Busy : go"),
            Some(UmlType::Sequence)
        );
        assert_eq!(
            of("title Side[*]ways\n[*] --> Idle\nIdle --> Busy"),
            Some(UmlType::State)
        );
        assert_eq!(uml_type("@startmindmap\n* a\n@endmindmap"), None);
        assert_eq!(uml_type("@startsalt\n{\n}\n@endsalt"), None);
    }

    #[test]
    fn data_and_grammars_keep_their_dollars() {
        // `<$` in data or a regular expression is its own text, no sprite.
        assert!(parse("@startjson\n{\"tpl\": \"<$name>\"}\n@endjson\n").is_ok());
        assert!(parse("@startregex\n/^.*<$tag/\n@endregex\n").is_ok());
        // A participant named `sprite` sends a message.
        assert!(parse("@startuml\nsprite -> Engine : draw\n@enduml\n").is_ok());
    }
}
