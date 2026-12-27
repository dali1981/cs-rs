//! Backtest output handling (display and save results)

use anyhow::Result;
use console::style;
use std::path::{Path, PathBuf};
use tabled::{Table, Tabled};

use cs_backtest::{BacktestResult, TradeResultMethods, UnifiedBacktestResult};
use cs_domain::{
    per_trade_sharpe, sample_std, HasAccounting, HasTradingCost, ReturnBasis, ToPnlRecord,
    TradeResult as TradeResultTrait,
};
use cs_position::margin::bpr::{build_portfolio_bpr_timeline, HasBprTimeline};
use rust_decimal::Decimal;

use crate::display::ResultRow;

/// Handler for backtest output (display and persistence)
pub struct BacktestOutputHandler;

impl BacktestOutputHandler {
    /// Display backtest results for any trade type
    pub fn display<R>(result: &BacktestResult<R>)
    where
        R: TradeResultTrait + TradeResultMethods,
    {
        Self::display_summary(result);
        Self::display_sample_trades(result);
        Self::display_dropped_events(result);
        Self::display_degraded_enrichments(result);
    }

    /// Display backtest results with capital-weighted metrics and trading costs
    pub fn display_with_accounting<R>(result: &BacktestResult<R>)
    where
        R: TradeResultTrait
            + TradeResultMethods
            + HasAccounting
            + HasTradingCost
            + ToPnlRecord
            + HasBprTimeline,
    {
        Self::display_summary(result);
        Self::display_capital_weighted(result);
        Self::display_bpr_metrics(result);
        Self::display_pnl_statistics(result);
        Self::display_trading_costs(result);
        Self::display_sample_trades(result);
        Self::display_dropped_events(result);
        Self::display_degraded_enrichments(result);
    }

    /// Display summary statistics
    fn display_summary<R>(result: &BacktestResult<R>)
    where
        R: TradeResultTrait + TradeResultMethods,
    {
        println!("{}", style("Results:").bold().green());

        let win_rate = result.win_rate() * 100.0;
        let total_pnl = result.total_pnl();
        let mean_return = result.mean_return() * 100.0;
        let std_return = result.std_return().map(|v| v * 100.0);
        let sharpe = result.per_trade_sharpe();
        let avg_winner = result.avg_winner();
        let avg_winner_pct = result.avg_winner_pct() * 100.0;
        let avg_loser = result.avg_loser();
        let avg_loser_pct = result.avg_loser_pct() * 100.0;

        let has_hedging = result.has_hedging();
        let mut rows = vec![
            ResultRow {
                metric: "Sessions Processed".into(),
                value: result.sessions_processed.to_string(),
            },
            ResultRow {
                metric: "Total Opportunities".into(),
                value: result.total_opportunities.to_string(),
            },
            ResultRow {
                metric: "Trades Entered".into(),
                value: result.total_entries.to_string(),
            },
            ResultRow {
                metric: "Trades Dropped".into(),
                value: result.dropped_events.len().to_string(),
            },
            ResultRow {
                metric: "".into(),
                value: "".into(),
            },
            ResultRow {
                metric: "Win Rate".into(),
                value: format!("{:.2}%", win_rate),
            },
        ];

        // Add P&L rows - show both option-only and hedged if hedging is enabled
        if has_hedging {
            let hedge_pnl = result.total_hedge_pnl();
            let total_with_hedge = result.total_pnl_with_hedge();
            rows.extend(vec![
                ResultRow {
                    metric: "Option P&L".into(),
                    value: format!("${:.2}", total_pnl),
                },
                ResultRow {
                    metric: "Hedge P&L".into(),
                    value: format!("${:.2}", hedge_pnl),
                },
                ResultRow {
                    metric: "Total P&L (with hedge)".into(),
                    value: format!("${:.2}", total_with_hedge),
                },
                ResultRow {
                    metric: "Avg P&L per Trade".into(),
                    value: if result.successful_trades() > 0 {
                        format!(
                            "${:.2}",
                            total_with_hedge
                                / rust_decimal::Decimal::from(result.successful_trades())
                        )
                    } else {
                        "$0.00".into()
                    },
                },
            ]);
        } else {
            rows.extend(vec![
                ResultRow {
                    metric: "Total P&L".into(),
                    value: format!("${:.2}", total_pnl),
                },
                ResultRow {
                    metric: "Avg P&L per Trade".into(),
                    value: if result.successful_trades() > 0 {
                        format!(
                            "${:.2}",
                            total_pnl / rust_decimal::Decimal::from(result.successful_trades())
                        )
                    } else {
                        "$0.00".into()
                    },
                },
            ]);
        }

        rows.extend(vec![
            ResultRow {
                metric: "".into(),
                value: "".into(),
            },
            ResultRow {
                metric: "Mean Return (simple)".into(),
                value: format!("{:.2}%", mean_return),
            },
            ResultRow {
                metric: "Std Dev".into(),
                value: super::or_na(std_return, 2, "%"),
            },
            ResultRow {
                metric: "Sharpe (per trade)".into(),
                value: super::or_na(sharpe, 2, ""),
            },
            ResultRow {
                metric: "".into(),
                value: "".into(),
            },
            ResultRow {
                metric: "Avg Winner".into(),
                value: format!("${:.2} ({:.2}%)", avg_winner, avg_winner_pct),
            },
            ResultRow {
                metric: "Avg Loser".into(),
                value: format!("${:.2} ({:.2}%)", avg_loser, avg_loser_pct),
            },
        ]);

        let table = Table::new(rows);
        println!("{}", table);
        println!();
    }

