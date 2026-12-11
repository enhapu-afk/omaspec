use super::*;

fn node(w: f32, h: f32) -> Node {
    Node {
        width: w,
        height: h,
        before: 0.0,
        loop_extra: 0.0,
        overhang_before: 0.0,
        overhang_after: 0.0,
        ahead: 0.0,
        behind: 0.0,
        flat: true,
        round: false,
        shares: false,
        short: None,
    }
}

pub(super) fn edge(from: usize, to: usize) -> Edge {
    Edge {
        ends: [0.0; 2],
        from,
        to,
        label_width: 0.0,
        label_height: 0.0,
        hidden: false,
        apart: false,
        marked: false,
        mark: 0,
        arrival: 0,
        departure: 0,
        label_before: None,
        level: None,
        tree: None,
        ranks: 1,
    }
}

#[test]
fn a_line_within_a_rank_runs_straight_between_two_boxes_side_by_side() {
    let nodes = [
        node(80.0, 40.0),
        node(60.0, 70.0),
        node(50.0, 30.0),
        node(90.0, 40.0),
    ];
    let level = |from, to, after| Edge {
        level: Some(after),
        label_width: 120.0,
        label_height: 14.0,
        ..edge(from, to)
    };
    // 0 over 3; 1 right of 0 and 2 left of it, written follower first.
    let edges = [edge(0, 3), level(0, 1, true), level(2, 0, true)];
    for direction in [Direction::Down, Direction::Right] {
        let laid = layout(&nodes, &edges, direction);
        assert!(laid.unheld.is_empty());
        // Across the flow and along it, whichever way it runs.
        let turn = |r: Rect| match direction {
            Direction::Down => (r.x, r.y, r.w, r.h),
            Direction::Right => (r.y, r.x, r.h, r.w),
        };
        let [a, b, c, below] = [0, 1, 2, 3].map(|i| turn(laid.nodes[i]));
        assert!(
            c.0 + c.2 <= a.0 && a.0 + a.2 <= b.0,
            "{direction:?}: c, a, b"
        );
        assert!(below.1 >= a.1 + a.3, "{direction:?}: the rank after");
        // Room for the label and the heads between the two.
        let label = match direction {
            Direction::Down => 120.0,
            Direction::Right => 14.0,
        };
        assert!(
            b.0 - (a.0 + a.2) >= label + 2.0 * LEVEL_END - 0.5,
            "{direction:?}: {a:?} {b:?}"
        );
        let route = &laid.routes[1];
        let ends: Vec<(f32, f32)> = route
            .points
            .iter()
            .map(|&(x, y)| match direction {
                Direction::Down => (x, y),
                Direction::Right => (y, x),
            })
            .collect();
        assert_eq!(ends.len(), 2, "{direction:?}: straight");
        assert!((ends[0].0 - (a.0 + a.2)).abs() < 0.5 && (ends[1].0 - b.0).abs() < 0.5);
        assert!((ends[0].1 - ends[1].1).abs() < 0.01, "{direction:?}: level");
        assert!(ends[0].1 > a.1.max(b.1) && ends[0].1 < (a.1 + a.3).min(b.1 + b.3));
        assert!(
            !laid
                .nodes
                .iter()
                .enumerate()
                .any(|(i, &x)| { laid.nodes[i + 1..].iter().any(|&y| overlaps(x, y)) })
        );
    }
}

#[test]
fn lines_within_a_rank_written_twice_back_or_past_a_box_are_all_drawn() {
    let nodes = [node(80.0, 60.0), node(60.0, 60.0), node(70.0, 60.0)];
    let level = |from, to, after| Edge {
        level: Some(after),
        label_width: 30.0,
        label_height: 14.0,
        ..edge(from, to)
    };
    // There, back, on, and from the first past the second.
    let edges = [
        level(0, 1, true),
        level(1, 0, false),
        level(1, 2, true),
        level(0, 2, true),
    ];
    let laid = layout(&nodes, &edges, Direction::Down);
    let [a, b, c] = [0, 1, 2].map(|i| laid.nodes[i]);
    assert!(a.right() <= b.x && b.right() <= c.x, "a b c");
    assert!(laid.routes.iter().all(|route| route.points.len() >= 2));
    // The two between a and b lie side by side, a label on either side.
    let (there, back) = (&laid.routes[0], &laid.routes[1]);
    assert!((there.points[0].1 - back.points[0].1).abs() >= LEVEL_STEP - 0.5);
    assert!(there.label_at.1 < there.points[0].1 && back.label_at.1 > back.points[0].1);
    // Past b the line runs over it, and its label over that run.
    let far = &laid.routes[3];
    assert_eq!(far.points.len(), 4);
    let over = far.points[1].1;
    assert!(over < b.y && (over - far.points[2].1).abs() < 0.01);
    assert!(far.label_at.1 + far.label_height <= over);
    // A label of one line is not on a box or on another label.
    let labels: Vec<Rect> = laid
        .routes
        .iter()
        .map(|route| Rect {
            x: route.label_at.0,
            y: route.label_at.1,
            w: route.label_width,
            h: route.label_height,
        })
        .collect();
    for (i, &label) in labels.iter().enumerate() {
        assert!(!laid.nodes.iter().any(|&node| overlaps(label, node)), "{i}");
        assert!(
            !labels[i + 1..].iter().any(|&other| overlaps(label, other)),
            "{i}"
        );
    }
}

