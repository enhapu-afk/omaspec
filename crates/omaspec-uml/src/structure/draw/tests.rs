use super::super::parse::parse;
use super::*;
use crate::text::Font;

/// A note on a member leads to that member's row with a dashed line:
/// to the end of its words from the right, to their start from the
/// left.
#[test]
fn a_note_on_a_member_leads_to_its_row() {
    let svg = crate::render(
        "@startuml\nclass A {\n  int counter\n  +void start()\n}\nnote right of A::start\n  x\nend note\nnote left of A::counter\n  y\nend note\n@enduml\n",
    )
    .unwrap();
    let number = |text: &str, name: &str| -> f32 {
        let at = text.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
        text[at..].split('"').next().unwrap().parse().unwrap()
    };
    let words = |word: &str| {
        let at = svg.find(&format!(">{word}</tspan>")).unwrap();
        let tspan = &svg[svg[..at].rfind("<tspan").unwrap()..at];
        (
            number(tspan, "x"),
            number(tspan, "y"),
            number(tspan, "textLength"),
        )
    };
    let tethers: Vec<(f32, f32)> = svg
        .split("<line ")
        .skip(1)
        .filter(|line| line.contains("stroke-dasharray"))
        .map(|line| (number(line, "x2"), number(line, "y2")))
        .collect();
    assert_eq!(tethers.len(), 2, "{svg}");
    // The sign is the mark before the words.
    let (x, baseline, length) = words("void start()");
    assert!(
        (tethers[0].0 - (x + length + 2.0)).abs() < 0.5,
        "{tethers:?}"
    );
    assert!(
        (tethers[0].1 - baseline).abs() < 8.0 && tethers[0].1 < baseline,
        "{tethers:?}"
    );
    // A field without a sign beside a method with one keeps to the
    // edge, as PlantUML draws it.
    let (x, baseline, _) = words("int counter");
    assert!((tethers[1].0 - (x - 2.0)).abs() < 0.5, "{tethers:?}");
    assert!(
        (tethers[1].1 - baseline).abs() < 8.0 && tethers[1].1 < baseline,
        "{tethers:?}"
    );
}

/// A lollipop's box is its circle, so its lines end on it, whichever
/// way the flow runs; its name stands beside it or under it.
#[test]
fn a_lollipop_s_lines_end_on_its_circle() {
    for source in [
        "@startuml\n() \"Clipboard service\" --> [Editor]\n@enduml\n",
        "@startuml\nleft to right direction\n() \"Clipboard service\" --> [Editor]\n@enduml\n",
    ] {
        let (svg, map) = crate::render_mapped(source, None).unwrap();
        let circle = map
            .places
            .iter()
            .find(|place| place.name.contains("Clipboard"))
            .expect("the circle's place");
        assert!((circle.rect.w - LOLLIPOP).abs() < 0.5, "{:?}", circle.rect);
        let start = map.wires[0].points[0];
        let (cx, cy) = (
            circle.rect.x + circle.rect.w / 2.0,
            circle.rect.y + circle.rect.h / 2.0,
        );
        let off = ((start.0 - cx).powi(2) + (start.1 - cy).powi(2)).sqrt();
        assert!(
            off <= LOLLIPOP / 2.0 + 1.0,
            "{source}: {start:?} from ({cx}, {cy})"
        );
        assert!(svg.contains(">Clipboard service<"));
    }
}

/// `packageStyle` changes a package's outline, not its look.
#[test]
fn a_package_drawn_as_a_rectangle_keeps_its_colors() {
    let svg = crate::render(
        "@startuml\nskinparam packageStyle rectangle\nskinparam packageBackgroundColor #FF0000\npackage Shop {\n  [Web]\n}\n@enduml\n",
    )
    .unwrap();
    assert!(svg.contains("fill=\"#FF0000\""), "{svg}");
}

