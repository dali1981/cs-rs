use chrono::NaiveDate;
use cs_analytics::{InterpolationMode, PricingModel};
use cs_domain::strike_selection::ExpirationCriteria;
use cs_domain::{
    AttributionConfig, ExpirySchedule, FileRulesConfig, FilterCriteria, HedgeConfig, IvRatioBasis,
    MarginConfig, ReturnBasis, StrikeMatchMode, TimingConfig, TradeSelectionCriteria,
    TradingCostConfig, TradingPeriodSpec, TradingRange,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use thiserror::Error;

// Infrastructure config types
mod compose;
mod entry_checks;
mod execution;

pub use compose::{
    build_composed_strategy, build_execution_config, build_strike_selector,
    compose_backtest_dependencies, compose_matrix_dependencies, BacktestDependencies,
};
pub use entry_checks::{EntryChecks, MinEntryCost, MinEntryCostExt};
pub use execution::ExecutionConfig;

/// A configuration the backtest refuses to run. Checked before any data is
/// loaded, so a run either does what its configuration says or stops.
#[derive(Debug, Error, PartialEq)]
pub enum ConfigError {
    /// A legacy filter field could not become a rule because the `[rules]`
    /// section holds a different rule of the same type (RS-1.6).
    #[error(
        "legacy filter `{field}` was not migrated: it asks for {legacy}, but the \
         [rules] section already has {existing}. Remove one of the two."
    )]
    LegacyFilterNotMigrated {
        field: &'static str,
        legacy: String,
        existing: String,
    },
    /// A rule type the engine cannot evaluate (RS-1.8).
    #[error("rule `{rule}` is not implemented: {reason}")]
    RuleNotImplemented {
        rule: &'static str,
        reason: &'static str,
    },
    /// A value outside its allowed range
    #[error("{field} = {value} is invalid: {reason}")]
    InvalidValue {
        field: &'static str,
        value: String,
        reason: &'static str,
    },
    /// An option the chosen strike selection does not read (RS-2.1)
    #[error("{field} = {value} does nothing with {selection:?} selection: {reason}")]
    UnsupportedForSelection {
        field: &'static str,
        value: String,
        selection: SelectionType,
        reason: &'static str,
    },
    /// An option the chosen structure does not support. It used to be
    /// accepted and ignored (RS-1.5).
    #[error("{field} = {value} is not supported for {spread:?}: {reason}")]
    UnsupportedForSpread {
        field: &'static str,
        value: String,
        spread: SpreadType,
        reason: &'static str,
    },
    /// An option unsupported by one or more vehicles in a matrix run.
    #[error("{field} = {value} is not supported for matrix vehicles [{}]: {reason}", vehicles.join(", "))]
    UnsupportedForMatrixVehicles {
        field: &'static str,
        value: String,
        vehicles: Vec<String>,
        reason: &'static str,
    },
    /// Invalid vehicle specification for the selected spread
    #[error("invalid vehicle `{vehicle}`: {reason}")]
    InvalidVehicle { vehicle: String, reason: String },
    /// Invalid expiry schedule configuration
    #[error("invalid expiry schedule: {0}")]
    InvalidExpiries(String),
    /// Invalid hedging configuration
    #[error("invalid hedging config: {0}")]
    InvalidHedging(String),
    /// Invalid attribution configuration
    #[error("invalid attribution config: {0}")]
    InvalidAttribution(String),
    /// Invalid timing configuration
    #[error("timing config error: {0}")]
    Timing(String),
}

