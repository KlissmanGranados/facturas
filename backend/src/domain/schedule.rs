//! Generic recurring schedule: a frequency, a local wall-clock time and a
//! timezone, and the computation of the next run instant. Shared by the
//! backup scheduler and the recurring invoices.

use chrono::{
    DateTime, Datelike, Duration, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc,
    Weekday,
};
use chrono_tz::Tz;

/// No schedule needs more days than a month plus a spare to find a run.
const SEARCH_DAYS: i64 = 40;
/// DST gaps are at most a few hours long.
const MAX_GAP_MINUTES: i64 = 24 * 60;
/// Days between two biweekly runs.
const BIWEEKLY_DAYS: i64 = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frequency {
    Daily,
    Weekly(Weekday),
    /// Day of the month, 1..=31. A day the month lacks (29-31) runs on the
    /// month's last day.
    Monthly(u32),
    /// Every 14 days counted from `anchor`, which is itself a run day. Dates
    /// before the anchor never match.
    Biweekly {
        anchor: NaiveDate,
    },
}

impl Frequency {
    pub fn matches(self, date: NaiveDate) -> bool {
        match self {
            Self::Daily => true,
            Self::Weekly(weekday) => date.weekday() == weekday,
            Self::Monthly(day) => date.day() == day.min(last_day_of_month(date)),
            Self::Biweekly { anchor } => {
                let elapsed = date.signed_duration_since(anchor).num_days();
                elapsed >= 0 && elapsed % BIWEEKLY_DAYS == 0
            }
        }
    }
}

fn last_day_of_month(date: NaiveDate) -> u32 {
    let (year, month) = if date.month() == 12 {
        (date.year() + 1, 1)
    } else {
        (date.year(), date.month() + 1)
    };
    NaiveDate::from_ymd_opt(year, month, 1)
        .and_then(|first| first.pred_opt())
        .map_or(28, |last| last.day())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Schedule {
    pub frequency: Frequency,
    /// Local wall-clock time of the run.
    pub time: NaiveTime,
    pub timezone: Tz,
}

impl Schedule {
    /// The first scheduled local instant strictly after `now`. A local time
    /// skipped by a DST change runs at the first valid instant after the gap;
    /// an ambiguous one runs the first time.
    pub fn next_run_after(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let first_day = now.with_timezone(&self.timezone).date_naive();
        (0..SEARCH_DAYS)
            .filter_map(|offset| first_day.checked_add_signed(Duration::days(offset)))
            .filter(|date| self.frequency.matches(*date))
            .filter_map(|date| self.instant_on(date))
            .find(|instant| *instant > now)
    }

    fn instant_on(&self, date: NaiveDate) -> Option<DateTime<Utc>> {
        let wanted = date.and_time(self.time);
        (0..=MAX_GAP_MINUTES).find_map(|minutes| {
            let local: NaiveDateTime = wanted + Duration::minutes(minutes);
            match self.timezone.from_local_datetime(&local) {
                LocalResult::Single(instant) => Some(instant.with_timezone(&Utc)),
                LocalResult::Ambiguous(first, _) => Some(first.with_timezone(&Utc)),
                LocalResult::None => None,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
    }

    fn schedule(frequency: Frequency, time: (u32, u32), timezone: &str) -> Schedule {
        Schedule {
            frequency,
            time: NaiveTime::from_hms_opt(time.0, time.1, 0).unwrap(),
            timezone: timezone.parse().unwrap(),
        }
    }

    #[test]
    fn monthly_day_31_clamps_to_the_last_day_of_short_months() {
        let monthly = schedule(Frequency::Monthly(31), (0, 30), "UTC");
        // February 2026 has 28 days, 2028 is a leap year with 29.
        assert_eq!(
            monthly.next_run_after(utc(2026, 2, 1, 0, 0)),
            Some(utc(2026, 2, 28, 0, 30))
        );
        assert_eq!(
            monthly.next_run_after(utc(2028, 2, 1, 0, 0)),
            Some(utc(2028, 2, 29, 0, 30))
        );
        // 30-day month, then the 31st when the month has it.
        assert_eq!(
            monthly.next_run_after(utc(2026, 4, 1, 0, 0)),
            Some(utc(2026, 4, 30, 0, 30))
        );
        assert_eq!(
            monthly.next_run_after(utc(2026, 4, 30, 1, 0)),
            Some(utc(2026, 5, 31, 0, 30))
        );
    }

    #[test]
    fn monthly_day_30_runs_on_the_30th_and_clamps_only_in_february() {
        let monthly = schedule(Frequency::Monthly(30), (0, 30), "UTC");
        assert_eq!(
            monthly.next_run_after(utc(2026, 1, 1, 0, 0)),
            Some(utc(2026, 1, 30, 0, 30))
        );
        assert_eq!(
            monthly.next_run_after(utc(2026, 1, 30, 1, 0)),
            Some(utc(2026, 2, 28, 0, 30))
        );
    }

    #[test]
    fn biweekly_runs_every_14_days_from_the_anchor() {
        let anchor = NaiveDate::from_ymd_opt(2026, 3, 2).unwrap();
        let biweekly = schedule(Frequency::Biweekly { anchor }, (2, 0), "UTC");
        // Before the anchor: the first run is the anchor day itself.
        assert_eq!(
            biweekly.next_run_after(utc(2026, 2, 20, 0, 0)),
            Some(utc(2026, 3, 2, 2, 0))
        );
        assert_eq!(
            biweekly.next_run_after(utc(2026, 3, 2, 2, 0)),
            Some(utc(2026, 3, 16, 2, 0))
        );
        assert_eq!(
            biweekly.next_run_after(utc(2026, 3, 16, 2, 0)),
            Some(utc(2026, 3, 30, 2, 0))
        );
        // Crosses a year boundary keeping the 14 day cadence.
        assert_eq!(
            biweekly.next_run_after(utc(2026, 12, 15, 0, 0)),
            Some(utc(2026, 12, 21, 2, 0))
        );
    }

    #[test]
    fn dst_gap_runs_at_the_first_valid_instant_for_any_frequency() {
        // New York skipped 02:00-03:00 on 2026-03-08: 02:30 runs at 03:00 EDT.
        let anchor = NaiveDate::from_ymd_opt(2026, 3, 8).unwrap();
        for frequency in [
            Frequency::Daily,
            Frequency::Monthly(8),
            Frequency::Biweekly { anchor },
        ] {
            let schedule = schedule(frequency, (2, 30), "America/New_York");
            assert_eq!(
                schedule.next_run_after(utc(2026, 3, 8, 0, 0)),
                Some(utc(2026, 3, 8, 7, 0)),
                "{frequency:?}"
            );
        }
    }
}