#[test]
fn a_line_within_a_rank_keeps_out_of_a_note_s_room_and_room_for_its_marks() {
    // The first box keeps room after it: a note stands there.
    let mut nodes = [node(80.0, 40.0), node(60.0, 40.0)];
    nodes[0].loop_extra = 90.0;
    let level = Edge {
        level: Some(true),
        ..edge(0, 1)
    };
    let laid = layout(&nodes, &[level], Direction::Down);
    assert!(
        laid.nodes[1].y >= laid.nodes[0].bottom(),
        "a line like any other"
    );
    // Multiplicities at its ends ask for more room between the two.
    let nodes = [node(80.0, 40.0), node(60.0, 40.0)];
    let gap = |marked| {
        let laid = layout(&nodes, &[Edge { marked, ..level }], Direction::Down);
        laid.nodes[1].x - laid.nodes[0].right()
    };
    assert!(gap(true) > gap(false));
    assert!(gap(true) >= 2.0 * (LEVEL_END + LEVEL_MARK) - 0.5);
    // A hidden one is no line of the picture.
    let hidden = Edge {
        hidden: true,
        ..level
    };
    assert!(
        layout(&nodes, &[hidden], Direction::Down).routes[0]
            .points
            .is_empty()
    );
}

#[test]
fn a_line_within_a_rank_between_boxes_another_line_joins_is_a_line_like_any() {
    let nodes = [node(80.0, 40.0), node(60.0, 40.0)];
    let edges = [
        edge(0, 1),
        Edge {
            level: Some(true),
            ..edge(0, 1)
        },
    ];
    let laid = layout(&nodes, &edges, Direction::Down);
    assert!(
        laid.nodes[1].y >= laid.nodes[0].bottom(),
        "one under the other"
    );
    assert!(laid.routes.iter().all(|route| route.points.len() >= 2));
}

/// Lines within a rank that point against each other (a toggle,
/// `a -> b` and `b -> a`) both run within it; the second's hold is not
/// kept, so its label stands at the middle of its own line, not in
/// room on the far side of its box. Past a box between them, the
/// lines between the same two take turns over the boxes and under.
#[test]
fn lines_within_a_rank_against_each_other_keep_their_labels_and_ways() {
    let labelled = |from, to| Edge {
        level: Some(true),
        label_width: 30.0,
        label_height: 14.0,
        ..edge(from, to)
    };
    let nodes = [node(80.0, 40.0), node(60.0, 40.0)];
    let laid = layout(&nodes, &[labelled(0, 1), labelled(1, 0)], Direction::Down);
    let (a, b) = (laid.nodes[0], laid.nodes[1]);
    assert!(b.x > a.right() && (a.y - b.y).abs() < 0.5, "side by side");
    for route in &laid.routes {
        let middle = route.label_at.0 + route.label_width / 2.0;
        assert!(middle > a.right() && middle < b.x, "{:?}", route.label_at);
    }
    // The room between the two is that of the wider label, the one of
    // the line that does not hold too.
    let wide = Edge {
        label_width: 200.0,
        ..labelled(1, 0)
    };
    let laid = layout(&nodes, &[labelled(0, 1), wide], Direction::Down);
    let (a, b) = (laid.nodes[0], laid.nodes[1]);
    for route in &laid.routes {
        let (x, w) = (route.label_at.0, route.label_width);
        assert!(
            x >= a.right() && x + w <= b.x,
            "{x} {w} between {a:?} {b:?}"
        );
    }
    // Four lines past a box between, a box under each of the three:
    // two lanes over, two under, a label and room apart, clear of the
    // boxes under them.
    let nodes = [
        node(40.0, 30.0),
        node(40.0, 30.0),
        node(40.0, 30.0),
        node(60.0, 40.0),
        node(60.0, 40.0),
        node(60.0, 40.0),
    ];
    let edges = [
        labelled(0, 1),
        labelled(1, 2),
        labelled(0, 2),
        labelled(2, 0),
        labelled(0, 2),
        labelled(2, 0),
        edge(0, 3),
        edge(1, 4),
        edge(2, 5),
    ];
    let laid = layout(&nodes, &edges, Direction::Down);
    let row = &laid.nodes[..3];
    let top = row.iter().map(|r| r.y).fold(f32::INFINITY, f32::min);
    let bottom = row.iter().map(|r| r.bottom()).fold(0.0, f32::max);
    let next = laid.nodes[3..]
        .iter()
        .map(|r| r.y)
        .fold(f32::INFINITY, f32::min);
    let run = |at: usize| laid.routes[at].points[1].1;
    assert!(
        run(4) < run(2) && run(2) < top,
        "over: {} {}",
        run(2),
        run(4)
    );
    assert!(
        run(5) > run(3) && run(3) > bottom,
        "under: {} {}",
        run(3),
        run(5)
    );
    assert!(
        run(2) - run(4) >= 14.0 + LEVEL_LABEL,
        "{} {}",
        run(2),
        run(4)
    );
    // The lanes of a side end a head and room apart on their boxes,
    // narrow ones too, and off their middles.
    let end = |at: usize| laid.routes[at].points.last().unwrap().0;
    assert!(
        (end(4) - end(2)).abs() >= LEVEL_NEST - 0.5,
        "{} {}",
        end(2),
        end(4)
    );
    for (at, (route, edge)) in laid.routes.iter().zip(&edges).enumerate().take(6).skip(2) {
        let ends = [route.points[0].0, route.points.last().unwrap().0];
        for (x, node) in ends.into_iter().zip([edge.from, edge.to]) {
            let middle = laid.nodes[node].x + laid.nodes[node].w / 2.0;
            assert!(
                (x - middle).abs() >= LEVEL_CORNER - 0.5,
                "{at}: {x} by {middle}"
            );
        }
    }
    let label = |at: usize| {
        let route = &laid.routes[at];
        Rect {
            x: route.label_at.0,
            y: route.label_at.1,
            w: route.label_width,
            h: route.label_height,
        }
    };
    assert!(label(5).bottom() <= next, "{:?} over {next}", label(5));
    for at in 2..6 {
        assert!(
            !laid.nodes.iter().any(|&node| overlaps(label(at), node)),
            "{at}"
        );
        for other in 2..6 {
            assert!(
                at == other || !overlaps(label(at), label(other)),
                "{at} {other}"
            );
        }
    }
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.right() - 0.5
        && b.x < a.right() - 0.5
        && a.y < b.bottom() - 0.5
        && b.y < a.bottom() - 0.5
}

