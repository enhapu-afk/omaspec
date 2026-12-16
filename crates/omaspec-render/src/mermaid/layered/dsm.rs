//! Extracts a [`omaspec_model::DsmGraph`] from a Mermaid flowchart (`REQ-207`),
//! preserving exact source appearance order, subgraph hierarchy, edge labels
//! and arrow directionality while skipping invisible `~~~` layout links.

use std::collections::{HashMap, HashSet};

use mermaid_rs_renderer::{DiagramKind, Graph};
use omaspec_model::dsm::clean_label;
use omaspec_model::{DsmEdge, DsmGraph, DsmGroup, DsmNode};

use super::{flowchart, listings, parents, written};
use crate::mermaid::head;

pub(in crate::mermaid) fn dsm_graph(
    raw_graph: &Graph,
    source: &str,
    offset: usize,
) -> Option<DsmGraph> {
    if raw_graph.kind != DiagramKind::Flowchart {
        return None;
    }
    let mut repaired = None;
    let (graph, fix_opt) = match flowchart::apply(raw_graph, source, &mut repaired) {
        Ok((g, f)) => (g, Some(f)),
        Err(_) => (raw_graph, None),
    };
    let empty_inv = HashSet::new();
    let invisible = fix_opt.as_ref().map_or(&empty_inv, |f| &f.invisible);
    let written = written::read(graph, source, invisible);

    let mut parent = parents(graph);
    let nested = flowchart::empty_nesting(source);
    if nested.len() == parent.len() {
        for (index, up) in nested.into_iter().enumerate() {
            if graph.subgraphs[index].nodes.is_empty() {
                parent[index] = up;
            }
        }
    }
    let listing = listings(graph, &parent);

    let mut has_child_sub = vec![false; graph.subgraphs.len()];
    for p in parent.iter().flatten() {
        if *p < has_child_sub.len() {
            has_child_sub[*p] = true;
        }
    }
    let edge_endpoints: HashSet<&str> = graph
        .edges
        .iter()
        .enumerate()
        .filter(|(idx, _)| !invisible.contains(idx))
        .flat_map(|(_, edge)| [edge.from.as_str(), edge.to.as_str()])
        .collect();

    // An empty leaf subgraph referenced by an edge acts as a node in the matrix
    // so edges to/from it are preserved; an unreferenced empty subgraph stays
    // as a group banner (REQ-208).
    let mut empty_sub_node: HashMap<&str, (String, Option<usize>)> = HashMap::new();
    let mut sub_to_group: Vec<Option<usize>> = vec![None; graph.subgraphs.len()];
    let mut groups: Vec<DsmGroup> = Vec::new();
    for (idx, sub) in graph.subgraphs.iter().enumerate() {
        let is_empty_leaf = sub.nodes.is_empty() && !has_child_sub[idx];
        let title = clean_label(&sub.label);
        let name = if !title.is_empty() {
            title
        } else {
            sub.id
                .clone()
                .unwrap_or_else(|| format!("Group {}", idx + 1))
        };
        if is_empty_leaf
            && let Some(id) = sub.id.as_deref()
            && edge_endpoints.contains(id)
        {
            empty_sub_node.insert(id, (name, parent[idx]));
            continue;
        }
        let gid = groups.len();
        sub_to_group[idx] = Some(gid);
        groups.push(DsmGroup {
            name,
            parent: parent[idx],
        });
    }
    for g in &mut groups {
        g.parent = g.parent.and_then(|old| sub_to_group[old]);
    }

    let composite_of: HashSet<&str> = graph
        .subgraphs
        .iter()
        .enumerate()
        .filter(|(idx, _)| sub_to_group[*idx].is_some())
        .filter_map(|(_, s)| s.id.as_deref())
        .collect();

    let first_seen = source_node_order(source, graph);

    let mut leaf_ids: Vec<&String> = graph
        .nodes
        .keys()
        .filter(|id| !composite_of.contains(id.as_str()))
        .collect();
    if leaf_ids.is_empty() && groups.is_empty() {
        return None;
    }
    leaf_ids.sort_by(|a, b| {
        let pa = first_seen
            .get(a.as_str())
            .copied()
            .unwrap_or((usize::MAX, usize::MAX));
        let pb = first_seen
            .get(b.as_str())
            .copied()
            .unwrap_or((usize::MAX, usize::MAX));
        pa.cmp(&pb).then_with(|| a.cmp(b))
    });

    let mut id_to_idx: HashMap<&str, usize> = HashMap::with_capacity(leaf_ids.len());
    let mut nodes = Vec::with_capacity(leaf_ids.len());
    for (idx, id) in leaf_ids.into_iter().enumerate() {
        let node = &graph.nodes[id];
        let label = clean_label(&node.label);
        let (name, group) = if let Some((sub_name, sub_parent)) = empty_sub_node.get(id.as_str()) {
            let shown = if label.is_empty() || label == *id {
                sub_name.clone()
            } else {
                label
            };
            (shown, (*sub_parent).and_then(|old| sub_to_group[old]))
        } else {
            let shown = if label.is_empty() { id.clone() } else { label };
            let grp = listing.get(id).copied().and_then(|old| sub_to_group[old]);
            (shown, grp)
        };
        let line = written
            .nodes
            .get(id)
            .map(|w| w.line)
            .or_else(|| first_seen.get(id.as_str()).map(|(l, _)| *l))
            .unwrap_or(0)
            + offset;
        id_to_idx.insert(id.as_str(), idx);
        nodes.push(DsmNode {
            id: id.clone(),
            name,
            group,
            line,
        });
    }

    let mut edges = Vec::new();
    for (index, edge) in graph.edges.iter().enumerate() {
        if invisible.contains(&index) {
            continue;
        }
        let (Some(&u), Some(&v)) = (
            id_to_idx.get(edge.from.as_str()),
            id_to_idx.get(edge.to.as_str()),
        ) else {
            continue;
        };
        let label = edge
            .label
            .as_deref()
            .map(clean_label)
            .filter(|s| !s.is_empty());
        let line = written
            .edges
            .get(index)
            .copied()
            .flatten()
            .map_or(offset, |w| w.line + offset);
        match (edge.arrow_start, edge.arrow_end) {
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

/// Finds the first `(line, byte_offset)` where each node ID appears outside
/// quotes, brackets and pipe edge labels in `source`.
fn source_node_order(source: &str, graph: &Graph) -> HashMap<String, (usize, usize)> {
    let mut order: HashMap<String, (usize, usize)> = HashMap::new();
    let mut saw_header = false;
    let mut in_acc_descr = false;

    for (row, _raw, line) in head::significant(source) {
        if line.starts_with("%%") {
            continue;
        }
        if in_acc_descr {
            in_acc_descr = !line.contains('}');
            continue;
        }
        let first_word = line
            .split(|c: char| c.is_whitespace() || c == ';')
            .next()
            .unwrap_or("");
        if !saw_header {
            saw_header = true;
            let lower = first_word.to_ascii_lowercase();
            if lower.starts_with("flowchart") || lower == "graph" {
                if let Some((_, after)) = line.split_once(';') {
                    scan_statement(after, row, graph, &mut order);
                }
                continue;
            }
        }
        if matches!(
            first_word.to_ascii_lowercase().as_str(),
            "subgraph"
                | "end"
                | "direction"
                | "classdef"
                | "class"
                | "style"
                | "linkstyle"
                | "click"
                | "acctitle"
                | "accdescr"
        ) {
            if first_word.eq_ignore_ascii_case("accdescr")
                && line.contains('{')
                && !line.contains('}')
            {
                in_acc_descr = true;
            }
            continue;
        }
        scan_statement(line, row, graph, &mut order);
    }

    // Fallback for any node ID not matched by token scanning: use its first
    // appearance in subgraphs or edges.
    let mut seq = 0usize;
    for sub in &graph.subgraphs {
        for id in &sub.nodes {
            seq += 1;
            order.entry(id.clone()).or_insert((usize::MAX - 1, seq));
        }
    }
    for edge in &graph.edges {
        for id in [&edge.from, &edge.to] {
            seq += 1;
            order.entry(id.clone()).or_insert((usize::MAX - 1, seq));
        }
    }
    order
}

fn scan_statement(
    stmt: &str,
    row: usize,
    graph: &Graph,
    order: &mut HashMap<String, (usize, usize)>,
) {
    let masked = mask_labels_and_pipes(stmt);
    let bytes = masked.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Skip `:::className` suffixes so class names aren't confused with IDs.
        if bytes[i..].starts_with(b":::") {
            i += 3;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-'))
            {
                i += 1;
            }
            continue;
        }
        if is_id_char(bytes[i]) {
            let start = i;
            i += 1;
            while i < bytes.len() && is_id_char(bytes[i]) {
                i += 1;
            }
            // Strip trailing `@` from Mermaid v11 `Node@{ shape: ... }`.
            let token = masked[start..i].trim_end_matches('@');
            if !token.is_empty() && graph.nodes.contains_key(token) {
                order.entry(token.to_owned()).or_insert((row, start));
            }
        } else {
            i += 1;
        }
    }
}

fn is_id_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'@')
}

