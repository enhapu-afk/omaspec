//! Subgraphs laid out with what is around them ([`open`]). A subgraph with
//! a direction of its own stays a box, laid out on its own.

use std::collections::HashMap;

use omaspec_uml::graph::open::{self, Line, Nested};
use omaspec_uml::graph::{self, Rect};
use omaspec_uml::{Block, Family, Font};

use super::{
    COMP_PAD, Flip, Item, Look, Measured, Member, Palette, Placed, Scene, Spot, Tree, axes, caps,
    edge_look, measure_edge, measure_member, nest, shape,
};

/// Lays the container at `spot` out, and every subgraph it opens with it.
pub(super) fn layout_open(
    tree: &Tree,
    spot: Spot,
    palette: &Palette,
    family: Family,
) -> Option<Scene> {
    open::layout(&Charts::new(tree, palette, family), spot).ok()
}

/// A flowchart's containers, with what each holds and the edges of mmdr's
/// graph each draws.
struct Charts<'a> {
    tree: &'a Tree<'a>,
    palette: &'a Palette,
    family: Family,
    members: HashMap<Spot, Vec<Member>>,
    /// How deep each container lies.
    depths: HashMap<Spot, usize>,
    /// The edges each container draws, in the order of the graph.
    edges: HashMap<Spot, Vec<usize>>,
}

impl<'a> Charts<'a> {
    fn new(tree: &'a Tree<'a>, palette: &'a Palette, family: Family) -> Charts<'a> {
        let members = tree
            .spots
            .values()
            .map(|&spot| (spot, tree.members(spot)))
            .collect();
        let depths = tree
            .spots
            .iter()
            .map(|(path, &spot)| (spot, path.len()))
            .collect();
        let mut edges: HashMap<Spot, Vec<usize>> = HashMap::new();
        for (index, meet) in tree.meets.iter().enumerate() {
            if !meet.inward {
                edges.entry(meet.spot).or_default().push(index);
            }
        }
        Charts {
            tree,
            palette,
            family,
            members,
            depths,
            edges,
        }
    }

    fn member(&self, spot: Spot, index: usize) -> Option<&Member> {
        self.members.get(&spot)?.get(index)
    }

    fn edges(&self, spot: Spot) -> &[usize] {
        self.edges.get(&spot).map_or(&[], Vec::as_slice)
    }
}

impl Nested for Charts<'_> {
    type Container = Spot;
    type Item = Item;
    type Look = Look;
    type Error = ();

    fn members(&self, spot: Spot) -> usize {
        self.members.get(&spot).map_or(0, Vec::len)
    }

    fn inner(&self, spot: Spot, index: usize) -> Option<Spot> {
        let Member::Group(group) = self.member(spot, index)? else {
            return None;
        };
        let inner = Spot::In(*group);
        let opens = self.members(inner) > 0 && self.tree.flow(inner) == self.tree.flow(spot);
        opens.then_some(inner)
    }

    fn holds(&self, spot: Spot) -> Vec<graph::hold::Held> {
        self.tree.held.get(&spot).cloned().unwrap_or_default()
    }

    fn bundled(&self, _spot: Spot) -> bool {
        self.tree.bundled
    }

    fn apart_at(&self, spot: Spot) -> Vec<usize> {
        self.tree.apart.get(&spot).cloned().unwrap_or_default()
    }

    /// Every shape that is not flat has an outline its lines are clipped
    /// to ([`Nested::clip`]), at the middle of a side as anywhere.
    fn round(&self, _spot: Spot, _index: usize) -> bool {
        true
    }

    fn spacing(&self) -> graph::Spacing {
        self.palette.spacing
    }

    fn flow(&self, spot: Spot) -> (graph::Direction, bool) {
        let (axis, flip) = axes(self.tree.flow(spot));
        (axis, !matches!(flip, Flip::No))
    }

    fn lines(&self, spot: Spot) -> Vec<Line> {
        let edges = self.edges(spot);
        if edges.is_empty()
            && let Spot::In(group) = spot
            && self.tree.graph.subgraphs[group].direction.is_some()
        {
            // A subgraph with an explicit `direction` and no internal edges
            // (REQ-184): chain its members in source order with hidden
            // ranking edges so `direction LR` lays them out left-to-right
            // instead of stacking them in rank 0. Skip if the subgraph opens
            // into a same-direction parent and external edges already attach
            // to its members.
            let sub = &self.tree.graph.subgraphs[group];
            let parent_flow =
                self.tree.parent[group].map_or(self.tree.graph.direction, |up| self.tree.flows[up]);
            let self_loop = sub.id.as_deref().is_some_and(|id| {
                self.tree
                    .graph
                    .edges
                    .iter()
                    .enumerate()
                    .any(|(i, e)| !self.tree.meets[i].hidden && e.from == id && e.to == id)
            });
            let opens = !self_loop && self.tree.flow(spot) == parent_flow;
            let child_sub_ids: Vec<&str> = self
                .members
                .get(&spot)
                .into_iter()
                .flatten()
                .filter_map(|m| match m {
                    Member::Group(child) => self.tree.graph.subgraphs[*child].id.as_deref(),
                    _ => None,
                })
                .collect();
            let member_has_edge = opens
                && self.tree.graph.edges.iter().enumerate().any(|(i, edge)| {
                    !self.tree.meets[i].hidden
                        && (sub.nodes.iter().any(|n| n == &edge.from || n == &edge.to)
                            || child_sub_ids
                                .iter()
                                .any(|&id| id == edge.from || id == edge.to))
                });
            let count = self.members(spot);
            if !member_has_edge && count > 1 {
                return (0..count - 1)
                    .map(|i| Line {
                        from: vec![i],
                        to: vec![i + 1],
                        hidden: true,
                        against: false,
                    })
                    .collect();
            }
        }
        let depth = self.depths.get(&spot).copied().unwrap_or(0);
        let below = |id: &String| {
            self.tree
                .paths
                .get(id)
                .and_then(|path| path.get(depth..))
                .map_or_else(Vec::new, <[usize]>::to_vec)
        };
        edges
            .iter()
            .map(|&index| {
                let meet = &self.tree.meets[index];
                let edge = &self.tree.graph.edges[index];
                let (from, to) = if meet.crossing {
                    (below(&edge.from), below(&edge.to))
                } else {
                    (vec![meet.from], vec![meet.to])
                };
                Line {
                    from,
                    to,
                    hidden: meet.hidden,
                    against: false,
                }
            })
            .collect()
    }