#[test]
fn a_chain_steps_downward() {
    let nodes = [node(40.0, 20.0), node(40.0, 20.0), node(40.0, 20.0)];
    let edges = [edge(0, 1), edge(1, 2)];
    let laid = layout(&nodes, &edges, Direction::Down);
    assert!(laid.nodes[1].y >= laid.nodes[0].bottom() - 0.1);
    assert!(laid.nodes[2].y >= laid.nodes[1].bottom() - 0.1);
    assert!(!overlaps(laid.nodes[0], laid.nodes[1]));
}

#[test]
fn a_fork_shares_a_rank() {
    let nodes = [node(30.0, 20.0), node(30.0, 20.0), node(30.0, 20.0)];
    let edges = [edge(0, 1), edge(0, 2)];
    let laid = layout(&nodes, &edges, Direction::Down);
    assert!((laid.nodes[1].y - laid.nodes[2].y).abs() < 0.1);
    assert!(laid.nodes[1].y >= laid.nodes[0].bottom() - 0.1);
    assert!(laid.nodes[1].x != laid.nodes[2].x);
    assert!(!overlaps(laid.nodes[1], laid.nodes[2]));
}

/// As Graphviz draws it: the way back runs between the two boxes,
/// beside the way there, not around the diagram.
#[test]
fn a_back_edge_runs_beside_its_forward_edge() {
    let nodes = [node(40.0, 20.0), node(40.0, 20.0)];
    let edges = [edge(0, 1), edge(1, 0)];
    let laid = layout(&nodes, &edges, Direction::Down);
    let (top, bottom) = (laid.nodes[0], laid.nodes[1]);
    assert!(bottom.y > top.y);
    assert!(!overlaps(top, bottom));
    for route in &laid.routes {
        for &(x, y) in &route.points {
            assert!(x >= top.x && x <= top.right(), "{:?}", route.points);
            assert!(y >= top.bottom() - 0.1 && y <= bottom.y + 0.1);
        }
    }
    // Up into the box it returns to, on a line of its own.
    let back = &laid.routes[1].points;
    let tip = back[back.len() - 1];
    assert!((tip.1 - top.bottom()).abs() < 0.1, "{back:?}");
    assert!((tip.0 - laid.routes[0].points[0].0).abs() >= PORT_STEP - 0.1);
}

/// Found in review (2026-11-30): six lines within a rank between a
/// small box and a tall one ran a few units apart, their heads one
/// wedge: the small box grows until each has its step.
#[test]
fn many_lines_within_a_rank_have_room() {
    let level = Edge {
        level: Some(true),
        ..edge(0, 1)
    };
    let laid = layout(
        &[node(60.0, 30.0), node(60.0, 120.0)],
        &[level; 6],
        Direction::Down,
    );
    assert!(
        laid.nodes[0].h >= 5.0 * LEVEL_STEP + 2.0 * LEVEL_CORNER - 0.01,
        "{:?}",
        laid.nodes[0]
    );
    let mut ys: Vec<f32> = laid.routes.iter().map(|r| r.points[0].1).collect();
    ys.sort_by(f32::total_cmp);
    assert!(
        ys.windows(2).all(|w| w[1] - w[0] >= LEVEL_STEP - 0.01),
        "{ys:?}"
    );
    // With words, their room between them, all on one side.
    let worded = Edge {
        label_width: 20.0,
        label_height: 14.0,
        ..level
    };
    let laid = layout(
        &[node(60.0, 30.0), node(60.0, 30.0)],
        &[worded; 3],
        Direction::Down,
    );
    let mut lines: Vec<(f32, f32)> = laid
        .routes
        .iter()
        .map(|r| (r.points[0].1, r.label_at.1))
        .collect();
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(
        lines.windows(2).all(|w| w[1].0 - w[0].0 >= 14.0),
        "{lines:?}"
    );
    assert!(lines.iter().all(|&(y, words)| words < y), "{lines:?}");
}

/// Found in review (2026-11-30): lines between a package's short side
/// and a box beside it ran in steps where they run straight: they keep
/// straight while half the usual room lies between them.
#[test]
fn lines_within_a_rank_run_straight_while_there_is_room() {
    let tabbed = Node {
        short: Some(Short {
            side: Face::After,
            start: 20.0,
            end: 0.0,
        }),
        ..node(80.0, 80.0)
    };
    let level = Edge {
        level: Some(true),
        ..edge(0, 1)
    };
    let laid = layout(
        &[tabbed, node(80.0, 80.0)],
        &[level, level, level, level],
        Direction::Down,
    );
    let mut ys: Vec<f32> = laid.routes.iter().map(|r| r.points[0].1).collect();
    for route in &laid.routes {
        assert_eq!(route.points.len(), 2, "{:?}", route.points);
    }
    ys.sort_by(f32::total_cmp);
    assert!(
        ys.windows(2)
            .all(|w| w[1] - w[0] >= LEVEL_STEP / 2.0 - 0.01),
        "{ys:?}"
    );
}

