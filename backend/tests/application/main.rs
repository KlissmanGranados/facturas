mod backups;
mod bank_sync;
mod bank_sync_service;
mod blocking;
mod fakes;
mod grant_levels;
mod invoice_mail;
mod invoice_page;
mod maintenance;
mod notifications;
mod passkeys;
mod recurring;
mod recurring_generator;
mod smtp;
mod smtp_microsoft;
mod tax_units;
mod user_admin;

use facturas_backend::application::Services;
use facturas_backend::application::auth::{AuthService, ClientContext, LoginOutcome, Session};
use facturas_backend::application::exports::MAX_EXPORT_INVOICES;
use facturas_backend::application::ports::{ExportArchiver, ExportRepository};
use facturas_backend::domain::access::Permission;
use facturas_backend::domain::attachment::UploadedFile;
use facturas_backend::domain::bank::BankAccount;
use facturas_backend::domain::client::ClientInput;
use facturas_backend::domain::error::{ErrorCode, ErrorParam, Failure};
use facturas_backend::domain::export::{ExportKind, ExportStatus, MAX_EXPORT_ATTEMPTS};
use facturas_backend::domain::invoice::InvoiceDirection::{self, Issued, Received};
use facturas_backend::domain::invoice::{
    InvoiceFilterInput, InvoiceInput, InvoiceItemInput, InvoiceStatus, InvoiceTaxInput,
    InvoiceWithholdingInput,
};
use facturas_backend::domain::settings::{Language, SettingsInput, Theme};
use facturas_backend::domain::statement::{
    BankMovement, MAX_MOVEMENT_LIMIT, MovementDirection, MovementFilter, MovementFilterInput,
    ReconciliationStatus,
};
use facturas_backend::domain::tax::TaxInput;
use facturas_backend::domain::user::{Role, User, UserInput};
use facturas_backend::domain::withholding::{WithholdingBase, WithholdingInput};

use fakes::{FakeUpload, Memory};

trait LoginSession {
    async fn login_session(
        &self,
        username: &str,
        password: &str,
        client: &ClientContext,
    ) -> Result<Session, Failure>;
}

impl LoginSession for AuthService {
    async fn login_session(
        &self,
        username: &str,
        password: &str,
        client: &ClientContext,
    ) -> Result<Session, Failure> {
        match self.login(username, password, client).await? {
            LoginOutcome::Session(session) => Ok(session),
            LoginOutcome::MfaRequired(_) => panic!("unexpected MFA challenge"),
        }
    }
}

struct World {
    memory: Memory,
    services: Services,
    admin: User,
    owner: User,
    reader: User,
    stranger: User,
}

fn world() -> World {
    let memory = Memory::default();
    let services = memory.services();
    World {
        admin: memory.add_user("admin", Role::Admin),
        owner: memory.add_user("owner", Role::User),
        reader: memory.add_user("reader", Role::User),
        stranger: memory.add_user("stranger", Role::User),
        memory,
        services,
    }
}

async fn shared_world() -> World {
    let world = world();
    world
        .services
        .grants
        .grant(&world.owner, world.owner.id, "reader", None)
        .await
        .unwrap();
    world
}

fn code<T: std::fmt::Debug>(result: Result<T, Failure>) -> ErrorCode {
    result.unwrap_err().code
}

fn client_input(name: &str, document: &str) -> ClientInput {
    ClientInput {
        name: name.into(),
        document_type: "RIF".into(),
        document_number: document.into(),
        ..ClientInput::default()
    }
}

fn invoice_input(number: &str, client_id: i64) -> InvoiceInput {
    InvoiceInput {
        invoice_number: number.into(),
        date: "2026-11-20".into(),
        client_id,
        currency_code: "USD".into(),
        currency_symbol: "$".into(),
        exchange_rate: 40.0,
        rate_currency_code: "VES".into(),
        rate_currency_symbol: "Bs".into(),
        items: vec![InvoiceItemInput {
            description: "Service".into(),
            quantity: 2.0,
            unit_price: 50.0,
            base_unit_price: None,
        }],
        taxes: vec![],
        ..InvoiceInput::default()
    }
}

fn upload(name: &str, bytes: &[u8]) -> UploadedFile {
    UploadedFile {
        file_name: name.into(),
        content_type: "text/plain".into(),
        bytes: bytes.to_vec(),
    }
}

#[tokio::test]
async fn owner_has_owner_permission_and_others_need_a_grant() {
    let w = shared_world().await;
    let access = &w.services.access;
    assert_eq!(
        access.permission(&w.owner, w.owner.id).await.unwrap(),
        Permission::Owner
    );
    assert_eq!(
        access.permission(&w.reader, w.owner.id).await.unwrap(),
        Permission::Read
    );
    assert_eq!(
        code(access.permission(&w.stranger, w.owner.id).await),
        ErrorCode::AccessDenied
    );
    assert_eq!(
        code(access.permission(&w.admin, w.owner.id).await),
        ErrorCode::AccessBusinessForbidden
    );
    assert_eq!(
        code(access.permission(&w.admin, w.admin.id).await),
        ErrorCode::AccessBusinessForbidden
    );
    let granted = w.memory.add_admin_granted_user("granted");
    assert_eq!(
        access.permission(&granted, granted.id).await.unwrap(),
        Permission::Owner
    );
    assert_eq!(
        code(access.permission(&w.owner, 9999).await),
        ErrorCode::AccessDenied
    );
}

#[tokio::test]
async fn owner_writes_and_reader_only_reads() {
    let w = shared_world().await;
    let clients = &w.services.clients;
    clients
        .create(&w.owner, w.owner.id, &client_input("Acme", "J-1"))
        .await
        .unwrap();
    assert_eq!(clients.list(&w.reader, w.owner.id).await.unwrap().len(), 1);
    assert_eq!(
        code(
            clients
                .create(&w.reader, w.owner.id, &client_input("B", "J-2"))
                .await
        ),
        ErrorCode::AccessReadOnly
    );
    assert_eq!(
        code(clients.list(&w.stranger, w.owner.id).await),
        ErrorCode::AccessDenied
    );
    assert_eq!(
        code(
            clients
                .create(&w.stranger, w.owner.id, &client_input("B", "J-2"))
                .await
        ),
        ErrorCode::AccessDenied
    );
    assert_eq!(
        code(
            w.services
                .settings
                .save(&w.reader, w.owner.id, &SettingsInput::default())
                .await
        ),
        ErrorCode::AccessReadOnly
    );
    assert_eq!(
        code(w.services.taxes.delete(&w.reader, w.owner.id, 1).await),
        ErrorCode::AccessReadOnly
    );
}

#[tokio::test]
async fn only_admins_list_and_create_users() {
    let w = world();
    let input = UserInput {
        username: " New.User ".into(),
        display_name: "New".into(),
        password: "secret-password".into(),
        role: "user".into(),
    };
    assert_eq!(
        code(w.services.users.create(&w.owner, &input).await),
        ErrorCode::AccessAdminRequired
    );
    assert_eq!(
        code(w.services.users.list(&w.owner).await),
        ErrorCode::AccessAdminRequired
    );
    let created = w.services.users.create(&w.admin, &input).await.unwrap();
    assert_eq!(created.username, "new.user");
    assert_eq!(created.role, Role::User);
    assert_ne!(
        w.memory.password_hash_of("new.user").unwrap(),
        "secret-password"
    );
    assert_eq!(
        code(w.services.users.create(&w.admin, &input).await),
        ErrorCode::UserUsernameTaken
    );
    let usernames: Vec<String> = w
        .services
        .users
        .list(&w.admin)
        .await
        .unwrap()
        .into_iter()
        .map(|user| user.username)
        .collect();
    assert_eq!(
        usernames,
        vec!["admin", "new.user", "owner", "reader", "stranger"]
    );
}

#[tokio::test]
async fn user_creation_validates_before_storing() {
    let w = world();
    let input = UserInput {
        username: "ok-name".into(),
        display_name: "Ok".into(),
        password: "short".into(),
        role: "user".into(),
    };
    assert_eq!(
        code(w.services.users.create(&w.admin, &input).await),
        ErrorCode::UserPasswordTooShort
    );
}

fn setup_input(username: &str) -> UserInput {
    UserInput {
        username: username.into(),
        display_name: "Root".into(),
        password: "root-password".into(),
        role: "user".into(),
    }
}

#[tokio::test]
async fn setup_creates_a_pure_admin_only_with_the_token_and_only_once() {
    let memory = Memory::default();
    let services = memory.services();
    let setup = &services.setup;
    assert!(setup.needs_setup().await.unwrap());
    let token = setup.issue_token().await.unwrap().unwrap();
    assert!(token.len() >= 43, "256 bits as base64url");
    assert_eq!(
        code(
            setup
                .create_admin(Some("1.1.1.1"), "wrong", &setup_input("root"))
                .await
        ),
        ErrorCode::SetupTokenInvalid
    );
    assert!(setup.needs_setup().await.unwrap());
    assert_eq!(
        code(
            setup
                .create_admin(Some("1.1.1.1"), &token, &setup_input("x"))
                .await
        ),
        ErrorCode::UserUsernameInvalid
    );
    let created = setup
        .create_admin(Some("1.1.1.1"), &token, &setup_input(" Root "))
        .await
        .unwrap();
    assert_eq!(created.username, "root");
    assert_eq!(created.role, Role::Admin, "the requested role is ignored");
    assert!(!created.admin_granted);
    assert!(!setup.needs_setup().await.unwrap());
    assert_eq!(
        code(
            setup
                .create_admin(Some("1.1.1.1"), &token, &setup_input("other"))
                .await
        ),
        ErrorCode::SetupAlreadyDone
    );
    assert_eq!(setup.issue_token().await.unwrap(), None);
}

#[tokio::test]
async fn setup_token_attempts_are_rate_limited_per_address() {
    let memory = Memory::default();
    let services = memory.services();
    let setup = &services.setup;
    let token = setup.issue_token().await.unwrap().unwrap();
    for _ in 0..5 {
        assert_eq!(
            code(
                setup
                    .create_admin(Some("2.2.2.2"), "wrong", &setup_input("root"))
                    .await
            ),
            ErrorCode::SetupTokenInvalid
        );
    }
    assert_eq!(
        code(
            setup
                .create_admin(Some("2.2.2.2"), &token, &setup_input("root"))
                .await
        ),
        ErrorCode::AuthRateLimited
    );
    assert!(
        setup
            .create_admin(Some("3.3.3.3"), &token, &setup_input("root"))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn a_disabled_admin_does_not_count_as_an_existing_admin() {
    let memory = Memory::default();
    let services = memory.services();
    let admin = memory.add_user("admin", Role::Admin);
    assert!(!services.setup.needs_setup().await.unwrap());
    memory.disable(admin.id);
    assert!(services.setup.needs_setup().await.unwrap());
}

#[tokio::test]
async fn admin_operations_accept_pure_admins_and_granted_users_only() {
    let memory = Memory::default();
    let services = memory.services();
    let granted = memory.add_admin_granted_user("granted");
    let plain = memory.add_user("plain", Role::User);
    assert!(services.users.list(&granted).await.is_ok());
    assert!(
        services
            .users
            .list(&memory.add_user("pure", Role::Admin))
            .await
            .is_ok()
    );
    assert_eq!(
        code(services.users.list(&plain).await),
        ErrorCode::AccessAdminRequired
    );
}

#[tokio::test]
async fn a_pure_admin_has_no_accounts_and_cannot_share() {
    let w = world();
    assert!(
        w.services
            .grants
            .accounts(&w.admin)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        code(
            w.services
                .grants
                .grant(&w.admin, w.admin.id, "owner", None)
                .await
        ),
        ErrorCode::AccessBusinessForbidden
    );
    let granted = w.memory.add_admin_granted_user("granted");
    let accounts = w.services.grants.accounts(&granted).await.unwrap();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].permission, Permission::Owner);
}

