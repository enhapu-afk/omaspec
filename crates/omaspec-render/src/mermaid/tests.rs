use super::*;

/// Every kind with a drawer of its own is a kind to lint and to the
/// refusal of an unknown head (REQ-089): its words are among those
/// `omaspec_core::mermaid_head` takes.
#[test]
fn every_drawer_s_header_names_a_kind() {
    for native in NATIVE {
        for header in native.headers {
            assert!(
                omaspec_core::mermaid_head::kind_of(header).is_some(),
                "{header} is no kind to omaspec_core::mermaid_head"
            );
        }
    }
}

/// A Mermaid machine without a state on its ring is told so, as the
/// engine says it, not that it is no state diagram.
#[test]
fn a_ring_that_cannot_be_drawn_says_why() {
    let Err(RenderError::Unavailable { reason, .. }) =
        render_orbit("stateDiagram-v2\n    [*] --> [*]\n")
    else {
        panic!("no ring to draw");
    };
    assert!(reason.contains("needs a state on its ring"), "{reason}");
    let (svg, map) =
        render_orbit("stateDiagram-v2\n    [*] --> Idle\n    Idle --> Busy : go\n").unwrap();
    assert!(svg.contains("Idle") && map.transitions.len() == 2);
}

/// Found by fuzzing (2026-11-18): a state written inside itself, in a
/// diagram Omaspec's own engine declines, is refused by name; mmdr
/// took more than four gigabytes laying it out. The same state twice,
/// each time with states of its own, is drawn.
#[test]
fn a_state_inside_itself_is_refused_before_mmdr_lays_it_out() {
    let nested = "stateDiagram-v1\n    direct] --> Draft\n    state Review {\n    state Review {\n    state Review {\n    state Review {\n    state Review {\n        [*] --> Readin[g\n        Reading --> Cobmit\n    statmmenting : remark\n    Draft --> Review : submit\n    state Review {\n    Re%iew --> Merged : approve\n";
    match render(nested) {
        Err(RenderError::Diagram { message, .. }) => {
            assert_eq!(
                message,
                "`Review` is opened inside itself: a box cannot stand inside itself"
            );
        }
        other => panic!("{other:?}"),
    }
    let twice = "stateDiagram-v1\n    direct] --> Draft\n    state Review {\n        [*] --> A\n    }\n    state Review {\n        [*] --> B\n    }\n";
    assert!(render(twice).is_ok());
    // Written once with a line to itself inside: mmdr draws it.
    let once = "stateDiagram-v1\n    direct] --> Draft\n    state Review {\n        [*] --> Reading\n        Reading --> Review : again\n    }\n";
    assert!(render(once).is_ok());
}

#[test]
fn renders_a_sequence() {
    let svg = render("sequenceDiagram\n  Alice->>Bob: hi\n").unwrap();
    assert!(svg.contains("<svg"));
    assert!(svg.contains("Alice"));
}

/// A flowchart curves its lines as Mermaid does, unless its `curve` is
/// linear or a step.
#[test]
fn flowchart_lines_curve_unless_linear() {
    let body = "flowchart TD\n  A --> B\n  A --> C\n  B --> D\n  C --> D\n";
    let curved = render(body).unwrap();
    assert!(curves(&curved), "{curved}");
    let linear = render(&format!(
        "%%{{init: {{\"flowchart\": {{\"curve\": \"linear\"}}}}}}%%\n{body}"
    ))
    .unwrap();
    assert!(!curves(&linear) && linear.contains("<polyline"), "{linear}");
}

/// Whether a path of `svg` turns in a curve.
fn curves(svg: &str) -> bool {
    svg.split("<path d=\"")
        .skip(1)
        .any(|rest| rest.split('"').next().is_some_and(|d| d.contains(" C")))
}

