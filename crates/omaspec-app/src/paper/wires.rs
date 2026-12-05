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

mod tail;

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
    /// Its ends inside a container that folds or unfolds, cut off it
    /// ([`tail::cut`]): `from` and `to` are what lies outside.
    pub tails: Vec<tail::Tail>,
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
            tails: Vec::new(),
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

/// The lines of the glide from `old` to `new`, whose boxes are `moves`,
/// each whole: for a page that draws them itself
/// ([`super::headless::fold_glide`]).
pub fn plan(old: &Map, new: &Map, moves: &[Move]) -> Glide {
    planned(old, new, moves, None)
}

/// [`plan`] for the pane, which has the sheets of the two pictures: a
/// line into a container that folds is cut where it enters it, and its
/// end inside goes with what the container holds ([`tail::cut`]).
pub fn plan_on(old: &Map, new: &Map, moves: &[Move], sheets: (&Raster, &Raster)) -> Glide {
    planned(old, new, moves, Some(sheets))
}

/// Each line finds its partner by a lookup, not by a walk through the
/// other picture's lines: a tree of some thousand boxes has as many
/// lines, and a walk for each of them, asking for each pair which boxes
/// stand for its ends, took a quarter of a minute where this takes
/// milliseconds.
fn planned(old: &Map, new: &Map, moves: &[Move], sheets: Option<(&Raster, &Raster)>) -> Glide {
    let between = |was: &Wire, is: &Wire| {
        let line = Line::between(was, is);
        match sheets {
            Some(sheets) => tail::cut(line, was, is, moves, sheets),
            None => line,
        }
    };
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
                between(wire, &new.wires[at])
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
            Some(&w) => between(&old.wires[w], wire),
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
            paint_words(frame, local, line, sheets, piece, names);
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
    piece: usize,
    [old, new]: [Option<&str>; 2],
) {
    let old = old.and_then(|name| s.pictures.0.part(name));
    let new = new.and_then(|name| s.pictures.1.part(name));
    // Words beside an end that is cut off the line go as that end does.
    if let Some(tail) = line.tails.iter().find(|tail| tail.beside(piece)) {
        tail.paint_words(frame, local, s, [old, new]);
        return;
    }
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
    tail::paint(frame, line, s, ink, stroke, rim);
    paint_marks(frame, marks, ink, s.paper_color, rim);
}

/// Draws `marks`, each in its own color or else in `ink`, an empty one
/// filled with `paper`.
fn paint_marks(frame: &mut Frame, marks: Vec<Mark>, ink: Color, paper: Color, rim: Stroke<'_>) {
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
                    ..paper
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
mod tests;
