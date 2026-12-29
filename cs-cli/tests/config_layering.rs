//! `atm-iv` and `pricing-study` layer their config like the run commands do:
//! system.toml < --conf < --data-dir / --pricing-model.
#![cfg(feature = "experimental-cli")]

use assert_cmd::Command;

#[test]
fn atm_iv_and_pricing_study_layer_system_toml_conf_and_flags() {
    let home = std::env::temp_dir().join(format!("cs_layering_{}", std::process::id()));
    let config = home.join(".config/cs");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(
        config.join("system.toml"),
        "[paths]\ndata_dir = \"/from-system\"\n[pricing]\nmodel = \"sticky_delta\"\n",
    )
    .unwrap();
    let conf = home.join("run.toml");
    std::fs::write(
        &conf,
        "[paths]\ndata_dir = \"/from-conf\"\n[pricing]\nmodel = \"sticky_strike\"\n",
    )
    .unwrap();
    let conf = conf.to_str().unwrap();
    let out = home.join("out");
    let out = out.to_str().unwrap();

    // The run itself may fail on the missing data; only the resolved inputs matter
    let stdout = |global: &[&str], command: &str, extra: &[&str]| {
        let output = Command::cargo_bin("cs")
            .expect("cs binary")
            .env("HOME", &home)
            .env_remove("FINQ_DATA_DIR")
            .args(global)
            .args([command, "--symbols", "AAPL", "--output", out])
            .args(["--start", "2024-01-02", "--end", "2024-01-03"])
            .args(extra)
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
    };

    for command in ["atm-iv", "pricing-study"] {
        let expect = |global: &[&str], extra: &[&str], needle: &str| {
            let out = stdout(global, command, extra);
            assert!(
                out.contains(needle),
                "{command} {global:?} {extra:?}: {out}"
            );
        };
        expect(&[], &[], "/from-system\"");
        expect(&[], &["--conf", conf], "/from-conf\"");
        expect(
            &["--data-dir", "/from-flag"],
            &["--conf", conf],
            "/from-flag\"",
        );
        expect(&["--no-system-config"], &[], "polygon/data\"");
        expect(&[], &["--data-source", "demo"], "Data source: Demo");
    }
    let model = |extra: &[&str], needle: &str| {
        let out = stdout(&[], "pricing-study", extra);
        assert!(out.contains(needle), "{extra:?}: {out}");
    };
    model(&[], "Pricing model: StickyDelta");
    model(&["--conf", conf], "Pricing model: StickyStrike");
    model(
        &["--conf", conf, "--pricing-model", "sticky-moneyness"],
        "Pricing model: StickyMoneyness",
    );
    let _ = std::fs::remove_dir_all(&home);
}
