use super::{
    Date, Days, DirMatch, Flags, Parts, Resolved, Scope, Selection, Sources, Spec, Years,
    days_in_year, parse, resolve,
};
use crate::error::{BefanaError, ErrorKind};

const fn date(year: u16, month: u8, day: u8) -> Date {
    Date { year, month, day }
}

/// Outside December, so that the event year is 2025.
const JUNE: Date = date(2026, 6, 1);
/// A December day within the event.
const DEC_5: Date = date(2026, 12, 5);
/// A December day after the last puzzle.
const DEC_20: Date = date(2026, 12, 20);

fn spec(year: Option<u16>, days: Option<Days>, parts: Option<Parts>) -> Spec {
    Spec { year: year.map(Years::One), days, parts, ..Spec::default() }
}

#[test]
fn parses_the_examples_of_spec_2_1() {
    let all_all = Spec { year: Some(Years::All), days: Some(Days::All), ..Spec::default() };
    let cases = [
        ("2024/5.2", spec(Some(2024), Some(Days::One(5)), Some(Parts::Two))),
        ("5.1", spec(None, Some(Days::One(5)), Some(Parts::One))),
        ("5", spec(None, Some(Days::One(5)), None)),
        ("today", Spec { today: true, ..Spec::default() }),
        ("latest", spec(None, Some(Days::Latest), None)),
        ("2024/1-12", spec(Some(2024), Some(Days::Range(1, 12)), None)),
        ("2024/all", spec(Some(2024), Some(Days::All), None)),
        ("all/all", all_all),
        ("2024", Spec { year_only: true, ..spec(Some(2024), None, None) }),
        (".2", spec(None, None, Some(Parts::Two))),
        // Amendment A9 and the rest of the grammar.
        ("2024/", spec(Some(2024), None, None)),
        ("2024/.2", spec(Some(2024), None, Some(Parts::Two))),
        ("7,3,7.1,2", spec(None, Some(Days::List(vec![3, 7])), Some(Parts::Both))),
        ("05.both", spec(None, Some(Days::One(5)), Some(Parts::Both))),
        ("all.1", spec(None, Some(Days::All), Some(Parts::One))),
        ("all", Spec { bare_all: true, ..spec(None, Some(Days::All), None) }),
    ];
    for (text, expected) in cases {
        assert_eq!(parse(text).unwrap(), expected, "{text}");
    }
    let bad = [
        "", "2024.2", "2014", "2014/1", "0", "26", "001", "5-3", "1,3-5", "5.", "5.3", ".",
        "2024/1/2", "Today", "+5", "123",
    ];
    for text in bad {
        let error = parse(text).expect_err(text);
        assert_eq!(error.kind(), ErrorKind::Usage, "{text}");
    }
}

#[test]
fn rendering_then_parsing_gives_the_same_spec() {
    let today = Spec { today: true, ..Spec::default() };
    assert_eq!(parse(&today.to_string()).unwrap(), today);
    let days = [
        None,
        Some(Days::One(1)),
        Some(Days::Range(2, 25)),
        Some(Days::List(vec![1, 9, 12])),
        Some(Days::All),
        Some(Days::Latest),
    ];
    let parts = [None, Some(Parts::One), Some(Parts::Two), Some(Parts::Both)];
    for year in [None, Some(Years::One(2015)), Some(Years::All)] {
        for days in &days {
            for parts in parts {
                let spec = Spec { year, days: days.clone(), parts, ..Spec::default() };
                if spec == Spec::default() {
                    continue;
                }
                // Written without a year, `all` alone is the bare form.
                if year.is_none() && days == &Some(Days::All) && parts.is_none() {
                    continue;
                }
                assert_eq!(parse(&spec.to_string()).unwrap(), spec, "{spec}");
            }
        }
    }
}

fn run(
    target: &str,
    scope: Scope,
    date: Date,
    dir: (Option<u16>, Option<u8>),
    last: Option<(u16, u8)>,
) -> Result<Resolved, BefanaError> {
    let dir = DirMatch { year: dir.0, day: dir.1, lang: None };
    let spec = if target.is_empty() { Spec::default() } else { parse(target)? };
    let days_in = |year| days_in_year(year, None);
    resolve(spec, Flags::default(), scope, Sources { date, dir: &dir, last, days_in: &days_in })
}

fn days_of(resolved: Resolved) -> Vec<(u16, u8)> {
    match resolved.selection {
        Selection::Days(days) => days,
        Selection::Years(years) => panic!("got years {years:?}"),
    }
}

