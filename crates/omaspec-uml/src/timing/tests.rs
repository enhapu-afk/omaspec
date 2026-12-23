use super::draw::{block, fitted};
use super::*;
use crate::Diagram as Kind;
use crate::color::Color;
use crate::parse as parse_source;
use crate::text::{Family, Font};

fn timing(source: &str) -> Diagram {
    match parse_source(source).unwrap() {
        Kind::Timing(diagram) => diagram,
        other => panic!("not timing: {other:?}"),
    }
}

fn svg_attr(svg: &str, name: &str) -> f32 {
    let needle = format!(" {name}=\"");
    let at = svg.find(&needle).unwrap() + needle.len();
    svg[at..at + svg[at..].find('"').unwrap()].parse().unwrap()
}

#[test]
fn a_name_is_a_key_before_a_label() {
    let diagram = timing(
        "@startuml\nconcise \"B\" as A\nconcise \"X\" as B\n@0\nA is on\nB is off\n@enduml\n",
    );
    let names =
        |row: &Row| -> Vec<String> { row.states.iter().map(|s| s.mark.name.clone()).collect() };
    assert_eq!(names(&diagram.rows[0]), ["on"]);
    assert_eq!(names(&diagram.rows[1]), ["off"]);
}

#[test]
fn states_messages_and_a_constraint() {
    let diagram = timing(
        "@startuml\n\
         robust \"Web Browser\" as WB\n\
         concise \"Web User\" as WU\n\
         WB is Initializing\n\
         @0\n\
         WU is Idle\n\
         WB is Idle\n\
         @100\n\
         WU -> WB : URL\n\
         WB is Processing\n\
         @300\n\
         WB is Waiting\n\
         WB@0 <-> @50 : {50 ms lag}\n\
         @enduml\n",
    );
    assert_eq!(
        diagram.rows[0].initial.as_ref().unwrap().name,
        "Initializing"
    );
    assert_eq!(
        diagram.rows[0].order,
        ["Initializing", "Idle", "Processing", "Waiting"]
    );
    assert_eq!(diagram.messages[0].label, "URL");
    assert!((diagram.messages[0].time - 100.0).abs() < 1e-9);
    assert!((diagram.constraints[0].end - 50.0).abs() < 1e-9);
}

#[test]
fn anchors_binary_and_invalid_dates() {
    let diagram = timing(
        "clock clk with period 1\n\
         binary \"Enable\" as EN\n\
         @0 as :start\n\
         EN is low\n\
         @5 as :en_high\n\
         @:en_high EN is high\n\
         @:en_high-2 EN is low\n",
    );
    let times: Vec<f64> = diagram.rows[1]
        .states
        .iter()
        .map(|state| state.time)
        .collect();
    assert_eq!(times, [0.0, 3.0, 5.0]);
    let err =
        parse_source("@startuml\nrobust \"W\" as W\n@2019/02/29\nW is Idle\n@enduml").unwrap_err();
    assert_eq!(err.line, Some(2));
    assert!(err.reason.contains("real day"), "{}", err.reason);
    let err = parse_source("@startuml\nbinary \"E\" as E\n@0\nE is maybe\n@enduml").unwrap_err();
    assert_eq!(err.line, Some(3));
}

#[test]
fn a_style_on_a_state_is_named_as_one() {
    for (color, reason) in [
        ("#LightCyan;line:Aqua", "a style (`#LightCyan;line:Aqua`)"),
        ("#red/green", "color gradients (`#red/green`)"),
        ("#", "a color is missing"),
    ] {
        let source = format!("@startuml\nconcise \"U\" as U\n@0\nU is Idle {color}\n@enduml");
        let err = parse_source(&source).unwrap_err();
        assert_eq!(err.line, Some(3), "{color}");
        assert!(err.reason.contains(reason), "{color}: {}", err.reason);
    }
    let diagram = timing("@startuml\nconcise \"U\" as U\n@0\nU is Idle #red:wait;retry\n@enduml");
    assert!(format!("{diagram:?}").contains("wait;retry"), "{diagram:?}");
}

#[test]
fn a_rectangle_row_needs_a_timing_keyword() {
    assert!(matches!(
        parse_source("@startuml\nrectangle \"Prep\" as P\n@enduml").unwrap(),
        Kind::Structure(_)
    ));
    let diagram = timing(
        "@startuml\nrobust \"Web\" as W\nrectangle \"Prep\" as P\n@0\nW is Idle\nP is Idle\n@enduml",
    );
    assert_eq!(diagram.rows.len(), 2);
    assert_eq!(diagram.rows[1].kind, RowKind::Rectangle);
}

