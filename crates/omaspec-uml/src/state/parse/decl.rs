//! State declaration tokenization, validation, and node constructors.

use super::*;

/// A region with no state in it declines, at its separator.
pub(super) fn empty_region(container: &Container) -> Result<(), Declined> {
    for node in &container.nodes {
        if node.kind == Kind::Region && node.children.nodes.is_empty() {
            return Err(Declined::at(node.line, "a concurrent region needs a state"));
        }
        empty_region(&node.children)?;
    }
    Ok(())
}

/// `[H]`, `[H*]`, `Name[H]` or `Name[H*]`: whose history (empty for the
/// open state) and which one.
pub(super) fn history(name: &str) -> Option<(&str, Kind)> {
    let (owner, kind) = match name.strip_suffix("[H*]") {
        Some(owner) => (owner, Kind::DeepHistory),
        None => (name.strip_suffix("[H]")?, Kind::History),
    };
    (!owner.contains(['[', ']'])).then_some((owner, kind))
}

pub(super) fn region_node(children: Container, line: usize) -> Node {
    Node {
        kind: Kind::Region,
        composite: true,
        children,
        ..marker_node(Kind::Region, line)
    }
}

pub(super) fn plain_node(key: &str, label: &str, line: usize) -> Node {
    Node {
        key: key.to_owned(),
        label: text_at(label, line),
        description: Vec::new(),
        kind: Kind::State,
        fill: None,
        line_color: None,
        border_dash: Dash::Solid,
        border_bold: false,
        text_color: None,
        stereotype: None,
        composite: false,
        folder: false,
        children: Container::default(),
        link: None,
        line,
    }
}

pub(super) fn marker_node(kind: Kind, line: usize) -> Node {
    Node {
        key: String::new(),
        label: text_at("", line),
        description: Vec::new(),
        kind,
        fill: None,
        line_color: None,
        border_dash: Dash::Solid,
        border_bold: false,
        text_color: None,
        stereotype: None,
        composite: false,
        folder: false,
        children: Container::default(),
        link: None,
        line,
    }
}

pub(super) fn apply(node: &mut Node, decl: &Decl) -> Result<(), Declined> {
    if let Some(kind) = decl.kind
        && kind != node.kind
    {
        if node.composite {
            return Err(Declined::at(
                decl.line,
                "a state that contains states cannot change its kind",
            ));
        }
        if node.kind != Kind::State && node.kind != kind {
            return Err(Declined::at(
                decl.line,
                format!("`{}` is already another kind of state", node.key),
            ));
        }
        node.kind = kind;
    }
    if let Some(stereotype) = &decl.stereotype {
        node.stereotype = Some(stereotype.clone());
    }
    if decl.labeled {
        node.label = text_at(&decl.label, decl.line);
    }
    // Each `state` line says the whole look, as PlantUML reads it: one
    // without colors takes them away (`state A #pink`, then `state A {`).
    node.fill.clone_from(&decl.fill);
    node.line_color.clone_from(&decl.line_color);
    node.border_dash = decl.border_dash;
    node.border_bold = decl.border_bold;
    node.text_color.clone_from(&decl.text_color);
    if let Some(text) = &decl.description {
        node.description.push(text_at(text, decl.line));
    }
    if decl.link.is_some() {
        node.link.clone_from(&decl.link);
    }
    Ok(())
}

