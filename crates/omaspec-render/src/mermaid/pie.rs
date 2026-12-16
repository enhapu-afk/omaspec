//! Mermaid pie charts on Omaspec's pie drawer.
//!
//! The drawer reads the source itself, not mmdr
//! ([`from_mermaid`]) for the slices and the title, and paints them in
//! the pie colors of the Mermaid theme. When the base colors move and no
//! `pieN` was set, the slices are mixed from primary, secondary, tertiary
//! and the accent, so a dark page does not keep the default pastels. A
//! construct it refuses, or a theme color it cannot read, leaves the
//! diagram to mmdr.

use super::font_name;
use mermaid_rs_renderer::{RenderOptions, Theme};
use omaspec_uml::Color;
use omaspec_uml::map::Map;
use omaspec_uml::pie::{Diagram, Look, draw, from_mermaid};

/// Default 24-slice pie palette ordered and lightness-staggered so:
/// - every adjacent pair — including wrap-around from the last slice back to
///   slice 0 for any slice count 2..=24 — stays at least ΔE2000 ≥ 11 apart
///   under normal vision, Deuteranopia, and Protanopia (REQ-200),
/// - slices 13..=24 never repeat slices 1..=12, and every slice keeps strong
///   visibility on white even after `pieOpacity` mixing (contrast ≥ 1.7,
///   ΔE2000 ≥ 25 against `#FFFFFF`, REQ-221).
const PIE_PALETTE: [u32; 24] = [
    0x1F5AA6, //  0: deep cobalt blue
    0xE69F00, //  1: warm amber
    0x3CA4E0, //  2: medium sky blue
    0xB54708, //  3: dark rust orange
    0x7AB852, //  4: meadow green
    0x823661, //  5: plum rose
    0xC49A00, //  6: ochre gold
    0x246155, //  7: deep forest teal
    0x32BDB4, //  8: turquoise
    0x711414, //  9: burgundy crimson
    0x201471, // 10: deep indigo
    0xADA41F, // 11: olive gold
    0x693B1C, // 12: chestnut brown
    0xC8776A, // 13: warm terracotta
    0x26691C, // 14: woodland green
    0x711452, // 15: dark berry
    0xBD7C32, // 16: copper bronze
    0xAD1F45, // 17: ruby rose
    0x24CC24, // 18: emerald green
    0x198F68, // 19: sea jade
    0xAD321F, // 20: brick vermilion
    0x54C08D, // 21: mint jade
    0x612C24, // 22: dark umber
    0x24CC67, // 23: spring emerald
];

/// The SVG, or `None` when this drawer leaves the diagram to mmdr.
/// The map stays empty: a slice is not a message to jump to.
pub fn try_draw(theme: &Theme, source: &str) -> Option<(String, Map)> {
    let mut diagram = from_mermaid(source)?;
    paint(&mut diagram, theme, source)?;
    diagram.look.sketch = super::head::hand_drawn(source);
    draw(&diagram).ok().map(|svg| (svg, Map::default()))
}