/// A flowchart's `padding` widens the room around a box's words, its
/// `diagramPadding` the room around the diagram (REQ-111); Mermaid's
/// own 15 is Omaspec's own room, and a layout ELK is drawn as any.
#[test]
fn a_flowchart_s_padding_is_carried_out() {
    let body = "flowchart LR\n  A[Start here] --> B[Stop]\n";
    let with = |init: &str| render(&format!("%%{{init: {{{init}}}}}%%\n{body}")).unwrap();
    let first_rect = |svg: &str| -> (f32, f32) {
        let rect = svg.split("<rect").nth(2).unwrap();
        let number = |name: &str| -> f32 {
            let at = rect.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
            rect[at..].split('"').next().unwrap().parse().unwrap()
        };
        (number("width"), number("height"))
    };
    let size = |svg: &str| -> (f32, f32) {
        let view = svg
            .split("viewBox=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap();
        let numbers: Vec<f32> = view.split(' ').map(|n| n.parse().unwrap()).collect();
        (numbers[2], numbers[3])
    };
    let strip_lines = |svg: &str| omaspec_uml::remap_source_lines(svg, |_| None);
    let plain = render(body).unwrap();
    assert_eq!(
        strip_lines(&with("\"flowchart\": {\"padding\": 15}")),
        strip_lines(&plain)
    );
    let roomy = with("\"flowchart\": {\"padding\": 45}");
    let (box_plain, box_roomy) = (first_rect(&plain), first_rect(&roomy));
    assert!(
        box_roomy.0 > box_plain.0 + 40.0 && box_roomy.1 > box_plain.1 + 20.0,
        "{box_plain:?} {box_roomy:?}"
    );
    let framed = with("\"flowchart\": {\"diagramPadding\": 60}");
    let (small, large) = (size(&plain), size(&framed));
    assert!(
        (large.0 - small.0 - 100.0).abs() < 0.5 && (large.1 - small.1 - 100.0).abs() < 0.5,
        "{small:?} {large:?}"
    );
    assert_eq!(
        strip_lines(&with("\"layout\": \"elk\"")),
        strip_lines(&plain)
    );
}

/// A flowchart's `nodeSpacing` moves the boxes of a rank apart, its
/// `rankSpacing` the ranks (REQ-110); Mermaid's own 50 is Omaspec's own
/// room.
#[test]
fn a_flowchart_s_spacing_is_carried_out() {
    let body = "flowchart TD\n  A --> B\n  A --> C\n";
    let with = |init: &str| {
        render(&format!(
            "%%{{init: {{\"flowchart\": {{{init}}}}}}}%%\n{body}"
        ))
        .unwrap()
    };
    // The boxes, the paper's rectangle left out: x, y, width, height.
    let boxes = |svg: &str| -> Vec<(f32, f32, f32, f32)> {
        svg.split("<rect")
            .skip(2)
            .map(|rect| {
                let number = |name: &str| -> f32 {
                    let at = rect.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
                    rect[at..].split('"').next().unwrap().parse().unwrap()
                };
                (number("x"), number("y"), number("width"), number("height"))
            })
            .collect()
    };
    // Across between B and C, along between A and B.
    let gaps = |svg: &str| {
        let at = boxes(svg);
        let (a, b, c) = (at[0], at[1], at[2]);
        let (left, right) = if b.0 < c.0 { (b, c) } else { (c, b) };
        (right.0 - left.0 - left.2, b.1 - a.1 - a.3)
    };
    let plain = render(body).unwrap();
    assert_eq!(
        omaspec_uml::remap_source_lines(&with("\"nodeSpacing\": 50, \"rankSpacing\": 50"), |_| {
            None
        }),
        omaspec_uml::remap_source_lines(&plain, |_| None)
    );
    let (across, along) = gaps(&plain);
    let (wide, _) = gaps(&with("\"nodeSpacing\": 150"));
    assert!((wide - 3.0 * across).abs() < 1.0, "{across} {wide}");
    let (_, deep) = gaps(&with("\"rankSpacing\": 150"));
    assert!(deep > along + 40.0, "{along} {deep}");
}

#[test]
fn renders_inside_a_fence() {
    assert!(render("```mermaid\npie\n  \"a\": 1\n```\n").is_ok());
}

#[test]
fn joins_a_multi_line_init() {
    let body = "%%{init: {\n  \"theme\": \"forest\"\n}}%%\nflowchart LR\n  A --> B";
    let joined = one_line_init(body);
    assert_eq!(
        joined,
        "%%{init: { \"theme\": \"forest\" }}%%\n\n\nflowchart LR\n  A --> B"
    );
    assert!(render(body).is_ok());
}

#[test]
fn applies_the_init_theme_and_its_variables() {
    let plain = render("flowchart LR\n  A --> B\n").unwrap();
    let dark = render("%%{init: {'theme': 'dark'}}%%\nflowchart LR\n  A --> B\n").unwrap();
    assert_ne!(plain, dark);
    let colored = render(
        "%%{init: {\"themeVariables\": {\"primaryColor\": \"#123456\", \"background\": \"#0a0b0c\", \"fontSize\": \"20px\"}}}%%\nflowchart LR\n  A --> B\n",
    )
    .unwrap();
    let lower = colored.to_ascii_lowercase();
    assert!(
        lower.contains("#123456") && lower.contains("#0a0b0c"),
        "{colored}"
    );
    assert!(colored.contains("20"));
    let pie = render(
        "%%{init: {\"themeVariables\": {\"pie1\": \"#112233\", \"pieOpacity\": 1}}}%%\npie\n\"A\" : 1\n",
    )
    .unwrap();
    assert!(pie.to_ascii_lowercase().contains("#112233"), "{pie}");
}

#[test]
fn the_font_and_the_front_matter_s_settings_are_carried_out() {
    // The font as Mermaid's configuration names it, not only as a
    // variable of the theme.
    let mono =
        render("%%{init: {\"fontFamily\": \"DejaVu Sans Mono\"}}%%\nflowchart LR\n  A --> B\n")
            .unwrap();
    assert!(mono.contains("DejaVu Sans Mono"), "{mono}");
    // The `config:` of the front matter, and a directive over it.
    let front =
        "---\nconfig:\n  theme: forest\n  themeVariables:\n    primaryColor: \"#123456\"\n---\n";
    let chart = "flowchart LR\n  A --> B\n";
    let colored = render(&format!("{front}{chart}")).unwrap();
    assert!(colored.contains("#123456"), "{colored}");
    let over = render(&format!(
        "{front}%%{{init: {{\"themeVariables\": {{\"primaryColor\": \"#654321\"}}}}}}%%\n{chart}"
    ))
    .unwrap();
    assert!(
        over.contains("#654321") && !over.contains("#123456"),
        "{over}"
    );
}

#[test]
fn reports_errors_with_lines() {
    let err = render("flowchart TD\n  subgraph S\n  A --> B\n").unwrap_err();
    let RenderError::Diagram { line, .. } = err else {
        panic!("{err:?}");
    };
    assert_eq!(line, Some(1));
    let fenced = render("```mermaid\nflowchart TD\n  subgraph S\n  A --> B\n```").unwrap_err();
    let RenderError::Diagram { line, .. } = fenced else {
        panic!("{fenced:?}");
    };
    assert_eq!(line, Some(2));
    // mmdr quotes its copy, where a `'` is masked: the edge is found
    // on its line all the same.
    let err = render("flowchart TD\n  A[it's] --> B -->\n").unwrap_err();
    let RenderError::Diagram { line, message, .. } = err else {
        panic!("{err:?}");
    };
    assert_eq!(line, Some(1), "{message}");
    assert!(message.contains("it's"), "{message}");
}

/// The words drawn in `svg`, each once, in order.
fn drawn_words(svg: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for piece in svg
        .split('<')
        .filter(|p| p.starts_with("text") || p.starts_with("tspan"))
    {
        let word = piece.split_once('>').map_or("", |(_, w)| w).trim();
        let word = word.replace("&apos;", "'").replace("&#39;", "'");
        if !word.is_empty() && !words.contains(&word) {
            words.push(word);
        }
    }
    words
}

/// A `'` is a letter in a box and quotes in shape data, which is YAML,
/// as Mermaid has it; a box's text with one drawn beside an invisible
/// link leaves no box mmdr misread behind.
#[test]
fn a_quote_mark_is_a_letter_in_a_box_and_quotes_in_shape_data() {
    let words = drawn_words(
        &render("flowchart TD\n  A@{ shape: rect, label: 'Order, ship' } --> B\n").unwrap(),
    );
    assert!(words.contains(&"Order, ship".to_owned()), "{words:?}");
    let words = drawn_words(&render("flowchart TD\n  A[it's] ~~~ B\n").unwrap());
    assert_eq!(words, ["it's", "B"]);
    for text in [
        "flowchart TD\n  A['x y'] --> B\n",
        "flowchart TD\n  A['x y'] ~~~ B\n",
    ] {
        let words = drawn_words(&render(text).unwrap());
        assert!(words.contains(&"'x y'".to_owned()), "{text}: {words:?}");
    }
}

/// A box named with a space, which Mermaid refuses, is refused on its
/// line in a flowchart and in a swimlane diagram (REQ-112).
#[test]
fn a_name_with_a_space_is_refused_on_its_line() {
    for (text, at) in [
        ("flowchart TD\n  A --> B\n  B --> Order parts\n", 2),
        (
            "swimlane-beta LR\n  subgraph shop [Shop]\n    A --> Order parts\n  end\n",
            2,
        ),
    ] {
        let err = render(text).unwrap_err();
        let RenderError::Diagram { line, message, .. } = err else {
            panic!("{err:?}");
        };
        assert_eq!(line, Some(at), "{text}");
        assert!(message.contains("`Order[Order parts]`"), "{message}");
    }
}

/// REQ-235 (mermaid-js/mermaid#9464): `click A call cb` without matching
/// parentheses is refused on the `click` line in flowcharts and swimlanes,
/// and never drawn as a stray box named `click`.
#[test]
fn click_call_without_parentheses_is_refused_on_its_line() {
    for (text, at) in [
        ("flowchart TD\n  A --> B\n  click A call cb\n  B --> C\n", 2),
        (
            "---\ntitle: T\n---\nflowchart LR\n  A --> B\n  click A call cb \"Tip\"\n",
            5,
        ),
        (
            "```mermaid\nflowchart TD\n  A --> B\n  click A call cb\n```\n",
            3,
        ),
        (
            "swimlane-beta LR\n  subgraph shop [Shop]\n    A --> B\n  end\n  click A call cb\n",
            4,
        ),
    ] {
        let err = render(text).unwrap_err();
        let RenderError::Diagram { line, message, .. } = err else {
            panic!("{err:?}");
        };
        assert_eq!(line, Some(at), "{text}");
        assert!(message.contains("`click A call cb()`"), "{message}");

        // DSM matrix extraction refuses the same line too.
        let dsm_err = super::dsm_graph(text).unwrap_err();
        let RenderError::Diagram {
            line: dsm_line,
            message: dsm_msg,
            ..
        } = dsm_err
        else {
            panic!("{dsm_err:?}");
        };
        assert_eq!(dsm_line, Some(at), "{text}");
        assert!(dsm_msg.contains("`click A call cb()`"), "{dsm_msg}");
    }

    // Valid callbacks draw only the real nodes, never a stray `click` box.
    for valid in [
        "flowchart TD\n  A --> B\n  click A call cb()\n",
        "flowchart TD\n  A --> B\n  click A call cb() \"Tip\"\n",
        "flowchart TD\n  A --> B\n  click A call cb(\"x\")\n",
        "flowchart TD\n  A --> B\n  click A call cb(\"x\") \"Tip\"\n",
        "flowchart TD\n  A --> B\n  click A call cb(x, y)\n",
        "flowchart TD\n  A --> B\n  click A call my.ns.cb()\n",
        "flowchart TD\n  A --> B\n  click A call cb ()\n",
        "flowchart TD\n  A --> B\n  click A callback\n",
        "flowchart TD\n  A --> B\n  click A callback \"Tip\"\n",
    ] {
        let words = drawn_words(&render(valid).unwrap());
        assert_eq!(words, vec!["A", "B"], "{valid}: {words:?}");
    }
}

/// Creole's rules, headings and wavy lines are PlantUML's: in
/// Mermaid's words they are drawn as they stand, a wave by mmdr, as
/// before Omaspec drew it for PlantUML (found in review, 2026-11-24).
#[test]
fn mermaid_words_take_no_rules_headings_or_waves() {
    for (text, kept) in [
        (
            "sequenceDiagram\n  A->>B: ----\n  B->>A: = head ~~w~~\n",
            &[">----<", ">= head "][..],
        ),
        (
            "classDiagram\n  class A {\n    = x\n  }\n  A --> B : ==t==\n",
            &[">= x<", ">==t==<"][..],
        ),
        (
            "pie\n  \"----\" : 1\n  \"= x\" : 2\n",
            &[">----", ">= x"][..],
        ),
    ] {
        let svg = render(text).unwrap();
        if text.contains("~~w~~") {
            assert!(svg.contains("~~w~~"), "{svg}");
        }
        for part in kept {
            assert!(svg.contains(part), "{part} in {text}: {svg}");
        }
        // No dotted rule, and no wave (a path of curves).
        assert!(!svg.contains("stroke-dasharray=\"1 2\""), "{svg}");
        assert!(!svg.contains('Q'), "{svg}");
    }
}

#[test]
fn says_whether_omaspec_draws_it() {
    assert!(
        coverage("sequenceDiagram\nAlice->>Bob: hi\n")
            .unwrap()
            .is_none()
    );
    assert!(
        coverage("stateDiagram-v2\n[*] --> Idle\n")
            .unwrap()
            .is_none()
    );
    assert!(coverage("flowchart LR\n  A --> B\n").unwrap().is_none());
    assert!(coverage("classDiagram\nclass Animal\n").unwrap().is_none());
    let svg = render("classDiagram\nclass Animal\nclass Duck\nAnimal <|-- Duck\n").unwrap();
    assert!(svg.contains("Animal") && svg.contains("Duck"), "{svg}");
    let library = include_str!("../../../../examples/library.mmd");
    assert!(coverage(library).unwrap().is_none());
    let svg = render(library).unwrap();
    assert!(svg.contains("Library") && svg.contains("holds"), "{svg}");

    let mind = include_str!("../../../omaspec-core/tests/fixtures/mindmap.mmd");
    assert!(coverage(mind).unwrap().is_none());
    let svg = render(mind).unwrap();
    assert!(svg.contains("Omarchy") && svg.contains("Ghostty"), "{svg}");
    assert!(coverage("mindmap\n  )cloud(\n").unwrap().is_none());
    let svg = render("mindmap\n  )cloud(\n    ))bang((\n").unwrap();
    assert!(
        svg.contains("cloud") && svg.contains("bang") && svg.contains("<path"),
        "{svg}"
    );
    let cloud = coverage("mindmap\n  (-no-)\n").unwrap().unwrap();
    assert_eq!(cloud.line, Some(1));
    assert_eq!(
        cloud.reason,
        "a cloud is not drawn by Omaspec; mmdr draws it"
    );

    let gantt = include_str!("../../../omaspec-core/tests/fixtures/gantt.mmd");
    assert!(coverage(gantt).unwrap().is_none());
    let svg = render(gantt).unwrap();
    assert!(
        svg.contains("Omaspec 1.0")
            && svg.contains("Lint and outline")
            && svg.contains("Highlighting"),
        "{svg}"
    );
    assert!(coverage("gantt\nexcludes weekends\n").unwrap().is_none());
    let svg = render(
        "gantt\n\
         dateFormat YYYY-MM-DD\n\
         excludes weekends\n\
         Work :2026-01-05, 5d\n",
    )
    .unwrap();
    assert!(svg.contains("Work"), "{svg}");
    let excluded = coverage("gantt\nexcludes holidays\n").unwrap().unwrap();
    assert_eq!(excluded.line, Some(1));
    assert_eq!(
        excluded.reason,
        "an excluded day is not drawn by Omaspec; mmdr draws it"
    );

    assert!(
        coverage("classDiagram\nclass Animal\nstyle Animal stroke-width:4px\n")
            .unwrap()
            .is_none()
    );
    let svg = render("classDiagram\nclass Animal\nstyle Animal stroke-width:4px\n").unwrap();
    assert!(
        svg.contains("Animal") && svg.contains("stroke-width=\"4\""),
        "{svg}"
    );
    let style = coverage("classDiagram\nclass Animal\nstyle Animal opacity:1\n")
        .unwrap()
        .unwrap();
    assert_eq!(style.line, Some(2));
    assert_eq!(
        style.reason,
        "a style is not drawn by Omaspec; mmdr draws it"
    );
    let pop = coverage("classDiagram\nbar ()-- foo\n").unwrap().unwrap();
    assert_eq!(pop.line, Some(1));
    assert_eq!(
        pop.reason,
        "a lollipop is not drawn by Omaspec; mmdr draws it"
    );

    let pie = include_str!("../../../omaspec-core/tests/fixtures/pie.mmd");
    assert!(coverage(pie).unwrap().is_none());
    let svg = render(pie).unwrap();
    assert!(
        svg.contains("Disk usage")
            && svg.contains("Packages")
            && svg.contains("Home")
            && svg.contains("Cache"),
        "{svg}"
    );
    assert!(coverage("pie\n  \"Minus\": -1\n").unwrap().is_none());
    let svg = render("pie\n  \"Minus\": -1\n").unwrap();
    assert!(svg.contains("Minus"), "{svg}");
    let journey = include_str!("../../../omaspec-core/tests/fixtures/journey.mmd");
    assert!(coverage(journey).unwrap().is_none());
    let svg = render(journey).unwrap();
    assert!(
        svg.contains("First boot")
            && svg.contains("Install")
            && svg.contains("Use")
            && svg.contains("Partition disk")
            && svg.contains("Pick theme")
            && svg.contains("Open terminal")
            && svg.contains("User"),
        "{svg}"
    );
    assert!(coverage("journey\n  Nap: 0: Me\n").unwrap().is_none());
    let svg = render("journey\n  Nap: 0: Me\n").unwrap();
    assert!(svg.contains("Nap"), "{svg}");
    let score = coverage("journey\n  Nap: nope: Me\n").unwrap().unwrap();
    assert_eq!(score.line, Some(1));
    assert_eq!(
        score.reason,
        "a score is not drawn by Omaspec; mmdr draws it"
    );
    assert!(
        coverage("timeline\n  title History\n  2020 : Launch\n")
            .unwrap()
            .is_none()
    );
    let svg = render("timeline\n  title History\n  section Early\n  2020 : Launch\n").unwrap();
    assert!(
        svg.contains("History") && svg.contains("Early") && svg.contains("Launch"),
        "{svg}"
    );
    assert!(
        coverage("timeline TD\n  2020 : Launch\n")
            .unwrap()
            .is_none()
    );
    let svg = render("timeline TD\n  2020 : Launch\n").unwrap();
    assert!(svg.contains("Launch"), "{svg}");
    let er = include_str!("../../../omaspec-core/tests/fixtures/er.mmd");
    assert!(coverage(er).unwrap().is_none());
    let svg = render(er).unwrap();
    assert!(
        svg.contains("PACKAGE") && svg.contains("FILE") && svg.contains("contains"),
        "{svg}"
    );
    let style = coverage("erDiagram\n  A ||--|| B : x\n  style A opacity:1\n")
        .unwrap()
        .unwrap();
    assert_eq!(style.line, Some(2));
    assert_eq!(
        style.reason,
        "a style is not drawn by Omaspec; mmdr draws it"
    );
    assert!(
        coverage("C4Context\nPerson(admin, \"Admin\")\nSystem(sys, \"System\")\nRel(admin, sys, \"Uses\")\n")
            .unwrap()
            .is_none()
    );
    let sprite = coverage("C4Context\nPerson(admin, \"Admin\", $sprite=users)\n")
        .unwrap()
        .unwrap();
    assert_eq!(sprite.line, Some(1));
    assert_eq!(
        sprite.reason,
        "a sprite is not drawn by Omaspec; mmdr draws it"
    );
    assert!(
        coverage(
            "architecture-beta\n  service web(server)[Web]\n  service db(database)[DB]\n  web:R --> L:db\n"
        )
        .unwrap()
        .is_none()
    );
    let icon = coverage("architecture-beta\n  service db(logos:aws-aurora)[DB]\n")
        .unwrap()
        .unwrap();
    assert_eq!(icon.line, Some(1));
    assert_eq!(
        icon.reason,
        "an icon is not drawn by Omaspec; mmdr draws it"
    );
    assert!(
        coverage("block-beta\n  a[\"Web\"] b[\"DB\"]\n  a --> b\n")
            .unwrap()
            .is_none()
    );
    let svg = render("block-beta\n  a[\"Web\"] b[\"DB\"]\n  a --> b\n").unwrap();
    assert!(
        svg.contains("Web") && svg.contains("#94A3B8") && svg.contains("#0F172A"),
        "{svg}"
    );
    assert!(coverage(
        "block-beta\ncolumns 3\n  db[(\"DB\")] api[\"API\"] web(\"Web\")\n  block:side\n    columns 1\n    reader[\"Reader\"]\n    writer[\"Writer\"]\n  end\n  queue([\"Queue\"])\n  disk[(\"Disk\")]\n  go<[\"flow\"]>(right)\n  db --> api\n  api --> web\n  reader --> writer\n  web --> queue\n"
    )
    .unwrap()
    .is_none());
    let class = coverage("block-beta\nclassDef a fill:#fff\n")
        .unwrap()
        .unwrap();
    assert_eq!(class.line, Some(1));
    assert_eq!(
        class.reason,
        "a class is not drawn by Omaspec; mmdr draws it"
    );
    let sideways = coverage("xychart-beta horizontal\n  bar [1, 2]\n")
        .unwrap()
        .unwrap();
    assert!(sideways.line.is_none());
    assert_eq!(
        sideways.reason,
        "Omaspec does not draw this XY chart; mmdr does"
    );
    assert_eq!(
        coverage("kanban\n  todo[Todo]\n    a[Write]\n").unwrap(),
        None
    );
    assert_eq!(coverage("gitGraph\n  commit\n").unwrap(), None);

    assert!(
        coverage("sequenceDiagram\nAlice->>Bob: hi\nrect rgb(0, 0, 0)\nend\n")
            .unwrap()
            .is_none()
    );
    let color = coverage("sequenceDiagram\nrect #zzzzzz\nA->>B: hi\nend\n")
        .unwrap()
        .unwrap();
    assert_eq!(color.line, Some(1));
    assert!(color.reason.contains("a color"), "{}", color.reason);

    let fenced = coverage("```mermaid\nsequenceDiagram\nA->>B: hi @{\n```")
        .unwrap()
        .unwrap();
    assert_eq!(fenced.line, Some(2));
    assert!(fenced.reason.contains("@{"), "{}", fenced.reason);

    assert!(coverage("flowchart TD\n  subgraph S\n  A --> B\n").is_err());
}

#[test]
fn refuses_init_values_nested_too_deep() {
    let init = |n: usize| {
        format!(
            "%%{{init: {}1{}}}%%\nflowchart LR\nA --> B\n",
            "{\"a\": ".repeat(n),
            "}".repeat(n)
        )
    };
    // The directive's own braces count: `{init: …}` is one level.
    assert!(render(&init(MAX_NESTING - 1)).is_ok());
    let err = render(&init(100_000)).unwrap_err();
    let RenderError::Diagram { line, message, .. } = err else {
        panic!("{err:?}");
    };
    assert_eq!(line, Some(0));
    assert!(message.contains("init"), "{message}");
    // Braces in a string are text.
    let quoted = format!(
        "%%{{init: {{\"a\": \"{}\"}}}}%%\nflowchart LR\nA --> B\n",
        "{".repeat(500)
    );
    assert!(render(&quoted).is_ok());
}

#[test]
fn refuses_blocks_nested_too_deep() {
    let nested = |n: usize, open: &str, close: &str| {
        let mut lines = vec!["flowchart TD".to_owned()];
        lines.extend((0..n).map(|i| format!("{open}{i}")));
        lines.push("A --> B".into());
        lines.extend((0..n).map(|_| close.to_owned()));
        lines.join("\n")
    };
    assert!(render(&nested(MAX_NESTING, "subgraph G", "end")).is_ok());
    let err = render(&nested(5000, "subgraph G", "end")).unwrap_err();
    let RenderError::Diagram { line, message, .. } = err else {
        panic!("{err:?}");
    };
    assert_eq!(line, Some(MAX_NESTING + 1));
    assert!(message.contains("deeper than 100"), "{message}");
    let states = nested(5000, "state S", "}")
        .replace("flowchart TD", "stateDiagram-v2")
        .replace("A --> B", "[*] --> X")
        .replace("\nstate S", " {\nstate S");
    assert!(render(&states).is_err());
}

/// The words of a drawing, as its text elements hold them.
fn words(svg: &str) -> Vec<String> {
    svg.split("</tspan>")
        .filter_map(|part| part.rsplit_once('>').map(|(_, text)| text.to_string()))
        .filter(|text| !text.trim().is_empty())
        .collect()
}

#[test]
fn mermaid_11_shapes_are_drawn_not_written() {
    let source = "flowchart LR\n  A --> B@{ shape: doc, label: \"Report\" }\n  B --> C@{ shape: delay }\n  C --> D@{ shape: f-circ }\n  D --> E@{ shape: text, label: \"note\" }\n";
    let (svg, engine, _) = render_mapped(source).unwrap();
    assert_eq!(engine, Engine::NativeMermaid);
    let seen = words(&svg);
    assert!(!seen.iter().any(|w| w.contains("shape")), "{seen:?}");
    for word in ["Report", "C", "note"] {
        assert!(seen.contains(&word.to_string()), "{word}: {seen:?}");
    }
    // A junction is a dot, its name not written.
    assert!(!seen.contains(&"D".to_string()), "{seen:?}");
}

#[test]
fn a_flowchart_loses_no_node_mmdr_would_misread() {
    // A node named `title`, which mmdr took for a title and skipped.
    let svg = render("flowchart LR\n  start[Begin] --> title[Title page]\n  title --> done[End]\n")
        .unwrap();
    assert!(
        words(&svg).contains(&"End".to_string()),
        "{:?}",
        words(&svg)
    );
    // An asymmetric box with a dash: one box, not `A>svc` and `30]`.
    let svg = render("flowchart LR\n  A>svc-30] --> B[Done]\n").unwrap();
    let seen = words(&svg);
    assert!(seen.contains(&"svc-30".to_string()), "{seen:?}");
    assert!(
        !seen
            .iter()
            .any(|w| w.contains("30]") || w.contains("A&gt;")),
        "{seen:?}"
    );
    // A chain with a label: each of its links, also those after the
    // label, which mmdr took for a part of `B`'s name.
    let svg = render("flowchart LR\n  a -->|yes| b --> c --> d[Done]\n").unwrap();
    let seen = words(&svg);
    for word in ["a", "b", "c", "Done", "yes"] {
        assert!(seen.contains(&word.to_string()), "{word}: {seen:?}");
    }
    assert_eq!(svg.matches("<polyline").count(), 3, "{svg}");
    // `B ~~~ C[text]`: C once, not again as a box named `B ~~~ C`.
    let svg = render("flowchart LR\n  A[One] ~~~ B[Two]\n  B ~~~ C[Three]\n  A --> C\n").unwrap();
    let seen = words(&svg);
    assert_eq!(seen.iter().filter(|w| *w == "Three").count(), 1, "{seen:?}");
}

#[test]
fn draws_a_state_note_written_over_several_lines() {
    let source = "\
stateDiagram-v2
[*] --> Idle
note right of Idle
waiting
here
end note
Idle --> [*]";
    assert_eq!(
        fold_multiline_notes(source),
        "stateDiagram-v2\n[*] --> Idle\nnote right of Idle : waiting<br/>here\n\n\n\nIdle --> [*]"
    );
    let svg = render(source).unwrap();
    assert!(svg.contains("waiting") && svg.contains("here"), "{svg}");
    // One line already, so nothing is rewritten.
    let one = "stateDiagram-v2\nnote left of Idle : stay\n";
    assert_eq!(fold_multiline_notes(one), one);
}

#[test]
fn draws_a_sequence_note_written_over_several_lines() {
    let source = "\
sequenceDiagram
Alice->>Bob: hi
Note over Alice,Bob
both see this
end note";
    let svg = render(source).unwrap();
    assert!(svg.contains("both see this"), "{svg}");
}

/// The kind of each native drawer mmdr reads from `body`, if any.
fn mmdr_native(body: &str) -> Option<DiagramKind> {
    let kind = mermaid_rs_renderer::parse_mermaid(body).ok()?.graph.kind;
    NATIVE.iter().any(|n| n.kind == Some(kind)).then_some(kind)
}

#[test]
fn the_header_picks_the_drawer_mmdr_would() {
    let headers = [
        "sequenceDiagram",
        "classDiagram",
        "classDiagram-v2",
        "stateDiagram",
        "stateDiagram-v2",
        "mindmap",
        "gantt",
        "pie",
        "Pie title Pets",
        "pieChart",
        "journey",
        "timeline",
        "erDiagram",
        "C4Context",
        "C4Container",
        "C4Component",
        "C4Dynamic",
        "C4Deployment",
        "architecture-beta",
        "block-beta",
        "flowchart LR",
        "graph TD",
        "requirementDiagram",
        "gitGraph",
        "sankey-beta",
        "quadrantChart",
        "xychart-beta",
        "packet-beta",
        "kanban",
        "zenuml",
    ];
    for header in headers {
        let body = format!("---\ntitle: x\n---\n%% a comment\n{header} %% and one more\n");
        assert_eq!(
            native(&body).and_then(|n| n.kind),
            mmdr_native(&body),
            "{header}"
        );
    }
    // And every Mermaid diagram of the repository, as it is drawn.
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let mut seen = 0;
    for dir in [
        "examples",
        "examples/gallery",
        "crates/omaspec-core/tests/fixtures",
        "crates/omaspec-render/tests/layered",
    ] {
        for entry in std::fs::read_dir(format!("{root}/{dir}")).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|ext| ext != "mmd") {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            let (fenced, _) = mermaid_body(&source);
            let joined = one_line_init(fenced);
            let body = fold_multiline_notes(&joined);
            if let Some(theirs) = mmdr_native(&body) {
                assert_eq!(native(&body).and_then(|n| n.kind), Some(theirs), "{path:?}");
                seen += 1;
            }
        }
    }
    assert!(seen > 20, "{seen}");
}

#[test]
fn a_drawer_of_its_own_draws_what_mmdr_refuses() {
    // Once one participant is declared, mmdr refuses a message to one
    // that is not; Mermaid creates it, and so does Omaspec's reader.
    let source = "sequenceDiagram\nparticipant Alice\nAlice->>Bob: hi\n";
    assert!(parse_mermaid_strict(source).is_err());
    assert_eq!(coverage(source).unwrap(), None);
    let svg = render(source).unwrap();
    assert!(svg.contains("Bob"), "{svg}");
    // A flowchart lays out on mmdr's reading, so its errors stay.
    assert!(coverage("flowchart TD\n  subgraph S\n  A --> B\n").is_err());
}

#[test]
fn a_broken_init_is_an_error_on_its_line() {
    let err = render("```mermaid\npie\n%%{init: {theme: }}%%\n\"a\" : 1\n```").unwrap_err();
    let RenderError::Diagram { line, message, .. } = err else {
        panic!("{err:?}");
    };
    assert_eq!(line, Some(2));
    assert!(message.contains("invalid directive 'init'"), "{message}");
}
