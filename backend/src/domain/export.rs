//! Queued invoice exports: lifecycle states, the request deduplication key
//! and the archive file name.

use chrono::{DateTime, Duration, NaiveDateTime, Utc};

use super::error::{DomainResult, ErrorCode, Failure};
use super::invoice::InvoiceDirection;
use super::settings::Language;
use super::statement::MovementFilter;

/// Attempts before a job that keeps failing (or keeps losing its lease) is
/// marked failed for good.
pub const MAX_EXPORT_ATTEMPTS: i32 = 3;
/// How long a finished archive stays downloadable before it is deleted.
pub const EXPORT_RETENTION_HOURS: i64 = 48;
pub const EXPORT_FILE_PREFIX: &str = "facturador-";
pub const EXPORT_PAYABLES_PREFIX_ES: &str = "facturador-pagar-";
pub const EXPORT_PAYABLES_PREFIX_EN: &str = "facturador-payables-";
pub const EXPORT_STAMP_FORMAT: &str = "%Y%m%dT%H%M%S";
const LOCAL_TIMESTAMP_FORMAT: &str = "%Y-%m-%dT%H:%M:%S";
const KEY_SEPARATOR: &str = ",";
const DIRECTION_SEPARATOR: &str = ":";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportKind {
    InvoiceZip,
    InvoiceCsv,
    InvoicePdf,
    MovementCsv,
}

impl Default for ExportKind {
    fn default() -> Self {
        Self::InvoiceZip
    }
}

impl ExportKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvoiceZip => "invoice_zip",
            Self::InvoiceCsv => "invoice_csv",
            Self::InvoicePdf => "invoice_pdf",
            Self::MovementCsv => "movement_csv",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [
            Self::InvoiceZip,
            Self::InvoiceCsv,
            Self::InvoicePdf,
            Self::MovementCsv,
        ]
        .into_iter()
        .find(|kind| kind.as_str() == value)
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::InvoiceZip => "zip",
            Self::InvoiceCsv | Self::MovementCsv => "csv",
            Self::InvoicePdf => "pdf",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::InvoiceZip => "application/zip",
            Self::InvoiceCsv | Self::MovementCsv => "text/csv; charset=utf-8",
            Self::InvoicePdf => "application/pdf",
        }
    }
}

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
    pub kind: ExportKind,
    pub direction: InvoiceDirection,
    pub state: ExportState,
    /// Invoices in request order, without duplicates.
    pub invoice_ids: Vec<i64>,
    /// Bank movements in request or filter order, without duplicates.
    pub movement_ids: Vec<i64>,
    /// Validated filter for a worker-paged movement export.
    pub movement_filter: Option<MovementFilter>,
    /// Number of records written to the completed export.
    pub record_count: i64,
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

    pub fn record_count(&self) -> i64 {
        self.record_count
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
    pub kind: ExportKind,
    pub direction: InvoiceDirection,
    pub invoice_ids: Vec<i64>,
    pub movement_ids: Vec<i64>,
    /// Validated filter for a worker-paged movement export.
    pub movement_filter: Option<MovementFilter>,
    /// Same direction and selection, whatever the order or duplicates => same key.
    pub dedupe_key: String,
    pub file_name: String,
    pub stamp: NaiveDateTime,
}

impl NewExport {
    pub fn new(
        owner_id: i64,
        requested_by: i64,
        direction: InvoiceDirection,
        ids: &[i64],
        language: Language,
        stamp: NaiveDateTime,
    ) -> Self {
        let invoice_ids = distinct(ids);
        Self {
            owner_id,
            requested_by,
            kind: ExportKind::InvoiceZip,
            direction,
            dedupe_key: dedupe_key(&invoice_ids, direction),
            invoice_ids,
            movement_ids: Vec::new(),
            movement_filter: None,
            file_name: file_name(stamp, direction, language),
            stamp,
        }
    }

    pub fn for_invoices(
        owner_id: i64,
        requested_by: i64,
        kind: ExportKind,
        direction: InvoiceDirection,
        ids: &[i64],
        language: Language,
        stamp: NaiveDateTime,
        requested_file_name: Option<&str>,
    ) -> Self {
        let invoice_ids = distinct(ids);
        let file_name = if kind == ExportKind::InvoiceZip {
            file_name(stamp, direction, language)
        } else {
            requested_file_name.map(str::to_string).unwrap_or_else(|| {
                format!(
                    "{}.{}",
                    base_name(stamp, direction, language),
                    kind.extension()
                )
            })
        };
        Self {
            owner_id,
            requested_by,
            kind,
            direction,
            dedupe_key: dedupe_key_for(kind, &invoice_ids, direction),
            invoice_ids,
            movement_ids: Vec::new(),
            movement_filter: None,
            file_name,
            stamp,
        }
    }

    pub fn for_movements(
        owner_id: i64,
        requested_by: i64,
        ids: &[i64],
        file_name: &str,
        stamp: NaiveDateTime,
    ) -> Self {
        let movement_ids = distinct(ids);
        Self {
            owner_id,
            requested_by,
            kind: ExportKind::MovementCsv,
            direction: InvoiceDirection::Issued,
            dedupe_key: dedupe_key_for(
                ExportKind::MovementCsv,
                &movement_ids,
                InvoiceDirection::Issued,
            ),
            invoice_ids: Vec::new(),
            movement_ids,
            movement_filter: None,
            file_name: file_name.to_string(),
            stamp,
        }
    }

