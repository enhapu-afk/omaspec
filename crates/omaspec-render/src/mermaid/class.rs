//! Mermaid class diagrams on the structure engine.
//!
//! The engine reads the source itself, not mmdr
//! ([`from_mermaid`]) for namespaces, members, notes and styles, which
//! mmdr's class graph drops, and draws it in the colors of the Mermaid
//! theme. A construct the engine cannot draw (a lollipop, `direction RL`
//! or `BT`, a style property other than fill, stroke, width, dash and
//! text color) leaves the diagram to mmdr.

use super::{font_name, plain_number};
use mermaid_rs_renderer::Theme;
use omaspec_uml::map::Map;
use omaspec_uml::structure::{Skinparam, draw_mapped, from_mermaid};

/// The SVG and its map of lines, or `None` when this drawer leaves the
/// diagram to mmdr. Lines by hand (docs/adr/0016) are drawn here.
pub fn try_draw(theme: &Theme, source: &str) -> Option<(String, Map)> {
    let prepared = super::editorial_class_defs(source);
    let mut diagram = from_mermaid(&prepared)?;
    let mut params = skin_of(theme)?;
    if omaspec_core::skin::current(source) == Some(omaspec_core::skin::Pack::Editorial) {
        let mut add = |key: &str, value: &str| {
            params.push(Skinparam {
                key: key.to_owned(),
                value: value.to_owned(),
                line: 0,
                declared: None,
            });
        };
        add("shadowing", "false");
        add("arrowThickness", "1");
        add("noteBorderThickness", "1");
    }
    params.extend(super::sketch_param(source));
    params.append(&mut diagram.frame.skinparams);
    diagram.frame.skinparams = params;
    diagram.frame.by_hand = omaspec_uml::hand::numbered(source);
    diagram.frame.held = omaspec_uml::hand::held(source);
    diagram.frame.unplaced = diagram.root.hold(&diagram.frame.held);
    diagram
        .frame
        .unplaced
        .extend(diagram.root.part(&omaspec_uml::hand::apart(source)));
    omaspec_uml::structure::label_by_hand(&mut diagram.root, &omaspec_uml::hand::labels(source));
    diagram.fold(&omaspec_uml::fold::read(source));
    draw_mapped(&diagram).ok()
}

