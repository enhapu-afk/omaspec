//! Findings while typing: syntax problems that stop a diagram from drawing
//! right, and hints for likely typos.
//!
//! Syntax: missing `@end…`, unclosed blocks and notes, an unknown Mermaid
//! header. Hints: a message to a name close to a declared participant (both
//! engines would silently draw a new one), duplicate and unused participants,
//! swimlanes that differ only in case or spaces, a state name seen once next
//! to a frequent one, an entry of the lines by hand that does not read or
//! comes twice, two colors the writer set that hardly differ
//! ([`crate::faint`]), a line of a Mermaid flowchart that mermaid.js would
//! not read ([`portable`]), an Open Iconic name the set lacks
//! ([`icons`]), a PlantUML line Omaspec's own engine does not draw yet, so
//! only the Java PlantUML draws the diagram, and one it refuses as PlantUML
//! does ([`engine`]).

mod embedded;
mod fix;
mod icons;
mod namesakes;
mod portable;
mod rules;
mod task;
mod undeclared;
mod unseen;
mod written;

pub use portable::portable;

use std::collections::{HashMap, HashSet};

use omaspec_uml::{Mention, element_lines};
use regex::Regex;
use serde::Serialize;

use crate::kind::{Kind, classify};
use crate::lang::{Language, puml_start};
use crate::text::{is_note_block_open, is_note_closer, is_note_one_line, normalize_newlines, re};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Worth a look.
    Info,
    /// Probably a mistake.
    Warning,
    /// The diagram will not draw as written.
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    /// What kind of finding it is, for a program that reads the report:
    /// a short name that stays while the message's words may change
    /// (`dead-end`, `unreachable-state`; the guide lists them).
    pub code: &'static str,
    /// Zero-based line.
    pub line: usize,
    pub severity: Severity,
    pub message: String,
    /// How to put it right, where that is sure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<Fix>,
    /// That only the Java PlantUML draws the diagram: a hint, which
    /// `--strict` holds as a failure ([`only_java`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub java_only: bool,
    /// What it asks of whoever puts it right, beside its words: a
    /// trace's deviation from its machine ([`Task`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<Box<Task>>,
}

impl Finding {
    pub fn new(
        code: &'static str,
        line: usize,
        severity: Severity,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            line,
            severity,
            message: message.into(),
            fix: None,
            java_only: false,
            task: None,
        }
    }

    /// The hint that only the Java PlantUML draws the diagram, for
    /// `reason` on `line`.
    fn java(line: usize, reason: &str) -> Self {
        Self {
            java_only: true,
            ..Self::new(
                "java-only",
                line,
                Severity::Info,
                format!("{reason}: {JAVA_ONLY}"),
            )
        }
    }

    /// The hint that only mmdr draws the Mermaid diagram, for `reason` on
    /// `line`.
    pub fn mmdr(line: usize, reason: impl Into<String>) -> Self {
        Self::new("mmdr-only", line, Severity::Info, reason)
    }

    /// The finding with what it asks of whoever puts it right.
    #[must_use]
    pub fn asking(mut self, task: Task) -> Self {
        self.task = Some(Box::new(task));
        self
    }

    /// The finding with the way to put it right, where there is one.
    #[must_use]
    pub fn with(mut self, fix: impl Into<Option<Fix>>) -> Self {
        self.fix = fix.into();
        self
    }
}

pub use fix::{Fix, fix_all};
use fix::{closed, diagram_end, kind_meant, nested};
pub use rules::{Fixes, RULES, Rule, rule_of, share};
pub use task::{Expected, Happened, Offer, Place, Task};

/// Optional checks enabled beyond the default lint.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Options {
    /// Report nodes, participants, states, classes, entities and blocks
    /// referenced in an edge, message or note without being explicitly
    /// declared (REQ-241).
    pub require_declared: bool,
}

/// All findings for `code`, in line order.
pub fn lint(code: &str, lang: Language) -> Vec<Finding> {
    lint_with(code, lang, Options::default())
}

