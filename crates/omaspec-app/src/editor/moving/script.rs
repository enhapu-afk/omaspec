//! Play event scripting, rehearsal, theme/color setup, and headless diagram loading.

use super::*;

/// How a way without an event is offered and named in `--events`: `go
/// on`, or `go on B` where several lead on (REQ-114).
pub(super) const GO_ON: &str = "go on";

/// Ways without an event a play takes in a row on the way to the next
/// event `--events` names, at most: past them that event is not offered.
const MOST_GONE_ON: usize = 64;

/// What [`choose`] picked: the option, and whether it is the event
/// `--events` names, or a way without an event on the way to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Pick {
    pub(super) option: usize,
    pub(super) named: bool,
}

/// Where a play stands in `--events`: the next event to take, and the
/// ways without an event taken in a row on the way to it.
#[derive(Debug, Default)]
pub(super) struct Script {
    pub(super) next: usize,
    gone_on: usize,
}

impl Script {
    /// The option step `step` takes ([`choose`]), past the event named
    /// when it is the one; `None` ends the play. Ways without an event in
    /// a row past [`MOST_GONE_ON`] go round: the event is not offered.
    pub(super) fn pick(
        &mut self,
        options: &[(String, String)],
        events: &[String],
        step: usize,
        walked: &[(String, String)],
    ) -> Result<Option<usize>> {
        let Some(pick) = choose(options, events, self.next, step, walked)? else {
            return Ok(None);
        };
        if pick.named {
            self.next += 1;
            self.gone_on = 0;
        } else if let Some(wanted) = events.get(self.next) {
            self.gone_on += 1;
            if self.gone_on > MOST_GONE_ON {
                bail!(
                    "step {}: {} is not offered: the machine goes round without an event",
                    step + 1,
                    wanted.trim()
                );
            }
        }
        Ok(Some(pick.option))
    }

    /// Takes the first event of `--events` as the machine's start where it
    /// names the one way out of the top start (`[*] --> Idle : power`,
    /// then `--events power`) and the state it starts in does not offer
    /// it: the start goes by itself, and the label is the writer's word
    /// for what starts it (REQ-141). Several ways out of the start are all
    /// taken, whatever is named, and one without an event of its own is
    /// no `go on` to name. The label taken; an event cut from the start's
    /// at a comma says how to write it.
    pub(super) fn begin(
        &mut self,
        start: &[(String, String)],
        first: &[(String, String)],
        events: &[String],
    ) -> Result<Option<String>> {
        let (Some(wanted), [(label, _)]) = (events.first().map(|e| e.trim()), start) else {
            return Ok(None);
        };
        let names = |label: &str| label.trim() == wanted || event_of(label) == wanted;
        if self.next > 0 || event_of(label) == GO_ON || first.iter().any(|(l, _)| names(l)) {
            return Ok(None);
        }
        if names(label) {
            self.next = 1;
            return Ok(Some(label.trim().to_owned()));
        }
        if let Some(hint) = cut_at_comma(std::iter::once(label.as_str()), wanted) {
            bail!(
                "step 1: {wanted} is not offered here; the machine starts on {} ({hint})",
                label.trim()
            );
        }
        Ok(None)
    }

    /// The event the play ended before, by the step it would have been.
    fn left<'e>(&self, events: &'e [String]) -> Option<&'e str> {
        events.get(self.next).map(|e| e.trim())
    }
}

