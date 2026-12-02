//! Containers laid out with what is around them ([`open`]). A package,
//! node or frame with a line from itself to itself stays a box, laid out
//! on its own.

use super::super::{Head, Link};
use super::{
    Block, Declined, Direction, Draft, Family, Group, Item, Look, Measured, NOTE_GAP, Placed, Rect,
    Scene, Side, Skin, arrow_stroke_and_colors, card_rects, child_origin, containers, frame_of,
    graph, graph_direction, legible_on, link_blocks, measure_element, name_band, note_colors,
    note_size, onto_tab, place_notes, tab_of,
};
use crate::graph::open::{self, Line, Nested, Room};

/// Lays `group` out, and every container it opens with it.
/// `outer`: the diagram's own, over which nothing lies but its title.
pub(super) fn layout_group(
    group: &Group,
    skin: &Skin,
    family: Family,
    outer: bool,
) -> Result<Scene, Declined> {
    if group.nodes.is_empty() {
        return Ok(Scene::empty());
    }
    let outer = outer.then_some(group);
    open::layout(
        &Elements {
            skin,
            family,
            outer,
        },
        group,
    )
}

/// The elements of one diagram, in its skin.
struct Elements<'a> {
    skin: &'a Skin,
    family: Family,
    /// The diagram's own group, laid out here: no head lies over it.
    outer: Option<&'a Group>,
}

impl Elements<'_> {
    /// The note `index` of `group`, measured.
    fn draft(&self, group: &Group, index: usize) -> Result<Draft, Declined> {
        let note = &group.notes[index];
        if note.target >= group.nodes.len() {
            return Err(Declined::at(note.line, "a note needs an element"));
        }
        let colors = note_colors(note, &self.skin.note)?;
        // On a fill of its own its words are moved until they read.
        let mut font = self.skin.note.font;
        if note.fill.is_some()
            && let Some(own) = colors
        {
            legible_on(&mut font, &crate::color::grounds(own.fill, own.gradient));
        }
        // A note's words are its line's, from the line it begins on.
        let text = note.text.measure_written(font, self.family)?;
        let (w, h) = note_size(&text);
        // A member's row among the members' rows: one for each member
        // before it that draws one.
        let row = note.member.map(|member| {
            use crate::structure::Member;
            let members = &group.nodes[note.target].members;
            members[..member.min(members.len())]
                .iter()
                .filter(|m| match m {
                    Member::Text { text, .. } | Member::Heading(text) => !text.value.is_empty(),
                    Member::Rule(_) => true,
                })
                .count()
        });
        Ok(Draft {
            target: note.target,
            row,
            side: note.side,
            w,
            h,
            text,
            line: note.line,
            colors,
        })
    }
}

impl<'a> Nested for Elements<'a> {
    type Container = &'a Group;
    type Item = Item;
    type Look = Look;
    type Error = Declined;

    fn members(&self, group: &'a Group) -> usize {
        group.nodes.len()
    }

