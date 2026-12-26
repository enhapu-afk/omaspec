//! From the body's lines to a [`Diagram`]. Dates are resolved before the
//! chart is returned, so the drawer only places bars.

use super::closed::{Calendar, Rule as ClosedRule, Rules as ClosedRules, When};
use super::date::{self, DateOrder};
use super::{Bar, Diagram, LabelColumn, Language, Marks, Resource, Row, Scale};
use crate::Declined;
use crate::color::{self, Color};
use crate::common::{Frame, Text, keyword, snippet, take_link};
use crate::source::{Line, starts_with_ci};
use crate::svg::Align;

pub fn parse(lines: &[Line]) -> Result<Diagram, Declined> {
    let mut builder = Builder::empty();
    let mut at = 0;
    while at < lines.len() {
        if let Some(next) = builder.frame.line(lines, at)? {
            at = next;
            continue;
        }
        if let Some(next) = builder.try_note(lines, at)? {
            at = next;
            continue;
        }
        builder.statement(lines[at].text, lines[at].no)?;
        at += 1;
    }
    builder.finish()
}

struct Builder {
    tasks: Vec<Task>,
    events: Vec<Event>,
    last_task: Option<usize>,
    project: Option<i64>,
    zoom: f32,
    zoom_set: bool,
    scale: Option<Scale>,
    /// The line of `printscale`.
    scale_line: usize,
    date_order: DateOrder,
    rules: ClosedRules,
    language: Language,
    hide_footbox: bool,
    hide_resource_names: bool,
    hide_resource_footbox: bool,
    print_between: Option<(When, When, usize)>,
    week_numbering: Option<i64>,
    label_column: LabelColumn,
    label_align: Align,
    frame: Frame,
}

impl Builder {
    fn empty() -> Self {
        Self {
            tasks: Vec::new(),
            events: Vec::new(),
            last_task: None,
            project: None,
            zoom: 1.0,
            zoom_set: false,
            scale: None,
            scale_line: 0,
            date_order: DateOrder::default(),
            rules: ClosedRules::default(),
            language: Language::default(),
            hide_footbox: false,
            hide_resource_names: false,
            hide_resource_footbox: false,
            print_between: None,
            week_numbering: None,
            label_column: LabelColumn::default(),
            label_align: Align::Left,
            frame: Frame::styled(super::skin::STYLE),
        }
    }

    fn try_note(&mut self, lines: &[Line], at: usize) -> Result<Option<usize>, Declined> {
        let Line { no, text, .. } = lines[at];
        let Some(rest) = keyword(text, "note") else {
            return Ok(None);
        };
        let rest = keyword(rest, "bottom")
            .or_else(|| keyword(rest, "top"))
            .unwrap_or(rest);
        let Some(target) = self.last_task else {
            return Err(fail(no, "a note needs a task before it"));
        };
        if let Some(after_colon) = rest.strip_prefix(':') {
            self.tasks[target].note = Some(Text {
                value: after_colon.trim().to_owned(),
                line: no,
                col: None,
            });
            return Ok(Some(at + 1));
        }
        if !rest.is_empty() {
            return Err(fail(
                no,
                format!("`{}` is not supported yet", snippet(text)),
            ));
        }
        let mut body = Vec::new();
        for (offset, line) in lines[at + 1..].iter().enumerate() {
            let trimmed = line.text.trim();
            if trimmed.eq_ignore_ascii_case("end note") || trimmed.eq_ignore_ascii_case("endnote") {
                self.tasks[target].note = Some(Text {
                    value: body.join("\n"),
                    line: no,
                    col: None,
                });
                return Ok(Some(at + 1 + offset + 1));
            }
            body.push(line.text);
        }
        Err(fail(no, "note has no `end note`"))
    }

    fn statement(&mut self, text: &str, no: usize) -> Result<(), Declined> {
        // A section's title is text: `-- Closed beta --` closes no days.
        if let Some(title) = section(text) {
            self.events.push(Event::Section {
                text: title,
                line: no,
            });
            return Ok(());
        }
        if let Some(rest) = keyword(text, "language") {
            let (code, tail) = split_word(rest);
            if !tail.is_empty() {
                return Err(fail(
                    no,
                    format!("`{}` is not supported yet", snippet(tail)),
                ));
            }
            self.language = Language::parse(code)
                .ok_or_else(|| fail(no, format!("language `{code}` is not supported yet")))?;
            return Ok(());
        }
        if let Some(rest) = keyword(text, "dateformat") {
            let fmt = rest.trim().trim_matches('"');
            self.date_order = DateOrder::from_format(fmt)
                .ok_or_else(|| fail(no, format!("dateformat `{fmt}` is not supported yet")))?;
            return Ok(());
        }
        if let Some(rest) = keyword(text, "hide") {
            return self.hide_directive(rest, no);
        }
        if let Some(rest) = keyword(text, "label") {
            return self.label_directive(rest, no);
        }
        if let Some(rest) = keyword(text, "weeks") {
            return self.weeks_numbering(rest, no);
        }
        if let Some(rest) = keyword(text, "print") {
            return self.print_between(rest, no);
        }
        if let Some(rest) = keyword(text, "project") {
            return self.project_starts(rest, no);
        }
        if let Some(rest) = keyword(text, "printscale")
            .or_else(|| keyword(text, "projectscale"))
            .or_else(|| keyword(text, "ganttscale"))
        {
            return self.print_scale(rest, no);
        }
        if let Some(rest) = keyword(text, "zoom") {
            return self.zoom(rest, no);
        }
        if text.starts_with('{') && self.try_resource_off(text, no)? {
            return Ok(());
        }
        if self.try_closed_rule(text, no)? {
            return Ok(());
        }
        banned(text, no)?;
        if let Some((from, to)) = arrow_of(text) {
            return self.arrow(&from, &to, no);
        }
        if let Some(rest) = keyword(text, "then") {
            let prev = self
                .last_task
                .map(|i| self.tasks[i].key.clone())
                .ok_or_else(|| fail(no, "`then` needs a task before it"))?;
            return self.tasks_then_from(rest, no, Some(prev));
        }
        if text.starts_with('[') {
            return self.tasks_then_from(text, no, None);
        }
        Err(fail(
            no,
            format!("`{}` is not supported yet", snippet(text)),
        ))
    }

    fn hide_directive(&mut self, rest: &str, no: usize) -> Result<(), Declined> {
        if let Some(after) = keyword(rest, "footbox")
            && after.is_empty()
        {
            self.hide_footbox = true;
            return Ok(());
        }
        if let Some(after) = keyword(rest, "resources") {
            if let Some(tail) = keyword(after, "names")
                && tail.is_empty()
            {
                self.hide_resource_names = true;
                return Ok(());
            }
            if let Some(tail) = keyword(after, "footbox")
                && tail.is_empty()
            {
                self.hide_resource_footbox = true;
                return Ok(());
            }
        }
        Err(fail(
            no,
            format!("`hide {}` is not supported yet", snippet(rest)),
        ))
    }

    fn label_directive(&mut self, rest: &str, no: usize) -> Result<(), Declined> {
        let rest = keyword(rest, "on").ok_or_else(|| fail(no, "`label` needs `on`"))?;
        let (col, rest) = if let Some(after) = keyword(rest, "first") {
            (LabelColumn::First, after)
        } else if let Some(after) = keyword(rest, "last") {
            (LabelColumn::Last, after)
        } else {
            return Err(fail(
                no,
                format!("`label on {}` is not supported yet", snippet(rest)),
            ));
        };
        let rest = keyword(rest, "column").ok_or_else(|| fail(no, "`label on` needs `column`"))?;
        self.label_column = col;
        if rest.is_empty() {
            return Ok(());
        }
        let rest = keyword(rest, "and").unwrap_or(rest);
        let lower = rest.trim().to_ascii_lowercase();
        self.label_align = match lower.as_str() {
            "left-aligned" | "left aligned" | "left" => Align::Left,
            "right-aligned" | "right aligned" | "right" => Align::Right,
            "center-aligned" | "center aligned" | "center" => Align::Center,
            _ => {
                return Err(fail(
                    no,
                    format!("`{}` is not supported yet", snippet(rest)),
                ));
            }
        };
        Ok(())
    }

