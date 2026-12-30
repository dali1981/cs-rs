mod common;

use chrono::{Duration, NaiveDate, TimeZone, Utc};
use cs_data::{DemoEquityRepository, DemoOptionsRepository};
use cs_data_finq::{FinqEquityRepository, FinqOptionsRepository};
use cs_domain::datetime::TradingDate;
use cs_domain::repositories::{
    available_expirations, available_strikes, EquityDataRepository, OptionBarRepository,
    OptionChainRepository, RepositoryError,
};
use cs_domain::{OptionBar, Strike};
use polars::prelude::*;
use rust_decimal::Decimal;

type CanonicalBar = (u64, NaiveDate, bool, Option<u64>, Option<i64>);

fn canonical(bars: Vec<OptionBar>) -> Vec<CanonicalBar> {
    let mut out: Vec<CanonicalBar> = bars
        .into_iter()
        .map(|b| {
            (
                b.strike.to_bits(),
                b.expiration,
                b.option_type.is_call(),
                b.close.map(f64::to_bits),
                b.timestamp.map(|ts| ts.timestamp_millis()),
            )
        })
        .collect();
    out.sort();
    out
}

#[tokio::test]
async fn finq_and_demo_agree_on_get_option_bars_at_time_within() {
    let target = Utc.with_ymd_and_hms(2025, 3, 3, 18, 0, 0).unwrap();
    let exp = NaiveDate::from_ymd_opt(2025, 4, 18).unwrap();
    let exp_days = TradingDate::from_naive_date(exp).to_polars_date();

    let bar = |strike: f64, opt_type: &'static str, mins_before: i64, close: Option<f64>| {
        let ts = (target - Duration::minutes(mins_before)).timestamp_millis();
        (strike, opt_type, close, ts)
    };

    // Covers:
    // - latest closed bar (100 C: t-6m vs t-2m -> t-2m)
    // - bar closing exactly at target vs still-open bar (105 C: t-1m closes at t, t closes at t+1m)
    // - null close skipped so older valid print stands (110 C)
    // - NaN close skipped so older valid print stands (115 C)
    // - 0.0 close skipped so older valid print stands (120 P)
    // - age window boundary (125 C at t-40m: excluded at 30m, included at 60m)
    let rows = vec![
        bar(100.0, "call", 6, Some(2.50)),
        bar(100.0, "call", 2, Some(2.75)),
        bar(105.0, "call", 1, Some(3.10)),
        bar(105.0, "call", 0, Some(3.20)),
        bar(110.0, "call", 5, Some(1.20)),
        bar(110.0, "call", 2, None),
        bar(115.0, "call", 5, Some(1.40)),
        bar(115.0, "call", 2, Some(f64::NAN)),
        bar(120.0, "put", 5, Some(1.60)),
        bar(120.0, "put", 2, Some(0.0)),
        bar(125.0, "call", 40, Some(4.00)),
    ];

    let n = rows.len();
    let strikes: Vec<f64> = rows.iter().map(|r| r.0).collect();
    let opt_types: Vec<&str> = rows.iter().map(|r| r.1).collect();
    let closes: Vec<Option<f64>> = rows.iter().map(|r| r.2).collect();
    let timestamps: Vec<i64> = rows.iter().map(|r| r.3).collect();

    let ts_series = Series::new("timestamp".into(), timestamps)
        .cast(&DataType::Datetime(
            TimeUnit::Milliseconds,
            Some("UTC".into()),
        ))
        .unwrap();
    let exp_series = Series::new("expiration".into(), vec![exp_days; n])
        .cast(&DataType::Date)
        .unwrap();

    let mut df = DataFrame::new(vec![
        Series::new("underlying".into(), vec!["NVDA"; n]),
        Series::new("strike".into(), strikes),
        exp_series,
        Series::new("option_type".into(), opt_types),
        Series::new("close".into(), closes),
        ts_series,
    ])
    .unwrap();

    let demo_dir = tempfile::tempdir().unwrap();
    let finq_dir = tempfile::tempdir().unwrap();

    let demo_path = demo_dir.path().join("nvda_options.parquet");
    let finq_path = common::finq_flatfile_path(
        finq_dir.path(),
        "options",
        "minute_aggs",
        target.date_naive(),
        "NVDA",
    );

    ParquetWriter::new(std::fs::File::create(&demo_path).unwrap())
        .finish(&mut df)
        .unwrap();
    ParquetWriter::new(std::fs::File::create(&finq_path).unwrap())
        .finish(&mut df)
        .unwrap();

    let demo = DemoOptionsRepository::from_dir(demo_dir.path()).unwrap();
    let finq = FinqOptionsRepository::new(finq_dir.path().to_path_buf());

    let demo_30 = canonical(
        demo.get_option_bars_at_time_within("NVDA", target, Duration::minutes(30))
            .await
            .unwrap(),
    );
    let finq_30 = canonical(
        finq.get_option_bars_at_time_within("NVDA", target, Duration::minutes(30))
            .await
            .unwrap(),
    );
    assert_eq!(demo_30, finq_30);
    assert_eq!(demo_30.len(), 5);
    assert_eq!(
        demo_30
            .iter()
            .map(|r| (f64::from_bits(r.0), r.3.map(f64::from_bits)))
            .collect::<Vec<_>>(),
        vec![
            (100.0, Some(2.75)),
            (105.0, Some(3.10)),
            (110.0, Some(1.20)),
            (115.0, Some(1.40)),
            (120.0, Some(1.60)),
        ]
    );

    let demo_60 = canonical(
        demo.get_option_bars_at_time_within("NVDA", target, Duration::minutes(60))
            .await
            .unwrap(),
    );
    let finq_60 = canonical(
        finq.get_option_bars_at_time_within("NVDA", target, Duration::minutes(60))
            .await
            .unwrap(),
    );
    assert_eq!(demo_60, finq_60);
    assert_eq!(demo_60.len(), 6);

    let early = target - Duration::hours(2);
    assert!(matches!(
        demo.get_option_bars_at_time_within("NVDA", early, Duration::minutes(5))
            .await,
        Err(RepositoryError::NotFound(_))
    ));
    assert!(matches!(
        finq.get_option_bars_at_time_within("NVDA", early, Duration::minutes(5))
            .await,
        Err(RepositoryError::NotFound(_))
    ));
}

