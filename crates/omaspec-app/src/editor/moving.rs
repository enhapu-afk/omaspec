//! A play as a picture that moves: `omaspec play FILE -o play.gif`
//! draws the diagram's pane headless, as the window draws it, runs the
//! play on it and writes the frames as a GIF ([`super::gifs`]), or in
//! full color as an animated WebP or PNG ([`super::films`]), by the
//! file's ending, for a presentation or a pull request.
//!
//! The pane is the editor's own ([`super::screen`]), drawn on the GPU
//! without a window (by tiny-skia where there is none), so the light
//! along a transition is the one the window shows. Its motions run on the
//! recording's own clock ([`crate::clock`]): each frame a tick after the
//! one before, however long drawing it took. The events are taken by name (`--events open,close`;
//! with its guard, `"start [tank empty]"`, where two share a name),
//! else the first the machine offers at each state, for `--steps` steps
//! (8 without it, or as many as `--events` names); a scenario plays every
//! message and a git graph every commit, up to 50 without `--steps`.
//! With `--fold Brewing` no play runs: the container folds to its box,
//! the diagram glides to its new layout, and it unfolds again. With
//! `--dive Orders` on a project's file the map zooms into that tile, the
//! diagram stands in its own tab, and the way leads back out.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use iced::Size;
use omaspec_core::{Language, detect};
use omaspec_render::{Place, Renderer};
use omaspec_theme::Theme as Omarchy;

use super::films::Film;
use super::screen::{Screen, Shows};
use super::{App, Command, Message, Start};
use crate::paper::{self, Ask, headless};
use crate::worker::{self, Drawn};

mod script;
#[cfg(test)]
mod tests;

use script::{Script, linked, map, rehearse, stopped};
pub(super) use script::{colors, film_app, shown, theme};
pub use script::{events, split_names};
/// Time travel: the file as the commit `from` left it gliding into it as
/// `to` left it, or as it is where there is none (`--from v1.0`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Travel {
    pub from: String,
    pub to: Option<String>,
}

/// The steps a state machine's play takes without `--steps` or more
/// `--events`: a machine may go round for ever, a scenario ends.
pub const MACHINE_STEPS: usize = 8;

/// The messages or commits a scenario's or a git graph's play takes
/// without `--steps`, its notes of their own besides. Each keeps some two seconds of frames until the
/// picture is written, 5 MB of them for a large sequence diagram in full
/// color: fifty keep a film within a few hundred MB. One that stops here
/// says so.
pub const SCENARIO_STEPS: usize = 50;

/// What the command line asks for.
#[derive(Debug, Clone)]
pub struct Moving {
    pub file: PathBuf,
    /// The diagram's text where it is not the file's: a tab not saved.
    pub text: Option<String>,
    pub output: PathBuf,
    /// The events to take, in order; empty takes the first offered.
    pub events: Vec<String>,
    /// How many steps at most; `None` takes [`MACHINE_STEPS`] in a state
    /// machine, or what `events` names with the ways without an event on
    /// the way, and every message or commit of a scenario or a git graph
    /// up to [`SCENARIO_STEPS`].
    pub steps: Option<usize>,
    /// The picture's width in pixels, the height following the diagram;
    /// `None` takes twice the diagram's size, up to [`WIDEST`].
    pub width: Option<u32>,
    /// The picture's width and height in pixels (`--size WxH`): the film
    /// laid out as wide as its height lets it ([`Moving::asked_width`]),
    /// each frame in the middle ([`super::gifs::Frames::within`]).
    pub size: Option<(u32, u32)>,
    /// Frames a second; `None` takes what the picture's kind usually has.
    pub fps: Option<u32>,
    /// The containers to fold and unfold instead of a play.
    pub folds: Vec<String>,
    /// The tiles of a project's map to zoom into and back out of.
    pub dives: Vec<String>,
    /// Instead of a play: the source beside the diagram, which builds
    /// itself up line by line ([`super::building`]).
    pub builds: bool,
    /// With `builds`: the diagram alone, its source not beside it
    /// (`--no-code`).
    pub bare: bool,
    /// A play without its bar under it (`--no-bar`, REQ-128): the diagram
    /// alone, its lights saying where the machine is.
    pub no_bar: bool,
    /// Instead of a play of the diagram alone: a scenario played beside
    /// the state machines of its participants ([`super::lockstep`]).
    pub lockstep: bool,
    /// Instead of a play: every commit that changed the file, each
    /// picture gliding into the next ([`super::timelapse`]).
    pub history: bool,
    /// Instead of a play: the file in one commit gliding into it in
    /// another, or as it is ([`super::timelapse`]).
    pub travel: Option<Travel>,
    /// Instead of a play: these recorded traces flowing through the
    /// machine at once ([`super::traffic`]).
    pub traffic: Vec<PathBuf>,
    /// Instead of a play: the diagram through these themes, each sweeping
    /// over the one before; empty takes every bundled one
    /// ([`super::sweep`]).
    pub themes: Option<Vec<String>>,
    /// Instead of a play: the diagram drawn in the sketch look as with a
    /// pen, then inked into the clean look ([`super::ink`]).
    pub ink: bool,
    /// The look an ink ends in; `None` the colors the play is drawn in.
    pub look: Option<crate::look::Look>,
    /// How long the film lasts and holds, where asked (REQ-092).
    pub timing: super::gifs::Timing,
    /// The whole diagram in every frame, rather than a camera that follows
    /// the play where the whole is too large to read (REQ-071).
    pub whole: bool,
    /// The colors: `None` the active theme's, `built-in` the palette
    /// Omaspec ships, else a theme's `colors.toml`.
    pub theme: Option<String>,
    /// In the file's own colors, not the theme's, as the window draws it
    /// with *Diagram in Omarchy's colors* off.
    pub file_colors: bool,
    /// The project the diagram is of, whose pinned look it is drawn in as
    /// the pane draws it; `None` draws in the theme's colors, as
    /// `omaspec play` does.
    pub root: Option<PathBuf>,
    pub forced: Option<Language>,
    /// The renderer that draws (`tiny-skia`, without a GPU); `None` takes
    /// `ICED_TEST_BACKEND`, else the first that can.
    pub renderer: Option<&'static str>,
    /// What a GIF gives up to be smaller: colors, steps of a fade. A
    /// picture in full color gives up nothing.
    pub quality: super::gifs::Quality,
}

