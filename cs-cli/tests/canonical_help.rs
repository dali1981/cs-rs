use assert_cmd::Command;
use predicates::prelude::*;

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
            "[experimental] Analyze backtest results",
        ))
        .stdout(predicate::str::contains(
            "[experimental] Price a single spread",
        ))
        .stdout(predicate::str::contains(
            "[experimental] Generate ATM IV time series",
        ))
        .stdout(predicate::str::contains(
            "[experimental] Analyze earnings event impacts",
        ))
        .stdout(predicate::str::contains(
            "[experimental] Run campaign-based backtest",
        ));
}
