use super::*;
use crate::state::Point;

fn diagram(source: &str) -> Diagram {
    let (_, lines) = crate::source::body(source).unwrap();
    parse(&lines).unwrap_or_else(|err| panic!("{err:?}"))
}

fn declined(source: &str) -> Declined {
    let (_, lines) = crate::source::body(source).unwrap();
    parse(&lines).unwrap_err()
}

fn node<'a>(container: &'a Container, key: &str) -> &'a Node {
    container
        .nodes
        .iter()
        .find(|node| node.key == key)
        .unwrap_or_else(|| panic!("no {key}"))
}

/// Each edge of the diagram's top as `from -> to : label`, by keys.
fn edges(diagram: &Diagram) -> Vec<String> {
    let root = &diagram.root;
    root.edges
        .iter()
        .map(|e| {
            let label = e.label.as_ref().map_or("", |l| l.value.as_str());
            format!(
                "{} -> {} : {label}",
                root.nodes[e.from].key, root.nodes[e.to].key
            )
        })
        .collect()
}

#[test]
fn names_and_labels_as_plantuml_reads_them() {
    // A colon with a space beside it starts the label; one inside a name
    // or at its end is part of it.
    let d = diagram(
        "@startuml\nA --> B:x\nA --> C: go\nA --> D :go\nA --> E:x : y\nA --> F:\n@enduml\n",
    );
    assert_eq!(
        edges(&d),
        [
            "A -> B:x : ",
            "A -> C : go",
            "A -> D : go",
            "A -> E:x : y",
            "A -> F: : "
        ]
    );
    // A stereotype after the second state draws nothing and changes nothing.
    let d = diagram("@startuml\nA --> B<<fork>>\nA --> B <<x>> : y\n@enduml\n");
    assert_eq!(edges(&d), ["A -> B : ", "A -> B : y"]);
    assert_eq!(node(&d.root, "B").kind, Kind::State);
    // One leading `-` is not part of the label. `--` and a lone `-` are.
    let d = diagram(
        "@startuml\nA --> B : -go\nA --> C : - left->done\nA --> D : --go\nA --> E : -\n@enduml\n",
    );
    assert_eq!(
        edges(&d),
        [
            "A -> B : go",
            "A -> C : left->done",
            "A -> D : --go",
            "A -> E : -"
        ]
    );
    // The label comes after the arrow: before it, the line describes a state.
    let d = diagram("@startuml\nA --> B\nA : waits --> B\nB <-- A : back\n@enduml\n");
    assert_eq!(edges(&d), ["A -> B : ", "A -> B : back"]);
    assert_eq!(node(&d.root, "A").description[0].value, "waits --> B");
    // Letters of any script, digits, `_`, `.` and `:` only, and no quotes in a transition.
    diagram("@startuml\nÄrger_1 --> Ruhe2\n@enduml\n");
    for (source, line, part) in [
        ("A --> B$", 1, "`B$` is no state name"),
        ("A-B --> C", 1, "`A-B` is no state name"),
        ("A --> B[H", 1, "`B[H` is no state name"),
        ("state A$", 1, "`A$` is no state name"),
        ("state \"Long\" as L-1", 1, "`L-1` is no state name"),
        ("A --> \"B x\"", 1, "no quoted name"),
        ("A$ : text", 1, "`A$` is no state name"),
        ("state \"x\" <<join>> as P", 1, "stereotype after the alias"),
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert_eq!(err.line, Some(line), "{source}: {err:?}");
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
    }
    // Quoted names stay where PlantUML takes them.
    let d = diagram(
        "@startuml\nstate \"B x\" as B <<join>>\nstate \"C y\"\n\"C y\" : text\nA --> B\n@enduml\n",
    );
    assert_eq!(node(&d.root, "C y").description[0].value, "text");
}

#[test]
fn a_stereotype_of_the_writers_own_keeps_a_state_a_state() {
    let d = diagram(
        "@startuml\nstate A <<sub>>\nA : does things\nstate \"Init\" as I <<Phase>> {\n  [*] --> X\n}\n[*] --> I\nI --> A\n@enduml\n",
    );
    let a = node(&d.root, "A");
    assert_eq!(
        (a.kind, a.stereotype.as_deref()),
        (Kind::State, Some("sub"))
    );
    assert_eq!(a.description[0].value, "does things");
    let init = node(&d.root, "I");
    assert!(init.composite);
    assert_eq!(init.stereotype.as_deref(), Some("Phase"));
    assert_eq!(node(&init.children, "X").stereotype, None);
    // A point at the top, and what a declaration may not say.
    for (source, part) in [
        (
            "state E <<entryPoint>>",
            "an entry point belongs inside the state",
        ),
        ("state A <<a>> <<b>>", "more than one stereotype"),
        ("state \"x\" <<sub>> as P", "stereotype after the alias"),
        ("[*] --> A\nnote over A : n", "not `note over`"),
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
    }
}

