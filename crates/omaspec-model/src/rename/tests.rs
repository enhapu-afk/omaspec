use omaspec_core::Language;

use super::*;
use crate::refs::FileKind;
use crate::{Spec, Specs};

#[test]
fn a_new_name_is_spelled_as_the_old_one_was() {
    assert_eq!(spell("Door", "front gate", false), "FrontGate");
    assert_eq!(spell("doorControl", "Front gate", false), "frontGate");
    assert_eq!(spell("door", "Front gate", false), "front_gate");
    assert_eq!(spell("door_control", "Front gate", false), "front_gate");
    assert_eq!(spell("Door_Control", "front gate", false), "Front_Gate");
    assert_eq!(spell("door-bell", "Front gate", false), "front-gate");
    assert_eq!(spell("DOOR", "Front gate", false), "FRONT_GATE");
    assert_eq!(spell("Door control", "Front gate", false), "Front gate");
    assert_eq!(spell("Door", "Front gate", true), "Front gate");
    assert_eq!(spell("open", "Swing", false), "swing");
}

/// A plan: its boxes are its own words, which a rename leaves.
const MAP: &str = "@startwbs\n* House\n** Door\n** Lamp\n@endwbs\n";
const DOOR: &str = "@startuml\ntitle Door\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\nnote left of Open\n  Open stays open.\nend note\n@enduml\n";
const LAMP: &str =
    "@startuml\ntitle Lamp\n[*] --> Idle\nIdle --> Door : lead\nDoor --> Idle : open\n@enduml\n";
const RUN: &str = "@startuml\ntitle Run\nparticipant User\nparticipant Door\nUser -> Door : open\nUser -> Door : close()\nUser -> Lamp : open\nnote over Door : the Door opens\n@enduml\n";
const NOTES: &str = "# Notes\n\n```plantuml\nUser -> Door : open\n```\n";
const TRACE: &str = "{\"object\":\"door\",\"event\":\"open\",\"state\":\"Open\"}\n";
const UNTITLED: &str = "stateDiagram-v2\n[*] --> Off\n";

fn files() -> Vec<File<'static>> {
    let diagram = |path, text| File {
        path,
        text,
        kind: FileKind::Diagram(Language::PlantUml),
    };
    vec![
        diagram("house.puml", MAP),
        diagram("door.puml", DOOR),
        diagram("lamp.puml", LAMP),
        diagram("run.puml", RUN),
        File {
            path: "fan.mmd",
            text: UNTITLED,
            kind: FileKind::Diagram(Language::Mermaid),
        },
        File {
            path: "notes.md",
            text: NOTES,
            kind: FileKind::Document,
        },
        File {
            path: "today.jsonl",
            text: TRACE,
            kind: FileKind::Trace,
        },
    ]
}

fn specs(files: &[File]) -> Specs {
    files
        .iter()
        .filter_map(|f| match f.kind {
            FileKind::Diagram(language) => Spec::read(f.text, language, f.path),
            _ => None,
        })
        .collect()
}

fn plan(old: &str, new: &str, machine: Option<&str>, thing: Option<Thing>) -> Result<Plan, String> {
    let files = files();
    let specs = specs(&files);
    rename(old, new, machine, thing, &files, &specs)
}

/// Each file the plan changes, as it reads afterwards.
fn renamed(plan: &Plan) -> Vec<(String, String)> {
    let files = files();
    plan.files()
        .into_iter()
        .map(|file| {
            let text = files.iter().find(|f| f.path == file).unwrap().text;
            (file.to_owned(), plan.apply(file, text))
        })
        .collect()
}