/// Found in review (2026-12-01): lines within a rank to a circle ended
/// in the air over it and under it, its box grown for them, and a
/// diamond was drawn stretched: where one end is a figure lines meet
/// in the middle of a side, neither end grows, and they end on its
/// side, where the drawer moves them onto its outline.
#[test]
fn lines_within_a_rank_to_a_circle_meet_it() {
    let circle = Node {
        flat: false,
        ..node(20.0, 20.0)
    };
    let level = Edge {
        level: Some(true),
        ..edge(0, 1)
    };
    let laid = layout(&[node(60.0, 30.0), circle], &[level; 3], Direction::Down);
    assert_eq!((laid.nodes[0].h, laid.nodes[1].h), (30.0, 20.0));
    let circle = laid.nodes[1];
    for route in &laid.routes {
        let end = route.points[route.points.len() - 1];
        assert!(
            end.1 > circle.y && end.1 < circle.bottom(),
            "{:?} {circle:?}",
            route.points
        );
    }
}

/// A side whose outline begins only past its start (a closed
/// package's right side, under its tab) is met there: by the lines
/// that leave it, and by a line within its rank.
#[test]
fn a_short_side_is_met_where_its_outline_is() {
    let tabbed = |side| Node {
        short: Some(Short {
            side,
            start: 30.0,
            end: 0.0,
        }),
        ..node(80.0, 60.0)
    };
    let nodes = [tabbed(Face::Behind), node(60.0, 20.0), node(60.0, 20.0)];
    let laid = layout(&nodes, &[edge(0, 1), edge(0, 2)], Direction::Right);
    let top = laid.nodes[0].y;
    for route in &laid.routes {
        assert!(route.points[0].1 > top + 30.0, "{:?}", route.points);
    }
    let nodes = [tabbed(Face::After), node(60.0, 60.0)];
    let level = Edge {
        level: Some(true),
        ..edge(0, 1)
    };
    let laid = layout(&nodes, &[level], Direction::Down);
    let (a, b) = (laid.nodes[0], laid.nodes[1]);
    assert!(a.x < b.x);
    let (_, y) = laid.routes[0].points[0];
    assert!(y > a.y + 30.0 && y < a.y + a.h, "{y}: {a:?}");
    // Too little left facing a short box: it steps between the
    // middles, near no corner.
    let nodes = [tabbed(Face::After), node(60.0, 30.0)];
    let laid = layout(&nodes, &[level], Direction::Down);
    let (a, b) = (laid.nodes[0], laid.nodes[1]);
    let points = &laid.routes[0].points;
    assert_eq!(points.len(), 4, "{points:?}");
    assert!((points[0].1 - (a.y + 30.0 + (a.h - 30.0) / 2.0)).abs() < 0.5);
    assert!((points[3].1 - (b.y + b.h / 2.0)).abs() < 0.5);
    // Found in review (2026-11-30): two such lines lay one on the
    // other; they keep apart, as far as the sides' corners let them,
    // and do not cross.
    let laid = layout(&nodes, &[level, level], Direction::Down);
    let (one, two) = (&laid.routes[0].points, &laid.routes[1].points);
    assert!((one[0].1 - two[0].1).abs() >= 10.0, "{one:?} {two:?}");
    assert!((one[3].1 - two[3].1).abs() >= 10.0, "{one:?} {two:?}");
    let (upper, lower) = if one[0].1 < two[0].1 {
        (one, two)
    } else {
        (two, one)
    };
    // Rising to the box after, the one below turns later.
    if upper[0].1 > upper[3].1 {
        assert!(lower[1].0 > upper[1].0, "{upper:?} {lower:?}");
    }
    // A loop stays on the part of the side with an outline.
    let laid = layout(&[tabbed(Face::After)], &[edge(0, 0)], Direction::Down);
    let a = laid.nodes[0];
    let top = laid.routes[0]
        .points
        .iter()
        .map(|p| p.1)
        .fold(f32::MAX, f32::min);
    assert!(top > a.y + 30.0, "{:?} on {a:?}", laid.routes[0].points);
}

/// Lines leaving one side spread along it in the order of where they
/// go, and two boxes that overlap across the flow are joined by a
/// straight line.
#[test]
fn lines_share_a_side_and_run_straight_where_boxes_overlap() {
    let nodes = [node(120.0, 20.0), node(60.0, 20.0), node(60.0, 20.0)];
    let edges = [edge(0, 1), edge(0, 2)];
    let laid = layout(&nodes, &edges, Direction::Down);
    let starts: Vec<f32> = laid.routes.iter().map(|r| r.points[0].0).collect();
    let (left, right) = if laid.nodes[1].x < laid.nodes[2].x {
        (starts[0], starts[1])
    } else {
        (starts[1], starts[0])
    };
    assert!(right - left >= PORT_STEP, "{starts:?}");
    for route in &laid.routes {
        assert_eq!(route.points.len(), 2, "{:?}", route.points);
        assert!((route.points[0].0 - route.points[1].0).abs() < 0.01);
    }
}

/// A diamond is met in the middle of its side; a line to it and the
/// one back lie side by side, and a line to another box keeps its
/// order with them.
#[test]
fn a_point_side_keeps_its_lines_in_order() {
    let diamond = Node {
        flat: false,
        round: true,
        shares: false,
        short: None,
        ..node(40.0, 40.0)
    };
    let nodes = [diamond, node(60.0, 20.0), node(60.0, 20.0)];
    let edges = [edge(0, 1), edge(1, 0), edge(0, 2)];
    let laid = layout(&nodes, &edges, Direction::Down);
    let at_diamond = |route: &Route, first: bool| {
        let points = &route.points;
        if first {
            points[0].0
        } else {
            points[points.len() - 1].0
        }
    };
    let pair = [
        at_diamond(&laid.routes[0], true),
        at_diamond(&laid.routes[1], false),
    ];
    let other = at_diamond(&laid.routes[2], true);
    assert!((pair[0] - pair[1]).abs() >= PORT_STEP - 0.1, "{pair:?}");
    let pair_right = laid.nodes[1].x > laid.nodes[2].x;
    for end in pair {
        assert_eq!(end > other, pair_right, "{pair:?} {other}");
    }
}