const MAX_PLAY_STEPS: usize = 10_000;

impl Moving {
    /// The width the film is laid out at where one is asked for:
    /// `--width`, or the widest up to `--size`'s at which `high`, the
    /// film's height in pixels at a width, fits its height, `least` the
    /// narrowest the film takes. `None` where neither is asked for.
    pub(super) fn asked_width(&self, least: u32, high: impl Fn(f32) -> f32) -> Result<Option<f32>> {
        let Some((wide, tall)) = self.size else {
            return Ok(self.width.map(|width| width as f32));
        };
        let fits = |width: u32| high(width as f32).round() <= tall as f32;
        if fits(wide) {
            return Ok(Some(wide as f32));
        }
        anyhow::ensure!(
            fits(least),
            "--size {wide}x{tall} is too low for this film: {least} pixels wide it is {} high",
            high(least as f32).round()
        );
        let (mut fit, mut not) = (least, wide);
        while not - fit > 1 {
            let mid = fit + (not - fit) / 2;
            if fits(mid) {
                fit = mid;
            } else {
                not = mid;
            }
        }
        Ok(Some(fit as f32))
    }

    /// The steps a state machine's play takes at most: `--steps`, else
    /// [`MACHINE_STEPS`], or without a bound where `--events` names them,
    /// which end the play, so none of them is left out without a word.
    fn machine_steps(&self) -> usize {
        match self.steps {
            Some(steps) => steps.min(MAX_PLAY_STEPS),
            None if self.events.is_empty() => MACHINE_STEPS,
            None => MAX_PLAY_STEPS,
        }
    }

    /// The diagram's text: the one given, else the file's.
    pub(super) fn read(&self) -> Result<String> {
        match &self.text {
            Some(text) => Ok(text.clone()),
            None => crate::files::read_input(Some(&self.file)).map(|input| input.text),
        }
    }

    /// The file's name, and the language of `text`: the one forced, else
    /// what its words and the name say.
    pub(super) fn named(&self, text: &str) -> (String, Language) {
        let name = self
            .file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let language = self
            .forced
            .unwrap_or_else(|| detect(text, Language::from_file_name(&name)));
        (name, language)
    }
}

/// Each of `names` is a container the diagram `offered` to fold; else
/// which it has.
fn offered_all<S: AsRef<str>>(names: &[String], offered: &[S]) -> Result<()> {
    let offered: Vec<String> = offered.iter().map(|one| one.as_ref().to_owned()).collect();
    for name in names {
        anyhow::ensure!(
            offered.contains(name),
            "{}",
            crate::folds::not_held(name, &offered)
        );
    }
    Ok(())
}

/// The frames the first picture may take to fade in, before the frames
/// the picture keeps.
pub(super) const FADE_IN_FRAMES: usize = 60;
/// How long the play holds after each step, and at the end.
pub(super) const HOLD: Duration = Duration::from_millis(500);
/// How long a zoom into a tile may take, or out of it.
const DIVE: Duration = Duration::from_millis(4_000);
/// How long a step may take to settle before the next.
pub(super) const SETTLE: Duration = Duration::from_millis(2_500);
/// The pane's height is between these shares of its width.
const LEAST_HEIGHT: f32 = 0.3;
const MOST_HEIGHT: f32 = 1.4;
/// Maximum pane height in pixels when `--whole` or `--size` lifts
/// [`MOST_HEIGHT`] so tall diagrams fill their requested width or frame
/// (REQ-193).
const TALLEST: f32 = 4000.0;
/// Around the diagram, and below it for the bar of the play.
const MARGIN: f32 = 40.0;
/// How wide a picture is at most when no width is asked for.
const WIDEST: f32 = 1200.0;
pub(super) const BAR: f32 = 90.0;
/// The narrowest a play's pane gets as it is drawn at a larger scale:
/// room for its bar's options side by side.
const NARROWEST_PANE: f32 = 320.0;
/// The steps a play's scale goes up in.
const SCALE_STEP: f32 = 0.25;
/// How much of its size the diagram keeps at least as a play's bar grows
/// with the scale, and takes more of the picture's height.
const KEPT: f32 = 0.9;

