//! Text: the part of PlantUML's Creole markup the engine draws, and widths
//! from built-in font metrics, so no font file is read.
//!
//! Markup it draws: `\n`, `<b>`, `<i>`, `<u>`, `<s>`, `<color:…>`,
//! `<size:…>`, `<font color=… size=…>`, `<font:face>`, `<back:…>`, lines
//! in a color of their own (`<u:red>`, `<s:red>`), wavy underlines
//! (`~~waved~~`, `<w>`, `<w:red>`), `<U+221E>`, `**bold**`, `//italic//`,
//! `__underline__`, `--strike--`, `""mono""`, `~` to escape, headings
//! (`= Big`, `== Smaller`, `===`, `====`), rules across the text's box
//! (`----`, `====`, `____`, `....`, with words in their middle as
//! `--title--`), lists, Creole tables (`|= a |= b |` over `| 1 | 2 |`),
//! links (`[[url]]`, `[[url label]]`, `[[url{tooltip} label]]`),
//! underlined in the text's color, and icons (`<&heart>`, `<$sprite>`,
//! [`crate::icons`]), and pictures (`<img:logo.png>`,
//! [`crate::icons::raster`]). Markup it knows but does not draw (`<sub>`,
//! `<sup>`, `<code>`, `<math>`, …) is an error naming it; anything else
//! that looks like a tag is shown as written, as PlantUML does. A value of
//! data and Mermaid's words read less of it ([`as_data`], [`as_mermaid`]).

use crate::color::{self, Color};
pub use crate::icons::{Icon, Picture};
use crate::metrics;

mod emoji;
pub use emoji::emoji;

mod creole;
#[cfg(test)]
mod tests;

pub use creole::creole_link;
use creole::{
    TOGGLES, heading, heading_style, inline, is_table_line, list_item, rule, ruled, table_rows,
};
/// The font family of the whole diagram, by its metrics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// Inter, the face shipped with the program ([`crate::FACE`]), which a
    /// diagram is set in unless it names another.
    Inter,
    /// Any other sans-serif, as wide as Arial.
    Sans,
    Serif,
    Mono,
}

impl Family {
    /// The family whose metrics fit the font `name` best. `name` may be a
    /// CSS font list (`Inter, "Segoe UI", sans-serif`): the first name that
    /// tells a family decides, as the first one installed draws, and a name
    /// that tells none passes on to the next. Sans when none does: a face
    /// nobody knows is drawn by the viewer's own sans-serif.
    pub fn of(name: &str) -> Family {
        name.split(',')
            .find_map(|one| Family::named(one.trim().trim_matches(['"', '\''])))
            .unwrap_or(Family::Sans)
    }

    fn named(name: &str) -> Option<Family> {
        let n = name.to_ascii_lowercase();
        let word = |words: &[&str]| {
            n.split(|c: char| !c.is_ascii_alphanumeric())
                .any(|w| words.contains(&w))
        };
        if n == "inter" {
            Some(Family::Inter)
        } else if n.contains("mono") || n.contains("courier") || n.contains("consol") {
            Some(Family::Mono)
        } else if (n.contains("serif") && !n.contains("sans")) || word(&["times", "georgia"]) {
            Some(Family::Serif)
        } else if n.contains("sans")
            || word(&[
                "arial",
                "helvetica",
                "verdana",
                "trebuchet",
                "segoe",
                "inter",
                "system",
            ])
        {
            Some(Family::Sans)
        } else if word(&["menlo", "monaco"]) {
            Some(Family::Mono)
        } else {
            None
        }
    }
}

/// A face words are set in apart from the diagram's: the family whose
/// metrics measure them, and, where it has a name of its own, its place
/// in the picture's list of faces ([`crate::svg::Canvas::faces`]), which
/// writes the name for those words alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Face {
    pub family: Family,
    pub name: Option<u8>,
}

impl Face {
    /// The face `name` (`Impact`, `Courier`), the `at`-th of the
    /// picture's list.
    pub fn named(name: &str, at: u8) -> Face {
        Face {
            family: Family::of(name),
            name: Some(at),
        }
    }
}

/// The names of the faces a skin gives its elements (`ParticipantFontName
/// Impact`), each once, in the order given: a [`Face`] holds its place
/// here, which the picture's list of faces takes
/// ([`crate::svg::Canvas::faces`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Faces(pub Vec<String>);