#[test]
fn a_relative_constraint_counts_from_its_left_time() {
    let diagram = timing(
        "@startuml\n\
         robust \"W\" as W\n\
         @200 <-> @+150 : {150 ms}\n\
         @enduml\n",
    );
    let constraint = &diagram.constraints[0];
    assert!((constraint.start - 200.0).abs() < 1e-9);
    assert!((constraint.end - 350.0).abs() < 1e-9);
    assert!(constraint.row.is_none());
}

#[test]
fn a_constraint_finds_its_row_by_label_and_ends_at_its_right_time() {
    let diagram = timing(
        "@startuml\n\
         robust WebBrowser as WB\n\
         WB is Idle\n\
         @200\n\
         WB is Busy\n\
         WebBrowser@100 <-> @+100 : lag\n\
         WB is Waiting\n\
         @enduml\n",
    );
    assert_eq!(diagram.constraints[0].row.as_deref(), Some("WB"));
    let times: Vec<f64> = diagram.rows[0].states.iter().map(|s| s.time).collect();
    assert_eq!(times, [200.0]);
    assert_eq!(diagram.rows[0].states[0].mark.name, "Waiting");
}

#[test]
fn a_message_does_not_move_the_row() {
    let diagram = timing(
        "@startuml\n\
         concise Client\n\
         concise Server\n\
         @Client\n\
         0 is send\n\
         Client -> Server@+25\n\
         +25 is await\n\
         @enduml\n",
    );
    let times: Vec<f64> = diagram.rows[0]
        .states
        .iter()
        .map(|state| state.time)
        .collect();
    assert_eq!(times, [0.0, 25.0]);
    assert!((diagram.messages[0].to_time - 25.0).abs() < 1e-9);
    assert_eq!(diagram.rows[0].states[1].mark.name, "await");
}

#[test]
fn hide_and_manual_time_axis() {
    let hidden = timing("@startuml\nclock clk with period 1\nhide time-axis\n@enduml\n");
    assert!(hidden.hide_axis);

    let manual_src = "@startuml\n\
        manual time-axis\n\
        scale 100 as 50 pixels\n\
        concise \"Bus\" as B\n\
        @0\n\
        B is Idle\n\
        @37\n\
        B is Active\n\
        @250\n\
        B is Done\n\
        @enduml\n";
    let manual = timing(manual_src);
    assert!(manual.manual_axis);
    let svg = crate::render(manual_src).unwrap();
    assert!(svg.contains(">37</tspan>"), "{svg}");
    assert!(svg.contains(">250</tspan>"), "{svg}");
    assert!(!svg.contains(">100</tspan>"), "{svg}");
    assert!(!svg.contains(">200</tspan>"), "{svg}");
}

#[test]
fn states_in_braces_superimposed_high_z_and_unknown() {
    let source = "@startuml\n\
        concise \"Data\" as D\n\
        robust \"Ctrl\" as C\n\
        binary \"Pin\" as P\n\
        @0\n\
        D is {Idle}\n\
        C is {Ready}\n\
        P is {0,1}\n\
        @50\n\
        D is {Read,Write} #LightGreen\n\
        C is {Ready,Busy}\n\
        P is {-}\n\
        @100\n\
        D is {-}\n\
        C is {?}\n\
        P is {?}\n\
        @150\n\
        D is {?}\n\
        C is {-}\n\
        P is high\n\
        @enduml\n";
    let diagram = timing(source);
    assert_eq!(diagram.rows[0].states[0].mark.kind, StateKind::Normal);
    assert_eq!(diagram.rows[0].states[0].mark.name, "Idle");
    assert_eq!(
        diagram.rows[0].states[1].mark.kind,
        StateKind::Simultaneous(vec!["Read".into(), "Write".into()])
    );
    assert_eq!(diagram.rows[0].states[2].mark.kind, StateKind::HighZ);
    assert_eq!(diagram.rows[0].states[3].mark.kind, StateKind::Unknown);
    assert_eq!(diagram.rows[1].order, ["Ready", "Busy"]);

    let svg = crate::render(source).unwrap();
    assert!(svg.contains(">Read</tspan>"), "{svg}");
    assert!(svg.contains(">Write</tspan>"), "{svg}");
    assert!(svg.contains(">Ready</tspan>"), "{svg}");
    assert!(svg.contains(">Busy</tspan>"), "{svg}");
}

