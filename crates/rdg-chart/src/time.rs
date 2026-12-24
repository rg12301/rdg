//! Time: ISO dates as instants, d3-time's tick intervals and multi-scale tick labels.
//!
//! Instants are whole seconds since 1970-01-01T00:00 on the civil (proleptic
//! Gregorian) calendar, with no time zone: a date names its day wherever it is read.
//! Ticks follow d3-scale's time ticker (`tickInterval`, the 18-step ladder from one
//! second to one year, the nearer step by ratio, `every` filters on the calendar
//! field) except that weeks start on Monday, as ISO 8601 weeks do (d3's `timeMonday`).

pub const MINUTE: i64 = 60;
pub const HOUR: i64 = 3600;
pub const DAY: i64 = 86_400;
pub const WEEK: i64 = 7 * DAY;
/// d3's approximate durations, used only to choose an interval.
const MONTH: i64 = 30 * DAY;
const YEAR: i64 = 365 * DAY;

/// Days since 1970-01-01 of a civil date (Hinnant's `days_from_civil`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// The civil date of a day count (Hinnant's `civil_from_days`).
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// The calendar fields of an instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Civil {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
}

impl Civil {
    fn of(t: i64) -> Civil {
        let (year, month, day) = civil_from_days(t.div_euclid(DAY));
        let s = t.rem_euclid(DAY);
        Civil { year, month, day, hour: s / HOUR, minute: s % HOUR / MINUTE, second: s % MINUTE }
    }
}

fn instant(year: i64, month: i64, day: i64, seconds: i64) -> i64 {
    days_from_civil(year, month, day) * DAY + seconds
}

fn days_in_month(y: i64, m: i64) -> i64 {
    days_from_civil(y + i64::from(m == 12), m % 12 + 1, 1) - days_from_civil(y, m, 1)
}

/// An ISO 8601 date or date-time: `YYYY`, `YYYY-MM`, `YYYY-MM-DD`, `YYYY-MM-DDTHH:MM`
/// or `YYYY-MM-DDTHH:MM:SS` (a space may stand for the `T`), as an instant.
pub fn parse(s: &str) -> Option<i64> {
    let s = s.trim();
    let (date, time) = match s.split_once(['T', ' ']) {
        Some((d, t)) => (d, Some(t)),
        None => (s, None),
    };
    let field = |part: &str, len: usize| (part.len() == len && part.bytes().all(|b| b.is_ascii_digit())).then(|| part.parse::<i64>().ok()).flatten();
    let mut parts = date.split('-');
    let year = field(parts.next()?, 4)?;
    let month = parts.next().map_or(Some(1), |p| field(p, 2))?;
    let day = parts.next().map_or(Some(1), |p| field(p, 2))?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=days_in_month(year, month)).contains(&day) {
        return None;
    }
    if time.is_some() && date.len() != 10 {
        return None;
    }
    let seconds = match time {
        None => 0,
        Some(t) => {
            let mut parts = t.split(':');
            let h = field(parts.next()?, 2)?;
            let m = field(parts.next()?, 2)?;
            let sec = parts.next().map_or(Some(0), |p| field(p, 2))?;
            if parts.next().is_some() || h > 23 || m > 59 || sec > 59 {
                return None;
            }
            h * HOUR + m * MINUTE + sec
        }
    };
    Some(instant(year, month, day, seconds))
}

/// A calendar unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unit {
    Second,
    Minute,
    Hour,
    Day,
    /// Weeks starting on Monday.
    Week,
    Month,
    Year,
}

impl Unit {
    /// The unit a two-tier axis names above ticks of this one (months over days or
    /// weeks, days over hours, years over months); none over years.
    pub fn coarser(self) -> Option<Unit> {
        match self {
            Unit::Second | Unit::Minute | Unit::Hour => Some(Unit::Day),
            Unit::Day | Unit::Week => Some(Unit::Month),
            Unit::Month => Some(Unit::Year),
            Unit::Year => None,
        }
    }
}

