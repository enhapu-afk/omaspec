//! Part groups, element naming, and SVG post-processing helpers.

use super::*;

/// `svg` without its [`Layer::Lines`] group; `None` when it has none.
pub fn without_lines(svg: &str) -> Option<String> {
    let open = format!(r#"<g id="{LINES}">"#);
    let start = svg.find(&open)?;
    let end = start + group_length(&svg[start..])?;
    Some(format!("{}{}", &svg[..start], &svg[end..]))
}

/// What the root of a picture whose parts Omaspec marked carries, one that
/// glides by them in the pane: the groups of other engines' pictures
/// (mmdr's, the Java PlantUML's) have classes too, which are no parts.
pub const MARKED: &str = r#"data-omaspec="parts""#;

/// What the root of a picture carries whose elements Omaspec names, but
/// which is drawn as a whole: a pane fades it and a build uncovers it from
/// the top down (a sequence diagram, docs/adr/0037).
pub const NAMED: &str = r#"data-omaspec="named""#;

/// The root tag of `svg`.
fn root(svg: &str) -> Option<&str> {
    svg.find("<svg")
        .and_then(|at| svg[at..].find('>').map(|end| &svg[at..at + end]))
}

/// Whether the root of `svg` says Omaspec marked its parts ([`MARKED`],
/// [`NAMED`]).
fn marked(svg: &str) -> bool {
    root(svg).is_some_and(|root| root.contains(MARKED) || root.contains(NAMED))
}

/// The class of the part whose group `rest` starts with, where it is
/// one: its first word, and none of the groups a page lays over a
/// picture (`omaspec-links`, `omaspec-play`).
fn part_class(rest: &str) -> Option<&str> {
    let value = rest.strip_prefix(PART)?;
    let class = value[..value.find('"')?].split_whitespace().next()?;
    (!class.starts_with("omaspec-")).then_some(class)
}

/// Where each group of a part starts in `svg`, with its class: none in
/// a picture Omaspec did not mark ([`MARKED`]), and none in its lines'
/// group ([`LINES`]): a line's own groups, which carry its id, go with
/// the lines, which a pane and a page draw anew; its words are its part.
fn part_starts(svg: &str) -> impl Iterator<Item = (usize, &str)> {
    let marked = marked(svg);
    let open = format!(r#"<g id="{LINES}">"#);
    let lines = svg
        .find(&open)
        .and_then(|at| Some(at..at + group_length(&svg[at..])?));
    svg.match_indices(PART)
        .filter(move |(at, _)| marked && !lines.as_ref().is_some_and(|lines| lines.contains(at)))
        .filter_map(|(at, _)| part_class(&svg[at..]).map(|class| (at, class)))
}

/// Whether `svg` marks its parts ([`Canvas::part`]).
pub fn has_parts(svg: &str) -> bool {
    part_starts(svg).next().is_some()
}

/// The parts of a picture's frame (docs/adr/0029): every drawer draws
/// them, a sequence diagram's as a state machine's.
pub const FRAME_PARTS: [&str; 5] = ["title", "header", "footer", "caption", "legend"];

/// Whether `svg` glides by its parts: it marks more than its frame's
/// ([`FRAME_PARTS`]), its boxes; a picture whose drawer names none of
/// its own fades, and builds from the top down.
pub fn glides_by_parts(svg: &str) -> bool {
    root(svg).is_some_and(|root| root.contains(MARKED))
        && part_starts(svg).any(|(_, class)| !FRAME_PARTS.contains(&class))
}

/// Each group of a part in `svg`, whole: the part's name and the group.
pub fn part_groups(svg: &str) -> Vec<(String, &str)> {
    part_starts(svg)
        .filter_map(|(at, class)| {
            let rest = &svg[at..];
            Some((part_name(class)?, &rest[..group_length(rest)?]))
        })
        .collect()
}

/// `svg` with each group of a part given an id of its own, its class and
/// a `~` and its number among the picture's groups: a reader that knows
/// a group by its id alone (usvg keeps no classes) finds every group of
/// a part so ([`part_of_id`]). For the pane's own reading, never written
/// out.
pub fn numbered(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len() + 256);
    let mut done = 0;
    for (count, (at, class)) in part_starts(svg).enumerate() {
        let Some(end) = svg[at..].find('>') else {
            break;
        };
        out.push_str(&svg[done..at]);
        let _ = write!(out, r#"{PART}{class}" id="{class}~{}">"#, count + 1);
        done = at + end + 1;
    }
    out.push_str(&svg[done..]);
    out
}

/// `svg` with the class of each group of a part starting with `prefix`,
/// as `render --id-prefix` gives its ids (docs/adr/0037): two pictures on
/// one page share no class. A picture Omaspec did not mark keeps its
/// classes, which its own style sheet may read.
pub fn prefix_classes(svg: &str, prefix: &str) -> String {
    if !marked(svg) {
        return svg.to_owned();
    }
    let mut out = String::with_capacity(svg.len() + 64);
    let mut done = 0;
    for (at, _) in svg.match_indices(PART) {
        if part_class(&svg[at..]).is_none() {
            continue;
        }
        let start = at + PART.len();
        out.push_str(&svg[done..start]);
        out.push_str(prefix);
        done = start;
    }
    out.push_str(&svg[done..]);
    out
}

/// The name of the part whose group [`numbered`] gave the id `id`.
pub fn part_of_id(id: &str) -> Option<String> {
    part_name(id.rsplit_once('~')?.0)
}

/// Brings the group open in `out` to the one of `part`: closes another
/// part's, opens `part`'s, its name as its class.
pub(super) fn sync(out: &mut String, open: &mut Option<String>, part: Option<&str>) {
    if open.as_deref() == part {
        return;
    }
    if open.take().is_some() {
        out.push_str("</g>");
    }
    if let Some(part) = part {
        let _ = write!(out, r#"{PART}{part}">"#);
        *open = Some(part.to_owned());
    }
}

/// Gives the first group of each part in `layer` its name as its id too,
/// where no layer before had one and the part's id may go on this layer
/// (`here`): the group of its shape, which a page links to and finds
/// (docs/adr/0037). Every group of a part whose zero-based source line is
/// known (`source_line`) also carries `data-source-line` (REQ-240).
pub(super) fn name_first(
    layer: &str,
    named: &mut std::collections::HashSet<String>,
    here: impl Fn(&str) -> bool,
    source_line: impl Fn(&str) -> Option<usize>,
) -> String {
    let mut out = String::with_capacity(layer.len() + 64);
    let mut rest = layer;
    while !rest.is_empty() {
        let next_part = rest.find(PART);
        let next_svg = find_open_tag(rest, "svg");
        match (next_part, next_svg) {
            (Some(at), Some(svg_at)) if svg_at < at => {
                out.push_str(&rest[..svg_at]);
                let skip = skip_nested_svg(&rest[svg_at..]);
                out.push_str(&rest[svg_at..svg_at + skip]);
                rest = &rest[svg_at + skip..];
            }
            (Some(at), _) => {
                let start = at + PART.len();
                let Some(length) = rest[start..].find('"') else {
                    break;
                };
                let name = &rest[start..start + length];
                out.push_str(&rest[..start + length + 1]);
                if here(name) && named.insert(name.to_owned()) {
                    let _ = write!(out, r#" id="{name}""#);
                }
                if let Some(line) = source_line(name) {
                    let _ = write!(out, r#" data-source-line="{line}""#);
                }
                rest = &rest[start + length + 1..];
            }
            (None, _) => break,
        }
    }
    out.push_str(rest);
    out
}

/// First opening `<name` tag in `s` where `name` ends at whitespace, `/`, or `>`.
fn find_open_tag(s: &str, name: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find('<') {
        let at = offset + rel;
        let after = &s[at + 1..];
        if after.len() >= name.len()
            && after.is_char_boundary(name.len())
            && after[..name.len()].eq_ignore_ascii_case(name)
            && after
                .as_bytes()
                .get(name.len())
                .is_some_and(|b| b.is_ascii_whitespace() || matches!(b, b'/' | b'>'))
        {
            return Some(at);
        }
        offset = at + 1;
    }
    None
}

/// Byte length of the `<svg ...>...</svg>` (or self-closing `<svg .../>`)
/// element starting at `rest`.
fn skip_nested_svg(rest: &str) -> usize {
    let mut depth = 0usize;
    let mut pos = 0;
    while pos < rest.len() {
        let slice = &rest[pos..];
        let Some(rel) = slice.find('<') else {
            return rest.len();
        };
        pos += rel;
        let here = &rest[pos..];
        if here.starts_with("<!--") {
            pos += here.find("-->").map_or(here.len(), |at| at + 3);
            continue;
        }
        if here.starts_with("<![CDATA[") {
            pos += here.find("]]>").map_or(here.len(), |at| at + 3);
            continue;
        }
        let end = tag_end(here);
        let tag = &here[..end];
        if let Some(after_close) = tag.strip_prefix("</") {
            let name = tag_name_prefix(after_close);
            if name.eq_ignore_ascii_case("svg") {
                pos += end;
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return pos;
                }
                continue;
            }
        } else if !tag.starts_with("<!") && !tag.starts_with("<?") {
            let name = tag_name_prefix(&tag[1..]);
            if name.eq_ignore_ascii_case("svg") {
                pos += end;
                if !is_self_closing(tag) {
                    depth += 1;
                }
                if depth == 0 {
                    return pos;
                }
                continue;
            }
        }
        pos += end;
    }
    rest.len()
}

/// Rewrites every `data-source-line="N"` attribute on opening SVG tags in
/// `svg` through `map` (`None` drops the attribute), leaving text nodes,
/// comments, CDATA, processing instructions, `<metadata>`, `<style>`,
/// `<script>`, and values of other attributes untouched.
pub fn remap_source_lines(svg: &str, map: impl Fn(usize) -> Option<usize>) -> String {
    if !svg.contains("data-source-line") {
        return svg.to_owned();
    }
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while !rest.is_empty() {
        let Some(open) = rest.find('<') else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        if rest.starts_with("<!--") {
            let end = rest.find("-->").map_or(rest.len(), |at| at + 3);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            let end = rest.find("]]>").map_or(rest.len(), |at| at + 3);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        if rest.starts_with("<?") {
            let end = rest.find("?>").map_or(rest.len(), |at| at + 2);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let end = tag_end(rest);
        let tag = &rest[..end];
        if tag.starts_with("<!") || tag.starts_with("</") {
            out.push_str(tag);
            rest = &rest[end..];
            continue;
        }
        let name = tag_name_prefix(&tag[1..]);
        if name.eq_ignore_ascii_case("metadata")
            || name.eq_ignore_ascii_case("style")
            || name.eq_ignore_ascii_case("script")
        {
            if is_self_closing(tag) {
                out.push_str(tag);
                rest = &rest[end..];
            } else {
                let close_end =
                    find_close_tag(&rest[end..], name).map_or(rest.len(), |after| end + after);
                out.push_str(&rest[..close_end]);
                rest = &rest[close_end..];
            }
            continue;
        }
        rewrite_tag_source_lines(tag, &mut out, &map);
        rest = &rest[end..];
    }
    out
}

fn tag_name_prefix(after_lt: &str) -> &str {
    let len = after_lt
        .bytes()
        .position(|b| b.is_ascii_whitespace() || matches!(b, b'/' | b'>'))
        .unwrap_or(after_lt.len());
    &after_lt[..len]
}

fn is_self_closing(tag: &str) -> bool {
    tag.strip_suffix('>')
        .is_some_and(|inner| inner.trim_end().ends_with('/'))
}

/// Byte offset immediately after the closing `</name>` tag in `s`.
fn find_close_tag(s: &str, name: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find("</") {
        let at = offset + rel;
        let after = &s[at + 2..];
        if after.len() >= name.len()
            && after.is_char_boundary(name.len())
            && after[..name.len()].eq_ignore_ascii_case(name)
        {
            let tail = after[name.len()..].trim_start();
            if let Some(gt_rel) = tail.strip_prefix('>') {
                return Some(s.len() - gt_rel.len());
            }
        }
        offset = at + 2;
    }
    None
}

/// Parses an opening tag's attributes one by one, rewriting only an exact
/// `data-source-line` attribute while leaving quoted values of all other
/// attributes intact.
fn rewrite_tag_source_lines(tag: &str, out: &mut String, map: &impl Fn(usize) -> Option<usize>) {
    if !tag.contains("data-source-line") {
        out.push_str(tag);
        return;
    }
    let bytes = tag.as_bytes();
    let name_len = tag_name_prefix(&tag[1..]).len();
    let mut pos = 1 + name_len;
    out.push_str(&tag[..pos]);
    while pos < bytes.len() {
        let ws_start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= bytes.len() || bytes[pos] == b'>' || tag[pos..].starts_with("/>") {
            out.push_str(&tag[ws_start..]);
            return;
        }
        let attr_start = pos;
        while pos < bytes.len()
            && !bytes[pos].is_ascii_whitespace()
            && !matches!(bytes[pos], b'=' | b'/' | b'>')
        {
            pos += 1;
        }
        let attr_name = &tag[attr_start..pos];
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos < bytes.len() && bytes[pos] == b'=' {
            pos += 1;
            while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            if pos < bytes.len() && matches!(bytes[pos], b'"' | b'\'') {
                let quote = bytes[pos];
                let val_start = pos + 1;
                let Some(rel_end) = tag[val_start..].find(quote as char) else {
                    out.push_str(&tag[ws_start..]);
                    return;
                };
                let val_end = val_start + rel_end;
                let attr_end = val_end + 1;
                if attr_name == "data-source-line"
                    && let Ok(line) = tag[val_start..val_end].parse::<usize>()
                {
                    if let Some(mapped) = map(line) {
                        out.push_str(&tag[ws_start..val_start]);
                        let _ = write!(out, "{mapped}");
                        out.push(quote as char);
                    } else if ws_start < attr_start
                        && attr_end < bytes.len()
                        && !bytes[attr_end].is_ascii_whitespace()
                        && !matches!(bytes[attr_end], b'>' | b'/')
                    {
                        out.push(' ');
                    }
                } else {
                    out.push_str(&tag[ws_start..attr_end]);
                }
                pos = attr_end;
            } else {
                while pos < bytes.len()
                    && !bytes[pos].is_ascii_whitespace()
                    && !matches!(bytes[pos], b'/' | b'>')
                {
                    pos += 1;
                }
                out.push_str(&tag[ws_start..pos]);
            }
        } else {
            out.push_str(&tag[ws_start..pos]);
        }
    }
}

fn tag_end(tag: &str) -> usize {
    let mut quote = None;
    for (at, c) in tag.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if c == q => quote = None,
            (None, '>') => return at + 1,
            _ => {}
        }
    }
    tag.len()
}

/// `svg` without the groups of its parts ([`Canvas::part`]): its ground,
/// what a glide draws under the parts it glides. None when it has none.
pub fn without_parts(svg: &str) -> Option<String> {
    let mut out = String::with_capacity(svg.len());
    let mut done = 0;
    let mut found = false;
    for (start, _) in part_starts(svg) {
        // A part inside one taken out already went with it.
        if start < done {
            continue;
        }
        let length = group_length(&svg[start..])?;
        out.push_str(&svg[done..start]);
        done = start + length;
        found = true;
    }
    out.push_str(&svg[done..]);
    found.then_some(out)
}

/// `svg` with its parts drawn as they are, their groups gone around them
/// ([`Canvas::part`]): the picture as a file or an export shows it.
pub fn unmarked(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    if !marked(svg) {
        return svg.to_owned();
    }
    // For each group open, whether it is a part's, whose close goes too.
    let mut groups: Vec<bool> = Vec::new();
    let mut index = 0;
    while index < svg.len() {
        let here = &svg[index..];
        if part_class(here).is_some() {
            let end = here.find('>').map_or(here.len(), |at| at + 1);
            groups.push(true);
            index += end;
        } else if here.starts_with("</g>") {
            if !groups.pop().unwrap_or(false) {
                out.push_str("</g>");
            }
            index += "</g>".len();
        } else if here.starts_with("<g>") || here.starts_with("<g ") {
            groups.push(false);
            out.push_str("<g");
            index += 2;
        } else {
            let length = here.chars().next().map_or(1, char::len_utf8);
            out.push_str(&here[..length]);
            index += length;
        }
    }
    // Nor does its root say it marks them.
    out.replacen(&format!(" {MARKED}"), "", 1)
        .replacen(&format!(" {NAMED}"), "", 1)
}

/// The name of the part whose groups have the class `class`: the class
/// itself, as the drawers name their parts as ids may stand
/// ([`element`]).
pub fn part_name(class: &str) -> Option<String> {
    (!class.is_empty()).then(|| class.to_owned())
}

/// The part a note is drawn in: the `nth` note on the `side` of the box
/// drawn in the part `of`, counted from 1 (`note-state-A-right-1`). It
/// glides from where it was to where it is, as its box does, rather than
/// inside the picture of the box around it; a note added on another side
/// renames none.
pub(crate) fn note_part(of: &str, side: &str, nth: usize) -> String {
    format!("{}{side}-{}", notes_part(of), nth + 1)
}

/// What the parts of the notes on the box drawn in the part `of` start
/// with ([`note_part`]): a play lets them through the veil with it.
pub fn notes_part(of: &str) -> String {
    format!("note-{of}-")
}

/// An element's name as a part and an id, from the source (docs/adr/0037):
/// its kind, and the name the source gives it, as an id may hold it:
/// letters, digits, `_` and `.` as written, any other character as `_`,
/// its code in hex and `_` (`state-Order_20_parts`). Without a name, the
/// kind alone (`title`).
pub fn element(kind: &str, name: &str) -> String {
    let mut id = String::with_capacity(kind.len() + name.len() + 1);
    id.push_str(kind);
    if !name.is_empty() {
        id.push('-');
        push_written(&mut id, name);
    }
    id
}

/// A line's name by what it joins and what it says, the first line of
/// its words (docs/adr/0037): `link-Order-Customer-places`, without words
/// `link-Order-Customer`.
pub fn link_name(from: &str, to: &str, said: &str) -> String {
    let mut name = String::from("link");
    for end in [from, to] {
        name.push('-');
        push_written(&mut name, end);
    }
    let said = first_line(said);
    if !said.is_empty() {
        name.push('-');
        push_written(&mut name, said);
    }
    name
}

/// The first line of `text` as a name holds it, trimmed: up to a written
/// `\n`, a line break or Mermaid's `<br>` (`<br/>`, any case).
pub fn first_line(text: &str) -> &str {
    let first = text.split("\\n").next().unwrap_or_default();
    let first = first.split('\n').next().unwrap_or_default();
    let first = match first.to_ascii_lowercase().find("<br") {
        Some(at) => &first[..at],
        None => first,
    };
    first.trim()
}

/// `name` onto `id` as [`element`] writes a name.
pub fn push_written(id: &mut String, name: &str) {
    for c in name.chars() {
        if c.is_alphanumeric() || matches!(c, '_' | '.') {
            id.push(c);
        } else {
            let _ = write!(id, "_{:x}_", c as u32);
        }
    }
}

/// Names given once in a picture: one already given takes `-2`, `-3`, …
/// in the order asked for (docs/adr/0037).
#[derive(Debug, Default)]
pub struct Given {
    taken: std::collections::HashSet<String>,
    /// For a name given before, the number its next one starts looking
    /// from: those below it are taken, so many of one name (a sequence's
    /// `A -> B`) take no longer each.
    next: std::collections::HashMap<String, usize>,
}

impl Given {
    /// `name`, or the first of `name-2`, `name-3`, … not given yet; no
    /// name stays none, as a part without one is drawn in none.
    pub fn unique(&mut self, name: String) -> String {
        if name.is_empty() || self.taken.insert(name.clone()) {
            return name;
        }
        let mut n = self.next.get(&name).copied().unwrap_or(2);
        loop {
            let next = format!("{name}-{n}");
            n += 1;
            if self.taken.insert(next.clone()) {
                self.next.insert(name, n);
                return next;
            }
        }
    }
}

/// The class of the groups of the part `name`, and the id of its first:
/// the name as the drawers give it, valid in XML and CSS ([`element`]);
/// a character no id holds is written as [`element`] writes it.
pub fn part_id(name: &str) -> String {
    let mut id = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_alphanumeric() || matches!(c, '-' | '.' | '_') {
            id.push(c);
        } else {
            let _ = write!(id, "_{:x}_", c as u32);
        }
    }
    id
}

/// How long the group that `svg` starts with is, through its `</g>`.
pub(crate) fn group_length(svg: &str) -> Option<usize> {
    // Groups open and close in pairs; the one that brings the depth back
    // to zero closes it.
    let mut depth = 0usize;
    let mut index = 0;
    while index < svg.len() {
        let here = &svg[index..];
        if here.starts_with("</g>") {
            depth = depth.checked_sub(1)?;
            index += "</g>".len();
            if depth == 0 {
                return Some(index);
            }
        } else if here.starts_with("<g>") || here.starts_with("<g ") {
            depth += 1;
            index += 2;
        } else {
            index += here.chars().next().map_or(1, char::len_utf8);
        }
    }
    None
}
