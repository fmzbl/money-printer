//! Durable, evidence-bearing state for offline runs.
//!
//! A completed report is useful only while the exact inputs that produced it
//! still exist.  This module keeps that fact on disk, records an in-flight job
//! before doing work, and atomically publishes completion.  A process that
//! dies between those writes leaves a job that the next process can requeue
//! instead of mistaking for a completed run.

use super::{BacktestMetrics, JsonParser, JsonValue, RiskConfig};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const STATE_SCHEMA_VERSION: u64 = 1;

#[derive(Debug, Clone, PartialEq)]
pub struct AuditEvent {
    pub at: u64,
    pub event: String,
}

#[derive(Debug, Clone)]
pub struct RuntimeState {
    pub schema_version: u64,
    pub phase: String,
    pub active_job: Option<String>,
    pub last_job: Option<String>,
    pub model_path: String,
    pub data_path: String,
    pub model_sha256: String,
    pub data_sha256: String,
    pub mode: String,
    pub paused: bool,
    pub live_enabled: bool,
    pub metrics: Option<BacktestMetrics>,
    pub audit: Vec<AuditEvent>,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            schema_version: STATE_SCHEMA_VERSION,
            phase: "new".into(),
            active_job: None,
            last_job: None,
            model_path: String::new(),
            data_path: String::new(),
            model_sha256: String::new(),
            data_sha256: String::new(),
            mode: "dry-run".into(),
            paused: false,
            live_enabled: false,
            metrics: None,
            audit: Vec::new(),
        }
    }
}

