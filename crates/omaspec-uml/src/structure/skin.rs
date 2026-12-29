//! How a structure diagram looks. A skinparam that would change the
//! picture but is not drawn declines the diagram; skinparams of other
//! diagram types are ignored. `class…`, `component…`, `usecase…` and the
//! other boxes of this diagram are its own, so they are not ignored the
//! way a state diagram ignores them.

use super::{Robust, Shape, Skinparam};
use crate::Declined;
use crate::color::{Color, Paint};
use crate::common::normalize_key;
use crate::style::{Element, Prop};
use crate::svg::Stroke;
use crate::text::Font;

/// The mark of a component box (`skinparam componentStyle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ComponentStyle {
    /// UML 2: a small component icon at the top right.
    #[default]
    Uml2,
    /// UML 1: two small boxes across the left edge.
    Uml1,
    /// A plain box.
    Rectangle,
}

/// The look of a shape: its fill, its border, its name, its members and
/// the stereotype above the name.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub fill: Paint,
    /// The gradient the fill runs as (`Wheat|CornflowerBlue`), where it is
    /// one; [`Self::fill`] is then its first color.
    pub gradient: Option<crate::color::Gradient>,
    pub border: Color,
    pub thickness: f32,
    pub round: Option<f32>,
    pub font: Font,
    pub member: Font,
    pub stereo: Font,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Skin {
    pub font_name: String,
    /// The faces its elements' fonts name (`componentFontName Courier`).
    pub faces: crate::text::Faces,
    pub monochrome: bool,
    /// `skinparam handwritten true`: shapes drawn by hand (docs/adr/0023).
    pub sketch: bool,
    /// `skinparam shadowing true`: the boxes cast a shadow.
    pub shadow: bool,
    /// `skinparam defaultTextAlignment left`: what a box says starts at
    /// its left edge, a card's title over its list.
    pub left: bool,
    /// `skinparam style strictuml`: an open arrow head on `>`, and no
    /// circle before a class's name.
    pub strict: bool,
    /// A diagram Mermaid wrote ([`super::Diagram::mermaid`]): an
    /// interface's name upright, as Mermaid writes it.
    pub upright: bool,
    pub background: Paint,
    /// The gradient the page runs as (`AntiqueWhite/Gold`), where it is
    /// one; [`Self::background`] is then its first color.
    pub page_gradient: Option<crate::color::Gradient>,
    /// Corner radius of a box. PlantUML's `RoundCorner` is twice it.
    pub round: f32,
    /// `minClassWidth`. Zero means the text decides.
    pub min_class: f32,
    /// `skinparam classAttributeIconSize`: how large the marks of
    /// visibility are drawn; at 0 the signs are written instead.
    pub icon_size: f32,
    /// `groupInheritance`: from how many lines up into one box under a
    /// triangle (or alike) those lines join into one stem; 0 never.
    pub group_inheritance: usize,
    /// `skinparam componentStyle`: the mark a component box carries.
    pub component_style: ComponentStyle,
    /// `skinparam packageStyle`: the shape a package is drawn as, when
    /// another than its tab (`rectangle`, `folder`, `frame`, `node`,
    /// `cloud`, `database`).
    pub package_style: Option<Shape>,
    /// `skinparam actorStyle`: `stickman`, `awesome` or `hollow`.
    pub actor_style: crate::actors::ActorStyle,
    pub class_box: Look,
    pub interface_box: Look,
    /// An interface's circle beside components: the interface's look,
    /// its stereotype as large as a description diagram's.
    pub lollipop: Look,
    pub component: Look,
    pub usecase: Look,
    pub actor: Look,
    pub node: Look,
    pub stack: Look,
    pub hexagon: Look,
    pub card: Look,
    pub file: Look,
    pub database: Look,
    pub queue: Look,
    pub storage: Look,
    pub object: Look,
    pub package: Look,
    pub artifact: Look,
    pub cloud: Look,
    pub folder: Look,
    pub frame: Look,
    pub rectangle: Look,
    /// An action's, a process's and a label's: a style reaches them, no
    /// skinparam, as PlantUML reads them.
    pub action: Look,
    pub process: Look,
    pub label: Look,
    pub collections: Look,
    /// The figures of a description diagram's `boundary`, `control` and
    /// `entity`.
    pub boundary: Look,
    pub control: Look,
    pub entity: Look,
    /// Data among the boxes (`json name { … }`): what every box takes
    /// (the default font, a style's `element` and `root`), and no kind's
    /// own, as PlantUML draws it.
    pub data: Look,
    /// An association's diamond (`<> D`), which only its own style
    /// reaches (`diamond { … }`), as PlantUML draws it.
    pub diamond: Look,
    pub note: Look,
    /// What the skinparams and styles set of a kind's look, which a box
    /// of it that holds others keeps ([`Skin::look`]).
    pub set: Set,
    /// The circles before the names of classes.
    pub spots: super::spot::Spots,
    /// What the styles set for the boxes of a stereotype.
    pub rules: Vec<Rule>,
    pub arrow: Stroke,
    /// `skinparam ArrowHeadColor`, a style's `HeadColor`: the heads of
    /// the arrows in the diagram's arrow color; one with a color of its
    /// own keeps it in its head, as in PlantUML.
    pub arrow_head: Option<Color>,
    /// How far a line's corners curve; none with `linetype ortho` or `polyline`.
    pub curve: f32,
    /// `skinparam linetype polyline`: straight diagonal segments (REQ-213).
    pub polyline: bool,
    /// `skinparam layout elk.radial`: radial ring layout (REQ-210).
    pub radial: bool,
    pub arrow_font: Font,
    pub title_font: Font,
    pub header_font: Font,
    pub footer_font: Font,
    pub caption_font: Font,
    /// `skinparam nodesep` and `skinparam ranksep`: how far apart boxes and
    /// ranks stand.
    pub spacing: crate::graph::Spacing,
    /// `skinparam wrapWidth`: wraps multi-word labels and notes at this pixel
    /// width (REQ-247).
    pub wrap_width: Option<f32>,
}

/// The kinds whose fill, border, its width or the style of their name's
/// font a skinparam or a style set.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Set {
    pub fill: Vec<&'static str>,
    pub border: Vec<&'static str>,
    pub thickness: Vec<&'static str>,
    pub style: Vec<&'static str>,
}

/// What a stereotype's style changes on a box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    Fill(Paint, Option<crate::color::Gradient>),
    Border(Color),
    Thickness(f32),
    Round(f32),
    FontColor(Color),
    FontSize(f32),
    FontStyle { bold: bool, italic: bool },
}

/// One setting for the boxes of a stereotype: those of one kind
/// (`class`, `node`), as the skinparams name the kinds.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// The stereotype, in lower case.
    pub class: String,
    pub kind: &'static str,
    pub change: Change,
}

/// The kind a shape's look is kept under.
fn kind_of(shape: Shape) -> &'static str {
    match shape {
        Shape::Class
        | Shape::Abstract
        | Shape::Enum
        | Shape::Entity
        | Shape::Annotation
        | Shape::Interface
        | Shape::Point => "class",
        Shape::Diamond => "diamond",
        Shape::Lollipop => "interface",
        Shape::Component => "component",
        Shape::Port | Shape::PortIn | Shape::PortOut => "port",
        Shape::UseCase => "usecase",
        Shape::Actor | Shape::Agent => "actor",
        Shape::Person => "person",
        Shape::Queue => "queue",
        Shape::Node => "node",
        Shape::Stack => "stack",
        Shape::Hexagon => "hexagon",
        Shape::Action => "action",
        Shape::Process => "process",
        Shape::Collections => "collections",
        Shape::Label => "label",
        Shape::Robust(Robust::Boundary) => "boundary",
        Shape::Robust(Robust::Control) => "control",
        Shape::Robust(Robust::Entity) => "entity",
        Shape::Card => "card",
        Shape::File => "file",
        Shape::Database => "database",
        Shape::Storage => "storage",
        Shape::Object => "object",
        Shape::Package => "package",
        Shape::Artifact => "artifact",
        Shape::Cloud => "cloud",
        Shape::Folder => "folder",
        Shape::Frame => "frame",
        Shape::Rectangle => "rectangle",
        Shape::Note => "note",
    }
}