#[test]
fn a_hidden_arrow_is_a_transition_that_only_places() {
    let d = diagram(
        "@startuml\nA -[hidden]-> B\nA -[#red,dashed]-> C\nA -[hidden,dashed]-> D\nA -[dotted,hidden]-> E\n@enduml\n",
    );
    let dashes: Vec<Dash> = d.root.edges.iter().map(|e| e.dash).collect();
    // Hidden whatever else the arrow is written as, before or after.
    assert_eq!(
        dashes,
        [Dash::Hidden, Dash::Dashed, Dash::Hidden, Dash::Hidden]
    );
}

/// A note of its own, on one line or in a block, at the top or inside
/// a state, is a node of its own kind; a line that treats it as a state
/// declines.
#[test]
fn a_note_of_its_own_is_no_state() {
    let d = diagram(
        "@startuml\nstate foo\nnote \"on its own\" as N1\nstate Busy {\n  note as N2\n    inside\n  end note\n}\n@enduml\n",
    );
    let n1 = node(&d.root, "N1");
    assert_eq!(
        (n1.kind, n1.label.value.as_str()),
        (Kind::Note, "on its own")
    );
    // Its words stand in the quotes.
    assert_eq!((n1.label.line, n1.label.col), (2, Some(6)));
    let n2 = node(&node(&d.root, "Busy").children, "N2");
    assert_eq!(
        (n2.kind, n2.label.value.as_str(), n2.label.line),
        (Kind::Note, "inside", 5)
    );
    for (source, part) in [
        ("note \"a\" as N1\nN1 --> A", "`N1` is a note"),
        ("note \"a\" as N1\nA --> N1", "`N1` is a note"),
        ("note \"a\" as N1\nstate N1 #red", "`N1` is a note"),
        ("note \"a\" as N1\nN1 : words", "`N1` is a note"),
        ("note \"a\" as N1\nnote right of N1 : b", "`N1` is a note"),
        // By its owner's name too.
        (
            "state A {\n  note \"a\" as N1\n}\nA.N1 --> B",
            "`N1` is a note",
        ),
        (
            "state A {\n  note \"a\" as N1\n}\nstate A.N1 #red",
            "`N1` is a note",
        ),
        // PlantUML takes no note of its own without a name.
        ("note \"a\"", "needs a name"),
        ("state A\nnote \"a\" as A", "declared already"),
        ("note \"a\" as", "one name"),
        ("note \"\" as N1", "needs text"),
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
    }
}

/// A note on the transition written last, in a block or on its line,
/// and what it declines.
#[test]
fn a_note_on_link_goes_with_the_transition_before_it() {
    let d = diagram(
        "@startuml\n[*] --> A\nA --> B : go\nnote on link\n  counts\nend note\nB --> A\nnote on link : back\nA --> C\nnote on link: on\n@enduml\n",
    );
    let notes: Vec<(&str, usize, Option<usize>)> = d
        .root
        .edges
        .iter()
        .map(|e| {
            e.note
                .as_ref()
                .map_or(("", 0, None), |n| (n.value.as_str(), n.line, n.col))
        })
        .collect();
    assert_eq!(
        notes,
        [
            ("", 0, None),
            ("counts", 4, None),
            ("back", 7, Some(15)),
            ("on", 9, Some(14))
        ]
    );
    for (source, part) in [
        ("note on link : n", "needs a transition before it"),
        (
            "A -[hidden]-> B\nnote on link : n",
            "hidden arrow takes no note",
        ),
        ("A --> B\nnote on link : n\nnote on link : m", "one note"),
        ("A --> B\nnote on link :", "needs text"),
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
    }
    let sided = diagram(
        "@startuml\n[*] --> A\nA --> B\nnote left on link #pink : side\nB --> A\nnote on link #lightgreen;line:darkgreen : styled\n@enduml\n",
    );
    assert_eq!(sided.root.edges[1].note.as_ref().unwrap().value, "side");
    assert_eq!(sided.root.edges[1].note_color.as_deref(), Some("#pink"));
    assert_eq!(sided.root.edges[2].note.as_ref().unwrap().value, "styled");
    assert_eq!(
        sided.root.edges[2].note_color.as_deref(),
        Some("#lightgreen;line:darkgreen")
    );
    assert!(
        crate::render("@startuml\n[*] --> A\nA --> B\nnote left on link #pink : side\n@enduml\n")
            .is_ok()
    );

    let floating = "\
@startuml
[*] --> Idle
note \"floating\" as N1 #pink
note as N2 #lightgreen;line:darkgreen
  multi
end note
@enduml
";
    let d = diagram(floating);
    let n1 = d.root.nodes.iter().find(|n| n.key == "N1").unwrap();
    assert_eq!(n1.kind, Kind::Note);
    assert_eq!(n1.fill.as_deref(), Some("pink"));
    let n2 = d.root.nodes.iter().find(|n| n.key == "N2").unwrap();
    assert_eq!(n2.kind, Kind::Note);
    assert_eq!(n2.fill.as_deref(), Some("lightgreen"));
    assert_eq!(n2.line_color.as_deref(), Some("darkgreen"));
    assert!(crate::render(floating).is_ok());
}