/// The event of an option's label, without its guard and its action:
/// `start [tank empty] / beep` offers `start`, `power on` is `power on`.
/// The option step `step` takes, for the event `next` of `--events`: that
/// event, by its label or by its event alone, a way without an event by
/// `go on` or `go on B`; where it is not offered, the one way without an
/// event there, on the way to it, as a system takes one without logging
/// it. Without `--events`, the first way not `walked` yet, else the first,
/// so a play does not circle while others wait. `None` ends the play: the
/// events are all taken.
pub(super) fn choose(
    options: &[(String, String)],
    events: &[String],
    next: usize,
    step: usize,
    walked: &[(String, String)],
) -> Result<Option<Pick>> {
    let Some(wanted) = events.get(next) else {
        return Ok(events.is_empty().then(|| Pick {
            option: options
                .iter()
                .position(|option| !walked.contains(option))
                .unwrap_or(0),
            named: false,
        }));
    };
    let wanted = wanted.trim();
    let gone_on = |label: &str| event_of(label) == GO_ON;
    let named = options
        .iter()
        .position(|(label, _)| label.trim() == wanted)
        .or_else(|| {
            options
                .iter()
                .position(|(label, _)| event_of(label) == wanted)
        })
        .or_else(|| {
            options
                .iter()
                .position(|(label, to)| gone_on(label) && format!("{GO_ON} {to}") == wanted)
        });
    if let Some(option) = named {
        return Ok(Some(Pick {
            option,
            named: true,
        }));
    }
    let mut on = options
        .iter()
        .enumerate()
        .filter(|(_, (label, _))| gone_on(label));
    let several = match (on.next(), on.next()) {
        (Some((option, _)), None) => {
            return Ok(Some(Pick {
                option,
                named: false,
            }));
        }
        (Some(_), Some(_)) => true,
        _ => false,
    };
    let cut = cut_at_comma(options.iter().map(|(label, _)| label.as_str()), wanted)
        .map(|hint| format!(" ({hint})"))
        .unwrap_or_default();
    // Several ways without an event are told apart by where they lead.
    let offered: Vec<String> = options
        .iter()
        .map(|(label, to)| match several && gone_on(label) {
            true => format!("{GO_ON} {to}"),
            false => label.trim().to_owned(),
        })
        .collect();
    bail!(
        "step {}: {} is not offered here; the machine offers {}{cut}",
        step + 1,
        wanted,
        offered.join(", ")
    )
}

/// What a scenario's play says that stopped at `at` of its `of` messages
/// or commits, or steps where it has `notes` of their own besides its
/// messages, short of its end, so it is not taken for the whole; one
/// that stopped at [`SCENARIO_STEPS`], not `asked` to, says how to play
/// them all.
pub(super) fn stopped(
    at: usize,
    of: usize,
    kind: paper::ScenarioKind,
    notes: bool,
    asked: bool,
) -> String {
    let what = match (kind, notes, of) {
        (paper::ScenarioKind::Commits, _, 1) => "commit",
        (paper::ScenarioKind::Commits, _, _) => "commits",
        (paper::ScenarioKind::Timing, _, 1) => "moment",
        (paper::ScenarioKind::Timing, _, _) => "moments",
        (paper::ScenarioKind::Messages, true, 1) => "step",
        (paper::ScenarioKind::Messages, true, _) => "steps",
        (paper::ScenarioKind::Messages, false, 1) => "message",
        (paper::ScenarioKind::Messages, false, _) => "messages",
    };
    let all = if asked {
        String::new()
    } else {
        format!("; --steps {of} plays them all")
    };
    format!("played {at} of {of} {what}{all}")
}

