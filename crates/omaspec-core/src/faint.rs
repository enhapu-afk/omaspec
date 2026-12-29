//! Pairs of colors the writer set that hardly differ: a text too close to
//! the fill it lies on, a line or a text too close to the page. Read from
//! PlantUML's `skinparam` lines and blocks and from Mermaid's `classDef`
//! and `style` lines; colors the engines choose themselves, and those of
//! the Omarchy theme laid over a diagram, are not looked at.

use omaspec_uml::{Color, parse_color};

use crate::lint::Fix;

/// The least contrast two colors the writer set need, as WCAG asks of
/// lines and shapes; text asks 4.5:1, so under 3:1 even a large one fades.
pub const LEAST: f32 = 3.0;

/// A pair that hardly differs, at the line of the later of the two.
#[derive(Debug, Clone, PartialEq)]
pub struct Faint {
    pub line: usize,
    pub message: String,
    /// The color of a text on its own fill, or of a line on the page,
    /// written black or white, whichever reads; none where the color to
    /// change is shared (the default text) or a fill.
    pub fix: Option<Fix>,
}

/// What a color is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Fill,
    Text,
    Line,
}

/// A color set by a `skinparam`.
struct Set {
    /// The element, lowercase: `state`, `arrow`; empty for the page and
    /// `default` for every element.
    element: String,
    /// A stereotype it is limited to, as written.
    stereotype: String,
    role: Role,
    color: Color,
    line: usize,
    written: String,
    /// The value as written, at the end of its line.
    value: String,
}

/// The faint pairs of a PlantUML diagram's `skinparam` colors.
pub fn plantuml(lines: &[&str]) -> Vec<Faint> {
    let sets = skinparams(lines);
    let find = |element: &str, stereotype: &str, role: Role| {
        sets.iter()
            .rev()
            .find(|s| s.element == element && s.stereotype == stereotype && s.role == role)
    };
    let page = find("", "", Role::Fill);
    let mut out = Vec::new();
    for set in &sets {
        match set.role {
            // A text lies on its element's fill; the default text and an
            // arrow's lie on the page too. The default text lies on every
            // fill, so no one of them says what it is to be.
            Role::Text => {
                let on = match set.element.as_str() {
                    "" | "default" | "arrow" => page,
                    element => find(element, &set.stereotype, Role::Fill),
                };
                let own = !matches!(set.element.as_str(), "" | "default");
                out.extend(
                    on.and_then(|on| pair(set, on, own.then(|| fixed(lines, set, on)).flatten())),
                );
            }
            Role::Line => {
                out.extend(page.and_then(|page| pair(set, page, fixed(lines, set, page))));
            }
            // An element's fill without a text color of its own holds the
            // default text.
            Role::Fill
                if !set.element.is_empty()
                    && find(&set.element, &set.stereotype, Role::Text).is_none() =>
            {
                out.extend(find("default", "", Role::Text).and_then(|text| pair(text, set, None)));
            }
            Role::Fill => {}
        }
    }
    out.sort_by_key(|f| f.line);
    out.dedup();
    out
}

/// `a` on `b`, when they hardly differ.
fn pair(a: &Set, b: &Set, fix: Option<Fix>) -> Option<Faint> {
    let ratio = a.color.contrast(b.color);
    (ratio < LEAST).then(|| Faint {
        line: a.line.max(b.line),
        message: faint(&a.written, &b.written, ratio),
        fix,
    })
}

/// Black or white, whichever reads on `on`, as `#000000` is written or
/// as `#000`.
fn readable(on: Color, short: bool) -> &'static str {
    let black = Color::hex(0x000000).contrast(on) >= Color::hex(0xFFFFFF).contrast(on);
    match (black, short) {
        (true, false) => "#000000",
        (false, false) => "#FFFFFF",
        (true, true) => "#000",
        (false, true) => "#fff",
    }
}

