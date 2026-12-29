use super::route::hop_wires;
use super::*;

fn drawn(body: &str) -> Result<String, Declined> {
    crate::render(&format!("@startflow\n{body}\n@endflow\n"))
}

#[test]
fn a_chain_draws_the_blocks_the_ports_and_a_wire() {
    let svg = drawn(
        "title Charge control\n\
         block Limit {\n\
         in voltage\n\
         out limited\n\
         }\n\
         voltage -> Limit.voltage\n\
         Limit.limited -> current : limited\n",
    )
    .unwrap();
    for word in ["Charge control", "Limit", "voltage", "limited", "current"] {
        assert!(
            svg.contains(&format!(">{word}<")),
            "{word} missing in {svg}"
        );
    }
    assert!(svg.contains("<polyline"), "{svg}");
    assert!(svg.contains("<polygon"), "{svg}");
}

#[test]
fn one_output_fans_out_to_four_blocks() {
    let svg = drawn(
        "block Source {\n\
         out cmd\n\
         }\n\
         block Alpha {\n\
         in cmd\n\
         }\n\
         block Beta {\n\
         in cmd\n\
         }\n\
         block Gamma {\n\
         in cmd\n\
         }\n\
         block Delta {\n\
         in cmd\n\
         }\n\
         Source.cmd -> Alpha.cmd\n\
         Source.cmd -> Beta.cmd\n\
         Source.cmd -> Gamma.cmd\n\
         Source.cmd -> Delta.cmd\n",
    )
    .unwrap();
    let wires = polylines(&svg);
    assert_eq!(wires.len(), 4, "{svg}");
    let mut spine = None;
    for wire in &wires {
        assert_eq!(wire.len(), 4, "a branch left the gap: {wire:?}");
        assert!(
            (wire[1].0 - wire[2].0).abs() < 0.5,
            "the branch is not vertical: {wire:?}"
        );
        match spine {
            None => spine = Some(wire[1].0),
            Some(x) => assert!((wire[1].0 - x).abs() < 0.5, "spines differ: {wires:?}"),
        }
    }
    let rects = svg_rects(&svg);
    assert_eq!(rects.len(), 5, "{svg}");
    for (i, a) in rects.iter().enumerate() {
        for b in rects.iter().skip(i + 1) {
            let apart = a.0 + a.2 <= b.0 + 0.5
                || b.0 + b.2 <= a.0 + 0.5
                || a.1 + a.3 <= b.1 + 0.5
                || b.1 + b.3 <= a.1 + 0.5;
            assert!(apart, "blocks overlap: {a:?} {b:?}");
        }
    }
    let mut lefts: Vec<f32> = rects.iter().map(|rect| rect.0).collect();
    lefts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    // The source stands alone. The four targets share a left edge.
    assert!(
        (lefts[1] - lefts[4]).abs() < 0.5,
        "targets are not in one column: {lefts:?}"
    );
}

#[test]
fn a_skip_hops_over_the_signals_it_crosses() {
    let body = "\
block Sampler {\n\
out a\n\
out b\n\
out tap\n\
}\n\
block Mid {\n\
in a\n\
in b\n\
out on\n\
}\n\
block Far {\n\
in tap\n\
in on\n\
}\n\
Sampler.a -> Mid.a\n\
Sampler.b -> Mid.b\n\
Mid.on -> Far.on\n\
Sampler.tap -> Far.tap\n";
    assert_skip_hops(&drawn(body).unwrap());
    assert_skip_hops(&drawn(&format!("block Plant {{\n{body}}}\n")).unwrap());
}

fn assert_skip_hops(svg: &str) {
    let wires = polylines(svg);
    assert_eq!(wires.len(), 4, "{svg}");
    let straight = wires.iter().filter(|wire| wire.len() == 2).count();
    assert!(
        straight >= 2,
        "the crossed signals gained a bend: {wires:?}"
    );
    assert!(
        wires.iter().any(|wire| bulges_right(wire)),
        "no wire jumps a crossing: {wires:?}"
    );
}

