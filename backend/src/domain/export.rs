//! Queued invoice exports: lifecycle states, the request deduplication key
//! and the archive file name.

use chrono::{DateTime, Duration, NaiveDateTime, Utc};

use super::error::{DomainResult, ErrorCode, Failure};

/// Attempts before a job that keeps failing (or keeps losing its lease) is
/// marked failed for good.
pub const MAX_EXPORT_ATTEMPTS: i32 = 3;
/// How long a finished archive stays downloadable before it is deleted.
pub const EXPORT_RETENTION_HOURS: i64 = 48;
pub const EXPORT_FILE_PREFIX: &str = "facturador-";
pub const EXPORT_STAMP_FORMAT: &str = "%Y%m%dT%H%M%S";
const LOCAL_TIMESTAMP_FORMAT: &str = "%Y-%m-%dT%H:%M:%S";
const KEY_SEPARATOR: &str = ",";

/// Internal queue state, as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportState {
    Queued,
    Running,
    Finished,
    Failed,
    /// Finished, but its retention ran out and the file was deleted.
    Expired,
}

impl ExportState {
    pub const ALL: [Self; 5] = [
        Self::Queued,
        Self::Running,
        Self::Finished,
        Self::Failed,
        Self::Expired,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Finished => "finished",
            Self::Failed => "failed",
            Self::Expired => "expired",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == value)
    }

    /// What users see: queued and running are both "processing".
    pub fn status(self) -> ExportStatus {
        match self {
            Self::Queued | Self::Running => ExportStatus::Processing,
            Self::Finished => ExportStatus::Finished,
            Self::Failed => ExportStatus::Failed,
            Self::Expired => ExportStatus::Expired,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportStatus {
    Processing,
    Finished,
    Failed,
    Expired,
}

impl ExportStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Processing => "processing",
            Self::Finished => "finished",
            Self::Failed => "failed",
            Self::Expired => "expired",
        }
    }
}

