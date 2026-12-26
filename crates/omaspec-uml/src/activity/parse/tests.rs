/// A partition's color after a wide space (`\u{a0}`) is read past
/// the whole character.
#[test]
fn a_partition_s_color_after_a_wide_space() {
    let source = "@startuml\npartition Work\u{a0}#pink {\n:a;\n}\n@enduml\n";
    let _ = crate::parse(source);
}

use super::*;
use crate::source::body;

fn diagram(source: &str) -> Diagram {
    parse(&body(source).unwrap().1).unwrap_or_else(|e| panic!("{e:?}"))
}

fn declined(source: &str) -> Declined {
    parse(&body(source).unwrap().1).expect_err("should decline")
}

/// The flow as a short text: `A(text)`, `if[test?label: …|…]`, ….
fn outline(flow: &Flow) -> String {
    let steps: Vec<String> = flow
        .steps
        .iter()
        .map(|s| {
            let arrow = match &s.arrow {
                Some(Arrow { label: Some(l), .. }) => format!("-{}->", l.value),
                Some(_) => "->".into(),
                None => String::new(),
            };
            let node = match &s.node {
                Node::Start => "start".into(),
                Node::Stop => "stop".into(),
                Node::End => "end".into(),
                Node::Detach => "detach".into(),
                Node::Label { name } => format!("label {name}"),
                Node::Goto { name } => format!("goto {name}"),
                Node::Connector { text, .. } => format!("({})", text.value),
                Node::Switch { test, cases, .. } => format!(
                    "switch({})[{}]",
                    test.value,
                    cases
                        .iter()
                        .map(|c| format!(
                            "{}:{}",
                            c.label.as_ref().map_or("", |l| l.value.as_str()),
                            outline(&c.flow)
                        ))
                        .collect::<Vec<_>>()
                        .join("|")
                ),
                Node::Action { text, note, .. } => match note {
                    Some(n) => format!("A({};note {})", text.value, n.text.value),
                    None => format!("A({})", text.value),
                },
                Node::If {
                    branches,
                    otherwise,
                    ..
                } => {
                    let mut parts: Vec<String> = branches
                        .iter()
                        .map(|b| {
                            format!(
                                "{}{}?{}:{}",
                                b.incoming
                                    .as_ref()
                                    .map_or(String::new(), |i| format!("({})", i.value)),
                                b.test.as_ref().map_or("", |t| t.value.as_str()),
                                b.label.as_ref().map_or("", |t| t.value.as_str()),
                                outline(&b.flow)
                            )
                        })
                        .collect();
                    parts.push(format!(
                        "else {}:{}",
                        otherwise.label.as_ref().map_or("", |t| t.value.as_str()),
                        outline(&otherwise.flow)
                    ));
                    format!("if[{}]", parts.join("|"))
                }
                Node::While {
                    test,
                    yes,
                    body,
                    out,
                    backward,
                } => format!(
                    "while[{}?{}:{}:{}{}]",
                    test.value,
                    yes.as_ref().map_or("", |t| t.value.as_str()),
                    outline(body),
                    out.as_ref().map_or("", |t| t.value.as_str()),
                    backward
                        .as_ref()
                        .map_or(String::new(), |b| format!(";back {}", b.text.value))
                ),
                Node::Repeat {
                    start,
                    body,
                    backward,
                    test,
                    yes,
                    out,
                    ..
                } => format!(
                    "repeat[{}{}{}:{}?{}:{}]",
                    start
                        .as_ref()
                        .map_or(String::new(), |t| format!("({}) ", t.value)),
                    outline(body),
                    backward
                        .as_ref()
                        .map_or(String::new(), |b| format!(" back({})", b.text.value)),
                    test.as_ref().map_or("", |t| t.value.as_str()),
                    yes.as_ref().map_or("", |t| t.value.as_str()),
                    out.as_ref().map_or("", |t| t.value.as_str())
                ),
                Node::Group { title, flow, .. } => {
                    format!("group[{}:{}]", title.value, outline(flow))
                }
                Node::Parallel {
                    kind, flows, label, ..
                } => format!(
                    "{kind:?}[{}]{}",
                    flows.iter().map(outline).collect::<Vec<_>>().join("|"),
                    label.as_ref().map_or(String::new(), |l| l.value.clone())
                ),
            };
            format!("{arrow}{node}@{}", s.lane)
        })
        .collect();
    let out = match &flow.out {
        Some(Arrow { label: Some(l), .. }) => format!(" -{}->", l.value),
        Some(_) => " ->".into(),
        None => String::new(),
    };
    format!("{}{out}", steps.join(" "))
}

