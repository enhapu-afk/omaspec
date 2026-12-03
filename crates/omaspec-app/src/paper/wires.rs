//! The lines glide with the boxes ([0024](../../../../docs/adr/0024-focus-and-collapse.md),
//! addendum). While the boxes of a new layout travel to their places
//! ([`super::morph`]), each line that was there before and is there after
//! travels too, drawn as a stroke between its old route and its new one,
//! with the marks at its ends; a line that goes fades with the old picture,
//! one that comes fades in with the new. The pictures under them have no
//! lines ([`omaspec_uml::without_lines`]), so nothing is drawn twice.
//!
//! A line is known by its key, the names of its two boxes. Folding a
//! container changes those: a line into a box inside it now ends on the
//! container. So a box that left stands as the smallest box that stayed
//! and held it, the other way round when a container unfolds, and several
//! lines that become one all travel to it. A start or an end is `[*]` in
//! every key, wherever it sits; it is told apart by its place, as the
//! glide names its marks ([`super::morph`]), so a line to the end of a
//! state that folds away is no line to the diagram's own end.

use std::collections::{HashMap, HashSet};

use iced::widget::canvas::{Frame, LineDash, Path, Stroke};
use iced::{Color, Point, Rectangle, Size};
use omaspec_uml::map::{Head, HeadFill, Map, Wire};

use super::morph::{Into, Move, Role};
use super::raster::Raster;

/// How many points a line is drawn with while it glides: enough for its
/// curves to keep their shape.
const SAMPLES: usize = 48;

/// The lines of one glide.
#[derive(Clone, Debug)]
pub struct Glide {
    pub lines: Vec<Line>,
}

/// One line on its way.
#[derive(Clone, Debug)]
pub struct Line {
    /// Its route in the old picture, in that picture's units; none for a
    /// line that comes.
    pub from: Option<Shape>,
    /// Its route in the new picture; none for a line that goes.
    pub to: Option<Shape>,
    /// Its color in the old picture and in the new one.
    pub colors: (Color, Color),
    /// Its width and dash, in the picture's units.
    pub width: f32,
    pub dash: Option<(f32, f32)>,
    /// A link of a tree that goes with its box into the box above, or
    /// comes out of it: it has both routes, one of them a point on that
    /// box, and fades as a line that goes or comes does.
    pub fold: Option<Role>,
    /// The parts its words are drawn in, in the old picture and the new
    /// one, as the map names them (`Wire::words`, docs/adr/0029): they
    /// travel with it.
    pub words: [[Option<String>; 3]; 2],
    /// The folding/unfolding container `(from, to)` holding a leaving or
    /// arriving internal wire, so it tucks cleanly inside the container along
    /// with its boxes and words.
    pub container: Option<(Rectangle, Rectangle)>,
}

/// A line's route and the marks at its ends, in its picture's units.
#[derive(Clone, Debug)]
pub struct Shape {
    pub points: Vec<(f32, f32)>,
    pub heads: Vec<Head>,
}

impl Shape {
    fn of(wire: &Wire) -> Shape {
        Shape {
            points: resample(&wire.points, SAMPLES),
            heads: wire.heads.clone(),
        }
    }
}

fn ink(wire: &Wire) -> Color {
    let omaspec_uml::Color(r, g, b) = wire.stroke.color;
    Color::from_rgb8(r, g, b)
}

/// A head's own color, where it has one ([`Head::color`]).
fn own_color(head: &Head) -> Option<Color> {
    head.color
        .map(|omaspec_uml::Color(r, g, b)| Color::from_rgb8(r, g, b))
}

impl Line {
    fn dressed(wire: &Wire) -> Line {
        Line {
            from: None,
            to: None,
            colors: (ink(wire), ink(wire)),
            width: wire.stroke.width,
            dash: wire.stroke.dash,
            fold: None,
            words: Default::default(),
            container: None,
        }
    }

    /// A link of a tree whose lower box goes into the box above it
    /// ([`super::morph::gather`]), or comes out of it: the link shrinks
    /// to where it leaves that box, or grows from there.
    fn folding(wire: &Wire, moves: &[Move]) -> Option<Line> {
        let step = moves.iter().find(|step| step.name == wire.key.to)?;
        let (was, is) = match step.into.filter(|_| wire.fixed)? {
            Into::Tree(was, is) => (was, is),
            Into::Container(..) => return None,
        };
        let first = *wire.points.first()?;
        // Where the link leaves the box above, in the other picture.
        let onto = |from: Rectangle, to: Rectangle| {
            let share = |at: f32, lo: f32, size: f32| ((at - lo) / size.max(1e-3)).clamp(0.0, 1.0);
            (
                to.x + share(first.0, from.x, from.width) * to.width,
                to.y + share(first.1, from.y, from.height) * to.height,
            )
        };
        let shape = Shape::of(wire);
        // Its marks shrink to the same point, as the arrowheads of a JSON
        // card's arrow do.
        let point = |at: (f32, f32)| Shape {
            points: vec![at; shape.points.len()],
            heads: shape
                .heads
                .iter()
                .map(|head| Head {
                    points: vec![at; head.points.len()],
                    ..head.clone()
                })
                .collect(),
        };
        let (from, to) = match step.role {
            Role::Leave => (shape.clone(), point(onto(was, is))),
            Role::Arrive => (point(onto(is, was)), shape.clone()),
            Role::Stay => return None,
        };
        Some(Line {
            from: Some(from),
            to: Some(to),
            fold: Some(step.role),
            ..Line::dressed(wire)
        })
    }

