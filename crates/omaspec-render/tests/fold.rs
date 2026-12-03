//! Containers folded to their box (docs/adr/0024), in every drawer that
//! draws containers: the folded one is a box of its own, what it held is
//! gone, its lines end on it, and lines that came out alike are one.

use omaspec_core::Language;
use omaspec_render::{Config, Engine, Map, Renderer};

fn draw(code: &str, language: Language, folds: &[&str]) -> Map {
    let mut renderer = Renderer::new(&Config {
        java_fallback: false,
        ..Config::default()
    });
    let mut text = code.to_owned();
    for name in folds {
        text.push_str(&omaspec_uml::fold::line(
            name,
            language == Language::Mermaid,
        ));
    }
    let drawn = renderer.render(&text, language).unwrap();
    assert!(
        matches!(drawn.engine, Engine::NativePlantUml | Engine::NativeMermaid),
        "{code}"
    );
    drawn.map
}

/// The picture `code` draws with `folds` folded.
fn svg(code: &str, language: Language, folds: &[&str]) -> String {
    let mut renderer = Renderer::new(&Config {
        java_fallback: false,
        ..Config::default()
    });
    let mut text = code.to_owned();
    for name in folds {
        text.push_str(&omaspec_uml::fold::line(
            name,
            language == Language::Mermaid,
        ));
    }
    renderer.render(&text, language).unwrap().svg
}

fn names(map: &Map) -> Vec<&str> {
    map.places.iter().map(|p| p.name.as_str()).collect()
}

fn lines(map: &Map) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = map
        .wires
        .iter()
        .map(|w| (w.key.from.clone(), w.key.to.clone()))
        .collect();
    out.sort();
    out
}

fn pair(from: &str, to: &str) -> (String, String) {
    (from.to_owned(), to.to_owned())
}

/// Checks a container `name` holding `inside`, between `outside` boxes.
fn folds_to_a_box(map: &Map, folded: &Map, name: &str, inside: &str) {
    let open = map.places.iter().find(|p| p.name == name).unwrap();
    assert!(open.frame, "{name} holds others");
    assert!(names(map).contains(&inside));
    let closed = folded.places.iter().find(|p| p.name == name).unwrap();
    assert!(!closed.frame, "{name} is a box of its own");
    assert!(!names(folded).contains(&inside), "{:?}", names(folded));
    assert!(closed.rect.w < open.rect.w || closed.rect.h < open.rect.h);
}

#[test]
fn a_plantuml_state_folds_and_its_lines_end_on_it() {
    let code = "@startuml\n[*] --> Ready\nstate Brewing {\n  [*] --> Grinding\n  Grinding --> Heating\n  Heating --> Pouring\n}\nReady --> Grinding : start\nReady --> Heating\nReady --> Pouring\nPouring --> Ready : cup full\nBrewing --> Ready : cancel\n@enduml\n";
    let map = draw(code, Language::PlantUml, &[]);
    let folded = draw(code, Language::PlantUml, &["Brewing"]);
    folds_to_a_box(&map, &folded, "Brewing", "Grinding");
    let found = lines(&folded);
    // `start` and `cup full` keep their words; the two plain lines from
    // Ready to Heating and Pouring are one now.
    assert_eq!(
        found
            .iter()
            .filter(|l| **l == pair("Ready", "Brewing"))
            .count(),
        2,
        "{found:?}"
    );
    assert_eq!(
        found
            .iter()
            .filter(|l| **l == pair("Brewing", "Ready"))
            .count(),
        2,
        "{found:?}"
    );
    // A name that is no container, or none at all, folds nothing.
    assert_eq!(draw(code, Language::PlantUml, &["Ready", "Nowhere"]), map);
}

#[test]
fn a_package_folds_with_what_it_holds() {
    let code = "@startuml\npackage Lending {\n  class Loan\n  class Copy\n  Loan --> Copy\n}\nclass Member\nMember --> Loan : borrows\nMember --> Copy\n@enduml\n";
    let map = draw(code, Language::PlantUml, &[]);
    let folded = draw(code, Language::PlantUml, &["Lending"]);
    folds_to_a_box(&map, &folded, "Lending", "Loan");
    assert_eq!(
        lines(&folded),
        [pair("Member", "Lending"), pair("Member", "Lending")]
    );
}