/// `set`'s line with its color written as one that reads on `on`.
fn fixed(lines: &[&str], set: &Set, on: &Set) -> Option<Fix> {
    let line = lines.get(set.line)?;
    let at = line.rfind(&set.value)?;
    let color = readable(on.color, false);
    Some(Fix::replace(
        format!("Write {color} for {}", set.value),
        set.line,
        format!("{}{color}{}", &line[..at], &line[at + set.value.len()..]),
    ))
}

fn faint(a: &str, b: &str, ratio: f32) -> String {
    format!(
        "`{a}` on `{b}` reads at {ratio:.1}:1; under {LEAST:.0}:1 it hardly shows on screen or paper"
    )
}

/// Every color a `skinparam` line or block sets, in order.
fn skinparams(lines: &[&str]) -> Vec<Set> {
    let mut out = Vec::new();
    let mut block: Option<String> = None;
    for (no, raw) in lines.iter().enumerate() {
        let line = raw.trim();
        if line.starts_with('\'') || line.is_empty() {
            continue;
        }
        if let Some(prefix) = &block {
            if line == "}" {
                block = None;
                continue;
            }
            if let Some((key, value)) = split(line) {
                let key = format!("{prefix}{key}");
                let written = format!("skinparam {key} {value}");
                out.extend(set(&key, value, no, written));
            }
            continue;
        }
        let Some(rest) = strip_word(line, "skinparam") else {
            continue;
        };
        if let Some(prefix) = rest.strip_suffix('{') {
            block = Some(prefix.trim().to_owned());
            continue;
        }
        if let Some((key, value)) = split(rest) {
            out.extend(set(key, value, no, format!("skinparam {key} {value}")));
        }
    }
    out
}