    /// Display capital-weighted metrics (more accurate for varying position sizes)
    fn display_capital_weighted<R>(result: &BacktestResult<R>)
    where
        R: TradeResultTrait + TradeResultMethods + HasAccounting + HasBprTimeline,
    {
        println!("{}", style("Basis Metrics:").bold().cyan());

        let profit_factor = result.profit_factor();
        let configured_basis = result.return_basis.label();

        let mut rows = vec![
            ResultRow {
                metric: "Configured Return Basis".into(),
                value: configured_basis.to_string(),
            },
            ResultRow {
                metric: "Profit Factor".into(),
                value: if profit_factor.is_infinite() {
                    "∞ (no losses)".into()
                } else {
                    format!("{:.2}", profit_factor)
                },
            },
        ];
        if result.has_hedging() {
            rows.push(ResultRow {
                metric: "Hedge Capital Basis".into(),
                value: result.hedge_capital_basis.label().to_string(),
            });
        }

        let table = Table::new(rows);
        println!("{}", table);

        #[derive(Tabled)]
        struct BasisRow {
            basis: String,
            return_on_basis: String,
            weighted_return: String,
            mean_return: String,
            std_return: String,
            sharpe_per_trade: String,
            total_basis: String,
            coverage: String,
        }

        let basis_rows = [
            ReturnBasis::Premium,
            ReturnBasis::CapitalRequired,
            ReturnBasis::MaxLoss,
            ReturnBasis::BprPeak,
            ReturnBasis::BprAvg,
        ]
        .iter()
        .map(|basis| {
            let metrics = compute_basis_metrics(result, *basis);
            BasisRow {
                basis: basis.label().to_string(),
                return_on_basis: super::or_na(metrics.return_on_basis.map(|v| v * 100.0), 2, "%"),
                weighted_return: super::or_na(metrics.weighted_return.map(|v| v * 100.0), 2, "%"),
                mean_return: super::or_na(metrics.mean_return.map(|v| v * 100.0), 2, "%"),
                std_return: super::or_na(metrics.std_return.map(|v| v * 100.0), 2, "%"),
                sharpe_per_trade: super::or_na(metrics.per_trade_sharpe, 2, ""),
                total_basis: format!("${:.2}", metrics.total_basis),
                coverage: format!("{}/{}", metrics.coverage_supported, metrics.coverage_total),
            }
        })
        .collect::<Vec<_>>();

        let table = Table::new(basis_rows);
        println!("{}", table);
        println!();
    }

