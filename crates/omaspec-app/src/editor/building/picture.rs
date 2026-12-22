//! What each source line sets down in the picture: its parts, each at
//! the line that writes it, and its lines; or, for a picture without parts,
//! how far down each line wrote.

use std::collections::HashMap;

use anyhow::Result;
use omaspec_render::export::{self, usvg};
use omaspec_uml::map::{Head, Map};

/// The diagram as drawn, and what each source line sets down in it.
pub(super) struct Picture {
    /// The picture as drawn, for a page: its parts by their classes.
    pub(super) shown: String,
    /// The picture with each group of a part numbered ([`omaspec_uml::numbered`]),
    /// which the frames are made of.
    pub(super) svg: String,
    pub(super) size: (f32, f32),
    /// The color of its paper, which an empty head is filled with.
    pub(super) paper: String,
    /// Each part, in the order its groups first come in the picture.
    pub(super) parts: Vec<Part>,
    /// Each line of the map, at the line it draws itself at.
    pub(super) wires: Vec<WireAt>,
    /// How far down each source line has drawn, by line: what a picture
    /// without parts is uncovered to.
    pub(super) reach: Vec<(usize, f32)>,
    /// The highest y coordinate of any line-tied content or down-running step:
    /// what [`Self::first_reach`] stops cleanly above so frame 0 never slices
    /// through the first message's label (REQ-191).
    pub(super) first_top: f32,
    /// Its drawer tied nothing to its lines: it comes whole with the line
    /// that closes the diagram, and nothing of it shows before.
    pub(super) untied: bool,
    /// It builds part by part ([`omaspec_uml::glides_by_parts`]).
    pub(super) glides: bool,
    /// Uncovers horizontally from left to right instead of top to bottom
    /// (line charts, REQ-204).
    pub(super) across: bool,
    /// The transform the lines' group draws in, to draw the lines anew in
    /// its place.
    pub(super) lines_group: Option<usvg::Transform>,
    /// How the picture's own units (its `viewBox`) land in its size: a
    /// `scale` in the source draws it larger or smaller than its units.
    pub(super) root: usvg::Transform,
}

pub(super) struct Part {
    pub(super) name: String,
    pub(super) line: usize,
    pub(super) middle: (f32, f32),
    /// The ids of its groups, one a layer, each with the transform it is
    /// drawn in.
    pub(super) groups: Vec<(String, usvg::Transform)>,
    /// The words of this line of the map: they come after it is drawn.
    pub(super) of_wire: Option<usize>,
}

pub(super) struct WireAt {
    pub(super) line: usize,
    pub(super) points: Vec<(f32, f32)>,
    pub(super) heads: Vec<Head>,
    pub(super) color: String,
    pub(super) width: f32,
    pub(super) dash: Option<(f32, f32)>,
}