#[test]
fn a_self_loop_stays_beside_its_node_and_off_the_ranking() {
    let nodes = [node(40.0, 24.0)];
    let edges = [Edge {
        label_width: 48.0,
        label_height: 12.0,
        ..edge(0, 0)
    }];
    let laid = layout(&nodes, &edges, Direction::Down);
    assert_eq!(laid.nodes.len(), 1);
    let far = laid.routes[0]
        .points
        .iter()
        .map(|p| p.0)
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(far > laid.nodes[0].right());
}

#[test]
fn the_self_loops_of_a_box_lie_around_one_another_each_with_its_own_end() {
    use super::loops::{LOOP_RING, LOOP_STEP};
    // Words on the first, none on the second, tall ones on the third.
    let labels = [(30.0, 14.0), (0.0, 0.0), (80.0, 28.0), (24.0, 14.0)];
    for direction in [Direction::Down, Direction::Right] {
        let nodes = [node(160.0, 160.0)];
        let edges: Vec<Edge> = labels
            .iter()
            .map(|&(label_width, label_height)| Edge {
                label_width,
                label_height,
                ..edge(0, 0)
            })
            .collect();
        let laid = layout(&nodes, &edges, direction);
        let rect = laid.nodes[0];
        // Along the free side, and out from it.
        let on_side = |p: (f32, f32)| match direction {
            Direction::Down => (p.1, p.0 - rect.right()),
            Direction::Right => (p.0, p.1 - rect.bottom()),
        };
        let mut ends: Vec<f32> = Vec::new();
        let mut reach = 0.0;
        for route in &laid.routes {
            let (first, last) = (route.points[0], *route.points.last().unwrap());
            // It leaves and arrives on the free side, between its
            // corners, at places no other loop has.
            for end in [first, last] {
                let (along, out) = on_side(end);
                assert!(out.abs() < 0.01, "{direction:?} {end:?}");
                for other in &ends {
                    assert!(
                        (along - other).abs() >= LOOP_STEP - 0.01,
                        "{ends:?} {along}"
                    );
                }
                ends.push(along);
            }
            // And reaches further out than the one before.
            let far = route
                .points
                .iter()
                .map(|&p| on_side(p).1)
                .fold(0.0, f32::max);
            assert!(far >= reach + LOOP_RING - 0.01, "{far} {reach}");
            reach = far;
        }
        // No words on a line, nor on other words.
        let words: Vec<Rect> = laid
            .routes
            .iter()
            .filter(|r| r.label_width > 0.0)
            .map(|r| Rect {
                x: r.label_at.0,
                y: r.label_at.1,
                w: r.label_width,
                h: r.label_height,
            })
            .collect();
        assert_eq!(words.len(), 3);
        for (i, word) in words.iter().enumerate() {
            for route in &laid.routes {
                for run in route.points.windows(2) {
                    assert!(
                        !route::cuts(*word, run[0], run[1]),
                        "{direction:?}: {run:?} through {word:?}"
                    );
                }
            }
            for other in &words[i + 1..] {
                assert!(!overlaps(*word, *other), "{word:?} on {other:?}");
            }
        }
    }
}

/// Two lines whose runs across one gap overlap run on two tracks; a
/// hidden edge ranks its ends and takes none, and has no route. Two
/// boxes each joined to both boxes below them: the two lines that cross
/// over cannot help it, and hiding one of them takes its track away.
#[test]
fn a_hidden_edge_takes_no_track() {
    let nodes = [node(40.0, 20.0); 4];
    // The heights across the flow that some line runs at: its tracks.
    let tracks = |edges: &[Edge]| {
        let laid = layout(&nodes, edges, Direction::Down);
        let mut heights: Vec<i32> = laid
            .routes
            .iter()
            .flat_map(|route| route.points.windows(2))
            .filter(|pair| (pair[0].1 - pair[1].1).abs() < 0.01)
            .map(|pair| pair[0].1.round() as i32)
            .collect();
        heights.sort_unstable();
        heights.dedup();
        let routed = laid
            .routes
            .iter()
            .filter(|route| route.points.len() >= 2)
            .count();
        (routed, heights.len())
    };
    let (drawn_routes, drawn) = tracks(&[edge(0, 2), edge(0, 3), edge(1, 2), edge(1, 3)]);
    let (hidden_routes, hidden) = tracks(&[
        edge(0, 2),
        edge(0, 3),
        Edge {
            hidden: true,
            ..edge(1, 2)
        },
        edge(1, 3),
    ]);
    assert_eq!((drawn_routes, hidden_routes), (4, 3));
    assert_eq!(drawn, hidden + 1, "the hidden edge's track is gone");
}

/// Two lines that turn away from each other across one gap, a fork
/// from one box to two below it, share one track: their runs lie
/// apart, and the gap is as tall as for one.
#[test]
fn lines_whose_runs_lie_apart_share_a_track() {
    let nodes = [node(40.0, 20.0); 3];
    let gap = |edges: &[Edge]| {
        let laid = layout(&nodes, edges, Direction::Down);
        laid.nodes[1].y - laid.nodes[0].bottom()
    };
    let both = gap(&[edge(0, 1), edge(0, 2)]);
    let one = gap(&[
        edge(0, 1),
        Edge {
            hidden: true,
            ..edge(0, 2)
        },
    ]);
    assert!((both - one).abs() < 0.1, "{both} {one}");
}

