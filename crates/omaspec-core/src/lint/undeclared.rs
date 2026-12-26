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

use super::fix::renamed;
use super::{Finding, Near, Severity};
use crate::lint::Fix;
use crate::mermaid_flow::{carried, links, statements};
use crate::mermaid_head::{Head, head_line, head_of, kind_of};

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
    let mut keys: Vec<&str> = Vec::new();
    let mut seen_keys: HashSet<&str> = HashSet::new();
    for m in mentions.iter().filter(|m| m.declares) {
        if m.name.is_empty() || m.name == "[*]" {
            continue;
        }
        declared.insert(m.name.clone());
        if seen_keys.insert(m.name.as_str()) {
            keys.push(m.name.as_str());
        }
        if !m.shown.is_empty() {
            declared.insert(m.shown.clone());
        }
        if !m.place.is_empty() {
            for start in 0..m.place.len() {
                for sep in [".", "::"] {
                    let mut qualified = String::new();
                    for (seg, _) in &m.place[start..] {
                        qualified.push_str(seg);
                        qualified.push_str(sep);
                    }
                    qualified.push_str(&m.name);
                    declared.insert(qualified);
                }
            }
        }
    }
    let near = Near::new(&keys);
    let mut warned: HashSet<String> = HashSet::new();
    for m in mentions.iter().filter(|m| !m.declares) {
        let name = m.name.as_str();
        if name.is_empty() || name == "[*]" || is_declared(name, &m.place, &declared) {
            continue;
        }
        if !warned.insert(name.to_owned()) {
            continue;
        }
        push_finding(name, m.line, &near, lines, findings);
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

fn is_declared(name: &str, place: &[(String, usize)], declared: &HashSet<String>) -> bool {
    if declared.contains(name) {
        return true;
    }
    if !place.is_empty() {
        for start in 0..place.len() {
            for sep in [".", "::"] {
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
    let suggestion = near.unique_of(name);
    let (message, fix) = match suggestion {
        Some(meant) => (
            format!("`{name}` is not declared. Did you mean `{meant}`?"),
            lines
                .get(line)
                .and_then(|raw| renamed(raw, name, meant))
                .map(|with| Fix::replace(format!("Write {meant} for {name}"), line, with)),
        ),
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
        None if head_of(lines[head]) == Head::Flowchart => false,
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

    let link_spans = links(stmt);
    if !link_spans.is_empty() {
        collect_edge_statement(stmt, base_line, &link_spans, out);
        return;
    }

    let first_word = trimmed
        .split(|c: char| c.is_whitespace() || c == ':')
        .next()
        .unwrap_or("");
    match first_word {
        "subgraph" => {
            if let Some(rest) = trimmed.strip_prefix("subgraph")
                && rest.starts_with(char::is_whitespace)
                && let Some(id) = subgraph_id(rest)
            {
                out.push(Mention::declared(id, "", stmt_line));
            }
        }
        "end" | "direction" | "classDef" | "linkStyle" | "accTitle" | "accDescr" | "title" => {}
        "class" => {
            if let Some(rest) = trimmed.strip_prefix("class")
                && rest.starts_with(char::is_whitespace)
            {
                collect_class_refs(rest, stmt_line, out);
            }
        }
        "style" => {
            if let Some(rest) = trimmed.strip_prefix("style")
                && rest.starts_with(char::is_whitespace)
                && let Some(ids) = rest.split_whitespace().next()
            {
                for id in ids.split(',').map(str::trim) {
                    if !id.is_empty() && id != "default" {
                        out.push(Mention::used(id, stmt_line));
                    }
                }
            }
        }
        "click" => {
            if let Some(rest) = trimmed.strip_prefix("click")
                && rest.starts_with(char::is_whitespace)
                && let Some(id) = rest.split_whitespace().next()
                && !id.is_empty()
            {
                out.push(Mention::used(id, stmt_line));
            }
        }
        _ => {
            for (seg_start, seg_end) in split_amps(stmt) {
                let piece = &stmt[seg_start..seg_end];
                if let Some(node) = parse_flow_node(piece) {
                    let line = base_line + line_breaks(&stmt[..seg_start + node.offset]);
                    out.push(Mention::declared(node.id, "", line));
                }
            }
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
        .rfind(|c: char| c.is_whitespace() || matches!(c, ']' | ')' | '}' | '"'))
        .map_or(0, |at| at + 1);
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
    // `class nodeId1,nodeId2 className` — last whitespace-delimited token is className.
    let Some(split_at) = rest.rfind(char::is_whitespace) else {
        return;
    };
    let ids = rest[..split_at].trim();
    for id in ids.split(',') {
        let id = id.trim();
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
}
