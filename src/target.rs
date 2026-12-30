//! The target grammar and its resolution (spec §2.1, amendment A9). Pure.
//!
//! [`parse`] reads `[year '/'] [days] ['.' parts]`; [`resolve`] fills in what
//! was left out from flags, the directory, today and the last target.

use core::cmp::Ordering;
use core::fmt;

use crate::error::{BefanaError, ErrorKind};

/// The first Advent of Code.
pub const FIRST_YEAR: u16 = 2015;
/// The most days any year can have.
pub const MAX_DAYS: u8 = 25;

/// Said whenever `today` is written with a year, a day or anything else.
const TODAY_ALONE: &str = "use \"today\" on its own";

/// Year selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Years {
    /// One year.
    One(u16),
    /// Every year through the event year.
    All,
}

/// Day selector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Days {
    /// One day.
    One(u8),
    /// First to last, inclusive.
    Range(u8, u8),
    /// Ascending, without duplicates.
    List(Vec<u8>),
    /// Every day of the year.
    All,
    /// The highest unlocked day.
    Latest,
}

/// Part selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parts {
    /// Part 1.
    One,
    /// Part 2.
    Two,
    /// `1,2` or `both`.
    Both,
}

/// A target as written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spec {
    /// The year, if given.
    pub year: Option<Years>,
    /// The days, if given.
    pub days: Option<Days>,
    /// The parts, if given.
    pub parts: Option<Parts>,
    /// The token was a year alone, such as `2024`, without a `/`.
    pub year_only: bool,
    /// The token was `all` alone: everything in the command's natural scope.
    pub bare_all: bool,
    /// The token was `today`: the clock supplies the year and the day.
    pub today: bool,
}

impl fmt::Display for Spec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.today {
            f.write_str("today")?;
        }
        match self.year {
            Some(Years::One(year)) => write!(f, "{year}")?,
            Some(Years::All) => f.write_str("all")?,
            None => {}
        }
        if self.year.is_some() && !self.year_only {
            f.write_str("/")?;
        }
        match &self.days {
            Some(Days::One(day)) => write!(f, "{day}")?,
            Some(Days::Range(first, last)) => write!(f, "{first}-{last}")?,
            Some(Days::List(days)) => {
                let days: Vec<_> = days.iter().map(u8::to_string).collect();
                f.write_str(&days.join(","))?;
            }
            Some(Days::All) => f.write_str("all")?,
            Some(Days::Latest) => f.write_str("latest")?,
            None => {}
        }
        match self.parts {
            Some(Parts::One) => f.write_str(".1"),
            Some(Parts::Two) => f.write_str(".2"),
            Some(Parts::Both) => f.write_str(".both"),
            None => Ok(()),
        }
    }
}