#[test]
fn left_to_right_steps_across() {
    let nodes = [node(40.0, 20.0), node(40.0, 20.0)];
    let edges = [edge(0, 1)];
    let laid = layout(&nodes, &edges, Direction::Right);
    assert!(laid.nodes[1].x >= laid.nodes[0].right() - 0.1);
    assert!(!overlaps(laid.nodes[0], laid.nodes[1]));
}

fn route_enters(points: &[(f32, f32)], rect: Rect) -> bool {
    points
        .windows(2)
        .any(|pair| route::cuts(rect, pair[0], pair[1]))
}

#[test]
fn a_forward_edge_steps_around_a_tall_sibling() {
    let nodes = [node(22.0, 22.0), node(80.0, 160.0), node(70.0, 28.0)];
    let edges = [edge(0, 2)];
    let laid = layout(&nodes, &edges, Direction::Down);
    assert!(
        !route_enters(&laid.routes[0].points, laid.nodes[1]),
        "points {:?}, sibling {:?}",
        laid.routes[0].points,
        laid.nodes[1]
    );
    let end = laid.routes[0].points.last().copied().unwrap();
    assert!((end.0 - laid.nodes[2].cx()).abs() < 0.1);
    assert!((end.1 - laid.nodes[2].y).abs() < 0.1);
}

#[test]
fn a_forward_edge_steps_around_a_wide_sibling() {
    let nodes = [node(22.0, 22.0), node(160.0, 40.0), node(28.0, 70.0)];
    let edges = [edge(0, 2)];
    let laid = layout(&nodes, &edges, Direction::Right);
    assert!(
        !route_enters(&laid.routes[0].points, laid.nodes[1]),
        "points {:?}, sibling {:?}",
        laid.routes[0].points,
        laid.nodes[1]
    );
    let end = laid.routes[0].points.last().copied().unwrap();
    assert!((end.1 - laid.nodes[2].cy()).abs() < 0.1);
    assert!((end.0 - laid.nodes[2].x).abs() < 0.1);
}

#[test]
fn boxes_of_a_diamond_do_not_overlap() {
    let nodes = [
        node(36.0, 22.0),
        node(50.0, 28.0),
        node(44.0, 22.0),
        node(36.0, 22.0),
    ];
    let edges = [edge(0, 1), edge(0, 2), edge(1, 3), edge(2, 3)];
    let laid = layout(&nodes, &edges, Direction::Down);
    for (i, a) in laid.nodes.iter().enumerate() {
        for b in laid.nodes.iter().skip(i + 1) {
            assert!(!overlaps(*a, *b), "{a:?} overlaps {b:?}");
        }
    }
    assert!(laid.nodes[1].y > laid.nodes[0].y);
    assert!(laid.nodes[3].y > laid.nodes[1].y);
}

#[test]
fn req_069_a_dead_end_stands_beside_what_leads_to_it_not_far_off() {
    // Spine 0 -> 1 -> 2 -> {3, 4, 5, 6, 7, 8} shifts the continuing branch 1
    // toward a wide lower fan-out, while 9 is a dead end from 0.
    let mut nodes = vec![node(60.0, 28.0); 10];
    nodes[9] = node(50.0, 28.0);
    let edges = [
        edge(0, 9),
        edge(0, 1),
        edge(1, 2),
        edge(2, 3),
        edge(2, 4),
        edge(2, 5),
        edge(2, 6),
        edge(2, 7),
        edge(2, 8),
    ];
    let laid = layout(&nodes, &edges, Direction::Down);
    let (parent, cont, dead) = (laid.nodes[0], laid.nodes[1], laid.nodes[9]);
    let gap_between = (cont.x - dead.right()).max(dead.x - cont.right());
    assert!(
        gap_between <= 80.0 && (dead.cx() - parent.cx()).abs() <= 140.0,
        "dead end {dead:?} tucked near parent {parent:?} and neighbor {cont:?}"
    );
}

