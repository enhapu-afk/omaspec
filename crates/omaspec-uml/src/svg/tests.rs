use super::*;

/// What a canvas draws for each part lies in groups of that part, on
/// each layer, balanced with the links and groups inside them; the
/// ground is the rest.
#[test]
fn parts_are_groups_of_their_own_on_every_layer() {
    let mut canvas = Canvas::new("sans-serif", false);
    let ink = Stroke::new(Color::BLACK, 1.0);
    canvas.rect(
        Layer::Background,
        (0.0, 0.0, 5.0, 5.0),
        0.0,
        None,
        Some(ink),
    );
    canvas.part("Brewing", |canvas| {
        canvas.rect(
            Layer::Frames,
            (10.0, 10.0, 80.0, 60.0),
            8.0,
            None,
            Some(ink),
        );
        canvas.part("Grinding", |canvas| {
            canvas.rect(
                Layer::Frames,
                (20.0, 30.0, 30.0, 20.0),
                8.0,
                None,
                Some(ink),
            );
        });
        let link = Link {
            url: "next.puml".into(),
            tooltip: None,
        };
        canvas.linked(Some(&link), &[Layer::Front], |canvas| {
            canvas.line(Layer::Front, (10.0, 20.0), (90.0, 20.0), ink);
        });
    });
    canvas.part("start-Brewing", |canvas| {
        canvas.line(Layer::Front, (0.0, 0.0), (1.0, 1.0), ink);
    });
    let svg = canvas.finish(4.0, None);
    assert_eq!(
        svg.matches("<g").count(),
        svg.matches("</g>").count(),
        "{svg}"
    );
    assert_eq!(
        svg.matches("<a ").count(),
        svg.matches("</a>").count(),
        "{svg}"
    );
    let named: Vec<String> = part_groups(&svg)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(named, ["Brewing", "Grinding", "Brewing", "start-Brewing"]);
    // Brewing's group of its frame holds its own box, not Grinding's.
    let brewing = &svg[svg
        .find(&format!(r#"class="{}""#, part_id("Brewing")))
        .unwrap()..];
    let brewing = &brewing[..brewing.find("</g>").unwrap()];
    assert_eq!(brewing.matches("<rect").count(), 1, "{brewing}");
    // The ground keeps what no part drew.
    let ground = without_parts(&svg).unwrap();
    assert!(!ground.contains(PART), "{ground}");
    assert_eq!(ground.matches("<rect").count(), 1, "{ground}");
    // As a file shows it: the same drawing, no groups of parts.
    let shown = unmarked(&svg);
    assert!(!shown.contains(PART), "{shown}");
    assert_eq!(shown.matches("<rect").count(), 3, "{shown}");
    assert_eq!(shown.matches("<g").count(), shown.matches("</g>").count());
    // Drawn inside another picture's note, a picture has no groups of
    // parts: its names are not the picture's.
    let inner = crate::embedded::within(Vec::new(), || {
        crate::embedded::picture("", &["[*] --> Brewing", "Brewing --> [*]"])
    })
    .expect("a picture inside");
    assert!(!inner.body.contains(PART), "{}", inner.body);
}

/// A part drawn within a link opened within another part is drawn as
/// that one: the link closes inside its group.
#[test]
fn a_part_within_a_link_keeps_the_groups_whole() {
    let mut canvas = Canvas::new("sans-serif", false);
    let ink = Stroke::new(Color::BLACK, 1.0);
    let link = Link {
        url: "next.puml".into(),
        tooltip: None,
    };
    canvas.part("A", |canvas| {
        canvas.linked(Some(&link), &[Layer::Front], |canvas| {
            canvas.part("B", |canvas| {
                canvas.line(Layer::Front, (0.0, 0.0), (9.0, 9.0), ink);
            });
        });
    });
    let svg = canvas.finish(4.0, None);
    let a = svg.find("<a ").unwrap();
    let close = svg.find("</a>").unwrap();
    // Between the link's opening and its close, no group opens or
    // closes: B is drawn as A.
    assert!(
        !svg[a..close].contains("<g") && !svg[a..close].contains("</g>"),
        "{svg}"
    );
    assert!(has_parts(&svg) && !svg.contains(r#"class="B""#), "{svg}");
    assert!(!has_parts(r#"<text class="x">part-of</text>"#));
}

#[test]
fn a_part_s_name_is_read_back_from_its_group() {
    // A name as the drawers give it is its class, and read back so.
    let name = element("state", "Ready → Brewing");
    assert_eq!(name, "state-Ready_20__2192__20_Brewing");
    assert_eq!(part_id(&name), name);
    assert_eq!(part_name(&part_id(&name)), Some(name));
    // A character no id holds is written as an element's would be.
    assert_eq!(part_id("a b"), "a_20_b");
    assert_eq!(part_name(""), None);
}

/// Another engine's groups have classes too (mmdr's `node`, the Java
/// PlantUML's `entity`): only a picture whose root says Omaspec marked
/// its parts has any, and the others are read and left as they are.
#[test]
fn only_omaspec_s_own_groups_are_parts() {
    let other = r#"<svg xmlns="http://www.w3.org/2000/svg"><g class="node" transform="translate(4,5)"><rect width="3" height="3"/></g></svg>"#;
    assert!(!has_parts(other));
    assert!(part_groups(other).is_empty());
    assert_eq!(numbered(other), other);
    assert_eq!(without_parts(other), None);
    assert_eq!(unmarked(other), other);
    let own = other.replace("<svg ", &format!("<svg {MARKED} "));
    assert!(has_parts(&own));
    assert_eq!(part_groups(&own)[0].0, "node");
}

/// Each group of a part carries its name as a class; the first group of
/// its shape carries it as its id too, its shadow none (docs/adr/0037).
#[test]
fn a_part_s_first_group_is_named_by_its_id() {
    let mut canvas = Canvas::new("sans-serif", false);
    canvas.shadows(true);
    let ink = Stroke::new(Color::BLACK, 1.0);
    canvas.part("Idle", |canvas| {
        canvas.rect(
            Layer::Frames,
            (0.0, 0.0, 40.0, 20.0),
            4.0,
            Some(Color::WHITE),
            Some(ink),
        );
        canvas.line(Layer::Front, (0.0, 0.0), (9.0, 9.0), ink);
    });
    let svg = canvas.finish(4.0, None);
    assert_eq!(svg.matches(r#"class="Idle""#).count(), 3, "{svg}");
    assert_eq!(svg.matches(r#"id="Idle""#).count(), 1, "{svg}");
    let named = svg.find(r#"id="Idle""#).unwrap();
    let shadow = svg.find(r#"opacity="0.22""#).unwrap();
    let shape = svg[shadow..].find(PART).unwrap() + shadow;
    assert!(named > shape, "the shadow is no shape: {svg}");
    assert_eq!(part_groups(&svg).len(), 3);
}
use crate::text::{Font, block};

#[test]
fn the_lines_layer_is_a_group_of_its_own_that_can_be_left_out() {
    let mut c = Canvas::new("sans-serif", false);
    c.rect(
        Layer::Frames,
        (0.0, 0.0, 20.0, 10.0),
        0.0,
        Some(Color::WHITE),
        None,
    );
    c.begin_group(Layer::Lines, "wire");
    c.polyline(
        Layer::Lines,
        &[(0.0, 5.0), (30.0, 5.0)],
        Stroke::new(Color::BLACK, 1.0),
    );
    c.end_group(Layer::Lines);
    c.polygon(
        Layer::Lines,
        &[(30.0, 5.0), (26.0, 2.0), (26.0, 8.0)],
        Some(Color::BLACK),
        None,
    );
    c.rect(
        Layer::Front,
        (40.0, 0.0, 5.0, 5.0),
        0.0,
        Some(Color::BLACK),
        None,
    );
    let svg = c.finish(0.0, None);
    assert!(
        svg.contains(r#"<g id="lines"><g id="wire"><polyline"#),
        "{svg}"
    );
    let bare = without_lines(&svg).expect("has lines");
    assert!(
        !bare.contains("<polyline") && !bare.contains("<polygon"),
        "{bare}"
    );
    assert!(
        bare.contains("<rect x=\"0\"") && bare.contains("<rect x=\"40\""),
        "{bare}"
    );
    assert_eq!(bare.matches("<g").count(), bare.matches("</g>").count());
    assert!(without_lines("<svg><g><rect/></g></svg>").is_none());
}

#[test]
fn numbers_are_short() {
    assert_eq!(n(1.0), "1");
    assert_eq!(n(1.256), "1.26");
    assert_eq!(n(-0.001), "0");
    assert_eq!(n(f32::NAN), "0");
}

#[test]
fn a_box_casts_a_shadow_under_its_layer_and_a_mark_none() {
    let ink = Color(0, 0, 0);
    let white = Some(Color(255, 255, 255));
    let draw = |shadows: bool| {
        let mut canvas = Canvas::new("sans-serif", false);
        canvas.shadows(shadows);
        let stroke = Some(Stroke::new(ink, 1.0));
        canvas.rect(Layer::Front, (0.0, 0.0, 80.0, 30.0), 4.0, white, stroke);
        canvas.ellipse(Layer::Front, (120.0, 15.0), (20.0, 15.0), white, stroke);
        // An arrowhead, a line and a box without a border cast none.
        canvas.polygon(
            Layer::Front,
            &[(0.0, 50.0), (8.0, 54.0), (0.0, 58.0)],
            white,
            stroke,
        );
        canvas.rect(Layer::Front, (0.0, 70.0, 80.0, 30.0), 0.0, white, None);
        canvas.finish(10.0, None)
    };
    let plain = draw(false);
    assert!(!plain.contains("opacity"), "{plain}");
    let cast = draw(true);
    let shade = cast.find(r#"opacity="0.22""#).expect("a shadow");
    assert!(shade < cast.find(r##"fill="#FFFFFF""##).unwrap(), "{cast}");
    assert_eq!(cast.matches(r##"fill="#000000"/>"##).count(), 2, "{cast}");
}

#[test]
fn draws_and_escapes() {
    let mut c = Canvas::new("sans-serif", false);
    c.rect(
        Layer::Front,
        (5.0, 5.0, 20.0, 10.0),
        2.5,
        Some(Color::WHITE),
        Some(Stroke::new(Color::BLACK, 0.5)),
    );
    let b = block(
        "a < b & \"c\"\u{1}",
        Font::new(10.0, Color::BLACK),
        Family::Sans,
    )
    .unwrap();
    c.text(Layer::Front, &b, (5.0, 20.0), Align::Left);
    let svg = c.finish(5.0, None);
    assert!(svg.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg" width="#));
    assert!(svg.contains(r##"<rect x="5" y="5" width="20" height="10" rx="2.5" ry="2.5" fill="#FFFFFF" stroke="#000000" stroke-width="0.5"/>"##));
    assert!(svg.contains(r#"<g transform="translate(0,0)">"#), "{svg}");
    assert!(svg.contains("a &lt; b &amp; &quot;c&quot;\u{fffd}"));
}

/// REQ-068: words in the generic sans-serif or serif name the faces
/// they were measured in, and those as wide, before the generic one;
/// Arial first, for a viewer that takes only the first. A face the
/// diagram names stays as named.
#[test]
fn generic_words_name_the_faces_they_were_measured_in() {
    for generic in ["sans-serif", "SansSerif", " sans "] {
        assert_eq!(faces(generic), SANS_FACES);
    }
    assert!(SANS_FACES.starts_with("Arial, Liberation Sans"));
    assert!(faces("serif").starts_with("Times New Roman, Liberation Serif"));
    assert_eq!(faces("Lato"), "Lato");
    // The face of our own has the sans-serif's faces behind it.
    assert_eq!(faces(FACE), INTER_FACES);
    assert_eq!(INTER_FACES, format!("{FACE}, {SANS_FACES}"));
    assert!(faces("Monospace").starts_with("Courier New, Liberation Mono"));
    // A list keeps its faces; its generic name gives those behind it.
    assert_eq!(faces("Inter, sans-serif"), format!("Inter, {SANS_FACES}"));
    assert_eq!(faces("Inter, \"Segoe UI\""), "Inter, \"Segoe UI\"");
    let mut c = Canvas::new("sans-serif", false);
    let word = block("Book", Font::new(12.0, Color::BLACK), Family::Sans).unwrap();
    c.text(Layer::Front, &word, (4.0, 4.0), Align::Left);
    let svg = c.finish(4.0, None);
    assert!(
        svg.contains(&format!(r#"font-family="{SANS_FACES}""#)),
        "{svg}"
    );
}

#[test]
fn a_sketch_sets_the_handwriting_face_and_not_a_bold_one() {
    let mut c = Canvas::new("sans-serif", false);
    c.sketch(true);
    let word = block(
        "Book",
        Font::new(12.0, Color::BLACK).bold().italic(),
        Family::Sans,
    )
    .unwrap();
    c.text(Layer::Front, &word, (4.0, 4.0), Align::Left);
    let svg = c.finish(4.0, None);
    assert!(
        svg.contains(&format!("font-family=\"{HAND_FONT}\"")),
        "{svg}"
    );
    assert!(!svg.contains("font-weight"), "{svg}");
    assert!(!svg.contains("font-style"), "{svg}");
    // A monospaced run keeps its face.
    let code = block("\"\"id\"\"", Font::new(12.0, Color::BLACK), Family::Sans).unwrap();
    let mut c = Canvas::new("sans-serif", false);
    c.sketch(true);
    c.text(Layer::Front, &code, (4.0, 4.0), Align::Left);
    let svg = c.finish(4.0, None);
    assert!(
        svg.contains(&format!(r#"font-family="{MONO_FACES}""#)),
        "{svg}"
    );
}

#[test]
fn a_card_with_no_border_is_drawn_by_hand() {
    let mut c = Canvas::new("sans-serif", false);
    c.sketch(true);
    c.card(
        Layer::Bars,
        (0.0, 0.0, 80.0, 40.0),
        6.0,
        Color::hex(0x88AADD),
    );
    let svg = c.finish(0.0, None);
    assert!(!svg.contains("<rect"), "{svg}");
    assert!(svg.contains(r#"stroke-linecap="round""#), "{svg}");
}

#[test]
fn a_fill_with_no_border_is_drawn_by_hand() {
    let mut c = Canvas::new("sans-serif", false);
    c.sketch(true);
    c.rect(
        Layer::Bars,
        (0.0, 0.0, 40.0, 20.0),
        4.0,
        Some(Color::hex(0xDDEEFF)),
        None,
    );
    let svg = c.finish(0.0, None);
    assert!(!svg.contains("<rect"), "{svg}");
    assert!(svg.contains("<path"), "{svg}");
}

#[test]
fn a_label_ground_stays_straight() {
    let mut c = Canvas::new("sans-serif", false);
    c.sketch(true);
    c.plain(|c| {
        c.rect(
            Layer::Frames,
            (0.0, 0.0, 40.0, 16.0),
            3.0,
            Some(Color::WHITE),
            None,
        );
    });
    let svg = c.finish(0.0, None);
    assert!(svg.contains("<rect"), "{svg}");
    assert!(!svg.contains(r#"stroke-linecap="round""#), "{svg}");
}

/// Turned words take the room of their turned corners, not that of
/// the words lying flat.
#[test]
fn turned_words_take_the_room_they_stand_in() {
    let mut c = Canvas::new("sans-serif", false);
    let block = crate::text::block(
        "a-long-commit-id",
        Font::new(12.0, Color::BLACK),
        c.family(),
    )
    .unwrap();
    c.text_turned(Layer::Front, &block, (100.0, 50.0), Align::Right, -45.0);
    let (left, right) = c.width_span();
    let half = std::f32::consts::FRAC_1_SQRT_2;
    // Its right end at the anchor, its words running down to the left.
    assert!(
        (right - (100.0 + block.height * half)).abs() < 0.5,
        "{right}"
    );
    assert!((left - (100.0 - block.width * half)).abs() < 0.5, "{left}");
    assert!(c.top() > 50.0 - 0.5, "{}", c.top());
    let svg = c.finish(0.0, None);
    assert!(
        svg.contains(r#"<g transform="rotate(-45 100 50)"><text"#),
        "{svg}"
    );
}

/// An emoji stands in a span of the emoji faces, so a viewer takes
/// none of a text face's outlines for it; the words around it keep the
/// text's face (REQ-051).
#[test]
fn an_emoji_is_set_in_the_emoji_faces() {
    let mut c = Canvas::new("Inter, DejaVu Sans, Noto Color Emoji", false);
    let block =
        crate::text::block("v1 😱 & 👨‍👩‍👧 go", Font::new(12.0, Color::BLACK), c.family()).unwrap();
    c.text(Layer::Front, &block, (0.0, 0.0), Align::Left);
    let svg = c.finish(0.0, None);
    let pieces: Vec<&str> = svg
        .split("<tspan")
        .skip(1)
        .map(|piece| piece.split_once('>').map_or("", |(_, rest)| rest))
        .map(|words| words.split("</tspan>").next().unwrap_or(words))
        .collect();
    assert_eq!(pieces, ["v1 ", "😱", " &amp; ", "👨‍👩‍👧", " go"]);
    let face = format!(r#"font-family="{EMOJI_FACES}""#);
    assert_eq!(svg.matches(&face).count(), 2, "{svg}");
    // Side by side, their lengths those of the whole.
    let lengths: f32 = svg
        .split("textLength=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next()?.parse::<f32>().ok())
        .sum();
    assert!(
        (lengths - block.width).abs() < 0.1,
        "{lengths} {}",
        block.width
    );
    // Each emoji and the piece after it starts its own text chunk with an
    // explicit `x` matching the cumulative width of preceding pieces (REQ-196).
    let xs: Vec<f32> = svg
        .split("<tspan")
        .skip(1)
        .filter_map(|piece| {
            let attrs = piece.split_once('>')?.0;
            let after = attrs.split(" x=\"").nth(1)?;
            after.split('"').next()?.parse::<f32>().ok()
        })
        .collect();
    assert_eq!(xs.len(), 5, "{svg}");
    assert!(xs.windows(2).all(|w| w[1] > w[0]), "{xs:?}");
}

/// Each icon in the words has an id of its own, and a mark seen as
/// words are takes the next: no icon's id repeats in a picture.
#[test]
fn each_icon_has_an_id_of_its_own() {
    let mut c = Canvas::new("sans-serif", false);
    let font = Font::new(12.0, Color::BLACK);
    let words = crate::text::block("<&cloud> up <&bolt>", font, c.family()).unwrap();
    c.text(Layer::Front, &words, (0.0, 0.0), Align::Left);
    c.begin_icon(Layer::Front);
    c.ellipse(
        Layer::Front,
        (4.0, 30.0),
        (2.0, 2.0),
        Some(Color::BLACK),
        None,
    );
    c.end_group(Layer::Front);
    let svg = c.finish(0.0, None);
    let ids: Vec<&str> = svg
        .split(r#"<g id=""#)
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    assert_eq!(ids, ["icon", "icon-2", "icon-3"], "{svg}");
    assert!(ids.iter().all(|id| is_icon(id)));
    for not in ["icons", "icon-", "icon-x", "node-icon", "grid"] {
        assert!(!is_icon(not), "{not}");
    }
}

/// In monochrome an emoji, which keeps its own colors whatever the
/// fill, is grayed with its words; words without one are not filtered.
/// An emoji's piece takes no cut, and a line under words with one is
/// one line of its own under all of them.
#[test]
fn an_emoji_is_gray_in_monochrome_upright_and_underlined_with_its_words() {
    let mut c = Canvas::new("sans-serif", true);
    let font = Font::new(12.0, Color(255, 0, 0));
    let with = crate::text::block("ship 🚀", font, c.family()).unwrap();
    let without = crate::text::block("plain", font, c.family()).unwrap();
    c.text(Layer::Front, &with, (0.0, 0.0), Align::Left);
    c.text(Layer::Front, &without, (0.0, 20.0), Align::Left);
    let svg = c.finish(0.0, None);
    assert!(svg.contains(&format!(r#"<filter id="{GRAY}""#)), "{svg}");
    assert_eq!(
        svg.matches(&format!(r#"filter="url(#{GRAY})""#)).count(),
        1,
        "{svg}"
    );
    let mut plain = Canvas::new("sans-serif", false);
    let font = Font::new(12.0, Color::BLACK).bold();
    let block = crate::text::block("<u>go 🚀 now</u>", font, plain.family()).unwrap();
    plain.text(Layer::Front, &block, (0.0, 0.0), Align::Left);
    let svg = plain.finish(0.0, None);
    assert!(!svg.contains("<filter"), "{svg}");
    assert!(!svg.contains("text-decoration="), "{svg}");
    let rule = format!(r#"H{}""#, n(block.width));
    assert_eq!(svg.matches("<path d=\"M0 ").count(), 1, "{svg}");
    assert!(svg.contains(&rule), "{svg}");
    let emoji = svg
        .split(&format!(r#"font-family="{EMOJI_FACES}""#))
        .next()
        .unwrap();
    let piece = &emoji[emoji.rfind("<tspan").unwrap()..];
    assert!(!piece.contains("font-weight"), "{piece}");
}

#[test]
fn monochrome_grays_everything() {
    let mut c = Canvas::new("sans-serif", true);
    c.rect(
        Layer::Front,
        (0.0, 0.0, 1.0, 1.0),
        0.0,
        Some(Color(255, 0, 0)),
        None,
    );
    assert!(c.finish(0.0, None).contains("#4D4D4D"));
}

#[test]
fn a_name_takes_the_first_line_of_its_words() {
    for text in [
        "Idea",
        " Idea \\nmore",
        "Idea\nmore",
        "Idea<br>more",
        "Idea<BR/>more",
    ] {
        assert_eq!(first_line(text), "Idea", "{text}");
    }
    assert_eq!(link_name("A", "B", "yes\\nsure"), "link-A-B-yes");
}

#[test]
fn part_at_emits_data_source_line_on_groups_not_shadows() {
    let mut canvas = Canvas::new("sans-serif", false);
    canvas.shadows(true);
    let ink = Stroke::new(Color::BLACK, 1.0);
    canvas.part_at("action-Read", Some(3), |canvas| {
        canvas.rect(
            Layer::Frames,
            (0.0, 0.0, 40.0, 20.0),
            4.0,
            Some(Color::WHITE),
            Some(ink),
        );
        canvas.line(Layer::Front, (0.0, 0.0), (9.0, 9.0), ink);
    });
    // NO_LINE and None emit no attribute.
    canvas.part_at("bar", Some(crate::NO_LINE), |canvas| {
        canvas.rect(
            Layer::Frames,
            (50.0, 0.0, 10.0, 5.0),
            0.0,
            Some(Color::BLACK),
            None,
        );
    });
    let svg = canvas.finish(4.0, None);
    assert!(
        svg.contains(r#"<g class="action-Read" id="action-Read" data-source-line="3">"#),
        "{svg}"
    );
    assert!(
        svg.contains(r#"<g class="action-Read" data-source-line="3">"#),
        "{svg}"
    );
    // Shadow group carries the class, not data-source-line.
    let shadow_end = svg.find(r#"opacity="0.22""#).unwrap();
    let shadow_open = svg[..shadow_end].rfind("<g ").unwrap();
    assert!(
        !svg[shadow_open..shadow_end].contains("data-source-line"),
        "{svg}"
    );
    assert!(svg.contains(r#"<g class="bar" id="bar">"#), "{svg}");
}

#[test]
fn remap_source_lines_remaps_drops_and_ignores_text_and_metadata() {
    let svg = concat!(
        r#"<svg xmlns="http://www.w3.org/2000/svg">"#,
        r#"<g class="a" id="a" data-source-line="5"><text>data-source-line="5"</text></g>"#,
        r#"<g class="b" id="b" data-source-line="2"><rect/></g>"#,
        r#"<metadata><omaspec:source>data-source-line="5"</omaspec:source></metadata>"#,
        r#"<!-- data-source-line="5" -->"#,
        r#"</svg>"#,
    );
    let remapped = remap_source_lines(svg, |line| (line >= 4).then(|| line - 3));
    assert!(
        remapped.contains(
            r#"<g class="a" id="a" data-source-line="2"><text>data-source-line="5"</text></g>"#
        ),
        "{remapped}"
    );
    assert!(
        remapped.contains(r#"<g class="b" id="b"><rect/></g>"#),
        "{remapped}"
    );
    assert!(
        remapped.contains(
            r#"<metadata><omaspec:source>data-source-line="5"</omaspec:source></metadata>"#
        ),
        "{remapped}"
    );
    assert!(
        remapped.contains(r#"<!-- data-source-line="5" -->"#),
        "{remapped}"
    );
}

#[test]
fn name_first_skips_nested_inline_svg_sprites() {
    let mut named = std::collections::HashSet::new();
    let layer = concat!(
        r#"<g class="state-Idle">"#,
        r#"<svg x="0" y="0" width="16" height="16" viewBox="0 0 16 16">"#,
        r#"<g class="state-Idle" data-source-line="99"><rect width="16" height="16"/></g>"#,
        r#"</svg>"#,
        r#"</g>"#,
        r#"<g class="state-Busy"><rect/></g>"#,
    );
    let out = parts::name_first(
        layer,
        &mut named,
        |_| true,
        |name| match name {
            "state-Idle" => Some(3),
            "state-Busy" => Some(7),
            _ => None,
        },
    );
    assert!(
        out.contains(r#"<g class="state-Idle" id="state-Idle" data-source-line="3"><svg "#),
        "{out}"
    );
    assert!(
        out.contains(r#"<g class="state-Idle" data-source-line="99"><rect "#),
        "inner sprite group must stay untouched: {out}"
    );
    assert!(
        out.contains(r#"<g class="state-Busy" id="state-Busy" data-source-line="7">"#),
        "{out}"
    );
    // Inner sprite group must not receive duplicate id or data-source-line attributes.
    assert_eq!(out.matches(r#"id="state-Idle""#).count(), 1, "{out}");
    assert_eq!(out.matches("data-source-line=").count(), 3, "{out}");
}

#[test]
fn remap_source_lines_handles_self_closing_metadata_style_script_and_quoted_attrs() {
    let svg = concat!(
        r#"<?xml version="1.0" encoding="UTF-8"?>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg">"#,
        r#"<metadata/>"#,
        r#"<metadata-foo data-source-line="5"/>"#,
        r#"<style>.a[data-source-line="5"]{fill:red}</style>"#,
        r#"<script>var x = '<g data-source-line="5">';</script>"#,
        "<g title='a data-source-line=\"5\"' data-source-line=\"7\"><rect/></g>",
        "<g class=\"c\"\tdata-source-line='6'/>",
        r#"<g data-source-line="2" class="d"/>"#,
        r#"</svg>"#,
    );
    let remapped = remap_source_lines(svg, |line| (line >= 5).then(|| line + 10));
    assert!(remapped.contains(r#"<metadata/>"#), "{remapped}");
    assert!(
        remapped.contains(r#"<metadata-foo data-source-line="15"/>"#),
        "{remapped}"
    );
    assert!(
        remapped.contains(r#"<style>.a[data-source-line="5"]{fill:red}</style>"#),
        "{remapped}"
    );
    assert!(
        remapped.contains(r#"<script>var x = '<g data-source-line="5">';</script>"#),
        "{remapped}"
    );
    assert!(
        remapped
            .contains("<g title='a data-source-line=\"5\"' data-source-line=\"17\"><rect/></g>"),
        "{remapped}"
    );
    assert!(
        remapped.contains("<g class=\"c\"\tdata-source-line='16'/>"),
        "{remapped}"
    );
    assert!(remapped.contains(r#"<g class="d"/>"#), "{remapped}");
    assert_eq!(
        remapped.matches("data-source-line=").count(),
        6,
        "{remapped}"
    );
}
