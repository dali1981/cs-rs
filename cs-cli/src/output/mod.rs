//! Output handling for displaying and saving results

pub mod atm_iv;
pub mod backtest;
pub mod campaign;
pub mod investment_io;
pub mod structured_df;

pub use backtest::BacktestOutputHandler;
pub use campaign::CampaignOutputHandler;

use std::path::Path;

use anyhow::Result;

/// A statistic with `decimals` places and a `suffix`, or `n/a` when it is undefined (one trade
/// has no standard deviation; a Sharpe needs dispersion). Never a made-up 0.00.
pub fn or_na(value: Option<f64>, decimals: usize, suffix: &str) -> String {
    value.map_or_else(|| "n/a".to_string(), |v| format!("{v:.decimals$}{suffix}"))
}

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

/// The directory that will hold `path` must exist: a run that fails only when it tries to save
/// has lost its results. `flag` names the option in the error.
pub fn check_parent_dir(path: &Path, flag: &str) -> Result<()> {
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    anyhow::ensure!(
        parent.is_dir(),
        "{flag} {}: the directory {} does not exist",
        path.display(),
        parent.display()
    );
    Ok(())
}

/// A symbol as a file-name stem: letters, digits, `-`, `_` and `.` stay, anything else (a path
/// separator in particular) becomes `_`, and a leading `.` is covered so `..` cannot climb.
pub fn safe_file_stem(symbol: &str) -> String {
    let stem: String = symbol
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if stem.starts_with('.') || stem.is_empty() {
        format!("_{stem}")
    } else {
        stem
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("cs_output_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_undefined_statistic_prints_n_a_not_zero() {
        assert_eq!(or_na(None, 2, "%"), "n/a");
        assert_eq!(or_na(Some(0.0), 2, "%"), "0.00%");
        assert_eq!(or_na(Some(12.3456), 2, ""), "12.35");
    }

    #[test]
    fn write_atomic_replaces_the_file_and_leaves_no_temporary() {
        let dir = temp_dir("atomic");
        let file = dir.join("results.json");
        write_atomic(&file, "first").unwrap();
        write_atomic(&file, "second").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "second");
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["results.json"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failed_write_keeps_the_previous_results_and_cleans_up() {
        let dir = temp_dir("atomic_fail");
        let file = dir.join("results.json");
        write_atomic(&file, "kept").unwrap();
        // a directory where the temporary file must go makes the write fail
        std::fs::create_dir(dir.join(".results.json.tmp")).unwrap();
        assert!(write_atomic(&file, "lost").is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "kept");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn check_parent_dir_needs_an_existing_directory() {
        let dir = temp_dir("parent");
        assert!(check_parent_dir(&dir.join("r.json"), "--output").is_ok());
        assert!(check_parent_dir(Path::new("r.json"), "--output").is_ok());
        let err = check_parent_dir(&dir.join("missing/r.json"), "--output").unwrap_err();
        assert!(err.to_string().contains("--output"), "{err}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_symbol_cannot_climb_out_of_the_output_directory() {
        assert_eq!(safe_file_stem("AAPL"), "AAPL");
        assert_eq!(safe_file_stem("BRK.B"), "BRK.B");
        assert_eq!(safe_file_stem("../../other"), "_.._.._other");
        assert_eq!(safe_file_stem(".."), "_..");
        assert_eq!(safe_file_stem("a/b\\c"), "a_b_c");
        assert_eq!(safe_file_stem(""), "_");
    }
}
