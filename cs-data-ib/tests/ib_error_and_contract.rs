use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use cs_data_ib::{IbEquityRepository, IbOptionsRepository};
use cs_domain::repositories::{EquityDataRepository, OptionsDataRepository, RepositoryError};
use cs_domain::Strike;
use ib_data_collector::database::repository::Bar;
use ib_data_collector::database::{DatabaseRepository, ParquetDatabase};
use ib_data_collector::domain::{BarType, Contract, OptionType as IbOptionType};
use rust_decimal::Decimal;

const SYMBOL: &str = "AAPL";

fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn utc(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
}

fn make_bar(timestamp: DateTime<Utc>, close: f64) -> Bar {
    Bar {
        timestamp,
        open: close,
        high: close,
        low: close,
        close,
        volume: 10,
        wap: Some(close),
        bar_count: Some(1),
    }
}

fn make_contract(
    expiration: NaiveDate,
    strike: Decimal,
    option_type: IbOptionType,
    bar_type: BarType,
) -> Contract {
    Contract {
        symbol: SYMBOL.to_string(),
        expiration,
        strike,
        option_type,
        bar_type,
    }
}

fn assert_not_not_found(err: RepositoryError, ctx: &str) {
    assert!(
        matches!(err, RepositoryError::Storage(_)),
        "{ctx}: expected Storage error, got {err:?}"
    );
}

#[tokio::test]
async fn app08_ib_corrupt_metadata_returns_non_not_found() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("metadata.parquet"), b"not parquet").unwrap();
    let opts = IbOptionsRepository::new(dir.path()).unwrap();
    let target = utc(2025, 2, 25, 16, 0);
    let date = ymd(2025, 2, 25);
    let exp = ymd(2025, 3, 21);

    assert_not_not_found(
        opts.get_option_bars_at_time(SYMBOL, target)
            .await
            .unwrap_err(),
        "get_option_bars_at_time",
    );
    assert_not_not_found(
        opts.get_option_bars_at_time_within(SYMBOL, target, Duration::minutes(15))
            .await
            .unwrap_err(),
        "get_option_bars_at_time_within",
    );
    assert_not_not_found(
        opts.get_option_bars_at_or_after_time(SYMBOL, target, 15)
            .await
            .unwrap_err(),
        "get_option_bars_at_or_after_time",
    );
    assert_not_not_found(
        opts.get_available_expirations(SYMBOL, date)
            .await
            .unwrap_err(),
        "get_available_expirations",
    );
    assert_not_not_found(
        opts.get_available_strikes(SYMBOL, exp, date)
            .await
            .unwrap_err(),
        "get_available_strikes",
    );
}

#[tokio::test]
async fn app08_ib_corrupt_contract_bars_and_forward_loop_fail_loudly() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = ParquetDatabase::open(dir.path()).unwrap();
    let exp = ymd(2025, 3, 21);
    let target = utc(2025, 2, 25, 16, 0);
    let bid_c = make_contract(exp, Decimal::from(100), IbOptionType::Call, BarType::Bids);
    let ask_c = make_contract(exp, Decimal::from(100), IbOptionType::Call, BarType::Asks);
    db.store_bars(&bid_c, &[make_bar(target - Duration::minutes(2), 2.0)])
        .unwrap();
    db.store_bars(&ask_c, &[make_bar(target - Duration::minutes(2), 2.2)])
        .unwrap();

    // Corrupt bid parquet file after metadata was written
    std::fs::write(dir.path().join(SYMBOL).join(bid_c.file_path()), b"corrupt").unwrap();

    let opts = IbOptionsRepository::new(dir.path()).unwrap();
    assert_not_not_found(
        opts.get_option_bars_at_time(SYMBOL, target)
            .await
            .unwrap_err(),
        "get_option_bars_at_time",
    );
    assert_not_not_found(
        opts.get_option_bars_at_time_within(SYMBOL, target, Duration::minutes(15))
            .await
            .unwrap_err(),
        "get_option_bars_at_time_within",
    );
    assert_not_not_found(
        opts.get_option_bars_at_or_after_time(SYMBOL, target, 10)
            .await
            .unwrap_err(),
        "get_option_bars_at_or_after_time",
    );
}

#[tokio::test]
async fn app08_ib_corrupt_spot_and_invalid_open_path_fail_loudly() {
    // Non-directory file path passed to open() must return Io, not NotFound
    let file = tempfile::NamedTempFile::new().unwrap();
    let opt_err = IbOptionsRepository::new(file.path()).err().unwrap();
    assert!(
        matches!(opt_err, RepositoryError::Io(_)),
        "expected Io for non-directory options path, got {opt_err:?}"
    );
    let eq_err = IbEquityRepository::new(file.path()).err().unwrap();
    assert!(
        matches!(eq_err, RepositoryError::Io(_)),
        "expected Io for non-directory equity path, got {eq_err:?}"
    );

    // Corrupt spot.parquet
    let dir = tempfile::tempdir().unwrap();
    let sym_dir = dir.path().join(SYMBOL);
    std::fs::create_dir_all(&sym_dir).unwrap();
    std::fs::write(sym_dir.join("spot.parquet"), b"not parquet").unwrap();

    let eq = IbEquityRepository::new(dir.path()).unwrap();
    let date = ymd(2025, 2, 25);
    let target = utc(2025, 2, 25, 16, 0);
    assert_not_not_found(eq.get_bars(SYMBOL, date).await.unwrap_err(), "get_bars");
    assert_not_not_found(
        eq.get_spot_price(SYMBOL, target).await.unwrap_err(),
        "get_spot_price",
    );
    assert_not_not_found(
        eq.get_daily_closes(SYMBOL, ymd(2025, 2, 26), 1)
            .await
            .unwrap_err(),
        "get_daily_closes",
    );
}