/// The outer points share the stub's x. The middle stands to the right.
fn bulges_right(wire: &[(f32, f32)]) -> bool {
    for (start, a) in wire.iter().enumerate() {
        for (end_at, b) in wire.iter().enumerate().skip(start + 2) {
            if (a.0 - b.0).abs() >= 0.6 || (a.1 - b.1).abs() <= 2.0 {
                continue;
            }
            if wire[start + 1..end_at].iter().any(|mid| mid.0 > a.0 + 2.0) {
                return true;
            }
        }
    }
    false
}

#[test]
fn a_corner_is_not_a_hop_and_one_crossing_jumps_once() {
    // The vertical ends on the spine. The trunk meets it, so it is a corner.
    let mut fan = vec![
        vec![(0.0, 10.0), (40.0, 10.0), (40.0, 30.0), (80.0, 30.0)],
        vec![(0.0, 10.0), (40.0, 10.0), (40.0, 50.0), (80.0, 50.0)],
    ];
    hop_wires(&mut fan);
    assert_eq!(fan[0].len(), 4, "{:?}", fan[0]);
    assert_eq!(fan[1].len(), 4, "{:?}", fan[1]);

    // Two copies of one signal, and a stub that crosses it.
    let mut skip = vec![
        vec![(0.0, 20.0), (40.0, 20.0)],
        vec![(0.0, 20.0), (40.0, 20.0)],
        vec![(0.0, 40.0), (12.0, 40.0), (12.0, 0.0), (80.0, 0.0)],
    ];
    hop_wires(&mut skip);
    assert_eq!(skip[0].len(), 2, "{:?}", skip[0]);
    assert_eq!(skip[2].len(), 9, "one jump is five points: {:?}", skip[2]);
    assert!(bulges_right(&skip[2]), "{:?}", skip[2]);
    assert!(
        skip[2]
            .iter()
            .any(|point| (point.0 - 16.0).abs() < 0.1 && (point.1 - 20.0).abs() < 0.1),
        "the jump does not clear the signal: {:?}",
        skip[2]
    );
}

#[test]
fn a_fork_a_loop_and_a_way_back_draw() {
    drawn(
        "block A {\n\
         out x\n\
         }\n\
         block B {\n\
         in x\n\
         }\n\
         block C {\n\
         in x\n\
         }\n\
         A.x -> B.x\n\
         A.x -> C.x\n",
    )
    .unwrap();
    drawn(
        "block A {\n\
         in x\n\
         out y\n\
         }\n\
         A.y -> A.x\n",
    )
    .unwrap();
    drawn(
        "block A {\n\
         in x\n\
         out y\n\
         }\n\
         block B {\n\
         in y\n\
         out x\n\
         }\n\
         A.y -> B.y\n\
         B.x -> A.x\n",
    )
    .unwrap();
}

#[test]
fn a_title_alone_draws_and_a_theme_pack_does_not_decline() {
    let svg = drawn("title Only\n").unwrap();
    assert!(svg.contains(">Only<"), "{svg}");
    let svg = drawn(
        "skinparam backgroundColor #121212\n\
         skinparam defaultFontColor white\n\
         skinparam RectangleBackgroundColor #222222\n\
         skinparam RectangleBorderColor #E68E0D\n\
         skinparam ParticipantBackgroundColor red\n\
         skinparam ArrowColor #E68E0D\n\
         block Limit {\n\
         in voltage\n\
         out limited\n\
         }\n\
         voltage -> Limit.voltage\n\
         Limit.limited -> limited\n",
    )
    .unwrap();
    assert!(svg.contains(">Limit<"), "{svg}");
    assert!(svg.contains("#121212"), "{svg}");
    assert!(svg.contains("#222222"), "{svg}");
    assert!(svg.contains("#E68E0D"), "{svg}");
    assert!(!svg.contains("#FF0000"), "{svg}");
}

