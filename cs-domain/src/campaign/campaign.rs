// cs-domain/src/campaign/campaign.rs

use super::{EarningsTimingType, PeriodPolicy, SessionAction, SessionContext, TradingSession};
use crate::{
    value_objects::{IronButterflyConfig, MultiLegStrategyConfig, TimingConfig, TradeDirection},
    EarningsEvent, ExpirationPolicy, OptionStrategy, RollPolicy, TimingError, TradingCalendar,
    TradingPeriodSpec,
};
use chrono::NaiveDate;

/// A session that could not be built; the campaign stops rather than run
/// with fewer sessions than its earnings calendar calls for (RS-0.10)
#[derive(Debug, thiserror::Error)]
#[error("{symbol} earnings on {date}: {source}")]
pub struct SessionError {
    pub symbol: String,
    pub date: NaiveDate,
    #[source]
    pub source: TimingError,
}

/// A campaign defines trading intent for one symbol over a date range
///
/// The campaign knows:
/// - WHAT to trade (symbol, strategy)
/// - WHEN to trade (period policy: around earnings, between earnings, fixed)
/// - HOW to roll (roll policy)
/// - WHICH expirations (expiration policy)
/// - STRATEGY-SPECIFIC CONFIG (wing mode, direction, etc.)
///
/// It generates `TradingSession`s that can be executed.
#[derive(Debug, Clone)]
pub struct TradingCampaign {
    /// Symbol to trade
    pub symbol: String,

    /// Strategy type
    pub strategy: OptionStrategy,

    /// Campaign date range
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,

    /// When to trade relative to earnings
    pub period_policy: PeriodPolicy,

    /// How to select expirations
    pub expiration_policy: ExpirationPolicy,

    /// Iron butterfly wing configuration (optional, for IronButterfly strategy)
    pub iron_butterfly_config: Option<IronButterflyConfig>,

    /// Multi-leg strategy configuration (optional, for new multi-leg strategies)
    pub multi_leg_strategy_config: Option<MultiLegStrategyConfig>,

    /// Trade direction (Short by default, Long if inverted)
    pub trade_direction: TradeDirection,

    /// Entry and exit times (ET) of the rolling sessions; earnings sessions
    /// take theirs from the period policy's `TradingPeriodSpec`
    pub timing: TimingConfig,
}

impl TradingCampaign {
    /// Generate all trading sessions for this campaign
    ///
    /// Requires earnings calendar for earnings-relative policies.
    pub fn generate_sessions(
        &self,
        earnings_calendar: &[EarningsEvent],
    ) -> Result<Vec<TradingSession>, SessionError> {
        // Filter to this symbol's earnings in range
        let symbol_earnings: Vec<&EarningsEvent> = earnings_calendar
            .iter()
            .filter(|e| e.symbol == self.symbol)
            .filter(|e| e.earnings_date >= self.start_date && e.earnings_date <= self.end_date)
            .collect();

        match &self.period_policy {
            PeriodPolicy::EarningsOnly { timing } => {
                self.generate_earnings_sessions(&symbol_earnings, timing)
            }

            PeriodPolicy::InterEarnings {
                entry_days_after_earnings,
                exit_days_before_earnings,
                roll_policy,
            } => Ok(self.generate_inter_earnings_sessions(
                &symbol_earnings,
                *entry_days_after_earnings,
                *exit_days_before_earnings,
                roll_policy,
            )),

            PeriodPolicy::Continuous {
                earnings_timing,
                inter_period_roll,
            } => {
                let mut sessions = Vec::new();

                // Earnings sessions
                sessions
                    .extend(self.generate_earnings_sessions(&symbol_earnings, earnings_timing)?);

                // Inter-earnings sessions
                sessions.extend(self.generate_inter_earnings_sessions(
                    &symbol_earnings,
                    2, // Start 2 days after earnings by default
                    3, // End 3 days before next earnings
                    inter_period_roll,
                ));

                // Sort by entry time
                sessions.sort_by_key(|s| s.entry_datetime);
                Ok(sessions)
            }

            PeriodPolicy::FixedPeriod { roll_policy } => {
                Ok(self.generate_fixed_period_sessions(roll_policy))
            }
        }
    }

