//! A state machine played: by the writer, step by step, or as a recorded
//! trace says, the states it is in lit, a light along each transition.

use std::time::Duration;

use iced::Point;
use iced::time::Instant;
use iced::widget::canvas::{Frame, Stroke};
use omaspec_model::{Followed, Machine, Placed, Run, Taken};

use super::super::canvas::fill_paper_band;
use super::super::light::{LINGER, MACHINE, appearance, draw_run, ease_out, fraction};

use super::super::focus::Outline;
use super::draw::*;
use super::*;
use omaspec_uml::map::Spot;

pub struct MachinePlay {
    pub(super) machine: Machine,
    pub(super) placed: Placed,
    /// By state index: its outline as the picture draws it, where the
    /// picture marks its parts ([`Play::shape`]); its light follows it.
    pub(in crate::paper) outlines: Vec<Option<Outline>>,
    /// The notes on the states, each by its state's index and in the shape
    /// the picture draws it ([`Play::shape`]): it comes through the veil
    /// with its state (REQ-129).
    pub(in crate::paper) notes: Vec<(usize, Outline)>,
    /// The diagram's chrome (title, header, caption, footer) in diagram
    /// units: stays clear of the veil (REQ-179).
    pub(in crate::paper) chrome: Vec<omaspec_uml::graph::Rect>,
    /// What moves the machine.
    pub(super) driver: Driver,
    /// The transitions on screen and when each one's light travels.
    pub(super) shown: Vec<Travel>,
    /// For each state, when its light went on or off.
    pub(super) lights: Vec<Vec<(Instant, bool)>>,
    /// When the steps scheduled so far are done; the next starts then.
    pub(super) free_at: Instant,
    pub(super) begun: Instant,
    /// The source line of each step scheduled, from when its light sets
    /// off; the editor lights each in turn.
    pub(super) lines: Vec<(Instant, usize)>,
    /// What the steps scheduled last leave and enter, and the ways between
    /// them, in diagram units: where a following camera looks.
    pub(super) focus: Option<iced::Rectangle>,
    /// When a line it could not follow was played: the states it is in
    /// flash in the color of what deviates.
    pub(super) flashes: Vec<Instant>,
    /// In a trace followed live, when an object's line deviated, and the
    /// states it is in: they alone flash, not those of the others.
    pub(super) marks: Vec<(Instant, Vec<usize>)>,
}

pub(super) enum Driver {
    /// The writer, picking what happens next.
    Writer(Box<Writer>),
    /// A recorded trace, line by line.
    Trace(Box<TraceRun>),
    /// A trace followed while it is written.
    Live(Box<LiveRun>),
}

pub(super) struct Writer {
    /// Where the machine can be and what it offers there ([`every_offer`]).
    pub(super) every: std::sync::Arc<Vec<Offered>>,
    /// The run as it started, for a restart.
    pub(super) start: Run,
    pub(super) run: Run,
    /// The run before each step the writer took, for going back.
    pub(super) before: Vec<Run>,
    pub(super) hover: Option<usize>,
    pub(super) steps: usize,
}

pub(super) struct TraceRun {
    /// The trace's file name.
    pub(super) name: String,
    pub(super) object: String,
    pub(super) followed: Followed,
    /// Lines played so far.
    pub(super) played: usize,
    /// A scenario's participant played beside it, which the scenario's
    /// play steps on: its bar only says where it is and what went wrong.
    pub(super) beside: bool,
}