/// The kind a skinparam's element belongs to: each its own, as PlantUML
/// colors them; an enum's, an abstract class's and an annotation's are a
/// class's.
fn kind_named(element: &str) -> Option<&'static str> {
    Some(match element {
        "class" | "enum" | "abstract" | "annotation" => "class",
        "interface" => "interface",
        "component" => "component",
        "usecase" => "usecase",
        "actor" | "agent" => "actor",
        "person" => "person",
        "queue" => "queue",
        "node" => "node",
        "stack" => "stack",
        "hexagon" => "hexagon",
        "card" => "card",
        "file" => "file",
        "database" => "database",
        "storage" => "storage",
        "object" => "object",
        "package" | "namespace" => "package",
        "artifact" => "artifact",
        "cloud" => "cloud",
        "folder" => "folder",
        "frame" => "frame",
        "rectangle" => "rectangle",
        "action" => "action",
        "process" => "process",
        "collections" => "collections",
        "label" => "label",
        "boundary" => "boundary",
        "control" => "control",
        "entity" => "entity",
        "diamond" => "diamond",
        "note" => "note",
        _ => return None,
    })
}

impl Skin {
    /// The look of a box of `shape` with `stereotypes`: its kind's, and
    /// over it what the styles set for its stereotypes, in their order.
    /// One that holds others is open, under a border of 1 (a package's
    /// and a folder's black and of 1.5), its name bold, as PlantUML draws it: but what a
    /// skinparam or a style gave its kind it keeps.
    pub fn look<'a>(
        &self,
        shape: Shape,
        holds: bool,
        stereotypes: impl Iterator<Item = &'a str> + Clone,
    ) -> Look {
        let mut look = *self.of(shape);
        let kind = kind_of(shape);
        // A port's square is drawn stronger than its component, but where
        // a skinparam or a style gave the component its border's width.
        if matches!(shape, Shape::Port | Shape::PortIn | Shape::PortOut)
            && !self.set.thickness.contains(&"component")
        {
            look.thickness = 1.5;
        }
        if holds {
            let set = |kinds: &[&str]| kinds.contains(&kind);
            // A package drawn as a package or a folder, and a folder; as
            // another shape, the border is that shape's.
            let package = (shape == Shape::Package
                && matches!(self.package_style, None | Some(Shape::Folder)))
                || shape == Shape::Folder;
            if !set(&self.set.fill) {
                look.fill = None;
                look.gradient = None;
            }
            if !set(&self.set.thickness) {
                look.thickness = if package { 1.5 } else { 1.0 };
            }
            if package && !set(&self.set.border) {
                look.border = Color::BLACK;
            }
            if !set(&self.set.style) {
                look.font.bold = true;
            }
        }
        // The box's first stereotype last, so it wins, as PlantUML colors
        // a box of several; a stereotype's own words take its fonts but a
        // class's.
        let words = !matches!(kind, "class" | "object");
        let names: Vec<&str> = stereotypes.collect();
        for name in names.iter().rev() {
            for rule in &self.rules {
                let matches_kind = (rule.kind == "*" && kind != "diamond") || rule.kind == kind;
                if !matches_kind || !name.trim().eq_ignore_ascii_case(&rule.class) {
                    continue;
                }
                match rule.change {
                    Change::Fill(fill, gradient) => {
                        look.fill = fill;
                        look.gradient = gradient;
                    }
                    Change::Border(color) => look.border = color,
                    Change::Thickness(width) => look.thickness = width,
                    Change::Round(round) => look.round = Some(round),
                    Change::FontColor(color) => {
                        look.font.color = color;
                        if words {
                            look.stereo.color = color;
                        }
                    }
                    Change::FontSize(size) => {
                        look.font.size = size;
                        if words {
                            look.stereo.size = size;
                        }
                    }
                    Change::FontStyle { bold, italic } => {
                        look.font.bold = bold;
                        look.font.italic = italic;
                    }
                }
            }
        }
        look
    }

    /// The look of `shape`. Enums, annotations and abstract classes use
    /// the class look; the name of an abstract class is drawn italic
    /// on top of it.
    pub fn of(&self, shape: Shape) -> &Look {
        match shape {
            Shape::Class
            | Shape::Abstract
            | Shape::Enum
            | Shape::Entity
            | Shape::Annotation
            | Shape::Interface
            | Shape::Point => &self.class_box,
            Shape::Diamond => &self.diamond,
            // A class diagram's interface is a class's box; the circle of
            // one beside components is the interface's own.
            Shape::Lollipop => &self.lollipop,
            Shape::Component | Shape::Port | Shape::PortIn | Shape::PortOut => &self.component,
            Shape::UseCase => &self.usecase,
            Shape::Actor | Shape::Agent => &self.actor,
            Shape::Person => &self.rectangle,
            Shape::Queue => &self.queue,
            Shape::Node => &self.node,
            Shape::Stack => &self.stack,
            Shape::Hexagon => &self.hexagon,
            Shape::Action => &self.action,
            Shape::Process => &self.process,
            Shape::Collections => &self.collections,
            Shape::Label => &self.label,
            Shape::Robust(Robust::Boundary) => &self.boundary,
            Shape::Robust(Robust::Control) => &self.control,
            Shape::Robust(Robust::Entity) => &self.entity,
            Shape::Card => &self.card,
            Shape::File => &self.file,
            Shape::Database => &self.database,
            Shape::Storage => &self.storage,
            Shape::Object => &self.object,
            Shape::Package => &self.package,
            Shape::Artifact => &self.artifact,
            Shape::Cloud => &self.cloud,
            Shape::Folder => &self.folder,
            Shape::Frame => &self.frame,
            Shape::Rectangle => &self.rectangle,
            Shape::Note => &self.note,
        }
    }
}

impl Default for Skin {
    fn default() -> Self {
        let black = Color::BLACK;
        let dark = Color::hex(0x181818);
        let gray = Color::hex(0x888888);
        // A class's stereotype is smaller than its name; a box's of a
        // description diagram as large.
        let class = Look {
            fill: Some(Color::hex(0xF1F1F1)),
            gradient: None,
            border: dark,
            thickness: 0.5,
            round: None,
            font: Font::new(14.0, black),
            member: Font::new(14.0, black),
            stereo: Font::new(12.0, black).italic(),
        };
        let described = Look {
            stereo: Font::new(14.0, black).italic(),
            ..class
        };
        Skin {
            font_name: crate::FACE.into(),
            faces: Default::default(),
            monochrome: false,
            sketch: false,
            shadow: false,
            left: false,
            strict: false,
            upright: false,
            background: None,
            page_gradient: None,
            round: 2.5,
            min_class: 0.0,
            wrap_width: None,
            icon_size: 10.0,
            group_inheritance: 0,
            component_style: ComponentStyle::Uml2,
            package_style: None,
            actor_style: Default::default(),
            class_box: class,
            interface_box: class,
            lollipop: described,
            component: described,
            usecase: described,
            actor: described,
            node: described,
            stack: described,
            hexagon: described,
            card: described,
            file: described,
            database: described,
            queue: described,
            storage: described,
            object: class,
            // Its name bold, in a tab of its own.
            package: Look {
                font: described.font.bold(),
                ..described
            },
            artifact: described,
            cloud: described,
            folder: described,
            frame: described,
            rectangle: described,
            action: described,
            process: described,
            label: described,
            collections: described,
            boundary: described,
            control: described,
            entity: described,
            data: class,
            diamond: class,
            note: Look {
                fill: Some(Color::hex(0xFEFFDD)),
                gradient: None,
                border: dark,
                thickness: 0.5,
                round: None,
                font: Font::new(13.0, black),
                member: Font::new(13.0, black),
                stereo: Font::new(12.0, black).italic(),
            },
            set: Set::default(),
            spots: super::spot::Spots::default(),
            rules: Vec::new(),
            arrow: Stroke::new(dark, 1.0),
            arrow_head: None,
            curve: crate::curve::RADIUS,
            polyline: false,
            radial: false,
            arrow_font: Font::new(13.0, black),
            title_font: Font::new(14.0, black).bold(),
            header_font: Font::new(10.0, gray),
            footer_font: Font::new(10.0, gray),
            caption_font: Font::new(14.0, black),
            spacing: crate::graph::Spacing::default(),
        }
    }
}

/// Skinparams of other diagram types, by the start of their key.
const OTHER_TYPES: [&str; 16] = [
    "activity",
    "box",
    "genericdisplay",
    "lifeline",
    "maxmessagesize",
    "mindmap",
    "participant",
    "partition",
    "responsemessagebelowarrow",
    "sequence",
    "state",
    "swimlane",
    "timing",
    "wbs",
    "yaml",
    "legend",
];