#[derive(Debug, Error)]
pub enum TimingSpecError {
    #[error("Invalid {field} time: {hour:02}:{minute:02}")]
    InvalidTime {
        field: &'static str,
        hour: u32,
        minute: u32,
    },
    #[error("Unknown timing strategy: {0}")]
    UnknownStrategy(String),
    #[error("{field} does not apply to {spec} timing, which reads {reads}")]
    UnusedField {
        field: &'static str,
        spec: &'static str,
        reads: &'static str,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BacktestConfig {
    /// DEPRECATED: Retained for backward compatibility with serialized run configs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_dir: Option<PathBuf>,
    /// Backtest start date
    pub start_date: NaiveDate,
    /// Backtest end date
    pub end_date: NaiveDate,
    pub timing: TimingConfig,

    // NEW: Generic timing specification (preferred over spread-specific params)
    /// Timing strategy: PreEarnings, PostEarnings, CrossEarnings, etc.
    #[serde(default)]
    pub timing_strategy: Option<String>,
    /// Entry days before event (for PreEarnings/CrossEarnings)
    #[serde(default)]
    pub entry_days_before: Option<u16>,
    /// Exit days before event (for PreEarnings)
    #[serde(default)]
    pub exit_days_before: Option<u16>,
    /// Days after event to enter (for PostEarnings)
    #[serde(default)]
    pub entry_offset: Option<i16>,
    /// Holding days (for PostEarnings/HoldingPeriod)
    #[serde(default)]
    pub holding_days: Option<u16>,
    /// Exit days after event (for CrossEarnings)
    #[serde(default)]
    pub exit_days_after: Option<u16>,

    pub selection: TradeSelectionCriteria,
    pub spread: SpreadType,
    pub selection_strategy: SelectionType,
    /// Calendar spreads: trade calls or puts (None = calls). Other structures
    /// fix their own legs and reject it.
    #[serde(default)]
    pub option_type: Option<cs_domain::CallPut>,
    pub symbols: Option<Vec<String>>,
    pub min_market_cap: Option<u64>,
    pub parallel: bool,
    /// Pricing IV interpolation model
    #[serde(default)]
    pub pricing_model: PricingModel,
    /// How a leg takes its price from the chain: legacy, or by chain density
    #[serde(default)]
    pub fill_policy: cs_domain::FillPolicy,
    /// Opt-in condition-tagged pricing policies (default: Error / Off / Allow)
    #[serde(default)]
    pub condition_pricing: cs_domain::ConditionPricingConfig,
    /// Target delta for delta strategies (default: 0.50)
    #[serde(default = "default_target_delta")]
    pub target_delta: f64,
    /// Delta range for scanning strategies (min, max)
    #[serde(default = "default_delta_range")]
    pub delta_range: (f64, f64),
    /// Number of steps for delta scanning
    #[serde(default = "default_delta_scan_steps")]
    pub delta_scan_steps: usize,
    /// Volatility interpolation mode (linear or svi)
    #[serde(default)]
    pub vol_model: InterpolationMode,
    /// Strike matching mode for calendar/diagonal spreads
    #[serde(default)]
    pub strike_match_mode: StrikeMatchMode,
    /// Maximum allowed IV at entry (filters out trades with unreliable pricing)
    /// Set to None to disable filtering. Common values: 1.5 (150%), 2.0 (200%)
    #[serde(default)]
    pub max_entry_iv: Option<f64>,
    /// Maximum IV any priced leg may have at entry (a data-quality guard: a leg whose IV is
    /// probably a bad fit drops the trade). When unset it takes `max_entry_iv` (ADR-0007)
    #[serde(default)]
    pub max_leg_iv: Option<f64>,
    /// Wing width for iron butterfly strategy (in dollars)
    #[serde(default = "default_wing_width")]
    pub wing_width: f64,
    /// Straddle: Entry N trading days before earnings (default: 5)
    #[serde(default = "default_straddle_entry_days")]
    pub straddle_entry_days: usize,
    /// Straddle: Exit N trading days before earnings (default: 1)
    #[serde(default = "default_straddle_exit_days")]
    pub straddle_exit_days: usize,
    /// Minimum daily option notional: sum(all option volumes for day) × 100 × stock_price
    /// Measures total dollar liquidity in options traded that day
    /// None = no filter, Some(100000.0) = $100k minimum daily option activity
    #[serde(default)]
    pub min_notional: Option<f64>,
    /// Oldest option bar the as-of lookups use as a current price, in
    /// minutes from the bar's close to the entry or exit time (RS-6.2)
    #[serde(default = "default_max_option_bar_age_minutes")]
    pub max_option_bar_age_minutes: u32,
    /// Structure-agnostic named expiry rules (decoupled from leg side).
    /// When absent, derived from legacy `[selection]` DTE fields.
    #[serde(default)]
    pub expiries: Option<ExpirySchedule>,
    /// Straddle: Minimum entry price (total debit paid for call + put)
    #[serde(default)]
    pub min_entry_price: Option<f64>,
    /// Thresholds a priced trade must clear before it is simulated
    #[serde(default)]
    pub entry_checks: EntryChecks,
    /// Straddle: Maximum entry price (caps max loss exposure)
    #[serde(default)]
    pub max_entry_price: Option<f64>,
    /// Post-earnings straddle: holding period in trading days (default: 5)
    #[serde(default = "default_post_earnings_holding_days")]
    pub post_earnings_holding_days: usize,
    /// Delta hedging configuration
    #[serde(default)]
    pub hedge_config: HedgeConfig,
    /// P&L attribution configuration (optional)
    #[serde(default)]
    pub attribution_config: Option<AttributionConfig>,
    /// Trading costs configuration (slippage + commission)
    #[serde(default)]
    pub trading_costs: TradingCostConfig,
    /// Entry rules configuration (filters trades before/during execution)
    #[serde(default)]
    pub rules: FileRulesConfig,
    /// Return denominator used for capital-weighted metrics
    #[serde(default)]
    pub return_basis: ReturnBasis,
    /// Margin & buying power configuration (IBKR-like)
    #[serde(default)]
    pub margin: MarginConfig,
    /// Whether to capture exact daily mark-to-market option snapshots (default: false)
    #[serde(default)]
    pub capture_daily_marks: bool,
}

fn default_wing_width() -> f64 {
    10.0
}

fn default_max_option_bar_age_minutes() -> u32 {
    cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES
}

fn default_post_earnings_holding_days() -> usize {
    5 // 1 trading week
}

fn default_straddle_entry_days() -> usize {
    5
}

fn default_straddle_exit_days() -> usize {
    1
}

fn default_target_delta() -> f64 {
    0.50
}

fn default_delta_range() -> (f64, f64) {
    (0.25, 0.75)
}

fn default_delta_scan_steps() -> usize {
    5
}

/// Trade structure - WHAT to trade
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SpreadType {
    #[default]
    Calendar,
    /// Iron butterfly (short): sell ATM straddle + buy OTM wings (credit)
    #[serde(rename = "iron-butterfly")]
    IronButterfly,
    /// Long iron butterfly: buy ATM straddle + sell OTM wings (debit)
    #[serde(rename = "long-iron-butterfly")]
    LongIronButterfly,
    Straddle,
    /// Short straddle: sell ATM call + sell ATM put
    #[serde(rename = "short-straddle")]
    ShortStraddle,
    /// Calendar straddle: short near-term straddle + long far-term straddle
    #[serde(rename = "calendar-straddle")]
    CalendarStraddle,
    /// Post-earnings straddle: enter day after earnings, hold for ~1 week
    #[serde(rename = "post-earnings-straddle")]
    PostEarningsStraddle,
}

impl SpreadType {
    pub fn from_string(s: &str) -> Self {
        match s.to_lowercase().replace('-', "_").as_str() {
            "iron_butterfly" | "ironbutterfly" | "butterfly" | "short_iron_butterfly" => {
                SpreadType::IronButterfly
            }
            "long_iron_butterfly" | "longironbutterfly" | "reverse_butterfly" => {
                SpreadType::LongIronButterfly
            }
            "straddle" | "long_straddle" => SpreadType::Straddle,
            "short_straddle" | "shortstraddle" => SpreadType::ShortStraddle,
            "calendar_straddle" | "calendarstraddle" => SpreadType::CalendarStraddle,
            "post_earnings_straddle" | "postearningstraddle" | "post_straddle" => {
                SpreadType::PostEarningsStraddle
            }
            _ => SpreadType::Calendar,
        }
    }
}

/// Selection method - HOW to select strikes/expirations
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SelectionType {
    #[default]
    #[serde(rename = "atm")]
    ATM,
    /// Fixed delta strategy (uses target_delta)
    Delta,
    /// Scanning delta strategy (scans delta_range for best opportunity)
    #[serde(rename = "delta-scan")]
    DeltaScan,
}

impl SelectionType {
    pub fn from_string(s: &str) -> Self {
        match s.to_lowercase().replace('-', "_").as_str() {
            "delta" => SelectionType::Delta,
            "delta_scan" | "deltascan" => SelectionType::DeltaScan,
            _ => SelectionType::ATM,
        }
    }
}

impl Default for BacktestConfig {
    fn default() -> Self {
        Self {
            data_dir: None,
            // Default to 2020-01-01 to 2020-12-31 (will be overridden by CLI)
            start_date: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2020, 12, 31).unwrap(),
            timing: TimingConfig::default(),
            // Generic timing fields (None = use legacy spread-specific params)
            timing_strategy: None,
            entry_days_before: None,
            exit_days_before: None,
            entry_offset: None,
            holding_days: None,
            exit_days_after: None,
            selection: TradeSelectionCriteria::default(),
            spread: SpreadType::Calendar,
            selection_strategy: SelectionType::ATM,
            option_type: None,
            symbols: None,
            min_market_cap: None,
            parallel: true,
            pricing_model: PricingModel::default(),
            fill_policy: cs_domain::FillPolicy::default(),
            condition_pricing: cs_domain::ConditionPricingConfig::default(),
            target_delta: default_target_delta(),
            delta_range: default_delta_range(),
            delta_scan_steps: default_delta_scan_steps(),
            vol_model: InterpolationMode::default(),
            strike_match_mode: StrikeMatchMode::default(),
            max_entry_iv: None, // No filtering by default
            max_leg_iv: None,
            wing_width: default_wing_width(),
            straddle_entry_days: default_straddle_entry_days(),
            straddle_exit_days: default_straddle_exit_days(),
            min_notional: None, // No filtering by default
            max_option_bar_age_minutes: default_max_option_bar_age_minutes(),
            expiries: None,
            min_entry_price: None, // No filtering by default
            entry_checks: EntryChecks::default(),
            max_entry_price: None, // No filtering by default
            post_earnings_holding_days: default_post_earnings_holding_days(),
            hedge_config: HedgeConfig::default(), // No hedging by default
            attribution_config: None,             // No attribution by default
            trading_costs: TradingCostConfig::default(), // No costs by default (explicit opt-in)
            rules: FileRulesConfig::default(),    // No entry rules by default
            return_basis: ReturnBasis::default(),
            margin: MarginConfig::default(),
            capture_daily_marks: false,
        }
    }
}