/// Every `step`-th `unit` boundary, counted as d3's `interval.every` counts: by the
/// calendar field (the second of the minute, the day of the month, the month of the
/// year, the year itself), so 3 months are January, April, July and October.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Interval {
    pub unit: Unit,
    pub step: i64,
}

impl Interval {
    /// The latest boundary of `unit` at or before `t` (ignoring `step`).
    fn floor(&self, t: i64) -> i64 {
        let c = Civil::of(t);
        match self.unit {
            Unit::Second => t,
            Unit::Minute => t - t.rem_euclid(MINUTE),
            Unit::Hour => t - t.rem_euclid(HOUR),
            Unit::Day => t - t.rem_euclid(DAY),
            // 1970-01-01 was a Thursday, three days after a Monday.
            Unit::Week => (t.div_euclid(DAY) - (t.div_euclid(DAY) + 3).rem_euclid(7)) * DAY,
            Unit::Month => instant(c.year, c.month, 1, 0),
            Unit::Year => instant(c.year, 1, 1, 0),
        }
    }

    /// The next boundary of `unit` after the boundary `t`.
    fn next(&self, t: i64) -> i64 {
        let c = Civil::of(t);
        match self.unit {
            Unit::Second => t + 1,
            Unit::Minute => t + MINUTE,
            Unit::Hour => t + HOUR,
            Unit::Day => t + DAY,
            Unit::Week => t + WEEK,
            Unit::Month if c.month == 12 => instant(c.year + 1, 1, 1, 0),
            Unit::Month => instant(c.year, c.month + 1, 1, 0),
            Unit::Year => instant(c.year + 1, 1, 1, 0),
        }
    }

    /// Whether the boundary `t` is one of every `step`.
    fn keeps(&self, t: i64) -> bool {
        let c = Civil::of(t);
        let field = match self.unit {
            Unit::Second => c.second,
            Unit::Minute => c.minute,
            Unit::Hour => c.hour,
            Unit::Day => c.day - 1,
            Unit::Week => 0,
            Unit::Month => c.month - 1,
            Unit::Year => c.year,
        };
        field.rem_euclid(self.step) == 0
    }
}

/// Every boundary of `unit` from the last one at or before `start` through `stop`.
pub fn boundaries(start: i64, stop: i64, unit: Unit) -> Vec<i64> {
    let iv = Interval { unit, step: 1 };
    let mut t = iv.floor(start);
    let mut out = Vec::new();
    while t <= stop {
        out.push(t);
        t = iv.next(t);
    }
    out
}

/// `[start, stop]` widened to boundaries `iv` keeps (d3's `scaleTime().nice(interval)`):
/// the last one at or before `start`, the first at or after `stop`.
pub fn nice(start: i64, stop: i64, iv: Interval) -> (i64, i64) {
    let mut lo = iv.floor(start);
    while !iv.keeps(lo) {
        lo = iv.floor(lo - 1);
    }
    let mut hi = iv.floor(stop);
    while hi < stop || !iv.keeps(hi) {
        hi = iv.next(hi);
    }
    (lo, hi)
}

/// `start` moved down to the last boundary `iv` keeps at or before it, when it lies at
/// most half a step past that boundary: weekly data from Monday 5 January starts a
/// monthly axis at 1 January, so January gets a tick and its name.
pub fn start_on_tick(start: i64, iv: Interval) -> i64 {
    let (lo, _) = nice(start, start, iv);
    let mut next = iv.next(lo);
    while !iv.keeps(next) {
        next = iv.next(next);
    }
    if 2 * (start - lo) <= next - lo { lo } else { start }
}

/// The day of the week, Monday 0 to Sunday 6.
pub fn weekday(t: i64) -> i64 {
    // 1970-01-01 was a Thursday.
    (t.div_euclid(DAY) + 3).rem_euclid(7)
}

