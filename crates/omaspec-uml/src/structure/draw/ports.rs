//! Places `portin` and `portout` squares onto the borders of their containers
//! and routes their wires straight into the squares, both top-to-bottom and
//! left-to-right.

use super::super::{Direction, Group, Shape};
use super::{
    COMPONENT_MARK, PORT, PORT_GAP, PORT_STEP_OFF, Placed, Row, Scene, drawn_tab, header_width,
    name_band,
};
use crate::Declined;
use crate::graph::Rect;
use crate::graph::route::Point;

/// Where a port's name stands: in a downward flow, over its square on the top
/// border or under it on the bottom one, left or right of the square; in a
/// left-to-right flow, left of its square on the left border or right of it on
/// the right one, above or below the square so the horizontal wire stays clear.
pub(super) fn port_name(node: &Placed) -> Rect {
    let rect = node.rect;
    let w = header_width(node);
    let h: f32 = node.item.rows.iter().map(Row::height).sum();
    if node.item.beside {
        Rect {
            x: match node.item.name_right {
                true => rect.x + rect.w + PORT_GAP,
                false => rect.x - PORT_GAP - w,
            },
            y: match node.item.shape {
                Shape::PortOut => rect.y + rect.h + PORT_GAP,
                _ => rect.y - PORT_GAP - h,
            },
            w,
            h,
        }
    } else {
        Rect {
            x: match node.item.shape {
                Shape::PortOut => rect.x + rect.w + PORT_GAP,
                _ => rect.x - PORT_GAP - w,
            },
            y: match node.item.name_right {
                true => rect.y + rect.h + PORT_GAP,
                false => rect.y - PORT_GAP - h,
            },
            w,
            h,
        }
    }
}

/// Sets each port on the border of the box that holds it and runs the ends of
/// its lines onto its square.
pub(super) fn ports(group: &Group, scene: &mut Scene) -> Result<(), Declined> {
    let mut moved = Vec::new();
    if let Some(node) = group
        .nodes
        .iter()
        .find(|node| matches!(node.shape, Shape::PortIn | Shape::PortOut))
    {
        return Err(Declined::at(
            node.line,
            "a port outside a component is not supported yet",
        ));
    }
    set_ports(group, scene, &mut moved)?;
    if moved.is_empty() {
        return Ok(());
    }
    if let Some(line) = note_on_port(group) {
        return Err(Declined::at(line, "a note on a port is not supported yet"));
    }
    if let Some(line) = loop_on_port(group) {
        return Err(Declined::at(
            line,
            "a line from a port to itself is not supported yet",
        ));
    }
    let mut wrong = None;
    every_wire(scene, &mut |points| {
        for port in &moved {
            for at_start in [true, false] {
                if let Err(why) = onto_port(points, port, at_start) {
                    wrong.get_or_insert((port.line, why));
                }
            }
        }
    });
    if let Some((line, why)) = wrong {
        return Err(Declined::at(line, format!("{why} is not supported yet")));
    }
    let mut wires = Vec::new();
    every_wire(scene, &mut |points| wires.push(points.clone()));
    let mut taken = Vec::new();
    obstacles(scene, &mut taken);
    let squares: Vec<Rect> = moved.iter().map(|port| port.square).collect();
    port_sides(
        &mut scene.nodes,
        &wires,
        (&taken, &mut Vec::new()),
        &squares,
    );
    if group.direction == Direction::Down {
        names_off_lines(&mut scene.nodes, &wires, &squares);
    }
    Ok(())
}

fn obstacles(scene: &Scene, out: &mut Vec<Rect>) {
    for edge in &scene.edges {
        if edge.label.width > 0.0 && edge.label.height > 0.0 {
            out.push(Rect {
                x: edge.label_at.0,
                y: edge.label_at.1,
                w: edge.label.width,
                h: edge.label.height,
            });
        }
    }
    for node in &scene.nodes {
        match node.item.shape {
            Shape::PortIn | Shape::PortOut => {}
            _ if node.item.composite => out.push(name_band(node)),
            _ => out.push(node.rect),
        }
        obstacles(&node.children, out);
    }
}

