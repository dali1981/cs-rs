//! P&L summary statistics over any slice of per-trade P&L values.

use std::collections::BTreeMap;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::trade::LegPosition;
use crate::value_objects::CallPut;

/// Count, total, average and win/loss statistics of one stream of P&L values.
/// Break-even values count as trades but as neither winners nor losers.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PnlSummary {
    pub count: usize,
    pub total_pnl: Decimal,
    pub avg_pnl: Decimal,
    pub win_rate: f64,
    pub avg_winner: Decimal,
    pub avg_loser: Decimal,
}

impl PnlSummary {
    pub fn from_pnls<I: IntoIterator<Item = Decimal>>(pnls: I) -> Self {
        let (mut count, mut winners, mut losers) = (0_usize, 0_usize, 0_usize);
        let (mut total, mut won, mut lost) = (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO);
        for pnl in pnls {
            count += 1;
            total += pnl;
            if pnl > Decimal::ZERO {
                winners += 1;
                won += pnl;
            } else if pnl < Decimal::ZERO {
                losers += 1;
                lost += pnl;
            }
        }
        let mean = |sum: Decimal, n: usize| {
            if n == 0 {
                Decimal::ZERO
            } else {
                sum / Decimal::from(n)
            }
        };
        Self {
            count,
            total_pnl: total,
            avg_pnl: mean(total, count),
            win_rate: if count == 0 {
                0.0
            } else {
                winners as f64 / count as f64
            },
            avg_winner: mean(won, winners),
            avg_loser: mean(lost, losers),
        }
    }
}

/// Identifies one leg position within a structure, across trades.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LegSummaryKey {
    pub leg_index: usize,
    pub position: LegPosition,
    pub option_type: CallPut,
}

/// Gross option P&L per leg, with how many trades carried leg fills.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LegSummaries {
    #[serde(with = "by_leg_serde")]
    pub by_leg: BTreeMap<LegSummaryKey, PnlSummary>,
    pub trades_with_legs: usize,
    pub total_trades: usize,
}

mod by_leg_serde {
    use std::collections::BTreeMap;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::{LegSummaryKey, PnlSummary};

    pub fn serialize<S>(
        map: &BTreeMap<LegSummaryKey, PnlSummary>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let entries: Vec<(&LegSummaryKey, &PnlSummary)> = map.iter().collect();
        entries.serialize(serializer)
    }

    pub fn deserialize<'de, D>(
        deserializer: D,
    ) -> Result<BTreeMap<LegSummaryKey, PnlSummary>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let entries: Vec<(LegSummaryKey, PnlSummary)> = Vec::deserialize(deserializer)?;
        let mut map = BTreeMap::new();
        for (key, summary) in entries {
            if map.insert(key, summary).is_some() {
                return Err(serde::de::Error::custom("duplicate leg summary key"));
            }
        }
        Ok(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn empty_stream_is_all_zero() {
        let s = PnlSummary::from_pnls([]);
        assert_eq!((s.count, s.win_rate), (0, 0.0));
        assert_eq!(
            (s.total_pnl, s.avg_pnl, s.avg_winner, s.avg_loser),
            (dec!(0), dec!(0), dec!(0), dec!(0))
        );
    }

    #[test]
    fn all_winners_and_all_losers() {
        let up = PnlSummary::from_pnls([dec!(10), dec!(20)]);
        assert_eq!(
            (up.win_rate, up.avg_winner, up.avg_loser),
            (1.0, dec!(15), dec!(0))
        );
        let down = PnlSummary::from_pnls([dec!(-10), dec!(-20)]);
        assert_eq!(
            (down.win_rate, down.avg_winner, down.avg_loser),
            (0.0, dec!(0), dec!(-15))
        );
    }

    #[test]
    fn break_even_counts_as_a_trade_only() {
        let s = PnlSummary::from_pnls([dec!(30), dec!(0), dec!(-9), dec!(-3)]);
        assert_eq!(s.count, 4);
        assert_eq!((s.total_pnl, s.avg_pnl), (dec!(18), dec!(4.5)));
        assert_eq!(s.win_rate, 0.25);
        assert_eq!((s.avg_winner, s.avg_loser), (dec!(30), dec!(-6)));
    }

    #[test]
    fn leg_summaries_round_trip_as_json() {
        let key = LegSummaryKey {
            leg_index: 0,
            position: LegPosition::Long,
            option_type: CallPut::Call,
        };
        let mut by_leg = BTreeMap::new();
        by_leg.insert(key, PnlSummary::from_pnls([dec!(50), dec!(-20)]));
        let original = LegSummaries {
            by_leg,
            trades_with_legs: 2,
            total_trades: 3,
        };

        let json = serde_json::to_string(&original).expect("LegSummaries must serialize to JSON");
        let decoded: LegSummaries =
            serde_json::from_str(&json).expect("LegSummaries must deserialize from JSON");
        assert_eq!(decoded, original);

        let dup = serde_json::json!({
            "by_leg": [[key, PnlSummary::from_pnls([dec!(10)])], [key, PnlSummary::from_pnls([dec!(20)])]],
            "trades_with_legs": 2,
            "total_trades": 2,
        });
        assert!(serde_json::from_value::<LegSummaries>(dup).is_err());
    }
}