#[test]
fn omitted_year_and_day_follow_the_order_of_the_rules() {
    let none = (None, None);
    let cases = [
        // Written fields beat the directory, which beats today and the last target.
        ("2020/3", DEC_5, (Some(2021), Some(4)), Some((2022, 6)), (2020, 3)),
        ("", DEC_5, (Some(2021), Some(4)), Some((2022, 6)), (2021, 4)),
        ("", DEC_5, none, Some((2022, 6)), (2026, 5)),
        ("", JUNE, none, Some((2022, 6)), (2022, 6)),
        ("today", DEC_5, none, None, (2026, 5)),
        ("9", DEC_5, none, None, (2026, 9)),
        ("9", JUNE, none, Some((2022, 6)), (2022, 9)),
        // Amendment A9: today and the last target only for their own year.
        ("2020/", DEC_5, none, Some((2020, 7)), (2020, 7)),
        ("", DEC_5, (Some(2026), None), Some((2022, 6)), (2026, 5)),
        // After the last day, today supplies nothing on its own.
        ("", DEC_20, none, Some((2022, 6)), (2022, 6)),
        ("3", DEC_20, none, Some((2022, 6)), (2026, 3)),
        ("latest", DEC_20, none, Some((2022, 6)), (2026, 12)),
        ("latest", DEC_5, none, None, (2026, 5)),
        ("latest", JUNE, none, None, (2025, 12)),
        ("latest", JUNE, (Some(2019), None), None, (2019, 25)),
    ];
    for (target, date, dir, last, expected) in cases {
        let got = days_of(run(target, Scope::Day, date, dir, last).unwrap());
        assert_eq!(got, [expected], "{target:?} on {date:?}, dir {dir:?}, last {last:?}");
    }
}

#[test]
fn batches_expand_in_order() {
    let batch = |target| days_of(run(target, Scope::DayBatch, JUNE, (None, None), None).unwrap());
    assert_eq!(batch("2024/3,1,2"), [(2024, 1), (2024, 2), (2024, 3)]);
    assert_eq!(batch("2025/all").len(), 12);
    assert_eq!(batch("all/all").len(), 10 * 25 + 12);
    // A9: years that lack the day are skipped.
    assert_eq!(batch("all/20").len(), 10);
}

#[test]
fn year_scope_uses_the_directory_year_else_the_event_year() {
    let years = |target, dir| {
        let resolved = run(target, Scope::YearBatch, JUNE, (dir, None), Some((2016, 1))).unwrap();
        match resolved.selection {
            Selection::Years(years) => years,
            Selection::Days(days) => panic!("got days {days:?}"),
        }
    };
    assert_eq!(years("", None), [2025]);
    assert_eq!(years("", Some(2019)), [2019]);
    assert_eq!(years("2020", Some(2019)), [2020]);
    assert_eq!(years("all", None).len(), 11);
    let open = run("2024", Scope::DayOrYear, JUNE, (None, None), None).unwrap();
    assert_eq!(open.selection, Selection::Years(vec![2024]));
}

#[test]
fn unfit_targets_are_refused() {
    let cases = [
        ("", Scope::Day, ErrorKind::Usage),
        ("5", Scope::Day, ErrorKind::Usage),
        ("2024", Scope::Day, ErrorKind::Usage),
        ("2025/13", Scope::Day, ErrorKind::Usage),
        ("2025/1-13", Scope::DayBatch, ErrorKind::Usage),
        ("2024/1-2", Scope::Day, ErrorKind::Usage),
        ("2024/today", Scope::Day, ErrorKind::Usage),
        ("2026/latest", Scope::Day, ErrorKind::Locked),
        ("2024/1", Scope::YearBatch, ErrorKind::Usage),
        ("all", Scope::Year, ErrorKind::Usage),
    ];
    for (target, scope, kind) in cases {
        let error = run(target, scope, JUNE, (None, None), None).expect_err(target);
        assert_eq!(error.kind(), kind, "{target} {scope:?}: {error}");
    }
    let late = run("today", Scope::Day, DEC_20, (None, None), None).unwrap_err();
    assert_eq!(late.kind(), ErrorKind::Usage);
}

