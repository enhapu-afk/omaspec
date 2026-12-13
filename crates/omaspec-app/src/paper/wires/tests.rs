//! Tests of the lines of a glide: how the old picture's are paired with
//! the new one's, and how each is drawn on its way.

use super::*;
use omaspec_uml::graph::Rect;
use omaspec_uml::hand::{End, Key};

pub(super) fn wire(from: &str, to: &str, points: &[(f32, f32)]) -> Wire {
    let end = |x: f32, y: f32| End {
        rect: Rect {
            x,
            y,
            w: 40.0,
            h: 20.0,
        },
        flat: true,
    };
    Wire {
        key: Key {
            from: from.to_owned(),
            to: to.to_owned(),
            nth: 0,
        },
        line: None,
        points: points.to_vec(),
        path: points.to_vec(),
        from: end(points[0].0, points[0].1),
        to: end(points[points.len() - 1].0, points[points.len() - 1].1),
        entry: None,
        labels: Vec::new(),
        has_label: false,
        stroke: omaspec_uml::Stroke::new(omaspec_uml::Color::BLACK, 1.0),
        heads: Vec::new(),
        fixed: false,
        words: Default::default(),
    }
}

fn map(wires: Vec<Wire>) -> Map {
    Map {
        wires,
        ..Map::default()
    }
}

pub(super) fn step(name: &str, from: Rectangle, to: Rectangle, role: Role) -> Move {
    Move {
        name: name.to_owned(),
        from,
        to,
        parts: Default::default(),
        role,
        anchored: false,
        looks: super::super::morph::Looks {
            fill: [Some([0.9; 3]); 2],
            ..Default::default()
        },
        into: None,
    }
}

pub(super) fn rect(x: f32, y: f32, w: f32, h: f32) -> Rectangle {
    Rectangle::new(Point::new(x, y), Size::new(w, h))
}

/// A picture of containers `c0`, `c1`, … with boxes in them and lines
/// between the boxes, some twice; folding container `folded` takes
/// its boxes away and ends their lines on the container.
fn pictures(folded: usize) -> (Map, Map, Vec<Move>) {
    let boxes = |c: usize| (0..4).map(move |b| format!("c{c}b{b}"));
    let place =
        |c: usize, b: usize| rect(c as f32 * 200.0 + 10.0, b as f32 * 40.0 + 30.0, 40.0, 20.0);
    let around = |c: usize| rect(c as f32 * 200.0, 0.0, 180.0, 200.0);
    let line = |from: &str, to: &str, nth: usize| {
        let mut wire = wire(from, to, &[(0.0, 0.0), (nth as f32, 100.0)]);
        wire.key.nth = nth;
        wire
    };
    let mut old = Vec::new();
    let mut new = Vec::new();
    let mut moves = Vec::new();
    for c in 0..6 {
        moves.push(step(&format!("c{c}"), around(c), around(c), Role::Stay));
        for (b, name) in boxes(c).enumerate() {
            let role = if c == folded { Role::Leave } else { Role::Stay };
            moves.push(step(&name, place(c, b), place(c, b), role));
            // To the box below, twice from the first one, and across
            // to the next container.
            let below = format!("c{c}b{}", (b + 1) % 4);
            let across = format!("c{}b{b}", (c + 1) % 6);
            let twice = if b == 0 { 2 } else { 1 };
            for nth in 0..twice {
                old.push(line(&name, &below, nth));
                old.push(line(&name, &across, nth));
            }
            let stands = |name: &str| match name.strip_prefix(&format!("c{folded}b")) {
                Some(_) => format!("c{folded}"),
                None => name.to_owned(),
            };
            let (from, to, far) = (stands(&name), stands(&below), stands(&across));
            if from != to {
                new.push(line(&from, &to, 0));
            }
            if b != 2 {
                new.push(line(&from, &far, 0));
            }
        }
    }
    new.push(line("c1", "new", 0));
    moves.push(step(
        "new",
        rect(0.0, 300.0, 40.0, 20.0),
        rect(0.0, 300.0, 40.0, 20.0),
        Role::Arrive,
    ));
    (map(old), map(new), moves)
}

#[test]
fn the_lookups_pair_the_lines_as_a_walk_through_them_did() {
    for folded in [0, 3, 9] {
        let (old, new, moves) = pictures(folded);
        // Folding, and unfolding: the pictures and the roles the other
        // way round.
        let back: Vec<Move> = moves
            .iter()
            .map(|step| Move {
                role: match step.role {
                    Role::Leave => Role::Arrive,
                    Role::Arrive => Role::Leave,
                    Role::Stay => Role::Stay,
                },
                ..step.clone()
            })
            .collect();
        for (old, new, moves) in [(&old, &new, &moves), (&new, &old, &back)] {
            let fast = plan(old, new, moves);
            let slow = plan_by_walking(old, new, moves);
            assert!(fast.lines.len() > 40);
            assert_eq!(format!("{fast:?}"), format!("{slow:?}"), "folded {folded}");
        }
    }
}