fn usage(message: impl Into<String>) -> BefanaError {
    BefanaError::new(ErrorKind::Usage, message)
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// Reads a year or `all`.
///
/// # Errors
///
/// Returns a usage error for anything else.
pub fn parse_year(text: &str) -> Result<Years, BefanaError> {
    if text == "all" {
        return Ok(Years::All);
    }
    let year = (text.len() == 4 && digits(text)).then(|| text.parse::<u16>().ok()).flatten();
    year.filter(|&year| year >= FIRST_YEAR)
        .map(Years::One)
        .ok_or_else(|| usage(format!("'{text}' is not a year from {FIRST_YEAR} on, or 'all'")))
}

fn parse_day(text: &str) -> Result<u8, BefanaError> {
    let day = (text.len() <= 2 && digits(text)).then(|| text.parse::<u8>().ok()).flatten();
    day.filter(|day| (1..=MAX_DAYS).contains(day))
        .ok_or_else(|| usage(format!("'{text}' is not a day from 1 to {MAX_DAYS}")))
}

/// Reads a day selector.
///
/// # Errors
///
/// Returns a usage error for anything outside the grammar.
pub fn parse_days(text: &str) -> Result<Days, BefanaError> {
    match text {
        "all" => Ok(Days::All),
        "latest" => Ok(Days::Latest),
        _ if text.contains("today") => Err(usage(TODAY_ALONE)),
        _ => {
            if let Some((first, last)) = text.split_once('-') {
                let (first, last) = (parse_day(first)?, parse_day(last)?);
                if first > last {
                    return Err(usage(format!("'{text}' is a backwards range")));
                }
                Ok(Days::Range(first, last))
            } else if text.contains(',') {
                let mut days = text.split(',').map(parse_day).collect::<Result<Vec<_>, _>>()?;
                days.sort_unstable();
                days.dedup();
                Ok(Days::List(days))
            } else {
                parse_day(text).map(Days::One)
            }
        }
    }
}

/// Reads a part selector.
///
/// # Errors
///
/// Returns a usage error for anything else.
pub fn parse_parts(text: &str) -> Result<Parts, BefanaError> {
    match text {
        "1" => Ok(Parts::One),
        "2" => Ok(Parts::Two),
        "1,2" | "both" => Ok(Parts::Both),
        _ => Err(usage(format!("'{text}' is not a part; use 1, 2 or both"))),
    }
}

/// Reads a `TARGET` argument.
///
/// # Errors
///
/// Returns a usage error for anything outside the grammar.
pub fn parse(text: &str) -> Result<Spec, BefanaError> {
    let mut spec = Spec::default();
    if text.is_empty() {
        return Err(usage("the target is empty"));
    }
    if text == "today" {
        spec.today = true;
        return Ok(spec);
    }
    if text.contains("today") {
        return Err(usage(TODAY_ALONE));
    }
    let rest = if let Some((year, rest)) = text.split_once('/') {
        spec.year = Some(parse_year(year)?);
        rest
    } else if text == "all" {
        spec.days = Some(Days::All);
        spec.bare_all = true;
        return Ok(spec);
    } else if text.len() == 4 && digits(text) {
        spec.year = Some(parse_year(text)?);
        spec.year_only = true;
        return Ok(spec);
    } else {
        text
    };
    let (days, parts) = match rest.split_once('.') {
        Some((days, parts)) => (days, Some(parts)),
        None => (rest, None),
    };
    if !days.is_empty() {
        spec.days = Some(parse_days(days)?);
    }
    spec.parts = parts.map(parse_parts).transpose()?;
    Ok(spec)
}

/// Days in a year: an override from `[years]`, else the built-in count.
#[must_use]
pub fn days_in_year(year: u16, override_days: Option<u8>) -> u8 {
    override_days.unwrap_or(if year <= 2024 { 25 } else { 12 })
}

/// A date in the unlock time zone, UTC−05:00.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    /// Calendar year.
    pub year: u16,
    /// 1 to 12.
    pub month: u8,
    /// Day of the month.
    pub day: u8,
}

impl Date {
    /// The most recent year whose event has started.
    #[must_use]
    pub const fn event_year(self) -> u16 {
        if self.month == 12 { self.year } else { self.year - 1 }
    }

    /// The day of December, when it is December.
    #[must_use]
    pub const fn december_day(self) -> Option<u8> {
        if self.month == 12 { Some(self.day) } else { None }
    }

    /// The highest unlocked day of `year`, which has `days` days.
    #[must_use]
    pub fn latest_unlocked(self, year: u16, days: u8) -> Option<u8> {
        match year.cmp(&self.event_year()) {
            Ordering::Less => Some(days),
            Ordering::Equal => Some(self.december_day().map_or(days, |today| today.min(days))),
            Ordering::Greater => None,
        }
    }
}

/// What the current directory says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirMatch {
    /// Captured year.
    pub year: Option<u16>,
    /// Captured day.
    pub day: Option<u8>,
    /// The profile whose template matched.
    pub lang: Option<String>,
}

/// The `--year`, `--day` and `--part` overrides.
#[derive(Clone, Copy, Debug, Default)]
pub struct Flags<'a> {
    /// `--year`
    pub year: Option<&'a str>,
    /// `--day`
    pub day: Option<&'a str>,
    /// `--part`
    pub part: Option<&'a str>,
}