#[test]
fn a_mermaid_state_folds() {
    let code = "stateDiagram-v2\n  [*] --> Idle\n  state Busy {\n    [*] --> Working\n    Working --> Resting : tired\n  }\n  Idle --> Working : job\n  Resting --> Idle : done\n";
    let map = draw(code, Language::Mermaid, &[]);
    let folded = draw(code, Language::Mermaid, &["Busy"]);
    folds_to_a_box(&map, &folded, "Busy", "Working");
    assert!(lines(&folded).contains(&pair("Idle", "Busy")));
    assert!(lines(&folded).contains(&pair("Busy", "Idle")));
}

#[test]
fn a_flowchart_subgraph_folds_and_alike_lines_are_one() {
    let code = "flowchart LR\n  A[Push] --> L\n  subgraph Build\n    L[Lint] --> T[Test]\n    L --> D[Docs]\n  end\n  T --> P[Publish]\n  D --> P\n";
    let map = draw(code, Language::Mermaid, &[]);
    let folded = draw(code, Language::Mermaid, &["Build"]);
    folds_to_a_box(&map, &folded, "Build", "L");
    assert_eq!(lines(&folded), [pair("A", "Build"), pair("Build", "P")]);
    // It says what it holds, as a folded state does (REQ-104).
    let drawn = svg(code, Language::Mermaid, &["Build"]);
    assert!(drawn.contains("3 nodes · 2 links"), "{drawn}");
    // In a markdown string too.
    let marked = "flowchart LR\n  subgraph B [\"`**Build**`\"]\n    L --> T\n  end\n  A --> L\n";
    let drawn = svg(marked, Language::Mermaid, &["B"]);
    assert!(drawn.contains("2 nodes · 1 link"), "{drawn}");
    // A line `~~~` only places its ends, and is not counted.
    let placed = "flowchart LR\n  subgraph B\n    L --> T\n    L ~~~ M\n  end\n  A --> L\n";
    let drawn = svg(placed, Language::Mermaid, &["B"]);
    assert!(drawn.contains("3 nodes · 1 link"), "{drawn}");
    // A line to a subgraph inside the folded one ends on its box.
    let nested = "flowchart LR\n  subgraph Outer\n    subgraph Inner\n      a --> b\n    end\n    c\n  end\n  X --> Inner\n";
    let folded = draw(nested, Language::Mermaid, &["Outer"]);
    assert_eq!(lines(&folded), [pair("X", "Outer")]);
    // A subgraph with direct edges to/from its own id folds cleanly too.
    let direct = "flowchart TD\n  Start --> one\n  subgraph one [My Group]\n    A --> B\n    B --> C\n  end\n  one --> End\n";
    let map = draw(direct, Language::Mermaid, &[]);
    let folded = draw(direct, Language::Mermaid, &["one"]);
    folds_to_a_box(&map, &folded, "one", "A");
    assert_eq!(lines(&folded), [pair("Start", "one"), pair("one", "End")]);
}