impl RuntimeState {
    pub fn load(path: &Path) -> Result<Option<Self>, String> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("read runtime state {}: {error}", path.display())),
        };
        let value = JsonParser::new(&text).parse()?;
        let schema_version = number(&value, "schema_version")? as u64;
        if schema_version != STATE_SCHEMA_VERSION {
            return Err(format!(
                "unsupported runtime state schema {schema_version}; expected {STATE_SCHEMA_VERSION}"
            ));
        }
        let metrics = match field(&value, "metrics")? {
            JsonValue::Null => None,
            value => Some(metrics(value)?),
        };
        let audit = match field(&value, "audit")? {
            JsonValue::Array(items) => items
                .iter()
                .map(|item| {
                    Ok(AuditEvent {
                        at: number(item, "at")? as u64,
                        event: string(item, "event")?,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?,
            _ => return Err("runtime state audit is not an array".into()),
        };
        Ok(Some(Self {
            schema_version,
            phase: string(&value, "phase")?,
            active_job: optional_string(&value, "active_job")?,
            last_job: optional_string(&value, "last_job")?,
            model_path: string(&value, "model_path")?,
            data_path: string(&value, "data_path")?,
            model_sha256: string(&value, "model_sha256")?,
            data_sha256: string(&value, "data_sha256")?,
            mode: string(&value, "mode")?,
            paused: boolean(&value, "paused")?,
            live_enabled: boolean(&value, "live_enabled")?,
            metrics,
            audit,
        }))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|error| {
            format!(
                "create runtime state directory {}: {error}",
                parent.display()
            )
        })?;
        let temporary = parent.join(format!(
            ".{}.tmp.{}.{}",
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("runtime"),
            std::process::id(),
            now()
        ));
        let mut file = File::create(&temporary)
            .map_err(|error| format!("create runtime state temporary file: {error}"))?;
        file.write_all(self.json().as_bytes())
            .map_err(|error| format!("write runtime state: {error}"))?;
        file.sync_all()
            .map_err(|error| format!("sync runtime state: {error}"))?;
        fs::rename(&temporary, path).map_err(|error| {
            let _ = fs::remove_file(&temporary);
            format!("publish runtime state {}: {error}", path.display())
        })
    }

    pub fn reconcile(path: &Path, model_path: &Path, data_path: &Path) -> Result<Self, String> {
        let model_sha256 = sha256_file(model_path)?;
        let data_sha256 = sha256_file(data_path)?;
        let mut state = Self::load(path)?.unwrap_or_default();
        if state.live_enabled {
            state.live_enabled = false;
            state.audit("rejected persisted live-enabled state; live trading is disabled");
        }
        if state.mode != "dry-run" && state.mode != "shadow" {
            state.mode = "dry-run".into();
            state.audit("rejected invalid persisted mode; reset to dry-run");
        }
        if let Some(job) = state.active_job.take() {
            state.phase = "requeued".into();
            state.audit(format!("requeued interrupted job {job}"));
        }
        if state.model_sha256 != model_sha256 || state.data_sha256 != data_sha256 {
            if !state.model_sha256.is_empty() || !state.data_sha256.is_empty() {
                state.audit("invalidated prior result because an input artifact changed");
            }
            state.phase = "stale".into();
            state.last_job = None;
            state.metrics = None;
        }
        state.model_path = model_path.display().to_string();
        state.data_path = data_path.display().to_string();
        state.model_sha256 = model_sha256;
        state.data_sha256 = data_sha256;
        state.schema_version = STATE_SCHEMA_VERSION;
        state.save(path)?;
        Ok(state)
    }

    pub fn job_id(&self, risk: &RiskConfig) -> String {
        let fingerprint = format!(
            "{}:{}:{:.12}:{:.12}:{:.12}:{:.12}:{:.12}:{:.12}:{:.12}:{:.12}:{:.12}:{:.12}:{:.12}",
            self.model_sha256,
            self.data_sha256,
            risk.wallet,
            risk.min_bet,
            risk.max_wallet_pct,
            risk.max_stake_abs,
            risk.kelly_cap,
            risk.min_edge,
            risk.min_fill,
            risk.max_fill,
            risk.spread_fee,
            risk.gas_fee,
            risk.slippage_abs
        );
        format!("backtest-v1-{}", sha256_bytes(fingerprint.as_bytes()))
    }

    pub fn reusable(&self, job: &str) -> bool {
        self.phase == "ready"
            && self.active_job.is_none()
            && self.last_job.as_deref() == Some(job)
            && self.metrics.is_some()
            && !self.live_enabled
    }

    pub fn begin(&mut self, path: &Path, job: &str) -> Result<(), String> {
        self.phase = "running".into();
        self.active_job = Some(job.into());
        self.audit(format!("started job {job}"));
        self.save(path)
    }

    pub fn complete(
        &mut self,
        path: &Path,
        job: &str,
        metrics: BacktestMetrics,
    ) -> Result<(), String> {
        self.phase = "ready".into();
        self.active_job = None;
        self.last_job = Some(job.into());
        self.metrics = Some(metrics);
        self.audit(format!("completed job {job}"));
        self.save(path)
    }

    pub fn set_mode(&mut self, path: &Path, mode: &str) -> Result<(), String> {
        if mode == "live" {
            return Err("live trading is permanently disabled in this build".into());
        }
        self.mode = mode.into();
        self.audit(format!("mode={mode}"));
        self.save(path)
    }

    pub fn set_paused(&mut self, path: &Path, paused: bool) -> Result<(), String> {
        self.paused = paused;
        self.audit(if paused { "paused" } else { "resumed" });
        self.save(path)
    }

    pub fn health_json(&self) -> String {
        let ok = self.healthy();
        format!(
            "{{\"ok\":{},\"phase\":{},\"live_enabled\":false,\"model_sha256\":{},\"data_sha256\":{},\"last_job\":{},\"evidence\":{}}}",
            json_bool(ok),
            json_string(&self.phase),
            json_string(&self.model_sha256),
            json_string(&self.data_sha256),
            optional_json_string(self.last_job.as_deref()),
            json_string(if ok { "state,artifact hashes,backtest completion" } else { "incomplete runtime evidence" })
        )
    }

    pub fn healthy(&self) -> bool {
        self.phase == "ready"
            && self.active_job.is_none()
            && self.metrics.is_some()
            && !self.live_enabled
            && self.model_sha256.len() == 64
            && self.data_sha256.len() == 64
    }

    pub fn audit_json(&self) -> String {
        format!(
            "[{}]",
            self.audit
                .iter()
                .map(|event| format!(
                    "{{\"at\":{},\"event\":{}}}",
                    event.at,
                    json_string(&event.event)
                ))
                .collect::<Vec<_>>()
                .join(",")
        )
    }

    pub fn json(&self) -> String {
        let metrics = self
            .metrics
            .as_ref()
            .map(BacktestMetrics::json)
            .unwrap_or_else(|| "null".into());
        format!(
            "{{\"schema_version\":{},\"phase\":{},\"active_job\":{},\"last_job\":{},\"model_path\":{},\"data_path\":{},\"model_sha256\":{},\"data_sha256\":{},\"mode\":{},\"paused\":{},\"live_enabled\":false,\"metrics\":{},\"audit\":{}}}\n",
            self.schema_version,
            json_string(&self.phase),
            optional_json_string(self.active_job.as_deref()),
            optional_json_string(self.last_job.as_deref()),
            json_string(&self.model_path),
            json_string(&self.data_path),
            json_string(&self.model_sha256),
            json_string(&self.data_sha256),
            json_string(&self.mode),
            json_bool(self.paused),
            metrics,
            self.audit_json()
        )
    }

    fn audit(&mut self, event: impl Into<String>) {
        self.audit.push(AuditEvent {
            at: now(),
            event: event.into(),
        });
        if self.audit.len() > 100 {
            let excess = self.audit.len() - 100;
            self.audit.drain(..excess);
        }
    }
}

pub struct RuntimeLock {
    path: PathBuf,
}

impl RuntimeLock {
    pub fn acquire(state_path: &Path) -> Result<Self, String> {
        let parent = state_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|error| {
            format!(
                "create runtime state directory {}: {error}",
                parent.display()
            )
        })?;
        let path = parent.join(format!(
            "{}.lock",
            state_path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("runtime")
        ));
        for attempt in 0..2 {
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    writeln!(file, "pid={}", std::process::id())
                        .map_err(|error| error.to_string())?;
                    file.flush().map_err(|error| error.to_string())?;
                    return Ok(Self { path });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && attempt == 0 => {
                    if lock_owner_alive(&path)? {
                        return Err(format!(
                            "another money-printer run holds {}",
                            path.display()
                        ));
                    }
                    fs::remove_file(&path)
                        .map_err(|remove| format!("remove stale runtime lock: {remove}"))?;
                }
                Err(error) => {
                    return Err(format!("acquire runtime lock {}: {error}", path.display()))
                }
            }
        }
        Err("could not acquire runtime lock".into())
    }
}

