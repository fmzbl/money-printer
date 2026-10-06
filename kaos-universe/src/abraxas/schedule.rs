//! Durable, window-independent scheduling. Waiting never calls a model.
//! A single host runs due jobs; each job retains its model and workspace.

use super::{followups_paused, worker};
use serde_json::{json, Value};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{atomic::AtomicBool, Arc};
use std::time::Duration;

pub const BUSY: &str = "Abraxas already has an active turn";

#[derive(Clone)]
pub struct Context {
    pub registry: PathBuf,
    pub universe: String,
    pub model: String,
    pub cwd: PathBuf,
    pub executable: PathBuf,
}

impl Context {
    pub fn saved(&self) -> Value {
        json!({"registry":self.registry,"universe":self.universe,"model":self.model,
            "cwd":self.cwd,"executable":self.executable})
    }

    pub fn restored(value: &Value) -> Result<Self, String> {
        let field = |key: &str| {
            value[key]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("missing schedule {key}"))
        };
        Ok(Self {
            registry: field("registry")?.into(),
            universe: field("universe")?.into(),
            model: field("model")?.into(),
            cwd: field("cwd")?.into(),
            executable: field("executable")?.into(),
        })
    }
}

#[derive(Default)]
pub struct Options {
    pub after: Duration,
    pub every: Option<Duration>,
    /// Stop starting new runs after this duration from creation.
    pub until: Option<Duration>,
    pub runs: Option<u64>,
    /// Optional explicit hard limit, including tools and retries. Without one,
    /// the same live agent continues with growing budgets until it finishes.
    pub timeout: Option<Duration>,
}

/// Take a lock for work that must not be refused by mistake: a write, a turn.
/// It lets an inherited descriptor settle; see [`kaos_core::processes::try_lock`].
pub fn lock(path: &Path) -> Result<File, String> {
    take_lock(path, kaos_core::processes::try_lock)
}

/// One attempt, never a wait: for polls on the window's frame, where a lock
/// really held would otherwise stall drawing, and a false [`BUSY`] costs only
/// this poll.
pub fn lock_now(path: &Path) -> Result<File, String> {
    take_lock(path, File::try_lock)
}

fn take_lock(
    path: &Path,
    take: fn(&File) -> Result<(), std::fs::TryLockError>,
) -> Result<File, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|e| e.to_string())?;
    take(&file).map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => BUSY.to_string(),
        other => other.to_string(),
    })?;
    Ok(file)
}

pub fn turn_lock(session_dir: &Path) -> Result<File, String> {
    turn_lock_for(session_dir, Path::new(""))
}

/// The turn lock, taken for a turn whose answer will be written to `result`.
///
/// The path is written into the lock file, so a window that did not start
/// the turn — opened after the one that did was closed — can show it working,
/// stop it, and take up its answer when it lands. See [`turn_holder`].
pub fn turn_lock_for(session_dir: &Path, result: &Path) -> Result<File, String> {
    claim_turn(lock(&session_dir.join("abraxas.turn.lock"))?, result)
}

/// [`turn_lock`] for a poll on the window's frame; see [`lock_now`].
pub fn turn_lock_now(session_dir: &Path) -> Result<File, String> {
    claim_turn(lock_now(&session_dir.join("abraxas.turn.lock"))?, Path::new(""))
}

fn claim_turn(mut file: File, result: &Path) -> Result<File, String> {
    use std::io::{Seek, Write};
    let _ = file.set_len(0);
    let _ = file.rewind();
    let _ = write!(file, "{}\n{}\n", std::process::id(), result.display());
    Ok(file)
}

/// The turn under way, as a window that did not start it can see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    /// The process holding the lock.
    pub pid: u32,
    /// Where its answer will be written, when it said.
    pub result: Option<PathBuf>,
}