/// What a command acts on (spec §2.1, per-command scope).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// One day.
    Day,
    /// One or more days.
    DayBatch,
    /// One day, or one year when only a year is written.
    DayOrYear,
    /// Days, or a year when only a year is written.
    DayOrYearBatch,
    /// One year.
    Year,
    /// One or more years.
    YearBatch,
}

/// Everything [`resolve`] may infer from.
#[derive(Clone, Copy)]
pub struct Sources<'a> {
    /// Today in the unlock time zone.
    pub date: Date,
    /// What the current directory matched.
    pub dir: &'a DirMatch,
    /// The last-used year and day.
    pub last: Option<(u16, u8)>,
    /// Days in a year, overrides included.
    pub days_in: &'a dyn Fn(u16) -> u8,
}

/// The years or days a command works on, in ascending order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    /// Whole years.
    Years(Vec<u16>),
    /// `(year, day)` pairs.
    Days(Vec<(u16, u8)>),
}

/// A fully resolved target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    /// What to act on.
    pub selection: Selection,
    /// `None` means the command's default parts.
    pub parts: Option<Parts>,
    /// Profile implied by the directory.
    pub lang: Option<String>,
    /// Fields where a flag replaced a different written value; `-v` warns.
    pub overridden: Vec<&'static str>,
}

/// Fills in `spec`; the first rule that yields a value wins, field by field.
///
/// # Errors
///
/// Returns a usage error when the target is incomplete or does not fit the
/// command, and a locked error when `latest` has nothing unlocked.
pub fn resolve(
    mut spec: Spec,
    flags: Flags<'_>,
    scope: Scope,
    sources: Sources<'_>,
) -> Result<Resolved, BefanaError> {
    let mut overridden = apply_flags(&mut spec, flags)?;
    let whole_year = match scope {
        Scope::Year | Scope::YearBatch => true,
        Scope::DayOrYear | Scope::DayOrYearBatch => spec.year_only && spec.days.is_none(),
        Scope::Day | Scope::DayBatch => false,
    };
    let selection = if whole_year {
        // Only `--year` can give a bare `all` a year, and it narrows it.
        if spec.bare_all && matches!(spec.year, Some(Years::One(_))) {
            overridden.push("year");
        }
        Selection::Years(years(&spec, scope, sources)?)
    } else {
        Selection::Days(days(&spec, scope, sources)?)
    };
    Ok(Resolved { selection, parts: spec.parts, lang: sources.dir.lang.clone(), overridden })
}

