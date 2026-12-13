use super::*;
use crate::source::body;

fn diagram(source: &str) -> Diagram {
    parse(&body(source).unwrap().1).unwrap_or_else(|e| panic!("{e:?}"))
}

fn declined(source: &str) -> Declined {
    match body(source) {
        Ok((_, lines)) => parse(&lines).expect_err("should decline"),
        Err(e) => e,
    }
}

fn messages(d: &Diagram) -> Vec<&Message> {
    d.items
        .iter()
        .filter_map(|i| match i {
            Item::Message(m) => Some(m),
            _ => None,
        })
        .collect()
}

fn codes(d: &Diagram) -> Vec<&str> {
    d.participants.iter().map(|p| p.code.as_str()).collect()
}

#[test]
fn a_sign_puts_a_line_at_the_height_of_the_one_before() {
    let d = diagram(
        "@startuml\nA -> B : one\n& B -> C ++ : two\nnote over A : a\n/ hnote over B\nb\nend note\n&note over C : c\nA -> B : alone\n@enduml",
    );
    let together: Vec<bool> = d
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Message(m) => Some(m.together),
            Item::Note(note) => Some(note.together),
            _ => None,
        })
        .collect();
    assert_eq!(together, [false, true, false, true, true, false]);
    // The line is read as it is without its sign.
    assert_eq!(messages(&d)[1].text.as_ref().unwrap().value, "two");
    assert!(matches!(d.items[2], Item::Activate { .. }));

    // Nothing before it: no height to share.
    let d = diagram("@startuml\n& A -> B\n@enduml");
    assert!(!messages(&d)[0].together);

    for source in [
        "A -> B\n& alt x\nend",
        "A -> B\n& activate B",
        "A -> B\n& ...",
    ] {
        let e = declined(&format!("@startuml\n{source}\n@enduml"));
        assert_eq!(e.line, Some(2), "{source}");
        assert!(e.reason.contains("before a message or a note"), "{e:?}");
    }
    // `/` alone is no sign: only before a note.
    let e = declined("@startuml\nA -> B\n/ A -> B\n@enduml");
    assert_eq!(e.line, Some(2));
}

/// A `&` or a `/` that begins a line of a note's text is its text.
#[test]
fn a_sign_in_a_note_over_lines_is_its_text() {
    let d = diagram("@startuml\nA -> B\nnote over A\n& more\n/ note this\nend note\n@enduml");
    let notes: Vec<&Note> = d
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Note(note) => Some(note),
            _ => None,
        })
        .collect();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].text.value, "& more\n/ note this");
    assert!(!notes[0].together);
}

/// REQ-080: `title` and a no-break space is a title that shows
/// nothing, and a character nobody sees is written out in a message.
#[test]
fn spaces_and_marks_nobody_sees() {
    let d = diagram("@startuml\ntitle \u{a0}\nA -> B\n@enduml");
    assert_eq!(d.frame.title.as_ref().unwrap().value, "\u{a0}");
    // At the end of a word it is no text: the name is `A`.
    let d = diagram("@startuml\nparticipant A\u{a0}\nA -> B\n@enduml");
    assert_eq!(codes(&d), ["A", "B"]);
    // Nor after a space at the end of any other line.
    let d = diagram("@startuml\nparticipant A \u{a0}\nA -> B : hi \u{a0}\n@enduml");
    assert_eq!(codes(&d), ["A", "B"]);
    assert_eq!(messages(&d)[0].text.as_ref().unwrap().value, "hi");
    let d = diagram("@startuml\nHeader \u{a0}\nA -> B\n@enduml");
    assert_eq!(d.frame.header.as_ref().unwrap().value, "\u{a0}");
    let e = declined("@startuml\ntitle\nA -> B\n@enduml");
    assert!(e.reason.contains("has no end line"), "{e:?}");

    let e = declined("@startuml\nparticipant Al\u{200b}ice\n@enduml");
    assert!(
        e.reason
            .starts_with("`Al<U+200B>ice` is no participant name"),
        "{e:?}"
    );
}

#[test]
fn declarations_name_alias_and_shape() {
    let d = diagram(
        "@startuml\nactor User\nparticipant \"Web App\" as Web #lightblue\nparticipant Auth as \"Auth service\" <<backend>>\ndatabase DB as D\nqueue Q\n@enduml",
    );
    assert_eq!(codes(&d), ["User", "Web", "Auth", "D", "Q"]);
    let p = &d.participants;
    assert_eq!((p[0].shape, p[0].label.as_str()), (Shape::Actor, "User"));
    assert_eq!(p[1].label, "Web App");
    assert_eq!(p[1].color.as_deref(), Some("#lightblue"));
    assert_eq!(p[2].label, "Auth service");
    assert_eq!(p[2].stereotype.as_deref(), Some("backend"));
    assert_eq!((p[3].label.as_str(), p[3].shape), ("DB", Shape::Database));
    assert_eq!(p[4].line, 5);
}

