//! Demo path smoke test.
//!
//! Verifies the zero-vendor demo backtest command runs hermetically end-to-end
//! (isolated from HOME, XDG_CONFIG_HOME, system.toml, env data dirs, and local
//! ~/polygon/data) and matches fixtures/demo_golden.txt byte-for-byte.
//!
//! Run with:
//!   cargo test --no-default-features -p cs-cli --test demo_smoke
//!
//! Also runs inside `cargo test --workspace`.
//!
//! ## Single source of truth
//!
//! The demo parameters (conf, start, end) are the canonical values.
//! They must stay in sync with:
//!   - scripts/demo_command.sh  (DEMO_CONF, DEMO_START, DEMO_END variables)
//!   - README.md  (quick-start command block)
//!
//! If you change the dates, update all three locations.

use assert_cmd::Command;
use predicates::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

// ── Canonical demo parameters ────────────────────────────────────────────────
// Must match scripts/demo_command.sh and README.md.
const DEMO_CONF: &str = "configs/demo.toml";
const DEMO_START: &str = "2024-08-14";
const DEMO_END: &str = "2024-08-28";
// ─────────────────────────────────────────────────────────────────────────────

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempHome(PathBuf);

impl TempHome {
    fn new(prefix: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{}", std::process::id(), id));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".config")).expect("create temp XDG_CONFIG_HOME");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn config_dir(&self) -> PathBuf {
        self.0.join(".config")
    }
}

impl Drop for TempHome {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Workspace root: cs-cli's manifest dir is cs-cli/, one level up is the root.
fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("cs-cli has a parent directory")
        .to_path_buf()
}

fn isolated_demo_command(root: &Path, temp_home: &TempHome) -> Command {
    let mut cmd = Command::cargo_bin("cs").unwrap();
    cmd.current_dir(root)
        .env("NO_COLOR", "1")
        .env("HOME", temp_home.path())
        .env("XDG_CONFIG_HOME", temp_home.config_dir())
        .env_remove("FINQ_DATA_DIR")
        .env_remove("IB_DATA_DIR")
        .env_remove("EARNINGS_DATA_DIR");
    cmd
}

/// Verify the parameters in this file match scripts/demo_command.sh.
/// Fails fast with a clear message if they drift.
#[test]
fn demo_params_match_shell_script() {
    let root = workspace_root();
    let script = root.join("scripts/demo_command.sh");
    assert!(
        script.exists(),
        "scripts/demo_command.sh not found at {:?}",
        root
    );

    let content = std::fs::read_to_string(&script).expect("could not read scripts/demo_command.sh");

    assert!(
        content.contains(&format!("DEMO_CONF=\"{}\"", DEMO_CONF)),
        "DEMO_CONF mismatch: expected '{}' in scripts/demo_command.sh",
        DEMO_CONF
    );
    assert!(
        content.contains(&format!("DEMO_START=\"{}\"", DEMO_START)),
        "DEMO_START mismatch: expected '{}' in scripts/demo_command.sh",
        DEMO_START
    );
    assert!(
        content.contains(&format!("DEMO_END=\"{}\"", DEMO_END)),
        "DEMO_END mismatch: expected '{}' in scripts/demo_command.sh",
        DEMO_END
    );
}

