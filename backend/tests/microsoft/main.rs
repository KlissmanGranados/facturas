//! The reqwest client against a local fake of Microsoft's endpoints.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Form, Json, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};

use facturas_backend::application::ports::{DevicePoll, MicrosoftOAuth, RefreshOutcome};
use facturas_backend::domain::error::ErrorCode;
use facturas_backend::infrastructure::microsoft::HttpMicrosoftOAuth;

type Form_ = HashMap<String, String>;

#[derive(Default)]
struct Fake {
    /// Every form received: (path, fields).
    requests: Mutex<Vec<(String, Form_)>>,
    /// The next answer of `/token`: (status, body).
    token: Mutex<Option<(u16, Value)>>,
    device: Mutex<Option<(u16, Value)>>,
}

async fn devicecode(
    State(fake): State<Arc<Fake>>,
    Form(form): Form<Form_>,
) -> (StatusCode, Json<Value>) {
    fake.requests
        .lock()
        .unwrap()
        .push(("/devicecode".into(), form));
    let (status, body) = fake.device.lock().unwrap().clone().unwrap_or((
        200,
        json!({
            "device_code": "DEV-SECRET", "user_code": "ABCD1234",
            "verification_uri": "https://microsoft.com/devicelogin",
            "expires_in": 900, "interval": 5
        }),
    ));
    (StatusCode::from_u16(status).unwrap(), Json(body))
}

async fn token(
    State(fake): State<Arc<Fake>>,
    Form(form): Form<Form_>,
) -> (StatusCode, Json<Value>) {
    fake.requests.lock().unwrap().push(("/token".into(), form));
    let (status, body) = fake
        .token
        .lock()
        .unwrap()
        .clone()
        .expect("a scripted token answer");
    (StatusCode::from_u16(status).unwrap(), Json(body))
}

async fn start() -> (Arc<Fake>, HttpMicrosoftOAuth) {
    let fake = Arc::new(Fake::default());
    let router = Router::new()
        .route("/consumers/oauth2/v2.0/devicecode", post(devicecode))
        .route("/consumers/oauth2/v2.0/token", post(token))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = HttpMicrosoftOAuth::new(
        "client-123",
        &format!("http://{address}/consumers/oauth2/v2.0/"),
    )
    .unwrap();
    (fake, client)
}

fn id_token(claims: Value) -> String {
    let part = |value: &Value| URL_SAFE_NO_PAD.encode(serde_json::to_vec(value).unwrap());
    format!("{}.{}.sig", part(&json!({"alg": "RS256"})), part(&claims))
}

fn answer(fake: &Fake, status: u16, body: Value) {
    *fake.token.lock().unwrap() = Some((status, body));
}

#[tokio::test]
async fn the_device_code_request_sends_the_client_and_scope() {
    let (fake, client) = start().await;
    assert!(client.available());
    let code = client.start_device_code().await.unwrap();
    assert_eq!(code.device_code, "DEV-SECRET");
    assert_eq!(code.user_code, "ABCD1234");
    assert_eq!(code.verification_uri, "https://microsoft.com/devicelogin");
    assert_eq!((code.expires_in, code.interval), (900, 5));
    assert!(
        !format!("{code:?}").contains("DEV-SECRET"),
        "the device code is redacted"
    );
    let requests = fake.requests.lock().unwrap();
    let (path, form) = &requests[0];
    assert_eq!(path, "/devicecode");
    assert_eq!(form["client_id"], "client-123");
    assert_eq!(
        form["scope"],
        "https://outlook.office.com/SMTP.Send offline_access openid email profile"
    );
}

#[tokio::test]
async fn a_refused_device_code_request_is_a_typed_failure() {
    let (fake, client) = start().await;
    *fake.device.lock().unwrap() = Some((400, json!({"error": "invalid_client"})));
    let failure = client.start_device_code().await.unwrap_err();
    assert_eq!(failure.code, ErrorCode::SmtpMicrosoftFailed);
}

