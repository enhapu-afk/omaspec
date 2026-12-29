//! Element and container declaration parsing: keywords, shapes, aliases,
//! generics, stereotypes, ArchiMate layers, inline colors, inheritance tails
//! and raw element names (`[Comp]`, `(Use case)`, `:Actor:`, `() Interface`).

use super::super::{Dash, Element, Robust, Shape, Spot, SpotKind};
use super::{
    Decl, Inherit, Open, RawName,
    arrow::{find_arrow, split_label},
    names_an_end, side_of,
};
use crate::Declined;
use crate::color::{Inline, InlineDash};
use crate::common::{keyword, snippet, take_link};
use crate::source::starts_with_ci;

pub(super) fn leading_shape(text: &str) -> Option<(Shape, Open, &str)> {
    const PHRASES: &[(&str, Shape, Open)] = &[
        ("abstract class", Shape::Abstract, Open::Members),
        ("abstract", Shape::Abstract, Open::Members),
        ("annotation", Shape::Annotation, Open::Members),
        ("interface", Shape::Interface, Open::Members),
        ("dataclass", Shape::Class, Open::Members),
        ("exception", Shape::Class, Open::Members),
        ("metaclass", Shape::Class, Open::Members),
        ("protocol", Shape::Interface, Open::Members),
        ("component", Shape::Component, Open::Group),
        ("namespace", Shape::Package, Open::Group),
        ("rectangle", Shape::Rectangle, Open::Group),
        ("artifact", Shape::Artifact, Open::Group),
        ("database", Shape::Database, Open::Group),
        ("usecase", Shape::UseCase, Open::None),
        ("storage", Shape::Storage, Open::Group),
        ("hexagon", Shape::Hexagon, Open::Group),
        ("collections", Shape::Collections, Open::None),
        ("process", Shape::Process, Open::Group),
        ("action", Shape::Action, Open::Group),
        ("label", Shape::Label, Open::None),
        ("boundary", Shape::Robust(Robust::Boundary), Open::None),
        ("control", Shape::Robust(Robust::Control), Open::None),
        ("usecase/", Shape::UseCase, Open::None),
        ("actor/", Shape::Actor, Open::None),
        ("package", Shape::Package, Open::Group),
        ("folder", Shape::Folder, Open::Group),
        ("object", Shape::Object, Open::Members),
        ("struct", Shape::Class, Open::Members),
        ("record", Shape::Class, Open::Members),
        ("stereotype", Shape::Class, Open::Members),
        ("class", Shape::Class, Open::Members),
        ("cloud", Shape::Cloud, Open::Group),
        ("frame", Shape::Frame, Open::Group),
        ("person", Shape::Person, Open::None),
        ("queue", Shape::Queue, Open::Group),
        ("actor", Shape::Actor, Open::None),
        ("agent", Shape::Agent, Open::None),
        ("stack", Shape::Stack, Open::Group),
        ("node", Shape::Node, Open::Group),
        ("entity", Shape::Entity, Open::Members),
        ("enum", Shape::Enum, Open::Members),
        ("card", Shape::Card, Open::Group),
        ("file", Shape::File, Open::Group),
        ("portout", Shape::PortOut, Open::None),
        ("portin", Shape::PortIn, Open::None),
        ("port", Shape::Port, Open::None),
        ("()", Shape::Lollipop, Open::None),
        ("circle", Shape::Lollipop, Open::None),
        ("diamond", Shape::Diamond, Open::None),
        ("<>", Shape::Diamond, Open::None),
    ];
    for &(word, shape, open) in PHRASES {
        if let Some(rest) = phrase(text, word) {
            // `File : name` is a member of a class called File; `actor
            // :User:` an actor.
            let member = rest
                .strip_prefix(':')
                .is_some_and(|after| after.is_empty() || after.starts_with(char::is_whitespace));
            return (!names_an_end(text, word) && !member).then_some((shape, open, rest));
        }
    }
    None
}

/// Whether a line inside a body declares something of its own, most
/// likely after a missing `}`: `class Inner {` or `note left of A`.
/// Members such as `FILE`, `node : Node` or `abstract void draw()` do not.
pub(super) fn opens_declaration(text: &str) -> bool {
    if let Some(rest) = keyword(text, "note") {
        return side_of(rest).is_some_and(|(_, after)| keyword(after, "of").is_some());
    }
    text.ends_with('{')
        && leading_shape(text)
            .is_some_and(|(_, _, rest)| rest.starts_with(|c: char| c.is_alphanumeric() || c == '"'))
}

