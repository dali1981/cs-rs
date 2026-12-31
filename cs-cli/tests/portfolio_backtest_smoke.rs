//! `cs backtest --account-equity` on the hermetic demo fixtures.

use assert_cmd::Command;
use std::path::{Path, PathBuf};

/// Empty HOME and output directory, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("cs-pf-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn demo(home: &Scratch, extra: &[&str]) -> Command {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut cmd = Command::cargo_bin("cs").unwrap();
    cmd.current_dir(root)
        .env("NO_COLOR", "1")
        .env("HOME", &home.0)
        .env("XDG_CONFIG_HOME", &home.0)
        .env_remove("FINQ_DATA_DIR")
        .env_remove("IB_DATA_DIR")
        .env_remove("EARNINGS_DATA_DIR")
        .args([
            "backtest",
            "--data-source",
            "demo",
            "--no-system-config",
            "--conf",
            "configs/demo.toml",
            "--start",
            "2024-08-14",
            "--end",
            "2024-08-28",
        ])
        .args(extra);
    cmd
}

fn stdout_of(mut cmd: Command) -> String {
    let out = cmd.assert().success().get_output().stdout.clone();
    String::from_utf8(out).unwrap()
}

fn json(path: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn sizes_the_trade_and_writes_json_and_parquet() {
    let dir = Scratch::new("sized");
    let (js, pq) = (dir.file("r.json"), dir.file("r.parquet"));
    for out in [&js, &pq] {
        let stdout = stdout_of(demo(
            &dir,
            &[
                "--account-equity",
                "100000",
                "--output",
                out.to_str().unwrap(),
            ],
        ));
        assert!(stdout.contains("chronological portfolio"), "{stdout}");
        assert!(stdout.contains("Unresolved Exits"), "{stdout}");
    }
    let report = json(&js);
    assert_eq!(report["sized_trades"].as_array().unwrap().len(), 1);
    assert!(!report["equity_curve"].as_array().unwrap().is_empty());
    assert!(report["unresolved_exits"].as_array().unwrap().is_empty());
    assert_eq!(report["run_config"]["parallel"], false);
    for side in [
        "equity_curve",
        "sized_trades",
        "decisions",
        "unresolved_exits",
        "attributions",
        "dropped_events",
    ] {
        assert!(dir.file(&format!("r_{side}.parquet")).is_file(), "{side}");
    }
}

#[test]
fn an_account_too_small_for_one_lot_skips_the_trade() {
    let dir = Scratch::new("skip");
    let js = dir.file("r.json");
    stdout_of(demo(
        &dir,
        &["--account-equity", "100", "--output", js.to_str().unwrap()],
    ));
    let report = json(&js);
    assert!(report["sized_trades"].as_array().unwrap().is_empty());
    assert_eq!(
        report["decisions"][0]["skip_reason"],
        "min_lot_exceeds_risk_budget"
    );
}

#[test]
fn an_explicit_policy_with_daily_marks_runs() {
    let dir = Scratch::new("policy");
    let js = dir.file("r.json");
    stdout_of(demo(
        &dir,
        &[
            "--account-equity",
            "100000",
            "--sizing-policy",
            "target-vol",
            "--target-risk",
            "0.15",
            "--risk-measure",
            "bs-stress",
            "--daily-marks",
            "--option-only",
            "--output",
            js.to_str().unwrap(),
        ],
    ));
    assert_eq!(json(&js)["run_config"]["capture_daily_marks"], true);
}

#[test]
fn bad_portfolio_flags_fail_before_the_run() {
    let dir = Scratch::new("reject");
    let cases: [(&[&str], &str); 7] = [
        (&["--daily-marks"], "--account-equity"),
        (&["--option-only"], "--account-equity"),
        (&["--risk-measure", "max-loss"], "--account-equity"),
        (&["--account-equity", "0"], "--account-equity"),
        (
            &["--account-equity", "1000", "--sizing-policy", "target-vol"],
            "--target-risk",
        ),
        (
            &["--account-equity", "1000", "--target-risk", "0.1"],
            "--sizing-policy",
        ),
        (
            &[
                "--account-equity",
                "1000",
                "--sizing-policy",
                "target-vol",
                "--target-risk",
                "0.15",
                "--risk-measure",
                "max-loss",
            ],
            "cannot be combined",
        ),
    ];
    for (flags, named) in cases {
        let out = demo(&dir, flags).assert().failure().get_output().clone();
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(stderr.contains(named), "{flags:?}: {stderr}");
        assert!(!String::from_utf8_lossy(&out.stdout).contains("Results"));
    }
}

#[test]
fn options_the_portfolio_cannot_report_are_rejected() {
    let dir = Scratch::new("inert");
    let toml = |name: &str, body: &str| {
        let path = dir.file(name);
        std::fs::write(&path, body).unwrap();
        path.to_str().unwrap().to_owned()
    };
    let basis = toml("basis.toml", "[metrics]\nreturn_basis = \"premium\"\n");
    let attribution = toml(
        "attr.toml",
        "[hedging]\nenabled = true\n[attribution]\nenabled = true\n",
    );
    let realized = toml(
        "rv.toml",
        "[hedging]\nenabled = true\ntrack_realized_vol = true\n",
    );
    let cases: [(&[&str], &str); 6] = [
        (&["--return-basis", "capital-required"], "account equity"),
        (&["--conf", &basis], "account equity"),
        (
            &["--hedge", "--attribution"],
            "attribution is not yet supported",
        ),
        (
            &["--conf", &attribution],
            "attribution is not yet supported",
        ),
        (&["--hedge", "--track-realized-vol"], "realized-vol"),
        (&["--conf", &realized], "realized-vol"),
    ];
    for (flags, named) in cases {
        let mut cmd = demo(&dir, &["--account-equity", "100000"]);
        cmd.args(flags);
        let out = cmd.assert().failure().get_output().clone();
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(stderr.contains(named), "{flags:?}: {stderr}");
        assert!(!String::from_utf8_lossy(&out.stdout).contains("Results"));
    }
    let default = toml(
        "default.toml",
        "[metrics]\nreturn_basis = \"capital-required\"\n",
    );
    stdout_of(demo(
        &dir,
        &["--account-equity", "100000", "--conf", &default],
    ));
}
