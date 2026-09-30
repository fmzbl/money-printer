use money_printer::{load_quotes_csv, run_backtest, AppConfig, Model, RiskConfig};
use std::env;

fn usage() {
    println!("money-printer\n  backtest --model models/model_v3.json --data backtests/v3_oos.csv\n  score --model models/model_v3.json --features comma-separated-58-values\n  config\n\nLive trading is not implemented or enabled by default.");
}

fn arg(args: &[String], name: &str, default: &str) -> String {
    args.windows(2)
        .find(|w| w[0] == name)
        .map(|w| w[1].clone())
        .unwrap_or_else(|| default.into())
}

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("config") => {
            let c = AppConfig::default();
            c.validate(false)?;
            println!("mode={} wallet={:.2} min_bet={:.2} max_wallet_pct={:.4} max_stake_abs={:.2} spread_fee={:.4} gas_fee={:.4} slippage_abs={:.4}", c.mode.as_str(), c.risk.wallet, c.risk.min_bet, c.risk.max_wallet_pct, c.risk.max_stake_abs, c.risk.spread_fee, c.risk.gas_fee, c.risk.slippage_abs);
        }
        Some("score") => {
            let model = Model::load(arg(&args, "--model", "models/model_v3.json"))?;
            let values = arg(&args, "--features", "")
                .split(',')
                .filter(|v| !v.is_empty())
                .map(|v| v.parse::<f64>().map_err(|_| "bad feature".to_string()))
                .collect::<Result<Vec<_>, _>>()?;
            let (raw, cal) = model.predict(&values)?;
            println!("{{\"raw\":{raw:.12},\"proba_up_cal\":{cal:.12}}}");
        }
        Some("backtest") => {
            let model = Model::load(arg(&args, "--model", "models/model_v3.json"))?;
            let rows = load_quotes_csv(
                arg(&args, "--data", "backtests/v3_oos.csv"),
                model.features().len(),
            )?;
            let metrics = run_backtest(&model, &rows, &RiskConfig::default())?;
            println!("{}", metrics.json());
        }
        _ => usage(),
    }
    Ok(())
}
