//! Mermaid state diagrams on the engine PlantUML's are drawn with: Omaspec
//! reads them into the same tree (`omaspec_uml::state::from_mermaid`) and
//! draws them in the colors of the Mermaid theme. What it reads is what
//! its checks and its play go by; a diagram it does not read is left to
//! mmdr, and not checked.

use mermaid_rs_renderer::Theme;
use omaspec_uml::map::Map;
use omaspec_uml::state::{Skinparam, draw_mapped, from_mermaid};

use super::{font_name, plain_number};

/// The SVG and its map, or `None` when mmdr draws the diagram. `fenced`
/// is the text inside a Markdown fence, on its own lines.
pub fn try_draw(theme: &Theme, fenced: &str, over: super::Over) -> Option<(String, Map)> {
    let prepared = super::editorial_class_defs(fenced);
    let mut diagram = from_mermaid(&prepared)?;
    // The theme first; the states' own colors over it.
    let mut params = skin_of(theme)?;
    if omaspec_core::skin::current(fenced) == Some(omaspec_core::skin::Pack::Editorial) {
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
        add("stateBorderThickness", "1");
        add("noteBorderThickness", "1");
    }
    params.extend(super::sketch_param(fenced));
    params.append(&mut diagram.frame.skinparams);
    diagram.frame.skinparams = params;
    diagram.frame.by_hand = omaspec_uml::hand::numbered(fenced);
    diagram.frame.held = omaspec_uml::hand::held(fenced);
    diagram.frame.unplaced = diagram.root.hold(&diagram.frame.held);
    diagram
        .frame
        .unplaced
        .extend(diagram.root.part(&omaspec_uml::hand::apart(fenced)));
    omaspec_uml::state::label_by_hand(&mut diagram.root, &omaspec_uml::hand::labels(fenced));
    diagram.fold(&omaspec_uml::fold::read(fenced));
    match over {
        super::Over::Nothing => {}
        super::Over::Marks(marks) => diagram.mark(marks),
        super::Over::Table(table) => return omaspec_uml::state::draw_table(&diagram, table).ok(),
        super::Over::Orbit(marks) => {
            if let Some(marks) = marks {
                diagram.mark(marks);
            }
            return omaspec_uml::state::draw_orbit(&diagram).ok();
        }
    }
    draw_mapped(&diagram).ok()
}

