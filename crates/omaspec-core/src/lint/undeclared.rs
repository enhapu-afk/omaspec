//! Opt-in check for nodes, states, classes, entities and blocks used
//! without an explicit declaration (`--require-declared`, REQ-241).
//!
//! For PlantUML and Mermaid diagrams parsed natively by `omaspec-uml`,
//! this reads the engine's [`Mention`]s directly. For Mermaid flowcharts
//! (which mmdr parses without keeping declaration vs. use), it extracts
//! [`Mention`]s using [`crate::mermaid_flow`]'s statement and link lexer:
//! standalone node statements, subgraphs, and edge endpoints with an
//! explicit inline shape or label (`A[Start] --> B_typo`) count as
//! declared; bare edge endpoints (`B_typo`, `B_typo:::hot`) and targets
//! of `class`, `style` and `click` count as uses.

use std::collections::{HashMap, HashSet};

use omaspec_uml::Mention;

use super::fix::safe_renamed;
use super::{Finding, Near, Severity};
use crate::lint::Fix;
use crate::mermaid_flow::{carried, links, statements};
use crate::mermaid_head::{Head, head_in, head_line, kind_of};

/// Reports every name in `mentions` that is used without being explicitly
/// declared, offering a suggestion and autofix when one declared name is
/// uniquely close. Returns the set of undeclared names reported so other
/// typo rules (like `lone-state`) can avoid duplicating them.
///
/// When `scoped` is true (signal-flow `@startflow`), declarations only
/// cover uses in the same [`Mention::place`] scope.
pub(super) fn check(
    mentions: &[Mention],
    lines: &[&str],
    scoped: bool,
    findings: &mut Vec<Finding>,
) -> HashSet<String> {
    if scoped {
        return check_scoped(mentions, lines, findings);
    }
    let mut declared: HashSet<String> = HashSet::new();
    let mut keys: Vec<String> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut qualified_keys: Vec<String> = Vec::new();
    let mut seen_qualified: HashSet<String> = HashSet::new();
    for m in mentions.iter().filter(|m| m.declares) {
        if m.name.is_empty() || m.name == "[*]" {
            continue;
        }
        declared.insert(m.name.clone());
        if seen_keys.insert(m.name.clone()) {
            keys.push(m.name.clone());
        }
        if !m.place.is_empty() {
            for sep in [".", "::", "/"] {
                let mut qualified = String::new();
                for (seg, _) in &m.place {
                    qualified.push_str(seg);
                    qualified.push_str(sep);
                }
                qualified.push_str(&m.name);
                declared.insert(qualified.clone());
                if seen_qualified.insert(qualified.clone()) {
                    qualified_keys.push(qualified);
                }
            }
        }
    }
    let key_refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    let near = Near::new(&key_refs);
    let mut all_qualified_refs: Vec<&str> = key_refs.clone();
    all_qualified_refs.extend(qualified_keys.iter().map(String::as_str));
    let near_qualified = Near::new(&all_qualified_refs);
    let mut warned: HashSet<String> = HashSet::new();
    for m in mentions.iter().filter(|m| !m.declares) {
        let name = m.name.as_str();
        if name.is_empty() || name == "[*]" || is_declared(name, &m.place, &declared) {
            continue;
        }
        if !warned.insert(name.to_owned()) {
            continue;
        }
        let lookup_near = if name.contains('.') || name.contains("::") || name.contains('/') {
            &near_qualified
        } else {
            &near
        };
        push_finding(name, m.line, lookup_near, lines, findings);
    }
    warned
}

fn check_scoped(
    mentions: &[Mention],
    lines: &[&str],
    findings: &mut Vec<Finding>,
) -> HashSet<String> {
    let mut declared: HashMap<&[(String, usize)], HashSet<&str>> = HashMap::new();
    let mut keys_by_scope: HashMap<&[(String, usize)], Vec<&str>> = HashMap::new();
    for m in mentions.iter().filter(|m| m.declares) {
        if m.name.is_empty() {
            continue;
        }
        let scope = m.place.as_slice();
        if declared.entry(scope).or_default().insert(m.name.as_str()) {
            keys_by_scope
                .entry(scope)
                .or_default()
                .push(m.name.as_str());
        }
    }
    let nears: HashMap<&[(String, usize)], Near<'_>> = keys_by_scope
        .iter()
        .map(|(&scope, keys)| (scope, Near::new(keys)))
        .collect();
    let empty_near = Near::new(&[]);
    let mut warned: HashSet<(Vec<(String, usize)>, String)> = HashSet::new();
    let mut reported: HashSet<String> = HashSet::new();
    for m in mentions.iter().filter(|m| !m.declares) {
        let name = m.name.as_str();
        if name.is_empty() {
            continue;
        }
        let scope = m.place.as_slice();
        // If this mention is inside a block's port scope (`[parent..., (block, 0)]`)
        // and `block` itself is not declared in `parent`, don't double-report its
        // port as undeclared; `block` itself is already reported in `parent`.
        if let Some(((owner, _), parent)) = scope.split_last()
            && !declared
                .get(parent)
                .is_some_and(|set| set.contains(owner.as_str()))
        {
            continue;
        }
        if declared.get(scope).is_some_and(|set| set.contains(name)) {
            continue;
        }
        if !warned.insert((m.place.clone(), name.to_owned())) {
            continue;
        }
        reported.insert(name.to_owned());
        let near = nears.get(scope).unwrap_or(&empty_near);
        push_finding(name, m.line, near, lines, findings);
    }
    reported
}

