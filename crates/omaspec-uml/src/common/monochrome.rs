//! `skinparam monochrome`: grayscale (`true`) and dark-inverted grayscale
//! (`reverse`), plus guide skinparam normalization helpers.

use crate::color::{self, Color, Paint, Way};

use super::{Skinparam, normalize_key};

/// How `skinparam monochrome` transforms a diagram's palette.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Monochrome {
    #[default]
    Off,
    /// `skinparam monochrome true`: grayscale on a light ground.
    Gray,
    /// `skinparam monochrome reverse`: inverted luminance on a black ground.
    Reverse,
}

impl Monochrome {
    pub fn parse(value: &str) -> Option<Monochrome> {
        match value.trim().to_ascii_lowercase().as_str() {
            "false" | "off" => Some(Monochrome::Off),
            "true" | "on" => Some(Monochrome::Gray),
            "reverse" => Some(Monochrome::Reverse),
            _ => None,
        }
    }

    pub fn is_active(self) -> bool {
        self != Monochrome::Off
    }

    pub fn is_reverse(self) -> bool {
        self == Monochrome::Reverse
    }

    /// Transforms `c` according to the monochrome mode.
    pub fn color(self, c: Color) -> Color {
        match self {
            Monochrome::Off => c,
            Monochrome::Gray => c.gray(),
            Monochrome::Reverse => {
                let g = 255u8.saturating_sub(c.gray().0);
                Color(g, g, g)
            }
        }
    }

    /// Transforms an optional fill or stroke color.
    pub fn paint(self, paint: Paint) -> Paint {
        paint.map(|c| self.color(c))
    }

    /// Transforms a page background (`None` is white in PlantUML, which
    /// becomes black under `monochrome reverse`).
    pub fn background(self, bg: Paint) -> Paint {
        match (self, bg) {
            (Monochrome::Reverse, None) => Some(Color::BLACK),
            (_, p) => self.paint(p),
        }
    }
}