    fn weeks_numbering(&mut self, rest: &str, no: usize) -> Result<(), Declined> {
        let rest = keyword(rest, "are")
            .and_then(|r| keyword(r, "numbered"))
            .and_then(|r| keyword(r, "from"))
            .ok_or_else(|| {
                fail(
                    no,
                    format!("`weeks {}` is not supported yet", snippet(rest)),
                )
            })?;
        let (n, tail) = leading_int(rest, no)?;
        if !tail.is_empty() {
            return Err(fail(
                no,
                format!("`{}` is not supported yet", snippet(tail)),
            ));
        }
        self.week_numbering = Some(n);
        Ok(())
    }

    fn print_between(&mut self, rest: &str, no: usize) -> Result<(), Declined> {
        let rest = keyword(rest, "between").ok_or_else(|| {
            fail(
                no,
                format!("`print {}` is not supported yet", snippet(rest)),
            )
        })?;
        let (start, rest) = parse_when(rest, self.date_order, no)?;
        let rest =
            keyword(rest, "and").ok_or_else(|| fail(no, "`print between` needs `and <end>`"))?;
        let (end, tail) = parse_when(rest, self.date_order, no)?;
        if !tail.is_empty() {
            return Err(fail(
                no,
                format!("`{}` is not supported yet", snippet(tail)),
            ));
        }
        self.print_between = Some((start, end, no));
        Ok(())
    }

    fn try_resource_off(&mut self, text: &str, no: usize) -> Result<bool, Declined> {
        let Some((name, rest)) = brace_token(text) else {
            return Ok(false);
        };
        let Some(rest) = keyword(rest, "is") else {
            return Ok(false);
        };
        let Some(rest) = keyword(rest, "off")
            .or_else(|| keyword(rest, "on").and_then(|r| keyword(r, "holiday")))
        else {
            return Ok(false);
        };
        let rest = keyword(rest, "on").unwrap_or(rest);
        let rules = parse_day_targets(rest, true, self.date_order, no)?;
        for rule in rules {
            self.rules.resource_off.push((name.clone(), rule));
        }
        Ok(true)
    }

    fn try_closed_rule(&mut self, text: &str, no: usize) -> Result<bool, Declined> {
        if text.starts_with('[') {
            return Ok(false);
        }
        let lower = text.to_ascii_lowercase();
        let (lhs, closed) = if let Some(pos) = lower.rfind(" are closed")
            && lower[pos + " are closed".len()..].trim().is_empty()
        {
            (text[..pos].trim(), true)
        } else if let Some(pos) = lower.rfind(" is closed")
            && lower[pos + " is closed".len()..].trim().is_empty()
        {
            (text[..pos].trim(), true)
        } else if let Some(pos) = lower.rfind(" are open")
            && lower[pos + " are open".len()..].trim().is_empty()
        {
            (text[..pos].trim(), false)
        } else if let Some(pos) = lower.rfind(" is open")
            && lower[pos + " is open".len()..].trim().is_empty()
        {
            (text[..pos].trim(), false)
        } else {
            return Ok(false);
        };
        let rules = parse_day_targets(lhs, closed, self.date_order, no)?;
        self.rules.items.extend(rules);
        Ok(true)
    }

    fn project_starts(&mut self, rest: &str, no: usize) -> Result<(), Declined> {
        let rest = keyword(rest, "starts").ok_or_else(|| fail(no, "`project` needs `starts`"))?;
        let rest = keyword(rest, "at")
            .or_else(|| keyword(rest, "on"))
            .unwrap_or(rest);
        let (when, rest) = parse_when(rest, self.date_order, no)?;
        if !rest.is_empty() {
            return Err(fail(
                no,
                format!("`{}` is not supported yet", snippet(rest)),
            ));
        }
        if self.project.is_some() {
            return Err(fail(no, "the project already has a start"));
        }
        match when {
            When::Date(date) => self.project = Some(date),
            When::Day(_) => return Err(fail(no, "the project start needs a date")),
        }
        Ok(())
    }

    /// `printscale weekly`, `weekly with calendar date`, `weekly with week numbering from 1`, `monthly zoom 2`.
    fn print_scale(&mut self, rest: &str, no: usize) -> Result<(), Declined> {
        let (word, mut rest) = split_word(rest);
        let mut scale = match word.to_ascii_lowercase().as_str() {
            "daily" => Scale::Daily,
            "weekly" => Scale::Weekly { dates: false },
            "monthly" => Scale::Monthly,
            "quarterly" => Scale::Quarterly,
            "yearly" => Scale::Yearly,
            _ => {
                return Err(fail(
                    no,
                    "a scale is daily, weekly, monthly, quarterly or yearly",
                ));
            }
        };
        while let Some(after) = keyword(rest, "with") {
            if let Some(next) = keyword(after, "calendar").and_then(|r| keyword(r, "date")) {
                let Scale::Weekly { dates } = &mut scale else {
                    return Err(fail(no, "`with calendar date` is for a weekly scale"));
                };
                *dates = true;
                rest = next;
            } else if let Some(next) = keyword(after, "week").and_then(|r| keyword(r, "numbering"))
            {
                if !matches!(scale, Scale::Weekly { .. }) {
                    return Err(fail(no, "`with week numbering` is for a weekly scale"));
                }
                if let Some(from_rest) = keyword(next, "from") {
                    let (n, tail) = leading_int(from_rest, no)?;
                    self.week_numbering = Some(n);
                    rest = tail;
                } else {
                    self.week_numbering = Some(1);
                    rest = next;
                }
            } else {
                return Err(fail(
                    no,
                    format!("`{}` is not supported yet", snippet(rest)),
                ));
            }
        }
        if self.scale.is_some() {
            return Err(fail(no, "the scale is already set"));
        }
        self.scale = Some(scale);
        self.scale_line = no;
        match keyword(rest, "zoom") {
            Some(zoom) => self.zoom(zoom, no),
            None if rest.is_empty() => Ok(()),
            None => Err(fail(
                no,
                format!("`{}` is not supported yet", snippet(rest)),
            )),
        }
    }

    fn zoom(&mut self, rest: &str, no: usize) -> Result<(), Declined> {
        let (n, rest) = leading_int(rest, no)?;
        if !rest.is_empty() {
            return Err(fail(
                no,
                format!("`{}` is not supported yet", snippet(rest)),
            ));
        }
        if n < 1 {
            return Err(fail(no, "zoom needs a whole number from 1 up"));
        }
        if self.zoom_set {
            return Err(fail(no, "zoom is already set"));
        }
        self.zoom = n as f32;
        self.zoom_set = true;
        Ok(())
    }

    fn tasks_then_from(
        &mut self,
        text: &str,
        no: usize,
        mut previous: Option<String>,
    ) -> Result<(), Declined> {
        for part in split_then(text) {
            let key = self.one_task(part, no, previous.as_deref())?;
            previous = Some(key);
        }
        Ok(())
    }

    fn one_task(
        &mut self,
        text: &str,
        no: usize,
        previous: Option<&str>,
    ) -> Result<String, Declined> {
        let (label, mut rest) = bracket(text, no)?;
        let alias = if let Some(next) = keyword(rest, "as") {
            let (name, next) = bracket(next, no)?;
            rest = next;
            Some(name)
        } else {
            None
        };
        let index = self.touch(label, alias, no)?;
        self.last_task = Some(index);
        let follow = previous.map(str::to_owned);
        let order = self.date_order;
        let task = &mut self.tasks[index];
        clauses(task, rest, order, no)?;
        if let Some(key) = follow
            && task.start.is_none()
            && !task.milestone
        {
            task.start = Some(Anchor::After {
                key,
                edge: Edge::End,
                offset: 0,
            });
        }
        Ok(self.tasks[index].key.clone())
    }