impl BacktestConfig {
    /// Extract TradingRange (when to initiate trades)
    pub fn trading_range(&self) -> TradingRange {
        TradingRange::new(self.start_date, self.end_date)
    }

    /// Extract ExecutionConfig (runtime)
    pub fn execution(&self) -> ExecutionConfig {
        ExecutionConfig {
            parallel: self.parallel,
        }
    }

    /// Extract FilterCriteria (event/trade filtering)
    pub fn filter_criteria(&self) -> FilterCriteria {
        FilterCriteria {
            symbols: self.symbols.clone(),
            min_market_cap: self.min_market_cap,
            max_entry_iv: self.max_entry_iv,
            min_notional: self.min_notional,
            min_entry_price: self.min_entry_price,
            max_entry_price: self.max_entry_price,
            min_iv_ratio: self.selection.min_iv_ratio,
        }
    }

    /// Check the configuration before a run. Every entry point calls this
    /// (the CLI before loading data, `BacktestUseCase::execute` before
    /// trading), so a setting is either applied or the run stops.
    pub fn validate(&self) -> Result<(), ConfigError> {
        self.validate_inner(true)
    }

    /// Validate configuration for `cs matrix`, which supports multi-vehicle runs
    /// and daily P&L attribution on unhedged vehicles without applying unused
    /// single-spread TOML checks (`selection_type`, `vol_model`, `option_type`,
    /// `wing_width`). Rejects `min_iv_ratio` with `traded-legs` basis because
    /// matrix mode does not enforce per-vehicle traded-legs IV ratio filters.
    pub fn validate_for_matrix(&self) -> Result<(), ConfigError> {
        self.validate_inner(false)
    }

    /// Validate configuration for `cs matrix` against the requested vehicles,
    /// rejecting delta selection when any non-calendar vehicle is present.
    pub fn validate_for_matrix_vehicles(
        &self,
        vehicles: &[cs_strategy::VehicleSpec],
    ) -> Result<(), ConfigError> {
        self.validate_for_matrix()?;
        if self.selection_strategy != SelectionType::ATM {
            let unsupported: Vec<String> = vehicles
                .iter()
                .filter(|v| v.kind != cs_domain::StructureKind::Calendar)
                .map(|v| v.id.clone())
                .collect();
            if !unsupported.is_empty() {
                return Err(ConfigError::UnsupportedForMatrixVehicles {
                    field: "selection_type",
                    value: format!("{:?}", self.selection_strategy),
                    vehicles: unsupported,
                    reason: "only calendar vehicles select strikes by delta; \
                             set selection_type = \"atm\" or use --wing-delta for OTM wings",
                });
            }
        }
        Ok(())
    }

    /// Resolved expiry schedule: explicit `[expiries]` when set, otherwise a
    /// neutral two-slot chain (`e0` → `e1`) mapped from legacy `[selection]`.
    pub fn expiry_schedule(&self) -> ExpirySchedule {
        self.expiries.clone().unwrap_or_else(|| {
            ExpirySchedule::from_legacy_criteria(&ExpirationCriteria::from(&self.selection))
        })
    }

