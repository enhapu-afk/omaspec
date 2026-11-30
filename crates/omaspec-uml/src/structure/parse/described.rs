//! `component comp1 [`, its words on the lines up to the `]` that closes
//! them, or `cloud c as "this` up to the line that ends with the closing
//! quote: a box that shows those words in place of its name, as PlantUML
//! reads it. The words may start on the first line (`cloud c [this`),
//! those of the closing line before its `]` or `"` are the last (`A.5]`),
//! a blank line among them stays, and none at all is a box without
//! words.

use super::{Declined, Line, Lookup, Open, Parser, SpotKind, Text, declaration};
use crate::common::{closes_description, described_word, open_bracket, snippet};

/// How the words of a described box are written: after the bracket, or
/// the quote, at this byte of its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Opening {
    Bracket(usize),
    Quote(usize),
}

/// Whether `text` declares a box whose words follow, on its line and the
/// lines after it: `node n [`, `cloud c [this`, `file f as "`.
pub(super) fn opening(text: &str) -> Option<Opening> {
    if !described_word(text) {
        return None;
    }
    if let Some(at) = open_bracket(text) {
        return Some(Opening::Bracket(at));
    }
    // One quote alone, after `as`: its words go on below.
    let at = text.find('"')?;
    let alone = text.matches('"').count() == 1;
    let aliased = text[..at]
        .trim_end()
        .strip_suffix("as")
        .is_some_and(|before| before.ends_with(char::is_whitespace));
    (alone && aliased).then_some(Opening::Quote(at))
}

/// `line` with each `\n` in it escaped (`~\n`), so it is written out, not
/// a break; one escaped already stays as it is.
fn written_out(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut escaped = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && !escaped && chars.peek() == Some(&'n') {
            out.push('~');
        }
        escaped = c == '~' && !escaped;
        out.push(c);
    }
    out
}

impl Parser {
    /// The box the line at `at` declares, with its words in brackets or
    /// in quotes, and the index of the line after them.
    pub(super) fn described(
        &mut self,
        lines: &[Line],
        at: usize,
        opening: Opening,
    ) -> Result<usize, Declined> {
        let Line { no, text, .. } = lines[at];
        let later = |what: &str| Declined::at(no, format!("{what} is not supported yet"));
        let (head, first, close) = match opening {
            Opening::Bracket(open) => (text[..open].trim_end(), &text[open + 1..], ']'),
            Opening::Quote(open) => {
                let head = text[..open].trim_end();
                let head = head.strip_suffix("as").unwrap_or(head).trim_end();
                (head, &text[open + 1..], '"')
            }
        };
        // As on a box declared on its line alone.
        if head.contains("<<$") {
            return Err(later("a sprite as a stereotype (`<<$name>>`)"));
        }
        // A plain code for a name (`node n1`), a stereotype before a
        // color, as PlantUML starts such a box: it errors on the others
        // (`node n-1 [`, `actor :User: as "`, `node n #pink <<s>> [`).
        let code = head.split_whitespace().nth(1).unwrap_or_default();
        let plain = !code.is_empty()
            && code
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'));
        let color_first = match (head.find('#'), head.find("<<")) {
            (Some(color), Some(stereotype)) => color < stereotype,
            _ => false,
        };
        if !plain || color_first {
            return Err(later(&format!(
                "`{}` before an element's words over several lines",
                snippet(head)
            )));
        }
        let Some(decl) = declaration(head, no)? else {
            return Err(later(&format!("`{}`", snippet(text))));
        };
        // A plain name, as PlantUML takes one here: no words in quotes
        // and no alias, no link, no body; no class nor interface.
        if decl.key != decl.label
            || head.contains('"')
            || decl.link.is_some()
            || decl.open != Open::None
            || !decl.parents.is_empty()
            || SpotKind::of_shape(decl.shape).is_some()
            || (close == '"' && decl.shape == super::Shape::Lollipop)
        {
            return Err(later(
                "an element with words over several lines and more than a name, a stereotype and a color",
            ));
        }
        // A box that stands already keeps its words in PlantUML.
        if self.named.contains(&decl.key) || self.find_by(&decl.key, Lookup::Key).is_some() {
            return Err(later(&format!(
                "words over several lines for `{}`, which is declared already,",
                decl.key
            )));
        }
        // The line that closes them: it ends with a `]` no `[` on it
        // opens, or with the quote.
        let closes = |line: &str| match close {
            ']' => closes_description(line),
            _ => line.trim_end().ends_with('"'),
        };
        let end = lines[at + 1..]
            .iter()
            .position(|line| closes(line.text))
            .map(|found| at + 1 + found)
            .ok_or_else(|| {
                Declined::at(
                    no,
                    format!("the element's words have no `{close}` to end them"),
                )
            })?;
        let mut words: Vec<&str> = Vec::new();
        let first = first.trim();
        if !first.is_empty() {
            words.push(first);
        }
        for line in &lines[at + 1..end] {
            words.extend(std::iter::repeat_n("", line.blank_before));
            words.push(line.text);
        }
        let last = lines[end];
        words.extend(std::iter::repeat_n("", last.blank_before));
        let before = last.text.trim_end();
        let before = before.strip_suffix(close).unwrap_or(before).trim_end();
        if !before.is_empty() {
            words.push(before);
        }
        // The line its first words stand on.
        let starts = match first.is_empty() {
            true => lines[at + 1].no,
            false => no,
        };
        // Creole's tree (`|_ child`) would be read as a table's rows.
        if words.iter().any(|line| line.trim_start().starts_with("|_")) {
            return Err(later("a tree in an element's words (`|_`)"));
        }
        self.declare(decl)?;
        if let Some(path) = self.last.clone() {
            let node = self.node_mut(&path);
            // A `\n` among them is written out, as PlantUML writes it: the
            // lines are their own.
            let words: Vec<String> = words.iter().map(|line| written_out(line)).collect();
            node.label = Text {
                value: words.join("\n"),
                line: starts,
                col: None,
            };
            node.described = true;
        }
        Ok(end + 1)
    }
}

