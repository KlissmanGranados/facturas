//! Read/full grants against in-memory fakes: permissions, write access and
//! grant management for a full grantee.

use facturas_backend::domain::access::Permission;
use facturas_backend::domain::error::ErrorCode;
use facturas_backend::domain::settings::SettingsInput;
use facturas_backend::domain::user::Role;

use crate::fakes::Memory;
use crate::{client_input, code};

fn settings(issuer: &str) -> SettingsInput {
    SettingsInput {
        currency_code: "USD".into(),
        currency_symbol: "$".into(),
        theme: "dark".into(),
        locale: "es".into(),
        issuer_name: issuer.into(),
        ..SettingsInput::default()
    }
}

#[tokio::test]
async fn levels_map_to_permissions_and_changes_apply_immediately() {
    let memory = Memory::default();
    let services = memory.services();
    let owner = memory.add_user("owner", Role::User);
    let ana = memory.add_user("ana", Role::User);
    let grants = &services.grants;

    let grant = grants.grant(&owner, owner.id, "ana", None).await.unwrap();
    assert_eq!(grant.level.as_str(), "read");
    let perm = |who| services.access.permission(who, owner.id);
    assert_eq!(perm(&ana).await.unwrap(), Permission::Read);
    assert_eq!(
        code(
            services
                .clients
                .create(&ana, owner.id, &client_input("A", "J-1"))
                .await
        ),
        ErrorCode::AccessReadOnly
    );

    grants
        .set_level(&owner, owner.id, ana.id, "full")
        .await
        .unwrap();
    assert_eq!(perm(&ana).await.unwrap(), Permission::Full);
    services
        .clients
        .create(&ana, owner.id, &client_input("A", "J-1"))
        .await
        .unwrap();
    services
        .settings
        .save(&ana, owner.id, &settings("Via full"))
        .await
        .unwrap();
    let accounts = grants.accounts(&ana).await.unwrap();
    assert_eq!(accounts[1].permission, Permission::Full);

    grants
        .set_level(&owner, owner.id, ana.id, "read")
        .await
        .unwrap();
    assert_eq!(
        code(services.settings.save(&ana, owner.id, &settings("x")).await),
        ErrorCode::AccessReadOnly
    );
    assert_eq!(
        code(grants.set_level(&owner, owner.id, ana.id, "root").await),
        ErrorCode::GrantLevelInvalid
    );
    assert_eq!(
        code(grants.grant(&owner, owner.id, "ana", Some("nope")).await),
        ErrorCode::GrantLevelInvalid
    );
    assert_eq!(
        code(grants.set_level(&owner, owner.id, 9999, "full").await),
        ErrorCode::GrantNotFound
    );
}

#[tokio::test]
async fn a_full_grantee_manages_the_account_grants_but_a_read_grantee_cannot() {
    let memory = Memory::default();
    let services = memory.services();
    let owner = memory.add_user("owner", Role::User);
    let full = memory.add_user("full", Role::User);
    let reader = memory.add_user("reader", Role::User);
    let other = memory.add_user("other", Role::User);
    let admin = memory.add_user("admin", Role::Admin);
    let grants = &services.grants;
    grants
        .grant(&owner, owner.id, "full", Some("full"))
        .await
        .unwrap();
    grants
        .grant(&owner, owner.id, "reader", None)
        .await
        .unwrap();

    assert_eq!(
        code(grants.readers(&reader, owner.id).await),
        ErrorCode::AccessReadOnly
    );
    assert_eq!(grants.readers(&full, owner.id).await.unwrap().len(), 2);
    grants
        .grant(&full, owner.id, "other", Some("full"))
        .await
        .unwrap();
    assert_eq!(
        services.access.permission(&other, owner.id).await.unwrap(),
        Permission::Full
    );
    assert_eq!(
        code(grants.grant(&full, owner.id, "owner", None).await),
        ErrorCode::GrantSelf
    );
    assert_eq!(
        code(grants.grant(&reader, owner.id, "other", None).await),
        ErrorCode::AccessReadOnly
    );
    assert_eq!(
        code(grants.readers(&admin, owner.id).await),
        ErrorCode::AccessBusinessForbidden
    );
    // The owner is not a grant, so nobody can revoke it.
    assert_eq!(
        code(grants.revoke(&full, owner.id, owner.id).await),
        ErrorCode::GrantNotFound
    );
    // Any grantee may leave; others need write access.
    assert_eq!(
        code(grants.revoke(&reader, owner.id, full.id).await),
        ErrorCode::AccessReadOnly
    );
    grants.revoke(&reader, owner.id, reader.id).await.unwrap();
    grants.revoke(&full, owner.id, other.id).await.unwrap();
    assert_eq!(
        code(services.access.permission(&reader, owner.id).await),
        ErrorCode::AccessDenied
    );
}