#[test]
fn actions_and_ends() {
    let d = diagram(
        "@startuml\ntitle T\nstart\n:one;\n#pink:two;\n:three\nlines\n\nwith blank;\n:a; b;\nstop\nend\nkill\ndetach;\n@enduml",
    );
    assert_eq!(
        outline(&d.flow),
        "start@0 A(one)@0 A(two)@0 A(three\nlines\n\nwith blank)@0 A(a; b)@0 stop@0 end@0 detach@0 detach@0"
    );
    let Node::Action { color, .. } = &d.flow.steps[2].node else {
        panic!()
    };
    assert_eq!(color.as_deref(), Some("#pink"));
    assert_eq!(d.flow.steps[3].line, 5);
    assert_eq!(d.frame.title.as_ref().unwrap().value, "T");
}

/// The shapes and colors an action's end may give, as PlantUML's own
/// examples write them.
#[test]
fn an_action_ends_with_a_shape_or_a_color() {
    let d = diagram(
        "@startuml\n:in; <<input>>\n:out; <<Output>>\n:call(o)\non two lines; <<procedure>>\n:ok; <<#palegreen>>\n:wait<\n:send>\n:p|\n:s/\n:l\\\n:c}\n:t]\n:obj; <<object>>\n:got; <<acceptEvent>>\n@enduml",
    );
    let shapes: Vec<(ActionShape, Option<String>)> = d
        .flow
        .steps
        .iter()
        .map(|s| match &s.node {
            Node::Action { shape, color, .. } => (*shape, color.clone()),
            other => panic!("{other:?}"),
        })
        .collect();
    use ActionShape::*;
    let plain = |shape| (shape, None);
    assert_eq!(
        shapes,
        [
            plain(Input),
            plain(Output),
            plain(Procedure),
            (Plain, Some("#palegreen".to_owned())),
            plain(Input),
            plain(Output),
            plain(Procedure),
            plain(Save),
            plain(Load),
            plain(Continuous),
            plain(Task),
            plain(Object),
            plain(AcceptEvent),
        ]
    );
    let Node::Action { text, .. } = &d.flow.steps[2].node else {
        panic!()
    };
    assert_eq!(text.value, "call(o)\non two lines");
    let err = declined("@startuml\n:tick; <<timeEvent>>\n@enduml");
    assert!(err.reason.contains("<<timeEvent>>"), "{}", err.reason);
    // A shape and a color in brackets one after the other, either way
    // round, as PlantUML 1.2026 reads them; two shapes decline.
    for source in [
        "@startuml\n:in; <<input>> <<#yellow>>\n@enduml",
        "@startuml\n:in; <<#yellow>> <<input>>\n@enduml",
    ] {
        let d = diagram(source);
        let Node::Action { shape, color, .. } = &d.flow.steps[0].node else {
            panic!()
        };
        assert_eq!(
            (*shape, color.as_deref()),
            (Input, Some("#yellow")),
            "{source}"
        );
    }
    let err = declined("@startuml\n:in; <<input>> <<output>>\n@enduml");
    assert!(err.reason.contains("one shape"), "{}", err.reason);
    // Creole and HTML at the end of a line do not end an action.
    let d = diagram(
        "@startuml\n:a //italics//\n<b>bold</b>\nicon <&star>\nsee [[link]]\n| a | b |\ndone;\n@enduml",
    );
    assert_eq!(d.flow.steps.len(), 1);
    // One letter or digit, as PlantUML takes it, `;` after it or not.
    let d = diagram("@startuml\n(A);\n#red:(x);\n@enduml");
    assert_eq!(outline(&d.flow), "(A)@0 (x)@0");
    let err = declined("@startuml\n(AB)\n@enduml");
    assert!(err.reason.contains("one letter or digit"), "{}", err.reason);
    // After a plain colon it is an action that reads so.
    let d = diagram("@startuml\n:(y);\n:(retry);\n:(w)\nmore;\n@enduml");
    assert_eq!(outline(&d.flow), "A((y))@0 A((retry))@0 A((w)\nmore)@0");
    // A connector in a color of its own is no action.
    let d = diagram("@startuml\nstart\n#blue:(B)\n(C)\n@enduml");
    assert_eq!(outline(&d.flow), "start@0 (B)@0 (C)@0");
    let Node::Connector { text, color } = &d.flow.steps[1].node else {
        panic!()
    };
    // Its name stands in the brackets.
    assert_eq!((text.col, color.as_deref()), (Some(7), Some("#blue")));
}