    pub fn for_movement_filter(
        owner_id: i64,
        requested_by: i64,
        movement_filter: MovementFilter,
        file_name: &str,
        stamp: NaiveDateTime,
    ) -> Self {
        Self {
            owner_id,
            requested_by,
            kind: ExportKind::MovementCsv,
            direction: InvoiceDirection::Issued,
            dedupe_key: dedupe_key_for_movement_filter(&movement_filter),
            invoice_ids: Vec::new(),
            movement_ids: Vec::new(),
            movement_filter: Some(movement_filter),
            file_name: file_name.to_string(),
            stamp,
        }
    }
}

/// Ids in first-seen order without duplicates.
pub fn distinct(ids: &[i64]) -> Vec<i64> {
    let mut seen = std::collections::HashSet::new();
    ids.iter().copied().filter(|id| seen.insert(*id)).collect()
}

pub fn dedupe_key(ids: &[i64], direction: InvoiceDirection) -> String {
    let mut sorted = distinct(ids);
    sorted.sort_unstable();
    let ids = sorted
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(KEY_SEPARATOR);
    format!("{}{DIRECTION_SEPARATOR}{ids}", direction.as_str())
}

pub fn dedupe_key_for(kind: ExportKind, ids: &[i64], direction: InvoiceDirection) -> String {
    let key = dedupe_key(ids, direction);
    if kind == ExportKind::InvoiceZip {
        key
    } else {
        format!("{}{DIRECTION_SEPARATOR}{key}", kind.as_str())
    }
}

pub fn dedupe_key_for_movement_filter(filter: &MovementFilter) -> String {
    let normalized = serde_json::to_string(filter).expect("movement filters are serializable");
    format!("movement_csv:filter:{normalized}")
}

/// `facturador-20261120T153000` for issued invoices; received ones use
/// `facturador-pagar-…` (Spanish) or `facturador-payables-…` (English).
pub fn base_name(stamp: NaiveDateTime, direction: InvoiceDirection, language: Language) -> String {
    let prefix = match (direction, language) {
        (InvoiceDirection::Issued, _) => EXPORT_FILE_PREFIX,
        (InvoiceDirection::Received, Language::Es) => EXPORT_PAYABLES_PREFIX_ES,
        (InvoiceDirection::Received, Language::En) => EXPORT_PAYABLES_PREFIX_EN,
    };
    format!("{prefix}{}", stamp.format(EXPORT_STAMP_FORMAT))
}

/// `facturador-20261120T153000.zip`
pub fn file_name(stamp: NaiveDateTime, direction: InvoiceDirection, language: Language) -> String {
    format!("{}.zip", base_name(stamp, direction, language))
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
            kind: ExportKind::InvoiceZip,
            direction: InvoiceDirection::Issued,
            state: ExportState::Finished,
            invoice_ids: vec![1],
            movement_ids: Vec::new(),
            movement_filter: None,
            record_count: 1,
            file_name: file_name(at(), InvoiceDirection::Issued, Language::Es),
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
    fn output_kinds_have_stable_codes_extensions_and_content_types() {
        assert_eq!(ExportKind::default(), ExportKind::InvoiceZip);
        for (kind, code, extension, content_type) in [
            (
                ExportKind::InvoiceZip,
                "invoice_zip",
                "zip",
                "application/zip",
            ),
            (
                ExportKind::InvoiceCsv,
                "invoice_csv",
                "csv",
                "text/csv; charset=utf-8",
            ),
            (
                ExportKind::InvoicePdf,
                "invoice_pdf",
                "pdf",
                "application/pdf",
            ),
            (
                ExportKind::MovementCsv,
                "movement_csv",
                "csv",
                "text/csv; charset=utf-8",
            ),
        ] {
            assert_eq!(kind.as_str(), code);
            assert_eq!(ExportKind::parse(code), Some(kind));
            assert_eq!(kind.extension(), extension);
            assert_eq!(kind.content_type(), content_type);
        }
        assert_eq!(ExportKind::parse("csv"), None);
    }

    #[test]
    fn the_same_selection_gets_the_same_key_and_keeps_request_order() {
        let issued = InvoiceDirection::Issued;
        let request = NewExport::new(1, 2, issued, &[5, 3, 5, 9], Language::Es, at());
        assert_eq!(request.invoice_ids, [5, 3, 9]);
        assert_eq!(request.dedupe_key, "issued:3,5,9");
        assert_eq!(dedupe_key(&[9, 3, 5, 3], issued), request.dedupe_key);
        assert_ne!(dedupe_key(&[3, 5], issued), request.dedupe_key);
        assert_ne!(
            dedupe_key(&[9, 3, 5], InvoiceDirection::Received),
            request.dedupe_key
        );
        assert_eq!(request.direction, issued);
        assert_eq!(request.file_name, "facturador-20261120T153000.zip");
    }

    #[test]
    fn received_exports_are_named_after_payables_in_the_account_language() {
        let received = InvoiceDirection::Received;
        let es = NewExport::new(1, 2, received, &[1], Language::Es, at());
        assert_eq!(es.file_name, "facturador-pagar-20261120T153000.zip");
        let en = NewExport::new(1, 2, received, &[1], Language::En, at());
        assert_eq!(en.file_name, "facturador-payables-20261120T153000.zip");
        let issued = NewExport::new(1, 2, InvoiceDirection::Issued, &[1], Language::En, at());
        assert_eq!(issued.file_name, "facturador-20261120T153000.zip");
        assert_eq!(
            base_name(at(), received, Language::En),
            "facturador-payables-20261120T153000"
        );
    }

    #[test]
    fn the_stamp_is_the_client_wall_clock_or_now() {
        let now = at();
        assert_eq!(export_stamp(None, now), Ok(now));
        assert_eq!(export_stamp(Some(" "), now), Ok(now));
        assert_eq!(
            export_stamp(Some("2026-11-21T08:05:09"), now).map(|stamp| file_name(
                stamp,
                InvoiceDirection::Issued,
                Language::Es
            )),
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
