//! Parquet/JSON persistence for run artifacts (matrix rows, portfolio reports, ATM IV).

use std::path::Path;

use polars::prelude::*;

/// Failure to read or write an artifact.
#[derive(Debug, thiserror::Error)]
pub enum ArtifactError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Polars(#[from] PolarsError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    UnsupportedExtension(String),
    #[error("unsupported matrix schema_version {found} (this build reads {supported})")]
    UnsupportedSchemaVersion { found: u32, supported: u32 },
    #[error("{0}")]
    Parse(String),
    #[error("{0}")]
    Validation(String),
    #[error("{context}")]
    Context {
        context: String,
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

pub type Result<T, E = ArtifactError> = std::result::Result<T, E>;

trait Context<T> {
    fn with_context(self, f: impl FnOnce() -> String) -> Result<T>;
}

impl<T, E: std::error::Error + Send + Sync + 'static> Context<T> for std::result::Result<T, E> {
    fn with_context(self, f: impl FnOnce() -> String) -> Result<T> {
        self.map_err(|e| ArtifactError::Context {
            context: f(),
            source: Box::new(e),
        })
    }
}

macro_rules! parse_err {
    ($($arg:tt)*) => { ArtifactError::Parse(format!($($arg)*)) };
}
macro_rules! bail {
    ($($arg:tt)*) => { return Err(parse_err!($($arg)*)) };
}
macro_rules! ensure {
    ($cond:expr, $($arg:tt)*) => {
        if !$cond {
            bail!($($arg)*);
        }
    };
}

mod atm_iv;
mod matrix;
mod portfolio;
mod portfolio_backtest;

pub use atm_iv::{write_atm_iv_parquet, write_minute_aligned_iv_parquet};
pub use matrix::{
    read_matrix_drop_counts, read_matrix_snapshots, rows_to_dataframe, write_daily_mark_rows,
    write_matrix_drop_rows, write_matrix_rows,
};
pub use portfolio::{
    write_portfolio_allocation_result, write_pure_signal_reports, write_risk_response_curves,
};
pub use portfolio_backtest::{write_portfolio_backtest_result, PortfolioBacktestArtifact};

/// Write `contents` to `path` through a temporary file in the same directory and a rename, so a
/// failed write never leaves a half-written file where the previous results were.
pub fn write_atomic(path: &Path, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other(format!("{} has no file name", path.display())))?;
    let tmp = path.with_file_name(format!(".{}.tmp", name.to_string_lossy()));
    let written = std::fs::write(&tmp, contents).and_then(|()| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

fn write_parquet_atomic(df: &mut DataFrame, output_path: &Path) -> Result<()> {
    let name = output_path
        .file_name()
        .ok_or_else(|| parse_err!("{} has no file name", output_path.display()))?;
    let tmp = output_path.with_file_name(format!(
        ".{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id()
    ));
    let write_res = (|| -> Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        ParquetWriter::new(&mut file).finish(df)?;
        std::fs::rename(&tmp, output_path)?;
        Ok(())
    })();
    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    write_res
}

/// Validate that a matrix output path has a supported `.parquet` or `.json` extension.
pub fn validate_output_extension(path: &Path, flag: &str) -> Result<bool> {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("parquet") => Ok(true),
        Some("json") => Ok(false),
        other => Err(ArtifactError::UnsupportedExtension(format!(
            "unsupported extension {:?} for {flag} {}: use .parquet or .json",
            other,
            path.display()
        ))),
    }
}
