//! Offline-safe trading engine for the preserved pm-lab v3 model.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

mod runtime;
pub use runtime::{sha256_bytes, sha256_file, AuditEvent, RuntimeLock, RuntimeState};

#[derive(Debug, Clone)]
enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(BTreeMap<String, JsonValue>),
}

struct JsonParser<'a> {
    input: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input: input.as_bytes(),
            pos: 0,
        }
    }
    fn parse(mut self) -> Result<JsonValue, String> {
        let value = self.value()?;
        self.ws();
        if self.pos != self.input.len() {
            return Err("trailing JSON data".into());
        }
        Ok(value)
    }
    fn ws(&mut self) {
        while self.pos < self.input.len() && self.input[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }
    fn value(&mut self) -> Result<JsonValue, String> {
        self.ws();
        let ch = *self.input.get(self.pos).ok_or("unexpected end of JSON")?;
        match ch {
            b'n' => {
                self.expect(b"null")?;
                Ok(JsonValue::Null)
            }
            b't' => {
                self.expect(b"true")?;
                Ok(JsonValue::Bool(true))
            }
            b'f' => {
                self.expect(b"false")?;
                Ok(JsonValue::Bool(false))
            }
            b'"' => Ok(JsonValue::String(self.string()?)),
            b'[' => self.array(),
            b'{' => self.object(),
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err(format!("unexpected JSON byte {} at {}", ch, self.pos)),
        }
    }
    fn expect(&mut self, expected: &[u8]) -> Result<(), String> {
        if self.input.get(self.pos..self.pos + expected.len()) == Some(expected) {
            self.pos += expected.len();
            Ok(())
        } else {
            Err(format!("invalid JSON token at {}", self.pos))
        }
    }
    fn string(&mut self) -> Result<String, String> {
        if self.input.get(self.pos) != Some(&b'"') {
            return Err("expected string".into());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.input.len() {
            let ch = self.input[self.pos];
            self.pos += 1;
            match ch {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = *self.input.get(self.pos).ok_or("truncated escape")?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let end = self.pos + 4;
                            let digits = self
                                .input
                                .get(self.pos..end)
                                .ok_or("truncated unicode escape")?;
                            let hex =
                                std::str::from_utf8(digits).map_err(|_| "bad unicode escape")?;
                            let code =
                                u32::from_str_radix(hex, 16).map_err(|_| "bad unicode escape")?;
                            out.push(char::from_u32(code).ok_or("invalid unicode scalar")?);
                            self.pos = end;
                        }
                        _ => return Err("invalid string escape".into()),
                    }
                }
                0..=31 => return Err("control byte in JSON string".into()),
                _ => out.push(ch as char),
            }
        }
        Err("unterminated string".into())
    }
    fn number(&mut self) -> Result<JsonValue, String> {
        let start = self.pos;
        if self.input[self.pos] == b'-' {
            self.pos += 1;
        }
        while self.pos < self.input.len() && self.input[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.input.get(self.pos) == Some(&b'.') {
            self.pos += 1;
            while self.pos < self.input.len() && self.input[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        if matches!(self.input.get(self.pos), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.input.get(self.pos), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while self.pos < self.input.len() && self.input[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        let text = std::str::from_utf8(&self.input[start..self.pos]).map_err(|_| "bad number")?;
        Ok(JsonValue::Number(text.parse().map_err(|_| "bad number")?))
    }
    fn array(&mut self) -> Result<JsonValue, String> {
        self.pos += 1;
        self.ws();
        let mut out = Vec::new();
        if self.input.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(out));
        }
        loop {
            out.push(self.value()?);
            self.ws();
            match self.input.get(self.pos) {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(out));
                }
                _ => return Err("expected comma or ]".into()),
            }
        }
    }
    fn object(&mut self) -> Result<JsonValue, String> {
        self.pos += 1;
        self.ws();
        let mut out = BTreeMap::new();
        if self.input.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(out));
        }
        loop {
            self.ws();
            let key = self.string()?;
            self.ws();
            if self.input.get(self.pos) != Some(&b':') {
                return Err("expected colon".into());
            }
            self.pos += 1;
            out.insert(key, self.value()?);
            self.ws();
            match self.input.get(self.pos) {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Object(out));
                }
                _ => return Err("expected comma or }".into()),
            }
        }
    }
}