    /// Display normalized PnL statistics (time-adjusted metrics from spec)
    fn display_pnl_statistics<R>(result: &BacktestResult<R>)
    where
        R: TradeResultTrait + TradeResultMethods + ToPnlRecord,
    {
        let Some(stats) = result.pnl_statistics() else {
            return;
        };

        println!("{}", style("Normalized PnL Metrics:").bold().blue());

        let mut rows = vec![
            ResultRow {
                metric: "Daily-Normalized Sharpe (annualized)".into(),
                value: super::or_na(stats.sharpe_ratio, 2, ""),
            },
            ResultRow {
                metric: "Mean Daily Return".into(),
                value: format!("{:.4}%", stats.mean_daily_return * 100.0),
            },
            ResultRow {
                metric: "Std Daily Return".into(),
                value: super::or_na(stats.std_daily_return.map(|v| v * 100.0), 4, "%"),
            },
            ResultRow {
                metric: "Avg Trade Duration".into(),
                value: format!("{:.1} days", stats.avg_duration_days),
            },
        ];
        if stats.trades_beyond_total_loss > 0 {
            rows.push(ResultRow {
                metric: "Lost More Than Capital (not in daily metrics)".into(),
                value: stats.trades_beyond_total_loss.to_string(),
            });
        }

        // Add hedge cost and basis metrics if hedging was used
        if result.has_hedging() {
            rows.push(ResultRow {
                metric: "".into(),
                value: "".into(),
            });
            rows.push(ResultRow {
                metric: "Hedge Capital Basis".into(),
                value: result.hedge_capital_basis.label().to_string(),
            });
        }
        if stats.mean_hedge_cost_ratio > 0.0 {
            if !result.has_hedging() {
                rows.push(ResultRow {
                    metric: "".into(),
                    value: "".into(),
                });
            }
            rows.push(ResultRow {
                metric: "Mean Hedge Cost Ratio".into(),
                value: format!("{:.1}%", stats.mean_hedge_cost_ratio * 100.0),
            });

            if stats.trades_with_excessive_hedge_costs > 0 {
                let warning = if stats.has_hedge_cost_problem() {
                    format!("{} ⚠️", stats.trades_with_excessive_hedge_costs)
                } else {
                    stats.trades_with_excessive_hedge_costs.to_string()
                };
                rows.push(ResultRow {
                    metric: "Trades with High Hedge Costs".into(),
                    value: warning,
                });
            }
        }

        let table = Table::new(rows);
        println!("{}", table);

        // Warning for hedge cost problems
        if stats.has_hedge_cost_problem() {
            println!(
                "{}",
                style("⚠️  Warning: High hedge costs may be destroying edge (>30% of premium)")
                    .yellow()
            );
        }

        println!();
    }

    /// Display trading costs breakdown (only if costs were applied)
    fn display_trading_costs<R>(result: &BacktestResult<R>)
    where
        R: TradeResultTrait + TradeResultMethods + HasTradingCost,
    {
        // Only display if costs were actually applied
        if !result.has_trading_costs() {
            return;
        }

        println!("{}", style("Trading Costs:").bold().magenta());

        let total_costs = result.total_trading_costs();
        let gross_pnl = result.total_gross_pnl();
        let net_pnl = result.total_pnl();
        let slippage = result.total_slippage();
        let commissions = result.total_commissions();
        let cost_impact = result.cost_impact_pct();
        let avg_cost = result.avg_cost_per_trade();
        let trades_with_costs = result.trades_with_costs();

        let rows = vec![
            ResultRow {
                metric: "Gross P&L".into(),
                value: format!("${:.2}", gross_pnl),
            },
            ResultRow {
                metric: "Total Costs".into(),
                value: format!("${:.2}", total_costs),
            },
            ResultRow {
                metric: "  - Slippage".into(),
                value: format!("${:.2}", slippage),
            },
            ResultRow {
                metric: "  - Commissions".into(),
                value: format!("${:.2}", commissions),
            },
            ResultRow {
                metric: "Net P&L".into(),
                value: format!("${:.2}", net_pnl),
            },
            ResultRow {
                metric: "".into(),
                value: "".into(),
            },
            ResultRow {
                metric: "Cost Impact".into(),
                value: format!("{:.2}% of gross P&L", cost_impact),
            },
            ResultRow {
                metric: "Avg Cost per Trade".into(),
                value: format!("${:.2}", avg_cost),
            },
            ResultRow {
                metric: "Trades with Costs".into(),
                value: format!("{} of {}", trades_with_costs, result.results.len()),
            },
        ];

        let table = Table::new(rows);
        println!("{}", table);
        println!();
    }

    /// Display sample trades
    fn display_sample_trades<R>(result: &BacktestResult<R>)
    where
        R: TradeResultTrait + TradeResultMethods,
    {
        if !result.results.is_empty() {
            println!("{}", style("Sample Trades:").bold());
            for (i, trade) in result.results.iter().take(5).enumerate() {
                println!(
                    "  {}. {} | P&L: ${:.2} ({:.2}%)",
                    i + 1,
                    TradeResultTrait::symbol(trade),
                    TradeResultMethods::pnl(trade),
                    TradeResultMethods::pnl_pct(trade),
                );
            }
            if result.results.len() > 5 {
                println!("  ... and {} more", result.results.len() - 5);
            }
            println!();
        }
    }

