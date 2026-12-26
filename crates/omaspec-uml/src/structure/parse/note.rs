//! Parsing element, floating, and link notes.

use super::*;

impl Parser {
    /// `note on link : words`, `note right on link #pink` and its words up
    /// to `end note`: a note on the line written last, as PlantUML reads
    /// it; `None` when the note is another.
    pub(super) fn link_note(
        &mut self,
        lines: &[Line],
        at: usize,
        rest: &str,
    ) -> Result<Option<usize>, Declined> {
        let Line { no, text, .. } = lines[at];
        let mut words = rest.split_whitespace();
        let first = words.next().unwrap_or_default().to_ascii_lowercase();
        let (side, after) = match first.as_str() {
            "left" => (Some(Side::Left), keyword(rest, "left")),
            "right" => (Some(Side::Right), keyword(rest, "right")),
            "top" => (Some(Side::Top), keyword(rest, "top")),
            "bottom" => (Some(Side::Bottom), keyword(rest, "bottom")),
            _ => (None, Some(rest)),
        };
        // `link`, or `link:` with its words right after it.
        let Some(after) = after
            .and_then(|after| keyword(after, "on"))
            .and_then(|after| {
                keyword(after, "link").or_else(|| {
                    let (word, rest) = after.split_at_checked(4)?;
                    (word.eq_ignore_ascii_case("link") && rest.starts_with(':')).then_some(rest)
                })
            })
        else {
            return Ok(None);
        };
        let mut after = after.trim_start();
        let mut fill = None;
        if after.starts_with('#') {
            let end = after
                .find(|c: char| c.is_whitespace() || c == ':')
                .unwrap_or(after.len());
            fill = Some(after[..end].to_owned());
            after = after[end..].trim_start();
        }
        let (note, next) = if let Some(words) = after.strip_prefix(':') {
            let words = words.trim();
            let col = lines[at].at + offset_in(text, words);
            let note = Text {
                value: words.to_owned(),
                line: no,
                col: Some(col),
            };
            (note, at + 1)
        } else if after.is_empty() {
            let (body, next) = block_text(lines, at, "note", end_note)?;
            (body, next)
        } else {
            return Err(Declined::at(
                no,
                format!("`note on link {}` is not supported yet", snippet(after)),
            ));
        };
        if note.value.trim().is_empty() {
            return Err(Declined::at(no, "a note needs text"));
        }
        // The line written last, as PlantUML takes it: not one to a note,
        // nor one `together` holds its boxes by.
        let notes: Vec<bool> = self
            .pending
            .iter()
            .map(|item| {
                [&item.from, &item.to].iter().any(|end| {
                    self.find_from(&end.key, Lookup::Line, &item.home, end.shape)
                        .is_some_and(|path| self.node(&path).shape == Shape::Note)
                })
            })
            .collect();
        let Some(line) = self
            .pending
            .iter_mut()
            .zip(notes)
            .rev()
            .find(|(item, to_note)| !to_note && !(item.hidden && item.toward == Some(ACROSS)))
            .map(|(item, _)| item)
        else {
            return Err(Declined::at(no, "`note on link` needs a line before it"));
        };
        if line.hidden {
            return Err(Declined::at(no, "a hidden line takes no note"));
        }
        // A second note on it takes the first one's place, as in PlantUML.
        line.note = Some(super::super::LinkNote {
            side,
            text: note,
            fill,
        });
        // A note without `of` after it is on the box made last still.
        Ok(Some(next))
    }

