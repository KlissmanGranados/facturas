//! `PasskeyService` against in-memory fakes: the rules around the WebAuthn
//! ceremony (password, single-use short-lived challenges, ownership, names).
//! The cryptography is the engine's job and is covered by its own tests.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use uuid::Uuid;

use facturas_backend::application::auth::ClientContext;
use facturas_backend::application::passkeys::PasskeyService;
use facturas_backend::application::ports::{
    Clock, NewChallenge, NewPasskey, PasskeyAuthenticationStart, PasskeyEngine,
    PasskeyRegistrationStart, PasskeyRepository, PresentedCredential, SecurityRepository,
    StoredChallenge, StoredPasskey, VerifiedPasskey, WebauthnChallengeStore,
};
use facturas_backend::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use facturas_backend::domain::passkey::{
    CHALLENGE_TTL_MINUTES, ChallengeKind, PASSKEY_NAME_MAX_LEN, user_handle,
};
use facturas_backend::domain::user::{Role, User};
use facturas_backend::infrastructure::security::rate_limit::InMemoryRateLimiter;

use crate::fakes::Memory;

#[derive(Default)]
pub struct FakePasskeys {
    rows: Mutex<Vec<StoredPasskey>>,
}

#[async_trait]
impl PasskeyRepository for FakePasskeys {
    async fn insert(&self, passkey: NewPasskey) -> DomainResult<StoredPasskey> {
        let mut rows = self.rows.lock().unwrap();
        if rows
            .iter()
            .any(|row| row.credential_id == passkey.credential_id)
        {
            return Err(ErrorCode::PasskeyAlreadyRegistered.into());
        }
        let stored = StoredPasskey {
            id: rows.len() as i64 + 1,
            user_id: passkey.user_id,
            credential_id: passkey.credential_id,
            credential: passkey.credential,
            name: passkey.name,
            created_at: Utc::now(),
            last_used_at: None,
        };
        rows.push(stored.clone());
        Ok(stored)
    }

    async fn list(&self, user_id: i64) -> DomainResult<Vec<StoredPasskey>> {
        let rows = self.rows.lock().unwrap();
        Ok(rows
            .iter()
            .filter(|r| r.user_id == user_id)
            .cloned()
            .collect())
    }

    async fn delete(&self, user_id: i64, id: i64) -> DomainResult<bool> {
        let mut rows = self.rows.lock().unwrap();
        let before = rows.len();
        rows.retain(|r| !(r.id == id && r.user_id == user_id));
        Ok(rows.len() < before)
    }

    async fn find_by_credential_id(&self, id: &[u8]) -> DomainResult<Option<StoredPasskey>> {
        let rows = self.rows.lock().unwrap();
        Ok(rows.iter().find(|r| r.credential_id == id).cloned())
    }

