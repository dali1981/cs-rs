//! Daily mark-to-market option snapshot collection with exact P&L conservation.

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use cs_domain::datetime::EASTERN;
use cs_domain::{
    BprTimeline, CalendarSpreadResult, CalendarStraddleResult, CompositeTrade, DailyMarkSnapshot,
    EquityDataRepository, HedgePosition, IronButterflyResult, OptionsDataRepository,
    StraddleResult, StructuredTradeResult, TradingCalendar,
};
use cs_pricing::composite_pricer::CompositePricing;
use cs_pricing::iv_surface_builder::build_iv_surface_minute_aligned;
use cs_pricing::TradePricer;
use rust_decimal::Decimal;

/// Accessor trait for attaching daily mark-to-market snapshots to trade results.
pub trait HasDailyMarks {
    fn supports_daily_marks(&self) -> bool {
        false
    }
    fn daily_marks(&self) -> Option<&[DailyMarkSnapshot]> {
        None
    }
    fn set_daily_marks(&mut self, _marks: Option<Vec<DailyMarkSnapshot>>) {}
}

impl HasDailyMarks for CalendarSpreadResult {}
impl HasDailyMarks for IronButterflyResult {}
impl HasDailyMarks for StraddleResult {}
impl HasDailyMarks for CalendarStraddleResult {}

impl HasDailyMarks for StructuredTradeResult {
    fn supports_daily_marks(&self) -> bool {
        true
    }

    fn daily_marks(&self) -> Option<&[DailyMarkSnapshot]> {
        self.daily_marks.as_deref()
    }

    fn set_daily_marks(&mut self, marks: Option<Vec<DailyMarkSnapshot>>) {
        self.daily_marks = marks;
    }
}

/// Inputs required to construct a conserved daily mark-to-market path for one 1-contract trade.
#[derive(Debug, Clone, Copy)]
pub struct DailyMarksInput<'a> {
    pub symbol: &'a str,
    pub entry_time: DateTime<Utc>,
    pub exit_time: DateTime<Utc>,
    pub entry_spot: f64,
    pub exit_spot: f64,
    /// Signed entry cost scaled by contract multiplier (`> 0` debit, `< 0` credit).
    pub entry_net_cost: Decimal,
    /// Signed exit close value scaled by contract multiplier.
    pub exit_net_cost: Decimal,
    /// Total option round-trip trading costs (positive cost subtracted from P&L).
    pub trading_costs: Decimal,
    pub hedge_position: Option<&'a HedgePosition>,
    pub bpr_timeline: Option<&'a BprTimeline>,
    pub contract_multiplier: i32,
    pub close_hour: u32,
    pub close_minute: u32,
}

/// Collected daily MTM snapshots and any skipped intermediate dates lacking market data.
#[derive(Debug, Clone, PartialEq)]
pub struct DailyMarksOutput {
    pub snapshots: Vec<DailyMarkSnapshot>,
    pub missing_dates: Vec<(NaiveDate, String)>,
}

fn hedge_gross_cum_pnl_at(
    pos: Option<&HedgePosition>,
    ts: DateTime<Utc>,
    spot: f64,
) -> Result<Decimal, String> {
    let Some(hedge_pos) = pos else {
        return Ok(Decimal::ZERO);
    };
    if !spot.is_finite() || spot <= 0.0 {
        return Err(format!("non-finite or non-positive spot ({spot}) at {ts}"));
    }
    let mut total = Decimal::ZERO;
    for h in &hedge_pos.hedges {
        if h.timestamp > ts {
            continue;
        }
        if !h.spot_price.is_finite() {
            return Err(format!("non-finite hedge action spot ({})", h.spot_price));
        }
        let leg_pnl = Decimal::try_from(h.shares as f64 * (spot - h.spot_price))
            .map_err(|e| format!("hedge MTM P&L out of Decimal range: {e}"))?;
        total += leg_pnl;
    }
    Ok(total)
}