impl Picture {
    pub(super) fn of(svg: &str, map: &Map, text: &str) -> Result<Picture> {
        let shown = svg;
        // Each group of a part with an id of its own, which a frame finds
        // it by: usvg keeps no classes (docs/adr/0037).
        let svg = &omaspec_uml::numbered(svg);
        let tree = export::parse(svg).map_err(|err| anyhow::anyhow!("{err}"))?;
        let size = (tree.size().width(), tree.size().height());
        let mut found: Vec<(String, String, usvg::Transform, usvg::Rect)> = Vec::new();
        let mut line_series: Vec<usvg::Rect> = Vec::new();
        let mut lines_group = None;
        visit(tree.root(), &mut |group| {
            let id = group.id();
            if id == omaspec_uml::LINES {
                lines_group = Some(group.abs_transform());
            }
            // Chart line series (`@startchart` / `xychart-beta`) sit inside
            // `<g id="lines">` with `id="line"` or `id="line-..."` (REQ-204).
            if id == "line" || id.starts_with("line-") {
                let bounds = group.abs_layer_bounding_box().to_rect();
                if bounds.width() > 0.0 {
                    line_series.push(bounds);
                }
            }
            if let Some(name) = omaspec_uml::part_of_id(id) {
                let bounds = group.abs_layer_bounding_box().to_rect();
                found.push((name, id.to_owned(), group.abs_transform(), bounds));
            }
        });
        // One part a name, its groups together and its bounds their union.
        let mut parts: Vec<Part> = Vec::new();
        let mut bounds: Vec<usvg::Rect> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        for (name, id, transform, rect) in found {
            match index.get(&name) {
                Some(&at) => {
                    parts[at].groups.push((id, transform));
                    bounds[at] = union(bounds[at], rect);
                }
                None => {
                    index.insert(name.clone(), parts.len());
                    parts.push(Part {
                        name,
                        line: 0,
                        middle: (0.0, 0.0),
                        groups: vec![(id, transform)],
                        of_wire: None,
                    });
                    bounds.push(rect);
                }
            }
        }
        let words_of: HashMap<&str, usize> = map
            .wires
            .iter()
            .enumerate()
            .flat_map(|(at, wire)| wire.words.iter().flatten().map(move |w| (w.as_str(), at)))
            .collect();
        let source: Vec<&str> = text.split('\n').collect();
        let mut known: Vec<Option<usize>> = Vec::with_capacity(parts.len());
        for (part, rect) in parts.iter_mut().zip(&bounds) {
            part.middle = (
                rect.x() + rect.width() / 2.0,
                rect.y() + rect.height() / 2.0,
            );
            part.of_wire = words_of.get(part.name.as_str()).copied();
            known.push(line_of_part(&part.name, *rect, map, &source));
        }
        // A part no line writes (an activity's end, a bar, a merge) comes
        // with the nearest box one does.
        for (at, line) in known.iter().enumerate() {
            parts[at].line = match line {
                Some(line) => *line,
                None => nearest_line(&parts, &known, at).unwrap_or(0),
            };
        }
        let root = root_of(svg, size);
        let wires: Vec<WireAt> = map
            .wires
            .iter()
            .enumerate()
            .map(|(at, wire)| {
                let words = parts
                    .iter()
                    .filter(|part| part.of_wire == Some(at))
                    .map(|part| part.line)
                    .min();
                let ends = [wire.points.first(), wire.points.last()]
                    .into_iter()
                    .flatten()
                    .filter_map(|&end| line_at(&parts, &bounds, end))
                    .max();
                WireAt {
                    line: wire.line.or(words).or(ends).unwrap_or(0),
                    points: wire.points.clone(),
                    heads: wire.heads.clone(),
                    color: wire.stroke.color.to_string(),
                    width: wire.stroke.width,
                    dash: wire.stroke.dash,
                }
            })
            .collect();
        // A line's words come with it.
        for part in &mut parts {
            if let Some(wire) = part.of_wire.and_then(|at| wires.get(at)) {
                part.line = wire.line;
            }
        }
        // How far down each line wrote: its words and its messages; not its
        // shapes, a sequence's box reaching down the whole picture.
        let mut reach: HashMap<usize, f32> = HashMap::new();
        for (line, bottom) in map
            .tied
            .iter()
            .map(|t| (t.line, t.rect.y + t.rect.h))
            .chain(
                map.messages
                    .iter()
                    .filter(|_| map.run == omaspec_uml::map::Run::Down)
                    .map(|step| (step.line, step.bottom)),
            )
        {
            let at = reach.entry(line).or_insert(bottom);
            *at = at.max(bottom);
        }
        let mut reach: Vec<(usize, f32)> = reach.into_iter().collect();
        reach.sort_by_key(|&(line, _)| line);
        let first_top = map
            .tied
            .iter()
            .map(|t| t.rect.y)
            .chain(
                map.messages
                    .iter()
                    .filter(|_| map.run == omaspec_uml::map::Run::Down)
                    .flat_map(|step| {
                        std::iter::once(step.top).chain(step.also.iter().map(|r| r[1]))
                    }),
            )
            .fold(size.1, f32::min);
        // A drawer that ties no words to their lines says nothing of
        // what each line drew: the picture comes whole as the line that
        // closes the diagram is written, rather than all of it but its
        // foot from the first line on, a row cut in half to the end
        // (REQ-142). One built by its parts has its boxes to set down; a
        // sequence's elements are named but not built so (docs/adr/0037).
        let glides = omaspec_uml::glides_by_parts(shown);
        // Line charts (`@startchart` / `xychart-beta` with a `line` series)
        // reveal left to right so the plotted line grows along the horizontal
        // axis instead of uncovering top to bottom (REQ-204).
        let across = !glides && !line_series.is_empty();
        let (reach, first_top, untied) = if across {
            let plot_left = line_series.iter().map(|r| r.x()).fold(size.0, f32::min);
            let plot_right = line_series
                .iter()
                .map(|r| r.x() + r.width())
                .fold(plot_left, f32::max);
            let mut line_rows: Vec<usize> = source
                .iter()
                .enumerate()
                .filter_map(|(i, raw)| {
                    let trimmed = raw.trim();
                    let lower = trimmed.to_ascii_lowercase();
                    (lower == "line"
                        || lower.starts_with("line ")
                        || lower.starts_with("line\t")
                        || lower.starts_with("line["))
                    .then_some(i)
                })
                .collect();
            if line_rows.is_empty() {
                line_rows.push(closing_line(text));
            }
            let first_line = line_rows[0];
            let mut h_reach: HashMap<usize, f32> = HashMap::new();
            for (idx, &row) in line_rows.iter().enumerate() {
                let right = line_series
                    .get(idx)
                    .map_or(plot_right, |r| r.x() + r.width());
                let entry = h_reach.entry(row).or_insert(right);
                *entry = entry.max(right);
            }
            for tied in &map.tied {
                if tied.line >= first_line {
                    let right = tied.rect.x + tied.rect.w;
                    let entry = h_reach.entry(tied.line).or_insert(right);
                    *entry = entry.max(right);
                }
            }
            let end_line = closing_line(text);
            let entry = h_reach.entry(end_line).or_insert(size.0);
            *entry = entry.max(size.0);
            let mut h_reach: Vec<(usize, f32)> = h_reach.into_iter().collect();
            h_reach.sort_by_key(|&(line, _)| line);
            (h_reach, plot_left, false)
        } else {
            let untied = reach.is_empty() && !glides;
            if untied {
                reach.push((closing_line(text), size.1));
            }
            (reach, first_top, untied)
        };
        Ok(Picture {
            svg: svg.to_owned(),
            shown: shown.to_owned(),
            size,
            paper: paper_of(svg),
            parts,
            wires,
            reach,
            first_top,
            untied,
            glides,
            across,
            lines_group,
            root,
        })
    }