/// All findings for `code` with `options`, in line order.
pub fn lint_with(code: &str, lang: Language, options: Options) -> Vec<Finding> {
    let code = normalize_newlines(code);
    let lines: Vec<&str> = code.split('\n').collect();
    let kind = classify(&code, lang).kind;
    let mut findings = match lang {
        Language::Mermaid => mermaid_syntax(&lines),
        Language::PlantUml => plantuml_syntax(&lines, kind == Kind::Sequence),
    };
    lines_by_hand(&code, &mut findings);
    unseen::findings(&lines, &mut findings);
    if lang == Language::PlantUml {
        embedded::findings(&lines, &mut findings);
        icons::findings(&lines, &mut findings);
        own(&code, &lines, &mut findings);
    }
    let faint = match lang {
        Language::PlantUml => crate::faint::plantuml(&lines),
        Language::Mermaid => crate::faint::mermaid(&lines),
    };
    findings.extend(
        faint
            .into_iter()
            .map(|f| Finding::new("faint-color", f.line, Severity::Warning, f.message).with(f.fix)),
    );
    match lang {
        Language::Mermaid => {
            findings.extend(crate::settings::unheeded(&code));
            // What Mermaid refuses as well, render refuses on its line
            // (REQ-099): a second git graph in one text.
            let (body, offset) = crate::lang::mermaid_body(&code);
            if let Some((line, said)) = omaspec_uml::gitgraph::mermaid_wrong(body) {
                findings.push(Finding::new(
                    "refused",
                    line + offset,
                    Severity::Error,
                    said,
                ));
            }
            // What Mermaid refuses in a marble diagram (REQ-105): a group
            // never closed, a lane written twice.
            if let Some((line, said)) = omaspec_uml::marble::mermaid_wrong(body) {
                findings.push(Finding::new(
                    "refused",
                    line + offset,
                    Severity::Error,
                    said,
                ));
            }
            // What Mermaid refuses in an Ishikawa diagram (REQ-246): missing
            // effect line, multiple unindented roots, or trailing header tokens.
            if let Some((line, said)) = omaspec_uml::ishikawa::mermaid_wrong(body) {
                findings.push(Finding::new(
                    "refused",
                    line + offset,
                    Severity::Error,
                    said,
                ));
            }
            // A flowchart's or a swimlane diagram's lines that Mermaid refuses
            // and mmdr reads otherwise: a box named with a space (REQ-112) or
            // a `click ... call` without parentheses (REQ-235).
            if let Some((line, said)) = crate::mermaid_flow::wrong(body) {
                findings.push(Finding::new(
                    "refused",
                    line + offset,
                    Severity::Error,
                    said,
                ));
            }
            // Values in a Mermaid XY chart outside its explicit y-axis range
            // are clipped to the plot area (REQ-205).
            for (line, said) in omaspec_uml::chart::xy::out_of_range(body) {
                findings.push(Finding::new(
                    "out-of-range",
                    line + offset,
                    Severity::Warning,
                    said,
                ));
            }
            // Unknown `after` or `until` task ids in a Mermaid Gantt chart (REQ-219).
            gantt_unknown_tasks(body, offset, &lines, &mut findings);
            let rows = mermaid_rows(&lines);
            if portable::is_flowchart(&code) {
                portable::findings(&lines, &rows, &mut findings);
                for (line, shape) in crate::mermaid_flow::frame_shapes(body) {
                    findings.push(Finding::new(
                        "frame-shape",
                        line + offset,
                        Severity::Info,
                        format!(
                            "the subgraph's shape `{shape}` is not drawn: neither mermaid.js nor Omaspec draws a subgraph in a shape yet, so it stays a frame"
                        ),
                    ));
                }
            }
            if options.require_declared {
                let flow_mentions = undeclared::flowchart_mentions(body, offset);
                if !flow_mentions.is_empty() {
                    let before = findings.len();
                    undeclared::check(&flow_mentions, &lines, false, &mut findings);
                    let refused_lines: HashSet<usize> = findings[..before]
                        .iter()
                        .filter(|f| f.code == "refused" && f.severity >= Severity::Error)
                        .map(|f| f.line)
                        .collect();
                    if !refused_lines.is_empty() {
                        let mut kept = findings.split_off(before);
                        kept.retain(|f| !refused_lines.contains(&f.line));
                        findings.extend(kept);
                    }
                }
            }
            // The engine's reader says where each name is written; the
            // lines are read by pattern where it declines.
            let body_lines: Vec<&str> = body.split('\n').collect();
            let head_kind = crate::mermaid_head::head_line(&body_lines)
                .and_then(|at| crate::mermaid_head::kind_of(body_lines[at]));
            match kind {
                Kind::Sequence => {
                    let names = omaspec_uml::sequence::from_mermaid(body)
                        .or_else(|| omaspec_uml::sequence::from_zenuml(body))
                        .map_or_else(
                            || written::mermaid_sequence(&rows),
                            |mut d| {
                                for m in &mut d.names {
                                    m.line += offset;
                                }
                                d.names
                            },
                        );
                    sequence(&names, &lines, options.require_declared, &mut findings);
                }
                Kind::State => {
                    let names = omaspec_uml::state::mermaid::read(&code).map_or_else(
                        || {
                            written::states(
                                &rows,
                                re!(r"^([\w.]+|\[\*\])\s*-->\s*([\w.]+|\[\*\])"),
                                re!(r#"^state\s+(?:"[^"]*"\s+as\s+)?([\w.]+)"#),
                                true,
                            )
                        },
                        |chart| chart.names,
                    );
                    let reported = if options.require_declared {
                        undeclared::check(&names, &lines, false, &mut findings)
                    } else {
                        HashSet::new()
                    };
                    state_names(&names, &reported, &mut findings);
                    namesakes::namesakes(&names, &mut findings);
                }
                Kind::Structure if options.require_declared => {
                    mermaid_structure_undeclared(
                        body,
                        offset,
                        head_kind,
                        &rows,
                        &lines,
                        &mut findings,
                    );
                }
                _ if options.require_declared
                    && matches!(
                        head_kind,
                        Some("classdiagram" | "erdiagram" | "requirementdiagram")
                    ) =>
                {
                    mermaid_structure_undeclared(
                        body,
                        offset,
                        head_kind,
                        &rows,
                        &lines,
                        &mut findings,
                    );
                }
                _ => {}
            }
        }
        // The preprocessor can write, hide and repeat lines, so the rules
        // about names hold back once it runs, and the engine's word with
        // them ([`drawing`] has it, where the preprocessor has run).
        Language::PlantUml if lines.iter().any(|l| l.trim_start().starts_with('!')) => {
            if only_builtin_directives(&code)
                && let Ok(parsed) = omaspec_uml::parse(&code)
            {
                if let omaspec_uml::Diagram::Chart(chart) = &parsed
                    && let Some((h_lines, v_lines)) = &chart.swapped_axes
                {
                    swapped_chart_axes(&lines, h_lines, v_lines, &mut findings);
                }
                if options.require_declared {
                    match &parsed {
                        omaspec_uml::Diagram::Structure(d) => {
                            check_structure_pages(d, &lines, &mut findings);
                        }
                        omaspec_uml::Diagram::State(d) => {
                            undeclared::check(&d.names, &lines, false, &mut findings);
                        }
                        omaspec_uml::Diagram::Sequence(d) => {
                            sequence(&d.names, &lines, true, &mut findings);
                        }
                        omaspec_uml::Diagram::Flow(d) => {
                            undeclared::check(&d.names, &lines, true, &mut findings);
                        }
                        _ => {}
                    }
                }
            }
        }
        Language::PlantUml => {
            let read = omaspec_uml::parse(&code);
            plantuml_names(&code, kind, read.as_ref().ok(), options, &mut findings);
            if let Ok(omaspec_uml::Diagram::Chart(chart)) = read.as_ref()
                && let Some((h_lines, v_lines)) = &chart.swapped_axes
            {
                swapped_chart_axes(&lines, h_lines, v_lines, &mut findings);
            }
            // A line the rules already name needs no second word.
            if let Some(said) = read.err().and_then(said)
                && !findings
                    .iter()
                    .any(|f| f.line == said.line && f.severity >= Severity::Warning)
            {
                findings.push(said);
            }
        }
    }
    findings.sort_by_key(|f| f.line);
    nested(&mut findings);
    findings
}

/// Byte offset past leading UTF-8 BOMs, whitespace, and inline PlantUML block
/// comments (`/' ... '/`), always landing on a valid UTF-8 char boundary.
fn chart_keyword_offset(line: &str) -> usize {
    let mut i = 0;
    loop {
        let rest = &line[i..];
        let trimmed = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
        i = line.len() - trimmed.len();
        if let Some(after) = line[i..].strip_prefix("/'")
            && let Some(end) = after.find("'/")
        {
            i += 2 + end + 2;
            continue;
        }
        return i;
    }
}

fn swap_axis_keyword(line: &str, from: &str, to: &str) -> Option<String> {
    let start = chart_keyword_offset(line);
    let rest = &line[start..];
    if rest
        .as_bytes()
        .get(..from.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(from.as_bytes()))
        && rest[from.len()..]
            .chars()
            .next()
            .is_none_or(char::is_whitespace)
    {
        Some(format!("{}{to}{}", &line[..start], &rest[from.len()..]))
    } else {
        None
    }
}

fn swapped_chart_axes(
    lines: &[&str],
    h_lines: &[usize],
    v_lines: &[usize],
    findings: &mut Vec<Finding>,
) {
    const MSG: &str = "with `orientation horizontal`, categories belong on `v-axis` and the value scale on `h-axis`";
    let mut targets: Vec<(usize, &str, &str)> = Vec::new();
    for &i in h_lines {
        if i < lines.len() && !targets.iter().any(|&(l, _, _)| l == i) {
            targets.push((i, "h-axis", "v-axis"));
        }
    }
    for &i in v_lines {
        if i < lines.len() && !targets.iter().any(|&(l, _, _)| l == i) {
            targets.push((i, "v-axis", "h-axis"));
        }
    }
    if targets.is_empty() {
        return;
    }
    targets.sort_by_key(|&(line, _, _)| line);
    let lo = targets[0].0;
    let hi = targets[targets.len() - 1].0;

    let rewritten: Vec<(usize, &str, Option<String>)> = targets
        .iter()
        .map(|&(i, from, to)| (i, from, swap_axis_keyword(lines[i], from, to)))
        .collect();

    // If another finding already holds a fix on a line strictly between `lo`
    // and `hi`, emit independent single-line fixes instead of a multi-line
    // replacement so neither `fix_all` nor bottom-up manual application can
    // skip or overwrite the intervening fix.
    let has_intervening_fix = hi > lo
        && findings.iter().any(|f| {
            f.fix.as_ref().is_some_and(|fix| {
                let end = fix.line + fix.remove.saturating_sub(1);
                (fix.line > lo && fix.line < hi) || (end > lo && end < hi)
            })
        });

    if has_intervening_fix {
        for (line, from, new_line) in rewritten {
            let title = if from == "h-axis" {
                "Change h-axis to v-axis for horizontal orientation"
            } else {
                "Change v-axis to h-axis for horizontal orientation"
            };
            let fix = new_line.map(|with| Fix::replace(title, line, with));
            findings.push(Finding::new("swapped-axes", line, Severity::Warning, MSG).with(fix));
        }
        return;
    }

    let all_matched = rewritten.iter().all(|(_, _, new_line)| new_line.is_some());
    let fix = if all_matched {
        let insert: Vec<String> = (lo..=hi)
            .map(|i| {
                rewritten
                    .iter()
                    .find(|&&(line, _, _)| line == i)
                    .and_then(|(_, _, s)| s.clone())
                    .unwrap_or_else(|| lines[i].to_owned())
            })
            .collect();
        let has_h = targets.iter().any(|&(_, from, _)| from == "h-axis");
        let has_v = targets.iter().any(|&(_, from, _)| from == "v-axis");
        let title = match (has_h, has_v) {
            (true, true) => "Swap h-axis and v-axis for horizontal orientation",
            (true, false) => "Change h-axis to v-axis for horizontal orientation",
            (false, true) => "Change v-axis to h-axis for horizontal orientation",
            (false, false) => unreachable!(),
        };
        Some(Fix {
            title: title.to_owned(),
            line: lo,
            remove: hi - lo + 1,
            insert,
        })
    } else {
        None
    };
    findings.push(Finding::new("swapped-axes", lo, Severity::Warning, MSG).with(fix));
}

fn mermaid_structure_undeclared(
    body: &str,
    offset: usize,
    head_kind: Option<&str>,
    rows: &[Row],
    lines: &[&str],
    findings: &mut Vec<Finding>,
) {
    let shift = |mut names: Vec<omaspec_uml::Mention>| {
        for m in &mut names {
            m.line += offset;
        }
        names
    };
    match head_kind {
        Some("classdiagram") => {
            let names = omaspec_uml::structure::mermaid_mentions(body)
                .map(shift)
                .unwrap_or_else(|| written::mermaid_class(rows));
            undeclared::check(&names, lines, false, findings);
        }
        Some("erdiagram") => {
            let names = omaspec_uml::er::from_mermaid(body)
                .map(|d| shift(d.names))
                .unwrap_or_else(|| written::mermaid_er(rows));
            undeclared::check(&names, lines, false, findings);
        }
        Some("requirementdiagram") => {
            if let Some(d) = omaspec_uml::structure::requirement::from_mermaid(body) {
                let names = shift(d.names);
                undeclared::check(&names, lines, false, findings);
            }
        }
        _ => {
            if let Some(names) = omaspec_uml::structure::mermaid_mentions(body).map(shift) {
                undeclared::check(&names, lines, false, findings);
            } else if let Some(d) = omaspec_uml::er::from_mermaid(body) {
                let names = shift(d.names);
                undeclared::check(&names, lines, false, findings);
            }
        }
    }
}

fn check_structure_pages(
    d: &omaspec_uml::structure::Diagram,
    lines: &[&str],
    findings: &mut Vec<Finding>,
) {
    undeclared::check(&d.names, lines, false, findings);
    for page in &d.page_names {
        undeclared::check(page, lines, false, findings);
    }
}

/// Whether every `!` directive in `code` (outside comments and notes) is a
/// built-in library include (C4 / ArchiMate, `<...>` or URL) or `!pragma`
/// that leaves source lines unexpanded so undeclared-node line numbers stay
/// exact.
fn only_builtin_directives(code: &str) -> bool {
    let lines = match element_lines(code) {
        Some(lines) => lines,
        None => return false,
    };
    lines
        .iter()
        .map(|l| l.text.trim_start())
        .filter(|l| l.starts_with('!'))
        .all(|l| {
            let low = l.to_ascii_lowercase();
            if low.starts_with("!pragma") {
                return true;
            }
            let target = low
                .strip_prefix("!includeurl")
                .or_else(|| low.strip_prefix("!include"))
                .filter(|r| r.starts_with(char::is_whitespace))
                .map(str::trim);
            target.is_some_and(|t| {
                t.contains("<c4/")
                    || t.contains("<archimate/")
                    || t.contains("c4_")
                    || t.contains("c4-plantuml")
                    || t.contains("archimate")
            })
        })
}

/// The rules about the names of a PlantUML diagram of `kind`. Where each
/// name is written says the engine's reader (`read`, what it made of the
/// text); the lines are read by pattern where it declined.
fn plantuml_names(
    code: &str,
    kind: Kind,
    read: Option<&omaspec_uml::Diagram>,
    options: Options,
    findings: &mut Vec<Finding>,
) {
    let lines: Vec<&str> = code.split('\n').collect();
    let rows = || -> Vec<Row> {
        element_lines(code)
            .unwrap_or_default()
            .into_iter()
            .map(|line| Row {
                row: line.no,
                text: line.text,
            })
            .collect()
    };
    match (kind, read) {
        (Kind::Sequence, Some(omaspec_uml::Diagram::Sequence(d))) => {
            sequence(&d.names, &lines, options.require_declared, findings);
        }
        (Kind::Sequence, _) => sequence(
            &written::plantuml_sequence(&rows()),
            &lines,
            options.require_declared,
            findings,
        ),
        (Kind::Activity, read) => {
            swimlanes(&rows(), &lines, findings);
            // PlantUML ends a block left open with the diagram, and so
            // does the engine, which says which ones.
            if let Some(omaspec_uml::Diagram::Activity(d)) = read {
                for (line, keyword) in &d.unclosed {
                    // A `repeat` ends with its test, which only the writer
                    // knows; a group with its brace, or `end group`.
                    let braced = lines
                        .get(*line)
                        .is_some_and(|l| l.trim_end().ends_with('{'));
                    let closer = match *keyword {
                        "if" => Some("endif"),
                        "switch" => Some("endswitch"),
                        "while" => Some("endwhile"),
                        "split" => Some("end split"),
                        "fork" => Some("end fork"),
                        "repeat" => None,
                        _ if braced => Some("}"),
                        "group" => Some("end group"),
                        _ => None,
                    };
                    let fix = closer.map(|c| closed(&lines, *line, keyword, c));
                    // A `group` is told by the lines already, which close
                    // it as a scenario's: the engine says how here.
                    if let Some(told) = findings
                        .iter_mut()
                        .find(|f| f.line == *line && f.code == "unclosed-block")
                    {
                        told.fix = fix;
                        continue;
                    }
                    findings.push(
                        Finding::new(
                            "unclosed-block",
                            *line,
                            Severity::Warning,
                            format!("Unclosed {keyword}"),
                        )
                        .with(fix),
                    );
                }
            }
        }
        (Kind::State, read) => {
            let by_pattern;
            let names = match read {
                Some(omaspec_uml::Diagram::State(d)) => &d.names,
                _ => {
                    by_pattern = written::states(
                        &rows(),
                        re!(
                            r#"^("[^"]+"|[\w.]+|\[\*\])\s*(?:-[-\w\[\],#]*>|<-+[-\w\[\],#]*)\s*("[^"]+"|[\w.]+|\[\*\])"#
                        ),
                        re!(r#"(?i)^state\s+(?:"[^"]*"\s+as\s+)?([\w.]+)"#),
                        false,
                    );
                    &by_pattern
                }
            };
            let reported = if options.require_declared {
                undeclared::check(names, &lines, false, findings)
            } else {
                HashSet::new()
            };
            state_names(names, &reported, findings);
            namesakes::namesakes(names, findings);
        }
        (Kind::Structure, read) if options.require_declared => {
            if let Some(omaspec_uml::Diagram::Structure(d)) = read {
                check_structure_pages(d, &lines, findings);
            } else {
                let by_pattern = written::plantuml_structure(&rows());
                undeclared::check(&by_pattern, &lines, false, findings);
            }
        }
        (_, Some(omaspec_uml::Diagram::Structure(d))) if options.require_declared => {
            check_structure_pages(d, &lines, findings);
        }
        (_, Some(omaspec_uml::Diagram::Flow(d))) if options.require_declared => {
            undeclared::check(&d.names, &lines, true, findings);
        }
        _ => {}
    }
}

/// A block of Omaspec's own syntax ([`crate::kind::OWN_BLOCKS`]): no
/// other tool draws it, worth knowing before the file goes where Omaspec
/// is not.
fn own(code: &str, lines: &[&str], findings: &mut Vec<Finding>) {
    if !crate::kind::own_block(code) {
        return;
    }
    let Some(at) = lines.iter().position(|l| puml_start().is_match(l.trim())) else {
        return;
    };
    let start = lines[at].split_whitespace().next().unwrap_or_default();
    findings.push(Finding::new(
        "omaspec-only",
        at,
        Severity::Info,
        format!("`{start}` is Omaspec's own: PlantUML and the tools built on it do not draw it"),
    ));
}

/// What Omaspec's own engine says when it draws `code`, beyond what its
/// reading says: a skinparam a drawer does not draw, a diagram the
/// preprocessor writes. Too slow for every key typed, it is for `lint`
/// and `check` on the command line. A diagram that includes files is
/// left alone: where they are is not known here. One that includes only
/// PlantUML's standard library is not: the engine knows without reading
/// anything what of it it has (C4, ArchiMate) and what it lacks.
pub fn drawing(code: &str) -> Option<Finding> {
    let files = code.lines().any(|line| {
        let line = line.trim_start();
        // Quoted too, as the preprocessor unquotes it.
        let library = line
            .split_once(char::is_whitespace)
            .is_some_and(|(_, path)| {
                path.trim_start()
                    .trim_start_matches(['"', '\''])
                    .starts_with('<')
            });
        (line.starts_with("!include") || line.starts_with("!import")) && !library
    });
    if files {
        return None;
    }
    said(omaspec_uml::render(code).err()?)
}

/// A refusal of the engine as a finding. A mistake PlantUML refuses too
/// is an error. Anything else is drawn by the Java PlantUML where it is
/// installed, and not at all where it is not: worth knowing before the
/// diagram goes where Java is not.
fn said(declined: omaspec_uml::Declined) -> Option<Finding> {
    let line = declined.line.unwrap_or(0);
    Some(if declined.refused {
        Finding::new("refused", line, Severity::Error, declined.reason)
    } else {
        Finding::java(line, &declined.reason)
    })
}

/// Whether `finding` says that only the Java PlantUML draws its diagram:
/// a hint, which `--strict` holds as a failure, since such a diagram is
/// not drawn where Java is not.
pub fn only_java(finding: &Finding) -> bool {
    finding.java_only
}

/// Whether `finding` says that Omaspec's native Mermaid drawer declined
/// the diagram and left it to mmdr: a hint, which `--strict` holds as a
/// failure (REQ-027).
pub fn only_mmdr(finding: &Finding) -> bool {
    finding.code == "mmdr-only"
}

/// How [`engine`]'s finding ends when only Java draws the diagram.
const JAVA_ONLY: &str = "only the Java PlantUML draws this diagram";

/// Entries of the block of lines by hand that do not read, and a second
/// entry for the same line or the same box: the drawing leaves both out.
fn lines_by_hand(code: &str, findings: &mut Vec<Finding>) {
    use omaspec_uml::hand::Hand;
    let Some(block) = omaspec_uml::hand::read(code) else {
        return;
    };
    let mut seen = HashSet::new();
    let mut held = HashSet::new();
    let mut labelled = HashSet::new();
    let mut whole = false;
    let mut boxes = HashSet::new();
    for entry in &block.entries {
        let said = match &entry.read {
            Err(why) => Some(format!("{}. This entry is left out", capitalized(why))),
            Ok(Hand::Line(line)) if !seen.insert(line.key.clone()) => Some(format!(
                "{} has its shape above already; this one is left out",
                line.key
            )),
            Ok(Hand::Hold(hold)) if !held.insert(hold.name.clone()) => Some(format!(
                "{} is held in place above already; this entry is left out",
                hold.name
            )),
            Ok(Hand::Label(label)) if !labelled.insert(label.key.clone()) => Some(format!(
                "the label of {} has its side above already; this entry is left out",
                label.key
            )),
            Ok(Hand::Apart(apart)) => match &apart.at {
                None if whole => {
                    Some("the lines stay apart above already; this entry is left out".to_owned())
                }
                None => {
                    whole = true;
                    None
                }
                Some(name) if !boxes.insert(name.clone()) => Some(format!(
                    "{name} stays apart above already; this entry is left out"
                )),
                Some(_) => None,
            },
            Ok(_) => None,
        };
        if let Some(said) = said {
            findings.push(
                Finding::new("stale-entry", entry.line, Severity::Warning, said)
                    .with(Fix::remove("Take the entry out", entry.line)),
            );
        }
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Reports unknown `after` and `until` task ids in a Mermaid Gantt chart,
/// offering a fix when one declared task id is an edit or two away (REQ-219).
fn gantt_unknown_tasks(body: &str, offset: usize, lines: &[&str], findings: &mut Vec<Finding>) {
    for miss in omaspec_uml::gantt::mermaid_unknown_tasks(body) {
        let row = miss.line + offset;
        let wanted: Vec<char> = miss.id.chars().collect();
        let max = if wanted.len() < 5 { 1 } else { 2 };
        let mut close: Vec<(usize, &str)> = miss
            .declared
            .iter()
            .filter_map(|decl| {
                let d = distance(&wanted, &decl.chars().collect::<Vec<_>>(), max);
                (d > 0 && d <= max).then_some((d, decl.as_str()))
            })
            .collect();
        close.sort_by_key(|&(d, name)| (d, name));
        let unique = match close.as_slice() {
            [(_, meant)] => Some(*meant),
            [(d0, meant), (d1, _), ..] if d0 < d1 => Some(*meant),
            _ => None,
        };
        let message = match unique {
            Some(meant) => format!(
                "`{} {}` names an unknown task `{}` (did you mean `{meant}`?)",
                miss.kind, miss.id, miss.id
            ),
            None => format!(
                "`{} {}` names an unknown task `{}`",
                miss.kind, miss.id, miss.id
            ),
        };
        let fix = unique.and_then(|meant| {
            lines
                .get(row)
                .and_then(|raw| replace_gantt_task_id(raw, &miss.id, meant))
                .map(|with| Fix::replace(format!("Write {meant}"), row, with))
        });
        findings.push(Finding::new("unknown-task", row, Severity::Warning, message).with(fix));
    }
}

fn replace_gantt_task_id(raw_line: &str, old_id: &str, new_id: &str) -> Option<String> {
    let colon = raw_line.find(':')?;
    let meta = &raw_line[colon + 1..];
    let id_char = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-');
    let mut matches = meta.match_indices(old_id).filter(|&(i, _)| {
        !id_char(meta[..i].chars().next_back()) && !id_char(meta[i + old_id.len()..].chars().next())
    });
    let (first, _) = matches.next()?;
    matches.next().is_none().then(|| {
        let abs = colon + 1 + first;
        format!(
            "{}{new_id}{}",
            &raw_line[..abs],
            &raw_line[abs + old_id.len()..]
        )
    })
}

/// A line without string contents and without a `'` comment, trimmed.
fn strip_noise(line: &str) -> String {
    let s = crate::text::strip_strings(line);
    if s.trim_start().starts_with('\'') {
        String::new()
    } else {
        s.trim().to_owned()
    }
}

fn first_word(t: &str) -> String {
    t.split_whitespace()
        .next()
        .unwrap_or_default()
        .to_lowercase()
}

/// Removes the innermost open block that `matches`.
fn close(stack: &mut Vec<(usize, String)>, matches: impl Fn(&str) -> bool) {
    if let Some(i) = stack.iter().rposition(|(_, kind)| matches(kind)) {
        stack.remove(i);
    }
}

fn mermaid_syntax(lines: &[&str]) -> Vec<Finding> {
    let joined = lines.join("\n");
    let (body, offset) = crate::lang::mermaid_body(&joined);
    let body_lines: Vec<&str> = body.split('\n').collect();
    let lines = &body_lines[..];
    let mut findings = Vec::new();
    // The head, found and judged as mmdr finds and reads it (REQ-089).
    if let Some(i) = crate::mermaid_head::head_line(lines)
        && !puml_start().is_match(lines[i].trim_start_matches('\u{feff}').trim())
    {
        use crate::mermaid_head::{self as head, Head};
        let line = lines[i];
        match head::head_in(lines, i) {
            // Refused by render, in these words, on this line.
            Head::Unknown => findings.push(
                Finding::new(
                    "unknown-head",
                    i,
                    Severity::Error,
                    head::unknown_said_in(lines, i),
                )
                .with(
                    (!head::is_sysml_in(lines, i))
                        .then(|| kind_meant(line))
                        .flatten()
                        .map(|(word, kind)| {
                            Fix::replace(format!("Write {kind}"), i, line.replacen(&word, kind, 1))
                        }),
                ),
            ),
            // Drawn as a flowchart, and only told.
            Head::Flowchart => findings.push(Finding::new(
                "unknown-head",
                i,
                Severity::Warning,
                "Unknown diagram head — expected flowchart / sequenceDiagram / …",
            )),
            Head::Kind => {
                if let Some((word, written)) = head::misspelled(line) {
                    findings.push(
                        Finding::new(
                            "not-mermaid-js",
                            i,
                            Severity::Info,
                            format!(
                                "Omaspec draws this, mermaid.js (GitHub) takes the kind only as `{written}`, not `{word}`"
                            ),
                        )
                        .with(Fix::replace(
                            format!("Write {written}"),
                            i,
                            line.replacen(&word, written, 1),
                        )),
                    );
                }
            }
        }
    }

    let head_kind = crate::mermaid_head::head_line(lines)
        .and_then(|i| crate::mermaid_head::kind_of(lines[i]))
        .unwrap_or_default();
    let subgraph_blocks =
        head_kind.is_empty() || matches!(head_kind, "flowchart" | "graph" | "swimlane");
    let sequence_blocks = head_kind.is_empty() || head_kind == "sequencediagram";
    let note_blocks = head_kind.is_empty()
        || matches!(
            head_kind,
            "sequencediagram" | "statediagram" | "statediagram-v2"
        );
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut in_init = false;
    for (row, raw) in lines.iter().enumerate() {
        if raw.trim().starts_with("%%{") {
            in_init = true;
        }
        if in_init {
            if raw.contains("}%%") {
                in_init = false;
            }
            continue;
        }
        let t = strip_noise(raw);
        if t.is_empty() || t.starts_with("%%") {
            continue;
        }
        if subgraph_blocks
            && let Some(c) = re!(r"(?i)^(subgraph)\b").captures(&t)
            && !re!(r"^(?:[(\[{]|\s*[-<.:])").is_match(&t[c[0].len()..])
        {
            stack.push((row, first_word(&t)));
        } else if sequence_blocks
            && let Some(c) = re!(r"(?i)^(loop|alt|opt|par|critical|break|rect|box)\b").captures(&t)
            && !re!(r"^(?:[(\[{]|\s*[-<.:])").is_match(&t[c[0].len()..])
        {
            stack.push((row, first_word(&t)));
        } else if note_blocks
            && re!(r"(?i)^note\s+(?:left\s+of|right\s+of|over)\b").is_match(&t)
            && !t.contains(':')
        {
            stack.push((row, "note".into()));
        } else if re!(r"(?i)^end(?:note)?\b").is_match(&t) || re!(r"^\}\s*$").is_match(&t) {
            stack.pop();
        }
    }
    for (row, kind) in stack {
        let closer = if kind == "note" { "end note" } else { "end" };
        findings.push(
            Finding::new(
                "unclosed-block",
                row,
                Severity::Warning,
                format!("Unclosed {kind}"),
            )
            .with(closed(lines, row, &kind, closer)),
        );
    }
    if offset > 0 {
        for f in &mut findings {
            f.line += offset;
            if let Some(fix) = &mut f.fix {
                fix.line += offset;
            }
        }
    }
    findings
}

/// The blocks of a PlantUML diagram: `@start…` and `@end…`, groups,
/// notes, braces. In a scenario (`sequence`) a group ends with `end`,
/// whatever its title ends with.
fn plantuml_syntax(lines: &[&str], sequence: bool) -> Vec<Finding> {
    let mut findings = Vec::new();

    let mut starts: Vec<(usize, String)> = Vec::new();
    for (row, line) in lines.iter().enumerate() {
        let t = line.trim();
        if let Some(c) = re!(r"(?i)^@start([A-Za-z]+)\b").captures(t) {
            starts.push((row, c[1].to_lowercase()));
        }
        if let Some(c) = re!(r"(?i)^@end([A-Za-z]+)\b").captures(t) {
            let kind = c[1].to_lowercase();
            close(&mut starts, |k| k == kind);
        }
    }
    for (row, kind) in starts {
        findings.push(
            Finding::new(
                "missing-end",
                row,
                Severity::Error,
                format!("@start{kind} without matching @end{kind}"),
            )
            .with(Fix::insert(
                format!("Add @end{kind} at the end"),
                diagram_end(lines, row),
                format!("@end{kind}"),
            )),
        );
    }

    let is_group = |k: &str| matches!(k, "alt" | "opt" | "loop" | "par" | "critical" | "group");
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut in_block_comment = false;
    // Selectors in a <style> block look like keywords (`note {`).
    let mut in_style = false;
    for (row, raw) in lines.iter().enumerate() {
        if in_block_comment {
            if raw.contains("'/") {
                in_block_comment = false;
            }
            continue;
        }
        if in_style || re!(r"(?i)^\s*<style>").is_match(raw) {
            in_style = !re!(r"(?i)</style>").is_match(raw);
            continue;
        }
        if raw.trim_start().starts_with("/'") && !raw.contains("'/") {
            in_block_comment = true;
            continue;
        }
        let t = strip_noise(raw);
        // Inside a note only its end counts: its text may say anything.
        if stack.last().is_some_and(|(_, kind)| kind == "note") {
            if is_note_closer(&t) {
                close(&mut stack, |k| k == "note");
            }
            continue;
        }
        if t.is_empty()
            || puml_start().is_match(&t)
            || re!(r"(?i)^@end").is_match(&t)
            || re!(r"(?i)^(else(?:if)?|elseif)\b").is_match(&t)
            || is_note_one_line(&t)
        {
            continue;
        }
        // `Critical --> Landed` or `Loop : entry / x` names a state or a
        // participant: an arrow or a description follows, not a label.
        if let Some(c) = re!(r"(?i)^(alt|opt|loop|par|critical|group|box)\b").captures(&t)
            && !re!(r"^\s*[-<.:]").is_match(&t[c[0].len()..])
        {
            // `alt#Gold` is an `alt`; `group Name {` closes with `}`, but
            // in a scenario, where `{` ends its title.
            let mut kind = c[1].to_lowercase();
            if t.ends_with('{') && !sequence {
                kind.push_str(" {");
            }
            stack.push((row, kind));
        } else if is_note_block_open(&t) {
            stack.push((row, "note".into()));
        } else if is_note_closer(&t) {
            close(&mut stack, |k| k == "note");
        } else if re!(r"(?i)^end\s*box\b").is_match(&t) {
            close(&mut stack, |k| k == "box");
        } else if re!(
            r"(?i)^end\s*(?:if|while|switch|legend|title|header|footer|caption|ref|fork|split)\b"
        )
        .is_match(&t)
        {
            // Activity and text blocks close without a matching opener here.
        } else if let Some(c) = re!(r"(?i)^end\s+(alt|opt|loop|par|critical|group)\b").captures(&t)
        {
            let kind = c[1].to_lowercase();
            close(&mut stack, |k| k == kind);
        } else if re!(r"(?i)^end\s*$").is_match(&t) {
            close(&mut stack, is_group);
        } else if let Some(c) = re!(r"(?i)^state\s+(.*?)\s*\{$").captures(&t) {
            // PlantUML ends a state without its `}` with the diagram.
            stack.push((row, format!("state {} {{", declared_state(&c[1]))));
        } else if re!(r"(?i)^skinparam\b.*\{$").is_match(&t) {
            stack.push((row, "skinparam {".into()));
        } else if t == "}" {
            close(&mut stack, |k| k.ends_with(" {"));
        }
    }
    for (row, kind) in stack {
        let closer = match kind.as_str() {
            k if k.ends_with(" {") => "}",
            "box" => "end box",
            "note" => "end note",
            _ => "end",
        };
        let word = kind.trim_end_matches(" {");
        findings.push(
            Finding::new(
                "unclosed-block",
                row,
                Severity::Warning,
                format!("Unclosed {kind}"),
            )
            .with(closed(lines, row, word, closer)),
        );
    }
    findings
}

/// The name a `state … {` line declares: its alias, else its name.
fn declared_state(decl: &str) -> &str {
    let decl = decl.trim();
    if let Some((_, alias)) = decl.split_once(" as ") {
        return alias.split_whitespace().next().unwrap_or(alias);
    }
    match decl.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next().unwrap_or(quoted),
        None => decl.split_whitespace().next().unwrap_or(decl),
    }
}

/// A meaningful line and its zero-based number.
struct Row<'a> {
    row: usize,
    text: &'a str,
}

/// Mermaid lines after the header, without comments, fences and front matter.
fn mermaid_rows<'a>(lines: &[&'a str]) -> Vec<Row<'a>> {
    let mut rows = Vec::new();
    let mut head = false;
    let mut front = false;
    let mut in_init = false;
    for (row, raw) in lines.iter().enumerate() {
        let l = raw.trim();
        if in_init {
            in_init = !l.contains("}%%");
            continue;
        }
        if l.starts_with("%%{") {
            in_init = !l.contains("}%%");
            continue;
        }
        if l.is_empty() || l.starts_with("%%") || l.starts_with("```") {
            continue;
        }
        if l == "---" {
            front = !front;
            continue;
        }
        if front {
            continue;
        }
        if !head {
            head = true;
            continue;
        }
        rows.push(Row { row, text: l });
    }
    rows
}