#[test]
fn a_stereotype_may_carry_a_spot() {
    let d = diagram(
        "@startuml\nparticipant A << (C,#ADD1B2) Testable >>\nparticipant B << (S) >>\nparticipant C << (x , orchid ) >>\nparticipant D << (long) no spot >>\nparticipant E << ( x , orchid ) >>\nparticipant F << (S,#F70) >>\n@enduml",
    );
    let p = &d.participants;
    let spot = |letter, color: Option<&str>| {
        Some(Spot {
            letter,
            color: color.map(str::to_owned),
        })
    };
    assert_eq!(p[0].spot, spot('C', Some("#ADD1B2")));
    assert_eq!(p[0].stereotype.as_deref(), Some("Testable"));
    assert_eq!(
        (p[1].spot.clone(), p[1].stereotype.clone()),
        (spot('S', None), None)
    );
    assert_eq!(p[2].spot, spot('x', Some("orchid")));
    assert_eq!(p[3].spot, None);
    assert_eq!(p[3].stereotype.as_deref(), Some("(long) no spot"));
    // As PlantUML reads them: no space after the parenthesis, a color
    // by its name or six digits; else words.
    assert_eq!(
        (p[4].spot.clone(), p[4].stereotype.as_deref()),
        (None, Some("( x , orchid )"))
    );
    assert_eq!(
        (p[5].spot.clone(), p[5].stereotype.as_deref()),
        (None, Some("(S,#F70)"))
    );
}

#[test]
fn a_return_that_is_an_arrow_is_a_message() {
    let back = diagram("Alice -> Bob ++ : hi\nreturn ok");
    let m = messages(&back);
    assert_eq!(codes(&back), ["Alice", "Bob"]);
    assert_eq!(
        (
            m[1].from,
            m[1].to,
            m[1].text.as_ref().map(|t| t.value.as_str())
        ),
        (End::Participant(1), End::Participant(0), Some("ok"))
    );

    let sent = diagram("Alice -> Bob ++ : hi\nreturn o<-k");
    assert_eq!(codes(&sent), ["Alice", "Bob", "return", "k"]);
    let m = messages(&sent);
    assert_eq!(m.len(), 2);
    assert_eq!(
        (m[1].from, m[1].to, m[1].text.is_none()),
        (End::Participant(3), End::Participant(2), true)
    );
}

#[test]
fn messages_create_participants_in_order() {
    let d = diagram("Alice -> Bob : hi\nBob <-- Carol\nAlice -> Alice : self");
    assert_eq!(codes(&d), ["Alice", "Bob", "Carol"]);
    let m = messages(&d);
    assert_eq!(m.len(), 3);
    assert_eq!(
        (m[0].from, m[0].to),
        (End::Participant(0), End::Participant(1))
    );
    assert_eq!(m[0].text.as_ref().unwrap().value, "hi");
    // Bob <-- Carol: from Carol to Bob, dashed.
    assert_eq!(
        (m[1].from, m[1].to),
        (End::Participant(2), End::Participant(1))
    );
    assert!(m[1].arrow.dashed && m[1].text.is_none());
    assert_eq!(m[2].from, m[2].to);
    assert_eq!(m[2].line, 2);
}

#[test]
fn arrow_kinds() {
    let d = diagram(
        "A ->> B\nA -\\ B\nA //-- B\nA ->x B\nA <-> B\nA o\\\\-- B\nA -[#red]> B\nA -[#0000ff,dashed]-> B\nA ->o B : x",
    );
    let m = messages(&d);
    let arrow = |i: usize| &m[i].arrow;
    assert_eq!(arrow(0).head, Head::Open);
    assert_eq!(arrow(1).head, Head::UpperFilled);
    assert_eq!(
        (m[2].from, arrow(2).head, arrow(2).dashed),
        (End::Participant(1), Head::UpperOpen, true)
    );
    assert_eq!(arrow(3).end_mark, Mark::Cross);
    assert_eq!((arrow(4).head, arrow(4).tail), (Head::Filled, Head::Filled));
    assert_eq!(
        (m[5].to, arrow(5).head, arrow(5).end_mark),
        (End::Participant(0), Head::LowerOpen, Mark::Circle)
    );
    assert_eq!(arrow(6).color.as_deref(), Some("#red"));
    assert!(!arrow(6).dashed);
    assert!(arrow(7).dashed && arrow(7).color.as_deref() == Some("#0000ff"));
    assert_eq!(arrow(8).end_mark, Mark::Circle);
    assert_eq!(m[8].text.as_ref().unwrap().value, "x");
}

#[test]
fn edges_and_short_arrows() {
    let d = diagram("[-> A : in\nA ->] : out\n?-> A\nA ->?\n[<- A");
    let m = messages(&d);
    assert_eq!(
        (m[0].from, m[0].to),
        (End::Edge(Side::Left), End::Participant(0))
    );
    assert_eq!(
        (m[1].from, m[1].to),
        (End::Participant(0), End::Edge(Side::Right))
    );
    assert_eq!(m[2].from, End::Short(Side::Left));
    assert_eq!(m[3].to, End::Short(Side::Right));
    assert_eq!(
        (m[4].from, m[4].to),
        (End::Participant(0), End::Edge(Side::Left))
    );
    assert_eq!(codes(&d), ["A"]);
}

/// Messages and what happens to the life lines, one line each.
fn events(d: &Diagram) -> Vec<String> {
    d.items
        .iter()
        .map(|i| match i {
            Item::Message(m) => format!("msg {:?}->{:?} {}", m.from, m.to, m.arrow.dashed),
            Item::Activate {
                participant, color, ..
            } => format!("on {participant} {color:?}"),
            Item::Deactivate { participant, .. } => format!("off {participant}"),
            Item::Destroy { participant, .. } => format!("x {participant}"),
            other => format!("{other:?}"),
        })
        .collect()
}

