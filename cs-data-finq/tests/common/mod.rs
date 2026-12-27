use std::path::{Path, PathBuf};

use chrono::NaiveDate;

/// Build (and create parent directories for) a finq flatfile fixture path (VEN-07):
/// `<data_dir>/flatfiles/<asset>/<dataset>/<YYYY>/<YYYY-MM-DD>/<SYMBOL>.parquet`.
///
/// Keeping finq's on-disk layout in this single test helper isolates integration
/// tests from vendor directory structure.
pub fn finq_flatfile_path(
    data_dir: &Path,
    asset: &str,
    dataset: &str,
    date: NaiveDate,
    symbol: &str,
) -> PathBuf {
    let dir = data_dir
        .join("flatfiles")
        .join(asset)
        .join(dataset)
        .join(date.format("%Y").to_string())
        .join(date.format("%Y-%m-%d").to_string());
    std::fs::create_dir_all(&dir).expect("create finq fixture dir");
    dir.join(format!("{}.parquet", symbol.to_uppercase()))
}