#[cfg(test)]
mod tests {
    use crate::structure::{Diagram, Element};

    fn read(body: &str) -> Result<Diagram, crate::Declined> {
        let source = format!("@startuml\n{body}\n@enduml\n");
        let (_, lines) = crate::source::body(&source).unwrap();
        super::super::parse(&lines)
    }

    fn element<'a>(diagram: &'a Diagram, key: &str) -> &'a Element {
        diagram
            .root
            .nodes
            .iter()
            .find(|node| node.key == key)
            .unwrap_or_else(|| panic!("no `{key}`"))
    }

    #[test]
    fn words_in_brackets_stand_for_the_name() {
        let d = read(
            "[A]\ncomponent comp1 [\nThis component\nhas a long comment\n\non several lines\n]\n[comp1] --> [A]",
        )
        .unwrap();
        let comp = element(&d, "comp1");
        assert!(comp.described);
        // A blank line among them stays; they start on the line after the
        // bracket (the source's fourth, counted from 0).
        assert_eq!(
            comp.label.value,
            "This component\nhas a long comment\n\non several lines"
        );
        assert_eq!(comp.label.line, 3);
        // The box keeps its name for the lines.
        assert_eq!(d.root.edges.len(), 1);
        // The closing line's words before its `]` are the last; a `]`
        // that a `[` on its line opens closes nothing; no words at all
        // are a box without any.
        let d =
            read("[A]\ncomponent X [\nwith [brackets] inside\nhello]\ncomponent Y [\n]").unwrap();
        assert_eq!(
            element(&d, "X").label.value,
            "with [brackets] inside\nhello"
        );
        let empty = element(&d, "Y");
        assert!(empty.described && empty.label.value.is_empty());
        // A line with a bracket before its last `]` closes nothing, as
        // PlantUML reads it; a `\n` among the words is written out.
        let d = read("[A]\nnode n [\na] b]\n]\nnode m [\none\\ntwo\n]").unwrap();
        assert_eq!(element(&d, "n").label.value, "a] b]");
        assert_eq!(element(&d, "m").label.value, "one~\\ntwo");
        // They make no description diagram: PlantUML reads a class
        // diagram, a class beside them a class, the box drawn in it as
        // in a description diagram.
        let d = read("class A\ncomponent X [\nbody\n]\nB --> C").unwrap();
        assert!(element(&d, "X").described);
        for key in ["A", "B"] {
            assert_eq!(element(&d, key).shape, super::super::Shape::Class, "{key}");
        }
        // Left to PlantUML: a sprite before the bracket, a name of more
        // than a code, a color before the stereotype, as PlantUML errors.
        for source in [
            "component c <<$s>> [\nwords\n]",
            "[A]\nnode n-1 [\nwords\n]",
            "[A]\nactor :User: as \"\nwords\n\"",
            "[A]\nnode n #pink <<s>> [\nwords\n]",
        ] {
            let err = read(source).unwrap_err();
            assert!(!err.refused, "{source}: {err:?}");
        }
        // An escaped `\n` stays as written: `~\n`.
        let d = read("[A]\nrectangle r [\none~\\ntwo\n]").unwrap();
        assert_eq!(element(&d, "r").label.value, "one~\\ntwo");
        // A stereotype and a color before the bracket are the box's.
        let d = read("[A]\ncloud c <<big>> #pink;line:red [\nwords\n]").unwrap();
        let cloud = element(&d, "c");
        assert_eq!(cloud.stereotypes[0].value, "big");
        assert!(cloud.fill.is_some() && cloud.described);
    }

    /// `cloud c1 as "this` up to the line that ends with the quote, and
    /// `cloud c2 [this` with its first words on the bracket's line.
    #[test]
    fn words_in_quotes_and_from_the_first_line() {
        let d = read(
            "node n1\ncloud c1 as \"this\nis\na\ncloud\"\ncloud c2 [this\nis [x] here\n\ncloud]\nc1 -> c2",
        )
        .unwrap();
        let c1 = element(&d, "c1");
        assert!(c1.described);
        assert_eq!(c1.label.value, "this\nis\na\ncloud");
        // Its first words stand on the line that declares it.
        assert_eq!(c1.label.line, 2);
        assert_eq!(element(&d, "c2").label.value, "this\nis [x] here\n\ncloud");
        assert_eq!(d.root.edges.len(), 1);
        // The quote alone on the first and the last line; a quote inside
        // a line closes nothing; a stereotype and a color before `as`.
        let d =
            read("[A]\ndatabase DB1 <<s>> #pink as \"\nline \\\"one\n----\nline two\n\"").unwrap();
        let db = element(&d, "DB1");
        assert_eq!(db.label.value, "line \\\"one\n----\nline two");
        assert_eq!(db.label.line, 3);
        assert!(db.fill.is_some() && db.stereotypes[0].value == "s");
        // No sequence diagram writes a participant so: a database alone
        // with such words is a deployment diagram's.
        let source = "@startuml\ndatabase DB1 as \"\nYou can\n====\n..My title..\n\"\n@enduml\n";
        let (_, lines) = crate::source::body(source).unwrap();
        assert!(super::super::is_structure(&crate::common::deciding(&lines)));
    }

    #[test]
    fn what_plantuml_reads_otherwise_is_left_to_it() {
        for body in [
            // Words in quotes, an alias, a link: PlantUML errors or takes
            // them otherwise.
            "[A]\ncomponent \"Quoted\" as q [\nbody\n]",
            "[A]\ncomponent X as \"Alias\" [\nbody\n]",
            "[A]\ncomponent X [[http://example.com]] [\nbody\n]",
            // A box that stands already keeps its words, and one
            // declared again takes its name.
            "[A]\ncomponent X\ncomponent X [\nbody\n]",
            "[A]\ncomponent X [\nbody\n]\ncomponent X",
            // More after the closing quote; words in quotes before `as`;
            // a class, an interface, a circle; a body.
            "[A]\nrectangle r as \"\na\nb\n\" #pink",
            "[A]\nrectangle r as \"\na\nb\n\" as x",
            "[A]\ncomponent \"multi\nline\" as c",
            "[A]\ncloud \"c 1\" as \"this\nis\"",
            "[A]\ninterface i as \"a\nb\"",
            "[A]\n() j as \"c\nd\"",
            "[A]\npackage p as \"a\nb\" {\n [X]\n}",
            // No `]`; a tree.
            "[A]\ncomponent X [\nbody",
            "[A]\ncomponent X [\nLevel 1\n|_ Level 2\n]",
        ] {
            let err = read(body).unwrap_err();
            assert!(!err.refused, "{body}: {err:?}");
        }
    }
}
