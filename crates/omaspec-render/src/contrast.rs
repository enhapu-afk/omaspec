//! How well a picture reads, from its SVG as drawn: each text against what
//! lies under it, and each line against the paper. The paper is white,
//! as exports and the pane lay a picture on it, unless the picture fills
//! it with a color of its own.
//!
//! What lies under a text is the last shape filled before it whose filled
//! path holds the middle of the text, its fill blended over what lies under it
//! by its opacity; the paper where there is none. Gradients and patterns
//! count as the color of their first stop, or not at all. The lines of a
//! chart's grid ([`omaspec_uml::GRID`]) only guide the eye and are left
//! out.

use crate::export::usvg::{self, Node, Paint};
use crate::export::{self, ExportError};

/// A color as `(r, g, b)`.
pub type Rgb = (u8, u8, u8);

/// What a [`Pair`] is about.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// A text, with its words.
    Text(String),
    /// A line or a border: a stroke.
    Line,
}

/// A color drawn on another.
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    pub kind: Kind,
    /// Its color, blended by its opacity over `on`.
    pub color: Rgb,
    /// What it is drawn on: what lies under a text, the paper under a line.
    pub on: Rgb,
    /// Where it is, in the picture's units: `(x, y, width, height)`.
    pub at: (f32, f32, f32, f32),
    /// The gradient a text lies on, by its id, where `on` is one's first
    /// stop.
    pub gradient: Option<String>,
    /// The id of the text it is in, where that has one.
    pub text: Option<String>,
}

impl Pair {
    /// The WCAG contrast ratio of the pair, 1 to 21.
    pub fn ratio(&self) -> f32 {
        ratio(self.color, self.on)
    }
}

/// The WCAG contrast ratio of two colors, 1 to 21.
pub fn ratio(a: Rgb, b: Rgb) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn luminance((r, g, b): Rgb) -> f32 {
    let channel = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.039_28 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

/// Every text and line of `svg`, with what it is drawn on.
pub fn pairs(svg: &str) -> Result<Vec<Pair>, ExportError> {
    let tree = export::parse(svg)?;
    let mut walk = Walk {
        filled: Vec::new(),
        pairs: Vec::new(),
        on_shapes: Vec::new(),
        paper: WHITE,
        size: (tree.size().width(), tree.size().height()),
    };
    walk.group(tree.root(), 1.0, (false, false));
    // A line lies on the paper, whatever filled it first; an icon keeps
    // what lies under it.
    let paper = walk.paper;
    for (i, pair) in walk.pairs.iter_mut().enumerate() {
        if pair.kind == Kind::Line && !walk.on_shapes.contains(&i) {
            pair.on = paper;
        }
    }
    Ok(walk.pairs)
}

const WHITE: Rgb = (255, 255, 255);

/// A filled shape, in the order drawn.
struct Filled<'a> {
    rect: usvg::Rect,
    data: &'a usvg::tiny_skia_path::Path,
    inv: Option<usvg::Transform>,
    even_odd: bool,
    color: Rgb,
    opacity: f32,
    /// Its gradient's id, where it is filled with one.
    gradient: Option<String>,
}

struct Walk<'a> {
    filled: Vec<Filled<'a>>,
    pairs: Vec<Pair>,
    /// The lines among `pairs` that are icons in the words.
    on_shapes: Vec<usize>,
    /// The paper: white, or the fill of a shape that covers the picture.
    paper: Rgb,
    size: (f32, f32),
}

impl<'a> Walk<'a> {
    /// The nodes of `group`; in a `grid`, lines need not stand out.
    /// `marks`: the group is (inside) a grid, an icon.
    fn group(&mut self, group: &'a usvg::Group, opacity: f32, (grid, icon): (bool, bool)) {
        let opacity = opacity * group.opacity().get();
        let grid = grid || group.id() == omaspec_uml::GRID;
        let icon = icon || omaspec_uml::is_icon(group.id());
        for node in group.children() {
            match node {
                Node::Group(inner) => self.group(inner, opacity, (grid, icon)),
                Node::Path(path) => self.path(path, opacity, (grid, icon)),
                Node::Text(text) => self.text(text, opacity),
                Node::Image(_) => {}
            }
        }
    }

