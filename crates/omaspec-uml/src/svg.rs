//! A small SVG writer: shapes on layers, text from measured [`Block`]s,
//! the size taken from what was drawn.

use std::borrow::Cow;
use std::fmt::Write as _;

use crate::color::{Color, Paint};
use crate::common::Scale;
use crate::map::Fit;
use crate::sketch::{self, Hand, Outline};
use crate::text::{Block, Family, Icon, Line, Link, Picture, TABLE_PAD, TableRow};

mod parts;
#[cfg(test)]
mod tests;
mod text;

pub use parts::*;
use parts::{name_first, sync};
/// Drawing order, back to front.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Background,
    Lifelines,
    Frames,
    /// The lines of a graph diagram with the marks at their ends, in a
    /// group of their own ([`LINES`]): a pane that glides the boxes to a
    /// new layout draws the lines itself meanwhile, over a picture without
    /// them ([`without_lines`]).
    Lines,
    Bars,
    Front,
}

const LAYERS: usize = 6;

/// The id of the group that holds the [`Layer::Lines`].
pub const LINES: &str = "lines";

/// What a group of a part starts with: a box, a mark or a line's words,
/// drawn so a page can find it and the pane can glide it on its own
/// ([`Canvas::part`], docs/adr/0029, docs/adr/0037). Each of its groups
/// carries its name as a class, the first of its shape also as its id.
pub const PART: &str = r#"<g class=""#;

/// The id of the group that holds a chart's grid: lines that only guide
/// the eye, drawn faint on purpose, as PlantUML draws them. A check of
/// how well a picture reads leaves them out.
pub const GRID: &str = "grid";

/// The id of the group around an icon drawn in a line of text: it is
/// seen as the words beside it are, against what lies under it. The
/// picture's first icon has it, the next `icon-2`, `icon-3`, … in the
/// order drawn, so no icon's id repeats ([`is_icon`]).
pub const ICON: &str = "icon";

/// The start of the id of the group around the circle before a class's
/// name and its letter (`spot-Book`): a mark of its kind, which no line
/// writes, so a click on it is a click on its box.
pub const SPOT: &str = "spot-";

/// Whether `id` is that of an icon's group: [`ICON`], or it with a number.
pub fn is_icon(id: &str) -> bool {
    match id.strip_prefix(ICON) {
        Some("") => true,
        Some(rest) => rest
            .strip_prefix('-')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())),
        None => false,
    }
}

/// The face a diagram's words are set in unless it names another: Inter,
/// shipped with the program (`omaspec-render/fonts`), so a picture looks
/// the same on every machine and its words are measured in the face they
/// are drawn in ([`crate::metrics`]).
pub const FACE: &str = "Inter";

/// The handwriting face a sketched diagram's words are set in. Measured
/// widths stay those of the canvas font; each run is locked to its width.
pub const HAND_FONT: &str = "Excalifont";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub color: Color,
    pub width: f32,
    pub dash: Option<(f32, f32)>,
}

impl Stroke {
    pub fn new(color: Color, width: f32) -> Stroke {
        Stroke {
            color,
            width,
            dash: None,
        }
    }

