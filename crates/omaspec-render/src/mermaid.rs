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
mod ishikawa;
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
#[cfg(test)]
mod tests;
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

/// Extracts a dependency matrix graph ([`omaspec_model::DsmGraph`]) from a
/// Mermaid structure or flowchart diagram (REQ-207).
pub fn dsm_graph(source: &str) -> Result<Option<omaspec_model::DsmGraph>, RenderError> {
    if let Some(graph) = omaspec_model::DsmGraph::from_mermaid_uml(source) {
        return Ok(Some(graph));
    }
    let (fenced, offset) = mermaid_body(source);
    let joined = one_line_init(fenced);
    let folded = fold_multiline_notes(&joined);
    let body = folded.as_ref();
    let is_flow = head::header(body).is_some_and(|header| {
        head::names(&header, "flowchart")
            || head::names(&header, "graph")
            || head::names(&header, "swimlane")
    });
    if !is_flow {
        return Ok(None);
    }
    let orig_body = body;
    let rewritten = head::header(body)
        .filter(|header| head::names(header, "swimlane"))
        .and_then(|_| swimlane::as_flowchart(body));
    let body = rewritten.as_deref().unwrap_or(body);
    let result = crate::caught::caught(|| -> Result<Option<omaspec_model::DsmGraph>, Refused> {
        head::init(body)?;
        if let Some((at, said)) = omaspec_core::mermaid_flow::wrong(orig_body) {
            return Err(Refused::Placed(at, said));
        }
        let flowchart_text = layered::readable(body);
        let mut parsed = parse_mermaid_strict(&flowchart_text)?;
        layered::restore(&mut parsed.graph);
        Ok(layered::dsm_graph(&parsed.graph, body, offset))
    });
    match result {
        Ok(Ok(graph)) => Ok(graph),
        Ok(Err(Refused::Parse(err))) => {
            let (line, message) = failure::said(&err, body);
            Err(RenderError::Diagram {
                engine: Engine::Mermaid,
                line: line.map(|l| written_from(source, l + offset)),
                message: layered::unmasked(&message),
            })
        }
        Ok(Err(Refused::Placed(at, message))) => Err(RenderError::Diagram {
            engine: Engine::Mermaid,
            line: Some(written_from(source, at + offset)),
            message,
        }),
        Ok(Err(Refused::Said(message))) => Err(RenderError::Diagram {
            engine: Engine::Mermaid,
            line: None,
            message,
        }),
        Err(_) => Err(RenderError::Engine {
            engine: Engine::Mermaid,
            message: "mmdr crashed on this diagram".into(),
        }),
    }
}

