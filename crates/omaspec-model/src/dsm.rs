//! Dependency Structure Matrix (DSM / Adjacency / N²) for structure and flow
//! diagrams (`omaspec matrix`, REQ-207, REQ-208).
//!
//! Rows are sources, columns are targets (`cells[source][target]`). Each cell
//! shows the single edge's label, or the edge count (`1` when unlabeled, `2` or
//! more when multiple edges connect the same pair). Subgraphs and packages
//! appear as group headers. Three deterministic node orders are supported:
//! - [`DsmOrder::Source`]: order of first appearance in the source.
//! - [`DsmOrder::Group`]: grouped by subgraph / package hierarchy.
//! - [`DsmOrder::Flow`]: strongly connected cycle blocks in topological flow
//!   order, highlighting feedback edges (`row >= col`).

use std::collections::{BTreeSet, HashMap, HashSet};

use omaspec_core::lang::mermaid_body;
use omaspec_uml::structure::{self, Head, Shape};
use serde_json::{Value, json};

/// Row and column ordering of a dependency matrix (REQ-208).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DsmOrder {
    #[default]
    Source,
    Group,
    Flow,
}

impl DsmOrder {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "source" => Some(Self::Source),
            "group" => Some(Self::Group),
            "flow" => Some(Self::Flow),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Group => "group",
            Self::Flow => "flow",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DsmGroup {
    pub name: String,
    pub parent: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DsmNode {
    pub id: String,
    pub name: String,
    pub group: Option<usize>,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DsmEdge {
    pub from: usize,
    pub to: usize,
    pub label: Option<String>,
    pub line: usize,
}

/// Extracted nodes, groups and directed edges of a structure or flow diagram.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DsmGraph {
    pub nodes: Vec<DsmNode>,
    pub groups: Vec<DsmGroup>,
    pub edges: Vec<DsmEdge>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DsmCell {
    pub count: usize,
    pub value: String,
    pub labels: Vec<String>,
    pub lines: Vec<usize>,
    pub feedback: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DsmFeedback {
    pub from: String,
    pub to: String,
    pub row: usize,
    pub column: usize,
    pub count: usize,
    pub value: String,
    pub lines: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dsm {
    pub order: DsmOrder,
    /// Ordered node display names (`0..n`).
    pub nodes: Vec<String>,
    /// Group index of each ordered node (`0..n`).
    pub node_groups: Vec<Option<usize>>,
    /// All groups from the diagram.
    pub groups: Vec<DsmGroup>,
    /// Square `n × n` matrix (`cells[source_row][target_col]`).
    pub cells: Vec<Vec<DsmCell>>,
    /// Cycle blocks (`len >= 2`, or `len == 1` with self-loop), in matrix order.
    pub blocks: Vec<Vec<String>>,
    /// Inclusive `(start, end)` matrix index ranges of contiguous coupled cycle
    /// blocks (`end > start`) to frame visually in rendered tables (REQ-208).
    pub block_spans: Vec<(usize, usize)>,
    /// Occupied feedback cells (`source_row >= target_col`).
    pub feedback: Vec<DsmFeedback>,
}

/// Normalizes a diagram label for a DSM while preserving explicit `<br/>`,
/// `<br />`, `<br>`, `\n` and `\\n` line breaks as `\n` (REQ-224).
pub fn clean_label(raw: &str) -> String {
    let mut lines = Vec::new();
    let bytes = raw.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            lines.push(&raw[start..i]);
            i += 2;
            start = i;
            continue;
        }
        if bytes[i] == b'\n' {
            lines.push(&raw[start..i]);
            i += 1;
            start = i;
            continue;
        }
        if bytes[i] == b'\\' && bytes.get(i + 1) == Some(&b'n') {
            lines.push(&raw[start..i]);
            i += 2;
            start = i;
            continue;
        }
        if bytes[i] == b'<'
            && let Some(len) = br_tag_len(&raw[i..])
        {
            lines.push(&raw[start..i]);
            i += len;
            start = i;
            continue;
        }
        i += 1;
    }
    lines.push(&raw[start..]);
    lines
        .into_iter()
        .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn br_tag_len(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    if bytes.len() < 4
        || bytes[0] != b'<'
        || !bytes[1].eq_ignore_ascii_case(&b'b')
        || !bytes[2].eq_ignore_ascii_case(&b'r')
    {
        return None;
    }
    let mut i = 3;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'/' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
    }
    (i < bytes.len() && bytes[i] == b'>').then_some(i + 1)
}

impl DsmGraph {
    /// Extracts a `DsmGraph` from a parsed PlantUML diagram (`Structure` or `Flow`).
    pub fn from_plantuml_diagram(diagram: &omaspec_uml::Diagram) -> Option<Self> {
        match diagram {
            omaspec_uml::Diagram::Structure(d) => Self::from_structure(d, 0),
            omaspec_uml::Diagram::Flow(d) => Self::from_signal_flow(d),
            _ => None,
        }
    }

    /// Extracts a `DsmGraph` from Mermaid kinds parsed directly in `omaspec-uml`
    /// (`classDiagram`, `block-beta`, `architecture-beta`). Mermaid flowcharts
    /// are extracted in `omaspec-render` via `mmdr` + `layered`.
    pub fn from_mermaid_uml(source: &str) -> Option<Self> {
        let (fenced, offset) = mermaid_body(source);
        if let Some(d) = omaspec_uml::structure::from_mermaid(fenced) {
            return Self::from_structure(&d, offset);
        }
        if let Some(d) = omaspec_uml::block::from_mermaid(fenced) {
            return Self::from_mermaid_block(&d, offset);
        }
        if let Some(d) = omaspec_uml::architecture::from_mermaid(fenced) {
            return Self::from_mermaid_architecture(&d, offset);
        }
        None
    }

    fn from_structure(d: &structure::Diagram, line_offset: usize) -> Option<Self> {
        let mut graph = DsmGraph::default();
        for page in std::iter::once(&d.root).chain(&d.more_pages) {
            extract_structure_page(page, line_offset, &mut graph);
        }
        (!graph.nodes.is_empty()).then_some(graph)
    }

    fn from_signal_flow(d: &omaspec_uml::flow::Diagram) -> Option<Self> {
        use omaspec_uml::flow::{Block, End, Wire};
        let mut groups = Vec::new();
        let mut nodes = Vec::new();
        let mut by_name: HashMap<String, usize> = HashMap::new();
        let mut raw_wires: Vec<(String, String, Option<String>, usize)> = Vec::new();

        fn walk_blocks(
            blocks: &[Block],
            wires: &[Wire],
            parent_group: Option<usize>,
            groups: &mut Vec<DsmGroup>,
            nodes: &mut Vec<DsmNode>,
            by_name: &mut HashMap<String, usize>,
            raw_wires: &mut Vec<(String, String, Option<String>, usize)>,
        ) {
            for b in blocks {
                let title = {
                    let clean = clean_label(&b.label);
                    if clean.is_empty() {
                        b.name.clone()
                    } else {
                        clean
                    }
                };
                if !b.blocks.is_empty() {
                    let gid = groups.len();
                    groups.push(DsmGroup {
                        name: title,
                        parent: parent_group,
                    });
                    walk_blocks(
                        &b.blocks,
                        &b.wires,
                        Some(gid),
                        groups,
                        nodes,
                        by_name,
                        raw_wires,
                    );
                } else {
                    let idx = nodes.len();
                    by_name.insert(b.name.clone(), idx);
                    nodes.push(DsmNode {
                        id: b.name.clone(),
                        name: title,
                        group: parent_group,
                        line: b.line,
                    });
                }
            }
            for w in wires {
                if let (End::Port { block: f, .. }, End::Port { block: t, .. }) = (&w.from, &w.to) {
                    raw_wires.push((
                        f.clone(),
                        t.clone(),
                        w.label
                            .as_deref()
                            .map(clean_label)
                            .filter(|s| !s.is_empty()),
                        w.line,
                    ));
                }
            }
        }

        walk_blocks(
            &d.blocks,
            &d.wires,
            None,
            &mut groups,
            &mut nodes,
            &mut by_name,
            &mut raw_wires,
        );
        if nodes.is_empty() {
            return None;
        }
        let mut edges = Vec::new();
        for (f, t, label, line) in raw_wires {
            if let (Some(&u), Some(&v)) = (by_name.get(&f), by_name.get(&t)) {
                edges.push(DsmEdge {
                    from: u,
                    to: v,
                    label,
                    line,
                });
            }
        }
        Some(DsmGraph {
            nodes,
            groups,
            edges,
        })
    }

    fn from_mermaid_block(d: &omaspec_uml::block::Diagram, offset: usize) -> Option<Self> {
        use omaspec_uml::block::{End, Item};
        let mut groups = Vec::with_capacity(d.groups.len());
        let mut group_parent = vec![None; d.groups.len()];
        let mut node_group = vec![None; d.nodes.len()];

        fn walk_items(
            items: &[Item],
            cur_group: Option<usize>,
            d: &omaspec_uml::block::Diagram,
            group_parent: &mut [Option<usize>],
            node_group: &mut [Option<usize>],
        ) {
            for &item in items {
                match item {
                    Item::Node(n) => {
                        if n < node_group.len() {
                            node_group[n] = cur_group;
                        }
                    }
                    Item::Group(g) => {
                        if g < d.groups.len() {
                            group_parent[g] = cur_group;
                            walk_items(&d.groups[g].items, Some(g), d, group_parent, node_group);
                        }
                    }
                    Item::Space(_) => {}
                }
            }
        }

        walk_items(&d.items, None, d, &mut group_parent, &mut node_group);
        for (g, grp) in d.groups.iter().enumerate() {
            let clean = clean_label(&grp.label);
            groups.push(DsmGroup {
                name: if clean.is_empty() {
                    grp.id.clone()
                } else {
                    clean
                },
                parent: group_parent[g],
            });
        }
        let nodes: Vec<DsmNode> = d
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let clean = clean_label(&n.label);
                DsmNode {
                    id: n.id.clone(),
                    name: if clean.is_empty() {
                        n.id.clone()
                    } else {
                        clean
                    },
                    group: node_group[i],
                    line: n.line + offset,
                }
            })
            .collect();
        if nodes.is_empty() {
            return None;
        }
        let mut edges = Vec::new();
        for e in &d.edges {
            let (End::Node(u), End::Node(v)) = (e.from, e.to) else {
                continue;
            };
            if u >= nodes.len() || v >= nodes.len() {
                continue;
            }
            let label = e
                .label
                .as_ref()
                .map(|t| clean_label(&t.value))
                .filter(|s| !s.is_empty());
            let line = e.line + offset;
            match (e.arrow_start, e.arrow_end) {
                (true, false) => edges.push(DsmEdge {
                    from: v,
                    to: u,
                    label,
                    line,
                }),
                (true, true) => {
                    edges.push(DsmEdge {
                        from: u,
                        to: v,
                        label: label.clone(),
                        line,
                    });
                    edges.push(DsmEdge {
                        from: v,
                        to: u,
                        label,
                        line,
                    });
                }
                _ => edges.push(DsmEdge {
                    from: u,
                    to: v,
                    label,
                    line,
                }),
            }
        }
        Some(DsmGraph {
            nodes,
            groups,
            edges,
        })
    }

    fn from_mermaid_architecture(
        d: &omaspec_uml::architecture::Diagram,
        offset: usize,
    ) -> Option<Self> {
        let groups: Vec<DsmGroup> = d
            .groups
            .iter()
            .map(|g| {
                let clean = clean_label(&g.label);
                DsmGroup {
                    name: if clean.is_empty() {
                        g.id.clone()
                    } else {
                        clean
                    },
                    parent: g.parent,
                }
            })
            .collect();
        let mut node_map = vec![None; d.nodes.len()];
        let mut nodes = Vec::new();
        for (i, n) in d.nodes.iter().enumerate() {
            if n.junction {
                continue;
            }
            node_map[i] = Some(nodes.len());
            let clean = clean_label(&n.label);
            nodes.push(DsmNode {
                id: n.id.clone(),
                name: if clean.is_empty() {
                    n.id.clone()
                } else {
                    clean
                },
                group: n.parent,
                line: n.line + offset,
            });
        }
        if nodes.is_empty() {
            return None;
        }
        let mut edges = Vec::new();
        for e in &d.edges {
            if e.from_group || e.to_group {
                continue;
            }
            let (Some(u), Some(v)) = (
                d.nodes.get(e.from).and_then(|_| node_map[e.from]),
                d.nodes.get(e.to).and_then(|_| node_map[e.to]),
            ) else {
                continue;
            };
            let line = e.line + offset;
            match (e.arrow_start, e.arrow_end) {
                (true, false) => edges.push(DsmEdge {
                    from: v,
                    to: u,
                    label: None,
                    line,
                }),
                (true, true) => {
                    edges.push(DsmEdge {
                        from: u,
                        to: v,
                        label: None,
                        line,
                    });
                    edges.push(DsmEdge {
                        from: v,
                        to: u,
                        label: None,
                        line,
                    });
                }
                _ => edges.push(DsmEdge {
                    from: u,
                    to: v,
                    label: None,
                    line,
                }),
            }
        }
        Some(DsmGraph {
            nodes,
            groups,
            edges,
        })
    }
}

fn extract_structure_page(root: &structure::Group, line_offset: usize, out: &mut DsmGraph) {
    let mut direct_endpoints: HashSet<Vec<usize>> = HashSet::new();
    fn collect_endpoints(
        group: &structure::Group,
        prefix: &[usize],
        endpoints: &mut HashSet<Vec<usize>>,
    ) {
        for link in &group.edges {
            if !link.hidden {
                endpoints.insert([prefix, &[link.from]].concat());
                endpoints.insert([prefix, &[link.to]].concat());
            }
        }
        for crossing in &group.crossings {
            if !crossing.arrow.hidden {
                endpoints.insert([prefix, crossing.from.as_slice()].concat());
                endpoints.insert([prefix, crossing.to.as_slice()].concat());
            }
        }
        for (idx, el) in group.nodes.iter().enumerate() {
            if el.composite {
                let mut sub = prefix.to_vec();
                sub.push(idx);
                collect_endpoints(&el.children, &sub, endpoints);
            }
        }
    }
    collect_endpoints(root, &[], &mut direct_endpoints);

    fn has_visible_children(group: &structure::Group) -> bool {
        group.nodes.iter().any(|el| {
            !el.hidden
                && !matches!(el.shape, Shape::Note | Shape::Point)
                && !el.key.starts_with('\u{1}')
                || has_visible_children(&el.children)
        })
    }

    let base_node = out.nodes.len();
    let mut raw_nodes: Vec<(Vec<usize>, DsmNode, usize)> = Vec::new();

    #[allow(clippy::too_many_arguments)]
    fn walk_nodes(
        group: &structure::Group,
        prefix: &[usize],
        cur_group: Option<usize>,
        line_offset: usize,
        direct_endpoints: &HashSet<Vec<usize>>,
        groups: &mut Vec<DsmGroup>,
        raw_nodes: &mut Vec<(Vec<usize>, DsmNode, usize)>,
    ) {
        for (idx, el) in group.nodes.iter().enumerate() {
            if el.hidden || matches!(el.shape, Shape::Note | Shape::Point) {
                continue;
            }
            let mut path = prefix.to_vec();
            path.push(idx);
            let unnamed = el.key.starts_with('\u{1}');
            let label = clean_label(&el.label.value);
            let display = if !label.is_empty() {
                label
            } else if !unnamed {
                el.key.clone()
            } else {
                String::new()
            };

            if el.composite && has_visible_children(&el.children) {
                let next_group = if display.is_empty() {
                    cur_group
                } else {
                    let gid = groups.len();
                    groups.push(DsmGroup {
                        name: display.clone(),
                        parent: cur_group,
                    });
                    Some(gid)
                };
                if !unnamed && direct_endpoints.contains(&path) {
                    let seq = raw_nodes.len();
                    raw_nodes.push((
                        path.clone(),
                        DsmNode {
                            id: el.key.clone(),
                            name: display,
                            group: next_group,
                            line: el.line + line_offset,
                        },
                        seq,
                    ));
                }
                walk_nodes(
                    &el.children,
                    &path,
                    next_group,
                    line_offset,
                    direct_endpoints,
                    groups,
                    raw_nodes,
                );
            } else if !unnamed {
                let seq = raw_nodes.len();
                raw_nodes.push((
                    path,
                    DsmNode {
                        id: el.key.clone(),
                        name: display,
                        group: cur_group,
                        line: el.line + line_offset,
                    },
                    seq,
                ));
            }
        }
    }

    walk_nodes(
        root,
        &[],
        None,
        line_offset,
        &direct_endpoints,
        &mut out.groups,
        &mut raw_nodes,
    );

    // Sort page nodes by `(source_line, traversal_order)` so top-level nodes
    // declared before or after packages keep exact source appearance order.
    raw_nodes.sort_by_key(|(_, node, seq)| (node.line, *seq));
    let mut path_to_idx: HashMap<Vec<usize>, usize> = HashMap::with_capacity(raw_nodes.len());
    for (offset_idx, (path, node, _)) in raw_nodes.into_iter().enumerate() {
        path_to_idx.insert(path, base_node + offset_idx);
        out.nodes.push(node);
    }

    fn walk_edges(
        group: &structure::Group,
        prefix: &[usize],
        line_offset: usize,
        path_to_idx: &HashMap<Vec<usize>, usize>,
        edges: &mut Vec<DsmEdge>,
    ) {
        let mut emit = |from_path: Vec<usize>, to_path: Vec<usize>, link: &structure::Link| {
            if link.hidden {
                return;
            }
            let (Some(&u), Some(&v)) = (path_to_idx.get(&from_path), path_to_idx.get(&to_path))
            else {
                return;
            };
            let label = link
                .label
                .as_ref()
                .map(|t| clean_label(&t.value))
                .filter(|s| !s.is_empty());
            let line = link.line + line_offset;
            for (src, dst) in structure_edge_directions(link.from_head, link.to_head, u, v) {
                edges.push(DsmEdge {
                    from: src,
                    to: dst,
                    label: label.clone(),
                    line,
                });
            }
        };

        for link in &group.edges {
            emit(
                [prefix, &[link.from]].concat(),
                [prefix, &[link.to]].concat(),
                link,
            );
        }
        for crossing in &group.crossings {
            emit(
                [prefix, crossing.from.as_slice()].concat(),
                [prefix, crossing.to.as_slice()].concat(),
                &crossing.arrow,
            );
        }
        for (idx, el) in group.nodes.iter().enumerate() {
            if el.composite {
                let mut sub = prefix.to_vec();
                sub.push(idx);
                walk_edges(&el.children, &sub, line_offset, path_to_idx, edges);
            }
        }
    }

    walk_edges(root, &[], line_offset, &path_to_idx, &mut out.edges);
}

fn structure_edge_directions(
    from_head: Head,
    to_head: Head,
    u: usize,
    v: usize,
) -> Vec<(usize, usize)> {
    let is_pointer = |h: Head| {
        matches!(
            h,
            Head::Arrow
                | Head::Triangle
                | Head::Caret
                | Head::Wedge
                | Head::Crowfoot
                | Head::ZeroOrMany
                | Head::OneOrMany
        )
    };
    let is_owner = |h: Head| matches!(h, Head::Diamond | Head::DiamondFilled | Head::CirclePlus);

    match (is_pointer(from_head), is_pointer(to_head)) {
        (false, true) => vec![(u, v)],
        (true, false) => vec![(v, u)],
        (true, true) => vec![(u, v), (v, u)],
        (false, false) => {
            if is_owner(to_head) && !is_owner(from_head) {
                vec![(v, u)]
            } else {
                vec![(u, v)]
            }
        }
    }
}

impl Dsm {
    /// Builds the ordered `N × N` dependency matrix of `graph`.
    pub fn of(graph: &DsmGraph, order: DsmOrder) -> Self {
        let n = graph.nodes.len();
        let display_names = disambiguate_names(&graph.nodes);

        let (flow_perm, scc_blocks) = flow_order_and_blocks(n, &graph.edges);
        let perm = match order {
            DsmOrder::Source => (0..n).collect(),
            DsmOrder::Group => group_order(n, &graph.nodes, &graph.groups),
            DsmOrder::Flow => flow_perm,
        };

        let mut pos_of = vec![0usize; n];
        for (pos, &orig) in perm.iter().enumerate() {
            pos_of[orig] = pos;
        }

        // Order each cycle block's names by their positions in the chosen order
        // and record contiguous multi-node block spans for framing (REQ-208).
        struct BlockEntry {
            first_pos: usize,
            span: Option<(usize, usize)>,
            names: Vec<String>,
        }
        let mut block_entries: Vec<BlockEntry> = scc_blocks
            .into_iter()
            .map(|mut members| {
                members.sort_by_key(|&u| pos_of[u]);
                let first_pos = members.first().map_or(0, |&u| pos_of[u]);
                let last_pos = members.last().map_or(0, |&u| pos_of[u]);
                let span = (members.len() >= 2 && last_pos - first_pos + 1 == members.len())
                    .then_some((first_pos, last_pos));
                let names = members
                    .into_iter()
                    .map(|u| display_names[u].clone())
                    .collect();
                BlockEntry {
                    first_pos,
                    span,
                    names,
                }
            })
            .collect();
        block_entries.sort_by_key(|entry| entry.first_pos);
        let block_spans: Vec<(usize, usize)> = block_entries
            .iter()
            .filter_map(|entry| entry.span)
            .collect();
        let blocks: Vec<Vec<String>> = block_entries.into_iter().map(|entry| entry.names).collect();

        let nodes: Vec<String> = perm.iter().map(|&u| display_names[u].clone()).collect();
        let node_groups: Vec<Option<usize>> = perm.iter().map(|&u| graph.nodes[u].group).collect();

        let mut raw_counts = vec![vec![0usize; n]; n];
        let mut raw_labels: Vec<Vec<Vec<String>>> = vec![vec![Vec::new(); n]; n];
        let mut raw_lines: Vec<Vec<Vec<usize>>> = vec![vec![Vec::new(); n]; n];

        for edge in &graph.edges {
            if edge.from >= n || edge.to >= n {
                continue;
            }
            let r = pos_of[edge.from];
            let c = pos_of[edge.to];
            raw_counts[r][c] += 1;
            if let Some(lbl) = &edge.label
                && !lbl.is_empty()
            {
                raw_labels[r][c].push(lbl.clone());
            }
            if !raw_lines[r][c].contains(&edge.line) {
                raw_lines[r][c].push(edge.line);
            }
        }

        let mut cells = Vec::with_capacity(n);
        let mut feedback = Vec::new();
        for r in 0..n {
            let mut row_cells = Vec::with_capacity(n);
            for c in 0..n {
                let count = raw_counts[r][c];
                let labels = std::mem::take(&mut raw_labels[r][c]);
                let lines = std::mem::take(&mut raw_lines[r][c]);
                let value = if count == 0 {
                    String::new()
                } else if count == 1 && !labels.is_empty() {
                    labels[0].clone()
                } else {
                    count.to_string()
                };
                let is_feedback = count > 0 && r >= c;
                if is_feedback {
                    feedback.push(DsmFeedback {
                        from: nodes[r].clone(),
                        to: nodes[c].clone(),
                        row: r,
                        column: c,
                        count,
                        value: value.clone(),
                        lines: lines.clone(),
                    });
                }
                row_cells.push(DsmCell {
                    count,
                    value,
                    labels,
                    lines,
                    feedback: is_feedback,
                });
            }
            cells.push(row_cells);
        }

        Dsm {
            order,
            nodes,
            node_groups,
            groups: graph.groups.clone(),
            cells,
            blocks,
            block_spans,
            feedback,
        }
    }