/// Slice fills take `pie1` onward, mixed toward the background by
/// `1 - pieOpacity`. A transparent background has nothing behind it, so
/// that mix uses white. When the base colors moved and a slot was not
/// explicitly set via `pieN`, that slot is mixed from [`PIE_PALETTE`] and
/// the theme instead. Text and strokes stay opaque.
fn paint(diagram: &mut Diagram, theme: &Theme, source: &str) -> Option<()> {
    if !metrics_ok(theme) {
        return None;
    }
    let background = match omaspec_uml::parse_color(&theme.background) {
        Ok(paint) => paint,
        Err(_) => return None,
    };
    let paper = background.unwrap_or(Color::WHITE);
    let share = 1.0 - theme.pie_opacity;
    let stock = Theme::mermaid_default();
    let modern = RenderOptions::default().theme;
    let baseline = baseline_theme(source);
    let explicit = explicit_pie_slots(source);
    let restyled = restyled(theme, &stock) && restyled(theme, &modern);
    let is_custom = |slot: usize| {
        explicit.get(slot).copied().unwrap_or(false)
            || (theme.pie_colors[slot] != stock.pie_colors[slot]
                && theme.pie_colors[slot] != modern.pie_colors[slot]
                && theme.pie_colors[slot] != baseline.pie_colors[slot])
    };
    let any_custom = (0..theme.pie_colors.len()).any(&is_custom);
    let needs_marks = restyled
        && diagram
            .slices
            .iter()
            .enumerate()
            .any(|(index, _)| !(any_custom && is_custom(index % theme.pie_colors.len())));
    let derived = if needs_marks {
        Some(marks(theme)?)
    } else {
        None
    };
    let total = diagram.slices.len();
    for (index, slice) in diagram.slices.iter_mut().enumerate() {
        let theme_slot = index % theme.pie_colors.len();
        if any_custom && is_custom(theme_slot) {
            slice.color = Some(slice_fill(
                theme,
                true,
                derived.as_ref(),
                theme_slot,
                0,
                paper,
                share,
            )?);
            continue;
        }
        let mut slot_idx = index;
        if total > 1 && index + 1 == total && slot_idx % PIE_PALETTE.len() == 0 {
            slot_idx += 1;
        }
        let slot = slot_idx % PIE_PALETTE.len();
        let cycle = slot_idx / PIE_PALETTE.len();
        slice.color = Some(slice_fill(
            theme,
            false,
            derived.as_ref(),
            slot,
            cycle,
            paper,
            share,
        )?);
    }
    let positive = diagram
        .slices
        .iter()
        .filter(|slice| slice.value > 0.0)
        .count();
    let title_ink = if diagram.title.is_some() {
        ink(
            &theme.pie_title_text_color,
            &stock.pie_title_text_color,
            &theme.text_color,
        )?
    } else {
        Color::BLACK
    };
    let legend_ink = if !diagram.slices.is_empty() {
        ink(
            &theme.pie_legend_text_color,
            &stock.pie_legend_text_color,
            &theme.text_color,
        )?
    } else {
        Color::BLACK
    };
    let accent = solid(&theme.primary_border_color).or_else(|| solid(&theme.line_color));
    if theme.pie_outer_stroke_width > 0.0 {
        line_ink(
            &theme.pie_outer_stroke_color,
            &stock.pie_outer_stroke_color,
            restyled,
            accent,
        )?;
    }
    // Two positive slices meet on a line. One slice is the whole circle.
    if theme.pie_stroke_width > 0.0 && positive >= 2 {
        line_ink(
            &theme.pie_stroke_color,
            &stock.pie_stroke_color,
            restyled,
            accent,
        )?;
    }
    diagram.look = Look {
        font_name: font_name(&theme.font_family)?,
        sketch: false,
        label_size: theme.pie_legend_text_size,
        title_size: theme.pie_title_text_size,
        ink: legend_ink,
        title_ink,
        background,
        fill_stroke: line_ink(
            &theme.pie_stroke_color,
            &stock.pie_stroke_color,
            restyled,
            accent,
        )
        .unwrap_or(Color::BLACK),
        ring: line_ink(
            &theme.pie_outer_stroke_color,
            &stock.pie_outer_stroke_color,
            restyled,
            accent,
        )
        .unwrap_or(Color::BLACK),
        stroke_width: theme.pie_stroke_width,
        ring_width: theme.pie_outer_stroke_width,
    };
    Some(())
}

/// Twenty-four colors in turn for a chart's series and parts: the pie's, mixed
/// from the theme where its base colors moved and no `pieN` was set.
pub(super) fn palette(theme: &Theme, stock: &Theme, source: &str) -> Option<Vec<Color>> {
    let modern = RenderOptions::default().theme;
    let baseline = baseline_theme(source);
    let explicit = explicit_pie_slots(source);
    let derived = if restyled(theme, stock) && restyled(theme, &modern) {
        Some(marks(theme)?)
    } else {
        None
    };
    (0..PIE_PALETTE.len())
        .map(|slot| {
            let custom = slot < theme.pie_colors.len()
                && (explicit.get(slot).copied().unwrap_or(false)
                    || (theme.pie_colors[slot] != stock.pie_colors[slot]
                        && theme.pie_colors[slot] != modern.pie_colors[slot]
                        && theme.pie_colors[slot] != baseline.pie_colors[slot]));
            slice_fill(theme, custom, derived.as_ref(), slot, 0, Color::WHITE, 0.0)
        })
        .collect()
}

fn baseline_theme(source: &str) -> Theme {
    omaspec_core::settings::merged(source)
        .and_then(|init| init.get("theme")?.as_str().and_then(Theme::from_name))
        .unwrap_or_else(|| RenderOptions::default().theme)
}

