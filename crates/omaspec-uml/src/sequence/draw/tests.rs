use super::*;

/// A note of its own is a step of a play between the messages, its box
/// lit with it; a note beside a message is lit with the message
/// (REQ-106).
#[test]
fn notes_are_steps_and_lit_with_their_message() {
    let source = "@startuml\nA -> B : one\nnote right: beside\nnote over A, B: between\nB -> A : two\n@enduml\n";
    let Ok(crate::Diagram::Sequence(d)) = crate::parse(source) else {
        panic!("a sequence");
    };
    let (_, map) = draw_mapped(&d).unwrap();
    assert_eq!(map.messages.len(), 2);
    assert_eq!(map.messages[0].also.len(), 1, "the note beside it");
    assert!(map.messages[1].also.is_empty());
    assert_eq!(map.notes.len(), 1);
    let note = &map.notes[0];
    assert!(note.points.is_empty() && note.also.len() == 1);
    assert_eq!(note.line, 3);
    let [_, y, _, h] = note.also[0];
    assert!(note.top <= y && y + h <= note.bottom);
    // In order down the page: one, the note, two.
    let lines: Vec<usize> = map.steps().iter().map(|s| s.line).collect();
    assert_eq!(lines, [1, 3, 4]);
    // Messages side by side keep the order written, the first of them
    // lower where the second's words are taller; a note beside what
    // stands before it (`/`) reaches as far down, so the veil does not
    // climb back over the message.
    let source = "@startuml\nA -> B : x\n& C -> D : two\\nlines\nnote over A : n\nB -> A : back\n/ note over C : beside\n@enduml\n";
    let Ok(crate::Diagram::Sequence(d)) = crate::parse(source) else {
        panic!("a sequence");
    };
    let (_, map) = draw_mapped(&d).unwrap();
    let steps = map.steps();
    let lines: Vec<usize> = steps.iter().map(|s| s.line).collect();
    assert_eq!(lines, [1, 2, 3, 4, 5]);
    assert!(
        steps[4].bottom >= steps[3].bottom,
        "{:?}",
        (steps[3].bottom, steps[4].bottom)
    );
}

/// A box with a fill is a ground of the map, where it is drawn and in
/// its color, the messages between its participants on it; a box
/// drawn without a fill is none.
#[test]
fn a_filled_box_is_a_ground_of_the_map() {
    let source = "@startuml\nparticipant Alice\nbox \"Shop\" #E0E8FF\nparticipant Bob\nparticipant Carol\nend box\nAlice -> Bob : order\nBob -> Carol : total\n@enduml\n";
    let (_, map) = crate::render_mapped(source, None).unwrap();
    let [ground] = map.grounds[..] else {
        panic!("one ground: {:?}", map.grounds);
    };
    assert_eq!(ground.fill, crate::color::Color::hex(0xE0E8FF));
    let r = ground.rect;
    let on = |(x, y): (f32, f32)| x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h;
    assert!(map.messages[1].points.iter().all(|&p| on(p)), "{r:?}");
    assert!(map.messages[0].points[0].0 < r.x, "Alice is outside");
    // The participants at the top, each on its own with where its
    // name stands: what a pane holds of the band across the top.
    let band = map.bands[0].rect;
    assert_eq!(map.heads.len(), 3, "{:?}", map.heads);
    for head in &map.heads {
        let (r, l) = (head.rect, head.label);
        assert!(
            r.x >= band.x
                && r.x + r.w <= band.x + band.w
                && r.y >= band.y
                && r.y + r.h <= band.y + band.h + 0.01,
            "{r:?} in {band:?}"
        );
        assert!(
            l.x >= r.x && l.x + l.w <= r.x + r.w && l.y >= r.y && l.y + l.h <= r.y + r.h,
            "{l:?} in {r:?}"
        );
        assert!(head.fill.is_some() && head.line > 0.0);
    }
    // What one line alone draws is tied to it; the participants'
    // names are not.
    let lines: Vec<usize> = map.tied.iter().map(|tied| tied.line).collect();
    assert_eq!(lines, [6, 7], "{:?}", map.tied);
    let divided =
        "@startuml\nparticipant Pay\nA -> Pay : go\n== Pay ==\nnote over A : Pay\n@enduml\n";
    let (_, map) = crate::render_mapped(divided, None).unwrap();
    let mut lines: Vec<usize> = map.tied.iter().map(|tied| tied.line).collect();
    lines.sort_unstable();
    assert_eq!(lines, [2, 3, 4]);
    // A bar on a lifeline is the shape of the line that opens it,
    // an `activate` or a message with `++`.
    let bars =
        "@startuml\nA -> B : go\nactivate B\nB -> C ++ : on\ndeactivate C\ndeactivate B\n@enduml\n";
    let (_, map) = crate::render_mapped(bars, None).unwrap();
    let mut lines: Vec<usize> = map.shapes.iter().map(|shape| shape.line).collect();
    lines.sort_unstable();
    assert_eq!(lines, [2, 3]);
    // A Mermaid sequence diagram names them alike.
    let d = super::super::mermaid::from_mermaid(
        "sequenceDiagram\n  actor A\n  participant B\n  A->>B: hi\n",
    )
    .unwrap();
    let (_, mermaid) = draw_mapped(&d).unwrap();
    assert_eq!(mermaid.heads.len(), 2);
    assert!(
        mermaid.heads[0].fill.is_none(),
        "an actor's name is on the paper"
    );
    let clear = source.replace("#E0E8FF", "#transparent");
    let (_, map) = crate::render_mapped(&clear, None).unwrap();
    assert!(map.grounds.is_empty());
}