    async fn record_use(
        &self,
        id: i64,
        credential: &Value,
        used_at: DateTime<Utc>,
    ) -> DomainResult<()> {
        let mut rows = self.rows.lock().unwrap();
        if let Some(row) = rows.iter_mut().find(|r| r.id == id) {
            row.credential = credential.clone();
            row.last_used_at = Some(used_at);
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct FakeChallenges {
    rows: Mutex<Vec<NewChallenge>>,
}

#[async_trait]
impl WebauthnChallengeStore for FakeChallenges {
    async fn issue(&self, challenge: NewChallenge) -> DomainResult<()> {
        self.rows.lock().unwrap().push(challenge);
        Ok(())
    }

    async fn consume(
        &self,
        id: Uuid,
        kind: ChallengeKind,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<StoredChallenge>> {
        let mut rows = self.rows.lock().unwrap();
        let position = rows
            .iter()
            .position(|c| c.id == id && c.kind == kind && c.expires_at > now);
        Ok(position.map(|index| {
            let challenge = rows.remove(index);
            StoredChallenge {
                user_id: challenge.user_id,
                state: challenge.state,
            }
        }))
    }
}

/// Accepts any answer that carries a `credential_id` (a list of bytes).
pub struct FakeEngine;

impl PasskeyEngine for FakeEngine {
    fn start_registration(
        &self,
        user_handle: Uuid,
        username: &str,
        _: &str,
        exclude: &[Vec<u8>],
    ) -> DomainResult<PasskeyRegistrationStart> {
        Ok(PasskeyRegistrationStart {
            options: json!({"publicKey": {"user": {"name": username}, "exclude": exclude}}),
            state: json!({"handle": user_handle.to_string()}),
        })
    }

    fn finish_registration(&self, response: &Value, _: &Value) -> DomainResult<VerifiedPasskey> {
        let id: Vec<u8> = serde_json::from_value(response["credential_id"].clone())
            .map_err(|_| Failure::new(ErrorCode::PasskeyRegistrationFailed))?;
        Ok(VerifiedPasskey {
            credential_id: id,
            credential: json!({"fake": true}),
        })
    }

    fn start_authentication(&self) -> DomainResult<PasskeyAuthenticationStart> {
        Ok(PasskeyAuthenticationStart {
            options: json!({"publicKey": {"allowCredentials": [], "userVerification": "required"}}),
            state: json!({"login": true}),
        })
    }

    fn identify_authentication(&self, response: &Value) -> DomainResult<PresentedCredential> {
        let failed = || Failure::new(ErrorCode::PasskeyAuthenticationFailed);
        let credential_id: Vec<u8> =
            serde_json::from_value(response["credential_id"].clone()).map_err(|_| failed())?;
        let user_handle = response["user_handle"]
            .as_str()
            .and_then(|handle| Uuid::parse_str(handle).ok())
            .ok_or_else(failed)?;
        Ok(PresentedCredential {
            user_handle,
            credential_id,
        })
    }

    fn finish_authentication(
        &self,
        response: &Value,
        _: &Value,
        stored: &Value,
    ) -> DomainResult<Value> {
        if response["valid"] == json!(false) {
            return Err(ErrorCode::PasskeyAuthenticationFailed.into());
        }
        Ok(json!({"fake": true, "counter": Self::assertion_counter(stored) + 1}))
    }
}

/// An assertion is `{"credential_id": [..], "user_handle": "<uuid>"}`; it
/// verifies unless it carries `"valid": false`, and each verification
/// advances the stored `counter`.
impl FakeEngine {
    fn assertion_counter(stored: &Value) -> u64 {
        stored["counter"].as_u64().unwrap_or(0)
    }
}

struct FakeClock(Mutex<DateTime<Utc>>);

impl Clock for FakeClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
}

struct World {
    service: PasskeyService,
    memory: Memory,
    passkeys: Arc<FakePasskeys>,
    challenges: Arc<FakeChallenges>,
    clock: Arc<FakeClock>,
    owner: User,
    other: User,
}

fn world() -> World {
    let memory = Memory::default();
    let challenges = Arc::new(FakeChallenges::default());
    let clock = Arc::new(FakeClock(Mutex::new(Utc::now())));
    let passkeys = Arc::new(FakePasskeys::default());
    let service = PasskeyService::new(
        Arc::new(memory.clone()),
        passkeys.clone(),
        challenges.clone(),
        Arc::new(FakeEngine),
        Arc::new(memory.clone()),
        Arc::new(InMemoryRateLimiter::default()),
        clock.clone(),
        memory.services().auth.clone(),
    );
    World {
        service,
        passkeys,
        memory: memory.clone(),
        challenges,
        clock,
        owner: memory.add_user("owner", Role::User),
        other: memory.add_user("other", Role::User),
    }
}

const PASSWORD: &str = "password-owner";

fn answer(id: &[u8]) -> Value {
    json!({"credential_id": id})
}

fn code<T: std::fmt::Debug>(result: DomainResult<T>) -> ErrorCode {
    result.unwrap_err().code
}

#[tokio::test]
async fn starting_a_registration_requires_the_current_password() {
    let w = world();
    assert_eq!(
        code(w.service.start_registration(&w.owner, "wrong").await),
        ErrorCode::PasskeyPasswordInvalid
    );
    assert_eq!(
        code(w.service.start_registration(&w.owner, "").await),
        ErrorCode::PasskeyPasswordInvalid
    );
    let offer = w
        .service
        .start_registration(&w.owner, PASSWORD)
        .await
        .unwrap();
    assert_eq!(offer.options["publicKey"]["user"]["name"], "owner");
}

#[tokio::test]
async fn a_registration_stores_the_passkey_and_excludes_it_next_time() {
    let w = world();
    let offer = w
        .service
        .start_registration(&w.owner, PASSWORD)
        .await
        .unwrap();
    let passkey = w
        .service
        .finish_registration(&w.owner, offer.challenge_id, "  Pixel  ", &answer(&[1, 2]))
        .await
        .unwrap();
    assert_eq!(passkey.name, "Pixel");
    assert_eq!(passkey.last_used_at, None);
    let listed = w.service.list(&w.owner).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, passkey.id);

    let next = w
        .service
        .start_registration(&w.owner, PASSWORD)
        .await
        .unwrap();
    assert_eq!(next.options["publicKey"]["exclude"], json!([[1, 2]]));
}

#[tokio::test]
async fn a_challenge_works_once() {
    let w = world();
    let offer = w
        .service
        .start_registration(&w.owner, PASSWORD)
        .await
        .unwrap();
    w.service
        .finish_registration(&w.owner, offer.challenge_id, "One", &answer(&[1]))
        .await
        .unwrap();
    assert_eq!(
        code(
            w.service
                .finish_registration(&w.owner, offer.challenge_id, "Two", &answer(&[2]))
                .await
        ),
        ErrorCode::PasskeyChallengeInvalid
    );
    assert_eq!(w.service.list(&w.owner).await.unwrap().len(), 1);
}

#[tokio::test]
async fn an_expired_challenge_is_rejected() {
    let w = world();
    let offer = w
        .service
        .start_registration(&w.owner, PASSWORD)
        .await
        .unwrap();
    *w.clock.0.lock().unwrap() += Duration::minutes(CHALLENGE_TTL_MINUTES + 1);
    assert_eq!(
        code(
            w.service
                .finish_registration(&w.owner, offer.challenge_id, "Late", &answer(&[1]))
                .await
        ),
        ErrorCode::PasskeyChallengeInvalid
    );
    assert!(w.service.list(&w.owner).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_challenge_of_another_account_or_an_unknown_one_is_rejected() {
    let w = world();
    let offer = w
        .service
        .start_registration(&w.owner, PASSWORD)
        .await
        .unwrap();
    assert_eq!(
        code(
            w.service
                .finish_registration(&w.other, offer.challenge_id, "Mine", &answer(&[1]))
                .await
        ),
        ErrorCode::PasskeyChallengeInvalid
    );
    assert_eq!(
        code(
            w.service
                .finish_registration(&w.owner, Uuid::new_v4(), "Mine", &answer(&[1]))
                .await
        ),
        ErrorCode::PasskeyChallengeInvalid
    );
    assert!(w.service.list(&w.other).await.unwrap().is_empty());
}

#[tokio::test]
async fn names_are_validated_without_burning_the_challenge() {
    let w = world();
    let offer = w
        .service
        .start_registration(&w.owner, PASSWORD)
        .await
        .unwrap();
    for bad in ["", "   ", &"x".repeat(PASSKEY_NAME_MAX_LEN + 1)] {
        let failure = w
            .service
            .finish_registration(&w.owner, offer.challenge_id, bad, &answer(&[1]))
            .await
            .unwrap_err();
        assert_eq!(failure.code, ErrorCode::PasskeyNameInvalid);
        assert_eq!(failure.param(ErrorParam::Max), Some("60"));
    }
    w.service
        .finish_registration(&w.owner, offer.challenge_id, "Ok", &answer(&[1]))
        .await
        .unwrap();
}

#[tokio::test]
async fn an_answer_that_does_not_verify_is_rejected_and_the_challenge_is_spent() {
    let w = world();
    let offer = w
        .service
        .start_registration(&w.owner, PASSWORD)
        .await
        .unwrap();
    assert_eq!(
        code(
            w.service
                .finish_registration(&w.owner, offer.challenge_id, "Bad", &json!({}))
                .await
        ),
        ErrorCode::PasskeyRegistrationFailed
    );
    assert_eq!(
        code(
            w.service
                .finish_registration(&w.owner, offer.challenge_id, "Bad", &answer(&[1]))
                .await
        ),
        ErrorCode::PasskeyChallengeInvalid
    );
    assert_eq!(w.challenges.rows.lock().unwrap().len(), 0);
}

#[tokio::test]
async fn the_same_credential_cannot_be_registered_twice() {
    let w = world();
    for expected in [None, Some(ErrorCode::PasskeyAlreadyRegistered)] {
        let offer = w
            .service
            .start_registration(&w.other, "password-other")
            .await
            .unwrap();
        let result = w
            .service
            .finish_registration(&w.other, offer.challenge_id, "Key", &answer(&[9]))
            .await;
        assert_eq!(result.err().map(|f| f.code), expected);
    }
}

#[tokio::test]
async fn only_own_passkeys_are_listed_and_deleted() {
    let w = world();
    let offer = w
        .service
        .start_registration(&w.owner, PASSWORD)
        .await
        .unwrap();
    let passkey = w
        .service
        .finish_registration(&w.owner, offer.challenge_id, "Mine", &answer(&[1]))
        .await
        .unwrap();
    assert!(w.service.list(&w.other).await.unwrap().is_empty());
    assert_eq!(
        code(w.service.delete(&w.other, passkey.id).await),
        ErrorCode::PasskeyNotFound
    );
    assert_eq!(w.service.list(&w.owner).await.unwrap().len(), 1);
    w.service.delete(&w.owner, passkey.id).await.unwrap();
    assert!(w.service.list(&w.owner).await.unwrap().is_empty());
    assert_eq!(
        code(w.service.delete(&w.owner, passkey.id).await),
        ErrorCode::PasskeyNotFound
    );
}

// --- sign-in ---------------------------------------------------------------

fn assertion(user: &User, id: &[u8]) -> Value {
    json!({"credential_id": id, "user_handle": user_handle(user.id).to_string()})
}

async fn registered(w: &World, user: &User, id: &[u8]) {
    let offer = w
        .service
        .start_registration(user, &format!("password-{}", user.username))
        .await
        .unwrap();
    w.service
        .finish_registration(user, offer.challenge_id, "Phone", &answer(id))
        .await
        .unwrap();
}

fn client() -> ClientContext {
    ClientContext::default()
}

#[tokio::test]
async fn starting_a_login_needs_no_account_and_asks_for_verification() {
    let w = world();
    let offer = w.service.start_login(&client()).await.unwrap();
    assert_eq!(offer.options["publicKey"]["userVerification"], "required");
    assert_eq!(offer.options["publicKey"]["allowCredentials"], json!([]));
}

#[tokio::test]
async fn a_passkey_login_opens_a_session_even_with_two_step_verification() {
    let w = world();
    w.memory
        .set_pending_secret(w.owner.id, b"sealed")
        .await
        .unwrap();
    w.memory
        .enable_mfa(w.owner.id, 1, Utc::now())
        .await
        .unwrap();
    registered(&w, &w.owner, &[7]).await;
    let offer = w.service.start_login(&client()).await.unwrap();
    let session = w
        .service
        .finish_login(offer.challenge_id, &assertion(&w.owner, &[7]), &client())
        .await
        .unwrap();
    assert_eq!(session.user.id, w.owner.id);
    assert!(session.user.mfa_enabled);
    assert!(!session.refresh_token.is_empty());
}

#[tokio::test]
async fn a_login_updates_the_credential_and_last_used_at() {
    let w = world();
    registered(&w, &w.owner, &[7]).await;
    assert!(
        w.service.list(&w.owner).await.unwrap()[0]
            .last_used_at
            .is_none()
    );
    let offer = w.service.start_login(&client()).await.unwrap();
    w.service
        .finish_login(offer.challenge_id, &assertion(&w.owner, &[7]), &client())
        .await
        .unwrap();
    let stored = w
        .passkeys
        .find_by_credential_id(&[7])
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.credential, json!({"fake": true, "counter": 1}));
    assert_eq!(stored.last_used_at, Some(*w.clock.0.lock().unwrap()));
}

#[tokio::test]
async fn an_unknown_credential_has_its_own_error() {
    let w = world();
    let offer = w.service.start_login(&client()).await.unwrap();
    assert_eq!(
        code(
            w.service
                .finish_login(offer.challenge_id, &assertion(&w.owner, &[9]), &client())
                .await
        ),
        ErrorCode::PasskeyUnknownCredential
    );
}

#[tokio::test]
async fn a_login_challenge_works_once_and_expires() {
    let w = world();
    registered(&w, &w.owner, &[7]).await;
    let offer = w.service.start_login(&client()).await.unwrap();
    w.service
        .finish_login(offer.challenge_id, &assertion(&w.owner, &[7]), &client())
        .await
        .unwrap();
    assert_eq!(
        code(
            w.service
                .finish_login(offer.challenge_id, &assertion(&w.owner, &[7]), &client())
                .await
        ),
        ErrorCode::PasskeyChallengeInvalid
    );
    let late = w.service.start_login(&client()).await.unwrap();
    *w.clock.0.lock().unwrap() += Duration::minutes(CHALLENGE_TTL_MINUTES + 1);
    assert_eq!(
        code(
            w.service
                .finish_login(late.challenge_id, &assertion(&w.owner, &[7]), &client())
                .await
        ),
        ErrorCode::PasskeyChallengeInvalid
    );
}

#[tokio::test]
async fn a_registration_challenge_cannot_answer_a_login() {
    let w = world();
    registered(&w, &w.owner, &[7]).await;
    let offer = w
        .service
        .start_registration(&w.owner, PASSWORD)
        .await
        .unwrap();
    assert_eq!(
        code(
            w.service
                .finish_login(offer.challenge_id, &assertion(&w.owner, &[7]), &client())
                .await
        ),
        ErrorCode::PasskeyChallengeInvalid
    );
}

#[tokio::test]
async fn a_user_handle_that_is_not_the_credentials_owner_is_rejected() {
    let w = world();
    registered(&w, &w.owner, &[7]).await;
    let offer = w.service.start_login(&client()).await.unwrap();
    assert_eq!(
        code(
            w.service
                .finish_login(offer.challenge_id, &assertion(&w.other, &[7]), &client())
                .await
        ),
        ErrorCode::PasskeyUnknownCredential
    );
}

#[tokio::test]
async fn a_passkey_of_a_missing_account_is_rejected_as_unknown() {
    let w = world();
    let ghost = User {
        id: 9_999,
        ..w.owner.clone()
    };
    w.passkeys
        .insert(NewPasskey {
            user_id: ghost.id,
            credential_id: vec![5],
            credential: json!({"fake": true}),
            name: "Ghost".into(),
        })
        .await
        .unwrap();
    let offer = w.service.start_login(&client()).await.unwrap();
    assert_eq!(
        code(
            w.service
                .finish_login(offer.challenge_id, &assertion(&ghost, &[5]), &client())
                .await
        ),
        ErrorCode::PasskeyUnknownCredential
    );
}

#[tokio::test]
async fn an_answer_that_does_not_verify_is_rejected_and_leaves_the_credential_alone() {
    let w = world();
    registered(&w, &w.owner, &[7]).await;
    let offer = w.service.start_login(&client()).await.unwrap();
    let mut bad = assertion(&w.owner, &[7]);
    bad["valid"] = json!(false);
    assert_eq!(
        code(
            w.service
                .finish_login(offer.challenge_id, &bad, &client())
                .await
        ),
        ErrorCode::PasskeyAuthenticationFailed
    );
    let stored = w
        .passkeys
        .find_by_credential_id(&[7])
        .await
        .unwrap()
        .unwrap();
    assert!(stored.last_used_at.is_none());
    assert_eq!(
        code(
            w.service
                .finish_login(offer.challenge_id, &assertion(&w.owner, &[7]), &client())
                .await
        ),
        ErrorCode::PasskeyChallengeInvalid
    );
}

#[tokio::test]
async fn repeated_failed_logins_from_one_client_are_rate_limited() {
    let w = world();
    registered(&w, &w.owner, &[7]).await;
    for _ in 0..5 {
        let offer = w.service.start_login(&client()).await.unwrap();
        assert_eq!(
            code(
                w.service
                    .finish_login(offer.challenge_id, &assertion(&w.owner, &[9]), &client())
                    .await
            ),
            ErrorCode::PasskeyUnknownCredential
        );
    }
    assert_eq!(
        code(w.service.start_login(&client()).await),
        ErrorCode::AuthRateLimited
    );
    assert_eq!(
        code(
            w.service
                .finish_login(Uuid::new_v4(), &assertion(&w.owner, &[7]), &client())
                .await
        ),
        ErrorCode::AuthRateLimited
    );
    let other_client = ClientContext {
        ip: Some("10.0.0.2".into()),
        user_agent: None,
    };
    assert!(w.service.start_login(&other_client).await.is_ok());
}

#[tokio::test]
async fn a_successful_login_forgives_earlier_failures() {
    let w = world();
    registered(&w, &w.owner, &[7]).await;
    for _ in 0..4 {
        let offer = w.service.start_login(&client()).await.unwrap();
        let _ = w
            .service
            .finish_login(offer.challenge_id, &assertion(&w.owner, &[9]), &client())
            .await;
    }
    let offer = w.service.start_login(&client()).await.unwrap();
    w.service
        .finish_login(offer.challenge_id, &assertion(&w.owner, &[7]), &client())
        .await
        .unwrap();
    for _ in 0..4 {
        let offer = w.service.start_login(&client()).await.unwrap();
        let _ = w
            .service
            .finish_login(offer.challenge_id, &assertion(&w.owner, &[9]), &client())
            .await;
    }
    assert!(w.service.start_login(&client()).await.is_ok());
}

/// Rows stored for sign-ins that were started and never answered.
fn pending_challenges(w: &World) -> usize {
    w.challenges.rows.lock().unwrap().len()
}

#[tokio::test]
async fn ordinary_use_never_locks_a_client_out_of_starting_a_login() {
    let w = world();
    for _ in 0..100 {
        w.service.start_login(&client()).await.unwrap();
    }
    assert_eq!(pending_challenges(&w), 100);
}

#[tokio::test]
async fn the_301st_start_in_a_window_is_rate_limited_per_client() {
    let w = world();
    for _ in 0..300 {
        w.service.start_login(&client()).await.unwrap();
    }
    assert_eq!(
        code(w.service.start_login(&client()).await),
        ErrorCode::AuthRateLimited
    );
    assert_eq!(pending_challenges(&w), 300);
    let other_client = ClientContext {
        ip: Some("10.0.0.3".into()),
        user_agent: None,
    };
    assert!(w.service.start_login(&other_client).await.is_ok());
}

#[tokio::test]
async fn a_successful_login_resets_the_start_budget() {
    let w = world();
    registered(&w, &w.owner, &[7]).await;
    for _ in 0..299 {
        w.service.start_login(&client()).await.unwrap();
    }
    let offer = w.service.start_login(&client()).await.unwrap();
    assert_eq!(
        code(w.service.start_login(&client()).await),
        ErrorCode::AuthRateLimited
    );
    w.service
        .finish_login(offer.challenge_id, &assertion(&w.owner, &[7]), &client())
        .await
        .unwrap();
    for _ in 0..300 {
        w.service.start_login(&client()).await.unwrap();
    }
    assert_eq!(
        code(w.service.start_login(&client()).await),
        ErrorCode::AuthRateLimited
    );
}

#[tokio::test]
async fn starting_logins_does_not_consume_the_finish_failure_budget() {
    let w = world();
    registered(&w, &w.owner, &[7]).await;
    let mut offers = Vec::new();
    for _ in 0..100 {
        offers.push(w.service.start_login(&client()).await.unwrap());
    }
    assert_eq!(
        code(
            w.service
                .finish_login(
                    offers[0].challenge_id,
                    &assertion(&w.owner, &[9]),
                    &client()
                )
                .await
        ),
        ErrorCode::PasskeyUnknownCredential
    );
    w.service
        .finish_login(
            offers[1].challenge_id,
            &assertion(&w.owner, &[7]),
            &client(),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn a_success_from_one_client_does_not_reset_another_clients_start_budget() {
    let w = world();
    registered(&w, &w.owner, &[7]).await;
    let client_b = ClientContext {
        ip: Some("10.0.0.4".into()),
        user_agent: None,
    };
    let mut first_of_a = None;
    for i in 0..300 {
        let offer = w.service.start_login(&client()).await.unwrap();
        if i == 0 {
            first_of_a = Some(offer);
        }
        w.service.start_login(&client_b).await.unwrap();
    }
    w.service
        .finish_login(
            first_of_a.unwrap().challenge_id,
            &assertion(&w.owner, &[7]),
            &client(),
        )
        .await
        .unwrap();
    assert!(w.service.start_login(&client()).await.is_ok());
    assert_eq!(
        code(w.service.start_login(&client_b).await),
        ErrorCode::AuthRateLimited
    );
}

#[tokio::test]
async fn a_deactivated_account_cannot_sign_in_with_a_passkey() {
    let w = world();
    registered(&w, &w.owner, &[7]).await;
    w.memory.disable(w.owner.id);
    let offer = w.service.start_login(&client()).await.unwrap();
    assert_eq!(
        code(
            w.service
                .finish_login(offer.challenge_id, &assertion(&w.owner, &[7]), &client())
                .await
        ),
        ErrorCode::AuthAccountDisabled
    );
    w.memory.enable(w.owner.id);
    let offer = w.service.start_login(&client()).await.unwrap();
    assert!(
        w.service
            .finish_login(offer.challenge_id, &assertion(&w.owner, &[7]), &client())
            .await
            .is_ok()
    );
}