#[test]
fn a_diagram_is_renamed_where_it_is_named_shown_played_and_opened() {
    let plan = plan("Door", "Front gate", None, None).unwrap();
    assert_eq!(plan.what, "the diagram Door (door.puml)");
    let after = renamed(&plan);
    let changed: Vec<&str> = after.iter().map(|(f, _)| f.as_str()).collect();
    assert_eq!(changed, ["door.puml", "lamp.puml", "notes.md", "run.puml"]);
    let text = |file: &str| after.iter().find(|(f, _)| f == file).unwrap().1.clone();
    assert!(text("door.puml").contains("title Front gate\n"));
    assert!(text("lamp.puml").contains("Idle --> FrontGate : lead\nFrontGate --> Idle : open\n"));
    assert_eq!(
        text("run.puml"),
        "@startuml\ntitle Run\nparticipant User\nparticipant FrontGate\nUser -> FrontGate : open\nUser -> FrontGate : close()\nUser -> Lamp : open\nnote over FrontGate : the Door opens\n@enduml\n"
    );
    assert!(text("notes.md").contains("User -> FrontGate : open\n"));
    // The trace is a record; the file name stays, and the rename says so.
    assert_eq!(plan.traces.len(), 1);
    assert_eq!(plan.traces[0].file, "today.jsonl");
    assert_eq!(
        plan.notes,
        [
            "door.puml still goes by door, its file name; `git mv door.puml front_gate.puml` drops it"
        ]
    );

    // What uses the new name now is what used the old one.
    let renamed_files: Vec<(String, String)> = files()
        .iter()
        .map(|f| {
            let text = after
                .iter()
                .find(|(file, _)| file == f.path)
                .map_or(f.text.to_owned(), |(_, t)| t.clone());
            (f.path.to_owned(), text)
        })
        .collect();
    let new_files: Vec<File> = files()
        .iter()
        .zip(&renamed_files)
        .map(|(f, (_, text))| File { text, ..*f })
        .collect();
    let new_specs = specs(&new_files);
    let uses: Vec<(String, RefKind)> = refs("Front gate", None, &new_files, &new_specs)
        .unwrap()
        .into_iter()
        .map(|r| (format!("{}:{}", r.file, r.line + 1), r.kind))
        .collect();
    assert_eq!(
        uses,
        [
            ("door.puml:2".to_owned(), RefKind::Diagram),
            ("lamp.puml:4".to_owned(), RefKind::Link),
            ("lamp.puml:5".to_owned(), RefKind::Link),
            ("notes.md:4".to_owned(), RefKind::Participant),
            ("run.puml:4".to_owned(), RefKind::Participant),
            // The machine still goes by door, its file name, as the trace
            // calls it.
            ("today.jsonl:1".to_owned(), RefKind::Trace),
        ]
    );
}

#[test]
fn a_state_is_renamed_left_of_labels_and_an_event_only_in_them() {
    // Open is a state and an event of the door, and an event of the lamp.
    let refused = plan("Open", "Ajar", None, None).unwrap_err();
    assert!(refused.contains("the state Open of door.puml"), "{refused}");
    assert!(refused.contains("the event Open of lamp.puml"), "{refused}");

    let state = plan("Open", "Ajar", Some("Door"), Some(Thing::State)).unwrap();
    assert_eq!(
        renamed(&state),
        [(
            "door.puml".to_owned(),
            "@startuml\ntitle Door\n[*] --> Closed\nClosed --> Ajar : open\nAjar --> Closed : close\nnote left of Ajar\n  Open stays open.\nend note\n@enduml\n".to_owned()
        )]
    );

    let event = plan("open", "Switch on", Some("Lamp"), Some(Thing::Event)).unwrap();
    let after = renamed(&event);
    assert_eq!(after.len(), 2);
    assert!(after[0].1.contains("Door --> Idle : switch_on\n"));
    assert!(
        after[1]
            .1
            .contains("User -> Door : open\nUser -> Door : close()\nUser -> Lamp : switch_on\n")
    );
}

#[test]
fn a_rename_that_would_tie_two_things_or_has_no_written_name_is_refused() {
    let refused = |old, new, machine, thing| plan(old, new, machine, thing).unwrap_err();
    assert_eq!(
        refused("Door", "lamp", None, None),
        "lamp is already the name of lamp.puml"
    );
    assert_eq!(
        refused("Open", "Closed", Some("Door"), Some(Thing::State)),
        "door.puml has a state Closed already"
    );
    assert_eq!(
        refused("open", "close", Some("Door"), Some(Thing::Event)),
        "door.puml has an event close already"
    );
    assert!(refused("fan", "Ceiling fan", None, None).contains("give it a title first"));
    assert!(refused("Door", "a: b", None, None).contains("cannot be a name"));
    assert!(refused("Door", "DOOR", None, None).contains("already"));
    assert_eq!(
        refused("Window", "Pane", None, None),
        "Nothing in the project is called Window"
    );
}