/// Walks `--events` on the state machine alone, as the play will, before
/// anything is drawn: an event it does not offer stops it at once, with
/// the words the play would say.
pub(super) fn rehearse(args: &Moving) -> Result<()> {
    if args.events.is_empty() || !args.folds.is_empty() || !args.dives.is_empty() {
        return Ok(());
    }
    let text = args.read()?;
    let (_, language) = args.named(&text);
    let Some(machine) = omaspec_model::Machine::read(&text, language) else {
        if let Some(moments) = timing_moments(&text, language) {
            resolve_timing_events(&moments, &args.events)?;
        }
        return Ok(());
    };
    let Some((mut run, _)) = omaspec_model::Run::start(&machine) else {
        return Ok(());
    };
    let mut walked = Vec::new();
    let mut before: Vec<(String, String)> = Vec::new();
    let mut script = Script::default();
    let mut steps = 0;
    let start = machine.start_options();
    while steps < args.machine_steps() {
        let ways = run.options(&machine);
        let options: Vec<(String, String)> = ways.iter().map(|&way| machine.option(way)).collect();
        if steps == 0 {
            script.begin(&start, &options, &args.events)?;
        }
        if run.ended(&machine) || ways.is_empty() {
            break;
        }
        let step = steps;
        steps += 1;
        let next = script.next;
        let choice = match script.pick(&options, &args.events, step, &walked) {
            Ok(choice) => choice,
            // The step before took an event that, with this one after a
            // comma, names another it offered: `hello, world` cut in two.
            Err(err) => {
                let joined = next
                    .checked_sub(1)
                    .and_then(|first| args.events.get(first))
                    .zip(args.events.get(next))
                    .map(|(first, then)| format!("{first},{then}"));
                let hint = joined.and_then(|joined| {
                    before
                        .iter()
                        .map(|(label, _)| label.as_str())
                        .find(|label| same_words(label, &joined) || same_words(event_of(label), &joined))
                        .map(|label| {
                            format!(
                                "the step before took {}, cut from {}: an event with a comma in its name is written {}",
                                args.events[next - 1].trim(),
                                event_of(label),
                                written(event_of(label))
                            )
                        })
                });
                return Err(match hint {
                    Some(hint) => err.context(hint),
                    None => err,
                });
            }
        };
        let Some(choice) = choice else {
            break;
        };
        walked.push(options[choice].clone());
        before = options;
        let _ = run.take(&machine, ways[choice]);
    }
    // An event named after the machine stopped is not left out without a
    // word, as one cut off by `--steps` is.
    if let Some(wanted) = script.left(&args.events)
        && steps < args.machine_steps()
    {
        let why = match run.ended(&machine) {
            true => "the machine has ended",
            false => "the machine offers nothing more",
        };
        bail!("step {}: {wanted} is not offered: {why}", steps + 1);
    }
    Ok(())
}

/// The events `--events` names, in order: each value split at its commas,
/// but for a comma written `\,`, or inside double quotes round a whole
/// event (`"hello, world"`), so an event with a comma in its name can be
/// taken (REQ-097). A `"` inside a name (`[mode == "x"]`) is the name's;
/// `\\` and `\"` are a backslash and a quote. The option may also be given
/// more than once. An empty event, or a quote not closed, is an error, not
/// a play of the first events offered.
pub fn events(values: &[String]) -> Result<Vec<String>> {
    split_names(values, "--events", "event")
}

/// The names of `noun`s the values of `option` give, as [`events`] takes
/// them: apart at each comma but for `\,` or one in double quotes,
/// trimmed; an empty one, or a quote not closed, is an error.
pub fn split_names(values: &[String], option: &str, noun: &str) -> Result<Vec<String>> {
    let a = if noun.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    let mut events = Vec::new();
    for value in values {
        let mut event = String::new();
        let mut quoted = false;
        let mut chars = value.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next() {
                    Some(next @ (',' | '"' | '\\')) => event.push(next),
                    Some(next) => {
                        event.push('\\');
                        event.push(next);
                    }
                    None => event.push('\\'),
                },
                // A quote opens only where an event begins, and closes
                // only where it ends.
                '"' if !quoted && event.trim().is_empty() => {
                    event.clear();
                    quoted = true;
                }
                '"' if quoted && {
                    let rest: String = chars.clone().collect();
                    let rest = rest.trim_start();
                    rest.is_empty() || rest.starts_with(',')
                } =>
                {
                    quoted = false;
                }
                ',' if !quoted => events.push(std::mem::take(&mut event)),
                c => event.push(c),
            }
        }
        anyhow::ensure!(
            !quoted,
            r"{option} {value}: a double quote is not closed; {a} {noun} with a comma in its name is written in double quotes or with \,"
        );
        events.push(event);
    }
    let events: Vec<String> = events.iter().map(|event| event.trim().to_owned()).collect();
    anyhow::ensure!(
        events.iter().all(|event| !event.is_empty()),
        "{option} names an empty {noun}: {}",
        values.join(" ")
    );
    Ok(events)
}

