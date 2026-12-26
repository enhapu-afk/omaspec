//! Flowchart subgraphs folded to their box (docs/adr/0024): the subgraph
//! becomes a node of its id and title, what it held is gone, and a line
//! into it or out of it ends on that node. The box says what it holds,
//! *3 nodes · 2 links*, as a folded state or package does. Read from the
//! fold lines the pane adds after the diagram ([`omaspec_uml::fold`]).

use std::collections::{HashMap, HashSet};

use mermaid_rs_renderer::{Graph, Node, NodeShape};
use omaspec_uml::hand;

use super::flowchart::Fix;
use super::written::Written;

/// A graph with subgraphs folded, and what goes with it.
pub(super) struct Folded {
    pub graph: Graph,
    pub fix: Fix,
    /// Where its parts are written: a folded box's title where the
    /// subgraph's is, a line moved onto it where it was written, and one
    /// that stands for several lines alike on none.
    pub written: Written,
    /// The ids of the nodes the folded subgraphs held.
    pub hidden: HashSet<String>,
}

/// `graph`, `fix` and `written` with the subgraphs whose ids `names`
/// holds folded; `None` when none of them is a subgraph to fold.
pub(super) fn fold(
    graph: &Graph,
    source: &str,
    fix: &Fix,
    written: &Written,
    names: &[String],
) -> Option<Folded> {
    let mut parent = super::parents(graph);
    let nested = super::flowchart::empty_nesting(source);
    if nested.len() == parent.len() {
        for (index, up) in nested.into_iter().enumerate() {
            if graph.subgraphs[index].nodes.is_empty() {
                parent[index] = up;
            }
        }
    }
    let is_descendant = |mut child: usize, ancestor: usize| -> bool {
        let mut hops = 0;
        while let Some(up) = parent.get(child).copied().flatten() {
            if up == ancestor {
                return true;
            }
            hops += 1;
            if hops > parent.len() {
                break;
            }
            child = up;
        }
        false
    };
    // The outer one first, so one folded inside it folds nothing more.
    let mut chosen: Vec<usize> = graph
        .subgraphs
        .iter()
        .enumerate()
        .filter(|(_, sub)| sub.id.as_ref().is_some_and(|id| names.contains(id)))
        .map(|(index, _)| index)
        .collect();
    chosen.sort_by_key(|&index| std::cmp::Reverse(graph.subgraphs[index].nodes.len()));
    let mut hidden: HashSet<String> = HashSet::new();
    // Where each hidden node's lines go now.
    let mut redirect: HashMap<String, String> = HashMap::new();
    let mut gone: HashSet<usize> = HashSet::new();
    let mut folded: Vec<usize> = Vec::new();
    for index in chosen {
        let sub = &graph.subgraphs[index];
        let id = sub.id.clone()?;
        if hidden.contains(&id) || gone.contains(&index) {
            continue;
        }
        folded.push(index);
        for node in &sub.nodes {
            if node != &id && hidden.insert(node.clone()) {
                redirect.insert(node.clone(), id.clone());
            }
        }
        // Subgraphs inside it go with it.
        for (other, inner) in graph.subgraphs.iter().enumerate() {
            if other != index
                && (is_descendant(other, index)
                    || (!inner.nodes.is_empty()
                        && inner.nodes.iter().all(|n| sub.nodes.contains(n))))
            {
                gone.insert(other);
                // A line to it ends on the box folded around it.
                if let Some(inner_id) = &inner.id
                    && inner_id != &id
                {
                    hidden.insert(inner_id.clone());
                    redirect.insert(inner_id.clone(), id.clone());
                }
            }
        }
    }
    if folded.is_empty() {
        return None;
    }
    let mut out = graph.clone();
    for id in &hidden {
        out.nodes.remove(id);
        out.node_order.remove(id);
    }
    for &index in &folded {
        let sub = &graph.subgraphs[index];
        let id = sub.id.clone()?;
        let held = |node: &String| redirect.get(node) == Some(&id);
        let nodes = sub
            .nodes
            .iter()
            .filter(|n| *n != &id && graph.nodes.contains_key(*n) && held(n))
            .count();
        // A line `~~~` only places its ends: it is not drawn, nor counted.
        let links = graph
            .edges
            .iter()
            .enumerate()
            .filter(|(edge_index, edge)| {
                !fix.invisible.contains(edge_index)
                    && (held(&edge.from) || edge.from == id)
                    && (held(&edge.to) || edge.to == id)
                    && (held(&edge.from) || held(&edge.to))
            })
            .count();
        let order = graph
            .node_order
            .get(&id)
            .copied()
            .into_iter()
            .chain(
                sub.nodes
                    .iter()
                    .filter_map(|n| graph.node_order.get(n))
                    .copied(),
            )
            .min()
            .unwrap_or(graph.node_order.len());
        out.node_order.insert(id.clone(), order);
        out.nodes.insert(
            id.clone(),
            Node {
                id,
                label: holding(&sub.label, nodes, links),
                shape: NodeShape::Rectangle,
                value: None,
                icon: None,
            },
        );
    }
    let to = |node: &String| redirect.get(node).unwrap_or(node).clone();
    let kept_subgraphs: Vec<usize> = (0..graph.subgraphs.len())
        .filter(|index| !folded.contains(index) && !gone.contains(index))
        .collect();
    out.subgraphs = kept_subgraphs
        .iter()
        .map(|&kept_index| {
            let mut sub = graph.subgraphs[kept_index].clone();
            let mut seen = HashSet::new();
            sub.nodes = sub
                .nodes
                .iter()
                .map(to)
                .filter(|n| seen.insert(n.clone()))
                .collect();
            // An empty folded subgraph nested inside `kept_index` had no
            // nodes to map through `to`: place its folded box here too.
            for &folded_index in &folded {
                if is_descendant(folded_index, kept_index)
                    && let Some(folded_id) = &graph.subgraphs[folded_index].id
                    && seen.insert(folded_id.clone())
                {
                    sub.nodes.push(folded_id.clone());
                }
            }
            sub
        })
        .collect();
    let folded_ids: HashSet<&str> = folded
        .iter()
        .filter_map(|&index| graph.subgraphs[index].id.as_deref())
        .collect();
    let mut kept = HashMap::new();
    let mut moved: HashMap<String, (usize, bool)> = HashMap::new();
    let mut edges_written = Vec::with_capacity(graph.edges.len());
    let mut edges_ranks: Vec<u8> = Vec::with_capacity(graph.edges.len());
    out.edges = Vec::with_capacity(graph.edges.len());
    for (index, edge) in graph.edges.iter().enumerate() {
        let (from, end) = (to(&edge.from), to(&edge.to));
        let shifted = redirect.contains_key(&edge.from) || redirect.contains_key(&edge.to);
        // A line within a folded subgraph is inside its box.
        if from == end && shifted {
            continue;
        }
        let mut edge = edge.clone();
        edge.from = from;
        edge.to = end;
        let touches_folded = shifted
            || folded_ids.contains(edge.from.as_str())
            || folded_ids.contains(edge.to.as_str());
        let hidden_edge = fix.invisible.contains(&index);
        let edge_rank = fix
            .ranks
            .get(&index)
            .copied()
            .unwrap_or_else(|| written.ranks.get(index).copied().unwrap_or(1));
        // Of the lines moved onto a folded box, one of those alike, whose
        // words then no one line writes. Keep visible (`---`) and invisible
        // (`~~~`) edges distinct so neither swallows the other.
        if touches_folded {
            let key = format!("{hidden_edge}:{edge:?}");
            if let Some(&(first, first_shifted)) = moved.get(&key) {
                if shifted {
                    if first_shifted {
                        edges_written[first] = None;
                        edges_ranks[first] = edges_ranks[first].max(edge_rank);
                    }
                    continue;
                } else if first_shifted {
                    // An explicit line to the folded box replaces an alike
                    // redirected one and keeps its own source line.
                    edges_written[first] = written.edges.get(index).copied().flatten();
                    edges_ranks[first] = edge_rank;
                    moved.insert(key, (first, false));
                    continue;
                }
            } else {
                moved.insert(key, (out.edges.len(), shifted));
            }
        }
        kept.insert(index, out.edges.len());
        edges_written.push(written.edges.get(index).copied().flatten());
        edges_ranks.push(edge_rank);
        out.edges.push(edge);
    }
    let mut nodes = written.nodes.clone();
    nodes.retain(|id, _| !hidden.contains(id));
    let mut node_lines = written.node_lines.clone();
    node_lines.retain(|id, _| !hidden.contains(id));
    for &index in &folded {
        if let (Some(id), Some(Some(at))) =
            (&graph.subgraphs[index].id, written.subgraphs.get(index))
        {
            nodes.insert(id.clone(), *at);
        }
        if let (Some(id), Some(Some(line))) = (
            &graph.subgraphs[index].id,
            written.subgraph_lines.get(index),
        ) {
            node_lines.insert(id.clone(), *line);
        }
    }
    let written = Written {
        edges: edges_written,
        ranks: edges_ranks,
        nodes,
        node_lines,
        subgraphs: kept_subgraphs
            .iter()
            .map(|&index| written.subgraphs.get(index).copied().flatten())
            .collect(),
        subgraph_lines: kept_subgraphs
            .iter()
            .map(|&index| written.subgraph_lines.get(index).copied().flatten())
            .collect(),
    };
    let fix = Fix {
        invisible: fix
            .invisible
            .iter()
            .filter_map(|i| kept.get(i).copied())
            .collect(),
        ranks: std::collections::HashMap::new(),
        doubles: fix
            .doubles
            .iter()
            .filter(|n| !hidden.contains(*n))
            .cloned()
            .collect(),
        bare: fix
            .bare
            .iter()
            .filter(|n| !hidden.contains(*n))
            .cloned()
            .collect(),
        forms: fix
            .forms
            .iter()
            .filter(|(n, _)| !hidden.contains(*n))
            .map(|(n, form)| (n.clone(), *form))
            .collect(),
        collapsed: Vec::new(),
        grid_cells: fix
            .grid_cells
            .iter()
            .filter(|(n, _)| !hidden.contains(*n))
            .map(|(n, cell)| (n.clone(), *cell))
            .collect(),
    };
    Some(Folded {
        graph: out,
        fix,
        written,
        hidden,
    })
}

