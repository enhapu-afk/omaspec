use super::creole::{RULE_LEAST, RULE_REACH};
use super::*;

fn font() -> Font {
    Font::new(10.0, Color::BLACK)
}

fn pieces(text: &str) -> Vec<(String, &'static str)> {
    let b = block(text, font(), Family::Sans).unwrap();
    b.lines
        .iter()
        .enumerate()
        .flat_map(|(n, l)| {
            l.runs.iter().map(move |r| {
                let s = &r.style;
                let kind = match (s.bold, s.italic, s.underline, s.strike, s.mono) {
                    (true, _, _, _, _) => "b",
                    (_, true, _, _, _) => "i",
                    (_, _, true, _, _) => "u",
                    (_, _, _, true, _) => "s",
                    (_, _, _, _, true) => "m",
                    _ if s.color != Color::BLACK => "c",
                    _ => "",
                };
                (format!("{n}:{}", r.text), kind)
            })
        })
        .collect()
}

#[test]
fn widths_follow_the_metrics() {
    let style = Style::from(font());
    // Helvetica: "Hi" = 722 + 222.
    assert!((measure("Hi", &style, Family::Sans) - 9.44).abs() < 0.01);
    let bold = Style::from(font().bold());
    assert!(measure("Hi", &bold, Family::Sans) > measure("Hi", &style, Family::Sans));
    assert_eq!(measure("iii", &style, Family::Mono), 18.0);
    assert_eq!(measure("日本", &style, Family::Sans), 20.0);
    assert_eq!(Family::of("Liberation Serif"), Family::Serif);
    assert_eq!(Family::of("sans-serif"), Family::Sans);
    assert_eq!(Family::of("JetBrains Mono"), Family::Mono);
    assert_eq!(Family::of("Fira Sans"), Family::Sans);
    // The face of our own, wider than Arial: "Hi" = 743 + 242.
    assert_eq!(Family::of(crate::FACE), Family::Inter);
    assert!((measure("Hi", &style, Family::Inter) - 9.85).abs() < 0.01);
    assert!(measure("Hi", &bold, Family::Inter) > measure("Hi", &style, Family::Inter));
    assert_eq!(Family::of("Inter Display"), Family::Sans);
}

#[test]
fn a_font_list_takes_the_family_of_its_first_telling_name() {
    // mmdr's list, with a mono fallback: Inter tells Sans first.
    let mmdr = "Inter, ui-sans-serif, \"Segoe UI\", \"Liberation Sans\", monospace";
    assert_eq!(Family::of(mmdr), Family::Inter);
    // A name that tells nothing passes on to the generic family.
    assert_eq!(Family::of("Georgia Pro, serif"), Family::Serif);
    assert_eq!(Family::of("'Fira Code', monospace"), Family::Mono);
    assert_eq!(Family::of("Lato, sans-serif"), Family::Sans);
    // The writer's first choice beats a fallback of another family.
    assert_eq!(
        Family::of("Times New Roman, Arial, sans-serif"),
        Family::Serif
    );
    assert_eq!(Family::of("Menlo, \"DejaVu Sans\""), Family::Mono);
    assert_eq!(Family::of("Unknown, Nameless"), Family::Sans);
}

#[test]
fn lines_and_escapes() {
    let b = block("one\\ntwo\nthree", font(), Family::Sans).unwrap();
    assert_eq!(b.lines.len(), 3);
    assert!((b.height - 3.0 * 11.64).abs() < 0.01);
    assert_eq!(pieces("a ~**b~** c\\\\n"), [("0:a **b** c\\n".into(), "")]);
}

#[test]
fn inline_markup() {
    assert_eq!(
        pieces("x <b>bold</b> **two** //it// <color:red>red</color> \"\"mono\"\""),
        [
            ("0:x ".to_string(), ""),
            ("0:bold".into(), "b"),
            ("0: ".into(), ""),
            ("0:two".into(), "b"),
            ("0: ".into(), ""),
            ("0:it".into(), "i"),
            ("0: ".into(), ""),
            ("0:red".into(), "c"),
            ("0: ".into(), ""),
            ("0:mono".into(), "m"),
        ]
    );
    // Single markers, URLs and tags PlantUML does not know stay text.
    assert_eq!(pieces("2**3"), [("0:2**3".into(), "")]);
    assert_eq!(
        pieces("see http://a.b and http://c.d"),
        [("0:see http://a.b and http://c.d".into(), "")]
    );
    assert_eq!(pieces("a <b> c</b>")[1].1, "b");
    assert_eq!(pieces("if a<b and c>d"), [("0:if a<b and c>d".into(), "")]);
    let sized = block("<size:20>big</size>", font(), Family::Sans).unwrap();
    assert!((sized.height - 20.0 * LINE).abs() < 0.01);
}