    fn touch(
        &mut self,
        label: String,
        alias: Option<String>,
        no: usize,
    ) -> Result<usize, Declined> {
        if let Some(alias) = alias {
            if let Some(index) = self.tasks.iter().position(|task| task.key == alias) {
                return Ok(index);
            }
            return Ok(self.push_task(alias, label, no));
        }
        if let Some(index) = self.find(&label) {
            return Ok(index);
        }
        let key = label.clone();
        Ok(self.push_task(key, label, no))
    }

    fn push_task(&mut self, key: String, label: String, no: usize) -> usize {
        let index = self.tasks.len();
        self.tasks.push(Task::new(key, label, no));
        self.events.push(Event::Task(index));
        index
    }

    fn find(&self, name: &str) -> Option<usize> {
        self.tasks
            .iter()
            .position(|task| task.key == name || task.label == name)
    }

    fn arrow(&mut self, from_name: &str, to_name: &str, no: usize) -> Result<(), Declined> {
        let from = self
            .find(from_name)
            .ok_or_else(|| fail(no, format!("no task `{from_name}`")))?;
        let to = self
            .find(to_name)
            .ok_or_else(|| fail(no, format!("no task `{to_name}`")))?;
        if from == to {
            return Err(fail(no, "a task cannot follow itself"));
        }
        let pred = self.tasks[from].key.clone();
        let task = &mut self.tasks[to];
        if task.milestone {
            return Err(fail(no, "a milestone has a duration"));
        }
        let same = match &task.start {
            None => false,
            Some(Anchor::After {
                key,
                edge: Edge::End,
                offset: 0,
            }) if key == &pred => true,
            Some(_) => return Err(fail(no, "this task already has a start")),
        };
        if let Some(existing) = &task.link_from
            && existing != &pred
        {
            return Err(fail(no, "this task already has a link"));
        }
        if !same {
            task.start = Some(Anchor::After {
                key: pred.clone(),
                edge: Edge::End,
                offset: 0,
            });
        }
        push_dep(task, pred.clone(), super::LinkEdge::End, no);
        task.link_from = Some(pred);
        Ok(())
    }

    fn finish(self) -> Result<Diagram, Declined> {
        let origin = origin_of(self.project, &self.tasks, &self.rules, self.print_between);
        let cal = self.rules.build(origin)?;
        let solved = solve(&self.tasks, origin, &cal)?;
        let scale = self.scale.unwrap_or_default();
        check_span(&self.tasks, &solved, scale, origin)?;
        if origin.is_none() && !matches!(scale, Scale::Daily | Scale::Weekly { .. }) {
            return Err(Declined::refused(
                self.scale_line,
                "months, quarters and years need the chart's dates: \
                 `Project starts 2026-01-05`, or a task's date",
            ));
        }
        let print_between = match self.print_between {
            Some((a, b, line)) => {
                let start = a.resolve(origin, line)?;
                let end_incl = b.resolve(origin, line)?;
                if end_incl < start {
                    return Err(fail(line, "the end date is before the start date"));
                }
                let end_excl = end_incl
                    .checked_add(1)
                    .ok_or_else(|| fail(line, "this duration is too long"))?;
                Some((start, end_excl))
            }
            None => None,
        };
        let mut low = solved.iter().map(|s| s.start).fold(0, i64::min);
        let mut high = solved.iter().map(|s| s.end).fold(1, i64::max);
        if let Some((a, b)) = print_between {
            low = low.min(a);
            high = high.max(b);
        }
        let closed_days = cal.closed_in(low, high);
        let resource_off = self.rules.build_resource_off(origin, low, high)?;
        let mut rows = Vec::new();
        for event in self.events {
            match event {
                Event::Section { text, line } => rows.push(Row::Section { text, line }),
                Event::Task(index) => {
                    let task = &self.tasks[index];
                    let place = &solved[index];
                    rows.push(Row::Bar(Bar {
                        key: task.key.clone(),
                        written: true,
                        label: task.label.clone(),
                        line: task.line,
                        start: place.start,
                        end: place.end,
                        shown_end: place.end,
                        milestone: task.milestone,
                        color: task.color,
                        border: task.border,
                        done: task.done,
                        marks: Marks::default(),
                        link_from: task.link_from.clone(),
                        deps: task.deps.clone(),
                        link: task.link.clone(),
                        resources: task.resources.clone(),
                        same_row_as: task.same_row_as.clone(),
                        note: task.note.clone(),
                    }));
                }
            }
        }
        let calendar = origin.is_some() && scale == Scale::Daily;
        let show_footbox = calendar && !self.hide_footbox;
        Ok(Diagram {
            rows,
            origin,
            closed: closed_days,
            zoom: self.zoom,
            scale,
            axis: super::Axis::default(),
            verts: Vec::new(),
            calendar,
            show_table: origin.is_some(),
            show_footbox,
            language: self.language,
            print_between,
            week_numbering: self.week_numbering,
            label_column: self.label_column,
            label_align: self.label_align,
            hide_resource_names: self.hide_resource_names,
            hide_resource_footbox: self.hide_resource_footbox,
            resource_off,
            frame: self.frame,
        })
    }
}

/// `Frame::line` wants a slice. A one-line slice keeps the source line
/// number, which lives on [`Line`], not on the slice index.
fn banned(text: &str, no: usize) -> Result<(), Declined> {
    let outside = outside_brackets(text).to_ascii_lowercase();
    if !text.starts_with('[') && (outside.contains("are colored") || outside.contains("is colored"))
    {
        return Err(fail(no, "colored days are not supported yet"));
    }
    Ok(())
}