/// The rules about a sequence diagram's participants, from where each
/// name is written.
fn sequence(
    names: &[Mention],
    lines: &[&str],
    require_declared: bool,
    findings: &mut Vec<Finding>,
) {
    let decls: Vec<&Mention> = names.iter().filter(|m| m.declares).collect();
    // Name → index of the declaration that owns it.
    let mut declared: HashMap<&str, usize> = HashMap::new();
    for (i, d) in decls.iter().enumerate() {
        match declared.get(d.name.as_str()) {
            Some(&first) => {
                let found = Finding::new(
                    "declared-twice",
                    d.line,
                    Severity::Warning,
                    format!(
                        "{} is declared twice (first {}).",
                        d.name,
                        crate::lines_away(d.line, decls[first].line)
                    ),
                );
                // A second line that says no more than the first goes.
                let text = |line: usize| lines.get(line).map(|l| l.trim());
                let again = d.line != decls[first].line && text(d.line) == text(decls[first].line);
                findings.push(
                    found.with(
                        again.then(|| Fix::remove("Take out the second declaration", d.line)),
                    ),
                );
            }
            None => {
                declared.insert(&d.name, i);
            }
        }
        if !d.shown.is_empty() && d.shown != d.name {
            declared.entry(&d.shown).or_insert(i);
        }
    }
    let keys: Vec<&str> = decls.iter().map(|d| d.name.as_str()).collect();
    let near = Near::new(&keys);
    let mut used: HashSet<&str> = HashSet::new();
    let mut warned: HashSet<&str> = HashSet::new();
    for m in names.iter().filter(|m| !m.declares) {
        let name = m.name.as_str();
        used.insert(name);
        if declared.contains_key(name) || warned.contains(name) {
            continue;
        }
        if !require_declared && decls.is_empty() {
            continue;
        }
        let suggestion = if decls.is_empty() {
            None
        } else {
            near.unique_of(name)
        };
        if !require_declared && suggestion.is_none() {
            continue;
        }
        warned.insert(name);
        let (message, fixed) = match suggestion {
            Some(near) => (
                format!(
                    "{name} is not declared. Did you mean {near}? PlantUML and Mermaid would draw a new participant."
                ),
                lines
                    .get(m.line)
                    .and_then(|line| fix::safe_renamed(line, name, near))
                    .map(|line| Fix::replace(format!("Write {near} for {name}"), m.line, line)),
            ),
            None => (
                format!(
                    "{name} is not declared. PlantUML and Mermaid would draw a new participant."
                ),
                None,
            ),
        };
        findings.push(
            Finding::new("undeclared-participant", m.line, Severity::Warning, message).with(fixed),
        );
    }
    for (i, d) in decls.iter().enumerate() {
        if declared.get(d.name.as_str()) != Some(&i) {
            continue;
        }
        if !used.contains(d.name.as_str())
            && !(!d.shown.is_empty() && used.contains(d.shown.as_str()))
        {
            findings.push(Finding::new(
                "unused-participant",
                d.line,
                Severity::Info,
                format!(
                    "{} is declared but never sends or receives a message.",
                    d.name
                ),
            ));
        }
    }
}

