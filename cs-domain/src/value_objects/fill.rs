//! How a leg is priced from the chain: where the price came from and the fill policy that picks it

use serde::{Deserialize, Serialize};

/// Where a leg's price came from
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PriceSource {
    /// A traded print of the contract itself
    Print,
    /// Put-call parity from the opposite type's print
    Parity,
    /// Black-Scholes at an IV interpolated from the surface
    Surface,
    /// A print older than the policy accepts, used because no surface price existed
    StalePrint,
}

/// How many legs of a trade took each [`PriceSource`]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegSources {
    pub print: u8,
    pub parity: u8,
    pub surface: u8,
    /// A print older than the policy accepts, kept as a last resort
    #[serde(default)]
    pub stale: u8,
}

impl LegSources {
    /// This count with one more leg priced from `source`
    pub fn counting(mut self, source: PriceSource) -> Self {
        match source {
            PriceSource::Print => self.print += 1,
            PriceSource::Parity => self.parity += 1,
            PriceSource::Surface => self.surface += 1,
            PriceSource::StalePrint => self.stale += 1,
        }
        self
    }

    /// Legs priced by a model rather than a print
    pub fn modelled(&self) -> u8 {
        self.parity + self.surface
    }
}

/// How a leg takes its price from the option chain at the pricing time.
///
/// `FixedWindow` (default) and `Density` are two distinct pricing methodologies, not one
/// parameterized rule:
/// 1. **Fallback order:** `FixedWindow` tries `print -> parity -> surface`; `Density` tries
///    `print (age-capped by 15m chain density) -> surface (120m) -> stale print -> parity`.
/// 2. **Window coupling:** `FixedWindow` uses one fixed lookback (`--max-option-bar-age`,
///    default 15m) for both prints and the surface; `Density` decouples print freshness
///    (`3/15/20/60m` by `prints_15m`) from the 120m surface window.
/// 3. **Exit look-ahead:** `FixedWindow` falls back to a chain-wide +30m forward lookup at
///    exit when the fixed-window chain is empty; `Density` is backward-only.
/// 4. **Unusable bar closes:** `FixedWindow` takes each contract's latest bar first; `Density`
///    skips null/NaN/`<= 0` closes first so an older valid print stands.
///
/// See `docs/execution_price_policy.md` and `docs/adr/0010-fill-policy-default-stays-legacy-until-measured.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum FillPolicy {
    /// Fixed-window rule (default): a print inside the repo's fixed age bound (default 15m) is
    /// the price, else put-call parity, else the surface built from that same window; at exit,
    /// looks forward up to +30m when the whole chain is empty. Accepts `"legacy"` as an alias.
    #[default]
    #[serde(alias = "legacy")]
    FixedWindow,
    /// Density-calibrated rule: a print is the price if it is fresh for the chain's 15m density
    /// (`prints_15m`), else the surface built from a long window (default 120m), else the stale
    /// print, else parity; backward-only, skipping unusable closes first.
    Density(DensityFill),
}

/// Parameters of [`FillPolicy::Density`]; defaults are the crossover ages measured by the pricing study
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DensityFill {
    /// Prints this old build the surface (minutes)
    pub surface_window_minutes: u32,
    /// Chain density is the number of distinct contracts with a valid positive finite print
    /// closed in the last `density_window_minutes` (shared by `spread_pricer` and `pricing_study`)
    pub density_window_minutes: u32,
    /// Chain density from which the chain is "dense", "active" and "mid"; below mid it is "thin"
    pub dense_from: usize,
    pub active_from: usize,
    pub mid_from: usize,
    /// Oldest print accepted as the price, by class (minutes)
    pub dense_max_age_minutes: u32,
    pub active_max_age_minutes: u32,
    pub mid_max_age_minutes: u32,
    pub thin_max_age_minutes: u32,
}

impl Default for DensityFill {
    fn default() -> Self {
        Self {
            surface_window_minutes: 120,
            density_window_minutes: 15,
            dense_from: 130,
            active_from: 55,
            mid_from: 12,
            dense_max_age_minutes: 3,
            active_max_age_minutes: 15,
            mid_max_age_minutes: 20,
            thin_max_age_minutes: 60,
        }
    }
}