#[tokio::test]
async fn app16_finq_and_demo_within_raw_order_matches_canonical_sort() {
    let target = Utc.with_ymd_and_hms(2025, 3, 3, 18, 0, 0).unwrap();
    let exp1 = NaiveDate::from_ymd_opt(2025, 4, 18).unwrap();
    let exp2 = NaiveDate::from_ymd_opt(2025, 5, 16).unwrap();
    let d1 = TradingDate::from_naive_date(exp1).to_polars_date();
    let d2 = TradingDate::from_naive_date(exp2).to_polars_date();
    let ts_ms = (target - Duration::minutes(2)).timestamp_millis();

    let mut strikes = Vec::new();
    let mut exps = Vec::new();
    let mut opt_types = Vec::new();
    for &exp in &[d2, d1] {
        for &opt in &["put", "call"] {
            for &strike in &[120.0_f64, 95.0, 110.0, 100.0, 105.0] {
                strikes.push(strike);
                exps.push(exp);
                opt_types.push(opt);
            }
        }
    }
    let n = strikes.len();
    let mut df = DataFrame::new(vec![
        Series::new("underlying".into(), vec!["NVDA"; n]),
        Series::new("strike".into(), strikes),
        Series::new("expiration".into(), exps)
            .cast(&DataType::Date)
            .unwrap(),
        Series::new("option_type".into(), opt_types),
        Series::new("close".into(), vec![2.5_f64; n]),
        Series::new("timestamp".into(), vec![ts_ms; n])
            .cast(&DataType::Datetime(
                TimeUnit::Milliseconds,
                Some("UTC".into()),
            ))
            .unwrap(),
    ])
    .unwrap();

    let demo_dir = tempfile::tempdir().unwrap();
    let finq_dir = tempfile::tempdir().unwrap();
    ParquetWriter::new(
        std::fs::File::create(demo_dir.path().join("nvda_options.parquet")).unwrap(),
    )
    .finish(&mut df)
    .unwrap();
    ParquetWriter::new(
        std::fs::File::create(common::finq_flatfile_path(
            finq_dir.path(),
            "options",
            "minute_aggs",
            target.date_naive(),
            "NVDA",
        ))
        .unwrap(),
    )
    .finish(&mut df)
    .unwrap();

    let demo = DemoOptionsRepository::from_dir(demo_dir.path()).unwrap();
    let finq = FinqOptionsRepository::new(finq_dir.path().to_path_buf());
    let raw_key = |bars: &[OptionBar]| {
        bars.iter()
            .map(|b| (b.expiration, b.strike.to_bits(), !b.option_type.is_call()))
            .collect::<Vec<_>>()
    };
    let demo_raw = raw_key(
        &demo
            .get_option_bars_at_time_within("NVDA", target, Duration::minutes(30))
            .await
            .unwrap(),
    );
    let finq_raw = raw_key(
        &finq
            .get_option_bars_at_time_within("NVDA", target, Duration::minutes(30))
            .await
            .unwrap(),
    );
    let mut expected = demo_raw.clone();
    expected.sort();
    assert_eq!(demo_raw.len(), 20);
    assert_eq!(demo_raw, expected, "demo raw order must be sorted");
    assert_eq!(finq_raw, expected, "finq raw order must be sorted");
}

