//! Colors and lines: the theme's palette, `classDef`, `style` and
//! `linkStyle`. A color this cannot read leaves the diagram to mmdr.

use mermaid_rs_renderer::ir::{EdgeStyleOverride, NodeStyle};
use mermaid_rs_renderer::{EdgeStyle, Graph, Theme};
use omaspec_uml::{Color, Paint, Stroke, parse_color};

use super::shape::Shape;

pub(super) struct Palette {
    pub size: f32,
    /// The room around a box's words, as a share of the drawer's own
    /// (`flowchart.padding`, REQ-111).
    pub padding: f32,
    /// How far apart the boxes stand (`flowchart.nodeSpacing` and
    /// `rankSpacing`, REQ-110).
    pub spacing: omaspec_uml::graph::Spacing,
    /// Where a flowchart label wraps (`flowchart.wrappingWidth`, REQ-183);
    /// none for the default [`super::WRAP`] scaled to the font.
    pub wrap: Option<f32>,
    pub fill: Paint,
    pub text: Color,
    /// Text drawn on the page background (diagram title, edge labels),
    /// guaranteed to contrast against `background` (REQ-245).
    pub page_text: Color,
    pub border: Color,
    pub line: Color,
    pub background: Color,
    pub cluster_fill: Paint,
    /// Text drawn on subgraph / swimlane headers, guaranteed to contrast
    /// against `cluster_fill` (or `background` when clear, REQ-245).
    pub cluster_text: Color,
    pub cluster_border: Color,
    /// Fill and border of the decisions (diamonds, hexagons), the
    /// terminals (stadiums, circles) and the stores (cylinders), when a
    /// skin pack colors the shapes by kind; else they take the nodes'.
    pub decision: Option<(Paint, Color)>,
    pub terminal: Option<(Paint, Color)>,
    pub store: Option<(Paint, Color)>,
    /// Whether the editorial skin pack is active (REQ-195): unmarked nodes
    /// stay neutral with 1-px hairlines, and `accent` / `highlight` classes
    /// take the single editorial accent color unless defined by the author.
    pub editorial: bool,
}

/// The colors of `theme`, and, with a skin pack in `source`, the colors
/// of its shapes by kind: Mermaid's own theme knows one color for every
/// node, so a pack's `secondaryColor` is the decisions', `tertiaryColor`
/// the stores' and `actorBkg` the terminals', with their borders.
pub(super) fn palette(theme: &Theme, source: &str) -> Option<Palette> {
    let fill = must_color(&theme.primary_color)?;
    let text = must_color(&theme.primary_text_color)?;
    let border = must_color(&theme.primary_border_color)?;
    let line = must_color(&theme.line_color)?;
    let background = must_color(&theme.background)?;
    let pack = omaspec_core::skin::current(source);
    let packed = pack.is_some();
    let editorial = pack == Some(omaspec_core::skin::Pack::Editorial);
    let init = packed
        .then(|| super::super::head::init(source).ok().flatten())
        .flatten();
    let variable = |name: &str| {
        init.as_ref()?
            .get("themeVariables")?
            .get(name)?
            .as_str()
            .and_then(must_color)
    };
    let kind = |fill: &str, border_of: Option<Color>| {
        let fill = must_color(fill)?;
        Some((Some(fill), border_of.unwrap_or(border)))
    };
    let (decision, terminal, store) = if packed {
        (
            kind(&theme.secondary_color, variable("secondaryBorderColor")),
            kind(
                &theme.sequence_actor_fill,
                must_color(&theme.sequence_actor_border),
            ),
            kind(&theme.tertiary_color, variable("tertiaryBorderColor")),
        )
    } else {
        (None, None, None)
    };
    // A cluster color mmdr stores as `rgba(...)` cannot be read. The frame
    // then uses the state colors; the diagram is still drawn.
    let fallback_text = must_color(&theme.text_color);
    let cluster_bg = must_color(&theme.cluster_background).unwrap_or(fill);
    let page_text = crate::mermaid::contrast_text(text, fallback_text, background);
    let cluster_text = crate::mermaid::contrast_text(text, fallback_text, cluster_bg);
    Some(Palette {
        size: theme.font_size.clamp(4.0, 96.0),
        padding: 1.0,
        spacing: omaspec_uml::graph::Spacing::default(),
        wrap: None,
        fill: Some(fill),
        text,
        page_text,
        border,
        line,
        background,
        cluster_fill: Some(cluster_bg),
        cluster_text,
        cluster_border: must_color(&theme.cluster_border).unwrap_or(border),
        decision,
        terminal,
        store,
        editorial,
    })
}

