//! Draws a signal flow. The graph ranks the blocks left to right and
//! leaves room for a wire's label. The wires themselves are not the
//! graph's routes: those end at the center of a box, and a signal ends
//! at a port.

use super::skin::Skin;
use super::{Block, Diagram, End, Port, Wire};
use crate::Declined;
use crate::annotations::Annotations;
use crate::graph::{self, Direction, Edge, Node};
use crate::svg::{Align, Canvas, Layer, Stroke};
use crate::text::{self, Family, Font};

mod channel;
mod route;
#[cfg(test)]
mod tests;

use channel::{WireSpec, route_all};
use route::{
    align_children, align_left_edges, align_left_edges_at, align_placed, branch_point, fan_spines,
    hop_paths, lane_of, longest_horizontal, paint_head, paint_junction, pull_skip_inputs,
    shaft_and_head, snap_frame_dots,
};
const MARGIN: f32 = 10.0;
const PAD_X: f32 = 14.0;
const PAD_Y: f32 = 8.0;
const PORT_GAP: f32 = 8.0;
const NAME_GAP: f32 = 6.0;
const PITCH: f32 = 18.0;
const DOT: f32 = 2.5;
/// The smallest room kept for a port name inside the box.
const NAME_ROOM: f32 = 8.0;
const HEAD: f32 = 8.0;
const HEAD_HALF: f32 = 3.5;
/// How far a second wire from the same output stands off the first.
const FORK: f32 = 8.0;
const GUTTER: f32 = 20.0;
const BOX_PAD: f32 = 4.0;
/// Clear space between a wire and the line box of the name below it.
const PORT_CLEAR: f32 = 4.0;
/// Room under a frame-port name, from its line box down to its own wire.
/// Larger than [`PORT_CLEAR`]: the font draws its ink low in the line box,
/// so a descender or an underscore would meet the stroke while the gap
/// above the letters stayed wide. The two gaps then look alike.
const NAME_LIFT: f32 = 8.0;
/// Space between a boundary name and its dot.
const SIGNAL_GAP: f32 = 12.0;
/// Radius of the jump a vertical wire takes over a signal it crosses.
/// Two ports are at least [`PITCH`] apart, so the jump fits between them.
const HOP: f32 = 4.0;

pub fn draw(diagram: &Diagram) -> Result<String, Declined> {
    let skin = Skin::from_params(&diagram.frame.skinparams)?;
    let mut canvas = Canvas::new(&skin.font_name, skin.monochrome);
    canvas.sketch(skin.sketch);
    canvas.shadows(skin.shadow);
    let family = canvas.family();
    let notes = Annotations::new(
        &diagram.frame,
        [skin.title, skin.header, skin.footer, skin.caption],
        family,
    )?;
    if !diagram.inputs.is_empty() || !diagram.blocks.is_empty() || !diagram.outputs.is_empty() {
        paint(&mut canvas, diagram, &skin, family, notes.top())?;
    }
    notes.draw(&mut canvas);
    Ok(canvas.finish(MARGIN, skin.background))
}

struct Placed {
    rect: graph::Rect,
    /// The block name's height. A boundary signal has none.
    name_h: Option<f32>,
    /// Set when the block is a subsystem. Port dots are relative to `rect`.
    inner: Option<Inner>,
}

#[derive(Clone)]
struct BlockLayout {
    width: f32,
    height: f32,
    name_h: f32,
    inner: Option<Inner>,
}

/// A subsystem's contents, in coordinates whose origin is the frame's
/// top left.
#[derive(Clone)]
struct Inner {
    children: Vec<ChildAt>,
    wires: Vec<WirePath>,
    input_at: Vec<(f32, f32)>,
    output_at: Vec<(f32, f32)>,
}

#[derive(Clone)]
struct ChildAt {
    x: f32,
    y: f32,
    layout: BlockLayout,
}

#[derive(Clone)]
struct WirePath {
    points: Vec<(f32, f32)>,
    label: Option<String>,
    line: usize,
    /// Where a fan-out leaves its stem. Drawn once, on top of the corner.
    junction: Option<(f32, f32)>,
}

/// Not a child block. `route` must not treat two boundary ends as one block.
const BOUNDARY: usize = usize::MAX;