/// A head's stereotype takes its head's font color where stereotypes
/// have none of their own, as PlantUML draws it.
#[test]
fn a_stereotype_takes_its_head_s_color() {
    let fill_of = |source: &str| {
        let svg = crate::render(source).unwrap();
        let at = svg.find("«s»").expect("the stereotype");
        let open = svg[..at].rfind("<text").unwrap();
        let fill = svg[open..at].find("fill=\"").unwrap() + open + 6;
        svg[fill..fill + 7].to_owned()
    };
    let head = "@startuml\nskinparam defaultFontColor #00AA00\n";
    for (params, color) in [
        ("skinparam participantFontColor #0000FF\n", "#0000FF"),
        ("", "#00AA00"),
        (
            "skinparam participantFontColor #0000FF\nskinparam sequenceStereotypeFontColor #880000\n",
            "#880000",
        ),
    ] {
        let source = format!("{head}{params}participant P <<s>>\n@enduml\n");
        assert_eq!(fill_of(&source), color, "{params}");
    }
}

/// Runs `source` through the layout; `check` sees the finished drawer.
fn laid_out(source: &str, check: impl FnOnce(&Drawer)) {
    let crate::Diagram::Sequence(d) = crate::parse(source).unwrap() else {
        panic!("not a sequence diagram");
    };
    let skin = Skin::from_params(&d.frame.skinparams).unwrap();
    let (drawer, _) = laid(&d, &skin).unwrap();
    check(&drawer);
}

fn columns(source: &str) -> Vec<f32> {
    let mut x = Vec::new();
    laid_out(source, |d| x = d.x.clone());
    x
}

fn width(text: &str, size: f32) -> f32 {
    text::block(text, Font::new(size, Color::BLACK), Family::Sans)
        .unwrap()
        .width
}

