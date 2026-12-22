//! The structure of a diagram: participants and groups
//! of a sequence, lanes and branches of an activity, states, classes and
//! packages, timing signals, mind map branches; and the same for Mermaid.

use std::collections::HashSet;

use omaspec_uml::activity::{action_end, action_start};
use omaspec_uml::element_lines;
use regex::Regex;
use serde::Serialize;

use crate::kind::{Kind, classify};
use crate::lang::Language;
use crate::text::{brace_balance, re};

/// At most this many entries in the editor's outline, and folds; a huge
/// diagram stays usable there.
pub const MAX_ENTRIES: usize = 500;
/// At most this many entries in [`outline`], for the command line and the
/// MCP server, which say so when a diagram has more.
pub const MAX_LISTED: usize = 100_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    /// Zero-based line.
    pub line: usize,
    /// Nesting level, 0 at the top.
    pub depth: usize,
    /// What the entry is: `participant`, `alt`, `lane`, `state`, `class`, …;
    /// empty for mind map branches.
    pub tag: String,
    pub label: String,
}

/// The outline of `code`, at most [`MAX_LISTED`] entries.
pub fn outline(code: &str, lang: Language) -> Vec<Entry> {
    outline_at_most(code, lang, MAX_LISTED).0
}

/// The outline, and the blocks the editor can fold: header line and last
/// line of each block (`alt`, `if`, `subgraph`, `state X {`, …) and of
/// each of its branches (`else`, `case`, …), each `section`, and each
/// mind map branch with children. A block and each branch end on the
/// block's closing line (`end`, `endif`, `}`), which a collapsed fold
/// shows after its header, like `alt ok ⋯ end`. A block that never closes
/// runs to the last line before a trailing `@end…`.
/// At most [`MAX_ENTRIES`] entries, for the editor.
pub fn outline_with_folds(code: &str, lang: Language) -> (Vec<Entry>, Vec<(usize, usize)>) {
    outline_at_most(code, lang, MAX_ENTRIES)
}

fn outline_at_most(code: &str, lang: Language, max: usize) -> (Vec<Entry>, Vec<(usize, usize)>) {
    let lines: Vec<&str> = code.split('\n').collect();
    let b = Builder::new(max);
    match lang {
        Language::Mermaid => mermaid(&lines, b),
        Language::PlantUml => plantuml(code, &lines, classify(code, lang).kind, b),
    }
}

struct Builder {
    out: Vec<Entry>,
    /// At most this many entries.
    max: usize,
    /// The header and branch lines of each open block, innermost last.
    blocks: Vec<Vec<usize>>,
    /// The first line of the open section.
    section: Option<usize>,
    folds: Vec<(usize, usize)>,
    seen: HashSet<String>,
    /// Inside an activity's action over several lines: its words are no
    /// lines of their own.
    in_action: bool,
}

impl Builder {
    fn new(max: usize) -> Self {
        Self {
            out: Vec::new(),
            max,
            blocks: Vec::new(),
            section: None,
            folds: Vec::new(),
            seen: HashSet::new(),
            in_action: false,
        }
    }

    /// The nesting level inside the open blocks.
    fn depth(&self) -> isize {
        self.blocks.len() as isize
    }

    /// Adds an entry at the current depth.
    fn add(&mut self, line: usize, tag: &str, label: String) {
        self.add_at(line, tag, label, self.depth());
    }

    fn add_at(&mut self, line: usize, tag: &str, label: String, depth: isize) {
        if self.out.len() < self.max {
            self.out.push(Entry {
                line,
                depth: depth.max(0) as usize,
                tag: tag.to_owned(),
                label,
            });
        }
    }

    /// Opens a block whose header is on `row`.
    fn open(&mut self, row: usize) {
        self.blocks.push(vec![row]);
    }

    /// Closes the innermost block at its closing line `row`. The block and
    /// each branch fold up to it, if that hides a line.
    fn close(&mut self, row: usize) {
        for start in self.blocks.pop().unwrap_or_default() {
            if row > start + 1 {
                self.fold(start, row);
            }
        }
    }

    /// Adds a branch of the innermost block (`else`, `case`, …) on `row`.
    fn branch(&mut self, row: usize, tag: &str, label: String) {
        self.add_at(row, tag, label, self.depth() - 1);
        if let Some(starts) = self.blocks.last_mut() {
            starts.push(row);
        }
    }

    /// Adds a section on `row`. The section before it ends above it.
    fn section(&mut self, row: usize, label: String) {
        self.add_at(row, "section", label, 0);
        if let Some(start) = self.section.replace(row) {
            self.fold(start, row.saturating_sub(1));
        }
    }

    fn fold(&mut self, header: usize, last: usize) {
        if last > header && self.folds.len() < MAX_ENTRIES {
            self.folds.push((header, last));
        }
    }

    /// The entries and the folds. Blocks and the section still open run
    /// to the last line before a trailing `@end…`. With `nested`, each
    /// entry folds the deeper entries after it, as in a mind map.
    fn finish(mut self, lines: &[&str], nested: bool) -> (Vec<Entry>, Vec<(usize, usize)>) {
        let end = lines
            .iter()
            .rposition(|line| {
                let t = line.trim();
                !t.is_empty()
                    && !t.to_ascii_lowercase().starts_with("@end")
                    && !t.starts_with("```")
            })
            .unwrap_or(0);
        for start in self.blocks.drain(..).flatten().collect::<Vec<_>>() {
            self.fold(start, end);
        }
        if let Some(start) = self.section.take() {
            self.fold(start, end);
        }
        if nested {
            for (i, entry) in self.out.iter().enumerate() {
                let last = self.out[i + 1..]
                    .iter()
                    .find(|next| next.depth <= entry.depth)
                    .map_or(end, |next| next.line.saturating_sub(1));
                if last > entry.line && self.folds.len() < MAX_ENTRIES {
                    self.folds.push((entry.line, last));
                }
            }
        }
        self.folds.sort_unstable();
        (self.out, self.folds)
    }

    /// Remembers `key`; false if it was seen before.
    fn first(&mut self, key: String) -> bool {
        self.seen.insert(key)
    }
}

/// Display text: no `{`, no `\n`, no stereotypes, no quotes, at most 60 chars.
fn label(raw: &str) -> String {
    let t = re!(r"\s*\{\s*$").replace(raw, "");
    let t = t.replace("\\n", " ");
    let t = re!(r"<<[^>]*>>").replace_all(&t, "");
    let t = re!(r"\s+").replace_all(&t, " ");
    let t = t.trim();
    let t = t.strip_prefix('"').unwrap_or(t);
    let t = t.strip_suffix('"').unwrap_or(t).trim();
    if t.chars().count() > 60 {
        let mut short: String = t.chars().take(59).collect();
        short.push('…');
        short
    } else {
        t.to_owned()
    }
}

