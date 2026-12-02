//! [`Sides`] (`Padding`, `Margin`) and [`StyleSheet`] queries over parsed
//! `<style>` declarations.

#![allow(dead_code)]

use crate::Declined;
use crate::source::Line;
use crate::text::{Face, Faces, Family};

use super::{Declaration, Prop, block, sheet};

/// Four sides around a box (`Padding`, `Margin`), clockwise from the top
/// as CSS and PlantUML write one to four numbers.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sides {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Sides {
    /// Equal room on all four sides.
    pub const fn all(v: f32) -> Sides {
        Sides {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }

    /// `x` on the left and right, `y` on the top and bottom.
    pub const fn xy(x: f32, y: f32) -> Sides {
        Sides {
            top: y,
            right: x,
            bottom: y,
            left: x,
        }
    }

    /// Reads one to four non-negative numbers (with an optional `px` unit),
    /// separated by spaces or commas.
    pub fn parse(value: &str) -> Option<Sides> {
        let nums: Vec<f32> = value
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|part| !part.is_empty())
            .map(|part| {
                let raw = part
                    .strip_suffix("px")
                    .or_else(|| part.strip_suffix("PX"))
                    .or_else(|| part.strip_suffix("Px"))
                    .unwrap_or(part);
                raw.parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
            })
            .collect::<Option<Vec<f32>>>()?;
        match nums.as_slice() {
            [a] => Some(Sides::all(*a)),
            [v, h] => Some(Sides {
                top: *v,
                right: *h,
                bottom: *v,
                left: *h,
            }),
            [t, h, b] => Some(Sides {
                top: *t,
                right: *h,
                bottom: *b,
                left: *h,
            }),
            [t, r, b, l] => Some(Sides {
                top: *t,
                right: *r,
                bottom: *b,
                left: *l,
            }),
            _ => None,
        }
    }

    /// Whether all four sides lie within `min..=max`.
    pub fn within(self, min: f32, max: f32) -> bool {
        [self.top, self.right, self.bottom, self.left]
            .into_iter()
            .all(|v| (min..=max).contains(&v))
    }

    /// Left plus right.
    pub fn horizontal(self) -> f32 {
        self.left + self.right
    }

    /// Top plus bottom.
    pub fn vertical(self) -> f32 {
        self.top + self.bottom
    }
}

/// Collected `<style>` declarations of a diagram, queried by element path,
/// tree depth (`:depth(n)` / `depth(n)`) and stereotype class (`.h1` /
/// `<<h1>>`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StyleSheet {
    declarations: Vec<Declaration>,
    depth: Option<usize>,
    class: Option<String>,
}

impl StyleSheet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_declarations(declarations: Vec<Declaration>) -> Self {
        Self {
            declarations,
            depth: None,
            class: None,
        }
    }

    /// Parses the body inside `<style> … </style>`.
    pub fn parse(body: &str) -> Result<Self, Declined> {
        let numbered: Vec<(usize, &str)> = body.lines().enumerate().collect();
        Ok(Self::from_declarations(sheet(&numbered)?))
    }

    /// Parses the `<style>` block opening at `lines[at]`.
    pub fn parse_block(lines: &[Line], at: usize) -> Result<(Self, usize), Declined> {
        let (decls, next) = block(lines, at)?;
        Ok((Self::from_declarations(decls), next))
    }

    /// Appends declarations from another `<style>` block in order.
    pub fn extend(&mut self, declarations: impl IntoIterator<Item = Declaration>) {
        self.declarations.extend(declarations);
    }

    pub fn is_empty(&self) -> bool {
        self.declarations.is_empty()
    }

    pub fn declarations(&self) -> &[Declaration] {
        &self.declarations
    }

    /// A view that also matches `:depth(depth)` and `depth(depth)` rules.
    #[must_use]
    pub fn at_depth(&self, depth: usize) -> Self {
        Self {
            declarations: self.declarations.clone(),
            depth: Some(depth),
            class: self.class.clone(),
        }
    }

    /// A view that also matches `.class` stereotype rules (`<<class>>`).
    #[must_use]
    pub fn with_class(&self, class: &str) -> Self {
        let clean = class
            .trim()
            .trim_start_matches("<<")
            .trim_end_matches(">>")
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase();
        Self {
            declarations: self.declarations.clone(),
            depth: self.depth,
            class: (!clean.is_empty()).then_some(clean),
        }
    }

    /// The last value of `prop` that reaches an element whose selector path
    /// is `element_names` (e.g. `&["document", "mindmapDiagram", "node"]`),
    /// honoring any active [`Self::at_depth`] and [`Self::with_class`] scope.
    pub fn get(&self, element_names: &[&str], prop: Prop) -> Option<&str> {
        self.declarations
            .iter()
            .rev()
            .find(|d| d.prop == prop && self.matches(d, element_names))
            .map(|d| d.written.value.as_str())
    }

    /// `Padding` on `element_names`, parsed as 1–4 numbers.
    pub fn padding(&self, element_names: &[&str]) -> Option<Sides> {
        self.get(element_names, Prop::Padding)
            .and_then(Sides::parse)
    }

    /// `Margin` on `element_names`, parsed as 1–4 numbers.
    pub fn margin(&self, element_names: &[&str]) -> Option<Sides> {
        self.get(element_names, Prop::Margin).and_then(Sides::parse)
    }

    /// `FontName` on `element_names`, unquoted.
    pub fn font_name(&self, element_names: &[&str]) -> Option<&str> {
        self.get(element_names, Prop::FontName)
            .map(|s| s.trim_matches(['"', '\'']).trim())
            .filter(|s| !s.is_empty())
    }

    /// The [`Family`] (`Sans`, `Mono`, `Serif`, `Inter`) that `FontName`
    /// selects on `element_names`.
    pub fn font_family(&self, element_names: &[&str]) -> Option<Family> {
        self.font_name(element_names).map(Family::of)
    }

    /// Registers `FontName` on `element_names` in `faces` (or falls back to
    /// its [`Family`] alone) to yield a [`Face`].
    pub fn font_face(&self, element_names: &[&str], faces: &mut Faces) -> Option<Face> {
        let name = self.font_name(element_names)?;
        Some(faces.face(name).unwrap_or(Face {
            family: Family::of(name),
            name: None,
        }))
    }

    fn matches(&self, d: &Declaration, element_names: &[&str]) -> bool {
        if d.unsupported.is_some() && d.only.is_empty() {
            return false;
        }
        let path_ok = d.names.iter().all(|n| {
            n == "root"
                || element_names
                    .iter()
                    .any(|elem| elem.eq_ignore_ascii_case(n))
        });
        if !path_ok {
            return false;
        }
        d.only.iter().all(|cond| {
            if let Some(c) = cond.strip_prefix("class=") {
                self.class.as_deref() == Some(c)
            } else if let Some(dep) = cond.strip_prefix("depth=") {
                dep.parse::<usize>().ok() == self.depth
            } else {
                false
            }
        })
    }
}