fn paint(
    canvas: &mut Canvas,
    diagram: &Diagram,
    skin: &Skin,
    family: Family,
    top: f32,
) -> Result<(), Declined> {
    let measured = metrics(diagram, skin, family)?;
    let nodes: Vec<Node> = measured
        .nodes
        .iter()
        .map(|m| Node {
            width: m.0,
            height: m.1,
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
        })
        .collect();
    // A wire between two ports of one block is drawn around that block.
    // It is not an edge: a self-loop would reserve room the wire does not use.
    // The route is drawn below, to the ports. An edge only ranks the
    // blocks and widens the gap for the label, so it stays hidden.
    let mut edges = Vec::new();
    for wire in &diagram.wires {
        let from = node_index(diagram, &wire.from);
        let to = node_index(diagram, &wire.to);
        if from == to {
            continue;
        }
        edges.push(Edge {
            ends: [0.0; 2],
            from,
            to,
            label_width: label_width(wire, skin, family)?,
            label_height: 0.0,
            hidden: true,
            apart: false,
            marked: false,
            mark: 0,
            arrival: 0,
            departure: 0,
            label_before: None,
            level: None,
            tree: None,
            ranks: 1,
        });
    }
    let layout = graph::layout(&nodes, &edges, Direction::Right);
    let mut placed: Vec<Placed> = layout
        .nodes
        .into_iter()
        .zip(measured.nodes)
        .map(|(rect, (_, _, name_h))| Placed {
            rect: graph::Rect {
                x: rect.x,
                y: rect.y + top,
                w: rect.w,
                h: rect.h,
            },
            name_h,
            inner: None,
        })
        .collect();
    let n_in = diagram.inputs.len();
    for (index, layout) in measured.blocks.into_iter().enumerate() {
        placed[n_in + index].inner = layout.inner;
    }

    align_left_edges(&mut placed);
    align_placed(diagram, &mut placed);
    pull_skip_inputs(diagram, &mut placed);
    let rects: Vec<graph::Rect> = placed.iter().map(|p| p.rect).collect();
    let spines = fan_spines(diagram.wires.len(), &rects, |index| {
        let wire = &diagram.wires[index];
        (
            pin(diagram, &placed, &wire.from, true),
            pin(diagram, &placed, &wire.to, false),
            node_index(diagram, &wire.from),
        )
    });
    let gutter = rects.iter().map(|r| r.y).fold(f32::INFINITY, f32::min) - GUTTER;
    let specs: Vec<WireSpec> = diagram
        .wires
        .iter()
        .enumerate()
        .map(|(index, wire)| {
            let from_i = node_index(diagram, &wire.from);
            let to_i = node_index(diagram, &wire.to);
            let from = pin(diagram, &placed, &wire.from, true);
            let to = pin(diagram, &placed, &wire.to, false);
            let bump = diagram.wires[..index]
                .iter()
                .filter(|other| other.from == wire.from)
                .count() as f32
                * FORK;
            let lane = lane_of(&diagram.wires, index, (from_i, to_i), |other| {
                (
                    node_index(diagram, &other.from),
                    node_index(diagram, &other.to),
                )
            });
            WireSpec {
                from,
                to,
                from_i,
                to_i,
                bump,
                lane: lane.0,
                lanes: lane.1,
                spine: spines[index],
            }
        })
        .collect();
    let routed = route_all(&specs, &rects, gutter);
    let mut paths: Vec<WirePath> = diagram
        .wires
        .iter()
        .zip(routed)
        .enumerate()
        .map(|(index, (wire, points))| {
            let junction = branch_point(spines[index], &points);
            WirePath {
                points,
                label: wire.label.clone(),
                line: wire.line,
                junction,
            }
        })
        .collect();
    // A wire over the top would otherwise run through the title, which
    // occupies everything above `top`.
    let min_y = paths
        .iter()
        .flat_map(|wire| wire.points.iter())
        .map(|point| point.1)
        .chain(placed.iter().map(|item| item.rect.y))
        .fold(f32::INFINITY, f32::min);
    let shift = if min_y.is_finite() {
        (top - min_y).max(0.0)
    } else {
        0.0
    };
    if shift > 0.0 {
        for placed in &mut placed {
            placed.rect.y += shift;
        }
        for wire in &mut paths {
            for point in &mut wire.points {
                point.1 += shift;
            }
            if let Some(at) = &mut wire.junction {
                at.1 += shift;
            }
        }
    }
    // After the shift, so a jump uses the coordinates that are drawn.
    hop_paths(&mut paths);

    // Each port, block and wire named from the source (docs/adr/0037),
    // the picture drawn as a whole.
    canvas.whole();
    let names = super::names::Names::of(diagram);
    let n_blocks = diagram.blocks.len();
    for (index, port) in diagram.inputs.iter().enumerate() {
        canvas.part_at(names.input(index), Some(port.line), |canvas| {
            boundary(canvas, skin, family, port, &placed[index].rect, true)
        })?;
    }
    for (index, block) in diagram.blocks.iter().enumerate() {
        let path = &mut vec![index];
        canvas.part_at(names.block(path), Some(block.line), |canvas| {
            draw_block(
                canvas,
                (skin, family),
                block,
                &placed[n_in + index],
                (&names, path),
            )
        })?;
    }
    for (index, port) in diagram.outputs.iter().enumerate() {
        canvas.part_at(names.output(index), Some(port.line), |canvas| {
            boundary(
                canvas,
                skin,
                family,
                port,
                &placed[n_in + n_blocks + index].rect,
                false,
            )
        })?;
    }
    let mut junctions = Vec::new();
    for (index, wire) in paths.iter().enumerate() {
        canvas.part_at(names.wire(&[], index), Some(wire.line), |canvas| {
            if let Some(at) = wire.junction {
                paint_junction(canvas, skin, at, &mut junctions);
            }
            paint_path(
                canvas,
                skin,
                family,
                Layer::Lifelines,
                &wire.points,
                wire.label.as_deref(),
                wire.line,
            )
        })?;
    }
    Ok(())
}

