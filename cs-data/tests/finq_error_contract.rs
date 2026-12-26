#![cfg(feature = "full")]

mod common;

use chrono::{Duration, NaiveDate, TimeZone, Utc};
use cs_data::{FinqEquityRepository, FinqOptionsRepository};
use cs_domain::repositories::{EquityDataRepository, OptionsDataRepository, RepositoryError};

const SYMBOL: &str = "AAPL";

fn session_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2025, 2, 25).expect("valid Tuesday")
}

fn next_day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2025, 2, 26).expect("valid Wednesday")
}

fn target_time() -> chrono::DateTime<Utc> {
    // 10:30 ET on 2025-02-25 (EST = UTC-5), inside regular session
    Utc.with_ymd_and_hms(2025, 2, 25, 15, 30, 0)
        .single()
        .expect("valid timestamp")
}

fn expiration() -> NaiveDate {
    NaiveDate::from_ymd_opt(2025, 3, 21).expect("valid expiration")
}

fn assert_not_found(err: RepositoryError, ctx: &str) {
    assert!(
        matches!(err, RepositoryError::NotFound(_)),
        "{ctx}: expected NotFound, got {err:?}"
    );
}

fn assert_read_or_parse_error(err: RepositoryError, ctx: &str) {
    assert!(
        !matches!(err, RepositoryError::NotFound(_)),
        "{ctx}: corrupt file must not report NotFound, got {err:?}"
    );
    assert!(
        matches!(
            err,
            RepositoryError::Polars(_) | RepositoryError::Parse(_) | RepositoryError::Io(_)
        ),
        "{ctx}: expected Polars/Parse/Io error, got {err:?}"
    );
}

#[tokio::test]
async fn options_absent_file_returns_not_found() {
    let dir = tempfile::tempdir().expect("tempdir");
    let repo = FinqOptionsRepository::new(dir.path().to_path_buf());
    let date = session_date();
    let target = target_time();

    assert_not_found(
        repo.get_option_bars(SYMBOL, date).await.unwrap_err(),
        "get_option_bars",
    );
    assert_not_found(
        repo.get_option_minute_bars(SYMBOL, date).await.unwrap_err(),
        "get_option_minute_bars",
    );
    assert_not_found(
        repo.get_option_bars_at_time(SYMBOL, target)
            .await
            .unwrap_err(),
        "get_option_bars_at_time",
    );
    assert_not_found(
        repo.get_option_bars_at_time_within(SYMBOL, target, Duration::minutes(15))
            .await
            .unwrap_err(),
        "get_option_bars_at_time_within",
    );
    assert_not_found(
        repo.get_option_bars_at_or_after_time(SYMBOL, target, 30)
            .await
            .unwrap_err(),
        "get_option_bars_at_or_after_time",
    );
    assert_not_found(
        repo.get_available_expirations(SYMBOL, date)
            .await
            .unwrap_err(),
        "get_available_expirations",
    );
    assert_not_found(
        repo.get_available_strikes(SYMBOL, expiration(), date)
            .await
            .unwrap_err(),
        "get_available_strikes",
    );
}

#[tokio::test]
async fn options_corrupt_file_returns_read_or_parse_error_not_not_found() {
    let dir = tempfile::tempdir().expect("tempdir");
    let date = session_date();
    let target = target_time();

    std::fs::write(
        common::finq_flatfile_path(dir.path(), "options", "day_aggs", date, SYMBOL),
        b"not parquet",
    )
    .expect("write corrupt day_aggs");
    std::fs::write(
        common::finq_flatfile_path(dir.path(), "options", "minute_aggs", date, SYMBOL),
        b"not parquet",
    )
    .expect("write corrupt minute_aggs");

    let repo = FinqOptionsRepository::new(dir.path().to_path_buf());

    assert_read_or_parse_error(
        repo.get_option_bars(SYMBOL, date).await.unwrap_err(),
        "get_option_bars",
    );
    assert_read_or_parse_error(
        repo.get_option_minute_bars(SYMBOL, date).await.unwrap_err(),
        "get_option_minute_bars",
    );
    assert_read_or_parse_error(
        repo.get_option_bars_at_time(SYMBOL, target)
            .await
            .unwrap_err(),
        "get_option_bars_at_time",
    );
    assert_read_or_parse_error(
        repo.get_option_bars_at_time_within(SYMBOL, target, Duration::minutes(15))
            .await
            .unwrap_err(),
        "get_option_bars_at_time_within",
    );
    assert_read_or_parse_error(
        repo.get_option_bars_at_or_after_time(SYMBOL, target, 30)
            .await
            .unwrap_err(),
        "get_option_bars_at_or_after_time",
    );
    assert_read_or_parse_error(
        repo.get_available_expirations(SYMBOL, date)
            .await
            .unwrap_err(),
        "get_available_expirations",
    );
    assert_read_or_parse_error(
        repo.get_available_strikes(SYMBOL, expiration(), date)
            .await
            .unwrap_err(),
        "get_available_strikes",
    );
}

#[tokio::test]
async fn equity_absent_file_returns_not_found() {
    let dir = tempfile::tempdir().expect("tempdir");
    let repo = FinqEquityRepository::new(dir.path().to_path_buf());

    assert_not_found(
        repo.get_bars(SYMBOL, session_date()).await.unwrap_err(),
        "get_bars",
    );
    assert_not_found(
        repo.get_spot_price(SYMBOL, target_time())
            .await
            .unwrap_err(),
        "get_spot_price",
    );
}

#[tokio::test]
async fn equity_corrupt_file_returns_read_or_parse_error_not_not_found() {
    let dir = tempfile::tempdir().expect("tempdir");
    let date = session_date();
    std::fs::write(
        common::finq_flatfile_path(dir.path(), "stocks", "minute_aggs", date, SYMBOL),
        b"not parquet",
    )
    .expect("write corrupt stock minute_aggs");

    let repo = FinqEquityRepository::new(dir.path().to_path_buf());

    assert_read_or_parse_error(repo.get_bars(SYMBOL, date).await.unwrap_err(), "get_bars");
    assert_read_or_parse_error(
        repo.get_spot_price(SYMBOL, target_time())
            .await
            .unwrap_err(),
        "get_spot_price",
    );
    assert_read_or_parse_error(
        repo.get_daily_closes(SYMBOL, next_day(), 1)
            .await
            .unwrap_err(),
        "get_daily_closes",
    );
}