    /// A point of the picture's size in its own units.
    pub(super) fn own(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let mut point = usvg::tiny_skia_path::Point::from_xy(x, y);
        if let Some(back) = self.root.invert() {
            back.map_point(&mut point);
        }
        (point.x, point.y)
    }

    /// Whether it builds part by part, else from the top down: it has
    /// boxes of its own, not only its frame's parts (a titled timing
    /// chart), and they glide (not a sequence's, drawn as a whole).
    pub(super) fn by_parts(&self) -> bool {
        self.glides
    }

    /// Down to where the picture shows before any line: cleanly above the top
    /// of the first thing a line wrote, so participant heads show without
    /// slicing through the first message's label (REQ-191).
    pub(super) fn first_reach(&self) -> f32 {
        if self.untied {
            return 0.0;
        }
        (self.first_top - 2.0).max(0.0)
    }

    /// Whether `line` sets down something: a box, a line or, from the top
    /// down, words.
    pub(super) fn draws(&self, line: usize) -> (bool, bool) {
        if self.by_parts() {
            let boxes = self
                .parts
                .iter()
                .any(|part| part.line == line && part.of_wire.is_none());
            let wires = self.wires.iter().any(|wire| wire.line == line);
            (boxes, wires)
        } else {
            (self.reach.iter().any(|&(at, _)| at == line), false)
        }
    }
}

/// Calls `each` with every group of `group`'s tree, it included.
pub(super) fn visit(group: &usvg::Group, each: &mut dyn FnMut(&usvg::Group)) {
    each(group);
    for node in group.children() {
        if let usvg::Node::Group(inner) = node {
            visit(inner, each);
        }
    }
}

pub(super) fn union(a: usvg::Rect, b: usvg::Rect) -> usvg::Rect {
    let (left, top) = (a.left().min(b.left()), a.top().min(b.top()));
    let (right, bottom) = (a.right().max(b.right()), a.bottom().max(b.bottom()));
    usvg::Rect::from_ltrb(left, top, right, bottom).unwrap_or(a)
}