#[test]
fn fuzz_layout_keeps_every_node_inside_its_frame() {
    let bytes: &[u8] = &[
        255, 255, 124, 110, 101, 116, 119, 111, 114, 107, 65, 1, 110, 116, 67, 104, 97, 114, 116,
        37, 63, 104, 97, 97, 110, 117, 63, 76, 184, 1, 110, 116, 67, 108, 97, 114, 116, 100, 104,
        97, 63, 114, 116, 114, 116, 100, 63, 158, 191, 254, 145, 145, 67, 104, 97, 114, 116, 36,
        116, 100, 114, 104, 97, 116, 114, 63, 63, 158, 0, 124, 65, 1, 97, 38, 158, 191, 254, 145,
        145, 67, 104, 97, 114, 116, 36, 63, 104, 97, 114, 116, 114, 116, 100, 63, 158, 0, 124, 65,
        64, 115, 116, 97, 114, 116, 109, 97, 116, 104, 116, 100, 63, 76, 189, 1, 100, 45, 114, 97,
        116, 100, 63, 150, 97, 114, 116, 114, 116, 100, 63, 158, 65, 48, 46, 48, 110, 1, 61, 114,
        116, 100, 63, 104, 97, 158, 116, 100, 114, 63, 114, 3, 140, 147, 190, 254, 158, 217, 155,
        114, 116, 100, 63, 104, 97, 114, 116, 100, 63, 76, 189, 1, 100, 45, 114, 97, 116, 100, 63,
        150, 97, 114, 116, 114, 116, 100, 58, 97, 99, 116, 59, 63, 158, 65, 116, 104, 67, 123, 99,
        125, 114, 2, 136, 128, 76, 97, 110, 117, 116, 100, 63, 104, 97, 114, 116, 114, 116, 100,
        63, 158, 0, 124, 65, 1, 97, 38, 114, 116, 100, 63, 76, 65, 1, 78, 116, 67, 104, 97, 0, 124,
        1, 110, 116, 67, 104, 97, 38, 114, 116, 100, 63, 104, 97, 114, 116, 100, 63, 76, 63, 158,
        191, 254, 145, 97, 255, 47, 47, 47, 110, 175, 255, 255, 58, 1, 42, 65, 126, 126, 126,
    ];
    let mut at = 0;
    let mut next = || {
        let b = bytes.get(at).copied().unwrap_or(0);
        at += 1;
        b
    };
    let n = usize::from(next() % 24) + 1;
    let nodes: Vec<Node> = (0..n)
        .map(|_| {
            let width = 20.0 + f32::from(next() % 120);
            let height = 16.0 + f32::from(next() % 60);
            let flat = next() % 2 == 0;
            let round = next();
            Node {
                width,
                height,
                before: 0.0,
                loop_extra: 0.0,
                overhang_before: 0.0,
                overhang_after: 0.0,
                ahead: 0.0,
                behind: 0.0,
                flat,
                round: round % 3 == 0,
                shares: !flat && round % 2 == 0,
                short: None,
            }
        })
        .collect();
    let count = usize::from(next() % 4);
    let frames: Vec<Frame> = (0..count)
        .map(|f| Frame {
            parent: (f > 0 && next() % 2 == 0).then(|| usize::from(next()) % f),
            top: 24.0,
            bottom: 12.0,
            left: 12.0,
            right: 12.0,
            min_width: f32::from(next() % 100),
            ..Frame::default()
        })
        .collect();
    let within: Vec<Option<usize>> = if count == 0 {
        Vec::new()
    } else {
        (0..n)
            .map(|_| {
                let pick = usize::from(next()) % (count + 1);
                (pick < count).then_some(pick)
            })
            .collect()
    };
    let lines = usize::from(next() % 40);
    let mut edges: Vec<Edge> = (0..lines)
        .map(|_| {
            let kind = next();
            Edge {
                from: usize::from(next()) % (n + count),
                to: usize::from(next()) % (n + count),
                label_width: f32::from(next() % 60),
                label_height: if kind % 3 == 0 { 14.0 } else { 0.0 },
                ends: if kind % 6 == 0 {
                    [f32::from(next() % 40), 18.0]
                } else {
                    [0.0; 2]
                },
                hidden: kind % 11 == 0,
                apart: kind % 7 == 0,
                marked: kind % 5 == 0,
                mark: if kind % 13 == 0 { 12 } else { 0 },
                arrival: u32::from(kind % 3),
                departure: u32::from(kind / 3 % 3),
                label_before: None,
                level: (kind % 13 == 0).then_some(kind % 2 == 0),
                tree: (kind % 4 == 0)
                    .then(|| Tree::new(kind % 3, kind % 8 == 0))
                    .flatten(),
                ranks: 1,
            }
        })
        .collect();
    let holds: Vec<hold::Hold> = (0..usize::from(next() % 5))
        .map(|_| hold::Hold {
            node: usize::from(next()) % (n + 1),
            beside: usize::from(next()) % (n + 1),
            word: hold::Word::ALL[usize::from(next()) % hold::Word::ALL.len()],
        })
        .collect();
    let direction = if next() % 2 == 0 {
        Direction::Down
    } else {
        Direction::Right
    };
    if next() % 2 == 1 {
        for f in 0..count {
            let members: Vec<usize> = (0..n).filter(|&i| within[i] == Some(f)).collect();
            edges.extend(members.windows(2).map(|pair| Edge {
                from: pair[0],
                to: pair[1],
                label_width: 0.0,
                label_height: 0.0,
                ends: [0.0; 2],
                hidden: false,
                apart: false,
                marked: false,
                mark: 0,
                arrival: 0,
                departure: 0,
                label_before: None,
                level: None,
                tree: None,
                ranks: 1,
            }));
        }
    }
    let laid = framed(&nodes, &frames, &within, &edges, &holds, direction);
    for (index, f) in within.iter().enumerate() {
        if let Some(f) = *f {
            let (inner, outer) = (laid.nodes[index], laid.frames[f]);
            assert!(
                inner.x >= outer.x - 0.5
                    && inner.y >= outer.y - 0.5
                    && inner.x + inner.w <= outer.x + outer.w + 0.5
                    && inner.y + inner.h <= outer.y + outer.h + 0.5,
                "{index} {inner:?} outside frame {f} {outer:?}"
            );
        }
    }
    for (i, a) in laid.nodes.iter().enumerate() {
        for b in &laid.nodes[i + 1..] {
            assert!(
                a.x + a.w <= b.x + 0.5
                    || b.x + b.w <= a.x + 0.5
                    || a.y + a.h <= b.y + 0.5
                    || b.y + b.h <= a.y + 0.5,
                "{a:?} and {b:?} overlap"
            );
        }
    }
}

