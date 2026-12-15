//! How an activity diagram looks: PlantUML's default style for it, changed
//! by skinparams, which PlantUML turns into styles, and by `<style>`
//! blocks. A skinparam that would change the diagram but is not drawn yet
//! declines it; those for other diagram types are ignored.

use super::Skinparam;
use crate::Declined;
use crate::color::{Color, Gradient, Paint};
use crate::common::normalize_key;
use crate::style::{Element, LEGEND, Prop};
use crate::svg::Stroke;
use crate::text::Font;

/// The look of a shape: its fill, its border, its text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub fill: Paint,
    pub gradient: Option<Gradient>,
    pub border: Color,
    pub thickness: f32,
    pub font: Font,
}

/// Where the test of an `if`, a `while`, a `repeat` or a `switch` stands,
/// as `skinparam conditionStyle` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Condition {
    /// `inside`: between the pointed ends of a hexagon.
    Inside,
    /// `InsideDiamond`: in a diamond.
    InsideDiamond,
    /// `diamond`: beside an empty diamond; a row of `elseif`s keeps its
    /// hexagons, as PlantUML draws it.
    Beside,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Skin {
    pub font_name: String,
    pub monochrome: bool,
    /// `skinparam handwritten true`: shapes drawn by hand (docs/adr/0023).
    pub sketch: bool,
    /// `skinparam shadowing true`: the boxes cast a shadow.
    pub shadow: bool,
    /// `skinparam style strictuml`: plain triangles for arrow heads.
    pub strict: bool,
    pub background: Paint,
    pub page_gradient: Option<Gradient>,
    /// The box of an action.
    pub activity: Look,
    /// Corner radius of an action's box; PlantUML's `RoundCorner` is twice it.
    pub round: f32,
    /// Between an action's box and its text.
    pub padding: f32,
    /// The diamonds of `if`, `while` and `repeat`, with their tests.
    pub diamond: Look,
    /// `skinparam conditionStyle`: where a test stands.
    pub condition: Condition,
    /// `skinparam ConditionEndStyle hline`: branches come together on a
    /// line, not in a diamond.
    pub merge_line: bool,
    pub arrow: Stroke,
    /// `skinparam ArrowHeadColor`, a style's `HeadColor`: the heads of
    /// the arrows in the diagram's arrow color; one with a color of its
    /// own keeps it in its head, as in PlantUML.
    pub arrow_head: Option<Color>,
    /// `skinparam ArrowHeadColor none`: lines without heads, but those
    /// written in a style of their own.
    pub heads: bool,
    /// `!pragma useVerticalIf on` ([`crate::common::Frame::vertical_if`]).
    pub vertical_if: bool,
    /// How far a line's corners curve; none with `linetype ortho` or `polyline`. Less
    /// than a state's, as an activity's runs are short.
    pub curve: f32,
    /// `skinparam linetype polyline`: straight diagonal segments (REQ-213).
    pub polyline: bool,
    pub arrow_font: Font,
    pub start: Color,
    /// `stop` and `end`.
    pub end: Color,
    /// The bars of `fork`.
    pub bar: Color,
    pub lane_border: Color,
    pub lane_thickness: f32,
    pub lane_font: Font,
    pub note: Look,
    /// The frame of a partition or a group.
    pub partition: Look,
    /// How round the corners of that frame are, as `round` is an action's.
    pub partition_round: f32,
    /// The other frames: of a group, a package, a rectangle and a card,
    /// which `<style>` reaches as `composite`, with partitions.
    pub frame: Look,
    pub frame_round: f32,
    pub title_font: Font,
    pub header_font: Font,
    pub footer_font: Font,
    pub caption_font: Font,
}