    pub fn occupied_count(&self) -> usize {
        self.cells
            .iter()
            .flat_map(|r| r.iter())
            .filter(|c| c.count > 0)
            .count()
    }

    pub fn group_title(&self, gid: usize) -> String {
        let mut parts = Vec::new();
        let mut cur = Some(gid);
        let mut guard = 0usize;
        while let Some(id) = cur {
            if guard > self.groups.len() {
                break;
            }
            guard += 1;
            let Some(g) = self.groups.get(id) else { break };
            parts.push(g.name.as_str());
            cur = g.parent;
        }
        parts.reverse();
        parts.join(" / ")
    }

    /// Groups that contain no nodes and have no child groups (empty subgraphs
    /// or packages, REQ-208).
    fn empty_leaf_groups(&self) -> Vec<usize> {
        let mut has_nodes = vec![false; self.groups.len()];
        for &g in &self.node_groups {
            if let Some(gid) = g
                && gid < has_nodes.len()
            {
                has_nodes[gid] = true;
            }
        }
        let mut has_children = vec![false; self.groups.len()];
        for g in &self.groups {
            if let Some(parent) = g.parent
                && parent < has_children.len()
            {
                has_children[parent] = true;
            }
        }
        (0..self.groups.len())
            .filter(|&gid| !has_nodes[gid] && !has_children[gid])
            .collect()
    }