#[test]
fn a_level_wire_keeps_its_label_between_the_blocks() {
    let svg = drawn(
        "block Limit {\n\
         out a\n\
         }\n\
         block Measure {\n\
         in b\n\
         }\n\
         Limit.a -> Measure.b : named\n",
    )
    .unwrap();
    let mut boxes = Vec::new();
    let mut rest = svg.as_str();
    while let Some(at) = rest.find("<rect ") {
        rest = &rest[at..];
        boxes.push((attr(rest, "x"), attr(rest, "width")));
        rest = &rest["<rect ".len()..];
    }
    assert_eq!(boxes.len(), 2, "{svg}");
    let gap_left = boxes[0].0 + boxes[0].1;
    let gap_right = boxes[1].0;
    let at = svg.find(">named<").expect("label");
    let tspan = svg[..at].rfind("<tspan").expect("tspan");
    let piece = &svg[tspan..at];
    let x = attr(piece, "x");
    let width = attr(piece, "textLength");
    assert!(
        x > gap_left && x + width < gap_right,
        "label {x}..{} is outside {gap_left}..{gap_right}",
        x + width
    );
}

#[test]
fn a_straight_run_is_one_span_for_the_label() {
    let span = longest_horizontal(&[(0.0, 10.0), (30.0, 10.0), (50.0, 10.0)]);
    assert_eq!(span, Some(((0.0, 10.0), (50.0, 10.0))));
}

#[test]
fn a_wire_back_stays_below_the_title() {
    let svg = drawn(
        "title Back\n\
         block A {\n\
         in x\n\
         out y\n\
         }\n\
         block B {\n\
         in y\n\
         out x\n\
         }\n\
         A.y -> B.y\n\
         B.x -> A.x\n",
    )
    .unwrap();
    let title = svg.find(">Back<").expect("title");
    let title_y = attr(&svg[svg[..title].rfind("<tspan").unwrap()..title], "y");
    let wire_y = polyline_min_y(&svg);
    assert!(
        wire_y > title_y,
        "wire at {wire_y} crosses the title at {title_y}: {svg}"
    );
}

#[test]
fn a_subsystem_draws_its_blocks_inside() {
    let svg = drawn(
        "block Charger {\n\
         in voltage\n\
         out current\n\
         block Limit {\n\
         in voltage\n\
         out limited\n\
         }\n\
         voltage -> Limit.voltage\n\
         Limit.limited -> current : limited\n\
         }\n\
         voltage -> Charger.voltage\n\
         Charger.current -> current\n",
    )
    .unwrap();
    for word in ["Charger", "Limit", "voltage", "limited", "current"] {
        assert!(
            svg.contains(&format!(">{word}<")),
            "{word} missing in {svg}"
        );
    }
    assert!(svg.matches("<rect ").count() >= 2, "{svg}");
}

#[test]
fn frame_port_names_sit_between_the_wires() {
    let svg = drawn(
        "block Box {\n\
         in ready\n\
         in voltage\n\
         block Pass {\n\
         in ready\n\
         in voltage\n\
         out kept\n\
         }\n\
         ready -> Pass.ready\n\
         voltage -> Pass.voltage\n\
         Pass.kept -> kept\n\
         }\n",
    )
    .unwrap();
    let labels = port_labels(&svg, &["ready", "voltage"]);
    assert_eq!(labels.len(), 2, "{svg}");
    let wires = horizontal_wires(&svg);
    for label in &labels {
        for wire in &wires {
            let crosses = wire.y > label.top && wire.y < label.bottom;
            let over = wire.x0 < label.right && wire.x1 > label.left;
            assert!(
                !(crosses && over),
                "{} is crossed at {}: {svg}",
                label.name,
                wire.y
            );
        }
    }
    let mut tops: Vec<f32> = labels.iter().map(|l| l.top).collect();
    tops.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mut bottoms: Vec<f32> = labels.iter().map(|l| l.bottom).collect();
    bottoms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert!(
        bottoms[0] < tops[1],
        "port names overlap: {bottoms:?} {tops:?}"
    );
}

