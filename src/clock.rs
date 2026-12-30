//! The clock and the puzzle unlock times (spec §2.5 and §13.4).

use std::time::Instant;

use jiff::civil;
use jiff::tz::Offset;
use jiff::{SignedDuration, Timestamp};

use crate::error::{BefanaError, ErrorKind};
use crate::target::Date;
use crate::workspace::Env;

/// Puzzles unlock at midnight in this fixed zone, whatever the local one is.
const UNLOCK_OFFSET: Offset = Offset::constant(-5);

/// Sets the current time, for tests.
const OVERRIDE: &str = "BEFANA_NOW";

/// A source of the current time.
pub trait Clock {
    /// The current instant.
    fn now(&self) -> Timestamp;
}

/// The system clock, or one that started at `BEFANA_NOW` and advances in real
/// time.
#[derive(Clone, Copy, Debug)]
pub struct SystemClock {
    start: Option<(Timestamp, Instant)>,
}

impl SystemClock {
    /// Reads `BEFANA_NOW`.
    ///
    /// # Errors
    ///
    /// Returns a configuration error when it is set but is not an RFC 3339
    /// time with an offset.
    pub fn from_env(env: Env<'_>) -> Result<Self, BefanaError> {
        let Some(value) = env(OVERRIDE).filter(|value| !value.is_empty()) else {
            return Ok(Self { start: None });
        };
        let parsed = value.to_str().and_then(|text| text.parse::<Timestamp>().ok());
        let start = parsed.ok_or_else(|| {
            let message = format!("{OVERRIDE} is not a time such as 2026-12-01T00:00:00-05:00");
            BefanaError::new(ErrorKind::Config, message)
        })?;
        Ok(Self { start: Some((start, Instant::now())) })
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        let Some((start, since)) = self.start else { return Timestamp::now() };
        let elapsed = SignedDuration::try_from(since.elapsed()).unwrap_or(SignedDuration::MAX);
        start.checked_add(elapsed).unwrap_or(Timestamp::MAX)
    }
}

/// The date in the unlock zone.
#[must_use]
pub fn unlock_date(at: Timestamp) -> Date {
    let local = UNLOCK_OFFSET.to_datetime(at);
    Date {
        year: u16::try_from(local.year()).unwrap_or_default(),
        month: u8::try_from(local.month()).unwrap_or_default(),
        day: u8::try_from(local.day()).unwrap_or_default(),
    }
}

/// When the puzzle of December `day` unlocks: 00:00 UTC−05:00. `None` for a
/// date that does not exist.
#[must_use]
pub fn unlock_time(year: u16, day: u8) -> Option<Timestamp> {
    let day = civil::Date::new(i16::try_from(year).ok()?, 12, i8::try_from(day).ok()?).ok()?;
    let midnight = day.at(0, 0, 0, 0);
    UNLOCK_OFFSET.to_timestamp(midnight).ok()
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use jiff::Timestamp;

    use super::{Clock as _, SystemClock, unlock_date, unlock_time};
    use crate::error::ErrorKind;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[test]
    fn puzzles_unlock_at_midnight_utc_minus_5() {
        assert_eq!(unlock_time(2026, 1).unwrap(), at("2026-12-01T05:00:00Z"));
        assert_eq!(unlock_time(2015, 25).unwrap(), at("2015-12-25T05:00:00Z"));
        assert_eq!(unlock_time(2026, 32), None);
    }

    #[test]
    fn the_date_and_event_year_turn_over_in_the_unlock_zone() {
        let cases = [
            ("2026-12-01T04:59:59Z", (2026, 11, 30), 2025),
            ("2026-12-01T05:00:00Z", (2026, 12, 1), 2026),
            ("2027-01-01T04:59:59Z", (2026, 12, 31), 2026),
            ("2027-01-01T05:00:00Z", (2027, 1, 1), 2026),
        ];
        for (instant, expected, event_year) in cases {
            let date = unlock_date(at(instant));
            assert_eq!((date.year, date.month, date.day), expected, "{instant}");
            assert_eq!(date.event_year(), event_year, "{instant}");
        }
    }

    #[test]
    fn befana_now_sets_a_clock_that_advances() {
        let env = |value: &'static str| move |_: &str| Some(OsString::from(value));
        let clock = SystemClock::from_env(&env("2026-12-01T00:00:00-05:00")).unwrap();
        let first = clock.now();
        let start = at("2026-12-01T05:00:00Z");
        assert!(first >= start && first.duration_since(start).as_secs() < 60);
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(clock.now() > first);

        for bad in ["tomorrow", "2026-12-01T00:00:00"] {
            let error = SystemClock::from_env(&env(bad)).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::Config, "{bad}");
        }
        let unset = SystemClock::from_env(&|_| None).unwrap();
        assert!(unset.now() > at("2026-01-01T00:00:00Z"));
    }
}