    /// Formats the dependency matrix as a GitHub-Flavored Markdown table,
    /// including bold group header rows for subgraphs and packages (REQ-207).
    pub fn markdown(&self) -> String {
        let escape = |text: &str| text.replace('|', "\\|").replace('\n', "<br/>");
        let n = self.nodes.len();
        let mut out = String::from("| source \\ target |");
        for col in &self.nodes {
            out.push_str(&format!(" {} |", escape(col)));
        }
        out.push_str("\n|---|");
        for _ in 0..n {
            out.push_str("---|");
        }
        out.push('\n');

        let mut prev_group: Option<usize> = None;
        for (r, row) in self.cells.iter().enumerate() {
            if self.node_groups[r] != prev_group {
                if let Some(gid) = self.node_groups[r] {
                    out.push_str(&format!("| **{}** |", escape(&self.group_title(gid))));
                    for _ in 0..n {
                        out.push_str("  |");
                    }
                    out.push('\n');
                }
                prev_group = self.node_groups[r];
            }
            out.push_str(&format!("| {} |", escape(&self.nodes[r])));
            for cell in row {
                out.push_str(&format!(" {} |", escape(&cell.value)));
            }
            out.push('\n');
        }
        for gid in self.empty_leaf_groups() {
            out.push_str(&format!("| **{}** |", escape(&self.group_title(gid))));
            for _ in 0..n {
                out.push_str("  |");
            }
            out.push('\n');
        }
        out
    }