    fn between(old: &Wire, new: &Wire) -> Line {
        Line {
            from: Some(Shape::of(old)),
            to: Some(Shape::of(new)),
            colors: (ink(old), ink(new)),
            words: [old.words.clone(), new.words.clone()],
            ..Line::dressed(new)
        }
    }

    fn leaving(wire: &Wire, moves: &[Move]) -> Line {
        Line {
            from: Some(Shape::of(wire)),
            words: [wire.words.clone(), Default::default()],
            container: container_of(wire, moves, true),
            ..Line::dressed(wire)
        }
    }

    fn arriving(wire: &Wire, moves: &[Move]) -> Line {
        Line {
            to: Some(Shape::of(wire)),
            words: [Default::default(), wire.words.clone()],
            container: container_of(wire, moves, false),
            ..Line::dressed(wire)
        }
    }
}

/// The smallest staying container that changed size and encloses both ends of
/// `wire` (including an end that is the container itself, for inward edges).
fn container_of(wire: &Wire, moves: &[Move], old: bool) -> Option<(Rectangle, Rectangle)> {
    let rect_of =
        |r: omaspec_uml::graph::Rect| Rectangle::new(Point::new(r.x, r.y), Size::new(r.w, r.h));
    let (a, b) = (rect_of(wire.from.rect), rect_of(wire.to.rect));
    let same = |x: Rectangle, y: Rectangle| {
        (x.x - y.x).abs() < 1.0
            && (x.y - y.y).abs() < 1.0
            && (x.width - y.width).abs() < 1.0
            && (x.height - y.height).abs() < 1.0
    };
    let resized = |x: Rectangle, y: Rectangle| {
        (x.width - y.width).abs() > 1.0 || (x.height - y.height).abs() > 1.0
    };
    moves
        .iter()
        .filter(|step| step.role == Role::Stay && resized(step.from, step.to))
        .filter(|step| {
            let host = if old { step.from } else { step.to };
            (holds(host, a) || same(host, a)) && (holds(host, b) || same(host, b))
        })
        .min_by(|x, y| {
            let area = |step: &&Move| {
                let r = if old { step.from } else { step.to };
                r.width * r.height
            };
            area(x).total_cmp(&area(y))
        })
        .map(|step| (step.from, step.to))
}

/// The lines of the glide from `old` to `new`, whose boxes are `moves`.
///
/// Each line finds its partner by a lookup, not by a walk through the
/// other picture's lines: a tree of some thousand boxes has as many
/// lines, and a walk for each of them, asking for each pair which boxes
/// stand for its ends, took a quarter of a minute where this takes
/// milliseconds.
pub fn plan(old: &Map, new: &Map, moves: &[Move]) -> Glide {
    // The box each end stands as, asked once for a name; a mark by its
    // place, line by line.
    let stood = |wires: &'_ [Wire], old: bool| {
        let mut names: HashMap<String, String> = HashMap::new();
        for name in wires.iter().flat_map(|w| [&w.key.from, &w.key.to]) {
            if !is_mark(name) && !names.contains_key(name) {
                names.insert(name.clone(), stands_for(name, moves, old));
            }
        }
        names
    };
    let (old_names, new_names) = (stood(&old.wires, true), stood(&new.wires, false));
    let end = |name: &String, rect: omaspec_uml::graph::Rect, old: bool| {
        let names = if old { &old_names } else { &new_names };
        match names.get(name) {
            Some(stood) => stood.clone(),
            None => stands_for(&mark_named(name, rect, moves, old), moves, old),
        }
    };
    let ends = |wire: &Wire, old: bool| {
        (
            end(&wire.key.from, wire.from.rect, old),
            end(&wire.key.to, wire.to.rect, old),
        )
    };
    // The new picture's lines by their key and by the boxes their ends
    // stand as, each list in the order of the lines.
    let mut by_key: HashMap<&omaspec_uml::hand::Key, Vec<usize>> = HashMap::new();
    let mut by_ends: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (at, wire) in new.wires.iter().enumerate() {
        by_key.entry(&wire.key).or_default().push(at);
        by_ends.entry(ends(wire, false)).or_default().push(at);
    }
    // The old picture's first line between two such boxes.
    let mut was_by_ends: HashMap<(String, String), usize> = HashMap::new();
    for (at, wire) in old.wires.iter().enumerate() {
        was_by_ends.entry(ends(wire, true)).or_insert(at);
    }

    let mut used = vec![false; new.wires.len()];
    let mut lines = Vec::with_capacity(old.wires.len().max(new.wires.len()));
    for wire in &old.wires {
        let partner = pick(by_key.get(&wire.key), &used)
            .or_else(|| pick(by_ends.get(&ends(wire, true)), &used));
        lines.push(match partner {
            Some(at) => {
                used[at] = true;
                Line::between(wire, &new.wires[at])
            }
            None => Line::folding(wire, moves).unwrap_or_else(|| Line::leaving(wire, moves)),
        });
    }
    for (at, wire) in new.wires.iter().enumerate() {
        if used[at] {
            continue;
        }
        // One line became several: each comes from the one it was.
        let was = was_by_ends.get(&ends(wire, false));
        lines.push(match was {
            Some(&w) => Line::between(&old.wires[w], wire),
            None => Line::folding(wire, moves).unwrap_or_else(|| Line::arriving(wire, moves)),
        });
    }
    Glide { lines }
}

