//! Mermaid's Ishikawa (fishbone / cause-and-effect) diagrams (`ishikawa`,
//! `ishikawa-beta`), introduced in Mermaid 11.13 / 13 (REQ-246).
//!
//! An indentation-driven tree: the first line below the header is the main
//! effect ("fish head" on the right of the horizontal spine); level-1 children
//! are primary cause categories branching diagonally above and below the spine;
//! level-2+ children are causes and nested sub-causes branching off their
//! parent rib. Every cause label is wrapped and measured before spacing the
//! ribs with a 2D clearance check so long causes and deep sub-causes never
//! overlap one another or adjacent bones (avoiding mermaid-js/mermaid#9578).
//!
//! Read in [`read`], laid out in [`layout`] and drawn in [`draw`].

mod draw;
mod layout;
mod read;

pub use draw::draw;
pub use read::{from_mermaid, mermaid_wrong};

use crate::color::{Color, Paint};
use crate::common::Text;

/// An Ishikawa diagram as read from Mermaid source.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    /// Optional diagram title from YAML front matter (`title: ...`).
    pub title: Option<Text>,
    /// The root effect ("fish head") and its hierarchy of categories and causes.
    pub root: Node,
    pub look: Look,
}

/// One node in the Ishikawa tree: effect (depth 0), category (depth 1),
/// cause (depth 2) or nested sub-cause (depth 3+).
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub text: String,
    /// Zero-based line in the diagram body.
    pub line: usize,
    /// Byte offset of `text` on `line`, for click and caret picking.
    pub byte: usize,
    pub children: Vec<Node>,
}

/// Visual styling for an Ishikawa diagram, derived from the Mermaid theme.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub font_name: String,
    /// Mermaid's `look: handDrawn`.
    pub sketch: bool,
    pub size: f32,
    pub title_size: f32,
    pub page: Paint,
    /// Page text color (title, cause labels), guaranteed legible on `ground()`.
    pub ink: Color,
    /// Spine and primary diagonal bones.
    pub spine: Color,
    /// Secondary cause twigs and nested sub-cause stems.
    pub twig: Color,
    /// Fish-head (effect) box fill, border and text.
    pub head_fill: Color,
    pub head_border: Color,
    pub head_text: Color,
    /// Category header box fill, border and text.
    pub cat_fill: Color,
    pub cat_border: Color,
    pub cat_text: Color,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            font_name: crate::FACE.into(),
            sketch: false,
            size: 14.0,
            title_size: 17.5,
            page: None,
            ink: Color::hex(0x333333),
            spine: Color::hex(0x333333),
            twig: Color::hex(0x666666),
            head_fill: Color::hex(0xECECFF),
            head_border: Color::hex(0x9370DB),
            head_text: Color::hex(0x333333),
            cat_fill: Color::hex(0xFFFFDE),
            cat_border: Color::hex(0xAAAA33),
            cat_text: Color::hex(0x333333),
        }
    }
}

impl Look {
    /// The page background, white when left transparent.
    pub fn ground(&self) -> Color {
        self.page.unwrap_or(Color::WHITE)
    }
}
