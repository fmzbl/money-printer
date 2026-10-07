//! Private subprocess transport for an interruptible Abraxas turn.
//!
//! Progress travels over stdout; the complete result is atomic on disk so a
//! long answer never encounters a terminal/log line's truncation limit.

use super::{Chat, Vision};
use crate::abraxas;
use crate::{ritual::Casting, universes::Registry};
use kaos_agent::provider::Spec;
use kaos_core::jobs::{Event, Job, Launch};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

pub fn serve(mut input: impl Read, mut output: impl Write) -> Result<(), String> {
    let mut text = String::new();
    input.read_to_string(&mut text).map_err(|e| e.to_string())?;
    let input: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let field = |name: &str| {
        input[name]
            .as_str()
            .ok_or_else(|| format!("missing worker {name}"))
    };
    let result_path = Path::new(field("result")?);
    // A turn belongs to the window that started it unless the person asked
    // for it to keep working after that window closes.
    if std::env::var(super::BACKGROUND_ENV).ok().as_deref() != Some("1") {
        kaos_core::processes::end_with_parent();
    }
    let result = (|| {
        let _turn = super::schedule::turn_lock_for(Path::new(field("session_dir")?), result_path)?;
        if input["schedule_id"].is_string()
            && !Path::new(field("registry")?)
                .join("registry.json")
                .is_file()
        {
            return Err("The scheduled multiverse no longer exists.".into());
        }
        let registry = Registry::open_in(Path::new(field("registry")?))?;
        let universe = registry.resolve(field("universe")?)?;
        super::converse_agent(
            &mut Chat::open_in(Path::new(field("session_dir")?), super::CHAT_ID),
            field("request")?,
            &registry,
            &universe,
            Path::new(field("cwd")?),
            Path::new(field("executable")?),
            &Spec::parse(field("model")?),
            None,
            Some(Path::new(field("inbox")?).to_path_buf()),
            |step| {
                // Bound progress only. The full tool evidence remains in the
                // durable session, and the final answer is never truncated.
                let text = format!("{}\n{}", step.tool.describe(), step.observation);
                // The step as the chat draws it: the action, what the mind
                // said around it, what it took, and — on the steps where one
                // is due — its line about where the work stands.
                let progress = json!({
                    "step": text.chars().take(8_000).collect::<String>(),
                    "act": {
                        "tool": step.tool.describe(),
                        "kind": step.tool.kind(),
                        "thought": step.thought.chars().take(2_000).collect::<String>(),
                        "seen": step.observation.chars().take(1_200).collect::<String>(),
                        "took_ms": step.took.as_millis() as u64,
                        "tokens_in": step.tokens.prompt,
                        "tokens_out": step.tokens.output,
                        "say": step.say.as_ref().map(|say| json!({
                            "what": say.what, "why": say.why, "how": say.how,
                        })),
                    },
                });
                let _ = writeln!(output, "{progress}");
                let _ = output.flush();
            },
        )
    })();
    crate::atomic_write(result_path, &encode(&result).to_string())
}

pub fn encode(result: &Result<Vision, String>) -> Value {
    match result {
        Ok(vision) => json!({"speech": vision.speech, "source": vision.source,
            "casting": vision.casting.as_ref().map(Casting::saved), "retries": vision.retries}),
        Err(error) => json!({"error": error}),
    }
}

pub fn decode(value: &Value) -> Result<Vision, String> {
    if let Some(error) = value["error"].as_str() {
        return Err(error.into());
    }
    Ok(Vision {
        speech: value["speech"]
            .as_str()
            .ok_or("missing Abraxas answer")?
            .into(),
        source: value["source"].as_str().map(str::to_string),
        casting: if value["casting"].is_null() {
            None
        } else {
            Some(Casting::restored(&value["casting"])?)
        },
        retries: serde_json::from_value(value["retries"].clone()).map_err(|e| e.to_string())?,
    })
}