#[test]
fn dates_clock_times_and_use_date_format() {
    let clock_src = "@startuml\n\
        concise \"Service\" as S\n\
        @01:02\n\
        S is Starting\n\
        @01:05\n\
        S is Running\n\
        @enduml\n";
    let svg = crate::render(clock_src).unwrap();
    assert!(svg.contains(">01:02</tspan>"), "{svg}");
    assert!(svg.contains(">01:05</tspan>"), "{svg}");

    let secs_src = "@startuml\n\
        use date format \"HH:mm\"\n\
        robust \"Job\" as J\n\
        @12:00:00\n\
        J is Queued\n\
        @12:30:00\n\
        J is Done\n\
        @enduml\n";
    let svg = crate::render(secs_src).unwrap();
    assert!(svg.contains(">12:00</tspan>"), "{svg}");
    assert!(svg.contains(">12:30</tspan>"), "{svg}");

    let date_src = "@startuml\n\
        use date format \"dd MMM yyyy\"\n\
        concise \"Release\" as R\n\
        @2020/07/04\n\
        R is Alpha\n\
        @2020/07/10\n\
        R is Beta\n\
        @enduml\n";
    let svg = crate::render(date_src).unwrap();
    assert!(svg.contains(">04 Jul 2020</tspan>"), "{svg}");
    assert!(svg.contains(">10 Jul 2020</tspan>"), "{svg}");
}

#[test]
fn mode_compact_global_and_per_participant() {
    let normal = crate::render(
        "@startuml\nrobust \"Browser\" as B\nconcise \"User\" as U\n@0\nB is Idle\nU is Idle\n@50\nB is Busy\nU is Active\n@enduml\n",
    )
    .unwrap();
    let global_compact = crate::render(
        "@startuml\nmode compact\nrobust \"Browser\" as B\nconcise \"User\" as U\n@0\nB is Idle\nU is Idle\n@50\nB is Busy\nU is Active\n@enduml\n",
    )
    .unwrap();
    assert!(
        svg_attr(&global_compact, "height") < svg_attr(&normal, "height"),
        "{} vs {}",
        svg_attr(&global_compact, "height"),
        svg_attr(&normal, "height")
    );

    let per_row = timing(
        "@startuml\ncompact concise \"User\" as U\n@0\nU is Idle\n@50\nU is Busy\n@enduml\n",
    );
    assert!(per_row.rows[0].compact);
}

#[test]
fn has_predeclares_states_and_aliases() {
    let src = "@startuml\n\
        robust \"Web Browser\" as WB\n\
        WB has \"Initializing\" as Init, \"Processing Request\" as Proc, Idle\n\
        @0\n\
        WB is Init\n\
        @100\n\
        WB is Proc\n\
        @200\n\
        WB is Idle\n\
        @enduml\n";
    let diagram = timing(src);
    assert_eq!(
        diagram.rows[0].order,
        ["Initializing", "Processing Request", "Idle"]
    );
    assert_eq!(diagram.rows[0].states[0].mark.name, "Initializing");
    assert_eq!(diagram.rows[0].states[1].mark.name, "Processing Request");
    let svg = crate::render(src).unwrap();
    assert!(svg.contains(">Initializing</tspan>"), "{svg}");
    assert!(svg.contains(">Processing Request</tspan>"), "{svg}");
}

#[test]
fn clock_periods_and_relative_offsets() {
    let src = "@startuml\n\
        clock \"Clk\" as clk with period 25 pulse 10 offset 5\n\
        binary \"Enable\" as EN\n\
        @clk*0\n\
        EN is low\n\
        @clk*2\n\
        EN is high\n\
        @+3\n\
        EN is low\n\
        @enduml\n";
    let diagram = timing(src);
    let times: Vec<f64> = diagram.rows[1].states.iter().map(|s| s.time).collect();
    // offset 5 + 0*25 = 5, offset 5 + 2*25 = 55, + 3*25 = 130
    assert_eq!(times, [5.0, 55.0, 130.0]);
}

#[test]
fn analog_ticks_and_style_with_header() {
    let src = "@startuml\n\
        header: Analog Supply\n\
        title Power Rail\n\
        <style>\n\
        timingDiagram {\n\
          concise {\n\
            BackGroundColor #E0FFFF\n\
            LineColor #006666\n\
          }\n\
          analog {\n\
            LineColor #8B0000\n\
          }\n\
        }\n\
        </style>\n\
        concise \"Mode\" as M\n\
        analog \"VDD\" between 0.0 and 3.0 as VDD\n\
        VDD ticks num on multiple 1.5\n\
        @0\n\
        M is Sleep\n\
        VDD is 0.0\n\
        @50\n\
        M is Active\n\
        VDD is 3.0\n\
        @enduml\n";
    let diagram = timing(src);
    assert_eq!(diagram.rows[1].ticks, Some(1.5));
    assert_eq!(
        diagram.frame.header.as_ref().map(|t| t.value.as_str()),
        Some("Analog Supply")
    );
    let svg = crate::render(src).unwrap();
    assert!(svg.contains("Analog Supply"), "{svg}");
    assert!(svg.contains("#E0FFFF"), "{svg}");
    assert!(svg.contains("#8B0000"), "{svg}");
    assert!(svg.contains(">1.5</tspan>"), "{svg}");
}