#[test]
fn activations_and_return() {
    let d = diagram(
        "A -> B ++ : call\nB -> C ++ #gold\nreturn done\nreturn\nactivate A\nA -> B --\ndestroy B",
    );
    assert_eq!(
        events(&d),
        [
            "msg Participant(0)->Participant(1) false",
            "on 1 None",
            "msg Participant(1)->Participant(2) false",
            "on 2 Some(\"#gold\")",
            "msg Participant(2)->Participant(1) true",
            "off 2",
            "msg Participant(1)->Participant(0) true",
            "off 1",
            "on 0 None",
            "msg Participant(0)->Participant(1) false",
            "off 0",
            "x 1",
        ]
    );
    assert!(declined("return").reason.contains("return"));
    assert!(declined("activate A\nreturn").reason.contains("no message"));
}

#[test]
fn lifecycle_steps_run_in_the_written_order() {
    // `++--` activates first, `--++` deactivates first; a color without
    // `++` is ignored, as in PlantUML.
    let d = diagram("A -> A ++-- : once\nA -> B ++\nB -> C --++ #gold\nA -> D #red");
    assert_eq!(
        events(&d),
        [
            "msg Participant(0)->Participant(0) false",
            "on 0 None",
            "off 0",
            "msg Participant(0)->Participant(1) false",
            "on 1 None",
            "msg Participant(1)->Participant(2) false",
            "off 1",
            "on 2 Some(\"#gold\")",
            "msg Participant(0)->Participant(3) false",
        ]
    );
    // PlantUML knows six forms and no others.
    for (source, part) in [
        ("A -> B ++++", "`++`"),
        ("A -> B ++ --", "`--`"),
        ("A -> B !!**", "`**`"),
        ("A -> B +", "`+`"),
    ] {
        let err = declined(source);
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
    }
}

#[test]
fn participants_are_found_by_code_only() {
    // A display name in a message is a participant of its own.
    let d = diagram(
        "participant \"Bob\" as B\nA -> B\ncreate Bob\nA -> Bob\nparticipant \"Web app\" as Web\n\"Web app\" -> Auth",
    );
    assert_eq!(codes(&d), ["B", "A", "Bob", "Web", "Web app", "Auth"]);
    let creates: Vec<bool> = messages(&d).iter().map(|m| m.creates).collect();
    assert_eq!(creates, [false, true, false]);
    assert_eq!(messages(&d)[1].to, End::Participant(2));
    assert_eq!(messages(&d)[2].from, End::Participant(4));
}

#[test]
fn marks_at_both_ends() {
    let d = diagram(
        "A o-> B\nA x-> B\nA o->o B\nA x->o B\n[o-> A\n[x-> A\nA o->]\nA ->o]\n[->o A\nA o<- B\nA ->x: to x",
    );
    let ends: Vec<(End, End, Mark, Mark)> = messages(&d)
        .iter()
        .map(|m| (m.from, m.to, m.arrow.start_mark, m.arrow.end_mark))
        .collect();
    let (a, b, x) = (
        End::Participant(0),
        End::Participant(1),
        End::Participant(2),
    );
    let (left, right) = (End::Edge(Side::Left), End::Edge(Side::Right));
    assert_eq!(
        ends,
        [
            (a, b, Mark::Circle, Mark::None),
            (a, b, Mark::Cross, Mark::None),
            (a, b, Mark::Circle, Mark::Circle),
            (a, b, Mark::Cross, Mark::Circle),
            (left, a, Mark::Circle, Mark::None),
            (left, a, Mark::Cross, Mark::None),
            (a, right, Mark::Circle, Mark::None),
            (a, right, Mark::None, Mark::Circle),
            (left, a, Mark::None, Mark::Circle),
            (b, a, Mark::None, Mark::Circle),
            (a, x, Mark::None, Mark::None),
        ]
    );
    assert_eq!(codes(&d), ["A", "B", "x"]);
    // A mark needs a space before it after a participant; `]`, `[` and
    // `?` touch the arrow.
    for (source, part) in [
        ("A ->o ]", "without a space"),
        ("A -> ]", "without a space"),
        ("[ -> A", "without a space"),
        ("A -> B\n\"A\"o-> B", "not part of"),
        ("A -> B\nA o- B", "not part of"),
        // Before any message, no type claims the line.
        ("A o- B", "starts no diagram"),
    ] {
        let err = declined(source);
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
    }
}

#[test]
fn display_names_at_messages() {
    let d = diagram(
        "participant X as \"Shown\"\n\"Long name\" as L -> B : hi\nA -> C as \"Other\" ++\nL -> \"Long name\"\nA -> X as \"Ignored\"\nA -> \"New one\" as N ** : make\nA->\"Tight\"as T",
    );
    assert_eq!(codes(&d), ["X", "L", "B", "A", "C", "Long name", "N", "T"]);
    let labels: Vec<&str> = d.participants.iter().map(|p| p.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Shown",
            "Long name",
            "B",
            "A",
            "Other",
            "Long name",
            "New one",
            "Tight"
        ]
    );
    assert!(messages(&d)[4].creates);
    assert_eq!(messages(&d)[4].to, End::Participant(6));
    for (source, part) in [
        ("\"Long\" as L ->]", "between two participants"),
        ("[-> A as \"x\"", "between two participants"),
        ("A -> B as C", "`as C`"),
    ] {
        let err = declined(source);
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
    }
}

