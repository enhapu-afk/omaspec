use super::*;
use crate::graph::hold::Word;

fn lines_of(source: &str) -> Vec<crate::source::Line<'_>> {
    crate::source::body(source).unwrap().1
}

fn diagram(source: &str) -> Diagram {
    parse(&lines_of(source)).unwrap_or_else(|err| panic!("{err:?}"))
}

fn declined(source: &str) -> crate::Declined {
    parse(&lines_of(source)).unwrap_err()
}

/// What a description diagram's lines alone name is an interface,
/// drawn as its circle, as PlantUML makes it; under `allowmixing` a
/// class, and a block written later what it says.
#[test]
fn a_name_lines_alone_make_in_a_description_diagram_is_an_interface() {
    fn find(group: &Group, key: &str) -> Option<Shape> {
        group.nodes.iter().find_map(|node| match node.key == key {
            true => Some(node.shape),
            false => find(&node.children, key),
        })
    }
    let shape = |body: &str, key: &str| {
        let d = diagram(&format!("@startuml\n{body}\n@enduml\n"));
        find(&d.root, key).unwrap_or_else(|| panic!("no {key}"))
    };
    assert_eq!(shape("[A] --> B", "B"), Shape::Lollipop);
    assert_eq!(
        shape("[A] --> B\nB --> [C]\nnote right of B : n", "B"),
        Shape::Lollipop
    );
    assert_eq!(shape("actor U\n(X) --> B", "B"), Shape::Actor);
    assert_eq!(shape("(Login) --> B\nB --> C", "C"), Shape::Actor);
    assert_eq!(shape("person P\n[A] --> B", "B"), Shape::Lollipop);
    assert_eq!(shape("package p {\n  [A] --> B\n}", "B"), Shape::Lollipop);
    assert_eq!(
        shape("allowmixing\ncomponent A\nA --> B", "B"),
        Shape::Class
    );
    assert_eq!(shape("[A] --> B\nnode B {\n}", "B"), Shape::Node);
    assert_eq!(shape("class A\nA --> B", "B"), Shape::Class);
}

#[test]
fn a_dot_alone_between_names_is_a_dotted_line() {
    let d = diagram(
        "@startuml\nA . B\nnet.Socket --> A\nA : x . y\nA : x : y . z\n:User: . B\n@enduml\n",
    );
    // An actor makes it a description diagram: `net.Socket` stays one
    // box, as PlantUML reads it.
    let keys: Vec<&str> = d.root.nodes.iter().map(|n| n.key.as_str()).collect();
    assert_eq!(keys, ["A", "B", "net.Socket", "User"]);
    assert_eq!(d.root.edges[0].dash, Dash::Dashed);
    assert_eq!(d.root.edges.len(), 3);
    // After a member's colon the dot is the member's.
    assert_eq!(d.root.nodes[0].members.len(), 2);
}

/// A line of one dash or dot and no word holds its second box beside
/// the first, the two in the order written, as PlantUML lays them;
/// a style in brackets leaves it one, two dashes run along the flow.
#[test]
fn one_dash_lays_its_ends_side_by_side() {
    for arrow in [
        "<|-", "-|>", "-", ".", "*-", "<-", "->", ".>", "-[#red]>", "o-",
    ] {
        let d = diagram(&format!(
            "@startuml\nclass A\nclass B\nA {arrow} B\n@enduml\n"
        ));
        let edge = &d.root.edges[0];
        assert_eq!(
            (edge.from, edge.to, edge.level),
            (0, 1, Some(true)),
            "{arrow}"
        );
    }
    for arrow in ["<|--", "--", "-[#red]-", "-down->", ".."] {
        let d = diagram(&format!(
            "@startuml\nclass A\nclass B\nA {arrow} B\n@enduml\n"
        ));
        assert_eq!(d.root.edges[0].level, None, "{arrow}");
    }
    // Hidden, it holds the two as `-right-` does.
    let d = diagram("@startuml\nclass A\nclass B\nA -[hidden]> B\n@enduml\n");
    assert!(d.root.edges.is_empty() && d.root.held.len() == 1);
    // Between boxes of different packages, a line like any other.
    let d = diagram("@startuml\npackage p {\n  class A\n}\nclass B\nA -> B\n@enduml\n");
    assert_eq!(d.root.crossings.len(), 1);
}

#[test]
fn a_name_like_a_sequence_keyword_before_an_arrow_is_a_name() {
    // Classes named Box and Loop: a class diagram, as PlantUML reads it.
    for source in [
        "@startuml\nclass Box {\n  +width : int\n}\nclass Item\nBox \"1\" *-- \"many\" Item : holds\n@enduml\n",
        "@startuml\nclass Item\nBox <|-- Crate\nBox o-- Item\n@enduml\n",
        "@startuml\nclass Loop\nLoop <|-- Alt\n@enduml\n",
    ] {
        assert!(is_structure(&lines_of(source)), "{source}");
        diagram(source);
    }
    // Participants named Loop and Box send messages; a box is still one.
    crate::render("@startuml\nLoop -> Bob : hi\nBob --> Loop : back\nBox -> Bob : too\n@enduml\n")
        .unwrap();
    let boxed = "@startuml\nbox \"Shop\" #LightBlue\nparticipant Cart\nend box\nCart -> Bob : hi\n@enduml\n";
    assert!(!is_structure(&lines_of(boxed)));
    crate::render(boxed).unwrap();
}

#[test]
fn a_generic_class_is_one_class_by_its_name() {
    // Declared before or after the line that names it.
    for source in [
        "@startuml\nclass Crate<T> {\n  +items : List<T>\n}\nStore --> Crate : holds\n@enduml\n",
        "@startuml\nStore --> Crate : holds\nclass Crate<T>\n@enduml\n",
    ] {
        let d = diagram(source);
        let keys: Vec<&str> = d.root.nodes.iter().map(|n| n.key.as_str()).collect();
        assert_eq!(
            keys.iter().filter(|k| k.starts_with("Crate")).count(),
            1,
            "{keys:?}"
        );
        let crate_ = d.root.nodes.iter().find(|n| n.key == "Crate").unwrap();
        assert_eq!(crate_.label.value, "Crate<T>");
    }
    // Parameters with spaces and bounds, an alias, nested ones.
    let d = diagram(
        "@startuml\nclass Map<K, V>\nclass C as \"Crate\"<T>\ninterface Repo<T extends Item>\nclass Box<List<T>>\nMap --> C\nRepo --> Map\nBox --> Repo\n@enduml\n",
    );
    let shown: Vec<(&str, &str)> = d
        .root
        .nodes
        .iter()
        .map(|n| (n.key.as_str(), n.label.value.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            ("Map", "Map<K, V>"),
            ("C", "Crate<T>"),
            ("Repo", "Repo<T extends Item>"),
            ("Box", "Box<List<T>>")
        ]
    );
    // A quoted name keeps its brackets; a stereotype is no parameter.
    assert_eq!(take_generic("\"Crate<T>\""), ("\"Crate<T>\"", None));
    assert_eq!(take_generic("Crate"), ("Crate", None));
    assert_eq!(take_generic("<T>"), ("<T>", None));
}

#[test]
fn a_name_with_a_direction_word_is_no_dotted_arrow() {
    // `.up.` inside a package name is part of the name.
    diagram("@startuml\nclass com.up.Service\nclass Db\ncom.up.Service --> Db\n@enduml\n");
    diagram("@startuml\nclass A\nclass B\nA .up.> B\nA .left.o B\nB .down. A\n@enduml\n");
}

#[test]
fn the_boxes_of_together_stand_in_one_rank_in_the_order_written() {
    let block = "together {\n  rectangle web\n  rectangle api\n  database db\n}\n";
    for direction in ["", "left to right direction\n"] {
        // `together` first or after a box: a structure diagram both.
        for (before, after) in [("rectangle top\n", ""), ("", "rectangle top\n")] {
            let source = format!(
                "@startuml\n{direction}{before}{block}{after}rectangle low\ntop --> api\napi --> low\n@enduml\n"
            );
            let (_, map) = crate::render_mapped(&source, None).unwrap();
            let at = |name: &str| {
                map.places
                    .iter()
                    .find(|p| p.name == name)
                    .unwrap_or_else(|| panic!("{name}: {:?}", map.places))
                    .rect
            };
            let (web, api, db) = (at("web"), at("api"), at("db"));
            let flat = direction.is_empty();
            let across = |r: crate::graph::Rect| if flat { r.x } else { r.y };
            let rank = |r: crate::graph::Rect| {
                if flat {
                    r.y + r.h / 2.0
                } else {
                    r.x + r.w / 2.0
                }
            };
            assert!(
                (rank(web) - rank(api)).abs() < 1.0 && (rank(api) - rank(db)).abs() < 1.0,
                "{source}{web:?} {api:?} {db:?}"
            );
            assert!(
                across(web) < across(api) && across(api) < across(db),
                "{source}"
            );
        }
    }
}

#[test]
fn a_hidden_line_places_its_boxes_and_a_direction_says_where() {
    let d = diagram(
        "rectangle a\nrectangle b\nrectangle c\nrectangle d\nrectangle e\na --> b\na -[hidden]-> c : unseen\na -[hidden]right- d\nb -[hidden]left- e\nb -[hidden]up- c\n",
    );
    let told: Vec<(usize, usize, bool)> = d
        .root
        .edges
        .iter()
        .map(|edge| (edge.from, edge.to, edge.hidden))
        .collect();
    // `up` runs against the flow: from c to b.
    assert_eq!(told, [(0, 1, false), (0, 2, true), (2, 1, true)]);
    let held: Vec<(usize, usize, bool)> = d
        .root
        .held
        .iter()
        .map(|held| (held.index, held.beside, held.word == Word::After))
        .collect();
    assert_eq!(held, [(3, 0, true), (4, 1, false)]);
    // Where the flow runs to the right, `down` is across it.
    let across = diagram(
        "left to right direction\nrectangle a\nrectangle b\na -[hidden]down- b\na -[hidden]right- b\n",
    );
    assert_eq!(across.root.held.len(), 1);
    assert_eq!(across.root.edges.len(), 1);
    // A line that is drawn runs within the rank, or along the flow:
    // against it from its second box to its first, its head with it.
    let drawn = diagram(
        "rectangle a\nrectangle b\nrectangle c\na -right-> b : beside\na <-left- c\nb -up-> a\nb -down-> c\n",
    );
    let told: Vec<(usize, usize, Option<bool>, Head, Head)> = drawn
        .root
        .edges
        .iter()
        .map(|edge| (edge.from, edge.to, edge.level, edge.from_head, edge.to_head))
        .collect();
    assert_eq!(
        told,
        [
            (0, 1, Some(true), Head::None, Head::Arrow),
            (0, 2, Some(false), Head::Arrow, Head::None),
            (0, 1, None, Head::Arrow, Head::None),
            (1, 2, None, Head::None, Head::Arrow),
        ]
    );
    assert!(drawn.root.held.is_empty());
    let across_pkg = diagram("package p {\n  rectangle a\n}\nrectangle b\na -right-> b\n");
    assert_eq!(across_pkg.root.crossings.len(), 1);
    assert_eq!(across_pkg.root.crossings[0].arrow.level, Some(true));
    // Along the flow it is a line like any other, out of a package too.
    let out =
        diagram("package p {\n  rectangle a\n}\nrectangle c\na -down-> c\nc <-up- a : back\n");
    let told: Vec<(&[usize], &[usize], Head, Head)> = out
        .root
        .crossings
        .iter()
        .map(|c| (&c.from[..], &c.to[..], c.arrow.from_head, c.arrow.to_head))
        .collect();
    assert_eq!(
        told,
        [
            (&[0, 0][..], &[1][..], Head::None, Head::Arrow),
            (&[0, 0][..], &[1][..], Head::None, Head::Arrow),
        ]
    );
}

#[test]
fn an_inline_style_paints_the_border_and_the_words() {
    let d = diagram(
        "rectangle \"Core\" as core #F0EAFB;line.dashed;line:8250C4;text:navy\nrectangle b #line.bold;line:red\nrectangle c #line.dotted\n",
    );
    let [core, b, c] = &d.root.nodes[..] else {
        panic!("three boxes");
    };
    assert_eq!(core.fill.as_deref(), Some("F0EAFB"));
    assert_eq!(core.line_color.as_deref(), Some("8250C4"));
    assert_eq!(core.text_color.as_deref(), Some("navy"));
    assert_eq!(core.border_dash, Some((7.0, 5.0)));
    assert_eq!((b.fill.as_deref(), b.thickness), (None, Some(2.5)));
    assert_eq!(b.line_color.as_deref(), Some("red"));
    assert_eq!(c.border_dash, Some((2.0, 4.0)));
    let err = declined("rectangle a #white;line.wavy\n");
    assert_eq!(err.reason, "`line.wavy` in a style is not supported yet");
    assert!(crate::render("rectangle a #F0EAFB;line.dashed;line:8250C4\n").is_ok());
}

fn element<'a>(group: &'a Group, key: &str) -> &'a Element {
    group
        .nodes
        .iter()
        .find(|node| node.key == key)
        .unwrap_or_else(|| panic!("no {key}"))
}