fn outside_brackets(text: &str) -> String {
    let mut out = String::new();
    let mut depth: usize = 0;
    for c in text.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

fn section(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() < 4 || !text.starts_with("--") || !text.ends_with("--") {
        return None;
    }
    let inner = text.trim_matches('-').trim();
    (!inner.is_empty()).then(|| inner.to_owned())
}

struct Task {
    key: String,
    label: String,
    line: usize,
    start: Option<Anchor>,
    /// Inclusive last day, as written with `ends`.
    end: Option<Anchor>,
    duration: Option<i64>,
    happens: Vec<Anchor>,
    milestone: bool,
    color: Option<Color>,
    border: Option<Color>,
    done: Option<f32>,
    link_from: Option<String>,
    deps: Vec<super::Dep>,
    /// `links to [[url]]`.
    link: Option<crate::text::Link>,
    /// `on {Alice:50%} {Bob}`.
    resources: Vec<Resource>,
    /// `displays on same row as [Target]`.
    same_row_as: Option<String>,
    /// `note bottom ... end note`.
    note: Option<Text>,
}

impl Task {
    fn new(key: String, label: String, line: usize) -> Self {
        Self {
            key,
            label,
            line,
            start: None,
            end: None,
            duration: None,
            happens: Vec::new(),
            milestone: false,
            color: None,
            border: None,
            done: None,
            link_from: None,
            deps: Vec::new(),
            link: None,
            resources: Vec::new(),
            same_row_as: None,
            note: None,
        }
    }
}

enum Event {
    Section { text: String, line: usize },
    Task(usize),
}

enum Edge {
    Start,
    End,
}

enum Anchor {
    Fixed(When),
    After {
        key: String,
        edge: Edge,
        offset: i64,
    },
}

fn clauses(task: &mut Task, mut rest: &str, order: DateOrder, no: usize) -> Result<(), Declined> {
    while !rest.is_empty() {
        let before = rest.len();
        rest = if let Some(next) = keyword(rest, "and") {
            next
        } else if let Some(next) = keyword(rest, "requires").or_else(|| keyword(rest, "lasts")) {
            let (days, next) = duration(next, no)?;
            set_duration(task, days, no)?;
            next
        } else if let Some(next) = keyword(rest, "starts") {
            let (anchor, next) = when_anchor(next, order, no)?;
            set_start(task, anchor, no)?;
            next
        } else if let Some(next) = keyword(rest, "ends") {
            let (anchor, next) = end_anchor(next, order, no)?;
            set_end(task, anchor, no)?;
            next
        } else if let Some(next) = keyword(rest, "happens") {
            let (anchor, next) = when_anchor(next, order, no)?;
            push_happens(task, anchor, no)?;
            next
        } else if let Some(next) = keyword(rest, "on") {
            let (resources, next) = parse_resources(next, no)?;
            task.resources.extend(resources);
            next
        } else if let Some(next) = keyword(rest, "displays") {
            let next = keyword(next, "on")
                .and_then(|r| keyword(r, "same"))
                .and_then(|r| keyword(r, "row"))
                .and_then(|r| keyword(r, "as"))
                .ok_or_else(|| fail(no, "`displays` needs `on same row as [Task]`"))?;
            let (target, next) = bracket(next, no)?;
            task.same_row_as = Some(target);
            next
        } else if let Some(next) = keyword(rest, "is") {
            is_clause(task, next, no)?
        } else if let Some(next) = keyword(rest, "links") {
            let next = keyword(next, "to").ok_or_else(|| fail(no, "`links` needs `to`"))?;
            if !next.starts_with("[[") {
                return Err(fail(no, "`links to` needs a link: `[[url]]`"));
            }
            if task.link.is_some() {
                return Err(fail(no, "the link is already set"));
            }
            let end = next
                .find("]]")
                .ok_or_else(|| fail(no, "a link has no `]]`"))?;
            task.link = take_link(&next[..end + 2], no)?.1;
            next[end + 2..].trim_start()
        } else {
            return Err(fail(
                no,
                format!("`{}` is not supported yet", snippet(rest)),
            ));
        };
        if rest.len() >= before {
            return Err(fail(
                no,
                format!("`{}` is not supported yet", snippet(rest)),
            ));
        }
    }
    Ok(())
}

fn set_duration(task: &mut Task, days: i64, no: usize) -> Result<(), Declined> {
    if task.milestone {
        return Err(fail(no, "a milestone has a duration"));
    }
    if task.duration.is_some() {
        return Err(fail(no, "the duration is already set"));
    }
    task.duration = Some(days);
    Ok(())
}

fn push_dep(task: &mut Task, from: String, edge: super::LinkEdge, line: usize) {
    if !task.deps.iter().any(|d| d.from == from && d.edge == edge) {
        task.deps.push(super::Dep { from, edge, line });
    }
}

fn set_start(task: &mut Task, anchor: Anchor, no: usize) -> Result<(), Declined> {
    if task.milestone {
        return Err(fail(no, "a milestone has a duration"));
    }
    if task.start.is_some() {
        return Err(fail(no, "this task already has a start"));
    }
    if let Anchor::After { key, edge, .. } = &anchor {
        let link_edge = match edge {
            Edge::Start => super::LinkEdge::Start,
            Edge::End => super::LinkEdge::End,
        };
        push_dep(task, key.clone(), link_edge, no);
    }
    task.start = Some(anchor);
    Ok(())
}

fn set_end(task: &mut Task, anchor: Anchor, no: usize) -> Result<(), Declined> {
    if task.milestone {
        return Err(fail(no, "a milestone has a duration"));
    }
    if task.end.is_some() {
        return Err(fail(no, "the end is already set"));
    }
    task.end = Some(anchor);
    Ok(())
}

fn push_happens(task: &mut Task, anchor: Anchor, no: usize) -> Result<(), Declined> {
    if task.duration.is_some() || task.start.is_some() || task.end.is_some() {
        return Err(fail(no, "a milestone has a duration"));
    }
    if let Anchor::After { key, edge, .. } = &anchor {
        let link_edge = match edge {
            Edge::Start => super::LinkEdge::Start,
            Edge::End => super::LinkEdge::End,
        };
        push_dep(task, key.clone(), link_edge, no);
    }
    task.milestone = true;
    task.happens.push(anchor);
    Ok(())
}

fn is_clause<'a>(task: &mut Task, rest: &'a str, no: usize) -> Result<&'a str, Declined> {
    if let Some(rest) = keyword(rest, "colored") {
        let rest = keyword(rest, "in").ok_or_else(|| fail(no, "`colored` needs `in`"))?;
        let (token, rest) = split_word(rest);
        if token.is_empty() {
            return Err(fail(no, "a color is missing"));
        }
        // `Fuchsia/FireBrick`: the bar's fill, then its border, as
        // PlantUML draws them; no gradient, and no other mark between.
        if token.contains(['|', '-', '\\']) {
            return Err(fail(
                no,
                format!("`{token}`: a bar takes its fill and its border as `Fill/Line`"),
            ));
        }
        let (fill, line) = match token.split_once('/') {
            Some((fill, line)) => (fill, Some(line)),
            None => (token, None),
        };
        let solid = |value: &str| {
            color::parse(value)
                .map_err(|reason| fail(no, reason))?
                .ok_or_else(|| fail(no, "a color must not be transparent"))
        };
        let color = solid(fill)?;
        let border = line.map(solid).transpose()?;
        if task.color.is_some() {
            return Err(fail(no, "the color is already set"));
        }
        task.color = Some(color);
        task.border = border;
        return Ok(rest);
    }
    let (token, after) = split_word(rest);
    if let Some(number) = token.strip_suffix('%') {
        if number.contains('.') || number.is_empty() {
            return Err(fail(no, "only whole numbers are supported yet"));
        }
        let percent: f32 = number
            .parse()
            .map_err(|_| fail(no, "only whole numbers are supported yet"))?;
        if !(0.0..=100.0).contains(&percent) {
            return Err(fail(no, "completion has to be from 0% to 100%"));
        }
        let after = keyword(after, "completed")
            .or_else(|| keyword(after, "complete"))
            .ok_or_else(|| fail(no, "completion needs `complete`"))?;
        if task.done.is_some() {
            return Err(fail(no, "completion is already set"));
        }
        task.done = Some(percent / 100.0);
        return Ok(after);
    }
    Err(fail(
        no,
        format!("`{}` is not supported yet", snippet(rest)),
    ))
}

fn when_anchor(rest: &str, order: DateOrder, no: usize) -> Result<(Anchor, &str), Declined> {
    let rest = keyword(rest, "at")
        .or_else(|| keyword(rest, "on"))
        .unwrap_or(rest);
    if rest.starts_with('[') {
        return task_anchor(rest, 0, no);
    }
    if let Some(after) = keyword(rest, "after")
        && after.starts_with('[')
    {
        return task_anchor(after, 0, no);
    }
    if rest.starts_with(|c: char| c.is_ascii_digit())
        && let Ok((days, after_dur)) = duration(rest, no)
        && let Some(after) = keyword(after_dur, "after")
        && after.starts_with('[')
    {
        return task_anchor(after, days, no);
    }
    let (when, rest) = parse_when(rest, order, no)?;
    Ok((Anchor::Fixed(when), rest))
}

fn end_anchor(rest: &str, order: DateOrder, no: usize) -> Result<(Anchor, &str), Declined> {
    let rest = keyword(rest, "at")
        .or_else(|| keyword(rest, "on"))
        .unwrap_or(rest);
    if rest.starts_with('[') {
        return Err(fail(no, "ending at another task is not supported yet"));
    }
    let (when, rest) = parse_when(rest, order, no)?;
    Ok((Anchor::Fixed(when), rest))
}

fn task_anchor(text: &str, offset: i64, no: usize) -> Result<(Anchor, &str), Declined> {
    let (name, rest) = bracket(text, no)?;
    let rest = rest
        .strip_prefix("'s")
        .ok_or_else(|| fail(no, "a link needs `'s start` or `'s end`"))?;
    let rest = rest.trim_start();
    let (edge, rest) = if let Some(rest) = keyword(rest, "start") {
        (Edge::Start, rest)
    } else if let Some(rest) = keyword(rest, "end") {
        (Edge::End, rest)
    } else {
        return Err(fail(no, "a link needs `'s start` or `'s end`"));
    };
    Ok((
        Anchor::After {
            key: name,
            edge,
            offset,
        },
        rest,
    ))
}

