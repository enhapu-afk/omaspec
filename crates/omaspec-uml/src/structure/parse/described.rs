//! `component comp1 [`, its words on the lines up to the `]` that closes
//! them: a box that shows those words in place of its name, as PlantUML
//! reads it. The words of the closing line before its `]` are its last
//! (`A.5]`), a blank line among them stays, and none at all is a box
//! without words.

use super::{Declined, Line, Lookup, Open, Parser, Text, declaration};
use crate::common::{closes_description, snippet};

impl Parser {
    /// The box the line at `at` declares, with its words in brackets, and
    /// the index of the line after them.
    pub(super) fn described(&mut self, lines: &[Line], at: usize) -> Result<usize, Declined> {
        let Line { no, text, .. } = lines[at];
        let later = |what: &str| Declined::at(no, format!("{what} is not supported yet"));
        // A description diagram's: PlantUML's class diagram reads none.
        if self.classes {
            return Err(later(
                "an element's words in brackets (`name [ … ]`) in a class diagram",
            ));
        }
        let head = text.trim_end().trim_end_matches('[').trim_end();
        let Some(decl) = declaration(head, no)? else {
            return Err(later(&format!("`{}`", snippet(text))));
        };
        // A plain name, as PlantUML takes one here: no words in quotes
        // and no alias, no link, no body.
        if decl.key != decl.label
            || head.contains('"')
            || decl.link.is_some()
            || decl.open != Open::None
            || !decl.parents.is_empty()
        {
            return Err(later(
                "an element with words in brackets and more than a name, a stereotype and a color",
            ));
        }
        // A box that stands already keeps its words in PlantUML.
        if self.named.contains(&decl.key) || self.find_by(&decl.key, Lookup::Key).is_some() {
            return Err(later(&format!(
                "words in brackets for `{}`, which is declared already,",
                decl.key
            )));
        }
        let end = lines[at + 1..]
            .iter()
            .position(|line| closes_description(line.text))
            .map(|found| at + 1 + found)
            .ok_or_else(|| Declined::at(no, "the element's `[` has no `]` to end it"))?;
        let mut words: Vec<&str> = Vec::new();
        for line in &lines[at + 1..end] {
            words.extend(std::iter::repeat_n("", line.blank_before));
            words.push(line.text);
        }
        let last = lines[end];
        words.extend(std::iter::repeat_n("", last.blank_before));
        let before = last.text.trim_end();
        let before = before.strip_suffix(']').unwrap_or(before).trim_end();
        if !before.is_empty() {
            words.push(before);
        }
        // Creole's tree (`|_ child`) would be read as a table's rows.
        if words.iter().any(|line| line.trim_start().starts_with("|_")) {
            return Err(later("a tree in an element's words (`|_`)"));
        }
        self.declare(decl)?;
        if let Some(path) = self.last.clone() {
            let node = self.node_mut(&path);
            node.label = Text {
                value: words.join("\n"),
                line: lines[at + 1].no,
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
        // Beside a class too: PlantUML reads a description diagram.
        let d = read("class A\ncomponent X [\nbody\n]").unwrap();
        assert!(element(&d, "X").described);
        // A stereotype and a color before the bracket are the box's.
        let d = read("[A]\ncloud c <<big>> #pink;line:red [\nwords\n]").unwrap();
        let cloud = element(&d, "c");
        assert_eq!(cloud.stereotypes[0].value, "big");
        assert!(cloud.fill.is_some() && cloud.described);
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
            // No `]`; a tree.
            "[A]\ncomponent X [\nbody",
            "[A]\ncomponent X [\nLevel 1\n|_ Level 2\n]",
        ] {
            let err = read(body).unwrap_err();
            assert!(!err.refused, "{body}: {err:?}");
        }
    }
}