fn client(ip: &str) -> ClientContext {
    ClientContext {
        ip: Some(ip.to_string()),
        user_agent: Some("tests".to_string()),
    }
}

#[tokio::test]
async fn login_does_not_reveal_whether_the_user_exists() {
    let w = world();
    let auth = &w.services.auth;
    let session = auth
        .login_session(" OWNER ", "password-owner", &client("1.1.1.1"))
        .await
        .unwrap();
    assert_eq!(session.user.id, w.owner.id);
    assert!(!session.refresh_token.is_empty());
    assert_eq!(
        auth.authenticate(&session.token.token).await.unwrap().id,
        w.owner.id
    );
    let wrong = auth
        .login_session("owner", "nope", &client("1.1.1.1"))
        .await
        .unwrap_err();
    let unknown = auth
        .login_session("ghost", "nope", &client("1.1.1.1"))
        .await
        .unwrap_err();
    assert_eq!(wrong, unknown);
    assert_eq!(wrong.code, ErrorCode::AuthInvalidCredentials);
    assert_eq!(
        code(auth.authenticate("garbage").await),
        ErrorCode::AuthTokenInvalid
    );
    assert_eq!(
        code(auth.authenticate("token-9999-1").await),
        ErrorCode::AuthTokenInvalid
    );
}

#[tokio::test]
async fn refresh_rotates_the_token_and_reuse_revokes_the_session() {
    let w = world();
    let auth = &w.services.auth;
    let first = auth
        .login_session("owner", "password-owner", &client("1.1.1.1"))
        .await
        .unwrap();
    let second = auth
        .refresh(&first.token.token, Some(&first.refresh_token))
        .await
        .unwrap();
    assert_ne!(second.refresh_token, first.refresh_token);
    assert_eq!(second.user.id, w.owner.id);
    assert_eq!(second.session_expires_at, first.session_expires_at);
    let replay = auth
        .refresh(&second.token.token, Some(&first.refresh_token))
        .await
        .unwrap_err();
    assert_eq!(replay.code, ErrorCode::AuthRefreshInvalid);
    assert_eq!(
        code(auth.authenticate(&second.token.token).await),
        ErrorCode::AuthTokenInvalid
    );
    assert_eq!(
        code(
            auth.refresh(&second.token.token, Some(&second.refresh_token))
                .await
        ),
        ErrorCode::AuthTokenInvalid
    );
}

#[tokio::test]
async fn refresh_without_a_token_is_rejected_and_logout_revokes() {
    let w = world();
    let auth = &w.services.auth;
    let session = auth
        .login_session("owner", "password-owner", &client("1.1.1.1"))
        .await
        .unwrap();
    assert_eq!(
        code(auth.refresh(&session.token.token, None).await),
        ErrorCode::AuthRefreshInvalid
    );
    auth.authenticate(&session.token.token).await.unwrap();
    auth.logout(&session.token.token).await.unwrap();
    auth.logout(&session.token.token).await.unwrap();
    assert_eq!(
        code(auth.authenticate(&session.token.token).await),
        ErrorCode::AuthTokenInvalid
    );
    assert_eq!(
        code(
            auth.refresh(&session.token.token, Some(&session.refresh_token))
                .await
        ),
        ErrorCode::AuthTokenInvalid
    );
}

#[tokio::test]
async fn login_failures_are_limited_per_address_and_user_and_reset_on_success() {
    let w = world();
    let auth = &w.services.auth;
    for _ in 0..4 {
        auth.login_session("owner", "nope", &client("1.1.1.1"))
            .await
            .unwrap_err();
    }
    auth.login_session("owner", "password-owner", &client("1.1.1.1"))
        .await
        .unwrap();
    for _ in 0..5 {
        assert_eq!(
            auth.login_session("owner", "nope", &client("1.1.1.1"))
                .await
                .unwrap_err()
                .code,
            ErrorCode::AuthInvalidCredentials
        );
    }
    let blocked = auth
        .login_session("owner", "password-owner", &client("1.1.1.1"))
        .await
        .unwrap_err();
    assert_eq!(blocked.code, ErrorCode::AuthRateLimited);
    assert!(blocked.param(ErrorParam::Seconds).is_some());
    auth.login_session("owner", "password-owner", &client("2.2.2.2"))
        .await
        .unwrap();
    auth.login_session("reader", "password-reader", &client("1.1.1.1"))
        .await
        .unwrap();
}

#[tokio::test]
async fn refresh_failures_are_limited_per_session() {
    let w = world();
    let auth = &w.services.auth;
    let session = auth
        .login_session("owner", "password-owner", &client("1.1.1.1"))
        .await
        .unwrap();
    for _ in 0..5 {
        let _ = auth.refresh(&session.token.token, None).await;
    }
    assert_eq!(
        code(
            auth.refresh(&session.token.token, Some(&session.refresh_token))
                .await
        ),
        ErrorCode::AuthRateLimited
    );
}

#[tokio::test]
async fn grant_rules() {
    let w = world();
    let grants = &w.services.grants;
    let grant = grants
        .grant(&w.owner, w.owner.id, " Reader ", None)
        .await
        .unwrap();
    assert_eq!(grant.reader.id, w.reader.id);
    assert_eq!(
        code(grants.grant(&w.owner, w.owner.id, "owner", None).await),
        ErrorCode::GrantSelf
    );
    assert_eq!(
        code(grants.grant(&w.owner, w.owner.id, "ghost", None).await),
        ErrorCode::UserNotFound
    );
    assert_eq!(
        code(grants.grant(&w.owner, w.owner.id, "reader", None).await),
        ErrorCode::GrantDuplicated
    );
    let readers = grants.readers(&w.owner, w.owner.id).await.unwrap();
    assert_eq!(readers.len(), 1);
    assert_eq!(readers[0].reader.username, "reader");
}

#[tokio::test]
async fn revoke_removes_access_on_the_next_request() {
    let w = shared_world().await;
    w.services
        .clients
        .list(&w.reader, w.owner.id)
        .await
        .unwrap();
    w.services
        .grants
        .revoke(&w.owner, w.owner.id, w.reader.id)
        .await
        .unwrap();
    assert_eq!(
        code(w.services.clients.list(&w.reader, w.owner.id).await),
        ErrorCode::AccessDenied
    );
    assert_eq!(
        code(
            w.services
                .grants
                .revoke(&w.owner, w.owner.id, w.reader.id)
                .await
        ),
        ErrorCode::GrantNotFound
    );
}

#[tokio::test]
async fn accounts_list_own_account_first_then_shared_by_username() {
    let w = world();
    w.services
        .grants
        .grant(&w.stranger, w.stranger.id, "reader", None)
        .await
        .unwrap();
    w.services
        .grants
        .grant(&w.owner, w.owner.id, "reader", None)
        .await
        .unwrap();
    let accounts = w.services.grants.accounts(&w.reader).await.unwrap();
    let shape: Vec<(String, Permission)> = accounts
        .into_iter()
        .map(|account| (account.owner.username, account.permission))
        .collect();
    assert_eq!(
        shape,
        vec![
            ("reader".to_string(), Permission::Owner),
            ("owner".to_string(), Permission::Read),
            ("stranger".to_string(), Permission::Read),
        ]
    );
}

#[tokio::test]
async fn client_rules_are_scoped_per_account() {
    let w = world();
    let clients = &w.services.clients;
    let acme = clients
        .create(&w.owner, w.owner.id, &client_input(" Acme ", " j-1 "))
        .await
        .unwrap();
    assert_eq!(acme.document_number, "J-1");
    let duplicated = clients
        .create(&w.owner, w.owner.id, &client_input("Other", "J-1"))
        .await
        .unwrap_err();
    assert_eq!(duplicated.code, ErrorCode::ClientDocumentDuplicated);
    assert_eq!(duplicated.param(ErrorParam::DocumentNumber), Some("J-1"));
    clients
        .create(&w.stranger, w.stranger.id, &client_input("Acme", "J-1"))
        .await
        .unwrap();
    clients
        .update(
            &w.owner,
            w.owner.id,
            acme.id,
            &client_input("Acme 2", "J-1"),
        )
        .await
        .unwrap();
    assert_eq!(
        code(
            clients
                .update(
                    &w.stranger,
                    w.stranger.id,
                    acme.id,
                    &client_input("X", "J-9")
                )
                .await
        ),
        ErrorCode::ClientNotFound
    );
    assert_eq!(
        code(clients.delete(&w.stranger, w.stranger.id, acme.id).await),
        ErrorCode::ClientNotFound
    );
}

#[tokio::test]
async fn client_with_invoices_cannot_be_deleted() {
    let w = world();
    let client = w
        .services
        .clients
        .create(&w.owner, w.owner.id, &client_input("Acme", "J-1"))
        .await
        .unwrap();
    w.services
        .invoices
        .create(&w.owner, w.owner.id, invoice_input("000001", client.id))
        .await
        .unwrap();
    let blocked = w
        .services
        .clients
        .delete(&w.owner, w.owner.id, client.id)
        .await
        .unwrap_err();
    assert_eq!(blocked.code, ErrorCode::ClientHasInvoices);
    assert_eq!(blocked.param(ErrorParam::Count), Some("1"));
    assert_eq!(
        w.services.clients.list(&w.owner, w.owner.id).await.unwrap()[0].invoice_count,
        1
    );
}

#[tokio::test]
async fn tax_names_are_unique_case_insensitively_per_account() {
    let w = world();
    let taxes = &w.services.taxes;
    let input = |name: &str| TaxInput {
        name: name.into(),
        rate: 16.0,
        is_default: true,
        active: true,
    };
    let iva = taxes
        .create(&w.owner, w.owner.id, &input("IVA"))
        .await
        .unwrap();
    assert_eq!(
        code(taxes.create(&w.owner, w.owner.id, &input(" iva ")).await),
        ErrorCode::TaxNameDuplicated
    );
    taxes
        .create(&w.stranger, w.stranger.id, &input("IVA"))
        .await
        .unwrap();
    let inactive = taxes
        .update(
            &w.owner,
            w.owner.id,
            iva.id,
            &TaxInput {
                active: false,
                ..input("IVA")
            },
        )
        .await
        .unwrap();
    assert!(!inactive.is_default);
    assert_eq!(
        code(
            taxes
                .update(&w.stranger, w.stranger.id, iva.id, &input("X"))
                .await
        ),
        ErrorCode::TaxNotFound
    );
    assert_eq!(
        code(taxes.delete(&w.owner, w.owner.id, 9999).await),
        ErrorCode::TaxNotFound
    );
}

#[tokio::test]
async fn withholding_names_are_unique_case_insensitively_per_account_and_owner_only() {
    let w = world();
    let withholdings = &w.services.withholdings;
    let input = |name: &str| WithholdingInput {
        name: name.into(),
        rate: 75.0,
        base: WithholdingBase::Taxes,
        base_tax_id: None,
        subtrahend: None,
        subtrahend_currency_code: None,
        subtrahend_currency_symbol: None,
        subtrahend_kind: None,
        subtrahend_factor: None,
        is_default: true,
        active: true,
    };
    let iva = withholdings
        .create(&w.owner, w.owner.id, &input("Ret. IVA"))
        .await
        .unwrap();
    assert_eq!(iva.base, WithholdingBase::Taxes);
    assert_eq!(
        code(
            withholdings
                .create(&w.owner, w.owner.id, &input(" ret. iva "))
                .await
        ),
        ErrorCode::WithholdingNameDuplicated
    );
    withholdings
        .create(&w.stranger, w.stranger.id, &input("Ret. IVA"))
        .await
        .unwrap();
    assert_eq!(
        code(
            withholdings
                .create(&w.stranger, w.owner.id, &input("Otra"))
                .await
        ),
        ErrorCode::AccessDenied
    );
    assert_eq!(
        code(
            withholdings
                .update(&w.stranger, w.stranger.id, iva.id, &input("X"))
                .await
        ),
        ErrorCode::WithholdingNotFound
    );
    assert_eq!(
        code(withholdings.delete(&w.owner, w.owner.id, 9999).await),
        ErrorCode::WithholdingNotFound
    );
    let inactive = withholdings
        .update(
            &w.owner,
            w.owner.id,
            iva.id,
            &WithholdingInput {
                active: false,
                ..input("Ret. IVA")
            },
        )
        .await
        .unwrap();
    assert!(!inactive.is_default);
    withholdings
        .delete(&w.owner, w.owner.id, iva.id)
        .await
        .unwrap();
}

