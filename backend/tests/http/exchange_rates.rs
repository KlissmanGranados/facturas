use axum::http::{Method, StatusCode};
use facturas_backend::domain::exchange_rate::RateError;
use serde_json::json;

use crate::support::app;

const DISCLAIMER: &str = "Suggested, reference-only rate. It may differ from or lag behind the market or the official publication. Verify or adjust it before applying it.";
const SUGGESTION: &str = "/exchange-rates/suggestion";

#[tokio::test]
async fn the_suggestion_requires_a_signed_in_user() {
    let Some(app) = app().await else { return };
    let reply = app
        .send(
            Method::GET,
            &format!("{SUGGESTION}?from=USD&to=VES"),
            None,
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    assert_eq!(app.bcv.calls(), 0);
    app.cleanup().await;
}

#[tokio::test]
async fn a_plain_user_gets_a_suggestion_with_the_documented_shape() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.admin().await;
    let (_, user) = app.user(&admin, "plain").await;
    app.bcv.answer(Ok(36.5012));
    let reply = app
        .send(
            Method::GET,
            &format!("{SUGGESTION}?from=usd&to=ves"),
            Some(&user),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    let body = reply.json();
    let fetched_at = body["fetched_at"].as_str().unwrap().to_string();
    assert!(
        chrono::DateTime::parse_from_rfc3339(&fetched_at).is_ok(),
        "{fetched_at}"
    );
    assert_eq!(
        body,
        json!({
            "available": true,
            "from": "USD",
            "to": "VES",
            "rate": 36.5012,
            "source": "Fake source",
            "source_url": "https://rates.example/",
            "fetched_at": fetched_at,
            "is_suggested": true,
            "disclaimer": DISCLAIMER,
        })
    );
    app.cleanup().await;
}

#[tokio::test]
async fn pairs_without_ves_use_the_other_source_and_repeats_hit_the_cache() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.admin().await;
    app.frankfurter.answer(Ok(0.91449));
    let path = format!("{SUGGESTION}?from=USD&to=EUR");
    for _ in 0..2 {
        let reply = app.send(Method::GET, &path, Some(&admin), None, None).await;
        assert_eq!(reply.json()["rate"], json!(0.91449));
    }
    assert_eq!((app.frankfurter.calls(), app.bcv.calls()), (1, 0));
    app.cleanup().await;
}

#[tokio::test]
async fn a_failing_source_answers_200_with_the_reason() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.admin().await;
    for (error, reason) in [
        (RateError::SourceUnavailable, "source_unavailable"),
        (RateError::UnsupportedPair, "unsupported_pair"),
    ] {
        app.bcv.answer(Err(error));
        let reply = app
            .send(
                Method::GET,
                &format!("{SUGGESTION}?from=USD&to=VES"),
                Some(&admin),
                None,
                None,
            )
            .await;
        assert_eq!(reply.status, StatusCode::OK);
        assert_eq!(
            reply.json(),
            json!({
                "available": false,
                "from": "USD",
                "to": "VES",
                "reason": reason,
                "disclaimer": DISCLAIMER,
            })
        );
    }
    app.cleanup().await;
}

#[tokio::test]
async fn invalid_codes_and_equal_currencies_are_422_in_the_error_envelope() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.admin().await;
    for (query, code) in [
        ("from=US&to=VES", "exchange_rate.currency_invalid"),
        ("from=USD&to=V3S", "exchange_rate.currency_invalid"),
        ("from=USDT&to=VES", "exchange_rate.currency_invalid"),
        ("from=USD", "exchange_rate.currency_invalid"),
        ("", "exchange_rate.currency_invalid"),
        ("from=usd&to=USD", "exchange_rate.same_currency"),
    ] {
        let reply = app
            .send(
                Method::GET,
                &format!("{SUGGESTION}?{query}"),
                Some(&admin),
                Some("en"),
                None,
            )
            .await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{query}");
        assert_eq!(reply.code(), code, "{query}");
        assert!(
            !reply.message().is_empty() && reply.message() != code,
            "{query}"
        );
    }
    assert_eq!((app.bcv.calls(), app.frankfurter.calls()), (0, 0));
    app.cleanup().await;
}