fn skin_of(theme: &Theme) -> Option<Vec<Skinparam>> {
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
    let solid = |value: &str| omaspec_uml::parse_color(value).ok().flatten();
    let bg = omaspec_uml::parse_color(&theme.background)
        .ok()?
        .unwrap_or(omaspec_uml::Color::WHITE);
    let primary_text = solid(&theme.primary_text_color)?;
    let fallback_text = solid(&theme.text_color);
    let page_ink = crate::mermaid::contrast_text(primary_text, fallback_text, bg);
    let note_bg = solid(&theme.sequence_note_fill).unwrap_or(bg);
    let note_ink = crate::mermaid::contrast_text(primary_text, fallback_text, note_bg);

    add("defaultFontSize", &plain_number(theme.font_size));
    add("titleFontSize", &plain_number(super::title_size(theme)));
    add("defaultFontColor", &page_ink.to_string());
    add("backgroundColor", &theme.background);
    add("arrowColor", &theme.line_color);
    add("arrowFontColor", &page_ink.to_string());
    add("stateBackgroundColor", &theme.primary_color);
    add("stateBorderColor", &theme.primary_border_color);
    add("stateFontColor", &theme.primary_text_color);
    add("noteBackgroundColor", &theme.sequence_note_fill);
    add("noteBorderColor", &theme.sequence_note_border);
    add("noteFontColor", &note_ink.to_string());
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

    #[test]
    fn draws_a_machine_in_the_theme_colors_with_its_lines() {
        let theme = Theme::mermaid_default();
        let source = "stateDiagram-v2\n[*] --> Idle\nIdle --> Busy : job\nBusy --> [*]\n";
        let (svg, map) = try_draw(&theme, source, super::super::Over::Nothing).unwrap();
        assert!(svg.contains("Idle") && svg.contains("job"), "{svg}");
        assert!(svg.contains("#ECECFF"), "{svg}");
        let states: Vec<(&str, usize)> = map
            .states
            .iter()
            .map(|s| (s.name.as_str(), s.line))
            .collect();
        assert_eq!(states, [("", 1), ("Idle", 1), ("Busy", 2), ("", 3)]);
        let lines: Vec<usize> = map.transitions.iter().map(|t| t.line).collect();
        assert_eq!(lines, [1, 2, 3]);
        assert!(
            try_draw(
                &theme,
                "stateDiagram\nA --> B\nwhatever this is\n",
                super::super::Over::Nothing
            )
            .is_none()
        );
    }

    #[test]
    fn the_pane_s_marks_and_table_reach_a_mermaid_machine() {
        let source = "stateDiagram-v2\n  [*] --> Closed\n  Closed --> Open : open\n  Open --> Closed : close\n%% mark (Omaspec) line 2 taken 4\n%% mark (Omaspec) line 3 missed\n";
        let (svg, _, _) = crate::mermaid::render_mapped(source).unwrap();
        assert!(svg.contains("open ×4") && svg.contains("#E8590C"), "{svg}");
        // As a table, in a fence: the lines are those around it.
        let doc = format!("\n\n```mermaid\n{source}```\n");
        let machine = omaspec_model::Machine::read(&doc, omaspec_core::Language::Mermaid);
        let machine = machine.expect("a machine in the fence");
        let table = omaspec_model::matrix(&machine).table(&machine);
        let (svg, map) = crate::mermaid::render_table(&doc, &table).unwrap();
        assert!(svg.contains("→ Open"), "{svg}");
        let lines: Vec<usize> = map.cells.iter().map(|c| c.line).collect();
        assert_eq!(lines, [5, 6], "{map:?}");
    }

    /// Where a state is in the picture.
    fn spot(source: &str, name: &str) -> omaspec_uml::graph::Rect {
        let (_, _, map) = crate::mermaid::render_mapped(source).unwrap();
        map.states
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("no {name}"))
            .rect
    }

    #[test]
    fn bottom_to_top_and_right_to_left_turn_the_layout_round() {
        let up = "stateDiagram-v2\ndirection BT\n[*] --> A\nA --> B\n";
        let (a, b) = (spot(up, "A"), spot(up, "B"));
        assert!(b.y + b.h <= a.y + 0.5, "{a:?} {b:?}");
        let left = "stateDiagram-v2\ndirection RL\n[*] --> A\nA --> B\n";
        let (a, b) = (spot(left, "A"), spot(left, "B"));
        assert!(b.x + b.w <= a.x + 0.5, "{a:?} {b:?}");
        // A nested state turns round with the rest, its name still on top.
        let nested =
            "stateDiagram-v2\ndirection BT\n[*] --> On\nstate On {\n[*] --> A\nA --> B\n}\n";
        let (on, a, b) = (spot(nested, "On"), spot(nested, "A"), spot(nested, "B"));
        assert!(b.y + b.h <= a.y + 0.5);
        assert!(on.y < b.y && a.y + a.h < on.y + on.h, "{on:?} {a:?} {b:?}");
    }

    #[test]
    fn concurrent_regions_sit_side_by_side() {
        let source = "stateDiagram-v2\n[*] --> Active\nstate Active {\n[*] --> One\nOne --> Done\n--\n[*] --> Two\n}\n";
        let (one, two) = (spot(source, "One"), spot(source, "Two"));
        assert!(two.x >= one.x + one.w, "{one:?} {two:?}");
        let (_, _, map) = crate::mermaid::render_mapped(source).unwrap();
        let starts = map
            .states
            .iter()
            .filter(|s| s.shape == omaspec_uml::map::Shape::Start)
            .count();
        assert_eq!(starts, 3, "the diagram's and each region's own");
    }

    #[test]
    fn nested_states_hold_their_children() {
        let source = include_str!("../../../omaspec-core/tests/fixtures/state.mmd");
        let (_, _, map) = crate::mermaid::render_mapped(source).unwrap();
        let parent = |name: &str| {
            map.states
                .iter()
                .find(|s| s.name == name)
                .and_then(|s| s.parent.clone())
        };
        assert_eq!(parent("Saving").as_deref(), Some("Suspend"));
        assert_eq!(parent("Lockd"), None);
        let (outer, inner) = (spot(source, "Suspend"), spot(source, "Saving"));
        assert!(inner.x >= outer.x && inner.x + inner.w <= outer.x + outer.w);
    }

    #[test]
    fn colors_are_drawn_and_what_omaspec_cannot_read_falls_back() {
        let colored = "stateDiagram-v2\n[*] --> Idle\nstyle Idle fill:#ff00aa\nIdle : quiet\n";
        let svg = crate::mermaid::render(colored).unwrap();
        assert!(svg.to_ascii_lowercase().contains("#ff00aa"), "{svg}");
        assert!(svg.contains("quiet"));
        assert!(crate::mermaid::coverage(colored).unwrap().is_none());
        // A transition into the state's own nested state is drawn too.
        let nested = "stateDiagram-v2\nstate On {\n[*] --> Idle\n}\nOn --> Idle\n";
        assert!(crate::mermaid::coverage(nested).unwrap().is_none());
        let refused = "stateDiagram-v2\n[*] --> Idle\nstyle Idle fill:rgb(1,2,3)\n";
        let declined = crate::mermaid::coverage(refused).unwrap().unwrap();
        assert!(declined.reason.contains("state diagram"), "{refused}");
        assert!(crate::mermaid::render(refused).is_ok());
    }

    #[test]
    fn the_map_knows_the_lines_inside_a_fence() {
        let source = "```mermaid\nstateDiagram-v2\n[*] --> Idle\nIdle --> Busy : job\nstate Busy {\n[*] --> Work\nWork --> [*]\n[*] --> Rest\n}\n```\n";
        let (_, _, map) = crate::mermaid::render_mapped(source).unwrap();
        let mut states: Vec<(&str, usize)> = map
            .states
            .iter()
            .map(|s| (s.name.as_str(), s.line))
            .collect();
        states.sort();
        assert_eq!(
            states,
            [
                ("", 2),
                ("", 5),
                ("", 6),
                ("Busy", 3),
                ("Idle", 2),
                ("Rest", 7),
                ("Work", 5)
            ]
        );
        let mut lines: Vec<usize> = map.transitions.iter().map(|t| t.line).collect();
        lines.sort();
        assert_eq!(lines, [2, 3, 5, 6, 7]);
    }

    /// REQ-233 (mermaid#9493): Mermaid state diagrams with `<hr>` variants
    /// render natively (inside `as_mermaid`) to valid SVG with actual
    /// horizontal `<path>` rules and export to PNG without errors.
    #[test]
    fn hr_in_state_diagram_renders_natively_and_exports_to_png() {
        for (tag, expected_rules) in [
            ("<hr>", 1usize),
            ("<hr/>", 1),
            ("<hr />", 1),
            ("<hr><hr/>", 2),
        ] {
            let source = format!("stateDiagram-v2\n    [*] --> Still : In{tag}Out\n");
            assert!(
                crate::mermaid::coverage(&source).unwrap().is_none(),
                "{tag} should draw natively"
            );
            let svg = crate::mermaid::render(&source).unwrap();
            assert!(!svg.contains("<hr"), "{tag}: raw <hr> leaked into SVG");
            assert!(
                !svg.contains(">----<"),
                "{tag}: must draw an SVG rule path, not literal dashes: {svg}"
            );
            assert!(svg.contains(">In</tspan>") && svg.contains(">Out</tspan>"));
            assert!(!svg.contains("InOut"));
            let mut rules = 0usize;
            let mut rest = svg.as_str();
            while let Some(at) = rest.find("<path d=\"M") {
                rest = &rest[at + 10..];
                let end = rest.find('"').unwrap();
                if rest[..end].contains('H') {
                    rules += 1;
                }
            }
            assert_eq!(
                rules, expected_rules,
                "{tag}: expected {expected_rules} horizontal rule path(s) in {svg}"
            );
            let png = crate::export::export(
                &svg,
                crate::export::Format::Png,
                &crate::export::Options::default(),
            )
            .unwrap_or_else(|e| panic!("{tag}: PNG export failed: {e}"));
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "{tag}: valid PNG");
        }
    }
}
