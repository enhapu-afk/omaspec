//! What a diagram means, whether it is written in PlantUML or in Mermaid:
//! one behavior model for both, and the checks a specification writer
//! wants on it (see `docs/adr/0007-behavior-specifications.md`).
//!
//! So far the model holds state machines. PlantUML state diagrams come
//! from the native engine's parse, Mermaid ones from the reading the
//! Mermaid drawer draws from; a diagram either reader does not fully
//! understand is not checked, so a finding is never a guess, and the
//! check says so rather than nothing.
//!
//! No I/O and no GUI, like `omaspec-core` and `omaspec-uml`.

mod across;
pub mod assist;
mod behavior;
mod check;
mod convert;
mod coverage;
mod diff;
pub mod dsm;
mod inspected;
mod label;
mod lockstep;
mod matrix;
mod mermaid;
mod plantuml;
pub mod play;
mod pretty;
mod refs;
mod rename;
mod run;
mod specs;
mod task;
mod trace;

use omaspec_core::lint::{self, Finding, Fix, Severity};
use omaspec_core::{Kind as DiagramKind, Language, classify};
use omaspec_uml::map::{Map, Shape, Spot};

/// The JSON Schema of a trace's line, version 1 (docs/trace.md): what
/// `omaspec trace --schema` prints, for an agent that writes traces.
pub const TRACE_SCHEMA: &str = include_str!("trace.schema.json");

pub use across::Spec;
pub use behavior::behavior;
pub use convert::{Converted, Notice, Refused, convert};
pub use coverage::{Coverage, coverage, share as coverage_share};
pub use diff::{Change, ChangeKind, DiagramChanges, diff, diff_project};
pub use dsm::{Dsm, DsmCell, DsmEdge, DsmFeedback, DsmGraph, DsmGroup, DsmNode, DsmOrder};
pub use inspected::inspected;
pub use label::Trigger;
pub use lockstep::{Lockstep, Playing, lockstep};
pub use matrix::{Cell, CellKind, Matrix, matrix};
pub use pretty::pretty;
pub use refs::{File, FileKind, Ref, RefKind, gone_links, refs};
pub use rename::{Edit, Named, Plan, Thing, named_at, rename};
pub use run::{Run, Taken};
pub use specs::Specs;
pub use trace::{Followed, TraceStep};

/// A state machine: its states, where each one sits, and its transitions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Machine {
    pub states: Vec<State>,
    pub transitions: Vec<Transition>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// The name transitions use; empty for a start or an end.
    pub name: String,
    /// What its box shows where that is not its name: the long name of
    /// `state "Fix attempt" as FixAttempt`, on one line.
    pub label: Option<String>,
    pub kind: Kind,
    /// The composite state it sits in; `None` at the top.
    pub parent: Option<usize>,
    /// Which concurrent region of the parent holds it; 0 without regions.
    pub region: usize,
    /// Zero-based line where it first appears.
    pub line: usize,
    /// A person decides here, not the system or its agents: `<<decide>>`
    /// in PlantUML, the class `decide` in Mermaid (`class Review decide`).
    /// A trace followed live says who waits there (docs/adr/0036).
    pub decide: bool,
}

impl State {
    /// The name as its box shows it: its long name, else its name.
    pub fn shown(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.name)
    }
}