#[test]
fn detection_leaves_the_other_diagrams_alone() {
    assert!(matches!(
        crate::parse("@startuml\nactor User\nparticipant Web\nUser -> Web : hi\n@enduml"),
        Ok(crate::Diagram::Sequence(_))
    ));
    assert!(matches!(
        crate::parse("@startuml\ndatabase Sessions\nUser -> Sessions : id\n@enduml"),
        Ok(crate::Diagram::Sequence(_))
    ));
    assert!(matches!(
        crate::parse("@startuml\n[*] --> Idle\n@enduml"),
        Ok(crate::Diagram::State(_))
    ));
    assert!(matches!(
        crate::parse("@startuml\nstart\n:go;\nstop\n@enduml"),
        Ok(crate::Diagram::Activity(_))
    ));
    assert!(matches!(
        crate::parse("@startuml\nclass Foo\n@enduml"),
        Ok(crate::Diagram::Structure(_))
    ));
    assert!(matches!(
        crate::parse("@startuml\n:User: --> (Login)\n@enduml"),
        Ok(crate::Diagram::Structure(_))
    ));
    assert!(matches!(
        crate::parse("@startuml\n[Web] --> [Api]\n@enduml"),
        Ok(crate::Diagram::Structure(_))
    ));
    assert!(matches!(
        crate::parse("@startuml\nnode Server\n@enduml"),
        Ok(crate::Diagram::Structure(_))
    ));
    assert!(matches!(
        crate::parse("@startuml\nobject order\n@enduml"),
        Ok(crate::Diagram::Structure(_))
    ));
}

#[test]
fn a_class_called_like_a_keyword_may_start_a_line() {
    // `node`, `person`, `queue`: keywords, and the names of classes.
    let diagram = diagram(
        "@startuml\nclass Node\nclass Person\nclass Queue\nNode --> Node : parent\nPerson --> Queue : waits in\nQueue --> Node : holds\n@enduml\n",
    );
    assert_eq!(diagram.root.nodes.len(), 3);
    assert_eq!(diagram.root.edges.len(), 3);
    // Still a node when it declares one.
    let nodes =
        self::tests::diagram("@startuml\nnode Server\nnode Client\nClient --> Server\n@enduml\n");
    assert!(nodes.root.nodes.iter().all(|n| n.shape == Shape::Node));
}

#[test]
fn an_entity_with_a_body_is_a_class_of_a_data_model() {
    let source = "@startuml\nentity Person {\n  id\n}\nentity Team {\n  name\n}\nPerson --> Team : in\nPerson --> Person : manages\n@enduml\n";
    assert!(matches!(
        crate::parse(source),
        Ok(crate::Diagram::Structure(_))
    ));
    let diagram = diagram(source);
    let person = element(&diagram.root, "Person");
    assert_eq!(person.shape, Shape::Entity);
    assert_eq!(person.spot.as_ref().map(|s| s.kind), Some(SpotKind::Entity));
    assert_eq!(person.members.len(), 1);
    assert_eq!(diagram.root.edges.len(), 2);
    // Without a body an entity is a participant, as in PlantUML.
    assert!(matches!(
        crate::parse("@startuml\nentity Person\nPerson -> Team : join\n@enduml\n"),
        Ok(crate::Diagram::Sequence(_))
    ));
}

#[test]
fn a_colon_after_a_name_starts_the_label() {
    let diagram = diagram(
        "@startuml\nclass A\nclass B\nA --> B : GET http://host\nA --> B : at 10:30\nclass User\nUser : password : String\n:Admin: --> (Login) : uses\n@enduml\n",
    );
    let labels: Vec<_> = diagram
        .root
        .edges
        .iter()
        .filter_map(|edge| edge.label.as_ref().map(|l| l.value.as_str()))
        .collect();
    assert_eq!(labels, ["GET http://host", "at 10:30", "uses"]);
    let user = element(&diagram.root, "User");
    assert!(matches!(
        &user.members[0],
        Member::Text { text, .. } if text.value == "password : String"
    ));
    element(&diagram.root, "Admin");
}

#[test]
fn members_may_start_with_a_shape_word() {
    let diagram = diagram(
        "@startuml\nenum NodeType {\n  FILE\n  FOLDER\n}\nclass Tree {\n  file : File\n  node : Node\n  abstract void draw()\n}\n@enduml\n",
    );
    assert_eq!(element(&diagram.root, "NodeType").members.len(), 2);
    assert_eq!(element(&diagram.root, "Tree").members.len(), 3);
    let err = declined("@startuml\nclass A {\n  x : int\nclass B {\n}\n@enduml\n");
    assert_eq!(err.line, Some(3));
    let err = declined("@startuml\nclass A {\nnote left of A\n}\n@enduml\n");
    assert_eq!(err.line, Some(2));
}

