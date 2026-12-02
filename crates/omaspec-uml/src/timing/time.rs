//! Dates, clock times and axis ticks for timing diagrams, with no system
//! clock and no external dependency.

/// How timestamps on the timing axis are interpreted and formatted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimeKind {
    #[default]
    Number,
    Clock {
        seconds: bool,
    },
    Date {
        slash: bool,
        with_time: bool,
    },
}

impl TimeKind {
    pub fn merge(self, next: TimeKind) -> TimeKind {
        match (self, next) {
            (TimeKind::Number, other) => other,
            (other, TimeKind::Number) => other,
            (TimeKind::Date { slash, with_time }, TimeKind::Date { with_time: wt2, .. }) => {
                TimeKind::Date {
                    slash,
                    with_time: with_time || wt2,
                }
            }
            (TimeKind::Date { slash, .. }, TimeKind::Clock { .. })
            | (TimeKind::Clock { .. }, TimeKind::Date { slash, .. }) => TimeKind::Date {
                slash,
                with_time: true,
            },
            (TimeKind::Clock { seconds: a }, TimeKind::Clock { seconds: b }) => {
                TimeKind::Clock { seconds: a || b }
            }
        }
    }
}

const DAY_SECS: f64 = 86_400.0;

const MONTHS_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

const MONTHS_FULL: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const WEEKDAYS_SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

const WEEKDAYS_FULL: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// Days since 1970-01-01 (Howard Hinnant's rata die).
pub fn days_from_civil(mut y: i32, m: u32, d: u32) -> i64 {
    y -= i32::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u32;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    i64::from(era) * 146_097 + i64::from(doe) - 719_468
}

/// `(year, month, day)` from days since 1970-01-01.
pub fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe as i32 + era as i32 * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    (y, m, d)
}

fn checked_date(y: i32, m: u32, d: u32) -> Option<i64> {
    if !(1..=12).contains(&m) || d == 0 || d > 31 {
        return None;
    }
    let n = days_from_civil(y, m, d);
    let (yy, mm, dd) = civil_from_days(n);
    (yy == y && mm == m && dd == d).then_some(n)
}

/// ISO weekday, 0 = Monday .. 6 = Sunday.
fn weekday_index(days: i64) -> usize {
    ((days.rem_euclid(7) + 3) % 7) as usize
}

/// Parses a leading date (`2020/07/04`, `2020-07-04`, optionally `T12:00:00`)
/// or clock time (`12:00:00`, `01:02`) from `text`, returning `(seconds, kind, rest)`.
/// Returns `None` when `text` does not look like a date or clock timestamp.
pub fn parse_timestamp<'a>(
    text: &'a str,
    date_format: Option<&str>,
) -> Option<Result<(f64, TimeKind, &'a str), &'static str>> {
    let text = text.trim_start();
    // Stop before `<->` or `->` when glued, while keeping `-` inside `YYYY-MM-DD`.
    let token_len = token_boundary(text);
    let token = &text[..token_len];
    let rest = text[token_len..].trim_start();
    if token.is_empty() || !token.as_bytes()[0].is_ascii_digit() {
        return None;
    }
    if token.contains('/') || is_dashed_date(token) {
        return Some(parse_date_token(token, date_format).map(|(secs, kind)| (secs, kind, rest)));
    }
    if token.contains(':') {
        return Some(
            parse_clock_token(token)
                .map(|(secs, seconds)| (secs, TimeKind::Clock { seconds }, rest)),
        );
    }
    None
}

/// Parses a relative clock delta after `+` (such as `01:30` or `00:00:15`).
pub fn parse_clock_delta(text: &str) -> Option<Result<(f64, &str), &'static str>> {
    let text = text.trim_start();
    let len = token_boundary(text);
    let token = &text[..len];
    if !token.is_empty() && token.as_bytes()[0].is_ascii_digit() && token.contains(':') {
        let rest = text[len..].trim_start();
        return Some(parse_clock_token(token).map(|(secs, _)| (secs, rest)));
    }
    None
}

fn token_boundary(text: &str) -> usize {
    let bytes = text.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i].is_ascii_whitespace() || bytes[i] == b'<' {
            return i;
        }
        if bytes[i] == b'-' && bytes.get(i + 1) == Some(&b'>') {
            return i;
        }
    }
    text.len()
}