impl DensityFill {
    /// Reject values that make the policy do nothing useful without saying so: a zero age makes
    /// every print stale or every chain empty, and a thin class below `mid_from = 0` is unreachable.
    /// The error names the key.
    pub fn validate(&self) -> Result<(), String> {
        let positive = [
            ("surface_window_minutes", self.surface_window_minutes),
            ("density_window_minutes", self.density_window_minutes),
            ("dense_max_age_minutes", self.dense_max_age_minutes),
            ("active_max_age_minutes", self.active_max_age_minutes),
            ("mid_max_age_minutes", self.mid_max_age_minutes),
            ("thin_max_age_minutes", self.thin_max_age_minutes),
        ];
        if let Some((key, _)) = positive.iter().find(|(_, v)| *v == 0) {
            return Err(format!("{key} must be greater than 0"));
        }
        if self.mid_from == 0 {
            return Err("mid_from must be at least 1 (0 makes the thin class unreachable)".into());
        }
        if self.mid_from > self.active_from {
            return Err(format!(
                "mid_from <= active_from is required (got {} and {})",
                self.mid_from, self.active_from
            ));
        }
        if self.active_from > self.dense_from {
            return Err(format!(
                "active_from <= dense_from is required (got {} and {})",
                self.active_from, self.dense_from
            ));
        }
        // the chain is read no further back than the surface window
        let longest = positive[2..].iter().max_by_key(|(_, v)| *v).unwrap();
        if longest.1 > self.surface_window_minutes {
            return Err(format!(
                "{} ({}) is longer than surface_window_minutes ({}): older prints are not in the chain",
                longest.0, longest.1, self.surface_window_minutes
            ));
        }
        Ok(())
    }

    /// The oldest print, in minutes, accepted as the price in a chain with `density` fresh contracts
    pub fn max_print_age_minutes(&self, density: usize) -> u32 {
        if density >= self.dense_from {
            self.dense_max_age_minutes
        } else if density >= self.active_from {
            self.active_max_age_minutes
        } else if density >= self.mid_from {
            self.mid_max_age_minutes
        } else {
            self.thin_max_age_minutes
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn density_fill_accepts_older_prints_in_thinner_chains() {
        let fill = DensityFill::default();
        let ages: Vec<u32> = [200, 130, 129, 55, 54, 12, 11, 0]
            .into_iter()
            .map(|d| fill.max_print_age_minutes(d))
            .collect();
        assert_eq!(ages, vec![3, 3, 15, 15, 20, 20, 60, 60]);
    }

    #[test]
    fn density_fill_validate_names_the_key_it_rejects() {
        assert!(DensityFill::default().validate().is_ok());
        let bad = |f: fn(&mut DensityFill)| {
            let mut d = DensityFill::default();
            f(&mut d);
            d.validate().unwrap_err()
        };
        // zero ages make every print stale or every chain empty
        assert!(bad(|d| d.dense_max_age_minutes = 0).contains("dense_max_age_minutes"));
        assert!(bad(|d| d.surface_window_minutes = 0).contains("surface_window_minutes"));
        assert!(bad(|d| d.density_window_minutes = 0).contains("density_window_minutes"));
        // mid_from = 0 makes the thin class unreachable
        assert!(bad(|d| d.mid_from = 0).contains("mid_from"));
        // the class boundaries must rise: mid <= active <= dense
        assert!(bad(|d| d.active_from = 5).contains("mid_from <= active_from"));
        assert!(bad(|d| d.dense_from = 10).contains("active_from <= dense_from"));
        // a print older than the surface window is not in the chain, so a longer age is a lie
        assert!(bad(|d| d.surface_window_minutes = 30).contains("thin_max_age_minutes"));
    }

    #[test]
    fn fill_policy_defaults_to_fixed_window_and_reads_from_toml_style_json() {
        assert_eq!(FillPolicy::default(), FillPolicy::FixedWindow);
        let fw: FillPolicy = serde_json::from_str(r#"{"kind":"fixed_window"}"#).unwrap();
        assert_eq!(fw, FillPolicy::FixedWindow);
        let alias: FillPolicy = serde_json::from_str(r#"{"kind":"legacy"}"#).unwrap();
        assert_eq!(alias, FillPolicy::FixedWindow);

        let p: FillPolicy =
            serde_json::from_str(r#"{"kind":"density","surface_window_minutes":60}"#).unwrap();
        match p {
            FillPolicy::Density(d) => {
                assert_eq!(d.surface_window_minutes, 60);
                assert_eq!(
                    d.dense_max_age_minutes, 3,
                    "unset fields keep their defaults"
                );
            }
            FillPolicy::FixedWindow => panic!("expected density"),
        }
        assert!(serde_json::from_str::<FillPolicy>(r#"{"kind":"density","typo":1}"#).is_err());
    }

    #[test]
    fn leg_sources_count_each_source() {
        let sources = [
            PriceSource::Print,
            PriceSource::Parity,
            PriceSource::Surface,
            PriceSource::Print,
        ]
        .into_iter()
        .fold(LegSources::default(), LegSources::counting);
        assert_eq!(
            sources,
            LegSources {
                print: 2,
                parity: 1,
                surface: 1,
                stale: 0
            }
        );
        assert_eq!(sources.modelled(), 2);
    }
}