    fn path(&mut self, path: &'a usvg::Path, opacity: f32, (grid, icon): (bool, bool)) {
        if !path.is_visible() {
            return;
        }
        let rect = path.abs_bounding_box();
        if let Some(fill) = path.fill()
            && let Some(color) = color(fill.paint())
        {
            let opacity = opacity * fill.opacity().get();
            if opacity > 0.0 {
                // A shape over the whole picture is its paper.
                if self.filled.is_empty()
                    && opacity >= 1.0
                    && rect.left() <= 0.5
                    && rect.top() <= 0.5
                    && rect.right() >= self.size.0 - 0.5
                    && rect.bottom() >= self.size.1 - 0.5
                {
                    self.paper = color;
                }
                let gradient = match fill.paint() {
                    Paint::LinearGradient(g) => Some(g.id().to_owned()),
                    Paint::RadialGradient(g) => Some(g.id().to_owned()),
                    _ => None,
                };
                self.filled.push(Filled {
                    rect,
                    data: path.data(),
                    inv: path.abs_transform().invert(),
                    even_odd: matches!(fill.rule(), usvg::FillRule::EvenOdd),
                    color,
                    opacity,
                    gradient,
                });
            }
        }
        if let Some(stroke) = path.stroke().filter(|_| !grid)
            && let Some(color) = color(stroke.paint())
        {
            let opacity = opacity * stroke.opacity().get();
            if opacity > 0.0 && stroke.width().get() > 0.0 {
                // A line runs over the page; an icon in the words is seen
                // as they are, against what lies under it.
                let on = if icon {
                    self.on_shapes.push(self.pairs.len());
                    self.under((
                        rect.x() + rect.width() / 2.0,
                        rect.y() + rect.height() / 2.0,
                    ))
                } else {
                    self.paper
                };
                self.pairs.push(Pair {
                    kind: Kind::Line,
                    color: blend(color, on, opacity),
                    on,
                    at: (rect.x(), rect.y(), rect.width(), rect.height()),
                    gradient: None,
                    text: None,
                });
            }
        }
    }

    fn text(&mut self, text: &usvg::Text, opacity: f32) {
        let rect = text.abs_bounding_box();
        let middle = (
            rect.x() + rect.width() / 2.0,
            rect.y() + rect.height() / 2.0,
        );
        // Each span is measured where its own glyphs stand, which are laid
        // out in the order written: words on a band of their own color in
        // a note are not the note's other words.
        let ts = text.abs_transform();
        let id = (!text.id().is_empty()).then(|| text.id().to_owned());
        let mut glyphs = text.layouted().iter().flat_map(|span| {
            let size = span.font_size.get();
            span.positioned_glyphs
                .iter()
                .map(move |glyph| (glyph, size))
        });
        for chunk in text.chunks() {
            for span in chunk.spans() {
                let slice = chunk
                    .text()
                    .get(span.start()..span.end())
                    .unwrap_or_default();
                let mut taken = 0;
                let mut points = Vec::new();
                while taken < slice.len() {
                    let Some((glyph, size)) = glyphs.next() else {
                        break;
                    };
                    // A character drawn with several glyphs gives its
                    // text to one of them.
                    taken += glyph.text.len();
                    let t = glyph.transform();
                    points.push((t.tx, t.ty, size));
                }
                let at = match taken == slice.len() {
                    true => span_middle(&points, ts).unwrap_or(middle),
                    false => middle,
                };
                if !span.is_visible() {
                    continue;
                }
                let Some(fill) = span.fill() else {
                    continue;
                };
                let Some(color) = color(fill.paint()) else {
                    continue;
                };
                let words = slice.trim().to_owned();
                if words.is_empty() {
                    continue;
                }
                let (on, gradient) = self.ground(at);
                let opacity = opacity * fill.opacity().get();
                self.pairs.push(Pair {
                    kind: Kind::Text(words),
                    color: blend(color, on, opacity),
                    on,
                    at: (rect.x(), rect.y(), rect.width(), rect.height()),
                    gradient,
                    text: id.clone(),
                });
            }
        }
    }

    /// The color at `point` of what was filled so far.
    fn under(&self, point: (f32, f32)) -> Rgb {
        self.ground(point).0
    }

    /// The color at `point` of what was filled so far, and the gradient
    /// it is, where the first opaque shape there has one and nothing lies
    /// over it.
    fn ground(&self, (x, y): (f32, f32)) -> (Rgb, Option<String>) {
        let layers = self.filled.iter().rev().filter(|f| {
            f.rect.left() <= x
                && x <= f.rect.right()
                && f.rect.top() <= y
                && y <= f.rect.bottom()
                && path_contains(f.data, f.inv, f.even_odd, (x, y))
        });
        // From the top down to the first opaque one, then blended upwards.
        let (mut base, mut gradient) = (self.paper, None);
        let mut over = Vec::new();
        for layer in layers {
            if layer.opacity >= 1.0 {
                base = layer.color;
                gradient = layer.gradient.clone().filter(|_| over.is_empty());
                break;
            }
            over.push(layer);
        }
        let color = over
            .iter()
            .rev()
            .fold(base, |below, f| blend(f.color, below, f.opacity));
        (color, gradient)
    }
}

