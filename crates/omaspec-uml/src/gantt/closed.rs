//! Closed weekdays, closed/re-opened calendar dates and working-day
//! duration advancement for Gantt charts.

#![allow(dead_code)]

use std::collections::HashMap;

use super::date;
use crate::Declined;

/// A day reference before `origin` is fixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    Day(i64),
    Date(i64),
}

impl When {
    pub fn resolve(self, origin: Option<i64>, line: usize) -> Result<i64, Declined> {
        match self {
            When::Day(d) => Ok(d),
            When::Date(date) => {
                let origin = origin.ok_or_else(|| {
                    Declined::at(
                        line,
                        "this date cannot be worked out without a project start",
                    )
                })?;
                Ok(date - origin)
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum Rule {
    Weekday {
        iso: u8,
        closed: bool,
    },
    Span {
        from: When,
        to: When,
        closed: bool,
        line: usize,
    },
}

#[derive(Debug, Default, Clone)]
pub struct Rules {
    pub items: Vec<Rule>,
    pub resource_off: Vec<(String, Rule)>,
}

impl Rules {
    pub fn earliest_date(&self) -> Option<i64> {
        let mut earliest: Option<i64> = None;
        let mut consider = |w: When| {
            if let When::Date(d) = w {
                earliest = Some(earliest.map_or(d, |got| got.min(d)));
            }
        };
        for rule in self
            .items
            .iter()
            .chain(self.resource_off.iter().map(|(_, r)| r))
        {
            if let Rule::Span { from, to, .. } = *rule {
                consider(from);
                consider(to);
            }
        }
        earliest
    }

    pub fn build(&self, origin: Option<i64>) -> Result<Calendar, Declined> {
        let mut cal = Calendar {
            origin,
            weekdays: [false; 8],
            specific: HashMap::new(),
        };
        apply_rules(&self.items, origin, &mut cal.weekdays, &mut cal.specific)?;
        Ok(cal)
    }

    pub fn build_resource_off(
        &self,
        origin: Option<i64>,
        low: i64,
        high: i64,
    ) -> Result<Vec<(String, Vec<i64>)>, Declined> {
        let mut names: Vec<String> = Vec::new();
        for (name, _) in &self.resource_off {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        let base = origin.unwrap_or(0);
        let mut out = Vec::new();
        for name in names {
            let own: Vec<Rule> = self
                .resource_off
                .iter()
                .filter(|(n, _)| *n == name)
                .map(|(_, r)| r.clone())
                .collect();
            let mut weekdays = [false; 8];
            let mut specific = HashMap::new();
            apply_rules(&own, origin, &mut weekdays, &mut specific)?;
            let sub = Calendar {
                origin,
                weekdays,
                specific,
            };
            let mut days = Vec::new();
            let mut d = low;
            while d < high {
                if sub.is_closed(d) {
                    days.push(base.saturating_add(d));
                }
                d += 1;
            }
            out.push((name, days));
        }
        Ok(out)
    }
}

fn apply_rules(
    rules: &[Rule],
    origin: Option<i64>,
    weekdays: &mut [bool; 8],
    specific: &mut HashMap<i64, bool>,
) -> Result<(), Declined> {
    let base = origin.unwrap_or(0);
    for rule in rules {
        match *rule {
            Rule::Weekday { iso, closed } => {
                if (1..=7).contains(&iso) {
                    weekdays[usize::from(iso)] = closed;
                }
            }
            Rule::Span {
                from,
                to,
                closed,
                line,
            } => {
                let a = from.resolve(origin, line)?;
                let b = to.resolve(origin, line)?;
                if b < a {
                    return Err(Declined::at(line, "the end date is before the start date"));
                }
                if b.saturating_sub(a) > 20_000 {
                    return Err(Declined::at(line, "this closed date range is too wide"));
                }
                for d in a..=b {
                    specific.insert(base.saturating_add(d), closed);
                }
            }
        }
    }
    Ok(())
}

/// Resolved working-day calendar for a Gantt chart.
pub struct Calendar {
    origin: Option<i64>,
    weekdays: [bool; 8],
    specific: HashMap<i64, bool>,
}

/// Maximum search steps when skipping closed days.
const MAX_SKIP: i64 = 10_000;

impl Calendar {
    pub fn has_closures(&self) -> bool {
        self.weekdays.iter().any(|&c| c) || self.specific.values().any(|&c| c)
    }

    pub fn is_closed(&self, day: i64) -> bool {
        let base = self.origin.unwrap_or(0);
        let abs = base.saturating_add(day);
        if let Some(&closed) = self.specific.get(&abs) {
            return closed;
        }
        let iso = match self.origin {
            Some(orig) => date::iso_weekday(orig.saturating_add(day)),
            None => (day.rem_euclid(7) as u8) + 1,
        };
        self.weekdays[usize::from(iso)]
    }

    pub fn next_open(&self, mut day: i64, line: usize) -> Result<i64, Declined> {
        for _ in 0..MAX_SKIP {
            if !self.is_closed(day) {
                return Ok(day);
            }
            day = day
                .checked_add(1)
                .ok_or_else(|| Declined::at(line, "this duration is too long"))?;
        }
        Err(Declined::at(line, "every day of the calendar is closed"))
    }

    pub fn prev_open(&self, mut day: i64, line: usize) -> Result<i64, Declined> {
        for _ in 0..MAX_SKIP {
            if !self.is_closed(day) {
                return Ok(day);
            }
            day = day
                .checked_sub(1)
                .ok_or_else(|| Declined::at(line, "this duration is too long"))?;
        }
        Err(Declined::at(line, "every day of the calendar is closed"))
    }

    /// Schedules `working_days` forward from `raw_start`, skipping closed days.
    /// Returns `(start, exclusive_end)`.
    pub fn advance(
        &self,
        raw_start: i64,
        working_days: i64,
        line: usize,
    ) -> Result<(i64, i64), Declined> {
        let start = self.next_open(raw_start, line)?;
        if working_days <= 0 {
            return Ok((start, start));
        }
        let mut remaining = working_days;
        let mut cur = start;
        for _ in 0..MAX_SKIP.max(working_days.saturating_mul(8).min(50_000)) {
            if !self.is_closed(cur) {
                remaining -= 1;
                if remaining == 0 {
                    let end = cur
                        .checked_add(1)
                        .ok_or_else(|| Declined::at(line, "this duration is too long"))?;
                    return Ok((start, end));
                }
            }
            cur = cur
                .checked_add(1)
                .ok_or_else(|| Declined::at(line, "this duration is too long"))?;
        }
        Err(Declined::at(line, "every day of the calendar is closed"))
    }

    /// Schedules `working_days` backward ending on `raw_inclusive_end`.
    /// Returns `(start, exclusive_end)`.
    pub fn retreat(
        &self,
        raw_inclusive_end: i64,
        working_days: i64,
        line: usize,
    ) -> Result<(i64, i64), Declined> {
        let last = self.prev_open(raw_inclusive_end, line)?;
        let end = last
            .checked_add(1)
            .ok_or_else(|| Declined::at(line, "this duration is too long"))?;
        if working_days <= 0 {
            return Ok((end, end));
        }
        let mut remaining = working_days;
        let mut cur = last;
        for _ in 0..MAX_SKIP.max(working_days.saturating_mul(8).min(50_000)) {
            if !self.is_closed(cur) {
                remaining -= 1;
                if remaining == 0 {
                    return Ok((cur, end));
                }
            }
            cur = cur
                .checked_sub(1)
                .ok_or_else(|| Declined::at(line, "this duration is too long"))?;
        }
        Err(Declined::at(line, "every day of the calendar is closed"))
    }

    /// Sorted absolute day numbers (`origin.unwrap_or(0) + day`) of closed days in `low..high`.
    pub fn closed_in(&self, low: i64, high: i64) -> Vec<i64> {
        if !self.has_closures() || high <= low {
            return Vec::new();
        }
        let base = self.origin.unwrap_or(0);
        let mut out = Vec::new();
        let mut day = low;
        while day < high {
            if self.is_closed(day) {
                out.push(base.saturating_add(day));
            }
            day = match day.checked_add(1) {
                Some(next) => next,
                None => break,
            };
        }
        out
    }
}
