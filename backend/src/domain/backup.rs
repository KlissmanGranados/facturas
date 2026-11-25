//! Server backups: the schedule and its next-run computation, the backup
//! record and the rotation rule.

use chrono::{
    DateTime, Datelike, Duration, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc,
    Weekday,
};
use chrono_tz::Tz;

use super::error::{DomainResult, ErrorCode, Failure};

pub const MIN_RETENTION: i32 = 1;
pub const MAX_RETENTION: i32 = 365;
pub const DEFAULT_RETENTION: i32 = 7;
pub const MAX_DAY_OF_MONTH: u32 = 28;
pub const DEFAULT_TIMEZONE: &str = "America/Caracas";
const DEFAULT_HOUR: u32 = 2;
const TIME_FORMAT: &str = "%H:%M";
const TIME_LENGTH: usize = 5;
/// Backup archives are named after their creation instant and id.
const FILE_STAMP_FORMAT: &str = "%Y%m%dT%H%M%SZ";
/// No schedule needs more days than a month plus a spare to find a run.
const SEARCH_DAYS: i64 = 40;
/// DST gaps are at most a few hours long.
const MAX_GAP_MINUTES: i64 = 24 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupFrequency {
    Daily,
    Weekly(Weekday),
    /// Day of the month, 1..=28 so every month has it.
    Monthly(u32),
}

impl BackupFrequency {
    pub fn name(self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Weekly(_) => "weekly",
            Self::Monthly(_) => "monthly",
        }
    }

    pub fn weekday(self) -> Option<Weekday> {
        match self {
            Self::Weekly(weekday) => Some(weekday),
            _ => None,
        }
    }

    pub fn day_of_month(self) -> Option<u32> {
        match self {
            Self::Monthly(day) => Some(day),
            _ => None,
        }
    }

    /// Builds the frequency from its stored or submitted parts.
    pub fn parse(
        name: &str,
        weekday: Option<&str>,
        day_of_month: Option<i32>,
    ) -> DomainResult<Self> {
        match name.trim().to_lowercase().as_str() {
            "daily" => Ok(Self::Daily),
            "weekly" => {
                let weekday = weekday
                    .map(|value| value.trim().to_lowercase())
                    .and_then(|value| parse_weekday(&value))
                    .ok_or(ErrorCode::BackupWeekdayInvalid)?;
                Ok(Self::Weekly(weekday))
            }
            "monthly" => {
                let day = day_of_month
                    .and_then(|day| u32::try_from(day).ok())
                    .filter(|day| (1..=MAX_DAY_OF_MONTH).contains(day))
                    .ok_or(ErrorCode::BackupDayOfMonthInvalid)?;
                Ok(Self::Monthly(day))
            }
            _ => Err(ErrorCode::BackupFrequencyInvalid.into()),
        }
    }

    fn matches(self, date: NaiveDate) -> bool {
        match self {
            Self::Daily => true,
            Self::Weekly(weekday) => date.weekday() == weekday,
            Self::Monthly(day) => date.day() == day,
        }
    }
}

pub fn weekday_name(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Mon => "monday",
        Weekday::Tue => "tuesday",
        Weekday::Wed => "wednesday",
        Weekday::Thu => "thursday",
        Weekday::Fri => "friday",
        Weekday::Sat => "saturday",
        Weekday::Sun => "sunday",
    }
}

fn parse_weekday(name: &str) -> Option<Weekday> {
    [
        Weekday::Mon,
        Weekday::Tue,
        Weekday::Wed,
        Weekday::Thu,
        Weekday::Fri,
        Weekday::Sat,
        Weekday::Sun,
    ]
    .into_iter()
    .find(|weekday| weekday_name(*weekday) == name)
}

/// Raw schedule as submitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupScheduleInput {
    pub enabled: bool,
    pub frequency: String,
    pub weekday: Option<String>,
    pub day_of_month: Option<i32>,
    pub time: String,
    pub timezone: String,
    pub retention: i32,
}