#[test]
fn parallel_signals_run_level_and_evenly() {
    let svg = drawn(
        "block Source {\n\
         out a\n\
         out b\n\
         out c\n\
         }\n\
         block Sink {\n\
         in a\n\
         in b\n\
         in c\n\
         }\n\
         Source.a -> Sink.a\n\
         Source.b -> Sink.b\n\
         Source.c -> Sink.c\n",
    )
    .unwrap();
    let wires = polylines(&svg);
    assert_eq!(wires.len(), 3, "{svg}");
    let mut ys = Vec::new();
    for wire in &wires {
        assert_eq!(wire.len(), 2, "a parallel signal steps: {wire:?}");
        assert!((wire[0].1 - wire[1].1).abs() < 0.5, "{wire:?}");
        ys.push(wire[0].1);
    }
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let gap = ys[1] - ys[0];
    assert!((ys[2] - ys[1] - gap).abs() < 0.5, "gaps {ys:?}");
    assert!(gap > 10.0, "gap {gap}");
}

#[test]
fn a_frame_keeps_its_signals_level() {
    let svg = drawn(
        "block Box {\n\
         in a\n\
         in b\n\
         out c\n\
         out d\n\
         block Mid {\n\
         in a\n\
         in b\n\
         out c\n\
         out d\n\
         }\n\
         a -> Mid.a\n\
         b -> Mid.b\n\
         Mid.c -> c\n\
         Mid.d -> d\n\
         }\n\
         a -> Box.a\n\
         b -> Box.b\n\
         Box.c -> c\n\
         Box.d -> d\n",
    )
    .unwrap();
    let wires = polylines(&svg);
    assert_eq!(wires.len(), 8, "{svg}");
    for wire in &wires {
        assert_eq!(wire.len(), 2, "a frame signal steps: {wire:?} in {svg}");
        assert!((wire[0].1 - wire[1].1).abs() < 0.5, "not level: {wire:?}");
    }
}

#[test]
fn boundary_signals_share_one_length() {
    let svg = drawn(
        "in v_bus\n\
         in run\n\
         out fault\n\
         out temp_o\n\
         block Sampler {\n\
         in v_bus\n\
         in run\n\
         out fault\n\
         out temp_o\n\
         }\n\
         v_bus -> Sampler.v_bus\n\
         run -> Sampler.run\n\
         Sampler.fault -> fault\n\
         Sampler.temp_o -> temp_o\n",
    )
    .unwrap();
    let mut wires = polylines(&svg);
    assert_eq!(wires.len(), 4, "{svg}");
    for wire in &wires {
        assert_eq!(wire.len(), 2, "{wire:?}");
        assert!((wire[0].1 - wire[1].1).abs() < 0.5, "{wire:?}");
    }
    wires.sort_by(|a, b| a[0].0.partial_cmp(&b[0].0).unwrap());
    let incoming = &wires[..2];
    let outgoing = &wires[2..];
    assert!(
        (incoming[0][0].0 - incoming[1][0].0).abs() < 0.5,
        "input dots differ: {incoming:?}"
    );
    let in_len = (incoming[0][1].0 - incoming[0][0].0).abs();
    assert!(
        (in_len - (incoming[1][1].0 - incoming[1][0].0).abs()).abs() < 0.5,
        "input lengths differ: {incoming:?}"
    );
    assert!(
        (outgoing[0][1].0 - outgoing[1][1].0).abs() < 0.5,
        "output dots differ: {outgoing:?}"
    );
    let out_len = (outgoing[0][1].0 - outgoing[0][0].0).abs();
    assert!(
        (out_len - (outgoing[1][1].0 - outgoing[1][0].0).abs()).abs() < 0.5,
        "output lengths differ: {outgoing:?}"
    );
}