/// A box's own fill may run from one color into another, as PlantUML
/// writes it: the shape alone is filled with it, over its box as a
/// whole, each box's gradient defined once. A border does not take one,
/// nor a color PlantUML does not know.
#[test]
fn a_gradient_fills_a_box_s_shape() {
    let svg = crate::render(
        "@startuml\nclass Foo #red-green\nclass Bar #red-green\npackage P #white/lightblue {\n  component C #Lavender|LightBlue\n}\nusecase U #yellow\\orange\nnode N #red-green;line:blue\n@enduml\n",
    )
    .unwrap();
    // Each box has its own, over its own box: the node's faces share one.
    for (name, boxes, filled) in [
        ("omaspec-gradient-ff0000-008000-down-", 3, 2 + 3),
        ("omaspec-gradient-ffffff-add8e6-falling-", 1, 1),
        // The component's mark in it too.
        ("omaspec-gradient-e6e6fa-add8e6-across-", 1, 1 + 3),
        ("omaspec-gradient-ffff00-ffa500-rising-", 1, 1),
    ] {
        assert_eq!(
            svg.matches(&format!("id=\"{name}")).count(),
            boxes,
            "{name}: {svg}"
        );
        let fill = format!("fill=\"url(#{name}");
        assert_eq!(svg.matches(&fill).count(), filled, "{name}: {svg}");
    }
    assert_eq!(
        svg.matches(r#"gradientUnits="userSpaceOnUse""#).count(),
        6,
        "{svg}"
    );
    // A gradient in an inline style, beside its border.
    assert!(svg.contains(r##"stroke="#0000FF""##), "{svg}");
    for (source, reason) in [
        ("class A ##red-green", "a gradient as a border"),
        ("class A #red-nocolor", "`nocolor` in the gradient"),
    ] {
        let err = crate::render(&format!("@startuml\n{source}\n@enduml\n")).unwrap_err();
        assert!(err.reason.contains(reason), "{source}: {}", err.reason);
        assert_eq!(err.line, Some(1), "{source}");
    }
}

/// A skinparam's fill and the page's may run as gradients too, and a
/// note takes colors of its own, a gradient among them, as the guide's
/// example of them writes them; its words are kept legible on them.
#[test]
fn gradients_of_the_skin_the_page_and_a_note() {
    let svg = crate::render(
        "@startuml\nskinparam backgroundcolor AntiqueWhite/Gold\nskinparam classBackgroundColor Wheat|CornflowerBlue\nclass Foo\nnote left of Foo #blue\\9932CC\n  dark\nend note\nnote right of Foo #pink ##red : light\n@enduml\n",
    )
    .unwrap();
    assert!(
        svg.contains(r#"fill="url(#omaspec-gradient-faebd7-ffd700-falling)"/>"#),
        "the page: {svg}"
    );
    for name in [
        "omaspec-gradient-f5deb3-6495ed-across-",
        "omaspec-gradient-0000ff-9932cc-rising-",
    ] {
        assert!(
            svg.contains(&format!("fill=\"url(#{name}")),
            "{name}: {svg}"
        );
    }
    assert!(
        svg.contains(r##"fill="#FFC0CB" stroke="#FF0000""##),
        "{svg}"
    );
    // The dark note's words are light; the pink one's stay dark.
    let words = |word: &str| {
        let at = svg.find(&format!(">{word}<")).expect(word);
        let open = svg[..at].rfind("<text").expect("its text");
        svg[open..at].to_owned()
    };
    assert!(
        !words("dark").contains("fill=\"#000000\""),
        "{}",
        words("dark")
    );
    assert!(
        !words("light").contains("fill=\"#FFFFFF\""),
        "{}",
        words("light")
    );
    let err =
        crate::render("@startuml\nclass Foo\nnote left of Foo #pink;line.dashed : x\n@enduml\n")
            .unwrap_err();
    assert_eq!(err.line, Some(2));
    assert!(err.reason.contains("a style on a note"), "{}", err.reason);
    // A `;` after the words' `:` is the words'.
    let svg =
        crate::render("@startuml\nclass Foo\nnote left of Foo #red:wait;retry\n@enduml\n").unwrap();
    assert!(svg.contains(">wait;retry<"), "{svg}");
    // A note's gradient in an inline style; a `#` in a name is the name's.
    let svg = crate::render(
        "@startuml\nclass \"C#\" as C\nnote left of C #red-green;line:blue : x\n@enduml\n",
    )
    .unwrap();
    assert!(
        svg.contains("url(#omaspec-gradient-ff0000-008000-down-"),
        "{svg}"
    );
    assert!(svg.contains(r##"stroke="#0000FF""##), "{svg}");
}

/// An empty diamond hides the line under it in the page's color: on a
/// page that runs as a gradient, in the gradient as it runs there,
/// laid over the page as the drawing's coordinates place it.
#[test]
fn an_empty_diamond_takes_the_page_s_gradient() {
    let svg = crate::render(
        "@startuml\nskinparam backgroundcolor AntiqueWhite/Gold\nclass A\nclass B\nA o-- B\n@enduml\n",
    )
    .unwrap();
    let paper = "omaspec-gradient-faebd7-ffd700-falling-page";
    assert!(
        svg.contains(&format!(
            r#"<linearGradient id="{paper}" gradientUnits="userSpaceOnUse""#
        )),
        "{svg}"
    );
    let diamond = svg
        .split("<polygon")
        .find(|shape| shape.contains(&format!("url(#{paper})")))
        .expect("the diamond");
    assert_eq!(
        diamond
            .split_whitespace()
            .next()
            .map(|p| p.matches(',').count()),
        Some(1)
    );
    // A picture inside a note has no page of its own: its diamond takes
    // the first color, and the page's gradient is defined once.
    let svg = crate::render(
        "@startuml\nskinparam backgroundcolor AntiqueWhite/Gold\nclass A\nclass B\nA o-- B\nnote right of A\n{{\nskinparam backgroundcolor AntiqueWhite/Gold\nclass X\nclass Y\nX o-- Y\n}}\nend note\n@enduml\n",
    )
    .unwrap();
    assert_eq!(svg.matches(&format!("id=\"{paper}\"")).count(), 1, "{svg}");
    assert_eq!(svg.matches(&format!("url(#{paper})")).count(), 1, "{svg}");
    assert!(svg.contains(r##"fill="#FAEBD7" stroke"##), "{svg}");
}

/// Words on a fill read on every end of it, or are black or white.
#[test]
fn words_on_a_gradient_read_on_both_its_ends() {
    let ends = [
        (Color::hex(0x000080), Color::hex(0xFFFFE0)),
        (Color::hex(0x0000FF), Color::hex(0xADD8E6)),
        (Color::hex(0xFF0000), Color::hex(0xFFFF00)),
        (Color::hex(0x333333), Color::hex(0x999999)),
    ];
    for (from, to) in ends {
        let mut font = Font::new(14.0, Color::hex(0x808080));
        legible_on(&mut font, &[from, to]);
        let reads = [from, to].iter().all(|g| font.color.contrast(*g) >= 4.5);
        assert!(
            reads || font.color == Color::WHITE || font.color == Color::BLACK,
            "{from} to {to}: {}",
            font.color
        );
    }
}

use crate::part_groups;

/// Asked for its parts, a structure draws each element and each line's
/// words (its label and multiplicities) in groups of their own, named
/// as its map names them; a package's groups hold nothing of what it
/// holds, a note inside it goes with it.
#[test]
fn a_structure_s_parts_are_named_as_its_map_names_them() {
    let source = "@startuml\npackage Lending {\n  class Loan\n  class Copy\n  Loan \"1\" --> \"*\" Copy : lends\n  note right of Copy : on the shelf\n}\nclass Member\nMember --> Loan : borrows\n@enduml\n";
    let (svg, map) = crate::render_mapped(source, None).unwrap();
    let groups = part_groups(&svg);
    let named = |name: &str| groups.iter().any(|(n, _)| n == name);
    for place in &map.places {
        let part = place.part.as_deref().unwrap();
        assert!(named(part), "{} ({part}) not drawn: {groups:?}", place.name);
    }
    let lends = map.wires.iter().find(|w| w.key.from == "Loan").unwrap();
    for words in lends.words.iter().flatten() {
        assert!(named(words), "{words} not drawn");
    }
    assert!(lends.words.iter().all(Option::is_some), "{:?}", lends.words);
    let lending = map.places.iter().find(|p| p.name == "Lending").unwrap();
    let lending = lending.part.as_deref().unwrap();
    for (_, group) in groups.iter().filter(|(n, _)| n == lending) {
        assert!(
            !group.contains(">Loan<") && !group.contains(">Copy<"),
            "{group}"
        );
    }
    // The note inside Lending is drawn in a part of its own, by
    // Copy's, and Lending's holds nothing of it.
    assert!(
        groups
            .iter()
            .any(|(n, g)| n == "note-class-Copy-right-1" && g.contains("shelf")),
        "the note in a part of its own: {groups:?}"
    );
    assert!(
        !groups
            .iter()
            .any(|(n, g)| n == lending && g.contains("shelf"))
    );
    let ground = crate::without_parts(&svg).unwrap();
    assert!(!ground.contains("shelf"), "{ground}");
}

/// A box's shadow is drawn in its part: it goes where the box goes,
/// and stays off the ground.
#[test]
fn a_shadow_goes_with_its_box() {
    let source =
        "@startuml\nskinparam shadowing true\nclass Loan\nclass Copy\nLoan --> Copy\n@enduml\n";
    let (svg, _) = crate::render_mapped(source, None).unwrap();
    assert!(svg.contains(r##"fill="#000000""##), "shadows drawn: {svg}");
    let ground = crate::without_parts(&svg).unwrap();
    assert!(!ground.contains(r##"fill="#000000""##), "{ground}");
}

/// A namespace and a class of one name are two parts, the namespace's
/// holding nothing of the classes in it.
#[test]
fn a_namespace_and_its_class_of_one_name_are_two_parts() {
    let diagram = super::super::mermaid::from_mermaid(
        "classDiagram\nnamespace Order {\n  class Order\n  class Line\n}\n",
    )
    .unwrap();
    let (svg, map) = draw_mapped(&diagram).unwrap();
    let orders: Vec<&str> = map
        .places
        .iter()
        .filter(|p| p.name == "Order")
        .filter_map(|p| p.part.as_deref())
        .collect();
    assert_eq!(orders.len(), 2, "{:?}", map.places);
    assert_ne!(orders[0], orders[1]);
    let groups = part_groups(&svg);
    let space = map
        .places
        .iter()
        .find(|p| p.name == "Order" && p.frame)
        .and_then(|p| p.part.as_deref())
        .unwrap();
    for (_, group) in groups.iter().filter(|(n, _)| n == space) {
        assert!(!group.contains(">Line<"), "{group}");
        assert_eq!(group.matches("<rect").count(), 0, "{group}");
    }
}

#[test]
fn a_cloud_keeps_to_the_edge_of_its_box() {
    let rect = Rect {
        x: 10.0,
        y: 20.0,
        w: 240.0,
        h: 150.0,
    };
    let path = cloud_path(rect);
    let numbers: Vec<f32> = path
        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter_map(|part| part.parse().ok())
        .collect();
    assert!(numbers.len() > 40, "{path}");
    for pair in numbers.chunks(2) {
        let (x, y) = (pair[0], pair[1]);
        // Handles reach past the box by a third of the dip; the curve
        // itself, three quarters of the way, stays on the box's edge.
        let out = CLOUD_DIP / 0.75 - CLOUD_DIP;
        assert!(
            x >= rect.x - out - 0.01 && x <= rect.x + rect.w + out + 0.01,
            "{x}"
        );
        assert!(
            y >= rect.y - out - 0.01 && y <= rect.y + rect.h + out + 0.01,
            "{y}"
        );
    }
    // Where two bumps meet, each curve's end, the edge dips CLOUD_DIP
    // in from the nearest side, no deeper.
    for end in numbers.chunks(2).skip(3).step_by(3) {
        let (x, y) = (end[0], end[1]);
        let nearest = (x - rect.x)
            .min(rect.x + rect.w - x)
            .min(y - rect.y)
            .min(rect.y + rect.h - y);
        assert!((nearest - CLOUD_DIP).abs() < 0.01, "({x}, {y}): {nearest}");
    }
}

fn scene_of(source: &str) -> Scene {
    let (_, lines) = crate::source::body(source).unwrap();
    let diagram = parse(&lines).unwrap_or_else(|err| panic!("{err:?}"));
    let skin = Skin::default();
    let canvas = Canvas::new(&skin.font_name, false);
    layout_group(&diagram.root, &skin, canvas.family(), true).unwrap()
}

/// `source` laid out, its lines across boxes linked and its ports set
/// on their borders, as [`drawn`] does.
fn ported_scene(source: &str) -> Scene {
    let (_, lines) = crate::source::body(source).unwrap();
    let diagram = parse(&lines).unwrap_or_else(|err| panic!("{err:?}"));
    let skin = Skin::default();
    let canvas = Canvas::new(&skin.font_name, false);
    let mut scene = layout_group(&diagram.root, &skin, canvas.family(), true).unwrap();
    link_crossings(&diagram.root, &mut scene, &skin, canvas.family()).unwrap();
    ports(&diagram.root, &mut scene).unwrap();
    scene
}

/// Left to right, the lines into a use case's narrow end meet it near
/// its middle, each at a point of its own, on the ellipse.
#[test]
fn the_lines_into_a_use_case_s_narrow_end_stand_apart() {
    let scene = scene_of(
        "@startuml\nleft to right direction\n:A1:\n:A2:\n:A3:\n(Use it) as U\nA1 --> U\nA2 --> U\nA3 --> U\n@enduml\n",
    );
    let ellipse = scene
        .nodes
        .iter()
        .find(|node| node.item.shape == Shape::UseCase)
        .unwrap()
        .rect;
    let (cx, cy) = (ellipse.x + ellipse.w / 2.0, ellipse.y + ellipse.h / 2.0);
    let mut ends: Vec<(f32, f32)> = scene
        .edges
        .iter()
        .map(|edge| *edge.points.last().unwrap())
        .collect();
    ends.sort_by(|a, b| a.1.total_cmp(&b.1));
    assert!(ends.windows(2).all(|w| w[1].1 - w[0].1 > 2.0), "{ends:?}");
    for (x, y) in ends {
        let on = ((x - cx) / (ellipse.w / 2.0)).powi(2) + ((y - cy) / (ellipse.h / 2.0)).powi(2);
        assert!((on - 1.0).abs() < 0.02, "({x}, {y}) on {ellipse:?}: {on}");
        assert!(
            (y - cy).abs() <= ellipse.h * 0.15 + 0.5,
            "({x}, {y}) near the middle"
        );
    }
}

/// Lines meet a closed package or folder where its outline is: out of
/// its right side under the tab, onto its body beside the tab from
/// above, not in the air over it; a circle stands on a package.
#[test]
fn lines_meet_a_package_where_its_outline_is() {
    let scene = scene_of(
        "@startuml\nleft to right direction\nfolder F\n[A]\n[B]\nF --> A\nF --> B\n@enduml\n",
    );
    let folder = scene.nodes.iter().find(|n| n.item.name == "F").unwrap();
    let tab = drawn_tab(folder);
    for edge in &scene.edges {
        let (x, y) = edge.points[0];
        assert!(
            (x - folder.rect.x - folder.rect.w).abs() < 0.5,
            "({x}, {y})"
        );
        assert!(y > tab.y + tab.h + 1.0, "({x}, {y}) under {tab:?}");
    }
    let scene =
        scene_of("@startuml\nfolder F\n[A]\n[B]\n[C]\nA --> F\nB --> F\nC --> F\n@enduml\n");
    let folder = scene.nodes.iter().find(|n| n.item.name == "F").unwrap();
    let tab = drawn_tab(folder);
    for edge in &scene.edges {
        let (x, y) = *edge.points.last().unwrap();
        let on = match x > tab.x + tab.w {
            true => tab.y + tab.h,
            false => tab.y,
        };
        assert!((y - on).abs() < 0.5, "({x}, {y}) on {tab:?}");
    }
    let scene = scene_of("@startuml\nclass A\npackage N {\n}\nN -() c\n@enduml\n");
    let package = scene.nodes.iter().find(|n| n.item.name == "N").unwrap();
    let tab = drawn_tab(package);
    let (_, y) = scene.edges[0].points[0];
    assert!(y > tab.y + tab.h + 1.0, "{y} under {tab:?}");
    assert!(scene.nodes.iter().any(|n| n.item.shape == Shape::Lollipop));
}

/// A port stands on its component's border, as PlantUML draws it:
/// `portin` (and `port`) on the top, `portout` on the bottom, its
/// name beside the line that meets its square; the lines meet the
/// square; the component's name keeps off those lines. One outside a
/// component, or in a diagram left to right, is left to PlantUML.
#[test]
fn ports_stand_on_their_component_s_border() {
    let scene = ported_scene(
        "@startuml\n[i]\ncomponent C {\n  portin p1\n  portout po\n  component c1\n}\n[o]\ni --> p1\np1 --> c1\nc1 --> po\npo --> o\n@enduml\n",
    );
    let frame = scene.nodes.iter().find(|n| n.item.name == "C").unwrap();
    let port = |name: &str| {
        frame
            .children
            .nodes
            .iter()
            .find(|n| n.item.name == name)
            .unwrap()
            .rect
    };
    let (p1, po) = (port("p1"), port("po"));
    let r = frame.rect;
    assert!((p1.y + p1.h / 2.0 - r.y).abs() < 0.5, "{p1:?} on {r:?}");
    assert!(
        (po.y + po.h / 2.0 - (r.y + r.h)).abs() < 0.5,
        "{po:?} on {r:?}"
    );
    assert_eq!((p1.w, p1.h), (PORT, PORT));
    // Every end that meets a port meets its square's top or bottom.
    let mut wires = Vec::new();
    let mut scene = scene;
    every_wire(&mut scene, &mut |points| wires.push(points.clone()));
    for square in [p1, po] {
        let cx = square.x + square.w / 2.0;
        let on = |&(x, y): &(f32, f32)| {
            (x - cx).abs() < 0.5
                && ((y - square.y).abs() < 0.5 || (y - square.y - square.h).abs() < 0.5)
        };
        let ends = wires
            .iter()
            .flat_map(|w| [w[0], w[w.len() - 1]])
            .filter(on)
            .count();
        assert_eq!(ends, 2, "{square:?}: {wires:?}");
    }
    // Lines meet the squares straight, without a step aside left over.
    for w in &wires {
        assert!(w.len() <= 4, "{w:?}");
    }
    // The name over the square stands left of the line into it.
    let frame = scene.nodes.iter().find(|n| n.item.name == "C").unwrap();
    let name = port_name(
        frame
            .children
            .nodes
            .iter()
            .find(|n| n.item.name == "p1")
            .unwrap(),
    );
    assert!(
        name.x + name.w < p1.x + p1.w / 2.0 - 5.0,
        "{name:?} by {p1:?}"
    );
    assert!(name.y + name.h <= p1.y, "{name:?} over {p1:?}");
    let err = crate::render("@startuml\nport p\n[A] --> p\n@enduml\n").unwrap_err();
    assert!(err.reason.contains("outside a component"), "{err:?}");
    // Left-to-right ports sit on the left (`portin`) and right (`portout`) borders.
    let ltr = ported_scene(
        "@startuml\nleft to right direction\n[A] --> p1\ncomponent C {\n  portin p1\n  portout p2\n  component i\n  p1 --> i\n  i --> p2\n}\np2 --> [B]\n@enduml\n",
    );
    let c_frame = ltr.nodes.iter().find(|n| n.item.name == "C").unwrap();
    let lp1 = c_frame
        .children
        .nodes
        .iter()
        .find(|n| n.item.name == "p1")
        .unwrap();
    let lp2 = c_frame
        .children
        .nodes
        .iter()
        .find(|n| n.item.name == "p2")
        .unwrap();
    assert!((lp1.rect.x + lp1.rect.w / 2.0 - c_frame.rect.x).abs() < 0.5);
    assert!((lp2.rect.x + lp2.rect.w / 2.0 - (c_frame.rect.x + c_frame.rect.w)).abs() < 0.5);
    // A stereotype of a port is not drawn.
    let svg = crate::render("@startuml\ncomponent C {\n  portin p <<st>>\n}\n[A] --> p\n@enduml\n")
        .unwrap();
    assert!(!svg.contains("st»"), "{svg}");
}

/// Found in review (2026-11-30): a line that meets a port from the
/// other side of its border would run through the box, one within a
/// rank would end in the air, and a loop or a note would stand where
/// the port was laid: they are left to PlantUML.
#[test]
fn what_a_port_cannot_take_is_left_to_plantuml() {
    for (body, why) in [
        (
            "component C {\n portin p1\n component c1\n component c2\n}\nc1 --> c2\nc2 --> p1",
            "other side",
        ),
        (
            "component C {\n portout p1\n component c1\n}\np1 --> c1",
            "other side",
        ),
        (
            "component C {\n portin p1\n component c1\n}\n[x] --> p1\np1 -> c1",
            "within a rank",
        ),
        (
            "component C {\n portin p1\n component c1\n}\n[x] --> p1\np1 --> p1",
            "to itself",
        ),
        (
            "component C {\n portin p1\n component c1\n}\n[x] --> p1\np1 --> c1\nnote right of p1 : hi",
            "a note",
        ),
    ] {
        let source = format!("@startuml\n{body}\n@enduml\n");
        let err = crate::render(&source).unwrap_err();
        assert!(err.reason.contains(why), "{body}: {err:?}");
    }
}

/// Found in review (2026-11-30): a port's name keeps off another
/// port's name, a container's name and a line's words; it stands in
/// the box's look's words, not in a color for its square's fill.
#[test]
fn a_port_s_name_keeps_off_other_words() {
    let scene = ported_scene(
        "@startuml\ncomponent A {\n portout aout\n component a1\n}\ncomponent B {\n portin bin\n component b1\n}\na1 --> aout\naout --> bin\nbin --> b1\n@enduml\n",
    );
    let name = |key: &str| {
        fn find<'a>(nodes: &'a [Placed], key: &str) -> Option<&'a Placed> {
            nodes.iter().find_map(|n| match n.item.name == key {
                true => Some(n),
                false => find(&n.children.nodes, key),
            })
        }
        port_name(find(&scene.nodes, key).unwrap())
    };
    let (a, b) = (name("aout"), name("bin"));
    let apart = |a: Rect, b: Rect| {
        a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y
    };
    assert!(apart(a, b), "{a:?} {b:?}");
    // Found in review (2026-11-30): long names of ports side by side
    // stood one on the other.
    let scene = ported_scene(
        "@startuml\ncomponent C {\n portin portnameislong\n component c1\n}\ncomponent D {\n portin otherlongname\n component d1\n}\n[x] --> portnameislong\n[x] --> otherlongname\nportnameislong --> c1\notherlongname --> d1\n@enduml\n",
    );
    let named = |key: &str| {
        fn find<'a>(nodes: &'a [Placed], key: &str) -> Option<&'a Placed> {
            nodes.iter().find_map(|n| match n.item.name == key {
                true => Some(n),
                false => find(&n.children.nodes, key),
            })
        }
        port_name(find(&scene.nodes, key).unwrap())
    };
    let (a, b) = (named("portnameislong"), named("otherlongname"));
    assert!(apart(a, b), "{a:?} {b:?}");
    // A hidden line from a port to itself is no line.
    assert!(
        crate::render("@startuml\ncomponent C {\n portin p1\n component c1\n}\n[x] --> p1\np1 --> c1\np1 -[hidden]-> p1\n@enduml\n").is_ok()
    );
    let svg = crate::render(
        "@startuml\ncomponent C {\n portin p1 #navy\n component c1\n}\n[x] --> p1\np1 --> c1\n@enduml\n",
    )
    .unwrap();
    let at = svg.find(">p1<").unwrap();
    let fill = svg[..at].rfind("fill=\"").unwrap() + 6;
    assert_eq!(&svg[fill..fill + 7], "#000000", "{svg}");
}

/// Found in review (2026-11-30): a line meeting a queue's side off its
/// middle started in the air beside its round end; it meets the end.
#[test]
fn a_line_meets_a_queue_s_round_end() {
    let rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 100.0,
        h: 80.0,
    };
    let mut points = vec![(100.0, 10.0), (150.0, 10.0)];
    shapes::onto_queue(rect, &mut points, true);
    assert!(
        points[0].0 < 100.0 && points[0].0 > 100.0 - shapes::BOW,
        "{points:?}"
    );
    let mut middle = vec![(100.0, 40.0), (150.0, 40.0)];
    shapes::onto_queue(rect, &mut middle, true);
    assert!((middle[0].0 - 100.0).abs() < 0.01, "{middle:?}");
}

/// An action's right side comes to a point and a process's left side
/// takes one in; a line's end off the middle reaches the outline.
#[test]
fn a_line_meets_an_action_s_point_and_a_process_s_notch() {
    let rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 100.0,
        h: 40.0,
    };
    let mut right = vec![(100.0, 10.0), (150.0, 10.0)];
    shapes::onto_arrow(rect, false, &mut right, true);
    assert!((right[0].0 - 95.0).abs() < 0.01, "{right:?}");
    let mut tip = vec![(100.0, 20.0), (150.0, 20.0)];
    shapes::onto_arrow(rect, false, &mut tip, true);
    assert!((tip[0].0 - 100.0).abs() < 0.01, "{tip:?}");
    // An action's left side is straight; a process's takes its notch
    // in, deepest in the middle.
    let mut left = vec![(-50.0, 20.0), (0.0, 20.0)];
    shapes::onto_arrow(rect, false, &mut left, false);
    assert!(left[1].0.abs() < 0.01, "{left:?}");
    shapes::onto_arrow(rect, true, &mut left, false);
    assert!((left[1].0 - shapes::NOTCH).abs() < 0.01, "{left:?}");
}

/// `action`, `process`, `collections` and `label` are drawn as
/// PlantUML draws them: a box with a point, one with a point and a
/// notch, a box with another behind it, and words without a box; an
/// action and a process hold others, their words clear of the point.
#[test]
fn actions_processes_collections_and_labels() {
    let svg = crate::render(
        "@startuml\naction A\nprocess P\ncollections C\nlabel L\nA --> P\nP --> C\nC --> L\n@enduml\n",
    )
    .unwrap();
    let shapes = polygons(&svg);
    assert!(shapes.iter().any(|p| p.len() == 5), "{svg}");
    assert!(shapes.iter().any(|p| p.len() == 6), "{svg}");
    // The collection's two boxes, no box for the label.
    assert_eq!(svg.matches("<rect").count(), 2, "{svg}");
    let scene = scene_of(
        "@startuml\nprocess \"A process\" as P {\n  [inner]\n}\nhexagon H {\n  [inside]\n}\n@enduml\n",
    );
    for (outer, notch) in [(0, shapes::NOTCH), (1, HEX_INSET)] {
        let frame = &scene.nodes[outer];
        let inner = frame.children.nodes[0].rect;
        assert!(
            inner.x >= frame.rect.x + notch
                && inner.x + inner.w <= frame.rect.x + frame.rect.w - notch,
            "{inner:?} in {:?}",
            frame.rect
        );
    }
}

/// A boundary, a control and an entity are drawn as PlantUML draws
/// them: a circle with its mark, its stereotypes over it and its name
/// under it; a business actor and use case with a stroke.
#[test]
fn figures_have_their_marks() {
    let scene = scene_of("@startuml\n[C]\nboundary B <<edge>>\n@enduml\n");
    let b = scene.nodes.iter().find(|n| n.item.name == "B").unwrap();
    let top = figure_top(b);
    let (area, _) = text_area(b);
    assert!(
        top > area.y + 10.0,
        "the stereotype over the figure: {top} in {area:?}"
    );
    assert!(
        top + shapes::FIGURE < b.rect.y + b.rect.h - 10.0,
        "the name under it"
    );
    let svg = crate::render("@startuml\n[C]\nboundary B\ncontrol K\nentity E\n@enduml\n").unwrap();
    assert_eq!(svg.matches("<ellipse").count(), 3, "{svg}");
    // The boundary's bar and its tie, the entity's line.
    assert_eq!(svg.matches("<line").count(), 3, "{svg}");
    // The control's arrow head.
    assert_eq!(
        polygons(&svg).iter().filter(|p| p.len() == 4).count(),
        1,
        "{svg}"
    );
    let plain = crate::render("@startuml\nactor A\n(U)\n@enduml\n").unwrap();
    let business = crate::render("@startuml\nactor/ A\n(U)/\n@enduml\n").unwrap();
    assert_eq!(
        business.matches("<line").count(),
        plain.matches("<line").count() + 2,
        "{business}"
    );
}

/// Found in review (2026-12-01): a label's words were turned for the
/// fill written on it, which it has no box for; they keep their color.
#[test]
fn a_label_s_words_keep_their_color() {
    let svg =
        crate::render("@startuml\nlabel \"Dark label\" as L #000000\n[C]\n@enduml\n").unwrap();
    let end = svg.find(">Dark label</tspan>").unwrap();
    let tag = &svg[svg[..end].rfind("<tspan").unwrap()..end];
    assert!(tag.contains("fill=\"#000000\""), "{tag}");
}

/// Found in review (2026-12-01): circles against one box merged into
/// one, lines side by side put theirs against each other, and a
/// multiplicity stood on a socket's arc. Each line keeps its own,
/// apart, its multiplicity beside it.
#[test]
fn circles_against_a_box_keep_apart() {
    let tips = |source: &str| {
        let scene = scene_of(source);
        let mut xs: Vec<f32> = scene
            .edges
            .iter()
            .map(|edge| edge.points[edge.points.len() - 1].0)
            .collect();
        xs.sort_by(f32::total_cmp);
        xs
    };
    let merged = tips("@startuml\nnode A\nnode B\nnode C\nA --0 C\nB --0 C\n@enduml\n");
    assert!(merged[1] - merged[0] >= 2.0 * BALL, "{merged:?}");
    let side = tips("@startuml\nnode A\nnode B\nA --0 B\nA --0 B\nA --(0 B\n@enduml\n");
    assert!(
        side.windows(2).all(|w| w[1] - w[0] >= 2.0 * BALL + 2.0),
        "{side:?}"
    );
    let scene = scene_of("@startuml\nnode A\nnode B\nA \"1\" --(0 \"many\" B\n@enduml\n");
    let edge = &scene.edges[0];
    let around = containers(&scene);
    let n = edge.points.len();
    let (tip, before) = (edge.points[n - 1], edge.points[n - 2]);
    let len = ((tip.0 - before.0).powi(2) + (tip.1 - before.1).powi(2)).sqrt();
    let ball = (
        tip.0 + (before.0 - tip.0) / len * BALL,
        tip.1 + (before.1 - tip.1) / len * BALL,
    );
    let many = card_rects(edge, &around).last().unwrap();
    let near = (
        ball.0.clamp(many.x, many.x + many.w),
        ball.1.clamp(many.y, many.y + many.h),
    );
    let gap = ((near.0 - ball.0).powi(2) + (near.1 - ball.1).powi(2)).sqrt();
    assert!(gap >= BALL, "{many:?} beside the ball at {ball:?}");
}

/// The shapes PlantUML 1.2026 draws: a component's mark of three
/// boxes, an agent and a card as plain boxes, a stack open at its top
/// with its top edge past its sides, a storage of round ends, a frame
/// holding nothing with its corner over its words, a folder's tab
/// empty over its name.
#[test]
fn boxes_have_plantuml_s_shapes_of_today() {
    let part = |source: &str, class: &str| {
        let svg = crate::render(&format!("@startuml\n{source}\n@enduml\n")).unwrap();
        let at = svg
            .find(&format!("class=\"{class}\""))
            .unwrap_or_else(|| panic!("{svg}"));
        let end = at + svg[at..].find("</g>").unwrap();
        svg[at..end].to_owned()
    };
    assert_eq!(
        part("component C", "component-C").matches("<rect").count(),
        4
    );
    let agent = part("agent A", "agent-A");
    assert!(
        agent.matches("<rect").count() == 1 && !agent.contains("<ellipse"),
        "{agent}"
    );
    let stack = part("stack S", "stack-S");
    assert!(stack.contains("<path") && stack.contains(" A"), "{stack}");
    let storage = part("storage D", "storage-D");
    assert!(
        storage.contains("<path") && !storage.contains("<ellipse"),
        "{storage}"
    );
    let frame = part("frame F", "frame-F");
    assert!(frame.contains("<polyline"), "{frame}");
    let scene = scene_of("@startuml\nframe F\nfolder D\n@enduml\n");
    let frame = scene.nodes.iter().find(|n| n.item.name == "F").unwrap();
    let (area, _) = text_area(frame);
    assert!(area.y >= frame.rect.y + shapes::CORNER, "{area:?}");
    let folder = scene.nodes.iter().find(|n| n.item.name == "D").unwrap();
    assert!(
        matches!(folder.item.rows[0], Row::Space(_)),
        "the tab is empty"
    );
}

/// Found in review (2026-12-02): a circle's words reached out of a
/// closed container, an opened stack's boxes past its wall, a note's
/// tail on a circle into the air beside it and over an actor through
/// its stereotypes, a folder's tab doubled back at its foot, a stack's
/// wings left the picture with large corners, a sketched storage
/// spiked. Each stays where it belongs now.
#[test]
fn words_walls_and_tails_stay_where_they_belong() {
    let scene = scene_of(
        "@startuml\npackage P {\n  interface \"Wide name of K\" as K <<inner stereo>>\n  component D\n  K -- D\n}\n@enduml\n",
    );
    let frame = &scene.nodes[0];
    let circle = frame
        .children
        .nodes
        .iter()
        .find(|n| n.item.shape == Shape::Lollipop)
        .expect("a circle");
    let words = lollipop_name(circle);
    assert!(
        words.y >= frame.rect.y && words.y + words.h <= frame.rect.y + frame.rect.h,
        "{words:?} in {:?}",
        frame.rect
    );
    let scene = ported_scene(
        "@startuml\nstack S {\n  component A\n  component X\n}\ncomponent B\nB --> A\n@enduml\n",
    );
    let stack = scene.nodes.iter().find(|n| n.item.name == "S").unwrap();
    let wall = stack.rect.x + shapes::WING;
    let inner = |node: &Placed| {
        node.children
            .nodes
            .iter()
            .map(|n| n.rect.x)
            .fold(f32::INFINITY, f32::min)
    };
    assert!(inner(stack) >= wall, "{} past {wall}", inner(stack));
    let svg = crate::render("@startuml\nfolder D\n@enduml\n").unwrap();
    assert!(!svg.contains("L51.5,") && !svg.contains("L50,22"), "{svg}");
    let svg = crate::render(
        "@startuml\nskinparam roundCorner 40\nstack \"one\\ntwo\\nthree\\nfour\" as S\n@enduml\n",
    )
    .unwrap();
    let at = svg.find("<path d=\"M").unwrap() + "<path d=\"M".len();
    let x: f32 = svg[at..at + svg[at..].find(',').unwrap()].parse().unwrap();
    assert!(x >= -0.01, "the left wing stays in the picture: {svg}");
    // A storage as narrow as its round ends draws no side of no length.
    let svg = crate::render("@startuml\nstorage S\n@enduml\n").unwrap();
    let path = &svg[svg.find("<path d=\"").unwrap() + 9..];
    let d = &path[..path.find('"').unwrap()];
    assert!(d.matches('A').count() == 4 && !d.contains(" L"), "{d}");
}

/// The component's name keeps off the line of a port under it.
#[test]
fn a_component_s_name_keeps_off_its_ports_lines() {
    let mut scene = ported_scene(
        "@startuml\ncomponent C {\n  portin p1\n  portout p2\n}\np1 --> p2\n@enduml\n",
    );
    let mut wires = Vec::new();
    every_wire(&mut scene, &mut |points| wires.push(points.clone()));
    let frame = scene.nodes.iter().find(|n| n.item.name == "C").unwrap();
    let (area, _) = text_area(frame);
    let w = header_width(frame);
    let (x0, x1) = (area.x + (area.w - w) / 2.0, area.x + (area.w + w) / 2.0);
    for points in &wires {
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if (a.0 - b.0).abs() < 0.5 {
                assert!(
                    a.0 < x0 - 1.0 || a.0 > x1 + 1.0,
                    "{a:?} through the name {x0}..{x1}"
                );
            }
        }
    }
}

/// Found in review (2026-11-30): PlantUML draws a circle beside its
/// package also where the package stands in another or opens; the
/// layout would lay it into the next rank, so it is left to PlantUML.
/// Written beside the package, in the same container, it is drawn.
#[test]
fn a_circle_stands_beside_its_package_or_is_left_to_plantuml() {
    for (source, why) in [
        (
            "@startuml\npackage Outer {\n  package Inner {\n    class A\n  }\n}\nInner -() c\n@enduml\n",
            "in another package",
        ),
        (
            "@startuml\npackage N {\n  class A\n}\nN -() c\nA --> X\n@enduml\n",
            "that opens",
        ),
    ] {
        let err = crate::render(source).unwrap_err();
        assert!(err.reason.contains(why), "{source}: {err:?}");
    }
    let scene = scene_of(
        "@startuml\npackage Outer {\n  package Inner {\n    class A\n  }\n  Inner -() c\n}\n@enduml\n",
    );
    let outer = &scene.nodes[0].children;
    let inner = outer.nodes.iter().find(|n| n.item.name == "Inner").unwrap();
    let circle = outer
        .nodes
        .iter()
        .find(|n| n.item.shape == Shape::Lollipop)
        .unwrap();
    assert!(circle.rect.x > inner.rect.x + inner.rect.w, "beside it");
}

/// A container laid out on its own grows around the notes of what it
/// holds; a note's dashed line to a use case ends on its ellipse.
#[test]
fn a_container_holds_its_notes_and_ties_end_on_what_is_drawn() {
    let scene = scene_of(
        "@startuml\npackage P {\n  class A\n  note right of A\n    one\n    two\n    three\n    four\n    five\n  end note\n}\nclass Q\nP --> Q\n@enduml\n",
    );
    let package = scene.nodes.iter().find(|n| n.item.name == "P").unwrap();
    let note = &package.children.notes[0];
    let r = package.rect;
    assert!(
        note.x >= r.x
            && note.y >= r.y
            && note.x + note.w <= r.x + r.w
            && note.y + note.h <= r.y + r.h,
        "{note:?} in {r:?}"
    );
    let svg = crate::render(
        "@startuml\n:A1:\n:A2:\n:A3:\n(Use the application) as U\nA1 --> U\nA2 --> U\nA3 --> U\nnote top of U : over the use case\n@enduml\n",
    )
    .unwrap();
    let use_case = scene_of(
        "@startuml\n:A1:\n:A2:\n:A3:\n(Use the application) as U\nA1 --> U\nA2 --> U\nA3 --> U\nnote top of U : over the use case\n@enduml\n",
    );
    let ellipse = use_case
        .nodes
        .iter()
        .find(|n| n.item.shape == Shape::UseCase)
        .unwrap()
        .rect;
    let (cx, cy) = (ellipse.x + ellipse.w / 2.0, ellipse.y + ellipse.h / 2.0);
    // The note's part: its dashed line, or its tail, ends on the ellipse.
    let part = &svg[svg
        .find("class=\"note-usecase-U-top-1\"")
        .expect("the note's part")..];
    let part = &part[..part.find("</g>").expect("its end")];
    let numbers: Vec<f32> = part
        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter_map(|n| n.parse().ok())
        .collect();
    let touches = numbers.windows(2).any(|p| {
        let on =
            ((p[0] - cx) / (ellipse.w / 2.0)).powi(2) + ((p[1] - cy) / (ellipse.h / 2.0)).powi(2);
        (on - 1.0).abs() < 0.03
    });
    assert!(touches, "{part}");
}

/// A note along the flow has room of its own between the ranks: on
/// no box and on no line, in a container too, and when the flow runs
/// across.
#[test]
fn a_note_along_the_flow_has_room_of_its_own() {
    fn gather(scene: &Scene, boxes: &mut Vec<Rect>, notes: &mut Vec<Rect>) {
        for node in &scene.nodes {
            if !node.item.composite {
                boxes.push(node.rect);
            }
            gather(&node.children, boxes, notes);
        }
        notes.extend(scene.notes.iter().map(|n| Rect {
            x: n.x,
            y: n.y,
            w: n.w,
            h: n.h,
        }));
    }
    for source in [
        "class A\nclass B\nA --> B\nnote bottom of A : under A",
        "package P {\n  class A\n  note bottom of A : under A\n}\nclass B\nA --> B",
        "class A\nclass B\nA -[hidden]--> B\nnote bottom of A : under A",
        "left to right direction\n[A] --> [B]\nnote right of A : beside A",
    ] {
        let scene = scene_of(&format!("@startuml\n{source}\n@enduml\n"));
        let (mut boxes, mut notes) = (Vec::new(), Vec::new());
        gather(&scene, &mut boxes, &mut notes);
        let [note] = notes.as_slice() else {
            panic!("{source}: one note, {notes:?}");
        };
        for rect in &boxes {
            assert!(
                !crate::sheet::overlap(*note, *rect),
                "{source}: {note:?} on {rect:?}"
            );
        }
        for wire in scene.every_wire() {
            if wire.look.hidden {
                continue;
            }
            for pair in wire.points.windows(2) {
                assert!(
                    !crate::sheet::crosses(pair[0], pair[1], *note),
                    "{source}: {pair:?} through {note:?}"
                );
            }
        }
    }
}

/// Words in brackets (`node n [ … ]`) stand at the box's left, tied
/// to their lines, their rules from edge to edge, as in a cloud, a
/// queue and a person; in a use case in its middle; in a folder's
/// body under an empty tab, in a package's in its middle under a tab
/// with its name.
#[test]
fn words_in_brackets_stand_at_the_left_with_rules_across() {
    let source = "@startuml\n[A]\nnode n [\nfirst\n----\nsecond line\n]\nusecase u [\nfirst\n----\nsecond\n]\nfolder f [\nfirst\n]\ncard k [\nfirst\n]\npackage p [\nfirst\n]\ncloud c [\nfirst\n]\nqueue q [\nfirst\n]\nperson s [\nfirst\n]\n@enduml\n";
    let scene = scene_of(source);
    let item = |key: &str| {
        let node = scene.nodes.iter().find(|n| n.item.name == key).unwrap();
        (&node.item, node.rect)
    };
    let (node, rect) = item("n");
    assert!(node.across && matches!(node.rows[0], Row::Left(_)));
    let (use_case, _) = item("u");
    assert!(!use_case.across && matches!(use_case.rows[0], Row::Center(_)));
    let (folder, _) = item("f");
    assert_eq!(folder.body, 1);
    assert!(matches!(folder.rows[0], Row::Space(_)) && matches!(folder.rows[1], Row::Left(_)));
    let (package, _) = item("p");
    assert_eq!(package.body, 1);
    assert!(package.across);
    assert!(matches!(&package.rows[0], Row::Center(name) if name.width > 0.0));
    assert!(matches!(package.rows[1], Row::Center(_)));
    for key in ["c", "q", "s"] {
        let (round, _) = item(key);
        assert!(
            round.across && matches!(round.rows[0], Row::Left(_)),
            "{key}"
        );
    }
    // The rule reaches the node's front face from edge to edge.
    let svg = crate::render(source).unwrap();
    let rule = format!("<path d=\"M{} ", crate::svg::n(rect.x));
    let end = format!("H{}\"", crate::svg::n(rect.x + rect.w - DEPTH));
    assert!(
        svg.match_indices(&rule).any(|(at, _)| {
            let tag = &svg[at..at + svg[at..].find('>').unwrap()];
            tag.contains(&end)
        }),
        "{rule} … {end}: {svg}"
    );
    // Its words are tied to the lines that write them, from the first.
    let (_, map) = draw_mapped(&match crate::parse(source).unwrap() {
        crate::Diagram::Structure(d) => d,
        _ => panic!("a structure diagram"),
    })
    .unwrap();
    assert!(
        map.tied.iter().any(|tie| tie.line == 3 && tie.span == 3),
        "{:?}",
        map.tied
    );
    // A card has no rule under its name, as PlantUML 1.2026 draws it:
    // as high as a rectangle of the same name.
    let (card, _) = item("k");
    assert!(card.across);
    let height = |kind: &str| {
        let scene = scene_of(&format!("@startuml\n[A]\n{kind} first\n@enduml\n"));
        scene
            .nodes
            .iter()
            .find(|n| n.item.name == "first")
            .unwrap()
            .rect
            .h
    };
    assert_eq!(height("card"), height("rectangle"));
}

/// A use case's ellipse grows until words of several lines lie inside
/// it at their corners too; a name of one line leaves it as it was.
#[test]
fn an_ellipse_holds_words_of_several_lines() {
    let scene = scene_of(
        "@startuml\nusecase UC1 as \"You can use\nseveral lines to define your usecase.\nYou can also use separators.\n--\nSeveral separators are possible.\"\nusecase Short\n@enduml\n",
    );
    let of = |key: &str| scene.nodes.iter().find(|n| n.item.name == key).unwrap();
    let wide = of("UC1");
    let (w, h) = (
        wide.item.rows.iter().map(Row::width).fold(0.0, f32::max),
        wide.item.rows.iter().map(Row::height).sum::<f32>(),
    );
    let corner = (w / wide.rect.w).powi(2) + (h / wide.rect.h).powi(2);
    assert!(corner <= 1.001, "{corner}: {w}x{h} in {:?}", wide.rect);
    let short = of("Short");
    assert_eq!(short.rect.h, 40.0);
}

/// A database's words stand under its cap, whose lower arc lies two
/// caps down: its name, and what it holds.
#[test]
fn a_database_s_words_stand_under_its_cap() {
    let source = "@startuml\n[X]\ndatabase MySql\ndatabase Outer {\n  [In]\n}\ndatabase {\n  [U]\n}\n@enduml\n";
    let scene = scene_of(source);
    let of = |key: &str| scene.nodes.iter().find(|n| n.item.name == key).unwrap();
    // The name of a database alone: between the caps.
    let alone = of("MySql");
    let (area, _) = text_area(alone);
    assert_eq!(area.y, alone.rect.y + 2.0 * CAP);
    let words: f32 = alone.item.rows.iter().map(Row::height).sum();
    assert!(area.h >= words + 2.0 * PAD_Y - 0.01, "{area:?} {words}");
    // What a database holds starts under the arc, named or not.
    for node in scene.nodes.iter().filter(|n| n.item.composite) {
        let inner = &node.children.nodes[0];
        assert!(
            inner.rect.y >= node.rect.y + 2.0 * CAP + PAD_Y - 0.01,
            "{:?} in {:?}",
            inner.rect,
            node.rect
        );
    }
}

/// A gradient is kept as written under a look (its id ends in
/// `-read`) only where the box's own words were made to read on both
/// its ends: not on a box that holds others, whose words were not
/// measured, nor a gradient of the skin's, nor one no words read on.
#[test]
fn a_gradient_its_words_read_on_says_so() {
    let read = |body: &str| {
        crate::render(&format!("@startuml\n{body}\n@enduml\n"))
            .unwrap()
            .contains("-read\"")
    };
    assert!(read("class A #pink/lightyellow"));
    assert!(read("class H #header:pink/lightblue {\n  x\n}"));
    assert!(!read("rectangle R #pink/lightyellow {\n  [A]\n}"));
    assert!(!read(
        "skinparam classBackgroundColor #pink/lightyellow\nclass A"
    ));
    assert!(!read("[C] #black/white"));
    // A skinparam's font color on a skinparam's gradient stays as
    // written, as in PlantUML.
    let svg = crate::render(
        "@startuml\nskinparam classBackgroundColor #pink/lightyellow\nskinparam classFontColor red\nclass A\n@enduml\n",
    )
    .unwrap();
    assert!(svg.contains("#FF0000"), "{svg}");
}

/// In the sketch look a header's band keeps off the border, which
/// wanders: three units, where it lies half the border's width in.
#[test]
fn a_sketched_header_band_keeps_off_the_border() {
    const BAND: &str = "omaspec-gradient-ffc0cb-add8e6-falling-";
    // The band's gradient is named by where it lies: x, y, w, h.
    let top = |body: &str| -> f32 {
        let svg = crate::render(&format!("@startuml\n{body}\n@enduml\n")).unwrap();
        let rest = &svg[svg.find(BAND).unwrap() + BAND.len()..];
        let place = &rest[..rest.find('"').unwrap()];
        place.split('-').nth(1).unwrap().parse().unwrap()
    };
    let class = "class H #header:pink/lightblue {\n  x\n}";
    let (plain, sketched) = (
        top(class),
        top(&format!("skinparam handwritten true\n{class}")),
    );
    assert!(plain < 1.0, "{plain}");
    assert!(sketched >= plain + 2.0, "{plain} {sketched}");
}

/// The lines into a use case share its side in the order of their
/// other ends, each ending on the ellipse, not all in its middle
/// (docs/adr/0012).
#[test]
fn the_lines_of_a_use_case_share_its_ellipse() {
    let scene = scene_of(
        "@startuml\n:A:\n:B:\n:C:\n(Use the application)\nA --> (Use the application)\nB --> (Use the application)\nC --> (Use the application)\n@enduml\n",
    );
    let ellipse = scene
        .nodes
        .iter()
        .find(|node| node.item.shape == Shape::UseCase)
        .unwrap()
        .rect;
    let (cx, cy) = (ellipse.x + ellipse.w / 2.0, ellipse.y + ellipse.h / 2.0);
    let mut ends: Vec<(f32, f32)> = scene
        .edges
        .iter()
        .map(|edge| *edge.points.last().unwrap())
        .collect();
    ends.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(ends.len(), 3);
    // Apart along the side, around its middle.
    assert!(
        ends[1].0 - ends[0].0 >= 15.0 && ends[2].0 - ends[1].0 >= 15.0,
        "{ends:?}"
    );
    assert!((ends[1].0 - cx).abs() < 0.5, "{ends:?}");
    for (x, y) in ends {
        // On the outline: the ellipse's own equation holds.
        let on = ((x - cx) / (ellipse.w / 2.0)).powi(2) + ((y - cy) / (ellipse.h / 2.0)).powi(2);
        assert!((on - 1.0).abs() < 0.02, "({x}, {y}) on {ellipse:?}: {on}");
    }
    // In the order of the actors: no line crosses another there.
    let from_left = |edge: &&PlacedEdge| edge.points[0].0;
    let first = scene
        .edges
        .iter()
        .min_by(|a, b| from_left(a).total_cmp(&from_left(b)));
    let last = scene
        .edges
        .iter()
        .max_by(|a, b| from_left(a).total_cmp(&from_left(b)));
    assert!(
        first.unwrap().points.last().unwrap().0 < last.unwrap().points.last().unwrap().0,
        "{:?}",
        scene.edges.iter().map(|e| &e.points).collect::<Vec<_>>()
    );
    // Two lines whose points before the use case lie on one another
    // (both run two ranks down to it) keep the order of their boxes.
    let scene = scene_of(
        "@startuml\n:Main Admin: as Admin\n(Use)\nUser -> (Start)\nUser --> (Use)\nAdmin ---> (Use)\n@enduml\n",
    );
    let end_of = |from_x: f32| {
        scene
            .edges
            .iter()
            .filter(|edge| edge.points.len() > 1)
            .min_by(|a, b| {
                (a.points[0].0 - from_x)
                    .abs()
                    .total_cmp(&(b.points[0].0 - from_x).abs())
            })
            .map(|edge| *edge.points.last().unwrap())
            .unwrap()
    };
    let actor = |key: &str| {
        let node = scene
            .nodes
            .iter()
            .find(|node| node.item.name == key)
            .unwrap();
        node.rect.x + node.rect.w / 2.0
    };
    let (admin, user) = (actor("Admin"), actor("User"));
    assert_eq!(admin < user, end_of(admin).0 < end_of(user).0);
}

#[test]
fn a_loop_s_multiplicities_stand_outside_it() {
    let svg = crate::render(
        "@startuml\nclass Usuario\nUsuario \"1\" -- \"0..*\" Usuario : supervisa >\n@enduml\n",
    )
    .unwrap();
    // The baseline of each word, and the middle of the box's side.
    let baseline = |word: &str| -> f32 {
        let at = svg.find(&format!(">{word}</tspan>")).expect("the word");
        let tag = &svg[svg[..at].rfind("<tspan").unwrap()..at];
        let y = tag.split("y=\"").nth(1).unwrap().split('"').next().unwrap();
        y.parse().unwrap()
    };
    let rect = &svg[svg.find("<rect").unwrap()..];
    let number = |name: &str| -> f32 {
        let value = rect.split(&format!(" {name}=\"")).nth(1).unwrap();
        value.split('"').next().unwrap().parse().unwrap()
    };
    let middle = number("y") + number("height") / 2.0;
    // Over the run that leaves, under the one that arrives (its
    // figures, 12 high, rise 8 over their baseline): neither between
    // the two.
    assert!(baseline("1") < middle - 9.0, "{svg}");
    assert!(baseline("0..*") - 8.0 > middle + 9.0, "{svg}");
}

#[test]
fn a_hidden_line_is_laid_out_and_not_drawn() {
    let shown = crate::render("rectangle a\nrectangle b\na --> b : seen\n").unwrap();
    let hidden = crate::render("rectangle a\nrectangle b\na -[hidden]-> b : unseen\n").unwrap();
    assert!(shown.contains("seen") && !hidden.contains("unseen"));
    // The line and its head are gone: only the two boxes are left.
    let shapes = |svg: &str| svg.matches("<p").count() + svg.matches("<line").count();
    assert!(shapes(&shown) >= shapes(&hidden) + 2, "{hidden}");
    // The two boxes stand as with the line: one under the other.
    let scene = scene_of("rectangle a\nrectangle b\na -[hidden]-> b\n");
    assert!(scene.nodes[1].rect.y > scene.nodes[0].rect.y + scene.nodes[0].rect.h);
    // Held to the right of the first, and beside it: no line joins it
    // to anything, and it does not drift from its neighbor.
    let scene = scene_of(
        "rectangle a\nrectangle b\nrectangle c\nrectangle wide_one_below\na --> b\nb --> wide_one_below\na -[hidden]right- c\n",
    );
    let (a, c) = (scene.nodes[0].rect, scene.nodes[2].rect);
    assert!((a.y - c.y).abs() < 0.5, "one rank");
    assert!(c.x > a.x + a.w && c.x - (a.x + a.w) < 80.0, "{a:?} {c:?}");
}

#[test]
fn a_title_and_its_list_start_at_the_left_when_the_skin_says_so() {
    let source = "skinparam defaultTextAlignment left\nrectangle \"Title\\n* a long item of the list\" as r\n";
    let svg = crate::render(source).unwrap();
    let xs: Vec<&str> = svg
        .split("<tspan x=\"")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap())
        .collect();
    assert_eq!(xs.len(), 2, "{svg}");
    assert_eq!(xs[0], xs[1], "both lines start at one edge: {svg}");
}

#[test]
fn a_class_stays_inside_its_package() {
    let scene = scene_of("@startuml\npackage shop {\n  class Book\n}\n@enduml\n");
    let shop = &scene.nodes[0];
    assert!(shop.item.composite);
    let book = &shop.children.nodes[0];
    assert!(book.rect.x + 0.1 >= shop.rect.x);
    assert!(book.rect.y + 0.1 >= shop.rect.y);
    assert!(book.rect.x + book.rect.w <= shop.rect.x + shop.rect.w + 0.5);
    assert!(book.rect.y + book.rect.h <= shop.rect.y + shop.rect.h + 0.5);
}

#[test]
fn a_multiplicity_keeps_off_a_package_border() {
    // Shelf below the package: beside the line where it leaves the
    // package, `many` sat on the package's border.
    let scene = scene_of(
        "@startuml\npackage catalog {\n  class Book\n}\nclass Shelf\nShelf o-- \"many\" Book\nBook --> Shelf\n@enduml\n",
    );
    let around = containers(&scene);
    assert_eq!(around.len(), 1);
    let edge = scene
        .edges
        .iter()
        .find(|edge| !edge.look.to_card.is_empty())
        .unwrap();
    let on = |cards: Vec<Rect>| cards.iter().any(|&card| on_border(around[0], card));
    assert!(on(card_rects(edge, &[]).collect()), "no longer a case");
    let cards: Vec<Rect> = card_rects(edge, &around).collect();
    assert_eq!(cards.len(), 1);
    assert!(!on(cards));
}

/// An interface's name is italic, as an abstract class's, a
/// protocol's not; an object's name is not underlined: as PlantUML
/// writes them.
#[test]
fn an_interface_s_name_is_italic() {
    let svg = crate::render(
        "@startuml\ninterface Shape\nprotocol Talk\nabstract class Base\nclass Plain\nobject thing\n@enduml\n",
    )
    .unwrap();
    for (name, italic) in [
        ("Shape", true),
        ("Talk", false),
        ("Base", true),
        ("Plain", false),
        ("thing", false),
    ] {
        let end = svg
            .find(&format!(">{name}</tspan>"))
            .unwrap_or_else(|| panic!("{name}: {svg}"));
        let tag = &svg[svg[..end].rfind("<tspan").unwrap()..end];
        assert_eq!(tag.contains("italic"), italic, "{name}: {tag}");
    }
    assert!(!svg.contains("underline"), "{svg}");
}

/// Found in review (2026-12-01): a container with nothing in it was
/// drawn open, under a border of 1 and its name bold; PlantUML draws
/// it as a box. One that holds a note alone is open.
#[test]
fn an_empty_container_is_a_box() {
    let svg = crate::render(
        "@startuml\npackage \"Future work\" {\n}\nnode N {\n}\nrectangle R {\n}\n@enduml\n",
    )
    .unwrap();
    // The boxes, not the line under a tab.
    let shapes: String = svg
        .split('<')
        .filter(|tag| !tag.starts_with("line"))
        .collect::<Vec<_>>()
        .join("<");
    assert!(
        !shapes.contains("fill=\"none\"")
            && !shapes.contains("stroke-width=\"1\"")
            && !shapes.contains("stroke-width=\"1.5\""),
        "{svg}"
    );
    let end = svg.find(">N</tspan>").unwrap();
    assert!(!svg[svg[..end].rfind("<tspan").unwrap()..end].contains("bold"));
    let svg = crate::render("@startuml\npackage P {\n  note \"x\" as N\n}\n@enduml\n").unwrap();
    assert!(svg.contains("stroke-width=\"1.5\""), "{svg}");
}

#[test]
fn a_line_out_of_a_package_is_drawn() {
    let (_, lines) = crate::source::body(
        // Square, so its outline is a polygon to read.
        "@startuml\nskinparam roundCorner 0\npackage shop {\n  class Book\n}\nclass Shelf\nShelf --> Book\n@enduml\n",
    )
    .unwrap();
    let diagram = parse(&lines).unwrap_or_else(|err| panic!("{err:?}"));
    let svg = draw(&diagram).unwrap_or_else(|err| panic!("{err:?}"));
    assert!(svg.contains("Book"), "{svg}");
    assert!(svg.contains("Shelf"), "{svg}");
    assert!(svg.contains("shop"), "{svg}");
    // The line, straight or turning in curves.
    assert!(svg.contains("<polyline") || svg.contains(" C"), "{svg}");
    let (x, w) = tspan(&svg, "shop");
    let outline = polygons(&svg)
        .into_iter()
        .find(|pts| tab_holds(pts, x, w))
        .expect("one outline around the name");
    let top = outline.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
    let tab_right = outline
        .iter()
        .filter(|p| (p.1 - top).abs() < 0.6)
        .map(|p| p.0)
        .fold(f32::NEG_INFINITY, f32::max);
    let tab_left = outline
        .iter()
        .filter(|p| (p.1 - top).abs() < 0.6)
        .map(|p| p.0)
        .fold(f32::INFINITY, f32::min);
    let full = outline
        .iter()
        .map(|p| p.0)
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), x| {
            (lo.min(x), hi.max(x))
        });
    assert!(
        tab_right - tab_left + 0.6 < full.1 - full.0,
        "the tab is the name, not the whole package"
    );
    // The tab's right side slants out onto the body, its foot on the
    // body's top.
    let step = outline
        .iter()
        .filter(|p| p.0 > tab_right + 0.6 && p.0 <= tab_right + SLANT + 0.6 && p.1 > top + 0.6)
        .map(|p| p.1)
        .fold(f32::INFINITY, f32::min);
    let body = outline
        .iter()
        .filter(|p| p.0 > tab_right + SLANT + 0.6)
        .map(|p| p.1)
        .fold(f32::INFINITY, f32::min);
    assert!(
        (step - body).abs() < 0.6,
        "the tab sits on the body: {step} vs {body}"
    );
}

/// The smart home of the gallery: lines from the rooms come into the
/// hub from above, as the flow runs, past its name, and end on top of
/// the box they go to.
#[test]
fn lines_into_a_container_come_in_from_above_past_its_name() {
    let source = include_str!("../../../../../examples/gallery/smart-home.puml");
    let (_, lines) = crate::source::body(source).unwrap();
    let diagram = parse(&lines).unwrap();
    let scene = scene_of(source);
    let at = diagram.root.nodes.iter().position(|node| node.key == "Hub");
    let hub = &scene.nodes[at.expect("the hub")];
    assert!(hub.opened, "laid out with the rooms");
    let rules = hub.children.nodes[0].rect;
    let name = name_band(hub);
    let ends: Vec<&PlacedEdge> = scene
        .edges
        .iter()
        .filter(|edge| {
            edge.points
                .last()
                .is_some_and(|end| (end.1 - rules.y).abs() < 0.1)
        })
        .collect();
    assert_eq!(ends.len(), 4, "temperature, opened, rang, phone app");
    for edge in &scene.edges {
        for pair in edge.points.windows(2) {
            assert!(
                !graph::route::cuts(name, pair[0], pair[1]),
                "{:?} cuts the name {name:?}",
                edge.points
            );
        }
    }
    let mut xs: Vec<f32> = ends
        .iter()
        .map(|edge| edge.points.last().unwrap().0)
        .collect();
    xs.sort_by(f32::total_cmp);
    // A line with a label keeps its own arrival.
    assert!(xs.windows(2).all(|pair| pair[1] - pair[0] > 4.0), "{xs:?}");
}

/// Two multiplicities into one box stay on their own arrivals. On one
/// trunk the marks would cover each other: the placer knows only its
/// own line.
#[test]
fn multiplicities_into_one_box_stay_apart() {
    let scene =
        scene_of("@startuml\nclass A\nclass B\nclass C\nA --> \"1\" C\nB --> \"*\" C\n@enduml\n");
    let ends: Vec<f32> = scene
        .edges
        .iter()
        .map(|edge| edge.points.last().unwrap().0)
        .collect();
    assert!(
        (ends[0] - ends[1]).abs() > 4.0,
        "each multiplicity keeps its arrival: {ends:?}"
    );
    let marks: Vec<Rect> = scene
        .edges
        .iter()
        .flat_map(|edge| card_rects(edge, &[]))
        .collect();
    assert_eq!(marks.len(), 2, "{marks:?}");
    let (a, b) = (marks[0], marks[1]);
    let overlaps = a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
    assert!(!overlaps, "{marks:?}");
}

/// An arrow, a triangle and a dependency into one box each keep their
/// arrival: on one trunk the heads would cover each other. Lines that
/// arrive alike still share one.
#[test]
fn lines_that_arrive_differently_stay_apart() {
    let ends = |source: &str| -> Vec<f32> {
        scene_of(source)
            .edges
            .iter()
            .map(|edge| edge.points.last().unwrap().0)
            .collect()
    };
    let mixed = ends(
        "@startuml\nclass A\nclass B\nclass D\nclass C\nA --> C\nB --|> C\nD ..> C\n@enduml\n",
    );
    let mut sorted = mixed.clone();
    sorted.sort_by(f32::total_cmp);
    assert!(
        sorted.windows(2).all(|pair| pair[1] - pair[0] > 4.0),
        "each head keeps its arrival: {mixed:?}"
    );
    let alike =
        ends("@startuml\nclass A\nclass B\nclass D\nclass C\nA --> C\nB --> C\nD --> C\n@enduml\n");
    assert!(
        alike.windows(2).all(|pair| (pair[1] - pair[0]).abs() < 0.5),
        "alike, they share a trunk: {alike:?}"
    );
}

/// Subclasses written parent first (`Shape <|-- Circle`) arrive at the
/// parent as those written the other way round do: under a narrow box
/// their five triangles lay on one another, and now share one trunk,
/// across the flow too. A line with no head where it starts stays on
/// its own.
#[test]
fn subclasses_written_parent_first_share_one_triangle() {
    let starts = |source: &str| -> Vec<(f32, f32)> {
        scene_of(source)
            .edges
            .iter()
            .map(|edge| edge.points[0])
            .collect()
    };
    let kinds = ["Circle", "Square", "Triangle", "Hexagon", "Line"];
    let body: String = kinds.iter().map(|k| format!("Shape <|-- {k}\n")).collect();
    for flow in ["", "left to right direction\n"] {
        let at = starts(&format!("@startuml\n{flow}class Shape\n{body}@enduml\n"));
        assert!(
            at.windows(2)
                .all(|pair| (pair[1].0 - pair[0].0).abs() + (pair[1].1 - pair[0].1).abs() < 0.5),
            "{flow}one trunk: {at:?}"
        );
    }
    let plain: String = kinds.iter().map(|k| format!("Shape -- {k}\n")).collect();
    let at = starts(&format!("@startuml\nclass Shape\n{plain}@enduml\n"));
    let mut across: Vec<f32> = at.iter().map(|point| point.0).collect();
    across.sort_by(f32::total_cmp);
    across.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    assert_eq!(across.len(), kinds.len(), "each plain line its own: {at:?}");
}

/// As Graphviz ranks clusters: a package moves down only as far as its
/// lines ask, so two can share ranks side by side.
#[test]
fn packages_share_the_ranks_of_the_page() {
    let scene = scene_of(
        "@startuml\npackage Members {\n  class Member\n  class Level\n  Member --> Level\n}\npackage Lending {\n  class Loan\n}\nMember --> Loan\n@enduml\n",
    );
    let (members, lending) = (&scene.nodes[0], &scene.nodes[1]);
    let (level, loan) = (
        members.children.nodes[1].rect,
        lending.children.nodes[0].rect,
    );
    assert!((level.y - loan.y).abs() < 0.5, "{level:?} {loan:?}");
    let (a, b) = (members.rect, lending.rect);
    assert!(
        a.x + a.w <= b.x + 0.5 || b.x + b.w <= a.x + 0.5,
        "{a:?} {b:?}"
    );
}

#[test]
fn an_interface_keeps_the_word_from_its_line() {
    let svg = draw(
        &parse(
            &crate::source::body("@startuml\ninterface Sellable\n@enduml\n")
                .unwrap()
                .1,
        )
        .unwrap(),
    )
    .unwrap();
    assert!(svg.contains("interface"), "{svg}");
    assert!(svg.contains("Sellable"), "{svg}");
}

fn tspan(svg: &str, word: &str) -> (f32, f32) {
    let at = svg.find(&format!(">{word}</tspan>")).expect(word);
    let start = svg[..at].rfind("<tspan ").expect("tspan");
    let tag = &svg[start..at];
    (attr(tag, "x"), attr(tag, "textLength"))
}

/// The top edge of `pts` covers the run from `x` over `w`.
fn tab_holds(pts: &[(f32, f32)], x: f32, w: f32) -> bool {
    let top = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
    let mut left = f32::INFINITY;
    let mut right = f32::NEG_INFINITY;
    for p in pts.iter().filter(|p| (p.1 - top).abs() < 0.6) {
        left = left.min(p.0);
        right = right.max(p.0);
    }
    left <= x + 0.6 && right + 0.6 >= x + w
}

fn polygons(svg: &str) -> Vec<Vec<(f32, f32)>> {
    svg.match_indices("<polygon ")
        .map(|(at, _)| {
            let tag = &svg[at..svg[at..].find('>').map(|end| at + end).unwrap()];
            let key = "points=\"";
            let start = tag.find(key).expect("points") + key.len();
            tag[start..]
                .split('"')
                .next()
                .unwrap()
                .split_whitespace()
                .map(|pair| {
                    let (x, y) = pair.split_once(',').unwrap();
                    (x.parse().unwrap(), y.parse().unwrap())
                })
                .collect()
        })
        .collect()
}

fn attr(tag: &str, name: &str) -> f32 {
    let key = format!("{name}=\"");
    let at = tag.find(&key).unwrap_or_else(|| panic!("{name} in {tag}"));
    tag[at + key.len()..]
        .split('"')
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

/// A line's path carries its id, in the lines' group; its heads and
/// its words carry its class (docs/adr/0037).
#[test]
fn a_line_carries_its_id() {
    let svg =
        crate::render("@startuml\nclass A\nclass B\nA --> B : uses\nA -- B\n@enduml\n").unwrap();
    let lines_at = svg.find(r#"<g id="lines">"#).unwrap();
    let lines = &svg[lines_at..lines_at + crate::svg::group_length(&svg[lines_at..]).unwrap()];
    for name in ["link-A-B-uses", "link-A-B"] {
        let own = format!(r#"<g class="{name}" id="{name}""#);
        let at = lines
            .find(&own)
            .unwrap_or_else(|| panic!("{name}: {lines}"));
        let close = lines[at..].find('>').unwrap() + at + 1;
        let drawn = &lines[close..];
        assert!(
            drawn.starts_with("<path") || drawn.starts_with("<polyline"),
            "{name}: {lines}"
        );
        assert_eq!(svg.matches(&format!(r#"id="{name}""#)).count(), 1, "{name}");
    }
    // Its path, its head and its words all carry the class.
    assert!(
        svg.matches(r#"<g class="link-A-B-uses""#).count() >= 3,
        "{svg}"
    );
}

#[test]
fn use_case_component_and_ie_constructs_draw_cleanly() {
    // `:Actor:` on first line, `actorStyle awesome`/`hollow`, `usecaseActorBorderColor`,
    // declared rectangle referenced as `(checkout)`, and `newpage`.
    let uc = crate::render(
        "@startuml\n:First Actor:\nskinparam actorStyle awesome\nskinparam usecaseActorBorderColor #CC0000\nrectangle checkout\n:First Actor: --> (checkout)\nnewpage\nskinparam actorStyle hollow\n:Second Actor: --> (Use case 2)\n@enduml\n",
    )
    .unwrap();
    assert!(
        uc.contains("First Actor") && uc.contains("Second Actor"),
        "{uc}"
    );
    assert!(uc.to_ascii_lowercase().contains("#cc0000"), "{uc}");

    // Sprite stereotype `<<$s>>`, `roundCorner` per stereotype, multi-color line,
    // middle circle/socket `-0-` and `-(0)-`, unquoted cardinalities, and IE heads.
    let comp = crate::render(
        "@startuml\nsprite $dot [4x4/16] {\nFFFF\nFFFF\nFFFF\nFFFF\n}\nskinparam rectangle {\n  roundCorner<<rounded>> 20\n}\nrectangle \"Box A\" as A <<$dot>> <<rounded>>\nrectangle \"Box B\" as B\nA 1 -[#blue;#yellow;#green]-> 0..* B\n[C] -0- [D]\n[E] -(0)- [F]\nentity T1\nentity T2\nT1 }|..|| T2\nT1 }o--o| T2\n@enduml\n",
    )
    .unwrap();
    assert!(
        !comp.contains("«$"),
        "sprite stereotype has no guillemets: {comp}"
    );
    assert!(
        comp.contains("rx=\"10\""),
        "per-stereotype roundCorner applied: {comp}"
    );
    assert!(
        comp.to_ascii_lowercase().contains("#0000ff")
            && comp.to_ascii_lowercase().contains("#ffff00")
            && comp.to_ascii_lowercase().contains("#008000"),
        "all three colors painted: {comp}"
    );
}

#[test]
fn req_055_cross_container_level_and_inward_lines_draw_in_rank_and_inside() {
    // Part 1: `-right->` across packages places P left of Q and A level with B,
    // with the label centered in the gap between the two frames.
    let (_, map) = crate::render_mapped(
        "@startuml\npackage P {\n  [X] --> [A]\n}\npackage Q {\n  [B] --> [Y]\n}\n[A] -right-> [B] : calls\n@enduml\n",
        None,
    )
    .unwrap();
    let rect_of = |name: &str| {
        map.places
            .iter()
            .find(|p| p.name == name)
            .unwrap_or_else(|| panic!("missing {name}: {:?}", map.places))
            .rect
    };
    let (a, b, p, q) = (rect_of("A"), rect_of("B"), rect_of("P"), rect_of("Q"));
    assert!(
        (a.cy() - b.cy()).abs() < 1.0,
        "A and B share a rank: {a:?} vs {b:?}"
    );
    assert!(p.right() < q.x, "P stands left of Q: {p:?} vs {q:?}");

    // Association class outside the package of its pair stands beside its point.
    let (_, assoc_map) = crate::render_mapped(
        "@startuml\npackage School {\n  class Student\n  class Course\n  Student -- Course\n}\nclass Enrollment\n(Student, Course) .. Enrollment\n@enduml\n",
        None,
    )
    .unwrap();
    let school = assoc_map
        .places
        .iter()
        .find(|p| p.name == "School")
        .unwrap()
        .rect;
    let student = assoc_map
        .places
        .iter()
        .find(|p| p.name == "Student")
        .unwrap()
        .rect;
    let course = assoc_map
        .places
        .iter()
        .find(|p| p.name == "Course")
        .unwrap()
        .rect;
    let enroll = assoc_map
        .places
        .iter()
        .find(|p| p.name == "Enrollment")
        .unwrap()
        .rect;
    assert!(
        enroll.x > school.right(),
        "Enrollment outside School: {enroll:?} vs {school:?}"
    );
    assert!(
        enroll.cy() > student.bottom() && enroll.cy() < course.y,
        "Enrollment beside midpoint of Student--Course: {enroll:?} ({student:?}, {course:?})"
    );

    // Part 2: inward lines between a container and a member (`foo1.foo2 +-- foo1.foo2.foo3`,
    // `Server --> [App]`, `rectangle checkout { (checkout) .> (payment) }`).
    for src in [
        "@startuml\nfoo1.foo2 +-- foo1.foo2.foo3\n@enduml\n",
        "@startuml\nnode Server {\n  [App]\n}\nServer --> [App] : runs\n@enduml\n",
        "@startuml\nrectangle checkout {\n  (checkout) .> (payment) : includes\n}\n@enduml\n",
    ] {
        let (svg, m) = crate::render_mapped(src, None).unwrap();
        assert!(!m.wires.is_empty(), "inward wire routed for {src}: {svg}");
    }
}

/// REQ-190: interface circle labels reserve horizontal room even when joined
/// by same-rank level lines (`Server - "API"`), so neighboring labels do not
/// overlap each other or the component box.
#[test]
fn interface_circle_labels_do_not_overlap() {
    let scene = scene_of(
        "@startuml\ncomponent Server\ninterface \"Customer Lookup API\" as I1\ninterface \"Order Submission API\" as I2\ninterface \"Inventory Query API\" as I3\nServer - I1\nServer - I2\nServer - I3\n@enduml\n",
    );
    let server = scene
        .nodes
        .iter()
        .find(|n| n.item.name == "Server")
        .expect("Server component");
    let mut labels: Vec<Rect> = scene
        .nodes
        .iter()
        .filter(|n| n.item.shape == Shape::Lollipop)
        .map(lollipop_name)
        .collect();
    assert_eq!(labels.len(), 3);
    labels.sort_by(|a, b| a.x.total_cmp(&b.x));
    assert!(
        labels[0].x >= server.rect.right(),
        "first label clears Server: {:?} vs {:?}",
        labels[0],
        server.rect
    );
    for pair in labels.windows(2) {
        assert!(
            pair[0].right() < pair[1].x,
            "interface labels overlap: {:?} vs {:?}",
            pair[0],
            pair[1]
        );
    }
}

/// REQ-212 & REQ-213: `skinparam linetype curved` and `spline` match the
/// default curved output without declining to Java; `linetype polyline` draws
/// straight diagonal segments without curves or right-angle bends and differs
/// from both `ortho` and the default; `ortho` stays strictly orthogonal.
#[test]
fn linetype_curved_spline_polyline_and_ortho() {
    let body = "[Root] --> [Left]\n[Root] --> [Right]\n[Left] --> [Join]\n[Right] --> [Join]\n";
    let plain = crate::render(&format!("@startuml\n{body}@enduml\n")).unwrap();
    let curved = crate::render(&format!(
        "@startuml\nskinparam linetype curved\n{body}@enduml\n"
    ))
    .unwrap();
    let spline = crate::render(&format!(
        "@startuml\nskinparam linetype spline\n{body}@enduml\n"
    ))
    .unwrap();
    let plain_stripped = crate::remap_source_lines(&plain, |_| None);
    assert_eq!(
        crate::remap_source_lines(&curved, |_| None),
        plain_stripped,
        "linetype curved must match default"
    );
    assert_eq!(
        crate::remap_source_lines(&spline, |_| None),
        plain_stripped,
        "linetype spline must match default"
    );

    let ortho = crate::render(&format!(
        "@startuml\nskinparam linetype ortho\n{body}@enduml\n"
    ))
    .unwrap();
    let poly = crate::render(&format!(
        "@startuml\nskinparam linetype polyline\n{body}@enduml\n"
    ))
    .unwrap();
    assert_ne!(poly, ortho, "polyline must differ from ortho");
    assert_ne!(poly, plain, "polyline must differ from default curved");

    // No Bezier curves in `polyline` or `ortho`.
    let has_bezier = |svg: &str| {
        svg.split(r#"<path d=""#)
            .skip(1)
            .any(|rest| rest.split('"').next().is_some_and(|d| d.contains(" C")))
    };
    assert!(
        !has_bezier(&poly),
        "polyline must have no Bezier curves: {poly}"
    );
    assert!(
        !has_bezier(&ortho),
        "ortho must have no Bezier curves: {ortho}"
    );

    // Extract `<polyline points="..."/>` segments from `<g id="lines">`.
    let line_polylines = |svg: &str| -> Vec<Vec<(f32, f32)>> {
        let lines_group = svg
            .split(r#"<g id="lines">"#)
            .nth(1)
            .unwrap()
            .split("</g></svg>")
            .next()
            .unwrap();
        let mut out = Vec::new();
        let mut rest = lines_group;
        while let Some(pos) = rest.find(r#"<polyline points=""#) {
            rest = &rest[pos + 18..];
            let end = rest.find('"').unwrap();
            let pts: Vec<(f32, f32)> = rest[..end]
                .split_whitespace()
                .map(|p| {
                    let (x, y) = p.split_once(',').unwrap();
                    (x.parse().unwrap(), y.parse().unwrap())
                })
                .collect();
            out.push(pts);
        }
        out
    };
    let ortho_lines = line_polylines(&ortho);
    let poly_lines = line_polylines(&poly);
    assert!(!ortho_lines.is_empty() && !poly_lines.is_empty());

    // Every segment in `ortho` is strictly horizontal or vertical.
    for pts in &ortho_lines {
        for w in pts.windows(2) {
            let (dx, dy) = ((w[1].0 - w[0].0).abs(), (w[1].1 - w[0].1).abs());
            assert!(
                dx < 0.05 || dy < 0.05,
                "ortho segment must be axis-aligned: {w:?}"
            );
        }
    }
    // `polyline` uses diagonal straight segments and has no 90° bends.
    let mut has_diagonal = false;
    for pts in &poly_lines {
        for w in pts.windows(2) {
            let (dx, dy) = ((w[1].0 - w[0].0).abs(), (w[1].1 - w[0].1).abs());
            if dx > 2.0 && dy > 2.0 {
                has_diagonal = true;
            }
        }
        for w in pts.windows(3) {
            let (v1x, v1y) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
            let (v2x, v2y) = (w[2].0 - w[1].0, w[2].1 - w[1].1);
            let l1 = (v1x * v1x + v1y * v1y).sqrt();
            let l2 = (v2x * v2x + v2y * v2y).sqrt();
            if l1 > 1.0 && l2 > 1.0 {
                let cos = (v1x * v2x + v1y * v2y) / (l1 * l2);
                assert!(
                    cos.abs() >= 0.15,
                    "polyline must have no right-angle bend (cos={cos}): {pts:?}"
                );
            }
        }
    }
    assert!(
        has_diagonal,
        "polyline must draw diagonal straight edges: {poly_lines:?}"
    );
}

/// REQ-214: conflicting directional hints `A -right-> B`, `B -right-> C` plus
/// `A --> C` (including `[hidden]` variants) put `A` at the top and `B`, `C`
/// side by side below `A`, matching Java PlantUML, while non-conflicting
/// `A -right-> B`, `B -right-> C` keeps all three in one row.
#[test]
fn conflicting_right_and_down_hints_put_source_above_pair() {
    for src in [
        "@startuml\n[A] -right-> [B]\n[B] -right-> [C]\n[A] --> [C]\n@enduml\n",
        "@startuml\n[A] -right-> [B]\n[B] -right-> [C]\n[A] -[hidden]-> [C]\n@enduml\n",
        "@startuml\n[A] -[hidden]right-> [B]\n[B] -[hidden]right-> [C]\n[A] --> [C]\n@enduml\n",
    ] {
        let scene = scene_of(src);
        let find = |name: &str| {
            scene
                .nodes
                .iter()
                .find(|n| n.item.name == name)
                .unwrap_or_else(|| panic!("missing {name} in {src}"))
                .rect
        };
        let (a, b, c) = (find("A"), find("B"), find("C"));
        assert!(
            a.bottom() < b.y && a.bottom() < c.y,
            "A must stand above B and C for:\n{src}\na={a:?} b={b:?} c={c:?}"
        );
        assert!(
            (b.y - c.y).abs() < 1.0 && b.right() < c.x,
            "B and C must stand side by side (B left of C) for:\n{src}\nb={b:?} c={c:?}"
        );
    }

    // Without conflicting `A --> C`, all three stay in one horizontal row.
    let row_scene = scene_of("@startuml\n[A] -right-> [B]\n[B] -right-> [C]\n@enduml\n");
    let find_row = |name: &str| {
        row_scene
            .nodes
            .iter()
            .find(|n| n.item.name == name)
            .unwrap()
            .rect
    };
    let (a, b, c) = (find_row("A"), find_row("B"), find_row("C"));
    assert!(
        (a.y - b.y).abs() < 1.0 && (b.y - c.y).abs() < 1.0 && a.right() < b.x && b.right() < c.x,
        "non-conflicting row must stay unchanged: a={a:?} b={b:?} c={c:?}"
    );
}

/// REQ-215: a cycle of `A -right-> B`, `B -down-> C`, `C -left-> A` keeps `A`
/// and `B` side by side on the top row and places `C` below `B`, matching
/// Java PlantUML (no regression from REQ-214).
#[test]
fn right_down_left_cycle_places_third_box_below_top_row() {
    for src in [
        "@startuml\n[A] -right-> [B]\n[B] -down-> [C]\n[C] -left-> [A]\n@enduml\n",
        "@startuml\n[A] -right-> [B]\n[C] -left-> [A]\n[B] -down-> [C]\n@enduml\n",
        "@startuml\nclass A\nclass B\nclass C\nA -right-> B\nB -down-> C\nC -left-> A\n@enduml\n",
    ] {
        let scene = scene_of(src);
        let find = |name: &str| {
            scene
                .nodes
                .iter()
                .find(|n| n.item.name == name)
                .unwrap_or_else(|| panic!("missing {name} in {src}"))
                .rect
        };
        let (a, b, c) = (find("A"), find("B"), find("C"));
        assert!(
            (a.y - b.y).abs() < 1.0 && a.right() < b.x,
            "A and B must stand side by side on the top row for:\n{src}\na={a:?} b={b:?} c={c:?}"
        );
        assert!(
            c.y > a.bottom() && c.y > b.bottom(),
            "C must stand below A and B (not top-right) for:\n{src}\na={a:?} b={b:?} c={c:?}"
        );
    }

    // State machine variant of the same cycle (`meta-down` style).
    let (_, state_map) = crate::render_mapped(
        "@startuml\nstate A\nstate B\nstate C\nA -right-> B\nB -down-> C\nC -left-> A\n@enduml\n",
        None,
    )
    .unwrap();
    let place = |name: &str| {
        state_map
            .places
            .iter()
            .find(|p| p.name == name)
            .unwrap()
            .rect
    };
    let (sa, sb, sc) = (place("A"), place("B"), place("C"));
    assert!(
        (sa.y - sb.y).abs() < 1.0 && sa.right() < sb.x && sc.y > sb.bottom(),
        "state cycle must keep A and B on top row with C below: a={sa:?} b={sb:?} c={sc:?}"
    );
}

/// Long cross-package edges must neither stretch an upper package with empty
/// horizontal space nor cut across unrelated sibling packages standing between
/// their endpoints.
#[test]
fn large_packages_stay_compact_and_edges_avoid_foreign_packages() {
    let source = r#"@startuml
package Upper {
  [U1]
  [U2]
  [U3]
  [U4]
  U1 --> U3
  U2 --> U4
}
package LeftPkg {
  [L1]
  [L2]
  [L3]
  [L4]
  L1 --> L2
  L2 --> L3
  L3 --> L4
}
package MidPkg {
  [M1]
  [M2]
  [M3]
  M1 --> M2
  M2 --> M3
}
package RightPkg {
  [R1]
  [R2]
  [R3]
  [R4]
  R1 --> R2
  R2 --> R3
  R3 --> R4
}
package BottomLeft {
  [BL1]
  [BL2]
  [BL3]
}
package BottomRight {
  [BR1]
  [BR2]
  [BR3]
}
U3 --> L1
U3 --> M1
U4 --> R1
U4 --> BR3 : long_optical
L4 --> BL1
L2 --> R2 : cross_left_to_right
M3 --> BL2
R4 --> BR1
BL1 --> R3 : back_across_mid
@enduml
"#;
    let scene = ported_scene(source);
    // 1. Upper package must not be bloated by the long edge U4 --> BR3.
    let upper = scene
        .nodes
        .iter()
        .find(|n| n.item.name == "Upper")
        .expect("Upper package");
    let upper_children: Vec<Rect> = upper
        .children
        .nodes
        .iter()
        .filter(|n| matches!(n.item.name.as_str(), "U1" | "U2" | "U3" | "U4"))
        .map(|n| n.rect)
        .collect();
    assert_eq!(upper_children.len(), 4);
    let min_x = upper_children
        .iter()
        .map(|r| r.x)
        .fold(f32::INFINITY, f32::min);
    let max_x = upper_children
        .iter()
        .map(|r| r.right())
        .fold(f32::NEG_INFINITY, f32::max);
    let real_span = max_x - min_x;
    assert!(
        upper.rect.w <= real_span + 180.0,
        "Upper package bloated: width={} real_span={real_span}",
        upper.rect.w
    );

    // 2. No edge segment may cut through an unrelated sibling package.
    let pkg_names = [
        "Upper",
        "LeftPkg",
        "MidPkg",
        "RightPkg",
        "BottomLeft",
        "BottomRight",
    ];
    let pkgs: Vec<(&str, Rect)> = pkg_names
        .iter()
        .map(|&name| {
            let rect = scene
                .nodes
                .iter()
                .find(|n| n.item.name == name)
                .unwrap_or_else(|| panic!("missing package {name}"))
                .rect;
            (name, rect)
        })
        .collect();
    let contains = |r: Rect, p: (f32, f32)| {
        p.0 >= r.x - 10.0
            && p.0 <= r.right() + 10.0
            && p.1 >= r.y - 10.0
            && p.1 <= r.bottom() + 10.0
    };
    let seg_cuts = |r: Rect, a: (f32, f32), b: (f32, f32)| {
        let inset = Rect {
            x: r.x + 3.0,
            y: r.y + 3.0,
            w: (r.w - 6.0).max(0.0),
            h: (r.h - 6.0).max(0.0),
        };
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let (mut t0, mut t1) = (0.0f32, 1.0f32);
        for (p, q) in [
            (-dx, a.0 - inset.x),
            (dx, inset.right() - a.0),
            (-dy, a.1 - inset.y),
            (dy, inset.bottom() - a.1),
        ] {
            if p.abs() < 1e-6 {
                if q < 0.0 {
                    return false;
                }
            } else {
                let t = q / p;
                if p < 0.0 {
                    t0 = t0.max(t);
                } else {
                    t1 = t1.min(t);
                }
            }
        }
        t0 < t1 - 1e-4
    };
    let leaf_rects: Vec<(String, Rect)> = scene
        .nodes
        .iter()
        .flat_map(|node| {
            let mut out = Vec::new();
            fn collect_leaves(n: &graph::open::Placed<Item, Look>, out: &mut Vec<(String, Rect)>) {
                if n.children.nodes.is_empty() {
                    out.push((n.item.name.clone(), n.rect));
                } else {
                    for child in &n.children.nodes {
                        collect_leaves(child, out);
                    }
                }
            }
            collect_leaves(node, &mut out);
            out
        })
        .collect();
    for edge in &scene.edges {
        if edge.points.len() < 2 {
            continue;
        }
        let start = edge.points[0];
        let end = *edge.points.last().unwrap();
        for &(name, rect) in &pkgs {
            if contains(rect, start) || contains(rect, end) {
                continue;
            }
            for seg in edge.points.windows(2) {
                assert!(
                    !seg_cuts(rect, seg[0], seg[1]),
                    "edge {:?} cuts foreign package {name} ({rect:?}) on segment {:?}",
                    edge.points,
                    seg
                );
            }
        }
        for (name, rect) in &leaf_rects {
            for seg in edge.points.windows(2) {
                assert!(
                    !seg_cuts(*rect, seg[0], seg[1]),
                    "edge {:?} cuts leaf box {name} ({rect:?}) on segment {:?}",
                    edge.points,
                    seg
                );
            }
        }
    }
}

/// REQ-247 (PlantUML #3180): nested `<<part>>` rectangles with undirected
/// `port` declarations and `skinparam wrapWidth` draw natively; wires meet
/// each port square at its geometric center regardless of port-name length,
/// and horizontal sibling port connections attach on facing left/right borders.
#[test]
fn req_247_nested_part_ports_with_wrap_width_and_long_port_names() {
    let make = |port_label: &str| {
        format!(
            "\
@startuml
skinparam wrapWidth 300
hide stereotype

rectangle \"<size:10>//«part»//</size>\\n**CC**\" as n0 <<part>> <<usage>> {{
  rectangle \"<size:10>//«part»//</size>\\n**S**\" as n1 <<part>> <<usage>> {{
    port \"{port_label}\" as n1.1
  }}
  rectangle \"<size:10>//«part»//</size>\\n**B**\" as n2 <<part>> <<usage>> {{
    port \"^P2\" as n2.1
  }}
}}

n1.1 -[thickness=3]- n2.1
@enduml
"
        )
    };
    let find_port = |scene: &Scene, key: &str| -> Rect {
        fn walk(nodes: &[Placed], key: &str) -> Option<Rect> {
            nodes.iter().find_map(|n| {
                if n.item.name == key {
                    Some(n.rect)
                } else {
                    walk(&n.children.nodes, key)
                }
            })
        }
        walk(&scene.nodes, key).unwrap_or_else(|| panic!("missing port {key}"))
    };
    let wire_ends = |scene: &Scene| -> ((f32, f32), (f32, f32)) {
        fn walk(scene: &Scene) -> Option<((f32, f32), (f32, f32))> {
            if let Some(edge) = scene.edges.iter().find(|e| e.points.len() >= 2) {
                return Some((edge.points[0], *edge.points.last().unwrap()));
            }
            scene.nodes.iter().find_map(|n| walk(&n.children))
        }
        walk(scene).expect("wire between ports")
    };

    for label in ["P2", "Looong_name_for_P2"] {
        let source = make(label);
        let svg = crate::render(&source).unwrap();
        assert!(svg.contains(label), "missing port label {label}: {svg}");
        assert!(svg.contains("stroke-width=\"3\""), "{svg}");
        let scene = ported_scene(&source);
        let p1 = find_port(&scene, "n1.1");
        let p2 = find_port(&scene, "n2.1");
        let (a, b) = wire_ends(&scene);
        // Both endpoints meet their port square's horizontal center, regardless
        // of how long the port name is.
        let p1_cx = p1.x + p1.w * 0.5;
        let p2_cx = p2.x + p2.w * 0.5;
        assert!(
            (a.0 - p1_cx).abs() < 0.6 && (b.0 - p2_cx).abs() < 0.6,
            "label={label}: wire {a:?}->{b:?} must hit centers ({p1_cx}, {p2_cx})"
        );
        // And the wire meets the bottom border of p1 and top border of p2.
        assert!(
            (a.1 - (p1.y + p1.h)).abs() < 0.6 && (b.1 - p2.y).abs() < 0.6,
            "label={label}: wire {a:?}->{b:?} must meet bottom of {p1:?} and top of {p2:?}"
        );
        // The enclosing `n0` frame expands so even the long port label stays inside it.
        let n0 = scene.nodes.iter().find(|n| n.item.name == "n0").unwrap();
        let p1_node = n0
            .children
            .nodes
            .iter()
            .flat_map(|c| c.children.nodes.iter())
            .find(|n| n.item.name == "n1.1")
            .unwrap();
        let label_rect = super::ports::port_name(p1_node);
        assert!(
            label_rect.x > n0.rect.x && label_rect.x + label_rect.w < n0.rect.x + n0.rect.w,
            "label={label}: port label {label_rect:?} must stay inside enclosing frame {:?}",
            n0.rect
        );
    }

    // Horizontal sibling port link (`n1.1 - n2.1` within a rank) connects on
    // facing right/left borders without declining.
    let horizontal = "\
@startuml
skinparam wrapWidth 120
rectangle \"Long container name that should wrap nicely across lines\" as n0 {
  rectangle \"S\" as n1 {
    port \"Looong_name_for_P2\" as n1.1
  }
  rectangle \"B\" as n2 {
    port \"^P2\" as n2.1
  }
}
n1.1 - n2.1
@enduml
";
    let svg = crate::render(horizontal).unwrap();
    assert!(
        svg.contains("Looong_name_for_P2") && svg.contains("^P2"),
        "{svg}"
    );
    // Verify `wrapWidth 120` actually wrapped the long container label onto >1 line.
    assert!(
        svg.matches("<tspan ").count() > 6,
        "expected wrapped container label lines: {svg}"
    );

    // Review regressions for REQ-247:
    // 1. `skinparam wrapWidth 0` disables wrapping; unnamed container keeps no phantom header.
    let unnamed = "@startuml\nskinparam wrapWidth 200\nrectangle {\n  component A\n}\n@enduml\n";
    let unnamed_scene = ported_scene(unnamed);
    assert!(
        unnamed_scene.nodes[0].item.rows.is_empty(),
        "unnamed container must not gain a phantom row under wrapWidth"
    );
    let disabled = "@startuml\nskinparam wrapWidth 0\ncomponent \"One two three four five six seven eight\"\n@enduml\n";
    assert_eq!(
        crate::render(disabled).unwrap().matches("<tspan ").count(),
        1
    );

    // 2. Attached notes, `note on link`, `<font ...>`, URLs, and single-line `Tied::span`.
    let notes_and_markup = "\
@startuml
skinparam wrapWidth 120
class A
class B
note right of A : Visit https://example.com with <font color=red size=12>important details</font> and --flag
A --> B : a long single line label that wraps onto several visual lines
note on link : another long link note that should wrap cleanly
@enduml
";
    let (svg_m, map_m) = crate::render_mapped(notes_and_markup, None).unwrap();
    assert!(svg_m.contains("https://example.com"), "{svg_m}");
    assert!(!svg_m.contains("&lt;font"), "broken font tag: {svg_m}");
    assert!(
        map_m.tied.iter().all(|t| t.span <= 1),
        "single-line wrapped labels must keep Tied::span == 1: {:?}",
        map_m.tied
    );

    // 3. Three-level nesting preserves PAD separation between parent and grandparent frames.
    let three_level = "\
@startuml
rectangle G {
  rectangle P {
    rectangle S {
      port \"Looong_name_for_P2\" as p1
    }
    rectangle B {
      port \"^P2\" as p2
    }
  }
}
p1 -- p2
@enduml
";
    let three_scene = ported_scene(three_level);
    let g = &three_scene.nodes[0];
    let p = &g.children.nodes[0];
    assert!(
        p.rect.x >= g.rect.x + 11.0,
        "grandparent G ({:?}) must keep padding outside parent P ({:?})",
        g.rect,
        p.rect
    );

    // 4. Unconnected port and `left to right direction` package port render cleanly.
    let unconnected = "@startuml\nrectangle R {\n  port p\n}\n@enduml\n";
    assert!(crate::render(unconnected).is_ok());
    let lr_pkg =
        "@startuml\nleft to right direction\npackage P {\n  port p\n}\n[Top] -down- p\n@enduml\n";
    assert!(crate::render(lr_pkg).is_ok());
}