    fn inner(&self, group: &'a Group, index: usize) -> Option<&'a Group> {
        let node = group.nodes.get(index)?;
        node.composite.then_some(&node.children)
    }

    fn holds(&self, group: &'a Group) -> Vec<graph::hold::Held> {
        group.held.clone()
    }

    fn bundled(&self, group: &'a Group) -> bool {
        group.bundled
    }

    fn apart_at(&self, group: &'a Group) -> Vec<usize> {
        group.apart.clone()
    }

    /// The lines of a use case share its sides, each heading for its
    /// other end, and end on its ellipse ([`Self::clip`]).
    fn shares(&self, group: &'a Group, index: usize) -> bool {
        group
            .nodes
            .get(index)
            .is_some_and(|node| node.shape == super::Shape::UseCase && !node.composite)
    }

    fn marked(&self, group: &'a Group, index: usize) -> bool {
        let arrow = match group.edges.get(index) {
            Some(edge) => edge,
            None => match group.crossings.get(index - group.edges.len()) {
                Some(crossing) => &crossing.arrow,
                None => return false,
            },
        };
        let written = |text: &Option<crate::common::Text>| {
            text.as_ref().is_some_and(|text| !text.value.is_empty())
        };
        // A qualifier, as a multiplicity, keeps its line out of a trunk;
        // so does a circle against the box, an interface of its own.
        let circled = [arrow.from_head, arrow.to_head]
            .iter()
            .any(|head| matches!(head, Head::Ball | Head::Socket));
        written(&arrow.from_card)
            || written(&arrow.to_card)
            || arrow.qualifiers.iter().any(written)
            || circled
    }

    fn end_mark(&self, look: &Look) -> u8 {
        let width = super::mark_width(look.from_head).max(super::mark_width(look.to_head));
        width.ceil() as u8
    }

    /// The head at the end the line arrives at, its stroke, and whether
    /// it keeps its line's color ([`Look::own_color`]).
    fn arrival(&self, look: &Look) -> u32 {
        graph::arrival((look.to_head, look.own_color), &look.stroke)
    }

    /// A line with a head where it starts, as `Base <|-- Kind`, arrives
    /// at that box as one written the other way round would.
    fn departure(&self, look: &Look) -> u32 {
        match look.from_head {
            Head::None => 0,
            head => graph::arrival(head, &look.stroke),
        }
    }

    fn flow(&self, group: &'a Group) -> (graph::Direction, bool) {
        (graph_direction(group.direction), false)
    }

    fn lines(&self, group: &'a Group) -> Vec<Line> {
        // A line against the flow is turned when it is read, its heads
        // with it.
        let edges = group.edges.iter().map(|edge| Line {
            from: vec![edge.from],
            to: vec![edge.to],
            hidden: false,
            against: false,
        });
        let crossings = group.crossings.iter().map(|crossing| Line {
            from: crossing.from.clone(),
            to: crossing.to.clone(),
            hidden: false,
            against: false,
        });
        edges.chain(crossings).collect()
    }

    fn measure(&self, group: &'a Group, index: usize, open: bool) -> Result<Measured, Declined> {
        let mut measured = measure_element(
            &group.nodes[index],
            self.skin,
            self.family,
            open,
            group.direction,
        )?;
        measured.item.name_before = name_before(group, index);
        if measured.item.composite {
            let (inward_gap, aside, min_w) = inward_room(group, index, self.skin, self.family)?;
            if inward_gap > measured.item.gap {
                let extra = inward_gap - measured.item.gap;
                measured.item.gap = inward_gap;
                measured.height += extra;
            }
            if aside > 0.0 {
                measured.item.aside = aside;
                measured.width += aside;
            }
            if min_w > 0.0 {
                measured.item.inward_min_w = min_w;
                measured.width = measured.width.max(min_w);
            }
        }
        // As wide as the qualifiers on one side of it, side by side, as
        // PlantUML widens a box for them (as high, in a flow to the right).
        let room = qualified_room(group, index, self.skin, self.family)?;
        match group.direction {
            Direction::Down => measured.width = measured.width.max(room),
            Direction::Right => measured.height = measured.height.max(room),
        }
        Ok(measured)
    }

    fn frame(&self, _group: &'a Group, item: &Measured) -> graph::Frame {
        frame_of(&item.item, self.skin)
    }

    fn level(&self, group: &'a Group, index: usize) -> Option<bool> {
        match group.edges.get(index) {
            Some(edge) => edge.level,
            None => group.crossings.get(index - group.edges.len())?.arrow.level,
        }
    }

    /// Under `groupInheritance`, the lines up into one box under a
    /// triangle, alike and without words, share their stem when there
    /// are as many as it says.
    fn tree(&self, group: &'a Group, index: usize) -> Option<graph::Tree> {
        let least = self.skin.group_inheritance;
        if least == 0 {
            return None;
        }
        let edge = group.edges.get(index)?;
        let (parent, at_from) = inherits(edge)?;
        let look = |link: &'a Link| (link.dash, &link.color, link.bold);
        // The looks of the lines up into that box, in the order written:
        // a tree's key is its look's place among them.
        let mut looks = Vec::new();
        let mut count = 0;
        for other in &group.edges {
            if inherits(other).is_some_and(|(p, _)| p == parent) {
                if !looks.contains(&look(other)) {
                    looks.push(look(other));
                }
                count += usize::from(look(other) == look(edge));
            }
        }
        let key = looks.iter().position(|seen| *seen == look(edge))?;
        (count >= least.max(2)).then_some(graph::Tree {
            key: u8::try_from(key).ok()?,
            at_from,
        })
    }

    /// A qualifier's box, along the line: its width where the line runs
    /// across, its height where it runs up or down.
    fn ends(&self, look: &Look, level: bool, axis: graph::Direction) -> [f32; 2] {
        let across = level == (axis == graph::Direction::Down);
        look.qualifiers.each_ref().map(|block| {
            let (w, h) = super::qualifier::size(block);
            match block.is_empty() {
                true => 0.0,
                false if across => w,
                false => h,
            }
        })
    }

    fn label_before(&self, group: &'a Group, index: usize) -> Option<bool> {
        match group.edges.get(index) {
            Some(edge) => edge.label_before,
            None => {
                group
                    .crossings
                    .get(index - group.edges.len())?
                    .arrow
                    .label_before
            }
        }
    }

    fn line(&self, group: &'a Group, index: usize) -> Result<(Block, Look), Declined> {
        let arrow = match group.edges.get(index) {
            Some(edge) => edge,
            None => &group.crossings[index - group.edges.len()].arrow,
        };
        if arrow.from >= group.nodes.len() || arrow.to >= group.nodes.len() {
            return Err(Declined::at(arrow.line, "a line needs two elements"));
        }
        let blocks = link_blocks(arrow, self.skin, self.family)?;
        let (stroke, colors) = arrow_stroke_and_colors(self.skin, arrow)?;
        let look = Look {
            note: blocks.note,
            qualifiers: blocks.qualifiers,
            colors,
            ..Look::of(arrow, blocks.from_card, blocks.to_card, stroke)
        };
        Ok((blocks.label, look))
    }

    /// Room kept for each note, so it is not covered by the next element:
    /// across the flow beside its box, along it in the gap to the next
    /// rank.
    fn rooms(&self, group: &'a Group) -> Result<Vec<(usize, Room)>, Declined> {
        let mut rooms = Vec::new();
        for index in 0..group.notes.len() {
            let draft = self.draft(group, index)?;
            let room = match (group.direction, draft.side) {
                (Direction::Down, Side::Left) => Room::Before(NOTE_GAP + draft.w),
                (Direction::Down, Side::Right) => Room::After(NOTE_GAP + draft.w),
                (Direction::Right, Side::Top) => Room::Before(NOTE_GAP + draft.h),
                (Direction::Right, Side::Bottom) => Room::After(NOTE_GAP + draft.h),
                // Along the flow, in the gap to the next rank.
                (Direction::Down, Side::Top) => Room::Ahead(NOTE_GAP + draft.h),
                (Direction::Down, Side::Bottom) => Room::Behind(NOTE_GAP + draft.h),
                (Direction::Right, Side::Left) => Room::Ahead(NOTE_GAP + draft.w),
                (Direction::Right, Side::Right) => Room::Behind(NOTE_GAP + draft.w),
            };
            rooms.push((draft.target, room));
        }
        rooms.extend(lollipop_rooms(group, self.skin, self.family)?);
        Ok(rooms)
    }

    fn settle(&self, item: &mut Measured, rect: Rect) {
        if item.item.composite {
            let (ox, oy) = child_origin(rect, item);
            item.children.offset(ox, oy);
        }
    }

    /// A line's end on a diamond, a circle or a use case's ellipse moved
    /// onto its outline, where it meets the box around it off the middle
    /// of a side.
    fn clip(&self, end: &Placed, points: &mut [crate::graph::route::Point], at_start: bool) {
        clip_end(end, points, at_start);
    }

    /// A closed package's or folder's tab: lines meet its body under it.
    fn tab(&self, item: &Measured) -> Option<f32> {
        if !matches!(
            item.item.shape,
            super::Shape::Package | super::Shape::Folder
        ) {
            return None;
        }
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            w: item.width,
            h: item.height,
        };
        let tab = tab_of(rect, &item.item);
        (tab.w < rect.w - 0.5).then_some(tab.h)
    }