/// REQ-055: the visibility may stand before a member's marks, as
/// PlantUML reads it, and is shown before the name.
#[test]
fn a_visibility_before_the_marks_is_read_too() {
    let d = diagram(
        "@startuml\nclass Shape {\n  +{static} count : int\n  #{abstract} draw()\n  -{static}{abstract} odd()\n}\n@enduml\n",
    );
    let shape = element(&d.root, "Shape");
    let read: Vec<(String, bool, bool)> = shape
        .members
        .iter()
        .map(|m| match m {
            Member::Text {
                text,
                italic,
                underline,
                ..
            } => (text.value.clone(), *italic, *underline),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        read,
        [
            ("+count : int".to_owned(), false, true),
            ("#draw()".to_owned(), true, false),
            ("-odd()".to_owned(), true, true),
        ]
    );
}

/// `{static}` and `{abstract}` anywhere in a member, in any case, as
/// PlantUML reads them: taken out, the words around them closed up.
#[test]
fn marks_stand_anywhere_in_a_member() {
    let d = diagram(
        "@startuml\nclass A {\n  +void {abstract} start(int timeout)\n  int {static} count\n  foo {ABSTRACT} bar\n  + {classifier} x\n}\n@enduml\n",
    );
    let read: Vec<(String, bool, bool)> = element(&d.root, "A")
        .members
        .iter()
        .map(|m| match m {
            Member::Text {
                text,
                italic,
                underline,
                ..
            } => (text.value.clone(), *italic, *underline),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        read,
        [
            ("+void start(int timeout)".to_owned(), true, false),
            ("int count".to_owned(), false, true),
            ("foo bar".to_owned(), true, false),
            ("+x".to_owned(), false, true),
        ]
    );
}

/// A note on a member (`A::counter`, `A::"start(int ms)"`) is on its
/// element and that member; one without `of` on the element declared
/// last.
#[test]
fn notes_on_members_and_on_the_last_element() {
    let d = diagram(
        "@startuml\nclass A {\n  {static} int counter\n  +void start(int ms)\n  +void start(Duration d)\n}\nnote right of A::counter\n  one\nend note\nnote left of A::\"start(Duration d)\"\n  two\nend note\nclass Foo\nnote left: on Foo\n@enduml\n",
    );
    let notes: Vec<(&str, Option<usize>, &str)> = d
        .root
        .notes
        .iter()
        .map(|n| {
            (
                d.root.nodes[n.target].key.as_str(),
                n.member,
                n.text.value.as_str(),
            )
        })
        .collect();
    assert_eq!(
        notes,
        [
            ("A", Some(0), "one"),
            ("A", Some(2), "two"),
            ("Foo", None, "on Foo")
        ]
    );
    let err = declined("@startuml\nclass A\nnote right of A::nothing\n  x\nend note\n@enduml\n");
    assert!(err.reason.contains("no member `nothing`"), "{err:?}");
    // PlantUML takes a note on a member as a block only.
    let err = declined("@startuml\nclass A {\n  int x\n}\nnote right of A::x : y\n@enduml\n");
    assert!(
        err.refused && err.reason.contains("as a block only"),
        "{err:?}"
    );
    // A member by its name before its value, or after a type of `::`.
    let d = diagram(
        "@startuml\nclass A {\n  counter = 0\n  std::string name\n}\nnote right of A::counter\n  c\nend note\nnote right of A::name\n  n\nend note\n@enduml\n",
    );
    let members: Vec<Option<usize>> = d.root.notes.iter().map(|n| n.member).collect();
    assert_eq!(members, [Some(0), Some(1)]);
}

/// A class's name parts into the packages it stands in, as PlantUML
/// reads it: at `.`, or at the separator set (`set separator ::`),
/// not at all after `set separator none`; one package of the whole
/// prefix under `!pragma useIntermediatePackages false`. A line's end
/// names the same class by its whole name, an alias stays whole, and
/// a component is not parted.
#[test]
fn a_class_name_parts_into_packages() {
    // The packages from the root down, by label, and their classes.
    fn tree(group: &Group, out: &mut Vec<String>, depth: usize) {
        for node in &group.nodes {
            out.push(format!("{}{}", "  ".repeat(depth), node.label.value));
            tree(&node.children, out, depth + 1);
        }
    }
    // Every line, at whatever depth it is kept.
    fn lines(group: &Group) -> usize {
        group.edges.len()
            + group.crossings.len()
            + group
                .nodes
                .iter()
                .map(|n| lines(&n.children))
                .sum::<usize>()
    }
    let read = |source: &str| {
        let d = diagram(source);
        let mut out = Vec::new();
        tree(&d.root, &mut out, 0);
        (out, lines(&d.root))
    };
    let (tree_a, _) =
        read("@startuml\nclass a.b.C\npackage a.b {\n  class D\n}\nclass \"x.y\" as XY\n@enduml\n");
    assert_eq!(tree_a, ["a", "  b", "    C", "    D", "x.y"]);
    // A component diagram's names stay whole, its packages' too.
    let (whole, _) =
        read("@startuml\npackage com.acme {\n  [Billing]\n}\nnode n\nn --> a.b\n@enduml\n");
    assert_eq!(whole, ["com.acme", "  Billing", "n", "a.b"]);
    let (tree_b, lines) =
        read("@startuml\npackage a.b {\n  class c\n}\nclass a.b.d\na.b.c --> a.b.d\n@enduml\n");
    assert_eq!(tree_b, ["a", "  b", "    c", "    d"]);
    assert_eq!(lines, 1);
    let (tree_c, _) = read("@startuml\nset separator ::\nclass X1::X2::foo\nclass p.q\n@enduml\n");
    assert_eq!(tree_c, ["X1", "  X2", "    foo", "p.q"]);
    let (tree_d, _) = read("@startuml\nset separator none\nclass a.b.C\n@enduml\n");
    assert_eq!(tree_d, ["a.b.C"]);
    let (tree_e, _) =
        read("@startuml\n!pragma useIntermediatePackages false\nclass A.B.C.D.Z\n@enduml\n");
    assert_eq!(tree_e, ["A.B.C.D", "  Z"]);
}

/// Names as PlantUML finds them once whole names part into packages:
/// a declaration of `C` is no class made from `a.b.C`, nor is a line's
/// end written before it or a parent; a line's short name is the one
/// class of that name; `.C` is at the top; a class keeps its short
/// name declared again by its whole one, and a generic its `<T>`.
#[test]
fn whole_names_and_short_ones() {
    let keys = |source: &str| {
        fn walk(group: &Group, out: &mut Vec<String>) {
            for node in &group.nodes {
                out.push(format!("{}={}", node.key, node.label.value));
                walk(&node.children, out);
            }
        }
        let mut out = Vec::new();
        walk(&diagram(source).root, &mut out);
        out
    };
    assert_eq!(
        keys("@startuml\nclass a.b.C\nclass C\nC --> a.b.C\n@enduml\n"),
        ["a=a", "a.b=b", "a.b.C=C", "C=C"]
    );
    // A line's boxes are made as it is read, as PlantUML makes them.
    assert_eq!(
        keys("@startuml\nC --> X\nclass a.b.C\n@enduml\n"),
        ["C=C", "X=X", "a=a", "a.b=b", "a.b.C=C"]
    );
    assert!(
        keys("@startuml\nclass net.Socket\nclass B extends Socket\n@enduml\n")
            .contains(&"Socket=Socket".to_owned())
    );
    assert_eq!(
        keys("@startuml\nclass net.Socket\nSocket --> A\n@enduml\n"),
        ["net=net", "net.Socket=Socket", "A=A"]
    );
    assert!(
        keys("@startuml\nclass a.C\nclass b.C\nC --> X\n@enduml\n").contains(&"C=C".to_owned())
    );
    assert_eq!(
        keys("@startuml\nclass Base\npackage p {\n  .Base <|-- K\n}\n@enduml\n"),
        ["Base=Base", "p=p", "K=K"]
    );
    assert_eq!(
        keys("@startuml\npackage a.b {\n  class C\n}\nclass a.b.C #pink\nclass a.d<T>\n@enduml\n"),
        ["a=a", "a.b=b", "C=C", "a.d=d<T>"]
    );
    // A class named `Set` is no `set` line.
    assert_eq!(
        keys("@startuml\nSet <|-- HashSet\n@enduml\n"),
        ["Set=Set", "HashSet=HashSet"]
    );
    // Under `::`, `X::Y` is a whole name, not a member.
    assert_eq!(
        keys("@startuml\nset separator ::\nX::Y --> Z::W\n@enduml\n"),
        ["X=X", "X::Y=Y", "Z=Z", "Z::W=W"]
    );
    // One package of the whole prefix only where it holds nothing else.
    assert_eq!(
        keys("@startuml\n!pragma useIntermediatePackages false\nclass a.b.C\nclass a.E\n@enduml\n"),
        ["a=a", "a.b=b", "a.b.C=C", "a.E=E"]
    );
    // A note and `hide` by a whole name through declared packages;
    // `together` across packages holds nothing, and draws.
    let d = diagram(
        "@startuml\npackage a.b {\n  class C\n}\nnote right of a.b.C : hi\nhide a.b.C\ntogether {\n  class a.D\n  class E\n}\n@enduml\n",
    );
    assert_eq!(d.root.nodes[0].children.nodes[0].children.notes.len(), 1);
    assert!(d.root.nodes[0].children.nodes[0].children.nodes[0].hidden);
    // `hide` of a whole name's last part passes by, as in PlantUML.
    let d = diagram("@startuml\nclass net.Socket\nhide Socket\n@enduml\n");
    assert!(!d.root.nodes[0].children.nodes[0].hidden);
    // What PlantUML refuses, or Omaspec does not draw yet.
    let err = declined("@startuml\nclass a.B\nclass a\n@enduml\n");
    assert!(err.reason.contains("is a package already"), "{err:?}");
    let err =
        declined("@startuml\nclass A\nclass B\nclass C\n(A, B) .. C\nnote left: x\n@enduml\n");
    assert!(err.reason.contains("association's point"), "{err:?}");
    // A note on a member outlasts `remove` of other boxes.
    let d = diagram(
        "@startuml\nclass A {\n  int x\n}\nclass B\nnote right of B : on B\nnote right of A::x\n  on x\nend note\nremove B\n@enduml\n",
    );
    let note = d
        .root
        .notes
        .iter()
        .find(|n| n.text.value == "on x")
        .unwrap();
    assert_eq!(
        (d.root.nodes[note.target].key.as_str(), note.member),
        ("A", Some(0))
    );
    let d = diagram(
        "@startuml\nclass A {\n  int x\n}\nnote right of A::x\n  on x\nend note\nremove A\n@enduml\n",
    );
    assert!(d.root.notes.is_empty());
}

/// Names belong to the packages they stand in, as PlantUML reads a
/// class diagram: `class C` in two packages is two classes, a line
/// finds its package's first, else the one of that name, and a line
/// or a declaration that came first makes its own. Under `set
/// separator none` and in a description diagram a name is the whole
/// diagram's.
#[test]
fn names_belong_to_their_packages() {
    fn walk(group: &Group, at: &str, boxes: &mut Vec<String>, lines: &mut Vec<String>) {
        let name = |group: &Group, path: &[usize]| {
            let mut group = group;
            let mut parts = Vec::new();
            for &index in path {
                parts.push(group.nodes[index].label.value.clone());
                group = &group.nodes[index].children;
            }
            let inner = parts.join("/");
            if at.is_empty() {
                inner
            } else {
                format!("{at}/{inner}")
            }
        };
        for edge in &group.edges {
            lines.push(format!(
                "{}>{}",
                name(group, &[edge.from]),
                name(group, &[edge.to])
            ));
        }
        for crossing in &group.crossings {
            lines.push(format!(
                "{}>{}",
                name(group, &crossing.from),
                name(group, &crossing.to)
            ));
        }
        for node in &group.nodes {
            let here = if at.is_empty() {
                node.label.value.clone()
            } else {
                format!("{at}/{}", node.label.value)
            };
            boxes.push(here.clone());
            walk(&node.children, &here, boxes, lines);
        }
    }
    let read = |body: &str| {
        let d = diagram(&format!("@startuml\n{body}\n@enduml\n"));
        let (mut boxes, mut lines) = (Vec::new(), Vec::new());
        walk(&d.root, "", &mut boxes, &mut lines);
        boxes.sort();
        lines.sort();
        (boxes.join(" "), lines.join(" "))
    };
    let (a, b) = ("package a {\n  class C\n}\n", "package b {\n  class C\n}\n");
    assert_eq!(read(&format!("{a}{b}")).0, "a a/C b b/C");
    assert_eq!(read(&format!("set separator none\n{a}{b}")).0, "a a/C b");
    assert_eq!(
        read(&format!(
            "{a}package b {{\n  class C\n  C --> D\n}}\nC --> E"
        )),
        ("C E a a/C b b/C b/D".into(), "C>E b/C>b/D".into())
    );
    assert_eq!(
        read(&format!("{a}package b {{\n  C --> D\n}}")),
        ("a a/C b b/D".into(), "a/C>b/D".into())
    );
    assert_eq!(read(&format!("class C\n{b}")).0, "C b b/C");
    assert_eq!(read(&format!("{a}{b}a.C --> b.C")).1, "a/C>b/C");
    assert_eq!(
        read(&format!("C --> D\n{b}")),
        ("C D b b/C".into(), "C>D".into())
    );
    assert_eq!(
        read("package b {\n  C --> D\n}\nclass C"),
        ("C b b/C b/D".into(), "b/C>b/D".into())
    );
    assert_eq!(read(&format!("{a}{a}")).0, "a a/C");
    assert_eq!(
        read("package a {\n  class C {\n    x\n  }\n}\nclass a.C {\n  y\n}").0,
        "a a/C"
    );
    let (boxes, lines) = read(&format!("{b}note right of C : n\nC --> X"));
    assert_eq!((boxes.as_str(), lines.as_str()), ("X b b/C", "b/C>X"));
    // A line finds what a line before it made, as PlantUML makes it
    // when it reads that line (the guide's `Object` in two packages).
    assert_eq!(
        read("package P {\n  Object <|-- ArrayList\n}\npackage q {\n  Object <|-- Demo1\n}"),
        (
            "P P/ArrayList P/Object q q/Demo1".into(),
            "P/Object>P/ArrayList P/Object>q/Demo1".into()
        )
    );
    // Components are the whole diagram's.
    assert_eq!(
        read("package a {\n  [C]\n}\npackage b {\n  [C]\n}").0,
        "a a/C b"
    );
    // An alias's words name no box: the one `User` is b's.
    assert_eq!(
        read("package a {\n  class \"User\" as U1\n}\npackage b {\n  class User\n}\nUser --> X").1,
        "b/User>X"
    );
    // A whole name is found through its packages alone.
    assert_eq!(
        read("package x {\n  class a.C\n}\na.C --> E").0,
        "E a a/C x x/a x/a/C"
    );
    // An actor under `allowmixing` is the whole diagram's.
    assert_eq!(
        read("allowmixing\nclass K\npackage a {\n  actor U\n}\npackage b {\n  actor U\n}").0,
        "K a a/U b"
    );
    // A line's boxes are made as it is read: a later line finds two,
    // and makes its own; a member line finds the one.
    assert_eq!(
        read("package P {\n  X --> A\n}\npackage Q {\n  class X\n}\npackage R {\n  X --> B\n}").1,
        "P/X>P/A R/X>R/B"
    );
    assert_eq!(
        read("package R {\n  X --> B\n}\npackage P {\n  X : field\n}").0,
        "P R R/B R/X"
    );
    // A note finds its box from where it is written.
    for (body, on) in [
        (
            "package a {\n  class C\n}\npackage b {\n  class C\n  note right of C : n\n}",
            "b",
        ),
        (
            "package a {\n  class C\n}\npackage b {\n  class C\n  note right : n\n}",
            "b",
        ),
        (
            "package a {\n  class C\n}\nclass C\nnote right of C : n",
            "",
        ),
    ] {
        let d = diagram(&format!("@startuml\n{body}\n@enduml\n"));
        let group = match on {
            "b" => &d.root.nodes[1].children,
            _ => &d.root,
        };
        assert_eq!(group.notes.len(), 1, "{body}");
        assert_eq!(group.nodes[group.notes[0].target].key, "C", "{body}");
    }
    let d = diagram(
        "@startuml\npackage a {\n  class C\n}\npackage b {\n  class C {\n    int y\n  }\n  note right of C::y\n    n\n  end note\n}\n@enduml\n",
    );
    assert_eq!(d.root.nodes[1].children.notes[0].member, Some(0));
    // Packages of one name in two packages are two.
    assert_eq!(
        read("package a {\n  package util {\n    class X\n  }\n}\npackage b {\n  package util {\n    class Y\n  }\n}").0,
        "a a/util a/util/X b b/util b/util/Y"
    );
    // A parent is made as its declaration is read: a later line finds it.
    assert_eq!(
        read("class Dog extends Animal\npackage zoo {\n  Animal --> Keeper\n}"),
        (
            "Animal Dog zoo zoo/Keeper".into(),
            "Animal>Dog Animal>zoo/Keeper".into()
        )
    );
    // A whole name is found through its packages, from where it is
    // written too; a box of no class's kind by its name.
    assert!(
        read("class a.C\nclass a.D\n(a.C, a.D) .. K")
            .0
            .contains("a/C")
    );
    let d = diagram("@startuml\npackage x {\n  class a.C\n  note right of a.C : n\n}\n@enduml\n");
    assert_eq!(d.root.nodes[0].children.nodes[0].children.notes.len(), 1);
    assert_eq!(read("class C\nnote \"x\" as a.N\na.N .. C").0, "C x");
    // A note without `of` is on the box the line before it made.
    let d = diagram(
        "@startuml\npackage P {\n  class X\n}\npackage Q {\n  class X\n}\npackage R {\n  B --> X\n  note right : n\n}\n@enduml\n",
    );
    let r = &d.root.nodes[2].children;
    assert_eq!(r.nodes[r.notes[0].target].key, "X");
    // A note named as a class of another package is another box; of
    // its own package, PlantUML refuses it.
    assert!(
        read("package p {\n  class N\n}\nclass A\nnote \"x\" as N\nN .. A")
            .0
            .contains("p/N")
    );
    let source = "@startuml\nclass N\nnote \"x\" as N\n@enduml\n";
    let (_, lines) = crate::source::body(source).unwrap();
    assert!(parse(&lines).unwrap_err().refused);
    // A whole name from the top where its first package stands there.
    assert_eq!(
        read("class a.C\npackage x {\n  package a {\n    class C\n  }\n  a.C --> D\n}").1,
        "a/C>x/D"
    );
    // A note named as a box a line made: PlantUML refuses it.
    let source = "@startuml\nclass A\nA --> N\nnote \"x\" as N\n@enduml\n";
    let (_, lines) = crate::source::body(source).unwrap();
    assert!(parse(&lines).unwrap_err().refused);
    // A note named as a box of another package, of any kind, is
    // another box, as PlantUML reads it.
    for source in [
        "package p {\n  note \"a\" as N\n}\nnote \"b\" as N",
        "package p {\n  note \"a\" as N\n}\npackage q {\n  note \"b\" as N\n}",
        "allowmixing\nactor N\npackage p {\n  note \"x\" as N\n}",
        "package p {\n  package N {\n    class A\n  }\n}\nnote \"x\" as N",
    ] {
        diagram(&format!("@startuml\n{source}\n@enduml\n"));
    }
    // A package's label is no first package of a whole name.
    assert_eq!(
        read("package \"a\" as P {\n  class X\n}\npackage x {\n  package a {\n    class C\n  }\n  a.C --> D\n}").1,
        "x/a/C>x/D"
    );
    // A note on a line knows the lines to notes as they are placed.
    let d = diagram(
        "@startuml\nclass A\nclass B\nA --> B : first\nnote \"x\" as N\npackage p {\n  class N\n  class C\n  C --> N : inner\n}\nnote on link : which\n@enduml\n",
    );
    let p = d.root.nodes.iter().find(|n| n.key == "p").unwrap();
    assert!(d.root.edges[0].note.is_none());
    assert!(p.children.edges[0].note.is_some());
    let d = diagram(
        "@startuml\nclass A\nA --> B : first\npackage p {\n  note \"x\" as N\n}\np.N .. A\nnote on link : which\n@enduml\n",
    );
    let first = d.root.edges.iter().find(|e| e.label.is_some()).unwrap();
    assert!(first.note.is_some());
    // An association class's pair is found from where it is written.
    let d = diagram(
        "@startuml\npackage a {\n  class A\n  class B\n}\npackage b {\n  class A\n  class B\n  (A, B) .. K\n}\n@enduml\n",
    );
    assert!(d.root.nodes[0].children.edges.is_empty());
    assert!(
        d.root.nodes[1]
            .children
            .nodes
            .iter()
            .any(|n| n.shape == Shape::Point)
    );
}

/// A class diagram as PlantUML tells it from a description diagram: a
/// class named like a keyword, a container's block of classes, and a
/// label in brackets leave it one, its names parting; a box in
/// brackets with spaces in its name makes it none.
#[test]
fn a_class_diagram_is_told_from_a_description_diagram() {
    let parted = |source: &str| {
        let d = diagram(&format!("@startuml\n{source}\n@enduml\n"));
        d.root.nodes.iter().any(|node| node.key == "a")
    };
    for source in [
        "class a.b.Node\nclass a.b.Edge\nNode --> Edge",
        "class a.b.C\nFile : name",
        "folder F {\n  class a.b.C\n}",
        "class a.b.C\nclass a.b.D\nC --> D : (optional)",
        "class a.b.C\nclass a.b.D\nC --> D : [guard]",
        "class a.b.C\nnote right of C : see (1)",
    ] {
        let d = diagram(&format!("@startuml\n{source}\n@enduml\n"));
        let found = |group: &Group| group.nodes.iter().any(|n| n.key == "a");
        let inside = d.root.nodes.iter().any(|n| found(&n.children));
        assert!(parted(source) || inside, "{source}");
    }
    for source in [
        "[Web Server] --> a.b.Api",
        "class a.b.C\nnode N",
        "a.b.C --> (Use the app)",
        ":Main Admin: --> a.b.C",
    ] {
        assert!(!parted(source), "{source}");
    }
    // `title : x` is a class's member here.
    let d = diagram("@startuml\ntitle : Hi\nA --> B : (optional)\n@enduml\n");
    assert!(d.root.nodes.iter().any(|node| node.key == "title"));
    // A quoted name with `::` is one name.
    let d = diagram("@startuml\n\"ns::Impl\" ..|> Api\n@enduml\n");
    assert!(d.root.nodes.iter().any(|node| node.key == "ns::Impl"));
    // A short name is found where its line stands, not later.
    let d = diagram("@startuml\nclass a.b.C\nD --> C\nclass C\n@enduml\n");
    let edge = &d.root.crossings[0];
    assert_eq!(edge.to.len(), 3, "{:?}", d.root.crossings);
    // `hide` by a package's name, not its label.
    let d = diagram(
        "@startuml\npackage \"My Pkg\" as mp {\n  class C\n  class D\n}\nhide mp.C\n@enduml\n",
    );
    let hidden: Vec<bool> = d.root.nodes[0]
        .children
        .nodes
        .iter()
        .map(|n| n.hidden)
        .collect();
    assert_eq!(hidden, [true, false]);
}

/// `note right of [Web Server]`: a note on a box written as a line
/// writes one, found by its name alone, as PlantUML finds it.
#[test]
fn a_note_on_a_box_as_a_line_writes_it() {
    fn notes(group: &Group) -> usize {
        group.notes.len()
            + group
                .nodes
                .iter()
                .map(|n| notes(&n.children))
                .sum::<usize>()
    }
    for source in [
        "[First Component]\nnote right of [First Component]\n  two\n  lines\nend note",
        "[A]\nnote right of [A]: words",
        "(Use it)\nnote right of (Use it) : words",
        ":Admin:\n[A]\nnote left of :Admin: #pink : words",
        "() \"Data Access\"\n[A]\nnote right of () \"Data Access\" : words",
        "interface I\n[A] - I\nnote right of () I : words",
        "[A] as a\nnote right of [a] : by its alias",
        "package P {\n  [In P]\n}\nnote bottom of [In P] : from outside",
    ] {
        let d = diagram(&format!("@startuml\n{source}\n@enduml\n"));
        assert_eq!(notes(&d.root), 1, "{source}");
    }
    // By its name alone: the words of a box named otherwise name
    // none, and neither does a name nothing has.
    for source in [
        "[A] as a\nnote right of [A] : words",
        "component \"Long name\" as c\nnote top of [Long name] : words",
        "[A]\nnote right of [B] : words",
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert!(
            !err.refused && err.reason.contains("is not an element"),
            "{source}: {err:?}"
        );
    }
    // A box not made by then, and in a class diagram a circle's
    // form: PlantUML errors.
    for source in [
        "note right of [A] : words\n[A]",
        "class A\nnote left of () A : words",
        "class A\nnote left of ()\"A\" : words",
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert!(
            !err.refused && err.reason.contains("is not an element"),
            "{source}: {err:?}"
        );
    }
    // In a description diagram a note's words start at the first
    // colon (`A::x : words`): left to PlantUML, which refuses it only
    // where the diagram holds a class; an interface, a circle or a
    // box that holds others alone make it a description diagram's.
    for source in [
        "[A]\nnote right of A::x : words",
        "interface I\nnote right of I::x : words",
        "() I\nnote right of I::x : words",
        "rectangle R {\n}\nnote right of R::x : words",
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert!(!err.refused, "{source}: {err:?}");
    }
    let err = declined("@startuml\nclass A {\n x\n}\nnote right of A::x : words\n@enduml\n");
    assert!(err.refused, "{err:?}");
    // Classes only lines made are no class diagram's own: left to
    // PlantUML. A line only a class diagram has makes it one, before
    // the note or after it: refused, as PlantUML refuses it.
    for (source, refused) in [
        ("A <|-- B\nnote right of A::x : words", false),
        ("A \"1\" *-- \"n\" B\nnote right of A::x : words", false),
        ("A <|-- B\nA : m()\nnote right of A::x : words", true),
        ("note right of A::x : words\nA <|-- B\nannotation N", true),
        ("A <|-- B\n<> D\nnote right of A::x : words", true),
        ("allowmixing\nA <|-- B\nnote right of A::x : words", true),
        // An actor or a use case of colons, an entity, a main frame
        // belong to a description diagram too.
        ("actor :User:\n[A]\nnote right of A::x : words", false),
        ("actor :User: as U\n[A]\nnote right of A::x : words", false),
        ("usecase :x:\n[A]\nnote right of A::x : words", false),
        ("node A\nentity E\nnote right of A::x : words", false),
        ("[A]\nmainframe : x\nnote right of A::x : words", false),
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert_eq!(err.refused, refused, "{source}: {err:?}");
    }
}

/// `cloud {`: a box of no name holds others in a description diagram;
/// no line names it, and it has no band over what it holds.
#[test]
fn a_box_without_a_name_holds_others() {
    let source = "@startuml\ncloud {\n  [A]\n}\ncloud #pink {\n  [B]\n}\n[A] --> [B]\n[C] --> cloud\n@enduml\n";
    let d = diagram(source);
    let unnamed: Vec<&Element> = d
        .root
        .nodes
        .iter()
        .filter(|n| crate::structure::unnamed(n))
        .collect();
    assert_eq!(unnamed.len(), 2);
    for node in &unnamed {
        assert!(node.composite && node.label.value.is_empty(), "{node:?}");
        assert_eq!(node.children.nodes.len(), 1);
    }
    assert!(unnamed[1].fill.is_some());
    // `cloud` at a line's end is a box of that name.
    assert!(
        d.root
            .nodes
            .iter()
            .any(|n| n.key == "cloud" && !n.composite)
    );
    // Its part is its kind.
    let svg = crate::render(source).unwrap();
    assert!(
        svg.contains("id=\"cloud\"") && svg.contains("id=\"cloud-2\""),
        "{svg}"
    );
    // As tall as what it holds and its room around it; a name adds
    // its band.
    // How high the picture is: the box alone, whatever draws it.
    let height = |source: &str| -> f32 {
        let svg = crate::render(source).unwrap();
        let at = svg.find("height=\"").unwrap() + 8;
        svg[at..at + svg[at..].find('"').unwrap()].parse().unwrap()
    };
    let bare = height("@startuml\nrectangle {\n  [X]\n}\n@enduml\n");
    let named = height("@startuml\nrectangle R {\n  [X]\n}\n@enduml\n");
    assert!(bare + 20.0 < named, "{bare} {named}");
    // One with a mark in its corner keeps the room the mark takes: a
    // component's icon, an artifact's fold.
    for kind in ["component", "artifact", "file"] {
        let marked = height(&format!("@startuml\n{kind} {{\n  [X]\n}}\n@enduml\n"));
        assert!(marked >= bare + 7.5, "{kind}: {marked} {bare}");
    }
    // It has no name to be folded by.
    use crate::fold::Folds;
    let at = d
        .root
        .nodes
        .iter()
        .position(crate::structure::unnamed)
        .unwrap();
    assert_eq!(d.root.key(at), "");
    // What PlantUML does not read so: no room before the brace, a
    // namespace, an agent, an archimate box, a link alone, a class
    // diagram's package, no brace; a stereotype, which it takes for
    // the box's name; two colors, a border's; a note without `of`
    // right after it; the character its key starts with, written.
    for source in [
        "cloud{\n [A]\n}",
        "namespace {\n [A]\n}",
        "agent {\n [A]\n}",
        "archimate {\n [A]\n}",
        "archimate #Business {\n [A]\n}",
        "cloud [[http://example.com]] {\n [A]\n}",
        "class K\npackage {\n class A\n}",
        "cloud\n[A]",
        "cloud <<big>> {\n [A]\n}",
        "cloud <<big>> #pink {\n [A]\n}",
        "cloud #red #blue {\n [A]\n}",
        "cloud ##red {\n [A]\n}",
        "[A]\ncloud {\n note right : words\n [B]\n}",
        "cloud {\n [A]\n}\n[\u{1}1] --> [A]",
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert!(!err.refused, "{source}: {err:?}");
    }
}

/// A note without `of` is on what was made last, as PlantUML counts
/// it: an element a line names first, not one a member line adds to;
/// after a note, on that note, which is not drawn yet.
#[test]
fn a_note_without_of_is_on_what_was_made_last() {
    let on = |source: &str| {
        let d = diagram(source);
        let note = d.root.notes.last().expect("a note");
        d.root.nodes[note.target].key.clone()
    };
    assert_eq!(
        on("@startuml\nclass A\nclass B\nA --> C\nnote left: x\n@enduml\n"),
        "C"
    );
    assert_eq!(
        on("@startuml\nclass A {\n  int x\n}\nclass B\nA : int y\nnote left: x\n@enduml\n"),
        "B"
    );
    let err =
        declined("@startuml\nclass A\nnote right of A\n  one\nend note\nnote left: two\n@enduml\n");
    assert!(err.reason.contains("a note on a note"), "{err:?}");
}

/// A note on a member stays on it when `hide` takes others away, and
/// is on its element when its member is hidden itself.
#[test]
fn a_note_on_a_member_outlasts_hide() {
    let d = diagram(
        "@startuml\nclass A {\n  int a\n  void start()\n  void stop()\n}\nnote right of A::start\n  on start\nend note\nnote left of A::a\n  on a\nend note\nhide fields\n@enduml\n",
    );
    let a = element(&d.root, "A");
    let members: Vec<Option<&str>> = d
        .root
        .notes
        .iter()
        .map(|n| {
            n.member.map(|m| match &a.members[m] {
                Member::Text { text, .. } => text.value.as_str(),
                _ => "",
            })
        })
        .collect();
    assert_eq!(members, [Some("void start()"), None]);
}

#[test]
fn classes_members_and_lines() {
    let diagram = diagram(
        "@startuml\nclass Product {\n  - id : int\n  {static} + count : int\n  --\n  + name() : String\n}\ninterface Sellable\nProduct <|-- Book\nSellable <|.. Book\nclass Shelf\nShelf *-- \"1\" Product : holds\n@enduml\n",
    );
    let product = element(&diagram.root, "Product");
    assert!(matches!(
        product.members[0],
        Member::Text {
            underline: false,
            slot: Slot::Attribute,
            ..
        }
    ));
    assert!(matches!(
        product.members[1],
        Member::Text {
            underline: true,
            ..
        }
    ));
    assert!(matches!(product.members[2], Member::Rule(_)));
    assert!(matches!(
        product.members[3],
        Member::Text {
            slot: Slot::Method,
            ..
        }
    ));
    assert_eq!(element(&diagram.root, "Sellable").shape, Shape::Interface);
    let extends = diagram
        .root
        .edges
        .iter()
        .find(|edge| edge.from_head == Head::Triangle && edge.dash == Dash::Solid)
        .unwrap();
    assert_eq!(diagram.root.nodes[extends.from].key, "Product");
    assert_eq!(diagram.root.nodes[extends.to].key, "Book");
    let owns = diagram
        .root
        .edges
        .iter()
        .find(|edge| edge.from_head == Head::DiamondFilled)
        .unwrap();
    assert_eq!(
        owns.to_card.as_ref().map(|text| text.value.as_str()),
        Some("1")
    );
    assert_eq!(
        owns.label.as_ref().map(|text| text.value.as_str()),
        Some("holds")
    );
}

#[test]
fn a_package_keeps_its_classes_and_a_line_can_leave_it() {
    let diagram = diagram(
        "@startuml\npackage shop {\n  class Book\n}\nclass Shelf\nShelf --> Book\n@enduml\n",
    );
    let package = element(&diagram.root, "shop");
    assert!(package.composite);
    assert_eq!(package.children.nodes[0].key, "Book");
    assert_eq!(diagram.root.crossings.len(), 1);
    assert_eq!(diagram.root.crossings[0].to, vec![0, 0]);
}

#[test]
fn aliases_colors_and_a_note() {
    let diagram = diagram(
        "@startuml\nclass \"Long name\" as L #pink\nusecase (Login) as UC\nactor :Clerk: as C\n[Web] as W\nnote right of L : here\n@enduml\n",
    );
    let long = element(&diagram.root, "L");
    assert_eq!(long.label.value, "Long name");
    assert_eq!(long.fill.as_deref(), Some("pink"));
    assert_eq!(element(&diagram.root, "UC").shape, Shape::UseCase);
    assert_eq!(element(&diagram.root, "UC").label.value, "Login");
    assert_eq!(element(&diagram.root, "C").shape, Shape::Actor);
    assert_eq!(element(&diagram.root, "W").shape, Shape::Component);
    assert_eq!(diagram.root.notes[0].side, Side::Right);
    assert_eq!(diagram.root.notes[0].target, 0);
}

/// A line's own style as PlantUML reads it: its width in its bracket
/// (`[#red,dashed,thickness=4]`), its color, dash, boldness and words'
/// color after its far end; a box's border `##[dashed]green` and
/// `#line.dashed:blue`, six digits without their `#` a color too.
/// A line's own style after its far end is one, as PlantUML takes
/// it: the arrow's color first, its first `line.…` in place of the
/// arrow's dash, boldness and width; bold before a width.
#[test]
fn a_lines_own_style_follows_plantumls_precedence() {
    let d = diagram(
        "@startuml\nclass A\nA -[#blue]-> B1 #line:red\nA -[bold,thickness=6]-> B2\nA -[thickness=4]-> B3 #line.dashed\nA ..> B4 #line.bold\nA --> B5 #red;line.dashed;line.bold\nA --> B6 #line.dashed;line.dotted\nA --> B7 #back:red\n@enduml\n",
    );
    let to = |key: &str| {
        let at = d.root.nodes.iter().position(|n| n.key == key).unwrap();
        d.root.edges.iter().find(|e| e.to == at).unwrap()
    };
    let look = |key: &str| {
        let e = to(key);
        (e.color.clone(), e.dash, e.bold, e.style.thickness)
    };
    assert_eq!(look("B1"), (Some("#blue".into()), Dash::Solid, false, None));
    assert_eq!(look("B2"), (None, Dash::Solid, true, Some(6.0)));
    // The bracket word by word: a dash after a width drops it, one
    // before keeps it.
    let d3 = diagram(
        "@startuml\nclass A\nA -[thickness=4,dashed]-> C1\nA -[dashed,bold]-> C2\nA -[bold,dashed]-> C3\nA -[dashed,plain]-> C4\n@enduml\n",
    );
    let e = |key: &str| {
        let at = d3.root.nodes.iter().position(|n| n.key == key).unwrap();
        let e = d3.root.edges.iter().find(|e| e.to == at).unwrap();
        (e.dash, e.bold, e.style.thickness)
    };
    assert_eq!(e("C1"), (Dash::Dashed, false, None));
    assert_eq!(e("C2"), (Dash::Solid, true, None));
    assert_eq!(e("C3"), (Dash::Dashed, false, None));
    assert_eq!(e("C4"), (Dash::Dashed, false, None));
    assert!(declined("@startuml\nclass A\nA -[thickness= 3]-> B\n@enduml\n").refused);
    assert!(declined("@startuml\nclass A\nA -[thickness=+4]-> B\n@enduml\n").refused);
    assert_eq!(look("B3"), (None, Dash::Dashed, false, Some(1.0)));
    assert_eq!(look("B4"), (None, Dash::Solid, true, None));
    assert_eq!(look("B5").1, Dash::Dashed);
    assert!(!look("B5").2);
    assert_eq!(look("B6").1, Dash::Dashed);
    assert_eq!(look("B7").0, None);
    // A dash before dots before boldness, whatever their order; a color
    // alone before a `back:`.
    let d2 = diagram(
        "@startuml\nclass A\nA --> B1 #line.bold;line.dashed\nA --> B2 #line.bold;line.dotted\nA --> B3 #red;back:green\n@enduml\n",
    );
    let edge = |key: &str| {
        let at = d2.root.nodes.iter().position(|n| n.key == key).unwrap();
        d2.root.edges.iter().find(|e| e.to == at).unwrap().clone()
    };
    assert_eq!((edge("B1").dash, edge("B1").bold), (Dash::Dashed, false));
    assert_eq!((edge("B2").dash, edge("B2").bold), (Dash::Dotted, false));
    assert_eq!(edge("B3").color.as_deref(), Some("red"));
    // Any whole width, as PlantUML draws it.
    let svg = crate::render("@startuml\nclass A\nA -[thickness=300]-> B\n@enduml\n").unwrap();
    assert!(svg.contains("stroke-width=\"300\""), "{svg}");
    // Bold before a width, as drawn.
    let svg = crate::render("@startuml\nclass A\nA -[bold,thickness=6]-> B\n@enduml\n").unwrap();
    assert!(!svg.contains("stroke-width=\"6\""), "{svg}");
    // Not on a line to a note, nor beside an association's pair.
    let d = diagram(
        "@startuml\nclass C\nclass D\n(C, D) .. K #line:green\nnote \"n\" as N\nN .. C #blue\n@enduml\n",
    );
    let all = |group: &Group| group.edges.iter().all(|e| e.color.is_none());
    assert!(all(&d.root));
    // What PlantUML refuses.
    for line in ["A --> B ##red", "A -[thickness=2.5]-> B"] {
        let err = declined(&format!("@startuml\nclass A\n{line}\n@enduml\n"));
        assert!(err.refused, "{line}: {err:?}");
    }
    // Its words' color is the label's alone.
    let svg = crate::render("@startuml\nclass A\nA \"1\" --> \"2\" B #text:red : lbl\n@enduml\n")
        .unwrap();
    assert_eq!(svg.matches("fill=\"#FF0000\"").count(), 1, "{svg}");
}

/// A floating note's colors after its alias are its own, and a line
/// to a member by its quoted words is refused, as PlantUML does.
#[test]
fn a_notes_alias_leaves_its_colors() {
    let d = diagram(
        "@startuml\nclass A\nnote \"n\" as N #pink\nA .. N\nnote as M #lightblue\n  m\nend note\n@enduml\n",
    );
    let note = |key: &str| d.root.nodes.iter().find(|n| n.key == key).unwrap();
    assert_eq!(note("N").fill.as_deref(), Some("pink"));
    assert_eq!(note("M").fill.as_deref(), Some("lightblue"));
    assert_eq!(d.root.nodes.len(), 3);
    let err = declined("@startuml\nclass Foo {\n  ab\n}\nFoo::\"ab\" --> Bar\n@enduml\n");
    assert!(err.refused, "{err:?}");
    // At the far end PlantUML reads it as it does.
    let err = declined("@startuml\nclass Foo {\n  ab\n}\nBar --> Foo::\"ab\"\n@enduml\n");
    assert!(!err.refused, "{err:?}");
    // A note's color is one, or a gradient.
    let err = declined("@startuml\nnote \"x\" as X #pink;line:red\n@enduml\n");
    assert!(err.refused, "{err:?}");
}

#[test]
fn lines_and_borders_take_styles_of_their_own() {
    let d = diagram(
        "@startuml\nclass A\nA -[#red,dashed,thickness=4]-> B\nA --> C #green;line.dotted;text:green : c\n@enduml\n",
    );
    let (b, c) = (&d.root.edges[0], &d.root.edges[1]);
    assert_eq!(
        (b.color.as_deref(), b.dash, b.style.thickness),
        (Some("#red"), Dash::Dashed, Some(4.0))
    );
    assert_eq!(
        (c.color.as_deref(), c.dash, c.style.text.as_deref()),
        (Some("green"), Dash::Dotted, Some("green"))
    );
    assert_eq!(c.label.as_ref().unwrap().value, "c");
    let d = diagram(
        "@startuml\nclass A #pink ##[dashed]green\nclass B #line.dotted:blue\nclass F #back:red;line:00FFFF\n@enduml\n",
    );
    let [a, b, f] = [&d.root.nodes[0], &d.root.nodes[1], &d.root.nodes[2]];
    assert_eq!(
        (a.line_color.as_deref(), a.border_dash.is_some()),
        (Some("green"), true)
    );
    assert_eq!(
        (b.line_color.as_deref(), b.border_dash.is_some()),
        (Some("blue"), true)
    );
    assert_eq!(f.line_color.as_deref(), Some("00FFFF"));
    // Drawn: the line that wide, its head drawn in that width, its
    // words in their color.
    let svg = crate::render("@startuml\nclass A\nA -[thickness=8]-> B : wide\nA --> C #line:red;text:red : red\n@enduml\n").unwrap();
    assert!(svg.contains("stroke-width=\"8\""), "{svg}");
    let red = &svg[..svg.find(">red<").unwrap()];
    assert!(
        red[red.rfind("<tspan").unwrap()..].contains("fill=\"#FF0000\""),
        "{svg}"
    );
    assert!(
        svg.matches("stroke-width=\"8\"").count() >= 2,
        "a wide line's head is drawn in its width: {svg}"
    );
}

/// PlantUML's other marks at a line's ends: a square, a cross, a
/// crow's foot, a circle with a cross, a caret; a letter right after
/// a name is the name's.
#[test]
fn a_line_ends_in_any_of_plantumls_marks() {
    let d = diagram(
        "@startuml\nA #-- B\nC x-- D\nE }-- F\nG +-- H\nI ^-- J\nK --# L\nM --{ N\nO --x P\nQ --+ R\nS --^ T\nDino--> U\n@enduml\n",
    );
    let heads = |from: &str| {
        let at = d.root.nodes.iter().position(|n| n.key == from).unwrap();
        let edge = d.root.edges.iter().find(|e| e.from == at).unwrap();
        (edge.from_head, edge.to_head)
    };
    assert_eq!(heads("A"), (Head::Square, Head::None));
    assert_eq!(heads("C"), (Head::Cross, Head::None));
    assert_eq!(heads("E"), (Head::Crowfoot, Head::None));
    assert_eq!(heads("G"), (Head::CirclePlus, Head::None));
    assert_eq!(heads("I"), (Head::Caret, Head::None));
    assert_eq!(heads("K"), (Head::None, Head::Square));
    assert_eq!(heads("M"), (Head::None, Head::Crowfoot));
    assert_eq!(heads("O"), (Head::None, Head::Cross));
    assert_eq!(heads("Q"), (Head::None, Head::CirclePlus));
    assert_eq!(heads("S"), (Head::None, Head::Caret));
    assert_eq!(heads("Dino"), (Head::None, Head::Arrow));
    // Drawn: the square on the border in the paper's color, the circle
    // with its cross.
    let svg = crate::render("@startuml\nclass A\nA #-- B\nA +-- C\n@enduml\n").unwrap();
    assert!(svg.matches("fill=\"#FFFFFF\"").count() >= 2, "{svg}");
}

/// `circle` and `()` are a circle in a class diagram too, `diamond`
/// and `<>` the diamond the lines of an association of several meet.
#[test]
fn circles_and_diamonds_in_a_class_diagram() {
    let d = diagram(
        "@startuml\nclass A\ncircle C1\n() C2\ndiamond D1\n<> D2\nA -- C1\nA -- D1\nD2 - \"to\" A\n@enduml\n",
    );
    let shape = |key: &str| d.root.nodes.iter().find(|n| n.key == key).unwrap().shape;
    assert_eq!(shape("C1"), Shape::Lollipop);
    assert_eq!(shape("C2"), Shape::Lollipop);
    assert_eq!(shape("D1"), Shape::Diamond);
    assert_eq!(shape("D2"), Shape::Diamond);
    assert_eq!(d.root.edges.len(), 3);
    // A circle beside it makes no component diagram: an interface
    // keeps its box, `stereotype` is a class with its own circle.
    let d = diagram("@startuml\ncircle C\ninterface I\nstereotype S\n@enduml\n");
    let node = |key: &str| d.root.nodes.iter().find(|n| n.key == key).unwrap();
    assert_eq!(node("I").shape, Shape::Interface);
    assert_eq!(
        node("S").spot.as_ref().map(|s| s.kind),
        Some(SpotKind::Stereotype)
    );
    // A diamond takes no color but its style's; a circle shows no
    // members; what PlantUML refuses.
    let d = diagram("@startuml\nclass A\ndiamond D #pink\ncircle C\nC : field\nA -- D\n@enduml\n");
    assert_eq!(node_of(&d, "D").fill, None);
    assert!(node_of(&d, "C").members.is_empty());
    for source in [
        "class A\n<> E #pink",
        "class A\n<> \"E e\" as E",
        "[A] --> B\ndiamond D",
        "class A\nA -- X\ncircle X",
        // `<> D` is refused where a `D` stands anywhere, by its name;
        // a label `D` or a note's words are none (below).
        "package p1 {\n  A -- D\n}\npackage p2 {\n  <> D\n}",
        "package p1 {\n  class D\n}\npackage p2 {\n  <> D\n}",
        "A -- D\npackage p {\n  <> D\n}",
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert!(err.refused, "{source}: {err:?}");
    }
    diagram("@startuml\nclass \"D\" as X\n<> D\nnote \"Hello\" as N\n<> Hello\n@enduml\n");
    // The diamond's own style.
    let svg = crate::render("@startuml\n<style>\ndiamond {\n  BackgroundColor #ff0000\n}\n</style>\nclass A\ndiamond D\nA -- D\n@enduml\n").unwrap();
    assert!(svg.contains("fill=\"#FF0000\""), "{svg}");
    // An `o` a name goes on from is the name's.
    let d = diagram("@startuml\nclass A\nA --oval\n@enduml\n");
    assert!(d.root.nodes.iter().any(|n| n.key == "oval"));
    // The diamond has no name drawn, as PlantUML draws it.
    let svg = crate::render("@startuml\nclass A\ndiamond Hub\nA -- Hub\n@enduml\n").unwrap();
    assert!(!svg.contains(">Hub<"), "{svg}");
}

fn node_of<'a>(d: &'a Diagram, key: &str) -> &'a Element {
    d.root.nodes.iter().find(|n| n.key == key).unwrap()
}