fn is_dashed_date(token: &str) -> bool {
    let date_part = token.split('T').next().unwrap_or(token);
    let mut parts = date_part.split('-');
    let (Some(a), Some(b), Some(c), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    !a.is_empty()
        && !b.is_empty()
        && !c.is_empty()
        && [a, b, c]
            .iter()
            .all(|p| p.bytes().all(|ch| ch.is_ascii_digit()))
}

fn parse_date_token(
    token: &str,
    date_format: Option<&str>,
) -> Result<(f64, TimeKind), &'static str> {
    let (date_str, time_str) = match token.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (token, None),
    };
    let slash = date_str.contains('/');
    let sep = if slash { '/' } else { '-' };
    let parts: Vec<&str> = date_str.split(sep).collect();
    if parts.len() != 3 || parts.iter().any(|p| p.is_empty()) {
        return Err("this date is not valid");
    }
    let dmy = date_format.is_some_and(starts_with_day);
    let (y, m, d) = if parts[0].len() == 4 {
        (
            parts[0]
                .parse::<i32>()
                .map_err(|_| "this date is not valid")?,
            parts[1]
                .parse::<u32>()
                .map_err(|_| "this date is not valid")?,
            parts[2]
                .parse::<u32>()
                .map_err(|_| "this date is not valid")?,
        )
    } else if parts[2].len() == 4 {
        let first = parts[0]
            .parse::<u32>()
            .map_err(|_| "this date is not valid")?;
        let second = parts[1]
            .parse::<u32>()
            .map_err(|_| "this date is not valid")?;
        let year = parts[2]
            .parse::<i32>()
            .map_err(|_| "this date is not valid")?;
        if dmy || first > 12 {
            (year, second, first)
        } else if second > 12 {
            (year, first, second)
        } else {
            (year, second, first)
        }
    } else {
        return Err("this date is not valid");
    };
    let days = checked_date(y, m, d).ok_or("this date is not a real day")?;
    let (tod, with_time) = match time_str {
        Some(t) => (parse_clock_token(t)?.0, true),
        None => (0.0, false),
    };
    Ok((
        days as f64 * DAY_SECS + tod,
        TimeKind::Date { slash, with_time },
    ))
}

fn starts_with_day(fmt: &str) -> bool {
    let trimmed = fmt.trim_start_matches(|c: char| !c.is_ascii_alphabetic());
    trimmed.starts_with('d') || trimmed.starts_with('D')
}

fn parse_clock_token(token: &str) -> Result<(f64, bool), &'static str> {
    let parts: Vec<&str> = token.split(':').collect();
    match parts.as_slice() {
        [h, m] => {
            let h: u32 = h.parse().map_err(|_| "this clock time is not valid")?;
            let m: u32 = m.parse().map_err(|_| "this clock time is not valid")?;
            if m >= 60 {
                return Err("minutes in a clock time must be below 60");
            }
            Ok((f64::from(h) * 3600.0 + f64::from(m) * 60.0, false))
        }
        [h, m, s] => {
            let h: u32 = h.parse().map_err(|_| "this clock time is not valid")?;
            let m: u32 = m.parse().map_err(|_| "this clock time is not valid")?;
            let s: f64 = s.parse().map_err(|_| "this clock time is not valid")?;
            if m >= 60 || !(0.0..60.0).contains(&s) {
                return Err("minutes and seconds in a clock time must be below 60");
            }
            Ok((f64::from(h) * 3600.0 + f64::from(m) * 60.0 + s, true))
        }
        _ => Err("this clock time is not valid"),
    }
}

/// Formats `time` for an axis tick according to `kind` and optional `use date format`.
pub fn format_tick(time: f64, kind: TimeKind, custom: Option<&str>) -> String {
    if let Some(pattern) = custom {
        return format_pattern(pattern, time);
    }
    match kind {
        TimeKind::Number => format_number(time),
        TimeKind::Clock { seconds } => {
            let total = time.round() as i64;
            let sign = if total < 0 { "-" } else { "" };
            let abs = total.unsigned_abs();
            let h = abs / 3600;
            let m = (abs % 3600) / 60;
            let s = abs % 60;
            if seconds || s != 0 {
                format!("{sign}{h:02}:{m:02}:{s:02}")
            } else {
                format!("{sign}{h:02}:{m:02}")
            }
        }
        TimeKind::Date {
            slash: true,
            with_time: false,
        } => format_pattern("yyyy/MM/dd", time),
        TimeKind::Date {
            slash: false,
            with_time: false,
        } => format_pattern("yyyy-MM-dd", time),
        TimeKind::Date {
            slash: true,
            with_time: true,
        } => format_pattern("yyyy/MM/dd HH:mm", time),
        TimeKind::Date {
            slash: false,
            with_time: true,
        } => format_pattern("yyyy-MM-dd HH:mm", time),
    }
}

