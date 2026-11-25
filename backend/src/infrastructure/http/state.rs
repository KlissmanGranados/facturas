use std::sync::Arc;

use crate::application::Services;
use crate::infrastructure::export::files::LocalExportArchiver;
use crate::infrastructure::i18n::Catalog;

#[derive(Clone)]
pub struct AppState {
    pub services: Arc<Services>,
    pub catalog: Arc<Catalog>,
    pub max_upload_bytes: usize,
    pub refresh_cookie_secure: bool,
    pub trust_proxy_headers: bool,
    /// Reads finished export archives back from disk for download.
    pub exports: Arc<LocalExportArchiver>,
}