    /// Builds [`omaspec_uml::table::Table`] for SVG / PNG / PDF rendering.
    ///
    /// When `N > 10` (e.g. 30 nodes), rows are numbered `1 · Name` .. `N · Name`
    /// and column headers use compact `1` .. `N` indices so large matrices stay
    /// compact, square and legible (REQ-207). Long headers wrap automatically
    /// and break on `<br/>` / `\n` (REQ-224). Contiguous coupled cycle blocks
    /// are framed (REQ-208), and empty subgraphs appear as group banners.
    pub fn table(&self) -> omaspec_uml::table::Table {
        use omaspec_uml::table::{Cell as Drawn, Frame, Row, Table, Tone};
        let n = self.nodes.len();
        let numbered = n > 10;
        let columns: Vec<String> = if numbered {
            (1..=n).map(|i| i.to_string()).collect()
        } else {
            self.nodes.clone()
        };

        let mut rows = Vec::new();
        let mut row_of_node = Vec::with_capacity(n);
        let mut prev_group: Option<usize> = None;
        for (r, row) in self.cells.iter().enumerate() {
            if self.node_groups[r] != prev_group {
                if let Some(gid) = self.node_groups[r] {
                    rows.push(Row {
                        head: self.group_title(gid),
                        depth: 0,
                        group: true,
                        cells: Vec::new(),
                    });
                }
                prev_group = self.node_groups[r];
            }
            let head = if numbered {
                format!("{} · {}", r + 1, self.nodes[r])
            } else {
                self.nodes[r].clone()
            };
            let depth = usize::from(self.node_groups[r].is_some());
            let drawn_cells = row
                .iter()
                .enumerate()
                .map(|(c, cell)| {
                    let tone = if cell.feedback {
                        Tone::Warned
                    } else if r == c {
                        Tone::Diagonal
                    } else {
                        Tone::Plain
                    };
                    let lines = if cell.value.is_empty() {
                        Vec::new()
                    } else {
                        vec![(cell.value.clone(), cell.lines.first().copied())]
                    };
                    Drawn {
                        tone,
                        lines,
                        from: None,
                    }
                })
                .collect();
            row_of_node.push(rows.len());
            rows.push(Row {
                head,
                depth,
                group: false,
                cells: drawn_cells,
            });
        }
        for gid in self.empty_leaf_groups() {
            rows.push(Row {
                head: self.group_title(gid),
                depth: 0,
                group: true,
                cells: Vec::new(),
            });
        }

        let frames: Vec<Frame> = self
            .block_spans
            .iter()
            .filter_map(|&(start, end)| {
                let &row_start = row_of_node.get(start)?;
                let &row_end = row_of_node.get(end)?;
                Some(Frame {
                    row_start,
                    row_end,
                    col_start: start,
                    col_end: end,
                })
            })
            .collect();

        Table {
            corner: "source \\ target".into(),
            columns,
            rows,
            compact: numbered,
            frames,
        }
    }