/// A state's long name where it differs from `name`, on one line: PlantUML's
/// `\n` and Mermaid's `<br>` / `<hr>` as spaces, runs of spaces as one.
fn long_name(label: &str, name: &str) -> Option<String> {
    let flat = behavior::plain(label);
    (!flat.is_empty() && flat != name).then_some(flat)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    State,
    /// `[*]` as a source: where its container starts.
    Start,
    /// `[*]` as a target: where its container ends.
    End,
    Choice,
    Fork,
    Join,
    /// `[H]`: back to the state last left inside the state around it.
    History,
    /// `[H*]`: back to everything last left inside the state around it.
    DeepHistory,
    /// Where a transition enters the state around it (`<<entryPoint>>`):
    /// it goes on at once along the point's way inside, as a choice with
    /// one way does.
    Entry,
    /// Where a transition leaves the state around it (`<<exitPoint>>`): it
    /// goes on at once along the point's way out.
    Exit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transition {
    pub from: usize,
    pub to: usize,
    pub trigger: Trigger,
    /// Zero-based line.
    pub line: usize,
}

impl Machine {
    /// The state machine `code` describes, if it is a state diagram the
    /// readers fully understand.
    pub fn read(code: &str, lang: Language) -> Option<Machine> {
        Self::read_placed(code, lang).map(|(machine, _)| machine)
    }

    /// [`Machine::read`], and the hidden arrows that only place two of its
    /// states, by index (PlantUML's `-[hidden]->`; Mermaid has none).
    pub(crate) fn read_placed(
        code: &str,
        lang: Language,
    ) -> Option<(Machine, Vec<(usize, usize)>)> {
        if classify(code, lang).kind != DiagramKind::State {
            return None;
        }
        match lang {
            Language::PlantUml => plantuml::read_placed(code),
            Language::Mermaid => mermaid::read(code).map(|machine| (machine, Vec::new())),
        }
    }

    /// The states that hold `state`, innermost first.
    pub fn ancestors(&self, state: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.states[state].parent, |&p| self.states[p].parent)
    }

    /// The state the machine begins in where no start stands at the top
    /// (REQ-076): the one state there (an end aside), or else the one state
    /// there with a start of its own that no transition enters from
    /// outside it, where the picture shows its only start, as PlantUML
    /// draws it. None with a start at the top, or where no one state is
    /// that: a state another one leads into is entered later, and the
    /// machine's beginning is not said.
    pub fn begins_in(&self) -> Option<usize> {
        let top: Vec<usize> = (0..self.states.len())
            .filter(|&s| self.states[s].parent.is_none() && self.states[s].kind != Kind::End)
            .collect();
        if let [only] = top[..] {
            return (self.states[only].kind == Kind::State).then_some(only);
        }
        if top.iter().any(|&s| self.states[s].kind == Kind::Start) {
            return None;
        }
        self.the_one_with_a_start(top)
    }

    /// The state `region` of `state` begins in where it has no start of
    /// its own (REQ-076): the one state in it with a start of its own that
    /// no transition enters from outside it, as [`Self::begins_in`] has it
    /// at the top. None with a start in the region, or where no one state
    /// is that.
    pub fn region_begins_in(&self, state: usize, region: usize) -> Option<usize> {
        let members: Vec<usize> = (0..self.states.len())
            .filter(|&s| self.states[s].parent == Some(state) && self.states[s].region == region)
            .collect();
        if members.iter().any(|&s| self.states[s].kind == Kind::Start) {
            return None;
        }
        self.the_one_with_a_start(members)
    }

    /// The one of `states` that holds a start of its own and that no
    /// transition enters from outside it; none where two are that.
    fn the_one_with_a_start(&self, states: Vec<usize>) -> Option<usize> {
        let within = |state: usize, s: usize| state == s || self.ancestors(state).any(|a| a == s);
        let mut starting = states.into_iter().filter(|&s| {
            self.states[s].kind == Kind::State
                && self
                    .states
                    .iter()
                    .any(|inner| inner.parent == Some(s) && inner.kind == Kind::Start)
                && !self
                    .transitions
                    .iter()
                    .any(|t| within(t.to, s) && !within(t.from, s))
        });
        let state = starting.next()?;
        starting.next().is_none().then_some(state)
    }

    /// Whether other states sit inside `state`.
    pub fn is_composite(&self, state: usize) -> bool {
        self.states.iter().any(|s| s.parent == Some(state))
    }
}

/// Where the states and transitions of a machine are drawn, as far as the
/// picture's map tells.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Placed {
    /// By state index: its box, or its mark.
    pub states: Vec<Option<Spot>>,
    /// By transition index: from the source to the tip of the head.
    pub routes: Vec<Option<Vec<(f32, f32)>>>,
    /// By transition index: where its words are, its event, guard and
    /// action; none where the picture's map does not say.
    pub words: Vec<Vec<omaspec_uml::graph::Rect>>,
}

impl Machine {
    /// Finds each state and transition on `map`: a state by its name, the
    /// state it sits in, its line and its shape, a transition by its line.
    /// A start or an end may be drawn as a bar, as the Mermaid drawer draws
    /// one with several transitions.
    pub fn place(&self, map: &Map) -> Placed {
        let fits = |shape: Shape, kind: Kind| match kind {
            Kind::State => shape == Shape::State,
            Kind::Start => matches!(shape, Shape::Start | Shape::Bar),
            Kind::End => matches!(shape, Shape::End | Shape::Bar),
            Kind::Choice => shape == Shape::Choice,
            Kind::Fork | Kind::Join => shape == Shape::Bar,
            Kind::History | Kind::DeepHistory => shape == Shape::History,
            Kind::Entry | Kind::Exit => shape == Shape::Point,
        };
        let mut taken = vec![false; map.states.len()];
        let states = self
            .states
            .iter()
            .map(|s| {
                let parent = s.parent.map(|p| self.states[p].name.as_str());
                let at = (0..map.states.len()).find(|&c| {
                    let spot = &map.states[c];
                    !taken[c]
                        && spot.line == s.line
                        && spot.name == s.name
                        && spot.parent.as_deref() == parent
                        && fits(spot.shape, s.kind)
                })?;
                taken[at] = true;
                Some(map.states[at].clone())
            })
            .collect();
        let mut used = vec![false; map.transitions.len()];
        let routes: Vec<Option<Vec<(f32, f32)>>> = self
            .transitions
            .iter()
            .map(|t| {
                let at = (0..map.transitions.len())
                    .find(|&r| !used[r] && map.transitions[r].line == t.line)?;
                used[at] = true;
                Some(map.transitions[at].points.clone())
            })
            .collect();
        // A transition's words are those of the line drawn along its route.
        let words = routes
            .iter()
            .map(|route| {
                route
                    .as_ref()
                    .and_then(|points| map.wires.iter().find(|wire| &wire.points == points))
                    .map(|wire| wire.labels.clone())
                    .unwrap_or_default()
            })
            .collect();
        Placed {
            states,
            routes,
            words,
        }
    }
}