#[test]
fn creating_participants() {
    // The message after `create` creates; a note may come between.
    let d = diagram(
        "A -> B : hi\ncreate C\nA -> C : new\nA -> D ** : make\ncreate actor E\nnote over A : soon\n[-> E\ncreate F\nA -> F ** : both",
    );
    let creates: Vec<(End, bool)> = messages(&d).iter().map(|m| (m.to, m.creates)).collect();
    assert_eq!(codes(&d), ["A", "B", "C", "D", "E", "F"]);
    assert_eq!(
        creates,
        [
            (End::Participant(1), false),
            (End::Participant(2), true),
            (End::Participant(3), true),
            (End::Participant(4), true),
            (End::Participant(5), true),
        ]
    );
    assert_eq!(d.participants[4].shape, Shape::Actor);
    // PlantUML: "After create command, you have to send a message to".
    for (source, line, part) in [
        ("A -> B\ncreate B", 1, "after it was used"),
        ("A -> B\nA -> B **", 1, "after it was used"),
        ("create B\nB -> A : hello", 1, "next message must go to `B`"),
        (
            "A -> A : one\ncreate B\nA -> A : think\nA -> B : hi",
            2,
            "next message must go to `B`",
        ),
        (
            "create B\ncreate C\nA -> C",
            1,
            "next message must go to `B`",
        ),
        ("create B\nA -> C ** : x", 1, "next message must go to `B`"),
        ("create B\nB -> B : self", 1, "next message must go to `B`"),
        (
            "A -> B ++\ncreate C\nreturn",
            2,
            "next message must go to `C`",
        ),
        ("create B\nB ->] : out", 1, "not supported yet"),
        (
            "A -> B\ncreate C\nnote over A : x",
            1,
            "needs a message to `C`",
        ),
    ] {
        let err = declined(source);
        assert_eq!(err.line, Some(line), "{source}: {err:?}");
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
    }
}

#[test]
fn declaring_again_moves_to_the_end() {
    // PlantUML keeps how a participant first appeared and moves it to the end.
    let d = diagram("A -> B\nparticipant C\nactor \"Long\" as A #red\nA -> C");
    assert_eq!(codes(&d), ["B", "C", "A"]);
    let a = &d.participants[2];
    assert_eq!(
        (a.shape, a.label.as_str(), a.color.as_deref()),
        (Shape::Participant, "A", None)
    );
    let ends: Vec<(End, End)> = messages(&d).iter().map(|m| (m.from, m.to)).collect();
    assert_eq!(
        ends,
        [
            (End::Participant(2), End::Participant(0)),
            (End::Participant(2), End::Participant(1)),
        ]
    );
    // Out of its box and into the open one; named first in a box, it stands there.
    let d = diagram(
        "box X\nparticipant A\nparticipant B\nend box\nbox Y\nparticipant C\nC -> D\nparticipant A\nend box",
    );
    assert_eq!(codes(&d), ["B", "C", "D", "A"]);
    assert_eq!(d.boxes[0].participants, [0]);
    assert_eq!(d.boxes[1].participants, [1, 2, 3]);
    let err = declined("box X\nparticipant A\nend box\nparticipant A");
    assert_eq!(err.line, Some(3), "{err:?}");
    // A box empty from the start is not one it empties.
    let other = parse(
        &body("box X\nend box\nparticipant A\nparticipant A")
            .unwrap()
            .1,
    );
    assert!(
        other
            .as_ref()
            .err()
            .is_none_or(|err| !err.reason.contains("empties its box")),
        "{other:?}"
    );
    assert!(
        err.reason
            .contains("empties its box, which begins 3 lines above"),
        "{}",
        err.reason
    );
    // Names as PlantUML takes them.
    for (source, part) in [
        ("actor Us[x]er", "`Us[x]er` is no participant name"),
        ("participant \"W\" as W-1", "`W-1` is no participant name"),
        ("actor V <<>>", "a stereotype needs a text"),
        ("A -> B ++ #: x", "a color is missing"),
        ("note over A #: x", "a color is missing"),
    ] {
        let err = declined(source);
        assert_eq!(err.line, Some(0), "{source}: {err:?}");
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
    }
    diagram("participant B@x.y_1\nactor Ärger << >>\nB@x.y_1 -> Ärger");
}

#[test]
fn nothing_starts_or_ends_right_after_a_delay() {
    // PlantUML: "You cannot Activate/Deactivate just after a ...", until
    // the next message, whatever comes between.
    for (source, line, what) in [
        ("A -> B\n...\ncreate C\nA -> C", 2, "create"),
        ("A -> B\n... later ...\nactivate A", 2, "activate"),
        (
            "A -> B\nactivate B\n...\nnote over A : n\ndeactivate B",
            4,
            "deactivate",
        ),
        (
            "A -> B\n...\n== d ==\n|||\nref over A : r\ndestroy B",
            5,
            "destroy",
        ),
        ("A -> B\n...\nalt x\nactivate A\nend", 3, "activate"),
    ] {
        let err = declined(source);
        assert_eq!(err.line, Some(line), "{source}: {err:?}");
        assert!(
            err.reason.contains(&format!("`{what}`")),
            "{source}: {}",
            err.reason
        );
    }
    // Any message ends the delay, and one with `++` or `**` is a message first.
    for source in [
        "A -> B\n...\nA ->] : out\nactivate A",
        "A -> B\n...\nalt x\nA -> A : self\nend\nactivate A",
        "A -> B ++\n...\nreturn r\ndestroy B",
        "A -> B\n...\nA -> C ++ : x\nA -> D ** : new",
    ] {
        diagram(source);
    }
}