fn strip_leading_sep(name: &str) -> Option<(&str, &str)> {
    for sep in ["::", ".", "/"] {
        if let Some(rest) = name.strip_prefix(sep)
            && !rest.is_empty()
        {
            return Some((sep, rest));
        }
    }
    None
}

fn is_declared(name: &str, place: &[(String, usize)], declared: &HashSet<String>) -> bool {
    if let Some((_, root_name)) = strip_leading_sep(name) {
        return declared.contains(root_name);
    }
    if declared.contains(name) {
        return true;
    }
    if !place.is_empty() {
        for start in 0..place.len() {
            for sep in [".", "::", "/"] {
                let mut qualified = String::new();
                for (seg, _) in &place[start..] {
                    qualified.push_str(seg);
                    qualified.push_str(sep);
                }
                qualified.push_str(name);
                if declared.contains(&qualified) {
                    return true;
                }
            }
        }
    }
    false
}

fn push_finding(
    name: &str,
    line: usize,
    near: &Near<'_>,
    lines: &[&str],
    findings: &mut Vec<Finding>,
) {
    let (prefix, probe) = match strip_leading_sep(name) {
        Some((sep, rest)) => (sep, rest),
        None => ("", name),
    };
    let suggestion = near.unique_of(probe);
    let (message, fix) = match suggestion {
        Some(meant) => {
            let replacement = format!("{prefix}{meant}");
            (
                format!("`{name}` is not declared. Did you mean `{replacement}`?"),
                lines
                    .get(line)
                    .and_then(|raw| safe_renamed(raw, name, &replacement))
                    .map(|with| {
                        Fix::replace(format!("Write {replacement} for {name}"), line, with)
                    }),
            )
        }
        None => (format!("`{name}` is not declared."), None),
    };
    findings.push(Finding::new("undeclared-node", line, Severity::Warning, message).with(fix));
}

/// Extracts node declarations and uses from a Mermaid flowchart, graph or
/// swimlane body (`body` starts at `offset` in the whole document).
pub(super) fn flowchart_mentions(body: &str, offset: usize) -> Vec<Mention> {
    let lines: Vec<&str> = body.split('\n').collect();
    let Some(head) = head_line(&lines) else {
        return Vec::new();
    };
    let headed = match kind_of(lines[head]) {
        Some("flowchart" | "graph" | "swimlane") => true,
        Some(_) => return Vec::new(),
        None if head_in(&lines, head) == Head::Flowchart => false,
        None => return Vec::new(),
    };

    let mut out = Vec::new();
    let (mut directive, mut described) = (false, false);
    let mut open = (0usize, false);
    let mut pending = String::new();
    let mut pending_line = 0usize;
    let mut skip_first = false;

    for (index, &line) in lines.iter().enumerate().skip(head) {
        let trimmed = line.trim();
        if open == (0, false) {
            if described {
                described = !trimmed.contains('}');
                continue;
            }
            if directive {
                directive = !trimmed.contains("}%%");
                continue;
            }
            if trimmed.starts_with("%%{") {
                directive = !trimmed.contains("}%%");
                continue;
            }
            if trimmed.is_empty() || trimmed.starts_with("%%") {
                continue;
            }
            if trimmed
                .strip_prefix("accDescr")
                .is_some_and(|rest| rest.trim_start().starts_with('{'))
            {
                described = !trimmed.contains('}');
                continue;
            }
            let word = trimmed
                .split(|c: char| c.is_whitespace() || c == ':')
                .next()
                .unwrap_or("");
            if matches!(word, "accTitle" | "accDescr" | "title") {
                continue;
            }
            pending.clear();
            pending.push_str(line);
            pending_line = index + offset;
            skip_first = index == head && headed;
        } else {
            pending.push('\n');
            pending.push_str(line);
        }

        open = carried(line, open);
        if open == (0, false) {
            collect_logical_line(&pending, pending_line, skip_first, &mut out);
            pending.clear();
            skip_first = false;
        }
    }
    if !pending.is_empty() {
        collect_logical_line(&pending, pending_line, skip_first, &mut out);
    }
    out
}

