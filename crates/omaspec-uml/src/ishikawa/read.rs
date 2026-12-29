//! Reads Mermaid's `ishikawa` / `ishikawa-beta` syntax into a [`Diagram`].
//!
//! Front matter (`--- ... ---`), `%%{init: ...}%%` directives (single- or
//! multi-line) and `%%` comments are skipped while keeping zero-based line
//! numbers and byte offsets intact. The first line after the header is the
//! root effect; every subsequent line attaches to the nearest preceding line
//! with strictly smaller leading whitespace count.

use super::{Diagram, Look, Node};
use crate::common::Text;

/// Maximum indentation nesting depth accepted, preventing stack overflow on
/// pathological input.
const MAX_DEPTH: usize = 64;

/// A syntax error in an Ishikawa diagram: zero-based line and message.
type Wrong = (usize, String);

/// Parses `source` as an Ishikawa diagram, returning the first syntax error
/// if invalid.
pub fn from_mermaid(source: &str) -> Result<Diagram, Wrong> {
    let lines: Vec<&str> = source
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let scanned = scan(&lines);
    let Some((header, rest)) = scanned.lines.split_first() else {
        return Err((0, "an ishikawa diagram starts with `ishikawa`".into()));
    };
    if !is_header(&header.text) {
        return Err((
            header.line,
            "an ishikawa diagram starts with `ishikawa`".into(),
        ));
    }
    if has_trailing_tokens(&header.text) {
        return Err((
            header.line,
            "`ishikawa` stands alone on its line; write the effect on the next line".into(),
        ));
    }
    let Some((first, tail)) = rest.split_first() else {
        return Err((
            header.line,
            "an ishikawa diagram needs an effect line below its header".into(),
        ));
    };
    let root_indent = first.indent;
    let mut tree = Tree::new(Node {
        text: first.text.clone(),
        line: first.line,
        byte: first.byte,
        children: Vec::new(),
    });
    // Stack holds `(indent, child_indices_path)` from root; root is at index 0.
    let mut stack: Vec<(usize, Vec<usize>)> = vec![(root_indent, Vec::new())];
    for item in tail {
        if item.indent <= root_indent {
            return Err((
                item.line,
                "an ishikawa diagram has one effect; indent causes beneath it".into(),
            ));
        }
        while stack.len() > 1 && stack.last().is_some_and(|(ind, _)| item.indent <= *ind) {
            stack.pop();
        }
        if stack.len() >= MAX_DEPTH {
            return Err((
                item.line,
                format!("causes nest deeper than {MAX_DEPTH} levels here"),
            ));
        }
        let parent_path = stack.last().map(|(_, p)| p.clone()).unwrap_or_default();
        let node = Node {
            text: item.text.clone(),
            line: item.line,
            byte: item.byte,
            children: Vec::new(),
        };
        let child_index = tree.push_at(&parent_path, node);
        let mut child_path = parent_path;
        child_path.push(child_index);
        stack.push((item.indent, child_path));
    }
    Ok(Diagram {
        title: scanned.title,
        root: tree.root,
        look: Look::default(),
    })
}

/// First error Mermaid refuses in an Ishikawa diagram, or `None` when `source`
/// is not an Ishikawa diagram or is valid. Used by both render and lint so
/// they agree on every error line.
pub fn mermaid_wrong(source: &str) -> Option<Wrong> {
    let lines: Vec<&str> = source
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let scanned = scan(&lines);
    let header = scanned.lines.first()?;
    if !starts_with_ishikawa(&header.text) {
        return None;
    }
    from_mermaid(source).err()
}

struct ScannedLine {
    line: usize,
    indent: usize,
    byte: usize,
    text: String,
}

struct Scanned {
    title: Option<Text>,
    lines: Vec<ScannedLine>,
}