fn write_option_fixture(
    demo_dir: &std::path::Path,
    finq_dir: &std::path::Path,
    date: NaiveDate,
    df: &mut DataFrame,
) {
    let demo_path = demo_dir.join("nvda_options.parquet");
    let finq_day = common::finq_flatfile_path(finq_dir, "options", "day_aggs", date, "NVDA");
    let finq_min = common::finq_flatfile_path(finq_dir, "options", "minute_aggs", date, "NVDA");
    for p in [&demo_path, &finq_day, &finq_min] {
        ParquetWriter::new(std::fs::File::create(p).unwrap())
            .finish(&mut df.clone())
            .unwrap();
    }
}

fn write_equity_fixture(
    demo_dir: &std::path::Path,
    finq_dir: &std::path::Path,
    date: NaiveDate,
    df: &mut DataFrame,
) {
    let demo_path = demo_dir.join("nvda_equity.parquet");
    let finq_path = common::finq_flatfile_path(finq_dir, "stocks", "minute_aggs", date, "NVDA");
    for p in [&demo_path, &finq_path] {
        ParquetWriter::new(std::fs::File::create(p).unwrap())
            .finish(&mut df.clone())
            .unwrap();
    }
}

fn exact_bars(bars: &[OptionBar]) -> Vec<(u64, NaiveDate, bool, Option<u64>, Option<i64>)> {
    bars.iter()
        .map(|b| {
            (
                b.strike.to_bits(),
                b.expiration,
                b.option_type.is_call(),
                b.close.map(f64::to_bits),
                b.timestamp.map(|ts| ts.timestamp_millis()),
            )
        })
        .collect()
}