/// A state's style in one word (`#pink;line:red;line.bold;text:red`),
/// before its description, whose colon is not one of the style's.
#[test]
fn a_state_takes_its_style_in_one_word() {
    let d = diagram(
        "@startuml\nstate s2 #pink;line:red;line.bold;text:red : s2 description\nstate s3 #line.dotted;line:blue\nstate s4 ##[bold]\nstate s5 #red:said\n@enduml\n",
    );
    let s2 = node(&d.root, "s2");
    assert_eq!(s2.fill.as_deref(), Some("pink"));
    assert_eq!(s2.line_color.as_deref(), Some("red"));
    assert_eq!(s2.text_color.as_deref(), Some("red"));
    assert!(s2.border_bold && s2.border_dash == Dash::Solid);
    assert_eq!(s2.description[0].value, "s2 description");
    let s3 = node(&d.root, "s3");
    assert_eq!((s3.fill.as_deref(), s3.border_dash), (None, Dash::Dotted));
    // A bold border in the border's own color.
    let s4 = node(&d.root, "s4");
    assert!(s4.border_bold && s4.line_color.is_none());
    // A colon after a plain color starts the description.
    assert_eq!(node(&d.root, "s5").description[0].value, "said");
    // Each `state` line says the whole look, as PlantUML reads it.
    let again = diagram(
        "@startuml\nstate A #pink\nstate A {\n  state I\n}\nstate B #line.bold\nstate B #palegreen\nstate C ##[dotted]blue\nstate C #line:red\n@enduml\n",
    );
    let a = node(&again.root, "A");
    assert_eq!(a.fill, None);
    let b = node(&again.root, "B");
    assert_eq!(
        (b.fill.as_deref(), b.border_bold),
        (Some("#palegreen"), false)
    );
    let c = node(&again.root, "C");
    assert_eq!(
        (c.line_color.as_deref(), c.border_dash),
        (Some("red"), Dash::Solid)
    );
    let err = declined("@startuml\nstate s #pink;line.wavy\n@enduml\n");
    assert!(err.reason.contains("`line.wavy`"), "{}", err.reason);
}

/// Entry and exit points, drawn as their stereotype says, inside a
/// state with states only.
#[test]
fn a_point_stands_inside_the_state_on_whose_border_it_is() {
    let d = diagram(
        "@startuml\nstate S {\n  state a <<entryPoint>>\n  state b <<exitPoint>>\n  state c <<inputPin>>\n  state e <<expansionOutput>>\n}\n@enduml\n",
    );
    let s = node(&d.root, "S");
    let seen: Vec<(Kind, Option<Point>)> = s
        .children
        .nodes
        .iter()
        .map(|n| (n.kind, n.point()))
        .collect();
    assert_eq!(
        seen,
        [
            (Kind::Entry, Some(Point::Circle)),
            (Kind::Exit, Some(Point::Circle)),
            (Kind::Entry, Some(Point::Pin)),
            (Kind::Exit, Some(Point::Expansion)),
        ]
    );
    for (source, part) in [
        ("state a <<entryPoint>>", "belongs inside the state"),
        (
            "state S {\n  [*] --> A\n  --\n  state b <<exitPoint>>\n}",
            "concurrent region",
        ),
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
    }
}

/// A state that receives a signal is a state, its stereotype kept.
#[test]
fn a_receiving_state_is_a_state() {
    let d = diagram(
        "@startuml\nstate \"Req(Id)\" as R <<sdlreceive>>\nstate S <<SDLreceive>> {\n  state I\n}\n@enduml\n",
    );
    let r = node(&d.root, "R");
    assert_eq!((r.kind, r.receives()), (Kind::State, true));
    // One with states inside draws no tab.
    assert!(!node(&d.root, "S").receives());
}

/// A start or an end with a name (`state s1 <<start>>`) is one of its
/// own, beside the container's `[*]`.
#[test]
fn a_named_start_stands_beside_the_one_without_a_name() {
    let d = diagram(
        "@startuml\nstate s1 <<start>>\nstate e1 <<end>>\n[*] --> A\ns1 --> A\nA --> e1\nA --> [*]\n@enduml\n",
    );
    let kinds = |kind: Kind| d.root.nodes.iter().filter(|n| n.kind == kind).count();
    assert_eq!((kinds(Kind::Start), kinds(Kind::End)), (2, 2));
    // Declared again as what it is, it stays that; as another kind, it
    // says so.
    let again = diagram("@startuml\nstate s1 <<start>>\nstate s1 <<start>>\ns1 --> A\n@enduml\n");
    assert_eq!(again.root.nodes[0].kind, Kind::Start);
    let other = declined("@startuml\nstate s1 <<start>>\nstate s1 <<choice>>\n@enduml\n");
    assert!(
        other.reason.contains("already another kind"),
        "{}",
        other.reason
    );
}