    fn measure(&self, spot: Spot, index: usize, open: bool) -> Result<Measured, ()> {
        let measured = match self.member(spot, index).ok_or(())? {
            Member::Group(group) if open => {
                super::measure_group(self.tree, *group, self.palette, self.family, true)
            }
            member => measure_member(self.tree, member, self.palette, self.family),
        };
        measured.ok_or(())
    }

    fn frame(&self, spot: Spot, item: &Measured) -> graph::Frame {
        let (_, flip) = axes(self.tree.flow(spot));
        frame_of(item, flip)
    }

    fn line(&self, spot: Spot, index: usize) -> Result<(Block, Look), ()> {
        let Some(&edge) = self.edges(spot).get(index) else {
            return Ok((
                Block::empty(),
                Look {
                    edge: usize::MAX,
                    stroke: omaspec_uml::Stroke::new(self.palette.line, 1.0),
                    caps: (super::Cap::None, super::Cap::None),
                },
            ));
        };
        let (stroke, color) = edge_look(self.tree.graph, edge, self.palette).ok_or(())?;
        let label = measure_edge(
            self.tree,
            edge,
            Font::new(self.palette.size, color),
            self.family,
            self.palette,
        );
        let caps = caps(&self.tree.graph.edges[edge]);
        Ok((label, Look { edge, stroke, caps }))
    }

    /// The cap at the end the line arrives at, and its stroke.
    fn arrival(&self, look: &Look) -> u32 {
        graph::arrival(look.caps.1, &look.stroke)
    }

    fn min_ranks(&self, spot: Spot, index: usize) -> u8 {
        self.edges(spot)
            .get(index)
            .and_then(|&edge| self.tree.ranks.get(edge).copied())
            .unwrap_or(1)
    }

    fn label_before(&self, spot: Spot, index: usize) -> Option<bool> {
        self.edges(spot)
            .get(index)
            .and_then(|&edge| self.tree.labels.get(edge).copied().flatten())
    }

    fn settle(&self, item: &mut Measured, rect: Rect) {
        if item.item.nested {
            let ox = rect.x + (rect.w - item.item.aside - item.children.width) / 2.0;
            let oy = rect.y + COMP_PAD + item.item.header_h + item.item.gap;
            item.children.offset(ox, oy);
        }
    }

    fn clip(&self, end: &Placed, points: &mut [(f32, f32)], at_start: bool) {
        if let Some(outline) = end.item.kind.outline(end.rect) {
            shape::clip(points, &outline, at_start);
        }
    }

    fn band(&self, node: &Placed) -> Rect {
        nest::cluster_title(node).unwrap_or(Rect {
            h: COMP_PAD + node.item.header_h,
            ..node.rect
        })
    }
}

/// The room an opened subgraph keeps around what it holds, as
/// [`super::measure_group`] sizes one around a layout of its own; the room
/// for the title comes first along the flow, so a mirrored flow takes it
/// from the other end. Lines from above pass beside the title, unless the
/// flow is mirrored.
fn frame_of(item: &Measured, flip: Flip) -> graph::Frame {
    let item = &item.item;
    let header_w = item
        .description
        .iter()
        .map(|block| block.width)
        .fold(item.title.width, f32::max);
    // The gap under the title, wider where a line starts there.
    let gap = item.gap.max(super::COMP_GAP);
    let (top, bottom) = (COMP_PAD + item.header_h + gap, COMP_PAD);
    let (top, bottom) = match flip {
        Flip::Y => (bottom, top),
        _ => (top, bottom),
    };
    let width = item.title.width + 2.0 * nest::TITLE_AIR + 4.0;
    let name = match flip {
        Flip::Y => graph::Name::default(),
        _ => graph::Name {
            share: 0.5,
            offset: -width / 2.0,
            width,
            height: COMP_PAD + item.header_h,
        },
    };
    graph::Frame {
        parent: None,
        top,
        bottom,
        left: COMP_PAD,
        // The lane a line from the title past another node runs down.
        right: COMP_PAD + item.aside,
        min_width: header_w + COMP_PAD * 2.0 + item.aside,
        name,
    }
}
