use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::PathBuf;

/// Earnings calendar data provider (composition concern, mapped to vendor adapters in `cs-app`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum EarningsProvider {
    /// NASDAQ official API (most reliable; the default)
    #[default]
    Nasdaq,
    /// TradingView scanner. Its snapshot on this machine held 295 of
    /// Nasdaq's 1,702 July 2025 events, so it is no longer the default (RS-6.4)
    TradingView,
    /// Yahoo Finance
    Yahoo,
}

impl fmt::Display for EarningsProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nasdaq => write!(f, "Nasdaq"),
            Self::TradingView => write!(f, "TradingView"),
            Self::Yahoo => write!(f, "Yahoo"),
        }
    }
}

impl std::str::FromStr for EarningsProvider {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "nasdaq" => Ok(Self::Nasdaq),
            "tradingview" | "tv" => Ok(Self::TradingView),
            "yahoo" | "yf" => Ok(Self::Yahoo),
            _ => Err(format!(
                "Invalid earnings provider '{}'. Valid values: nasdaq, tradingview, yahoo",
                s
            )),
        }
    }
}

/// `~/trading_project/nasdaq_earnings/data`, ignoring the environment
pub fn default_earnings_dir_path() -> PathBuf {
    std::env::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("trading_project/nasdaq_earnings/data")
}

/// `EARNINGS_DATA_DIR`, else [`default_earnings_dir_path`]
fn default_earnings_dir() -> PathBuf {
    std::env::var_os("EARNINGS_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(default_earnings_dir_path)
}

/// Unified earnings source configuration (composition concern).
///
/// Encapsulates both WHERE earnings data comes from (file or provider directory)
/// and HOW to interpret it (provider type for directory-based sources).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum EarningsSourceConfig {
    /// Load from a custom file (Parquet or JSON, auto-detected by extension)
    File { path: PathBuf },

    /// Load from earnings-rs provider directory
    Provider {
        #[serde(default = "default_earnings_dir")]
        dir: PathBuf,
        #[serde(default)]
        source: EarningsProvider,
    },

    /// Load from demo fixture data (DEMO_FIXTURES_DIR or ./fixtures)
    Demo,
}

impl Default for EarningsSourceConfig {
    fn default() -> Self {
        Self::Provider {
            dir: default_earnings_dir(),
            source: EarningsProvider::default(),
        }
    }
}

impl fmt::Display for EarningsSourceConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File { path } => write!(f, "File: {}", path.display()),
            Self::Provider { dir, source } => {
                write!(f, "{} (dir: {})", source, dir.display())
            }
            Self::Demo => write!(f, "Demo (fixtures)"),
        }
    }
}

impl EarningsSourceConfig {
    /// Create a File variant
    pub fn file(path: PathBuf) -> Self {
        Self::File { path }
    }

    /// Create a Provider variant with specified source and directory
    pub fn provider(source: EarningsProvider, dir: PathBuf) -> Self {
        Self::Provider { dir, source }
    }

    /// Create a Provider variant with specified source and default directory
    pub fn provider_default_dir(source: EarningsProvider) -> Self {
        Self::Provider {
            dir: default_earnings_dir(),
            source,
        }
    }

    /// Check if this is a file-based source
    pub fn is_file(&self) -> bool {
        matches!(self, Self::File { .. })
    }

    /// Get the directory path (only for Provider variant)
    pub fn dir(&self) -> Option<&PathBuf> {
        match self {
            Self::Provider { dir, .. } => Some(dir),
            Self::File { .. } | Self::Demo => None,
        }
    }

    /// Get the file path (only for File variant)
    pub fn file_path(&self) -> Option<&PathBuf> {
        match self {
            Self::File { path } => Some(path),
            Self::Provider { .. } | Self::Demo => None,
        }
    }

