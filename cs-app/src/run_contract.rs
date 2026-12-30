//! Serialized run-config metadata payload written beside backtest results.

use cs_backtest::BacktestConfig;
use serde::{Deserialize, Serialize};

use crate::{DataSourceConfig, EarningsSourceConfig};

/// Serialized `run_config` payload written beside backtest results, keeping
/// `data_source` and `earnings_source` at the top level alongside the
/// flattened `BacktestConfig`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedRunConfig {
    pub data_source: DataSourceConfig,
    pub earnings_source: EarningsSourceConfig,
    #[serde(flatten)]
    pub config: BacktestConfig,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn recorded_run_config_flattens_data_source_at_top_level() {
        let recorded = RecordedRunConfig {
            data_source: DataSourceConfig::for_data_dir(PathBuf::from("/tmp/polygon")),
            earnings_source: EarningsSourceConfig::default(),
            config: BacktestConfig::default(),
        };
        let value = serde_json::to_value(&recorded).unwrap();
        assert_eq!(value["data_source"]["provider"], "finq");
        assert_eq!(value["data_source"]["data_dir"], "/tmp/polygon");
        assert_eq!(value["earnings_source"]["type"], "provider");
        assert_eq!(value["earnings_source"]["source"], "nasdaq");
        assert!(value.get("config").is_none());
        assert!(value.get("data_dir").is_none());
        assert!(value.get("start_date").is_some());
        assert!(value.get("earnings_source").is_some());
        let round_trip: RecordedRunConfig = serde_json::from_value(value).unwrap();
        assert_eq!(round_trip.data_source, recorded.data_source);
        assert_eq!(round_trip.earnings_source, recorded.earnings_source);
    }

    #[test]
    fn recorded_run_config_round_trips_demo_sources() {
        let recorded = RecordedRunConfig {
            data_source: DataSourceConfig::Demo,
            earnings_source: EarningsSourceConfig::Demo,
            config: BacktestConfig::default(),
        };
        let value = serde_json::to_value(&recorded).unwrap();
        assert_eq!(value["data_source"]["provider"], "demo");
        assert_eq!(value["earnings_source"]["type"], "demo");
        assert!(value.get("data_dir").is_none());
        let round_trip: RecordedRunConfig = serde_json::from_value(value).unwrap();
        assert_eq!(round_trip.data_source, DataSourceConfig::Demo);
        assert_eq!(round_trip.earnings_source, EarningsSourceConfig::Demo);
    }

    #[test]
    fn recorded_run_config_deserializes_legacy_json_with_top_level_data_dir() {
        let recorded = RecordedRunConfig {
            data_source: DataSourceConfig::Demo,
            earnings_source: EarningsSourceConfig::Demo,
            config: BacktestConfig::default(),
        };
        let mut value = serde_json::to_value(&recorded).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .insert("data_dir".into(), serde_json::json!("/tmp/legacy"));
        let round_trip: RecordedRunConfig = serde_json::from_value(value).unwrap();
        assert_eq!(round_trip.data_source, DataSourceConfig::Demo);
        assert_eq!(round_trip.earnings_source, EarningsSourceConfig::Demo);
        assert_eq!(round_trip.config.start_date, recorded.config.start_date);
    }
}