#[test]
fn a_list_has_bullets_or_numbers_and_stands_at_the_left() {
    let said = block(
        "**Title**\n* one\n** deeper\n# first\n# second\nplain\n# again",
        font(),
        Family::Sans,
    )
    .unwrap();
    let lines: Vec<(String, bool)> = said
        .lines
        .iter()
        .map(|line| {
            let text: String = line.runs.iter().map(|run| run.text.as_str()).collect();
            (text, line.flush)
        })
        .collect();
    assert_eq!(
        lines,
        [
            ("Title".to_owned(), false),
            ("\u{2022}  one".to_owned(), true),
            ("    \u{2022}  deeper".to_owned(), true),
            ("1. first".to_owned(), true),
            ("2. second".to_owned(), true),
            ("plain".to_owned(), false),
            ("1. again".to_owned(), true),
        ]
    );
    assert!(said.lines[0].runs[0].style.bold);
    // Marks without a space are no list.
    let bold = block("**all bold**", font(), Family::Sans).unwrap();
    assert!(!bold.lines[0].flush && bold.lines[0].runs[0].style.bold);
}

#[test]
fn an_emoji_is_as_wide_as_it_is_drawn() {
    let style = Style::from(font());
    let wide = |text: &str| measure(text, &style, Family::Sans) / style.size;
    for picture in ["\u{1F916}", "\u{2B50}", "\u{270B}", "\u{2705}"] {
        assert!((wide(picture) - 1.25).abs() < 0.001, "{picture}");
    }
    // With the mark that asks for its colors, no wider; a family, a
    // skin tone and a flag are one picture each.
    assert!((wide("\u{1F6E1}\u{FE0F}") - 1.25).abs() < 0.001);
    for one in [
        "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}",
        "\u{1F44D}\u{1F3FD}",
        "\u{1F1E9}\u{1F1EA}",
        "\u{2764}\u{FE0F}",
    ] {
        assert!((wide(one) - 1.25).abs() < 0.001, "{one}");
    }
    let words = wide("ab");
    assert!((wide("a\u{1F44D}\u{1F3FD}\u{1F408}b") - (words + 2.5)).abs() < 0.001);
    // A sign a text face draws keeps an em.
    assert!((wide("\u{2713}") - 1.0).abs() < 0.001);
}

#[test]
fn declines_what_it_cannot_draw() {
    for (text, part) in [
        ("<$sprite>", "<$sprite>"),
        ("[[{tip} label]]", "no address"),
        ("[[\"a b label]]", "open quote"),
        ("<color:#red/blue>x", "gradients"),
        ("<back:#red/blue>x", "gradients"),
        ("<font color=transparent>x", "transparent"),
        ("<font size=0>x", "out of range"),
    ] {
        let err = block(text, font(), Family::Sans).unwrap_err();
        assert!(err.contains(part), "{text}: {err}");
    }
    // `<sub>`, `<sup>`, `<code>`, `<:1f600:>` and `<math>`/`<latex>` are drawn now.
    let b = block(
        "H<sub>2</sub>O + x<sup>2</sup> <:1f600:> <code>a*b</code>",
        font(),
        Family::Sans,
    )
    .unwrap();
    assert_eq!(b.lines.len(), 1);
    assert!(
        b.lines[0]
            .runs
            .iter()
            .any(|r| r.style.script == Script::Sub && r.text == "2")
    );
    assert!(
        b.lines[0]
            .runs
            .iter()
            .any(|r| r.style.script == Script::Sup && r.text == "2")
    );
    assert!(b.lines[0].runs.iter().any(|r| r.text.contains('😀')));
    assert!(
        b.lines[0]
            .runs
            .iter()
            .any(|r| r.style.mono && r.text == "a*b")
    );
    let code_block = block(
        "before\n<code>\n  **raw**\n</code>\nafter",
        font(),
        Family::Sans,
    )
    .unwrap();
    assert_eq!(code_block.lines.len(), 3);
    assert!(code_block.lines[1].runs[0].style.mono);
    assert_eq!(code_block.lines[1].runs[0].text, "  **raw**");
    let math = block("Area <math>pi * r^2</math>", font(), Family::Sans).unwrap();
    assert!(math.lines[0].runs.iter().any(|r| r.icon.is_some()));
}