/// The fill of the picture's paper, the rectangle before its first
/// group; white without one, as the engine fills an empty head then.
pub(in crate::editor) fn paper_of(svg: &str) -> String {
    let rect = svg.find("<rect ");
    let group = svg.find("<g");
    rect.filter(|&rect| group.is_none_or(|group| rect < group))
        .and_then(|rect| {
            let tag = &svg[rect..rect + svg[rect..].find('>')?];
            tag.split(" fill=\"").nth(1)?.split('"').next()
        })
        .filter(|fill| fill.starts_with('#'))
        .unwrap_or("#FFFFFF")
        .to_owned()
}

/// How the units of `svg`'s `viewBox` land in its `size`, as SVG fits
/// them by default: as large as they fit, in the middle.
pub(in crate::editor) fn root_of(svg: &str, (width, height): (f32, f32)) -> usvg::Transform {
    let view = svg.find("<svg").and_then(|start| {
        let tag = &svg[start..start + svg[start..].find('>')?];
        let view = tag.split(" viewBox=\"").nth(1)?.split('"').next()?;
        let numbers: Vec<f32> = view
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|n| !n.is_empty())
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;
        match numbers[..] {
            [x, y, w, h] if w > 0.0 && h > 0.0 => Some((x, y, w, h)),
            _ => None,
        }
    });
    let Some((x, y, w, h)) = view else {
        return usvg::Transform::identity();
    };
    let scale = (width / w).min(height / h);
    usvg::Transform::from_row(
        scale,
        0.0,
        0.0,
        scale,
        (width - w * scale) / 2.0 - x * scale,
        (height - h * scale) / 2.0 - y * scale,
    )
}

/// The line of the part `name`, standing in `bounds`: a state's first
/// line, the first line whose words are drawn in it, else the first that
/// names the box drawn there.
pub(super) fn line_of_part(
    name: &str,
    bounds: usvg::Rect,
    map: &Map,
    source: &[&str],
) -> Option<usize> {
    if let Some(spot) = map.states.iter().find(|spot| spot.part == name) {
        return Some(spot.line);
    }
    // A part one line writes alone, as a git graph's commit, whose lines
    // reach past the words of others.
    if let Some((_, line)) = map.written.iter().find(|(part, _)| part == name) {
        return Some(*line);
    }
    let inside = |x: f32, y: f32| {
        x >= bounds.left() - 0.5
            && x <= bounds.right() + 0.5
            && y >= bounds.top() - 0.5
            && y <= bounds.bottom() + 0.5
    };
    let written = map
        .tied
        .iter()
        .chain(&map.shapes)
        .filter(|tied| {
            inside(
                tied.rect.x + tied.rect.w / 2.0,
                tied.rect.y + tied.rect.h / 2.0,
            )
        })
        .map(|tied| tied.line)
        .min();
    // The box drawn there, by its part, else the one whose middle and size
    // come nearest; the first line that names it may come before its
    // words (`class B {` before its members).
    let area = bounds.width() * bounds.height();
    let place = map
        .places
        .iter()
        .find(|place| place.part.as_deref() == Some(name))
        .or_else(|| {
            map.places
                .iter()
                .filter(|place| {
                    inside(
                        place.rect.x + place.rect.w / 2.0,
                        place.rect.y + place.rect.h / 2.0,
                    )
                })
                .min_by(|a, b| {
                    let off = |p: &&omaspec_uml::map::Place| (p.rect.w * p.rect.h - area).abs();
                    off(a).total_cmp(&off(b))
                })
        });
    let named = place.and_then(|place| named_at(&place.name, source));
    match (written, named) {
        (Some(written), Some(named)) => Some(written.min(named)),
        (written, named) => written.or(named),
    }
}

/// The line of the box nearest part `at` whose line is `known`, its
/// words' parts left out.
pub(super) fn nearest_line(parts: &[Part], known: &[Option<usize>], at: usize) -> Option<usize> {
    let here = parts[at].middle;
    parts
        .iter()
        .zip(known)
        .enumerate()
        .filter(|&(other, (part, line))| other != at && line.is_some() && part.of_wire.is_none())
        .min_by(|(_, (a, _)), (_, (b, _))| {
            let d = |p: &Part| (p.middle.0 - here.0).hypot(p.middle.1 - here.1);
            d(a).total_cmp(&d(b))
        })
        .and_then(|(_, (_, line))| *line)
}