impl Default for Skin {
    fn default() -> Self {
        let black = Color::BLACK;
        let dark = Color::hex(0x181818);
        let gray = Color::hex(0x888888);
        let shape = Look {
            fill: Some(Color::hex(0xF1F1F1)),
            gradient: None,
            border: dark,
            thickness: 0.5,
            font: Font::new(12.0, black),
        };
        Skin {
            font_name: crate::FACE.into(),
            monochrome: false,
            sketch: false,
            shadow: false,
            strict: false,
            background: None,
            page_gradient: None,
            activity: shape,
            round: 12.5,
            padding: 10.0,
            diamond: Look {
                font: Font::new(11.0, black),
                ..shape
            },
            condition: Condition::Inside,
            heads: true,
            vertical_if: false,
            merge_line: false,
            arrow: Stroke::new(dark, 1.0),
            arrow_head: None,
            curve: CURVE,
            polyline: false,
            arrow_font: Font::new(11.0, black),
            start: Color::hex(0x222222),
            end: Color::hex(0x222222),
            bar: Color::hex(0x555555),
            lane_border: black,
            lane_thickness: 1.5,
            lane_font: Font::new(18.0, black),
            note: Look {
                fill: Some(Color::hex(0xFEFFDD)),
                gradient: None,
                border: dark,
                thickness: 0.5,
                font: Font::new(13.0, black),
            },
            partition: Look {
                fill: None,
                gradient: None,
                border: black,
                thickness: 1.5,
                font: Font::new(14.0, black),
            },
            partition_round: 0.0,
            frame: Look {
                fill: None,
                gradient: None,
                border: black,
                thickness: 1.5,
                font: Font::new(14.0, black),
            },
            frame_round: 0.0,
            title_font: Font::new(14.0, black).bold(),
            header_font: Font::new(10.0, gray),
            footer_font: Font::new(10.0, gray),
            caption_font: Font::new(14.0, black),
        }
    }
}

/// How far an activity's line curves at a corner at most.
pub const CURVE: f32 = 16.0;

/// Skinparams of other diagram types, by the start of their key, and of
/// the legend and the main frame, which every type draws the same way.
const OTHER_TYPES: [&str; 43] = [
    "actor",
    "agent",
    "artifact",
    "boundary",
    "box",
    "card",
    "class",
    "cloud",
    "collections",
    "component",
    "control",
    "database",
    "entity",
    "file",
    "folder",
    "frame",
    "genericdisplay",
    "interface",
    "json",
    "label",
    "legend",
    "lifeline",
    "mainframe",
    "map",
    "maxmessagesize",
    "mindmap",
    "node",
    "object",
    "package",
    "participant",
    "queue",
    "rectangle",
    "responsemessagebelowarrow",
    "sequence",
    "stack",
    "state",
    "stereotype",
    "storage",
    "timing",
    "usecase",
    "wbs",
    "yaml",
    "circledcharacter",
];

/// Skinparams that change nothing in an SVG of an activity diagram.
const NO_EFFECT: [&str; 5] = [
    "dpi",
    "nodesep",
    "ranksep",
    "svglinktarget",
    "minclasswidth",
];

/// Elements with a font, by their skinparam name.
const FONTS: [&str; 12] = [
    "activitydiamond",
    "activity",
    "arrow",
    "swimlanetitle",
    "note",
    "partition",
    "composite",
    "title",
    "header",
    "footer",
    "caption",
    "default",
];

impl Skin {
    /// The look of a frame of `kind`, and how round its corners are.
    pub fn frame_of(&self, kind: super::FrameKind) -> (&Look, f32) {
        match kind {
            super::FrameKind::Partition => (&self.partition, self.partition_round),
            _ => (&self.frame, self.frame_round),
        }
    }