struct Measured {
    /// `(width, height, name height)` in drawing order: inputs, blocks, outputs.
    nodes: Vec<(f32, f32, Option<f32>)>,
    blocks: Vec<BlockLayout>,
}

/// Node sizes in drawing order, and one layout per block.
fn metrics(diagram: &Diagram, skin: &Skin, family: Family) -> Result<Measured, Declined> {
    let mut nodes = Vec::new();
    // One width for the whole column, so the dots share an x and every
    // wire into the first block (and out of the last) has the same length.
    let mut inputs = Vec::new();
    for port in &diagram.inputs {
        inputs.push(boundary_size(port, skin, family)?);
    }
    let in_w = inputs.iter().map(|size| size.0).fold(0.0, f32::max);
    for (_, height) in inputs {
        nodes.push((in_w, height, None));
    }
    let mut blocks = Vec::new();
    for block in &diagram.blocks {
        let layout = measure_block(block, skin, family)?;
        nodes.push((layout.width, layout.height, Some(layout.name_h)));
        blocks.push(layout);
    }
    let mut outputs = Vec::new();
    for port in &diagram.outputs {
        outputs.push(boundary_size(port, skin, family)?);
    }
    let out_w = outputs.iter().map(|size| size.0).fold(0.0, f32::max);
    for (_, height) in outputs {
        nodes.push((out_w, height, None));
    }
    Ok(Measured { nodes, blocks })
}

fn measure_block(block: &Block, skin: &Skin, family: Family) -> Result<BlockLayout, Declined> {
    if block.blocks.is_empty() && block.wires.is_empty() {
        let (width, height, name_h) = block_size(block, skin, family)?;
        return Ok(BlockLayout {
            width,
            height,
            name_h,
            inner: None,
        });
    }
    measure_subsystem(block, skin, family)
}