/// How `--events` takes `event`, quoted for the shell.
fn written(event: &str) -> String {
    let escaped = event
        .replace('\\', r"\\")
        .replace('"', r#"\""#)
        .replace(',', r"\,");
    format!("`--events '{}'`", escaped.replace('\'', r"'\''"))
}

/// Whether `a` and `b` are the same words, whatever spaces stand round
/// their commas.
fn same_words(a: &str, b: &str) -> bool {
    let words = |text: &str| {
        text.split(',')
            .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>()
    };
    words(a) == words(b)
}

/// How to write the offered event that `wanted` is the start of, cut at
/// a comma by `--events`: its label, or its event without the guard.
fn cut_at_comma<'a>(labels: impl Iterator<Item = &'a str>, wanted: &str) -> Option<String> {
    let start = |text: &str| {
        text.split_once(',')
            .is_some_and(|(first, _)| same_words(first, wanted))
    };
    labels
        .flat_map(|label| [label.trim(), event_of(label)])
        .find(|text| start(text))
        .map(|text| {
            format!(
                "an event with a comma in its name is written {}",
                written(text)
            )
        })
}

pub(super) fn event_of(label: &str) -> &str {
    label.split(['[', '/']).next().unwrap_or(label).trim()
}

/// Formatted timestamps of a timing diagram's chronological moments, in order;
/// `None` for any other diagram kind (REQ-167).
pub(super) fn timing_moments(text: &str, language: Language) -> Option<Vec<String>> {
    if omaspec_core::classify(text, language).kind != omaspec_core::Kind::Timing {
        return None;
    }
    let (_, map) = omaspec_uml::render_mapped(text, None).ok()?;
    let labels: Vec<String> = map
        .messages
        .iter()
        .filter_map(|step| step.label.clone())
        .collect();
    (!labels.is_empty()).then_some(labels)
}

/// Formats a timing moment label for CLI messages (`@20`, `01:05`, `2020/07/04`).
fn format_moment(label: &str) -> String {
    if label.starts_with(|c: char| c.is_ascii_digit() || c == '-')
        && !label.contains(':')
        && !label.contains('/')
    {
        format!("@{label}")
    } else {
        label.to_owned()
    }
}

/// Resolves `--events` timestamps (with or without a leading `@`, such as
/// `20,26` or `@20,@26`) against a timing diagram's `moments` into 1-based
/// step indices and formatted display labels (REQ-167).
pub(super) fn resolve_timing_events(
    moments: &[String],
    events: &[String],
) -> Result<Vec<(usize, String)>> {
    let mut plan = Vec::with_capacity(events.len());
    for raw in events {
        let trimmed = raw.trim();
        let wanted = trimmed.strip_prefix('@').unwrap_or(trimmed).trim();
        let wanted_num = wanted.parse::<f64>().ok();
        let found = moments.iter().position(|label| {
            label == wanted
                || wanted_num
                    .is_some_and(|w| label.parse::<f64>().is_ok_and(|m| (m - w).abs() <= 1e-6))
        });
        let Some(index) = found else {
            let available: Vec<String> = moments.iter().map(|m| format_moment(m)).collect();
            bail!(
                "moment {trimmed} is not in this timing diagram; it has {}",
                available.join(", ")
            );
        };
        plan.push((index + 1, format_moment(&moments[index])));
    }
    Ok(plan)
}

/// The app a film draws its diagram in, from `start`: in the theme and
/// the look [`colors`] gives.
pub(in crate::editor) fn film_app(args: &Moving, start: Start) -> Result<App> {
    let (omarchy, over) = colors(args)?;
    let (mut app, _) = App::themed(start, None, omarchy);
    app.follow_theme = !args.file_colors;
    app.look_over = over;
    Ok(app)
}