    pub fn dashed(self, on: f32, off: f32) -> Stroke {
        Stroke {
            dash: Some((on, off)),
            ..self
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// A box a gradient runs over: x, y, width and height.
pub type Span = (f32, f32, f32, f32);

pub struct Canvas {
    layers: [String; LAYERS],
    /// The font family as written in the SVG.
    font: String,
    family: Family,
    monochrome: bool,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    scale: Option<Scale>,
    /// The sketch look ([`crate::sketch`]), when the diagram asks for it.
    sketch: Option<Sketch>,
    /// The boxes cast a shadow (`skinparam shadowing true`).
    shadows: bool,
    /// The shadows of each layer's shapes, drawn under that layer.
    shades: [String; LAYERS],
    /// The parts are marked: in every picture, not in one inside a note.
    marks_parts: bool,
    /// Its elements are named, but it is drawn as a whole ([`NAMED`]).
    whole: bool,
    /// The layer a part's id goes on where it is not its first
    /// ([`Self::id_on`]), by the part's id.
    id_layers: std::collections::HashMap<String, usize>,
    /// The zero-based source line of each part that carries one
    /// (`data-source-line` on its SVG `<g>` groups, REQ-240).
    part_lines: std::collections::HashMap<String, usize>,
    /// The part being drawn: its groups' class ([`part_id`]).
    part: Option<String>,
    /// How many icons have been drawn: the next one's id ([`ICON`]).
    icons: usize,
    /// For each layer, the part whose group is open there, among its
    /// shapes and among its shadows.
    open: [Option<String>; LAYERS],
    open_shades: [Option<String>; LAYERS],
    /// The part drawn when each link still open was opened.
    links: Vec<Option<String>>,
    /// The line of the source whose words are being drawn ([`Self::tie`]).
    tie: Option<usize>,
    /// Where a rule in the words drawn reaches ([`Self::across`]).
    across: Option<(f32, f32)>,
    /// The faces the skin gives its elements ([`Self::faces`]).
    faces: Vec<String>,
    /// The gradient a fill takes while one is set ([`Self::gradient`]).
    gradient: Option<String>,
    /// Every gradient filled with, each once, by its id, and the box it
    /// runs over where that is not each shape's own ([`Self::gradient_over`]).
    gradients: Vec<(String, crate::color::Gradient, Option<Span>)>,
    /// The gradient the page runs as ([`Self::page_gradient`]).
    page: Option<crate::color::Gradient>,
    /// The words drawn for a line, each where it stands.
    ties: Vec<crate::map::Tied>,
    /// Words are being drawn again ([`Self::echo`]), and where such were.
    echo: bool,
    echoes: Vec<crate::graph::Rect>,
    /// Shapes without words, each with the line that draws it.
    shapes: Vec<crate::map::Tied>,
    /// The parts written on one line alone ([`Self::part_on`]).
    written: Vec<(String, usize)>,
    /// Words with an emoji were drawn in monochrome: the picture defines
    /// the filter that grays them ([`GRAY`]).
    grayed: bool,
}

/// How far a shadow lies to the right of its shape and below it.
const SHADOW: f32 = 3.0;
/// A shape smaller than this casts none: an arrowhead, a mark on a line.
const SHADOW_FROM: f32 = 14.0;

/// What the sketch look seeds the next shape with.
#[derive(Debug, Clone, Copy, Default)]
struct Sketch {
    /// The element being drawn, by its name.
    name: Option<u64>,
    /// Shapes of that element drawn so far.
    count: u64,
    /// Inside [`Canvas::plain`]: this shape stays as it is.
    plain: bool,
}

/// The kinds of shape, for a seed from a shape's own form.
mod form {
    pub const RECT: u8 = 1;
    pub const LINE: u8 = 2;
    pub const POLYGON: u8 = 3;
    pub const POLYLINE: u8 = 4;
    pub const PATH: u8 = 5;
    pub const ELLIPSE: u8 = 6;
}

impl Canvas {
    pub fn new(font: &str, monochrome: bool) -> Canvas {
        Canvas {
            layers: Default::default(),
            font: font.to_owned(),
            family: Family::of(font),
            monochrome,
            left: f32::INFINITY,
            top: f32::INFINITY,
            right: f32::NEG_INFINITY,
            bottom: f32::NEG_INFINITY,
            scale: None,
            sketch: None,
            shadows: false,
            shades: Default::default(),
            // Every picture marks its parts (docs/adr/0037), but one drawn
            // inside another's note: its names are not the picture's.
            marks_parts: !crate::embedded::inside(),
            whole: false,
            id_layers: std::collections::HashMap::new(),
            part_lines: std::collections::HashMap::new(),
            part: None,
            icons: 0,
            open: Default::default(),
            open_shades: Default::default(),
            links: Vec::new(),
            tie: None,
            across: None,
            faces: Vec::new(),
            gradient: None,
            gradients: Vec::new(),
            page: None,
            ties: Vec::new(),
            echo: false,
            echoes: Vec::new(),
            shapes: Vec::new(),
            grayed: false,
            written: Vec::new(),
        }
    }

    /// Names the elements drawn, but draws the picture as a whole: a pane
    /// fades it and a build uncovers it from the top down ([`NAMED`]).
    pub fn whole(&mut self) {
        self.whole = true;
    }

    /// Gives the id of the part called `name` to its first group in
    /// `layer`, where its shape is, rather than to its first of all: a
    /// participant's head, not the lifeline drawn under it.
    pub fn id_on(&mut self, name: &str, layer: Layer) {
        if self.marks_parts && !name.is_empty() {
            self.id_layers.insert(part_id(name), layer as usize);
        }
    }

    /// Draws with `paint` the part called `name`: a box, a mark or a line's
    /// words. When the parts are marked, what it draws on each layer lies
    /// in a group of that part, `<g class="…">`, its name as an id and a
    /// class may stand ([`part_id`]), the first group of its shape with
    /// the name as its id too; a part drawn within it is a part of its own. A
    /// link is opened within the part, not around it; a part drawn within
    /// a link opened within another part is drawn as that one, so the link
    /// closes inside its group. A box without a name, which the map does
    /// not name either, is no part of its own.
    fn part_with_id<T>(&mut self, id: String, paint: impl FnOnce(&mut Canvas) -> T) -> T {
        if !self.marks_parts || id.is_empty() || self.links.iter().any(Option::is_some) {
            return paint(self);
        }
        let before = self.part.replace(id);
        let painted = paint(self);
        self.part = before;
        painted
    }

    pub fn part<T>(&mut self, name: &str, paint: impl FnOnce(&mut Canvas) -> T) -> T {
        if !self.marks_parts || name.is_empty() || self.links.iter().any(Option::is_some) {
            return paint(self);
        }
        self.part_with_id(part_id(name), paint)
    }

    /// Records zero-based `line` as the source line of the part `name`
    /// (`data-source-line` on its SVG `<g>` groups, REQ-240). [`crate::NO_LINE`]
    /// is ignored.
    pub fn source_line(&mut self, name: &str, line: usize) {
        if self.marks_parts && !name.is_empty() && line != crate::NO_LINE {
            self.part_lines.entry(part_id(name)).or_insert(line);
        }
    }

    /// [`Self::part`], also tagging the part's SVG group(s) with
    /// `data-source-line` when `line` is known (REQ-240).
    pub fn part_at<T>(
        &mut self,
        name: &str,
        line: Option<usize>,
        paint: impl FnOnce(&mut Canvas) -> T,
    ) -> T {
        if !self.marks_parts || name.is_empty() {
            return paint(self);
        }
        let id = part_id(name);
        if let Some(line) = line
            && line != crate::NO_LINE
        {
            self.part_lines.entry(id.clone()).or_insert(line);
        }
        self.part_with_id(id, paint)
    }

    /// [`Self::part`], the part written on `line` alone: a build sets it
    /// down there ([`crate::map::Map::written`]) and its SVG group carries
    /// `data-source-line` (REQ-240).
    pub fn part_on<T>(
        &mut self,
        name: &str,
        line: usize,
        paint: impl FnOnce(&mut Canvas) -> T,
    ) -> T {
        if !self.marks_parts || name.is_empty() {
            return paint(self);
        }
        let id = part_id(name);
        if line != crate::NO_LINE {
            self.part_lines.entry(id.clone()).or_insert(line);
        }
        if !self.written.iter().any(|(part, _)| part == &id) {
            self.written.push((id.clone(), line));
        }
        self.part_with_id(id, paint)
    }

    /// What is drawn on `layer`, within the group of the part being drawn:
    /// the group of another part closes, this part's opens.
    fn at(&mut self, layer: Layer) -> &mut String {
        let index = layer as usize;
        sync(
            &mut self.layers[index],
            &mut self.open[index],
            self.part.as_deref(),
        );
        &mut self.layers[index]
    }

    /// Lets every box drawn from here on cast a shadow when `on`, as
    /// PlantUML's `skinparam shadowing true` does: a filled shape with a
    /// border, down and to the right, under the shapes of its layer. The
    /// sketch look has none.
    pub fn shadows(&mut self, on: bool) {
        self.shadows = on;
    }

    /// The shadow of `shape`, an element without its paint and its end,
    /// `w` wide and `h` high.
    fn shade(&mut self, layer: Layer, shape: &str, (w, h): (f32, f32), fill: Paint, stroke: bool) {
        let boxed = fill.is_some() && stroke && w >= SHADOW_FROM && h >= SHADOW_FROM;
        if self.shadows && boxed && !matches!(layer, Layer::Background | Layer::Lines) {
            let index = layer as usize;
            // A shadow goes with its box's part.
            sync(
                &mut self.shades[index],
                &mut self.open_shades[index],
                self.part.as_deref(),
            );
            let _ = write!(self.shades[index], r##"{shape} fill="#000000"/>"##);
        }
    }

    /// Draws every shape from here on by hand when `on`
    /// ([`crate::sketch`]), and sets the words in [`HAND_FONT`].
    /// They stay measured as the font the canvas was made with, so a box
    /// keeps its size; [`Self::text`] locks each run to that width.
    pub fn sketch(&mut self, on: bool) {
        self.sketch = on.then(Sketch::default);
        if on {
            self.font = HAND_FONT.to_owned();
        }
    }

    /// Whether shapes are drawn by hand.
    pub fn sketched(&self) -> bool {
        self.sketch.is_some()
    }

    /// Whether the next shape goes through the hand. A [`Self::plain`]
    /// block draws as it is, even while the diagram is sketched.
    fn handed(&self) -> bool {
        self.sketch.is_some_and(|sketch| !sketch.plain)
    }

    /// Draws what `paint` draws as it is. A label's ground and a highlight
    /// stay straight, so they still cover the line or the band under them.
    pub fn plain<T>(&mut self, paint: impl FnOnce(&mut Canvas) -> T) -> T {
        let Some(before) = self.sketch else {
            return paint(self);
        };
        self.sketch = Some(Sketch {
            plain: true,
            ..before
        });
        let painted = paint(self);
        self.sketch = Some(before);
        painted
    }

    /// Draws with `paint` the shapes of the element called `name`: drawn
    /// by hand, they take their strokes from the name, so a box keeps them
    /// wherever the layout puts it.
    pub fn named<T>(&mut self, name: &str, paint: impl FnOnce(&mut Canvas) -> T) -> T {
        let Some(before) = self.sketch else {
            return paint(self);
        };
        self.sketch = Some(Sketch {
            name: Some(sketch::seed(name.as_bytes(), 0)),
            count: 0,
            plain: before.plain,
        });
        let painted = paint(self);
        self.sketch = Some(before);
        painted
    }

    /// A filled box whose edge is the whole shape. Drawn by hand it gains
    /// a rim, so a card that had no border still reads as drawn.
    pub fn card(&mut self, layer: Layer, rect: (f32, f32, f32, f32), rx: f32, fill: Color) {
        let stroke = self.handed().then(|| Stroke::new(rim(fill), 1.25));
        self.rect(layer, rect, rx, Some(fill), stroke);
    }

    /// The hand for the next shape: seeded by the element's name and how
    /// many of its shapes came before, or by the shape's own form.
    fn hand(&mut self, kind: u8, points: &[(f32, f32)]) -> Hand {
        let sketch = self.sketch.as_mut().expect("drawn by hand");
        let seed = match sketch.name {
            Some(name) => {
                sketch.count += 1;
                name ^ sketch::seed(&[kind], sketch.count)
            }
            None => sketch::shape_seed(kind, points),
        };
        Hand::new(seed)
    }

    /// `outlines` drawn by hand: the fill a little inside, the border over it.
    fn by_hand(
        &mut self,
        layer: Layer,
        hand: &mut Hand,
        outlines: &[Outline],
        fill: Paint,
        stroke: Stroke,
    ) {
        if fill.is_some() {
            let d = hand.fill(outlines);
            let paint = self.paint(fill, None);
            let _ = write!(self.at(layer), r#"<path d="{d}"{paint}/>"#);
        }
        let d = hand.stroke(outlines, stroke.dash.is_none());
        self.stroke_by_hand(layer, &d, stroke);
    }

    fn stroke_by_hand(&mut self, layer: Layer, d: &str, stroke: Stroke) {
        let paint = self.paint(None, Some(stroke));
        let _ = write!(
            self.at(layer),
            r#"<path d="{d}"{paint} stroke-linecap="round" stroke-linejoin="round"/>"#
        );
    }

    /// Sizes the finished picture by `scale`; what is drawn stays as it is.
    pub fn scale(&mut self, scale: Scale) {
        self.scale = Some(scale);
    }

    pub fn family(&self) -> Family {
        self.family
    }

    fn grow(&mut self, x: f32, y: f32) {
        self.left = self.left.min(x);
        self.top = self.top.min(y);
        self.right = self.right.max(x);
        self.bottom = self.bottom.max(y);
    }

    /// Counts the point `(x, y)` as drawn.
    pub fn include(&mut self, x: f32, y: f32) {
        self.grow(x, y);
    }

    /// The left and right edge of everything drawn so far.
    pub fn width_span(&self) -> (f32, f32) {
        if self.left > self.right {
            (0.0, 0.0)
        } else {
            (self.left, self.right)
        }
    }

    /// The top edge of everything drawn so far.
    pub fn top(&self) -> f32 {
        if self.top > self.bottom {
            0.0
        } else {
            self.top
        }
    }

    /// The bottom edge of everything drawn so far.
    pub fn bottom(&self) -> f32 {
        if self.top > self.bottom {
            0.0
        } else {
            self.bottom
        }
    }

    /// `c` as it is painted: gray in monochrome.
    pub fn color(&self, c: Color) -> Color {
        if self.monochrome { c.gray() } else { c }
    }

    fn paint(&self, fill: Paint, stroke: Option<Stroke>) -> String {
        let mut out = String::new();
        match fill {
            Some(_) if let Some(id) = &self.gradient => {
                let _ = write!(out, r#" fill="url(#{id})""#);
            }
            Some(c) => {
                let _ = write!(out, r#" fill="{}""#, self.color(c));
            }
            None => out.push_str(r#" fill="none""#),
        }
        if let Some(s) = stroke {
            let _ = write!(
                out,
                r#" stroke="{}" stroke-width="{}""#,
                self.color(s.color),
                n(s.width)
            );
            if let Some((on, off)) = s.dash {
                let _ = write!(out, r#" stroke-dasharray="{},{}""#, n(on), n(off));
            }
        }
        out
    }

    pub fn rect(
        &mut self,
        layer: Layer,
        (x, y, w, h): (f32, f32, f32, f32),
        rx: f32,
        fill: Paint,
        stroke: Option<Stroke>,
    ) {
        self.grow(x, y);
        self.grow(x + w, y + h);
        if self.handed() && (stroke.is_some() || fill.is_some()) {
            let mut hand = self.hand(form::RECT, &[(0.0, 0.0), (w, h), (rx, 0.0)]);
            let outline = Outline::rect((x, y, w.max(0.0), h.max(0.0)), rx);
            if let Some(stroke) = stroke {
                self.by_hand(layer, &mut hand, &[outline], fill, stroke);
            } else {
                let d = hand.fill(&[outline]);
                let paint = self.paint(fill, None);
                let _ = write!(self.at(layer), r#"<path d="{d}"{paint}/>"#);
            }
            return;
        }
        let paint = self.paint(fill, stroke);
        let round = if rx > 0.0 {
            format!(r#" rx="{0}" ry="{0}""#, n(rx))
        } else {
            String::new()
        };
        let shape = format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}"{round}"#,
            n(x),
            n(y),
            n(w.max(0.0)),
            n(h.max(0.0))
        );
        self.shade(layer, &shape, (w, h), fill, stroke.is_some());
        let _ = write!(self.at(layer), "{shape}{paint}/>");
    }

    /// What is drawn into `layer` until [`Self::end_group`] lies in a group
    /// with the id `id`, as the lines of a chart's [`GRID`].
    pub fn begin_group(&mut self, layer: Layer, id: &str) {
        let _ = write!(self.at(layer), r#"<g id="{id}">"#);
    }

    pub fn end_group(&mut self, layer: Layer) {
        self.at(layer).push_str("</g>");
    }

    /// Opens the group around marks seen as words are ([`ICON`]), until
    /// [`Self::end_group`]: each takes the next id, as an icon does.
    pub fn begin_icon(&mut self, layer: Layer) {
        let id = self.icon_id();
        self.begin_group(layer, &id);
    }

    /// The id of the next icon's group: [`ICON`], then `icon-2`, ….
    fn icon_id(&mut self) -> String {
        self.icons += 1;
        match self.icons {
            1 => ICON.to_owned(),
            n => format!("{ICON}-{n}"),
        }
    }

    /// From here on the words drawn are those of the zero-based `line` of
    /// the source, until another line is given or none: a drawer says so
    /// for what one line alone draws (a message, a note, a divider), not
    /// for a name many lines mention. What was said before is returned.
    ///
    /// The map tells them ([`crate::map::Map::tied`], through
    /// [`Self::place`]): a pane then knows the line of such words without
    /// counting, also where the same words are drawn for something else.
    pub fn tie(&mut self, line: Option<usize>) -> Option<usize> {
        std::mem::replace(&mut self.tie, line)
    }

    /// Draws with `paint`, a shape's fill running as `gradient` says where
    /// there is one (`#red-green`); its border and the rest keep their
    /// colors. The picture defines each gradient once, by an id its colors
    /// and its way name, so pictures inside others define the same.
    pub fn gradient<T>(
        &mut self,
        gradient: Option<crate::color::Gradient>,
        paint: impl FnOnce(&mut Canvas) -> T,
    ) -> T {
        let Some(g) = gradient else {
            return paint(self);
        };
        let id = self.define(g, None, false);
        self.filling(id, paint)
    }

    /// Draws with `paint` as [`Self::gradient`] does, the gradient running
    /// over `span` (x, y, width, height) as a whole: a shape drawn in parts
    /// (a node's faces, a cylinder's cap) is filled as one.
    pub fn gradient_over<T>(
        &mut self,
        gradient: Option<crate::color::Gradient>,
        span: Span,
        paint: impl FnOnce(&mut Canvas) -> T,
    ) -> T {
        let Some(g) = gradient else {
            return paint(self);
        };
        let id = self.define(g, Some(span), false);
        self.filling(id, paint)
    }

    /// [`Self::gradient_over`] for a fill whose words may have been made
    /// to read on it: where `read` (the drawer measured them against its
    /// ends, and nothing else lies on it) its id says so (`…-read`), and
    /// a look leaves its colors, as it leaves a plain fill its words read
    /// on.
    pub fn gradient_read_over<T>(
        &mut self,
        gradient: Option<crate::color::Gradient>,
        span: Span,
        read: bool,
        paint: impl FnOnce(&mut Canvas) -> T,
    ) -> T {
        let Some(g) = gradient else {
            return paint(self);
        };
        let id = self.define(g, Some(span), read);
        self.filling(id, paint)
    }

    /// The page runs as `gradient` says where there is one
    /// (`skinparam backgroundColor AntiqueWhite/Gold`): [`Self::finish`]
    /// fills its background so.
    pub fn page_gradient(&mut self, gradient: Option<crate::color::Gradient>) {
        self.page = gradient;
    }

    /// Draws with `paint` in the page's own fill, where the page runs as a
    /// gradient: a shape that hides what is under it in the page's color
    /// (an empty diamond) takes the gradient as it runs there.
    pub fn paper<T>(&mut self, paint: impl FnOnce(&mut Canvas) -> T) -> T {
        let Some(g) = self.page else {
            return paint(self);
        };
        let id = format!("{}-page", self.gradient_name(g));
        self.filling(id, paint)
    }

    fn filling<T>(&mut self, id: String, paint: impl FnOnce(&mut Canvas) -> T) -> T {
        let before = self.gradient.replace(id);
        let out = paint(self);
        self.gradient = before;
        out
    }

    /// The name of `g`: its colors and its way.
    fn gradient_name(&self, g: crate::color::Gradient) -> String {
        let (from, to) = (self.color(g.from), self.color(g.to));
        format!(
            "omaspec-gradient-{}-{}-{:?}",
            from.to_string().trim_start_matches('#'),
            to.to_string().trim_start_matches('#'),
            g.way
        )
        .to_ascii_lowercase()
    }

    /// The id of `g` over `span`, defined once: its colors, its way and
    /// the box it runs over name it, so a picture inside another defines
    /// the same.
    fn define(&mut self, g: crate::color::Gradient, span: Option<Span>, read: bool) -> String {
        let mut id = self.gradient_name(g);
        if let Some((x, y, w, h)) = span {
            let _ = write!(id, "-{}-{}-{}-{}", n(x), n(y), n(w), n(h));
        }
        if read {
            id.push_str("-read");
        }
        if !self.gradients.iter().any(|(known, ..)| *known == id) {
            self.gradients.push((id.clone(), g, span));
        }
        id
    }

    /// The faces the skin gives its elements, by their place in it
    /// ([`crate::text::Face`]): words in one are written in it alone.
    pub fn faces(&mut self, faces: &crate::text::Faces) {
        self.faces.clone_from(&faces.0);
    }

    /// From here on, a rule in the words drawn (`----`, [`Rule`]) reaches
    /// from `x0` to `x1` of `span`, the edges of the box they are written
    /// in, as PlantUML draws it; for `None`, across the words. Returns what
    /// was set before.
    ///
    /// [`Rule`]: crate::text::Rule
    pub fn across(&mut self, span: Option<(f32, f32)>) -> Option<(f32, f32)> {
        std::mem::replace(&mut self.across, span)
    }

    /// From here on, while `on`, the words drawn repeat what is drawn
    /// already: a drawer says so where it draws one thing twice, as a
    /// lifeline's foot after its head. The map tells them
    /// ([`crate::map::Map::echoes`]), and a pane counts the first only.
    pub fn echo(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.echo, on)
    }

    /// The shape at `rect`, which has no words, is drawn for the
    /// zero-based `line` of the source: a drawer says so for what a pane
    /// should find by a click on it. The map tells them
    /// ([`crate::map::Map::shapes`]).
    pub fn shape_of(&mut self, line: usize, (x, y, w, h): (f32, f32, f32, f32)) {
        self.shapes.push(crate::map::Tied {
            rect: crate::graph::Rect { x, y, w, h },
            line,
            col: None,
            span: 0,
        });
    }

    /// Draws with `paint`; with a `link`, what it draws into each of
    /// `layers` is a link a click follows, one on each layer an element is
    /// drawn on.
    pub fn linked<T>(
        &mut self,
        link: Option<&Link>,
        layers: &[Layer],
        paint: impl FnOnce(&mut Canvas) -> T,
    ) -> T {
        let Some(link) = link else {
            return paint(self);
        };
        for &layer in layers {
            open_link(self.at(layer), link);
        }
        self.links.push(self.part.clone());
        let painted = paint(self);
        self.links.pop();
        for &layer in layers {
            self.at(layer).push_str("</a>");
        }
        painted
    }

    pub fn line(
        &mut self,
        layer: Layer,
        (x1, y1): (f32, f32),
        (x2, y2): (f32, f32),
        stroke: Stroke,
    ) {
        self.grow(x1, y1);
        self.grow(x2, y2);
        if self.handed() {
            let points = [(x1, y1), (x2, y2)];
            let mut hand = self.hand(form::LINE, &points);
            let d = hand.stroke(&[Outline::polyline(&points, false)], stroke.dash.is_none());
            self.stroke_by_hand(layer, &d, stroke);
            return;
        }
        let paint = self.paint(None, Some(stroke));
        let _ = write!(
            self.at(layer),
            r#"<line x1="{}" y1="{}" x2="{}" y2="{}"{paint}/>"#,
            n(x1),
            n(y1),
            n(x2),
            n(y2)
        );
    }

    pub fn polygon(
        &mut self,
        layer: Layer,
        points: &[(f32, f32)],
        fill: Paint,
        stroke: Option<Stroke>,
    ) {
        for &(x, y) in points {
            self.grow(x, y);
        }
        if self.handed() && points.len() > 2 && (stroke.is_some() || fill.is_some()) {
            let mut hand = self.hand(form::POLYGON, points);
            let outline = Outline::polyline(points, true);
            // A mark with no border of its own, an arrowhead among them,
            // takes a stroke in its own ink so the edge is drawn too.
            let stroke = stroke.or_else(|| fill.map(|color| Stroke::new(color, 1.0)));
            if let Some(stroke) = stroke {
                self.by_hand(layer, &mut hand, &[outline], fill, stroke);
                return;
            }
        }
        let paint = self.paint(fill, stroke);
        let span = |of: fn(&(f32, f32)) -> f32| {
            let all = points.iter().map(of);
            all.clone().fold(f32::NEG_INFINITY, f32::max) - all.fold(f32::INFINITY, f32::min)
        };
        let size = (span(|p| p.0), span(|p| p.1));
        let points: Vec<String> = points
            .iter()
            .map(|&(x, y)| format!("{},{}", n(x), n(y)))
            .collect();
        let shape = format!(r#"<polygon points="{}""#, points.join(" "));
        self.shade(layer, &shape, size, fill, stroke.is_some());
        let _ = write!(self.at(layer), "{shape}{paint}/>");
    }

    pub fn polyline(&mut self, layer: Layer, points: &[(f32, f32)], stroke: Stroke) {
        for &(x, y) in points {
            self.grow(x, y);
        }
        if self.handed() && points.len() > 1 {
            let mut hand = self.hand(form::POLYLINE, points);
            let d = hand.stroke(&[Outline::polyline(points, false)], stroke.dash.is_none());
            self.stroke_by_hand(layer, &d, stroke);
            return;
        }
        let paint = self.paint(None, Some(stroke));
        let points: Vec<String> = points
            .iter()
            .map(|&(x, y)| format!("{},{}", n(x), n(y)))
            .collect();
        let _ = write!(
            self.at(layer),
            r#"<polyline points="{}"{paint}/>"#,
            points.join(" ")
        );
    }

    /// A line through `points` whose corners turn in curves of up to
    /// `radius` ([`crate::curve`]); with no radius, a polyline.
    pub fn curve(&mut self, layer: Layer, points: &[(f32, f32)], radius: f32, stroke: Stroke) {
        self.curve_arriving(layer, points, radius, 0.0, stroke);
    }

    /// [`Self::curve`] with its last `arrive` straight, for an arrowhead
    /// that long ([`crate::curve::path_arriving`]).
    pub fn curve_arriving(
        &mut self,
        layer: Layer,
        points: &[(f32, f32)],
        radius: f32,
        arrive: f32,
        stroke: Stroke,
    ) {
        if radius <= 0.0 || points.len() < 3 {
            self.polyline(layer, points, stroke);
            return;
        }
        for &(x, y) in points {
            self.grow(x, y);
        }
        let d = crate::curve::path_arriving(points, radius, arrive);
        if self.handed()
            && let Some(outlines) = sketch::outlines(&d)
        {
            let mut hand = self.hand(form::POLYLINE, points);
            let d = hand.stroke(&outlines, stroke.dash.is_none());
            self.stroke_by_hand(layer, &d, stroke);
            return;
        }
        let paint = self.paint(None, Some(stroke));
        let _ = write!(self.at(layer), r#"<path d="{d}"{paint}/>"#);
    }

    /// A path filled with `color` let through to what lies under it by
    /// `opacity`, as a chart's areas overlap; never by hand.
    pub fn glaze(
        &mut self,
        layer: Layer,
        d: &str,
        bounds: (f32, f32, f32, f32),
        color: Color,
        opacity: f32,
    ) {
        self.grow(bounds.0, bounds.1);
        self.grow(bounds.2, bounds.3);
        let color = self.color(color);
        let _ = write!(
            self.at(layer),
            r#"<path d="{d}" fill="{color}" fill-opacity="{}"/>"#,
            n(opacity.clamp(0.0, 1.0))
        );
    }

    /// A path; `bounds` are its left, top, right and bottom edge, for the
    /// canvas size.
    pub fn path(
        &mut self,
        layer: Layer,
        d: &str,
        bounds: (f32, f32, f32, f32),
        fill: Paint,
        stroke: Option<Stroke>,
    ) {
        self.grow(bounds.0, bounds.1);
        self.grow(bounds.2, bounds.3);
        if self.handed()
            && (stroke.is_some() || fill.is_some())
            && let Some(outlines) = sketch::outlines(d)
        {
            let size = [(0.0, 0.0), (bounds.2 - bounds.0, bounds.3 - bounds.1)];
            let mut hand = self.hand(form::PATH, &size);
            let stroke = stroke.or_else(|| fill.map(|color| Stroke::new(color, 1.0)));
            if let Some(stroke) = stroke {
                self.by_hand(layer, &mut hand, &outlines, fill, stroke);
                return;
            }
        }
        let paint = self.paint(fill, stroke);
        let shape = format!(r#"<path d="{d}""#);
        let size = (bounds.2 - bounds.0, bounds.3 - bounds.1);
        self.shade(layer, &shape, size, fill, stroke.is_some());
        let _ = write!(self.at(layer), "{shape}{paint}/>");
    }

    pub fn ellipse(
        &mut self,
        layer: Layer,
        (cx, cy): (f32, f32),
        (rx, ry): (f32, f32),
        fill: Paint,
        stroke: Option<Stroke>,
    ) {
        self.grow(cx - rx, cy - ry);
        self.grow(cx + rx, cy + ry);
        if self.handed() && rx > 0.0 && ry > 0.0 && (stroke.is_some() || fill.is_some()) {
            let mut hand = self.hand(form::ELLIPSE, &[(0.0, 0.0), (rx, ry)]);
            if fill.is_some() {
                let d = hand.ellipse_fill((cx, cy), (rx, ry));
                let paint = self.paint(fill, None);
                let _ = write!(self.at(layer), r#"<path d="{d}"{paint}/>"#);
            }
            if let Some(stroke) = stroke {
                let d = hand.ellipse_stroke((cx, cy), (rx, ry));
                self.stroke_by_hand(layer, &d, stroke);
            }
            return;
        }
        let paint = self.paint(fill, stroke);
        let shape = format!(
            r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}""#,
            n(cx),
            n(cy),
            n(rx),
            n(ry)
        );
        self.shade(layer, &shape, (2.0 * rx, 2.0 * ry), fill, stroke.is_some());
        let _ = write!(self.at(layer), "{shape}{paint}/>");
    }

    /// The size of the finished picture with `margin` around what was
    /// drawn, before and after `scale`, and how far what was drawn moves.
    fn frame(&self, margin: f32) -> (f32, f32, f32, f32, f32, f32) {
        let (left, top, right, bottom) = if self.left > self.right {
            (0.0, 0.0, 0.0, 0.0)
        } else {
            (self.left, self.top, self.right, self.bottom)
        };
        let width = (right - left + 2.0 * margin).ceil();
        let height = (bottom - top + 2.0 * margin).ceil();
        let (shown_width, shown_height) = match self.scale {
            Some(scale) => {
                let f = scale.factor(width, height);
                ((width * f).ceil().max(1.0), (height * f).ceil().max(1.0))
            }
            None => (width, height),
        };
        (
            width,
            height,
            shown_width,
            shown_height,
            margin - left,
            margin - top,
        )
    }

    /// `map`, as the drawer made it, with what was told while drawing
    /// (the words and shapes tied to a line, the words drawn again),
    /// placed as the picture is with `margin` around what was drawn. Every
    /// drawer ends its map here, so what one ties reaches the pane.
    pub fn place(&mut self, mut map: crate::map::Map, margin: f32) -> crate::map::Map {
        map.tied.append(&mut self.ties);
        map.echoes.append(&mut self.echoes);
        map.shapes.append(&mut self.shapes);
        map.written.append(&mut self.written);
        map.placed(self.fit(margin))
    }

    /// How what was drawn so far lands in the picture [`Self::finish`]
    /// makes with `margin`.
    pub fn fit(&self, margin: f32) -> Fit {
        let (width, height, shown_width, shown_height, dx, dy) = self.frame(margin);
        Fit {
            dx,
            dy,
            sx: shown_width / width.max(1.0),
            sy: shown_height / height.max(1.0),
        }
    }

    /// The finished SVG with `margin` around what was drawn, on a
    /// `background` if it is set.
    pub fn finish(mut self, margin: f32, background: Paint) -> String {
        let (width, height, shown_width, shown_height, dx, dy) = self.frame(margin);
        // The page's gradient over its background, and over the page as
        // the drawing's coordinates place it, for what takes its fill.
        let page = self.page.map(|g| {
            let paper = format!("{}-page", self.gradient_name(g));
            self.gradients
                .push((paper, g, Some((-dx, -dy, width, height))));
            self.define(g, None, false)
        });
        let mut out =
            String::with_capacity(self.layers.iter().map(String::len).sum::<usize>() + 256);
        // A picture whose parts are marked says so at its root, and whether
        // a pane glides it by them.
        let marks = match (self.marks_parts, self.whole) {
            (false, _) => String::new(),
            (true, false) => format!(" {MARKED}"),
            (true, true) => format!(" {NAMED}"),
        };
        let _ = write!(
            out,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="0 0 {} {}"{marks}>"#,
            n(shown_width),
            n(shown_height),
            n(width),
            n(height)
        );
        if self.grayed {
            let _ = write!(
                out,
                r#"<defs><filter id="{GRAY}" color-interpolation-filters="sRGB"><feColorMatrix type="saturate" values="0"/></filter></defs>"#
            );
        }
        if !self.gradients.is_empty() {
            out.push_str("<defs>");
            for (id, g, span) in &self.gradients {
                let (x1, y1, x2, y2) = g.way.ends();
                // Over a box of its own the ends lie in the drawing's
                // coordinates; else in each shape's.
                let (units, x1, y1, x2, y2) = match *span {
                    Some((x, y, w, h)) => (
                        r#" gradientUnits="userSpaceOnUse""#,
                        x + w * x1,
                        y + h * y1,
                        x + w * x2,
                        y + h * y2,
                    ),
                    None => ("", x1, y1, x2, y2),
                };
                let _ = write!(
                    out,
                    r#"<linearGradient id="{id}"{units} x1="{}" y1="{}" x2="{}" y2="{}"><stop offset="0" stop-color="{}"/><stop offset="1" stop-color="{}"/></linearGradient>"#,
                    n(x1),
                    n(y1),
                    n(x2),
                    n(y2),
                    self.color(g.from),
                    self.color(g.to)
                );
            }
            out.push_str("</defs>");
        }
        if let Some(bg) = background {
            let fill = match &page {
                Some(id) => format!("url(#{id})"),
                None => self.color(bg).to_string(),
            };
            let _ = write!(
                out,
                r#"<rect x="0" y="0" width="{}" height="{}" fill="{fill}"/>"#,
                n(width),
                n(height),
            );
        }
        let _ = write!(out, r#"<g transform="translate({},{})">"#, n(dx), n(dy));
        let mut layers = self.layers;
        let mut shades = self.shades;
        for (layer, open) in layers
            .iter_mut()
            .zip(&self.open)
            .chain(shades.iter_mut().zip(&self.open_shades))
        {
            if open.is_some() {
                layer.push_str("</g>");
            }
        }
        let mut named = std::collections::HashSet::new();
        for (index, layer) in layers.iter().enumerate() {
            let layer = name_first(
                layer,
                &mut named,
                |name| self.id_layers.get(name).is_none_or(|&on| on == index),
                |name| self.part_lines.get(name).copied(),
            );
            // One group, so shadows that overlap are no darker there.
            let shade = &shades[index];
            if !shade.is_empty() {
                let _ = write!(
                    out,
                    r#"<g transform="translate({0},{0})" opacity="0.22">{shade}</g>"#,
                    n(SHADOW)
                );
            }
            if !layer.is_empty() {
                if index == Layer::Lines as usize {
                    let _ = write!(out, r#"<g id="{LINES}">"#);
                } else {
                    out.push_str("<g>");
                }
                out.push_str(&layer);
                out.push_str("</g>");
            }
        }
        out.push_str("</g></svg>");
        out
    }
}

/// A number with at most two decimals, without trailing zeros.
pub fn n(v: f32) -> String {
    let v = if v.is_finite() { v } else { 0.0 };
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// `<a>` to `link`, with its tooltip as the title.
fn open_link(out: &mut String, link: &Link) {
    let _ = write!(out, r#"<a href="{}">"#, escape(&link.url));
    if let Some(tooltip) = &link.tooltip {
        let _ = write!(out, "<title>{}</title>", escape(tooltip));
    }
}

/// The faces a picture's words are named in. A generic sans-serif, serif
/// or monospace, alone or in a list of faces, names the faces the words were measured in first ([`crate::metrics`]:
/// Liberation, as wide as Arial, Times and Courier), then those as wide, then the
/// generic one: a viewer that does not stretch words to their
/// `textLength` (rsvg-convert, cairosvg) draws them as wide as measured
/// wherever one of them is installed, on Windows, macOS and nearly every
/// Linux desktop (REQ-068). Arial comes first for the viewers that take
/// only the first name; fontconfig gives Liberation Sans for it. A face
/// the diagram names is written as named. [`FACE`] alone has the generic
/// sans-serif's faces behind it ([`INTER_FACES`]).
pub fn faces(font: &str) -> Cow<'_, str> {
    if !font.contains(',') {
        if font.trim().eq_ignore_ascii_case(FACE) {
            return Cow::Borrowed(INTER_FACES);
        }
        return Cow::Borrowed(generic(font).unwrap_or(font));
    }
    // A list (`Inter, sans-serif`): its generic names give their faces.
    if font.split(',').all(|one| generic(one).is_none()) {
        return Cow::Borrowed(font);
    }
    let named: Vec<&str> = font
        .split(',')
        .map(|one| generic(one).unwrap_or(one.trim()))
        .collect();
    Cow::Owned(named.join(", "))
}

/// The faces of the generic family `name`, or none when it names a face.
fn generic(name: &str) -> Option<&'static str> {
    let name = name.trim();
    let one_of = |names: &[&str]| names.iter().any(|n| name.eq_ignore_ascii_case(n));
    if one_of(&["sans-serif", "sansserif", "sans", "dialog"]) {
        Some(SANS_FACES)
    } else if one_of(&["serif"]) {
        Some(SERIF_FACES)
    } else if one_of(&["monospace", "monospaced"]) {
        Some(MONO_FACES)
    } else {
        None
    }
}

/// [`faces`] for the generic sans-serif. Omaspec's own exports look for
/// the same faces in the same order (`omaspec_render::export`).
pub const SANS_FACES: &str = "Arial, Liberation Sans, Arimo, Helvetica, Nimbus Sans, sans-serif";
/// [`faces`] for [`FACE`]. An exported SVG carries the face
/// (`omaspec_render::fonts`); where a viewer does not take it from there
/// and has no Inter, the faces behind it are narrower, so the words keep
/// to their boxes.
pub const INTER_FACES: &str =
    "Inter, Arial, Liberation Sans, Arimo, Helvetica, Nimbus Sans, sans-serif";
/// [`faces`] for the generic serif.
pub const SERIF_FACES: &str =
    "Times New Roman, Liberation Serif, Tinos, Times, Nimbus Roman, serif";
/// [`faces`] for the generic monospace.
pub const MONO_FACES: &str = "Courier New, Liberation Mono, Cousine, Nimbus Mono PS, monospace";

/// The filter that grays words with an emoji in monochrome.
const GRAY: &str = "omaspec-gray";

/// The faces an emoji is set in, `emoji` the generic family of browsers.
pub const EMOJI_FACES: &str =
    "Noto Color Emoji, Apple Color Emoji, Segoe UI Emoji, Twemoji Mozilla, emoji";

pub(crate) fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Not allowed in XML 1.0.
            c if c.is_control() && !matches!(c, '\t' | '\n' | '\r') => out.push('\u{fffd}'),
            '\u{fffe}' | '\u{ffff}' => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out
}

/// A rim that reads on `fill`: darker on a light card, lighter on a dark one.
fn rim(fill: Color) -> Color {
    if fill.is_dark() {
        fill.mix(Color::WHITE, 0.5)
    } else {
        fill.mix(Color::BLACK, 0.4)
    }
}
