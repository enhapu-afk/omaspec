//! Standalone PlantUML reference pages (`colors`, `skinparameters`,
//! `listopeniconic`, `listsprite`, `stdlib`, `version`, `license`,
//! `listfonts`, `help`) and `@startcreole` documents.

use std::collections::HashMap;

use crate::Declined;
use crate::annotations::Annotations;
use crate::color::{self, Color};
use crate::common::Frame;
use crate::icons::sprite::Sprite;
use crate::map::Map;
use crate::own_skin::Skin;
use crate::source::Line;
use crate::svg::{Align, Canvas, Layer, Stroke};
use crate::text::{Block, Family, Font, Style};

fn plain(text: &str, font: Font, family: Family) -> Block {
    crate::text::styled(
        vec![vec![(text.to_owned(), Style::from(font))]],
        font,
        family,
    )
}

fn measure(text: &str, font: Font, family: Family) -> Block {
    crate::measure_text(text, font, family).unwrap_or_else(|_| plain(text, font, family))
}

const MARGIN: f32 = 12.0;
const PAD: f32 = 10.0;
const GAP: f32 = 8.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    pub frame: Frame,
    pub page: Page,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Page {
    Colors {
        filter: Option<String>,
        line: usize,
    },
    SkinParameters {
        filter: Option<String>,
        line: usize,
    },
    OpenIconic {
        filter: Option<String>,
        line: usize,
    },
    Sprites {
        entries: Vec<(String, usize, usize, String)>,
        line: usize,
    },
    Stdlib {
        line: usize,
    },
    Info {
        title: String,
        rows: Vec<String>,
        line: usize,
    },
    Creole {
        paragraphs: Vec<(usize, String)>,
    },
}

const COMMANDS: &[&str] = &[
    "colors",
    "skinparameters",
    "listopeniconic",
    "listsprite",
    "listsprites",
    "stdlib",
    "version",
    "license",
    "listfonts",
    "checkversion",
    "donors",
];

/// Whether `deciding` is a standalone PlantUML command page.
pub fn is_page(deciding: &[Line]) -> bool {
    let [only] = deciding else {
        return false;
    };
    let mut words = only.text.split_whitespace();
    let Some(first) = words.next() else {
        return false;
    };
    let lower = first.to_ascii_lowercase();
    if COMMANDS.contains(&lower.as_str()) {
        return match lower.as_str() {
            "colors" | "skinparameters" | "listopeniconic" | "listfonts" => words.count() <= 1,
            _ => words.next().is_none(),
        };
    }
    if lower == "help" {
        return words.count() <= 1;
    }
    false
}