fn measure_subsystem(block: &Block, skin: &Skin, family: Family) -> Result<BlockLayout, Declined> {
    let name = measured(&block.label, skin.label.bold(), family, block.line)?;
    let header = PAD_Y + name.height + NAME_GAP;
    let label_h =
        label_height(&block.inputs, skin, family)?.max(label_height(&block.outputs, skin, family)?);
    let rows = block.inputs.len().max(block.outputs.len()).max(1);
    let pitch = port_pitch(rows, label_h);
    // The first wire sits half a row below `band`. A port name reaches
    // `label_h + NAME_LIFT` above that wire, and `band` keeps it under the title.
    let lift = if label_h > 0.0 {
        label_h + NAME_LIFT
    } else {
        0.0
    };
    let band = header + (lift - pitch / 2.0).max(0.0);
    let mut kids = Vec::new();
    for child in &block.blocks {
        kids.push(measure_block(child, skin, family)?);
    }
    let nodes: Vec<Node> = kids
        .iter()
        .map(|kid| Node {
            width: kid.width,
            height: kid.height,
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
        })
        .collect();
    let mut edges = Vec::new();
    for wire in &block.wires {
        let Some(from) = child_index(&block.blocks, &wire.from) else {
            continue;
        };
        let Some(to) = child_index(&block.blocks, &wire.to) else {
            continue;
        };
        if from == to {
            continue;
        }
        edges.push(Edge {
            ends: [0.0; 2],
            from,
            to,
            label_width: label_width(wire, skin, family)?,
            label_height: 0.0,
            hidden: true,
            apart: false,
            marked: false,
            mark: 0,
            arrival: 0,
            departure: 0,
            label_before: None,
            level: None,
            tree: None,
            ranks: 1,
        });
    }
    let laid = graph::layout(&nodes, &edges, Direction::Right);
    let in_w = port_width(&block.inputs, skin, family)?;
    let out_w = port_width(&block.outputs, skin, family)?;
    // The name sits in the pad, and the wire runs under it in a straight
    // line to the inner port, so the pad is only as wide as that name.
    let left = if block.inputs.is_empty() {
        PAD_X
    } else {
        PAD_X + in_w + 8.0
    };
    let right = if block.outputs.is_empty() {
        PAD_X
    } else {
        8.0 + out_w + PAD_X
    };
    let content_h = laid.height.max(rows as f32 * pitch);
    let width = (left + laid.width + right).max(name.width + 2.0 * PAD_X);
    let mut children = Vec::new();
    for (rect, layout) in laid.nodes.into_iter().zip(kids) {
        children.push(ChildAt {
            x: left + rect.x,
            y: band + rect.y,
            layout,
        });
    }
    align_children(block, &mut children);
    let min_child = children
        .iter()
        .map(|child| child.y)
        .fold(f32::INFINITY, f32::min);
    let child_shift = if min_child.is_finite() {
        (band - min_child).max(0.0)
    } else {
        0.0
    };
    if child_shift > 0.0 {
        for child in &mut children {
            child.y += child_shift;
        }
    }
    align_left_edges_at(&mut children);
    let mut input_at: Vec<(f32, f32)> = centers_at(block.inputs.len(), rows, band, pitch)
        .into_iter()
        .map(|y| (0.0, y))
        .collect();
    let mut output_at: Vec<(f32, f32)> = centers_at(block.outputs.len(), rows, band, pitch)
        .into_iter()
        .map(|y| (width, y))
        .collect();
    snap_frame_dots(block, &children, &mut input_at, &mut output_at);
    let rects: Vec<graph::Rect> = children
        .iter()
        .map(|child| graph::Rect {
            x: child.x,
            y: child.y,
            w: child.layout.width,
            h: child.layout.height,
        })
        .collect();
    let gutter = rects
        .iter()
        .map(|rect| rect.y)
        .fold(f32::INFINITY, f32::min);
    let gutter = if gutter.is_finite() {
        gutter - GUTTER
    } else {
        band - GUTTER
    };
    let spines = fan_spines(block.wires.len(), &rects, |index| {
        let wire = &block.wires[index];
        (
            inner_pin(block, &children, &input_at, &output_at, &wire.from, true),
            inner_pin(block, &children, &input_at, &output_at, &wire.to, false),
            end_index(&block.blocks, &wire.from),
        )
    });
    let specs: Vec<WireSpec> = block
        .wires
        .iter()
        .enumerate()
        .map(|(index, wire)| {
            let from = inner_pin(block, &children, &input_at, &output_at, &wire.from, true);
            let to = inner_pin(block, &children, &input_at, &output_at, &wire.to, false);
            let bump = block.wires[..index]
                .iter()
                .filter(|other| other.from == wire.from)
                .count() as f32
                * FORK;
            let ends = (
                end_index(&block.blocks, &wire.from),
                end_index(&block.blocks, &wire.to),
            );
            let lane = lane_of(&block.wires, index, ends, |other| {
                (
                    end_index(&block.blocks, &other.from),
                    end_index(&block.blocks, &other.to),
                )
            });
            WireSpec {
                from,
                to,
                from_i: ends.0,
                to_i: ends.1,
                bump,
                lane: lane.0,
                lanes: lane.1,
                spine: spines[index],
            }
        })
        .collect();
    let routed = route_all(&specs, &rects, gutter);
    let mut wires: Vec<WirePath> = block
        .wires
        .iter()
        .zip(routed)
        .enumerate()
        .map(|(index, (wire, points))| {
            let junction = branch_point(spines[index], &points);
            WirePath {
                points,
                label: wire.label.clone(),
                line: wire.line,
                junction,
            }
        })
        .collect();
    // Keep every wire below the block's name.
    let mut min_x = 0.0_f32;
    let mut min_y = band;
    let mut max_x = width;
    let mut max_y = band + content_h;
    for child in &children {
        max_y = max_y.max(child.y + child.layout.height);
    }
    for wire in &wires {
        for point in &wire.points {
            min_x = min_x.min(point.0);
            min_y = min_y.min(point.1);
            max_x = max_x.max(point.0);
            max_y = max_y.max(point.1);
        }
    }
    let shift_x = (-min_x).max(0.0);
    let shift_y = (band - min_y).max(0.0);
    if shift_x > 0.0 || shift_y > 0.0 {
        for child in &mut children {
            child.x += shift_x;
            child.y += shift_y;
        }
        for dot in &mut input_at {
            dot.0 += shift_x;
            dot.1 += shift_y;
        }
        for dot in &mut output_at {
            dot.0 += shift_x;
            dot.1 += shift_y;
        }
        for wire in &mut wires {
            for point in &mut wire.points {
                point.0 += shift_x;
                point.1 += shift_y;
            }
            if let Some(at) = &mut wire.junction {
                at.0 += shift_x;
                at.1 += shift_y;
            }
        }
    }
    // The jump bulges past the straight stub. The frame has to contain it.
    hop_paths(&mut wires);
    let mut right = (max_x + shift_x).max(width + shift_x);
    let mut bottom = max_y + shift_y;
    for wire in &wires {
        for &(x, y) in &wire.points {
            right = right.max(x);
            bottom = bottom.max(y);
        }
    }
    Ok(BlockLayout {
        width: right,
        height: bottom + PAD_Y,
        name_h: name.height,
        inner: Some(Inner {
            children,
            wires,
            input_at,
            output_at,
        }),
    })
}

