//! Mermaid through mmdr, and Omaspec's own drawers where they draw the
//! diagram.

mod architecture;
mod block;
mod c4;
mod chart;
mod class;
mod er;
mod failure;
mod gantt;
mod gitgraph;
mod head;
mod journey;
mod kanban;
mod layered;
mod marble;
mod mindmap;
mod pie;
mod repair;
mod requirement;
mod sequence;
mod state;
mod swimlane;
mod timeline;

use std::borrow::Cow;

use mermaid_rs_renderer::{
    DiagramKind, ParseError, RenderOptions, Theme, compute_layout, parse_mermaid_strict, render_svg,
};
use omaspec_core::lang::mermaid_body;

use crate::{Engine, Map, RenderError};

/// Why Omaspec left a Mermaid diagram to mmdr. The diagram still draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MermaidDeclined {
    /// Zero-based line in the source as given, when one line is to blame.
    pub line: Option<usize>,
    /// What an agent can change so Omaspec draws the diagram itself.
    pub reason: String,
}

/// Whether Omaspec draws this Mermaid diagram.
///
/// `Ok(None)` means Omaspec draws it. `Ok(Some(_))` means mmdr draws it
/// instead. `Err` means nothing could be drawn; the error is the same one
/// [`render`] returns.
pub fn coverage(source: &str) -> Result<Option<MermaidDeclined>, RenderError> {
    draw(source).map(|drawn| drawn.declined)
}

struct Drawn {
    svg: String,
    map: Map,
    declined: Option<MermaidDeclined>,
}

/// The SVG for a Mermaid source. A ```` ```mermaid ```` fence is removed
/// first; error lines refer to the source as given.
#[cfg(test)]
pub fn render(source: &str) -> Result<String, RenderError> {
    draw(source).map(|drawn| drawn.svg)
}

/// The SVG for a Mermaid source, the engine that drew it, and where its
/// messages are in it, on the lines of the source as given.
pub fn render_mapped(source: &str) -> Result<(String, Engine, Map), RenderError> {
    draw(source).map(|drawn| {
        let engine = match drawn.declined {
            None => Engine::NativeMermaid,
            Some(_) => Engine::Mermaid,
        };
        (drawn.svg, engine, drawn.map)
    })
}

/// Blocks nested deeper than this are refused: no diagram needs them, and
/// the layouts go into nested states and subgraphs by recursion, so a
/// file nested thousands deep would overflow the stack and end the
/// program.
const MAX_NESTING: usize = 100;

fn draw(source: &str) -> Result<Drawn, RenderError> {
    draw_with(source, Over::Nothing)
}

/// The state machine `source` with `marks` over it, on the lines of the
/// source; only Omaspec's own drawer draws marks, so a diagram mmdr
/// would draw is an error.
pub fn render_marked(
    source: &str,
    marks: &omaspec_uml::state::Marks,
) -> Result<(String, Map), RenderError> {
    let (_, offset) = mermaid_body(source);
    let shifted = fenced_marks(marks, offset);
    let drawn = draw_with(source, Over::Marks(&shifted))?;
    match drawn.declined {
        None => Ok((drawn.svg, drawn.map)),
        Some(_) => Err(RenderError::Unavailable {
            line: None,
            reason: "only a state diagram Omaspec draws itself has transitions to mark".into(),
        }),
    }
}

/// `marks` on the lines of the source, on those inside its fence.
fn fenced_marks(marks: &omaspec_uml::state::Marks, offset: usize) -> omaspec_uml::state::Marks {
    omaspec_uml::state::Marks {
        transitions: marks
            .transitions
            .iter()
            .filter_map(|(&line, &mark)| Some((line.checked_sub(offset)?, mark)))
            .collect(),
        ..marks.clone()
    }
}

/// The state machine `source` as `table`, its state-event matrix, whose
/// lines are those of the source, drawn in the look of its states.
pub fn render_table(
    source: &str,
    table: &omaspec_uml::table::Table,
) -> Result<(String, Map), RenderError> {
    let (_, offset) = mermaid_body(source);
    let mut shifted = table.clone();
    for cell in shifted.rows.iter_mut().flat_map(|row| &mut row.cells) {
        for (_, line) in &mut cell.lines {
            *line = line.and_then(|line| line.checked_sub(offset));
        }
    }
    let drawn = draw_with(source, Over::Table(&shifted))?;
    match drawn.declined {
        None => Ok((drawn.svg, drawn.map)),
        // Why, where the engine says it.
        Some(_) => {
            let (body, offset) = mermaid_body(source);
            let why = omaspec_uml::state::from_mermaid(body)
                .and_then(|diagram| omaspec_uml::state::draw_table(&diagram, &shifted).err());
            Err(match why {
                Some(declined) => RenderError::Unavailable {
                    line: declined.line.map(|line| line + offset),
                    reason: declined.reason,
                },
                None => RenderError::Unavailable {
                    line: None,
                    reason: "only a state diagram Omaspec draws itself has a table".into(),
                },
            })
        }
    }
}