fn brace_token(text: &str) -> Option<(String, &str)> {
    let rest = text.trim_start().strip_prefix('{')?;
    let end = rest.find('}')?;
    let inner = rest[..end].trim();
    if inner.is_empty() {
        return None;
    }
    Some((inner.to_owned(), rest[end + 1..].trim_start()))
}

fn parse_resources(mut rest: &str, no: usize) -> Result<(Vec<Resource>, &str), Declined> {
    let mut out = Vec::new();
    while let Some((raw, after)) = brace_token(rest) {
        let (name, share, explicit) = match raw.split_once(':') {
            Some((name, pct)) => {
                let pct = pct.trim().strip_suffix('%').ok_or_else(|| {
                    fail(
                        no,
                        format!("resource `{raw}` needs a percentage like `50%`"),
                    )
                })?;
                let value: f32 = pct.trim().parse().map_err(|_| {
                    fail(no, format!("resource `{raw}` needs a numeric percentage"))
                })?;
                if !value.is_finite() || value <= 0.0 || value > 100.0 {
                    return Err(fail(no, "resource allocation has to be from 1% to 100%"));
                }
                (name.trim().to_owned(), value, true)
            }
            None => (raw, 100.0, false),
        };
        if name.is_empty() {
            return Err(fail(no, "a resource needs a name"));
        }
        out.push(Resource {
            name,
            share,
            explicit,
        });
        rest = after;
    }
    if out.is_empty() {
        return Err(fail(no, "`on` needs a resource like `{Alice}`"));
    }
    Ok((out, rest))
}

fn parse_day_targets(
    text: &str,
    closed: bool,
    order: DateOrder,
    no: usize,
) -> Result<Vec<ClosedRule>, Declined> {
    let mut rules = Vec::new();
    let mut rest = text.trim();
    if rest.is_empty() {
        return Err(fail(no, "a day or date is missing"));
    }
    while !rest.is_empty() {
        if let Some(after) = keyword(rest, "and") {
            rest = after;
            continue;
        }
        let (word, after_word) = split_word(rest);
        let word_clean = word.trim_end_matches(',');
        if let Some(iso) = date::parse_weekday(word_clean) {
            rules.push(ClosedRule::Weekday { iso, closed });
            rest = after_word;
            continue;
        }
        let (start, after_start) = parse_when(rest, order, no)?;
        if let Some(after_to) = keyword(after_start, "to") {
            let (end, after_end) = parse_when(after_to, order, no)?;
            rules.push(ClosedRule::Span {
                from: start,
                to: end,
                closed,
                line: no,
            });
            rest = after_end;
        } else {
            rules.push(ClosedRule::Span {
                from: start,
                to: start,
                closed,
                line: no,
            });
            rest = after_start;
        }
    }
    Ok(rules)
}

fn duration(text: &str, no: usize) -> Result<(i64, &str), Declined> {
    let (mut total, mut rest) = one_span(text, no)?;
    // `and` continues a duration only when the next token is a number
    // (`1 week and 4 days`). `and is colored` stays for the clause loop.
    while let Some(next) = keyword(rest, "and") {
        if !next.starts_with(|c: char| c.is_ascii_digit()) {
            break;
        }
        let (more, next) = one_span(next, no)?;
        total = total
            .checked_add(more)
            .ok_or_else(|| fail(no, "this duration is too long"))?;
        rest = next;
    }
    Ok((total, rest))
}

fn one_span(text: &str, no: usize) -> Result<(i64, &str), Declined> {
    let (count, rest) = leading_int(text, no)?;
    // PlantUML counts a month as 30 days, whatever the calendar says.
    let (factor, rest) = if let Some(rest) = keyword(rest, "months") {
        (30, rest)
    } else if let Some(rest) = keyword(rest, "month") {
        (30, rest)
    } else if let Some(rest) = keyword(rest, "weeks") {
        (7, rest)
    } else if let Some(rest) = keyword(rest, "week") {
        (7, rest)
    } else if let Some(rest) = keyword(rest, "days") {
        (1, rest)
    } else if let Some(rest) = keyword(rest, "day") {
        (1, rest)
    } else {
        return Err(fail(no, "a duration needs days, weeks or months"));
    };
    let days = count
        .checked_mul(factor)
        .ok_or_else(|| fail(no, "this duration is too long"))?;
    Ok((days, rest))
}

fn leading_int(text: &str, no: usize) -> Result<(i64, &str), Declined> {
    let text = text.trim_start();
    if text.starts_with('-') {
        return Err(fail(no, "a negative number is not supported yet"));
    }
    let bytes = text.as_bytes();
    let mut end = 0;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end == 0 {
        return Err(fail(no, "a number is missing"));
    }
    if bytes.get(end) == Some(&b'.') {
        return Err(fail(no, "only whole numbers are supported yet"));
    }
    let value: i64 = text[..end]
        .parse()
        .map_err(|_| fail(no, "this number is too big"))?;
    Ok((value, text[end..].trim_start()))
}

fn parse_when(text: &str, order: DateOrder, no: usize) -> Result<(When, &str), Declined> {
    let text = text.trim_start();
    if let Some(rest) = strip_dplus(text) {
        let (day, rest) = leading_int(rest, no)?;
        return Ok((When::Day(day), rest));
    }
    let (token, rest) = split_word(text);
    let token_clean = token.trim_end_matches(',');
    match date::parse_numeric(token_clean, order) {
        Ok(days) => return Ok((When::Date(days), rest)),
        Err(true) => return Err(fail(no, "this date is not a real day")),
        Err(false) => {}
    }
    if looks_natural(text) {
        let (date, rest) = natural(text, no)?;
        return Ok((When::Date(date), rest));
    }
    Err(fail(no, "this date is not supported yet"))
}

fn strip_dplus(text: &str) -> Option<&str> {
    let rest = text.strip_prefix(['D', 'd'])?;
    rest.strip_prefix('+')
}

fn looks_natural(text: &str) -> bool {
    let rest = keyword(text, "the").unwrap_or(text);
    let (token, _) = split_word(rest);
    ordinal(token).is_some()
}

fn natural(text: &str, no: usize) -> Result<(i64, &str), Declined> {
    let rest = keyword(text, "the").unwrap_or(text);
    let (day_token, rest) = split_word(rest);
    let day = ordinal(day_token).ok_or_else(|| fail(no, "this date is not supported yet"))?;
    let rest = keyword(rest, "of").ok_or_else(|| fail(no, "this date is not supported yet"))?;
    let (month_word, rest) = split_word(rest);
    let month =
        month_index(month_word).ok_or_else(|| fail(no, "this date is not supported yet"))?;
    let (year_word, rest) = split_word(rest);
    let year: i32 = year_word
        .parse()
        .map_err(|_| fail(no, "this date is not supported yet"))?;
    let date =
        date::checked(year, month, day).ok_or_else(|| fail(no, "this date is not a real day"))?;
    Ok((date, rest))
}

fn ordinal(token: &str) -> Option<u32> {
    let digits = token.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let suffix = &token[digits.len()..];
    if !suffix.is_empty()
        && !matches!(
            suffix.to_ascii_lowercase().as_str(),
            "st" | "nd" | "rd" | "th"
        )
    {
        return None;
    }
    digits.parse().ok()
}

fn month_index(word: &str) -> Option<u32> {
    const MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    MONTHS
        .iter()
        .position(|name| word.eq_ignore_ascii_case(name))
        .map(|index| index as u32 + 1)
}

fn split_word(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    (&text[..end], text[end..].trim_start())
}

fn bracket(text: &str, no: usize) -> Result<(String, &str), Declined> {
    let text = text.trim_start();
    let rest = text
        .strip_prefix('[')
        .ok_or_else(|| fail(no, "a task needs `[name]`"))?;
    let mut depth = 1;
    for (index, c) in rest.char_indices() {
        if c == '[' {
            depth += 1;
        } else if c == ']' {
            depth -= 1;
            if depth == 0 {
                let name = rest[..index].trim();
                if name.is_empty() {
                    return Err(fail(no, "a task needs a name"));
                }
                return Ok((name.to_owned(), rest[index + c.len_utf8()..].trim_start()));
            }
        }
    }
    Err(fail(no, "a bracket is not closed"))
}