pub(super) fn skin_of(theme: &Theme) -> Option<Vec<Skinparam>> {
    let mut params = Vec::new();
    let mut add = |key: &str, value: &str| {
        params.push(Skinparam {
            key: key.to_owned(),
            value: value.to_owned(),
            line: 0,
            declared: None,
        });
    };
    if let Some(name) = font_name(&theme.font_family) {
        add("defaultFontName", &name);
    }
    add("defaultFontSize", &plain_number(theme.font_size));
    // Mermaid's own look, not PlantUML's: square boxes under a border of
    // 1, a namespace's name plain, a stereotype a little smaller.
    add("roundCorner", "0");
    let smaller = plain_number((theme.font_size - 2.0).max(8.0));
    for kind in ["class", "interface"] {
        add(&format!("{kind}BorderThickness"), "1");
        add(&format!("{kind}StereotypeFontSize"), &smaller);
    }
    add("packageBorderThickness", "1");
    add("packageFontStyle", "plain");
    // Mermaid writes a member's visibility as its sign.
    add("classAttributeIconSize", "0");
    add("titleFontSize", &plain_number(super::title_size(theme)));
    add("defaultFontColor", &theme.primary_text_color);
    add("backgroundColor", &theme.background);
    add("arrowColor", &theme.line_color);
    add("arrowFontColor", &theme.text_color);
    add("classBackgroundColor", &theme.primary_color);
    add("classBorderColor", &theme.primary_border_color);
    add("interfaceBackgroundColor", &theme.primary_color);
    add("interfaceBorderColor", &theme.primary_border_color);
    add("packageBackgroundColor", &theme.cluster_background);
    add("packageBorderColor", &theme.cluster_border);
    add("noteBackgroundColor", &theme.sequence_note_fill);
    add("noteBorderColor", &theme.sequence_note_border);
    // A color the engine cannot read would decline the drawing. Check
    // first, so a bad theme falls back instead of drawing the wrong look.
    for param in &params {
        if param.key.to_ascii_lowercase().contains("color") {
            omaspec_uml::parse_color(&param.value).ok()?;
        }
    }
    Some(params)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mermaid_rs_renderer::DiagramKind;

    #[test]
    fn draws_a_class_in_the_theme_colors() {
        let theme = Theme::mermaid_default();
        let (svg, map) = try_draw(&theme, "classDiagram\nclass Animal\n").unwrap();
        assert!(svg.contains("Animal"), "{svg}");
        assert!(svg.contains("#ECECFF"), "{svg}");
        // One class, no line: nothing on the map to light or draw by hand.
        assert!(map.states.is_empty() && map.wires.is_empty() && map.misses.is_empty());
    }

    #[test]
    fn leaves_a_lollipop() {
        let theme = Theme::mermaid_default();
        assert!(try_draw(&theme, "classDiagram\nbar ()-- foo\n").is_none());
        assert_eq!(
            crate::mermaid::refused(DiagramKind::Class, "classDiagram\nbar ()-- foo\n")
                .map(|(_, reason)| reason),
            Some("a lollipop is not drawn by Omaspec; mmdr draws it".into())
        );
        let wide = try_draw(
            &theme,
            "classDiagram\nclass Animal\nstyle Animal stroke-width:4px\n",
        )
        .unwrap()
        .0;
        assert!(wide.contains("stroke-width=\"4\""), "{wide}");
        let mut bad = Theme::mermaid_default();
        bad.primary_color = "nope".into();
        assert!(try_draw(&bad, "classDiagram\nclass Animal\n").is_none());
    }

    /// Mermaid's look, not PlantUML's: square boxes under a border of 1,
    /// a namespace's name plain, a stereotype smaller than a name.
    #[test]
    fn a_class_keeps_mermaid_s_look() {
        let theme = Theme::mermaid_default();
        let svg = try_draw(
            &theme,
            "classDiagram\nnamespace Shop {\n  class Book\n}\nclass Shelf {\n  <<interface>>\n}\n",
        )
        .unwrap()
        .0;
        let rects: Vec<&str> = svg.split("<rect").skip(2).collect();
        assert!(!rects.is_empty(), "{svg}");
        for rect in rects {
            let rect = &rect[..rect.find('>').unwrap()];
            assert!(
                !rect.contains(" rx=") && rect.contains("stroke-width=\"1\""),
                "{rect}"
            );
        }
        assert!(!svg.contains("bold"), "{svg}");
        let size = |name: &str| {
            let end = svg.find(&format!(">{name}</tspan>")).unwrap();
            let tag = &svg[svg[..end].rfind("<tspan").unwrap()..end];
            let at = tag.find("font-size=\"").unwrap() + 11;
            tag[at..at + tag[at..].find('"').unwrap()]
                .parse::<f32>()
                .unwrap()
        };
        assert!(size("«interface»") < size("Shelf"), "{svg}");
        // An interface's name upright, as Mermaid writes it.
        let end = svg.find(">Shelf</tspan>").unwrap();
        assert!(!svg[svg[..end].rfind("<tspan").unwrap()..end].contains("italic"));
    }

    #[test]
    fn a_dark_page_uses_the_theme_on_the_boxes() {
        let mut theme = Theme::mermaid_default();
        theme.background = "#121212".into();
        theme.primary_color = "#1e1e1e".into();
        theme.secondary_color = "#1e1e1e".into();
        theme.tertiary_color = "#121212".into();
        theme.primary_border_color = "#e68e0d".into();
        theme.line_color = "#e68e0d".into();
        theme.primary_text_color = "#bebebe".into();
        theme.text_color = "#bebebe".into();
        theme.cluster_background = "#121212".into();
        theme.cluster_border = "#555555".into();
        theme.sequence_note_fill = "#2a2a2a".into();
        theme.sequence_note_border = "#555555".into();
        let svg = try_draw(
            &theme,
            "classDiagram\nnamespace Shell {\n  class Bar\n}\nclass Theme\n",
        )
        .unwrap()
        .0;
        assert!(
            svg.contains("Bar")
                && svg.contains("Theme")
                && svg.contains("Shell")
                && svg.contains("#1E1E1E")
                && svg.contains("#E68E0D")
                && svg.contains("#BEBEBE")
                && svg.contains("#555555")
                && !svg.contains("#FEFECE")
                && !svg.contains("#ECECFF")
                && !svg.contains("#FFFFDE")
                && !svg.contains("#EEEEEE"),
            "{svg}"
        );
    }

    /// REQ-218: Mermaid class visibility markers (`+`, `-`, `#`, `~`, with or
    /// without a space after the marker) render verbatim without `# ` turning
    /// into `"1. "` or `~` disappearing.
    #[test]
    fn visibility_markers_with_spaces_stay_intact_in_mermaid_classes() {
        let theme = Theme::mermaid_default();
        let source = "\
classDiagram
  class Item {
    + int id
    - String name
    # double price
    ~ String pkg
    ~List~int~ tags
  }
";
        let (svg, _) = try_draw(&theme, source).unwrap();
        for expected in [
            ">+ int id</tspan>",
            ">- String name</tspan>",
            "># double price</tspan>",
            ">~ String pkg</tspan>",
            ">~List&lt;int&gt; tags</tspan>",
        ] {
            assert!(svg.contains(expected), "missing {expected} in {svg}");
        }
        assert!(
            !svg.contains("1. double price") && !svg.contains("• String name"),
            "Creole list formatting must not corrupt Mermaid visibility markers: {svg}"
        );
    }
}