/// What a state machine is drawn with or as, besides itself.
#[derive(Clone, Copy)]
pub(crate) enum Over<'a> {
    Nothing,
    /// Marks over it, on the lines of the fenced text.
    Marks(&'a omaspec_uml::state::Marks),
    /// Its table in place of it, on the lines of the fenced text.
    Table(&'a omaspec_uml::table::Table),
    /// Its life cycle on a ring in place of it, with what recorded
    /// traces cover marked on it.
    Orbit(Option<&'a omaspec_uml::state::Marks>),
}

/// A Mermaid state machine as its life cycle on a ring.
pub fn render_orbit(source: &str) -> Result<(String, Map), RenderError> {
    let drawn = draw_with(source, Over::Orbit(None))?;
    match drawn.declined {
        None => Ok((drawn.svg, drawn.map)),
        // Why, where the engine says it: a state diagram it reads with no
        // ring to draw.
        Some(_) => {
            let (body, offset) = mermaid_body(source);
            let why = omaspec_uml::state::from_mermaid(body)
                .and_then(|diagram| omaspec_uml::state::draw_orbit(&diagram).err());
            Err(match why {
                Some(declined) => RenderError::Unavailable {
                    line: declined.line.map(|line| line + offset),
                    reason: declined.reason,
                },
                None => RenderError::Unavailable {
                    line: None,
                    reason: "only a state diagram Omaspec draws itself has a life cycle on a ring"
                        .into(),
                },
            })
        }
    }
}

/// Subgraph ids marked `@{ view: collapsed }` in a Mermaid flowchart (REQ-154).
pub fn collapsed(source: &str) -> Vec<String> {
    let (fenced, _) = mermaid_body(source);
    let is_flowchart = head::header(fenced)
        .is_some_and(|header| head::names(&header, "flowchart") || head::names(&header, "graph"));
    if is_flowchart {
        layered::collapsed_ids(fenced)
    } else {
        Vec::new()
    }
}

fn draw_with(source: &str, over: Over) -> Result<Drawn, RenderError> {
    // Lines before the body belong to the fence.
    let (fenced, offset) = mermaid_body(source);
    // The pane's marks (`%% mark (Omaspec) …`): what recorded traces cover.
    let pane = match over {
        Over::Nothing | Over::Orbit(_) => {
            omaspec_uml::state::Marks::read(source).map(|marks| fenced_marks(&marks, offset))
        }
        _ => None,
    };
    let over = match over {
        Over::Nothing => pane.as_ref().map_or(over, Over::Marks),
        Over::Orbit(_) => Over::Orbit(pane.as_ref()),
        other => other,
    };
    if let Some(line) = too_deep(fenced) {
        return Err(RenderError::Diagram {
            engine: Engine::Mermaid,
            line: Some(line + offset),
            message: format!("blocks nest deeper than {MAX_NESTING} levels here"),
        });
    }
    if let Some(line) = init_too_deep(fenced) {
        return Err(RenderError::Diagram {
            engine: Engine::Mermaid,
            line: Some(line + offset),
            message: format!("a `%%{{init}}%%` value nests deeper than {MAX_NESTING} levels"),
        });
    }

    // Lines by hand (docs/adr/0016), on the lines of the fenced text.
    let hands = omaspec_uml::hand::numbered(fenced);
    let held = omaspec_uml::hand::held(fenced);
    let joined = one_line_init(fenced);
    // A note over several lines (`note right of X` … `end note`) is not a
    // construct mmdr reads. Joined onto one line, the same note is drawn.
    let folded = fold_multiline_notes(&joined);
    let body = folded.as_ref();

    // mmdr is young and has panicking code paths; a bad diagram must not
    // take the editor down with it.
    let result = crate::caught::caught(|| -> Result<Drawn, Refused> {
        // A directive that is no JSON is the error; then the front
        // matter's settings and the directives' over them.
        head::init(body)?;
        let init = omaspec_core::settings::merged(body);
        let mut options = RenderOptions::default();
        if let Some(init) = &init {
            apply_init(&mut options, init);
        }
        // The kinds in `NATIVE` read the text themselves, so mmdr's parse
        // does not decide whether they draw; state diagrams use the engine
        // PlantUML's are drawn with.
        let input = Input {
            theme: &options.theme,
            body,
            fenced,
            over,
        };
        if let Some((at, said)) = native(body).and_then(|native| (native.wrong)(body)) {
            return Err(Refused::Placed(at, said));
        }
        if let Some(native) = native(body)
            && let Some((svg, map)) = omaspec_uml::as_mermaid(|| (native.draw)(&input))
        {
            return Ok(Drawn {
                svg,
                map: map.shifted(offset),
                declined: None,
            });
        }
        // A head no kind answers to: mmdr would read it as a flowchart's
        // first nodes and draw what is not there (REQ-089).
        let raw_lines: Vec<&str> = body.lines().collect();
        if let Some((at, _)) = head::header_at(body)
            && omaspec_core::mermaid_head::head_in(&raw_lines, at)
                == omaspec_core::mermaid_head::Head::Unknown
        {
            return Err(Refused::Placed(
                at,
                omaspec_core::mermaid_head::unknown_said_in(&raw_lines, at),
            ));
        }
        // A kind mmdr does not read, its drawer declining, is drawn as the
        // kind it is written as.
        let unread = native(body).filter(|native| native.kind.is_none());
        let rewritten = unread.and_then(|native| (native.as_read)(body));
        let body = rewritten.as_deref().unwrap_or(body);
        // Flowcharts lay out on the shared graph from mmdr's reading, of
        // the text written where mmdr misreads it. Anything a drawer does
        // not accept keeps mmdr's layout.
        let flowchart_text = head::header(body)
            .filter(|header| head::names(header, "flowchart") || head::names(header, "graph"))
            .map(|_| layered::readable(body));
        // What Mermaid refuses and mmdr reads otherwise, a flowchart's box
        // named with a space, is refused on its line, as lint has it
        // (REQ-112); a swimlane diagram's by its entry's `wrong`.
        if unread.is_none()
            && let Some((at, said)) = omaspec_core::mermaid_flow::wrong(body)
        {
            return Err(Refused::Placed(at, said));
        }
        let mut parsed = parse_mermaid_strict(flowchart_text.as_deref().unwrap_or(body))?;
        if flowchart_text.is_some() {
            layered::restore(&mut parsed.graph);
        }
        let asked = flowchart_asked(init.as_ref());
        let flowchart = parsed.graph.kind == DiagramKind::Flowchart;
        if let Some((svg, map)) = flowchart
            .then(|| layered::try_draw(&parsed.graph, &options.theme, body, &hands, &held, asked))
            .flatten()
        {
            return Ok(Drawn {
                svg,
                map: map.shifted(offset),
                declined: None,
            });
        }
        if let Some(name) = holds_itself(&parsed.graph) {
            return Err(Refused::Said(format!(
                "`{name}` is opened inside itself: a box cannot stand inside itself"
            )));
        }
        let theme = without_our_face(&options.theme);
        let mut layout = compute_layout(&parsed.graph, &theme, &options.layout);
        repair::repair(&mut layout);
        Ok(Drawn {
            svg: render_svg(&layout, &theme, &options.layout),
            map: Map::default(),
            declined: Some(declined_by(
                parsed.graph.kind,
                unread.map(|native| native.noun),
                body,
                source,
                offset,
            )),
        })
    });
    match result {
        Ok(Ok(drawn)) => Ok(drawn),
        Ok(Err(Refused::Said(message))) => Err(RenderError::Diagram {
            engine: Engine::Mermaid,
            line: None,
            message,
        }),
        Ok(Err(Refused::Placed(at, message))) => Err(RenderError::Diagram {
            engine: Engine::Mermaid,
            line: Some(written_from(source, at + offset)),
            message,
        }),
        Ok(Err(Refused::Parse(err))) => {
            let (line, message) = failure::said(&err, body);
            Err(RenderError::Diagram {
                engine: Engine::Mermaid,
                line: line.map(|l| written_from(source, l + offset)),
                message: layered::unmasked(&message),
            })
        }
        Err(_) => Err(RenderError::Engine {
            engine: Engine::Mermaid,
            message: "mmdr crashed on this diagram".into(),
        }),
    }
}

/// Why a Mermaid diagram is not drawn: what mmdr says of its text, or what
/// Omaspec says of what mmdr read.
enum Refused {
    Parse(ParseError),
    Said(String),
    /// Said of the line at this index of the text drawn.
    Placed(usize, String),
}

impl From<ParseError> for Refused {
    fn from(err: ParseError) -> Self {
        Refused::Parse(err)
    }
}

/// The name of a container of `graph` that is written more than once and
/// is among its own members: a state or a subgraph opened inside itself,
/// with a line to it there. mmdr lays such a graph out on a grid that
/// grows with each time it is opened, to some gigabytes (found by
/// fuzzing, 2026-11-18), so it is refused before the layout.
///
/// A container written once with a line to itself inside
/// (`state Review { Draft --> Review }`) is among its own members too,
/// and mmdr draws it in no time: that one is let through. A circle of
/// two containers needs no rule of its own: mmdr gives the outer one
/// every member of the inner ones, so it holds itself.
fn holds_itself(graph: &mermaid_rs_renderer::Graph) -> Option<&str> {
    let holding = |id: &str| {
        graph
            .subgraphs
            .iter()
            .filter(|s| s.id.as_deref() == Some(id) && s.nodes.iter().any(|node| node == id))
            .count()
    };
    graph
        .subgraphs
        .iter()
        .filter_map(|subgraph| subgraph.id.as_deref())
        .find(|id| holding(id) > 1)
}

/// What a drawer gets: the theme, the text as mmdr would read it (a
/// `%%{init}%%` on one line, a note over several lines on one), and the
/// same text on its own lines inside the fence.
struct Input<'a> {
    theme: &'a Theme,
    body: &'a str,
    fenced: &'a str,
    /// What a state machine is drawn with or as, on the lines of `fenced`.
    over: Over<'a>,
}

/// A drawer's function: the SVG and where its parts are, or `None` to leave
/// the diagram to mmdr.
type Draw = fn(&Input) -> Option<(String, Map)>;

/// A kind of Mermaid diagram with a drawer of Omaspec's own, which reads
/// the text itself: mmdr reads it only when the drawer leaves it to mmdr.
struct Native {
    /// The kind mmdr reads it as; none for a kind mmdr does not read, as
    /// swimlanes.
    kind: Option<DiagramKind>,
    /// The words a header of this kind starts with, in lower case, as
    /// mmdr knows them.
    headers: &'static [&'static str],
    /// What the diagram is called when mmdr draws it instead.
    noun: &'static str,
    /// Draws it, or leaves it to mmdr.
    draw: Draw,
    /// The first construct it refuses by name: the line, and what it is.
    refusal: fn(&str) -> Option<(usize, &'static str)>,
    /// What Mermaid refuses as well: the line, and what is said there as
    /// an error. Nothing is drawn, by mmdr either.
    wrong: fn(&str) -> Option<(usize, String)>,
    /// For a kind mmdr does not read: the text written as one it reads,
    /// what is drawn where the drawer leaves it (swimlanes as the
    /// flowchart they are, their lanes subgraphs).
    as_read: fn(&str) -> Option<String>,
}

/// Every kind with a drawer of its own. A new kind is a line here.
const NATIVE: &[Native] = &[
    Native {
        kind: None,
        headers: &["swimlane"],
        noun: "swimlane diagram",
        draw: |i| swimlane::draw(i.theme, i.body, i.fenced),
        refusal: |_| None,
        wrong: omaspec_core::mermaid_flow::wrong,
        as_read: swimlane::as_flowchart,
    },
    // mmdr reads nothing like a marble diagram: its drawer draws what
    // `wrong` lets through, its lines as written (`fenced`), since a
    // marble's column is its time.
    Native {
        kind: None,
        headers: &["marble"],
        noun: "marble diagram",
        draw: |i| marble::try_draw(i.theme, i.fenced),
        refusal: |_| None,
        wrong: omaspec_uml::marble::mermaid_wrong,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Sequence),
        headers: &["sequencediagram"],
        noun: "sequence diagram",
        draw: |i| sequence::try_draw(i.theme, i.body),
        refusal: omaspec_uml::sequence::mermaid_refusal,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Class),
        headers: &["classdiagram"],
        noun: "class diagram",
        draw: |i| class::try_draw(i.theme, i.body),
        refusal: omaspec_uml::structure::mermaid_refusal,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::State),
        headers: &["statediagram"],
        noun: "state diagram",
        draw: |i| state::try_draw(i.theme, i.fenced, i.over),
        refusal: |_| None,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Mindmap),
        headers: &["mindmap"],
        noun: "mind map",
        draw: |i| mindmap::try_draw(i.theme, i.body),
        refusal: omaspec_uml::tree::mermaid_refusal,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Gantt),
        headers: &["gantt"],
        noun: "Gantt chart",
        draw: |i| gantt::try_draw(i.theme, i.body),
        refusal: omaspec_uml::gantt::mermaid_refusal,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Pie),
        headers: &["pie"],
        noun: "pie chart",
        draw: |i| pie::try_draw(i.theme, i.body),
        refusal: omaspec_uml::pie::mermaid_refusal,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::GitGraph),
        headers: &["gitgraph"],
        noun: "git graph",
        draw: |i| gitgraph::try_draw(i.theme, i.body),
        refusal: gitgraph::refusal,
        wrong: omaspec_uml::gitgraph::mermaid_wrong,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Kanban),
        headers: &["kanban"],
        noun: "kanban board",
        draw: |i| kanban::try_draw(i.theme, i.fenced),
        refusal: omaspec_uml::kanban::mermaid_refusal,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Requirement),
        headers: &["requirementdiagram"],
        noun: "requirement diagram",
        draw: |i| requirement::try_draw(i.theme, i.fenced),
        refusal: omaspec_uml::structure::requirement::mermaid_refusal,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Journey),
        headers: &["journey"],
        noun: "user journey",
        draw: |i| journey::try_draw(i.theme, i.body),
        refusal: omaspec_uml::journey::mermaid_refusal,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Timeline),
        headers: &["timeline"],
        noun: "timeline",
        draw: |i| timeline::try_draw(i.theme, i.body),
        refusal: omaspec_uml::timeline::mermaid_refusal,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Er),
        headers: &["erdiagram"],
        noun: "ER diagram",
        draw: |i| er::try_draw(i.theme, i.body),
        refusal: omaspec_uml::er::mermaid_refusal,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::C4),
        headers: &[
            "c4",
            "c4context",
            "c4container",
            "c4component",
            "c4dynamic",
            "c4deployment",
        ],
        noun: "C4 diagram",
        draw: |i| c4::try_draw(i.theme, i.body),
        refusal: omaspec_uml::c4::mermaid_refusal,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Architecture),
        headers: &["architecture"],
        noun: "architecture diagram",
        draw: |i| architecture::try_draw(i.theme, i.body),
        refusal: omaspec_uml::architecture::mermaid_refusal,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Block),
        headers: &["block"],
        noun: "block diagram",
        draw: |i| block::try_draw(i.theme, i.body),
        refusal: omaspec_uml::block::mermaid_refusal,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Packet),
        headers: &["packet"],
        noun: "packet diagram",
        draw: |i| chart::packet(i.theme, i.body),
        refusal: |_| None,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Radar),
        headers: &["radar"],
        noun: "radar chart",
        draw: |i| chart::radar(i.theme, i.body),
        refusal: |_| None,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Treemap),
        headers: &["treemap"],
        noun: "treemap",
        draw: |i| chart::treemap(i.theme, i.body),
        refusal: |_| None,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Sankey),
        headers: &["sankey"],
        noun: "sankey diagram",
        draw: |i| chart::sankey(i.theme, i.body),
        refusal: |_| None,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::XYChart),
        headers: &["xychart"],
        noun: "XY chart",
        draw: |i| chart::xy(i.theme, i.body),
        refusal: |_| None,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::ZenUML),
        headers: &["zenuml"],
        noun: "ZenUML diagram",
        draw: |i| sequence::try_draw_zenuml(i.theme, i.body),
        refusal: |_| None,
        wrong: |_| None,
        as_read: |_| None,
    },
    Native {
        kind: Some(DiagramKind::Quadrant),
        headers: &["quadrantchart"],
        noun: "quadrant chart",
        draw: |i| chart::quadrant(i.theme, i.body),
        refusal: |_| None,
        wrong: |_| None,
        as_read: |_| None,
    },
];

