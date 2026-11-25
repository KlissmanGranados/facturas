use std::time::Duration;

use super::InvoiceDirection;

pub const STATUS_PROCESSING: &str = "processing";
pub const STATUS_FINISHED: &str = "finished";
pub const STATUS_FAILED: &str = "failed";
pub const STATUS_EXPIRED: &str = "expired";

/// Error code of downloading an export whose file was already deleted by the
/// server's 48 h availability sweep (`410 Gone`).
pub const ERROR_EXPIRED: &str = "export.expired";

/// How often the Exports view reloads the list while an export is processing.
pub const POLL_INTERVAL: Duration = Duration::from_secs(3);

/// State of a queued invoice ZIP export as reported by the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportStatus {
    #[default]
    Processing,
    Finished,
    /// Also used for any status value this client does not know, so an
    /// unexpected export is never offered for download nor polled forever.
    Failed,
    /// Finished more than 48 hours ago: the server deleted its file, so it is
    /// listed but can no longer be downloaded (only deleted).
    Expired,
}

impl ExportStatus {
    pub const ALL: [ExportStatus; 4] = [
        Self::Processing,
        Self::Finished,
        Self::Failed,
        Self::Expired,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Processing => STATUS_PROCESSING,
            Self::Finished => STATUS_FINISHED,
            Self::Failed => STATUS_FAILED,
            Self::Expired => STATUS_EXPIRED,
        }
    }

    pub fn parse(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|status| status.as_str().eq_ignore_ascii_case(value.trim()))
            .unwrap_or(Self::Failed)
    }
}

/// One invoice ZIP export requested by the signed-in user on an account.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Export {
    pub id: i64,
    /// Which invoices the export holds (Cobrar or Pagar).
    pub direction: InvoiceDirection,
    pub status: ExportStatus,
    pub file_name: String,
    pub invoice_count: i64,
    pub size_bytes: Option<i64>,
    pub created_at: String,
    pub finished_at: Option<String>,
    /// RFC 3339 UTC instant until which the file can be downloaded; only
    /// finished and expired exports have one.
    pub expires_at: Option<String>,
    pub error_code: Option<String>,
}

impl Export {
    /// Only finished exports have a file to download.
    pub fn is_downloadable(&self) -> bool {
        self.status == ExportStatus::Finished
    }
}

/// True while any export of the list is still being built by the server.
pub fn should_poll(exports: &[Export]) -> bool {
    exports
        .iter()
        .any(|export| export.status == ExportStatus::Processing)
}

/// Time left until the list should be reloaded, given how long ago it was
/// loaded: `None` when nothing is processing (no polling), zero when due.
pub fn next_reload_in(exports: &[Export], since_last_reload: Duration) -> Option<Duration> {
    should_poll(exports).then(|| POLL_INTERVAL.saturating_sub(since_last_reload))
}

/// Decides which failed reloads of the list deserve an error toast, so a
/// server outage while polling every few seconds is reported once instead of
/// on every poll. An outage lasts from a failed reload until the next
/// successful one.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ReloadOutage {
    reported: bool,
}

impl ReloadOutage {
    /// A reload succeeded: the outage (if any) is over and the next failure
    /// is reported again.
    pub fn succeeded(&mut self) {
        self.reported = false;
    }

    /// A reload failed; returns whether to show it. The first failure of an
    /// outage is shown, later automatic ones are not, and a reload the user
    /// asked for (refresh button, opening the view) is always shown.
    pub fn failed(&mut self, user_initiated: bool) -> bool {
        let show = user_initiated || !self.reported;
        self.reported = true;
        show
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn export(id: i64, status: ExportStatus) -> Export {
        Export {
            id,
            status,
            ..Export::default()
        }
    }

    #[test]
    fn statuses_round_trip_and_unknown_values_are_failed() {
        for status in ExportStatus::ALL {
            assert_eq!(ExportStatus::parse(status.as_str()), status);
        }
        assert_eq!(ExportStatus::Processing.as_str(), "processing");
        assert_eq!(ExportStatus::Finished.as_str(), "finished");
        assert_eq!(ExportStatus::Failed.as_str(), "failed");
        assert_eq!(ExportStatus::Expired.as_str(), "expired");
        assert_eq!(ExportStatus::parse("expired"), ExportStatus::Expired);
        assert_eq!(ExportStatus::parse(" Expired "), ExportStatus::Expired);
        assert_eq!(ExportStatus::parse(" FINISHED "), ExportStatus::Finished);
        assert_eq!(ExportStatus::parse("queued"), ExportStatus::Failed);
        assert_eq!(ExportStatus::parse(""), ExportStatus::Failed);
    }

    #[test]
    fn only_finished_exports_are_downloadable() {
        assert!(export(1, ExportStatus::Finished).is_downloadable());
        assert!(!export(1, ExportStatus::Processing).is_downloadable());
        assert!(!export(1, ExportStatus::Failed).is_downloadable());
        assert!(!export(1, ExportStatus::Expired).is_downloadable());
    }

    #[test]
    fn polling_runs_only_while_something_is_processing() {
        assert!(!should_poll(&[]));
        assert!(!should_poll(&[
            export(1, ExportStatus::Finished),
            export(2, ExportStatus::Failed),
            export(3, ExportStatus::Expired)
        ]));
        assert!(should_poll(&[
            export(1, ExportStatus::Finished),
            export(2, ExportStatus::Processing)
        ]));
    }

    #[test]
    fn next_reload_waits_for_the_interval_and_stops_when_idle() {
        let busy = [export(1, ExportStatus::Processing)];
        let idle = [export(1, ExportStatus::Finished)];
        assert_eq!(next_reload_in(&idle, Duration::from_secs(10)), None);
        assert_eq!(next_reload_in(&[], Duration::ZERO), None);
        assert_eq!(
            next_reload_in(&busy, Duration::from_secs(1)),
            Some(Duration::from_secs(2))
        );
        assert_eq!(next_reload_in(&busy, POLL_INTERVAL), Some(Duration::ZERO));
        assert_eq!(
            next_reload_in(&busy, Duration::from_secs(60)),
            Some(Duration::ZERO)
        );
    }

    #[test]
    fn automatic_reload_failures_are_reported_once_per_outage() {
        let mut outage = ReloadOutage::default();
        assert!(outage.failed(false), "first failure of an outage is shown");
        assert!(
            !outage.failed(false),
            "later polls of the same outage are silent"
        );
        assert!(!outage.failed(false));
        outage.succeeded();
        assert!(
            outage.failed(false),
            "a new outage after a success is shown again"
        );
        assert!(!outage.failed(false));
    }

    #[test]
    fn reloads_the_user_asked_for_always_report_their_failure() {
        let mut outage = ReloadOutage::default();
        assert!(outage.failed(true));
        assert!(outage.failed(true));
        assert!(
            !outage.failed(false),
            "the user already saw this outage, polling stays silent"
        );
        outage.succeeded();
        assert!(outage.failed(false));
    }

    #[test]
    fn a_success_without_a_previous_failure_changes_nothing() {
        let mut outage = ReloadOutage::default();
        outage.succeeded();
        assert_eq!(outage, ReloadOutage::default());
        assert!(outage.failed(false));
    }
}