fn port_sides(
    nodes: &mut [Placed],
    wires: &[Vec<Point>],
    (taken, names): (&[Rect], &mut Vec<Rect>),
    squares: &[Rect],
) {
    for node in nodes {
        port_sides(&mut node.children.nodes, wires, (taken, names), squares);
        if !matches!(node.item.shape, Shape::PortIn | Shape::PortOut) {
            continue;
        }
        let down = node.item.beside;
        let mut from_before = false;
        if down {
            let edge = match node.item.shape {
                Shape::PortIn => node.rect.y,
                _ => node.rect.y + node.rect.h,
            };
            let cx = node.rect.x + node.rect.w / 2.0;
            for points in wires {
                for line in [points.clone(), points.iter().rev().copied().collect()] {
                    let Some(&(x, y)) = line.last() else {
                        continue;
                    };
                    if (x - cx).abs() > 0.5 || (y - edge).abs() > 0.5 {
                        continue;
                    }
                    if let Some(&(from, _)) = line.iter().rev().find(|p| (p.0 - cx).abs() > 0.5) {
                        from_before = from < cx;
                    }
                }
            }
        } else {
            let edge = match node.item.shape {
                Shape::PortIn => node.rect.x,
                _ => node.rect.x + node.rect.w,
            };
            let cy = node.rect.y + node.rect.h / 2.0;
            for points in wires {
                for line in [points.clone(), points.iter().rev().copied().collect()] {
                    let Some(&(x, y)) = line.last() else {
                        continue;
                    };
                    if (x - edge).abs() > 0.5 || (y - cy).abs() > 0.5 {
                        continue;
                    }
                    if let Some(&(_, from)) = line.iter().rev().find(|p| (p.1 - cy).abs() > 0.5) {
                        from_before = from < cy;
                    }
                }
            }
        }
        let mut crossings = |after: bool| {
            node.item.name_right = after;
            let r = port_name(node);
            let lines = wires
                .iter()
                .flat_map(|points| points.windows(2))
                .filter(|pair| {
                    let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
                    x0.max(x1) > r.x
                        && x0.min(x1) < r.x + r.w
                        && y0.max(y1) > r.y
                        && y0.min(y1) < r.y + r.h
                })
                .count();
            let meets = |t: &&Rect| {
                t.x < r.x + r.w && r.x < t.x + t.w && t.y < r.y + r.h && r.y < t.y + t.h
            };
            let over = taken.iter().filter(meets).count();
            let named = names.iter().filter(meets).count();
            lines + 3 * over + 100 * named
        };
        let (before, after) = (crossings(false), crossings(true));
        let square = node.rect;
        let room = |after: bool| {
            squares
                .iter()
                .filter(|other| {
                    if down {
                        (other.y - square.y).abs() < 0.5 && (other.x - square.x).abs() > 0.5
                    } else {
                        (other.x - square.x).abs() < 0.5 && (other.y - square.y).abs() > 0.5
                    }
                })
                .filter_map(|other| {
                    if down {
                        match after {
                            true => (other.x > square.x).then_some(other.x - (square.x + square.w)),
                            false => (other.x < square.x).then_some(square.x - (other.x + other.w)),
                        }
                    } else {
                        match after {
                            true => (other.y > square.y).then_some(other.y - (square.y + square.h)),
                            false => (other.y < square.y).then_some(square.y - (other.y + other.h)),
                        }
                    }
                })
                .fold(f32::INFINITY, f32::min)
        };
        node.item.name_right = match before.cmp(&after) {
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Greater => true,
            std::cmp::Ordering::Equal => match room(true).total_cmp(&room(false)) {
                std::cmp::Ordering::Greater => true,
                std::cmp::Ordering::Less => false,
                std::cmp::Ordering::Equal => from_before,
            },
        };
        names.push(port_name(node));
    }
}