impl Palette {
    /// The fill and the border of a node of `shape`.
    pub fn of(&self, shape: Shape) -> (Paint, Color) {
        let own = match shape {
            Shape::Diamond | Shape::Hexagon => self.decision,
            Shape::Stadium | Shape::Circle | Shape::DoubleCircle => self.terminal,
            Shape::Cylinder => self.store,
            _ => None,
        };
        own.unwrap_or((self.fill, self.border))
    }
}

enum Ink {
    Color(Color),
    Clear,
}

fn ink(value: &str) -> Option<Ink> {
    let v = value.trim();
    if v.eq_ignore_ascii_case("none") || v.eq_ignore_ascii_case("transparent") {
        return Some(Ink::Clear);
    }
    match parse_color(v).ok()? {
        Some(color) => Some(Ink::Color(color)),
        None => Some(Ink::Clear),
    }
}

fn must_color(value: &str) -> Option<Color> {
    match ink(value)? {
        Ink::Color(color) => Some(color),
        Ink::Clear => None,
    }
}

pub(super) struct Look {
    pub fill: Paint,
    pub border: Option<Stroke>,
    pub text: Color,
}

pub(super) fn look_for(style: &NodeStyle, fill: Paint, border: Color, text: Color) -> Option<Look> {
    let own = match &style.fill {
        None => None,
        Some(value) => match ink(value)? {
            Ink::Color(color) => Some(color),
            Ink::Clear => None,
        },
    };
    let fill = if style.fill.is_some() { own } else { fill };
    let border_color = match style.stroke.as_ref().or(style.line_color.as_ref()) {
        None => Some(border),
        Some(value) => match ink(value)? {
            Ink::Color(color) => Some(color),
            Ink::Clear => None,
        },
    };
    let text = match &style.text_color {
        None => text,
        Some(value) => match ink(value)? {
            Ink::Color(color) => color,
            Ink::Clear => return None,
        },
    };
    let width = match style.stroke_width {
        None => 1.0,
        Some(width) if width.is_finite() && width >= 0.0 => width,
        Some(_) => return None,
    };
    let dash = match &style.stroke_dasharray {
        None => None,
        Some(value) => dash_of(value)?,
    };
    let border = border_color.filter(|_| width > 0.0).map(|color| {
        let mut stroke = Stroke::new(color, width);
        stroke.dash = dash;
        stroke
    });
    Some(Look { fill, border, text })
}

fn dash_of(value: &str) -> Option<Option<(f32, f32)>> {
    let parts: Vec<&str> = value
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect();
    if value.trim().eq_ignore_ascii_case("none") {
        return Some(None);
    }
    match parts.as_slice() {
        [] => Some(None),
        [one] => Some(Some((one.parse().ok()?, one.parse().ok()?))),
        [on, off, ..] => Some(Some((on.parse().ok()?, off.parse().ok()?))),
    }
}

