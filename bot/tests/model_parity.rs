use money_printer::{load_quotes_csv, run_backtest, Model, RiskConfig};
use std::fs;
use std::path::PathBuf;

fn root(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(path)
}

#[test]
fn rust_runtime_matches_pickle_source_vectors() {
    let model = Model::load(root("models/model_v3.json")).expect("portable model loads");
    let text = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/model_parity.csv"),
    )
    .unwrap();
    for (line_no, line) in text.lines().skip(1).enumerate() {
        let parts: Vec<&str> = line.split(',').collect();
        let expected_raw: f64 = parts[0].parse().unwrap();
        let expected_cal: f64 = parts[1].parse().unwrap();
        let features: Vec<f64> = parts[2..].iter().map(|v| v.parse().unwrap()).collect();
        let (raw, cal) = model.predict(&features).unwrap();
        assert!(
            (raw - expected_raw).abs() < 1e-9,
            "raw mismatch at vector {}: {} vs {}",
            line_no,
            raw,
            expected_raw
        );
        assert!(
            (cal - expected_cal).abs() < 1e-9,
            "cal mismatch at vector {}: {} vs {}",
            line_no,
            cal,
            expected_cal
        );
    }
}

#[test]
fn corrected_fee_aware_oos_replay_is_reproducible() {
    let model = Model::load(root("models/model_v3.json")).unwrap();
    let rows = load_quotes_csv(root("backtests/v3_oos.csv"), model.features().len()).unwrap();
    assert_eq!(rows.len(), 21_058);
    let metrics = run_backtest(&model, &rows, &RiskConfig::default()).unwrap();
    assert_eq!(metrics.bets, 8_913);
    assert_eq!(metrics.wins, 6_174);
    assert!((metrics.net_pnl - 72_685.031715).abs() < 0.001);
    assert!((metrics.fees - 2_156.346820).abs() < 0.001);
    assert!((metrics.max_drawdown_pct - 16.703295).abs() < 0.001);
}