fn count(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

#[test]
fn columns_make_room_for_heads_and_messages() {
    let short = columns("A -> B : hi");
    let label = "a message much longer than both heads";
    let long = columns(&format!("A -> B : {label}"));
    assert!(short[0] < short[1]);
    assert!(long[1] - long[0] >= width(label, 13.0) + 2.0 * TEXT_INSET);
    assert!(long[1] - long[0] > short[1] - short[0]);

    // A message over a middle column spreads the outer ones only.
    let x = columns(&format!("A -> B\nB -> C\nA -> C : {label}"));
    assert!(x[2] - x[0] >= width(label, 13.0) + 2.0 * TEXT_INSET);
}

#[test]
fn self_messages_notes_and_edges_make_room() {
    let text = "talking to itself for a while";
    let x = columns(&format!("A -> A : {text}\nA -> B"));
    assert!(x[1] - x[0] >= width(text, 13.0) + TEXT_INSET + BAR);

    let note = "a note on the right side";
    let x = columns(&format!("A -> B\nnote right of A : {note}"));
    assert!(x[1] - x[0] >= width(note, 13.0) + 22.0);

    let x = columns(&format!("A -> B\nnote left of B : {note}"));
    assert!(x[1] - x[0] >= width(note, 13.0) + 22.0);

    let incoming = "a message from outside";
    let x = columns(&format!("[-> A : {incoming}"));
    assert!(x[0] >= width(incoming, 13.0) + TEXT_INSET);
}

#[test]
fn a_frame_keeps_its_margin_from_the_bars_at_its_sides() {
    // `(x, width)` of the frames (drawn without a fill) and of the bars.
    let rects = |svg: &str, frame: bool| -> Vec<(f32, f32)> {
        svg.split("<rect ")
            .skip(1)
            .filter(|rect| rect.contains("fill=\"none\"") == frame)
            .filter(|rect| frame || rect.contains(" width=\"10\""))
            .map(|rect| {
                let number = |name: &str| -> f32 {
                    format!(" {rect}")
                        .split(&format!(" {name}=\""))
                        .nth(1)
                        .and_then(|rest| rest.split('"').next()?.parse().ok())
                        .unwrap()
                };
                (number("x"), number("width"))
            })
            .collect()
    };
    // The bar on B stands at the frame's left side, then at its right.
    for (body, left) in [
        (
            "A -> B ++ : x\nopt y\nB -> C : z\nend\nB --> A -- : w",
            true,
        ),
        (
            "A -> B ++ : x\nopt y\nA -> B : z\nend\nB --> A -- : w",
            false,
        ),
    ] {
        let svg = crate::render(body).unwrap();
        let (frame, bar) = (rects(&svg, true)[0], rects(&svg, false)[0]);
        let margin = if left {
            bar.0 - frame.0
        } else {
            frame.0 + frame.1 - (bar.0 + bar.1)
        };
        assert!(margin >= FRAME - 0.01, "{body}: {margin}");
    }
    // A bar opened on the sender right after its message.
    let svg =
        crate::render("opt x\nA -> B : m\nactivate A\nend\nB -> A : back\ndeactivate A").unwrap();
    let (frame, bar) = (rects(&svg, true)[0], rects(&svg, false)[0]);
    assert!(bar.0 - frame.0 >= FRAME - 0.01, "{svg}");
    // Frames nested about B keep clear of the bar on A beside.
    let svg = crate::render(
        "activate A\nA -> B ++ : x\nloop l\nalt a\nopt o\ngroup g\nB -> C : z\nend\nend\nend\nend",
    )
    .unwrap();
    let outer = rects(&svg, true)
        .into_iter()
        .map(|(x, _)| x)
        .fold(f32::MAX, f32::min);
    let on_a = rects(&svg, false)
        .into_iter()
        .map(|(x, w)| x + w)
        .fold(f32::MAX, f32::min);
    assert!(outer - on_a >= FRAME - 0.01, "{outer} {on_a}");
    // Nested at the first lifeline, the frames stay in the picture.
    let svg = crate::render("opt a\nopt b\nA -> B : x\nend\nend").unwrap();
    assert!(rects(&svg, true).iter().all(|(x, _)| *x >= 0.0), "{svg}");
}

#[test]
fn a_frame_s_words_keep_off_the_lifelines_it_ends_by() {
    let number = |tag: &str, name: &str| -> f32 {
        format!(" {tag}")
            .split(&format!(" {name}=\""))
            .nth(1)
            .and_then(|rest| rest.split('"').next()?.parse().ok())
            .unwrap()
    };
    // Where the words in `[…]` end, the frame's right side, and the
    // lifelines by the middles of the heads.
    let measured = |body: &str| {
        let svg = crate::render(body).unwrap();
        let words = svg
            .split("<tspan ")
            .skip(1)
            .find(|tspan| tspan.contains(">[every"))
            .map(|tspan| number(tspan, "x") + number(tspan, "textLength"))
            .unwrap();
        let frame = svg
            .split("<rect ")
            .skip(1)
            .find(|rect| rect.contains("fill=\"none\""))
            .map(|rect| number(rect, "x") + number(rect, "width"))
            .unwrap();
        let mut lifelines: Vec<f32> = svg
            .split("<rect ")
            .skip(1)
            .filter(|rect| rect.contains("rx=\"2.5\""))
            .map(|rect| number(rect, "x") + number(rect, "width") / 2.0)
            .collect();
        lifelines.sort_by(f32::total_cmp);
        lifelines.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        (words, frame, lifelines)
    };
    // Over B and C: the words end their margin before C's lifeline.
    let (words, frame, lifelines) = measured(
        "A -> B : x\nloop every day until the order is shipped\nB -> C : still reserved?\nend",
    );
    assert!(
        words + FRAME <= lifelines[2] + 0.01,
        "{words} {lifelines:?}"
    );
    assert!(words + FRAME <= frame + 0.01, "{words} {frame}");
    // Over B alone: inside the frame, which keeps clear of C.
    let (words, frame, lifelines) = measured(
        "A -> B : x\nloop every day until the order is shipped\nB -> B : again\nend\nB -> C : y",
    );
    assert!(words + FRAME <= frame + 0.01, "{words} {frame}");
    assert!(
        frame + BAR / 2.0 + FRAME <= lifelines[2] + 0.01,
        "{frame} {lifelines:?}"
    );
}

#[test]
fn a_rect_is_as_wide_as_what_it_holds() {
    let drawn = |body: &str, check: &dyn Fn(&Drawer)| {
        let d = crate::sequence::from_mermaid(&format!(
            "sequenceDiagram\n  participant A\n  participant B\n  participant C\n{body}"
        ))
        .unwrap();
        let skin = Skin::from_params(&d.frame.skinparams).unwrap();
        let (drawer, _) = laid(&d, &skin).unwrap();
        check(&drawer);
    };
    // Over B and C, with its room around them: not over A.
    drawn("  rect rgb(240, 248, 255)\n    B->>C: x\n  end\n", &|d| {
        let band = &d.highlights[0];
        assert!(
            band.left > d.x[0] && band.left < d.x[1],
            "{:?} {:?}",
            d.x,
            band.left
        );
        assert!(band.right > d.x[2], "{:?} {:?}", d.x, band.right);
    });
    // A rect inside widens the one around it; one holding nothing
    // spans the participants.
    drawn(
        "  rect rgb(240, 248, 255)\n    rect rgb(200, 200, 255)\n      B->>C: x\n    end\n  end\n  rect rgb(240, 248, 255)\n  end\n",
        &|d| {
            let (inner, outer, empty) = (&d.highlights[0], &d.highlights[1], &d.highlights[2]);
            assert!(outer.left < inner.left && outer.right > inner.right);
            assert!(empty.left < d.x[0] && empty.right > d.x[2]);
        },
    );
}

#[test]
fn a_delay_s_words_stand_between_two_lifelines_where_they_fit() {
    let svg = crate::render(
        "participant Reader\nparticipant Shop\nparticipant Orders\nparticipant Stock\nReader -> Shop : x\n... two days later ...\nShop -> Stock : y",
    )
    .unwrap();
    let number = |tag: &str, name: &str| -> f32 {
        format!(" {tag}")
            .split(&format!(" {name}=\""))
            .nth(1)
            .and_then(|rest| rest.split('"').next()?.parse().ok())
            .unwrap()
    };
    let words = svg
        .split("<tspan ")
        .skip(1)
        .find(|tspan| tspan.contains(">two days later"))
        .map(|tspan| {
            (
                number(tspan, "x"),
                number(tspan, "x") + number(tspan, "textLength"),
            )
        })
        .unwrap();
    for lifeline in svg
        .split("<rect ")
        .skip(1)
        .filter(|rect| rect.contains("rx=\"2.5\""))
        .map(|rect| number(rect, "x") + number(rect, "width") / 2.0)
    {
        assert!(
            lifeline <= words.0 - DELAY_ROOM + 0.01 || lifeline >= words.1 + DELAY_ROOM - 0.01,
            "{lifeline} {words:?}"
        );
    }
}

#[test]
fn the_dotted_lifeline_stops_short_of_a_delay_s_words_over_it() {
    laid_out(
        "A -> A : x\n... a long while passes here, longer than the room ...\nA -> A : y",
        |d| {
            let (_, _, words) = d.delays[0];
            assert!(words.is_some_and(|[left, _, right, _]| left < d.x[0] && right > d.x[0]));
        },
    );
    let svg = crate::render(
        "A -> A : x\n... a long while passes here, longer than the room ...\nA -> A : y",
    )
    .unwrap();
    // Two dotted runs, one above the words and one below.
    assert_eq!(svg.matches("stroke-dasharray=\"1,4\"").count(), 2, "{svg}");
    // A delay without words leaves the lone lifeline whole, and asks
    // for no room.
    laid_out("A -> A : x\n...\nA -> A : y", |d| {
        assert!(d.delays[0].2.is_none() && d.drawn.delays.is_empty());
    });
    let svg = crate::render("A -> A : x\n...\nA -> A : y").unwrap();
    assert_eq!(svg.matches("stroke-dasharray=\"1,4\"").count(), 1, "{svg}");
}

#[test]
fn a_rect_that_holds_nothing_widens_no_frame_around_it() {
    let d = crate::sequence::from_mermaid(
        "sequenceDiagram\n  participant A\n  participant B\n  participant C\n  loop every minute\n    B->>C: ping\n    rect rgb(200, 200, 255)\n    end\n  end\n",
    )
    .unwrap();
    let skin = Skin::from_params(&d.frame.skinparams).unwrap();
    let (drawer, _) = laid(&d, &skin).unwrap();
    let frame = &drawer.drawn.frames[0];
    // Around B and C, clear of A's lifeline, which keeps its place.
    assert!(
        frame.left > drawer.x[0] + FRAME - 0.01,
        "{} {:?}",
        frame.left,
        drawer.x
    );
    let without = crate::sequence::from_mermaid(
        "sequenceDiagram\n  participant A\n  participant B\n  participant C\n  loop every minute\n    B->>C: ping\n  end\n",
    )
    .unwrap();
    let (plain, _) = laid(&without, &skin).unwrap();
    assert_eq!(drawer.x, plain.x);
}

#[test]
fn a_number_s_circle_stays_in_its_band_and_off_the_words() {
    let body: String = (1..=10).map(|i| format!("  A->>A: think {i}\n")).collect();
    let d = crate::sequence::from_mermaid(&format!(
        "sequenceDiagram\n  autonumber\n  participant A\n  participant B\n  rect rgb(240, 248, 255)\n    A->>B: hello\n  end\n{body}"
    ))
    .unwrap();
    let skin = Skin::from_params(&d.frame.skinparams).unwrap();
    let (drawer, canvas) = laid(&d, &skin).unwrap();
    let svg = canvas.finish(MARGIN, skin.background);
    // The rect holds the circle at the start of its arrow.
    let band = &drawer.highlights[0];
    let step = &drawer.steps[0];
    let (x, y) = step.points[0];
    let Some(Measured::Message { number, .. }) = drawer
        .measured
        .iter()
        .find(|m| matches!(m, Measured::Message { .. }))
    else {
        panic!("no message");
    };
    let radius = circle_radius(number);
    assert!(band.bottom >= y + radius, "{} {y} {radius}", band.bottom);
    assert!(band.left <= x - radius, "{} {x} {radius}", band.left);
    // A self message's words start clear of the circle of `10`.
    let tenth = &drawer.steps[10];
    let (x, _) = tenth.points[0];
    let words = svg
        .split("<tspan ")
        .find(|tspan| tspan.contains(">think 10<"))
        .and_then(|tspan| {
            tspan
                .split("x=\"")
                .nth(1)?
                .split('"')
                .next()?
                .parse::<f32>()
                .ok()
        })
        .unwrap();
    let ten = drawer
        .measured
        .iter()
        .rev()
        .find_map(|m| match m {
            Measured::Message { number, .. } => Some(circle_radius(number)),
            _ => None,
        })
        .unwrap();
    assert!(words >= x + ten, "{words} {x} {ten}");
}

#[test]
fn a_frame_holds_the_head_of_one_it_creates() {
    let svg = crate::render(
        "participant \"A rather long participant name\" as B\nopt make\ncreate B\nA -> B : new\nend",
    )
    .unwrap();
    let frame = svg
        .split("<rect ")
        .skip(1)
        .find(|rect| rect.contains("fill=\"none\""))
        .unwrap();
    let head = svg
        .split("<rect ")
        .skip(1)
        .find(|rect| rect.contains(" width=\"214."))
        .unwrap_or_else(|| panic!("{svg}"));
    let number = |rect: &str, name: &str| -> f32 {
        format!(" {rect}")
            .split(&format!(" {name}=\""))
            .nth(1)
            .and_then(|rest| rest.split('"').next()?.parse().ok())
            .unwrap()
    };
    assert!(number(frame, "x") >= 0.0, "{svg}");
    assert!(
        number(frame, "x") <= number(head, "x") - FRAME + 0.01,
        "{svg}"
    );
    assert!(
        number(frame, "x") + number(frame, "width")
            >= number(head, "x") + number(head, "width") + FRAME - 0.01,
        "{svg}"
    );
}

/// Each case the reviews of F6 and F7 found: a frame's side, its words
/// or a note beside a lifeline crowding a lifeline or a bar it does not
/// belong to, a frame past the picture. Drawn with the room found, the
/// drawing finds no more lacking.
#[test]
fn the_room_found_by_drawing_leaves_nothing_crowded() {
    let cases = [
        "participant A\nparticipant B\nparticipant C\nopt y\nA -> B : x\nnote left : n\nactivate B\nend\nB -> C : z",
        "participant \"A rather long participant name\" as C\nparticipant A\nparticipant B\nactivate B\nopt make\ncreate C\nA -> C : new\nend",
        "participant A\nparticipant B\nparticipant \"A rather long participant name\" as C\nactivate A\nopt make\ncreate C\nB -> C : new\nend",
        "participant A\nparticipant B\nA -> B : m\nloop every day until the order is shipped\nB ->] : n\nend\nA ->] : out",
        "A -> C ++ : x\nloop every day until the order is shipped\nB -> C : still\nend\nC --> A --",
        "participant A\nparticipant B\nparticipant C\nB -> C ++ : x\nloop every day until the order is shipped\nB -> C : still\nend\nC --> B --",
        "participant A\nparticipant B\nopt a\nopt b\nnote left of A : hello there\nend\nend",
        "activate A\nactivate A\nactivate A\nA -> B ++ : x\nloop l\nalt a\nopt o\ngroup g\nB -> C : z\nend\nend\nend\nend",
        "A -> B ++ : x\nB -> B ++ : s\nB -> B ++ : t\nloop l\nalt a\nopt o\ngroup g\nA -> B : z\nend\nend\nend\nend\nB -> C ++: w\nC -> D : v",
        "participant A\nparticipant B\nparticipant C\nactivate C\nA -> B ++ : x\nB -> B ++ : s\nB -> B ++ : t\nloop l\nalt a\nopt o\ngroup g\nA -> B : z\nend\nend\nend\nend\nB -> C : w",
        "A -> B ++ : x\nB -> B ++ : s\nB -> B ++ : t\nA -> B : msg\nnote right : a note on the right\nB -> C : z",
        "A -> B ++ : x\nB -> B ++ : s\nB -> B ++ : t\nB -> A : msg\nnote left : a note on the left\nB -> C : z",
        "participant A\nparticipant B\nactivate A\nA -> B : x\nopt o\nnote left of B : a longish note here\nB -> B : y\nend",
        "participant B\nparticipant C\nactivate C\nloop every day until the order is shipped\nnote right of B : n\nend\nB -> C : w",
        "participant A\nparticipant B\nparticipant C\nactivate C\nopt o\nA -> B : m\nB -> B : a longer self text\nend\nB -> C : z",
        "A -> B : x\nloop every day until the order is shipped\nB -> C : still reserved?\nend",
        "participant A\nparticipant B\nopt o\nnote left of B : a longish note here\nend",
        "A -> B ++ : x\nB -> B ++ : s\nB -> B ++ : t\nA -> B : msg\nnote right : a long note on the right",
        "participant A\nparticipant B\ngroup g\n[-> A : request\nend",
        "skinparam sequenceMessageAlign right\nparticipant A\nparticipant B\ngroup g\nB ->] : out\nend",
    ];
    for body in cases {
        let crate::Diagram::Sequence(d) = crate::parse(body).unwrap() else {
            panic!("not a sequence diagram");
        };
        let skin = Skin::from_params(&d.frame.skinparams).unwrap();
        let (drawer, _) = laid(&d, &skin).unwrap();
        let more = drawer.crowded();
        assert!(
            more.is_empty(),
            "{body}: {:?} {:?} {:?}",
            more.need,
            more.left,
            more.right
        );
    }
}

#[test]
fn a_bar_opened_after_a_note_beside_its_message_takes_the_arrow() {
    // The arrow ends at the bar's side, not on the lifeline inside it.
    let body = "A -> B : x\nnote left : n\nactivate B\nB -> A : y";
    laid_out(body, |d| {
        let end = d.steps[0].points.last().unwrap().0;
        assert!((end - (d.x[1] - BAR / 2.0)).abs() < 0.01, "{end} {:?}", d.x);
    });
}

#[test]
fn a_message_creating_a_wide_head_keeps_its_words_between_its_ends() {
    let body = "participant \"A rather long participant name\" as C\nparticipant A\ncreate C\nA -> C : a message with some words";
    laid_out(body, |d| {
        let k =
            d.d.items
                .iter()
                .position(|item| matches!(item, Item::Message(_)))
                .unwrap();
        let room = d.x[1] - (d.x[0] + d.cols[0].half());
        assert!(room >= d.message_text_width(k), "{room} {:?}", d.x);
    });
}

#[test]
fn a_frame_holding_a_message_from_an_edge_reaches_the_edge_once_drawn() {
    for body in [
        "participant A\nparticipant B\ngroup g\n[-> A : request\nend",
        "skinparam sequenceMessageAlign right\nparticipant A\nparticipant B\ngroup g\nB ->] : out\nend",
    ] {
        laid_out(body, |d| {
            let frame = &d.drawn.frames[0];
            assert!(frame.left >= -0.01, "{body}: {}", frame.left);
            assert!(
                frame.right <= d.right_edge + 0.01,
                "{body}: {}",
                frame.right
            );
        });
        // As wide as drawn once: the columns did not move for it.
        let svg = crate::render(body).unwrap();
        let once = {
            let crate::Diagram::Sequence(d) = crate::parse(body).unwrap() else {
                panic!()
            };
            let skin = Skin::from_params(&d.frame.skinparams).unwrap();
            let mut canvas = Canvas::new(&skin.font_name, skin.monochrome);
            let family = canvas.family();
            let mut drawer = Drawer::new(&d, &skin, family).unwrap();
            drawer.place();
            drawer.run(&mut canvas);
            drawer.x.clone()
        };
        let mut x = Vec::new();
        laid_out(body, |d| x = d.x.clone());
        assert_eq!(x, once, "{body}: {svg}");
    }
}

#[test]
fn a_note_beside_a_message_stands_clear_of_the_next_lifeline_as_drawn() {
    let svg = crate::render(
        "A -> B ++ : x\nB -> B ++ : s\nB -> B ++ : t\nA -> B : msg\nnote right : a note on the right\nB -> C : z",
    )
    .unwrap();
    let number = |tag: &str, name: &str| -> Option<f32> {
        format!(" {tag}")
            .split(&format!(" {name}=\""))
            .nth(1)?
            .split('"')
            .next()?
            .parse()
            .ok()
    };
    // The note's outline, a path that closes, ends before C's lifeline,
    // the middle of the rightmost head.
    let note = svg
        .split("<path d=\"M")
        .skip(1)
        .filter_map(|rest| rest.split('"').next()?.strip_suffix(" Z"))
        .flat_map(|outline| {
            outline
                .split([' ', 'L'])
                .filter_map(|pair| pair.split(',').next()?.parse::<f32>().ok())
                .collect::<Vec<_>>()
        })
        .fold(f32::MIN, f32::max);
    let c = svg
        .split("<rect ")
        .skip(1)
        .filter(|rect| rect.contains("rx=\"2.5\""))
        .filter_map(|rect| Some(number(rect, "x")? + number(rect, "width")? / 2.0))
        .fold(f32::MIN, f32::max);
    assert!(note <= c - 5.0 + 0.01, "{note} {c}");
}

#[test]
fn a_note_beside_a_message_stands_beside_the_bars_at_its_end() {
    let body = "A -> B ++ : x\nB -> B ++ : s\nB -> B ++ : t\nA -> B : msg\nnote right : a note on the right";
    let mut x = Vec::new();
    let mut note = 0.0;
    laid_out(body, |d| {
        x = d.x.clone();
        note = d.drawn.notes[0].at[0];
    });
    // B's three bars reach 5 + 2 × 5 past its lifeline.
    assert!(
        note >= x[1] + BAR / 2.0 + 2.0 * BAR_SHIFT + 5.0 - 0.01,
        "{note} {x:?}"
    );
}

#[test]
fn heads_repeat_below_unless_hidden_or_destroyed() {
    let svg = crate::render("A -> B\nA -> C").unwrap();
    assert_eq!(count(&svg, ">A</tspan>"), 2);
    let svg = crate::render("hide footbox\nA -> B").unwrap();
    assert_eq!(count(&svg, ">A</tspan>"), 1);
    let svg = crate::render("A -> B\ndestroy B").unwrap();
    assert_eq!(count(&svg, ">B</tspan>"), 1);
    let svg = crate::render("participant X\nA -> B\nhide unlinked").unwrap();
    assert_eq!(count(&svg, ">X</tspan>"), 0);
}

/// A note leaves the message before it the last arrow, as PlantUML
/// reads it: a participant destroyed or a bar opened after the note
/// ends or starts at that message; after a group it is a row of its
/// own.
#[test]
fn a_note_leaves_its_message_the_cross_and_the_bar() {
    let mut arrow = 0.0;
    laid_out("A -> B : q\ndestroy B", |d| arrow = d.life_end[1].unwrap());
    laid_out(
        "A -> B : q\nnote over B : x\nnote over A, B : y\ndestroy B",
        |d| {
            assert_eq!(d.life_end[1], Some(arrow));
        },
    );
    laid_out("A -> B : q\nnote over B : x\nactivate B\nB -> A : r", |d| {
        assert_eq!(d.bars[0].start, arrow);
    });
    laid_out("A -> B : q\nalt ok\n  A -> B : r\nend\ndestroy B", |d| {
        assert!(d.life_end[1].unwrap() > arrow + 40.0);
    });
    // The message stops at the bar it opens across the note, its
    // edge, as it does at one opened right after it; a message to
    // itself comes back to the edge too.
    let tip = |source: &str| {
        let svg = crate::render(source).unwrap();
        let arrow = svg.split("<polygon points=\"").nth(1).unwrap();
        let first = arrow.split(' ').nth(1).unwrap();
        first.split(',').next().unwrap().parse::<f32>().unwrap()
    };
    assert_eq!(
        tip("A -> B : q\nnote over B : x\nactivate B\nB -> A : r"),
        tip("A -> B : q\nactivate B\nnote over B : x\nB -> A : r")
    );
    // A bar opened at the message and closed after a note on it spans
    // the note, as PlantUML draws it.
    laid_out(
        "A -> B : q\nactivate B\nnote over B : x\ndeactivate B\nB -> A : r",
        |d| {
            assert!(d.bars[0].end > d.bars[0].start + 20.0, "{}", d.bars[0].end);
        },
    );
    let (mut alone, mut noted) = (Vec::new(), Vec::new());
    laid_out("A -> A : self\nactivate A", |d| alone = d.bars.clone());
    laid_out("A -> A : self\nnote left of A : n\nactivate A", |d| {
        noted = d.bars.clone()
    });
    assert_eq!(alone[0].start, noted[0].start);
}

/// Mermaid opens and closes a bar after a note below the note: its
/// notes leave no message the last arrow.
#[test]
fn a_mermaid_note_keeps_the_bar_below_it() {
    let d = super::super::from_mermaid(
        "sequenceDiagram\n  A->>B: q\n  Note over B: a note\n  activate B\n  B->>A: r\n  deactivate B\n",
    )
    .unwrap();
    assert!(!d.through_notes);
    let skin = Skin::from_params(&d.frame.skinparams).unwrap();
    let (drawer, _) = laid(&d, &skin).unwrap();
    let mut plantuml = 0.0;
    laid_out(
        "A -> B : q\nnote over B : a note\nactivate B\nB -> A : r",
        |d| plantuml = d.bars[0].start,
    );
    assert!(
        drawer.bars[0].start > plantuml + 20.0,
        "{}",
        drawer.bars[0].start
    );
}

#[test]
fn created_participants_start_at_their_message() {
    laid_out(
        "A -> B : one\ncreate C\nA -> C : new\nC -> C : self\ndestroy C",
        |d| {
            let (a, c) = (d.life_start[0], d.life_start[2]);
            assert!(c > a + 20.0, "{a} {c}");
            let end = d.life_end[2].unwrap();
            assert!(end > c);
        },
    );
    // With a note between `create` and the message, the head still
    // waits for the message; `**` on it is the same creation.
    for source in [
        "A -> B : one\ncreate C\nnote over A : wait\nA -> C : new",
        "A -> B : one\ncreate C\nnote over A : wait\nA -> C ** : new",
    ] {
        laid_out(source, |d| {
            let head = d.life_start[2] - d.cols[2].height / 2.0;
            assert!(d.cols[2].created_by == Some(2), "{source}");
            assert!(head > d.life_start[0] + 40.0, "{source}: {head}");
        });
    }
}

#[test]
fn activations_follow_their_messages() {
    laid_out(
        "A -> B ++ : call\nB -> C ++ : more\nC --> B -- : done\nB --> A -- : done",
        |d| {
            assert_eq!(d.bars.len(), 2);
            let b = d.bars.iter().find(|b| b.column == 1).unwrap();
            let c = d.bars.iter().find(|b| b.column == 2).unwrap();
            assert!(
                b.start < c.start && c.end < b.end,
                "{} {} {} {}",
                b.start,
                c.start,
                c.end,
                b.end
            );
        },
    );
    // Nested on the same participant: shifted to the right.
    laid_out("A -> A ++ : one\nA -> A ++ : two", |d| {
        let depths: Vec<usize> = d.bars.iter().map(|b| b.depth).collect();
        assert_eq!(depths, [0, 1]);
    });
}

#[test]
fn frames_hold_what_is_inside() {
    let svg = crate::render("A -> B\nloop forever\n  B -> C : again\nend").unwrap();
    assert!(svg.contains(">loop</tspan>") && svg.contains(">[forever]</tspan>"));
    laid_out(
        "A -> B\nalt x\n  B -> C\n  opt y\n    B -> C\n  end\nend",
        |d| {
            assert!(d.groups.is_empty());
        },
    );
}

/// `&` puts a message at the height of the one before: the arrows
/// lie on one line, under the taller text, and what follows comes
/// after both.
#[test]
fn messages_together_share_their_arrow_height() {
    let arrows = |source: &str| {
        let mut ys = Vec::new();
        laid_out(source, |d| {
            ys = d.steps.iter().map(|step| step.points[0].1).collect();
        });
        ys
    };
    let ys = arrows("A -> B : one\n& B -> C : two\\nlines\n& C -> D\nA -> B : next");
    assert_eq!(ys[0], ys[1]);
    assert_eq!(ys[0], ys[2]);
    let alone = arrows("B -> C : two\\nlines\nA -> B : next");
    assert_eq!(&ys[2..], &alone[..], "as far down as the tallest alone");

    // A note beside a message begins where the message begins.
    let mut heights = (0.0, 0.0);
    laid_out("A -> B : one\n& note over C : c\\nc\\nc\\nc", |d| {
        heights.0 = d.y
    });
    laid_out("note over C : c\\nc\\nc\\nc", |d| heights.1 = d.y);
    assert_eq!(heights.0, heights.1);
}

/// A note that would lie on the note before it stands below it.
#[test]
fn a_note_on_the_note_before_stands_below() {
    let height = |body: &str| {
        let mut y = 0.0;
        laid_out(body, |d| y = d.y);
        y
    };
    let below = height("note over A : one\nnote over A : two");
    assert_eq!(height("note over A : one\n/ note over A : two"), below);
    assert_eq!(height("note over A : one\n/ note across : two"), below);
    assert_eq!(height("note over A, B : one\n/ note over B : two"), below);
    // Left and right of one lifeline there is room for both.
    assert!(height("note left of A : one\n/ note right of A : two") < below);
    assert!(height("note over A : one\n/ note over B : two") < below);
}

/// Notes at one height stand beside one another, however wide.
#[test]
fn notes_together_make_room_for_one_another() {
    let wide = "a note that is wide enough";
    let half = width(wide, 13.0) / 2.0;
    let apart = columns(&format!("note over A : {wide}\n/ note over B : {wide}"));
    assert!(apart[1] - apart[0] >= 2.0 * half + NOTE_GAP, "{apart:?}");
    let stacked = columns(&format!("note over A : {wide}\nnote over B : {wide}"));
    assert!(stacked[1] - stacked[0] < apart[1] - apart[0]);
    let sides = columns(&format!(
        "note right of A : {wide}\n/ note left of B : {wide}"
    ));
    assert!(sides[1] - sides[0] >= 4.0 * half + NOTE_GAP, "{sides:?}");
}

#[test]
fn declines_what_it_cannot_draw() {
    for (source, line, part) in [
        ("participant A #red-nocolor", Some(0), "gradient"),
        ("title alone", None, "nothing but its title"),
        ("skinparam shadowing false", None, "the diagram is empty"),
        ("", None, "the diagram is empty"),
        ("== Part ==", None, "needs a participant"),
    ] {
        let err = crate::render(source).unwrap_err();
        assert_eq!(err.line, line, "{source}: {err:?}");
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
        // Nothing at all is a mistake PlantUML would only greet; a title
        // alone PlantUML draws.
        assert!(crate::render("").unwrap_err().refused);
        assert!(!crate::render("title alone").unwrap_err().refused);
    }
}

/// Its participants, messages, notes and fragments carry ids from the
/// source, but the picture is drawn as a whole: a pane fades it and a
/// build uncovers it from the top down (docs/adr/0037).
#[test]
fn its_elements_have_ids_from_the_source() {
    let source = "actor User\nparticipant \"Web app\" as Web\nbox Back\nparticipant Api\nend box\nUser -> Web : log in\nnote right : first\nactivate Web\nalt ok\n  Web -> Api : check\nend\n== Done ==\nnote over User : bye\n...later...\nref over User, Web : more\nUser -> Api\ndestroy Api";
    let svg = crate::render(source).unwrap();
    for id in [
        "actor-User",
        "participant-Web",
        "participant-Api",
        "box-Back",
        "message-User-Web-log_20_in",
        "note-message-User-Web-log_20_in-right-1",
        "alt-ok",
        "message-Web-Api-check",
        "divider-Done",
        "note-actor-User-over-1",
        "delay-later",
        "ref-more",
        "message-User-Api",
    ] {
        assert_eq!(count(&svg, &format!(" id=\"{id}\"")), 1, "{id}");
    }
    // A participant's head, foot, lifeline and bar are all its own;
    // its id is on its head, not on the lifeline under it.
    assert!(count(&svg, r#"<g class="participant-Web""#) >= 3, "{svg}");
    let head = r#"<g class="participant-Web" id="participant-Web""#;
    let at = svg.find(head).unwrap();
    let close = svg[at..].find('>').unwrap() + at + 1;
    assert!(
        !svg[close..].starts_with("<line"),
        "{}",
        &svg[close..close + 200]
    );
    assert!(svg.contains(crate::NAMED) && !svg.contains(crate::svg::MARKED));
    assert!(crate::has_parts(&svg) && !crate::glides_by_parts(&svg));
    // The same source, the same ids.
    assert_eq!(svg, crate::render(source).unwrap());
}

/// A box with no one to show is not drawn, and the next keeps its own
/// name.
#[test]
fn a_box_keeps_its_name_after_one_not_drawn() {
    let svg = crate::render(
        "hide unlinked\nbox Idle\nparticipant X\nend box\nbox Back\nparticipant Api\nend box\nUser -> Api : go",
    )
    .unwrap();
    assert!(
        svg.contains(r#" id="box-Back""#) && !svg.contains("box-Idle"),
        "{svg}"
    );
}

#[test]
fn monochrome_and_colors() {
    let svg = crate::render("participant A #ff0000\nA -[#00ff00]> A").unwrap();
    assert!(svg.contains("#FF0000") && svg.contains("#00FF00"));
    let svg = crate::render("skinparam monochrome true\nparticipant A #ff0000\nA -> A").unwrap();
    assert!(!svg.contains("#FF0000") && svg.contains("#4D4D4D"));
}

/// The cross of a destroyed participant is PlantUML's red. The
/// lifelines' color sets it too, and so does a style for `destroy`:
/// of the two the later wins, as in PlantUML. Monochrome grays it.
#[test]
fn a_destroyed_participant_s_cross_is_red_until_set() {
    let cross = |head: &str| {
        let svg = crate::render(&format!("{head}\nA -> B\ndestroy B")).unwrap();
        let strokes: Vec<&str> = svg
            .split("<line ")
            .skip(1)
            .filter(|l| l.contains(r#"stroke-width="2""#))
            .filter_map(|l| l.split(r#"stroke=""#).nth(1)?.split('"').next())
            .collect();
        assert_eq!(strokes.len(), 2, "{svg}");
        assert_eq!(strokes[0], strokes[1]);
        strokes[0].to_owned()
    };
    assert_eq!(cross(""), "#A80036");
    let lifeline = "skinparam SequenceLifeLineBorderColor #00AA00";
    let style = "<style>\ndestroy { LineColor #0000FF }\n</style>";
    assert_eq!(cross(lifeline), "#00AA00");
    assert_eq!(cross(&format!("{lifeline}\n{style}")), "#0000FF");
    assert_eq!(cross(&format!("{style}\n{lifeline}")), "#00AA00");
    let nested =
        "<style>\nsequenceDiagram {\n  lifeLine {\n    LineColor #00AA00\n  }\n}\n</style>";
    assert_eq!(cross(nested), "#00AA00");
    assert_eq!(cross("skinparam monochrome true"), "#383838");
    // PlantUML takes no skinparam for the cross alone, nor the short
    // name for the lifelines, which leaves it red.
    assert!(crate::render("skinparam SequenceDestroyColor #0000FF\nA -> B").is_err());
    assert_eq!(cross("skinparam LifeLineBorderColor #00AA00"), "#A80036");
    // Only its color is drawn so far.
    assert!(crate::render("<style>\ndestroy { LineThickness 5 }\n</style>\nA -> B").is_err());
}
