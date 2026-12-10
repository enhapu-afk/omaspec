//! What Omaspec reads of a Mermaid diagram before a drawer does: the line
//! that names its kind and its `%%{init}%%` directive, as mmdr reads them,
//! so a diagram Omaspec draws itself does not wait on mmdr's parse.
//!
//! Front matter between `---` lines is skipped, and so are `%%` comments,
//! as mmdr skips them: a `---` line opens and closes it wherever it is.

use mermaid_rs_renderer::{ParseError, Theme};
use omaspec_uml::{Color, Paint};
use serde_json::Value;

/// The line that names the diagram's kind, in lower case: the first that
/// is not empty, front matter or a comment.
pub(super) fn header(body: &str) -> Option<String> {
    header_at(body).map(|(_, line)| line.to_ascii_lowercase())
}

/// The line that names the diagram's kind, as written but trimmed, with
/// its index in `body`.
pub(super) fn header_at(body: &str) -> Option<(usize, &str)> {
    significant(body)
        .map(|(index, _, line)| (index, line))
        .find(|(_, line)| !line.starts_with("%%"))
}

/// Whether `header` starts with `word` as a word of its own:
/// `stateDiagram-v2` names `statediagram`, `pieChart` does not name `pie`.
pub(super) fn names(header: &str, word: &str) -> bool {
    header.strip_prefix(word).is_some_and(|rest| {
        rest.chars()
            .next()
            .is_none_or(|c| !c.is_ascii_alphanumeric())
    })
}

/// The settings of the last `%%{init: …}%%` directive, as JSON or JSON5.
/// A directive that is not well formed is the error mmdr gives on its
/// line; another directive than `init` is left alone.
pub(super) fn init(body: &str) -> Result<Option<Value>, ParseError> {
    let mut found = None;
    for (index, raw, line) in significant(body) {
        let Some(rest) = line.strip_prefix("%%{") else {
            continue;
        };
        let invalid = |directive: &str, reason: String| ParseError::InvalidDirective {
            line: u32::try_from(index + 1).unwrap_or(u32::MAX),
            col: u32::try_from(raw.chars().take_while(|c| c.is_whitespace()).count() + 1)
                .unwrap_or(u32::MAX),
            directive: directive.to_owned(),
            reason,
        };
        let Some(inside) = rest.strip_suffix("}%%") else {
            return Err(invalid("unknown", "missing closing '}%%' fence".into()));
        };
        let Some((name, settings)) = inside.split_once(':') else {
            return Err(invalid(
                "unknown",
                "missing ':' between directive name and body".into(),
            ));
        };
        let (name, settings) = (name.trim(), settings.trim());
        if name != "init" {
            continue;
        }
        if settings.is_empty() {
            return Err(invalid("init", "empty body".into()));
        }
        let value = serde_json::from_str::<Value>(settings)
            .or_else(|_| json5::from_str::<Value>(settings))
            .map_err(|err| invalid("init", format!("JSON parse error: {err}")))?;
        found = Some(value);
    }
    Ok(found)
}

/// Whether the diagram asks for Mermaid's hand-drawn look (docs/adr/0023):
/// `"look": "handDrawn"` in its `%%{init}%%`, or else `look: handDrawn` in
/// the `config` of its front matter.
pub(super) fn hand_drawn(body: &str) -> bool {
    let look = init(body)
        .ok()
        .flatten()
        .and_then(|init| init.get("look")?.as_str().map(str::to_owned))
        .or_else(|| front_look(body));
    look.is_some_and(|look| look.eq_ignore_ascii_case("handDrawn"))
}

/// What a drawer of its own reads from mmdr's theme before it sets the
/// colors of its tiles ([`themed`]).
pub(super) struct Themed {
    pub font_name: String,
    pub font_size: f32,
    pub background: Paint,
    /// The theme's border color, which the tiles mix onto the page.
    pub accent: Color,
    /// The ink a label takes where it reads.
    pub preferred: Color,
    /// The theme's own line color on the stock theme, else the accent.
    pub line: Color,
    /// Whether this is Mermaid's stock theme, whose classic colors a drawer
    /// keeps.
    pub classic: bool,
}

/// The font, the page, the accent and the ink of `theme`, and whether it is
/// Mermaid's stock theme; `None` when a size or a color is not one Omaspec
/// reads, which leaves the diagram to mmdr. The drawers of C4, block and
/// architecture diagrams each set their own palette from it.
pub(super) fn themed(theme: &Theme) -> Option<Themed> {
    if !(4.0..=100.0).contains(&theme.font_size) {
        return None;
    }
    let background = omaspec_uml::parse_color(&theme.background).ok()?;
    let stock = Theme::mermaid_default();
    let same = |left: &str, right: &str| left.eq_ignore_ascii_case(right);
    let classic = same(&theme.primary_color, &stock.primary_color)
        && same(&theme.secondary_color, &stock.secondary_color)
        && same(&theme.tertiary_color, &stock.tertiary_color)
        && same(&theme.primary_border_color, &stock.primary_border_color)
        && same(&theme.line_color, &stock.line_color)
        && same(&theme.background, &stock.background)
        && same(&theme.primary_text_color, &stock.primary_text_color);
    let solid = |value: &str| omaspec_uml::parse_color(value).ok().flatten();
    let accent = solid(&theme.primary_border_color)?;
    solid(&theme.primary_color)?;
    solid(&theme.secondary_color)?;
    solid(&theme.tertiary_color)?;
    Some(Themed {
        font_name: super::font_name(&theme.font_family)?,
        font_size: theme.font_size,
        background,
        accent,
        preferred: solid(&theme.primary_text_color)?,
        line: if classic {
            solid(&theme.line_color)?
        } else {
            accent
        },
        classic,
    })
}

