//! How a timing diagram looks. A skinparam that would change the picture
//! but is not drawn declines the diagram; skinparams of other diagram
//! types are ignored.

use super::RowKind;
use crate::Declined;
use crate::color::{Color, Paint};
use crate::common::{Skinparam, normalize_key};
use crate::style::{self, Element, Prop};
use crate::svg::Stroke;
use crate::text::Font;

const ROW_PROPS: &[Prop] = &[
    Prop::BackGroundColor,
    Prop::LineColor,
    Prop::LineThickness,
    Prop::LineStyle,
    Prop::FontColor,
    Prop::FontSize,
    Prop::FontStyle,
    Prop::RoundCorner,
];

/// What `<style>` blocks reach in a timing diagram.
pub const ELEMENTS: &[Element] = &[
    Element::keys(
        &["document", "timingDiagram"],
        &[
            (Prop::BackGroundColor, "BackgroundColor"),
            (Prop::LineColor, "TimingLineColor"),
            (Prop::LineThickness, "TimingLineThickness"),
            (Prop::FontColor, "TimingFontColor"),
            (Prop::FontSize, "TimingFontSize"),
            (Prop::FontStyle, "TimingFontStyle"),
            (Prop::RoundCorner, "RoundCorner"),
            (Prop::Padding, "TimingPadding"),
            (Prop::Margin, "TimingMargin"),
        ],
    ),
    Element::new(
        &["document", "timingDiagram", "concise"],
        "Concise",
        ROW_PROPS,
    )
    .own(&[
        (Prop::Padding, "ConcisePadding"),
        (Prop::Margin, "ConciseMargin"),
    ]),
    Element::new(
        &["document", "timingDiagram", "robust"],
        "Robust",
        ROW_PROPS,
    )
    .own(&[
        (Prop::Padding, "RobustPadding"),
        (Prop::Margin, "RobustMargin"),
    ]),
    Element::new(&["document", "timingDiagram", "clock"], "Clock", ROW_PROPS).own(&[
        (Prop::Padding, "ClockPadding"),
        (Prop::Margin, "ClockMargin"),
    ]),
    Element::new(
        &["document", "timingDiagram", "binary"],
        "Binary",
        ROW_PROPS,
    )
    .own(&[
        (Prop::Padding, "BinaryPadding"),
        (Prop::Margin, "BinaryMargin"),
    ]),
    Element::new(
        &["document", "timingDiagram", "analog"],
        "Analog",
        ROW_PROPS,
    )
    .own(&[
        (Prop::Padding, "AnalogPadding"),
        (Prop::Margin, "AnalogMargin"),
    ]),
    Element::new(
        &["document", "timingDiagram", "rectangle"],
        "Rectangle",
        ROW_PROPS,
    )
    .own(&[
        (Prop::Padding, "RectanglePadding"),
        (Prop::Margin, "RectangleMargin"),
    ]),
    Element::new(
        &["document", "timingDiagram", "arrow"],
        "Arrow",
        &[
            Prop::LineColor,
            Prop::LineThickness,
            Prop::LineStyle,
            Prop::FontColor,
            Prop::FontSize,
            Prop::FontStyle,
        ],
    )
    .own(&[(Prop::HeadColor, "ArrowHeadColor")]),
    Element::new(
        &["document", "timingDiagram", "constraintArrow"],
        "ConstraintArrow",
        &[
            Prop::LineColor,
            Prop::LineThickness,
            Prop::LineStyle,
            Prop::FontColor,
            Prop::FontSize,
            Prop::FontStyle,
        ],
    )
    .own(&[(Prop::HeadColor, "ConstraintArrowHeadColor")]),
    Element::new(
        &["document", "timingDiagram", "highlight"],
        "Highlight",
        &[
            Prop::BackGroundColor,
            Prop::LineColor,
            Prop::LineThickness,
            Prop::LineStyle,
            Prop::FontColor,
            Prop::FontSize,
            Prop::FontStyle,
        ],
    )
    .own(&[
        (Prop::Padding, "HighlightPadding"),
        (Prop::Margin, "HighlightMargin"),
    ]),
    Element::new(
        &["document", "timingDiagram", "note"],
        "Note",
        &[
            Prop::BackGroundColor,
            Prop::LineColor,
            Prop::LineThickness,
            Prop::FontColor,
            Prop::FontSize,
            Prop::FontStyle,
            Prop::RoundCorner,
        ],
    )
    .own(&[(Prop::Padding, "NotePadding"), (Prop::Margin, "NoteMargin")]),
    Element::new(
        &["document", "timingDiagram", "timeline"],
        "Timeline",
        &[
            Prop::LineColor,
            Prop::LineThickness,
            Prop::FontColor,
            Prop::FontSize,
            Prop::FontStyle,
        ],
    ),
    Element::new(
        &["document", "timingDiagram", "timegrid"],
        "Timegrid",
        &[Prop::LineColor, Prop::LineThickness, Prop::LineStyle],
    ),
    Element::new(
        &["document", "timingDiagram", "legend"],
        "Legend",
        style::LEGEND,
    )
    .own(&[
        (Prop::Padding, "LegendPadding"),
        (Prop::Margin, "LegendMargin"),
    ]),
];

