use money_printer::{load_quotes_csv, run_backtest, AppConfig, Mode, Model};
use std::env;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

struct State {
    config: AppConfig,
    backtest: String,
    audit: Vec<String>,
}

fn arg(args: &[String], name: &str, default: &str) -> String {
    args.windows(2)
        .find(|w| w[0] == name)
        .map(|w| w[1].clone())
        .unwrap_or_else(|| default.into())
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
fn json_bool(value: bool) -> &'static str {
    if value {
        "true"
    } else {
        "false"
    }
}

fn response(mut stream: TcpStream, status: &str, body: String) {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
}

fn handle(mut stream: TcpStream, shared: &Arc<Mutex<State>>) {
    let mut buf = [0u8; 8192];
    let n = stream.read(&mut buf).unwrap_or(0);
    let request = String::from_utf8_lossy(&buf[..n]);
    let line = request.lines().next().unwrap_or("");
    let mut bits = line.split_whitespace();
    let method = bits.next().unwrap_or("");
    let path = bits.next().unwrap_or("");
    let mut state = shared.lock().unwrap();
    let body = match (method, path) {
        ("GET", "/health") => Ok("{\"ok\":true,\"live_enabled\":false}".to_string()),
        ("GET", "/api/status") => Ok(format!("{{\"model_version\":\"v3\",\"feature_count\":58,\"mode\":\"{}\",\"paused\":{},\"live_enabled\":false,\"backtest\":{}}}", state.config.mode.as_str(), json_bool(state.config.paused), state.backtest)),
        ("GET", "/api/config") => Ok(format!("{{\"mode\":\"{}\",\"wallet\":{:.6},\"min_bet\":{:.6},\"max_wallet_pct\":{:.6},\"max_stake_abs\":{:.6},\"spread_fee\":{:.6},\"gas_fee\":{:.6},\"slippage_abs\":{:.6},\"live_enabled\":false}}", state.config.mode.as_str(), state.config.risk.wallet, state.config.risk.min_bet, state.config.risk.max_wallet_pct, state.config.risk.max_stake_abs, state.config.risk.spread_fee, state.config.risk.gas_fee, state.config.risk.slippage_abs)),
        ("GET", "/api/backtest") => Ok(state.backtest.clone()),
        ("GET", "/api/audit") => Ok(format!("[{}]", state.audit.iter().map(|x| format!("{{\"at\":{},\"event\":\"{}\"}}", now(), x)).collect::<Vec<_>>().join(","))),
        ("POST", "/api/control/pause") => { state.config.paused = true; state.audit.push("paused".into()); Ok("{\"ok\":true,\"paused\":true}".into()) }
        ("POST", "/api/control/resume") => { state.config.paused = false; state.audit.push("resumed".into()); Ok("{\"ok\":true,\"paused\":false}".into()) }
        ("POST", "/api/control/dry-run") => { state.config.mode = Mode::DryRun; state.audit.push("mode=dry-run".into()); Ok("{\"ok\":true,\"mode\":\"dry-run\"}".into()) }
        ("POST", "/api/control/shadow") => { state.config.mode = Mode::Shadow; state.audit.push("mode=shadow".into()); Ok("{\"ok\":true,\"mode\":\"shadow\"}".into()) }
        _ => Err(("404 Not Found", "{\"error\":\"not found\"}".into())),
    };
    match body {
        Ok(text) => response(stream, "200 OK", text),
        Err((status, text)) => response(stream, status, text),
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|x| x == "--help") {
        println!("money-printer-server --bind 127.0.0.1:8080 --model models/model_v3.json --data backtests/v3_oos.csv");
        return Ok(());
    }
    let model_path = arg(&args, "--model", "models/model_v3.json");
    let data_path = arg(&args, "--data", "backtests/v3_oos.csv");
    let bind = arg(&args, "--bind", "127.0.0.1:8080");
    let model = Model::load(&model_path)?;
    let rows = load_quotes_csv(&data_path, model.features().len())?;
    let metrics = run_backtest(&model, &rows, &AppConfig::default().risk)?;
    let state = Arc::new(Mutex::new(State {
        config: AppConfig::default(),
        backtest: metrics.json(),
        audit: vec![format!("started model=v3 rows={}", rows.len())],
    }));
    let listener = TcpListener::bind(&bind).map_err(|e| format!("bind {bind}: {e}"))?;
    println!("listening on http://{bind} (dry-run; live disabled)");
    for stream in listener.incoming() {
        match stream {
            Ok(s) => handle(s, &state),
            Err(e) => eprintln!("connection error: {e}"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bool_json_is_exact() {
        assert_eq!(json_bool(true), "true");
        assert_eq!(json_bool(false), "false");
    }

    #[test]
    fn bind_argument_has_safe_local_default() {
        assert_eq!(
            arg(&["server".into()], "--bind", "127.0.0.1:8080"),
            "127.0.0.1:8080"
        );
    }
}
