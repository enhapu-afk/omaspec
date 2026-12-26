use mermaid_rs_renderer::{RenderOptions, parse_mermaid_strict};

use super::super::shape::Shape;
use super::super::{Cap, Kind, Scene};

/// The SVG alone, without the map.
fn try_draw(
    graph: &mermaid_rs_renderer::Graph,
    theme: &mermaid_rs_renderer::Theme,
    source: &str,
) -> Option<String> {
    super::super::try_draw(
        graph,
        theme,
        source,
        &[],
        &[],
        super::super::Asked::straight(),
    )
    .map(|(svg, _)| svg)
}
use super::{block_has, collect, encloses, find, laid, segment_cuts};

fn draw(source: &str) -> Option<String> {
    let parsed = super::super::reading::read(source).unwrap();
    try_draw(&parsed.graph, &RenderOptions::default().theme, source)
}

/// A line carries its id on its path, its words and its head its class
/// (docs/adr/0037).
#[test]
fn a_line_carries_its_id() {
    let svg = draw("flowchart LR\n  A -->|go| B\n  B --> C\n").unwrap();
    for name in ["link-A-B-go", "link-B-C"] {
        let own = format!(r#"<g class="{name}" id="{name}""#);
        let at = svg.find(&own).unwrap_or_else(|| panic!("{name}: {svg}"));
        let close = svg[at..].find('>').unwrap() + at + 1;
        assert!(svg[close..].starts_with("<polyline"), "{name}: {svg}");
        assert_eq!(svg.matches(&format!(r#"id="{name}""#)).count(), 1, "{name}");
    }
    assert!(
        svg.matches(r#"<g class="link-A-B-go""#).count() >= 3,
        "{svg}"
    );
}

#[test]
fn the_shop_steps_down_and_loops_back_beside_it() {
    let scene = laid(include_str!("../../../../../../examples/shop.mmd"));
    let browse = find(&scene, "Browse");
    let pay = find(&scene, "Pay");
    let saved = find(&scene, "Save");
    assert_eq!(pay.item.kind, Kind::Node(Shape::Diamond));
    assert_eq!(find(&scene, "Order").item.kind, Kind::Node(Shape::Stadium));
    assert!(browse.rect.y + browse.rect.h <= pay.rect.y + 0.5);
    assert!(pay.rect.y + pay.rect.h <= saved.rect.y + 0.5);
    let back = scene
        .edges
        .iter()
        .find(|edge| {
            let r = browse.rect;
            let at_browse = |p: &(f32, f32)| {
                p.0 >= r.x - 1.0
                    && p.0 <= r.x + r.w + 1.0
                    && p.1 >= r.y - 1.0
                    && p.1 <= r.y + r.h + 1.0
            };
            edge.points
                .first()
                .is_some_and(|p| p.1 > browse.rect.y + 50.0)
                && edge.points.last().is_some_and(at_browse)
        })
        .expect("the way back to Browse");
    for rect in [pay.rect, find(&scene, "Add").rect] {
        for pair in back.points.windows(2) {
            assert!(!segment_cuts(pair[0], pair[1], rect), "{:?}", back.points);
        }
    }
}

#[test]
fn a_subgraph_runs_its_own_way_and_holds_its_nodes() {
    let scene = laid(include_str!(
        "../../../../../omaspec-core/tests/fixtures/flowchart.mmd"
    ));
    let ci = find(&scene, "Continuous");
    assert_eq!(ci.item.kind, Kind::Cluster);
    for word in ["Push", "Tests", "Package", "Fix"] {
        assert!(encloses(ci.rect, find(&scene, word).rect), "{word}");
    }
    for word in ["Release", "Announce", "Mirror"] {
        assert!(!encloses(ci.rect, find(&scene, word).rect), "{word}");
    }
    // `direction LR` inside, top to bottom outside.
    let (push, tests) = (find(&scene, "Push").rect, find(&scene, "Tests").rect);
    assert!(tests.x >= push.x + push.w - 0.5);
    let (release, announce) = (find(&scene, "Release").rect, find(&scene, "Announce").rect);
    assert!(announce.y >= release.y + release.h - 0.5);
    assert!(release.y >= ci.rect.y + ci.rect.h - 0.5);
    // `((Release))` is a circle, as in Mermaid.
    assert_eq!(find(&scene, "Release").item.kind, Kind::Node(Shape::Circle));
    assert_eq!(find(&scene, "Announce").item.kind, Kind::Node(Shape::Flag));
    assert_eq!(find(&scene, "Mirror").item.kind, Kind::Node(Shape::Hexagon));
    assert_eq!(find(&scene, "Fix").item.kind, Kind::Node(Shape::Subroutine));
}

#[test]
fn a_line_out_of_a_subgraph_is_routed_around_the_rest() {
    let scene = laid(include_str!(
        "../../../../../omaspec-core/tests/fixtures/flowchart.mmd"
    ));
    // `C --> E` leaves the subgraph; it is drawn at the top level.
    let (package, release) = (find(&scene, "Package").rect, find(&scene, "Release").rect);
    let mut boxes = Vec::new();
    collect(&scene, &mut boxes);
    let line = scene
        .edges
        .iter()
        .find(|edge| {
            // On the circle, whichever side it comes in from.
            let end = edge.points.last().copied().unwrap_or_default();
            let (cx, cy) = (release.x + release.w / 2.0, release.y + release.h / 2.0);
            ((end.0 - cx).hypot(end.1 - cy) - release.w / 2.0).abs() < 1.0
        })
        .expect("the line into Release");
    let start = line.points[0];
    assert!(
        start.0 >= package.x - 0.5 && start.0 <= package.x + package.w + 0.5,
        "{:?} from {package:?}",
        line.points
    );
    let ci = find(&scene, "Continuous").rect;
    for rect in boxes {
        if [package, release, ci].contains(&rect) {
            continue;
        }
        for pair in line.points.windows(2) {
            assert!(
                !segment_cuts(pair[0], pair[1], rect),
                "{:?} cuts {rect:?}",
                line.points
            );
        }
    }
}

/// The pipeline of the gallery: its subgraphs take the ranks of the whole
/// chart, and a line from one to another runs through them like any
/// other, from the side the flow leaves by to the side it enters by.
#[test]
fn lines_between_subgraphs_run_through_the_ranks() {
    let scene = laid(include_str!(
        "../../../../../../examples/gallery/pipeline.mmd"
    ));
    let (unit, linux) = (find(&scene, "Unit").rect, find(&scene, "Linux").rect);
    let build = find(&scene, "Build");
    assert!(encloses(build.rect, linux));
    let line = scene
        .edges
        .iter()
        .chain(scene.nodes.iter().flat_map(|node| &node.children.edges))
        .find(|edge| {
            let (start, end) = (edge.points[0], *edge.points.last().unwrap());
            (start.0 - (unit.x + unit.w)).abs() < 0.5
                && (end.0 - linux.x).abs() < 0.5
                && end.1 > linux.y
                && end.1 < linux.y + linux.h
        })
        .expect("Unit tests to Linux binary, out right and in left");
    let mut boxes = Vec::new();
    collect(&scene, &mut boxes);
    for rect in boxes {
        if [unit, linux].contains(&rect) || encloses(rect, unit) || encloses(rect, linux) {
            continue;
        }
        for pair in line.points.windows(2) {
            assert!(
                !segment_cuts(pair[0], pair[1], rect),
                "{:?} cuts {rect:?}",
                line.points
            );
        }
    }
}

#[test]
fn nested_subgraphs_nest() {
    let source = "flowchart TB
    subgraph Outer[Outer box]
        subgraph Inner[Inner box]
            A[one] --> B[two]
        end
        C[three]
    end
    D[four]
    B --> C
    C --> D
    A --> D";
    let scene = laid(source);
    let outer = find(&scene, "Outer");
    let inner = find(&scene, "Inner");
    assert!(encloses(outer.rect, inner.rect));
    assert!(encloses(inner.rect, find(&scene, "one").rect));
    assert!(encloses(inner.rect, find(&scene, "two").rect));
    assert!(encloses(outer.rect, find(&scene, "three").rect));
    assert!(!encloses(inner.rect, find(&scene, "three").rect));
    assert!(!encloses(outer.rect, find(&scene, "four").rect));
}

#[test]
fn a_line_may_end_on_a_subgraph() {
    let source = "flowchart LR\n  A[start] --> S\n  subgraph S[The group]\n    B[inside]\n  end\n";
    let scene = laid(source);
    let group = find(&scene, "group");
    let line = &scene.edges[0];
    let end = *line.points.last().unwrap();
    assert!(
        (end.0 - group.rect.x).abs() < 0.5,
        "{:?} {:?}",
        line.points,
        group.rect
    );
}

/// Mermaid colors every node alike; a skin pack colors the shapes by
/// kind: decisions, terminals and stores apart from the boxes, from the
/// theme's secondary, actor and tertiary colors with their borders.
#[test]
fn a_skin_pack_colors_the_shapes_by_kind() {
    use super::super::look::palette;
    let mut theme = RenderOptions::default().theme;
    theme.primary_color = "#dbeafe".into();
    theme.primary_border_color = "#2563eb".into();
    theme.secondary_color = "#fce7f3".into();
    theme.tertiary_color = "#dcfce7".into();
    theme.sequence_actor_fill = "#fef3c7".into();
    theme.sequence_actor_border = "#b45309".into();
    let code = "flowchart TD\n  A([Start]) --> B{Choice?}\n  C[Work] --> D[(Store)]\n";
    // Without a pack: one color, as Mermaid draws.
    let plain = palette(&theme, code).unwrap();
    for shape in [Shape::Stadium, Shape::Diamond, Shape::Cylinder, Shape::Rect] {
        assert_eq!(plain.of(shape), (plain.fill, plain.border));
    }
    // With a pack: by kind, the borders from the init where it has them.
    let packed = format!(
        "%% skin: vivid (Omaspec)\n%%{{init: {{\"themeVariables\": {{\"secondaryBorderColor\": \"#db2777\", \"tertiaryBorderColor\": \"#16a34a\"}}}}}}%%\n{code}"
    );
    let vivid = palette(&theme, &packed).unwrap();
    let hex = |paint: omaspec_uml::Paint| format!("{}", paint.unwrap()).to_ascii_lowercase();
    let (fill, border) = vivid.of(Shape::Diamond);
    assert_eq!(
        (hex(fill), format!("{border}").to_ascii_lowercase()),
        ("#fce7f3".into(), "#db2777".into())
    );
    let (fill, border) = vivid.of(Shape::Cylinder);
    assert_eq!(
        (hex(fill), format!("{border}").to_ascii_lowercase()),
        ("#dcfce7".into(), "#16a34a".into())
    );
    let (fill, border) = vivid.of(Shape::Stadium);
    assert_eq!(
        (hex(fill), format!("{border}").to_ascii_lowercase()),
        ("#fef3c7".into(), "#b45309".into())
    );
    assert_eq!(vivid.of(Shape::Rect), (vivid.fill, vivid.border));
    assert_eq!(vivid.of(Shape::Hexagon), vivid.of(Shape::Diamond));
}

#[test]
fn ends_are_arrows_circles_crosses_or_nothing() {
    let scene = laid("flowchart LR\nA --> B\nB --o C\nC --x D\nD --- E\nE <--> F\n");
    let caps: Vec<(Cap, Cap)> = scene.edges.iter().map(|edge| edge.look.caps).collect();
    assert_eq!(
        caps,
        [
            (Cap::None, Cap::Arrow),
            (Cap::None, Cap::Circle),
            (Cap::None, Cap::Cross),
            (Cap::None, Cap::None),
            (Cap::Arrow, Cap::Arrow),
        ]
    );
    let svg = draw("flowchart LR\nA --o B\n").unwrap();
    assert!(svg.contains("<ellipse"), "{svg}");
}

#[test]
fn labels_wrap_and_markup_is_read_the_mermaid_way() {
    let scene = laid(
        "flowchart TD\nA[\"Order history with filters, export and paging\"] -->|a -- b| B[\"<b>bold</b> #quot;q#quot;\"]\n",
    );
    let long = find(&scene, "Order");
    assert!(long.item.title.lines.len() > 1);
    assert!(long.item.title.width <= 200.0 * 14.0 / 16.0 + 0.5);
    let edge = &scene.edges[0];
    assert!(block_has(&edge.label, "--"), "{:?}", edge.label);
    let bold = find(&scene, "bold");
    assert!(bold.item.title.lines[0].runs[0].style.bold);
    assert!(block_has(&bold.item.title, "\"q\""));
}

#[test]
fn a_double_circle_is_drawn_with_two_rings() {
    let scene = laid("flowchart LR\nA((one)) --> B(((two)))\n");
    assert_eq!(find(&scene, "one").item.kind, Kind::Node(Shape::Circle));
    assert_eq!(
        find(&scene, "two").item.kind,
        Kind::Node(Shape::DoubleCircle)
    );
}

#[test]
fn a_line_into_a_diamond_ends_on_its_outline() {
    let scene = laid("flowchart TD\nA[a] --> C{choose}\nB[b] --> C\nC --> D[d]\nC --> E[e]\n");
    let choose = find(&scene, "choose").rect;
    let outline = Shape::Diamond.outline(choose);
    for edge in &scene.edges {
        for end in [edge.points[0], *edge.points.last().unwrap()] {
            if !encloses(
                choose,
                super::super::Rect {
                    x: end.0,
                    y: end.1,
                    w: 0.0,
                    h: 0.0,
                },
            ) {
                continue;
            }
            let near = outline
                .iter()
                .zip(outline.iter().cycle().skip(1))
                .any(|(a, b)| {
                    let cross = (b.0 - a.0) * (end.1 - a.1) - (b.1 - a.1) * (end.0 - a.0);
                    let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
                    (cross / len).abs() < 0.6
                });
            assert!(near, "{end:?} is not on {outline:?}");
        }
    }
}

#[test]
fn class_default_and_styles_color_the_nodes() {
    let svg = draw(
        "flowchart LR\nclassDef default fill:#123456\nclassDef hot fill:#ff0000\nA --> B:::hot\nstyle A stroke:#00ff00\n",
    )
    .unwrap()
    .to_ascii_lowercase();
    assert!(svg.contains("#123456") && svg.contains("#ff0000") && svg.contains("#00ff00"));
}

#[test]
fn an_invisible_link_ranks_and_is_not_drawn() {
    let scene = laid("flowchart LR\nA ~~~ B\n");
    let (a, b) = (find(&scene, "A").rect, find(&scene, "B").rect);
    assert!(
        b.x >= a.x + a.w - 0.5,
        "B {b:?} is not to the right of A {a:?}"
    );
    let drawn = |scene: &Scene| scene.edges.iter().any(|edge| !edge.points.is_empty());
    assert!(!drawn(&scene));
    let chained = laid("flowchart LR\nA[text] ~~~ B ~~~ C\n");
    assert!(find(&chained, "text").rect.x < find(&chained, "C").rect.x);
    assert!(!drawn(&chained));
}

#[test]
fn a_new_shape_is_the_shape_it_names() {
    let scene = laid("flowchart LR\nA@{ shape: cyl, label: \"db\" }\n");
    let node = find(&scene, "db");
    assert_eq!(node.item.kind, Kind::Node(Shape::Cylinder));
    assert!(block_has(&node.item.title, "db"));
    let diamond = laid("flowchart LR\nA@{ shape: diam }\n");
    assert_eq!(find(&diamond, "A").item.kind, Kind::Node(Shape::Diamond));
    let svg = draw("flowchart LR\nA@{ shape: cyl, label: \"db\" }\n").unwrap();
    assert!(svg.contains("db"), "{svg}");
    assert!(svg.contains('A'), "{svg}");
    let colored = draw("flowchart LR\nclassDef hot fill:#ff0000\nA@{ shape: rect }:::hot\n")
        .unwrap()
        .to_ascii_lowercase();
    assert!(colored.contains("#ff0000"), "{colored}");
}

#[test]
fn an_empty_subgraph_is_a_frame_and_a_nested_one_stays_inside() {
    let scene = laid("flowchart LR\nA --> B\nsubgraph Empty\nend\n");
    assert_eq!(find(&scene, "Empty").item.kind, Kind::Cluster);
    assert!(!encloses(
        find(&scene, "Empty").rect,
        find(&scene, "A").rect
    ));
    let nested = laid("flowchart TB\nsubgraph Outer\nsubgraph Inner\nend\nend\n");
    let (outer, inner) = (find(&nested, "Outer"), find(&nested, "Inner"));
    assert_eq!(outer.item.kind, Kind::Cluster);
    assert_eq!(inner.item.kind, Kind::Cluster);
    assert!(encloses(outer.rect, inner.rect));
}

#[test]
fn a_line_into_a_node_inside_its_subgraph_stays_inside() {
    // From under the subgraph's title, as a state's line to one inside it
    // (REQ-072), in room kept for it: no stub at the frame's edge
    // (REQ-079). Down the page, across it, and past another node.
    let length = |points: &[(f32, f32)]| -> f32 {
        points
            .windows(2)
            .map(|pair| (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1))
            .sum()
    };
    for (source, others) in [
        ("flowchart LR\nsubgraph S\nA\nend\nS --> A\n", &[][..]),
        (
            "flowchart TD\nsubgraph S\nA --> B\nend\nS --> A\n",
            &["B"][..],
        ),
        (
            "flowchart TD\nsubgraph S\nT --> A\nend\nS --> A\n",
            &["T"][..],
        ),
    ] {
        let scene = laid(source);
        let group = find(&scene, "S");
        let title = super::super::nest::cluster_title(group).expect("a title");
        let node = find(&scene, "A");
        assert!(encloses(group.rect, node.rect));
        let line = scene
            .edges
            .iter()
            .find(|edge| edge.look.caps.1 == Cap::Arrow && edge.points.len() >= 2)
            .filter(|edge| on_border(*edge.points.last().unwrap(), node.rect))
            .unwrap_or_else(|| panic!("the arrow into A: {source}"));
        assert!(
            on_border(line.points[0], title),
            "{source}: {:?} {title:?}",
            line.points[0]
        );
        assert!(length(&line.points) >= 20.0, "{source}: {:?}", line.points);
        for point in &line.points {
            assert!(
                inside(*point, group.rect),
                "{source}: {point:?} leaves {:?}",
                group.rect
            );
        }
        // It keeps off the other nodes the subgraph holds.
        for other in others {
            let rect = find(&scene, other).rect;
            assert!(
                !line
                    .points
                    .windows(2)
                    .any(|pair| segment_cuts(pair[0], pair[1], rect)),
                "{source}: {:?} runs through {other}",
                line.points
            );
        }
    }
    let back = laid("flowchart LR\nsubgraph S\nA\nend\nA --> S\n");
    let title = super::super::nest::cluster_title(find(&back, "S")).expect("a title");
    let line = back
        .edges
        .iter()
        .find(|edge| edge.look.caps.1 == Cap::Arrow)
        .unwrap();
    assert!(on_border(*line.points.last().unwrap(), title));
    assert!(
        inside(line.points[0], find(&back, "A").rect)
            || on_border(line.points[0], find(&back, "A").rect)
    );
}

#[test]
fn an_icon_is_its_short_name_in_its_form() {
    let scene = laid("flowchart LR\nA@{ icon: \"fa:user\", form: \"circle\", label: \"User\" }\n");
    let node = find(&scene, "user");
    assert_eq!(node.item.kind, Kind::Node(Shape::Circle));
    assert!(block_has(&node.item.title, "User"));
    let above = laid("flowchart LR\nA@{ icon: \"fa:user\", label: \"User\", pos: \"t\" }\n");
    let node = find(&above, "user");
    assert_eq!(node.item.kind, Kind::Node(Shape::Label));
    let first: String = node.item.title.lines[0]
        .runs
        .iter()
        .map(|run| run.text.as_str())
        .collect();
    let second: String = node.item.title.lines[1]
        .runs
        .iter()
        .map(|run| run.text.as_str())
        .collect();
    assert_eq!(first, "User");
    assert_eq!(second, "user");
    let group = laid("flowchart LR\nsubgraph S@{ icon: \"fa:user\", label: \"People\" }\nA\nend\n");
    assert!(block_has(&find(&group, "user").item.title, "People"));
}

#[test]
fn an_unknown_shape_or_an_image_falls_back() {
    for source in [
        "flowchart LR\nA@{ shape: not-a-shape }\n",
        "flowchart LR\nA@{ img: \"https://example.com/a.png\" }\n",
    ] {
        assert!(draw(source).is_none(), "{source}");
        assert!(crate::mermaid::render(source).is_ok(), "{source}");
    }
}

fn on_border(point: (f32, f32), rect: super::super::Rect) -> bool {
    let (x, y) = point;
    let near = |a: f32, b: f32| (a - b).abs() < 0.8;
    let in_x = x >= rect.x - 0.8 && x <= rect.x + rect.w + 0.8;
    let in_y = y >= rect.y - 0.8 && y <= rect.y + rect.h + 0.8;
    in_x && in_y
        && (near(x, rect.x)
            || near(x, rect.x + rect.w)
            || near(y, rect.y)
            || near(y, rect.y + rect.h))
}

fn inside(point: (f32, f32), rect: super::super::Rect) -> bool {
    point.0 >= rect.x - 0.8
        && point.0 <= rect.x + rect.w + 0.8
        && point.1 >= rect.y - 0.8
        && point.1 <= rect.y + rect.h + 0.8
}

#[test]
fn bottom_to_top_and_right_to_left_mirror() {
    let up = laid("flowchart BT\nA[first] --> B[second]\n");
    assert!(
        find(&up, "second").rect.y + find(&up, "second").rect.h <= find(&up, "first").rect.y + 0.5
    );
    let left = laid("flowchart RL\nA[first] --> B[second]\n");
    assert!(
        find(&left, "second").rect.x + find(&left, "second").rect.w
            <= find(&left, "first").rect.x + 0.5
    );
}

#[test]
fn render_uses_this_drawing() {
    let source = "flowchart LR\n  A[one] --> B(two)\n";
    assert_eq!(
        crate::mermaid::render(source).unwrap(),
        draw(source).unwrap()
    );
}

/// Found by fuzzing: a subgraph whose title is wider than what it holds
/// leaves no way in from above, so the free places on the node lead
/// nowhere; a line then ends beside another line's end rather than the
/// whole diagram going to mmdr.
#[test]
fn a_wide_title_still_lets_lines_in() {
    let words = "word ".repeat(20);
    let source = format!(
        "flowchart TB\n    subgraph Cloud[\"Web platform\"]\n        subgraph Edge[\"Edge\"]\n        end\n        subgraph App[\"{words}\"]\n            Db[(\"Primary database\")]\n        end\n    end\n    Orders --> Db\n    Billing --> Db\n    Auth --> Db\n    Db ==> Replica\n"
    );
    let scene = laid(&source);
    let title = super::super::nest::cluster_title(find(&scene, "word")).unwrap();
    assert_eq!(scene.edges.len(), 4);
    for edge in &scene.edges {
        for pair in edge.points.windows(2) {
            assert!(!segment_cuts(pair[0], pair[1], title), "{:?}", edge.points);
        }
    }
}

#[test]
fn a_front_matter_title_sits_above_the_chart() {
    // Issue #3: the title was dropped. It goes above, and the chart and its
    // lines move down under it.
    let theme = RenderOptions::default().theme;
    let drawn = |source: &str| {
        let parsed = parse_mermaid_strict(source).unwrap();
        super::super::try_draw(
            &parsed.graph,
            &theme,
            source,
            &[],
            &[],
            super::super::Asked::straight(),
        )
        .unwrap()
    };
    let chart = "flowchart LR\n  A[Cart] --> B[Ship]\n";
    let (svg, titled) = drawn(&format!("---\ntitle: Order flow\n---\n{chart}"));
    let (bare_svg, bare) = drawn(chart);
    assert!(svg.contains("Order flow"), "{svg}");
    assert!(!bare_svg.contains("Order flow"));
    let top = |map: &omaspec_uml::map::Map| map.wires[0].path[0].1;
    assert!(
        top(&titled) > top(&bare) + 16.0,
        "{} {}",
        top(&titled),
        top(&bare)
    );
}

/// Lines that end in another cap, or are drawn another way, keep their
/// own arrival: on one trunk a circle and a cross would cover each other,
/// and a dotted line would hide under a thick one (docs/adr/0022). Lines
/// that arrive alike still share one.
#[test]
fn lines_that_arrive_differently_keep_their_own_arrivals() {
    let ends = |source: &str| -> Vec<f32> {
        let mut ends: Vec<f32> = laid(source)
            .edges
            .iter()
            .map(|edge| edge.points.last().unwrap().0)
            .collect();
        ends.sort_by(f32::total_cmp);
        ends
    };
    for source in [
        "flowchart TD\n  A --> C\n  B --o C\n  D --x C\n",
        "flowchart TD\n  A --> C\n  B -.-> C\n  D ==> C\n",
    ] {
        let at = ends(source);
        assert!(
            at.windows(2).all(|pair| pair[1] - pair[0] > 4.0),
            "{source}: {at:?}"
        );
    }
    let at = ends("flowchart TD\n  A --> C\n  B --> C\n  D --> C\n");
    assert!(at[2] - at[0] < 0.5, "{at:?}");
}

/// Asked for its parts, a flowchart draws each node and subgraph and
/// each line's words in groups of their own, named as its map names them;
/// a subgraph's groups hold nothing of the nodes in it.
#[test]
fn a_flowchart_s_parts_are_named_as_its_map_names_them() {
    let source = "flowchart LR\n  A[Cart] -->|pays| B[Till]\n  subgraph Back[Back office]\n    C[Stock] --> D[Ship]\n  end\n  B -->|orders| C\n";
    let parsed = parse_mermaid_strict(source).unwrap();
    let theme = RenderOptions::default().theme;
    let (svg, map) = super::super::try_draw(
        &parsed.graph,
        &theme,
        source,
        &[],
        &[],
        super::super::Asked::straight(),
    )
    .unwrap();
    let groups = omaspec_uml::part_groups(&svg);
    let named = |name: &str| groups.iter().any(|(n, _)| n == name);
    for place in &map.places {
        let part = place.part.as_deref().unwrap();
        assert!(named(part), "{} ({part}) not drawn", place.name);
    }
    let labeled = map.wires.iter().filter(|w| !w.labels.is_empty());
    for wire in labeled {
        let words = wire.words[omaspec_uml::map::WORDS].as_deref().unwrap();
        assert!(named(words), "{words} not drawn");
    }
    let back = map.places.iter().find(|p| p.name == "Back").unwrap();
    let back = back.part.as_deref().unwrap();
    for (_, group) in groups.iter().filter(|(n, _)| n == back) {
        assert!(
            !group.contains("Stock") && !group.contains("Ship"),
            "{group}"
        );
    }
}

/// REQ-175 (mermaid #9075): every edge label lies along its own edge and its
/// background pill stays clear of every foreign edge, both straight and curved.
#[test]
fn edge_labels_stay_clear_of_foreign_lines() {
    let source = "---\nconfig:\n  layout: dagre\n  look: classic\n---\nflowchart TB\n  n0 --> n1\n  n0 -->|No| n2\n  n0 --> n3\n  n0 -->|Yes| n5\n  n1 -->|No| n3\n  n1 -->|Yes| n4\n  n3 -->|Yes| n4\n  n5 -->|Yes| n4\n";
    let scene = laid(source);
    let pill = |edge: &super::super::PlacedEdge| super::Rect {
        x: edge.label_at.0 - 2.0,
        y: edge.label_at.1 - 2.0,
        w: edge.label.width + 4.0,
        h: edge.label.height + 4.0,
    };
    let dist_seg = |p: (f32, f32), a: (f32, f32), b: (f32, f32)| -> f32 {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = dx * dx + dy * dy;
        let t = if len2 == 0.0 {
            0.0
        } else {
            (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
        };
        (p.0 - (a.0 + t * dx)).hypot(p.1 - (a.1 + t * dy))
    };
    let dist_path = |p: (f32, f32), pts: &[(f32, f32)]| -> f32 {
        pts.windows(2)
            .map(|s| dist_seg(p, s[0], s[1]))
            .fold(f32::INFINITY, f32::min)
    };
    for (i, edge) in scene.edges.iter().enumerate() {
        if edge.label.is_empty() {
            continue;
        }
        let box_rect = pill(edge);
        let center = (box_rect.x + box_rect.w / 2.0, box_rect.y + box_rect.h / 2.0);
        let own_flat = omaspec_uml::curve::flatten(&edge.points, omaspec_uml::curve::RADIUS);
        let own_dist = dist_path(center, &own_flat);
        for (j, other) in scene.edges.iter().enumerate() {
            if i == j {
                continue;
            }
            for pair in other.points.windows(2) {
                assert!(
                    !segment_cuts(pair[0], pair[1], box_rect),
                    "edge {j} {:?} cuts label pill {box_rect:?} of edge {i}",
                    other.points
                );
            }
            let other_flat = omaspec_uml::curve::flatten(&other.points, omaspec_uml::curve::RADIUS);
            for pair in other_flat.windows(2) {
                assert!(
                    !omaspec_uml::graph::route::cuts(box_rect, pair[0], pair[1]),
                    "curved edge {j} cuts label pill {box_rect:?} of edge {i}"
                );
            }
            let other_dist = dist_path(center, &other_flat);
            assert!(
                own_dist < other_dist,
                "label of edge {i} at {box_rect:?} is closer to edge {j} ({other_dist:.1}) than own ({own_dist:.1})"
            );
        }
    }
    // Even when a labelled edge sits between two other converging edges, its
    // label text stays clear of both neighbors (and its pill clears both once
    // the target box leaves room between incoming ports).
    let sandwiched = "flowchart TD\n  a --> d[Target]\n  b -->|No| d\n  c --> d\n";
    let scene = laid(sandwiched);
    for (i, edge) in scene.edges.iter().enumerate() {
        if edge.label.is_empty() {
            continue;
        }
        let box_rect = pill(edge);
        for (j, other) in scene.edges.iter().enumerate() {
            if i == j {
                continue;
            }
            for pair in other.points.windows(2) {
                assert!(
                    !segment_cuts(pair[0], pair[1], box_rect),
                    "sandwiched edge {j} {:?} cuts label pill {box_rect:?}",
                    other.points
                );
            }
        }
    }
}

/// REQ-174 (mermaid #9087): extra dashes, equals, dots or tildes increase the
/// minimum rank span between connected nodes, with and without `layout: elk`.
#[test]
fn extra_dashes_increase_rank_distance() {
    let body = "flowchart TD\n  A[Start] --> B{Is it?}\n  B -->|Yes| C[OK]\n  C --> D[Rethink]\n  D --> B\n  B ---->|No| E[End]\n";
    for source in [
        body.to_owned(),
        format!("---\nconfig:\n  layout: elk\n---\n{body}"),
        body.replace("B ---->|No| E[End]", "B -- No ----> E[End]"),
        body.replace("B ---->|No| E[End]", "B ====>|No| E[End]"),
        body.replace("B ---->|No| E[End]", "B -...->|No| E[End]"),
        body.replace("B ---->|No| E[End]", "B ~~~~~ E[End]"),
    ] {
        let scene = laid(&source);
        let ok = find(&scene, "OK").rect;
        let rethink = find(&scene, "Rethink").rect;
        let end = find(&scene, "End").rect;
        assert!(
            rethink.y > ok.y + ok.h - 0.5,
            "Rethink {rethink:?} should stand below OK {ok:?}"
        );
        assert!(
            end.y > rethink.y + rethink.h - 0.5,
            "End {end:?} should stand below Rethink {rethink:?} for:\n{source}"
        );
    }
    // Chains and `&`-groups preserve each link's own length.
    let chain = "flowchart TD\n  A --> B --> C\n  A ----> D & E\n";
    let scene = laid(chain);
    let c = find(&scene, "C").rect;
    for name in ["D", "E"] {
        let n = find(&scene, name).rect;
        assert!(
            n.y > c.y + c.h - 0.5,
            "{name} {n:?} should stand below C {c:?}"
        );
    }
    // Works inside an opened subgraph too.
    let sub = "flowchart TD\n  subgraph S[Loop]\n    A[Start] --> B{Is it?}\n    B -->|Yes| C[OK]\n    C --> D[Rethink]\n    D --> B\n    B ---->|No| E[End]\n  end\n  F[Done]\n  E --> F\n";
    let scene = laid(sub);
    let rethink = find(&scene, "Rethink").rect;
    let end = find(&scene, "End").rect;
    assert!(
        end.y > rethink.y + rethink.h - 0.5,
        "subgraph End {end:?} should stand below Rethink {rethink:?}"
    );
}

/// REQ-027 addendum: an invisible edge `~~~` to or between subgraphs draws
/// natively instead of falling back to mmdr.
#[test]
fn invisible_edge_to_subgraph_draws_natively() {
    let to_sub = "flowchart TD\n  A[Start] ~~~ S\n  subgraph S[Box]\n    B[Inner]\n  end\n";
    assert!(crate::mermaid::fallback(to_sub).is_none());
    let scene = laid(to_sub);
    let a = find(&scene, "Start").rect;
    let s = find(&scene, "Box").rect;
    assert!(s.y > a.y + a.h - 0.5, "S {s:?} should rank below A {a:?}");

    let between_subs = "flowchart TD\n  subgraph S1[First]\n    A[Alpha]\n  end\n  subgraph S2[Second]\n    B[Beta]\n  end\n  S1 ~~~ S2\n";
    assert!(crate::mermaid::fallback(between_subs).is_none());
    let scene = laid(between_subs);
    let s1 = find(&scene, "First").rect;
    let s2 = find(&scene, "Second").rect;
    assert!(
        s2.y > s1.y + s1.h - 0.5,
        "S2 {s2:?} should rank below S1 {s1:?}"
    );
}

/// REQ-027 addendum: `fill:none,stroke:none` in a `classDef` draws natively
/// with neither fill nor border stroke instead of falling back to mmdr.
#[test]
fn classdef_fill_none_stroke_none_draws_natively() {
    let source =
        "flowchart TD\n  classDef ghost fill:none,stroke:none\n  A[Ghost]:::ghost --> B[Solid]\n";
    assert!(crate::mermaid::fallback(source).is_none());
    let svg = draw(source).expect("draws natively");
    assert!(svg.contains(">Ghost<"));
    let ghost_group = svg.split("id=\"node-A\"").nth(1).unwrap();
    let rect = ghost_group.split("</g>").next().unwrap();
    assert!(rect.contains("fill=\"none\""), "no fill: {rect}");
    assert!(!rect.contains("stroke="), "no stroke: {rect}");
}

/// REQ-027 addendum: `white-space:nowrap` in `style` or `classDef` disables
/// automatic word wrapping on the styled node while leaving unstyled nodes
/// wrapped at the default width.
#[test]
fn style_and_classdef_white_space_nowrap_prevent_label_wrapping() {
    let long = "This is a long flowchart label that normally wraps across multiple lines at two hundred pixels";
    let wrapped_src = format!("flowchart TD\n  A[\"{long}\"] --> B[Done]\n");
    let nowrap_src = format!(
        "flowchart TD\n  A[\"{long}\"] --> B[Done]\n  style A fill:#eef,white-space:nowrap\n"
    );
    let wrapped_scene = laid(&wrapped_src);
    let nowrap_scene = laid(&nowrap_src);
    let w_a = find(&wrapped_scene, "flowchart");
    let nw_a = find(&nowrap_scene, "flowchart");
    assert!(
        w_a.item.title.lines.len() >= 2,
        "expected wrapped label to span >=2 lines, got {}",
        w_a.item.title.lines.len()
    );
    assert_eq!(
        nw_a.item.title.lines.len(),
        1,
        "expected white-space:nowrap label to stay on 1 line"
    );
    assert!(
        nw_a.rect.w > w_a.rect.w + 150.0,
        "expected nowrap box ({}) to be wider than wrapped box ({})",
        nw_a.rect.w,
        w_a.rect.w
    );
}

/// REQ-181: outer double quotes in `-->|"..."|` are stripped when rendering
/// the edge label, while inner quoted phrases stay intact.
#[test]
fn quoted_pipe_edge_labels_strip_outer_quotes() {
    let source = "flowchart LR\n  A -->|\"hello\"| B\n  B -->|\"a\" or \"b\"| C\n";
    let svg = draw(source).expect("draws natively");
    assert!(svg.contains(">hello<"), "quotes stripped: {svg}");
    assert!(!svg.contains(">\"hello\"<"), "no outer quotes: {svg}");
    assert!(
        svg.contains(">\"a\" or \"b\"<") || svg.contains(">&quot;a&quot; or &quot;b&quot;<"),
        "inner quotes kept: {svg}"
    );
}

/// REQ-182: frontmatter titles with `<br/>` are centered line by line, and
/// `<small>` reduces the font size of the subtitle.
#[test]
fn title_br_is_centered_and_small_shrinks_font() {
    let source = "---\ntitle: \"Main Heading<br/><small>sub</small>\"\n---\nflowchart LR\n  A[Start] --> B[End]\n";
    let svg = draw(source).expect("draws natively");
    let title_group = svg
        .split("class=\"title\"")
        .nth(1)
        .expect("title group")
        .split("</g>")
        .next()
        .unwrap();
    let extract = |needle: &str| -> (f32, f32) {
        let tag = title_group
            .split("<tspan ")
            .find(|part| part.contains(needle))
            .unwrap_or_else(|| panic!("missing {needle} in {title_group}"));
        let attr = |name: &str| -> f32 {
            let after = tag.split(&format!("{name}=\"")).nth(1).unwrap();
            after.split('"').next().unwrap().parse().unwrap()
        };
        (attr("x"), attr("font-size"))
    };
    let (main_x, main_size) = extract(">Main Heading<");
    let (sub_x, sub_size) = extract(">sub<");
    assert!(
        sub_size < main_size,
        "small ({sub_size}) should be smaller than main ({main_size})"
    );
    assert!(
        sub_x > main_x + 5.0,
        "shorter subtitle at x={sub_x} should be centered relative to main x={main_x}"
    );
}

/// REQ-183: `flowchart.wrappingWidth` controls label wrapping and emits no
/// `unheeded-setting` warning.
#[test]
fn flowchart_wrapping_width_controls_label_wrapping() {
    let narrow = "---\nconfig:\n  flowchart:\n    wrappingWidth: 70\n---\nflowchart LR\n  A[Alpha Beta Gamma Delta] --> B\n";
    let wide = "---\nconfig:\n  flowchart:\n    wrappingWidth: 400\n---\nflowchart LR\n  A[Alpha Beta Gamma Delta] --> B\n";
    assert!(
        omaspec_core::lint::lint(narrow, omaspec_core::Language::Mermaid).is_empty(),
        "wrappingWidth should be heeded"
    );
    let svg_narrow = crate::mermaid::render(narrow).unwrap();
    let svg_wide = crate::mermaid::render(wide).unwrap();
    let node_tspans = |svg: &str| {
        svg.split("class=\"node-A\"")
            .nth(2)
            .unwrap()
            .split("</g>")
            .next()
            .unwrap()
            .matches("<tspan ")
            .count()
    };
    assert!(
        node_tspans(&svg_narrow) > node_tspans(&svg_wide),
        "narrow wrappingWidth should produce more lines than wide"
    );
}

/// REQ-184: `direction LR` inside a disconnected subgraph with no internal
/// edges arranges its members horizontally left-to-right.
#[test]
fn direction_lr_in_disconnected_subgraph_lays_out_horizontally() {
    let source = "flowchart TB\n  subgraph S[Tools]\n    direction LR\n    A[One]\n    B[Two]\n    C[Three]\n  end\n  X --> Y\n";
    let scene = laid(source);
    let one = find(&scene, "One").rect;
    let two = find(&scene, "Two").rect;
    let three = find(&scene, "Three").rect;
    assert!(
        one.x < two.x && two.x < three.x,
        "expected LR order: one={one:?}, two={two:?}, three={three:?}"
    );
    assert!(
        (one.y - two.y).abs() < 1.0 && (two.y - three.y).abs() < 1.0,
        "expected same row: one={one:?}, two={two:?}, three={three:?}"
    );
}

/// REQ-186: an edge from the last sibling down to a deeper rank must keep
/// sibling order (`proven | assumed | wrong`), whether the edge is invisible
/// (`~~~`) or visible (`-->`, `---`, `-.->`), and with subgraphs present.
#[test]
fn edge_from_last_sibling_keeps_sibling_order() {
    for link in ["~~~", "-->", "---", "-.->"] {
        let source = format!(
            "flowchart TD\n  root --> proven\n  root --> assumed\n  root --> wrong\n  wrong {link} alpha\n"
        );
        let scene = laid(&source);
        let proven = find(&scene, "proven").rect;
        let assumed = find(&scene, "assumed").rect;
        let wrong = find(&scene, "wrong").rect;
        assert!(
            proven.x < assumed.x && assumed.x < wrong.x,
            "{link}: expected proven < assumed < wrong, got proven={proven:?} assumed={assumed:?} wrong={wrong:?}"
        );
    }
    let framed = "\
flowchart TD
  subgraph Legend
    L1 --> L2
  end
  root --> proven
  root --> assumed
  root --> wrong
  subgraph Next
    alpha
    beta
  end
  wrong ~~~ alpha
";
    let scene = laid(framed);
    let proven = find(&scene, "proven").rect;
    let assumed = find(&scene, "assumed").rect;
    let wrong = find(&scene, "wrong").rect;
    assert!(
        proven.x < assumed.x && assumed.x < wrong.x,
        "framed: expected proven < assumed < wrong, got proven={proven:?} assumed={assumed:?} wrong={wrong:?}"
    );
}

/// REQ-211: long feedback edges do not flip the reading direction of a forward
/// chain (`Plan → Plan check → Execute → Measure → Report` with two back-edges)
/// in either `TD` or `LR` (Mermaid #8036).
#[test]
fn long_back_edges_keep_forward_chain_reading_order() {
    let body = "\
  Plan --> Check[Plan check]
  Check --> Execute
  Execute --> Measure
  Measure --> Report
  Check -->|revise| Plan
  Report -->|iterate| Plan
";
    let td = laid(&format!("flowchart TD\n{body}"));
    let ys: Vec<f32> = ["Plan", "check", "Execute", "Measure", "Report"]
        .into_iter()
        .map(|word| find(&td, word).rect.y)
        .collect();
    for pair in ys.windows(2) {
        assert!(
            pair[0] < pair[1],
            "TD forward order must strictly increase downward: {ys:?}"
        );
    }

    let lr = laid(&format!("flowchart LR\n{body}"));
    let xs: Vec<f32> = ["Plan", "check", "Execute", "Measure", "Report"]
        .into_iter()
        .map(|word| find(&lr, word).rect.x)
        .collect();
    for pair in xs.windows(2) {
        assert!(
            pair[0] < pair[1],
            "LR forward order must strictly increase left-to-right: {xs:?}"
        );
    }
    assert!(
        crate::mermaid::render(&format!(
            "---\nconfig:\n  layout: elk\n---\nflowchart TD\n{body}"
        ))
        .is_ok()
    );
}

/// REQ-222: escaped quotes (`\"`) and backslashes (`\\`) in Mermaid frontmatter
/// titles and quoted node/subgraph/edge labels are unescaped as in mmdc.
#[test]
fn escaped_quotes_and_backslashes_in_frontmatter_and_labels() {
    let source = concat!(
        "---\n",
        "title: \"plain \\\"why?\\\" \\\\ loop\"\n",
        "---\n",
        "flowchart LR\n",
        "  A[\"plain \\\"why?\\\" \\\\ loop\"] -->|\"say \\\"hi\\\" \\\\ ok\"| B[\"dir\\\\\"]\n",
        "  subgraph S[\"sub \\\"title\\\" \\\\ x\"]\n",
        "    C[\"has \\\"[bracket]\\\" inside\"]\n",
        "  end\n",
        "  D@{ shape: rect, label: \"at \\\"d\\\" \\\\ e\" }\n",
        "  B --> C --> D\n",
    );
    let svg = crate::mermaid::render(source).expect("renders");
    for literal in [
        r#"\"why?\""#,
        r"\\ loop",
        r"dir\\",
        r#"\"hi\""#,
        r#"\"title\""#,
    ] {
        assert!(
            !svg.contains(literal),
            "escaped sequence `{literal}` must not appear literally in SVG: {svg}"
        );
    }
    for expected in ["plain \"why?\" \\ loop", "plain &quot;why?&quot; \\ loop"] {
        if svg.contains(expected) {
            break;
        }
        assert!(
            expected != "plain &quot;why?&quot; \\ loop",
            "expected unescaped title/node text in SVG: {svg}"
        );
    }
    assert!(
        svg.contains("dir\\") && svg.contains("[bracket]") && svg.contains("at \"d\" \\ e")
            || svg.contains("at &quot;d&quot; \\ e"),
        "expected dir\\, [bracket], and @{{ label }} text in SVG: {svg}"
    );
}