    /// Structured JSON report for `omaspec matrix --json` and MCP `matrix`
    /// (REQ-207, REQ-208).
    pub fn report(&self) -> Value {
        let n = self.nodes.len();
        let matrix_grid: Vec<Vec<&str>> = self
            .cells
            .iter()
            .map(|row| row.iter().map(|c| c.value.as_str()).collect())
            .collect();

        let mut occupied_cells = Vec::new();
        for (r, row) in self.cells.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                if cell.count == 0 {
                    continue;
                }
                occupied_cells.push(json!({
                    "from": self.nodes[r],
                    "to": self.nodes[c],
                    "row": r,
                    "column": c,
                    "count": cell.count,
                    "value": cell.value,
                    "labels": cell.labels,
                    "feedback": cell.feedback,
                    "lines": cell.lines.iter().map(|l| l + 1).collect::<Vec<_>>(),
                }));
            }
        }

        let groups_json: Vec<Value> = self
            .groups
            .iter()
            .enumerate()
            .map(|(gid, g)| {
                let members: Vec<&str> = self
                    .nodes
                    .iter()
                    .zip(&self.node_groups)
                    .filter_map(|(name, &ng)| (ng == Some(gid)).then_some(name.as_str()))
                    .collect();
                json!({
                    "name": g.name,
                    "title": self.group_title(gid),
                    "parent": g.parent.and_then(|p| self.groups.get(p)).map(|pg| pg.name.as_str()),
                    "nodes": members,
                })
            })
            .collect();