/// `look` in the `config` of the front matter, the YAML between `---`
/// lines before the diagram: a key one level inside `config:`.
fn front_look(body: &str) -> Option<String> {
    let body = body.strip_prefix('\u{feff}').unwrap_or(body);
    let mut lines = body.lines().peekable();
    let mut directive = false;
    while let Some(&raw) = lines.peek() {
        let text = raw.trim();
        if directive {
            lines.next();
            if text.contains("}%%") {
                directive = false;
            }
            continue;
        }
        if text.starts_with("%%{") {
            lines.next();
            if !text.contains("}%%") {
                directive = true;
            }
            continue;
        }
        if text.is_empty() || text.starts_with("%%") {
            lines.next();
            continue;
        }
        break;
    }
    if lines.next()?.trim() != "---" {
        return None;
    }
    // How far `config:` is indented, and its keys.
    let mut config: Option<(usize, Option<usize>)> = None;
    for raw in lines {
        let text = raw.trim();
        if text == "---" {
            break;
        }
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let indent = raw.len() - raw.trim_start().len();
        match &mut config {
            Some((at, keys)) if indent > *at => {
                let level = *keys.get_or_insert(indent);
                if indent == level
                    && let Some(value) = text.strip_prefix("look:")
                {
                    let value = value.split(" #").next().unwrap_or_default();
                    return Some(value.trim().trim_matches(['"', '\'']).to_owned());
                }
            }
            _ => config = (text == "config:").then_some((indent, None)),
        }
    }
    None
}

/// The lines outside the front matter that are not empty: each with its
/// index, as written, and trimmed.
pub(super) fn significant(body: &str) -> impl Iterator<Item = (usize, &str, &str)> {
    let mut front = false;
    let mut seen_first = false;
    let mut directive = false;
    body.lines().enumerate().filter_map(move |(index, raw)| {
        let raw = if index == 0 {
            raw.strip_prefix('\u{feff}').unwrap_or(raw)
        } else {
            raw
        };
        let line = raw.trim();
        if line.is_empty() {
            return None;
        }
        if !seen_first {
            if directive {
                if line.contains("}%%") {
                    directive = false;
                }
                return Some((index, raw, line));
            }
            if line.starts_with("%%{") {
                if !line.contains("}%%") {
                    directive = true;
                }
                return Some((index, raw, line));
            }
            if line.starts_with("%%") {
                return Some((index, raw, line));
            }
            seen_first = true;
            if line == "---" {
                front = true;
                return None;
            }
        } else if front && line == "---" {
            front = false;
            return None;
        }
        (!front).then_some((index, raw, line))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hand_drawn_look_comes_from_the_init_or_the_front_matter() {
        assert!(hand_drawn(
            "%%{init: {\"look\": \"handDrawn\"}}%%\nflowchart LR\n  A --> B\n"
        ));
        assert!(hand_drawn(
            "---\ntitle: Doors\nconfig:\n  theme: dark\n  look: handDrawn # sketched\n---\nflowchart LR\n"
        ));
        assert!(hand_drawn(
            "---\nconfig:\n    look: 'handdrawn'\n---\npie\n"
        ));
        // Deeper than `config`'s own keys, outside it, or overruled by the init.
        assert!(!hand_drawn(
            "---\nconfig:\n  flowchart:\n    look: handDrawn\n---\nflowchart LR\n"
        ));
        assert!(!hand_drawn("---\nlook: handDrawn\n---\nflowchart LR\n"));
        assert!(!hand_drawn(
            "---\nconfig:\n  look: handDrawn\n---\n%%{init: {\"look\": \"classic\"}}%%\npie\n"
        ));
        assert!(!hand_drawn("flowchart LR\n  look: handDrawn\n"));
    }

    #[test]
    fn the_header_comes_after_front_matter_and_comments() {
        let body = "---\ntitle: pie\n---\n%% a pie\n\n  stateDiagram-v2 %% done\n  A\n";
        let header = header(body).unwrap();
        assert!(names(&header, "statediagram"));
        assert!(!names(&header, "state"));
        assert!(!names("piechart", "pie"));
        assert!(names("pie title Pets", "pie"));
        assert_eq!(super::header("%% only a comment\n"), None);
    }

    #[test]
    fn the_last_init_counts_and_json5_is_read() {
        let body = "%%{init: {\"theme\": \"dark\"}}%%\n%%{ init : {'theme': 'forest'} }%%\n%%{wrap: true}%%\npie\n";
        let init = init(body).unwrap().unwrap();
        assert_eq!(init["theme"], "forest");
        assert_eq!(super::init("pie\n").unwrap(), None);
        // In front matter it is not a directive.
        assert_eq!(super::init("---\n%%{init: x}%%\n---\npie\n").unwrap(), None);
    }

    #[test]
    fn a_broken_init_is_an_error_on_its_line() {
        let err = init("pie\n  %%{init: {theme: }}%%\n").unwrap_err();
        assert!(
            matches!(
                err,
                ParseError::InvalidDirective {
                    line: 2,
                    col: 3,
                    ..
                }
            ),
            "{err}"
        );
        assert!(init("%%{init: {}\n").is_err());
        assert!(init("%%{init}%%\n").is_err());
        assert!(init("%%{init: }%%\n").is_err());
    }

    #[test]
    fn bom_and_mid_diagram_dashes_do_not_hide_directives_or_headers() {
        assert_eq!(
            header("\u{feff}---\ntitle: X\n---\nflowchart LR\n").as_deref(),
            Some("flowchart lr")
        );
        // A `---` after the header is diagram content, not front matter.
        assert!(init("stateDiagram-v2\nA\n---\n%%{init: }%%\n").is_err());
    }
}