    /// Generate sessions for earnings-only policy
    fn generate_earnings_sessions(
        &self,
        earnings: &[&EarningsEvent],
        timing: &TradingPeriodSpec,
    ) -> Result<Vec<TradingSession>, SessionError> {
        let mut sessions = Vec::new();

        for event in earnings {
            {
                let period = timing.build(Some(event)).map_err(|source| SessionError {
                    symbol: self.symbol.clone(),
                    date: event.earnings_date,
                    source,
                })?;
                let timing_type = match timing {
                    TradingPeriodSpec::PreEarnings { .. } => EarningsTimingType::PreEarnings,
                    TradingPeriodSpec::PostEarnings { .. } => EarningsTimingType::PostEarnings,
                    TradingPeriodSpec::CrossEarnings { .. } => EarningsTimingType::CrossEarnings,
                    _ => EarningsTimingType::CrossEarnings, // Default
                };

                sessions.push(TradingSession {
                    symbol: self.symbol.clone(),
                    strategy: self.strategy,
                    entry_datetime: period.entry_datetime(),
                    exit_datetime: period.exit_datetime(),
                    action: SessionAction::OpenNew,
                    context: SessionContext::Earnings {
                        event: (*event).clone(),
                        timing_type,
                    },
                    iron_butterfly_config: self.iron_butterfly_config.clone(),
                    multi_leg_strategy_config: self.multi_leg_strategy_config.clone(),
                    trade_direction: self.trade_direction,
                });
            }
        }

        Ok(sessions)
    }

    /// Generate sessions between earnings dates
    fn generate_inter_earnings_sessions(
        &self,
        earnings: &[&EarningsEvent],
        entry_days_after: u16,
        exit_days_before: u16,
        roll_policy: &RollPolicy,
    ) -> Vec<TradingSession> {
        let mut sessions = Vec::new();

        // Process each earnings-to-earnings window
        for window in earnings.windows(2) {
            let prev_earnings = window[0].earnings_date;
            let next_earnings = window[1].earnings_date;

            // Calculate inter-period boundaries
            let period_start =
                TradingCalendar::n_trading_days_after(prev_earnings, entry_days_after as usize);
            let period_end =
                TradingCalendar::n_trading_days_before(next_earnings, exit_days_before as usize);

            if period_end <= period_start {
                continue; // Period too short
            }

            // Generate rolling sessions within this inter-period
            let inter_sessions = self.generate_rolling_sessions_in_range(
                period_start,
                period_end,
                roll_policy,
                prev_earnings,
                next_earnings,
            );

            sessions.extend(inter_sessions);
        }

        sessions
    }

    /// Generate rolling sessions within a date range
    fn generate_rolling_sessions_in_range(
        &self,
        start: NaiveDate,
        end: NaiveDate,
        roll_policy: &RollPolicy,
        earnings_before: NaiveDate,
        earnings_after: NaiveDate,
    ) -> Vec<TradingSession> {
        let mut sessions = Vec::new();
        let mut current_date = start;
        let mut roll_number = 1u16;

        // The campaign's times; 09:35 and 15:55 were hard-coded (RS-3.5)
        let entry_time = self.timing.entry_time();
        let exit_time = self.timing.exit_time();

        while current_date < end {
            // Determine exit date based on roll policy
            let next_roll = roll_policy
                .next_roll_date(current_date)
                .unwrap_or(end)
                .min(end);

            // Determine action
            let action = if roll_number == 1 {
                SessionAction::OpenNew
            } else if next_roll >= end {
                SessionAction::CloseOnly
            } else {
                SessionAction::RollToNext
            };

            let entry_dt = TradingCalendar::trade_time(current_date, entry_time);
            let exit_dt = TradingCalendar::trade_time(next_roll, exit_time);

            sessions.push(TradingSession {
                symbol: self.symbol.clone(),
                strategy: self.strategy,
                entry_datetime: entry_dt,
                exit_datetime: exit_dt,
                action,
                context: SessionContext::InterEarnings {
                    roll_number,
                    earnings_before,
                    earnings_after,
                },
                iron_butterfly_config: self.iron_butterfly_config.clone(),
                multi_leg_strategy_config: self.multi_leg_strategy_config.clone(),
                trade_direction: self.trade_direction,
            });

            // Move to next period
            current_date = TradingCalendar::next_trading_day(next_roll);
            roll_number += 1;
        }

        sessions
    }

