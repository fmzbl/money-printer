use money_printer::{
    load_quotes_csv, run_backtest, AppConfig, Model, RiskConfig, RuntimeLock, RuntimeState,
};
use std::env;

fn usage() {
    println!("money-printer\n  backtest --model models/model_v3.json --data backtests/v3_oos.csv --state state/runtime.json\n  score --model models/model_v3.json --features comma-separated-58-values\n  config\n\nLive trading is permanently disabled.");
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
            let model_path = arg(&args, "--model", "models/model_v3.json");
            let data_path = arg(&args, "--data", "backtests/v3_oos.csv");
            let state_path = arg(&args, "--state", "state/runtime.json");
            let _lock = RuntimeLock::acquire(state_path.as_ref())?;
            let model = Model::load(&model_path)?;
            let rows = load_quotes_csv(&data_path, model.features().len())?;
            let risk = RiskConfig::default();
            let mut state = RuntimeState::reconcile(
                state_path.as_ref(),
                model_path.as_ref(),
                data_path.as_ref(),
            )?;
            let job = state.job_id(&risk);
            let metrics = if state.reusable(&job) {
                state.metrics.clone().ok_or("ready state has no metrics")?
            } else {
                state.begin(state_path.as_ref(), &job)?;
                let metrics = run_backtest(&model, &rows, &risk)?;
                state.complete(state_path.as_ref(), &job, metrics.clone())?;
                metrics
            };
            println!("{}", metrics.json());
        }
        _ => usage(),
    }
    Ok(())
}
