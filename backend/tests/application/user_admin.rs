//! Administrator management of accounts (deactivate, reset password, admin
//! rights) and the forced password change, against in-memory fakes.

use facturas_backend::application::auth::ClientContext;
use facturas_backend::domain::error::ErrorCode;
use facturas_backend::domain::user::{Role, User};

use crate::fakes::Memory;
use crate::{LoginSession, code};

fn client() -> ClientContext {
    ClientContext {
        ip: Some("9.9.9.9".into()),
        user_agent: Some("tests".into()),
    }
}

struct Fixture {
    memory: Memory,
    services: facturas_backend::application::Services,
    admin: User,
    user: User,
}

fn fixture() -> Fixture {
    let memory = Memory::default();
    let services = memory.services();
    Fixture {
        admin: memory.add_admin_granted_user("boss"),
        user: memory.add_user("ana", Role::User),
        memory,
        services,
    }
}

/// The notices are sent from tasks of their own; waits until they were.
async fn settled(f: &Fixture) {
    f.services.users.notifier().settled().await;
}

async fn with_verified_email(f: &Fixture, user: &User) -> User {
    f.services
        .mfa
        .set_email(user, "ana@example.com")
        .await
        .unwrap();
    let code = f.memory.last_code();
    f.services.mfa.verify_email(user, &code).await.unwrap()
}

#[tokio::test]
async fn deactivating_ends_every_session_and_blocks_password_login_until_reactivated() {
    let f = fixture();
    let session = f
        .services
        .auth
        .login_session("ana", "password-ana", &client())
        .await
        .unwrap();
    let updated = f
        .services
        .users
        .set_disabled(&f.admin, f.user.id, true)
        .await
        .unwrap();
    assert!(updated.is_disabled());
    assert_eq!(
        code(f.services.auth.authenticate(&session.token.token).await),
        ErrorCode::AuthTokenInvalid
    );
    assert_eq!(
        code(
            f.services
                .auth
                .refresh(&session.token.token, Some(&session.refresh_token))
                .await
        ),
        ErrorCode::AuthTokenInvalid
    );
    assert_eq!(
        code(
            f.services
                .auth
                .login_session("ana", "password-ana", &client())
                .await
        ),
        ErrorCode::AuthAccountDisabled
    );
    // The status is only revealed after the password proves right.
    assert_eq!(
        code(
            f.services
                .auth
                .login_session("ana", "wrong-password", &client())
                .await
        ),
        ErrorCode::AuthInvalidCredentials
    );
    let back = f
        .services
        .users
        .set_disabled(&f.admin, f.user.id, false)
        .await
        .unwrap();
    assert!(!back.is_disabled());
    f.services
        .auth
        .login_session("ana", "password-ana", &client())
        .await
        .unwrap();
}

#[tokio::test]
async fn a_session_whose_account_was_disabled_behind_its_back_is_rejected() {
    let f = fixture();
    let session = f
        .services
        .auth
        .login_session("ana", "password-ana", &client())
        .await
        .unwrap();
    f.memory.disable(f.user.id);
    assert_eq!(
        code(f.services.auth.authenticate(&session.token.token).await),
        ErrorCode::AuthAccountDisabled
    );
    assert_eq!(
        code(
            f.services
                .auth
                .refresh(&session.token.token, Some(&session.refresh_token))
                .await
        ),
        ErrorCode::AuthAccountDisabled
    );
}

#[tokio::test]
async fn a_disabled_administrator_cannot_administer() {
    let f = fixture();
    f.memory.disable(f.admin.id);
    let disabled = f
        .services
        .users
        .list(&User {
            disabled_at: Some(chrono::Utc::now()),
            ..f.admin.clone()
        })
        .await;
    assert_eq!(code(disabled), ErrorCode::AuthAccountDisabled);
}