/// Whether `(x, y)` lies inside `data` after transforming into the path's
/// local coordinates via `inv`, using the non-zero or even-odd winding rule.
/// Prevents non-rectangular shapes (such as adjacent pie wedges) whose
/// axis-aligned bounding boxes overlap from stealing text hit-tests.
fn path_contains(
    data: &usvg::tiny_skia_path::Path,
    inv: Option<usvg::Transform>,
    even_odd: bool,
    (x, y): (f32, f32),
) -> bool {
    let Some(inv) = inv else {
        return false;
    };
    let mut pt = usvg::tiny_skia_path::Point::from_xy(x, y);
    inv.map_point(&mut pt);
    let (px, py) = (pt.x, pt.y);
    let mut winding: i32 = 0;
    let mut edge = |a: (f32, f32), b: (f32, f32)| {
        if a.1 <= py {
            if b.1 > py && (b.0 - a.0) * (py - a.1) - (px - a.0) * (b.1 - a.1) > 0.0 {
                winding += 1;
            }
        } else if b.1 <= py && (b.0 - a.0) * (py - a.1) - (px - a.0) * (b.1 - a.1) < 0.0 {
            winding -= 1;
        }
    };
    let mut start = None;
    let mut curr = (0.0_f32, 0.0_f32);
    const STEPS: usize = 8;
    for seg in data.segments() {
        match seg {
            usvg::tiny_skia_path::PathSegment::MoveTo(p) => {
                if let Some(s) = start {
                    edge(curr, s);
                }
                curr = (p.x, p.y);
                start = Some(curr);
            }
            usvg::tiny_skia_path::PathSegment::LineTo(p) => {
                let next = (p.x, p.y);
                edge(curr, next);
                curr = next;
            }
            usvg::tiny_skia_path::PathSegment::QuadTo(p1, p2) => {
                let p0 = curr;
                for step in 1..=STEPS {
                    let t = step as f32 / STEPS as f32;
                    let u = 1.0 - t;
                    let next = (
                        u * u * p0.0 + 2.0 * u * t * p1.x + t * t * p2.x,
                        u * u * p0.1 + 2.0 * u * t * p1.y + t * t * p2.y,
                    );
                    edge(curr, next);
                    curr = next;
                }
            }
            usvg::tiny_skia_path::PathSegment::CubicTo(p1, p2, p3) => {
                let p0 = curr;
                for step in 1..=STEPS {
                    let t = step as f32 / STEPS as f32;
                    let u = 1.0 - t;
                    let next = (
                        u * u * u * p0.0
                            + 3.0 * u * u * t * p1.x
                            + 3.0 * u * t * t * p2.x
                            + t * t * t * p3.x,
                        u * u * u * p0.1
                            + 3.0 * u * u * t * p1.y
                            + 3.0 * u * t * t * p2.y
                            + t * t * t * p3.y,
                    );
                    edge(curr, next);
                    curr = next;
                }
            }
            usvg::tiny_skia_path::PathSegment::Close => {
                if let Some(s) = start.take() {
                    edge(curr, s);
                    curr = s;
                }
            }
        }
    }
    if let Some(s) = start {
        edge(curr, s);
    }
    if even_odd {
        winding % 2 != 0
    } else {
        winding != 0
    }
}

/// The middle of the glyphs standing at `points` (their origins on the
/// baseline, with their size), on the picture: halfway along them, a
/// third of their size over the baseline.
fn span_middle(points: &[(f32, f32, f32)], ts: usvg::Transform) -> Option<(f32, f32)> {
    let (first, last) = (points.first()?, points.last()?);
    let size = points.iter().map(|p| p.2).fold(0.0, f32::max);
    let x = (first.0.min(last.0) + first.0.max(last.0) + size * 0.5) / 2.0;
    let y = points.iter().map(|p| p.1).sum::<f32>() / points.len() as f32 - size / 3.0;
    let mut point = usvg::tiny_skia_path::Point::from_xy(x, y);
    ts.map_point(&mut point);
    Some((point.x, point.y))
}

fn color(paint: &Paint) -> Option<Rgb> {
    match paint {
        Paint::Color(c) => Some((c.red, c.green, c.blue)),
        Paint::LinearGradient(g) => g.stops().first().map(stop),
        Paint::RadialGradient(g) => g.stops().first().map(stop),
        Paint::Pattern(_) => None,
    }
}

fn stop(stop: &usvg::Stop) -> Rgb {
    let c = stop.color();
    (c.red, c.green, c.blue)
}