pub fn format_number(time: f64) -> String {
    if (time - time.round()).abs() < 1e-6 && time.abs() < 1e15 {
        format!("{}", time.round() as i64)
    } else {
        format!("{time:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}

/// Formats `time` (seconds since 1970-01-01 00:00:00) with Java's
/// `SimpleDateFormat` / `DateTimeFormatter` tokens (`yyyy`, `MM`, `MMM`,
/// `dd`, `EEE`, `HH`, `mm`, `ss`, `SSS`, `a`, `'literal'`).
pub fn format_pattern(pattern: &str, time: f64) -> String {
    let whole_ms = (time * 1000.0).round() as i64;
    let total_secs = whole_ms.div_euclid(1000);
    let millis = whole_ms.rem_euclid(1000) as u32;
    let days = total_secs.div_euclid(86_400);
    let tod = total_secs.rem_euclid(86_400) as u32;
    let (year, month, day) = civil_from_days(days);
    let wday = weekday_index(days);
    let hour24 = tod / 3600;
    let minute = (tod % 3600) / 60;
    let second = tod % 60;
    let hour12 = match hour24 % 12 {
        0 => 12,
        h => h,
    };

    let mut out = String::new();
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            i += 1;
            if i < chars.len() && chars[i] == '\'' {
                out.push('\'');
                i += 1;
                continue;
            }
            while i < chars.len() {
                if chars[i] == '\'' {
                    i += 1;
                    if i < chars.len() && chars[i] == '\'' {
                        out.push('\'');
                        i += 1;
                    } else {
                        break;
                    }
                } else {
                    out.push(chars[i]);
                    i += 1;
                }
            }
            continue;
        }
        if !c.is_ascii_alphabetic() {
            out.push(c);
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && chars[i] == c {
            i += 1;
        }
        let count = i - start;
        match (c, count) {
            ('y' | 'Y', 2) => out.push_str(&format!("{:02}", year.rem_euclid(100))),
            ('y' | 'Y', _) => out.push_str(&format!("{year:04}")),
            ('M', 1) => out.push_str(&month.to_string()),
            ('M', 2) => out.push_str(&format!("{month:02}")),
            ('M', 3) => out.push_str(MONTHS_SHORT[(month - 1) as usize]),
            ('M', _) => out.push_str(MONTHS_FULL[(month - 1) as usize]),
            ('d', 1) => out.push_str(&day.to_string()),
            ('d', _) => out.push_str(&format!("{day:02}")),
            ('E', 1..=3) => out.push_str(WEEKDAYS_SHORT[wday]),
            ('E', _) => out.push_str(WEEKDAYS_FULL[wday]),
            ('H', 1) => out.push_str(&hour24.to_string()),
            ('H', _) => out.push_str(&format!("{hour24:02}")),
            ('h', 1) => out.push_str(&hour12.to_string()),
            ('h', _) => out.push_str(&format!("{hour12:02}")),
            ('m', 1) => out.push_str(&minute.to_string()),
            ('m', _) => out.push_str(&format!("{minute:02}")),
            ('s', 1) => out.push_str(&second.to_string()),
            ('s', _) => out.push_str(&format!("{second:02}")),
            ('S', 1) => out.push_str(&(millis / 100).to_string()),
            ('S', 2) => out.push_str(&format!("{:02}", millis / 10)),
            ('S', _) => out.push_str(&format!("{millis:03}")),
            ('a', _) => out.push_str(if hour24 < 12 { "AM" } else { "PM" }),
            _ => {
                for _ in 0..count {
                    out.push(c);
                }
            }
        }
    }
    out
}

/// Generates regular major ticks separated by `step` across `[t0, t1]`.
pub fn scaled_ticks(t0: f64, t1: f64, step: f64) -> Vec<f64> {
    if step <= 0.0 || !step.is_finite() || t1 < t0 {
        return vec![t0];
    }
    let mut ticks = Vec::new();
    let k0 = (t0 / step - 1e-9).ceil() as i64;
    for offset in 0..2000_i64 {
        let Some(k) = k0.checked_add(offset) else {
            break;
        };
        let t = k as f64 * step;
        if t > t1 + 1e-9 {
            break;
        }
        ticks.push(if (t - t0).abs() < 1e-9 { t0 } else { t });
    }
    if ticks.is_empty() {
        ticks.push(t0);
    }
    ticks
}