    pub fn from_params(params: &[Skinparam]) -> Result<Skin, Declined> {
        let mut skin = Skin::default();
        // Font settings for every element, applied after the rest so an
        // element's own setting wins whatever the order.
        let mut font_size = None;
        let mut font_color = None;
        let mut own_size = Vec::new();
        let mut own_color = Vec::new();
        for p in params {
            let key = normalize_key(&p.key);
            let value = p.value.trim();

            if OTHER_TYPES.iter().any(|t| key.starts_with(t)) || NO_EFFECT.contains(&key.as_str()) {
                continue;
            }
            match key.as_str() {
                "monochrome" => skin.monochrome = p.flag()?,
                "linetype" => {
                    let lt = crate::curve::linetype_kind(p)?;
                    skin.curve = match lt {
                        crate::curve::LineType::Curved => CURVE,
                        crate::curve::LineType::Ortho | crate::curve::LineType::Polyline => 0.0,
                    };
                    skin.polyline = lt == crate::curve::LineType::Polyline;
                }
                "handwritten" => skin.sketch = p.flag()?,
                "shadowing" | "activityshadowing" => skin.shadow = p.flag()?,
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
                "roundcorner" | "activityroundcorner" => skin.round = p.corner()?,
                "backgroundcolor" => (skin.background, skin.page_gradient) = p.fill()?,
                "arrowcolor" => skin.arrow.color = p.solid()?,
                "arrowheadcolor" if value.eq_ignore_ascii_case("none") => skin.heads = false,
                // The heads' own color, which the map hands on with them.
                "arrowheadcolor" => skin.arrow_head = Some(p.solid()?),
                "arrowthickness" => skin.arrow.width = p.number(0.1, 20.0)?,
                "arrowstyle" => {
                    skin.arrow.dash = match value.to_ascii_lowercase().as_str() {
                        "dashed" => Some((7.0, 7.0)),
                        "dotted" => Some((1.0, 3.0)),
                        _ => return Err(p.unsupported()),
                    };
                }
                "activitybackgroundcolor" => {
                    (skin.activity.fill, skin.activity.gradient) = p.fill()?
                }
                "activitybordercolor" => skin.activity.border = p.solid()?,
                "activityborderthickness" => skin.activity.thickness = p.number(0.0, 20.0)?,
                "activitydiamondbackgroundcolor" => {
                    (skin.diamond.fill, skin.diamond.gradient) = p.fill()?;
                }
                "activitydiamondbordercolor" => skin.diamond.border = p.solid()?,
                "activitydiamondborderthickness" => skin.diamond.thickness = p.number(0.0, 20.0)?,
                "conditionstyle" => {
                    skin.condition = match value.to_ascii_lowercase().as_str() {
                        "inside" => Condition::Inside,
                        // PlantUML's own name for it, besides the long one.
                        "insidediamond" | "foo1" => Condition::InsideDiamond,
                        "diamond" => Condition::Beside,
                        _ => return Err(p.unsupported()),
                    };
                }
                "conditionendstyle" => {
                    skin.merge_line = match value.to_ascii_lowercase().as_str() {
                        "diamond" => false,
                        "hline" => true,
                        _ => return Err(p.unsupported()),
                    };
                }
                "activitystartcolor" => skin.start = p.solid()?,
                "activityendcolor" => skin.end = p.solid()?,
                "activitybarcolor" => skin.bar = p.solid()?,
                "swimlanebordercolor" => skin.lane_border = p.solid()?,
                "swimlaneborderthickness" => skin.lane_thickness = p.number(0.0, 20.0)?,
                "notebackgroundcolor" => (skin.note.fill, skin.note.gradient) = p.fill()?,
                "notebordercolor" => skin.note.border = p.solid()?,
                "noteborderthickness" => skin.note.thickness = p.number(0.0, 20.0)?,
                // A skinparam for partitions reaches every frame, as in
                // PlantUML; `<style>`'s `partition` partitions alone, its
                // `composite` every frame, which no skinparam names.
                "partitionbackgroundcolor" => {
                    (skin.partition.fill, skin.partition.gradient) = p.fill()?;
                    if p.declared.is_none() {
                        skin.frame.fill = skin.partition.fill;
                        skin.frame.gradient = skin.partition.gradient;
                    }
                }
                "partitionbordercolor" => {
                    skin.partition.border = p.solid()?;
                    if p.declared.is_none() {
                        skin.frame.border = skin.partition.border;
                    }
                }
                "partitionborderthickness" => {
                    skin.partition.thickness = p.number(0.0, 20.0)?;
                    if p.declared.is_none() {
                        skin.frame.thickness = skin.partition.thickness;
                    }
                }
                "partitionroundcorner" => {
                    skin.partition_round = p.corner()?;
                    if p.declared.is_none() {
                        skin.frame_round = skin.partition_round;
                    }
                }
                _ if key.starts_with("composite") && p.declared.is_none() => {
                    return Err(p.unsupported());
                }
                "compositebackgroundcolor" => (skin.frame.fill, skin.frame.gradient) = p.fill()?,
                "compositebordercolor" => skin.frame.border = p.solid()?,
                "compositeborderthickness" => skin.frame.thickness = p.number(0.0, 20.0)?,
                "compositeroundcorner" => skin.frame_round = p.corner()?,
                _ => {
                    let Some((element, property)) = split_font(&key) else {
                        return Err(p.unsupported());
                    };
                    // A skinparam's font for partitions is every frame's.
                    let elements: &[&'static str] = match element {
                        "partition" if p.declared.is_none() => &["partition", "composite"],
                        _ => std::slice::from_ref(&element),
                    };
                    for &element in elements {
                        match property {
                            "fontsize" => {
                                let size = p.number(4.0, 100.0)?;
                                own_size.push(element);
                                font_of(&mut skin, element).size = size;
                            }
                            "fontcolor" => {
                                let c = p.solid()?;
                                own_color.push(element);
                                font_of(&mut skin, element).color = c;
                            }
                            "fontstyle" => {
                                let v = value.to_ascii_lowercase();
                                let words: Vec<&str> = v.split_whitespace().collect();
                                if words.is_empty()
                                    || words
                                        .iter()
                                        .any(|w| !matches!(*w, "plain" | "bold" | "italic"))
                                {
                                    return Err(p.unsupported());
                                }
                                let font = font_of(&mut skin, element);
                                font.bold = words.contains(&"bold");
                                font.italic = words.contains(&"italic");
                            }
                            _ => return Err(p.unsupported()),
                        }
                    }
                }
            }
        }
        for element in FONTS {
            let font = font_of(&mut skin, element);
            if let Some(size) = font_size
                && !own_size.contains(&element)
            {
                font.size = size;
            }
            if let Some(c) = font_color
                && !own_color.contains(&element)
            {
                font.color = c;
            }
        }
        Ok(skin)
    }
}