/// The drawer of Omaspec's own for the kind the header of `body` names.
fn native(body: &str) -> Option<&'static Native> {
    let header = head::header(body)?;
    NATIVE
        .iter()
        .find(|n| n.headers.iter().any(|word| head::names(&header, word)))
}

/// The construct a drawer of `kind` refuses by name in `body`: its line,
/// and why mmdr draws the diagram instead.
fn refused(kind: DiagramKind, body: &str) -> Option<(usize, String)> {
    let native = NATIVE.iter().find(|n| n.kind == Some(kind))?;
    (native.refusal)(body).map(|(line, what)| {
        (
            line,
            format!("{what} is not drawn by Omaspec; mmdr draws it"),
        )
    })
}

/// Why the native drawers left this diagram to mmdr: `noun` names a kind
/// mmdr does not read and was given as `kind`.
fn declined_by(
    kind: DiagramKind,
    noun: Option<&'static str>,
    body: &str,
    source: &str,
    offset: usize,
) -> MermaidDeclined {
    if let Some((line, reason)) = refused(kind, body) {
        return MermaidDeclined {
            line: Some(line + offset),
            reason,
        };
    }
    let noun = noun.or(match kind {
        DiagramKind::Flowchart => Some("flowchart"),
        _ => NATIVE.iter().find(|n| n.kind == Some(kind)).map(|n| n.noun),
    });
    if let Some(noun) = noun {
        return MermaidDeclined {
            line: None,
            reason: format!("Omaspec does not draw this {noun}; mmdr does"),
        };
    }
    let found = omaspec_core::classify(source, omaspec_core::Language::Mermaid);
    let reason = if found.name.is_empty() {
        "This diagram is not drawn by Omaspec; mmdr draws it".into()
    } else {
        format!(
            "{name}s are not drawn by Omaspec; mmdr draws them",
            name = found.name
        )
    };
    MermaidDeclined { line: None, reason }
}

/// Mermaid's font list as the SVG writes it: every family, so one that is
/// installed is drawn. Quotes are stripped; the engines refuse a font name
/// that still contains one.
fn font_name(family: &str) -> Option<String> {
    let names: Vec<&str> = family
        .split(',')
        .map(|name| name.trim().trim_matches(['"', '\'']).trim())
        .filter(|name| !name.is_empty())
        .collect();
    if names.is_empty() || names.iter().any(|name| name.contains(['<', '>', '"', '&'])) {
        return None;
    }
    Some(names.join(", "))
}

/// `theme` for a picture mmdr draws: its faces without Inter. mmdr
/// measures words in the fonts installed, which rarely have an Inter, and
/// the one shipped with the program would draw them wider than measured.
fn without_our_face(theme: &Theme) -> Theme {
    let others: Vec<&str> = theme
        .font_family
        .split(',')
        .map(str::trim)
        .filter(|name| {
            !name
                .trim_matches(['"', '\''])
                .eq_ignore_ascii_case(crate::fonts::FACE)
        })
        .collect();
    let mut theme = theme.clone();
    theme.font_family = if others.is_empty() {
        "sans-serif".to_owned()
    } else {
        others.join(", ")
    };
    theme
}

/// `skinparam handwritten true` for a drawer that reads skinparams, when
/// the diagram asks for Mermaid's `look: handDrawn` (docs/adr/0023).
fn sketch_param(source: &str) -> Option<omaspec_uml::sequence::Skinparam> {
    head::hand_drawn(source).then(|| omaspec_uml::sequence::Skinparam {
        key: "handwritten".into(),
        value: "true".into(),
        line: 0,
        declared: None,
    })
}

/// How much larger than its text a diagram's title is. Mermaid sets its
/// titles 18 pixels high; a quarter above Omaspec's text of 14 is about
/// that, and it grows with a `fontSize` of the file's own.
const TITLE_SCALE: f32 = 1.25;

/// How high the title of a diagram in `theme` is ([`TITLE_SCALE`]).
fn title_size(theme: &Theme) -> f32 {
    theme.font_size * TITLE_SCALE
}

/// A number as a skinparam takes it: no `.0` on a whole one.
fn plain_number(value: f32) -> String {
    if value.is_finite() && value.fract() == 0.0 {
        format!("{}", value as i32)
    } else {
        format!("{value}")
    }
}

/// The first line where blocks nest deeper than [`MAX_NESTING`]: `{` … `}`
/// (states, namespaces) and `subgraph`, `block`, `loop`, `alt` and the
/// other sequence blocks … `end`.
fn too_deep(body: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (no, raw) in body.lines().enumerate() {
        let line = raw.trim();
        if line.starts_with("%%") {
            continue;
        }
        let first = line
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let opens = line.ends_with('{')
            || first.starts_with("block:")
            || matches!(
                first.as_str(),
                "subgraph"
                    | "block"
                    | "loop"
                    | "alt"
                    | "opt"
                    | "par"
                    | "critical"
                    | "break"
                    | "rect"
                    | "box"
            );
        if opens {
            depth += 1;
            if depth > MAX_NESTING {
                return Some(no);
            }
        } else if line.starts_with('}') || first == "end" {
            depth = depth.saturating_sub(1);
        }
    }
    None
}