fn collect_logical_line(
    logical: &str,
    start_line: usize,
    skip_first: bool,
    out: &mut Vec<Mention>,
) {
    let mut parts = statements(logical).into_iter();
    if skip_first {
        parts.next();
    }
    for (start, end) in parts {
        let stmt = &logical[start..end];
        let base_line = start_line + line_breaks(&logical[..start]);
        collect_statement(stmt, base_line, out);
    }
}

fn line_breaks(text: &str) -> usize {
    text.bytes().filter(|&b| b == b'\n').count()
}

fn collect_statement(stmt: &str, base_line: usize, out: &mut Vec<Mention>) {
    let trimmed = stmt.trim();
    if trimmed.is_empty() {
        return;
    }
    let trim_offset = stmt.len() - stmt.trim_start().len();
    let stmt_line = base_line + line_breaks(&stmt[..trim_offset]);

    // Recognize Mermaid keyword directives BEFORE checking `links(stmt)`, so
    // dashes in titles/subgraph names/classDef names (`subgraph Foo -- Bar`,
    // `classDef my--style fill:#fff`) are not misread as edges, while still
    // letting keyword-named nodes (`style --> A`, `style:::hot`) pass through.
    if let Some(rest) = keyword_rest(trimmed, "subgraph") {
        if let Some(id) = subgraph_id(rest) {
            out.push(Mention::declared(id, "", stmt_line));
        }
        return;
    }
    if trimmed == "end"
        || keyword_rest(trimmed, "direction").is_some()
        || keyword_rest(trimmed, "classDef").is_some()
        || keyword_rest(trimmed, "linkStyle").is_some()
        || keyword_rest(trimmed, "title").is_some()
        || colon_keyword(trimmed, "accTitle")
        || colon_keyword(trimmed, "accDescr")
    {
        return;
    }
    if let Some(rest) = keyword_rest(trimmed, "class")
        && links(trimmed).is_empty()
    {
        collect_class_refs(rest, stmt_line, out);
        return;
    }
    if let Some(rest) = keyword_rest(trimmed, "style")
        && links(trimmed).is_empty()
    {
        collect_style_refs(rest, stmt_line, out);
        return;
    }
    if let Some(rest) = keyword_rest(trimmed, "click")
        && links(trimmed).is_empty()
    {
        if let Some(id) = rest.split_whitespace().next()
            && !id.is_empty()
        {
            out.push(Mention::used(id, stmt_line));
        }
        return;
    }

    let link_spans = links(stmt);
    if !link_spans.is_empty() {
        collect_edge_statement(stmt, base_line, &link_spans, out);
        return;
    }

    for (seg_start, seg_end) in split_amps(stmt) {
        let piece = &stmt[seg_start..seg_end];
        if let Some(node) = parse_flow_node(piece) {
            let line = base_line + line_breaks(&stmt[..seg_start + node.offset]);
            out.push(Mention::declared(node.id, "", line));
        }
    }
}

/// Returns the text after `keyword` if `trimmed` begins with `keyword`
/// followed by whitespace (not `:::`, not a link like `style --> A` when
/// checked alongside `links`).
fn keyword_rest<'a>(trimmed: &'a str, keyword: &str) -> Option<&'a str> {
    let rest = trimmed.strip_prefix(keyword)?;
    rest.starts_with(char::is_whitespace).then_some(rest)
}

fn colon_keyword(trimmed: &str, keyword: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix(keyword) else {
        return false;
    };
    !rest.starts_with(":::")
        && (rest.is_empty() || rest.starts_with(|c: char| c.is_whitespace() || c == ':'))
}

fn collect_style_refs(rest: &str, line: usize, out: &mut Vec<Mention>) {
    // `style node1, node2 fill:#fff,stroke:#333` — IDs precede the first CSS
    // property token containing `:`.
    let mut ids_end = rest.len();
    for (idx, part) in rest.split_whitespace().enumerate() {
        if idx > 0 && part.contains(':') {
            if let Some(pos) = rest.find(part) {
                ids_end = pos;
            }
            break;
        }
    }
    for id in rest[..ids_end].split(',').map(str::trim) {
        if !id.is_empty() && id != "default" && !id.contains(':') {
            out.push(Mention::used(id, line));
        }
    }
}