    fn display_bpr_metrics<R>(result: &BacktestResult<R>)
    where
        R: TradeResultTrait + TradeResultMethods + HasBprTimeline,
    {
        use rust_decimal::prelude::ToPrimitive;

        let Some(portfolio) = build_portfolio_bpr_timeline(&result.results) else {
            return;
        };

        let use_maintenance = result.margin_config.use_maintenance;
        let basis_label = if use_maintenance { "maint" } else { "initial" };
        let (portfolio_max, portfolio_avg) = if use_maintenance {
            (
                portfolio.summary.max_total_maint,
                portfolio.summary.avg_total_maint,
            )
        } else {
            (
                portfolio.summary.max_total_initial,
                portfolio.summary.avg_total_initial,
            )
        };
        let (max_option_bpr, max_hedge_bpr) = if use_maintenance {
            (
                portfolio.summary.max_option_maint,
                portfolio.summary.max_hedge_maint,
            )
        } else {
            let mut max_option = Decimal::ZERO;
            let mut max_hedge = Decimal::ZERO;
            for snap in &portfolio.snapshots {
                if snap.option_initial > max_option {
                    max_option = snap.option_initial;
                }
                if snap.hedge_initial > max_hedge {
                    max_hedge = snap.hedge_initial;
                }
            }
            (max_option, max_hedge)
        };

        let mut trade_rocs = Vec::new();
        let mut covered = 0usize;
        for trade in &result.results {
            let Some(timeline) = trade.bpr_timeline() else {
                continue;
            };
            covered += 1;
            let denom = if use_maintenance {
                timeline.summary.max_total_maint
            } else {
                timeline.summary.max_total_initial
            };
            if denom.is_zero() {
                continue;
            }
            let pnl = TradeResultMethods::total_pnl_with_hedge(trade)
                .unwrap_or_else(|| TradeResultMethods::pnl(trade));
            let roc = (pnl / denom).to_f64().unwrap_or(0.0);
            trade_rocs.push(roc);
        }

        if trade_rocs.is_empty() {
            return;
        }

        let mean_roc = trade_rocs.iter().sum::<f64>() / trade_rocs.len() as f64;
        let std_roc = sample_std(&trade_rocs);
        let sharpe = per_trade_sharpe(&trade_rocs);

        let total_pnl = if result.has_hedging() {
            result.total_pnl_with_hedge()
        } else {
            result.total_pnl()
        };
        let portfolio_roc = if portfolio_max.is_zero() {
            0.0
        } else {
            (total_pnl / portfolio_max).to_f64().unwrap_or(0.0)
        };

        println!(
            "{}",
            style("Margin & Buying Power (IBKR-like):").bold().magenta()
        );

        let rows = vec![
            ResultRow {
                metric: "Trades with BPR".into(),
                value: format!("{}/{}", covered, result.results.len()),
            },
            ResultRow {
                metric: "Return Denominator".into(),
                value: basis_label.to_string(),
            },
            ResultRow {
                metric: "Portfolio Max BPR".into(),
                value: format!("${:.2}", portfolio_max),
            },
            ResultRow {
                metric: "Portfolio Avg BPR".into(),
                value: format!("${:.2}", portfolio_avg),
            },
            ResultRow {
                metric: "Portfolio ROC on BPR".into(),
                value: format!("{:.2}%", portfolio_roc * 100.0),
            },
            ResultRow {
                metric: "Mean Trade ROC".into(),
                value: format!("{:.2}%", mean_roc * 100.0),
            },
            ResultRow {
                metric: "Std Trade ROC".into(),
                value: super::or_na(std_roc.map(|v| v * 100.0), 2, "%"),
            },
            ResultRow {
                metric: "Trade ROC Sharpe (per trade)".into(),
                value: super::or_na(sharpe, 2, ""),
            },
            ResultRow {
                metric: "Max Option BPR".into(),
                value: format!("${:.2}", max_option_bpr),
            },
            ResultRow {
                metric: "Max Hedge BPR".into(),
                value: format!("${:.2}", max_hedge_bpr),
            },
        ];

        let table = Table::new(rows);
        println!("{}", table);
        println!();
    }