fn split_then(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut depth: usize = 0;
    let mut i = 0;
    while i < text.len() {
        let c = text[i..].chars().next().unwrap_or(' ');
        if c == '[' {
            depth += 1;
        } else if c == ']' {
            depth = depth.saturating_sub(1);
        } else if depth == 0 && starts_with_ci(&text[i..], " then ") {
            let part = text[start..i].trim();
            if !part.is_empty() {
                parts.push(part);
            }
            i += " then ".len();
            start = i;
            continue;
        }
        i += c.len_utf8();
    }
    let part = text[start..].trim();
    if !part.is_empty() {
        parts.push(part);
    }
    parts
}

fn split_once_outside<'a>(text: &'a str, needle: &str) -> Option<(&'a str, &'a str)> {
    let mut depth: usize = 0;
    let mut i = 0;
    while i < text.len() {
        let c = text[i..].chars().next().unwrap_or(' ');
        if c == '[' {
            depth += 1;
        } else if c == ']' {
            depth = depth.saturating_sub(1);
        } else if depth == 0 && text[i..].starts_with(needle) {
            return Some((&text[..i], &text[i + needle.len()..]));
        }
        i += c.len_utf8();
    }
    None
}

fn arrow_of(text: &str) -> Option<(String, String)> {
    let (left, right) = split_once_outside(text, "->")?;
    let (from, left_rest) = bracket(left, 0).ok()?;
    let (to, right_rest) = bracket(right, 0).ok()?;
    (left_rest.is_empty() && right_rest.is_empty()).then_some((from, to))
}

struct Solved {
    start: i64,
    end: i64,
}

fn solve(tasks: &[Task], origin: Option<i64>, cal: &Calendar) -> Result<Vec<Solved>, Declined> {
    let mut solved: Vec<Option<Solved>> = (0..tasks.len()).map(|_| None).collect();
    for _ in 0..=tasks.len() {
        let mut progress = false;
        for index in 0..tasks.len() {
            if solved[index].is_some() {
                continue;
            }
            if let Some(done) = solve_one(&tasks[index], tasks, &solved, origin, cal, index)? {
                solved[index] = Some(done);
                progress = true;
            }
        }
        if solved.iter().all(Option::is_some) {
            return Ok(solved.into_iter().flatten().collect());
        }
        if !progress {
            let index = solved.iter().position(Option::is_none).unwrap_or(0);
            return Err(fail(tasks[index].line, "the tasks depend on each other"));
        }
    }
    let index = solved.iter().position(Option::is_none).unwrap_or(0);
    Err(fail(
        tasks.get(index).map(|task| task.line).unwrap_or(0),
        "the tasks depend on each other",
    ))
}

fn solve_one(
    task: &Task,
    tasks: &[Task],
    solved: &[Option<Solved>],
    origin: Option<i64>,
    cal: &Calendar,
    index: usize,
) -> Result<Option<Solved>, Declined> {
    if task.milestone {
        if task.duration.is_some() || task.start.is_some() || task.end.is_some() {
            return Err(fail(task.line, "a milestone has a duration"));
        }
        if task.happens.is_empty() {
            return Err(fail(task.line, "a milestone needs a date"));
        }
        let mut best = None;
        for anchor in &task.happens {
            let Some(time) = anchor_time(anchor, tasks, solved, origin, cal, index, task.line)?
            else {
                return Ok(None);
            };
            best = Some(best.map_or(time, |got: i64| got.max(time)));
        }
        let time = best.ok_or_else(|| fail(task.line, "a milestone needs a date"))?;
        return Ok(Some(Solved {
            start: time,
            end: time,
        }));
    }
    let start = ready(&task.start, tasks, solved, origin, cal, index, task.line)?;
    let end = ready(&task.end, tasks, solved, origin, cal, index, task.line)?;
    if (start.is_none() && task.start.is_some()) || (end.is_none() && task.end.is_some()) {
        return Ok(None);
    }
    Ok(Some(schedule(task, start, end, cal)?))
}

/// `None` while a predecessor is still open. An absent anchor is not pending.
fn ready(
    anchor: &Option<Anchor>,
    tasks: &[Task],
    solved: &[Option<Solved>],
    origin: Option<i64>,
    cal: &Calendar,
    index: usize,
    line: usize,
) -> Result<Option<i64>, Declined> {
    match anchor {
        None => Ok(None),
        Some(anchor) => anchor_time(anchor, tasks, solved, origin, cal, index, line),
    }
}

fn anchor_time(
    anchor: &Anchor,
    tasks: &[Task],
    solved: &[Option<Solved>],
    origin: Option<i64>,
    cal: &Calendar,
    index: usize,
    line: usize,
) -> Result<Option<i64>, Declined> {
    match anchor {
        Anchor::Fixed(when) => Ok(Some(when_index(when, origin, line)?)),
        Anchor::After { key, edge, offset } => {
            let pred = tasks
                .iter()
                .position(|task| task.key == *key || task.label == *key)
                .ok_or_else(|| fail(line, format!("no task `{key}`")))?;
            if pred == index {
                return Err(fail(line, "a task cannot follow itself"));
            }
            let Some(done) = &solved[pred] else {
                return Ok(None);
            };
            let base = match edge {
                Edge::Start => done.start,
                Edge::End => done.end,
            };
            let shifted = if *offset == 0 {
                base
            } else if cal.has_closures() {
                cal.advance(base, *offset, line)?.1
            } else {
                base.checked_add(*offset)
                    .ok_or_else(|| fail(line, "this duration is too long"))?
            };
            Ok(Some(shifted))
        }
    }
}

fn when_index(when: &When, origin: Option<i64>, line: usize) -> Result<i64, Declined> {
    when.resolve(origin, line)
}

fn schedule(
    task: &Task,
    start: Option<i64>,
    inclusive: Option<i64>,
    cal: &Calendar,
) -> Result<Solved, Declined> {
    let exclusive = match inclusive {
        Some(day) => Some(
            day.checked_add(1)
                .ok_or_else(|| fail(task.line, "this duration is too long"))?,
        ),
        None => None,
    };
    let (start, end) = match (start, exclusive, task.duration) {
        (Some(start), Some(end), Some(days)) => {
            let (s, got) = if cal.has_closures() {
                cal.advance(start, days, task.line)?
            } else {
                (
                    start,
                    start
                        .checked_add(days)
                        .ok_or_else(|| fail(task.line, "this duration is too long"))?,
                )
            };
            if got != end {
                return Err(fail(
                    task.line,
                    "the start, the end and the duration disagree",
                ));
            }
            (s, end)
        }
        (Some(start), Some(end), None) => (start, end),
        (Some(start), None, Some(days)) => {
            if cal.has_closures() {
                cal.advance(start, days, task.line)?
            } else {
                (
                    start,
                    start
                        .checked_add(days)
                        .ok_or_else(|| fail(task.line, "this duration is too long"))?,
                )
            }
        }
        (None, Some(end), Some(days)) => {
            if cal.has_closures() {
                cal.retreat(end - 1, days, task.line)?
            } else {
                (
                    end.checked_sub(days)
                        .ok_or_else(|| fail(task.line, "this duration is too long"))?,
                    end,
                )
            }
        }
        (None, None, Some(days)) => {
            if cal.has_closures() {
                cal.advance(0, days, task.line)?
            } else {
                (0, days)
            }
        }
        _ => return Err(fail(task.line, "this task needs a duration")),
    };
    if end < start {
        return Err(fail(task.line, "the end is before the start"));
    }
    Ok(Solved { start, end })
}

/// The most days a chart may span on a daily scale, day 0 included: ten
/// years. The chart draws a line for every day, so a wider one takes a
/// coarser scale.
const MAX_DAYS: i64 = 3660;

