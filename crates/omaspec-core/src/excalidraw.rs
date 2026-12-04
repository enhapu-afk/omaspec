//! Extracts an Omaspec `[look]` style from an Excalidraw file (`.excalidraw`).
//!
//! Excalidraw files are JSON objects with `appState.viewBackgroundColor` and
//! an `elements` array. Reading their most frequent canvas, fill, stroke,
//! text, note, roughness and font choices produces a [`Look`] that can be
//! written directly into `omaspec-project.toml` (`REQ-156`).

use omaspec_uml::{Color, parse_color as parse_uml_color};
use serde_json::Value;

use crate::project::{Look, LookPack};

/// What Omaspec extracted from an Excalidraw file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExcalidrawStyle {
    pub look: Look,
    /// Non-deleted elements inspected in the file.
    pub elements: usize,
}

/// Reads an `.excalidraw` JSON document and turns its visual style into an
/// Omaspec [`Look`].
pub fn parse(source: &str) -> Result<ExcalidrawStyle, String> {
    let root: Value =
        serde_json::from_str(source).map_err(|err| format!("not valid JSON: {err}"))?;
    let Some(obj) = root.as_object() else {
        return Err("not an Excalidraw file: expected a JSON object".into());
    };
    let is_typed = obj
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|t| t.eq_ignore_ascii_case("excalidraw"));
    let elements_val = obj.get("elements").and_then(Value::as_array);
    if !is_typed && elements_val.is_none() {
        return Err(
            "not an Excalidraw file: expected \"type\": \"excalidraw\" or an \"elements\" array"
                .into(),
        );
    }

    let background = obj
        .get("appState")
        .and_then(|s| s.get("viewBackgroundColor"))
        .and_then(Value::as_str)
        .and_then(parse_color)
        .unwrap_or(Color::WHITE);
    let dark = background.is_dark();

    let mut count = 0usize;
    let mut shape_fills = Tally::default();
    let mut primary_strokes = Tally::default();
    let mut text_strokes = Tally::default();
    let mut muted_strokes = Tally::default();
    let mut all_colors = Tally::default();
    let mut fonts = Tally::default();
    let mut rough_shapes = 0usize;
    let mut clean_shapes = 0usize;

    if let Some(elements) = elements_val {
        for el in elements {
            if el.get("isDeleted").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let Some(kind) = el.get("type").and_then(Value::as_str) else {
                continue;
            };
            count += 1;

            let stroke = el
                .get("strokeColor")
                .and_then(Value::as_str)
                .and_then(parse_color);
            let fill = el
                .get("backgroundColor")
                .and_then(Value::as_str)
                .and_then(parse_color);
            let dashed = matches!(
                el.get("strokeStyle").and_then(Value::as_str),
                Some("dashed" | "dotted")
            );

            if let Some(c) = stroke {
                all_colors.add(c);
            }
            if let Some(c) = fill {
                all_colors.add(c);
            }

            match kind {
                "rectangle" | "ellipse" | "diamond" => {
                    if let Some(c) = fill {
                        shape_fills.add(c);
                    }
                    if let Some(c) = stroke {
                        if dashed {
                            muted_strokes.add(c);
                        } else {
                            primary_strokes.add(c);
                        }
                    }
                    count_roughness(el, &mut rough_shapes, &mut clean_shapes);
                }
                "frame" | "magicframe" => {
                    if let Some(c) = fill {
                        shape_fills.add(c);
                    }
                    if let Some(c) = stroke {
                        muted_strokes.add(c);
                    }
                }
                "arrow" | "line" | "freedraw" => {
                    if let Some(c) = stroke {
                        if dashed {
                            muted_strokes.add(c);
                        } else {
                            primary_strokes.add(c);
                        }
                    }
                    count_roughness(el, &mut rough_shapes, &mut clean_shapes);
                }
                "text" => {
                    if let Some(c) = stroke {
                        text_strokes.add(c);
                    }
                    if let Some(family) = el.get("fontFamily").and_then(Value::as_u64) {
                        fonts.add(family);
                    }
                }
                _ => {}
            }
        }
    }

    // Excalidraw defaults to sketchy lines (`roughness >= 1`); only when
    // elements explicitly all use `roughness: 0` (Architect mode) does it
    // switch to the crisp light/dark pack.
    let pack = if clean_shapes > 0 && rough_shapes == 0 {
        if dark {
            LookPack::Dark
        } else {
            LookPack::Light
        }
    } else {
        LookPack::Sketch
    };

    let ink = if dark {
        Color::hex(0xE9ECEF)
    } else {
        Color::hex(0x1E1E1E)
    };
    let accent = primary_strokes
        .top_where(|c| *c != background)
        .or_else(|| text_strokes.top_where(|c| *c != background))
        .unwrap_or(ink);
    let text = text_strokes
        .top_where(|c| *c != background)
        .unwrap_or_else(|| accent.legible_on(background, ink, 4.5));
    let surface = shape_fills
        .top_where(|c| *c != background)
        .unwrap_or_else(|| {
            if dark {
                background.mix(Color::WHITE, 0.08)
            } else {
                background.mix(accent, 0.06)
            }
        });
    let muted = muted_strokes
        .top_where(|c| *c != background && *c != accent)
        .or_else(|| primary_strokes.top_where(|c| *c != background && *c != accent))
        .unwrap_or_else(|| text.mix(background, 0.45));
    let note = shape_fills
        .top_where(|c| *c != surface && *c != background && is_warm(*c))
        .or_else(|| shape_fills.top_where(|c| *c != surface && *c != background))
        .unwrap_or_else(|| {
            if dark {
                surface.mix(Color::hex(0xF59F00), 0.25)
            } else {
                Color::hex(0xFFF3BF)
            }
        });
    let destroy = all_colors
        .top_where(|c| *c != background && is_red(*c))
        .unwrap_or_else(|| {
            if dark {
                Color::hex(0xFF6B6B)
            } else {
                Color::hex(0xE03131)
            }
        });

    let font = fonts.top().and_then(|family| map_font(family, pack));

    let colors = vec![
        ("background".into(), hex(background)),
        ("surface".into(), hex(surface)),
        ("text".into(), hex(text)),
        ("accent".into(), hex(accent)),
        ("muted".into(), hex(muted)),
        ("note".into(), hex(note)),
        ("destroy".into(), hex(destroy)),
    ];

    Ok(ExcalidrawStyle {
        look: Look { pack, colors, font },
        elements: count,
    })
}