fn label_height(ports: &[Port], skin: &Skin, family: Family) -> Result<f32, Declined> {
    let mut height = 0.0_f32;
    for port in ports {
        height = height.max(measured(&port.name, skin.label, family, port.line)?.height);
    }
    Ok(height)
}

fn child_index(blocks: &[Block], end: &End) -> Option<usize> {
    match end {
        End::Port { block, .. } => blocks.iter().position(|b| b.name == block.as_str()),
        End::Boundary(_) => None,
    }
}

fn end_index(blocks: &[Block], end: &End) -> usize {
    child_index(blocks, end).unwrap_or(BOUNDARY)
}

fn inner_pin(
    block: &Block,
    children: &[ChildAt],
    input_at: &[(f32, f32)],
    output_at: &[(f32, f32)],
    end: &End,
    source: bool,
) -> (f32, f32) {
    match end {
        End::Boundary(name) => {
            let (ports, dots) = if source {
                (&block.inputs, input_at)
            } else {
                (&block.outputs, output_at)
            };
            let at = ports
                .iter()
                .position(|port| port.name == name.as_str())
                .expect("a boundary end was declared");
            dots[at]
        }
        End::Port { block: name, port } => {
            let index = block
                .blocks
                .iter()
                .position(|child| child.name == name.as_str())
                .expect("a block end was declared");
            let child = &children[index];
            port_dot(
                &block.blocks[index],
                &child.layout,
                (child.x, child.y),
                port,
                source,
            )
        }
    }
}