fn collect_edge_statement(
    stmt: &str,
    base_line: usize,
    link_spans: &[crate::mermaid_flow::Link],
    out: &mut Vec<Mention>,
) {
    let mut from = 0usize;
    let total = link_spans.len();
    for (idx, (to, next)) in link_spans
        .iter()
        .map(|l| (l.start, l.end))
        .chain([(stmt.len(), stmt.len())])
        .enumerate()
    {
        let mut segment = &stmt[from..to];
        // Mermaid 11 edge IDs sit right before a link: `A e1@--> B`.
        if idx < total
            && let Some((before, edge_id, id_offset)) = strip_trailing_edge_id(segment)
        {
            let edge_line = base_line + line_breaks(&stmt[..from + id_offset]);
            out.push(Mention::declared(edge_id, "", edge_line));
            segment = before;
        }
        for (amp_start, amp_end) in split_amps(segment) {
            let piece = &segment[amp_start..amp_end];
            if let Some(node) = parse_flow_node(piece) {
                let line = base_line + line_breaks(&stmt[..from + amp_start + node.offset]);
                if node.has_shape {
                    out.push(Mention::declared(node.id, "", line));
                } else {
                    out.push(Mention::used(node.id, line));
                }
            }
        }
        from = next;
    }
}

/// Strips a trailing Mermaid 11 edge ID token (`e1@`) from `segment`,
/// returning the segment before it, the edge ID without `@`, and its byte
/// offset inside `segment`.
fn strip_trailing_edge_id(segment: &str) -> Option<(&str, &str, usize)> {
    let trimmed_end = segment.trim_end();
    let without_at = trimmed_end.strip_suffix('@')?;
    // Ensure the `@` is not preceded by whitespace or inside brackets/quotes.
    let token_start = without_at
        .char_indices()
        .rev()
        .find(|&(_, c)| c.is_whitespace() || matches!(c, ']' | ')' | '}' | '"'))
        .map_or(0, |(at, c)| at + c.len_utf8());
    let edge_id = &without_at[token_start..];
    if edge_id.is_empty()
        || !edge_id
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
    {
        return None;
    }
    // Must follow a node (not be the entire segment by itself).
    let before = &segment[..token_start];
    if before.trim().is_empty() {
        return None;
    }
    Some((before, edge_id, token_start))
}

fn collect_class_refs(rest: &str, line: usize, out: &mut Vec<Mention>) {
    let rest = rest.trim();
    // `class nodeId1, nodeId2 className1, className2` — read comma-separated
    // node IDs from the left until a whitespace boundary that is neither
    // preceded nor followed by `,`.
    let mut ids = Vec::new();
    let mut cur = rest;
    loop {
        cur = cur.trim_start();
        let end = cur
            .find(|c: char| c.is_whitespace() || c == ',')
            .unwrap_or(cur.len());
        let tok = &cur[..end];
        if tok.is_empty() {
            break;
        }
        let after = cur[end..].trim_start();
        if let Some(next) = after.strip_prefix(',') {
            ids.push(tok);
            cur = next;
        } else {
            // Only emit if a class name actually follows `tok`.
            if !after.is_empty() {
                ids.push(tok);
            }
            break;
        }
    }
    for id in ids {
        if !id.is_empty() {
            out.push(Mention::used(id, line));
        }
    }
}

/// Extracts the subgraph ID from the text following `subgraph`.
fn subgraph_id(rest: &str) -> Option<&str> {
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    if let Some(quoted) = rest.strip_prefix('"') {
        let end = quoted.find('"')?;
        let inner = quoted[..end].trim();
        return (!inner.is_empty()).then_some(inner);
    }
    // `subgraph id[Title]`, `subgraph id [Title]`, or `subgraph id@{ ... }`.
    let mut quote: Option<char> = None;
    let mut escape = false;
    for (at, ch) in rest.char_indices() {
        if let Some(q) = quote {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            continue;
        }
        if ch == '[' || rest[at..].starts_with("@{") {
            let prefix = rest[..at].trim();
            return (!prefix.is_empty()).then_some(prefix);
        }
    }
    Some(rest)
}

/// Splits `segment` on `&` outside quotes and brackets.
fn split_amps(segment: &str) -> Vec<(usize, usize)> {
    let mut parts = Vec::new();
    let (mut depth, mut quote, mut escape) = (0usize, false, false);
    let mut start = 0usize;
    let chars: Vec<(usize, char)> = segment.char_indices().collect();
    for (idx, &(at, ch)) in chars.iter().enumerate() {
        if quote {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                quote = false;
            }
        } else if ch == '"' {
            quote = true;
        } else if matches!(ch, '[' | '(' | '{') {
            depth += 1;
        } else if matches!(ch, ']' | ')' | '}') {
            depth = depth.saturating_sub(1);
        } else if ch == '>'
            && depth == 0
            && idx > 0
            && (chars[idx - 1].1.is_alphanumeric() || chars[idx - 1].1 == '_')
        {
            depth += 1;
        } else if ch == '&' && depth == 0 {
            parts.push((start, at));
            start = at + 1;
        }
    }
    parts.push((start, segment.len()));
    parts
}

struct FlowNode<'a> {
    id: &'a str,
    /// True when the token carries an explicit shape/label (`A[Start]`,
    /// `A(Round)`, `A{Check}`, `A>Flag]`, `A@{ shape: ... }`), false for
    /// bare identifiers (`B_typo`, `B_typo:::hot`).
    has_shape: bool,
    offset: usize,
}

