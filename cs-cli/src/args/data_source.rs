//! CLI wrapper for the market data provider

use std::path::PathBuf;

use clap::ValueEnum;
use cs_app::DataSourceConfig;

/// Market data source provider
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub enum DataSourceArg {
    #[default]
    Finq,
    Ib,
    Demo,
}

impl DataSourceArg {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Finq => "finq",
            Self::Ib => "ib",
            Self::Demo => "demo",
        }
    }

    pub fn into_data_source_config(
        self,
        data_dir: PathBuf,
        ib_data_dir: Option<PathBuf>,
    ) -> anyhow::Result<DataSourceConfig> {
        DataSourceConfig::resolve(self.as_str(), data_dir, ib_data_dir)
    }
}