#[tokio::test]
async fn invoice_withholdings_keep_only_own_catalog_links_and_reduce_the_amount_due() {
    let w = world();
    let own = w
        .services
        .clients
        .create(&w.owner, w.owner.id, &client_input("Acme", "J-1"))
        .await
        .unwrap();
    let foreign = w
        .services
        .withholdings
        .create(
            &w.stranger,
            w.stranger.id,
            &WithholdingInput {
                name: "Ret. IVA".into(),
                rate: 75.0,
                base: WithholdingBase::Taxes,
                base_tax_id: None,
                subtrahend: None,
                subtrahend_currency_code: None,
                subtrahend_currency_symbol: None,
                subtrahend_kind: None,
                subtrahend_factor: None,
                is_default: false,
                active: true,
            },
        )
        .await
        .unwrap();
    let created = w
        .services
        .invoices
        .create(
            &w.owner,
            w.owner.id,
            InvoiceInput {
                taxes: vec![InvoiceTaxInput {
                    tax_id: None,
                    key: None,
                    name: "IVA".into(),
                    rate: 16.0,
                }],
                withholdings: vec![InvoiceWithholdingInput {
                    withholding_id: Some(foreign.id),
                    name: "Ret. IVA".into(),
                    rate: 75.0,
                    base: WithholdingBase::Taxes,
                    base_tax_key: None,
                    subtrahend: None,
                    subtrahend_currency_code: None,
                    subtrahend_currency_symbol: None,
                    subtrahend_kind: None,
                    subtrahend_factor: None,
                    tax_unit_value: None,
                }],
                ..invoice_input("1", own.id)
            },
        )
        .await
        .unwrap();
    assert_eq!(created.invoice.withholdings[0].withholding_id, None);
    let totals = created.invoice.totals();
    assert_eq!(totals.total, 116.0);
    assert_eq!(totals.withholdings_total, 12.0);
    assert_eq!(totals.amount_due, 104.0);
}

#[tokio::test]
async fn subtrahend_currency_must_be_the_invoice_or_the_rate_currency_on_create_and_on_update() {
    let w = world();
    let client = w
        .services
        .clients
        .create(&w.owner, w.owner.id, &client_input("Acme", "J-1"))
        .await
        .unwrap();
    let subtrahend_input = |number: &str,
                            (currency, rate_currency, rate): (&str, &str, f64),
                            (amount, code, symbol): (f64, &str, &str),
                            unit_price: f64| InvoiceInput {
        currency_code: currency.into(),
        rate_currency_code: rate_currency.into(),
        exchange_rate: rate,
        items: vec![InvoiceItemInput {
            description: "Service".into(),
            quantity: 1.0,
            unit_price,
            base_unit_price: None,
        }],
        withholdings: vec![InvoiceWithholdingInput {
            withholding_id: None,
            name: "Ret. ISLR".into(),
            rate: 3.0,
            base: WithholdingBase::Subtotal,
            base_tax_key: None,
            subtrahend: Some(amount),
            subtrahend_currency_code: Some(code.into()),
            subtrahend_currency_symbol: Some(symbol.into()),
            subtrahend_kind: None,
            subtrahend_factor: None,
            tax_unit_value: None,
        }],
        ..invoice_input(number, client.id)
    };
    let failure = w
        .services
        .invoices
        .create(
            &w.owner,
            w.owner.id,
            subtrahend_input("1", ("USD", "VES", 0.025), (5.0, "EUR", "EUR"), 1000.0),
        )
        .await
        .unwrap_err();
    assert_eq!(
        failure.code,
        ErrorCode::InvoiceSubtrahendCurrencyUnavailable
    );
    assert_eq!(failure.param(ErrorParam::Name), Some("Ret. ISLR"));
    assert_eq!(failure.param(ErrorParam::Currency), Some("EUR"));
    let created = w
        .services
        .invoices
        .create(
            &w.owner,
            w.owner.id,
            subtrahend_input("1", ("USD", "VES", 0.025), (400.0, "ves", "Bs"), 1000.0),
        )
        .await
        .unwrap();
    let totals = created.invoice.totals();
    assert_eq!(created.invoice.withholdings[0].subtrahend, Some(400.0));
    assert_eq!(
        created.invoice.withholdings[0]
            .subtrahend_currency_code
            .as_deref(),
        Some("VES")
    );
    assert_eq!(totals.withholdings_total, 20.0);
    assert_eq!(totals.amount_due, 980.0);
    let failure = w
        .services
        .invoices
        .update(
            &w.owner,
            w.owner.id,
            created.invoice.id,
            subtrahend_input("1", ("USD", "VES", 0.025), (5.0, "EUR", "EUR"), 1000.0),
        )
        .await
        .unwrap_err();
    assert_eq!(
        failure.code,
        ErrorCode::InvoiceSubtrahendCurrencyUnavailable
    );
    let kept = w
        .services
        .invoices
        .update(
            &w.owner,
            w.owner.id,
            created.invoice.id,
            subtrahend_input("1", ("VES", "USD", 0.025), (400.0, "VES", "Bs"), 1000.0),
        )
        .await
        .unwrap();
    assert_eq!(kept.invoice.totals().withholdings_total, 0.0);
    assert_eq!(kept.invoice.withholdings[0].subtrahend, Some(400.0));
}

#[tokio::test]
async fn subtrahend_in_the_rate_currency_or_the_invoice_currency_is_converted_or_taken_as_is() {
    let w = world();
    let client = w
        .services
        .clients
        .create(&w.owner, w.owner.id, &client_input("Acme", "J-1"))
        .await
        .unwrap();
    let build = |number: &str,
                 currency: &str,
                 rate_currency: &str,
                 rate: f64,
                 price: f64,
                 sub: (f64, &str, &str)| InvoiceInput {
        currency_code: currency.into(),
        rate_currency_code: rate_currency.into(),
        exchange_rate: rate,
        items: vec![InvoiceItemInput {
            description: "Service".into(),
            quantity: 1.0,
            unit_price: price,
            base_unit_price: None,
        }],
        withholdings: vec![InvoiceWithholdingInput {
            withholding_id: None,
            name: "Ret. ISLR".into(),
            rate: 3.0,
            base: WithholdingBase::Subtotal,
            base_tax_key: None,
            subtrahend: Some(sub.0),
            subtrahend_currency_code: Some(sub.1.into()),
            subtrahend_currency_symbol: Some(sub.2.into()),
            subtrahend_kind: None,
            subtrahend_factor: None,
            tax_unit_value: None,
        }],
        ..invoice_input(number, client.id)
    };
    let usd_on_ves = w
        .services
        .invoices
        .create(
            &w.owner,
            w.owner.id,
            build("1", "VES", "USD", 40.0, 100000.0, (10.0, "usd", "$")),
        )
        .await
        .unwrap();
    let withholding = &usd_on_ves.invoice.withholdings[0];
    assert_eq!(
        usd_on_ves.invoice.subtrahend_converted(withholding),
        Some(400.0)
    );
    assert_eq!(usd_on_ves.invoice.totals().withholdings_total, 2600.0);
    let eur_on_eur = w
        .services
        .invoices
        .create(
            &w.owner,
            w.owner.id,
            build("2", "EUR", "USD", 1.1, 1000.0, (5.0, "EUR", "EUR")),
        )
        .await
        .unwrap();
    let withholding = &eur_on_eur.invoice.withholdings[0];
    assert_eq!(
        eur_on_eur.invoice.subtrahend_converted(withholding),
        Some(5.0)
    );
    assert_eq!(eur_on_eur.invoice.totals().withholdings_total, 25.0);
}

#[tokio::test]
async fn withholding_subtrahend_needs_its_currency_and_clears_it_without_a_subtrahend() {
    let w = world();
    let input =
        |subtrahend: Option<f64>, code: Option<&str>, symbol: Option<&str>| WithholdingInput {
            name: "Ret. ISLR".into(),
            rate: 3.0,
            base: WithholdingBase::Subtotal,
            base_tax_id: None,
            subtrahend,
            subtrahend_currency_code: code.map(Into::into),
            subtrahend_currency_symbol: symbol.map(Into::into),
            subtrahend_kind: None,
            subtrahend_factor: None,
            is_default: false,
            active: true,
        };
    let failure = w
        .services
        .withholdings
        .create(&w.owner, w.owner.id, &input(Some(10.0), Some("USD"), None))
        .await
        .unwrap_err();
    assert_eq!(
        failure.code,
        ErrorCode::WithholdingSubtrahendCurrencyRequired
    );
    let created = w
        .services
        .withholdings
        .create(
            &w.owner,
            w.owner.id,
            &input(Some(10.0), Some(" usd "), Some("$")),
        )
        .await
        .unwrap();
    assert_eq!(created.subtrahend_currency_code.as_deref(), Some("USD"));
    assert_eq!(created.subtrahend_currency_symbol.as_deref(), Some("$"));
    let cleared = w
        .services
        .withholdings
        .update(
            &w.owner,
            w.owner.id,
            created.id,
            &input(None, Some("USD"), Some("$")),
        )
        .await
        .unwrap();
    assert_eq!(cleared.subtrahend_currency_code, None);
    assert_eq!(cleared.subtrahend_currency_symbol, None);
}

#[tokio::test]
async fn invoice_rules_are_scoped_per_account() {
    let w = world();
    let own = w
        .services
        .clients
        .create(&w.owner, w.owner.id, &client_input("Acme", "J-1"))
        .await
        .unwrap();
    let foreign = w
        .services
        .clients
        .create(&w.stranger, w.stranger.id, &client_input("Other", "J-2"))
        .await
        .unwrap();
    let foreign_tax = w
        .services
        .taxes
        .create(
            &w.stranger,
            w.stranger.id,
            &TaxInput {
                name: "IVA".into(),
                rate: 16.0,
                is_default: false,
                active: true,
            },
        )
        .await
        .unwrap();
    let invoices = &w.services.invoices;
    assert_eq!(
        code(
            invoices
                .create(&w.owner, w.owner.id, invoice_input("1", foreign.id))
                .await
        ),
        ErrorCode::InvoiceClientInvalid
    );
    let created = invoices
        .create(
            &w.owner,
            w.owner.id,
            InvoiceInput {
                taxes: vec![InvoiceTaxInput {
                    tax_id: Some(foreign_tax.id),
                    key: None,
                    name: "IVA".into(),
                    rate: 16.0,
                }],
                ..invoice_input("000007", own.id)
            },
        )
        .await
        .unwrap();
    assert_eq!(created.invoice.taxes[0].tax_id, None);
    assert_eq!(created.invoice.totals().total, 116.0);
    assert_eq!(created.client_name, "Acme");
    // The server numbers collection notes: the typed "000007" is ignored.
    assert_eq!(created.invoice.invoice_number, "000001");
    assert_eq!(
        invoices
            .next_number(&w.owner, w.owner.id, Issued, true)
            .await
            .unwrap(),
        "000002"
    );
    assert_eq!(
        invoices
            .next_number(&w.stranger, w.stranger.id, Issued, true)
            .await
            .unwrap(),
        "000001"
    );
    invoices
        .update(
            &w.owner,
            w.owner.id,
            created.invoice.id,
            invoice_input("000007", own.id),
        )
        .await
        .unwrap();
    assert_eq!(
        code(
            invoices
                .get(&w.stranger, w.stranger.id, created.invoice.id)
                .await
        ),
        ErrorCode::InvoiceNotFound
    );
    assert_eq!(
        code(
            invoices
                .update(
                    &w.stranger,
                    w.stranger.id,
                    created.invoice.id,
                    invoice_input("9", foreign.id)
                )
                .await
        ),
        ErrorCode::InvoiceNotFound
    );
    assert_eq!(
        invoices
            .last_exchange_rate(&w.owner, w.owner.id, Issued, "usd", "ves")
            .await
            .unwrap(),
        Some(40.0)
    );
    assert_eq!(
        code(
            invoices
                .list(
                    &w.owner,
                    w.owner.id,
                    &InvoiceFilterInput {
                        date_from: "2026-12-01".into(),
                        date_to: "2026-01-01".into(),
                        ..InvoiceFilterInput::default()
                    }
                )
                .await
        ),
        ErrorCode::InvoiceFilterDateRangeInvalid
    );
}