/// PlantUML's lists of actions, and a long action whose first line
/// looks like an actor.
#[test]
fn lists_and_long_actions() {
    let d = diagram("@startuml\n- one\n* two\n->go;\n-   three\n@enduml");
    assert_eq!(outline(&d.flow), "A(one)@0 A(two)@0 -go->A(three)@0");
    let err = declined("@startuml\n* one\n** two\n@enduml");
    assert_eq!(err.line, Some(2));
    let lines = |text: &'static str| body(text).unwrap().1;
    assert!(is_activity(&lines(
        "@startuml\n:Title:\n  more text;\n@enduml"
    )));
    assert!(is_activity(&lines("@startuml\n- one\n@enduml")));
    assert!(!is_activity(&lines(
        "@startuml\n:User: as U\n(Login)\n@enduml"
    )));
    assert!(!is_activity(&lines("@startuml\nA -> B\n--\n@enduml")));
    // A kind of class after the dash is an item where another makes the
    // list, and alone a private class, as PlantUML reads it.
    let d = diagram("@startuml\n- entity check\n- first step\n@enduml");
    assert_eq!(outline(&d.flow), "A(entity check)@0 A(first step)@0");
    assert!(!is_activity(&lines("@startuml\n- exception Oops\n@enduml")));
}

#[test]
fn conditions_in_every_form() {
    let d = diagram(
        "if (a (b)) then (yes)\n:x;\n(no) elseif (c) then (yes)\n:y;\nelse if (d)\nelse (other)\n:z;\nendif\nif (e) is (ok) then\nendif\nif (f)\n:w;\nelse\nend if",
    );
    assert_eq!(
        outline(&d.flow),
        "if[a (b)?yes:A(x)@0|(no)c?yes:A(y)@0|d?:|else other:A(z)@0]@0 if[e?ok:|else :]@0 if[f?:A(w)@0|else :]@0"
    );
}

#[test]
fn loops_and_parallels() {
    let d = diagram(
        "while (more?) is (yes)\n:work;\nendwhile (no)\nwhile (x)\nend while\nrepeat\n:try;\nrepeat while (again?) is (yes) not (no)\nrepeat\nrepeat while\nrepeat\nrepeat while (r) not (done)\nfork\n:a;\nfork again\n:b;\nend fork\nfork\nend merge\nsplit\n:c;\nsplit again\nsplit end",
    );
    assert_eq!(
        outline(&d.flow),
        "while[more??yes:A(work)@0:no]@0 while[x?::]@0 repeat[A(try)@0:again??yes:no]@0 repeat[:?:]@0 repeat[:r?:done]@0 Fork[A(a)@0|A(b)@0]@0 Merge[]@0 Split[A(c)@0|]@0"
    );
}

