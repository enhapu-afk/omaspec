//! The words of a part, apart from its shapes: what a sheet draws of a
//! box that changes its shape as it glides
//! ([0029](../../../../../docs/adr/0029-a-glide-by-parts.md), addendum).
//! Each run of them is a picture of its own ([`super::Run`]): a line of
//! words, and the mark of a part's kind.

use omaspec_render::export::{tiny_skia::Transform, usvg};

use super::Part;

/// A run of a part's words, to be drawn apart from it ([`super::Run`]).
#[derive(Clone)]
pub(super) struct Loose<'a> {
    /// What it is drawn from, each with how much of it is seen.
    pub nodes: Vec<(&'a usvg::Node, f32)>,
    /// What lies around those and they do not tell themselves: the
    /// letters of a text's line lie where their text does.
    pub inside: Transform,
    pub text: String,
    /// What it covers of the diagram, in diagram units.
    pub bounds: (f32, f32, f32, f32),
}

/// How far past its line a run of words is taken, in diagram units: the
/// blur of its letters' edges.
const RUN_EDGE: f32 = 0.75;

impl<'a> Part<'a> {
    /// What of it is words (`words`), or is not, piece by piece
    /// ([`pieces`]).
    fn drawn(&self, words: bool) -> Vec<(&'a usvg::Node, f32)> {
        let mut out = Vec::new();
        for (node, seen) in &self.nodes {
            let mut found = Vec::new();
            pieces(node, words, &mut found);
            out.extend(found.into_iter().map(|piece| (piece, *seen)));
        }
        out
    }

    /// Its shapes alone, without its words.
    pub(super) fn shapes(&self) -> Vec<(&'a usvg::Node, f32)> {
        self.drawn(false)
    }

    /// Each run of its words ([`super::Run`]), in the order drawn: a
    /// text of several lines is a run for each.
    pub(super) fn words(&self) -> Vec<Loose<'a>> {
        let edged = |(left, top, right, bottom): (f32, f32, f32, f32)| {
            (
                left - RUN_EDGE,
                top - RUN_EDGE,
                right + RUN_EDGE,
                bottom + RUN_EDGE,
            )
        };
        let mut out = Vec::new();
        for (node, seen) in self.drawn(true) {
            let text = match node {
                usvg::Node::Text(text) => {
                    if let Some(lines) = lines(text) {
                        out.extend(lines.into_iter().map(|line| Loose {
                            nodes: line.letters.into_iter().map(|node| (node, seen)).collect(),
                            inside: text.abs_transform(),
                            text: line.said,
                            bounds: edged(line.bounds),
                        }));
                        continue;
                    }
                    said(text.chunks().iter().map(|chunk| chunk.text()))
                }
                usvg::Node::Group(group) => {
                    let mut letters = String::from(omaspec_uml::SPOT);
                    mark_said(group, &mut letters);
                    letters
                }
                _ => continue,
            };
            // A mark, and a text that does not say where its lines stand:
            // as a whole.
            let Some(drawn) = node.abs_layer_bounding_box() else {
                continue;
            };
            out.push(Loose {
                nodes: vec![(node, seen)],
                inside: Transform::identity(),
                text,
                bounds: edged((drawn.left(), drawn.top(), drawn.right(), drawn.bottom())),
            });
        }
        out
    }
}

/// What `node` is drawn from, piece by piece: its words (`words`), each
/// line of them and the mark of its kind ([`omaspec_uml::SPOT`]), or all
/// that is not. A group that draws what it holds as one (seen through,
/// clipped, blurred) is a piece, no words.
fn pieces<'a>(node: &'a usvg::Node, words: bool, out: &mut Vec<&'a usvg::Node>) {
    match node {
        usvg::Node::Group(group) if group.id().starts_with(omaspec_uml::SPOT) => {
            if words {
                out.push(node);
            }
        }
        usvg::Node::Group(group) if !group.should_isolate() => {
            for child in group.children() {
                pieces(child, words, out);
            }
        }
        usvg::Node::Text(_) => {
            if words {
                out.push(node);
            }
        }
        _ => {
            if !words {
                out.push(node);
            }
        }
    }
}