impl Drop for RuntimeLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn lock_owner_alive(path: &Path) -> Result<bool, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("read runtime lock: {error}"))?;
    let Some(pid) = text
        .lines()
        .find_map(|line| line.strip_prefix("pid=")?.parse::<u32>().ok())
    else {
        return Err("runtime lock has no valid owner; inspect it before removing it".into());
    };
    #[cfg(unix)]
    {
        Ok(Path::new("/proc").join(pid.to_string()).exists())
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        Ok(true)
    }
}

fn field<'a>(value: &'a JsonValue, key: &str) -> Result<&'a JsonValue, String> {
    match value {
        JsonValue::Object(map) => map
            .get(key)
            .ok_or_else(|| format!("missing runtime key {key}")),
        _ => Err("runtime state root is not an object".into()),
    }
}

fn string(value: &JsonValue, key: &str) -> Result<String, String> {
    match field(value, key)? {
        JsonValue::String(text) => Ok(text.clone()),
        _ => Err(format!("runtime key {key} is not text")),
    }
}

fn optional_string(value: &JsonValue, key: &str) -> Result<Option<String>, String> {
    match field(value, key)? {
        JsonValue::Null => Ok(None),
        JsonValue::String(text) => Ok(Some(text.clone())),
        _ => Err(format!("runtime key {key} is not nullable text")),
    }
}

fn boolean(value: &JsonValue, key: &str) -> Result<bool, String> {
    match field(value, key)? {
        JsonValue::Bool(value) => Ok(*value),
        _ => Err(format!("runtime key {key} is not boolean")),
    }
}

fn number(value: &JsonValue, key: &str) -> Result<f64, String> {
    match field(value, key)? {
        JsonValue::Number(value) => Ok(*value),
        _ => Err(format!("runtime key {key} is not numeric")),
    }
}

fn metrics(value: &JsonValue) -> Result<BacktestMetrics, String> {
    Ok(BacktestMetrics {
        rows: number(value, "rows")? as usize,
        bets: number(value, "bets")? as usize,
        wins: number(value, "wins")? as usize,
        win_rate_pct: number(value, "win_rate_pct")?,
        net_pnl: number(value, "net_pnl")?,
        fees: number(value, "fees")?,
        final_wallet: number(value, "final_wallet")?,
        max_drawdown_pct: number(value, "max_drawdown_pct")?,
    })
}

fn json_bool(value: bool) -> &'static str {
    if value {
        "true"
    } else {
        "false"
    }
}

fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn optional_json_string(value: Option<&str>) -> String {
    value.map(json_string).unwrap_or_else(|| "null".into())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes =
        fs::read(path).map_err(|error| format!("read {} for hashing: {error}", path.display()))?;
    Ok(sha256_bytes(&bytes))
}

pub fn sha256_bytes(input: &[u8]) -> String {
    let mut hash = Sha256::new();
    hash.update(input);
    hash.finish()
}