/// REQ-075: an arrow turned with a word or a start of one, before or
/// after its style, says where its second state stands; one that
/// points back runs from that state, the other way.
#[test]
fn an_arrow_says_which_way_it_points() {
    for (arrow, from, toward) in [
        ("A -left-> B", "A", Toward::Left),
        ("A -Up-> B", "A", Toward::Up),
        ("A -d-> B", "A", Toward::Down),
        ("A -ri-> B", "A", Toward::Right),
        ("A <-l- B", "B", Toward::Right),
        ("A -[#red]up-> B", "A", Toward::Up),
        ("A -up[#red,dashed]-> B", "A", Toward::Up),
        ("A <-[dashed]right- B", "B", Toward::Left),
    ] {
        let d = diagram(&format!("@startuml\n{arrow}\n@enduml\n"));
        let edge = &d.root.edges[0];
        assert_eq!(d.root.nodes[edge.from].key, from, "{arrow}");
        assert_eq!(edge.toward, Some(toward), "{arrow}");
    }
    // A word after the dashes is a name, not a way.
    let d = diagram("@startuml\nA --> up\nup --> B : left\n@enduml\n");
    assert!(d.root.edges.iter().all(|edge| edge.toward.is_none()));
    // As many dashes as PlantUML takes, around a word or a style.
    for (arrow, from, toward) in [
        ("A --left-> B", "A", Some(Toward::Left)),
        ("A <-up-- B", "B", Some(Toward::Down)),
        ("A -[#red]--> B", "A", None),
        ("A --[#red]-> B", "A", None),
        // One dash holds the second state beside the first, in the
        // order written.
        ("A -> B", "A", Some(Toward::Right)),
        ("A->B", "A", Some(Toward::Right)),
        ("A <- B", "B", Some(Toward::Left)),
        ("A --> B", "A", None),
        ("A <--- B", "B", None),
    ] {
        let d = diagram(&format!("@startuml\n{arrow}\n@enduml\n"));
        let edge = &d.root.edges[0];
        assert_eq!(d.root.nodes[edge.from].key, from, "{arrow}");
        assert_eq!(edge.toward, toward, "{arrow}");
    }
    // A `[` in a label or a description is no style.
    let d = diagram("@startuml\nA --> B : time-out[5s]\nA : entry / re-try[3]\n@enduml\n");
    assert_eq!(
        d.root.edges[0].label.as_ref().unwrap().value,
        "time-out[5s]"
    );
    // A word PlantUML does not take, as it refuses it.
    for arrow in ["A -dow-> B", "A -lef-> B", "A -foo[#red]-> B", "A <-rig- B"] {
        let err = declined(&format!("@startuml\n{arrow}\n@enduml\n"));
        assert!(
            err.refused && err.reason.contains("turns no arrow"),
            "{arrow}: {err:?}"
        );
    }
    // As if the flow ran down, and turned with it.
    assert_eq!(Toward::Right.laid(), (Some(true), false));
    assert_eq!(Toward::Left.laid(), (Some(false), false));
    assert_eq!(Toward::Up.laid(), (None, true));
    assert_eq!(Toward::Down.laid(), (None, false));
}

/// The tree holds a name once; where its lines write it is kept
/// beside it, with the states around each line.
#[test]
fn every_line_that_names_a_state_is_kept() {
    let d = diagram(
        "@startuml\nstate \"Long\" as P {\n  [*] --> X\n  --\n  Y <-- X2 : back\n}\nP : busy\n@enduml\n",
    );
    let names: Vec<(&str, usize, bool, String)> = d
        .names
        .iter()
        .map(|m| {
            let place: Vec<String> = m.place.iter().map(|(s, r)| format!("{s}/{r}")).collect();
            (m.name.as_str(), m.line, m.declares, place.join(" "))
        })
        .collect();
    assert_eq!(
        names,
        [
            ("P", 1, true, String::new()),
            ("X", 2, false, "P/0".to_owned()),
            ("X2", 4, false, "P/1".to_owned()),
            ("Y", 4, false, "P/1".to_owned()),
            ("P", 6, false, String::new()),
        ]
    );
    assert_eq!(d.names[0].shown, "Long");
}

#[test]
fn arrows_and_regions_as_plantuml_takes_them() {
    diagram("@startuml\nA -> B\nB ---> C\nA <-- C\nC -[#red,dashed]-> A\n@enduml\n");
    for (source, part) in [
        ("A ->> B", "`->>` is no arrow"),
        ("A -->--> B", "`-->-->` is no arrow"),
        ("A <<- B", "`<<-` is no arrow"),
        ("A -[red]-> B", "arrow style `red`"),
        ("A -[norank]-> B", "arrow style `norank`"),
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert_eq!(err.line, Some(1), "{source}: {err:?}");
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
    }
    // A second or later region keeps its states to itself; the first is
    // part of the state around it.
    let regions = |inside: &str, after: &str| {
        format!(
            "@startuml\n[*] --> S\nstate A {{\n  [*] --> X\n  X --> S\n  --\n  [*] --> Y\n  {inside}\n}}\n{after}\n@enduml\n"
        )
    };
    diagram(&regions("Y --> Z", "X --> S"));
    for (inside, after, line) in [
        ("Y --> S", "", 7),
        ("Y --> X", "", 7),
        ("[*] --> S", "", 7),
        ("Y --> Z", "Z --> S", 9),
    ] {
        let err = declined(&regions(inside, after));
        assert_eq!(err.line, Some(line), "{inside} / {after}: {err:?}");
        assert!(
            err.reason.contains("second concurrent region"),
            "{}",
            err.reason
        );
    }
    // An alias declared at the top and named in a later region: the
    // refusal says where it was declared and how to keep it there.
    let err = declined(
        "@startuml\nstate \"Engine cut off\" as Cutoff\n[*] --> Flight\nstate Flight {\n  [*] --> Ascent\n  ||\n  [*] --> Idle\n  Idle --> Cutoff\n}\n@enduml\n",
    );
    assert_eq!(err.line, Some(7));
    assert!(
        err.reason.contains("named first 6 lines above")
            && err.reason.contains("declare `Cutoff` inside this region"),
        "{}",
        err.reason
    );
}