pub(super) fn phrase<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    if !starts_with_ci(text, word) {
        return None;
    }
    let rest = &text[word.len()..];
    // `<>D`: the diamond's name right after it, as PlantUML reads it.
    if word == "<>" && rest.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
        return Some(rest.trim());
    }
    match rest.chars().next() {
        None => Some(rest),
        Some(c)
            if c.is_whitespace() || matches!(c, '{' | '<' | '"' | '(' | '[' | ':' | '#' | '.') =>
        {
            Some(rest.trim())
        }
        _ => None,
    }
}

pub(super) fn open_of(shape: Shape) -> Open {
    match shape {
        Shape::Class
        | Shape::Abstract
        | Shape::Interface
        | Shape::Enum
        | Shape::Entity
        | Shape::Annotation
        | Shape::Object => Open::Members,
        Shape::UseCase
        | Shape::Actor
        | Shape::Agent
        | Shape::Person
        | Shape::Collections
        | Shape::Label
        | Shape::Robust(_)
        | Shape::Note
        | Shape::Lollipop
        | Shape::Diamond => Open::None,
        _ => Open::Group,
    }
}

pub(super) fn shape_word(shape: Shape) -> &'static str {
    match shape {
        Shape::Class | Shape::Abstract => "class",
        Shape::Interface | Shape::Lollipop => "interface",
        Shape::Diamond => "diamond",
        Shape::Enum => "enum",
        Shape::Entity => "entity",
        Shape::Annotation => "annotation",
        Shape::Component => "component",
        Shape::Port | Shape::PortIn | Shape::PortOut => "port",
        Shape::UseCase => "use case",
        Shape::Actor => "actor",
        Shape::Node => "node",
        Shape::Artifact => "artifact",
        Shape::Cloud => "cloud",
        Shape::Database => "database",
        Shape::Folder => "folder",
        Shape::Frame => "frame",
        Shape::Rectangle => "rectangle",
        Shape::Object => "object",
        Shape::Package => "package",
        Shape::File => "file",
        Shape::Card => "card",
        Shape::Storage => "storage",
        Shape::Stack => "stack",
        Shape::Hexagon => "hexagon",
        Shape::Agent => "agent",
        Shape::Action => "action",
        Shape::Process => "process",
        Shape::Collections => "collections",
        Shape::Label => "label",
        Shape::Robust(Robust::Boundary) => "boundary",
        Shape::Robust(Robust::Control) => "control",
        Shape::Robust(Robust::Entity) => "entity",
        Shape::Person => "person",
        Shape::Queue => "queue",
        Shape::Note => "note",
        Shape::Point => "point",
    }
}

pub(super) fn compatible(a: Shape, b: Shape) -> bool {
    matches!(
        (a, b),
        (Shape::Class, Shape::Abstract)
            | (Shape::Abstract, Shape::Class)
            | (Shape::Interface, Shape::Lollipop)
            | (Shape::Lollipop, Shape::Interface)
    )
}

pub(super) fn declaration(text: &str, line: usize) -> Result<Option<Decl>, Declined> {
    if let Some(rest) = keyword(text, "archimate") {
        return archimate(rest, line).map(Some);
    }
    let Some((shape, open, rest)) = leading_shape(text) else {
        return Ok(None);
    };
    // `() "Clipboard" --> [Renderer]` is a line, its end an interface.
    if shape == Shape::Lollipop && find_arrow(text).is_some() {
        return Ok(None);
    }
    let mut decl = parse_decl(shape, open, rest, line)?;
    // PlantUML reads no namespace and no agent without a name, and no
    // `cloud{`.
    if decl.key.is_empty() {
        let spaced = text
            .trim_end()
            .strip_suffix('{')
            .is_some_and(|before| before.ends_with(char::is_whitespace));
        if shape == Shape::Agent || phrase(text, "namespace").is_some() || !spaced {
            return Err(Declined::at(line, "a declaration needs a name"));
        }
    }
    decl.business = phrase(text, "actor/").is_some() || phrase(text, "usecase/").is_some();
    // `<> D` takes its name alone, as PlantUML reads it.
    let short = text.trim_start().starts_with("<>");
    decl.global = short;
    if short && decl.more.header.is_some() {
        return Err(Declined::at(
            line,
            "`header:` on a diamond written `<>` is not supported yet",
        ));
    }
    if short
        && (decl.fill.is_some()
            || !decl.stereotypes.is_empty()
            || decl.label != decl.key
            || text.contains('"'))
    {
        return Err(Declined::refused(
            line,
            format!("`{}` is no diamond PlantUML draws", snippet(text)),
        ));
    }
    if let Some(kind) = spot_kind(text, shape) {
        let spot = decl.spot.get_or_insert_with(|| Spot::of(kind));
        spot.kind = kind;
    }
    Ok(Some(decl))
}