        let feedback_json: Vec<Value> = self
            .feedback
            .iter()
            .map(|f| {
                json!({
                    "from": f.from,
                    "to": f.to,
                    "row": f.row,
                    "column": f.column,
                    "count": f.count,
                    "value": f.value,
                    "lines": f.lines.iter().map(|l| l + 1).collect::<Vec<_>>(),
                })
            })
            .collect();

        json!({
            "kind": "dsm",
            "order": self.order.name(),
            "size": n,
            "occupied": occupied_cells.len(),
            "nodes": self.nodes,
            "groups": groups_json,
            "blocks": self.blocks,
            "feedback": feedback_json,
            "matrix": matrix_grid,
            "cells": occupied_cells,
        })
    }
}

fn disambiguate_names(nodes: &[DsmNode]) -> Vec<String> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for node in nodes {
        *counts.entry(node.name.as_str()).or_insert(0) += 1;
    }
    nodes
        .iter()
        .map(|node| {
            if counts.get(node.name.as_str()).copied().unwrap_or(0) > 1 && node.id != node.name {
                format!("{} ({})", node.name, node.id)
            } else {
                node.name.clone()
            }
        })
        .collect()
}

fn group_order(n: usize, nodes: &[DsmNode], groups: &[DsmGroup]) -> Vec<usize> {
    let mut out = Vec::with_capacity(n);
    let mut seen = vec![false; n];

    fn visit_group(
        gid: usize,
        nodes: &[DsmNode],
        groups: &[DsmGroup],
        seen: &mut [bool],
        out: &mut Vec<usize>,
    ) {
        for (idx, node) in nodes.iter().enumerate() {
            if !seen[idx] && node.group == Some(gid) {
                seen[idx] = true;
                out.push(idx);
            }
        }
        for (child_gid, grp) in groups.iter().enumerate() {
            if grp.parent == Some(gid) {
                visit_group(child_gid, nodes, groups, seen, out);
            }
        }
    }

    for (gid, grp) in groups.iter().enumerate() {
        if grp.parent.is_none() {
            visit_group(gid, nodes, groups, &mut seen, &mut out);
        }
    }
    for (idx, was_seen) in seen.into_iter().enumerate() {
        if !was_seen {
            out.push(idx);
        }
    }
    out
}