#[test]
fn rules_and_headings_are_lines_of_their_own() {
    let b = block("a\n----\nb", font(), Family::Sans).unwrap();
    assert_eq!(b.lines.len(), 3);
    assert_eq!(b.lines[1].rule.map(|r| r.0), Some(Rule::Single));
    assert!(b.lines[1].runs.is_empty());
    assert_eq!(b.lines[1].height, Rule::Single.height());
    for (text, rule, title) in [
        ("====", Rule::Double, ""),
        ("____", Rule::Strong, ""),
        ("....", Rule::Dotted, ""),
        ("--Another title--", Rule::Single, "Another title"),
        ("== Head ==", Rule::Double, "Head"),
        ("..My title..", Rule::Dotted, "My title"),
        ("__strong__", Rule::Strong, "strong"),
    ] {
        let b = block(text, font(), Family::Sans).unwrap();
        let line = &b.lines[0];
        assert_eq!(line.rule.map(|r| r.0), Some(rule), "{text}");
        let words: String = line.runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(words, title, "{text}");
        if !title.is_empty() {
            // Room for a stretch of the rule on either side.
            let w = measure(title, &Style::from(font()), Family::Sans);
            assert!((line.width - w - 2.0 * RULE_REACH).abs() < 0.01, "{text}");
        }
    }
    // Words between marks amid others stay words.
    let b = block("a --struck-- b", font(), Family::Sans).unwrap();
    assert!(b.lines[0].rule.is_none());
    assert!(b.lines[0].runs.iter().any(|r| r.style.strike));
    let size = font().size;
    for (text, grown, bold, italic, words) in [
        ("= Heading 1", 4.0, true, false, "Heading 1"),
        ("=NoSpace", 4.0, true, false, "NoSpace"),
        ("== Two", 2.0, true, false, "Two"),
        ("==Title== after", 2.0, true, false, "Title== after"),
        ("=== Three", 1.0, true, false, "Three"),
        ("==== Four", 0.0, false, true, "Four"),
    ] {
        let b = block(text, font(), Family::Sans).unwrap();
        let run = &b.lines[0].runs[0];
        assert_eq!(run.text, words, "{text}");
        assert_eq!(run.style.size, size + grown, "{text}");
        assert_eq!((run.style.bold, run.style.italic), (bold, italic), "{text}");
    }
    // Two or three marks are a rule among other lines, words alone; a
    // rule alone is as long as PlantUML draws it. A mark that is not
    // one byte is words.
    let b = block("a\n--\n...", font(), Family::Sans).unwrap();
    assert!(b.lines[1].rule.is_some() && b.lines[2].rule.is_some());
    for text in ["--", "...", "=="] {
        let b = block(text, font(), Family::Sans).unwrap();
        assert!(b.lines[0].rule.is_none(), "{text}");
    }
    assert_eq!(
        block("----", font(), Family::Sans).unwrap().width,
        RULE_LEAST
    );
    for text in [
        "-\u{2192} next",
        "=\u{dc}bersicht",
        "_\u{e4}h",
        ".\u{2026}",
        "--\u{e4}--",
    ] {
        block(text, font(), Family::Sans).unwrap();
    }
    // Data reads a table, not a rule, a heading or a list.
    let b = as_data(|| block("----\n= x\n* item\n**b**\n| t |", font(), Family::Sans)).unwrap();
    assert!(b.lines.iter().all(|l| l.rule.is_none() && !l.flush));
    assert_eq!(b.lines[1].runs[0].text, "= x");
    assert_eq!(b.lines[2].runs[0].text, "* item");
    assert!(b.lines[3].runs[0].style.bold);
    assert!(b.lines[4].table.is_some());
}