#[test]
fn mermaid_states_events_and_titles_are_renamed_alike() {
    let door = "---\ntitle: Door\n---\nstateDiagram-v2\n[*] --> Closed\nClosed --> Open: open\nOpen: wide open\nOpen --> Closed: close\n";
    let visit = "sequenceDiagram\nparticipant User\nparticipant Door\nUser->>Door: open\nDoor-->>User: open\n";
    let files = [
        File {
            path: "door.mmd",
            text: door,
            kind: FileKind::Diagram(Language::Mermaid),
        },
        File {
            path: "visit.mmd",
            text: visit,
            kind: FileKind::Diagram(Language::Mermaid),
        },
    ];
    let specs = specs(&files);
    let state = rename("Open", "Ajar", None, Some(Thing::State), &files, &specs).unwrap();
    assert_eq!(
        state.apply("door.mmd", door),
        "---\ntitle: Door\n---\nstateDiagram-v2\n[*] --> Closed\nClosed --> Ajar: open\nAjar: wide open\nAjar --> Closed: close\n"
    );
    let event = rename("open", "swing", None, Some(Thing::Event), &files, &specs).unwrap();
    assert_eq!(event.files(), ["door.mmd", "visit.mmd"]);
    assert!(
        event
            .apply("door.mmd", door)
            .contains("Closed --> Open: swing\n")
    );
    // A reply to the user, who has no machine, is no event of the door's.
    assert_eq!(
        event.apply("visit.mmd", visit),
        "sequenceDiagram\nparticipant User\nparticipant Door\nUser->>Door: swing\nDoor-->>User: open\n"
    );
    let diagram = rename("Door", "Gate", None, Some(Thing::Diagram), &files, &specs).unwrap();
    assert!(
        diagram
            .apply("door.mmd", door)
            .starts_with("---\ntitle: Gate\n---\n")
    );
    assert_eq!(
        diagram.apply("visit.mmd", visit),
        "sequenceDiagram\nparticipant User\nparticipant Gate\nUser->>Gate: open\nGate-->>User: open\n"
    );
}

#[test]
fn the_name_at_a_place_is_what_a_rename_there_renames() {
    let files = files();
    let specs = specs(&files);
    let at = |file: &str, line: usize, word: &str| {
        let text = files.iter().find(|f| f.path == file).unwrap().text;
        let col = text.split('\n').nth(line).unwrap().find(word).unwrap() + 1;
        named_at(file, line, col, &files, &specs).map(|n| (n.name, n.machine, n.thing))
    };
    let named = |name: &str, machine: Option<&str>, thing| {
        Some((name.to_owned(), machine.map(str::to_owned), thing))
    };
    // door.puml: the title, a state, an event.
    assert_eq!(
        at("door.puml", 1, "Door"),
        named("Door", None, Thing::Diagram)
    );
    assert_eq!(
        at("door.puml", 3, "Open"),
        named("Open", Some("door.puml"), Thing::State)
    );
    assert_eq!(
        at("door.puml", 3, "open"),
        named("open", Some("door.puml"), Thing::Event)
    );
    // A plan's box is no name of the project; a participant; a message's
    // event; a linked state.
    assert_eq!(at("house.puml", 2, "Door"), None);
    assert_eq!(
        at("run.puml", 3, "Door"),
        named("Door", Some("door.puml"), Thing::Diagram)
    );
    assert_eq!(
        at("run.puml", 6, "open"),
        named("open", Some("lamp.puml"), Thing::Event)
    );
    assert_eq!(
        at("lamp.puml", 3, "Door"),
        named("Door", Some("lamp.puml"), Thing::State)
    );
    assert_eq!(
        at("notes.md", 3, "Door"),
        named("Door", Some("door.puml"), Thing::Diagram)
    );
    // Words that name nothing.
    assert_eq!(at("door.puml", 6, "stays"), None);
    assert_eq!(at("run.puml", 7, "opens"), None);

    // What it names is what a rename there renames.
    let n = named_at("run.puml", 6, 18, &files, &specs).unwrap();
    let plan = rename(
        &n.name,
        "switch",
        n.machine.as_deref(),
        Some(n.thing),
        &files,
        &specs,
    )
    .unwrap();
    assert_eq!(plan.what, "the event open of lamp.puml");
}

/// docs/adr/0021: a renamed state keeps its line by hand and its place;
/// a line that only passes it keeps its entry as it is.
#[test]
fn a_renamed_state_keeps_its_lines_and_its_place_by_hand() {
    let door = "@startuml\ntitle Door\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\nClosed --> Locked : lock\n\n' lines by hand (Omaspec)\n' Closed -> Open at 0.5 -0.4\n' Locked before Open\n' Open after \"Closed\"\n' Closed -> Locked at 1.2 0.3\n@enduml\n";
    let files = [File {
        path: "door.puml",
        text: door,
        kind: FileKind::Diagram(Language::PlantUml),
    }];
    let specs = specs(&files);
    let state = rename("Open", "Ajar", None, Some(Thing::State), &files, &specs).unwrap();
    let after = state.apply("door.puml", door);
    assert!(
        after.ends_with(
            "' lines by hand (Omaspec)\n' Closed -> Ajar at 0.5 -0.4\n' Locked before Ajar\n' Ajar after Closed\n' Closed -> Locked at 1.2 0.3\n@enduml\n"
        ),
        "{after}"
    );
}