#[test]
fn flags_override_the_same_field_and_say_so() {
    let dir = DirMatch { lang: Some("rust".to_owned()), ..DirMatch::default() };
    let days_in = |year| days_in_year(year, (year == 2026).then_some(3));
    let sources = Sources { date: JUNE, dir: &dir, last: None, days_in: &days_in };
    let flags = Flags { year: Some("2023"), day: Some("5"), part: Some("2") };
    let got = resolve(parse("2024/5.1").unwrap(), flags, Scope::Day, sources).unwrap();
    assert_eq!(got.selection, Selection::Days(vec![(2023, 5)]));
    assert_eq!(got.parts, Some(Parts::Two));
    assert_eq!(got.overridden, ["year", "part"]);
    assert_eq!(got.lang.as_deref(), Some("rust"));
    // `[years]` overrides the built-in count.
    let short = resolve(parse("2026/4").unwrap(), Flags::default(), Scope::Day, sources);
    assert_eq!(short.unwrap_err().kind(), ErrorKind::Usage);
}

#[test]
fn a_year_flag_narrows_a_bare_all() {
    let dir = DirMatch::default();
    let days_in = |year| days_in_year(year, None);
    let sources = Sources { date: JUNE, dir: &dir, last: None, days_in: &days_in };
    let all = |year, scope| {
        let flags = Flags { year: Some(year), ..Flags::default() };
        resolve(parse("all").unwrap(), flags, scope, sources).unwrap()
    };
    for scope in [Scope::Year, Scope::YearBatch] {
        let got = all("2023", scope);
        assert_eq!(got.selection, Selection::Years(vec![2023]), "{scope:?}");
        assert_eq!(got.overridden, ["year"], "{scope:?}");
    }
    // `--year all` only repeats the target.
    assert_eq!(all("all", Scope::YearBatch).overridden, Vec::<&str>::new());
    // On a day command `all` means days, so the flag replaces nothing.
    let days = all("2023", Scope::DayBatch);
    assert_eq!(days.overridden, Vec::<&str>::new());
    assert_eq!(days_of(days).len(), 25);
}

#[test]
fn today_is_a_whole_target_that_only_the_clock_fills() {
    // A directory and a last target that both name something else.
    let dir = DirMatch { year: Some(2023), day: Some(2), lang: None };
    let days_in = |year| days_in_year(year, None);
    let at = |date, target: &str, flags, scope| {
        let sources = Sources { date, dir: &dir, last: Some((2022, 6)), days_in: &days_in };
        resolve(parse(target)?, flags, scope, sources)
    };
    let none = Flags::default();
    for scope in [Scope::Day, Scope::DayBatch, Scope::DayOrYear, Scope::DayOrYearBatch] {
        assert_eq!(days_of(at(DEC_5, "today", none, scope).unwrap()), [(2026, 5)], "{scope:?}");
    }
    let part = Flags { part: Some("1"), ..none };
    let got = at(DEC_5, "today", part, Scope::Day).unwrap();
    assert_eq!(got.parts, Some(Parts::One));
    assert_eq!(days_of(got), [(2026, 5)]);

    let refused = |target, flags| {
        let error = at(DEC_5, target, flags, Scope::Day).expect_err(target);
        assert_eq!(error.kind(), ErrorKind::Usage, "{target} {flags:?}");
        assert_eq!(error.to_string(), "use \"today\" on its own", "{target} {flags:?}");
    };
    for target in ["2023/today", "2026/today", "all/today", "today.1", "today.both", "1,today"] {
        refused(target, none);
    }
    // Even a flag that agrees with the clock.
    refused("today", Flags { year: Some("2026"), ..none });
    refused("today", Flags { day: Some("5"), ..none });
    refused("2026/5", Flags { day: Some("today"), ..none });

    for date in [JUNE, DEC_20] {
        let error = at(date, "today", none, Scope::Day).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Usage, "{date:?}");
    }
}

#[test]
fn a_day_flag_replaces_a_different_written_day() {
    let dir = DirMatch::default();
    let days_in = |year| days_in_year(year, None);
    let sources = Sources { date: JUNE, dir: &dir, last: None, days_in: &days_in };
    let flags = Flags { day: Some("5"), ..Flags::default() };
    let got = resolve(parse("2024/4").unwrap(), flags, Scope::Day, sources).unwrap();
    assert_eq!(got.overridden, ["day"]);
    assert_eq!(days_of(got), [(2024, 5)]);
}

#[test]
fn the_last_target_gives_no_day_for_another_year() {
    let error = run("2024/", Scope::Day, JUNE, (None, None), Some((2022, 6))).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Usage);
    assert_eq!(error.to_string(), "cannot infer YEAR/DAY; pass a target");
}