/// Deterministic Tarjan SCCs + Kahn topological sort of the condensation DAG +
/// greedy forward cycle walk inside each multi-node SCC.
fn flow_order_and_blocks(n: usize, edges: &[DsmEdge]) -> (Vec<usize>, Vec<Vec<usize>>) {
    if n == 0 {
        return (Vec::new(), Vec::new());
    }
    let mut adj = vec![Vec::<usize>::new(); n];
    let mut has_self_loop = vec![false; n];
    for e in edges {
        if e.from < n && e.to < n {
            if e.from == e.to {
                has_self_loop[e.from] = true;
            } else if !adj[e.from].contains(&e.to) {
                adj[e.from].push(e.to);
            }
        }
    }

    // Tarjan's strongly connected components.
    struct Tarjan<'a> {
        adj: &'a [Vec<usize>],
        index: usize,
        indices: Vec<Option<usize>>,
        lowlink: Vec<usize>,
        on_stack: Vec<bool>,
        stack: Vec<usize>,
        sccs: Vec<Vec<usize>>,
    }

    impl Tarjan<'_> {
        fn strongconnect(&mut self, v: usize) {
            let idx = self.index;
            self.index += 1;
            self.indices[v] = Some(idx);
            self.lowlink[v] = idx;
            self.stack.push(v);
            self.on_stack[v] = true;

            for &w in &self.adj[v] {
                if self.indices[w].is_none() {
                    self.strongconnect(w);
                    self.lowlink[v] = self.lowlink[v].min(self.lowlink[w]);
                } else if self.on_stack[w] {
                    self.lowlink[v] = self.lowlink[v].min(self.indices[w].unwrap());
                }
            }

            if self.lowlink[v] == idx {
                let mut comp = Vec::new();
                while let Some(w) = self.stack.pop() {
                    self.on_stack[w] = false;
                    comp.push(w);
                    if w == v {
                        break;
                    }
                }
                comp.sort_unstable();
                self.sccs.push(comp);
            }
        }
    }

    let mut tarjan = Tarjan {
        adj: &adj,
        index: 0,
        indices: vec![None; n],
        lowlink: vec![0; n],
        on_stack: vec![false; n],
        stack: Vec::new(),
        sccs: Vec::new(),
    };
    for v in 0..n {
        if tarjan.indices[v].is_none() {
            tarjan.strongconnect(v);
        }
    }

    let sccs = tarjan.sccs;
    let num_sccs = sccs.len();
    let mut scc_of = vec![0usize; n];
    for (cid, comp) in sccs.iter().enumerate() {
        for &u in comp {
            scc_of[u] = cid;
        }
    }

    // Build condensation DAG.
    let mut dag_adj = vec![Vec::<usize>::new(); num_sccs];
    let mut dag_in = vec![0usize; num_sccs];
    let mut has_ext_in = vec![false; n];
    for e in edges {
        if e.from < n && e.to < n {
            let (cu, cv) = (scc_of[e.from], scc_of[e.to]);
            if cu != cv {
                has_ext_in[e.to] = true;
                if !dag_adj[cu].contains(&cv) {
                    dag_adj[cu].push(cv);
                    dag_in[cv] += 1;
                }
            }
        }
    }

    // Deterministic Kahn topological sort keyed by earliest source node index.
    let min_src: Vec<usize> = sccs.iter().map(|c| c[0]).collect();
    let mut ready: BTreeSet<(usize, usize)> = (0..num_sccs)
        .filter(|&c| dag_in[c] == 0)
        .map(|c| (min_src[c], c))
        .collect();
    let mut topo_sccs = Vec::with_capacity(num_sccs);
    while let Some((_, cid)) = ready.pop_first() {
        topo_sccs.push(cid);
        for &next in &dag_adj[cid] {
            dag_in[next] -= 1;
            if dag_in[next] == 0 {
                ready.insert((min_src[next], next));
            }
        }
    }

    let mut perm = Vec::with_capacity(n);
    let mut cycle_blocks = Vec::new();
    for cid in topo_sccs {
        let comp = &sccs[cid];
        if comp.len() == 1 {
            let u = comp[0];
            perm.push(u);
            if has_self_loop[u] {
                cycle_blocks.push(vec![u]);
            }
        } else {
            let ordered = order_within_scc(comp, &adj, &has_ext_in);
            perm.extend_from_slice(&ordered);
            cycle_blocks.push(ordered);
        }
    }
    (perm, cycle_blocks)
}