/// `note on link` is no mention of a state called `On` or `Link`, in a
/// block or on its line; a note beside a state called `Link` is.
#[test]
fn a_note_on_link_is_no_mention_of_a_state() {
    let lamp = "@startuml\n[*] --> Off\nOff --> On : press\nnote on link : turns it on\nOn --> Off : press\nnote on link\n  On again\nend note\nOn --> Link\nnote right of Link : linked\n@enduml\n";
    let files = vec![File {
        path: "lamp.puml",
        text: lamp,
        kind: FileKind::Diagram(Language::PlantUml),
    }];
    let specs = specs(&files);
    let plan = rename("On", "Lit", None, Some(Thing::State), &files, &specs).unwrap();
    let after = plan.apply("lamp.puml", lamp);
    assert!(after.contains("note on link : turns it on\n"), "{after}");
    assert!(
        after.contains("note on link\n  On again\nend note\n"),
        "{after}"
    );
    assert!(
        after.contains("Off --> Lit : press\nnote on link"),
        "{after}"
    );
    let plan = rename("Link", "Chain", None, Some(Thing::State), &files, &specs).unwrap();
    let after = plan.apply("lamp.puml", lamp);
    assert!(after.contains("note on link : turns it on\n"), "{after}");
    assert!(after.contains("note right of Chain : linked"), "{after}");
}

/// A note of its own is no state, but a state may not take its name.
#[test]
fn a_state_is_not_renamed_onto_a_note_s_name() {
    let noted = "@startuml\n[*] --> A\nA --> B : go\nnote \"aside\" as N1\n@enduml\n";
    let files = vec![File {
        path: "noted.puml",
        text: noted,
        kind: FileKind::Diagram(Language::PlantUml),
    }];
    let specs = specs(&files);
    let err = rename("A", "N1", None, Some(Thing::State), &files, &specs).unwrap_err();
    assert_eq!(err, "noted.puml has a note N1 already");
    assert!(rename("A", "N2", None, Some(Thing::State), &files, &specs).is_ok());
}

#[test]
fn mermaid_triple_colons_arrow_directions_and_rnotes_stay_intact() {
    let mmd = "---\ntitle: Flow\n---\nstateDiagram-v2\n[*] --> Left\nLeft:::left --> Right:::left : shift\nclassDef left fill:#f00\nclass Left left\n";
    let files = [File {
        path: "flow.mmd",
        text: mmd,
        kind: FileKind::Diagram(Language::Mermaid),
    }];
    let mmd_specs = specs(&files);
    let plan = rename("Left", "Port", None, Some(Thing::State), &files, &mmd_specs).unwrap();
    assert_eq!(
        plan.apply("flow.mmd", mmd),
        "---\ntitle: Flow\n---\nstateDiagram-v2\n[*] --> Port\nPort:::left --> Right:::left : shift\nclassDef left fill:#f00\nclass Port left\n"
    );
    let ev = rename(
        "shift",
        "slide",
        None,
        Some(Thing::Event),
        &files,
        &mmd_specs,
    )
    .unwrap();
    assert!(
        ev.apply("flow.mmd", mmd)
            .contains("Left:::left --> Right:::left : slide\n")
    );

    let puml = "@startuml\ntitle Compass\n[*] --> Left\nLeft -left-> Right : turn\nnote left of Left : stays\nnote right of Left\n  Left text\nend  note\n@enduml\n";
    let files = [File {
        path: "compass.puml",
        text: puml,
        kind: FileKind::Diagram(Language::PlantUml),
    }];
    let puml_specs = specs(&files);
    let plan = rename(
        "Left",
        "West",
        None,
        Some(Thing::State),
        &files,
        &puml_specs,
    )
    .unwrap();
    assert_eq!(
        plan.apply("compass.puml", puml),
        "@startuml\ntitle Compass\n[*] --> West\nWest -left-> Right : turn\nnote left of West : stays\nnote right of West\n  Left text\nend  note\n@enduml\n"
    );
}