    /// Generate sessions for fixed period (no earnings reference)
    fn generate_fixed_period_sessions(&self, roll_policy: &RollPolicy) -> Vec<TradingSession> {
        let mut sessions = Vec::new();
        let mut current_date = self.start_date;
        let mut roll_number = 1u16;

        // The campaign's times; 09:35 and 15:55 were hard-coded (RS-3.5)
        let entry_time = self.timing.entry_time();
        let exit_time = self.timing.exit_time();

        while current_date < self.end_date {
            let next_roll = roll_policy
                .next_roll_date(current_date)
                .unwrap_or(self.end_date)
                .min(self.end_date);

            let action = if roll_number == 1 {
                SessionAction::OpenNew
            } else if next_roll >= self.end_date {
                SessionAction::CloseOnly
            } else {
                SessionAction::RollToNext
            };

            let entry_dt = TradingCalendar::trade_time(current_date, entry_time);
            let exit_dt = TradingCalendar::trade_time(next_roll, exit_time);

            sessions.push(TradingSession {
                symbol: self.symbol.clone(),
                strategy: self.strategy,
                entry_datetime: entry_dt,
                exit_datetime: exit_dt,
                action,
                context: SessionContext::Standalone { note: None },
                iron_butterfly_config: self.iron_butterfly_config.clone(),
                multi_leg_strategy_config: self.multi_leg_strategy_config.clone(),
                trade_direction: self.trade_direction,
            });

            current_date = TradingCalendar::next_trading_day(next_roll);
            roll_number += 1;
        }

        sessions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TradingCampaignBuilder;
    use crate::{EarningsEvent, EarningsTime, SessionSchedule};
    use chrono::{Datelike, NaiveTime, Weekday};

    fn sample_earnings() -> Vec<EarningsEvent> {
        vec![
            EarningsEvent::new(
                "PENG".to_string(),
                NaiveDate::from_ymd_opt(2025, 1, 8).unwrap(),
                EarningsTime::AfterMarketClose,
            ),
            EarningsEvent::new(
                "PENG".to_string(),
                NaiveDate::from_ymd_opt(2025, 4, 2).unwrap(),
                EarningsTime::AfterMarketClose,
            ),
            EarningsEvent::new(
                "PENG".to_string(),
                NaiveDate::from_ymd_opt(2025, 7, 8).unwrap(),
                EarningsTime::AfterMarketClose,
            ),
            EarningsEvent::new(
                "PENG".to_string(),
                NaiveDate::from_ymd_opt(2025, 10, 7).unwrap(),
                EarningsTime::AfterMarketClose,
            ),
        ]
    }

    /// Rolling sessions use the campaign's times, not a hard-coded
    /// 09:35 / 15:55 (RS-3.5)
    #[test]
    fn rolling_sessions_use_the_campaign_times() {
        use crate::datetime::eastern_to_utc;
        let campaign = TradingCampaignBuilder::new("PENG")
            .strategy(OptionStrategy::Straddle)
            .start_date(NaiveDate::from_ymd_opt(2025, 3, 3).unwrap())
            .end_date(NaiveDate::from_ymd_opt(2025, 3, 14).unwrap())
            .period_policy(PeriodPolicy::FixedPeriod {
                roll_policy: RollPolicy::Weekly {
                    roll_day: Weekday::Fri,
                },
            })
            .timing(TimingConfig {
                entry_hour: 11,
                entry_minute: 0,
                exit_hour: 12,
                exit_minute: 0,
            })
            .build();

        let sessions = campaign.generate_sessions(&[]).unwrap();
        let at = |d, h| {
            eastern_to_utc(
                NaiveDate::from_ymd_opt(2025, 3, d).unwrap(),
                NaiveTime::from_hms_opt(h, 0, 0).unwrap(),
            )
        };
        assert_eq!(sessions[0].entry_datetime, at(3, 11));
        assert_eq!(sessions[0].exit_datetime, at(7, 12));
    }

    #[test]
    fn test_calendar_spread_session_generation() {
        let campaign = TradingCampaignBuilder::new("PENG")
            .strategy(OptionStrategy::CalendarSpread)
            .start_date(NaiveDate::from_ymd_opt(2025, 1, 1).unwrap())
            .end_date(NaiveDate::from_ymd_opt(2025, 12, 31).unwrap())
            .period_policy(PeriodPolicy::cross_earnings())
            .expiration_policy(ExpirationPolicy::FirstAfter {
                min_date: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
            })
            .build();

        let earnings = sample_earnings();
        let sessions = campaign.generate_sessions(&earnings).unwrap();

        // Should have 4 earnings sessions (one per quarter)
        assert_eq!(sessions.len(), 4);

        // Verify first session is around Q1 earnings; the NYSE was closed
        // on 2025-01-09 (President Carter's funeral), so the exit is the 10th
        assert_eq!(
            sessions[0].entry_date(),
            NaiveDate::from_ymd_opt(2025, 1, 7).unwrap()
        );
        assert_eq!(
            sessions[0].exit_date(),
            NaiveDate::from_ymd_opt(2025, 1, 10).unwrap()
        );
        assert_eq!(sessions[0].action, SessionAction::OpenNew);
        assert!(sessions[0].is_earnings_session());
    }

    /// A period that cannot be built stops the campaign; it is not skipped (RS-0.10)
    #[test]
    fn unbuildable_period_is_an_error() {
        let campaign = TradingCampaignBuilder::new("PENG")
            .strategy(OptionStrategy::Straddle)
            .start_date(NaiveDate::from_ymd_opt(2025, 1, 1).unwrap())
            .end_date(NaiveDate::from_ymd_opt(2025, 12, 31).unwrap())
            .period_policy(PeriodPolicy::pre_earnings(0))
            .expiration_policy(ExpirationPolicy::FirstAfter {
                min_date: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
            })
            .build();

        let err = campaign.generate_sessions(&sample_earnings()).unwrap_err();
        assert_eq!(err.symbol, "PENG");
    }

    #[test]
    fn test_pre_earnings_straddle_14_days() {
        let campaign = TradingCampaignBuilder::new("PENG")
            .strategy(OptionStrategy::Straddle)
            .start_date(NaiveDate::from_ymd_opt(2025, 1, 1).unwrap())
            .end_date(NaiveDate::from_ymd_opt(2025, 12, 31).unwrap())
            .period_policy(PeriodPolicy::pre_earnings(14))
            .expiration_policy(ExpirationPolicy::FirstAfter {
                min_date: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
            })
            .build();

        let earnings = sample_earnings();
        let sessions = campaign.generate_sessions(&earnings).unwrap();

        // Should have 4 sessions
        assert_eq!(sessions.len(), 4);

        // First session should enter 14 trading days before Jan 8
        // and exit 1 day before Jan 8
        let first_entry = sessions[0].entry_date();
        let first_exit = sessions[0].exit_date();

        // Exit should be 1 day before earnings
        assert_eq!(first_exit, NaiveDate::from_ymd_opt(2025, 1, 7).unwrap());

        // Entry should be 14 trading days before earnings
        // This is approximately Dec 18, 2024 (need to account for weekends)
        assert!(first_entry < first_exit);
        assert!(first_entry.year() == 2024 || first_entry.month() == 12);
    }

    #[test]
    fn test_weekly_inter_earnings_sessions() {
        let campaign = TradingCampaignBuilder::new("PENG")
            .strategy(OptionStrategy::Straddle)
            .start_date(NaiveDate::from_ymd_opt(2025, 1, 1).unwrap())
            .end_date(NaiveDate::from_ymd_opt(2025, 12, 31).unwrap())
            .period_policy(PeriodPolicy::weekly_between_earnings())
            .expiration_policy(ExpirationPolicy::FirstAfter {
                min_date: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
            })
            .build();

        let earnings = sample_earnings();
        let sessions = campaign.generate_sessions(&earnings).unwrap();

        // Should have multiple inter-earnings sessions
        // Between Q1 (Jan 8) and Q2 (Apr 2) is ~84 days, ~60 trading days
        // With weekly rolls, that's ~8-9 sessions per inter-period
        assert!(sessions.len() >= 24); // At least ~8 per quarter x 3 quarters

        // First session should be inter-earnings
        let first = &sessions[0];
        match &first.context {
            SessionContext::InterEarnings { roll_number, .. } => {
                assert_eq!(*roll_number, 1);
            }
            _ => panic!("Expected InterEarnings context"),
        }

        // First session should be OpenNew
        assert_eq!(first.action, SessionAction::OpenNew);

        // Second session should be a roll
        if sessions.len() > 1 {
            assert_eq!(sessions[1].action, SessionAction::RollToNext);
        }
    }

    #[test]
    fn test_session_schedule_from_campaigns() {
        let campaign1 = TradingCampaignBuilder::new("PENG")
            .strategy(OptionStrategy::CalendarSpread)
            .start_date(NaiveDate::from_ymd_opt(2025, 1, 1).unwrap())
            .end_date(NaiveDate::from_ymd_opt(2025, 12, 31).unwrap())
            .period_policy(PeriodPolicy::cross_earnings())
            .expiration_policy(ExpirationPolicy::FirstAfter {
                min_date: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
            })
            .build();

        let campaign2 = TradingCampaignBuilder::new("AAPL")
            .strategy(OptionStrategy::CalendarSpread)
            .start_date(NaiveDate::from_ymd_opt(2025, 1, 1).unwrap())
            .end_date(NaiveDate::from_ymd_opt(2025, 12, 31).unwrap())
            .period_policy(PeriodPolicy::cross_earnings())
            .expiration_policy(ExpirationPolicy::FirstAfter {
                min_date: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
            })
            .build();

        // Create AAPL earnings (different dates from PENG)
        let mut earnings = sample_earnings();
        earnings.extend(vec![
            EarningsEvent::new(
                "AAPL".to_string(),
                NaiveDate::from_ymd_opt(2025, 1, 30).unwrap(),
                EarningsTime::AfterMarketClose,
            ),
            EarningsEvent::new(
                "AAPL".to_string(),
                NaiveDate::from_ymd_opt(2025, 5, 1).unwrap(),
                EarningsTime::AfterMarketClose,
            ),
        ]);

        let schedule = SessionSchedule::from_campaigns(&[campaign1, campaign2], &earnings).unwrap();

        // Should have sessions for both symbols
        let symbols = schedule.symbols();
        assert!(symbols.contains(&"PENG".to_string()));
        assert!(symbols.contains(&"AAPL".to_string()));

        // Total sessions should be from both campaigns
        assert!(schedule.session_count() >= 6); // At least 4 PENG + 2 AAPL
    }

    #[test]
    fn test_monthly_roll_policy() {
        let policy = RollPolicy::Monthly {
            roll_week_offset: 0,
        };

        // Test next_roll_date for a date in January
        let start = NaiveDate::from_ymd_opt(2025, 1, 10).unwrap();
        let next = policy.next_roll_date(start);

        assert!(next.is_some());
        let next_date = next.unwrap();

        // Should be on a Friday (3rd Friday of month)
        assert_eq!(next_date.weekday(), Weekday::Fri);

        // Should be in January or later
        assert!(next_date >= start);
    }
}
