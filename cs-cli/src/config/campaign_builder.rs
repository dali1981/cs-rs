//! CampaignConfig builder from CLI args

use anyhow::{Context, Result};
use chrono::{NaiveDate, Weekday};

use crate::args::campaign::{PeriodPolicyArg, RollPolicyArg};
use crate::args::{CampaignArgs, GlobalArgs};
use crate::parsing::parse_time;
use cs_app::EarningsSourceConfig;
use cs_backtest::CampaignConfig;
use cs_domain::{ExpirationPolicy, PeriodPolicy, RollPolicy, TimingConfig, TradingPeriodSpec};

/// Builder for CampaignConfig from CLI args
pub struct CampaignConfigBuilder {
    global: Option<GlobalArgs>,
    args: Option<CampaignArgs>,
}

impl CampaignConfigBuilder {
    /// Create builder from campaign args
    pub fn from_args(args: &CampaignArgs) -> Self {
        Self {
            global: None,
            args: Some(args.clone()),
        }
    }

    /// Apply global args
    pub fn with_global(mut self, global: &GlobalArgs) -> Self {
        self.global = Some(global.clone());
        self
    }

    /// Build and validate the config
    pub fn build(self) -> Result<(CampaignConfig, EarningsSourceConfig)> {
        let args = self
            .args
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Missing campaign args"))?;

        // Parse dates
        let start_date = Self::parse_date(&args.start)?;
        let end_date = Self::parse_date(&args.end)?;

        // Determine data directory
        let data_dir = self
            .global
            .as_ref()
            .and_then(|g| g.data_dir.clone())
            .or_else(|| {
                std::env::var("FINQ_DATA_DIR")
                    .ok()
                    .map(std::path::PathBuf::from)
            })
            .unwrap_or_else(|| {
                use crate::config::PathsConfig;
                PathsConfig::default().data_dir
            });

        // Build unified earnings source config
        let earnings_source = if let Some(ref file) = args.earnings_file {
            EarningsSourceConfig::file(file.clone())
        } else {
            // Default to provider (Nasdaq by default)
            EarningsSourceConfig::default()
        };

        // Session times and period policy from the flags. The builder used
        // to hard-code a 14/1-day pre-earnings window at 09:35 / 15:55 and
        // read none of them (RS-3.5).
        let timing = Self::session_times(args)?;
        let period_policy = Self::period_policy(args, &timing)?;

        // Build expiration policy
        let expiration_policy = ExpirationPolicy::FirstAfter {
            min_date: start_date,
        };

        // Parse strategy from string
        let strategy = Self::parse_strategy(&args.strategy)?;
        // SessionExecutor has no calendar-straddle path: every session would fail after the data loaded
        anyhow::ensure!(
            strategy != cs_domain::OptionStrategy::CalendarStraddle,
            "calendar-straddle is not supported by campaign; use `cs backtest`"
        );

        // Parse direction from string (use default if not provided)
        let direction_str = args.direction.as_deref().unwrap_or("short");
        let trade_direction = Self::parse_direction(direction_str)?;

        let config = CampaignConfig {
            data_dir,
            symbols: args.symbols.clone(),
            start_date,
            end_date,
            strategy,
            trade_direction,
            timing,
            period_policy,
            expiration_policy,
            iron_butterfly_config: None, // TODO: Parse from args if needed
            multi_leg_strategy_config: None,
            parallel: true,
        };

        Ok((config, earnings_source))
    }

    /// Entry and exit times, Eastern: the flags, else `TimingConfig`'s
    /// defaults (10:00 / 15:45, as `cs backtest`)
    fn session_times(args: &CampaignArgs) -> Result<TimingConfig> {
        let default = TimingConfig::default();
        let (entry_hour, entry_minute) = parse_time(args.entry_time.clone())?;
        let (exit_hour, exit_minute) = parse_time(args.exit_time.clone())?;
        let timing = TimingConfig {
            entry_hour: entry_hour.unwrap_or(default.entry_hour),
            entry_minute: entry_minute.unwrap_or(default.entry_minute),
            exit_hour: exit_hour.unwrap_or(default.exit_hour),
            exit_minute: exit_minute.unwrap_or(default.exit_minute),
        };
        timing
            .validate()
            .map_err(|reason| anyhow::anyhow!(reason))?;
        Ok(timing)
    }