    /// Display dropped events summary
    fn display_dropped_events<R>(result: &BacktestResult<R>)
    where
        R: TradeResultTrait + TradeResultMethods,
    {
        if !result.dropped_events.is_empty() {
            println!("{}", style("Dropped Events:").bold().yellow());

            // Group by reason for summary
            let mut reason_groups: std::collections::HashMap<String, Vec<_>> =
                std::collections::HashMap::new();
            for event in &result.dropped_events {
                reason_groups
                    .entry(event.reason.clone())
                    .or_insert_with(Vec::new)
                    .push(event);
            }

            for (reason, events) in reason_groups.iter() {
                println!("  {} ({})", reason, events.len());
            }
            println!();
        }
    }

    /// Display summary of degraded optional enrichments (only when non-empty).
    fn display_degraded_enrichments<R>(result: &BacktestResult<R>)
    where
        R: TradeResultTrait + TradeResultMethods,
    {
        let counts = result.degraded_enrichment_counts();
        if counts.is_empty() {
            return;
        }
        println!("{}", style("Degraded Enrichments:").bold().yellow());
        for (tag, count) in counts {
            println!("  {} ({})", tag, count);
        }
        println!();
    }

    /// `--output` must name a .json file: any other extension used to get
    /// JSON anyway, reported as "(JSON format)" (RS-6.7). Checked before the
    /// run as well as at the save.
    pub fn check_output_path(output: &Path) -> Result<()> {
        let is_json = output
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
        if !is_json {
            anyhow::bail!("--output must end in .json; got {:?}", output);
        }
        Ok(())
    }

    /// Save results to a JSON file, with the resolved configuration, the
    /// opportunity count and the dropped events beside the trades
    pub fn save<R>(
        result: &BacktestResult<R>,
        output: &PathBuf,
        run_config: &serde_json::Value,
    ) -> Result<()>
    where
        R: TradeResultTrait + TradeResultMethods + HasBprTimeline + serde::Serialize,
    {
        use anyhow::Context;

        Self::check_output_path(output)?;

        // Create parent directory if needed
        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent).context("Failed to create output directory")?;
        }

        let bpr_portfolio = build_portfolio_bpr_timeline(&result.results).map(|timeline| {
            let use_maintenance = result.margin_config.use_maintenance;
            let (max_basis, avg_basis) = if use_maintenance {
                (
                    timeline.summary.max_total_maint,
                    timeline.summary.avg_total_maint,
                )
            } else {
                (
                    timeline.summary.max_total_initial,
                    timeline.summary.avg_total_initial,
                )
            };
            BprPortfolioOutput {
                summary: timeline.summary,
                use_maintenance,
                max_basis,
                avg_basis,
            }
        });

        let degraded_enrichments = result.degraded_enrichment_counts();
        let payload = BacktestJsonOutput {
            run_config,
            total_opportunities: result.total_opportunities,
            dropped_events: &result.dropped_events,
            degraded_enrichments,
            results: &result.results,
            bpr_portfolio,
        };

        let json_content = serde_json::to_string_pretty(&payload)
            .context("Failed to serialize results to JSON")?;
        super::write_atomic(output, json_content).context("Failed to write JSON file")?;
        println!(
            "{}",
            style(format!("Results saved to {:?}", output)).green()
        );

        Ok(())
    }

    /// Display unified backtest results with capital-weighted metrics
    pub fn display_unified(result: &UnifiedBacktestResult) {
        let UnifiedBacktestResult::Structured(r) = result;
        Self::display_with_accounting(r);
    }

    /// Save unified backtest results to JSON
    pub fn save_unified(
        result: &UnifiedBacktestResult,
        output: &PathBuf,
        run_config: &serde_json::Value,
    ) -> Result<()> {
        let UnifiedBacktestResult::Structured(r) = result;
        Self::save(r, output, run_config)
    }
}

struct BasisMetrics {
    return_on_basis: Option<f64>,
    weighted_return: Option<f64>,
    mean_return: Option<f64>,
    std_return: Option<f64>,
    per_trade_sharpe: Option<f64>,
    total_basis: Decimal,
    coverage_supported: usize,
    coverage_total: usize,
}

#[derive(serde::Serialize)]
struct BacktestJsonOutput<'a, R> {
    /// The resolved BacktestConfig the run used
    run_config: &'a serde_json::Value,
    total_opportunities: usize,
    dropped_events: &'a [cs_backtest::TradeGenerationError],
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    degraded_enrichments: std::collections::BTreeMap<cs_domain::EnrichmentDegradation, usize>,
    results: &'a [R],
    #[serde(skip_serializing_if = "Option::is_none")]
    bpr_portfolio: Option<BprPortfolioOutput>,
}