/// What a `<style>` sets on a box of a structure diagram.
const BOX: &[Prop] = &[
    Prop::BackGroundColor,
    Prop::LineColor,
    Prop::LineThickness,
    Prop::RoundCorner,
    Prop::FontColor,
    Prop::FontSize,
    Prop::FontStyle,
];

/// A box by its style name, under each of the diagrams PlantUML calls a
/// structure diagram, with the start of its skinparams.
macro_rules! boxed {
    ($name:literal, $prefix:literal) => {
        Element::new(
            &[
                "element",
                "classDiagram",
                "componentDiagram",
                "objectDiagram",
                $name,
            ],
            $prefix,
            BOX,
        )
        .varied()
    };
}

/// A kind of class's circle, as styles reach it: under `element` and
/// `spot`, not under `classDiagram`, as PlantUML looks it up.
macro_rules! spotted {
    ($name:literal, $fill:literal, $line:literal, $font:literal) => {
        Element::keys(
            &["element", "spot", $name],
            &[
                (Prop::BackGroundColor, $fill),
                (Prop::LineColor, $line),
                (Prop::FontColor, $font),
            ],
        )
    };
}

/// What a `<style>` reaches in a structure diagram: each kind of box
/// with its fill, its border and its font, and the lines; a box by its
/// stereotype too (`.important`, `<<important>>` on the box).
pub const STYLE: &[Element] = &[
    boxed!("class", "Class"),
    boxed!("interface", "Interface"),
    boxed!("component", "Component"),
    boxed!("usecase", "Usecase"),
    boxed!("actor", "Actor"),
    boxed!("node", "Node"),
    boxed!("database", "Database"),
    boxed!("queue", "Queue"),
    boxed!("object", "Object"),
    boxed!("package", "Package"),
    boxed!("artifact", "Artifact"),
    boxed!("cloud", "Cloud"),
    boxed!("folder", "Folder"),
    boxed!("frame", "Frame"),
    boxed!("rectangle", "Rectangle"),
    boxed!("diamond", "Diamond"),
    boxed!("note", "Note"),
    boxed!("storage", "Storage"),
    boxed!("card", "Card"),
    boxed!("file", "File"),
    boxed!("stack", "Stack"),
    boxed!("hexagon", "Hexagon"),
    boxed!("agent", "Agent"),
    boxed!("action", "Action"),
    boxed!("process", "Process"),
    boxed!("collections", "Collections"),
    boxed!("label", "Label"),
    boxed!("boundary", "Boundary"),
    boxed!("control", "Control"),
    boxed!("entity", "Entity"),
    spotted!(
        "spotClass",
        "SpotClassBackgroundColor",
        "SpotClassBorderColor",
        "SpotClassFontColor"
    ),
    spotted!(
        "spotAbstractClass",
        "SpotAbstractClassBackgroundColor",
        "SpotAbstractClassBorderColor",
        "SpotAbstractClassFontColor"
    ),
    spotted!(
        "spotInterface",
        "SpotInterfaceBackgroundColor",
        "SpotInterfaceBorderColor",
        "SpotInterfaceFontColor"
    ),
    spotted!(
        "spotEnum",
        "SpotEnumBackgroundColor",
        "SpotEnumBorderColor",
        "SpotEnumFontColor"
    ),
    spotted!(
        "spotAnnotation",
        "SpotAnnotationBackgroundColor",
        "SpotAnnotationBorderColor",
        "SpotAnnotationFontColor"
    ),
    spotted!(
        "spotEntity",
        "SpotEntityBackgroundColor",
        "SpotEntityBorderColor",
        "SpotEntityFontColor"
    ),
    spotted!(
        "spotProtocol",
        "SpotProtocolBackgroundColor",
        "SpotProtocolBorderColor",
        "SpotProtocolFontColor"
    ),
    spotted!(
        "spotStruct",
        "SpotStructBackgroundColor",
        "SpotStructBorderColor",
        "SpotStructFontColor"
    ),
    spotted!(
        "spotException",
        "SpotExceptionBackgroundColor",
        "SpotExceptionBorderColor",
        "SpotExceptionFontColor"
    ),
    spotted!(
        "spotMetaClass",
        "SpotMetaClassBackgroundColor",
        "SpotMetaClassBorderColor",
        "SpotMetaClassFontColor"
    ),
    spotted!(
        "spotRecord",
        "SpotRecordBackgroundColor",
        "SpotRecordBorderColor",
        "SpotRecordFontColor"
    ),
    spotted!(
        "spotDataClass",
        "SpotDataClassBackgroundColor",
        "SpotDataClassBorderColor",
        "SpotDataClassFontColor"
    ),
    spotted!(
        "spotStereotype",
        "SpotStereotypeBackgroundColor",
        "SpotStereotypeBorderColor",
        "SpotStereotypeFontColor"
    ),
    Element::keys(&["element", "spot"], &[(Prop::FontColor, "SpotFontColor")]),
    Element::keys(
        &[
            "element",
            "classDiagram",
            "componentDiagram",
            "objectDiagram",
            "arrow",
        ],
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
];

/// Skinparams that change nothing Omaspec draws, nor PlantUML's SVG: a
/// PNG's pages
/// (`page 2x2`) are PlantUML's alone.
const NO_EFFECT: [&str; 5] = [
    "dpi",
    "svglinktarget",
    "pagemargin",
    "pageexternalcolor",
    "pagebordercolor",
];

/// Boxes and texts that have a font. A longer name is tried first, so
/// `namespace` is not read as something shorter.
const ELEMENTS: [&str; 38] = [
    "collections",
    "boundary",
    "control",
    "entity",
    "rectangle",
    "component",
    "interface",
    "namespace",
    "artifact",
    "database",
    "hexagon",
    "usecase",
    "diamond",
    "caption",
    "process",
    "action",
    "package",
    "storage",
    "default",
    "folder",
    "header",
    "object",
    "footer",
    "actor",
    "queue",
    "arrow",
    "class",
    "cloud",
    "frame",
    "stack",
    "title",
    "label",
    "agent",
    "card",
    "file",
    "json",
    "node",
    "note",
];

impl Skin {
    pub fn from_params(params: &[Skinparam]) -> Result<Skin, Declined> {
        let mut skin = Skin::default();
        let mut font_size = None;
        let mut font_color = None;
        let mut owned = Owned::default();
        // What a style set on data among the boxes.
        let mut data_owned = Owned::default();
        for p in params {
            let raw_key = normalize_key(&p.key);
            let key = match raw_key.strip_prefix("usecaseactor") {
                Some(rest) if !rest.is_empty() => format!("actor{rest}"),
                _ => raw_key,
            };
            let value = p.value.trim();

            if OTHER_TYPES.iter().any(|t| key.starts_with(t)) || NO_EFFECT.contains(&key.as_str()) {
                // One for a stereotype of such a box is not drawn yet (an
                // entity of a component diagram).
                if p.key.contains("<<") {
                    return Err(p.unsupported());
                }
                continue;
            }
            // A skinparam for a stereotype (`BackgroundColor<<Foo>>`), as
            // a style for it reaches its boxes; one for their circles
            // (`stereotypeCBackgroundColor<<Foo>>`) changes nothing, as in
            // PlantUML.
            let stereotyped = p.key.split_once("<<").map(|(name, rest)| {
                let class = rest.split(">>").next().unwrap_or_default().trim();
                (format!("class={}", class.to_ascii_lowercase()), name)
            });
            if let Some((_, name)) = &stereotyped
                && let Some(read) = super::spot::of_one(&normalize_key(name), p)
            {
                read?;
                continue;
            }
            // A style for a stereotype says so before the name:
            // `class=hot|ClassBackgroundColor`.
            let split = stereotyped
                .as_ref()
                .map(|(only, name)| (only.as_str(), *name))
                .or_else(|| p.key.split_once('|'));
            if let Some((only, name)) = split {
                let raw = normalize_key(name);
                let key = match raw.strip_prefix("usecaseactor") {
                    Some(rest) if !rest.is_empty() => format!("actor{rest}"),
                    _ => raw,
                };
                let class = only.strip_prefix("class=").filter(|c| !c.contains('&'));
                let found = split_key(&key)
                    .and_then(|(element, property)| Some((kind_named(element)?, property)))
                    .or_else(|| {
                        matches!(
                            key.as_str(),
                            "backgroundcolor"
                                | "bordercolor"
                                | "borderthickness"
                                | "roundcorner"
                                | "fontcolor"
                                | "fontsize"
                                | "fontstyle"
                        )
                        .then_some(("*", key.as_str()))
                    });
                let (Some(class), Some((kind, property))) = (class, found) else {
                    return Err(p.unsupported());
                };
                // An association's diamond keeps its look by a stereotype,
                // as PlantUML draws it.
                if kind == "diamond" {
                    continue;
                }
                let change = match property {
                    "backgroundcolor" => {
                        let (fill, gradient) = p.fill()?;
                        Change::Fill(fill, gradient)
                    }
                    "bordercolor" => Change::Border(p.solid()?),
                    "borderthickness" => Change::Thickness(p.number(0.0, 20.0)?),
                    "roundcorner" => Change::Round(p.corner()?),
                    "fontcolor" => Change::FontColor(p.solid()?),
                    "fontsize" => Change::FontSize(p.number(4.0, 100.0)?),
                    "fontstyle" => {
                        let mut font = Font::new(1.0, Color::BLACK);
                        set_style(&mut font, value).map_err(|()| p.unsupported())?;
                        Change::FontStyle {
                            bold: font.bold,
                            italic: font.italic,
                        }
                    }
                    _ => return Err(p.unsupported()),
                };
                skin.rules.push(Rule {
                    class: class.to_owned(),
                    kind,
                    change,
                });
                continue;
            }
            // A style from further up (`root`, `document`) reaches the
            // main frame too, whose words this skin has no font for.
            if p.declared.is_some() && key.starts_with("mainframe") {
                continue;
            }
            if let Some(read) = super::spot::read(&mut skin.spots, &key, p) {
                read?;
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
                "defaulttextalignment" => {
                    skin.left = match value.to_ascii_lowercase().as_str() {
                        "left" => true,
                        "center" => false,
                        _ => return Err(p.unsupported()),
                    };
                }
                "roundcorner" => skin.round = p.corner()?,
                "minclasswidth" => skin.min_class = p.number(0.0, 2000.0)?,
                "wrapwidth" => {
                    let w = p.number(0.0, 10_000.0)?;
                    skin.wrap_width = (w > 0.0).then_some(w);
                }
                "groupinheritance" => {
                    let count = p.number(0.0, 1000.0)?;
                    if count.fract() != 0.0 {
                        return Err(p.unsupported());
                    }
                    skin.group_inheritance = count as usize;
                }
                "componentstyle" => {
                    skin.component_style = match value.to_ascii_lowercase().as_str() {
                        "uml2" => ComponentStyle::Uml2,
                        "uml1" => ComponentStyle::Uml1,
                        "rectangle" => ComponentStyle::Rectangle,
                        _ => return Err(p.unsupported()),
                    };
                }
                "packagestyle" => {
                    skin.package_style = match value.to_ascii_lowercase().as_str() {
                        "package" => None,
                        "rectangle" | "rect" => Some(Shape::Rectangle),
                        "folder" => Some(Shape::Folder),
                        "frame" => Some(Shape::Frame),
                        "node" => Some(Shape::Node),
                        "cloud" => Some(Shape::Cloud),
                        "database" => Some(Shape::Database),
                        _ => return Err(p.unsupported()),
                    };
                }
                "actorstyle" => {
                    skin.actor_style =
                        crate::actors::ActorStyle::parse(value).ok_or_else(|| p.unsupported())?;
                }
                // At 0 the members' signs are written, as PlantUML
                // writes them.
                "classattributeiconsize" => skin.icon_size = p.number(0.0, 100.0)?,
                // How PlantUML lays out and keeps circle labels clear: the
                // layout here does both its own way.
                "svek" | "fixcirclelabeloverlapping" => {
                    p.flag()?;
                }
                "backgroundcolor" => (skin.background, skin.page_gradient) = p.fill()?,
                "arrowcolor" => skin.arrow.color = p.solid()?,
                "arrowheadcolor" => skin.arrow_head = Some(p.solid()?),
                "linetype" => {
                    let lt = crate::curve::linetype_kind(p)?;
                    skin.curve = lt.radius();
                    skin.polyline = lt == crate::curve::LineType::Polyline;
                }
                "layout" => {
                    skin.radial = match value.to_ascii_lowercase().as_str() {
                        "elk.radial" | "radial" => true,
                        "elk" | "elk.layered" | "layered" | "dagre" | "smetana" | "graphviz"
                        | "dot" => false,
                        _ => return Err(p.unsupported()),
                    };
                }
                "nodesep" => skin.spacing.cross = p.number(0.0, 400.0)?,
                "ranksep" => skin.spacing.along = p.number(0.0, 400.0)?,
                "arrowthickness" => skin.arrow.width = p.number(0.1, 20.0)?,
                "arrowstyle" => {
                    skin.arrow.dash = match value.to_ascii_lowercase().as_str() {
                        "dashed" => Some((7.0, 7.0)),
                        "dotted" => Some((1.0, 3.0)),
                        _ => return Err(p.unsupported()),
                    };
                }
                _ => {
                    let Some((element, property)) = split_key(&key) else {
                        return Err(p.unsupported());
                    };
                    // An association's diamond, an action, a process and a
                    // label take their style alone, not a skinparam, as
                    // PlantUML draws them.
                    if matches!(element, "diamond" | "action" | "process" | "label")
                        && p.declared.is_none()
                    {
                        continue;
                    }
                    // An object diagram's style reaches objects and data
                    // alone: what it gives a rectangle is data's.
                    let objects_only = p.declared.as_ref().is_some_and(|d| {
                        d.diagram.as_deref() == Some("objectdiagram")
                            || d.selector.eq_ignore_ascii_case("objectdiagram")
                    });
                    if !(objects_only && element == "rectangle") {
                        apply(&mut skin, &mut owned, element, property, value, p)?;
                    }
                    // What a style gives every box (`element { … }`), data
                    // among the boxes takes too, its cells' words with
                    // its name; a rectangle's own it does not, nor what
                    // another kind of diagram's style gives its boxes: an
                    // object diagram's it takes, as PlantUML draws it.
                    let general = p.declared.as_ref().is_some_and(|d| {
                        !d.selector.eq_ignore_ascii_case("rectangle")
                            && d.diagram.as_deref().is_none_or(|d| d == "objectdiagram")
                    });
                    if element == "rectangle" && general {
                        apply(&mut skin, &mut data_owned, "json", property, value, p)?;
                        if property == "fontcolor" {
                            skin.data.member.color = skin.data.font.color;
                        }
                    }
                }
            }
        }
        apply_default(&mut skin, font_size, font_color, &owned);
        // Faces, but none where the hand writes every word.
        if skin.sketch {
            skin.faces = Default::default();
            for element in ELEMENTS {
                if let Some(look) = look_mut(&mut skin, element) {
                    for font in [&mut look.font, &mut look.member, &mut look.stereo] {
                        font.face = None;
                    }
                }
            }
            skin.arrow_font.face = None;
        }
        // Data has no settings of its own for the default font to yield
        // to, but what a style gave it.
        if let Some(size) = font_size {
            if data_owned.size.is_empty() {
                skin.data.font.size = size;
            }
            skin.data.member.size = size;
            skin.data.stereo.size = size;
        }
        if let Some(color) = font_color
            && data_owned.color.is_empty()
        {
            skin.data.font.color = color;
            skin.data.member.color = color;
            skin.data.stereo.color = color;
        }
        if let Some(color) = font_color
            && !skin.spots.letter_owned
        {
            skin.spots.letter = color;
        }
        // An interface's circle is the interface's look, its stereotype as
        // large as a description diagram's: but as a skinparam or the
        // default font sized it.
        let stereo = skin.lollipop.stereo.size;
        skin.lollipop = skin.interface_box;
        if !owned.stereo.contains(&"interface") && font_size.is_none() {
            skin.lollipop.stereo.size = stereo;
        }
        Ok(skin)
    }
}

#[derive(Default)]
struct Owned {
    size: Vec<&'static str>,
    color: Vec<&'static str>,
    member: Vec<&'static str>,
    stereo: Vec<&'static str>,
    /// The boxes whose members' or stereotypes' words have a color of
    /// their own, which the default font's color does not reach.
    member_color: Vec<&'static str>,
    stereo_color: Vec<&'static str>,
}

fn apply(
    skin: &mut Skin,
    owned: &mut Owned,
    element: &str,
    property: &str,
    value: &str,
    p: &Skinparam,
) -> Result<(), Declined> {
    let box_prop = matches!(
        property,
        "backgroundcolor"
            | "bordercolor"
            | "borderthickness"
            | "attributefontsize"
            | "attributefontcolor"
            | "attributefontname"
            | "stereotypefontsize"
            | "stereotypefontcolor"
            | "stereotypefontname"
    );
    // As PlantUML reads it: the font of a box of a description diagram
    // is its stereotype's too, a class's or an object's its name's alone.
    let reaches_stereotype = !matches!(
        canonical(element),
        "class" | "enum" | "abstract" | "annotation" | "object"
    );
    // A box or font this diagram does not have, named by the line.
    let no_box = || p.unsupported();
    if box_prop && look_mut(skin, element).is_none() {
        return Err(p.unsupported());
    }
    match property {
        "backgroundcolor" => {
            let look = look_mut(skin, element).ok_or_else(no_box)?;
            (look.fill, look.gradient) = p.fill()?;
            skin.set.fill.push(set_kind(element));
        }
        "bordercolor" => {
            look_mut(skin, element).ok_or_else(no_box)?.border = p.solid()?;
            skin.set.border.push(set_kind(element));
        }
        "borderthickness" => {
            look_mut(skin, element).ok_or_else(no_box)?.thickness = p.number(0.0, 20.0)?;
            skin.set.thickness.push(set_kind(element));
        }
        "roundcorner" => {
            look_mut(skin, element).ok_or_else(no_box)?.round = Some(p.corner()?);
        }
        "fontsize" => {
            let size = p.number(4.0, 100.0)?;
            let name = canonical(element);
            owned.size.push(name);
            font_mut(skin, element).ok_or_else(no_box)?.size = size;
            // The later of its size and its stereotype's wins.
            if reaches_stereotype && let Some(look) = look_mut(skin, element) {
                owned.stereo.push(name);
                look.stereo.size = size;
            }
        }
        "fontname" => {
            let face = skin.faces.face(value).ok_or_else(no_box)?;
            font_mut(skin, element).ok_or_else(no_box)?.face = Some(face);
            // The later of its face and its stereotype's wins.
            if reaches_stereotype && let Some(look) = look_mut(skin, element) {
                look.stereo.face = Some(face);
            }
        }
        "attributefontname" => {
            let face = skin.faces.face(value).ok_or_else(no_box)?;
            let look = look_mut(skin, element).ok_or_else(no_box)?;
            look.member.face = Some(face);
            // A class's or an object's name takes it too, as its color.
            if matches!(
                canonical(element),
                "class" | "enum" | "abstract" | "annotation" | "object"
            ) {
                look.font.face = Some(face);
            }
        }
        "stereotypefontname" => {
            let face = skin.faces.face(value).ok_or_else(no_box)?;
            look_mut(skin, element).ok_or_else(no_box)?.stereo.face = Some(face);
        }
        "fontcolor" => {
            let c = p.solid()?;
            let name = canonical(element);
            owned.color.push(name);
            font_mut(skin, element).ok_or_else(no_box)?.color = c;
            // As PlantUML reads it: a class's skinparam colors its name
            // alone, its style its members too; an object's color is its
            // members' (one property with `objectAttributeFontColor`, the
            // later winning); any other box's reaches its stereotype.
            let (members, stereotype) = match name {
                "class" | "enum" | "abstract" | "annotation" => (p.declared.is_some(), false),
                "object" => (true, false),
                _ => (false, true),
            };
            if let Some(look) = look_mut(skin, element) {
                // The later color wins.
                if members {
                    owned.member_color.push(name);
                    look.member.color = c;
                }
                if stereotype && !owned.stereo_color.contains(&name) {
                    owned.stereo_color.push(name);
                    look.stereo.color = c;
                }
            }
        }
        "fontstyle" => {
            set_style(font_mut(skin, element).ok_or_else(no_box)?, value)
                .map_err(|()| p.unsupported())?;
            if look_mut(skin, element).is_some() {
                skin.set.style.push(set_kind(element));
            }
        }
        "attributefontsize" => {
            let size = p.number(4.0, 100.0)?;
            let name = canonical(element);
            owned.member.push(name);
            let look = look_mut(skin, element).ok_or_else(no_box)?;
            look.member.size = size;
            // A class's or an object's name takes it too, as its color.
            if matches!(
                name,
                "class" | "enum" | "abstract" | "annotation" | "object"
            ) {
                owned.size.push(name);
                look.font.size = size;
            }
        }
        "attributefontcolor" => {
            let c = p.solid()?;
            let name = canonical(element);
            owned.member_color.push(name);
            let look = look_mut(skin, element).ok_or_else(no_box)?;
            look.member.color = c;
            // A class's or an object's name takes it too, the later of the
            // two colors winning, as PlantUML reads them.
            if matches!(
                name,
                "class" | "enum" | "abstract" | "annotation" | "object"
            ) {
                owned.color.push(name);
                look.font.color = c;
            }
        }
        "attributefontstyle" => {
            set_style(
                &mut look_mut(skin, element).ok_or_else(no_box)?.member,
                value,
            )
            .map_err(|()| p.unsupported())?;
        }
        "stereotypefontsize" => {
            let size = p.number(4.0, 100.0)?;
            owned.stereo.push(canonical(element));
            look_mut(skin, element).ok_or_else(no_box)?.stereo.size = size;
        }
        "stereotypefontcolor" => {
            owned.stereo_color.push(canonical(element));
            look_mut(skin, element).ok_or_else(no_box)?.stereo.color = p.solid()?
        }
        "stereotypefontstyle" => {
            set_style(
                &mut look_mut(skin, element).ok_or_else(no_box)?.stereo,
                value,
            )
            .map_err(|()| p.unsupported())?;
        }
        _ => return Err(p.unsupported()),
    }
    Ok(())
}

fn set_style(font: &mut Font, value: &str) -> Result<(), ()> {
    let raw: Vec<String> = value
        .split_whitespace()
        .map(|w| w.to_ascii_lowercase())
        .collect();
    if raw.is_empty()
        || raw
            .iter()
            .any(|w| !matches!(w.as_str(), "plain" | "bold" | "italic"))
    {
        return Err(());
    }
    font.bold = raw.iter().any(|w| w == "bold");
    font.italic = raw.iter().any(|w| w == "italic");
    Ok(())
}

/// `classfontsize` as `("class", "fontsize")`. `namespace` is a package.
fn split_key(key: &str) -> Option<(&'static str, &str)> {
    let mut found: Option<(&'static str, &str)> = None;
    for element in ELEMENTS {
        if let Some(rest) = key.strip_prefix(element)
            && !rest.is_empty()
            && found.is_none_or(|(e, _)| element.len() > e.len())
        {
            found = Some((element, rest));
        }
    }
    found
}

/// The kind [`Skin::look`] asks [`Skin::set`] for, of a skinparam's
/// element: an agent's is an actor's, a namespace's a package's.
fn set_kind(element: &str) -> &'static str {
    kind_named(element).unwrap_or_else(|| canonical(element))
}

fn canonical(element: &str) -> &'static str {
    if element == "namespace" {
        "package"
    } else {
        ELEMENTS
            .iter()
            .copied()
            .find(|e| *e == element)
            .unwrap_or("class")
    }
}

