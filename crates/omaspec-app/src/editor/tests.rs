use omaspec_core::lint::Severity;
use scrive_iced::Action;

use super::session::{SavedDoc, Session};
use super::*;
use crate::paper::testing::{answer, drawn};
use crate::specs;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("omaspec-ed-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn open(files: &[PathBuf]) -> App {
    let start = Start {
        files: files.to_vec(),
        ..Start::default()
    };
    App::new(start, None).0
}

/// Applies an editor action to the active document, as typing would.
fn act(app: &mut App, action: Action) {
    let key = app.doc().key;
    let _ = app.update(Message::Editor(key, scrive_iced::Event::Editor(action)));
}

fn paste(app: &mut App, text: &str) {
    act(
        app,
        Action::Paste {
            text: text.into(),
            entire_line: false,
        },
    );
}

fn select_all_and_paste(app: &mut App, text: &str) {
    act(app, Action::SelectAll);
    paste(app, text);
}

/// Runs `task`, one the editor gave, to its end here and now, as the
/// window's runtime runs it in the background: the pictures it makes are
/// rasterized and allocated ([`crate::at_once`]).
fn run(app: &mut App, task: Task<Message>) {
    crate::at_once::here(task, |message| app.update(message));
}

/// Runs `task`, one the pane `key` gave, through the editor, as the window
/// hands the pane's messages to it ([`App::paper_event`]).
fn run_pane(app: &mut App, key: u64, task: Task<paper::Message>) {
    run(app, task.map(move |message| Message::Paper(key, message)));
}

/// Hands `message` to the editor and runs what it gives ([`run`]).
fn send(app: &mut App, message: Message) {
    let task = app.update(message);
    run(app, task);
}

fn due(app: &mut App, alarm: Alarm) {
    let _ = app.update(Message::Worker(worker::Event::Due(alarm)));
}

fn press(app: &mut App, shortcut: Command) {
    let _ = app.update(Message::Command(shortcut));
}

/// The diagrams in the Omarchy colors, or in the file's.
fn follow_theme(app: &mut App, on: bool) {
    if app.follow_theme != on {
        press(app, Command::FollowTheme);
    }
}

#[test]
fn a_play_takes_digits_only_while_the_diagram_has_the_keys() {
    let c = |s: &str| Key::Character(s.into());
    let none = Modifiers::empty();
    let named = |n: Named| Key::Named(n);
    assert_eq!(
        shortcut(&c("2"), none, Mode::Playing),
        Some(Command::PlayAsk(paper::Ask::Take(1)))
    );
    assert_eq!(shortcut(&c("2"), none, Mode::Editing), None);
    assert_eq!(
        shortcut(&named(Named::Space), none, Mode::Playing),
        Some(Command::PlayAsk(paper::Ask::Next))
    );
    assert_eq!(shortcut(&named(Named::Space), none, Mode::Editing), None);
    assert_eq!(
        shortcut(&named(Named::Escape), none, Mode::Playing),
        Some(Command::StopPlay)
    );
    assert_eq!(
        shortcut(&named(Named::F5), none, Mode::Editing),
        Some(Command::Play)
    );
    assert_eq!(shortcut(&named(Named::F5), none, Mode::Picker), None);

    // The play holds the keys while the diagram has the focus.
    let work = temp_dir("play-keys");
    let file = work.join("lamp.puml");
    let lamp = "@startuml\n[*] --> Off\nOff --> On : switch\nstate On {\n  [*] --> Dim\n}\nOn --> Off : switch\n@enduml\n";
    std::fs::write(&file, lamp).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, lamp, Language::PlantUml);
    let _ = app.update(Message::Command(Command::Play));
    assert_eq!(app.mode(app.main), Mode::Playing);
    assert!(app.note().unwrap().starts_with("playing: 1–9"));
    // Once the start's light sets off, its line lights up in the source.
    app.doc_mut().paper.freeze_play(Duration::from_secs(2));
    let _ = app.update(Message::Frame);
    assert_eq!(app.doc().editor.cursor().row, 1);
    app.set_focus(Pane::Source);
    assert_eq!(app.mode(app.main), Mode::Editing);
    app.set_focus(Pane::Diagram);
    // A step lights its line as its light sets off; the step into Dim that
    // follows by itself lights its own once the light has reached On.
    let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Take(0))));
    assert_eq!(app.doc().editor.cursor().row, 2);
    let _ = app.update(Message::Frame);
    assert_eq!(app.doc().editor.cursor().row, 2);
    let arrived = app.doc().paper.play_arrived().unwrap();
    app.doc_mut().paper.freeze_play_at(arrived);
    let _ = app.update(Message::Frame);
    assert_eq!(app.doc().editor.cursor().row, 4);
    // A step asked before the light arrives waits its turn; once the play
    // stops, its lines are let go.
    let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Take(0))));
    assert_eq!(app.doc().editor.cursor().row, 6);
    let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Take(0))));
    assert_eq!(app.doc().editor.cursor().row, 6);
    let _ = app.update(Message::Command(Command::StopPlay));
    app.doc_mut().paper.freeze_play(Duration::from_secs(60));
    let _ = app.update(Message::Frame);
    assert_eq!(app.doc().editor.cursor().row, 6);
    assert!(!app.doc().paper.playing());
    // The keys go with the play.
    assert_eq!(app.note(), None);
}

#[test]
fn a_presentation_plays_full_screen_with_its_notes_and_escape_ends_it() {
    let mut app = open(&[]);
    let lamp = "@startuml\n' Our lamp, in two states.\n[*] --> Off\n' It goes on when switched.\nOff --> On : switch\nOn --> Off : switch\n@enduml\n";
    select_all_and_paste(&mut app, lamp);
    show(&mut app, lamp, Language::PlantUml);
    press(&mut app, Command::Present);
    let diagram = app.detached.expect("the diagram in a window of its own");
    assert!(app.doc().paper.playing(), "{:?}", app.notice);
    let presenting = app.presenting.as_ref().expect("presenting");
    assert!(presenting.full && !presenting.had_window);
    // The keys of a presentation, in both windows.
    assert_eq!(app.mode(diagram), Mode::Presenting);
    assert_eq!(app.mode(app.main), Mode::Presenting);
    assert_eq!(
        shortcut(
            &Key::Named(Named::PageDown),
            Modifiers::empty(),
            Mode::Presenting
        ),
        Some(Command::PlayAsk(paper::Ask::Next))
    );
    // Before the first step, the notes that open the diagram.
    assert_eq!(
        present::notes(&app.doc().text(), None),
        ["Our lamp, in two states."]
    );
    // A step: its notes are the comments right above its line.
    app.doc_mut().paper.freeze_play(Duration::from_secs(2));
    let _ = app.update(Message::Frame);
    let _ = app.update(Message::Keyed(
        diagram,
        Command::PlayAsk(paper::Ask::Take(0)),
    ));
    let line = app.presenting.as_ref().unwrap().line;
    assert_eq!(line, Some(4));
    assert_eq!(
        present::notes(&app.doc().text(), line),
        ["It goes on when switched."]
    );
    // A step back: the notes of the step before, which no light
    // announces; back before the first, those that open the diagram.
    let _ = app.update(Message::Keyed(
        diagram,
        Command::PlayAsk(paper::Ask::Take(0)),
    ));
    app.doc_mut().paper.freeze_play(Duration::from_secs(10));
    let _ = app.update(Message::Frame);
    assert_eq!(app.presenting.as_ref().unwrap().line, Some(5));
    let _ = app.update(Message::Keyed(diagram, Command::PlayAsk(paper::Ask::Back)));
    assert_eq!(app.presenting.as_ref().unwrap().line, Some(4));
    let _ = app.update(Message::Keyed(diagram, Command::PlayAsk(paper::Ask::Back)));
    assert_eq!(app.presenting.as_ref().unwrap().line, None);
    let _ = app.update(Message::Keyed(
        diagram,
        Command::PlayAsk(paper::Ask::Take(0)),
    ));
    app.doc_mut().paper.freeze_play(Duration::from_secs(20));
    let _ = app.update(Message::Frame);
    assert_eq!(app.presenting.as_ref().unwrap().line, Some(4));
    // From the start again: before the first step.
    let _ = app.update(Message::Keyed(
        diagram,
        Command::PlayAsk(paper::Ask::Restart),
    ));
    assert_eq!(app.presenting.as_ref().unwrap().line, None);
    // The speaker's window takes the keys of the presentation too.
    let main = app.main;
    let settings = iced::Settings {
        default_font: app.font,
        fonts: scrive_iced::required_fonts()
            .iter()
            .map(|font| std::borrow::Cow::Borrowed(*font))
            .collect(),
        ..Default::default()
    };
    let mut ui = iced_test::simulator::Simulator::with_size(
        settings,
        Size::new(800.0, 600.0),
        app.view(main),
    );
    let _ = ui.simulate(iced_test::simulator::tap_key(Named::PageDown, None));
    assert!(ui.into_messages().any(|message| matches!(
        message,
        Message::Keyed(window, Command::PlayAsk(paper::Ask::Next)) if window == main
    )));
    // It keeps to its tab: no other is opened or chosen meanwhile.
    let tabs = app.docs.len();
    let _ = app.update(Message::Keyed(main, Command::NewTab));
    assert_eq!(app.docs.len(), tabs);
    let _ = app.update(Message::Keyed(diagram, Command::PresentFullScreen));
    assert!(!app.presenting.as_ref().unwrap().full);
    // Escape ends it as it began: the diagram back beside the source.
    let _ = app.update(Message::Keyed(diagram, Command::Present));
    assert!(app.presenting.is_none());
    assert_eq!(app.detached, None);
    assert!(!app.doc().paper.playing());

    // A diagram that had its own window keeps it.
    press(&mut app, Command::Detach);
    press(&mut app, Command::Present);
    assert!(app.presenting.as_ref().unwrap().had_window);
    press(&mut app, Command::Present);
    assert!(app.detached.is_some() && app.presenting.is_none());
    // Closing the window ends the presentation with it.
    press(&mut app, Command::Present);
    press(&mut app, Command::Detach);
    assert!(app.presenting.is_none());
}

#[test]
fn a_diagram_that_does_not_play_is_presented_all_the_same() {
    let mut app = open(&[]);
    let classes = "@startuml\nclass Order\nclass Line\nOrder *-- Line\n@enduml\n";
    select_all_and_paste(&mut app, classes);
    show(&mut app, classes, Language::PlantUml);
    press(&mut app, Command::Present);
    assert!(app.detached.is_some());
    let presenting = app.presenting.as_ref().expect("presenting");
    // The speaker is told why, where nobody would see a notice.
    assert!(presenting.unplayable.is_some(), "{:?}", app.notice);
    assert!(!app.doc().paper.playing());
    press(&mut app, Command::Present);
    assert!(app.presenting.is_none() && app.detached.is_none());
}

#[test]
fn a_played_line_moves_no_caret_out_of_sight() {
    let work = temp_dir("play-tabs");
    let lamp = "@startuml\n[*] --> Off\nOff --> On : switch\nstate On {\n  [*] --> Dim\n}\nOn --> Off : switch\n@enduml\n";
    let (a, b) = (work.join("a.puml"), work.join("b.puml"));
    std::fs::write(&a, lamp).unwrap();
    std::fs::write(&b, lamp).unwrap();
    let mut app = open(&[a, b]);
    let _ = app.update(Message::Select(0));
    show(&mut app, lamp, Language::PlantUml);
    let key = app.doc().key;
    let _ = app.update(Message::Command(Command::Play));
    app.doc_mut().paper.freeze_play(Duration::from_secs(2));
    let _ = app.update(Message::Frame);
    let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Take(0))));
    assert_eq!(app.doc().editor.cursor().row, 2);
    let arrived = app.doc().paper.play_arrived().unwrap();
    app.doc_mut().paper.freeze_play_at(arrived);
    // The step into Dim comes due while the other tab is in front.
    let _ = app.update(Message::Select(1));
    assert_ne!(app.doc().key, key);
    let _ = app.update(Message::Frame);
    let doc = app.docs.iter().find(|d| d.key == key).unwrap();
    assert_eq!(doc.editor.cursor().row, 2);
    assert!(!doc.paper.line_waiting());
}

#[test]
fn a_recorded_trace_is_found_beside_its_machine_and_played() {
    let work = temp_dir("play-trace");
    let file = work.join("lamp.puml");
    let lamp = "@startuml\n[*] --> Off\nOff --> On : switch\nOn --> Off : switch\n@enduml\n";
    std::fs::write(&file, lamp).unwrap();
    std::fs::create_dir_all(work.join("logs")).unwrap();
    std::fs::write(
        work.join("logs/night.jsonl"),
        "{\"object\":\"Lamp\",\"event\":\"switch\"}\n{\"object\":\"hall\",\"machine\":\"lamp\",\"event\":\"switch\"}\n{\"object\":\"Fan\",\"event\":\"spin\"}\n",
    )
    .unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, lamp, Language::PlantUml);
    let key = app.doc().key;
    let spec = app.doc().paper.spec("lamp.puml").unwrap();
    let found = specs::traces(&work, &spec);
    let labels: Vec<&str> = found.iter().map(|(label, _, _)| label.as_str()).collect();
    assert_eq!(
        labels,
        ["Lamp in logs/night.jsonl", "hall in logs/night.jsonl"]
    );

    // Two objects: the writer picks one.
    let _ = app.update(Message::Traces(key, found.clone()));
    assert_eq!(app.picker.as_ref().unwrap().kind, Kind::Traces);
    let _ = app.update(Message::PickerSubmit);
    assert!(app.doc().paper.playing(), "{:?}", app.notice);
    assert!(app.note().unwrap().starts_with("playing a trace"));
    let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Next)));
    // The step's line lights up in the source when its light sets off.
    app.doc_mut().paper.freeze_play(Duration::from_secs(10));
    let _ = app.update(Message::Frame);
    assert_eq!(app.doc().editor.cursor().row, 2);
    let _ = app.update(Message::Command(Command::StopPlay));
    assert_eq!(app.note(), None);

    // One object: it plays at once. None: the writer is told.
    let _ = app.update(Message::Traces(key, found[1..].to_vec()));
    assert!(app.picker.is_none());
    assert!(app.doc().paper.playing(), "{:?}", app.notice);
    let _ = app.update(Message::Traces(key, Vec::new()));
    assert!(app.notice.as_deref().unwrap().starts_with("no trace"));
}

#[test]
fn keys_map_to_shortcuts() {
    let ctrl = Modifiers::CTRL;
    let c = |s: &str| Key::Character(s.into());
    assert_eq!(shortcut(&c("s"), ctrl, Mode::Editing), Some(Command::Save));
    assert_eq!(
        shortcut(&c("S"), ctrl | Modifiers::SHIFT, Mode::Editing),
        Some(Command::SaveAs)
    );
    assert_eq!(
        shortcut(&Key::Named(Named::Enter), ctrl, Mode::Editing),
        Some(Command::RenderNow)
    );
    assert_eq!(
        shortcut(&c("0"), Modifiers::ALT, Mode::Editing),
        Some(Command::ActualSize)
    );
    // Plain typing, the editor's own chords and AltGr stay with the editor.
    assert_eq!(shortcut(&c("s"), Modifiers::empty(), Mode::Editing), None);
    assert_eq!(shortcut(&c("z"), ctrl, Mode::Editing), None);
    assert_eq!(
        shortcut(&c("s"), ctrl | Modifiers::ALT, Mode::Editing),
        None
    );
    // Super+F belongs to Omarchy's window fullscreen. Ctrl+Alt+F is
    // not an editor command.
    assert_eq!(
        shortcut(&c("f"), ctrl | Modifiers::ALT, Mode::Editing),
        None
    );
    assert_eq!(shortcut(&c("f"), Modifiers::LOGO, Mode::Editing), None);
    assert_eq!(
        shortcut(
            &c("f"),
            Modifiers::LOGO | Modifiers::CTRL | Modifiers::ALT,
            Mode::Editing
        ),
        None
    );
    assert_eq!(
        shortcut(&c("f"), Modifiers::ALT, Mode::Editing),
        Some(Command::Fit)
    );
    assert_eq!(shortcut(&c("f"), Modifiers::LOGO, Mode::Picker), None);
    assert_eq!(
        shortcut(
            &Key::Named(Named::ArrowLeft),
            ctrl | Modifiers::ALT,
            Mode::Editing
        ),
        Some(Command::Focus(pane_grid::Direction::Left))
    );
    assert_eq!(
        shortcut(
            &Key::Named(Named::Escape),
            Modifiers::empty(),
            Mode::Editing
        ),
        None
    );
    assert_eq!(
        shortcut(&Key::Named(Named::Escape), Modifiers::empty(), Mode::Prompt),
        Some(Command::Cancel)
    );
    assert_eq!(shortcut(&c("w"), ctrl, Mode::Prompt), None);
    assert_eq!(shortcut(&c("s"), ctrl, Mode::Prompt), None);
    assert_eq!(shortcut(&c("q"), ctrl, Mode::Prompt), None);
    assert_eq!(
        shortcut(&Key::Named(Named::PageDown), ctrl, Mode::Prompt),
        None
    );
    assert_eq!(
        shortcut(&Key::Named(Named::Enter), ctrl, Mode::Prompt),
        Some(Command::RenderNow)
    );
}

#[test]
fn the_command_list_opens_in_the_window_that_asked() {
    let mut app = open(&[]);
    press(&mut app, Command::Detach);
    let diagram = app.detached.expect("diagram window");
    let _ = app.update(Message::Keyed(diagram, Command::Palette));
    assert_eq!(app.picker_on, Some(diagram));
    assert!(app.picker.is_some());
    assert_eq!(app.mode(diagram), Mode::Picker);
    assert_eq!(app.mode(app.main), Mode::Editing);

    // Choosing another list keeps it in the diagram window.
    let _ = app.update(Message::PickerInput("find in all tabs".into()));
    let _ = app.update(Message::PickerSubmit);
    assert_eq!(app.picker_on, Some(diagram));
    assert_eq!(
        app.picker.as_ref().map(|picker| picker.kind),
        Some(Kind::Search)
    );

    let _ = app.update(Message::Keyed(diagram, Command::Cancel));
    assert!(app.picker.is_none());
    assert_eq!(app.picker_on, None);

    // A click on the editor's status line still opens the list there.
    press(&mut app, Command::Palette);
    assert_eq!(app.picker_on, Some(app.main));

    // Closing the diagram window brings an open list back with it.
    let _ = app.update(Message::Keyed(diagram, Command::Palette));
    assert_eq!(app.picker_on, Some(diagram));
    let _ = app.update(Message::Keyed(diagram, Command::Detach));
    assert_eq!(app.detached, None);
    assert_eq!(app.picker_on, Some(app.main));
    assert!(app.picker.is_some());
}

/// Later tabs stay inside a narrow window: the bar scrolls instead of
/// growing past the frame.
#[test]
fn tabs_stay_inside_a_narrow_window() {
    let mut app = open(&[]);
    for _ in 0..24 {
        press(&mut app, Command::NewTab);
    }
    let width = 360.0;
    let settings = iced::Settings {
        default_font: app.font,
        fonts: scrive_iced::required_fonts()
            .iter()
            .map(|font| std::borrow::Cow::Borrowed(*font))
            .collect(),
        ..Default::default()
    };
    let mut ui = iced_test::simulator::Simulator::with_size(
        settings,
        Size::new(width, 640.0),
        app.main_view(),
    );
    let target = ui
        .find(iced_test::selector::id(TABS))
        .expect("the tab bar scrolls");
    let iced_test::selector::Target::Scrollable {
        bounds,
        content_bounds,
        ..
    } = target
    else {
        panic!("the tab bar is a scrollable, got {target:?}");
    };
    assert!(
        bounds.width <= width + 1.0,
        "tab bar is {} wide in a {width} window",
        bounds.width
    );
    assert!(
        content_bounds.width > bounds.width,
        "tabs ({}) should overflow the bar ({})",
        content_bounds.width,
        bounds.width
    );
    // The last tab lies past the bar's right end: revealing it scrolls
    // just far enough, and the first tab needs no scroll at all.
    let place = |ui: &mut iced_test::simulator::Simulator<'_, Message, _, _>, key| {
        ui.find(iced_test::selector::id(tab_id(key)))
            .expect("every tab has an id")
            .bounds()
    };
    let last = place(&mut ui, app.docs.last().expect("tabs").key);
    let first = place(&mut ui, app.docs[0].key);
    let left = last.x - content_bounds.x;
    assert_eq!(
        reveal::reveal_offset(bounds.width, 0.0, left, last.width),
        Some(left + last.width - bounds.width)
    );
    assert_eq!(
        reveal::reveal_offset(bounds.width, 0.0, first.x - content_bounds.x, first.width),
        None
    );
    // A downward notch brings the tabs on the right into view.
    ui.point_at(iced::Point::new(
        bounds.x + 8.0,
        bounds.y + bounds.height / 2.0,
    ));
    let _ = ui.simulate([iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
        delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
    })]);
    assert!(
        ui.into_messages()
            .any(|message| matches!(message, Message::ScrollTabs(x) if x > 0.0))
    );
}

#[test]
fn revealing_a_tab_scrolls_the_least() {
    // Already whole in the bar: no scroll.
    assert_eq!(reveal::reveal_offset(300.0, 100.0, 150.0, 80.0), None);
    // Cut off on the left: its left edge goes to the bar's.
    assert_eq!(reveal::reveal_offset(300.0, 100.0, 60.0, 80.0), Some(60.0));
    // Cut off on the right: its right edge goes to the bar's.
    assert_eq!(
        reveal::reveal_offset(300.0, 100.0, 350.0, 80.0),
        Some(130.0)
    );
}

#[test]
fn starts_with_an_empty_plantuml_diagram() {
    let app = open(&[]);
    assert_eq!(app.docs.len(), 1);
    let doc = app.doc();
    assert_eq!(doc.name(), "untitled");
    assert_eq!(doc.language, Language::PlantUml);
    assert_eq!(doc.text(), "@startuml\n\n@enduml\n");
    assert_eq!(doc.editor.cursor().row, 1);
    assert!(!doc.modified && doc.findings.is_empty());
}

#[test]
fn findings_follow_the_text_and_the_language_is_detected() {
    let mut app = open(&[]);
    select_all_and_paste(&mut app, "@startuml\nalt ok\nA -> B\n");
    assert!(app.doc().modified);
    let key = app.doc().key;
    due(&mut app, Alarm::Lint(key));
    assert!(
        app.doc()
            .findings
            .iter()
            .any(|f| f.line == 1 && f.severity == Severity::Warning)
    );

    select_all_and_paste(&mut app, "sequenceDiagram\n  Alice->>Bob: hi\n");
    due(&mut app, Alarm::Lint(key));
    assert_eq!(app.doc().language, Language::Mermaid);
    assert!(app.doc().findings.is_empty());
}

#[test]
fn saves_atomically_with_the_line_endings_of_the_file() {
    let dir = temp_dir("save");
    let file = dir.join("a.puml");
    std::fs::write(&file, "@startuml\r\nA -> B\r\n@enduml\r\n").unwrap();
    let mut app = open(std::slice::from_ref(&file));
    act(
        &mut app,
        Action::Move {
            motion: scrive_core::Motion::DocEnd,
            extend: false,
        },
    );
    paste(&mut app, "' end\n");
    assert!(app.doc().modified);
    press(&mut app, Command::Save);
    assert!(!app.doc().modified);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "@startuml\r\nA -> B\r\n@enduml\r\n' end\r\n"
    );
    // No temporary file is left behind.
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn marks_lines_edited_since_the_last_save() {
    let dir = temp_dir("marks");
    let file = dir.join("a.puml");
    std::fs::write(&file, "@startuml\nA -> B\nB -> C\n@enduml\n").unwrap();
    let mut app = open(std::slice::from_ref(&file));
    let rows = |app: &App| -> Vec<(u32, u32)> {
        app.doc()
            .editor
            .line_markers()
            .iter()
            .map(|m| (m.rows.start, m.rows.end))
            .collect()
    };
    assert!(rows(&app).is_empty());

    // A new line after line 1, and line 3 ("B -> C") deleted.
    act(&mut app, Action::PlaceCaret(10));
    paste(&mut app, "' new\n");
    act(&mut app, Action::PlaceCaret(23));
    act(&mut app, Action::DeleteLine);
    assert_eq!(app.doc().text(), "@startuml\n' new\nA -> B\n@enduml\n");
    assert_eq!(rows(&app), [(1, 2), (3, 3)]);

    // Typing it back as it was clears the marks; so does saving.
    act(&mut app, Action::PlaceCaret(23));
    paste(&mut app, "B -> C\n");
    assert_eq!(rows(&app), [(1, 2)]);
    press(&mut app, Command::Save);
    assert!(rows(&app).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_outline_follows_the_caret_and_jumps() {
    let mut app = open(&[]);
    select_all_and_paste(
        &mut app,
        "@startuml\nparticipant A\nparticipant B\nalt ok\n    A -> B\nelse no\n    B -> A\nend\n@enduml\n",
    );
    let key = app.doc().key;
    due(&mut app, Alarm::Lint(key));
    let labels: Vec<(usize, &str)> = app
        .doc()
        .outline
        .iter()
        .map(|e| (e.line, e.label.as_str()))
        .collect();
    assert_eq!(labels, [(1, "A"), (2, "B"), (3, "ok"), (5, "no")]);

    // Jumping lands after the indentation and lights the line up.
    let _ = app.update(Message::JumpTo(6));
    let cursor = app.doc().editor.cursor();
    assert_eq!((cursor.row, cursor.col), (6, 4));
    assert_eq!(app.doc().outline_at_caret(), Some(3));
    // Never saved, so no line counts as changed; only the jump is lit.
    let marked = |app: &App| -> Vec<std::ops::Range<u32>> {
        let markers = app.doc().editor.line_markers();
        markers.iter().map(|m| m.rows.clone()).collect()
    };
    assert_eq!(marked(&app), vec![6..7]);
    // The light goes out over a few frames, then the mark is gone.
    due(&mut app, Alarm::Flash(key));
    assert!(app.animating(Instant::now()));
    app.doc_mut()
        .fade_flash(Instant::now() + Duration::from_millis(200));
    let wash = app.doc().editor.line_markers()[0].wash.unwrap().a;
    assert!(wash > 0.0 && wash < 0.25, "{wash}");
    app.doc_mut()
        .fade_flash(Instant::now() + Duration::from_secs(1));
    assert!(marked(&app).is_empty());
    assert!(!app.animating(Instant::now() + Duration::from_secs(1)));

    // Above the first entry, none is current.
    let _ = app.update(Message::JumpTo(0));
    assert_eq!(app.doc().outline_at_caret(), None);
    // A line past the end goes to the last one.
    let _ = app.update(Message::JumpTo(99));
    assert_eq!(app.doc().editor.cursor().row, 9);
}

#[test]
fn the_sidebar_hides_and_comes_back_left_of_the_source() {
    let mut app = open(&[]);
    assert_eq!(app.panes.len(), 3);
    let files = app.pane(Pane::Files).unwrap();
    let source = app.pane(Pane::Source).unwrap();
    assert_eq!(
        app.panes.adjacent(files, pane_grid::Direction::Right),
        Some(source)
    );
    assert_eq!(
        app.panes.adjacent(source, pane_grid::Direction::Left),
        Some(files)
    );
    assert_eq!(app.panes.adjacent(files, pane_grid::Direction::Down), None);

    press(&mut app, Command::ToggleSidebar);
    assert_eq!(app.panes.len(), 2);
    assert!(app.pane(Pane::Files).is_none());

    press(&mut app, Command::ToggleSidebar);
    let files = app.pane(Pane::Files).unwrap();
    let source = app.pane(Pane::Source).unwrap();
    assert_eq!(
        app.panes.adjacent(files, pane_grid::Direction::Right),
        Some(source)
    );
    assert_eq!(
        app.panes.adjacent(source, pane_grid::Direction::Left),
        Some(files)
    );
}

#[test]
fn arrows_move_between_the_areas() {
    let mut app = open(&[]);
    assert_eq!(app.focus, Pane::Source);
    press(&mut app, Command::Focus(pane_grid::Direction::Left));
    assert_eq!(app.focus, Pane::Files);
    // Nothing sits under the project tree, so the focus stays.
    press(&mut app, Command::Focus(pane_grid::Direction::Down));
    assert_eq!(app.focus, Pane::Files);
    press(&mut app, Command::Focus(pane_grid::Direction::Right));
    assert_eq!(app.focus, Pane::Source);
    press(&mut app, Command::Focus(pane_grid::Direction::Right));
    assert_eq!(app.focus, Pane::Diagram);
    // Nothing sits above the diagram, so the focus stays.
    press(&mut app, Command::Focus(pane_grid::Direction::Up));
    assert_eq!(app.focus, Pane::Diagram);

    press(&mut app, Command::Focus(pane_grid::Direction::Left));
    assert_eq!(app.focus, Pane::Source);
    press(&mut app, Command::Focus(pane_grid::Direction::Left));
    assert_eq!(app.focus, Pane::Files);
    press(&mut app, Command::ToggleSidebar);
    assert_eq!(app.focus, Pane::Source);
    assert_eq!(app.panes.len(), 2);
}

#[test]
fn the_session_brings_back_tabs_unsaved_text_and_folder() {
    let dir = temp_dir("session");
    let (state, work) = (dir.join("state"), dir.join("work"));
    std::fs::create_dir_all(&work).unwrap();
    let (a, gone) = (work.join("a.puml"), work.join("gone.puml"));
    std::fs::write(&a, "@startuml\nA -> B\n@enduml\n").unwrap();
    std::fs::write(&gone, "@startuml\n@enduml\n").unwrap();

    let store = Store::at(&state).unwrap().unwrap();
    // The tab whose file goes away comes first, before the active one.
    let start = Start::new(vec![work.clone(), gone.clone(), a.clone()], None);
    let mut app = App::new(start, Some(store)).0;
    assert_eq!(app.folder.as_deref(), Some(work.as_path()));
    let _ = app.update(Message::Select(1));
    act(&mut app, Action::PlaceCaret(10));
    paste(&mut app, "' unsaved\n");
    press(&mut app, Command::NewTab);
    select_all_and_paste(&mut app, "flowchart LR\n  X --> Y\n");
    press(&mut app, Command::Quit);
    // Nothing is asked: the session keeps it all.
    assert!(!app.leaving);
    drop(app);
    std::fs::remove_file(&gone).unwrap();

    // The first window's lock goes with its last thread, which on a loaded
    // machine ends a moment after the window.
    let mut store = None;
    for _ in 0..100 {
        store = Store::at(&state).unwrap();
        if store.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let store = store.expect("the first window is gone");
    let app = App::new(Start::default(), Some(store)).0;
    let names: Vec<String> = app.docs.iter().map(Doc::name).collect();
    assert_eq!(names, ["a.puml", "untitled"]);
    assert_eq!(app.active, 1);
    assert_eq!(app.folder.as_deref(), Some(work.as_path()));
    let restored = &app.docs[0];
    assert_eq!(restored.text(), "@startuml\n' unsaved\nA -> B\n@enduml\n");
    assert!(restored.modified);
    assert_eq!(restored.editor.cursor().row, 2);
    assert_eq!(app.docs[1].text(), "flowchart LR\n  X --> Y\n");
    assert_eq!(app.docs[1].language, Language::Mermaid);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_picker_and_the_open_prompt_open_files_and_folders() {
    let dir = temp_dir("pick");
    for file in ["docs/flow.mmd", "auth/login.puml", "readme.md"] {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "flowchart LR\n  A --> B\n").unwrap();
    }
    let mut app = open(&[]);
    press(&mut app, Command::Open);
    assert_eq!(app.mode(app.main), Mode::Prompt);
    let _ = app.update(Message::PromptInput(dir.display().to_string()));
    let _ = app.update(Message::PromptSubmit);
    assert_eq!(app.folder.as_deref(), Some(dir.as_path()));
    // The tree is one level. The deep scan stays with the picker.
    let names: Vec<&str> = app.tree[&PathBuf::new()]
        .children
        .iter()
        .map(|child| child.name.as_str())
        .collect();
    assert_eq!(names, ["auth", "docs", "readme.md"]);
    let _ = app.update(Message::ToggleDir(PathBuf::from("docs")));
    let nested: Vec<&str> = app.tree[Path::new("docs")]
        .children
        .iter()
        .map(|child| child.name.as_str())
        .collect();
    assert_eq!(nested, ["flow.mmd"]);
    let _ = app.update(Message::Scanned(dir.clone(), folder::scan(&dir)));
    // The two diagrams and the Markdown document.
    assert_eq!(app.files.len(), 3);

    press(&mut app, Command::Pick);
    assert_eq!(app.mode(app.main), Mode::Picker);
    let _ = app.update(Message::PickerInput("flw".into()));
    let _ = app.update(Message::PickerSubmit);
    assert_eq!(app.mode(app.main), Mode::Editing);
    // The untouched new tab gave way.
    assert_eq!(app.docs.len(), 1);
    assert_eq!(
        app.doc().path.as_deref(),
        Some(dir.join("docs/flow.mmd").as_path())
    );

    // Opening it again shows its tab; another file gets a new one.
    let _ = app.update(Message::Open(dir.join("docs/flow.mmd")));
    assert_eq!(app.docs.len(), 1);
    press(&mut app, Command::Open);
    let _ = app.update(Message::PromptInput(
        dir.join("auth/login.puml").display().to_string(),
    ));
    let _ = app.update(Message::PromptSubmit);
    assert_eq!((app.docs.len(), app.active), (2, 1));
    // Escape closes the picker without opening anything.
    press(&mut app, Command::Pick);
    press(&mut app, Command::Cancel);
    assert_eq!((app.mode(app.main), app.docs.len()), (Mode::Editing, 2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_palette_runs_commands() {
    let mut app = open(&[]);
    select_all_and_paste(&mut app, "@startuml\nalt ok\nA -> B\nend\n@enduml\n");
    press(&mut app, Command::Palette);
    assert_eq!(app.mode(app.main), Mode::Picker);
    let _ = app.update(Message::PickerInput("format".into()));
    let _ = app.update(Message::PickerSubmit);
    assert_eq!(app.mode(app.main), Mode::Editing);
    assert_eq!(
        app.doc().text(),
        "@startuml\nalt ok\n  A -> B\nend\n@enduml\n"
    );

    // Every command in the table has its keys right.
    for e in table::TABLE {
        let (label, keys, command) = (e.label, e.keys, e.command);
        // The keys of the text are the editor field's own: the menu shows
        // them, the window binds none of them.
        let of_the_field = matches!(
            command,
            Command::Undo
                | Command::Redo
                | Command::Cut
                | Command::Copy
                | Command::Paste
                | Command::SelectAll
        );
        if keys.is_empty() || of_the_field {
            continue;
        }
        let mut mods = Modifiers::empty();
        let mut key = Key::Character("".into());
        for part in keys.split('+').filter(|p| !p.is_empty()) {
            match part {
                "Ctrl" => mods |= Modifiers::CTRL,
                "Shift" => mods |= Modifiers::SHIFT,
                "Alt" => mods |= Modifiers::ALT,
                "Enter" => key = Key::Named(Named::Enter),
                "PageDown" => key = Key::Named(Named::PageDown),
                "PageUp" => key = Key::Named(Named::PageUp),
                "Left" => key = Key::Named(Named::ArrowLeft),
                "Right" => key = Key::Named(Named::ArrowRight),
                "Up" => key = Key::Named(Named::ArrowUp),
                "Down" => key = Key::Named(Named::ArrowDown),
                "F5" => key = Key::Named(Named::F5),
                "F2" => key = Key::Named(Named::F2),
                "Space" => key = Key::Named(Named::Space),
                c => key = Key::Character(c.to_lowercase().into()),
            }
        }
        if keys.ends_with("++") || keys.ends_with("+=") {
            key = Key::Character("=".into());
        }
        assert_eq!(
            shortcut(&key, mods, Mode::Editing),
            Some(command),
            "{label}"
        );
    }
}

#[test]
fn blocks_collapse_and_expand() {
    let mut app = open(&[]);
    select_all_and_paste(&mut app, "@startuml\nalt ok\nA -> B\nend\n@enduml\n");
    let key = app.doc().key;
    due(&mut app, Alarm::Lint(key));
    let lines = app.doc().editor.document().buffer().line_count();
    let _ = app.update(Message::JumpTo(1));
    press(&mut app, Command::Collapse);
    let shown = app.doc().editor.document().fold_map().display_row_count();
    assert!(shown < lines, "collapsed {shown} of {lines}");
    press(&mut app, Command::Expand);
    assert_eq!(
        app.doc().editor.document().fold_map().display_row_count(),
        lines
    );
    press(&mut app, Command::CollapseAll);
    assert!(app.doc().editor.document().fold_map().display_row_count() < lines);
    press(&mut app, Command::ExpandAll);
    assert_eq!(
        app.doc().editor.document().fold_map().display_row_count(),
        lines
    );
}

#[test]
fn a_collapsed_block_survives_indenting_and_opens_for_a_jump() {
    let mut app = open(&[]);
    select_all_and_paste(
        &mut app,
        "@startuml\nparticipant A\nalt ok\nA -> B\nend\n@enduml\n",
    );
    let key = app.doc().key;
    due(&mut app, Alarm::Lint(key));
    let rows = |app: &App| app.doc().editor.document().fold_map().display_row_count();
    let lines = app.doc().editor.document().buffer().line_count();
    // A declaration is not a block.
    let _ = app.update(Message::JumpTo(1));
    press(&mut app, Command::Collapse);
    assert_eq!(rows(&app), lines);
    let _ = app.update(Message::JumpTo(2));
    press(&mut app, Command::Collapse);
    // `alt ok ⋯ end` on one row.
    assert_eq!(rows(&app), lines - 2);

    let header = app
        .doc()
        .editor
        .document()
        .buffer()
        .point_to_offset(scrive_core::Point::new(2, 0));
    act(&mut app, Action::PlaceCaret(header));
    paste(&mut app, "  ");
    due(&mut app, Alarm::Lint(key));
    assert_eq!(rows(&app), lines - 2);

    let _ = app.update(Message::JumpTo(3));
    assert_eq!(rows(&app), lines);
}

#[test]
fn hidden_tabs_draw_in_the_new_colors_when_shown() {
    let mut app = open(&[]);
    press(&mut app, Command::NewTab);
    assert_eq!(app.active, 1);
    let _ = app.docs[0].source_if_new();
    assert!(app.docs[0].source_if_new().is_none());
    press(&mut app, Command::FollowTheme);
    assert!(app.docs[0].source_if_new().is_some());
}

#[test]
fn the_diagram_theme_follows_omarchy_without_editing_the_file() {
    let mut app = open(&[]);
    select_all_and_paste(&mut app, "@startuml\nA -> B\n@enduml\n");
    press(&mut app, Command::Skin(Some(Pack::Spec)));
    let file = app.doc().text();
    let user = file
        .lines()
        .position(|line| line.contains("A -> B"))
        .unwrap();
    // On from the start; the command switches it off and on.
    assert!(app.follow_theme);
    press(&mut app, Command::FollowTheme);
    assert!(!app.follow_theme);
    assert!(!app.session().follow_theme);
    press(&mut app, Command::FollowTheme);
    assert!(app.follow_theme);
    assert_eq!(app.doc().text(), file);
    assert!(app.session().follow_theme);
    let (shown, pending) = app.diagram_source(&file, Language::PlantUml);
    let pending = pending.expect("an overlay");
    assert!(shown.contains("skinparam backgroundColor"));
    assert!(!shown.contains("strictuml"));
    let rendered = shown
        .lines()
        .position(|line| line.contains("A -> B"))
        .unwrap();
    assert_eq!(pending.shift.file_line(rendered), Some(user));
    assert_eq!(pending.shift.file_line(pending.shift.at), None);
    press(&mut app, Command::FollowTheme);
    assert!(!app.follow_theme);
    let (shown, pending) = app.diagram_source(&file, Language::PlantUml);
    assert!(pending.is_none());
    assert_eq!(&*shown, &file);
}

#[test]
fn the_pane_draws_in_the_look_the_project_pins() {
    let dir = temp_dir("pinned-look");
    std::fs::write(
        dir.join("omaspec-project.toml"),
        "name = \"pinned\"\n[look]\npack = \"dark\"\naccent = \"#d73a49\"\n",
    )
    .unwrap();
    let src = dir.join("door.puml");
    let text = "@startuml\n[*] --> Closed\nClosed --> Open : open\n@enduml\n";
    std::fs::write(&src, text).unwrap();
    let mut app = open(std::slice::from_ref(&src));
    let root = app.place_of(app.doc().key).map(|p| p.root);
    // The project's look, whether the diagram follows the theme or not,
    // with its lines read back as the file's.
    for follow in [false, true] {
        follow_theme(&mut app, follow);
        let (shown, pending) = app.diagram_source_in(root.as_deref(), text, Language::PlantUml);
        assert!(
            shown.contains("skinparam backgroundColor #16181d"),
            "{shown}"
        );
        assert!(shown.contains("#d73a49"), "{shown}");
        let pending = pending.expect("a look laid over");
        let line = shown
            .lines()
            .position(|l| l.starts_with("Closed -->"))
            .unwrap();
        assert_eq!(pending.shift.file_line(line), Some(2));
    }
    // The theme's command says the project's look holds.
    press(&mut app, Command::FollowTheme);
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|n| n.contains("pins its look")),
        "{:?}",
        app.notice
    );
    // A diagram outside the project keeps the file's colors.
    follow_theme(&mut app, false);
    let (shown, pending) = app.diagram_source(text, Language::PlantUml);
    assert!(pending.is_none() && &*shown == text);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_machine_plays_while_the_diagram_follows_the_theme() {
    // The theme's skin block moves the rendered lines; the map is moved
    // back onto the file with the rest of the answer, so a play finds every
    // state there.
    let mut app = open(&[]);
    let machine =
        "@startuml\n[*] --> State1\nState1 --> State2 : next step\nState2 --> [*]\n@enduml\n";
    select_all_and_paste(&mut app, machine);
    follow_theme(&mut app, true);
    let text = app.doc().text();
    let (shown, pending) = app.diagram_source(&text, Language::PlantUml);
    assert_ne!(&*shown, text.as_str());
    let key = app.doc().key;
    let _ = app.update(Message::Paper(
        key,
        paper::Message::Viewport(Size::new(600.0, 560.0)),
    ));
    let id = app.doc_mut().paper.pretend_next();
    app.pending.insert((key, id), pending.expect("an overlay"));
    let mut reply = answer(key, id, Ok(drawn(&shown, Language::PlantUml)));
    reply.language = Language::PlantUml;
    reply.source = shown;
    app.untangle(&mut reply);
    assert_eq!(&*reply.source, text.as_str());
    let state1 = text.lines().position(|l| l.contains("--> State1")).unwrap();
    let map = &reply.result.as_ref().unwrap().map;
    assert!(
        map.states
            .iter()
            .any(|s| s.name == "State1" && s.line == state1)
    );
    let task = app.doc_mut().paper.rendered(reply);
    run_pane(&mut app, key, task);
    press(&mut app, Command::Play);
    assert_eq!(app.mode(app.main), Mode::Playing, "{:?}", app.notice);
}

#[test]
fn help_pages_draw() {
    let dir = temp_dir("help-draw");
    help::write_pages(&dir).unwrap();
    for page in ["menu.puml", "editing.puml", "windows.puml", "export.puml"] {
        let text = std::fs::read_to_string(dir.join(page)).unwrap();
        let _ = drawn(&text, Language::PlantUml);
    }
}

#[test]
fn help_is_left_for_the_project_it_came_from() {
    let project = temp_dir("help-project");
    std::fs::write(project.join("a.puml"), "@startuml\nA -> B\n@enduml\n").unwrap();
    let pages = temp_dir("help-pages");
    help::write_pages(&pages).unwrap();
    let mut app = open(&[project.join("a.puml")]);
    let _ = app.set_folder(Some(project.clone()));

    let _ = app.show_help(pages.clone());
    assert_eq!(app.folder.as_deref(), Some(pages.as_path()));
    assert_eq!(
        app.doc().path.as_deref(),
        Some(help::menu_file(&pages).as_path())
    );
    // The session keeps the project, not the visit.
    assert_eq!(app.session().folder.as_deref(), Some(project.as_path()));
    // A second visit still leads back to the project.
    let _ = app.show_help(pages.clone());
    assert!(
        app.palette_items()
            .iter()
            .any(|item| item.label == "Leave Help Omaspec")
    );

    press(&mut app, Command::LeaveHelp);
    assert_eq!(app.folder.as_deref(), Some(project.as_path()));
    assert!(app.help.is_none());
    let paths: Vec<_> = app.docs.iter().filter_map(|d| d.path.clone()).collect();
    assert_eq!(paths, [project.join("a.puml")]);
    let _ = std::fs::remove_dir_all(&project);
    let _ = std::fs::remove_dir_all(&pages);
}

#[test]
fn the_area_frame_moves_with_the_focus() {
    let mut app = open(&[]);
    assert_eq!(app.focus, Pane::Source);
    press(&mut app, Command::Focus(pane_grid::Direction::Right));
    assert_eq!(app.focus, Pane::Diagram);
    assert_eq!(app.left_focus, Some(Pane::Source));
    assert!(app.animating(Instant::now()));
    assert!(!app.animating(Instant::now() + TAB_FADE));
}

#[test]
fn the_highlight_moves_to_the_chosen_tab() {
    let mut app = open(&[]);
    press(&mut app, Command::NewTab);
    let (first, second) = (app.docs[0].key, app.docs[1].key);
    let _ = app.update(Message::Select(0));
    assert_eq!(app.left_tab, Some(second));
    assert!(app.tab_fade.value());
    let later = Instant::now() + TAB_FADE;
    assert!(!app.tab_fade.is_animating(later));
    let _ = app.update(Message::HoverTab(1, true));
    let _ = app.update(Message::HoverTab(0, false));
    assert_eq!(app.hovered_tab, Some(1));
    let _ = app.update(Message::HoverTab(1, false));
    assert_eq!(app.hovered_tab, None);
    assert_eq!(app.doc().key, first);
}

#[test]
fn language_by_hand_and_back() {
    let mut app = open(&[]);
    press(&mut app, Command::LanguageMermaid);
    assert_eq!(
        (app.doc().language, app.doc().forced),
        (Language::Mermaid, Some(Language::Mermaid))
    );
    press(&mut app, Command::LanguageDetected);
    assert_eq!(
        (app.doc().language, app.doc().forced),
        (Language::PlantUml, None)
    );
}

#[test]
fn images_open_their_diagram_under_a_free_name() {
    use omaspec_render::export;

    let dir = temp_dir("image");
    let flow = "flowchart LR\n  A --> B\n";
    std::fs::write(dir.join("flow.mmd"), flow).unwrap();
    let svg = drawn(flow, Language::Mermaid).svg;
    let options = export::Options {
        scale: 1.0,
        source: Some(export::Source {
            code: flow,
            language: Language::Mermaid,
            file: Some("flow.mmd"),
            folds: &[],
        }),
        links: &[],
        up: 0,
        play: None,
        outline: false,
    };
    let png = export::export(&svg, Format::Png, &options).unwrap();
    std::fs::write(dir.join("flow.png"), &png).unwrap();
    std::fs::write(
        dir.join("plain.svg"),
        "<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
    )
    .unwrap();

    let mut app = open(&[]);
    let _ = app.update(Message::Open(dir.join("flow.png")));
    let doc = app.doc();
    assert_eq!(doc.path.as_deref(), Some(dir.join("flow-2.mmd").as_path()));
    assert_eq!(
        (doc.text(), doc.language),
        (flow.to_owned(), Language::Mermaid)
    );
    assert!(doc.modified && !doc.on_disk());
    // A second import takes the next name.
    let _ = app.update(Message::Open(dir.join("flow.png")));
    assert_eq!(app.doc().name(), "flow-3.mmd");

    // The name was taken meanwhile: saving asks first.
    std::fs::write(dir.join("flow-3.mmd"), "pie\n").unwrap();
    press(&mut app, Command::Save);
    assert!(app.prompt.as_ref().is_some_and(|p| p.overwrite));
    assert_eq!(
        std::fs::read_to_string(dir.join("flow-3.mmd")).unwrap(),
        "pie\n"
    );
    press(&mut app, Command::Cancel);
    let _ = app.update(Message::Select(0));
    press(&mut app, Command::Save);
    assert_eq!(
        std::fs::read_to_string(dir.join("flow-2.mmd")).unwrap(),
        flow
    );

    let _ = app.update(Message::Open(dir.join("plain.svg")));
    assert!(app.notice.as_ref().unwrap().contains("no diagram source"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_export_takes_a_look_and_keeps_the_file_s_source() {
    let dir = temp_dir("export-look");
    let src = dir.join("door.puml");
    let text = "@startuml\n[*] --> Closed\nClosed --> Open : open\n@enduml\n";
    std::fs::write(&src, text).unwrap();
    let mut app = open(std::slice::from_ref(&src));

    // Tab steps through the looks an SVG can take, back to the first.
    press(&mut app, Command::ExportSvg);
    let looks = app.export_looks(Format::Svg);
    assert_eq!(app.prompt.as_ref().unwrap().look, ExportLook::Shown);
    let labels: Vec<&str> = looks.iter().map(|l| l.label()).collect();
    assert_eq!(
        labels,
        [
            "as shown",
            "file's colors",
            "plain",
            "light",
            "dark",
            "auto"
        ]
    );
    for want in looks.iter().skip(1).chain([&ExportLook::Shown]) {
        press(&mut app, Command::NextLook);
        assert_eq!(app.prompt.as_ref().unwrap().look, *want);
    }
    let _ = app.update(Message::PromptLook(ExportLook::Look(
        crate::look::Look::Dark,
    )));
    assert_eq!(
        app.prompt.as_ref().unwrap().look,
        ExportLook::Look(crate::look::Look::Dark)
    );
    // A PNG cannot be auto; a Markdown file is the source alone.
    assert!(
        !app.export_looks(Format::Png)
            .contains(&ExportLook::Look(crate::look::Look::Auto))
    );
    assert_eq!(app.export_looks(Format::Markdown), [ExportLook::Shown]);

    // Drawn in dark, with the file's own text stored in it.
    let drawn = files::Drawn {
        text,
        language: Language::PlantUml,
        path: Some(&src),
        place: None,
        file: "door.puml",
        own: None,
        map: None,
    };
    let svg = String::from_utf8(
        drawn
            .export(Some(crate::look::Look::Dark), Format::Svg)
            .unwrap(),
    )
    .unwrap();
    assert!(svg.to_ascii_lowercase().contains("#16181d"));
    let stored = omaspec_core::embed::source_from_svg(&svg).unwrap();
    assert_eq!(stored.code, text);
    let auto = String::from_utf8(
        drawn
            .export(Some(crate::look::Look::Auto), Format::Svg)
            .unwrap(),
    )
    .unwrap();
    assert!(auto.contains("prefers-color-scheme: dark"));
}

#[test]
fn the_palette_exports_the_project_into_a_folder_it_names() {
    let dir = temp_dir("export-project");
    std::fs::write(dir.join("omaspec-project.toml"), "name = \"shop\"\n").unwrap();
    let src = dir.join("shop.puml");
    std::fs::write(&src, "@startuml\n[*] --> Open\n@enduml\n").unwrap();
    let mut app = open(std::slice::from_ref(&src));

    press(&mut app, Command::ExportProject);
    let prompt = app.prompt.as_ref().unwrap();
    assert!(matches!(prompt.asking, Asking::ExportProject));
    assert_eq!(prompt.input, dir.join("export").display().to_string());
    // The looks an SVG can take, auto among them.
    assert_eq!(
        app.prompt_looks(Asking::ExportProject),
        app.export_looks(Format::Svg)
    );
    press(&mut app, Command::NextLook);
    assert_eq!(app.prompt.as_ref().unwrap().look, ExportLook::File);

    // A folder that is there asks once; then the export runs.
    std::fs::create_dir_all(dir.join("export")).unwrap();
    let _ = app.update(Message::PromptSubmit);
    assert!(app.prompt.as_ref().is_some_and(|p| p.overwrite));
    let _ = app.update(Message::PromptSubmit);
    assert!(app.prompt.is_none());
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|n| n.starts_with("exporting")),
        "{:?}",
        app.notice
    );
    let _ = app.update(Message::ProjectExported(Ok("1 diagram in export".into())));
    assert_eq!(app.notice.as_deref(), Some("1 diagram in export"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_markdown_document_shows_the_diagram_at_the_caret() {
    let dir = temp_dir("markdown");
    let src = dir.join("README.md");
    let text = "# Door\n\n```plantuml\n@startuml\ntitle Door\n[*] --> Closed\nClosed --> Open : open\n@enduml\n```\n\n\
                A visit:\n\n```mermaid\nsequenceDiagram\n  User->>Door: kick\n```\n";
    std::fs::write(&src, text).unwrap();
    let mut app = open(std::slice::from_ref(&src));
    let doc = &mut app.docs[0];
    assert!(doc.is_document());
    // Each diagram is checked on the document's lines.
    assert!(
        doc.findings
            .iter()
            .any(|f| f.line == 6 && f.message.contains("Nothing leaves Open")),
        "{:?}",
        doc.findings
    );
    assert!(
        doc.outline.iter().any(|e| e.line == 4 && e.label == "Door"),
        "{:?}",
        doc.outline
    );
    // The pane draws the first diagram, on its lines, nothing else.
    let source = doc.source_if_new().unwrap();
    assert_eq!(source.split('\n').nth(3), Some("@startuml"));
    assert_eq!(source.split('\n').count(), text.split('\n').count());
    assert!(!source.contains("# Door") && !source.contains("sequenceDiagram"));
    assert_eq!(doc.language, Language::PlantUml);
    // With the caret in the second, the pane draws that one.
    doc.place_caret(14, 2);
    assert!(doc.caret_moved());
    assert!(!doc.caret_moved());
    assert_eq!(doc.language, Language::Mermaid);
    let source = doc.source_if_new().unwrap();
    assert_eq!(source.split('\n').nth(13), Some("sequenceDiagram"));
    assert!(!source.contains("@startuml"));
    // On prose below it, it stays.
    doc.place_caret(16, 0);
    assert!(!doc.caret_moved());
    // An image of it is that diagram, under its number.
    let (code, language, name) = doc.shown_diagram().unwrap();
    assert_eq!(
        (language, name.as_str()),
        (Language::Mermaid, "README-2.mmd")
    );
    assert_eq!(code, "sequenceDiagram\n  User->>Door: kick");
    press(&mut app, Command::ExportSvg);
    assert_eq!(
        app.prompt.as_ref().unwrap().input,
        dir.join("README-2.svg").display().to_string()
    );
    let _ = app.update(Message::Command(Command::Cancel));
    // What takes a diagram file says that it does not.
    press(&mut app, Command::Convert);
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|n| n.contains("Markdown document")),
        "{:?}",
        app.notice
    );
    assert_eq!(app.docs[0].text(), text);
    let _ = std::fs::remove_dir_all(&dir);
}

/// *Export as › Animation…* asks in the desktop's dialog where the fold
/// goes and, beside the name, which container folds; the file's ending
/// says what is written. Without a dialog the bottom line asks, Tab
/// taking the next container. A diagram without a container says so.
#[test]
fn an_animation_asks_for_its_file_and_its_container() {
    use crate::file_dialog::Answer;
    let dir = std::env::temp_dir().join(format!("omaspec-animate-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("coffee.puml");
    let text = "@startuml\n[*] --> Off\nstate Ready {\n  [*] --> Idle\n}\nstate Brewing {\n  [*] --> Grinding\n}\nOff --> Ready : power on\nReady --> Brewing : start\n@enduml\n";
    std::fs::write(&src, text).unwrap();
    let mut app = open(std::slice::from_ref(&src));
    show(&mut app, text, Language::PlantUml);
    let key = app.doc().key;
    assert_eq!(app.foldable().unwrap(), ["Ready", "Brewing"]);

    let asked = app.animation_asked(&app.foldable().unwrap());
    assert_eq!(
        (asked.folder.as_path(), asked.name.as_str()),
        (dir.as_path(), "coffee-fold.webp")
    );
    assert_eq!(asked.kind.2, "*.webp *.png *.apng *.gif *.html");
    let fold = &asked.choices[0];
    assert_eq!((fold.id.as_str(), fold.initial.as_str()), ("fold", "Ready"));
    let names: Vec<&str> = fold.options.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(names, ["Ready", "Brewing"]);

    // A file chosen is drawn in the background; the bar says what.
    let chosen = |path: PathBuf, fold: &str| Answer::Chosen {
        path,
        choices: vec![("fold".into(), fold.into())],
    };
    let _ = app.update(Message::AnimationAnswered(
        key,
        chosen(dir.join("gone").join("fold.webp"), "Brewing"),
    ));
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|n| n.contains("not a folder")),
        "{:?}",
        app.notice
    );
    let _ = app.update(Message::AnimationAnswered(
        key,
        chosen(src.clone(), "Ready"),
    ));
    assert_eq!(
        app.notice.as_deref(),
        Some("drawing Ready folding and unfolding…"),
        "a name without a film's ending gets .webp"
    );
    assert_eq!(std::fs::read_to_string(&src).unwrap(), text);
    assert_eq!(
        super::animate::film_path(dir.join("fold")),
        dir.join("fold.webp")
    );
    assert_eq!(
        super::animate::film_path(dir.join("fold.gif")),
        dir.join("fold.gif")
    );

    // No dialog: the bottom line, the first container, Tab the next.
    press(&mut app, Command::ExportAnimation);
    let prompt = app.prompt.as_ref().unwrap();
    assert!(matches!(prompt.asking, Asking::Animation));
    assert_eq!(
        prompt.input,
        dir.join("coffee-fold.webp").display().to_string()
    );
    assert_eq!(prompt.fold, "Ready");
    press(&mut app, Command::NextLook);
    assert_eq!(app.prompt.as_ref().unwrap().fold, "Brewing");
    press(&mut app, Command::NextLook);
    assert_eq!(app.prompt.as_ref().unwrap().fold, "Ready");
    let _ = app.update(Message::PromptFold("Brewing".into()));
    assert_eq!(app.prompt.as_ref().unwrap().fold, "Brewing");
    // A folder that is not there is said, the line still open to mend it.
    let _ = app.update(Message::PromptInput(
        dir.join("gone").join("fold.webp").display().to_string(),
    ));
    let _ = app.update(Message::PromptSubmit);
    assert!(app.prompt.is_some(), "{:?}", app.notice);
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|n| n.contains("not a folder")),
        "{:?}",
        app.notice
    );
    let _ = app.update(Message::PromptInput(
        dir.join("coffee-fold.webp").display().to_string(),
    ));
    let _ = app.update(Message::PromptSubmit);
    assert!(app.prompt.is_none());
    assert_eq!(
        app.notice.as_deref(),
        Some("drawing Brewing folding and unfolding…")
    );

    // Nothing to fold: said, and nothing asked.
    let flat = "@startuml\n[*] --> Off\nOff --> On : power on\n@enduml\n";
    show(&mut app, flat, Language::PlantUml);
    press(&mut app, Command::ExportAnimation);
    assert!(app.prompt.is_none());
    assert_eq!(
        app.notice.as_deref(),
        Some("nothing folds here: the diagram has no container")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The desktop's dialog asks where the export goes, under the name the
/// bottom line would suggest, for the one kind of file, with the colors
/// to draw it in beside; its answer is written, refused, or handed to the
/// bottom line when no dialog came.
#[test]
fn an_export_asks_in_the_desktop_s_dialog() {
    use crate::file_dialog::Answer;

    let dir = temp_dir("export-dialog");
    let src = dir.join("flow.puml");
    let text = "@startuml\nA -> B\n@enduml\n";
    std::fs::write(&src, text).unwrap();
    let mut app = open(std::slice::from_ref(&src));
    let key = app.doc().key;

    let asked = app.export_asked(Format::Png);
    assert_eq!(asked.title, "Export the diagram as PNG");
    assert_eq!(
        (asked.folder.as_path(), asked.name.as_str()),
        (dir.as_path(), "flow.png")
    );
    assert_eq!(
        asked.kind,
        ("PNG file".into(), "image/png".into(), "*.png".into())
    );
    let colors = &asked.choices[0];
    assert_eq!(
        (colors.id.as_str(), colors.initial.as_str()),
        ("look", "shown")
    );
    let titles: Vec<&str> = colors.options.iter().map(|(_, t)| t.as_str()).collect();
    assert_eq!(
        titles,
        ["As shown", "File's colors", "Plain", "Light", "Dark"]
    );
    // Markdown is the source alone: no colors to choose.
    assert!(app.export_asked(Format::Markdown).choices.is_empty());

    // A file chosen is written, in the colors chosen; nothing asks again.
    let chosen = |path: PathBuf, look: &str| Answer::Chosen {
        path,
        choices: vec![("look".into(), look.into())],
    };
    let _ = app.update(Message::ExportAnswered(
        key,
        Format::Png,
        chosen(dir.join("out"), "dark"),
    ));
    assert!(
        app.prompt.is_none() && app.notice.is_none(),
        "{:?}",
        app.notice
    );
    // A folder that is not there is refused.
    let _ = app.update(Message::ExportAnswered(
        key,
        Format::Svg,
        chosen(dir.join("gone").join("flow.svg"), "shown"),
    ));
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|n| n.contains("not a folder"))
    );
    assert_eq!(std::fs::read_to_string(&src).unwrap(), text);
    // Cancelled: nothing.
    app.notice = None;
    let _ = app.update(Message::ExportAnswered(key, Format::Svg, Answer::Cancelled));
    assert!(app.prompt.is_none() && app.notice.is_none());
    // No dialog on this desktop: the bottom line asks, and says why.
    let _ = app.update(Message::ExportAnswered(
        key,
        Format::Svg,
        Answer::Unavailable("no portal".into()),
    ));
    let prompt = app.prompt.as_ref().unwrap();
    assert!(matches!(prompt.asking, Asking::Export(Format::Svg)));
    assert_eq!(prompt.input, dir.join("flow.svg").display().to_string());
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|n| n.contains("no portal"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A click on the diagram with the right button offers *Export as ›* and
/// every format in it.
#[test]
fn the_diagram_s_menu_exports_as_every_format() {
    let rows = table::context_rows(table::Spot::Diagram);
    let formats: Vec<&str> = rows
        .iter()
        .find_map(|row| match row {
            table::Row::Child {
                name: "Export as",
                entries,
                ..
            } => Some(entries.iter().map(|e| e.menu_label()).collect()),
            _ => None,
        })
        .expect("Export as in the diagram's menu");
    assert_eq!(
        formats,
        [
            "SVG…",
            "PNG…",
            "JPEG…",
            "PDF…",
            "Markdown…",
            "ZIP…",
            "Presentation…",
            "Animation…"
        ]
    );
}

#[test]
fn export_asks_for_a_path_and_refuses_the_source() {
    let dir = temp_dir("export-to");
    let src = dir.join("flow.puml");
    let text = "@startuml\nA -> B\n@enduml\n";
    std::fs::write(&src, text).unwrap();
    let mut app = open(std::slice::from_ref(&src));

    press(&mut app, Command::ExportSvg);
    let prompt = app.prompt.as_ref().unwrap();
    assert!(matches!(prompt.asking, Asking::Export(Format::Svg)));
    assert_eq!(prompt.input, dir.join("flow.svg").display().to_string());
    assert!(!dir.join("flow.svg").exists());

    // Enter starts the write and leaves the source file alone.
    let _ = app.update(Message::PromptSubmit);
    assert!(app.prompt.is_none());
    assert_eq!(std::fs::read_to_string(&src).unwrap(), text);

    // A file that is already there asks before it is replaced.
    std::fs::write(dir.join("flow.svg"), b"old").unwrap();
    press(&mut app, Command::ExportSvg);
    let _ = app.update(Message::PromptSubmit);
    assert!(app.prompt.as_ref().is_some_and(|prompt| prompt.overwrite));
    assert_eq!(std::fs::read(dir.join("flow.svg")).unwrap(), b"old");

    // A folder is not a file.
    let _ = app.update(Message::PromptInput(dir.display().to_string()));
    let _ = app.update(Message::PromptSubmit);
    assert!(app.notice.as_ref().unwrap().contains("folder"));

    // Markdown of a `.md` source must not offer that same path.
    let notes = dir.join("notes.md");
    std::fs::write(&notes, "flowchart LR\n  A --> B\n").unwrap();
    let _ = app.update(Message::Open(notes.clone()));
    press(&mut app, Command::ExportMarkdown);
    assert!(
        app.prompt
            .as_ref()
            .unwrap()
            .input
            .ends_with("notes-export.md")
    );
    let _ = app.update(Message::PromptInput(notes.display().to_string()));
    let _ = app.update(Message::PromptSubmit);
    assert!(app.notice.as_ref().unwrap().contains("source"));
    assert_eq!(
        std::fs::read_to_string(&notes).unwrap(),
        "flowchart LR\n  A --> B\n"
    );

    press(&mut app, Command::Cancel);
    press(&mut app, Command::NewTab);
    press(&mut app, Command::ExportPng);
    assert!(app.prompt.as_ref().unwrap().input.ends_with("untitled.png"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_names_keep_their_dots() {
    let path = |typed: &str, format| prompt::export_path(PathBuf::from(typed), format);
    assert_eq!(path("flow-1.2", Format::Svg), PathBuf::from("flow-1.2.svg"));
    assert_eq!(path("api.v2", Format::Png), PathBuf::from("api.v2.png"));
    assert_eq!(path("flow.jpeg", Format::Jpeg), PathBuf::from("flow.jpeg"));
    assert_eq!(path("flow.png", Format::Svg), PathBuf::from("flow.svg"));
    assert_eq!(path("flow", Format::Zip), PathBuf::from("flow.zip"));
}

/// Three tabs: two mention Bob, the active one first.
fn tabs_with_bob() -> App {
    let mut app = open(&[]);
    select_all_and_paste(&mut app, "@startuml\nAlice -> Bob : hi\n@enduml\n");
    press(&mut app, Command::NewTab);
    select_all_and_paste(&mut app, "@startuml\nCarol -> Dave\n@enduml\n");
    press(&mut app, Command::NewTab);
    select_all_and_paste(&mut app, "@startuml\nbob -> Carol\nBob -> Bob\n@enduml\n");
    app
}

#[test]
fn the_search_lists_hits_in_all_tabs_and_shows_them() {
    let mut app = tabs_with_bob();
    press(&mut app, Command::FindAll);
    assert_eq!(app.mode(app.main), Mode::Picker);
    let _ = app.update(Message::PickerInput("bob".into()));
    let picker = app.picker.as_ref().unwrap();
    let hints: Vec<&str> = picker
        .visible()
        .map(|(_, item)| item.hint.as_str())
        .collect();
    // This tab first, then the others in order; case counts only with a capital.
    assert_eq!(
        hints,
        ["untitled:2", "untitled:3", "untitled:3", "untitled:2"]
    );
    let _ = app.update(Message::PickerInput("Bob".into()));
    assert_eq!(app.picker.as_ref().unwrap().count(), 3);

    // The last hit is in the first tab: it comes up with the hit selected.
    let _ = app.update(Message::PickerClick(2));
    assert_eq!((app.mode(app.main), app.active), (Mode::Editing, 0));
    let selection = app.doc().editor.selection();
    assert_eq!(
        &app.doc().text()[selection.start as usize..selection.end as usize],
        "Bob"
    );
    assert_eq!(app.doc().editor.cursor().row, 1);
}

#[test]
fn replacing_in_all_tabs_is_undone_per_tab() {
    let mut app = tabs_with_bob();
    // The selection seeds the search.
    act(&mut app, Action::PlaceCaret(10));
    act(
        &mut app,
        Action::Move {
            motion: scrive_core::Motion::Right,
            extend: true,
        },
    );
    act(
        &mut app,
        Action::Move {
            motion: scrive_core::Motion::Right,
            extend: true,
        },
    );
    act(
        &mut app,
        Action::Move {
            motion: scrive_core::Motion::Right,
            extend: true,
        },
    );
    press(&mut app, Command::ReplaceAll);
    assert_eq!(app.picker.as_ref().unwrap().query, "bob");
    // Tab goes to the replacement and back.
    press(&mut app, Command::SwitchField);
    assert!(app.picker.as_ref().unwrap().on_replace);
    let _ = app.update(Message::ReplaceInput("Eve".into()));
    let _ = app.update(Message::ReplaceSubmit);
    assert_eq!(app.mode(app.main), Mode::Editing);
    assert!(
        app.notice
            .as_ref()
            .unwrap()
            .starts_with("replaced 4 in 2 tabs")
    );
    assert_eq!(
        app.docs[0].text(),
        "@startuml\nAlice -> Eve : hi\n@enduml\n"
    );
    assert_eq!(app.docs[1].text(), "@startuml\nCarol -> Dave\n@enduml\n");
    assert_eq!(
        app.docs[2].text(),
        "@startuml\nEve -> Carol\nEve -> Eve\n@enduml\n"
    );

    act(&mut app, Action::Undo);
    assert_eq!(
        app.docs[2].text(),
        "@startuml\nbob -> Carol\nBob -> Bob\n@enduml\n"
    );
    assert!(app.docs[0].text().contains("Eve"));
}

#[test]
fn ctrl_click_in_the_diagram_jumps_to_its_line() {
    let flow = "flowchart LR\n  %% Saved? is asked\n  A[Edit] --> B{Saved?}\n  B -->|yes| C[Render]\n  B -->|no| A\n";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, flow);
    show(&mut app, flow, Language::Mermaid);
    let key = app.doc().key;
    for (label, line) in [("Render", 3), ("Saved?", 2), ("no", 4), ("Edit", 2)] {
        let at = app.doc().paper.screen_of(label);
        let _ = app.update(Message::Paper(key, paper::Message::Pick(at)));
        assert_eq!(app.doc().editor.cursor().row, line, "{label}");
    }
    // Nothing drawn there.
    let _ = app.update(Message::Paper(
        key,
        paper::Message::Pick(iced::Point::new(1.0, 1.0)),
    ));
    assert!(app.notice.as_ref().unwrap().starts_with("no label"));
}

#[test]
fn compare_with_another_tab_follows_both() {
    let mut app = open(&[]);
    select_all_and_paste(&mut app, "@startuml\nA -> B : one\nB -> C : two\n@enduml\n");
    press(&mut app, Command::NewTab);
    select_all_and_paste(
        &mut app,
        "@startuml\nA -> B : one\nB -> C : TWO\nC -> D\n@enduml\n",
    );
    let (b, a) = (app.docs[0].key, app.docs[1].key);

    press(&mut app, Command::Compare);
    assert_eq!(app.picker.as_ref().unwrap().kind, Kind::Versions);
    let _ = app.update(Message::PickerSubmit);
    let c = app.compare.as_ref().expect("comparing");
    assert_eq!((c.a, &c.target), (a, &Target::Tab(b)));
    assert!(c.rows.as_ref().unwrap().contains(&compare::Row::Added {
        line: 3,
        text: "C -> D".into()
    }));
    // The gutter marks the difference to B, not to the saved text.
    let marked: Vec<std::ops::Range<u32>> = app
        .doc()
        .editor
        .line_markers()
        .iter()
        .map(|m| m.rows.clone())
        .collect();
    assert_eq!(marked, vec![2..4]);

    // B follows its tab, the list follows A.
    let _ = app.update(Message::Select(0));
    select_all_and_paste(&mut app, "@startuml\nA -> B : one\nB -> C : TWO\n@enduml\n");
    due(&mut app, Alarm::Render(b));
    let _ = app.update(Message::Select(1));
    let rows = app.compare.as_ref().unwrap().rows.clone().unwrap();
    assert_eq!(
        rows.iter()
            .filter(|r| !matches!(r, compare::Row::Same { .. }))
            .count(),
        1
    );

    // Zooming A zooms B; the diff toggles; closing B stops comparing.
    let _ = app.update(Message::Paper(
        a,
        paper::Message::Viewport(Size::new(400.0, 300.0)),
    ));
    let _ = app.update(Message::Paper(
        a,
        paper::Message::ZoomAt(2.0, iced::Point::ORIGIN),
    ));
    let zoom = app.doc().paper.view.zoom;
    assert_eq!(app.compare.as_ref().unwrap().paper.view.zoom, zoom);
    press(&mut app, Command::CompareDiff);
    assert!(app.compare.as_ref().unwrap().show_diff);
    // B has unsaved changes: the second ask closes it.
    let _ = app.update(Message::Close(0));
    let _ = app.update(Message::Close(0));
    assert!(app.compare.is_none());
    assert!(app.doc().editor.line_markers().is_empty());
}

#[test]
fn the_change_since_b_glides_from_b_to_a() {
    let mut app = open(&[]);
    let old = "@startuml\n[*] --> Idle\nIdle --> Busy : go\n@enduml\n";
    // Done beside Busy moves Busy aside: the boxes glide.
    let new = "@startuml\n[*] --> Idle\nIdle --> Busy : go\nIdle --> Done : end\n@enduml\n";
    select_all_and_paste(&mut app, old);
    show(&mut app, old, Language::PlantUml);
    press(&mut app, Command::NewTab);
    select_all_and_paste(&mut app, new);
    show(&mut app, new, Language::PlantUml);
    // Without a comparison there is nothing to glide from.
    press(&mut app, Command::CompareGlide);
    assert_eq!(
        app.notice.as_deref(),
        Some("compare with a tab or a git commit first")
    );
    press(&mut app, Command::Compare);
    let _ = app.update(Message::PickerSubmit);
    let c = app.compare.as_mut().expect("comparing");
    let _ = c
        .paper
        .update(paper::Message::Viewport(Size::new(600.0, 560.0)));
    let id = c.paper.pretend_next();
    // B in A's look, as the comparison draws it.
    let (themed, _) = app.diagram_source(old, Language::PlantUml);
    let c = app.compare.as_mut().expect("comparing");
    let mut reply = answer(compare::KEY, id, Ok(drawn(&themed, Language::PlantUml)));
    reply.language = Language::PlantUml;
    reply.source = old.into();
    let _ = c.paper.rendered(reply);
    // A has faded in; the glide starts from B as it stands.
    app.doc_mut().paper.send(paper::Message::Faded);
    let glide = app.update(Message::Command(Command::CompareGlide));
    assert!(app.notice.is_none());
    assert_eq!(app.doc().paper.drawn_now().unwrap().1.as_ref(), old);
    // B comes on screen; A comes back and glides from it, its boxes and
    // lines on their way, Done fading in.
    run(&mut app, glide);
    let paper = &app.doc().paper;
    assert_eq!(paper.drawn_now().unwrap().1.as_ref(), new);
    assert!(paper.fading_lines(), "the way from B to A glides");
    // Done came: it glows green once it is there; Busy only moved.
    assert_eq!(paper.glowing(), [paper::glow::Change::Came]);

    // Asked for a new drawing while B stands, the pane shows that next,
    // not A as it was.
    app.worker = Some(worker::Worker::detached());
    press(&mut app, Command::CompareGlide);
    assert!(app.doc().paper.glides_back());
    let key = app.doc().key;
    let worker = app.worker.clone().unwrap();
    app.doc_mut()
        .paper
        .request(&worker, key, new.into(), Language::PlantUml, None);
    assert!(!app.doc().paper.glides_back());
    // It glides as an edit does: nothing glows.
    assert!(!app.doc().paper.glows_next());

    // The glide goes into the compared tab's pane, not another's.
    let _ = app.update(Message::Select(0));
    press(&mut app, Command::CompareGlide);
    assert_eq!(
        app.notice.as_deref(),
        Some("the comparison is in another tab")
    );
}

#[test]
fn a_project_s_file_takes_no_command_meant_for_a_diagram() {
    let root = shop_without_a_map("project-commands");
    let mut app = open(&[root.join(omaspec_core::project::FILE)]);
    let text = app.doc().text();
    for command in [
        Command::Format,
        Command::Convert,
        Command::Compare,
        Command::Play,
        Command::RenameEverywhere,
    ] {
        press(&mut app, command);
        assert!(app.notice.is_some(), "{command:?}");
        assert!(app.picker.is_none() && app.prompt.is_none(), "{command:?}");
    }
    assert_eq!(app.doc().text(), text);
    assert!(!app.doc().modified);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn compare_with_a_commit() {
    let mut app = open(&[]);
    select_all_and_paste(&mut app, "flowchart LR\n  A --> C\n");
    let key = app.doc().key;
    let target = Target::Commit {
        rev: "abc1234".into(),
        label: "git abc1234".into(),
    };
    let old = "flowchart LR\n  A --> B\n".to_owned();
    let _ = app.update(Message::Version(key, target.clone(), Ok(old)));
    let c = app.compare.as_ref().unwrap();
    assert_eq!(
        (c.title.as_str(), c.language),
        ("git abc1234", Language::Mermaid)
    );
    press(&mut app, Command::StopCompare);
    assert!(app.compare.is_none());
    let _ = app.update(Message::Version(key, target, Err("no such file".into())));
    assert!(app.notice.as_ref().unwrap().starts_with("cannot compare"));
}

#[test]
fn the_diagram_gets_its_own_window_and_comes_back() {
    let mut app = open(&[]);
    let main = app.main;
    let _ = app.update(Message::ScaleFactor(main, 2.0));
    press(&mut app, Command::Detach);
    let detached = app.detached.expect("a second window");
    assert!(app.pane(Pane::Diagram).is_none());
    assert!(app.title(detached).ends_with("· diagram"));
    // The diagram takes the scale of the window it is in.
    let _ = app.update(Message::ScaleFactor(detached, 1.0));
    assert_eq!(app.paper_scale(), 1.0);
    let _ = app.update(Message::ScaleFactor(main, 1.5));
    assert_eq!(app.paper_scale(), 1.0);

    // Closing that window brings the diagram back beside the source.
    let _ = app.update(Message::CloseRequested(detached));
    assert!(app.detached.is_none() && app.pane(Pane::Diagram).is_some());
    assert_eq!(app.paper_scale(), 1.5);
    assert_eq!(app.panes.len(), 3);
    // Closing the editor window still quits (here: nothing unsaved).
    press(&mut app, Command::Detach);
    press(&mut app, Command::Detach);
    assert!(app.detached.is_none());
}

const MACHINE: &str =
    "@startuml\n[*] --> Idle\nIdle --> Running : start\nRunning --> Idle : stop\n@enduml\n";

fn hand(app: &mut App, gesture: paper::Gesture) {
    let key = app.doc().key;
    let _ = app.update(Message::Paper(key, paper::Message::Hand(gesture)));
}

#[test]
fn a_line_dragged_with_alt_is_drawn_as_shown_and_undone_in_one_step() {
    let mut app = open(&[]);
    select_all_and_paste(&mut app, MACHINE);
    show(&mut app, MACHINE, Language::PlantUml);
    let before = app.doc().paper.path_of_line("Running -> Idle");
    // The longest run of the line, 50 pixels sideways.
    let (at, across) = app.doc().paper.screen_of_line("Running -> Idle");
    hand(&mut app, paper::Gesture::Hover(Some(at)));
    hand(&mut app, paper::Gesture::Press(at));
    hand(&mut app, paper::Gesture::Move(at + across * 50.0));
    let shown = app.doc().paper.hand_shape().unwrap();
    assert_ne!(shown, before);
    hand(&mut app, paper::Gesture::Release);
    let text = app.doc().text();
    assert!(
        text.lines().any(|l| l.starts_with("' Running -> Idle at")),
        "{text}"
    );
    assert!(text.contains("\n\n' lines by hand (Omaspec)\n"), "{text}");
    assert!(text.ends_with("@enduml\n"), "{text}");
    assert!(app.notice.as_ref().unwrap().contains("drawn by hand"));
    // Drawn again, the line is what the pane showed while dragging.
    show(&mut app, &text, Language::PlantUml);
    let drawn = app.doc().paper.path_of_line("Running -> Idle");
    assert_eq!(drawn.len(), shown.len(), "{drawn:?} {shown:?}");
    for (d, s) in drawn.iter().zip(&shown) {
        assert!(
            (d.0 - s.0).abs() < 0.5 && (d.1 - s.1).abs() < 0.5,
            "{drawn:?} {shown:?}"
        );
    }
    // One step back takes it out again.
    act(&mut app, Action::Undo);
    assert_eq!(app.doc().text(), MACHINE);
}

const FORK: &str =
    "@startuml\n[*] --> Idle\nIdle --> Running : start\nIdle --> Paused : pause\n@enduml\n";

/// docs/adr/0021: a box dragged with Alt is held where the bar showed, in
/// one undo step; Alt and a double click give it back; Escape writes
/// nothing.
#[test]
fn a_box_dragged_with_alt_is_held_and_given_back() {
    let mut app = open(&[]);
    select_all_and_paste(&mut app, FORK);
    show(&mut app, FORK, Language::PlantUml);
    let running = app.doc().paper.screen_of_box("Running");
    let paused = app.doc().paper.screen_of_box("Paused");
    assert!(running.x < paused.x);
    let left_of_running = iced::Point::new(running.x - 80.0, running.y);
    hand(&mut app, paper::Gesture::Hover(Some(paused)));
    hand(&mut app, paper::Gesture::Press(paused));
    hand(&mut app, paper::Gesture::Move(left_of_running));
    hand(&mut app, paper::Gesture::Release);
    let text = app.doc().text();
    assert!(
        text.contains("\n\n' lines by hand (Omaspec)\n' Paused before Running\n@enduml\n"),
        "{text}"
    );
    assert!(app.notice.as_ref().unwrap().contains("held in place"));
    show(&mut app, &text, Language::PlantUml);
    let running = app.doc().paper.screen_of_box("Running");
    let paused = app.doc().paper.screen_of_box("Paused");
    assert!(paused.x < running.x);
    act(&mut app, Action::Undo);
    assert_eq!(app.doc().text(), FORK);
    act(&mut app, Action::Redo);
    show(&mut app, &text, Language::PlantUml);
    // Alt and a double click give it back to the layout.
    hand(&mut app, paper::Gesture::Double(paused));
    assert_eq!(app.doc().text(), FORK);
    // Escape stops a drag; nothing is written.
    show(&mut app, FORK, Language::PlantUml);
    let running = app.doc().paper.screen_of_box("Running");
    let paused = app.doc().paper.screen_of_box("Paused");
    hand(&mut app, paper::Gesture::Press(paused));
    hand(
        &mut app,
        paper::Gesture::Move(iced::Point::new(running.x - 80.0, running.y)),
    );
    hand(&mut app, paper::Gesture::Cancel);
    hand(&mut app, paper::Gesture::Release);
    assert_eq!(app.doc().text(), FORK);
}

#[test]
fn a_line_drawn_by_hand_resets_from_the_palette() {
    let mut app = open(&[]);
    let text = format!(
        "{}\n' lines by hand (Omaspec)\n' Running -> Idle at 1.2 0.3, 1.2 0.8\n' Idle -> Running at -0.2 0.3, -0.2 0.8\n@enduml\n",
        MACHINE.trim_end_matches("@enduml\n")
    );
    select_all_and_paste(&mut app, &text);
    show(&mut app, &text, Language::PlantUml);
    // The caret on the stop line.
    app.doc_mut().place_caret(3, 0);
    press(&mut app, Command::ResetLine);
    let now = app.doc().text();
    assert!(
        !now.contains("Running -> Idle at") && now.contains("Idle -> Running at"),
        "{now}"
    );
    show(&mut app, &now, Language::PlantUml);
    press(&mut app, Command::ResetLines);
    assert_eq!(app.doc().text(), MACHINE);
    press(&mut app, Command::ResetLines);
    assert!(
        app.notice
            .as_ref()
            .unwrap()
            .contains("no line is drawn by hand and no box held")
    );
}

#[test]
fn an_entry_that_does_not_hold_is_among_the_findings() {
    let mut app = open(&[]);
    let text = format!(
        "{}\n' lines by hand (Omaspec)\n' Nowhere -> Idle at 0.5 -0.4\n@enduml\n",
        MACHINE.trim_end_matches("@enduml\n")
    );
    select_all_and_paste(&mut app, &text);
    let key = app.doc().key;
    due(&mut app, Alarm::Lint(key));
    assert!(app.doc().findings.is_empty(), "{:?}", app.doc().findings);
    let id = app.doc_mut().paper.pretend_next();
    let mut reply = answer(key, id, Ok(drawn(&text, Language::PlantUml)));
    reply.source = text.as_str().into();
    let _ = app.update(Message::Worker(worker::Event::Rendered(Box::new(reply))));
    let found = &app.doc().findings;
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].line, 6);
    assert!(found[0].message.contains("Nowhere -> Idle"));
    // Lint again keeps what the drawing said.
    due(&mut app, Alarm::Lint(key));
    assert_eq!(app.doc().findings.len(), 1);
    // An answer older than the picture on screen says nothing.
    let stale = answer(key, id - 1, Ok(drawn(MACHINE, Language::PlantUml)));
    let _ = app.update(Message::Worker(worker::Event::Rendered(Box::new(stale))));
    assert_eq!(app.doc().findings.len(), 1);
    // A drawing that failed says nothing either: the old warning goes.
    let mut renderer = omaspec_render::Renderer::new(&omaspec_render::Config {
        java_fallback: false,
        ..Default::default()
    });
    let Err(err) = renderer.render("", Language::PlantUml) else {
        panic!("an empty page draws");
    };
    let id = app.doc_mut().paper.pretend_next();
    let failed = answer(key, id, Err(err));
    let _ = app.update(Message::Worker(worker::Event::Rendered(Box::new(failed))));
    let found = &app.doc().findings;
    assert!(
        !found.iter().any(|f| f.message.contains("Nowhere")),
        "{found:?}"
    );
}

#[test]
fn the_preview_window_draws_no_line_by_hand() {
    let mut paper = paper::Paper::default();
    let _ = paper.update(paper::Message::Viewport(Size::new(600.0, 560.0)));
    let id = paper.pretend_next();
    let _ = paper.rendered(answer(1, id, Ok(drawn(MACHINE, Language::PlantUml))));
    let (at, across) = paper.screen_of_line("Running -> Idle");
    for gesture in [
        paper::Gesture::Press(at),
        paper::Gesture::Move(at + across * 50.0),
        paper::Gesture::Release,
    ] {
        let _ = paper.update(paper::Message::Hand(gesture));
    }
    assert!(paper.take_by_hand().is_none());
}

/// A menu marks the choice and the switch that is on: the skin the
/// diagram has, its language, a setting of the View menu.
#[test]
fn a_menu_marks_what_is_on() {
    let mut app = open(&[]);
    let ticked = |app: &App, command: Command| {
        let entry = table::TABLE.iter().find(|e| e.command == command).unwrap();
        app.ticked(entry)
    };
    let skins = |app: &App| -> Vec<Pack> {
        [Pack::Plain, Pack::Spec, Pack::Presentation, Pack::Omarchy]
            .into_iter()
            .filter(|pack| ticked(app, Command::Skin(Some(*pack))))
            .collect()
    };
    assert!(skins(&app).is_empty());
    press(&mut app, Command::Skin(Some(Pack::Spec)));
    assert_eq!(skins(&app), [Pack::Spec]);
    press(&mut app, Command::Skin(Some(Pack::Omarchy)));
    assert_eq!(skins(&app), [Pack::Omarchy]);
    press(&mut app, Command::Skin(None));
    assert!(skins(&app).is_empty());
    assert!(!ticked(&app, Command::Skin(None)));
    // One language of the two, and a switch as it stands.
    assert_ne!(
        ticked(&app, Command::LanguagePlantUml),
        ticked(&app, Command::LanguageMermaid)
    );
    let outline = ticked(&app, Command::Outline);
    press(&mut app, Command::Outline);
    assert_eq!(ticked(&app, Command::Outline), !outline);
    // A command that is no switch has no mark.
    assert!(!ticked(&app, Command::Save));
}

#[test]
fn skin_packs_go_in_and_out_as_one_step() {
    let mut app = open(&[]);
    let start = app.doc().text();
    press(&mut app, Command::Skin(Some(Pack::Spec)));
    assert!(app.doc().text().contains("skinparam style strictuml"));
    press(&mut app, Command::Skin(Some(Pack::Omarchy)));
    let text = app.doc().text();
    let background = format!("skinparam backgroundColor {}", app.palette.background);
    assert!(text.contains(&background) && !text.contains("strictuml"));
    press(&mut app, Command::Skin(Some(Pack::Omarchy)));
    assert!(app.notice.as_ref().unwrap().contains("in already"));
    act(&mut app, Action::Undo);
    assert!(app.doc().text().contains("strictuml"));
    press(&mut app, Command::Skin(None));
    assert_eq!(app.doc().text(), start);
}

#[test]
fn a_new_font_reaches_every_tab_and_new_ones() {
    let mut app = open(&[]);
    press(&mut app, Command::NewTab);
    let font = Font::with_name("Omaspec Test Mono");
    app.set_font(font);
    assert_eq!((app.font, app.look.font), (font, font));
    press(&mut app, Command::NewTab);
    assert_eq!(app.docs.len(), 3);
}

#[test]
fn closing_the_other_tabs_keeps_unsaved_ones() {
    let mut app = open(&[]);
    press(&mut app, Command::NewTab);
    paste(&mut app, "' changed\n");
    press(&mut app, Command::NewTab);
    press(&mut app, Command::NewTab);
    press(&mut app, Command::CloseOthers);
    assert_eq!((app.docs.len(), app.active), (2, 1));
    assert!(app.docs[0].modified);
}

#[test]
fn folders_on_the_command_line_set_the_folder() {
    let dir = temp_dir("start");
    let file = dir.join("a.puml");
    let start = Start::new(vec![file.clone(), dir.clone()], None);
    assert_eq!(start.files, [file]);
    assert_eq!(start.folder, Some(dir.clone()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_as_asks_before_overwriting_another_file() {
    let dir = temp_dir("save-as");
    let other = dir.join("other.mmd");
    std::fs::write(&other, "pie\n").unwrap();
    let mut app = open(&[]);
    press(&mut app, Command::Save);
    let prompt = app
        .prompt
        .as_ref()
        .expect("an untitled diagram asks for a name");
    assert!(prompt.input.ends_with("/untitled.puml"));

    let _ = app.update(Message::PromptInput(other.display().to_string()));
    let _ = app.update(Message::PromptSubmit);
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "pie\n");
    assert!(app.prompt.as_ref().unwrap().overwrite);
    let _ = app.update(Message::PromptSubmit);
    assert!(app.prompt.is_none());
    assert_eq!(
        std::fs::read_to_string(&other).unwrap(),
        "@startuml\n\n@enduml\n"
    );
    assert_eq!(app.doc().path.as_deref(), Some(other.as_path()));
    assert_eq!(app.doc().name(), "other.mmd");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_as_keeps_its_tab_when_close_is_asked() {
    let dir = temp_dir("save-as-tab");
    let path = dir.join("out.puml");
    let mut app = open(&[]);
    select_all_and_paste(&mut app, "TEXT-A\n");
    press(&mut app, Command::NewTab);
    select_all_and_paste(&mut app, "TEXT-B\n");
    press(&mut app, Command::SaveAs);
    assert!(app.prompt.is_some());
    let _ = app.update(Message::PromptInput(path.display().to_string()));

    press(&mut app, Command::CloseTab);
    press(&mut app, Command::CloseTab);
    assert!(app.prompt.is_some());
    assert_eq!(app.docs.len(), 2);

    let _ = app.update(Message::PromptSubmit);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "TEXT-B\n");
    assert!(app.docs.iter().any(|doc| doc.text() == "TEXT-A\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_the_save_as_tab_does_not_write_another() {
    let dir = temp_dir("save-as-closed");
    let path = dir.join("out.puml");
    let mut app = open(&[]);
    select_all_and_paste(&mut app, "TEXT-A\n");
    press(&mut app, Command::NewTab);
    select_all_and_paste(&mut app, "TEXT-B\n");
    press(&mut app, Command::SaveAs);
    let _ = app.update(Message::PromptInput(path.display().to_string()));
    let index = app.active;

    let _ = app.update(Message::Close(index));
    assert!(app.prompt.is_some());
    let _ = app.update(Message::Close(index));
    assert!(app.prompt.is_none());
    let _ = app.update(Message::PromptSubmit);
    assert!(!path.exists());
    assert_eq!(app.doc().text(), "TEXT-A\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn restore_keeps_unsaved_text_when_the_file_cannot_be_read() {
    let dir = temp_dir("restore-unreadable");
    let path = dir.join("diagram.puml");
    std::fs::create_dir(&path).unwrap();
    let state = dir.join("state");
    let store = Store::at(&state).unwrap().unwrap();
    store
        .save(&Session {
            docs: vec![SavedDoc {
                path: Some(path.clone()),
                text: Some("@startuml\nkept\n@enduml\n".into()),
                language: None,
                line: 1,
                column: 0,
            }],
            ..Session::default()
        })
        .unwrap();
    let app = App::new(Start::default(), Some(store)).0;
    assert!(app.doc().text().contains("kept"), "{}", app.doc().text());
    assert!(!app.doc().on_disk());
    assert_eq!(app.doc().path.as_deref(), Some(path.as_path()));
    let notice = app.notice.as_deref().unwrap_or("");
    assert!(notice.contains("diagram.puml"), "{notice}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unsaved_changes_need_a_second_ask() {
    let mut app = open(&[]);
    press(&mut app, Command::NewTab);
    assert_eq!((app.docs.len(), app.active), (2, 1));
    paste(&mut app, "A -> B\n");

    press(&mut app, Command::CloseTab);
    assert_eq!(app.docs.len(), 2);
    assert!(app.notice.as_ref().unwrap().contains("unsaved"));
    press(&mut app, Command::CloseTab);
    assert_eq!((app.docs.len(), app.active), (1, 0));

    paste(&mut app, "A -> B\n");
    press(&mut app, Command::Quit);
    assert!(app.leaving);
    // Typing on cancels the leaving.
    paste(&mut app, "B -> A\n");
    assert!(!app.leaving);

    // The last tab closed gives way to an empty one.
    press(&mut app, Command::CloseTab);
    press(&mut app, Command::CloseTab);
    assert_eq!(app.docs.len(), 1);
    assert!(!app.doc().modified);
}

#[test]
fn changes_on_disk_reload_clean_documents_only() {
    let dir = temp_dir("disk");
    let (a, b) = (dir.join("a.puml"), dir.join("b.puml"));
    std::fs::write(&a, "@startuml\nA -> B\n@enduml\n").unwrap();
    std::fs::write(&b, "@startuml\nC -> D\n@enduml\n").unwrap();
    let mut app = open(&[a.clone(), b.clone()]);
    let _ = app.update(Message::Select(1));
    paste(&mut app, "' mine\n");

    // Our own save is no change.
    let _ = app.update(Message::Select(0));
    press(&mut app, Command::Save);
    let _ = app.update(Message::Worker(worker::Event::FileChanged(a.clone())));
    due(&mut app, Alarm::File);
    assert_eq!(
        app.notice.as_deref(),
        Some(format!("saved {}", a.display()).as_str())
    );

    std::fs::write(&a, "@startuml\nA -> C\n@enduml\n").unwrap();
    std::fs::write(&b, "@startuml\nC -> E\n@enduml\n").unwrap();
    for file in [&a, &b] {
        let _ = app.update(Message::Worker(worker::Event::FileChanged(file.clone())));
    }
    due(&mut app, Alarm::File);
    assert_eq!(app.docs[0].text(), "@startuml\nA -> C\n@enduml\n");
    assert!(!app.docs[0].modified);
    assert!(app.docs[1].text().contains("' mine") && app.docs[1].modified);
    let notice = app.notice.clone().unwrap();
    assert!(notice.contains("a.puml reloaded") && notice.contains("b.puml changed on disk"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn each_tab_keeps_its_own_diagram() {
    let mut app = open(&[]);
    press(&mut app, Command::NewTab);
    let (first, second) = (app.docs[0].key, app.docs[1].key);
    let _ = app.update(Message::Paper(
        second,
        paper::Message::Viewport(Size::new(600.0, 400.0)),
    ));
    app.docs[1].paper.pretend_requested(1);
    let flow = drawn("flowchart LR\n  A --> B\n", Language::Mermaid);
    let _ = app.update(Message::Worker(worker::Event::Rendered(Box::new(answer(
        second,
        1,
        Ok(flow),
    )))));
    assert!(app.docs[1].paper.diagram.is_some());
    assert!(app.docs[0].paper.diagram.is_none());

    // An answer for a closed tab goes nowhere.
    press(&mut app, Command::CloseTab);
    let late = answer(second, 2, Ok(drawn("pie\n  \"a\": 1\n", Language::Mermaid)));
    let _ = app.update(Message::Worker(worker::Event::Rendered(Box::new(late))));
    assert_eq!(app.doc().key, first);
    assert!(app.doc().paper.diagram.is_none());
}

#[test]
fn a_sequence_is_checked_against_the_state_machines_of_its_folder() {
    let work = temp_dir("specs");
    std::fs::write(
        work.join("door.puml"),
        "@startuml\n[*] --> Closed\nClosed --> Locked : lock\nLocked --> Closed : unlock\n@enduml\n",
    )
    .unwrap();
    let scenario = work.join("scenario.puml");
    std::fs::write(
        &scenario,
        "@startuml\nX -> Door : lock\nX -> Door : lock\n@enduml\n",
    )
    .unwrap();
    let mut app = open(std::slice::from_ref(&scenario));
    assert!(app.doc().findings.is_empty());
    // Without a folder in the sidebar, the file's own folder is its project.
    let root = app.project_of(app.doc()).unwrap();
    assert_eq!(root, std::path::absolute(&work).unwrap());
    // What the read in the background brings.
    let (specs, atlas) = specs::read_project(&root);
    let _ = app.update(Message::Specs(
        root.clone(),
        Arc::new(specs),
        Arc::new(atlas),
    ));
    let found: Vec<(usize, &str)> = app
        .doc()
        .findings
        .iter()
        .map(|f| (f.line, f.message.as_str()))
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, 2);
    assert!(
        found[0].1.contains("Door does not take lock here"),
        "{found:?}"
    );
}

/// Writes headless screenshots of a line drawn by hand when
/// OMASPEC_SNAPSHOT_DIR is set: lit with Alt, its bend as a handle, and a
/// new bend dragged out of another line.
#[test]
fn snapshot_by_hand() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("by-hand");
    let door = "@startuml\ntitle Door\n[*] --> Closed\nClosed --> Opening : open [unlocked]\nClosed --> Locked : lock\nLocked --> Closed : unlock\nOpening --> Open : end position\nOpen --> Closing : close\nClosing --> Closed : end position\nClosing --> Opening : obstacle\n\n' lines by hand (Omaspec)\n' Closing -> Closed at -1.6 0.95, -1.6 0.05\n@enduml\n";
    let file = work.join("door.puml");
    std::fs::write(&file, door).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, door, Language::PlantUml);
    let (at, _) = app.doc().paper.screen_of_line("Closing -> Closed");
    hand(&mut app, paper::Gesture::Hover(Some(at)));
    shoot(&mut app, &dir, "hand-lit");
    let (at, across) = app.doc().paper.screen_of_line("Closed -> Locked");
    hand(&mut app, paper::Gesture::Hover(Some(at)));
    hand(&mut app, paper::Gesture::Press(at));
    hand(&mut app, paper::Gesture::Move(at + across * 70.0));
    shoot(&mut app, &dir, "hand-drag");
}

/// Writes headless screenshots of the list the editor offers when
/// OMASPEC_SNAPSHOT_DIR is set: the events a message may send, and the
/// names and blocks a line may start with.
#[test]
fn snapshot_assist() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("assist-shot");
    let door = "@startuml\ntitle Door\n[*] --> Closed\nClosed --> Opening : open [unlocked]\nClosed --> Locked : lock\nLocked --> Closed : unlock\nOpening --> Open : end position\nOpen --> Closing : close\nClosing --> Closed : end position\n";
    let file = work.join("door.puml");
    std::fs::write(&file, door).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, door, Language::PlantUml);
    act(
        &mut app,
        Action::Move {
            motion: scrive_core::Motion::DocEnd,
            extend: false,
        },
    );
    type_in(&mut app, "Closing --> Opening : ");
    shoot(&mut app, &dir, "assist-events");
    type_in(&mut app, "obstacle\n");
    press(&mut app, Command::Suggest);
    shoot(&mut app, &dir, "assist-line");
}

/// Writes headless screenshots of a box held in place when
/// OMASPEC_SNAPSHOT_DIR is set: lit with Alt, and dragged with the bar
/// where it would go (docs/adr/0021).
#[test]
fn snapshot_held() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("held");
    let door = "@startuml\ntitle Door\n[*] --> Closed\nClosed --> Opening : open [unlocked]\nClosed --> Locked : lock\nLocked --> Closed : unlock\nOpening --> Open : end position\nOpen --> Closing : close\nClosing --> Closed : end position\nClosing --> Opening : obstacle\n@enduml\n";
    let file = work.join("door.puml");
    std::fs::write(&file, door).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, door, Language::PlantUml);
    let locked = app.doc().paper.screen_of_box("Locked");
    let opening = app.doc().paper.screen_of_box("Opening");
    hand(&mut app, paper::Gesture::Hover(Some(locked)));
    shoot(&mut app, &dir, "held-lit");
    hand(&mut app, paper::Gesture::Press(locked));
    let beyond = if locked.x < opening.x { 90.0 } else { -90.0 };
    hand(
        &mut app,
        paper::Gesture::Move(iced::Point::new(opening.x + beyond, opening.y)),
    );
    shoot(&mut app, &dir, "held-drag");
}

/// A coffee machine whose `Brewing` holds three states, for folds.
const BREWER: &str = "@startuml\ntitle Coffee\n[*] --> Ready\nstate Brewing {\n  [*] --> Grinding\n  Grinding --> Heating : ground\n  Heating --> Pouring : hot\n}\nReady --> Grinding : start\nPouring --> Ready : cup full\nBrewing --> Ready : cancel\n@enduml\n";

/// `source` drawn in the active tab with `folds` folded, as the worker
/// draws it: the fold lines after the diagram, the answer on the file.
fn show_folded(app: &mut App, source: &str, folds: &[&str]) {
    let key = app.doc().key;
    let mut text = source.to_owned();
    for name in folds {
        text.push_str(&omaspec_uml::fold::line(name, false));
    }
    let id = app.doc_mut().paper.pretend_next();
    let mut reply = answer(key, id, Ok(drawn(&text, Language::PlantUml)));
    reply.language = Language::PlantUml;
    reply.source = source.into();
    let task = app.doc_mut().paper.rendered(reply);
    run_pane(app, key, task);
}

#[test]
fn a_label_moves_to_the_other_side_of_its_line_from_the_caret() {
    let source = "@startuml\n[*] --> Idle\nIdle --> Busy : go\n@enduml\n";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, source);
    show(&mut app, source, Language::PlantUml);
    // On no line: told so.
    act(&mut app, Action::PlaceCaret(2));
    press(&mut app, Command::LabelSide);
    assert_eq!(
        app.notice.as_deref(),
        Some("no line of the diagram at the caret")
    );
    // On the transition: its label, right of the line, goes left.
    let at = source.find("Idle --> Busy").unwrap() + 3;
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::LabelSide);
    let moved = app.doc().text();
    assert!(
        moved.contains("' lines by hand (Omaspec)\n' Idle -> Busy label left\n@enduml"),
        "{moved}"
    );
    assert!(app.notice.as_deref().unwrap().contains("goes left"));
    // Drawn so, the next press sends it right; a reset gives the side
    // back to the layout.
    show(&mut app, &moved, Language::PlantUml);
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::LabelSide);
    assert!(
        app.doc()
            .text()
            .contains("' Idle -> Busy label right\n@enduml"),
        "{}",
        app.doc().text()
    );
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::ResetLine);
    assert_eq!(app.doc().text(), source);
    assert!(
        app.notice
            .as_deref()
            .unwrap()
            .contains("from the layout again")
    );
}

#[test]
fn a_mermaid_flowchart_label_moves_to_the_other_side() {
    let source = "flowchart TD\n  A -->|go| B\n";
    let work = temp_dir("flow-label-side");
    let file = work.join("flow.mmd");
    std::fs::write(&file, source).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, source, Language::Mermaid);
    let at = source.find("A -->|go| B").unwrap() + 2;
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::LabelSide);
    let moved = app.doc().text();
    assert!(
        moved.contains("%% lines by hand (Omaspec)\n%% A -> B label left"),
        "{moved}"
    );
    show(&mut app, &moved, Language::Mermaid);
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::LabelSide);
    assert!(
        app.doc().text().contains("%% A -> B label right"),
        "{}",
        app.doc().text()
    );
}

#[test]
fn color_the_box_highlights_and_colors_the_clicked_box() {
    let overlaps = |a: iced::Rectangle, b: iced::Rectangle| {
        let cx = a.x + a.width / 2.0;
        let cy = a.y + a.height / 2.0;
        b.x - 4.0 <= cx
            && cx <= b.x + b.width + 4.0
            && b.y - 4.0 <= cy
            && cy <= b.y + b.height + 4.0
    };

    // 1. Zoomed-out state machine: arrows attached to a box must not steal
    //    right-clicks from the box, and a choice diamond whose name appears
    //    inside a longer quoted label (`"Low battery"` vs `battery`) must
    //    still land on its own declaration.
    let drone_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/drone/delivery-drone.puml");
    let drone_src = std::fs::read_to_string(&drone_path).unwrap();
    let mut app = open(std::slice::from_ref(&drone_path));
    show(&mut app, &drone_src, Language::PlantUml);
    let places = app.doc().paper.places();
    for target_name in ["Ready", "CheckWeather", "SensorFault", "battery"] {
        let (_, rect, _) = places
            .iter()
            .find(|(n, _, _)| n == target_name)
            .unwrap_or_else(|| panic!("missing {target_name}"));
        let center = iced::Point::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
        let at = app.doc().paper.to_screen(center);
        let key = app.doc().key;
        let _ = app.update(Message::Paper(
            key,
            paper::Message::Context(at, iced::Point::new(700.0, 200.0)),
        ));
        app.close_menu();
        let bt = app
            .doc()
            .paper
            .breath_target()
            .unwrap_or_else(|| panic!("no highlight for {target_name}"));
        assert!(
            overlaps(bt, *rect) || overlaps(*rect, bt),
            "{target_name}: expected highlight on {rect:?}, got {bt:?}"
        );
        press(&mut app, Command::ColorBox);
        pick_red(&mut app, target_name);
        let key = app.doc().key;
        app.follow_caret(key);
        let bt2 = app.doc().paper.breath_target().expect("still highlighted");
        assert!(
            overlaps(bt2, *rect) || overlaps(*rect, bt2),
            "{target_name} after color: expected {rect:?}, got {bt2:?}"
        );
        act(&mut app, Action::Undo);
    }

    // 2. Substring labels, class member references, duplicate WBS/mindmap
    //    nodes, and multi-line activities sharing a word with another box.
    let box_cases: &[(&str, Language, &str, &str, &str)] = &[
        (
            "puml-state-sub",
            Language::PlantUml,
            "@startuml\nstate \"Order History\" as History\nstate \"Order\" as Order\nHistory --> Order\n@enduml\n",
            "Order",
            "Order",
        ),
        (
            "mmd-state-sub",
            Language::Mermaid,
            "stateDiagram-v2\n  state \"Order History\" as History\n  state \"Order\" as Order\n  History --> Order\n",
            "Order",
            "Order",
        ),
        (
            "puml-class-member",
            Language::PlantUml,
            "@startuml\nclass Order {\n  +customer: Customer\n}\nclass Customer {\n  +name: String\n}\nOrder --> Customer\n@enduml\n",
            "Customer",
            "Customer",
        ),
        (
            "mmd-class-member",
            Language::Mermaid,
            "classDiagram\n  class Order {\n    +Customer customer\n  }\n  class Customer {\n    +String name\n  }\n  Order --> Customer\n",
            "Customer",
            "Customer",
        ),
        (
            "puml-wbs-dup",
            Language::PlantUml,
            "@startwbs\n* Launch\n** Build\n*** Tests\n** Budget\n*** Tests\n@endwbs\n",
            "Tests (2)",
            "Tests",
        ),
        (
            "puml-activity-word-clash",
            Language::PlantUml,
            "@startuml\nstart\npartition Diagram {\n  :Fold the nested state at the caret\n  to its box, or unfold it;\n}\npartition Fold {\n  :Collapse the block;\n}\nstop\n@enduml\n",
            "action-Fold_20_the_20_nested_20_state_20_at_20_the_20_caret_20_to_20_its_20_box_2c__20_or_20_unfold_20_it",
            "Fold the nested state at the caret",
        ),
        (
            "puml-formatted-bullets",
            Language::PlantUml,
            "@startuml\nrectangle \"🔒 <size:16>Identity & auth</size>\\n* SSO and OAuth\" as auth #DDEEDD\n@enduml\n",
            "auth",
            "auth",
        ),
    ];

    for &(case_name, lang, source, place_name, picker_name) in box_cases {
        let work = temp_dir(case_name);
        let ext = if lang == Language::Mermaid {
            "mmd"
        } else {
            "puml"
        };
        let file = work.join(format!("{case_name}.{ext}"));
        std::fs::write(&file, source).unwrap();
        let mut app = open(std::slice::from_ref(&file));
        show(&mut app, source, lang);
        let places = app.doc().paper.places();
        let (_, rect, _) = places
            .iter()
            .find(|(n, _, _)| n == place_name)
            .unwrap_or_else(|| panic!("{case_name}: missing {place_name}"));
        let center = iced::Point::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
        let at = app.doc().paper.to_screen(center);
        let key = app.doc().key;
        let _ = app.update(Message::Paper(
            key,
            paper::Message::Context(at, iced::Point::new(700.0, 200.0)),
        ));
        app.close_menu();
        let bt = app
            .doc()
            .paper
            .breath_target()
            .unwrap_or_else(|| panic!("{case_name}: no highlight for {place_name}"));
        assert!(
            overlaps(bt, *rect) || overlaps(*rect, bt),
            "{case_name}: expected highlight on {rect:?}, got {bt:?}"
        );
        press(&mut app, Command::ColorBox);
        pick_red(&mut app, picker_name);
        let key = app.doc().key;
        app.follow_caret(key);
        let bt2 = app
            .doc()
            .paper
            .breath_target()
            .unwrap_or_else(|| panic!("{case_name}: lost highlight after color"));
        assert!(
            overlaps(bt2, *rect) || overlaps(*rect, bt2),
            "{case_name} after color: expected {rect:?}, got {bt2:?}"
        );
    }

    // 3. Sequence and timing substring labels (`"API Gateway"` vs `"API"`,
    //    `"Web Browser"` vs `"Web"`).
    for (name, source, label, expected_target) in [
        (
            "seq-sub",
            "@startuml\nparticipant \"API Gateway\" as GW\nparticipant \"API\" as API\nGW -> API : API\n@enduml\n",
            "API",
            "API",
        ),
        (
            "timing-sub",
            "@startuml\nrobust \"Web Browser\" as WB\nconcise \"Web\" as W\n@0\nWB is Idle\nW is Idle\n@enduml\n",
            "Web",
            "W",
        ),
    ] {
        let mut app = open(&[]);
        select_all_and_paste(&mut app, source);
        show(&mut app, source, Language::PlantUml);
        let at = app.doc().paper.screen_of(label);
        let key = app.doc().key;
        let _ = app.update(Message::Paper(
            key,
            paper::Message::Context(at, iced::Point::new(700.0, 200.0)),
        ));
        app.close_menu();
        press(&mut app, Command::ColorBox);
        pick_red(&mut app, expected_target);
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|n| n.starts_with(&format!("{expected_target} colored"))),
            "{name}: {:?}",
            app.notice
        );
    }

    // 4. Non-colorable activity decision diamond does not open a broken picker.
    let act_src = "@startuml\nstart\nif (Card?) then (yes)\n  :Charge;\nendif\nstop\n@enduml\n";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, act_src);
    show(&mut app, act_src, Language::PlantUml);
    let at = app.doc().paper.screen_of("Card?");
    let key = app.doc().key;
    let _ = app.update(Message::Paper(
        key,
        paper::Message::Context(at, iced::Point::new(700.0, 200.0)),
    ));
    app.close_menu();
    press(&mut app, Command::ColorBox);
    assert!(app.picker.is_none());
}

#[test]
fn color_the_box_finds_aliases_and_formatted_labels() {
    // Alias on a state whose display text differs from its alias (and uses <color:...>).
    let puml = "@startuml\nstate \"<color:'red'>Apps running</color>\" as Running\n[*] --> Running\n@enduml\n";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, puml);
    show(&mut app, puml, Language::PlantUml);
    let at = puml.rfind("Running").unwrap() + 2;
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::ColorBox);
    pick_red(&mut app, "Running");
    assert!(
        app.doc().text().contains(&format!("as Running {RED}\n")),
        "{:?}",
        app.doc().text()
    );

    // Flowchart node with <color:red> label, caret on the node ID.
    let flow = "flowchart TD\n  A[\"<color:red>Start</color>\"] --> B[End]\n";
    let work = temp_dir("color-flow-alias");
    let file = work.join("flow.mmd");
    std::fs::write(&file, flow).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, flow, Language::Mermaid);
    let at = flow.find("A[\"").unwrap();
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::ColorBox);
    pick_red(&mut app, "A");
    assert_eq!(app.doc().text(), format!("{flow}  style A fill:{RED}\n"));
}

#[test]
fn a_box_takes_a_color_of_the_window_from_the_caret() {
    let source = "@startuml\n[*] --> Idle\nIdle --> Busy : go\n@enduml\n";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, source);
    show(&mut app, source, Language::PlantUml);
    // Nowhere near a box: told so.
    act(&mut app, Action::PlaceCaret(2));
    press(&mut app, Command::ColorBox);
    assert!(app.picker.is_none());
    assert!(app.notice.as_deref().unwrap().starts_with("put the caret"));
    // On Busy: the window's colors, and none.
    let at = source.find("Busy").unwrap() + 1;
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::ColorBox);
    let picker = app.picker.as_ref().expect("the colors");
    assert_eq!(picker.kind, Kind::Colors);
    let labels: Vec<String> = picker.visible().map(|(_, i)| i.label.clone()).collect();
    for label in ["Busy: Yellow", "Busy: no color of its own"] {
        assert!(labels.iter().any(|l| l == label), "{labels:?}");
    }
    let red = RED;
    pick_red(&mut app, "Busy");
    assert!(app.picker.is_none());
    assert_eq!(
        app.doc().text(),
        format!("@startuml\n[*] --> Idle\nstate Busy {red}\nIdle --> Busy : go\n@enduml\n")
    );
    assert!(app.notice.as_deref().unwrap().contains("Ctrl+Z undoes it"));
    // One step back is the source as it was; done again, no color takes
    // the declaration's color away.
    act(&mut app, Action::Undo);
    assert_eq!(app.doc().text(), source);
    act(&mut app, Action::Redo);
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::ColorBox);
    let none = app
        .picker
        .as_ref()
        .unwrap()
        .visible()
        .position(|(_, i)| i.label.ends_with("no color of its own"))
        .unwrap();
    let _ = app.update(Message::PickerClick(none));
    assert_eq!(
        app.doc().text(),
        "@startuml\n[*] --> Idle\nstate Busy\nIdle --> Busy : go\n@enduml\n"
    );
}

/// The fixed red, as the color picker writes it.
const RED: &str = "#e5484d";

/// Red in the color picker, picked for the box `name`.
fn pick_red(app: &mut App, name: &str) {
    let label = format!("{name}: Red");
    let at = app
        .picker
        .as_ref()
        .expect("the colors")
        .visible()
        .position(|(_, i)| i.label == label && i.hint == RED)
        .unwrap();
    let _ = app.update(Message::PickerClick(at));
}

/// In the window a look's skin stands before the source that is drawn:
/// the lines a drawer ties words to are the file's all the same, so a
/// divider named as a participant is found on its own line.
#[test]
fn words_tied_to_a_line_are_tied_to_the_file_s_line_under_a_look() {
    let source = "@startuml\nparticipant Shop\nparticipant Payment\nShop -> Payment : total\n== Payment ==\nShop -> Payment : charge\n@enduml\n";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, source);
    show(&mut app, source, Language::PlantUml);
    let mut lines: Vec<Option<usize>> = app
        .doc()
        .paper
        .labels()
        .into_iter()
        .filter(|(text, ..)| text == "Payment")
        .map(|(.., line)| line)
        .collect();
    lines.sort_unstable();
    // The head and the foot on the declaration, the divider on its line.
    assert_eq!(lines, [Some(2), Some(2), Some(4)]);
}

/// Words drawn over a bar of a lifeline are found before the bar: a click
/// on a note that lies on one lands on the note's line.
#[test]
fn words_over_a_bar_are_found_before_the_bar() {
    let source =
        "@startuml\nA -> B : go\nactivate B\nnote over B : working\ndeactivate B\n@enduml\n";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, source);
    show(&mut app, source, Language::PlantUml);
    let at = app.doc().paper.screen_of("working");
    let _ = app.land_on(at).unwrap();
    assert_eq!(app.caret_in_source().1, 3);
    // On the bar alone, under the note: the line that opens it.
    let bar = app.doc().paper.screen_of_shape(2);
    let under = iced::Point::new(bar.x, at.y + (at.y - bar.y).abs() + 24.0);
    if app.doc().paper.shape_at(under).is_some() {
        let _ = app.land_on(under).unwrap();
        assert_eq!(app.caret_in_source().1, 2);
    }
}

/// The right mouse button on a bar of a lifeline puts the caret on the
/// line that opens it, and the color picked there is the bar's: after the
/// participant of an `activate`, after the `++` of a message.
#[test]
fn a_bar_on_a_lifeline_takes_a_color_from_the_diagram() {
    let source = "@startuml\nUser -> A : work\nactivate A\nA -> B ++ : ask\nB --> A -- : done\ndeactivate A\n@enduml\n";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, source);
    show(&mut app, source, Language::PlantUml);
    let key = app.doc().key;
    for (line, name, written) in [
        (2, "the bar on A", "\nactivate A #e5484d\n"),
        (
            3,
            "the bar this message opens",
            "\nA -> B ++ #e5484d : ask\n",
        ),
    ] {
        let at = app.doc().paper.screen_of_shape(line);
        let _ = app.update(Message::Paper(
            key,
            paper::Message::Context(at, iced::Point::new(700.0, 200.0)),
        ));
        app.close_menu();
        press(&mut app, Command::ColorBox);
        pick_red(&mut app, name);
        assert!(app.doc().text().contains(written), "{}", app.doc().text());
        let drawn = app.doc().text();
        show(&mut app, &drawn, Language::PlantUml);
    }
}

#[test]
fn a_box_of_any_diagram_takes_a_color() {
    // A WBS: the node on the caret's line.
    let wbs = "@startwbs\n* Launch\n** Build\n*** Tests\n** Budget\n*** Tests\n@endwbs\n";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, wbs);
    show(&mut app, wbs, Language::PlantUml);
    let at = wbs.rfind("Tests").unwrap() + 2;
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::ColorBox);
    pick_red(&mut app, "Tests");
    let colored = format!(
        "@startwbs\n* Launch\n** Build\n*** Tests\n** Budget\n***[{}] Tests\n@endwbs\n",
        RED
    );
    assert_eq!(app.doc().text(), colored);
    // A scenario: the participant the caret is on.
    let scenario = "@startuml\nAlice -> Bob : hi\n@enduml\n";
    select_all_and_paste(&mut app, scenario);
    show(&mut app, scenario, Language::PlantUml);
    let at = scenario.find("Bob").unwrap() + 1;
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::ColorBox);
    pick_red(&mut app, "Bob");
    assert_eq!(
        app.doc().text(),
        format!(
            "@startuml\nparticipant Alice\nparticipant Bob {}\nAlice -> Bob : hi\n@enduml\n",
            RED
        )
    );
    // A Mermaid flowchart with a decision.
    let flow = "flowchart TD\n  A[Start] --> B{Ok?}\n";
    let work = temp_dir("color-flow");
    let file = work.join("flow.mmd");
    std::fs::write(&file, flow).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, flow, Language::Mermaid);
    let at = flow.find("Ok?").unwrap() + 1;
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::ColorBox);
    pick_red(&mut app, "B");
    assert_eq!(app.doc().text(), format!("{flow}  style B fill:{}\n", RED));
    // Where the language has no way to, it says so.
    let mermaid = "sequenceDiagram\n  Alice->>Bob: hi\n";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, mermaid);
    let key = app.doc().key;
    due(&mut app, Alarm::Lint(key));
    show(&mut app, mermaid, Language::Mermaid);
    act(&mut app, Action::PlaceCaret(20));
    press(&mut app, Command::ColorBox);
    assert!(app.picker.is_none());
    assert_eq!(
        app.notice.as_deref(),
        Some("Mermaid writes no color for one box of a sequence diagram")
    );
}

#[test]
fn a_branch_of_a_tree_folds_from_the_caret() {
    let wbs = "@startwbs\n* Launch\n** Build\n*** Tests\n** Budget\n*** Tests\n@endwbs\n";
    let work = temp_dir("fold-tree");
    let file = work.join("launch.puml");
    std::fs::write(&file, wbs).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, wbs, Language::PlantUml);
    let at = wbs.find("Budget").unwrap() + 2;
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::FoldBox);
    assert_eq!(app.notice.as_deref(), Some("Budget folded"));
    assert_eq!(app.doc().paper.folded(), ["Budget"]);
    show_folded(&mut app, wbs, &["Budget"]);
    let map = &app.doc().paper.diagram.as_ref().unwrap().drawn.map;
    let names: Vec<&str> = map.places.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names.iter().filter(|n| n.starts_with("Tests")).count(),
        1,
        "{names:?}"
    );
    assert_eq!(app.doc().text(), wbs);
    // The same caret unfolds it while the fold still glides: only the
    // buttons wait for the boxes, the caret does not.
    assert!(app.doc().paper.fading().is_some(), "the fold glides");
    press(&mut app, Command::FoldBox);
    assert_eq!(app.notice.as_deref(), Some("Budget unfolded"));
    show(&mut app, wbs, Language::PlantUml);
    // The second of two boxes with the same words is itself.
    let at = wbs.rfind("Tests").unwrap() + 2;
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::FoldBox);
    assert_eq!(
        app.notice.as_deref(),
        Some("Tests (2) holds nothing to fold")
    );
}

#[test]
fn an_object_of_a_json_diagram_folds_from_the_caret() {
    let json = "@startjson\n{\n  \"name\": \"Omaspec\",\n  \"window\": {\"width\": 1280, \"height\": 800}\n}\n@endjson\n";
    let work = temp_dir("fold-json");
    let file = work.join("settings.puml");
    std::fs::write(&file, json).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, json, Language::PlantUml);
    let map = &app.doc().paper.diagram.as_ref().unwrap().drawn.map;
    let window = map.places.iter().find(|p| p.name == "window").unwrap();
    assert!(window.frame && window.fixed, "{window:?}");
    let at = json.find("window").unwrap() + 2;
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::FoldBox);
    assert_eq!(app.notice.as_deref(), Some("window folded"));
    assert_eq!(app.doc().paper.folded(), ["window"]);
    show_folded(&mut app, json, &["window"]);
    let map = &app.doc().paper.diagram.as_ref().unwrap().drawn.map;
    let folded = map.places.iter().find(|p| p.name == "window").unwrap();
    assert!(!folded.frame, "a folded object is no frame: {folded:?}");
    assert_eq!(app.doc().text(), json, "the file never says so");
}

#[test]
fn a_key_deeper_down_folds_what_it_holds_not_the_card_around_it() {
    let json =
        "@startjson\n{\n  \"a\": {\n    \"b\": {\"c\": 1},\n    \"d\": 2\n  }\n}\n@endjson\n";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, json);
    show(&mut app, json, Language::PlantUml);
    let at = json.find("\"b\"").unwrap() + 1;
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::FoldBox);
    assert_eq!(app.notice.as_deref(), Some("a/b folded"));
}

/// Each drawer that marks its parts marks them in every picture, and only
/// those have any (docs/adr/0029, 0037): a kind renamed in the classifier
/// must not stop it.
#[test]
fn the_drawers_that_mark_parts_mark_them() {
    let marks =
        |source: &str, language: Language| crate::paper::testing::drawn(source, language).parts;
    for (source, language) in [
        ("@startuml\n[*] --> A\n@enduml\n", Language::PlantUml),
        ("@startuml\nclass A\n@enduml\n", Language::PlantUml),
        ("@startuml\nstart\n:a;\nstop\n@enduml\n", Language::PlantUml),
        ("@startmindmap\n* A\n@endmindmap\n", Language::PlantUml),
        ("@startwbs\n* A\n@endwbs\n", Language::PlantUml),
        ("@startjson\n{\"a\": 1}\n@endjson\n", Language::PlantUml),
        ("@startyaml\na: 1\n@endyaml\n", Language::PlantUml),
        ("stateDiagram-v2\n[*] --> A\n", Language::Mermaid),
        ("classDiagram\nclass A\n", Language::Mermaid),
        ("flowchart LR\nA --> B\n", Language::Mermaid),
        ("mindmap\n  A\n", Language::Mermaid),
        ("gitGraph\n  commit\n", Language::Mermaid),
    ] {
        assert!(marks(source, language), "{source}");
    }
    for (source, language) in [
        ("@startuml\nA -> B\n@enduml\n", Language::PlantUml),
        (
            "@startgantt\n[A] lasts 1 day\n@endgantt\n",
            Language::PlantUml,
        ),
        ("sequenceDiagram\nA->>B: hi\n", Language::Mermaid),
        ("pie\n\"a\": 1\n", Language::Mermaid),
        // A title is a part of the frame, which every picture has: no box.
        ("@startuml\ntitle T\nA -> B\n@enduml\n", Language::PlantUml),
        (
            "@startgantt\ntitle T\n[A] lasts 1 day\n@endgantt\n",
            Language::PlantUml,
        ),
    ] {
        assert!(!marks(source, language), "{source}");
    }
}

#[test]
fn only_a_json_or_yaml_diagram_is_asked_for_nested() {
    let json = "@startjson\n{\"a\": 1}\n@endjson\n";
    let state = "@startuml\n[*] --> A\n@enduml\n";
    let nested = crate::worker::Views {
        nested: true,
        table: false,
        orbit: false,
    };
    assert!(
        crate::worker::folded(json, Language::PlantUml, &[], nested).contains("layout (Omaspec)")
    );
    // A state machine is never asked for nested.
    assert_eq!(
        crate::worker::folded(state, Language::PlantUml, &[], nested),
        state
    );
    // Only a state machine is asked for its table.
    let table = crate::worker::Views {
        nested: false,
        table: true,
        orbit: false,
    };
    assert_eq!(
        crate::worker::folded(json, Language::PlantUml, &[], table),
        json
    );
    assert!(
        crate::worker::folded(
            "stateDiagram-v2\n[*] --> A\n",
            Language::Mermaid,
            &[],
            table
        )
        .ends_with("%% view (Omaspec) table\n")
    );
    // A document's JSON is drawn nested too.
    let doc = "# Notes\n\n```plantuml\n@startjson\n{\"a\": {\"b\": 1}}\n@endjson\n```\n";
    let mut renderer = omaspec_render::Renderer::new(&omaspec_render::Config {
        java_fallback: false,
        ..omaspec_render::Config::default()
    });
    let tree = renderer.render_document_with(doc, None, false).unwrap();
    let nested = renderer.render_document_with(doc, None, true).unwrap();
    assert!(tree.svg.contains("stroke-dasharray"));
    assert!(!nested.svg.contains("stroke-dasharray"), "{}", nested.svg);
}

#[test]
fn the_edit_menu_has_what_the_editor_has_on_its_keys() {
    let source = "@startuml\n[*] --> Idle\n@enduml\n";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, source);
    // Select all and cut empty the tab; undo brings the text back, redo
    // takes it again.
    press(&mut app, Command::SelectAll);
    press(&mut app, Command::Cut);
    assert_eq!(app.doc().text(), "");
    press(&mut app, Command::Undo);
    assert_eq!(app.doc().text(), source);
    press(&mut app, Command::Redo);
    assert_eq!(app.doc().text(), "");
    // What the clipboard holds goes in at the caret.
    let _ = app.update(Message::Pasted(Some("A -> B\n".into())));
    assert_eq!(app.doc().text(), "A -> B\n");
    let _ = app.update(Message::Pasted(None));
    assert_eq!(app.doc().text(), "A -> B\n");
    // Each has its place in the Edit menu, the three of the clipboard in
    // the editor's own menu too.
    for command in [
        Command::Undo,
        Command::Redo,
        Command::Cut,
        Command::Copy,
        Command::Paste,
        Command::SelectAll,
    ] {
        let entry = table::TABLE
            .iter()
            .find(|e| e.command == command)
            .unwrap_or_else(|| panic!("{command:?}"));
        assert_eq!(entry.menu, Some(table::Menu::Edit), "{command:?}");
    }
}

#[test]
fn the_project_is_checked_and_a_name_s_uses_are_listed() {
    let work = temp_dir("places");
    std::fs::write(work.join("omaspec-project.toml"), "").unwrap();
    let machine = work.join("door.puml");
    std::fs::write(
        &machine,
        "@startuml\n[*] --> Closed\nClosed --> Open : push\n@enduml\n",
    )
    .unwrap();
    let broken = work.join("broken.puml");
    std::fs::write(&broken, "@startuml\nalt ok\nA -> B\n@enduml\n").unwrap();
    let mut app = open(std::slice::from_ref(&machine));
    // The findings of every saved diagram, each a line to go to.
    press(&mut app, Command::CheckProject);
    let picker = app.picker.as_ref().expect("the findings");
    assert_eq!(picker.kind, Kind::Places);
    let labels: Vec<String> = picker.visible().map(|(_, i)| i.label.clone()).collect();
    assert!(
        labels.iter().any(|l| l.starts_with("broken.puml:2: ")),
        "{labels:?}"
    );
    let _ = app.update(Message::PickerClick(0));
    assert_eq!(app.doc().path.as_deref(), Some(broken.as_path()));
    // Where a state is used: its own machine names it twice.
    let index = app.open_doc(&machine).unwrap();
    app.active = index;
    let text = app.doc().text();
    let at = text.find("Closed").unwrap() + 2;
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::ShowUses);
    let picker = app.picker.as_ref().expect("the uses");
    let labels: Vec<String> = picker.visible().map(|(_, i)| i.label.clone()).collect();
    assert_eq!(labels.len(), 2, "{labels:?}");
    assert!(
        labels.iter().all(|l| l.starts_with("door.puml:")),
        "{labels:?}"
    );
}

#[test]
fn find_in_this_file_leaves_the_other_tabs_out() {
    let work = temp_dir("find-here");
    let (door, lamp) = (work.join("door.puml"), work.join("lamp.puml"));
    std::fs::write(&door, "@startuml\n[*] --> Closed\n@enduml\n").unwrap();
    std::fs::write(&lamp, "@startuml\n[*] --> Closed\nClosed --> On\n@enduml\n").unwrap();
    let mut app = open(&[door.clone(), lamp]);
    let index = app.open_doc(&door).unwrap();
    app.active = index;
    assert_eq!(
        shortcut(&Key::Character("f".into()), Modifiers::CTRL, Mode::Editing),
        Some(Command::Find)
    );
    press(&mut app, Command::Find);
    let _ = app.update(Message::PickerInput("Closed".into()));
    let hits = app.picker.as_ref().unwrap().visible().count();
    assert_eq!(hits, 1, "this file's alone");
    let _ = app.update(Message::Command(Command::Cancel));
    press(&mut app, Command::FindAll);
    let _ = app.update(Message::PickerInput("Closed".into()));
    assert_eq!(app.picker.as_ref().unwrap().visible().count(), 3);
}

#[test]
fn the_files_opened_last_are_offered_again() {
    let work = temp_dir("recent");
    let (door, lamp) = (work.join("door.puml"), work.join("lamp.puml"));
    for file in [&door, &lamp] {
        std::fs::write(file, "@startuml\n[*] --> Closed\n@enduml\n").unwrap();
    }
    let mut app = open(std::slice::from_ref(&door));
    app.open_doc(&lamp).unwrap();
    // The newest first; the session keeps them.
    assert_eq!(app.session().recent, [lamp.clone(), door.clone()]);
    // One that is gone is not offered.
    std::fs::remove_file(&lamp).unwrap();
    press(&mut app, Command::OpenRecent);
    let picker = app.picker.as_ref().expect("the files");
    let labels: Vec<String> = picker.visible().map(|(_, i)| i.label.clone()).collect();
    assert_eq!(labels, ["door.puml"]);
}

#[test]
fn the_history_lists_the_commits_with_what_each_changed() {
    let found = vec![
        crate::history::Past {
            rev: "1a2b3c4d5e6f".into(),
            label: "1a2b3c4 2026-11-05 a door that locks".into(),
            changed: "2 changes in behavior".into(),
        },
        crate::history::Past {
            rev: "0f0f0f0f0f0f".into(),
            label: "0f0f0f0 2026-11-01 first".into(),
            changed: "no change in behavior".into(),
        },
    ];
    let mut app = open(&[]);
    let key = app.doc().key;
    // An unsaved tab has none.
    press(&mut app, Command::History);
    assert!(app.notice.as_deref().unwrap().contains("once it is saved"));
    let _ = app.update(Message::Past(key, Ok(found)));
    let picker = app.picker.as_ref().expect("the commits");
    let rows: Vec<(String, String)> = picker
        .visible()
        .map(|(_, i)| (i.label.clone(), i.hint.clone()))
        .collect();
    assert_eq!(rows[0].1, "2 changes in behavior");
    assert!(rows[1].0.ends_with("first"));
    let _ = app.update(Message::Command(Command::Cancel));
    let _ = app.update(Message::Past(key, Ok(Vec::new())));
    assert!(app.picker.is_none());
    assert!(app.notice.as_deref().unwrap().starts_with("no commit"));
}

#[test]
fn a_container_folds_from_the_caret_and_unfolds_with_a_click() {
    let work = temp_dir("fold");
    let file = work.join("coffee.puml");
    std::fs::write(&file, BREWER).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, BREWER, Language::PlantUml);
    let key = app.doc().key;
    // The caret on the container's name folds it.
    let at = BREWER.find("Brewing {").unwrap() + 2;
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::FoldBox);
    assert_eq!(app.doc().paper.folded(), ["Brewing"]);
    // The menus say what the command does now.
    let words = |app: &App, command: Command| {
        let entry = table::TABLE.iter().find(|e| e.command == command).unwrap();
        app.menu_words(entry)
    };
    assert_eq!(
        words(&app, Command::FoldBox),
        "Fold or unfold this container"
    );
    assert_eq!(words(&app, Command::FocusBox), "Focus on this box");
    assert_eq!(app.notice.as_deref(), Some("Brewing folded"));
    show_folded(&mut app, BREWER, &["Brewing"]);
    // Drawn as a box: its states are gone, a line to one ends on it.
    let map = &app.doc().paper.diagram.as_ref().unwrap().drawn.map;
    let names: Vec<&str> = map.places.iter().map(|p| p.name.as_str()).collect();
    assert!(
        names.contains(&"Brewing") && !names.contains(&"Grinding"),
        "{names:?}"
    );
    assert!(
        map.wires
            .iter()
            .any(|w| w.key.from == "Ready" && w.key.to == "Brewing"),
        "{:?}",
        map.wires.iter().map(|w| &w.key).collect::<Vec<_>>()
    );
    // The file is as it was.
    assert_eq!(app.doc().text(), BREWER);
    // A click on the folded box unfolds it, and the diagram is drawn again.
    let _ = app.update(Message::Paper(
        key,
        paper::Message::Unfold("Brewing".into()),
    ));
    assert!(app.doc().paper.folded().is_empty());
    show(&mut app, BREWER, Language::PlantUml);
    // A play opens every fold first.
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::FoldBox);
    assert_eq!(app.doc().paper.folded(), ["Brewing"]);
    press(&mut app, Command::Play);
    assert!(app.doc().paper.folded().is_empty());
    assert_eq!(app.play_when_drawn, Some(key));
    // Nothing to fold at a state that holds none.
    let at = BREWER.find("Ready").unwrap();
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::FoldBox);
    assert_eq!(app.notice.as_deref(), Some("Ready holds nothing to fold"));
}

#[test]
fn the_focus_takes_a_box_and_follows_the_caret() {
    let work = temp_dir("focus");
    let file = work.join("coffee.puml");
    std::fs::write(&file, BREWER).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, BREWER, Language::PlantUml);
    let key = app.doc().key;
    let ready = app.doc().paper.screen_of_box("Ready");
    let _ = app.update(Message::Paper(key, paper::Message::FocusAt(ready)));
    assert_eq!(app.doc().paper.focused(), Some("Ready"));
    // The caret on another state's name takes the focus there.
    let at = BREWER.find("Heating --> Pouring").unwrap() + 1;
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    app.follow_caret(key);
    assert_eq!(app.doc().paper.focused(), Some("Heating"));
    // The command ends it; Shift and a click on paper as well.
    press(&mut app, Command::FocusBox);
    assert_eq!(app.doc().paper.focused(), None);
    press(&mut app, Command::FocusBox);
    assert_eq!(app.doc().paper.focused(), Some("Heating"));
    let _ = app.update(Message::Paper(
        key,
        paper::Message::FocusAt(iced::Point::new(2.0, 2.0)),
    ));
    assert_eq!(app.doc().paper.focused(), None);
}

/// Writes headless screenshots of folds and of the focus when
/// OMASPEC_SNAPSHOT_DIR is set (docs/adr/0024): a container folded to its
/// box, and the focus on one state.
#[test]
fn snapshot_fold_and_focus() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("fold-shots");
    let file = work.join("coffee.puml");
    std::fs::write(&file, BREWER).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, BREWER, Language::PlantUml);
    let key = app.doc().key;
    let heating = app.doc().paper.screen_of_box("Heating");
    let _ = app.update(Message::Paper(key, paper::Message::FocusAt(heating)));
    shoot(&mut app, &dir, "focus");
    let _ = app.update(Message::Paper(key, paper::Message::FocusAt(heating)));
    let _ = app.update(Message::Paper(key, paper::Message::Fold("Brewing".into())));
    show_folded(&mut app, BREWER, &["Brewing"]);
    shoot(&mut app, &dir, "folded");
}

/// Writes headless screenshots of the focus when OMASPEC_SNAPSHOT_DIR is
/// set: a flowchart's box between two diamonds, in the file's own colors
/// on a white card and in the theme's, and a state of a machine drawn by
/// hand. Each box comes through the veil in its own shape.
#[test]
fn snapshot_focus_looks() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("focus-shots");
    let friday = include_str!("../../../../examples/gallery/friday.mmd");
    let file = work.join("friday.mmd");
    std::fs::write(&file, friday).unwrap();
    for (colors, name) in [(false, "focus-flow-file"), (true, "focus-flow-theme")] {
        let mut app = open(std::slice::from_ref(&file));
        follow_theme(&mut app, colors);
        show(&mut app, friday, Language::Mermaid);
        let key = app.doc().key;
        let buddy = app.doc().paper.screen_of_box("Buddy");
        let _ = app.update(Message::Paper(key, paper::Message::FocusAt(buddy)));
        assert!(
            app.doc()
                .paper
                .lit()
                .is_some_and(|lit| lit.outlines.iter().all(Option::is_some)),
            "each box in its own shape"
        );
        shoot(&mut app, &dir, name);
    }
    let elevator = include_str!("../../../../examples/gallery/elevator.puml");
    let sketched = elevator.replacen("@startuml\n", "@startuml\nskinparam handwritten true\n", 1);
    let file = work.join("elevator.puml");
    std::fs::write(&file, &sketched).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    follow_theme(&mut app, false);
    show(&mut app, &sketched, Language::PlantUml);
    let key = app.doc().key;
    let moving = app.doc().paper.screen_of_box("Moving");
    let _ = app.update(Message::Paper(key, paper::Message::FocusAt(moving)));
    shoot(&mut app, &dir, "focus-sketch");
    // Nearer, on a choice and on a small state.
    let small = "@startuml\nskinparam handwritten true\nstate Check <<choice>>\n[*] --> Idle\nIdle --> Check : call\nCheck --> Closing : [doors open]\nCheck --> Moving : [doors closed]\nClosing --> Moving : closed\n@enduml\n";
    let file = work.join("small.puml");
    std::fs::write(&file, small).unwrap();
    for name in ["Check", "Closing"] {
        let mut app = open(std::slice::from_ref(&file));
        follow_theme(&mut app, false);
        show(&mut app, small, Language::PlantUml);
        let key = app.doc().key;
        let at = app.doc().paper.screen_of_box(name);
        let _ = app.update(Message::Paper(key, paper::Message::FocusAt(at)));
        shoot(&mut app, &dir, &format!("focus-sketch-{name}"));
    }
}

/// Writes a headless screenshot of the focus at a small zoom when
/// OMASPEC_SNAPSHOT_DIR is set: a large machine in a small window, where a
/// lit line is still three quarters of a pixel wide.
#[test]
fn snapshot_focus_small() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("focus-small");
    let elevator = include_str!("../../../../examples/gallery/elevator.puml");
    let file = work.join("elevator.puml");
    std::fs::write(&file, elevator).unwrap();
    for (colors, name) in [(false, "focus-small-file"), (true, "focus-small-theme")] {
        let mut app = open(std::slice::from_ref(&file));
        follow_theme(&mut app, colors);
        show(&mut app, elevator, Language::PlantUml);
        let key = app.doc().key;
        let at = app.doc().paper.screen_of_box("Moving");
        let _ = app.update(Message::Paper(key, paper::Message::FocusAt(at)));
        shoot_at(&mut app, &dir, name, Size::new(760.0, 360.0));
    }
}

/// Writes headless screenshots of a sequence diagram scrolled past its
/// participants when OMASPEC_SNAPSHOT_DIR is set: each participant on its
/// way to a pill at the top of the pane, and there, what scrolls by seen
/// between them.
#[test]
fn snapshot_heads() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("heads");
    let checkout = include_str!("../../../../examples/gallery/checkout.puml");
    let file = work.join("checkout.puml");
    std::fs::write(&file, checkout).unwrap();
    for (colors, name) in [(false, "heads-file"), (true, "heads-theme")] {
        let mut app = open(std::slice::from_ref(&file));
        follow_theme(&mut app, colors);
        show(&mut app, checkout, Language::PlantUml);
        let key = app.doc().key;
        let at = app.doc().paper.screen_of("Cart");
        let _ = app.update(Message::Paper(key, paper::Message::ZoomAt(2.6, at)));
        // On their way, half there, and pills.
        for (step, by) in [-270.0, -40.0, -120.0].into_iter().enumerate() {
            let _ = app.update(Message::Paper(
                key,
                paper::Message::Pan(iced::Vector::new(0.0, by)),
            ));
            shoot_at(
                &mut app,
                &dir,
                &format!("{name}-{step}"),
                Size::new(1920.0, 1080.0),
            );
        }
    }
}

/// An activity diagram takes the focus (docs/adr/0029): an action, the
/// test before it and the bar after it come through the veil in their own
/// shapes, with the lines between them.
#[test]
fn an_activity_diagram_takes_the_focus() {
    let work = temp_dir("activity-focus");
    let release = include_str!("../../../../examples/release.puml");
    let file = work.join("release.puml");
    std::fs::write(&file, release).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, release, Language::PlantUml);
    let key = app.doc().key;
    let at = app.doc().paper.screen_of_box("action-Publish_20_packages");
    let _ = app.update(Message::Paper(key, paper::Message::FocusAt(at)));
    let lit = app.doc().paper.lit().expect("the action is in focus");
    let mut around: Vec<&str> = lit.neighbors.iter().map(|s| s.name.as_str()).collect();
    around.sort_unstable();
    assert_eq!(around, ["bar", "test-all_20_green_3f_"]);
    assert_eq!(lit.lines.len(), 2);
    assert_eq!(lit.words.len(), 1, "`yes`, beside the line from the test");
    assert!(
        lit.outlines.iter().all(Option::is_some),
        "each in its own shape: {:?}",
        lit.parts
    );
}

/// Writes headless screenshots of an activity diagram when
/// OMASPEC_SNAPSHOT_DIR is set: the focus on an action, in the file's own
/// colors and in the theme's, and its boxes on their way after a step was
/// written into it.
#[test]
fn snapshot_activity() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("activity-shots");
    let release = include_str!("../../../../examples/release.puml");
    let file = work.join("release.puml");
    std::fs::write(&file, release).unwrap();
    for (colors, name) in [
        (false, "activity-focus-file"),
        (true, "activity-focus-theme"),
    ] {
        let mut app = open(std::slice::from_ref(&file));
        follow_theme(&mut app, colors);
        show(&mut app, release, Language::PlantUml);
        let key = app.doc().key;
        let at = app.doc().paper.screen_of_box("action-Publish_20_packages");
        let _ = app.update(Message::Paper(key, paper::Message::FocusAt(at)));
        shoot(&mut app, &dir, name);
    }
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, release, Language::PlantUml);
    app.doc_mut().paper.send(paper::Message::Faded);
    let longer = release.replace(
        ":Tag the version;\n",
        ":Tag the version;\n:Sign the tag;\n:Push it;\n",
    );
    assert_ne!(longer, release);
    // As `show` draws it, without the end of the motion.
    let key = app.doc().key;
    let (shown, _) = app.diagram_source(&longer, Language::PlantUml);
    let id = app.doc_mut().paper.pretend_next();
    let mut reply = answer(key, id, Ok(drawn(&shown, Language::PlantUml)));
    reply.language = Language::PlantUml;
    reply.source = longer.as_str().into();
    let task = app.doc_mut().paper.rendered(reply);
    run_pane(&mut app, key, task);
    let paper = &mut app.doc_mut().paper;
    assert!(paper.fading_lines(), "the boxes glide, the lines with them");
    paper.stretch_fade(Duration::from_secs(20));
    shoot(&mut app, &dir, "activity-glide-start");
    std::thread::sleep(Duration::from_secs(6));
    shoot(&mut app, &dir, "activity-glide");
}

/// A zoom in steps with the focus on a box, drawn frame by frame on the
/// wall clock as a window draws it, the sharper pixels coming in on the
/// side, then the pointer across the picture: in no frame is the picture
/// gone from its paper. (A window showed such frames, 2026-11-17; here
/// they have not come yet.)
#[test]
fn a_zoom_never_shows_the_paper_alone() {
    let work = temp_dir("zoom-flicker");
    let elevator = include_str!("../../../../examples/gallery/elevator.puml");
    let elevator = &elevator.replacen("@startuml\n", "@startuml\nskinparam handwritten true\n", 1);
    let file = work.join("elevator.puml");
    std::fs::write(&file, elevator).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    follow_theme(&mut app, false);
    show(&mut app, elevator, Language::PlantUml);
    settle(&mut app);
    let Ok(mut screen) = Screen::new(&app, 1.0) else {
        return;
    };
    let key = app.doc().key;
    let at = app.doc().paper.screen_of_box("Closing");
    let _ = app.update(Message::Paper(key, paper::Message::FocusAt(at)));
    // How much of the picture is in a frame: the pixels that are neither
    // the window's dark nor the paper's white.
    let inked = |shot: &Shot| {
        shot.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| {
                let (low, high) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
                high > 90 && low < 235
            })
            .count()
    };
    let tick = Duration::from_millis(16);
    let mut seen: Vec<usize> = Vec::new();
    screen.run_frames(&mut app, 6, tick, |_| false, |shot| seen.push(inked(shot)));
    for step in 0..4 {
        let factor = if step < 2 { 1.25 } else { 0.8 };
        let at = iced::Point::new(900.0, 320.0);
        screen.send(
            &mut app,
            Message::Paper(key, paper::Message::ZoomStep(factor, at)),
        );
        screen.run_frames(&mut app, 24, tick, |_| false, |shot| seen.push(inked(shot)));
    }
    // The pointer across the picture, over its boxes and off them.
    for step in 0..80 {
        let x = 620.0 + (step as f32 * 7.0) % 560.0;
        let y = 200.0 + ((step / 6) as f32 * 11.0) % 260.0;
        screen.pointer = Some(iced::Point::new(x, y));
        screen.run_frames(&mut app, 1, tick, |_| false, |shot| seen.push(inked(shot)));
    }
    let gone: Vec<(usize, usize, usize)> = seen
        .windows(3)
        .enumerate()
        .filter(|(_, w)| w[1] * 3 < w[0] && w[1] * 3 < w[2])
        .map(|(at, w)| (at + 1, w[0], w[1]))
        .collect();
    assert!(gone.is_empty(), "frames with the picture gone: {gone:?}");
}

/// Writes headless screenshots of a scenario's play in the file's own
/// colors and in the theme's when OMASPEC_SNAPSHOT_DIR is set: four
/// messages played, the rest under the veil, zoomed so that the paper is
/// larger than the pane; in the file's colors also as a window between
/// one and two pixels a unit shows it.
#[test]
fn snapshot_play_looks() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("play-looks");
    let checkout = include_str!("../../../../examples/gallery/checkout.puml");
    let file = work.join("checkout.puml");
    std::fs::write(&file, checkout).unwrap();
    for (colors, name) in [(false, "play-scenario-file"), (true, "play-scenario-theme")] {
        let mut app = open(std::slice::from_ref(&file));
        follow_theme(&mut app, colors);
        show(&mut app, checkout, Language::PlantUml);
        for _ in 0..2 {
            let _ = app.doc_mut().paper.zoom(1.2);
        }
        let _ = app.update(Message::Command(Command::Play));
        assert!(app.doc().paper.playing(), "{:?}", app.notice);
        for _ in 0..4 {
            let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Next)));
        }
        app.doc_mut().paper.freeze_play(Duration::from_secs(3));
        shoot(&mut app, &dir, name);
        if !colors {
            // As a window between one and two pixels a unit shows it.
            for scale in [1.25, 1.6] {
                let main = app.main;
                let _ = app.update(Message::ScaleFactor(main, scale));
                settle(&mut app);
                let mut screen = Screen::new(&app, scale).unwrap();
                screen
                    .shoot(&app)
                    .save(&dir.join(format!("{name}-{scale}.png")));
            }
        }
    }
}

/// Writes headless screenshots of a fold's glide when OMASPEC_SNAPSHOT_DIR
/// is set (docs/adr/0024, addendum): as it starts, with the lines drawn
/// over the pictures without them, and half way, the lines on their way
/// with the boxes.
#[test]
fn snapshot_glide() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("glide-shots");
    let file = work.join("coffee.puml");
    std::fs::write(&file, BREWER).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, BREWER, Language::PlantUml);
    let key = app.doc().key;
    // The first picture has faded in: the next one glides from it.
    app.doc_mut().paper.send(paper::Message::Faded);
    let _ = app.update(Message::Paper(key, paper::Message::Fold("Brewing".into())));
    // Drawn in the theme, as the first picture was.
    let (styled, _) = app.diagram_source(BREWER, Language::PlantUml);
    let mut text = styled.to_string();
    text.push_str(&omaspec_uml::fold::line("Brewing", false));
    let id = app.doc_mut().paper.pretend_next();
    let mut reply = answer(key, id, Ok(drawn(&text, Language::PlantUml)));
    reply.language = Language::PlantUml;
    reply.source = BREWER.into();
    let task = app.doc_mut().paper.rendered(reply);
    run_pane(&mut app, key, task);
    let paper = &mut app.doc_mut().paper;
    assert!(
        paper.fading_lines(),
        "the lines glide over pictures without them"
    );
    // Stretched, so the pictures are taken on the way, not at the end.
    paper.stretch_fade(Duration::from_secs(20));
    shoot(&mut app, &dir, "glide-start");
    std::thread::sleep(Duration::from_secs(6));
    shoot(&mut app, &dir, "glide");
}

/// A state machine's play takes each state's own shape from the picture
/// (docs/adr/0029): a state drawn by hand comes through the veil with its
/// bowed sides, a choice as its diamond. Written with OMASPEC_SNAPSHOT_DIR:
/// the play in the file's own colors, by hand and plain.
#[test]
fn a_play_lights_each_state_in_its_own_shape() {
    let work = temp_dir("play-shapes");
    let plain = "@startuml\nstate Check <<choice>>\n[*] --> Idle\nIdle --> Check : call\nCheck --> Closing : [doors open]\nCheck --> Moving : [doors closed]\nClosing --> Moving : closed\nMoving --> Idle : arrived\n@enduml\n";
    let sketched = plain.replacen("@startuml\n", "@startuml\nskinparam handwritten true\n", 1);
    for (source, name) in [
        (plain, "play-shape-plain"),
        (sketched.as_str(), "play-shape-sketch"),
    ] {
        let file = work.join(format!("{name}.puml"));
        std::fs::write(&file, source).unwrap();
        let mut app = open(std::slice::from_ref(&file));
        follow_theme(&mut app, false);
        show(&mut app, source, Language::PlantUml);
        let _ = app.update(Message::Command(Command::Play));
        assert!(app.doc().paper.playing(), "{:?}", app.notice);
        let shapes = app.doc().paper.play_shapes();
        // The start, Idle, Check, Closing and Moving.
        assert_eq!(shapes, [true; 5]);
        let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
            continue;
        };
        // On to the choice, which offers two ways.
        let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Take(0))));
        app.doc_mut().paper.freeze_play(Duration::from_secs(4));
        shoot(&mut app, &PathBuf::from(dir), name);
    }
}

/// *Follow a trace…* in the editor: the trace named, its file watched,
/// a line written there moves the play, and stopping the play ends
/// following (docs/adr/0036).
#[test]
fn the_editor_follows_a_trace_as_it_is_written() {
    use std::io::Write;
    let work = temp_dir("follow");
    let flow = "@startuml\n[*] --> Coding\nCoding --> Review : pushed\nReview --> Coding : changes asked\nstate Review <<decide>>\n@enduml\n";
    let file = work.join("flow.puml");
    std::fs::write(&file, flow).unwrap();
    let trace = work.join("run.jsonl");
    std::fs::write(
        &trace,
        "{\"object\":\"pr-1\",\"machine\":\"flow\",\"state\":\"Coding\"}\n",
    )
    .unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, flow, Language::PlantUml);
    // No dialog in a test: the bottom line asks.
    let _ = app.update(Message::Command(Command::FollowTrace));
    let _ = app.update(Message::PromptInput(trace.display().to_string()));
    let _ = app.update(Message::PromptSubmit);
    assert_eq!(
        app.doc().paper.following(),
        Some(trace.as_path()),
        "{:?}",
        app.notice
    );
    assert!(app.followed_files().any(|f| f == trace));
    let lines = |app: &App| match app.doc().paper.offer() {
        Some(paper::Offer::Trace {
            live,
            played,
            object,
            ..
        }) => {
            assert!(live);
            (played, object)
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(lines(&app), (1, "live · pr-1".to_owned()));
    // A line written there, and the watcher says so.
    let mut out = std::fs::OpenOptions::new()
        .append(true)
        .open(&trace)
        .unwrap();
    out.write_all(b"{\"object\":\"pr-1\",\"machine\":\"flow\",\"event\":\"pushed\"}\n")
        .unwrap();
    drop(out);
    let _ = app.update(Message::Worker(worker::Event::FileChanged(trace.clone())));
    assert_eq!(lines(&app), (2, "live · pr-1 waits for you".to_owned()));
    // A comment in the diagram keeps following, the trace not read again;
    // a change to the machine ends this play.
    let commented = flow.replace("@enduml", "' a note to self\n@enduml");
    show(&mut app, &commented, Language::PlantUml);
    assert_eq!(app.doc().paper.following(), Some(trace.as_path()));
    assert_eq!(lines(&app).0, 2);
    let changed = flow.replace("changes asked", "asked again");
    show(&mut app, &changed, Language::PlantUml);
    assert!(app.doc().paper.following().is_none());
    show(&mut app, flow, Language::PlantUml);
    let key = app.doc().key;
    let _ = app.follow_path(key, trace.clone());
    assert_eq!(app.doc().paper.following(), Some(trace.as_path()));
    // Stopping the play ends following: nothing is watched for it.
    let _ = app.update(Message::Command(Command::StopPlay));
    assert!(app.followed_files().next().is_none());
    // So does another play put in its place: its trace's next change
    // finds it gone.
    let _ = app.update(Message::Command(Command::FollowTrace));
    let _ = app.update(Message::PromptInput(trace.display().to_string()));
    let _ = app.update(Message::PromptSubmit);
    assert!(app.followed_files().any(|f| f == trace));
    app.doc_mut().paper.start_play().unwrap();
    let _ = app.update(Message::Worker(worker::Event::FileChanged(trace.clone())));
    assert!(app.followed_files().next().is_none());
}

/// A trace followed live on an agents' workflow: each object a pill with
/// its name beside its state, past three a pill that counts the rest, one
/// whose last line deviates in red (docs/adr/0036).
#[test]
fn snapshot_live() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("live");
    // The gallery's agents at work, and a run of theirs: one waits for a
    // person in Review, one took an event its state does not offer.
    let flow = include_str!("../../../../examples/gallery/agents.puml");
    let file = work.join("agents.puml");
    std::fs::write(&file, flow).unwrap();
    let run = work.join("agents.jsonl");
    // The gallery's run, and a line the machine does not offer.
    let deviates = "{\"time\":\"09:30:12\",\"object\":\"coder-2\",\"machine\":\"agents\",\"event\":\"approved\"}\n";
    std::fs::write(
        &run,
        format!(
            "{}{deviates}",
            include_str!("../../../../examples/gallery/agents.jsonl")
        ),
    )
    .unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, flow, Language::PlantUml);
    app.doc_mut()
        .paper
        .start_live(run.clone(), "agents.puml")
        .unwrap();
    app.doc_mut().paper.freeze_play(Duration::from_secs(3));
    shoot(&mut app, &dir, "live");
}

/// Writes headless screenshots of a play when OMASPEC_SNAPSHOT_DIR
/// is set: a state machine at rest, a light on its way and arriving,
/// a scenario half unfolded.
#[test]
fn snapshot_play() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("play");
    let door = "@startuml\ntitle Door\n[*] --> Closed\nClosed --> Opening : open [unlocked]\nClosed --> Locked : lock\nLocked --> Closed : unlock\nOpening --> Open : end position\nOpen --> Closing : close\nClosing --> Closed : end position\nClosing --> Opening : obstacle\n@enduml\n";
    let file = work.join("door.puml");
    std::fs::write(&file, door).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, door, Language::PlantUml);
    let _ = app.update(Message::Command(Command::Play));
    assert!(app.doc().paper.playing(), "{:?}", app.notice);
    app.doc_mut().paper.freeze_play(Duration::from_secs(3));
    shoot(&mut app, &dir, "play-machine");
    // Opening first, then on to Open: the light on its way, arriving.
    let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Take(0))));
    std::thread::sleep(Duration::from_millis(600));
    let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Take(0))));
    for (ms, name) in [(240, "play-machine-travel"), (560, "play-machine-arrive")] {
        app.doc_mut().paper.freeze_play(Duration::from_millis(ms));
        shoot(&mut app, &dir, name);
    }
    // Zoomed past the pane's foot, at a state with two ways on: the bar
    // takes two lines and stays clear of the picture and its veil.
    for _ in 0..3 {
        let _ = app.doc_mut().paper.zoom(1.2);
    }
    let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Take(0))));
    app.doc_mut().paper.freeze_play(Duration::from_millis(240));
    shoot(&mut app, &dir, "play-machine-zoomed");
    app.doc_mut().paper.freeze_play(Duration::from_secs(3));
    let _ = app.update(Message::Paper(
        app.doc().key,
        paper::Message::Play(paper::Ask::Hover(Some(0))),
    ));
    shoot(&mut app, &dir, "play-machine-hover");

    let composite = "@startuml\nscale 600 width\n\n[*] -> State1\nState1 --> State2 : Succeeded\nState1 --> [*] : Aborted\nState2 --> State3 : Succeeded\nState2 --> [*] : Aborted\nstate State3 {\n  state \"Accumulate Enough Data\\nLong State Name\" as long1\n  long1 : Just a test\n  [*] --> long1\n  long1 --> long1 : New Data\n  long1 --> ProcessData : Enough Data\n}\nState3 --> State3 : Failed\nState3 --> [*] : Succeeded / Save Result\nState3 --> [*] : Aborted\n\n@enduml\n";
    let file = work.join("composite.puml");
    std::fs::write(&file, composite).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, composite, Language::PlantUml);
    let _ = app.update(Message::Command(Command::Play));
    for _ in 0..2 {
        std::thread::sleep(Duration::from_millis(900));
        let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Take(0))));
    }
    app.doc_mut().paper.freeze_play(Duration::from_secs(3));
    shoot(&mut app, &dir, "play-composite");

    let regions = "stateDiagram-v2\n    [*] --> Idle\n    Idle --> Busy : job\n    state Busy {\n        [*] --> Work\n        Work --> Check : done\n        --\n        [*] --> Watch\n        Watch --> Watch : tick\n    }\n    Busy --> Idle : stop\n    Idle --> [*] : off\n";
    let file = work.join("busy.mmd");
    std::fs::write(&file, regions).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, regions, Language::Mermaid);
    let _ = app.update(Message::Command(Command::Play));
    std::thread::sleep(Duration::from_millis(900));
    let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Take(0))));
    // Into Busy, then both regions start at once.
    app.doc_mut().paper.freeze_play(Duration::from_millis(820));
    shoot(&mut app, &dir, "play-regions");
    app.doc_mut().paper.freeze_play(Duration::from_secs(3));
    shoot(&mut app, &dir, "play-regions-rest");

    let scenario = "@startuml\nactor Driver\nparticipant Door\nparticipant Car\nDriver -> Car : park\nCar -> Door : unlock\nDriver -> Door : open\nDoor --> Driver : opened\nDriver -> Door : close\nCar -> Door : lock\n@enduml\n";
    let file = work.join("leave.puml");
    std::fs::write(&file, scenario).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, scenario, Language::PlantUml);
    let _ = app.update(Message::Command(Command::Play));
    for _ in 0..3 {
        let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Next)));
    }
    app.doc_mut().paper.freeze_play(Duration::from_millis(260));
    shoot(&mut app, &dir, "play-scenario");
    app.doc_mut().paper.freeze_play(Duration::from_secs(2));
    shoot(&mut app, &dir, "play-scenario-rest");

    // A recorded trace on the door: four lines it allows, then one it
    // does not.
    std::fs::write(
        work.join("night.jsonl"),
        [
            r#"{"time":"22:10:04","object":"Door","event":"lock"}"#,
            r#"{"time":"06:58:40","object":"Door","event":"unlock"}"#,
            r#"{"time":"07:02:11","object":"Door","event":"open","state":"Opening"}"#,
            r#"{"time":"07:02:15","object":"Door","event":"end position","state":"Open"}"#,
            r#"{"time":"07:05:30","object":"Door","event":"lock"}"#,
        ]
        .join("\n"),
    )
    .unwrap();
    let file = work.join("door.puml");
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, door, Language::PlantUml);
    let key = app.doc().key;
    let spec = app.doc().paper.spec("door.puml").unwrap();
    let _ = app.update(Message::Traces(key, specs::traces(&work, &spec)));
    assert!(app.doc().paper.playing(), "{:?}", app.notice);
    for _ in 0..4 {
        let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Next)));
    }
    app.doc_mut().paper.freeze_play(Duration::from_secs(8));
    shoot(&mut app, &dir, "play-trace");
    let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Next)));
    app.doc_mut().paper.freeze_play(Duration::from_secs(10));
    shoot(&mut app, &dir, "play-trace-wrong");
}

/// Writes headless screenshots when OMASPEC_SNAPSHOT_DIR is set:
/// `editor` with a sequence diagram and a finding, `editor-mermaid`.
#[test]
fn snapshot() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let source = "@startuml\n' A login\nactor User\nparticipant \"Web app\" as App #lightblue\nUser -> App : log in\nalt password ok\n  App --> User : welcome\nelse wrong\n  App --> User : try again\n@enduml\n";
    let work = temp_dir("snapshot");
    let file = work.join("login.puml");
    std::fs::write(&file, source).unwrap();
    for other in ["docs/release.puml", "docs/flow.mmd", "states/player.puml"] {
        std::fs::create_dir_all(work.join(other).parent().unwrap()).unwrap();
        std::fs::write(work.join(other), "@startuml\n@enduml\n").unwrap();
    }
    let mut app = shown(&file);
    let _ = app.set_folder(Some(work.clone()));
    let _ = app.update(Message::Scanned(work.clone(), folder::scan(&work)));
    let _ = app.update(Message::Command(Command::NewTab));
    let flow = "flowchart LR\n  %% build and ship\n  A[Edit] --> B{Saved?}\n  B -->|yes| C[Render]\n  B -.->|no| A\n  classDef done fill:#9f9\n";
    select_all_and_paste(&mut app, flow);
    let key = app.doc().key;
    due(&mut app, Alarm::Lint(key));
    show(&mut app, flow, Language::Mermaid);
    let _ = app.update(Message::Select(0));
    shoot(&mut app, &dir, "editor");
    let _ = app.update(Message::Select(1));
    show(&mut app, flow, Language::Mermaid);
    shoot(&mut app, &dir, "editor-mermaid");

    // A long diagram, jumped to an outline entry far down.
    let mut long = String::from("@startuml\nparticipant Client\nparticipant Server\n");
    for round in 1..=12 {
        long.push_str(&format!("== Round {round} ==\n"));
        long.push_str(&format!("loop retry {round}\n"));
        for _ in 0..6 {
            long.push_str("    Client -> Server : request\n    Server --> Client : answer\n");
        }
        long.push_str("end\n");
    }
    long.push_str("@enduml\n");
    let _ = app.update(Message::Command(Command::NewTab));
    select_all_and_paste(&mut app, &long);
    let key = app.doc().key;
    due(&mut app, Alarm::Lint(key));
    let round9 = app
        .doc()
        .outline
        .iter()
        .find(|e| e.label == "Round 9")
        .unwrap()
        .line;
    let _ = app.update(Message::JumpTo(round9));
    shoot(&mut app, &dir, "editor-outline");

    let _ = app.update(Message::Command(Command::Pick));
    let _ = app.update(Message::PickerInput("pl".into()));
    shoot(&mut app, &dir, "editor-picker");

    let _ = app.update(Message::Command(Command::Cancel));
    let _ = app.update(Message::Command(Command::Palette));
    let _ = app.update(Message::PickerInput("diag".into()));
    shoot(&mut app, &dir, "editor-palette");

    let _ = app.update(Message::Command(Command::Cancel));
    let _ = app.update(Message::Command(Command::ReplaceAll));
    let _ = app.update(Message::PickerInput("client".into()));
    let _ = app.update(Message::ReplaceInput("Browser".into()));
    shoot(&mut app, &dir, "editor-search");

    // Help Omaspec in the sidebar, with the way back on top.
    let _ = app.update(Message::Command(Command::Cancel));
    let data = temp_dir("snapshot-help");
    let pages = data.join("omaspec").join(help::DIR_NAME);
    help::write_pages(&pages).unwrap();
    let _ = app.show_help(pages);
    shoot(&mut app, &dir, "editor-help");
    press(&mut app, Command::LeaveHelp);
    let _ = std::fs::remove_dir_all(&data);

    // Compare A|B: the flow with a change against the flow as it was.
    let _ = app.update(Message::Command(Command::Cancel));
    let _ = app.update(Message::Select(1));
    let old = app.doc().text();
    let new = old
        .replace("A[Edit]", "A[Write]")
        .replace("  classDef", "  C --> D[Publish]\n  classDef");
    let target = Target::Commit {
        rev: "3f969eb".into(),
        label: "HEAD · 3f969eb 2026-10-16 add the flow".into(),
    };
    select_all_and_paste(&mut app, &new);
    let key = app.doc().key;
    due(&mut app, Alarm::Lint(key));
    show(&mut app, &new, Language::Mermaid);
    let _ = app.update(Message::Version(key, target, Ok(old.clone())));
    let c = app.compare.as_mut().unwrap();
    let _ = c
        .paper
        .update(paper::Message::Viewport(Size::new(330.0, 540.0)));
    c.paper.pretend_requested(1);
    let mut reply = answer(compare::KEY, 1, Ok(drawn(&old, Language::Mermaid)));
    reply.source = old.into();
    let task = c.paper.rendered(reply);
    run_pane(&mut app, compare::KEY, task);
    send(
        &mut app,
        Message::Paper(key, paper::Message::Viewport(Size::new(330.0, 540.0))),
    );
    app.notice = None;
    shoot(&mut app, &dir, "editor-compare");
    let _ = app.update(Message::Command(Command::CompareDiff));
    shoot(&mut app, &dir, "editor-compare-diff");

    // What a change did to the behavior of a state machine.
    let _ = app.update(Message::Command(Command::StopCompare));
    let door = "stateDiagram-v2\n  [*] --> Closed\n  Closed --> Open : open\n  Open --> Closed : close\n  Closed --> Locked : lock\n  Locked --> Closed : unlock\n";
    let jammed = door
        .replace(
            "Open --> Closed : close",
            "Open --> Jammed : close [stuck]\n  Jammed --> Closed : kick",
        )
        .replace("  Locked --> Closed : unlock\n", "");
    select_all_and_paste(&mut app, &jammed);
    due(&mut app, Alarm::Lint(key));
    show(&mut app, &jammed, Language::Mermaid);
    let target = Target::Commit {
        rev: "5a1e0c2".into(),
        label: "HEAD · 5a1e0c2 2026-10-20 the door".into(),
    };
    let _ = app.update(Message::Version(key, target, Ok(door.into())));
    let _ = app.update(Message::Command(Command::CompareBehavior));
    send(
        &mut app,
        Message::Paper(key, paper::Message::Viewport(Size::new(330.0, 540.0))),
    );
    app.notice = None;
    shoot(&mut app, &dir, "editor-compare-behavior");

    // The diagram in its own window; the editor takes the room.
    let _ = app.update(Message::Command(Command::StopCompare));
    let _ = app.update(Message::Command(Command::Detach));
    app.notice = None;
    shoot(&mut app, &dir, "editor-detached");
    send(
        &mut app,
        Message::Paper(key, paper::Message::Viewport(Size::new(900.0, 520.0))),
    );
    let settings = iced::Settings {
        default_font: app.font,
        ..Default::default()
    };
    let mut ui = iced_test::simulator::Simulator::with_size(
        settings,
        Size::new(900.0, 545.0),
        app.detached_view(),
    );
    ui::snapshot(&mut ui, &app.theme, &dir, "diagram-window");
    drop(ui);

    // The Omarchy skin pack: the diagram in the theme's colors.
    let _ = app.update(Message::Command(Command::Detach));
    let _ = app.update(Message::Command(Command::Skin(Some(Pack::Omarchy))));
    let text = app.doc().text();
    show(&mut app, &text, Language::Mermaid);
    app.notice = None;
    shoot(&mut app, &dir, "editor-skin");
}

/// The editor over a copy of the examples (the pictures show unsaved
/// edits) in `omarchy`'s colors: order.mmd with a changed message, drawn;
/// login.puml and shop.mmd in tabs. The copy's folder is returned for
/// removal.
fn examples_app(omarchy: Omarchy, name: &str) -> (App, PathBuf) {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .canonicalize()
        .unwrap();
    let root = temp_dir(name);
    let work = root.join("examples");
    std::fs::create_dir_all(&work).unwrap();
    // The diagrams only; the Help Omaspec folder stays out of the tree.
    for entry in std::fs::read_dir(&examples).unwrap().flatten() {
        if entry.path().is_file() {
            std::fs::copy(entry.path(), work.join(entry.file_name())).unwrap();
        }
    }
    let start = Start {
        files: ["order.mmd", "login.puml", "shop.mmd"]
            .iter()
            .map(|f| work.join(f))
            .collect(),
        folder: Some(work.clone()),
        forced: None,
    };
    let mut app = App::themed(start, None, omarchy).0;
    let main = app.main;
    let _ = app.update(Message::ScaleFactor(main, 2.0));
    let _ = app.update(Message::Scanned(work.clone(), folder::scan(&work)));
    let _ = app.update(Message::Select(0));
    let text = app
        .doc()
        .text()
        .replace("check out", "check out with the saved address");
    let at = text.find("check out").unwrap();
    select_all_and_paste(&mut app, &text);
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    let key = app.doc().key;
    due(&mut app, Alarm::Lint(key));
    show(&mut app, &text, Language::Mermaid);
    app.notice = None;
    (app, root)
}

fn theme_named(name: &str, palette: omaspec_theme::Palette) -> Omarchy {
    Omarchy {
        name: Some(name.into()),
        palette,
        source: omaspec_theme::Source::Fallback {
            reason: "pictures".into(),
        },
        tweaks: omaspec_theme::Tweaks::default(),
    }
}

/// Writes the README's comparison when OMASPEC_SNAPSHOT_DIR is set,
/// with the examples in Tokyo Night (the built-in palette):
/// `readme-compare`. Take it with `--release`, or
/// the status bar shows debug render times.
#[test]
fn snapshot_readme() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let theme = theme_named("tokyo-night", omaspec_theme::Palette::fallback());
    let (mut app, root) = examples_app(theme, "readme");

    // The shop flow against an older version, as changed lines.
    let _ = app.update(Message::Select(2));
    let old = app.doc().text();
    let new = old.replace("Saved[Save the cart]", "Saved[Keep the cart]")
        + "  Done --> Mail[Mail the receipt]\n";
    select_all_and_paste(&mut app, &new);
    let key = app.doc().key;
    due(&mut app, Alarm::Lint(key));
    show(&mut app, &new, Language::Mermaid);
    let target = Target::Commit {
        rev: "4f2a9c1".into(),
        label: "HEAD · 4f2a9c1 2026-10-12 first shop flow".into(),
    };
    let _ = app.update(Message::Version(key, target, Ok(old.clone())));
    let c = app.compare.as_mut().unwrap();
    let _ = c
        .paper
        .update(paper::Message::Viewport(Size::new(330.0, 540.0)));
    let id = c.paper.pretend_next();
    let mut reply = answer(compare::KEY, id, Ok(drawn(&old, Language::Mermaid)));
    reply.source = old.into();
    let task = c.paper.rendered(reply);
    run_pane(&mut app, compare::KEY, task);
    send(
        &mut app,
        Message::Paper(key, paper::Message::Viewport(Size::new(330.0, 540.0))),
    );
    let _ = app.update(Message::Command(Command::CompareDiff));
    app.notice = None;
    shoot(&mut app, &dir, "readme-compare");
    let _ = std::fs::remove_dir_all(root);
}

/// Writes `readme-drone` when OMASPEC_SNAPSHOT_DIR is set: the delivery
/// drone of examples/drone, a large machine, zoomed in where its flight
/// and its delivery meet. Take it with `--release`, or the status bar
/// shows debug render times.
#[test]
fn snapshot_drone() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("drone");
    let file = work.join("delivery-drone.puml");
    std::fs::write(&file, DRONE).unwrap();
    let start = Start {
        files: vec![file],
        folder: None,
        forced: None,
    };
    let theme = theme_named("tokyo-night", omaspec_theme::Palette::fallback());
    let mut app = App::themed(start, None, theme).0;
    let main = app.main;
    let _ = app.update(Message::ScaleFactor(main, 2.0));
    follow_theme(&mut app, true);
    if app.sidebar_open() {
        press(&mut app, Command::ToggleSidebar);
    }
    split_at(&mut app, 0.4);
    let key = app.doc().key;
    due(&mut app, Alarm::Lint(key));
    assert_eq!(app.doc().counts(), (0, 0));
    show_themed(&mut app, Language::PlantUml);
    send(
        &mut app,
        Message::Paper(
            key,
            paper::Message::ZoomAt(2.6, iced::Point::new(422.0, 250.0)),
        ),
    );
    // The source at the two regions of the flight, as the diagram.
    let regions = DRONE.lines().position(|l| l.trim() == "--").unwrap();
    app.doc_mut().jump_to_line(regions);
    app.doc_mut().unflash();
    app.notice = None;
    shoot(&mut app, &dir, "readme-drone");
    let _ = std::fs::remove_dir_all(work);
}

const DRONE: &str = include_str!("../../../../examples/drone/delivery-drone.puml");

/// The door of the getting started guide (docs/guide), its scenario and
/// a night of it.
const DOOR: &str = include_str!("../../../../examples/door/door.puml");
const LEAVE: &str = include_str!("../../../../examples/door/leave.puml");
const NIGHT: &str = include_str!("../../../../examples/door/night.jsonl");

/// `text` without the lines that hold `drop`.
fn without(text: &str, drop: &str) -> String {
    text.lines()
        .filter(|l| !l.contains(drop))
        .map(|l| format!("{l}\n"))
        .collect()
}

/// Draws the active tab with *Diagram theme: follow Omarchy* on, as a
/// render would: the theme's skin over the source, the answer moved back
/// onto the file.
fn show_themed(app: &mut App, language: Language) {
    let key = app.doc().key;
    let text = app.doc().text();
    let (shown, pending) = app.diagram_source(&text, language);
    // The diagram's share of the window `shoot` takes.
    let share = match app.panes.layout() {
        iced::widget::pane_grid::Node::Split { ratio, .. } => 1.0 - ratio,
        iced::widget::pane_grid::Node::Pane(_) => 0.5,
    };
    let _ = app.update(Message::Paper(
        key,
        paper::Message::Viewport(Size::new(1200.0 * share, 560.0)),
    ));
    let id = app.doc_mut().paper.pretend_next();
    if let Some(pending) = pending {
        app.pending.insert((key, id), pending);
    }
    let mut reply = answer(key, id, Ok(drawn(&shown, language)));
    reply.language = language;
    reply.source = shown;
    app.untangle(&mut reply);
    let task = app.doc_mut().paper.rendered(reply);
    run_pane(app, key, task);
    // It has faded in, or glided, as a reader finds it: the canvas
    // says so when the motion ends.
    send(app, Message::Paper(key, paper::Message::Faded));
}

/// The active tab's text replaced with `text`, linted and drawn in the
/// theme's colors.
fn retype(app: &mut App, text: &str, language: Language) {
    select_all_and_paste(app, text);
    let key = app.doc().key;
    due(app, Alarm::Lint(key));
    show_themed(app, language);
}

/// Moves the line between the source and the diagram to `ratio` of the
/// window, as dragging it would.
#[test]
fn a_window_taller_than_wide_puts_the_diagram_below_the_source() {
    let mut app = open(&[]);
    let main = app.main;
    let axis = |app: &App| match app.panes.layout() {
        iced::widget::pane_grid::Node::Split { axis, .. } => Some(*axis),
        iced::widget::pane_grid::Node::Pane(_) => None,
    };
    use iced::widget::pane_grid::Axis;
    assert_eq!(axis(&app), Some(Axis::Vertical));
    let _ = app.update(Message::WindowSized(main, Size::new(900.0, 1400.0)));
    assert_eq!(axis(&app), Some(Axis::Horizontal));
    // A split dragged by hand holds while the shape stays.
    split_at(&mut app, 0.3);
    let _ = app.update(Message::WindowSized(main, Size::new(950.0, 1400.0)));
    let ratio = match app.panes.layout() {
        iced::widget::pane_grid::Node::Split { ratio, .. } => *ratio,
        iced::widget::pane_grid::Node::Pane(_) => 0.0,
    };
    assert!((ratio - 0.3).abs() < 0.01, "{ratio}");
    let _ = app.update(Message::WindowSized(main, Size::new(1600.0, 900.0)));
    assert_eq!(axis(&app), Some(Axis::Vertical));
    // The diagram in its own window: the source alone, whatever the shape.
    let _ = app.update(Message::Command(Command::Detach));
    let _ = app.update(Message::WindowSized(main, Size::new(900.0, 1400.0)));
    assert!(app.pane(Pane::Diagram).is_none());
}

fn split_at(app: &mut App, ratio: f32) {
    if let iced::widget::pane_grid::Node::Split { id, .. } = app.panes.layout() {
        let split = *id;
        let _ = app.update(Message::Resized(iced::widget::pane_grid::ResizeEvent {
            split,
            ratio,
        }));
    }
}

/// The hover card of the finding on the line that holds `line`, as when
/// the pointer rests on `word` there.
fn hover_finding(app: &mut App, line: &str, word: &str) {
    let text = app.doc().text();
    let at = text.find(line).unwrap() + line.find(word).unwrap();
    let at = u32::try_from(at).unwrap();
    act(app, Action::PlaceCaret(at));
    act(app, Action::HoverQuery(at));
}

/// Writes the pictures of the README and of the getting started guide
/// when OMASPEC_SNAPSHOT_DIR is set, in Tokyo Night with the diagrams in
/// the theme's colors: `readme-hero`; the guide's door as it grows
/// (`guide-machine`, `guide-finding`, `guide-play`); its scenario with a
/// mistake (`readme-specs`); a night that goes wrong (`readme-trace`).
/// Take them with `--release`, or the status bar shows debug render
/// times.
#[test]
fn snapshot_story() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("story").join("specs");
    std::fs::create_dir_all(&work).unwrap();
    let coffee = crate::gallery::EXAMPLES
        .iter()
        .find(|e| e.file == "coffee-machine.puml")
        .unwrap();
    for (file, text) in [
        ("coffee-machine.puml", coffee.text),
        ("door.puml", DOOR),
        ("leave.puml", LEAVE),
        ("night.jsonl", NIGHT),
    ] {
        std::fs::write(work.join(file), text).unwrap();
    }
    let theme = theme_named("tokyo-night", omaspec_theme::Palette::fallback());
    let start = Start {
        files: ["coffee-machine.puml", "door.puml", "leave.puml"]
            .iter()
            .map(|f| work.join(f))
            .collect(),
        folder: Some(work.clone()),
        forced: None,
    };
    let mut app = App::themed(start, None, theme).0;
    let main = app.main;
    let _ = app.update(Message::ScaleFactor(main, 2.0));
    let _ = app.update(Message::Scanned(work.clone(), folder::scan(&work)));
    follow_theme(&mut app, true);
    let _ = app.update(Message::Select(0));
    let key = app.doc().key;
    due(&mut app, Alarm::Lint(key));
    show_themed(&mut app, Language::PlantUml);
    app.notice = None;
    shoot(&mut app, &dir, "readme-hero");

    // The guide: the door with three states, then a state nothing leaves.
    let _ = app.update(Message::Select(1));
    retype(&mut app, &without(DOOR, "Jammed"), Language::PlantUml);
    shoot(&mut app, &dir, "guide-machine");
    retype(&mut app, &without(DOOR, "repaired"), Language::PlantUml);
    assert!(
        app.doc()
            .findings
            .iter()
            .any(|f| f.message.contains("Nothing leaves Jammed")),
        "{:?}",
        app.doc().findings
    );
    // The source wide enough for the finding's card in two lines.
    split_at(&mut app, 0.66);
    show_themed(&mut app, Language::PlantUml);
    hover_finding(&mut app, "Open --> Jammed", "Jammed");
    shoot(&mut app, &dir, "guide-finding");
    split_at(&mut app, 0.5);
    retype(&mut app, DOOR, Language::PlantUml);
    press(&mut app, Command::Play);
    assert!(app.doc().paper.playing(), "{:?}", app.notice);
    app.doc_mut().paper.freeze_play(Duration::from_secs(3));
    shoot(&mut app, &dir, "guide-play");
    press(&mut app, Command::StopPlay);

    // The scenario locks the door while it is open.
    let _ = app.update(Message::Select(2));
    retype(&mut app, &without(LEAVE, ": close"), Language::PlantUml);
    let root = app.project_of(app.doc()).unwrap();
    let (specs, atlas) = specs::read_project(&root);
    let _ = app.update(Message::Specs(
        root.clone(),
        Arc::new(specs),
        Arc::new(atlas),
    ));
    assert!(
        app.doc()
            .findings
            .iter()
            .any(|f| f.message.contains("Door does not take lock here")),
        "{:?}",
        app.doc().findings
    );
    split_at(&mut app, 0.66);
    show_themed(&mut app, Language::PlantUml);
    hover_finding(&mut app, "Car -> Door : lock", "lock");
    app.notice = None;
    shoot(&mut app, &dir, "readme-specs");
    split_at(&mut app, 0.5);
    retype(&mut app, LEAVE, Language::PlantUml);
    let (specs, atlas) = specs::read_project(&root);
    let _ = app.update(Message::Specs(
        root.clone(),
        Arc::new(specs),
        Arc::new(atlas),
    ));

    // A night in which the door is locked while it stands open.
    let _ = app.update(Message::Select(1));
    show_themed(&mut app, Language::PlantUml);
    let wrong =
        without(NIGHT, "\"close\"") + r#"{"time":"07:09:52","object":"Door","event":"lock"}"#;
    std::fs::write(work.join("night.jsonl"), wrong).unwrap();
    let key = app.doc().key;
    let spec = app.doc().paper.spec("door.puml").unwrap();
    let _ = app.update(Message::Traces(key, specs::traces(&work, &spec)));
    assert!(app.doc().paper.playing(), "{:?}", app.notice);
    // The night's four lines asked at one moment, drawn once all have
    // arrived; the last that took a step, open, is lit.
    let asked = Instant::now() + Duration::from_secs(3);
    app.doc_mut().paper.freeze_play_at(asked);
    for _ in 0..4 {
        press(&mut app, Command::PlayAsk(paper::Ask::Next));
    }
    app.doc_mut()
        .paper
        .freeze_play_at(asked + Duration::from_secs(10));
    let _ = app.update(Message::Frame);
    assert_eq!(app.doc().editor.cursor().row, 3);
    app.notice = None;
    shoot(&mut app, &dir, "readme-trace");
    press(&mut app, Command::StopPlay);

    let _ = std::fs::remove_dir_all(work.parent().unwrap());
}

/// Writes `theme-<name>.png` for every bundled Omarchy theme when
/// OMASPEC_SNAPSHOT_DIR is set: the examples as in the README.
#[test]
fn snapshot_themes() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let Ok(themes) = std::fs::read_dir("/usr/share/omarchy/themes") else {
        return;
    };
    let mut themes: Vec<_> = themes.flatten().map(|e| e.path()).collect();
    themes.sort();
    for theme_dir in themes {
        let Ok(palette) = omaspec_theme::Palette::load(&theme_dir.join("colors.toml")) else {
            continue;
        };
        let name = theme_dir
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let (mut app, root) = examples_app(theme_named(&name, palette), "themes");
        shoot(&mut app, &dir, &format!("theme-{name}"));
        let _ = std::fs::remove_dir_all(root);
    }
}

/// In every bundled Omarchy theme the focus frame stands out as much as a
/// control has to (3:1), from its area and from the line between areas.
#[test]
fn the_focus_frame_stands_out_in_every_bundled_theme() {
    let Ok(themes) = std::fs::read_dir("/usr/share/omarchy/themes") else {
        return;
    };
    for theme_dir in themes.flatten().map(|e| e.path()) {
        let Ok(raw) = omaspec_theme::Palette::load(&theme_dir.join("colors.toml")) else {
            continue;
        };
        let p = raw.legible();
        for quiet in [p.background, p.dark_background] {
            let frame = super::view::focus_color(&p, quiet);
            for next in [quiet, p.dark_background] {
                let ratio = frame.contrast(next);
                assert!(ratio >= 3.0, "{theme_dir:?}: {ratio:.2}");
            }
        }
    }
}

#[test]
fn the_gallery_has_keys_of_its_own() {
    let none = Modifiers::empty();
    let named = |n: Named| Key::Named(n);
    let g = Mode::Gallery;
    assert_eq!(
        shortcut(
            &Key::Character("e".into()),
            Modifiers::CTRL | Modifiers::SHIFT,
            Mode::Editing
        ),
        Some(Command::Gallery)
    );
    assert_eq!(
        shortcut(&named(Named::Enter), none, g),
        Some(Command::OpenExample(false))
    );
    assert_eq!(
        shortcut(&named(Named::Enter), Modifiers::SHIFT, g),
        Some(Command::OpenExample(true))
    );
    assert_eq!(
        shortcut(&named(Named::F5), none, g),
        Some(Command::OpenExample(true))
    );
    assert_eq!(
        shortcut(&named(Named::ArrowLeft), none, g),
        Some(Command::Left)
    );
    assert_eq!(
        shortcut(&named(Named::ArrowDown), none, g),
        Some(Command::Down)
    );
    assert_eq!(
        shortcut(&named(Named::Tab), none, g),
        Some(Command::NextGroup)
    );
    assert_eq!(
        shortcut(&named(Named::Tab), Modifiers::SHIFT, g),
        Some(Command::PreviousGroup)
    );
    assert_eq!(
        shortcut(&named(Named::Escape), none, g),
        Some(Command::Cancel)
    );
    // Outside the gallery the arrows stay with the text.
    assert_eq!(
        shortcut(&named(Named::ArrowLeft), none, Mode::Editing),
        None
    );
}

#[test]
fn the_outline_stands_beside_the_source_and_the_session_keeps_it() {
    let mut app = open(&[]);
    select_all_and_paste(
        &mut app,
        "@startuml\nparticipant Shop\nparticipant Bank\nalt paid\n    Shop -> Bank : charge\nend\n@enduml\n",
    );
    let key = app.doc().key;
    due(&mut app, Alarm::Lint(key));
    assert!(!app.outline_shown);
    press(&mut app, Command::Outline);
    assert!(app.outline_shown && app.session().outline);
    assert!(
        app.notice
            .as_deref()
            .unwrap()
            .starts_with("the outline stands")
    );
    // A picture of it, when asked for.
    if let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") {
        let _ = app.update(Message::JumpTo(4));
        shoot(&mut app, Path::new(&dir), "outline");
    }
    press(&mut app, Command::Outline);
    assert!(!app.outline_shown && !app.session().outline);
}

#[test]
fn an_example_is_put_in_at_the_caret_and_fenced_in_a_document() {
    let dir = temp_dir("gallery-insert");
    let path = dir.join("notes.md");
    std::fs::write(&path, "# Notes\n\n").unwrap();
    let mut app = open(std::slice::from_ref(&path));
    app.doc_mut().jump_to_line_at(2, 0);
    press(&mut app, Command::Gallery);
    assert_eq!(
        gallery::key(&Key::Named(Named::Enter), Modifiers::CTRL),
        Some(Command::InsertExample)
    );
    press(&mut app, Command::InsertExample);
    assert!(app.gallery.is_none());
    let first = &crate::gallery::EXAMPLES[0];
    let fence = match first.language() {
        Language::PlantUml => "```plantuml\n",
        Language::Mermaid => "```mermaid\n",
    };
    let text = app.doc().text();
    assert!(text.starts_with("# Notes\n"), "{text}");
    assert!(text.contains(&format!("{fence}{}", first.text)), "{text}");
    assert_eq!(app.docs.len(), 1, "no new tab");
    assert!(
        app.notice
            .as_deref()
            .unwrap()
            .ends_with("put in at the caret")
    );
    // In the middle of a line, the fence still opens on a line of its own.
    app.doc_mut().jump_to_line_at(0, 3);
    press(&mut app, Command::Gallery);
    press(&mut app, Command::InsertExample);
    let text = app.doc().text();
    assert!(text.starts_with(&format!("# N\n{fence}")), "{text}");
    // Inside a diagram nothing is put in.
    let inside = app.doc().blocks()[0].lines.start + 1;
    app.doc_mut().jump_to_line_at(inside, 0);
    press(&mut app, Command::Gallery);
    press(&mut app, Command::InsertExample);
    assert_eq!(app.doc().text(), text);
    assert!(app.notice.as_deref().unwrap().contains("in a fenced block"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_example_stays_out_of_a_fence_of_any_language() {
    let dir = temp_dir("gallery-insert-rust");
    let path = dir.join("notes.md");
    let notes = "# Notes\n\n```rust\nfn main() {}\n```\n";
    std::fs::write(&path, notes).unwrap();
    let mut app = open(std::slice::from_ref(&path));
    app.doc_mut().jump_to_line_at(3, 0);
    press(&mut app, Command::Gallery);
    press(&mut app, Command::InsertExample);
    assert_eq!(app.doc().text(), notes, "the rust block stays whole");
    assert!(app.notice.as_deref().unwrap().contains("in a fenced block"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_example_from_a_diagram_file_opens_as_a_copy() {
    let dir = temp_dir("gallery-insert-diagram");
    let path = dir.join("door.puml");
    let door = "@startuml\n[*] --> Closed\n@enduml\n";
    std::fs::write(&path, door).unwrap();
    let mut app = open(std::slice::from_ref(&path));
    let _ = app.set_folder(Some(dir.clone()));
    press(&mut app, Command::Gallery);
    press(&mut app, Command::InsertExample);
    assert_eq!(app.docs.len(), 2, "a tab of its own");
    assert_eq!(app.docs[0].text(), door, "the diagram stays as it was");
    assert!(app.notice.as_deref().unwrap().contains("opened as a copy"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_example_opens_as_an_unsaved_copy_in_the_project_folder() {
    let work = temp_dir("gallery");
    let mut app = open(&[]);
    let _ = app.set_folder(Some(work.clone()));
    press(&mut app, Command::Gallery);
    assert_eq!(app.mode(app.main), Mode::Gallery);
    press(&mut app, Command::Right);
    press(&mut app, Command::OpenExample(false));
    assert!(app.gallery.is_none());
    // The empty first tab gave way.
    assert_eq!(app.docs.len(), 1);
    let second = &crate::gallery::EXAMPLES[1];
    let doc = app.doc();
    assert_eq!(doc.path.as_deref(), Some(work.join(second.file).as_path()));
    assert_eq!(doc.text(), second.text);
    assert!(doc.modified && !doc.on_disk());
    assert_eq!(app.mode(app.main), Mode::Editing);

    // The same one again takes a free name, in a tab of its own.
    press(&mut app, Command::Gallery);
    let _ = app.update(Message::GalleryOpen(Some(1), false));
    assert_eq!(app.docs.len(), 2);
    let stem = second.stem();
    let extension = second.language().extension();
    assert_eq!(
        app.doc().path.as_deref(),
        Some(work.join(format!("{stem}-2.{extension}")).as_path())
    );
    // Nothing was written.
    assert_eq!(std::fs::read_dir(&work).unwrap().count(), 0);

    // Escape closes the gallery and leaves the tabs.
    press(&mut app, Command::Gallery);
    press(&mut app, Command::Cancel);
    assert!(app.gallery.is_none());
    assert_eq!(app.docs.len(), 2);
    let _ = std::fs::remove_dir_all(work);
}

#[test]
fn an_example_opened_to_play_plays_once_it_is_drawn() {
    let mut app = open(&[]);
    press(&mut app, Command::Gallery);
    let _ = app.update(Message::GalleryInput("coffee".into()));
    press(&mut app, Command::OpenExample(true));
    let (key, text) = (app.doc().key, app.doc().text());
    assert!(!app.doc().paper.playing());
    let id = app.doc_mut().paper.pretend_next();
    let mut reply = answer(key, id, Ok(drawn(&text, Language::PlantUml)));
    reply.source = text.into();
    reply.language = Language::PlantUml;
    let _ = app.update(Message::Worker(worker::Event::Rendered(Box::new(reply))));
    assert!(app.doc().paper.playing());
    assert_eq!(app.focus, Pane::Diagram);
}

/// Writes `gallery.png`, `gallery-omarchy.png` and `gallery-complex.png`
/// when OMASPEC_SNAPSHOT_DIR is set: the gallery of examples in Tokyo
/// Night with the third tile chosen, then with the diagrams in the theme's
/// colors, then only the complex examples.
#[test]
fn snapshot_gallery() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let theme = theme_named("tokyo-night", omaspec_theme::Palette::fallback());
    let mut app = App::themed(Start::default(), None, theme).0;
    let (main, size) = (app.main, Size::new(1360.0, 880.0));
    let _ = app.update(Message::ScaleFactor(main, 2.0));
    let _ = app.update(Message::WindowSized(main, size));
    follow_theme(&mut app, false);
    press(&mut app, Command::Gallery);
    press(&mut app, Command::Right);
    press(&mut app, Command::Right);
    app.settle_gallery();
    shoot_at(&mut app, &dir, "gallery", size);
    follow_theme(&mut app, true);
    app.settle_gallery();
    shoot_at(&mut app, &dir, "gallery-omarchy", size);
    // Only the complex ones, in the colors of the files.
    follow_theme(&mut app, false);
    let _ = app.update(Message::GalleryComplex);
    app.settle_gallery();
    shoot_at(&mut app, &dir, "gallery-complex", size);
    // In a narrow window, fewer and larger tiles, drawn for their size.
    let _ = app.update(Message::GalleryComplex);
    follow_theme(&mut app, true);
    let narrow = Size::new(760.0, 880.0);
    let _ = app.update(Message::WindowSized(main, narrow));
    app.settle_gallery();
    shoot_at(&mut app, &dir, "gallery-narrow", narrow);
}

#[test]
fn the_palette_puts_the_command_chosen_last_on_top() {
    let mut app = open(&[]);
    press(&mut app, Command::Palette);
    let _ = app.update(Message::PickerInput("fit the".into()));
    let picker = app.picker.as_ref().unwrap();
    assert_eq!(picker.chosen(), Some(&picker::Choice::Run(Command::Fit)));
    // The typed letters light up where the score found them.
    assert_eq!(picker.lit("Fit the diagram"), [0, 1, 2, 4, 5, 6]);
    let _ = app.update(Message::PickerSubmit);
    press(&mut app, Command::Palette);
    let picker = app.picker.as_ref().unwrap();
    assert_eq!(picker.chosen(), Some(&picker::Choice::Run(Command::Fit)));
    assert!(picker.is_recent(0) && !picker.is_recent(1));
    // A letter typed sorts by the match again; the label stays recent.
    let _ = app.update(Message::PickerInput("save as".into()));
    let picker = app.picker.as_ref().unwrap();
    assert_eq!(picker.chosen(), Some(&picker::Choice::Run(Command::SaveAs)));
}

#[test]
fn an_empty_page_starts_from_a_template_and_nothing_else_does() {
    let mut app = open(&[]);
    press(&mut app, Command::NewTab);
    act(&mut app, Action::SelectAll);
    act(&mut app, Action::Backspace);
    assert_eq!(app.doc().text(), "");
    press(&mut app, Command::StartFrom(Language::Mermaid));
    assert_eq!(app.doc().text(), "flowchart LR\n  A --> B\n");
    // Text that is there stays.
    press(&mut app, Command::StartFrom(Language::PlantUml));
    assert_eq!(app.doc().text(), "flowchart LR\n  A --> B\n");
}

/// Writes `editor-palette-recent` (the palette after a command was chosen
/// from it) and `editor-empty` (an empty page that does not draw) when
/// OMASPEC_SNAPSHOT_DIR is set.
/// Writes `editor-markdown` when OMASPEC_SNAPSHOT_DIR is set: a Markdown
/// document, its fences highlighted in their languages, the caret in the
/// second diagram and the pane showing that one.
#[test]
fn snapshot_markdown_document() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("snapshot-markdown");
    let file = work.join("README.md");
    let text = "# Door\n\nThe door's states, and a visit.\n\n```plantuml\n@startuml\ntitle Door\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n```\n\n\
                A visit, checked against it:\n\n```mermaid\nsequenceDiagram\n  User->>Door: open\n  User->>Door: close\n```\n";
    std::fs::write(&file, text).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    app.doc_mut().place_caret(18, 4);
    assert!(app.doc_mut().caret_moved());
    let source = app.doc_mut().source_if_new().unwrap();
    show(&mut app, &source, Language::Mermaid);
    app.doc_mut().paper.document = true;
    shoot(&mut app, &dir, "editor-markdown");
}

#[test]
fn snapshot_palette_and_empty_page() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("empty-page");
    let file = work.join("door.puml");
    let door =
        "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n";
    std::fs::write(&file, door).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    show(&mut app, door, Language::PlantUml);
    press(&mut app, Command::Palette);
    let _ = app.update(Message::PickerInput("fit the".into()));
    let _ = app.update(Message::PickerSubmit);
    press(&mut app, Command::Palette);
    shoot(&mut app, &dir, "editor-palette-recent");
    press(&mut app, Command::Cancel);

    // The export prompt with its looks, dark chosen.
    press(&mut app, Command::ExportSvg);
    let _ = app.update(Message::PromptLook(ExportLook::Look(
        crate::look::Look::Dark,
    )));
    shoot(&mut app, &dir, "editor-export-looks");
    press(&mut app, Command::Cancel);

    press(&mut app, Command::NewTab);
    act(&mut app, Action::SelectAll);
    act(&mut app, Action::Backspace);
    let mut renderer = omaspec_render::Renderer::new(&omaspec_render::Config {
        java_fallback: false,
        ..Default::default()
    });
    let Err(err) = renderer.render("", Language::PlantUml) else {
        panic!("an empty page draws");
    };
    let key = app.doc().key;
    let paper = &mut app.doc_mut().paper;
    let id = paper.pretend_next();
    let _ = paper.rendered(answer(key, id, Err(err)));
    shoot(&mut app, &dir, "editor-empty");
    let _ = std::fs::remove_dir_all(work);
}

/// The name at the caret lights on the sheet. A comment, a mark and a
/// play do not; when the play is over the name lights again.
#[test]
fn the_caret_lights_its_name_on_the_sheet() {
    let source = "\
@startuml
' Player is a note
[*] --> Player
Player --> Idle : stop
@enduml
";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, source);
    let source = app.doc().text();
    show(&mut app, &source, Language::PlantUml);

    let at = |text: &str, word: &str, which: usize| {
        let mut from = 0;
        for _ in 0..which {
            from += text[from..].find(word).unwrap() + word.len();
        }
        let start = from + text[from..].find(word).unwrap();
        u32::try_from(start + word.len() / 2).unwrap()
    };
    let holds = |app: &App, label: &str| {
        let paper = &app.doc().paper;
        let Some(aim) = paper.breath_target() else {
            return false;
        };
        let on_screen = paper
            .view
            .on_screen(aim, iced::Rectangle::with_size(paper.viewport()));
        let spot = paper.screen_of(label);
        spot.x >= on_screen.x - 1.0
            && spot.x <= on_screen.x + on_screen.width + 1.0
            && spot.y >= on_screen.y - 1.0
            && spot.y <= on_screen.y + on_screen.height + 1.0
    };

    act(&mut app, Action::PlaceCaret(at(&source, "Player", 0)));
    assert!(app.doc().paper.breath_target().is_none());

    act(&mut app, Action::PlaceCaret(at(&source, "Player", 1)));
    assert!(
        holds(&app, "Player"),
        "{:?}",
        app.doc().paper.breath_target()
    );
    assert!(!holds(&app, "Idle"));

    act(&mut app, Action::PlaceCaret(at(&source, "Idle", 0)));
    assert!(holds(&app, "Idle"), "{:?}", app.doc().paper.breath_target());
    assert!(!holds(&app, "Player"));

    let arrow = u32::try_from(source.find("-->").unwrap()).unwrap() + 1;
    act(&mut app, Action::PlaceCaret(arrow));
    assert!(app.doc().paper.breath_target().is_none());

    act(&mut app, Action::PlaceCaret(at(&source, "stop", 0)));
    assert!(holds(&app, "stop"), "{:?}", app.doc().paper.breath_target());

    press(&mut app, Command::Play);
    assert!(
        app.doc().paper.breath_target().is_none(),
        "{:?}",
        app.notice
    );
    let key = app.doc().key;
    let _ = app.update(Message::Paper(key, paper::Message::PlayGone));
    assert!(holds(&app, "stop"), "{:?}", app.doc().paper.breath_target());
}

/// The PlantUML `file` in the first tab with a line added and one
/// deleted, as the renderer without Java answers it.
fn shown(file: &Path) -> App {
    let mut app = open(&[file.to_owned()]);
    let main = app.main;
    let _ = app.update(Message::ScaleFactor(main, 2.0));
    let text = app.doc().text();
    let at = |line: &str| u32::try_from(text.find(line).unwrap()).unwrap();
    act(&mut app, Action::PlaceCaret(at("else wrong")));
    act(&mut app, Action::DeleteLine);
    act(&mut app, Action::PlaceCaret(at("alt password")));
    paste(&mut app, "User -> App : remember me\nend\n");
    let key = app.doc().key;
    due(&mut app, Alarm::Lint(key));
    let mut renderer = omaspec_render::Renderer::new(&omaspec_render::Config {
        java_fallback: false,
        ..Default::default()
    });
    // An `end` before any group: a mistake PlantUML refuses too.
    let Err(err) = renderer.render(&app.doc().text(), Language::PlantUml) else {
        panic!("the unfinished login draws");
    };
    let paper = &mut app.doc_mut().paper;
    paper.pretend_requested(1);
    let _ = paper.rendered(answer(key, 1, Err(err)));
    app
}

/// Draws `source` in the active tab's diagram pane, as a render would.
/// `source` drawn in the active tab as the app sends it: in the Omarchy
/// colors while the diagrams follow them, the answer put back on the file.
fn show(app: &mut App, source: &str, language: Language) {
    let key = app.doc().key;
    let _ = app.update(Message::Paper(
        key,
        paper::Message::Viewport(Size::new(600.0, 560.0)),
    ));
    let (shown, pending) = app.diagram_source(source, language);
    let id = app.doc_mut().paper.pretend_next();
    if let Some(pending) = pending {
        app.pending.insert((key, id), pending);
    }
    let mut reply = answer(key, id, Ok(drawn(&shown, language)));
    reply.language = language;
    reply.source = shown;
    app.untangle(&mut reply);
    let task = app.doc_mut().paper.rendered(reply);
    run_pane(app, key, task);
    // It has faded in, or glided, as a reader finds it: the canvas
    // says so when the motion ends.
    send(app, Message::Paper(key, paper::Message::Faded));
}

/// Settles what the window animates: the tab highlight and the focus frame
/// where they end, the highlighting caught up as frame by frame.
fn settle(app: &mut App) {
    app.tab_fade = Animation::new(true);
    app.focus_fade = Animation::new(true);
    let key = app.doc().key;
    for _ in 0..20 {
        let _ = app.update(Message::Editor(key, scrive_iced::Event::HighlightSweep));
    }
}

fn shoot(app: &mut App, dir: &Path, name: &str) {
    shoot_at(app, dir, name, Size::new(1200.0, 640.0));
}

/// The speaker's view while a scenario is presented: the clock, where the
/// play is, the notes of its step and the keys.
#[test]
fn snapshot_presenter() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let theme = theme_named("tokyo-night", omaspec_theme::Palette::fallback());
    let mut app = App::themed(Start::default(), None, theme).0;
    let (main, size) = (app.main, Size::new(1360.0, 820.0));
    let _ = app.update(Message::WindowSized(main, size));
    let order = "@startuml\n' An order, from the basket to the door.\nactor Alice\nparticipant Shop\nparticipant Stock\n' Alice has chosen a book.\n' Ask the room: who has ordered online this week?\nAlice -> Shop : order\n' The shop holds the book for her.\nShop -> Stock : reserve\nShop -> Alice : confirmed\n@enduml\n";
    select_all_and_paste(&mut app, order);
    show(&mut app, order, Language::PlantUml);
    press(&mut app, Command::Present);
    let diagram = app.detached.expect("the diagram window");
    let _ = app.update(Message::Keyed(diagram, Command::PlayAsk(paper::Ask::Next)));
    app.presented_line(app.doc().key, Some(7));
    settle(&mut app);
    let settings = iced::Settings {
        default_font: app.font,
        fonts: scrive_iced::required_fonts()
            .iter()
            .map(|f| std::borrow::Cow::Borrowed(*f))
            .collect(),
        ..Default::default()
    };
    let mut ui = iced_test::simulator::Simulator::with_size(settings, size, app.view(main));
    ui::snapshot(&mut ui, &app.theme, &dir, "presenter");
}

fn shoot_at(app: &mut App, dir: &Path, name: &str, size: Size) {
    settle(app);
    let settings = iced::Settings {
        default_font: app.font,
        fonts: scrive_iced::required_fonts()
            .iter()
            .map(|f| std::borrow::Cow::Borrowed(*f))
            .collect(),
        ..Default::default()
    };
    let mut ui = iced_test::simulator::Simulator::with_size(settings, size, app.main_view());
    // With the keys elsewhere the caret gives way, as `apply_keyboard_focus`
    // has it: a click in the empty end of the tab bar takes the editor's focus.
    if app.focus != Pane::Source {
        ui.point_at(iced::Point::new(size.width - 8.0, 18.0));
        let _ = ui.simulate(iced_test::simulator::click());
    }
    ui::snapshot(&mut ui, &app.theme, dir, name);
}

use super::screen::{Screen, Shot};

/// Drawn without a GPU, by iced's tiny-skia, as `omaspec play` draws
/// where there is none: the soft light round a played message stays
/// round it. Its rows were the paper's whole outline in a clip, which
/// that renderer does not keep for fills, and stacked into one solid
/// column from the paper's top to its bottom.
#[test]
fn a_played_message_s_light_stays_round_it_without_a_gpu() {
    let source = "@startuml\nhide footbox\nparticipant Alice\nparticipant Bob\nAlice -> Bob : a message long enough to make the paper wide\nBob --> Alice : and an answer\n@enduml\n";
    let work = temp_dir("software-spot");
    let file = work.join("talk.puml");
    std::fs::write(&file, source).unwrap();
    let start = Start {
        files: vec![file],
        ..Start::default()
    };
    let theme = theme_named("tokyo-night", omaspec_theme::Palette::fallback());
    let mut app = App::themed(start, None, theme).0;
    // The file's own white paper.
    follow_theme(&mut app, false);
    show(&mut app, source, Language::PlantUml);
    settle(&mut app);
    let mut screen = Screen::drawn_by(&app, 1.0, Some("tiny-skia")).unwrap();
    let _ = app.update(Message::Command(Command::Play));
    let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Next)));
    app.doc_mut().paper.freeze_play(Duration::from_secs(3));
    let shot = screen.shoot(&app);

    // The paper's top edge, and a row just under it, above all it shows.
    let top = shot.first((900, 60), (0, 1), 0x48);
    let row = top.1 + 3;
    let left = shot.first((620, row + 40), (1, 0), 0x48).0;
    let mut right = 1190;
    while shot.red((right, row + 40)) <= 0x48 {
        right -= 1;
    }
    assert!(right > left + 200, "the paper from {left} to {right}");
    let pixel = |x: usize| {
        let at = (row * shot.width + x) * 4;
        [shot.rgba[at], shot.rgba[at + 1], shot.rgba[at + 2]]
    };
    let first = pixel(left + 16);
    for x in left + 16..right - 16 {
        let seen = pixel(x);
        let off = (0..3).map(|c| seen[c].abs_diff(first[c])).max().unwrap();
        assert!(off <= 3, "({x}, {row}): {seen:?} beside {first:?}");
    }
    let _ = std::fs::remove_dir_all(&work);
}

/// At a fractional scale, as on a 1.5 screen, when OMASPEC_SNAPSHOT_DIR
/// is set: the paper's edge and glow keep their pixels wherever a pan
/// leaves them; the veil of a play leaves no light fleck in the paper's
/// corners, nor a lit state's picture in its own; the red edge of a
/// diagram that does not draw lies over the veil; and a diagram dragged
/// over the source text stays in its pane.
/// Writes `scale-1.5-paper`, `scale-1.5-play`, `scale-1.5-stale` and
/// `scale-1.5-dragged`.
#[test]
fn snapshot_fractional_scale() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let door = "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\nClosed --> Locked : lock\nLocked --> Closed : unlock\n@enduml\n";
    let work = temp_dir("fractional");
    let file = work.join("door.puml");
    std::fs::write(&file, door).unwrap();
    let start = Start {
        files: vec![file],
        ..Start::default()
    };
    let theme = theme_named("tokyo-night", omaspec_theme::Palette::fallback());
    let mut app = App::themed(start, None, theme).0;
    let main = app.main;
    let _ = app.update(Message::ScaleFactor(main, 1.5));
    // The file's own white paper, whose edge stands out on Tokyo Night.
    follow_theme(&mut app, false);
    show(&mut app, door, Language::PlantUml);
    settle(&mut app);
    let scale = 1.5;
    let px = |logical: f32| (logical * scale).round() as usize;
    let mut screen = Screen::new(&app, scale).unwrap();

    // The white paper on Tokyo Night: from the middle of the pane up, and
    // from its left side across.
    let (down, right) = ((0, 1), (1, 0));
    let mut profiles = None;
    for step in 0..6 {
        if step > 0 {
            let _ = app.doc_mut().paper.pan(0.23, 0.17);
        }
        let shot = screen.shoot(&app);
        if step == 0 {
            shot.save(&dir.join("scale-1.5-paper.png"));
        }
        let top = shot.first((px(900.0), px(60.0)), down, 0x80);
        let left = shot.first((px(620.0), top.1 + px(60.0)), right, 0x80);
        let seen = (shot.across(top, down), shot.across(left, right));
        match &profiles {
            None => profiles = Some(seen),
            Some(first) => assert_eq!(&seen, first, "the edge after pan {step}"),
        }
    }

    // The veil covers the paper to its rounded edge, corners too.
    let _ = app.update(Message::Command(Command::Play));
    app.doc_mut().paper.freeze_play(Duration::from_secs(3));
    let shot = screen.shoot(&app);
    shot.save(&dir.join("scale-1.5-play.png"));
    let top = shot.first((px(900.0), px(60.0)), down, 0x48);
    let left = shot.first((px(620.0), top.1 + px(60.0)), right, 0x48);
    let veiled = shot.red((left.0 + px(20.0), top.1 + 2));
    for y in top.1 - 3..top.1 + px(12.0) {
        for x in left.0 - 3..left.0 + px(12.0) {
            let red = shot.red((x, y));
            assert!(red <= veiled + 1, "({x}, {y}): {red:#x} over {veiled:#x}");
        }
    }

    // The lit state's picture shows within its rounded outline only; its
    // clip's corners lie under the veil like the rest.
    let (zoom, closed) = {
        let paper = &app.doc().paper;
        let map = &paper.diagram.as_ref().unwrap().drawn.map;
        let spot = map.states.iter().find(|s| s.name == "Closed").unwrap();
        (paper.view.zoom * scale, spot.rect)
    };
    let on = |x: f32, y: f32| {
        (
            left.0 + (x * zoom).round() as usize,
            top.1 + (y * zoom).round() as usize,
        )
    };
    let mut outline_top = on(closed.x + closed.w * 0.75, closed.y);
    outline_top.1 -= 12;
    while !shot.accent(outline_top) {
        outline_top.1 += 1;
    }
    let mut outline_left = on(closed.x, closed.y + closed.h * 0.25);
    outline_left.0 -= 12;
    while !shot.accent(outline_left) {
        outline_left.0 += 1;
    }
    for y in outline_top.1 + 1..=outline_top.1 + 2 {
        for x in outline_left.0 + 1..=outline_left.0 + 2 {
            let red = shot.red((x, y));
            assert!(red <= 0xB0, "the lit corner at ({x}, {y}): {red:#x}");
        }
    }

    // The text stops drawing: the red edge stays red over the veil.
    let broken = "@startuml\n[*] --> Closed\nClosed --> \n@enduml\n";
    let mut renderer = omaspec_render::Renderer::new(&omaspec_render::Config {
        java_fallback: false,
        ..Default::default()
    });
    let Err(err) = renderer.render(broken, Language::PlantUml) else {
        panic!("the broken door draws");
    };
    let key = app.doc().key;
    let paper = &mut app.doc_mut().paper;
    let id = paper.pretend_next();
    let _ = paper.rendered(answer(key, id, Err(err)));
    let stale = screen.shoot(&app);
    stale.save(&dir.join("scale-1.5-stale.png"));
    let red = stale.red(left).saturating_sub(stale.green(left));
    assert!(red > 0x50, "the edge inside the paper: {red:#x}");

    // Dragged over the source text, the picture stops at its pane. Its left
    // edge goes to 500, 100 past the pane's, however wide the paper is.
    let below_text = |shot: &Shot| -> Vec<u8> {
        (px(300.0)..px(470.0))
            .flat_map(|y| (px(340.0)..px(580.0)).map(move |x| (x, y)))
            .map(|at| shot.red(at))
            .collect()
    };
    let before = below_text(&stale);
    let _ = app.doc_mut().paper.pan(500.0 - left.0 as f32 / scale, 0.0);
    let dragged = screen.shoot(&app);
    dragged.save(&dir.join("scale-1.5-dragged.png"));
    assert!(
        dragged.red((px(612.0), left.1)) > 0x48,
        "the paper reaches past the pane"
    );
    assert!(
        below_text(&dragged) == before,
        "the source text is drawn over"
    );
    let _ = std::fs::remove_dir_all(work);
}

#[test]
fn compare_tells_the_changes_in_behavior() {
    let mut app = open(&[]);
    select_all_and_paste(
        &mut app,
        "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n",
    );
    press(&mut app, Command::NewTab);
    // The same door in Mermaid, which now jams.
    select_all_and_paste(
        &mut app,
        "stateDiagram-v2\n[*] --> Closed\nClosed --> Open : open\nOpen --> Jammed : close\n",
    );
    press(&mut app, Command::Compare);
    let _ = app.update(Message::PickerSubmit);
    let c = app.compare.as_ref().expect("comparing");
    let messages: Vec<&str> = c
        .behavior
        .as_ref()
        .unwrap()
        .iter()
        .map(|change| change.message.as_str())
        .collect();
    assert!(
        messages.contains(&"On close, Open now goes to Jammed instead of Closed."),
        "{messages:?}"
    );
    press(&mut app, Command::CompareDiff);
    press(&mut app, Command::CompareBehavior);
    let c = app.compare.as_ref().unwrap();
    assert!(c.show_behavior && !c.show_diff);

    // Edited back, the behavior is the same again.
    select_all_and_paste(
        &mut app,
        "stateDiagram-v2\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n",
    );
    let a = app.doc().key;
    due(&mut app, Alarm::Render(a));
    let c = app.compare.as_ref().unwrap();
    assert_eq!(c.behavior, Ok(Vec::new()));
}

#[test]
fn convert_opens_the_other_language_in_a_new_tab() {
    let mut app = open(&[]);
    select_all_and_paste(
        &mut app,
        "@startuml\n[*] --> Idle\nIdle --> Busy : job\nstate Busy #pink\n@enduml\n",
    );
    press(&mut app, Command::Convert);
    assert_eq!(app.docs.len(), 2);
    assert_eq!(app.doc().language, Language::Mermaid);
    assert!(app.doc().text().contains("Idle --> Busy : job"));
    let notice = app.notice.clone().unwrap();
    assert!(
        notice.starts_with("written in Mermaid in a new tab; Colors"),
        "{notice}"
    );

    select_all_and_paste(
        &mut app,
        "@startuml\nA -> B : x\nref over A, B : more\n@enduml\n",
    );
    press(&mut app, Command::Convert);
    assert_eq!(app.docs.len(), 2);
    let notice = app.notice.clone().unwrap();
    assert_eq!(notice, "not written in Mermaid: line 3: Mermaid has no ref");
}

#[test]
fn a_new_project_is_made_shown_and_its_first_diagram_opened() {
    let dir = temp_dir("new-project");
    let shop = dir.join("shop");
    let mut app = open(&[]);
    press(&mut app, Command::NewProject);
    assert_eq!(app.picker.as_ref().unwrap().kind, Kind::NewProject);
    // PlantUML, PlantUML with git, Mermaid, Mermaid with git.
    let _ = app.update(Message::PickerClick(2));
    assert_eq!(app.mode(app.main), Mode::Prompt);
    assert_eq!(
        app.prompt.as_ref().unwrap().asking,
        Asking::NewProject {
            language: Language::Mermaid,
            git: false
        }
    );
    let _ = app.update(Message::PromptInput(shop.display().to_string()));
    let _ = app.update(Message::PromptSubmit);
    assert!(app.prompt.is_none(), "{:?}", app.notice);
    let root = std::fs::canonicalize(&shop).unwrap();
    assert_eq!(app.folder.as_deref(), Some(root.as_path()));
    assert_eq!(app.project_name.as_deref(), Some("shop"));
    assert_eq!(app.docs.len(), 1);
    // The untouched new tab gave way to the project's file, which shows
    // the map made from its first diagram.
    assert_eq!(app.doc().path, Some(root.join(omaspec_core::project::FILE)));
    assert!(app.doc().is_project());
    assert!(root.join("shop.mmd").exists() && !root.join("system.mmd").exists());
    let notice = app.notice.clone().unwrap();
    assert!(
        notice.starts_with("new project shop: omaspec-project.toml, shop.mmd"),
        "{notice}"
    );

    // The next one is suggested beside it; the same folder again is refused
    // and the prompt stays open.
    press(&mut app, Command::NewProject);
    let _ = app.update(Message::PickerSubmit);
    let prompt = app.prompt.as_ref().unwrap();
    assert_eq!(
        prompt.input,
        format!("{}/", root.parent().unwrap().display())
    );
    let _ = app.update(Message::PromptInput(shop.display().to_string()));
    let _ = app.update(Message::PromptSubmit);
    assert!(app.prompt.is_some());
    assert!(app.notice.as_deref().unwrap().contains("a project already"));
    press(&mut app, Command::Cancel);

    // The sidebar is headed by the project's name; a folder inside the
    // project belongs to it; a file that does not hold is told.
    let file = root.join(omaspec_core::project::FILE);
    std::fs::write(&file, "name = \"Laden\"\n").unwrap();
    let main = app.main;
    let _ = app.update(Message::Focused(main));
    assert_eq!(app.project_name.as_deref(), Some("Laden"));
    std::fs::create_dir_all(root.join("orders")).unwrap();
    let _ = app.set_folder(Some(root.join("orders")));
    assert_eq!(app.project_name, None);
    assert_eq!(app.folder_project(), Some(root.clone()));
    std::fs::write(&file, "name = Laden\n").unwrap();
    let _ = app.set_folder(Some(root.clone()));
    assert_eq!(app.project_name, None);
    let notice = app.notice.clone().unwrap();
    assert!(notice.starts_with("omaspec-project.toml:1: "), "{notice}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Collects the ids of the widgets that hold the keyboard focus.
struct AllFocused(Vec<String>);

impl iced::advanced::widget::Operation for AllFocused {
    fn focusable(
        &mut self,
        id: Option<&iced::advanced::widget::Id>,
        _bounds: iced::Rectangle,
        state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
        if state.is_focused() {
            self.0.push(format!("{id:?}"));
        }
    }
    fn traverse(
        &mut self,
        operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<()>),
    ) {
        operate(self);
    }
}

/// The editor window as iced runs it: the widget tree kept between
/// updates, each update's widget operations (focus) run on the tree built
/// after it, keys going to whichever widget has the focus.
struct Live {
    cache: iced_runtime::user_interface::Cache,
    renderer: iced::Renderer,
}

impl Live {
    fn new(app: &mut App, start: Task<Message>) -> Live {
        use iced::advanced::renderer::Headless;
        let renderer = iced_test::futures::futures::executor::block_on(iced::Renderer::new(
            app.font,
            iced::Pixels(16.0),
            None,
        ))
        .expect("a headless renderer");
        let mut live = Live {
            cache: iced_runtime::user_interface::Cache::default(),
            renderer,
        };
        live.run(app, vec![start], Vec::new());
        live
    }

    /// Delivers `events` to the window, then every message they and the
    /// tasks bring, as iced does.
    fn send(&mut self, app: &mut App, events: Vec<iced::Event>) {
        let mut messages = Vec::new();
        let mut ui = self.build(app);
        let _ = ui.update(
            &events,
            iced::mouse::Cursor::Unavailable,
            &mut self.renderer,
            &mut iced::advanced::clipboard::Null,
            &mut messages,
        );
        self.cache = ui.into_cache();
        self.run(app, Vec::new(), messages);
    }

    fn command(&mut self, app: &mut App, command: Command) {
        self.run(app, Vec::new(), vec![Message::Command(command)]);
    }

    fn run(&mut self, app: &mut App, mut tasks: Vec<Task<Message>>, mut messages: Vec<Message>) {
        use iced::futures::StreamExt;
        loop {
            tasks.extend(messages.drain(..).map(|m| app.update(m)));
            if tasks.is_empty() {
                return;
            }
            let mut operations = Vec::new();
            let waker = iced::futures::task::noop_waker_ref();
            let mut context = std::task::Context::from_waker(waker);
            for task in tasks.drain(..) {
                let Some(mut stream) = iced_runtime::task::into_stream(task) else {
                    continue;
                };
                while let std::task::Poll::Ready(Some(action)) =
                    stream.poll_next_unpin(&mut context)
                {
                    match action {
                        iced_runtime::Action::Widget(op) => operations.push(op),
                        iced_runtime::Action::Output(m) => messages.push(m),
                        _ => {}
                    }
                }
            }
            let mut ui = self.build(app);
            for mut op in operations {
                loop {
                    ui.operate(&self.renderer, op.as_mut());
                    match op.finish() {
                        iced::advanced::widget::operation::Outcome::Chain(next) => op = next,
                        _ => break,
                    }
                }
            }
            self.cache = ui.into_cache();
        }
    }

    /// The ids of every widget that holds the keyboard focus.
    fn focused(&mut self, app: &App) -> Vec<String> {
        let mut all = AllFocused(Vec::new());
        let mut ui = self.build(app);
        ui.operate(&self.renderer, &mut all);
        self.cache = ui.into_cache();
        all.0
    }

    fn build<'a>(
        &mut self,
        app: &'a App,
    ) -> iced_runtime::UserInterface<'a, Message, iced::Theme, iced::Renderer> {
        iced_runtime::UserInterface::build(
            app.main_view(),
            Size::new(1200.0, 800.0),
            std::mem::take(&mut self.cache),
            &mut self.renderer,
        )
    }
}

/// A question asked from the command list gets the keys alone. The
/// picker coming and going once rebuilt the widgets under it, and the new
/// source editor took the keys as well.
#[test]
fn what_is_typed_after_the_command_list_goes_to_the_prompt_only() {
    let enter = || iced_test::simulator::tap_key(Named::Enter, None).collect::<Vec<_>>();
    let typed = |text: &str| iced_test::simulator::typewrite(text).collect::<Vec<_>>();
    for (command, lists) in [("new project", 2), ("open a diagram", 1)] {
        let mut app = open(&[]);
        let start = app.focus_editor();
        let mut live = Live::new(&mut app, start);
        live.send(&mut app, typed("a"));
        let text = app.doc().text();
        assert!(
            text.contains('a'),
            "the editor has the keys at first: {text:?}"
        );

        live.command(&mut app, Command::Palette);
        assert_eq!(live.focused(&app), ["Some(Id(Custom(\"picker\")))"]);
        live.send(&mut app, typed(command));
        for _ in 0..lists {
            live.send(&mut app, enter());
        }
        assert!(app.prompt.is_some(), "{command}");
        assert_eq!(
            live.focused(&app),
            ["Some(Id(Custom(\"prompt\")))"],
            "{command}"
        );
        let before = app.prompt.as_ref().unwrap().input.clone();
        live.send(&mut app, typed("shop"));
        assert_eq!(app.prompt.as_ref().unwrap().input, format!("{before}shop"));
        assert_eq!(
            app.doc().text(),
            text,
            "{command}: the editor took the keys too"
        );

        // Escape gives the keys back to the editor.
        live.command(&mut app, Command::Cancel);
        assert_eq!(
            live.focused(&app),
            ["Some(Id(Custom(\"editor-1\")))"],
            "{command}"
        );
    }
}

/// Draws the active tab's diagram linked into its project, as a render
/// with the project's diagrams would.
fn show_linked(app: &mut App) {
    let key = app.doc().key;
    // About the pane of a screenshot's window, as in `show`.
    let _ = app.update(Message::Paper(
        key,
        paper::Message::Viewport(Size::new(600.0, 560.0)),
    ));
    let (atlas, own) = app.linked_of(key).expect("a project");
    let text = app.doc().text();
    let language = app.doc().language;
    // As `dispatch` sends it: in the Omarchy colors when the diagram
    // follows them, and the answer put back on the file.
    let (shown, pending) = app.diagram_source(&text, language);
    let drawn = linked_drawing(&shown, language, own.as_deref(), &atlas);
    let id = app.doc_mut().paper.pretend_next();
    let mut reply = answer(key, id, Ok(drawn));
    reply.language = language;
    reply.source = shown;
    if let Some(pending) = pending {
        app.pending.insert((key, id), pending);
        app.untangle(&mut reply);
    }
    let task = app.doc_mut().paper.rendered(reply);
    run_pane(app, key, task);
    // It has faded in, or glided, as a reader finds it: the canvas
    // says so when the motion ends.
    send(app, Message::Paper(key, paper::Message::Faded));
}

/// `source` drawn as a diagram of its project, as the worker draws it.
fn linked_drawing(
    source: &str,
    language: Language,
    own: Option<&str>,
    atlas: &omaspec_render::Atlas,
) -> crate::worker::Drawn {
    let mut renderer = omaspec_render::Renderer::new(&omaspec_render::Config {
        java_fallback: false,
        ..Default::default()
    });
    let out = renderer
        .render_linked(source, language, None, own, atlas)
        .unwrap();
    crate::worker::Drawn::of(out).unwrap()
}

/// Draws the document `key`, open in a tab or not shown, as a diagram of
/// its project, and hands the answer in as the worker does.
fn deliver_linked(app: &mut App, key: u64) -> Task<Message> {
    let (atlas, own) = app.linked_of(key).expect("a project");
    let doc = app.docs.iter().find(|d| d.key == key).expect("the tab");
    let (text, language) = (doc.text(), doc.language);
    let drawn = linked_drawing(&text, language, own.as_deref(), &atlas);
    let doc = app.docs.iter_mut().find(|d| d.key == key).expect("the tab");
    let id = doc.paper.pretend_next();
    let mut reply = answer(key, id, Ok(drawn));
    reply.language = language;
    reply.source = text.into();
    app.update(Message::Worker(worker::Event::Rendered(Box::new(reply))))
}

/// Whether a diagram of `size`, laid into `room` as large as fits and
/// centered, lies at `place`, to a pixel.
fn lies_at(size: Size, room: iced::Rectangle, place: iced::Rectangle) -> bool {
    let k = (room.width / size.width).min(room.height / size.height);
    let laid = iced::Rectangle::new(
        room.center() - iced::Vector::new(size.width * k / 2.0, size.height * k / 2.0),
        size * k,
    );
    (laid.x - place.x).abs() < 1.0
        && (laid.y - place.y).abs() < 1.0
        && (laid.width - place.width).abs() < 1.0
        && (laid.height - place.height).abs() < 1.0
}

/// Where the link called `name` is on screen in the active tab.
fn link_on_screen(app: &App, name: &str) -> iced::Point {
    let paper = &app.doc().paper;
    let link = paper
        .links()
        .iter()
        .find(|l| l.name == name)
        .unwrap_or_else(|| panic!("no link {name}: {:?}", paper.links()));
    paper
        .view
        .on_screen(
            paper::link_rect(link),
            iced::Rectangle::with_size(paper.viewport()),
        )
        .center()
}

#[test]
fn a_click_on_a_tile_or_a_linked_state_zooms_into_its_diagram_and_back() {
    let root = temp_dir("links");
    let write = |file: &str, text: &str| std::fs::write(root.join(file), text).unwrap();
    write("omaspec-project.toml", "name = \"shop\"\n");
    write(
        "shop.puml",
        "@startuml\ntitle Shop\n[*] --> Open\n@enduml\n",
    );
    write(
        "orders.puml",
        "@startuml\ntitle Orders\n[*] --> New\nNew --> Checkout : pay\n@enduml\n",
    );
    write(
        "checkout.puml",
        "@startuml\ntitle Checkout\nstart\n:Pay;\nstop\n@enduml\n",
    );
    write(
        "refund.puml",
        "@startuml\ntitle Refund\n[*] --> Asked\n@enduml\n",
    );
    let root = std::fs::canonicalize(&root).unwrap();
    let mut app = open(&[root.join("omaspec-project.toml")]);
    let (specs, atlas) = specs::read_project(&root);
    let _ = app.update(Message::Specs(
        root.clone(),
        Arc::new(specs),
        Arc::new(atlas),
    ));

    // The project's map, made from its diagrams: each of them a tile.
    show_map(&mut app);
    let tiles: Vec<(&str, bool)> = app
        .doc()
        .paper
        .links()
        .iter()
        .map(|l| (l.name.as_str(), l.tile))
        .collect();
    assert_eq!(
        tiles,
        [
            ("Checkout", true),
            ("Orders", true),
            ("Refund", true),
            ("Shop", true)
        ]
    );
    let orders = link_on_screen(&app, "Orders");

    // A click zooms into Orders; once there, Orders opens.
    let map = app.doc().key;
    let before = app.doc().paper.view;
    // Orders grows out of the room of its tile's picture, which lies in
    // the tile above its words.
    let orders_tile = app
        .doc()
        .paper
        .links()
        .iter()
        .find(|l| l.name == "Orders")
        .unwrap()
        .clone();
    let orders_box = paper::link_room(&orders_tile);
    let orders_card = paper::link_rect(&orders_tile);
    assert!(
        orders_box.x >= orders_card.x
            && orders_box.y >= orders_card.y
            && orders_box.x + orders_box.width <= orders_card.x + orders_card.width
            && orders_box.y + orders_box.height < orders_card.y + orders_card.height - 20.0,
        "{orders_box:?} in {orders_card:?}"
    );
    let _ = app.update(Message::Paper(map, paper::Message::Follow(orders)));
    assert!(app.following.is_some());
    // Orders opens at once, in the background; the zoom waits for its
    // size, then runs on one way to where Orders shows in its tab: no
    // jump when it opens, and no turn on the way. Its picture, coming
    // later, fades in where the zoom is by then.
    assert_eq!(app.doc().paper.view, before);
    let target = app
        .docs
        .iter()
        .find(|d| d.path == Some(root.join("orders.puml")))
        .expect("Orders open")
        .key;
    assert_ne!(target, map);
    // Orders is drawn; its picture is still on its way.
    let drawn = deliver_linked(&mut app, target);
    let dive = app
        .doc()
        .paper
        .glide()
        .expect("the zoom runs on the size alone");
    assert!(app.doc().paper.view.zoom > before.zoom);
    // The picture comes: the zoom goes on as it was.
    run(&mut app, drawn);
    assert_eq!(app.doc().paper.glide(), Some(dive), "one way, not turned");
    // Its picture lies on the tile's, so it is asked for in smaller
    // copies too.
    assert!(app.doc().paper.small_copies() > 0);
    let landing = app
        .docs
        .iter()
        .find(|d| d.key == target)
        .and_then(|d| d.paper.showing())
        .expect("Orders drawn");
    let pane = iced::Rectangle::with_size(app.doc().paper.viewport());
    let held = app.doc().paper.view.on_screen(orders_box, pane);
    assert!(
        lies_at(landing.size, held, landing.place),
        "{held:?} holds Orders elsewhere than {:?}",
        landing.place
    );
    due(&mut app, Alarm::Follow);
    assert_eq!(app.doc().path, Some(root.join("orders.puml")));
    let names = |app: &App| -> Vec<String> { app.trail.iter().map(|s| s.name.clone()).collect() };
    // The trail starts at the project's map, called by the project's name.
    assert_eq!(names(&app), ["shop", "Orders"]);
    assert!(app.trail_view().is_some());
    // The map keeps the view it had, for a click on its tab, and the
    // picture the way back zooms out over.
    assert_eq!(app.docs[0].paper.view, before);
    assert!(app.docs[0].paper.overview_shown());

    // In Orders, the state Checkout leads on.
    show_linked(&mut app);
    let links: Vec<(&str, bool)> = app
        .doc()
        .paper
        .links()
        .iter()
        .map(|l| (l.name.as_str(), l.tile))
        .collect();
    assert_eq!(links, [("Checkout", false)]);
    let orders_key = app.doc().key;
    let checkout = link_on_screen(&app, "Checkout");
    let checkout_box = paper::link_rect(&app.doc().paper.links()[0]);
    send(
        &mut app,
        Message::Paper(orders_key, paper::Message::Follow(checkout)),
    );
    // A state shows no picture of its diagram: none to lay on it small.
    assert_eq!(app.doc().paper.small_copies(), 0);
    due(&mut app, Alarm::Follow);
    assert_eq!(app.doc().path, Some(root.join("checkout.puml")));
    assert_eq!(names(&app), ["shop", "Orders", "Checkout"]);
    show_linked(&mut app);
    let leaving = app.doc().paper.showing().expect("Checkout drawn");

    // Alt+Left zooms back out to Orders; the trail back to the map.
    assert_eq!(
        shortcut(&Key::Named(Named::ArrowLeft), Modifiers::ALT, Mode::Editing),
        Some(Command::Back)
    );
    press(&mut app, Command::Back);
    assert_eq!(app.doc().path, Some(root.join("orders.puml")));
    assert_eq!(names(&app), ["shop", "Orders"]);
    // It starts where Checkout showed, which shrinks into its state.
    let start = app.doc().paper.glide().expect("a dive out").from();
    let pane = iced::Rectangle::with_size(app.doc().paper.viewport());
    assert!(lies_at(
        leaving.size,
        start.on_screen(checkout_box, pane),
        leaving.place
    ));
    let _ = app.update(Message::BackTo(0));
    assert_eq!(app.doc().path, Some(root.join("omaspec-project.toml")));
    assert!(app.trail_view().is_none());
    // Back on the map, it zooms out of Orders to where it was, over the
    // picture that was kept.
    assert_eq!(app.doc().paper.view, before);
    assert!(app.doc().paper.overview_shown());
    let _ = std::fs::remove_dir_all(&root);
}

/// A zoom into a tile of a map and back out, a stepped zoom and a play,
/// drawn frame by frame on the GPU in a 2560×1440 window when
/// OMASPEC_FRAMES is set: `paper::frames` logs each motion as in a real
/// window, but its gaps hold the pixels read back too. Run it with
/// `OMASPEC_FRAMES=1 cargo test --release -p omaspec-app frames_ -- --nocapture`.
#[test]
fn frames_headless() {
    if std::env::var_os("OMASPEC_FRAMES").is_none() {
        return;
    }
    let root = temp_dir("frames");
    let write = |file: &str, text: &str| std::fs::write(root.join(file), text).unwrap();
    write("omaspec-project.toml", "name = \"shop\"\n");
    write(
        "orders.puml",
        "@startuml\ntitle Orders\n[*] --> New\nNew --> Checkout : pay\nCheckout --> Shipped : paid\nShipped --> [*]\n@enduml\n",
    );
    write(
        "checkout.puml",
        "@startuml\ntitle Checkout\nstart\n:Enter the address;\n:Pay;\nstop\n@enduml\n",
    );
    write(
        "payment.puml",
        "@startuml\ntitle Payment\n[*] --> Waiting\nWaiting --> Checkout : start\nCheckout --> Done : ok\n@enduml\n",
    );
    write(
        "door.puml",
        "@startuml\ntitle Door\n[*] --> Closed\nClosed --> Opening : open [unlocked]\nClosed --> Locked : lock\nLocked --> Closed : unlock\nOpening --> Open : end position\nOpen --> Closing : close\nClosing --> Closed : end position\nClosing --> Opening : obstacle\n@enduml\n",
    );
    let root = std::fs::canonicalize(&root).unwrap();
    let mut app = open(&[root.join("omaspec-project.toml")]);
    let (specs, atlas) = specs::read_project(&root);
    let _ = app.update(Message::Specs(
        root.clone(),
        Arc::new(specs),
        Arc::new(atlas),
    ));
    show_map(&mut app);
    settle(&mut app);
    let mut screen = Screen::new(&app, 1.0).unwrap();
    screen.size = Size::new(2560.0, 1440.0);
    // The first redraw tells the pane its size; the map is fitted to it.
    screen.run(&mut app, 2, |_| false);
    eprintln!(
        "frames: the map's pane {:?}, the diagrams drawn on {}",
        app.doc().paper.viewport(),
        iced::advanced::renderer::Headless::name(&screen.renderer)
    );

    let map = app.doc().key;
    let door = link_on_screen(&app, "Door");
    screen.perform(&mut app, Message::Paper(map, paper::Message::Follow(door)));
    let target = app.docs.last().unwrap().key;
    let drawn = deliver_linked(&mut app, target);
    screen.run_task(&mut app, drawn);
    screen.run(&mut app, 120, |app| app.doc().paper.glide().is_none());
    screen.perform(&mut app, Message::Worker(worker::Event::Due(Alarm::Follow)));
    screen.run(&mut app, 2, |_| false);

    let _ = app.update(Message::Command(Command::Play));
    let _ = app.update(Message::Command(Command::PlayAsk(paper::Ask::Take(0))));
    screen.run(&mut app, 90, |_| false);
    let _ = app.update(Message::Command(Command::StopPlay));
    // The play fades, and its bar goes.
    screen.run(&mut app, 40, |_| false);

    screen.perform(&mut app, Message::Command(Command::Back));
    screen.run(&mut app, 120, |app| app.doc().paper.glide().is_none());

    press(&mut app, Command::ZoomIn);
    screen.run(&mut app, 60, |app| app.doc().paper.glide().is_none());
    // The last motion's line comes with the redraw after it.
    screen.run(&mut app, 2, |_| false);
    let _ = std::fs::remove_dir_all(&root);
}

/// Writes headless screenshots of a project's map and of a diagram
/// followed into from it when OMASPEC_SNAPSHOT_DIR is set.
#[test]
fn snapshot_links() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let root = temp_dir("snapshot-links");
    let write = |file: &str, text: &str| std::fs::write(root.join(file), text).unwrap();
    write("omaspec-project.toml", "name = \"shop\"\n");
    write(
        "shop.puml",
        "@startuml\ntitle Shop\n[*] --> Open\nOpen --> Closed : night\nClosed --> Open : morning\n@enduml\n",
    );
    write(
        "orders.puml",
        "@startuml\ntitle Orders\n[*] --> New\nNew --> Checkout : pay\nCheckout --> Shipped : paid\nShipped --> [*]\n@enduml\n",
    );
    write(
        "checkout.puml",
        "@startuml\ntitle Checkout\nstart\n:Enter the address;\n:Pay;\nstop\n@enduml\n",
    );
    write(
        "payment.puml",
        "@startuml\ntitle Payment\n[*] --> Waiting\nWaiting --> Checkout : start\nCheckout --> Done : ok\n@enduml\n",
    );
    write(
        "refund.puml",
        "@startuml\ntitle Refund\n[*] --> Asked\nAsked --> Paid : pay\n@enduml\n",
    );
    let root = std::fs::canonicalize(&root).unwrap();
    let mut app = open(&[root.join("omaspec-project.toml")]);
    let (specs, atlas) = specs::read_project(&root);
    let _ = app.update(Message::Specs(
        root.clone(),
        Arc::new(specs),
        Arc::new(atlas),
    ));
    show_map(&mut app);
    shoot(&mut app, &dir, "links-map");
    let map = app.doc().key;
    let orders = link_on_screen(&app, "Orders");
    send(
        &mut app,
        Message::Paper(map, paper::Message::Follow(orders)),
    );
    // The zoom arrived: Orders lies where its tab will show it.
    let target = app.docs.last().unwrap().key;
    let drawn = deliver_linked(&mut app, target);
    run(&mut app, drawn);
    let takes = app.doc().paper.glide().unwrap().duration();
    std::thread::sleep(takes);
    shoot(&mut app, &dir, "links-arriving");
    send(&mut app, Message::Worker(worker::Event::Due(Alarm::Follow)));
    shoot(&mut app, &dir, "links-orders");
}

#[test]
fn ctrl_click_on_a_link_finds_its_line_in_the_theme_colors_too() {
    // The Omarchy colors lay a skin over the text before it is drawn; the
    // line of a linked state comes back onto the file like every other line.
    let root = temp_dir("links-pick");
    let write = |file: &str, text: &str| std::fs::write(root.join(file), text).unwrap();
    write("omaspec-project.toml", "name = \"shop\"\n");
    write(
        "orders.puml",
        "@startuml\ntitle Orders\n[*] --> New\nNew --> Checkout : pay\nCheckout --> Shipped : paid\n@enduml\n",
    );
    write(
        "checkout.puml",
        "@startuml\ntitle Checkout\nstart\n:Pay;\nstop\n@enduml\n",
    );
    let root = std::fs::canonicalize(&root).unwrap();
    let read = |app: &mut App| {
        let (specs, atlas) = specs::read_project(&root);
        let _ = app.update(Message::Specs(
            root.clone(),
            Arc::new(specs),
            Arc::new(atlas),
        ));
    };
    for follow in [false, true] {
        let mut app = open(&[root.join("orders.puml")]);
        follow_theme(&mut app, follow);
        read(&mut app);
        show_linked(&mut app);
        let key = app.doc().key;
        let at = link_on_screen(&app, "Checkout");
        let _ = app.update(Message::Paper(key, paper::Message::Pick(at)));
        assert_eq!(
            app.doc().editor.cursor().row,
            3,
            "following the theme: {follow}; {:?}",
            app.notice
        );
    }
    // A map is made and has no line to find: Ctrl+click on a tile opens
    // its diagram, as a click does.
    let mut app = open(&[root.join("omaspec-project.toml")]);
    read(&mut app);
    show_map(&mut app);
    let key = app.doc().key;
    let at = link_on_screen(&app, "Orders");
    let _ = app.update(Message::Paper(key, paper::Message::Pick(at)));
    assert_eq!(
        app.docs.last().unwrap().path,
        Some(root.join("orders.puml")),
        "{:?}",
        app.notice
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_change_in_the_project_draws_again_only_the_documents_it_touches() {
    let root = temp_dir("touched");
    let write = |file: &str, text: &str| std::fs::write(root.join(file), text).unwrap();
    write("omaspec-project.toml", "name = \"house\"\n");
    write(
        "door.puml",
        "@startuml\ntitle Door\n[*] --> Closed\nClosed --> Lamp : open\n@enduml\n",
    );
    write(
        "lamp.puml",
        "@startuml\ntitle Lamp\n[*] --> Off\nOff --> On : switch\n@enduml\n",
    );
    write(
        "common.puml",
        "@startuml\nskinparam shadowing false\n@enduml\n",
    );
    write(
        "hall.puml",
        "@startuml\ntitle Hall\n!include common.puml\n[*] --> Empty\n@enduml\n",
    );
    let root = std::fs::canonicalize(&root).unwrap();
    let mut app = open(&[
        root.join("omaspec-project.toml"),
        root.join("door.puml"),
        root.join("hall.puml"),
    ]);
    app.worker = Some(worker::Worker::detached());
    let read = |app: &mut App| {
        let (specs, atlas) = specs::read_project(&root);
        let _ = app.update(Message::Specs(
            root.clone(),
            Arc::new(specs),
            Arc::new(atlas),
        ));
    };
    let asked = |app: &App| -> Vec<u64> { app.docs.iter().map(|d| d.paper.requested()).collect() };
    // The first reading draws them all.
    read(&mut app);
    let first = asked(&app);
    // Read again unchanged: none.
    read(&mut app);
    assert_eq!(asked(&app), first);
    let drawn_again = |before: &[u64], after: &[u64]| -> Vec<bool> {
        before.iter().zip(after).map(|(a, b)| b > a).collect()
    };

    // The lamp's states change, not its names: the map shows it; the door
    // links to it by name only.
    write(
        "lamp.puml",
        "@startuml\ntitle Lamp\n[*] --> Off\nOff --> On : switch\nOn --> Off : switch\n@enduml\n",
    );
    read(&mut app);
    let after = asked(&app);
    assert_eq!(drawn_again(&first, &after), [true, false, false]);

    // A file the hall includes changes: the map and the hall.
    write(
        "common.puml",
        "@startuml\nskinparam shadowing true\n@enduml\n",
    );
    read(&mut app);
    let again = asked(&app);
    assert_eq!(drawn_again(&after, &again), [true, false, true]);

    // The lamp goes by another name: the door's state may link elsewhere.
    write(
        "lamp.puml",
        "@startuml\ntitle Light\n[*] --> Off\n@enduml\n",
    );
    read(&mut app);
    assert_eq!(drawn_again(&again, &asked(&app)), [true, true, true]);

    // What the project's index reads comes with its folders, which are
    // watched from then on.
    std::fs::create_dir(root.join("rooms")).unwrap();
    write(
        "rooms/attic.puml",
        "@startuml\ntitle Attic\n[*] --> Dusty\n@enduml\n",
    );
    let index = crate::index::Index::read(&root);
    let _ = app.update(Message::Indexed(root.clone(), index.snapshot()));
    assert_eq!(*app.watched, [root.clone(), root.join("rooms")]);
    assert!(
        app.atlases[&root]
            .diagrams
            .iter()
            .any(|d| d.file == "rooms/attic.puml")
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rename_everywhere_renames_open_tabs_as_one_step_and_writes_the_rest() {
    let root = temp_dir("rename-everywhere");
    let write = |file: &str, text: &str| std::fs::write(root.join(file), text).unwrap();
    write("omaspec-project.toml", "name = \"house\"\n");
    write("plan.puml", "@startuml\n[*] --> Door\n@enduml\n");
    let door = "@startuml\ntitle Door\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n";
    write("door.puml", door);
    write(
        "visit.puml",
        "@startuml\nparticipant Guest\nparticipant Door\nGuest -> Door : open\n@enduml\n",
    );
    let root = std::fs::canonicalize(&root).unwrap();
    let mut app = open(&[root.join("door.puml"), root.join("visit.puml")]);
    let _ = app.update(Message::Select(0));
    let rename_at = |app: &mut App, word: &str, nth: usize, new: &str| {
        let text = app.doc().text();
        let at = text.match_indices(word).nth(nth).unwrap().0 + 1;
        act(app, Action::PlaceCaret(u32::try_from(at).unwrap()));
        press(app, Command::RenameEverywhere);
        let prompt = app
            .prompt
            .as_ref()
            .expect("the rename asks for the new name");
        assert!(matches!(prompt.asking, Asking::Rename));
        assert_eq!(prompt.input, word);
        let _ = app.update(Message::PromptInput(new.into()));
        let _ = app.update(Message::PromptSubmit);
    };

    // The diagram, from its title: both tabs, as one step each, unsaved;
    // the plan, whose state opens it and which is not open, written.
    rename_at(&mut app, "Door", 0, "Front gate");
    let notice = app.notice.clone().unwrap();
    assert!(
        notice.starts_with("renamed the diagram Door (door.puml) to Front gate in 3 files (2 open"),
        "{notice}"
    );
    assert!(app.docs[0].text().contains("title Front gate\n") && app.docs[0].modified);
    assert!(app.docs[1].text().contains("Guest -> FrontGate : open\n") && app.docs[1].modified);
    assert_eq!(
        std::fs::read_to_string(root.join("plan.puml")).unwrap(),
        "@startuml\n[*] --> FrontGate\n@enduml\n"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("door.puml")).unwrap(),
        door
    );
    act(&mut app, Action::Undo);
    assert_eq!(app.docs[0].text(), door);

    // A state: only where it is a state, not the event of its spelling.
    rename_at(&mut app, "Open", 0, "Ajar");
    assert!(
        app.docs[0]
            .text()
            .contains("Closed --> Ajar : open\nAjar --> Closed : close\n"),
        "{}",
        app.docs[0].text()
    );

    // A word that names nothing.
    let text = app.doc().text();
    let at = text.find("enduml").unwrap() + 2;
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    press(&mut app, Command::RenameEverywhere);
    assert!(app.prompt.is_none());
    assert_eq!(
        app.notice.as_deref(),
        Some("no diagram, state or event is named at the caret")
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_link_to_a_diagram_that_is_not_there_is_a_finding_until_it_is() {
    let root = temp_dir("gone-link");
    std::fs::write(root.join("omaspec-project.toml"), "name = \"shop\"\n").unwrap();
    std::fs::write(
        root.join("orders.puml"),
        "@startuml\nstate Pay [[checkout.svg]]\n[*] --> Pay\n@enduml\n",
    )
    .unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    let mut app = open(&[root.join("orders.puml")]);
    let read = |app: &mut App| {
        let (specs, atlas) = specs::read_project(&root);
        let _ = app.update(Message::Specs(
            root.clone(),
            Arc::new(specs),
            Arc::new(atlas),
        ));
    };
    let gone = |app: &App| {
        app.doc()
            .findings
            .iter()
            .any(|f| f.line == 1 && f.message.contains("checkout.svg"))
    };
    read(&mut app);
    assert!(gone(&app), "{:?}", app.doc().findings);
    std::fs::write(
        root.join("checkout.puml"),
        "@startuml\nstart\n:Pay;\nstop\n@enduml\n",
    )
    .unwrap();
    read(&mut app);
    assert!(!gone(&app), "{:?}", app.doc().findings);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn find_goes_through_every_file_of_the_project_the_open_tabs_first() {
    let root = temp_dir("find-project");
    let write = |file: &str, text: &str| {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("omaspec-project.toml", "name = \"house\"\n");
    write(
        "door.puml",
        "@startuml\ntitle Door\n[*] --> Closed\n@enduml\n",
    );
    write(
        "rooms/visit.puml",
        "@startuml\nGuest -> Door : open\n@enduml\n",
    );
    write("notes.md", "# Notes\n\nThe door opens.\n");
    let root = std::fs::canonicalize(&root).unwrap();
    let mut app = open(&[root.join("door.puml")]);
    let index = crate::index::Index::read(&root);
    let _ = app.update(Message::Indexed(root.clone(), index.snapshot()));

    press(&mut app, Command::FindAll);
    assert_eq!(
        app.picker.as_ref().unwrap().placeholder,
        "find in the project"
    );
    let _ = app.update(Message::PickerInput("door".into()));
    let picker = app.picker.as_ref().unwrap();
    let hints: Vec<&str> = picker
        .visible()
        .map(|(_, item)| item.hint.as_str())
        .collect();
    assert_eq!(hints, ["door.puml:2", "notes.md:3", "rooms/visit.puml:2"]);

    // A hit in a file not open opens it, the hit selected.
    let _ = app.update(Message::PickerClick(2));
    assert_eq!(
        app.doc().path.as_deref(),
        Some(root.join("rooms/visit.puml").as_path())
    );
    let selection = app.doc().editor.selection();
    assert_eq!(
        &app.doc().text()[selection.start as usize..selection.end as usize],
        "Door"
    );

    // Replacing stays with the open tabs.
    press(&mut app, Command::ReplaceAll);
    assert_eq!(app.picker.as_ref().unwrap().placeholder, "find in all tabs");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_label_found_in_the_diagram_lights_up_and_comes_into_sight() {
    let mut app = open(&[]);
    let source =
        "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n";
    select_all_and_paste(&mut app, source);
    show(&mut app, source, Language::PlantUml);
    press(&mut app, Command::FindInDiagram);
    let picker = app.picker.as_ref().expect("the diagram's labels");
    assert_eq!(picker.kind, Kind::Labels);
    let labels: Vec<(&str, &str)> = picker
        .visible()
        .map(|(_, item)| (item.label.as_str(), item.hint.as_str()))
        .collect();
    assert!(labels.contains(&("Open", "line 3")), "{labels:?}");
    assert!(labels.contains(&("close", "line 4")), "{labels:?}");

    // Far off to one side, the label chosen glides into sight, lit.
    let doc = app.doc().key;
    let _ = app.update(Message::Paper(
        doc,
        paper::Message::Pan(iced::Vector::new(5000.0, 0.0)),
    ));
    let _ = app.update(Message::PickerInput("Open".into()));
    let _ = app.update(Message::PickerSubmit);
    assert!(app.picker.is_none());
    let paper = &app.doc().paper;
    let lit = paper.breath_target().expect("the light");
    let visible = paper.view.visible(paper.viewport());
    assert!(visible.contains(lit.center()), "{lit:?} in {visible:?}");

    // It stays while the caret stays, and follows the caret once it moves.
    app.follow_caret(doc);
    assert_eq!(app.doc().paper.breath_target(), Some(lit));
    let at = source.find("Closed").unwrap() + 1;
    act(&mut app, Action::PlaceCaret(u32::try_from(at).unwrap()));
    assert_ne!(app.doc().paper.breath_target(), Some(lit));
}

/// Types `text` a key at a time, as a writer does.
fn type_in(app: &mut App, text: &str) {
    for c in text.chars() {
        act(
            app,
            match c {
                '\n' => Action::Enter,
                c => Action::Type(c),
            },
        );
    }
}

#[test]
fn the_editor_offers_the_names_the_events_and_the_blocks_while_typing() {
    let dir = temp_dir("assist");
    let path = dir.join("lamp.puml");
    let text = "@startuml\n[*] --> Off\nOff --> Shining : switch\nShining --> Off : switch\n";
    std::fs::write(&path, text).unwrap();
    let mut app = open(std::slice::from_ref(&path));
    act(
        &mut app,
        Action::Move {
            motion: scrive_core::Motion::DocEnd,
            extend: false,
        },
    );

    // A name of the diagram, by its first letters.
    type_in(&mut app, "Sh");
    act(&mut app, Action::PopupAccept);
    assert!(
        app.doc().text().ends_with("\nShining"),
        "{}",
        app.doc().text()
    );
    // After the arrow a space is enough, and after the colon the events.
    type_in(&mut app, " --> ");
    act(&mut app, Action::PopupAccept);
    assert!(app.doc().text().ends_with("\nShining --> Off"));
    type_in(&mut app, " : ");
    act(&mut app, Action::PopupAccept);
    assert!(app.doc().text().ends_with("\nShining --> Off : switch"));

    // A block comes with its places to fill in; Escape closes the list,
    // and asking for it brings it back.
    type_in(&mut app, "\nsta");
    act(&mut app, Action::PopupDismiss);
    act(&mut app, Action::PopupAccept);
    assert!(
        app.doc().text().ends_with("\nsta"),
        "closed: nothing to accept"
    );
    press(&mut app, Command::Suggest);
    act(&mut app, Action::PopupAccept);
    assert!(
        app.doc().text().ends_with("\nstate Name {\n  \n}"),
        "{:?}",
        app.doc().text()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn motion_in_the_editor_is_turned_off_and_the_session_keeps_it() {
    let mut app = open(&[]);
    assert!(app.look.motion);
    press(&mut app, Command::Motion);
    assert!(!app.look.motion);
    assert_eq!(app.notice.as_deref(), Some("no motion in the editor"));
    assert!(!app.session().motion);
    press(&mut app, Command::Motion);
    assert!(app.session().motion);
}

#[test]
fn word_wrap_toggles_propagates_survives_theme_and_font_and_persists() {
    assert_eq!(
        shortcut(&Key::Character("z".into()), Modifiers::ALT, Mode::Editing),
        Some(Command::WordWrap)
    );
    assert_eq!(
        shortcut(
            &Key::Character("z".into()),
            Modifiers::ALT | Modifiers::SHIFT,
            Mode::Editing
        ),
        None
    );

    let dir = temp_dir("word-wrap-session");
    let store = Store::at(&dir).unwrap().unwrap();
    let mut app = App::new(Start::default(), Some(store)).0;
    let entry = table::entry(Command::WordWrap).expect("WordWrap in command table");
    assert_eq!(entry.menu, Some(table::Menu::View));
    assert_eq!(entry.keys, "Alt+Z");
    assert!(!app.look.word_wrap);
    assert!(!app.doc().editor.word_wrap());
    assert!(!app.ticked(entry));
    assert!(!app.session().word_wrap);

    // Open a second tab, then turn word wrap on: every open tab receives it.
    press(&mut app, Command::NewTab);
    assert_eq!(app.docs.len(), 2);
    press(&mut app, Command::WordWrap);
    assert!(app.look.word_wrap);
    assert_eq!(app.notice.as_deref(), Some("word wrap on in the editor"));
    assert!(app.ticked(entry));
    assert!(app.session().word_wrap);
    assert!(app.docs.iter().all(|doc| doc.editor.word_wrap()));

    // Newly opened tabs inherit word wrap too.
    press(&mut app, Command::NewTab);
    assert_eq!(app.docs.len(), 3);
    assert!(app.doc().editor.word_wrap());

    // Switching themes or changing the editor font keeps word wrap enabled.
    let _ = app.update(Message::ChooseTheme(Some("catppuccin-mocha".into())));
    app.set_font(Font::with_name("serif"));
    assert!(app.look.word_wrap);
    assert!(app.docs.iter().all(|doc| doc.editor.word_wrap()));

    // Persisting and restoring the session brings word wrap back on.
    app.save_session().unwrap();
    drop(app);
    let store = Store::at(&dir).unwrap().unwrap();
    let mut restored = App::new(Start::default(), Some(store)).0;
    assert!(restored.look.word_wrap);
    assert!(restored.docs.iter().all(|doc| doc.editor.word_wrap()));

    // Toggling off updates every tab and the session again.
    press(&mut restored, Command::WordWrap);
    assert!(!restored.look.word_wrap);
    assert_eq!(
        restored.notice.as_deref(),
        Some("word wrap off in the editor")
    );
    assert!(!restored.ticked(entry));
    assert!(!restored.session().word_wrap);
    assert!(restored.docs.iter().all(|doc| !doc.editor.word_wrap()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn word_wrap_renders_long_lines_visually_without_altering_source() {
    let long = "@startuml\nAlice -> Bob : this is a very long sequence message written on a single line so that word wrap splits it across several visual rows inside the editor pane without changing the file\n@enduml\n";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, long);
    assert_eq!(app.doc().text(), long);

    let mut screen =
        screen::Screen::drawn_by(&app, 1.0, Some("tiny-skia")).expect("tiny-skia headless");
    let unwrapped = screen.frame(&app);
    press(&mut app, Command::WordWrap);
    assert!(app.doc().editor.word_wrap());
    let wrapped = screen.frame(&app);

    assert_eq!(app.doc().text(), long, "soft wrap never alters the buffer");
    assert_eq!(unwrapped.width, wrapped.width);
    assert_eq!(unwrapped.height, wrapped.height);
    assert_ne!(
        unwrapped.rgba, wrapped.rgba,
        "enabling word wrap visibly changes the rendered editor pane"
    );
}

#[test]
fn json_is_drawn_nested_from_the_view_menu_and_the_session_keeps_it() {
    let mut app = open(&[]);
    assert!(!app.look.views.nested && !app.doc().paper.views.nested);
    press(&mut app, Command::JsonLayout);
    assert!(app.look.views.nested && app.doc().paper.views.nested);
    assert_eq!(
        app.notice.as_deref(),
        Some("JSON and YAML drawn nested, each value in its cell")
    );
    assert!(app.session().nested);
    // What the pane hands the engine asks for it; the file never does.
    let source = "@startjson\n{\"a\": {\"b\": 1}}\n@endjson\n";
    let views = crate::worker::Views {
        nested: true,
        table: false,
        orbit: false,
    };
    let asked = crate::worker::folded(source, Language::PlantUml, &[], views);
    assert!(asked.ends_with("' layout (Omaspec) nested\n"), "{asked}");
    let svg = omaspec_uml::render(&asked).unwrap();
    assert!(!svg.contains("stroke-dasharray"), "nested, no arrow: {svg}");
    assert!(
        omaspec_uml::render(source)
            .unwrap()
            .contains("stroke-dasharray")
    );
    press(&mut app, Command::JsonLayout);
    assert!(!app.session().nested && !app.doc().paper.views.nested);
}

#[test]
fn the_coverage_of_the_recorded_traces_is_drawn_over_the_machine() {
    let source = "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\nClosed --> Locked : lock\nLocked --> Closed : unlock\n@enduml\n";
    let dir = temp_dir("coverage");
    let path = dir.join("door.puml");
    std::fs::write(&path, source).unwrap();
    let trace =
        "{\"object\":\"Door\",\"event\":\"open\"}\n{\"object\":\"Door\",\"event\":\"close\"}\n";
    std::fs::write(dir.join("night.jsonl"), trace).unwrap();
    let mut app = open(std::slice::from_ref(&path));
    show(&mut app, source, Language::PlantUml);
    let key = app.doc().key;
    // The traces are read in the background; their texts come back.
    press(&mut app, Command::Coverage);
    assert!(app.doc().paper.covered.is_none());
    let _ = app.update(Message::Covered(key, vec![trace.to_owned()]));
    let covered = app.doc().paper.covered.clone().expect("covered");
    assert_eq!(
        app.notice.as_deref(),
        Some("3 of 5 transitions taken (60 %) by 1 trace; green how often, dashed red never")
    );
    // What the pane hands the engine marks it; the file never does.
    let asked = format!("{source}{}", covered.lines(source, Language::PlantUml));
    assert!(
        asked.contains("' mark (Omaspec) line 2 taken 1\n"),
        "{asked}"
    );
    let svg = omaspec_uml::render(&asked).unwrap();
    assert!(svg.contains("open ×1") && svg.contains("#E8590C"), "{svg}");
    assert!(svg.contains("3 of 5 transitions taken"), "{svg}");
    press(&mut app, Command::Coverage);
    assert!(app.doc().paper.covered.is_none());
    assert_eq!(app.notice.as_deref(), Some("coverage hidden"));
    // None of the project's traces goes by it: said so, nothing drawn.
    let _ = app.update(Message::Covered(key, Vec::new()));
    assert!(app.doc().paper.covered.is_none());
    assert!(app.notice.as_deref().unwrap().starts_with("no trace"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_state_machine_is_shown_as_its_table_and_a_cell_lands_on_its_line() {
    let source = "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\nClosed --> Locked : lock\n@enduml\n";
    for follow in [false, true] {
        let mut app = open(&[]);
        follow_theme(&mut app, follow);
        select_all_and_paste(&mut app, source);
        press(&mut app, Command::StateTable);
        assert!(app.look.views.table && app.doc().paper.views.table);
        assert!(app.session().table);
        assert!(
            app.notice
                .as_deref()
                .unwrap()
                .starts_with("state machines shown as tables"),
            "{:?}",
            app.notice
        );
        // What the pane hands the engine asks for the table; a diagram of
        // another kind is drawn as it is.
        let asked = crate::worker::folded(source, Language::PlantUml, &[], app.doc().paper.views);
        assert!(asked.ends_with("' view (Omaspec) table\n"), "{asked}");
        let sequence = "@startuml\nA -> B\n@enduml\n";
        assert_eq!(
            crate::worker::folded(sequence, Language::PlantUml, &[], app.doc().paper.views),
            sequence
        );
        show(&mut app, &asked, Language::PlantUml);
        let key = app.doc().key;
        for (label, line) in [("→ Locked", 4), ("→ Closed", 3), ("→ Open", 2)] {
            let at = app.doc().paper.screen_of(label);
            let _ = app.update(Message::Paper(key, paper::Message::Pick(at)));
            assert_eq!(
                app.doc().editor.cursor().row,
                line,
                "{label}, following the theme: {follow}; {:?}",
                app.notice
            );
        }
        // A play lights the diagram, which the table is not.
        press(&mut app, Command::Play);
        assert!(!app.doc().paper.playing());
        assert!(
            app.notice
                .as_deref()
                .unwrap()
                .starts_with("a play runs in the diagram"),
            "{:?}",
            app.notice
        );
        press(&mut app, Command::StateTable);
        assert!(!app.session().table && !app.doc().paper.views.table);
    }
}

#[test]
fn a_finding_s_fix_is_made_at_the_caret_and_the_diagram_is_written_evenly() {
    let dir = temp_dir("fix");
    let path = dir.join("door.puml");
    let text = "@startuml\n[*]-->Closed\nClosed-->Open : open\n@enduml\n";
    std::fs::write(&path, text).unwrap();
    let mut app = open(std::slice::from_ref(&path));

    // No finding on the first line has a fix; the one on Open's line has.
    press(&mut app, Command::Fix);
    assert_eq!(
        app.notice.as_deref(),
        Some("no finding on this line has a fix")
    );
    app.doc_mut().place_caret(2, 0);
    press(&mut app, Command::Fix);
    assert_eq!(app.notice.as_deref(), Some("fixed: Add Open --> [*]"));
    assert_eq!(
        app.doc().text(),
        "@startuml\n[*]-->Closed\nClosed-->Open : open\nOpen --> [*]\n@enduml\n"
    );
    act(&mut app, Action::Undo);
    assert_eq!(app.doc().text(), text);
    press(&mut app, Command::FixAll);
    assert_eq!(app.notice.as_deref(), Some("1 finding fixed"));
    press(&mut app, Command::FixAll);
    assert_eq!(app.notice.as_deref(), Some("no finding has a fix"));

    press(&mut app, Command::Prettify);
    assert_eq!(
        app.doc().text(),
        "@startuml\n[*]    --> Closed\nClosed --> Open : open\nOpen   --> [*]\n@enduml\n"
    );
    press(&mut app, Command::Prettify);
    assert_eq!(app.notice.as_deref(), Some("already written evenly"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_flowchart_is_rewritten_for_mermaid_js_in_one_step() {
    let dir = temp_dir("portable");
    let path = dir.join("flow.mmd");
    let text = "flowchart TD\n  A[Start] :::hot --> B[Low | High]\n";
    std::fs::write(&path, text).unwrap();
    let mut app = open(std::slice::from_ref(&path));
    assert!(
        app.doc()
            .findings
            .iter()
            .any(|f| f.line == 1 && f.message.contains("mermaid.js")),
    );

    press(&mut app, Command::Portable);
    assert_eq!(
        app.doc().text(),
        "flowchart TD\n  A[Start]:::hot --> B[\"Low | High\"]\n"
    );
    press(&mut app, Command::Portable);
    assert_eq!(app.notice.as_deref(), Some("mermaid.js reads it as it is"));
    act(&mut app, Action::Undo);
    assert_eq!(app.doc().text(), text);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_markdown_document_is_formatted_diagram_by_diagram_in_one_step() {
    let dir = temp_dir("document-format");
    let path = dir.join("NOTES.md");
    let text = "# Door\n\n  - a list item\n      indented more\n\n```plantuml\nstate A {\n[*] --> B\n}\n```\n";
    std::fs::write(&path, text).unwrap();
    let mut app = open(std::slice::from_ref(&path));

    // Its diagrams are read once for each version of the text.
    let blocks = app.doc().blocks();
    assert_eq!(blocks.len(), 1);
    assert!(Arc::ptr_eq(&blocks, &app.doc().blocks()));

    press(&mut app, Command::Format);
    let formatted = text.replace("\n[*] --> B\n", "\n  [*] --> B\n");
    assert_eq!(app.doc().text(), formatted);
    assert!(!Arc::ptr_eq(&blocks, &app.doc().blocks()));
    act(&mut app, Action::Undo);
    assert_eq!(app.doc().text(), text);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The right mouse button over the diagram opens the context menu
/// (docs/adr/0025) with the caret landed on the box there, the arrows
/// and Enter run an entry, Escape closes it.
#[test]
fn the_right_button_opens_a_menu_at_the_box_and_the_keys_run_it() {
    let mut app = open(&[]);
    select_all_and_paste(&mut app, BREWER);
    show(&mut app, BREWER, Language::PlantUml);
    let key = app.doc().key;
    let at = app.doc().paper.screen_of_box("Brewing");
    let in_window = iced::Point::new(700.0, 300.0);
    let _ = app.update(Message::Paper(key, paper::Message::Context(at, in_window)));
    assert_eq!(app.mode(app.main), Mode::Menu);
    let open = app.menu.clone().expect("a menu");
    let context = menu::Kind::Context {
        spot: table::Spot::Diagram,
        at: in_window,
    };
    assert_eq!(
        (open.kind, open.on, open.pointed),
        (context, app.main, None)
    );
    // The caret is on the name in `state Brewing {`.
    let caret = app.doc().editor.cursor();
    assert_eq!((caret.row, caret.col), (3, 6));

    // The keys of the menu, and nothing else while it is open.
    let plain = Modifiers::empty();
    let key_of = |named: Named| shortcut(&Key::Named(named), plain, Mode::Menu);
    assert_eq!(key_of(Named::ArrowDown), Some(Command::Down));
    assert_eq!(key_of(Named::ArrowUp), Some(Command::Up));
    assert_eq!(key_of(Named::ArrowLeft), Some(Command::Left));
    assert_eq!(key_of(Named::ArrowRight), Some(Command::Right));
    assert_eq!(key_of(Named::Enter), Some(Command::Choose));
    assert_eq!(key_of(Named::Escape), Some(Command::Cancel));
    assert_eq!(key_of(Named::Shift), None);
    assert_eq!(
        shortcut(&Key::Character("s".into()), Modifiers::CTRL, Mode::Menu),
        Some(Command::Cancel)
    );

    // Down from nowhere is the first row, Up from there the last.
    let rows = table::context_rows(table::Spot::Diagram);
    assert_eq!(open.rows().len(), rows.len());
    press(&mut app, Command::Down);
    assert_eq!(app.menu.as_ref().unwrap().pointed, Some(0));
    press(&mut app, Command::Up);
    assert_eq!(app.menu.as_ref().unwrap().pointed, Some(rows.len() - 1));
    // Enter on "fold this container" folds Brewing, where the caret landed.
    let fold = rows
        .iter()
        .position(|row| matches!(row, table::Row::Entry(e) if e.command == Command::FoldBox))
        .unwrap();
    for _ in 0..=fold {
        press(&mut app, Command::Down);
    }
    assert_eq!(app.menu.as_ref().unwrap().pointed, Some(fold));
    press(&mut app, Command::Choose);
    assert!(app.menu.is_none());
    assert_eq!(app.mode(app.main), Mode::Editing);
    assert_eq!(app.notice.as_deref(), Some("Brewing folded"));

    // Escape closes; so does a click on an entry, which runs it.
    let _ = app.update(Message::Paper(key, paper::Message::Context(at, in_window)));
    assert_eq!(app.mode(app.main), Mode::Menu);
    press(&mut app, Command::Cancel);
    assert!(app.menu.is_none());
    let _ = app.update(Message::Paper(key, paper::Message::Context(at, in_window)));
    let _ = app.update(Message::MenuPoint(2));
    assert_eq!(app.menu.as_ref().unwrap().pointed, Some(2));
    let _ = app.update(Message::MenuRun(Command::Fit));
    assert!(app.menu.is_none());
}

/// The editor's menu holds the commands for the caret, and runs them.
#[test]
fn the_editor_menu_holds_the_commands_for_the_caret() {
    let mut app = open(&[]);
    select_all_and_paste(&mut app, "@startuml\nalt ok\nA -> B\nend\n@enduml\n");
    let _ = app.update(Message::ContextAt(
        table::Spot::Editor,
        iced::Point::new(120.0, 80.0),
    ));
    assert_eq!(app.mode(app.main), Mode::Menu);
    let open = app.menu.clone().unwrap();
    assert!(matches!(
        open.kind,
        menu::Kind::Context {
            spot: table::Spot::Editor,
            ..
        }
    ));
    let commands: Vec<Command> = table::context(table::Spot::Editor)
        .map(|e| e.command)
        .collect();
    assert!(commands.contains(&Command::Format));
    assert!(commands.contains(&Command::FoldBox), "both menus fold");
    assert!(!commands.contains(&Command::CopyPng), "the diagram's only");
    let _ = app.update(Message::MenuRun(Command::Format));
    assert!(app.menu.is_none());
    assert_eq!(
        app.doc().text(),
        "@startuml\nalt ok\n  A -> B\nend\n@enduml\n"
    );
}

/// The menu bar: hidden until a tap on Alt or F10, kept by the session;
/// F10 opens File, Left and Right walk the menus, Right opens a child
/// menu whose entry Enter runs.
#[test]
fn the_menu_bar_shows_on_alt_and_its_menus_walk_with_the_arrows() {
    use iced::keyboard::{Event, Location};
    let mut app = open(&[]);
    assert_eq!(
        app.bar_shown,
        cfg!(windows),
        "hidden by default on Omarchy, shown on Windows"
    );
    let initial = app.bar_shown;
    let main = app.main;
    let press_key = |key: Key, modifiers: Modifiers| Event::KeyPressed {
        key: key.clone(),
        modified_key: key.clone(),
        physical_key: iced::keyboard::key::Physical::Unidentified(
            iced::keyboard::key::NativeCode::Unidentified,
        ),
        location: Location::Standard,
        modifiers,
        text: None,
        repeat: false,
    };
    let release_key = |key: Key, modifiers: Modifiers| Event::KeyReleased {
        key: key.clone(),
        modified_key: key.clone(),
        physical_key: iced::keyboard::key::Physical::Unidentified(
            iced::keyboard::key::NativeCode::Unidentified,
        ),
        location: Location::Standard,
        modifiers,
    };
    let alt = Key::Named(Named::Alt);
    // A tap on Alt alone toggles the bar, and the session keeps that.
    let _ = app.update(Message::Key(main, press_key(alt.clone(), Modifiers::ALT)));
    let _ = app.update(Message::Key(
        main,
        release_key(alt.clone(), Modifiers::empty()),
    ));
    assert_eq!(app.bar_shown, !initial);
    assert_eq!(app.session().menu_bar, !initial);
    // Alt+F is a shortcut, not a tap.
    let _ = app.update(Message::Key(main, press_key(alt.clone(), Modifiers::ALT)));
    let _ = app.update(Message::Key(
        main,
        press_key(Key::Character("f".into()), Modifiers::ALT),
    ));
    let _ = app.update(Message::Key(
        main,
        release_key(alt.clone(), Modifiers::empty()),
    ));
    assert_eq!(app.bar_shown, !initial);
    // Alt+click/drag (mouse press while Alt is held) disarms the tap too.
    let _ = app.update(Message::Key(main, press_key(alt.clone(), Modifiers::ALT)));
    let _ = app.update(Message::PointerPressed(main));
    let _ = app.update(Message::Key(
        main,
        Event::KeyPressed {
            key: alt.clone(),
            modified_key: alt.clone(),
            physical_key: iced::keyboard::key::Physical::Unidentified(
                iced::keyboard::key::NativeCode::Unidentified,
            ),
            location: Location::Standard,
            modifiers: Modifiers::ALT,
            text: None,
            repeat: true,
        },
    ));
    let _ = app.update(Message::Key(
        main,
        release_key(alt.clone(), Modifiers::empty()),
    ));
    assert_eq!(app.bar_shown, !initial);
    // Focus loss while Alt is held (e.g. Alt+Tab) disarms the tap too.
    let _ = app.update(Message::Key(main, press_key(alt.clone(), Modifiers::ALT)));
    let _ = app.update(Message::Unfocused(main));
    let _ = app.update(Message::Key(
        main,
        release_key(alt.clone(), Modifiers::empty()),
    ));
    assert_eq!(app.bar_shown, !initial);
    // Another tap restores it; the View entry toggles it again.
    let _ = app.update(Message::Key(main, press_key(alt.clone(), Modifiers::ALT)));
    let _ = app.update(Message::Key(main, release_key(alt, Modifiers::empty())));
    assert_eq!(app.bar_shown, initial);
    press(&mut app, Command::ToggleMenuBar);
    assert_eq!(app.bar_shown, !initial);

    // F10 opens File; Right and Left walk the bar.
    assert_eq!(
        shortcut(&Key::Named(Named::F10), Modifiers::empty(), Mode::Editing),
        Some(Command::OpenMenu(table::Menu::File))
    );
    press(&mut app, Command::OpenMenu(table::Menu::File));
    assert_eq!(app.mode(main), Mode::Menu);
    assert_eq!(app.menu.as_ref().unwrap().bar(), Some(table::Menu::File));
    press(&mut app, Command::Right);
    assert_eq!(app.menu.as_ref().unwrap().bar(), Some(table::Menu::Edit));
    press(&mut app, Command::Left);
    press(&mut app, Command::Left);
    assert_eq!(app.menu.as_ref().unwrap().bar(), Some(table::Menu::Help));
    // The mouse onto another root switches; onto the same root, as the
    // bar drawn over the menu meets the pointer, it changes nothing.
    let _ = app.update(Message::HoverMenu(table::Menu::Help));
    assert_eq!(app.menu.as_ref().unwrap().bar(), Some(table::Menu::Help));
    let _ = app.update(Message::HoverMenu(table::Menu::View));
    assert_eq!(app.menu.as_ref().unwrap().bar(), Some(table::Menu::View));
    let _ = app.update(Message::HoverMenu(table::Menu::View));
    assert_eq!(app.menu.as_ref().unwrap().bar(), Some(table::Menu::View));
    // The same root clicked again closes the menu; a hover with none
    // open opens nothing.
    let _ = app.update(Message::OpenMenu(table::Menu::View));
    assert!(app.menu.is_none());
    let _ = app.update(Message::HoverMenu(table::Menu::Help));
    assert!(app.menu.is_none());

    // Edit › Language › PlantUML, by the keys: Down to the heading, Right
    // into the child, Down to its second entry, Enter.
    let _ = app.update(Message::OpenMenu(table::Menu::Edit));
    let rows = table::rows(table::Menu::Edit);
    let heading = rows
        .iter()
        .position(|r| {
            matches!(
                r,
                table::Row::Child {
                    name: "Language",
                    ..
                }
            )
        })
        .unwrap();
    for _ in 0..=heading {
        press(&mut app, Command::Down);
    }
    assert_eq!(app.menu.as_ref().unwrap().pointed, Some(heading));
    assert!(app.menu.as_ref().unwrap().child.is_none());
    press(&mut app, Command::Right);
    let child = app.menu.as_ref().unwrap().child.expect("the child opened");
    assert_eq!((child.row, child.pointed), (heading, Some(0)));
    press(&mut app, Command::Down);
    assert_eq!(app.menu.as_ref().unwrap().child.unwrap().pointed, Some(1));
    press(&mut app, Command::Choose);
    assert!(app.menu.is_none());
    assert_eq!(app.doc().forced, Some(Language::PlantUml));
    // Left out of a child menu keeps the parent open.
    let _ = app.update(Message::OpenMenu(table::Menu::Edit));
    let _ = app.update(Message::MenuPoint(heading));
    assert!(app.menu.as_ref().unwrap().child.is_some());
    press(&mut app, Command::Left);
    let open = app.menu.as_ref().unwrap();
    assert!(open.child.is_none());
    assert_eq!(open.bar(), Some(table::Menu::Edit));
    // Hiding the bar closes its menu.
    press(&mut app, Command::Cancel);
    let _ = app.update(Message::OpenMenu(table::Menu::View));
    app.toggle_menu_bar();
    assert!(app.menu.is_none());
}

/// Writes a headless screenshot of the diagram's context menu when
/// OMASPEC_SNAPSHOT_DIR is set.
#[test]
fn snapshot_context_menu() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let mut app = open(&[]);
    let main = app.main;
    let _ = app.update(Message::WindowSized(main, Size::new(1200.0, 640.0)));
    select_all_and_paste(&mut app, BREWER);
    show(&mut app, BREWER, Language::PlantUml);
    let key = app.doc().key;
    let at = app.doc().paper.screen_of_box("Brewing");
    let _ = app.update(Message::Paper(
        key,
        paper::Message::Context(at, iced::Point::new(760.0, 250.0)),
    ));
    let _ = app.update(Message::MenuPoint(3));
    shoot(&mut app, &dir, "context-menu");
}

/// Writes a headless screenshot of the menu bar with Edit › Skin open
/// when OMASPEC_SNAPSHOT_DIR is set.
#[test]
fn snapshot_menu() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let mut app = open(&[]);
    let main = app.main;
    let _ = app.update(Message::WindowSized(main, Size::new(1200.0, 640.0)));
    select_all_and_paste(&mut app, BREWER);
    show(&mut app, BREWER, Language::PlantUml);
    let _ = app.update(Message::JumpTo(0));
    let _ = app.update(Message::OpenMenu(table::Menu::Edit));
    let skin = table::rows(table::Menu::Edit)
        .iter()
        .position(|r| matches!(r, table::Row::Child { name: "Skin", .. }))
        .unwrap();
    let _ = app.update(Message::MenuPoint(skin));
    let _ = app.update(Message::MenuPointChild(4));
    shoot(&mut app, &dir, "menu");
    // View: its switches, each marked where it is on.
    let _ = app.update(Message::OpenMenu(table::Menu::View));
    shoot(&mut app, &dir, "menu-view");
}

/// The skin the menu points at shows in the pane before it is chosen,
/// and the diagram's own picture comes back when the menu leaves it.
#[test]
fn the_skin_the_menu_points_at_is_shown_before_it_is_chosen() {
    let mut app = open(&[]);
    app.worker = Some(worker::Worker::detached());
    let source = "@startuml\n[*] --> Idle\nIdle --> Busy : go\n@enduml\n";
    select_all_and_paste(&mut app, source);
    let asked = app.doc().paper.requested();
    let _ = app.update(Message::OpenMenu(table::Menu::Edit));
    let skin = table::rows(table::Menu::Edit)
        .iter()
        .position(|r| matches!(r, table::Row::Child { name: "Skin", .. }))
        .unwrap();
    // On the heading nothing changes; on a pack the pane asks for the
    // diagram in it, the source as it is.
    let _ = app.update(Message::MenuPoint(skin));
    assert_eq!(app.doc().paper.requested(), asked);
    let _ = app.update(Message::MenuPointChild(0));
    assert_eq!(app.doc().paper.requested(), asked + 1);
    assert_eq!(app.previewing, Some(app.doc().key));
    assert_eq!(app.doc().text(), source);
    // Another pack: asked again; the heading again: the own picture back.
    let _ = app.update(Message::MenuPointChild(1));
    assert_eq!(app.doc().paper.requested(), asked + 2);
    let _ = app.update(Message::MenuPoint(skin));
    assert_eq!(app.doc().paper.requested(), asked + 3);
    assert_eq!(app.previewing, None);
    // The menu closed over a pack: the own picture, then the chosen pack.
    let _ = app.update(Message::MenuPointChild(0));
    press(&mut app, Command::Cancel);
    assert!(app.menu.is_none() && app.previewing.is_none());
    assert_eq!(app.doc().paper.requested(), asked + 5);
    assert_eq!(app.doc().text(), source);
}

/// The toolbar shows with the menu bar, has a setting of its own, and
/// its tools are the table's.
#[test]
fn the_toolbar_shows_with_the_bar_and_has_a_setting_of_its_own() {
    let mut app = open(&[]);
    assert!(app.toolbar, "on by default");
    assert!(!app.toolbar_shown(), "hidden with the bar");
    press(&mut app, Command::ToggleMenuBar);
    assert!(app.toolbar_shown());
    press(&mut app, Command::ToggleToolbar);
    assert!(!app.toolbar_shown());
    assert!(!app.session().toolbar);
    press(&mut app, Command::ToggleToolbar);
    assert!(app.toolbar_shown());
    assert!(app.session().toolbar);
    let tools: Vec<Command> = table::tools().map(|e| e.command).collect();
    assert!(tools.contains(&Command::Fit) && tools.contains(&Command::Play));
    assert!(tools.len() <= 10);
}

/// Writes a headless screenshot of the toolbar over the diagram when
/// OMASPEC_SNAPSHOT_DIR is set.
#[test]
fn snapshot_toolbar() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let mut app = open(&[]);
    let main = app.main;
    let _ = app.update(Message::WindowSized(main, Size::new(1200.0, 640.0)));
    select_all_and_paste(&mut app, BREWER);
    show(&mut app, BREWER, Language::PlantUml);
    let _ = app.update(Message::JumpTo(0));
    press(&mut app, Command::ToggleMenuBar);
    shoot(&mut app, &dir, "toolbar");
}

/// Writes every frame of the zoom into each tile of a project's map and
/// back out, drawn on the GPU at 60 frames a second in a 1600×1000
/// window, when OMASPEC_DIVE_DIR is set: for the project at
/// OMASPEC_DIVE_PROJECT (a copy of it), its tiles or those OMASPEC_DIVE_TILES
/// names, with commas between. A jump on the way shows between two of
/// these pictures. `1in` is the way in, `2tab` the linked diagram's tab,
/// `3out` the way back, `4map` the map again.
#[test]
fn snapshot_dive() {
    let (Some(out), Some(project)) = (
        std::env::var_os("OMASPEC_DIVE_DIR"),
        std::env::var_os("OMASPEC_DIVE_PROJECT"),
    ) else {
        return;
    };
    let out = PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    let root = temp_dir("dive");
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap().flatten() {
            let (path, target) = (entry.path(), to.join(entry.file_name()));
            if path.is_dir() {
                copy(&path, &target);
            } else if path
                .extension()
                .is_some_and(|e| ["puml", "mmd", "toml"].iter().any(|known| e == *known))
            {
                std::fs::copy(&path, &target).unwrap();
            }
        }
    }
    copy(Path::new(&project), &root);
    let root = std::fs::canonicalize(&root).unwrap();
    let mut app = open(&[root.join(omaspec_core::project::FILE)]);
    let (specs, atlas) = specs::read_project(&root);
    let _ = app.update(Message::Specs(
        root.clone(),
        Arc::new(specs),
        Arc::new(atlas),
    ));
    show_map(&mut app);
    settle(&mut app);
    let mut screen = Screen::new(&app, 1.0).unwrap();
    screen.size = Size::new(1600.0, 1000.0);
    // The first redraws tell the pane its size; the map is fitted to it.
    screen.run(&mut app, 2, |_| false);

    let map = app.doc().key;
    let names: Vec<String> = match std::env::var("OMASPEC_DIVE_TILES") {
        Ok(names) => names.split(',').map(str::to_owned).collect(),
        Err(_) => app
            .doc()
            .paper
            .links()
            .iter()
            .filter(|l| l.tile && l.files.len() == 1)
            .map(|l| l.name.clone())
            .collect(),
    };
    // Redraws at 60 Hz and keeps each frame; with `gliding`, until the
    // glide ends.
    // Every frame, as the window draws it; what a frame publishes runs
    // on the side, as in the window ([`Screen::run_frames`]).
    let frames = |app: &mut App, screen: &mut Screen, name: &str, most: usize, gliding: bool| {
        let index = std::cell::Cell::new(0);
        screen.run_frames(
            app,
            most,
            Duration::from_micros(16_667),
            |app| gliding && index.get() > 0 && app.doc().paper.glide().is_none(),
            |shot| {
                shot.save(&out.join(format!("{name}-{:03}.png", index.get())));
                index.set(index.get() + 1);
            },
        );
    };
    for name in &names {
        let slug = name.to_lowercase().replace(' ', "-");
        let at = link_on_screen(&app, name);
        let _ = app.update(Message::Paper(map, paper::Message::Follow(at)));
        let Some(target) = app.docs.iter().map(|d| d.key).find(|k| app.is_arriving(*k)) else {
            // The map's own tile, or a diagram that does not open.
            continue;
        };
        {
            // As `dispatch` sends it: in the pane's colors.
            let (atlas, own) = app.linked_of(target).expect("a project");
            let doc = app.docs.iter().find(|d| d.key == target).unwrap();
            let (text, language) = (doc.text(), doc.language);
            let (shown, pending) = app.diagram_source(&text, language);
            let drawn = linked_drawing(&shown, language, own.as_deref(), &atlas);
            let doc = app.docs.iter_mut().find(|d| d.key == target).unwrap();
            let id = doc.paper.pretend_next();
            let mut reply = answer(target, id, Ok(drawn));
            reply.language = language;
            reply.source = shown;
            if let Some(pending) = pending {
                app.pending.insert((target, id), pending);
            }
            screen.perform(
                &mut app,
                Message::Worker(worker::Event::Rendered(Box::new(reply))),
            );
        }
        frames(&mut app, &mut screen, &format!("{slug}-1in"), 200, true);
        screen.perform(&mut app, Message::Worker(worker::Event::Due(Alarm::Follow)));
        frames(&mut app, &mut screen, &format!("{slug}-2tab"), 3, false);
        screen.perform(&mut app, Message::Command(Command::Back));
        frames(&mut app, &mut screen, &format!("{slug}-3out"), 200, true);
        frames(&mut app, &mut screen, &format!("{slug}-4map"), 3, false);
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_map_shows_a_diagram_as_its_tab_holds_it() {
    let root = temp_dir("tab-on-map");
    let write = |file: &str, text: &str| std::fs::write(root.join(file), text).unwrap();
    write("omaspec-project.toml", "name = \"shop\"\n");
    let saved = "@startuml\ntitle Orders\n[*] --> New\n@enduml\n";
    write("orders.puml", saved);
    let root = std::fs::canonicalize(&root).unwrap();
    let mut app = open(&[root.join("omaspec-project.toml")]);
    follow_theme(&mut app, false);
    let (specs, atlas) = specs::read_project(&root);
    let _ = app.update(Message::Specs(
        root.clone(),
        Arc::new(specs),
        Arc::new(atlas),
    ));
    let map = app.doc().key;
    let on_map = |app: &mut App| {
        let (atlas, _) = app.linked_of(map).expect("a project");
        let entry = atlas.diagrams.iter().find(|e| e.file == "orders.puml");
        entry.expect("Orders in the project").source.clone()
    };
    assert_eq!(on_map(&mut app), saved);

    // Orders in a tab, changed and not saved: the map's tile shows the
    // tab's text, as a zoom into the tile ends on that tab.
    let index = app.open_doc(&root.join("orders.puml")).unwrap();
    let _ = app.select(index);
    let orders = app.doc().key;
    let unsaved = "@startuml\ntitle Orders\n[*] --> New\nNew --> Paid : pay\n@enduml\n";
    select_all_and_paste(&mut app, unsaved);
    let _ = app.retile(orders);
    assert_eq!(on_map(&mut app), unsaved);
    // The file is as it was: its names and links are still read from it.
    assert_eq!(
        app.atlases[&root]
            .diagrams
            .iter()
            .find(|e| e.file == "orders.puml")
            .unwrap()
            .source,
        saved
    );
    // Drawn in the Omarchy colors, the tile is too, over the tab's text.
    follow_theme(&mut app, true);
    let themed = on_map(&mut app);
    assert!(
        themed.contains("New --> Paid") && themed != unsaved,
        "{themed}"
    );
    follow_theme(&mut app, false);

    // The tab closed without saving: the file again.
    let _ = app.close(index);
    let _ = app.close(index);
    assert!(app.docs.iter().all(|d| d.key != orders));
    assert_eq!(on_map(&mut app), saved);
    let _ = std::fs::remove_dir_all(&root);
}

/// Draws the map beside the project's file in the active tab, of the
/// folder it shows, as `dispatch_map` asks the worker for it.
fn show_map(app: &mut App) {
    let key = app.doc().key;
    // About the pane of a screenshot's window, as in `show`.
    let _ = app.update(Message::Paper(
        key,
        paper::Message::Viewport(Size::new(600.0, 560.0)),
    ));
    let (atlas, _) = app.linked_of(key).expect("a project");
    let (skin, _) = app.diagram_source(crate::look::MAP_SKIN, Language::PlantUml);
    let mut renderer = omaspec_render::Renderer::new(&omaspec_render::Config {
        java_fallback: false,
        ..Default::default()
    });
    let out = renderer
        .render_map(&atlas, &app.doc().folder, &skin)
        .unwrap();
    let drawn = crate::worker::Drawn::of(out).unwrap();
    let id = app.doc_mut().paper.pretend_next();
    let mut reply = answer(key, id, Ok(drawn));
    reply.language = Language::PlantUml;
    reply.source = skin;
    let task = app.doc_mut().paper.rendered(reply);
    run_pane(app, key, task);
    // It has faded in, or glided, as a reader finds it: the canvas
    // says so when the motion ends.
    send(app, Message::Paper(key, paper::Message::Faded));
}

/// A project of a machine, the diagram one of its states opens, a plan and
/// a scenario in a folder; no map is written in it.
fn shop_without_a_map(name: &str) -> PathBuf {
    let root = temp_dir(name);
    std::fs::create_dir_all(root.join("scenarios")).unwrap();
    let write = |file: &str, text: &str| std::fs::write(root.join(file), text).unwrap();
    write(omaspec_core::project::FILE, "name = \"shop\"\n");
    write(
        "orders.puml",
        "@startuml\ntitle Orders\n[*] --> New\nNew --> Checkout : pay\n@enduml\n",
    );
    write(
        "checkout.puml",
        "@startuml\ntitle Checkout\nstart\n:Pay;\nstop\n@enduml\n",
    );
    write("plan.puml", "@startwbs\n* Plan\n** Orders\n@endwbs\n");
    write(
        "scenarios/buy.puml",
        "@startuml\ntitle Buy\nparticipant User\nparticipant Orders\nUser -> Orders : pay\n@enduml\n",
    );
    std::fs::canonicalize(&root).unwrap()
}

#[test]
fn a_project_s_file_shows_the_map_made_from_its_diagrams() {
    let root = shop_without_a_map("made-map");
    let mut app = open(&[root.join(omaspec_core::project::FILE)]);
    let (specs, atlas) = specs::read_project(&root);
    let _ = app.update(Message::Specs(
        root.clone(),
        Arc::new(specs),
        Arc::new(atlas),
    ));
    let map = app.doc().key;
    assert!(app.doc().is_project());
    due(&mut app, Alarm::Lint(map));
    assert!(app.doc().findings.is_empty(), "{:?}", app.doc().findings);

    // Beside the file, its map: every diagram of the project a tile, by
    // its file; nobody listed them, and the plan is one of them.
    show_map(&mut app);
    let tiles: Vec<(&str, &[String])> = app
        .doc()
        .paper
        .links()
        .iter()
        .map(|l| (l.name.as_str(), l.files.as_slice()))
        .collect();
    assert_eq!(
        tiles,
        [
            ("Checkout", &["checkout.puml".to_owned()][..]),
            ("Orders", &["orders.puml".to_owned()][..]),
            ("plan", &["plan.puml".to_owned()][..]),
            ("Buy", &["scenarios/buy.puml".to_owned()][..]),
        ]
    );
    // A change of any diagram draws the map again.
    assert!(app.docs[0].is_project());

    // A click on a tile zooms into it and opens its diagram; the trail
    // starts at the project, and Alt+Left leads back to its map.
    let orders = link_on_screen(&app, "Orders");
    let _ = app.update(Message::Paper(map, paper::Message::Follow(orders)));
    let target = app
        .docs
        .iter()
        .find(|d| d.path == Some(root.join("orders.puml")))
        .expect("Orders open")
        .key;
    let drawn = deliver_linked(&mut app, target);
    run(&mut app, drawn);
    assert!(app.doc().paper.glide().is_some(), "the zoom runs");
    due(&mut app, Alarm::Follow);
    assert_eq!(app.doc().path, Some(root.join("orders.puml")));
    let names: Vec<String> = app.trail.iter().map(|s| s.name.clone()).collect();
    assert_eq!(names, ["shop", "Orders"]);
    press(&mut app, Command::Back);
    assert!(app.doc().is_project());

    // What does not read in the file is a finding on its line; the map
    // stays, as it is made from the diagrams.
    select_all_and_paste(&mut app, "name = \"shop\"\ncolor = \"red\"\n");
    due(&mut app, Alarm::Lint(map));
    let findings: Vec<usize> = app.doc().findings.iter().map(|f| f.line).collect();
    assert_eq!(findings, [1], "{:?}", app.doc().findings);
    assert_eq!(app.doc().paper.links().len(), 4);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_folder_s_tile_opens_its_map_in_the_same_tab() {
    // Two folders of twenty machines: over what one map holds.
    let root = temp_dir("made-map-folders");
    std::fs::write(root.join(omaspec_core::project::FILE), "name = \"plant\"\n").unwrap();
    for area in ["east", "west"] {
        std::fs::create_dir_all(root.join(area)).unwrap();
        for n in 0..20 {
            std::fs::write(
                root.join(format!("{area}/{area}{n}.puml")),
                format!("@startuml\ntitle {area}{n}\n[*] --> Idle\n@enduml\n"),
            )
            .unwrap();
        }
    }
    let root = std::fs::canonicalize(&root).unwrap();
    let mut app = open(&[root.join(omaspec_core::project::FILE)]);
    let (specs, atlas) = specs::read_project(&root);
    let _ = app.update(Message::Specs(
        root.clone(),
        Arc::new(specs),
        Arc::new(atlas),
    ));
    let map = app.doc().key;
    show_map(&mut app);
    let folders: Vec<Option<&str>> = app
        .doc()
        .paper
        .links()
        .iter()
        .map(|l| l.folder.as_deref())
        .collect();
    assert_eq!(folders, [Some("east"), Some("west")]);
    assert!(app.trail_view().is_none(), "the project's own map");

    // A click on a folder's tile: that folder's map, in this tab.
    let west = link_on_screen(&app, "west");
    let _ = app.update(Message::Paper(map, paper::Message::Follow(west)));
    assert_eq!(app.doc().key, map);
    assert_eq!(app.doc().folder, "west");
    assert!(app.following.is_none(), "no other tab opens");
    show_map(&mut app);
    assert_eq!(app.doc().paper.links().len(), 20);
    assert!(app.doc().paper.links().iter().all(|l| l.folder.is_none()));
    // The trail names the way, and leads back: by a click or Alt+Left.
    assert!(app.trail_view().is_some());
    let _ = app.update(Message::MapFolder(String::new()));
    assert_eq!(app.doc().folder, "");
    let _ = app.update(Message::MapFolder("west".into()));
    press(&mut app, Command::Back);
    assert_eq!(app.doc().folder, "");
    let _ = std::fs::remove_dir_all(&root);
}

/// Writes `map-made` and `map-made-plain` when OMASPEC_SNAPSHOT_DIR is
/// set: a project's file beside the map made from its diagrams, in the
/// theme's colors and in the files' own.
/// Writes `readme-map` when OMASPEC_SNAPSHOT_DIR is set: the map of a
/// shop, made from its diagrams, in the Tokyo Night colors.
#[test]
fn snapshot_readme_map() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let root = temp_dir("readme-map");
    std::fs::create_dir_all(root.join("scenarios")).unwrap();
    let write = |file: &str, text: &str| std::fs::write(root.join(file), text).unwrap();
    write(omaspec_core::project::FILE, "name = \"shop\"\n");
    write(
        "shop.puml",
        "@startuml\ntitle Shop\n[*] --> Closed\nClosed --> Orders : open\nOrders --> Payment : checkout\nPayment --> Closed : night\n@enduml\n",
    );
    write(
        "orders.puml",
        "@startuml\ntitle Orders\n[*] --> New\nNew --> Picked : pick\nPicked --> Checkout : pay\nCheckout --> Shipped : paid\nShipped --> [*]\n@enduml\n",
    );
    write(
        "payment.puml",
        "@startuml\ntitle Payment\n[*] --> Waiting\nWaiting --> Charged : charge\nCharged --> Settled : settle\nCharged --> Refunded : refund\n@enduml\n",
    );
    write(
        "checkout.puml",
        "@startuml\ntitle Checkout\nstart\n:Enter the address;\n:Choose the shipping;\n:Pay;\nstop\n@enduml\n",
    );
    write(
        "scenarios/buy.puml",
        "@startuml\ntitle Buy a book\nparticipant Customer\nparticipant Orders\nCustomer -> Orders : pick\nCustomer -> Orders : pay\nOrders -> Customer : paid\n@enduml\n",
    );
    write(
        "scenarios/return.puml",
        "@startuml\ntitle Return a book\nparticipant Customer\nparticipant Orders\nCustomer -> Orders : pick\nCustomer -> Orders : pay\nCustomer -> Orders : return\n@enduml\n",
    );
    write(
        "scenarios/refund.puml",
        "@startuml\ntitle Refund\nparticipant Customer\nparticipant Payment\nCustomer -> Payment : charge\nCustomer -> Payment : refund\n@enduml\n",
    );
    write(
        "plan.puml",
        "@startwbs\n* Shop 2.0\n** Orders\n*** Picking\n*** Shipping\n** Payment\n@endwbs\n",
    );
    let root = std::fs::canonicalize(&root).unwrap();
    let start = Start {
        files: vec![root.join(omaspec_core::project::FILE)],
        folder: Some(root.clone()),
        forced: None,
    };
    let theme = theme_named("tokyo-night", omaspec_theme::Palette::fallback());
    let mut app = App::themed(start, None, theme).0;
    let main = app.main;
    let _ = app.update(Message::ScaleFactor(main, 2.0));
    follow_theme(&mut app, true);
    let (specs, atlas) = specs::read_project(&root);
    let _ = app.update(Message::Specs(
        root.clone(),
        Arc::new(specs),
        Arc::new(atlas),
    ));
    if app.sidebar_open() {
        press(&mut app, Command::ToggleSidebar);
    }
    split_at(&mut app, 0.2);
    show_map(&mut app);
    let key = app.doc().key;
    send(
        &mut app,
        Message::Paper(key, paper::Message::Viewport(Size::new(760.0, 560.0))),
    );
    app.notice = None;
    shoot(&mut app, &dir, "readme-map");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn snapshot_made_map() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let root = shop_without_a_map("snapshot-made-map");
    let mut app = open(&[root.join(omaspec_core::project::FILE)]);
    let (specs, atlas) = specs::read_project(&root);
    let _ = app.update(Message::Specs(
        root.clone(),
        Arc::new(specs),
        Arc::new(atlas),
    ));
    show_map(&mut app);
    shoot(&mut app, &dir, "map-made");
    follow_theme(&mut app, false);
    show_map(&mut app);
    shoot(&mut app, &dir, "map-made-plain");
    let _ = std::fs::remove_dir_all(&root);
}

/// Writes a headless screenshot of a scenario playing with the machine of
/// its participant beside it when OMASPEC_SNAPSHOT_DIR is set.
#[test]
fn snapshot_lockstep() {
    let Some(dir) = std::env::var_os("OMASPEC_SNAPSHOT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let work = temp_dir("lockstep");
    std::fs::write(work.join("omaspec-project.toml"), "name = \"home\"\n").unwrap();
    let door = "@startuml\ntitle Door\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\nClosed --> Locked : lock\nLocked --> Closed : unlock\n@enduml\n";
    std::fs::write(work.join("door.puml"), door).unwrap();
    let keys = "@startuml\ntitle Back for the keys\nactor Guest\nparticipant Door\nGuest -> Door : close\nGuest -> Door : lock\nGuest -> Door : open\n@enduml\n";
    let file = work.join("keys.puml");
    std::fs::write(&file, keys).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    let (specs, atlas) = specs::read_project(&work);
    send(
        &mut app,
        Message::Specs(work.clone(), Arc::new(specs), Arc::new(atlas)),
    );
    show(&mut app, keys, Language::PlantUml);
    send(&mut app, Message::Command(Command::Play));
    let pane = super::beside::FIRST;
    send(
        &mut app,
        Message::Paper(pane, paper::Message::Viewport(Size::new(470.0, 560.0))),
    );
    let id = app.beside_pane(pane).unwrap().paper.pretend_next();
    let (shown, pending) = app.diagram_source(door, Language::PlantUml);
    if let Some(pending) = pending {
        app.pending.insert((pane, id), pending);
    }
    let mut reply = answer(pane, id, Ok(drawn(&shown, Language::PlantUml)));
    reply.language = Language::PlantUml;
    reply.source = shown;
    send(
        &mut app,
        Message::Worker(worker::Event::Rendered(Box::new(reply))),
    );
    assert!(app.beside_pane(pane).unwrap().paper.offer().is_some());
    for _ in 0..3 {
        send(
            &mut app,
            Message::Command(Command::PlayAsk(paper::Ask::Next)),
        );
    }
    shoot(&mut app, &dir, "lockstep-window");
    let _ = std::fs::remove_dir_all(&work);
}

/// The orbit view: a state machine asked for as its life cycle on a ring,
/// one view at a time with the table, kept by the session; the picture
/// the pane gets has a way for each transition, by its line.
#[test]
fn a_state_machine_is_shown_as_its_orbit() {
    let source =
        "@startuml\n[*] --> Closed\nClosed --> Open : open\nOpen --> Closed : close\n@enduml\n";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, source);
    press(&mut app, Command::StateTable);
    press(&mut app, Command::StateOrbit);
    assert!(app.look.views.orbit && !app.look.views.table);
    assert!(app.session().orbit && !app.session().table);
    assert!(app.notice.as_deref().unwrap().contains("ring"));
    let asked = crate::worker::folded(source, Language::PlantUml, &[], app.look.views);
    assert!(asked.contains("' view (Omaspec) orbit"), "{asked}");
    let drawn = omaspec_render::Renderer::new(&crate::commands::render_config())
        .render(&asked, Language::PlantUml)
        .unwrap();
    let mut lines: Vec<usize> = drawn.map.transitions.iter().map(|t| t.line).collect();
    lines.sort();
    assert_eq!(lines, [1, 2, 3]);
    // The table again takes the orbit's place; a sequence is asked for as
    // itself.
    press(&mut app, Command::StateTable);
    assert!(app.look.views.table && !app.look.views.orbit);
    let sequence = "@startuml\nA -> B\n@enduml\n";
    let orbit = crate::worker::Views {
        nested: false,
        table: false,
        orbit: true,
    };
    assert!(!crate::worker::folded(sequence, Language::PlantUml, &[], orbit).contains("orbit"));
}

#[test]
fn export_look_and_fold_pickers_offer_all_choices_in_order() {
    let mut app = open(&[]);
    let looks = app.export_looks(omaspec_render::export::Format::Svg);
    assert!(looks.len() > 2);
    let _ = app.open_export_look_picker(omaspec_render::export::Format::Svg, looks.clone());
    let picker = app.picker.as_ref().expect("export look picker open");
    assert_eq!(picker.kind, picker::Kind::ExportLook);
    assert_eq!(picker.count(), looks.len());
    assert_eq!(
        picker.chosen(),
        Some(&picker::Choice::Export {
            doc: app.doc().key,
            format: omaspec_render::export::Format::Svg,
            look: super::prompt::ExportLook::Shown,
        })
    );

    let containers = vec!["Alpha".to_owned(), "Beta".to_owned()];
    let _ = app.open_fold_picker(containers.clone());
    let picker = app.picker.as_ref().expect("fold picker open");
    assert_eq!(picker.kind, picker::Kind::Fold);
    assert_eq!(picker.count(), 2);
    assert_eq!(
        picker.chosen(),
        Some(&picker::Choice::Animate {
            doc: app.doc().key,
            fold: "Alpha".to_owned(),
        })
    );
}

#[test]
fn opened_folder_and_expanded_subfolders_persist_across_restarts() {
    let base = temp_dir("persist-folder");
    let state = base.join("state");
    let project = base.join("many-diagrams");
    let sub = project.join("flows");
    std::fs::create_dir_all(&sub).unwrap();
    for i in 0..12 {
        std::fs::write(
            sub.join(format!("d{i}.puml")),
            format!("@startuml\nA -> B : msg {i}\n@enduml\n"),
        )
        .unwrap();
    }
    std::fs::write(project.join("main.mmd"), "flowchart LR\n  A --> B\n").unwrap();

    let store = Store::at(&state).unwrap().unwrap();
    let (mut app, _) = App::new(Start::default(), Some(store));
    // Even if the sidebar was hidden, opening a folder opens it and persists right away.
    press(&mut app, Command::ToggleSidebar);
    assert!(!app.sidebar_open());
    let _ = app.update(Message::Open(project.clone()));
    assert!(app.sidebar_open());
    assert_eq!(app.folder.as_deref(), Some(project.as_path()));
    let _ = app.update(Message::ToggleDir(PathBuf::from("flows")));
    assert!(app.open_dirs.contains(Path::new("flows")));
    app.save_session().unwrap();
    drop(app);

    let store = Store::at(&state).unwrap().unwrap();
    let (reopened, _) = App::new(Start::default(), Some(store));
    assert_eq!(reopened.folder.as_deref(), Some(project.as_path()));
    assert!(reopened.sidebar_open());
    assert!(reopened.open_dirs.contains(Path::new("flows")));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn export_defaults_to_source_folder_and_respects_global_export_dir() {
    let base = temp_dir("export-dir");
    let state = base.join("state");
    let dir_a = base.join("proj-a");
    let dir_b = base.join("proj-b");
    let global_out = base.join("all-exports");
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::create_dir_all(&dir_b).unwrap();
    std::fs::create_dir_all(&global_out).unwrap();
    let file_a = dir_a.join("alpha.puml");
    let file_b = dir_b.join("beta.mmd");
    std::fs::write(&file_a, "@startuml\n[*] --> On\n@enduml\n").unwrap();
    std::fs::write(&file_b, "flowchart LR\n  A --> B\n").unwrap();

    let store = Store::at(&state).unwrap().unwrap();
    let (mut app, _) = App::new(
        Start {
            files: vec![file_a.clone(), file_b.clone()],
            folder: Some(dir_a.clone()),
            ..Start::default()
        },
        Some(store),
    );
    // Default export goes beside each file's own folder (dir_a for alpha, dir_b for beta).
    let _ = app.select(0);
    let asked_a = app.export_asked(Format::Svg);
    assert_eq!(asked_a.folder, dir_a);
    assert_eq!(asked_a.name, "alpha.svg");

    let _ = app.select(1);
    let asked_b = app.export_asked(Format::Png);
    assert_eq!(asked_b.folder, dir_b);
    assert_eq!(asked_b.name, "beta.png");

    // Configure global export folder: applies to all files and persists immediately.
    let _ = app.update(Message::ExportDirAnswered(
        crate::file_dialog::Answer::Chosen {
            path: global_out.clone(),
            choices: Vec::new(),
        },
    ));
    assert_eq!(app.export_dir.as_deref(), Some(global_out.as_path()));
    assert_eq!(app.export_asked(Format::Png).folder, global_out);
    assert_eq!(app.export_asked(Format::Png).name, "beta.png");
    assert_eq!(
        app.suggested_animation().parent(),
        Some(global_out.as_path())
    );
    let _ = app.select(0);
    assert_eq!(app.export_asked(Format::Svg).folder, global_out);
    assert_eq!(app.export_asked(Format::Svg).name, "alpha.svg");
    // Prompt fallback uses global export folder too.
    let _ = app.ask(Asking::Export(Format::Pdf));
    assert_eq!(
        app.prompt.as_ref().unwrap().input,
        global_out.join("alpha.pdf").display().to_string()
    );
    drop(app);

    // Reload session: global export folder survives restart.
    let store = Store::at(&state).unwrap().unwrap();
    let (mut reopened, _) = App::new(Start::default(), Some(store));
    assert_eq!(reopened.export_dir.as_deref(), Some(global_out.as_path()));
    // Reset returns to each file's own folder.
    press(&mut reopened, Command::ClearExportDir);
    assert_eq!(reopened.export_dir, None);
    let _ = reopened.select(1);
    assert_eq!(reopened.export_asked(Format::Png).folder, dir_b);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn label_to_the_other_side_flips_and_returns_across_edge_kinds() {
    let assert_flips = |label: &str, source: &str, lang: Language, needle: &str, key_str: &str| {
        let mut app = open(&[]);
        select_all_and_paste(&mut app, source);
        show(&mut app, source, lang);

        let wire0 = app
            .doc()
            .paper
            .wires()
            .into_iter()
            .find(|w| w.key.to_string() == key_str)
            .unwrap_or_else(|| panic!("{label}: wire {key_str} not found"));
        let side0 = wire0
            .label_side()
            .unwrap_or_else(|| panic!("{label}: wire {key_str} has no label side"));
        let lbl0 = wire0.middle_label().unwrap();

        // Right-click directly on the label lands on this wire.
        let doc_key = app.doc().key;
        let screen_lbl = app.doc().paper.to_screen(iced::Point::new(
            lbl0.x + lbl0.w / 2.0,
            lbl0.y + lbl0.h / 2.0,
        ));
        let _ = app.update(Message::Paper(
            doc_key,
            paper::Message::Context(screen_lbl, iced::Point::new(100.0, 100.0)),
        ));
        let landed_row = app.doc().editor.cursor().row as usize;
        assert_eq!(
            app.doc()
                .paper
                .labeled_wire_on(landed_row)
                .map(|w| w.key.to_string()),
            Some(key_str.to_owned()),
            "{label}: right-click on label of {key_str} landed on row {landed_row}"
        );

        // 1st press flips side.
        let line = source
            .lines()
            .position(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("{label}: needle {needle:?} not found"));
        let _ = app.update(Message::JumpTo(line));
        press(&mut app, Command::LabelSide);
        let moved1 = app.doc().text();
        assert_ne!(moved1, source, "{label}: 1st press did not edit source");
        show(&mut app, &moved1, lang);
        let wire1 = app
            .doc()
            .paper
            .wires()
            .into_iter()
            .find(|w| w.key.to_string() == key_str)
            .unwrap();
        let side1 = wire1.label_side().unwrap();
        assert_ne!(
            side1.before(),
            side0.before(),
            "{label}: 1st press failed to flip {key_str} (before={side0:?}, after={side1:?})"
        );

        // 2nd press flips back.
        let _ = app.update(Message::JumpTo(line));
        press(&mut app, Command::LabelSide);
        let moved2 = app.doc().text();
        assert_ne!(moved2, moved1, "{label}: 2nd press did not edit source");
        show(&mut app, &moved2, lang);
        let wire2 = app
            .doc()
            .paper
            .wires()
            .into_iter()
            .find(|w| w.key.to_string() == key_str)
            .unwrap();
        let side2 = wire2.label_side().unwrap();
        assert_ne!(
            side2.before(),
            side1.before(),
            "{label}: 2nd press failed to flip back {key_str} (before={side1:?}, after={side2:?})"
        );
    };

    // 1. Self-loops in both Down and Right directions.
    assert_flips(
        "self-loop TD",
        "@startuml\n[*] --> Playing\nPlaying --> Playing : seek\n@enduml\n",
        Language::PlantUml,
        "Playing --> Playing",
        "Playing -> Playing",
    );
    assert_flips(
        "self-loop LR",
        "@startuml\nleft to right direction\n[*] --> Hover\nHover --> Hover : hold\n@enduml\n",
        Language::PlantUml,
        "Hover --> Hover",
        "Hover -> Hover",
    );

    // 2. Parallel & detoured level edges (door.puml).
    let door = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/door/door.puml"),
    )
    .unwrap();
    assert_flips(
        "door Closed -> Locked",
        &door,
        Language::PlantUml,
        "Closed --> Locked",
        "Closed -> Locked",
    );
    assert_flips(
        "door Locked -> Closed",
        &door,
        Language::PlantUml,
        "Locked --> Closed",
        "Locked -> Closed",
    );

    // 3. Corner-adjacent labels & nested states (agent.puml).
    let agent = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/gallery/agent.puml"),
    )
    .unwrap();
    assert_flips(
        "agent Thinking -> [*]",
        &agent,
        Language::PlantUml,
        "Thinking --> [*] : answers",
        "Thinking -> [*]",
    );
    assert_flips(
        "agent Approval -> Thinking",
        &agent,
        Language::PlantUml,
        "Approval --> Thinking : denied",
        "Approval -> Thinking",
    );

    // 4. Mermaid swimlanes (repair-shop.mmd).
    let shop = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/gallery/repair-shop.mmd"),
    )
    .unwrap();
    assert_flips(
        "swimlane agree -> repair",
        &shop,
        Language::Mermaid,
        "agree -->|yes| repair",
        "agree -> repair",
    );
    assert_flips(
        "swimlane agree -> call",
        &shop,
        Language::Mermaid,
        "agree -.->|no| call",
        "agree -> call",
    );

    // 5. Mirrored flowchart directions (BT and RL).
    assert_flips(
        "flowchart BT",
        "flowchart BT\n  A -->|go| B\n",
        Language::Mermaid,
        "A -->|go| B",
        "A -> B",
    );
    assert_flips(
        "flowchart RL",
        "flowchart RL\n  A -->|go| B\n",
        Language::Mermaid,
        "A -->|go| B",
        "A -> B",
    );

    // 6. Chained Mermaid arrows where only the second edge has a label.
    assert_flips(
        "chained arrows",
        "flowchart LR\n  A --> B -->|go| C\n",
        Language::Mermaid,
        "A --> B -->|go| C",
        "B -> C",
    );

    // 7. Class diagram with multiplicities: labeled edge flips, multiplicity-only edge refuses cleanly.
    let bookshop = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/gallery/bookshop.puml"),
    )
    .unwrap();
    assert_flips(
        "bookshop Customer -> Order",
        &bookshop,
        Language::PlantUml,
        "Customer \"1\" --> \"*\" Order : places",
        "Customer -> Order",
    );
    let mut app = open(&[]);
    select_all_and_paste(&mut app, &bookshop);
    show(&mut app, &bookshop, Language::PlantUml);
    let mult_line = bookshop
        .lines()
        .position(|l| l.contains("Order *-- \"1..*\" Line"))
        .unwrap();
    let _ = app.update(Message::JumpTo(mult_line));
    press(&mut app, Command::LabelSide);
    assert_eq!(app.doc().text(), bookshop);
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|n| n.contains("has no label to move")),
        "{:?}",
        app.notice
    );

    // 8. CRLF source: hand::label preserves CRLF line endings, and a CRLF file
    //    opened from disk flips cleanly in the editor.
    let crlf = "@startuml\r\n[*] --> Idle\r\nIdle --> Busy : go\r\n@enduml\r\n";
    let key = omaspec_uml::hand::Key {
        from: "Idle".into(),
        to: "Busy".into(),
        nth: 1,
    };
    let (range, repl) = omaspec_core::hand::label(
        crlf,
        Language::PlantUml,
        &key,
        Some(omaspec_uml::hand::Side::Left),
    )
    .unwrap();
    let edited = format!("{}{repl}{}", &crlf[..range.start], &crlf[range.end..]);
    assert!(
        edited.contains("' Idle -> Busy label left\r\n"),
        "{edited:?}"
    );
    assert!(!edited.replace("\r\n", "").contains('\n'));
    let work = temp_dir("label-side-crlf");
    let file = work.join("crlf.puml");
    std::fs::write(&file, crlf).unwrap();
    let mut app = open(std::slice::from_ref(&file));
    let text = app.doc().text();
    show(&mut app, &text, Language::PlantUml);
    let _ = app.update(Message::JumpTo(2));
    press(&mut app, Command::LabelSide);
    assert!(app.doc().text().contains("' Idle -> Busy label left"));
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn ctrl_click_on_state_transition_label_highlights_the_label() {
    let holds = |app: &App, label: &str| {
        let paper = &app.doc().paper;
        let Some(aim) = paper.breath_target() else {
            return false;
        };
        let on_screen = paper
            .view
            .on_screen(aim, iced::Rectangle::with_size(paper.viewport()));
        let spot = paper.screen_of(label);
        spot.x >= on_screen.x - 1.0
            && spot.x <= on_screen.x + on_screen.width + 1.0
            && spot.y >= on_screen.y - 1.0
            && spot.y <= on_screen.y + on_screen.height + 1.0
    };

    // PlantUML state machine: Ctrl+click on each transition label must jump to
    // that line and move the glowing pill onto the transition label, not onto
    // the source state at column 0.
    let puml =
        "@startuml\n[*] --> Idle : boot\nIdle --> Busy : go\nBusy --> Idle : stop\n@enduml\n";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, puml);
    show(&mut app, puml, Language::PlantUml);
    let key = app.doc().key;

    for (label, expected_line, not_state) in [
        ("boot", 1usize, "Idle"),
        ("go", 2usize, "Idle"),
        ("stop", 3usize, "Busy"),
    ] {
        let spot = app.doc().paper.screen_of(label);
        let _ = app.update(Message::Paper(key, paper::Message::Pick(spot)));
        assert_eq!(
            app.doc().editor.cursor().row as usize,
            expected_line,
            "caret line after Ctrl+click on `{label}`"
        );
        assert!(
            app.doc().editor.cursor().col > 0,
            "caret column should sit on `{label}`"
        );
        assert!(
            holds(&app, label),
            "pill should highlight `{label}`, got {:?}",
            app.doc().paper.breath_target()
        );
        assert!(
            !holds(&app, not_state),
            "pill should not stay on `{not_state}` after Ctrl+click on `{label}`"
        );
    }

    // Mermaid stateDiagram-v2: same behavior on transition labels.
    let mmd = "stateDiagram-v2\n    [*] --> Walk\n    Walk --> Hurry : after 10 s\n    Hurry --> Walk : pause\n";
    let mut app = open(&[]);
    select_all_and_paste(&mut app, mmd);
    show(&mut app, mmd, Language::Mermaid);
    let key = app.doc().key;

    for (label, expected_line, not_state) in
        [("after 10 s", 2usize, "Walk"), ("pause", 3usize, "Hurry")]
    {
        let spot = app.doc().paper.screen_of(label);
        let _ = app.update(Message::Paper(key, paper::Message::Pick(spot)));
        assert_eq!(
            app.doc().editor.cursor().row as usize,
            expected_line,
            "caret line after Ctrl+click on `{label}`"
        );
        assert!(
            app.doc().editor.cursor().col > 0,
            "caret column should sit on `{label}`"
        );
        assert!(
            holds(&app, label),
            "pill should highlight `{label}`, got {:?}",
            app.doc().paper.breath_target()
        );
        assert!(
            !holds(&app, not_state),
            "pill should not stay on `{not_state}` after Ctrl+click on `{label}`"
        );
    }
}

#[test]
fn detached_window_inherits_scale_and_animates_pill_without_focus_rescan() {
    let puml = "@startuml\n[*] --> Idle : boot\nIdle --> Busy : go\n@enduml\n";
    let mut app = open(&[]);
    let main = app.main;
    let _ = app.update(Message::ScaleFactor(main, 1.5));
    select_all_and_paste(&mut app, puml);
    show(&mut app, puml, Language::PlantUml);

    // Detaching inherits the main window's scale factor (no 1.0 -> 1.5 jump).
    press(&mut app, Command::Detach);
    let detached = app.detached.expect("detached window");
    assert!((app.detached_scale - 1.5).abs() < 1e-4);

    // Ctrl+clicking from one label to another in the detached diagram starts
    // the flying pill animation (`animating == true`) and updates the caret.
    let key = app.doc().key;
    let spot1 = app.doc().paper.screen_of("Idle");
    let _ = app.update(Message::Paper(key, paper::Message::Pick(spot1)));
    let spot2 = app.doc().paper.screen_of("go");
    let _ = app.update(Message::Paper(key, paper::Message::Pick(spot2)));
    assert_eq!(app.doc().editor.cursor().row, 2);
    assert!(app.animating(crate::clock::now()));

    // Switching focus between detached and main within 500ms skips disk rescans.
    let _ = app.update(Message::Unfocused(detached));
    let _ = app.update(Message::Focused(main));
    assert!(app.detached == Some(detached));
}

#[test]
fn window_geometry_persists_and_dpi_rescale_suppresses_transient_restack() {
    let mut app = open(&[]);
    let main = app.main;

    // Resize + move main window; normal bounds are recorded in the session.
    let _ = app.update(Message::WindowSized(main, Size::new(1360.0, 820.0)));
    let _ = app.update(Message::WindowMoved(main, iced::Point::new(140.0, 90.0)));
    // Minimized sentinel (-32000, -32000) must not overwrite valid position.
    let _ = app.update(Message::WindowMoved(
        main,
        iced::Point::new(-32000.0, -32000.0),
    ));
    let _ = app.update(Message::WindowMaximized(main, true));
    // Resizing while maximized must keep the restored normal size.
    let _ = app.update(Message::WindowSized(main, Size::new(1920.0, 1080.0)));

    let saved = app.session().main_window.expect("main window bounds saved");
    assert_eq!(saved.width, 1360.0);
    assert_eq!(saved.height, 820.0);
    assert_eq!(saved.x, Some(140.0));
    assert_eq!(saved.y, Some(90.0));
    assert!(saved.maximized);

    // Detached window bounds persist too.
    press(&mut app, Command::Detach);
    let detached = app.detached.expect("detached window");
    let _ = app.update(Message::WindowSized(detached, Size::new(980.0, 740.0)));
    let _ = app.update(Message::WindowMoved(
        detached,
        iced::Point::new(1960.0, 60.0),
    ));
    let det_saved = app
        .session()
        .detached_window
        .expect("detached window bounds saved");
    assert_eq!(det_saved.width, 980.0);
    assert_eq!(det_saved.height, 740.0);
    assert_eq!(det_saved.x, Some(1960.0));
    assert_eq!(det_saved.y, Some(60.0));

    // Transient narrow logical size right after a DPI scale change must not
    // flip `stacked` mid-drag.
    assert!(!app.stacked);
    let _ = app.update(Message::ScaleFactor(main, 1.5));
    let _ = app.update(Message::WindowSized(main, Size::new(500.0, 900.0)));
    assert!(!app.stacked, "transient DPI resize should not flip layout");
}

mod film;