/// What the review of the stereotype kind, the `$` names and the
/// diamonds found, read as PlantUML reads it.
#[test]
fn stereotypes_diamonds_and_dollars_as_plantuml_reads_them() {
    // `hide stereotype members` hides the members of that kind;
    // `remove stereotype` removes nothing.
    let d = diagram("@startuml\nstereotype S {\n  f\n}\nhide stereotype members\n@enduml\n");
    assert!(node_of(&d, "S").members.is_empty());
    let d = diagram("@startuml\nstereotype S {\n  f\n}\nclass C\nremove stereotype\n@enduml\n");
    assert!(!node_of(&d, "S").hidden && !node_of(&d, "S").members.is_empty());
    // Beside a rectangle an interface is a circle.
    let d = diagram("@startuml\nrectangle R\n() I\ninterface J\nR -- I\nR -- J\n@enduml\n");
    assert_eq!(node_of(&d, "J").shape, Shape::Lollipop);
    // `<>D` is a diamond; what PlantUML refuses.
    let d = diagram("@startuml\nclass A\n<>D\nA -- D\n@enduml\n");
    assert_eq!(node_of(&d, "D").shape, Shape::Diamond);
    for source in [
        "class A\n<> \"D\"",
        "class $C1 as A",
        "class C2 #pink $t",
        "[A] - I\n() I",
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert!(err.refused, "{source}: {err:?}");
    }
    // A skinparam does not reach a diamond, as in PlantUML.
    let svg = crate::render("@startuml\nskinparam diamondBackgroundColor #ff0000\nclass A\ndiamond D\nA -- D\n@enduml\n").unwrap();
    assert!(!svg.contains("#FF0000"), "{svg}");
}