fn apply_flags(spec: &mut Spec, flags: Flags<'_>) -> Result<Vec<&'static str>, BefanaError> {
    let mut overridden = Vec::new();
    // Amendment A26: there is nothing in `today` for these to override.
    if spec.today && (flags.year.is_some() || flags.day.is_some()) {
        return Err(usage(TODAY_ALONE));
    }
    if let Some(text) = flags.year {
        let year = Some(parse_year(text)?);
        if spec.year.is_some() && spec.year != year {
            overridden.push("year");
        }
        spec.year = year;
    }
    if let Some(text) = flags.day {
        let days = Some(parse_days(text)?);
        if spec.days.is_some() && spec.days != days {
            overridden.push("day");
        }
        spec.days = days;
        spec.bare_all = false;
    }
    if let Some(text) = flags.part {
        let parts = Some(parse_parts(text)?);
        if spec.parts.is_some() && spec.parts != parts {
            overridden.push("part");
        }
        spec.parts = parts;
    }
    Ok(overridden)
}

/// Every year from the first through the event year.
fn all_years(date: Date) -> Vec<u16> {
    (FIRST_YEAR..=date.event_year()).collect()
}

fn years(spec: &Spec, scope: Scope, sources: Sources<'_>) -> Result<Vec<u16>, BefanaError> {
    if spec.today || (spec.days.is_some() && !spec.bare_all) || spec.parts.is_some() {
        return Err(usage("this command takes a year, not a day or part"));
    }
    let date = sources.date;
    let year = match spec.year {
        Some(year) => year,
        None if spec.bare_all => Years::All,
        // Amendment A9: the directory year, else the event year.
        None => Years::One(sources.dir.year.unwrap_or_else(|| date.event_year())),
    };
    match year {
        Years::One(year) => Ok(vec![year]),
        Years::All if scope == Scope::YearBatch => Ok(all_years(date)),
        Years::All => Err(usage("this command takes one year")),
    }
}

fn days(spec: &Spec, scope: Scope, sources: Sources<'_>) -> Result<Vec<(u16, u8)>, BefanaError> {
    if spec.year_only && spec.days.is_none() {
        return Err(usage("this command needs a day, not only a year"));
    }
    let cannot_infer = || usage("cannot infer YEAR/DAY; pass a target");
    let Sources { date, dir, last, days_in } = sources;
    // Amendment A26: the clock alone, not the directory or the last target.
    if spec.today {
        let day = date.december_day();
        let day = day.ok_or_else(|| usage("'today' is only valid in December"))?;
        let count = days_in(date.year);
        if day > count {
            let message = format!("{} has {count} days, so there is no day {day}", date.year);
            return Err(usage(message));
        }
        return Ok(vec![(date.year, day)]);
    }
    // Today's puzzle exists only up to the number of days of this year.
    let today = date.december_day().filter(|&day| day <= days_in(date.year));

    let year = spec.year.or_else(|| {
        let from_dir = dir.year;
        let inferred = if spec.days == Some(Days::Latest) {
            // Amendment A9: today and the last target play no part.
            Some(from_dir.unwrap_or_else(|| date.event_year()))
        } else {
            // With the day written, December alone supplies the year.
            let from_today =
                (date.month == 12 && (spec.days.is_some() || today.is_some())).then_some(date.year);
            from_dir.or(from_today).or_else(|| last.map(|(year, _)| year))
        };
        inferred.map(Years::One)
    });
    let year = year.ok_or_else(cannot_infer)?;

    // Amendment A9: today and the last target supply a day for their own year.
    let selector = spec.days.clone().or_else(|| {
        let own = |other: u16| year == Years::One(other);
        dir.day
            .or_else(|| today.filter(|_| own(date.year)))
            .or_else(|| last.filter(|&(year, _)| own(year)).map(|(_, day)| day))
            .map(Days::One)
    });
    let selector = selector.ok_or_else(cannot_infer)?;

    let list = match year {
        Years::One(year) => vec![year],
        Years::All => all_years(date),
    };
    let lenient = year == Years::All;
    let mut found = Vec::new();
    for year in list {
        let chosen = expand(&selector, year, lenient, date, days_in(year))?;
        found.extend(chosen.into_iter().map(|day| (year, day)));
    }
    if found.is_empty() {
        return Err(usage("the target matches no day"));
    }
    let batch = matches!(scope, Scope::DayBatch | Scope::DayOrYearBatch);
    if !batch && found.len() > 1 {
        return Err(usage("this command takes one day"));
    }
    Ok(found)
}

/// The days one selector picks in `year`. With `lenient` (all years), days a
/// year does not have are skipped instead of refused.
fn expand(
    selector: &Days,
    year: u16,
    lenient: bool,
    date: Date,
    count: u8,
) -> Result<Vec<u8>, BefanaError> {
    let wanted: Vec<u8> = match selector {
        Days::One(day) => vec![*day],
        Days::Range(first, last) => (*first..=*last).collect(),
        Days::List(days) => days.clone(),
        Days::All => (1..=count).collect(),
        Days::Latest => match date.latest_unlocked(year, count) {
            Some(day) => vec![day],
            None if lenient => Vec::new(),
            None => {
                let message = format!("nothing in {year} is unlocked yet");
                return Err(BefanaError::new(ErrorKind::Locked, message));
            }
        },
    };
    if !lenient && let Some(day) = wanted.iter().find(|&&day| day > count) {
        return Err(usage(format!("{year} has {count} days, so there is no day {day}")));
    }
    Ok(wanted.into_iter().filter(|&day| day <= count).collect())
}

#[cfg(test)]
mod tests;
