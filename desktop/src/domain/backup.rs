use std::time::Duration;

use super::export::POLL_INTERVAL;

/// Error code of queueing a backup while another one is pending or running.
pub const ERROR_ALREADY_RUNNING: &str = "backup.already_running";

pub const DEFAULT_TIMEZONE: &str = "America/Caracas";
pub const DEFAULT_TIME: &str = "02:00";
pub const DEFAULT_RETENTION: u32 = 7;
pub const MIN_RETENTION: u32 = 1;
pub const MAX_RETENTION: u32 = 365;
pub const MIN_DAY_OF_MONTH: u32 = 1;
pub const MAX_DAY_OF_MONTH: u32 = 28;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackupKind {
    #[default]
    Manual,
    Scheduled,
}

impl BackupKind {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "scheduled" => Self::Scheduled,
            _ => Self::Manual,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackupStatus {
    #[default]
    Pending,
    Running,
    Succeeded,
    /// Also used for any status value this client does not know, so an
    /// unexpected backup is never offered for download nor polled forever.
    Failed,
}

impl BackupStatus {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "pending" => Self::Pending,
            "running" => Self::Running,
            "succeeded" => Self::Succeeded,
            _ => Self::Failed,
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Pending | Self::Running)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Backup {
    pub id: i64,
    pub kind: BackupKind,
    pub status: BackupStatus,
    pub file_name: Option<String>,
    pub size_bytes: Option<i64>,
    pub error: Option<String>,
    pub created_at: String,
    pub finished_at: Option<String>,
}

impl Backup {
    /// Only succeeded backups have a file to download.
    pub fn is_downloadable(&self) -> bool {
        self.status == BackupStatus::Succeeded
    }

    /// The server refuses to delete a pending or running backup.
    pub fn is_deletable(&self) -> bool {
        !self.status.is_active()
    }
}

/// True while any backup of the list is pending or running: "Back up now"
/// and delete are disabled and the list is polled.
pub fn has_active_backup(backups: &[Backup]) -> bool {
    backups.iter().any(|backup| backup.status.is_active())
}

/// Time left until the list should be reloaded: `None` when nothing is
/// active (no polling), zero when due.
pub fn next_reload_in(backups: &[Backup], since_last_reload: Duration) -> Option<Duration> {
    has_active_backup(backups).then(|| POLL_INTERVAL.saturating_sub(since_last_reload))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Frequency {
    #[default]
    Daily,
    Weekly,
    Monthly,
}

impl Frequency {
    pub const ALL: [Frequency; 3] = [Self::Daily, Self::Weekly, Self::Monthly];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
        }
    }

    pub fn parse(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|f| f.as_str().eq_ignore_ascii_case(value.trim()))
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Weekday {
    #[default]
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl Weekday {
    pub const ALL: [Weekday; 7] = [
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
        Self::Sunday,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Monday => "monday",
            Self::Tuesday => "tuesday",
            Self::Wednesday => "wednesday",
            Self::Thursday => "thursday",
            Self::Friday => "friday",
            Self::Saturday => "saturday",
            Self::Sunday => "sunday",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|d| d.as_str().eq_ignore_ascii_case(value.trim()))
    }
}

/// The first rule of the schedule form that is not met (mirrors the
/// backend's 422 codes so the user is told before the round trip).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsIssue {
    Weekday,
    DayOfMonth,
    Time,
    Timezone,
    Retention,
}

/// The global backup schedule. `weekday` / `day_of_month` only apply to the
/// weekly / monthly frequency; the form keeps both so switching frequency
/// does not lose them.
#[derive(Debug, Clone, PartialEq)]
pub struct BackupSettings {
    pub enabled: bool,
    pub frequency: Frequency,
    pub weekday: Option<Weekday>,
    pub day_of_month: Option<u32>,
    pub time: String,
    pub timezone: String,
    pub retention: u32,
    /// RFC 3339 UTC instant of the next scheduled run; read only.
    pub next_run_at: Option<String>,
}