/// A folded subgraph's `label` with what it held under it, as Mermaid
/// writes a second line: in a markdown string on a line of its own.
fn holding(label: &str, nodes: usize, links: usize) -> String {
    let counted = |n: usize, word: &str| match n {
        1 => format!("1 {word}"),
        _ => format!("{n} {word}s"),
    };
    let said = format!("{} · {}", counted(nodes, "node"), counted(links, "link"));
    match label
        .trim()
        .strip_prefix('`')
        .and_then(|rest| rest.strip_suffix('`'))
    {
        Some(inner) => format!("`{inner}\n{said}`"),
        None => format!("{label}<br/>{said}"),
    }
}

/// The entries of lines by hand that name no hidden node.
pub(super) fn lines(
    hands: &[(usize, hand::Line)],
    hidden: &HashSet<String>,
) -> Vec<(usize, hand::Line)> {
    hands
        .iter()
        .filter(|(_, line)| !hidden.contains(&line.key.from) && !hidden.contains(&line.key.to))
        .cloned()
        .collect()
}

/// The holds that name no hidden node.
pub(super) fn holds(
    held: &[(usize, hand::Hold)],
    hidden: &HashSet<String>,
) -> Vec<(usize, hand::Hold)> {
    held.iter()
        .filter(|(_, hold)| !hidden.contains(&hold.name) && !hidden.contains(&hold.beside))
        .cloned()
        .collect()
}
