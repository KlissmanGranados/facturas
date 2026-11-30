use axum::http::{Method, StatusCode};
use facturas_backend::domain::exchange_rate::RateError;
use serde_json::json;

use chrono::{Duration, Utc};
use facturas_backend::application::ports::ExchangeRateRepository;
use facturas_backend::domain::exchange_rate::{CurrencyPair, RateQuote, RateSource};
use facturas_backend::infrastructure::exchange_rates::job::run_cycle;
use facturas_backend::infrastructure::postgres::exchange_rates::PgExchangeRateRepository;

use crate::support::{EXCHANGE_RATES, TestApp, app};

const OWN_PAIR: (&str, &str) = ("ZQA", "ZQB");

/// Removes the rows of every pair these tests use.
async fn clear_rates(app: &TestApp) {
    sqlx::query(
        "DELETE FROM exchange_rates WHERE (from_currency, to_currency) IN \
         (('USD','VES'),('USD','EUR'),('ZQA','ZQB'))",
    )
    .execute(&app.pool)
    .await
    .unwrap();
}

fn quote(rate: f64, fetched_at: chrono::DateTime<Utc>) -> RateQuote {
    RateQuote {
        from: OWN_PAIR.0.to_string(),
        to: OWN_PAIR.1.to_string(),
        rate,
        source: "ignored".to_string(),
        source_url: "https://rates.example/".to_string(),
        fetched_at,
    }
}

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
    let _guard = EXCHANGE_RATES.lock().await;
    clear_rates(&app).await;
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
            "age_seconds": 0,
            "stale": false,
            "is_suggested": true,
            "disclaimer": DISCLAIMER,
        })
    );
    app.cleanup().await;
}

#[tokio::test]
async fn pairs_without_ves_use_the_other_source_and_repeats_read_the_stored_row() {
    let Some(app) = app().await else { return };
    let _guard = EXCHANGE_RATES.lock().await;
    clear_rates(&app).await;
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
    let _guard = EXCHANGE_RATES.lock().await;
    clear_rates(&app).await;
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
    let _guard = EXCHANGE_RATES.lock().await;
    clear_rates(&app).await;
    let (_, admin) = app.admin().await;
    for (query, code) in [
        ("from=US&to=VES", "exchange_rate.currency_invalid"),
        ("from=USD&to=V3S", "exchange_rate.currency_invalid"),
        ("from=USDTX&to=VES", "exchange_rate.currency_invalid"),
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

#[tokio::test]
async fn the_suggestion_is_the_latest_stored_row_with_its_age_and_stale_flag() {
    let Some(app) = app().await else { return };
    let _guard = EXCHANGE_RATES.lock().await;
    clear_rates(&app).await;
    let (_, admin) = app.admin().await;
    let repository = PgExchangeRateRepository::new(app.pool.clone());
    let now = Utc::now();
    repository
        .insert(RateSource::Bcv, &quote(1.0, now - Duration::hours(5)))
        .await
        .unwrap();
    repository
        .insert(RateSource::Bcv, &quote(2.0, now - Duration::seconds(1900)))
        .await
        .unwrap();
    let path = format!("{SUGGESTION}?from={}&to={}", OWN_PAIR.0, OWN_PAIR.1);
    let body = app
        .send(Method::GET, &path, Some(&admin), None, None)
        .await
        .json();
    assert_eq!(body["rate"], json!(2.0));
    assert_eq!(body["source"], json!("BCV"));
    assert_eq!(body["stale"], json!(true));
    let age = body["age_seconds"].as_i64().unwrap();
    assert!((1900..1910).contains(&age), "{age}");
    repository
        .insert(
            RateSource::Bcv,
            &quote(3.0, Utc::now() - Duration::seconds(60)),
        )
        .await
        .unwrap();
    let body = app
        .send(Method::GET, &path, Some(&admin), None, None)
        .await
        .json();
    assert_eq!(body["rate"], json!(3.0));
    assert_eq!(body["stale"], json!(false));
    let age = body["age_seconds"].as_i64().unwrap();
    assert!((60..70).contains(&age), "{age}");
    assert_eq!((app.bcv.calls(), app.frankfurter.calls()), (0, 0));
    clear_rates(&app).await;
    app.cleanup().await;
}

#[tokio::test]
async fn the_postgres_repository_inserts_and_reads_back_the_latest_row_and_history() {
    let Some(app) = app().await else { return };
    let _guard = EXCHANGE_RATES.lock().await;
    clear_rates(&app).await;
    let repository = PgExchangeRateRepository::new(app.pool.clone());
    let pair = CurrencyPair::parse(OWN_PAIR.0, OWN_PAIR.1).unwrap();
    assert!(repository.latest(&pair).await.unwrap().is_none());
    let now = Utc::now();
    repository
        .insert(
            RateSource::Frankfurter,
            &quote(0.5, now - Duration::hours(2)),
        )
        .await
        .unwrap();
    repository
        .insert(RateSource::Bcv, &quote(0.75, now - Duration::hours(1)))
        .await
        .unwrap();
    assert!(!repository.is_empty().await.unwrap());
    let latest = repository.latest(&pair).await.unwrap().unwrap();
    assert_eq!((latest.rate, latest.source.as_str()), (0.75, "BCV"));
    assert_eq!(latest.source_url, "https://rates.example/");
    let history = repository
        .history(&pair, now - Duration::minutes(150), now)
        .await
        .unwrap();
    let rates: Vec<f64> = history.iter().map(|q| q.rate).collect();
    assert_eq!(rates, [0.5, 0.75]);
    assert_eq!(history[0].source, "Frankfurter (ECB)");
    let recent = repository
        .history(&pair, now - Duration::minutes(90), now)
        .await
        .unwrap();
    assert_eq!(recent.len(), 1);
    clear_rates(&app).await;
    app.cleanup().await;
}

#[tokio::test]
async fn a_refresh_cycle_stores_the_working_pairs_and_skips_when_the_lock_is_held() {
    let Some(app) = app().await else { return };
    let _guard = EXCHANGE_RATES.lock().await;
    clear_rates(&app).await;
    app.bcv.answer(Ok(36.5));
    let pairs = [
        CurrencyPair::parse("USD", "VES").unwrap(),
        CurrencyPair::parse("USD", "EUR").unwrap(),
    ];
    // Frankfurter keeps failing: its pair fails, the BCV one is stored.
    let summary = run_cycle(&app.pool, &app.services, &pairs).await.unwrap();
    assert_eq!((summary.ok, summary.failed), (1, 1));
    let stored: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM exchange_rates WHERE from_currency = 'USD' AND to_currency = 'VES'",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(stored, 1);
    // Another session holding the lock makes the cycle a no-op.
    let mut holder = app.pool.acquire().await.unwrap();
    let held: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(facturas_backend::infrastructure::exchange_rates::job::REFRESH_LOCK_KEY)
        .fetch_one(&mut *holder)
        .await
        .unwrap();
    assert!(held);
    let calls = app.bcv.calls();
    assert!(run_cycle(&app.pool, &app.services, &pairs).await.is_none());
    assert_eq!(app.bcv.calls(), calls);
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(facturas_backend::infrastructure::exchange_rates::job::REFRESH_LOCK_KEY)
        .execute(&mut *holder)
        .await
        .unwrap();
    drop(holder);
    assert!(run_cycle(&app.pool, &app.services, &pairs).await.is_some());
    clear_rates(&app).await;
    app.cleanup().await;
}