/// Style overrides for one participant kind (`concise`, `robust`, `clock`, `binary`, `analog`, `rectangle`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KindStyle {
    pub fill: Option<Color>,
    pub border: Option<Color>,
    pub width: Option<f32>,
    pub dash: Option<(f32, f32)>,
    pub font_color: Option<Color>,
    pub font_size: Option<f32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub round: Option<f32>,
}

impl KindStyle {
    pub fn apply_font(&self, mut font: Font) -> Font {
        if let Some(c) = self.font_color {
            font.color = c;
        }
        if let Some(s) = self.font_size {
            font.size = s;
        }
        if let Some(b) = self.bold {
            font.bold = b;
        }
        if let Some(i) = self.italic {
            font.italic = i;
        }
        font
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Skin {
    pub font_name: String,
    pub monochrome: bool,
    /// `skinparam handwritten true`: shapes drawn by hand (docs/adr/0023).
    pub sketch: bool,
    /// `skinparam shadowing true`: the boxes cast a shadow.
    pub shadow: bool,
    /// `style strictuml`: an open arrow head.
    pub strict: bool,
    pub background: Paint,
    /// `roundCorner`, already halved, for concise and rectangle boxes.
    pub round: f32,
    pub label: Font,
    pub state: Font,
    pub note_fill: Color,
    pub note_border: Color,
    pub note_width: f32,
    pub note_round: f32,
    pub note: Font,
    /// The boxes of concise and rectangle rows, and an initial state.
    pub box_fill: Color,
    pub box_border: Color,
    /// The lines of robust, binary, clock and analog rows.
    pub line: Color,
    pub line_width: f32,
    pub concise: KindStyle,
    pub robust: KindStyle,
    pub clock: KindStyle,
    pub binary: KindStyle,
    pub analog: KindStyle,
    pub rectangle: KindStyle,
    pub highlight: Color,
    pub highlight_border: Option<Stroke>,
    pub highlight_font: Font,
    pub arrow: Stroke,
    pub arrow_head: Option<Color>,
    pub arrow_font: Font,
    pub constraint_arrow: Option<Stroke>,
    pub constraint_head: Option<Color>,
    pub constraint_font: Option<Font>,
    pub timeline_color: Option<Color>,
    pub timeline_width: f32,
    pub timeline_font: Option<Font>,
    pub grid_color: Option<Color>,
    pub title: Font,
    pub header: Font,
    pub footer: Font,
    pub caption: Font,
}

impl Default for Skin {
    fn default() -> Self {
        let black = Color::BLACK;
        let dark = Color::hex(0x181818);
        let gray = Color::hex(0x888888);
        Skin {
            font_name: crate::FACE.into(),
            monochrome: false,
            sketch: false,
            shadow: false,
            strict: false,
            background: None,
            round: 0.0,
            label: Font::new(14.0, black),
            state: Font::new(12.0, black),
            note_fill: Color::hex(0xFEFFDD),
            note_border: dark,
            note_width: 1.0,
            note_round: 2.0,
            note: Font::new(12.0, black),
            box_fill: Color::hex(0xF1F1F1),
            box_border: dark,
            line: dark,
            line_width: 1.5,
            concise: KindStyle::default(),
            robust: KindStyle::default(),
            clock: KindStyle::default(),
            binary: KindStyle::default(),
            analog: KindStyle::default(),
            rectangle: KindStyle::default(),
            highlight: Color::hex(0xFFF3C4),
            highlight_border: None,
            highlight_font: Font::new(12.0, black),
            arrow: Stroke::new(dark, 1.0),
            arrow_head: None,
            arrow_font: Font::new(12.0, black),
            constraint_arrow: None,
            constraint_head: None,
            constraint_font: None,
            timeline_color: None,
            timeline_width: 1.0,
            timeline_font: None,
            grid_color: None,
            title: Font::new(14.0, black).bold(),
            header: Font::new(10.0, gray),
            footer: Font::new(10.0, gray),
            caption: Font::new(14.0, black),
        }
    }
}

/// Skinparams of other diagram types, by the start of their normalized key.
const OTHER: &[&str] = &[
    "activity",
    "actor",
    "agent",
    "artifact",
    "boundary",
    "box",
    "card",
    "circle",
    "class",
    "cloud",
    "collections",
    "component",
    "control",
    "database",
    "diamond",
    "entity",
    "file",
    "folder",
    "frame",
    "gantt",
    "genericdisplay",
    "hexagon",
    "interface",
    "json",
    "legend",
    "lifeline",
    "mainframe",
    "map",
    "mindmap",
    "node",
    "object",
    "package",
    "participant",
    "partition",
    "queue",
    "sequence",
    "stack",
    "state",
    "storage",
    "swimlane",
    "usecase",
    "wbs",
];

const NO_EFFECT: &[&str] = &[
    "dpi",
    "nodesep",
    "ranksep",
    "svglinktarget",
    "linetype",
    "timingpadding",
    "timingmargin",
    "concisepadding",
    "concisemargin",
    "robustpadding",
    "robustmargin",
    "clockpadding",
    "clockmargin",
    "binarypadding",
    "binarymargin",
    "analogpadding",
    "analogmargin",
    "rectanglepadding",
    "rectanglemargin",
    "highlightpadding",
    "highlightmargin",
    "notepadding",
    "notemargin",
];

#[derive(Default)]
struct Owned {
    label: bool,
    state: bool,
    note: bool,
    arrow: bool,
    highlight: bool,
    title: bool,
    header: bool,
    footer: bool,
    caption: bool,
}

impl Skin {
    pub fn row_style(&self, kind: RowKind) -> KindStyle {
        match kind {
            RowKind::Concise => self.concise,
            RowKind::Robust => self.robust,
            RowKind::Clock => self.clock,
            RowKind::Binary => self.binary,
            RowKind::Analog => self.analog,
            RowKind::Rectangle => self.rectangle,
        }
    }

    pub fn from_params(params: &[Skinparam]) -> Result<Skin, Declined> {
        let mut skin = Skin::default();
        let mut font_size = None;
        let mut font_color = None;
        let mut owned = Owned::default();
        for p in params {
            let key = normalize_key(&p.key);
            let value = p.value.trim();
            if OTHER.iter().any(|t| key.starts_with(t)) || NO_EFFECT.contains(&key.as_str()) {
                continue;
            }
            if let Some((slot, prop)) = split_kind(&mut skin, &key) {
                apply_kind(slot, prop, p)?;
                continue;
            }
            match key.as_str() {
                "monochrome" => skin.monochrome = p.flag()?,
                "handwritten" => skin.sketch = p.flag()?,
                "shadowing" => skin.shadow = p.flag()?,
                "style" => {
                    if value.eq_ignore_ascii_case("strictuml") {
                        skin.strict = true;
                    } else {
                        return Err(p.unsupported());
                    }
                }
                "defaultfontname" => {
                    let name = value.trim_matches('"');
                    if name.is_empty() || name.contains(['<', '>', '"', '&']) {
                        return Err(p.unsupported());
                    }
                    skin.font_name = name.to_owned();
                }
                "defaultfontsize" => font_size = Some(p.number(4.0, 100.0)?),
                "defaultfontcolor" => font_color = Some(p.solid()?),
                "timingfontcolor" => {
                    let c = p.solid()?;
                    skin.label.color = c;
                    skin.state.color = c;
                    owned.label = true;
                    owned.state = true;
                }
                "timingfontsize" => {
                    let s = p.number(4.0, 100.0)?;
                    skin.label.size = s;
                    skin.state.size = s;
                    owned.label = true;
                    owned.state = true;
                }
                "timingfontstyle" => {
                    let (b, i) = parse_font_style(p)?;
                    (skin.label.bold, skin.label.italic) = (b, i);
                    (skin.state.bold, skin.state.italic) = (b, i);
                }
                "timinglinecolor" => {
                    let c = p.solid()?;
                    skin.line = c;
                    skin.box_border = c;
                }
                "timinglinethickness" => skin.line_width = p.number(0.1, 20.0)?,
                "roundcorner" => skin.round = p.corner()?,
                "backgroundcolor" => skin.background = p.paint()?,
                "arrowcolor" | "arrowbordercolor" => skin.arrow.color = p.solid()?,
                "arrowthickness" | "arrowborderthickness" => {
                    skin.arrow.width = p.number(0.1, 20.0)?;
                }
                "arrowborderstyle" => skin.arrow.dash = parse_dash(p)?,
                "arrowheadcolor" => {
                    skin.arrow_head = if value.eq_ignore_ascii_case("none") {
                        None
                    } else {
                        p.paint()?
                    };
                }
                "arrowfontsize" => {
                    skin.arrow_font.size = p.number(4.0, 100.0)?;
                    owned.arrow = true;
                }
                "arrowfontcolor" => {
                    skin.arrow_font.color = p.solid()?;
                    owned.arrow = true;
                }
                "arrowfontstyle" => {
                    (skin.arrow_font.bold, skin.arrow_font.italic) = parse_font_style(p)?;
                }
                "constraintarrowcolor" | "constraintarrowbordercolor" => {
                    let mut st = skin.constraint_arrow.unwrap_or(skin.arrow);
                    st.color = p.solid()?;
                    skin.constraint_arrow = Some(st);
                }
                "constraintarrowthickness" | "constraintarrowborderthickness" => {
                    let mut st = skin.constraint_arrow.unwrap_or(skin.arrow);
                    st.width = p.number(0.1, 20.0)?;
                    skin.constraint_arrow = Some(st);
                }
                "constraintarrowborderstyle" => {
                    let mut st = skin.constraint_arrow.unwrap_or(skin.arrow);
                    st.dash = parse_dash(p)?;
                    skin.constraint_arrow = Some(st);
                }
                "constraintarrowheadcolor" => {
                    skin.constraint_head = if value.eq_ignore_ascii_case("none") {
                        None
                    } else {
                        p.paint()?
                    };
                }
                "constraintarrowfontcolor" => {
                    let mut f = skin.constraint_font.unwrap_or(skin.arrow_font);
                    f.color = p.solid()?;
                    skin.constraint_font = Some(f);
                }
                "constraintarrowfontsize" => {
                    let mut f = skin.constraint_font.unwrap_or(skin.arrow_font);
                    f.size = p.number(4.0, 100.0)?;
                    skin.constraint_font = Some(f);
                }
                "constraintarrowfontstyle" => {
                    let mut f = skin.constraint_font.unwrap_or(skin.arrow_font);
                    (f.bold, f.italic) = parse_font_style(p)?;
                    skin.constraint_font = Some(f);
                }
                "highlightbackgroundcolor" => {
                    if let Some(c) = p.paint()? {
                        skin.highlight = c;
                    }
                }
                "highlightbordercolor" => {
                    let mut st = skin
                        .highlight_border
                        .unwrap_or_else(|| Stroke::new(skin.box_border, 1.0));
                    if let Some(c) = p.paint()? {
                        st.color = c;
                        skin.highlight_border = Some(st);
                    } else {
                        skin.highlight_border = None;
                    }
                }
                "highlightborderthickness" => {
                    let mut st = skin
                        .highlight_border
                        .unwrap_or_else(|| Stroke::new(skin.box_border, 1.0));
                    st.width = p.number(0.0, 20.0)?;
                    skin.highlight_border = (st.width > 0.0).then_some(st);
                }
                "highlightborderstyle" => {
                    let mut st = skin
                        .highlight_border
                        .unwrap_or_else(|| Stroke::new(skin.box_border, 1.0));
                    st.dash = parse_dash(p)?;
                    skin.highlight_border = Some(st);
                }
                "highlightfontcolor" => {
                    skin.highlight_font.color = p.solid()?;
                    owned.highlight = true;
                }
                "highlightfontsize" => {
                    skin.highlight_font.size = p.number(4.0, 100.0)?;
                    owned.highlight = true;
                }
                "highlightfontstyle" => {
                    (skin.highlight_font.bold, skin.highlight_font.italic) = parse_font_style(p)?;
                }
                "timelinebordercolor" => skin.timeline_color = p.paint()?,
                "timelineborderthickness" => skin.timeline_width = p.number(0.1, 20.0)?,
                "timelinefontcolor" => {
                    let mut f = skin.timeline_font.unwrap_or(skin.header);
                    f.color = p.solid()?;
                    skin.timeline_font = Some(f);
                }
                "timelinefontsize" => {
                    let mut f = skin.timeline_font.unwrap_or(skin.header);
                    f.size = p.number(4.0, 100.0)?;
                    skin.timeline_font = Some(f);
                }
                "timelinefontstyle" => {
                    let mut f = skin.timeline_font.unwrap_or(skin.header);
                    (f.bold, f.italic) = parse_font_style(p)?;
                    skin.timeline_font = Some(f);
                }
                "timegridbordercolor" => skin.grid_color = p.paint()?,
                "timegridborderthickness" | "timegridborderstyle" => {}
                "notebackgroundcolor" => {
                    if let Some(c) = p.paint()? {
                        skin.note_fill = c;
                    }
                }
                "notebordercolor" => skin.note_border = p.solid()?,
                "noteborderthickness" => skin.note_width = p.number(0.0, 20.0)?,
                "noteroundcorner" => skin.note_round = p.corner()?,
                "notefontsize" => {
                    skin.note.size = p.number(4.0, 100.0)?;
                    owned.note = true;
                }
                "notefontcolor" => {
                    skin.note.color = p.solid()?;
                    owned.note = true;
                }
                "notefontstyle" => (skin.note.bold, skin.note.italic) = parse_font_style(p)?,
                "titlefontsize" => {
                    skin.title.size = p.number(4.0, 100.0)?;
                    owned.title = true;
                }
                "titlefontcolor" => {
                    skin.title.color = p.solid()?;
                    owned.title = true;
                }
                "titlefontstyle" => (skin.title.bold, skin.title.italic) = parse_font_style(p)?,
                "headerfontsize" => {
                    skin.header.size = p.number(4.0, 100.0)?;
                    owned.header = true;
                }
                "headerfontcolor" => {
                    skin.header.color = p.solid()?;
                    owned.header = true;
                }
                "headerfontstyle" => (skin.header.bold, skin.header.italic) = parse_font_style(p)?,
                "footerfontsize" => {
                    skin.footer.size = p.number(4.0, 100.0)?;
                    owned.footer = true;
                }
                "footerfontcolor" => {
                    skin.footer.color = p.solid()?;
                    owned.footer = true;
                }
                "footerfontstyle" => (skin.footer.bold, skin.footer.italic) = parse_font_style(p)?,
                "captionfontsize" => {
                    skin.caption.size = p.number(4.0, 100.0)?;
                    owned.caption = true;
                }
                "captionfontcolor" => {
                    skin.caption.color = p.solid()?;
                    owned.caption = true;
                }
                "captionfontstyle" => {
                    (skin.caption.bold, skin.caption.italic) = parse_font_style(p)?;
                }
                _ => return Err(p.unsupported()),
            }
        }
        apply_default(&mut skin, font_size, font_color, &owned);
        if let Some(background) = skin.background
            && background.is_dark()
        {
            skin.on_dark(background, font_color.unwrap_or(Color::WHITE));
        }
        Ok(skin)
    }

    fn on_dark(&mut self, background: Color, ink: Color) {
        self.box_fill = background.mix(ink, 0.12);
        self.box_border = background.mix(ink, 0.6);
        self.line = ink;
        let tint = if self.arrow.color.is_dark() {
            ink
        } else {
            self.arrow.color
        };
        self.highlight = background.mix(tint, 0.25);
    }
}

fn split_kind<'a, 'b>(skin: &'a mut Skin, key: &'b str) -> Option<(&'a mut KindStyle, &'b str)> {
    if let Some(rest) = key.strip_prefix("concise") {
        Some((&mut skin.concise, rest))
    } else if let Some(rest) = key.strip_prefix("robust") {
        Some((&mut skin.robust, rest))
    } else if let Some(rest) = key.strip_prefix("clock") {
        Some((&mut skin.clock, rest))
    } else if let Some(rest) = key.strip_prefix("binary") {
        Some((&mut skin.binary, rest))
    } else if let Some(rest) = key.strip_prefix("analog") {
        Some((&mut skin.analog, rest))
    } else if let Some(rest) = key.strip_prefix("rectangle") {
        Some((&mut skin.rectangle, rest))
    } else {
        None
    }
}

fn apply_kind(slot: &mut KindStyle, prop: &str, p: &Skinparam) -> Result<(), Declined> {
    match prop {
        "backgroundcolor" => slot.fill = p.paint()?,
        "bordercolor" | "linecolor" => slot.border = p.paint()?,
        "borderthickness" | "linethickness" => slot.width = Some(p.number(0.1, 20.0)?),
        "borderstyle" | "linestyle" => slot.dash = parse_dash(p)?,
        "fontcolor" => slot.font_color = Some(p.solid()?),
        "fontsize" => slot.font_size = Some(p.number(4.0, 100.0)?),
        "fontstyle" => {
            let (b, i) = parse_font_style(p)?;
            slot.bold = Some(b);
            slot.italic = Some(i);
        }
        "roundcorner" => slot.round = Some(p.corner()?),
        _ => return Err(p.unsupported()),
    }
    Ok(())
}

fn parse_font_style(p: &Skinparam) -> Result<(bool, bool), Declined> {
    let v = p.value.trim().to_ascii_lowercase();
    let words: Vec<&str> = v.split_whitespace().collect();
    if words.is_empty()
        || words
            .iter()
            .any(|w| !matches!(*w, "plain" | "normal" | "bold" | "italic"))
    {
        return Err(p.unsupported());
    }
    Ok((words.contains(&"bold"), words.contains(&"italic")))
}

fn parse_dash(p: &Skinparam) -> Result<Option<(f32, f32)>, Declined> {
    let v = p.value.trim().to_ascii_lowercase();
    match v.as_str() {
        "0" | "solid" | "none" | "continuous" => Ok(None),
        "dashed" => Ok(Some((6.0, 4.0))),
        "dotted" => Ok(Some((2.0, 2.0))),
        _ => {
            let sep = if v.contains(';') {
                ';'
            } else if v.contains('-') {
                '-'
            } else if v.contains(',') {
                ','
            } else {
                return Err(p.unsupported());
            };
            let Some((a, b)) = v.split_once(sep) else {
                return Err(p.unsupported());
            };
            let Ok(on) = a.trim().parse::<f32>() else {
                return Err(p.unsupported());
            };
            let Ok(off) = b.trim().parse::<f32>() else {
                return Err(p.unsupported());
            };
            if on <= 0.0 && off <= 0.0 {
                Ok(None)
            } else if on > 0.0 && off > 0.0 {
                Ok(Some((on, off)))
            } else {
                Err(p.unsupported())
            }
        }
    }
}

fn apply_default(skin: &mut Skin, size: Option<f32>, color: Option<Color>, owned: &Owned) {
    let slots = [
        (&mut skin.label, owned.label),
        (&mut skin.state, owned.state),
        (&mut skin.note, owned.note),
        (&mut skin.arrow_font, owned.arrow),
        (&mut skin.highlight_font, owned.highlight),
        (&mut skin.title, owned.title),
        (&mut skin.header, owned.header),
        (&mut skin.footer, owned.footer),
        (&mut skin.caption, owned.caption),
    ];
    for (font, own) in slots {
        if let Some(size) = size
            && !own
        {
            font.size = size;
        }
        if let Some(c) = color
            && !own
        {
            font.color = c;
        }
    }
}
