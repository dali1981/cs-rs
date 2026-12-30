//! End-to-end CLI contract test for SPEC-trustworthy-results R6:
//! a corrupt Finq parquet flatfile must stop `cs backtest` and `cs matrix`
//! with a non-zero exit code, naming symbol, time, and cause.
//! An absent file (`NotFound`) drops the event and exits 0.

use assert_cmd::assert::OutputAssertExt;
use assert_cmd::Command;
use predicates::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{}", std::process::id(), id));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `cs` cut off from the host: its own home, no data-folder variables and no
/// system.toml.
fn isolated_cs_command(home: &Path) -> Command {
    let mut cmd = Command::cargo_bin("cs").expect("cs binary");
    cmd.env("NO_COLOR", "1")
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env_remove("FINQ_DATA_DIR")
        .env_remove("IB_DATA_DIR")
        .env_remove("EARNINGS_DATA_DIR")
        .arg("--no-system-config");
    cmd
}

fn write_earnings_fixture(root: &Path, symbol: &str, date: &str) -> PathBuf {
    let path = root.join("earnings.json");
    let json = format!(
        r#"[{{"symbol":"{symbol}","date":"{date}","time":"AMC","market_cap":100000000000}}]"#
    );
    std::fs::write(&path, json).expect("write earnings.json");
    path
}

fn write_corrupt_option_minute_file(root: &Path, date: &str, symbol: &str) {
    let year = &date[..4];
    let dir = root
        .join("flatfiles")
        .join("options")
        .join("minute_aggs")
        .join(year)
        .join(date);
    std::fs::create_dir_all(&dir).expect("create finq flatfile dir");
    std::fs::write(dir.join(format!("{symbol}.parquet")), b"not parquet")
        .expect("write corrupt parquet");
}

#[test]
fn corrupt_entry_chain_stops_cs_backtest_with_context() {
    let tmp = TempDir::new("cs-r6-backtest-corrupt");
    let earnings = write_earnings_fixture(tmp.path(), "AAPL", "2025-02-11");
    // AMC earnings on Tuesday 2025-02-11 -> entry on 2025-02-11 (or 2025-02-10 if 1 day before)
    write_corrupt_option_minute_file(tmp.path(), "2025-02-10", "AAPL");
    write_corrupt_option_minute_file(tmp.path(), "2025-02-11", "AAPL");

    let mut cmd = isolated_cs_command(tmp.path());
    cmd.args([
        "--data-dir",
        tmp.path().to_str().unwrap(),
        "backtest",
        "--earnings-file",
        earnings.to_str().unwrap(),
        "--start",
        "2025-02-01",
        "--end",
        "2025-02-28",
        "--symbols",
        "AAPL",
        "--no-parallel",
    ]);

    cmd.assert()
        .failure()
        .stdout(predicate::str::contains("Results:").not())
        .stderr(predicate::str::contains("AAPL"))
        .stderr(predicate::str::contains("2025-02-"))
        .stderr(predicate::str::contains("UTC"))
        .stderr(predicate::str::contains("Polars").or(predicate::str::contains("parquet")));
}

#[test]
fn corrupt_entry_chain_stops_cs_matrix_with_context() {
    let tmp = TempDir::new("cs-r6-matrix-corrupt");
    let earnings = write_earnings_fixture(tmp.path(), "AAPL", "2025-02-11");
    write_corrupt_option_minute_file(tmp.path(), "2025-02-10", "AAPL");
    write_corrupt_option_minute_file(tmp.path(), "2025-02-11", "AAPL");

    let mut cmd = isolated_cs_command(tmp.path());
    cmd.args([
        "--data-dir",
        tmp.path().to_str().unwrap(),
        "matrix",
        "--earnings-file",
        earnings.to_str().unwrap(),
        "--start",
        "2025-02-01",
        "--end",
        "2025-02-28",
        "--symbols",
        "AAPL",
        "--vehicles",
        "straddle-long,calendar-call",
        "--no-parallel",
    ]);

    cmd.assert()
        .failure()
        .stdout(predicate::str::contains("Matrix Results:").not())
        .stderr(predicate::str::contains("AAPL"))
        .stderr(predicate::str::contains("2025-02-"))
        .stderr(predicate::str::contains("UTC"))
        .stderr(predicate::str::contains("Polars").or(predicate::str::contains("parquet")));
}