#[test]
fn scale_sets_major_tick_interval() {
    let scaled = crate::render(
        "@startuml\n\
         scale 100 as 50 pixels\n\
         concise \"Order\" as O\n\
         @0\n\
         O is Created\n\
         @10\n\
         O is \"Waiting for payment\"\n\
         @14\n\
         O is Paid\n\
         @200\n\
         O is Shipped\n\
         @enduml\n",
    )
    .unwrap();
    assert!(scaled.contains(">0</tspan>"), "{scaled}");
    assert!(scaled.contains(">100</tspan>"), "{scaled}");
    assert!(scaled.contains(">200</tspan>"), "{scaled}");
    // Intermediate event instants do not generate axis ticks when scale sets the interval.
    assert!(!scaled.contains(">10</tspan>"), "{scaled}");
    assert!(!scaled.contains(">14</tspan>"), "{scaled}");
}

#[test]
fn a_box_too_narrow_for_its_name_widens_the_axis_or_shortens_the_name() {
    let svg = crate::render(
        "@startuml\nconcise \"Order\" as O\nconcise \"Payment\" as P\n@0\nO is Created\nP is Idle\n@10\nO is \"Waiting for payment\"\nP is Authorizing\n@14\nO is Paid\nP is Captured\n@100\nO is Shipped\nP is Idle\n@enduml\n",
    )
    .unwrap();
    for whole in [">Created<", ">Authorizing<", ">Paid<", ">Captured<"] {
        assert!(svg.contains(whole), "{whole}");
    }
    assert!(
        svg.contains(">Waiting f…<") && !svg.contains(">Waiting for payment<"),
        "{svg}"
    );
    let scaled = crate::render(
        "@startuml\nscale 100 as 50 pixels\nconcise \"Order\" as O\n@0\nO is Created\n@10\nO is \"Waiting for payment\"\n@14\nO is Paid\n@100\nO is Shipped\n@enduml\n",
    )
    .unwrap();
    assert!(!scaled.contains(">Waiting for payment<"));
    assert!(!scaled.contains(">Created<"), "five pixels hold no name");
}

#[test]
fn a_name_is_cut_to_its_room_or_left_out() {
    let font = Font::new(12.0, Color::BLACK);
    let family = Family::Sans;
    let whole = block("Authorizing", font, family, 0).unwrap();
    let fits = fitted("Authorizing", whole.width, font, family, 0).unwrap();
    assert_eq!(fits.unwrap().width, whole.width);
    let cut = fitted("Authorizing", whole.width / 2.0, font, family, 0)
        .unwrap()
        .unwrap();
    assert!(cut.width <= whole.width / 2.0);
    assert!(
        fitted("Authorizing", 3.0, font, family, 0)
            .unwrap()
            .is_none()
    );
}

#[test]
fn the_core_fixture_draws() {
    let source = include_str!("../../../omaspec-core/tests/fixtures/timing.puml");
    let svg = crate::render(source).unwrap();
    assert!(svg.starts_with("<svg"), "{svg}");
    assert!(svg.contains("Idle"), "{svg}");
}

/// REQ-054: robust state names sit left of the Y-axis, vertically centered on
/// their level, never struck through by the step line; state comments sit
/// above the step line; an initial state draws a stub left of `t0` without
/// colliding with the Y-axis labels.
#[test]
fn robust_state_names_sit_left_of_the_y_axis_never_on_the_line() {
    let tspan_x_y = |svg: &str, text: &str| -> Vec<(f32, f32, f32)> {
        let needle = format!(">{text}</tspan>");
        let mut out = Vec::new();
        let mut from = 0;
        while let Some(rel) = svg[from..].find(&needle) {
            let end = from + rel;
            let open = svg[..end].rfind("<tspan ").unwrap();
            let tag = &svg[open..end];
            let x = svg_attr(tag, "x");
            let y = svg_attr(tag, "y");
            let w = svg_attr(tag, "textLength");
            out.push((x, y, w));
            from = end + needle.len();
        }
        out
    };
    let polyline_first_point = |svg: &str| -> (f32, f32) {
        let marker = "points=\"";
        let start = svg.find(marker).unwrap() + marker.len();
        let first = svg[start..].split_whitespace().next().unwrap();
        let (x, y) = first.split_once(',').unwrap();
        (x.parse().unwrap(), y.parse().unwrap())
    };

    let src = "@startuml\n\
        robust \"Arm\" as A\n\
        @0\n\
        A is Idle : start\n\
        @50\n\
        A is \"Turn right\"\n\
        @100\n\
        A is Empty\n\
        @150\n\
        A is Idle\n\
        @enduml\n";
    let svg = crate::render(src).unwrap();
    let (line_start_x, first_y) = polyline_first_point(&svg);
    for state in ["Idle", "Turn right", "Empty"] {
        let found = tspan_x_y(&svg, state);
        assert_eq!(
            found.len(),
            1,
            "{state} should appear once on the Y-axis: {found:?}"
        );
        let (x, _, w) = found[0];
        assert!(
            x + w <= line_start_x - 4.0,
            "{state} ({x} + {w}) must stay left of the waveform ({line_start_x})"
        );
    }
    // State comment sits above the step line, never struck through.
    let comment = tspan_x_y(&svg, "start");
    assert_eq!(comment.len(), 1, "{comment:?}");
    assert!(
        comment[0].1 < first_y - 1.5,
        "comment baseline {} should sit above step line {first_y}",
        comment[0].1
    );

    // With an initial state before `@0`, the stub starts left of `t0` and
    // state labels stay strictly left of the stub.
    let with_init = "@startuml\n\
        robust \"Web Browser\" as WB\n\
        WB is Initializing\n\
        @0\n\
        WB is Idle\n\
        @100\n\
        WB is Processing\n\
        @enduml\n";
    let svg = crate::render(with_init).unwrap();
    let (stub_x, _) = polyline_first_point(&svg);
    for state in ["Initializing", "Idle", "Processing"] {
        let found = tspan_x_y(&svg, state);
        assert_eq!(found.len(), 1, "{state}: {found:?}");
        let (x, _, w) = found[0];
        assert!(
            x + w <= stub_x - 4.0,
            "{state} ({x} + {w}) must stay left of the initial stub ({stub_x})"
        );
    }
}