#[test]
fn a_separator_outside_any_state_splits_the_diagram() {
    // Side by side either way, as PlantUML draws it; each region has
    // its own start, and a later state lands in the region it is in.
    let d = diagram(
        "@startuml\n[*] --> A\nA --> [*]\n--\n[*] --> X\n||\nstate S {\n  [*] --> In\n}\n[*] --> S\n@enduml\n",
    );
    assert_eq!(d.root.split, Some(Split::Beside));
    assert_eq!(d.root.nodes.len(), 3);
    assert!(d.root.nodes.iter().all(|n| n.kind == Kind::Region));
    for region in &d.root.nodes {
        let kinds: Vec<Kind> = region.children.nodes.iter().map(|n| n.kind).collect();
        assert!(kinds.contains(&Kind::Start), "{kinds:?}");
    }
    assert!(node(&d.root.nodes[2].children, "S").composite);
    // A transition from one of them into another is PlantUML's error.
    let err = declined("@startuml\n[*] --> A\n||\n[*] --> X\nX --> A\n@enduml\n");
    assert!(err.refused, "{err:?}");
    assert_eq!(err.line, Some(4));
}

#[test]
fn a_state_names_its_own_history_without_its_name() {
    // Inside `On`, PlantUML makes `On[H]` the history of another `On` inside it.
    let err = declined("@startuml\nstate On {\n  [*] --> A\n  A --> On[H] : back\n}\n@enduml\n");
    assert_eq!(err.line, Some(3), "{err:?}");
    assert!(err.reason.contains("write `[H]`"), "{}", err.reason);
    diagram("@startuml\nstate On {\n  [*] --> A\n  A --> [H] : back\n}\nB --> On[H*]\n@enduml\n");
}

#[test]
fn the_player_is_one_flat_container() {
    let diagram = diagram(include_str!("../../../../../examples/player.puml"));
    assert_eq!(diagram.frame.title.unwrap().value, "A media player");
    assert_eq!(diagram.root.nodes.len(), 5);
    assert_eq!(diagram.root.edges.len(), 8);
    assert!(
        diagram
            .root
            .nodes
            .iter()
            .any(|node| node.kind == Kind::Start)
    );
    assert!(diagram.root.nodes.iter().any(|node| node.kind == Kind::End));
    assert!(
        diagram
            .root
            .edges
            .iter()
            .any(|edge| edge.from == edge.to && edge.label.as_ref().unwrap().value == "next track")
    );
    let close = diagram
        .root
        .edges
        .iter()
        .find(|edge| edge.label.as_ref().is_some_and(|t| t.value == "close"))
        .unwrap();
    assert_eq!(diagram.root.nodes[close.to].kind, Kind::End);
}

#[test]
fn a_transition_into_its_own_state_is_held_around_it() {
    // REQ-072: the container around the outer state holds it, as a
    // crossing whose one end holds the other.
    let d = diagram(
        "@startuml\nstate Outer {\n  state Inner\n}\nInner --> Outer\nOuter --> Inner : again\n@enduml\n",
    );
    let ends: Vec<(&[usize], &[usize])> = d
        .root
        .crossings
        .iter()
        .map(|c| (c.from.as_slice(), c.to.as_slice()))
        .collect();
    assert_eq!(ends, [(&[0, 0][..], &[0][..]), (&[0][..], &[0, 0][..])]);
}

#[test]
fn a_name_inside_another_state_is_that_state() {
    let diagram =
        diagram("@startuml\nstate Outer {\n  state Inner\n}\nIdle --> Inner : go\n@enduml\n");
    let root = &diagram.root;
    assert_eq!(root.nodes.len(), 2, "no second Inner at the top");
    assert!(root.edges.is_empty());
    assert_eq!(root.crossings.len(), 1);
    let crossing = &root.crossings[0];
    let outer = root.nodes.iter().position(|n| n.key == "Outer").unwrap();
    let idle = root.nodes.iter().position(|n| n.key == "Idle").unwrap();
    assert_eq!(crossing.from, vec![idle]);
    assert_eq!(crossing.to, vec![outer, 0]);
    assert_eq!((crossing.arrow.from, crossing.arrow.to), (idle, outer));
    assert_eq!(crossing.arrow.label.as_ref().unwrap().value, "go");
}