#[tokio::test]
async fn polling_maps_microsoft_answers() {
    let (fake, client) = start().await;
    for (status, error, expected) in [
        (400, "authorization_pending", DevicePoll::Pending),
        (400, "slow_down", DevicePoll::SlowDown),
        (400, "authorization_declined", DevicePoll::Declined),
        (400, "access_denied", DevicePoll::Declined),
        (400, "expired_token", DevicePoll::Expired),
        (
            400,
            "bad_verification_code",
            DevicePoll::Failed("bad_verification_code".into()),
        ),
    ] {
        answer(&fake, status, json!({ "error": error }));
        assert_eq!(
            client.poll("DEV-SECRET").await.unwrap(),
            expected,
            "{error}"
        );
    }
    answer(&fake, 503, json!({}));
    assert_eq!(
        client.poll("DEV-SECRET").await.unwrap_err().code,
        ErrorCode::SmtpMicrosoftFailed
    );
    let requests = fake.requests.lock().unwrap();
    let (path, form) = &requests[0];
    assert_eq!(path, "/token");
    assert_eq!(form["client_id"], "client-123");
    assert_eq!(
        form["grant_type"],
        "urn:ietf:params:oauth:grant-type:device_code"
    );
    assert_eq!(form["device_code"], "DEV-SECRET");
}

#[tokio::test]
async fn a_grant_carries_the_tokens_and_the_mailbox_from_the_id_token() {
    let (fake, client) = start().await;
    answer(
        &fake,
        200,
        json!({
            "access_token": "ACCESS", "refresh_token": "REFRESH", "expires_in": 3599,
            "id_token": id_token(json!({"email": "ana@outlook.com", "preferred_username": "x@y.z"}))
        }),
    );
    let DevicePoll::Granted(tokens) = client.poll("d").await.unwrap() else {
        panic!("granted");
    };
    assert_eq!(tokens.access, "ACCESS");
    assert_eq!(tokens.refresh, "REFRESH");
    assert_eq!(tokens.expires_in, 3599);
    assert_eq!(tokens.email.as_deref(), Some("ana@outlook.com"));
    let debug = format!("{tokens:?}");
    assert!(
        !debug.contains("ACCESS") && !debug.contains("REFRESH"),
        "{debug}"
    );

    answer(
        &fake,
        200,
        json!({
            "access_token": "A", "refresh_token": "R", "expires_in": 60,
            "id_token": id_token(json!({"preferred_username": "bob@hotmail.com"}))
        }),
    );
    let DevicePoll::Granted(tokens) = client.poll("d").await.unwrap() else {
        panic!("granted");
    };
    assert_eq!(tokens.email.as_deref(), Some("bob@hotmail.com"));

    answer(
        &fake,
        200,
        json!({"access_token": "A", "refresh_token": "R", "expires_in": 60,
               "id_token": "not-a-jwt"}),
    );
    let DevicePoll::Granted(tokens) = client.poll("d").await.unwrap() else {
        panic!("granted");
    };
    assert_eq!(tokens.email, None);
}

#[tokio::test]
async fn refresh_returns_rotated_tokens_or_invalid_grant() {
    let (fake, client) = start().await;
    answer(
        &fake,
        200,
        json!({"access_token": "NEW-A", "refresh_token": "NEW-R", "expires_in": 3600}),
    );
    let RefreshOutcome::Granted(tokens) = client.refresh("OLD-R").await.unwrap() else {
        panic!("granted");
    };
    assert_eq!(
        (tokens.access.as_str(), tokens.refresh.as_str()),
        ("NEW-A", "NEW-R")
    );
    {
        let requests = fake.requests.lock().unwrap();
        let (path, form) = &requests[0];
        assert_eq!(path, "/token");
        assert_eq!(form["grant_type"], "refresh_token");
        assert_eq!(form["refresh_token"], "OLD-R");
        assert_eq!(form["client_id"], "client-123");
        assert!(form["scope"].contains("SMTP.Send"));
    }
    // A response without a new refresh token keeps the old one.
    answer(
        &fake,
        200,
        json!({"access_token": "A2", "expires_in": 3600}),
    );
    let RefreshOutcome::Granted(tokens) = client.refresh("OLD-R").await.unwrap() else {
        panic!("granted");
    };
    assert_eq!(tokens.refresh, "OLD-R");

    answer(&fake, 400, json!({"error": "invalid_grant"}));
    assert_eq!(
        client.refresh("OLD-R").await.unwrap(),
        RefreshOutcome::InvalidGrant
    );
    // An outage or throttling is not a revoked grant.
    for status in [429, 500, 503] {
        answer(&fake, status, json!({"error": "temporarily_unavailable"}));
        assert_eq!(
            client.refresh("OLD-R").await.unwrap_err().code,
            ErrorCode::SmtpMicrosoftFailed,
            "{status}"
        );
    }
}

