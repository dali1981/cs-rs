use super::*;
use chrono::NaiveDate;

fn point(day: u32, equity: i64, daily_return: f64, drawdown_pct: f64) -> EquityCurvePoint {
    EquityCurvePoint {
        date: NaiveDate::from_ymd_opt(2025, 1, day).unwrap(),
        equity: Decimal::from(equity),
        bpr_used: Decimal::ZERO,
        bpr_utilization_pct: f64::from(day),
        open_positions: 0,
        daily_return: Some(daily_return),
        drawdown_pct,
    }
}

#[test]
fn sweep_point_reports_the_same_values_as_the_realized_metrics() {
    let curve = [
        point(2, 101_000, 0.01, 0.0),
        point(3, 99_000, -0.0198, 1.98),
        point(6, 103_000, 0.0404, 0.0),
    ];
    let (initial, last) = (Decimal::from(100_000), Decimal::from(103_000));
    let m = compute_realized_metrics(initial, last, &curve).unwrap();
    let p = summarize_response_point(
        &RiskTargetPolicy::FixedFractionalRisk {
            risk_pct_per_trade: 0.02,
            max_open_risk_pct: 0.1,
            max_bpr_utilization: 0.5,
            max_single_trade_bpr_pct: 0.1,
            max_contracts_per_trade: None,
        },
        initial,
        last,
        &curve,
        &[],
        CalendarSeriesMode::DailyMtm,
        0,
    )
    .unwrap();
    assert_eq!(m.total_return_pct, 3.0);
    assert_eq!(m.peak_bpr_util_pct, 6.0);
    assert_eq!(
        (p.total_return_pct, p.cagr, p.realized_ann_vol, p.ann_sharpe),
        (m.total_return_pct, m.cagr, m.ann_vol, m.ann_sharpe)
    );
    assert_eq!(
        (p.sortino, p.calmar, p.max_drawdown_pct, p.worst_day_pct),
        (m.sortino, m.calmar, m.max_drawdown_pct, m.worst_day_pct)
    );
    assert_eq!(
        (p.mean_bpr_util_pct, p.peak_bpr_util_pct),
        (m.mean_bpr_util_pct, m.peak_bpr_util_pct)
    );
}