#[test]
fn a_transition_between_two_inner_states_stays_in_their_state() {
    let diagram = diagram("@startuml\nstate Outer {\n  state A\n  state B\n}\nA --> B\n@enduml\n");
    let outer = node(&diagram.root, "Outer");
    assert_eq!(outer.children.edges.len(), 1);
    assert!(diagram.root.crossings.is_empty());
}

/// PlantUML's own example: `Configuring` is made inside `NotShooting`,
/// and `state Configuring {` later opens it there.
#[test]
fn a_state_only_a_transition_made_moves_where_it_is_declared() {
    // PlantUML 1.2026.8 draws `Configuring` beside `NotShooting`: a
    // transition inside made it, the body outside places it.
    let d = diagram(
        "@startuml\n[*] --> NotShooting\nstate NotShooting {\n  [*] --> Idle\n  Idle --> Configuring : EvConfig\n}\nstate Configuring {\n  [*] --> NewValueSelection\n}\n@enduml\n",
    );
    let shooting = node(&d.root, "NotShooting");
    assert!(
        shooting
            .children
            .nodes
            .iter()
            .all(|n| n.key != "Configuring")
    );
    let configuring = node(&d.root, "Configuring");
    assert!(configuring.composite);
    node(&configuring.children, "NewValueSelection");
    // A description moves it too, into another state as well; a
    // transition does not, nor a state declared where it is.
    let moved = |source: &str, outer: &str, key: &str| {
        let d = diagram(&format!("@startuml\n{source}\n@enduml\n"));
        let holder = if outer.is_empty() {
            &d.root
        } else {
            &node(&d.root, outer).children
        };
        assert!(holder.nodes.iter().any(|n| n.key == key), "{source}");
    };
    moved(
        "state On {\n  [*] --> Idle\n  Idle --> Playing : play\n}\nPlaying : fault",
        "",
        "Playing",
    );
    moved(
        "state On {\n  [*] --> Idle\n  Idle --> Playing : play\n}\nstate Off {\n  Playing : fault\n}",
        "Off",
        "Playing",
    );
    moved(
        "state On {\n  [*] --> Idle\n  Idle --> Playing : play\n}\nPlaying --> Off : stop",
        "On",
        "Playing",
    );
    moved(
        "state On {\n  state Playing\n}\nPlaying : fault",
        "On",
        "Playing",
    );
    // Across a concurrent region PlantUML refuses it too: "The state C
    // cannot be used here" (REQ-140), a mistake, not a lack.
    let err = declined(
        "@startuml\nstate On {\n  [*] --> A\n  --\n  [*] --> B\n  B --> C\n}\nC : here\n@enduml\n",
    );
    assert!(err.refused, "{err:?}");
    assert_eq!(err.line, Some(7));
    assert!(
        err.reason
            .starts_with("`C`, made on line 6, cannot move into a concurrent region"),
        "{}",
        err.reason
    );
    // So do these, which PlantUML 1.2026.8 refuses alike: made in the
    // first region, declared in the second; made in the second and
    // described in a state inside it; made outside, described in the
    // second.
    for (source, made) in [
        (
            "state M {\n  [*] --> Idle\n  Idle --> BREWING : start\n  --\n  [*] --> Heat\n  state BREWING #LightBlue\n}",
            4,
        ),
        (
            "state On {\n  [*] --> A\n  --\n  [*] --> B\n  state Inner {\n    B : x\n  }\n}",
            5,
        ),
        (
            "[*] --> A\nA --> C\nstate On {\n  [*] --> X\n  --\n  C : here\n}",
            3,
        ),
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert!(
            err.refused && err.reason.contains(&format!("made on line {made},")),
            "{source}: {err:?}"
        );
    }
}

/// PlantUML's own example: a quoted name is shown, on either side of
/// `as`.
#[test]
fn an_alias_on_either_side_of_as() {
    let diagram = diagram(
        "@startuml\nstate alias1\nstate \"alias2\"\nstate \"long name\" as alias3\nstate alias4 as \"long name\"\nalias1 -> alias2\nalias2 -> alias3\nalias3 -> alias4\n@enduml\n",
    );
    let shown: Vec<(&str, &str)> = diagram
        .root
        .nodes
        .iter()
        .map(|n| (n.key.as_str(), n.label.value.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            ("alias1", "alias1"),
            ("alias2", "alias2"),
            ("alias3", "long name"),
            ("alias4", "long name"),
        ]
    );
    assert_eq!(diagram.root.edges.len(), 3);
}

/// PlantUML's own example: `A.X` is `X` inside `A`.
#[test]
fn a_dotted_name_is_a_state_inside_another() {
    let diagram = diagram(
        "@startuml\nstate A.X\nstate A.Y\nstate B.Z\nX --> Z\nZ --> Y\nB.Z --> A.Y : back\n@enduml\n",
    );
    let keys: Vec<&str> = diagram.root.nodes.iter().map(|n| n.key.as_str()).collect();
    assert_eq!(keys, ["A", "B"]);
    let a = node(&diagram.root, "A");
    assert!(a.composite);
    let inside: Vec<&str> = a
        .children
        .nodes
        .iter()
        .map(|n| n.label.value.as_str())
        .collect();
    assert_eq!(inside, ["X", "Y"]);
    node(&node(&diagram.root, "B").children, "Z");
    assert_eq!(diagram.root.crossings.len(), 3);
    let err = declined("@startuml\nstate A.\n@enduml\n");
    assert!(err.reason.contains("empty part"), "{}", err.reason);
}