#[tokio::test]
async fn resetting_a_password_ends_sessions_and_forces_a_change() {
    let f = fixture();
    let session = f
        .services
        .auth
        .login_session("ana", "password-ana", &client())
        .await
        .unwrap();
    let updated = f
        .services
        .users
        .reset_password(&f.admin, f.user.id, "brand-new-pass")
        .await
        .unwrap();
    assert!(updated.must_change_password);
    assert_eq!(
        code(f.services.auth.authenticate(&session.token.token).await),
        ErrorCode::AuthTokenInvalid
    );
    assert_eq!(
        code(
            f.services
                .auth
                .login_session("ana", "password-ana", &client())
                .await
        ),
        ErrorCode::AuthInvalidCredentials
    );
    let forced = f
        .services
        .auth
        .login_session("ana", "brand-new-pass", &client())
        .await
        .unwrap();
    assert!(forced.user.must_change_password);
    assert_eq!(
        code(
            f.services
                .users
                .reset_password(&f.admin, f.user.id, "short")
                .await
        ),
        ErrorCode::UserPasswordTooShort
    );
}

#[tokio::test]
async fn changing_the_own_password_needs_the_current_one_clears_the_flag_and_keeps_the_session() {
    let f = fixture();
    f.services
        .users
        .reset_password(&f.admin, f.user.id, "brand-new-pass")
        .await
        .unwrap();
    let first = f
        .services
        .auth
        .login_session("ana", "brand-new-pass", &client())
        .await
        .unwrap();
    let other = f
        .services
        .auth
        .login_session("ana", "brand-new-pass", &client())
        .await
        .unwrap();
    let keep = f.services.auth.session_id_of(&first.token.token).unwrap();
    assert_eq!(
        code(
            f.services
                .users
                .change_own_password(&first.user, keep, "nope", "another-pass-1")
                .await
        ),
        ErrorCode::UserCurrentPasswordInvalid
    );
    assert_eq!(
        code(
            f.services
                .users
                .change_own_password(&first.user, keep, "brand-new-pass", "short")
                .await
        ),
        ErrorCode::UserPasswordTooShort
    );
    let changed = f
        .services
        .users
        .change_own_password(&first.user, keep, "brand-new-pass", "another-pass-1")
        .await
        .unwrap();
    assert!(!changed.must_change_password);
    assert!(
        f.services
            .auth
            .authenticate(&first.token.token)
            .await
            .is_ok()
    );
    assert_eq!(
        code(f.services.auth.authenticate(&other.token.token).await),
        ErrorCode::AuthTokenInvalid
    );
    f.services
        .auth
        .login_session("ana", "another-pass-1", &client())
        .await
        .unwrap();
}

#[tokio::test]
async fn admin_rights_are_granted_and_revoked_but_a_pure_admin_cannot_change() {
    let f = fixture();
    let pure = f.memory.add_user("root", Role::Admin);
    let granted = f
        .services
        .users
        .set_admin_granted(&f.admin, f.user.id, true)
        .await
        .unwrap();
    assert!(granted.admin_granted && granted.can_admin());
    let revoked = f
        .services
        .users
        .set_admin_granted(&f.admin, f.user.id, false)
        .await
        .unwrap();
    assert!(!revoked.admin_granted && !revoked.can_admin());
    assert_eq!(
        code(
            f.services
                .users
                .set_admin_granted(&f.admin, pure.id, false)
                .await
        ),
        ErrorCode::UserAdminRoleFixed
    );
    assert_eq!(
        code(
            f.services
                .users
                .set_admin_granted(&f.user, f.user.id, true)
                .await
        ),
        ErrorCode::AccessAdminRequired
    );
}