#[test]
fn a_frame_name_clears_the_wire_above_and_below() {
    let svg = drawn(
        "block Box {\n\
         in v_y\n\
         in q_g\n\
         block Mid {\n\
         in v_y\n\
         in q_g\n\
         }\n\
         v_y -> Mid.v_y\n\
         q_g -> Mid.q_g\n\
         }\n",
    )
    .unwrap();
    let mut labels = port_labels(&svg, &["v_y", "q_g"]);
    labels.sort_by(|a, b| a.top.partial_cmp(&b.top).unwrap());
    let wires = horizontal_wires(&svg);
    for label in &labels {
        let under = wires
            .iter()
            .filter(|wire| overlaps(label, wire) && wire.y + 0.1 >= label.bottom)
            .map(|wire| wire.y)
            .fold(f32::INFINITY, f32::min);
        assert!(
            under - label.bottom >= NAME_LIFT - 0.6,
            "{} sits on its wire: bottom {} wire {under}",
            label.name,
            label.bottom
        );
    }
    let lower = &labels[1];
    let over = wires
        .iter()
        .filter(|wire| overlaps(lower, wire) && wire.y <= lower.top + 0.1)
        .map(|wire| wire.y)
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(
        lower.top - over >= PORT_CLEAR - 0.6,
        "the lower name meets the wire above it: top {} wire {over}",
        lower.top
    );
}