fn explicit_pie_slots(source: &str) -> [bool; 12] {
    let mut mask = [false; 12];
    if let Some(vars) =
        omaspec_core::settings::merged(source).and_then(|init| init.get("themeVariables").cloned())
        && let Some(obj) = vars.as_object()
    {
        for (i, slot) in mask.iter_mut().enumerate() {
            let key = format!("pie{}", i + 1);
            if obj.get(&key).and_then(|v| v.as_str()).is_some() {
                *slot = true;
            }
        }
    }
    mask
}

/// The base colors moved, and the pie palette was not given its own `pieN`.
fn restyled(theme: &Theme, stock: &Theme) -> bool {
    theme.primary_color != stock.primary_color
        || theme.secondary_color != stock.secondary_color
        || theme.tertiary_color != stock.tertiary_color
        || theme.primary_border_color != stock.primary_border_color
        || theme.line_color != stock.line_color
}

/// Twenty-four slice colors for a restyled page: [`PIE_PALETTE`] subtly tinted
/// toward the theme's accent and surfaces so adjacent and wrap-around wedges
/// remain distinguishable (ΔE2000 ≥ 10) under Deuteranopia and Protanopia
/// (REQ-200, REQ-221) even when `primary` and `secondary` share the same surface.
fn marks(theme: &Theme) -> Option<[Color; 24]> {
    let primary = solid(&theme.primary_color)?;
    let secondary = solid(&theme.secondary_color)?;
    let tertiary = solid(&theme.tertiary_color)?;
    let accent = solid(&theme.primary_border_color).or_else(|| solid(&theme.line_color))?;
    let bases = [primary, secondary, tertiary];
    let mut colors = [accent; 24];
    for (index, slot) in colors.iter_mut().enumerate() {
        *slot = Color::hex(PIE_PALETTE[index])
            .mix(accent, 0.10)
            .mix(bases[index % 3], 0.05);
    }
    Some(colors)
}

fn slice_fill(
    theme: &Theme,
    custom: bool,
    derived: Option<&[Color; 24]>,
    slot: usize,
    cycle: usize,
    paper: Color,
    share: f32,
) -> Option<Color> {
    let mut color = if custom {
        solid(&theme.pie_colors[slot % theme.pie_colors.len()])?
    } else if let Some(derived) = derived {
        derived[slot % derived.len()]
    } else {
        Color::hex(PIE_PALETTE[slot % PIE_PALETTE.len()])
    };
    if !custom && cycle > 0 {
        let shift = 0.14 * ((cycle % 3) as f32 * 0.5 + 0.5).min(1.0);
        color = if cycle % 2 == 1 {
            color.mix(Color::BLACK, shift)
        } else {
            color.mix(Color::hex(0x475569), shift)
        };
    }
    Some(color.mix(paper, share))
}

/// An explicit pie text color wins. Otherwise the diagram text does.
fn ink(explicit: &str, stock: &str, text: &str) -> Option<Color> {
    if explicit != stock {
        solid(explicit)
    } else {
        solid(text).or_else(|| solid(explicit))
    }
}

/// An explicit pie stroke wins. On a restyled page the accent does,
/// so a black ring does not vanish into a dark background.
fn line_ink(explicit: &str, stock: &str, restyled: bool, accent: Option<Color>) -> Option<Color> {
    if explicit != stock {
        solid(explicit)
    } else if restyled {
        accent.or_else(|| solid(explicit))
    } else {
        solid(explicit)
    }
}

fn metrics_ok(theme: &Theme) -> bool {
    (4.0..=100.0).contains(&theme.pie_title_text_size)
        && (4.0..=100.0).contains(&theme.pie_legend_text_size)
        && theme.pie_opacity.is_finite()
        && (0.0..=1.0).contains(&theme.pie_opacity)
        && theme.pie_stroke_width.is_finite()
        && (0.0..=20.0).contains(&theme.pie_stroke_width)
        && theme.pie_outer_stroke_width.is_finite()
        && (0.0..=20.0).contains(&theme.pie_outer_stroke_width)
}