/// The pane of a picture `width` pixels wide drawn at `scale`, in its own
/// pixels: the height from `drawn`, the diagram's size, with room for
/// `bar`, the bar's in a pane so wide, and [`paper::view::FIT_MARGIN`] on
/// every side so `View::fitted` fills both axes equally; clamped to
/// `most_height` output pixels, a whole number of the picture's pixels high.
fn pane_of(
    width: f32,
    scale: f32,
    drawn: Size,
    bar: impl Fn(f32) -> f32,
    most_height: f32,
) -> Size {
    let wide = width / scale;
    let margin = 2.0 * paper::view::FIT_MARGIN;
    let natural =
        (wide - margin).max(1.0) * drawn.height / drawn.width.max(1.0) + margin + bar(wide);
    let high = natural.clamp(
        wide * LEAST_HEIGHT,
        (most_height / scale).max(wide * LEAST_HEIGHT),
    );
    Size::new(wide, (high * scale).round() / scale)
}

/// The scale a play is drawn at in a picture `width` pixels wide, and its
/// pane at it: as a window at that scale draws it, the diagram of `drawn`
/// size still fitting at 100 % or nearer, so the bar under it is as large
/// as its words (REQ-128). The diagram keeps [`KEPT`] of the size it has
/// at 1 at least, and the pane stays [`NARROWEST_PANE`] wide; a diagram
/// that fits at less than 100 % is drawn at 1.
fn staged(width: f32, drawn: Size, bar: impl Fn(f32) -> f32, most_height: f32) -> (f32, Size) {
    // The zoom the diagram fits at in the pane drawn at `scale`.
    let zoom = |scale: f32| {
        let pane = pane_of(width, scale, drawn, &bar, most_height);
        let above = Size::new(pane.width, pane.height - bar(pane.width));
        paper::View::fitted(drawn, above).zoom
    };
    let unscaled = zoom(1.0);
    let fits = |scale: f32| {
        let fit = zoom(scale);
        width / scale >= NARROWEST_PANE
            && fit >= paper::view::READ_ZOOM
            && fit * scale >= unscaled * KEPT
    };
    let mut scale = 1.0;
    while fits(scale + SCALE_STEP) {
        scale += SCALE_STEP;
    }
    (scale, pane_of(width, scale, drawn, &bar, most_height))
}

/// Writes the play, or the fold; says what it wrote.
pub fn play(args: &Moving) -> Result<String> {
    let film = Film::of(&args.output).with_context(|| {
        format!(
            "{} is no picture that moves: .gif, .webp, .png (an animated PNG), or .html (a fold, a dive, a build, a lockstep, a history, traffic, a sweep or ink as a page)",
            args.output.display()
        )
    })?;
    anyhow::ensure!(
        args.steps.is_none_or(|s| s <= MAX_PLAY_STEPS),
        "--steps takes at most {MAX_PLAY_STEPS}"
    );
    anyhow::ensure!(
        args.events.len() <= MAX_PLAY_STEPS,
        "--events takes at most {MAX_PLAY_STEPS} events"
    );
    let fps = args.fps.unwrap_or(film.usual_fps());
    let timing = args.timing;
    anyhow::ensure!(
        timing
            .duration
            .is_none_or(|d| d.is_finite() && (0.5..=600.0).contains(&d)),
        "--duration takes 0.5 to 600 seconds"
    );
    anyhow::ensure!(
        timing
            .hold
            .is_none_or(|h| h.is_finite() && (0.0..=60.0).contains(&h)),
        "--hold takes 0 to 60 seconds"
    );
    if let Some((wide, tall)) = args.size {
        anyhow::ensure!(
            film != Film::Page,
            "a page fits its window: --size is for a GIF, a WebP or a PNG"
        );
        let least = if args.lockstep { 400 } else { 200 };
        anyhow::ensure!(
            (least..=4000).contains(&wide) && (200..=4000).contains(&tall),
            "--size takes {least} to 4000 pixels across and 200 to 4000 down"
        );
    }
    anyhow::ensure!(
        film != Film::Page || args.ink || timing == super::gifs::Timing::default(),
        "a page plays at its own pace: --duration and --hold are for a GIF, a WebP or a PNG, and for ink"
    );
    anyhow::ensure!(
        fps >= 1 && fps <= film.most_fps(),
        "--fps takes 1 to {} for {}",
        film.most_fps(),
        match film {
            Film::Gif => "a GIF",
            Film::Apng => "an animated PNG",
            Film::Webp => "a WebP",
            Film::Page => "a page",
        }
    );
    anyhow::ensure!(
        !args.bare || args.builds,
        "--no-code leaves the source out beside a build: it goes with --build"
    );
    if args.builds {
        anyhow::ensure!(
            args.width.is_none_or(|width| (200..=4000).contains(&width)),
            "--width takes 200 to 4000"
        );
        return super::building::build(args, film, fps);
    }
    if args.ink {
        anyhow::ensure!(
            args.width.is_none_or(|width| (200..=4000).contains(&width)),
            "--width takes 200 to 4000"
        );
        return super::ink::ink(args, film, fps);
    }
    if let Some(names) = &args.themes {
        anyhow::ensure!(
            args.width.is_none_or(|width| (200..=4000).contains(&width)),
            "--width takes 200 to 4000"
        );
        return super::sweep::sweep(args, names, film, fps);
    }
    if !args.traffic.is_empty() {
        anyhow::ensure!(
            args.width.is_none_or(|width| (200..=4000).contains(&width)),
            "--width takes 200 to 4000"
        );
        return super::traffic::traffic(args, film, fps);
    }
    if args.history || args.travel.is_some() {
        anyhow::ensure!(
            args.width.is_none_or(|width| (200..=4000).contains(&width)),
            "--width takes 200 to 4000"
        );
        return super::timelapse::timelapse(args, film, fps);
    }
    if args.lockstep {
        anyhow::ensure!(
            args.width.is_none_or(|width| (400..=4000).contains(&width)),
            "--width takes 400 to 4000 for a lockstep"
        );
        return super::lockstep::lockstep(args, film, fps);
    }
    if film == Film::Page {
        if !args.dives.is_empty() {
            let (name, _) = args.named("");
            anyhow::ensure!(
                name == omaspec_core::project::FILE,
                "--dive zooms into the tiles of a project's map: give it the project's {}",
                omaspec_core::project::FILE
            );
            return super::flight::write(args);
        }
        return fold_page(args);
    }
    anyhow::ensure!(
        args.width.is_none_or(|width| (200..=4000).contains(&width)),
        "--width takes 200 to 4000"
    );
    // An event the machine does not offer stops the play before anything
    // is drawn, not after the frames up to it.
    rehearse(args)?;
    // Each frame a tick later than the one before, however long drawing it
    // took: every frame is in the picture, and none waits.
    let _clock = crate::clock::Recording::start();
    let mut stage = Stage::new(args, film, fps)?;
    let told = if !args.dives.is_empty() {
        stage.dive(&args.dives)?
    } else if !args.folds.is_empty() {
        stage.fold(&args.folds, !args.whole)?
    } else {
        stage.play(args)?
    };

    let mut frames = std::mem::take(&mut stage.frames);
    drop(stage);
    super::films::timed(&mut frames, args.timing, film, fps, super::gifs::Rest::Last)?;
    let Some((w, h)) = frames.size() else {
        bail!("no frame was drawn");
    };
    let (bytes, count) = match film {
        Film::Gif => frames.encode(args.quality)?,
        Film::Apng => super::films::apng(&frames, fps)?,
        Film::Webp => super::films::webp(&frames, fps)?,
        Film::Page => unreachable!("a page is written before a frame is drawn"),
    };
    crate::files::write_atomic(&args.output, &bytes)
        .with_context(|| format!("cannot write {}", args.output.display()))?;
    Ok(format!(
        "{} → {} ({} frames, {}×{}, {})",
        args.file.display(),
        args.output.display(),
        count,
        w,
        h,
        told
    ))
}

