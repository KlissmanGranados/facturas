use chrono::{DateTime, Utc};

pub const DEFAULT_FILE_NAME: &str = "file";
pub const DEFAULT_CONTENT_TYPE: &str = "application/octet-stream";
const PATH_SEPARATORS: [char; 2] = ['/', '\\'];

#[derive(Debug, Clone, PartialEq)]
pub struct Attachment {
    pub id: i64,
    pub invoice_id: i64,
    pub file_name: String,
    pub content_type: String,
    pub size_bytes: i64,
    /// Whether the invoice email carries this file. Off until the owner opts in.
    pub send_by_email: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredAttachment {
    pub attachment: Attachment,
    pub stored_name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewAttachment {
    pub file_name: String,
    pub content_type: String,
    pub size_bytes: i64,
    pub stored_name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UploadedFile {
    pub file_name: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

pub fn display_file_name(raw: &str) -> String {
    let last = raw
        .rsplit(PATH_SEPARATORS)
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>();
    let trimmed = last.trim();
    if trimmed.is_empty() {
        DEFAULT_FILE_NAME.to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn content_type_or_default(raw: Option<&str>) -> String {
    match raw.map(str::trim) {
        Some(value) if !value.is_empty() => value.to_string(),
        _ => DEFAULT_CONTENT_TYPE.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_file_name_keeps_only_the_last_segment() {
        assert_eq!(display_file_name("receipt.pdf"), "receipt.pdf");
        assert_eq!(display_file_name("../../etc/passwd"), "passwd");
        assert_eq!(display_file_name("C:\\Users\\a\\b.png"), "b.png");
        assert_eq!(display_file_name("  "), "file");
        assert_eq!(display_file_name("dir/"), "file");
        assert_eq!(display_file_name("a\u{0}b.txt"), "ab.txt");
    }

    #[test]
    fn content_type_falls_back_to_octet_stream() {
        assert_eq!(content_type_or_default(None), "application/octet-stream");
        assert_eq!(
            content_type_or_default(Some(" ")),
            "application/octet-stream"
        );
        assert_eq!(content_type_or_default(Some("image/png")), "image/png");
    }
}
