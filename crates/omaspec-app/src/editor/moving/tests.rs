use super::script::{Pick, choose, event_of};
use super::*;

/// Drawn without a GPU, which takes longer than a frame lasts, a play
/// still has every frame: each is a tick after the one before, on the
/// recording's own clock. So it comes out the same each time.
#[test]
fn a_recorded_play_has_every_frame_however_slow_the_drawing() {
    let work = std::env::temp_dir().join(format!("omaspec-moving-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let file = work.join("door.puml");
    std::fs::write(
        &file,
        "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n",
    )
    .unwrap();
    let record = |name: &str| {
        let output = work.join(name);
        let told = play(&Moving {
            file: file.clone(),
            text: None,
            output: output.clone(),
            events: vec!["open".into()],
            steps: Some(1),
            width: Some(200),
            size: None,
            fps: Some(5),
            folds: Vec::new(),
            dives: Vec::new(),
            builds: false,
            bare: false,
            no_bar: false,
            lockstep: false,
            history: false,
            travel: None,
            traffic: Vec::new(),
            themes: None,
            ink: false,
            look: None,
            timing: Default::default(),
            whole: false,
            theme: Some("built-in".into()),
            file_colors: false,
            root: None,
            forced: None,
            renderer: Some("tiny-skia"),
            quality: super::super::gifs::Quality::default(),
        })
        .unwrap();
        (told, std::fs::read(output).unwrap())
    };
    let (told, first) = record("first.gif");
    let (_, second) = record("second.gif");
    let frames: usize = told
        .split('(')
        .nth(1)
        .and_then(|rest| rest.split(' ').next())
        .and_then(|count| count.parse().ok())
        .unwrap();
    // The light runs along the arrow for most of a second, at 5 frames
    // a second, each frame a little further on.
    assert!(frames >= 4, "{told}");
    assert!(first == second, "two recordings of one play differ");
    // As wide as asked, though the door drawn twice would be wider.
    assert_eq!(u16::from_le_bytes([first[6], first[7]]), 200);
    let _ = std::fs::remove_dir_all(&work);
}

/// A scenario plays every message without `--steps` (REQ-108): it
/// stopped at the eighth of thirteen, silently. One stopped short by
/// `--steps` says so, and steps past its end add nothing.
#[test]
fn a_scenario_plays_every_message_and_says_where_it_stopped() {
    let work = std::env::temp_dir().join(format!("omaspec-scenario-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let file = work.join("ping.puml");
    let messages: String = (1..=10).map(|n| format!("A -> B : m{n}\n")).collect();
    std::fs::write(&file, format!("@startuml\n{messages}@enduml\n")).unwrap();
    let record = |steps: Option<usize>| {
        let told = play(&Moving {
            file: file.clone(),
            text: None,
            output: work.join("ping.gif"),
            events: Vec::new(),
            steps,
            width: Some(200),
            size: None,
            fps: Some(4),
            folds: Vec::new(),
            dives: Vec::new(),
            builds: false,
            bare: false,
            no_bar: false,
            lockstep: false,
            history: false,
            travel: None,
            traffic: Vec::new(),
            themes: None,
            ink: false,
            look: None,
            timing: Default::default(),
            whole: false,
            theme: Some("built-in".into()),
            file_colors: false,
            root: None,
            forced: None,
            renderer: Some("tiny-skia"),
            quality: super::super::gifs::Quality::default(),
        })
        .unwrap();
        let frames: usize = told
            .split('(')
            .nth(1)
            .and_then(|rest| rest.split(' ').next())
            .and_then(|count| count.parse().ok())
            .unwrap();
        (told, frames)
    };
    let (whole, frames) = record(None);
    assert!(whole.ends_with(", played)"), "{whole}");
    let (short, fewer) = record(Some(3));
    assert!(short.ends_with(", played 3 of 10 messages)"), "{short}");
    assert!(fewer < frames, "{fewer} of {frames}");
    assert_eq!(
        stopped(0, 1, paper::ScenarioKind::Messages, false, true),
        "played 0 of 1 message"
    );
    assert_eq!(
        stopped(50, 300, paper::ScenarioKind::Commits, false, false),
        "played 50 of 300 commits; --steps 300 plays them all"
    );
    assert_eq!(
        stopped(2, 5, paper::ScenarioKind::Messages, true, true),
        "played 2 of 5 steps"
    );
    assert_eq!(
        stopped(3, 6, paper::ScenarioKind::Timing, false, true),
        "played 3 of 6 moments"
    );
    let (past, more) = record(Some(30));
    assert!(past.ends_with(", played)"), "{past}");
    assert_eq!(more, frames, "steps past the end held again");
    let _ = std::fs::remove_dir_all(&work);
}

/// REQ-122: a diagram nothing plays says what moves of it instead.
#[test]
fn a_diagram_nothing_plays_names_the_films_it_takes() {
    let work = std::env::temp_dir().join(format!("omaspec-play-flow-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let file = work.join("flow.mmd");
    std::fs::write(&file, "flowchart LR\n  A --> B\n").unwrap();
    let err = play(&Moving {
        file: file.clone(),
        text: None,
        output: work.join("flow.gif"),
        events: Vec::new(),
        steps: None,
        width: Some(200),
        size: None,
        fps: Some(10),
        folds: Vec::new(),
        dives: Vec::new(),
        builds: false,
        bare: false,
        no_bar: false,
        lockstep: false,
        history: false,
        travel: None,
        traffic: Vec::new(),
        themes: None,
        ink: false,
        look: None,
        timing: super::super::gifs::Timing::default(),
        whole: false,
        theme: Some("built-in".into()),
        file_colors: false,
        root: None,
        forced: None,
        renderer: Some("tiny-skia"),
        quality: super::super::gifs::Quality::default(),
    })
    .unwrap_err()
    .to_string();
    for named in ["can be played", "--build", "--ink", "--themes"] {
        assert!(err.contains(named), "{named}: {err}");
    }
    let _ = std::fs::remove_dir_all(&work);
}

/// REQ-109: `--look` draws a film in Omaspec's palette, light or
/// dark, around the diagram in that look; it is no longer left
/// unread, and with `--theme` a play says to take one.
#[test]
fn a_look_draws_the_film_in_omaspec_s_palette() {
    use crate::look::Look;
    let work = std::env::temp_dir().join(format!("omaspec-play-look-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let file = work.join("door.puml");
    std::fs::write(
        &file,
        "@startuml\n[*] --> Closed\nClosed --> Open : open\n@enduml\n",
    )
    .unwrap();
    let output = work.join("door.gif");
    let args = |look: Option<Look>, theme: Option<&str>, ink: bool| Moving {
        file: file.clone(),
        text: None,
        output: output.clone(),
        events: vec!["open".into()],
        steps: Some(1),
        width: Some(200),
        size: None,
        fps: Some(10),
        folds: Vec::new(),
        dives: Vec::new(),
        builds: false,
        bare: false,
        no_bar: false,
        lockstep: false,
        history: false,
        travel: None,
        traffic: Vec::new(),
        themes: None,
        ink,
        look,
        timing: super::super::gifs::Timing::default(),
        whole: false,
        theme: theme.map(str::to_owned),
        file_colors: false,
        root: None,
        forced: None,
        renderer: Some("tiny-skia"),
        quality: super::super::gifs::Quality::default(),
    };
    let white = omaspec_theme::Rgb::new(255, 255, 255);
    let (light, over) = colors(&args(Some(Look::Light), None, false)).unwrap();
    assert_eq!(light.palette.background, white);
    assert_eq!(light.palette.mode, omaspec_theme::Mode::Light);
    assert_eq!(over, Some(Look::Light.skin()));
    let (dark, over) = colors(&args(Some(Look::Dark), None, false)).unwrap();
    assert_eq!(dark.palette.mode, omaspec_theme::Mode::Dark);
    assert_eq!(over, Some(Look::Dark.skin()));
    let (_, over) = colors(&args(Some(Look::Auto), None, false)).unwrap();
    assert_eq!(over, Some(Look::Light.skin()), "auto is light in a film");
    let (_, over) = colors(&args(Some(Look::File), None, false)).unwrap();
    assert_eq!(over, Some(None), "the file's own colors");
    assert_eq!(
        colors(&args(None, Some("built-in"), false)).unwrap().1,
        None
    );
    let both = colors(&args(Some(Look::Light), Some("built-in"), false)).unwrap_err();
    assert!(both.to_string().contains("take one"), "{both}");
    // With --ink the look is what it inks into; --theme the film's.
    assert!(colors(&args(Some(Look::Vivid), Some("built-in"), true)).is_ok());
    let (built_in, over) = colors(&args(Some(Look::Omarchy), Some("built-in"), false)).unwrap();
    assert_eq!(built_in.name.as_deref(), Some("built-in"));
    assert_eq!(over, None);
    // Drawn: the light film's paper is white, the built-in theme's dark.
    let corner = |moving: &Moving| {
        play(moving).unwrap();
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options
            .read_info(std::fs::File::open(&output).unwrap())
            .unwrap();
        let frame = decoder.read_next_frame().unwrap().unwrap();
        (frame.buffer[0], frame.buffer[1], frame.buffer[2])
    };
    let (r, g, b) = corner(&args(Some(Look::Light), None, false));
    assert!(r > 240 && g > 240 && b > 240, "{r} {g} {b}");
    let (r, g, b) = corner(&args(None, Some("built-in"), false));
    assert!(r < 60 && g < 60 && b < 60, "{r} {g} {b}");
    let _ = std::fs::remove_dir_all(&work);
}

/// `--duration` and `--hold` on a plain play (REQ-092): the film lasts
/// as long as asked, its last state held as long as asked.
#[test]
fn a_play_lasts_and_holds_as_long_as_asked() {
    let work = std::env::temp_dir().join(format!("omaspec-timed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let file = work.join("door.puml");
    std::fs::write(
        &file,
        "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n",
    )
    .unwrap();
    let output = work.join("door.gif");
    let args = Moving {
        file: file.clone(),
        text: None,
        output: output.clone(),
        events: vec!["open".into(), "close".into()],
        steps: Some(2),
        width: Some(240),
        size: None,
        fps: Some(10),
        folds: Vec::new(),
        dives: Vec::new(),
        builds: false,
        bare: false,
        no_bar: false,
        lockstep: false,
        history: false,
        travel: None,
        traffic: Vec::new(),
        themes: None,
        ink: false,
        look: None,
        timing: super::super::gifs::Timing {
            duration: Some(9.0),
            hold: Some(2.5),
        },
        whole: false,
        theme: Some("built-in".into()),
        file_colors: false,
        root: None,
        forced: None,
        renderer: Some("tiny-skia"),
        quality: super::super::gifs::Quality::default(),
    };
    play(&args).unwrap();
    let mut decoder = gif::DecodeOptions::new()
        .read_info(std::fs::File::open(&output).unwrap())
        .unwrap();
    let mut delays = Vec::new();
    while let Some(frame) = decoder.read_next_frame().unwrap() {
        delays.push(frame.delay);
    }
    let _ = std::fs::remove_dir_all(&work);
    let total: u32 = delays.iter().map(|&d| u32::from(d)).sum();
    assert!((total as i32 - 900).abs() <= 10, "{total}: {delays:?}");
    assert_eq!(delays.last(), Some(&250), "{delays:?}");
}

/// The first frame kept is the play standing at its start (REQ-096),
/// at the frames a second a WebP has: the picture where it stays, the
/// veil down. Kept, the first frame showed the picture as large as
/// before the bar, cut at its top and not yet veiled, brighter than
/// the rest; and at 60 frames a second the veil was still coming.
#[test]
fn the_first_frame_of_a_play_has_the_picture_standing() {
    let work = std::env::temp_dir().join(format!("omaspec-first-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let file = work.join("door.puml");
    std::fs::write(
        &file,
        "@startuml\ntitle Door\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\nClosed --> Locked : lock\nLocked --> Closed : unlock\n@enduml\n",
    )
    .unwrap();
    let args = Moving {
        file: file.clone(),
        text: None,
        output: work.join("door.webp"),
        events: vec!["open".into()],
        steps: Some(1),
        width: Some(300),
        size: None,
        fps: None,
        folds: Vec::new(),
        dives: Vec::new(),
        builds: false,
        bare: false,
        no_bar: false,
        lockstep: false,
        history: false,
        travel: None,
        traffic: Vec::new(),
        themes: None,
        ink: false,
        look: None,
        timing: Default::default(),
        whole: false,
        theme: Some("built-in".into()),
        file_colors: false,
        root: None,
        forced: None,
        renderer: Some("tiny-skia"),
        quality: super::super::gifs::Quality::default(),
    };
    // The frames as the stage keeps them, before a file is written.
    let _clock = crate::clock::Recording::start();
    let fps = Film::Webp.usual_fps();
    let mut stage = Stage::new(&args, Film::Webp, fps).unwrap();
    stage.play(&args).unwrap();
    let _ = std::fs::remove_dir_all(&work);
    let (width, height) = stage.frames.size().unwrap();
    let mut frames = Vec::new();
    stage
        .frames
        .each(|rgba, _| {
            frames.push(rgba.to_vec());
            Ok(())
        })
        .unwrap();
    // Where the picture stands: the first row that differs from the
    // corner, the pane's ground: the paper's top edge. (A light's
    // glow reaches past the paper at its sides, never above it.)
    let top = |frame: &[u8]| {
        let ground = &frame[..3];
        (0..height).find(|&y| {
            frame[y * width * 4..(y + 1) * width * 4]
                .chunks(4)
                .any(|px| px[..3].iter().zip(ground).any(|(a, b)| a.abs_diff(*b) > 24))
        })
    };
    // How bright the picture is: a frame not veiled yet is brighter.
    let bright = |frame: &[u8]| {
        frame
            .chunks(4)
            .map(|px| u64::from(px[0]) + u64::from(px[1]) + u64::from(px[2]))
            .sum::<u64>() as f64
            / (width * height * 3) as f64
    };
    // In every frame, from the first one on: no glide to the fit over
    // the bar, no frame larger before it.
    let last = frames.last().unwrap();
    let stands = top(last).expect("the last frame shows the paper");
    for (i, frame) in frames.iter().enumerate() {
        assert_eq!(top(frame), Some(stands), "frame {i} of {}", frames.len());
    }
    // Under the veil from the first frame on, as at the end.
    let (first, end) = (bright(&frames[0]), bright(last));
    assert!(
        (first - end).abs() < 1.5,
        "the first frame {first:.1} against the last {end:.1}"
    );
}

/// The same play in full color: as many frames as the GIF's, each as
/// long as a tick, in a WebP and in an animated PNG; another ending is
/// refused before anything is drawn.
#[test]
fn a_play_is_written_in_full_color_by_its_ending() {
    let work = std::env::temp_dir().join(format!("omaspec-films-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let file = work.join("door.puml");
    std::fs::write(
        &file,
        "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n",
    )
    .unwrap();
    let moving = |name: &str, fps: Option<u32>| Moving {
        file: file.clone(),
        text: None,
        output: work.join(name),
        events: vec!["open".into()],
        steps: Some(1),
        width: Some(200),
        size: None,
        fps,
        folds: Vec::new(),
        dives: Vec::new(),
        builds: false,
        bare: false,
        no_bar: false,
        lockstep: false,
        history: false,
        travel: None,
        traffic: Vec::new(),
        themes: None,
        ink: false,
        look: None,
        timing: Default::default(),
        whole: false,
        theme: Some("built-in".into()),
        file_colors: false,
        root: None,
        forced: None,
        renderer: Some("tiny-skia"),
        quality: super::super::gifs::Quality::default(),
    };
    play(&moving("door.webp", Some(5))).unwrap();
    let bytes = std::fs::read(work.join("door.webp")).unwrap();
    let webp = image_webp::WebPDecoder::new(std::io::Cursor::new(&bytes)).unwrap();
    assert_eq!(webp.dimensions().0, 200);
    assert!(webp.num_frames() >= 4, "{}", webp.num_frames());

    play(&moving("door.png", Some(5))).unwrap();
    let bytes = std::fs::read(work.join("door.png")).unwrap();
    let png = png::Decoder::new(std::io::Cursor::new(&bytes))
        .read_info()
        .unwrap();
    assert_eq!(
        png.info().animation_control.unwrap().num_frames,
        webp.num_frames()
    );

    let err = play(&moving("door.mp4", None)).unwrap_err().to_string();
    assert!(err.contains("is no picture that moves"), "{err}");
    let err = play(&moving("door.gif", Some(60))).unwrap_err().to_string();
    assert_eq!(err, "--fps takes 1 to 50 for a GIF");
    assert!(play(&moving("door.webp", Some(61))).is_err());
    let _ = std::fs::remove_dir_all(&work);
}

/// A fold of a text that is in no file, as the editor hands over a tab
/// not saved: drawn from the text, the file only its name.
#[test]
fn a_fold_is_drawn_from_the_text_given() {
    let work = std::env::temp_dir().join(format!("omaspec-fold-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let moving = |fold: &str| {
        Moving {
        file: work.join("never-saved.puml"),
        text: Some(
            "@startuml\n[*] --> Off\nstate Brewing {\n  [*] --> Grinding\n}\nOff --> Brewing : start\n@enduml\n"
                .into(),
        ),
        output: work.join("fold.webp"),
        events: Vec::new(),
        steps: Some(0),
        width: Some(240),
        size: None,
        fps: Some(10),
        folds: vec![fold.to_owned()],
        dives: Vec::new(),
        builds: false,
        bare: false,
        no_bar: false,
            lockstep: false,
            history: false,
            travel: None,
            traffic: Vec::new(),
            themes: None,
            ink: false,
            look: None,
            timing: Default::default(),
        whole: true,
        theme: Some("built-in".into()),
        file_colors: false,
        root: None,
        forced: Some(Language::PlantUml),
        renderer: Some("tiny-skia"),
        quality: super::super::gifs::Quality::default(),
    }
    };
    let told = play(&moving("Brewing")).unwrap();
    assert!(told.contains("Brewing folded and unfolded"), "{told}");
    let bytes = std::fs::read(work.join("fold.webp")).unwrap();
    let webp = image_webp::WebPDecoder::new(std::io::Cursor::new(&bytes)).unwrap();
    assert!(webp.num_frames() >= 8, "{}", webp.num_frames());
    let err = play(&moving("Milk")).unwrap_err().to_string();
    assert_eq!(err, "Milk is no container to fold; the diagram has Brewing");
    let _ = std::fs::remove_dir_all(&work);
}

/// A fold as a page: both pictures in it, each with ids of its own,
/// the glide between them as data, the source in the first, and no
/// address the page would fetch. A play is refused there.
#[test]
fn a_fold_is_a_page_in_vectors() {
    let work = std::env::temp_dir().join(format!("omaspec-fold-page-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let text = "@startuml\n[*] --> Off\nstate Brewing {\n  [*] --> Grinding\n}\nOff --> Brewing : start\n@enduml\n";
    let moving = |folds: &[&str]| Moving {
        file: work.join("coffee.puml"),
        text: Some(text.into()),
        output: work.join("fold.html"),
        events: Vec::new(),
        steps: Some(0),
        width: None,
        size: None,
        fps: None,
        folds: folds.iter().map(|f| (*f).to_owned()).collect(),
        dives: Vec::new(),
        builds: false,
        bare: false,
        no_bar: false,
        lockstep: false,
        history: false,
        travel: None,
        traffic: Vec::new(),
        themes: None,
        ink: false,
        look: None,
        timing: Default::default(),
        whole: false,
        theme: Some("built-in".into()),
        file_colors: false,
        root: None,
        forced: Some(Language::PlantUml),
        renderer: Some("tiny-skia"),
        quality: super::super::gifs::Quality::default(),
    };
    let told = play(&moving(&["Brewing"])).unwrap();
    assert!(
        told.contains("Brewing folded and unfolded in vectors"),
        "{told}"
    );
    let page = std::fs::read_to_string(work.join("fold.html")).unwrap();
    assert_eq!(page.matches("<svg ").count(), 2);
    // Each picture names its parts by their classes, its ids its own.
    let brewing = omaspec_uml::part_id("state-Brewing");
    assert!(page.matches(&format!(r#"class="{brewing}""#)).count() >= 2);
    assert!(page.contains(&format!(r#"id="p0-{brewing}""#)), "{page}");
    assert!(page.contains(&format!(r#"id="p1-{brewing}""#)));
    assert!(
        !page.contains(&format!(r#"id="{brewing}""#)),
        "an id two pictures share"
    );
    assert!(page.contains("default-src 'none'"));
    let kept = omaspec_core::embed::source_from_svg(&page).unwrap();
    assert_eq!(kept.code, text);
    let json = page
        .split(r#"<script type="application/json" id="play">"#)
        .nth(1)
        .and_then(|rest| rest.split("</script>").next())
        .unwrap();
    let data: serde_json::Value = serde_json::from_str(json).unwrap();
    assert_eq!(data["kind"], "fold");
    assert_eq!(data["names"][0], "Brewing");
    assert_eq!(data["sizes"].as_array().unwrap().len(), 2);
    let boxes = data["glides"][0]["boxes"].as_array().unwrap();
    // Brewing stays, another size; Grinding, inside it, leaves.
    let part = omaspec_uml::part_id;
    let of = |name: &str| {
        boxes
            .iter()
            .find(|b| b["parts"][0] == part(name).as_str())
            .unwrap_or_else(|| panic!("{name} in {boxes:?}"))
    };
    assert_eq!(of("state-Brewing")["role"], "stay");
    assert_ne!(of("state-Brewing")["from"], of("state-Brewing")["to"]);
    assert_eq!(of("state-Grinding")["role"], "leave");
    assert!(!data["glides"][0]["lines"].as_array().unwrap().is_empty());

    let err = play(&moving(&[])).unwrap_err().to_string();
    assert!(err.starts_with("a page plays a fold"), "{err}");
    let err = play(&moving(&["Milk"])).unwrap_err().to_string();
    assert_eq!(err, "Milk is no container to fold; the diagram has Brewing");
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn a_play_takes_a_way_not_walked_before_one_walked() {
    let options = |labels: &[&str]| -> Vec<(String, String)> {
        labels
            .iter()
            .map(|label| ((*label).to_owned(), "There".to_owned()))
            .collect()
    };
    let walked = options(&["nap"]);
    let option = |options: &[(String, String)], events: &[String], next: usize, walked| {
        choose(options, events, next, 3, walked)
            .unwrap()
            .map(|pick| pick.option)
    };
    assert_eq!(
        option(&options(&["nap", "hungry"]), &[], 0, &walked),
        Some(1)
    );
    // All walked: the first again.
    assert_eq!(option(&options(&["nap"]), &[], 0, &walked), Some(0));
    // Events asked for: past their end the play ends.
    let asked = vec!["nap".to_owned()];
    assert_eq!(option(&options(&["nap"]), &asked, 0, &[]), Some(0));
    assert_eq!(option(&options(&["nap"]), &asked, 1, &[]), None);
}

/// REQ-114: a state's way without an event is `go on`, taken by
/// itself where it is the one way on to the event named, and named
/// `go on B` where several lead on.
#[test]
fn a_way_without_an_event_is_taken_on_the_way_to_the_next() {
    let way = |label: &str, to: &str| (label.to_owned(), to.to_owned());
    let asked = |events: &[&str]| events.iter().map(|e| (*e).to_owned()).collect::<Vec<_>>();
    let one = [way("start", "Running"), way("go on", "end")];
    let pick =
        |options: &[(String, String)], events: &[&str]| choose(options, &asked(events), 0, 0, &[]);
    let named = Pick {
        option: 1,
        named: true,
    };
    assert_eq!(pick(&one, &["go on"]).unwrap(), Some(named));
    assert_eq!(pick(&one, &["go on end"]).unwrap(), Some(named));
    // Not offered: the one way on is taken, the event still to come.
    let on = Pick {
        option: 1,
        named: false,
    };
    assert_eq!(pick(&one, &["stop"]).unwrap(), Some(on));
    // Of several, none is guessed; the error tells them apart.
    let two = [way("go on", "A"), way("go on / beep", "B")];
    assert_eq!(
        pick(&two, &["go on B"]).unwrap(),
        Some(Pick {
            option: 1,
            named: true
        })
    );
    assert_eq!(
        pick(&two, &["stop"]).unwrap_err().to_string(),
        "step 1: stop is not offered here; the machine offers go on A, go on B"
    );
    // A guard is the writer's to pick, never taken by itself.
    let guarded = [way("[full]", "Done")];
    assert!(pick(&guarded, &["stop"]).is_err());
}

/// A play's bar grows with the diagram it is under (REQ-128): a small
/// diagram drawn twice its size is drawn at a larger scale, so the
/// pane fits it at 100 % or nearer and its words and the bar's are as
/// large; the diagram keeps its size, near enough. One that fits at
/// less, and a picture too narrow for the bar, are drawn at 1.
#[test]
fn a_play_s_bar_grows_with_its_diagram() {
    let bar = |_: f32| BAR;
    let fit = |scale: f32, pane: Size, drawn: Size| {
        paper::View::fitted(drawn, Size::new(pane.width, pane.height - BAR)).zoom * scale
    };
    let small = Size::new(250.0, 120.0);
    let width = small.width * 2.0 + 2.0 * MARGIN;
    let (scale, pane) = staged(width, small, bar, width * MOST_HEIGHT);
    assert!(scale > 1.0, "{scale}");
    assert_eq!(pane.width * scale, width);
    assert!(pane.width >= NARROWEST_PANE);
    assert!(fit(scale, pane, small) / scale >= paper::view::READ_ZOOM);
    let (_, unscaled) = (1.0, pane_of(width, 1.0, small, bar, width * MOST_HEIGHT));
    assert!(fit(scale, pane, small) >= KEPT * fit(1.0, unscaled, small));
    // The picture's height is a whole number of pixels.
    assert_eq!((pane.height * scale).fract(), 0.0);
    let wide = Size::new(1223.0, 222.0);
    assert_eq!(staged(WIDEST, wide, bar, WIDEST * MOST_HEIGHT).0, 1.0);
    assert_eq!(
        staged(NARROWEST_PANE, small, bar, NARROWEST_PANE * MOST_HEIGHT).0,
        1.0
    );
}

/// REQ-193: a tall diagram with `--whole` or `--size WxH` is not clamped to
/// `1.4 * width`; it fills its requested width and height as large as it fits.
#[test]
fn a_tall_diagram_fills_its_width_and_size_when_whole() {
    let bar = |_: f32| BAR;
    let tall = Size::new(1281.0, 3279.0);
    let (scale, pane) = staged(1200.0, tall, bar, TALLEST);
    assert_eq!(scale, 1.0);
    assert_eq!(pane.width, 1200.0);
    assert!(
        pane.height > 2900.0 && pane.height <= 3150.0,
        "tall whole pane should follow aspect ratio, got {pane:?}"
    );
    let above = Size::new(pane.width, pane.height - BAR);
    let fitted = paper::View::fitted(tall, above);
    let card_w = tall.width * fitted.zoom;
    assert!(
        card_w > 1100.0,
        "card should fill the 1200px width (got {card_w:.1}px)"
    );
    // With `--size 1200x3100`, asked_width picks ~1200 so the card fills the
    // 1200x3100 frame without 700px top/bottom blank bands.
    let args = Moving {
        size: Some((1200, 3100)),
        whole: true,
        ..moving_args(std::path::Path::new("tall.puml"))
    };
    let width = args
        .asked_width(200, |w| {
            let (s, p) = staged(w, tall, bar, TALLEST);
            p.height * s
        })
        .unwrap()
        .unwrap();
    let (s, p) = staged(width, tall, bar, TALLEST);
    assert!(width >= 1150.0, "width should fill 1200px frame: {width}");
    assert!(
        p.height * s >= 3000.0 && p.height * s <= 3100.0,
        "pane height should fill 3100px frame: {}x{}",
        p.width * s,
        p.height * s
    );
}

/// A play of `file` as a GIF beside it, as the command line asks for
/// one without options, drawn without a GPU in the built-in colors.
fn moving_args(file: &std::path::Path) -> Moving {
    Moving {
        file: file.to_owned(),
        text: None,
        output: file.with_extension("gif"),
        events: Vec::new(),
        steps: None,
        width: None,
        size: None,
        fps: None,
        folds: Vec::new(),
        dives: Vec::new(),
        builds: false,
        bare: false,
        no_bar: false,
        lockstep: false,
        history: false,
        travel: None,
        traffic: Vec::new(),
        themes: None,
        ink: false,
        look: None,
        timing: Default::default(),
        whole: false,
        theme: Some("built-in".into()),
        file_colors: false,
        root: None,
        forced: None,
        renderer: Some("tiny-skia"),
        quality: super::super::gifs::Quality::default(),
    }
}

/// A play of a door laid out across, `width` wide or in `size`, with
/// its bar or without, as a GIF in `work`: its width and height.
fn door_gif(
    work: &std::path::Path,
    width: Option<u32>,
    size: Option<(u32, u32)>,
    no_bar: bool,
) -> Result<(u16, u16)> {
    let file = work.join("door.puml");
    std::fs::write(
        &file,
        "@startuml\nleft to right direction\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n",
    )?;
    let output = work.join(format!("{width:?}-{size:?}-{no_bar}.gif"));
    play(&Moving {
        output: output.clone(),
        events: vec!["open".into()],
        steps: Some(1),
        width,
        size,
        fps: Some(5),
        no_bar,
        ..moving_args(&file)
    })?;
    let gif = std::fs::read(output)?;
    Ok((
        u16::from_le_bytes([gif[6], gif[7]]),
        u16::from_le_bytes([gif[8], gif[9]]),
    ))
}

/// Without its bar a play is the diagram alone: as wide, less high
/// (a diagram across, which the height's bound does not hold).
#[test]
fn a_play_without_its_bar_is_the_diagram_alone() {
    let work = std::env::temp_dir().join(format!("omaspec-no-bar-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let with = door_gif(&work, Some(300), None, false).unwrap();
    let without = door_gif(&work, Some(300), None, true).unwrap();
    assert_eq!(with.0, without.0);
    assert!(without.1 < with.1, "{with:?} {without:?}");
    let _ = std::fs::remove_dir_all(&work);
}

/// `--size WxH`: the film is as large as asked, a phone's frame high
/// above a diagram across, a frame low under it; a page says it fits
/// its window.
#[test]
fn a_film_is_the_size_asked_for() {
    let work = std::env::temp_dir().join(format!("omaspec-size-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    for size in [(360, 640), (640, 260)] {
        assert_eq!(
            door_gif(&work, None, Some(size), false).unwrap(),
            (size.0 as u16, size.1 as u16)
        );
    }
    let args = Moving {
        output: work.join("door.html"),
        size: Some((800, 600)),
        ..moving_args(&work.join("door.puml"))
    };
    let page = play(&args).unwrap_err();
    assert!(page.to_string().contains("fits its window"), "{page}");
    let _ = std::fs::remove_dir_all(&work);
}

/// The width a film is laid out at for `--size`: the widest whose
/// height fits, the width asked for where it fits whole.
#[test]
fn a_film_is_as_wide_as_its_size_lets_it() {
    let args = Moving {
        size: Some((1000, 300)),
        ..moving_args(std::path::Path::new("door.puml"))
    };
    // Half as high as wide, and a band of 40: 520 wide is 300 high.
    let high = |width: f32| width / 2.0 + 40.0;
    assert_eq!(args.asked_width(200, high).unwrap(), Some(520.0));
    assert_eq!(args.asked_width(200, |_| 120.0).unwrap(), Some(1000.0));
    // A film too high even at its narrowest says so.
    let low = args.asked_width(200, |_| 400.0).unwrap_err();
    assert!(low.to_string().contains("too low"), "{low}");
    let wide = Moving {
        width: Some(700),
        size: None,
        ..args
    };
    assert_eq!(wide.asked_width(200, high).unwrap(), Some(700.0));
}

#[test]
fn the_start_is_taken_by_its_label() {
    // REQ-141: `[*] --> Idle : power` starts on `--events power`.
    let work = std::env::temp_dir().join(format!("omaspec-start-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let file = work.join("start.puml");
    std::fs::write(
        &file,
        "@startuml\n[*] --> Idle : power\nIdle --> Busy : work\nBusy --> Idle : done\n@enduml\n",
    )
    .unwrap();
    let moving = |events: &[&str]| Moving {
        file: file.clone(),
        text: None,
        output: work.join("start.gif"),
        events: events.iter().map(|e| (*e).to_owned()).collect(),
        steps: None,
        width: Some(200),
        size: None,
        fps: Some(5),
        folds: Vec::new(),
        dives: Vec::new(),
        builds: false,
        bare: false,
        no_bar: false,
        lockstep: false,
        history: false,
        travel: None,
        traffic: Vec::new(),
        themes: None,
        ink: false,
        look: None,
        timing: Default::default(),
        whole: false,
        theme: Some("built-in".into()),
        file_colors: false,
        root: None,
        forced: None,
        renderer: Some("tiny-skia"),
        quality: super::super::gifs::Quality::default(),
    };
    rehearse(&moving(&["power", "work"])).unwrap();
    rehearse(&moving(&["work"])).unwrap();
    let said = play(&moving(&["power", "work", "done"])).unwrap();
    assert!(said.contains("power, work, done"), "{said}");
    // Named later it is no event of the machine.
    let err = rehearse(&moving(&["work", "power"]))
        .unwrap_err()
        .to_string();
    assert_eq!(
        err,
        "step 2: power is not offered here; the machine offers done"
    );
    // Where the first state offers it, the state takes it.
    let start = [("power".to_owned(), "Idle".to_owned())];
    let power = ["power".to_owned()];
    let mut script = Script::default();
    assert_eq!(script.begin(&start, &start, &power).unwrap(), None);
    assert_eq!(script.next, 0);
    let first = [("work".to_owned(), "Busy".to_owned())];
    let begun = script.begin(&start, &first, &power).unwrap();
    assert_eq!(begun.as_deref(), Some("power"));
    assert_eq!(script.next, 1);
    // A start without an event is no `go on`; two ways out of it are
    // both taken, whatever is named.
    let bare = [("go on".to_owned(), "Idle".to_owned())];
    let go_on = ["go on".to_owned()];
    assert_eq!(
        Script::default().begin(&bare, &first, &go_on).unwrap(),
        None
    );
    let two = [
        ("power".to_owned(), "A".to_owned()),
        ("reset".to_owned(), "B".to_owned()),
    ];
    assert_eq!(Script::default().begin(&two, &first, &power).unwrap(), None);
    // A label cut at its comma says how to write it.
    let comma = [("hello, world".to_owned(), "Idle".to_owned())];
    let cut = ["hello".to_owned(), "world".to_owned()];
    let err = Script::default()
        .begin(&comma, &first, &cut)
        .unwrap_err()
        .to_string();
    assert!(err.contains("starts on hello, world"), "{err}");
    assert!(
        err.contains("an event with a comma in its name is written"),
        "{err}"
    );
    // `--steps 0` takes no step, the start's neither.
    let mut none = moving(&["power"]);
    none.steps = Some(0);
    let said = play(&none).unwrap();
    assert!(!said.contains("power"), "{said}");
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn an_event_not_offered_stops_the_play_before_it_draws() {
    let work = std::env::temp_dir().join(format!("omaspec-rehearse-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let file = work.join("door.puml");
    std::fs::write(
        &file,
        "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n",
    )
    .unwrap();
    let moving = |events: &[&str]| Moving {
        file: file.clone(),
        text: None,
        output: work.join("never.gif"),
        events: events.iter().map(|e| (*e).to_owned()).collect(),
        steps: None,
        width: None,
        size: None,
        fps: Some(10),
        folds: Vec::new(),
        dives: Vec::new(),
        builds: false,
        bare: false,
        no_bar: false,
        lockstep: false,
        history: false,
        travel: None,
        traffic: Vec::new(),
        themes: None,
        ink: false,
        look: None,
        timing: Default::default(),
        whole: false,
        theme: Some("built-in".into()),
        file_colors: false,
        root: None,
        forced: None,
        renderer: Some("tiny-skia"),
        quality: super::super::gifs::Quality::default(),
    };
    rehearse(&moving(&["open", "close", "open"])).unwrap();
    let err = rehearse(&moving(&["open", "fly"])).unwrap_err().to_string();
    assert_eq!(
        err,
        "step 2: fly is not offered here; the machine offers close"
    );
    // Without `--steps`, every event named is taken: a ninth too, and
    // a wrong one after the eighth is said (it was never reached).
    let long = ["open", "close"].repeat(4);
    let mut wrong: Vec<&str> = long.clone();
    wrong.extend(["open", "fly"]);
    assert_eq!(
        rehearse(&moving(&wrong)).unwrap_err().to_string(),
        "step 10: fly is not offered here; the machine offers close"
    );
    // An event named after the machine ended is said, not left out.
    std::fs::write(
        &file,
        "@startuml\n[*] --> Idle\nIdle --> Running : start\nRunning --> Stopping\nStopping --> Idle : stop\nIdle --> [*]\n@enduml\n",
    )
    .unwrap();
    // Running's way without an event is taken on the way to stop.
    rehearse(&moving(&["start", "stop", "start"])).unwrap();
    rehearse(&moving(&["start", "go on", "stop"])).unwrap();
    assert_eq!(
        rehearse(&moving(&["go on", "start"]))
            .unwrap_err()
            .to_string(),
        "step 2: start is not offered: the machine has ended"
    );
    std::fs::write(
        &file,
        "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n",
    )
    .unwrap();
    // The play itself says so too, and writes nothing.
    assert!(play(&moving(&["open", "fly"])).is_err());
    assert!(!work.join("never.gif").exists());
    let _ = std::fs::remove_dir_all(&work);
}

/// `--events` splits at its commas, but not at one written `\,` or in
/// double quotes round an event: an event with a comma in its name can
/// be taken (REQ-097). A quote inside a name is the name's; an empty
/// event or a quote not closed is an error; cut at a comma, the error
/// says how to write it.
#[test]
fn an_event_with_a_comma_in_its_name_can_be_taken() {
    let given =
        |values: &[&str]| events(&values.iter().map(|v| (*v).to_owned()).collect::<Vec<_>>());
    let ok = |values: &[&str]| given(values).unwrap();
    assert_eq!(ok(&["open,close"]), ["open", "close"]);
    assert_eq!(ok(&[r"hello\, world,back"]), ["hello, world", "back"]);
    assert_eq!(ok(&[r#""hello, world",back"#]), ["hello, world", "back"]);
    assert_eq!(ok(&[r#" "hello, world" , back"#]), ["hello, world", "back"]);
    assert_eq!(ok(&["open", "close"]), ["open", "close"]);
    assert_eq!(ok(&[r"a\\b"]), [r"a\b"]);
    assert_eq!(ok(&[r#"start [mode == "x"]"#]), [r#"start [mode == "x"]"#]);
    assert_eq!(ok(&[r#"say "hi""#]), [r#"say "hi""#]);
    for wrong in [
        &[""][..],
        &[","],
        &["open,,close"],
        &[r#""""#],
        &[r#""hello, world,back"#],
    ] {
        assert!(given(wrong).is_err(), "{wrong:?}");
    }

    let options = vec![
        ("hello, world".to_owned(), "B".to_owned()),
        ("start [a, b]".to_owned(), "C".to_owned()),
        ("back".to_owned(), "A".to_owned()),
    ];
    assert_eq!(
        choose(&options, &ok(&[r"hello\, world"]), 0, 0, &[])
            .unwrap()
            .map(|pick| pick.option),
        Some(0)
    );
    let err = |events: &[&str]| {
        choose(&options, &ok(events), 0, 0, &[])
            .unwrap_err()
            .to_string()
    };
    let said = err(&["hello, world"]);
    assert!(said.contains(r"`--events 'hello\, world'`"), "{said}");
    let said = err(&["start [a, b]"]);
    assert!(said.contains(r"`--events 'start [a\, b]'`"), "{said}");
    let said = err(&["hello , world"]);
    assert!(said.contains(r"hello\, world"), "{said}");
}

/// Where the machine offers `hello` and `hello, world`, an unescaped
/// `hello, world` takes `hello` and then stops at `world`: the error
/// says the step before took half of an event cut at its comma.
#[test]
fn half_an_event_taken_the_step_before_is_told() {
    let work = std::env::temp_dir().join(format!("omaspec-halves-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let file = work.join("greet.puml");
    std::fs::write(
        &file,
        "@startuml\n[*] --> A\nA --> B : hello\nA --> C : hello, world\nB --> A : back\nC --> A : back\n@enduml\n",
    )
    .unwrap();
    let args = |events: Vec<String>| Moving {
        file: file.clone(),
        text: None,
        output: work.join("greet.gif"),
        events,
        steps: Some(4),
        width: None,
        size: None,
        fps: None,
        folds: Vec::new(),
        dives: Vec::new(),
        builds: false,
        bare: false,
        no_bar: false,
        lockstep: false,
        history: false,
        travel: None,
        traffic: Vec::new(),
        themes: None,
        ink: false,
        look: None,
        timing: Default::default(),
        whole: false,
        theme: Some("built-in".into()),
        file_colors: false,
        root: None,
        forced: None,
        renderer: Some("tiny-skia"),
        quality: super::super::gifs::Quality::default(),
    };
    let err = rehearse(&args(events(&["hello, world".into()]).unwrap())).unwrap_err();
    let said = format!("{err:#}");
    assert!(said.contains("the step before took hello"), "{said}");
    assert!(said.contains(r"`--events 'hello\, world'`"), "{said}");
    assert!(rehearse(&args(events(&[r"hello\, world,back".into()]).unwrap())).is_ok());
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn an_event_is_its_label_without_guard_and_action() {
    assert_eq!(event_of("open"), "open");
    assert_eq!(event_of("power on"), "power on");
    assert_eq!(event_of("start [tank empty]"), "start");
    assert_eq!(event_of("pay / beep"), "pay");
}

/// REQ-167: `--events 20,26` (or `@20,@26`) selects specific timestamps on a
/// timing diagram instead of being silently ignored, and rejects unknown
/// timestamps with the available moments before drawing frames.
#[test]
fn timing_play_events_select_named_timestamps_and_reject_unknown() {
    let work = std::env::temp_dir().join(format!("omaspec-timing-events-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let file = work.join("hotdog.puml");
    std::fs::write(
        &file,
        "@startuml\n\
         robust \"Hot dog\" as H\n\
         robust \"Clock\" as T\n\
         @0\nH is A\nT is 30s\n\
         @10\nT is 20s\n\
         @20\nH is B\nT is 10s\n\
         @26\nH is Bun\n\
         @30\nT is 0s\n\
         @enduml\n",
    )
    .unwrap();
    let make = |ev: Vec<String>, out: &str| Moving {
        file: file.clone(),
        text: None,
        output: work.join(out),
        events: ev,
        steps: None,
        width: Some(320),
        size: None,
        fps: Some(4),
        folds: Vec::new(),
        dives: Vec::new(),
        builds: false,
        bare: false,
        no_bar: false,
        lockstep: false,
        history: false,
        travel: None,
        traffic: Vec::new(),
        themes: None,
        ink: false,
        look: None,
        timing: Default::default(),
        whole: false,
        theme: Some("built-in".into()),
        file_colors: false,
        root: None,
        forced: None,
        renderer: Some("tiny-skia"),
        quality: super::super::gifs::Quality::default(),
    };
    let bad = rehearse(&make(events(&["20,99".into()]).unwrap(), "bad.gif")).unwrap_err();
    let msg = format!("{bad:#}");
    assert!(
        msg.contains("moment 99 is not in this timing diagram"),
        "{msg}"
    );
    assert!(msg.contains("@20") && msg.contains("@26"), "{msg}");

    let told = play(&make(events(&["20,@26".into()]).unwrap(), "pick.gif")).unwrap();
    assert!(told.ends_with(", @20, @26)"), "{told}");
    let all = play(&make(Vec::new(), "all.gif")).unwrap();
    let count_of = |s: &str| -> usize {
        s.split('(')
            .nth(1)
            .and_then(|r| r.split(' ').next())
            .and_then(|n| n.parse().ok())
            .unwrap()
    };
    assert!(
        count_of(&told) < count_of(&all),
        "2 chosen moments ({told}) should take fewer frames than all 5 ({all})"
    );
    let _ = std::fs::remove_dir_all(&work);
}

/// REQ-206: across every GIF width from 600 to 2400 px (through `staged`
/// scaling for both tall and wide diagrams), the play bar in darts-501's
/// `Checkout` state shows both target names in full, never truncated with
/// `…` and never dropped on small width changes.
#[test]
fn darts_checkout_keeps_both_targets_across_staged_widths() {
    let source = "@startuml\n\
        state \"GAME SHOT\" as GameShot\n\
        [*] --> Scoring\n\
        Scoring --> Scoring : throw [score > 170]\n\
        Scoring --> Checkout : reach <= 170\n\
        Checkout --> Scoring : bust or miss\n\
        Checkout --> GameShot : double out\n\
        GameShot --> [*]\n\
        @enduml\n";
    let bar = |pane: f32| BAR + paper::play_bar_extra(source, Language::PlantUml, pane);
    for drawn in [
        Size::new(300.0, 520.0),
        Size::new(500.0, 450.0),
        Size::new(720.0, 260.0),
    ] {
        for width in (600..=2400).step_by(50) {
            let w = width as f32;
            let (_scale, pane) = staged(w, drawn, bar, w * MOST_HEIGHT);
            let chips = paper::filmed_chips(source, Language::PlantUml, pane.width, "Checkout");
            assert_eq!(chips.len(), 2, "width={width} drawn={drawn:?}: {chips:?}");
            assert_eq!(
                chips[0].1.as_deref(),
                Some("Scoring"),
                "width={width} pane={} drawn={drawn:?}: {chips:?}",
                pane.width
            );
            assert_eq!(
                chips[1].1.as_deref(),
                Some("GAME SHOT"),
                "width={width} pane={} drawn={drawn:?}: {chips:?}",
                pane.width
            );
            assert!(
                chips
                    .iter()
                    .all(|(_, to)| !to.as_deref().unwrap_or("").contains('…')),
                "width={width} pane={} drawn={drawn:?}: {chips:?}",
                pane.width
            );
        }
    }
}
