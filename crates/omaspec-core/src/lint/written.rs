//! Where a diagram's names are written, when the engine does not say.
//! The rules about names read [`Mention`]s, which the engine's own
//! readers keep as they read. A diagram the engine declines (a line it
//! does not draw yet) has none, so its lines are read here by pattern:
//! less exactly, and only then.

use omaspec_uml::Mention;
use regex::Regex;

use super::Row;
use crate::text::{re, unquote};

/// The participants of a PlantUML sequence diagram.
pub(super) fn plantuml_sequence(rows: &[Row]) -> Vec<Mention> {
    let mut names = Vec::new();
    for r in rows {
        if let Some(c) = re!(r"(?i)^(?:create\s+)?(?:actor|participant|boundary|control|entity|database|collections|queue)\s+(.+)$")
            .captures(r.text)
        {
            let Some(d) = re!(r#"(?i)^(?:"([^"]+)"|([^\s"<#]+))(?:\s+as\s+(?:"([^"]+)"|([^\s"<#]+)))?"#)
                .captures(&c[1])
            else {
                continue;
            };
            let g = |i: usize| d.get(i).map_or("", |m| m.as_str());
            let (key, shown) = if d.get(1).is_some() {
                let alias = if d.get(3).is_some() { g(3) } else { g(4) };
                (if alias.is_empty() { g(1) } else { alias }, g(1))
            } else if d.get(3).is_some() {
                (g(2), g(3))
            } else if d.get(4).is_some() {
                (g(4), g(2))
            } else {
                (g(2), "")
            };
            names.push(Mention::declared(key, shown, r.row));
        } else if let Some(c) =
            re!(r#"(?i)^create\s+(?:"([^"]+)"|([^\s"<#]+))"#).captures(r.text)
        {
            let key = c.get(1).or_else(|| c.get(2)).map_or("", |m| m.as_str());
            if !key.is_empty() {
                names.push(Mention::declared(key, "", r.row));
            }
        } else if let Some(c) = re!(r#"(?i)^(?:activate|deactivate|destroy)\s+("[^"]+"|\S+)"#).captures(r.text) {
            names.push(Mention::used(unquote(&c[1]), r.row));
        } else if let Some(c) = re!(r#"(?i)^[hr]?note\s+(?:over|left\s+of|right\s+of|left|right)\s+([\p{L}\p{N}_."][^:#]*)"#)
            .captures(r.text)
            .or_else(|| re!(r"(?i)^ref\s+over\s+([^:]+)").captures(r.text))
        {
            names.extend(
                c[1].split(',')
                    .map(|k| unquote(k.trim()))
                    .filter(|k| !k.is_empty())
                    .map(|k| Mention::used(k, r.row)),
            );
        } else if let Some(c) = re!(r#"^("[^"]+"|[\p{L}\p{N}_.@]+)\s*(?:\(\d+\))?([ox]?<{0,2}-+(?:\[[^\]]*\])?-*(?:>{1,2}|\\{1,2}|/{1,2})?[ox]?)(?:\(\d+\))?\s*("[^"]+"|[\p{L}\p{N}_.@]+)\s*(?:\+\+|--|\*\*|!!)?\s*(?::\s*(.*))?$"#)
            .captures(r.text)
        {
            names.push(Mention::used(unquote(&c[1]), r.row));
            names.push(Mention::used(unquote(&c[3]), r.row));
        }
    }
    names
}

/// The participants of a Mermaid sequence diagram.
pub(super) fn mermaid_sequence(rows: &[Row]) -> Vec<Mention> {
    let mut names = Vec::new();
    for r in rows {
        if let Some(c) = re!(r"(?i)^(?:create\s+)?(?:participant|actor)\s+(.+?)(?:\s+as\s+(.+))?$")
            .captures(r.text)
        {
            let key = re!(r"@\{.*\}\s*$").replace(&c[1], "");
            let shown = c.get(2).map_or("", |m| m.as_str().trim());
            names.push(Mention::declared(key.trim(), shown, r.row));
        } else if let Some(c) =
            re!(r"(?i)^(?:activate|deactivate|destroy)\s+(.+)$").captures(r.text)
        {
            names.push(Mention::used(c[1].trim(), r.row));
        } else if let Some(c) =
            re!(r"(?i)^note\s+(?:over|left of|right of)\s+([^:]+):").captures(r.text)
        {
            names.extend(c[1].split(',').map(|k| Mention::used(k.trim(), r.row)));
        } else if let Some(c) = re!(
            r"^([^:;,<>+\s][^:;,<>+]*?)\s*(<<)?--?(?:>>|>|x|\))\s*[+-]?\s*([^:;,<>+]+?)\s*:\s*(.*)$"
        )
        .captures(r.text)
        {
            names.push(Mention::used(c[1].trim(), r.row));
            names.push(Mention::used(c[3].trim(), r.row));
        }
    }
    names
}

/// The states of a state diagram, each with the composite states around
/// its line: `transition` and `declaration` are the two lines of its
/// language that name one. When `mermaid` is true, bare standalone state
/// identifiers (`Idle`) and `class`/`style`/`note` references are also read.
pub(super) fn states(
    rows: &[Row],
    transition: &Regex,
    declaration: &Regex,
    mermaid: bool,
) -> Vec<Mention> {
    let mut names = Vec::new();
    let mut place: Vec<(String, usize)> = Vec::new();
    let note_re = re!(r#"(?i)^note\s+(?:left|right|top|bottom)\s+of\s+("[^"]+"|[\w.]+)"#);
    let quoted_decl = re!(r#"(?i)^state\s+"([^"]+)"\s*(?:<<.*>>|\s*#\S+|\s*\{)?\s*$"#);
    let bare_ident = re!(r"^([\p{L}_][\p{L}\p{N}_.]*)\s*(?:::\S+)?$");
    for r in rows {
        let text = r.text.trim();
        if text == "}" {
            place.pop();
            continue;
        }
        if text.len() >= 2 && (text.chars().all(|c| c == '-') || text.chars().all(|c| c == '|')) {
            if let Some((_, region)) = place.last_mut() {
                *region += 1;
            }
            continue;
        }
        if let Some(c) = note_re.captures(text) {
            names.push(Mention::used(unquote(&c[1]), r.row).within(&place));
        } else if let Some(c) = declaration.captures(text) {
            names.push(Mention::declared(&c[1], "", r.row).within(&place));
            if text.ends_with('{') {
                place.push((c[1].to_owned(), 0));
            }
        } else if !mermaid && let Some(c) = quoted_decl.captures(text) {
            names.push(Mention::declared(&c[1], "", r.row).within(&place));
            if text.ends_with('{') {
                place.push((c[1].to_owned(), 0));
            }
        } else if let Some(c) = transition.captures(text) {
            for end in [&c[1], &c[2]] {
                names.push(Mention::used(unquote(end), r.row).within(&place));
            }
        } else if mermaid {
            if let Some(rest) = text.strip_prefix("style ") {
                if let Some(id) = rest.split_whitespace().next()
                    && !id.is_empty()
                {
                    names.push(Mention::used(id.trim_end_matches(','), r.row).within(&place));
                }
            } else if let Some(rest) = text.strip_prefix("class ") {
                if let Some(split_at) = rest.rfind(char::is_whitespace) {
                    for id in rest[..split_at].split(',').map(str::trim) {
                        if !id.is_empty() {
                            names.push(Mention::used(id, r.row).within(&place));
                        }
                    }
                }
            } else if let Some(c) = bare_ident.captures(text) {
                let id = &c[1];
                if !matches!(
                    id,
                    "stateDiagram" | "stateDiagram-v2" | "direction" | "classDef" | "end" | "note"
                ) {
                    names.push(Mention::declared(id, "", r.row).within(&place));
                }
            }
        }
    }
    names
}

/// Elements of a PlantUML structure diagram when the native engine declines it.
pub(super) fn plantuml_structure(rows: &[Row]) -> Vec<Mention> {
    let mut names = Vec::new();
    let mut place: Vec<(String, usize)> = Vec::new();
    let decl_re = re!(
        r#"(?i)^(?:[-+#~])?(?:abstract\s+class|abstract|annotation|interface|dataclass|exception|metaclass|protocol|component|namespace|rectangle|artifact|database|usecase/|usecase|storage|hexagon|collections|process|action|label|boundary|control|actor/|actor|package|folder|object|struct|record|stereotype|class|cloud|frame|person|queue|agent|stack|node|entity|enum|card|file|portout|portin|port|circle|diamond|archimate|json|map)\s+(.+)$"#
    );
    let arch_re = re!(r#"(?i)^archimate\s+#\S+\s+(.+)$"#);
    let alias_re = re!(r#"(?i)\bas\s+(?:"([^"]+)"|([^\s"<#{]+))"#);
    let parent_re = re!(r#"(?i)\b(?:extends|implements)\s+([^\s{<#]+(?:\s*,\s*[^\s{<#]+)*)"#);
    let first_re = re!(r#"^(?:"([^"]+)"|\[([^\]]+)\]|\(([^)]+)\)|:([^:]+):|([^\s"<#{:,]+))"#);
    let bare_re = re!(
        r#"^(?:\[([^\]]+)\]|\(([^)]+)\)|:([^:]+):|\(\)\s+(?:"([^"]+)"|([^\s"<#{]+))|<>\s+(?:"([^"]+)"|([^\s"<#{]+)))(?:\s+as\s+([^\s"<#{]+))?\s*(?:<<.*>>|\s*#\S+|\s*\{)?\s*$"#
    );
    let note_as_re = re!(r#"(?i)^r?note\s+(?:"[^"]*"\s+)?as\s+([^\s#]+)"#);
    let note_of_re = re!(
        r#"(?i)^r?note\s+(?:left|right|top|bottom)\s+of\s+("[^"]+"|\[[^\]]+\]|\([^)]+\)|:[^:]+:|[^\s:#]+)"#
    );
    let arrow_re = re!(
        r#"^("[^"]+"|\[[^\]]+\]|\([^)]+\)|:[^:]+:|[\p{L}\p{N}_.:$/]+)\s*(?:"[^"]*"\s+)?(?:[}|o*<0(]{0,3}(?:-+(?:\[[^\]]*\])?(?:up|down|left|right|u|d|l|r)?-+|\.\.+(?:\[[^\]]*\])?(?:up|down|left|right|u|d|l|r)?\.*|~~+)[}|o*>0)]{0,3}|->|<-|\.>|<\.|\.\.>|--|\.\.)\s*(?:"[^"]*"\s+)?("[^"]+"|\[[^\]]+\]|\([^)]+\)|:[^:]+:|[\p{L}\p{N}_.:$/]+)"#
    );
    let unwrap = |tok: &str| -> String {
        let t = tok.trim();
        let inner = t
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .or_else(|| t.strip_prefix('[').and_then(|s| s.strip_suffix(']')))
            .or_else(|| t.strip_prefix('(').and_then(|s| s.strip_suffix(')')))
            .or_else(|| t.strip_prefix(':').and_then(|s| s.strip_suffix(':')))
            .unwrap_or(t);
        inner
            .rsplit_once("::")
            .map_or(inner, |(elem, _)| elem)
            .trim()
            .to_owned()
    };
    let mut brace_depth_extra = 0usize;
    for r in rows {
        let text = r.text.trim();
        if text == "}" {
            if brace_depth_extra > 0 {
                brace_depth_extra -= 1;
            } else {
                place.pop();
            }
            continue;
        }
        if let Some(c) = note_as_re.captures(text) {
            names.push(Mention::declared(&c[1], "", r.row).within(&place));
        } else if let Some(c) = note_of_re.captures(text) {
            let target = unwrap(&c[1]);
            if !target.is_empty() {
                names.push(Mention::used(&target, r.row).within(&place));
            }
        } else if let Some(c) = arrow_re.captures(text) {
            let from = unwrap(&c[1]);
            let to = unwrap(&c[2]);
            if !from.is_empty() {
                names.push(Mention::used(&from, r.row).within(&place));
            }
            if !to.is_empty() {
                names.push(Mention::used(&to, r.row).within(&place));
            }
        } else if let Some(c) = arch_re.captures(text).or_else(|| decl_re.captures(text)) {
            let rest = c[1].trim();
            let first = first_re.captures(rest);
            let shown = first
                .as_ref()
                .and_then(|m| (1..=5).find_map(|i| m.get(i)).map(|m| m.as_str()))
                .unwrap_or("");
            let tail = first
                .as_ref()
                .and_then(|m| m.get(0))
                .map_or("", |m| &rest[m.end()..]);
            let key = alias_re
                .captures(tail)
                .and_then(|m| m.get(1).or_else(|| m.get(2)).map(|m| m.as_str()))
                .unwrap_or(shown);
            if !key.is_empty() {
                names.push(Mention::declared(key, shown, r.row).within(&place));
                if let Some((prefix, leaf)) = key.rsplit_once('.')
                    && !leaf.is_empty()
                {
                    let mut nested = place.clone();
                    for seg in prefix.split('.').filter(|s| !s.is_empty()) {
                        nested.push((seg.to_owned(), 0));
                    }
                    names.push(Mention::declared(leaf, leaf, r.row).within(&nested));
                }
            }
            for caps in parent_re.captures_iter(tail) {
                for parent in caps[1].split(',').map(str::trim) {
                    if !parent.is_empty() {
                        names.push(Mention::used(parent, r.row).within(&place));
                    }
                }
            }
            if text.ends_with('{') {
                let is_container = text.split_whitespace().next().is_some_and(|w| {
                    let w = w
                        .trim_start_matches(['-', '+', '#', '~'])
                        .to_ascii_lowercase();
                    matches!(
                        w.as_str(),
                        "package"
                            | "namespace"
                            | "folder"
                            | "frame"
                            | "node"
                            | "cloud"
                            | "rectangle"
                            | "database"
                            | "storage"
                            | "component"
                            | "card"
                            | "queue"
                            | "stack"
                            | "artifact"
                            | "file"
                            | "hexagon"
                    )
                });
                if is_container && !key.is_empty() {
                    place.push((key.to_owned(), 0));
                } else {
                    brace_depth_extra += 1;
                }
            }
        } else if let Some(c) = bare_re.captures(text) {
            let inner = (1..=7)
                .find_map(|i| c.get(i))
                .map(|m| m.as_str())
                .unwrap_or("");
            let key = c.get(8).map_or(inner, |m| m.as_str());
            if !key.is_empty() {
                names.push(Mention::declared(key, inner, r.row).within(&place));
            }
            if text.ends_with('{') {
                if !key.is_empty() {
                    place.push((key.to_owned(), 0));
                } else {
                    brace_depth_extra += 1;
                }
            }
        } else if text.ends_with('{') {
            brace_depth_extra += 1;
        }
    }
    names
}

/// Elements of a Mermaid `classDiagram` when the native reader declines it.
pub(super) fn mermaid_class(rows: &[Row]) -> Vec<Mention> {
    let mut names = Vec::new();
    let mut place: Vec<(String, usize)> = Vec::new();
    let ns_re = re!(r"^namespace\s+([^\s{]+)");
    let class_re = re!(r#"^class\s+(?:`([^`]+)`|([^\s~{\[:]+))"#);
    let rel_re = re!(
        r#"^(`[^`]+`|[\p{L}\p{N}_.$]+)\s*(?:"[^"]*"\s+)?(?:<\|--|\*--|o--|<--|<\.\.|<\|\.\.|--\|>|--\*|--o|-->|\.\.>|\.\.\|>|--|\.\.|\(\)--|--\(\))\s*(?:"[^"]*"\s+)?(`[^`]+`|[\p{L}\p{N}_.$]+)"#
    );
    let note_re = re!(r#"^note\s+for\s+(`[^`]+`|[^\s"]+)"#);
    let style_re = re!(r"^style\s+(`[^`]+`|[^\s,]+)");
    let css_re = re!(r#"^cssClass\s+"([^"]+)""#);
    let mut class_body = false;
    for r in rows {
        let text = r.text.trim();
        if text == "}" {
            if class_body {
                class_body = false;
            } else {
                place.pop();
            }
            continue;
        }
        if class_body {
            continue;
        }
        if let Some(c) = ns_re.captures(text) {
            let ns = &c[1];
            names.push(Mention::declared(ns, "", r.row).within(&place));
            if text.ends_with('{') {
                for seg in ns.split('.').filter(|s| !s.is_empty()) {
                    place.push((seg.to_owned(), 0));
                }
            }
        } else if let Some(c) = class_re.captures(text) {
            let id = c.get(1).or_else(|| c.get(2)).map_or("", |m| m.as_str());
            if !id.is_empty() {
                names.push(Mention::declared(id, "", r.row).within(&place));
            }
            if text.ends_with('{') {
                class_body = true;
            }
        } else if let Some(c) = note_re.captures(text) {
            names.push(Mention::used(c[1].trim_matches('`'), r.row).within(&place));
        } else if let Some(c) = style_re.captures(text) {
            names.push(Mention::used(c[1].trim_matches('`'), r.row).within(&place));
        } else if let Some(c) = css_re.captures(text) {
            for id in c[1].split(',').map(str::trim) {
                if !id.is_empty() {
                    names.push(Mention::used(id.trim_matches('`'), r.row).within(&place));
                }
            }
        } else if let Some(c) = rel_re.captures(text) {
            for idx in [1, 2] {
                let end = c[idx].trim_matches('`');
                if !end.is_empty() {
                    names.push(Mention::used(end, r.row).within(&place));
                }
            }
        }
    }
    names
}

/// Entities of a Mermaid `erDiagram` when the native reader declines it.
pub(super) fn mermaid_er(rows: &[Row]) -> Vec<Mention> {
    let mut names = Vec::new();
    let mut in_body = false;
    let rel_re = re!(
        r#"^("[^"]+"|[\p{L}\p{N}_-]+)\s+[|o}{u01*+]+(?:--|\.\.)[|o}{u01*+]+\s+("[^"]+"|[\p{L}\p{N}_-]+)\s*:"#
    );
    let entity_re = re!(r#"^("[^"]+"|[\p{L}\p{N}_-]+)(?:\["[^"]*"\])?\s*(?:::\S+\s*)?\{$"#);
    let style_re = re!(r#"^style\s+("[^"]+"|[^\s,]+)"#);
    let class_re = re!(r"^class\s+(.+)\s+\S+$");
    for r in rows {
        let text = r.text.trim();
        if text == "}" {
            in_body = false;
            continue;
        }
        if in_body {
            continue;
        }
        if let Some(c) = rel_re.captures(text) {
            names.push(Mention::used(unquote(&c[1]), r.row));
            names.push(Mention::used(unquote(&c[2]), r.row));
        } else if let Some(c) = entity_re.captures(text) {
            names.push(Mention::declared(unquote(&c[1]), "", r.row));
            in_body = true;
        } else if let Some(c) = style_re.captures(text) {
            names.push(Mention::used(unquote(&c[1]), r.row));
        } else if let Some(c) = class_re.captures(text) {
            for id in c[1].split(',').map(str::trim) {
                let id = unquote(id);
                if !id.is_empty() {
                    names.push(Mention::used(id, r.row));
                }
            }
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(lines: &[&str]) -> Vec<String> {
        let rows: Vec<Row> = lines
            .iter()
            .enumerate()
            .map(|(row, text)| Row { row, text })
            .collect();
        plantuml_sequence(&rows)
            .into_iter()
            .map(|m| m.name)
            .collect()
    }

    #[test]
    fn a_slant_and_a_note_without_of_name_their_participants() {
        assert_eq!(
            named(&[
                "A ->(10) B : down",
                "C (5)<- D",
                "note left E: hi",
                "note left #red: x"
            ]),
            ["A", "B", "C", "D", "E"]
        );
    }
}