/// Formats `look` as a `[look]` TOML block ready for `omaspec-project.toml`.
pub fn format_look_toml(look: &Look) -> String {
    let mut out = format!("[look]\npack = \"{}\"\n", look.pack.name());
    for (name, color) in &look.colors {
        out.push_str(&format!("{name} = \"{color}\"\n"));
    }
    if let Some(font) = &look.font {
        out.push_str(&format!("font = \"{font}\"\n"));
    }
    out
}

fn count_roughness(el: &Value, rough: &mut usize, clean: &mut usize) {
    match el.get("roughness").and_then(Value::as_f64) {
        Some(r) if r <= 0.0 => *clean += 1,
        Some(_) => *rough += 1,
        None => {}
    }
}

/// Maps Excalidraw's numeric `fontFamily` IDs onto Omaspec font names.
/// Handwritten families (Virgil=1, Comic Shanns=4, Excalifont=5, Lilita=9)
/// return `None` in sketch mode so Omaspec uses its bundled handwriting font.
fn map_font(family: u64, pack: LookPack) -> Option<String> {
    match family {
        1 | 4 | 5 | 9 if pack == LookPack::Sketch => None,
        2 | 6 | 7 => Some("sans-serif".into()),
        3 | 8 | 10 => Some("monospace".into()),
        _ => None,
    }
}

/// Parses an Excalidraw CSS color string, rejecting `transparent`/`none` and
/// fully transparent alpha hex codes (`#rrggbb00`, `#rgba`).
fn parse_color(raw: &str) -> Option<Color> {
    let s = raw.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("transparent") || s.eq_ignore_ascii_case("none") {
        return None;
    }
    if let Some(digits) = s.strip_prefix('#') {
        if digits.len() == 8 && digits.chars().all(|c| c.is_ascii_hexdigit()) {
            let alpha = u8::from_str_radix(&digits[6..8], 16).ok()?;
            if alpha == 0 {
                return None;
            }
            return parse_uml_color(&format!("#{}", &digits[..6]))
                .ok()
                .flatten();
        }
        if digits.len() == 4 && digits.chars().all(|c| c.is_ascii_hexdigit()) {
            let alpha = u8::from_str_radix(&digits[3..4], 16).ok()?;
            if alpha == 0 {
                return None;
            }
            return parse_uml_color(&format!("#{}", &digits[..3]))
                .ok()
                .flatten();
        }
    }
    parse_uml_color(s).ok().flatten()
}