/// REQ-174: an edge with `ranks > 1` pushes its target that many ranks past
/// its source, both unframed and inside/across frames.
#[test]
fn an_edge_with_extra_ranks_pushes_its_target_down() {
    let nodes = vec![node(60.0, 30.0); 5];
    let long = Edge {
        ranks: 3,
        ..edge(1, 4)
    };
    let edges = [edge(0, 1), edge(1, 2), edge(2, 3), edge(3, 1), long];
    let laid = layout(&nodes, &edges, Direction::Down);
    assert!(
        laid.nodes[4].y > laid.nodes[3].bottom(),
        "End {:?} should stand below Rethink {:?}",
        laid.nodes[4],
        laid.nodes[3]
    );
    let frames = [Frame {
        top: 16.0,
        bottom: 10.0,
        left: 10.0,
        right: 10.0,
        ..Frame::default()
    }];
    let within = [None, Some(0), Some(0), Some(0), None];
    let laid = framed(&nodes, &frames, &within, &edges, &[], Direction::Down);
    assert!(
        laid.nodes[4].y > laid.nodes[3].bottom(),
        "framed End {:?} should stand below Rethink {:?}",
        laid.nodes[4],
        laid.nodes[3]
    );
}

/// REQ-186: an edge from the last sibling down to a deeper rank must not swap
/// the siblings' written order, both unframed and with frames around or beside
/// them.
#[test]
fn an_edge_from_the_last_sibling_keeps_sibling_order() {
    // 0 -> {1, 2, 3}, 3 -> 4 (and hidden).
    let nodes = vec![node(60.0, 30.0); 5];
    for hidden in [false, true] {
        let edges = [
            edge(0, 1),
            edge(0, 2),
            edge(0, 3),
            Edge {
                hidden,
                ..edge(3, 4)
            },
        ];
        let laid = layout(&nodes, &edges, Direction::Down);
        assert!(
            laid.nodes[1].x < laid.nodes[2].x && laid.nodes[2].x < laid.nodes[3].x,
            "hidden={hidden}: expected 1 < 2 < 3, got {:?}",
            &laid.nodes[1..=3]
        );
    }
    // Framed: unrelated frame on the left + 3 siblings + edge from last sibling
    // down to a rank below.
    let nodes = vec![node(60.0, 30.0); 7];
    let frames = [
        Frame {
            top: 16.0,
            bottom: 10.0,
            left: 10.0,
            right: 10.0,
            ..Frame::default()
        },
        Frame {
            top: 16.0,
            bottom: 10.0,
            left: 10.0,
            right: 10.0,
            ..Frame::default()
        },
    ];
    let within = [Some(0), Some(0), Some(1), Some(1), Some(1), Some(1), None];
    // Frame 0: 0 -> 1; Frame 1: 2 -> {3, 4, 5}; 5 -> 6 (bare on rank 2).
    let edges = [
        edge(0, 1),
        edge(2, 3),
        edge(2, 4),
        edge(2, 5),
        Edge {
            hidden: true,
            ..edge(5, 6)
        },
    ];
    let laid = framed(&nodes, &frames, &within, &edges, &[], Direction::Down);
    assert!(
        laid.nodes[3].x < laid.nodes[4].x && laid.nodes[4].x < laid.nodes[5].x,
        "framed: expected 3 < 4 < 5, got {:?}",
        &laid.nodes[3..=5]
    );
}

/// REQ-002: adding an unlabelled leaf box keeps existing boxes in their
/// relative order and limits horizontal drift across both framed and unframed
/// graphs.
#[test]
fn adding_a_leaf_keeps_sibling_order_and_spine_steady() {
    // 1. Unframed continuing spine: 0 -> 1 -> 2 -> 3, plus a new leaf 1 -> 4.
    let before = layout(
        &[node(80.0, 32.0); 4],
        &[edge(0, 1), edge(1, 2), edge(2, 3)],
        Direction::Down,
    );
    let after = layout(
        &[node(80.0, 32.0); 5],
        &[edge(0, 1), edge(1, 2), edge(2, 3), edge(1, 4)],
        Direction::Down,
    );
    let shift_spine =
        ((after.nodes[1].x - after.nodes[2].x) - (before.nodes[1].x - before.nodes[2].x)).abs();
    assert!(
        shift_spine < 30.0,
        "new leaf dragged spine too far: shift={shift_spine:.1}, before={:?}, after={:?}",
        before.nodes,
        after.nodes
    );

    // 2. Framed diagram with an unframed sibling on rank 0 (as in smart-home.puml):
    // adding a leaf off frame 0 must not teleport the unframed sibling across frame 1.
    let frame = Frame {
        top: 20.0,
        bottom: 12.0,
        left: 12.0,
        right: 12.0,
        ..Frame::default()
    };
    let frames = [frame, frame, frame];
    let nodes_before = vec![node(80.0, 32.0); 6];
    let within_before = [Some(0), Some(1), Some(1), None, Some(2), Some(2)];
    let edges_before = [edge(0, 4), edge(1, 4), edge(2, 4), edge(3, 4), edge(4, 5)];
    let laid_before = framed(
        &nodes_before,
        &frames,
        &within_before,
        &edges_before,
        &[],
        Direction::Down,
    );

    let nodes_after = vec![node(80.0, 32.0); 7];
    let within_after = [Some(0), Some(1), Some(1), None, Some(2), Some(2), None];
    let edges_after = [
        edge(0, 4),
        edge(1, 4),
        edge(2, 4),
        edge(3, 4),
        edge(4, 5),
        edge(0, 6),
    ];
    let laid_after = framed(
        &nodes_after,
        &frames,
        &within_after,
        &edges_after,
        &[],
        Direction::Down,
    );
    // Relative left-to-right order of frame 0, frame 1, and unframed node 3 stays identical.
    assert_eq!(
        laid_before.nodes[2].x < laid_before.nodes[3].x,
        laid_after.nodes[2].x < laid_after.nodes[3].x,
        "unframed sibling jumped across frame 1: before={:?}, after={:?}",
        laid_before.nodes,
        laid_after.nodes
    );
}