#[test]
fn states_named_x_and_o_are_states_and_heads_still_decline() {
    let diagram = diagram("@startuml\nX --> O\nO -> x : back\n@enduml\n");
    let keys: Vec<&str> = diagram.root.nodes.iter().map(|n| n.key.as_str()).collect();
    assert_eq!(keys, ["X", "O", "x"]);
    assert_eq!(diagram.root.edges.len(), 2);
    for arrow in [
        "a x-> b",
        "a ->o b",
        "a o-> b",
        "a -[#red]->o b",
        "a o-[#red]-> b",
    ] {
        let err = declined(&format!("@startuml\n{arrow}\n@enduml\n"));
        assert!(err.reason.contains("arrow"), "{arrow}: {}", err.reason);
    }
}

#[test]
fn a_history_sits_in_its_state() {
    let diagram = diagram(
        "@startuml\nstate Idle\nstate Busy {\n  [*] --> Work\n  Idle --> [H] : resume\n}\nIdle --> Busy[H*] : deep\nIdle --> Busy[H] : again\n@enduml\n",
    );
    let busy = node(&diagram.root, "Busy");
    let kinds: Vec<Kind> = busy.children.nodes.iter().map(|n| n.kind).collect();
    assert_eq!(
        kinds,
        [Kind::Start, Kind::State, Kind::History, Kind::DeepHistory],
        "`[H]` and `Busy[H]` are one mark"
    );
    let into: Vec<usize> = diagram
        .root
        .crossings
        .iter()
        .map(|c| c.to[c.to.len() - 1])
        .collect();
    assert_eq!(into, [2, 3, 2]);
}

#[test]
fn a_history_may_come_before_its_state() {
    let diagram = diagram(
        "@startuml\n[*] --> Idle\nIdle --> Later[H] : back\nstate Later {\n  [*] --> Work\n}\n@enduml\n",
    );
    let later = node(&diagram.root, "Later");
    assert!(later.composite);
    assert_eq!(later.children.nodes[0].kind, Kind::History);
    node(&later.children, "Work");
}

#[test]
fn a_history_without_its_state_declines() {
    let err = declined("@startuml\n[*] --> A\nA --> [H]\n@enduml\n");
    assert_eq!(err.line, Some(2));
    let err = declined(
        "@startuml\nstate A {\n  [*] --> B\n  --\n  [*] --> C\n}\nAway --> A[H]\n@enduml\n",
    );
    assert!(err.reason.contains("concurrent regions"), "{}", err.reason);
}

#[test]
fn regions_split_a_state_and_move_what_it_held() {
    let diagram = diagram(
        "@startuml\nstate Away\nstate A {\n  state B\n  Away --> B\n  --\n  [*] --> C\n}\n@enduml\n",
    );
    let a = node(&diagram.root, "A");
    assert_eq!(a.children.split, Some(Split::Stacked));
    assert_eq!(a.children.nodes.len(), 2);
    assert!(a.children.nodes.iter().all(|n| n.kind == Kind::Region));
    node(&a.children.nodes[0].children, "B");
    node(&a.children.nodes[1].children, "C");
    let crossing = &diagram.root.crossings[0];
    assert_eq!(crossing.to, vec![1, 0, 0], "B moved into the first region");
}

#[test]
fn regions_side_by_side() {
    let diagram = diagram("@startuml\nstate A {\n  state B\n  ||\n  state C\n}\n@enduml\n");
    assert_eq!(node(&diagram.root, "A").children.split, Some(Split::Beside));
}

#[test]
fn mixed_and_empty_regions_decline() {
    let err =
        declined("@startuml\nstate A {\n  state B\n  --\n  state C\n  ||\n  state D\n}\n@enduml\n");
    assert_eq!(err.line, Some(5));
    assert!(err.reason.contains("mixes"), "{}", err.reason);
    let err = declined("@startuml\nstate A {\n  state B\n  --\n}\n@enduml\n");
    assert_eq!(err.line, Some(3));
    assert!(err.reason.contains("needs a state"), "{}", err.reason);
}

#[test]
fn aliases_descriptions_notes_and_stereotypes() {
    let diagram = diagram(
        "@startuml\nstate \"Playing track\" as Playing #pink\nPlaying : waits\nstate Pick <<choice>>\nnote right of Playing : here\n[*] --> Playing\n@enduml\n",
    );
    let playing = node(&diagram.root, "Playing");
    assert_eq!(playing.label.value, "Playing track");
    assert_eq!(playing.fill.as_deref(), Some("#pink"));
    assert_eq!(playing.description[0].value, "waits");
    assert_eq!(node(&diagram.root, "Pick").kind, Kind::Choice);
    assert_eq!(diagram.root.notes.len(), 1);
    assert_eq!(diagram.root.notes[0].side, Side::Right);
}