/// A swimlane, `|Lane|` or `|#color|Lane|`, with its name.
fn puml_swimlane() -> &'static Regex {
    re!(r"^\|(?:#[^|]*\|)?([^|]+)\|")
}

fn swimlanes(rows: &[Row], lines: &[&str], findings: &mut Vec<Finding>) {
    // Normalized name → (spelling, row) in order of appearance.
    let mut lanes: Vec<(String, Vec<(&str, usize)>)> = Vec::new();
    for r in rows {
        let Some(c) = puml_swimlane().captures(r.text) else {
            continue;
        };
        let raw = c.get(1).map_or("", |m| m.as_str());
        let norm = re!(r"\s+").replace_all(raw.trim(), " ").to_lowercase();
        match lanes.iter_mut().find(|(n, _)| *n == norm) {
            Some((_, list)) => list.push((raw, r.row)),
            None => lanes.push((norm, vec![(raw, r.row)])),
        }
    }
    for (_, list) in &lanes {
        let mut counts: Vec<(&str, usize)> = Vec::new();
        for &(raw, _) in list {
            match counts.iter_mut().find(|(s, _)| *s == raw) {
                Some((_, n)) => *n += 1,
                None => counts.push((raw, 1)),
            }
        }
        if counts.len() < 2 {
            continue;
        }
        counts.sort_by_key(|&(_, n)| std::cmp::Reverse(n));
        let main = counts[0].0;
        for &(raw, row) in list {
            if raw != main {
                let found = Finding::new(
                    "lane-spelling",
                    row,
                    Severity::Warning,
                    format!(
                        "Lane \"{raw}\" differs from \"{main}\" only in case or spaces. PlantUML draws two lanes."
                    ),
                );
                let fixed = lines.get(row).map(|line| {
                    Fix::replace(
                        format!("Write the lane as \"{main}\""),
                        row,
                        line.replacen(&format!("|{raw}|"), &format!("|{main}|"), 1),
                    )
                });
                findings.push(found.with(fixed));
            }
        }
    }
}