#[test]
fn absent_entry_chain_exits_zero_for_cs_backtest_and_cs_matrix() {
    let tmp = TempDir::new("cs-r6-absent");
    let earnings = write_earnings_fixture(tmp.path(), "AAPL", "2025-02-11");

    let mut bt = isolated_cs_command(tmp.path());
    bt.args([
        "--data-dir",
        tmp.path().to_str().unwrap(),
        "backtest",
        "--earnings-file",
        earnings.to_str().unwrap(),
        "--start",
        "2025-02-01",
        "--end",
        "2025-02-28",
        "--symbols",
        "AAPL",
        "--no-parallel",
    ]);
    bt.assert()
        .success()
        .stdout(predicate::str::contains("Results:"))
        .stdout(predicate::str::contains("NO_MARKET_DATA"));

    let mut mx = isolated_cs_command(tmp.path());
    mx.args([
        "--data-dir",
        tmp.path().to_str().unwrap(),
        "matrix",
        "--earnings-file",
        earnings.to_str().unwrap(),
        "--start",
        "2025-02-01",
        "--end",
        "2025-02-28",
        "--symbols",
        "AAPL",
        "--vehicles",
        "straddle-long,calendar-call",
        "--no-parallel",
    ]);
    mx.assert()
        .success()
        .stdout(predicate::str::contains("Matrix Results:"))
        .stdout(predicate::str::contains(
            "Opportunities: 2 | Executed: 0 | Dropped: 2",
        ));
}

/// A data folder we are not allowed to open must stop the run and say why,
/// not be reported as missing market data.
#[cfg(unix)]
#[test]
fn unreadable_options_folder_stops_cs_backtest_and_says_why() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = TempDir::new("cs-r6-unreadable");
    let earnings = write_earnings_fixture(tmp.path(), "AAPL", "2025-02-11");
    write_corrupt_option_minute_file(tmp.path(), "2025-02-10", "AAPL");
    let options = tmp.path().join("flatfiles").join("options");
    std::fs::set_permissions(&options, std::fs::Permissions::from_mode(0o000))
        .expect("lock folder");

    let output = isolated_cs_command(tmp.path())
        .args([
            "--data-dir",
            tmp.path().to_str().unwrap(),
            "backtest",
            "--earnings-file",
            earnings.to_str().unwrap(),
            "--start",
            "2025-02-01",
            "--end",
            "2025-02-28",
            "--symbols",
            "AAPL",
            "--no-parallel",
        ])
        .output();

    // Restore before asserting so TempDir can clean up.
    std::fs::set_permissions(&options, std::fs::Permissions::from_mode(0o755))
        .expect("unlock folder");

    output
        .expect("run cs")
        .assert()
        .failure()
        .stderr(predicate::str::contains("cannot open"))
        .stderr(predicate::str::contains("Permission denied"));
}

#[test]
fn read_failures_stay_loud_ignores_hostile_system_config() {
    let tmp = TempDir::new("cs-r6-hostile-sys");
    let earnings = write_earnings_fixture(tmp.path(), "AAPL", "2025-02-11");
    let config = tmp.path().join(".config").join("cs");
    std::fs::create_dir_all(&config).expect("create temp cs config dir");
    std::fs::write(config.join("system.toml"), "invalid = [").expect("write hostile system.toml");

    isolated_cs_command(tmp.path())
        .args([
            "--data-dir",
            tmp.path().to_str().unwrap(),
            "backtest",
            "--earnings-file",
            earnings.to_str().unwrap(),
            "--start",
            "2025-02-01",
            "--end",
            "2025-02-28",
            "--symbols",
            "AAPL",
            "--no-parallel",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("Results:"));
}