/// Who holds Abraxas's turn lock, if anyone does.
///
/// Read from the processes that have the lock file open rather than from
/// what the file says, so a worker from before the file named its holder —
/// or one whose note is stale — is still found.
#[must_use]
pub fn turn_holder(session_dir: &Path) -> Option<Holder> {
    let path = session_dir.join("abraxas.turn.lock");
    // An open descriptor is not necessarily a held lock. Readers and an old
    // holder's stale note must never make an idle Abraxas appear busy.
    let probe = OpenOptions::new().read(true).write(true).open(&path).ok()?;
    match probe.try_lock() {
        Ok(()) => return None,
        Err(std::fs::TryLockError::WouldBlock) => {}
        Err(_) => return None,
    }
    drop(probe);
    let note = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines = note.lines();
    let noted: Option<u32> = lines.next().and_then(|pid| pid.trim().parse().ok());
    let result = lines
        .next()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from);
    let holders = kaos_core::processes::pids_holding(&path);
    let pid = noted.filter(|pid| holders.contains(pid)).or_else(|| {
        holders
            .iter()
            .copied()
            .find(|pid| *pid != std::process::id())
    })?;
    Some(Holder {
        result: result.filter(|_| Some(pid) == noted),
        pid,
    })
}

fn root(dir: &Path) -> PathBuf {
    dir.join("abraxas-schedules")
}

fn event_dir(dir: &Path, catalogue: &Path) -> PathBuf {
    let hash = catalogue
        .to_string_lossy()
        .bytes()
        .fold(14_695_981_039_346_656_037_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(1_099_511_628_211)
        });
    root(dir).join("events").join(format!("{hash:016x}"))
}
fn jobs_lock(dir: &Path) -> Result<File, String> {
    std::fs::create_dir_all(root(dir)).map_err(|e| e.to_string())?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root(dir).join("store.lock"))
        .map_err(|e| e.to_string())?;
    file.lock().map_err(|e| e.to_string())?;
    Ok(file)
}
fn job_path(dir: &Path, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        return Err("invalid schedule id".into());
    }
    Ok(root(dir).join(format!("{id}.json")))
}
fn read(path: &Path) -> Result<Value, String> {
    serde_json::from_str(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}
fn write(path: &Path, value: &Value) -> Result<(), String> {
    crate::atomic_write(path, &value.to_string())
}
fn millis(duration: Duration) -> u64 {
    duration.as_millis().min(u128::from(u64::MAX)) as u64
}

pub fn get(dir: &Path, id: &str) -> Result<Value, String> {
    let path = job_path(dir, id)?;
    read(&path).or_else(|_| read(&root(dir).join("history").join(path.file_name().unwrap())))
}

fn save_job(dir: &Path, job: &Value) -> Result<(), String> {
    let path = job_path(dir, job["id"].as_str().ok_or("missing schedule id")?)?;
    if matches!(
        job["status"].as_str(),
        Some("complete" | "failed" | "cancelled")
    ) {
        write(
            &root(dir).join("history").join(path.file_name().unwrap()),
            job,
        )?;
        match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    } else {
        write(&path, job)
    }
}

pub fn list(dir: &Path) -> Vec<Value> {
    let mut jobs: Vec<_> = std::fs::read_dir(root(dir))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "json"))
        .filter_map(|e| read(&e.path()).ok())
        .collect();
    jobs.sort_by_key(|v| {
        (
            v["next_at"].as_u64().unwrap_or(u64::MAX),
            v["id"].as_str().unwrap_or_default().to_string(),
        )
    });
    jobs
}

pub fn create(
    dir: &Path,
    context: &Context,
    note: &str,
    options: Options,
) -> Result<String, String> {
    if note.trim().is_empty() {
        return Err("a schedule needs a task".into());
    }
    if options.every.is_some_and(|d| d < Duration::from_secs(10)) {
        return Err("repeat intervals must be at least 10s".into());
    }
    if options.runs == Some(0) || options.timeout.is_some_and(|d| d.is_zero()) {
        return Err("runs and timeout must be positive".into());
    }
    if options.until.is_some_and(|until| until <= options.after) {
        return Err("the first run must be before the schedule ends".into());
    }
    let _guard = jobs_lock(dir)?;
    if list(dir)
        .iter()
        .filter(|j| {
            matches!(
                j["status"].as_str(),
                Some("pending" | "running" | "awaiting_acceptance")
            )
        })
        .count()
        >= 64
    {
        return Err("64 schedules are already active; cancel an unused one first".into());
    }
    let now = crate::stamp();
    let id = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let catalogue = crate::multiverse::Catalog::around(&context.registry)?
        .0
        .root;
    let job = json!({"id":id,"status":"pending","note":note,"context":context.saved(),
        "catalogue":catalogue,"created_at":now,"next_at":now.saturating_add(millis(options.after)),
        "every_ms":options.every.map(millis),"until_at":options.until.map(|d| now.saturating_add(millis(d))),
        "max_runs":options.runs,"runs":0,"timeout_s":options.timeout.map(|d| d.as_secs().max(1))});
    write(&job_path(dir, &id)?, &job)?;
    Ok(id)
}