/// Scans `lines`, skipping YAML front matter at the top (extracting its
/// `title:` if present), `%%{...}%%` directives (including multi-line ones)
/// and `%%` comments, while keeping exact line numbers and byte offsets.
fn scan(lines: &[&str]) -> Scanned {
    let mut title = None;
    let mut out = Vec::new();
    let mut i = 0;

    // Leading blank lines and comments before front matter.
    while i < lines.len() {
        let stripped = lines[i].trim_start_matches('\u{feff}');
        let trimmed = stripped.trim();
        if trimmed == "---" {
            i += 1;
            while i < lines.len() {
                let raw = lines[i];
                let t = raw.trim();
                if t == "---" {
                    i += 1;
                    break;
                }
                if title.is_none()
                    && !raw.starts_with([' ', '\t'])
                    && let Some(rest) = t.strip_prefix("title:")
                {
                    let without_comment = strip_yaml_comment(rest);
                    let trimmed_val = without_comment.trim();
                    let unquoted = unquote(trimmed_val);
                    if !unquoted.is_empty() {
                        let after_colon = raw.find(':').map(|c| c + 1).unwrap_or(0);
                        let ws = raw[after_colon..]
                            .chars()
                            .take_while(|c| c.is_whitespace())
                            .map(char::len_utf8)
                            .sum::<usize>();
                        let quote_off = usize::from(
                            trimmed_val.len() >= 2 && unquoted.len() < trimmed_val.len(),
                        );
                        title = Some(Text {
                            value: unquoted,
                            line: i,
                            col: Some(after_colon + ws + quote_off),
                        });
                    }
                }
                i += 1;
            }
            continue;
        }
        if trimmed.starts_with("%%{") {
            while i < lines.len() && !lines[i].contains("}%%") {
                i += 1;
            }
            i += 1;
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with("%%") {
            i += 1;
            continue;
        }
        break;
    }

    while i < lines.len() {
        let raw = lines[i];
        let no_bom = if i == 0 {
            raw.trim_start_matches('\u{feff}')
        } else {
            raw
        };
        let bom_len = raw.len() - no_bom.len();
        let trimmed = no_bom.trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        if trimmed.starts_with("%%{") {
            while i < lines.len() && !lines[i].contains("}%%") {
                i += 1;
            }
            i += 1;
            continue;
        }
        if trimmed.starts_with("%%") {
            i += 1;
            continue;
        }
        let indent = indent_columns(no_bom);
        let lead_bytes: usize = no_bom
            .chars()
            .take_while(|c| c.is_whitespace())
            .map(char::len_utf8)
            .sum();
        out.push(ScannedLine {
            line: i,
            indent,
            byte: bom_len + lead_bytes,
            text: trimmed.to_owned(),
        });
        i += 1;
    }

    Scanned { title, lines: out }
}

/// Whether `header` names the `ishikawa` kind as `mermaid_head::kind_of` reads
/// it (`ishikawa` followed by end or non-ASCII-alphanumeric), so malformed
/// headers like `ishikawa-v2` are claimed and refused rather than leaked to mmdr.
fn starts_with_ishikawa(header: &str) -> bool {
    let head = strip_trailing_comment(header).to_ascii_lowercase();
    head.strip_prefix("ishikawa").is_some_and(|rest| {
        rest.chars()
            .next()
            .is_none_or(|c| !c.is_ascii_alphanumeric())
    })
}

/// Whether `header` starts with a valid `ishikawa` or `ishikawa-beta` keyword
/// (allowing at most one optional trailing `:` or `;`).
fn is_header(header: &str) -> bool {
    let head = strip_trailing_comment(header);
    let raw_word = head.split_whitespace().next().unwrap_or("");
    let word = raw_word
        .strip_suffix(':')
        .or_else(|| raw_word.strip_suffix(';'))
        .unwrap_or(raw_word);
    word.eq_ignore_ascii_case("ishikawa") || word.eq_ignore_ascii_case("ishikawa-beta")
}

/// Logical indentation width with 4-column tab stops so mixing spaces and tabs
/// preserves expected nesting depth.
fn indent_columns(line: &str) -> usize {
    let mut col = 0usize;
    for c in line.chars().take_while(|c| c.is_whitespace()) {
        if c == '\t' {
            col = (col / 4 + 1) * 4;
        } else {
            col += 1;
        }
    }
    col
}

/// Strips a YAML inline comment (` #...`) outside quotes.
fn strip_yaml_comment(text: &str) -> &str {
    let mut quote: Option<char> = None;
    let bytes = text.as_bytes();
    for (i, c) in text.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' && i > 0 && bytes[i - 1].is_ascii_whitespace() => return &text[..i],
            None => {}
        }
    }
    text
}