pub(super) fn declaration(text: &str, line: usize) -> Result<Decl, Declined> {
    let Some(rest) = keyword(text, "state") else {
        return Err(Declined::at(line, "`state` needs a name"));
    };
    // First, as an address holds a colon and a tooltip a brace.
    let (rest, link) = take_link(rest.trim(), line)?;
    let rest = rest.as_str();
    let (rest, open) = match rest.rfind('{') {
        Some(at) => {
            if !rest[at + 1..].trim().is_empty() || rest[..at].contains('{') {
                return Err(Declined::at(
                    line,
                    "a state body has to start on the next line",
                ));
            }
            (rest[..at].trim(), true)
        }
        None => (rest, false),
    };
    let (spec, description) = match description_colon(rest) {
        Some(at) => {
            let body = rest[at + 1..].trim();
            if body.is_empty() {
                return Err(Declined::at(line, "a description needs text"));
            }
            (rest[..at].trim(), Some(body.to_owned()))
        }
        None => (rest, None),
    };
    let mut decl = Decl {
        key: String::new(),
        label: String::new(),
        labeled: false,
        kind: None,
        stereotype: None,
        fill: None,
        line_color: None,
        border_dash: Dash::Solid,
        border_bold: false,
        text_color: None,
        description,
        open,
        link,
        line,
    };
    let mut label: Option<(String, bool)> = None;
    let mut alias: Option<(String, bool)> = None;
    let mut expect_alias = false;
    for token in tokenize(spec, line)? {
        if expect_alias {
            alias = Some((token.text, token.quoted));
            expect_alias = false;
            continue;
        }
        match token.kind {
            Tok::Name => {
                if label.is_some() {
                    return Err(Declined::at(
                        line,
                        "this state declaration is not supported yet",
                    ));
                }
                label = Some((token.text, token.quoted));
            }
            Tok::As if decl.kind.is_some() || decl.stereotype.is_some() => {
                return Err(Declined::at(
                    line,
                    "PlantUML takes the stereotype after the alias: `state \"Long name\" as Name <<choice>>`",
                ));
            }
            Tok::As => expect_alias = true,
            Tok::Stereo => {
                if decl.kind.is_some() || decl.stereotype.is_some() {
                    return Err(Declined::at(line, "a state has more than one stereotype"));
                }
                match kind_of(&token.text, line)? {
                    // A point keeps its stereotype, which says how it is
                    // drawn ([`Node::point`]).
                    Some(kind @ (Kind::Entry | Kind::Exit)) => {
                        decl.kind = Some(kind);
                        decl.stereotype = Some(token.text);
                    }
                    Some(kind) => decl.kind = Some(kind),
                    None => decl.stereotype = Some(token.text),
                }
            }
            Tok::Color => take_color(&token.text, line, &mut decl)?,
        }
    }
    if expect_alias {
        return Err(Declined::at(line, "`as` needs a name"));
    }
    let Some((text, quoted)) = label else {
        return Err(Declined::at(line, "a state needs a name"));
    };
    decl.labeled = quoted || alias.is_some();
    let key_quoted;
    (decl.key, key_quoted, decl.label) = match alias {
        // `state code as "Long name"`: what is quoted is shown.
        Some((alias, true)) if !quoted => (text, false, alias),
        Some((alias, alias_quoted)) => (alias, alias_quoted, text),
        None => (text.clone(), quoted, text),
    };
    if decl.key.is_empty() {
        return Err(Declined::at(line, "a state needs a name"));
    }
    if !key_quoted && !plain_name(&decl.key) {
        return Err(not_a_name(&decl.key, line));
    }
    Ok(decl)
}

struct Token {
    kind: Tok,
    text: String,
    quoted: bool,
}

enum Tok {
    Name,
    As,
    Stereo,
    Color,
}

fn tokenize(spec: &str, line: usize) -> Result<Vec<Token>, Declined> {
    let bytes = spec.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        if bytes[index] == b'<' && bytes.get(index + 1) == Some(&b'<') {
            let start = index + 2;
            let Some(end) = spec[start..].find(">>") else {
                return Err(Declined::at(line, "a stereotype has no `>>`"));
            };
            out.push(Token {
                kind: Tok::Stereo,
                text: spec[start..start + end].trim().to_owned(),
                quoted: false,
            });
            index = start + end + 2;
            continue;
        }
        if bytes[index] == b'"' {
            let start = index + 1;
            let Some(end) = spec[start..].find('"') else {
                return Err(Declined::at(line, "a name has no closing `\"`"));
            };
            out.push(Token {
                kind: Tok::Name,
                text: spec[start..start + end].to_owned(),
                quoted: true,
            });
            index = start + end + 1;
            continue;
        }
        if bytes[index] == b'#' {
            let start = index;
            while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
                index += 1;
            }
            out.push(Token {
                kind: Tok::Color,
                text: spec[start..index].to_owned(),
                quoted: false,
            });
            continue;
        }
        let start = index;
        while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        let word = spec[start..index].to_owned();
        let kind = if word.eq_ignore_ascii_case("as") {
            Tok::As
        } else {
            Tok::Name
        };
        out.push(Token {
            kind,
            text: word,
            quoted: false,
        });
    }
    Ok(out)
}