struct PortLabel {
    name: &'static str,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

struct HWire {
    x0: f32,
    x1: f32,
    y: f32,
}

fn overlaps(label: &PortLabel, wire: &HWire) -> bool {
    wire.x0 < label.right && wire.x1 > label.left
}

/// The leftmost label of each name: the frame's, not the inner block's.
fn port_labels(svg: &str, names: &[&'static str]) -> Vec<PortLabel> {
    let mut found = Vec::new();
    for name in names {
        let needle = format!(">{name}<");
        let mut rest = svg;
        let mut best: Option<PortLabel> = None;
        while let Some(at) = rest.find(&needle) {
            let head = &rest[..at];
            let tspan = head.rfind("<tspan").expect("tspan");
            let piece = &head[tspan..];
            let left = attr(piece, "x");
            let size = attr(piece, "font-size");
            let baseline = attr(piece, "y");
            let width = attr(piece, "textLength");
            // The same shares `text::block` uses for the logical font.
            let top = baseline - size * 0.928;
            let label = PortLabel {
                name,
                left,
                right: left + width,
                top,
                bottom: top + size * 1.164,
            };
            best = Some(match best {
                Some(prev) if prev.left <= label.left => prev,
                _ => label,
            });
            rest = &rest[at + needle.len()..];
        }
        found.push(best.expect("label"));
    }
    found
}

fn polylines(svg: &str) -> Vec<Vec<(f32, f32)>> {
    let mut wires = Vec::new();
    let mut rest = svg;
    while let Some(at) = rest.find("<polyline ") {
        rest = &rest[at..];
        let at = rest.find("points=\"").expect("polyline points");
        rest = &rest[at + "points=\"".len()..];
        let body = rest.split('"').next().unwrap();
        wires.push(
            body.split_whitespace()
                .filter_map(|pair| {
                    let (x, y) = pair.split_once(',')?;
                    Some((x.parse().ok()?, y.parse().ok()?))
                })
                .collect(),
        );
    }
    wires
}

fn horizontal_wires(svg: &str) -> Vec<HWire> {
    let mut wires = Vec::new();
    let mut rest = svg;
    while let Some(at) = rest.find("points=\"") {
        rest = &rest[at + "points=\"".len()..];
        let body = rest.split('"').next().unwrap();
        let points: Vec<(f32, f32)> = body
            .split_whitespace()
            .filter_map(|pair| {
                let (x, y) = pair.split_once(',')?;
                Some((x.parse().ok()?, y.parse().ok()?))
            })
            .collect();
        for pair in points.windows(2) {
            if (pair[0].1 - pair[1].1).abs() < 0.2 {
                wires.push(HWire {
                    x0: pair[0].0.min(pair[1].0),
                    x1: pair[0].0.max(pair[1].0),
                    y: pair[0].1,
                });
            }
        }
    }
    wires
}

#[test]
fn a_pass_through_and_a_nested_subsystem_draw() {
    drawn(
        "block Pass {\n\
         in a\n\
         out b\n\
         a -> b\n\
         }\n",
    )
    .unwrap();
    let svg = drawn(
        "block Outer {\n\
         block Inner {\n\
         block Leaf {\n\
         out x\n\
         }\n\
         Leaf.x -> x\n\
         }\n\
         }\n",
    )
    .unwrap();
    for word in ["Outer", "Inner", "Leaf"] {
        assert!(
            svg.contains(&format!(">{word}<")),
            "{word} missing in {svg}"
        );
    }
}

fn polyline_min_y(svg: &str) -> f32 {
    let mut min = f32::INFINITY;
    let mut rest = svg;
    while let Some(at) = rest.find("points=\"") {
        rest = &rest[at + "points=\"".len()..];
        let body = rest.split('"').next().unwrap();
        for pair in body.split_whitespace() {
            if let Some((_, y)) = pair.split_once(',')
                && let Ok(y) = y.parse::<f32>()
            {
                min = min.min(y);
            }
        }
    }
    min
}

fn svg_rects(svg: &str) -> Vec<(f32, f32, f32, f32)> {
    let mut rects = Vec::new();
    let mut rest = svg;
    while let Some(at) = rest.find("<rect ") {
        rest = &rest[at..];
        let end = rest.find('>').unwrap();
        let tag = &rest[..end];
        rects.push((
            attr(tag, "x"),
            attr(tag, "y"),
            attr(tag, "width"),
            attr(tag, "height"),
        ));
        rest = &rest[end..];
    }
    rects
}

fn attr(svg: &str, key: &str) -> f32 {
    let key = format!("{key}=\"");
    let at = svg.find(&key).unwrap_or_else(|| panic!("{key} in {svg}"));
    svg[at + key.len()..]
        .split('"')
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn named_polylines(svg: &str) -> Vec<(String, Vec<(f32, f32)>)> {
    let mut out = Vec::new();
    let mut rest = svg;
    while let Some(at) = rest.find("<g class=\"link-") {
        rest = &rest[at..];
        let id_start = rest.find("id=\"").map(|i| i + 4);
        let close = rest.find("</g>").unwrap_or(rest.len());
        let group = &rest[..close];
        if let Some(poly_at) = group.find("<polyline ") {
            let id = id_start
                .filter(|&s| s < close)
                .map(|s| group[s..].split('"').next().unwrap_or("").to_owned())
                .unwrap_or_default();
            let sub = &group[poly_at..];
            let pts_at = sub.find("points=\"").unwrap() + "points=\"".len();
            let body = sub[pts_at..].split('"').next().unwrap();
            let pts = body
                .split_whitespace()
                .filter_map(|pair| {
                    let (x, y) = pair.split_once(',')?;
                    Some((x.parse().ok()?, y.parse().ok()?))
                })
                .collect();
            out.push((id, pts));
        }
        rest = &rest[close..];
    }
    out
}

fn seg_cuts_rect(a: (f32, f32), b: (f32, f32), (rx, ry, rw, rh): (f32, f32, f32, f32)) -> bool {
    let left = rx + 0.5;
    let right = rx + rw - 0.5;
    let top = ry + 0.5;
    let bot = ry + rh - 0.5;
    if (a.1 - b.1).abs() < 0.25 {
        let y = (a.1 + b.1) * 0.5;
        y > top && y < bot && a.0.max(b.0) > left && a.0.min(b.0) < right
    } else if (a.0 - b.0).abs() < 0.25 {
        let x = (a.0 + b.0) * 0.5;
        x > left && x < right && a.1.max(b.1) > top && a.1.min(b.1) < bot
    } else {
        false
    }
}

fn segs_cross(a: (f32, f32), b: (f32, f32), c: (f32, f32), d: (f32, f32)) -> bool {
    let h1 = (a.1 - b.1).abs() < 0.25;
    let v1 = (a.0 - b.0).abs() < 0.25;
    let h2 = (c.1 - d.1).abs() < 0.25;
    let v2 = (c.0 - d.0).abs() < 0.25;
    if h1 && v2 {
        c.0 > a.0.min(b.0) + 0.5
            && c.0 < a.0.max(b.0) - 0.5
            && a.1 > c.1.min(d.1) + 0.5
            && a.1 < c.1.max(d.1) - 0.5
    } else if v1 && h2 {
        a.0 > c.0.min(d.0) + 0.5
            && a.0 < c.0.max(d.0) - 0.5
            && c.1 > a.1.min(b.1) + 0.5
            && c.1 < a.1.max(b.1) - 0.5
    } else {
        false
    }
}

#[test]
fn gnc_control_loop_avoids_all_blocks_and_target_traj_has_zero_crossings() {
    let body = "\
title GNC Control Loop
left to right direction
in imu_rates
in star_quat
in lidar_alt
in target_traj
out gimbal_cmd
out rcs_pulses
out throttle_pct
out nav_tlm
block EKF \"Extended Kalman Filter\" {
  in imu_rates
  in star_quat
  in lidar_alt
  out state_6dof
}
block Guidance \"Powered Explicit Guidance\" {
  in state_6dof
  in target_traj
  out steer_vec
  out accel_cmd
}
block AttitudePID \"Attitude Control Law\" {
  in state_6dof
  in steer_vec
  out torque_cmd
}
block ThrottleLaw \"Descent Throttle Law\" {
  in accel_cmd
  in lidar_alt
  out thrust_req
}
block Mixer \"Actuator Mixer\" {
  in torque_cmd
  in thrust_req
  out gimbal_cmd
  out rcs_pulses
  out throttle_pct
}
imu_rates -> EKF.imu_rates
star_quat -> EKF.star_quat
lidar_alt -> EKF.lidar_alt
target_traj -> Guidance.target_traj
EKF.state_6dof -> Guidance.state_6dof
EKF.state_6dof -> AttitudePID.state_6dof
EKF.state_6dof -> nav_tlm
Guidance.steer_vec -> AttitudePID.steer_vec
Guidance.accel_cmd -> ThrottleLaw.accel_cmd
lidar_alt -> ThrottleLaw.lidar_alt
AttitudePID.torque_cmd -> Mixer.torque_cmd
ThrottleLaw.thrust_req -> Mixer.thrust_req
Mixer.gimbal_cmd -> gimbal_cmd
Mixer.rcs_pulses -> rcs_pulses
Mixer.throttle_pct -> throttle_pct
";
    let svg = drawn(body).unwrap();
    let rects = svg_rects(&svg);
    assert_eq!(rects.len(), 5, "expected 5 block rects: {svg}");
    let wires = named_polylines(&svg);
    assert_eq!(wires.len(), 15, "expected 15 wires: {svg}");
    for (id, pts) in &wires {
        for seg in pts.windows(2) {
            for &rect in &rects {
                assert!(
                    !seg_cuts_rect(seg[0], seg[1], rect),
                    "wire {id} segment {:?}->{:?} cuts block rect {rect:?}",
                    seg[0],
                    seg[1]
                );
            }
        }
    }
    let (_, target_pts) = wires
        .iter()
        .find(|(id, _)| id.contains("target_traj"))
        .expect("target_traj wire");
    for (other_id, other_pts) in &wires {
        if other_id.contains("target_traj") {
            continue;
        }
        for s1 in target_pts.windows(2) {
            for s2 in other_pts.windows(2) {
                assert!(
                    !segs_cross(s1[0], s1[1], s2[0], s2[1]),
                    "target_traj crosses {other_id}: {:?}->{:?} vs {:?}->{:?}",
                    s1[0],
                    s1[1],
                    s2[0],
                    s2[1]
                );
            }
        }
    }
}