#[test]
fn arrows_notes_and_swimlanes() {
    let d = diagram(
        "|#AntiqueWhite|Dev|\n|QA| Quality\n|Dev|\nstart\n-> go;\n:build;\nnote right: fast\n-[#red,dashed]->\n|QA|\n:test;\nnote\n  two\n  lines\nend note\n-> first\nsecond;\nif (ok?) then (yes)\n:ship;\n-> out;\nendif\n-> done;",
    );
    assert_eq!(
        outline(&d.flow),
        "start@0 -go->A(build;note fast)@0 ->A(test;note two\nlines)@1 -first\nsecond->if[ok??yes:A(ship)@1 -out->|else :]@1 -done->"
    );
    assert_eq!(d.lanes.len(), 2);
    assert_eq!(d.lanes[0].color.as_deref(), Some("#AntiqueWhite"));
    assert_eq!(d.lanes[1].title.value, "Quality");
    let arrow = d.flow.steps[2].arrow.as_ref().unwrap();
    assert_eq!(
        (arrow.color.as_deref(), arrow.style),
        (Some("#red"), LineStyle::Dashed)
    );
    let Node::Action {
        note: Some(note), ..
    } = &d.flow.steps[1].node
    else {
        panic!()
    };
    assert!(note.right);
}

/// `package`, `rectangle` and `card` are frames as `partition` is, each
/// drawn as PlantUML draws it, closed by `}`.
#[test]
fn frames_of_every_kind() {
    let d = diagram(
        "package P {\n:a;\n}\nrectangle R {\n:b;\n}\ncard C {\n:c;\n}\npartition Q {\n:d;\n}",
    );
    let kinds: Vec<FrameKind> = d
        .flow
        .steps
        .iter()
        .map(|step| match &step.node {
            Node::Group { kind, .. } => *kind,
            other => panic!("{other:?}"),
        })
        .collect();
    use FrameKind::*;
    assert_eq!(kinds, [Package, Rectangle, Card, Partition]);
    let err = declined("package P {\n:a;\nend fork");
    assert!(
        err.reason.contains("`package` needs its `}`"),
        "{}",
        err.reason
    );
}

/// A `while` takes a `backward` action on its way back; a note after
/// it is the body's last action's, as PlantUML puts it; anything else
/// but `endwhile` after it declines.
#[test]
fn a_while_takes_a_backward() {
    let d = diagram(
        "while (x?) is (yes)\n:a;\n(again) backward :log; (next)\nnote right: n\nendwhile (no)",
    );
    assert_eq!(
        outline(&d.flow),
        "while[x??yes:A(a;note n)@0:no;back log]@0"
    );
    let Node::While {
        backward: Some(back),
        ..
    } = &d.flow.steps[0].node
    else {
        panic!()
    };
    assert_eq!(
        (
            back.incoming.as_ref().unwrap().value.as_str(),
            back.outgoing.as_ref().unwrap().value.as_str()
        ),
        ("again", "next")
    );
    let err = declined("while (x?)\n:a;\nbackward :log;\n:b;\nendwhile");
    assert!(
        err.reason.contains("`endwhile` after `backward`"),
        "{}",
        err.reason
    );
}

/// A `switch` holds a flow for each `case`, its words as the label;
/// a step before the first case, or no case at all, declines.
#[test]
fn a_switch_holds_its_cases() {
    let d = diagram(
        "start\nswitch (kind?)\ncase ( a )\n  :A;\ncase (b)\ncase (c)\n  :C;\n  stop\nENDSWITCH\n:after;",
    );
    assert_eq!(
        outline(&d.flow),
        "start@0 switch(kind?)[a:A(A)@0|b:|c:A(C)@0 stop@0]@0 A(after)@0"
    );
    for (source, part) in [
        ("switch (x)\n:a;\ncase (y)\nendswitch", "first `case`"),
        ("switch (x)\nendswitch", "needs a `case`"),
        ("case (y)", "no `switch` is open"),
        ("switch (x)\ncase (y)\nend switch", "ends with `endswitch`"),
        ("switch (x)\ncase (y)\nendswitch;", "nothing goes after"),
        (
            "switch (x)\ncase (y)\nendswitch (done)",
            "nothing goes after",
        ),
        ("switch x\ncase (y)\nendswitch", "switch (test)"),
        ("switch (x);\ncase (y)\nendswitch", "switch (test)"),
        ("switch (x)\ncase (y);\nendswitch", "case (words)"),
    ] {
        let err = declined(source);
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
        assert!(err.refused, "{source}");
    }
    let err = declined("switch (x)\n-> on;\ncase (y)\nendswitch");
    assert!(
        err.reason.contains("arrow before the first"),
        "{}",
        err.reason
    );
}