/// Called only after the worker has exited, so it cannot race a session save.
pub fn record_stop(
    dir: &Path,
    request: &str,
    before: usize,
    inbox: &Path,
    trace: &str,
) -> Result<(), String> {
    record_stop_in(
        &mut Chat::open_in(dir, super::CHAT_ID),
        request,
        before,
        inbox,
        trace,
        "Stopped by the user. Automatic follow-ups are paused. Completed tool actions remain in effect; inspect current state before continuing.",
    )
}

fn record_stop_in(
    chat: &mut Chat,
    request: &str,
    before: usize,
    inbox: &Path,
    trace: &str,
    reason: &str,
) -> Result<(), String> {
    use kaos_core::sessions::{Role, Store};
    // A reply can finish just as Stop is pressed. Preserve any exchange the
    // worker already saved, but never turn its result into an accepted rite.
    if chat.session.turns.len() <= before {
        chat.session.push(Role::User, request);
        if let Ok(history) = std::fs::read_to_string(inbox.with_extension("history")) {
            for line in history.lines() {
                if let Ok(message) = serde_json::from_str::<String>(line) {
                    chat.session.push(Role::User, message);
                }
            }
        }
    }
    chat.session.push(Role::Model, reason);
    if let Some(turn) = chat.session.turns.last_mut() {
        turn.trace = kaos_core::sessions::bounded_trace(trace);
    }
    Store::new(&chat.dir).save(&chat.session)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_preserves_large_answers_and_pending_rites() {
        let vision = Vision {
            speech: "complete answer 四\n".repeat(20_000),
            source: Some("(fact \"test\" \"passed\")".into()),
            casting: Some(Casting {
                source: "ritual".into(),
                universe: "origin".into(),
                god: String::new(),
                by: "abraxas".into(),
                at: 42,
                rites: Vec::new(),
                steps: Vec::new(),
            }),
            retries: vec![("old".into(), "refused".into())],
        };
        let encoded = encode(&Ok(vision));
        let decoded = decode(&encoded).unwrap();
        assert_eq!(decoded.speech, "complete answer 四\n".repeat(20_000));
        assert_eq!(decoded.casting.unwrap().by, "abraxas");
        assert_eq!(decoded.retries.len(), 1);
        assert_eq!(
            decode(&encode(&Err("failure".into()))).unwrap_err(),
            "failure"
        );
    }
}

