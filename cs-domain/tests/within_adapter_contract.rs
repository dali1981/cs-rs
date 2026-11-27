#![cfg(feature = "full")]

use chrono::{Duration, NaiveDate, TimeZone, Utc};
use cs_domain::datetime::TradingDate;
use cs_domain::infrastructure::{DemoOptionsRepository, FinqOptionsRepository};
use cs_domain::repositories::{OptionsDataRepository, RepositoryError};
use cs_domain::OptionBar;
use polars::prelude::*;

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
    let finq_path = finq_dir
        .path()
        .join("flatfiles/options/minute_aggs/2025/2025-03-03/NVDA.parquet");
    std::fs::create_dir_all(finq_path.parent().unwrap()).unwrap();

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