/// A state named once whose name is near one named often: a typo, mostly.
fn state_names(names: &[Mention], skip: &HashSet<String>, findings: &mut Vec<Finding>) {
    // State name → rows it appears on, in order of first appearance.
    let mut seen: Vec<(&str, Vec<usize>)> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    for m in names {
        let name = m.name.as_str();
        if name.is_empty() || name == "[*]" {
            continue;
        }
        match index.get(name) {
            Some(&i) => seen[i].1.push(m.line),
            None => {
                index.insert(name, seen.len());
                seen.push((name, vec![m.line]));
            }
        }
    }
    let frequent: Vec<&str> = seen
        .iter()
        .filter(|(_, rows)| rows.len() > 1)
        .map(|(n, _)| *n)
        .collect();
    let near = Near::new(&frequent);
    for (name, rows) in &seen {
        if rows.len() != 1 || name.chars().count() < 4 || skip.contains(*name) {
            continue;
        }
        if let Some(near) = near.of(name) {
            findings.push(Finding::new(
                "lone-state",
                rows[0],
                Severity::Info,
                format!("State {name} appears only here. Did you mean {near}?"),
            ));
        }
    }
}

/// Names a typo may be close to, prepared once, so that a diagram with
/// thousands of names stays quick: only names of a near length are
/// compared, and only those whose letters are near enough get the full
/// edit distance.
struct Near<'a> {
    names: Vec<Candidate<'a>>,
    /// Length in characters → indexes into `names`, in order.
    by_length: HashMap<usize, Vec<usize>>,
}

struct Candidate<'a> {
    name: &'a str,
    /// Lower case.
    low: Vec<char>,
    /// `low`, sorted.
    letters: Vec<char>,
}

impl<'a> Near<'a> {
    fn new(candidates: &[&'a str]) -> Self {
        let mut by_length: HashMap<usize, Vec<usize>> = HashMap::new();
        let names: Vec<Candidate> = candidates
            .iter()
            .enumerate()
            .map(|(i, &name)| {
                let low: Vec<char> = name.to_lowercase().chars().collect();
                by_length.entry(low.len()).or_default().push(i);
                let mut letters = low.clone();
                letters.sort_unstable();
                Candidate { name, low, letters }
            })
            .collect();
        Self { names, by_length }
    }

    /// The first candidate that differs from `name` only in case or by a
    /// small edit distance (1, or 2 for names longer than five characters).
    fn of(&self, name: &str) -> Option<&'a str> {
        let low: Vec<char> = name.to_lowercase().chars().collect();
        if low.len() < 3 {
            return None;
        }
        let max = if low.len() > 5 { 2 } else { 1 };
        let mut letters = low.clone();
        letters.sort_unstable();
        (low.len().saturating_sub(max)..=low.len() + max)
            .filter_map(|length| self.by_length.get(&length))
            .flatten()
            .copied()
            .filter(|&i| {
                let c = &self.names[i];
                c.name != name
                    && (c.low == low
                        || (c.low.len() >= 3
                            && unshared(&letters, &c.letters) <= max
                            && distance(&low, &c.low, max) <= max))
            })
            .min()
            .map(|i| self.names[i].name)
    }

    /// Like [`Self::of`], but returns the strictly closest candidate (a
    /// case-only match beats any edit) and `None` when two distinct
    /// candidates tie at the same edit distance.
    fn unique_of(&self, name: &str) -> Option<&'a str> {
        let low: Vec<char> = name.to_lowercase().chars().collect();
        if low.len() < 3 {
            return None;
        }
        let max = if low.len() > 5 { 2 } else { 1 };
        let mut letters = low.clone();
        letters.sort_unstable();
        let mut best: Option<(usize, &'a str)> = None;
        let mut tied = false;
        for length in low.len().saturating_sub(max)..=low.len() + max {
            let Some(indices) = self.by_length.get(&length) else {
                continue;
            };
            for &i in indices {
                let c = &self.names[i];
                if c.name == name {
                    continue;
                }
                let dist = if c.low == low {
                    0
                } else if c.low.len() >= 3 && unshared(&letters, &c.letters) <= max {
                    let d = distance(&low, &c.low, max);
                    if d > max {
                        continue;
                    }
                    d
                } else {
                    continue;
                };
                match best {
                    None => {
                        best = Some((dist, c.name));
                        tied = false;
                    }
                    Some((d, _)) if dist < d => {
                        best = Some((dist, c.name));
                        tied = false;
                    }
                    Some((d, prev)) if dist == d && prev != c.name => {
                        tied = true;
                    }
                    _ => {}
                }
            }
        }
        (!tied).then(|| best.map(|(_, name)| name)).flatten()
    }
}