/// A floating note is a note; one before the first action of its flow
/// is that action's, one after a group its last action's.
#[test]
fn a_note_finds_its_action() {
    let d = diagram(
        "start\n:a;\nfloating note left: aside\npartition P {\n  note\n    first\n  end note\n  :b;\n  :c;\n}\nnote right: after\n",
    );
    assert_eq!(
        outline(&d.flow),
        "start@0 A(a;note aside)@0 group[P:A(b;note first)@0 A(c;note after)@0]@0"
    );
    let Node::Group { flow, .. } = &d.flow.steps[2].node else {
        panic!()
    };
    let Node::Action { note, .. } = &flow.steps[0].node else {
        panic!()
    };
    assert_eq!(note.as_ref().unwrap().text.value, "first");
    for (source, part) in [
        ("start\nnote: before\nstop", "follow an action"),
        ("note: before\nif (x) then\nendif", "comes before an action"),
        ("note: never", "comes before an action"),
    ] {
        let err = declined(source);
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
    }
    // A note waits for an action in its own flow only: where that ends,
    // or the swimlane changes, first, it declines, never going to an
    // action elsewhere.
    for source in [
        "start\nif (x) then\nnote right: n\nelse\n:b;\nendif",
        "start\nif (x) then\nnote right: n\nelseif (y) then\n:b;\nendif",
        "start\nif (x) then\nnote right: n\nendif\n:after;",
        "start\nfork\nnote right: n\nfork again\n:b;\nend fork",
        "start\nfork\n:a;\nfork again\nnote right: n\nend fork\n:after;",
        "start\nwhile (x)\nnote right: n\nendwhile\n:after;",
        "start\nrepeat\nnote right: n\nrepeat while (x)\n:after;",
        "start\nrepeat\nnote right: n\nbackward :x;\nrepeat while (x)\n:after;",
        "start\npartition P {\nnote right: n\n}\n:after;",
        "start\n:a;\npartition P {\n}\nnote right: n\n:b;",
        "start\nswitch (x)\ncase (a)\nnote right: n\ncase (b)\n:b;\nendswitch",
        "|A|\nstart\n|B|\nnote right: n\n|A|\n:a;",
    ] {
        let err = declined(source);
        assert!(err.reason.contains("an action"), "{source}: {}", err.reason);
    }
    // A floating note after `backward` is its action's, as a note is.
    let d = diagram("repeat\n:a;\nbackward :b;\nfloating note right: n\nrepeat while (x)");
    let Node::Repeat {
        backward: Some(backward),
        ..
    } = &d.flow.steps[0].node
    else {
        panic!()
    };
    assert_eq!(backward.note.as_ref().unwrap().text.value, "n");
}

#[test]
fn end_fork_takes_its_words() {
    let d = diagram("fork\n:a;\nfork again\n:b;\nend fork {or}");
    assert_eq!(outline(&d.flow), "Fork[A(a)@0|A(b)@0]{or}@0");
    let Node::Parallel {
        label: Some(label), ..
    } = &d.flow.steps[0].node
    else {
        panic!()
    };
    // They stand after `end fork`.
    assert_eq!((label.line, label.col), (4, Some(9)));
    let d = diagram("fork\n:a;\nfork again\n:b;\nfork end {and};");
    assert_eq!(outline(&d.flow), "Fork[A(a)@0|A(b)@0]{and}@0");
}