#[tokio::test]
async fn an_unreachable_authority_is_a_typed_failure() {
    let client = HttpMicrosoftOAuth::new("c", "http://127.0.0.1:1/x").unwrap();
    assert_eq!(
        client.start_device_code().await.unwrap_err().code,
        ErrorCode::SmtpMicrosoftFailed
    );
}

mod xoauth2 {
    use std::sync::{Arc, Mutex};

    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    use facturas_backend::application::ports::{EmailMessage, MailerFactory};
    use facturas_backend::domain::smtp::{AccountSmtp, SmtpAuthMethod, SmtpTls};
    use facturas_backend::infrastructure::mail::SmtpMailerFactory;

    /// A plain-text SMTP server that offers every mechanism and records the
    /// AUTH lines it receives.
    async fn fake_smtp() -> (u16, Arc<Mutex<Vec<String>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let auths = Arc::new(Mutex::new(Vec::new()));
        let seen = auths.clone();
        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let seen = seen.clone();
                tokio::spawn(async move {
                    let (read, mut write) = stream.into_split();
                    let mut lines = BufReader::new(read).lines();
                    write.write_all(b"220 fake ESMTP\r\n").await.unwrap();
                    let mut in_data = false;
                    while let Ok(Some(line)) = lines.next_line().await {
                        if in_data {
                            if line == "." {
                                in_data = false;
                                write.write_all(b"250 queued\r\n").await.unwrap();
                            }
                            continue;
                        }
                        let upper = line.to_uppercase();
                        let reply: &[u8] = if upper.starts_with("EHLO") {
                            b"250-fake\r\n250 AUTH PLAIN LOGIN XOAUTH2\r\n"
                        } else if upper.starts_with("AUTH") {
                            seen.lock().unwrap().push(line.clone());
                            b"235 2.7.0 Authentication successful\r\n"
                        } else if upper.starts_with("DATA") {
                            in_data = true;
                            b"354 go\r\n"
                        } else if upper.starts_with("QUIT") {
                            write.write_all(b"221 bye\r\n").await.unwrap();
                            break;
                        } else {
                            b"250 ok\r\n"
                        };
                        write.write_all(reply).await.unwrap();
                    }
                });
            }
        });
        (port, auths)
    }

    fn smtp(port: u16, method: SmtpAuthMethod) -> AccountSmtp {
        AccountSmtp {
            host: "127.0.0.1".into(),
            port,
            tls: SmtpTls::None,
            username: "ana@outlook.com".into(),
            from_email: "ana@outlook.com".into(),
            enabled: true,
            auth_method: method,
            ..AccountSmtp::default()
        }
    }

    fn message() -> EmailMessage {
        EmailMessage {
            to: "dest@example.com".into(),
            subject: "s".into(),
            body: "b".into(),
            attachments: Vec::new(),
            cc: Vec::new(),
            bcc: Vec::new(),
        }
    }

    #[tokio::test]
    async fn a_microsoft_mailer_authenticates_with_xoauth2_and_the_access_token() {
        let (port, auths) = fake_smtp().await;
        let mailer = SmtpMailerFactory
            .build(&smtp(port, SmtpAuthMethod::Microsoft), Some("TOKEN-123"))
            .unwrap();
        mailer.send(message()).await.unwrap();
        let auths = auths.lock().unwrap().clone();
        assert_eq!(auths.len(), 1, "{auths:?}");
        let (mechanism, payload) = auths[0].split_once(' ').unwrap();
        assert_eq!(mechanism, "AUTH");
        let (name, initial) = payload.split_once(' ').unwrap();
        assert_eq!(name, "XOAUTH2");
        let decoded = String::from_utf8(STANDARD.decode(initial).unwrap()).unwrap();
        assert_eq!(
            decoded,
            "user=ana@outlook.com\x01auth=Bearer TOKEN-123\x01\x01"
        );
    }

    #[tokio::test]
    async fn a_password_mailer_keeps_plain_authentication() {
        let (port, auths) = fake_smtp().await;
        let mailer = SmtpMailerFactory
            .build(&smtp(port, SmtpAuthMethod::Password), Some("secret"))
            .unwrap();
        mailer.send(message()).await.unwrap();
        let auths = auths.lock().unwrap().clone();
        assert_eq!(auths.len(), 1, "{auths:?}");
        assert!(auths[0].starts_with("AUTH PLAIN "), "{auths:?}");
    }
}