impl Default for BackupSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            frequency: Frequency::Daily,
            weekday: None,
            day_of_month: None,
            time: DEFAULT_TIME.to_string(),
            timezone: DEFAULT_TIMEZONE.to_string(),
            retention: DEFAULT_RETENTION,
            next_run_at: None,
        }
    }
}

fn valid_time(value: &str) -> bool {
    let Some((hour, minute)) = value.split_once(':') else {
        return false;
    };
    let digits = |part: &str| part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit());
    digits(hour)
        && digits(minute)
        && hour.parse::<u32>().is_ok_and(|h| h < 24)
        && minute.parse::<u32>().is_ok_and(|m| m < 60)
}

impl BackupSettings {
    pub fn validate(&self) -> Result<(), SettingsIssue> {
        match self.frequency {
            Frequency::Weekly if self.weekday.is_none() => return Err(SettingsIssue::Weekday),
            Frequency::Monthly
                if !self
                    .day_of_month
                    .is_some_and(|d| (MIN_DAY_OF_MONTH..=MAX_DAY_OF_MONTH).contains(&d)) =>
            {
                return Err(SettingsIssue::DayOfMonth);
            }
            _ => {}
        }
        if !valid_time(self.time.trim()) {
            return Err(SettingsIssue::Time);
        }
        if self.timezone.trim().is_empty() {
            return Err(SettingsIssue::Timezone);
        }
        if !(MIN_RETENTION..=MAX_RETENTION).contains(&self.retention) {
            return Err(SettingsIssue::Retention);
        }
        Ok(())
    }