/// The style of a node or subgraph: `classDef default` (Mermaid gives it to
/// every node), its classes, then its own `style` lines. Under
/// `--look editorial` (`editorial`), classes named `accent` or `highlight`
/// without a user `classDef` take the single editorial accent palette.
pub(super) fn styled_node(graph: &Graph, id: &str, editorial: bool) -> NodeStyle {
    let mut style = NodeStyle::default();
    if let Some(def) = graph.class_defs.get("default") {
        overlay_node(&mut style, def);
    }
    apply_classes(&mut style, graph, graph.node_classes.get(id), editorial);
    apply_classes(&mut style, graph, graph.subgraph_classes.get(id), editorial);
    if let Some(add) = graph.node_styles.get(id) {
        overlay_node(&mut style, add);
    }
    if let Some(add) = graph.subgraph_styles.get(id) {
        overlay_node(&mut style, add);
    }
    style
}

fn apply_classes(
    style: &mut NodeStyle,
    graph: &Graph,
    names: Option<&Vec<String>>,
    editorial: bool,
) {
    let Some(names) = names else {
        return;
    };
    for name in names {
        if let Some(def) = graph.class_defs.get(name) {
            overlay_node(style, def);
        } else if editorial
            && (name.eq_ignore_ascii_case("accent") || name.eq_ignore_ascii_case("highlight"))
        {
            style.fill = Some(omaspec_core::skin::EDITORIAL_ACCENT_FILL.to_owned());
            style.stroke = Some(omaspec_core::skin::EDITORIAL_ACCENT_BORDER.to_owned());
            style.text_color = Some(omaspec_core::skin::EDITORIAL_ACCENT_TEXT.to_owned());
            style.stroke_width = Some(1.0);
        }
    }
}

fn overlay_node(style: &mut NodeStyle, add: &NodeStyle) {
    if add.fill.is_some() {
        style.fill.clone_from(&add.fill);
    }
    if add.stroke.is_some() {
        style.stroke.clone_from(&add.stroke);
    }
    if add.text_color.is_some() {
        style.text_color.clone_from(&add.text_color);
    }
    if add.stroke_width.is_some() {
        style.stroke_width = add.stroke_width;
    }
    if add.stroke_dasharray.is_some() {
        style.stroke_dasharray.clone_from(&add.stroke_dasharray);
    }
    if add.line_color.is_some() {
        style.line_color.clone_from(&add.line_color);
    }
}

/// The line of edge `index` and the color of its label.
pub(super) fn edge_look(graph: &Graph, index: usize, palette: &Palette) -> Option<(Stroke, Color)> {
    let mut style = EdgeStyleOverride::default();
    if let Some(add) = &graph.edge_style_default {
        overlay_edge(&mut style, add);
    }
    if let Some(add) = graph.edge_styles.get(&index) {
        overlay_edge(&mut style, add);
    }
    let edge = &graph.edges[index];
    let color = match &style.stroke {
        None => palette.line,
        Some(value) => match ink(value)? {
            Ink::Color(color) => color,
            Ink::Clear => return None,
        },
    };
    let width = match style.stroke_width {
        Some(width) if width.is_finite() && width >= 0.0 => width,
        Some(_) => return None,
        None if edge.style == EdgeStyle::Thick => 2.0,
        None => 1.0,
    };
    let dash = match &style.dasharray {
        Some(value) => dash_of(value)?,
        None if edge.style == EdgeStyle::Dotted => Some((1.5, 3.0)),
        None => None,
    };
    let label = match &style.label_color {
        None => palette.page_text,
        Some(value) => match ink(value)? {
            Ink::Color(color) => color,
            Ink::Clear => return None,
        },
    };
    let mut stroke = Stroke::new(color, width);
    stroke.dash = dash;
    Some((stroke, label))
}

fn overlay_edge(style: &mut EdgeStyleOverride, add: &EdgeStyleOverride) {
    if add.stroke.is_some() {
        style.stroke.clone_from(&add.stroke);
    }
    if add.stroke_width.is_some() {
        style.stroke_width = add.stroke_width;
    }
    if add.dasharray.is_some() {
        style.dasharray.clone_from(&add.dasharray);
    }
    if add.label_color.is_some() {
        style.label_color.clone_from(&add.label_color);
    }
}