/// The theme a film is drawn in, and what is laid over its diagram:
/// with `--look` (REQ-109) Omaspec's light palette around the diagram in
/// that look, its dark one for `dark`; `auto` is light in a film, `file`
/// the file's own colors on the light one, `omarchy` the active theme.
/// Without it, the theme asked for, the diagram in its colors. With
/// `--ink` the look is what the sketch is inked into, and `--theme`
/// still names the film's colors.
pub(in crate::editor) fn colors(
    args: &Moving,
) -> Result<(Omarchy, Option<Option<crate::look::Skin>>)> {
    use crate::look::Look;
    let Some(look) = args.look else {
        return Ok((theme(args.theme.as_deref())?, None));
    };
    // `omarchy` lays no palette of its own: a theme named is drawn in.
    if args.theme.is_some() {
        anyhow::ensure!(
            args.ink || look == Look::Omarchy,
            "--look draws a film in Omaspec's palette, --theme in a theme's: take one"
        );
        return Ok((theme(args.theme.as_deref())?, None));
    }
    let light = || palette_theme(&omaspec_core::skin::LIGHT, "light");
    Ok(match look {
        Look::Omarchy => (Omarchy::load_current(), None),
        Look::Dark => (
            palette_theme(&omaspec_core::skin::DARK, "dark"),
            Some(look.skin()),
        ),
        Look::Auto => (light(), Some(Look::Light.skin())),
        Look::File => (light(), Some(None)),
        Look::Plain | Look::Sketch | Look::Vivid | Look::Editorial | Look::Light => {
            (light(), Some(look.skin()))
        }
    })
}

/// Omaspec's own palette `colors` as a theme a film is drawn in: its
/// paper, its words, its accent, and signal colors that read on it (a
/// deviation's red, a state's green).
pub(super) fn palette_theme(colors: &omaspec_core::skin::Colors, name: &str) -> Omarchy {
    let light = name == "light";
    // The shades beside the paper as Omarchy's own themes of that kind
    // set them: a light one's a breath darker than its paper.
    let (shades, signals) = if light {
        (
            "dark_background = \"#f3f4f6\"\ndarker_background = \"#e5e7eb\"\nlighter_background = \"#e5e7eb\"\nselection = \"#dbe5f7\"\n",
            "red = \"#cf222e\"\ngreen = \"#1a7f37\"\nyellow = \"#9a6700\"\norange = \"#bc4c00\"\ncyan = \"#1b7c83\"\nmagenta = \"#8250df\"\n",
        )
    } else {
        (
            "dark_background = \"#111317\"\ndarker_background = \"#0c0d10\"\nlighter_background = \"#23272f\"\nselection = \"#2b3240\"\n",
            "red = \"#ff7b72\"\ngreen = \"#3fb950\"\nyellow = \"#d29922\"\norange = \"#f0883e\"\ncyan = \"#39c5cf\"\nmagenta = \"#bc8cff\"\n",
        )
    };
    let toml = format!(
        "mode = \"{}\"\naccent = \"{}\"\nblue = \"{}\"\nmuted = \"{}\"\nbackground = \"{}\"\nforeground = \"{}\"\ndark_foreground = \"{}\"\n{shades}{signals}",
        if light { "light" } else { "dark" },
        colors.accent,
        colors.accent,
        colors.muted,
        colors.background,
        colors.text,
        colors.muted,
    );
    Omarchy {
        name: Some(format!("omaspec-{name}")),
        palette: omaspec_theme::Palette::parse(&toml, light)
            .expect("Omaspec's palettes are complete"),
        source: omaspec_theme::Source::Fallback {
            reason: format!("--look {name}"),
        },
        tweaks: omaspec_theme::Tweaks::default(),
    }
}

/// The theme the frames are drawn in.
pub(in crate::editor) fn theme(named: Option<&str>) -> Result<Omarchy> {
    let built_in = |name: &str| Omarchy {
        name: Some(name.to_owned()),
        palette: omaspec_theme::Palette::fallback(),
        source: omaspec_theme::Source::Fallback {
            reason: "asked for".into(),
        },
        tweaks: omaspec_theme::Tweaks::default(),
    };
    match named {
        None => Ok(Omarchy::load_current()),
        Some("built-in") => Ok(built_in("built-in")),
        Some(name) if Omarchy::bundled(name).is_some() => {
            Ok(Omarchy::bundled(name).expect("checked"))
        }
        Some(file) => {
            let colors_file = PathBuf::from(file);
            let palette = omaspec_theme::Palette::load(&colors_file)
                .with_context(|| format!("--theme takes built-in or a colors.toml: {file}"))?;
            Ok(Omarchy {
                name: colors_file
                    .parent()
                    .and_then(|dir| dir.file_name())
                    .map(|name| name.to_string_lossy().into_owned()),
                palette,
                source: omaspec_theme::Source::Omarchy { colors_file },
                tweaks: omaspec_theme::Tweaks::default(),
            })
        }
    }
}