    fn validate_inner(&self, enforce_single_spread_rules: bool) -> Result<(), ConfigError> {
        self.build_rules_config()?;

        if self.selection.min_exit_dte < 0 {
            return Err(ConfigError::InvalidValue {
                field: "selection.min_exit_dte",
                value: self.selection.min_exit_dte.to_string(),
                reason: "remaining maturity at exit cannot be negative",
            });
        }

        if let Err(reason) = self.expiry_schedule().validate() {
            return Err(ConfigError::InvalidExpiries(reason));
        }

        cs_domain::RehedgePolicy::for_config(&self.hedge_config)
            .map_err(|e| ConfigError::InvalidHedging(e.to_string()))?;

        if self.max_option_bar_age_minutes == 0 {
            return Err(ConfigError::InvalidValue {
                field: "max_option_bar_age_minutes",
                value: "0".into(),
                reason: "no option bar is 0 minutes old; the window must be at least 1",
            });
        }

        for (key, min) in self.entry_checks.min_entry_cost.entries() {
            if min.is_sign_negative() {
                return Err(ConfigError::InvalidValue {
                    field: "entry_checks.min_entry_cost",
                    value: format!("{key} = {min}"),
                    reason: "a minimum premium cannot be negative",
                });
            }
        }

        if enforce_single_spread_rules {
            // Only calendars select strikes by delta: every other structure's
            // selector falls back to ATM, and a straddle run with
            // --selection delta returned the ATM run unchanged (RS-1.5)
            if self.spread != SpreadType::Calendar && self.selection_strategy != SelectionType::ATM
            {
                return Err(ConfigError::UnsupportedForSpread {
                    field: "selection_type",
                    value: format!("{:?}", self.selection_strategy),
                    spread: self.spread,
                    reason: "only calendar spreads select strikes by delta; \
                             the other structures always trade the ATM strike",
                });
            }

            // The traded legs' ratio exists for calendars only; the ATM 7/30
            // basis applies to every structure (RS-1.7)
            if self.selection.min_iv_ratio_basis == IvRatioBasis::TradedLegs
                && self.spread != SpreadType::Calendar
            {
                return Err(ConfigError::UnsupportedForSpread {
                    field: "min_iv_ratio_basis",
                    value: "traded-legs".into(),
                    spread: self.spread,
                    reason: "only calendar spreads test min_iv_ratio on the traded legs; \
                             use atm-7-30",
                });
            }
        } else if self.selection.min_iv_ratio.is_some()
            && self.selection.min_iv_ratio_basis == IvRatioBasis::TradedLegs
        {
            return Err(ConfigError::InvalidValue {
                field: "selection.min_iv_ratio_basis",
                value: "traded-legs".into(),
                reason: "matrix mode does not enforce per-vehicle traded-legs min_iv_ratio; \
                         use atm-7-30 or remove min_iv_ratio",
            });
        }

        // Attribution requires hedging to be enabled in config (`--hedge`) for
        // single-spread runs. Once hedging is enabled, daily P&L attribution runs
        // mechanically on every executed trade—both hedged (`rehedge_count > 0`)
        // and unhedged (`rehedge_count == 0`, hedge shares = 0). Matrix mode
        // allows attribution on unhedged vehicles.
        if let Some(attr) = self.attribution_config.as_ref().filter(|a| a.enabled) {
            if enforce_single_spread_rules && !self.hedge_config.is_enabled() {
                return Err(ConfigError::InvalidValue {
                    field: "attribution",
                    value: "enabled".into(),
                    reason: "attribution decomposes hedged P&L; enable hedging too",
                });
            }
            if attr.snapshot_times.eastern_times().is_err() {
                return Err(ConfigError::InvalidValue {
                    field: "attribution.snapshot_times",
                    value: format!("{:?}", attr.snapshot_times),
                    reason: "invalid Eastern Time hour/minute for attribution snapshot clock",
                });
            }
            attr.validate().map_err(ConfigError::InvalidAttribution)?;
        }

        // Only the delta selectors read a vol slice between quotes (RS-2.1)
        if self.vol_model == InterpolationMode::SVI && self.selection_strategy == SelectionType::ATM
        {
            return Err(ConfigError::UnsupportedForSelection {
                field: "vol_model",
                value: "svi".into(),
                selection: self.selection_strategy,
                reason: "vol_model applies to delta and delta-scan selection; \
                         ATM selection reads no vol slice",
            });
        }

        if enforce_single_spread_rules {
            // --option-type used to be parsed and never read (RS-1.4); a calendar
            // now trades it, and a structure that fixes its own legs rejects it
            if let Some(option_type) = self.option_type {
                if self.spread != SpreadType::Calendar {
                    return Err(ConfigError::UnsupportedForSpread {
                        field: "option_type",
                        value: format!("{option_type:?}"),
                        spread: self.spread,
                        reason: "only calendar spreads trade a single option type; \
                                 the other structures fix their own legs",
                    });
                }
            }
        }

        Ok(())
    }

    /// Build the run's rules: the `[rules]` section plus every legacy filter
    /// field, migrated into a rule of its type.
    ///
    /// RS-1.6: migration used to run only for a tier with no `[rules]` entries,
    /// so a single `[[rules.market]]` entry silently dropped `min_iv_ratio`,
    /// `max_entry_iv` and `min_notional` (and a `[[rules.event]]` or
    /// `[[rules.trade]]` entry did the same to its tier). Keep this invariant
    /// when adding or migrating a legacy field: every legacy filter becomes a
    /// rule, or the run stops with [`ConfigError::LegacyFilterNotMigrated`].
    /// Never skip one silently.
    ///
    /// | legacy field | rule |
    /// |---|---|
    /// | `symbols` | event `symbols` |
    /// | `min_market_cap` | event `min_market_cap` |
    /// | `max_entry_iv` | market `max_entry_iv` |
    /// | `selection.min_iv_ratio`, basis `atm-7-30` | market `min_iv_ratio`, ATM 7 and 30 DTE |
    /// | `selection.min_iv_ratio`, basis `traded-legs` | none: the calendar's post-trade filter |
    /// | `min_notional` | market `min_notional` (not implemented: an error) |
    /// | `min_entry_price`, `max_entry_price` | trade `entry_price_range` |
    ///
    /// The same rule already in `[rules]` counts as migrated; a different rule
    /// of the same type is not migrated and is an error.
    pub fn build_rules_config(&self) -> Result<cs_domain::RulesConfig, ConfigError> {
        use cs_domain::{EventRule, MarketRule, RulesConfig, TradeRule};

        let mut config = RulesConfig::default().apply_file(self.rules.clone());

        // Event tier
        if let Some(symbols) = self.symbols.as_ref().filter(|s| !s.is_empty()) {
            let rule = EventRule::Symbols {
                include: symbols.clone(),
            };
            migrate_rule(&mut config.event, "symbols", rule, EventRule::name)?;
        }
        if let Some(min_cap) = self.min_market_cap {
            let rule = EventRule::MinMarketCap { threshold: min_cap };
            migrate_rule(&mut config.event, "min_market_cap", rule, EventRule::name)?;
        }

        // Market tier
        if let Some(max_iv) = self.max_entry_iv {
            let rule = MarketRule::MaxEntryIv { threshold: max_iv };
            migrate_rule(&mut config.market, "max_entry_iv", rule, MarketRule::name)?;
        }
        // The traded-legs basis is not a market rule: calendars apply it to
        // the priced trade (`TradeStrategy::apply_filter`, RS-1.7)
        let min_iv_ratio = match self.selection.min_iv_ratio_basis {
            IvRatioBasis::Atm7Over30 => self.selection.min_iv_ratio,
            IvRatioBasis::TradedLegs => None,
        };
        if let Some(min_ratio) = min_iv_ratio {
            let rule = MarketRule::MinIvRatio {
                short_dte: 7,
                long_dte: 30,
                threshold: min_ratio,
            };
            migrate_rule(&mut config.market, "min_iv_ratio", rule, MarketRule::name)?;
        }
        if let Some(min_notional) = self.min_notional {
            let rule = MarketRule::MinNotional {
                threshold: min_notional,
            };
            migrate_rule(&mut config.market, "min_notional", rule, MarketRule::name)?;
        }

        // Trade tier
        if self.min_entry_price.is_some() || self.max_entry_price.is_some() {
            let rule = TradeRule::EntryPriceRange {
                min: self.min_entry_price,
                max: self.max_entry_price,
            };
            migrate_rule(
                &mut config.trade,
                "min_entry_price/max_entry_price",
                rule,
                TradeRule::name,
            )?;
        }

        reject_unimplemented_rules(&config)?;
        Ok(config)
    }