/// What a class's keyword makes it: `struct`, `record` and their kin are
/// classes with a circle of their own.
pub(super) fn spot_kind(text: &str, shape: Shape) -> Option<SpotKind> {
    const WORDS: [(&str, SpotKind); 7] = [
        ("dataclass", SpotKind::DataClass),
        ("exception", SpotKind::Exception),
        ("metaclass", SpotKind::MetaClass),
        ("protocol", SpotKind::Protocol),
        ("struct", SpotKind::Struct),
        ("record", SpotKind::Record),
        ("stereotype", SpotKind::Stereotype),
    ];
    WORDS
        .iter()
        .find(|(word, _)| phrase(text, word).is_some())
        .map(|&(_, kind)| kind)
        .or_else(|| SpotKind::of_shape(shape))
}

/// The spot `<< (S,#FF7700) >>` writes on a box of `shape`, of its
/// shape's kind until a keyword says more.
pub(super) fn own_spot(
    own: Option<(char, Option<String>)>,
    shape: Shape,
    line: usize,
) -> Result<Option<Spot>, Declined> {
    let Some((letter, color)) = own else {
        return Ok(None);
    };
    let Some(kind) = SpotKind::of_shape(shape) else {
        return Err(Declined::at(
            line,
            format!("a {} has no circle before its name", shape_word(shape)),
        ));
    };
    Ok(Some(Spot {
        kind,
        letter,
        color,
        own: true,
    }))
}

/// `archimate #Business "Customer" as c <<business-actor>>`: a box in the
/// color of its layer, the icon of its type over its name, as PlantUML
/// draws it; the stereotype that names the type is not shown.
pub(super) fn archimate(rest: &str, line: usize) -> Result<Decl, Declined> {
    let mut decl = parse_decl(Shape::Rectangle, Open::Group, rest, line)?;
    if decl.key.is_empty() {
        return Err(Declined::at(line, "a declaration needs a name"));
    }
    if let Some(at) = decl
        .stereotypes
        .iter()
        .position(|s| crate::icons::archimate::icon(s).is_some())
    {
        let kind = decl.stereotypes.remove(at);
        decl.label = format!("<$archimate/{}>\\n{}", kind.trim(), decl.label);
    }
    if let Some(fill) = &decl.fill
        && let Some(layer) = layer_color(fill)
    {
        decl.fill = Some(layer.to_owned());
    }
    Ok(decl)
}

/// The color PlantUML gives an ArchiMate layer by its name (`#Business`).
pub(crate) fn layer_color(name: &str) -> Option<&'static str> {
    Some(
        match name.trim_start_matches('#').to_ascii_lowercase().as_str() {
            "business" => "#FFFFCC",
            "application" => "#C2F0FF",
            "technology" => "#C9FFC9",
            "motivation" => "#CCCCFF",
            "strategy" => "#F8E7C0",
            "implementation" => "#FFE0E0",
            "physical" => "#97FF97",
            _ => return None,
        },
    )
}