/// Whether `header` has unexpected tokens after `ishikawa` / `ishikawa-beta`.
fn has_trailing_tokens(header: &str) -> bool {
    let head = strip_trailing_comment(header);
    let mut parts = head.split_whitespace();
    let _first = parts.next();
    parts.next().is_some()
}

fn strip_trailing_comment(line: &str) -> &str {
    match line.find("%%") {
        Some(at) => line[..at].trim(),
        None => line.trim(),
    }
}

fn unquote(value: &str) -> String {
    if value.len() >= 2
        && ((value.starts_with('"') && value.ends_with('"'))
            || (value.starts_with('\'') && value.ends_with('\'')))
    {
        value[1..value.len() - 1].to_owned()
    } else {
        value.to_owned()
    }
}

struct Tree {
    root: Node,
}

impl Tree {
    fn new(root: Node) -> Self {
        Self { root }
    }

    fn push_at(&mut self, path: &[usize], node: Node) -> usize {
        let mut target = &mut self.root;
        for &idx in path {
            target = &mut target.children[idx];
        }
        target.children.push(node);
        target.children.len() - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hierarchy_comments_front_matter_and_tabs() {
        let src = "\
---
title: Latency Root Causes
---
%%{init: {
  \"theme\": \"default\"
}}%%
ishikawa-beta
  Slow API Response
    %% primary category
    Infrastructure
      Underpowered instances
        CPU throttling under load
      No CDN
    Code
      N+1 queries
";
        let d = from_mermaid(src).unwrap();
        assert_eq!(
            d.title.as_ref().map(|t| t.value.as_str()),
            Some("Latency Root Causes")
        );
        assert_eq!(d.root.text, "Slow API Response");
        assert_eq!(d.root.line, 7);
        assert_eq!(d.root.byte, 2);
        assert_eq!(d.root.children.len(), 2);
        assert_eq!(d.root.children[0].text, "Infrastructure");
        assert_eq!(d.root.children[0].children.len(), 2);
        assert_eq!(
            d.root.children[0].children[0].children[0].text,
            "CPU throttling under load"
        );
        assert_eq!(d.root.children[1].text, "Code");
        assert_eq!(d.root.children[1].children[0].text, "N+1 queries");
    }

    #[test]
    fn accepts_plain_ishikawa_and_tab_indentation() {
        let src = "ishikawa\nDefect\n\tMachine\n\t\tWorn bearing\n\tMethod\n";
        let d = from_mermaid(src).unwrap();
        assert_eq!(d.root.text, "Defect");
        assert_eq!(d.root.children.len(), 2);
        assert_eq!(d.root.children[0].children[0].text, "Worn bearing");
        assert!(d.root.children[1].children.is_empty());
    }

    #[test]
    fn reports_errors_on_exact_lines() {
        assert_eq!(
            from_mermaid("ishikawa\n").unwrap_err().0,
            0,
            "missing effect"
        );
        assert_eq!(
            from_mermaid("ishikawa extra\nEffect\n").unwrap_err().0,
            0,
            "trailing token on header"
        );
        let two_roots = "ishikawa-beta\nFirst Effect\n  Category\nSecond Effect\n";
        let (line, msg) = from_mermaid(two_roots).unwrap_err();
        assert_eq!(line, 3, "{msg}");
        assert!(msg.contains("one effect"), "{msg}");
        // Non-ishikawa text is ignored by mermaid_wrong.
        assert_eq!(mermaid_wrong("flowchart LR\n  A --> B\n"), None);
        // Malformed ishikawa-like headers are claimed and refused (never leaked to mmdr).
        assert!(mermaid_wrong("ishikawa-v2\nEffect\n  Cause\n").is_some());
        assert!(mermaid_wrong("ishikawa-beta:Effect\n").is_some());
        // Mixed 2-space root + tab child nests properly via 4-column tab stops.
        let mixed = from_mermaid("ishikawa\n  Effect\n\tCategory\n").unwrap();
        assert_eq!(mixed.root.children.len(), 1);
        // Front-matter title `col` skips past `title:` and opening quote, stripping inline comment.
        let titled = from_mermaid("---\ntitle: \"it\" # draft\n---\nishikawa\nEffect\n").unwrap();
        let t = titled.title.unwrap();
        assert_eq!(t.value, "it");
        assert_eq!(t.col, Some(8));
    }
}