/// Full-port contract suite for the chain and bar ports, plus the listing helpers, between Finq and Demo.
#[tokio::test]
async fn app07_finq_and_demo_agree_on_all_options_port_methods() {
    // 2025-02-25 is EST (UTC-5): 11:00 ET = 16:00Z
    let date = NaiveDate::from_ymd_opt(2025, 2, 25).unwrap();
    let target = Utc.with_ymd_and_hms(2025, 2, 25, 16, 0, 0).unwrap();
    let exp_past = TradingDate::from_naive_date(date).to_polars_date();
    let exp1 = TradingDate::from_naive_date(NaiveDate::from_ymd_opt(2025, 3, 21).unwrap())
        .to_polars_date();
    let exp2 = TradingDate::from_naive_date(NaiveDate::from_ymd_opt(2025, 4, 18).unwrap())
        .to_polars_date();

    let bar = |strike: f64, exp: i32, opt: &'static str, mins_offset: i64, close: Option<f64>| {
        let ts = (target + Duration::minutes(mins_offset)).timestamp_millis();
        (strike, exp, opt, close, ts)
    };

    let rows = vec![
        // 100 C: closed at t-2 (valid), still-open at t (excluded from at_time)
        bar(100.0, exp1, "call", -6, Some(2.40)),
        bar(100.0, exp1, "call", -2, Some(2.75)),
        bar(100.0, exp1, "call", 0, Some(3.10)),
        // 105 P: latest closed bar inside 15m window has null close (legacy as-of keeps None)
        bar(105.0, exp1, "put", -6, Some(1.20)),
        bar(105.0, exp1, "put", -2, None),
        // 110 C: stale bar (closed t-29, 29 min old > 15m default)
        bar(110.0, exp2, "call", -30, Some(4.50)),
        // Expiring today (excluded by available_expirations)
        bar(95.0, exp_past, "put", -2, Some(0.50)),
    ];

    let n = rows.len();
    let mut df = DataFrame::new(vec![
        Series::new("underlying".into(), vec!["NVDA"; n]),
        Series::new(
            "strike".into(),
            rows.iter().map(|r| r.0).collect::<Vec<_>>(),
        ),
        Series::new(
            "expiration".into(),
            rows.iter().map(|r| r.1).collect::<Vec<_>>(),
        )
        .cast(&DataType::Date)
        .unwrap(),
        Series::new(
            "option_type".into(),
            rows.iter().map(|r| r.2).collect::<Vec<_>>(),
        ),
        Series::new("close".into(), rows.iter().map(|r| r.3).collect::<Vec<_>>()),
        Series::new(
            "timestamp".into(),
            rows.iter().map(|r| r.4).collect::<Vec<_>>(),
        )
        .cast(&DataType::Datetime(
            TimeUnit::Milliseconds,
            Some("UTC".into()),
        ))
        .unwrap(),
    ])
    .unwrap();

    let demo_dir = tempfile::tempdir().unwrap();
    let finq_dir = tempfile::tempdir().unwrap();
    write_option_fixture(demo_dir.path(), finq_dir.path(), date, &mut df);

    let demo = DemoOptionsRepository::from_dir(demo_dir.path()).unwrap();
    let finq = FinqOptionsRepository::new(finq_dir.path().to_path_buf());

    // 1. get_option_bars
    assert_eq!(
        exact_bars(&demo.get_option_bars("NVDA", date).await.unwrap()),
        exact_bars(&finq.get_option_bars("NVDA", date).await.unwrap()),
        "get_option_bars parity"
    );
    assert!(matches!(
        demo.get_option_bars("MISS", date).await,
        Err(RepositoryError::NotFound(_))
    ));
    assert!(matches!(
        finq.get_option_bars("MISS", date).await,
        Err(RepositoryError::NotFound(_))
    ));

    // 2. get_option_minute_bars
    assert_eq!(
        exact_bars(&demo.get_option_minute_bars("NVDA", date).await.unwrap()),
        exact_bars(&finq.get_option_minute_bars("NVDA", date).await.unwrap()),
        "get_option_minute_bars parity"
    );

    // 3. get_option_bars_at_time (15m default age excludes 110 C at t-30m; raw order matches)
    let demo_at = demo.get_option_bars_at_time("NVDA", target).await.unwrap();
    let finq_at = finq.get_option_bars_at_time("NVDA", target).await.unwrap();
    assert_eq!(
        exact_bars(&demo_at),
        exact_bars(&finq_at),
        "get_option_bars_at_time must match finq (15m age bound, legacy null close, raw order)"
    );
    assert_eq!(demo_at.len(), 3, "110 C stale bar must be excluded");

    // 4. get_option_bars_at_time_within
    let demo_w = demo
        .get_option_bars_at_time_within("NVDA", target, Duration::minutes(15))
        .await
        .unwrap();
    let finq_w = finq
        .get_option_bars_at_time_within("NVDA", target, Duration::minutes(15))
        .await
        .unwrap();
    assert_eq!(exact_bars(&demo_w), exact_bars(&finq_w));

    // 5. get_option_bars_at_or_after_time: backward hit matches
    let (demo_bk, demo_bk_ts) = demo
        .get_option_bars_at_or_after_time("NVDA", target, 10)
        .await
        .unwrap();
    let (finq_bk, finq_bk_ts) = finq
        .get_option_bars_at_or_after_time("NVDA", target, 10)
        .await
        .unwrap();
    assert_eq!(exact_bars(&demo_bk), exact_bars(&finq_bk));
    assert_eq!(demo_bk_ts, finq_bk_ts);

    // 5b. Forward fall-through when only bar is still open at ts == target_fwd (t-1m closed, t open)
    let target_fwd = target;
    let mut fwd_df = DataFrame::new(vec![
        Series::new("underlying".into(), vec!["NVDA"]),
        Series::new("strike".into(), vec![100.0_f64]),
        Series::new("expiration".into(), vec![exp1])
            .cast(&DataType::Date)
            .unwrap(),
        Series::new("option_type".into(), vec!["call"]),
        Series::new("close".into(), vec![3.10_f64]),
        Series::new("timestamp".into(), vec![target_fwd.timestamp_millis()])
            .cast(&DataType::Datetime(
                TimeUnit::Milliseconds,
                Some("UTC".into()),
            ))
            .unwrap(),
    ])
    .unwrap();
    let demo_fwd_dir = tempfile::tempdir().unwrap();
    let finq_fwd_dir = tempfile::tempdir().unwrap();
    write_option_fixture(demo_fwd_dir.path(), finq_fwd_dir.path(), date, &mut fwd_df);
    let demo_fwd_repo = DemoOptionsRepository::from_dir(demo_fwd_dir.path()).unwrap();
    let finq_fwd_repo = FinqOptionsRepository::new(finq_fwd_dir.path().to_path_buf());
    let (demo_fw, demo_fw_ts) = demo_fwd_repo
        .get_option_bars_at_or_after_time("NVDA", target_fwd, 10)
        .await
        .expect("demo forward fill must find bar stamped at target (ts > target - 1m)");
    let (finq_fw, finq_fw_ts) = finq_fwd_repo
        .get_option_bars_at_or_after_time("NVDA", target_fwd, 10)
        .await
        .unwrap();
    assert_eq!(exact_bars(&demo_fw), exact_bars(&finq_fw));
    assert_eq!(demo_fw_ts, finq_fw_ts);

    // 5c. Respects max_forward_minutes upper bound
    let early = target_fwd - Duration::minutes(20);
    assert!(matches!(
        demo_fwd_repo
            .get_option_bars_at_or_after_time("NVDA", early, 5)
            .await,
        Err(RepositoryError::NotFound(_))
    ));
    assert!(matches!(
        finq_fwd_repo
            .get_option_bars_at_or_after_time("NVDA", early, 5)
            .await,
        Err(RepositoryError::NotFound(_))
    ));

    // 6. available_expirations over each adapter's day bars
    let demo_day = demo.get_option_bars("NVDA", date).await.unwrap();
    let finq_day = finq.get_option_bars("NVDA", date).await.unwrap();
    assert_eq!(
        available_expirations(&demo_day, date),
        available_expirations(&finq_day, date)
    );
    assert_eq!(
        available_expirations(&demo_day, date),
        vec![
            NaiveDate::from_ymd_opt(2025, 3, 21).unwrap(),
            NaiveDate::from_ymd_opt(2025, 4, 18).unwrap(),
        ]
    );

    // 7. available_strikes
    let e1 = NaiveDate::from_ymd_opt(2025, 3, 21).unwrap();
    assert_eq!(
        available_strikes(&demo_day, e1),
        available_strikes(&finq_day, e1)
    );
    assert_eq!(
        available_strikes(&demo_day, e1),
        vec![
            Strike::new(Decimal::from(100)).unwrap(),
            Strike::new(Decimal::from(105)).unwrap(),
        ]
    );
}

