//! Applying a God-scoped rite with no window open.
//!
//! A God is a workspace file: its beings, their queues, the links between them
//! and the vigils they keep are fields in `workspace.json`, and a running
//! window is what usually edits them. That left every rite that acts INSIDE a
//! God — invoke, charge, bind, consecrate — waiting in an inbox until somebody
//! opened the God in the editor. A universe left running unattended could
//! therefore grow laws, bonds and facts, but never build or retune a team: the
//! thing a ritual is most often written to do was the thing
//! `kaos pleroma run` could not finish.
//!
//! These operations write the same fields the window writes. The caller holds
//! the workspace writer lock, so a headless host and a window cannot race.
//! An accepted resume restores the previous charge for the tool runtime. The
//! destructive half of the framework — banish, erase, unmake, release — is
//! deliberately NOT here: a headless host that can end beings while nobody is
//! looking is a different and much worse object than one that can start them.
//! Those keep waiting for a window, which is where a person is.

use std::path::Path;

/// Where a being lives once it exists: its numeric id in its God.
type Id = u64;

/// Hold the same writer lock as the visual workspace for a headless operation.
pub(crate) struct Lock(std::fs::File);

impl Lock {
    pub(crate) fn acquire(root: &Path) -> Result<Self, String> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("workspace.lock"))
            .map_err(|e| e.to_string())?;
        kaos_core::processes::try_lock(&file)
            .map_err(|e| format!("workspace is already hosted: {e}"))?;
        Ok(Self(file))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Retry an accepted, inactive being without requiring a visual window.
/// The caller holds the workspace writer lock.
pub(crate) fn resume(root: &Path, being: &str) -> Result<String, String> {
    let mut state = read(root)?;
    let id = find(&state, being).ok_or_else(|| format!("no being {being}"))?;
    let parent = state["agents"]
        .as_array()
        .and_then(|agents| agents.iter().find(|agent| agent["id"].as_u64() == Some(id)))
        .and_then(|agent| agent["manager"].as_u64());
    if let Some(reason) = branch_blocker(&state, parent) {
        return Err(reason);
    }
    if background_turn_pending(root, id) {
        return Err("the agent has a background turn to reconcile before retrying".into());
    }
    let agent = agent_mut(&mut state, id).ok_or("no being")?;
    if agent["status"].as_str() == Some("awaiting confirmation")
        || agent["runtime_pid"]
            .as_u64()
            .and_then(|pid| u32::try_from(pid).ok())
            .is_some_and(kaos_core::processes::pid_alive)
    {
        return Err("stop the active turn before retrying".into());
    }
    let queued = agent["queue"].as_array().is_some_and(|q| !q.is_empty());
    if !queued {
        let prompt = agent["last_prompt"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string);
        if let Some(prompt) = prompt {
            agent["queue"] = serde_json::json!([prompt]);
        }
        // An idle, never-charged manager can still hold its entire branch.
        // Releasing that hold does not invent a task or replay a child's work.
    }
    agent["paused"] = false.into();
    agent["held"] = false.into();
    let queued = agent["queue"].as_array().is_some_and(|q| !q.is_empty());
    agent["status"] = if queued { "queued" } else { "idle" }.into();
    state["dispatch_enabled"] = true.into();
    write(root, &state)?;
    Ok(format!("agent {id} resumed; {}", if queued {
        "queued for the headless runtime"
    } else {
        "idle until charged; its unheld descendants may dispatch"
    }))
}

/// Set the mind a closed being uses from its next turn. The caller holds the
/// workspace writer lock, so a dispatch cannot observe a half-written model
/// and session update.
pub(crate) fn attune(root: &Path, being: &str, model: &str) -> Result<String, String> {
    let mut state = read(root)?;
    let id = find(&state, being).ok_or_else(|| format!("no being {being}"))?;
    // Decode the separate transcript before changing either file. A damaged
    // transcript is evidence to preserve and report, never permission to
    // replace the being's history with a blank session.
    let session_path = root.join("sessions").join(format!("{id}.session"));
    let separate_session = if session_path.is_file() {
        let text = std::fs::read_to_string(&session_path)
            .map_err(|error| format!("{}: {error}", session_path.display()))?;
        let mut session = kaos_core::sessions::Session::decode(&text)
            .map_err(|error| format!("{}: {error}", session_path.display()))?;
        session.model = model.to_string();
        Some(session.encode())
    } else {
        None
    };
    let agent = agent_mut(&mut state, id).ok_or("no being")?;
    agent["model"] = model.into();
    if let Some(encoded) = agent["session"].as_str() {
        if let Ok(mut session) = kaos_core::sessions::Session::decode(encoded) {
            session.model = model.to_string();
            agent["session"] = session.encode().into();
        }
    }
    write(root, &state)?;

    // Newer workspaces keep conversations in their own files instead of
    // embedding them in workspace.json. Keep either representation aligned.
    if let Some(session) = separate_session {
        crate::atomic_write(&session_path, &session)?;
    }
    Ok(format!("agent {id} thinks with {model} from its next turn"))
}

