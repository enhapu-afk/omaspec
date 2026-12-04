use super::super::{Dash, Direction, Head, Shape, Slot, draw};
use super::{angled, from_mermaid, mermaid_refusal};

fn diagram(source: &str) -> super::super::Diagram {
    from_mermaid(source).unwrap_or_else(|| panic!("refused {source}"))
}

/// A letter of more than one byte where a word or the header would
/// end is read, not cut through (found by fuzzing).
#[test]
fn a_wide_letter_where_a_word_ends_is_no_cut() {
    for source in [
        "classDiagram\n    namespace Shell {\n        cl  \u{7de}pply\n    }\n",
        "classDiagram-\u{20ac}\n    class A\n",
        "classDiagra\u{e9}\n    class A\n",
        "classDiagram\n    clas\u{e9} A\n",
    ] {
        let _ = from_mermaid(source);
        let _ = mermaid_refusal(source);
    }
}

#[test]
fn reads_the_library_example() {
    let diagram = diagram(include_str!("../../../../../examples/library.mmd"));
    let library = &diagram.root.nodes[0];
    assert_eq!(library.key, "Library");
    assert_eq!(library.members.len(), 3);
    assert!(matches!(
        &library.members[2],
        super::super::Member::Text {
            slot: Slot::Method,
            ..
        }
    ));
    let holds = diagram
        .root
        .edges
        .iter()
        .find(|edge| {
            edge.label
                .as_ref()
                .is_some_and(|text| text.value == "holds")
        })
        .expect("holds");
    assert_eq!(
        holds.from_card.as_ref().map(|text| text.value.as_str()),
        Some("1")
    );
    assert_eq!(
        holds.to_card.as_ref().map(|text| text.value.as_str()),
        Some("*")
    );
    assert_eq!(holds.from_head, Head::Diamond);
    assert_eq!(holds.dash, Dash::Solid);
    let svg = draw(&diagram).unwrap();
    assert!(svg.contains("Library") && svg.contains("holds"), "{svg}");
}

#[test]
fn reads_a_namespace_and_draws_it() {
    let diagram = diagram(include_str!(
        "../../../../omaspec-core/tests/fixtures/class.mmd"
    ));
    assert_eq!(diagram.root.nodes[0].key, "Shell");
    assert!(diagram.root.nodes[0].composite);
    assert_eq!(diagram.root.nodes[0].children.nodes[0].key, "Bar");
    let svg = draw(&diagram).unwrap();
    assert!(svg.contains("Shell") && svg.contains("Bar") && svg.contains("Theme"));
}

#[test]
fn generics_stay_on_the_label_and_off_the_name() {
    let diagram = diagram(
        "classDiagram\nclass Square~Shape~{\n  List~int~ position\n  getPoints() List~int~\n}\nSquare : -List~string~ messages\n",
    );
    let class = &diagram.root.nodes[0];
    assert_eq!(class.key, "Square");
    assert_eq!(class.label.value, "Square<Shape>");
    assert_eq!(class.members.len(), 3);
    assert!(class.members.iter().any(|member| matches!(
        member,
        super::super::Member::Text { text, .. } if text.value == "getPoints() List<int>"
    )));
    // Nested, with a comma, and a tilde that pairs with nothing.
    assert_eq!(
        angled("+Map~String, List~int~~ index"),
        "+Map<String, List<int>> index"
    );
    assert_eq!(
        angled("nested() Map~K, List~V~~"),
        "nested() Map<K, List<V>>"
    );
    assert_eq!(angled("about ~ 5"), "about ~ 5");
    assert_eq!(angled("open~ended"), "open~ended");
}

#[test]
fn a_two_way_inheritance_has_both_triangles() {
    let diagram = diagram("classDiagram\nAnimal <|--|> Zebra\n");
    let edge = &diagram.root.edges[0];
    assert_eq!(edge.from_head, Head::Triangle);
    assert_eq!(edge.to_head, Head::Triangle);
    assert_eq!(edge.dash, Dash::Solid);
}

#[test]
fn an_interface_annotation_sets_the_shape() {
    let diagram = diagram("classDiagram\nclass Shape{\n  <<interface>>\n  draw()\n}\n");
    let class = &diagram.root.nodes[0];
    assert_eq!(class.shape, Shape::Interface);
    assert_eq!(class.stereotypes[0].value, "interface");
    assert_eq!(class.members.len(), 1);
}

#[test]
fn direction_and_a_title_and_a_note() {
    let source = "\
---
title: Animal example
---
classDiagram
direction LR
note \"From Duck till Zebra\"
class Duck
note for Duck \"can fly<br>can swim\"
";
    let diagram = diagram(source);
    assert_eq!(diagram.root.direction, Direction::Right);
    assert_eq!(
        diagram.frame.title.as_ref().map(|text| text.value.as_str()),
        Some("Animal example")
    );
    assert!(
        diagram
            .root
            .nodes
            .iter()
            .any(|node| node.shape == Shape::Note)
    );
    let duck = diagram
        .root
        .nodes
        .iter()
        .find(|node| node.key == "Duck")
        .expect("Duck");
    assert!(duck.label.value.contains("Duck") || duck.key == "Duck");
    assert_eq!(diagram.root.notes.len(), 1);
    assert!(diagram.root.notes[0].text.value.contains('\n'));
    let svg = draw(&diagram).unwrap();
    assert!(svg.contains("Animal example") && svg.contains("can fly"));
}