#[tokio::test]
async fn settings_default_until_saved_and_never_touch_invoices() {
    let w = shared_world().await;
    let defaults = w
        .services
        .settings
        .get(&w.reader, w.owner.id)
        .await
        .unwrap();
    assert_eq!(defaults.currency_code, "USD");
    let saved = w
        .services
        .settings
        .save(
            &w.owner,
            w.owner.id,
            &SettingsInput {
                currency_code: "ves".into(),
                currency_symbol: "Bs".into(),
                theme: "light".into(),
                locale: "en".into(),
                ..SettingsInput::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(saved.currency_code, "VES");
    assert_eq!(saved.theme, Theme::Light);
    assert_eq!(saved.locale, Language::En);
    assert_eq!(
        w.services
            .settings
            .get(&w.reader, w.owner.id)
            .await
            .unwrap(),
        saved
    );
}

#[tokio::test]
async fn attachments_upload_download_and_cleanup() {
    let w = shared_world().await;
    let client = w
        .services
        .clients
        .create(&w.owner, w.owner.id, &client_input("Acme", "J-1"))
        .await
        .unwrap();
    let invoice = w
        .services
        .invoices
        .create(&w.owner, w.owner.id, invoice_input("1", client.id))
        .await
        .unwrap();
    let attachments = &w.services.attachments;
    let id = invoice.invoice.id;
    assert_eq!(
        code(
            attachments
                .upload(&w.owner, w.owner.id, id, &mut FakeUpload::new(vec![]))
                .await
        ),
        ErrorCode::AttachmentFileMissing
    );
    assert_eq!(
        code(
            attachments
                .upload(
                    &w.reader,
                    w.owner.id,
                    id,
                    &mut FakeUpload::new(vec![Ok(upload("a.txt", b"a"))])
                )
                .await
        ),
        ErrorCode::AccessReadOnly
    );
    let failing = FakeUpload::new(vec![
        Ok(upload("a.txt", b"a")),
        Err(ErrorCode::AttachmentTooLarge.into()),
    ]);
    let mut failing = failing;
    assert_eq!(
        code(
            attachments
                .upload(&w.owner, w.owner.id, id, &mut failing)
                .await
        ),
        ErrorCode::AttachmentTooLarge
    );
    assert_eq!(w.memory.file_count(), 0);
    assert_eq!(w.memory.attachment_count(), 0);
    let stored = attachments
        .upload(
            &w.owner,
            w.owner.id,
            id,
            &mut FakeUpload::new(vec![
                Ok(upload("a.txt", b"hello")),
                Ok(upload("b.txt", b"bye")),
            ]),
        )
        .await
        .unwrap();
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0].size_bytes, 5);
    assert!(stored.iter().all(|a| !a.send_by_email), "off by default");
    let download = attachments
        .download(&w.reader, w.owner.id, id, stored[0].id)
        .await
        .unwrap();
    assert_eq!(download.bytes, b"hello");
    assert_eq!(
        code(
            attachments
                .download(&w.stranger, w.owner.id, id, stored[0].id)
                .await
        ),
        ErrorCode::AccessDenied
    );
    assert_eq!(
        code(
            attachments
                .delete(&w.reader, w.owner.id, id, stored[0].id)
                .await
        ),
        ErrorCode::AccessReadOnly
    );
    attachments
        .delete(&w.owner, w.owner.id, id, stored[0].id)
        .await
        .unwrap();
    assert_eq!(w.memory.file_count(), 1);
    w.services
        .invoices
        .delete(&w.owner, w.owner.id, id)
        .await
        .unwrap();
    assert_eq!(w.memory.file_count(), 0);
    assert_eq!(
        code(attachments.list(&w.owner, w.owner.id, id).await),
        ErrorCode::InvoiceNotFound
    );
}

#[tokio::test]
async fn cors_preflight_allows_the_web_client() {
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::header::{
        ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS, ACCESS_CONTROL_ALLOW_ORIGIN,
        ACCESS_CONTROL_EXPOSE_HEADERS, ACCESS_CONTROL_REQUEST_HEADERS,
        ACCESS_CONTROL_REQUEST_METHOD, ORIGIN,
    };
    use axum::http::{Method, Request, StatusCode};
    use facturas_backend::infrastructure::export::files::LocalExportArchiver;
    use facturas_backend::infrastructure::http::router::router;
    use facturas_backend::infrastructure::http::state::AppState;
    use facturas_backend::infrastructure::i18n::Catalog;
    use facturas_backend::infrastructure::storage::local::LocalFileStorage;
    use tower::ServiceExt;

    let scratch = std::env::temp_dir().join(format!("facturas-cors-{}", std::process::id()));
    let storage = Arc::new(LocalFileStorage::new(scratch.join("a")).await.unwrap());
    let state = AppState {
        services: Arc::new(Memory::default().services()),
        catalog: Arc::new(Catalog::load(Language::Es).unwrap()),
        max_upload_bytes: 1024,
        refresh_cookie_secure: true,
        trust_proxy_headers: false,
        exports: Arc::new(
            LocalExportArchiver::new(scratch.join("e"), storage)
                .await
                .unwrap(),
        ),
    };
    let app = router(state, &["http://localhost:8081".to_string()]);
    let preflight = Request::builder()
        .method(Method::OPTIONS)
        .uri("/api/v1/accounts/1/invoices/1/attachments/1")
        .header(ORIGIN, "http://localhost:8081")
        .header(ACCESS_CONTROL_REQUEST_METHOD, "DELETE")
        .header(
            ACCESS_CONTROL_REQUEST_HEADERS,
            "authorization, content-type, accept-language",
        )
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(preflight).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers();
    assert_eq!(
        headers[ACCESS_CONTROL_ALLOW_ORIGIN],
        "http://localhost:8081"
    );
    let methods = headers[ACCESS_CONTROL_ALLOW_METHODS]
        .to_str()
        .unwrap()
        .to_uppercase();
    for method in ["GET", "POST", "PUT", "DELETE", "OPTIONS"] {
        assert!(methods.contains(method), "{methods}");
    }
    let allowed = headers[ACCESS_CONTROL_ALLOW_HEADERS]
        .to_str()
        .unwrap()
        .to_lowercase();
    for header in ["authorization", "content-type", "accept-language"] {
        assert!(allowed.contains(header), "{allowed}");
    }

    let simple = Request::builder()
        .uri("/api/v1/health")
        .header(ORIGIN, "http://localhost:8081")
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(simple).await.unwrap();
    let exposed = response.headers()[ACCESS_CONTROL_EXPOSE_HEADERS]
        .to_str()
        .unwrap()
        .to_lowercase();
    assert!(exposed.contains("content-disposition"), "{exposed}");

    let foreign = Request::builder()
        .uri("/api/v1/health")
        .header(ORIGIN, "http://evil.example")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(foreign).await.unwrap();
    assert!(!response.headers().contains_key(ACCESS_CONTROL_ALLOW_ORIGIN));
}

#[tokio::test]
async fn invoice_status_defaults_to_pending_and_only_the_owner_changes_it() {
    let w = shared_world().await;
    let client = w
        .services
        .clients
        .create(&w.owner, w.owner.id, &client_input("Acme", "J-1"))
        .await
        .unwrap();
    let invoices = &w.services.invoices;
    let created = invoices
        .create(&w.owner, w.owner.id, invoice_input("1", client.id))
        .await
        .unwrap();
    let id = created.invoice.id;
    assert_eq!(created.invoice.status, InvoiceStatus::Pending);
    assert_eq!(
        code(
            invoices
                .set_status(&w.reader, w.owner.id, id, "PAGADA")
                .await
        ),
        ErrorCode::AccessReadOnly
    );
    assert_eq!(
        code(
            invoices
                .set_status(&w.owner, w.owner.id, id, "pagado")
                .await
        ),
        ErrorCode::InvoiceStatusInvalid
    );
    assert_eq!(
        code(
            invoices
                .set_status(&w.owner, w.owner.id, id + 99, "PAGADA")
                .await
        ),
        ErrorCode::InvoiceNotFound
    );
    let paid = invoices
        .set_status(&w.owner, w.owner.id, id, "PAGADA")
        .await
        .unwrap();
    assert_eq!(paid.invoice.status, InvoiceStatus::Paid);
    let edited = invoices
        .update(&w.owner, w.owner.id, id, invoice_input("1", client.id))
        .await
        .unwrap();
    assert_eq!(edited.invoice.status, InvoiceStatus::Paid);
    let voided = invoices
        .set_status(&w.owner, w.owner.id, id, "ANULADA")
        .await
        .unwrap();
    assert_eq!(voided.invoice.status, InvoiceStatus::Voided);
    let read = invoices.get(&w.reader, w.owner.id, id).await.unwrap();
    assert_eq!(read.invoice.status, InvoiceStatus::Voided);
}

async fn export_world() -> (World, i64, i64) {
    let w = shared_world().await;
    let client = w
        .services
        .clients
        .create(&w.owner, w.owner.id, &client_input("Acme", "J-1"))
        .await
        .unwrap();
    let mut ids = Vec::new();
    for number in ["000001", "000002"] {
        ids.push(
            w.services
                .invoices
                .create(&w.owner, w.owner.id, invoice_input(number, client.id))
                .await
                .unwrap()
                .invoice
                .id,
        );
    }
    w.services
        .attachments
        .upload(
            &w.owner,
            w.owner.id,
            ids[0],
            &mut FakeUpload::new(vec![
                Ok(upload("a.txt", b"alpha")),
                Ok(upload("b.png", b"beta")),
            ]),
        )
        .await
        .unwrap();
    (w, ids[0], ids[1])
}