fn names_off_lines(nodes: &mut [Placed], wires: &[Vec<Point>], squares: &[Rect]) {
    for node in nodes {
        names_off_lines(&mut node.children.nodes, wires, squares);
        if !node.item.composite || matches!(node.item.shape, Shape::Package | Shape::Folder) {
            continue;
        }
        let rect = node.rect;
        let ported = squares.iter().any(|sq| {
            (sq.y + sq.h / 2.0 - rect.y).abs() < 0.5
                && sq.x >= rect.x - 1.0
                && sq.x <= rect.x + rect.w
        });
        if !ported {
            continue;
        }
        let band = name_band(node);
        let mut taken: Vec<(f32, f32)> = squares
            .iter()
            .filter(|sq| (sq.y + sq.h / 2.0 - rect.y).abs() < 0.5)
            .map(|sq| (sq.x - PORT_GAP, sq.x + sq.w + PORT_GAP))
            .collect();
        for points in wires {
            for pair in points.windows(2) {
                let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
                if (x0 - x1).abs() < 0.5
                    && y0.min(y1) < band.y + band.h
                    && y0.max(y1) > band.y
                    && x0 > rect.x
                    && x0 < rect.x + rect.w
                {
                    taken.push((x0 - PORT_GAP, x0 + PORT_GAP));
                }
            }
        }
        let w = header_width(node) + 2.0 * PORT_GAP;
        let at = band.x + (band.w - w) / 2.0;
        let free = |x: f32| taken.iter().all(|&(lo, hi)| x + w <= lo || x >= hi);
        if free(at) {
            continue;
        }
        let mark = if node.item.shape == Shape::Component {
            COMPONENT_MARK
        } else {
            0.0
        };
        let (low, high) = (rect.x + PORT_GAP, rect.x + rect.w - PORT_GAP - mark - w);
        let best = taken
            .iter()
            .flat_map(|&(lo, hi)| [hi, lo - w])
            .filter(|&x| x >= low && x <= high && free(x))
            .min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()));
        if let Some(x) = best {
            node.item.name_dx = x - at;
        }
    }
}

#[derive(Clone, Copy)]
struct Port {
    old: Rect,
    square: Rect,
    line: usize,
    border: Rect,
    out: bool,
    right: bool,
}

fn note_on_port(group: &Group) -> Option<usize> {
    group
        .notes
        .iter()
        .find(|note| {
            group
                .nodes
                .get(note.target)
                .is_some_and(|node| matches!(node.shape, Shape::PortIn | Shape::PortOut))
        })
        .map(|note| note.line)
        .or_else(|| {
            group
                .nodes
                .iter()
                .find_map(|node| note_on_port(&node.children))
        })
}

fn loop_on_port(group: &Group) -> Option<usize> {
    group
        .edges
        .iter()
        .find(|edge| {
            edge.from == edge.to
                && !edge.hidden
                && group
                    .nodes
                    .get(edge.from)
                    .is_some_and(|node| matches!(node.shape, Shape::PortIn | Shape::PortOut))
        })
        .map(|edge| edge.line)
        .or_else(|| {
            group
                .nodes
                .iter()
                .find_map(|node| loop_on_port(&node.children))
        })
}

fn set_ports(group: &Group, scene: &mut Scene, moved: &mut Vec<Port>) -> Result<(), Declined> {
    let right = group.direction == Direction::Right;
    for (node, placed) in group.nodes.iter().zip(scene.nodes.iter_mut()) {
        let border = placed.rect;
        let tab = (!right && matches!(node.shape, Shape::Package | Shape::Folder))
            .then(|| drawn_tab(placed));
        for (inner, port) in node
            .children
            .nodes
            .iter()
            .zip(placed.children.nodes.iter_mut())
        {
            let out = match inner.shape {
                Shape::PortIn => false,
                Shape::PortOut => true,
                _ => continue,
            };
            let old = port.rect;
            port.rect = if right {
                let cy = old.y + old.h / 2.0;
                let x = if out { border.x + border.w } else { border.x };
                Rect {
                    x: x - PORT / 2.0,
                    y: cy - PORT / 2.0,
                    w: PORT,
                    h: PORT,
                }
            } else {
                let cx = old.x + old.w / 2.0;
                let y = match (out, tab) {
                    (true, _) => border.y + border.h,
                    (false, Some(tab)) if cx > tab.x + tab.w => border.y + tab.h,
                    (false, _) => border.y,
                };
                Rect {
                    x: cx - PORT / 2.0,
                    y: y - PORT / 2.0,
                    w: PORT,
                    h: PORT,
                }
            };
            moved.push(Port {
                old,
                square: port.rect,
                line: inner.line,
                border,
                out,
                right,
            });
        }
        set_ports(&node.children, &mut placed.children, moved)?;
    }
    Ok(())
}