impl Faces {
    /// The face `name`, taken into the list if it is new. `None` for a
    /// name no SVG can carry, or one past the 256 the list holds.
    pub fn face(&mut self, name: &str) -> Option<Face> {
        let name = name.trim().trim_matches('"').trim();
        if name.is_empty() || name.contains(['<', '>', '"', '&']) {
            return None;
        }
        let at = match self.0.iter().position(|n| n == name) {
            Some(at) => at,
            None => {
                self.0.push(name.to_owned());
                self.0.len() - 1
            }
        };
        u8::try_from(at).ok().map(|at| Face::named(name, at))
    }
}

/// How an element's text starts out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Font {
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub color: Color,
    /// A face of its own (`ParticipantFontName`); the diagram's for
    /// `None`.
    pub face: Option<Face>,
}

impl Font {
    pub fn new(size: f32, color: Color) -> Font {
        Font {
            size,
            bold: false,
            italic: false,
            color,
            face: None,
        }
    }

    pub fn bold(self) -> Font {
        Font { bold: true, ..self }
    }

    pub fn italic(self) -> Font {
        Font {
            italic: true,
            ..self
        }
    }
}

/// Vertical placement of a run (`<sub>`, `<sup>`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Script {
    #[default]
    Normal,
    Sub,
    Sup,
}

/// The style of one piece of a line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub mono: bool,
    pub script: Script,
    pub color: Color,
    /// A wavy line under the words (`~~waved~~`, `<w>`).
    pub wave: bool,
    /// The color of the lines under and through the words where they
    /// have one of their own (`<u:red>`, `<s:green>`, `<w:#f0f>`).
    pub lines: Option<Color>,
    /// The color behind the words (`<back:yellow>`).
    pub back: Option<Color>,
    /// The face the words are set in where it is not the diagram's: an
    /// element's own (`ParticipantFontName`), or one they name
    /// (`<font:courier>`), by the family whose metrics fit it.
    pub face: Option<Face>,
}

impl From<Font> for Style {
    fn from(font: Font) -> Style {
        Style {
            size: font.size,
            bold: font.bold,
            italic: font.italic,
            underline: false,
            strike: false,
            mono: false,
            script: Script::Normal,
            color: font.color,
            wave: false,
            lines: None,
            back: None,
            face: font.face,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub text: String,
    pub style: Style,
    pub width: f32,
    /// Where a click on it leads, from `[[…]]`.
    pub link: Option<Link>,
    /// An icon in place of words (`<&heart>`); its text is empty.
    pub icon: Option<Icon>,
}

/// A link in the text, as written: the sanitizer decides which addresses
/// a picture keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub url: String,
    /// Shown when the pointer rests on it.
    pub tooltip: Option<String>,
}

/// A piece of a line before it is measured.
struct Piece {
    text: String,
    style: Style,
    link: Option<Link>,
    icon: Option<Icon>,
}

/// Space on the left and the right of a Creole table cell.
pub(crate) const TABLE_PAD: f32 = 4.0;

/// One cell of a Creole table row. `left` is the column's left edge inside
/// the row; `width` includes the padding on both sides.
#[derive(Debug, Clone, PartialEq)]
pub struct TableCell {
    pub left: f32,
    pub width: f32,
    /// The cell's lines, top aligned. None of them is itself a table.
    pub lines: Vec<Line>,
}

/// A row of a Creole table. Every row of one table has the same width, and
/// the first has `top`, so the grid's shared edges are drawn once.
#[derive(Debug, Clone, PartialEq)]
pub struct TableRow {
    pub cells: Vec<TableCell>,
    /// The grid, in the text's color.
    pub color: Color,
    pub top: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub runs: Vec<Run>,
    pub width: f32,
    pub height: f32,
    /// From the line's top to its baseline.
    pub ascent: f32,
    /// Set on a table row; the words then live in the cells.
    pub table: Option<TableRow>,
    /// An item of a list: it starts at the left edge of its block, also
    /// where the block's other lines are centered or stand at the right.
    pub flush: bool,
    /// How many lines of the source it stands for: one, or those of a
    /// diagram inside the text with its `{{` and `}}`.
    pub rows: usize,
    /// A rule across the box the text is written in, in this color; its
    /// runs, if any, are the words in its middle (`--title--`).
    pub rule: Option<(Rule, Color)>,
}

/// A Creole rule: a line across the box the text is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// `----`
    Single,
    /// `====`
    Double,
    /// `____`
    Strong,
    /// `....`
    Dotted,
}