pub(super) fn parse_decl(
    shape: Shape,
    open: Open,
    rest: &str,
    line: usize,
) -> Result<Decl, Declined> {
    let mut rest = rest.trim();
    let mut opened = false;
    if let Some(body) = rest.strip_suffix('{') {
        opened = true;
        rest = body.trim();
    }
    let (rest, link) = take_link(rest, line)?;
    // A box that holds others may have no name (`cloud {`), as PlantUML
    // reads it: [`Parser::declare`] gives it a key no line can write.
    let holds = opened && matches!(open, Open::Group) && link.is_none();
    if rest.is_empty() && !holds {
        return Err(Declined::at(line, "a declaration needs a name"));
    }
    let (rest, stereotypes, own) = take_stereotypes(&rest, line)?;
    let spotted = own.is_some();
    let spot = own_spot(own, shape, line)?;
    // Without a name: no stereotype, which PlantUML takes for its name
    // (`cloud <<big>> {`), and one color at most, no `##` of a border.
    let colors = rest.trim();
    let lone = stereotypes.is_empty()
        && !spotted
        && (colors.is_empty()
            || (colors.starts_with('#')
                && !colors.starts_with("##")
                && !colors.contains(char::is_whitespace)));
    let (rest, fill, line_color, more) = take_colors(&rest, line)?;
    let (name, parents) = take_inherits(rest.trim(), line)?;
    let (key, label) = if name.is_empty() && holds && lone && parents.is_empty() {
        (String::new(), String::new())
    } else {
        if name.is_empty() {
            return Err(Declined::at(line, "a declaration needs a name"));
        }
        // `class Crate<T>` is the class Crate, its type parameters shown.
        let (name, generic) = take_generic(&name);
        let (key, mut label, _) = split_alias(name, line)?;
        if let Some(generic) = generic {
            label = format!("{label}<{generic}>");
        }
        if key.is_empty() {
            return Err(Declined::at(line, "a declaration needs a name"));
        }
        (key, label)
    };
    if opened && matches!(open, Open::None) {
        return Err(Declined::at(
            line,
            format!("a {} has no body", shape_word(shape)),
        ));
    }
    Ok(Decl {
        key,
        label,
        shape,
        stereotypes,
        spot,
        spotted,
        fill,
        line_color,
        more,
        open: if opened { open } else { Open::None },
        parents,
        link,
        visibility: None,
        global: false,
        business: false,
        line,
    })
}

pub(super) fn bare(text: &str, line: usize) -> Result<Option<Decl>, Declined> {
    if find_arrow(text).is_some() {
        return Ok(None);
    }
    let mut rest = text.trim();
    let mut opened = false;
    if let Some(body) = rest.strip_suffix('{') {
        opened = true;
        rest = body.trim();
    }
    let (rest, link) = take_link(rest, line)?;
    let (rest, stereotypes, own) = take_stereotypes(&rest, line)?;
    let (rest, fill, line_color, more) = take_colors(&rest, line)?;
    let (rest, business) = business_mark(rest.trim());
    let rest = rest.trim();
    if rest.is_empty() {
        return Ok(None);
    }
    let shaped = rest.starts_with(['(', '[', ':', '"']);
    if !shaped
        && split_as(rest).is_none()
        && stereotypes.is_empty()
        && own.is_none()
        && fill.is_none()
    {
        return Ok(None);
    }
    let (key, label, shape) = split_alias(rest, line)?;
    let shape = shape.unwrap_or(Shape::Class);
    let spotted = own.is_some();
    let spot = own_spot(own, shape, line)?;
    let open = open_of(shape);
    if opened && matches!(open, Open::None) {
        return Err(Declined::at(
            line,
            format!("a {} has no body", shape_word(shape)),
        ));
    }
    Ok(Some(Decl {
        key,
        label,
        shape,
        stereotypes,
        spot,
        spotted,
        fill,
        line_color,
        more,
        open: if opened { open } else { Open::None },
        parents: Vec::new(),
        link,
        visibility: None,
        global: false,
        business,
        line,
    }))
}

/// `(U)/` and `:A:/`: a business use case or actor, its stroke right
/// after the mark that closes its name; `text` without the stroke.
pub(super) fn business_mark(text: &str) -> (String, bool) {
    let close = match text.chars().next() {
        Some('(') => ')',
        Some(':') => ':',
        _ => return (text.to_owned(), false),
    };
    let Some(end) = text[1..].find(close).map(|at| at + 1) else {
        return (text.to_owned(), false);
    };
    match text[end + 1..].strip_prefix('/') {
        Some(tail) if tail.is_empty() || tail.starts_with(char::is_whitespace) => {
            (format!("{}{tail}", &text[..=end]), true)
        }
        _ => (text.to_owned(), false),
    }
}