#[test]
fn fonts_lines_and_backgrounds_of_their_own() {
    let red = color::parse("red").unwrap().unwrap();
    let blue = color::parse("blue").unwrap().unwrap();
    let yellow = color::parse("yellow").unwrap().unwrap();
    let runs = |text: &str| -> Vec<Run> {
        block(text, font(), Family::Sans).unwrap().lines[0]
            .runs
            .clone()
    };
    let r = runs("<font color=red>r</font><font color=\"blue\" size='8'>b</font>x");
    assert_eq!((r[0].text.as_str(), r[0].style.color), ("r", red));
    assert_eq!((r[1].style.color, r[1].style.size), (blue, 8.0));
    assert_eq!(r[2].style, Style::from(font()));
    let r = runs("<font size=20>big</font>");
    assert_eq!(r[0].style.size, 20.0);
    let r = runs("<font:monospaced>m</font>");
    assert_eq!(r[0].style.face.map(|f| f.family), Some(Family::Mono));
    assert_eq!(r[0].width, measure("m", &Style::from(font()), Family::Mono));
    assert_eq!(runs("<U+0025>a<U+221E>")[0].text, "%a\u{221E}");
    // A code that names no character is written as it stands.
    assert_eq!(runs("<U+D800>")[0].text, "<U+D800>");
    let r = runs("~~waved~~ <w:red>wr</w> <u:red>u</u> <s:blue>s</s>");
    assert!(r[0].style.wave && r[0].style.lines.is_none());
    assert!(r[2].style.wave && r[2].style.lines == Some(red));
    assert!(r[4].style.underline && r[4].style.lines == Some(red));
    assert!(r[6].style.strike && r[6].style.lines == Some(blue));
    let r = runs("<back:yellow>on</back> off");
    assert_eq!(r[0].style.back, Some(yellow));
    assert_eq!(r[1].style.back, None);
    // `~~` that closes nothing is an escaped `~`.
    assert_eq!(runs("a ~~ b")[0].text, "a ~ b");
    // What PlantUML shows as written.
    assert_eq!(runs("<wave:blue>w</wave>")[0].text, "<wave:blue>w</wave>");
    // A wave's end takes back the wave alone, not what a tag changed
    // within it (found in review, 2026-11-24).
    let r = runs("<color:red>~~x</color>~~ after");
    assert_eq!(r.last().unwrap().text, " after");
    assert_eq!(r.last().unwrap().style, Style::from(font()));
    let r = runs("~~a <color:blue>b~~ c</color> d");
    let c = r.iter().find(|r| r.text == " c").unwrap();
    assert!(!c.style.wave && c.style.color == blue);
    assert!(!r.last().unwrap().style.wave);
    // Mermaid's words leave what only PlantUML draws to mmdr, and show
    // a line in a color of its own as written.
    let mermaid = |text: &str| as_mermaid(|| block(text, font(), Family::Sans));
    for text in [
        "~~w~~",
        "<font color=red>x</font>",
        "<back:red>x",
        "<w>x</w>",
        "<U+0025>",
        "<img:x.png>",
    ] {
        assert!(mermaid(text).is_err(), "{text}");
    }
    let b = mermaid("<u:red>u</u> ----").unwrap();
    let words: String = b.lines[0].runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(words, "<u:red>u ----");
}