/// REQ-165: close event instants (such as `@25` and `@26`, where a highlight
/// zone begins) must both appear on the time axis instead of being dropped by
/// the overlap filter, both without and with an explicit `scale`.
#[test]
fn close_axis_ticks_are_not_dropped() {
    let src = "@startuml\n\
        robust \"Bun\" as B\n\
        robust \"Sausage\" as S\n\
        @0\n\
        B is Cold\n\
        S is Raw\n\
        @25\n\
        S is Ready\n\
        @26\n\
        B is Open\n\
        S is Placed\n\
        @28\n\
        B is Eaten\n\
        highlight 26 to 28 #LightBlue : Bun!\n\
        @enduml\n";
    let svg = crate::render(src).unwrap();
    for tick in [">0</tspan>", ">25</tspan>", ">26</tspan>", ">28</tspan>"] {
        assert!(svg.contains(tick), "missing tick {tick} in:\n{svg}");
    }

    // Even under a tight manual scale, close ticks stagger onto a second row
    // instead of disappearing.
    let tight = "@startuml\n\
        manual time-axis\n\
        scale 10 as 40 pixels\n\
        robust \"Sausage\" as S\n\
        @0\n\
        S is Raw\n\
        @25\n\
        S is Ready\n\
        @26\n\
        S is Placed\n\
        @30\n\
        S is Done\n\
        @enduml\n";
    let svg = crate::render(tight).unwrap();
    for tick in [">0</tspan>", ">25</tspan>", ">26</tspan>", ">30</tspan>"] {
        assert!(
            svg.contains(tick),
            "missing staggered tick {tick} in:\n{svg}"
        );
    }
}