    /// Get the provider (only for Provider variant)
    pub fn provider_source(&self) -> Option<EarningsProvider> {
        match self {
            Self::Provider { source, .. } => Some(*source),
            Self::File { .. } | Self::Demo => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn earnings_provider_default_display_parse_and_serde() {
        assert_eq!(EarningsProvider::default(), EarningsProvider::Nasdaq);
        assert_eq!(EarningsProvider::Nasdaq.to_string(), "Nasdaq");
        assert_eq!(EarningsProvider::TradingView.to_string(), "TradingView");
        assert_eq!(EarningsProvider::Yahoo.to_string(), "Yahoo");

        assert_eq!(
            EarningsProvider::from_str("nasdaq").unwrap(),
            EarningsProvider::Nasdaq
        );
        assert_eq!(
            EarningsProvider::from_str("NASDAQ").unwrap(),
            EarningsProvider::Nasdaq
        );
        assert_eq!(
            EarningsProvider::from_str("tradingview").unwrap(),
            EarningsProvider::TradingView
        );
        assert_eq!(
            EarningsProvider::from_str("TV").unwrap(),
            EarningsProvider::TradingView
        );
        assert_eq!(
            EarningsProvider::from_str("yahoo").unwrap(),
            EarningsProvider::Yahoo
        );
        assert_eq!(
            EarningsProvider::from_str("Yf").unwrap(),
            EarningsProvider::Yahoo
        );
        let err = EarningsProvider::from_str("bloomberg").unwrap_err();
        assert!(err.contains("Invalid earnings provider"), "{err}");

        for provider in [
            EarningsProvider::Nasdaq,
            EarningsProvider::TradingView,
            EarningsProvider::Yahoo,
        ] {
            let json = serde_json::to_string(&provider).unwrap();
            let round_trip: EarningsProvider = serde_json::from_str(&json).unwrap();
            assert_eq!(round_trip, provider);
        }
    }

    #[test]
    fn earnings_source_config_constructors_accessors_display_and_serde() {
        let default_cfg = EarningsSourceConfig::default();
        assert!(!default_cfg.is_file());
        assert_eq!(
            default_cfg.provider_source(),
            Some(EarningsProvider::Nasdaq)
        );
        assert!(default_cfg.dir().is_some());
        assert!(default_cfg.file_path().is_none());

        let file_path = PathBuf::from("/tmp/earnings.parquet");
        let file_cfg = EarningsSourceConfig::file(file_path.clone());
        assert!(file_cfg.is_file());
        assert_eq!(file_cfg.file_path(), Some(&file_path));
        assert!(file_cfg.dir().is_none());
        assert!(file_cfg.provider_source().is_none());
        assert_eq!(file_cfg.to_string(), "File: /tmp/earnings.parquet");

        let dir_path = PathBuf::from("/tmp/earnings_dir");
        let provider_cfg =
            EarningsSourceConfig::provider(EarningsProvider::Yahoo, dir_path.clone());
        assert!(!provider_cfg.is_file());
        assert_eq!(provider_cfg.dir(), Some(&dir_path));
        assert_eq!(provider_cfg.file_path(), None);
        assert_eq!(
            provider_cfg.provider_source(),
            Some(EarningsProvider::Yahoo)
        );
        assert_eq!(provider_cfg.to_string(), "Yahoo (dir: /tmp/earnings_dir)");

        let default_dir_cfg =
            EarningsSourceConfig::provider_default_dir(EarningsProvider::TradingView);
        assert_eq!(
            default_dir_cfg.provider_source(),
            Some(EarningsProvider::TradingView)
        );
        assert!(default_dir_cfg.dir().is_some());

        let provider_json = serde_json::to_string(&provider_cfg).unwrap();
        assert!(
            provider_json.contains("\"type\":\"provider\""),
            "{provider_json}"
        );
        assert!(
            provider_json.contains("\"source\":\"yahoo\""),
            "{provider_json}"
        );
        let provider_rt: EarningsSourceConfig = serde_json::from_str(&provider_json).unwrap();
        assert_eq!(provider_rt, provider_cfg);

        let file_json = serde_json::to_string(&file_cfg).unwrap();
        assert!(file_json.contains("\"type\":\"file\""), "{file_json}");
        let file_rt: EarningsSourceConfig = serde_json::from_str(&file_json).unwrap();
        assert_eq!(file_rt, file_cfg);

        let demo_cfg = EarningsSourceConfig::Demo;
        assert!(!demo_cfg.is_file());
        assert!(demo_cfg.dir().is_none());
        assert!(demo_cfg.file_path().is_none());
        assert!(demo_cfg.provider_source().is_none());
        assert_eq!(demo_cfg.to_string(), "Demo (fixtures)");
        let demo_json = serde_json::to_string(&demo_cfg).unwrap();
        assert!(demo_json.contains("\"type\":\"demo\""), "{demo_json}");
        let demo_rt: EarningsSourceConfig = serde_json::from_str(&demo_json).unwrap();
        assert_eq!(demo_rt, demo_cfg);
    }
}
