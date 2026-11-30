use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::AppError;
use super::ports::{
    AccountPort, AppResult, AttachmentPort, BackupPort, ClientPort, DocumentPort, ExportPort,
    InvoicePort, SettingsPort, TaxPort, UserPort, WithholdingPort,
};
use crate::domain::invoice::billable_items;
use crate::domain::{
    AccountAccess, AppSettings, Attachment, Backup, BackupSettings, Client, Export, Grant, Invoice,
    InvoiceDirection, InvoiceFilter, InvoiceItem, InvoiceStatus, NewUser, RateFill, Tax,
    TaxUnitFill, User, Withholding,
};

/// Wall clock format sent as `local_timestamp` when requesting an export.
pub const LOCAL_TIMESTAMP_FORMAT: &str = "%Y-%m-%dT%H:%M:%S";

pub(super) fn ensure_writable(account: &AccountAccess) -> AppResult<()> {
    if account.is_writable() {
        Ok(())
    } else {
        Err(AppError::ReadOnly)
    }
}

pub struct ClientService {
    port: Rc<dyn ClientPort>,
}

impl ClientService {
    pub fn new(port: Rc<dyn ClientPort>) -> Self {
        Self { port }
    }

    pub fn all(&self, account: &AccountAccess) -> AppResult<Vec<Client>> {
        self.port.list_clients(account.id())
    }

    pub fn create(&self, account: &AccountAccess, client: &mut Client) -> AppResult<()> {
        ensure_writable(account)?;
        *client = self.port.create_client(account.id(), client)?;
        Ok(())
    }

    pub fn update(&self, account: &AccountAccess, client: &mut Client) -> AppResult<()> {
        ensure_writable(account)?;
        *client = self.port.update_client(account.id(), client)?;
        Ok(())
    }

    pub fn delete(&self, account: &AccountAccess, client_id: i64) -> AppResult<()> {
        ensure_writable(account)?;
        self.port.delete_client(account.id(), client_id)
    }
}

pub struct TaxService {
    port: Rc<dyn TaxPort>,
}

impl TaxService {
    pub fn new(port: Rc<dyn TaxPort>) -> Self {
        Self { port }
    }

    pub fn all(&self, account: &AccountAccess) -> AppResult<Vec<Tax>> {
        self.port.list_taxes(account.id())
    }

    pub fn create(&self, account: &AccountAccess, tax: &mut Tax) -> AppResult<()> {
        ensure_writable(account)?;
        *tax = self.port.create_tax(account.id(), tax)?;
        Ok(())
    }

    pub fn update(&self, account: &AccountAccess, tax: &mut Tax) -> AppResult<()> {
        ensure_writable(account)?;
        *tax = self.port.update_tax(account.id(), tax)?;
        Ok(())
    }

    pub fn delete(&self, account: &AccountAccess, tax_id: i64) -> AppResult<()> {
        ensure_writable(account)?;
        self.port.delete_tax(account.id(), tax_id)
    }
}

pub struct WithholdingService {
    port: Rc<dyn WithholdingPort>,
}

impl WithholdingService {
    pub fn new(port: Rc<dyn WithholdingPort>) -> Self {
        Self { port }
    }

    pub fn all(&self, account: &AccountAccess) -> AppResult<Vec<Withholding>> {
        self.port.list_withholdings(account.id())
    }

    pub fn create(&self, account: &AccountAccess, w: &mut Withholding) -> AppResult<()> {
        ensure_writable(account)?;
        *w = self.port.create_withholding(account.id(), w)?;
        Ok(())
    }

    pub fn update(&self, account: &AccountAccess, w: &mut Withholding) -> AppResult<()> {
        ensure_writable(account)?;
        *w = self.port.update_withholding(account.id(), w)?;
        Ok(())
    }

    pub fn delete(&self, account: &AccountAccess, withholding_id: i64) -> AppResult<()> {
        ensure_writable(account)?;
        self.port.delete_withholding(account.id(), withholding_id)
    }
}

pub struct SettingsService {
    port: Rc<dyn SettingsPort>,
}

impl SettingsService {
    pub fn new(port: Rc<dyn SettingsPort>) -> Self {
        Self { port }
    }

    pub fn load(&self, account: &AccountAccess) -> AppResult<AppSettings> {
        self.port.get_settings(account.id())
    }