#[test]
fn a_hidden_arrow_is_an_arrow_style() {
    let d = diagram("split\n-[hidden]->\n:A;\nsplit again\n-[hidden]-> x;\n:B;\nend split");
    let Node::Parallel { flows, .. } = &d.flow.steps[0].node else {
        panic!()
    };
    for flow in flows {
        let arrow = flow.steps[0].arrow.as_ref().unwrap();
        assert_eq!(arrow.style, LineStyle::Hidden);
    }
}

/// A loop that starts with an action, on its line or on more, and a
/// note after its `backward`.
#[test]
fn a_repeat_starts_with_an_action() {
    let d = diagram(
        "repeat :Enter data;\n:Submit;\nbackward :Warning;\nnote right: check it\nrepeat while (Valid?) is (No) not (Yes)\nrepeat :first\nline;\nrepeat while",
    );
    assert_eq!(
        outline(&d.flow),
        "repeat[(Enter data) A(Submit)@0 back(Warning):Valid??No:Yes]@0 repeat[(first\nline) :?:]@0"
    );
    let Node::Repeat {
        backward: Some(b), ..
    } = &d.flow.steps[0].node
    else {
        panic!()
    };
    let note = b.note.as_ref().unwrap();
    assert!(note.right && note.text.value == "check it");
    for (source, part) in [
        ("repeat :a; <<input>>\nrepeat while", "a shape or a color"),
        ("repeat x\nrepeat while", "`repeat x` is not supported yet"),
        (
            "repeat\nbackward :b;\nnote right: n\nnote left: m\nrepeat while",
            "one note",
        ),
    ] {
        let err = declined(source);
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
    }
}

#[test]
fn backward_in_repeat() {
    let d = diagram(
        "repeat\n:try;\nbackward :wait;\nrepeat while (failed?)\nrepeat\n(late) backward:retry; (again)\nrepeat while",
    );
    assert_eq!(
        outline(&d.flow),
        "repeat[A(try)@0 back(wait):failed??:]@0 repeat[ back(retry):?:]@0"
    );
    let Node::Repeat {
        backward: Some(b), ..
    } = &d.flow.steps[1].node
    else {
        panic!()
    };
    let labels = (b.incoming.as_ref(), b.outgoing.as_ref());
    assert_eq!(
        (
            labels.0.unwrap().value.as_str(),
            labels.1.unwrap().value.as_str()
        ),
        ("late", "again")
    );
}