#[tokio::test]
async fn an_administrator_cannot_act_on_themself_and_the_last_admin_stays() {
    let f = fixture();
    for failure in [
        f.services
            .users
            .set_disabled(&f.admin, f.admin.id, true)
            .await,
        f.services
            .users
            .set_admin_granted(&f.admin, f.admin.id, false)
            .await,
        f.services
            .users
            .reset_password(&f.admin, f.admin.id, "brand-new-pass")
            .await,
    ] {
        assert_eq!(code(failure), ErrorCode::UserSelfActionForbidden);
    }
    // A second administrator exists only while the first is the actor: the
    // actor cannot take the other one away if they are the last active admin.
    let second = f
        .services
        .users
        .set_admin_granted(&f.admin, f.user.id, true)
        .await
        .unwrap();
    f.services
        .users
        .set_disabled(&f.admin, second.id, true)
        .await
        .unwrap();
    // The only other admin is deactivated: a stale actor (already disabled in
    // storage) cannot remove the last active one either.
    f.memory.disable(f.admin.id);
    let stale_actor = User {
        disabled_at: None,
        ..f.admin.clone()
    };
    f.services
        .users
        .set_disabled(&stale_actor, second.id, false)
        .await
        .unwrap();
    assert_eq!(
        code(
            f.services
                .users
                .set_disabled(&stale_actor, second.id, true)
                .await
        ),
        ErrorCode::UserLastAdmin
    );
    assert_eq!(
        code(
            f.services
                .users
                .set_admin_granted(&stale_actor, second.id, false)
                .await
        ),
        ErrorCode::UserLastAdmin
    );
}

#[tokio::test]
async fn unknown_users_are_not_found_and_normal_users_are_refused() {
    let f = fixture();
    assert_eq!(
        code(f.services.users.set_disabled(&f.admin, 9999, true).await),
        ErrorCode::UserNotFound
    );
    assert_eq!(
        code(
            f.services
                .users
                .set_disabled(&f.user, f.admin.id, true)
                .await
        ),
        ErrorCode::AccessAdminRequired
    );
    assert_eq!(
        code(
            f.services
                .users
                .reset_password(&f.user, f.admin.id, "brand-new-pass")
                .await
        ),
        ErrorCode::AccessAdminRequired
    );
}

#[tokio::test]
async fn verified_users_get_a_notice_for_each_change_and_others_none() {
    let f = fixture();
    let before = f.memory.mails().len();
    f.services
        .users
        .set_disabled(&f.admin, f.user.id, true)
        .await
        .unwrap();
    settled(&f).await;
    assert_eq!(
        f.memory.mails().len(),
        before,
        "no verified email, no notice"
    );

    let verified = with_verified_email(&f, &f.user).await;
    let sent = f.memory.mails().len();
    f.services
        .users
        .set_disabled(&f.admin, verified.id, false)
        .await
        .unwrap();
    f.services
        .users
        .set_disabled(&f.admin, verified.id, true)
        .await
        .unwrap();
    f.services
        .users
        .reset_password(&f.admin, verified.id, "brand-new-pass")
        .await
        .unwrap();
    f.services
        .users
        .set_admin_granted(&f.admin, verified.id, true)
        .await
        .unwrap();
    f.services
        .users
        .set_admin_granted(&f.admin, verified.id, false)
        .await
        .unwrap();
    settled(&f).await;
    let mails = f.memory.mails();
    assert_eq!(mails.len(), sent + 5);
    assert!(mails.iter().all(|mail| mail.to == "ana@example.com"));
    assert!(mails[sent].subject.contains("reactivada"));
    assert!(mails[sent + 1].subject.contains("desactivada"));
    assert!(mails[sent + 2].subject.contains("contraseña"));
    assert!(
        mails
            .iter()
            .all(|mail| !mail.body.contains("brand-new-pass"))
    );
}

#[tokio::test]
async fn a_missing_or_failing_mailer_never_fails_the_admin_action() {
    let f = fixture();
    let verified = with_verified_email(&f, &f.user).await;
    f.memory.turn_mailer_off();
    f.services
        .users
        .set_disabled(&f.admin, verified.id, true)
        .await
        .unwrap();
}