/// A background turn owns its result even after its process exits. Let its
/// owning chat reconcile the log before starting another copy of the work.
pub(crate) fn background_turn_pending(root: &Path, id: u64) -> bool {
    std::fs::read_to_string(root.join("sessions").join(format!("{id}.session")))
        .ok()
        .and_then(|text| kaos_core::sessions::Session::decode(&text).ok())
        .is_some_and(|session| session.background.is_some())
}

fn read(root: &Path) -> Result<serde_json::Value, String> {
    let path = root.join("workspace.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(root: &Path, workspace: &serde_json::Value) -> Result<(), String> {
    crate::atomic_write(
        &root.join("workspace.json"),
        &serde_json::to_string(workspace).map_err(|e| e.to_string())?,
    )?;
    crate::cosmos::write_snapshot(root, workspace)
}

/// Stop every being in a closed God and discard the work it has not started.
///
/// The visual workspace owns this operation while it is open. This is its
/// headless counterpart for an entire-multiverse emergency stop: take the same
/// writer lock, end any recorded runtime, clear every queue and hold the God
/// until somebody explicitly resumes it. Transcripts and the workspace itself
/// are left intact.
///
/// # Errors
///
/// When the workspace is open elsewhere, cannot be read/written, or a live
/// runtime cannot be stopped.
pub fn stop_all(root: &Path) -> Result<usize, String> {
    let _lock = Lock::acquire(root)?;
    let mut workspace = read(root)?;
    let agents = workspace["agents"]
        .as_array_mut()
        .ok_or("this God has no beings array")?;
    let mut stopped = 0usize;
    for agent in agents {
        let queued = agent["queue"].as_array().map_or(0, Vec::len);
        let active = agent["runtime_pid"]
            .as_u64()
            .and_then(|pid| u32::try_from(pid).ok())
            .filter(|pid| kaos_core::processes::pid_alive(*pid));
        if let Some(pid) = active {
            kaos_core::processes::stop_pid(pid)?;
        }
        stopped += queued + usize::from(active.is_some());
        agent["queue"] = serde_json::json!([]);
        agent["batch_next_turn"] = false.into();
        agent["paused"] = false.into();
        agent["held"] = true.into();
        agent["status"] = "stopped".into();
        agent["runtime_pid"] = serde_json::Value::Null;
    }
    workspace["dispatch_enabled"] = false.into();
    write(root, &workspace)?;
    Ok(stopped)
}

/// The being of that name or id, as the workspace numbers it.
fn find(workspace: &serde_json::Value, being: &str) -> Option<Id> {
    let wanted = being.trim().to_lowercase();
    let agents = workspace["agents"].as_array()?;
    if let Ok(id) = wanted.parse::<Id>() {
        if agents.iter().any(|agent| agent["id"].as_u64() == Some(id)) {
            return Some(id);
        }
    }
    agents
        .iter()
        .find(|agent| {
            agent["name"]
                .as_str()
                .is_some_and(|name| name.trim().to_lowercase() == wanted)
        })
        .and_then(|agent| agent["id"].as_u64())
}

fn agent_mut(workspace: &mut serde_json::Value, id: Id) -> Option<&mut serde_json::Value> {
    workspace["agents"]
        .as_array_mut()?
        .iter_mut()
        .find(|agent| agent["id"].as_u64() == Some(id))
}

/// Summon a being, or charge the one that already answers to that name.
///
/// Converges exactly as the planner promises: a second invocation of a name
/// that exists is that being charged with the new domain, never a twin.
///
/// # Errors
///
/// When the workspace cannot be read or written, or `under` names no being.
pub fn invoke(
    root: &Path,
    name: &str,
    role: &str,
    under: &str,
    model: &str,
    domain: &str,
) -> Result<String, String> {
    let mut workspace = read(root)?;
    if let Some(existing) = find(&workspace, name) {
        if !domain.trim().is_empty() {
            charge_id(&mut workspace, existing, domain)?;
            write(root, &workspace)?;
            return Ok(format!("{name} was already here — charged"));
        }
        return Ok(format!("{name} was already here"));
    }
    let lord = if under.trim().is_empty() {
        Some(0)
    } else {
        Some(find(&workspace, under).ok_or_else(|| format!("no being called {under:?}"))?)
    };
    let id = workspace["next_agent"].as_u64().unwrap_or_else(|| {
        workspace["agents"]
            .as_array()
            .map_or(0, |agents| agents.len() as u64)
    });
    let being = serde_json::json!({
        "id": id,
        "name": name,
        "role": if role.trim() == "manager" { "manager" } else { "worker" },
        "manager": lord,
        "status": "idle",
        "task": domain,
        "queue": if domain.trim().is_empty() {
            serde_json::json!([])
        } else {
            serde_json::json!([domain])
        },
        "model": model,
        "vigil": serde_json::Value::Null,
        "on_vigil": false,
        "paused": false,
        "held": false,
        "batch_next_turn": false,
    });
    let session =
        kaos_core::sessions::Session::new(model, workspace["cwd"].as_str().unwrap_or_default());
    crate::atomic_write(
        &root.join("sessions").join(format!("{id}.session")),
        &session.encode(),
    )?;
    workspace["agents"]
        .as_array_mut()
        .ok_or("this God has no beings array")?
        .push(being);
    workspace["next_agent"] = serde_json::json!(id + 1);
    write(root, &workspace)?;
    Ok(format!("{name} summoned as being {id}"))
}

fn charge_id(workspace: &mut serde_json::Value, id: Id, message: &str) -> Result<(), String> {
    let dispatch_enabled = workspace["dispatch_enabled"].as_bool().unwrap_or(true);
    let agent = agent_mut(workspace, id).ok_or_else(|| format!("no being {id}"))?;
    if !agent["queue"].is_array() {
        agent["queue"] = serde_json::json!([]);
    }
    let queue = agent["queue"]
        .as_array_mut()
        .ok_or("a being's queue is not a list")?;
    // Rituals converge. Retrying a cast after a launch/UI failure must not
    // make the being perform the exact same queued charge twice.
    if !queue.iter().any(|queued| queued.as_str() == Some(message)) {
        queue.push(serde_json::json!(message));
    }
    // Match the visual workspace's `enqueue`: a charge that can be taken is
    // visibly queued at once. Previously the headless write-through changed
    // only the hidden queue array and left a finished being labelled `done`,
    // so the Multiverse visualization looked unchanged even though the rite
    // had landed. An emergency-stopped/paused being stays stopped/paused, and
    // an active turn keeps its active status while this waits behind it.
    let inactive = !matches!(
        agent["status"].as_str(),
        Some("working" | "running" | "awaiting confirmation")
    );
    let can_wake = dispatch_enabled
        && !agent["paused"].as_bool().unwrap_or(false)
        && !agent["held"].as_bool().unwrap_or(false)
        && agent["status"].as_str() != Some("stopped");
    if inactive && can_wake {
        agent["status"] = "queued".into();
    }
    Ok(())
}

fn branch_blocker(workspace: &serde_json::Value, mut next: Option<Id>) -> Option<String> {
    let agents = workspace["agents"].as_array()?;
    let mut seen = std::collections::BTreeSet::new();
    while let Some(id) = next {
        if !seen.insert(id) {
            return Some("management hierarchy has a cycle".into());
        }
        let Some(agent) = agents.iter().find(|agent| agent["id"].as_u64() == Some(id)) else {
            return Some(format!("supervising agent {id} is missing"));
        };
        if agent["paused"] == true
            || agent["held"] == true
            || matches!(agent["status"].as_str(), Some("paused" | "stopped"))
        {
            return Some(format!(
                "agent {id} is paused or held; resume that agent before this branch can run"
            ));
        }
        next = agent["manager"].as_u64();
    }
    None
}

/// Give a being a message. It wakes to it on the dispatcher's next beat.
///
/// # Errors
///
/// When the workspace cannot be read or written, or nothing answers to `being`.
pub fn charge(root: &Path, being: &str, message: &str) -> Result<String, String> {
    let mut workspace = read(root)?;
    let id = find(&workspace, being).ok_or_else(|| format!("no being called {being:?}"))?;
    charge_id(&mut workspace, id, message)?;
    write(root, &workspace)?;
    let waiting = if workspace["dispatch_enabled"] == false {
        "workspace dispatch is disabled".to_string()
    } else {
        branch_blocker(&workspace, Some(id)).unwrap_or_else(|| "waiting for the dispatcher".into())
    };
    Ok(format!("{being} charged; queued — {waiting}"))
}

/// A peer link, so two beings may talk without their manager relaying.
///
/// # Errors
///
/// When the workspace cannot be read or written, or either name is unknown.
pub fn bind(root: &Path, a: &str, b: &str) -> Result<String, String> {
    let mut workspace = read(root)?;
    let first = find(&workspace, a).ok_or_else(|| format!("no being called {a:?}"))?;
    let second = find(&workspace, b).ok_or_else(|| format!("no being called {b:?}"))?;
    if workspace["network"]["links"].as_array().is_none() {
        workspace["network"] = serde_json::json!({"links": [], "messages": []});
    }
    let links = workspace["network"]["links"]
        .as_array_mut()
        .ok_or("this God has no link list")?;
    let already = links.iter().any(|link| {
        let pair = (link[0].as_u64(), link[1].as_u64());
        pair == (Some(first), Some(second)) || pair == (Some(second), Some(first))
    });
    if !already {
        links.push(serde_json::json!([first, second]));
    }
    write(root, &workspace)?;
    Ok(format!("{a} ↔ {b}"))
}

/// Make a being permanent: it is charged with `vigil` whenever it has been
/// idle for `every` seconds.
///
/// # Errors
///
/// When the workspace cannot be read or written, or nothing answers to `being`.
pub fn consecrate(root: &Path, being: &str, every: u64, vigil: &str) -> Result<String, String> {
    let mut workspace = read(root)?;
    let id = find(&workspace, being).ok_or_else(|| format!("no being called {being:?}"))?;
    let agent = agent_mut(&mut workspace, id).ok_or_else(|| format!("no being {id}"))?;
    agent["vigil"] = serde_json::json!({"charge": vigil, "every": every, "last": 0});
    write(root, &workspace)?;
    Ok(format!("{being} keeps a vigil every {every}s"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resuming_an_idle_manager_releases_its_branch_without_inventing_work() {
        let root = std::env::temp_dir().join(format!("kaos-idle-resume-{}-{}", std::process::id(), crate::stamp()));
        std::fs::create_dir_all(&root).unwrap();
        let state = serde_json::json!({"dispatch_enabled":false,"agents":[
            {"id":0,"name":"Manager","manager":null,"paused":true,"held":true,"queue":[],"status":"paused"},
            {"id":1,"name":"Worker","manager":0,"paused":false,"held":false,"queue":["Existing work"]},
            {"id":2,"name":"Unrelated","manager":0,"paused":true,"held":true,"queue":["Keep held"]}
        ]});
        write(&root, &state).unwrap();
        assert!(resume(&root, "0").unwrap().contains("idle until charged"));
        resume(&root, "0").unwrap();
        let after = read(&root).unwrap();
        assert_eq!(after["agents"][0]["status"], "idle");
        assert_eq!(after["agents"][0]["paused"], false);
        assert_eq!(after["agents"][0]["held"], false);
        assert_eq!(after["agents"][0]["queue"], serde_json::json!([]));
        assert_eq!(after["agents"][1], state["agents"][1]);
        assert_eq!(after["agents"][2], state["agents"][2]);
        assert_eq!(after["dispatch_enabled"], true);
        assert!(branch_blocker(&after, Some(0)).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn charge_explains_a_paused_parent_and_resume_keeps_new_work() {
        let root = std::env::temp_dir().join(format!(
            "kaos-charge-blocker-{}-{}",
            std::process::id(),
            crate::stamp()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let state = serde_json::json!({"dispatch_enabled":true,"agents":[
            {"id":0,"name":"Coordinator","manager":null,"paused":true,"held":false,"status":"paused","queue":["New instructions"],"last_prompt":"Old instructions"},
            {"id":1,"name":"Worker","manager":0,"paused":false,"held":false,"status":"idle","queue":[]}
        ]});
        crate::atomic_write(&root.join("workspace.json"), &state.to_string()).unwrap();
        let receipt = charge(&root, "1", "Run the checks").unwrap();
        assert!(receipt.contains("agent 0 is paused or held"));
        assert!(resume(&root, "1").unwrap_err().contains("agent 0"));
        resume(&root, "0").unwrap();
        let state = read(&root).unwrap();
        assert_eq!(
            state["agents"][0]["queue"],
            serde_json::json!(["New instructions"])
        );
        assert_eq!(state["agents"][0]["paused"], false);
        resume(&root, "1").unwrap();
        assert_eq!(
            read(&root).unwrap()["agents"][1]["queue"],
            serde_json::json!(["Run the checks"])
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