/// The first line of `source` that names `name` as a word of its own.
pub(super) fn named_at(name: &str, source: &[&str]) -> Option<usize> {
    if name.is_empty() {
        return None;
    }
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let starts_word = |line: &str, kw: &str| {
        line.strip_prefix(kw)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t', ':']))
    };
    // Words about the diagram, not a box of it: a title, a caption, a
    // header or a footer, a legend, a note, a comment, or a Mermaid style
    // declaration (`classDef`, `style`, `linkStyle`, `click`, REQ-180).
    let about = |line: &str| {
        let line = line.trim().to_ascii_lowercase();
        ["'", "%%", "@start"]
            .iter()
            .any(|start| line.starts_with(start))
            || [
                "title",
                "caption",
                "header",
                "footer",
                "legend",
                "note",
                "classdef",
                "style",
                "linkstyle",
                "skinparam",
                "direction",
                "click",
                "acctitle",
                "accdescr",
            ]
            .iter()
            .any(|kw| starts_word(&line, kw))
    };
    // Class names declared with `classDef` in this source (supporting
    // comma-separated names like `classDef a,b fill:#eee`): `class A, B cls`
    // styles nodes with `cls` and does not declare a box named `cls`.
    let class_defs: Vec<&str> = source
        .iter()
        .flat_map(|line| {
            let trimmed = line.trim_start();
            let rest = trimmed
                .get(..8)
                .filter(|head| head.eq_ignore_ascii_case("classdef"))
                .map(|_| &trimmed[8..])
                .filter(|rest| rest.starts_with(char::is_whitespace));
            rest.and_then(|r| r.split_whitespace().next())
                .into_iter()
                .flat_map(|names| names.split(','))
                .filter(|name| !name.is_empty())
        })
        .collect();
    let is_class_assign = |line: &str| {
        let trimmed = line.split("%%").next().unwrap_or(line).trim();
        let Some(rest) = trimmed
            .get(..5)
            .filter(|head| head.eq_ignore_ascii_case("class"))
            .map(|_| &trimmed[5..])
            .filter(|rest| rest.starts_with(char::is_whitespace))
        else {
            return false;
        };
        if rest.contains('{') || rest.contains("<<") {
            return false;
        }
        let rest = rest.trim().trim_end_matches(';').trim_end();
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        if tokens.len() < 2 {
            return false;
        }
        let cls = tokens[tokens.len() - 1];
        if !class_defs.contains(&cls) {
            return false;
        }
        // Every node token before `cls` must form a comma-separated list.
        tokens[..tokens.len() - 1]
            .windows(2)
            .all(|pair| pair[0].ends_with(',') || pair[1].starts_with(','))
    };
    let mut front = false;
    let first_non_empty = source.iter().position(|line| !line.trim().is_empty());
    source.iter().enumerate().position(|(no, line)| {
        let trimmed = line.trim();
        if trimmed == "---" && (front || Some(no) == first_non_empty) {
            front = !front;
            return false;
        }
        if front || about(line) || is_class_assign(line) {
            return false;
        }
        line.match_indices(name).any(|(at, _)| {
            // Skip Mermaid inline class attachment (`Node:::className`, REQ-180).
            if line[..at].ends_with(":::") {
                return false;
            }
            let before = line[..at].chars().next_back().is_none_or(|c| !word(c));
            let after = line[at + name.len()..]
                .chars()
                .next()
                .is_none_or(|c| !word(c));
            before && after
        })
    })
}