/// Draws the project's map in the pane of its file, as the window makes
/// it from the project's diagrams (docs/adr/0026).
pub(super) fn map(app: &mut App, screen: &Screen, key: u64) -> Result<()> {
    let (atlas, _) = app
        .linked_of(key)
        .context("the project could not be read")?;
    let (skin, _) = app.diagram_source(crate::look::MAP_SKIN, Language::PlantUml);
    let mut renderer = Renderer::new(&crate::commands::render_config());
    let rendered = renderer
        .render_map(&atlas, &app.doc().folder, &skin)
        .map_err(|err| anyhow::anyhow!("{err}"))?;
    let drawn = Drawn::of(rendered).map_err(|err| anyhow::anyhow!("{err}"))?;
    let id = app.doc_mut().paper.pretend_next();
    let mut reply = headless::answer(key, id, Ok(drawn));
    reply.language = Language::PlantUml;
    reply.source = skin;
    screen.perform(
        app,
        Message::Worker(worker::Event::Rendered(Box::new(reply))),
    );
    Ok(())
}

/// Draws the diagram of the tab `key` as one of its project, with its
/// links, and hands it in as the render thread does.
pub(super) fn linked(app: &mut App, screen: &Screen, key: u64) -> Result<()> {
    let (atlas, own) = app
        .linked_of(key)
        .context("the project could not be read")?;
    let doc = app.find(key).context("the diagram's tab")?;
    let (text, language) = (doc.text(), doc.language);
    // Its folder, as the window draws it there: an `!include` is found.
    let place = doc
        .path
        .clone()
        .and_then(|path| Place::of(&path, app.folder.as_deref()));
    let (source, pending) = app.diagram_source(&text, language);
    let mut renderer = Renderer::new(&crate::commands::render_config());
    let rendered = renderer
        .render_linked(&source, language, place.as_ref(), own.as_deref(), &atlas)
        .map_err(|err| anyhow::anyhow!("{err}"))?;
    let drawn = Drawn::of(rendered).map_err(|err| anyhow::anyhow!("{err}"))?;
    let id = app
        .find(key)
        .context("the diagram's tab")?
        .paper
        .pretend_next();
    let mut reply = headless::answer(key, id, Ok(drawn));
    reply.language = language;
    reply.source = source;
    if let Some(pending) = pending {
        app.pending.insert((key, id), pending);
    }
    screen.perform(
        app,
        Message::Worker(worker::Event::Rendered(Box::new(reply))),
    );
    Ok(())
}

/// Draws `text` as the pane shows it, in the theme's colors and with
/// the containers folded that the pane has folded, here and now.
pub(in crate::editor) fn shown(
    app: &mut App,
    screen: &Screen,
    key: u64,
    text: &str,
    language: Language,
    file: &std::path::Path,
    root: Option<&std::path::Path>,
) -> Result<()> {
    let (source, pending) = app.diagram_source_in(root, text, language);
    let place = Place::of(file, None);
    let mut renderer = Renderer::new(&crate::commands::render_config());
    let rendered = renderer
        .render_at(
            &crate::worker::folded(
                &source,
                language,
                app.doc().paper.folded(),
                app.doc().paper.views,
            ),
            language,
            place.as_ref(),
        )
        .map_err(|err| anyhow::anyhow!("{err}"))?;
    let drawn = Drawn::of(rendered).map_err(|err| anyhow::anyhow!("{err}"))?;
    let id = app.doc_mut().paper.pretend_next();
    let mut reply = headless::answer(key, id, Ok(drawn));
    reply.language = language;
    reply.source = source;
    if let Some(pending) = pending {
        app.pending.insert((key, id), pending);
    }
    screen.perform(
        app,
        Message::Worker(worker::Event::Rendered(Box::new(reply))),
    );
    Ok(())
}
