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
        } else if let Some(c) = re!(r#"(?i)^(?:activate|deactivate|destroy)\s+("[^"]+"|\S+)"#).captures(r.text) {
            names.push(Mention::used(unquote(&c[1]), r.row));
        } else if let Some(c) = re!(r#"(?i)^[hr]?note\s+(?:over|left\s+of|right\s+of|left|right)\s+([\p{L}\p{N}_."][^:]*)"#)
            .captures(r.text)
            .or_else(|| re!(r"(?i)^ref\s+over\s+([^:]+)").captures(r.text))
        {
            names.extend(c[1].split(',').map(|k| Mention::used(unquote(k), r.row)));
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
/// its line: `declaration` and `transition` are the two lines of its
/// language that name one.
pub(super) fn states(rows: &[Row], transition: &Regex, declaration: &Regex) -> Vec<Mention> {
    let mut names = Vec::new();
    let mut place: Vec<(String, usize)> = Vec::new();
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
        if let Some(c) = declaration.captures(text) {
            names.push(Mention::declared(&c[1], "", r.row).within(&place));
            if text.ends_with('{') {
                place.push((c[1].to_owned(), 0));
            }
        } else if let Some(c) = transition.captures(text) {
            for end in [&c[1], &c[2]] {
                names.push(Mention::used(unquote(end), r.row).within(&place));
            }
        }
    }
    names
}

/// Elements of a PlantUML structure diagram when the native engine declines it.
pub(super) fn plantuml_structure(rows: &[Row]) -> Vec<Mention> {
    let mut names = Vec::new();
    let decl_re = re!(
        r#"(?i)^(?:[-+#~])?(?:abstract\s+class|abstract|annotation|interface|dataclass|exception|metaclass|protocol|component|namespace|rectangle|artifact|database|usecase/|usecase|storage|hexagon|collections|process|action|label|boundary|control|actor/|actor|package|folder|object|struct|record|stereotype|class|cloud|frame|person|queue|agent|stack|node|entity|enum|card|file|portout|portin|port|circle|diamond|archimate|json|map)\s+(.+)$"#
    );
    let alias_re = re!(r#"(?i)\bas\s+(?:"([^"]+)"|([^\s"<#{]+))"#);
    let first_re = re!(r#"^(?:"([^"]+)"|\[([^\]]+)\]|\(([^)]+)\)|:([^:]+):|([^\s"<#{:,]+))"#);
    let bare_re = re!(
        r#"^(?:\[([^\]]+)\]|\(([^)]+)\)|:([^:]+):)(?:\s+as\s+([^\s"<#{]+))?\s*(?:<<.*>>|\s*#\S+|\s*\{)?\s*$"#
    );
    let note_as_re = re!(r#"(?i)^r?note\s+(?:"[^"]*"\s+)?as\s+([^\s#]+)"#);
    let note_of_re = re!(
        r#"(?i)^r?note\s+(?:left|right|top|bottom)\s+of\s+("[^"]+"|\[[^\]]+\]|\([^)]+\)|:[^:]+:|[^\s:#]+)"#
    );
    let arrow_re = re!(
        r#"^("[^"]+"|\[[^\]]+\]|\([^)]+\)|:[^:]+:|[\p{L}\p{N}_.:$]+)\s*(?:"[^"]*"\s+)?(?:<\|--|<\|-|\*--|o--|<--|<-\.\.|<\.\.|--\|>|-\|>|--\*|--o|-->|->|\.\.>|\.>|---|--|\.\.|-+(?:\[[^\]]*\])?(?:up|down|left|right|u|d|l|r)?-+>|<-+(?:\[[^\]]*\])?(?:up|down|left|right|u|d|l|r)?-+)\s*(?:"[^"]*"\s+)?("[^"]+"|\[[^\]]+\]|\([^)]+\)|:[^:]+:|[\p{L}\p{N}_.:$]+)"#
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
    for r in rows {
        let text = r.text.trim();
        if let Some(c) = note_as_re.captures(text) {
            names.push(Mention::declared(&c[1], "", r.row));
        } else if let Some(c) = note_of_re.captures(text) {
            let target = unwrap(&c[1]);
            if !target.is_empty() {
                names.push(Mention::used(&target, r.row));
            }
        } else if let Some(c) = decl_re.captures(text) {
            let rest = c[1].trim();
            let shown = first_re
                .captures(rest)
                .and_then(|m| (1..=5).find_map(|i| m.get(i)).map(|m| m.as_str()))
                .unwrap_or("");
            let key = alias_re
                .captures(rest)
                .and_then(|m| m.get(1).or_else(|| m.get(2)).map(|m| m.as_str()))
                .unwrap_or(shown);
            if !key.is_empty() {
                names.push(Mention::declared(key, shown, r.row));
            }
        } else if let Some(c) = arrow_re.captures(text) {
            let from = unwrap(&c[1]);
            let to = unwrap(&c[2]);
            if !from.is_empty() {
                names.push(Mention::used(&from, r.row));
            }
            if !to.is_empty() {
                names.push(Mention::used(&to, r.row));
            }
        } else if let Some(c) = bare_re.captures(text) {
            let inner = (1..=3)
                .find_map(|i| c.get(i))
                .map(|m| m.as_str())
                .unwrap_or("");
            let key = c.get(4).map_or(inner, |m| m.as_str());
            if !key.is_empty() {
                names.push(Mention::declared(key, inner, r.row));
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