/// Canonical hermetic demo run. If this test fails, the demo path is broken — fix it.
#[test]
fn demo_backtest_exits_successfully_and_produces_results() {
    let root = workspace_root();
    let temp_home = TempHome::new("cs-demo-empty-home");

    assert!(
        root.join(DEMO_CONF).exists(),
        "{} not found at {:?}",
        DEMO_CONF,
        root
    );
    assert!(
        root.join("fixtures").exists(),
        "fixtures/ directory not found at {:?} — demo data is missing",
        root
    );

    let mut cmd = isolated_demo_command(&root, &temp_home);
    cmd.args([
        "backtest",
        "--data-source",
        "demo",
        "--no-system-config",
        "--conf",
        DEMO_CONF,
        "--start",
        DEMO_START,
        "--end",
        DEMO_END,
    ]);

    let output = cmd
        .assert()
        .success()
        .stdout(predicate::str::contains("Results:"))
        .stdout(predicate::str::contains("Trades Entered"))
        .stdout(predicate::str::contains("NVDA"))
        .get_output()
        .stdout
        .clone();

    let stdout = String::from_utf8(output).expect("demo stdout is valid UTF-8");
    assert!(
        !stdout.contains("Calendar Spread Backtest - Rust Edition"),
        "the stdout banner was removed (layers-hold D5)"
    );
    let results_start = stdout
        .find("Results:")
        .expect("Results: section present in demo stdout");
    let actual_results = &stdout[results_start..];
    let golden_path = root.join("fixtures/demo_golden.txt");
    let expected_results = std::fs::read_to_string(&golden_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", golden_path.display()));
    assert_eq!(
        actual_results, expected_results,
        "demo backtest Results output drifted from fixtures/demo_golden.txt"
    );
}

/// Regression test (`PRG-10`): a hostile `system.toml` breaks the demo run
/// without `--no-system-config`, and is completely ignored with it.
#[test]
fn demo_backtest_is_hermetic_against_hostile_system_config() {
    let root = workspace_root();
    let temp_home = TempHome::new("cs-demo-hostile-sys");
    let cs_config_dir = temp_home.config_dir().join("cs");
    std::fs::create_dir_all(&cs_config_dir).expect("create temp cs config dir");
    // configs/demo.toml does not set max_entry_iv, so system.toml takes effect unless disabled.
    std::fs::write(cs_config_dir.join("system.toml"), "max_entry_iv = 0.001\n")
        .expect("write hostile system.toml");

    let golden_path = root.join("fixtures/demo_golden.txt");
    let expected_results = std::fs::read_to_string(&golden_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", golden_path.display()));

    // Without --no-system-config, the hostile system.toml alters demo output.
    let mut polluted = isolated_demo_command(&root, &temp_home);
    polluted.args([
        "backtest",
        "--data-source",
        "demo",
        "--conf",
        DEMO_CONF,
        "--start",
        DEMO_START,
        "--end",
        DEMO_END,
    ]);
    let polluted_stdout =
        String::from_utf8(polluted.assert().success().get_output().stdout.clone())
            .expect("stdout utf-8");
    let polluted_results = &polluted_stdout[polluted_stdout
        .find("Results:")
        .expect("Results: present in polluted stdout")..];
    assert_ne!(
        polluted_results, expected_results,
        "expected hostile system.toml to change demo output without --no-system-config"
    );

    // With --no-system-config, the hostile system.toml is ignored completely.
    let mut hermetic = isolated_demo_command(&root, &temp_home);
    hermetic.args([
        "backtest",
        "--data-source",
        "demo",
        "--no-system-config",
        "--conf",
        DEMO_CONF,
        "--start",
        DEMO_START,
        "--end",
        DEMO_END,
    ]);
    let hermetic_stdout =
        String::from_utf8(hermetic.assert().success().get_output().stdout.clone())
            .expect("stdout utf-8");
    let hermetic_results = &hermetic_stdout[hermetic_stdout
        .find("Results:")
        .expect("Results: present in hermetic stdout")..];
    assert_eq!(
        hermetic_results, expected_results,
        "demo backtest with --no-system-config drifted from fixtures/demo_golden.txt"
    );
}

/// An ambient `EARNINGS_DATA_DIR` must not replace the demo earnings fixtures.
#[test]
fn demo_backtest_ignores_ambient_earnings_data_dir() {
    let root = workspace_root();
    let temp_home = TempHome::new("cs-demo-ambient-earnings");
    let golden_path = root.join("fixtures/demo_golden.txt");
    let expected_results = std::fs::read_to_string(&golden_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", golden_path.display()));

    let mut cmd = isolated_demo_command(&root, &temp_home);
    cmd.env("EARNINGS_DATA_DIR", "/nonexistent/host/earnings")
        .args([
            "backtest",
            "--data-source",
            "demo",
            "--no-system-config",
            "--conf",
            DEMO_CONF,
            "--start",
            DEMO_START,
            "--end",
            DEMO_END,
        ]);
    cmd.assert()
        .success()
        .stdout(predicate::str::ends_with(expected_results));
}