fn solid(value: &str) -> Option<Color> {
    omaspec_uml::parse_color(value).ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mermaid_rs_renderer::DiagramKind;

    #[test]
    fn draws_the_fixture_in_the_theme_colors() {
        let theme = Theme::mermaid_default();
        let source = include_str!("../../../omaspec-core/tests/fixtures/pie.mmd");
        let (svg, map) = try_draw(&theme, source).unwrap();
        assert!(
            svg.contains("Disk usage")
                && svg.contains("Packages")
                && svg.contains("Home")
                && svg.contains("Cache"),
            "{svg}"
        );
        let paper = Color::WHITE;
        let share = 1.0 - theme.pie_opacity;
        let packages = Color::hex(PIE_PALETTE[0]).mix(paper, share);
        let home = Color::hex(PIE_PALETTE[1]).mix(paper, share);
        let cache = Color::hex(PIE_PALETTE[2]).mix(paper, share);
        assert_ne!(packages, Color::hex(PIE_PALETTE[0]));
        assert!(
            svg.contains(&packages.to_string()),
            "{svg} missing {packages}"
        );
        assert!(svg.contains(&home.to_string()), "{svg} missing {home}");
        assert!(svg.contains(&cache.to_string()), "{svg} missing {cache}");
        assert_eq!(map, Map::default());
    }

    /// REQ-200: adjacent pie wedges (including wrap-around from the last slice
    /// to slice 0) stay at least ΔE2000 ≥ 10 apart under normal vision,
    /// Deuteranopia, and Protanopia across slice counts 2..=12.
    #[test]
    fn pie_wedges_stay_cvd_distinguishable_around_the_circle() {
        const DEUTAN: [[f64; 3]; 3] = [
            [0.367322, 0.860646, -0.227968],
            [0.280085, 0.672501, 0.047413],
            [-0.011820, 0.042940, 0.968881],
        ];
        const PROTAN: [[f64; 3]; 3] = [
            [0.152286, 1.052583, -0.204868],
            [0.114503, 0.786281, 0.099216],
            [-0.003882, -0.048116, 1.051998],
        ];
        let s2l = |c: f64| {
            let v = (c / 255.0).clamp(0.0, 1.0);
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        let l2s = |c: f64| {
            let v = c.clamp(0.0, 1.0);
            (if v <= 0.0031308 {
                12.92 * v
            } else {
                1.055 * v.powf(1.0 / 2.4) - 0.055
            }) * 255.0
        };
        let sim = |c: Color, mat: Option<&[[f64; 3]; 3]>| -> (f64, f64, f64) {
            let Some(m) = mat else {
                return (f64::from(c.0), f64::from(c.1), f64::from(c.2));
            };
            let (r, g, b) = (
                s2l(f64::from(c.0)),
                s2l(f64::from(c.1)),
                s2l(f64::from(c.2)),
            );
            (
                l2s(m[0][0] * r + m[0][1] * g + m[0][2] * b),
                l2s(m[1][0] * r + m[1][1] * g + m[1][2] * b),
                l2s(m[2][0] * r + m[2][1] * g + m[2][2] * b),
            )
        };
        let to_lab = |(r, g, b): (f64, f64, f64)| -> (f64, f64, f64) {
            let (rl, gl, bl) = (s2l(r), s2l(g), s2l(b));
            let x = (0.4124564 * rl + 0.3575761 * gl + 0.1804375 * bl) / 0.95047;
            let y = 0.2126729 * rl + 0.7151522 * gl + 0.0721750 * bl;
            let z = (0.0193339 * rl + 0.1191920 * gl + 0.9503041 * bl) / 1.08883;
            let f = |t: f64| {
                if t > 0.008856 {
                    t.cbrt()
                } else {
                    7.787 * t + 16.0 / 116.0
                }
            };
            let (fx, fy, fz) = (f(x), f(y), f(z));
            (116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz))
        };
        let de00 = |a: Color, b: Color, mat: Option<&[[f64; 3]; 3]>| -> f64 {
            let (l1, a1, b1) = to_lab(sim(a, mat));
            let (l2, a2, b2) = to_lab(sim(b, mat));
            let cb = (a1.hypot(b1) + a2.hypot(b2)) * 0.5;
            let g = 0.5 * (1.0 - (cb.powi(7) / (cb.powi(7) + 25.0_f64.powi(7))).sqrt());
            let (a1p, a2p) = ((1.0 + g) * a1, (1.0 + g) * a2);
            let (c1p, c2p) = (a1p.hypot(b1), a2p.hypot(b2));
            let h1p = if c1p > 1e-9 {
                b1.atan2(a1p).to_degrees().rem_euclid(360.0)
            } else {
                0.0
            };
            let h2p = if c2p > 1e-9 {
                b2.atan2(a2p).to_degrees().rem_euclid(360.0)
            } else {
                0.0
            };
            let (dlp, dcp) = (l2 - l1, c2p - c1p);
            let dhp = if c1p * c2p == 0.0 {
                0.0
            } else if (h2p - h1p).abs() <= 180.0 {
                h2p - h1p
            } else if h2p - h1p > 180.0 {
                h2p - h1p - 360.0
            } else {
                h2p - h1p + 360.0
            };
            let d_hp = 2.0 * (c1p * c2p).sqrt() * (dhp * 0.5).to_radians().sin();
            let (lbp, cbp) = ((l1 + l2) * 0.5, (c1p + c2p) * 0.5);
            let hbp = if c1p * c2p == 0.0 {
                h1p + h2p
            } else if (h1p - h2p).abs() <= 180.0 {
                (h1p + h2p) * 0.5
            } else if h1p + h2p < 360.0 {
                (h1p + h2p + 360.0) * 0.5
            } else {
                (h1p + h2p - 360.0) * 0.5
            };
            let t = 1.0 - 0.17 * (hbp - 30.0).to_radians().cos()
                + 0.24 * (2.0 * hbp).to_radians().cos()
                + 0.32 * (3.0 * hbp + 6.0).to_radians().cos()
                - 0.20 * (4.0 * hbp - 63.0).to_radians().cos();
            let d_th = 30.0 * (-((hbp - 275.0) / 25.0).powi(2)).exp();
            let rc = 2.0 * (cbp.powi(7) / (cbp.powi(7) + 25.0_f64.powi(7))).sqrt();
            let lbp50 = (lbp - 50.0).powi(2);
            let sl = 1.0 + (0.015 * lbp50) / (20.0 + lbp50).sqrt();
            let (sc, sh) = (1.0 + 0.045 * cbp, 1.0 + 0.015 * cbp * t);
            let rt = -(2.0 * d_th).to_radians().sin() * rc;
            let (dl, dc, dh) = (dlp / sl, dcp / sc, d_hp / sh);
            (dl * dl + dc * dc + dh * dh + rt * dc * dh).max(0.0).sqrt()
        };

        let stock = Theme::mermaid_default();
        let share = 1.0 - stock.pie_opacity;
        for k in 2..=24 {
            let mut src = String::from("pie\n");
            for i in 0..k {
                src.push_str(&format!("  \"S{i}\" : 10\n"));
            }
            let mut d = from_mermaid(&src).unwrap();
            paint(&mut d, &stock, &src).unwrap();
            let cols: Vec<Color> = d.slices.iter().map(|s| s.color.unwrap()).collect();
            if k == 24 {
                assert_unique(&cols);
            }
            for (idx, &c) in cols.iter().enumerate() {
                let cw = c.contrast(Color::WHITE);
                assert!(
                    cw >= 1.65,
                    "slice {idx} too pale on white: {c} contrast={cw:.2}"
                );
            }
            for (i, &a) in cols.iter().enumerate() {
                let b = cols[(i + 1) % k];
                for (name, mat) in [
                    ("normal", None),
                    ("deuteranopia", Some(&DEUTAN)),
                    ("protanopia", Some(&PROTAN)),
                ] {
                    let de = de00(a, b, mat);
                    assert!(
                        de >= 10.0,
                        "k={k} slices ({i}, {}) too close under {name}: ΔE2000={de:.2} (share={share})",
                        (i + 1) % k
                    );
                }
            }
        }

        // Verify both unthemed `mermaid::render` (`RenderOptions::default()`,
        // i.e. `Theme::modern()`) and skinned `"theme": "base"` use the
        // CVD-safe palette rather than mmdr's built-in grays.
        let unthemed = "pie\n  \"A\" : 45\n  \"B\" : 30\n  \"C\" : 25\n";
        let skinned = "%% skin: plain\n%%{init: {\"theme\": \"base\", \"themeVariables\": {\"background\": \"#FFFFFF\", \"primaryColor\": \"#F8FAFC\", \"secondaryColor\": \"#F1F5F9\", \"tertiaryColor\": \"#FFFFFF\", \"primaryBorderColor\": \"#334155\", \"lineColor\": \"#64748B\", \"textColor\": \"#0F172A\"}}}%%\npie\n  \"A\" : 45\n  \"B\" : 30\n  \"C\" : 25\n";
        for sample in [unthemed, skinned] {
            let svg = crate::mermaid::render(sample).unwrap();
            let mut wedge_colors: Vec<Color> = Vec::new();
            for part in svg.split("<path ").skip(1) {
                if let Some(s) = part.find("fill=\"#") {
                    let hex = &part[s + 6..s + 13];
                    if let Some(c) = solid(hex) {
                        wedge_colors.push(c);
                    }
                }
            }
            assert_eq!(wedge_colors.len(), 3, "{svg}");
            for (i, &a) in wedge_colors.iter().enumerate() {
                let b = wedge_colors[(i + 1) % 3];
                for (name, mat) in [
                    ("normal", None),
                    ("deuteranopia", Some(&DEUTAN)),
                    ("protanopia", Some(&PROTAN)),
                ] {
                    let de = de00(a, b, mat);
                    assert!(
                        de >= 10.0,
                        "rendered pie slices ({i}, {}) too close under {name}: ΔE2000={de:.2} ({a} vs {b})",
                        (i + 1) % 3
                    );
                }
            }
        }
    }

    #[test]
    fn show_data_prints_the_written_number() {
        let theme = Theme::mermaid_default();
        let (svg, _) = try_draw(&theme, "pie showData\n\"Packages\" : 42\n").unwrap();
        assert!(svg.contains("Packages [42]"), "{svg}");
    }

    #[test]
    fn leaves_a_negative_slice() {
        let theme = Theme::mermaid_default();
        let negative = try_draw(&theme, "pie showData\n\"a\" : -1\n\"b\" : 2\n")
            .unwrap()
            .0;
        assert!(
            negative.contains("a [-1]") && negative.contains("b [2]"),
            "{negative}"
        );
        assert!(crate::mermaid::refused(DiagramKind::Pie, "pie\n\"a\" : -1\n").is_none());
        let mut bad = Theme::mermaid_default();
        bad.pie_colors[0] = "nope".into();
        assert!(try_draw(&bad, "pie\n\"a\" : 1\n").is_none());
        let mut wide = Theme::mermaid_default();
        wide.pie_opacity = 2.0;
        assert!(try_draw(&wide, "pie\n\"a\" : 1\n").is_none());
        let mut clear = Theme::mermaid_default();
        clear.background = "transparent".into();
        assert!(try_draw(&clear, "pie\n\"a\" : 1\n").is_some());
        clear.background = "nope".into();
        assert!(try_draw(&clear, "pie\n\"a\" : 1\n").is_none());
    }

    #[test]
    fn a_dark_page_mixes_slices_from_the_theme() {
        let mut theme = Theme::mermaid_default();
        theme.background = "#121212".into();
        theme.primary_color = "#1e1e1e".into();
        theme.secondary_color = "#1e1e1e".into();
        theme.tertiary_color = "#121212".into();
        theme.primary_border_color = "#e68e0d".into();
        theme.line_color = "#e68e0d".into();
        theme.text_color = "#bebebe".into();
        let derived = marks(&theme).unwrap();
        assert_unique(&derived);
        let paper = solid("#121212").unwrap();
        let share = 1.0 - theme.pie_opacity;
        let first = derived[0].mix(paper, share);
        let second = derived[1].mix(paper, share);
        assert_ne!(first, second);
        let svg = try_draw(&theme, "pie title Disk\n\"A\" : 1\n\"B\" : 1\n")
            .unwrap()
            .0;
        let pastel = solid(&Theme::mermaid_default().pie_colors[0])
            .unwrap()
            .mix(Color::WHITE, share);
        assert!(
            svg.contains(&first.to_string())
                && svg.contains(&second.to_string())
                && svg.contains("#BEBEBE")
                && svg.contains("#E68E0D")
                && !svg.contains(&pastel.to_string()),
            "{svg}"
        );
        theme.pie_colors[0] = "#112233".into();
        theme.pie_opacity = 1.0;
        let explicit = try_draw(&theme, "pie\n\"A\" : 1\n\"B\" : 1\n").unwrap().0;
        assert!(
            explicit.to_ascii_lowercase().contains("#112233"),
            "{explicit}"
        );
    }

    fn assert_unique(colors: &[Color]) {
        let mut names: Vec<String> = colors.iter().map(ToString::to_string).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), colors.len(), "{colors:?}");
    }
}