    pub fn save(&self, account: &AccountAccess, settings: &AppSettings) -> AppResult<AppSettings> {
        ensure_writable(account)?;
        self.port.put_settings(account.id(), settings)
    }
}

pub struct AccountService {
    port: Rc<dyn AccountPort>,
}

impl AccountService {
    pub fn new(port: Rc<dyn AccountPort>) -> Self {
        Self { port }
    }

    pub fn grants(&self) -> AppResult<Vec<Grant>> {
        self.port.grants()
    }

    pub fn grant(&self, username: &str) -> AppResult<Grant> {
        self.port.grant(username.trim())
    }

    pub fn revoke(&self, reader_id: i64) -> AppResult<()> {
        self.port.revoke(reader_id)
    }
}

pub struct UserService {
    port: Rc<dyn UserPort>,
}

impl UserService {
    pub fn new(port: Rc<dyn UserPort>) -> Self {
        Self { port }
    }

    pub fn all(&self) -> AppResult<Vec<User>> {
        self.port.list_users()
    }

    pub fn create(&self, user: &NewUser) -> AppResult<User> {
        self.port.create_user(user)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SaveOutcome {
    pub invoice: Invoice,
    pub problems: Vec<AppError>,
}

pub struct InvoiceService {
    invoices: Rc<dyn InvoicePort>,
    attachments: Rc<dyn AttachmentPort>,
    documents: Rc<dyn DocumentPort>,
}

impl InvoiceService {
    pub fn new(
        invoices: Rc<dyn InvoicePort>,
        attachments: Rc<dyn AttachmentPort>,
        documents: Rc<dyn DocumentPort>,
    ) -> Self {
        Self {
            invoices,
            attachments,
            documents,
        }
    }

    /// Every invoice of one direction (Cobrar or Pagar), newest first.
    pub fn all(
        &self,
        account: &AccountAccess,
        direction: InvoiceDirection,
    ) -> AppResult<Vec<Invoice>> {
        self.search(
            account,
            &InvoiceFilter {
                direction,
                ..InvoiceFilter::default()
            },
        )
    }

    pub fn search(
        &self,
        account: &AccountAccess,
        filter: &InvoiceFilter,
    ) -> AppResult<Vec<Invoice>> {
        self.invoices.search_invoices(account.id(), filter)
    }

    pub fn get(&self, account: &AccountAccess, invoice_id: i64) -> AppResult<Invoice> {
        self.invoices.get_invoice(account.id(), invoice_id)
    }

    /// Preview of the number the server will assign to a new note of the
    /// chosen sequence (collection notes by fiscal kind, payment notes have
    /// their own).
    pub fn next_invoice_number(
        &self,
        account: &AccountAccess,
        direction: InvoiceDirection,
        fiscal: bool,
    ) -> AppResult<String> {
        self.invoices
            .next_invoice_number(account.id(), direction, fiscal)
    }

    /// Rate to fill when the invoice currency becomes `currency_code`.
    /// The reference currency needs no request; otherwise the suggestion is
    /// requested, and its absence means the user enters the rate manually.
    pub fn rate_for_currency(&self, currency_code: &str, rate_currency_code: &str) -> RateFill {
        if currency_code.eq_ignore_ascii_case(rate_currency_code) {
            return RateFill::Same;
        }
        match self
            .invoices
            .suggest_exchange_rate(rate_currency_code, currency_code)
        {
            Some(suggestion) => RateFill::Suggested(suggestion),
            None => RateFill::Manual,
        }
    }

    /// U.T. in force on the issue date, for the preview of a tax unit
    /// subtrahend. Its absence is a warning, never a 0.
    pub fn tax_unit_for(&self, date: &str) -> TaxUnitFill {
        match self.invoices.tax_unit_on(date) {
            Some(unit) => TaxUnitFill::Value(unit),
            None => TaxUnitFill::Unavailable,
        }
    }

    pub fn delete(&self, account: &AccountAccess, invoice_id: i64) -> AppResult<()> {
        ensure_writable(account)?;
        self.invoices.delete_invoice(account.id(), invoice_id)
    }

    pub fn attachments(
        &self,
        account: &AccountAccess,
        invoice_id: i64,
    ) -> AppResult<Vec<Attachment>> {
        self.attachments.list_attachments(account.id(), invoice_id)
    }

    pub fn save(
        &self,
        account: &AccountAccess,
        invoice: &Invoice,
        items: &[InvoiceItem],
        new_files: &[PathBuf],
        removed: &[Attachment],
    ) -> AppResult<SaveOutcome> {
        ensure_writable(account)?;
        if invoice.direction.has_supplier_reference()
            && invoice.supplier_reference.trim().is_empty()
        {
            return Err(AppError::NumberRequired);
        }
        if invoice.base_currency_conflict() {
            return Err(AppError::BaseCurrencySame);
        }
        let mut document = Invoice {
            items: billable_items(items),
            ..invoice.clone()
        };
        let mut priced = std::mem::take(&mut document.items);
        document.reprice_from_base(&mut priced);
        document.items = priced;
        if !document.needs_exchange_rate() {
            document.exchange_rate = 1.0;
        }
        let saved = if document.id.is_some() {
            self.invoices.update_invoice(account.id(), &document)?
        } else {
            self.invoices.create_invoice(account.id(), &document)?
        };
        let invoice_id = saved.id.ok_or(AppError::UnexpectedResponse { status: 0 })?;
        let mut problems = Vec::new();
        if !new_files.is_empty()
            && let Err(error) =
                self.attachments
                    .upload_attachments(account.id(), invoice_id, new_files)
        {
            problems.push(error);
        }
        for attachment in removed {
            if let Err(error) =
                self.attachments
                    .delete_attachment(account.id(), invoice_id, attachment.id)
            {
                problems.push(error);
            }
        }
        Ok(SaveOutcome {
            invoice: saved,
            problems,
        })
    }

    /// Downloads the server-rendered PDF of an invoice and saves it at `path`.
    /// Read-only accounts can download too.
    pub fn save_pdf(&self, account: &AccountAccess, invoice_id: i64, path: &Path) -> AppResult<()> {
        let bytes = self
            .invoices
            .download_invoice_pdf(account.id(), invoice_id)?;
        self.documents.save_file(path, &bytes)
    }

    /// Changes the payment status of an invoice. Owner only.
    pub fn set_status(
        &self,
        account: &AccountAccess,
        invoice_id: i64,
        status: InvoiceStatus,
    ) -> AppResult<Invoice> {
        ensure_writable(account)?;
        self.invoices
            .update_invoice_status(account.id(), invoice_id, status)
    }

    pub fn open_attachment(
        &self,
        account: &AccountAccess,
        attachment: &Attachment,
    ) -> AppResult<PathBuf> {
        let bytes = self.attachments.download_attachment(
            account.id(),
            attachment.invoice_id,
            attachment.id,
        )?;
        self.documents.open_bytes(attachment, &bytes)
    }
}

/// Server backups; only admins can use them (the server answers 403 to
/// anybody else and the view is not offered to them).
pub struct BackupService {
    backups: Rc<dyn BackupPort>,
    documents: Rc<dyn DocumentPort>,
}

impl BackupService {
    pub fn new(backups: Rc<dyn BackupPort>, documents: Rc<dyn DocumentPort>) -> Self {
        Self { backups, documents }
    }

    pub fn settings(&self) -> AppResult<BackupSettings> {
        self.backups.get_backup_settings()
    }

    /// Saves the schedule (only the fields its frequency uses are sent).
    pub fn save_settings(&self, settings: &BackupSettings) -> AppResult<BackupSettings> {
        self.backups.put_backup_settings(&settings.normalized())
    }

    pub fn all(&self) -> AppResult<Vec<Backup>> {
        self.backups.list_backups()
    }

    pub fn back_up_now(&self) -> AppResult<Backup> {
        self.backups.create_backup()
    }

    /// Downloads the archive of a succeeded backup and saves it at `path`;
    /// nothing is written when the download fails.
    pub fn save(&self, backup_id: i64, path: &Path) -> AppResult<()> {
        let bytes = self.backups.download_backup(backup_id)?;
        self.documents.save_file(path, &bytes)
    }

    pub fn delete(&self, backup_id: i64) -> AppResult<()> {
        self.backups.delete_backup(backup_id)
    }
}

/// Queued invoice ZIP exports. Every user with access to the account can
/// request, list, download and delete their own exports, readers included:
/// exports belong to the user who requested them, not to the account.
pub struct ExportService {
    exports: Rc<dyn ExportPort>,
    documents: Rc<dyn DocumentPort>,
}

impl ExportService {
    pub fn new(exports: Rc<dyn ExportPort>, documents: Rc<dyn DocumentPort>) -> Self {
        Self { exports, documents }
    }

    /// Queues a ZIP export of the selected invoices, named after the local
    /// time `at`. An empty selection fails locally without calling the server.
    pub fn request(
        &self,
        account: &AccountAccess,
        direction: InvoiceDirection,
        invoice_ids: &[i64],
        at: chrono::NaiveDateTime,
    ) -> AppResult<Export> {
        if invoice_ids.is_empty() {
            return Err(AppError::NothingSelected);
        }
        let local_timestamp = at.format(LOCAL_TIMESTAMP_FORMAT).to_string();
        self.exports
            .request_export(account.id(), direction, invoice_ids, &local_timestamp)
    }

    pub fn all(&self, account: &AccountAccess) -> AppResult<Vec<Export>> {
        self.exports.list_exports(account.id())
    }

    pub fn get(&self, account: &AccountAccess, export_id: i64) -> AppResult<Export> {
        self.exports.get_export(account.id(), export_id)
    }

    /// Downloads the ZIP of a finished export and saves it at `path`;
    /// nothing is written when the download fails.
    pub fn save(&self, account: &AccountAccess, export_id: i64, path: &Path) -> AppResult<()> {
        let bytes = self.exports.download_export(account.id(), export_id)?;
        self.documents.save_file(path, &bytes)
    }

    pub fn delete(&self, account: &AccountAccess, export_id: i64) -> AppResult<()> {
        self.exports.delete_export(account.id(), export_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::fakes::{Call, FakeApi, account, attachment};
    use crate::domain::{
        ExportStatus, InvoiceDirection, InvoiceStatus, Permission, RateSuggestion,
    };

    fn owner() -> AccountAccess {
        account(1, "ana", Permission::Owner)
    }

    fn reader() -> AccountAccess {
        account(2, "luis", Permission::Read)
    }

    fn invoice_service(api: &Rc<FakeApi>) -> InvoiceService {
        InvoiceService::new(api.clone(), api.clone(), api.clone())
    }

    fn item(description: &str) -> InvoiceItem {
        InvoiceItem {
            description: description.into(),
            quantity: 1.0,
            unit_price: 10.0,
            ..InvoiceItem::new()
        }
    }

    #[test]
    fn read_only_accounts_never_reach_the_server_for_writes() {
        let api = Rc::new(FakeApi::default());
        let clients = ClientService::new(api.clone());
        let taxes = TaxService::new(api.clone());
        let withholdings = WithholdingService::new(api.clone());
        let settings = SettingsService::new(api.clone());
        let invoices = invoice_service(&api);
        let shared = reader();
        assert_eq!(
            clients.create(&shared, &mut Client::new()),
            Err(AppError::ReadOnly)
        );
        assert_eq!(
            clients.update(&shared, &mut Client::new()),
            Err(AppError::ReadOnly)
        );
        assert_eq!(clients.delete(&shared, 1), Err(AppError::ReadOnly));
        assert_eq!(
            taxes.create(&shared, &mut Tax::new()),
            Err(AppError::ReadOnly)
        );
        assert_eq!(taxes.delete(&shared, 1), Err(AppError::ReadOnly));
        assert_eq!(
            withholdings.create(&shared, &mut Withholding::new()),
            Err(AppError::ReadOnly)
        );
        assert_eq!(withholdings.delete(&shared, 1), Err(AppError::ReadOnly));
        assert_eq!(
            settings.save(&shared, &AppSettings::default()),
            Err(AppError::ReadOnly)
        );
        assert_eq!(invoices.delete(&shared, 1), Err(AppError::ReadOnly));
        assert_eq!(
            invoices.save(&shared, &Invoice::new(), &[item("x")], &[], &[]),
            Err(AppError::ReadOnly)
        );
        assert!(api.calls().is_empty(), "{:?}", api.calls());
        clients.all(&shared).unwrap();
        invoices.all(&shared, InvoiceDirection::Issued).unwrap();
        assert_eq!(
            api.calls(),
            vec![
                Call::ListClients(2),
                Call::SearchInvoices(2, InvoiceFilter::default())
            ]
        );
    }

    #[test]
    fn create_returns_what_the_server_stored() {
        let api = Rc::new(FakeApi::default());
        let clients = ClientService::new(api.clone());
        let mut client = Client {
            name: "  Acme ".into(),
            ..Client::new()
        };
        clients.create(&owner(), &mut client).unwrap();
        assert_eq!(client.id, Some(FakeApi::CREATED_ID));
        assert_eq!(client.name, "Acme");
    }

    #[test]
    fn server_errors_are_returned_unchanged() {
        let api = Rc::new(FakeApi::default());
        let blocked = AppError::Server {
            status: 409,
            code: "client.has_invoices".into(),
            message: "El cliente tiene 3 factura(s)".into(),
        };
        api.fail_next(blocked.clone());
        assert_eq!(
            ClientService::new(api.clone()).delete(&owner(), 5),
            Err(blocked)
        );
    }

    #[test]
    fn save_creates_then_uploads_new_files_and_deletes_removed_ones() {
        let api = Rc::new(FakeApi::default());
        let files = vec![PathBuf::from("/tmp/a.pdf"), PathBuf::from("/tmp/b.png")];
        let removed = vec![attachment(40, 0, "old.pdf")];
        let outcome = invoice_service(&api)
            .save(
                &owner(),
                &Invoice::new(),
                &[item(" Service "), item("  ")],
                &files,
                &removed,
            )
            .unwrap();
        assert!(outcome.problems.is_empty());
        let id = FakeApi::CREATED_ID;
        assert_eq!(outcome.invoice.id, Some(id));
        let calls = api.calls();
        assert_eq!(calls.len(), 3, "{calls:?}");
        match &calls[0] {
            Call::CreateInvoice(1, sent) => {
                assert_eq!(sent.items.len(), 1);
                assert_eq!(sent.items[0].description, "Service");
                assert_eq!(sent.exchange_rate, 1.0);
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(calls[1], Call::Upload(1, id, files));
        assert_eq!(calls[2], Call::DeleteAttachment(1, id, 40));
    }

    #[test]
    fn save_updates_existing_invoices_and_skips_upload_without_files() {
        let api = Rc::new(FakeApi::default());
        let existing = Invoice {
            id: Some(9),
            ..Invoice::new()
        };
        invoice_service(&api)
            .save(&owner(), &existing, &[item("x")], &[], &[])
            .unwrap();
        let calls = api.calls();
        assert_eq!(calls.len(), 1);
        assert!(matches!(calls[0], Call::UpdateInvoice(1, _)));
    }

    #[test]
    fn attachment_failures_are_reported_without_losing_the_saved_invoice() {
        let api = Rc::new(FakeApi::default());
        let too_big = AppError::Server {
            status: 413,
            code: "attachment.too_large".into(),
            message: "Archivo muy grande".into(),
        };
        api.fail_on_upload(too_big.clone());
        let outcome = invoice_service(&api)
            .save(
                &owner(),
                &Invoice::new(),
                &[item("x")],
                &[PathBuf::from("/tmp/big.bin")],
                &[],
            )
            .unwrap();
        assert_eq!(outcome.invoice.id, Some(FakeApi::CREATED_ID));
        assert_eq!(outcome.problems, vec![too_big]);
    }

    #[test]
    fn open_attachment_downloads_then_opens_the_bytes() {
        let api = Rc::new(FakeApi::default());
        let file = attachment(3, 12, "receipt.pdf");
        let path = invoice_service(&api)
            .open_attachment(&reader(), &file)
            .unwrap();
        assert!(path.ends_with("receipt.pdf"));
        assert_eq!(
            api.calls(),
            vec![
                Call::Download(2, 12, 3),
                Call::OpenBytes("receipt.pdf".into(), FakeApi::BYTES.to_vec())
            ]
        );
    }

    #[test]
    fn save_pdf_downloads_the_server_pdf_and_saves_it_even_for_readers() {
        let api = Rc::new(FakeApi::default());
        let path = PathBuf::from("/tmp/factura-000001.pdf");
        invoice_service(&api)
            .save_pdf(&reader(), 12, &path)
            .unwrap();
        assert_eq!(
            api.calls(),
            vec![
                Call::InvoicePdf(2, 12),
                Call::SaveFile(path, b"%PDF-1.4".to_vec())
            ]
        );
    }

    #[test]
    fn status_changes_are_owner_only_and_return_the_server_invoice() {
        let api = Rc::new(FakeApi::default());
        let service = invoice_service(&api);
        assert_eq!(
            service.set_status(&reader(), 12, InvoiceStatus::Paid),
            Err(AppError::ReadOnly)
        );
        assert!(api.calls().is_empty(), "{:?}", api.calls());
        let updated = service
            .set_status(&owner(), 12, InvoiceStatus::Void)
            .unwrap();
        assert_eq!(updated.id, Some(12));
        assert_eq!(updated.status, InvoiceStatus::Void);
        assert_eq!(
            api.calls(),
            vec![Call::SetStatus(1, 12, InvoiceStatus::Void)]
        );
    }

    fn backup_service(api: &Rc<FakeApi>) -> BackupService {
        BackupService::new(api.clone(), api.clone())
    }

    #[test]
    fn backup_settings_are_saved_with_only_the_fields_of_the_frequency() {
        use crate::domain::backup::{Frequency, Weekday};
        let api = Rc::new(FakeApi::default());
        let form = BackupSettings {
            enabled: true,
            frequency: Frequency::Weekly,
            weekday: Some(Weekday::Friday),
            day_of_month: Some(9),
            time: " 03:30 ".into(),
            ..BackupSettings::default()
        };
        let saved = backup_service(&api).save_settings(&form).unwrap();
        assert_eq!(saved.day_of_month, None);
        assert_eq!(saved.time, "03:30");
        assert_eq!(api.calls(), vec![Call::PutBackupSettings(saved)]);
    }

    #[test]
    fn backups_are_listed_queued_saved_and_deleted() {
        let api = Rc::new(FakeApi::default());
        let service = backup_service(&api);
        service.settings().unwrap();
        assert_eq!(service.all().unwrap().len(), 1);
        assert_eq!(service.back_up_now().unwrap().id, FakeApi::CREATED_ID);
        let path = PathBuf::from("/tmp/backup.tar.gz");
        service.save(3, &path).unwrap();
        service.delete(3).unwrap();
        assert_eq!(
            api.calls(),
            vec![
                Call::GetBackupSettings,
                Call::ListBackups,
                Call::CreateBackup,
                Call::DownloadBackup(3),
                Call::SaveFile(path, FakeApi::GZIP.to_vec()),
                Call::DeleteBackup(3),
            ]
        );
    }

    #[test]
    fn a_failed_backup_download_writes_nothing() {
        let api = Rc::new(FakeApi::default());
        api.fail_next(AppError::NoSession);
        let result = backup_service(&api).save(3, &PathBuf::from("/tmp/x"));
        assert_eq!(result, Err(AppError::NoSession));
        assert_eq!(api.calls(), vec![Call::DownloadBackup(3)]);
    }

    fn export_service(api: &Rc<FakeApi>) -> ExportService {
        ExportService::new(api.clone(), api.clone())
    }

    fn local_time() -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 11, 21)
            .unwrap()
            .and_hms_opt(15, 30, 5)
            .unwrap()
    }

    #[test]
    fn export_without_selection_never_reaches_the_server() {
        let api = Rc::new(FakeApi::default());
        assert_eq!(
            export_service(&api).request(&owner(), InvoiceDirection::Issued, &[], local_time()),
            Err(AppError::NothingSelected)
        );
        assert_eq!(
            export_service(&api).request(&reader(), InvoiceDirection::Issued, &[], local_time()),
            Err(AppError::NothingSelected)
        );
        assert!(api.calls().is_empty(), "{:?}", api.calls());
    }

    #[test]
    fn export_request_sends_the_ids_and_local_time_even_for_readers() {
        let api = Rc::new(FakeApi::default());
        let queued = export_service(&api)
            .request(&reader(), InvoiceDirection::Issued, &[4, 9], local_time())
            .unwrap();
        assert_eq!(queued.id, FakeApi::CREATED_ID);
        assert_eq!(queued.status, ExportStatus::Processing);
        assert_eq!(queued.invoice_count, 2);
        assert_eq!(
            api.calls(),
            vec![Call::RequestExport(
                2,
                InvoiceDirection::Issued,
                vec![4, 9],
                "2026-11-21T15:30:05".into()
            )]
        );
    }

    #[test]
    fn readers_list_download_and_delete_their_exports() {
        let api = Rc::new(FakeApi::default());
        let service = export_service(&api);
        let listed = service.all(&reader()).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(service.get(&reader(), 5).unwrap().id, 5);
        let path = PathBuf::from("/tmp/facturador-20261121T153005.zip");
        service.save(&reader(), 5, &path).unwrap();
        service.delete(&reader(), 5).unwrap();
        assert_eq!(
            api.calls(),
            vec![
                Call::ListExports(2),
                Call::GetExport(2, 5),
                Call::DownloadExport(2, 5),
                Call::SaveFile(path, FakeApi::ZIP.to_vec()),
                Call::DeleteExport(2, 5),
            ]
        );
    }

    #[test]
    fn failed_export_download_saves_nothing() {
        let api = Rc::new(FakeApi::default());
        let not_ready = AppError::Server {
            status: 409,
            code: "export.not_ready".into(),
            message: "Todavía se está procesando".into(),
        };
        api.fail_next(not_ready.clone());
        let path = PathBuf::from("/tmp/x.zip");
        assert_eq!(
            export_service(&api).save(&owner(), 3, &path),
            Err(not_ready)
        );
        assert_eq!(api.calls(), vec![Call::DownloadExport(1, 3)]);
    }

    #[test]
    fn failed_export_request_is_returned_unchanged() {
        let api = Rc::new(FakeApi::default());
        let too_many = AppError::Server {
            status: 422,
            code: "invoice.export_too_many".into(),
            message: "Hasta 500".into(),
        };
        api.fail_next(too_many.clone());
        assert_eq!(
            export_service(&api).request(&owner(), InvoiceDirection::Issued, &[1], local_time()),
            Err(too_many)
        );
        assert_eq!(
            api.calls(),
            vec![Call::RequestExport(
                1,
                InvoiceDirection::Issued,
                vec![1],
                "2026-11-21T15:30:05".into()
            )]
        );
    }

    fn received() -> Invoice {
        Invoice {
            direction: InvoiceDirection::Received,
            ..Invoice::new()
        }
    }

    #[test]
    fn received_invoices_need_the_supplier_reference_before_reaching_the_server() {
        let api = Rc::new(FakeApi::default());
        let service = invoice_service(&api);
        let blank = Invoice {
            supplier_reference: "   ".into(),
            ..received()
        };
        assert_eq!(
            service.save(&owner(), &blank, &[item("x")], &[], &[]),
            Err(AppError::NumberRequired)
        );
        assert!(api.calls().is_empty(), "{:?}", api.calls());
        let typed = Invoice {
            supplier_reference: "A-77".into(),
            ..received()
        };
        let outcome = service
            .save(&owner(), &typed, &[item("x")], &[], &[])
            .unwrap();
        assert_eq!(outcome.invoice.direction, InvoiceDirection::Received);
        assert!(matches!(api.calls()[0], Call::CreateInvoice(1, _)));
    }

    #[test]
    fn base_mode_needs_two_currencies_and_sends_converted_prices() {
        let api = Rc::new(FakeApi::default());
        let service = invoice_service(&api);
        let same = Invoice {
            amounts_in: crate::domain::AmountsIn::Base,
            ..Invoice::new()
        };
        assert_eq!(
            service.save(&owner(), &same, &[item("x")], &[], &[]),
            Err(AppError::BaseCurrencySame)
        );
        assert!(api.calls().is_empty(), "{:?}", api.calls());
        let base = Invoice {
            amounts_in: crate::domain::AmountsIn::Base,
            currency_code: "VES".into(),
            rate_currency_code: "USD".into(),
            exchange_rate: 40.0,
            ..Invoice::new()
        };
        let items = [InvoiceItem {
            base_unit_price: Some(10.0),
            ..item("x")
        }];
        service.save(&owner(), &base, &items, &[], &[]).unwrap();
        match &api.calls()[0] {
            Call::CreateInvoice(1, sent) => {
                assert_eq!(sent.items[0].unit_price, 400.0);
                assert_eq!(sent.items[0].base_unit_price, Some(10.0));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn issued_invoices_keep_leaving_the_number_check_to_the_server() {
        let api = Rc::new(FakeApi::default());
        invoice_service(&api)
            .save(&owner(), &Invoice::new(), &[item("x")], &[], &[])
            .unwrap();
        assert!(matches!(api.calls()[0], Call::CreateInvoice(1, _)));
    }

    #[test]
    fn next_number_is_asked_for_both_directions() {
        let api = Rc::new(FakeApi::default());
        let service = invoice_service(&api);
        service
            .next_invoice_number(&owner(), InvoiceDirection::Received, true)
            .unwrap();
        service
            .next_invoice_number(&owner(), InvoiceDirection::Issued, false)
            .unwrap();
        assert_eq!(
            api.calls(),
            vec![
                Call::NextNumber(1, InvoiceDirection::Received, true),
                Call::NextNumber(1, InvoiceDirection::Issued, false)
            ]
        );
    }

    #[test]
    fn lists_rates_and_exports_are_scoped_by_direction() {
        let api = Rc::new(FakeApi::default());
        let service = invoice_service(&api);
        service.all(&owner(), InvoiceDirection::Received).unwrap();
        export_service(&api)
            .request(&owner(), InvoiceDirection::Received, &[3], local_time())
            .unwrap();
        let calls = api.calls();
        assert_eq!(
            calls[0],
            Call::SearchInvoices(
                1,
                InvoiceFilter {
                    direction: InvoiceDirection::Received,
                    ..InvoiceFilter::default()
                }
            )
        );
        assert!(matches!(
            &calls[1],
            Call::RequestExport(1, InvoiceDirection::Received, ids, _) if ids == &[3]
        ));
    }

    fn quote() -> RateSuggestion {
        RateSuggestion {
            rate: 36.5,
            source: "BCV".into(),
            source_url: "https://www.bcv.org.ve/".into(),
            fetched_at: "2026-11-25T12:00:00Z".into(),
            age_seconds: None,
            stale: false,
        }
    }

    #[test]
    fn reference_currency_is_rate_one_without_a_request() {
        let api = Rc::new(FakeApi::default());
        let service = invoice_service(&api);
        assert_eq!(service.rate_for_currency("usd", "USD"), RateFill::Same);
        assert!(api.calls().is_empty());
    }

    #[test]
    fn other_currency_requests_the_suggestion_of_rate_over_invoice_currency() {
        let api = Rc::new(FakeApi::default());
        *api.suggestion.borrow_mut() = Some(quote());
        let service = invoice_service(&api);
        assert_eq!(
            service.rate_for_currency("VES", "USD"),
            RateFill::Suggested(quote())
        );
        assert_eq!(
            api.calls(),
            vec![Call::SuggestRate("USD".into(), "VES".into())]
        );
    }

    #[test]
    fn failed_suggestion_leaves_the_rate_for_manual_entry() {
        let api = Rc::new(FakeApi::default());
        let service = invoice_service(&api);
        assert_eq!(service.rate_for_currency("VES", "USD"), RateFill::Manual);
    }

    #[test]
    fn tax_unit_for_a_date_returns_the_value_or_the_unavailable_state() {
        use crate::domain::{TaxUnit, TaxUnitFill};
        let api = Rc::new(FakeApi::default());
        let service = invoice_service(&api);
        // The fake port answers "unavailable" until it is given a value.
        assert_eq!(service.tax_unit_for("2020-01-01"), TaxUnitFill::Unavailable);
        let unit = TaxUnit {
            valid_from: "2025-06-02".into(),
            value: 43.0,
            gazette_ref: None,
        };
        *api.tax_unit.borrow_mut() = Some(unit.clone());
        assert_eq!(service.tax_unit_for("2026-11-20"), TaxUnitFill::Value(unit));
        assert_eq!(
            api.calls(),
            vec![
                Call::TaxUnitOn("2020-01-01".into()),
                Call::TaxUnitOn("2026-11-20".into())
            ]
        );
    }

    #[test]
    fn grant_trims_the_username() {
        let api = Rc::new(FakeApi::default());
        AccountService::new(api.clone())
            .grant("  contador ")
            .unwrap();
        assert_eq!(api.calls(), vec![Call::Grant("contador".into())]);
    }
}