fn bpr_at_date(timeline: Option<&BprTimeline>, date: NaiveDate) -> Option<Decimal> {
    let tl = timeline?;
    let mut best: Option<(DateTime<Utc>, Decimal)> = None;
    for snap in &tl.snapshots {
        if snap.ts.with_timezone(&EASTERN).date_naive() <= date {
            match best {
                Some((best_ts, _)) if snap.ts < best_ts => {}
                _ => best = Some((snap.ts, snap.total_initial())),
            }
        }
    }
    best.map(|(_, val)| val)
}

/// Collect exact daily close mark-to-market snapshots for a single 1-contract trade.
///
/// Conservation invariant:
/// - `entry_date` baseline uses `entry_net_cost` and `entry_spot`.
/// - Strictly intermediate trading days (`entry_date < date < exit_date`) are repriced at
///   `TradingCalendar::trade_time(date, close_et)`. If spot, chain, or option pricing is missing
///   on an intermediate day, that day is **skipped** (never fabricated) and recorded in
///   `missing_dates`; the multi-day delta is booked on the next observed date.
/// - `exit_date` uses exact `exit_net_cost`, `exit_spot`, `hedge_position.try_calculate_pnl(exit_spot)`,
///   and subtracts `trading_costs + hedge_total_cost` (round-trip transaction costs are booked on
///   `exit_date`), guaranteeing:
///   - `sum(s.daily_mtm_pnl) == (exit_net_cost - entry_net_cost) - trading_costs + hedge_pnl - hedge_total_cost`
///   - `sum(s.option_daily_mtm_pnl) == (exit_net_cost - entry_net_cost) - trading_costs`
pub async fn collect_daily_marks<T, Pr>(
    trade: &T,
    pricer: &Pr,
    options_repo: &dyn OptionsDataRepository,
    equity_repo: &dyn EquityDataRepository,
    input: DailyMarksInput<'_>,
) -> Result<DailyMarksOutput, String>
where
    T: CompositeTrade + Send + Sync,
    Pr: TradePricer<Trade = T, Pricing = CompositePricing>,
{
    if input.exit_time < input.entry_time {
        return Err(format!(
            "{}: exit_time ({}) < entry_time ({})",
            input.symbol, input.exit_time, input.entry_time
        ));
    }
    if !input.entry_spot.is_finite() || input.entry_spot <= 0.0 {
        return Err(format!(
            "{}: entry_spot must be finite and > 0, got {}",
            input.symbol, input.entry_spot
        ));
    }
    if !input.exit_spot.is_finite() || input.exit_spot <= 0.0 {
        return Err(format!(
            "{}: exit_spot must be finite and > 0, got {}",
            input.symbol, input.exit_spot
        ));
    }
    if input.contract_multiplier <= 0 {
        return Err(format!(
            "{}: contract_multiplier must be > 0, got {}",
            input.symbol, input.contract_multiplier
        ));
    }
    let close_et =
        NaiveTime::from_hms_opt(input.close_hour, input.close_minute, 0).ok_or_else(|| {
            format!(
                "{}: invalid close time {:02}:{:02} ET",
                input.symbol, input.close_hour, input.close_minute
            )
        })?;

    let entry_date = input.entry_time.with_timezone(&EASTERN).date_naive();
    let exit_date = input.exit_time.with_timezone(&EASTERN).date_naive();
    let mult = Decimal::from(input.contract_multiplier);
    let hedge_exit_gross = match input.hedge_position {
        Some(pos) => pos.try_calculate_pnl(input.exit_spot)?,
        None => Decimal::ZERO,
    };
    let hedge_total_cost = input
        .hedge_position
        .map(|pos| pos.total_cost)
        .unwrap_or(Decimal::ZERO);
    let option_exit_pnl = (input.exit_net_cost - input.entry_net_cost) - input.trading_costs;
    let total_exit_pnl = option_exit_pnl + hedge_exit_gross - hedge_total_cost;

    let mut snapshots = Vec::new();
    let mut missing_dates = Vec::new();

    if entry_date == exit_date {
        let snap = DailyMarkSnapshot {
            date: exit_date,
            spot: input.exit_spot,
            option_mark_value: input.exit_net_cost,
            hedge_cum_pnl: hedge_exit_gross,
            daily_mtm_pnl: total_exit_pnl,
            option_daily_mtm_pnl: Some(option_exit_pnl),
            bpr_required: bpr_at_date(input.bpr_timeline, exit_date),
        };
        snap.validate()?;
        snapshots.push(snap);
        return Ok(DailyMarksOutput {
            snapshots,
            missing_dates,
        });
    }

    // 1. Exact entry baseline on entry_date.
    let entry_hedge_gross =
        hedge_gross_cum_pnl_at(input.hedge_position, input.entry_time, input.entry_spot)?;
    let mut prev_cum_pnl = entry_hedge_gross;
    let mut prev_opt_cum_pnl = Decimal::ZERO;
    let entry_snap = DailyMarkSnapshot {
        date: entry_date,
        spot: input.entry_spot,
        option_mark_value: input.entry_net_cost,
        hedge_cum_pnl: entry_hedge_gross,
        daily_mtm_pnl: entry_hedge_gross,
        option_daily_mtm_pnl: Some(Decimal::ZERO),
        bpr_required: bpr_at_date(input.bpr_timeline, entry_date),
    };
    entry_snap.validate()?;
    snapshots.push(entry_snap);

    // 2. Intermediate trading days strictly between entry_date and exit_date.
    for date in TradingCalendar::trading_days_between(entry_date, exit_date) {
        if date == entry_date || date == exit_date {
            continue;
        }
        let close_ts = TradingCalendar::trade_time(date, close_et);
        let spot = match equity_repo.get_spot_price(input.symbol, close_ts).await {
            Ok(s) => s.to_f64(),
            Err(e) => {
                let reason = format!("spot fetch failed at {close_ts}: {e}");
                tracing::warn!(symbol = %input.symbol, %date, %reason, "Skipping daily MTM mark");
                missing_dates.push((date, reason));
                continue;
            }
        };
        if !spot.is_finite() || spot <= 0.0 {
            let reason = format!("invalid spot ({spot}) at {close_ts}");
            tracing::warn!(symbol = %input.symbol, %date, %reason, "Skipping daily MTM mark");
            missing_dates.push((date, reason));
            continue;
        }

        let chain = match options_repo
            .get_option_bars_at_time(input.symbol, close_ts)
            .await
        {
            Ok(c) => c,
            Err(e) => {
                let reason = format!("option bars fetch failed at {close_ts}: {e}");
                tracing::warn!(symbol = %input.symbol, %date, %reason, "Skipping daily MTM mark");
                missing_dates.push((date, reason));
                continue;
            }
        };

        let surface = match build_iv_surface_minute_aligned(&chain, equity_repo, input.symbol).await
        {
            Ok(surface) => surface,
            Err(e) => {
                let reason = format!("surface spot fetch failed at {close_ts}: {e}");
                tracing::warn!(symbol = %input.symbol, %date, %reason, "Skipping daily MTM mark");
                missing_dates.push((date, reason));
                continue;
            }
        };
        let pricing = match pricer.price_with_surface(
            trade,
            &chain,
            spot,
            close_ts,
            surface.as_ref(),
        ) {
            Ok(p) => p,
            Err(e) => {
                let reason = format!("option pricing failed at {close_ts}: {e}");
                tracing::warn!(symbol = %input.symbol, %date, %reason, "Skipping daily MTM mark");
                missing_dates.push((date, reason));
                continue;
            }
        };

        let hedge_gross = hedge_gross_cum_pnl_at(input.hedge_position, close_ts, spot)?;
        let option_mark_value = pricing.net_cost * mult;
        let opt_cum_pnl = option_mark_value - input.entry_net_cost;
        let opt_daily_mtm = opt_cum_pnl - prev_opt_cum_pnl;
        prev_opt_cum_pnl = opt_cum_pnl;
        let cum_pnl = opt_cum_pnl + hedge_gross;
        let daily_mtm_pnl = cum_pnl - prev_cum_pnl;
        prev_cum_pnl = cum_pnl;

        let snap = DailyMarkSnapshot {
            date,
            spot,
            option_mark_value,
            hedge_cum_pnl: hedge_gross,
            daily_mtm_pnl,
            option_daily_mtm_pnl: Some(opt_daily_mtm),
            bpr_required: bpr_at_date(input.bpr_timeline, date),
        };
        snap.validate()?;
        snapshots.push(snap);
    }

    // 3. Exact exit mark reconciling to total_exit_pnl without end-of-day drift.
    let exit_daily_mtm = total_exit_pnl - prev_cum_pnl;
    let exit_opt_daily_mtm = option_exit_pnl - prev_opt_cum_pnl;
    let exit_snap = DailyMarkSnapshot {
        date: exit_date,
        spot: input.exit_spot,
        option_mark_value: input.exit_net_cost,
        hedge_cum_pnl: hedge_exit_gross,
        daily_mtm_pnl: exit_daily_mtm,
        option_daily_mtm_pnl: Some(exit_opt_daily_mtm),
        bpr_required: bpr_at_date(input.bpr_timeline, exit_date),
    };
    exit_snap.validate()?;
    snapshots.push(exit_snap);

    Ok(DailyMarksOutput {
        snapshots,
        missing_dates,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use chrono::TimeZone;
    use cs_domain::{
        BprSnapshot, CallPut, EquityBar, FillPolicy, HedgeAction, LegPosition, OptionBar,
        OptionLeg, RepositoryError, SpotPrice, Strike,
    };
    use cs_pricing::{LegPricing, PricingError};
    use rust_decimal::prelude::ToPrimitive;
    use std::collections::BTreeMap;

    #[derive(Clone)]
    struct MockTrade {
        legs: Vec<(OptionLeg, LegPosition)>,
    }

    impl CompositeTrade for MockTrade {
        fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
            self.legs.iter().map(|(l, p)| (l, *p)).collect()
        }
    }

    struct StubPricer {
        marks_by_date: BTreeMap<NaiveDate, Decimal>,
    }

    impl TradePricer for StubPricer {
        type Trade = MockTrade;
        type Pricing = CompositePricing;

        fn fill_policy(&self) -> FillPolicy {
            FillPolicy::FixedWindow
        }

        fn price_with_surface(
            &self,
            trade: &Self::Trade,
            _chain: &[OptionBar],
            _spot: f64,
            timestamp: DateTime<Utc>,
            _iv_surface: Option<&cs_analytics::IVSurface>,
        ) -> Result<Self::Pricing, PricingError> {
            let date = timestamp.date_naive();
            let px =
                self.marks_by_date
                    .get(&date)
                    .copied()
                    .ok_or_else(|| PricingError::NoData {
                        symbol: "TEST".to_string(),
                        date: date.to_string(),
                    })?;
            let exp = trade.legs[0].0.expiration;
            Ok(CompositePricing::from_legs(vec![(
                LegPricing {
                    price: px,
                    iv: Some(0.30),
                    greeks: None,
                    expiration: exp,
                    source: cs_domain::PriceSource::Print,
                    conditions: Vec::new(),
                },
                trade.legs[0].1,
            )]))
        }
    }

    struct StubRepo {
        spots: BTreeMap<NaiveDate, f64>,
        bars_present: Vec<NaiveDate>,
    }

    #[async_trait]
    impl EquityDataRepository for StubRepo {
        async fn get_spot_price(
            &self,
            _symbol: &str,
            ts: DateTime<Utc>,
        ) -> Result<SpotPrice, RepositoryError> {
            let d = ts.date_naive();
            let s = self
                .spots
                .get(&d)
                .copied()
                .ok_or_else(|| RepositoryError::NotFound(format!("no spot {d}")))?;
            Ok(SpotPrice::new(Decimal::try_from(s).unwrap(), ts))
        }

        async fn get_bars(&self, _: &str, _: NaiveDate) -> Result<Vec<EquityBar>, RepositoryError> {
            Err(RepositoryError::NotFound("unused".into()))
        }
    }

    #[async_trait]
    impl OptionsDataRepository for StubRepo {
        async fn get_option_bars(
            &self,
            _: &str,
            _: NaiveDate,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            Err(RepositoryError::NotFound("unused".into()))
        }
        async fn get_option_minute_bars(
            &self,
            _: &str,
            _: NaiveDate,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            Err(RepositoryError::NotFound("unused".into()))
        }
        async fn get_option_bars_at_time(
            &self,
            _: &str,
            ts: DateTime<Utc>,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            let d = ts.date_naive();
            if self.bars_present.contains(&d) {
                Ok(vec![OptionBar {
                    strike: 100.0,
                    expiration: NaiveDate::from_ymd_opt(2025, 8, 15).unwrap(),
                    option_type: CallPut::Call,
                    close: Some(5.0),
                    timestamp: Some(ts),
                }])
            } else {
                Err(RepositoryError::NotFound(format!("no chain {d}")))
            }
        }
        async fn get_option_bars_at_time_within(
            &self,
            sym: &str,
            ts: DateTime<Utc>,
            _: chrono::Duration,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            self.get_option_bars_at_time(sym, ts).await
        }
        async fn get_option_bars_at_or_after_time(
            &self,
            _: &str,
            _: DateTime<Utc>,
            _: u32,
        ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
            Err(RepositoryError::NotFound("unused".into()))
        }
        async fn get_available_expirations(
            &self,
            _: &str,
            _: NaiveDate,
        ) -> Result<Vec<NaiveDate>, RepositoryError> {
            Err(RepositoryError::NotFound("unused".into()))
        }
        async fn get_available_strikes(
            &self,
            _: &str,
            _: NaiveDate,
            _: NaiveDate,
        ) -> Result<Vec<Strike>, RepositoryError> {
            Err(RepositoryError::NotFound("unused".into()))
        }
    }

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn short_call_trade(exp: NaiveDate) -> MockTrade {
        MockTrade {
            legs: vec![(
                OptionLeg::new(
                    "TEST".into(),
                    Strike::new(Decimal::from(100)).unwrap(),
                    exp,
                    CallPut::Call,
                ),
                LegPosition::Short,
            )],
        }
    }

    #[tokio::test]
    async fn daily_marks_conserve_pnl_unhedged_hedged_and_with_missing_days() {
        // Mon Aug 4 -> Fri Aug 8, 2025. Wed Aug 6 missing chain data!
        let d_mon = ymd(2025, 8, 4);
        let d_tue = ymd(2025, 8, 5);
        let d_wed = ymd(2025, 8, 6);
        let d_thu = ymd(2025, 8, 7);
        let d_fri = ymd(2025, 8, 8);
        let exp = ymd(2025, 8, 15);
        let trade = short_call_trade(exp);

        let pricer = StubPricer {
            marks_by_date: BTreeMap::from([
                (d_tue, Decimal::new(420, 2)),
                (d_thu, Decimal::new(280, 2)),
            ]),
        };
        let repo = StubRepo {
            spots: BTreeMap::from([(d_tue, 102.0), (d_wed, 103.0), (d_thu, 99.0)]),
            bars_present: vec![d_tue, d_thu], // Wed missing!
        };
        let bpr = BprTimeline::new(vec![
            BprSnapshot {
                ts: Utc.with_ymd_and_hms(2025, 8, 4, 20, 0, 0).unwrap(),
                option_initial: Decimal::from(2000),
                option_maint: Decimal::from(1800),
                hedge_initial: Decimal::from(0),
                hedge_maint: Decimal::from(0),
            },
            BprSnapshot {
                ts: Utc.with_ymd_and_hms(2025, 8, 7, 20, 0, 0).unwrap(),
                option_initial: Decimal::from(2200),
                option_maint: Decimal::from(2000),
                hedge_initial: Decimal::from(500),
                hedge_maint: Decimal::from(500),
            },
        ]);

        // Unhedged: entry -500 (sold at 5.00), exit -150 (bought back at 1.50), costs 2.60 -> net +347.40
        let out_unhedged = collect_daily_marks(
            &trade,
            &pricer,
            &repo,
            &repo,
            DailyMarksInput {
                symbol: "TEST",
                entry_time: Utc.with_ymd_and_hms(2025, 8, 4, 19, 55, 0).unwrap(),
                exit_time: Utc.with_ymd_and_hms(2025, 8, 8, 19, 55, 0).unwrap(),
                entry_spot: 100.0,
                exit_spot: 98.0,
                entry_net_cost: Decimal::from(-500),
                exit_net_cost: Decimal::from(-150),
                trading_costs: Decimal::new(260, 2),
                hedge_position: None,
                bpr_timeline: Some(&bpr),
                contract_multiplier: 100,
                close_hour: 15,
                close_minute: 55,
            },
        )
        .await
        .unwrap();

        assert_eq!(out_unhedged.missing_dates.len(), 1);
        assert_eq!(out_unhedged.missing_dates[0].0, d_wed);
        assert_eq!(out_unhedged.snapshots.len(), 4); // Mon, Tue, Thu, Fri (Wed skipped, NOT fabricated)
        assert_eq!(
            out_unhedged.snapshots[0].bpr_required,
            Some(Decimal::from(2000))
        );
        assert_eq!(
            out_unhedged.snapshots[2].bpr_required,
            Some(Decimal::from(2700))
        );

        let sum_unhedged: Decimal = out_unhedged.snapshots.iter().map(|s| s.daily_mtm_pnl).sum();
        let expected_unhedged = Decimal::new(34740, 2);
        assert!((sum_unhedged - expected_unhedged).abs().to_f64().unwrap() < 1e-6);

        // Hedged: +50 shares bought at 101.00 on Tue morning (cost 0.50), unwind cost 0.50 -> exit spot 98 -> hedge gross = -150, total_cost = 1.00
        let mut hedge = HedgePosition::new();
        hedge.add_hedge(HedgeAction {
            timestamp: Utc.with_ymd_and_hms(2025, 8, 5, 14, 0, 0).unwrap(),
            shares: 50,
            spot_price: 101.0,
            delta_before: -0.5,
            delta_after: 0.0,
            cost: Decimal::new(50, 2),
        });
        hedge.unwind_cost = Decimal::new(50, 2);
        hedge.total_cost += Decimal::new(50, 2);

        let hedge_gross_exit = hedge.try_calculate_pnl(98.0).unwrap();
        let expected_hedged = Decimal::new(34740, 2) + hedge_gross_exit - hedge.total_cost;

        let out_hedged = collect_daily_marks(
            &trade,
            &pricer,
            &repo,
            &repo,
            DailyMarksInput {
                symbol: "TEST",
                entry_time: Utc.with_ymd_and_hms(2025, 8, 4, 19, 55, 0).unwrap(),
                exit_time: Utc.with_ymd_and_hms(2025, 8, 8, 19, 55, 0).unwrap(),
                entry_spot: 100.0,
                exit_spot: 98.0,
                entry_net_cost: Decimal::from(-500),
                exit_net_cost: Decimal::from(-150),
                trading_costs: Decimal::new(260, 2),
                hedge_position: Some(&hedge),
                bpr_timeline: Some(&bpr),
                contract_multiplier: 100,
                close_hour: 15,
                close_minute: 55,
            },
        )
        .await
        .unwrap();

        let sum_hedged: Decimal = out_hedged.snapshots.iter().map(|s| s.daily_mtm_pnl).sum();
        assert!((sum_hedged - expected_hedged).abs().to_f64().unwrap() < 1e-6);
        let sum_opt_only: Decimal = out_hedged
            .snapshots
            .iter()
            .map(|s| s.option_daily_mtm_pnl.unwrap())
            .sum();
        assert!((sum_opt_only - expected_unhedged).abs().to_f64().unwrap() < 1e-6);
        assert_eq!(
            out_hedged.snapshots.last().unwrap().hedge_cum_pnl,
            hedge_gross_exit
        );
        assert_eq!(out_hedged.snapshots.last().unwrap().date, d_fri);
        assert_eq!(out_hedged.snapshots[0].date, d_mon);
    }

    #[test]
    fn bpr_at_date_handles_unsorted_snapshots() {
        let unsorted = BprTimeline::new(vec![
            BprSnapshot {
                ts: Utc.with_ymd_and_hms(2025, 8, 7, 20, 0, 0).unwrap(),
                option_initial: Decimal::from(3000),
                option_maint: Decimal::from(2500),
                hedge_initial: Decimal::ZERO,
                hedge_maint: Decimal::ZERO,
            },
            BprSnapshot {
                ts: Utc.with_ymd_and_hms(2025, 8, 4, 20, 0, 0).unwrap(),
                option_initial: Decimal::from(2000),
                option_maint: Decimal::from(1800),
                hedge_initial: Decimal::ZERO,
                hedge_maint: Decimal::ZERO,
            },
            BprSnapshot {
                ts: Utc.with_ymd_and_hms(2025, 8, 5, 20, 0, 0).unwrap(),
                option_initial: Decimal::from(2400),
                option_maint: Decimal::from(2000),
                hedge_initial: Decimal::ZERO,
                hedge_maint: Decimal::ZERO,
            },
        ]);
        assert_eq!(
            bpr_at_date(Some(&unsorted), ymd(2025, 8, 5)),
            Some(Decimal::from(2400))
        );
        assert_eq!(
            bpr_at_date(Some(&unsorted), ymd(2025, 8, 6)),
            Some(Decimal::from(2400))
        );
        assert_eq!(
            bpr_at_date(Some(&unsorted), ymd(2025, 8, 8)),
            Some(Decimal::from(3000))
        );
    }

    #[tokio::test]
    async fn daily_marks_long_debit_and_multileg_spread_conserve_pnl() {
        let d_mon = ymd(2025, 8, 4);
        let d_tue = ymd(2025, 8, 5);
        let d_wed = ymd(2025, 8, 6);
        let exp = ymd(2025, 8, 15);

        // Long debit single-leg call: paid +400, closed at +650, costs 1.30 -> net +248.70
        let long_call = MockTrade {
            legs: vec![(
                OptionLeg::new(
                    "TEST".into(),
                    Strike::new(Decimal::from(100)).unwrap(),
                    exp,
                    CallPut::Call,
                ),
                LegPosition::Long,
            )],
        };
        let pricer_long = StubPricer {
            marks_by_date: BTreeMap::from([(d_tue, Decimal::new(510, 2))]),
        };
        let repo = StubRepo {
            spots: BTreeMap::from([(d_tue, 102.0)]),
            bars_present: vec![d_tue],
        };
        let out_long = collect_daily_marks(
            &long_call,
            &pricer_long,
            &repo,
            &repo,
            DailyMarksInput {
                symbol: "TEST",
                entry_time: Utc.with_ymd_and_hms(2025, 8, 4, 19, 55, 0).unwrap(),
                exit_time: Utc.with_ymd_and_hms(2025, 8, 6, 19, 55, 0).unwrap(),
                entry_spot: 100.0,
                exit_spot: 105.0,
                entry_net_cost: Decimal::from(400),
                exit_net_cost: Decimal::from(650),
                trading_costs: Decimal::new(130, 2),
                hedge_position: None,
                bpr_timeline: None,
                contract_multiplier: 100,
                close_hour: 15,
                close_minute: 55,
            },
        )
        .await
        .unwrap();
        let sum_long: Decimal = out_long.snapshots.iter().map(|s| s.daily_mtm_pnl).sum();
        assert_eq!(sum_long, Decimal::new(24870, 2));
        assert_eq!(out_long.snapshots[1].daily_mtm_pnl, Decimal::from(110)); // 510 - 400
        assert_eq!(out_long.snapshots[2].daily_mtm_pnl, Decimal::new(13870, 2)); // 248.70 - 110

        // Multi-leg vertical call debit spread: long 100C + short 110C
        // StubPricer returns leg price px for each leg; use distinct per-leg pricer
        struct MultiLegPricer {
            leg_prices: BTreeMap<(NaiveDate, Decimal), Decimal>,
        }
        impl TradePricer for MultiLegPricer {
            type Trade = MockTrade;
            type Pricing = CompositePricing;
            fn fill_policy(&self) -> FillPolicy {
                FillPolicy::FixedWindow
            }
            fn price_with_surface(
                &self,
                trade: &Self::Trade,
                _: &[OptionBar],
                _: f64,
                ts: DateTime<Utc>,
                _: Option<&cs_analytics::IVSurface>,
            ) -> Result<Self::Pricing, PricingError> {
                let d = ts.with_timezone(&EASTERN).date_naive();
                let legs = trade
                    .legs
                    .iter()
                    .map(|(l, p)| {
                        let px = self.leg_prices[&(d, l.strike.value())];
                        (
                            LegPricing {
                                price: px,
                                iv: Some(0.30),
                                greeks: None,
                                expiration: l.expiration,
                                source: cs_domain::PriceSource::Print,
                                conditions: Vec::new(),
                            },
                            *p,
                        )
                    })
                    .collect();
                Ok(CompositePricing::from_legs(legs))
            }
        }
        let spread = MockTrade {
            legs: vec![
                (
                    OptionLeg::new(
                        "TEST".into(),
                        Strike::new(Decimal::from(100)).unwrap(),
                        exp,
                        CallPut::Call,
                    ),
                    LegPosition::Long,
                ),
                (
                    OptionLeg::new(
                        "TEST".into(),
                        Strike::new(Decimal::from(110)).unwrap(),
                        exp,
                        CallPut::Call,
                    ),
                    LegPosition::Short,
                ),
            ],
        };
        let ml_pricer = MultiLegPricer {
            leg_prices: BTreeMap::from([
                ((d_tue, Decimal::from(100)), Decimal::new(520, 2)),
                ((d_tue, Decimal::from(110)), Decimal::new(180, 2)),
            ]),
        };
        // Entry debit +300, intermediate net mark (5.20 - 1.80)*100 = +340 (+40), exit +480, costs 2.60 -> net +177.40
        let out_spread = collect_daily_marks(
            &spread,
            &ml_pricer,
            &repo,
            &repo,
            DailyMarksInput {
                symbol: "TEST",
                entry_time: Utc.with_ymd_and_hms(2025, 8, 4, 19, 55, 0).unwrap(),
                exit_time: Utc.with_ymd_and_hms(2025, 8, 6, 19, 55, 0).unwrap(),
                entry_spot: 100.0,
                exit_spot: 106.0,
                entry_net_cost: Decimal::from(300),
                exit_net_cost: Decimal::from(480),
                trading_costs: Decimal::new(260, 2),
                hedge_position: None,
                bpr_timeline: None,
                contract_multiplier: 100,
                close_hour: 15,
                close_minute: 55,
            },
        )
        .await
        .unwrap();
        let sum_spread: Decimal = out_spread.snapshots.iter().map(|s| s.daily_mtm_pnl).sum();
        assert_eq!(sum_spread, Decimal::new(17740, 2));
        assert_eq!(
            out_spread.snapshots[1].option_mark_value,
            Decimal::from(340)
        );
        assert_eq!(out_spread.snapshots[1].daily_mtm_pnl, Decimal::from(40));
        assert_eq!(out_spread.snapshots[2].date, d_wed);
        assert_eq!(out_spread.snapshots[0].date, d_mon);
    }

    #[tokio::test]
    async fn daily_marks_same_day_trade_conserves_pnl() {
        let trade = short_call_trade(ymd(2025, 8, 15));
        let pricer = StubPricer {
            marks_by_date: BTreeMap::new(),
        };
        let repo = StubRepo {
            spots: BTreeMap::new(),
            bars_present: Vec::new(),
        };
        let out = collect_daily_marks(
            &trade,
            &pricer,
            &repo,
            &repo,
            DailyMarksInput {
                symbol: "TEST",
                entry_time: Utc.with_ymd_and_hms(2025, 8, 4, 14, 0, 0).unwrap(),
                exit_time: Utc.with_ymd_and_hms(2025, 8, 4, 19, 55, 0).unwrap(),
                entry_spot: 100.0,
                exit_spot: 99.0,
                entry_net_cost: Decimal::from(-300),
                exit_net_cost: Decimal::from(-200),
                trading_costs: Decimal::new(130, 2),
                hedge_position: None,
                bpr_timeline: None,
                contract_multiplier: 100,
                close_hour: 15,
                close_minute: 55,
            },
        )
        .await
        .unwrap();

        assert_eq!(out.snapshots.len(), 1);
        assert!(out.missing_dates.is_empty());
        assert_eq!(out.snapshots[0].daily_mtm_pnl, Decimal::new(9870, 2));
    }
}