#[test]
fn a_tree_of_thousands_of_lines_is_planned_at_once() {
    let n = 3000;
    let name = |i: usize| format!("box{i}");
    let at = |i: usize| rect(i as f32 * 50.0, 0.0, 40.0, 20.0);
    let link = |i: usize| wire(&name(i / 2), &name(i), &[(0.0, 0.0), (i as f32, 60.0)]);
    // The last third of the boxes folds away.
    let kept = n * 2 / 3;
    let old = map((1..n).map(link).collect());
    let new = map((1..kept).map(link).collect());
    let moves: Vec<Move> = (0..n)
        .map(|i| {
            let role = if i < kept { Role::Stay } else { Role::Leave };
            step(&name(i), at(i), at(i), role)
        })
        .collect();
    let start = std::time::Instant::now();
    let glide = plan(&old, &new, &moves);
    let took = start.elapsed();
    assert_eq!(glide.lines.len(), n - 1);
    // Walking took a quarter of a minute for this; a slow machine
    // still plans it in a blink.
    assert!(took < std::time::Duration::from_secs(2), "{took:?}");
}

#[test]
fn a_line_in_both_pictures_travels_and_the_others_go_or_come() {
    let old = map(vec![
        wire("A", "B", &[(0.0, 0.0), (0.0, 100.0)]),
        wire("A", "C", &[(0.0, 0.0), (100.0, 100.0)]),
    ]);
    let new = map(vec![
        wire("A", "B", &[(0.0, 0.0), (50.0, 100.0)]),
        wire("B", "C", &[(50.0, 100.0), (100.0, 100.0)]),
    ]);
    let glide = plan(&old, &new, &[]);
    assert_eq!(glide.lines.len(), 3);
    assert!(glide.lines[0].from.is_some() && glide.lines[0].to.is_some());
    assert!(glide.lines[1].from.is_some() && glide.lines[1].to.is_none());
    assert!(glide.lines[2].from.is_none() && glide.lines[2].to.is_some());
}

#[test]
fn lines_into_a_folded_container_travel_onto_its_box() {
    // Brewing held Heating and Pouring; folded, both lines from Idle
    // end on Brewing, drawn once.
    let brewing_old = rect(0.0, 100.0, 300.0, 200.0);
    let brewing_new = rect(0.0, 100.0, 120.0, 40.0);
    let moves = [
        step(
            "Idle",
            rect(0.0, 0.0, 60.0, 30.0),
            rect(0.0, 0.0, 60.0, 30.0),
            Role::Stay,
        ),
        step("Brewing", brewing_old, brewing_new, Role::Stay),
        step(
            "Heating",
            rect(20.0, 150.0, 60.0, 30.0),
            rect(20.0, 150.0, 60.0, 30.0),
            Role::Leave,
        ),
        step(
            "Pouring",
            rect(200.0, 150.0, 60.0, 30.0),
            rect(200.0, 150.0, 60.0, 30.0),
            Role::Leave,
        ),
    ];
    let old = map(vec![
        wire("Idle", "Heating", &[(30.0, 30.0), (50.0, 150.0)]),
        wire("Idle", "Pouring", &[(30.0, 30.0), (230.0, 150.0)]),
    ]);
    let new = map(vec![wire(
        "Idle",
        "Brewing",
        &[(30.0, 30.0), (60.0, 100.0)],
    )]);
    let glide = plan(&old, &new, &moves);
    assert_eq!(glide.lines.len(), 2, "both travel to the one line");
    for line in &glide.lines {
        let to = line.to.as_ref().expect("stays");
        assert_eq!(*to.points.last().unwrap(), (60.0, 100.0));
    }
    // Unfolded again: the one line becomes two, each from it.
    let back = plan(
        &new,
        &old,
        &moves.map(|s| Move {
            from: s.to,
            to: s.from,
            role: match s.role {
                Role::Leave => Role::Arrive,
                other => other,
            },
            ..s
        }),
    );
    assert_eq!(back.lines.len(), 2);
    assert!(
        back.lines
            .iter()
            .all(|l| l.from.is_some() && l.to.is_some())
    );
}

#[test]
fn a_line_is_resampled_evenly_with_its_ends_kept() {
    let points = resample(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], 5);
    assert_eq!(points.len(), 5);
    assert_eq!(points[0], (0.0, 0.0));
    assert_eq!(points[4], (10.0, 10.0));
    assert!((points[2].0 - 10.0).abs() < 1e-4 && points[2].1.abs() < 1e-4);
    assert!((points[1].0 - 5.0).abs() < 1e-4);
}

#[test]
fn a_link_of_a_tree_shrinks_into_the_box_above_when_its_box_folds_away() {
    let rect = |x: f32, y: f32| Rectangle::new(Point::new(x, y), Size::new(60.0, 30.0));
    let mut link = wire("Docs", "API", &[(30.0, 30.0), (30.0, 60.0), (50.0, 60.0)]);
    link.fixed = true;
    let old = Map {
        wires: vec![link],
        ..Map::default()
    };
    // Docs stays and moves 100 to the right; API goes into it.
    let moves = [
        step("Docs", rect(0.0, 0.0), rect(100.0, 0.0), Role::Stay),
        Move {
            into: Some(Into::Tree(rect(0.0, 0.0), rect(100.0, 0.0))),
            ..step("API", rect(50.0, 45.0), rect(50.0, 45.0), Role::Leave)
        },
    ];
    let glide = plan(&old, &Map::default(), &moves);
    let line = &glide.lines[0];
    assert_eq!(line.fold, Some(Role::Leave));
    // Every point ends where the link left Docs, in the new picture.
    let to = line.to.as_ref().unwrap();
    assert!(
        to.points.iter().all(|&p| p == (130.0, 30.0)),
        "{:?}",
        to.points
    );
    // A line of a graph diagram that goes fades where it is.
    let mut old = old;
    old.wires[0].fixed = false;
    assert_eq!(plan(&old, &Map::default(), &moves).lines[0].fold, None);
}