impl BackupScheduleInput {
    pub fn prepare(&self) -> DomainResult<BackupSchedule> {
        let frequency =
            BackupFrequency::parse(&self.frequency, self.weekday.as_deref(), self.day_of_month)?;
        let time = parse_time(&self.time)?;
        let timezone = self
            .timezone
            .trim()
            .parse::<Tz>()
            .map_err(|_| Failure::new(ErrorCode::BackupTimezoneInvalid))?;
        if !(MIN_RETENTION..=MAX_RETENTION).contains(&self.retention) {
            return Err(ErrorCode::BackupRetentionInvalid.into());
        }
        Ok(BackupSchedule {
            enabled: self.enabled,
            frequency,
            time,
            timezone,
            retention: self.retention,
        })
    }
}

/// Strict `HH:MM`.
pub fn parse_time(value: &str) -> DomainResult<NaiveTime> {
    let value = value.trim();
    if value.len() != TIME_LENGTH {
        return Err(ErrorCode::BackupTimeInvalid.into());
    }
    NaiveTime::parse_from_str(value, TIME_FORMAT)
        .map_err(|_| Failure::new(ErrorCode::BackupTimeInvalid))
}

pub fn format_time(time: NaiveTime) -> String {
    time.format(TIME_FORMAT).to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupSchedule {
    pub enabled: bool,
    pub frequency: BackupFrequency,
    /// Local wall-clock time of the run.
    pub time: NaiveTime,
    pub timezone: Tz,
    /// How many succeeded scheduled backups rotation keeps.
    pub retention: i32,
}

impl Default for BackupSchedule {
    fn default() -> Self {
        Self {
            enabled: false,
            frequency: BackupFrequency::Daily,
            time: NaiveTime::from_hms_opt(DEFAULT_HOUR, 0, 0).expect("valid default time"),
            timezone: DEFAULT_TIMEZONE.parse().expect("valid default timezone"),
            retention: DEFAULT_RETENTION,
        }
    }
}

impl BackupSchedule {
    /// The persisted next run after saving `self` over `current` at `now`:
    /// cleared while disabled; kept when only retention changed on an enabled
    /// schedule (unless there was none); computed from `now` otherwise.
    pub fn next_run_when_saved(
        &self,
        current: &BackupSettings,
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        if !self.enabled {
            None
        } else if current.schedule.enabled && self.same_timing(&current.schedule) {
            current.next_run_at.or_else(|| self.next_run_after(now))
        } else {
            self.next_run_after(now)
        }
    }

    /// Whether both schedules run at the same moments (retention aside).
    fn same_timing(&self, other: &BackupSchedule) -> bool {
        self.frequency == other.frequency
            && self.time == other.time
            && self.timezone == other.timezone
    }

    /// The first scheduled local instant strictly after `now`, or `None`
    /// while disabled. A local time skipped by a DST change runs at the first
    /// valid instant after the gap; an ambiguous one runs the first time.
    pub fn next_run_after(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        if !self.enabled {
            return None;
        }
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

/// Settings as stored: the schedule plus the persisted next run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BackupSettings {
    pub schedule: BackupSchedule,
    pub next_run_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupKind {
    Manual,
    Scheduled,
}

impl BackupKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Scheduled => "scheduled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "manual" => Some(Self::Manual),
            "scheduled" => Some(Self::Scheduled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
}

impl BackupStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "running" => Some(Self::Running),
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }

    /// Queued or being written: at most one backup is in this state.
    pub fn is_active(self) -> bool {
        matches!(self, Self::Pending | Self::Running)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    pub id: i64,
    pub kind: BackupKind,
    pub status: BackupStatus,
    pub file_name: Option<String>,
    pub size_bytes: Option<i64>,
    pub sha256: Option<String>,
    pub error: Option<String>,
    pub created_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

/// File name of a finished archive, unique through the id.
pub fn backup_file_name(created: DateTime<Utc>, id: i64) -> String {
    format!("backup-{}-{id}.tar.gz", created.format(FILE_STAMP_FORMAT))
}

/// Rows rotation deletes: scheduled backups only, never manual ones. Keeps
/// the `keep` newest succeeded; deletes older succeeded ones and failed ones
/// older than the oldest kept. Queued and running backups are never touched.
pub fn backups_to_prune(backups: &[Backup], keep: usize) -> Vec<i64> {
    let mut scheduled: Vec<&Backup> = backups
        .iter()
        .filter(|backup| backup.kind == BackupKind::Scheduled)
        .collect();
    scheduled.sort_by_key(|backup| std::cmp::Reverse((backup.created_at, backup.id)));
    let oldest_kept = scheduled
        .iter()
        .filter(|backup| backup.status == BackupStatus::Succeeded)
        .take(keep)
        .last()
        .map(|backup| (backup.created_at, backup.id));
    let Some(oldest_kept) = oldest_kept else {
        return Vec::new();
    };
    scheduled
        .into_iter()
        .filter(|backup| (backup.created_at, backup.id) < oldest_kept)
        .filter(|backup| !backup.status.is_active())
        .map(|backup| backup.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::BackupKind::{Manual, Scheduled};
    use super::BackupStatus::{Failed, Pending, Running, Succeeded};
    use super::*;

    fn utc(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
    }

    fn schedule(frequency: BackupFrequency, time: &str, timezone: &str) -> BackupSchedule {
        BackupSchedule {
            enabled: true,
            frequency,
            time: parse_time(time).unwrap(),
            timezone: timezone.parse().unwrap(),
            retention: 7,
        }
    }

    fn input() -> BackupScheduleInput {
        BackupScheduleInput {
            enabled: true,
            frequency: "daily".into(),
            weekday: None,
            day_of_month: None,
            time: "02:00".into(),
            timezone: "America/Caracas".into(),
            retention: 7,
        }
    }

    fn rejected(input: BackupScheduleInput) -> ErrorCode {
        input.prepare().unwrap_err().code
    }

    #[test]
    fn defaults_are_disabled_daily_at_two_in_caracas_keeping_seven() {
        let schedule = BackupSchedule::default();
        assert!(!schedule.enabled);
        assert_eq!(schedule.frequency, BackupFrequency::Daily);
        assert_eq!(format_time(schedule.time), "02:00");
        assert_eq!(schedule.timezone.name(), "America/Caracas");
        assert_eq!(schedule.retention, 7);
    }

    #[test]
    fn prepare_accepts_every_frequency() {
        assert_eq!(input().prepare().unwrap().frequency, BackupFrequency::Daily);
        let weekly = BackupScheduleInput {
            frequency: "weekly".into(),
            weekday: Some("Friday".into()),
            ..input()
        };
        assert_eq!(
            weekly.prepare().unwrap().frequency,
            BackupFrequency::Weekly(Weekday::Fri)
        );
        let monthly = BackupScheduleInput {
            frequency: "monthly".into(),
            day_of_month: Some(28),
            ..input()
        };
        assert_eq!(
            monthly.prepare().unwrap().frequency,
            BackupFrequency::Monthly(28)
        );
    }

    #[test]
    fn prepare_rejects_each_invalid_part_with_its_own_code() {
        let bad = |frequency: &str, weekday: Option<&str>, day: Option<i32>| BackupScheduleInput {
            frequency: frequency.into(),
            weekday: weekday.map(str::to_string),
            day_of_month: day,
            ..input()
        };
        assert_eq!(
            rejected(bad("hourly", None, None)),
            ErrorCode::BackupFrequencyInvalid
        );
        assert_eq!(
            rejected(bad("weekly", None, None)),
            ErrorCode::BackupWeekdayInvalid
        );
        assert_eq!(
            rejected(bad("weekly", Some("funday"), None)),
            ErrorCode::BackupWeekdayInvalid
        );
        for day in [None, Some(0), Some(29)] {
            assert_eq!(
                rejected(bad("monthly", None, day)),
                ErrorCode::BackupDayOfMonthInvalid
            );
        }
        for time in ["", "24:00", "2:00", "02:60", "0200", "02:00:00"] {
            let invalid = BackupScheduleInput {
                time: time.into(),
                ..input()
            };
            assert_eq!(rejected(invalid), ErrorCode::BackupTimeInvalid, "{time}");
        }
        let timezone = BackupScheduleInput {
            timezone: "Mars/Olympus".into(),
            ..input()
        };
        assert_eq!(rejected(timezone), ErrorCode::BackupTimezoneInvalid);
        for retention in [0, 366, -1] {
            let invalid = BackupScheduleInput {
                retention,
                ..input()
            };
            assert_eq!(rejected(invalid), ErrorCode::BackupRetentionInvalid);
        }
        for retention in [1, 365] {
            let valid = BackupScheduleInput {
                retention,
                ..input()
            };
            assert!(valid.prepare().is_ok());
        }
    }

    #[test]
    fn disabled_schedule_never_runs() {
        let disabled = BackupSchedule::default();
        assert_eq!(disabled.next_run_after(utc(2026, 1, 1, 0, 0)), None);
    }

    #[test]
    fn daily_runs_today_before_the_time_and_tomorrow_after_it() {
        // Caracas is UTC-4 all year: 02:00 local is 06:00 UTC.
        let daily = schedule(BackupFrequency::Daily, "02:00", "America/Caracas");
        assert_eq!(
            daily.next_run_after(utc(2026, 3, 10, 5, 0)),
            Some(utc(2026, 3, 10, 6, 0))
        );
        assert_eq!(
            daily.next_run_after(utc(2026, 3, 10, 7, 0)),
            Some(utc(2026, 3, 11, 6, 0))
        );
    }

    #[test]
    fn the_run_instant_itself_is_not_after_now() {
        let daily = schedule(BackupFrequency::Daily, "02:00", "America/Caracas");
        assert_eq!(
            daily.next_run_after(utc(2026, 3, 10, 6, 0)),
            Some(utc(2026, 3, 11, 6, 0))
        );
    }

    #[test]
    fn local_date_decides_the_day_not_the_utc_date() {
        // 01:00 UTC on the 11th is still the 10th at 21:00 in Caracas.
        let daily = schedule(BackupFrequency::Daily, "22:00", "America/Caracas");
        assert_eq!(
            daily.next_run_after(utc(2026, 3, 11, 1, 0)),
            Some(utc(2026, 3, 11, 2, 0))
        );
    }

    #[test]
    fn weekly_waits_for_the_weekday_and_wraps_the_week() {
        // 2026-03-10 is a Tuesday.
        let friday = schedule(
            BackupFrequency::Weekly(Weekday::Fri),
            "02:00",
            "America/Caracas",
        );
        assert_eq!(
            friday.next_run_after(utc(2026, 3, 10, 0, 0)),
            Some(utc(2026, 3, 13, 6, 0))
        );
        let monday = schedule(
            BackupFrequency::Weekly(Weekday::Mon),
            "02:00",
            "America/Caracas",
        );
        assert_eq!(
            monday.next_run_after(utc(2026, 3, 10, 0, 0)),
            Some(utc(2026, 3, 16, 6, 0))
        );
        // Right after this week's Friday run it moves to the next Friday.
        assert_eq!(
            friday.next_run_after(utc(2026, 3, 13, 6, 1)),
            Some(utc(2026, 3, 20, 6, 0))
        );
    }

    #[test]
    fn monthly_handles_day_28_and_month_and_year_rollover() {
        let monthly = schedule(BackupFrequency::Monthly(28), "02:00", "America/Caracas");
        assert_eq!(
            monthly.next_run_after(utc(2026, 2, 27, 0, 0)),
            Some(utc(2026, 2, 28, 6, 0))
        );
        assert_eq!(
            monthly.next_run_after(utc(2026, 2, 28, 7, 0)),
            Some(utc(2026, 3, 28, 6, 0))
        );
        assert_eq!(
            monthly.next_run_after(utc(2026, 12, 28, 7, 0)),
            Some(utc(2027, 1, 28, 6, 0))
        );
        let first = schedule(BackupFrequency::Monthly(1), "00:30", "UTC");
        assert_eq!(
            first.next_run_after(utc(2026, 12, 31, 12, 0)),
            Some(utc(2027, 1, 1, 0, 30))
        );
    }

    #[test]
    fn dst_gap_runs_at_the_first_valid_instant() {
        // New York skipped 02:00-03:00 on 2026-03-08 (EST -5 to EDT -4):
        // 02:30 does not exist, so the run happens at 03:00 EDT = 07:00 UTC.
        let daily = schedule(BackupFrequency::Daily, "02:30", "America/New_York");
        assert_eq!(
            daily.next_run_after(utc(2026, 3, 8, 0, 0)),
            Some(utc(2026, 3, 8, 7, 0))
        );
        // The day before, 02:30 EST is 07:30 UTC; the day after, 06:30 UTC.
        assert_eq!(
            daily.next_run_after(utc(2026, 3, 7, 0, 0)),
            Some(utc(2026, 3, 7, 7, 30))
        );
        assert_eq!(
            daily.next_run_after(utc(2026, 3, 8, 8, 0)),
            Some(utc(2026, 3, 9, 6, 30))
        );
    }

    #[test]
    fn dst_overlap_runs_the_first_occurrence() {
        // 2026-11-01 01:30 happens twice in New York; the first is EDT
        // (-4) = 05:30 UTC.
        let daily = schedule(BackupFrequency::Daily, "01:30", "America/New_York");
        assert_eq!(
            daily.next_run_after(utc(2026, 11, 1, 0, 0)),
            Some(utc(2026, 11, 1, 5, 30))
        );
    }

    #[test]
    fn file_name_embeds_the_instant_and_the_id() {
        assert_eq!(
            backup_file_name(utc(2026, 11, 25, 6, 5), 42),
            "backup-20261125T060500Z-42.tar.gz"
        );
    }

    fn backup(id: i64, kind: BackupKind, status: BackupStatus, day: u32) -> Backup {
        Backup {
            id,
            kind,
            status,
            file_name: None,
            size_bytes: None,
            sha256: None,
            error: None,
            created_by: None,
            created_at: utc(2026, 1, day, 6, 0),
            started_at: None,
            finished_at: None,
        }
    }

    fn sorted(mut ids: Vec<i64>) -> Vec<i64> {
        ids.sort_unstable();
        ids
    }

    #[test]
    fn rotation_keeps_the_newest_succeeded_scheduled() {
        let all: Vec<Backup> = (1..=5)
            .map(|day| backup(i64::from(day), Scheduled, Succeeded, day))
            .collect();
        assert_eq!(sorted(backups_to_prune(&all, 2)), vec![1, 2, 3]);
        assert!(backups_to_prune(&all, 5).is_empty());
        assert!(backups_to_prune(&all, 10).is_empty());
    }

    #[test]
    fn rotation_never_selects_manual_backups() {
        let all = vec![
            backup(1, Manual, Succeeded, 1),
            backup(2, Manual, Failed, 1),
            backup(3, Scheduled, Succeeded, 2),
            backup(4, Scheduled, Succeeded, 3),
        ];
        assert_eq!(backups_to_prune(&all, 1), vec![3]);
    }

    #[test]
    fn rotation_drops_failed_rows_only_older_than_the_oldest_kept() {
        let all = vec![
            backup(1, Scheduled, Failed, 1),
            backup(2, Scheduled, Succeeded, 2),
            backup(3, Scheduled, Failed, 3),
            backup(4, Scheduled, Succeeded, 4),
            backup(5, Scheduled, Failed, 5),
        ];
        // Kept: 4 and 2. Failed 1 is older than 2; failed 3 and 5 are newer.
        assert_eq!(sorted(backups_to_prune(&all, 2)), vec![1]);
        assert_eq!(sorted(backups_to_prune(&all, 1)), vec![1, 2, 3]);
    }

    #[test]
    fn rotation_never_selects_active_backups_or_acts_without_a_success() {
        let all = vec![
            backup(1, Scheduled, Pending, 1),
            backup(2, Scheduled, Running, 2),
            backup(3, Scheduled, Succeeded, 3),
            backup(4, Scheduled, Succeeded, 4),
        ];
        assert_eq!(backups_to_prune(&all, 1), vec![3]);
        let only_failed = vec![backup(1, Scheduled, Failed, 1)];
        assert!(backups_to_prune(&only_failed, 1).is_empty());
    }
}