pub fn retention() -> Duration {
    Duration::hours(EXPORT_RETENTION_HOURS)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Export {
    pub id: i64,
    pub owner_id: i64,
    pub requested_by: i64,
    pub state: ExportState,
    /// Invoices in request order, without duplicates.
    pub invoice_ids: Vec<i64>,
    pub file_name: String,
    /// Wall-clock time that names the archive and its workbook.
    pub stamp: NaiveDateTime,
    pub size_bytes: Option<i64>,
    pub error_code: Option<String>,
    pub attempts: i32,
    pub created_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

impl Export {
    pub fn status(&self) -> ExportStatus {
        self.state.status()
    }

    /// End of the download window, for exports that produced a file.
    pub fn expires_at(&self) -> Option<DateTime<Utc>> {
        match self.state {
            ExportState::Finished | ExportState::Expired => {
                self.finished_at.map(|at| at + retention())
            }
            _ => None,
        }
    }
}

/// A validated request, ready to be queued.
#[derive(Debug, Clone, PartialEq)]
pub struct NewExport {
    pub owner_id: i64,
    pub requested_by: i64,
    pub invoice_ids: Vec<i64>,
    /// Same selection, whatever the order or duplicates => same key.
    pub dedupe_key: String,
    pub file_name: String,
    pub stamp: NaiveDateTime,
}

impl NewExport {
    pub fn new(owner_id: i64, requested_by: i64, ids: &[i64], stamp: NaiveDateTime) -> Self {
        let invoice_ids = distinct(ids);
        Self {
            owner_id,
            requested_by,
            dedupe_key: dedupe_key(&invoice_ids),
            invoice_ids,
            file_name: file_name(stamp),
            stamp,
        }
    }
}

/// Ids in first-seen order without duplicates.
pub fn distinct(ids: &[i64]) -> Vec<i64> {
    let mut seen = std::collections::HashSet::new();
    ids.iter().copied().filter(|id| seen.insert(*id)).collect()
}

pub fn dedupe_key(ids: &[i64]) -> String {
    let mut sorted = distinct(ids);
    sorted.sort_unstable();
    sorted
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(KEY_SEPARATOR)
}

/// `facturador-20261120T153000.zip`
pub fn file_name(stamp: NaiveDateTime) -> String {
    format!(
        "{EXPORT_FILE_PREFIX}{}.zip",
        stamp.format(EXPORT_STAMP_FORMAT)
    )
}

/// The client's wall clock (`YYYY-MM-DDTHH:MM:SS`), or `now` when absent.
pub fn export_stamp(local: Option<&str>, now: NaiveDateTime) -> DomainResult<NaiveDateTime> {
    match local.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(now),
        Some(value) => NaiveDateTime::parse_from_str(value, LOCAL_TIMESTAMP_FORMAT)
            .map_err(|_| Failure::new(ErrorCode::ExportTimestampInvalid)),
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn at() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, 20)
            .unwrap()
            .and_hms_opt(15, 30, 0)
            .unwrap()
    }

    #[test]
    fn queued_and_running_are_shown_as_processing() {
        assert_eq!(ExportState::Queued.status(), ExportStatus::Processing);
        assert_eq!(ExportState::Running.status(), ExportStatus::Processing);
        assert_eq!(ExportState::Finished.status().as_str(), "finished");
        assert_eq!(ExportState::Failed.status().as_str(), "failed");
        assert_eq!(ExportStatus::Processing.as_str(), "processing");
        for state in ExportState::ALL {
            assert_eq!(ExportState::parse(state.as_str()), Some(state));
        }
        assert_eq!(ExportState::parse("PROCESSING"), None);
    }

    #[test]
    fn finished_and_expired_exports_are_available_for_48_hours() {
        let finished_at = Utc::now();
        let mut export = Export {
            id: 1,
            owner_id: 1,
            requested_by: 1,
            state: ExportState::Finished,
            invoice_ids: vec![1],
            file_name: file_name(at()),
            stamp: at(),
            size_bytes: Some(10),
            error_code: None,
            attempts: 1,
            created_at: finished_at,
            finished_at: Some(finished_at),
        };
        assert_eq!(export.expires_at(), Some(finished_at + Duration::hours(48)));
        export.state = ExportState::Expired;
        assert_eq!(export.status(), ExportStatus::Expired);
        assert_eq!(export.status().as_str(), "expired");
        assert_eq!(export.expires_at(), Some(finished_at + Duration::hours(48)));
        for state in [
            ExportState::Queued,
            ExportState::Running,
            ExportState::Failed,
        ] {
            export.state = state;
            assert_eq!(export.expires_at(), None, "{state:?}");
        }
    }

    #[test]
    fn the_same_selection_gets_the_same_key_and_keeps_request_order() {
        let request = NewExport::new(1, 2, &[5, 3, 5, 9], at());
        assert_eq!(request.invoice_ids, [5, 3, 9]);
        assert_eq!(request.dedupe_key, "3,5,9");
        assert_eq!(dedupe_key(&[9, 3, 5, 3]), request.dedupe_key);
        assert_ne!(dedupe_key(&[3, 5]), request.dedupe_key);
        assert_eq!(request.file_name, "facturador-20261120T153000.zip");
    }

    #[test]
    fn the_stamp_is_the_client_wall_clock_or_now() {
        let now = at();
        assert_eq!(export_stamp(None, now), Ok(now));
        assert_eq!(export_stamp(Some(" "), now), Ok(now));
        assert_eq!(
            export_stamp(Some("2026-11-21T08:05:09"), now).map(file_name),
            Ok("facturador-20261121T080509.zip".to_string())
        );
        for bad in ["2026-11-21", "21/11/2026 08:05:09", "2026-13-01T00:00:00"] {
            assert_eq!(
                export_stamp(Some(bad), now).unwrap_err().code,
                ErrorCode::ExportTimestampInvalid
            );
        }
    }
}