#[test]
fn notes_everywhere() {
    let d = diagram(
        "A -> B\nnote left : on the message\nnote right of A : short\nnote over A, B #aqua\n  two\n  lines\nend note\nhnote over B : hex\nrnote across : all\nnote over \"B\": quoted",
    );
    let notes: Vec<&Note> = d
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Note(n) => Some(n),
            _ => None,
        })
        .collect();
    assert_eq!(notes.len(), 6);
    assert_eq!(notes[0].place, NotePlace::Message(Side::Left));
    assert_eq!(notes[1].place, NotePlace::RightOf(0));
    assert_eq!(notes[2].place, NotePlace::Over(0, 1));
    assert_eq!(notes[2].text.value, "two\nlines");
    assert_eq!(notes[2].color.as_deref(), Some("#aqua"));
    assert_eq!(notes[3].shape, NoteShape::Hexagon);
    assert_eq!(
        (notes[4].shape, notes[4].place),
        (NoteShape::Rectangle, NotePlace::Across)
    );
    assert_eq!(notes[5].place, NotePlace::Over(1, 1));
    assert!(
        declined("note left : nothing before")
            .reason
            .contains("follow a message")
    );
    assert!(declined("note over A\nno end").reason.contains("no end"));
}

#[test]
fn groups_dividers_delays_and_refs() {
    let d = diagram(
        "alt ok\n  A -> B\nelse failed\n  loop 3 times\n    A -> B\n  end\nend\ngroup audit [log]\nend\n== Phase 2 ==\n...\n... 5 minutes later ...\n|||\n||45||\nref over A, B : refresh\nref over B\n  two\nend ref",
    );
    let summary: Vec<String> = d
        .items
        .iter()
        .filter(|i| !matches!(i, Item::Message(_)))
        .map(|i| match i {
            Item::GroupStart {
                kind,
                label,
                secondary,
                ..
            } => format!(
                "{} {:?} {:?}",
                kind.keyword(),
                label.as_ref().map(|t| t.value.as_str()),
                secondary.as_ref().map(|t| t.value.as_str())
            ),
            Item::GroupElse { label, .. } => {
                format!("else {:?}", label.as_ref().map(|t| t.value.as_str()))
            }
            Item::GroupEnd { .. } => "end".into(),
            Item::Divider { label } => format!("== {}", label.value),
            Item::Delay { label, .. } => {
                format!("... {:?}", label.as_ref().map(|t| t.value.as_str()))
            }
            Item::Space { height, .. } => format!("||| {height:?}"),
            Item::Ref { over, text, .. } => format!("ref {over:?} {}", text.value),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(
        summary,
        [
            "alt Some(\"ok\") None",
            "else Some(\"failed\")",
            "loop Some(\"3 times\") None",
            "end",
            "end",
            "group Some(\"audit\") Some(\"log\")",
            "end",
            "== Phase 2",
            "... None",
            "... Some(\"5 minutes later\")",
            "||| None",
            "||| Some(45.0)",
            "ref [0, 1] refresh",
            "ref [1] two",
        ]
    );
    // A group left open ends with the diagram, as PlantUML ends it.
    let ends = |source: &str| {
        let d = diagram(source);
        let count = |end: bool| {
            d.items
                .iter()
                .filter(|item| match item {
                    Item::GroupEnd { .. } => end,
                    Item::GroupStart { .. } => !end,
                    _ => false,
                })
                .count()
        };
        (count(false), count(true))
    };
    assert_eq!(ends("alt x\nA -> B\nloop y\nB -> A"), (2, 2));
    assert_eq!(ends("alt x\nA -> B\nend"), (1, 1));
    assert!(declined("end").reason.contains("without an open group"));
    assert!(declined("else").reason.contains("outside a group"));
    let d = diagram("alt#Gold #LightBlue yes\nA -> B\nelse #Pink no\nA -> B\nend\nalt plain\nend");
    let colors: Vec<(Option<&str>, Option<&str>)> = d
        .items
        .iter()
        .filter_map(|i| match i {
            Item::GroupStart { tab, fill, .. } => Some((tab.as_deref(), fill.as_deref())),
            Item::GroupElse { fill, .. } => Some((None, fill.as_deref())),
            _ => None,
        })
        .collect();
    assert_eq!(
        colors,
        [
            (Some("#Gold"), Some("#LightBlue")),
            (None, Some("#Pink")),
            (None, None)
        ]
    );
}

#[test]
fn an_order_places_a_participant_and_brackets_hold_its_words() {
    let d = diagram(concat!(
        "participant A\nparticipant B order 5\nparticipant C order -1\n",
        "participant D\nparticipant E order 0\nA -> D",
    ));
    assert_eq!(codes(&d), ["C", "A", "D", "E", "B"]);
    let d = diagram("participant P [\n  first\n  second\n]\nparticipant Q\nP -> Q");
    assert_eq!(codes(&d), ["P", "Q"]);
    assert_eq!(d.participants[0].label, "first\nsecond");
}

#[test]
fn a_participant_named_as_a_keyword_sends_messages() {
    let d = diagram("participant Participant\nparticipant Bob\nParticipant -> Bob\nActor <- Bob");
    assert_eq!(codes(&d), ["Participant", "Bob", "Actor"]);
    assert_eq!(messages(&d).len(), 2);
    let d = diagram("participant ->Api");
    assert_eq!(codes(&d), ["participant", "Api"]);
}

#[test]
fn a_box_inside_a_box_holds_its_participants_in_both() {
    let d = diagram(concat!(
        "box \"Service\" #LightBlue\nparticipant Bob\nbox \"Team\"\nparticipant Alice\n",
        "participant John\nend box\nend box\nparticipant Other\nBob -> Alice\n",
    ));
    let boxes: Vec<(usize, Vec<&str>)> = d
        .boxes
        .iter()
        .map(|b| {
            let codes = b
                .participants
                .iter()
                .map(|&p| d.participants[p].code.as_str())
                .collect();
            (b.depth, codes)
        })
        .collect();
    assert_eq!(
        boxes,
        [
            (0, vec!["Bob", "Alice", "John"]),
            (1, vec!["Alice", "John"])
        ]
    );
}

#[test]
fn what_the_review_of_the_skinparams_and_boxes_found() {
    // Only `#` and word characters are a group's color.
    let d = diagram("alt # of retries > 3\nA -> B\nelse # second\nA -> B\nend\nalt#Gold ok\nend");
    let labels: Vec<(Option<&str>, Option<&str>)> = d
        .items
        .iter()
        .filter_map(|i| match i {
            Item::GroupStart { label, fill, .. } => {
                Some((label.as_ref().map(|l| l.value.as_str()), fill.as_deref()))
            }
            Item::GroupElse { label, fill, .. } => {
                Some((label.as_ref().map(|l| l.value.as_str()), fill.as_deref()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        labels,
        [
            (Some("# of retries > 3"), None),
            (Some("# second"), None),
            (Some("ok"), None)
        ]
    );
    // Written with its head on the left, whichever way it points.
    let d = diagram("participant A\nparticipant B\nB <- A\nB --> A\nA <-> B");
    let back: Vec<bool> = messages(&d).iter().map(|m| m.written_back).collect();
    assert_eq!(back, [true, false, false]);
    // A stereotype keeps the spaces it was written with.
    let d = diagram("participant A << spaced >>\nparticipant B <<tight>>");
    let spaced: Vec<bool> = d.participants.iter().map(|p| p.stereotype_spaced).collect();
    assert_eq!(spaced, [true, false]);
    assert!(declined("{a} A -> B\n{a} <-> {a}").reason.contains("twice"));
}

#[test]
fn anchors_name_messages_and_a_duration_spans_two() {
    let d = diagram(concat!(
        "{start} A -> B : go\nB -> C\n{end} B -> A : back\n",
        "{start} <-> {end} : some time\n",
    ));
    let anchors: Vec<Option<&str>> = messages(&d).iter().map(|m| m.anchor.as_deref()).collect();
    assert_eq!(anchors, [Some("start"), None, Some("end")]);
    let Some(Item::Duration {
        from, to, label, ..
    }) = d.items.last()
    else {
        panic!("{:?}", d.items.last());
    };
    assert_eq!((from.as_str(), to.as_str()), ("start", "end"));
    assert_eq!(label.as_ref().unwrap().value, "some time");
    for (source, reason) in [
        ("{a} A -> B\n{a} <-> {b}", "names no message"),
        ("{a} A -> B\n{a} B -> A", "already"),
        ("{a} note left: x", "before a message"),
        ("{a} A -> B\n{a} <-> x", "between two anchors"),
    ] {
        let err = declined(source);
        assert!(err.reason.contains(reason), "{source}: {}", err.reason);
    }
}

#[test]
fn what_the_review_of_pages_and_participants_found() {
    // A note beside a message whose bars autoactivate opened.
    let d = diagram("autoactivate on\nA -> B : hi\nnote right: one\nB --> A : ok\nnote left: two");
    let notes: Vec<(usize, NotePlace)> = d
        .items
        .iter()
        .enumerate()
        .filter_map(|(at, i)| match i {
            Item::Note(n) => Some((at, n.place)),
            _ => None,
        })
        .collect();
    assert_eq!(notes.len(), 2);
    for (at, place) in notes {
        assert!(matches!(d.items[at - 1], Item::Message(_)), "{at}");
        assert!(matches!(place, NotePlace::Message(_)));
    }
    // Lost messages open no bar; at the edge the participant is the one.
    let bars = |source: &str| {
        diagram(source)
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Activate { participant, .. } => Some(format!("on {participant}")),
                Item::Deactivate { participant, .. } => Some(format!("off {participant}")),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(bars("autoactivate on\nA ->x B").is_empty());
    assert_eq!(bars("autoactivate on\nA -> B\nB -->x A"), ["on 1"]);
    assert_eq!(bars("autoactivate on\nA ->]"), ["on 0"]);
    assert_eq!(bars("autoactivate on\nA -> B\n[--> B"), ["on 1", "off 1"]);
    // Declared again, a participant keeps its first place and words.
    let d = diagram("participant A\nparticipant B\nparticipant A order -5\nA -> B");
    assert_eq!(codes(&d), ["B", "A"]);
    let d = diagram("participant P\nparticipant Q\nparticipant P [\nX\n]\nP -> Q");
    assert_eq!(
        d.participants.iter().find(|p| p.code == "P").unwrap().label,
        "P"
    );
    // A bracket closes where a `]` is not opened on its line.
    let d = diagram("participant P [\nalpha [x]\nbeta]\nP -> R : msg");
    assert_eq!(d.participants[0].label, "alpha [x]");
    assert_eq!(messages(&d).len(), 1);
    // A participant named `newpage`.
    let d = diagram("A -> B : one\nnewpage -> A : hi");
    assert!(!d.items.iter().any(|i| matches!(i, Item::NewPage { .. })));
    // A number in levels stays bold whatever the format; a sign pads.
    let d = diagram("autonumber 1.1.1 \"<b>[000]\"\nA -> B\nautonumber -5 \"000\"\nA -> B");
    let numbers: Vec<&str> = messages(&d)
        .iter()
        .map(|m| m.number.as_deref().unwrap())
        .collect();
    assert_eq!(numbers, ["<b>1.1.1</b>", "-005"]);
}

#[test]
fn numbers_in_levels_raise_and_reset() {
    let d = diagram(concat!(
        "autonumber 1.1.1\nA -> B\nB --> A\n",
        "autonumber inc A\nA -> B\n",
        "autonumber inc B\nA -> B\nB --> A\n",
        "autonumber inc A\nA -> B\n",
        "autonumber 10\nA -> B\n",
    ));
    let numbers: Vec<&str> = messages(&d)
        .iter()
        .map(|m| m.number.as_deref().unwrap())
        .collect();
    assert_eq!(
        numbers,
        [
            "<b>1.1.1</b>",
            "<b>1.1.2</b>",
            "<b>2.1.1</b>",
            "<b>2.2.1</b>",
            "<b>2.2.2</b>",
            "<b>3.1.1</b>",
            "<b>10</b>"
        ]
    );
    let d = diagram("autonumber 3 \"<b>[000]\"\nA -> B");
    assert_eq!(messages(&d)[0].number.as_deref(), Some("<b>[003]"));
}

#[test]
fn autoactivate_opens_a_bar_at_each_call() {
    let d = diagram(concat!(
        "autoactivate on\n",
        "alice -> bob : hello\n",
        "bob -> bob : self\n",
        "bill -> bob #005500 : thread\n",
        "bob -> george ** : create\n",
        "return done\n",
        "return rc\n",
        "bob --> alice : reply\n",
        "autoactivate off\n",
        "alice -> bob : plain\n",
    ));
    let name = |end: &End| match end {
        End::Participant(p) => d.participants[*p].code.clone(),
        other => format!("{other:?}"),
    };
    let seen: Vec<String> = d
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Message(m) => Some(format!("msg {}>{}", name(&m.from), name(&m.to))),
            Item::Activate {
                participant, color, ..
            } => Some(match color {
                Some(color) => format!("on {} {color}", d.participants[*participant].code),
                None => format!("on {}", d.participants[*participant].code),
            }),
            Item::Deactivate { participant, .. } => {
                Some(format!("off {}", d.participants[*participant].code))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        seen,
        [
            "msg alice>bob",
            "on bob",
            "msg bob>bob",
            "on bob",
            "msg bill>bob",
            "on bob #005500",
            "msg bob>george",
            "msg bob>bill",
            "off bob",
            "msg bob>bob",
            "off bob",
            "msg bob>alice",
            "off bob",
            "msg alice>bob",
        ]
    );
}

#[test]
fn a_note_beside_a_participant_may_leave_out_of() {
    let d = diagram("A -> B\nnote left: one\nnote left A: two\nnote right B : three");
    let places: Vec<NotePlace> = d
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Note(n) => Some(n.place),
            _ => None,
        })
        .collect();
    assert_eq!(
        places,
        [
            NotePlace::Message(Side::Left),
            NotePlace::LeftOf(0),
            NotePlace::RightOf(1)
        ]
    );
}

#[test]
fn a_slant_falls_from_sender_to_receiver() {
    let d = diagram("A ->(10) B : down\nA (20)<- B\nA -> B\nA -->(5) B");
    let falls: Vec<f32> = messages(&d).iter().map(|m| m.slant).collect();
    assert_eq!(falls, [10.0, 20.0, 0.0, 5.0]);
    assert_eq!(messages(&d)[1].from, End::Participant(1));
    for (source, reason) in [
        ("A (10)->(20) B", "not both"),
        ("A ->(1001) B", "at most"),
        ("A (10)-> B", "right before one on the left"),
        ("A <-(10) B", "right after a head on the right"),
        ("A (10)x<- B", "right before"),
        ("A -\\(10) B", "right after"),
        ("[->(10) A", "between two participants"),
        ("A ->(10)]", "between two participants"),
    ] {
        let err = declined(source);
        assert!(err.reason.contains(reason), "{source}: {}", err.reason);
    }
    // Words in parentheses are no slant.
    let d = diagram("A -> B : (10) seconds");
    assert_eq!(messages(&d)[0].slant, 0.0);
    // Between two open heads PlantUML keeps it level.
    let d = diagram("A <->(10) B\nA <<->>(10) B\nA o->(10) B");
    let falls: Vec<f32> = messages(&d).iter().map(|m| m.slant).collect();
    assert_eq!(falls, [10.0, 0.0, 10.0]);
}

#[test]
fn autonumber_formats() {
    let d = diagram(
        "autonumber\nA -> B\nA -> B\nautonumber 10 5 \"<b>[000]\"\nA -> B\nA -> B\nautonumber stop\nA -> B\nautonumber resume\nA -> B\nautonumber \"<color:#ff0000>##.\"\nA -> B",
    );
    let numbers: Vec<Option<&str>> = messages(&d).iter().map(|m| m.number.as_deref()).collect();
    assert_eq!(
        numbers,
        [
            Some("<b>1</b>"),
            Some("<b>2</b>"),
            Some("<b>[010]"),
            Some("<b>[015]"),
            None,
            Some("<b>[020]"),
            Some("<color:#ff0000>1."),
        ]
    );
}

#[test]
fn legend_and_scale_can_be_participants() {
    let d = diagram("@startuml\nlegend -> scale : hi\nlegend\n  key\nendlegend\nscale 2\n@enduml");
    let names: Vec<&str> = d.participants.iter().map(|p| p.code.as_str()).collect();
    assert_eq!(names, ["legend", "scale"]);
    assert_eq!(d.frame.legend.unwrap().text.value, "key");
    assert_eq!(d.frame.scale, Some(crate::common::Scale::Factor(2.0)));
}

#[test]
fn title_boxes_skinparams_and_footbox() {
    let d = diagram(
        "title\n  Login\n  flow\nend title\nheader draft\ncaption figure 1\nhide footbox\nbox \"Backend\" #LightBlue\n  participant API\n  database DB\nend box\nskinparam ArrowColor #ff0000\nskinparam participant {\n  BorderColor red\n  FontSize 12\n}\nAPI -> DB",
    );
    assert_eq!(d.frame.title.as_ref().unwrap().value, "Login\nflow");
    assert_eq!(d.frame.header.as_ref().unwrap().value, "draft");
    assert_eq!(d.frame.caption.as_ref().unwrap().value, "figure 1");
    assert!(!d.footbox);
    assert_eq!(d.boxes.len(), 1);
    assert_eq!(d.boxes[0].title.as_ref().unwrap().value, "Backend");
    assert_eq!(d.boxes[0].color.as_deref(), Some("#LightBlue"));
    assert_eq!(d.boxes[0].participants, [0, 1]);
    let params: Vec<(&str, &str)> = d
        .frame
        .skinparams
        .iter()
        .map(|s| (s.key.as_str(), s.value.as_str()))
        .collect();
    assert_eq!(
        params,
        [
            ("ArrowColor", "#ff0000"),
            ("participantBorderColor", "red"),
            ("participantFontSize", "12"),
        ]
    );
}

#[test]
fn declines_what_it_does_not_know() {
    for (source, line, part) in [
        ("@startuml\nclass User {\n}\n@enduml", 1, "class User"),
        ("@startuml\n[*] --> A\n@enduml", 1, "[*]"),
        ("@startuml\n:act;\n@enduml", 1, ":act;"),
        (
            "@startuml\nalt yes\nA -> B\nnewpage\nend\n@enduml",
            3,
            "inside `alt`",
        ),
        (
            "@startuml\nlegend right top\nx\nendlegend\n@enduml",
            1,
            "`top` or `bottom`",
        ),
        ("@startuml\nlegend\nx\n@enduml", 1, "no end line"),
        ("@startuml\nmainframe\n@enduml", 1, "needs a text"),
        ("@startuml\nscale 0\n@enduml", 1, "factor"),
        ("@startuml\nscale 2 inches\n@enduml", 1, "not understood"),
        ("@startuml\nA -[thickness=3]-> B\n@enduml", 1, "thickness"),
        (
            "@startuml\nparticipant A order ten\n@enduml",
            1,
            "whole number",
        ),
        ("@startuml\nparticipant A [\nx\n@enduml", 1, "no `]`"),
        ("@startuml\nA -> B foo\n@enduml", 1, "foo"),
        ("@startuml\nhide stereotype\n@enduml", 1, "hide stereotype"),
        (
            "@startuml\nautonumber\nautonumber inc AB\n@enduml",
            2,
            "takes a letter",
        ),
        (
            "@startuml\nparticipant P as Q [\nx\n]\n@enduml",
            1,
            "plain name",
        ),
        (
            "@startuml\nparticipant P [\n]\n@enduml",
            1,
            "nothing stands",
        ),
        (
            "@startuml\nparticipant A order 99999999999\n@enduml",
            1,
            "whole number",
        ),
        ("@startuml\nautoactivate maybe\n@enduml", 1, "`on` or `off`"),
    ] {
        let err = declined(source);
        assert_eq!(err.line, Some(line), "{source}: {err:?}");
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
    }
}

#[test]
fn the_examples_parse() {
    let d = diagram(include_str!("../../../../../examples/login.puml"));
    assert_eq!(codes(&d), ["User", "Web", "Auth", "Sessions"]);
    assert_eq!(messages(&d).len(), 10);
}

#[test]
fn note_bottom_and_top_without_or_with_of() {
    let source = "\
@startuml
Alice -> Bob : hi
Bob -> Charlie : ok
note bottom
  summary
end note
note top #pink : headline
note bottom of Alice : mine
@enduml
";
    let d = diagram(source);
    let notes: Vec<&Note> = d
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Note(n) => Some(n),
            _ => None,
        })
        .collect();
    assert_eq!(notes.len(), 3);
    assert_eq!(notes[0].place, NotePlace::Over(1, 2));
    assert_eq!(notes[0].text.value, "summary");
    assert_eq!(notes[1].place, NotePlace::Over(1, 2));
    assert_eq!(notes[1].color.as_deref(), Some("#pink"));
    assert_eq!(notes[1].text.value, "headline");
    assert_eq!(notes[2].place, NotePlace::Over(0, 0));
    assert_eq!(notes[2].text.value, "mine");
    assert!(crate::render(source).is_ok());

    let solo = "@startuml\nparticipant Alice\nnote bottom : solo\n@enduml\n";
    let d = diagram(solo);
    let note = d
        .items
        .iter()
        .find_map(|item| match item {
            Item::Note(n) => Some(n),
            _ => None,
        })
        .expect("note");
    assert_eq!(note.place, NotePlace::Over(0, 0));
    assert!(crate::render(solo).is_ok());

    let colored_group =
        "@startuml\nA -> B : hi\nalt <color:red>ok</color>\n  A -> B : yes\nend\n@enduml\n";
    let svg = crate::render(colored_group).expect("alt with color tag");
    assert!(svg.contains("#FF0000") || svg.contains("#ff0000"), "{svg}");
}