/// A class's visibility before any kind of class, with a space too,
/// and on a class declared before; `{field}` and `{method}` say what
/// one member is.
#[test]
fn visibility_before_a_class_and_a_members_kind() {
    let d = diagram(
        "@startuml\nclass Alpha\n-class Alpha\n~protocol Pro\n- class Spaced\n-class Tagged $t\n@enduml\n",
    );
    assert_eq!(node_of(&d, "Alpha").visibility, Some('-'));
    assert_eq!(node_of(&d, "Pro").visibility, Some('~'));
    assert_eq!(node_of(&d, "Spaced").visibility, Some('-'));
    assert_eq!(node_of(&d, "Tagged").visibility, Some('-'));
    // The last declaration says the mark; a line or a member line
    // keeps it.
    let d = diagram(
        "@startuml\n-class Beta\nclass Beta\n-class Gamma\nGamma --> Beta\nGamma : +x\n@enduml\n",
    );
    assert_eq!(node_of(&d, "Beta").visibility, None);
    assert_eq!(node_of(&d, "Gamma").visibility, Some('-'));
    // `...` is words, `..` and `....` rules.
    let d = diagram("@startuml\nclass A {\n  ..\n  ...\n  ....\n}\n@enduml\n");
    let rules: Vec<bool> = node_of(&d, "A")
        .members
        .iter()
        .map(|m| matches!(m, Member::Rule(_)))
        .collect();
    assert_eq!(rules, [true, false, true]);
    let d = diagram(
        "@startuml\nclass A {\n  {method} -meth\n  -after\n  {field} +notmethod()\n}\n@enduml\n",
    );
    let slots: Vec<Slot> = node_of(&d, "A")
        .members
        .iter()
        .filter_map(|m| match m {
            Member::Text { slot, .. } => Some(*slot),
            _ => None,
        })
        .collect();
    assert_eq!(slots, [Slot::Method, Slot::Attribute, Slot::Attribute]);
    // A circle of a name a line of another package named is another.
    diagram("@startuml\npackage p1 {\n  class A\n  A -- I\n}\npackage p2 {\n  () I\n}\n@enduml\n");
    // `hide private members` keeps a separator's title.
    let d = diagram(
        "@startuml\nclass A {\n  -secret\n  -- section --\n  +open\n}\nhide private members\n@enduml\n",
    );
    assert_eq!(node_of(&d, "A").members.len(), 2);
}

