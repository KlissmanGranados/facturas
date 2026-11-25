//! Real-network checks, skipped by default: run with
//! `cargo test --test exchange_rates -- --ignored`.
use std::time::Duration;

use facturas_backend::application::ports::RateProvider;
use facturas_backend::infrastructure::exchange_rates::{
    BcvRateProvider, DEFAULT_BCV_URL, DEFAULT_FRANKFURTER_URL, FrankfurterRateProvider,
};

#[tokio::test]
#[ignore = "needs internet access"]
async fn the_live_bcv_page_is_readable_over_verified_tls() {
    let provider = BcvRateProvider::new(DEFAULT_BCV_URL, Duration::from_secs(8)).unwrap();
    let quote = provider.fetch("USD", "VES").await.unwrap();
    assert!(quote.rate > 0.0);
    println!("BCV USD/VES = {}", quote.rate);
}

#[tokio::test]
#[ignore = "needs internet access"]
async fn the_live_frankfurter_api_answers() {
    let provider =
        FrankfurterRateProvider::new(DEFAULT_FRANKFURTER_URL, Duration::from_secs(8)).unwrap();
    let quote = provider.fetch("USD", "EUR").await.unwrap();
    println!("Frankfurter USD/EUR = {}", quote.rate);
    assert!(quote.rate > 0.0);
}
