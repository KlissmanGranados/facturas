//! `PdfTextExtractor` that pipes the PDF through poppler's `pdftotext -layout`.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

use crate::application::ports::PdfTextExtractor;
use crate::domain::error::{DomainResult, ErrorCode, Failure};

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(20);
/// Largest PDF handed to the binary.
pub const MAX_PDF_BYTES: usize = 20 * 1024 * 1024;
/// Largest text read back; a statement's text layer is a few hundred KiB.
pub const MAX_TEXT_BYTES: usize = 8 * 1024 * 1024;

pub struct PdftotextExtractor {
    binary: PathBuf,
    timeout: Duration,
}

impl PdftotextExtractor {
    pub fn new(binary: PathBuf) -> Self {
        Self {
            binary,
            timeout: DEFAULT_TIMEOUT,
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    async fn run(&self, pdf: &[u8]) -> DomainResult<String> {
        let mut child = Command::new(&self.binary)
            .args(["-layout", "-", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| {
                Failure::internal(format!("cannot run {}: {error}", self.binary.display()))
            })?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| Failure::internal("no stdin"))?;
        let mut stdout = child
            .stdout
            .take()
            .ok_or_else(|| Failure::internal("no stdout"))?;
        let input = pdf.to_vec();
        // A binary that rejects the file may exit before reading it all.
        let writer = tokio::spawn(async move {
            let _ = stdin.write_all(&input).await;
        });
        let mut text = Vec::new();
        let read = (&mut stdout)
            .take(MAX_TEXT_BYTES as u64 + 1)
            .read_to_end(&mut text)
            .await;
        let unreadable = || Failure::new(ErrorCode::StatementUnreadable);
        if read.is_err() || text.len() > MAX_TEXT_BYTES {
            return Err(unreadable());
        }
        let status = child.wait().await.map_err(Failure::internal)?;
        let _ = writer.await;
        if !status.success() {
            return Err(unreadable());
        }
        String::from_utf8(text).map_err(|_| unreadable())
    }
}

#[async_trait]
impl PdfTextExtractor for PdftotextExtractor {
    async fn extract(&self, pdf: &[u8]) -> DomainResult<String> {
        if pdf.len() > MAX_PDF_BYTES {
            return Err(ErrorCode::StatementUnreadable.into());
        }
        match tokio::time::timeout(self.timeout, self.run(pdf)).await {
            Ok(result) => result,
            Err(_) => Err(ErrorCode::StatementUnreadable.into()),
        }
    }
}