/// Writes the fold of `args.folds` as a page that plays it in vectors
/// ([`omaspec_render::export::folding`]): the picture before the first
/// fold and the one after each, drawn here in the theme's colors with
/// their parts marked, and the glide from each to the next as the pane
/// works it out. Nothing is drawn in pixels, so it needs no GPU.
fn fold_page(args: &Moving) -> Result<String> {
    use omaspec_render::export::folding;

    anyhow::ensure!(
        !args.folds.is_empty() && args.dives.is_empty(),
        "a page plays a fold: name the containers with --fold (a play as a page is \
         `omaspec render FILE -o play.html`)"
    );
    let text = args.read()?;
    let (name, language) = args.named(&text);
    let start = Start {
        files: vec![args.file.clone()],
        folder: None,
        forced: args.forced,
    };
    let app = film_app(args, start)?;
    let (source, pending) = app.diagram_source_in(args.root.as_deref(), &text, language);
    let shift = pending.map(|p| p.shift);
    let place = Place::of(&args.file, None);
    let mut renderer = Renderer::new(&crate::commands::render_config());
    let mut maps = Vec::new();
    let mut pictures = Vec::new();
    for folded in 0..=args.folds.len() {
        let asked = crate::worker::folded(
            &source,
            language,
            &args.folds[..folded],
            crate::worker::Views::default(),
        );
        let mut rendered = renderer
            .render_at(&asked, language, place.as_ref())
            .map_err(|err| anyhow::anyhow!("{err}"))?;
        if let Some(shift) = shift {
            rendered.map = shift.map(&rendered.map);
            if shift.added != 0 || shift.replaced != 0 {
                rendered.svg = shift.svg(&rendered.svg);
            }
        }
        if folded == 0 {
            let offered: Vec<&str> = rendered
                .map
                .places
                .iter()
                .filter(|place| place.frame)
                .map(|place| place.name.as_str())
                .collect();
            offered_all(&args.folds, &offered)?;
            anyhow::ensure!(
                omaspec_uml::glides_by_parts(&rendered.svg),
                "this kind of diagram does not glide by its parts yet: write the fold as .webp, .png or .gif"
            );
        }
        let size = omaspec_render::export::parse(&rendered.svg)
            .map_err(|err| anyhow::anyhow!("{err}"))?
            .size();
        pictures.push(folding::Picture {
            svg: rendered.svg,
            size: (size.width(), size.height()),
        });
        maps.push(rendered.map);
    }
    // The page draws in each picture's own units, which a `scale` sets
    // apart from the pixels the map is in.
    let units: Vec<super::timelapse::Units> = pictures
        .iter()
        .map(|p| super::timelapse::Units::of(&p.svg, p.size))
        .collect();
    let glides = maps
        .windows(2)
        .enumerate()
        .map(|(at, maps)| {
            let mut glide = paper::headless::fold_glide(
                &maps[0],
                &maps[1],
                pictures[at].size,
                pictures[at + 1].size,
                false,
            );
            super::timelapse::remap(&mut glide, units[at], units[at + 1]);
            glide
        })
        .collect();
    for (picture, units) in pictures.iter_mut().zip(&units) {
        picture.size = units.size(picture.size);
    }
    let (paper, accent) = crate::look::palette_stage(&app.palette);
    let page = folding::page(
        &folding::Folding {
            names: args.folds.clone(),
            captions: Vec::new(),
            pictures,
            glides,
            paper,
            accent,
        },
        Some(omaspec_render::export::Source {
            code: &text,
            language,
            file: Some(&name),
            folds: &[],
        }),
        name.rsplit_once('.')
            .map_or(name.as_str(), |(stem, _)| stem),
    )
    .map_err(|err| anyhow::anyhow!("{err}"))?;
    crate::files::write_atomic(&args.output, page.as_bytes())
        .with_context(|| format!("cannot write {}", args.output.display()))?;
    Ok(format!(
        "{} → {} (a page, {} KB, {} folded and unfolded in vectors)",
        args.file.display(),
        args.output.display(),
        page.len().div_ceil(1024),
        args.folds.join(", ")
    ))
}

