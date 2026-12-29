//! Post-parse normalization passes (flattening, spots, lollipops, directions).

use super::*;

/// A box with a qualifier on one of its lines meets all its lines at its
/// sides, none at a member's row, as PlantUML lays them.
pub(super) fn unanchored(root: &mut Group) {
    fn qualified(group: &Group, path: &mut Vec<usize>, out: &mut HashSet<Vec<usize>>) {
        let mut mark = |ends: [&[usize]; 2], link: &Link| {
            for (end, at) in ends.into_iter().enumerate() {
                if link.qualifiers[end].is_some() {
                    let mut box_path = path.clone();
                    box_path.extend_from_slice(at);
                    out.insert(box_path);
                }
            }
        };
        for edge in &group.edges {
            mark([&[edge.from], &[edge.to]], edge);
        }
        for crossing in &group.crossings {
            mark([&crossing.from, &crossing.to], &crossing.arrow);
        }
        for (index, node) in group.nodes.iter().enumerate() {
            path.push(index);
            qualified(&node.children, path, out);
            path.pop();
        }
    }
    fn clear(group: &mut Group, path: &mut Vec<usize>, boxes: &HashSet<Vec<usize>>) {
        let at = |path: &[usize], end: &[usize]| {
            let mut box_path = path.to_vec();
            box_path.extend_from_slice(end);
            boxes.contains(&box_path)
        };
        for edge in &mut group.edges {
            for (end, index) in [edge.from, edge.to].into_iter().enumerate() {
                if at(path, &[index]) {
                    edge.members[end] = None;
                }
            }
        }
        for crossing in &mut group.crossings {
            let ends = [crossing.from.clone(), crossing.to.clone()];
            for (end, within) in ends.iter().enumerate() {
                if at(path, within) {
                    crossing.arrow.members[end] = None;
                }
            }
        }
        for (index, node) in group.nodes.iter_mut().enumerate() {
            path.push(index);
            clear(&mut node.children, path, boxes);
            path.pop();
        }
    }
    let mut boxes = HashSet::new();
    qualified(root, &mut Vec::new(), &mut boxes);
    if !boxes.is_empty() {
        clear(root, &mut Vec::new(), &boxes);
    }
}

/// Only the classes of a class diagram (or of one under `allowmixing`)
/// have a circle before their name, as PlantUML draws them: not an
/// interface drawn as a lollipop, nor anything of a description diagram.
pub(super) fn keep_spots(group: &mut Group, classes: bool) {
    for node in &mut group.nodes {
        if !classes || SpotKind::of_shape(node.shape).is_none() {
            node.spot = None;
        }
        keep_spots(&mut node.children, classes);
    }
}

/// Under `!pragma useIntermediatePackages false`: each package made for a
/// name's parts that holds nothing but one package is that package, their
/// names joined (`a.b`), as PlantUML makes them; the lines that run
/// through it keep their ends.
pub(super) fn flatten(root: &mut Group, sep: &str) {
    // The first such package, by its path.
    fn chain(group: &Group, path: &mut Vec<usize>) -> Option<Vec<usize>> {
        for (index, node) in group.nodes.iter().enumerate() {
            path.push(index);
            let inner = &node.children;
            let only = inner.nodes.len() == 1
                && inner.nodes[0].composite
                && inner.nodes[0].shape == Shape::Package
                && inner.edges.is_empty()
                && inner.crossings.is_empty()
                && inner.notes.is_empty();
            if !node.explicit && node.composite && node.shape == Shape::Package && only {
                return Some(path.clone());
            }
            if let Some(found) = chain(&node.children, path) {
                return Some(found);
            }
            path.pop();
        }
        None
    }
    // The ends of the lines kept above `at` that run through it.
    fn mend(group: &mut Group, above: usize, at: &[usize]) {
        for crossing in &mut group.crossings {
            for end in [&mut crossing.from, &mut crossing.to] {
                let through = at.len() - above;
                if end.len() > through && end[..through] == at[above..] {
                    end.remove(through);
                }
            }
        }
    }
    while let Some(at) = chain(root, &mut Vec::new()) {
        // Every group from the top down to the one holding the package.
        let mut group = &mut *root;
        for depth in 0..at.len() - 1 {
            mend(group, depth, &at);
            group = &mut group.nodes[at[depth]].children;
        }
        mend(group, at.len() - 1, &at);
        let index = at[at.len() - 1];
        let outer = &mut group.nodes[index];
        let mut inner = outer.children.nodes.pop().expect("one package");
        inner.label.value = format!("{}{sep}{}", outer.label.value, inner.label.value);
        group.nodes[index] = inner;
    }
}