fn hex(c: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

/// Whether `c` is a warm yellow/amber fill (typical Excalidraw sticky note).
fn is_warm(c: Color) -> bool {
    let (r, g, b) = (i16::from(c.0), i16::from(c.1), i16::from(c.2));
    r >= 170 && g >= 130 && r - b >= 35 && g - b >= 20
}

/// Whether `c` is clearly reddish (and not amber/orange), suitable for
/// destroy/alert marks.
fn is_red(c: Color) -> bool {
    let (r, g, b) = (i16::from(c.0), i16::from(c.1), i16::from(c.2));
    r >= 160 && g * 2 <= r && r - g >= 70 && r - b >= 60
}

/// Frequency counter with deterministic first-seen tie-breaking.
struct Tally<T> {
    items: Vec<(T, usize)>,
}

impl<T> Default for Tally<T> {
    fn default() -> Self {
        Self { items: Vec::new() }
    }
}

impl<T: Copy + PartialEq> Tally<T> {
    fn add(&mut self, value: T) {
        if let Some((_, n)) = self.items.iter_mut().find(|(v, _)| *v == value) {
            *n += 1;
        } else {
            self.items.push((value, 1));
        }
    }

    fn top(&self) -> Option<T> {
        self.top_where(|_| true)
    }

    fn top_where(&self, pred: impl Fn(&T) -> bool) -> Option<T> {
        let mut best: Option<(T, usize)> = None;
        for &(value, n) in &self.items {
            if !pred(&value) {
                continue;
            }
            if best.is_none_or(|(_, best_n)| n > best_n) {
                best = Some((value, n));
            }
        }
        best.map(|(v, _)| v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Project;

    #[test]
    fn extracts_sketch_style_and_roundtrips_through_project_toml() {
        let sample = r##"{
            "type": "excalidraw",
            "version": 2,
            "appState": { "viewBackgroundColor": "#fffdf6" },
            "elements": [
                { "type": "rectangle", "strokeColor": "#1971c2", "backgroundColor": "#a5d8ff", "roughness": 1 },
                { "type": "rectangle", "strokeColor": "#1971c2", "backgroundColor": "#a5d8ff", "roughness": 1 },
                { "type": "rectangle", "strokeColor": "#f08c00", "backgroundColor": "#ffec99", "roughness": 1 },
                { "type": "arrow", "strokeColor": "#1971c2", "backgroundColor": "transparent", "roughness": 1 },
                { "type": "line", "strokeColor": "#868e96", "strokeStyle": "dashed", "roughness": 1 },
                { "type": "arrow", "strokeColor": "#e03131", "backgroundColor": "transparent", "roughness": 1 },
                { "type": "text", "strokeColor": "#1e1e1e", "fontFamily": 5 },
                { "type": "rectangle", "isDeleted": true, "strokeColor": "#00ff00", "backgroundColor": "#00ff00", "roughness": 0 }
            ]
        }"##;
        let style = parse(sample).unwrap();
        assert_eq!(style.elements, 7);
        assert_eq!(style.look.pack, LookPack::Sketch);
        assert_eq!(
            style.look.font, None,
            "handwritten Excalifont uses Omaspec's sketch font"
        );
        let color = |k: &str| {
            style
                .look
                .colors
                .iter()
                .find(|(name, _)| name == k)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(color("background"), Some("#fffdf6"));
        assert_eq!(color("surface"), Some("#a5d8ff"));
        assert_eq!(color("text"), Some("#1e1e1e"));
        assert_eq!(color("accent"), Some("#1971c2"));
        assert_eq!(color("muted"), Some("#868e96"));
        assert_eq!(color("note"), Some("#ffec99"));
        assert_eq!(color("destroy"), Some("#e03131"));

        let toml = format_look_toml(&style.look);
        let parsed = Project::parse(&toml).expect("valid omaspec-project.toml [look]");
        assert_eq!(parsed.look, Some(style.look));
    }

    #[test]
    fn clean_architect_elements_choose_light_or_dark_pack_and_font() {
        let sample = r##"{
            "type": "excalidraw",
            "version": 2,
            "appState": { "viewBackgroundColor": "#121212" },
            "elements": [
                { "type": "rectangle", "strokeColor": "#74c0fc", "backgroundColor": "#1e293b", "roughness": 0 },
                { "type": "text", "strokeColor": "#f8fafc", "fontFamily": 3 }
            ]
        }"##;
        let style = parse(sample).unwrap();
        assert_eq!(style.look.pack, LookPack::Dark);
        assert_eq!(style.look.font.as_deref(), Some("monospace"));
        let parsed = Project::parse(&format_look_toml(&style.look)).unwrap();
        assert_eq!(parsed.look, Some(style.look));
    }

    #[test]
    fn rejects_non_excalidraw_json() {
        assert!(parse("{}").is_err());
        assert!(parse("not json").is_err());
    }
}