/// What is left of `input`, its stereotypes, and the spot one of them
/// writes (`<< (S,#FF7700) Singleton >>`).
pub(super) type Stereotyped = (String, Vec<String>, Option<(char, Option<String>)>);

pub(super) fn take_stereotypes(input: &str, line: usize) -> Result<Stereotyped, Declined> {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::new();
    let mut stereos = Vec::new();
    let mut spot = None;
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '<' && chars.get(i + 1) == Some(&'<') {
            let start = i + 2;
            let mut j = start;
            let mut end = None;
            while j + 1 < chars.len() {
                if chars[j] == '>' && chars[j + 1] == '>' {
                    end = Some(j);
                    break;
                }
                j += 1;
            }
            let Some(end) = end else {
                return Err(Declined::at(line, "a stereotype has no `>>`"));
            };
            let text: String = chars[start..end].iter().collect();
            let (own, rest) = crate::common::spotted(&text);
            let spotted = own.is_some();
            if spotted {
                if spot.is_some() {
                    return Err(Declined::at(line, "a box has one circle before its name"));
                }
                spot = own;
            }
            // What is no spot is words, as PlantUML shows them
            // (`<<x, y>>`, `<<#red>>`).
            let text = rest.unwrap_or_default();
            if text.is_empty() && !spotted {
                return Err(Declined::at(line, "a stereotype needs a text"));
            }
            if !text.is_empty() {
                stereos.push(text);
            }
            i = end + 2;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    Ok((out, stereos, spot))
}

/// What an inline style says beyond the fill and the line's color: the
/// color of the words, a dashed or dotted border, a bold one.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct More {
    pub(super) text: Option<String>,
    pub(super) dash: Option<(f32, f32)>,
    pub(super) thickness: Option<f32>,
    /// `header:blue/red`: the name band's fill.
    pub(super) header: Option<String>,
}

impl More {
    /// Onto a box declared before: what is said here replaces it.
    pub(super) fn lay(&self, node: &mut Element) {
        if self.text.is_some() {
            node.text_color.clone_from(&self.text);
        }
        if self.dash.is_some() {
            node.border_dash = self.dash;
        }
        if self.header.is_some() {
            node.header.clone_from(&self.header);
        }
        if self.thickness.is_some() {
            node.thickness = self.thickness;
        }
    }
}

pub(super) type Colors = (String, Option<String>, Option<String>, More);

pub(super) fn take_colors(input: &str, line: usize) -> Result<Colors, Declined> {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::new();
    let mut fill = None;
    let mut line_color = None;
    let mut more = More::default();
    let mut i = 0;
    let mut quote = false;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            quote = !quote;
            out.push(c);
            i += 1;
            continue;
        }
        if !quote && c == '#' {
            let start = i;
            i += 1;
            while i < chars.len()
                && !chars[i].is_whitespace()
                && !matches!(chars[i], '{' | '<' | '"' | ',')
            {
                i += 1;
            }
            let token: String = chars[start..i].iter().collect();
            // `##[dashed]green`: a border so, in that color, as PlantUML
            // draws it.
            if let Some(styled) = token.strip_prefix("##[")
                && let Some((word, rest)) = styled.split_once(']')
            {
                match word.trim().to_ascii_lowercase().as_str() {
                    "dashed" => more.dash = Some((7.0, 5.0)),
                    "dotted" => more.dash = Some((2.0, 4.0)),
                    "bold" => more.thickness = Some(2.5),
                    "plain" => more.dash = None,
                    _ => {
                        return Err(Declined::at(
                            line,
                            format!("`##[{word}]` is not supported yet"),
                        ));
                    }
                }
                if !rest.is_empty() {
                    let (_, border) = read_color(&format!("##{rest}"), line)?;
                    line_color = border;
                }
                continue;
            }
            if Inline::written(&token) {
                // `#fill;line:color;line.dashed;text:color`, PlantUML's
                // inline style.
                let style = Inline::read(&token).map_err(|err| Declined::at(line, err))?;
                if style.fill.is_some() {
                    fill = style.fill;
                }
                if style.line.is_some() {
                    line_color = style.line;
                }
                if style.header.is_some() {
                    more.header = style.header;
                }
                if style.text.is_some() {
                    more.text = style.text;
                }
                match style.dash {
                    Some(InlineDash::Dashed) => more.dash = Some((7.0, 5.0)),
                    Some(InlineDash::Dotted) => more.dash = Some((2.0, 4.0)),
                    None => {}
                }
                if style.bold {
                    more.thickness = Some(2.5);
                }
                continue;
            }
            let (next_fill, next_line) = read_color(&token, line)?;
            if next_fill.is_some() {
                fill = next_fill;
            }
            if next_line.is_some() {
                line_color = next_line;
            }
            continue;
        }
        out.push(c);
        i += 1;
    }
    Ok((out, fill, line_color, more))
}