#[test]
fn a_fill_is_drawn_and_a_width_is_refused() {
    let diagram = diagram("classDiagram\nclass Animal\nstyle Animal fill:#f9f\n");
    assert_eq!(diagram.root.nodes[0].fill.as_deref(), Some("#f9f"));
    let svg = draw(&diagram).unwrap();
    assert!(svg.contains("#FF99FF"), "{svg}");
    assert_eq!(
        mermaid_refusal("classDiagram\nclass Animal\nstyle Animal opacity:1\n"),
        Some((2, "a style"))
    );
}

#[test]
fn a_stroke_width_stays_on_this_box() {
    let drawn = diagram(
        "classDiagram\n\
         class Animal\n\
         style Animal fill:#112233,stroke:#e68e0d,stroke-width:4px,color:#bebebe,stroke-dasharray: 5 5\n",
    );
    let animal = &drawn.root.nodes[0];
    assert_eq!(animal.fill.as_deref(), Some("#112233"));
    assert_eq!(animal.line_color.as_deref(), Some("#e68e0d"));
    assert_eq!(animal.thickness, Some(4.0));
    assert_eq!(animal.text_color.as_deref(), Some("#bebebe"));
    assert_eq!(animal.border_dash, Some((5.0, 5.0)));
    let svg = draw(&drawn).unwrap();
    assert!(
        svg.contains("stroke-width=\"4\"")
            && svg.contains("stroke-dasharray=\"5,5\"")
            && svg.contains("#112233")
            && svg.contains("#E68E0D")
            && svg.contains("#BEBEBE"),
        "{svg}"
    );
    let via = diagram(
        "classDiagram\n\
         classDef loud stroke-width:4px,fill:#112233\n\
         class Animal:::loud\n",
    );
    assert_eq!(via.root.nodes[0].thickness, Some(4.0));
    assert_eq!(
        mermaid_refusal("classDiagram\nclass Animal\nstyle Animal stroke-width:40px\n"),
        Some((2, "a style"))
    );
    assert!(from_mermaid("classDiagram\nclass Animal\nstyle Animal stroke-width:4px\n").is_some());
    let commas = diagram("classDiagram\nclass Animal\nstyle Animal stroke-dasharray: 5,5\n");
    assert_eq!(commas.root.nodes[0].border_dash, Some((5.0, 5.0)));
}

#[test]
fn lollipops_and_upward_directions_are_refused() {
    assert_eq!(
        mermaid_refusal("classDiagram\nbar ()-- foo\n"),
        Some((1, "a lollipop"))
    );
    assert_eq!(
        mermaid_refusal("classDiagram\ndirection RL\nclass A\n"),
        Some((1, "direction RL"))
    );
    assert!(from_mermaid("sequenceDiagram\nA->>B: hi\n").is_none());
    assert_eq!(mermaid_refusal("sequenceDiagram\nA->>B: hi\n"), None);
}

#[test]
fn an_abstract_member_is_italic_and_a_static_one_is_underlined() {
    let diagram = diagram("classDiagram\nclass Box {\n  +mate()*\n  +count()$\n}\n");
    let members = &diagram.root.nodes[0].members;
    assert!(matches!(
        &members[0],
        super::super::Member::Text {
            italic: true,
            underline: false,
            text,
            ..
        } if text.value == "+mate()"
    ));
    assert!(matches!(
        &members[1],
        super::super::Member::Text {
            italic: false,
            underline: true,
            text,
            ..
        } if text.value == "+count()"
    ));
}

/// REQ-151: `Order::customer_id --> Customer::id` connects the member
/// rows of `Order` and `Customer` rather than making a third class.
#[test]
fn lines_between_attributes_meet_their_members_rows() {
    let d = diagram(
        "classDiagram\n\
         class Order {\n\
           +int id\n\
           +int customer_id\n\
         }\n\
         class Customer {\n\
           +int id\n\
         }\n\
         Order::customer_id \"*\" --> \"1\" Customer::id : places\n\
         note for Order::customer_id \"foreign key\"\n",
    );
    assert_eq!(d.root.nodes.len(), 2);
    assert_eq!(d.root.edges.len(), 1);
    assert_eq!(d.root.edges[0].members, [Some(1), Some(0)]);
    assert_eq!(
        d.root.edges[0].label.as_ref().map(|t| t.value.as_str()),
        Some("places")
    );
    assert_eq!(d.root.notes.len(), 1);
    assert_eq!(d.root.notes[0].member, Some(1));
    let svg = draw(&d).unwrap();
    assert!(
        !svg.contains("Order::customer_id") && svg.contains(">places<"),
        "{svg}"
    );
}
