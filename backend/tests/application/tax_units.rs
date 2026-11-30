use chrono::NaiveDate;

use facturas_backend::application::tax_units::TaxUnitService;
use facturas_backend::domain::error::{ErrorCode, Failure};
use facturas_backend::domain::tax_unit::TaxUnitInput;
use facturas_backend::domain::user::Role;

use crate::fakes::{FakeTaxUnits, Memory};

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).unwrap()
}

fn input(valid_from: NaiveDate, value: f64) -> TaxUnitInput {
    TaxUnitInput {
        valid_from,
        value,
        gazette_ref: Some("Gaceta".into()),
    }
}

fn code<T: std::fmt::Debug>(result: Result<T, Failure>) -> ErrorCode {
    result.unwrap_err().code
}

/// The two seeded values: 9 from 2023-01-01 and 43 from 2025-06-02.
fn service() -> TaxUnitService {
    TaxUnitService::new(FakeTaxUnits::seeded().repository())
}

#[tokio::test]
async fn the_value_in_force_is_the_latest_one_not_after_the_date() {
    let service = service();
    for (day, expected) in [
        (date(2025, 6, 1), 9.0),
        (date(2025, 6, 2), 43.0),
        (date(2026, 11, 29), 43.0),
        (date(2023, 1, 1), 9.0),
    ] {
        assert_eq!(
            service.value_on(day).await.unwrap().value,
            expected,
            "{day}"
        );
    }
}

#[tokio::test]
async fn a_date_before_the_first_value_is_unavailable_never_zero() {
    let failure = service().value_on(date(2022, 12, 31)).await.unwrap_err();
    assert_eq!(failure.code, ErrorCode::TaxUnitUnavailable);
}

#[tokio::test]
async fn the_list_is_newest_first_and_open_to_everyone() {
    let list = service().list().await.unwrap();
    let dates: Vec<_> = list.iter().map(|unit| unit.valid_from).collect();
    assert_eq!(dates, vec![date(2025, 6, 2), date(2023, 1, 1)]);
}

#[tokio::test]
async fn invalid_values_are_rejected() {
    let admin = Memory::default().add_user("admin", Role::Admin);
    let service = service();
    for value in [0.0, -5.0, f64::NAN] {
        assert_eq!(
            code(
                service
                    .create(&admin, &input(date(2027, 1, 1), value))
                    .await
            ),
            ErrorCode::TaxUnitValueInvalid
        );
    }
}

#[tokio::test]
async fn only_admins_create_and_delete() {
    let memory = Memory::default();
    let user = memory.add_user("plain", Role::User);
    let service = service();
    assert_eq!(
        code(service.create(&user, &input(date(2027, 1, 1), 50.0)).await),
        ErrorCode::AccessAdminRequired
    );
    assert_eq!(
        code(service.delete(&user, 1).await),
        ErrorCode::AccessAdminRequired
    );
    assert_eq!(service.list().await.unwrap().len(), 2);
}

#[tokio::test]
async fn a_duplicate_start_date_is_rejected() {
    let admin = Memory::default().add_user("admin", Role::Admin);
    let service = service();
    assert_eq!(
        code(service.create(&admin, &input(date(2025, 6, 2), 50.0)).await),
        ErrorCode::TaxUnitDateDuplicated
    );
}

#[tokio::test]
async fn an_admin_adds_a_value_that_then_applies_and_can_delete_it() {
    let admin = Memory::default().add_user("admin", Role::Admin);
    let service = service();
    let created = service
        .create(&admin, &input(date(2026, 3, 1), 60.0))
        .await
        .unwrap();
    assert_eq!(created.source.as_deref(), Some("manual"));
    assert_eq!(
        service.value_on(date(2026, 3, 1)).await.unwrap().value,
        60.0
    );
    service.delete(&admin, created.id).await.unwrap();
    assert_eq!(
        service.value_on(date(2026, 3, 1)).await.unwrap().value,
        43.0
    );
    assert_eq!(
        code(service.delete(&admin, created.id).await),
        ErrorCode::TaxUnitNotFound
    );
}