pub fn parse(
    lines: &[Line],
    sprites: Option<&HashMap<String, Sprite>>,
) -> Result<Diagram, Declined> {
    let mut frame = Frame::default();
    let mut page: Option<Page> = None;
    let mut at = 0;
    while at < lines.len() {
        if let Some(next) = frame.line(lines, at)? {
            at = next;
            continue;
        }
        let line = lines[at];
        if page.is_some() {
            return Err(Declined::at(
                line.no,
                "a standalone page command takes no diagram elements beside it",
            ));
        }
        let mut words = line.text.split_whitespace();
        let cmd = words.next().unwrap_or_default().to_ascii_lowercase();
        let arg = words.next().map(str::to_owned);
        page = Some(match cmd.as_str() {
            "colors" => Page::Colors {
                filter: arg,
                line: line.no,
            },
            "skinparameters" => Page::SkinParameters {
                filter: arg,
                line: line.no,
            },
            "listopeniconic" => Page::OpenIconic {
                filter: arg,
                line: line.no,
            },
            "listsprite" | "listsprites" => {
                let mut entries: Vec<(String, usize, usize, String)> = sprites
                    .map(|map| {
                        map.iter()
                            .map(|(name, s)| {
                                let hex: String = s
                                    .levels
                                    .iter()
                                    .map(|&v| {
                                        char::from_digit(u32::from(v.min(15)), 16).unwrap_or('0')
                                    })
                                    .collect();
                                (name.clone(), s.width, s.height, hex)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                entries.sort_by(|a, b| a.0.cmp(&b.0));
                Page::Sprites {
                    entries,
                    line: line.no,
                }
            }
            "stdlib" => Page::Stdlib { line: line.no },
            "version" | "checkversion" => Page::Info {
                title: "Omaspec Native PlantUML Engine".to_owned(),
                rows: vec![
                    format!("Version: {}", env!("CARGO_PKG_VERSION")),
                    "Mode: Offline native Rust engine (no network, no JVM required)".to_owned(),
                    "Bundled libraries: C4-PlantUML, ArchiMate, OpenIconic".to_owned(),
                ],
                line: line.no,
            },
            "license" | "donors" => Page::Info {
                title: "Omaspec License".to_owned(),
                rows: vec![
                    "Omaspec native engine — open-source software.".to_owned(),
                    "Draws PlantUML and Mermaid diagrams locally without network access."
                        .to_owned(),
                ],
                line: line.no,
            },
            "listfonts" => Page::Info {
                title: "Built-in Diagram Faces".to_owned(),
                rows: vec![
                    "Inter (default sans-serif)".to_owned(),
                    "Liberation Sans".to_owned(),
                    "Liberation Mono".to_owned(),
                    "Liberation Serif".to_owned(),
                    "Excalifont (handwritten sketch)".to_owned(),
                ],
                line: line.no,
            },
            "help" => Page::Info {
                title: match arg.as_deref() {
                    Some("themes") => "Built-in PlantUML Themes".to_owned(),
                    _ => "PlantUML Standalone Commands".to_owned(),
                },
                rows: match arg.as_deref() {
                    Some("themes") => vec![
                        "plain · dark · cerulean · mars · vibrant · hacker".to_owned(),
                        "blueprint · minty · sandstone · sketchy-outline · mono".to_owned(),
                    ],
                    _ => vec![
                        "@startuml · @startmindmap · @startwbs · @startgantt".to_owned(),
                        "@startjson · @startyaml · @startnwdiag · @startsalt".to_owned(),
                        "@startebnf · @startregex · @startmath · @startlatex · @startcreole"
                            .to_owned(),
                    ],
                },
                line: line.no,
            },
            _ => {
                return Err(Declined::at(
                    line.no,
                    format!("unknown standalone command `{cmd}`"),
                ));
            }
        });
        at += 1;
    }
    let Some(page) = page else {
        return Err(Declined::at(0, "empty standalone page"));
    };
    Ok(Diagram { frame, page })
}

/// Parses `@startcreole` … `@endcreole`.
pub fn parse_creole(lines: &[Line]) -> Result<Diagram, Declined> {
    let mut paragraphs: Vec<(usize, String)> = Vec::new();
    for line in lines {
        if line.blank_before > 0 || paragraphs.is_empty() || is_block_boundary(line.text) {
            paragraphs.push((line.no, line.text.to_owned()));
        } else if let Some((_, prev)) = paragraphs.last_mut() {
            if is_block_boundary(prev.lines().last().unwrap_or_default()) {
                paragraphs.push((line.no, line.text.to_owned()));
            } else {
                prev.push('\n');
                prev.push_str(line.text);
            }
        }
    }
    Ok(Diagram {
        frame: Frame::default(),
        page: Page::Creole { paragraphs },
    })
}

fn is_block_boundary(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with('=')
        || t.starts_with('*')
        || t.starts_with('#')
        || t.starts_with('|')
        || t.starts_with("----")
        || t.starts_with("====")
        || t.starts_with("....")
        || t.starts_with("~~~~")
}

pub fn draw_mapped(diagram: &Diagram) -> Result<(String, Map), Declined> {
    let skin = Skin::from_params(&diagram.frame.skinparams)?;
    let mut canvas = Canvas::new(&skin.font_name, skin.monochrome);
    canvas.sketch(skin.sketch);
    canvas.shadows(skin.shadow);
    if let Some(scale) = diagram.frame.scale {
        canvas.scale(scale);
    }
    let family = canvas.family();
    let notes = Annotations::new(
        &diagram.frame,
        [skin.title, skin.header, skin.footer, skin.caption],
        family,
    )?;
    let top = notes.top();
    match &diagram.page {
        Page::Colors { filter, line } => {
            draw_colors(&mut canvas, &skin, family, top, filter.as_deref(), *line)
        }
        Page::SkinParameters { filter, line } => {
            draw_skinparams(&mut canvas, &skin, family, top, filter.as_deref(), *line)
        }
        Page::OpenIconic { filter, line } => {
            draw_openiconic(&mut canvas, &skin, family, top, filter.as_deref(), *line)
        }
        Page::Sprites { entries, line } => {
            draw_sprites(&mut canvas, &skin, family, top, entries, *line)
        }
        Page::Stdlib { line } => draw_stdlib(&mut canvas, &skin, family, top, *line),
        Page::Info { title, rows, line } => {
            draw_info(&mut canvas, &skin, family, top, title, rows, *line)
        }
        Page::Creole { paragraphs } => draw_creole(&mut canvas, &skin, family, top, paragraphs)?,
    }
    notes.draw(&mut canvas);
    let map = canvas.place(Map::default(), MARGIN);
    Ok((canvas.finish(MARGIN, skin.background), map))
}

fn draw_colors(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    top: f32,
    filter: Option<&str>,
    line: usize,
) {
    let all = color::named_colors();
    let filter_lc = filter.map(|s| s.trim_start_matches('#').to_ascii_lowercase());
    let mut items: Vec<(String, Color)> = all
        .iter()
        .filter(|(name, _)| {
            filter_lc
                .as_ref()
                .is_none_or(|q| name.to_ascii_lowercase().contains(q))
        })
        .map(|&(name, rgb)| (name.to_owned(), Color::hex(rgb)))
        .collect();
    if items.is_empty()
        && let Some(raw) = filter
        && let Ok(Some(base)) = color::parse(raw)
    {
        for step in 0..12 {
            let t = step as f32 / 11.0;
            let shade = if t < 0.5 {
                Color::WHITE.mix(base, t * 2.0)
            } else {
                base.mix(Color::BLACK, (t - 0.5) * 1.6)
            };
            items.push((shade.to_string(), shade));
        }
    }
    let cols = 5usize.min(items.len().max(1));
    let cell_w = 138.0;
    let cell_h = 22.0;
    let border = Stroke::new(skin.card_border, 0.75);
    for (idx, (name, swatch)) in items.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let x = (col as f32) * (cell_w + 6.0);
        let y = top + (row as f32) * (cell_h + 4.0);
        canvas.rect(
            Layer::Frames,
            (x, y, cell_w, cell_h),
            3.0,
            Some(*swatch),
            Some(border),
        );
        let ink = if swatch.is_dark() {
            Color::WHITE
        } else {
            Color::BLACK
        };
        let label = plain(name, Font::new(10.5, ink), family);
        let ly = y + (cell_h - label.height) * 0.5;
        if idx == 0 {
            let tied = label.written_on(line);
            canvas.text(Layer::Front, &tied, (x + cell_w * 0.5, ly), Align::Center);
        } else {
            canvas.text(Layer::Front, &label, (x + cell_w * 0.5, ly), Align::Center);
        }
    }
}

const SKINPARAM_LIST: &[(&str, &str)] = &[
    (
        "Common",
        "backgroundColor, defaultFontName, defaultFontSize, defaultFontColor, monochrome, shadowing, handwritten, roundCorner, Padding, Margin, linetype",
    ),
    (
        "Sequence",
        "sequenceArrowThickness, sequenceLifeLineBorderColor, participantBackgroundColor, sequenceGroupBorderColor, sequenceMessageAlign, responseMessageBelowArrow",
    ),
    (
        "State",
        "stateBackgroundColor, stateBorderColor, stateFontName, stateFontSize, stateAttributeFontColor",
    ),
    (
        "Activity",
        "activityBackgroundColor, activityBorderColor, activityDiamondBackgroundColor, activityBarColor, swimlaneBorderColor",
    ),
    (
        "Class & Component",
        "classBackgroundColor, classBorderColor, classAttributeIconSize, componentStyle, packageStyle, actorStyle",
    ),
    (
        "Timing & Gantt",
        "timingFontName, conciseBackgroundColor, robustBackgroundColor, ganttBackgroundColor",
    ),
    (
        "MindMap & WBS",
        "mindmapDiagram, wbsDiagram, HyperlinkColor, legendBackgroundColor, titleFontSize",
    ),
];

fn draw_skinparams(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    top: f32,
    filter: Option<&str>,
    line: usize,
) {
    let q = filter.map(str::to_ascii_lowercase);
    let mut rows = Vec::new();
    for &(group, params) in SKINPARAM_LIST {
        if q.as_ref().is_none_or(|f| {
            group.to_ascii_lowercase().contains(f) || params.to_ascii_lowercase().contains(f)
        }) {
            rows.push(format!("**{group}**: {params}"));
        }
    }
    if rows.is_empty() {
        rows.push(format!(
            "No skinparameters matching `{}`",
            filter.unwrap_or_default()
        ));
    }
    draw_info(
        canvas,
        skin,
        family,
        top,
        "Supported Skinparameters",
        &rows,
        line,
    );
}

fn draw_openiconic(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    top: f32,
    filter: Option<&str>,
    line: usize,
) {
    let q = filter.map(str::to_ascii_lowercase);
    let names: Vec<&str> = crate::icons::open_iconic_names()
        .filter(|name| q.as_ref().is_none_or(|f| name.contains(f)))
        .collect();
    let cols = 5usize;
    let col_w = 152.0;
    let row_h = 20.0;
    let ink = skin.ink_on(skin.paper());
    let font = Font::new(11.0, ink);
    for (idx, name) in names.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let x = (col as f32) * col_w;
        let y = top + (row as f32) * row_h;
        let markup = format!("<&{name}> {name}");
        let block = if idx == 0 {
            measure(&markup, font, family).written_on(line)
        } else {
            measure(&markup, font, family)
        };
        canvas.text(Layer::Front, &block, (x + 4.0, y), Align::Left);
    }
    if names.is_empty() {
        let msg = plain("No matching OpenIconic icons", font, family).written_on(line);
        canvas.text(Layer::Front, &msg, (4.0, top), Align::Left);
    }
}

fn draw_sprites(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    top: f32,
    entries: &[(String, usize, usize, String)],
    line: usize,
) {
    let ink = skin.ink_on(skin.paper());
    let head = measure("**Defined Sprites**", Font::new(13.0, ink), family).written_on(line);
    canvas.text(Layer::Front, &head, (PAD, top), Align::Left);
    let mut y = top + head.height + GAP;
    if entries.is_empty() {
        let empty = plain("(no sprites defined)", Font::new(11.5, ink), family);
        canvas.text(Layer::Front, &empty, (PAD, y), Align::Left);
        return;
    }
    for (name, w, h, hex) in entries {
        let markup = format!("<$:{w}x{h}:{hex}>  `${name}` ({w}×{h})");
        let row = measure(&markup, Font::new(12.0, ink), family);
        canvas.text(Layer::Front, &row, (PAD, y), Align::Left);
        y += row.height + 6.0;
    }
}

fn draw_stdlib(canvas: &mut Canvas, skin: &Skin, family: Family, top: f32, line: usize) {
    let rows = vec![
        "**C4** — native offline (`!include <C4/C4_Container>` etc.)".to_owned(),
        "**archimate** — native offline (`!include <archimate/Archimate>`)".to_owned(),
        "**OpenIconic** — built-in `<&icon>` vector icons".to_owned(),
        "External icon packs (`awslib`, `azure`, `kubernetes`, `tupadr3`, `office`, `osa`) stay with Java PlantUML offline.".to_owned(),
    ];
    draw_info(
        canvas,
        skin,
        family,
        top,
        "Standard Library Overview",
        &rows,
        line,
    );
}

fn draw_info(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    top: f32,
    title: &str,
    rows: &[String],
    line: usize,
) {
    let fill = skin.card;
    let ink = skin.ink_on(fill);
    let head = plain(title, Font::new(13.5, ink).bold(), family).written_on(line);
    let blocks: Vec<Block> = rows
        .iter()
        .map(|r| measure(r, Font::new(11.5, ink), family))
        .collect();
    let inner_w = blocks
        .iter()
        .map(|b| b.width)
        .fold(head.width, f32::max)
        .max(220.0);
    let inner_h = head.height
        + GAP
        + blocks.iter().map(|b| b.height).sum::<f32>()
        + (blocks.len().saturating_sub(1) as f32) * 5.0;
    let w = inner_w + PAD * 2.0;
    let h = inner_h + PAD * 2.0;
    canvas.rect(
        Layer::Frames,
        (0.0, top, w, h),
        skin.round,
        Some(fill),
        Some(Stroke::new(skin.card_border, 1.0)),
    );
    let mut y = top + PAD;
    canvas.text(Layer::Front, &head, (PAD, y), Align::Left);
    y += head.height + GAP;
    for block in &blocks {
        canvas.text(Layer::Front, block, (PAD, y), Align::Left);
        y += block.height + 5.0;
    }
}

fn draw_creole(
    canvas: &mut Canvas,
    skin: &Skin,
    family: Family,
    top: f32,
    paragraphs: &[(usize, String)],
) -> Result<(), Declined> {
    let fill = skin.paper();
    let ink = skin.ink_on(fill);
    let font = Font::new(12.5, ink);
    let blocks: Vec<Block> = paragraphs
        .iter()
        .map(|(line, text)| {
            crate::measure_text(text, font, family)
                .map(|b| b.written_on(*line))
                .map_err(|reason| Declined::at(*line, reason))
        })
        .collect::<Result<_, _>>()?;
    let inner_w = blocks.iter().map(|b| b.width).fold(160.0_f32, f32::max);
    let inner_h = blocks.iter().map(|b| b.height).sum::<f32>()
        + (blocks.len().saturating_sub(1) as f32) * GAP;
    let w = inner_w + PAD * 2.0;
    let h = inner_h.max(20.0) + PAD * 2.0;
    canvas.rect(
        Layer::Frames,
        (0.0, top, w, h),
        skin.round,
        Some(skin.card),
        Some(Stroke::new(skin.card_border, 1.0)),
    );
    let prev = canvas.across(Some((PAD, w - PAD)));
    let mut y = top + PAD;
    for block in &blocks {
        canvas.text(Layer::Front, block, (PAD, y), Align::Left);
        y += block.height + GAP;
    }
    canvas.across(prev);
    Ok(())
}