fn apply_default(
    skin: &mut Skin,
    font_size: Option<f32>,
    font_color: Option<Color>,
    owned: &Owned,
) {
    let boxes = [
        "class",
        "interface",
        "component",
        "usecase",
        "actor",
        "node",
        "database",
        "queue",
        "object",
        "package",
        "artifact",
        "cloud",
        "folder",
        "frame",
        "rectangle",
        "stack",
        "hexagon",
        "card",
        "file",
        "storage",
        "action",
        "process",
        "collections",
        "label",
        "boundary",
        "control",
        "entity",
        "diamond",
        "note",
    ];
    for element in boxes {
        let look = look_mut(skin, element).expect("a box");
        if let Some(size) = font_size {
            if !owned.size.contains(&element) {
                look.font.size = size;
            }
            if !owned.member.contains(&element) {
                look.member.size = size;
            }
            if !owned.stereo.contains(&element) {
                look.stereo.size = size;
            }
        }
        if let Some(c) = font_color {
            if !owned.color.contains(&element) {
                look.font.color = c;
            }
            if !owned.member_color.contains(&element) {
                look.member.color = c;
            }
            if !owned.stereo_color.contains(&element) {
                look.stereo.color = c;
            }
        }
    }
    if let Some(size) = font_size
        && !owned.size.contains(&"arrow")
    {
        skin.arrow_font.size = size;
    }
    if let Some(c) = font_color
        && !owned.color.contains(&"arrow")
    {
        skin.arrow_font.color = c;
    }
    for (element, font) in [
        ("title", &mut skin.title_font),
        ("header", &mut skin.header_font),
        ("footer", &mut skin.footer_font),
        ("caption", &mut skin.caption_font),
    ] {
        if let Some(size) = font_size
            && !owned.size.contains(&element)
        {
            font.size = size;
        }
        if let Some(c) = font_color
            && !owned.color.contains(&element)
        {
            font.color = c;
        }
    }
}