/// Cancellation has a small marker the worker can observe without parsing jobs.
pub fn cancelled(dir: &Path, id: &str) -> bool {
    root(dir).join(format!("{id}.cancel")).exists()
}

pub fn cancel(dir: &Path, id: &str) -> Result<(), String> {
    let _guard = jobs_lock(dir)?;
    let path = job_path(dir, id)?;
    let mut job = read(&path)?;
    job["status"] = json!("cancelled");
    crate::atomic_write(&root(dir).join(format!("{id}.cancel")), "cancelled")?;
    save_job(dir, &job)?;
    let catalogue = job["catalogue"]
        .as_str()
        .map(Path::new)
        .ok_or("missing catalogue")?;
    if let Some(event) = job["event"].as_str() {
        let path = event_dir(dir, catalogue).join(format!("{event}.json"));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("seen"));
    }
    Ok(())
}

fn end_repetition(dir: &Path, id: &str) -> Result<(), String> {
    let _guard = jobs_lock(dir)?;
    let mut job = get(dir, id)?;
    if job["status"] != "running" {
        return Err("this schedule is not running".into());
    }
    job["every_ms"] = Value::Null;
    job["max_runs"] = json!(job["runs"].as_u64().unwrap_or(0) + 1);
    save_job(dir, &job)
}

pub fn active(dir: &Path) -> Option<Value> {
    list(dir).into_iter().find(|j| j["status"] == "running")
}

pub fn ensure_host(dir: &Path, executable: &Path) -> Result<(), String> {
    if followups_paused(dir)
        || !list(dir)
            .iter()
            .any(|j| matches!(j["status"].as_str(), Some("pending" | "running")))
    {
        return Ok(());
    }
    // Holding this probe through spawn narrows startup races. The child takes
    // the same OS lock; duplicate starts simply exit without running anything.
    let Ok(_probe) = lock(&root(dir).join("host.lock")) else {
        return Ok(());
    };
    kaos_core::processes::spawn_detached(
        executable,
        &[
            "abraxas".into(),
            "--scheduler".into(),
            dir.to_string_lossy().into(),
        ],
        dir,
        "Abraxas scheduler",
        &[],
    )?;
    Ok(())
}