fn port_dot(
    block: &Block,
    layout: &BlockLayout,
    origin: (f32, f32),
    port: &str,
    source: bool,
) -> (f32, f32) {
    if let Some(inner) = &layout.inner {
        let (ports, dots) = if source {
            (&block.outputs, &inner.output_at)
        } else {
            (&block.inputs, &inner.input_at)
        };
        let at = ports
            .iter()
            .position(|item| item.name == port)
            .expect("a port end was declared");
        return (origin.0 + dots[at].0, origin.1 + dots[at].1);
    }
    let rows = block.inputs.len().max(block.outputs.len()).max(1);
    let band = origin.1 + PAD_Y + layout.name_h + NAME_GAP;
    let (ports, x) = if source {
        (&block.outputs, origin.0 + layout.width)
    } else {
        (&block.inputs, origin.0)
    };
    let ys = centers_at(ports.len(), rows, band, port_pitch(rows, layout.name_h));
    let at = ports
        .iter()
        .position(|item| item.name == port)
        .expect("a port end was declared");
    (x, ys[at])
}

fn boundary_size(port: &Port, skin: &Skin, family: Family) -> Result<(f32, f32), Declined> {
    let text = measured(&port.name, skin.label, family, port.line)?;
    Ok((text.width + SIGNAL_GAP, text.height.max(PITCH)))
}

fn block_size(block: &Block, skin: &Skin, family: Family) -> Result<(f32, f32, f32), Declined> {
    let name = measured(&block.label, skin.label.bold(), family, block.line)?;
    let in_w = port_width(&block.inputs, skin, family)?;
    let out_w = port_width(&block.outputs, skin, family)?;
    let rows = block.inputs.len().max(block.outputs.len()).max(1);
    let pitch = port_pitch(rows, name.height);
    let width = (PAD_X + in_w.max(NAME_ROOM) + PORT_GAP + out_w.max(NAME_ROOM) + PAD_X)
        .max(name.width + 2.0 * PAD_X);
    let height = PAD_Y + name.height + NAME_GAP + rows as f32 * pitch + PAD_Y;
    Ok((width, height, name.height))
}

fn port_width(ports: &[Port], skin: &Skin, family: Family) -> Result<f32, Declined> {
    let mut width = 0.0_f32;
    for port in ports {
        width = width.max(measured(&port.name, skin.label, family, port.line)?.width);
    }
    Ok(width)
}

fn label_width(wire: &Wire, skin: &Skin, family: Family) -> Result<f32, Declined> {
    match &wire.label {
        Some(text) => Ok(measured(text, skin.arrow_font, family, wire.line)?.width),
        None => Ok(0.0),
    }
}

fn node_index(diagram: &Diagram, end: &End) -> usize {
    match end {
        End::Boundary(name) => {
            if let Some(index) = diagram.inputs.iter().position(|p| p.name == name.as_str()) {
                return index;
            }
            let index = diagram
                .outputs
                .iter()
                .position(|p| p.name == name.as_str())
                .expect("a boundary end was declared");
            diagram.inputs.len() + diagram.blocks.len() + index
        }
        End::Port { block, .. } => {
            let index = diagram
                .blocks
                .iter()
                .position(|b| b.name == block.as_str())
                .expect("a block end was declared");
            diagram.inputs.len() + index
        }
    }
}

fn boundary(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    port: &Port,
    rect: &graph::Rect,
    input: bool,
) -> Result<(), Declined> {
    let label = measured(&port.name, skin.label, family, port.line)?;
    let cy = rect.y + rect.h / 2.0;
    let text_y = rect.y + (rect.h - label.height) / 2.0;
    let dot = (DOT, DOT);
    if input {
        // Right edge against the dot, so a short name keeps the same gap as a long one.
        canvas.text(
            Layer::Front,
            &label,
            (rect.x + rect.w - SIGNAL_GAP, text_y),
            Align::Right,
        );
        canvas.ellipse(
            Layer::Front,
            (rect.x + rect.w, cy),
            dot,
            Some(skin.border),
            None,
        );
    } else {
        canvas.ellipse(Layer::Front, (rect.x, cy), dot, Some(skin.border), None);
        canvas.text(
            Layer::Front,
            &label,
            (rect.x + SIGNAL_GAP, text_y),
            Align::Left,
        );
    }
    Ok(())
}