/// A shape with a text.
const LOOK: &[Prop] = &[
    Prop::BackGroundColor,
    Prop::LineColor,
    Prop::LineThickness,
    Prop::FontColor,
    Prop::FontSize,
    Prop::FontStyle,
];

/// The elements `<style>` reaches in an activity diagram, by the names
/// PlantUML looks them up with. The diamonds are activities too, so what
/// is set for `activity` reaches them, as in PlantUML. `stop` and `end`
/// share one color.
pub const STYLE: &[Element] = &[
    Element::new(
        &["element", "activityDiagram", "activity"],
        "Activity",
        &[
            Prop::BackGroundColor,
            Prop::LineColor,
            Prop::LineThickness,
            Prop::FontColor,
            Prop::FontSize,
            Prop::FontStyle,
            Prop::RoundCorner,
        ],
    ),
    Element::new(
        &["element", "activityDiagram", "activity", "diamond"],
        "ActivityDiamond",
        LOOK,
    ),
    Element::keys(
        &["element", "activityDiagram", "arrow"],
        &[
            (Prop::LineColor, "ArrowColor"),
            (Prop::HeadColor, "ArrowHeadColor"),
            (Prop::LineThickness, "ArrowThickness"),
            (Prop::LineStyle, "ArrowStyle"),
            (Prop::FontColor, "ArrowFontColor"),
            (Prop::FontSize, "ArrowFontSize"),
            (Prop::FontStyle, "ArrowFontStyle"),
        ],
    ),
    Element::keys(
        &["element", "activityDiagram", "circle", "start"],
        &[(Prop::BackGroundColor, "ActivityStartColor")],
    ),
    Element::keys(
        &["element", "activityDiagram", "circle", "stop"],
        &[(Prop::LineColor, "ActivityEndColor")],
    ),
    Element::keys(
        &["element", "activityDiagram", "circle", "end"],
        &[(Prop::LineColor, "ActivityEndColor")],
    ),
    Element::keys(
        &["element", "activityDiagram", "activityBar"],
        &[(Prop::BackGroundColor, "ActivityBarColor")],
    ),
    Element::keys(
        &["element", "activityDiagram", "swimlane"],
        &[
            (Prop::LineColor, "SwimlaneBorderColor"),
            (Prop::LineThickness, "SwimlaneBorderThickness"),
            (Prop::FontColor, "SwimlaneTitleFontColor"),
            (Prop::FontSize, "SwimlaneTitleFontSize"),
            (Prop::FontStyle, "SwimlaneTitleFontStyle"),
        ],
    ),
    Element::new(&["element", "activityDiagram", "note"], "Note", LOOK),
    // Every frame (`composite`), and partitions alone (`partition`), as
    // PlantUML's styles name them.
    Element::new(
        &["element", "activityDiagram", "composite"],
        "Composite",
        &[
            Prop::BackGroundColor,
            Prop::LineColor,
            Prop::LineThickness,
            Prop::FontColor,
            Prop::FontSize,
            Prop::FontStyle,
            Prop::RoundCorner,
        ],
    ),
    Element::new(
        &["element", "activityDiagram", "composite", "partition"],
        "Partition",
        &[
            Prop::BackGroundColor,
            Prop::LineColor,
            Prop::LineThickness,
            Prop::FontColor,
            Prop::FontSize,
            Prop::FontStyle,
            Prop::RoundCorner,
        ],
    ),
    Element::new(&["document", "activityDiagram", "legend"], "Legend", LEGEND),
];