/// Declines an entry or an exit point anywhere but among the states of a
/// state with states inside, on whose border it is drawn: at the top, or
/// in a concurrent region. `owner` is the kind of the node `container`
/// belongs to, none at the top.
pub(super) fn on_borders(container: &Container, owner: Option<Kind>) -> Result<(), Declined> {
    for node in &container.nodes {
        if matches!(node.kind, Kind::Entry | Kind::Exit) && owner != Some(Kind::State) {
            let what = if node.kind == Kind::Entry {
                "an entry"
            } else {
                "an exit"
            };
            let reason = match owner {
                Some(Kind::Region) => {
                    format!("{what} point in a concurrent region is not supported yet")
                }
                _ => format!("{what} point belongs inside the state on whose border it stands"),
            };
            return Err(Declined::at(node.line, reason));
        }
        on_borders(&node.children, Some(node.kind))?;
    }
    Ok(())
}

/// The kind a stereotype makes a state; `None` for one of the writer's own,
/// which only picks colors.
fn kind_of(stereo: &str, line: usize) -> Result<Option<Kind>, Declined> {
    Ok(Some(match stereo.to_ascii_lowercase().as_str() {
        "choice" => Kind::Choice,
        "fork" => Kind::Fork,
        "join" => Kind::Join,
        "history" => Kind::History,
        "history*" | "deephistory" => Kind::DeepHistory,
        // A start or an end with a name of its own (`state s1 <<start>>`).
        "start" => Kind::Start,
        "end" => Kind::End,
        // A state like any other, which PlantUML draws with a tab in its
        // corner ([`Node::receives`]).
        "sdlreceive" => return Ok(None),
        // On the border of the state around them, drawn by their stereotype.
        "entrypoint" | "inputpin" | "expansioninput" => Kind::Entry,
        "exitpoint" | "outputpin" | "expansionoutput" => Kind::Exit,
        "" => return Err(Declined::at(line, "a stereotype needs a text")),
        _ => return Ok(None),
    }))
}

fn take_color(raw: &str, line: usize, decl: &mut Decl) -> Result<(), Declined> {
    // `#pink;line:red;line.bold;text:red`: what it says, it sets.
    if Inline::written(raw) {
        let style = Inline::read(raw).map_err(|err| Declined::at(line, err))?;
        // `header:` changes nothing on a state, as in PlantUML.
        if style.fill.is_some() {
            decl.fill = style.fill;
        }
        if style.line.is_some() {
            decl.line_color = style.line;
        }
        if style.text.is_some() {
            decl.text_color = style.text;
        }
        match style.dash {
            Some(InlineDash::Dashed) => decl.border_dash = Dash::Dashed,
            Some(InlineDash::Dotted) => decl.border_dash = Dash::Dotted,
            None => {}
        }
        if style.bold {
            decl.border_bold = true;
        }
        return Ok(());
    }
    if raw.contains(';') {
        return Err(Declined::at(line, "this state color is not supported yet"));
    }
    // `##[dashed]blue` says the whole border: `##red` is a solid one, and
    // `##[bold]` a bold one in the border's color.
    if let Some(rest) = raw.strip_prefix("##") {
        let (style, color) = if let Some(rest) = rest.strip_prefix('[') {
            let Some((style, color)) = rest.split_once(']') else {
                return Err(Declined::at(line, "a border color has no `]`"));
            };
            (style, color)
        } else {
            ("", rest)
        };
        if color.is_empty() && style.is_empty() {
            return Err(Declined::at(line, "a border color is missing"));
        }
        decl.border_dash = Dash::Solid;
        decl.border_bold = false;
        match style.to_ascii_lowercase().as_str() {
            "" | "solid" => {}
            "dashed" => decl.border_dash = Dash::Dashed,
            "dotted" => decl.border_dash = Dash::Dotted,
            "bold" => decl.border_bold = true,
            _ => {
                return Err(Declined::at(
                    line,
                    format!("the border style `{style}` is not supported yet"),
                ));
            }
        }
        if !color.is_empty() {
            decl.line_color = Some(color.to_owned());
        }
    } else {
        let color = raw.strip_prefix('#').unwrap_or(raw);
        if color.is_empty() {
            return Err(Declined::at(line, "a color is missing"));
        }
        decl.fill = Some(raw.to_owned());
    }
    Ok(())
}