/// The editor without a window, its diagram's pane on a screen, and the
/// frames drawn so far.
struct Stage {
    app: App,
    screen: Screen,
    frames: super::gifs::Frames,
    /// How long each frame stays: hundredths of a second in a GIF, one
    /// tick in a picture in full color.
    delay: u16,
    /// How long a frame stays.
    tick: Duration,
    key: u64,
    text: String,
    language: Language,
    file: PathBuf,
    /// The project whose look the diagram is drawn in ([`Moving::root`]).
    root: Option<PathBuf>,
}

impl Stage {
    /// The diagram of `args.file` drawn in a pane of its size, in the
    /// theme asked for.
    fn new(args: &Moving, film: Film, fps: u32) -> Result<Self> {
        let text = args.read()?;
        let (name, language) = args.named(&text);
        let project = name == omaspec_core::project::FILE;
        anyhow::ensure!(
            project || args.dives.is_empty(),
            "--dive zooms into the tiles of a project's map: give it the project's {}",
            omaspec_core::project::FILE
        );
        anyhow::ensure!(
            !project || !args.dives.is_empty(),
            "a project's map plays nothing; --dive TILE zooms into one of its tiles"
        );
        // A project is read from where it really lies, as the window
        // reads it.
        let file = if project {
            std::fs::canonicalize(&args.file)
                .with_context(|| format!("cannot find {}", args.file.display()))?
        } else {
            args.file.clone()
        };
        let start = Start {
            files: vec![file.clone()],
            folder: None,
            forced: args.forced,
        };
        let mut app = film_app(args, start)?;
        let key = app.doc().key;
        // The pane's pictures go up to this screen's GPU as they are made,
        // as the window's go up to its own.
        let mut screen = match args.renderer {
            Some(renderer) => Screen::drawn_by(&app, 1.0, Some(renderer)),
            None => Screen::new(&app, 1.0),
        }
        .map_err(|why| anyhow::anyhow!(why))?;
        let scaled = app.doc_mut().paper.set_scale_factor(1.0);
        screen.run_task(&mut app, scaled.map(move |m| Message::Paper(key, m)));
        screen.perform(
            &mut app,
            Message::Paper(key, paper::Message::Viewport(Size::new(800.0, 600.0))),
        );
        if project {
            let root = file.parent().context("a project lies in a folder")?;
            let (specs, atlas) = crate::specs::read_project(root);
            screen.perform(
                &mut app,
                Message::Specs(root.to_owned(), Arc::new(specs), Arc::new(atlas)),
            );
            map(&mut app, &screen, key)?;
        } else {
            shown(
                &mut app,
                &screen,
                key,
                &text,
                language,
                &file,
                args.root.as_deref(),
            )?;
        }
        // The width asked for, else twice the diagram's size up to
        // WIDEST; the height from the diagram, with room for the bar a play
        // has, in as many rows as its options will need.
        let drawn = app.doc().paper.diagram_size();
        let played = args.folds.is_empty() && args.dives.is_empty() && !args.no_bar;
        let bar = |pane: f32| {
            if played {
                BAR + paper::play_bar_extra(&text, language, pane)
            } else {
                0.0
            }
        };
        // A play with `--whole` or `--size WxH` lifts `MOST_HEIGHT` so a tall
        // diagram fills the requested width or frame instead of shrinking into
        // a 1.4-high box padded with empty paper (REQ-193).
        let cap_for = |width: f32| {
            if let Some((_, tall)) = args.size {
                let narrow = pane_of(200.0, 1.0, drawn, bar, TALLEST).height;
                if narrow > tall as f32 {
                    tall as f32
                } else {
                    TALLEST
                }
            } else if args.whole {
                TALLEST
            } else {
                width * MOST_HEIGHT
            }
        };
        // The scale a picture `width` wide is drawn at, and its pane.
        let laid = |width: f32| {
            let cap = cap_for(width);
            if played {
                staged(width, drawn, bar, cap)
            } else {
                (1.0, pane_of(width, 1.0, drawn, bar, cap))
            }
        };
        let width = args
            .asked_width(200, |width| {
                let (scale, size) = laid(width);
                size.height * scale
            })?
            .unwrap_or_else(|| {
                (drawn.width * 2.0 + 2.0 * MARGIN)
                    .clamp(320.0, WIDEST)
                    .round()
            });
        let (scale, size) = laid(width);
        screen.scale = scale;
        let scaled = app.doc_mut().paper.set_scale_factor(scale);
        screen.run_task(&mut app, scaled.map(move |m| Message::Paper(key, m)));
        app.doc_mut().paper.view.fit = true;
        // Through the window, which draws the diagram of a tile in the
        // pane's size before its tab shows.
        screen.perform(
            &mut app,
            Message::Paper(key, paper::Message::Viewport(size)),
        );
        screen.size = size;
        screen.shows = Shows::Diagram;
        let tick = Duration::from_micros(1_000_000 / u64::from(fps));
        // The picture stands from the first frame kept: it fades in over
        // frames that are drawn and left out, as it has faded in by the
        // time a window's reader looks at it.
        screen.run_frames(
            &mut app,
            FADE_IN_FRAMES,
            tick,
            |app| app.doc().paper.fading().is_none(),
            |_| {},
        );
        Ok(Self {
            app,
            screen,
            frames: super::gifs::Frames::within(args.size),
            delay: match film {
                Film::Gif => u16::try_from((100 / fps).max(2)).unwrap_or(5),
                Film::Apng | Film::Webp | Film::Page => 1,
            },
            tick,
            key,
            text,
            language,
            file,
            root: args.root.clone(),
        })
    }

