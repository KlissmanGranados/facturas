use std::path::{Path, PathBuf};
use std::process::Command;

use super::export;
use crate::application::AppError;
use crate::application::ports::{AppResult, DocumentPort};
use crate::domain::{Attachment, Client, Invoice, InvoiceDirection};
use crate::i18n::{keys, t};

pub const APP_DIR: &str = "facturador";
pub const ATTACHMENT_CACHE_DIR: &str = "attachments";
pub const PDF_EXTENSION: &str = "pdf";
pub const ZIP_EXTENSION: &str = "zip";
const PDF_NAME_SEPARATOR: char = '-';
const SAFE_REPLACEMENT: char = '_';
const SAFE_EXTRA: [char; 2] = ['-', '.'];

#[cfg(target_os = "windows")]
const OPENER: (&str, &[&str]) = ("cmd", &["/C", "start", ""]);
#[cfg(target_os = "macos")]
const OPENER: (&str, &[&str]) = ("open", &[]);
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const OPENER: (&str, &[&str]) = ("xdg-open", &[]);

pub struct LocalFiles {
    root: PathBuf,
}

fn local_error(error: impl std::fmt::Display) -> AppError {
    AppError::LocalFile {
        detail: error.to_string(),
    }
}

pub fn safe_name(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || SAFE_EXTRA.contains(&c) {
                c
            } else {
                SAFE_REPLACEMENT
            }
        })
        .collect();
    cleaned.trim_start_matches('.').to_string()
}

/// Suggested file name for an invoice PDF, e.g. `nota-de-cobro-000001.pdf`
/// (`nota-de-pago-S-9.pdf` for a received one).
pub fn pdf_file_name(direction: InvoiceDirection, invoice_number: &str) -> String {
    let prefix = match direction {
        InvoiceDirection::Issued => keys::FILE_PDF_PREFIX,
        InvoiceDirection::Received => keys::FILE_PDF_PREFIX_RECEIVED,
    };
    format!(
        "{}{PDF_NAME_SEPARATOR}{}.{PDF_EXTENSION}",
        safe_name(&t(prefix)),
        safe_name(invoice_number)
    )
}

impl LocalFiles {
    pub fn new() -> Self {
        Self::with_root(std::env::temp_dir().join(APP_DIR))
    }

    pub fn with_root(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn attachment_path(&self, attachment: &Attachment) -> PathBuf {
        self.root.join(ATTACHMENT_CACHE_DIR).join(format!(
            "{}{SAFE_REPLACEMENT}{}",
            attachment.id,
            safe_name(&attachment.file_name)
        ))
    }

    pub fn store(&self, path: &Path, bytes: &[u8]) -> AppResult<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(local_error)?;
        }
        std::fs::write(path, bytes).map_err(local_error)
    }
}

impl Default for LocalFiles {
    fn default() -> Self {
        Self::new()
    }
}

impl DocumentPort for LocalFiles {
    fn export_csv(
        &self,
        path: &Path,
        direction: InvoiceDirection,
        invoices: &[Invoice],
        clients: &[Client],
        display_code: &str,
    ) -> AppResult<usize> {
        export::export_csv(path, direction, invoices, clients, display_code).map_err(local_error)
    }

    fn save_file(&self, path: &Path, bytes: &[u8]) -> AppResult<()> {
        self.store(path, bytes)
    }

    fn open_path(&self, path: &Path) -> AppResult<()> {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let (program, args) = OPENER;
        Command::new(program)
            .args(args)
            .arg(&path)
            .spawn()
            .map(|_| ())
            .map_err(|e| local_error(format!("{}: {e}", path.display())))
    }

    fn open_bytes(&self, attachment: &Attachment, bytes: &[u8]) -> AppResult<PathBuf> {
        let path = self.attachment_path(attachment);
        self.store(&path, bytes)?;
        self.open_path(&path)?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Locale;

    #[test]
    fn names_are_sanitized_and_kept_inside_the_cache() {
        crate::i18n::set_locale(Locale::En);
        let files = LocalFiles::with_root(PathBuf::from("/cache"));
        let attachment = Attachment {
            id: 4,
            invoice_id: 1,
            file_name: "../../etc/pass wd.pdf".into(),
            content_type: String::new(),
            size_bytes: 0,
            created_at: String::new(),
        };
        let path = files.attachment_path(&attachment);
        assert!(path.starts_with("/cache/attachments"));
        assert_eq!(path.file_name().unwrap(), "4__.._etc_pass_wd.pdf");
        assert_eq!(
            pdf_file_name(InvoiceDirection::Issued, "F/0001"),
            "collection-note-F_0001.pdf"
        );
        assert_eq!(
            pdf_file_name(InvoiceDirection::Received, "S-9"),
            "payment-note-S-9.pdf"
        );
        crate::i18n::set_locale(Locale::Es);
        assert_eq!(
            pdf_file_name(InvoiceDirection::Issued, "000001"),
            "nota-de-cobro-000001.pdf"
        );
        assert_eq!(
            pdf_file_name(InvoiceDirection::Received, "000001"),
            "nota-de-pago-000001.pdf"
        );
    }

    #[test]
    fn store_writes_bytes_creating_folders() {
        let root = std::env::temp_dir().join(format!("facturador-store-{}", std::process::id()));
        let files = LocalFiles::with_root(root.clone());
        let path = root.join(ATTACHMENT_CACHE_DIR).join("a.bin");
        files.store(&path, b"abc").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        std::fs::remove_dir_all(root).unwrap();
    }
}