    pub(super) fn note(&mut self, lines: &[Line], at: usize) -> Result<usize, Declined> {
        let Line {
            no,
            text,
            at: start,
            ..
        } = lines[at];
        if keyword(text, "hnote").is_some() {
            return Err(Declined::at(no, "`hnote` is not supported yet"));
        }
        let rest = keyword(text, "rnote")
            .or_else(|| keyword(text, "note"))
            .unwrap_or(text);
        if let Some(next) = self.link_note(lines, at, rest)? {
            return Ok(next);
        }
        if keyword(rest, "over").is_some() {
            return Err(Declined::at(
                no,
                "a note over several elements is not supported yet",
            ));
        }
        if rest.starts_with('"') {
            let (body, after) = take_quoted(rest, no)?;
            let (key, colors) = note_alias(after, no, &mut self.notes_made)?;
            // Its words stand in the quotes, before its alias.
            let label = Text {
                value: body,
                line: no,
                col: Some(start + offset_in(text, rest) + 1),
            };
            self.insert_note(&key, label, no)?;
            self.color_note(colors, no)?;
            return Ok(at + 1);
        }
        if keyword(rest, "as").is_some() {
            let (key, colors) = note_alias(rest, no, &mut self.notes_made)?;
            let (label, next) = block_text(lines, at, "note", end_note)?;
            self.insert_note(&key, label, no)?;
            self.color_note(colors, no)?;
            return Ok(next);
        }
        if let Some((side, after)) = side_of(rest) {
            // Without `of`, on what was made last (`note left: …`, `#color`,
            // or a block), as PlantUML reads it: an element, or a note.
            let words = after.trim_start();
            if keyword(after, "of").is_none()
                && (words.is_empty() || words.starts_with(':') || words.starts_with('#'))
            {
                let (colors, inline) = if words.starts_with('#') {
                    note_colors(words, no)?
                } else {
                    ("", words.strip_prefix(':').map(str::trim))
                };
                let (_, fill, line_color, more) = if colors.is_empty() {
                    (String::new(), None, None, More::default())
                } else {
                    take_colors(colors, no)?
                };
                if more != More::default() {
                    return Err(Declined::at(
                        no,
                        "a style on a note beyond its colors is not supported yet",
                    ));
                }
                let (target, on) = match &self.recent {
                    Recent::Element(key, _) if key.starts_with(UNNAMED) => {
                        return Err(Declined::at(
                            no,
                            "a note on a box without a name is not supported yet",
                        ));
                    }
                    Recent::Element(key, on) => (key.clone(), on.clone()),
                    Recent::Note => {
                        return Err(Declined::at(no, "a note on a note is not supported yet"));
                    }
                    Recent::Point => {
                        return Err(Declined::at(
                            no,
                            "a note on an association's point is not supported yet",
                        ));
                    }
                    Recent::Nothing => {
                        return Err(Declined::at(no, "a note needs an element before it"));
                    }
                };
                let (body, next) = match inline {
                    Some(text) => (text_at(text, no), at + 1),
                    None => block_text(lines, at, "note", end_note)?,
                };
                self.recent = Recent::Note;
                self.raw_notes.push(RawNote {
                    target,
                    keyed: false,
                    home: self.here(),
                    at: on,
                    side,
                    text: body,
                    line: no,
                    fill,
                    line_color,
                });
                return Ok(next);
            }
            let Some(after) = keyword(after, "of") else {
                return Err(Declined::at(no, "a note needs `of` and an element"));
            };
            let (name, colors, inline) = note_of(after, no)?;
            let (_, fill, line_color, more) = take_colors(colors, no)?;
            if more != More::default() {
                return Err(Declined::at(
                    no,
                    "a style on a note beyond its colors is not supported yet",
                ));
            }
            let written = name.trim();
            let (name, keyed) = match boxed(written) {
                Some(inner) => (inner, true),
                None => (written.trim_matches('"'), false),
            };
            if name.is_empty() {
                return Err(Declined::at(no, "a note needs an element"));
            }
            // PlantUML takes a note on a member as a block only, where a
            // line only a class diagram has makes it one; else it reads a
            // description diagram, the note's words from the first colon.
            if inline.is_some() && !keyed && name.contains("::") && self.find(name).is_none() {
                return Err(match self.class_only {
                    true => Declined::refused(
                        no,
                        format!(
                            "PlantUML takes a note on a member (`{name}`) as a block only, with `end note`"
                        ),
                    ),
                    false => Declined::at(
                        no,
                        format!("a note's words after `::` (`{name}`) are not supported yet"),
                    ),
                });
            }
            if keyed {
                // A circle's form in a class diagram; a box not made by
                // then: PlantUML errors.
                let odd = self.classes && written.starts_with("()");
                let made = self.named.contains(name)
                    || self
                        .find_from(name, Lookup::Key, &self.here(), None)
                        .is_some();
                if odd || !made {
                    return Err(Declined::at(no, format!("`{name}` is not an element")));
                }
            }
            let mention_target = if self.separator.as_deref() != Some("::")
                && !keyed
                && self.find_by(name, Lookup::Key).is_none()
            {
                name.rsplit_once("::").map_or(name, |(element, _)| element)
            } else {
                name
            };
            if !mention_target.starts_with(UNNAMED) {
                let place = self.place();
                self.mentions
                    .push(crate::Mention::used(mention_target, no).within(&place));
            }
            let (body, next) = if let Some(text) = inline {
                (text_at(text, no), at + 1)
            } else {
                block_text(lines, at, "note", end_note)?
            };
            self.recent = Recent::Note;
            self.raw_notes.push(RawNote {
                target: name.to_owned(),
                keyed,
                home: self.here(),
                at: None,
                side,
                text: body,
                line: no,
                fill,
                line_color,
            });
            return Ok(next);
        }
        Err(Declined::at(
            no,
            format!("`{}` is not supported yet", snippet(text)),
        ))
    }