/// One line of a text.
struct Line<'a> {
    said: String,
    /// What draws its letters, in the text's own place.
    letters: Vec<&'a usvg::Node>,
    /// What it covers of the diagram: across, its letters; down, the
    /// line they stand on, as high whatever the letters are. So a line
    /// that says the same in two pictures is as large in both, alone in
    /// its text or one of several.
    bounds: (f32, f32, f32, f32),
}

/// How far two parts of a text may stand apart down the page, in its own
/// units, and stand on one line.
const ONE_LINE: f32 = 0.5;

/// The lines of `text`, in the order written: a name over a count is two
/// runs, each on its own way as a box changes its shape. None for a text
/// that does not say where its lines stand, and for one that draws
/// nothing.
fn lines(text: &usvg::Text) -> Option<Vec<Line<'_>>> {
    // Where each line stands, and what it says: a part of the text with
    // no place down the page of its own goes on where the last one is.
    let mut rows: Vec<(f32, Vec<&str>)> = Vec::new();
    for chunk in text.chunks() {
        match (chunk.y(), rows.last_mut()) {
            (Some(y), Some(row)) if (y - row.0).abs() > ONE_LINE => {
                rows.push((y, vec![chunk.text()]));
            }
            (None, None) => return None,
            (Some(y), None) => rows.push((y, vec![chunk.text()])),
            (_, Some(row)) => row.1.push(chunk.text()),
        }
    }
    // How far the letters of a line reach over and under where it stands:
    // the whole text reaches so far over its first line and under its
    // last.
    let all = text.bounding_box();
    let first = rows.iter().map(|row| row.0).fold(f32::INFINITY, f32::min);
    let last = rows
        .iter()
        .map(|row| row.0)
        .fold(f32::NEG_INFINITY, f32::max);
    let (over, under) = (first - all.top(), all.bottom() - last);
    if over <= 0.0 || under < 0.0 {
        return None;
    }
    let mut lines: Vec<(Vec<&usvg::Node>, Option<usvg::Rect>)> =
        vec![(Vec::new(), None); rows.len()];
    for letters in text.flattened().children() {
        let drawn = letters.abs_layer_bounding_box()?.to_rect();
        let middle = (drawn.top() + drawn.bottom()) / 2.0;
        let on = (0..rows.len()).find(|&row| {
            let stands = rows[row].0;
            middle >= stands - over && middle <= stands + under
        })?;
        let line = &mut lines[on];
        line.0.push(letters);
        line.1 = Some(match line.1 {
            Some(so_far) => usvg::Rect::from_ltrb(
                so_far.left().min(drawn.left()),
                so_far.top().min(drawn.top()),
                so_far.right().max(drawn.right()),
                so_far.bottom().max(drawn.bottom()),
            )?,
            None => drawn,
        });
    }
    let place = text.abs_transform();
    let mut out = Vec::new();
    for ((stands, words), (letters, drawn)) in rows.into_iter().zip(lines) {
        // A line of spaces draws nothing.
        let Some(drawn) = drawn else {
            continue;
        };
        let line = usvg::Rect::from_ltrb(
            drawn.left(),
            drawn.top().min(stands - over),
            drawn.right(),
            drawn.bottom().max(stands + under),
        )?
        .transform(place)?;
        out.push(Line {
            said: said(words.into_iter()),
            letters,
            bounds: (line.left(), line.top(), line.right(), line.bottom()),
        });
    }
    (!out.is_empty()).then_some(out)
}

/// What a line of words says, from the parts it is written in, its
/// spaces as one.
fn said<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    let all = parts.collect::<Vec<_>>().join(" ");
    all.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Adds the letters of the mark `group` to `letters`.