/// Replaces text inside `"..."`, `[...]`, `(...)`, `{...}` and `|...|` with
/// spaces so only bare node IDs and arrow operators remain.
fn mask_labels_and_pipes(stmt: &str) -> String {
    let mut out = Vec::with_capacity(stmt.len());
    let bytes = stmt.as_bytes();
    let mut i = 0;
    let mut in_quote = false;
    let mut in_pipe = false;
    let mut bracket_depth = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if in_quote {
            if b == b'\\' && i + 1 < bytes.len() {
                out.push(b' ');
                out.push(b' ');
                i += 2;
                continue;
            }
            if b == b'"' {
                in_quote = false;
            }
            out.push(b' ');
            i += 1;
            continue;
        }
        if b == b'"' {
            in_quote = true;
            out.push(b' ');
            i += 1;
            continue;
        }
        if bracket_depth > 0 {
            if matches!(b, b'[' | b'(' | b'{') {
                bracket_depth += 1;
            } else if matches!(b, b']' | b')' | b'}') {
                bracket_depth -= 1;
            }
            out.push(b' ');
            i += 1;
            continue;
        }
        if in_pipe {
            if b == b'|' {
                in_pipe = false;
            }
            out.push(b' ');
            i += 1;
            continue;
        }
        if matches!(b, b'[' | b'(' | b'{') {
            bracket_depth = 1;
            out.push(b' ');
            i += 1;
            continue;
        }
        if b == b'|' {
            in_pipe = true;
            out.push(b' ');
            i += 1;
            continue;
        }
        // Keep ASCII bytes; replace non-ASCII with space only inside ASCII scan.
        out.push(if b.is_ascii() { b } else { b'_' });
        i += 1;
    }
    String::from_utf8(out).unwrap_or_default()
}
