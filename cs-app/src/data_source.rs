use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// `~/polygon/data`, ignoring the environment: the lowest config layer
pub fn default_data_dir_path() -> PathBuf {
    std::env::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("polygon/data")
}

/// `FINQ_DATA_DIR`, else [`default_data_dir_path`]
fn default_finq_data_dir() -> PathBuf {
    std::env::var_os("FINQ_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(default_data_dir_path)
}

/// Demo fixtures directory: `DEMO_FIXTURES_DIR`, else `./fixtures`
pub fn demo_fixtures_dir() -> PathBuf {
    std::env::var("DEMO_FIXTURES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("fixtures"))
}

/// Market data provider configuration (composition concern).
///
/// Specifies which provider to use for options and equity market data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "provider", rename_all = "lowercase")]
pub enum DataSourceConfig {
    Finq { data_dir: PathBuf },
    Ib { data_dir: PathBuf },
    Demo,
}

impl Default for DataSourceConfig {
    fn default() -> Self {
        Self::Finq {
            data_dir: default_finq_data_dir(),
        }
    }
}

impl DataSourceConfig {
    /// Construct the default provider configuration for a data directory.
    pub fn for_data_dir(data_dir: PathBuf) -> Self {
        Self::Finq { data_dir }
    }

    /// Resolve a provider name and directories into a [`DataSourceConfig`],
    /// consulting `IB_DATA_DIR` when `--data-source ib` is chosen without an
    /// explicit `ib_data_dir`.
    pub fn resolve(
        provider: &str,
        data_dir: PathBuf,
        ib_data_dir: Option<PathBuf>,
    ) -> Result<Self> {
        let ib_env_dir = std::env::var("IB_DATA_DIR").ok().map(PathBuf::from);
        Self::resolve_with_ib_env(provider, data_dir, ib_data_dir, ib_env_dir)
    }

    /// Pure variant of [`Self::resolve`] taking `IB_DATA_DIR` explicitly.
    pub fn resolve_with_ib_env(
        provider: &str,
        data_dir: PathBuf,
        ib_data_dir: Option<PathBuf>,
        ib_env_dir: Option<PathBuf>,
    ) -> Result<Self> {
        match provider.to_lowercase().as_str() {
            "ib" => {
                let resolved_ib_dir = ib_data_dir.or(ib_env_dir).ok_or_else(|| {
                    anyhow::anyhow!(
                        "IB data directory required when using --data-source ib. \
                         Set --ib-data-dir or IB_DATA_DIR environment variable."
                    )
                })?;
                Ok(Self::Ib {
                    data_dir: resolved_ib_dir,
                })
            }
            "finq" => Ok(Self::Finq { data_dir }),
            "demo" => Ok(Self::Demo),
            unknown => Err(anyhow::anyhow!(
                "Unsupported data source '{}'. Valid values: finq, ib, demo",
                unknown
            )),
        }
    }

    pub fn data_dir(&self) -> Option<&PathBuf> {
        match self {
            Self::Finq { data_dir } => Some(data_dir),
            Self::Ib { data_dir } => Some(data_dir),
            Self::Demo => None,
        }
    }

    /// Human-readable label naming the configuration layer that supplied `data_dir`.
    pub fn describe_dir_source(&self, from_cli_or_env: bool, default_dir: &Path) -> &'static str {
        match self {
            Self::Demo => "demo fixtures (DEMO_FIXTURES_DIR or ./fixtures)",
            Self::Ib { .. } => "--ib-data-dir or IB_DATA_DIR",
            Self::Finq { data_dir } => {
                if from_cli_or_env {
                    "--data-dir or FINQ_DATA_DIR"
                } else if data_dir.as_path() == default_dir {
                    "default (~/polygon/data)"
                } else {
                    "[paths] data_dir in a config file"
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_with_ib_env_covers_supported_and_error_cases() {
        let finq_dir = PathBuf::from("/data/finq");
        let ib_arg = PathBuf::from("/data/ib-arg");
        let ib_env = PathBuf::from("/data/ib-env");

        assert_eq!(
            DataSourceConfig::resolve_with_ib_env("finq", finq_dir.clone(), None, None).unwrap(),
            DataSourceConfig::Finq {
                data_dir: finq_dir.clone()
            }
        );
        assert_eq!(
            DataSourceConfig::resolve_with_ib_env(
                "IB",
                finq_dir.clone(),
                Some(ib_arg.clone()),
                Some(ib_env.clone())
            )
            .unwrap(),
            DataSourceConfig::Ib { data_dir: ib_arg }
        );
        assert_eq!(
            DataSourceConfig::resolve_with_ib_env(
                "ib",
                finq_dir.clone(),
                None,
                Some(ib_env.clone())
            )
            .unwrap(),
            DataSourceConfig::Ib { data_dir: ib_env }
        );

        assert_eq!(
            DataSourceConfig::resolve_with_ib_env("DEMO", finq_dir.clone(), None, None).unwrap(),
            DataSourceConfig::Demo
        );

        let missing = DataSourceConfig::resolve_with_ib_env("ib", finq_dir.clone(), None, None)
            .unwrap_err()
            .to_string();
        assert!(missing.contains("IB_DATA_DIR"), "{missing}");

        let unknown = DataSourceConfig::resolve_with_ib_env("polygon", finq_dir, None, None)
            .unwrap_err()
            .to_string();
        assert!(unknown.contains("Unsupported data source"), "{unknown}");
        assert!(unknown.contains("demo"), "{unknown}");
    }

    #[test]
    fn for_data_dir_and_describe_dir_source() {
        let default_dir = Path::new("/default/polygon/data");
        let custom_dir = PathBuf::from("/custom/data");

        let default_src = DataSourceConfig::for_data_dir(default_dir.to_path_buf());
        assert_eq!(default_src.data_dir(), Some(&default_dir.to_path_buf()));
        assert_eq!(
            default_src.describe_dir_source(false, default_dir),
            "default (~/polygon/data)"
        );
        assert_eq!(
            default_src.describe_dir_source(true, default_dir),
            "--data-dir or FINQ_DATA_DIR"
        );

        let custom_src = DataSourceConfig::for_data_dir(custom_dir.clone());
        assert_eq!(
            custom_src.describe_dir_source(false, default_dir),
            "[paths] data_dir in a config file"
        );

        let ib_src = DataSourceConfig::Ib {
            data_dir: custom_dir,
        };
        assert_eq!(
            ib_src.describe_dir_source(false, default_dir),
            "--ib-data-dir or IB_DATA_DIR"
        );

        assert_eq!(DataSourceConfig::Demo.data_dir(), None);
        assert_eq!(
            DataSourceConfig::Demo.describe_dir_source(false, default_dir),
            "demo fixtures (DEMO_FIXTURES_DIR or ./fixtures)"
        );
    }

    #[test]
    fn data_source_config_serde_round_trip() {
        let finq = DataSourceConfig::for_data_dir(PathBuf::from("/tmp/finq"));
        let json = serde_json::to_string(&finq).unwrap();
        assert!(json.contains("\"provider\":\"finq\""), "{json}");
        let round_trip: DataSourceConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(round_trip, finq);

        let ib = DataSourceConfig::Ib {
            data_dir: PathBuf::from("/tmp/ib"),
        };
        let ib_json = serde_json::to_string(&ib).unwrap();
        assert!(ib_json.contains("\"provider\":\"ib\""), "{ib_json}");
        let ib_round_trip: DataSourceConfig = serde_json::from_str(&ib_json).unwrap();
        assert_eq!(ib_round_trip, ib);

        let demo_json = serde_json::to_string(&DataSourceConfig::Demo).unwrap();
        assert!(demo_json.contains("\"provider\":\"demo\""), "{demo_json}");
        let demo_rt: DataSourceConfig = serde_json::from_str(&demo_json).unwrap();
        assert_eq!(demo_rt, DataSourceConfig::Demo);
    }
}