/// Draws an arbitrary [`omaspec_uml::table::Table`] (such as a flowchart's
/// dependency matrix, REQ-207) in the Mermaid diagram's configured theme.
pub fn render_dsm_table(
    source: &str,
    table: &omaspec_uml::table::Table,
) -> Result<(String, Map), RenderError> {
    let (fenced, offset) = mermaid_body(source);
    let joined = one_line_init(fenced);
    let body = joined.as_ref();
    head::init(body).map_err(|e| {
        let (line, message) = failure::said(&e, body);
        RenderError::Diagram {
            engine: Engine::Mermaid,
            line: line.map(|l| written_from(source, l + offset)),
            message,
        }
    })?;
    let init = omaspec_core::settings::merged(body);
    let mut options = RenderOptions::default();
    if let Some(init) = &init {
        apply_init(&mut options, init);
    }
    let theme = &options.theme;
    let face = font_name(&theme.font_family).unwrap_or_else(|| crate::fonts::FACE.to_owned());
    let page = omaspec_uml::parse_color(&theme.background)
        .ok()
        .flatten()
        .unwrap_or(omaspec_uml::Color::WHITE);
    let head_fill = omaspec_uml::parse_color(&theme.primary_color)
        .ok()
        .flatten();
    let grid = omaspec_uml::parse_color(&theme.primary_border_color)
        .ok()
        .flatten()
        .unwrap_or(omaspec_uml::Color::hex(0x7B88A8));
    let ink = omaspec_uml::parse_color(&theme.primary_text_color)
        .ok()
        .flatten()
        .unwrap_or(omaspec_uml::Color::hex(0x333333));

    let mut shifted = table.clone();
    for cell in shifted.rows.iter_mut().flat_map(|row| &mut row.cells) {
        for (_, line) in &mut cell.lines {
            *line = line.and_then(|line| line.checked_sub(offset));
        }
    }

    let (svg, map) = omaspec_uml::as_mermaid(|| {
        let mut canvas = omaspec_uml::Canvas::new(&face, false);
        canvas.sketch(head::hand_drawn(fenced));
        let family = canvas.family();
        let mut top = 0.0f32;
        let title_block = omaspec_uml::front_title(fenced).map(|(line, title)| {
            let tfont = omaspec_uml::Font::new(title_size(theme), ink).bold();
            let block =
                omaspec_uml::measure_styled(vec![vec![(title, tfont.into())]], tfont, family);
            top = block.height + 10.0;
            (line + offset, block)
        });
        let look = omaspec_uml::table::Look {
            font: omaspec_uml::Font::new(theme.font_size, ink),
            head: head_fill,
            page: Some(page),
            grid,
            round: 4.0,
            warn: omaspec_uml::Color::hex(0xE8590C),
        };
        let cells = omaspec_uml::table::draw(&mut canvas, &shifted, &look, family, top);
        if let Some((line, block)) = title_block {
            let (left, right) = canvas.width_span();
            canvas.part_at(omaspec_uml::TITLE_PART, Some(line), |canvas| {
                canvas.text(
                    omaspec_uml::Layer::Front,
                    &block,
                    ((left + right) * 0.5, 0.0),
                    omaspec_uml::Align::Center,
                );
            });
        }
        let map = canvas.place(
            Map {
                cells,
                ..Map::default()
            },
            10.0,
        );
        (canvas.finish(10.0, Some(page)), map)
    });
    Ok((svg, map.shifted(offset)))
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

/// Whether Omaspec's native Mermaid drawer declines `source` and hands it
/// to mmdr: the zero-based line and reason, or `None` when drawn natively
/// or when the diagram does not draw at all (REQ-027).
pub fn fallback(source: &str) -> Option<(usize, String)> {
    diagnose(source).ok().flatten()
}

/// Checks how `source` draws without running mmdr's SVG renderer:
/// `Ok(None)` when drawn natively, `Ok(Some((line, reason)))` when mmdr
/// draws it instead, or `Err(err)` when `render` would reject it (REQ-197).
pub fn diagnose(source: &str) -> Result<Option<(usize, String)>, RenderError> {
    let drawn = draw_with_mode(source, Over::Nothing, false)?;
    let Some(declined) = drawn.declined else {
        return Ok(None);
    };
    let line = declined.line.unwrap_or_else(|| {
        let (fenced, offset) = mermaid_body(source);
        head::header_at(fenced)
            .map(|(at, _)| written_from(source, at + offset))
            .unwrap_or(0)
    });
    Ok(Some((line, declined.reason)))
}

fn draw_with(source: &str, over: Over) -> Result<Drawn, RenderError> {
    draw_with_mode(source, over, true)
}

fn draw_with_mode(source: &str, over: Over, draw_mmdr: bool) -> Result<Drawn, RenderError> {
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
    // Skip for indentation-driven kinds (`ishikawa`, `marble`) where an
    // indented line starting with `note over …` is plain node text.
    let preserve_lines = head::header(&joined)
        .is_some_and(|h| head::names(&h, "ishikawa") || head::names(&h, "marble"));
    let folded = if preserve_lines {
        Cow::Borrowed(joined.as_ref())
    } else {
        fold_multiline_notes(&joined)
    };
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
            let svg = if offset > 0 {
                omaspec_uml::remap_source_lines(&svg, |line| Some(line + offset))
            } else {
                svg
            };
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
        // What Mermaid refuses and mmdr reads otherwise — a flowchart's box
        // named with a space (REQ-112) or `click ... call` without
        // parentheses (REQ-235) — is refused on its line, as lint has it; a
        // swimlane diagram's by its entry's `wrong`.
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
        let flowchart_decline = if flowchart {
            match layered::try_draw_or_decline(
                &parsed.graph,
                &options.theme,
                body,
                &hands,
                &held,
                asked,
            ) {
                Ok((svg, map)) => {
                    let svg = if offset > 0 {
                        omaspec_uml::remap_source_lines(&svg, |line| Some(line + offset))
                    } else {
                        svg
                    };
                    return Ok(Drawn {
                        svg,
                        map: map.shifted(offset),
                        declined: None,
                    });
                }
                Err(decline) => Some(decline),
            }
        } else {
            None
        };
        if let Some(name) = holds_itself(&parsed.graph) {
            return Err(Refused::Said(format!(
                "`{name}` is opened inside itself: a box cannot stand inside itself"
            )));
        }
        let declined = match flowchart_decline {
            Some(decline) if decline.line.is_some() || unread.is_none() => MermaidDeclined {
                line: decline.line.map(|l| written_from(source, l + offset)),
                reason: decline.reason,
            },
            _ => declined_by(
                parsed.graph.kind,
                unread.map(|native| native.noun),
                body,
                source,
                offset,
            ),
        };
        let svg = if draw_mmdr {
            let theme = without_our_face(&options.theme);
            let mut layout = compute_layout(&parsed.graph, &theme, &options.layout);
            repair::repair(&mut layout);
            render_svg(&layout, &theme, &options.layout)
        } else {
            String::new()
        };
        Ok(Drawn {
            svg,
            map: Map::default(),
            declined: Some(declined),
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
    // Mermaid 11.13+/13 Ishikawa (fishbone) diagrams (REQ-246): mmdr does
    // not read them; drawn natively from `fenced` to preserve indentation,
    // with `body` supplying single-line folded `%%{init}%%` for `handDrawn`.
    Native {
        kind: None,
        headers: &["ishikawa"],
        noun: "ishikawa diagram",
        draw: |i| ishikawa::try_draw(i.theme, i.fenced, i.body),
        refusal: |_| None,
        wrong: omaspec_uml::ishikawa::mermaid_wrong,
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
            line: Some(written_from(source, line + offset)),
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

/// Under `--look editorial` (REQ-195), appends default `classDef` rules for
/// `accent` and `highlight` at the end of a Mermaid diagram (preserving all
/// source line numbers) whenever the diagram references them without defining
/// its own `classDef`.
fn editorial_class_defs(source: &str) -> std::borrow::Cow<'_, str> {
    if omaspec_core::skin::current(source) != Some(omaspec_core::skin::Pack::Editorial) {
        return std::borrow::Cow::Borrowed(source);
    }
    let lower = source.to_ascii_lowercase();
    let has_def = |tag: &str| {
        source.lines().any(|line| {
            let trimmed = line.trim_start();
            trimmed
                .get(..8)
                .is_some_and(|head| head.eq_ignore_ascii_case("classdef"))
                && trimmed[8..].starts_with(char::is_whitespace)
                && trimmed[8..]
                    .split_whitespace()
                    .next()
                    .is_some_and(|name| name.eq_ignore_ascii_case(tag))
        })
    };
    let mut extra = String::new();
    for tag in ["accent", "highlight"] {
        if lower.contains(tag) && !has_def(tag) {
            extra.push_str(&format!(
                "\nclassDef {tag} fill:{},stroke:{},color:{},stroke-width:1px",
                omaspec_core::skin::EDITORIAL_ACCENT_FILL,
                omaspec_core::skin::EDITORIAL_ACCENT_BORDER,
                omaspec_core::skin::EDITORIAL_ACCENT_TEXT,
            ));
        }
    }
    if extra.is_empty() {
        std::borrow::Cow::Borrowed(source)
    } else {
        std::borrow::Cow::Owned(format!("{}{extra}\n", source.trim_end_matches('\n')))
    }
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

/// Picks a readable text color against `ground` (WCAG AA 4.5:1): keeps
/// `preferred` when it already contrasts, otherwise tries `fallback` (such as
/// `theme.text_color`), and finally falls back to black or white, whichever
/// reads better (REQ-245).
pub(crate) fn contrast_text(
    preferred: omaspec_uml::Color,
    fallback: Option<omaspec_uml::Color>,
    ground: omaspec_uml::Color,
) -> omaspec_uml::Color {
    if preferred.contrast(ground) >= 4.5 {
        return preferred;
    }
    if let Some(alt) = fallback
        && alt.contrast(ground) >= 4.5
    {
        return alt;
    }
    if omaspec_uml::Color::WHITE.contrast(ground) >= omaspec_uml::Color::BLACK.contrast(ground) {
        omaspec_uml::Color::WHITE
    } else {
        omaspec_uml::Color::BLACK
    }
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
        grid: init
            .and_then(|init| init.get("layout")?.as_str())
            .is_some_and(|name| name.trim().eq_ignore_ascii_case("grid")),
        radial: init
            .and_then(|init| init.get("layout")?.as_str())
            .is_some_and(|name| {
                let name = name.trim();
                name.eq_ignore_ascii_case("elk.radial") || name.eq_ignore_ascii_case("radial")
            }),
        wrap: number("wrappingWidth")
            .filter(|w| *w >= 1.0)
            .map(|w| w.clamp(1.0, 10_000.0)),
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
        let s = value.as_str()?.trim();
        let s = s
            .strip_suffix("px")
            .or_else(|| s.strip_suffix("PX"))
            .unwrap_or(s);
        s.trim().parse().ok()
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