#[test]
fn an_icon_takes_its_room_in_the_line_and_is_drawn_beside_the_words() {
    let line = &block("<&key> Keys <&lock-locked*2>", font(), Family::Sans)
        .unwrap()
        .lines[0];
    let icons: Vec<f32> = line
        .runs
        .iter()
        .filter_map(|run| run.icon.as_ref().map(|icon| icon.width))
        .collect();
    assert_eq!(icons.len(), 2);
    assert!((icons[1] - 2.0 * icons[0]).abs() < 1e-4);
    let words = measure(" Keys ", &Style::from(font()), Family::Sans);
    assert!((line.width - (icons[0] + icons[1] + words)).abs() < 1e-3);
    let mut canvas = crate::svg::Canvas::new("sans-serif", false);
    let drawn = block("<&key> Keys", font(), Family::Sans).unwrap();
    canvas.text(
        crate::svg::Layer::Front,
        &drawn,
        (0.0, 0.0),
        crate::svg::Align::Left,
    );
    let svg = canvas.finish(0.0, None);
    assert!(svg.contains("<path d=\"M5.5 0c"), "{svg}");
    // The words start after the icon.
    let x = format!(r#"<tspan x="{}""#, crate::svg::n(icons[0]));
    assert!(svg.contains(&x), "{svg}");
}

/// A name Open Iconic does not have is drawn as nothing, as PlantUML
/// draws it; the words around it stay.
#[test]
fn an_icon_open_iconic_lacks_is_left_out() {
    let line = &block("<&camera> photo", font(), Family::Sans)
        .unwrap()
        .lines[0];
    assert!(line.runs.iter().all(|run| run.icon.is_none()));
    let words: String = line.runs.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(words, " photo");
}

#[test]
fn an_arrow_is_drawn_in_the_hand_the_handwriting_face_lacks() {
    let drawn = block("Ingest → Clean", font(), Family::Sans).unwrap();
    let svg = |face: &str| {
        let mut canvas = crate::svg::Canvas::new(face, false);
        canvas.text(
            crate::svg::Layer::Front,
            &drawn,
            (0.0, 0.0),
            crate::svg::Align::Left,
        );
        canvas.finish(0.0, None)
    };
    let hand = svg(crate::svg::HAND_FONT);
    assert!(
        !hand.contains('→') && hand.contains("stroke-linecap=\"round\""),
        "{hand}"
    );
    assert!(
        hand.contains(">Ingest </tspan>") && hand.contains("> Clean</tspan>"),
        "{hand}"
    );
    // The words keep the room the line was measured with.
    let plain = svg("sans-serif");
    assert!(plain.contains('→'), "{plain}");
}

#[test]
fn links_are_underlined_and_keep_their_address() {
    let links = |text: &str| -> Vec<(String, Option<Link>)> {
        block(text, font(), Family::Sans).unwrap().lines[0]
            .runs
            .iter()
            .map(|r| (r.text.clone(), r.link.clone()))
            .collect()
    };
    let link = |url: &str, tooltip: Option<&str>| {
        Some(Link {
            url: url.into(),
            tooltip: tooltip.map(Into::into),
        })
    };
    assert_eq!(
        links("see [[https://a.b]] or [[docs/x.html the guide]]"),
        [
            ("see ".into(), None),
            ("https://a.b".into(), link("https://a.b", None)),
            (" or ".into(), None),
            ("the guide".into(), link("docs/x.html", None)),
        ]
    );
    assert_eq!(
        links("[[https://a.b{Read me} more]]"),
        [("more".into(), link("https://a.b", Some("Read me")))]
    );
    assert_eq!(
        links("[[\"x y.html\"{}]]"),
        [("x y.html".into(), link("x y.html", None))]
    );
    assert_eq!(pieces("<b>[[a b]]</b>"), [("0:b".into(), "b")]);
    let run = &block("[[a b]]", font(), Family::Sans).unwrap().lines[0].runs[0];
    assert!(run.style.underline);
    // Without its end it is text.
    assert_eq!(pieces("a [[b"), [("0:a [[b".into(), "")]);
}

#[test]
fn color_tags_accept_quotes_spacing_and_span() {
    for markup in [
        "<color:red>hi</color>",
        "<color:\"red\">hi</color>",
        "<color:'red'>hi</color>",
        "<color=\"#ff0000\">hi</color>",
        "<color : #ff0000>hi</color>",
        "<font color:red>hi</font>",
        "<span style=\"color: #ff0000\">hi</span>",
    ] {
        let b = block(markup, font(), Family::Sans).expect(markup);
        assert_eq!(b.lines[0].runs.len(), 1, "{markup}");
        assert_eq!(b.lines[0].runs[0].text, "hi", "{markup}");
        assert_eq!(b.lines[0].runs[0].style.color, Color(255, 0, 0), "{markup}");
    }
}

#[test]
fn a_creole_table_is_a_grid_of_cells() {
    let b = block(
        "|= a |= b |\n| 1 | 2 |\n| a \\| b | c |",
        font(),
        Family::Sans,
    )
    .unwrap();
    assert_eq!(b.lines.len(), 3);
    assert!(b.lines.iter().all(|l| l.table.is_some()));
    assert!((b.lines[0].width - b.lines[1].width).abs() < 0.01);
    let words = |row: usize| -> Vec<String> {
        b.lines[row]
            .table
            .as_ref()
            .unwrap()
            .cells
            .iter()
            .map(|cell| {
                cell.lines
                    .iter()
                    .flat_map(|l| l.runs.iter().map(|r| r.text.clone()))
                    .collect()
            })
            .collect()
    };
    assert_eq!(words(0), ["a", "b"]);
    assert_eq!(words(1), ["1", "2"]);
    assert_eq!(words(2), ["a | b", "c"]);
    assert!(b.lines[0].table.as_ref().unwrap().top);
    assert!(!b.lines[1].table.as_ref().unwrap().top);
    let header = &b.lines[0].table.as_ref().unwrap().cells[0].lines[0].runs[0];
    assert!(header.style.bold);
    let body = &b.lines[1].table.as_ref().unwrap().cells[0].lines[0].runs[0];
    assert!(!body.style.bold);

    let mut canvas = crate::svg::Canvas::new("sans-serif", false);
    canvas.text(
        crate::svg::Layer::Front,
        &b,
        (0.0, 0.0),
        crate::svg::Align::Left,
    );
    let svg = canvas.finish(0.0, None);
    assert!(svg.contains("font-weight=\"bold\""), "{svg}");
    assert!(svg.contains(">a</tspan>"), "{svg}");
    assert!(svg.matches("<line ").count() >= 6, "{svg}");
}

mod wrap_tests {
    use super::super::*;

    fn wrap(text: &str) -> Block {
        wrapped(text, Font::new(13.0, Color::BLACK), Family::Inter, 60.0).unwrap()
    }

    /// Found in review (2026-11-22): the words were split as written, so
    /// a line of a wrapped `**bold words**` showed its stars.
    #[test]
    fn markup_holds_across_the_lines_it_wraps_into() {
        for (text, bold, italic) in [
            ("**bold words that wrap**", true, false),
            ("<b>bold words that wrap</b>", true, false),
            ("//italic words that wrap//", false, true),
        ] {
            let b = wrap(text);
            assert!(b.lines.len() > 1, "{text}");
            for line in &b.lines {
                for run in line.runs.iter().filter(|r| !r.text.trim().is_empty()) {
                    assert!(
                        !run.text.contains("**") && !run.text.contains("//"),
                        "{text}: {}",
                        run.text
                    );
                    assert_eq!(
                        (run.style.bold, run.style.italic),
                        (bold, italic),
                        "{text}: {}",
                        run.text
                    );
                }
            }
        }
        // So does a wave, closed and opened again at each break.
        let b = wrap("~~one two three four five six seven~~");
        assert!(b.lines.len() > 1);
        for line in &b.lines {
            for run in line.runs.iter().filter(|r| !r.text.trim().is_empty()) {
                assert!(run.style.wave && !run.text.contains('~'), "{}", run.text);
            }
        }
        // A link is one word, whatever its label holds.
        let b = wrap("see [[http://example.com the link label here]] now");
        let linked: Vec<&Run> = b
            .lines
            .iter()
            .flat_map(|l| &l.runs)
            .filter(|r| r.link.is_some())
            .collect();
        assert_eq!(linked.len(), 1, "{:?}", b.lines);
        assert!(linked[0].text.contains("the link label here"));
        // Words without markup break as before.
        assert!(wrap("one two three four five six").lines.len() > 1);
    }

    #[test]
    fn closing_small_restores_only_size_not_outer_bold() {
        let b = crate::as_mermaid(|| {
            block(
                "**a <small>b** c</small> d",
                Font::new(14.0, Color::BLACK),
                Family::Sans,
            )
            .unwrap()
        });
        let runs: Vec<(&str, bool, f32)> = b.lines[0]
            .runs
            .iter()
            .map(|r| (r.text.as_str(), r.style.bold, r.style.size))
            .collect();
        let d = runs.iter().find(|(t, _, _)| t.contains('d')).unwrap();
        assert!(!d.1, "`</small>` must not turn bold back on: {runs:?}");
        assert!(
            (d.2 - 14.0).abs() < 0.01,
            "size should restore to 14: {runs:?}"
        );
    }
}