#[derive(serde::Serialize)]
struct BprPortfolioOutput {
    summary: cs_domain::BprSummary,
    use_maintenance: bool,
    max_basis: Decimal,
    avg_basis: Decimal,
}

fn compute_basis_metrics<R>(result: &BacktestResult<R>, basis: ReturnBasis) -> BasisMetrics
where
    R: TradeResultTrait + TradeResultMethods + HasAccounting + HasBprTimeline,
{
    use rust_decimal::prelude::ToPrimitive;
    let use_maintenance = result.margin_config.use_maintenance;
    let mut total_basis = Decimal::ZERO;
    let mut total_pnl = Decimal::ZERO;
    let mut returns = Vec::new();
    let mut supported = 0usize;

    let basis_value_for_trade = |trade: &R| -> Option<Decimal> {
        match basis {
            ReturnBasis::Premium | ReturnBasis::CapitalRequired | ReturnBasis::MaxLoss => trade
                .return_basis_value_with(
                    basis,
                    result.hedge_capital_basis,
                    result.hedge_margin_rate,
                ),
            ReturnBasis::BprPeak => trade.bpr_timeline().map(|timeline| {
                if use_maintenance {
                    timeline.summary.max_total_maint
                } else {
                    timeline.summary.max_total_initial
                }
            }),
            ReturnBasis::BprAvg => trade.bpr_timeline().map(|timeline| {
                if use_maintenance {
                    timeline.summary.avg_total_maint
                } else {
                    timeline.summary.avg_total_initial
                }
            }),
        }
    };

    for trade in &result.results {
        let Some(basis_value) = basis_value_for_trade(trade) else {
            continue;
        };
        if basis_value.is_zero() {
            continue;
        }
        supported += 1;
        total_basis += basis_value;
        let pnl = trade.realized_pnl();
        total_pnl += pnl;
        if let Some(ret) = (pnl / basis_value).to_f64() {
            returns.push(ret);
        }
    }

    let return_on_basis = if total_basis.is_zero() {
        None
    } else {
        (total_pnl / total_basis).to_f64()
    };

    let weighted_return = {
        let weighted_sum: f64 = result
            .results
            .iter()
            .filter_map(|trade| {
                let basis_value = basis_value_for_trade(trade)?;
                if basis_value.is_zero() {
                    return None;
                }
                let pnl = trade.realized_pnl();
                let ret = (pnl / basis_value).to_f64()?;
                let basis_f: f64 = basis_value.try_into().ok()?;
                if basis_f > 0.0 {
                    Some(basis_f * ret)
                } else {
                    None
                }
            })
            .sum();
        let total_basis_f: f64 = total_basis.try_into().unwrap_or(0.0);
        if total_basis_f > 0.0 {
            Some(weighted_sum / total_basis_f)
        } else {
            None
        }
    };

    let mean_return = if returns.is_empty() {
        None
    } else {
        Some(returns.iter().sum::<f64>() / returns.len() as f64)
    };

    let std_return = sample_std(&returns);
    let sharpe = per_trade_sharpe(&returns);

    BasisMetrics {
        return_on_basis,
        weighted_return,
        mean_return,
        std_return,
        per_trade_sharpe: sharpe,
        total_basis,
        coverage_supported: supported,
        coverage_total: result.results.len(),
    }
}