/// The display name of a declaration: `"Long name" as L` → `Long name`,
/// `[Comp]`, `(Use case)`, `:Actor:`, or the first word.
fn decl_name(rest: &str) -> String {
    let decl = re!(r#"(?i)^(?:"([^"]+)"|\[([^\]]+)\]|\(([^)]+)\)|:([^:]+):|([^\s"<#{]+))(?:\s+as\s+(?:"([^"]+)"|([^\s"<#{]+)))?"#)
        .captures(rest);
    match decl {
        Some(c) => {
            let name = [1, 2, 3, 4, 6, 5]
                .into_iter()
                .find_map(|i| c.get(i))
                .map_or("", |m| m.as_str());
            label(name)
        }
        None => label(rest),
    }
}

/// Strips the closing `;` (and any trailing `<<style>>`) from a PlantUML
/// multi-line mindmap/WBS node line, returning `Some(before)` when closed.
fn strip_mind_block_end(text: &str) -> Option<&str> {
    if let Some(before) = text.strip_suffix(';') {
        return Some(before);
    }
    text.rmatch_indices(';').find_map(|(semi, _)| {
        let after = text[semi + 1..].trim_start();
        (after.len() >= 5 && after.starts_with("<<") && after.ends_with(">>"))
            .then_some(&text[..semi])
    })
}

/// Whether `text` closes a PlantUML multi-line mindmap/WBS node (`;` or `; <<style>>`).
fn mind_block_end(text: &str) -> bool {
    strip_mind_block_end(text).is_some()
}

fn plantuml(
    code: &str,
    lines: &[&str],
    kind: Kind,
    mut b: Builder,
) -> (Vec<Entry>, Vec<(usize, usize)>) {
    let mut until: Option<&Regex> = None;
    let mut body = 0isize;
    // The `@start…` block each line stands in, by its index and word: a file
    // may hold several diagrams, each read as its own kind and block.
    let mut current = String::new();
    let mut block_seq = 0usize;
    let blocks: Vec<(usize, String)> = lines
        .iter()
        .map(|l| {
            if let Some(c) = re!(r"(?i)^\s*@start(\w+)").captures(l) {
                block_seq += 1;
                current = c[1].to_ascii_lowercase();
            }
            (block_seq, current.clone())
        })
        .collect();
    // The lines the engine reads, without the comments, notes, legends and
    // styles it skips; all lines of a diagram it cannot read.
    let rows: Vec<(usize, &str, usize)> = match element_lines(code) {
        Some(found) => found
            .into_iter()
            .map(|l| (l.no, l.text, l.indent))
            .collect(),
        None => lines
            .iter()
            .enumerate()
            .filter_map(|(no, raw)| {
                let text = raw.trim();
                (!text.is_empty() && !text.starts_with('\'')).then(|| {
                    let indent = raw
                        .chars()
                        .take_while(|&c| c == ' ' || c == '\t' || c == '\u{a0}')
                        .count();
                    (no, text, indent)
                })
            })
            .collect(),
    };
    let mut last_block_seq: Option<usize> = None;
    let mut mind_first_indent: Option<usize> = None;
    let mut mind_step = 0usize;
    let mut mind_multiline = false;

    for (idx, &(row, l, indent)) in rows.iter().enumerate() {
        let (cur_seq, block) = blocks.get(row).map_or((0, ""), |(s, b)| (*s, b.as_str()));
        if last_block_seq != Some(cur_seq) {
            last_block_seq = Some(cur_seq);
            mind_first_indent = None;
            mind_step = 0;
            mind_multiline = false;
        }
        let mind = matches!(block, "mindmap" | "wbs");
        let flow = block == "flow";
        let story = block == "storymap";
        let capabilities = block == "capabilities";
        if let Some(end) = until {
            if end.is_match(l) {
                until = None;
            }
            continue;
        }
        if body > 0 {
            body += brace_balance(l);
            continue;
        }
        // A procedure's lines are a template, not the diagram.
        if re!(r"(?i)^!(?:(?:unquoted|final)\s+!?)*(?:procedure|function|definelong)\b").is_match(l)
            && !l.contains("!return")
        {
            until = Some(re!(r"(?i)^!end(?:procedure|function|definelong)\b"));
            continue;
        }
        // A body's first line and its `}` stay, so the `}` does not close
        // a package.
        if re!(r"(?i)^skinparam\b.*\{\s*$").is_match(l) {
            body = brace_balance(l);
            continue;
        }
        // A title as the type reads it: `title: x` is a state in a state
        // diagram, and `title : x` a class in a class diagram, the title
        // of a component or a use case diagram.
        if let Some(c) = re!(r"(?i)^title(:)?\s*(.+)$").captures(l)
            && (c.get(1).is_some() || l.as_bytes().get(5).is_some_and(u8::is_ascii_whitespace))
        {
            let words = c[2].trim();
            let spaced = c.get(1).is_none() && words.starts_with(':');
            let shown = match kind {
                Kind::State if c.get(1).is_some() || spaced => None,
                Kind::Structure if spaced && !omaspec_uml::structure::described(code) => None,
                _ => Some(words.trim_start_matches(':').trim_start()),
            };
            if let Some(words) = shown.filter(|w| !w.is_empty()) {
                b.add_at(row, "title", label(words), 0);
                continue;
            }
        }
        if mind {
            if mind_multiline {
                if mind_block_end(l) {
                    mind_multiline = false;
                }
                continue;
            }
            if let Some(c) = re!(r"^([*#+-]+)(?:\[[^\]]*\])?[_<>]*(?::(.*)|\s+(.+))$").captures(l) {
                let markers = &c[1];
                let allows_multiline = block == "wbs" || markers.starts_with(['*', '#']);
                let is_multiline = allows_multiline
                    && c.get(2).is_some()
                    && !mind_block_end(l)
                    && rows[idx + 1..]
                        .iter()
                        .take_while(|&&(next_row, _, _)| {
                            blocks.get(next_row).map_or(0, |(s, _)| *s) == cur_seq
                        })
                        .any(|&(_, next, _)| mind_block_end(next));
                let raw_text = if is_multiline {
                    mind_multiline = true;
                    let first = c[2].trim();
                    if first.is_empty() {
                        rows.get(idx + 1)
                            .filter(|&&(next_row, _, _)| {
                                blocks.get(next_row).map_or(0, |(s, _)| *s) == cur_seq
                            })
                            .map_or("", |&(_, next, _)| {
                                strip_mind_block_end(next).unwrap_or(next).trim()
                            })
                    } else {
                        first
                    }
                } else if let Some(m) = c.get(3) {
                    m.as_str()
                } else {
                    let colon_text = c[2].trim();
                    strip_mind_block_end(colon_text).unwrap_or(colon_text)
                };
                let depth = if markers.len() == 1 && markers.starts_with(['*', '#']) {
                    let base = *mind_first_indent.get_or_insert(indent);
                    let delta = indent.saturating_sub(base);
                    if delta == 0 {
                        mind_step = 0;
                        0
                    } else {
                        if mind_step == 0 {
                            mind_step = delta;
                        }
                        (delta / mind_step) as isize
                    }
                } else {
                    let _ = mind_first_indent.get_or_insert(indent);
                    if markers.len() == 1 {
                        mind_step = 0;
                    }
                    markers.len() as isize - 1
                };
                b.add_at(row, "", label(raw_text), depth);
            }
            continue;
        }
        if flow {
            flow_line(&mut b, row, l);
            continue;
        }
        if story {
            story_line(&mut b, row, l);
            continue;
        }
        if capabilities {
            capability_line(&mut b, row, l);
            continue;
        }
        if block == "chart" {
            chart_line(&mut b, row, l);
            continue;
        }
        match kind {
            Kind::Sequence => sequence_line(&mut b, row, l),
            Kind::Activity => activity_line(&mut b, row, l),
            Kind::State => state_line(&mut b, row, l),
            Kind::Timing => {
                if let Some(c) = re!(r"(?i)^(robust|concise|clock|binary|analog)\s+(.+)$").captures(l) {
                    b.add_at(row, &c[1].to_lowercase(), decl_name(&c[2]), 0);
                } else if let Some(c) = re!(r"(?i)^@(\S+)\s*(?:as\s+(\S+))?").captures(l)
                    && !re!(r"(?i)^(?:start|end)").is_match(&c[1])
                {
                    let text = match c.get(2) {
                        Some(alias) => format!("{} ({})", &c[1], alias.as_str()),
                        None => c[1].to_owned(),
                    };
                    b.add_at(row, "@", label(&text), 0);
                }
            }
            Kind::Structure => {
                if let Some(c) = re!(r"(?i)^(abstract\s+class|abstract|class|interface|enum|annotation|struct|record|component|node|package|namespace|rectangle|frame|cloud|folder|database|usecase|actor|object|artifact|card|storage|queue|stack|file|agent|hexagon|map|json)\s+(.+)$")
                    .captures(l)
                {
                    let word = re!(r"\s+").replace_all(&c[1].to_lowercase(), " ").into_owned();
                    b.add(row, &word, decl_name(&c[2]));
                    if re!(r"\{\s*$").is_match(l) {
                        if re!(r"(?i)^(abstract\s+class|abstract|class|interface|enum|annotation|struct|record|object|map|json)$")
                            .is_match(&word)
                        {
                            body = brace_balance(l);
                        } else {
                            b.open(row);
                        }
                    }
                } else if l.starts_with('}') {
                    b.close(row);
                }
            }
            Kind::Other => {}
        }
    }
    // Entries by their depth fold what stands under them: a mind map's,
    // a WBS's and a capability map's.
    let nested = blocks
        .iter()
        .any(|(_, b)| matches!(b.as_str(), "mindmap" | "wbs" | "capabilities"));
    b.finish(lines, nested)
}

/// A signal flow lists its blocks. Ports and wires stay out of the outline.
/// A `{` on the block's own line folds the body; one on the next line does not.
fn flow_line(b: &mut Builder, row: usize, l: &str) {
    if let Some(c) = re!(r#"(?i)^block\s+([A-Za-z_][A-Za-z0-9_]*)(?:\s+"([^"]*)")?"#).captures(l) {
        let shown = c.get(2).map(|m| m.as_str()).unwrap_or(&c[1]);
        b.add(row, "block", label(shown));
        let after = c.get(2).or(c.get(1)).map(|m| m.end()).unwrap_or(0);
        if l[after..].contains('{') {
            b.open(row);
        }
    } else if l == "}" {
        b.close(row);
    }
}

/// A chart's axes by their titles, its series by their names (or their
/// values, unnamed), its annotations by their words.
fn chart_line(b: &mut Builder, row: usize, l: &str) {
    let Some(c) =
        re!(r"(?i)^(h-axis|v-axis|v2-axis|bar|line|area|scatter|annotation)(?:\s+(.*))?$")
            .captures(l)
    else {
        return;
    };
    let word = c[1].to_ascii_lowercase();
    let rest = c.get(2).map_or("", |rest| rest.as_str());
    let shown = match re!(r#""([^"]*)""#).captures(rest) {
        Some(named) => named[1].to_owned(),
        None => match re!(r"\[[^\]]*\]").find(rest) {
            Some(list) => list.as_str().to_owned(),
            None => rest.trim().to_owned(),
        },
    };
    b.add_at(row, &word, label(&shown), 0);
}

/// A capability map's areas, and the capabilities under them by their
/// stars, without the value after the last colon.
fn capability_line(b: &mut Builder, row: usize, l: &str) {
    let Some(c) = re!(r#"^(\*+)\s*(.+)$"#).captures(l) else {
        return;
    };
    let words = &c[2];
    let name = match re!(r#"^"([^"]*)""#).captures(words) {
        Some(quoted) => quoted[1].to_owned(),
        None => words
            .rsplit_once(':')
            .map_or(words, |(name, _)| name)
            .to_owned(),
    };
    b.add_at(row, "", label(&name), c[1].len() as isize - 1);
}

/// A story map's releases and activities, its steps under them.
fn story_line(b: &mut Builder, row: usize, l: &str) {
    // A release's name ends at its first colon; an activity's is the
    // whole line, as the reader takes them.
    if let Some(c) = re!(r#"(?i)^release\s+(?:"([^"]*)"|([^:]+))"#).captures(l) {
        let name = c.get(1).or(c.get(2)).map_or("", |m| m.as_str());
        b.add_at(row, "release", label(name), 0);
    } else if let Some(c) = re!(r"(?i)^activity\s+(.+)$").captures(l) {
        b.add_at(row, "activity", label(&c[1]), 0);
    } else if let Some(c) = re!(r"(?i)^step\s+(.+)$").captures(l) {
        b.add_at(row, "step", label(&c[1]), 1);
    }
}

fn sequence_line(b: &mut Builder, row: usize, l: &str) {
    if let Some(c) = re!(r"^==+\s*(.*?)\s*==+$").captures(l) {
        b.add_at(row, "==", label(&c[1]), 0);
    } else if let Some(c) =
        re!(r"(?i)^(participant|actor|boundary|control|entity|database|collections|queue)\s+(.+)$")
            .captures(l)
            // `Participant -> Bob` is a message from a participant so named.
            .filter(|c| !c[2].starts_with(['-', '<']))
    {
        b.add(row, &c[1].to_lowercase(), decl_name(&c[2]));
    } else if let Some(c) = re!(r"(?i)^box\b\s*(.*)$").captures(l) {
        let text = re!(r"#\w+\s*$").replace(&c[1], "");
        b.add(row, "box", label(&text));
        b.open(row);
    } else if re!(r"(?i)^end\s*box\b").is_match(l) {
        b.close(row);
    } else if let Some(c) =
        re!(r"(?i)^(alt|opt|loop|par|break|critical|group)(?:#\w+)?\b\s*(?:#\w+\s+)?(.*)$")
            .captures(l)
            .filter(|c| !c[2].starts_with(['-', '<']))
    {
        // Without its colors (`alt#Gold #LightBlue label`).
        b.add(row, &c[1].to_lowercase(), label(&c[2]));
        b.open(row);
    } else if let Some(c) = re!(r"(?i)^else\b\s*(?:#\w+\s+)?(.*)$").captures(l) {
        b.branch(row, "else", label(&c[1]));
    } else if re!(r"(?i)^end\b").is_match(l) {
        b.close(row);
    } else if let Some(c) = re!(r"(?i)^ref\s+over\s+[^:]+:\s*(.+)$").captures(l) {
        b.add(row, "ref", label(&c[1]));
    } else if re!(r"(?i)^newpage\b").is_match(l) {
        let rest = l.get(7..).unwrap_or("");
        b.add_at(row, "newpage", label(rest), 0);
    }
}

fn activity_line(b: &mut Builder, row: usize, l: &str) {
    // The words of an action over several lines, up to the line that ends
    // it, open and close nothing.
    if b.in_action {
        b.in_action = action_end(l).is_none();
        return;
    }
    if let Some((_, rest)) = action_start(l) {
        b.in_action = action_end(rest).is_none();
        return;
    }
    if let Some(c) = re!(r"^\|(?:#[^|]*\|)?([^|]+)\|").captures(l) {
        if b.first(format!("lane:{}", c[1].trim().to_lowercase())) {
            b.add_at(row, "lane", label(&c[1]), 0);
        }
    } else if let Some(c) =
        re!(r"(?i)^(partition|package|rectangle|card)\s+(.+?)\s*\{?\s*$").captures(l)
    {
        b.add(row, &c[1].to_lowercase(), label(&c[2]));
        b.open(row);
    } else if let Some(c) = re!(r"(?i)^group\s+(.+)$").captures(l) {
        b.add(row, "group", label(&c[1]));
        b.open(row);
    } else if re!(r"(?i)^end\s*group\b|^\}$").is_match(l) {
        b.close(row);
    } else if let Some(c) = re!(r"(?i)^if\s*\((.*?)\)")
        .captures(l)
        // Legacy activity syntax writes if "cond" then … else … endif.
        .or_else(|| re!(r"(?i)^if\s+(.*?)\s*then\b").captures(l))
    {
        b.add(row, "if", label(&c[1]));
        b.open(row);
    } else if let Some(c) = re!(r"(?i)^elseif\s*\((.*?)\)").captures(l) {
        b.branch(row, "elseif", label(&c[1]));
    } else if let Some(c) = re!(r"(?i)^else\b\s*(?:\((.*?)\))?").captures(l) {
        let text = c.get(1).map_or("", |m| m.as_str());
        b.branch(row, "else", label(text));
    } else if re!(r"(?i)^end\s*if\b").is_match(l) {
        b.close(row);
    } else if let Some(c) = re!(r"(?i)^while\s*\((.*?)\)").captures(l) {
        b.add(row, "while", label(&c[1]));
        b.open(row);
    } else if re!(r"(?i)^end\s*while\b").is_match(l) {
        b.close(row);
    } else if re!(r"(?i)^repeat\b").is_match(l) && !re!(r"(?i)^repeat\s*while\b").is_match(l) {
        b.add(row, "repeat", String::new());
        b.open(row);
    } else if re!(r"(?i)^repeat\s*while\b").is_match(l) {
        b.close(row);
    } else if let Some(c) = re!(r"(?i)^(fork|split)\s+again\b").captures(l) {
        b.branch(
            row,
            &format!("{} again", c[1].to_lowercase()),
            String::new(),
        );
    } else if re!(r"(?i)^(?:fork|split)\s*end\b").is_match(l) {
        b.close(row);
    } else if let Some(c) = re!(r"(?i)^(fork|split)\b").captures(l) {
        b.add(row, &c[1].to_lowercase(), String::new());
        b.open(row);
    } else if re!(r"(?i)^end\s*(fork|merge|split)\b").is_match(l) {
        b.close(row);
    } else if let Some(c) = re!(r"(?i)^switch\s*\((.*)\)").captures(l) {
        b.add(row, "switch", label(&c[1]));
        b.open(row);
    } else if let Some(c) = re!(r"(?i)^case\s*\((.*)\)").captures(l) {
        b.branch(row, "case", label(&c[1]));
    } else if re!(r"(?i)^endswitch\b").is_match(l) {
        b.close(row);
    }
}

fn state_line(b: &mut Builder, row: usize, l: &str) {
    if let Some(c) = re!(r"(?i)^state\s+(.+)$").captures(l) {
        let decl = re!(r"\s*:.*$").replace(&c[1], "");
        let name = decl_name(&decl);
        b.first(name.to_lowercase());
        // Transitions name the state by its id, so "Long name" as LS must not list LS again.
        if let Some(ids) =
            re!(r#"(?i)^(?:"[^"]+"|([^\s"<#{]+))(?:\s+as\s+(?:"[^"]+"|([^\s"<#{]+)))?"#)
                .captures(&decl)
        {
            for id in [ids.get(1), ids.get(2)].into_iter().flatten() {
                b.first(id.as_str().to_lowercase());
            }
        }
        b.add(row, "state", name);
        if re!(r"\{\s*$").is_match(l) {
            b.open(row);
        }
    } else if l.starts_with('}') {
        b.close(row);
    } else if let Some(c) =
        re!(r#"^("[^"]+"|[\w.]+|\[\*\])\s*-[-\w\[\],#]*>\s*("[^"]+"|[\w.]+|\[\*\])"#).captures(l)
    {
        for end in [&c[1], &c[2]] {
            let name = label(end);
            if end != "[*]" && b.first(name.to_lowercase()) {
                b.add(row, "state", name);
            }
        }
    }
}

fn mermaid(lines: &[&str], mut b: Builder) -> (Vec<Entry>, Vec<(usize, usize)>) {
    let mut head = String::new();
    let mut front = false;
    let mut first_indent: Option<usize> = None;
    let mut class_body = false;
    // Inside a git graph's `accDescr { … }`.
    let mut acc_descr = false;

    for (row, raw) in lines.iter().enumerate() {
        let l = raw.trim();
        if l.is_empty() || l.starts_with("%%") || l.starts_with("```") {
            continue;
        }
        if l == "---" {
            front = !front;
            continue;
        }
        if front {
            continue;
        }
        if head.is_empty() {
            head = re!(r"^[\w-]+")
                .find(l)
                .map_or("", |m| m.as_str())
                .to_owned();
            continue;
        }
        match head.as_str() {
            "sequenceDiagram" | "zenuml" => {
                if let Some(c) = re!(r"(?i)^(?:create\s+)?(participant|actor)\s+(.+)$").captures(l)
                {
                    let rest = re!(r"@\{.*\}\s*$").replace(&c[2], "");
                    let name = match re!(r"^(.+?)(?:\s+as\s+(.+))?$").captures(&rest) {
                        Some(d) => d.get(2).or(d.get(1)).map_or("", |m| m.as_str()).to_owned(),
                        None => c[2].to_owned(),
                    };
                    b.add(row, &c[1].to_lowercase(), label(&name));
                } else if let Some(c) =
                    re!(r"(?i)^(loop|alt|opt|par|critical|break|rect|box)\b\s*(.*)$").captures(l)
                {
                    let tag = c[1].to_lowercase();
                    let text = if tag == "rect" {
                        String::new()
                    } else {
                        label(&c[2])
                    };
                    b.add(row, &tag, text);
                    b.open(row);
                } else if let Some(c) = re!(r"(?i)^(else|and|option)\b\s*(.*)$").captures(l) {
                    b.branch(row, &c[1].to_lowercase(), label(&c[2]));
                } else if l.eq_ignore_ascii_case("end") {
                    b.close(row);
                }
            }
            h if h.starts_with("stateDiagram") => {
                if let Some(c) = re!(r"^state\s+(.+?)\s*\{\s*$").captures(l) {
                    let name = decl_name(&c[1]);
                    b.first(name.to_lowercase());
                    b.add(row, "state", name);
                    b.open(row);
                } else if l == "}" {
                    b.close(row);
                } else if let Some(c) = re!(r"^state\s+(.+)$").captures(l) {
                    let decl = re!(r"\s*:.*$").replace(&c[1], "");
                    let decl = re!(r"<<[^>]*>>").replace(&decl, "");
                    let name = decl_name(&decl);
                    b.first(name.to_lowercase());
                    b.add(row, "state", name);
                } else if let Some(c) = re!(r"^([\w.]+|\[\*\])\s*-->\s*([\w.]+|\[\*\])").captures(l)
                {
                    for end in [&c[1], &c[2]] {
                        if end != "[*]" && b.first(end.to_lowercase()) {
                            b.add(row, "state", end.to_owned());
                        }
                    }
                }
            }
            "flowchart" | "graph" => {
                if let Some(c) = re!(r"(?i)^subgraph\s+(.+)$").captures(l) {
                    let text = match re!(r#"^[\w-]+\s*\[\s*"?(.+?)"?\s*\]$"#).captures(&c[1]) {
                        Some(sub) => sub[1].to_owned(),
                        None => c[1].to_owned(),
                    };
                    b.add(row, "subgraph", label(&text));
                    b.open(row);
                } else if l.eq_ignore_ascii_case("end") {
                    b.close(row);
                } else if !re!(r"^(style|classDef|class|click|linkStyle|direction)\b").is_match(l) {
                    // Labelled nodes at their first appearance; a rhombus is a decision.
                    // An id starts and ends with a word character, so an arrow
                    // like `-->` is never read as id `--` with the shape `>`.
                    let nodes = re!(
                        r#"(\w(?:[\w-]*\w)?)\s*(\[\[|\[\(|\(\[|\(\(|\[/|\[\\|\{\{|\[|\(|\{|>)\s*"?([^\])}"]+?)"?\s*(?:\]\]|\)\]|\]\)|\)\)|/\]|\\\]|\}\}|\]|\)|\})"#
                    );
                    for c in nodes.captures_iter(l) {
                        if b.first(format!("node:{}", &c[1])) {
                            let tag = if &c[2] == "{" { "decision" } else { "node" };
                            b.add(row, tag, label(&c[3]));
                        }
                    }
                }
            }
            "classDiagram" => {
                if class_body {
                    // A class's members end at its own `}`, not its namespace's.
                    class_body = !l.starts_with('}');
                } else if let Some(c) = re!(r"^namespace\s+(.+?)\s*\{?$").captures(l) {
                    b.add(row, "namespace", label(&c[1]));
                    b.open(row);
                } else if let Some(c) = re!(r"^class\s+([\w~<>,]+)").captures(l) {
                    b.add(row, "class", label(&c[1]));
                    class_body = l.ends_with('{');
                } else if l == "}" {
                    b.close(row);
                }
            }
            "erDiagram" => {
                if let Some(c) = re!(r"^([\w-]+)\s*\{$").captures(l) {
                    b.add(row, "entity", label(&c[1]));
                }
            }
            "gantt" | "timeline" | "journey" => {
                if let Some(c) = re!(r"(?i)^section\s+(.+)$").captures(l) {
                    b.section(row, label(&c[1]));
                } else if let Some(c) = re!(r"(?i)^title\s+(.+)$").captures(l) {
                    b.add_at(row, "title", label(&c[1]), 0);
                }
            }
            // A git graph's branches and what it names: a commit by its
            // id, a tag, a merge and a cherry-pick (REQ-101); read as the
            // drawer reads it, without a comment at the end, past what is
            // said for accessibility.
            h if h.eq_ignore_ascii_case("gitGraph") => {
                if acc_descr {
                    acc_descr = !l.contains('}');
                    continue;
                }
                if re!(r"(?i)^acc(Title|Descr)\b").is_match(l) {
                    acc_descr = l.contains('{') && !l.contains('}');
                    continue;
                }
                let l = l.split("%%").next().unwrap_or("").trim();
                let said = |key: &str| {
                    re!(r#"\b(id|tag|type)\s*:\s*(?:"([^"]*)"|([^\s"]+))"#)
                        .captures_iter(l)
                        .find(|c| &c[1] == key)
                        .and_then(|c| c.get(2).or(c.get(3)))
                        .map(|m| m.as_str().to_owned())
                        .filter(|value| !value.is_empty())
                };
                if let Some(c) = re!(r#"^branch\s+("[^"]+"|\S+)"#).captures(l) {
                    b.add(row, "branch", label(&c[1]));
                } else if let Some(c) = re!(r#"^merge\s+("[^"]+"|\S+)"#).captures(l) {
                    b.add(row, "merge", label(&c[1]));
                    if let Some(id) = said("id") {
                        b.add(row, "commit", label(&id));
                    }
                } else if l.starts_with("cherry-pick") {
                    if let Some(id) = said("id") {
                        b.add(row, "cherry-pick", label(&id));
                    }
                } else if re!(r"^commit\b").is_match(l)
                    && let Some(id) = said("id")
                {
                    b.add(row, "commit", label(&id));
                }
                if let Some(tag) = said("tag") {
                    b.add(row, "tag", label(&tag));
                }
            }
            // A marble diagram's lanes and what its labels say (REQ-105),
            // past what is said for accessibility.
            h if h.eq_ignore_ascii_case("marble-beta") || h.eq_ignore_ascii_case("marble") => {
                if acc_descr {
                    acc_descr = !l.contains('}');
                    continue;
                }
                if re!(r"^acc(Title|Descr)\b").is_match(l) {
                    acc_descr = re!(r"^accDescr\s*\{").is_match(l) && !l.contains('}');
                    continue;
                }
                if let Some(c) = re!(r#"^label\s*(\S)\s*"([^"]*)""#).captures(l) {
                    b.add(row, "label", label(&format!("{} {}", &c[1], &c[2])));
                } else if let Some(c) = re!(r#"^("[^"]*"|[A-Za-z_][\w.-]*)\s*:"#).captures(l)
                    && &c[1] != "axis"
                {
                    b.add(row, "lane", label(c[1].trim_matches('"').trim()));
                }
            }
            "mindmap" => {
                if l.starts_with("::icon(") {
                    continue;
                }
                let indent = raw.len() - raw.trim_start().len();
                let first = *first_indent.get_or_insert(indent);
                // id(text), id[text], ((text)) … or plain text.
                let plain = re!(r":::[\w-]+\s*$").replace(l, "");
                let text = match re!(r"^[\w-]*\s*(?:\(\(|\(\[|\[\[|\{\{|\)\)|\(|\[|\{|\))(.+?)(?:\)\)|\]\)|\]\]|\}\}|\(\(|\)|\]|\})$").captures(&plain) {
                    Some(c) => c[1].to_owned(),
                    None => plain.into_owned(),
                };
                let depth = ((indent as f64 - first as f64) / 2.0).round() as isize;
                b.add_at(row, "", label(&text), depth);
            }
            _ => {}
        }
    }
    b.finish(lines, head == "mindmap")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(code: &str, lang: Language) -> Vec<(usize, usize, String, String)> {
        outline(code, lang)
            .into_iter()
            .map(|e| (e.line, e.depth, e.tag, e.label))
            .collect()
    }

    fn e(line: usize, depth: usize, tag: &str, label: &str) -> (usize, usize, String, String) {
        (line, depth, tag.into(), label.into())
    }

    /// `title : x` is the title of a use case diagram, and a class's
    /// member in a class diagram, as PlantUML reads them.
    #[test]
    fn a_spaced_title_is_read_by_the_diagram_s_kind() {
        let titles = |code: &str| {
            tags(code, Language::PlantUml)
                .into_iter()
                .filter(|(_, _, tag, _)| tag == "title")
                .count()
        };
        assert_eq!(
            titles("@startuml\ntitle : Hi\nactor U\nU --> (x)\n@enduml"),
            1
        );
        assert_eq!(titles("@startuml\ntitle : Hi\nclass A\n@enduml"), 0);
        assert_eq!(titles("@startuml\ntitle: Hi\nclass A\n@enduml"), 1);
    }

    #[test]
    fn plantuml_sequence() {
        let code = "@startuml\ntitle Login\nactor User\nparticipant \"Web App\" as W\n== Start ==\nalt ok\n  User -> W : go\nelse fail\n  loop 3 times\n  end\nend\n@enduml";
        assert_eq!(
            tags(code, Language::PlantUml),
            [
                e(1, 0, "title", "Login"),
                e(2, 0, "actor", "User"),
                e(3, 0, "participant", "Web App"),
                e(4, 0, "==", "Start"),
                e(5, 0, "alt", "ok"),
                e(7, 0, "else", "fail"),
                e(8, 1, "loop", "3 times"),
            ]
        );
        // `alt` and its `else` end on their `end`. The empty `loop` and the
        // declarations fold nothing.
        assert_eq!(folds(code, Language::PlantUml), [(5, 10), (7, 10)]);
    }

    /// Found in review (2026-11-22): a message from a participant named
    /// like a keyword is no declaration, and a group's colors are no part
    /// of its label.
    #[test]
    fn plantuml_sequence_keyword_names_and_group_colors() {
        let code = "@startuml\nparticipant Participant\nParticipant -> Bob\nalt#Gold #LightBlue Successful case\n  Bob -> Participant\nelse #Pink Failure\nend\n@enduml";
        assert_eq!(
            tags(code, Language::PlantUml),
            [
                e(1, 0, "participant", "Participant"),
                e(3, 0, "alt", "Successful case"),
                e(5, 0, "else", "Failure"),
            ]
        );
    }

    fn folds(code: &str, lang: Language) -> Vec<(usize, usize)> {
        outline_with_folds(code, lang).1
    }

    #[test]
    fn procedure_bodies_are_not_the_diagram() {
        let code = "@startuml\n!procedure $part($t)\n  == $t ==\n!endprocedure\n!function $f() !return 1\n== Real ==\n$part(\"x\")\n@enduml";
        assert_eq!(tags(code, Language::PlantUml), [e(5, 0, "==", "Real")]);
    }

    #[test]
    fn declarations_fold_nothing() {
        let code = "@startuml\nparticipant A\nparticipant B\nA -> B : hi\nB -> A : ok\n@enduml";
        assert!(folds(code, Language::PlantUml).is_empty());
    }

    #[test]
    fn blocks_end_at_their_own_closing_line() {
        let code = "@startuml\n|Dev|\nstart\nif (ok?) then (yes)\n  :ship;\nelse (no)\n  :fix;\nendif\n|dev|\nstop\n@enduml";
        assert_eq!(folds(code, Language::PlantUml), [(3, 7), (5, 7)]);
        let unclosed = "@startuml\nalt ok\n  A -> B\n  B -> A\n\n@enduml\n";
        assert_eq!(folds(unclosed, Language::PlantUml), [(1, 3)]);
        let mermaid = "flowchart TD\nsubgraph S\nA --> B\nend\nB --> C";
        assert_eq!(folds(mermaid, Language::Mermaid), [(1, 3)]);
    }

    #[test]
    fn mermaid_class_body_does_not_close_its_namespace() {
        let code = "classDiagram\nnamespace N {\nclass A {\n+x\n}\nclass B\n}";
        assert_eq!(
            tags(code, Language::Mermaid),
            [
                e(1, 0, "namespace", "N"),
                e(2, 1, "class", "A"),
                e(5, 1, "class", "B")
            ]
        );
        assert_eq!(folds(code, Language::Mermaid), [(1, 6)]);
    }

    #[test]
    fn sections_and_mind_map_branches_fold() {
        let gantt = "gantt\nsection A\nt1 :a, 1d\nsection B\nt2 :b, 1d";
        assert_eq!(folds(gantt, Language::Mermaid), [(1, 2), (3, 4)]);
        let mind = "@startmindmap\n* Root\n** A\n*** A1\n** B\n@endmindmap";
        assert_eq!(folds(mind, Language::PlantUml), [(1, 4), (2, 3)]);
        // `fork end` closes a fork; it opens none.
        let fork = "@startuml\nfork\n:a;\nfork again\n:b;\nfork end\n:c;\n@enduml";
        assert_eq!(
            folds(fork, Language::PlantUml),
            folds(&fork.replace("fork end", "end fork"), Language::PlantUml)
        );
        let split = fork.replace("fork", "split");
        assert_eq!(
            folds(&split, Language::PlantUml),
            folds(fork, Language::PlantUml)
        );
    }

    #[test]
    fn plantuml_activity() {
        let code = "@startuml\n|Dev|\nstart\nif (tests pass?) then (yes)\n  :ship;\nelse (no)\n  :fix;\nendif\n|dev|\nstop\n@enduml";
        assert_eq!(
            tags(code, Language::PlantUml),
            [
                e(1, 0, "lane", "Dev"),
                e(3, 0, "if", "tests pass?"),
                e(5, 0, "else", "no")
            ]
        );
        // A package, a rectangle and a card are frames as a partition is,
        // with their bracket or without; an action's line that starts with
        // the word is none.
        let bare =
            "@startuml\npartition Outer {\npackage P\n:a;\n}\nif (x?) then\n:b;\nendif\n}\n@enduml";
        assert_eq!(
            tags(bare, Language::PlantUml),
            [
                e(1, 0, "partition", "Outer"),
                e(2, 1, "package", "P"),
                e(5, 1, "if", "x?")
            ]
        );
        let words =
            "@startuml\n:Pick the\npackage up from the door;\nif (x?) then\n:b;\nendif\n@enduml";
        assert_eq!(tags(words, Language::PlantUml), [e(3, 0, "if", "x?")]);
        let code = "@startuml\npartition Outer {\npackage P {\n:a;\n}\nif (x?) then\n:b;\nendif\n}\n@enduml";
        assert_eq!(
            tags(code, Language::PlantUml),
            [
                e(1, 0, "partition", "Outer"),
                e(2, 1, "package", "P"),
                e(5, 1, "if", "x?")
            ]
        );
        // The words of a switch and its cases run to the last bracket, as
        // the engine reads them.
        let code = "@startuml\nswitch (a (b))\ncase (c (d))\n:x;\nendswitch\n@enduml";
        assert_eq!(
            tags(code, Language::PlantUml),
            [e(1, 0, "switch", "a (b)"), e(2, 0, "case", "c (d)")]
        );
    }

    #[test]
    fn plantuml_state_lists_each_state_once() {
        let code = "@startuml\nstate \"Waiting for input\" as W\n[*] --> W\nW --> Done\nDone --> [*]\n@enduml";
        assert_eq!(
            tags(code, Language::PlantUml),
            [
                e(1, 0, "state", "Waiting for input"),
                e(3, 0, "state", "Done")
            ]
        );
    }

    #[test]
    fn plantuml_mindmap() {
        let code = "@startmindmap\n* Root\n** A\n*** A1\n** B\n@endmindmap";
        assert_eq!(
            tags(code, Language::PlantUml),
            [
                e(1, 0, "", "Root"),
                e(2, 1, "", "A"),
                e(3, 2, "", "A1"),
                e(4, 1, "", "B")
            ]
        );
    }

    #[test]
    fn plantuml_mindmap_multiline_and_indented() {
        let code = "\
@startmindmap
*: Linux
Multiline entry;
    * NixOS
    *_ Debian
        * Ubuntu
@endmindmap";
        assert_eq!(
            tags(code, Language::PlantUml),
            [
                e(1, 0, "", "Linux"),
                e(3, 1, "", "NixOS"),
                e(4, 1, "", "Debian"),
                e(5, 2, "", "Ubuntu"),
            ]
        );
        assert_eq!(folds(code, Language::PlantUml), [(1, 5), (4, 5)]);

        let child = "\
@startmindmap
* root
    *: multiline
    * bullet inside block
    child;
        * grandchild
    * sibling
@endmindmap";
        assert_eq!(
            tags(child, Language::PlantUml),
            [
                e(1, 0, "", "root"),
                e(2, 1, "", "multiline"),
                e(5, 2, "", "grandchild"),
                e(6, 1, "", "sibling"),
            ]
        );
    }

    #[test]
    fn mermaid_flowchart_nodes() {
        let code = "flowchart TD\nsubgraph S[\"Build\"]\nA[Start] --> B{OK?}\nB --> A\nend";
        assert_eq!(
            tags(code, Language::Mermaid),
            [
                e(1, 0, "subgraph", "Build"),
                e(2, 1, "node", "Start"),
                e(2, 1, "decision", "OK?")
            ]
        );
    }

    #[test]
    fn a_signal_flow_lists_its_blocks() {
        let code = "@startflow\ntitle Charge\nblock Limit \"Current\" {\n  in voltage\n}\n@endflow";
        assert_eq!(
            tags(code, Language::PlantUml),
            [e(1, 0, "title", "Charge"), e(2, 0, "block", "Current")]
        );
        assert_eq!(folds(code, Language::PlantUml), [(2, 4)]);
    }

    #[test]
    fn each_diagram_of_a_file_is_read_as_its_kind() {
        let code = "@startuml\nparticipant Shop\nShop -> Bank : pay\n@enduml\n@startcapabilities\n* Customers\n@endcapabilities\n";
        let found = tags(code, Language::PlantUml);
        assert!(found.iter().any(|t| t.3 == "Shop"), "{found:?}");
        assert!(
            !found.iter().any(|t| t.3.contains("Bank : pay")),
            "{found:?}"
        );
    }

    #[test]
    fn a_capability_map_lists_its_areas_and_capabilities() {
        let code = "@startcapabilities\nlevels Maturity : low, high\n* Customers\n** Sales : high\n*** \"Online: the shop\" : low\n@endcapabilities";
        assert_eq!(
            tags(code, Language::PlantUml),
            [
                e(2, 0, "", "Customers"),
                e(3, 1, "", "Sales"),
                e(4, 2, "", "Online: the shop")
            ]
        );
    }

    #[test]
    fn a_story_map_lists_its_releases_activities_and_steps() {
        let code = "@startstorymap\nrelease MVP : the first sale\nactivity Find a book: or two\n  step Search\n    * By title : MVP\n@endstorymap";
        assert_eq!(
            tags(code, Language::PlantUml),
            [
                e(1, 0, "release", "MVP"),
                e(2, 0, "activity", "Find a book: or two"),
                e(3, 1, "step", "Search")
            ]
        );
    }

    #[test]
    fn a_subsystem_nests_its_blocks() {
        let code =
            "@startflow\nblock Charger {\nblock Limit \"Current\" {\nin voltage\n}\n}\n@endflow";
        assert_eq!(
            tags(code, Language::PlantUml),
            [e(1, 0, "block", "Charger"), e(2, 1, "block", "Current")]
        );
        assert_eq!(folds(code, Language::PlantUml), [(1, 5), (2, 4)]);
    }

    /// A git graph's outline: its branches, and the commits, tags, merges
    /// and cherry-picks it names, on their lines (REQ-101); a commit
    /// without an id is not listed.
    #[test]
    fn a_git_graph_lists_its_branches_and_what_it_names() {
        let code = "gitGraph\n  commit id: \"init\"\n  branch develop order: 2\n  commit\n  commit id: \"login\" tag: \"v0.9\"\n  checkout main\n  merge develop tag: \"v1.0\"\n  branch \"feature/x\"\n  cherry-pick id: \"login\"\n";
        assert_eq!(
            tags(code, Language::Mermaid),
            [
                e(1, 0, "commit", "init"),
                e(2, 0, "branch", "develop"),
                e(4, 0, "commit", "login"),
                e(4, 0, "tag", "v0.9"),
                e(6, 0, "merge", "develop"),
                e(6, 0, "tag", "v1.0"),
                e(7, 0, "branch", "feature/x"),
                e(8, 0, "cherry-pick", "login"),
            ]
        );
        // As the drawer reads it: no comment, no words for accessibility,
        // a quoted name whole, a word without quotes, nothing empty, a
        // merge's own id, the head in any case.
        let code = "gitgraph\n  accTitle: Releases with tag: \"x\"\n  accDescr {\n  branch never\n  }\n  commit id: \"a\" %% tag: \"v2\"\n  branch \"my feature\" %% next\n  commit id: login tag : v1\n  commit id: \"\" tag: \"\"\n  checkout main\n  merge \"my feature\" id: \"m\"\n";
        assert_eq!(
            tags(code, Language::Mermaid),
            [
                e(5, 0, "commit", "a"),
                e(6, 0, "branch", "my feature"),
                e(7, 0, "commit", "login"),
                e(7, 0, "tag", "v1"),
                e(10, 0, "merge", "my feature"),
                e(10, 0, "commit", "m"),
            ]
        );
    }

    /// A marble diagram's outline: its lanes, quoted or not, and its
    /// labels, not its axis nor a lane named `title` taken for the title.
    #[test]
    fn a_marble_diagram_lists_its_lanes_and_labels() {
        let code = "Marble-Beta\n  title switchMap\n  accDescr {\n  hidden : -\n  }\n  axis : 0  5\n  input : -a-|\n  \"search a\" :  [==!\n  title : --t\n  label ! \"cancelled\"\n";
        assert_eq!(
            tags(code, Language::Mermaid),
            [
                e(6, 0, "lane", "input"),
                e(7, 0, "lane", "search a"),
                e(8, 0, "lane", "title"),
                e(9, 0, "label", "! cancelled"),
            ]
        );
    }

    #[test]
    fn long_labels_are_cut() {
        let long = "x".repeat(80);
        assert_eq!(label(&long).chars().count(), 60);
        assert_eq!(label("\"a\\nb\" <<x>> {"), "a b");
    }

    #[test]
    fn mindmap_outline_resets_across_blocks_and_strips_multiline_suffixes() {
        // Empty-first-line multiline node with `; <<style>>` strips suffix cleanly.
        let single = "\
@startmindmap
*:
  second; <<rose>>
  * child2
@endmindmap
";
        assert_eq!(
            tags(single, Language::PlantUml),
            [e(1, 0, "", "second"), e(3, 1, "", "child2")]
        );
        // When `element_lines` falls back to scanning raw lines across blocks
        // (e.g. an incomplete `@startmindmap` followed by a second block),
        // indentation state resets on the new block and `;` lookahead stays
        // inside its own block.
        let multi_fallback = "\
@startmindmap
    * first
        * child1
@startmindmap
* second
  * child2
@endmindmap
";
        assert_eq!(
            tags(multi_fallback, Language::PlantUml),
            [
                e(1, 0, "", "first"),
                e(2, 1, "", "child1"),
                e(4, 0, "", "second"),
                e(5, 1, "", "child2"),
            ]
        );
        // Unclosed `*: open` in a mindmap must not scan `;` from a later block.
        let unclosed = "\
@startmindmap
* root
  *: open
  * sibling
@startuml
:action;
@enduml
";
        let got = tags(unclosed, Language::PlantUml);
        assert!(got.iter().any(|x| x.3 == "sibling"), "{got:?}");
    }
}