/// The line where a `%%{…}%%` directive's values nest deeper than
/// [`MAX_NESTING`]. mmdr reads them by recursion, without a limit.
fn init_too_deep(body: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut inside = false;
    let mut quote = None;
    for (no, line) in body.lines().enumerate() {
        if !inside {
            if !line.trim_start().starts_with("%%{") {
                continue;
            }
            inside = true;
            depth = 0;
        }
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            match (quote, c) {
                (Some(_), '\\') => {
                    chars.next();
                }
                (Some(q), _) if c == q => quote = None,
                (Some(_), _) => {}
                (None, '"' | '\'') => quote = Some(c),
                (None, '{' | '[') => {
                    depth += 1;
                    if depth > MAX_NESTING {
                        return Some(no);
                    }
                }
                (None, '}' | ']') => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        if quote.is_none() && line.contains("}%%") {
            inside = false;
        }
    }
    None
}

/// What a `%%{init: …}%%` directive sets: the theme by name, its
/// variables, the flowchart's spacing. mmdr parses the directive but
/// applies it only in its own command line tool.
fn apply_init(options: &mut RenderOptions, init: &serde_json::Value) {
    if let Some(theme) = init
        .get("theme")
        .and_then(|v| v.as_str())
        .and_then(Theme::from_name)
    {
        options.theme = theme;
    }
    // The font, as Mermaid's own configuration names it; the theme's
    // variables below count over it.
    if let Some(family) = init.get("fontFamily").and_then(|v| v.as_str()) {
        options.theme.font_family = family.to_owned();
    }
    if let Some(size) = font_size(init.get("fontSize")) {
        options.theme.font_size = size;
    }
    if let Some(vars) = init.get("themeVariables") {
        let theme = &mut options.theme;
        let colors: [(&str, &mut String); 18] = [
            ("primaryColor", &mut theme.primary_color),
            ("primaryTextColor", &mut theme.primary_text_color),
            ("primaryBorderColor", &mut theme.primary_border_color),
            ("lineColor", &mut theme.line_color),
            ("secondaryColor", &mut theme.secondary_color),
            ("tertiaryColor", &mut theme.tertiary_color),
            ("textColor", &mut theme.text_color),
            ("background", &mut theme.background),
            ("edgeLabelBackground", &mut theme.edge_label_background),
            ("clusterBkg", &mut theme.cluster_background),
            ("clusterBorder", &mut theme.cluster_border),
            ("actorBkg", &mut theme.sequence_actor_fill),
            ("actorBorder", &mut theme.sequence_actor_border),
            ("actorLine", &mut theme.sequence_actor_line),
            ("noteBkg", &mut theme.sequence_note_fill),
            ("noteBorderColor", &mut theme.sequence_note_border),
            ("activationBkgColor", &mut theme.sequence_activation_fill),
            (
                "activationBorderColor",
                &mut theme.sequence_activation_border,
            ),
        ];
        for (name, field) in colors {
            if let Some(value) = vars.get(name).and_then(|v| v.as_str()) {
                *field = value.to_owned();
            }
        }
        if let Some(family) = vars.get("fontFamily").and_then(|v| v.as_str()) {
            theme.font_family = family.to_owned();
        }
        if let Some(size) = font_size(vars.get("fontSize")) {
            theme.font_size = size;
        }
        apply_pie_variables(theme, vars);
    }
    if let Some(flowchart) = init.get("flowchart") {
        if let Some(v) = flowchart.get("nodeSpacing").and_then(|v| v.as_f64()) {
            options.layout.node_spacing = v as f32;
        }
        if let Some(v) = flowchart.get("rankSpacing").and_then(|v| v.as_f64()) {
            options.layout.rank_spacing = v as f32;
        }
    }
}

/// A font size: `16` or `"16px"`, from 4 to 96.
fn font_size(value: Option<&serde_json::Value>) -> Option<f32> {
    json_number(value).filter(|size| (4.0..=96.0).contains(size))
}

/// The room Mermaid keeps around a flowchart box's words by default
/// (`flowchart.padding`): Omaspec's own room is that much.
const MERMAID_PADDING: f32 = 15.0;
/// How far apart Mermaid stands a flowchart's boxes by default, in a rank
/// and between ranks (`nodeSpacing`, `rankSpacing`): Omaspec's own room
/// is that much.
const MERMAID_SPACING: f32 = 50.0;

/// What a flowchart's configuration asks of its drawing (REQ-111): how far
/// its corners curve (Mermaid's own default curves them; `"curve":
/// "linear"` and the steps keep straight runs and right angles), the room
/// around a box's words (`padding`, as a share of Mermaid's 15) and around
/// the diagram (`diagramPadding`, in pixels), and how far apart the boxes
/// stand (`nodeSpacing` and `rankSpacing`, as shares of Mermaid's 50 of
/// Omaspec's own room, REQ-110).
fn flowchart_asked(init: Option<&serde_json::Value>) -> layered::Asked {
    let flowchart = init.and_then(|init| init.get("flowchart"));
    let curve = flowchart
        .and_then(|flowchart| flowchart.get("curve")?.as_str())
        .unwrap_or("basis");
    let number = |key: &str| json_number(flowchart.and_then(|flowchart| flowchart.get(key)));
    layered::Asked {
        curve: match curve {
            "linear" | "step" | "stepBefore" | "stepAfter" => 0.0,
            _ => omaspec_uml::curve::RADIUS,
        },
        padding: number("padding")
            .map_or(1.0, |padding| (padding / MERMAID_PADDING).clamp(0.0, 8.0)),
        margin: number("diagramPadding").map(|margin| margin.clamp(0.0, 400.0)),
        spacing: {
            let own = omaspec_uml::graph::Spacing::default();
            let scaled = |key: &str, room: f32| {
                number(key).map_or(room, |asked| {
                    room * (asked / MERMAID_SPACING).clamp(0.0, 8.0)
                })
            };
            omaspec_uml::graph::Spacing {
                cross: scaled("nodeSpacing", own.cross),
                along: scaled("rankSpacing", own.along),
            }
        },
        onion: init
            .and_then(|init| init.get("layout")?.as_str())
            .is_some_and(|name| name.trim().eq_ignore_ascii_case("onion")),
    }
}

/// `pie1`..`pie12` and the pie text, stroke and opacity variables.
/// A number outside the range the drawer accepts is ignored, so a bad
/// init does not replace the theme's own value.
fn apply_pie_variables(theme: &mut Theme, vars: &serde_json::Value) {
    for (index, field) in theme.pie_colors.iter_mut().enumerate() {
        let key = format!("pie{}", index + 1);
        if let Some(value) = vars.get(&key).and_then(|value| value.as_str()) {
            *field = value.to_owned();
        }
    }
    let colors: [(&str, &mut String); 5] = [
        ("pieTitleTextColor", &mut theme.pie_title_text_color),
        ("pieSectionTextColor", &mut theme.pie_section_text_color),
        ("pieLegendTextColor", &mut theme.pie_legend_text_color),
        ("pieStrokeColor", &mut theme.pie_stroke_color),
        ("pieOuterStrokeColor", &mut theme.pie_outer_stroke_color),
    ];
    for (name, field) in colors {
        if let Some(value) = vars.get(name).and_then(|value| value.as_str()) {
            *field = value.to_owned();
        }
    }
    let numbers: [(&str, &mut f32); 6] = [
        ("pieTitleTextSize", &mut theme.pie_title_text_size),
        ("pieSectionTextSize", &mut theme.pie_section_text_size),
        ("pieLegendTextSize", &mut theme.pie_legend_text_size),
        ("pieStrokeWidth", &mut theme.pie_stroke_width),
        ("pieOuterStrokeWidth", &mut theme.pie_outer_stroke_width),
        ("pieOpacity", &mut theme.pie_opacity),
    ];
    for (name, field) in numbers {
        if let Some(value) = json_number(vars.get(name)).filter(|value| pie_number_ok(name, *value))
        {
            *field = value;
        }
    }
}

fn json_number(value: Option<&serde_json::Value>) -> Option<f32> {
    let value = value?;
    let number = value.as_f64().or_else(|| {
        value
            .as_str()?
            .trim()
            .trim_end_matches("px")
            .trim()
            .parse()
            .ok()
    })?;
    number.is_finite().then_some(number as f32)
}

fn pie_number_ok(name: &str, value: f32) -> bool {
    match name {
        "pieOpacity" => (0.0..=1.0).contains(&value),
        "pieStrokeWidth" | "pieOuterStrokeWidth" => (0.0..=20.0).contains(&value),
        _ => (4.0..=100.0).contains(&value),
    }
}

/// mmdr reads `%%{init: …}%%` only on one line. Every directive spanning
/// lines is joined into its first line, followed by blank lines so that
/// every later line keeps its number.
fn one_line_init(body: &str) -> Cow<'_, str> {
    let lines: Vec<&str> = body.split('\n').collect();
    let mut out: Vec<String> = Vec::new();
    let mut changed = false;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.trim_start().starts_with("%%{")
            && !line.contains("}%%")
            && let Some(end) = (i + 1..lines.len()).find(|&j| lines[j].contains("}%%"))
        {
            if !changed {
                out.reserve(lines.len());
                out.extend(lines[..i].iter().map(|l| (*l).to_owned()));
                changed = true;
            }
            let joined: Vec<&str> = lines[i..=end].iter().map(|l| l.trim()).collect();
            out.push(joined.join(" "));
            out.extend(std::iter::repeat_n(String::new(), end - i));
            i = end + 1;
            continue;
        }
        if changed {
            out.push(line.to_owned());
        }
        i += 1;
    }
    if changed {
        Cow::Owned(out.join("\n"))
    } else {
        Cow::Borrowed(body)
    }
}

