use assert_cmd::Command;
use predicates::prelude::*;

#[test]
fn help_describes_multi_strategy_cli() {
    let mut cmd = Command::cargo_bin("cs").expect("cs binary");
    cmd.args(["--help"]);

    cmd.assert()
        .success()
        .stdout(predicate::str::contains(
            "Options volatility strategy backtest and research CLI",
        ))
        .stdout(predicate::str::contains("Calendar Spread Backtest").not());
}

#[cfg(not(feature = "experimental-cli"))]
#[test]
fn default_help_shows_only_canonical_command_surface() {
    let mut cmd = Command::cargo_bin("cs").expect("cs binary");
    cmd.args(["--help"]);

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("backtest"))
        .stdout(predicate::str::contains("analyze").not())
        .stdout(predicate::str::contains("price").not())
        .stdout(predicate::str::contains("atm-iv").not())
        .stdout(predicate::str::contains("earnings-analysis").not())
        .stdout(predicate::str::contains("campaign").not());
}

#[cfg(feature = "experimental-cli")]
#[test]
fn experimental_help_labels_non_canonical_commands() {
    let mut cmd = Command::cargo_bin("cs").expect("cs binary");
    cmd.args(["--help"]);

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("backtest"))
        .stdout(predicate::str::contains(
            "[experimental] Generate ATM IV time series",
        ))
        .stdout(predicate::str::contains(
            "[experimental] Pricing study against the next print",
        ))
        .stdout(predicate::str::contains("Analyze backtest results").not())
        .stdout(predicate::str::contains("Price a single spread").not())
        .stdout(predicate::str::contains("earnings-analysis").not())
        .stdout(predicate::str::contains("campaign").not());
}

#[cfg(feature = "experimental-cli")]
#[test]
fn removed_stub_commands_are_rejected() {
    for name in ["price", "analyze", "earnings-analysis"] {
        let mut cmd = Command::cargo_bin("cs").expect("cs binary");
        cmd.args([name, "--help"]);
        cmd.assert()
            .failure()
            .stderr(predicate::str::contains("unrecognized subcommand"));
    }
}

#[cfg(feature = "experimental-cli")]
#[test]
fn removed_atm_iv_plot_flag_is_rejected() {
    let mut cmd = Command::cargo_bin("cs").expect("cs binary");
    cmd.args(["atm-iv", "--plot", "--help"]);
    cmd.assert()
        .failure()
        .stderr(predicate::str::contains("unexpected argument '--plot'"));
}