fn font_mut<'a>(skin: &'a mut Skin, element: &str) -> Option<&'a mut Font> {
    Some(match element {
        "arrow" => &mut skin.arrow_font,
        "title" => &mut skin.title_font,
        "header" => &mut skin.header_font,
        "footer" => &mut skin.footer_font,
        "caption" => &mut skin.caption_font,
        _ => &mut look_mut(skin, element)?.font,
    })
}

fn look_mut<'a>(skin: &'a mut Skin, element: &str) -> Option<&'a mut Look> {
    Some(match element {
        "class" | "enum" | "abstract" | "annotation" => &mut skin.class_box,
        "interface" => &mut skin.interface_box,
        "component" => &mut skin.component,
        "usecase" => &mut skin.usecase,
        "actor" | "agent" => &mut skin.actor,
        "node" => &mut skin.node,
        "stack" => &mut skin.stack,
        "hexagon" => &mut skin.hexagon,
        "card" => &mut skin.card,
        "file" => &mut skin.file,
        "database" => &mut skin.database,
        "queue" => &mut skin.queue,
        "storage" => &mut skin.storage,
        "object" => &mut skin.object,
        "package" | "namespace" => &mut skin.package,
        "artifact" => &mut skin.artifact,
        "cloud" => &mut skin.cloud,
        "folder" => &mut skin.folder,
        "frame" => &mut skin.frame,
        "rectangle" => &mut skin.rectangle,
        "action" => &mut skin.action,
        "process" => &mut skin.process,
        "collections" => &mut skin.collections,
        "label" => &mut skin.label,
        "boundary" => &mut skin.boundary,
        "control" => &mut skin.control,
        "entity" => &mut skin.entity,
        "json" => &mut skin.data,
        "diamond" => &mut skin.diamond,
        "note" => &mut skin.note,
        _ => return None,
    })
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

    /// A class's `FontColor` is its name's alone, as PlantUML reads it:
    /// the default font's color reaches its members and stereotype,
    /// unless they have a color of their own. An object's reaches its
    /// members, any other box's its stereotype.
    #[test]
    fn a_box_s_font_color_is_its_name_s() {
        let s = skin(&[("defaultFontColor", "#00aa00"), ("classFontColor", "red")]).unwrap();
        assert_eq!(s.class_box.font.color, Color::hex(0xFF0000));
        assert_eq!(s.class_box.member.color, Color::hex(0x00AA00));
        assert_eq!(s.class_box.stereo.color, Color::hex(0x00AA00));
        let s = skin(&[
            ("classAttributeFontColor", "blue"),
            ("classStereotypeFontColor", "#880000"),
            ("defaultFontColor", "#00aa00"),
        ])
        .unwrap();
        assert_eq!(s.class_box.member.color, Color::hex(0x0000FF));
        assert_eq!(s.class_box.stereo.color, Color::hex(0x880000));
        // The attribute color is the name's too, as PlantUML reads it.
        assert_eq!(s.class_box.font.color, Color::hex(0x0000FF));
        let s = skin(&[
            ("defaultFontColor", "#00aa00"),
            ("componentFontColor", "blue"),
            ("objectFontColor", "blue"),
            ("nodeStereotypeFontColor", "red"),
            ("nodeFontColor", "blue"),
        ])
        .unwrap();
        assert_eq!(s.component.stereo.color, Color::hex(0x0000FF));
        assert_eq!(s.object.member.color, Color::hex(0x0000FF));
        assert_eq!(s.object.stereo.color, Color::hex(0x00AA00));
        assert_eq!(s.node.stereo.color, Color::hex(0xFF0000));
        assert_eq!(s.node.font.color, Color::hex(0x0000FF));
        // An interface drawn as a circle colors its stereotype too; an
        // object's two colors are one, the later winning.
        let s = skin(&[
            ("defaultFontColor", "#00aa00"),
            ("interfaceFontColor", "#888800"),
            ("objectFontColor", "red"),
            ("objectAttributeFontColor", "blue"),
        ])
        .unwrap();
        assert_eq!(s.interface_box.stereo.color, Color::hex(0x888800));
        assert_eq!(s.object.font.color, Color::hex(0x0000FF));
        assert_eq!(s.object.member.color, Color::hex(0x0000FF));
        let s = skin(&[
            ("objectAttributeFontColor", "blue"),
            ("objectFontColor", "red"),
        ])
        .unwrap();
        assert_eq!(s.object.font.color, Color::hex(0xFF0000));
        assert_eq!(s.object.member.color, Color::hex(0xFF0000));
        // A class's attribute color is its name's too; its `FontColor`
        // after it is the name's alone.
        let s = skin(&[
            ("classFontColor", "blue"),
            ("classAttributeFontColor", "green"),
        ])
        .unwrap();
        assert_eq!(s.class_box.font.color, Color::hex(0x008000));
        let s = skin(&[
            ("classAttributeFontColor", "green"),
            ("classFontColor", "blue"),
        ])
        .unwrap();
        assert_eq!(s.class_box.font.color, Color::hex(0x0000FF));
        assert_eq!(s.class_box.member.color, Color::hex(0x008000));
        // A class's style colors its members too.
        let styled = Skinparam {
            key: "classFontColor".into(),
            value: "red".into(),
            line: 0,
            declared: Some(crate::common::Declared {
                selector: "class".into(),
                property: "FontColor".into(),
                value: "red".into(),
                diagram: None,
            }),
        };
        let attribute = Skinparam {
            key: "classAttributeFontColor".into(),
            value: "green".into(),
            line: 0,
            declared: None,
        };
        let s = Skin::from_params(&[attribute, styled.clone()]).unwrap();
        assert_eq!(s.class_box.member.color, Color::hex(0xFF0000));
        let s = Skin::from_params(&[styled]).unwrap();
        assert_eq!(s.class_box.member.color, Color::hex(0xFF0000));
        assert_ne!(s.class_box.stereo.color, Color::hex(0xFF0000));
    }

    /// An element's font names a face of its own, as PlantUML reads it: a
    /// box of a description diagram's reaches its stereotype, with its
    /// size, the later setting winning; a class's is its name's alone, its
    /// attribute face its name's too; the arrows' face is the line's
    /// words'. Drawn by hand, no face is named.
    #[test]
    fn an_element_names_a_face_of_its_own() {
        let s = skin(&[
            ("componentFontName", "Courier"),
            ("componentFontSize", "13"),
            ("classFontName", "Courier"),
            ("nodeFontName", "Courier"),
            ("nodeStereotypeFontName", "Impact"),
            ("classAttributeFontName", "Impact"),
            ("componentArrowFontName", "Impact"),
        ])
        .unwrap();
        assert_eq!(s.faces.0, ["Courier", "Impact"]);
        let face = |font: Font| font.face.map(|f| f.family);
        assert_eq!(face(s.component.font), face(s.component.stereo));
        assert!(s.component.font.face.is_some());
        assert_eq!(s.component.stereo.size, 13.0);
        // The later of a size and a stereotype's size wins.
        let later = skin(&[
            ("componentStereotypeFontSize", "8"),
            ("componentFontSize", "18"),
        ])
        .unwrap();
        assert_eq!(later.component.stereo.size, 18.0);
        let later = skin(&[("componentFontSize", "20"), ("componentFontSize", "30")]).unwrap();
        assert_eq!(later.component.stereo.size, 30.0);
        assert!(s.class_box.font.face.is_some() && s.class_box.stereo.face.is_none());
        let sized = skin(&[("classAttributeFontSize", "20")]).unwrap();
        assert_eq!(
            (sized.class_box.font.size, sized.class_box.member.size),
            (20.0, 20.0)
        );
        // A class's attribute face is its name's too.
        assert_eq!(face(s.class_box.member), face(s.class_box.font));
        assert_ne!(face(s.node.stereo), face(s.node.font));
        assert!(s.arrow_font.face.is_some());
        let s = skin(&[("componentFontName", "Courier"), ("handwritten", "true")]).unwrap();
        assert!(s.faces.0.is_empty() && s.component.font.face.is_none());
    }

    /// A queue has a look of its own, as PlantUML reads its settings, where
    /// they had gone unread as a sequence diagram's.
    #[test]
    fn a_queue_has_a_look_of_its_own() {
        let s = skin(&[
            ("queueBackgroundColor", "#90EE90"),
            ("queueBorderColor", "red"),
        ])
        .unwrap();
        assert_eq!(s.of(Shape::Queue).fill, Some(Color::hex(0x90EE90)));
        assert_eq!(s.of(Shape::Queue).border, Color::hex(0xFF0000));
        assert_ne!(s.of(Shape::Database).fill, Some(Color::hex(0x90EE90)));
    }

    /// An action, a process and a label take their style alone, no
    /// skinparam, as PlantUML reads them; a collection takes both.
    #[test]
    fn an_action_takes_its_style_alone() {
        let s = skin(&[
            ("actionBackgroundColor", "#FFAAAA"),
            ("processBackgroundColor", "#FFAAAA"),
            ("collectionsBackgroundColor", "#AAAAFF"),
        ])
        .unwrap();
        let gray = Some(Color::hex(0xF1F1F1));
        assert_eq!((s.action.fill, s.process.fill), (gray, gray));
        assert_eq!(s.collections.fill, Some(Color::hex(0xAAAAFF)));
        let source = "@startuml\n<style>\naction { BackGroundColor #FFAAAA }\nprocess { BackGroundColor #AAFFAA }\n</style>\naction A\nprocess P\n@enduml\n";
        let Ok(crate::Diagram::Structure(diagram)) = crate::parse(source) else {
            panic!("a structure diagram");
        };
        let s = Skin::from_params(&diagram.frame.skinparams).unwrap();
        assert_eq!(s.action.fill, Some(Color::hex(0xFFAAAA)));
        assert_eq!(s.process.fill, Some(Color::hex(0xAAFFAA)));
    }

    /// A boundary, a control and an entity take their skinparams, as a
    /// description diagram reads them, where they had been read as a
    /// sequence diagram's.
    #[test]
    fn figures_take_their_skinparams() {
        let s = skin(&[
            ("boundaryBackgroundColor", "#FFAAAA"),
            ("controlBorderColor", "red"),
            ("entityBackgroundColor", "#AAAAFF"),
        ])
        .unwrap();
        assert_eq!(s.boundary.fill, Some(Color::hex(0xFFAAAA)));
        assert_eq!(s.control.border, Color::hex(0xFF0000));
        assert_eq!(s.entity.fill, Some(Color::hex(0xAAAAFF)));
    }

    /// Data takes the default font color the file gives, and a fill of
    /// its own (`JsonBackgroundColor`, which a look gives it).
    #[test]
    fn data_takes_the_default_font_color_and_a_fill_of_its_own() {
        let s = skin(&[
            ("defaultFontColor", "#e3e5ea"),
            ("JsonBackgroundColor", "#23272f"),
        ])
        .unwrap();
        assert_eq!(s.data.font.color, Color::hex(0xE3E5EA));
        assert_eq!(s.data.member.color, Color::hex(0xE3E5EA));
        assert_eq!(s.data.fill, Some(Color::hex(0x23272F)));
    }

    #[test]
    fn class_colors_are_this_diagrams() {
        let s = skin(&[
            ("ClassBackgroundColor", "#1e1e1e"),
            ("ClassBorderColor", "#e68e0d"),
            ("ComponentBackgroundColor", "#333333"),
            ("UsecaseBorderColor", "#e68e0d"),
            ("NodeBackgroundColor", "#1e1e1e"),
            ("ActorBorderColor", "#e68e0d"),
            ("DatabaseBackgroundColor", "#1e1e1e"),
            ("defaultFontColor", "#bebebe"),
            ("defaultFontSize", "16"),
            ("ArrowColor", "#e68e0d"),
            ("NoteBackgroundColor", "#2a2a2a"),
            ("backgroundColor", "#121212"),
            ("roundCorner", "8"),
            ("ParticipantBackgroundColor", "#ff0000"),
            ("StateBackgroundColor", "#ff0000"),
            ("shadowing", "false"),
            ("style", "strictuml"),
            ("minClassWidth", "80"),
        ])
        .unwrap();
        assert_eq!(s.class_box.fill, Some(Color::hex(0x1E1E1E)));
        assert_eq!(s.class_box.border, Color::hex(0xE68E0D));
        assert_eq!(s.class_box.font.size, 16.0);
        assert_eq!(s.class_box.font.color, Color::hex(0xBEBEBE));
        assert_eq!(s.component.fill, Some(Color::hex(0x333333)));
        assert_eq!(s.usecase.border, Color::hex(0xE68E0D));
        assert_eq!(s.node.fill, Some(Color::hex(0x1E1E1E)));
        assert_eq!(s.actor.border, Color::hex(0xE68E0D));
        assert_eq!(s.database.fill, Some(Color::hex(0x1E1E1E)));
        assert_eq!(s.arrow.color, Color::hex(0xE68E0D));
        assert_eq!(s.note.fill, Some(Color::hex(0x2A2A2A)));
        assert_eq!(s.background, Some(Color::hex(0x121212)));
        assert_eq!(s.round, 4.0);
        assert_eq!(s.min_class, 80.0);
        assert!(s.strict);
    }

    /// A skinparam for a stereotype colors the boxes that carry it, as a
    /// style for it does; one for their circles changes nothing, as in
    /// PlantUML.
    #[test]
    fn a_skinparam_for_a_stereotype_colors_its_boxes() {
        let svg = crate::render(
            "@startuml\nskinparam class {\n  BackgroundColor PaleGreen\n  BackgroundColor<<Foo>> Wheat\n  BorderColor<<Foo>> Tomato\n}\nskinparam stereotypeCBackgroundColor<< Foo >> DimGray\nskinparam classFontColor<<Foo>> blue\nclass A <<Foo>>\nclass B\n@enduml\n",
        )
        .unwrap();
        assert!(
            svg.contains("fill=\"#F5DEB3\"") && svg.contains("stroke=\"#FF6347\""),
            "{svg}"
        );
        assert!(
            svg.contains("fill=\"#98FB98\"") && !svg.contains("#696969"),
            "{svg}"
        );
    }

    /// As PlantUML colors them: an interface box as a class, each kind of
    /// box apart from the node, the box's first stereotype over a later
    /// one, and a hidden stereotype's colors kept; an entity's declines.
    #[test]
    fn whose_boxes_a_skinparam_for_a_stereotype_colors() {
        let fills = |text: &str| {
            let svg = crate::render(&format!("@startuml\n{text}\n@enduml\n")).unwrap();
            ["#F5DEB3", "#ADD8E6"].map(|fill| svg.contains(&format!("fill=\"{fill}\"")))
        };
        let both = "skinparam classBackgroundColor<<A>> Wheat\nskinparam classBackgroundColor<<B>> LightBlue";
        assert_eq!(
            fills("skinparam classBackgroundColor<<Foo>> Wheat\ninterface I <<Foo>>"),
            [true, false]
        );
        assert_eq!(
            fills("skinparam interfaceBackgroundColor<<Foo>> Wheat\ninterface I <<Foo>>"),
            [false, false]
        );
        assert_eq!(
            fills("skinparam nodeBackgroundColor<<Foo>> Wheat\nstack S <<Foo>>\ncard C <<Foo>>"),
            [false, false]
        );
        assert_eq!(
            fills("skinparam storageBackgroundColor<<Foo>> Wheat\ndatabase D <<Foo>>\nnode N"),
            [false, false]
        );
        assert_eq!(
            fills(
                "skinparam stackBackgroundColor<<Foo>> Wheat\nstack S <<Foo>>\nhexagon H <<Foo>>"
            ),
            [true, false]
        );
        assert_eq!(
            fills(&format!("{both}\nclass X <<A>> <<B>>")),
            [true, false]
        );
        assert_eq!(
            fills(&format!("{both}\nclass X <<B>> <<A>>")),
            [false, true]
        );
        assert_eq!(
            fills("skinparam classBackgroundColor<<Foo>> Wheat\nclass A <<Foo>>\nhide stereotype"),
            [true, false]
        );
        let svg = crate::render(
            "@startuml\nskinparam classBackgroundColor<<Foo>> Wheat\nclass A <<Foo>>\nhide stereotype\n@enduml\n",
        )
        .unwrap();
        assert!(!svg.contains("Foo"), "{svg}");
        // An entity of a description diagram, its figure in the color.
        let svg = crate::render(
            "@startuml\nskinparam entityBackgroundColor<<Foo>> Wheat\nentity E <<Foo>>\n[C]\n@enduml\n",
        )
        .unwrap();
        assert!(svg.contains("#F5DEB3"), "{svg}");
    }

    /// REQ-055: the styles of a component and a package, and what
    /// changes nothing here, are read; a style no shape draws declines.
    #[test]
    fn the_styles_of_components_and_packages() {
        let s = skin(&[
            ("componentStyle", "rectangle"),
            ("packageStyle", "Folder"),
            ("classAttributeIconSize", "0"),
            ("svek", "true"),
            ("FixCircleLabelOverlapping", "true"),
        ])
        .unwrap();
        assert_eq!(s.component_style, ComponentStyle::Rectangle);
        assert_eq!(s.package_style, Some(Shape::Folder));
        let s = skin(&[("componentStyle", "uml1"), ("packageStyle", "package")]).unwrap();
        assert_eq!(
            (s.component_style, s.package_style),
            (ComponentStyle::Uml1, None)
        );
        for (key, value) in [("componentStyle", "fancy"), ("packageStyle", "hexagon")] {
            assert!(skin(&[(key, value)]).is_err(), "{key} {value}");
        }
        // Drawn: a plain component box has no icon, a package is a folder.
        let svg = |style: &str| {
            crate::render(&format!(
                "@startuml\nskinparam componentStyle {style}\n[Web]\n@enduml\n"
            ))
            .unwrap()
        };
        assert!(svg("rectangle").matches("<rect").count() < svg("uml2").matches("<rect").count());
    }

    #[test]
    fn declines_what_would_change_the_picture() {
        for (key, value) in [
            ("ClassFontName", "Cour<ier"),
            ("ClassBorderColor", "#red/blue"),
            ("ClassBackgroundColor", "#red/nocolor"),
            ("defaultFontStyle", "bold"),
        ] {
            let err = skin(&[(key, value)]).unwrap_err();
            assert_eq!(err.line, Some(0), "{key}");
        }
        // A fill may run as a gradient; its first color is the plain fill.
        let s = skin(&[("ClassBackgroundColor", "#red/blue")]).unwrap();
        assert_eq!(s.class_box.fill, Some(Color::hex(0xFF0000)));
        assert!(s.class_box.gradient.is_some());
    }

    /// Boxes in PlantUML 1.2026's look: gray under a thin border, their
    /// corners round, a class's stereotype smaller than its name and a
    /// description box's as large.
    #[test]
    fn boxes_take_plantuml_s_look_of_today() {
        let s = skin(&[]).unwrap();
        let gray = Some(Color::hex(0xF1F1F1));
        assert_eq!(
            (s.class_box.fill, s.class_box.thickness, s.round),
            (gray, 0.5, 2.5)
        );
        assert_eq!(
            (s.class_box.member.size, s.class_box.stereo.size),
            (14.0, 12.0)
        );
        assert_eq!((s.component.fill, s.component.stereo.size), (gray, 14.0));
        assert_eq!(s.actor.fill, gray);
        // An interface's circle beside components is described.
        assert_eq!(
            (s.interface_box.stereo.size, s.lollipop.stereo.size),
            (12.0, 14.0)
        );
        assert_eq!(s.arrow_font.size, 13.0);
        // The default font sizes every word, a stereotype's too.
        let s = skin(&[("defaultFontSize", "16")]).unwrap();
        assert_eq!(
            (
                s.class_box.stereo.size,
                s.component.stereo.size,
                s.lollipop.stereo.size
            ),
            (16.0, 16.0, 16.0)
        );
        let s = skin(&[("interfaceStereotypeFontSize", "9")]).unwrap();
        assert_eq!(s.lollipop.stereo.size, 9.0);
    }

    /// A box that holds others is open under a border of 1, its name bold,
    /// a package's border black and of 1.5: but what a skinparam gave its
    /// kind it keeps. A port's square is drawn stronger than its component.
    #[test]
    fn a_box_that_holds_others_is_open() {
        let none = std::iter::empty::<&str>;
        let s = skin(&[]).unwrap();
        let node = s.look(Shape::Node, true, none());
        assert!(node.fill.is_none() && node.thickness == 1.0 && node.font.bold);
        let alone = s.look(Shape::Node, false, none());
        assert!(alone.fill.is_some() && alone.thickness == 0.5 && !alone.font.bold);
        let package = s.look(Shape::Package, true, none());
        assert_eq!(
            (package.fill, package.border, package.thickness),
            (None, Color::BLACK, 1.5)
        );
        assert_eq!(s.look(Shape::PortIn, false, none()).thickness, 1.5);
        let s = skin(&[
            ("nodeBackgroundColor", "#AAFFAA"),
            ("packageBorderColor", "red"),
            ("packageBorderThickness", "3"),
            ("packageFontStyle", "plain"),
            ("componentBorderThickness", "2"),
        ])
        .unwrap();
        let node = s.look(Shape::Node, true, none());
        assert_eq!(node.fill, Some(Color::hex(0xAAFFAA)));
        let package = s.look(Shape::Package, true, none());
        assert_eq!(
            (package.border, package.thickness, package.font.bold),
            (Color::hex(0xFF0000), 3.0, false)
        );
        assert_eq!(s.look(Shape::PortOut, false, none()).thickness, 2.0);
        // A package drawn as another shape has that shape's border; as a
        // folder, a package's.
        let s = skin(&[("packageStyle", "rectangle")]).unwrap();
        let package = s.look(Shape::Package, true, none());
        assert_eq!(
            (package.border, package.thickness),
            (Color::hex(0x181818), 1.0)
        );
        let s = skin(&[("packageStyle", "folder")]).unwrap();
        let package = s.look(Shape::Package, true, none());
        assert_eq!((package.border, package.thickness), (Color::BLACK, 1.5));
        let folder = s.look(Shape::Folder, true, none());
        assert_eq!((folder.border, folder.thickness), (Color::BLACK, 1.5));
        // What an agent's skinparam set is an actor's, whose look it takes.
        let s = skin(&[("agentBackgroundColor", "#FFDDDD")]).unwrap();
        assert!(s.set.fill.contains(&"actor"), "{:?}", s.set);
    }

    #[test]
    fn a_style_colors_the_boxes_and_the_lines() {
        let source = "@startuml\n<style>\nclassDiagram {\n  class { BackgroundColor #ddeeff; LineColor #000080 }\n  arrow { LineColor #ff0000; LineThickness 2 }\n}\ncomponentDiagram {\n  database { BackgroundColor #ffd700 }\n}\n</style>\nclass Order\nOrder --> Line\n@enduml\n";
        let Ok(crate::Diagram::Structure(diagram)) = crate::parse(source) else {
            panic!("a structure diagram");
        };
        let skin = Skin::from_params(&diagram.frame.skinparams).unwrap();
        assert_eq!(skin.class_box.fill, Some(Color::hex(0xddeeff)));
        assert_eq!(skin.class_box.border, Color::hex(0x000080));
        // A component diagram's style does not reach a class diagram, as
        // PlantUML reads it.
        assert_ne!(skin.database.fill, Some(Color::hex(0xffd700)));
        assert_eq!(
            (skin.arrow.color, skin.arrow.width),
            (Color::hex(0xff0000), 2.0)
        );
        // A stereotype's style is for the boxes that carry it.
        let hot = "@startuml\n<style>\n.hot { BackgroundColor #ff0000; FontStyle bold }\nclass { BackgroundColor #00ff00 }\n</style>\nclass A <<hot>>\nclass B\n[C] <<hot>>\n@enduml\n";
        let Ok(crate::Diagram::Structure(diagram)) = crate::parse(hot) else {
            panic!("a structure diagram");
        };
        let skin = Skin::from_params(&diagram.frame.skinparams).unwrap();
        let a = skin.look(Shape::Class, false, ["hot"].into_iter());
        assert!(a.fill == Some(Color::hex(0xff0000)) && a.font.bold);
        let b = skin.look(Shape::Class, false, [].into_iter());
        assert!(b.fill == Some(Color::hex(0x00ff00)) && !b.font.bold);
        let c = skin.look(Shape::Component, false, ["Hot"].into_iter());
        assert_eq!(c.fill, Some(Color::hex(0xff0000)));
        // What a box does not take, and a depth, decline on their line.
        let sheet = ":depth(1) { BackgroundColor red }";
        let source = format!("@startuml\n<style>\n{sheet}\n</style>\nclass A\n@enduml\n");
        let err = crate::render(&source).unwrap_err();
        assert_eq!(err.line, Some(2), "{sheet}: {err:?}");
    }
}