fn object<'a>(value: &'a JsonValue, key: &str) -> Result<&'a JsonValue, String> {
    match value {
        JsonValue::Object(map) => map
            .get(key)
            .ok_or_else(|| format!("missing JSON key {key}")),
        _ => Err(format!("{key} is not an object field")),
    }
}
fn number(value: &JsonValue, key: &str) -> Result<f64, String> {
    match object(value, key)? {
        JsonValue::Number(n) => Ok(*n),
        _ => Err(format!("{key} is not numeric")),
    }
}
fn array<'a>(value: &'a JsonValue, key: &str) -> Result<&'a [JsonValue], String> {
    match object(value, key)? {
        JsonValue::Array(a) => Ok(a),
        _ => Err(format!("{key} is not an array")),
    }
}

#[derive(Debug, Clone)]
enum Node {
    Leaf(f64),
    Split {
        feature: usize,
        threshold: f64,
        default_left: bool,
        left: Box<Node>,
        right: Box<Node>,
    },
}

impl Node {
    fn from_json(value: &JsonValue) -> Result<Self, String> {
        if let JsonValue::Object(map) = value {
            if let Some(JsonValue::Number(v)) = map.get("leaf_value") {
                return Ok(Self::Leaf(*v));
            }
        }
        let feature = number(value, "split_feature")? as usize;
        let threshold = number(value, "threshold")?;
        let default_left = match object(value, "default_left")? {
            JsonValue::Bool(v) => *v,
            _ => true,
        };
        let left = Box::new(Self::from_json(object(value, "left_child")?)?);
        let right = Box::new(Self::from_json(object(value, "right_child")?)?);
        Ok(Self::Split {
            feature,
            threshold,
            default_left,
            left,
            right,
        })
    }
    fn eval(&self, features: &[f64]) -> f64 {
        match self {
            Self::Leaf(v) => *v,
            Self::Split {
                feature,
                threshold,
                default_left,
                left,
                right,
            } => {
                let x = features.get(*feature).copied().unwrap_or(f64::NAN);
                if x.is_nan() {
                    if *default_left {
                        left.eval(features)
                    } else {
                        right.eval(features)
                    }
                } else if x <= *threshold {
                    left.eval(features)
                } else {
                    right.eval(features)
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct Model {
    features: Vec<String>,
    trees: Vec<Node>,
    iso_x: Vec<f64>,
    iso_y: Vec<f64>,
}

impl Model {
    pub fn from_json_str(text: &str) -> Result<Self, String> {
        let root = JsonParser::new(text).parse()?;
        let features = array(&root, "features")?
            .iter()
            .map(|v| match v {
                JsonValue::String(s) => Ok(s.clone()),
                _ => Err("feature name is not text".into()),
            })
            .collect::<Result<Vec<_>, String>>()?;
        let lgb = object(&root, "lightgbm")?;
        let trees = array(lgb, "tree_info")?
            .iter()
            .map(|t| Node::from_json(object(t, "tree_structure")?))
            .collect::<Result<Vec<_>, String>>()?;
        let iso = object(&root, "isotonic")?;
        let iso_x = array(iso, "x_thresholds")?
            .iter()
            .map(|v| match v {
                JsonValue::Number(n) => Ok(*n),
                _ => Err("isotonic x is not numeric".into()),
            })
            .collect::<Result<Vec<_>, String>>()?;
        let iso_y = array(iso, "y_thresholds")?
            .iter()
            .map(|v| match v {
                JsonValue::Number(n) => Ok(*n),
                _ => Err("isotonic y is not numeric".into()),
            })
            .collect::<Result<Vec<_>, String>>()?;
        if features.len() != 58 || trees.is_empty() || iso_x.len() != iso_y.len() {
            return Err("model metadata is incomplete".into());
        }
        Ok(Self {
            features,
            trees,
            iso_x,
            iso_y,
        })
    }
    pub fn load(path: impl AsRef<Path>) -> Result<Self, String> {
        Self::from_json_str(&fs::read_to_string(path).map_err(|e| e.to_string())?)
    }
    pub fn features(&self) -> &[String] {
        &self.features
    }
    pub fn predict_raw(&self, features: &[f64]) -> Result<f64, String> {
        if features.len() != self.features.len() {
            return Err(format!(
                "expected {} features, got {}",
                self.features.len(),
                features.len()
            ));
        }
        Ok(self.trees.iter().map(|tree| tree.eval(features)).sum())
    }
    pub fn predict(&self, features: &[f64]) -> Result<(f64, f64), String> {
        let raw = self.predict_raw(features)?;
        let probability = if raw >= 0.0 {
            1.0 / (1.0 + (-raw).exp())
        } else {
            let e = raw.exp();
            e / (1.0 + e)
        };
        Ok((raw, self.calibrate(probability)))
    }
    fn calibrate(&self, value: f64) -> f64 {
        if value <= self.iso_x[0] {
            return self.iso_y[0];
        }
        if value >= *self.iso_x.last().unwrap() {
            return *self.iso_y.last().unwrap();
        }
        let mut lo = 0usize;
        let mut hi = self.iso_x.len();
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.iso_x[mid] < value {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let i = lo;
        if self.iso_x[i] == value {
            return self.iso_y[i];
        }
        let x0 = self.iso_x[i - 1];
        let x1 = self.iso_x[i];
        let y0 = self.iso_y[i - 1];
        let y1 = self.iso_y[i];
        y0 + (value - x0) * (y1 - y0) / (x1 - x0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    DryRun,
    Shadow,
    Live,
}
impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DryRun => "dry-run",
            Self::Shadow => "shadow",
            Self::Live => "live",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RiskConfig {
    pub wallet: f64,
    pub min_bet: f64,
    pub max_wallet_pct: f64,
    pub max_stake_abs: f64,
    pub kelly_cap: f64,
    pub min_edge: f64,
    pub min_fill: f64,
    pub max_fill: f64,
    pub spread_fee: f64,
    pub gas_fee: f64,
    pub slippage_abs: f64,
}
impl Default for RiskConfig {
    fn default() -> Self {
        Self {
            wallet: 100.0,
            min_bet: 1.0,
            max_wallet_pct: 0.02,
            max_stake_abs: 20.0,
            kelly_cap: 0.10,
            min_edge: 0.15,
            min_fill: 0.18,
            max_fill: 0.75,
            spread_fee: 0.0025,
            gas_fee: 0.01,
            slippage_abs: 0.02,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub mode: Mode,
    pub risk: RiskConfig,
    pub paused: bool,
}
impl Default for AppConfig {
    fn default() -> Self {
        Self {
            mode: Mode::DryRun,
            risk: RiskConfig::default(),
            paused: false,
        }
    }
}
impl AppConfig {
    pub fn validate(&self, enable_live: bool) -> Result<(), String> {
        self.risk.validate()?;
        let _ = enable_live;
        if self.mode == Mode::Live {
            return Err("live trading is permanently disabled in this build".into());
        }
        Ok(())
    }
}

impl RiskConfig {
    pub fn validate(&self) -> Result<(), String> {
        let finite = [
            self.wallet,
            self.min_bet,
            self.max_wallet_pct,
            self.max_stake_abs,
            self.kelly_cap,
            self.min_edge,
            self.min_fill,
            self.max_fill,
            self.spread_fee,
            self.gas_fee,
            self.slippage_abs,
        ]
        .into_iter()
        .all(f64::is_finite);
        if !finite
            || self.wallet <= 0.0
            || self.min_bet <= 0.0
            || self.max_wallet_pct <= 0.0
            || self.max_wallet_pct > 1.0
            || self.max_stake_abs <= 0.0
            || self.kelly_cap < 0.0
            || self.kelly_cap > 1.0
            || self.min_fill <= 0.0
            || self.max_fill >= 1.0
            || self.min_fill > self.max_fill
            || self.min_bet > self.max_stake_abs
            || self.min_edge < 0.0
            || self.spread_fee < 0.0
            || self.gas_fee < 0.0
            || self.slippage_abs < 0.0
        {
            return Err("wallet, stake, fill, edge, or fee limits are invalid".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct Quote {
    pub win_start: i64,
    pub outcome_up: Option<bool>,
    pub up_price: f64,
    pub down_price: f64,
    pub features: Vec<f64>,
    pub source_probability: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct Signal {
    pub side: &'static str,
    pub probability: f64,
    pub fill: f64,
    pub edge: f64,
    pub stake: f64,
    pub would_place: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Default)]
pub struct BacktestMetrics {
    pub rows: usize,
    pub bets: usize,
    pub wins: usize,
    pub win_rate_pct: f64,
    pub net_pnl: f64,
    pub fees: f64,
    pub final_wallet: f64,
    pub max_drawdown_pct: f64,
}
impl BacktestMetrics {
    pub fn json(&self) -> String {
        format!("{{\"rows\":{},\"bets\":{},\"wins\":{},\"win_rate_pct\":{:.6},\"net_pnl\":{:.6},\"fees\":{:.6},\"final_wallet\":{:.6},\"max_drawdown_pct\":{:.6}}}", self.rows, self.bets, self.wins, self.win_rate_pct, self.net_pnl, self.fees, self.final_wallet, self.max_drawdown_pct)
    }
}

fn kelly(probability: f64, fill: f64) -> f64 {
    let b = 1.0 / fill - 1.0;
    if b <= 0.0 {
        0.0
    } else {
        ((probability * b - (1.0 - probability)) / b).max(0.0)
    }
}

pub fn signal(model: &Model, quote: &Quote, config: &AppConfig) -> Result<Signal, String> {
    let (_, p_up) = model.predict(&quote.features)?;
    let up_fill = (quote.up_price + config.risk.slippage_abs).min(0.99);
    let down_fill = (quote.down_price + config.risk.slippage_abs).min(0.99);
    let up_edge = p_up / up_fill - 1.0;
    let down_edge = (1.0 - p_up) / down_fill - 1.0;
    let (side, probability, fill, edge) = if up_edge >= down_edge {
        ("Up", p_up, up_fill, up_edge)
    } else {
        ("Down", 1.0 - p_up, down_fill, down_edge)
    };
    if config.paused {
        return Ok(Signal {
            side,
            probability,
            fill,
            edge,
            stake: 0.0,
            would_place: false,
            reason: "paused".into(),
        });
    }
    if edge < config.risk.min_edge {
        return Ok(Signal {
            side,
            probability,
            fill,
            edge,
            stake: 0.0,
            would_place: false,
            reason: "edge below threshold".into(),
        });
    }
    if probability < 0.5 || fill < config.risk.min_fill || fill > config.risk.max_fill {
        return Ok(Signal {
            side,
            probability,
            fill,
            edge,
            stake: 0.0,
            would_place: false,
            reason: "probability or fill guard".into(),
        });
    }
    let stake = (config.risk.wallet * config.risk.max_wallet_pct)
        .min(config.risk.wallet * kelly(probability, fill) * config.risk.kelly_cap)
        .min(config.risk.max_stake_abs)
        .max(config.risk.min_bet)
        .min(config.risk.wallet);
    let would_place = stake >= config.risk.min_bet;
    let reason = if config.mode == Mode::DryRun {
        "dry-run: order not sent"
    } else if config.mode == Mode::Shadow {
        "shadow: order not sent"
    } else {
        "live order authorized"
    };
    Ok(Signal {
        side,
        probability,
        fill,
        edge,
        stake,
        would_place: would_place && config.mode != Mode::Live,
        reason: reason.into(),
    })
}

/// Correct accounting: a winning position pays `stake / fill` and returns the
/// original stake, so net profit subtracts both stake and explicit fees.
pub fn run_backtest(
    model: &Model,
    rows: &[Quote],
    risk: &RiskConfig,
) -> Result<BacktestMetrics, String> {
    risk.validate()?;
    let mut wallet = risk.wallet;
    let mut peak = wallet;
    let mut max_dd: f64 = 0.0;
    let mut bets = 0;
    let mut wins = 0;
    let mut fees_total = 0.0;
    for row in rows {
        let p_up = match row.source_probability {
            Some(value) => value,
            None => model.predict(&row.features)?.1,
        };
        let up_fill = (row.up_price + risk.slippage_abs).min(0.99);
        let down_fill = (row.down_price + risk.slippage_abs).min(0.99);
        let up_edge = p_up / up_fill - 1.0;
        let down_edge = (1.0 - p_up) / down_fill - 1.0;
        let (probability, fill, won) = if up_edge >= down_edge {
            (p_up, up_fill, row.outcome_up == Some(true))
        } else {
            (1.0 - p_up, down_fill, row.outcome_up == Some(false))
        };
        if up_edge.max(down_edge) < risk.min_edge
            || probability < 0.5
            || fill < risk.min_fill
            || fill > risk.max_fill
        {
            continue;
        }
        let stake = (wallet * risk.max_wallet_pct)
            .min(wallet * kelly(probability, fill) * risk.kelly_cap)
            .min(risk.max_stake_abs)
            .max(risk.min_bet)
            .min(wallet);
        if stake < risk.min_bet {
            continue;
        }
        let fees = stake * (risk.spread_fee + risk.gas_fee);
        let pnl = if won {
            stake / fill - stake - fees
        } else {
            -stake - fees
        };
        wallet += pnl;
        fees_total += fees;
        bets += 1;
        if won {
            wins += 1;
        }
        peak = peak.max(wallet);
        if peak > 0.0 {
            max_dd = max_dd.max((peak - wallet) / peak);
        }
    }
    Ok(BacktestMetrics {
        rows: rows.len(),
        bets,
        wins,
        win_rate_pct: if bets == 0 {
            0.0
        } else {
            100.0 * wins as f64 / bets as f64
        },
        net_pnl: wallet - risk.wallet,
        fees: fees_total,
        final_wallet: wallet,
        max_drawdown_pct: 100.0 * max_dd,
    })
}

pub fn load_quotes_csv(path: impl AsRef<Path>, feature_count: usize) -> Result<Vec<Quote>, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut lines = text.lines();
    lines.next().ok_or("empty CSV")?;
    let mut rows = Vec::new();
    for (line_no, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split(',').collect();
        let feature_start = if parts.len() == 6 + feature_count {
            6
        } else if parts.len() == 4 + feature_count {
            4
        } else {
            return Err(format!(
                "CSV row {} has {} fields, expected {} or {}",
                line_no + 2,
                parts.len(),
                4 + feature_count,
                6 + feature_count
            ));
        };
        let source_probability = if feature_start == 6 {
            let value: f64 = parts[5].parse().map_err(|_| "bad source probability")?;
            if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                return Err(format!(
                    "source probability out of range at row {}",
                    line_no + 2
                ));
            }
            Some(value)
        } else {
            None
        };
        let features = parts[feature_start..]
            .iter()
            .map(|v| {
                v.parse::<f64>()
                    .map_err(|_| format!("bad feature at row {}", line_no + 2))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let win_start = parts[0].parse().map_err(|_| "bad timestamp")?;
        let outcome: u8 = parts[1].parse().map_err(|_| "bad outcome")?;
        let up_price: f64 = parts[2].parse().map_err(|_| "bad up price")?;
        let down_price: f64 = parts[3].parse().map_err(|_| "bad down price")?;
        if outcome > 1
            || !up_price.is_finite()
            || !down_price.is_finite()
            || !(0.0..1.0).contains(&up_price)
            || !(0.0..1.0).contains(&down_price)
        {
            return Err(format!("invalid outcome or price at row {}", line_no + 2));
        }
        if features.iter().any(|value| !value.is_finite()) {
            return Err(format!("non-finite feature at row {}", line_no + 2));
        }
        rows.push(Quote {
            win_start,
            outcome_up: Some(outcome == 1),
            up_price,
            down_price,
            features,
            source_probability,
        });
    }
    Ok(rows)
}

pub fn model_metadata_json(model: &Model) -> String {
    format!(
        "{{\"model_version\":\"v3\",\"features\":{},\"trees\":{}}}",
        model.features.len(),
        model.trees.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn safe_default_is_dry_run() {
        assert_eq!(AppConfig::default().mode, Mode::DryRun);
        assert!(AppConfig::default().validate(false).is_ok());
    }
    #[test]
    fn live_is_disabled_even_with_an_explicit_guard() {
        let c = AppConfig {
            mode: Mode::Live,
            ..AppConfig::default()
        };
        assert!(c.validate(false).is_err());
        assert!(c.validate(true).is_err());
    }
    #[test]
    fn fee_default_is_one_percent_gas() {
        assert!((RiskConfig::default().gas_fee - 0.01).abs() < f64::EPSILON);
    }
}