/// `block` where it is `placed`; `path` is where it is in the tree, by
/// which `names` names what it holds.
fn draw_block(
    canvas: &mut Canvas,
    (skin, family): (&Skin, Family),
    block: &Block,
    placed: &Placed,
    (names, path): (&super::names::Names, &mut Vec<usize>),
) -> Result<(), Declined> {
    if placed.inner.is_some() {
        return draw_frame(canvas, (skin, family), block, placed, (names, path));
    }
    let rect = placed.rect;
    canvas.rect(
        Layer::Frames,
        (rect.x, rect.y, rect.w, rect.h),
        skin.round,
        Some(skin.fill),
        Some(Stroke::new(skin.border, 1.0)),
    );
    let name = measured(&block.label, skin.label.bold(), family, block.line)?;
    canvas.text(
        Layer::Front,
        &name,
        (rect.x + rect.w / 2.0, rect.y + PAD_Y),
        Align::Center,
    );
    let rows = block.inputs.len().max(block.outputs.len()).max(1);
    let band = rect.y + PAD_Y + placed.name_h.unwrap_or(name.height) + NAME_GAP;
    let pitch = port_pitch(rows, placed.name_h.unwrap_or(name.height));
    paint_ports(
        canvas,
        skin,
        family,
        &block.inputs,
        &centers_at(block.inputs.len(), rows, band, pitch),
        rect.x,
        true,
    )?;
    paint_ports(
        canvas,
        skin,
        family,
        &block.outputs,
        &centers_at(block.outputs.len(), rows, band, pitch),
        rect.x + rect.w,
        false,
    )?;
    Ok(())
}

fn draw_frame(
    canvas: &mut Canvas,
    (skin, family): (&Skin, Family),
    block: &Block,
    placed: &Placed,
    (names, path): (&super::names::Names, &mut Vec<usize>),
) -> Result<(), Declined> {
    let inner = placed.inner.as_ref().expect("a frame has contents");
    let rect = placed.rect;
    canvas.rect(
        Layer::Frames,
        (rect.x, rect.y, rect.w, rect.h),
        skin.round,
        Some(skin.fill),
        Some(Stroke::new(skin.border, 1.0)),
    );
    let name = measured(&block.label, skin.label.bold(), family, block.line)?;
    canvas.text(
        Layer::Front,
        &name,
        (rect.x + rect.w / 2.0, rect.y + PAD_Y),
        Align::Center,
    );
    for (index, (child, at)) in block.blocks.iter().zip(&inner.children).enumerate() {
        let child_placed = Placed {
            rect: graph::Rect {
                x: rect.x + at.x,
                y: rect.y + at.y,
                w: at.layout.width,
                h: at.layout.height,
            },
            name_h: Some(at.layout.name_h),
            inner: at.layout.inner.clone(),
        };
        path.push(index);
        let name = names.block(path).to_owned();
        canvas.part_at(&name, Some(child.line), |canvas| {
            draw_block(canvas, (skin, family), child, &child_placed, (names, path))
        })?;
        path.pop();
    }
    let mut junctions = Vec::new();
    for (at, wire) in inner.wires.iter().enumerate() {
        let points: Vec<(f32, f32)> = wire
            .points
            .iter()
            .map(|(x, y)| (rect.x + x, rect.y + y))
            .collect();
        canvas.part_at(names.wire(path, at), Some(wire.line), |canvas| {
            // Above the frame fill, which would hide a wire on the lifeline
            // layer.
            paint_path(
                canvas,
                skin,
                family,
                Layer::Bars,
                &points,
                wire.label.as_deref(),
                wire.line,
            )?;
            if let Some((x, y)) = wire.junction {
                paint_junction(canvas, skin, (rect.x + x, rect.y + y), &mut junctions);
            }
            Ok(())
        })?;
    }
    paint_frame_ports(
        canvas,
        skin,
        family,
        &block.inputs,
        &inner.input_at,
        rect,
        true,
    )?;
    paint_frame_ports(
        canvas,
        skin,
        family,
        &block.outputs,
        &inner.output_at,
        rect,
        false,
    )
}