/// REQ-154: Mermaid subgraph `id@{ view: collapsed }` draws as a collapsed
/// node holding its summary, routing both direct and internal edges to it.
#[test]
fn a_mermaid_subgraph_with_view_collapsed_draws_folded() {
    // Official Mermaid syntax: separate statement after the subgraph, with
    // edges to internal nodes.
    let open = "flowchart LR\n  subgraph auth [Authentication]\n    Login --> Tokens[Issue tokens]\n  end\n  Tokens --> Home[Home page]\n";
    let collapsed = format!("{open}  auth@{{ view: collapsed }}\n");
    let open_map = draw(open, Language::Mermaid, &[]);
    let closed_map = draw(&collapsed, Language::Mermaid, &[]);
    folds_to_a_box(&open_map, &closed_map, "auth", "Login");
    assert_eq!(lines(&closed_map), [pair("auth", "Home")]);
    let drawn = svg(&collapsed, Language::Mermaid, &[]);
    assert!(drawn.contains("Authentication"), "{drawn}");
    assert!(drawn.contains("2 nodes · 1 link"), "{drawn}");
    assert!(!drawn.contains(">Login<"), "{drawn}");
    assert!(!drawn.contains("auth@"), "{drawn}");

    // Direct edges to/from the subgraph id, plus `style` on the subgraph.
    let direct = "flowchart TD\n  Start --> one\n  subgraph one [My Group]\n    A --> B\n    B --> C\n  end\n  one --> End\n  style one fill:#fde68a,stroke:#d97706\n  one@{ view: collapsed }\n";
    let direct_map = draw(direct, Language::Mermaid, &[]);
    let one = direct_map.places.iter().find(|p| p.name == "one").unwrap();
    assert!(!one.frame, "one is collapsed");
    assert!(!names(&direct_map).contains(&"A"));
    assert_eq!(
        lines(&direct_map),
        [pair("Start", "one"), pair("one", "End")]
    );
    let direct_svg = svg(direct, Language::Mermaid, &[]).to_ascii_lowercase();
    assert!(direct_svg.contains("my group"), "{direct_svg}");
    assert!(direct_svg.contains("3 nodes · 2 links"), "{direct_svg}");
    assert!(direct_svg.contains("#fde68a"), "{direct_svg}");

    // Quoted value, multi-line `@{ ... }`, statement before the subgraph,
    // and inline `subgraph id@{ view: collapsed }`.
    for variant in [
        "flowchart LR\n  subgraph auth [Authentication]\n    Login --> Tokens\n  end\n  Tokens --> Home\n  auth@{ view: \"collapsed\" }\n",
        "flowchart LR\n  subgraph auth [Authentication]\n    Login --> Tokens\n  end\n  Tokens --> Home\n  auth@{\n    view: collapsed\n  }\n",
        "flowchart LR\n  auth@{ view: collapsed }\n  subgraph auth [Authentication]\n    Login --> Tokens\n  end\n  Tokens --> Home\n",
        "flowchart LR\n  subgraph auth@{ view: collapsed, label: \"Authentication\" }\n    Login --> Tokens\n  end\n  Tokens --> Home\n",
        "flowchart LR\n  subgraph auth [Authentication]@{ view: collapsed }\n    Login --> Tokens\n  end\n  Tokens --> Home\n",
    ] {
        let map = draw(variant, Language::Mermaid, &[]);
        let box_place = map
            .places
            .iter()
            .find(|p| p.name == "auth")
            .unwrap_or_else(|| panic!("missing auth in {variant}: {:?}", names(&map)));
        assert!(!box_place.frame, "should be collapsed: {variant}");
        assert!(
            !names(&map).contains(&"Login"),
            "should hide Login: {variant}"
        );
        assert_eq!(lines(&map), [pair("auth", "Home")], "{variant}");
        let drawn = svg(variant, Language::Mermaid, &[]);
        assert!(drawn.contains("Authentication"), "{variant}\n{drawn}");
        assert!(drawn.contains("2 nodes · 1 link"), "{variant}\n{drawn}");
    }

    // `view: expanded` keeps the subgraph open with no stray node.
    let expanded = "flowchart LR\n  subgraph auth [Authentication]\n    Login --> Tokens\n  end\n  Tokens --> Home\n  auth@{ view: expanded }\n";
    let exp_map = draw(expanded, Language::Mermaid, &[]);
    let auth = exp_map.places.iter().find(|p| p.name == "auth").unwrap();
    assert!(auth.frame, "expanded subgraph stays a frame");
    assert!(names(&exp_map).contains(&"Login"));
    assert!(!names(&exp_map).contains(&"auth@"));

    // Last `view:` wins (`collapsed` then `expanded` stays expanded).
    let overridden = "flowchart LR\n  subgraph auth@{ view: collapsed, label: \"Authentication\" }\n    Login --> Tokens\n  end\n  auth@{ view: expanded }\n";
    let over_map = draw(overridden, Language::Mermaid, &[]);
    assert!(
        over_map
            .places
            .iter()
            .find(|p| p.name == "auth")
            .unwrap()
            .frame
    );

    // Nested: inner subgraph collapsed while outer stays open.
    let nested = "flowchart TB\n  subgraph outer [Platform]\n    API --> Login\n    subgraph auth [Authentication]\n      Login --> Tokens\n    end\n  end\n  auth@{ view: collapsed }\n";
    let nested_map = draw(nested, Language::Mermaid, &[]);
    assert!(
        nested_map
            .places
            .iter()
            .find(|p| p.name == "outer")
            .unwrap()
            .frame
    );
    assert!(
        !nested_map
            .places
            .iter()
            .find(|p| p.name == "auth")
            .unwrap()
            .frame
    );
    assert!(!names(&nested_map).contains(&"Login"));
    assert_eq!(lines(&nested_map), [pair("API", "auth")]);

    // Collapsed on an edge statement, with an inline class.
    let on_edge = "flowchart LR\n  classDef hot fill:#ff0000\n  Start@{ shape: stadium } --> auth@{ view: collapsed }:::hot --> End\n  subgraph auth [Authentication]\n    Login --> Tokens\n  end\n";
    let edge_map = draw(on_edge, Language::Mermaid, &[]);
    assert!(
        !edge_map
            .places
            .iter()
            .find(|p| p.name == "auth")
            .unwrap()
            .frame
    );
    assert!(!names(&edge_map).contains(&"Login"));
    assert_eq!(
        lines(&edge_map),
        [pair("Start", "auth"), pair("auth", "End")]
    );
    let edge_svg = svg(on_edge, Language::Mermaid, &[]).to_ascii_lowercase();
    assert!(edge_svg.contains("#ff0000"), "{edge_svg}");
    assert!(edge_svg.contains("authentication"), "{edge_svg}");

    // Empty collapsed subgraph: nested inside an open outer subgraph stays inside;
    // nested inside a collapsed outer subgraph disappears with it.
    let empty_inner = "flowchart TB\n  subgraph outer [Outer]\n    subgraph inner [Empty]\n    end\n  end\n  inner@{ view: collapsed }\n";
    let ei_map = draw(empty_inner, Language::Mermaid, &[]);
    let outer = ei_map.places.iter().find(|p| p.name == "outer").unwrap();
    let inner = ei_map.places.iter().find(|p| p.name == "inner").unwrap();
    assert!(outer.frame);
    assert!(!inner.frame);
    assert!(
        inner.rect.x >= outer.rect.x - 0.5
            && inner.rect.y >= outer.rect.y - 0.5
            && inner.rect.x + inner.rect.w <= outer.rect.x + outer.rect.w + 0.5
            && inner.rect.y + inner.rect.h <= outer.rect.y + outer.rect.h + 0.5,
        "empty collapsed inner should stay inside outer: {outer:?} vs {inner:?}"
    );
    let empty_in_closed = "flowchart TB\n  subgraph outer [Outer]\n    subgraph inner [Empty]\n    end\n  end\n  outer@{ view: collapsed }\n";
    let ec_map = draw(empty_in_closed, Language::Mermaid, &[]);
    assert!(
        !ec_map
            .places
            .iter()
            .find(|p| p.name == "outer")
            .unwrap()
            .frame
    );
    assert!(!names(&ec_map).contains(&"inner"));

    // On a regular node (not a subgraph), `view: collapsed` preserves its label
    // and leaves no dummy node behind.
    let plain = "flowchart LR\n  A[Hello] --> B\n  A@{ view: collapsed }\n";
    let plain_svg = svg(plain, Language::Mermaid, &[]);
    assert!(plain_svg.contains("Hello"), "{plain_svg}");
    assert!(!plain_svg.contains("A@"), "{plain_svg}");

    // Lint reports no findings on official `view: collapsed` syntax.
    for clean in [collapsed.as_str(), direct, on_edge] {
        let findings = omaspec_core::lint::lint(clean, Language::Mermaid);
        assert!(findings.is_empty(), "{clean}: {findings:?}");
    }
}