/// REQ-166: a highlight zone's caption stays inside its zone horizontally,
/// widening the axis when unscaled and wrapping (or trimming) under an
/// explicit `scale`.
#[test]
fn highlight_caption_stays_within_its_zone() {
    let rect_bounds = |svg: &str, fill: &str| -> (f32, f32) {
        let lower = svg.to_ascii_lowercase();
        let needle = format!("fill=\"{}\"", fill.to_ascii_lowercase());
        let at = lower.find(&needle).unwrap();
        let open = svg[..at].rfind("<rect ").unwrap();
        let end = svg[open..].find('>').unwrap() + open;
        let tag = &svg[open..end];
        let x = svg_attr(tag, "x");
        let w = svg_attr(tag, "width");
        (x, x + w)
    };
    let tspan_bounds = |svg: &str, text: &str| -> (f32, f32) {
        let needle = format!(">{text}</tspan>");
        let end = svg.find(&needle).unwrap();
        let open = svg[..end].rfind("<tspan ").unwrap();
        let tag = &svg[open..end];
        let x = svg_attr(tag, "x");
        let w = svg_attr(tag, "textLength");
        (x, x + w)
    };

    // Unscaled: axis widens so "In the bun!" fits inside the highlight zone.
    let unscaled = "@startuml\n\
        concise \"Bun\" as B\n\
        @0\n\
        B is Cold\n\
        @26\n\
        B is Open\n\
        @28\n\
        B is Done\n\
        highlight 26 to 28 #ADD8E6 : In the bun!\n\
        @enduml\n";
    let svg = crate::render(unscaled).unwrap();
    let (zone_l, zone_r) = rect_bounds(&svg, "#ADD8E6");
    let (cap_l, cap_r) = tspan_bounds(&svg, "In the bun!");
    assert!(
        cap_l >= zone_l && cap_r <= zone_r,
        "caption [{cap_l}, {cap_r}] overflows highlight zone [{zone_l}, {zone_r}]"
    );

    // Explicitly scaled: caption wraps so every line stays inside the zone.
    let scaled = "@startuml\n\
        scale 2 as 40 pixels\n\
        concise \"Bun\" as B\n\
        @0\n\
        B is Cold\n\
        @26\n\
        B is Open\n\
        @28\n\
        B is Done\n\
        highlight 26 to 28 #ADD8E6 : In the bun!\n\
        @enduml\n";
    let svg = crate::render(scaled).unwrap();
    let (zone_l, zone_r) = rect_bounds(&svg, "#ADD8E6");
    assert!(
        !svg.contains(">In the bun!</tspan>"),
        "expected wrapped caption under narrow scale:\n{svg}"
    );
    assert!(
        svg.contains("bun!</tspan>"),
        "expected wrapped words:\n{svg}"
    );
    let (cap_l, cap_r) = tspan_bounds(&svg, "bun!");
    assert!(
        cap_l >= zone_l && cap_r <= zone_r,
        "wrapped caption [{cap_l}, {cap_r}] overflows highlight zone [{zone_l}, {zone_r}]"
    );

    // Large font (20 pt) with close ticks 25, 26, 27 and a longer highlight caption.
    let hotdog = "@startuml\n\
        skinparam defaultFontSize 20\n\
        skinparam titleFontSize 24\n\
        robust \"Hot dog\" as H\n\
        robust \"Crowd hype\" as C\n\
        robust \"Clock\" as T\n\
        H has \"Section A\", \"Section B\", \"Section C\", \"Bun\"\n\
        C has Calm, Rising, Loud, Erupts\n\
        T has \"30 s\", \"25 s\", \"20 s\", \"15 s\", \"10 s\", \"5 s\", \"0 s\"\n\
        @0\nH is \"Section A\"\nC is Calm\nT is \"30 s\"\n\
        @5\nT is \"25 s\"\n\
        @8\nH is \"Section B\"\nC is Rising\n\
        @10\nT is \"20 s\"\n\
        @15\nT is \"15 s\"\n\
        @17\nH is \"Section C\"\nC is Loud\n\
        @20\nT is \"10 s\"\n\
        @25\nT is \"5 s\"\n\
        @26\nH is \"Bun\"\n\
        @27\nC is Erupts\n\
        @30\nT is \"0 s\"\n\
        highlight 26 to 30 #Wheat : In the bun!\n\
        @enduml\n";
    let svg = crate::render(hotdog).unwrap();
    for tick in [
        ">0</tspan>",
        ">5</tspan>",
        ">8</tspan>",
        ">10</tspan>",
        ">15</tspan>",
        ">17</tspan>",
        ">20</tspan>",
        ">25</tspan>",
        ">26</tspan>",
        ">27</tspan>",
        ">30</tspan>",
    ] {
        assert!(svg.contains(tick), "missing tick {tick} in hotdog SVG");
    }
    let (zone_l, zone_r) = rect_bounds(&svg, "#f5deb3");
    let (cap_l, cap_r) = tspan_bounds(&svg, "In the bun!");
    assert!(
        cap_l >= zone_l && cap_r <= zone_r,
        "hotdog caption [{cap_l}, {cap_r}] overflows highlight zone [{zone_l}, {zone_r}]"
    );
}

/// REQ-201: a robust state comment sits beside the vertical transition line,
/// never crossing on top of it.
#[test]
fn robust_state_comment_stays_clear_of_vertical_transition_line() {
    let src = "@startuml\n\
        robust \"User\" as U\n\
        @0\n\
        U is Sitting\n\
        @5\n\
        U is Standing : Back at seat\n\
        @10\n\
        U is Walking\n\
        @enduml\n";
    let svg = crate::render(src).unwrap();
    let end = svg.find(">Back at seat</tspan>").unwrap();
    let open = svg[..end].rfind("<tspan ").unwrap();
    let tag = &svg[open..end];
    let text_x = svg_attr(tag, "x");
    // Find the first vertical transition segment inside `<polyline points="..."/>`.
    let poly_start = svg.find("<polyline points=\"").unwrap() + 18;
    let poly_end = svg[poly_start..].find('"').unwrap() + poly_start;
    let pts: Vec<(f32, f32)> = svg[poly_start..poly_end]
        .split_whitespace()
        .map(|p| {
            let (x, y) = p.split_once(',').unwrap();
            (x.parse().unwrap(), y.parse().unwrap())
        })
        .collect();
    let first_tx = pts
        .windows(2)
        .find_map(|w| {
            ((w[0].0 - w[1].0).abs() < 0.1 && (w[0].1 - w[1].1).abs() > 5.0).then_some(w[0].0)
        })
        .unwrap_or_else(|| panic!("expected vertical transition segment in {pts:?}"));
    assert!(
        text_x >= first_tx + 2.0,
        "comment left edge {text_x} should sit right of transition line {first_tx}"
    );
}

