//! Mermaid sequence diagrams on the PlantUML sequence engine.
//!
//! The engine reads the source itself, not mmdr
//! ([`from_mermaid`]) for the arrow heads, the activations and the
//! participant shapes, which mmdr's graph does not keep, and draws it in
//! the colors of the Mermaid theme. A construct the engine cannot draw
//! (an `@{ }` that is not a participant's type or alias, an unknown line,
//! a color it cannot read) leaves the diagram to mmdr.

use super::{font_name, plain_number};
use mermaid_rs_renderer::Theme;
use omaspec_uml::map::Map;
use omaspec_uml::sequence::{Skinparam, draw_mapped, from_mermaid, from_zenuml};

/// The SVG and where its messages are, or `None` when this drawer leaves
/// the diagram to mmdr.
pub fn try_draw(theme: &Theme, source: &str) -> Option<(String, Map)> {
    let mut diagram = from_mermaid(source)?;
    diagram.footbox = omaspec_core::settings::mirrors_actors(source);
    diagram.frame.skinparams = skin_of(theme, source)?;
    diagram.frame.skinparams.extend(super::sketch_param(source));
    draw_mapped(&diagram).ok()
}

/// ZenUML on the same engine, read as the sequence it describes
/// (`from_zenuml`), in the colors of the Mermaid theme.
pub fn try_draw_zenuml(theme: &Theme, source: &str) -> Option<(String, Map)> {
    let mut diagram = from_zenuml(source)?;
    // Omaspec draws ZenUML's participants below as a sequence's, and the
    // same setting takes them away.
    diagram.footbox = omaspec_core::settings::mirrors_actors(source);
    diagram.frame.skinparams = skin_of(theme, source)?;
    diagram.frame.skinparams.extend(super::sketch_param(source));
    draw_mapped(&diagram).ok()
}

fn skin_of(theme: &Theme, source: &str) -> Option<Vec<Skinparam>> {
    let mut params = Vec::new();
    let mut add = |key: &str, value: &str| {
        params.push(Skinparam {
            key: key.to_owned(),
            value: value.to_owned(),
            line: 0,
            declared: None,
        });
    };
    let solid = |value: &str| omaspec_uml::parse_color(value).ok().flatten();
    let bg = omaspec_uml::parse_color(&theme.background)
        .ok()?
        .unwrap_or(omaspec_uml::Color::WHITE);
    let primary_text = solid(&theme.primary_text_color)?;
    let fallback_text = solid(&theme.text_color);
    let page_ink = super::contrast_text(primary_text, fallback_text, bg).to_string();
    let actor_fill = omaspec_uml::parse_color(&theme.sequence_actor_fill)
        .ok()?
        .unwrap_or(bg);
    let actor_ink = super::contrast_text(primary_text, fallback_text, actor_fill).to_string();
    let group_fill = omaspec_uml::parse_color(&theme.secondary_color)
        .ok()?
        .unwrap_or(bg);
    let group_ink = super::contrast_text(
        fallback_text.unwrap_or(primary_text),
        Some(primary_text),
        group_fill,
    )
    .to_string();
    let note_fill = omaspec_uml::parse_color(&theme.sequence_note_fill)
        .ok()?
        .unwrap_or(bg);
    let note_ink = super::contrast_text(
        fallback_text.unwrap_or(primary_text),
        Some(primary_text),
        note_fill,
    )
    .to_string();

    if let Some(name) = font_name(&theme.font_family) {
        add("defaultFontName", &name);
    }
    add("defaultFontSize", &plain_number(theme.font_size));
    add("titleFontSize", &plain_number(super::title_size(theme)));
    add("defaultFontColor", &page_ink);
    add("backgroundColor", &theme.background);
    add("arrowColor", &theme.line_color);
    add("arrowFontColor", &page_ink);
    add("sequenceMessageAlignment", "center");
    add("sequenceLifelineBorderColor", &theme.sequence_actor_line);
    add(
        "sequenceLifelineBackgroundColor",
        &theme.sequence_activation_fill,
    );
    add("sequenceGroupBorderColor", &theme.cluster_border);
    add("sequenceGroupHeaderBackgroundColor", &theme.secondary_color);
    add("sequenceGroupHeaderFontColor", &group_ink);
    add("sequenceGroupFontColor", &page_ink);
    for element in [
        "participant",
        "actor",
        "boundary",
        "control",
        "entity",
        "database",
        "sequenceBox",
    ] {
        add(
            &format!("{element}BackgroundColor"),
            &theme.sequence_actor_fill,
        );
        add(
            &format!("{element}BorderColor"),
            &theme.sequence_actor_border,
        );
        add(&format!("{element}FontColor"), &actor_ink);
    }
    add("noteBackgroundColor", &theme.sequence_note_fill);
    add("noteBorderColor", &theme.sequence_note_border);
    add("noteFontColor", &note_ink);
    if omaspec_core::skin::current(source) == Some(omaspec_core::skin::Pack::Editorial) {
        add("shadowing", "false");
        add("arrowThickness", "1");
        add("sequenceGroupBorderThickness", "1");
        add("noteBorderThickness", "1");
        for element in [
            "participant",
            "actor",
            "boundary",
            "control",
            "entity",
            "database",
            "sequenceBox",
        ] {
            add(&format!("{element}BorderThickness"), "1");
        }
    }
    let fonts = omaspec_core::settings::sequence_fonts(source);
    if let Some(size) = fonts.actor {
        let size = plain_number(size);
        for element in [
            "participant",
            "actor",
            "boundary",
            "control",
            "entity",
            "database",
            "collections",
            "queue",
        ] {
            add(&format!("{element}FontSize"), &size);
        }
    }
    if let Some(size) = fonts.message {
        add("arrowFontSize", &plain_number(size));
    }
    if let Some(size) = fonts.note {
        add("noteFontSize", &plain_number(size));
    }
    // A color the engine cannot read would decline the drawing. Check
    // first, so a bad theme falls back instead of panicking later.
    for param in &params {
        if param.key.to_ascii_lowercase().contains("color") {
            omaspec_uml::parse_color(&param.value).ok()?;
        }
    }
    Some(params)
}

#[cfg(test)]
mod tests;