/// Whether `group` holds, at any depth, an element only a description
/// diagram has that is no container.
pub(super) fn leaf_described(group: &Group) -> bool {
    group.nodes.iter().any(|node| {
        (!node.composite
            && matches!(
                node.shape,
                Shape::Component
                    | Shape::UseCase
                    | Shape::Actor
                    | Shape::Node
                    | Shape::Artifact
                    | Shape::Cloud
                    | Shape::Database
                    | Shape::Folder
                    | Shape::File
                    | Shape::Card
                    | Shape::Storage
                    | Shape::Stack
                    | Shape::Hexagon
                    | Shape::Agent
                    | Shape::Action
                    | Shape::Process
                    | Shape::Collections
                    | Shape::Label
                    | Shape::Robust(_)
                    | Shape::Queue
                    | Shape::Person
                    | Shape::Lollipop
                    | Shape::Rectangle
                    | Shape::Frame
                    | Shape::Port
                    | Shape::PortIn
                    | Shape::PortOut
            ))
            || leaf_described(&node.children)
    })
}

/// What a description diagram's lines alone name (`[A] --> B`) is of
/// `shape`, an interface drawn as its circle or an actor, as PlantUML
/// makes it there; one declared, given members or holding others is what
/// it was made.
pub(super) fn implied(group: &mut Group, shape: Shape) {
    for node in &mut group.nodes {
        if node.shape == Shape::Class
            && !node.explicit
            && !node.composite
            && node.members.is_empty()
        {
            node.shape = shape;
            node.spot = None;
        }
        implied(&mut node.children, shape);
    }
}

/// The entities of a description diagram as PlantUML draws them there: a
/// circle with a line under it, as a robustness diagram's; one with
/// members is left to PlantUML, which refuses it.
pub(super) fn entities(group: &mut Group) -> Result<(), Declined> {
    for node in &mut group.nodes {
        if node.shape == Shape::Entity {
            if !node.members.is_empty() {
                return Err(Declined::at(
                    node.line,
                    "an entity of a description diagram has no members",
                ));
            }
            node.shape = Shape::Robust(Robust::Entity);
            node.spot = None;
        }
        entities(&mut node.children)?;
    }
    Ok(())
}

/// The interfaces of a component diagram as PlantUML draws them there: a
/// circle, its name under it. A diagram with a component, a node, an actor
/// or another element only a component, deployment or use case diagram
/// has is one; an interface with members belongs to a class diagram.
pub(super) fn lollipops(root: &mut Group, classes: bool) {
    fn described(group: &Group) -> bool {
        group.nodes.iter().any(|node| {
            // A circle alone is a class diagram's too (`circle C`).
            matches!(
                node.shape,
                Shape::Component
                    | Shape::UseCase
                    | Shape::Actor
                    | Shape::Node
                    | Shape::Artifact
                    | Shape::Cloud
                    | Shape::Database
                    | Shape::Folder
                    | Shape::File
                    | Shape::Card
                    | Shape::Storage
                    | Shape::Stack
                    | Shape::Hexagon
                    | Shape::Agent
                    | Shape::Action
                    | Shape::Process
                    | Shape::Collections
                    | Shape::Label
                    | Shape::Robust(_)
                    | Shape::Queue
                    | Shape::Person
            ) || described(&node.children)
        })
    }
    fn circles(group: &mut Group) {
        for node in &mut group.nodes {
            if matches!(node.shape, Shape::Interface | Shape::Lollipop)
                && node.members.is_empty()
                && !node.composite
            {
                node.shape = Shape::Lollipop;
                node.stereotypes.retain(|s| s.value != "interface");
            }
            circles(&mut node.children);
        }
    }
    // A description diagram, as its lines tell it (a `rectangle` is
    // one's), or a class diagram mixing in components. In a class
    // diagram `()` and `circle` are a circle all the same.
    if !classes || described(root) {
        circles(root);
    }
    // A circle is drawn with its name alone, its members left out, as
    // PlantUML draws it; a port with its name alone, its stereotypes not
    // drawn but their looks kept.
    fn bare(group: &mut Group) {
        for node in &mut group.nodes {
            if node.shape == Shape::Lollipop {
                node.members.clear();
            }
            if matches!(node.shape, Shape::Port | Shape::PortIn | Shape::PortOut) {
                let gone = std::mem::take(&mut node.stereotypes);
                node.hidden_stereotypes
                    .extend(gone.into_iter().map(|text| text.value));
            }
            bare(&mut node.children);
        }
    }
    bare(root);
}

/// `up` inside `-up->`, not a name that merely follows an arrow.
/// Sets the direction of `group` and of every group inside it.
pub(super) fn run_all(group: &mut Group, direction: Direction) {
    group.direction = direction;
    for node in &mut group.nodes {
        run_all(&mut node.children, direction);
    }
}