impl TraceRun {
    /// Where the object can be after the lines played.
    pub(super) fn lit(&self) -> &[usize] {
        match self.played.checked_sub(1) {
            Some(last) => &self.followed.steps[last].at,
            None => &self.followed.begins,
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct Travel {
    pub(super) route: Option<Vec<(f32, f32)>>,
    pub(super) start: Instant,
    pub(super) took: Duration,
    /// The states it arrives in, for the ripple.
    pub(super) entered: Vec<usize>,
}

/// Where the machine can be in `graph`, and what it offers there, each
/// once: the bar takes its rows from them (the first runs of a machine
/// that can be in more ways).
pub(super) fn every_offer(m: &Machine, graph: &Graph) -> Vec<Offered> {
    let mut offers: Vec<Offered> = Vec::new();
    for (run, ways) in graph.runs.iter().zip(&graph.options) {
        let offer = (
            m.shown_at(run.active()),
            ways.iter().map(|way| m.option(way.transition)).collect(),
        );
        if !offers.contains(&offer) {
            offers.push(offer);
        }
    }
    offers
}

/// What `steps` leave and enter and the ways they take, as `placed` has
/// them: where a following camera looks.
fn focus_of(placed: &Placed, steps: &[Taken]) -> Option<iced::Rectangle> {
    let rect = |x: f32, y: f32, w: f32, h: f32| {
        iced::Rectangle::new(
            iced::Point::new(x, y),
            iced::Size::new(w.max(1.0), h.max(1.0)),
        )
    };
    let mut boxes = Vec::new();
    for step in steps {
        for &state in step.left.iter().chain(&step.entered) {
            if let Some(spot) = &placed.states[state] {
                boxes.push(rect(spot.rect.x, spot.rect.y, spot.rect.w, spot.rect.h));
            }
        }
        if let Some(points) = &placed.routes[step.transition] {
            let (xs, ys): (Vec<f32>, Vec<f32>) = points.iter().copied().unzip();
            let (left, top) = (
                xs.iter().copied().fold(f32::MAX, f32::min),
                ys.iter().copied().fold(f32::MAX, f32::min),
            );
            let (right, bottom) = (
                xs.iter().copied().fold(f32::MIN, f32::max),
                ys.iter().copied().fold(f32::MIN, f32::max),
            );
            if left <= right && top <= bottom {
                boxes.push(rect(left, top, right - left, bottom - top));
            }
        }
    }
    boxes.into_iter().reduce(|a, b| a.union(&b))
}

impl MachinePlay {
    pub(super) fn new(machine: Machine, placed: Placed, driver: Driver, now: Instant) -> Self {
        MachinePlay {
            lights: vec![Vec::new(); machine.states.len()],
            machine,
            placed,
            outlines: Vec::new(),
            notes: Vec::new(),
            chrome: Vec::new(),
            driver,
            shown: Vec::new(),
            free_at: now + VEIL_FADE / 2,
            begun: now,
            lines: Vec::new(),
            focus: None,
            flashes: Vec::new(),
            marks: Vec::new(),
        }
    }

    /// Reads what the followed trace's file says since: runs along the
    /// transitions its new lines take, or shows at once where a burst of
    /// them leads; whether anything came.
    pub(super) fn follow_more(&mut self, now: Instant) -> bool {
        let Driver::Live(live) = &mut self.driver else {
            return false;
        };
        let Some(came) = live.read_more() else {
            return false;
        };
        let lit = live.lit();
        if came.run {
            for (_, step) in &came.steps {
                // A state another object still stands in stays lit.
                let held: Vec<Taken> = step
                    .taken
                    .iter()
                    .map(|t| Taken {
                        left: t
                            .left
                            .iter()
                            .copied()
                            .filter(|s| !lit.contains(s))
                            .collect(),
                        ..t.clone()
                    })
                    .collect();
                self.schedule(&held, now);
                let deviates = step
                    .finding
                    .as_ref()
                    .is_some_and(|f| f.severity == Severity::Error);
                if deviates {
                    self.marks.retain(|(at, _)| *at + FLASH > now);
                    self.marks.push((self.free_at.max(now), step.at.clone()));
                }
            }
            self.aim(&lit, now);
        } else {
            self.show(&lit, now);
        }
        true
    }

    pub(super) fn ask(&mut self, ask: Ask, now: Instant) {
        match self.driver {
            Driver::Writer(_) => self.ask_writer(ask, now),
            Driver::Trace(_) => self.ask_trace(ask, now),
            // What is written moves it; there is nothing to ask.
            Driver::Live(_) => {}
        }
    }

    pub(super) fn ask_writer(&mut self, ask: Ask, now: Instant) {
        let Driver::Writer(writer) = &mut self.driver else {
            return;
        };
        let options = writer.run.options(&self.machine);
        match ask {
            Ask::Take(n) => {
                if let Some(&t) = options.get(n) {
                    self.take(t, now);
                }
            }
            Ask::Next => {
                if let Some(&t) = options.first() {
                    self.take(t, now);
                }
            }
            Ask::Hover(n) => writer.hover = n.and_then(|n| options.get(n).copied()),
            Ask::Step(_) => {}
            Ask::Back => {
                if let Some(run) = writer.before.pop() {
                    writer.steps = writer.steps.saturating_sub(1);
                    self.switch(run, now);
                }
            }
            Ask::Restart => {
                writer.before.clear();
                writer.steps = 0;
                let start = writer.start.clone();
                self.switch(start, now);
            }
        }
    }

    /// A trace goes on line by line; there is nothing to pick.
    pub(super) fn ask_trace(&mut self, ask: Ask, now: Instant) {
        let Driver::Trace(trace) = &mut self.driver else {
            return;
        };
        match ask {
            Ask::Next => {
                let Some(step) = trace.followed.steps.get(trace.played).cloned() else {
                    return;
                };
                trace.played += 1;
                let deviates = step
                    .finding
                    .as_ref()
                    .is_some_and(|f| f.severity == Severity::Error);
                self.schedule(&step.taken, now);
                self.aim(&step.at, now);
                if deviates {
                    // A flash over is not drawn again.
                    self.flashes.retain(|&at| at + FLASH > now);
                    self.flashes.push(self.free_at.max(now));
                }
            }
            Ask::Back => {
                if trace.played > 0 {
                    trace.played -= 1;
                    let lit = trace.lit().to_vec();
                    self.flashes.clear();
                    self.show(&lit, now);
                }
            }
            Ask::Restart => {
                trace.played = 0;
                let lit = trace.lit().to_vec();
                self.flashes.clear();
                self.show(&lit, now);
            }
            Ask::Take(_) | Ask::Hover(_) | Ask::Step(_) => {}
        }
    }

    pub(super) fn take(&mut self, transition: usize, now: Instant) {
        let Driver::Writer(writer) = &mut self.driver else {
            return;
        };
        if writer.before.len() >= MAX_BACK {
            writer.before.remove(0);
        }
        writer.before.push(writer.run.clone());
        let steps = writer.run.take(&self.machine, transition);
        writer.hover = None;
        writer.steps += 1;
        self.schedule(&steps, now);
    }

    /// Goes to `run` at once.
    pub(super) fn switch(&mut self, run: Run, now: Instant) {
        self.show(run.active(), now);
        if let Driver::Writer(writer) = &mut self.driver {
            writer.run = run;
            writer.hover = None;
        }
    }

    /// Lights `lit` at once. A travel still on the way is dropped, and the
    /// lights fade from where they actually are.
    pub(super) fn show(&mut self, lit: &[usize], now: Instant) {
        self.shown.clear();
        self.lines.clear();
        for events in &mut self.lights {
            events.retain(|(t, _)| *t <= now);
        }
        for state in 0..self.machine.states.len() {
            let was = aimed(&self.lights[state], now);
            let is = lit.contains(&state);
            if was != is {
                light(&mut self.lights[state], now, is);
            }
        }
        self.free_at = now + LIGHT_FADE / 2;
    }

    /// Makes the lights end on `lit` once what is scheduled has arrived:
    /// where a trace could go several ways, or picks the object up again.
    pub(super) fn aim(&mut self, lit: &[usize], now: Instant) {
        let at = self.free_at.max(now);
        let mut changed = false;
        for (state, events) in self.lights.iter_mut().enumerate() {
            let on = lit.contains(&state);
            if events.last().is_some_and(|&(_, was)| was) != on {
                light(events, at, on);
                changed = true;
            }
        }
        if changed {
            self.free_at = self.free_at.max(at + LIGHT_FADE / 2);
        }
    }

    /// Lines the steps up after what is already on screen, in the model's
    /// time ([`omaspec_model::play::timed`]): one beat travels at once; the
    /// next beat waits until the longest of them has arrived.
    pub(super) fn schedule(&mut self, steps: &[Taken], now: Instant) {
        let began = now.max(self.free_at);
        let routes = &self.placed.routes;
        let (timed, through) = omaspec_model::play::timed(steps, |step| {
            routes[step.transition]
                .as_deref()
                .map_or(0, omaspec_model::play::travel_millis)
        });
        for omaspec_model::play::Timed { index, at, took } in timed {
            let step = &steps[index];
            let (at, took) = (
                began + Duration::from_millis(at),
                Duration::from_millis(took),
            );
            for &state in &step.left {
                light(&mut self.lights[state], at, false);
            }
            for &state in &step.entered {
                light(&mut self.lights[state], at + took, true);
            }
            self.shown.push(Travel {
                route: self.placed.routes[step.transition].clone(),
                start: at,
                took,
                entered: step.entered.clone(),
            });
            self.lines
                .push((at, self.machine.transitions[step.transition].line));
        }
        if !steps.is_empty() {
            self.free_at = began + Duration::from_millis(through);
            self.focus = focus_of(&self.placed, steps).or(self.focus);
        }
        // What has finished long ago is not drawn again.
        let old = now.checked_sub(Duration::from_secs(5)).unwrap_or(now);
        self.shown
            .retain(|t| t.start + t.took + LINGER + RIPPLE > old);
        // Nor waits a line nobody took: the preview lights none.
        self.lines.retain(|&(at, _)| at > old);
    }

    pub(super) fn settled(&self) -> Instant {
        let lights = self.free_at + LIGHT_FADE.max(LINGER).max(RIPPLE) + VEIL_FADE;
        // A flash where it could not follow runs to its end.
        self.flashes
            .iter()
            .chain(self.marks.iter().map(|(at, _)| at))
            .map(|&at| at + FLASH)
            .fold(lights, Instant::max)
    }

    /// The line of the last step whose light has set off by `now`; the
    /// lines before it are passed over.
    pub(super) fn take_line(&mut self, now: Instant) -> Option<usize> {
        let due = self.lines.iter().rposition(|&(at, _)| at <= now)?;
        let (_, line) = self.lines[due];
        self.lines.drain(..=due);
        Some(line)
    }

    pub(super) fn offer(&self) -> Offer {
        let m = &self.machine;
        let names = |states: &[usize]| m.shown_at(states);
        let writer = match &self.driver {
            Driver::Writer(writer) => writer,
            Driver::Live(live) => {
                let (last, finding) = (live.last(), live.wrong());
                // The pills say who stands where; the head counts them,
                // and who waits for a person.
                let mut head = match (live.objects(), live.only()) {
                    (1, Some(only)) => format!("live · {only}"),
                    (n, _) => format!("live · {n} objects"),
                };
                // Who waits the pills say; the head counts them.
                match (live.waiting(), live.objects()) {
                    (0, _) => {}
                    (1, 1) => head.push_str(" waits for you"),
                    (1, _) => head.push_str(" · 1 waits"),
                    (n, _) => head.push_str(&format!(" · {n} wait")),
                }
                match live.deviating() {
                    0 => {}
                    1 if live.objects() == 1 => head.push_str(" · deviates"),
                    1 => head.push_str(" · 1 deviates"),
                    n => head.push_str(&format!(" · {n} deviate")),
                }
                let object = head;
                let said = last.map_or_else(String::new, |(step, object)| {
                    match (&step.event, &step.state) {
                        (Some(event), Some(state)) => format!("{object}: {event} → {state}"),
                        (Some(event), None) => format!("{object}: {event}"),
                        (None, Some(state)) => format!("{object}: in {state}"),
                        (None, None) => object.to_owned(),
                    }
                });
                let at = names(&live.lit());
                return Offer::Trace {
                    name: live.name.clone(),
                    object,
                    played: live.lines,
                    of: live.lines,
                    line: last.map(|(s, _)| s.line + 1),
                    time: last.and_then(|(s, _)| s.time.clone()),
                    said,
                    at,
                    finding,
                    beside: false,
                    live: true,
                };
            }
            Driver::Trace(trace) => {
                let step = trace
                    .played
                    .checked_sub(1)
                    .map(|last| &trace.followed.steps[last]);
                let said = step.map_or_else(String::new, |step| match (&step.event, &step.state) {
                    (Some(event), Some(state)) => format!("{event} → {state}"),
                    (Some(event), None) => event.clone(),
                    (None, Some(state)) => format!("in {state}"),
                    (None, None) => String::new(),
                });
                return Offer::Trace {
                    name: trace.name.clone(),
                    object: trace.object.clone(),
                    played: trace.played,
                    of: trace.followed.steps.len(),
                    line: step.map(|s| s.line + 1),
                    time: step.and_then(|s| s.time.clone()),
                    said,
                    at: names(trace.lit()),
                    finding: step
                        .and_then(|s| s.finding.as_ref())
                        .map(|f| (f.severity, f.message.clone())),
                    beside: trace.beside,
                    live: false,
                };
            }
        };
        let options = writer
            .run
            .options(m)
            .into_iter()
            .map(|t| m.option(t))
            .collect();
        let hover = writer
            .hover
            .and_then(|h| writer.run.options(m).iter().position(|&t| t == h));
        Offer::Machine {
            options,
            hover,
            at: names(writer.run.active()),
            steps: writer.steps,
            ended: writer.run.ended(m),
            can_go_back: !writer.before.is_empty(),
            every: writer.every.clone(),
        }
    }

    /// The outline the light of `state` follows: its own shape where the
    /// picture says it, else the one the map knows.
    fn glow(&self, state: usize, spot: &Spot, view: &Viewer) -> Glow {
        Glow::shaped(
            spot,
            self.outlines.get(state).and_then(Option::as_ref),
            view,
        )
    }

    pub(super) fn levels(&self, now: Instant) -> Vec<f32> {
        self.lights.iter().map(|l| level(l, now)).collect()
    }

    /// The notes that come through the veil, by their index in
    /// [`Self::notes`], and how far, by the `levels` of the states: a note
    /// on a state as far as the state or one inside it is lit.
    pub(super) fn note_levels(&self, levels: &[f32]) -> Vec<(usize, f32)> {
        let m = &self.machine;
        self.notes
            .iter()
            .enumerate()
            .filter_map(|(note, &(state, _))| {
                let lit = (0..m.states.len())
                    .filter(|&s| s == state || m.ancestors(s).any(|a| a == state))
                    .map(|s| levels.get(s).copied().unwrap_or(0.0))
                    .fold(0.0, f32::max);
                (lit > 0.004).then_some((note, lit))
            })
            .collect()
    }

    /// The notes lit by the `levels` of the states ([`Self::note_levels`])
    /// on screen.
    fn lit_notes(&self, levels: &[f32], view: &Viewer) -> Vec<(Glow, f32)> {
        self.note_levels(levels)
            .into_iter()
            .map(|(note, lit)| (Glow::outlined(&self.notes[note].1, view), lit))
            .collect()
    }

    pub(super) fn draw_under(&self, frame: &mut Frame, look: &Look, view: &Viewer, now: Instant) {
        let veil = ramp(now, self.begun, VEIL_FADE);
        let paper = view.paper;
        fill_paper_band(
            frame,
            paper,
            view.scale,
            paper.y,
            paper.y + paper.height,
            with_alpha(look.veil, VEIL * veil),
        );
        // The diagram's title (and header, caption, footer) stays clear of
        // the veil (REQ-179), as timing plays keep theirs clear.
        for rect in &self.chrome {
            let on_screen = grow((view.place)(*rect), WORDS_AIR);
            if let Some(clip) = on_screen.intersection(&view.paper) {
                (view.paint)(frame, clip, 1.0);
            }
        }
        // The states the machine is in come through the veil.
        let levels = self.levels(now);
        for (state, &lit) in levels.iter().enumerate() {
            let Some(spot) = self.placed.states[state].as_ref().filter(|_| lit > 0.004) else {
                continue;
            };
            let glow = self.glow(state, spot, view);
            if let Some(clip) = glow.bounds().intersection(&view.paper) {
                (view.paint)(frame, clip, lit);
            }
        }
        // So do the notes on them, and on the states around them.
        for (glow, lit) in self.lit_notes(&levels, view) {
            if let Some(clip) = glow.bounds().intersection(&view.paper) {
                (view.paint)(frame, clip, lit);
            }
        }
        // So do the words of what can happen next: they are read now.
        let offered = self.offered_words(now);
        if offered > 0.004
            && let Driver::Writer(writer) = &self.driver
        {
            for way in writer.run.options(&self.machine) {
                for words in &self.placed.words[way] {
                    let on_screen = grow((view.place)(*words), WORDS_AIR);
                    if let Some(clip) = on_screen.intersection(&view.paper) {
                        (view.paint)(frame, clip, offered);
                    }
                }
            }
        }
    }

    /// How far the words of the transitions offered have come through the
    /// veil: once the steps scheduled are done, as fast as a state lights.
    fn offered_words(&self, now: Instant) -> f32 {
        if now < self.free_at {
            return 0.0;
        }
        ramp(now, self.free_at, LIGHT_FADE)
    }

    pub(super) fn draw_over(&self, frame: &mut Frame, look: &Look, view: &Viewer, now: Instant) {
        let m = &self.machine;
        let levels = self.levels(now);
        // What the clips of the states let through beyond their outlines
        // goes back under the veil: in this layer, as iced draws the
        // pictures of the one below over its shapes.
        let veil = ramp(now, self.begun, VEIL_FADE);
        for (state, &lit) in levels.iter().enumerate() {
            if let Some(spot) = self.placed.states[state].as_ref().filter(|_| lit > 0.004) {
                let glow = self.glow(state, spot, view);
                if glow.bounds().intersects(&view.paper) {
                    glow.mask(frame, with_alpha(look.veil, VEIL * veil * lit));
                }
            }
        }
        for (glow, lit) in self.lit_notes(&levels, view) {
            if glow.bounds().intersects(&view.paper) {
                glow.mask(frame, with_alpha(look.veil, VEIL * veil * lit));
            }
        }
        // States around them get a quiet frame.
        for (state, placed) in self.placed.states.iter().enumerate().take(m.states.len()) {
            if !m.is_composite(state) {
                continue;
            }
            let inside = (0..m.states.len())
                .filter(|&s| m.ancestors(s).any(|a| a == state))
                .map(|s| levels[s])
                .fold(0.0, f32::max);
            if let Some(spot) = placed.as_ref().filter(|_| inside > 0.004) {
                let r = (view.place)(spot.rect);
                let radius = spot.radius * zoom(spot, view);
                frame.stroke(
                    &rounded(grow(r, 2.0), radius + 2.0),
                    Stroke::default()
                        .with_color(with_alpha(look.accent, 0.55 * inside))
                        .with_width(1.5),
                );
            }
        }
        // Where the writer's pointer rests: the way an option goes.
        let hover = match &self.driver {
            Driver::Writer(writer) => writer.hover,
            Driver::Trace(_) | Driver::Live(_) => None,
        };
        if let Some(points) = hover.and_then(|t| self.placed.routes[t].as_ref()) {
            let path = polyline(points.iter().map(|&p| view.point(p)));
            frame.stroke(
                &path,
                Stroke {
                    line_dash: iced::widget::canvas::LineDash {
                        segments: &[7.0, 6.0],
                        offset: 0,
                    },
                    ..soft(look.accent, 2.5, 0.85)
                },
            );
        }
        for (state, &lit) in levels.iter().enumerate() {
            if let Some(spot) = self.placed.states[state].as_ref().filter(|_| lit > 0.004) {
                self.glow(state, spot, view).draw(frame, look.accent, lit);
            }
        }
        // A line it could not follow: where it is flashes twice; the
        // whole paper's edge where nothing is known of that.
        let flash = self
            .flashes
            .iter()
            .filter(|&&at| now >= at)
            .map(|&at| flashed(fraction(now - at, FLASH)))
            .fold(0.0, f32::max);
        if flash > 0.004 {
            let mut drawn = false;
            for (state, &lit) in levels.iter().enumerate() {
                if let Some(spot) = self.placed.states[state].as_ref().filter(|_| lit > 0.004) {
                    self.glow(state, spot, view)
                        .draw(frame, look.wrong, flash * lit);
                    drawn = true;
                }
            }
            if !drawn {
                frame.stroke(
                    &rounded(grow(view.paper, -3.0), 8.0),
                    soft(look.wrong, 3.0, flash),
                );
            }
        }
        // In a trace followed live, where an object deviated flashes.
        for (at, states) in self.marks.iter().filter(|(at, _)| now >= *at) {
            let flash = flashed(fraction(now - *at, FLASH));
            for &state in states {
                if let Some(spot) = self.placed.states.get(state).and_then(Option::as_ref) {
                    self.glow(state, spot, view).draw(frame, look.wrong, flash);
                }
            }
        }
        for travel in &self.shown {
            self.draw_travel(frame, look, view, travel, now);
        }
        // Who stands where, in a trace followed live.
        if let Driver::Live(live) = &self.driver {
            for (state, names) in live.standing() {
                if let Some(spot) = &self.placed.states[state] {
                    pills(frame, look, (view.place)(spot.rect), &names);
                }
            }
        }
    }

    pub(super) fn draw_travel(
        &self,
        frame: &mut Frame,
        look: &Look,
        view: &Viewer,
        t: &Travel,
        now: Instant,
    ) {
        if now < t.start {
            return;
        }
        let arrived = t.start + t.took;
        if let Some(route) = &t.route {
            let screen: Vec<Point> = route.iter().map(|&p| view.point(p)).collect();
            let since = now.saturating_duration_since(t.start);
            let light = appearance(since, t.took, true, 1.0, MACHINE);
            draw_run(frame, &screen, look.accent, look.light, light);
        }
        // A ripple spreads from each state it arrives in.
        if now >= arrived && now < arrived + RIPPLE {
            let k = ease_out(fraction(now - arrived, RIPPLE));
            for &state in &t.entered {
                if let Some(spot) = &self.placed.states[state] {
                    self.glow(state, spot, view).ripple(frame, look.accent, k);
                }
            }
        }
    }
}

/// How bright a flash is at `k` of its time: two pulses, the second
/// softer.
fn flashed(k: f32) -> f32 {
    if k >= 1.0 {
        return 0.0;
    }
    let pulse = (k * 2.0 * std::f32::consts::PI).sin().powi(2);
    pulse * (1.0 - 0.45 * k)
}