pub fn host(dir: &Path) -> Result<(), String> {
    // The launcher briefly holds the lock while spawning us.
    let guard = (0..20).find_map(|_| {
        let held = lock(&root(dir).join("host.lock")).ok();
        if held.is_none() {
            std::thread::sleep(Duration::from_millis(50));
        }
        held
    });
    let Some(host) = guard else {
        return Ok(());
    };
    loop {
        let jobs = list(dir);
        if !jobs.iter().any(|j| {
            matches!(
                j["status"].as_str(),
                Some("pending" | "running" | "awaiting_acceptance")
            )
        }) {
            let _guard = jobs_lock(dir)?;
            if !list(dir).iter().any(|j| {
                matches!(
                    j["status"].as_str(),
                    Some("pending" | "running" | "awaiting_acceptance")
                )
            }) {
                drop(host); // Release before creators can leave their store lock.
                return Ok(());
            }
        }
        if followups_paused(dir) {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        if let Some(job) = jobs.into_iter().find(|j| {
            matches!(j["status"].as_str(), Some("pending" | "running"))
                && j["next_at"].as_u64().unwrap_or(u64::MAX) <= crate::stamp()
        }) {
            tick(dir, &job)?;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn expired(job: &Value, now: u64) -> bool {
    job["until_at"].as_u64().is_some_and(|at| now >= at)
        || job["max_runs"]
            .as_u64()
            .is_some_and(|max| job["runs"].as_u64().unwrap_or(0) >= max)
}

fn next(job: &mut Value, now: u64) {
    let interval = job["every_ms"].as_u64();
    if let Some(every) = interval.filter(|_| !expired(job, now)) {
        // Coalesce missed occurrences; a sleeping machine never produces a
        // burst of catch-up model calls. Runs cannot overlap or drift backwards.
        let old = job["next_at"].as_u64().unwrap_or(now);
        let jumps = now.saturating_sub(old) / every.max(1) + 1;
        let at = old.saturating_add(every.saturating_mul(jumps));
        job["next_at"] = json!(at);
        job["status"] = json!(if job["until_at"].as_u64().is_some_and(|end| at >= end) {
            "complete"
        } else {
            "pending"
        });
    } else {
        job["status"] = json!("complete");
    }
}

fn tick(dir: &Path, selected: &Value) -> Result<(), String> {
    let id = selected["id"].as_str().ok_or("schedule has no id")?;
    let path = job_path(dir, id)?;
    // The worker also checks this lock at entry. This cheap probe avoids
    // starting a subprocess just to learn that a human turn is still active.
    let Ok(turn) = turn_lock(dir) else {
        return Ok(());
    };
    let mut job;
    {
        let _guard = jobs_lock(dir)?;
        job = get(dir, id)?;
        if !matches!(job["status"].as_str(), Some("pending" | "running")) {
            return Ok(());
        }
        if expired(&job, crate::stamp()) && job["status"] != "running" {
            job["status"] = json!("complete");
            return save_job(dir, &job);
        }
        if job["status"] == "pending" {
            job["status"] = json!("running");
            job["event"] = json!(format!("{}-{id}", crate::stamp()));
            job["inbox"] = json!(root(dir).join(format!("{id}.inbox")));
            job["result"] = json!(root(dir).join(format!("{id}.result")));
            write(&path, &job)?;
        } else {
            // A crashed host must not blindly replay actions. Recover a fully
            // written answer; otherwise report the interrupted occurrence.
            drop(turn);
            let result = job["result"]
                .as_str()
                .and_then(|p| read(Path::new(p)).ok())
                .map_or_else(
                    || {
                        Err(
                            "Scheduled run was interrupted; inspect its effects before retrying."
                                .into(),
                        )
                    },
                    |v| worker::decode(&v),
                );
            drop(_guard);
            return finish(dir, &job, result);
        }
    }
    drop(turn);
    let mut input = job["context"].clone();
    input["session_dir"] = json!(dir);
    input["inbox"] = job["inbox"].clone();
    input["result"] = job["result"].clone();
    input["timeout_s"] = job["timeout_s"].clone();
    input["schedule_id"] = json!(id);
    input["request"] = json!(format!("Scheduled request {id}: {}\n\nRun the requested task now using current evidence. This occurrence is scoped to this scheduled request. Proposed rites still require acceptance. A repeating schedule is already managed by the host; do not create another timer for the same repetition.", job["note"].as_str().unwrap_or_default()));
    let result = worker::run(input, Arc::new(AtomicBool::new(false)), |step| {
        println!("{id}: {}", step["step"].as_str().unwrap_or_default())
    });
    if result.as_ref().err().is_some_and(|error| error == BUSY) {
        let _guard = jobs_lock(dir)?;
        let mut current = get(dir, id)?;
        if current["status"] == "running" {
            current["status"] = json!("pending");
            write(&path, &current)?;
        }
        return Ok(());
    }
    finish(dir, &job, result)
}

fn finish(dir: &Path, job: &Value, result: Result<super::Vision, String>) -> Result<(), String> {
    let _guard = jobs_lock(dir)?;
    let id = job["id"].as_str().ok_or("missing schedule id")?;
    let mut current = get(dir, id)?;
    if current["status"] == "cancelled" {
        return Ok(());
    }
    let stopped = followups_paused(dir);
    let result = if stopped {
        Err("Stopped by the user.".into())
    } else {
        result
    };
    let needs_acceptance = !stopped && result.as_ref().is_ok_and(|v| v.acts());
    let event = job["event"].as_str().ok_or("missing event id")?;
    write(
        &event_dir(
            dir,
            Path::new(job["catalogue"].as_str().ok_or("missing catalogue")?),
        )
        .join(format!("{event}.json")),
        &json!({
        "id":event,"schedule":id,"catalogue":job["catalogue"],"note":job["note"],
        "context":job["context"],"at":crate::stamp(),"result":worker::encode(&result),"acceptance":needs_acceptance}),
    )?;
    if stopped {
        current["status"] = json!("pending");
    } else {
        current["runs"] = json!(current["runs"].as_u64().unwrap_or(0) + 1);
        if needs_acceptance {
            current["status"] = json!("awaiting_acceptance");
        } else if let Err(error) = result {
            current["status"] = json!("failed");
            current["error"] = json!(error);
        } else {
            next(&mut current, crate::stamp());
        }
    }
    save_job(dir, &current)?;
    let mut unread = Vec::new();
    if let Some(inbox) = job["inbox"].as_str() {
        unread = kaos_core::inbox::drain(Path::new(inbox));
        let _ = std::fs::remove_file(Path::new(inbox).with_extension("history"));
    }
    if let Some(result) = job["result"].as_str() {
        let _ = std::fs::remove_file(result);
    }
    drop(_guard);
    if !stopped && !unread.is_empty() {
        create(
            dir,
            &Context::restored(&job["context"])?,
            &unread.join("\n\n"),
            Options::default(),
        )?;
    }
    Ok(())
}

pub fn events(dir: &Path, catalogue: &Path) -> Vec<(PathBuf, Value)> {
    let mut paths: Vec<_> = std::fs::read_dir(event_dir(dir, catalogue))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "json"))
        .map(|e| e.path())
        .collect();
    paths.sort();
    // Bound how much a freshly reopened window reads per frame, even after
    // months of scheduled work. All remaining answers stay durable on disk.
    let mut events: Vec<_> = paths
        .into_iter()
        .take(16)
        .filter_map(|path| read(&path).ok().map(|v| (path, v)))
        .filter(|(_, v)| {
            v["catalogue"]
                .as_str()
                .is_some_and(|p| Path::new(p) == catalogue)
        })
        .collect();
    events.sort_by_key(|(_, v)| v["at"].as_u64().unwrap_or(0));
    events
}

/// An accepted/dismissed proposal releases its repeating schedule. The UI owns
/// acceptance and application; the scheduler never applies rites itself.
pub fn acknowledge(dir: &Path, event_path: &Path) -> Result<(), String> {
    let _guard = jobs_lock(dir)?;
    let event = read(event_path)?;
    let mut job = get(
        dir,
        event["schedule"].as_str().ok_or("missing schedule id")?,
    )?;
    if job["status"] == "awaiting_acceptance" && job["event"] == event["id"] {
        next(&mut job, crate::stamp());
        save_job(dir, &job)?;
    }
    std::fs::remove_file(event_path).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(event_path.with_extension("seen"));
    let _ = std::fs::remove_file(event_path.with_extension("lock"));
    Ok(())
}

pub fn describe(job: &Value) -> String {
    let at = job["next_at"].as_u64().unwrap_or(0);
    let seconds = at.saturating_sub(crate::stamp()) / 1000;
    let runtime = job["timeout_s"].as_u64().map_or_else(
        || "runtime grows automatically".to_string(),
        |seconds| format!("runtime limit {seconds}s"),
    );
    format!(
        "{} · {} · {} run(s) · next in {}s · {} · {}",
        job["id"].as_str().unwrap_or("?"),
        job["status"].as_str().unwrap_or("unknown"),
        job["runs"].as_u64().unwrap_or(0),
        seconds,
        runtime,
        job["note"].as_str().unwrap_or_default()
    )
}

pub const HELP: &str = "kaos abraxas schedule [--after 5m] [--every 1h] [--for 8h] [--runs 3] [--timeout 3m] TASK\n\
kaos abraxas schedules\n\
kaos abraxas cancel-schedule ID\n\
kaos abraxas pause-schedules | resume-schedules\n\n\
Schedules retain the current model, universe and working directory. They run even with the window closed while the computer is awake. Runs have no default time limit: their budgets grow in place until the task finishes or you stop it. --for limits how long repetitions continue; an explicit --timeout limits each run. Configured agent limits still apply. Missed repetitions coalesce into one run. Rites await acceptance in chat. Stop pauses automation; cancel removes one schedule. Waiting makes no model calls.\n";

/// Small CLI surface also available to the model through its existing bash tool.
pub fn command(args: &[String], executable: &Path, cwd: &Path) -> Result<String, String> {
    let dir = crate::root::Root::active().sessions();
    if args.iter().any(|s| s == "--help" || s == "-h") {
        return Ok(HELP.into());
    }
    match args.first().map(String::as_str).unwrap_or_default() {
        "schedules" => {
            let jobs = list(&dir);
            Ok(format!(
                "Automation: {}\n{}",
                if followups_paused(&dir) {
                    "paused"
                } else {
                    "enabled"
                },
                if jobs.is_empty() {
                    "No schedules.".into()
                } else {
                    jobs.iter().map(describe).collect::<Vec<_>>().join("\n")
                }
            ))
        }
        "cancel-schedule" => {
            let id = args.get(1).ok_or("give a schedule id")?;
            if std::env::var("KAOS_ABRAXAS_SCHEDULE_ID").as_deref() == Ok(id.as_str()) {
                end_repetition(&dir, id)?;
                Ok(format!("Repetition cancelled for {id}; finish this occurrence with the verified result."))
            } else {
                cancel(&dir, id)?;
                Ok(format!("Cancelled {id}."))
            }
        }
        "pause-schedules" => {
            super::pause_followups(&dir, true)?;
            Ok("Abraxas automation paused; an active scheduled run will stop.".into())
        }
        "resume-schedules" => {
            super::pause_followups(&dir, false)?;
            ensure_host(&dir, executable)?;
            Ok("Abraxas automation resumed.".into())
        }
        "schedule" => {
            let mut context = if let Ok(raw) = std::env::var("KAOS_ABRAXAS_CONTEXT") {
                Context::restored(&serde_json::from_str::<Value>(&raw).map_err(|e| e.to_string())?)?
            } else {
                let registry = crate::multiverse::Catalog::open()?.open_one().registry()?;
                Context {
                    registry: registry.root.clone(),
                    universe: registry.active().id,
                    model: kaos_agent::provider::Spec::parse(&kaos_agent::provider::global_model())
                        .canonical(),
                    cwd: cwd.into(),
                    executable: executable.into(),
                }
            };
            context.executable = executable.into();
            let mut options = Options::default();
            let mut words = Vec::new();
            let mut rest = args.iter().skip(1);
            let mut has_after = false;
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--after" | "--every" | "--for" | "--timeout" => {
                        let delay = kaos_agent::conductor::parse_delay(
                            rest.next()
                                .ok_or_else(|| format!("{arg} needs a duration"))?,
                        )?;
                        match arg.as_str() {
                            "--after" => {
                                options.after = delay;
                                has_after = true;
                            }
                            "--every" => options.every = Some(delay),
                            "--for" => options.until = Some(delay),
                            _ => options.timeout = Some(delay),
                        }
                    }
                    "--runs" => {
                        options.runs = Some(
                            rest.next()
                                .ok_or("--runs needs a count")?
                                .parse::<u64>()
                                .map_err(|_| "invalid run count")?,
                        )
                    }
                    "--model" => {
                        context.model = kaos_agent::provider::Spec::parse(
                            rest.next().ok_or("--model needs a model")?,
                        )
                        .canonical()
                    }
                    "--in" => {
                        context.universe = crate::universes::Registry::open_in(&context.registry)?
                            .resolve(rest.next().ok_or("--in needs a universe")?)?
                            .id
                    }
                    "--" => {
                        words.extend(rest.cloned());
                        break;
                    }
                    flag if flag.starts_with('-') => {
                        return Err(format!("unknown schedule option {flag}"))
                    }
                    text => words.push(text.to_string()),
                }
            }
            if !has_after {
                options.after = options.every.unwrap_or(Duration::ZERO);
            }
            let id = create(&dir, &context, &words.join(" "), options)?;
            ensure_host(&dir, executable)?;
            Ok(format!(
                "Scheduled {id}. {}",
                if followups_paused(&dir) {
                    "Automation is paused; resume-schedules enables it."
                } else {
                    "Runs automatically, including with the window closed."
                }
            ))
        }
        _ => Err(HELP.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        dir: PathBuf,
        context: Context,
    }
    impl Fixture {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "kaos-schedules-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let registry =
                crate::universes::Registry::open_in(&dir.join("gods/.universe")).unwrap();
            let context = Context {
                registry: registry.root.clone(),
                universe: registry.active().id,
                model: "sim".into(),
                cwd: dir.clone(),
                executable: dir.join("must-not-be-executed"),
            };
            Self { dir, context }
        }
        fn job(&self, options: Options) -> Value {
            let id = create(
                &self.dir,
                &self.context,
                "Check the release evidence",
                options,
            )
            .unwrap();
            get(&self.dir, &id).unwrap()
        }
        fn running(&self, mut job: Value) -> Value {
            job["status"] = json!("running");
            job["event"] = json!(format!("{}-occurrence", job["id"].as_str().unwrap()));
            job["result"] = json!(self.dir.join("result.json"));
            job["inbox"] = json!(self.dir.join("turn.inbox"));
            save_job(&self.dir, &job).unwrap();
            job
        }
        fn events(&self) -> Vec<(PathBuf, Value)> {
            events(&self.dir, &self.context.registry)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
    fn answer() -> super::super::Vision {
        super::super::Vision {
            speech: "Verified scheduled work.".into(),
            source: None,
            casting: None,
            retries: Vec::new(),
        }
    }

    /// The turn lock names who holds it and where its answer will land, so
    /// a window that did not start the turn can show it, stop it and take up
    /// its answer; released, it names nobody.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_held_turn_names_its_holder_and_its_answer() {
        let f = Fixture::new();
        assert_eq!(turn_holder(&f.dir), None);
        let result = f.dir.join("turn.result");
        let held = turn_lock_for(&f.dir, &result).unwrap();
        let holder = turn_holder(&f.dir).expect("the lock has a holder");
        assert_eq!(holder.pid, std::process::id());
        assert_eq!(holder.result.as_deref(), Some(result.as_path()));
        assert_eq!(turn_lock(&f.dir).unwrap_err(), BUSY);
        drop(held);
        assert_eq!(turn_holder(&f.dir), None);
    }

    #[test]
    fn an_open_but_unlocked_descriptor_is_not_an_active_turn() {
        let f = Fixture::new();
        let held = turn_lock_for(&f.dir, &f.dir.join("old.result")).unwrap();
        let reader = File::open(f.dir.join("abraxas.turn.lock")).unwrap();
        drop(held);
        assert_eq!(turn_holder(&f.dir), None);
        let _next = turn_lock(&f.dir).expect("a new turn can start");
        drop(reader);
    }

    #[test]
    fn default_schedules_do_not_turn_a_model_call_allowance_into_a_deadline() {
        let f = Fixture::new();
        let job = f.job(Options::default());
        assert!(job["timeout_s"].is_null());
        assert!(describe(&job).contains("runtime grows automatically"));
        let saved = get(&f.dir, job["id"].as_str().unwrap()).unwrap();
        assert!(saved["timeout_s"].is_null());
        let bounded = f.job(Options {
            timeout: Some(Duration::from_secs(600)),
            ..Default::default()
        });
        assert_eq!(bounded["timeout_s"], 600);
        assert!(describe(&bounded).contains("runtime limit 600s"));
    }

    #[test]
    fn durable_job_preserves_scope_and_long_delays_without_a_model_call() {
        let f = Fixture::new();
        let before = crate::stamp();
        let job = f.job(Options {
            after: Duration::from_secs(72 * 3600),
            timeout: Some(Duration::from_secs(37)),
            ..Default::default()
        });
        assert_eq!(job["context"], f.context.saved());
        assert!(job["next_at"].as_u64().unwrap() >= before + 72 * 3600 * 1000);
        assert_eq!(job["timeout_s"], 37);
        assert_eq!(list(&f.dir).len(), 1);
        assert!(f.events().is_empty());
    }

    #[test]
    fn repetition_coalesces_missed_runs_and_obeys_count_and_end_time() {
        let mut job =
            json!({"every_ms":10_000,"next_at":10_000,"runs":1,"max_runs":3,"until_at":100_000});
        next(&mut job, 75_000);
        assert_eq!(job["next_at"], 80_000);
        assert_eq!(job["status"], "pending");
        job["runs"] = json!(3);
        next(&mut job, 80_000);
        assert_eq!(job["status"], "complete");
        job["runs"] = json!(1);
        next(&mut job, 99_000);
        assert_eq!(
            job["status"], "complete",
            "no new run at or after the deadline"
        );
    }

    #[test]
    fn due_work_waits_while_the_conversation_has_an_active_turn() {
        let f = Fixture::new();
        let job = f.job(Options::default());
        let _turn = turn_lock(&f.dir).unwrap();
        tick(&f.dir, &job).unwrap();
        assert_eq!(
            get(&f.dir, job["id"].as_str().unwrap()).unwrap()["status"],
            "pending"
        );
        assert!(f.events().is_empty());
    }

    #[test]
    fn a_completed_run_is_delivered_once_and_archived_outside_the_polling_set() {
        let f = Fixture::new();
        let job = f.running(f.job(Options::default()));
        finish(&f.dir, &job, Ok(answer())).unwrap();
        assert_eq!(
            get(&f.dir, job["id"].as_str().unwrap()).unwrap()["status"],
            "complete"
        );
        assert!(list(&f.dir).is_empty());
        let (path, event) = f.events().pop().unwrap();
        assert_eq!(event["context"], f.context.saved());
        assert_eq!(
            worker::decode(&event["result"]).unwrap().speech,
            "Verified scheduled work."
        );
        acknowledge(&f.dir, &path).unwrap();
        assert!(f.events().is_empty());
    }

    #[test]
    fn proposed_rites_wait_for_ui_acceptance_before_repeating() {
        let f = Fixture::new();
        let job = f.running(f.job(Options {
            every: Some(Duration::from_secs(10)),
            ..Default::default()
        }));
        let registry = crate::universes::Registry::open_in(&f.context.registry).unwrap();
        let cosmos = crate::cosmos::Cosmos::read(&registry);
        let source = "(decree \"scheduled gate\" \"Verify before shipping\")";
        let casting = crate::ritual::plan(
            source,
            &crate::ritual::Officiant {
                registry: &registry,
                cosmos: &cosmos,
                universe: registry.active(),
                god: String::new(),
                by: "abraxas".into(),
            },
        )
        .unwrap();
        let mut vision = answer();
        vision.source = Some(source.into());
        vision.casting = Some(casting);
        finish(&f.dir, &job, Ok(vision)).unwrap();
        let pending = get(&f.dir, job["id"].as_str().unwrap()).unwrap();
        assert_eq!(pending["status"], "awaiting_acceptance");
        assert_eq!(pending["runs"], 1);
        let (path, event) = f.events().pop().unwrap();
        assert_eq!(event["acceptance"], true);
        assert!(crate::law::in_force(&registry, &registry.active()).is_empty());
        acknowledge(&f.dir, &path).unwrap();
        assert_eq!(
            get(&f.dir, job["id"].as_str().unwrap()).unwrap()["status"],
            "pending"
        );
    }

    #[test]
    fn stop_or_cancel_cannot_deliver_a_late_actionable_reply() {
        let f = Fixture::new();
        let job = f.running(f.job(Options::default()));
        super::super::pause_followups(&f.dir, true).unwrap();
        finish(&f.dir, &job, Ok(answer())).unwrap();
        assert!(worker::decode(&f.events()[0].1["result"]).is_err());
        assert_eq!(
            get(&f.dir, job["id"].as_str().unwrap()).unwrap()["status"],
            "pending"
        );
        cancel(&f.dir, job["id"].as_str().unwrap()).unwrap();
        finish(&f.dir, &job, Ok(answer())).unwrap();
        assert!(f.events().is_empty());
        assert_eq!(
            get(&f.dir, job["id"].as_str().unwrap()).unwrap()["status"],
            "cancelled"
        );
    }

    #[test]
    fn host_recovery_uses_a_saved_reply_and_never_replays_uncertain_actions() {
        let f = Fixture::new();
        let job = f.running(f.job(Options::default()));
        write(
            Path::new(job["result"].as_str().unwrap()),
            &worker::encode(&Ok(answer())),
        )
        .unwrap();
        tick(&f.dir, &job).unwrap();
        assert_eq!(
            get(&f.dir, job["id"].as_str().unwrap()).unwrap()["status"],
            "complete"
        );
        let job = f.running(f.job(Options::default()));
        tick(&f.dir, &job).unwrap();
        assert_eq!(
            get(&f.dir, job["id"].as_str().unwrap()).unwrap()["status"],
            "failed"
        );
    }

    #[test]
    fn a_task_can_end_its_own_repetition_and_still_deliver_the_final_answer() {
        let f = Fixture::new();
        let job = f.running(f.job(Options {
            every: Some(Duration::from_secs(10)),
            ..Default::default()
        }));
        let id = job["id"].as_str().unwrap();
        end_repetition(&f.dir, id).unwrap();
        assert!(!cancelled(&f.dir, id));
        finish(&f.dir, &job, Ok(answer())).unwrap();
        assert_eq!(get(&f.dir, id).unwrap()["status"], "complete");
        assert!(worker::decode(&f.events()[0].1["result"]).is_ok());
    }
}