    /// Build TradingPeriodSpec based on config
    ///
    /// Priority order (for backward compatibility):
    /// 1. NEW PATH: Use generic timing_strategy if provided
    /// 2. LEGACY PATH: Convert spread-specific params to timing spec
    pub fn timing_spec(&self) -> Result<TradingPeriodSpec, TimingSpecError> {
        use chrono::NaiveTime;

        // Helper to get entry/exit times from config
        let entry_time =
            NaiveTime::from_hms_opt(self.timing.entry_hour, self.timing.entry_minute, 0).ok_or(
                TimingSpecError::InvalidTime {
                    field: "entry_time",
                    hour: self.timing.entry_hour,
                    minute: self.timing.entry_minute,
                },
            )?;
        let exit_time = NaiveTime::from_hms_opt(self.timing.exit_hour, self.timing.exit_minute, 0)
            .ok_or(TimingSpecError::InvalidTime {
                field: "exit_time",
                hour: self.timing.exit_hour,
                minute: self.timing.exit_minute,
            })?;

        // The timing kind: named by timing_strategy, or implied by the spread.
        // The day fields apply with or without a named strategy; they used to
        // be read only with one, and the fallback hard-coded 1, 1 and 0
        // (RS-2.7). A field the kind does not read stops the run.
        let kind = match self.timing_strategy.as_deref() {
            Some("PreEarnings") => "PreEarnings",
            Some("PostEarnings") => "PostEarnings",
            Some("CrossEarnings") => "CrossEarnings",
            Some(other) => return Err(TimingSpecError::UnknownStrategy(other.to_string())),
            None => match self.spread {
                SpreadType::Straddle | SpreadType::ShortStraddle => "PreEarnings",
                SpreadType::PostEarningsStraddle => "PostEarnings",
                SpreadType::Calendar
                | SpreadType::IronButterfly
                | SpreadType::LongIronButterfly
                | SpreadType::CalendarStraddle => "CrossEarnings",
            },
        };
        let named = self.timing_strategy.is_some();

        Ok(match kind {
            "PreEarnings" => {
                self.reject_unused_timing_fields(
                    kind,
                    "entry_days_before and exit_days_before",
                    &["entry_offset", "holding_days", "exit_days_after"],
                )?;
                // Without a named strategy the straddle's own day counts are
                // the defaults
                let (entry_default, exit_default) = if named {
                    (5, 1)
                } else {
                    (
                        self.straddle_entry_days as u16,
                        self.straddle_exit_days as u16,
                    )
                };
                TradingPeriodSpec::PreEarnings {
                    entry_days_before: self.entry_days_before.unwrap_or(entry_default),
                    exit_days_before: self.exit_days_before.unwrap_or(exit_default),
                    entry_time,
                    exit_time,
                }
            }
            "PostEarnings" => {
                self.reject_unused_timing_fields(
                    kind,
                    "entry_offset and holding_days",
                    &["entry_days_before", "exit_days_before", "exit_days_after"],
                )?;
                let holding_default = if named {
                    5
                } else {
                    self.post_earnings_holding_days as u16
                };
                TradingPeriodSpec::PostEarnings {
                    entry_offset: self.entry_offset.unwrap_or(0),
                    holding_days: self.holding_days.unwrap_or(holding_default),
                    entry_time,
                    exit_time,
                }
            }
            _ => {
                self.reject_unused_timing_fields(
                    kind,
                    "entry_days_before and exit_days_after",
                    &["exit_days_before", "entry_offset", "holding_days"],
                )?;
                TradingPeriodSpec::CrossEarnings {
                    entry_days_before: self.entry_days_before.unwrap_or(1),
                    exit_days_after: self.exit_days_after.unwrap_or(1),
                    entry_time,
                    exit_time,
                }
            }
        })
    }