#[tokio::test]
async fn export_requests_are_validated_queued_and_idempotent() {
    let (w, first, second) = export_world().await;
    let exports = &w.services.exports;
    let owner = w.owner.id;
    assert_eq!(
        code(exports.request(&w.owner, owner, &[], Issued, None).await),
        ErrorCode::InvoiceExportEmpty
    );
    let too_many: Vec<i64> = (1..=i64::try_from(MAX_EXPORT_INVOICES).unwrap() + 1).collect();
    let failure = exports
        .request(&w.owner, owner, &too_many, Issued, None)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::InvoiceExportTooMany);
    assert_eq!(
        failure.param(ErrorParam::Max),
        Some(MAX_EXPORT_INVOICES.to_string().as_str())
    );
    assert_eq!(
        code(
            exports
                .request(&w.owner, owner, &[first, 999], Issued, None)
                .await
        ),
        ErrorCode::InvoiceNotFound
    );
    assert_eq!(
        code(
            exports
                .request(&w.stranger, owner, &[first], Issued, None)
                .await
        ),
        ErrorCode::AccessDenied
    );
    assert_eq!(
        code(
            exports
                .request(&w.owner, owner, &[first], Issued, Some("21/11/2026"))
                .await
        ),
        ErrorCode::ExportTimestampInvalid
    );
    assert_eq!(w.memory.export_count(), 0, "nothing queued on errors");
    assert_eq!(w.memory.wakes(), 0);

    let queued = exports
        .request(
            &w.reader,
            owner,
            &[second, first, second],
            Issued,
            Some("2026-11-21T08:05:09"),
        )
        .await
        .unwrap();
    assert_eq!(queued.status(), ExportStatus::Processing);
    assert_eq!(queued.invoice_ids, [second, first]);
    assert_eq!(queued.file_name, "facturador-20261121T080509.zip");
    assert_eq!(w.memory.wakes(), 1);
    let again = exports
        .request(&w.reader, owner, &[first, second], Issued, None)
        .await
        .unwrap();
    assert_eq!(again.id, queued.id, "same selection while processing");
    let owners = exports
        .request(&w.owner, owner, &[first, second], Issued, None)
        .await
        .unwrap();
    assert_ne!(owners.id, queued.id, "each requester has their own exports");
    assert_eq!(w.memory.export_count(), 2);

    let listed: Vec<i64> = exports
        .list(&w.reader, owner)
        .await
        .unwrap()
        .iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(listed, [queued.id]);
    assert_eq!(
        code(exports.get(&w.owner, owner, queued.id).await),
        ErrorCode::ExportNotFound
    );
    assert_eq!(
        code(exports.download(&w.reader, owner, queued.id).await),
        ErrorCode::ExportNotReady
    );
}

#[tokio::test]
async fn invoice_csv_and_pdf_exports_keep_the_zip_default_and_queue_requested_formats() {
    let (w, first, second) = export_world().await;
    let exports = &w.services.exports;

    let csv = exports
        .request_with_kind(
            &w.reader,
            w.owner.id,
            &[first, second],
            Issued,
            None,
            ExportKind::InvoiceCsv,
            Some("invoices.csv"),
        )
        .await
        .unwrap();
    assert_eq!(csv.kind, ExportKind::InvoiceCsv);
    assert_eq!(csv.file_name, "invoices.csv");
    assert_eq!(csv.invoice_ids, [first, second]);

    let pdf = exports
        .request_with_kind(
            &w.reader,
            w.owner.id,
            &[first],
            Issued,
            None,
            ExportKind::InvoicePdf,
            Some("invoice.pdf"),
        )
        .await
        .unwrap();
    assert_eq!(pdf.kind, ExportKind::InvoicePdf);
    assert_eq!(pdf.file_name, "invoice.pdf");
    assert!(w.services.export_worker.run_once().await.unwrap());
    assert!(w.services.export_worker.run_once().await.unwrap());
    assert_eq!(
        w.memory.archive(csv.id).unwrap().kind,
        ExportKind::InvoiceCsv
    );
    assert_eq!(
        w.memory.archive(pdf.id).unwrap().kind,
        ExportKind::InvoicePdf
    );
}

#[tokio::test]
async fn movement_exports_validate_and_queue_ids_or_filtered_movements() {
    let w = shared_world().await;
    let account = BankAccount {
        id: 501,
        bank_code: "0134".into(),
        alias: "Main".into(),
        account_mask: "0001".into(),
        currency_code: "VES".into(),
        movement_count: 1,
        created_at: chrono::Utc::now(),
    };
    let movement = BankMovement {
        id: 601,
        bank_account_id: account.id,
        import_id: 1,
        booked_on: chrono::NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
        reference: "00001234567890123456".into(),
        description: "Invoice payment".into(),
        amount_cents: 1250,
        balance_cents: None,
        bank_tx_code: None,
        line_no: 1,
        reconciliation_status: ReconciliationStatus::Unmatched,
        linked_invoice_id: None,
        linked_pocket_id: None,
    };
    w.memory.add_bank_account(w.owner.id, account.clone());
    w.memory.add_bank_movement(w.owner.id, movement.clone());

    let filter = MovementFilterInput {
        status: " unmatched ".into(),
        direction: " Credit ".into(),
        q: "  payment  ".into(),
        limit: Some(20),
        offset: Some(40),
        ..MovementFilterInput::default()
    };
    let queued = w
        .services
        .exports
        .request_movements(&w.reader, w.owner.id, None, Some(&filter), "movements.csv")
        .await
        .unwrap();
    assert!(w.memory.movement_page_queries().is_empty());
    assert!(queued.movement_ids.is_empty());
    assert_eq!(
        queued.movement_filter,
        Some(MovementFilter {
            status: Some(ReconciliationStatus::Unmatched),
            direction: Some(MovementDirection::Credit),
            text: Some("payment".into()),
            amount: None,
            from: None,
            to: None,
            bank_account_id: None,
            limit: MAX_MOVEMENT_LIMIT,
            offset: 0,
        })
    );
    let equivalent_filter = MovementFilterInput {
        status: "UNMATCHED".into(),
        direction: "credit".into(),
        q: "payment".into(),
        limit: Some(MAX_MOVEMENT_LIMIT),
        offset: Some(0),
        ..MovementFilterInput::default()
    };
    let equivalent = w
        .services
        .exports
        .request_movements(
            &w.reader,
            w.owner.id,
            None,
            Some(&equivalent_filter),
            "other-name.csv",
        )
        .await
        .unwrap();
    assert_eq!(equivalent.id, queued.id);

    let explicit = w
        .services
        .exports
        .request_movements(
            &w.reader,
            w.owner.id,
            Some(&[movement.id, movement.id]),
            None,
            "selected.csv",
        )
        .await
        .unwrap();
    assert_eq!(explicit.movement_ids, [movement.id]);
    assert_ne!(explicit.id, queued.id);
    let explicit_duplicate = w
        .services
        .exports
        .request_movements(
            &w.reader,
            w.owner.id,
            Some(&[movement.id, movement.id]),
            None,
            "another-selected.csv",
        )
        .await
        .unwrap();
    assert_eq!(explicit_duplicate.id, explicit.id);

    assert_eq!(
        code(
            w.services
                .exports
                .request_movements(&w.reader, w.owner.id, None, None, "invalid.csv")
                .await
        ),
        ErrorCode::RequestMalformedJson
    );
    let invalid_filter = MovementFilterInput {
        from: "not-a-date".into(),
        ..MovementFilterInput::default()
    };
    assert_eq!(
        code(
            w.services
                .exports
                .request_movements(
                    &w.reader,
                    w.owner.id,
                    None,
                    Some(&invalid_filter),
                    "invalid-date.csv",
                )
                .await
        ),
        ErrorCode::BankMovementDateInvalid
    );
    assert_eq!(
        code(
            w.services
                .exports
                .request_movements(&w.stranger, w.owner.id, None, Some(&filter), "denied.csv")
                .await
        ),
        ErrorCode::AccessDenied
    );

    assert!(w.services.export_worker.run_once().await.unwrap());
    assert!(w.services.export_worker.run_once().await.unwrap());
    assert_eq!(w.memory.archive(explicit.id).unwrap().movements, [movement]);
    assert_eq!(
        w.memory.archive(explicit.id).unwrap().bank_accounts,
        [account]
    );
}

#[tokio::test]
async fn movement_filter_worker_pages_and_writes_all_matches() {
    let w = shared_world().await;
    let account = BankAccount {
        id: 501,
        bank_code: "0134".into(),
        alias: "Main".into(),
        account_mask: "0001".into(),
        currency_code: "VES".into(),
        movement_count: 501,
        created_at: chrono::Utc::now(),
    };
    w.memory.add_bank_account(w.owner.id, account);
    for id in 1..=501 {
        w.memory.add_bank_movement(
            w.owner.id,
            BankMovement {
                id,
                bank_account_id: 501,
                import_id: 1,
                booked_on: chrono::NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
                reference: format!("REF-{id}"),
                description: format!("Movement {id}"),
                amount_cents: 1250,
                balance_cents: None,
                bank_tx_code: None,
                line_no: i32::try_from(id).unwrap(),
                reconciliation_status: ReconciliationStatus::Unmatched,
                linked_invoice_id: None,
                linked_pocket_id: None,
            },
        );
    }
    let queued = w
        .services
        .exports
        .request_movements(
            &w.reader,
            w.owner.id,
            None,
            Some(&MovementFilterInput::default()),
            "all-movements.csv",
        )
        .await
        .unwrap();
    assert!(w.memory.movement_page_queries().is_empty());

    assert!(w.services.export_worker.run_once().await.unwrap());
    // Keyset pages: no offset, two pages of the maximum size.
    let pages = w.memory.movement_page_queries();
    assert_eq!(pages, [(0, MAX_MOVEMENT_LIMIT), (0, MAX_MOVEMENT_LIMIT)]);
    let finished = w
        .services
        .exports
        .get(&w.reader, w.owner.id, queued.id)
        .await
        .unwrap();
    assert_eq!(finished.record_count(), 501);
    let archive = w.memory.archive(queued.id).unwrap();
    assert_eq!(archive.movements.len(), 501);
    // The list order: newest booking, then import, line and id, descending.
    assert_eq!(archive.movements.first().unwrap().id, 501);
    assert_eq!(archive.movements.last().unwrap().id, 1);
}

fn bank_account_fixture(id: i64) -> BankAccount {
    BankAccount {
        id,
        bank_code: "0134".into(),
        alias: format!("Account {id}"),
        account_mask: "0001".into(),
        currency_code: "VES".into(),
        movement_count: 0,
        created_at: chrono::Utc::now(),
    }
}

fn movement_fixture(id: i64, bank_account_id: i64) -> BankMovement {
    BankMovement {
        id,
        bank_account_id,
        import_id: 1,
        booked_on: chrono::NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
        reference: format!("REF-{id}"),
        description: format!("Movement {id}"),
        amount_cents: 1250,
        balance_cents: None,
        bank_tx_code: None,
        line_no: i32::try_from(id).unwrap(),
        reconciliation_status: ReconciliationStatus::Unmatched,
        linked_invoice_id: None,
        linked_pocket_id: None,
    }
}

#[tokio::test]
async fn filtered_movement_export_uses_keyset_pages_and_batches_bank_accounts() {
    let w = shared_world().await;
    for account in [501, 502] {
        w.memory
            .add_bank_account(w.owner.id, bank_account_fixture(account));
    }
    for id in 1..=501 {
        w.memory
            .add_bank_movement(w.owner.id, movement_fixture(id, 501 + id % 2));
    }
    let queued = w
        .services
        .exports
        .request_movements(
            &w.reader,
            w.owner.id,
            None,
            Some(&MovementFilterInput::default()),
            "all.csv",
        )
        .await
        .unwrap();
    w.memory.reset_calls();
    assert!(w.services.export_worker.run_once().await.unwrap());

    assert_eq!(
        w.memory.calls("statements.list_movements"),
        0,
        "no offset paging"
    );
    assert_eq!(w.memory.calls("statements.list_movements_after"), 2);
    assert_eq!(w.memory.calls("bank_accounts.find"), 0);
    assert_eq!(
        w.memory.calls("bank_accounts.find_many"),
        1,
        "accounts are fetched once, together, and reused by later pages"
    );
    let archive = w.memory.archive(queued.id).unwrap();
    let ids: Vec<i64> = archive.movements.iter().map(|m| m.id).collect();
    assert_eq!(ids, (1..=501).rev().collect::<Vec<_>>());
    let mut accounts: Vec<i64> = archive.bank_accounts.iter().map(|a| a.id).collect();
    accounts.sort();
    assert_eq!(accounts, [501, 502]);
}