    /// Draws frames for `most`, or until `done`.
    fn run(&mut self, most: Duration, done: impl Fn(&App) -> bool) {
        let count = (most.as_secs_f32() / self.tick.as_secs_f32()).ceil() as usize;
        let (frames, delay) = (&mut self.frames, self.delay);
        self.screen
            .run_frames(&mut self.app, count.max(1), self.tick, done, |shot| {
                frames.push(shot.width, shot.height, &shot.rgba, delay);
            });
    }

    /// A step's motion to its end, and a moment on what it reached.
    fn step(&mut self, done: impl Fn(&App) -> bool) {
        self.run(SETTLE, done);
        self.run(HOLD, |_| false);
    }

    /// Hands `message` to the editor, its tasks run at once.
    fn send(&mut self, message: Message) {
        self.screen.perform(&mut self.app, message);
    }

    /// The play's opening, drawn and left out as the fade-in is: its bar
    /// comes under the picture, which glides to its fit above it, and the
    /// veil comes down with the start lit. The first frame kept is the
    /// play standing at its start (REQ-096); kept, the first frame was the
    /// picture as large as before the bar, cut at its top and not yet
    /// veiled, brighter than the rest. `full` is the pane before the bar;
    /// none where the play has none.
    fn begun(&mut self, full: Option<Size>) {
        let (app, tick) = (&mut self.app, self.tick);
        // Until the pane has heard of the bar: it may tell its new height
        // a frame late.
        if let Some(full) = full {
            self.screen.run_frames(
                app,
                FADE_IN_FRAMES,
                tick,
                |app| app.doc().paper.viewport() != full,
                |_| {},
            );
        }
        let standing = |app: &App| {
            let paper = &app.doc().paper;
            !paper.play_moving(crate::clock::now()) && paper.fading().is_none()
        };
        self.screen
            .run_frames(app, FADE_IN_FRAMES, tick, standing, |_| {});
    }