/// Default dark-inverted grayscale palette for `skinparam monochrome reverse`
/// across all diagram types; each skin takes its own keys and ignores other
/// diagram types'.
const REVERSE_DEFAULTS: &[(&str, &str)] = &[
    ("backgroundColor", "#000000"),
    ("defaultFontColor", "#FFFFFF"),
    ("ArrowColor", "#E7E7E7"),
    ("ParticipantBackgroundColor", "#1D1D1D"),
    ("ParticipantBorderColor", "#E7E7E7"),
    ("ActorBackgroundColor", "#1D1D1D"),
    ("ActorBorderColor", "#E7E7E7"),
    ("BoundaryBackgroundColor", "#1D1D1D"),
    ("BoundaryBorderColor", "#E7E7E7"),
    ("ControlBackgroundColor", "#1D1D1D"),
    ("ControlBorderColor", "#E7E7E7"),
    ("EntityBackgroundColor", "#1D1D1D"),
    ("EntityBorderColor", "#E7E7E7"),
    ("DatabaseBackgroundColor", "#1D1D1D"),
    ("DatabaseBorderColor", "#E7E7E7"),
    ("CollectionsBackgroundColor", "#1D1D1D"),
    ("CollectionsBorderColor", "#E7E7E7"),
    ("QueueBackgroundColor", "#1D1D1D"),
    ("QueueBorderColor", "#E7E7E7"),
    ("SequenceLifeLineBorderColor", "#E7E7E7"),
    ("SequenceLifeLineBackgroundColor", "#000000"),
    ("SequenceGroupBorderColor", "#FFFFFF"),
    ("SequenceGroupBackgroundColor", "#111111"),
    ("SequenceDividerBackgroundColor", "#111111"),
    ("SequenceDividerBorderColor", "#FFFFFF"),
    ("SequenceReferenceBackgroundColor", "#000000"),
    ("SequenceReferenceHeaderBackgroundColor", "#111111"),
    ("SequenceBoxBackgroundColor", "#222222"),
    ("SequenceBoxBorderColor", "#E7E7E7"),
    ("StateBackgroundColor", "#0E0E0E"),
    ("StateBorderColor", "#E7E7E7"),
    ("ActivityBackgroundColor", "#0E0E0E"),
    ("ActivityBorderColor", "#E7E7E7"),
    ("ActivityDiamondBackgroundColor", "#0E0E0E"),
    ("ActivityDiamondBorderColor", "#E7E7E7"),
    ("ActivityStartColor", "#DDDDDD"),
    ("ActivityEndColor", "#DDDDDD"),
    ("ActivityBarColor", "#AAAAAA"),
    ("PartitionBorderColor", "#FFFFFF"),
    ("SwimlaneBorderColor", "#FFFFFF"),
    ("NodeBackgroundColor", "#0E0E0E"),
    ("NodeBorderColor", "#E7E7E7"),
    ("ClassBackgroundColor", "#0E0E0E"),
    ("ClassBorderColor", "#E7E7E7"),
    ("InterfaceBackgroundColor", "#0E0E0E"),
    ("InterfaceBorderColor", "#E7E7E7"),
    ("ComponentBackgroundColor", "#0E0E0E"),
    ("ComponentBorderColor", "#E7E7E7"),
    ("RectangleBackgroundColor", "#0E0E0E"),
    ("RectangleBorderColor", "#E7E7E7"),
    ("UsecaseBackgroundColor", "#0E0E0E"),
    ("UsecaseBorderColor", "#E7E7E7"),
    ("PackageBackgroundColor", "#0E0E0E"),
    ("PackageBorderColor", "#E7E7E7"),
    ("ObjectBackgroundColor", "#0E0E0E"),
    ("ObjectBorderColor", "#E7E7E7"),
    ("CardBackgroundColor", "#0E0E0E"),
    ("CardBorderColor", "#E7E7E7"),
    ("FolderBackgroundColor", "#0E0E0E"),
    ("FolderBorderColor", "#E7E7E7"),
    ("FrameBackgroundColor", "#0E0E0E"),
    ("FrameBorderColor", "#E7E7E7"),
    ("CloudBackgroundColor", "#0E0E0E"),
    ("CloudBorderColor", "#E7E7E7"),
    ("ArtifactBackgroundColor", "#0E0E0E"),
    ("ArtifactBorderColor", "#E7E7E7"),
    ("StorageBackgroundColor", "#0E0E0E"),
    ("StorageBorderColor", "#E7E7E7"),
    ("StackBackgroundColor", "#0E0E0E"),
    ("StackBorderColor", "#E7E7E7"),
    ("HexagonBackgroundColor", "#0E0E0E"),
    ("HexagonBorderColor", "#E7E7E7"),
    ("FileBackgroundColor", "#0E0E0E"),
    ("FileBorderColor", "#E7E7E7"),
    ("AgentBackgroundColor", "#0E0E0E"),
    ("AgentBorderColor", "#E7E7E7"),
    ("NoteBackgroundColor", "#080808"),
    ("NoteBorderColor", "#E7E7E7"),
    ("LegendBackgroundColor", "#222222"),
    ("LegendBorderColor", "#FFFFFF"),
    ("TitleFontColor", "#FFFFFF"),
    ("HeaderFontColor", "#777777"),
    ("FooterFontColor", "#777777"),
    ("CaptionFontColor", "#FFFFFF"),
];

/// Inverts a color or gradient string for `monochrome reverse`, if `key`
/// names a color property.
pub(super) fn invert_color_value(key: &str, value: &str) -> Option<String> {
    let norm = normalize_key(key);
    let base = norm.split("<<").next().unwrap_or(&norm);
    let base = base.rsplit('|').next().unwrap_or(base);
    if !base.ends_with("color") {
        return None;
    }
    let trimmed = value.trim();
    if let Some(Ok(g)) = color::parse_gradient(trimmed) {
        let from = Monochrome::Reverse.color(g.from);
        let to = Monochrome::Reverse.color(g.to);
        let sep = match g.way {
            Way::Down => '-',
            Way::Across => '|',
            Way::Falling => '/',
            Way::Rising => '\\',
        };
        return Some(format!("{from}{sep}{to}"));
    }
    if let Ok(Some(c)) = color::parse(trimmed) {
        return Some(Monochrome::Reverse.color(c).to_string());
    }
    None
}

/// Applies `skinparam monochrome reverse` to `params` at `line`.
pub(super) fn apply_reverse(params: &mut Vec<Skinparam>, line: usize) {
    for existing in params.iter_mut() {
        if let Some(inverted) = invert_color_value(&existing.key, &existing.value) {
            existing.value = inverted;
        }
    }
    let mut defaults: Vec<Skinparam> = REVERSE_DEFAULTS
        .iter()
        .map(|&(k, v)| Skinparam {
            key: k.to_owned(),
            value: v.to_owned(),
            line,
            declared: None,
        })
        .collect();
    defaults.append(params);
    defaults.push(Skinparam {
        key: "monochrome".to_owned(),
        value: "true".to_owned(),
        line,
        declared: None,
    });
    *params = defaults;
}