#[tokio::test]
async fn explicit_movement_export_batches_its_bank_accounts() {
    let w = shared_world().await;
    for account in [501, 502] {
        w.memory
            .add_bank_account(w.owner.id, bank_account_fixture(account));
    }
    for id in 1..=3 {
        w.memory
            .add_bank_movement(w.owner.id, movement_fixture(id, 501 + id % 2));
    }
    let queued = w
        .services
        .exports
        .request_movements(&w.reader, w.owner.id, Some(&[3, 1, 2]), None, "some.csv")
        .await
        .unwrap();
    w.memory.reset_calls();
    assert!(w.services.export_worker.run_once().await.unwrap());
    assert_eq!(w.memory.calls("bank_accounts.find"), 0);
    assert_eq!(w.memory.calls("bank_accounts.find_many"), 1);
    let archive = w.memory.archive(queued.id).unwrap();
    let ids: Vec<i64> = archive.movements.iter().map(|m| m.id).collect();
    assert_eq!(ids, [3, 1, 2], "request order is kept");
    assert_eq!(archive.bank_accounts.len(), 2);
}

#[tokio::test]
async fn export_validation_reads_directions_instead_of_loading_invoice_views() {
    let (w, first, second) = export_world().await;
    let exports = &w.services.exports;
    let owner = w.owner.id;
    w.memory.reset_calls();
    exports
        .request(&w.reader, owner, &[first, second], Issued, None)
        .await
        .unwrap();
    assert_eq!(w.memory.calls("invoices.find_many"), 0);
    assert_eq!(w.memory.calls("invoices.directions_of"), 1);

    // The answers do not change: unknown id, wrong direction, empty, too many.
    assert_eq!(
        code(
            exports
                .request(&w.reader, owner, &[first, 9_999], Issued, None)
                .await
        ),
        ErrorCode::InvoiceNotFound
    );
    assert_eq!(
        code(
            exports
                .request(&w.reader, owner, &[first, second], Received, None)
                .await
        ),
        ErrorCode::InvoiceNotFound
    );
    assert_eq!(
        code(exports.request(&w.reader, owner, &[], Issued, None).await),
        ErrorCode::InvoiceExportEmpty
    );
    let many: Vec<i64> = (1..=i64::try_from(MAX_EXPORT_INVOICES).unwrap() + 1).collect();
    assert_eq!(
        code(exports.request(&w.reader, owner, &many, Issued, None).await),
        ErrorCode::InvoiceExportTooMany
    );
}

#[tokio::test]
async fn bundling_invoices_issues_a_fixed_number_of_queries() {
    let w = shared_world().await;
    let mut clients = Vec::new();
    for (name, document) in [("Acme", "J-1"), ("Beta", "J-2"), ("Gamma", "J-3")] {
        clients.push(
            w.services
                .clients
                .create(&w.owner, w.owner.id, &client_input(name, document))
                .await
                .unwrap()
                .id,
        );
    }
    let mut ids = Vec::new();
    for (number, client) in [
        ("000001", clients[0]),
        ("000002", clients[1]),
        ("000003", clients[0]),
        ("000004", clients[2]),
    ] {
        ids.push(
            w.services
                .invoices
                .create(&w.owner, w.owner.id, invoice_input(number, client))
                .await
                .unwrap()
                .invoice
                .id,
        );
    }
    for (index, file) in [(0, "a.txt"), (2, "c.txt"), (3, "d.txt")] {
        w.services
            .attachments
            .upload(
                &w.owner,
                w.owner.id,
                ids[index],
                &mut FakeUpload::new(vec![Ok(upload(file, b"data"))]),
            )
            .await
            .unwrap();
    }
    let queued = w
        .services
        .exports
        .request(&w.reader, w.owner.id, &ids, Issued, None)
        .await
        .unwrap();
    w.memory.reset_calls();
    assert!(w.services.export_worker.run_once().await.unwrap());

    assert_eq!(w.memory.calls("clients.find"), 0);
    assert_eq!(w.memory.calls("clients.find_many"), 1);
    assert_eq!(w.memory.calls("attachments.list_stored"), 0);
    assert_eq!(w.memory.calls("attachments.list_stored_many"), 1);
    let bundle = w.memory.archive(queued.id).unwrap();
    let rows: Vec<(String, Option<String>, Vec<String>)> = bundle
        .invoices
        .iter()
        .map(|entry| {
            (
                entry.document.view.invoice.invoice_number.clone(),
                entry.document.client.as_ref().map(|c| c.name.clone()),
                entry
                    .attachments
                    .iter()
                    .map(|a| a.attachment.file_name.clone())
                    .collect(),
            )
        })
        .collect();
    let expected = [
        ("000001", "Acme", vec!["a.txt"]),
        ("000002", "Beta", vec![]),
        ("000003", "Acme", vec!["c.txt"]),
        ("000004", "Gamma", vec!["d.txt"]),
    ];
    assert_eq!(rows.len(), expected.len());
    for (row, (number, client, files)) in rows.iter().zip(expected) {
        assert_eq!(row.0, number);
        assert_eq!(row.1.as_deref(), Some(client));
        assert_eq!(row.2, files);
    }

    // A CSV export carries no attachments, so it never reads them.
    let csv = w
        .services
        .exports
        .request_with_kind(
            &w.reader,
            w.owner.id,
            &ids,
            Issued,
            None,
            ExportKind::InvoiceCsv,
            None,
        )
        .await
        .unwrap();
    w.memory.reset_calls();
    assert!(w.services.export_worker.run_once().await.unwrap());
    assert_eq!(w.memory.calls("attachments.list_stored_many"), 0);
    assert_eq!(w.memory.calls("clients.find_many"), 1);
    assert!(
        w.memory
            .archive(csv.id)
            .unwrap()
            .invoices
            .iter()
            .all(|e| e.attachments.is_empty())
    );
}

#[tokio::test]
async fn the_worker_archives_queued_exports_in_request_order() {
    let (w, first, second) = export_world().await;
    let exports = &w.services.exports;
    let owner = w.owner.id;
    let queued = exports
        .request(&w.reader, owner, &[second, first], Issued, None)
        .await
        .unwrap();
    assert!(w.services.export_worker.run_once().await.unwrap());
    assert!(!w.services.export_worker.run_once().await.unwrap());

    let done = exports.download(&w.reader, owner, queued.id).await.unwrap();
    assert_eq!(done.status(), ExportStatus::Finished);
    assert_eq!(done.size_bytes, Some(200));
    assert!(done.finished_at.is_some());
    let bundle = w.memory.archive(queued.id).unwrap();
    let numbers: Vec<&str> = bundle
        .invoices
        .iter()
        .map(|entry| entry.document.view.invoice.invoice_number.as_str())
        .collect();
    assert_eq!(numbers, ["000002", "000001"]);
    let files: Vec<&str> = bundle.invoices[1]
        .attachments
        .iter()
        .map(|file| file.attachment.file_name.as_str())
        .collect();
    assert_eq!(files, ["a.txt", "b.png"]);
    assert_eq!(
        bundle.invoices[1]
            .document
            .client
            .as_ref()
            .map(|c| c.name.as_str()),
        Some("Acme")
    );
    assert_eq!(bundle.stamp, done.stamp);

    let fresh = exports
        .request(&w.reader, owner, &[first, second], Issued, None)
        .await
        .unwrap();
    assert_ne!(fresh.id, queued.id, "a finished export is not reused");
}

#[tokio::test]
async fn internal_failures_are_retried_and_then_marked_failed() {
    let (w, first, _) = export_world().await;
    let exports = &w.services.exports;
    let owner = w.owner.id;
    let worker = &w.services.export_worker;

    let flaky = exports
        .request(&w.owner, owner, &[first], Issued, None)
        .await
        .unwrap();
    w.memory
        .fail_next_archives(vec![Failure::internal("disk full")]);
    assert!(worker.run_once().await.unwrap());
    assert_eq!(
        exports
            .get(&w.owner, owner, flaky.id)
            .await
            .unwrap()
            .status(),
        ExportStatus::Processing,
        "queued again after one internal failure"
    );
    assert!(worker.run_once().await.unwrap());
    let recovered = exports.get(&w.owner, owner, flaky.id).await.unwrap();
    assert_eq!(recovered.status(), ExportStatus::Finished);
    assert_eq!(recovered.attempts, 2);
    assert_eq!(recovered.error_code, None);

    let broken = exports
        .request(&w.owner, owner, &[first], Issued, None)
        .await
        .unwrap();
    let attempts = usize::try_from(MAX_EXPORT_ATTEMPTS).unwrap();
    w.memory
        .fail_next_archives(vec![Failure::internal("disk full"); attempts]);
    for _ in 0..attempts {
        assert!(worker.run_once().await.unwrap());
    }
    let failed = exports.get(&w.owner, owner, broken.id).await.unwrap();
    assert_eq!(failed.status(), ExportStatus::Failed);
    assert_eq!(failed.attempts, MAX_EXPORT_ATTEMPTS);
    assert_eq!(failed.error_code.as_deref(), Some("internal.unexpected"));
    assert_eq!(
        code(exports.download(&w.owner, owner, broken.id).await),
        ErrorCode::ExportFailed
    );

    let huge = exports
        .request(&w.reader, owner, &[first], Issued, None)
        .await
        .unwrap();
    w.memory
        .fail_next_archives(vec![ErrorCode::ExportArchiveTooLarge.into()]);
    assert!(worker.run_once().await.unwrap());
    let too_large = exports.get(&w.reader, owner, huge.id).await.unwrap();
    assert_eq!(too_large.status(), ExportStatus::Failed, "not retried");
    assert_eq!(too_large.attempts, 1);
    assert_eq!(
        too_large.error_code.as_deref(),
        Some("export.archive_too_large")
    );
}

#[tokio::test]
async fn crashed_attempts_are_taken_over_until_attempts_run_out() {
    let (w, first, second) = export_world().await;
    let exports = &w.services.exports;
    let owner = w.owner.id;
    let worker = &w.services.export_worker;

    let job = exports
        .request(&w.owner, owner, &[first], Issued, None)
        .await
        .unwrap();
    let crashed = ExportRepository::claim(&w.memory, 600)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(crashed.id, job.id);
    assert!(!worker.run_once().await.unwrap(), "lease still held");
    w.memory.expire_leases();
    assert!(worker.run_once().await.unwrap());
    let done = exports.get(&w.owner, owner, job.id).await.unwrap();
    assert_eq!(done.status(), ExportStatus::Finished);
    assert_eq!(done.attempts, 2);
    assert!(
        !ExportRepository::complete(&w.memory, job.id, 1, 1, 1)
            .await
            .unwrap(),
        "the crashed attempt can no longer complete it"
    );

    let doomed = exports
        .request(&w.owner, owner, &[second], Issued, None)
        .await
        .unwrap();
    for _ in 0..MAX_EXPORT_ATTEMPTS {
        ExportRepository::claim(&w.memory, 600)
            .await
            .unwrap()
            .unwrap();
        w.memory.expire_leases();
    }
    assert!(!worker.run_once().await.unwrap());
    let exhausted = exports.get(&w.owner, owner, doomed.id).await.unwrap();
    assert_eq!(exhausted.status(), ExportStatus::Failed);
    assert_eq!(
        exhausted.error_code.as_deref(),
        Some("export.attempts_exhausted")
    );
}

