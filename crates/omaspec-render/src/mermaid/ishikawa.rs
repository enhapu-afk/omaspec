//! Mermaid's Ishikawa (fishbone) diagrams on Omaspec's native drawer
//! (`omaspec_uml::ishikawa`, REQ-246), a kind mmdr does not read.
//!
//! Colors follow the active Mermaid theme with WCAG AA text contrast
//! ([`super::contrast_text`]) so dark themes and `theme: base` with light
//! `primaryTextColor` (REQ-245) stay crisp and readable.

use mermaid_rs_renderer::Theme;
use omaspec_uml::Color;
use omaspec_uml::ishikawa::{self, Look};
use omaspec_uml::map::Map;

use super::{contrast_text, font_name};

/// Renders an Ishikawa diagram to SVG and its source map, or returns `None`
/// if `source` is invalid (already reported via `mermaid_wrong`). `init_source`
/// has multi-line `%%{init}%%` joined onto one line so `look: handDrawn` works.
pub fn try_draw(theme: &Theme, source: &str, init_source: &str) -> Option<(String, Map)> {
    let mut diagram = ishikawa::from_mermaid(source).ok()?;
    diagram.look = look(theme, init_source);
    Some(ishikawa::draw(&diagram))
}

fn look(theme: &Theme, source: &str) -> Look {
    let stock = Look::default();
    let solid = |value: &str| omaspec_uml::parse_color(value).ok().flatten();
    let page = omaspec_uml::parse_color(&theme.background).unwrap_or(None);
    let ground = page.unwrap_or(Color::WHITE);

    let text_color = solid(&theme.text_color);
    let primary_text = solid(&theme.primary_text_color).unwrap_or(stock.ink);
    // Page text (cause labels, diagram title) reads on the page ground.
    let ink = contrast_text(
        text_color.unwrap_or(primary_text),
        Some(primary_text),
        ground,
    );
    let spine = solid(&theme.line_color)
        .unwrap_or(stock.spine)
        .legible_on(ground, ink, 3.0);
    let twig = spine.mix(ground, 0.22);

    let head_fill = solid(&theme.primary_color).unwrap_or(stock.head_fill);
    let head_border = solid(&theme.primary_border_color)
        .unwrap_or(stock.head_border)
        .legible_on(ground, ink, 2.5);
    let head_text = contrast_text(primary_text, text_color, head_fill);

    let raw_cat_fill = solid(&theme.secondary_color).unwrap_or(stock.cat_fill);
    let cat_fill = if raw_cat_fill == ground {
        head_fill.mix(ground, 0.45)
    } else {
        raw_cat_fill
    };
    let cat_border = solid(&theme.cluster_border)
        .or_else(|| solid(&theme.primary_border_color))
        .unwrap_or(stock.cat_border)
        .legible_on(ground, ink, 2.5);
    let cat_text = contrast_text(primary_text, text_color, cat_fill);

    Look {
        font_name: font_name(&theme.font_family).unwrap_or_else(|| omaspec_uml::FACE.into()),
        sketch: super::head::hand_drawn(source),
        size: theme.font_size.clamp(8.0, 40.0),
        title_size: super::title_size(theme).clamp(8.0, 50.0),
        page,
        ink,
        spine,
        twig,
        head_fill,
        head_border,
        head_text,
        cat_fill,
        cat_border,
        cat_text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
ishikawa-beta
Slow API Response Time
    Infrastructure
        Underpowered instances
        No CDN
    Code
        N+1 queries
        Unoptimized indexes
    Process
        No performance testing in CI
";

    #[test]
    fn draws_ishikawa_natively_with_source_lines() {
        let (svg, map) = try_draw(&Theme::mermaid_default(), SAMPLE, SAMPLE).unwrap();
        for text in [
            "Slow API Response Time",
            "Infrastructure",
            "Underpowered instances",
            "N+1 queries",
            "No performance testing in CI",
        ] {
            assert!(svg.contains(text), "missing `{text}` in {svg}");
        }
        assert!(omaspec_uml::has_parts(&svg));
        assert!(
            map.tied.len() >= 9,
            "expected all nodes tied: {:?}",
            map.tied
        );
    }

    #[test]
    fn dark_theme_and_base_theme_light_text_stay_legible() {
        let mut dark = Theme::mermaid_default();
        dark.background = "#1a1b26".into();
        dark.text_color = "#c0caf5".into();
        dark.line_color = "#1f2335".into();
        dark.primary_color = "#24283b".into();
        dark.primary_text_color = "#c0caf5".into();
        dark.secondary_color = "#1f2335".into();
        let l = look(&dark, SAMPLE);
        let bg = Color::hex(0x1a1b26);
        assert!(l.ink.contrast(bg) >= 4.5);
        assert!(l.spine.contrast(bg) >= 3.0);
        assert!(l.head_text.contrast(l.head_fill) >= 4.5);
        assert!(l.cat_text.contrast(l.cat_fill) >= 4.5);

        // REQ-245 scenario on ishikawa: white page + light primaryTextColor.
        let mut base = Theme::mermaid_default();
        base.background = "#ffffff".into();
        base.primary_color = "#1e3a5f".into();
        base.primary_text_color = "#ffffff".into();
        base.text_color = "#ffffff".into();
        base.secondary_color = "#f4f6f9".into();
        let l2 = look(&base, SAMPLE);
        assert!(l2.ink.contrast(Color::WHITE) >= 4.5);
        assert_eq!(l2.head_text, Color::WHITE);
        assert!(l2.cat_text.contrast(l2.cat_fill) >= 4.5);

        // Indented `note over ... end note` text inside ishikawa is not mangled by note folding.
        let with_note = "ishikawa-beta\nSlow API\n  Docs\n    note over API\n      Missing runbook\n    end note\n";
        let (svg, engine, _) = crate::mermaid::render_mapped(with_note).unwrap();
        assert_eq!(engine, crate::Engine::NativeMermaid);
        assert!(svg.contains("note over API") && svg.contains("Missing runbook"));

        // Multi-line `%%{init: { "look": "handDrawn" }}%%` activates sketch mode.
        let sketched = "%%{init: {\n  \"look\": \"handDrawn\"\n}}%%\nishikawa-beta\nSlow API\n  Code\n    N+1\n";
        let (svg, engine, _) = crate::mermaid::render_mapped(sketched).unwrap();
        assert_eq!(engine, crate::Engine::NativeMermaid);
        assert!(svg.contains(r#"stroke-linecap="round""#), "{svg}");
    }
}