/// The most PlantUML draws on any scale: a last day 20 × 365 days after the
/// first, a few days short of 20 calendar years (PlantUML 1.2026.8 refuses
/// a day more). A date typed as `D+20200701` stays a mistake.
const MAX_SPAN: i64 = 20 * 365 + 1;

/// The farthest from 1970 a day of a message is named by its date, some
/// 8,000 years: past it, the day by its number.
const DATED: i64 = 3_000_000;

/// Declines a chart wider than PlantUML draws, or than [`MAX_DAYS`] on a
/// daily scale, naming the task farthest from day 0 and the last day the
/// chart can reach: its date, when the chart has dates (`origin`, day 0).
fn check_span(
    tasks: &[Task],
    solved: &[Solved],
    scale: Scale,
    origin: Option<i64>,
) -> Result<(), Declined> {
    let low = solved.iter().map(|s| s.start).fold(0, i64::min);
    let high = solved.iter().map(|s| s.end).fold(0, i64::max);
    let span = high.saturating_sub(low);
    let far = |s: &Solved| s.start.unsigned_abs().max(s.end.unsigned_abs());
    let line = || {
        (0..solved.len())
            .max_by_key(|&index| far(&solved[index]))
            .map_or(0, |index| tasks[index].line)
    };
    // The last day a chart from its first day `low` can reach, in `days`:
    // a date where the chart has dates and the day is one of a calendar.
    let last = |days: i64| {
        let day = low.saturating_add(days - 1);
        match origin
            .and_then(|origin| origin.checked_add(day))
            .filter(|at| at.abs() <= DATED)
        {
            Some(at) => format!("its last day can be {}", date::format(at)),
            None => format!("its last day can be day {day}"),
        }
    };
    if span > MAX_SPAN {
        return Err(Declined::refused(
            line(),
            format!(
                "PlantUML draws a Gantt chart whose last day is {} days at most after its \
                 first (20 × 365, a few days short of 20 calendar years), and this task is \
                 past it: {}. A Mermaid `timeline` tells a longer history",
                MAX_SPAN - 1,
                last(MAX_SPAN)
            ),
        ));
    }
    if scale == Scale::Daily && span > MAX_DAYS {
        return Err(fail(
            line(),
            format!(
                "a chart spans at most {MAX_DAYS} days on a daily scale, and this task is \
                 past them: {}; `printscale weekly`, `monthly` or `yearly` draws a last \
                 day up to {} days after the first",
                last(MAX_DAYS),
                MAX_SPAN - 1
            ),
        ));
    }
    Ok(())
}

fn origin_of(
    project: Option<i64>,
    tasks: &[Task],
    rules: &ClosedRules,
    print_between: Option<(When, When, usize)>,
) -> Option<i64> {
    if let Some(project) = project {
        return Some(project);
    }
    let mut earliest = rules.earliest_date();
    let mut consider = |d: i64| {
        earliest = Some(earliest.map_or(d, |got: i64| got.min(d)));
    };
    if let Some((a, b, _)) = print_between {
        if let When::Date(d) = a {
            consider(d);
        }
        if let When::Date(d) = b {
            consider(d);
        }
    }
    for task in tasks {
        for anchor in task.start.iter().chain(&task.end).chain(&task.happens) {
            if let Anchor::Fixed(When::Date(date)) = anchor {
                consider(*date);
            }
        }
    }
    earliest
}

fn fail(line: usize, reason: impl Into<String>) -> Declined {
    Declined::at(line, reason)
}

#[cfg(test)]
mod tests {
    use super::date;
    use super::*;
    use crate::Diagram as Kind;
    use crate::color::Color;

    fn gantt(source: &str) -> Diagram {
        match crate::parse(source).unwrap() {
            Kind::Gantt(diagram) => diagram,
            other => panic!("not gantt: {other:?}"),
        }
    }

    fn bar(diagram: &Diagram, index: usize) -> &Bar {
        match &diagram.rows[index] {
            Row::Bar(bar) => bar,
            other => panic!("not a bar: {other:?}"),
        }
    }

    #[test]
    fn fifteen_days_from_july_end_on_the_sixteenth() {
        let diagram = gantt(
            "@startgantt\n\
             Project starts 2020-07-01\n\
             [Design] starts 2020-07-01 and requires 15 days\n\
             @endgantt\n",
        );
        let design = bar(&diagram, 0);
        assert_eq!(design.start, 0);
        assert_eq!(design.end, 15);
        let origin = diagram.origin.unwrap();
        assert_eq!(date::format(origin), "2020-07-01");
        assert_eq!(date::format(origin + design.end), "2020-07-16");
    }

    #[test]
    fn an_inclusive_end_lasts_one_day_longer() {
        let diagram = gantt(
            "@startgantt\n\
             Project starts 2020-07-01\n\
             [A] starts D+0 and ends D+14\n\
             @endgantt\n",
        );
        let task = bar(&diagram, 0);
        assert_eq!((task.start, task.end), (0, 15));
    }

    #[test]
    fn then_schedules_and_an_arrow_links() {
        let diagram = gantt(
            "@startgantt\n\
             [A] requires 4 days then [B] requires 4 days\n\
             [C] requires 4 days\n\
             [A] -> [C]\n\
             @endgantt\n",
        );
        assert_eq!((bar(&diagram, 0).start, bar(&diagram, 0).end), (0, 4));
        assert_eq!((bar(&diagram, 1).start, bar(&diagram, 1).end), (4, 8));
        assert!(bar(&diagram, 1).link_from.is_none());
        assert_eq!((bar(&diagram, 2).start, bar(&diagram, 2).end), (4, 8));
        assert_eq!(bar(&diagram, 2).link_from.as_deref(), Some("A"));
    }

    #[test]
    fn a_milestone_takes_the_latest_moment() {
        let diagram = gantt(
            "@startgantt\n\
             [A] requires 5 days\n\
             [M] happens at [A]'s start\n\
             [M] happens at [A]'s end\n\
             @endgantt\n",
        );
        let milestone = bar(&diagram, 1);
        assert!(milestone.milestone);
        assert_eq!(milestone.start, 5);
        assert_eq!(milestone.end, 5);
    }

    #[test]
    fn weeks_add_and_undated_tasks_share_day_zero() {
        let diagram = gantt(
            "@startgantt\n\
             [Week] requires 1 week\n\
             [Span] requires 1 week and 4 days\n\
             [A] requires 3 days\n\
             [B] requires 2 days\n\
             @endgantt\n",
        );
        assert_eq!(bar(&diagram, 0).end, 7);
        assert_eq!(bar(&diagram, 1).end, 11);
        assert_eq!(bar(&diagram, 2).start, 0);
        assert_eq!(bar(&diagram, 3).start, 0);
        assert!(diagram.origin.is_none());
    }

    #[test]
    fn a_written_date_is_the_origin() {
        let diagram = gantt(
            "@startgantt\n\
             Project starts the 20th of september 2017\n\
             [A] requires 1 day\n\
             [A] is 40% complete\n\
             [A] is colored in Fuchsia\n\
             @endgantt\n",
        );
        assert_eq!(date::format(diagram.origin.unwrap()), "2017-09-20");
        let task = bar(&diagram, 0);
        assert_eq!(task.color, Some(Color::hex(0xFF00FF)));
        assert_eq!(task.border, None);
        assert!((task.done.unwrap() - 0.4).abs() < 1e-5);
    }