/// REQ-165 addendum: `scale 1 as 8 pixels` over 0..70 keeps every tick value,
/// including highlight boundary `12`.
#[test]
fn dense_scaled_axis_keeps_all_ticks_and_highlight_boundary() {
    let src = "@startuml\n\
        robust \"Web\" as W\n\
        scale 1 as 8 pixels\n\
        @0\n\
        W is Idle\n\
        @12\n\
        W is Active\n\
        @70\n\
        W is Done\n\
        highlight 12 to 20 #Gold\n\
        @enduml\n";
    let svg = crate::render(src).unwrap();
    for t in 0..=70 {
        let needle = format!(">{t}</tspan>");
        assert!(
            svg.contains(&needle),
            "missing tick {t} in dense scaled axis"
        );
    }
}

/// REQ-197 addendum: a note on a robust row is refused as an error (PlantUML
/// does not draw it either), not reported as `java-only`.
#[test]
fn note_on_robust_row_is_refused() {
    let src = "@startuml\nrobust \"Web\" as W\n@0\nW is Idle\nnote top of W : hello\n@enduml\n";
    let err = crate::render(src).unwrap_err();
    assert!(err.refused, "expected refused error, got {err:?}");
    assert_eq!(err.line, Some(4));
}

/// REQ-236: `#Color` on `concise` and `rectangle` timing states colors the bar
/// fill, never the label ink, across initial, quoted, unquoted, and
/// simultaneous states.
#[test]
fn concise_and_rectangle_colored_bars_keep_readable_label_ink() {
    let src = "@startuml\n\
        concise \"Regulator\" as R\n\
        rectangle \"Bus\" as B\n\
        R is Init #E8F4FD\n\
        @0\n\
        R is \"Steady\" #E8F4FD\n\
        B is Warm #E8F4FD\n\
        @50\n\
        R is Active #E8F4FD\n\
        B is {Read,Write} #LightGreen\n\
        @100\n\
        R is Done\n\
        @enduml\n";
    let svg = crate::render(src).unwrap();
    assert!(svg.contains("fill=\"#E8F4FD\""), "{svg}");
    assert!(svg.contains("fill=\"#90EE90\""), "{svg}");

    for label in ["Init", "Steady", "Warm", "Active", "Read", "Write", "Done"] {
        let needle = format!(">{label}</tspan>");
        let at = svg
            .find(&needle)
            .unwrap_or_else(|| panic!("missing `{label}` in {svg}"));
        let open = svg[..at].rfind("<tspan").expect("opening tspan");
        let tag = &svg[open..at];
        assert!(
            tag.contains("fill=\"#000000\""),
            "label `{label}` should use dark state ink, got `{tag}`"
        );
        assert!(
            !tag.contains("fill=\"#E8F4FD\"") && !tag.contains("fill=\"#90EE90\""),
            "label `{label}` must not match its bar fill: `{tag}`"
        );
    }

    // Dark `#Color` fills switch label ink to high-contrast white on light pages.
    let dark_fill_src = "@startuml\n\
        concise \"Regulator\" as R\n\
        rectangle \"Bus\" as B\n\
        R is Init #112233\n\
        @0\n\
        R is \"Steady\" #000080\n\
        B is {Read,Write} #333333\n\
        @50\n\
        R is Done\n\
        @enduml\n";
    let dark_svg = crate::render(dark_fill_src).unwrap();
    for label in ["Init", "Steady", "Read", "Write"] {
        let needle = format!(">{label}</tspan>");
        let at = dark_svg
            .find(&needle)
            .unwrap_or_else(|| panic!("missing `{label}` in {dark_svg}"));
        let open = dark_svg[..at].rfind("<tspan").expect("opening tspan");
        let tag = &dark_svg[open..at];
        assert!(
            tag.contains("fill=\"#FFFFFF\""),
            "dark-filled bar label `{label}` should use white ink, got `{tag}`"
        );
    }
}