fn parse_flow_node(raw: &str) -> Option<FlowNode<'_>> {
    let trimmed = raw.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    let offset = raw.len() - trimmed.len();
    let id_end = trimmed
        .find(|c: char| c.is_whitespace() || matches!(c, '[' | '(' | '{' | '>' | '@' | ':'))
        .unwrap_or(trimmed.len());
    let id = &trimmed[..id_end];
    if id.is_empty()
        || !id
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
    {
        return None;
    }
    let rest = trimmed[id_end..].trim_start();
    let has_shape = starts_shape(rest)
        || rest
            .strip_prefix(":::")
            .map(|after| {
                let end = after
                    .find(|c: char| c.is_whitespace() || matches!(c, '[' | '(' | '{' | '>' | '@'))
                    .unwrap_or(after.len());
                after[end..].trim_start()
            })
            .is_some_and(starts_shape);
    Some(FlowNode {
        id,
        has_shape,
        offset,
    })
}

fn starts_shape(rest: &str) -> bool {
    rest.starts_with(['[', '(', '{', '>']) || rest.starts_with("@{")
}

#[cfg(test)]
mod tests {
    use crate::Language::{Mermaid, PlantUml};
    use crate::lint::{Finding, Options, Severity, fix_all, lint, lint_with};

    fn strict_opts() -> Options {
        Options {
            require_declared: true,
        }
    }

    fn undeclared(code: &str, lang: crate::Language) -> Vec<Finding> {
        lint_with(code, lang, strict_opts())
            .into_iter()
            .filter(|f| matches!(f.code, "undeclared-node" | "undeclared-participant"))
            .collect()
    }