/// The line of the box a line's end at `at` meets: the nearest bounding box
/// (tie-broken by smallest area so an inner box beats its enclosing frame, then
/// center distance, REQ-188).
pub(super) fn line_at(parts: &[Part], bounds: &[usvg::Rect], at: (f32, f32)) -> Option<usize> {
    let dist = |rect: usvg::Rect| {
        let dx = if at.0 < rect.left() {
            rect.left() - at.0
        } else if at.0 > rect.right() {
            at.0 - rect.right()
        } else {
            0.0
        };
        let dy = if at.1 < rect.top() {
            rect.top() - at.1
        } else if at.1 > rect.bottom() {
            at.1 - rect.bottom()
        } else {
            0.0
        };
        dx.hypot(dy)
    };
    parts
        .iter()
        .zip(bounds)
        .filter(|(part, _)| part.of_wire.is_none())
        .min_by(|(pa, ra), (pb, rb)| {
            // Treat points within 2 px of a box's border (stroke/arrow gap) as
            // touching so an inner box beats an enclosing container.
            let near = |d: f32| if d <= 2.0 { 0.0 } else { d };
            let da = near(dist(**ra));
            let db = near(dist(**rb));
            da.total_cmp(&db)
                .then_with(|| (ra.width() * ra.height()).total_cmp(&(rb.width() * rb.height())))
                .then_with(|| {
                    let ca = (pa.middle.0 - at.0).hypot(pa.middle.1 - at.1);
                    let cb = (pb.middle.0 - at.0).hypot(pb.middle.1 - at.1);
                    ca.total_cmp(&cb)
                })
        })
        .map(|(part, _)| part.line)
}

/// The zero-based line that closes the diagram of `text`: its first
/// `@end…`, else its last line that is neither blank nor a comment.
fn closing_line(text: &str) -> usize {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let end = lines.iter().position(|line| {
        line.get(..4)
            .is_some_and(|head| head.eq_ignore_ascii_case("@end"))
    });
    end.or_else(|| {
        lines.iter().rposition(|line| {
            !line.is_empty() && !line.starts_with('\'') && !line.starts_with("%%")
        })
    })
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// REQ-180: a node whose id matches a `classDef` name is not attributed to
    /// the `classDef`, `:::` class attachment, `class`, or `style` line.
    #[test]
    fn named_at_skips_classdef_and_inline_class_attachment() {
        let source = [
            "---",
            "title: tool overview",
            "---",
            "flowchart TD",
            "  classDef tool fill:#eee,stroke:#333",
            "  A[Alpha]:::tool --> B[Beta]",
            "  class B tool",
            "  style tool fill:#fff",
            "  B --> tool[The Tool]:::tool",
        ];
        assert_eq!(named_at("tool", &source), Some(8));
        // A PlantUML/Mermaid class declaration still matches its `class` line.
        let class_diag = ["classDiagram", "  class tool {", "    +run()", "  }"];
        assert_eq!(named_at("tool", &class_diag), Some(1));
        // Comma-separated `classDef`, spaces after commas in `class`, trailing
        // comments, and CRLF line endings.
        let crlf_and_multi = [
            "flowchart TD\r",
            "  classDef alpha,tool fill:#eee\r",
            "  class A, B tool %% style\r",
            "title\r",
            "  A --> tool[Actual]\r",
        ];
        assert_eq!(named_at("tool", &crlf_and_multi), Some(4));
        assert_eq!(named_at("title", &crlf_and_multi), None);
    }

    /// REQ-188: `line_at` measures distance to each part's bounding box rather
    /// than its center so a wire ending on the edge of a wide box matches that
    /// box instead of a nearer sibling whose center happens to be closer.
    #[test]
    fn line_at_matches_bounding_box_edge_over_nearer_sibling_center() {
        let short_rect = usvg::Rect::from_xywh(0.0, 0.0, 40.0, 20.0).unwrap();
        let wide_rect = usvg::Rect::from_xywh(60.0, 0.0, 300.0, 20.0).unwrap();
        let parts = vec![
            Part {
                name: "short".into(),
                line: 2,
                middle: (20.0, 10.0),
                groups: Vec::new(),
                of_wire: None,
            },
            Part {
                name: "wide".into(),
                line: 9,
                middle: (210.0, 10.0),
                groups: Vec::new(),
                of_wire: None,
            },
        ];
        // Point right on the left edge of `wide`: 40 px from `short`'s center,
        // 150 px from `wide`'s center, but 0 px from `wide`'s rectangle.
        assert_eq!(
            line_at(&parts, &[short_rect, wide_rect], (60.0, 10.0)),
            Some(9)
        );
    }
}
