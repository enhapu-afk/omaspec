//! How much of a state machine recorded traces take: each transition and
//! each state, how often (`omaspec coverage`).
//!
//! The traces are followed as `omaspec trace` follows them, object by
//! object, through the machine their objects go by, each trace read once.
//! A way without an event (a choice's branch, a guard's way) counts once
//! a later line leaves it possible, or the trace ends there. Where a
//! trace leaves open which way the object went (an event several states
//! it may be in take, a choice it did not log), every way it could have
//! gone counts, as the player lights them all: the coverage errs towards
//! more, as the check errs towards a machine that can do more. A line
//! that gives only a state counts that state, and the states around it.

use crate::{Kind, Spec};

/// The coverage of one machine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Coverage {
    /// How often each transition was taken, by its place in the machine.
    pub transitions: Vec<u32>,
    /// How often each state was entered, or begun in, by its place.
    pub states: Vec<u32>,
    /// The objects of the traces that go by the machine, in the order
    /// they first appear.
    pub objects: Vec<String>,
    /// Lines the machine cannot take as written: where the check finds a
    /// deviation (an error, not what it only notes).
    pub deviations: usize,
    /// By state: how often a trace left the machine there, the object in
    /// that state when its line deviated.
    pub left: Vec<u32>,
}

impl Coverage {
    /// The transitions taken at least once, and all of them.
    pub fn transitions_covered(&self) -> (usize, usize) {
        let taken = self.transitions.iter().filter(|&&n| n > 0).count();
        (taken, self.transitions.len())
    }

    /// What to draw over `spec`'s machine: each transition taken bold in
    /// green with how often, each never taken dashed in red, the states
    /// the same, the share of transitions under the picture.
    pub fn marks(&self, spec: &Spec) -> omaspec_uml::state::Marks {
        use std::collections::HashMap;

        use omaspec_uml::state::{Mark, Marks};
        let mark = |hits: u32| {
            if hits > 0 {
                Mark::Taken(hits)
            } else {
                Mark::Missed
            }
        };
        let mut transitions: HashMap<usize, Mark> = HashMap::new();
        for (t, &hits) in spec.machine.transitions.iter().zip(&self.transitions) {
            let new = mark(hits);
            // Several transitions written on one line share it: taken
            // when one of them is.
            transitions
                .entry(t.line)
                .and_modify(|had| {
                    if let (Mark::Taken(a), Mark::Taken(b)) = (*had, new) {
                        *had = Mark::Taken(a + b);
                    } else if matches!(new, Mark::Taken(_)) {
                        *had = new;
                    }
                })
                .or_insert(new);
        }
        let mut states: HashMap<String, Mark> = HashMap::new();
        for (s, &hits) in spec.machine.states.iter().zip(&self.states) {
            if s.kind != Kind::State {
                continue;
            }
            let new = mark(hits);
            states
                .entry(s.name.clone())
                .and_modify(|had| {
                    if let (Mark::Taken(a), Mark::Taken(b)) = (*had, new) {
                        *had = Mark::Taken(a + b);
                    } else if matches!(new, Mark::Taken(_)) {
                        *had = new;
                    }
                })
                .or_insert(new);
        }
        let (covered, total) = self.transitions_covered();
        Marks {
            transitions,
            states,
            ghosts: Vec::new(),
            caption: Some(format!(
                "{covered} of {total} transitions taken ({:.0} %)",
                share(covered, total)
            )),
            river: false,
            left: Vec::new(),
        }
    }

    /// [`Self::marks`] as a trace river: each way as wide as it was
    /// taken, and where traces left the machine, at the state they left
    /// from, said in red.
    pub fn river(&self, spec: &Spec) -> omaspec_uml::state::Marks {
        let mut marks = self.marks(spec);
        marks.river = true;
        let m = &spec.machine;
        for (s, &times) in self.left.iter().enumerate() {
            if times > 0 && m.states[s].kind == Kind::State {
                if let Some((_, total)) =
                    marks.left.iter_mut().find(|(n, _)| *n == m.states[s].name)
                {
                    *total += times;
                } else {
                    marks.left.push((m.states[s].name.clone(), times));
                }
            }
        }
        marks
    }