/// The first of the lines `fitting` not taken yet, else the first of
/// them, so several lines may travel to the one they become.
fn pick(fitting: Option<&Vec<usize>>, used: &[bool]) -> Option<usize> {
    let fitting = fitting?;
    fitting
        .iter()
        .copied()
        .find(|&at| !used[at])
        .or_else(|| fitting.first().copied())
}

/// [`plan`] as it was first written, a walk for every line: what the
/// lookups must give too.
#[cfg(test)]
fn plan_by_walking(old: &Map, new: &Map, moves: &[Move]) -> Glide {
    let named = |name: &str, rect: omaspec_uml::graph::Rect, old: bool| {
        let name = if is_mark(name) {
            mark_named(name, rect, moves, old)
        } else {
            name.to_owned()
        };
        stands_for(&name, moves, old)
    };
    let alike = |a: &Wire, b: &Wire| {
        named(&a.key.from, a.from.rect, true) == named(&b.key.from, b.from.rect, false)
            && named(&a.key.to, a.to.rect, true) == named(&b.key.to, b.to.rect, false)
    };
    let mut used = vec![false; new.wires.len()];
    let mut lines = Vec::with_capacity(old.wires.len().max(new.wires.len()));
    for wire in &old.wires {
        let partner = pick_by_walking(&new.wires, &used, |w| w.key == wire.key)
            .or_else(|| pick_by_walking(&new.wires, &used, |w| alike(wire, w)));
        lines.push(match partner {
            Some(at) => {
                used[at] = true;
                Line::between(wire, &new.wires[at])
            }
            None => Line::folding(wire, moves).unwrap_or_else(|| Line::leaving(wire, moves)),
        });
    }
    for (at, wire) in new.wires.iter().enumerate() {
        if used[at] {
            continue;
        }
        // One line became several: each comes from the one it was.
        let was = old.wires.iter().find(|w| alike(w, wire));
        lines.push(match was {
            Some(w) => Line::between(w, wire),
            None => Line::folding(wire, moves).unwrap_or_else(|| Line::arriving(wire, moves)),
        });
    }
    Glide { lines }
}

/// The first of `wires` that `fits`: one not taken yet, else any, so
/// several lines may travel to the one they become.
#[cfg(test)]
fn pick_by_walking(wires: &[Wire], used: &[bool], fits: impl Fn(&Wire) -> bool) -> Option<usize> {
    let fitting = |(at, wire): (usize, &Wire)| fits(wire).then_some(at);
    wires
        .iter()
        .enumerate()
        .filter(|&(at, _)| !used[at])
        .find_map(fitting)
        .or_else(|| wires.iter().enumerate().find_map(fitting))
}

/// The box that stands for `name` in both pictures: itself when it is in
/// both, else the smallest box in both that holds it, in the old picture
/// when `old`, in the new one otherwise.
fn stands_for(name: &str, moves: &[Move], old: bool) -> String {
    let Some(step) = moves.iter().find(|step| step.name == name) else {
        return name.to_owned();
    };
    if step.role == Role::Stay {
        return name.to_owned();
    }
    let side = |step: &Move| if old { step.from } else { step.to };
    let inner = side(step);
    moves
        .iter()
        .filter(|step| step.role == Role::Stay && holds(side(step), inner))
        .min_by(|a, b| {
            let (a, b) = (side(a), side(b));
            (a.width * a.height).total_cmp(&(b.width * b.height))
        })
        .map_or_else(|| name.to_owned(), |step| step.name.clone())
}

/// Whether `name` is a start, an end or a history: `[*]`, `[H]`, `[H*]`,
/// the same in every key wherever it sits.
fn is_mark(name: &str) -> bool {
    name.starts_with('[')
}

/// The glide's name of the mark `name` that a line's end meets at `rect`,
/// in the old picture or the new one ([`Move::name`]: `end:Hungry:0`);
/// `name` itself where no mark of the glide lies there.
fn mark_named(name: &str, rect: omaspec_uml::graph::Rect, moves: &[Move], old: bool) -> String {
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    moves
        .iter()
        .filter(|step| match step.role {
            Role::Stay => true,
            Role::Leave => old,
            Role::Arrive => !old,
        })
        .find(|step| {
            let at = if old { step.from } else { step.to };
            near(at.x, rect.x)
                && near(at.y, rect.y)
                && near(at.width, rect.w)
                && near(at.height, rect.h)
        })
        .map_or_else(|| name.to_owned(), |step| step.name.clone())
}