    #[test]
    fn mermaid_flowchart_flags_undeclared_bare_nodes_but_allows_inline_shapes() {
        let code = "flowchart TD\n  A[Alpha]\n  B[Beta]\n  A --> B_typo\n";
        assert!(lint(code, Mermaid).is_empty());
        let found = undeclared(code, Mermaid);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].code, "undeclared-node");
        assert_eq!(found[0].line, 3);
        assert_eq!(found[0].severity, Severity::Warning);
        assert!(found[0].message.contains("`B_typo`"), "{found:#?}");
        assert!(found[0].fix.is_none(), "{found:#?}");

        // Inline shape counts as declared (`A[Start]`), bare `B_typo` is flagged.
        let inline = "flowchart TD\n  A[Start] --> B_typo\n";
        let found = undeclared(inline, Mermaid);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`B_typo`"), "{found:#?}");

        // `@{ shape: ... }` counts as declared; `:::class` alone does not.
        let shaped = "flowchart TD\n  A@{ shape: cyl, label: \"DB\" } --> B_typo:::hot\n";
        let found = undeclared(shaped, Mermaid);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`B_typo`"), "{found:#?}");

        // Subgraphs, edge IDs, chained links, `&`, and declarations after use.
        let clean = "\
flowchart TD
  subgraph api [API]
    A[Gateway]
  end
  A e1@--> B
  B & api --> C[Store]
  B[Worker]
  style e1 stroke:#333
  style api fill:#eee
  class A,B,C highlight
";
        assert!(
            undeclared(clean, Mermaid).is_empty(),
            "{:?}",
            undeclared(clean, Mermaid)
        );

        // `class`, `style`, and `click` also catch undeclared targets.
        let refs = "flowchart TD\n  Auth[Auth]\n  class Auht_x hot\n  style Ghost fill:#fff\n  click Phantom href \"https://example.com\"\n";
        let names: Vec<(usize, String)> = undeclared(refs, Mermaid)
            .into_iter()
            .map(|f| (f.line, f.message))
            .collect();
        assert_eq!(names.len(), 3, "{names:?}");
        assert_eq!(names[0].0, 2);
        assert_eq!(names[1].0, 3);
        assert_eq!(names[2].0, 4);
    }

    #[test]
    fn mermaid_flowchart_multiline_label_and_typo_autofix() {
        let multi = "flowchart TD\n  A[\"Line 1\n    Line 2\"] --> B_typo\n";
        let found = undeclared(multi, Mermaid);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].line, 2, "{found:#?}");

        let typo = "flowchart TD\n  Auth[Auth]\n  Billing[Billing]\n  Auth --> Billng\n";
        let found = undeclared(typo, Mermaid);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(
            found[0].message.contains("Did you mean `Billing`?"),
            "{found:#?}"
        );
        let (fixed, made) = fix_all(typo, &found);
        assert_eq!(made, 1);
        assert!(fixed.contains("Auth --> Billing"), "{fixed}");
        assert!(undeclared(&fixed, Mermaid).is_empty());

        // Ambiguous closest match offers no guess and no autofix.
        let tie = "flowchart TD\n  NodeA[A]\n  NodeB[B]\n  NodeA --> NodeC\n";
        let found = undeclared(tie, Mermaid);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(!found[0].message.contains("Did you mean"), "{found:#?}");
        assert!(found[0].fix.is_none());
    }

    #[test]
    fn plantuml_structure_component_class_namespaces_and_fallback() {
        let comp = "@startuml\ncomponent A\ncomponent B\nA --> B_typo\n@enduml\n";
        assert!(lint(comp, PlantUml).is_empty());
        let found = undeclared(comp, PlantUml);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].code, "undeclared-node");
        assert_eq!(found[0].line, 3);
        assert!(found[0].message.contains("`B_typo`"), "{found:#?}");

        // Bracketed standalone declarations vs bracketed edge typo.
        let brackets = "@startuml\n[Auth]\n[Billing]\n[Auth] --> [B_typo]\n@enduml\n";
        let found = undeclared(brackets, PlantUml);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`B_typo`"), "{found:#?}");

        // Namespaces, member endpoints, floating note alias, inheritance typo.
        let classes = "\
@startuml
package net {
  class Socket {
    int port
  }
}
class Client {
  int fd
}
note \"ok\" as N1
Client::fd --> net.Socket::port
N1 .. Client
class Dog extends Animl
@enduml
";
        let found = undeclared(classes, PlantUml);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`Animl`"), "{found:#?}");

        // Fallback when native engine declines (`skin rose`).
        let declined = "@startuml\nskin rose\ncomponent A\nA --> B_typo\n@enduml\n";
        assert!(omaspec_uml::parse(declined).is_err());
        let found = undeclared(declined, PlantUml);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`B_typo`"), "{found:#?}");

        // Built-in C4-PlantUML include.
        let c4 = "@startuml\n!include <C4/C4_Container>\nPerson(user, \"User\")\nSystem(api, \"API\")\nRel(user, api_typo, \"Calls\")\n@enduml\n";
        let found = undeclared(c4, PlantUml);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].line, 4);
        assert!(found[0].message.contains("`api_typo`"), "{found:#?}");
    }

    #[test]
    fn sequence_state_class_er_and_flow_honour_require_declared() {
        // Sequence: unrelated name `B_typo` is only flagged with require_declared.
        let seq = "@startuml\nparticipant Alice\nAlice -> B_typo : hi\n@enduml\n";
        assert!(lint(seq, PlantUml).is_empty());
        let found = undeclared(seq, PlantUml);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].code, "undeclared-participant");
        assert!(found[0].message.contains("B_typo"), "{found:#?}");

        // Sequence with zero declared participants flags both ends under require_declared.
        let seq_none = "sequenceDiagram\n  Alice->>Bob: hi\n";
        assert!(lint(seq_none, Mermaid).is_empty());
        let found = undeclared(seq_none, Mermaid);
        assert_eq!(found.len(), 2, "{found:#?}");

        // State: `[*]` is allowed; undeclared `B_typo` is reported; typo is not duplicated as `lone-state`.
        let state = "@startuml\nstate Running\nstate Stopped\n[*] --> Running\nRunning --> Stopped\nRuning --> Stopped\nRunning --> B_typo\n@enduml\n";
        let all = lint_with(state, PlantUml, strict_opts());
        let codes: Vec<(usize, &str)> = all.iter().map(|f| (f.line, f.code)).collect();
        assert_eq!(
            codes,
            [(5, "undeclared-node"), (6, "undeclared-node")],
            "{all:#?}"
        );
        assert!(all[0].message.contains("Did you mean `Running`?"));
        assert!(all[0].fix.is_some());

        // Mermaid standalone state declaration is accepted; undeclared transition target is flagged.
        let mstate = "stateDiagram-v2\n  Idle\n  [*] --> Idle\n  Idle --> Ghost\n";
        let found = undeclared(mstate, Mermaid);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`Ghost`"), "{found:#?}");

        // Mermaid classDiagram with namespaces.
        let mclass = "classDiagram\n  namespace core {\n    class Auth\n  }\n  class Client\n  Client --> core.Auth\n  Client --> Missing\n";
        let found = undeclared(mclass, Mermaid);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`Missing`"), "{found:#?}");

        // Mermaid erDiagram.
        let mer =
            "erDiagram\n  CUSTOMER {\n    string id\n  }\n  CUSTOMER ||--o{ ORDER_TYPO : places\n";
        let found = undeclared(mer, Mermaid);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`ORDER_TYPO`"), "{found:#?}");

        // PlantUML `@startflow` signal flow.
        let flow = "@startflow\nblock Sensor {\n  out x\n}\nblock Filter {\n  in a\n}\nSensor.x -> Fltr.a\n@endflow\n";
        let found = undeclared(flow, PlantUml);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`Fltr`"), "{found:#?}");
    }

    #[test]
    fn review_edge_cases_utf8_autofix_labels_scopes_and_fallbacks() {
        // 1. UTF-8 non-breaking space before `e1@-->` must not panic.
        let nbsp = "flowchart TD\n  A[Start]\n  B[End]\n  A\u{00a0}e1@--> B\n";
        assert!(undeclared(nbsp, Mermaid).is_empty());

        // 2. Spaced declared names suggest without emitting an unsafe unquoted autofix,
        //    whereas quoted typos keep a safe autofix.
        let spaced_comp = "@startuml\ncomponent \"API Gateway\"\ncomponent Client\nClient --> API_Gatewy\n@enduml\n";
        let found = undeclared(spaced_comp, PlantUml);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(
            found[0].fix.is_none(),
            "must not splice unquoted spaces: {found:#?}"
        );

        let quoted_typo = "@startuml\ncomponent \"API Gateway\"\ncomponent Client\nClient --> \"API Gatewy\"\n@enduml\n";
        let found = undeclared(quoted_typo, PlantUml);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(
            found[0].fix.is_some(),
            "quoted typo should autofix: {found:#?}"
        );
        let (fixed, made) = fix_all(quoted_typo, &found);
        assert_eq!(made, 1);
        assert!(fixed.contains("Client --> \"API Gateway\""), "{fixed}");

        // 3. Display labels (`m.shown`) do NOT suppress undeclared-node findings.
        let shown_state = "@startuml\nstate \"Running\" as Run\n[*] --> Running\n@enduml\n";
        let found = undeclared(shown_state, PlantUml);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`Running`"), "{found:#?}");

        let shown_class = "classDiagram\n  class A[\"Billing\"]\n  A --> Billing\n";
        let found = undeclared(shown_class, Mermaid);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`Billing`"), "{found:#?}");

        let shown_er = "erDiagram\n  CUSTOMER[\"Client\"] {\n    string id\n  }\n  CUSTOMER ||--o{ Client : has\n";
        let found = undeclared(shown_er, Mermaid);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`Client`"), "{found:#?}");

        // 4. Mermaid classDiagram style/cssClass/note for unknown class & declined constructs & header casing.
        let mclass_refs = "ClassDiagram\n  class Order\n  style Ghost fill:#fff\n  cssClass Phantom hot\n  note for Missing \"hi\"\n";
        let found = undeclared(mclass_refs, Mermaid);
        assert_eq!(found.len(), 3, "{found:#?}");

        let mclass_declined = "classDiagram\n  direction RL\n  class Order\n  Order --> Ghost\n";
        let found = undeclared(mclass_declined, Mermaid);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`Ghost`"), "{found:#?}");

        let mer_declined = "erDiagram\n  classDef hot fill:#f00\n  CUSTOMER {\n    string id\n  }\n  CUSTOMER ||--o{ GHOST : places\n";
        let found = undeclared(mer_declined, Mermaid);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`GHOST`"), "{found:#?}");

        // 5. PlantUML fallback (`written::plantuml_structure`) with arrow-before-decl,
        //    `"as"` inside quoted name, package nesting, and `extends`.
        let fallback = "@startuml\nskin rose\npackage net {\n  class Socket\n}\ncomponent \"Deploy as Service\" as svc\nNode --> Ghost\nsvc --> net.Socket\nclass Sub extends MissingBase\n@enduml\n";
        assert!(omaspec_uml::parse(fallback).is_err());
        let found = undeclared(fallback, PlantUml);
        let msgs: Vec<&str> = found.iter().map(|f| f.message.as_str()).collect();
        assert!(msgs.iter().any(|m| m.contains("`Node`")), "{msgs:#?}");
        assert!(msgs.iter().any(|m| m.contains("`Ghost`")), "{msgs:#?}");
        assert!(
            msgs.iter().any(|m| m.contains("`MissingBase`")),
            "{msgs:#?}"
        );
        assert!(!msgs.iter().any(|m| m.contains("`svc`")), "{msgs:#?}");
        assert!(!msgs.iter().any(|m| m.contains("net.Socket")), "{msgs:#?}");

        // 6. Root-anchored `.Base`, suffix path `b.C` rejected, qualified typo suggests `net.Socket`.
        let root_ref = "@startuml\nclass Base\npackage inner {\n  class Child\n  Child --|> .Base\n}\n@enduml\n";
        assert!(
            undeclared(root_ref, PlantUml).is_empty(),
            "{:?}",
            undeclared(root_ref, PlantUml)
        );

        let suffix =
            "@startuml\nnamespace a.b {\n  class C\n}\nclass Client\nClient --> b.C\n@enduml\n";
        let found = undeclared(suffix, PlantUml);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`b.C`"), "{found:#?}");

        let qual_typo = "@startuml\npackage net {\n  class Socket\n}\nclass Client\nClient --> net.Sockt\n@enduml\n";
        let found = undeclared(qual_typo, PlantUml);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`net.Socket`"), "{found:#?}");

        // 7. Sequence tie emits no wrong autofix; ZenUML annotations produce no false positives.
        let seq_tie = "@startuml\nparticipant ServiceA\nparticipant ServiceB\nServiceA -> ServiceC : ping\n@enduml\n";
        let found = undeclared(seq_tie, PlantUml);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(
            found[0].fix.is_none(),
            "tied sequence suggestion must not autofix: {found:#?}"
        );

        let zenuml = "zenuml\n  @Actor Client\n  @Database Orders\n  Client->Orders: create()\n";
        assert!(
            undeclared(zenuml, Mermaid).is_empty(),
            "{:?}",
            undeclared(zenuml, Mermaid)
        );

        // 8. `!pragma` on state/sequence/flow and `!includeurl` for C4 are not silently skipped.
        let pragma_state =
            "@startuml\n!pragma layout smetana\nstate A\n[*] --> A\nA --> Ghost\n@enduml\n";
        assert_eq!(undeclared(pragma_state, PlantUml).len(), 1);
        let pragma_seq =
            "@startuml\n!pragma teoz true\nparticipant Alice\nAlice -> Ghost : hi\n@enduml\n";
        assert_eq!(undeclared(pragma_seq, PlantUml).len(), 1);
        let c4_url = "@startuml\n!includeurl https://raw.githubusercontent.com/plantuml-stdlib/C4-PlantUML/master/C4_Container.puml\nPerson(u, \"User\")\nRel(u, ghost, \"calls\")\n@enduml\n";
        assert_eq!(undeclared(c4_url, PlantUml).len(), 1);

        // 9. Flowchart keywords-before-links, `style A, Ghost`, `class A, B hot, bold`,
        //    and standalone `style:::hot` declaring a node named `style`.
        let kw_flow = "flowchart TD\n  subgraph Foo -- Bar\n    A[One]\n    B[Two]\n  end\n  classDef my--style fill:#eee\n  style A, Ghost fill:#fff\n  class A, B hot, bold\n  style:::hot\n  style --> A\n";
        let found = undeclared(kw_flow, Mermaid);
        let msgs: Vec<&str> = found.iter().map(|f| f.message.as_str()).collect();
        assert_eq!(msgs.len(), 1, "{msgs:#?}");
        assert!(msgs[0].contains("`Ghost`"), "{msgs:#?}");

        // SysML `package Vehicle-System` is not treated as a flowchart.
        let sysml = "package Vehicle-System {\n  part engine;\n}\n";
        assert!(undeclared(sysml, Mermaid).is_empty());

        // 10. PlantUML use case `(Buy, Pay)` pair is not flagged.
        let pair_uc = "@startuml\n(Buy, Pay)\nactor User\nUser --> (Buy, Pay)\n@enduml\n";
        assert!(
            undeclared(pair_uc, PlantUml).is_empty(),
            "{:?}",
            undeclared(pair_uc, PlantUml)
        );

        // 11. PlantUML state `Actve[H]` and dotted `state A.B`.
        let hist = "@startuml\nstate Active {\n  state Working\n  [*] --> Working\n}\nstate Idle\n[*] --> Idle\nIdle --> Actve[H]\n@enduml\n";
        let found = undeclared(hist, PlantUml);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`Actve`"), "{found:#?}");

        let dotted_state = "@startuml\nstate A.B\n[*] --> A.B\n@enduml\n";
        assert!(
            undeclared(dotted_state, PlantUml).is_empty(),
            "{:?}",
            undeclared(dotted_state, PlantUml)
        );

        // 12. `@startflow` undeclared port is flagged, while missing block only flags the block once.
        let flow_port = "@startflow\nblock Sensor {\n  out voltage\n}\nblock Filter {\n  in a\n}\nSensor.voltge -> Filter.a\n@endflow\n";
        let found = undeclared(flow_port, PlantUml);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`voltge`"), "{found:#?}");
        assert!(found[0].message.contains("`voltage`"), "{found:#?}");

        // 13. `newpage` isolates pages so a declaration on page 1 does not hide an undeclared node on page 2.
        let multipage = "@startuml\nclass Foo\nnewpage\nclass Bar\nBar --> Foo\n@enduml\n";
        let found = undeclared(multipage, PlantUml);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`Foo`"), "{found:#?}");

        // 14. Mermaid `requirementDiagram` catches undeclared style target.
        let req = "requirementDiagram\n  requirement r1 {\n    id: 1\n    text: ok\n  }\n  style nobody fill:#f00\n";
        let found = undeclared(req, Mermaid);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`nobody`"), "{found:#?}");
    }
}