    /// The same for the states that have a name (not a start, an end, a
    /// choice or a fork), by `spec`'s machine.
    pub fn states_covered(&self, spec: &Spec) -> (usize, usize) {
        let named: Vec<usize> = (0..spec.machine.states.len())
            .filter(|&s| spec.machine.states[s].kind == Kind::State)
            .collect();
        let taken = named.iter().filter(|&&s| self.states[s] > 0).count();
        (taken, named.len())
    }
}

/// `part` of `whole` in percent; all of nothing is all.
pub fn share(part: usize, whole: usize) -> f32 {
    if whole == 0 {
        100.0
    } else {
        part as f32 * 100.0 / whole as f32
    }
}

/// How much of `spec`'s machine the `traces` take.
pub fn coverage(spec: &Spec, traces: &[&str]) -> Coverage {
    let mut out = Coverage {
        transitions: vec![0; spec.machine.transitions.len()],
        states: vec![0; spec.machine.states.len()],
        left: vec![0; spec.machine.states.len()],
        ..Coverage::default()
    };
    for trace in traces {
        crate::trace::cover(trace, spec, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use omaspec_core::Language;

    use super::*;

    const DOOR: &str = "@startuml\ntitle Door\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\nClosed --> Locked : lock\nLocked --> Closed : unlock\n@enduml\n";

    #[test]
    fn each_transition_and_state_counts_how_often_the_traces_take_it() {
        let spec = Spec::read(DOOR, Language::PlantUml, "door.puml").unwrap();
        let night = "{\"object\":\"Door\",\"event\":\"open\"}\n{\"object\":\"Door\",\"event\":\"close\"}\n{\"object\":\"Gate\",\"machine\":\"Door\",\"event\":\"open\"}\n{\"object\":\"Window\",\"event\":\"open\"}\n";
        let day = "{\"object\":\"Door\",\"event\":\"open\"}\n{\"object\":\"Door\",\"event\":\"unlock\"}\n";
        let cov = coverage(&spec, &[night, day]);
        let by_line = |line: usize| {
            let t = spec
                .machine
                .transitions
                .iter()
                .position(|t| t.line == line)
                .unwrap();
            cov.transitions[t]
        };
        // Three objects start: Door twice (one in each trace) and Gate.
        assert_eq!(
            (by_line(2), by_line(3), by_line(4), by_line(5), by_line(6)),
            (3, 3, 1, 0, 0)
        );
        assert_eq!(cov.objects, ["Door", "Gate"]);
        assert_eq!(cov.deviations, 1, "unlock where the door is open");
        let open = spec
            .machine
            .states
            .iter()
            .position(|s| s.name == "Open")
            .unwrap();
        assert_eq!(cov.left[open], 1, "it left the machine at Open");
        // As a river: the ways as wide as taken, and where it left.
        let river = cov.river(&spec);
        assert!(river.river);
        assert_eq!(river.left, [("Open".to_owned(), 1)]);
        // Lost since, it leaves nowhere again, least of all where it
        // began; one that deviates on its first line left where it began.
        let lost = format!("{day}{{\"object\":\"Door\",\"state\":\"Nowhere\"}}\n");
        let first = "{\"object\":\"Door\",\"event\":\"close\"}\n";
        let again = coverage(&spec, &[&lost, first]);
        assert_eq!(again.deviations, 3);
        let closed = spec
            .machine
            .states
            .iter()
            .position(|s| s.name == "Closed")
            .unwrap();
        assert_eq!((again.left[open], again.left[closed]), (1, 1));
        assert_eq!(cov.transitions_covered(), (3, 5));
        assert_eq!(cov.states_covered(&spec), (2, 3));
        let state = |name: &str| {
            cov.states[spec
                .machine
                .states
                .iter()
                .position(|s| s.name == name)
                .unwrap()]
        };
        assert_eq!((state("Closed"), state("Open"), state("Locked")), (4, 3, 0));
    }

    const CHECKED: &str = "@startuml\ntitle Door\n[*] --> Closed\nstate check <<choice>>\nClosed --> check : inspect\ncheck --> Broken : [bad]\ncheck --> Closed : [good]\nBroken --> Closed : repair\n@enduml\n";

    fn hits(spec: &Spec, cov: &Coverage, line: usize) -> u32 {
        let t = spec
            .machine
            .transitions
            .iter()
            .position(|t| t.line == line)
            .unwrap();
        cov.transitions[t]
    }

    #[test]
    fn a_way_without_an_event_counts_once_a_later_line_confirms_it() {
        let spec = Spec::read(CHECKED, Language::PlantUml, "door.puml").unwrap();
        // Repaired: it must have gone the bad way.
        let bad = "{\"object\":\"Door\",\"event\":\"inspect\"}\n{\"object\":\"Door\",\"event\":\"repair\"}\n";
        let cov = coverage(&spec, &[bad]);
        assert_eq!(
            (
                hits(&spec, &cov, 5),
                hits(&spec, &cov, 6),
                hits(&spec, &cov, 7)
            ),
            (1, 0, 1)
        );
        let broken = spec
            .machine
            .states
            .iter()
            .position(|s| s.name == "Broken")
            .unwrap();
        assert_eq!(cov.states[broken], 1);
        // Inspected again: it went the good way first.
        let good = "{\"object\":\"Door\",\"event\":\"inspect\"}\n{\"object\":\"Door\",\"event\":\"inspect\"}\n";
        let cov = coverage(&spec, &[good]);
        // The good way once confirmed, and both once more where it ends.
        assert_eq!((hits(&spec, &cov, 5), hits(&spec, &cov, 6)), (1, 2));
        assert_eq!(hits(&spec, &cov, 4), 2);
        // Where the trace ends at the choice, both ways may have been taken.
        let open = "{\"object\":\"Door\",\"event\":\"inspect\"}\n";
        let cov = coverage(&spec, &[open]);
        assert_eq!((hits(&spec, &cov, 5), hits(&spec, &cov, 6)), (1, 1));
    }

    #[test]
    fn a_line_that_says_where_it_is_counts_that_state() {
        let spec = Spec::read(DOOR, Language::PlantUml, "door.puml").unwrap();
        let trace = "{\"object\":\"Door\",\"state\":\"Locked\"}\n{\"object\":\"Door\",\"event\":\"unlock\"}\n";
        let cov = coverage(&spec, &[trace]);
        let state = |name: &str| {
            cov.states[spec
                .machine
                .states
                .iter()
                .position(|s| s.name == name)
                .unwrap()]
        };
        assert_eq!((state("Locked"), state("Closed")), (1, 1));
        assert_eq!(cov.states_covered(&spec), (2, 3));
        assert_eq!(cov.deviations, 0);
    }

    #[test]
    fn what_the_check_only_notes_is_no_deviation() {
        // No start: the first line, an event, is only noted.
        let code = "@startuml\ntitle Door\nstate Closed\nstate Open\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n";
        let spec = Spec::read(code, Language::PlantUml, "door.puml").unwrap();
        let trace = "{\"object\":\"Door\",\"event\":\"open\"}\n{\"object\":\"Door\",\"state\":\"Open\"}\n{\"object\":\"Door\",\"event\":\"close\"}\n";
        let cov = coverage(&spec, &[trace]);
        assert_eq!(cov.deviations, 0);
        assert_eq!(cov.transitions_covered(), (1, 2));
    }

    #[test]
    fn homonymous_child_states_keep_taken_marks_when_one_is_visited() {
        let code = "@startuml\ntitle Unit\n[*] --> Standby\nstate Standby {\n  [*] --> S1\n}\nstate Active {\n  [*] --> A1\n}\nStandby --> Active : wake\n@enduml\n";
        let mut spec = Spec::read(code, Language::PlantUml, "unit.puml").unwrap();
        for s in &mut spec.machine.states {
            if s.name == "S1" || s.name == "A1" {
                s.name = "Idle".into();
            }
        }
        let trace = "{\"object\":\"Unit\",\"state\":\"Standby/Idle\"}\n";
        let cov = coverage(&spec, &[trace]);
        let marks = cov.marks(&spec);
        assert_eq!(
            marks.states.get("Idle"),
            Some(&omaspec_uml::state::Mark::Taken(1))
        );
    }
}