/// d3-scale's `tickInterval`: the interval whose step is nearest (by ratio) to
/// `(stop - start) / count`; past a year, every `tickStep` years.
pub fn tick_interval(start: i64, stop: i64, count: f64) -> Interval {
    use Unit::*;
    const LADDER: [(Unit, i64, i64); 18] = [
        (Second, 1, 1),
        (Second, 5, 5),
        (Second, 15, 15),
        (Second, 30, 30),
        (Minute, 1, MINUTE),
        (Minute, 5, 5 * MINUTE),
        (Minute, 15, 15 * MINUTE),
        (Minute, 30, 30 * MINUTE),
        (Hour, 1, HOUR),
        (Hour, 3, 3 * HOUR),
        (Hour, 6, 6 * HOUR),
        (Hour, 12, 12 * HOUR),
        (Day, 1, DAY),
        (Day, 2, 2 * DAY),
        (Week, 1, WEEK),
        (Month, 1, MONTH),
        (Month, 3, 3 * MONTH),
        (Year, 1, YEAR),
    ];
    let target = (stop - start).abs() as f64 / count;
    let i = LADDER.partition_point(|&(_, _, d)| d as f64 <= target);
    if i == LADDER.len() {
        let years = crate::scale::tick_step(start as f64 / YEAR as f64, stop as f64 / YEAR as f64, count);
        return Interval { unit: Year, step: (years.round() as i64).max(1) };
    }
    if i == 0 {
        let step = crate::scale::tick_step(start as f64, stop as f64, count);
        return Interval { unit: Second, step: (step.round() as i64).max(1) };
    }
    let (lo, hi) = (LADDER[i - 1], LADDER[i]);
    let (unit, step, _) = if target / (lo.2 as f64) < hi.2 as f64 / target { lo } else { hi };
    Interval { unit, step }
}

/// The coarsest unit every instant of `ts` falls on a boundary of (weeks aside): data
/// written `2026-03` is in months, `2026-03-02` in days.
pub fn precision(ts: &[i64]) -> Unit {
    use Unit::*;
    [Year, Month, Day, Hour, Minute].into_iter().find(|&unit| ts.iter().all(|&t| Interval { unit, step: 1 }.floor(t) == t)).unwrap_or(Second)
}

/// d3-scale's time `ticks`: the boundaries of [`tick_interval`] from `start` to `stop`,
/// both included; an interval finer than `finest` becomes every one `finest` (monthly
/// data takes no weekly ticks).
pub fn ticks(start: i64, stop: i64, count: f64, finest: Unit) -> (Interval, Vec<i64>) {
    let (start, stop) = (start.min(stop), start.max(stop));
    let iv = interval(start, stop, count, finest);
    (iv, ticks_of(start, stop, iv))
}

/// [`tick_interval`], but never finer than every one `finest`.
pub fn interval(start: i64, stop: i64, count: f64, finest: Unit) -> Interval {
    let iv = tick_interval(start, stop, count);
    if iv.unit < finest { Interval { unit: finest, step: 1 } } else { iv }
}

/// The boundaries `iv` keeps from `start` to `stop`, both included.
pub fn ticks_of(start: i64, stop: i64, iv: Interval) -> Vec<i64> {
    let mut t = iv.floor(start);
    if t < start {
        t = iv.next(t);
    }
    let mut out = Vec::new();
    while t <= stop {
        if iv.keeps(t) {
            out.push(t);
        }
        t = iv.next(t);
    }
    out
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

fn month_name(c: &Civil) -> &'static str {
    MONTHS[(c.month - 1) as usize]
}

/// An instant written in `unit`: its own part (`2026`; `Feb`; `Feb 9`; `14:30`;
/// `14:30:15`) and the next coarser one that places it (the year; the date; none for
/// a year).
pub fn label_parts(t: i64, unit: Unit) -> (String, String) {
    let c = Civil::of(t);
    match unit {
        Unit::Year => (c.year.to_string(), String::new()),
        Unit::Month => (month_name(&c).to_string(), c.year.to_string()),
        Unit::Day | Unit::Week => (format!("{} {}", month_name(&c), c.day), c.year.to_string()),
        Unit::Hour | Unit::Minute => (format!("{:02}:{:02}", c.hour, c.minute), format!("{} {}", month_name(&c), c.day)),
        Unit::Second => (format!("{:02}:{:02}:{:02}", c.hour, c.minute, c.second), format!("{} {}", month_name(&c), c.day)),
    }
}