/// `concise` timing rows draw PlantUML hexagons (pointed transitions, open-left
/// initial state, open-right trailing state), while `rectangle` rows stay
/// rectangular.
#[test]
fn concise_draws_hexagons_while_rectangle_stays_rectangular() {
    let src = "@startuml\n\
        concise \"Web User\" as WU\n\
        rectangle \"Server\" as S\n\
        WU is Init\n\
        @0\n\
        WU is Waiting\n\
        S is Ready\n\
        @50\n\
        WU is {?}\n\
        S is Busy\n\
        @100\n\
        WU is Done\n\
        @enduml\n";
    let svg = crate::render(src).unwrap();
    assert!(!svg.contains("NaN") && !svg.contains("inf"), "{svg}");

    // Extract the `concise-WU` and `rectangle-S` groups.
    let group = |id: &str| -> &str {
        let marker = format!("id=\"{id}\"");
        let start = svg.find(&marker).unwrap_or_else(|| panic!("missing {id}"));
        let end = svg[start..].find("</g>").unwrap() + start;
        &svg[start..end]
    };
    let wu = group("concise-WU");
    let srv = group("rectangle-S");

    let poly_vertex_counts: Vec<usize> = wu
        .split("<polygon points=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap().split_whitespace().count())
        .collect();
    // Initial (5-pt open-left), Waiting (6-pt hex), {?} (6-pt hex), Done (5-pt open-right).
    assert_eq!(poly_vertex_counts, [5, 6, 6, 5], "WU polygons: {wu}");
    assert!(
        !wu.contains("<rect "),
        "concise row should draw hexagons, not rects: {wu}"
    );
    assert!(
        srv.contains("<rect ") && !srv.contains("<polygon "),
        "rectangle row must keep rectangular bars: {srv}"
    );

    // Unscaled concise diagrams widen enough so short-span hexagon labels fit whole.
    let wm = crate::render(include_str!(
        "../../../../examples/gallery/washing-machine.puml"
    ))
    .unwrap();
    for state in [
        ">Idle<",
        ">Empty<",
        ">Filling<",
        ">Wash<",
        ">Rinse<",
        ">Spin<",
    ] {
        assert!(wm.contains(state), "washing-machine missing {state}: {wm}");
    }
}

#[test]
fn binary_initial_robust_order_and_vertical_message_labels() {
    let ev = include_str!("../../../../examples/gallery/ev-charging.puml");
    let diagram = timing(ev);
    assert!(!diagram.rows[1].explicit_order);
    let svg = crate::render(ev).unwrap();

    // Binary initial state `K is low` draws a flat waveform from t0 without a "low" box.
    assert!(
        !svg.contains(">low</tspan>"),
        "binary initial state should draw a waveform, not a label box: {svg}"
    );

    // Extract Y coordinate of a text tspan by exact content.
    let y_of = |text: &str| -> f32 {
        let needle = format!(">{text}</tspan>");
        let at = svg
            .find(&needle)
            .unwrap_or_else(|| panic!("missing `{text}`"));
        let open = svg[..at].rfind("<tspan").unwrap();
        let tag = &svg[open..at];
        let y_at = tag.find(" y=\"").unwrap() + 4;
        tag[y_at..y_at + tag[y_at..].find('"').unwrap()]
            .parse()
            .unwrap()
    };

    // Implicit robust order stacks bottom-to-top (matching PlantUML): Offline below Balanced.
    assert!(
        y_of("Offline") > y_of("Balanced"),
        "expected Offline below Balanced: Offline={}, Balanced={}",
        y_of("Offline"),
        y_of("Balanced")
    );

    // Explicit `has` stacks top-to-bottom (matching PlantUML).
    let has_svg = crate::render(
        "@startuml\nrobust \"WB\" as WB\nWB has Idle, Processing, Waiting\n@0\nWB is Idle\n@100\nWB is Waiting\n@enduml\n",
    )
    .unwrap();
    let y_in = |doc: &str, text: &str| -> f32 {
        let needle = format!(">{text}</tspan>");
        let at = doc.find(&needle).unwrap();
        let open = doc[..at].rfind("<tspan").unwrap();
        let tag = &doc[open..at];
        let y_at = tag.find(" y=\"").unwrap() + 4;
        tag[y_at..y_at + tag[y_at..].find('"').unwrap()]
            .parse()
            .unwrap()
    };
    assert!(
        y_in(&has_svg, "Idle") < y_in(&has_svg, "Waiting"),
        "explicit `has` should place Idle above Waiting"
    );

    // Vertical message labels sit left-aligned beside their arrow shaft, not centered on it.
    for msg in ["plug in", "close", "80% SoC"] {
        let needle = format!(">{msg}</tspan>");
        let at = svg.find(&needle).unwrap();
        let open = svg[..at].rfind("<text ").unwrap();
        assert!(
            !svg[open..at].contains("text-anchor=\"middle\""),
            "vertical message `{msg}` should sit beside its arrow, not centered on it"
        );
    }
}