    /// The generic day fields that `spec` does not read must be unset
    fn reject_unused_timing_fields(
        &self,
        spec: &'static str,
        reads: &'static str,
        unused: &[&'static str],
    ) -> Result<(), TimingSpecError> {
        for &field in unused {
            let set = match field {
                "entry_days_before" => self.entry_days_before.is_some(),
                "exit_days_before" => self.exit_days_before.is_some(),
                "entry_offset" => self.entry_offset.is_some(),
                "holding_days" => self.holding_days.is_some(),
                "exit_days_after" => self.exit_days_after.is_some(),
                _ => false,
            };
            if set {
                return Err(TimingSpecError::UnusedField { field, spec, reads });
            }
        }
        Ok(())
    }
}

/// Add a rule migrated from the legacy field `field`, unless the tier already
/// holds that exact rule. A different rule of the same type is a conflict the
/// run must not resolve silently (RS-1.6).
fn migrate_rule<R: PartialEq + std::fmt::Debug>(
    rules: &mut Vec<R>,
    field: &'static str,
    rule: R,
    name: fn(&R) -> &'static str,
) -> Result<(), ConfigError> {
    match rules.iter().find(|r| name(r) == name(&rule)) {
        None => {
            rules.push(rule);
            Ok(())
        }
        Some(existing) if *existing == rule => Ok(()),
        Some(existing) => Err(ConfigError::LegacyFilterNotMigrated {
            field,
            legacy: format!("{rule:?}"),
            existing: format!("{existing:?}"),
        }),
    }
}

/// Market rules the evaluator cannot compute stop the run at start-up instead
/// of passing every event (RS-1.8).
fn reject_unimplemented_rules(config: &cs_domain::RulesConfig) -> Result<(), ConfigError> {
    use cs_domain::MarketRule;

    for rule in &config.market {
        match rule {
            MarketRule::IvVsHv { .. } => {
                return Err(ConfigError::RuleNotImplemented {
                    rule: "iv_vs_hv",
                    reason: "market rules have no historical-volatility input",
                })
            }
            MarketRule::MinNotional { .. } => {
                return Err(ConfigError::RuleNotImplemented {
                    rule: "min_notional",
                    reason: "market rules have no option-volume input",
                })
            }
            MarketRule::IvSlope { .. }
            | MarketRule::MaxEntryIv { .. }
            | MarketRule::MinIvRatio { .. } => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_rejects_negative_min_exit_dte() {
        let mut config = BacktestConfig::default();
        config.selection.min_exit_dte = -1;
        assert!(matches!(
            config.validate(),
            Err(ConfigError::InvalidValue {
                field: "selection.min_exit_dte",
                ..
            })
        ));
    }

    #[test]
    fn validate_for_matrix_skips_unused_single_spread_checks_while_validate_keeps_them() {
        let mut config = BacktestConfig::default();
        config.spread = SpreadType::Straddle;
        config.selection_strategy = SelectionType::Delta;
        config.selection.min_iv_ratio_basis = IvRatioBasis::TradedLegs;
        config.option_type = Some(cs_domain::CallPut::Put);
        config.attribution_config = Some(cs_domain::AttributionConfig {
            enabled: true,
            ..Default::default()
        });

        assert!(config.validate().is_err());
        assert!(config.validate_for_matrix().is_ok());

        config.selection.min_exit_dte = -1;
        assert!(matches!(
            config.validate_for_matrix(),
            Err(ConfigError::InvalidValue {
                field: "selection.min_exit_dte",
                ..
            })
        ));
    }

    #[test]
    fn validate_for_matrix_rejects_svi_with_atm() {
        let config = BacktestConfig {
            vol_model: InterpolationMode::SVI,
            selection_strategy: SelectionType::ATM,
            ..BacktestConfig::default()
        };
        assert!(matches!(
            config.validate_for_matrix(),
            Err(ConfigError::UnsupportedForSelection {
                field: "vol_model",
                ..
            })
        ));
    }

    #[test]
    fn validate_for_matrix_vehicles_rejects_delta_for_non_calendars() {
        let wing = cs_domain::WingWidthSpec::pct_of_spot(0.05).unwrap();
        let cal_call = cs_strategy::VehicleSpec::parse("calendar-call", wing).unwrap();
        let cal_put = cs_strategy::VehicleSpec::parse("calendar-put", wing).unwrap();
        let straddle = cs_strategy::VehicleSpec::parse("straddle-long", wing).unwrap();

        let delta_cfg = BacktestConfig {
            selection_strategy: SelectionType::Delta,
            ..BacktestConfig::default()
        };
        assert!(delta_cfg
            .validate_for_matrix_vehicles(&[cal_call.clone(), cal_put])
            .is_ok());
        assert!(matches!(
            delta_cfg.validate_for_matrix_vehicles(&[straddle, cal_call]),
            Err(ConfigError::UnsupportedForMatrixVehicles {
                field: "selection_type",
                ..
            })
        ));
    }

    #[test]
    fn validate_for_matrix_rejects_traded_legs_min_iv_ratio() {
        let mut config = BacktestConfig::default();
        config.selection.min_iv_ratio = Some(1.25);
        config.selection.min_iv_ratio_basis = IvRatioBasis::TradedLegs;
        assert!(matches!(
            config.validate_for_matrix(),
            Err(ConfigError::InvalidValue {
                field: "selection.min_iv_ratio_basis",
                ..
            })
        ));

        config.selection.min_iv_ratio_basis = IvRatioBasis::Atm7Over30;
        assert!(config.validate_for_matrix().is_ok());
    }

    #[test]
    fn test_backtest_config_default() {
        let config = BacktestConfig::default();
        assert!(config.parallel);
        assert!(matches!(config.spread, SpreadType::Calendar));
        assert!(matches!(config.selection_strategy, SelectionType::ATM));
    }

    #[test]
    fn test_backtest_config_serialization() {
        let config = BacktestConfig::default();
        let json = serde_json::to_string(&config).unwrap();
        let deserialized: BacktestConfig = serde_json::from_str(&json).unwrap();

        assert_eq!(config.parallel, deserialized.parallel);
    }

    fn with_file_market_rules(rules: Vec<cs_domain::MarketRule>) -> BacktestConfig {
        BacktestConfig {
            rules: FileRulesConfig {
                market: Some(rules),
                ..FileRulesConfig::default()
            },
            ..BacktestConfig::default()
        }
    }

    fn iv_slope() -> cs_domain::MarketRule {
        cs_domain::MarketRule::IvSlope {
            short_dte: 7,
            long_dte: 20,
            threshold_pp: 0.05,
        }
    }

    #[test]
    fn legacy_min_iv_ratio_survives_file_rules() {
        let mut config = with_file_market_rules(vec![iv_slope()]);
        config.selection.min_iv_ratio = Some(1.5);

        let rules = config.build_rules_config().unwrap();

        assert_eq!(rules.market.len(), 2);
        assert!(rules.market.contains(&cs_domain::MarketRule::MinIvRatio {
            short_dte: 7,
            long_dte: 30,
            threshold: 1.5,
        }));
    }

    #[test]
    fn legacy_event_and_trade_filters_survive_file_rules() {
        let mut config = BacktestConfig {
            rules: FileRulesConfig {
                event: Some(vec![cs_domain::EventRule::Symbols {
                    include: vec!["AAPL".into()],
                }]),
                trade: Some(Vec::new()),
                market: None,
            },
            ..BacktestConfig::default()
        };
        config.min_market_cap = Some(5_000_000_000);
        config.min_entry_price = Some(0.5);

        let rules = config.build_rules_config().unwrap();

        assert_eq!(rules.event.len(), 2);
        assert!(rules.event.contains(&cs_domain::EventRule::MinMarketCap {
            threshold: 5_000_000_000
        }));
        assert_eq!(
            rules.trade,
            vec![cs_domain::TradeRule::EntryPriceRange {
                min: Some(0.5),
                max: None
            }]
        );
    }

    #[test]
    fn legacy_filter_equal_to_file_rule_is_migrated_once() {
        let mut config =
            with_file_market_rules(vec![cs_domain::MarketRule::MaxEntryIv { threshold: 1.5 }]);
        config.max_entry_iv = Some(1.5);

        let rules = config.build_rules_config().unwrap();

        assert_eq!(rules.market.len(), 1);
    }

    #[test]
    fn legacy_filter_conflicting_with_file_rule_is_not_migrated() {
        let mut config =
            with_file_market_rules(vec![cs_domain::MarketRule::MaxEntryIv { threshold: 1.5 }]);
        config.max_entry_iv = Some(0.5);

        let err = config.build_rules_config().unwrap_err();

        assert!(matches!(
            err,
            ConfigError::LegacyFilterNotMigrated {
                field: "max_entry_iv",
                ..
            }
        ));
    }

    #[test]
    fn delta_selection_rejected_for_straddle() {
        for selection_strategy in [SelectionType::Delta, SelectionType::DeltaScan] {
            let config = BacktestConfig {
                spread: SpreadType::Straddle,
                selection_strategy,
                ..BacktestConfig::default()
            };
            assert!(matches!(
                config.validate(),
                Err(ConfigError::UnsupportedForSpread {
                    field: "selection_type",
                    spread: SpreadType::Straddle,
                    ..
                })
            ));
        }
    }

    #[test]
    fn delta_selection_accepted_for_calendar() {
        let config = BacktestConfig {
            spread: SpreadType::Calendar,
            selection_strategy: SelectionType::Delta,
            ..BacktestConfig::default()
        };
        assert_eq!(config.validate(), Ok(()));
    }

    #[test]
    fn option_type_rejected_outside_calendars() {
        let config = BacktestConfig {
            spread: SpreadType::IronButterfly,
            option_type: Some(cs_domain::CallPut::Put),
            ..BacktestConfig::default()
        };
        assert!(matches!(
            config.validate(),
            Err(ConfigError::UnsupportedForSpread {
                field: "option_type",
                ..
            })
        ));

        let config = BacktestConfig {
            option_type: Some(cs_domain::CallPut::Put),
            ..BacktestConfig::default()
        };
        assert_eq!(config.validate(), Ok(()));
    }

    fn with_min_iv_ratio(spread: SpreadType, basis: IvRatioBasis) -> BacktestConfig {
        let mut config = BacktestConfig {
            spread,
            ..BacktestConfig::default()
        };
        config.selection.min_iv_ratio = Some(1.3);
        config.selection.min_iv_ratio_basis = basis;
        config
    }

    #[test]
    fn atm_7_30_basis_is_the_default_and_a_market_rule() {
        assert_eq!(
            TradeSelectionCriteria::default().min_iv_ratio_basis,
            IvRatioBasis::Atm7Over30
        );
        for spread in [SpreadType::Calendar, SpreadType::Straddle] {
            let config = with_min_iv_ratio(spread, IvRatioBasis::Atm7Over30);
            assert_eq!(config.validate(), Ok(()));
            assert_eq!(
                config.build_rules_config().unwrap().market,
                vec![cs_domain::MarketRule::MinIvRatio {
                    short_dte: 7,
                    long_dte: 30,
                    threshold: 1.3,
                }]
            );
        }
    }

    #[test]
    fn traded_legs_basis_is_not_a_market_rule() {
        let config = with_min_iv_ratio(SpreadType::Calendar, IvRatioBasis::TradedLegs);
        assert_eq!(config.validate(), Ok(()));
        assert!(config.build_rules_config().unwrap().market.is_empty());
    }

    #[test]
    fn traded_legs_basis_rejected_outside_calendars() {
        for spread in [
            SpreadType::Straddle,
            SpreadType::IronButterfly,
            SpreadType::CalendarStraddle,
        ] {
            let config = with_min_iv_ratio(spread, IvRatioBasis::TradedLegs);
            assert!(matches!(
                config.validate(),
                Err(ConfigError::UnsupportedForSpread {
                    field: "min_iv_ratio_basis",
                    ..
                })
            ));
        }
    }

    #[test]
    fn negative_min_entry_cost_is_rejected() {
        let mut config = BacktestConfig::default();
        config.entry_checks.min_entry_cost.calendar = rust_decimal::Decimal::new(-1, 2);
        assert!(matches!(
            config.validate(),
            Err(ConfigError::InvalidValue {
                field: "entry_checks.min_entry_cost",
                ..
            })
        ));
    }

    #[test]
    fn svi_vol_model_needs_delta_selection() {
        let config = BacktestConfig {
            vol_model: InterpolationMode::SVI,
            ..BacktestConfig::default()
        };
        assert!(matches!(
            config.validate(),
            Err(ConfigError::UnsupportedForSelection {
                field: "vol_model",
                ..
            })
        ));

        let config = BacktestConfig {
            vol_model: InterpolationMode::SVI,
            selection_strategy: SelectionType::Delta,
            ..BacktestConfig::default()
        };
        assert_eq!(config.validate(), Ok(()));
    }

    /// current-iv reads the minute snapshot at the check and historical-iv
    /// the days before it since RS-3.6, so both are accepted again
    #[test]
    fn iv_delta_modes_are_accepted() {
        use cs_domain::{DeltaComputation, HedgeStrategy};
        for delta_computation in [
            DeltaComputation::CurrentMarketIV { _marker: () },
            DeltaComputation::HistoricalAverageIV {
                lookback_days: 20,
                _marker: (),
            },
        ] {
            let mut config = BacktestConfig::default();
            config.hedge_config.strategy = HedgeStrategy::TimeBased {
                interval: chrono::Duration::hours(4),
            };
            config.hedge_config.delta_computation = delta_computation;
            assert_eq!(config.validate(), Ok(()));
        }
    }

    #[test]
    fn current_hv_delta_mode_is_accepted() {
        use cs_domain::{DeltaComputation, HedgeStrategy};
        let mut config = BacktestConfig::default();
        config.hedge_config.strategy = HedgeStrategy::TimeBased {
            interval: chrono::Duration::hours(4),
        };
        config.hedge_config.delta_computation = DeltaComputation::CurrentHV { window: 20 };
        assert_eq!(config.validate(), Ok(()));
    }

    #[test]
    fn attribution_without_hedging_is_rejected() {
        let config = BacktestConfig {
            attribution_config: Some(AttributionConfig {
                enabled: true,
                ..AttributionConfig::default()
            }),
            ..BacktestConfig::default()
        };
        assert!(matches!(
            config.validate(),
            Err(ConfigError::InvalidValue {
                field: "attribution",
                ..
            })
        ));
    }

    #[test]
    fn invalid_custom_attribution_snapshot_times_is_rejected() {
        let mut config = BacktestConfig {
            attribution_config: Some(AttributionConfig {
                enabled: true,
                snapshot_times: cs_domain::SnapshotTimes::Custom {
                    open_hour: 25,
                    open_minute: 0,
                    close_hour: 15,
                    close_minute: 55,
                },
                ..AttributionConfig::default()
            }),
            ..BacktestConfig::default()
        };
        config.hedge_config.strategy = cs_domain::HedgeStrategy::DeltaThreshold { threshold: 0.10 };
        assert!(matches!(
            config.validate(),
            Err(ConfigError::InvalidValue {
                field: "attribution.snapshot_times",
                ..
            })
        ));
    }

    #[test]
    fn timing_spec_honours_entry_days_before_without_strategy() {
        let config = BacktestConfig {
            entry_days_before: Some(3),
            exit_days_after: Some(4),
            ..BacktestConfig::default()
        };
        assert!(matches!(
            config.timing_spec().unwrap(),
            TradingPeriodSpec::CrossEarnings {
                entry_days_before: 3,
                exit_days_after: 4,
                ..
            }
        ));

        let config = BacktestConfig {
            spread: SpreadType::PostEarningsStraddle,
            entry_offset: Some(2),
            ..BacktestConfig::default()
        };
        assert!(matches!(
            config.timing_spec().unwrap(),
            TradingPeriodSpec::PostEarnings {
                entry_offset: 2,
                holding_days: 5,
                ..
            }
        ));

        let config = BacktestConfig {
            spread: SpreadType::Straddle,
            ..BacktestConfig::default()
        };
        assert!(matches!(
            config.timing_spec().unwrap(),
            TradingPeriodSpec::PreEarnings {
                entry_days_before: 5,
                exit_days_before: 1,
                ..
            }
        ));
    }

    #[test]
    fn timing_field_the_spec_does_not_read_is_an_error() {
        let config = BacktestConfig {
            exit_days_before: Some(2),
            ..BacktestConfig::default()
        };
        assert!(matches!(
            config.timing_spec(),
            Err(TimingSpecError::UnusedField {
                field: "exit_days_before",
                spec: "CrossEarnings",
                ..
            })
        ));
    }

    #[test]
    fn unimplemented_market_rules_stop_the_run() {
        let config = with_file_market_rules(vec![cs_domain::MarketRule::IvVsHv {
            hv_window_days: 20,
            min_ratio: 100.0,
        }]);
        assert!(matches!(
            config.build_rules_config(),
            Err(ConfigError::RuleNotImplemented {
                rule: "iv_vs_hv",
                ..
            })
        ));

        let config = BacktestConfig {
            min_notional: Some(100_000.0),
            ..BacktestConfig::default()
        };
        assert!(matches!(
            config.build_rules_config(),
            Err(ConfigError::RuleNotImplemented {
                rule: "min_notional",
                ..
            })
        ));
    }

    #[test]
    fn gamma_trigger_rejected_with_non_gamma_delta_modes() {
        use cs_domain::{DeltaComputation, HedgeStrategy};

        let non_gamma_modes = [
            DeltaComputation::EntryIV { _marker: () },
            DeltaComputation::EntryHV { window: 20 },
            DeltaComputation::CurrentHV { window: 20 },
            DeltaComputation::CurrentMarketIV { _marker: () },
            DeltaComputation::HistoricalAverageIV {
                lookback_days: 20,
                _marker: (),
            },
        ];

        for strategy in [
            HedgeStrategy::GammaDrift { threshold: 0.10 },
            HedgeStrategy::GammaDollar { threshold: 10.0 },
        ] {
            let mut ok_cfg = BacktestConfig::default();
            ok_cfg.hedge_config.strategy = strategy.clone();
            ok_cfg.hedge_config.delta_computation = DeltaComputation::GammaApproximation;
            assert_eq!(ok_cfg.validate(), Ok(()));
            assert_eq!(ok_cfg.validate_for_matrix(), Ok(()));

            for mode in &non_gamma_modes {
                let mut bad_cfg = BacktestConfig::default();
                bad_cfg.hedge_config.strategy = strategy.clone();
                bad_cfg.hedge_config.delta_computation = mode.clone();
                assert!(
                    bad_cfg.validate().is_err(),
                    "validate accepted {strategy:?} + {mode:?}"
                );
                assert!(
                    bad_cfg.validate_for_matrix().is_err(),
                    "validate_for_matrix accepted {strategy:?} + {mode:?}"
                );
            }
        }
    }

    #[test]
    fn unsupported_or_invalid_attribution_vol_sources_are_rejected() {
        use cs_domain::{HedgeStrategy, VolatilitySource};

        for vol_source in [
            VolatilitySource::HistoricalAverageIV { lookback_days: 30 },
            VolatilitySource::EntryHV { window: 1 },
            VolatilitySource::CurrentHV { window: 0 },
        ] {
            let mut cfg = BacktestConfig {
                attribution_config: Some(AttributionConfig {
                    enabled: true,
                    vol_source: vol_source.clone(),
                    ..AttributionConfig::default()
                }),
                ..BacktestConfig::default()
            };
            cfg.hedge_config.strategy = HedgeStrategy::DeltaThreshold { threshold: 0.10 };
            assert!(
                cfg.validate().is_err(),
                "validate accepted unsupported attribution vol_source {vol_source:?}"
            );
            assert!(
                cfg.validate_for_matrix().is_err(),
                "validate_for_matrix accepted unsupported attribution vol_source {vol_source:?}"
            );
        }
    }
}