/// The two parts of [`label_parts`] as one label: `Jan 2026`, `Feb 9, 2026`, `Feb 9 14:30`.
pub fn join_label(own: &str, context: &str, unit: Unit) -> String {
    match unit {
        _ if context.is_empty() => own.to_string(),
        Unit::Month => format!("{own} {context}"),
        Unit::Day | Unit::Week => format!("{own}, {context}"),
        _ => format!("{context} {own}"),
    }
}

/// Labels for ticks of `unit`: each tick names its own unit (`2026`; `Feb`; `Feb 9`;
/// `14:30`; `14:30:15`) and adds the next coarser one (the year; the date) at the first
/// tick and wherever it changes: `Jan 2026`, `Feb`, `Mar` … `Jan 2027`.
pub fn tick_labels(ticks: &[i64], unit: Unit) -> Vec<String> {
    let mut last_context = None;
    ticks
        .iter()
        .map(|&t| {
            let (own, context) = label_parts(t, unit);
            let changed = last_context.as_ref() != Some(&context);
            last_context = Some(context.clone());
            if changed { join_label(&own, &context, unit) } else { own }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> i64 {
        parse(s).unwrap_or_else(|| panic!("{s} parses"))
    }

    fn iso(t: i64) -> String {
        let c = Civil::of(t);
        format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", c.year, c.month, c.day, c.hour, c.minute, c.second)
    }

    fn tick_strings(a: &str, b: &str, count: f64) -> (Interval, Vec<String>) {
        let (iv, t) = ticks(at(a), at(b), count, Unit::Second);
        (iv, t.into_iter().map(iso).collect())
    }

    #[test]
    fn iso_dates_parse_to_the_civil_instant() {
        assert_eq!(at("1970-01-01"), 0);
        assert_eq!(at("1970"), 0);
        assert_eq!(at("2000-03-01"), 951_868_800);
        assert_eq!(at("2026-01-05T14:30"), at("2026-01-05") + 14 * HOUR + 30 * MINUTE);
        assert_eq!(at("2026-01-05 14:30:15"), at("2026-01-05T14:30") + 15);
        assert_eq!(at("2024-02"), at("2024-02-01"));
        assert_eq!(at("1969-12-31"), -DAY);
        for bad in ["2026-13", "2026-02-30", "2025-02-29", "26-01-01", "2026-1-5", "2026-01-05T25:00", "2026T10:00", "Q1", "2026-01-05T10"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert_eq!(parse("2024-02-29"), Some(at("2024-02-29")));
        for t in [-DAY * 1000, 0, at("2024-02-29T23:59:59"), at("2100-03-01")] {
            assert_eq!(at(&iso(t)), t, "round trip of {t}");
        }
    }

    #[test]
    fn spans_of_hours_take_d3s_hour_and_minute_steps() {
        // d3: scaleTime().domain([2026-01-05 00:00, 2026-01-05 12:00]).ticks(8) → every 1 h? target 1.5 h: between 1 h and 3 h, 1.5 < 2 → 1 h.
        let (iv, t) = tick_strings("2026-01-05T00:00", "2026-01-05T12:00", 8.0);
        assert_eq!(iv, Interval { unit: Unit::Hour, step: 1 });
        assert_eq!(t.len(), 13);
        // Three hours at 10 ticks: 18 min, nearer 15 min than 30.
        let (iv, t) = tick_strings("2026-01-05T09:10", "2026-01-05T12:10", 10.0);
        assert_eq!(iv, Interval { unit: Unit::Minute, step: 15 });
        assert_eq!(t.first().unwrap(), "2026-01-05T09:15:00");
        assert_eq!(t.last().unwrap(), "2026-01-05T12:00:00");
        // Two days at 8 ticks: 6 h, on the hours divisible by 6.
        let (iv, t) = tick_strings("2026-01-05T05:00", "2026-01-07T05:00", 8.0);
        assert_eq!(iv, Interval { unit: Unit::Hour, step: 6 });
        assert_eq!(t[..2], ["2026-01-05T06:00:00", "2026-01-05T12:00:00"]);
        // Ninety seconds: 15 s ticks on the quarter minutes.
        let (iv, t) = tick_strings("2026-01-05T10:00:05", "2026-01-05T10:01:35", 6.0);
        assert_eq!(iv, Interval { unit: Unit::Second, step: 15 });
        assert_eq!(t[0], "2026-01-05T10:00:15");
    }

    #[test]
    fn spans_of_days_take_days_and_monday_weeks() {
        // Ten days at 8 ticks: target 1.25 d, nearer 1 d than 2 d.
        let (iv, t) = tick_strings("2026-01-05", "2026-01-15", 8.0);
        assert_eq!(iv, Interval { unit: Unit::Day, step: 1 });
        assert_eq!(t.len(), 11);
        // Twenty days at 8: 2.5 d, nearer 2 d (ratio 1.25) than a week (2.8); every
        // second day of the month counts from the 1st (odd days).
        let (iv, t) = tick_strings("2026-01-04", "2026-01-24", 8.0);
        assert_eq!(iv, Interval { unit: Unit::Day, step: 2 });
        assert_eq!(t[..2], ["2026-01-05T00:00:00", "2026-01-07T00:00:00"]);
        // Sixteen weeks at 8: 13 d, a week (ratio 1.9) before a month (2.3), on Mondays.
        let (iv, t) = tick_strings("2026-01-03", "2026-04-20", 8.0);
        assert_eq!(iv, Interval { unit: Unit::Week, step: 1 });
        assert_eq!(t[0], "2026-01-05T00:00:00");
        assert_eq!(t.len(), 16);
    }

    #[test]
    fn spans_of_months_and_years() {
        // Two years at 8 ticks: 91 d, three months (Jan, Apr, Jul, Oct).
        let (iv, t) = tick_strings("2024-01-01", "2025-12-01", 8.0);
        assert_eq!(iv, Interval { unit: Unit::Month, step: 3 });
        assert_eq!(t, ["2024-01-01T00:00:00", "2024-04-01T00:00:00", "2024-07-01T00:00:00", "2024-10-01T00:00:00", "2025-01-01T00:00:00", "2025-04-01T00:00:00", "2025-07-01T00:00:00", "2025-10-01T00:00:00"]);
        // Half a year at 8: 23 d, a month (1.3) before a week (3.3).
        let (iv, t) = tick_strings("2026-01-15", "2026-07-15", 8.0);
        assert_eq!(iv, Interval { unit: Unit::Month, step: 1 });
        assert_eq!(t[0], "2026-02-01T00:00:00");
        // Thirty years at 8: past a year, every tickStep(…, 8) = 5 years, on multiples of 5.
        let (iv, t) = tick_strings("1993-06-01", "2023-06-01", 8.0);
        assert_eq!(iv, Interval { unit: Unit::Year, step: 5 });
        assert_eq!(t[0], "1995-01-01T00:00:00");
        assert_eq!(t.len(), 6);
        // Five years at 8: 228 d, a year (ratio 1.6) before three months (2.5).
        let (iv, _) = tick_strings("2020", "2025", 8.0);
        assert_eq!(iv, Interval { unit: Unit::Year, step: 1 });
    }

    #[test]
    fn ticks_are_never_finer_than_the_data() {
        assert_eq!(precision(&[at("2024-01"), at("2024-03")]), Unit::Month);
        assert_eq!(precision(&[at("2024"), at("2026")]), Unit::Year);
        assert_eq!(precision(&[at("2026-01-05"), at("2026-01-12")]), Unit::Day);
        assert_eq!(precision(&[at("2026-01-05T10:30")]), Unit::Minute);
        // Three months at 8 ticks would be weekly; monthly data takes months.
        let (iv, t) = ticks(at("2024-01"), at("2024-03"), 8.0, Unit::Month);
        assert_eq!((iv, t.len()), (Interval { unit: Unit::Month, step: 1 }, 3));
        assert_eq!(ticks(at("2024-01"), at("2024-03"), 8.0, Unit::Second).0.unit, Unit::Week);
    }

    #[test]
    fn nice_widens_to_kept_boundaries() {
        let week = Interval { unit: Unit::Week, step: 1 };
        // 2026-03-04 is a Wednesday; the plan ends on Saturday 2026-04-25.
        assert_eq!(nice(at("2026-03-04"), at("2026-04-25"), week), (at("2026-03-02"), at("2026-04-27")));
        // A boundary stays put.
        assert_eq!(nice(at("2026-03-02"), at("2026-03-16"), week), (at("2026-03-02"), at("2026-03-16")));
        let quarters = Interval { unit: Unit::Month, step: 3 };
        assert_eq!(nice(at("2024-02-10"), at("2024-05-01"), quarters), (at("2024-01-01"), at("2024-07-01")));
        let hours = Interval { unit: Unit::Hour, step: 2 };
        assert_eq!(nice(at("2026-03-14T01:30"), at("2026-03-14T08:00"), hours), (at("2026-03-14T00:00"), at("2026-03-14T08:00")));
        assert_eq!(weekday(at("2026-03-02")), 0);
        assert_eq!(weekday(at("2026-03-08T23:00")), 6);
        assert_eq!(boundaries(at("2026-02-20"), at("2026-04-01"), Unit::Month), [at("2026-02-01"), at("2026-03-01"), at("2026-04-01")]);
        assert_eq!(Unit::Hour.coarser(), Some(Unit::Day));
        assert_eq!(Unit::Week.coarser(), Some(Unit::Month));
    }

    #[test]
    fn a_start_just_past_a_tick_moves_onto_it() {
        let month = Interval { unit: Unit::Month, step: 1 };
        // Four days into January: within half a month, so the axis starts on Jan 1.
        assert_eq!(start_on_tick(at("2026-01-05"), month), at("2026-01-01"));
        // On a boundary: unchanged. Past the middle of the month: unchanged.
        assert_eq!(start_on_tick(at("2026-02-01"), month), at("2026-02-01"));
        assert_eq!(start_on_tick(at("2026-01-20"), month), at("2026-01-20"));
        // Half a step counts by the kept boundaries: a quarter from Jan 1 to Apr 1.
        let quarter = Interval { unit: Unit::Month, step: 3 };
        assert_eq!(start_on_tick(at("2026-02-10"), quarter), at("2026-01-01"));
        assert_eq!(start_on_tick(at("2026-03-01"), quarter), at("2026-03-01"));
        // A Wednesday on a weekly axis goes back to its Monday.
        assert_eq!(start_on_tick(at("2026-03-04"), Interval { unit: Unit::Week, step: 1 }), at("2026-03-02"));
    }

    #[test]
    fn labels_name_the_coarser_unit_where_it_changes() {
        let (iv, t) = ticks(at("2024-01-01"), at("2025-12-01"), 8.0, Unit::Second);
        assert_eq!(tick_labels(&t, iv.unit), ["Jan 2024", "Apr", "Jul", "Oct", "Jan 2025", "Apr", "Jul", "Oct"]);
        let (iv, t) = ticks(at("2025-11-03"), at("2026-01-15"), 10.0, Unit::Second);
        assert_eq!(iv.unit, Unit::Week);
        let labels = tick_labels(&t, iv.unit);
        assert_eq!(labels[..2], ["Nov 3, 2025", "Nov 10"]);
        assert!(labels.contains(&"Jan 5, 2026".to_string()), "{labels:?}");
        let (iv, t) = ticks(at("2026-01-05T18:00"), at("2026-01-06T06:00"), 4.0, Unit::Second);
        assert_eq!(tick_labels(&t, iv.unit), ["Jan 5 18:00", "21:00", "Jan 6 00:00", "03:00", "06:00"]);
        assert_eq!(tick_labels(&[at("2025"), at("2026")], Unit::Year), ["2025", "2026"]);
    }
}