/// A note's `of` part, `Foo #pink;line:red : words`, cut into the
/// element's name, its colors and its words. The colors follow the name
/// after a space and come before the words: a `#` inside the name or the
/// words is theirs, a `:` inside a style the style's.
pub(super) fn note_of(after: &str, line: usize) -> Result<(&str, &str, Option<&str>), Declined> {
    let (name, inline) = split_label(after);
    let name_end = crate::source::offset_in(after, name) + name.len();
    let Some(at) = colors_at(after).filter(|at| *at < name_end) else {
        return Ok((name, "", inline));
    };
    let (colors, inline) = note_colors(&after[at..], line)?;
    Ok((after[..at].trim(), colors, inline))
}

/// Splits leading `#color` / `#fill;line:…` words and an optional `: words`
/// tail off `text` (which starts at `#`).
pub(super) fn note_colors(text: &str, line: usize) -> Result<(&str, Option<&str>), Declined> {
    // Each color is a word of its own; one that is not a style ends at a
    // `:` as well, the words' (`#red: words`).
    let mut end = 0;
    while text[end..].trim_start().starts_with('#') {
        end += text[end..].len() - text[end..].trim_start().len();
        let word = &text[end..];
        let word = &word[..word.find(char::is_whitespace).unwrap_or(word.len())];
        // `#red:wait;retry` is a color and words, `#pink;line:red` a style.
        end += match word.find(':') {
            Some(colon) if !crate::color::Inline::written(word) => colon,
            _ => word.len(),
        };
    }
    let left = text[end..].trim_start();
    let inline = if left.is_empty() {
        None
    } else if let Some(words) = left.strip_prefix(':') {
        Some(words.trim())
    } else {
        return Err(Declined::at(
            line,
            format!(
                "`{}` after a note's colors is not supported yet",
                snippet(left)
            ),
        ));
    };
    Ok((&text[..end], inline))
}

/// Where the colors after a name start: the first `#` after a space,
/// outside quotes.
pub(super) fn colors_at(text: &str) -> Option<usize> {
    let mut quote = false;
    let mut after_space = false;
    for (at, c) in text.char_indices() {
        match c {
            '"' => quote = !quote,
            '#' if !quote && after_space => return Some(at),
            _ => {}
        }
        after_space = c.is_whitespace();
    }
    None
}

pub(super) fn read_color(
    token: &str,
    line: usize,
) -> Result<(Option<String>, Option<String>), Declined> {
    if token.contains(';') {
        return Err(Declined::at(
            line,
            format!("`{token}` is not supported yet"),
        ));
    }
    if let Some(rest) = token.strip_prefix("##") {
        if crate::color::parse_gradient(rest).is_some() {
            return Err(Declined::at(
                line,
                format!("a gradient as a border (`{token}`) is not supported yet"),
            ));
        }
        crate::color::parse(rest).map_err(|err| Declined::at(line, err))?;
        return Ok((None, Some(rest.to_owned())));
    }
    // A fill may run from one color into another (`#red-green`), which
    // the drawer reads again.
    let rest = token.strip_prefix('#').unwrap_or(token);
    match crate::color::parse_gradient(rest) {
        Some(gradient) => {
            gradient.map_err(|err| Declined::at(line, err))?;
        }
        None => {
            crate::color::parse(rest).map_err(|err| Declined::at(line, err))?;
        }
    }
    Ok((Some(rest.to_owned()), None))
}