fn paint_frame_ports(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    ports: &[Port],
    dots: &[(f32, f32)],
    rect: graph::Rect,
    input: bool,
) -> Result<(), Declined> {
    for (port, &(dx, dy)) in ports.iter().zip(dots) {
        let x = rect.x + dx;
        let y = rect.y + dy;
        canvas.ellipse(Layer::Front, (x, y), (DOT, DOT), Some(skin.border), None);
        let label = measured(&port.name, skin.label, family, port.line)?;
        let (at, align) = if input {
            (x + 8.0, Align::Left)
        } else {
            (x - 8.0, Align::Right)
        };
        canvas.text(
            Layer::Front,
            &label,
            (at, y - label.height - NAME_LIFT),
            align,
        );
    }
    Ok(())
}

fn paint_ports(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    ports: &[Port],
    ys: &[f32],
    edge: f32,
    input: bool,
) -> Result<(), Declined> {
    for (port, &y) in ports.iter().zip(ys) {
        canvas.ellipse(Layer::Front, (edge, y), (DOT, DOT), Some(skin.border), None);
        let label = measured(&port.name, skin.label, family, port.line)?;
        let (x, align) = if input {
            (edge + 8.0, Align::Left)
        } else {
            (edge - 8.0, Align::Right)
        };
        canvas.text(Layer::Front, &label, (x, y - label.height / 2.0), align);
    }
    Ok(())
}

/// Row spacing. One port keeps [`PITCH`]. Several names sit between the
/// wires, with [`NAME_LIFT`] under the name and [`PORT_CLEAR`] above it.
fn port_pitch(rows: usize, label_h: f32) -> f32 {
    if rows > 1 {
        (label_h + NAME_LIFT + PORT_CLEAR).max(PITCH)
    } else {
        PITCH
    }
}

fn centers_at(n: usize, rows: usize, top: f32, pitch: f32) -> Vec<f32> {
    let offset = (rows - n) as f32 * pitch / 2.0;
    (0..n)
        .map(|i| top + offset + (i as f32 + 0.5) * pitch)
        .collect()
}

fn paint_path(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    layer: Layer,
    points: &[(f32, f32)],
    label: Option<&str>,
    line: usize,
) -> Result<(), Declined> {
    if points.len() < 2 {
        return Ok(());
    }
    let head = shaft_and_head(points);
    canvas.polyline(layer, &head.shaft, skin.arrow);
    paint_head(canvas, skin, head.tip, head.dir, head.travel);
    if let Some(text) = label {
        let label = measured(text, skin.arrow_font, family, line)?;
        if let Some((a, b)) = longest_horizontal(&head.shaft) {
            let x = (a.0 + b.0) / 2.0;
            let y = a.1 - label.height - NAME_LIFT;
            canvas.text(Layer::Front, &label, (x, y), Align::Center);
        }
    }
    Ok(())
}

fn pin(diagram: &Diagram, placed: &[Placed], end: &End, source: bool) -> (f32, f32) {
    let index = node_index(diagram, end);
    let rect = placed[index].rect;
    match end {
        End::Boundary(_) => {
            let y = rect.y + rect.h / 2.0;
            let x = if source { rect.x + rect.w } else { rect.x };
            (x, y)
        }
        End::Port { block, port } => {
            let found = diagram
                .blocks
                .iter()
                .find(|b| b.name == block.as_str())
                .expect("a block end was declared");
            if let Some(inner) = &placed[index].inner {
                let (ports, dots) = if source {
                    (&found.outputs, &inner.output_at)
                } else {
                    (&found.inputs, &inner.input_at)
                };
                let at = ports
                    .iter()
                    .position(|p| p.name == port.as_str())
                    .expect("a port end was declared");
                return (rect.x + dots[at].0, rect.y + dots[at].1);
            }
            let name_h = placed[index].name_h.unwrap_or(0.0);
            let rows = found.inputs.len().max(found.outputs.len()).max(1);
            let band = rect.y + PAD_Y + name_h + NAME_GAP;
            let (ports, x) = if source {
                (&found.outputs, rect.x + rect.w)
            } else {
                (&found.inputs, rect.x)
            };
            let ys = centers_at(ports.len(), rows, band, port_pitch(rows, name_h));
            let at = ports
                .iter()
                .position(|p| p.name == port.as_str())
                .expect("a port end was declared");
            (x, ys[at])
        }
    }
}

fn measured(text: &str, font: Font, family: Family, line: usize) -> Result<text::Block, Declined> {
    text::block(text, font, family).map_err(|reason| Declined::at(line, reason))
}