/// The findings of a specification check on `code`, in line order; for a
/// state diagram the readers do not take, why it goes unchecked.
pub fn check(code: &str, lang: Language) -> Vec<Finding> {
    checked(code, lang).0
}

/// [`check`], and whether the machine was read: where it was not, the
/// findings say why.
fn checked(code: &str, lang: Language) -> (Vec<Finding>, bool) {
    match Machine::read_placed(code, lang) {
        Some((m, hidden)) => {
            let mut found = check::placed(&m, &hidden);
            let lines: Vec<&str> = code.split('\n').collect();
            // A transition written twice in the same words goes the second
            // time, where it is all its line says.
            let text = |line: usize| lines.get(line).map(|l| l.trim());
            for f in found.iter_mut().filter(|f| f.code == "transition-twice") {
                let mut on_line = m.transitions.iter().filter(|t| t.line == f.line);
                let (Some(t), None) = (on_line.next(), on_line.next()) else {
                    continue;
                };
                if m.transitions.iter().any(|o| {
                    o.line < t.line
                        && o.from == t.from
                        && o.to == t.to
                        && text(o.line) == text(t.line)
                }) {
                    f.fix = Some(Fix::remove("Take out the second", f.line));
                }
            }
            // A line a fix puts in stands as deep as the line before it.
            for fix in found.iter_mut().filter_map(|f| f.fix.as_mut()) {
                let Some(before) = fix.line.checked_sub(1).and_then(|at| lines.get(at)) else {
                    continue;
                };
                let lead = &before[..before.len() - before.trim_start().len()];
                if fix.remove == 0 {
                    for line in &mut fix.insert {
                        line.insert_str(0, lead);
                    }
                }
            }
            (found, true)
        }
        None => (unread(code, lang), false),
    }
}

/// Why the state diagram `code` is not checked: a mistake PlantUML refuses
/// too is an error on its line; what Omaspec does not read yet is told
/// once, so that no state machine passes unchecked in silence.
fn unread(code: &str, lang: Language) -> Vec<Finding> {
    if classify(code, lang).kind != DiagramKind::State {
        return Vec::new();
    }
    let skipped = |why: Option<&str>| match why {
        Some(why) => format!(
            "Omaspec does not read this state machine fully ({why}), so its checks skip it."
        ),
        None => "Omaspec does not read this state machine fully, so its checks skip it.".to_owned(),
    };
    let (code, line, severity, message) = match (lang, omaspec_uml::parse(code)) {
        // The code the lint gives a diagram PlantUML refuses.
        (Language::PlantUml, Err(declined)) if declined.refused => (
            "refused",
            declined.line,
            Severity::Error,
            format!("{}.", diff::capital(&declined.reason)),
        ),
        (Language::PlantUml, Err(declined)) => (
            "not-read",
            declined.line,
            Severity::Info,
            skipped(Some(&declined.reason)),
        ),
        _ => ("not-read", None, Severity::Info, skipped(None)),
    };
    let finding = Finding::new(code, line.unwrap_or(0), severity, message);
    vec![finding]
}

/// Every finding for `code`: the lint's and the specification check's, in
/// line order.
pub fn findings(code: &str, lang: Language) -> Vec<Finding> {
    findings_with(code, lang, &Specs::default())
}

/// The findings of a recorded trace (JSON Lines) against the state
/// machines of its project, in line order.
pub fn check_trace(trace: &str, specs: &Specs) -> Vec<Finding> {
    trace::check(trace, specs)
}

pub use trace::{Checking as TraceChecking, Followers as TraceFollowers};

/// The objects of a recorded trace that go by `spec`'s machine, in the
/// order they first appear.
pub fn trace_objects(trace: &str, spec: &Spec) -> Vec<String> {
    trace::objects(trace, spec)
}