/// Full-port contract suite covering all 3 `EquityDataRepository` methods between Finq and Demo.
#[tokio::test]
async fn app07_finq_and_demo_agree_on_all_equity_port_methods() {
    // 2025-02-25 is EST (UTC-5): 09:30 ET = 14:30Z, 16:00 ET = 21:00Z
    let date = NaiveDate::from_ymd_opt(2025, 2, 25).unwrap();
    let at = |h, m| Utc.with_ymd_and_hms(2025, 2, 25, h, m, 0).unwrap();
    let rows = vec![
        (at(13, 0), 98.0_f64), // 08:00 ET pre-market (excluded)
        (at(14, 34), 100.0),   // 09:34 ET (closes 09:35)
        (at(14, 35), 101.0),   // 09:35 ET (still open at 09:35, closes 09:36)
        (at(20, 59), 105.0),   // 15:59 ET (regular session close bar)
        (at(21, 0), 106.0),    // 16:00 ET after-hours (excluded)
        (at(22, 30), 107.0),   // 17:30 ET after-hours (excluded)
    ];

    let mut df = DataFrame::new(vec![
        Series::new("ticker".into(), vec!["NVDA"; rows.len()]),
        Series::new("close".into(), rows.iter().map(|r| r.1).collect::<Vec<_>>()),
        Series::new(
            "timestamp".into(),
            rows.iter()
                .map(|r| r.0.timestamp_millis())
                .collect::<Vec<_>>(),
        )
        .cast(&DataType::Datetime(
            TimeUnit::Milliseconds,
            Some("UTC".into()),
        ))
        .unwrap(),
    ])
    .unwrap();

    let demo_dir = tempfile::tempdir().unwrap();
    let finq_dir = tempfile::tempdir().unwrap();
    write_equity_fixture(demo_dir.path(), finq_dir.path(), date, &mut df);

    let demo = DemoEquityRepository::from_dir(demo_dir.path()).unwrap();
    let finq = FinqEquityRepository::new(finq_dir.path().to_path_buf());

    // 1. get_bars: regular session only
    let demo_bars = demo.get_bars("NVDA", date).await.unwrap();
    let finq_bars = finq.get_bars("NVDA", date).await.unwrap();
    assert_eq!(
        demo_bars.len(),
        3,
        "demo get_bars must filter extended hours"
    );
    assert_eq!(demo_bars.len(), finq_bars.len());
    for (d, f) in demo_bars.iter().zip(finq_bars.iter()) {
        assert_eq!(d.timestamp, f.timestamp);
        assert_eq!(d.close.to_bits(), f.close.to_bits());
    }

    // 2. get_spot_price: closed-bar rule (09:35 ET gets 09:34 bar, not still-open 09:35 bar)
    let demo_spot = demo.get_spot_price("NVDA", at(14, 35)).await.unwrap();
    let finq_spot = finq.get_spot_price("NVDA", at(14, 35)).await.unwrap();
    assert_eq!(demo_spot.value, finq_spot.value);
    assert_eq!(demo_spot.timestamp, finq_spot.timestamp);
    assert_eq!(demo_spot.value, Decimal::from(100));

    // 2b. Rejects after-hours and stale targets identically
    assert!(matches!(
        demo.get_spot_price("NVDA", at(22, 30)).await,
        Err(RepositoryError::NotFound(_))
    ));
    assert!(matches!(
        finq.get_spot_price("NVDA", at(22, 30)).await,
        Err(RepositoryError::NotFound(_))
    ));
    assert!(matches!(
        demo.get_spot_price("NVDA", at(17, 0)).await,
        Err(RepositoryError::NotFound(_))
    ));
    assert!(matches!(
        finq.get_spot_price("NVDA", at(17, 0)).await,
        Err(RepositoryError::NotFound(_))
    ));

    // 3. get_daily_closes: returns regular-session close (15:59 ET = 105.0)
    let next_day = NaiveDate::from_ymd_opt(2025, 2, 26).unwrap();
    let demo_closes = demo.get_daily_closes("NVDA", next_day, 1).await.unwrap();
    let finq_closes = finq.get_daily_closes("NVDA", next_day, 1).await.unwrap();
    assert_eq!(demo_closes.len(), 1);
    assert_eq!(demo_closes.len(), finq_closes.len());
    assert_eq!(demo_closes[0].timestamp, finq_closes[0].timestamp);
    assert_eq!(demo_closes[0].close, 105.0);
}