    /// Runs the play; the events it took.
    fn play(&mut self, args: &Moving) -> Result<String> {
        let moving = |app: &App| !app.doc().paper.play_moving(crate::clock::now());
        // Where the whole is too large to read, the view follows each step.
        self.app.doc_mut().paper.follow_play = !args.whole;
        // Its bar has no tools: nothing in a film is pressed.
        self.app.doc_mut().paper.play_bar = if args.no_bar {
            paper::PlayBar::Hidden
        } else {
            paper::PlayBar::Filmed
        };
        let full = self.app.doc().paper.viewport();
        self.send(Message::Command(Command::Play));
        if !self.app.doc().paper.playing() {
            let why = self
                .app
                .notice
                .clone()
                .unwrap_or_else(|| "the diagram cannot be played".into());
            // What does move of a diagram that is drawn and plays nothing
            // (REQ-122); a diagram not drawn says why alone.
            if why == crate::paper::NOTHING_PLAYS {
                bail!(
                    "{why}; any diagram builds itself up beside its source with --build, is drawn as with a pen and inked with --ink, or sweeps through themes with --themes"
                );
            }
            bail!("{why}");
        }
        self.begun((!args.no_bar).then_some(full));
        self.step(moving);
        let mut taken = Vec::new();
        let mut walked = Vec::new();
        let mut script = Script::default();
        let start = omaspec_model::Machine::read(&self.text, self.language)
            .map(|machine| machine.start_options())
            .unwrap_or_default();
        // Where a scenario stood when the play stopped, of all its steps;
        // its notes of their own are steps too, and the default counts
        // its messages (REQ-106).
        let mut scenario = None;
        let timing_plan = if !args.events.is_empty() {
            script::timing_moments(&self.text, self.language)
                .map(|moments| script::resolve_timing_events(&moments, &args.events))
                .transpose()?
        } else {
            None
        };
        let notes = {
            let paper = &self.app.doc().paper;
            paper
                .step_lines()
                .len()
                .saturating_sub(paper.message_lines().len())
        };
        for step in 0.. {
            let offer = self.app.doc().paper.offer();
            let Some(paper::Offer::Machine { options, ended, .. }) = offer else {
                // Timing diagram with `--events 20,26`: visit each named
                // timestamp in order (REQ-167).
                if let Some(plan) = &timing_plan {
                    let limit = args.steps.map_or(plan.len(), |s| s.min(plan.len()));
                    if step >= limit {
                        break;
                    }
                    let (target_at, label) = &plan[step];
                    taken.push(label.clone());
                    self.send(Message::Command(Command::PlayAsk(Ask::Step(*target_at))));
                    if !self.app.doc().paper.playing() {
                        break;
                    }
                    self.step(moving);
                    continue;
                }
                // A scenario or a git graph: its next message or commit,
                // every one up to `SCENARIO_STEPS` without `--steps`, none
                // past its end.
                let at = match offer {
                    Some(paper::Offer::Scenario { at, of, kind, .. }) => {
                        scenario = Some((at, of, kind));
                        if at >= of {
                            break;
                        }
                        Some(at)
                    }
                    _ => None,
                };
                let limit = match (args.steps, at) {
                    (Some(steps), _) => steps,
                    (None, Some(_)) => SCENARIO_STEPS + notes,
                    (None, None) => args.machine_steps(),
                };
                if step >= limit {
                    break;
                }
                self.send(Message::Command(Command::PlayAsk(Ask::Next)));
                if !self.app.doc().paper.playing() {
                    break;
                }
                // A step that does not move it on would be held for ever.
                if let (Some(was), Some(paper::Offer::Scenario { at, .. })) =
                    (at, self.app.doc().paper.offer())
                    && at == was
                {
                    break;
                }
                self.step(moving);
                continue;
            };
            if step == 0
                && step < args.machine_steps()
                && let Some(label) = script.begin(&start, &options, &args.events)?
            {
                taken.push(label);
            }
            if step >= args.machine_steps() || ended || options.is_empty() {
                break;
            }
            let Some(choice) = script.pick(&options, &args.events, step, &walked)? else {
                break;
            };
            walked.push(options[choice].clone());
            taken.push(options[choice].0.trim().to_owned());
            self.send(Message::Command(Command::PlayAsk(Ask::Take(choice))));
            self.step(moving);
        }
        // The picture ends on the state the play reached, held a moment
        // longer, and loops from there: the play's leaving is not in it. A
        // camera that followed it goes back to the whole as the play starts
        // again, so the loop begins where it ends.
        self.run(HOLD, |_| false);
        if !self.app.doc().paper.view.fit {
            self.send(Message::Command(Command::PlayAsk(Ask::Restart)));
            self.step(moving);
        }
        Ok(match scenario {
            Some((at, of, kind)) if at < of && taken.is_empty() => {
                stopped(at, of, kind, notes > 0, args.steps.is_some())
            }
            _ if taken.is_empty() => "played".to_owned(),
            _ => taken.join(", "),
        })
    }