/// A note written over several lines, the way Mermaid allows it:
///
/// ```text
/// note right of Idle
///     waiting
/// end note
/// ```
///
/// mmdr reads a note only when the label sits on the header (`note right
/// of Idle : waiting`). The lines of the block would otherwise be lost, and
/// in a state diagram each of them becomes a state. The label is joined
/// with `<br/>`, which mmdr already turns into line breaks, and the block
/// keeps its line count so a later error still points at the right line.
fn fold_multiline_notes(body: &str) -> Cow<'_, str> {
    let lines: Vec<&str> = body.split('\n').collect();
    let mut out = Vec::with_capacity(lines.len());
    let mut changed = false;
    let mut i = 0;
    while i < lines.len() {
        let Some(header) = note_header(lines[i]) else {
            out.push(lines[i].to_owned());
            i += 1;
            continue;
        };
        let Some(end) = (i + 1..lines.len()).find(|&j| is_end_note(lines[j])) else {
            out.push(lines[i].to_owned());
            i += 1;
            continue;
        };
        let label = lines[i + 1..end]
            .iter()
            .map(|line| line.trim())
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("<br/>");
        if label.is_empty() {
            out.push(lines[i].to_owned());
            i += 1;
            continue;
        }
        out.push(format!("{header} : {label}"));
        out.extend(std::iter::repeat_n(String::new(), end - i));
        changed = true;
        i = end + 1;
    }
    if changed {
        Cow::Owned(out.join("\n"))
    } else {
        Cow::Borrowed(body)
    }
}

/// The header of a note whose label is not on this line: `note right of X`,
/// `note left of X`, `note over A, B`, also with a trailing `:`.
fn note_header(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = lower.strip_prefix("note ")?.trim_start();
    let after = rest
        .strip_prefix("right of ")
        .or_else(|| rest.strip_prefix("left of "))
        .or_else(|| rest.strip_prefix("over "))?;
    if after.trim().is_empty() {
        return None;
    }
    match trimmed.split_once(':') {
        Some((header, label)) if label.trim().is_empty() => Some(header.trim_end()),
        Some(_) => None,
        None => Some(trimmed),
    }
}

fn is_end_note(line: &str) -> bool {
    line.trim().eq_ignore_ascii_case("end note")
}

/// Zero-based line of a parse error, if it has one.
/// The first line of `source` at or after `line` that is not blank: mmdr
/// names line 1 for a diagram it cannot read at all, which may be a blank
/// line before the header.
fn written_from(source: &str, line: usize) -> usize {
    source
        .split('\n')
        .enumerate()
        .skip(line)
        .find(|(_, text)| !text.trim().is_empty())
        .map_or(line, |(at, _)| at)
}

