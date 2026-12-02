//! A small SVG writer: shapes on layers, text from measured [`Block`]s,
//! the size taken from what was drawn.

use std::borrow::Cow;
use std::fmt::Write as _;

use crate::color::{Color, Paint};
use crate::common::Scale;
use crate::map::Fit;
use crate::sketch::{self, Hand, Outline};
use crate::text::{Block, Family, Icon, Line, Link, Picture, TABLE_PAD, TableRow};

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
    pub fn part<T>(&mut self, name: &str, paint: impl FnOnce(&mut Canvas) -> T) -> T {
        if !self.marks_parts || name.is_empty() || self.links.iter().any(Option::is_some) {
            return paint(self);
        }
        let before = self.part.replace(part_id(name));
        let painted = paint(self);
        self.part = before;
        painted
    }

    /// [`Self::part`], the part written on `line` alone: a build sets it
    /// down there ([`crate::map::Map::written`]).
    pub fn part_on<T>(
        &mut self,
        name: &str,
        line: usize,
        paint: impl FnOnce(&mut Canvas) -> T,
    ) -> T {
        if self.marks_parts && !self.written.iter().any(|(part, _)| part == name) {
            self.written.push((name.to_owned(), line));
        }
        self.part(name, paint)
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

    /// `block` with its top at `y`; `x` is its left edge, middle or right
    /// edge by `align`, and every line is aligned the same way.
    pub fn text(&mut self, layer: Layer, block: &Block, (x, y): (f32, f32), align: Align) {
        if block.is_empty() {
            return;
        }
        // What the drawer said, or what the words say of themselves; words
        // no line writes ([`crate::NO_LINE`]) are tied to none.
        let tie = self
            .tie
            .map(|line| crate::text::Written { line, col: None })
            .or(block.written)
            .filter(|written| written.line != crate::NO_LINE);
        if self.echo || tie.is_some() {
            let left = match align {
                Align::Left => x,
                Align::Center => x - block.width / 2.0,
                Align::Right => x - block.width,
            };
            let rect = crate::graph::Rect {
                x: left,
                y,
                w: block.width,
                h: block.height,
            };
            if self.echo {
                self.echoes.push(rect);
            } else if let Some(written) = tie {
                self.ties.push(crate::map::Tied {
                    rect,
                    line: written.line,
                    col: written.col,
                    span: block.lines.iter().map(|line| line.rows).sum(),
                });
            }
        }
        let mut out = String::new();
        let _ = write!(
            out,
            r#"<text font-family="{}" xml:space="preserve""#,
            escape(&faces(&self.font))
        );
        // An emoji keeps its own colors whatever the fill: in monochrome
        // the words with one are grayed as a whole.
        if self.monochrome
            && block
                .lines
                .iter()
                .flat_map(|line| &line.runs)
                .any(|run| !crate::text::emoji(&run.text).is_empty())
        {
            let _ = write!(out, r#" filter="url(#{GRAY})""#);
            self.grayed = true;
        }
        out.push('>');
        let mut top = y;
        let mut beside = Beside::default();
        let block_left = match align {
            Align::Left => x,
            Align::Center => x - block.width / 2.0,
            Align::Right => x - block.width,
        };
        for line in &block.lines {
            let left = match align {
                Align::Left => x,
                // An item of a list starts at the block's left edge.
                Align::Center if line.flush => x - block.width / 2.0,
                Align::Right if line.flush => x - block.width,
                Align::Center => x - line.width / 2.0,
                Align::Right => x - line.width,
            };
            self.grow(left, top);
            self.grow(left + line.width, top + line.height);
            if let Some((rule, color)) = line.rule {
                let (from, to) = self
                    .across
                    .unwrap_or((block_left, block_left + block.width));
                self.grow(from, top);
                self.grow(to, top + line.height);
                let words: f32 = line.runs.iter().map(|run| run.width).sum();
                let middle = if line.runs.is_empty() {
                    top + line.height / 2.0
                } else {
                    let size = line.runs.iter().map(|r| r.style.size).fold(0.0, f32::max);
                    top + line.ascent - size * 0.3
                };
                let start = (from + to) / 2.0 - words / 2.0;
                let gap = if line.runs.is_empty() { 0.0 } else { 3.0 };
                let mut stretch = |a: f32, b: f32| {
                    if b - a <= 0.0 {
                        return;
                    }
                    let mut push = |y: f32, width: f32, kind: Mark| {
                        beside.rules.push(Rule {
                            from: a,
                            to: b,
                            y,
                            width,
                            color,
                            kind,
                        })
                    };
                    match rule {
                        crate::text::Rule::Single => push(middle, 1.0, Mark::Line),
                        crate::text::Rule::Dotted => push(middle, 1.0, Mark::Dots),
                        crate::text::Rule::Strong => push(middle, 2.0, Mark::Line),
                        crate::text::Rule::Double => {
                            push(middle - 1.0, 1.0, Mark::Line);
                            push(middle + 1.0, 1.0, Mark::Line);
                        }
                    }
                };
                if line.runs.is_empty() {
                    stretch(from, to);
                } else {
                    stretch(from, start - gap);
                    stretch(start + words + gap, to);
                    self.write_line(&mut out, line, start, top + line.ascent, &mut beside);
                }
            } else if let Some(row) = &line.table {
                self.table_grid(layer, line, row, left, top);
                for cell in &row.cells {
                    let mut cell_top = top;
                    for inner in &cell.lines {
                        self.write_line(
                            &mut out,
                            inner,
                            left + cell.left + TABLE_PAD,
                            cell_top + inner.ascent,
                            &mut beside,
                        );
                        cell_top += inner.height;
                    }
                }
            } else {
                self.write_line(&mut out, line, left, top + line.ascent, &mut beside);
            }
            top += line.height;
        }
        out.push_str("</text>");
        let Beside {
            icons,
            rules,
            backs,
        } = beside;
        for rule in rules {
            let d = match rule.kind {
                Mark::Wave => wave_path(rule.from, rule.to, rule.y, rule.width),
                _ => format!("M{} {}H{}", n(rule.from), n(rule.y), n(rule.to)),
            };
            let _ = write!(
                out,
                r#"<path d="{d}" fill="none" stroke="{}" stroke-width="{}"{}/>"#,
                self.color(rule.color),
                n(rule.width),
                match rule.kind {
                    Mark::Dots => r#" stroke-dasharray="1 2""#,
                    _ => "",
                }
            );
        }
        if !backs.is_empty() {
            let mut behind = String::new();
            for (bx, by, bw, bh, color) in backs {
                let _ = write!(
                    behind,
                    r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{}"/>"#,
                    n(bx),
                    n(by),
                    n(bw),
                    n(bh),
                    self.color(color)
                );
            }
            out.insert_str(0, &behind);
        }
        for (x, baseline, icon, color) in icons {
            let id = self.icon_id();
            let _ = write!(out, r#"<g id="{id}">"#);
            self.icon(&mut out, &icon, (x, baseline), color);
            out.push_str("</g>");
        }
        self.at(layer).push_str(&out);
    }

    /// [`Self::text`] in a box from `x0` to `x1` of `span`: a rule among
    /// the words (`----`) reaches its edges ([`Self::across`]).
    pub fn text_across(
        &mut self,
        layer: Layer,
        block: &Block,
        at: (f32, f32),
        align: Align,
        span: (f32, f32),
    ) {
        let before = self.across(Some(span));
        self.text(layer, block, at, align);
        self.across(before);
    }

    /// `block` turned about `(x, y)` by `degrees`, clockwise as SVG turns
    /// (a negative angle turns its words up): before it is turned,
    /// `(x, y)` is where `align` puts its top line. It takes the room its
    /// turned corners take, and words tied to a line are found within it.
    pub fn text_turned(
        &mut self,
        layer: Layer,
        block: &Block,
        (x, y): (f32, f32),
        align: Align,
        degrees: f32,
    ) {
        if block.is_empty() {
            return;
        }
        let left = match align {
            Align::Left => x,
            Align::Center => x - block.width / 2.0,
            Align::Right => x - block.width,
        };
        let (sin, cos) = degrees.to_radians().sin_cos();
        let corners = [
            (left, y),
            (left + block.width, y),
            (left, y + block.height),
            (left + block.width, y + block.height),
        ]
        .map(|(px, py)| {
            let (dx, dy) = (px - x, py - y);
            (x + dx * cos - dy * sin, y + dx * sin + dy * cos)
        });
        let bounds = (self.left, self.top, self.right, self.bottom);
        let (ties, echoes) = (self.ties.len(), self.echoes.len());
        let _ = write!(
            self.at(layer),
            r#"<g transform="rotate({} {} {})">"#,
            n(degrees),
            n(x),
            n(y)
        );
        self.text(layer, block, (x, y), align);
        self.at(layer).push_str("</g>");
        // The room of the words as they stand, not as they would lie.
        (self.left, self.top, self.right, self.bottom) = bounds;
        let (mut low, mut high) = (
            (f32::INFINITY, f32::INFINITY),
            (f32::NEG_INFINITY, f32::NEG_INFINITY),
        );
        for (cx, cy) in corners {
            self.grow(cx, cy);
            low = (low.0.min(cx), low.1.min(cy));
            high = (high.0.max(cx), high.1.max(cy));
        }
        let turned = crate::graph::Rect {
            x: low.0,
            y: low.1,
            w: high.0 - low.0,
            h: high.1 - low.1,
        };
        for tied in &mut self.ties[ties..] {
            tied.rect = turned;
        }
        for echo in &mut self.echoes[echoes..] {
            *echo = turned;
        }
    }

    /// `icon` with its left edge at `x`, standing on `baseline`, in
    /// `color` unless it has its own.
    fn icon(&self, out: &mut String, icon: &Icon, (x, baseline): (f32, f32), color: Color) {
        let fill = self.color(icon.color.unwrap_or(color));
        match &icon.picture {
            Picture::Raster(raster) => {
                let _ = write!(
                    out,
                    r#"<image x="{}" y="{}" width="{}" height="{}" preserveAspectRatio="none" href="data:{};base64,{}"/>"#,
                    n(x),
                    n(baseline - icon.height),
                    n(icon.width),
                    n(icon.height),
                    raster.mime,
                    raster.data
                );
            }
            Picture::Diagram(diagram) => {
                let _ = write!(
                    out,
                    r#"<svg x="{}" y="{}" width="{}" height="{}" viewBox="0 0 {} {}">{}</svg>"#,
                    n(x),
                    n(baseline - icon.height),
                    n(icon.width),
                    n(icon.height),
                    n(diagram.view.0),
                    n(diagram.view.1),
                    diagram.body
                );
            }
            Picture::Arrow(arrow) => {
                let d = arrow_path(*arrow, x, baseline, icon.width, icon.height);
                let width = (icon.height * 0.075).max(0.8);
                let _ = write!(
                    out,
                    r#"<path d="{d}" fill="none" stroke="{fill}" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round"/>"#,
                    n(width)
                );
            }
            Picture::Line { d, filled } => {
                let scale = icon.height / 16.0;
                let top = baseline - icon.height;
                let paint = if *filled {
                    format!(r#"fill="{fill}""#)
                } else {
                    format!(
                        r#"fill="none" stroke="{fill}" stroke-width="1.2" stroke-linejoin="round" stroke-linecap="round""#
                    )
                };
                let _ = write!(
                    out,
                    r#"<path d="{d}" transform="translate({} {}) scale({})" {paint}/>"#,
                    n(x),
                    n(top),
                    scale
                );
            }
            Picture::Pixels(sprite) => {
                // A path for each level, its pixels run by run.
                let unit = icon.height / sprite.height.max(1) as f32;
                let top = baseline - icon.height;
                let mut paths: [String; 16] = Default::default();
                for y in 0..sprite.height {
                    let row = &sprite.levels[y * sprite.width..(y + 1) * sprite.width];
                    let mut x0 = 0;
                    while x0 < row.len() {
                        let level = row[x0];
                        let mut x1 = x0 + 1;
                        while x1 < row.len() && row[x1] == level {
                            x1 += 1;
                        }
                        if level > 0 {
                            let _ = write!(
                                paths[usize::from(level.min(15))],
                                "M{} {}h{}v{}h-{}z",
                                n(x + x0 as f32 * unit),
                                n(top + y as f32 * unit),
                                n((x1 - x0) as f32 * unit),
                                n(unit),
                                n((x1 - x0) as f32 * unit)
                            );
                        }
                        x0 = x1;
                    }
                }
                for (level, d) in paths.iter().enumerate().filter(|(_, d)| !d.is_empty()) {
                    let opacity = level as f32 / 15.0;
                    if level == 15 {
                        let _ = write!(out, r#"<path d="{d}" fill="{fill}"/>"#);
                    } else {
                        let _ = write!(
                            out,
                            r#"<path d="{d}" fill="{fill}" fill-opacity="{}"/>"#,
                            n(opacity)
                        );
                    }
                }
            }
            Picture::Path { d, dx, dy } => {
                let scale = icon.height / crate::icons::SIDE;
                let top = baseline - icon.height;
                let _ = write!(
                    out,
                    r#"<path d="{d}" transform="translate({} {}) scale({}) translate({} {})" fill="{fill}"/>"#,
                    n(x),
                    n(top),
                    scale,
                    n(*dx),
                    n(*dy)
                );
            }
        }
    }

    /// The grid of one table row. The first row draws the top edge; every
    /// row draws its bottom and the verticals, so a shared edge is one line.
    fn table_grid(&mut self, layer: Layer, line: &Line, row: &TableRow, left: f32, top: f32) {
        let stroke = Stroke::new(row.color, 1.0);
        let bottom = top + line.height;
        let right = left + line.width;
        if row.top {
            self.line(layer, (left, top), (right, top), stroke);
        }
        self.line(layer, (left, bottom), (right, bottom), stroke);
        for cell in &row.cells {
            let x = left + cell.left;
            self.line(layer, (x, top), (x, bottom), stroke);
        }
        self.line(layer, (right, top), (right, bottom), stroke);
    }

    /// The words of `run` in pieces, each emoji one of its own, with how
    /// wide each is drawn (the run's width shared as they measure) and
    /// whether it is an emoji. An emoji is set in the emoji faces: a
    /// viewer that goes down a text's faces for each character it lacks
    /// takes the first that has it, and DejaVu Sans, before the emoji
    /// faces in Mermaid's list, has `😱` as an outline of its own, drawn
    /// small and in one color (REQ-051). The pieces stand side by side,
    /// each with its own length: resvg spreads a length given around
    /// pieces over the letters outside them.
    fn pieces<'a>(&self, run: &'a crate::text::Run) -> Vec<(&'a str, f32, bool)> {
        let pictures = crate::text::emoji(&run.text);
        if pictures.is_empty() {
            return vec![(run.text.as_str(), run.width, false)];
        }
        let mut pieces = Vec::new();
        let mut from = 0;
        for picture in pictures {
            if from < picture.start {
                pieces.push((&run.text[from..picture.start], false));
            }
            pieces.push((&run.text[picture.clone()], true));
            from = picture.end;
        }
        if from < run.text.len() {
            pieces.push((&run.text[from..], false));
        }
        let measured: Vec<f32> = pieces
            .iter()
            .map(|(words, _)| crate::text::measure(words, &run.style, self.family))
            .collect();
        let total: f32 = measured.iter().sum();
        let share = if total > 0.0 { run.width / total } else { 0.0 };
        pieces
            .into_iter()
            .zip(measured)
            .map(|((words, picture), width)| (words, width * share, picture))
            .collect()
    }

    /// One line of `out`'s `<text>`, its first run anchored at `x` and
    /// `baseline`; its icons, lines and backgrounds go `beside` it, with
    /// where they stand, and the words after an icon start where it ends.
    fn write_line(
        &self,
        out: &mut String,
        line: &Line,
        x: f32,
        baseline: f32,
        beside: &mut Beside,
    ) {
        let mut at = x;
        let mut placed = false;
        let mut prev_shifted = false;
        // The handwriting face has no arrows: drawn in its hand instead.
        let runs = if self.font == HAND_FONT {
            hand_arrows(&line.runs, self.family)
        } else {
            std::borrow::Cow::Borrowed(line.runs.as_slice())
        };
        for run in runs.iter() {
            let s = &run.style;
            if let Some(icon) = &run.icon {
                beside.icons.push((at, baseline, icon.clone(), s.color));
                at += run.width;
                placed = false;
                continue;
            }
            if let Some(back) = s.back {
                let top = baseline - s.size * 0.928;
                beside
                    .backs
                    .push((at, top, run.width, s.size * 1.164, back));
            }
            if let Some(link) = &run.link {
                open_link(out, link);
            }
            let pieces = self.pieces(run);
            // The handwriting face has a regular cut only. A bold or an
            // italic ask would send usvg to a plain face for that run.
            let hand = self.font == HAND_FONT && !s.mono;
            let cut = |out: &mut String| {
                let _ = write!(
                    out,
                    r#" font-size="{}" fill="{}""#,
                    n(s.size),
                    self.color(s.color)
                );
                if s.bold && !hand {
                    out.push_str(r#" font-weight="bold""#);
                }
                if s.italic && !hand {
                    out.push_str(r#" font-style="italic""#);
                }
            };
            let decoration = match (s.underline, s.strike) {
                (true, true) => Some("underline line-through"),
                (true, false) => Some("underline"),
                (false, true) => Some("line-through"),
                _ => None,
            };
            // Words with an emoji among them are underlined or struck by
            // lines of their own: a viewer draws a piece's decoration where
            // its face asks, and the emoji face's steps under the emoji,
            // even with one span around the pieces. So are words whose
            // lines have a color of their own (`<u:red>`).
            let ruled = decoration.is_some() && (pieces.len() > 1 || s.lines.is_some());
            let width = (s.size * 0.07).max(0.6);
            let (from, to, color) = (at, at + run.width, s.lines.unwrap_or(s.color));
            if ruled {
                if s.underline {
                    let y = baseline + s.size * 0.12;
                    beside.rules.push(Rule {
                        from,
                        to,
                        y,
                        width,
                        color,
                        kind: Mark::Line,
                    });
                }
                if s.strike {
                    let y = baseline - s.size * 0.28;
                    beside.rules.push(Rule {
                        from,
                        to,
                        y,
                        width,
                        color,
                        kind: Mark::Line,
                    });
                }
            }
            // A wavy underline is a line of its own: viewers differ on
            // `text-decoration-style`, and resvg draws none.
            if s.wave {
                beside.rules.push(Rule {
                    from,
                    to,
                    y: baseline + s.size * 0.16,
                    width,
                    color,
                    kind: Mark::Wave,
                });
            }
            let run_y = match s.script {
                crate::text::Script::Normal => baseline,
                crate::text::Script::Sub => baseline + s.size * 0.30,
                crate::text::Script::Sup => baseline - s.size * 0.45,
            };
            let shifted = s.script != crate::text::Script::Normal;
            for (words, width, picture) in pieces {
                out.push_str("<tspan");
                if !placed {
                    let _ = write!(out, r#" x="{}" y="{}""#, n(at), n(run_y));
                    placed = true;
                } else if shifted {
                    let _ = write!(out, r#" y="{}""#, n(run_y));
                } else if prev_shifted {
                    let _ = write!(out, r#" y="{}""#, n(baseline));
                }
                prev_shifted = shifted;
                if picture {
                    // The emoji face has one cut: a bold or a slant asked
                    // of it is a browser's own, thickened or skewed.
                    let _ = write!(
                        out,
                        r#" font-size="{}" fill="{}" font-family="{EMOJI_FACES}""#,
                        n(s.size),
                        self.color(s.color)
                    );
                } else {
                    cut(out);
                    if s.mono {
                        let _ = write!(out, r#" font-family="{MONO_FACES}""#);
                    } else if let Some(face) = s.face {
                        // A skin drawn by hand names no face of its own;
                        // words that name one (`<font:courier>`) keep it.
                        match face.name.and_then(|at| self.faces.get(at as usize)) {
                            Some(name) => {
                                let _ = write!(
                                    out,
                                    r#" font-family="{}""#,
                                    escape(&named_faces(name, face.family))
                                );
                            }
                            None if face.family != self.family => {
                                let _ =
                                    write!(out, r#" font-family="{}""#, family_faces(face.family));
                            }
                            None => {}
                        }
                    }
                }
                if let Some(decoration) = decoration.filter(|_| !ruled) {
                    let _ = write!(out, r#" text-decoration="{decoration}""#);
                }
                if width > 0.0 {
                    let _ = write!(out, r#" textLength="{}" lengthAdjust="spacing""#, n(width));
                }
                let _ = write!(out, ">{}</tspan>", escape(words));
            }
            at += run.width;
            if run.link.is_some() {
                out.push_str("</a>");
            }
        }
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
            let layer = name_first(layer, &mut named, |name| {
                self.id_layers.get(name).is_none_or(|&on| on == index)
            });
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

/// The arrows the handwriting face lacks.
const ARROWS: [char; 6] = ['→', '←', '↑', '↓', '↔', '⇒'];

/// `runs` with each arrow of [`ARROWS`] a picture of its own, as wide as
/// the face would set it, drawn by hand: the words around it keep their
/// widths in the same proportion.
fn hand_arrows(
    runs: &[crate::text::Run],
    family: Family,
) -> std::borrow::Cow<'_, [crate::text::Run]> {
    use crate::text::{Run, measure};
    if !runs
        .iter()
        .any(|run| run.icon.is_none() && !run.style.mono && run.text.contains(ARROWS))
    {
        return std::borrow::Cow::Borrowed(runs);
    }
    let mut out: Vec<Run> = Vec::with_capacity(runs.len() + 2);
    for run in runs {
        if run.icon.is_some() || run.style.mono || !run.text.contains(ARROWS) {
            out.push(run.clone());
            continue;
        }
        let whole = measure(&run.text, &run.style, family);
        let share = if whole > 0.0 { run.width / whole } else { 1.0 };
        let mut words = String::new();
        let flush = |words: &mut String, out: &mut Vec<Run>| {
            if !words.is_empty() {
                let text = std::mem::take(words);
                out.push(Run {
                    width: measure(&text, &run.style, family) * share,
                    text,
                    ..run.clone()
                });
            }
        };
        for c in run.text.chars() {
            if ARROWS.contains(&c) {
                flush(&mut words, &mut out);
                out.push(Run {
                    text: String::new(),
                    width: measure(&c.to_string(), &run.style, family) * share,
                    icon: Some(Icon {
                        picture: Picture::Arrow(c),
                        width: measure(&c.to_string(), &run.style, family) * share,
                        height: run.style.size,
                        color: None,
                    }),
                    ..run.clone()
                });
            } else {
                words.push(c);
            }
        }
        flush(&mut words, &mut out);
    }
    std::borrow::Cow::Owned(out)
}

/// An arrow drawn as a hand draws it, in a box `width` wide on `baseline`
/// for text of `size`: a shaft at the height of a dash with a head.
fn arrow_path(arrow: char, x: f32, baseline: f32, width: f32, size: f32) -> String {
    let middle = baseline - size * 0.3;
    let (left, right) = (x + width * 0.12, x + width * 0.88);
    let head = (size * 0.22).min(width * 0.4);
    let horizontal = |from: f32, to: f32| {
        // A shaft with a slight bow, and the head at `to`.
        let back = if to > from { -head } else { head };
        format!(
            "M{} {}Q{} {} {} {}M{} {}L{} {}L{} {}",
            n(from),
            n(middle + 0.4),
            n((from + to) / 2.0),
            n(middle - 0.6),
            n(to),
            n(middle),
            n(to + back),
            n(middle - head * 0.75),
            n(to),
            n(middle),
            n(to + back),
            n(middle + head * 0.75)
        )
    };
    match arrow {
        '←' => horizontal(right, left),
        '↔' => {
            let mut d = horizontal(left, right);
            d.push_str(&format!(
                "M{} {}L{} {}L{} {}",
                n(left + head),
                n(middle - head * 0.75),
                n(left),
                n(middle),
                n(left + head),
                n(middle + head * 0.75)
            ));
            d
        }
        '⇒' => {
            let gap = size * 0.08;
            format!(
                "M{} {}L{} {}M{} {}L{} {}M{} {}L{} {}L{} {}",
                n(left),
                n(middle - gap),
                n(right - head * 0.4),
                n(middle - gap),
                n(left),
                n(middle + gap),
                n(right - head * 0.4),
                n(middle + gap),
                n(right - head),
                n(middle - head * 0.85),
                n(right),
                n(middle),
                n(right - head),
                n(middle + head * 0.85)
            )
        }
        '↑' | '↓' => {
            let centre = x + width / 2.0;
            let (top, bottom) = (baseline - size * 0.72, baseline - size * 0.02);
            let (from, to, back) = if arrow == '↑' {
                (bottom, top, head)
            } else {
                (top, bottom, -head)
            };
            format!(
                "M{} {}Q{} {} {} {}M{} {}L{} {}L{} {}",
                n(centre + 0.3),
                n(from),
                n(centre - 0.5),
                n((from + to) / 2.0),
                n(centre),
                n(to),
                n(centre - head * 0.75),
                n(to + back),
                n(centre),
                n(to),
                n(centre + head * 0.75),
                n(to + back)
            )
        }
        _ => horizontal(left, right),
    }
}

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
fn sync(out: &mut String, open: &mut Option<String>, part: Option<&str>) {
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
/// (docs/adr/0037).
fn name_first(
    layer: &str,
    named: &mut std::collections::HashSet<String>,
    here: impl Fn(&str) -> bool,
) -> String {
    let mut out = String::with_capacity(layer.len() + 64);
    let mut rest = layer;
    while let Some(at) = rest.find(PART) {
        let start = at + PART.len();
        let Some(length) = rest[start..].find('"') else {
            break;
        };
        let name = &rest[start..start + length];
        out.push_str(&rest[..start + length + 1]);
        if here(name) && named.insert(name.to_owned()) {
            let _ = write!(out, r#" id="{name}""#);
        }
        rest = &rest[start + length + 1..];
    }
    out.push_str(rest);
    out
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
/// What is drawn beside a block's words, outside its `<text>`: icons, and
/// the lines under words with an emoji ([`Rule`]), after it; what is
/// behind words (`<back:…>`) before it.
#[derive(Default)]
struct Beside {
    icons: Vec<(f32, f32, Icon, Color)>,
    rules: Vec<Rule>,
    backs: Vec<(f32, f32, f32, f32, Color)>,
}

/// A line under words with an emoji, or through them, or a Creole rule,
/// from `from` to `to` at `y`.
struct Rule {
    from: f32,
    to: f32,
    y: f32,
    width: f32,
    color: Color,
    kind: Mark,
}

/// How a [`Rule`] is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Line,
    Dots,
    /// A wavy underline.
    Wave,
}

/// A wave from `from` to `to` about `y`, as high as fits a line `width`
/// thick under words.
fn wave_path(from: f32, to: f32, y: f32, width: f32) -> String {
    let step = (width * 3.5).max(2.0);
    let high = (width * 1.6).max(0.8);
    let mut d = format!("M{} {}", n(from), n(y));
    let mut x = from;
    let mut up = true;
    while x < to {
        let next = (x + step).min(to);
        let peak = if up { y - high } else { y + high };
        let _ = write!(
            d,
            "Q{} {} {} {}",
            n((x + next) / 2.0),
            n(peak),
            n(next),
            n(y)
        );
        x = next;
        up = !up;
    }
    d
}

/// The faces written for words in the face `name` of `family`: its name,
/// and where that is no generic family's, the faces of its family behind
/// it, which a viewer without it takes (`Impact, Arial, …, sans-serif`).
fn named_faces(name: &str, family: Family) -> String {
    let written = faces(name);
    if written == name && !name.contains(',') {
        format!("{name}, {}", family_faces(family))
    } else {
        written.into_owned()
    }
}

/// The faces written for words in `family` amid others.
fn family_faces(family: Family) -> &'static str {
    match family {
        Family::Inter => INTER_FACES,
        Family::Sans => SANS_FACES,
        Family::Serif => SERIF_FACES,
        Family::Mono => MONO_FACES,
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    /// What a canvas draws for each part lies in groups of that part, on
    /// each layer, balanced with the links and groups inside them; the
    /// ground is the rest.
    #[test]
    fn parts_are_groups_of_their_own_on_every_layer() {
        let mut canvas = Canvas::new("sans-serif", false);
        let ink = Stroke::new(Color::BLACK, 1.0);
        canvas.rect(
            Layer::Background,
            (0.0, 0.0, 5.0, 5.0),
            0.0,
            None,
            Some(ink),
        );
        canvas.part("Brewing", |canvas| {
            canvas.rect(
                Layer::Frames,
                (10.0, 10.0, 80.0, 60.0),
                8.0,
                None,
                Some(ink),
            );
            canvas.part("Grinding", |canvas| {
                canvas.rect(
                    Layer::Frames,
                    (20.0, 30.0, 30.0, 20.0),
                    8.0,
                    None,
                    Some(ink),
                );
            });
            let link = Link {
                url: "next.puml".into(),
                tooltip: None,
            };
            canvas.linked(Some(&link), &[Layer::Front], |canvas| {
                canvas.line(Layer::Front, (10.0, 20.0), (90.0, 20.0), ink);
            });
        });
        canvas.part("start-Brewing", |canvas| {
            canvas.line(Layer::Front, (0.0, 0.0), (1.0, 1.0), ink);
        });
        let svg = canvas.finish(4.0, None);
        assert_eq!(
            svg.matches("<g").count(),
            svg.matches("</g>").count(),
            "{svg}"
        );
        assert_eq!(
            svg.matches("<a ").count(),
            svg.matches("</a>").count(),
            "{svg}"
        );
        let named: Vec<String> = part_groups(&svg)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(named, ["Brewing", "Grinding", "Brewing", "start-Brewing"]);
        // Brewing's group of its frame holds its own box, not Grinding's.
        let brewing = &svg[svg
            .find(&format!(r#"class="{}""#, part_id("Brewing")))
            .unwrap()..];
        let brewing = &brewing[..brewing.find("</g>").unwrap()];
        assert_eq!(brewing.matches("<rect").count(), 1, "{brewing}");
        // The ground keeps what no part drew.
        let ground = without_parts(&svg).unwrap();
        assert!(!ground.contains(PART), "{ground}");
        assert_eq!(ground.matches("<rect").count(), 1, "{ground}");
        // As a file shows it: the same drawing, no groups of parts.
        let shown = unmarked(&svg);
        assert!(!shown.contains(PART), "{shown}");
        assert_eq!(shown.matches("<rect").count(), 3, "{shown}");
        assert_eq!(shown.matches("<g").count(), shown.matches("</g>").count());
        // Drawn inside another picture's note, a picture has no groups of
        // parts: its names are not the picture's.
        let inner = crate::embedded::within(Vec::new(), || {
            crate::embedded::picture("", &["[*] --> Brewing", "Brewing --> [*]"])
        })
        .expect("a picture inside");
        assert!(!inner.body.contains(PART), "{}", inner.body);
    }

    /// A part drawn within a link opened within another part is drawn as
    /// that one: the link closes inside its group.
    #[test]
    fn a_part_within_a_link_keeps_the_groups_whole() {
        let mut canvas = Canvas::new("sans-serif", false);
        let ink = Stroke::new(Color::BLACK, 1.0);
        let link = Link {
            url: "next.puml".into(),
            tooltip: None,
        };
        canvas.part("A", |canvas| {
            canvas.linked(Some(&link), &[Layer::Front], |canvas| {
                canvas.part("B", |canvas| {
                    canvas.line(Layer::Front, (0.0, 0.0), (9.0, 9.0), ink);
                });
            });
        });
        let svg = canvas.finish(4.0, None);
        let a = svg.find("<a ").unwrap();
        let close = svg.find("</a>").unwrap();
        // Between the link's opening and its close, no group opens or
        // closes: B is drawn as A.
        assert!(
            !svg[a..close].contains("<g") && !svg[a..close].contains("</g>"),
            "{svg}"
        );
        assert!(has_parts(&svg) && !svg.contains(r#"class="B""#), "{svg}");
        assert!(!has_parts(r#"<text class="x">part-of</text>"#));
    }

    #[test]
    fn a_part_s_name_is_read_back_from_its_group() {
        // A name as the drawers give it is its class, and read back so.
        let name = element("state", "Ready → Brewing");
        assert_eq!(name, "state-Ready_20__2192__20_Brewing");
        assert_eq!(part_id(&name), name);
        assert_eq!(part_name(&part_id(&name)), Some(name));
        // A character no id holds is written as an element's would be.
        assert_eq!(part_id("a b"), "a_20_b");
        assert_eq!(part_name(""), None);
    }

    /// Another engine's groups have classes too (mmdr's `node`, the Java
    /// PlantUML's `entity`): only a picture whose root says Omaspec marked
    /// its parts has any, and the others are read and left as they are.
    #[test]
    fn only_omaspec_s_own_groups_are_parts() {
        let other = r#"<svg xmlns="http://www.w3.org/2000/svg"><g class="node" transform="translate(4,5)"><rect width="3" height="3"/></g></svg>"#;
        assert!(!has_parts(other));
        assert!(part_groups(other).is_empty());
        assert_eq!(numbered(other), other);
        assert_eq!(without_parts(other), None);
        assert_eq!(unmarked(other), other);
        let own = other.replace("<svg ", &format!("<svg {MARKED} "));
        assert!(has_parts(&own));
        assert_eq!(part_groups(&own)[0].0, "node");
    }

    /// Each group of a part carries its name as a class; the first group of
    /// its shape carries it as its id too, its shadow none (docs/adr/0037).
    #[test]
    fn a_part_s_first_group_is_named_by_its_id() {
        let mut canvas = Canvas::new("sans-serif", false);
        canvas.shadows(true);
        let ink = Stroke::new(Color::BLACK, 1.0);
        canvas.part("Idle", |canvas| {
            canvas.rect(
                Layer::Frames,
                (0.0, 0.0, 40.0, 20.0),
                4.0,
                Some(Color::WHITE),
                Some(ink),
            );
            canvas.line(Layer::Front, (0.0, 0.0), (9.0, 9.0), ink);
        });
        let svg = canvas.finish(4.0, None);
        assert_eq!(svg.matches(r#"class="Idle""#).count(), 3, "{svg}");
        assert_eq!(svg.matches(r#"id="Idle""#).count(), 1, "{svg}");
        let named = svg.find(r#"id="Idle""#).unwrap();
        let shadow = svg.find(r#"opacity="0.22""#).unwrap();
        let shape = svg[shadow..].find(PART).unwrap() + shadow;
        assert!(named > shape, "the shadow is no shape: {svg}");
        assert_eq!(part_groups(&svg).len(), 3);
    }
    use crate::text::{Font, block};

    #[test]
    fn the_lines_layer_is_a_group_of_its_own_that_can_be_left_out() {
        let mut c = Canvas::new("sans-serif", false);
        c.rect(
            Layer::Frames,
            (0.0, 0.0, 20.0, 10.0),
            0.0,
            Some(Color::WHITE),
            None,
        );
        c.begin_group(Layer::Lines, "wire");
        c.polyline(
            Layer::Lines,
            &[(0.0, 5.0), (30.0, 5.0)],
            Stroke::new(Color::BLACK, 1.0),
        );
        c.end_group(Layer::Lines);
        c.polygon(
            Layer::Lines,
            &[(30.0, 5.0), (26.0, 2.0), (26.0, 8.0)],
            Some(Color::BLACK),
            None,
        );
        c.rect(
            Layer::Front,
            (40.0, 0.0, 5.0, 5.0),
            0.0,
            Some(Color::BLACK),
            None,
        );
        let svg = c.finish(0.0, None);
        assert!(
            svg.contains(r#"<g id="lines"><g id="wire"><polyline"#),
            "{svg}"
        );
        let bare = without_lines(&svg).expect("has lines");
        assert!(
            !bare.contains("<polyline") && !bare.contains("<polygon"),
            "{bare}"
        );
        assert!(
            bare.contains("<rect x=\"0\"") && bare.contains("<rect x=\"40\""),
            "{bare}"
        );
        assert_eq!(bare.matches("<g").count(), bare.matches("</g>").count());
        assert!(without_lines("<svg><g><rect/></g></svg>").is_none());
    }

    #[test]
    fn numbers_are_short() {
        assert_eq!(n(1.0), "1");
        assert_eq!(n(1.256), "1.26");
        assert_eq!(n(-0.001), "0");
        assert_eq!(n(f32::NAN), "0");
    }

    #[test]
    fn a_box_casts_a_shadow_under_its_layer_and_a_mark_none() {
        let ink = Color(0, 0, 0);
        let white = Some(Color(255, 255, 255));
        let draw = |shadows: bool| {
            let mut canvas = Canvas::new("sans-serif", false);
            canvas.shadows(shadows);
            let stroke = Some(Stroke::new(ink, 1.0));
            canvas.rect(Layer::Front, (0.0, 0.0, 80.0, 30.0), 4.0, white, stroke);
            canvas.ellipse(Layer::Front, (120.0, 15.0), (20.0, 15.0), white, stroke);
            // An arrowhead, a line and a box without a border cast none.
            canvas.polygon(
                Layer::Front,
                &[(0.0, 50.0), (8.0, 54.0), (0.0, 58.0)],
                white,
                stroke,
            );
            canvas.rect(Layer::Front, (0.0, 70.0, 80.0, 30.0), 0.0, white, None);
            canvas.finish(10.0, None)
        };
        let plain = draw(false);
        assert!(!plain.contains("opacity"), "{plain}");
        let cast = draw(true);
        let shade = cast.find(r#"opacity="0.22""#).expect("a shadow");
        assert!(shade < cast.find(r##"fill="#FFFFFF""##).unwrap(), "{cast}");
        assert_eq!(cast.matches(r##"fill="#000000"/>"##).count(), 2, "{cast}");
    }

    #[test]
    fn draws_and_escapes() {
        let mut c = Canvas::new("sans-serif", false);
        c.rect(
            Layer::Front,
            (5.0, 5.0, 20.0, 10.0),
            2.5,
            Some(Color::WHITE),
            Some(Stroke::new(Color::BLACK, 0.5)),
        );
        let b = block(
            "a < b & \"c\"\u{1}",
            Font::new(10.0, Color::BLACK),
            Family::Sans,
        )
        .unwrap();
        c.text(Layer::Front, &b, (5.0, 20.0), Align::Left);
        let svg = c.finish(5.0, None);
        assert!(svg.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg" width="#));
        assert!(svg.contains(r##"<rect x="5" y="5" width="20" height="10" rx="2.5" ry="2.5" fill="#FFFFFF" stroke="#000000" stroke-width="0.5"/>"##));
        assert!(svg.contains(r#"<g transform="translate(0,0)">"#), "{svg}");
        assert!(svg.contains("a &lt; b &amp; &quot;c&quot;\u{fffd}"));
    }

    /// REQ-068: words in the generic sans-serif or serif name the faces
    /// they were measured in, and those as wide, before the generic one;
    /// Arial first, for a viewer that takes only the first. A face the
    /// diagram names stays as named.
    #[test]
    fn generic_words_name_the_faces_they_were_measured_in() {
        for generic in ["sans-serif", "SansSerif", " sans "] {
            assert_eq!(faces(generic), SANS_FACES);
        }
        assert!(SANS_FACES.starts_with("Arial, Liberation Sans"));
        assert!(faces("serif").starts_with("Times New Roman, Liberation Serif"));
        assert_eq!(faces("Lato"), "Lato");
        // The face of our own has the sans-serif's faces behind it.
        assert_eq!(faces(FACE), INTER_FACES);
        assert_eq!(INTER_FACES, format!("{FACE}, {SANS_FACES}"));
        assert!(faces("Monospace").starts_with("Courier New, Liberation Mono"));
        // A list keeps its faces; its generic name gives those behind it.
        assert_eq!(faces("Inter, sans-serif"), format!("Inter, {SANS_FACES}"));
        assert_eq!(faces("Inter, \"Segoe UI\""), "Inter, \"Segoe UI\"");
        let mut c = Canvas::new("sans-serif", false);
        let word = block("Book", Font::new(12.0, Color::BLACK), Family::Sans).unwrap();
        c.text(Layer::Front, &word, (4.0, 4.0), Align::Left);
        let svg = c.finish(4.0, None);
        assert!(
            svg.contains(&format!(r#"font-family="{SANS_FACES}""#)),
            "{svg}"
        );
    }

    #[test]
    fn a_sketch_sets_the_handwriting_face_and_not_a_bold_one() {
        let mut c = Canvas::new("sans-serif", false);
        c.sketch(true);
        let word = block(
            "Book",
            Font::new(12.0, Color::BLACK).bold().italic(),
            Family::Sans,
        )
        .unwrap();
        c.text(Layer::Front, &word, (4.0, 4.0), Align::Left);
        let svg = c.finish(4.0, None);
        assert!(
            svg.contains(&format!("font-family=\"{HAND_FONT}\"")),
            "{svg}"
        );
        assert!(!svg.contains("font-weight"), "{svg}");
        assert!(!svg.contains("font-style"), "{svg}");
        // A monospaced run keeps its face.
        let code = block("\"\"id\"\"", Font::new(12.0, Color::BLACK), Family::Sans).unwrap();
        let mut c = Canvas::new("sans-serif", false);
        c.sketch(true);
        c.text(Layer::Front, &code, (4.0, 4.0), Align::Left);
        let svg = c.finish(4.0, None);
        assert!(
            svg.contains(&format!(r#"font-family="{MONO_FACES}""#)),
            "{svg}"
        );
    }

    #[test]
    fn a_card_with_no_border_is_drawn_by_hand() {
        let mut c = Canvas::new("sans-serif", false);
        c.sketch(true);
        c.card(
            Layer::Bars,
            (0.0, 0.0, 80.0, 40.0),
            6.0,
            Color::hex(0x88AADD),
        );
        let svg = c.finish(0.0, None);
        assert!(!svg.contains("<rect"), "{svg}");
        assert!(svg.contains(r#"stroke-linecap="round""#), "{svg}");
    }

    #[test]
    fn a_fill_with_no_border_is_drawn_by_hand() {
        let mut c = Canvas::new("sans-serif", false);
        c.sketch(true);
        c.rect(
            Layer::Bars,
            (0.0, 0.0, 40.0, 20.0),
            4.0,
            Some(Color::hex(0xDDEEFF)),
            None,
        );
        let svg = c.finish(0.0, None);
        assert!(!svg.contains("<rect"), "{svg}");
        assert!(svg.contains("<path"), "{svg}");
    }

    #[test]
    fn a_label_ground_stays_straight() {
        let mut c = Canvas::new("sans-serif", false);
        c.sketch(true);
        c.plain(|c| {
            c.rect(
                Layer::Frames,
                (0.0, 0.0, 40.0, 16.0),
                3.0,
                Some(Color::WHITE),
                None,
            );
        });
        let svg = c.finish(0.0, None);
        assert!(svg.contains("<rect"), "{svg}");
        assert!(!svg.contains(r#"stroke-linecap="round""#), "{svg}");
    }

    /// Turned words take the room of their turned corners, not that of
    /// the words lying flat.
    #[test]
    fn turned_words_take_the_room_they_stand_in() {
        let mut c = Canvas::new("sans-serif", false);
        let block = crate::text::block(
            "a-long-commit-id",
            Font::new(12.0, Color::BLACK),
            c.family(),
        )
        .unwrap();
        c.text_turned(Layer::Front, &block, (100.0, 50.0), Align::Right, -45.0);
        let (left, right) = c.width_span();
        let half = std::f32::consts::FRAC_1_SQRT_2;
        // Its right end at the anchor, its words running down to the left.
        assert!(
            (right - (100.0 + block.height * half)).abs() < 0.5,
            "{right}"
        );
        assert!((left - (100.0 - block.width * half)).abs() < 0.5, "{left}");
        assert!(c.top() > 50.0 - 0.5, "{}", c.top());
        let svg = c.finish(0.0, None);
        assert!(
            svg.contains(r#"<g transform="rotate(-45 100 50)"><text"#),
            "{svg}"
        );
    }

    /// An emoji stands in a span of the emoji faces, so a viewer takes
    /// none of a text face's outlines for it; the words around it keep the
    /// text's face (REQ-051).
    #[test]
    fn an_emoji_is_set_in_the_emoji_faces() {
        let mut c = Canvas::new("Inter, DejaVu Sans, Noto Color Emoji", false);
        let block =
            crate::text::block("v1 😱 & 👨‍👩‍👧 go", Font::new(12.0, Color::BLACK), c.family()).unwrap();
        c.text(Layer::Front, &block, (0.0, 0.0), Align::Left);
        let svg = c.finish(0.0, None);
        let pieces: Vec<&str> = svg
            .split("<tspan")
            .skip(1)
            .map(|piece| piece.split_once('>').map_or("", |(_, rest)| rest))
            .map(|words| words.split("</tspan>").next().unwrap_or(words))
            .collect();
        assert_eq!(pieces, ["v1 ", "😱", " &amp; ", "👨‍👩‍👧", " go"]);
        let face = format!(r#"font-family="{EMOJI_FACES}""#);
        assert_eq!(svg.matches(&face).count(), 2, "{svg}");
        // Side by side, their lengths those of the whole.
        let lengths: f32 = svg
            .split("textLength=\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next()?.parse::<f32>().ok())
            .sum();
        assert!(
            (lengths - block.width).abs() < 0.1,
            "{lengths} {}",
            block.width
        );
    }

    /// Each icon in the words has an id of its own, and a mark seen as
    /// words are takes the next: no icon's id repeats in a picture.
    #[test]
    fn each_icon_has_an_id_of_its_own() {
        let mut c = Canvas::new("sans-serif", false);
        let font = Font::new(12.0, Color::BLACK);
        let words = crate::text::block("<&cloud> up <&bolt>", font, c.family()).unwrap();
        c.text(Layer::Front, &words, (0.0, 0.0), Align::Left);
        c.begin_icon(Layer::Front);
        c.ellipse(
            Layer::Front,
            (4.0, 30.0),
            (2.0, 2.0),
            Some(Color::BLACK),
            None,
        );
        c.end_group(Layer::Front);
        let svg = c.finish(0.0, None);
        let ids: Vec<&str> = svg
            .split(r#"<g id=""#)
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .collect();
        assert_eq!(ids, ["icon", "icon-2", "icon-3"], "{svg}");
        assert!(ids.iter().all(|id| is_icon(id)));
        for not in ["icons", "icon-", "icon-x", "node-icon", "grid"] {
            assert!(!is_icon(not), "{not}");
        }
    }

    /// In monochrome an emoji, which keeps its own colors whatever the
    /// fill, is grayed with its words; words without one are not filtered.
    /// An emoji's piece takes no cut, and a line under words with one is
    /// one line of its own under all of them.
    #[test]
    fn an_emoji_is_gray_in_monochrome_upright_and_underlined_with_its_words() {
        let mut c = Canvas::new("sans-serif", true);
        let font = Font::new(12.0, Color(255, 0, 0));
        let with = crate::text::block("ship 🚀", font, c.family()).unwrap();
        let without = crate::text::block("plain", font, c.family()).unwrap();
        c.text(Layer::Front, &with, (0.0, 0.0), Align::Left);
        c.text(Layer::Front, &without, (0.0, 20.0), Align::Left);
        let svg = c.finish(0.0, None);
        assert!(svg.contains(&format!(r#"<filter id="{GRAY}""#)), "{svg}");
        assert_eq!(
            svg.matches(&format!(r#"filter="url(#{GRAY})""#)).count(),
            1,
            "{svg}"
        );
        let mut plain = Canvas::new("sans-serif", false);
        let font = Font::new(12.0, Color::BLACK).bold();
        let block = crate::text::block("<u>go 🚀 now</u>", font, plain.family()).unwrap();
        plain.text(Layer::Front, &block, (0.0, 0.0), Align::Left);
        let svg = plain.finish(0.0, None);
        assert!(!svg.contains("<filter"), "{svg}");
        assert!(!svg.contains("text-decoration="), "{svg}");
        let rule = format!(r#"H{}""#, n(block.width));
        assert_eq!(svg.matches("<path d=\"M0 ").count(), 1, "{svg}");
        assert!(svg.contains(&rule), "{svg}");
        let emoji = svg
            .split(&format!(r#"font-family="{EMOJI_FACES}""#))
            .next()
            .unwrap();
        let piece = &emoji[emoji.rfind("<tspan").unwrap()..];
        assert!(!piece.contains("font-weight"), "{piece}");
    }

    #[test]
    fn monochrome_grays_everything() {
        let mut c = Canvas::new("sans-serif", true);
        c.rect(
            Layer::Front,
            (0.0, 0.0, 1.0, 1.0),
            0.0,
            Some(Color(255, 0, 0)),
            None,
        );
        assert!(c.finish(0.0, None).contains("#4D4D4D"));
    }

    #[test]
    fn a_name_takes_the_first_line_of_its_words() {
        for text in [
            "Idea",
            " Idea \\nmore",
            "Idea\nmore",
            "Idea<br>more",
            "Idea<BR/>more",
        ] {
            assert_eq!(first_line(text), "Idea", "{text}");
        }
        assert_eq!(link_name("A", "B", "yes\\nsure"), "link-A-B-yes");
    }
}