#[test]
fn a_multibyte_character_beside_an_arrow_does_not_panic() {
    let source = "@startuml\nA \u{feff}-[#red]-> B\n@enduml\n";
    let (_, lines) = crate::source::body(source).unwrap();
    let _ = parse(&lines);
}

#[test]
fn a_point_outside_a_state_declines_at_its_line() {
    let err = declined("@startuml\nstate X <<entrypoint>>\n@enduml\n");
    assert_eq!(err.line, Some(1));
    assert!(err.reason.contains("entry point"), "{}", err.reason);
}

/// `: words` or `:Clerk:` describes no state, as PlantUML says too
/// (found by fuzzing: a state without a name, which convert fell on).
#[test]
fn a_description_without_a_state_declines() {
    for line in [":Clerk:", ": words"] {
        let err = declined(&format!("@startuml\n[*] --> L\n{line}\n@enduml\n"));
        assert_eq!(err.line, Some(2), "{line}");
        assert!(err.reason.contains("describes no state"), "{}", err.reason);
    }
}

#[test]
fn activity_keeps_a_diagram_that_also_has_a_state_marker() {
    let err = crate::parse("@startuml\nstart\n[*] --> A\nstop\n@enduml").unwrap_err();
    assert!(err.line.is_some(), "{err:?}");
}

#[test]
fn a_sequence_stays_a_sequence_and_a_state_is_a_state() {
    assert!(matches!(
        crate::parse("@startuml\nA -> B\n@enduml"),
        Ok(crate::Diagram::Sequence(_))
    ));
    assert!(matches!(
        crate::parse("@startuml\n[*] --> Idle\n@enduml"),
        Ok(crate::Diagram::State(_))
    ));
}

#[test]
fn left_to_right_is_recorded_on_the_container() {
    let diagram =
        diagram("@startuml\nstate Box {\n  left to right direction\n  [*] --> A\n}\n@enduml\n");
    assert_eq!(diagram.root.direction, Direction::Down);
    assert_eq!(
        node(&diagram.root, "Box").children.direction,
        Direction::Right
    );
    // At the top, it lays out what states and their regions hold too,
    // but for a state that says otherwise.
    let diagram = self::diagram(
        "@startuml\nleft to right direction\nstate Flight {\n  [*] --> Ascent\n  ||\n  [*] --> Idle\n}\nstate Pad {\n  top to bottom direction\n  [*] --> Fuel\n}\n@enduml\n",
    );
    let flight = &node(&diagram.root, "Flight").children;
    assert_eq!(flight.direction, Direction::Right);
    assert!(
        flight
            .nodes
            .iter()
            .all(|region| region.children.direction == Direction::Right)
    );
    assert_eq!(
        node(&diagram.root, "Pad").children.direction,
        Direction::Down
    );
    // A state that sets its own and is split keeps it in every region.
    let diagram = self::diagram(
        "@startuml\nleft to right direction\nstate Flight {\n  top to bottom direction\n  [*] --> A\n  ||\n  [*] --> B\n}\n@enduml\n",
    );
    let flight = &node(&diagram.root, "Flight").children;
    assert_eq!(flight.direction, Direction::Down);
    assert!(
        flight
            .nodes
            .iter()
            .all(|region| region.children.direction == Direction::Down)
    );
}

#[test]
fn note_without_of_attaches_to_last_declared_state() {
    let source = "\
@startuml
state Idle
Idle --> Busy : go
note bottom
  summary
end note
note bottom #pink : inline
note bottom: tight
@enduml
";
    let d = diagram(source);
    let idle = d.root.nodes.iter().position(|n| n.key == "Idle").unwrap();
    assert_eq!(d.root.notes.len(), 3);
    for note in &d.root.notes {
        assert_eq!(note.target, idle);
        assert_eq!(note.side, Side::Bottom);
    }
    assert_eq!(d.root.notes[0].text.value, "summary");
    assert_eq!(d.root.notes[1].color.as_deref(), Some("#pink"));
    assert_eq!(d.root.notes[1].text.value, "inline");
    assert_eq!(d.root.notes[2].text.value, "tight");
    assert!(crate::render(source).is_ok());

    let after_desc = "@startuml\n[*] --> Idle\nIdle : running\nnote left : desc\n@enduml\n";
    let d = diagram(after_desc);
    assert_eq!(d.root.notes.len(), 1);
    assert_eq!(d.root.notes[0].side, Side::Left);
    assert!(crate::render(after_desc).is_ok());

    // Without any `state` declaration or description, Java PlantUML rejects
    // `note bottom` too: decline as refused with a clear hint.
    let err = declined(
        "@startuml\n[*] --> Idle\nIdle --> Busy : go\nnote bottom\n  summary\nend note\n@enduml\n",
    );
    assert!(err.refused, "{err:?}");
    assert!(err.reason.contains("legend bottom"), "{}", err.reason);
}