    /// `is colored in Fill/Line` is the bar's fill and its border, as
    /// PlantUML draws them, not a gradient.
    #[test]
    fn a_second_color_is_the_bar_s_border() {
        let source =
            "@startgantt\n[A] requires 2 days\n[A] is colored in Fuchsia/FireBrick\n@endgantt\n";
        let diagram = gantt(source);
        let task = bar(&diagram, 0);
        assert_eq!(task.color, Some(Color::hex(0xFF00FF)));
        assert_eq!(task.border, Some(Color::hex(0xB22222)));
        let svg = crate::render(source).unwrap();
        assert!(svg.contains("fill=\"#FF00FF\" stroke=\"#B22222\""), "{svg}");
        let err = crate::parse(
            "@startgantt\n[A] requires 2 days\n[A] is colored in Fuchsia/nocolor\n@endgantt\n",
        )
        .unwrap_err();
        assert_eq!(err.line, Some(2), "{}", err.reason);
        for colors in ["Lavender|LightBlue", "red-blue", "red\\blue"] {
            let err = crate::parse(&format!(
                "@startgantt\n[A] requires 2 days\n[A] is colored in {colors}\n@endgantt\n"
            ))
            .unwrap_err();
            assert!(
                err.reason.contains("`Fill/Line`"),
                "{colors}: {}",
                err.reason
            );
        }
    }

    #[test]
    fn a_section_title_is_only_text() {
        let diagram = gantt(
            "@startgantt\n-- Closed beta --\n[A] requires 2 days then [B] requires 1 day\n@endgantt\n",
        );
        assert!(matches!(&diagram.rows[0], Row::Section { text, .. } if text == "Closed beta"));
        assert_eq!(bar(&diagram, 2).start, 2);
    }

    /// Ten years a day at a time, twenty on a coarser scale, as far as
    /// PlantUML draws; past that PlantUML refuses too.
    #[test]
    fn a_chart_spans_ten_years_by_day_and_7300_days_in_all() {
        let wide = |scale: &str, task: &str| {
            crate::render(&format!(
                "@startgantt\nprintscale {scale}\nProject starts 1986-01-01\n[A] requires 3 days\n{task}\n@endgantt\n"
            ))
        };
        assert!(wide("daily", "[B] requires 3600 days").is_ok());
        let err = wide("daily", "[B] requires 5000 days").unwrap_err();
        assert_eq!(err.line, Some(4));
        assert!(
            err.reason.contains("3660 days")
                && err.reason.contains("its last day can be 1996-01-08")
                && err.reason.contains("printscale weekly"),
            "{}",
            err.reason
        );
        assert!(!err.refused);
        for scale in ["weekly", "monthly", "quarterly", "yearly"] {
            assert!(wide(scale, "[B] requires 5000 days").is_ok(), "{scale}");
            // The last day 7300 days after the first, as PlantUML still
            // draws; 20 calendar years are a few days more, and PlantUML
            // refuses them: so does Omaspec, and says where the chart ends.
            assert!(
                wide(scale, "[B] starts 1986-01-01 and ends 2005-12-27").is_ok(),
                "{scale}"
            );
            for end in ["2005-12-28", "2005-12-31"] {
                let err =
                    wide(scale, &format!("[B] starts 1986-01-01 and ends {end}")).unwrap_err();
                assert!(err.refused, "{scale}");
                assert!(
                    err.reason.contains("7300 days")
                        && err.reason.contains("its last day can be 2005-12-27"),
                    "{scale}: {}",
                    err.reason
                );
            }
        }
        for task in [
            "[B] requires 200000 days",
            "[B] requires 1000000000 days",
            "[M] happens D+20200701",
            "[M] happens D+9223372036854775807",
            // Far before the first day: no date to name, and no overflow.
            "[B] ends 2020-01-10 and requires 1000000000000 days",
        ] {
            let err = wide("daily", task).unwrap_err();
            assert_eq!(err.line, Some(4), "{task}");
            assert!(err.reason.contains("7300 days"), "{}", err.reason);
            assert!(err.refused, "{task}");
        }
    }

    /// REQ-043: `zoom` widens the days and leaves the rows, the words and
    /// the height as they are, as PlantUML 1.2026.8 draws it (627, 1107
    /// and 2067 pixels wide, 166 high, at zoom 1, 2 and 4); `scale 2`
    /// makes the whole picture twice as large.
    #[test]
    fn zoom_widens_the_days_and_scale_the_whole_chart() {
        let size = |head: &str| {
            let svg = crate::render(&format!(
                "@startgantt\n{head}\nProject starts 2026-01-05\n[Design] requires 10 days\n[Build] requires 15 days\n[Build] starts at [Design]'s end\n@endgantt\n"
            ))
            .unwrap();
            let number = |name: &str| -> f32 {
                let at = svg.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
                svg[at..at + svg[at..].find('"').unwrap()].parse().unwrap()
            };
            (number("width"), number("height"))
        };
        let (one, two, four) = (size("zoom 1"), size("zoom 2"), size("zoom 4"));
        assert!(
            two.0 > one.0 * 1.5 && four.0 > two.0 * 1.5,
            "{one:?} {two:?} {four:?}"
        );
        assert_eq!((one.1, two.1, four.1), (one.1, one.1, one.1));
        let scaled = size("scale 2");
        assert!((scaled.0 - 2.0 * one.0).abs() < 1.0 && (scaled.1 - 2.0 * one.1).abs() < 1.0);
    }

    #[test]
    fn a_scale_reads_as_plantuml_writes_it() {
        let scale = |line: &str| {
            crate::parse(&format!(
                "@startgantt\n{line}\nProject starts 2026-01-05\n[A] requires 6 weeks\n@endgantt\n"
            ))
            .map(|d| match d {
                crate::Diagram::Gantt(g) => (g.scale, g.zoom),
                _ => panic!("no Gantt chart"),
            })
        };
        assert_eq!(
            scale("printscale weekly"),
            Ok((Scale::Weekly { dates: false }, 1.0))
        );
        assert_eq!(
            scale("printscale weekly with calendar date"),
            Ok((Scale::Weekly { dates: true }, 1.0))
        );
        assert_eq!(
            scale("projectscale monthly zoom 2"),
            Ok((Scale::Monthly, 2.0))
        );
        assert_eq!(scale("printscale Quarterly"), Ok((Scale::Quarterly, 1.0)));
        assert_eq!(scale("printscale yearly"), Ok((Scale::Yearly, 1.0)));
        let err = scale("printscale hourly").unwrap_err();
        assert!(err.reason.contains("daily, weekly"), "{}", err.reason);
        let err = scale("printscale monthly with calendar date").unwrap_err();
        assert!(err.reason.contains("weekly scale"), "{}", err.reason);
        // Months need dates; weeks count from day 0 without them.
        let undated = |scale: &str| {
            crate::parse(&format!(
                "@startgantt\nprintscale {scale}\n[A] requires 20 days\n@endgantt\n"
            ))
        };
        assert!(undated("weekly").is_ok());
        let err = undated("monthly").unwrap_err();
        assert!(err.refused && err.line == Some(1), "{err:?}");
    }

    /// PlantUML counts a month as 30 days.
    #[test]
    fn a_month_is_thirty_days() {
        let chart = gantt(
            "@startgantt\nProject starts 2026-01-31\n[A] requires 1 month\n[B] requires 2 months and 1 week\n[C] requires 12 months\n@endgantt\n",
        );
        let ends: Vec<i64> = chart
            .rows
            .iter()
            .filter_map(|row| match row {
                Row::Bar(bar) => Some(bar.end - bar.start),
                Row::Section { .. } => None,
            })
            .collect();
        assert_eq!(ends, [30, 67, 360]);
    }

    #[test]
    fn closed_days_skip_weekends_and_bad_date_names_line() {
        // 2020-07-03 is Friday; closing Sat/Sun makes a 3-day task finish Tue 2020-07-07 (excl. 2020-07-08).
        let chart = gantt(
            "@startgantt\nProject starts 2020-07-03\nsaturday are closed\nsunday are closed\n[A] lasts 3 days\n@endgantt\n",
        );
        let a = bar(&chart, 0);
        assert_eq!((a.start, a.end), (0, 5));
        assert!(!chart.closed.is_empty());
        let err = crate::parse("@startgantt\nProject starts 2019-02-29\n@endgantt\n").unwrap_err();
        assert_eq!(err.line, Some(1));
        assert!(err.reason.contains("real day"), "{}", err.reason);
    }
}