/// Orders nodes inside a strongly connected cycle block to follow forward flow
/// and minimize backward feedback edges.
fn order_within_scc(members: &[usize], adj: &[Vec<usize>], has_ext_in: &[bool]) -> Vec<usize> {
    let in_set: HashSet<usize> = members.iter().copied().collect();
    let mut placed: HashSet<usize> = HashSet::with_capacity(members.len());
    let mut order = Vec::with_capacity(members.len());

    // Start at the first node receiving an external incoming edge, else the
    // earliest node in source order.
    let first = members
        .iter()
        .copied()
        .find(|&u| has_ext_in[u])
        .unwrap_or(members[0]);
    placed.insert(first);
    order.push(first);

    while order.len() < members.len() {
        let last = *order.last().unwrap();
        // Prefer an unplaced direct successor of `last` inside the SCC so a
        // cycle `Sensor -> Controller -> Actuator -> Plant -> Sensor` stays in
        // natural forward chain order.
        let direct = adj[last]
            .iter()
            .copied()
            .find(|u| in_set.contains(u) && !placed.contains(u));
        let next = direct.unwrap_or_else(|| {
            // Otherwise pick the unplaced node with the fewest remaining
            // internal incoming edges and most remaining internal outgoing edges.
            members
                .iter()
                .copied()
                .filter(|u| !placed.contains(u))
                .max_by_key(|&u| {
                    let rem_out = adj[u]
                        .iter()
                        .filter(|v| in_set.contains(v) && !placed.contains(v))
                        .count() as isize;
                    let rem_in = members
                        .iter()
                        .filter(|&&w| !placed.contains(&w) && adj[w].contains(&u))
                        .count() as isize;
                    (rem_out - rem_in, -(u as isize))
                })
                .unwrap()
        });
        placed.insert(next);
        order.push(next);
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plantuml_5_node_6_edge_loop_yields_expected_dsm_blocks_and_feedback() {
        let puml = "\
@startuml
package \"Control Loop\" {
  [Sensor] --> [Controller] : measurement
  [Controller] --> [Actuator] : cmd
  [Actuator] --> [Plant] : drive
  [Plant] --> [Sensor] : physical
}
[Sensor] --> [Logger]
[Controller] --> [Logger]
@enduml
";
        let diagram = omaspec_uml::parse(puml).unwrap();
        let graph = DsmGraph::from_plantuml_diagram(&diagram).unwrap();
        let dsm = Dsm::of(&graph, DsmOrder::Flow);

        assert_eq!(
            dsm.nodes,
            ["Sensor", "Controller", "Actuator", "Plant", "Logger"]
        );
        assert_eq!(dsm.occupied_count(), 6);
        assert_eq!(dsm.cells[0][1].value, "measurement");
        assert_eq!(dsm.cells[1][0].value, "");
        assert_eq!(
            dsm.blocks,
            vec![vec![
                "Sensor".to_owned(),
                "Controller".to_owned(),
                "Actuator".to_owned(),
                "Plant".to_owned(),
            ]]
        );
        assert_eq!(dsm.feedback.len(), 1);
        assert_eq!(dsm.feedback[0].from, "Plant");
        assert_eq!(dsm.feedback[0].to, "Sensor");
        assert!(dsm.markdown().contains("**Control Loop**"));
    }

    #[test]
    fn linear_chain_has_no_feedback_and_parallel_edges_count_to_two() {
        let puml = "\
@startuml
[A] --> [B] : first
[A] --> [B] : second
[B] --> [C]
@enduml
";
        let diagram = omaspec_uml::parse(puml).unwrap();
        let graph = DsmGraph::from_plantuml_diagram(&diagram).unwrap();
        let dsm = Dsm::of(&graph, DsmOrder::Flow);
        assert_eq!(dsm.nodes, ["A", "B", "C"]);
        assert_eq!(dsm.cells[0][1].value, "2");
        assert_eq!(dsm.cells[0][1].count, 2);
        assert!(dsm.blocks.is_empty());
        assert!(dsm.feedback.is_empty());
    }

    #[test]
    fn thirty_node_matrix_uses_compact_numbered_columns() {
        let mut lines = String::from("@startuml\n");
        for i in 1..30 {
            lines.push_str(&format!(
                "[Component_{i:02}] --> [Component_{:02}]\n",
                i + 1
            ));
        }
        lines.push_str("@enduml\n");
        let diagram = omaspec_uml::parse(&lines).unwrap();
        let graph = DsmGraph::from_plantuml_diagram(&diagram).unwrap();
        let dsm = Dsm::of(&graph, DsmOrder::Flow);
        assert_eq!(dsm.nodes.len(), 30);
        let table = dsm.table();
        assert!(table.compact);
        assert_eq!(table.columns[0], "1");
        assert_eq!(table.columns[29], "30");
        assert!(table.rows[0].head.starts_with("1 · Component_01"));
    }

    #[test]
    fn cycle_block_spans_frame_coupled_blocks_and_empty_groups_appear() {
        let graph = DsmGraph {
            nodes: vec![
                DsmNode {
                    id: "A".into(),
                    name: clean_label("Order Service<br/>v2"),
                    group: Some(0),
                    line: 1,
                },
                DsmNode {
                    id: "B".into(),
                    name: clean_label("Billing<br />Worker"),
                    group: Some(0),
                    line: 2,
                },
                DsmNode {
                    id: "C".into(),
                    name: "Logger".into(),
                    group: None,
                    line: 3,
                },
            ],
            groups: vec![
                DsmGroup {
                    name: "Core".into(),
                    parent: None,
                },
                DsmGroup {
                    name: "Waiting Area".into(),
                    parent: None,
                },
            ],
            edges: vec![
                DsmEdge {
                    from: 0,
                    to: 1,
                    label: Some("charge".into()),
                    line: 4,
                },
                DsmEdge {
                    from: 1,
                    to: 0,
                    label: Some("retry".into()),
                    line: 5,
                },
                DsmEdge {
                    from: 0,
                    to: 2,
                    label: None,
                    line: 6,
                },
            ],
        };
        let dsm = Dsm::of(&graph, DsmOrder::Flow);
        assert_eq!(dsm.nodes[0], "Order Service\nv2");
        assert_eq!(dsm.nodes[1], "Billing\nWorker");
        assert_eq!(dsm.block_spans, vec![(0, 1)]);
        let table = dsm.table();
        assert_eq!(table.frames.len(), 1);
        assert_eq!(table.frames[0].col_start, 0);
        assert_eq!(table.frames[0].col_end, 1);
        assert!(
            table
                .rows
                .iter()
                .any(|row| row.group && row.head == "Waiting Area"),
            "empty subgraph must appear as group banner: {:?}",
            table.rows
        );
        let md = dsm.markdown();
        assert!(md.contains("Order Service<br/>v2"), "{md}");
        assert!(md.contains("**Waiting Area**"), "{md}");
    }
}