/// `foo -() bar`, `bar ()- foo`: in a class diagram each line makes
/// a circle of its own, named as written, apart from a class `bar`;
/// in a component diagram the circle is the name's. A line from one
/// `()` to another is refused, as PlantUML refuses it.
#[test]
fn a_circle_beside_a_lines_end() {
    let circles = |source: &str| {
        let d = diagram(&format!("@startuml\n{source}\n@enduml\n"));
        d.root
            .nodes
            .iter()
            .filter(|n| n.shape == Shape::Lollipop)
            .map(|n| n.label.value.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(circles("class foo\nbar ()- foo"), ["bar"]);
    assert_eq!(
        circles("class foo\nfoo -() bar\nfoo -() bar"),
        ["bar", "bar"]
    );
    assert_eq!(circles("class foo\nclass bar\nfoo -() bar"), ["bar"]);
    assert_eq!(circles("[A] -() B\n[A] -() B"), ["B"]);
    // Left to PlantUML, which may read the file as another diagram.
    let err = declined("@startuml\nclass foo\nfoo ()-() bar\n@enduml\n");
    assert!(!err.refused, "{err:?}");
    // Keys by what they join, a second with `-2`; a quoted name keeps
    // its quotes.
    let d = diagram("@startuml\nclass foo\nfoo -() bar\nfoo -() bar\nfoo -() \"a b\"\n@enduml\n");
    let keys: Vec<(&str, &str)> = d
        .root
        .nodes
        .iter()
        .filter(|n| n.shape == Shape::Lollipop)
        .map(|n| (n.key.as_str(), n.label.value.as_str()))
        .collect();
    assert_eq!(
        keys,
        [
            ("foo()bar", "bar"),
            ("foo()bar-2", "bar"),
            ("foo()a b", "\"a b\"")
        ]
    );
    // Left to PlantUML, which refuses them in a class diagram and may
    // read the file as another: at a member, with a direction or a
    // style, from a class not known by then.
    for source in [
        "class Foo {\n  x\n}\nFoo::x -() bar",
        "class foo\nfoo -up-() x",
        "class foo\nfoo -[#red]-() x",
        "class foo\nfoo -[dashed]-() x",
        "class foo\nfoo -() bar #red",
        "class foo\nbar -() baz",
        "class foo\nfoo -() bar\nbar -() x",
        "class \"Long\" as L\n\"Long\" -() x",
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert!(!err.refused, "{source}: {err:?}");
    }
    // Where its class's name puts it, as PlantUML makes it: a whole
    // name in the class's package, from wherever the line is written;
    // a short one where the line stands.
    fn circle_in(group: &Group, package: Option<&str>) -> bool {
        let held = |group: &Group| group.nodes.iter().any(|n| n.shape == Shape::Lollipop);
        match package {
            None => held(group),
            Some(key) => group
                .nodes
                .iter()
                .find(|n| n.key == key)
                .is_some_and(|n| held(&n.children)),
        }
    }
    for (source, package) in [
        ("package N {\n  class B\n}\nN.B -() c", Some("N")),
        ("package N {\n  class B\n  B -() c\n}", Some("N")),
        (
            "package N {\n  class B\n}\npackage M {\n  N.B -() c\n}",
            Some("N"),
        ),
        ("package N {\n  class B\n}\nB -() c", None),
        (
            "set separator none\npackage N {\n  class B\n}\nB -() c",
            None,
        ),
        (
            "package N {\n  class B\n}\npackage M {\n  B -() c\n}",
            Some("M"),
        ),
        ("class B\npackage M {\n  B -() c\n}", Some("M")),
    ] {
        let d = diagram(&format!("@startuml\n{source}\n@enduml\n"));
        assert!(circle_in(&d.root, package), "{source}: {package:?}");
    }
    // A line before it made the class; one in a package by its path, a
    // `::` in a whole name.
    for source in [
        "class foo\nfoo --> baz\nbaz -() x",
        "package N {\n  class B\n}\nN.B -() c",
        "class \"A::B\"\n\"A::B\" -() x",
    ] {
        diagram(&format!("@startuml\n{source}\n@enduml\n"));
    }
    // In a component diagram `()` stands before the name alone.
    let err = declined("@startuml\n[comp]\nI2 ()- comp\n@enduml\n");
    assert!(!err.refused, "{err:?}");
    // Its part by its key, apart from the class lines and interfaces of
    // its name, a second of it with `-2`; `hide bar` hides the class
    // alone.
    let svg = crate::render(
        "@startuml\nclass foo\nclass bar\nfoo -() bar\nfoo -() bar\nfoo --> bar\n@enduml\n",
    )
    .unwrap();
    for id in [
        "circle-foo_28__29_bar",
        "circle-foo_28__29_bar_2d_2",
        "link-foo-foo_28__29_bar",
        "link-foo-bar",
    ] {
        assert!(svg.contains(&format!("id=\"{id}\"")), "{id}: {svg}");
    }
    let svg =
        crate::render("@startuml\nclass foo\nclass bar\nfoo -() bar\nhide bar\n@enduml\n").unwrap();
    assert!(
        !svg.contains("class-bar") && svg.contains("circle-foo"),
        "{svg}"
    );
    // Its name on the side no line within the rank takes.
    let svg = crate::render("@startuml\nclass foo\nbar ()- foo\n@enduml\n").unwrap();
    let x = |word: &str| -> f32 {
        let at = svg.find(&format!(">{word}</tspan>")).unwrap();
        let tspan = &svg[svg[..at].rfind("<tspan").unwrap()..at];
        let start = tspan.find(" x=\"").unwrap() + 4;
        tspan[start..].split('"').next().unwrap().parse().unwrap()
    };
    assert!(x("bar") < x("foo"), "{svg}");
}

/// `json name { … }`: data among the boxes, a box of its own with its
/// value; a line may reach it.
#[test]
fn data_among_the_boxes() {
    let d = diagram(
        "@startuml\nclass A\njson J {\n  \"fruit\": \"Apple\",\n  \"color\": [\"Red\", {\"x\": 1}]\n}\nA --> J\n@enduml\n",
    );
    let j = node_of(&d, "J");
    assert!(j.data.as_deref().is_some_and(|data| data.contains("Apple")));
    assert_eq!(d.root.edges.len(), 1);
    let svg = crate::render(
        "@startuml\nclass A\njson J {\n  \"fruit\": \"Apple\"\n}\nA --> J\n@enduml\n",
    )
    .unwrap();
    assert!(
        svg.contains("id=\"json-J\"") && svg.contains(">Apple<"),
        "{svg}"
    );
    for source in [
        "json {",
        "json J K {",
        "json J {\n  \"a\": 1",
        // A name of other than words and dots, or under a class.
        "json J<T> {\n}",
        "json <<J>> {\n}",
        "json a..b {\n}",
        "json A.K {\n}",
        // Its last `}` alone on its line; no member; a name a line took.
        "json J {\n  \"a\": 1 }",
        "json J {\n  \"a\": 1\n}\nJ : extra",
        "A --> J\njson J {\n}",
    ] {
        declined(&format!("@startuml\nclass A\n{source}\n@enduml\n"));
    }
    // Under `set separator ::` a name with it is parted, as PlantUML
    // parts it: left to it. A `~` in a name is written out.
    declined("@startuml\nset separator ::\n[A]\njson a::b {\n  \"a\": 1\n}\n@enduml\n");
    let d = diagram("@startuml\nclass A\njson J~K {\n  \"a\": 1\n}\n@enduml\n");
    let tilde = d.root.nodes.iter().find(|n| n.key == "J~K").unwrap();
    assert_eq!(tilde.label.value, "J~~K");
    // A name of no dot whole, as PlantUML takes it.
    for name in ["J-K", "$J", "a::b", "f()", "J*"] {
        let d = diagram(&format!(
            "@startuml\nclass A\njson {name} {{\n  \"a\": 1\n}}\n@enduml\n"
        ));
        assert!(
            d.root
                .nodes
                .iter()
                .any(|n| n.key == name && n.data.is_some()),
            "{name}: {d:?}"
        );
    }
    // What one kind of diagram's style gives its boxes data takes
    // not; what a style gives every box it does, its cells' words too.
    let scoped = crate::render(
        "@startuml\n<style>\ncomponentDiagram {\n  element {\n    BackGroundColor pink\n  }\n}\n</style>\n[C]\njson J {\n  \"a\": 1\n}\n@enduml\n",
    )
    .unwrap();
    let table = &scoped[scoped.find("id=\"json-J\"").unwrap()..];
    assert!(
        !table[..table.find("</g>").unwrap()].contains("#FFC0CB"),
        "{scoped}"
    );
    let every = crate::render(
        "@startuml\n<style>\nelement {\n  FontColor blue\n}\n</style>\njson J {\n  \"a\": 1\n}\n@enduml\n",
    )
    .unwrap();
    // The name, the key and the value.
    assert!(every.matches("#0000FF").count() >= 3, "{every}");
    // A dotted name in its package; no rectangle's skinparam.
    let d = diagram("@startuml\nclass J.L\njson J.K {\n  \"a\": 1\n}\n@enduml\n");
    let package = d.root.nodes.iter().find(|n| n.key == "J").unwrap();
    assert!(package.children.nodes.iter().any(|n| n.data.is_some()));
    let svg = crate::render(
        "@startuml\nskinparam rectangleBackgroundColor pink\njson J {\n  \"a\": 1\n}\n@enduml\n",
    )
    .unwrap();
    assert!(!svg.contains("#FFC0CB"), "{svg}");
    // In gray under `monochrome`, its table as its box.
    let svg = crate::render(
        "@startuml\nskinparam monochrome true\nclass A\njson J {\n  \"a\": 1\n}\n@enduml\n",
    )
    .unwrap();
    assert!(svg.matches("fill=\"#F1F1F1\"").count() >= 2, "{svg}");
    // What every box takes it takes too, as in PlantUML: the default
    // font, a style's `element` and `root`.
    let svg = crate::render(
        "@startuml\nskinparam defaultFontColor blue\nskinparam defaultFontSize 18\njson J {\n  \"a\": 1\n}\n@enduml\n",
    )
    .unwrap();
    assert!(
        svg.contains("font-size=\"18\"") && svg.contains("#0000FF") && !svg.contains("#000000"),
        "{svg}"
    );
    let svg = crate::render(
        "@startuml\n<style>\nelement {\n  BackGroundColor pink\n  LineColor red\n  FontColor blue\n}\n</style>\njson J {\n  \"a\": 1\n}\n@enduml\n",
    )
    .unwrap();
    assert!(
        svg.contains("#FFC0CB") && svg.contains("#FF0000") && svg.contains("#0000FF"),
        "{svg}"
    );
    let svg = crate::render(
        "@startuml\n<style>\nrectangle {\n  BackGroundColor pink\n}\n</style>\njson J {\n  \"a\": 1\n}\n@enduml\n",
    )
    .unwrap();
    assert!(!svg.contains("#FFC0CB"), "{svg}");
    // A class of that label, where names are the diagram's, stays a
    // class beside it in PlantUML: left to it.
    let err = declined(
        "@startuml\nset separator none\nclass \"J\" as c {\n +field\n}\njson J {\n  \"a\": 1\n}\n@enduml\n",
    );
    assert!(
        !err.refused && err.reason.contains("declared already"),
        "{err:?}"
    );
    // A name a line took in a description diagram is taken too.
    let err =
        crate::render("@startuml\n[C] --> J\njson J {\n  \"a\": 1\n}\n@enduml\n").unwrap_err();
    assert!(
        !err.refused && err.reason.contains("declared already"),
        "{err:?}"
    );
}

/// `page 2x2` and the pages' skinparams change nothing Omaspec draws,
/// as they change nothing in PlantUML's SVG; a page without its count
/// is no such line.
#[test]
fn pages_draw_the_whole_diagram() {
    for source in [
        "class A\npage 2x2\nskinparam pageMargin 10\nskinparam pageExternalColor gray\nskinparam pageBorderColor black",
        "class A\npage 2 x 3",
        "[A] --> [B]\npage 1x2",
    ] {
        diagram(&format!("@startuml\n{source}\n@enduml\n"));
    }
    assert!([pages("page 2x"), pages("page x2"), pages("pages 2x2")] == [None; 3]);
    for source in ["page 0x0", "page 1x0", "page 2147483648x1"] {
        let err = declined(&format!("@startuml\nclass A\n{source}\n@enduml\n"));
        assert!(err.refused, "{source}: {err:?}");
    }
}

/// A qualifier beside a line's end (`Shop [customerId: long] -->`, `-->
/// [key] Map`), its colon no label's and where its words start kept;
/// a component's name in brackets is no qualifier.
#[test]
fn qualifiers_beside_a_lines_ends() {
    let source = "@startuml\nclass Shop\nclass Customer\nShop [customerId: long] --> \"1\" [id] Customer : buys\n@enduml\n";
    let d = diagram(source);
    let edge = &d.root.edges[0];
    let [from, to] = &edge.qualifiers;
    let (from, to) = (from.as_ref().unwrap(), to.as_ref().unwrap());
    assert_eq!(
        (from.value.as_str(), to.value.as_str()),
        ("customerId: long", "id")
    );
    let line = source.lines().nth(3).unwrap();
    assert_eq!(&line[from.col.unwrap()..][..10], "customerId");
    assert_eq!(&line[to.col.unwrap()..][..2], "id");
    assert_eq!(edge.label.as_ref().map(|l| l.value.as_str()), Some("buys"));
    assert_eq!(edge.to_card.as_ref().map(|c| c.value.as_str()), Some("1"));
    let d = diagram("@startuml\n[Web] --> [DB]\n@enduml\n");
    assert_eq!(d.root.edges[0].qualifiers, [None, None]);
    // The words a click finds are the qualifier's, not a multiplicity
    // of the same words.
    let tied = "@startuml\nclass A\nA --> \"id\" [id] B\nA [x] \"x\" --> C\n@enduml\n";
    let d = diagram(tied);
    let lines: Vec<&str> = tied.lines().collect();
    let to = d.root.edges[0].qualifiers[1].as_ref().unwrap();
    assert_eq!(&lines[2][to.col.unwrap() - 1..][..3], "[id");
    let from = d.root.edges[1].qualifiers[0].as_ref().unwrap();
    assert_eq!(&lines[3][from.col.unwrap() - 1..][..2], "[x");
    // After `-->` a qualifier makes no description diagram; one with
    // an arrow's marks in it is its words.
    let d = diagram("@startuml\ninterface I\nMap --> [key] I\nShop [x-coord] --> I\n@enduml\n");
    assert!(
        d.root
            .nodes
            .iter()
            .any(|n| n.key == "I" && n.shape == Shape::Interface)
    );
    assert_eq!(
        d.root.edges[1].qualifiers[0]
            .as_ref()
            .map(|q| q.value.as_str()),
        Some("x-coord")
    );
    // Where PlantUML reads none: refused in a description diagram and
    // beside a circle; left to it out of its places, and where the
    // layout keeps no room.
    for source in [
        "[A] [k] --> [B]",
        "class A\nA [k] --() I",
        "class A\nA [k]--> B",
        "class A\nA -->[k] B",
        "class A\nA [] --> B",
        "class A\nA [ ] --> B",
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert!(!err.refused, "{source}: {err:?}");
    }
    // A multiplicity between the qualifier and the arrow.
    diagram("@startuml\nclass A\nclass B\nA [k] \"1\"--> B\n@enduml\n");
    for source in [
        "class Shop\nShop \"0..*\" [q] --> C",
        "class Shop\nShop --> [id] \"1\" C",
        "class A\nA [k] --> A",
        "class A\npackage P {\n  class B\n}\nA [k] --> B",
        "class A\npackage P {\n  class B\n}\nA [k] --> P",
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml\n"));
        assert!(!err.refused, "{source}: {err:?}");
    }
    let d = diagram("@startuml\nclass Shop\nclass \"[id]Customer\" as C\nShop --> C\n@enduml\n");
    assert_eq!(d.root.edges[0].qualifiers, [None, None]);
    // A box with a qualified line meets all its lines at its sides.
    let d = diagram(
        "@startuml\nclass A {\n  x\n  z\n}\nclass B\nclass C\nA::x [k] --> B\nA::z --> C\n@enduml\n",
    );
    assert!(d.root.edges.iter().all(|e| e.members == [None, None]));
    // Drawn: a box with the words on the border, the line on its far
    // side.
    let svg = crate::render(source).unwrap();
    assert!(svg.contains(">customerId: long</tspan>"), "{svg}");
}

/// An arrow's direction in short (`-r->`, `-do->`, `.le.>`), as
/// PlantUML reads it; a name right after an arrow is a name (`A-->D`),
/// and a bracket's words no direction (`-[#red]->`).
#[test]
fn short_directions_of_an_arrow() {
    let d = diagram(
        "@startuml\nclass A\nA -r-> B\nA -do-> C\nA .le.> E\nA -[#red]-> F\nA-->D\n@enduml\n",
    );
    let level = |key: &str| {
        let at = d.root.nodes.iter().position(|n| n.key == key).unwrap();
        d.root
            .edges
            .iter()
            .find(|e| e.to == at || e.from == at)
            .unwrap()
            .level
    };
    assert_eq!(level("B"), Some(true));
    assert_eq!(level("C"), None);
    assert_eq!(level("E"), Some(false));
    assert_eq!(level("F"), None);
    assert_eq!(level("D"), None);
    // Before a head, a bracket or a name to come; after the head a
    // name's (`A-->d.Foo` is `Foo` in `d`).
    let d = diagram(
        "@startuml\nclass A\nA -r[#red]-> B\nA -[#red]l-> C\nA --d E\nA -r> F\nA-->d.Foo\n@enduml\n",
    );
    let level = |key: &str| {
        let at = d.root.nodes.iter().position(|n| n.key == key).unwrap();
        d.root
            .edges
            .iter()
            .find(|e| e.to == at || e.from == at)
            .unwrap()
            .level
    };
    assert_eq!(level("B"), Some(true));
    assert_eq!(level("C"), Some(false));
    assert_eq!(level("E"), None);
    assert_eq!(level("F"), Some(true));
    assert!(
        d.root.nodes.iter().any(|n| n.key == "d" && n.composite),
        "{:?}",
        d.root.nodes.iter().map(|n| &n.key).collect::<Vec<_>>()
    );
    // In a description diagram a short direction stands in a whole
    // arrow (`-r->`), as PlantUML reads it; `-r>` it refuses there. A
    // far end right after the head is no bracket of the arrow's.
    let d = diagram(
        "@startuml\n[A] -r-> [B]\n[A] -->[C]\n[A]-->[D]\n[A] --[E]\n[A] -[#red]-[F]\n[A] <--[G]\n[A] --o[H]\n@enduml\n",
    );
    assert_eq!(d.root.edges.len() + d.root.crossings.len(), 7);
    // An arrow's bracket right before its head is the arrow's.
    let d = diagram(
        "@startuml\nclass A\nA -[#red]|> B\nA -[#red]o C\nA --[#red]* D\nA ..[#red]|> E\n@enduml\n",
    );
    assert_eq!(d.root.edges.len(), 4);
    let err = declined("@startuml\n[A] -r> [B]\n@enduml\n");
    assert!(err.refused, "{err:?}");
}

/// A name may start with `$`; a `$` word after it is a tag, and
/// `remove $C1` names a tag, as PlantUML reads them.
#[test]
fn a_name_may_start_with_a_dollar() {
    let d = diagram(
        "@startuml\nclass $C1\nclass $C2 $C2\nclass \"$C2\" as dollarC2\nremove $C1\nremove $C2\nremove dollarC2\n@enduml\n",
    );
    let shown: Vec<&str> = d
        .root
        .nodes
        .iter()
        .filter(|n| !n.hidden)
        .map(|n| n.key.as_str())
        .collect();
    assert_eq!(shown, ["$C1"]);
}

/// A style for one kind of diagram reaches that kind alone, as
/// PlantUML tells them; what holds only containers is a class diagram.
#[test]
fn a_style_for_a_kind_of_diagram_reaches_that_kind_alone() {
    let kept = |source: &str| {
        diagram(source)
            .frame
            .skinparams
            .iter()
            .filter(|p| p.declared.is_some())
            .count()
    };
    let style = |kind: &str| format!("<style>\n{kind} {{\n  BackGroundColor pink\n}}\n</style>\n");
    let source = |kind: &str, body: &str| format!("@startuml\n{}{body}\n@enduml\n", style(kind));
    assert!(kept(&source("componentDiagram", "component C")) > 0);
    assert_eq!(kept(&source("classDiagram", "component C")), 0);
    assert_eq!(
        kept(&source("componentDiagram", "node N {\n}\nartifact A {\n}")),
        0
    );
    assert!(kept(&source("classDiagram", "node N {\n}\nartifact A {\n}")) > 0);
    assert!(kept(&source("componentDiagram", "node N {\n [x]\n}")) > 0);
    // An object diagram's style reaches objects alone.
    let objects = |body: &str| {
        diagram(&source("objectDiagram", body))
            .frame
            .skinparams
            .iter()
            .filter(|p| p.declared.is_some())
            .map(|p| p.key.to_ascii_lowercase())
            .collect::<Vec<_>>()
    };
    let keys = objects("class A\nobject O");
    assert!(
        !keys.is_empty()
            && keys
                .iter()
                .all(|k| k.starts_with("object") || k.starts_with("rectangle")),
        "{keys:?}"
    );
}

/// A name and a stereotype alone declare an actor in a description
/// diagram, as PlantUML makes it; beside it, what lines alone name
/// is an actor too.
/// An agent, a person, a collection and a label hold nothing, as
/// PlantUML reads them: a body is left to PlantUML, which refuses it.
#[test]
fn an_agent_has_no_body() {
    for keyword in ["agent", "person", "collections", "label"] {
        let source = format!("@startuml\n{keyword} A {{\n  [C]\n}}\n@enduml\n");
        let err = crate::render(&source).unwrap_err();
        assert_eq!(err.line, Some(1), "{keyword}: {err:?}");
    }
}

/// The elements of a deployment diagram PlantUML draws as no other:
/// they make a description diagram.
#[test]
fn actions_processes_collections_and_labels_are_read() {
    let source = "@startuml\naction A\nprocess P\ncollections C\nlabel L\n@enduml\n";
    let shape = |source: &str, key: &str| {
        diagram(source)
            .root
            .nodes
            .iter()
            .find(|node| node.key == key)
            .map(|node| node.shape)
    };
    for (name, kind) in [
        ("A", Shape::Action),
        ("P", Shape::Process),
        ("C", Shape::Collections),
        ("L", Shape::Label),
    ] {
        assert_eq!(shape(source, name), Some(kind), "{name}");
    }
}

/// A boundary, a control and, in a description diagram, an entity are
/// figures; an entity alone is a class's kind, and one with members
/// among components is left to PlantUML, which refuses it. An actor
/// or a use case of business is read in every form PlantUML has.
#[test]
fn figures_and_business_are_read() {
    let found = |source: &str, key: &str| {
        let d = diagram(source);
        let node = d.root.nodes.iter().find(|node| node.key == key).cloned();
        node.map(|node| (node.shape, node.business))
    };
    let source = "@startuml\n[C]\nboundary B\ncontrol K\nentity E\n@enduml\n";
    assert_eq!(
        found(source, "B"),
        Some((Shape::Robust(Robust::Boundary), false))
    );
    assert_eq!(
        found(source, "K"),
        Some((Shape::Robust(Robust::Control), false))
    );
    assert_eq!(
        found(source, "E"),
        Some((Shape::Robust(Robust::Entity), false))
    );
    assert_eq!(
        found("@startuml\nentity E\n@enduml\n", "E"),
        Some((Shape::Entity, false))
    );
    let err = declined("@startuml\nentity E {\n  x\n}\n[C]\n@enduml\n");
    assert_eq!(err.line, Some(1), "{err:?}");
    let source = "@startuml\n:First Actor:/\n(First case)/ as (C1)\nactor/ A\nusecase/ U\nactor/ :Last: as L\nactor N\n@enduml\n";
    for (key, shape) in [
        ("First Actor", Shape::Actor),
        ("C1", Shape::UseCase),
        ("A", Shape::Actor),
        ("U", Shape::UseCase),
        ("L", Shape::Actor),
    ] {
        assert_eq!(found(source, key), Some((shape, true)), "{key}");
    }
    assert_eq!(found(source, "N"), Some((Shape::Actor, false)));
}

/// Found in review (2026-12-01): a sequence diagram of boundaries,
/// controls and collections was read as a description diagram. Those
/// are participants too, and make none; a business actor does, and a
/// line's end of business is one.
#[test]
fn participants_alone_make_no_description_diagram() {
    for source in [
        "@startuml\nboundary B\ncontrol C\nB -> C : hi\n@enduml\n",
        "@startuml\nactor A\ncollections C\nA -> C : hi\n@enduml\n",
        "@startuml\ncontrol C\n@enduml\n",
    ] {
        assert!(
            matches!(crate::parse(source), Ok(crate::Diagram::Sequence(_))),
            "{source}"
        );
    }
    let business = "@startuml\nactor/ A\nactor/ B\nA --> B\n@enduml\n";
    assert!(matches!(
        crate::parse(business),
        Ok(crate::Diagram::Structure(_))
    ));
    let d = diagram("@startuml\n:A:/ --> (U)/\n@enduml\n");
    assert!(
        d.root.nodes.iter().all(|n| n.business),
        "{:?}",
        d.root.nodes
    );
}

/// A line's body of tildes is dotted and of equals signs bold, a dot
/// winning over a tilde and a tilde over an equals sign, its brackets
/// not counted, as PlantUML reads them; a dotted line makes a
/// description diagram and is left to PlantUML among classes, which
/// refuses it there. Words keep their own (`A : x = 1`).
#[test]
fn tildes_dot_a_line_and_equals_signs_make_it_bold() {
    let looks = |arrow: &str| {
        let d = diagram(&format!(
            "@startuml\nnode a\nnode b\na {arrow} b\n@enduml\n"
        ));
        let edge = &d.root.edges[0];
        (edge.dash, edge.bold, edge.to_head)
    };
    assert_eq!(looks("~~"), (Dash::Dotted, false, Head::None));
    assert_eq!(looks("~~>"), (Dash::Dotted, false, Head::Arrow));
    assert_eq!(looks("-~>"), (Dash::Dotted, false, Head::Arrow));
    assert_eq!(looks(".~."), (Dash::Dashed, false, Head::None));
    assert_eq!(looks("~=>"), (Dash::Dotted, false, Head::Arrow));
    assert_eq!(looks("=="), (Dash::Solid, true, Head::None));
    assert_eq!(looks("-=>"), (Dash::Solid, true, Head::Arrow));
    assert_eq!(looks("-[thickness=3]->"), (Dash::Solid, false, Head::Arrow));
    // Lines of names alone, dotted: a description diagram's circles.
    let d = diagram("@startuml\nf ~~ b\n@enduml\n");
    assert!(
        d.root.nodes.iter().all(|n| n.shape == Shape::Lollipop),
        "{:?}",
        d.root.nodes
    );
    let err = declined("@startuml\nclass A\nclass B\nA ~~ B\n@enduml\n");
    assert_eq!(err.line, Some(3), "{err:?}");
    // A bold line among classes, and words of their own.
    let d = diagram("@startuml\nclass A\nclass B\nA == B\nA : x = 1\nA : ~y\n@enduml\n");
    assert!(d.root.edges.len() == 1 && d.root.edges[0].bold);
    assert_eq!(d.root.nodes[0].members.len(), 2);
}

/// Found by the checks (2026-12-01): a wide space (`\u{a0}`) before a
/// label's colon was stepped over as one byte, inside the character.
#[test]
fn a_wide_space_before_a_label_is_stepped_over_whole() {
    let source = "@startuml\na ~~ b\u{a0}c: d\nx -- y\u{a0}#z: w\n@enduml\n";
    let _ = crate::parse(source);
}

/// A wedge (`>>`), an empty circle against the box (`0`) and that
/// circle in its arc (`(0`, `0)`) end a line, as PlantUML reads them;
/// a name's digit stays the name's.
#[test]
fn a_line_ends_in_a_wedge_a_ball_or_a_socket() {
    let d = diagram(
        "@startuml\nnode A\nA -->> B\nC --0 D\nE --(0 F\nG 0-- H\nI 0)-- J\nK <<-- L\nM 0-> N\na0 --> b0\n@enduml\n",
    );
    let heads = |from: &str| {
        let at = d.root.nodes.iter().position(|n| n.key == from).unwrap();
        let edge = d.root.edges.iter().find(|e| e.from == at).unwrap();
        (edge.from_head, edge.to_head)
    };
    assert_eq!(heads("A"), (Head::None, Head::Wedge));
    assert_eq!(heads("C"), (Head::None, Head::Ball));
    assert_eq!(heads("E"), (Head::None, Head::Socket));
    assert_eq!(heads("G"), (Head::Ball, Head::None));
    assert_eq!(heads("I"), (Head::Socket, Head::None));
    assert_eq!(heads("K"), (Head::Wedge, Head::None));
    assert_eq!(heads("M"), (Head::Ball, Head::Arrow));
    assert_eq!(heads("a0"), (Head::None, Head::Arrow));
    assert!(d.root.nodes.iter().any(|n| n.key == "b0"));
    // A circle in the middle of a line (`-0-`, `-(0)-`, `-(0-`, `-0)-`).
    let mid = diagram("@startuml\nnode A\nA -0- B\nC -(0)- D\nE -(0- F\nG -0)- H\n@enduml\n");
    assert_eq!(
        mid.root.edges[0].style.middle,
        Some(crate::structure::MidCircle::Ball)
    );
    assert_eq!(
        mid.root.edges[1].style.middle,
        Some(crate::structure::MidCircle::Both)
    );
    assert_eq!(
        mid.root.edges[2].style.middle,
        Some(crate::structure::MidCircle::SocketFrom)
    );
    assert_eq!(
        mid.root.edges[3].style.middle,
        Some(crate::structure::MidCircle::SocketTo)
    );
}

/// Found in review (2026-12-01): a tilde in a title made a class
/// diagram a description diagram, one in a name a dotted line, and a
/// `0` or `(0` past a head a circle where it is the far end's.
#[test]
fn tildes_and_zeros_stay_where_they_belong() {
    for source in [
        "@startuml\ntitle The ~~new~~ API\nclass Order\nclass Line\nOrder *-- Line\n@enduml\n",
        "@startuml\ncaption ~~draft~~\nclass A\nA -- B\n@enduml\n",
        "@startuml\nheader Page ~ 1\nclass A\nA -- B\n@enduml\n",
    ] {
        let d = diagram(source);
        assert!(
            d.root.nodes.iter().all(|n| n.shape == Shape::Class),
            "{source}"
        );
    }
    let d = diagram("@startuml\npackage ~/src {\n  class A\n}\n@enduml\n");
    assert_eq!(d.root.nodes[0].key, "~/src");
    for (source, end, head) in [
        ("@startuml\nA -->(0)\n@enduml\n", "0", Head::Arrow),
        ("@startuml\nA -->(0day)\n@enduml\n", "0day", Head::Arrow),
        ("@startuml\nU --(0)\n@enduml\n", "0", Head::None),
    ] {
        let d = diagram(source);
        let node = d.root.nodes.iter().find(|n| n.key == end);
        assert_eq!(node.map(|n| n.shape), Some(Shape::UseCase), "{source}");
        assert_eq!(d.root.edges[0].to_head, head, "{source}");
    }
    let d = diagram("@startuml\nnode x\nx -->0\n@enduml\n");
    assert!(d.root.nodes.iter().any(|n| n.key == "0"));
    assert_eq!(d.root.edges[0].to_head, Head::Arrow);
}

#[test]
fn a_name_and_a_stereotype_alone_are_an_actor() {
    let shape = |source: &str, key: &str| {
        diagram(source)
            .root
            .nodes
            .iter()
            .find(|node| node.key == key)
            .map(|node| node.shape)
    };
    let source = "@startuml\nUser << Human >>\nUser -> (Start)\n@enduml\n";
    assert_eq!(shape(source, "User"), Some(Shape::Actor));
    let source = "@startuml\nUser << Human >>\n[C] --> D\n@enduml\n";
    assert_eq!(shape(source, "User"), Some(Shape::Actor));
    assert_eq!(shape(source, "D"), Some(Shape::Actor));
    let source = "@startuml\n\"Main Database\" as DB << Application >>\nDB --> (Use)\n@enduml\n";
    assert_eq!(shape(source, "DB"), Some(Shape::Actor));
}

#[test]
fn unknown_lines_name_themselves() {
    let err = declined("@startuml\nclass Foo\ntogether {\nclass Bar\n@enduml\n");
    assert_eq!(err.line, Some(2));
    assert!(err.reason.contains("together"), "{}", err.reason);
    let err = declined("@startuml\nclass A\nA -[hidden,bold]-> B\n@enduml\n");
    assert!(err.reason.contains("hidden"), "{}", err.reason);
    let err = declined("@startuml\ncomponent C {\n  sprite p\n}\n@enduml\n");
    assert!(err.reason.contains("sprite"), "{}", err.reason);
    let err = declined("@startuml\nmap Data {\n}\n@enduml\n");
    assert!(err.reason.contains("a `map`"), "{}", err.reason);
    // Information Engineering heads (`}|`, `||`, `}o`, `|o`) are parsed;
    // an unknown mark still names itself.
    let ie = diagram("@startuml\nA }|..|| B\nC }o--o| D\n@enduml\n");
    assert_eq!(
        (ie.root.edges[0].from_head, ie.root.edges[0].to_head),
        (Head::OneOrMany, Head::ExactlyOne)
    );
    assert_eq!(
        (ie.root.edges[1].from_head, ie.root.edges[1].to_head),
        (Head::ZeroOrMany, Head::ZeroOrOne)
    );
    let err = declined("@startuml\nA }|.. ** B\n@enduml\n");
    assert!(err.reason.contains("line end"), "{}", err.reason);
    let err = declined("@startuml\nactor foo\nfoo #line:red --> (bar)\n@enduml\n");
    assert!(err.reason.contains("own style"), "{}", err.reason);
    // After the far end it is the line's own style.
    let d =
        diagram("@startuml\nactor foo\nfoo --> (bar) #line:red;line.bold;text:blue : l\n@enduml\n");
    let edge = &d.root.edges[0];
    assert_eq!(
        (edge.color.as_deref(), edge.bold, edge.style.text.as_deref()),
        (Some("red"), true, Some("blue"))
    );
    // A class with its visibility before it, its mark before its name.
    let d = diagram("@startuml\n-class \"Private\" {\n}\n#class Kept\n@enduml\n");
    assert_eq!(d.root.nodes[0].visibility, Some('-'));
    assert_eq!(d.root.nodes[1].visibility, Some('#'));
}

/// REQ-060: `() "Clipboard"` is an interface a component diagram draws
/// as a circle, at a line's end and declared alone; an `interface`
/// without members beside components is one too, as PlantUML draws it.
/// Without components, or with members, an interface stays a class
/// diagram's box.
#[test]
fn an_interface_beside_components_is_a_lollipop() {
    let d = diagram(
        "@startuml\n[Renderer] ..> () \"Clipboard\"\n() \"Files\" as F\n() HTTP\n[Renderer] --> F\ninterface Plugin\ninterface Port {\n  +open()\n}\n() Cache --> [Renderer]\n@enduml\n",
    );
    for name in ["Clipboard", "F", "HTTP", "Plugin", "Cache"] {
        let node = element(&d.root, name);
        assert_eq!(node.shape, Shape::Lollipop, "{name}");
        assert!(node.stereotypes.is_empty(), "{name}");
    }
    assert_eq!(element(&d.root, "F").label.value, "Files");
    assert_eq!(element(&d.root, "Port").shape, Shape::Interface);
    let dashed = d
        .root
        .edges
        .iter()
        .find(|e| d.root.nodes[e.to].key == "Clipboard")
        .expect("the line to the clipboard");
    assert_eq!((dashed.dash, dashed.to_head), (Dash::Dashed, Head::Arrow));
    // Declared once as an interface and once as a circle, it is one
    // element, a circle; `{` after a circle opens nothing.
    for source in [
        "@startuml\ninterface F #FF0000\n() \"Files\" as F\n@enduml\n",
        "@startuml\n() Files\ninterface Files\n@enduml\n",
        "@startuml\ninterface F\n[A] --> () F\n@enduml\n",
    ] {
        let d = diagram(source);
        assert_eq!(
            d.root
                .nodes
                .iter()
                .filter(|n| n.shape == Shape::Lollipop)
                .count(),
            1,
            "{source}"
        );
    }
    assert!(
        parse(&lines_of(
            "@startuml\n() Port\n{\n}\n[A] --> Port\n@enduml\n"
        ))
        .is_err()
    );
    // A class diagram's interface keeps its box and its «interface».
    let d = diagram("@startuml\ninterface Shape\nclass Circle\nShape <|.. Circle\n@enduml\n");
    assert_eq!(element(&d.root, "Shape").shape, Shape::Interface);
    assert!(crate::render("@startuml\n[Renderer] ..> () \"Clipboard\"\n@enduml\n").is_ok());
}

#[test]
fn a_direction_inside_a_package_holds_for_the_whole_diagram() {
    let diagram = diagram(
        "@startuml\nA --> B\npackage P {\n  left to right direction\n  C --> D\n}\n@enduml\n",
    );
    assert_eq!(diagram.root.direction, Direction::Right);
    assert_eq!(
        element(&diagram.root, "P").children.direction,
        Direction::Right
    );
}

#[test]
fn extends_and_a_direction() {
    let diagram = diagram(
        "@startuml\nleft to right direction\nabstract class Child extends Parent implements Side\n@enduml\n",
    );
    assert_eq!(diagram.root.direction, Direction::Right);
    assert_eq!(element(&diagram.root, "Child").shape, Shape::Abstract);
    assert_eq!(diagram.root.edges.len(), 2);
    assert!(
        diagram
            .root
            .edges
            .iter()
            .any(|edge| edge.dash == Dash::Dashed)
    );
    assert_eq!(element(&diagram.root, "Side").shape, Shape::Interface);
}

#[test]
fn note_without_of_takes_colors() {
    let source = "\
@startuml
class A
note bottom #pink
  summary
end note
class B
note bottom #lightgreen;line:darkgreen : inline
@enduml
";
    let d = diagram(source);
    assert_eq!(d.root.notes.len(), 2);
    assert_eq!(d.root.notes[0].side, Side::Bottom);
    assert_eq!(d.root.notes[0].fill.as_deref(), Some("pink"));
    assert_eq!(d.root.notes[0].text.value, "summary");
    assert_eq!(d.root.notes[1].side, Side::Bottom);
    assert_eq!(d.root.notes[1].fill.as_deref(), Some("lightgreen"));
    assert_eq!(d.root.notes[1].line_color.as_deref(), Some("darkgreen"));
    assert_eq!(d.root.notes[1].text.value, "inline");
    assert!(crate::render(source).is_ok());

    let colored = "@startuml\n[<color:red>Web</color>] --> [<color:red>DB</color>]\n@enduml\n";
    let svg = crate::render(colored).expect("bracket component with color tag");
    assert!(svg.contains("#FF0000") || svg.contains("#ff0000"), "{svg}");
}