impl Rule {
    /// How tall a rule without words is.
    pub fn height(self) -> f32 {
        match self {
            Rule::Single | Rule::Dotted => 4.0,
            Rule::Double | Rule::Strong => 8.0,
        }
    }
}

/// Lines of text, measured.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub lines: Vec<Line>,
    pub width: f32,
    pub height: f32,
    /// Where one line of the source alone writes these words, where the
    /// drawer says so ([`Block::written_on`], [`Block::written_at`]): an
    /// action, a label, a note. Drawn, they are tied to it
    /// ([`crate::svg::Canvas::tie`]). None for a name many lines mention.
    pub written: Option<Written>,
}

/// Where one line of the source alone writes words that are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    /// The zero-based line.
    pub line: usize,
    /// The byte on it where the words start, where the drawer knows it:
    /// words written amid others (a line's label between its ends, a
    /// multiplicity). Words without it close their line, as a message
    /// does after its colon: they are the last such words there.
    pub col: Option<usize>,
}

impl Block {
    pub fn empty() -> Block {
        Block {
            lines: Vec::new(),
            width: 0.0,
            height: 0.0,
            written: None,
        }
    }

    /// These words as the ones the zero-based `line` alone writes, the
    /// last such words on it.
    pub fn written_on(mut self, line: usize) -> Block {
        self.written = Some(Written { line, col: None });
        self
    }