fn mark_said(group: &usvg::Group, letters: &mut String) {
    for node in group.children() {
        match node {
            usvg::Node::Group(inner) => mark_said(inner, letters),
            usvg::Node::Text(text) => {
                letters.push_str(&said(text.chunks().iter().map(|chunk| chunk.text())));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use iced::widget::image;
    use iced::{Rectangle, Size};
    use omaspec_core::Language;

    use super::super::super::raster::{Plan, Raster};
    use super::super::super::testing;
    use super::super::{Cutout, sheet};

    /// A diagram's sheet at twice its size, the words of `apart` drawn
    /// apart from their shapes.
    fn drawn(source: &str, language: Language, apart: &[&str]) -> (Raster, f32) {
        let drawn = testing::drawn(source, language);
        assert!(drawn.parts);
        let size = drawn.tree.size();
        let plan = Plan::overview(Size::new(size.width(), size.height()), 2.0).unwrap();
        let apart: HashSet<String> = apart.iter().map(|name| (*name).to_owned()).collect();
        let bare = drawn.bare.as_ref().unwrap();
        (sheet(bare, &drawn.tree, plan, &apart).unwrap(), plan.scale)
    }

    fn part<'a>(sheet: &'a Raster, name: &str) -> &'a Cutout {
        &sheet.parts.as_ref().unwrap().parts[name]
    }

    /// The pixels of `sheet` at `rect`, each color as much as is seen of
    /// it: how many across and down, and the pixels.
    fn pixels(sheet: &Raster, scale: f32, rect: Rectangle) -> (usize, usize, Vec<[f32; 4]>) {
        let image::Handle::Rgba { width, pixels, .. } = &sheet.handle else {
            panic!("a sheet is pixels");
        };
        let x0 = ((rect.x - sheet.region.x) * scale).round() as usize;
        let y0 = ((rect.y - sheet.region.y) * scale).round() as usize;
        let w = (rect.width * scale).round() as usize;
        let h = (rect.height * scale).round() as usize;
        let mut out = Vec::with_capacity(w * h);
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let at = (y * *width as usize + x) * 4;
                let seen = f32::from(pixels[at + 3]) / 255.0;
                out.push([
                    f32::from(pixels[at]) * seen,
                    f32::from(pixels[at + 1]) * seen,
                    f32::from(pixels[at + 2]) * seen,
                    seen * 255.0,
                ]);
            }
        }
        (w, h, out)
    }

    /// The part `name` of `apart`, its runs of words laid over its
    /// shapes where they stand, is the part as `whole` has it in one
    /// picture: nothing of it is lost or moved by drawing its words
    /// apart.
    fn assert_same_picture(whole: &(Raster, f32), apart: &(Raster, f32), name: &str) {
        let scale = whole.1;
        let (one, parts) = (part(&whole.0, name), part(&apart.0, name));
        assert_eq!(one.at, parts.at);
        let (w, h, want) = pixels(&whole.0, scale, one.sheet);
        let (_, _, mut got) = pixels(&apart.0, scale, parts.sheet);
        for run in parts.words.as_ref().expect("its words apart") {
            let (rw, rh, over) = pixels(&apart.0, scale, run.sheet);
            let left = ((run.at.x - parts.at.x) * scale).round() as i64;
            let top = ((run.at.y - parts.at.y) * scale).round() as i64;
            for y in 0..rh {
                for x in 0..rw {
                    let (px, py) = (left + x as i64, top + y as i64);
                    if px < 0 || py < 0 || px >= w as i64 || py >= h as i64 {
                        continue;
                    }
                    let src = over[y * rw + x];
                    let dst = &mut got[py as usize * w + px as usize];
                    let through = 1.0 - src[3] / 255.0;
                    for channel in 0..4 {
                        dst[channel] = src[channel] + dst[channel] * through;
                    }
                }
            }
        }
        let off = want
            .iter()
            .zip(&got)
            .filter(|(a, b)| (0..4).any(|c| (a[c] - b[c]).abs() > 4.0))
            .count();
        assert_eq!(off, 0, "{name}: {off} of {} pixels differ", want.len());
    }

    /// A state that holds others, its words apart: its name is a run, and
    /// its shapes are all else, the rule under the name too, a line resvg
    /// does not draw alone.
    #[test]
    fn the_words_of_a_part_are_runs_beside_its_shapes() {
        let source = "@startuml\nstate Brewing {\n  state Heating\n  Heating --> Pouring : hot\n}\n\
                      [*] --> Brewing\n@enduml\n";
        let whole = drawn(source, Language::PlantUml, &[]);
        let apart = drawn(source, Language::PlantUml, &["state-Brewing"]);
        assert!(part(&whole.0, "state-Brewing").words.is_none());
        let runs = part(&apart.0, "state-Brewing").words.as_ref().unwrap();
        let said: Vec<&str> = runs.iter().map(|run| run.text.as_str()).collect();
        assert_eq!(said, ["Brewing"]);
        // Only what was asked for.
        assert!(part(&apart.0, "state-Heating").words.is_none());
        assert_same_picture(&whole, &apart, "state-Brewing");
    }

    /// A class: its mark, its name and each member are runs of their own.
    #[test]
    fn a_class_s_mark_and_each_of_its_members_are_runs() {
        let source = "@startuml\nclass Loan {\n  start : Date\n  renew()\n}\n@enduml\n";
        let whole = drawn(source, Language::PlantUml, &[]);
        let name = part_named(&whole.0, "Loan");
        let apart = drawn(source, Language::PlantUml, &[&name]);
        let runs = part(&apart.0, &name).words.as_ref().unwrap();
        let said: Vec<&str> = runs.iter().map(|run| run.text.as_str()).collect();
        assert!(
            said.iter().any(|text| text.starts_with(omaspec_uml::SPOT)),
            "{said:?}"
        );
        for text in ["Loan", "start : Date", "renew()"] {
            assert!(said.contains(&text), "{text} of {said:?}");
        }
        assert_same_picture(&whole, &apart, &name);
    }

    /// The part of `sheet` whose name ends in `name`.
    fn part_named(sheet: &Raster, name: &str) -> String {
        let parts = &sheet.parts.as_ref().unwrap().parts;
        let mut found: Vec<&String> = parts.keys().filter(|part| part.ends_with(name)).collect();
        found.sort();
        (*found
            .first()
            .unwrap_or_else(|| panic!("{name} of {:?}", parts.keys())))
        .clone()
    }

    /// A folded subgraph says its name over what it holds, as one text of
    /// two lines: each line is a run, the name as large as where the
    /// subgraph is open and says it alone, so that it is the same word on
    /// its way as the subgraph folds.
    #[test]
    fn each_line_of_a_text_is_a_run() {
        let open = "flowchart LR\n  subgraph Build\n    Linux[Linux binary]\n    Arm[ARM binary]\n  end\n  \
                    Test --> Linux\n";
        let folded = format!("{open}%% fold (Omaspec) Build\n");
        let before = drawn(open, Language::Mermaid, &[]);
        let name = part_named(&before.0, "Build");
        let before = drawn(open, Language::Mermaid, &[&name]);
        let whole = drawn(&folded, Language::Mermaid, &[]);
        let after = drawn(
            &folded,
            Language::Mermaid,
            &[&part_named(&whole.0, "Build")],
        );
        let name_after = part_named(&whole.0, "Build");

        let was = part(&before.0, &name).words.as_ref().unwrap();
        let is = part(&after.0, &name_after).words.as_ref().unwrap();
        let said = |runs: &[super::super::Run]| -> Vec<String> {
            runs.iter().map(|run| run.text.clone()).collect()
        };
        assert_eq!(said(was), ["Build"]);
        assert_eq!(said(is), ["Build", "2 nodes · 0 links"]);
        assert!(is[0].at.y + is[0].at.height / 2.0 < is[1].at.y);
        let (alone, line) = (was[0].at, is[0].at);
        assert!(
            (alone.width - line.width).abs() < 0.6 && (alone.height - line.height).abs() < 0.6,
            "{alone:?} {line:?}"
        );
        assert_same_picture(&whole, &after, &name_after);
    }
}