/// How many letters of one sorted list the other lacks, the larger count
/// of the two. An edit changes at most one letter on each side, so the
/// edit distance is at least this.
fn unshared(a: &[char], b: &[char]) -> usize {
    let (mut i, mut j, mut shared) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                shared += 1;
                i += 1;
                j += 1;
            }
        }
    }
    (a.len() - shared).max(b.len() - shared)
}

/// Edit distance counting a swap of two neighbouring characters as one edit
/// (optimal string alignment), but only up to `max`; larger distances return
/// `max + 1`. `Auht` is one edit from `Auth`.
fn distance(a: &[char], b: &[char], max: usize) -> usize {
    if a.len().abs_diff(b.len()) > max {
        return max + 1;
    }
    let mut before: Vec<usize> = Vec::new();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i];
        let mut best = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (prev[j] + 1).min(row[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(before[j - 2] + 1);
            }
            row.push(v);
            best = best.min(v);
        }
        // A row's minimum never drops by more than one per row, and a swap
        // reaches back only one row, so the distance can only grow from here.
        if best > max {
            return max + 1;
        }
        before = std::mem::replace(&mut prev, row);
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages(code: &str, lang: Language) -> Vec<(usize, Severity, String)> {
        lint(code, lang)
            .into_iter()
            .map(|f| (f.line, f.severity, f.message))
            .collect()
    }

    fn codes(code: &str, lang: Language) -> Vec<(usize, &'static str)> {
        lint(code, lang)
            .into_iter()
            .map(|f| (f.line, f.code))
            .collect()
    }

    /// The rules about names read what the engine read, so they know
    /// every line that names something, not the two a pattern knew.
    #[test]
    fn the_names_are_the_ones_the_engine_read() {
        // A transition written backwards and a description name the state
        // too: `Runing` is the one written once.
        let state = "@startuml\n[*] --> Running\nStopped <-- Running : stop\nStopped : at rest\nRuning --> Stopped\n@enduml\n";
        assert_eq!(codes(state, Language::PlantUml), [(4, "lone-state")]);
        // A note and an activation use a participant as a message does.
        let sequence = "@startuml\nparticipant Alice\nparticipant Bob\nparticipant Carol\nAlice -> Bob : hi\nnote over Carol : waits\nactivate Alise\n@enduml\n";
        assert_eq!(
            codes(sequence, Language::PlantUml),
            [(6, "undeclared-participant")]
        );
        let mermaid = "sequenceDiagram\n  participant Alice\n  participant Bob\n  participant Alice\n  Alice->>Bobb: hi\n";
        assert_eq!(
            codes(mermaid, Language::Mermaid),
            [
                (2, "unused-participant"),
                (3, "declared-twice"),
                (4, "undeclared-participant")
            ]
        );
        let chart = "stateDiagram-v2\n  [*] --> Running\n  Running --> Stopped\n  Stopped: at rest\n  note right of Stopped: done\n  Runing --> Stopped\n";
        assert_eq!(codes(chart, Language::Mermaid), [(5, "lone-state")]);
        // A note names its state in PlantUML as well.
        let noted = "@startuml\n[*] --> Running\nRunning --> Runing\nnote right of Runing : on purpose\nRunning --> [*]\n@enduml\n";
        assert_eq!(codes(noted, Language::PlantUml), []);
        // `create` declares the participant it creates.
        let created = "@startuml\nparticipant Alice\nparticipant Bob\nAlice -> Bob : hi\ncreate Bobb\nAlice -> Bobb : new\n@enduml\n";
        assert_eq!(codes(created, Language::PlantUml), []);
    }

    /// A diagram the engine declines keeps its rules about names: its
    /// lines are read by pattern.
    #[test]
    fn a_declined_diagram_has_its_names_read_by_pattern() {
        let state = "@startuml\n[*] --> Running\nRunning --> Stopped\nStopped --> Running\nRuning --> Stopped\nnewpage\n@enduml\n";
        assert!(omaspec_uml::parse(state).is_err());
        let found = codes(state, Language::PlantUml);
        assert!(found.contains(&(4, "lone-state")), "{found:?}");
        let sequence = "@startuml\nparticipant Alice\nparticipant Bob\nAlice -> Bobb : hi\nskin rose\n@enduml\n";
        assert!(omaspec_uml::parse(sequence).is_err());
        let found = codes(sequence, Language::PlantUml);
        assert!(found.contains(&(3, "undeclared-participant")), "{found:?}");
        assert!(found.contains(&(2, "unused-participant")), "{found:?}");
    }

    #[test]
    fn lines_by_hand_that_do_not_read_or_come_twice() {
        let code = "@startuml\nA --> B\n\n' lines by hand (Omaspec)\n' A -> B at 0.5 -60\n' A -> B at 0.2 1\n' B -> A at 0.5\n' C after A\n' C before B\n' C after\n' apart\n' apart\n' apart at Idle\n' apart at Idle\n@enduml\n";
        assert_eq!(
            messages(code, Language::PlantUml),
            [
                (
                    5,
                    Severity::Warning,
                    "A -> B has its shape above already; this one is left out".into()
                ),
                (
                    6,
                    Severity::Warning,
                    "A corner is two numbers, across and down. This entry is left out".into()
                ),
                (
                    8,
                    Severity::Warning,
                    "C is held in place above already; this entry is left out".into()
                ),
                (
                    9,
                    Severity::Warning,
                    "A box held in place reads `Box after Neighbor`, `before`, `below`, \
                     `above`, `right of`, `left of` or `level with`. This entry is left out"
                        .into()
                ),
                (
                    11,
                    Severity::Warning,
                    "the lines stay apart above already; this entry is left out".into()
                ),
                (
                    13,
                    Severity::Warning,
                    "Idle stays apart above already; this entry is left out".into()
                ),
            ]
        );
        let flow =
            "flowchart LR\n  A --> B\n  %% lines by hand (Omaspec)\n  %% A -> B at 0.5 -60\n";
        assert!(messages(flow, Language::Mermaid).is_empty());
    }

    /// The hint on a Gantt colored-day line, which only Java draws.
    fn found_java() -> Finding {
        lint(
            "@startgantt\n2020-07-04 is colored in salmon\n[A] lasts 3 days\n@endgantt\n",
            Language::PlantUml,
        )
        .remove(0)
    }

    /// The findings of `code` but the note that only Java draws it.
    fn but_java(code: &str) -> Vec<(usize, Severity, String)> {
        messages(code, Language::PlantUml)
            .into_iter()
            .filter(|(_, _, message)| !message.ends_with(JAVA_ONLY))
            .collect()
    }

    #[test]
    fn a_line_only_java_draws_is_named() {
        let found = messages(
            "@startgantt\n2020-07-04 is colored in salmon\n[A] lasts 3 days\n@endgantt\n",
            Language::PlantUml,
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].0, found[0].1), (1, Severity::Info));
        assert!(found[0].2.ends_with(JAVA_ONLY), "{found:?}");
        assert!(only_java(&found_java()));
        // Said in other words, a hint is no such finding.
        assert!(!only_java(&Finding::new(
            "refused",
            1,
            Severity::Info,
            found[0].2.clone()
        )));
        // Drawing says what reading does not: a skinparam no drawer draws,
        // a diagram the preprocessor writes. One that includes others is
        // left alone.
        let skin = "@startuml\nskinparam componentStyle fancy\n[Web] --> [Api]\n@enduml\n";
        assert!(lint(skin, Language::PlantUml).iter().all(|f| !only_java(f)));
        assert!(drawing(skin).is_some_and(|f| only_java(&f) && f.line == 1));
        let written =
            "@startgantt\n!$a = 1\n2020-07-04 is colored in salmon\n[A] lasts 3 days\n@endgantt\n";
        assert!(drawing(written).is_some_and(|f| only_java(&f)));
        assert!(drawing("@startuml\n!include other.puml\nA -> B\n@enduml\n").is_none());
        // REQ-115: what of the standard library Omaspec lacks is said; C4,
        // which it draws, is not.
        let aws = "@startuml\n!include <awslib/AWSCommon>\nA -> B\n@enduml\n";
        assert!(
            drawing(aws).is_some_and(|f| only_java(&f)
                && f.line == 1
                && f.message.contains("standard library")),
            "{:?}",
            drawing(aws)
        );
        let quoted = "@startuml\n!include \"<awslib/AWSCommon>\"\nA -> B\n@enduml\n";
        assert!(
            drawing(quoted).is_some_and(|f| only_java(&f)),
            "{:?}",
            drawing(quoted)
        );
        let c4 = "@startuml\n!include <C4/C4_Container>\nPerson(u, \"User\")\n@enduml\n";
        assert!(drawing(c4).is_none(), "{:?}", drawing(c4));
        assert!(drawing("@startuml\nA -> B\n@enduml\n").is_none());
        // What Omaspec draws itself says nothing.
        assert!(but_java("@startuml\nA -> B : hi\n@enduml\n").is_empty());
        // What PlantUML refuses too is an error: a rule PlantUML reads as
        // the picture's header.
        let found = messages(
            "@startebnf\nheader = \"x\", body ;\nbody = \"y\" ;\n@endebnf\n",
            Language::PlantUml,
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].0, found[0].1), (1, Severity::Error));
        assert!(found[0].2.contains("named `header`"), "{found:?}");
        assert!(messages("@startuml\nA -> B : hi\n@enduml\n", Language::PlantUml).is_empty());
    }

    /// From PlantUML's own examples: blocks that are closed after all.
    #[test]
    fn closed_blocks_are_not_reported() {
        for code in [
            "@startuml\nstate A\nnote right of A\n note\n on A\nend note\n@enduml",
            "@startuml\nstart\ngroup Init {\n  :read;\n}\nstop\n@enduml",
            // In a scenario `{` ends the group's title, and `end` ends it.
            "@startuml\nA -> B : hi\ngroup Talk {\n  B -> A : yes\nend\n@enduml",
            "@startuml\nA -> B : hi\nalt#Gold #LightBlue ok\n  B -> A : yes\nelse #Pink no\n  B -> A : no\nend\n@enduml",
            "@startgantt\n[a] requires 2 days\nnote bottom\n  note for a\nend note\n@endgantt",
        ] {
            // Group colors only the Java PlantUML draws, which says so.
            let found = but_java(code);
            assert!(found.is_empty(), "{code:?}: {found:?}");
        }
        let found = messages(
            "@startuml\nstart\ngroup Init {\n  :read;\nstop\n@enduml",
            Language::PlantUml,
        );
        assert_eq!(found, [(2, Severity::Warning, "Unclosed group {".into())]);
        // A `}` closes the innermost state, so the outer one is left
        // open; a skin parameter's braces are no state's.
        let found = messages(
            "@startuml\nstate \"Long name\" as L {\n  state P #pink {\n    [*] --> X\n  skinparam state {\n    BackgroundColor red\n  }\n}\n@enduml",
            Language::PlantUml,
        );
        assert_eq!(found, [(1, Severity::Warning, "Unclosed state L {".into())]);
        assert!(
            messages(
                "@startuml\nstate P{\n[*] --> X\n}\n@enduml",
                Language::PlantUml
            )
            .is_empty()
        );
    }

    /// PlantUML draws a block left open, ended by the diagram, and so
    /// does the engine: lint names the block, and no engine to install.
    #[test]
    fn a_block_left_open_is_a_warning_and_is_drawn() {
        for (code, said) in [
            (
                "@startuml\nstart\nif (x) then (y)\n  :a;\nstop\n@enduml\n",
                (2, Severity::Warning, "Unclosed if".to_owned()),
            ),
            (
                "@startuml\nAlice -> Bob : hi\nalt ok\n  Bob -> Alice : yes\n@enduml\n",
                (2, Severity::Warning, "Unclosed alt".to_owned()),
            ),
        ] {
            assert!(omaspec_uml::render(code).is_ok(), "{code}");
            assert_eq!(messages(code, Language::PlantUml), [said], "{code}");
        }
    }

    #[test]
    fn activity_note_top_and_bottom_are_refused_not_java_only() {
        for code in [
            "@startuml\nstart\n:Step;\nnote bottom: hi\nstop\n@enduml\n",
            "@startuml\nstart\n:Step;\nnote top\n  hi\nend note\nstop\n@enduml\n",
            "@startuml\nstart\n:Step;\nfloating note bottom: hi\nstop\n@enduml\n",
        ] {
            let findings = lint(code, Language::PlantUml);
            assert!(
                findings.iter().any(|f| f.code == "refused"),
                "{code}: {findings:?}"
            );
            assert!(
                !findings.iter().any(only_java),
                "{code}: should not claim Java PlantUML draws it: {findings:?}"
            );
        }
    }

    #[test]
    fn missing_end_and_unclosed_blocks() {
        let found = messages("@startuml\nalt x\nnote left\nA -> B\n", Language::PlantUml);
        assert_eq!(
            found[0],
            (
                0,
                Severity::Error,
                "@startuml without matching @enduml".into()
            )
        );
        assert!(found.contains(&(1, Severity::Warning, "Unclosed alt".into())));
        assert!(found.contains(&(2, Severity::Warning, "Unclosed note".into())));
    }

    #[test]
    fn a_block_of_omaspecs_own_syntax_says_so() {
        let code = "' a shop\n@startstorymap\nactivity Buy\n@endstorymap\n";
        let found = lint(code, Language::PlantUml);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(
            (found[0].code, found[0].line, found[0].severity),
            ("omaspec-only", 1, Severity::Info)
        );
        assert!(
            found[0]
                .message
                .starts_with("`@startstorymap` is Omaspec's own")
        );
        assert!(lint("@startuml\nA -> B\n@enduml\n", Language::PlantUml).is_empty());
    }

    #[test]
    fn a_name_like_a_group_opens_none() {
        // A state or participant may be called Critical or Loop; an arrow
        // or a description after it makes it no group.
        for code in [
            "@startuml\n[*] --> Critical\nCritical --> [*] : landed\nCritical : entry / land()\n@enduml",
            "@startuml\nLoop -> Bob : hi\nBob <- Group : back\nPar ..> Alt\n@enduml",
            // A signal-flow block and its ports (issue #1).
            "@startflow\nin h\nout height\nblock Alt \"Altimeter\" {\n  in h\n  out height\n}\nh -> Alt.h\nAlt.height -> height\nLoop.out -> height\n@endflow",
        ] {
            // PlantUML does read `Par ..> Alt` as a group, which only Java
            // draws, unclosed: lint says no more than that. The signal flow
            // is Omaspec's own, which it says too.
            let found: Vec<_> = but_java(code)
                .into_iter()
                .filter(|(_, _, message)| !message.contains("is Omaspec's own"))
                .collect();
            assert!(found.is_empty(), "{code:?}: {found:?}");
        }
    }

    #[test]
    fn closed_blocks_are_quiet() {
        let code = "@startuml\nalt x\n  A -> B\nelse y\n  loop\n  B -> A\n  end\nend\nnote over A\n x\nend note\n@enduml";
        assert!(lint(code, Language::PlantUml).is_empty());
    }

    #[test]
    fn names_hold_back_with_the_preprocessor() {
        // The messages come from a procedure; `C` is used after all.
        let code = "@startuml\n!procedure $call($a, $b)\n$a -> $b\n!endprocedure\nparticipant C\nparticipant S\n$call(\"C\", \"S\")\n@enduml";
        assert!(lint(code, Language::PlantUml).is_empty());
    }

    #[test]
    fn typo_duplicate_and_unused_participants() {
        let code = "@startuml\nparticipant Server\nparticipant Client\nparticipant Client\nparticipant Cache\nClient -> Sever : get\n@enduml";
        let found = messages(code, Language::PlantUml);
        assert!(found.contains(&(
            3,
            Severity::Warning,
            "Client is declared twice (first on the line above).".into()
        )));
        assert!(found.iter().any(|f| {
            f.0 == 5
                && f.2
                    .starts_with("Sever is not declared. Did you mean Server?")
        }));
        assert!(found.contains(&(
            4,
            Severity::Info,
            "Cache is declared but never sends or receives a message.".into()
        )));
    }

    #[test]
    fn aliases_count_as_names() {
        let code = "@startuml\nparticipant \"Web Server\" as WS\nWS -> WS : ping\n@enduml";
        assert!(lint(code, Language::PlantUml).is_empty());
    }

    #[test]
    fn swimlane_spelling() {
        let code =
            "@startuml\n|Build|\nstart\n:a;\n|Test|\n:b;\n|build|\n:c;\n|Build|\nstop\n@enduml";
        let found = messages(code, Language::PlantUml);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, 6);
        assert!(
            found[0]
                .2
                .starts_with("Lane \"build\" differs from \"Build\"")
        );
    }

    #[test]
    fn state_typo() {
        let code = "@startuml\n[*] --> Running\nRunning --> Paused\nPaused --> Running\nRunning --> Stoped\nPaused --> Stopped\nStopped --> [*]\n@enduml";
        let found = messages(code, Language::PlantUml);
        assert_eq!(
            found,
            [(
                4,
                Severity::Info,
                "State Stoped appears only here. Did you mean Stopped?".into()
            )]
        );
    }

    #[test]
    fn mermaid_head_and_blocks() {
        let found = messages("sequencDiagram\nA->>B: x", Language::Mermaid);
        assert_eq!(found[0].0, 0);
        // A head no kind answers to is an error, in render's words, since
        // render refuses it (REQ-089); `graph` alone is a flowchart.
        let found = messages("funnel-beta LR\n  stage A\n", Language::Mermaid);
        assert_eq!(
            found[0],
            (
                0,
                Severity::Error,
                crate::mermaid_head::unknown_said("funnel-beta LR")
            )
        );
        // What mmdr reads as a kind says nothing; a flowchart without its
        // head, which mmdr draws, is told and not refused; a line mmdr
        // reads as nothing is refused as render refuses it.
        for code in [
            "graph\n  A --> B\n",
            "block-beta\n  a b\n",
            "xychart-beta\n  bar [1, 2]\n",
            "\u{feff}flowchart LR\n  A --> B\n",
            "%% a note\n---\ntitle: x\n---\nflowchart LR\n  A --> B\n",
        ] {
            assert!(messages(code, Language::Mermaid).is_empty(), "{code}");
        }
        for code in [
            "A --> B\n",
            "subgraph back-end\n  A --> B\nend\n",
            "classDef hot fill:#f96,stroke-width:4px\nA --> B\n",
        ] {
            assert_eq!(
                messages(code, Language::Mermaid)[0].1,
                Severity::Warning,
                "{code}"
            );
        }
        for code in [
            "A[Start]\n",
            "A ~~~ B\n",
            "venn-beta;\n",
            "ablauf-übersicht LR\n",
        ] {
            assert_eq!(
                messages(code, Language::Mermaid)[0].1,
                Severity::Error,
                "{code}"
            );
        }
        // Another case, or no `-beta`, is drawn and told: GitHub does not
        // draw it.
        for (code, written) in [
            ("SequenceDiagram\n  A->>B: hi\n", "`sequenceDiagram`"),
            ("XYChart-beta\n  bar [1, 2]\n", "`xychart-beta`"),
        ] {
            let found = messages(code, Language::Mermaid);
            assert_eq!(found[0].1, Severity::Info, "{found:?}");
            assert!(found[0].2.contains(written), "{found:?}");
        }
    }

    /// Two git graphs in one text, which Mermaid refuses, are an error on
    /// the second's line, as render refuses them; mmdr drew one picture of
    /// them without a word (REQ-099).
    #[test]
    fn a_second_git_graph_is_refused() {
        let found = messages(
            "gitGraph\n  commit\n\ngitGraph LR:\n  commit\n",
            Language::Mermaid,
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].0, found[0].1), (3, Severity::Error));
        assert!(found[0].2.starts_with("a second `gitGraph`"), "{found:?}");
        // Behind an init over several lines, a fence, a byte order mark, or
        // before what the drawer leaves to mmdr: the same.
        for (code, line) in [
            (
                "%%{init: {\n  \"theme\": \"dark\"\n}}%%\ngitGraph\n  commit\ngitGraph\n  commit\n",
                5,
            ),
            (
                "```mermaid\ngitGraph\n  commit\ngitGraph\n  commit\n```\n",
                3,
            ),
            ("\u{feff}gitGraph\n  commit\ngitGraph\n  commit\n", 2),
            ("gitGraph\n  checkout nowhere\ngitGraph\n  commit\n", 2),
        ] {
            let found = messages(code, Language::Mermaid);
            assert!(
                found.iter().any(|f| f.0 == line && f.1 == Severity::Error),
                "{code}: {found:?}"
            );
        }
        assert!(messages("gitGraph\n  commit\n  branch dev\n", Language::Mermaid).is_empty());
    }

    /// REQ-235 (mermaid-js/mermaid#9464): `click A call cb` without
    /// parentheses is reported as a `refused` error on the `click` line.
    #[test]
    fn click_call_without_parentheses_is_refused() {
        let code = "flowchart TD\n  A --> B\n  click A call cb\n  B --> C\n";
        let findings = lint(code, Language::Mermaid);
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0].code, "refused");
        assert_eq!(findings[0].line, 2);
        assert_eq!(findings[0].severity, Severity::Error);
        assert!(
            findings[0].message.contains("`click A call cb()`"),
            "{}",
            findings[0].message
        );

        // Behind a fence or frontmatter, line numbers still point to `click`.
        for (source, line) in [
            (
                "```mermaid\nflowchart TD\n  A --> B\n  click A call cb\n```\n",
                3,
            ),
            (
                "---\ntitle: T\n---\nflowchart LR\n  A --> B\n  click A call cb\n",
                5,
            ),
        ] {
            let found = lint(source, Language::Mermaid);
            assert!(
                found.iter().any(|f| f.code == "refused"
                    && f.line == line
                    && f.severity == Severity::Error),
                "{source}: {found:?}"
            );
        }

        // Valid `click` statements produce no findings.
        for valid in [
            "flowchart TD\n  A --> B\n  click A call cb()\n",
            "flowchart TD\n  A --> B\n  click A call cb(\"x\") \"Tip\"\n",
            "flowchart TD\n  A --> B\n  click A callback\n",
            "flowchart TD\n  A --> B\n  click A href \"https://example.org\"\n",
        ] {
            assert!(lint(valid, Language::Mermaid).is_empty(), "{valid}");
        }
    }

    #[test]
    fn mermaid_sequence_typo() {
        let code = "sequenceDiagram\nparticipant Alice\nparticipant Bob\nAlice->>Bobb: hi\nBob-->>Alice: ok";
        let found = messages(code, Language::Mermaid);
        assert_eq!(found.len(), 1);
        assert!(
            found[0]
                .2
                .starts_with("Bobb is not declared. Did you mean Bob?")
        );
    }

    #[test]
    fn near_finds_what_a_full_scan_finds() {
        // The old search: every candidate, the full edit distance.
        fn scan<'a>(name: &str, candidates: &[&'a str]) -> Option<&'a str> {
            let low: Vec<char> = name.to_lowercase().chars().collect();
            if low.len() < 3 {
                return None;
            }
            let max = if low.len() > 5 { 2 } else { 1 };
            candidates.iter().copied().find(|&c| {
                let cl: Vec<char> = c.to_lowercase().chars().collect();
                c != name && (cl == low || (cl.len() >= 3 && distance(&low, &cl, max) <= max))
            })
        }
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut word = || {
            let mut w = String::new();
            for _ in 0..3 + seed % 6 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                w.push(['a', 'b', 'c', 'A', 'é', '1'][(seed % 6) as usize]);
            }
            w
        };
        let candidates: Vec<String> = (0..300).map(|_| word()).collect();
        let candidates: Vec<&str> = candidates.iter().map(String::as_str).collect();
        let near = Near::new(&candidates);
        for _ in 0..3000 {
            let name = word();
            assert_eq!(near.of(&name), scan(&name, &candidates), "{name}");
        }
    }

    #[test]
    fn edit_distance() {
        let d = |a: &str, b: &str| {
            distance(
                &a.chars().collect::<Vec<_>>(),
                &b.chars().collect::<Vec<_>>(),
                2,
            )
        };
        assert_eq!(d("kitten", "sitten"), 1);
        assert_eq!(d("abc", "abcdef"), 3);
        assert_eq!(d("auht", "auth"), 1);
        assert_eq!(d("ab", "ba"), 1);
    }

    #[test]
    fn keyword_named_mermaid_elements_are_not_unclosed_blocks() {
        for code in [
            "flowchart TD\n  box[Shipping] --> A\n",
            "stateDiagram-v2\n  [*] --> Critical\n  Critical --> Landed\n",
            "sequenceDiagram\n  participant Loop\n  participant Bob\n  Loop->>Bob: ping\n",
        ] {
            let unclosed: Vec<_> = lint(code, Language::Mermaid)
                .into_iter()
                .filter(|f| f.code == "unclosed-block")
                .collect();
            assert!(unclosed.is_empty(), "{code}: {unclosed:?}");
        }
        // Fenced sequence diagrams use the engine's line-accurate mentions,
        // and Mermaid state diagrams warn on namesakes and class typos.
        let fenced = "```mermaid\nsequenceDiagram\n  participant Alice\n  participant Bob\n  Alice->>Bobb: hi\n```\n";
        let found = lint(fenced, Language::Mermaid);
        assert!(
            found
                .iter()
                .any(|f| f.line == 4 && f.message.contains("Bob")),
            "{found:?}"
        );
        let state =
            "stateDiagram-v2\n  state P {\n    [*] --> X\n  }\n  state Q {\n    [*] --> X\n  }\n";
        assert!(
            lint(state, Language::Mermaid)
                .iter()
                .any(|f| f.code == "namesake-state")
        );
    }

    #[test]
    fn xychart_out_of_range_reports_data_line() {
        let ok = "xychart-beta\n    y-axis 0 --> 100\n    line [0, 32, 100]\n";
        assert!(
            lint(ok, Language::Mermaid)
                .iter()
                .all(|f| f.code != "out-of-range")
        );

        let outlier = "xychart-beta\n    title \"Metrics\"\n    x-axis [a, b, c]\n    y-axis \"ms\" 0 --> 100\n    bar [10, 20, 30]\n    line [20, 320, 45]\n";
        let found: Vec<_> = lint(outlier, Language::Mermaid)
            .into_iter()
            .filter(|f| f.code == "out-of-range")
            .collect();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].line, 5);
        assert_eq!(found[0].severity, Severity::Warning);
        assert!(found[0].message.contains("320"), "{}", found[0].message);

        // Inside a markdown fence, the reported line includes the fence offset.
        let fenced = format!("```mermaid\n{outlier}```\n");
        let fenced_found: Vec<_> = lint(&fenced, Language::Mermaid)
            .into_iter()
            .filter(|f| f.code == "out-of-range")
            .collect();
        assert_eq!(fenced_found.len(), 1, "{fenced_found:?}");
        assert_eq!(fenced_found[0].line, 6);
    }

    #[test]
    fn gantt_unknown_until_and_after_ids_emit_warning() {
        let src = "gantt\n  dateFormat HH:mm\n  Prep :prep, 08:00, until shipp\n  Ship :ship, 10:00, 1h\n";
        let found: Vec<_> = lint(src, Language::Mermaid)
            .into_iter()
            .filter(|f| f.code == "unknown-task")
            .collect();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].line, 2);
        assert_eq!(found[0].severity, Severity::Warning);
        assert!(found[0].message.contains("shipp") && found[0].message.contains("ship"));
        assert!(found[0].fix.is_some());
    }

    #[test]
    fn node_named_note_does_not_emit_unclosed_note() {
        let mermaid_flow = "flowchart LR\n  Note[Take note] --> A[Done]\n  Note --> B\n";
        assert!(
            lint(mermaid_flow, Language::Mermaid)
                .iter()
                .all(|f| f.code != "unclosed-block"),
            "{:?}",
            lint(mermaid_flow, Language::Mermaid)
        );

        let mermaid_state = "stateDiagram-v2\n  [*] --> Note\n  Note --> Done\n  Note\n";
        assert!(
            lint(mermaid_state, Language::Mermaid)
                .iter()
                .all(|f| f.code != "unclosed-block"),
            "{:?}",
            lint(mermaid_state, Language::Mermaid)
        );

        let puml_comp = "@startuml\ncomponent Note\nNote --> Done\nNote -right-> Other\nNote \"1\" --> \"*\" Target\n@enduml\n";
        assert!(
            lint(puml_comp, Language::PlantUml)
                .iter()
                .all(|f| f.code != "unclosed-block"),
            "{:?}",
            lint(puml_comp, Language::PlantUml)
        );

        let puml_state = "@startuml\n[*] --> Note\nNote --> Done\nNote\n@enduml\n";
        assert!(
            lint(puml_state, Language::PlantUml)
                .iter()
                .all(|f| f.code != "unclosed-block"),
            "{:?}",
            lint(puml_state, Language::PlantUml)
        );

        // Real unclosed notes are still caught in both languages.
        let unclosed_mmd = "stateDiagram-v2\n  [*] --> Idle\n  note right of Idle\n    waiting\n";
        assert!(
            lint(unclosed_mmd, Language::Mermaid)
                .iter()
                .any(|f| f.code == "unclosed-block" && f.message == "Unclosed note")
        );
        let unclosed_puml = "@startuml\nAlice -> Bob\nnote right of Alice\n  hi\n@enduml\n";
        assert!(
            lint(unclosed_puml, Language::PlantUml)
                .iter()
                .any(|f| f.code == "unclosed-block" && f.message == "Unclosed note")
        );
    }

    #[test]
    fn ishikawa_lint_passes_valid_and_flags_errors() {
        let valid = "ishikawa-beta\nSlow API\n  Code\n    Subgraph layout bug\n    Loop overhead\n";
        assert!(
            lint(valid, Language::Mermaid).is_empty(),
            "{:?}",
            lint(valid, Language::Mermaid)
        );
        let fenced_valid = format!("```mermaid\n{valid}```\n");
        assert!(
            lint(&fenced_valid, Language::Mermaid).is_empty(),
            "{:?}",
            lint(&fenced_valid, Language::Mermaid)
        );
        let invalid = "ishikawa\nFirst\n  Cat\nSecond\n";
        let findings = lint(invalid, Language::Mermaid);
        assert!(
            findings.iter().any(|f| f.code == "refused" && f.line == 3),
            "{findings:?}"
        );
    }
}