/// `line` without its first word, when that is `word` in any case.
fn strip_word<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    let head = line.get(..word.len())?;
    let rest = &line[word.len()..];
    (head.eq_ignore_ascii_case(word) && rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

/// A `key value` pair.
fn split(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(char::is_whitespace)?;
    Some((key, value.trim()))
}

/// The color `key` sets to `value`, if it sets one Omaspec pairs.
fn set(key: &str, value: &str, line: usize, written: String) -> Option<Set> {
    let (key, stereotype) = match key.split_once("<<") {
        Some((key, rest)) => (key, rest.trim_end_matches(">>").trim().to_owned()),
        None => (key, String::new()),
    };
    let key: String = key
        .chars()
        .filter(|c| !matches!(c, '_' | '.') && !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    let (element, role) = [
        ("backgroundcolor", Role::Fill),
        ("fontcolor", Role::Text),
        ("bordercolor", Role::Line),
        ("linecolor", Role::Line),
    ]
    .into_iter()
    .find_map(|(suffix, role)| Some((key.strip_suffix(suffix)?, role)))
    .or_else(|| (key == "arrowcolor").then_some(("arrow", Role::Line)))?;
    let color = parse_color(value).ok()??;
    Some(Set {
        element: element.to_owned(),
        stereotype,
        role,
        color,
        line,
        written,
        value: value.to_owned(),
    })
}

/// The faint pairs of a Mermaid diagram's `classDef`, `style`, and
/// `themeVariables` (in YAML front matter or `%%{init: ...}%%`): a text or
/// line color too close to its fill or page background.
pub fn mermaid(lines: &[&str]) -> Vec<Faint> {
    let mut out = mermaid_theme_vars(lines);
    for (no, raw) in lines.iter().enumerate() {
        let line = raw.trim().trim_end_matches(';');
        let Some(rest) = strip_word(line, "classDef").or_else(|| strip_word(line, "style")) else {
            continue;
        };
        let Some((_, props)) = rest.split_once(char::is_whitespace) else {
            continue;
        };
        let prop = |name: &str| {
            props.split(',').find_map(|p| {
                let (key, value) = p.split_once(':')?;
                (key.trim() == name).then(|| value.trim())
            })
        };
        let (Some(fill), Some(text)) = (prop("fill"), prop("color")) else {
            continue;
        };
        let (Ok(Some(f)), Ok(Some(t))) = (parse_color(fill), parse_color(text)) else {
            continue;
        };
        let ratio = t.contrast(f);
        if ratio < LEAST {
            // The text's color, where `color:` stands as a key of its own.
            let fix = raw
                .match_indices("color:")
                .find(|&(at, _)| {
                    raw[..at]
                        .chars()
                        .next_back()
                        .is_none_or(|c| c == ',' || c.is_whitespace())
                        && raw[at + 6..].trim_start().starts_with(text)
                })
                .map(|(at, _)| {
                    let start = at + 6 + (raw[at + 6..].len() - raw[at + 6..].trim_start().len());
                    let color = readable(f, true);
                    Fix::replace(
                        format!("Write color:{color}"),
                        no,
                        format!("{}{color}{}", &raw[..start], &raw[start + text.len()..]),
                    )
                });
            out.push(Faint {
                line: no,
                message: faint(&format!("color:{text}"), &format!("fill:{fill}"), ratio),
                fix,
            });
        }
    }
    out.sort_by_key(|f| f.line);
    out.dedup();
    out
}

#[derive(Clone)]
struct ThemeVar {
    line: usize,
    raw: String,
    color: Color,
}

/// Inspects Mermaid YAML front matter (`--- ... ---`) and `%%{init: ...}%%`
/// directives for faint `themeVariables` pairs (REQ-245 / Mermaid #9565).
fn mermaid_theme_vars(lines: &[&str]) -> Vec<Faint> {
    let joined = lines.join("\n");
    let (body, offset) = crate::lang::mermaid_body(&joined);
    let mut theme_name = String::from("default");
    let mut vars: std::collections::BTreeMap<String, ThemeVar> = std::collections::BTreeMap::new();

    for setting in crate::settings::front(body)
        .into_iter()
        .chain(crate::settings::init(body))
    {
        if setting.path.len() == 1
            && setting.path[0] == "theme"
            && let Some(t) = setting.value.as_str()
        {
            theme_name = t.to_ascii_lowercase();
        } else if setting.path.len() == 2
            && setting.path[0] == "themeVariables"
            && let Some(raw) = setting.value.as_str()
            && let Ok(Some(color)) = parse_color(raw)
        {
            vars.insert(
                setting.path[1].clone(),
                ThemeVar {
                    line: setting.line + offset,
                    raw: raw.to_owned(),
                    color,
                },
            );
        }
    }

    if vars.is_empty() {
        return Vec::new();
    }

    let (
        def_bg,
        def_bg_name,
        def_cluster,
        def_cluster_name,
        def_primary,
        def_primary_name,
        def_text,
    ) = match theme_name.as_str() {
        "dark" => (
            Color::hex(0x333333),
            "dark theme background",
            Color::hex(0x302f3d),
            "dark theme clusterBkg",
            Color::hex(0x1f2020),
            "dark theme primaryColor",
            Some(Color::hex(0xcccccc)),
        ),
        "forest" => (
            Color::WHITE,
            "forest theme background",
            Color::hex(0xffffde),
            "forest theme clusterBkg",
            Color::hex(0xcde498),
            "forest theme primaryColor",
            None,
        ),
        "neutral" => (
            Color::WHITE,
            "neutral theme background",
            Color::hex(0xf4f4f4),
            "neutral theme clusterBkg",
            Color::hex(0xeeeeee),
            "neutral theme primaryColor",
            None,
        ),
        "base" => (
            Color::WHITE,
            "base theme background",
            Color::hex(0xffffde),
            "base theme clusterBkg",
            Color::hex(0xfff4dd),
            "base theme primaryColor",
            None,
        ),
        _ => (
            Color::WHITE,
            "theme background",
            Color::hex(0xffffde),
            "theme clusterBkg",
            Color::hex(0xececff),
            "theme primaryColor",
            None,
        ),
    };

    let (bg_color, bg_label, bg_line) = match vars.get("background") {
        Some(v) => (v.color, format!("background {}", v.raw), v.line),
        None => (def_bg, def_bg_name.to_owned(), 0),
    };
    let (cluster_color, cluster_label, cluster_line) = match vars.get("clusterBkg") {
        Some(v) => (v.color, format!("clusterBkg {}", v.raw), v.line),
        None => (def_cluster, def_cluster_name.to_owned(), 0),
    };
    let (primary_color, primary_label, primary_line) = match vars.get("primaryColor") {
        Some(v) => (v.color, format!("primaryColor {}", v.raw), v.line),
        None => (def_primary, def_primary_name.to_owned(), 0),
    };

    let mut out = Vec::new();
    if let Some(pt) = vars.get("primaryTextColor") {
        let on_primary = pt.color.contrast(primary_color);
        if on_primary < LEAST {
            out.push(Faint {
                line: pt.line.max(primary_line),
                message: faint(
                    &format!("primaryTextColor {}", pt.raw),
                    &primary_label,
                    on_primary,
                ),
                fix: None,
            });
        } else {
            // REQ-245 / Mermaid #9565: even when `primaryTextColor` reads on a
            // dark `primaryColor`, Mermaid's `base` (and light) themes also
            // apply it to titles outside nodes (subgraphs, namespaces, Gantt
            // sections) unless a readable `textColor` (explicit or theme
            // default, as in `theme: dark`) is available.
            let effective_text = vars.get("textColor").map(|v| v.color).or(def_text);
            let text_ok = effective_text.is_some_and(|tc| {
                tc.contrast(bg_color) >= LEAST && tc.contrast(cluster_color) >= LEAST
            });
            if !text_ok {
                let on_bg = pt.color.contrast(bg_color);
                let on_cluster = pt.color.contrast(cluster_color);
                if on_bg < LEAST {
                    out.push(Faint {
                        line: pt.line.max(bg_line),
                        message: faint(&format!("primaryTextColor {}", pt.raw), &bg_label, on_bg),
                        fix: None,
                    });
                } else if on_cluster < LEAST {
                    out.push(Faint {
                        line: pt.line.max(cluster_line),
                        message: faint(
                            &format!("primaryTextColor {}", pt.raw),
                            &cluster_label,
                            on_cluster,
                        ),
                        fix: None,
                    });
                }
            }
        }
    }
    if let Some(tc) = vars.get("textColor") {
        let on_bg = tc.color.contrast(bg_color);
        let on_cluster = tc.color.contrast(cluster_color);
        if on_bg < LEAST {
            out.push(Faint {
                line: tc.line.max(bg_line),
                message: faint(&format!("textColor {}", tc.raw), &bg_label, on_bg),
                fix: None,
            });
        } else if on_cluster < LEAST {
            out.push(Faint {
                line: tc.line.max(cluster_line),
                message: faint(&format!("textColor {}", tc.raw), &cluster_label, on_cluster),
                fix: None,
            });
        }
    }
    if let Some(lc) = vars.get("lineColor") {
        let ratio = lc.color.contrast(bg_color);
        if ratio < LEAST {
            out.push(Faint {
                line: lc.line.max(bg_line),
                message: faint(&format!("lineColor {}", lc.raw), &bg_label, ratio),
                fix: None,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(code: &str) -> Vec<&str> {
        code.lines().collect()
    }

    #[test]
    fn a_text_close_to_its_fill_is_named_where_the_second_color_is_set() {
        let code = "@startuml\nskinparam stateBackgroundColor #EEEEEE\nskinparam stateFontColor #DDDDDD\n[*] --> Idle\n@enduml\n";
        let found = plantuml(&lines(code));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].line, 2);
        assert!(
            found[0]
                .message
                .starts_with("`skinparam stateFontColor #DDDDDD` on `skinparam stateBackgroundColor #EEEEEE` reads at 1.2:1"),
            "{}",
            found[0].message
        );
    }

    #[test]
    fn blocks_stereotypes_the_default_text_and_the_page_count_too() {
        let code = "\
@startuml
skinparam backgroundColor black
skinparam class {
  BackgroundColor<<Faint>> LightGray
  FontColor<<Faint>> Silver
  BackgroundColor White
}
skinparam defaultFontColor #222222
skinparam ArrowColor #111111
@enduml
";
        let found = plantuml(&lines(code));
        let at: Vec<usize> = found.iter().map(|f| f.line).collect();
        // Silver on light gray; the default text on the black page; the
        // arrow on it too. The default text on the white class reads.
        assert_eq!(at, [4, 7, 8], "{found:?}");
    }

    #[test]
    fn colors_that_differ_enough_or_are_not_colors_are_left_alone() {
        let code = "@startuml\nskinparam stateBackgroundColor White\nskinparam stateFontColor #767676\nskinparam stateBorderColor #FF0000/#00FF00\n@enduml\n";
        assert!(plantuml(&lines(code)).is_empty());
    }

    #[test]
    fn a_mermaid_class_or_style_with_a_text_close_to_its_fill() {
        let code = "flowchart LR\n  A --> B\n  classDef soft fill:#f9f9f9,stroke:#333,color:#eeeeee;\n  style B fill:#000,color:#fff\n";
        let found = mermaid(&lines(code));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].line, 2);
        assert!(
            found[0]
                .message
                .starts_with("`color:#eeeeee` on `fill:#f9f9f9`")
        );
    }

    #[test]
    fn req_245_base_theme_with_light_primary_text_is_reported_as_faint() {
        let code = "\
---
config:
  theme: base
  themeVariables:
    primaryColor: \"#1e3a5f\"
    primaryTextColor: \"#ffffff\"
---
flowchart TD
  subgraph S [\"Services\"]
    A --> B
  end
";
        let found = mermaid(&lines(code));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].line, 5);
        assert!(
            found[0]
                .message
                .contains("`primaryTextColor #ffffff` on `base theme background`"),
            "{}",
            found[0].message
        );
        // Setting a dark background or dark `textColor` clears the finding.
        let with_dark_bg = "\
---
config:
  theme: base
  themeVariables:
    background: \"#111827\"
    clusterBkg: \"#1f2937\"
    primaryColor: \"#1e3a5f\"
    primaryTextColor: \"#ffffff\"
---
flowchart TD
  subgraph S [\"Services\"]
    A --> B
  end
";
        assert!(mermaid(&lines(with_dark_bg)).is_empty());
        // `%%{init}%%` directives are checked the same way.
        let init = "%%{init: {\"theme\": \"base\", \"themeVariables\": {\"primaryColor\": \"#1e3a5f\", \"primaryTextColor\": \"#ffffff\"}}}%%\ngantt\n  section Alpha\n  A :2026-01-01, 2d\n";
        let found_init = mermaid(&lines(init));
        assert_eq!(found_init.len(), 1, "{found_init:?}");
        assert_eq!(found_init[0].line, 0);

        // Fenced diagram with unquoted hex colors is checked on the real line.
        let fenced = "```mermaid\n---\nconfig:\n  theme: base\n  themeVariables:\n    primaryColor: #1e3a5f\n    primaryTextColor: #ffffff\n---\nflowchart LR\n  A --> B\n```\n";
        let found_fenced = mermaid(&lines(fenced));
        assert_eq!(found_fenced.len(), 1, "{found_fenced:?}");
        assert_eq!(found_fenced[0].line, 6);

        // Valid `theme: dark` with light primaryColor + dark primaryTextColor is NOT a false positive.
        let valid_dark = "\
---
config:
  theme: dark
  themeVariables:
    primaryColor: \"#fef08a\"
    primaryTextColor: \"#111827\"
---
flowchart TD
  A[Warning] --> B[Done]
";
        assert!(
            mermaid(&lines(valid_dark)).is_empty(),
            "{:?}",
            mermaid(&lines(valid_dark))
        );

        // Deeply nested JSON5 hidden behind a comment with an apostrophe stays stack-safe.
        let evil = format!(
            "%%{{init: // don't\n{}1{}}}%%\nflowchart LR\n  A --> B\n",
            "{\"a\":".repeat(500),
            "}".repeat(500)
        );
        assert!(mermaid(&lines(&evil)).is_empty());
    }
}