pub(super) fn take_inherits(input: &str, line: usize) -> Result<(String, Vec<Inherit>), Declined> {
    let Some(cut) = inherit_at(input) else {
        return Ok((input.to_owned(), Vec::new()));
    };
    let name = input[..cut].trim().to_owned();
    let mut parents = Vec::new();
    parse_inherit_tail(&input[cut..], line, &mut parents)?;
    Ok((name, parents))
}

pub(super) fn inherit_at(input: &str) -> Option<usize> {
    let mut quote = false;
    let mut depth = 0i32;
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (b, c) = chars[i];
        if c == '"' {
            quote = !quote;
            i += 1;
            continue;
        }
        if !quote && matches!(c, '<' | '(' | '[') {
            depth += 1;
        }
        if !quote && matches!(c, '>' | ')' | ']') {
            depth -= 1;
        }
        if !quote && depth == 0 && word_at(&chars, i, "extends") {
            return Some(b);
        }
        if !quote && depth == 0 && word_at(&chars, i, "implements") {
            return Some(b);
        }
        i += 1;
    }
    None
}

/// Whether `word` (any case) starts at `chars[i]` as a whole word. Compares
/// in place: copying the rest of the line at every position made long
/// lines quadratic.
pub(super) fn word_at(chars: &[(usize, char)], i: usize, word: &str) -> bool {
    if i > 0 && !chars[i - 1].1.is_whitespace() {
        return false;
    }
    let mut at = i;
    for w in word.chars() {
        match chars.get(at) {
            Some((_, c)) if c.eq_ignore_ascii_case(&w) => at += 1,
            _ => return false,
        }
    }
    chars
        .get(at)
        .is_none_or(|(_, c)| c.is_whitespace() || *c == ',')
}

pub(super) fn parse_inherit_tail(
    mut rest: &str,
    line: usize,
    out: &mut Vec<Inherit>,
) -> Result<(), Declined> {
    while !rest.trim().is_empty() {
        let trimmed = rest.trim();
        let (dash, shape, word) = if starts_with_ci(trimmed, "extends")
            && phrase(trimmed, "extends").is_some()
        {
            (Dash::Solid, Shape::Class, "extends")
        } else if starts_with_ci(trimmed, "implements") && phrase(trimmed, "implements").is_some() {
            (Dash::Dashed, Shape::Interface, "implements")
        } else {
            return Err(Declined::at(
                line,
                format!("`{}` is not supported yet", snippet(trimmed)),
            ));
        };
        rest = phrase(trimmed, word).unwrap_or("").trim();
        let cut = inherit_at(rest).unwrap_or(rest.len());
        let list = &rest[..cut];
        for part in list.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let mut raw = raw_name(part, line)?;
            if raw.shape.is_none() {
                raw.shape = Some(shape);
            }
            out.push(Inherit { raw, dash });
        }
        rest = &rest[cut..];
    }
    Ok(())
}

pub(super) fn split_alias(
    text: &str,
    line: usize,
) -> Result<(String, String, Option<Shape>), Declined> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Declined::at(line, "a declaration needs a name"));
    }
    if let Some((left, right)) = split_as(text) {
        let left_name = raw_name(left, line)?;
        let right_name = raw_name(right, line)?;
        let shape = left_name.shape.or(right_name.shape);
        let (key, label) = if quoted(left) && !quoted(right) {
            (right_name.key, left_name.label)
        } else if !quoted(left) && quoted(right) {
            (left_name.key, right_name.label)
        } else {
            (right_name.key, left_name.label)
        };
        return Ok((key, label, shape));
    }
    let raw = raw_name(text, line)?;
    Ok((raw.key, raw.label, raw.shape))
}

/// The type parameters a declared name ends in, `Map<K, V>` or
/// `C as "Crate"<T>`, apart from the name: as PlantUML has it, the class
/// is `Map`, and a line to `Map` is a line to it. `None` when the name
/// ends in none; a quoted name keeps its `<` and `>`.
pub(super) fn take_generic(name: &str) -> (&str, Option<&str>) {
    let name = name.trim();
    let Some(inside) = name.strip_suffix('>') else {
        return (name, None);
    };
    let mut depth = 1usize;
    for (at, c) in inside.char_indices().rev() {
        match c {
            '>' => depth += 1,
            '<' => depth -= 1,
            '"' => return (name, None),
            _ => {}
        }
        if depth == 0 {
            let before = inside[..at].trim_end();
            let generic = inside[at + 1..].trim();
            if before.is_empty() || before.ends_with('<') || generic.is_empty() {
                return (name, None);
            }
            return (before, Some(generic));
        }
    }
    (name, None)
}