    /// The colors written after a floating note's alias (`as N #pink`), on
    /// the note just made.
    pub(super) fn color_note(&mut self, colors: &str, line: usize) -> Result<(), Declined> {
        if colors.is_empty() {
            return Ok(());
        }
        // One color, or a gradient, and no more: PlantUML refuses the
        // rest.
        if colors.contains([';', ':', ' ']) || colors.starts_with("##") {
            return Err(Declined::refused(
                line,
                format!("`{}` is no note's color", snippet(colors)),
            ));
        }
        let (left, fill, line_color, more) = take_colors(colors, line)?;
        if !left.trim().is_empty() || more != More::default() {
            return Err(Declined::at(
                line,
                format!(
                    "`{}` after a note's name is not supported yet",
                    snippet(colors)
                ),
            ));
        }
        let here = self.here();
        if let Some(note) = self.container_mut(&here).nodes.last_mut() {
            note.fill = fill;
            note.line_color = line_color;
        }
        Ok(())
    }

    pub(super) fn insert_note(
        &mut self,
        key: &str,
        label: Text,
        line: usize,
    ) -> Result<(), Declined> {
        // A box of that name stands already where the note is written:
        // PlantUML refuses it. One of another package is another, where
        // names belong to their packages; else names are the diagram's.
        let here = self.here();
        let taken = if self.namespaced() {
            self.container(&here)
                .nodes
                .iter()
                .any(|node| node.key == key)
        } else {
            self.find_by(key, Lookup::Key).is_some()
        };
        if taken {
            return Err(Declined::refused(
                line,
                format!("`{key}` is an element already, and no note"),
            ));
        }
        self.recent = Recent::Note;
        if !key.starts_with(UNNAMED) {
            let place = self.place();
            self.mentions
                .push(crate::Mention::declared(key, "", line).within(&place));
        }
        let here = self.here();
        let index = self.container(&here).nodes.len();
        self.container_mut(&here).nodes.push(Element {
            key: key.to_owned(),
            label,
            stereotypes: Vec::new(),
            members: Vec::new(),
            shape: Shape::Note,
            fill: None,
            line_color: None,
            thickness: None,
            text_color: None,
            border_dash: None,
            header: None,
            data: None,
            described: false,
            visibility: None,
            hidden_stereotypes: Vec::new(),
            business: false,
            explicit: true,
            composite: false,
            children: Group::default(),
            link: None,
            hidden: false,
            spot: None,
            line,
        });
        let mut path = here;
        path.push(index);
        self.last = Some(path);
        Ok(())
    }
}

pub(super) fn end_note(text: &str) -> bool {
    squeezed_eq(text, "endnote") || squeezed_eq(text, "endrnote")
}

/// A floating note's alias (`as N`), one made where it has none, and the
/// colors after it (`as N #pink`).
pub(super) fn note_alias<'a>(
    after: &'a str,
    line: usize,
    made: &mut usize,
) -> Result<(String, &'a str), Declined> {
    let after = after.trim();
    if after.is_empty() {
        *made += 1;
        return Ok((format!("\u{1}note{made}"), ""));
    }
    let Some(alias) = keyword(after, "as") else {
        return Err(Declined::at(
            line,
            format!("`{}` is not supported yet", snippet(after)),
        ));
    };
    let (alias, colors) = match alias.find(char::is_whitespace) {
        Some(at) => (&alias[..at], alias[at..].trim()),
        None => (alias, ""),
    };
    if alias.is_empty() || alias.starts_with('#') {
        return Err(Declined::at(line, "`as` needs a name"));
    }
    Ok((alias.to_owned(), colors))
}

pub(super) fn side_of(text: &str) -> Option<(Side, &str)> {
    for (word, side) in [
        ("left", Side::Left),
        ("right", Side::Right),
        ("top", Side::Top),
        ("bottom", Side::Bottom),
    ] {
        if let Some(rest) = keyword(text, word) {
            return Some((side, rest));
        }
        // `note left: words`, the colon right after the side.
        if text
            .get(..word.len())
            .is_some_and(|w| w.eq_ignore_ascii_case(word))
            && text[word.len()..].starts_with(':')
        {
            return Some((side, &text[word.len()..]));
        }
    }
    None
}