    /// The period policy the flags describe. A flag the chosen policy does
    /// not read is an error.
    fn period_policy(args: &CampaignArgs, timing: &TimingConfig) -> Result<PeriodPolicy> {
        let policy = args.period_policy.unwrap_or(PeriodPolicyArg::PreEarnings);
        let reject = |flag: &str, given: bool| -> Result<()> {
            if given {
                anyhow::bail!("--{flag} does not apply to --period-policy {policy}");
            }
            Ok(())
        };
        let (entry_time, exit_time) = (timing.entry_time(), timing.exit_time());
        let cross_earnings = TradingPeriodSpec::CrossEarnings {
            entry_days_before: args.entry_days_before.unwrap_or(1),
            exit_days_after: args.exit_days_after.unwrap_or(1),
            entry_time,
            exit_time,
        };

        match policy {
            PeriodPolicyArg::PreEarnings | PeriodPolicyArg::CrossEarnings => {
                reject(
                    "inter-entry-days-after",
                    args.inter_entry_days_after.is_some(),
                )?;
                reject(
                    "inter-exit-days-before",
                    args.inter_exit_days_before.is_some(),
                )?;
                reject("roll-policy", args.roll_policy.is_some())?;
                reject("roll-day", args.roll_day.is_some())?;
                let timing = if policy == PeriodPolicyArg::PreEarnings {
                    reject("exit-days-after", args.exit_days_after.is_some())?;
                    TradingPeriodSpec::PreEarnings {
                        entry_days_before: args.entry_days_before.unwrap_or(14),
                        exit_days_before: 1,
                        entry_time,
                        exit_time,
                    }
                } else {
                    cross_earnings
                };
                Ok(PeriodPolicy::EarningsOnly { timing })
            }
            PeriodPolicyArg::InterEarnings => {
                reject("entry-days-before", args.entry_days_before.is_some())?;
                reject("exit-days-after", args.exit_days_after.is_some())?;
                Ok(PeriodPolicy::InterEarnings {
                    entry_days_after_earnings: args.inter_entry_days_after.unwrap_or(2),
                    exit_days_before_earnings: args.inter_exit_days_before.unwrap_or(3),
                    roll_policy: Self::roll_policy(args)?,
                })
            }
            PeriodPolicyArg::Continuous => {
                reject(
                    "inter-entry-days-after",
                    args.inter_entry_days_after.is_some(),
                )?;
                reject(
                    "inter-exit-days-before",
                    args.inter_exit_days_before.is_some(),
                )?;
                Ok(PeriodPolicy::Continuous {
                    earnings_timing: cross_earnings,
                    inter_period_roll: Self::roll_policy(args)?,
                })
            }
        }
    }

    /// The roll policy of rolling sessions; --roll-day only with weekly
    fn roll_policy(args: &CampaignArgs) -> Result<RollPolicy> {
        let roll = args.roll_policy.unwrap_or(RollPolicyArg::Weekly);
        if roll != RollPolicyArg::Weekly && args.roll_day.is_some() {
            anyhow::bail!("--roll-day does not apply to --roll-policy {roll}");
        }
        Ok(match roll {
            RollPolicyArg::None => RollPolicy::None,
            RollPolicyArg::Weekly => RollPolicy::Weekly {
                roll_day: args.roll_day.map(Weekday::from).unwrap_or(Weekday::Fri),
            },
            RollPolicyArg::Monthly => RollPolicy::Monthly {
                roll_week_offset: 0,
            },
        })
    }

    /// Parse strategy from string
    fn parse_strategy(s: &str) -> Result<cs_domain::OptionStrategy> {
        use cs_domain::OptionStrategy;

        match s.to_lowercase().as_str() {
            "calendar" | "calendar-spread" => Ok(OptionStrategy::CalendarSpread),
            "iron-butterfly" => Ok(OptionStrategy::IronButterfly),
            "straddle" => Ok(OptionStrategy::Straddle),
            "calendar-straddle" => Ok(OptionStrategy::CalendarStraddle),
            "strangle" => Ok(OptionStrategy::Strangle),
            "butterfly" => Ok(OptionStrategy::Butterfly),
            "condor" => Ok(OptionStrategy::Condor),
            "iron-condor" => Ok(OptionStrategy::IronCondor),
            _ => anyhow::bail!(
                "Invalid strategy: {}. Use calendar, iron-butterfly, straddle, etc.",
                s
            ),
        }
    }

    /// Parse trade direction from string
    fn parse_direction(s: &str) -> Result<cs_domain::TradeDirection> {
        use cs_domain::TradeDirection;

        match s.to_lowercase().as_str() {
            "short" => Ok(TradeDirection::Short),
            "long" => Ok(TradeDirection::Long),
            _ => anyhow::bail!("Invalid direction: {}. Use 'short' or 'long'", s),
        }
    }