/// The lines of `object` in a recorded trace, followed through `spec`'s
/// machine line by line, for a viewer to play.
pub fn follow_trace(trace: &str, spec: &Spec, object: &str) -> Followed {
    trace::follow(trace, spec, object)
}

/// Every object of a recorded trace that goes by `spec`'s machine, each
/// followed through it as [`follow_trace`] follows one, the trace read
/// once.
pub fn follow_traces(trace: &str, spec: &Spec) -> Vec<(String, Followed)> {
    trace::follow_all(trace, spec)
}

/// Of the checks' findings, those the lint's (`lint`) do not say already.
/// Why a machine is not read (where it is not, `read`) they say where the
/// lint does not: not what it says already, nor on a line it names at a
/// warning or more, as the lint holds its own word back there. Where it
/// holds back for the preprocessor, they say it.
fn unsaid(lint: &[Finding], checked: Vec<Finding>, read: bool) -> Vec<Finding> {
    let said = |f: &Finding| {
        (
            f.line,
            f.severity,
            f.message.trim_end_matches('.').to_lowercase(),
        )
    };
    let lint_said: Vec<_> = lint.iter().map(said).collect();
    let named: Vec<usize> = lint
        .iter()
        .filter(|f| f.severity >= Severity::Warning)
        .map(|f| f.line)
        .collect();
    let undeclared_lines: std::collections::HashSet<usize> = lint
        .iter()
        .filter(|f| f.code == "undeclared-node")
        .map(|f| f.line)
        .collect();
    let undeclared_names: std::collections::HashSet<&str> = lint
        .iter()
        .filter(|f| f.code == "undeclared-node")
        .filter_map(|f| f.message.strip_prefix('`')?.split('`').next())
        .collect();
    checked
        .into_iter()
        .filter(|f| {
            if lint_said.contains(&said(f)) || (!read && named.contains(&f.line)) {
                return false;
            }
            if matches!(f.code, "dead-end" | "unreachable-state") {
                if undeclared_lines.contains(&f.line) {
                    return false;
                }
                if let Some(state) = f
                    .message
                    .strip_prefix("Nothing leaves ")
                    .and_then(|rest| rest.split(['.', ' ']).next())
                    .or_else(|| f.message.split_whitespace().next())
                    && undeclared_names.contains(state)
                {
                    return false;
                }
            }
            true
        })
        .collect()
}

/// Every finding for `code`, also against the state machines of the
/// project it belongs to (`specs`), in line order.
pub fn findings_with(code: &str, lang: Language, specs: &Specs) -> Vec<Finding> {
    findings_with_options(code, lang, specs, lint::Options::default())
}

/// Every finding for `code`, with `options` and against `specs`, in line
/// order.
pub fn findings_with_options(
    code: &str,
    lang: Language,
    specs: &Specs,
    options: lint::Options,
) -> Vec<Finding> {
    let mut all = lint::lint_with(code, lang, options);
    let (checked, read) = checked(code, lang);
    let unsaid = unsaid(&all, checked, read);
    all.extend(unsaid);
    all.extend(across::check(code, lang, specs));
    all.sort_by_key(|f| f.line);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A refusal is said once, by the lint where it looks, else by the
    /// checks: where a preprocessor line holds the lint back, they say it.
    #[test]
    fn a_refusal_is_said_once_with_the_preprocessor_or_without() {
        let refused = "state \"Engine cut off\" as Cutoff\n[*] --> Flight\nstate Flight {\n  [*] --> Ascent\n  ||\n  [*] --> Idle\n  Idle --> Cutoff\n}";
        for head in ["", "!$x = 1\n"] {
            let code = format!("@startuml\n{head}{refused}\n@enduml\n");
            let errors: Vec<Finding> = findings(&code, Language::PlantUml)
                .into_iter()
                .filter(|f| f.severity == Severity::Error)
                .collect();
            assert_eq!(errors.len(), 1, "{head:?}: {errors:?}");
            assert!(errors[0].message.contains("Cutoff"), "{errors:?}");
        }
        // On a line the lint names at a warning already, as the lint holds
        // its own word back there, nor do the checks add one; on another
        // line they do, and what a read machine's checks find stays.
        let warned = Finding::new("faint-color", 3, Severity::Warning, "a faint color");
        let refusal = |line| Finding::new("refused", line, Severity::Error, "A refusal.");
        assert!(unsaid(std::slice::from_ref(&warned), vec![refusal(3)], false).is_empty());
        assert_eq!(
            unsaid(std::slice::from_ref(&warned), vec![refusal(4)], false).len(),
            1
        );
        assert_eq!(unsaid(&[warned], vec![refusal(3)], true).len(), 1);
    }
}