#[test]
fn partitions_and_groups() {
    let d = diagram(
        "partition Order {\n:take;\n}\npartition #pink \"Two words\" {\n}\npartition Late #aqua\n:x;\nend group\ngroup g\npartition inner {\n:deep;\n}\nend group",
    );
    let groups: Vec<(String, Option<String>, usize)> = d
        .flow
        .steps
        .iter()
        .map(|s| match &s.node {
            Node::Group {
                title, color, flow, ..
            } => (title.value.clone(), color.clone(), flow.steps.len()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        groups,
        [
            ("Order".into(), None, 1),
            ("Two words".into(), Some("#pink".into()), 0),
            ("Late".into(), Some("#aqua".into()), 1),
            ("g".into(), None, 1),
        ]
    );
}

#[test]
fn tells_activity_from_sequence() {
    for (source, activity) in [
        ("A -> B\nB --> A", false),
        ("participant X\n|||\nX -> X", false),
        (":hello;", true),
        (":hello: more;", true),
        (":User:", false),
        (":User: as Clerk", false),
        (":User: --> (Login)", false),
        ("start\nA -> B", true),
        ("|Lane|\n:x;", true),
        ("if(x)\nendif", true),
        ("#red:x;", true),
    ] {
        let lines = body(source).unwrap().1;
        assert_eq!(is_activity(&lines), activity, "{source}");
    }
}

/// PlantUML ends a block left open with the diagram, the innermost
/// first; the diagram is the one with every block closed, and says
/// which ones were not.
#[test]
fn a_block_left_open_ends_with_the_diagram() {
    let open = diagram("start\nif (a)\n:x;\nelse\nwhile (b)\n:y;");
    let mut closed = diagram("start\nif (a)\n:x;\nelse\nwhile (b)\n:y;\nendwhile\nendif");
    // The unclosed `if` has no `endif` line, so its synthetic close carries
    // the opening line rather than the explicit `endif` line.
    if let Node::If { end_line, .. } = &mut closed.flow.steps[1].node {
        assert_eq!(*end_line, 7);
        *end_line = 1;
    }
    assert_eq!(open.flow, closed.flow);
    let keywords: Vec<&str> = open.unclosed.iter().map(|(_, k)| *k).collect();
    assert_eq!(keywords, ["while", "if"]);
    assert!(open.unclosed[0].0 > open.unclosed[1].0);
    assert!(closed.unclosed.is_empty());
    for source in [
        "start\nrepeat\n:x;",
        "start\nfork\n:x;\nfork again\n:y;",
        "start\nsplit\n:x;",
        "start\npartition P {\n:x;",
    ] {
        assert_eq!(diagram(source).unclosed.len(), 1, "{source}");
    }
}

#[test]
fn declines_what_it_does_not_draw() {
    let deep = "if (x)\n".repeat(101);
    for (source, line, part) in [
        ("start\nendif", 1, "no `if` is open"),
        ("if (a)\nelse\nelse\nendif", 2, "`else` after `else`"),
        ("if (a)\nfork\nendif", 2, "`fork` needs its `end fork`"),
        ("while (a)\nrepeat while", 1, "`while` needs its `endwhile`"),
        (":x;\n|A|", 1, "first swimlane"),
        ("|A|\nwhile (x)\n|B|\nendwhile", 2, "inside `while`"),
        ("start\nnote right: x", 1, "follow an action"),
        (":x; <<trigger>>", 0, "`<<trigger>>`"),
        (":x\ny", 0, "`;`"),
        ("start\n}", 1, "no `group` is open"),
        ("partition P {\nif (x)\n}", 2, "`if` needs its `endif`"),
        ("|A|\npartition P {\n|B|\n}", 2, "inside `partition`"),
        ("partition P <<s>> {\n}", 0, "stereotype"),
        ("start\nbackward :x;", 1, "no `repeat` is open"),
        (
            "repeat\nbackward :x;\n:y;\nrepeat while",
            2,
            "after `backward`",
        ),
        (
            "repeat\n(-[#red]-> a) backward :x;\nrepeat while",
            1,
            "colors",
        ),
        ("repeat\nbackward :x\nrepeat while", 1, "several lines"),
        ("repeat\nbackward x;\nrepeat while", 1, "`backward :text;`"),
        ("(*) --> \"x\"", 0, "old activity syntax"),
        ("fork\nend fork or", 1, "`end fork {and}` is"),
        ("start\nfoo bar", 1, "foo bar"),
        (deep.as_str(), 100, "nested"),
    ] {
        let err = declined(source);
        assert_eq!(err.line, Some(line), "{source}: {err:?}");
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
    }
}

#[test]
fn floating_notes_attach_to_any_step_and_stack() {
    for source in [
        "@startuml\nstart\nfloating note left: after start\n:A;\nstop\n@enduml\n",
        "@startuml\nstart\n:A;\nstop\nfloating note left: after stop\n@enduml\n",
        "@startuml\nfloating note left: before start\nstart\n:A;\nstop\n@enduml\n",
        "@startuml\nstart\nif (ok?) then (yes)\n  :A;\nendif\nfloating note right: after if\nstop\n@enduml\n",
        "@startuml\nstart\nfork\n  :A;\nfork again\n  :B;\nend fork\nfloating note right: after fork\nstop\n@enduml\n",
        "@startuml\nstart\n:A;\nfloating note left: one\nfloating note right: two\nstop\n@enduml\n",
    ] {
        assert!(crate::render(source).is_ok(), "{source}");
    }
}
