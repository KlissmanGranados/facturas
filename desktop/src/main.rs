mod application;
mod domain;
mod i18n;
mod infrastructure;
mod ui;

use std::rc::Rc;

use application::ports::DocumentPort;
use application::{
    AccountService, AuthService, BackupService, BankService, ClientService, ExportService,
    InvoiceService, SecurityService, SettingsService, TaxService, UserService, WithholdingService,
};
use domain::Locale;
use infrastructure::{HttpApi, KeyringStore, LocalFiles};

pub const ENV_API_URL: &str = "FACTURAS_API_URL";
pub const DEFAULT_API_URL: &str = "http://localhost:8080";
const APP_ID: &str = "Facturador";
const WINDOW_SIZE: [f32; 2] = [1280.0, 820.0];
const WINDOW_MIN_SIZE: [f32; 2] = [960.0, 620.0];

fn server_url() -> String {
    std::env::var(ENV_API_URL)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_API_URL.to_string())
}

fn services() -> Result<ui::Services, String> {
    let api = Rc::new(HttpApi::new().map_err(|e| format!("{e:?}"))?);
    let documents: Rc<dyn DocumentPort> = Rc::new(LocalFiles::new());
    Ok(ui::Services {
        auth: AuthService::new(
            api.clone(),
            api.clone(),
            api.clone(),
            api.clone(),
            Rc::new(KeyringStore),
        ),
        clients: ClientService::new(api.clone()),
        invoices: InvoiceService::new(api.clone(), api.clone(), documents.clone()),
        exports: ExportService::new(api.clone(), documents.clone()),
        backups: BackupService::new(api.clone(), documents.clone()),
        banks: BankService::new(api.clone()),
        settings: SettingsService::new(api.clone()),
        taxes: TaxService::new(api.clone()),
        withholdings: WithholdingService::new(api.clone()),
        accounts: AccountService::new(api.clone()),
        users: UserService::new(api.clone()),
        security: SecurityService::new(api),
        documents,
    })
}

fn main() -> eframe::Result {
    let locale = Locale::default();
    i18n::set_locale(locale);
    let title = i18n::t(i18n::keys::APP_NAME);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(WINDOW_SIZE)
            .with_min_inner_size(WINDOW_MIN_SIZE)
            .with_title(&title),
        ..Default::default()
    };

    eframe::run_native(
        APP_ID,
        options,
        Box::new(move |cc| {
            Ok(match services() {
                Ok(services) => {
                    Box::new(ui::FacturadorApp::new(cc, services, server_url(), locale))
                        as Box<dyn eframe::App>
                }
                Err(message) => Box::new(ui::StartupError(message)),
            })
        }),
    )
}