fn error_line(err: &ParseError) -> Option<usize> {
    let line = match err {
        ParseError::UnknownParticipant { line, .. } => *line,
        ParseError::UnclosedSubgraph { opened_at } => *opened_at,
        ParseError::UnexpectedToken { line, .. } => *line,
        ParseError::InvalidDirective { line, .. } => *line,
        _ => return None,
    };
    (line as usize).checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every kind with a drawer of its own is a kind to lint and to the
    /// refusal of an unknown head (REQ-089): its words are among those
    /// `omaspec_core::mermaid_head` takes.
    #[test]
    fn every_drawer_s_header_names_a_kind() {
        for native in NATIVE {
            for header in native.headers {
                assert!(
                    omaspec_core::mermaid_head::kind_of(header).is_some(),
                    "{header} is no kind to omaspec_core::mermaid_head"
                );
            }
        }
    }

    /// A Mermaid machine without a state on its ring is told so, as the
    /// engine says it, not that it is no state diagram.
    #[test]
    fn a_ring_that_cannot_be_drawn_says_why() {
        let Err(RenderError::Unavailable { reason, .. }) =
            render_orbit("stateDiagram-v2\n    [*] --> [*]\n")
        else {
            panic!("no ring to draw");
        };
        assert!(reason.contains("needs a state on its ring"), "{reason}");
        let (svg, map) =
            render_orbit("stateDiagram-v2\n    [*] --> Idle\n    Idle --> Busy : go\n").unwrap();
        assert!(svg.contains("Idle") && map.transitions.len() == 2);
    }

    /// Found by fuzzing (2026-11-18): a state written inside itself, in a
    /// diagram Omaspec's own engine declines, is refused by name; mmdr
    /// took more than four gigabytes laying it out. The same state twice,
    /// each time with states of its own, is drawn.
    #[test]
    fn a_state_inside_itself_is_refused_before_mmdr_lays_it_out() {
        let nested = "stateDiagram-v1\n    direct] --> Draft\n    state Review {\n    state Review {\n    state Review {\n    state Review {\n    state Review {\n        [*] --> Readin[g\n        Reading --> Cobmit\n    statmmenting : remark\n    Draft --> Review : submit\n    state Review {\n    Re%iew --> Merged : approve\n";
        match render(nested) {
            Err(RenderError::Diagram { message, .. }) => {
                assert_eq!(
                    message,
                    "`Review` is opened inside itself: a box cannot stand inside itself"
                );
            }
            other => panic!("{other:?}"),
        }
        let twice = "stateDiagram-v1\n    direct] --> Draft\n    state Review {\n        [*] --> A\n    }\n    state Review {\n        [*] --> B\n    }\n";
        assert!(render(twice).is_ok());
        // Written once with a line to itself inside: mmdr draws it.
        let once = "stateDiagram-v1\n    direct] --> Draft\n    state Review {\n        [*] --> Reading\n        Reading --> Review : again\n    }\n";
        assert!(render(once).is_ok());
    }

    #[test]
    fn renders_a_sequence() {
        let svg = render("sequenceDiagram\n  Alice->>Bob: hi\n").unwrap();
        assert!(svg.contains("<svg"));
        assert!(svg.contains("Alice"));
    }

    /// A flowchart curves its lines as Mermaid does, unless its `curve` is
    /// linear or a step.
    #[test]
    fn flowchart_lines_curve_unless_linear() {
        let body = "flowchart TD\n  A --> B\n  A --> C\n  B --> D\n  C --> D\n";
        let curved = render(body).unwrap();
        assert!(curves(&curved), "{curved}");
        let linear = render(&format!(
            "%%{{init: {{\"flowchart\": {{\"curve\": \"linear\"}}}}}}%%\n{body}"
        ))
        .unwrap();
        assert!(!curves(&linear) && linear.contains("<polyline"), "{linear}");
    }

    /// Whether a path of `svg` turns in a curve.
    fn curves(svg: &str) -> bool {
        svg.split("<path d=\"")
            .skip(1)
            .any(|rest| rest.split('"').next().is_some_and(|d| d.contains(" C")))
    }

    /// A flowchart's `padding` widens the room around a box's words, its
    /// `diagramPadding` the room around the diagram (REQ-111); Mermaid's
    /// own 15 is Omaspec's own room, and a layout ELK is drawn as any.
    #[test]
    fn a_flowchart_s_padding_is_carried_out() {
        let body = "flowchart LR\n  A[Start here] --> B[Stop]\n";
        let with = |init: &str| render(&format!("%%{{init: {{{init}}}}}%%\n{body}")).unwrap();
        let first_rect = |svg: &str| -> (f32, f32) {
            let rect = svg.split("<rect").nth(2).unwrap();
            let number = |name: &str| -> f32 {
                let at = rect.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
                rect[at..].split('"').next().unwrap().parse().unwrap()
            };
            (number("width"), number("height"))
        };
        let size = |svg: &str| -> (f32, f32) {
            let view = svg
                .split("viewBox=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap();
            let numbers: Vec<f32> = view.split(' ').map(|n| n.parse().unwrap()).collect();
            (numbers[2], numbers[3])
        };
        let plain = render(body).unwrap();
        assert_eq!(with("\"flowchart\": {\"padding\": 15}"), plain);
        let roomy = with("\"flowchart\": {\"padding\": 45}");
        let (box_plain, box_roomy) = (first_rect(&plain), first_rect(&roomy));
        assert!(
            box_roomy.0 > box_plain.0 + 40.0 && box_roomy.1 > box_plain.1 + 20.0,
            "{box_plain:?} {box_roomy:?}"
        );
        let framed = with("\"flowchart\": {\"diagramPadding\": 60}");
        let (small, large) = (size(&plain), size(&framed));
        assert!(
            (large.0 - small.0 - 100.0).abs() < 0.5 && (large.1 - small.1 - 100.0).abs() < 0.5,
            "{small:?} {large:?}"
        );
        assert_eq!(with("\"layout\": \"elk\""), plain);
    }

    /// A flowchart's `nodeSpacing` moves the boxes of a rank apart, its
    /// `rankSpacing` the ranks (REQ-110); Mermaid's own 50 is Omaspec's own
    /// room.
    #[test]
    fn a_flowchart_s_spacing_is_carried_out() {
        let body = "flowchart TD\n  A --> B\n  A --> C\n";
        let with = |init: &str| {
            render(&format!(
                "%%{{init: {{\"flowchart\": {{{init}}}}}}}%%\n{body}"
            ))
            .unwrap()
        };
        // The boxes, the paper's rectangle left out: x, y, width, height.
        let boxes = |svg: &str| -> Vec<(f32, f32, f32, f32)> {
            svg.split("<rect")
                .skip(2)
                .map(|rect| {
                    let number = |name: &str| -> f32 {
                        let at = rect.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
                        rect[at..].split('"').next().unwrap().parse().unwrap()
                    };
                    (number("x"), number("y"), number("width"), number("height"))
                })
                .collect()
        };
        // Across between B and C, along between A and B.
        let gaps = |svg: &str| {
            let at = boxes(svg);
            let (a, b, c) = (at[0], at[1], at[2]);
            let (left, right) = if b.0 < c.0 { (b, c) } else { (c, b) };
            (right.0 - left.0 - left.2, b.1 - a.1 - a.3)
        };
        let plain = render(body).unwrap();
        assert_eq!(with("\"nodeSpacing\": 50, \"rankSpacing\": 50"), plain);
        let (across, along) = gaps(&plain);
        let (wide, _) = gaps(&with("\"nodeSpacing\": 150"));
        assert!((wide - 3.0 * across).abs() < 1.0, "{across} {wide}");
        let (_, deep) = gaps(&with("\"rankSpacing\": 150"));
        assert!(deep > along + 40.0, "{along} {deep}");
    }

    #[test]
    fn renders_inside_a_fence() {
        assert!(render("```mermaid\npie\n  \"a\": 1\n```\n").is_ok());
    }

    #[test]
    fn joins_a_multi_line_init() {
        let body = "%%{init: {\n  \"theme\": \"forest\"\n}}%%\nflowchart LR\n  A --> B";
        let joined = one_line_init(body);
        assert_eq!(
            joined,
            "%%{init: { \"theme\": \"forest\" }}%%\n\n\nflowchart LR\n  A --> B"
        );
        assert!(render(body).is_ok());
    }

    #[test]
    fn applies_the_init_theme_and_its_variables() {
        let plain = render("flowchart LR\n  A --> B\n").unwrap();
        let dark = render("%%{init: {'theme': 'dark'}}%%\nflowchart LR\n  A --> B\n").unwrap();
        assert_ne!(plain, dark);
        let colored = render(
            "%%{init: {\"themeVariables\": {\"primaryColor\": \"#123456\", \"background\": \"#0a0b0c\", \"fontSize\": \"20px\"}}}%%\nflowchart LR\n  A --> B\n",
        )
        .unwrap();
        let lower = colored.to_ascii_lowercase();
        assert!(
            lower.contains("#123456") && lower.contains("#0a0b0c"),
            "{colored}"
        );
        assert!(colored.contains("20"));
        let pie = render(
            "%%{init: {\"themeVariables\": {\"pie1\": \"#112233\", \"pieOpacity\": 1}}}%%\npie\n\"A\" : 1\n",
        )
        .unwrap();
        assert!(pie.to_ascii_lowercase().contains("#112233"), "{pie}");
    }

    #[test]
    fn the_font_and_the_front_matter_s_settings_are_carried_out() {
        // The font as Mermaid's configuration names it, not only as a
        // variable of the theme.
        let mono =
            render("%%{init: {\"fontFamily\": \"DejaVu Sans Mono\"}}%%\nflowchart LR\n  A --> B\n")
                .unwrap();
        assert!(mono.contains("DejaVu Sans Mono"), "{mono}");
        // The `config:` of the front matter, and a directive over it.
        let front = "---\nconfig:\n  theme: forest\n  themeVariables:\n    primaryColor: \"#123456\"\n---\n";
        let chart = "flowchart LR\n  A --> B\n";
        let colored = render(&format!("{front}{chart}")).unwrap();
        assert!(colored.contains("#123456"), "{colored}");
        let over = render(&format!(
            "{front}%%{{init: {{\"themeVariables\": {{\"primaryColor\": \"#654321\"}}}}}}%%\n{chart}"
        ))
        .unwrap();
        assert!(
            over.contains("#654321") && !over.contains("#123456"),
            "{over}"
        );
    }

    #[test]
    fn reports_errors_with_lines() {
        let err = render("flowchart TD\n  subgraph S\n  A --> B\n").unwrap_err();
        let RenderError::Diagram { line, .. } = err else {
            panic!("{err:?}");
        };
        assert_eq!(line, Some(1));
        let fenced = render("```mermaid\nflowchart TD\n  subgraph S\n  A --> B\n```").unwrap_err();
        let RenderError::Diagram { line, .. } = fenced else {
            panic!("{fenced:?}");
        };
        assert_eq!(line, Some(2));
        // mmdr quotes its copy, where a `'` is masked: the edge is found
        // on its line all the same.
        let err = render("flowchart TD\n  A[it's] --> B -->\n").unwrap_err();
        let RenderError::Diagram { line, message, .. } = err else {
            panic!("{err:?}");
        };
        assert_eq!(line, Some(1), "{message}");
        assert!(message.contains("it's"), "{message}");
    }

    /// The words drawn in `svg`, each once, in order.
    fn drawn_words(svg: &str) -> Vec<String> {
        let mut words: Vec<String> = Vec::new();
        for piece in svg
            .split('<')
            .filter(|p| p.starts_with("text") || p.starts_with("tspan"))
        {
            let word = piece.split_once('>').map_or("", |(_, w)| w).trim();
            let word = word.replace("&apos;", "'").replace("&#39;", "'");
            if !word.is_empty() && !words.contains(&word) {
                words.push(word);
            }
        }
        words
    }

    /// A `'` is a letter in a box and quotes in shape data, which is YAML,
    /// as Mermaid has it; a box's text with one drawn beside an invisible
    /// link leaves no box mmdr misread behind.
    #[test]
    fn a_quote_mark_is_a_letter_in_a_box_and_quotes_in_shape_data() {
        let words = drawn_words(
            &render("flowchart TD\n  A@{ shape: rect, label: 'Order, ship' } --> B\n").unwrap(),
        );
        assert!(words.contains(&"Order, ship".to_owned()), "{words:?}");
        let words = drawn_words(&render("flowchart TD\n  A[it's] ~~~ B\n").unwrap());
        assert_eq!(words, ["it's", "B"]);
        for text in [
            "flowchart TD\n  A['x y'] --> B\n",
            "flowchart TD\n  A['x y'] ~~~ B\n",
        ] {
            let words = drawn_words(&render(text).unwrap());
            assert!(words.contains(&"'x y'".to_owned()), "{text}: {words:?}");
        }
    }

    /// A box named with a space, which Mermaid refuses, is refused on its
    /// line in a flowchart and in a swimlane diagram (REQ-112).
    #[test]
    fn a_name_with_a_space_is_refused_on_its_line() {
        for (text, at) in [
            ("flowchart TD\n  A --> B\n  B --> Order parts\n", 2),
            (
                "swimlane-beta LR\n  subgraph shop [Shop]\n    A --> Order parts\n  end\n",
                2,
            ),
        ] {
            let err = render(text).unwrap_err();
            let RenderError::Diagram { line, message, .. } = err else {
                panic!("{err:?}");
            };
            assert_eq!(line, Some(at), "{text}");
            assert!(message.contains("`Order[Order parts]`"), "{message}");
        }
    }

    /// Creole's rules, headings and wavy lines are PlantUML's: in
    /// Mermaid's words they are drawn as they stand, a wave by mmdr, as
    /// before Omaspec drew it for PlantUML (found in review, 2026-11-24).
    #[test]
    fn mermaid_words_take_no_rules_headings_or_waves() {
        for (text, kept) in [
            (
                "sequenceDiagram\n  A->>B: ----\n  B->>A: = head ~~w~~\n",
                &[">----<", ">= head "][..],
            ),
            (
                "classDiagram\n  class A {\n    = x\n  }\n  A --> B : ==t==\n",
                &[">= x<", ">==t==<"][..],
            ),
            (
                "pie\n  \"----\" : 1\n  \"= x\" : 2\n",
                &[">----", ">= x"][..],
            ),
        ] {
            let svg = render(text).unwrap();
            if text.contains("~~w~~") {
                assert!(svg.contains("~~w~~"), "{svg}");
            }
            for part in kept {
                assert!(svg.contains(part), "{part} in {text}: {svg}");
            }
            // No dotted rule, and no wave (a path of curves).
            assert!(!svg.contains("stroke-dasharray=\"1 2\""), "{svg}");
            assert!(!svg.contains('Q'), "{svg}");
        }
    }

    #[test]
    fn says_whether_omaspec_draws_it() {
        assert!(
            coverage("sequenceDiagram\nAlice->>Bob: hi\n")
                .unwrap()
                .is_none()
        );
        assert!(
            coverage("stateDiagram-v2\n[*] --> Idle\n")
                .unwrap()
                .is_none()
        );
        assert!(coverage("flowchart LR\n  A --> B\n").unwrap().is_none());
        assert!(coverage("classDiagram\nclass Animal\n").unwrap().is_none());
        let svg = render("classDiagram\nclass Animal\nclass Duck\nAnimal <|-- Duck\n").unwrap();
        assert!(svg.contains("Animal") && svg.contains("Duck"), "{svg}");
        let library = include_str!("../../../examples/library.mmd");
        assert!(coverage(library).unwrap().is_none());
        let svg = render(library).unwrap();
        assert!(svg.contains("Library") && svg.contains("holds"), "{svg}");

        let mind = include_str!("../../omaspec-core/tests/fixtures/mindmap.mmd");
        assert!(coverage(mind).unwrap().is_none());
        let svg = render(mind).unwrap();
        assert!(svg.contains("Omarchy") && svg.contains("Ghostty"), "{svg}");
        assert!(coverage("mindmap\n  )cloud(\n").unwrap().is_none());
        let svg = render("mindmap\n  )cloud(\n    ))bang((\n").unwrap();
        assert!(
            svg.contains("cloud") && svg.contains("bang") && svg.contains("<path"),
            "{svg}"
        );
        let cloud = coverage("mindmap\n  (-no-)\n").unwrap().unwrap();
        assert_eq!(cloud.line, Some(1));
        assert_eq!(
            cloud.reason,
            "a cloud is not drawn by Omaspec; mmdr draws it"
        );

        let gantt = include_str!("../../omaspec-core/tests/fixtures/gantt.mmd");
        assert!(coverage(gantt).unwrap().is_none());
        let svg = render(gantt).unwrap();
        assert!(
            svg.contains("Omaspec 1.0")
                && svg.contains("Lint and outline")
                && svg.contains("Highlighting"),
            "{svg}"
        );
        assert!(coverage("gantt\nexcludes weekends\n").unwrap().is_none());
        let svg = render(
            "gantt\n\
             dateFormat YYYY-MM-DD\n\
             excludes weekends\n\
             Work :2026-01-05, 5d\n",
        )
        .unwrap();
        assert!(svg.contains("Work"), "{svg}");
        let excluded = coverage("gantt\nexcludes holidays\n").unwrap().unwrap();
        assert_eq!(excluded.line, Some(1));
        assert_eq!(
            excluded.reason,
            "an excluded day is not drawn by Omaspec; mmdr draws it"
        );

        assert!(
            coverage("classDiagram\nclass Animal\nstyle Animal stroke-width:4px\n")
                .unwrap()
                .is_none()
        );
        let svg = render("classDiagram\nclass Animal\nstyle Animal stroke-width:4px\n").unwrap();
        assert!(
            svg.contains("Animal") && svg.contains("stroke-width=\"4\""),
            "{svg}"
        );
        let style = coverage("classDiagram\nclass Animal\nstyle Animal opacity:1\n")
            .unwrap()
            .unwrap();
        assert_eq!(style.line, Some(2));
        assert_eq!(
            style.reason,
            "a style is not drawn by Omaspec; mmdr draws it"
        );
        let pop = coverage("classDiagram\nbar ()-- foo\n").unwrap().unwrap();
        assert_eq!(pop.line, Some(1));
        assert_eq!(
            pop.reason,
            "a lollipop is not drawn by Omaspec; mmdr draws it"
        );

        let pie = include_str!("../../omaspec-core/tests/fixtures/pie.mmd");
        assert!(coverage(pie).unwrap().is_none());
        let svg = render(pie).unwrap();
        assert!(
            svg.contains("Disk usage")
                && svg.contains("Packages")
                && svg.contains("Home")
                && svg.contains("Cache"),
            "{svg}"
        );
        assert!(coverage("pie\n  \"Minus\": -1\n").unwrap().is_none());
        let svg = render("pie\n  \"Minus\": -1\n").unwrap();
        assert!(svg.contains("Minus"), "{svg}");
        let journey = include_str!("../../omaspec-core/tests/fixtures/journey.mmd");
        assert!(coverage(journey).unwrap().is_none());
        let svg = render(journey).unwrap();
        assert!(
            svg.contains("First boot")
                && svg.contains("Install")
                && svg.contains("Use")
                && svg.contains("Partition disk")
                && svg.contains("Pick theme")
                && svg.contains("Open terminal")
                && svg.contains("User"),
            "{svg}"
        );
        assert!(coverage("journey\n  Nap: 0: Me\n").unwrap().is_none());
        let svg = render("journey\n  Nap: 0: Me\n").unwrap();
        assert!(svg.contains("Nap"), "{svg}");
        let score = coverage("journey\n  Nap: nope: Me\n").unwrap().unwrap();
        assert_eq!(score.line, Some(1));
        assert_eq!(
            score.reason,
            "a score is not drawn by Omaspec; mmdr draws it"
        );
        assert!(
            coverage("timeline\n  title History\n  2020 : Launch\n")
                .unwrap()
                .is_none()
        );
        let svg = render("timeline\n  title History\n  section Early\n  2020 : Launch\n").unwrap();
        assert!(
            svg.contains("History") && svg.contains("Early") && svg.contains("Launch"),
            "{svg}"
        );
        assert!(
            coverage("timeline TD\n  2020 : Launch\n")
                .unwrap()
                .is_none()
        );
        let svg = render("timeline TD\n  2020 : Launch\n").unwrap();
        assert!(svg.contains("Launch"), "{svg}");
        let er = include_str!("../../omaspec-core/tests/fixtures/er.mmd");
        assert!(coverage(er).unwrap().is_none());
        let svg = render(er).unwrap();
        assert!(
            svg.contains("PACKAGE") && svg.contains("FILE") && svg.contains("contains"),
            "{svg}"
        );
        let style = coverage("erDiagram\n  A ||--|| B : x\n  style A opacity:1\n")
            .unwrap()
            .unwrap();
        assert_eq!(style.line, Some(2));
        assert_eq!(
            style.reason,
            "a style is not drawn by Omaspec; mmdr draws it"
        );
        assert!(
            coverage("C4Context\nPerson(admin, \"Admin\")\nSystem(sys, \"System\")\nRel(admin, sys, \"Uses\")\n")
                .unwrap()
                .is_none()
        );
        let sprite = coverage("C4Context\nPerson(admin, \"Admin\", $sprite=users)\n")
            .unwrap()
            .unwrap();
        assert_eq!(sprite.line, Some(1));
        assert_eq!(
            sprite.reason,
            "a sprite is not drawn by Omaspec; mmdr draws it"
        );
        assert!(
            coverage(
                "architecture-beta\n  service web(server)[Web]\n  service db(database)[DB]\n  web:R --> L:db\n"
            )
            .unwrap()
            .is_none()
        );
        let icon = coverage("architecture-beta\n  service db(logos:aws-aurora)[DB]\n")
            .unwrap()
            .unwrap();
        assert_eq!(icon.line, Some(1));
        assert_eq!(
            icon.reason,
            "an icon is not drawn by Omaspec; mmdr draws it"
        );
        assert!(
            coverage("block-beta\n  a[\"Web\"] b[\"DB\"]\n  a --> b\n")
                .unwrap()
                .is_none()
        );
        let svg = render("block-beta\n  a[\"Web\"] b[\"DB\"]\n  a --> b\n").unwrap();
        assert!(
            svg.contains("Web") && svg.contains("#94A3B8") && svg.contains("#0F172A"),
            "{svg}"
        );
        assert!(coverage(
            "block-beta\ncolumns 3\n  db[(\"DB\")] api[\"API\"] web(\"Web\")\n  block:side\n    columns 1\n    reader[\"Reader\"]\n    writer[\"Writer\"]\n  end\n  queue([\"Queue\"])\n  disk[(\"Disk\")]\n  go<[\"flow\"]>(right)\n  db --> api\n  api --> web\n  reader --> writer\n  web --> queue\n"
        )
        .unwrap()
        .is_none());
        let class = coverage("block-beta\nclassDef a fill:#fff\n")
            .unwrap()
            .unwrap();
        assert_eq!(class.line, Some(1));
        assert_eq!(
            class.reason,
            "a class is not drawn by Omaspec; mmdr draws it"
        );
        let sideways = coverage("xychart-beta horizontal\n  bar [1, 2]\n")
            .unwrap()
            .unwrap();
        assert!(sideways.line.is_none());
        assert_eq!(
            sideways.reason,
            "Omaspec does not draw this XY chart; mmdr does"
        );
        assert_eq!(
            coverage("kanban\n  todo[Todo]\n    a[Write]\n").unwrap(),
            None
        );
        assert_eq!(coverage("gitGraph\n  commit\n").unwrap(), None);

        assert!(
            coverage("sequenceDiagram\nAlice->>Bob: hi\nrect rgb(0, 0, 0)\nend\n")
                .unwrap()
                .is_none()
        );
        let color = coverage("sequenceDiagram\nrect #zzzzzz\nA->>B: hi\nend\n")
            .unwrap()
            .unwrap();
        assert_eq!(color.line, Some(1));
        assert!(color.reason.contains("a color"), "{}", color.reason);

        let fenced = coverage("```mermaid\nsequenceDiagram\nA->>B: hi @{\n```")
            .unwrap()
            .unwrap();
        assert_eq!(fenced.line, Some(2));
        assert!(fenced.reason.contains("@{"), "{}", fenced.reason);

        assert!(coverage("flowchart TD\n  subgraph S\n  A --> B\n").is_err());
    }

    #[test]
    fn refuses_init_values_nested_too_deep() {
        let init = |n: usize| {
            format!(
                "%%{{init: {}1{}}}%%\nflowchart LR\nA --> B\n",
                "{\"a\": ".repeat(n),
                "}".repeat(n)
            )
        };
        // The directive's own braces count: `{init: …}` is one level.
        assert!(render(&init(MAX_NESTING - 1)).is_ok());
        let err = render(&init(100_000)).unwrap_err();
        let RenderError::Diagram { line, message, .. } = err else {
            panic!("{err:?}");
        };
        assert_eq!(line, Some(0));
        assert!(message.contains("init"), "{message}");
        // Braces in a string are text.
        let quoted = format!(
            "%%{{init: {{\"a\": \"{}\"}}}}%%\nflowchart LR\nA --> B\n",
            "{".repeat(500)
        );
        assert!(render(&quoted).is_ok());
    }

    #[test]
    fn refuses_blocks_nested_too_deep() {
        let nested = |n: usize, open: &str, close: &str| {
            let mut lines = vec!["flowchart TD".to_owned()];
            lines.extend((0..n).map(|i| format!("{open}{i}")));
            lines.push("A --> B".into());
            lines.extend((0..n).map(|_| close.to_owned()));
            lines.join("\n")
        };
        assert!(render(&nested(MAX_NESTING, "subgraph G", "end")).is_ok());
        let err = render(&nested(5000, "subgraph G", "end")).unwrap_err();
        let RenderError::Diagram { line, message, .. } = err else {
            panic!("{err:?}");
        };
        assert_eq!(line, Some(MAX_NESTING + 1));
        assert!(message.contains("deeper than 100"), "{message}");
        let states = nested(5000, "state S", "}")
            .replace("flowchart TD", "stateDiagram-v2")
            .replace("A --> B", "[*] --> X")
            .replace("\nstate S", " {\nstate S");
        assert!(render(&states).is_err());
    }

    /// The words of a drawing, as its text elements hold them.
    fn words(svg: &str) -> Vec<String> {
        svg.split("</tspan>")
            .filter_map(|part| part.rsplit_once('>').map(|(_, text)| text.to_string()))
            .filter(|text| !text.trim().is_empty())
            .collect()
    }

    #[test]
    fn mermaid_11_shapes_are_drawn_not_written() {
        let source = "flowchart LR\n  A --> B@{ shape: doc, label: \"Report\" }\n  B --> C@{ shape: delay }\n  C --> D@{ shape: f-circ }\n  D --> E@{ shape: text, label: \"note\" }\n";
        let (svg, engine, _) = render_mapped(source).unwrap();
        assert_eq!(engine, Engine::NativeMermaid);
        let seen = words(&svg);
        assert!(!seen.iter().any(|w| w.contains("shape")), "{seen:?}");
        for word in ["Report", "C", "note"] {
            assert!(seen.contains(&word.to_string()), "{word}: {seen:?}");
        }
        // A junction is a dot, its name not written.
        assert!(!seen.contains(&"D".to_string()), "{seen:?}");
    }

    #[test]
    fn a_flowchart_loses_no_node_mmdr_would_misread() {
        // A node named `title`, which mmdr took for a title and skipped.
        let svg =
            render("flowchart LR\n  start[Begin] --> title[Title page]\n  title --> done[End]\n")
                .unwrap();
        assert!(
            words(&svg).contains(&"End".to_string()),
            "{:?}",
            words(&svg)
        );
        // An asymmetric box with a dash: one box, not `A>svc` and `30]`.
        let svg = render("flowchart LR\n  A>svc-30] --> B[Done]\n").unwrap();
        let seen = words(&svg);
        assert!(seen.contains(&"svc-30".to_string()), "{seen:?}");
        assert!(
            !seen
                .iter()
                .any(|w| w.contains("30]") || w.contains("A&gt;")),
            "{seen:?}"
        );
        // A chain with a label: each of its links, also those after the
        // label, which mmdr took for a part of `B`'s name.
        let svg = render("flowchart LR\n  a -->|yes| b --> c --> d[Done]\n").unwrap();
        let seen = words(&svg);
        for word in ["a", "b", "c", "Done", "yes"] {
            assert!(seen.contains(&word.to_string()), "{word}: {seen:?}");
        }
        assert_eq!(svg.matches("<polyline").count(), 3, "{svg}");
        // `B ~~~ C[text]`: C once, not again as a box named `B ~~~ C`.
        let svg =
            render("flowchart LR\n  A[One] ~~~ B[Two]\n  B ~~~ C[Three]\n  A --> C\n").unwrap();
        let seen = words(&svg);
        assert_eq!(seen.iter().filter(|w| *w == "Three").count(), 1, "{seen:?}");
    }

    #[test]
    fn draws_a_state_note_written_over_several_lines() {
        let source = "\
stateDiagram-v2
[*] --> Idle
note right of Idle
    waiting
    here
end note
Idle --> [*]";
        assert_eq!(
            fold_multiline_notes(source),
            "stateDiagram-v2\n[*] --> Idle\nnote right of Idle : waiting<br/>here\n\n\n\nIdle --> [*]"
        );
        let svg = render(source).unwrap();
        assert!(svg.contains("waiting") && svg.contains("here"), "{svg}");
        // One line already, so nothing is rewritten.
        let one = "stateDiagram-v2\nnote left of Idle : stay\n";
        assert_eq!(fold_multiline_notes(one), one);
    }

    #[test]
    fn draws_a_sequence_note_written_over_several_lines() {
        let source = "\
sequenceDiagram
Alice->>Bob: hi
Note over Alice,Bob
    both see this
end note";
        let svg = render(source).unwrap();
        assert!(svg.contains("both see this"), "{svg}");
    }

    /// The kind of each native drawer mmdr reads from `body`, if any.
    fn mmdr_native(body: &str) -> Option<DiagramKind> {
        let kind = mermaid_rs_renderer::parse_mermaid(body).ok()?.graph.kind;
        NATIVE.iter().any(|n| n.kind == Some(kind)).then_some(kind)
    }

    #[test]
    fn the_header_picks_the_drawer_mmdr_would() {
        let headers = [
            "sequenceDiagram",
            "classDiagram",
            "classDiagram-v2",
            "stateDiagram",
            "stateDiagram-v2",
            "mindmap",
            "gantt",
            "pie",
            "Pie title Pets",
            "pieChart",
            "journey",
            "timeline",
            "erDiagram",
            "C4Context",
            "C4Container",
            "C4Component",
            "C4Dynamic",
            "C4Deployment",
            "architecture-beta",
            "block-beta",
            "flowchart LR",
            "graph TD",
            "requirementDiagram",
            "gitGraph",
            "sankey-beta",
            "quadrantChart",
            "xychart-beta",
            "packet-beta",
            "kanban",
            "zenuml",
        ];
        for header in headers {
            let body = format!("---\ntitle: x\n---\n%% a comment\n{header} %% and one more\n");
            assert_eq!(
                native(&body).and_then(|n| n.kind),
                mmdr_native(&body),
                "{header}"
            );
        }
        // And every Mermaid diagram of the repository, as it is drawn.
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let mut seen = 0;
        for dir in [
            "examples",
            "examples/gallery",
            "crates/omaspec-core/tests/fixtures",
            "crates/omaspec-render/tests/layered",
        ] {
            for entry in std::fs::read_dir(format!("{root}/{dir}")).unwrap() {
                let path = entry.unwrap().path();
                if path.extension().is_none_or(|ext| ext != "mmd") {
                    continue;
                }
                let source = std::fs::read_to_string(&path).unwrap();
                let (fenced, _) = mermaid_body(&source);
                let joined = one_line_init(fenced);
                let body = fold_multiline_notes(&joined);
                if let Some(theirs) = mmdr_native(&body) {
                    assert_eq!(native(&body).and_then(|n| n.kind), Some(theirs), "{path:?}");
                    seen += 1;
                }
            }
        }
        assert!(seen > 20, "{seen}");
    }

    #[test]
    fn a_drawer_of_its_own_draws_what_mmdr_refuses() {
        // Once one participant is declared, mmdr refuses a message to one
        // that is not; Mermaid creates it, and so does Omaspec's reader.
        let source = "sequenceDiagram\nparticipant Alice\nAlice->>Bob: hi\n";
        assert!(parse_mermaid_strict(source).is_err());
        assert_eq!(coverage(source).unwrap(), None);
        let svg = render(source).unwrap();
        assert!(svg.contains("Bob"), "{svg}");
        // A flowchart lays out on mmdr's reading, so its errors stay.
        assert!(coverage("flowchart TD\n  subgraph S\n  A --> B\n").is_err());
    }

    #[test]
    fn a_broken_init_is_an_error_on_its_line() {
        let err = render("```mermaid\npie\n%%{init: {theme: }}%%\n\"a\" : 1\n```").unwrap_err();
        let RenderError::Diagram { line, message, .. } = err else {
            panic!("{err:?}");
        };
        assert_eq!(line, Some(2));
        assert!(message.contains("invalid directive 'init'"), "{message}");
    }
}