    /// Parse date string to NaiveDate
    fn parse_date(s: &str) -> Result<NaiveDate> {
        NaiveDate::parse_from_str(s, "%Y-%m-%d")
            .with_context(|| format!("Invalid date format: {}. Use YYYY-MM-DD", s))
    }
}

impl Default for CampaignConfigBuilder {
    fn default() -> Self {
        Self {
            global: None,
            args: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::campaign::RollDayArg;
    use chrono::NaiveTime;

    fn args() -> CampaignArgs {
        CampaignArgs {
            symbols: vec!["AAPL".into()],
            strategy: "calendar".into(),
            period_policy: None,
            roll_policy: None,
            start: "2025-01-01".into(),
            end: "2025-06-30".into(),
            earnings_file: None,
            entry_time: None,
            exit_time: None,
            entry_days_before: None,
            exit_days_after: None,
            inter_entry_days_after: None,
            inter_exit_days_before: None,
            roll_day: None,
            direction: None,
            output: None,
            output_dir: None,
        }
    }

    fn build(args: CampaignArgs) -> Result<CampaignConfig> {
        CampaignConfigBuilder::from_args(&args)
            .build()
            .map(|(cfg, _)| cfg)
    }

    #[test]
    fn campaign_builder_returns_earnings_source_separately() {
        let (_, default_source) = CampaignConfigBuilder::from_args(&args()).build().unwrap();
        assert!(!default_source.is_file());
        assert_eq!(
            default_source.provider_source(),
            Some(cs_app::EarningsProvider::Nasdaq)
        );

        let file = std::path::PathBuf::from("/tmp/custom_earnings.json");
        let (_, file_source) = CampaignConfigBuilder::from_args(&CampaignArgs {
            earnings_file: Some(file.clone()),
            ..args()
        })
        .build()
        .unwrap();
        assert_eq!(file_source.file_path(), Some(&file));
    }

    /// calendar-straddle failed every session later with "not yet supported"
    #[test]
    fn campaign_rejects_calendar_straddle_before_it_runs() {
        let err = build(CampaignArgs {
            strategy: "calendar-straddle".into(),
            ..args()
        })
        .unwrap_err()
        .to_string();
        assert!(err.contains("calendar-straddle"), "{err}");
        assert!(build(args()).is_ok());
    }

    /// --entry-time, --exit-time and --entry-days-before reach the schedule
    /// (RS-3.5)
    #[test]
    fn campaign_builder_uses_entry_time_flag() {
        let config = build(CampaignArgs {
            entry_time: Some("11:00".into()),
            exit_time: Some("12:00".into()),
            entry_days_before: Some(3),
            ..args()
        })
        .unwrap();

        let at = |h| NaiveTime::from_hms_opt(h, 0, 0).unwrap();
        assert_eq!(
            config.period_policy,
            PeriodPolicy::EarningsOnly {
                timing: TradingPeriodSpec::PreEarnings {
                    entry_days_before: 3,
                    exit_days_before: 1,
                    entry_time: at(11),
                    exit_time: at(12),
                },
            }
        );
        assert_eq!(config.timing.entry_time(), at(11));
        assert_eq!(config.timing.exit_time(), at(12));
    }

    #[test]
    fn inter_earnings_flags_reach_the_policy() {
        let config = build(CampaignArgs {
            period_policy: Some(PeriodPolicyArg::InterEarnings),
            inter_entry_days_after: Some(5),
            inter_exit_days_before: Some(4),
            roll_day: Some(RollDayArg::Wed),
            ..args()
        })
        .unwrap();

        assert_eq!(
            config.period_policy,
            PeriodPolicy::InterEarnings {
                entry_days_after_earnings: 5,
                exit_days_before_earnings: 4,
                roll_policy: RollPolicy::Weekly {
                    roll_day: Weekday::Wed
                },
            }
        );
    }

    /// A flag the policy does not read stops the build
    #[test]
    fn inapplicable_flag_is_an_error() {
        let err = build(CampaignArgs {
            roll_day: Some(RollDayArg::Mon),
            ..args()
        })
        .unwrap_err();
        assert!(err.to_string().contains("--roll-day"), "{err}");

        let err = build(CampaignArgs {
            period_policy: Some(PeriodPolicyArg::InterEarnings),
            roll_policy: Some(RollPolicyArg::Monthly),
            roll_day: Some(RollDayArg::Mon),
            ..args()
        })
        .unwrap_err();
        assert!(err.to_string().contains("--roll-policy monthly"), "{err}");

        assert!(build(CampaignArgs {
            exit_time: Some("25:00".into()),
            ..args()
        })
        .is_err());
    }
}