#[tokio::test]
async fn deleting_an_export_removes_its_file_and_vanished_invoices_fail_the_job() {
    let (w, first, second) = export_world().await;
    let exports = &w.services.exports;
    let owner = w.owner.id;
    let worker = &w.services.export_worker;

    let job = exports
        .request(&w.reader, owner, &[first, second], Issued, None)
        .await
        .unwrap();
    worker.run_once().await.unwrap();
    assert!(w.memory.archive(job.id).is_some());
    assert_eq!(
        code(exports.delete(&w.owner, owner, job.id).await),
        ErrorCode::ExportNotFound,
        "only the requester manages an export"
    );
    exports.delete(&w.reader, owner, job.id).await.unwrap();
    assert!(w.memory.archive(job.id).is_none());
    assert_eq!(
        code(exports.get(&w.reader, owner, job.id).await),
        ErrorCode::ExportNotFound
    );
    assert_eq!(
        code(exports.delete(&w.reader, owner, job.id).await),
        ErrorCode::ExportNotFound
    );

    let orphan = exports
        .request(&w.owner, owner, &[second], Issued, None)
        .await
        .unwrap();
    w.services
        .invoices
        .delete(&w.owner, owner, second)
        .await
        .unwrap();
    worker.run_once().await.unwrap();
    let failed = exports.get(&w.owner, owner, orphan.id).await.unwrap();
    assert_eq!(failed.status(), ExportStatus::Failed);
    assert_eq!(
        failed.error_code.as_deref(),
        Some("export.invoices_missing")
    );
}

#[tokio::test]
async fn finished_exports_expire_after_48_hours_and_lose_their_file() {
    let (w, first, second) = export_world().await;
    let exports = &w.services.exports;
    let owner = w.owner.id;
    let worker = &w.services.export_worker;

    let old = exports
        .request(&w.reader, owner, &[first], Issued, None)
        .await
        .unwrap();
    let recent = exports
        .request(&w.reader, owner, &[second], Issued, None)
        .await
        .unwrap();
    let failed = exports
        .request(&w.reader, owner, &[first, second], Issued, None)
        .await
        .unwrap();
    worker.run_once().await.unwrap();
    worker.run_once().await.unwrap();
    w.memory
        .fail_next_archives(vec![ErrorCode::ExportArchiveTooLarge.into()]);
    worker.run_once().await.unwrap();
    let pending = exports
        .request(&w.owner, owner, &[first], Issued, None)
        .await
        .unwrap();

    w.memory.age_export(
        old.id,
        chrono::Duration::hours(48) + chrono::Duration::minutes(1),
    );
    w.memory.age_export(recent.id, chrono::Duration::hours(47));
    assert_eq!(worker.expire_due().await.unwrap(), 1);
    assert_eq!(worker.expire_due().await.unwrap(), 0, "already expired");

    let expired = exports.get(&w.reader, owner, old.id).await.unwrap();
    assert_eq!(expired.status(), ExportStatus::Expired);
    assert_eq!(
        expired.expires_at(),
        expired
            .finished_at
            .map(|at| at + chrono::Duration::hours(48))
    );
    assert!(w.memory.archive(old.id).is_none(), "file deleted");
    assert_eq!(
        code(exports.download(&w.reader, owner, old.id).await),
        ErrorCode::ExportExpired
    );
    assert_eq!(
        exports.list(&w.reader, owner).await.unwrap().len(),
        3,
        "expired exports stay listed"
    );
    exports.delete(&w.reader, owner, old.id).await.unwrap();

    assert_eq!(
        exports
            .download(&w.reader, owner, recent.id)
            .await
            .unwrap()
            .status(),
        ExportStatus::Finished
    );
    assert!(w.memory.archive(recent.id).is_some());
    assert_eq!(
        exports
            .get(&w.reader, owner, failed.id)
            .await
            .unwrap()
            .status(),
        ExportStatus::Failed
    );
    assert_eq!(
        exports
            .get(&w.owner, owner, pending.id)
            .await
            .unwrap()
            .status(),
        ExportStatus::Processing
    );
}

#[tokio::test]
async fn a_late_attempt_never_replaces_the_winning_file() {
    let (w, first, _) = export_world().await;
    let exports = &w.services.exports;
    let owner = w.owner.id;
    let job = exports
        .request(&w.owner, owner, &[first], Issued, None)
        .await
        .unwrap();
    let crashed = ExportRepository::claim(&w.memory, 600)
        .await
        .unwrap()
        .unwrap();
    w.memory.expire_leases();
    w.services.export_worker.run_once().await.unwrap();
    let done = exports.get(&w.owner, owner, job.id).await.unwrap();
    assert_eq!(done.attempts, 2);
    assert_eq!(w.memory.archive(job.id).map(|b| b.attempt), Some(2));
    // The crashed attempt resurfaces: it cannot complete, and removing its
    // own file leaves the winner's file in place.
    assert!(
        !ExportRepository::complete(&w.memory, job.id, crashed.attempts, 1, 1)
            .await
            .unwrap()
    );
    ExportArchiver::remove_attempt(&w.memory, job.id, crashed.attempts)
        .await
        .unwrap();
    assert_eq!(w.memory.archive(job.id).map(|b| b.attempt), Some(2));
}

fn received_input(number: &str, client_id: i64) -> InvoiceInput {
    InvoiceInput {
        direction: Received,
        supplier_reference: number.into(),
        ..invoice_input(number, client_id)
    }
}

async fn supplier_world() -> (World, i64, i64) {
    let w = shared_world().await;
    let clients = &w.services.clients;
    let first = clients
        .create(&w.owner, w.owner.id, &client_input("Supplier One", "J-10"))
        .await
        .unwrap();
    let second = clients
        .create(&w.owner, w.owner.id, &client_input("Supplier Two", "J-20"))
        .await
        .unwrap();
    (w, first.id, second.id)
}

#[tokio::test]
async fn received_numbers_are_unique_per_supplier_and_independent_of_issued() {
    let (w, one, two) = supplier_world().await;
    let invoices = &w.services.invoices;
    let owner = &w.owner;
    let issued = invoices
        .create(owner, owner.id, invoice_input("A-1", one))
        .await
        .unwrap();
    assert_eq!(issued.invoice.direction, Issued);
    assert_eq!(issued.invoice.invoice_number, "000001");
    let received = invoices
        .create(owner, owner.id, received_input("A-1", one))
        .await
        .unwrap();
    assert_eq!(received.invoice.direction, Received);
    let duplicate = invoices
        .create(owner, owner.id, received_input("A-1", one))
        .await
        .unwrap_err();
    assert_eq!(duplicate.code, ErrorCode::SupplierReferenceDuplicated);
    assert_eq!(duplicate.param(ErrorParam::Number), Some("A-1"));
    invoices
        .create(owner, owner.id, received_input("A-1", two))
        .await
        .expect("same number from another supplier");
    assert_eq!(
        code(
            invoices
                .create(owner, owner.id, received_input("  ", one))
                .await
        ),
        ErrorCode::SupplierReferenceRequired
    );
    let second_issued = invoices
        .create(owner, owner.id, invoice_input("A-1", two))
        .await
        .unwrap();
    assert_eq!(
        second_issued.invoice.invoice_number, "000002",
        "issued numbers are assigned, so they stay unique per account"
    );
    let other = invoices
        .create(owner, owner.id, received_input("A-2", two))
        .await
        .unwrap();
    assert_eq!(
        code(
            invoices
                .update(
                    owner,
                    owner.id,
                    other.invoice.id,
                    received_input("A-1", two)
                )
                .await
        ),
        ErrorCode::SupplierReferenceDuplicated
    );
    invoices
        .update(
            owner,
            owner.id,
            other.invoice.id,
            received_input("A-2", one),
        )
        .await
        .expect("A-2 is free for supplier one");
}

async fn listed(w: &World, direction: Option<InvoiceDirection>) -> Vec<String> {
    let filter = InvoiceFilterInput {
        direction: direction.unwrap_or_default(),
        ..InvoiceFilterInput::default()
    };
    w.services
        .invoices
        .list(&w.reader, w.owner.id, &filter)
        .await
        .unwrap()
        .into_iter()
        .map(|view| view.invoice.invoice_number)
        .collect()
}

async fn last_rate(w: &World, direction: InvoiceDirection) -> Option<f64> {
    w.services
        .invoices
        .last_exchange_rate(&w.reader, w.owner.id, direction, "USD", "VES")
        .await
        .unwrap()
}

#[tokio::test]
async fn lists_and_last_rate_are_scoped_by_direction_defaulting_to_issued() {
    let (w, one, _) = supplier_world().await;
    let invoices = &w.services.invoices;
    let owner = &w.owner;
    invoices
        .create(owner, owner.id, invoice_input("000001", one))
        .await
        .unwrap();
    invoices
        .create(
            owner,
            owner.id,
            InvoiceInput {
                exchange_rate: 55.0,
                ..received_input("R-1", one)
            },
        )
        .await
        .unwrap();
    assert_eq!(listed(&w, None).await, ["000001"]);
    assert_eq!(listed(&w, Some(Issued)).await, ["000001"]);
    assert_eq!(listed(&w, Some(Received)).await, ["000001"]);
    assert_eq!(last_rate(&w, Issued).await, Some(40.0));
    assert_eq!(last_rate(&w, Received).await, Some(55.0));
}

#[tokio::test]
async fn next_number_ignores_received_invoices_and_issued_behaviour_is_unchanged() {
    let (w, one, _) = supplier_world().await;
    let invoices = &w.services.invoices;
    let owner = &w.owner;
    assert_eq!(
        invoices
            .next_number(owner, owner.id, Issued, true)
            .await
            .unwrap(),
        "000001"
    );
    invoices
        .create(owner, owner.id, received_input("999999", one))
        .await
        .unwrap();
    assert_eq!(
        invoices
            .next_number(owner, owner.id, Issued, true)
            .await
            .unwrap(),
        "000001"
    );
    invoices
        .create(owner, owner.id, invoice_input("", one))
        .await
        .unwrap();
    assert_eq!(
        invoices
            .next_number(owner, owner.id, Issued, true)
            .await
            .unwrap(),
        "000002"
    );
    let second = invoices
        .create(owner, owner.id, invoice_input("000001", one))
        .await
        .unwrap();
    assert_eq!(
        second.invoice.invoice_number, "000002",
        "a typed number is ignored"
    );
}

#[tokio::test]
async fn payment_notes_are_numbered_from_their_own_sequence_and_report_their_payment() {
    let (w, one, _) = supplier_world().await;
    let invoices = &w.services.invoices;
    let owner = &w.owner;
    let first = invoices
        .create(owner, owner.id, received_input("F-1", one))
        .await
        .unwrap();
    let second = invoices
        .create(owner, owner.id, received_input("F-2", one))
        .await
        .unwrap();
    assert_eq!(first.invoice.invoice_number, "000001");
    assert_eq!(second.invoice.invoice_number, "000002");
    assert_eq!(first.invoice.supplier_reference.as_deref(), Some("F-1"));
    assert_eq!(
        invoices
            .next_number(owner, owner.id, Received, false)
            .await
            .unwrap(),
        "000003"
    );
    assert_eq!(
        invoices
            .next_number(owner, owner.id, Issued, true)
            .await
            .unwrap(),
        "000001"
    );
    assert_eq!(first.payment, None);
    w.memory.set_payment(
        owner.id,
        first.invoice.id,
        facturas_backend::domain::invoice::InvoicePayment {
            date: chrono::NaiveDate::from_ymd_opt(2026, 11, 18).unwrap(),
            reference: Some("REF-1".into()),
        },
    );
    let reloaded = invoices
        .get(owner, owner.id, first.invoice.id)
        .await
        .unwrap();
    assert_eq!(
        reloaded.payment.unwrap().reference.as_deref(),
        Some("REF-1")
    );
}