pub fn run(
    input: Value,
    cancel: Arc<AtomicBool>,
    mut progress: impl FnMut(Value),
) -> Result<Vision, String> {
    let result_path = Path::new(input["result"].as_str().ok_or("missing result path")?);
    let session_dir = Path::new(
        input["session_dir"]
            .as_str()
            .ok_or("missing session directory")?,
    );
    let before = abraxas::Chat::open_in(session_dir, abraxas::CHAT_ID)
        .turns()
        .len();
    let began = Instant::now();
    let limit = input["timeout_s"].as_u64().map(Duration::from_secs);
    let schedule_id = input["schedule_id"].as_str();
    let record_stop = |trace: &str| {
        record_stop(
            session_dir,
            input["request"].as_str().unwrap_or_default(),
            before,
            Path::new(input["inbox"].as_str().unwrap_or_default()),
            trace,
        )
    };
    if cancel.load(Ordering::Relaxed) {
        record_stop("")?;
        return Err("Stopped by the user.".into());
    }
    let job = Job::spawn(
        0,
        Launch {
            program: input["executable"]
                .as_str()
                .ok_or("missing executable")?
                .into(),
            args: vec!["abraxas".into(), "--worker".into()],
            cwd: input["cwd"].as_str().ok_or("missing cwd")?.into(),
            env: vec![
                // A nested tool must not overwrite the scheduler's process record.
                (kaos_core::processes::ID_ENV.into(), String::new()),
                (
                    "KAOS_SESSION_DIR".into(),
                    session_dir.to_string_lossy().into(),
                ),
                // The multiverse-local inference switch. The worker reads the
                // marker on every Ollama call, and the global switch is ORed
                // with it by `kaos_agent::inference`.
                (
                    kaos_agent::inference::SCOPE_ENV.into(),
                    input["registry"].as_str().unwrap_or_default().into(),
                ),
                // The window this turn works for, so `kaos app …` from its
                // shell drives that window and no other.
                (
                    crate::app::WINDOW_ENV.into(),
                    if crate::app::dir_of(std::process::id()).is_dir() {
                        std::process::id().to_string()
                    } else {
                        String::new()
                    },
                ),
                (
                    "KAOS_ABRAXAS_SCHEDULE_ID".into(),
                    schedule_id.unwrap_or_default().into(),
                ),
                // Whether the window applies what this turn proposes: said to
                // Abraxas, so it does not ask for an approval nobody gives.
                (
                    super::AUTO_ACCEPT_ENV.into(),
                    if input["auto_accept"].as_bool() == Some(true) {
                        "1"
                    } else {
                        ""
                    }
                    .into(),
                ),
                // A scheduled turn is background by nature; a window's turn
                // only when the person ticked "Keep working when closed".
                (
                    super::BACKGROUND_ENV.into(),
                    if schedule_id.is_some() || input["background"].as_bool() == Some(true) {
                        "1"
                    } else {
                        ""
                    }
                    .into(),
                ),
                (
                    "KAOS_ABRAXAS_CONTEXT".into(),
                    json!({"registry":input["registry"],
                    "universe":input["universe"],"model":input["model"],"cwd":input["cwd"],
                    "executable":input["executable"]})
                    .to_string(),
                ),
            ],
            stdin: Some(input.to_string()),
            process_group: true,
        },
    )?;
    let mut stopping = false;
    let mut timed_out = false;
    let mut trace = Vec::new();
    let mut diagnostics = String::new();
    let code = loop {
        let scheduled_stop = schedule_id.is_some_and(|id| {
            super::followups_paused(session_dir) || super::schedule::cancelled(session_dir, id)
        });
        timed_out |= limit.is_some_and(|limit| began.elapsed() >= limit);
        if (cancel.load(Ordering::Relaxed) || scheduled_stop || timed_out) && !stopping {
            job.kill();
            stopping = true;
        }
        let mut exit = None;
        for event in job.drain() {
            match event {
                Event::Line(line) => {
                    if let Some((step, value)) = serde_json::from_str::<Value>(&line)
                        .ok()
                        .and_then(|v| Some((v["step"].as_str()?.to_string(), v)))
                    {
                        trace.push(step);
                        progress(value);
                    } else if diagnostics.len() < 4096 {
                        diagnostics.push_str(&line);
                        diagnostics.push('\n');
                    }
                }
                Event::Done(code) => exit = Some(code),
            }
        }
        if let Some(code) = exit {
            break code;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    // Done means the worker has been reaped. Discard even a completed result
    // if Stop won the race; in particular it cannot auto-accept a late plan.
    let result = if stopping || cancel.load(Ordering::Relaxed) {
        let reason = if timed_out {
            "Scheduled run reached its time limit; completed actions may remain in effect."
        } else {
            "Stopped by the user."
        };
        record_stop_in(
            &mut Chat::open_in(session_dir, super::CHAT_ID),
            input["request"].as_str().unwrap_or_default(),
            before,
            Path::new(input["inbox"].as_str().unwrap_or_default()),
            &trace.join("\n\n"),
            reason,
        )?;
        Err(reason.into())
    } else {
        std::fs::read_to_string(result_path)
            .map_err(|e| {
                format!(
                    "Abraxas worker exited ({code}): {e}. {}",
                    diagnostics.trim()
                )
            })
            .and_then(|text| serde_json::from_str::<Value>(&text).map_err(|e| e.to_string()))
            .and_then(|value| decode(&value))
    };
    if schedule_id.is_none() {
        let _ = std::fs::remove_file(result_path);
    }
    result
}

#[cfg(all(test, unix))]
mod supervisor_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    #[test]
    fn cancellation_interrupts_a_blocked_worker_and_saves_the_conversation() {
        let root = std::env::temp_dir().join(format!(
            "kaos-abraxas-worker-{}-{}",
            std::process::id(),
            crate::stamp()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let executable = root.join("worker");
        std::fs::write(&executable, "#!/bin/sh\ncat >/dev/null\nprintf '%s\\n' '{\"step\":\"request in progress\"}'\nsleep 30\ntouch should-not-exist\n").unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        let inbox = root.join("turn.inbox");
        std::fs::write(inbox.with_extension("history"), "\"a steering message\"\n").unwrap();
        let input = serde_json::json!({"request": "an active request", "cwd": root,
            "executable": executable, "session_dir": root.join("sessions"),
            "inbox": inbox, "result": root.join("result")});
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            run(input, flag, |step| {
                let _ = tx.send(step["step"].as_str().unwrap_or_default().to_string());
            })
        });
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            "request in progress"
        );
        let at = Instant::now();
        cancel.store(true, Ordering::Relaxed);
        assert_eq!(worker.join().unwrap().unwrap_err(), "Stopped by the user.");
        assert!(at.elapsed() < Duration::from_secs(2));
        let chat = abraxas::Chat::open_in(&root.join("sessions"), abraxas::CHAT_ID);
        assert_eq!(chat.turns().len(), 3);
        assert_eq!(chat.turns()[0].text, "an active request");
        assert_eq!(chat.turns()[1].text, "a steering message");
        assert!(chat.turns()[2].text.contains("Stopped by the user"));
        assert!(chat.turns()[2].trace.contains("request in progress"));
        assert!(!root.join("should-not-exist").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_unbounded_scheduled_worker_stays_alive_and_can_still_be_stopped() {
        let root = std::env::temp_dir().join(format!(
            "kaos-abraxas-unbounded-{}-{}",
            std::process::id(),
            crate::stamp()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let executable = root.join("worker");
        std::fs::write(&executable, "#!/bin/sh\ncat >/dev/null\nsleep 1.2\nprintf '%s\\n' '{\"step\":\"still working beyond one second\"}'\nsleep 30\ntouch should-not-exist\n").unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        let input = json!({"request":"keep working","executable":executable,"cwd":root,
            "inbox":root.join("turn.inbox"),"result":root.join("result.json"),
            "session_dir":root.join("sessions"),"schedule_id":"test","timeout_s":null});
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            run(input, Arc::new(AtomicBool::new(false)), |step| {
                let _ = tx.send(step["step"].as_str().unwrap_or_default().to_string());
            })
        });
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            "still working beyond one second"
        );
        let began = Instant::now();
        super::super::pause_followups(&root.join("sessions"), true).unwrap();
        assert_eq!(worker.join().unwrap().unwrap_err(), "Stopped by the user.");
        assert!(began.elapsed() < Duration::from_secs(2));
        assert!(!root.join("should-not-exist").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_scheduled_run_has_a_hard_timeout_even_inside_a_blocked_call() {
        let root = std::env::temp_dir().join(format!(
            "kaos-abraxas-timeout-{}-{}",
            std::process::id(),
            crate::stamp()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let executable = root.join("worker");
        std::fs::write(
            &executable,
            "#!/bin/sh\ncat >/dev/null\nsleep 30\ntouch should-not-exist\n",
        )
        .unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        let input = json!({"request":"a bounded check","executable":executable,"cwd":root,
            "inbox":root.join("turn.inbox"),"result":root.join("result.json"),
            "session_dir":root.join("sessions"),"schedule_id":"test","timeout_s":1});
        let began = Instant::now();
        let error = run(input, Arc::new(AtomicBool::new(false)), |_| {}).unwrap_err();
        assert!(error.contains("time limit"));
        assert!(began.elapsed() < Duration::from_secs(3));
        let chat = Chat::open_in(&root.join("sessions"), super::super::CHAT_ID);
        assert!(chat.turns().last().unwrap().text.contains("time limit"));
        assert!(!root.join("should-not-exist").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