fn holds(outer: Rectangle, inner: Rectangle) -> bool {
    inner.x >= outer.x - 0.5
        && inner.y >= outer.y - 0.5
        && inner.x + inner.width <= outer.x + outer.width + 0.5
        && inner.y + inner.height <= outer.y + outer.height + 0.5
        && inner.width * inner.height < outer.width * outer.height
}

/// `points` as `n` points spaced evenly along them; the ends stay.
fn resample(points: &[(f32, f32)], n: usize) -> Vec<(f32, f32)> {
    if points.len() < 2 || n < 2 {
        return points.to_vec();
    }
    let mut along = Vec::with_capacity(points.len());
    let mut total = 0.0;
    along.push(0.0);
    for pair in points.windows(2) {
        total += ((pair[1].0 - pair[0].0).powi(2) + (pair[1].1 - pair[0].1).powi(2)).sqrt();
        along.push(total);
    }
    if total <= 0.0 {
        return vec![points[0]; n];
    }
    let mut out = Vec::with_capacity(n);
    let mut segment = 0;
    for i in 0..n {
        let at = total * i as f32 / (n - 1) as f32;
        while segment + 2 < along.len() && along[segment + 1] < at {
            segment += 1;
        }
        let (a, b) = (along[segment], along[segment + 1]);
        let share = if b > a {
            ((at - a) / (b - a)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (p, q) = (points[segment], points[segment + 1]);
        out.push((lerp(p.0, q.0, share), lerp(p.1, q.1, share)));
    }
    out
}

/// Where the pictures lie for one frame of the glide.
pub struct Sheets<'a> {
    /// The old picture and the new one, sheets of their parts where they
    /// mark them ([`super::sheet::sheet`]): a line's words come from them.
    pub pictures: (&'a Raster, &'a Raster),
    /// How far the glide is, and how far the old picture has gone and the
    /// new one has come.
    pub t: f32,
    pub out: f32,
    pub inn: f32,
    /// The old picture's sheet and size, and the new one's.
    pub old: (Rectangle, Size),
    pub new: (Rectangle, Size),
    /// The easing sheet, for lines that go or come.
    pub paper: Rectangle,
    /// What an empty mark is filled with.
    pub paper_color: Color,
}

/// One mark to draw: its points on screen, whether it closes, its fill
/// and how strong it is.
struct Mark {
    points: Vec<Point>,
    closed: bool,
    fill: HeadFill,
    alpha: f32,
    /// Its own color, where its head has one; else its line's.
    color: Option<Color>,
}

/// Draws every line of `glide` where it is at `sheets.t`, its words
/// with it.
pub fn paint(frame: &mut Frame, local: Rectangle, glide: &Glide, sheets: &Sheets<'_>) {
    for line in &glide.lines {
        paint_line(frame, line, sheets);
    }
    // Lines that become one, or one that becomes several, share their
    // words: each is drawn once, with the first of them.
    let mut drawn: [HashSet<&str>; 2] = Default::default();
    for line in &glide.lines {
        for piece in 0..3 {
            let names = [0, 1].map(|side| {
                line.words[side][piece]
                    .as_deref()
                    .filter(|name| drawn[side].insert(name))
            });
            paint_words(frame, local, line, sheets, names);
        }
    }
}

/// A line's words, each a part of its own: from their old place to their
/// new one, the old words under the new ones fading in, as a box's are;
/// or going, or coming, with the line.
fn paint_words(
    frame: &mut Frame,
    local: Rectangle,
    line: &Line,
    s: &Sheets<'_>,
    [old, new]: [Option<&str>; 2],
) {
    let old = old.and_then(|name| s.pictures.0.part(name));
    let new = new.and_then(|name| s.pictures.1.part(name));
    let place = |at: Rectangle, (paper, size): (Rectangle, Size)| {
        let (kx, ky) = (
            paper.width / size.width.max(1e-3),
            paper.height / size.height.max(1e-3),
        );
        Rectangle::new(
            Point::new(paper.x + at.x * kx, paper.y + at.y * ky),
            Size::new(at.width * kx, at.height * ky),
        )
    };
    let (from, to) = match (&line.from, &line.to) {
        (Some(_), Some(_)) => (s.old, s.new),
        (Some(_), None) if line.container.is_some() => (s.old, (s.paper, s.new.1)),
        (None, Some(_)) if line.container.is_some() => ((s.paper, s.old.1), s.new),
        _ => ((s.paper, s.old.1), (s.paper, s.new.1)),
    };
    let was = old.as_ref().map(|(_, at)| {
        let own = place(*at, from);
        if line.to.is_none()
            && let Some((c_from, c_to)) = line.container
        {
            return tuck_word(own, c_from, c_to, s, true);
        }
        own
    });
    let is = new.as_ref().map(|(_, at)| {
        let own = place(*at, to);
        if line.from.is_none()
            && let Some((c_from, c_to)) = line.container
        {
            return tuck_word(own, c_from, c_to, s, false);
        }
        own
    });
    // Where the words are now: on their way between where they were and
    // where they go, the old and the new words on the same place, so the
    // same words cover each other.
    let between = |own: Rectangle| match (was, is) {
        (Some(was), Some(is)) => Rectangle::new(
            Point::new(lerp(was.x, is.x, s.t), lerp(was.y, is.y, s.t)),
            Size::new(
                lerp(was.width, is.width, s.t),
                lerp(was.height, is.height, s.t),
            ),
        ),
        _ => own,
    };
    // Words the line keeps: the old under the new ones as they come. Words
    // it loses go with the old picture, words it gains come with the new.
    let (old_alpha, new_alpha) = match (&line.from, &line.to, line.fold) {
        (_, _, Some(_)) => return,
        (Some(_), Some(_), _) if old.is_some() && new.is_some() => {
            (if s.t < 1.0 { 1.0 } else { 0.0 }, s.t)
        }
        (Some(_), Some(_), _) => (s.out, s.inn),
        (Some(_), None, _) => (s.out, 0.0),
        (None, Some(_), _) => (0.0, s.inn),
        (None, None, _) => return,
    };
    for ((part, own), alpha) in [(old.zip(was), old_alpha), (new.zip(is), new_alpha)]
        .into_iter()
        .filter_map(|(drawn, alpha)| Some((drawn?, alpha)))
    {
        let dest = between(own);
        let Some(limit) = dest.intersection(&local) else {
            continue;
        };
        let blit = super::sprite::Blit {
            raster: &part.0,
            src: part.1,
            dest,
            limit,
            alpha,
        };
        super::sprite::blit(frame, local, &blit);
    }
}

fn paint_line(frame: &mut Frame, line: &Line, s: &Sheets) {
    let scale = |(paper, size): (Rectangle, Size)| paper.width / size.width.max(1e-3);
    let (points, marks, alpha, k) = match (&line.from, &line.to) {
        (Some(from), Some(to)) => {
            let a = onto_all(&from.points, s.old);
            let b = onto_all(&to.points, s.new);
            // A link that folds away is there while the old picture is,
            // and has shrunk when that is gone; one that unfolds grows
            // as the new picture comes.
            let (way, alpha) = match line.fold {
                Some(Role::Leave) => (1.0 - s.out, s.out),
                Some(Role::Arrive) => (s.inn, s.inn),
                _ => (s.t, 1.0),
            };
            let points = a
                .iter()
                .zip(&b)
                .map(|(&p, &q)| lerp_point(p, q, way))
                .collect();
            let mut marks = marks_between(from, to, s, way);
            // A folding link's marks fade with it.
            for mark in &mut marks {
                mark.alpha = mark.alpha.min(alpha);
            }
            let k = lerp(scale(s.old), scale(s.new), s.t);
            (points, marks, alpha, k)
        }
        (Some(from), None) => {
            if let Some((was, is)) = line.container {
                let (c0, c_now, factor) = container_step(was, is, s, true);
                let map_pt = |p: Point| {
                    Point::new(
                        c_now.x + (p.x - c0.x) * factor,
                        c_now.y + (p.y - c0.y) * factor,
                    )
                };
                let points = onto_all(&from.points, s.old)
                    .into_iter()
                    .map(map_pt)
                    .collect();
                let marks = marks_on(&from.heads, s.old, s.out)
                    .into_iter()
                    .map(|mut m| {
                        m.points = m.points.into_iter().map(map_pt).collect();
                        m
                    })
                    .collect();
                (points, marks, s.out, scale(s.old) * factor)
            } else {
                let sheet = (s.paper, s.old.1);
                let marks = marks_on(&from.heads, sheet, s.out);
                (onto_all(&from.points, sheet), marks, s.out, scale(sheet))
            }
        }
        (None, Some(to)) => {
            if let Some((was, is)) = line.container {
                let (c0, c_now, factor) = container_step(was, is, s, false);
                let map_pt = |p: Point| {
                    Point::new(
                        c_now.x + (p.x - c0.x) * factor,
                        c_now.y + (p.y - c0.y) * factor,
                    )
                };
                let points = onto_all(&to.points, s.new)
                    .into_iter()
                    .map(map_pt)
                    .collect();
                let marks = marks_on(&to.heads, s.new, s.inn)
                    .into_iter()
                    .map(|mut m| {
                        m.points = m.points.into_iter().map(map_pt).collect();
                        m
                    })
                    .collect();
                (points, marks, s.inn, scale(s.new) * factor)
            } else {
                let sheet = (s.paper, s.new.1);
                let marks = marks_on(&to.heads, sheet, s.inn);
                (onto_all(&to.points, sheet), marks, s.inn, scale(sheet))
            }
        }
        (None, None) => return,
    };
    if alpha <= 0.02 || points.len() < 2 {
        return;
    }
    let (from, to) = line.colors;
    let ink = Color::from_rgb(
        lerp(from.r, to.r, s.t),
        lerp(from.g, to.g, s.t),
        lerp(from.b, to.b, s.t),
    );
    let color = Color { a: alpha, ..ink };
    let path = polyline(&points, false);
    let segments;
    let mut stroke = Stroke::default()
        .with_color(color)
        .with_width((line.width * k).max(0.75));
    if let Some((on, off)) = line.dash {
        segments = [on * k, off * k];
        stroke = Stroke {
            line_dash: LineDash {
                segments: &segments,
                offset: 0,
            },
            ..stroke
        };
    }
    frame.stroke(&path, stroke);
    let rim = Stroke::default().with_width((line.width.min(1.5) * k).max(0.75));
    for mark in marks {
        if mark.alpha <= 0.02 || mark.points.len() < 2 {
            continue;
        }
        let ink = Color {
            a: mark.alpha,
            ..mark.color.unwrap_or(ink)
        };
        let path = polyline(&mark.points, mark.closed);
        match mark.fill {
            HeadFill::Ink if mark.closed => frame.fill(&path, ink),
            HeadFill::Paper if mark.closed => frame.fill(
                &path,
                Color {
                    a: mark.alpha,
                    ..s.paper_color
                },
            ),
            _ => {}
        }
        frame.stroke(&path, rim.with_color(ink));
    }
}

/// The marks of a line that stays: each eased `way` from its old place to
/// its new one when old and new are alike, else the old ones going and
/// the new ones coming.
fn marks_between(from: &Shape, to: &Shape, s: &Sheets, way: f32) -> Vec<Mark> {
    let alike = from.heads.len() == to.heads.len()
        && from.heads.iter().zip(&to.heads).all(|(a, b)| {
            a.points.len() == b.points.len() && a.closed == b.closed && a.fill == b.fill
        });
    if alike {
        return from
            .heads
            .iter()
            .zip(&to.heads)
            .map(|(a, b)| {
                let (old, new) = (onto_all(&a.points, s.old), onto_all(&b.points, s.new));
                Mark {
                    points: old
                        .iter()
                        .zip(&new)
                        .map(|(&p, &q)| lerp_point(p, q, way))
                        .collect(),
                    closed: a.closed,
                    fill: a.fill,
                    alpha: 1.0,
                    color: own_color(if way < 0.5 { a } else { b }),
                }
            })
            .collect();
    }
    let mut marks = marks_on(&from.heads, s.old, 1.0 - s.t);
    marks.extend(marks_on(&to.heads, s.new, s.t));
    marks
}

fn marks_on(heads: &[Head], sheet: (Rectangle, Size), alpha: f32) -> Vec<Mark> {
    heads
        .iter()
        .map(|head| Mark {
            points: onto_all(&head.points, sheet),
            closed: head.closed,
            fill: head.fill,
            alpha,
            color: own_color(head),
        })
        .collect()
}

fn polyline(points: &[Point], closed: bool) -> Path {
    Path::new(|b| {
        for (i, &p) in points.iter().enumerate() {
            if i == 0 {
                b.move_to(p);
            } else {
                b.line_to(p);
            }
        }
        if closed {
            b.close();
        }
    })
}

/// `points` of a picture of `size`, placed on `paper`.
fn onto_all(points: &[(f32, f32)], (paper, size): (Rectangle, Size)) -> Vec<Point> {
    let (kx, ky) = (
        paper.width / size.width.max(1e-3),
        paper.height / size.height.max(1e-3),
    );
    points
        .iter()
        .map(|&(x, y)| Point::new(paper.x + x * kx, paper.y + y * ky))
        .collect()
}

fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

fn lerp_point(from: Point, to: Point, t: f32) -> Point {
    Point::new(lerp(from.x, to.x, t), lerp(from.y, to.y, t))
}

fn onto_rect(rect: Rectangle, (paper, size): (Rectangle, Size)) -> Rectangle {
    let (kx, ky) = (
        paper.width / size.width.max(1e-3),
        paper.height / size.height.max(1e-3),
    );
    Rectangle::new(
        Point::new(paper.x + rect.x * kx, paper.y + rect.y * ky),
        Size::new(rect.width * kx, rect.height * ky),
    )
}

fn container_step(
    was: Rectangle,
    is: Rectangle,
    s: &Sheets<'_>,
    leaving: bool,
) -> (Point, Point, f32) {
    let old_parent = onto_rect(was, s.old);
    let new_parent = onto_rect(is, s.new);
    let parent_now = Rectangle::new(
        lerp_point(old_parent.position(), new_parent.position(), s.t),
        Size::new(
            lerp(old_parent.width, new_parent.width, s.t),
            lerp(old_parent.height, new_parent.height, s.t),
        ),
    );
    let (base, progress) = if leaving {
        (old_parent, 1.0 - s.out)
    } else {
        (new_parent, 1.0 - s.inn)
    };
    super::morph::container_xform(base, parent_now, progress)
}

fn tuck_word(
    own: Rectangle,
    was: Rectangle,
    is: Rectangle,
    s: &Sheets<'_>,
    leaving: bool,
) -> Rectangle {
    let (c0, c_now, k) = container_step(was, is, s, leaving);
    let cx = c_now.x + (own.center_x() - c0.x) * k;
    let cy = c_now.y + (own.center_y() - c0.y) * k;
    let w = own.width * k;
    let h = own.height * k;
    Rectangle::new(Point::new(cx - w / 2.0, cy - h / 2.0), Size::new(w, h))
}

#[cfg(test)]
mod tests {
    use super::*;
    use omaspec_uml::graph::Rect;
    use omaspec_uml::hand::{End, Key};

    fn wire(from: &str, to: &str, points: &[(f32, f32)]) -> Wire {
        let end = |x: f32, y: f32| End {
            rect: Rect {
                x,
                y,
                w: 40.0,
                h: 20.0,
            },
            flat: true,
        };
        Wire {
            key: Key {
                from: from.to_owned(),
                to: to.to_owned(),
                nth: 0,
            },
            line: None,
            points: points.to_vec(),
            path: points.to_vec(),
            from: end(points[0].0, points[0].1),
            to: end(points[points.len() - 1].0, points[points.len() - 1].1),
            entry: None,
            labels: Vec::new(),
            stroke: omaspec_uml::Stroke::new(omaspec_uml::Color::BLACK, 1.0),
            heads: Vec::new(),
            fixed: false,
            words: Default::default(),
        }
    }

    fn map(wires: Vec<Wire>) -> Map {
        Map {
            wires,
            ..Map::default()
        }
    }

    fn step(name: &str, from: Rectangle, to: Rectangle, role: Role) -> Move {
        Move {
            name: name.to_owned(),
            from,
            to,
            parts: Default::default(),
            role,
            anchored: false,
            looks: super::super::morph::Looks {
                fill: [Some([0.9; 3]); 2],
                ..Default::default()
            },
            into: None,
        }
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(w, h))
    }

    /// A picture of containers `c0`, `c1`, … with boxes in them and lines
    /// between the boxes, some twice; folding container `folded` takes
    /// its boxes away and ends their lines on the container.
    fn pictures(folded: usize) -> (Map, Map, Vec<Move>) {
        let boxes = |c: usize| (0..4).map(move |b| format!("c{c}b{b}"));
        let place =
            |c: usize, b: usize| rect(c as f32 * 200.0 + 10.0, b as f32 * 40.0 + 30.0, 40.0, 20.0);
        let around = |c: usize| rect(c as f32 * 200.0, 0.0, 180.0, 200.0);
        let line = |from: &str, to: &str, nth: usize| {
            let mut wire = wire(from, to, &[(0.0, 0.0), (nth as f32, 100.0)]);
            wire.key.nth = nth;
            wire
        };
        let mut old = Vec::new();
        let mut new = Vec::new();
        let mut moves = Vec::new();
        for c in 0..6 {
            moves.push(step(&format!("c{c}"), around(c), around(c), Role::Stay));
            for (b, name) in boxes(c).enumerate() {
                let role = if c == folded { Role::Leave } else { Role::Stay };
                moves.push(step(&name, place(c, b), place(c, b), role));
                // To the box below, twice from the first one, and across
                // to the next container.
                let below = format!("c{c}b{}", (b + 1) % 4);
                let across = format!("c{}b{b}", (c + 1) % 6);
                let twice = if b == 0 { 2 } else { 1 };
                for nth in 0..twice {
                    old.push(line(&name, &below, nth));
                    old.push(line(&name, &across, nth));
                }
                let stands = |name: &str| match name.strip_prefix(&format!("c{folded}b")) {
                    Some(_) => format!("c{folded}"),
                    None => name.to_owned(),
                };
                let (from, to, far) = (stands(&name), stands(&below), stands(&across));
                if from != to {
                    new.push(line(&from, &to, 0));
                }
                if b != 2 {
                    new.push(line(&from, &far, 0));
                }
            }
        }
        new.push(line("c1", "new", 0));
        moves.push(step(
            "new",
            rect(0.0, 300.0, 40.0, 20.0),
            rect(0.0, 300.0, 40.0, 20.0),
            Role::Arrive,
        ));
        (map(old), map(new), moves)
    }

    #[test]
    fn the_lookups_pair_the_lines_as_a_walk_through_them_did() {
        for folded in [0, 3, 9] {
            let (old, new, moves) = pictures(folded);
            // Folding, and unfolding: the pictures and the roles the other
            // way round.
            let back: Vec<Move> = moves
                .iter()
                .map(|step| Move {
                    role: match step.role {
                        Role::Leave => Role::Arrive,
                        Role::Arrive => Role::Leave,
                        Role::Stay => Role::Stay,
                    },
                    ..step.clone()
                })
                .collect();
            for (old, new, moves) in [(&old, &new, &moves), (&new, &old, &back)] {
                let fast = plan(old, new, moves);
                let slow = plan_by_walking(old, new, moves);
                assert!(fast.lines.len() > 40);
                assert_eq!(format!("{fast:?}"), format!("{slow:?}"), "folded {folded}");
            }
        }
    }

    #[test]
    fn a_tree_of_thousands_of_lines_is_planned_at_once() {
        let n = 3000;
        let name = |i: usize| format!("box{i}");
        let at = |i: usize| rect(i as f32 * 50.0, 0.0, 40.0, 20.0);
        let link = |i: usize| wire(&name(i / 2), &name(i), &[(0.0, 0.0), (i as f32, 60.0)]);
        // The last third of the boxes folds away.
        let kept = n * 2 / 3;
        let old = map((1..n).map(link).collect());
        let new = map((1..kept).map(link).collect());
        let moves: Vec<Move> = (0..n)
            .map(|i| {
                let role = if i < kept { Role::Stay } else { Role::Leave };
                step(&name(i), at(i), at(i), role)
            })
            .collect();
        let start = std::time::Instant::now();
        let glide = plan(&old, &new, &moves);
        let took = start.elapsed();
        assert_eq!(glide.lines.len(), n - 1);
        // Walking took a quarter of a minute for this; a slow machine
        // still plans it in a blink.
        assert!(took < std::time::Duration::from_secs(2), "{took:?}");
    }

    #[test]
    fn a_line_in_both_pictures_travels_and_the_others_go_or_come() {
        let old = map(vec![
            wire("A", "B", &[(0.0, 0.0), (0.0, 100.0)]),
            wire("A", "C", &[(0.0, 0.0), (100.0, 100.0)]),
        ]);
        let new = map(vec![
            wire("A", "B", &[(0.0, 0.0), (50.0, 100.0)]),
            wire("B", "C", &[(50.0, 100.0), (100.0, 100.0)]),
        ]);
        let glide = plan(&old, &new, &[]);
        assert_eq!(glide.lines.len(), 3);
        assert!(glide.lines[0].from.is_some() && glide.lines[0].to.is_some());
        assert!(glide.lines[1].from.is_some() && glide.lines[1].to.is_none());
        assert!(glide.lines[2].from.is_none() && glide.lines[2].to.is_some());
    }

    #[test]
    fn lines_into_a_folded_container_travel_onto_its_box() {
        // Brewing held Heating and Pouring; folded, both lines from Idle
        // end on Brewing, drawn once.
        let brewing_old = rect(0.0, 100.0, 300.0, 200.0);
        let brewing_new = rect(0.0, 100.0, 120.0, 40.0);
        let moves = [
            step(
                "Idle",
                rect(0.0, 0.0, 60.0, 30.0),
                rect(0.0, 0.0, 60.0, 30.0),
                Role::Stay,
            ),
            step("Brewing", brewing_old, brewing_new, Role::Stay),
            step(
                "Heating",
                rect(20.0, 150.0, 60.0, 30.0),
                rect(20.0, 150.0, 60.0, 30.0),
                Role::Leave,
            ),
            step(
                "Pouring",
                rect(200.0, 150.0, 60.0, 30.0),
                rect(200.0, 150.0, 60.0, 30.0),
                Role::Leave,
            ),
        ];
        let old = map(vec![
            wire("Idle", "Heating", &[(30.0, 30.0), (50.0, 150.0)]),
            wire("Idle", "Pouring", &[(30.0, 30.0), (230.0, 150.0)]),
        ]);
        let new = map(vec![wire(
            "Idle",
            "Brewing",
            &[(30.0, 30.0), (60.0, 100.0)],
        )]);
        let glide = plan(&old, &new, &moves);
        assert_eq!(glide.lines.len(), 2, "both travel to the one line");
        for line in &glide.lines {
            let to = line.to.as_ref().expect("stays");
            assert_eq!(*to.points.last().unwrap(), (60.0, 100.0));
        }
        // Unfolded again: the one line becomes two, each from it.
        let back = plan(
            &new,
            &old,
            &moves.map(|s| Move {
                from: s.to,
                to: s.from,
                role: match s.role {
                    Role::Leave => Role::Arrive,
                    other => other,
                },
                ..s
            }),
        );
        assert_eq!(back.lines.len(), 2);
        assert!(
            back.lines
                .iter()
                .all(|l| l.from.is_some() && l.to.is_some())
        );
    }

    #[test]
    fn a_line_is_resampled_evenly_with_its_ends_kept() {
        let points = resample(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], 5);
        assert_eq!(points.len(), 5);
        assert_eq!(points[0], (0.0, 0.0));
        assert_eq!(points[4], (10.0, 10.0));
        assert!((points[2].0 - 10.0).abs() < 1e-4 && points[2].1.abs() < 1e-4);
        assert!((points[1].0 - 5.0).abs() < 1e-4);
    }

    #[test]
    fn a_link_of_a_tree_shrinks_into_the_box_above_when_its_box_folds_away() {
        let rect = |x: f32, y: f32| Rectangle::new(Point::new(x, y), Size::new(60.0, 30.0));
        let mut link = wire("Docs", "API", &[(30.0, 30.0), (30.0, 60.0), (50.0, 60.0)]);
        link.fixed = true;
        let old = Map {
            wires: vec![link],
            ..Map::default()
        };
        // Docs stays and moves 100 to the right; API goes into it.
        let moves = [
            step("Docs", rect(0.0, 0.0), rect(100.0, 0.0), Role::Stay),
            Move {
                into: Some(Into::Tree(rect(0.0, 0.0), rect(100.0, 0.0))),
                ..step("API", rect(50.0, 45.0), rect(50.0, 45.0), Role::Leave)
            },
        ];
        let glide = plan(&old, &Map::default(), &moves);
        let line = &glide.lines[0];
        assert_eq!(line.fold, Some(Role::Leave));
        // Every point ends where the link left Docs, in the new picture.
        let to = line.to.as_ref().unwrap();
        assert!(
            to.points.iter().all(|&p| p == (130.0, 30.0)),
            "{:?}",
            to.points
        );
        // A line of a graph diagram that goes fades where it is.
        let mut old = old;
        old.wires[0].fixed = false;
        assert_eq!(plan(&old, &Map::default(), &moves).lines[0].fold, None);
    }
}