    /// These words as the ones the zero-based `line` alone writes, from
    /// its byte `col` on, where that is known.
    pub fn written_at(mut self, line: usize, col: Option<usize>) -> Block {
        self.written = Some(Written { line, col });
        self
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

/// Line height and ascent as shares of the font size (Java's metrics for
/// the logical sans-serif font, which PlantUML's spacing is made for).
const LINE: f32 = 1.164;
const ASCENT: f32 = 0.928;

/// `words` broken into lines no wider than `width`, at its spaces. A
/// word wider than that stands on a line of its own; a link (`[[…]]`) is
/// one word. Markup open where a line breaks (`**bold words**`, `<b>`,
/// `<color:red>`) is closed at the end of that line and opened again at
/// the start of the next, so each line reads as its words do.
pub(crate) fn wrapped(
    words: &str,
    font: Font,
    family: Family,
    width: f32,
) -> Result<Block, String> {
    let raw_lines: Vec<&str> = words.split('\n').collect();
    let mut out_lines: Vec<Line> = Vec::new();
    let reading = READING.get();
    let creole = reading == Reading::PlantUml;
    let mut at = 0;
    while at < raw_lines.len() {
        let raw = raw_lines[at];
        // Pass through fenced `<code>...</code>` and embedded `{{...}}` blocks untouched.
        if creole && raw.trim().eq_ignore_ascii_case("<code>") {
            let mut end = at + 1;
            while end < raw_lines.len() && !raw_lines[end].trim().eq_ignore_ascii_case("</code>") {
                end += 1;
            }
            let slice_end = (end + 1).min(raw_lines.len());
            out_lines.extend(block(&raw_lines[at..slice_end].join("\n"), font, family)?.lines);
            at = slice_end;
            continue;
        }
        if let Some(_kind) = crate::embedded::opens(raw)
            && let Some(rel_end) = crate::embedded::closes(&raw_lines[at + 1..])
        {
            let slice_end = at + 2 + rel_end;
            out_lines.extend(block(&raw_lines[at..slice_end].join("\n"), font, family)?.lines);
            at = slice_end;
            continue;
        }
        // Pass through Creole tables as a whole block.
        if is_table_line(raw) {
            let mut end = at + 1;
            while end < raw_lines.len() && is_table_line(raw_lines[end]) {
                end += 1;
            }
            out_lines.extend(block(&raw_lines[at..end].join("\n"), font, family)?.lines);
            at = end;
            continue;
        }
        // Split literal `\n` escapes within the source line; keep `rows` summed to 1
        // for the whole source line so `Tied::span` matches source lines.
        let pieces = split_lines(raw);
        let several = raw_lines.len() > 1 || pieces.len() > 1;
        let mut first_visual = true;
        for paragraph in pieces {
            // Preserve Creole block lines (headings, rules, lists) verbatim.
            let is_block_line = creole
                && (heading(paragraph).is_some()
                    || rule(paragraph, several).is_some()
                    || list_item(paragraph).is_some());
            if is_block_line {
                let mut b = block(paragraph, font, family)?;
                for line in &mut b.lines {
                    if !first_visual {
                        line.rows = 0;
                    }
                    first_visual = false;
                }
                out_lines.extend(b.lines);
                continue;
            }
            let mut wrapped_lines: Vec<String> = Vec::new();
            let mut carried: Vec<String> = Vec::new();
            let mut line = String::new();
            let tokens = wrap_words(paragraph);
            for (idx, word) in tokens.iter().enumerate() {
                let longer = if line.is_empty() {
                    word.clone()
                } else {
                    format!("{line} {word}")
                };
                let past = tokens[idx + 1..].join(" ");
                if !line.is_empty()
                    && block(&with_markup(&carried, &longer, &past), font, family)?.width > width
                {
                    let after = tokens[idx..].join(" ");
                    wrapped_lines.push(with_markup(&carried, &line, &after));
                    carried = open_after(carried, &line, &after);
                    line = word.clone();
                } else {
                    line = longer;
                }
            }
            wrapped_lines.push(with_markup(&carried, &line, ""));
            let mut b = block(&wrapped_lines.join("\n"), font, family)?;
            for line in &mut b.lines {
                if !first_visual {
                    line.rows = 0;
                }
                first_visual = false;
            }
            out_lines.extend(b.lines);
        }
        at += 1;
    }
    Ok(stack(out_lines))
}

/// The words of `text` at its spaces, keeping links (`[[…]]`) and tags
/// (`<font color=red size=12>`, `<span style="…">`) intact as one token.
fn wrap_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut link = false;
    let mut tag = false;
    let mut tag_quote: Option<char> = None;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if !link && !tag && rest.starts_with("[[") {
            link = true;
        } else if link && rest.starts_with("]]") {
            link = false;
            word.push_str("]]");
            rest = &rest[2..];
            continue;
        } else if !link && !tag && c == '<' && rest[1..].contains('>') {
            // Keep `<tag attr=val>` intact only when it looks like markup
            // (`<letter`, `</letter`, `<&`, `<$`, `<:`), not `a < b > c`.
            let after = rest[1..].chars().next();
            if after
                .is_some_and(|ch| ch.is_ascii_alphabetic() || matches!(ch, '/' | '&' | '$' | ':'))
            {
                tag = true;
                tag_quote = None;
            }
        } else if tag {
            match (tag_quote, c) {
                (Some(q), ch) if ch == q => tag_quote = None,
                (Some(_), _) => {}
                (None, '"' | '\'') => tag_quote = Some(c),
                (None, '>') => tag = false,
                _ => {}
            }
        }
        if c.is_whitespace() && !link && !tag {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
        } else {
            word.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// `line` with the markup `carried` from the line before opened in front
/// of it, and what is open at its end closed after it; `after` is what
/// follows it in its paragraph.
fn with_markup(carried: &[String], line: &str, after: &str) -> String {
    let mut out: String = carried.concat();
    out.push_str(line);
    for open in open_after(carried.to_vec(), line, after).iter().rev() {
        match open.strip_prefix('<') {
            Some(tag) => {
                let name: String = tag
                    .chars()
                    .take_while(|c| c.is_ascii_alphabetic())
                    .collect();
                out.push_str(&format!("</{name}>"));
            }
            None => out.push_str(open),
        }
    }
    out
}

/// The markup open after `text`, with `open` open before it: the
/// toggles (`**`, `//`, …) and the tags the text draws (`<b>`,
/// `<color:red>`), in the order they opened. A link's insides and an
/// escaped mark (`~**`) open nothing.
fn open_after(mut open: Vec<String>, text: &str, after: &str) -> Vec<String> {
    const TAGS: [&str; 15] = [
        "b", "i", "u", "s", "strike", "color", "size", "font", "back", "w", "sub", "sup", "code",
        "plain", "span",
    ];
    let mut pos = 0usize;
    while pos < text.len() {
        let rest = &text[pos..];
        let c = rest.chars().next().unwrap();
        // `~~waved~~` opens and closes as a toggle does, where a `~~`
        // closes it later in its paragraph.
        if rest.starts_with("~~") && READING.get() != Reading::Mermaid {
            let at = open.iter().rposition(|o| o == "~~");
            if let Some(at) = at {
                open.remove(at);
                pos += 2;
                continue;
            }
            if rest[2..].contains("~~") || after.contains("~~") {
                open.push("~~".to_owned());
                pos += 2;
                continue;
            }
        }
        if c == '~' {
            pos += 1;
            if let Some(next) = text[pos..].chars().next() {
                pos += next.len_utf8();
            }
            continue;
        }
        if rest.starts_with("[[") {
            pos = rest.find("]]").map_or(text.len(), |end| pos + end + 2);
            continue;
        }
        if let Some((mark, _)) = TOGGLES.iter().find(|(mark, _)| rest.starts_with(mark)) {
            let is_url_slashes = *mark == "//" && text[..pos].ends_with(':');
            if !is_url_slashes {
                match open.iter().rposition(|o| o == mark) {
                    Some(at) => {
                        open.remove(at);
                        pos += mark.len();
                        continue;
                    }
                    None if rest[mark.len()..].contains(mark) || after.contains(mark) => {
                        open.push((*mark).to_owned());
                        pos += mark.len();
                        continue;
                    }
                    None => {}
                }
            }
        }
        if c == '<'
            && let Some(end) = rest.find('>')
        {
            let tag = &rest[1..end];
            let closing = tag.strip_prefix('/');
            let name: String = closing
                .unwrap_or(tag)
                .chars()
                .take_while(|c| c.is_ascii_alphabetic())
                .collect::<String>()
                .to_ascii_lowercase();
            let mermaid_small = READING.get() == Reading::Mermaid
                && closing.unwrap_or(tag).trim().eq_ignore_ascii_case("small");
            if TAGS.contains(&name.as_str()) || mermaid_small {
                match closing {
                    Some(_) => {
                        let opened = |o: &String| {
                            o.strip_prefix('<').is_some_and(|t| {
                                let opened: String =
                                    t.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
                                opened.eq_ignore_ascii_case(&name)
                            })
                        };
                        if let Some(at) = open.iter().rposition(opened) {
                            open.remove(at);
                        }
                    }
                    None => open.push(rest[..=end].to_owned()),
                }
            }
            pos += end + 1;
            continue;
        }
        pos += c.len_utf8();
    }
    open
}

/// `text` in `font`, measured. `\n` and real line breaks start new lines.
/// Consecutive lines that start with `|` are one Creole table. A diagram
/// between a line `{{` and a line `}}` is a picture on a line of its own
/// ([`crate::embedded`]), where the engine draws it.
pub fn block(text: &str, font: Font, family: Family) -> Result<Block, String> {
    let mut lines = Vec::new();
    let mut rows: Vec<&str> = Vec::new();
    let flush = |lines: &mut Vec<Line>, rows: &mut Vec<&str>| -> Result<(), String> {
        if !rows.is_empty() {
            lines.extend(table_rows(rows, font, family)?);
            rows.clear();
        }
        Ok(())
    };
    // How far a numbered list has counted, by its depth.
    let mut counts: Vec<u32> = Vec::new();
    // Two or three marks are a rule only among other lines, as PlantUML
    // reads them: a message of `--` is words.
    let several = text.contains('\n') || find_newline_escape(text).is_some();
    let all: Vec<&str> = text.split('\n').collect();
    let mut skip = 0;
    let mut in_code = false;
    for (at, &line) in all.iter().enumerate() {
        if skip > 0 {
            skip -= 1;
            continue;
        }
        let trimmed = line.trim();
        if READING.get() == Reading::PlantUml {
            if !in_code && trimmed.eq_ignore_ascii_case("<code>") {
                flush(&mut lines, &mut rows)?;
                counts.clear();
                in_code = true;
                continue;
            }
            if in_code {
                if trimmed.eq_ignore_ascii_case("</code>") {
                    in_code = false;
                    continue;
                }
                let mut mono = Style::from(font);
                mono.mono = true;
                lines.push(line_of(
                    vec![Piece {
                        text: line.to_owned(),
                        style: mono,
                        link: None,
                        icon: None,
                    }],
                    font.size,
                    family,
                ));
                continue;
            }
        }
        if let Some(kind) = crate::embedded::opens(line)
            && let Some(end) = crate::embedded::closes(&all[at + 1..])
            && let Some(diagram) = crate::embedded::picture(kind, &all[at + 1..at + 1 + end])
        {
            flush(&mut lines, &mut rows)?;
            counts.clear();
            let icon = Icon {
                width: diagram.width,
                height: diagram.height,
                color: None,
                picture: Picture::Diagram(diagram),
            };
            let mut picture = line_of(
                vec![Piece {
                    text: String::new(),
                    style: Style::from(font),
                    link: None,
                    icon: Some(icon),
                }],
                font.size,
                family,
            );
            // The lines of the diagram, and its `{{` and `}}`.
            picture.rows = end + 2;
            lines.push(picture);
            skip = end + 1;
            continue;
        }
        if is_table_line(line) {
            rows.push(line);
        } else {
            flush(&mut lines, &mut rows)?;
            let reading = READING.get();
            let creole = reading == Reading::PlantUml;
            for piece in split_lines(line) {
                if is_hr_line(piece) && reading == Reading::Mermaid {
                    counts.clear();
                    lines.push(ruled(Rule::Single, "", font, family)?);
                    continue;
                }
                if let Some((rule, title)) = rule(piece, several).filter(|_| creole) {
                    counts.clear();
                    lines.push(ruled(rule, title, font, family)?);
                    continue;
                }
                if let Some((level, words)) = heading(piece).filter(|_| creole) {
                    counts.clear();
                    lines.push(line_of(
                        inline(words, heading_style(level, font))?,
                        font.size,
                        family,
                    ));
                    continue;
                }
                let item = list_item(piece).filter(|_| reading != Reading::Data);
                let Some((depth, numbered, words)) = item else {
                    counts.clear();
                    lines.push(line_of(
                        inline(piece, Style::from(font))?,
                        font.size,
                        family,
                    ));
                    continue;
                };
                counts.resize(depth, 0);
                let mark = if numbered {
                    counts[depth - 1] += 1;
                    format!("{}. ", counts[depth - 1])
                } else {
                    "\u{2022}  ".to_owned()
                };
                let mut pieces = vec![Piece {
                    text: format!("{}{mark}", "    ".repeat(depth - 1)),
                    style: Style::from(font),
                    link: None,
                    icon: None,
                }];
                pieces.extend(inline(words, Style::from(font))?);
                let mut item = line_of(pieces, font.size, family);
                item.flush = true;
                lines.push(item);
            }
        }
    }
    flush(&mut lines, &mut rows)?;
    Ok(stack(lines))
}

/// Whether `piece` is a standalone HTML horizontal-rule tag (`<hr>`, `<hr/>`,
/// `<hr />`, case-insensitively), used by Mermaid state labels (REQ-233).
fn is_hr_line(piece: &str) -> bool {
    let t = piece.trim();
    let Some(inner) = t.strip_prefix('<').and_then(|s| s.strip_suffix('>')) else {
        return false;
    };
    let inner = inner.trim().trim_end_matches('/').trim();
    inner.eq_ignore_ascii_case("hr")
}

/// How the words drawn are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reading {
    /// As PlantUML reads a diagram's words: all of Creole.
    PlantUml,
    /// As PlantUML reads a value of data ([`as_data`]).
    Data,
    /// As Mermaid writes them ([`as_mermaid`]).
    Mermaid,
}

thread_local! {
    static READING: std::cell::Cell<Reading> = const { std::cell::Cell::new(Reading::PlantUml) };
}

/// Runs `draw` with the words read as `reading` says, and as before after.
fn read_as<T>(reading: Reading, draw: impl FnOnce() -> T) -> T {
    struct Restore(Reading);
    impl Drop for Restore {
        fn drop(&mut self) {
            READING.set(self.0);
        }
    }
    let _restore = Restore(READING.replace(reading));
    draw()
}

/// Runs `draw` with words read as Mermaid writes them. Creole's rules and
/// headings are PlantUML's alone: a line of `----` or `= Title` is drawn
/// as it stands. The markup only PlantUML draws (`~~waved~~`, `<font>`,
/// `<back>`, `<w>`, `<U+…>`, `<img>`) declines, so mmdr draws those words;
/// the rest of a line's markup the engine reads as it does for PlantUML.
pub fn as_mermaid<T>(draw: impl FnOnce() -> T) -> T {
    read_as(Reading::Mermaid, draw)
}

/// Runs `draw` with words read as PlantUML reads a value of data
/// (`@startjson`): a table is drawn, a line of `----`, `= Title` or
/// `* item` is written as it stands.
pub fn as_data<T>(draw: impl FnOnce() -> T) -> T {
    read_as(Reading::Data, draw)
}

/// A picture of a diagram, `diagram`, as a block of one line, standing on
/// its baseline as a diagram inside text does.
pub(crate) fn picture_block(
    diagram: std::sync::Arc<crate::embedded::Embedded>,
    font: Font,
    family: Family,
) -> Block {
    let icon = Icon {
        width: diagram.width,
        height: diagram.height,
        color: None,
        picture: Picture::Diagram(diagram),
    };
    let piece = Piece {
        text: String::new(),
        style: Style::from(font),
        link: None,
        icon: Some(icon),
    };
    stack(vec![line_of(vec![piece], font.size, family)])
}

/// Lines of styled pieces, measured as they are: no markup is read. An
/// empty line is as tall as `font`.
pub fn styled(lines: Vec<Vec<(String, Style)>>, font: Font, family: Family) -> Block {
    styled_linked(
        lines
            .into_iter()
            .map(|pieces| {
                pieces
                    .into_iter()
                    .map(|(text, style)| (text, style, None))
                    .collect()
            })
            .collect(),
        font,
        family,
    )
}

/// Like [`styled`], with an optional inline [`Link`] on each piece.
pub fn styled_linked(
    lines: Vec<Vec<(String, Style, Option<Link>)>>,
    font: Font,
    family: Family,
) -> Block {
    stack(
        lines
            .into_iter()
            .map(|pieces| {
                let pieces = pieces
                    .into_iter()
                    .map(|(text, style, link)| Piece {
                        text,
                        style,
                        link,
                        icon: None,
                    })
                    .collect();
                line_of(pieces, font.size, family)
            })
            .collect(),
    )
}

fn line_of(pieces: Vec<Piece>, size: f32, family: Family) -> Line {
    let mut runs = Vec::new();
    let mut width: f32 = 0.0;
    let mut line_size: f32 = 0.0;
    // The tallest icon stands on the baseline and lifts the line's top.
    let mut tall: f32 = 0.0;
    for Piece {
        text,
        style,
        link,
        icon,
    } in pieces
    {
        if text.is_empty() && icon.is_none() {
            continue;
        }
        let w = match &icon {
            Some(icon) => {
                tall = tall.max(icon.height);
                icon.width
            }
            None => measure(&text, &style, family),
        };
        width += w;
        line_size = line_size.max(style.size);
        runs.push(Run {
            text,
            style,
            width: w,
            link,
            icon,
        });
    }
    let size = if line_size > 0.0 && READING.get() == Reading::Mermaid {
        line_size
    } else {
        size.max(line_size)
    };
    let ascent = (size * ASCENT).max(tall);
    Line {
        runs,
        width,
        height: ascent + size * (LINE - ASCENT),
        ascent,
        table: None,
        flush: false,
        rows: 1,
        rule: None,
    }
}

fn stack(lines: Vec<Line>) -> Block {
    let width = lines.iter().map(|l| l.width).fold(0.0, f32::max);
    let height = lines.iter().map(|l| l.height).sum();
    Block {
        lines,
        width,
        height,
        written: None,
    }
}

/// The width of `text` in `style`. An emoji is one picture of the emoji
/// face however many characters write it ([`emoji`]).
pub fn measure(text: &str, style: &Style, family: Family) -> f32 {
    let family = if style.mono {
        Family::Mono
    } else {
        style.face.map_or(family, |face| face.family)
    };
    let letters =
        |text: &str| -> u32 { text.chars().map(|c| advance(c, family, style.bold)).sum() };
    let mut em = 0;
    let mut at = 0;
    for picture in emoji(text) {
        em += letters(&text[at..picture.start]) + PICTURE;
        at = picture.end;
    }
    em += letters(&text[at..]);
    em as f32 / 1000.0 * style.size
}

/// How wide a picture of the emoji face is, in thousandths of an em: wider
/// than its em, so a word after it does not stand on it.
const PICTURE: u32 = 1250;

/// The advance of `c` in thousandths of an em.
fn advance(c: char, family: Family, bold: bool) -> u32 {
    let code = c as u32;
    if c == '\t' {
        return 4 * advance(' ', family, bold);
    }
    if matches!(code, 0x0300..=0x036F | 0x200B..=0x200F | 0xFE00..=0xFE0F | 0xFEFF)
        || c.is_control()
    {
        return 0;
    }
    if emoji::is_picture(c) {
        return PICTURE;
    }
    if is_wide(code) {
        return 1000;
    }
    if family == Family::Mono {
        return 600;
    }
    let table: &[u16] = match (family, bold) {
        (Family::Serif, false) => &metrics::SERIF,
        (Family::Serif, true) => &metrics::SERIF_BOLD,
        (Family::Inter, false) => &metrics::INTER,
        (Family::Inter, true) => &metrics::INTER_BOLD,
        (_, false) => &metrics::SANS,
        (_, true) => &metrics::SANS_BOLD,
    };
    let index = match code {
        0x20..=0x7E => Some(code as usize - 0x20),
        0xA0..=0x17F => Some(95 + code as usize - 0xA0),
        _ => metrics::EXTRA.iter().position(|&e| e == c).map(|i| 319 + i),
    };
    match index {
        Some(i) => u32::from(table[i]),
        // Greek, Cyrillic and the rest: an average letter.
        None if family == Family::Serif => 500,
        None if family == Family::Inter => 580,
        None => 556,
    }
}

/// The older signs Unicode shows as an emoji unless told otherwise
/// (`⭐`, `✋`, `✅`, `⚡`): the emoji font draws them, as wide as its
/// other pictures.
fn emoji_sign(code: u32) -> bool {
    matches!(code,
        0x231A..=0x231B
        | 0x23E9..=0x23EC
        | 0x23F0
        | 0x23F3
        | 0x25FD..=0x25FE
        | 0x2614..=0x2615
        | 0x2648..=0x2653
        | 0x267F
        | 0x2693
        | 0x26A1
        | 0x26AA..=0x26AB
        | 0x26BD..=0x26BE
        | 0x26C4..=0x26C5
        | 0x26CE
        | 0x26D4
        | 0x26EA
        | 0x26F2..=0x26F3
        | 0x26F5
        | 0x26FA
        | 0x26FD
        | 0x2705
        | 0x270A..=0x270B
        | 0x2728
        | 0x274C
        | 0x274E
        | 0x2753..=0x2755
        | 0x2757
        | 0x2795..=0x2797
        | 0x27B0
        | 0x27BF
        | 0x2B1B..=0x2B1C
        | 0x2B50
        | 0x2B55)
}

/// CJK, Hangul, full-width forms, signs and dingbats (`☀`, `✋`) take a
/// whole em.
fn is_wide(code: u32) -> bool {
    matches!(code,
        0x1100..=0x115F
        | 0x2600..=0x27BF
        | 0x2E80..=0x303E
        | 0x3041..=0x33FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xA000..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x20000..=0x3FFFD)
}

/// Real line breaks, the escape `\n`, and in Mermaid mode HTML `<br>` /
/// `<br/>` tags (REQ-182).
fn split_lines(text: &str) -> Vec<&str> {
    let mermaid = READING.get() == Reading::Mermaid;
    let mut out = Vec::new();
    for part in text.split('\n') {
        let mut rest = part;
        loop {
            let esc = find_newline_escape(rest).map(|at| (at, 2));
            let br = if mermaid { find_br_tag(rest) } else { None };
            let next = match (esc, br) {
                (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
                (a, b) => a.or(b),
            };
            let Some((at, len)) = next else {
                break;
            };
            out.push(&rest[..at]);
            rest = &rest[at + len..];
        }
        out.push(rest);
    }
    out
}

/// Where `<br>`, `<br/>`, or `<br />` (case-insensitive) starts in `text`,
/// and its byte length.
fn find_br_tag(text: &str) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 3 < bytes.len() {
        if bytes[i] == b'~' {
            i += 1;
            if let Some(ch) = text[i..].chars().next() {
                i += ch.len_utf8();
            }
            continue;
        }
        if bytes[i] == b'<'
            && bytes[i + 1].eq_ignore_ascii_case(&b'b')
            && bytes[i + 2].eq_ignore_ascii_case(&b'r')
        {
            let mut j = i + 3;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'/' {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
            }
            if j < bytes.len() && bytes[j] == b'>' {
                return Some((i, j + 1 - i));
            }
        }
        i += 1;
    }
    None
}

/// Where `\n` starts in `text`, not counting `\\n` and `~\n`.
fn find_newline_escape(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        match bytes[i] {
            b'~' => i += 2,
            b'\\' if bytes[i + 1] == b'\\' => i += 2,
            b'\\' if bytes[i + 1] == b'n' => return Some(i),
            _ => i += 1,
        }
    }
    None
}