#[tokio::test]
async fn app08_ib_unsupported_bar_methods_are_not_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let opts = IbOptionsRepository::new(dir.path()).unwrap();
    let date = ymd(2025, 2, 25);
    assert!(matches!(
        opts.get_option_bars(SYMBOL, date).await.unwrap_err(),
        RepositoryError::Unsupported(_)
    ));
    assert!(matches!(
        opts.get_option_minute_bars(SYMBOL, date).await.unwrap_err(),
        RepositoryError::Unsupported(_)
    ));
}

#[tokio::test]
async fn app16_and_contract_ib_options_and_equity_ports() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = ParquetDatabase::open(dir.path()).unwrap();
    let exp1 = ymd(2025, 3, 21);
    let exp2 = ymd(2025, 4, 18);
    // 2025-02-25 EST (UTC-5): 11:00 ET = 16:00Z, 09:30 ET = 14:30Z, 16:00 ET = 21:00Z
    let target = utc(2025, 2, 25, 16, 0);
    let closed = target - Duration::minutes(2);
    let stale = target - Duration::minutes(30);

    // Seed 20 option contracts in scrambled order
    for &exp in &[exp2, exp1] {
        for &opt in &[IbOptionType::Put, IbOptionType::Call] {
            for &strike in &[120, 95, 110, 100, 105] {
                let s = Decimal::from(strike);
                let bid_c = make_contract(exp, s, opt, BarType::Bids);
                let ask_c = make_contract(exp, s, opt, BarType::Asks);
                db.store_bars(&bid_c, &[make_bar(closed, 2.0)]).unwrap();
                db.store_bars(&ask_c, &[make_bar(closed, 2.2)]).unwrap();
            }
        }
    }
    // Add one stale contract (should be excluded by 15m default window)
    let stale_bid = make_contract(exp1, Decimal::from(150), IbOptionType::Call, BarType::Bids);
    let stale_ask = make_contract(exp1, Decimal::from(150), IbOptionType::Call, BarType::Asks);
    db.store_bars(&stale_bid, &[make_bar(stale, 1.0)]).unwrap();
    db.store_bars(&stale_ask, &[make_bar(stale, 1.2)]).unwrap();

    // Seed equity bars including pre-market, closed, still-open, session close, after-hours
    db.store_equity_bars(
        SYMBOL,
        &[
            make_bar(utc(2025, 2, 25, 13, 0), 98.0),   // pre-market
            make_bar(utc(2025, 2, 25, 15, 58), 100.0), // closed by 16:00Z
            make_bar(utc(2025, 2, 25, 16, 0), 101.0),  // still open at 16:00Z
            make_bar(utc(2025, 2, 25, 20, 59), 105.0), // regular close
            make_bar(utc(2025, 2, 25, 21, 0), 106.0),  // after-hours
        ],
    )
    .unwrap();

    let opts = IbOptionsRepository::new(dir.path()).unwrap();
    let eq = IbEquityRepository::new(dir.path()).unwrap();

    let chain = opts.get_option_bars_at_time(SYMBOL, target).await.unwrap();
    assert_eq!(chain.len(), 20, "stale 150C must be excluded");
    let keys: Vec<_> = chain
        .iter()
        .map(|b| (b.expiration, b.strike.to_bits(), b.option_type))
        .collect();
    let mut sorted = keys.clone();
    sorted.sort();
    assert_eq!(keys, sorted, "IB chain must be canonically sorted");

    let within = opts
        .get_option_bars_at_time_within(SYMBOL, target, Duration::minutes(60))
        .await
        .unwrap();
    assert_eq!(within.len(), 21, "60m window includes 150C");

    let (fwd, fwd_ts) = opts
        .get_option_bars_at_or_after_time(SYMBOL, target - Duration::minutes(5), 10)
        .await
        .unwrap();
    assert!(!fwd.is_empty());
    assert_eq!(fwd_ts, closed);

    assert_eq!(
        opts.get_available_expirations(SYMBOL, ymd(2025, 2, 25))
            .await
            .unwrap(),
        vec![exp1, exp2]
    );
    assert_eq!(
        opts.get_available_strikes(SYMBOL, exp1, ymd(2025, 2, 25))
            .await
            .unwrap(),
        vec![
            Strike::new(Decimal::from(95)).unwrap(),
            Strike::new(Decimal::from(100)).unwrap(),
            Strike::new(Decimal::from(105)).unwrap(),
            Strike::new(Decimal::from(110)).unwrap(),
            Strike::new(Decimal::from(120)).unwrap(),
            Strike::new(Decimal::from(150)).unwrap(),
        ]
    );
    assert!(matches!(
        opts.get_available_expirations("MISS", ymd(2025, 2, 25))
            .await,
        Err(RepositoryError::NotFound(_))
    ));
    assert!(matches!(
        opts.get_available_strikes("MISS", exp1, ymd(2025, 2, 25))
            .await,
        Err(RepositoryError::NotFound(_))
    ));

    // Equity contract
    let bars = eq.get_bars(SYMBOL, ymd(2025, 2, 25)).await.unwrap();
    assert_eq!(bars.len(), 3, "only regular session bars");
    let spot = eq.get_spot_price(SYMBOL, target).await.unwrap();
    assert_eq!(spot.value, Decimal::from(100));
    assert!(matches!(
        eq.get_spot_price(SYMBOL, utc(2025, 2, 25, 22, 0)).await,
        Err(RepositoryError::NotFound(_))
    ));
    let closes = eq
        .get_daily_closes(SYMBOL, ymd(2025, 2, 26), 1)
        .await
        .unwrap();
    assert_eq!(closes.len(), 1);
    assert_eq!(closes[0].close, 105.0);
}