    /// Folds the containers `names` one after another, as a click on
    /// their buttons does, and unfolds them the other way round, so the
    /// picture ends as it began; what it folded.
    /// With `follow`, where the whole is too large to read, the view goes
    /// to each container before it folds and to its box after, as a play's
    /// camera follows its steps, and ends on the whole (REQ-071).
    fn fold(&mut self, names: &[String], follow: bool) -> Result<String> {
        let offered = self.app.doc().paper.containers();
        offered_all(names, &offered)?;
        self.run(HOLD, |_| false);
        let folds = names.iter().map(|name| (name, true));
        let unfolds = names.iter().rev().map(|name| (name, false));
        let still = |app: &App| {
            let paper = &app.doc().paper;
            paper.fading().is_none() && paper.glide().is_none()
        };
        // Only where the camera moves does the picture wait for it: a
        // diagram that reads whole folds as it did.
        let camera = |stage: &mut Self, name: Option<&String>| {
            if follow {
                let ask = paper::Message::Camera(name.cloned());
                stage.send(Message::Paper(stage.key, ask));
                if stage.app.doc().paper.glide().is_some() {
                    stage.step(still);
                }
            }
        };
        for (name, fold) in folds.chain(unfolds) {
            camera(self, Some(name));
            let ask = if fold {
                paper::Message::Fold(name.clone())
            } else {
                paper::Message::Unfold(name.clone())
            };
            self.send(Message::Paper(self.key, ask));
            shown(
                &mut self.app,
                &self.screen,
                self.key,
                &self.text,
                self.language,
                &self.file,
                self.root.as_deref(),
            )?;
            self.step(still);
            camera(self, Some(name));
        }
        camera(self, None);
        Ok(format!("{} folded and unfolded", names.join(", ")))
    }
    /// Zooms into each of the map's tiles `names` and back out, as a
    /// click on the tile and Alt+Left do; what it zoomed into.
    fn dive(&mut self, names: &[String]) -> Result<String> {
        let still = |app: &App| app.doc().paper.glide().is_none();
        self.run(HOLD, |_| false);
        for name in names {
            // `Orders/Checkout`: into the tile, and on along the link of
            // the diagram there, a flight through the project
            // (docs/adr/0018); back out the same way. A name with a `/`
            // of its own (`Login/Logout`) is taken whole where it names
            // a link.
            let parts: Vec<&str> = name.split('/').collect();
            anyhow::ensure!(
                parts.iter().all(|part| !part.trim().is_empty()),
                "{name}: a flight names a tile and the links after it, as Orders/Checkout"
            );
            // Each flight starts on the map, where the one before came
            // back out to.
            anyhow::ensure!(
                self.app.doc().key == self.key,
                "{name}: the way back out of the flight before did not reach the map"
            );
            // What each step was: a diagram followed, or a folder's map
            // shown in the map's own tab, which the way back draws again.
            let mut taken: Vec<(String, bool)> = Vec::new();
            let mut next = 0;
            while next < parts.len() {
                let here = self.app.doc().key;
                let paper = &self.app.doc().paper;
                let links = paper.links();
                // The longest run of the parts left that names a link here.
                let found = (next + 1..=parts.len()).rev().find_map(|end| {
                    let wanted = parts[next..end].join("/");
                    links
                        .iter()
                        .find(|one| one.name.trim() == wanted.trim())
                        .map(|one| (end, one))
                });
                let Some((end, link)) = found else {
                    let what = match taken.last() {
                        None => "no tile of the map".to_owned(),
                        Some((last, _)) => format!("no link of {last}"),
                    };
                    let has = if links.is_empty() {
                        "none".to_owned()
                    } else {
                        links
                            .iter()
                            .map(|one| one.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    };
                    bail!("{} is {what}; it has {has}", parts[next].trim());
                };
                let at = click_on(paper, link).with_context(|| {
                    format!("{} lies under other links: no click reaches it", link.name)
                })?;
                let followed = link.name.clone();
                let folder = link.folder.is_some();
                self.send(Message::Paper(here, paper::Message::Follow(at)));
                // A folder's tile shows the folder's map in this tab: the
                // flight goes on there.
                if folder {
                    map(&mut self.app, &self.screen, here)?;
                    self.run(self.tick, |_| false);
                    self.run(DIVE, |app| app.doc().paper.arrived());
                    self.run(HOLD, |_| false);
                    taken.push((followed, true));
                    next = end;
                    continue;
                }
                let target = self
                    .app
                    .docs
                    .iter()
                    .map(|doc| doc.key)
                    .find(|key| self.app.is_arriving(*key))
                    .with_context(|| match &self.app.notice {
                        Some(why) => format!("{followed} opens no diagram: {why}"),
                        None => format!("{followed} opens no diagram"),
                    })?;
                // Its picture arrives with the zoom.
                linked(&mut self.app, &self.screen, target)?;
                // The way in, the diagram in its own tab, and a moment there.
                self.run(self.tick, |_| false);
                self.run(DIVE, still);
                self.send(Message::Worker(worker::Event::Due(worker::Alarm::Follow)));
                self.run(self.tick * 2, |_| false);
                self.run(HOLD, |_| false);
                taken.push((followed, false));
                next = end;
            }
            // The way back out, a step for each link, and the map again;
            // out of a folder, the map of the folder around it drawn.
            for (_, folder) in taken.iter().rev() {
                self.send(Message::Command(Command::Back));
                if *folder {
                    let here = self.app.doc().key;
                    map(&mut self.app, &self.screen, here)?;
                    self.run(self.tick, |_| false);
                    self.run(DIVE, |app| app.doc().paper.arrived());
                } else {
                    self.run(self.tick, |_| false);
                    self.run(DIVE, still);
                }
                self.run(HOLD, |_| false);
            }
        }
        Ok(format!("into {} and back", names.join(", ")))
    }
}

/// A point of the pane where a click takes `link`: its middle, else the
/// first of a grid over it where no smaller link lies over it, as the
/// states inside a state's box do.
fn click_on(paper: &paper::Paper, link: &omaspec_render::Link) -> Option<iced::Point> {
    const GRID: usize = 16;
    let rect = paper.view.on_screen(
        paper::link_rect(link),
        iced::Rectangle::with_size(paper.viewport()),
    );
    std::iter::once(rect.center())
        .chain((0..GRID * GRID).map(|i| {
            let (column, row) = ((i % GRID) as f32, (i / GRID) as f32);
            iced::Point::new(
                rect.x + rect.width * (column + 0.5) / GRID as f32,
                rect.y + rect.height * (row + 0.5) / GRID as f32,
            )
        }))
        .find(|&at| {
            paper
                .link_at(at)
                .is_some_and(|under| std::ptr::eq(under, link))
        })
}