#[tokio::test]
async fn direction_is_immutable_on_update() {
    let (w, one, _) = supplier_world().await;
    let invoices = &w.services.invoices;
    let owner = &w.owner;
    let received = invoices
        .create(owner, owner.id, received_input("R-1", one))
        .await
        .unwrap();
    let updated = invoices
        .update(
            owner,
            owner.id,
            received.invoice.id,
            InvoiceInput {
                notes: "changed".into(),
                supplier_reference: "R-1".into(),
                ..invoice_input("R-1", one)
            },
        )
        .await
        .unwrap();
    assert_eq!(updated.invoice.direction, Received);
    assert_eq!(updated.invoice.notes, "changed");
    let issued = invoices
        .create(owner, owner.id, invoice_input("000001", one))
        .await
        .unwrap();
    let updated = invoices
        .update(
            owner,
            owner.id,
            issued.invoice.id,
            received_input("000001", one),
        )
        .await
        .unwrap();
    assert_eq!(updated.invoice.direction, Issued);
}

#[tokio::test]
async fn exports_only_accept_invoices_of_their_direction() {
    let (w, one, _) = supplier_world().await;
    let owner = w.owner.id;
    let issued = w
        .services
        .invoices
        .create(&w.owner, owner, invoice_input("000001", one))
        .await
        .unwrap()
        .invoice
        .id;
    let received = w
        .services
        .invoices
        .create(&w.owner, owner, received_input("R-1", one))
        .await
        .unwrap()
        .invoice
        .id;
    let exports = &w.services.exports;
    assert_eq!(
        code(
            exports
                .request(&w.owner, owner, &[issued, received], Issued, None)
                .await
        ),
        ErrorCode::InvoiceNotFound
    );
    assert_eq!(
        code(
            exports
                .request(&w.owner, owner, &[received], Issued, None)
                .await
        ),
        ErrorCode::InvoiceNotFound
    );
    assert_eq!(
        code(
            exports
                .request(&w.owner, owner, &[issued], Received, None)
                .await
        ),
        ErrorCode::InvoiceNotFound
    );
    assert_eq!(w.memory.export_count(), 0);
    let queued = exports
        .request(&w.owner, owner, &[received], Received, None)
        .await
        .unwrap();
    assert_eq!(queued.direction, Received);
    assert!(
        queued.file_name.starts_with("facturador-pagar-") && queued.file_name.ends_with(".zip"),
        "{}",
        queued.file_name
    );
    let again = exports
        .request(&w.owner, owner, &[received], Received, None)
        .await
        .unwrap();
    assert_eq!(again.id, queued.id);
    let issued_export = exports
        .request(&w.owner, owner, &[issued], Issued, None)
        .await
        .unwrap();
    assert_eq!(issued_export.direction, Issued);
    assert!(
        issued_export.file_name.starts_with("facturador-2"),
        "{}",
        issued_export.file_name
    );
    assert_ne!(issued_export.id, queued.id);
}

fn totp_code(secret: &str, step_offset: i64) -> String {
    let totp = totp_rs::Builder::new()
        .with_secret(totp_rs::Secret::try_from_base32(secret).unwrap())
        .with_account_name("x")
        .with_issuer(Some("x"))
        .build()
        .unwrap();
    let now = chrono::Utc::now().timestamp() + step_offset * 30;
    totp.generate(now as u64).to_string()
}

async fn user_with_verified_email(w: &World) -> User {
    let mfa = &w.services.mfa;
    mfa.set_email(&w.owner, "Owner@Example.com").await.unwrap();
    let code = w.memory.last_code();
    mfa.verify_email(&w.owner, &code).await.unwrap()
}

#[tokio::test]
async fn email_codes_allow_five_attempts_and_a_new_code_replaces_the_old_one() {
    let w = world();
    let mfa = &w.services.mfa;
    let user = mfa.set_email(&w.owner, "owner@example.com").await.unwrap();
    assert_eq!(user.email.as_deref(), Some("owner@example.com"));
    assert!(!user.email_verified);
    let first = w.memory.last_code();
    mfa.set_email(&w.owner, "owner@example.com").await.unwrap();
    let second = w.memory.last_code();
    assert_ne!(first, second);
    assert_eq!(
        code(mfa.verify_email(&w.owner, &first).await),
        ErrorCode::EmailCodeInvalid
    );
    for _ in 0..4 {
        assert_eq!(
            code(mfa.verify_email(&w.owner, "000000").await),
            ErrorCode::EmailCodeInvalid
        );
    }
    assert_eq!(
        code(mfa.verify_email(&w.owner, &second).await),
        ErrorCode::EmailCodeInvalid,
        "the code's five attempts are used up"
    );
    assert_eq!(
        code(mfa.set_email(&w.owner, "not-an-email").await),
        ErrorCode::EmailInvalid
    );
    let probe = mfa.set_email(&w.reader, "OWNER@example.com").await;
    assert_eq!(probe.unwrap().email.as_deref(), Some("owner@example.com"));
}

#[tokio::test]
async fn mailer_outage_blocks_email_changes() {
    let w = world();
    w.memory.turn_mailer_off();
    assert_eq!(
        code(
            w.services
                .mfa
                .set_email(&w.owner, "owner@example.com")
                .await
        ),
        ErrorCode::MfaEmailUnavailable
    );
}

#[tokio::test]
async fn second_factor_login_and_email_recovery() {
    let w = world();
    let mfa = &w.services.mfa;
    let auth = &w.services.auth;
    assert_eq!(
        code(mfa.setup(&w.owner).await),
        ErrorCode::MfaEmailUnverified
    );
    let owner = user_with_verified_email(&w).await;
    let setup = mfa.setup(&owner).await.unwrap();
    let enabled = mfa
        .enable(&owner, "password-owner", &totp_code(&setup.secret, 0))
        .await
        .unwrap();
    assert!(enabled.mfa_enabled);
    assert_eq!(
        code(mfa.set_email(&owner, "other@example.com").await),
        ErrorCode::MfaEmailLocked
    );

    let LoginOutcome::MfaRequired(challenge) = auth
        .login("owner", "password-owner", &client("1.1.1.1"))
        .await
        .unwrap()
    else {
        panic!("expected a challenge");
    };
    let mfa_token = challenge.token.token;
    assert_eq!(
        code(auth.authenticate(&mfa_token).await),
        ErrorCode::AuthTokenInvalid
    );
    let session = auth
        .login_mfa(&mfa_token, &totp_code(&setup.secret, 1), &client("1.1.1.1"))
        .await
        .unwrap();
    assert_eq!(session.user.id, owner.id);
    assert_eq!(
        code(
            auth.login_mfa(&mfa_token, &totp_code(&setup.secret, 1), &client("1.1.1.1"))
                .await
        ),
        ErrorCode::MfaCodeInvalid
    );

    assert_eq!(w.memory.active_sessions_of(owner.id), 1);
    let notice = auth.login_mfa_email(&mfa_token).await.unwrap();
    assert_eq!(notice.email_hint, "o***@example.com");
    let recovered = auth
        .login_mfa_recover(&mfa_token, &w.memory.last_code(), &client("1.1.1.1"))
        .await
        .unwrap();
    assert!(!recovered.user.mfa_enabled);
    assert_eq!(w.memory.active_sessions_of(owner.id), 1);
    assert!(matches!(
        auth.login("owner", "password-owner", &client("1.1.1.1"))
            .await
            .unwrap(),
        LoginOutcome::Session(_)
    ));
    assert_eq!(
        code(
            auth.login_mfa("garbage", "123456", &client("1.1.1.1"))
                .await
        ),
        ErrorCode::MfaTokenInvalid
    );
}

fn tax_unit_withholding(rate: f64, factor: Option<f64>) -> InvoiceWithholdingInput {
    InvoiceWithholdingInput {
        name: "Ret. ISLR".into(),
        rate,
        base: WithholdingBase::Subtotal,
        // Both are ignored for this kind: the server computes them.
        subtrahend: Some(999.0),
        subtrahend_currency_code: Some("VES".into()),
        subtrahend_currency_symbol: Some("Bs".into()),
        subtrahend_kind: Some(facturas_backend::domain::withholding::SubtrahendKind::TaxUnitFactor),
        subtrahend_factor: factor,
        tax_unit_value: Some(1.0),
        ..InvoiceWithholdingInput::default()
    }
}

async fn tax_unit_invoice(
    date: &str,
    factor: Option<f64>,
) -> Result<facturas_backend::domain::invoice::Invoice, ErrorCode> {
    let w = world();
    let client = w
        .services
        .clients
        .create(&w.owner, w.owner.id, &client_input("Acme", "J-1"))
        .await
        .unwrap();
    let input = InvoiceInput {
        date: date.into(),
        currency_code: "VES".into(),
        currency_symbol: "Bs".into(),
        rate_currency_code: "USD".into(),
        rate_currency_symbol: "$".into(),
        exchange_rate: 36.5,
        items: vec![InvoiceItemInput {
            description: "Service".into(),
            quantity: 1.0,
            unit_price: 10_000.0,
            base_unit_price: None,
        }],
        withholdings: vec![tax_unit_withholding(3.0, factor)],
        ..invoice_input("1", client.id)
    };
    w.services
        .invoices
        .create(&w.owner, w.owner.id, input)
        .await
        .map(|created| created.invoice)
        .map_err(|failure| failure.code)
}

#[tokio::test]
async fn a_tax_unit_withholding_subtracts_ut_times_rate_times_factor_from_the_amount() {
    let invoice = tax_unit_invoice("2026-11-29", Some(83.3334)).await.unwrap();
    let withholding = &invoice.withholdings[0];
    assert_eq!(withholding.tax_unit_value, Some(43.0));
    assert_eq!(withholding.subtrahend, Some(107.5));
    assert_eq!(withholding.subtrahend_currency_code.as_deref(), Some("VES"));
    assert_eq!(invoice.totals().withholdings_total, 192.5);
}

#[tokio::test]
async fn a_date_before_the_current_tax_unit_uses_the_one_then_in_force() {
    // 9 held until 2025-06-02: 9 x 3 % x 83.3334 = 22.50, and 300 - 22.50.
    let invoice = tax_unit_invoice("2025-06-01", Some(83.3334)).await.unwrap();
    assert_eq!(invoice.withholdings[0].tax_unit_value, Some(9.0));
    assert_eq!(invoice.withholdings[0].subtrahend, Some(22.5));
    assert_eq!(invoice.totals().withholdings_total, 277.5);
}

#[tokio::test]
async fn a_date_without_a_tax_unit_is_an_error_never_zero() {
    assert_eq!(
        tax_unit_invoice("2022-12-31", Some(83.3334))
            .await
            .unwrap_err(),
        ErrorCode::TaxUnitUnavailable
    );
}

#[tokio::test]
async fn a_tax_unit_withholding_needs_a_valid_factor_on_create() {
    for bad in [None, Some(0.0), Some(-2.0)] {
        assert_eq!(
            tax_unit_invoice("2026-11-29", bad).await.unwrap_err(),
            ErrorCode::InvoiceWithholdingInvalid,
            "{bad:?}"
        );
    }
}

#[tokio::test]
async fn a_small_base_withholds_zero_when_the_subtrahend_exceeds_the_amount() {
    let w = world();
    let client = w
        .services
        .clients
        .create(&w.owner, w.owner.id, &client_input("Acme", "J-1"))
        .await
        .unwrap();
    let input = InvoiceInput {
        date: "2026-11-29".into(),
        currency_code: "VES".into(),
        currency_symbol: "Bs".into(),
        rate_currency_code: "VES".into(),
        rate_currency_symbol: "Bs".into(),
        exchange_rate: 1.0,
        items: vec![InvoiceItemInput {
            description: "Service".into(),
            quantity: 1.0,
            unit_price: 1_000.0,
            base_unit_price: None,
        }],
        withholdings: vec![tax_unit_withholding(3.0, Some(83.3334))],
        ..invoice_input("1", client.id)
    };
    let created = w
        .services
        .invoices
        .create(&w.owner, w.owner.id, input)
        .await
        .unwrap();
    // 1000 x 3 % = 30, less 107.50 would be negative.
    assert_eq!(created.invoice.totals().withholdings_total, 0.0);
}