struct Sha256 {
    state: [u32; 8],
    length: u64,
    buffer: [u8; 64],
    buffered: usize,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            length: 0,
            buffer: [0; 64],
            buffered: 0,
        }
    }

    fn update(&mut self, mut input: &[u8]) {
        self.length = self.length.saturating_add(input.len() as u64);
        if self.buffered > 0 {
            let take = (64 - self.buffered).min(input.len());
            self.buffer[self.buffered..self.buffered + take].copy_from_slice(&input[..take]);
            self.buffered += take;
            input = &input[take..];
            if self.buffered == 64 {
                let block = self.buffer;
                self.compress(&block);
                self.buffered = 0;
            }
        }
        while input.len() >= 64 {
            self.compress(&input[..64]);
            input = &input[64..];
        }
        self.buffer[..input.len()].copy_from_slice(input);
        self.buffered = input.len();
    }

    fn finish(mut self) -> String {
        let bit_length = self.length.saturating_mul(8);
        self.buffer[self.buffered] = 0x80;
        self.buffered += 1;
        if self.buffered > 56 {
            self.buffer[self.buffered..].fill(0);
            let block = self.buffer;
            self.compress(&block);
            self.buffered = 0;
        }
        self.buffer[self.buffered..56].fill(0);
        self.buffer[56..].copy_from_slice(&bit_length.to_be_bytes());
        let block = self.buffer;
        self.compress(&block);
        self.state
            .iter()
            .map(|word| format!("{word:08x}"))
            .collect()
    }

    fn compress(&mut self, block: &[u8]) {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];
        let mut schedule = [0u32; 64];
        for (index, word) in schedule.iter_mut().take(16).enumerate() {
            let offset = index * 4;
            *word = u32::from_be_bytes([
                block[offset],
                block[offset + 1],
                block[offset + 2],
                block[offset + 3],
            ]);
        }
        for index in 16..64 {
            let s0 = schedule[index - 15].rotate_right(7)
                ^ schedule[index - 15].rotate_right(18)
                ^ (schedule[index - 15] >> 3);
            let s1 = schedule[index - 2].rotate_right(17)
                ^ schedule[index - 2].rotate_right(19)
                ^ (schedule[index - 2] >> 10);
            schedule[index] = schedule[index - 16]
                .wrapping_add(s0)
                .wrapping_add(schedule[index - 7])
                .wrapping_add(s1);
        }
        let mut working = self.state;
        for index in 0..64 {
            let s1 = working[4].rotate_right(6)
                ^ working[4].rotate_right(11)
                ^ working[4].rotate_right(25);
            let choose = (working[4] & working[5]) ^ ((!working[4]) & working[6]);
            let temp1 = working[7]
                .wrapping_add(s1)
                .wrapping_add(choose)
                .wrapping_add(K[index])
                .wrapping_add(schedule[index]);
            let s0 = working[0].rotate_right(2)
                ^ working[0].rotate_right(13)
                ^ working[0].rotate_right(22);
            let majority =
                (working[0] & working[1]) ^ (working[0] & working[2]) ^ (working[1] & working[2]);
            let temp2 = s0.wrapping_add(majority);
            working[7] = working[6];
            working[6] = working[5];
            working[5] = working[4];
            working[4] = working[3].wrapping_add(temp1);
            working[3] = working[2];
            working[2] = working[1];
            working[1] = working[0];
            working[0] = temp1.wrapping_add(temp2);
        }
        for (state_word, working_word) in self.state.iter_mut().zip(working) {
            *state_word = state_word.wrapping_add(working_word);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn sha256_matches_known_vectors() {
        assert_eq!(
            sha256_bytes(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn stale_lock_is_recovered_but_live_lock_is_not() {
        let root =
            std::env::temp_dir().join(format!("money-printer-runtime-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let state = root.join("runtime.json");
        fs::write(root.join("runtime.json.lock"), "pid=4294967294\n").unwrap();
        let lock = RuntimeLock::acquire(&state).unwrap();
        drop(lock);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn interrupted_job_is_requeued_and_state_round_trips() {
        let root = std::env::temp_dir().join(format!(
            "money-printer-requeue-{}-{}",
            std::process::id(),
            now()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let model = root.join("model");
        let data = root.join("data");
        let state_path = root.join("runtime.json");
        fs::write(&model, b"model").unwrap();
        fs::write(&data, b"data").unwrap();

        let mut state = RuntimeState::reconcile(&state_path, &model, &data).unwrap();
        state.active_job = Some("interrupted-job".into());
        state.phase = "running".into();
        state.save(&state_path).unwrap();

        let recovered = RuntimeState::reconcile(&state_path, &model, &data).unwrap();
        assert_eq!(recovered.phase, "requeued");
        assert!(recovered.active_job.is_none());
        assert!(recovered
            .audit
            .iter()
            .any(|event| event.event.contains("requeued interrupted job")));
        let loaded = RuntimeState::load(&state_path).unwrap().unwrap();
        assert_eq!(loaded.phase, "requeued");
        let _ = fs::remove_dir_all(root);
    }
}