    fn band(&self, node: &Placed) -> Rect {
        name_band(node)
    }

    /// The multiplicities, off the borders of every container.
    /// A circle's stereotypes and name, over it and under it, through the
    /// containers this layout opened.
    fn words(&self, scene: &Scene) -> Vec<Rect> {
        fn walk(scene: &Scene, out: &mut Vec<Rect>) {
            for node in &scene.nodes {
                if node.item.shape == super::Shape::Lollipop {
                    out.push(super::lollipop_name(node));
                }
                if node.opened {
                    walk(&node.children, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(scene, &mut out);
        out
    }

    fn marks(&self, scene: &Scene) -> Vec<Rect> {
        let around = containers(scene);
        let around = around.as_slice();
        scene
            .wires()
            .into_iter()
            .flat_map(|edge| card_rects(edge, around))
            .collect()
    }

    /// Notes go beside their elements once the labels are placed, so they
    /// step off them.
    fn outer(&self, group: &'a Group) -> bool {
        self.outer.is_some_and(|outer| std::ptr::eq(outer, group))
    }

    fn unseen(&self, look: &Look) -> bool {
        look.hidden
    }

    fn noted(
        &self,
        group: &'a Group,
        scene: &mut Scene,
        around: &open::Around,
    ) -> Result<(), Declined> {
        let mut drafts = (0..group.notes.len())
            .map(|index| self.draft(group, index))
            .collect::<Result<Vec<_>, _>>()?;
        // A circle's name beside it is its own: a note stands past it.
        let rects: Vec<Rect> = scene
            .nodes
            .iter()
            .map(|node| match node.item.shape {
                super::Shape::Lollipop => {
                    let (a, b) = (node.rect, super::lollipop_name(node));
                    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                    Rect {
                        x,
                        y,
                        w: (a.x + a.w).max(b.x + b.w) - x,
                        h: (a.y + a.h).max(b.y + b.h) - y,
                    }
                }
                _ => node.rect,
            })
            .collect();
        let rows: Vec<&Placed> = scene.nodes.iter().collect();
        // Inside a container no note reaches over its highest box, into
        // the head; over the diagram's own room is made.
        let top = match self.outer.is_some_and(|outer| std::ptr::eq(outer, group)) {
            true => f32::NEG_INFINITY,
            false => rects.iter().map(|r| r.y).fold(f32::INFINITY, f32::min),
        };
        scene.notes = place_notes(&mut drafts, (&rects, top), &rows, &scene.edges, around);
        Ok(())
    }
}

/// The box a line goes up into under a triangle, and whether that is its
/// first end: a line drawn, between two boxes, with no words and no
/// other head.
fn inherits(edge: &Link) -> Option<(usize, bool)> {
    let worded = |text: &Option<crate::common::Text>| {
        text.as_ref().is_some_and(|text| !text.value.is_empty())
    };
    if edge.hidden
        || edge.from == edge.to
        || worded(&edge.label)
        || worded(&edge.from_card)
        || worded(&edge.to_card)
        || edge.qualifiers.iter().any(worded)
    {
        return None;
    }
    match (edge.from_head, edge.to_head) {
        (Head::Triangle, Head::None) => Some((edge.from, true)),
        (Head::None, Head::Triangle) => Some((edge.to, false)),
        _ => None,
    }
}

/// The room the qualifiers on class box `index`'s lines along the flow
/// take on its busier side across the flow, with a line's bare end
/// beside them ([`super::qualifier::BARE`]): a line's first end leaves it
/// after it along the flow, its second arrives before it. Any other box
/// keeps its size.
fn qualified_room(
    group: &Group,
    index: usize,
    skin: &Skin,
    family: Family,
) -> Result<f32, Declined> {
    use super::Shape;
    let classy = matches!(
        group.nodes[index].shape,
        Shape::Class
            | Shape::Abstract
            | Shape::Interface
            | Shape::Enum
            | Shape::Entity
            | Shape::Annotation
            | Shape::Object
    );
    if !classy {
        return Ok(0.0);
    }
    // Each side's qualifiers and its bare ends.
    let mut sides = [(0.0f32, 0usize); 2];
    for edge in &group.edges {
        if edge.level.is_some() || edge.from == edge.to || edge.hidden {
            continue;
        }
        for (end, at) in [(0, edge.from), (1, edge.to)] {
            if at != index {
                continue;
            }
            let side = &mut sides[end];
            match &edge.qualifiers[end] {
                Some(text) => {
                    let block = text.measure_written(skin.class_box.member, family)?;
                    let (w, h) = super::qualifier::size(&block);
                    side.0 += match group.direction {
                        Direction::Down => w,
                        Direction::Right => h,
                    };
                }
                None => side.1 += 1,
            }
        }
    }
    Ok(sides
        .iter()
        .filter(|(room, _)| *room > 0.0)
        .map(|&(room, bare)| room + bare as f32 * super::qualifier::BARE)
        .fold(0.0, f32::max))
}

/// Whether the name of lollipop `index` of `group` stands before its
/// circle: a line within the rank takes the side after it, and none the
/// side before (`bar ()- foo`, `bar -right- foo`).
pub(super) fn name_before(group: &Group, index: usize) -> bool {
    if group.nodes[index].shape != super::Shape::Lollipop {
        return false;
    }
    let (before, after) = level_sides(group, index);
    after && !before
}

/// Which sides of box `index` of `group` lines within the rank take,
/// across the flow: before it and after it.
fn level_sides(group: &Group, index: usize) -> (bool, bool) {
    let (mut before, mut after) = (false, false);
    for edge in &group.edges {
        let Some(second_after) = edge.level else {
            continue;
        };
        if edge.from == edge.to {
            continue;
        }
        // The first's side toward the second, and the second's back.
        if edge.from == index {
            *(if second_after {
                &mut after
            } else {
                &mut before
            }) = true;
        }
        if edge.to == index {
            *(if second_after {
                &mut before
            } else {
                &mut after
            }) = true;
        }
    }
    (before, after)
}

/// The room each lollipop of `group` keeps for its words, over and under
/// its circle and what they reach past its sides ([`super::lollipop_rooms_of`]),
/// but on a side a line within the rank takes.
pub(super) fn lollipop_rooms(
    group: &Group,
    skin: &Skin,
    family: Family,
) -> Result<Vec<(usize, Room)>, Declined> {
    let mut rooms = Vec::new();
    for (index, node) in group.nodes.iter().enumerate() {
        if node.shape != super::Shape::Lollipop {
            continue;
        }
        let measured = measure_element(node, skin, family, false, group.direction)?;
        let rows = &measured.item.rows;
        // All over the circle in a flow to the right, where a line within
        // the rank takes the side under it.
        let split = match group.direction == super::Direction::Right && name_before(group, index) {
            true => rows.len(),
            false => measured.item.figure.unwrap_or(0),
        };
        // A line within the rank keeps its two apart already: the side
        // it takes asks for no room of its own, which would break the
        // line's hold.
        let (before, after) = level_sides(group, index);
        for room in super::lollipop_rooms_of(rows, split, group.direction) {
            let taken = match room {
                Room::Before(_) => before,
                Room::After(_) => after,
                Room::Ahead(_) | Room::Behind(_) => false,
            };
            if !taken {
                rooms.push((index, room));
            }
        }
    }
    Ok(rooms)
}

/// Room a container keeps inside its borders for lines between itself and
/// something inside it: under its name band (`gap`), beside its members on
/// the right (`aside`), and enough width for a label beside a centered stem.
fn inward_room(
    group: &Group,
    index: usize,
    skin: &Skin,
    family: Family,
) -> Result<(f32, f32, f32), Declined> {
    let mut found = false;
    let mut max_h = 0.0f32;
    let mut max_w = 0.0f32;
    for crossing in &group.crossings {
        if crossing.arrow.hidden {
            continue;
        }
        let inward = (crossing.from.as_slice() == [index]
            && crossing.to.len() > 1
            && crossing.to[0] == index)
            || (crossing.to.as_slice() == [index]
                && crossing.from.len() > 1
                && crossing.from[0] == index);
        if !inward {
            continue;
        }
        found = true;
        let blocks = link_blocks(&crossing.arrow, skin, family)?;
        max_h = max_h.max(blocks.label.height);
        max_w = max_w.max(blocks.label.width);
    }
    if !found {
        return Ok((0.0, 0.0, 0.0));
    }
    let gap = 24.0 + if max_h > 0.0 { max_h + 8.0 } else { 0.0 };
    let aside = if group.nodes[index].children.nodes.len() > 1 {
        14.0
    } else {
        0.0
    };
    let min_w = if max_w > 0.0 {
        2.0 * (max_w + 8.0 + super::COMP_PAD)
    } else {
        0.0
    };
    Ok((gap, aside, min_w))
}

pub(super) fn clip_end(end: &Placed, points: &mut [crate::graph::route::Point], at_start: bool) {
    let ellipse = match end.item.shape {
        super::Shape::Diamond => false,
        super::Shape::Lollipop => true,
        super::Shape::UseCase if !end.item.composite => true,
        super::Shape::Package | super::Shape::Folder => {
            return onto_tab(end, points, at_start);
        }
        super::Shape::Queue => return super::shapes::onto_queue(end.rect, points, at_start),
        super::Shape::Action | super::Shape::Process => {
            let process = end.item.shape == super::Shape::Process;
            return super::shapes::onto_arrow(end.rect, process, points, at_start);
        }
        _ => return,
    };
    open::onto_outline(end.rect, ellipse, points, at_start);
}