pub(super) fn every_wire(scene: &mut Scene, each: &mut impl FnMut(&mut Vec<Point>)) {
    for edge in scene.edges.iter_mut().filter(|edge| !edge.look.hidden) {
        each(&mut edge.points);
    }
    for node in &mut scene.nodes {
        every_wire(&mut node.children, each);
    }
}

fn flip_rect(r: Rect) -> Rect {
    Rect {
        x: r.y,
        y: r.x,
        w: r.h,
        h: r.w,
    }
}

fn onto_port(points: &mut Vec<Point>, port: &Port, at_start: bool) -> Result<(), &'static str> {
    if points.len() < 2 {
        return Ok(());
    }
    if at_start {
        points.reverse();
    }
    let done = if port.right {
        for p in points.iter_mut() {
            *p = (p.1, p.0);
        }
        let transposed = Port {
            old: flip_rect(port.old),
            square: flip_rect(port.square),
            border: flip_rect(port.border),
            ..*port
        };
        let res = run_onto(points, &transposed);
        for p in points.iter_mut() {
            *p = (p.1, p.0);
        }
        res
    } else {
        run_onto(points, port)
    };
    if at_start {
        points.reverse();
    }
    done
}

fn run_onto(points: &mut Vec<Point>, port: &Port) -> Result<(), &'static str> {
    let Port {
        old,
        square,
        border,
        out,
        ..
    } = *port;
    let within = |(x, y): (f32, f32), r: Rect, by: f32| {
        x >= r.x - by && x <= r.x + r.w + by && y >= r.y - by && y <= r.y + r.h + by
    };
    let n = points.len();
    let (x, y) = points[n - 1];
    if !within((x, y), old, 0.5) {
        return Ok(());
    }
    let near = points[n - 2];
    if (near.1 - y).abs() < 0.5 {
        return Err("a line within a rank to a port");
    }
    if within(points[0], old, 0.5) {
        return Err("a line from a port to itself");
    }
    if (near.0 - x).abs() >= 0.5 {
        return Ok(());
    }
    let from_above = near.1 < y;
    let far_inside = within(points[0], border, -1.0);
    if (far_inside == from_above) != out {
        return Err("a line that meets a port from the other side of its border");
    }
    let cx = square.x + square.w / 2.0;
    let target = if from_above {
        square.y
    } else {
        square.y + square.h
    };
    let past = if from_above { target >= y } else { target <= y };
    if past {
        points[n - 1].1 = target;
        return Ok(());
    }
    let beyond = |p: &(f32, f32)| match from_above {
        true => p.1 > target - PORT_STEP_OFF,
        false => p.1 < target + PORT_STEP_OFF,
    };
    while points.len() > 1 && points.last().is_some_and(beyond) {
        points.pop();
    }
    let n = points.len();
    if n >= 2 && (points[n - 1].1 - points[n - 2].1).abs() < 0.5 {
        if (points[n - 2].0 - cx).abs() < 0.5 && n >= 3 {
            points.pop();
        } else {
            points[n - 1].0 = cx;
        }
    }
    let n = points.len();
    if n >= 2
        && (points[n - 1].0 - cx).abs() < PORT
        && (points[n - 2].0 - points[n - 1].0).abs() < 0.5
        && (n == 2 || (points[n - 2].1 - points[n - 1].1).abs() <= 2.0 * PORT_STEP_OFF)
    {
        points[n - 1].0 = cx;
        points[n - 2].0 = cx;
    }
    let q = *points.last().expect("a point");
    if (q.0 - cx).abs() < 0.5 {
        points.push((cx, target));
    } else {
        let past_name = match from_above {
            true => target - PORT_STEP_OFF,
            false => target + PORT_STEP_OFF,
        };
        let room = (q.1 - past_name).abs() >= PORT_GAP && (q.1 < past_name) == from_above;
        let bend = if room {
            past_name
        } else {
            (q.1 + target) / 2.0
        };
        points.extend([(q.0, bend), (cx, bend), (cx, target)]);
    }
    Ok(())
}