#[cfg(test)]
mod save_tests {
    use super::*;
    use cs_backtest::TradeGenerationError;
    use cs_domain::{EarningsTime, MarginConfig, StructuredTradeResult};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch(name: &str) -> PathBuf {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("rs67_{ts}")).join(name)
    }

    fn result_with_one_drop() -> BacktestResult<StructuredTradeResult> {
        BacktestResult {
            results: Vec::new(),
            sessions_processed: 1,
            total_entries: 0,
            total_opportunities: 1,
            dropped_events: vec![TradeGenerationError {
                symbol: "KKR".into(),
                earnings_date: chrono::NaiveDate::from_ymd_opt(2025, 2, 4).unwrap(),
                earnings_time: EarningsTime::BeforeMarketOpen,
                reason: "PRICING_FAILED".into(),
                details: Some("no IV for the 160 put".into()),
                phase: "entry".into(),
            }],
            return_basis: ReturnBasis::Premium,
            margin_config: MarginConfig::default(),
            hedge_capital_basis: cs_domain::HedgeCapitalBasis::default(),
            hedge_margin_rate: cs_domain::DEFAULT_HEDGE_MARGIN_RATE,
        }
    }

    /// out.parquet used to get JSON, "(JSON format)" (RS-6.7)
    #[test]
    fn save_rejects_non_json_extension() {
        let output = scratch("out.parquet");
        let err =
            BacktestOutputHandler::save(&result_with_one_drop(), &output, &serde_json::json!({}))
                .unwrap_err();
        assert!(err.to_string().contains(".json"), "{err}");
        assert!(!output.exists());
    }

    #[test]
    fn saved_json_includes_dropped_events() {
        let output = scratch("out.json");
        let config = serde_json::json!({"spread": "calendar"});
        BacktestOutputHandler::save(&result_with_one_drop(), &output, &config).unwrap();

        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&output).unwrap()).unwrap();
        assert_eq!(saved["run_config"], config);
        assert_eq!(saved["total_opportunities"], 1);
        assert_eq!(saved["dropped_events"][0]["reason"], "PRICING_FAILED");
        assert!(saved.get("degraded_enrichments").is_none());
        assert_eq!(saved["results"], serde_json::json!([]));
        let _ = std::fs::remove_dir_all(output.parent().unwrap());
    }

    #[test]
    fn compute_basis_metrics_uses_hedge_capital_basis_and_prints_na_for_zero_capital() {
        use cs_domain::{
            CallPut, LegSources, Strike, StructureKind, SurfaceFeatureSnapshot, TradeDirection,
        };

        let trade = StructuredTradeResult {
            signal_name: "calendar_spread".into(),
            vehicle_id: "calendar-call".into(),
            structure_kind: StructureKind::Calendar,
            direction: TradeDirection::Long,
            option_type: CallPut::Call,
            symbol: "TEST".into(),
            earnings_date: None,
            earnings_time: None,
            entry_time: chrono::Utc::now(),
            exit_time: chrono::Utc::now() + chrono::Duration::days(5),
            n_legs: 2,
            center_strike: Some(Strike::new(Decimal::from(100)).unwrap()),
            lower_strike: None,
            upper_strike: None,
            front_expiry: Some(chrono::NaiveDate::from_ymd_opt(2025, 2, 7).unwrap()),
            back_expiry: Some(chrono::NaiveDate::from_ymd_opt(2025, 2, 21).unwrap()),
            wing_width_abs: None,
            wing_width_pct_spot: None,
            is_asymmetric_wings: false,
            surface_features: SurfaceFeatureSnapshot::default(),
            iv_entry: None,
            iv_exit: None,
            iv_change: None,
            spot_at_entry: 100.0,
            spot_at_exit: 100.0,
            spot_ret_pct: Some(0.0),
            is_0dte_exit: false,
            entry_net_cost: Decimal::from(100),
            exit_net_cost: Decimal::from(125),
            capital_required_val: Some(Decimal::from(100)),
            theoretical_max_loss: None,
            has_static_arb_violation: false,
            entry_leg_sources: LegSources::default(),
            exit_leg_sources: LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            entry_surface_time: None,
            exit_surface_time: None,
            legs: Vec::new(),
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            front_vega: None,
            back_vega: None,
            weighted_vega: None,
            gamma_1pct_delta_drift: None,
            vega_pct_spot: None,
            theta_pct_spot: None,
            gross_pnl: Decimal::from(25),
            trading_costs: Decimal::ZERO,
            pnl: Decimal::from(25),
            pnl_pct: Decimal::from(25),
            ret_on_max_loss_pct: None,
            hedge_position: Some(cs_domain::HedgePosition {
                peak_long_shares: 100,
                peak_long_spot: 120.0,
                avg_hedge_price: 110.0,
                ..cs_domain::HedgePosition::default()
            }),
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            cost_summary: None,
            position_attribution: None,
            bpr_timeline: None,
            daily_marks: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            degraded_enrichments: std::collections::BTreeSet::new(),
            success: true,
            failure_reason: None,
        };

        let make_result = |basis| BacktestResult {
            results: vec![trade.clone()],
            sessions_processed: 1,
            total_entries: 1,
            total_opportunities: 1,
            dropped_events: Vec::new(),
            return_basis: ReturnBasis::CapitalRequired,
            margin_config: MarginConfig::default(),
            hedge_capital_basis: basis,
            hedge_margin_rate: cs_domain::DEFAULT_HEDGE_MARGIN_RATE,
        };

        let peak = compute_basis_metrics(
            &make_result(cs_domain::HedgeCapitalBasis::PeakMargin),
            ReturnBasis::CapitalRequired,
        );
        let avg = compute_basis_metrics(
            &make_result(cs_domain::HedgeCapitalBasis::AveragePrice),
            ReturnBasis::CapitalRequired,
        );
        assert_eq!(peak.total_basis, Decimal::from(12100));
        assert_eq!(avg.total_basis, Decimal::from(5600));
        assert_eq!(peak.std_return, None);
        assert_eq!(peak.per_trade_sharpe, None);

        // Zero-capital / unsupported basis -> None -> formatted as "n/a"
        let bpr_missing = compute_basis_metrics(
            &make_result(cs_domain::HedgeCapitalBasis::PeakMargin),
            ReturnBasis::BprPeak,
        );
        assert_eq!(bpr_missing.return_on_basis, None);
        assert_eq!(bpr_missing.weighted_return, None);
        assert_eq!(bpr_missing.mean_return, None);
        assert_eq!(
            super::super::or_na(bpr_missing.return_on_basis, 2, "%"),
            "n/a"
        );
    }

    #[test]
    fn saved_json_includes_degraded_enrichment_counts_when_non_empty() {
        let mut degraded_trade = {
            use cs_domain::{
                CallPut, LegSources, Strike, StructureKind, SurfaceFeatureSnapshot, TradeDirection,
            };
            StructuredTradeResult {
                signal_name: "s".into(),
                vehicle_id: "calendar-call".into(),
                structure_kind: StructureKind::Calendar,
                direction: TradeDirection::Long,
                option_type: CallPut::Call,
                symbol: "TEST".into(),
                earnings_date: None,
                earnings_time: None,
                entry_time: chrono::Utc::now(),
                exit_time: chrono::Utc::now() + chrono::Duration::days(5),
                n_legs: 2,
                center_strike: Some(Strike::new(Decimal::from(100)).unwrap()),
                lower_strike: None,
                upper_strike: None,
                front_expiry: None,
                back_expiry: None,
                wing_width_abs: None,
                wing_width_pct_spot: None,
                is_asymmetric_wings: false,
                surface_features: SurfaceFeatureSnapshot::default(),
                iv_entry: None,
                iv_exit: None,
                iv_change: None,
                spot_at_entry: 100.0,
                spot_at_exit: 100.0,
                spot_ret_pct: Some(0.0),
                is_0dte_exit: false,
                entry_net_cost: Decimal::from(100),
                exit_net_cost: Decimal::from(125),
                capital_required_val: Some(Decimal::from(100)),
                theoretical_max_loss: None,
                has_static_arb_violation: false,
                entry_leg_sources: LegSources::default(),
                exit_leg_sources: LegSources::default(),
                entry_pricing_conditions: Vec::new(),
                exit_pricing_conditions: Vec::new(),
                entry_surface_time: None,
                exit_surface_time: None,
                legs: Vec::new(),
                net_delta: None,
                net_gamma: None,
                net_theta: None,
                net_vega: None,
                front_vega: None,
                back_vega: None,
                weighted_vega: None,
                gamma_1pct_delta_drift: None,
                vega_pct_spot: None,
                theta_pct_spot: None,
                gross_pnl: Decimal::from(25),
                trading_costs: Decimal::ZERO,
                pnl: Decimal::from(25),
                pnl_pct: Decimal::from(25),
                ret_on_max_loss_pct: None,
                hedge_position: None,
                hedge_pnl: None,
                total_pnl_with_hedge: None,
                cost_summary: None,
                position_attribution: None,
                bpr_timeline: None,
                daily_marks: None,
                delta_pnl: None,
                gamma_pnl: None,
                theta_pnl: None,
                vega_pnl: None,
                unexplained_pnl: None,
                degraded_enrichments: std::collections::BTreeSet::new(),
                success: true,
                failure_reason: None,
            }
        };
        degraded_trade
            .record_degraded_enrichment(cs_domain::EnrichmentDegradation::DailyMarksPartial);
        let mut res = result_with_one_drop();
        res.total_entries = 1;
        res.results.push(degraded_trade);

        assert_eq!(res.degraded_trade_count(), 1);
        let output = scratch("degraded.json");
        BacktestOutputHandler::save(&res, &output, &serde_json::json!({})).unwrap();
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&output).unwrap()).unwrap();
        assert_eq!(saved["degraded_enrichments"]["daily_marks_partial"], 1);
        let _ = std::fs::remove_dir_all(output.parent().unwrap());
    }
}