/// `color` at `opacity` over `on`.
fn blend(color: Rgb, on: Rgb, opacity: f32) -> Rgb {
    let a = opacity.clamp(0.0, 1.0);
    let mix = |c: u8, o: u8| (f32::from(c) * a + f32::from(o) * (1.0 - a)).round() as u8;
    (mix(color.0, on.0), mix(color.1, on.1), mix(color.2, on.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_reads_against_the_box_it_lies_in_and_a_line_against_the_paper() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">
            <rect width="200" height="100" fill="#101010"/>
            <rect x="10" y="10" width="80" height="40" fill="#303030" stroke="#202020"/>
            <text x="20" y="35" font-family="sans-serif" font-size="12" fill="#e0e0e0">Idle</text>
            <text x="120" y="80" font-family="sans-serif" font-size="12" fill="#e0e0e0" fill-opacity="0.5">note</text>
            </svg>"##;
        let pairs = pairs(svg).unwrap();
        let idle = pairs
            .iter()
            .find(|p| p.kind == Kind::Text("Idle".into()))
            .unwrap();
        assert_eq!(idle.on, (0x30, 0x30, 0x30));
        let note = pairs
            .iter()
            .find(|p| p.kind == Kind::Text("note".into()))
            .unwrap();
        assert_eq!(note.on, (0x10, 0x10, 0x10));
        assert_eq!(note.color, (0x78, 0x78, 0x78));
        let border = pairs.iter().find(|p| p.kind == Kind::Line).unwrap();
        assert_eq!(
            (border.color, border.on),
            ((0x20, 0x20, 0x20), (0x10, 0x10, 0x10))
        );
        assert!(border.ratio() < 1.2);
        assert!((ratio((0, 0, 0), WHITE) - 21.0).abs() < 0.01);
    }

    /// A text on a gradient knows which: the colors that turn with it are
    /// read from its stops.
    #[test]
    fn a_text_knows_the_gradient_it_lies_on() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">
            <defs><linearGradient id="g7"><stop offset="0" stop-color="#FFC0CB"/>
            <stop offset="1" stop-color="#FFFFE0"/></linearGradient></defs>
            <rect x="0" y="0" width="100" height="100" fill="url(#g7)"/>
            <rect x="100" y="0" width="100" height="100" fill="#FFC0CB"/>
            <text x="20" y="50" font-size="12" fill="#000000">on it</text>
            <text x="120" y="50" font-size="12" fill="#000000">beside</text>
        </svg>"##;
        let pairs = pairs(svg).unwrap();
        let of = |words: &str| {
            pairs
                .iter()
                .find(|p| p.kind == Kind::Text(words.into()))
                .unwrap()
                .clone()
        };
        assert_eq!(of("on it").gradient.as_deref(), Some("g7"));
        assert_eq!(of("on it").on, (0xFF, 0xC0, 0xCB));
        assert_eq!(of("beside").gradient, None);
    }

    #[test]
    fn a_grid_need_not_stand_out() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="40">
            <g id="grid"><path d="M 10 0 L 10 40" stroke="#eeeeee"/></g>
            <path d="M 0 20 L 100 20" stroke="#000000"/>
            </svg>"##;
        let pairs = pairs(svg).unwrap();
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].color, (0, 0, 0));
    }

    /// Every icon is seen against what lies under it, as words are, not
    /// only the picture's first.
    #[test]
    fn each_icon_lies_on_its_box() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="40">
            <rect x="5" y="5" width="190" height="30" fill="#303030"/>
            <g id="icon"><path d="M 10 10 L 20 20" fill="none" stroke="#e0e0e0"/></g>
            <g id="icon-2"><path d="M 110 10 L 120 20" fill="none" stroke="#e0e0e0"/></g>
            </svg>"##;
        let pairs = pairs(svg).unwrap();
        assert_eq!(pairs.len(), 2, "{pairs:?}");
        for pair in pairs {
            assert_eq!(pair.on, (0x30, 0x30, 0x30), "{pair:?}");
        }
    }

    #[test]
    fn a_picture_without_a_ground_lies_on_white_paper() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="40">
            <path d="M 0 20 L 100 20" stroke="#cccccc"/>
            </svg>"##;
        let pairs = pairs(svg).unwrap();
        assert_eq!(pairs[0].on, WHITE);
        assert!(pairs[0].ratio() < 3.0);
    }

    #[test]
    fn adjacent_wedges_match_the_wedge_containing_the_text_not_a_neighbors_bbox() {
        // Two right triangles sharing the diagonal from (0,100) to (100,0):
        // their axis-aligned bounding boxes are identical, but (25,25) lies
        // only inside the upper-left red triangle, not the lower-right green one.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
            <path d="M 0 0 L 100 0 L 0 100 Z" fill="#800000"/>
            <path d="M 100 0 L 100 100 L 0 100 Z" fill="#008000"/>
            <text x="15" y="30" font-size="12" fill="#ffffff">8%</text>
        </svg>"##;
        let pairs = pairs(svg).unwrap();
        let pct = pairs
            .iter()
            .find(|p| p.kind == Kind::Text("8%".into()))
            .unwrap();
        assert_eq!(pct.on, (0x80, 0x00, 0x00));
    }
}