/// `activityfontsize` as `("activity", "fontsize")`; the longest element
/// name wins, so `activitydiamondfontsize` is the diamond's.
fn split_font(key: &str) -> Option<(&'static str, &str)> {
    let mut found: Option<(&'static str, &str)> = None;
    for element in FONTS {
        if element == "default" {
            continue;
        }
        if let Some(rest) = key.strip_prefix(element)
            && found.is_none_or(|(e, _)| element.len() > e.len())
        {
            found = Some((element, rest));
        }
    }
    found
}

fn font_of<'a>(skin: &'a mut Skin, element: &str) -> &'a mut Font {
    match element {
        "activitydiamond" => &mut skin.diamond.font,
        "arrow" => &mut skin.arrow_font,
        "swimlanetitle" => &mut skin.lane_font,
        "note" => &mut skin.note.font,
        "partition" => &mut skin.partition.font,
        "composite" => &mut skin.frame.font,
        "title" => &mut skin.title_font,
        "header" => &mut skin.header_font,
        "footer" => &mut skin.footer_font,
        "caption" => &mut skin.caption_font,
        _ => &mut skin.activity.font,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skin(lines: &[(&str, &str)]) -> Result<Skin, Declined> {
        let params: Vec<Skinparam> = lines
            .iter()
            .enumerate()
            .map(|(line, (key, value))| Skinparam {
                key: (*key).into(),
                value: (*value).into(),
                line,
                declared: None,
            })
            .collect();
        Skin::from_params(&params)
    }

    #[test]
    fn defaults_follow_plantuml_styles() {
        let s = skin(&[]).unwrap();
        assert_eq!(
            (
                s.activity.font.size,
                s.diamond.font.size,
                s.round,
                s.padding
            ),
            (12.0, 11.0, 12.5, 10.0)
        );
        assert_eq!(s.activity.fill, Some(Color::hex(0xF1F1F1)));
        assert_eq!((s.lane_font.size, s.lane_thickness), (18.0, 1.5));
    }

    #[test]
    fn skin_packs_and_element_fonts() {
        let s = skin(&[
            ("defaultFontSize", "16"),
            ("ActivityDiamondFontSize", "9"),
            ("roundCorner", "12"),
            ("ArrowThickness", "1.5"),
            ("ActivityBackgroundColor", "#1e1e1e"),
            ("ActivityDiamondBorderColor", "#e68e0d"),
            ("ParticipantBackgroundColor", "#ff0000"),
            ("SequenceLifeLineBorderColor", "#555555"),
            ("PartitionBorderColor", "#555555"),
            ("SwimlaneBorderColor", "#555555"),
            ("style", "strictuml"),
            ("ActivityFontStyle", "bold"),
        ])
        .unwrap();
        assert_eq!((s.activity.font.size, s.diamond.font.size), (16.0, 9.0));
        assert_eq!((s.round, s.arrow.width), (6.0, 1.5));
        assert_eq!(s.activity.fill, Some(Color::hex(0x1E1E1E)));
        assert_eq!(s.diamond.border, Color::hex(0xE68E0D));
        assert_eq!(s.lane_border, Color::hex(0x555555));
        assert!(s.strict && s.activity.font.bold);
    }

    #[test]
    fn declines_what_reaches_the_diagram_but_is_not_drawn() {
        for (key, value) in [
            ("ActivityFontName", "Courier"),
            ("SwimlaneWidth", "same"),
            ("ActivityBackgroundColor", "#red/nocolor"),
            ("wrapWidth", "100"),
            ("ConditionEndStyle", "dot"),
        ] {
            let err = skin(&[("roundCorner", "3"), (key, value)]).unwrap_err();
            assert_eq!(err.line, Some(1), "{key}");
        }
    }

    #[test]
    fn condition_styles() {
        let s = skin(&[
            ("conditionStyle", "inside"),
            ("ConditionEndStyle", "diamond"),
        ])
        .unwrap();
        assert!(s.condition == Condition::Inside && !s.merge_line);
        for name in ["InsideDiamond", "foo1"] {
            let condition = skin(&[("conditionStyle", name)]).unwrap().condition;
            assert_eq!(condition, Condition::InsideDiamond, "{name}");
        }
        let condition = skin(&[("conditionStyle", "diamond")]).unwrap().condition;
        assert_eq!(condition, Condition::Beside);
        assert!(skin(&[("ConditionEndStyle", "hline")]).unwrap().merge_line);
    }
}