pub(super) fn quoted(text: &str) -> bool {
    text.trim().starts_with('"')
}

pub(super) fn split_as(text: &str) -> Option<(&str, &str)> {
    let mut quote = false;
    let mut depth = 0i32;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (b, c) = chars[i];
        if c == '"' {
            quote = !quote;
            i += 1;
            continue;
        }
        if !quote && matches!(c, '<' | '(' | '[') {
            depth += 1;
        }
        if !quote && matches!(c, '>' | ')' | ']') {
            depth -= 1;
        }
        if !quote && depth == 0 && c.is_whitespace() && word_at(&chars, next_word(&chars, i), "as")
        {
            let mut k = next_word(&chars, i);
            // step past "as"
            k += 2;
            while k < chars.len() && chars[k].1.is_whitespace() {
                k += 1;
            }
            if k < chars.len() {
                return Some((text[..b].trim(), text[chars[k].0..].trim()));
            }
        }
        i += 1;
    }
    None
}

pub(super) fn next_word(chars: &[(usize, char)], i: usize) -> usize {
    let mut j = i;
    while j < chars.len() && chars[j].1.is_whitespace() {
        j += 1;
    }
    j
}

pub(super) fn raw_name(token: &str, line: usize) -> Result<RawName, Declined> {
    let token = token.trim();
    if token.is_empty() {
        return Err(Declined::at(line, "a name is missing"));
    }
    if let Some(inner) = strip_wrap(token, '(', ')') {
        if inner.is_empty() || inner == "*" {
            return Err(Declined::at(line, "`(*)` is not a use case"));
        }
        return Ok(RawName {
            key: inner.to_owned(),
            label: inner.to_owned(),
            shape: Some(Shape::UseCase),
            quoted: false,
            business: false,
        });
    }
    if let Some(inner) = strip_wrap(token, '[', ']') {
        if inner.is_empty() {
            return Err(Declined::at(line, "a component needs a name"));
        }
        return Ok(RawName {
            key: inner.to_owned(),
            label: inner.to_owned(),
            shape: Some(Shape::Component),
            quoted: false,
            business: false,
        });
    }
    if let Some(inner) = strip_wrap(token, ':', ':') {
        if inner.is_empty() {
            return Err(Declined::at(line, "an actor needs a name"));
        }
        return Ok(RawName {
            key: inner.to_owned(),
            label: inner.to_owned(),
            shape: Some(Shape::Actor),
            quoted: false,
            business: false,
        });
    }
    if let Some(inner) = strip_wrap(token, '"', '"') {
        if inner.is_empty() {
            return Err(Declined::at(line, "a name is missing"));
        }
        return Ok(RawName {
            key: inner.to_owned(),
            label: inner.to_owned(),
            shape: None,
            quoted: true,
            business: false,
        });
    }
    if token
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '{' | '}'))
    {
        return Err(Declined::at(
            line,
            format!("`{token}` is not a name this diagram draws"),
        ));
    }
    Ok(RawName {
        key: token.to_owned(),
        label: token.to_owned(),
        shape: None,
        quoted: false,
        business: false,
    })
}

pub(super) fn strip_wrap(token: &str, open: char, close: char) -> Option<&str> {
    token.strip_prefix(open)?.strip_suffix(close)
}

/// The name of a box written as a line writes one, for a note on it:
/// `[Web Server]`, `(Log in)`, `:Admin:`, `() HTTP`, `() "Data Access"`.
pub(super) fn boxed(token: &str) -> Option<&str> {
    if let Some(rest) = token.strip_prefix("()") {
        let name = rest.trim_start();
        let name = strip_wrap(name, '"', '"').unwrap_or(name);
        return (!name.is_empty() && !name.contains('"')).then_some(name);
    }
    [('[', ']'), ('(', ')'), (':', ':')]
        .into_iter()
        .find_map(|(open, close)| strip_wrap(token, open, close))
        .filter(|inner| !inner.is_empty())
}