    /// What is sent to the server: only the fields the frequency uses.
    pub fn normalized(&self) -> Self {
        Self {
            weekday: self.weekday.filter(|_| self.frequency == Frequency::Weekly),
            day_of_month: self
                .day_of_month
                .filter(|_| self.frequency == Frequency::Monthly),
            time: self.time.trim().to_string(),
            timezone: self.timezone.trim().to_string(),
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backup(status: BackupStatus) -> Backup {
        Backup {
            status,
            ..Backup::default()
        }
    }

    #[test]
    fn unknown_status_is_failed_and_known_ones_parse() {
        assert_eq!(BackupStatus::parse("pending"), BackupStatus::Pending);
        assert_eq!(BackupStatus::parse("running"), BackupStatus::Running);
        assert_eq!(BackupStatus::parse("succeeded"), BackupStatus::Succeeded);
        assert_eq!(BackupStatus::parse("failed"), BackupStatus::Failed);
        assert_eq!(BackupStatus::parse("weird"), BackupStatus::Failed);
        assert_eq!(BackupKind::parse("scheduled"), BackupKind::Scheduled);
        assert_eq!(BackupKind::parse("manual"), BackupKind::Manual);
    }

    #[test]
    fn only_pending_or_running_backups_are_active() {
        assert!(!has_active_backup(&[]));
        assert!(!has_active_backup(&[
            backup(BackupStatus::Succeeded),
            backup(BackupStatus::Failed)
        ]));
        assert!(has_active_backup(&[
            backup(BackupStatus::Succeeded),
            backup(BackupStatus::Pending)
        ]));
        assert!(has_active_backup(&[backup(BackupStatus::Running)]));
    }

    #[test]
    fn download_needs_succeeded_and_delete_needs_not_active() {
        for (status, download, delete) in [
            (BackupStatus::Pending, false, false),
            (BackupStatus::Running, false, false),
            (BackupStatus::Succeeded, true, true),
            (BackupStatus::Failed, false, true),
        ] {
            let b = backup(status);
            assert_eq!(b.is_downloadable(), download, "{status:?}");
            assert_eq!(b.is_deletable(), delete, "{status:?}");
        }
    }

    #[test]
    fn polling_only_happens_while_a_backup_is_active() {
        let idle = [backup(BackupStatus::Succeeded)];
        let busy = [backup(BackupStatus::Running)];
        assert_eq!(next_reload_in(&idle, Duration::ZERO), None);
        assert_eq!(next_reload_in(&busy, Duration::ZERO), Some(POLL_INTERVAL));
        assert_eq!(
            next_reload_in(&busy, POLL_INTERVAL + Duration::from_secs(1)),
            Some(Duration::ZERO)
        );
    }

    #[test]
    fn frequency_and_weekday_round_trip() {
        for f in Frequency::ALL {
            assert_eq!(Frequency::parse(f.as_str()), f);
        }
        for d in Weekday::ALL {
            assert_eq!(Weekday::parse(d.as_str()), Some(d));
        }
        assert_eq!(Weekday::parse("funday"), None);
        assert_eq!(Weekday::Sunday.as_str(), "sunday");
    }

    #[test]
    fn default_settings_are_valid_and_disabled() {
        let settings = BackupSettings::default();
        assert!(!settings.enabled);
        assert_eq!(settings.timezone, "America/Caracas");
        assert_eq!(settings.retention, 7);
        assert_eq!(settings.validate(), Ok(()));
    }

    #[test]
    fn validation_mirrors_the_backend_ranges() {
        let base = BackupSettings::default();
        let weekly = |weekday| BackupSettings {
            frequency: Frequency::Weekly,
            weekday,
            ..base.clone()
        };
        assert_eq!(weekly(None).validate(), Err(SettingsIssue::Weekday));
        assert_eq!(weekly(Some(Weekday::Friday)).validate(), Ok(()));
        let monthly = |day| BackupSettings {
            frequency: Frequency::Monthly,
            day_of_month: day,
            ..base.clone()
        };
        assert_eq!(monthly(None).validate(), Err(SettingsIssue::DayOfMonth));
        assert_eq!(monthly(Some(0)).validate(), Err(SettingsIssue::DayOfMonth));
        assert_eq!(monthly(Some(29)).validate(), Err(SettingsIssue::DayOfMonth));
        assert_eq!(monthly(Some(1)).validate(), Ok(()));
        assert_eq!(monthly(Some(28)).validate(), Ok(()));
        for bad in ["", "2:00", "24:00", "12:60", "12-30", "ab:cd", "12:3"] {
            let s = BackupSettings {
                time: bad.into(),
                ..base.clone()
            };
            assert_eq!(s.validate(), Err(SettingsIssue::Time), "{bad:?}");
        }
        for good in ["00:00", "23:59", " 07:30 "] {
            let s = BackupSettings {
                time: good.into(),
                ..base.clone()
            };
            assert_eq!(s.validate(), Ok(()), "{good:?}");
        }
        let blank_zone = BackupSettings {
            timezone: "  ".into(),
            ..base.clone()
        };
        assert_eq!(blank_zone.validate(), Err(SettingsIssue::Timezone));
        for (retention, ok) in [(0, false), (1, true), (365, true), (366, false)] {
            let s = BackupSettings {
                retention,
                ..base.clone()
            };
            assert_eq!(s.validate().is_ok(), ok, "{retention}");
        }
    }

    #[test]
    fn normalizing_keeps_only_the_fields_of_the_frequency() {
        let form = BackupSettings {
            enabled: true,
            frequency: Frequency::Weekly,
            weekday: Some(Weekday::Monday),
            day_of_month: Some(5),
            time: " 03:15 ".into(),
            timezone: " America/Caracas ".into(),
            ..BackupSettings::default()
        };
        let sent = form.normalized();
        assert_eq!(sent.weekday, Some(Weekday::Monday));
        assert_eq!(sent.day_of_month, None);
        assert_eq!(sent.time, "03:15");
        assert_eq!(sent.timezone, "America/Caracas");
        let daily = BackupSettings {
            frequency: Frequency::Daily,
            ..form.clone()
        }
        .normalized();
        assert_eq!((daily.weekday, daily.day_of_month), (None, None));
        let monthly = BackupSettings {
            frequency: Frequency::Monthly,
            ..form
        }
        .normalized();
        assert_eq!((monthly.weekday, monthly.day_of_month), (None, Some(5)));
    }
}
