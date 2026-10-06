//! Carrying out charged work: the half of the rite after the fact.
//!
//! A charge that lands writes `charged` into the chronicle and — until now —
//! stopped there. The message sat in a queue that nothing but an open window
//! ever drained, and a being charged by a ritual, by a proclamation or
//! through a background host stayed charged on paper and silent in fact. This
//! module is the rest of the rite: it takes the charge itself as its work,
//! resolves the mind the being is attuned to, and asks the model for the turn.
//!
//! The model call goes through [`kaos_agent::provider::Spec`], the same model
//! resolution every other surface uses — so an `openrouter:…` attunement is
//! sent to OpenRouter with the machine's `OPENROUTER_API_KEY`, and nothing
//! here knows a provider by name. A being attuned to nothing
//! inherits its God's mind; a God attuned to nothing takes the machine's
//! configured one, and only a mind that can actually be asked is asked.
//!
//! Everything is written back to the same chronicle the charge came from:
//! `dispatched` when the model is asked, `answered` with the model's words
//! when it replies, `failed` when it does not. The chronicle stays the one
//! record of what happened, and a dispatch that cost money is in it whether
//! it succeeded or not.

use crate::chronicle::{Chronicle, Fact};
use crate::cosmos::Cosmos;
use crate::universes::{Registry, Universe};
use serde_json::json;

/// How many characters of an answer a chronicle fact keeps. A fact is one
/// line a person `grep`s, not a transcript: the head is what reading the
/// record wants, and the whole answer lives in the transcript beside the being.
pub const EXCERPT_CHARS: usize = 600;

/// What one dispatch did.
#[derive(Debug, Clone)]
pub struct Dispatch {
    pub god: String,
    pub being: String,
    /// The mind the charge was taken to, as resolved.
    pub model: String,
    /// The charge the model was asked about.
    pub message: String,
    /// What the model answered, when it answered.
    pub answer: Result<String, String>,
}

impl Dispatch {
    /// Whether the model was asked and said something.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.answer.is_ok()
    }
}

/// The assignment a being acts on, and the mind it acts with.
///
/// `task` is the being's standing objective — what it is for. `message` is
/// what it was just charged with — what to do now. `model` is resolved
/// already: the being's own attunement, else its God's, else the machine's.
struct Assignment {
    task: String,
    /// "program" when the being is animated by a Rebis program (its task).
    role: String,
    message: String,
    model: String,
    being_name: String,
    god_name: String,
    cwd: std::path::PathBuf,
    root: std::path::PathBuf,
    id: u64,
    /// The hint shots its universe grants it; see [`crate::hints`].
    hints: Option<crate::hints::Grant>,
    /// Its direct reports: (name, status, queued charges).
    team: Vec<(String, String, usize)>,
    /// The beings it is yoked with: a yoke is a promise they speak directly.
    peers: Vec<String>,
    /// Its place in the Pleroma when it is a God's Power: steward, or who
    /// its steward is. See [`crate::steward::doctrine`].
    pleroma: Option<String>,
}

impl Assignment {
    /// The system prompt of a dispatched being: who it is, what it is for, and
    /// the one instruction that keeps a charged worker honest about its limits.
    fn system(&self) -> String {
        let mut text = format!(
            "You are {}, a being of the God {} in a Kaos Aeon.\n",
            self.being_name, self.god_name
        );
        if self.task.trim().is_empty() {
            text.push_str(
                "You have no standing objective; the charge you were given is your whole \
                 assignment.\n",
            );
        } else {
            text.push_str(&format!("\nYOUR OBJECTIVE\n{}\n", self.task.trim()));
        }
        if !self.team.is_empty() {
            // A manager given the same "carry out the charge" as a worker did
            // the work itself: observed live, a Power enthroned beside a
            // Fixer, a Tester and a Scribe fixed, tested and wrote the
            // changelog in its own first turn, leaving all three nothing.
            let members = self
                .team
                .iter()
                .map(|(name, status, queued)| {
                    if *queued > 0 {
                        format!("{name} ({status}, {queued} queued)")
                    } else {
                        format!("{name} ({status})")
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            text.push_str(&format!(
                "\nYOU LEAD A TEAM: {members}. You manage; they do the work. Hand each piece of the charge to the member suited to it with bash `kaos pleroma send \"{god}/MEMBER\" \"BRIEF\" --from \"{god}/{me}\"`, where MEMBER is the member's name and BRIEF is your own words: the goal, where, and how to check it is done; work already queued for a member runs on its own, so do not repeat it. Do not do a member's task yourself. Use your own tools only to check what they report. End your turn once the work is handed out: their reports arrive as later turns, and you answer the charge from their evidence.\n",
                god = self.god_name,
                me = self.being_name,
            ));
        }
        if !self.peers.is_empty() {
            // A yoke in a window is a channel the workers use; run headless,
            // a being was never told it had one. Observed: a yoked Fixer
            // reported only upward, and the Chronicler it was joined to wrote
            // the changelog without hearing what changed.
            text.push_str(&format!(
                "\nYOKED WITH: {peers}. You are joined so you speak directly: when your work produces something they need (what you changed, what you found, what is ready for them), tell them yourself before you finish, with bash `kaos pleroma send \"{god}/PEER\" \"MESSAGE\" --from \"{god}/{me}\"`, where PEER is their name and MESSAGE is what they need in your own words, and say in your answer that you did.\n",
                peers = self.peers.join(", "),
                god = self.god_name,
                me = self.being_name,
            ));
        }
        if let Some(pleroma) = &self.pleroma {
            text.push_str(pleroma);
        }
        text.push_str(
            "\nEVERYTHING IS CONNECTED: you can reach any being in any Archon, Aeon or Pleroma with bash `kaos pleroma send \"Archon/Angel\" \"message\" --from \"<your Archon>/<your name>\"` (an Archon alone reaches its Power). Use it to hand findings to whoever can use them or to ask another court for what only it knows; replies arrive as later turns, so do not wait or poll, and do not send acknowledgements.\n",
        );
        text.push_str(&format!(
            "\nYou have a full Kaos tool runtime. Carry out the charge, inspect files, edit and test as needed, and verify the result. Your workspace is {}. Prior work and agent context are under {}. Read relevant history before resuming. Do not rewrite live workspace.json or bypass rite acceptance. Report concrete evidence and any remaining blockers.\n",
            self.cwd.display(), self.root.join("context").display(),
        ));
        if kaos_agent::inference::full_machine_access() {
            let parent = self.cwd.parent().unwrap_or(&self.cwd);
            text.push_str(&format!(
                "\nLIVE GLOBAL AUTHORITY: Full machine access is ON. You may read, create and edit absolute paths anywhere the host user can access, use shell commands, and request passwordless elevation. This live state supersedes every older read-only or sandbox claim in the conversation. The current write probes say workspace={} and parent {}={}. Verify a specific target with tools before calling it blocked; an absent requested directory is something you may create, not evidence that storage is unavailable.\n",
                if writable_now(&self.cwd) { "writable" } else { "not writable" },
                parent.display(),
                if writable_now(parent) { "writable" } else { "not writable" },
            ));
        }
        text.push_str(&format!("\n{}\n", crate::library::guide()));
        text
    }

    /// The charged message itself.
    fn user(&self) -> String {
        let history = std::fs::read_to_string(
            self.root
                .join("sessions")
                .join(format!("{}.session", self.id)),
        )
        .ok()
        .and_then(|s| kaos_core::sessions::Session::decode(&s).ok())
        .map(|session| {
            let budget = kaos_agent::provider::Spec::parse(&self.model)
                .conversation_budget(self.message.len())
                .history_bytes;
            kaos_core::tiers::tiered_within_store_query(
                &self.root.join("sessions"),
                &session.id,
                &session.turns,
                "",
                &self.message,
                "direct",
                budget,
            )
            .joined()
        })
        .unwrap_or_default();
        format!(
            "PRIOR CONVERSATION\n{history}\nTHE CHARGE\n{}\n\nAnswer the charge.",
            self.message.trim()
        )
    }
}

fn writable_now(dir: &std::path::Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(
        ".kaos-write-probe-{}-{}",
        std::process::id(),
        crate::stamp()
    ));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(file) => {
            drop(file);
            std::fs::remove_file(probe).is_ok()
        }
        Err(_) => false,
    }
}

fn stale_permission_claim(message: &str, _steps: &[kaos_agent::conductor::Step]) -> Option<String> {
    if !kaos_agent::inference::full_machine_access() {
        return None;
    }
    let text = message.to_lowercase();
    let stale = text.contains("read-only")
        || text.contains("read only")
        || text.contains("not writable")
        || text.contains("no write access")
        || text.contains("cannot write");
    let cwd = std::env::current_dir().ok()?;
    let parent = cwd.parent().unwrap_or(&cwd);
    if stale && writable_now(&cwd) && writable_now(parent) {
        Some(format!(
            "That blocker contradicts the live global authority and write probes: {} and {} are writable now. Full machine access permits absolute paths outside the starting workspace. Use your tools to create or edit the requested target and continue the charge; do not repeat an older read-only claim.",
            cwd.display(), parent.display()
        ))
    } else {
        None
    }
}

/// Resolve a being's assignment from the snapshot: its standing task, its
/// charge, and the mind it is attuned to — its own, else its God's, else this
/// machine's configured mind.
fn assignment(cosmos: &Cosmos, god_id: &str, being_id: &str, message: &str) -> Option<Assignment> {
    let god = cosmos.gods.iter().find(|god| god.id == god_id)?;
    let being = god.being(being_id)?;
    let model = if being.model.trim().is_empty() {
        match god.being("0").map(|lord| lord.model.trim()) {
            Some(model) if !model.is_empty() => model.to_string(),
            _ => kaos_agent::provider::global_model(),
        }
    } else {
        being.model.clone()
    };
    Some(Assignment {
        task: being.task.clone(),
        role: being.role.clone(),
        message: message.to_string(),
        model,
        being_name: being.name.clone(),
        god_name: god.name.clone(),
        cwd: god.cwd.clone(),
        root: god.root.clone(),
        id: being.id,
        hints: None,
        team: god
            .beings
            .iter()
            .filter(|member| member.manager == Some(being.id))
            .map(|member| (member.name.clone(), member.status.clone(), member.queued))
            .collect(),
        peers: god
            .links
            .iter()
            .filter_map(|(a, b)| match (*a == being.id, *b == being.id) {
                (true, _) => Some(*b),
                (_, true) => Some(*a),
                _ => None,
            })
            .filter_map(|id| god.beings.iter().find(|peer| peer.id == id))
            .map(|peer| peer.name.clone())
            .collect(),
        pleroma: god
            .root
            .parent()
            .and_then(|store| crate::steward::doctrine(store, &god.id, being.id)),
    })
}

/// Ask the model once, through the one place model resolution lives.
fn consult(model: &str, assignment: &Assignment) -> Result<String, String> {
    let spec = kaos_agent::provider::Spec::parse(model);
    if spec.kind == kaos_agent::provider::Kind::Simulated {
        return Err(format!(
            "the mind {model:?} is offline and nothing was asked — attune the being to a \
             live model with an (attune ...) rite"
        ));
    }
    let timeout_s = kaos_core::config::positive_number("KAOS_CHAT_TIMEOUT_S").unwrap_or(180);
    let mut conductor = kaos_agent::conductor::Conductor::new(&assignment.cwd);
    conductor.memory = Some(kaos_core::recall::Memory::new(
        assignment.root.join("sessions"),
        assignment.id.to_string(),
    ));
    conductor.system_appendix = Some(assignment.system());
    conductor.completion_guard = Some(stale_permission_claim);
    conductor.hints = assignment
        .hints
        .as_ref()
        .and_then(|grant| grant.hints(&spec));
    conductor.max_steps = kaos_agent::conductor::steps_for(60, assignment.message.len());
    conductor.turn_budget = Some(kaos_agent::conductor::node_budget(
        timeout_s,
        conductor.max_steps,
    ));
    conductor.turn_tokens = spec
        .kind
        .bills_tokens()
        .then(kaos_agent::conductor::node_token_budget)
        .flatten();
    let trace = assignment
        .root
        .join("headless")
        .join(format!("{}.trace", assignment.id));
    crate::atomic_write(&trace, "")?;
    let mut on_step = |step: &kaos_agent::conductor::Step| {
        let _ = crate::append_line(
            &trace,
            &format!("{}\n{}", step.tool.describe(), step.observation),
        );
    };
    #[cfg(feature = "api")]
    let session = {
        conductor.context_bytes = Some(spec.agent_context_bytes());
        conductor.run_agent(
            &assignment.user(),
            &spec,
            None,
            timeout_s,
            |_| {},
            |_, _| {},
            |_| {},
            &mut on_step,
        )
    };
    #[cfg(not(feature = "api"))]
    let session = conductor.run(
        &assignment.user(),
        &kaos_agent::conductor::ProviderChat {
            spec,
            timeout_s,
            sampling: None,
        },
        &mut on_step,
    );
    if let Some(error) = session.error {
        return Err(error);
    }
    if !session.finished {
        return Err(format!("turn incomplete: {}", session.final_message));
    }
    Ok(session.final_message)
}

/// Take a charge that already landed — the fact is in the chronicle — and
/// carry out the rest of the rite: ask the being's model, and record what
/// came back.
///
/// The caller has already decided this charge is this host's to take; see
/// [`take`]. A being that cannot be resolved is recorded once as a failure
/// and dropped, never retried forever by every pass that sees it.
pub fn dispatch(
    cosmos: &Cosmos,
    universe: &Universe,
    god_id: &str,
    being_id: &str,
    message: &str,
) -> Dispatch {
    let chronicle = Chronicle::open(universe);
    let god_name = cosmos
        .gods
        .iter()
        .find(|god| god.id == god_id)
        .map(|god| god.name.clone())
        .unwrap_or_else(|| god_id.to_string());
    let bare = Dispatch {
        god: god_name,
        being: being_id.to_string(),
        model: String::new(),
        message: message.to_string(),
        answer: Err("the being could not be resolved".into()),
    };
    let Some(mut assignment) = assignment(cosmos, god_id, being_id, message) else {
        remember(&chronicle, universe, &bare, "dispatched", "no such being");
        return bare;
    };
    // Workers work the puzzle; the God itself delegates it, as it does in the
    // workspace, so only a worker is handed the universe's hint shots.
    if assignment.id != 0 {
        assignment.hints = crate::hints::binding(universe, god_id);
    }
    let dispatched = Dispatch {
        model: assignment.model.clone(),
        ..bare
    };
    remember(
        &chronicle,
        universe,
        &dispatched,
        "dispatched",
        "asked the model",
    );
    let perform = || {
        if assignment.role == "program" {
            crate::theurgy::perform_being(
                cosmos,
                universe,
                god_id,
                &assignment.being_name,
                &assignment.task,
                &assignment.message,
                &assignment.model,
            )
            .map(|(answer, _)| answer)
        } else {
            match consult(&assignment.model, &assignment) {
                // The being was attuned to a mind this machine cannot reach:
                // a model name that does not exist, a provider with no key.
                // Nothing ran, so the charge is answered on the machine's
                // mind instead of failing the being before it began — which
                // is how whole courts stopped, one unreachable model at a
                // time. The chronicle says which mind answered.
                Err(error) if unreachable_mind(&error) => {
                    let fallback = kaos_agent::provider::global_model();
                    if fallback.trim().is_empty() || fallback == assignment.model {
                        return Err(error);
                    }
                    remember(
                        &chronicle,
                        universe,
                        &dispatched,
                        "rerouted",
                        &format!("{} is unreachable ({}); answering on {fallback}", assignment.model, error.trim()),
                    );
                    consult(&fallback, &assignment)
                }
                other => other,
            }
        }
    };
    let answer = match universe.root.parent() {
        Some(registry) => kaos_agent::inference::in_scope(registry, perform),
        None => perform(),
    };
    if let Ok(text) = &answer {
        // The chronicle fact keeps only a head — a fact is one line a person
        // greps, not a transcript. The whole answer goes beside the God it
        // worked in, one file per dispatch, so a charge that asks for a rite
        // or a plan keeps its full text where the next turn can find it.
        let dir = universe.answers_dir();
        let _ = std::fs::create_dir_all(&dir);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or_default();
        let _ = std::fs::write(
            dir.join(format!("{}-{stamp}.answer", being_id.replace('/', "-"))),
            format!(
                "god: {}\nbeing: {}\nmodel: {}\ncharge: {}\n\n{}",
                dispatched.god, being_id, assignment.model, message, text
            ),
        );
    }
    remember(
        &chronicle,
        universe,
        &dispatched,
        match &answer {
            Ok(_) => "answered",
            Err(_) => "failed",
        },
        match &answer {
            Ok(text) => text,
            Err(error) => error,
        },
    );
    Dispatch {
        answer,
        ..dispatched
    }
}

/// Write one fact about a dispatch. The subject is the being, the object its
/// God, the verb says which half of the rite happened, and the mind —
/// provenance for the answer — rides in the text.
fn remember(
    chronicle: &Chronicle,
    universe: &Universe,
    dispatch: &Dispatch,
    verb: &str,
    outcome: &str,
) {
    let mut text = format!("via {} · {}", dispatch.model, outcome.trim());
    if text.chars().count() > EXCERPT_CHARS {
        text = text.chars().take(EXCERPT_CHARS).collect();
    }
    let fact = Fact::new(&universe.id, &dispatch.being, verb, &dispatch.god, &text);
    let _ = chronicle.remember(&fact);
}

/// Whether a `running` label names a turn actually in flight, using the
/// same rule `workspace::resume` trusts: the label is live only when its
/// `runtime_pid` parses and a process with that pid is alive. A label
/// without a pid — what a crash mid-turn leaves forever — is a stale
/// corpse, not a turn.
fn runtime_pid_alive(agent: &serde_json::Value) -> bool {
    agent["runtime_pid"]
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok())
        .is_some_and(kaos_core::processes::pid_alive)
}

/// Whether the last headless turn left no evidence of an executed tool.
///
/// The trace is cleared before every dispatch, so an empty trace is the one
/// durable fact that lets a recovery replay a turn without risking a second
/// write. Missing evidence is deliberately not treated as empty evidence.
fn turn_left_no_actions(root: &std::path::Path, id: u64) -> bool {
    std::fs::read_to_string(root.join("headless").join(format!("{id}.trace")))
        .is_ok_and(|trace| trace.trim().is_empty())
}

/// A failed model turn can be replayed when its answer was recorded as a
/// failure and no tool action ran. A failure after an observed tool action is
/// left for a person or manager: repeating an uncertain write is not
/// automatic recovery.
fn replayable_turn(root: &std::path::Path, id: u64, prompt: &str, stale: bool) -> bool {
    if !turn_left_no_actions(root, id) {
        return false;
    }
    let Ok(text) = std::fs::read_to_string(root.join("sessions").join(format!("{id}.session")))
    else {
        return stale;
    };
    let Ok(session) = kaos_core::sessions::Session::decode(&text) else {
        return stale;
    };
    let Some(last_user) = session
        .turns
        .iter()
        .rposition(|turn| turn.role == kaos_core::sessions::Role::User)
    else {
        return stale;
    };
    if session.turns[last_user].text != prompt {
        // No record of this charge exists yet. A stale process may have died
        // before it could append the user turn, so the empty trace is still
        // safe to replay. A failed state, however, needs a matching durable
        // failure rather than a guess.
        return stale;
    }
    match session.turns.get(last_user + 1) {
        Some(turn) if turn.role == kaos_core::sessions::Role::Model => {
            turn.text.starts_with("Turn failed:")
        }
        _ => stale,
    }
}

fn failed_turn_is_replayable(root: &std::path::Path, id: u64, prompt: &str) -> bool {
    replayable_turn(root, id, prompt, false)
}

/// True when a queued charge may not start: a turn actually running (a
/// `running` label with a live pid), or a confirmation waiting on its
/// person. A stale `running` label does not count.
fn blocking_status(agent: &serde_json::Value) -> bool {
    match agent["status"].as_str() {
        Some("awaiting confirmation") => true,
        Some("running") => runtime_pid_alive(agent),
        _ => false,
    }
}

/// The charges in one store that this host should take: beings with work
/// queued and no turn running, in Gods no window holds open.
///
/// A God a window has open is that window's to drive — the snapshot cannot
/// see its queues move while it runs, and dispatching under a live editor
/// would double turns. A being mid-turn is left alone for the same reason:
/// its queued work is its next turn's. `dispatch_enabled` off in the
/// workspace means the person holding that God asked for no automatic
/// dispatch, and that ask outranks any host.
/// How many model turns one pass may spend on any one God. The pass is fair
/// among a God's beings (round-robin) and concurrent across Gods — the
/// width of a pass is the number of Gods holding work, not one turn at a
/// time — but a single God never spends more than this per pass, which is
/// what keeps a host that shares a machine with everything else from
/// spending an hour of model time in one tick.
pub const MAX_CALLS_PER_PASS: usize = 4;

/// One line in the dispatch log: the pass record a diagnosis reads first.
/// Every take, every skip and why, every answer and failure is written
/// where `<god store>/.universe/dispatch.log` holds it — because a
/// dispatcher that said nothing about its decisions could only be
/// understood by archaeology.
fn note(log: &std::path::Path, text: &str) {
    // One log entry is one line. Turn results and session tails carry
    // embedded newlines, and a multi-piece `format!` in `append_line` makes
    // several write syscalls — concurrent god passes then interleave mid-line
    // (observed live: two "pass begins" entries fused on one line) and later
    // reads see two entries as one. Flatten before writing, as the chronicle's
    // `clean()` does for its own one-line-per-fact store.
    let flat: String = text
        .replace(['\n', '\r', '\t'], " ")
        .chars()
        .take(2000)
        .collect();
    let _ = crate::append_line(log, &format!("{} {flat}", crate::stamp()));
}

/// Take and run the charges a store is waiting on: up to
/// [`MAX_CALLS_PER_PASS`] queued turns per God, Gods in parallel, each turn
/// against the mind its being is attuned to and written into that being's
/// universe's chronicle.
///
/// The queue is the workspace's own field, so the head is removed there
/// before the model is asked — a dispatch that ran while the file still
/// named the work could be taken twice by a second host.
///
/// `within` is the universe whose beat this is: only Gods living there are
/// worked. A host is scoped — `kaos pleroma run --in pleroma` is a promise
/// that the other universes are left alone — and a dispatcher that read the
/// whole store broke that promise in the most expensive way there is, by
/// spending model turns on somebody else's God. An empty `within` works every
/// universe, which is what a caller that is not a universe's tick wants.
pub fn pass(registry: &Registry, store: &std::path::Path, within: &str) -> Vec<Dispatch> {
    pass_with(registry, store, within, dispatch)
}

fn pass_with(
    registry: &Registry,
    store: &std::path::Path,
    within: &str,
    run: impl Fn(&Cosmos, &Universe, &str, &str, &str) -> Dispatch + Sync,
) -> Vec<Dispatch> {
    let log = crate::universe_dir_in(store).join("dispatch.log");
    note(&log, &format!("pass begins (within {within:?})"));
    sweep_corpses(store, registry, within, &log);

    // Round-robin over Gods: each God holding work runs its turns before any
    // other God's second pass over it, so a being charged a hundred times
    // cannot starve a being charged once. The Gods themselves run
    // concurrently — model calls wait on the network, not the CPU, and one
    // God's long turn no longer holds the whole budget hostage while the
    // other cores idle. Every turn is claimed, run and finished under its
    // God's writer lock — the same exclusion a visual window's turn holds —
    // so a God's turns stay serial and an editor still cannot race a
    // dispatch.
    let ownership = crate::multiverse::Catalog::around(&registry.root).ok();
    let cosmos = Cosmos::read_in(store, registry);
    let mut gods: Vec<String> = cosmos
        .gods
        .iter()
        .filter(|god| {
            !god.open
                && (within.is_empty() || god.universe == within)
                && ownership
                    .as_ref()
                    .is_none_or(|(catalog, selected)| catalog.home_of(&god.id).id == selected.id)
        })
        .map(|god| god.id.clone())
        .collect();
    gods.sort();
    gods.dedup();
    if gods.is_empty() {
        note(&log, "pass ends: nothing in scope");
        return Vec::new();
    }

    let run = &run;
    let listening = Listening::new(gods.len() + 1, crate::host::wake_path(store));
    let results = std::sync::Mutex::new(Vec::new());
    let serve = |god_id: &String| {
        let mut idle = false;
        let mut dropped = 0usize;
        let mut runs: Vec<Dispatch> = Vec::new();
        // The order this God's beings were last served in, oldest first,
        // carried across passes. The pick is the owing being served least
        // recently (never served counts as oldest). Two earlier shapes
        // starved real queues: a fresh set per pass re-took the snapshot's
        // first beings every pass, and a carried *set* filled up once every
        // being had been served — after that the pick fell back to the
        // snapshot's first owed being, the manager, whose queue never
        // empties (links, letters and reports keep landing in it), and the
        // workers' charges sat queued for hours.
        let served_file = log
            .parent()
            .map(|dir| dir.join(format!("dispatch-served-{god_id}.json")));
        let mut served: Vec<String> = served_file
            .as_deref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
            .unwrap_or_default();
        // A being whose charge was requeued for a transient failure
        // rests until the next pass: retrying inside the same pass
        // would spend the whole budget on one failing wire.
        let mut resting: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        while runs.len() < MAX_CALLS_PER_PASS {
            // Letters a window's `god.message` left here, delivered now that
            // no window holds this God, so they are turns rather than files.
            if god_root_of(store, god_id).join("mail").join("inbox").is_dir()
                || god_root_of(store, god_id).join("universe").join("inbox").is_dir()
            {
                if let Ok(_lock) = crate::workspace::Lock::acquire(&god_root_of(store, god_id)) {
                    let delivered = crate::mail::drain_closed(&god_root_of(store, god_id));
                    if delivered > 0 {
                        note(&log, &format!("mail {god_id}: {delivered} letter(s) delivered"));
                    }
                    let (applied, failed) = apply_waiting_rites(&god_root_of(store, god_id));
                    if applied > 0 || !failed.is_empty() {
                        note(
                            &log,
                            &format!(
                                "rites {god_id}: {applied} applied{}",
                                failed
                                    .iter()
                                    .map(|error| format!("; dropped: {error}"))
                                    .collect::<String>()
                            ),
                        );
                    }
                }
            }
            let cosmos = Cosmos::read_in(store, registry);
            let Some(god) = cosmos.gods.iter().find(|god| &god.id == god_id) else {
                break;
            };
            // Fair pick among this God's owing beings: the one served least
            // recently — a round-robin over every owing being, not the two
            // longest queues and not whoever sits first in the snapshot.
            let owed: Vec<String> = take(&cosmos)
                .into_iter()
                .filter(|(god, _, _)| god == god_id)
                .map(|(_, being, _)| being)
                .filter(|being| !resting.contains(being))
                .collect();
            let Some(being_id) = owed
                .iter()
                .min_by_key(|being| served.iter().position(|done| done == *being))
                .cloned()
            else {
                if listening.wait(&mut idle) {
                    continue;
                }
                break;
            };
            listening.working(&mut idle);
            let Some(message) = queue_head(&god.root, &being_id) else {
                break;
            };
            let Ok(_lock) = crate::workspace::Lock::acquire(&god.root) else {
                note(&log, &format!("skip {god_id}: god is held open"));
                break;
            };
            let just_dropped = decayed(&god.root, &being_id, &message);
            dropped += just_dropped;
            if just_dropped > 0 {
                drop(_lock);
                continue;
            }
            if !consume_queue_head(&god.root, &being_id, &message) {
                note(
                    &log,
                    &format!("skip {god_id}/{being_id}: queue moved under the pass"),
                );
                drop(_lock);
                continue;
            }
            note(
                &log,
                &format!(
                    "take {god_id}/{being_id}: {}",
                    message.chars().take(100).collect::<String>()
                ),
            );
            let universe = registry
                .resolve(&god.universe)
                .unwrap_or_else(|_| registry.active());
            let result = run(&cosmos, &universe, god_id, &being_id, &message);
            let finished = if result.answer.is_ok() {
                "answered"
            } else {
                "failed"
            };
            note(
                &log,
                &format!(
                    "{finished} {god_id}/{being_id}: {}",
                    match &result.answer {
                        Ok(text) => text.chars().take(100).collect::<String>(),
                        Err(error) => error.chars().take(100).collect(),
                    }
                ),
            );
            // A transiently rested being is not served — it is waiting
            // to be served again, so it must not carry into the next
            // pass's rotation seed.
            if !(result.answer.is_err() && transient(result.answer.as_ref().unwrap_err())) {
                served.retain(|done| done != &being_id);
                served.push(being_id.clone());
            }
            let completion = complete_turn(
                &god.root,
                &crate::universe_dir_in(store),
                &god.id,
                &god.name,
                &god.universe,
                &being_id,
                &message,
                &result.answer,
            );
            match completion {
                Err(error) => runs.push(Dispatch {
                    answer: Err(error),
                    ..result
                }),
                Ok(woken_parent) => {
                    // A completion wakes its manager for the NEXT pass.
                    // Running that synthesis immediately would let every
                    // worker consume two of this pass's bounded slots and
                    // starve unrelated queues behind it.
                    if let Some(parent) = woken_parent {
                        resting.insert(parent);
                        crate::host::wake(store);
                    }
                    if let Err(error) = &result.answer {
                        if transient(error) {
                            resting.insert(being_id.clone());
                            note(
                                &log,
                                &format!(
                                    "requeue {god_id}/{being_id}: transient failure, \
                                     one attempt per pass"
                                ),
                            );
                        }
                    }
                    runs.push(result);
                }
            }
        }
        if !served.is_empty() {
            if let Some(path) = &served_file {
                if let Err(error) =
                    std::fs::write(path, serde_json::to_string(&served).unwrap())
                {
                    note(&log, &format!("served-set write failed: {error}"));
                }
            }
        } else if let Some(path) = &served_file {
            let _ = std::fs::remove_file(path);
        }
        if dropped > 0 {
            note(
                &log,
                &format!("decay dropped {dropped} duplicate charge(s) in {god_id}"),
            );
        }
        listening.leave(idle);
        results.lock().unwrap_or_else(std::sync::PoisonError::into_inner).extend(runs);
    };
    // One thread per God rather than a pool: a God listening for work sleeps,
    // and a sleeper on a pool thread would keep an unstarted God from running.
    std::thread::scope(|threads| {
        for god_id in &gods {
            threads.spawn(|| serve(god_id));
        }
        // A God founded while this pass runs gets its own thread here instead
        // of waiting for every other God's turns to end.
        let mut started: std::collections::BTreeSet<String> = gods.iter().cloned().collect();
        let mut idle = true;
        listening.wait_start(&mut idle);
        while listening.wait(&mut idle) {
            let cosmos = Cosmos::read_in(store, registry);
            let owing: std::collections::BTreeSet<String> =
                take(&cosmos).into_iter().map(|(god, _, _)| god).collect();
            for god in &cosmos.gods {
                let fresh = !god.open
                    && owing.contains(&god.id)
                    && (within.is_empty() || god.universe == within)
                    && ownership.as_ref().is_none_or(|(catalog, selected)| {
                        catalog.home_of(&god.id).id == selected.id
                    })
                    && started.insert(god.id.clone());
                if fresh {
                    note(&log, &format!("joins pass: {}", god.id));
                    listening.arrive();
                    let god_id = god.id.clone();
                    let serve = &serve;
                    threads.spawn(move || serve(&god_id));
                }
            }
        }
        listening.leave(idle);
    });
    let results = results.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
    note(&log, &format!("pass ends: {} turn(s) run", results.len()));
    results
}

fn god_root_of(store: &std::path::Path, god: &str) -> std::path::PathBuf {
    store.join(god)
}

/// Apply the rites waiting in a God's own inbox, between its turns.
///
/// A rite for a God whose lock is held goes to that inbox, and only a window
/// used to drain it. A host running the God's beings holds the same lock, so
/// rites accepted while one of its turns ran waited for a window that never
/// came (observed: a Power's brief to its worker sat there for a whole run).
/// The caller holds the God's lock. What only a window can perform is put
/// back, in order; a rite that fails is dropped with its reason, as the host
/// drops a rite for a God that no longer exists, rather than retried forever.
/// Answers how many applied and why any failed.
fn apply_waiting_rites(god_root: &std::path::Path) -> (usize, Vec<String>) {
    let inbox = god_root.join("universe").join("inbox");
    if !inbox.is_dir() {
        return (0, Vec::new());
    }
    let mut applied = 0;
    let mut failed = Vec::new();
    let mut left = Vec::new();
    for rite in crate::delivery::collect(&inbox) {
        match crate::host::write_through(god_root, &rite) {
            Some(Ok(_)) => applied += 1,
            Some(Err(error)) => failed.push(format!("{} — {error}", rite.describe())),
            None => left.push(rite),
        }
    }
    if !left.is_empty() {
        let _ = crate::delivery::post(&inbox, &left);
    }
    (applied, failed)
}

/// How often a listener checks the wake signal, and the longest it goes
/// without re-reading its queues when no signal comes.
const LISTEN_TICK: std::time::Duration = std::time::Duration::from_millis(250);
const LISTEN_AT_MOST: std::time::Duration = std::time::Duration::from_secs(30);

/// Who in a pass is still working, so an idle God knows whether to wait.
///
/// A pass used to give each God its turns and end when the slowest finished.
/// A God with nothing queued at the start left at once, so a rite charging it
/// a minute later waited for every other God's turns: observed as an 85
/// minute pass during which newly accepted charges sat untouched. Now an idle
/// God listens while anyone else in the pass still works, and the pass ends
/// when everyone is idle at once. Nothing is spent while listening; turns
/// still obey [`MAX_CALLS_PER_PASS`]. A listener re-reads its queues when
/// [`crate::host::wake`] fires (every apply does) rather than on a timer, so
/// many idle Gods cost a stat each, not a Cosmos read each.
struct Listening {
    alive: std::sync::atomic::AtomicUsize,
    idle: std::sync::atomic::AtomicUsize,
    wake: std::path::PathBuf,
}

impl Listening {
    fn new(alive: usize, wake: std::path::PathBuf) -> Self {
        Self {
            alive: std::sync::atomic::AtomicUsize::new(alive),
            idle: std::sync::atomic::AtomicUsize::new(0),
            wake,
        }
    }

    fn busy(&self) -> usize {
        use std::sync::atomic::Ordering::SeqCst;
        self.alive.load(SeqCst).saturating_sub(self.idle.load(SeqCst))
    }

    /// Mark the caller idle; answer whether to keep listening, after a sleep.
    fn wait(&self, idle: &mut bool) -> bool {
        if !*idle {
            *idle = true;
            self.idle.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        let seen = std::fs::read_to_string(&self.wake).unwrap_or_default();
        let began = std::time::Instant::now();
        while began.elapsed() < LISTEN_AT_MOST {
            // The signal first: the last worker can finish in the same tick
            // that charged this God, and leaving on "nobody busy" before
            // reading it would drop that charge until the next pass.
            if std::fs::read_to_string(&self.wake).unwrap_or_default() != seen {
                return true;
            }
            if self.busy() == 0 {
                return false;
            }
            std::thread::sleep(LISTEN_TICK);
        }
        true
    }

    /// The watcher starts idle: it is listening, never working.
    fn wait_start(&self, idle: &mut bool) {
        if *idle {
            self.idle.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    fn working(&self, idle: &mut bool) {
        if std::mem::take(idle) {
            self.idle.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    fn arrive(&self) {
        self.alive.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    fn leave(&self, idle: bool) {
        if idle {
            self.idle.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        }
        self.alive.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// The stale `"running"` labels in every closed God of the store are
/// rewritten to `failed` — recovery by reconciliation instead of
/// archaeology: the same class of crash that wedged two gods' queues for a
/// day should clean itself up at the next startup sweep, not wait for a
/// person to notice.
pub fn sweep_corpses(
    store: &std::path::Path,
    registry: &Registry,
    within: &str,
    log: &std::path::Path,
) {
    let cosmos = Cosmos::read_in(store, registry);
    for god in &cosmos.gods {
        // A scoped host tends its own universes only: sweeping a neighbour's
        // gods would both break the scope promise and race the host that
        // does own them.
        if god.open || (!within.is_empty() && god.universe != within) {
            continue;
        }
        // Reconciliation edits the same file a visual workspace edits. The
        // lock makes a just-opened window win over this pass rather than
        // letting a stale snapshot race and overwrite its newer state.
        let Ok(_lock) = crate::workspace::Lock::acquire(&god.root) else {
            continue;
        };
        let path = god.root.join("workspace.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(mut state) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let agents = match state["agents"].as_array_mut() {
            Some(agents) => agents,
            None => continue,
        };
        let mut fixed = 0usize;
        let mut recovered = 0usize;
        let mut changed = false;
        for agent in agents {
            let stale = agent["status"].as_str() == Some("running") && !runtime_pid_alive(agent);
            if stale {
                agent["status"] = "failed".into();
                agent["runtime_pid"] = serde_json::Value::Null;
                fixed += 1;
                changed = true;
            }

            let failed = agent["status"].as_str() == Some("failed");
            let paused =
                agent["paused"].as_bool() == Some(true) || agent["held"].as_bool() == Some(true);
            let prompt = agent["last_prompt"]
                .as_str()
                .filter(|prompt| !prompt.trim().is_empty())
                .map(str::to_string);
            let replayable =
                if let (Some(id), Some(prompt)) = (agent["id"].as_u64(), prompt.as_deref()) {
                    if stale {
                        // A dead process with no recorded answer is replayable
                        // only when the empty trace proves it performed no tool.
                        replayable_turn(&god.root, id, prompt, true)
                    } else {
                        // A protocol failure is replayable only when the latest
                        // durable turn names this exact prompt and failed before
                        // any tool action ran.
                        failed_turn_is_replayable(&god.root, id, prompt)
                    }
                } else {
                    false
                };
            let retries = agent["dispatch_retries"].as_u64().unwrap_or(0);
            let already_queued = prompt.as_deref().is_some_and(|prompt| {
                agent["queue"]
                    .as_array()
                    .and_then(|queue| queue.first())
                    .and_then(|entry| entry.as_str())
                    == Some(prompt)
            });
            if (stale || failed)
                && !paused
                && replayable
                && retries < MAX_DISPATCH_RETRIES
                && prompt.is_some()
            {
                if !already_queued {
                    let queue = agent
                        .get_mut("queue")
                        .and_then(|queue| queue.as_array_mut());
                    if let Some(queue) = queue {
                        queue.insert(0, json!(prompt.as_deref().unwrap_or_default()));
                    } else {
                        agent["queue"] = json!([prompt.as_deref().unwrap_or_default()]);
                    }
                    recovered += 1;
                }
                agent["status"] = "queued".into();
                agent["runtime_pid"] = serde_json::Value::Null;
                if !already_queued {
                    agent["dispatch_retries"] = json!(retries + 1);
                }
                changed = true;
            }
        }
        if changed && crate::atomic_write(&path, &state.to_string()).is_ok() {
            note(
                log,
                &format!(
                    "sweep {}: cleared {fixed} stale running label(s), requeued {recovered} safe failed turn(s)",
                    god.id
                ),
            );
        }
    }
}

/// Whether a charge has decayed, and how many of its duplicates decayed
/// with it: identical charges behind the head in the same queue, removed
/// now so no later pass answers them again for another turn's price.
/// Queues a day deep are mostly layered
/// "continue" notes, "manager done" tombstones and resumes of resumes —
/// repeats of what the head will already say — and each one would
/// otherwise buy a whole model turn. Adjacent duplicates only was too
/// narrow: the live case was 176 identical tombstones spaced apart by
/// other traffic, and every one of them was answered in full. The head
/// survives; duplicates within a short window are dropped with a line in
/// the log. Returns how many duplicates were dropped — `0` when nothing
/// decayed, so the caller's log line states real entries, not calls.
fn decayed(root: &std::path::Path, being: &str, message: &str) -> usize {
    let path = root.join("workspace.json");
    let Some(text) = std::fs::read_to_string(&path).ok() else {
        return 0;
    };
    let Ok(mut state) = serde_json::from_str::<serde_json::Value>(&text) else {
        return 0;
    };
    let Ok(id) = being.parse::<u64>() else {
        return 0;
    };
    let Some(agent) = state["agents"].as_array_mut().and_then(|agents| {
        agents
            .iter_mut()
            .find(|agent| agent["id"].as_u64() == Some(id))
    }) else {
        return 0;
    };
    let Some(queue) = agent.get_mut("queue").and_then(|q| q.as_array_mut()) else {
        return 0;
    };
    if queue.len() < 2 || queue.first().and_then(|h| h.as_str()) != Some(message) {
        return 0;
    }
    // A short window only: a duplicate far behind may be deliberate work
    // re-charged after the queue moved, and a whole-queue collapse would
    // eat it. A day-deep queue of layered tombstones has its repeats
    // packed within a few dozen entries of the head.
    let window = queue.len().min(1 + DUPLICATE_DECAY_WINDOW);
    let dropped = queue[1..window]
        .iter()
        .filter(|entry| entry.as_str() == Some(message))
        .count();
    if dropped == 0 {
        return 0;
    }
    let mut kept: Vec<serde_json::Value> = Vec::with_capacity(queue.len() - dropped);
    kept.push(queue.remove(0));
    for (index, entry) in queue.drain(..).enumerate() {
        if index < DUPLICATE_DECAY_WINDOW && entry.as_str() == Some(message) {
            continue;
        }
        kept.push(entry);
    }
    *queue = kept;
    if crate::atomic_write(&path, &state.to_string()).is_ok() {
        dropped
    } else {
        0
    }
}

/// How far behind the head a duplicate may sit and still decay with it —
/// deep enough for a day of layered tombstones, shallow enough to leave
/// deliberate re-charges alone.
const DUPLICATE_DECAY_WINDOW: usize = 24;

/// How many times one charge may be taken again after a recoverable failure
/// (a timeout, a rate limit, a connection drop, or a protocol stall) before
/// it is allowed to rest as `failed`. A flaky wire must not silently eat a
/// charge — but a permanently broken mind must not buy a failing turn every
/// pass forever.
pub const MAX_DISPATCH_RETRIES: u64 = 3;

/// Whether a turn failed because its mind cannot be reached at all — before
/// any model call or tool action — rather than in the work.
fn unreachable_mind(error: &str) -> bool {
    let lower = error.to_lowercase();
    [
        "api_key is not set",
        "model not found",
        "no such model",
        "unknown model",
        "is not a valid model",
        "http 404",
    ]
    .iter()
    .any(|mark| lower.contains(mark))
}

/// Whether a dispatch failure is the kind worth taking again: the wire, not
/// the work. An attunement to an offline mind, or a binary built without
/// the `api` feature, is a decision — not a hiccup — and is left where it
/// fell.
fn transient(error: &str) -> bool {
    let lower = error.to_lowercase();
    [
        "timed out",
        "timeout",
        "rate limit",
        "429",
        "502",
        "503",
        "504",
        "connection",
        "temporarily",
        "try again",
    ]
    .iter()
    .any(|mark| lower.contains(mark))
}

/// Persist the runtime outcome in the same conversation the visual host reads.
///
/// A turn that failed transiently — the wire dropped, the mind timed out —
/// puts its charge back at the head of the queue, up to
/// [`MAX_DISPATCH_RETRIES`] times, because the charge was already consumed
/// and a failure here would otherwise be a silent loss. A failure with no
/// safe automatic replay is recorded as `failed`; the next sweep may replay
/// only a failed turn whose trace proves that no tool action ran.
fn complete_turn(
    root: &std::path::Path,
    catalogue: &std::path::Path,
    god_id: &str,
    god_name: &str,
    universe: &str,
    being: &str,
    message: &str,
    answer: &Result<String, String>,
) -> Result<Option<String>, String> {
    let path = root.join("workspace.json");
    let mut state: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let id = being.parse::<u64>().map_err(|e| e.to_string())?;
    let cwd = state["cwd"].as_str().unwrap_or_default().to_string();
    let session_path = root.join("sessions").join(format!("{id}.session"));
    let (parent, role, name, status, settled, quiet_vigil, embedded, saved, model) = {
        let agent = state["agents"]
            .as_array_mut()
            .and_then(|agents| agents.iter_mut().find(|a| a["id"].as_u64() == Some(id)))
            .ok_or("being disappeared during its turn")?;
        let retries = agent["dispatch_retries"].as_u64().unwrap_or(0);
        let settled =
            !matches!(answer, Err(error) if transient(error) && retries < MAX_DISPATCH_RETRIES);
        match answer {
            Ok(_) => {
                agent["status"] = "done".into();
                agent["dispatch_retries"] = 0.into();
            }
            Err(error) if !settled => {
                agent["status"] = "idle".into();
                agent["dispatch_retries"] = json!(retries + 1);
                if !agent.get("queue").is_some_and(|queue| queue.is_array()) {
                    agent["queue"] = json!([]);
                }
                agent["queue"]
                    .as_array_mut()
                    .unwrap()
                    .insert(0, json!(message));
                let _ = error;
            }
            Err(_) => {
                agent["status"] = "failed".into();
                agent["dispatch_retries"] =
                    json!(retries.saturating_add(1).min(MAX_DISPATCH_RETRIES));
            }
        }
        agent["runtime_pid"] = serde_json::Value::Null;
        let quiet_vigil = agent["on_vigil"].as_bool() == Some(true)
            && answer.as_ref().is_ok_and(|text| crate::Vigil::quiet(text));
        agent["on_vigil"] = false.into();
        (
            agent["manager"].as_u64(),
            agent["role"].as_str().unwrap_or("worker").to_string(),
            agent["name"].as_str().unwrap_or(being).to_string(),
            agent["status"].as_str().unwrap_or("done").to_string(),
            settled,
            quiet_vigil,
            agent.get("session").is_some(),
            agent["session"]
                .as_str()
                .map(str::to_string)
                .or_else(|| std::fs::read_to_string(&session_path).ok()),
            agent["model"].as_str().unwrap_or("").to_string(),
        )
    };
    let mut session = saved
        .as_deref()
        .and_then(|s| kaos_core::sessions::Session::decode(s).ok())
        .unwrap_or_else(|| kaos_core::sessions::Session::new(&model, cwd));
    session.push(kaos_core::sessions::Role::User, message);
    session.push(
        kaos_core::sessions::Role::Model,
        match answer {
            Ok(text) => text.clone(),
            Err(error) => format!("Turn failed: {error}"),
        },
    );
    if let Some(turn) = session.turns.last_mut() {
        turn.trace = kaos_core::sessions::bounded_trace(
            &std::fs::read_to_string(root.join("headless").join(format!("{id}.trace")))
                .unwrap_or_default(),
        );
    }
    crate::atomic_write(&session_path, &session.encode())?;
    if embedded {
        let agent = state["agents"]
            .as_array_mut()
            .and_then(|agents| agents.iter_mut().find(|a| a["id"].as_u64() == Some(id)))
            .ok_or("being disappeared while saving its turn")?;
        agent["session"] = session.encode().into();
    }
    let outcome = match answer {
        Ok(text) => text.as_str(),
        Err(error) => error.as_str(),
    };
    let mut woken_parent = None;
    if settled && !quiet_vigil {
        if let Some(parent) = parent {
            let report = format!(
                "REPORT FROM {role} {id} ({name}) · {status}\n\n{outcome}\n\nReview this evidence, coordinate any remaining work, and report upward."
            );
            let manager = state["agents"]
                .as_array_mut()
                .and_then(|agents| {
                    agents
                        .iter_mut()
                        .find(|agent| agent["id"].as_u64() == Some(parent))
                })
                .ok_or("the reporting being's manager disappeared")?;
            if !manager["queue"].is_array() {
                manager["queue"] = json!([]);
            }
            let queue = manager["queue"].as_array_mut().unwrap();
            if queue
                .last()
                .and_then(|message| message.as_str())
                .is_some_and(|message| message.starts_with("REPORT FROM "))
            {
                let previous = queue
                    .last()
                    .and_then(|message| message.as_str())
                    .unwrap()
                    .to_owned();
                *queue.last_mut().unwrap() = json!(format!("{previous}\n\n---\n\n{report}"));
            } else {
                queue.push(json!(report));
            }
            if !matches!(
                manager["status"].as_str(),
                Some("running" | "paused" | "stopped")
            ) {
                manager["status"] = "queued".into();
            }
            woken_parent = Some(parent.to_string());
        }
    }
    crate::atomic_write(&path, &state.to_string())?;
    let kind = crate::upward::completion_kind(&status, outcome);
    // A Pleroma with a steward hears its Archons through it: the report goes
    // to the steward's Power as mail. Only the steward's own reports, and any
    // the steward could not be sent, rise to Abraxas.
    let to_steward = settled
        && !quiet_vigil
        && parent.is_none()
        && crate::steward::route_report(catalogue, god_id, god_name, kind, outcome)
            .unwrap_or(false);
    if settled && !quiet_vigil && parent.is_none() && !to_steward {
        let catalog = crate::Catalog::open_in(catalogue)?;
        let multiverse = catalog.home_of(god_id);
        crate::upward::post(
            catalogue,
            god_id,
            god_name,
            &multiverse.id,
            universe,
            kind,
            outcome,
        )?;
    }
    Ok(woken_parent)
}

/// The head of a being's queue in its God's workspace, or `None` when there
/// is none. The snapshot counted the queue; this is where its text lives.
fn queue_head(root: &std::path::Path, being: &str) -> Option<String> {
    let path = root.join("workspace.json");
    let state: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).ok()?).ok()?;
    let id = being.parse::<u64>().ok()?;
    state["agents"]
        .as_array()?
        .iter()
        .find(|agent| agent["id"].as_u64() == Some(id))?
        .get("queue")?
        .as_array()?
        .first()?
        .as_str()
        .map(str::to_string)
}

/// Remove the head of a being's queue in its God's workspace, when it is
/// still `message`. False when the queue moved under the reader — the
/// workspace was written while the pass was deciding — in which case the
/// charge is left for the next snapshot to see whole.
fn consume_queue_head(root: &std::path::Path, being: &str, message: &str) -> bool {
    let path = root.join("workspace.json");
    let Some(text) = std::fs::read_to_string(&path).ok() else {
        return false;
    };
    let Ok(mut state) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    let Ok(id) = being.parse::<u64>() else {
        return false;
    };
    if state["dispatch_enabled"].as_bool() == Some(false)
        || crate::workspace::background_turn_pending(root, id)
    {
        return false;
    }
    let mut ancestor = Some(id);
    let mut seen = std::collections::BTreeSet::new();
    while let Some(current) = ancestor {
        if !seen.insert(current) {
            return false;
        }
        let Some(agent) = state["agents"]
            .as_array()
            .and_then(|agents| agents.iter().find(|a| a["id"].as_u64() == Some(current)))
        else {
            return false;
        };
        if agent["held"].as_bool() == Some(true)
            || agent["paused"].as_bool() == Some(true)
            || current == id && blocking_status(agent)
        {
            return false;
        }
        ancestor = agent["manager"].as_u64();
    }
    let Some(agent) = state["agents"].as_array_mut().and_then(|agents| {
        agents
            .iter_mut()
            .find(|agent| agent["id"].as_u64() == Some(id))
    }) else {
        return false;
    };
    let Some(queue) = agent
        .get_mut("queue")
        .and_then(|queue| queue.as_array_mut())
    else {
        return false;
    };
    if queue.first().and_then(|head| head.as_str()) != Some(message) {
        return false;
    }
    queue.remove(0);
    agent["last_prompt"] = message.into();
    agent["status"] = "running".into();
    agent["runtime_pid"] = std::process::id().into();
    crate::atomic_write(&path, &state.to_string()).is_ok()
}

/// The charges in one store that this host should take: beings with work
/// queued and no turn running, in Gods no window holds open.
///
/// A God a window has open is that window's to drive — the snapshot cannot
/// see its queues move while it runs, and dispatching under a live editor
/// would double turns. A being mid-turn is left alone for the same reason:
/// its queued work is its next turn's. `dispatch_enabled` off in the
/// workspace means the person holding that God asked for no automatic
/// dispatch, and that ask outranks any host.
///
/// A `running` label is only trusted when it carries a live `runtime_pid`
/// — the same rule `workspace::resume` trusts — so a crash mid-turn, which
/// leaves a `running` label and a null pid behind, cannot stop a being's
/// queue forever.
pub fn take(cosmos: &Cosmos) -> Vec<(String, String, String)> {
    let mut taken = Vec::new();
    for god in &cosmos.gods {
        if god.open {
            continue;
        }
        let enabled = std::fs::read_to_string(god.root.join("workspace.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|state| state["dispatch_enabled"].as_bool())
            .unwrap_or(true);
        if !enabled {
            continue;
        }
        // Live running labels are read from the workspace itself, since the
        // pid a snapshot's Being carries is its God's own runtime, not this
        // process's.
        let live = std::fs::read_to_string(god.root.join("workspace.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .map(|state| {
                state["agents"]
                    .as_array()
                    .map(|agents| {
                        agents
                            .iter()
                            .filter(|agent| blocking_status(agent))
                            .filter_map(|agent| agent["id"].as_u64())
                            .collect::<std::collections::BTreeSet<u64>>()
                    })
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        for being in &god.beings {
            // Mid-turn is a turn in flight, not the word "running": a label
            // with no live pid behind it is a corpse and must not block the
            // queue. `busy` also covers a non-empty queue, which is exactly
            // the work being looked for.
            let mid_turn = live.contains(&being.id);
            let mut ancestor = Some(being.id);
            let mut seen = std::collections::BTreeSet::new();
            let mut held = false;
            while let Some(id) = ancestor {
                if !seen.insert(id) {
                    held = true;
                    break;
                }
                let Some(parent) = god.beings.iter().find(|candidate| candidate.id == id) else {
                    held = true;
                    break;
                };
                if parent.paused || parent.held {
                    held = true;
                    break;
                }
                ancestor = parent.manager;
            }
            if being.queued > 0
                && !mid_turn
                && !held
                && !crate::workspace::background_turn_pending(&god.root, being.id)
            {
                taken.push((god.id.clone(), being.id.to_string(), god.universe.clone()));
            }
        }
    }
    taken
}

#[cfg(test)]
mod tests {
    #[test]
    fn headless_answers_rise_through_manager_then_abraxas() {
        let base = std::env::temp_dir().join(format!("kaos-headless-upward-{}", crate::stamp()));
        let root = base.join("god").join("a1b2");
        let catalogue = base.join("god").join(".universe");
        std::fs::create_dir_all(root.join("sessions")).unwrap();
        std::fs::create_dir_all(root.join("headless")).unwrap();
        crate::atomic_write(
            &root.join("workspace.json"),
            &json!({
                "cwd":base,
                "agents":[
                    {"id":0,"name":"Ledger","role":"manager","manager":null,"status":"idle","queue":[],"model":"sim"},
                    {"id":1,"name":"Scribe","role":"worker","manager":0,"status":"running","queue":[],"model":"sim"}
                ]
            })
            .to_string(),
        )
        .unwrap();

        complete_turn(
            &root,
            &catalogue,
            "a1b2",
            "Ledger",
            "origin",
            "1",
            "Check release",
            &Ok("17 checks passed".into()),
        )
        .unwrap();
        let state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("workspace.json")).unwrap())
                .unwrap();
        let manager = state["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|agent| agent["id"] == 0)
            .unwrap();
        assert!(manager["queue"][0]
            .as_str()
            .unwrap()
            .contains("17 checks passed"));
        assert!(crate::upward::drain(&catalogue).is_empty());

        complete_turn(
            &root,
            &catalogue,
            "a1b2",
            "Ledger",
            "origin",
            "0",
            "Synthesize",
            &Ok("Release is ready. Proceed?".into()),
        )
        .unwrap();
        let message = crate::upward::drain(&catalogue)
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        assert_eq!(message.kind, "question");
        assert_eq!(message.from_god, "a1b2");
        assert!(message.text.contains("Proceed?"));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn delivery_retrieves_old_evidence_using_the_charge() {
        use kaos_core::sessions::{Role, Session, Store};
        let root = std::env::temp_dir().join(format!("kaos-delivery-symbols-{}", crate::stamp()));
        let mut session = Session::new("test", ".");
        session.id = "7".into();
        for i in 0..200 {
            session.push(
                Role::User,
                format!("Unrelated inventory {i}: {}", "log sample ".repeat(80)),
            );
        }
        session.turns[30].text = format!(
            "{}\nThe restoration owner is Lucia Costa.\n{}",
            "trace ".repeat(1800),
            "other trace ".repeat(1800)
        );
        Store::new(root.join("sessions")).save(&session).unwrap();
        let assignment = super::Assignment {
            task: String::new(),
            role: String::new(),
            message: "Who is the restoration owner?".into(),
            model: "simulated".into(),
            being_name: "test".into(),
            god_name: "test".into(),
            cwd: root.clone(),
            root: root.clone(),
            id: 7,
            hints: None,
            team: Vec::new(),
            peers: Vec::new(),
            pleroma: None,
        };
        let prompt = assignment.user();
        assert!(prompt.contains("Lucia Costa"), "{prompt}");
        assert!(prompt.contains("SYMBOLS"));
        assert!(prompt.ends_with("Answer the charge."));
        assert_eq!(
            Store::new(root.join("sessions"))
                .load("7")
                .unwrap()
                .turns
                .len(),
            200
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    use super::*;
    use crate::cosmos::God;
    use crate::universes::Registry;
    use serde_json::json;

    #[test]
    fn accepted_resume_runs_tools_without_a_window_and_saves_the_turn() {
        use crate::delivery::Host;
        use kaos_agent::conductor::{Conductor, ScriptedChat};
        let root = std::env::temp_dir().join(format!("kaos-headless-resume-{}", crate::stamp()));
        let store = root.join("god");
        let god_root = queued_god(&store, "d15d", "Ledger");
        let registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let universe = registry.active();
        registry.place("d15d", &universe).unwrap();
        // Empty the stale corpse's queue: this test is about being 1's
        // resume, and the corpse must not add a second dispatch to it.
        let path = god_root.join("workspace.json");
        let mut quiet: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        quiet["agents"][4]["queue"] = json!([]);
        crate::atomic_write(&path, &quiet.to_string()).unwrap();
        let mut state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        state["cwd"] = root.display().to_string().into();
        state["agents"][1]["status"] = "interrupted".into();
        state["agents"][1]["paused"] = true.into();
        state["agents"][1]["held"] = true.into();
        state["agents"][1]["queue"] = json!([]);
        state["agents"][1]["model"] = "ollama:qwen".into();
        state["agents"][1]["last_prompt"] = "write evidence and verify it".into();
        crate::atomic_write(&path, &state.to_string()).unwrap();
        let cosmos = Cosmos::read_in(&store, &registry);
        let mut host = crate::host::Background {
            store: store.clone(),
            cwd: root.clone(),
            cosmos: &cosmos,
            registry_root: registry.root.clone(),
            founded: Vec::new(),
        };
        let attune = crate::Rite::Attune {
            god: "d15d".into(),
            being: "1".into(),
            model: "codex:luna".into(),
        };
        host.god_rite("d15d", &attune).unwrap();
        let rite = crate::Rite::Resume {
            god: "d15d".into(),
            being: "1".into(),
        };
        host.god_rite("d15d", &rite).unwrap();
        host.god_rite("d15d", &rite).unwrap(); // retrying delivery does not double the queue
                                               // A saved running label without a writer or live runtime is stale.
        let mut stale: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        stale["agents"][1]["status"] = "running".into();
        crate::atomic_write(&path, &stale.to_string()).unwrap();
        host.god_rite("d15d", &rite).unwrap();
        assert!(crate::delivery::collect(&god_root.join("universe/inbox")).is_empty());
        let runs = pass_with(
            &registry,
            &store,
            &universe.id,
            |world, _, god, being, message| {
                assert!(
                    crate::workspace::Lock::acquire(&god_root).is_err(),
                    "the runtime owns the writer lock for the whole turn"
                );
                let assignment = assignment(world, god, being, message).unwrap();
                assert_eq!(assignment.model, "codex:luna");
                assert!(!assignment.system().contains("no tools here"));
                let mut agent = Conductor::new(&assignment.cwd);
                agent.system_appendix = Some(assignment.system());
                let mind = ScriptedChat::new(vec![
                    "<act tool=\"bash\"><cmd>printf verified > evidence.txt</cmd></act>",
                    "<act tool=\"read_file\"><path>evidence.txt</path></act>",
                    "<act tool=\"finish\"><message>Evidence written and verified.</message></act>",
                ]);
                let turn = agent.run(&assignment.user(), &mind, |_| {});
                assert!(turn.finished);
                Dispatch {
                    god: god.into(),
                    being: being.into(),
                    model: "scripted".into(),
                    message: message.into(),
                    answer: Ok(turn.final_message),
                }
            },
        );
        assert_eq!(runs.len(), 1);
        assert_eq!(
            std::fs::read_to_string(root.join("evidence.txt")).unwrap(),
            "verified"
        );
        let state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(state["agents"][1]["status"], "done");
        assert!(state["agents"][1]["queue"].as_array().unwrap().is_empty());
        let session = kaos_core::sessions::Session::decode(
            &std::fs::read_to_string(god_root.join("sessions/1.session")).unwrap(),
        )
        .unwrap();
        assert_eq!(session.turns.len(), 2);
        assert!(session.turns[1].text.contains("verified"));
        assert!(crate::workspace::Lock::acquire(&god_root).is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A God on disk with a queued, idle being; a live mid-turn one (a
    /// `running` label carrying this process's pid); and a stale one (a
    /// `running` label whose pid is gone — the corpse a crash leaves). As a
    /// snapshot reads them — written by hand, because a snapshot is
    /// read-only.
    fn queued_god(store: &std::path::Path, id: &str, name: &str) -> std::path::PathBuf {
        let root = store.join(id);
        std::fs::create_dir_all(&root).unwrap();
        // The God is attuned to `sim`, not to a real model: every dispatch
        // test here goes through the real `pass`/`dispatch`, and a real
        // attunement under ambient keys is a real billed turn (this suite
        // once burned ~1M tokens that way). `sim` is offline by construction
        // — `consult` short-circuits `Kind::Simulated` — and the scripted
        // tests that need an answer carry their own closures.
        std::fs::write(
            root.join("workspace.json"),
            json!({"version":1,"cwd":"/tmp","agents":[
                {"id":0,"name":name,"role":"manager","manager":null,"status":"idle","task":"Manage.","queue":[],"model":"sim"},
                {"id":1,"name":"Scribe","role":"worker","manager":0,"status":"idle","task":"Write it down","queue":["the ledger is late"],"model":"sim"},
                {"id":2,"name":"Busy","role":"worker","manager":0,"status":"running","runtime_pid":std::process::id(),"task":"Already working","queue":["more work"],"model":""},
                {"id":3,"name":"Paused","role":"worker","manager":0,"status":"idle","task":"Waiting","queue":["a held charge"],"model":"","paused":true},
                {"id":4,"name":"Stale","role":"worker","manager":0,"status":"running","task":"Crashed mid-turn","queue":["late work"],"model":""},
                {"id":5,"name":"Third","role":"worker","manager":0,"status":"idle","task":"Third","queue":[],"model":""}
            ]}).to_string(),
        )
        .unwrap();
        std::fs::write(root.join("meta.json"), json!({"name":name}).to_string()).unwrap();
        root
    }

    /// A rite left for a busy God is applied by the host between turns; one
    /// only a window can perform waits for it.
    #[test]
    fn rites_waiting_for_a_busy_god_are_applied_between_its_turns() {
        let root = std::env::temp_dir().join(format!("kaos-dispatch-rites-{}", crate::stamp()));
        let god_root = queued_god(&root.join("store"), "a1b2", "Ledger");
        let inbox = god_root.join("universe").join("inbox");
        crate::delivery::post(
            &inbox,
            &[
                crate::Rite::Charge {
                    god: "a1b2".into(),
                    being: "5".into(),
                    message: "Brief from the Power.".into(),
                },
                crate::Rite::Unmake { god: "a1b2".into() },
            ],
        )
        .unwrap();
        let (applied, failed) = apply_waiting_rites(&god_root);
        assert_eq!((applied, failed.len()), (1, 0));
        let workspace: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(god_root.join("workspace.json")).unwrap())
                .unwrap();
        assert_eq!(workspace["agents"][5]["queue"], json!(["Brief from the Power."]));
        let left = crate::delivery::collect(&inbox);
        assert!(matches!(&left[..], [crate::Rite::Unmake { .. }]), "{left:?}");
        let _ = std::fs::remove_dir_all(root);
    }

    /// A being with reports is told to hand the work to them; one without is
    /// told to do it.
    #[test]
    fn a_lead_is_told_to_delegate_and_a_worker_is_not() {
        let root = std::env::temp_dir().join(format!("kaos-dispatch-lead-{}", crate::stamp()));
        let store = root.join("store");
        queued_god(&store, "a1b2", "Ledger");
        let registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        registry.place("a1b2", &registry.active()).unwrap();
        let cosmos = Cosmos::read_in(&store, &registry);
        let lead = assignment(&cosmos, "a1b2", "0", "Close the month.").unwrap().system();
        assert!(lead.contains("YOU LEAD A TEAM: Scribe (idle, 1 queued)"), "{lead}");
        assert!(lead.contains(r#"kaos pleroma send "Ledger/MEMBER" "BRIEF""#), "{lead}");
        assert!(lead.contains(r#"--from "Ledger/Ledger""#), "{lead}");
        let worker = assignment(&cosmos, "a1b2", "1", "Write it down.").unwrap().system();
        assert!(!worker.contains("YOU LEAD A TEAM"), "{worker}");
        assert!(!worker.contains("YOKED WITH"), "{worker}");
        // Yoke the Scribe to the Third: each is told it may speak to the other.
        let path = store.join("a1b2/workspace.json");
        let mut workspace: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        workspace["network"] = json!({"links": [[1, 5]], "messages": []});
        crate::atomic_write(&path, &workspace.to_string()).unwrap();
        let cosmos = Cosmos::read_in(&store, &registry);
        let scribe = assignment(&cosmos, "a1b2", "1", "Write it down.").unwrap().system();
        assert!(scribe.contains("YOKED WITH: Third."), "{scribe}");
        assert!(scribe.contains(r#"--from "Ledger/Scribe""#), "{scribe}");
        let third = assignment(&cosmos, "a1b2", "5", "Help.").unwrap().system();
        assert!(third.contains("YOKED WITH: Scribe."), "{third}");
        let _ = std::fs::remove_dir_all(root);
    }

    /// A God with nothing to do when a pass starts still takes a charge that
    /// arrives while another God works: the pass does not make it wait for
    /// every other God's turns to end.
    #[test]
    fn a_god_idle_at_the_start_of_a_pass_takes_work_charged_during_it() {
        let root = std::env::temp_dir().join(format!("kaos-dispatch-listen-{}", crate::stamp()));
        let store = root.join("store");
        let busy = queued_god(&store, "a1a1", "Busy God");
        let idle = queued_god(&store, "b2b2", "Idle God");
        let registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let origin = registry.active();
        registry.place("a1a1", &origin).unwrap();
        registry.place("b2b2", &origin).unwrap();
        let set_queues = |god: &std::path::Path, first: serde_json::Value| {
            let path = god.join("workspace.json");
            let mut state: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            state["agents"][1]["queue"] = first;
            state["agents"][4]["queue"] = json!([]);
            state["agents"][4]["status"] = "idle".into();
            crate::atomic_write(&path, &state.to_string()).unwrap();
        };
        set_queues(&busy, json!(["long work"]));
        set_queues(&idle, json!([]));
        let runs = pass_with(&registry, &store, &origin.id, |_, _, god, being, message| {
            if god == "a1a1" {
                // Long enough for the idle God to have found nothing and
                // started listening; then a rite charges it.
                std::thread::sleep(std::time::Duration::from_millis(600));
                set_queues(&idle, json!(["charged mid-pass"]));
                crate::host::wake(&store);
            }
            Dispatch {
                god: god.into(),
                being: being.into(),
                model: "scripted".into(),
                message: message.into(),
                answer: Ok("done".into()),
            }
        });
        let taken: Vec<_> = runs.iter().map(|run| (run.god.as_str(), run.message.as_str())).collect();
        assert!(taken.contains(&("a1a1", "long work")), "{taken:?}");
        assert!(
            taken.contains(&("b2b2", "charged mid-pass")),
            "the idle God took its new charge in the same pass: {taken:?}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_queued_idle_being_is_taken_and_a_busy_one_is_not() {
        let root = std::env::temp_dir().join(format!("kaos-dispatch-take-{}", crate::stamp()));
        let store = root.join("store");
        let god_root = queued_god(&store, "d15d", "Ledger");
        let registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let origin = registry.active();
        registry.place("d15d", &origin).unwrap();
        let cosmos = crate::cosmos::Cosmos::read_in(&store, &registry);

        let taken = take(&cosmos);
        assert_eq!(
            taken,
            vec![
                ("d15d".into(), "1".into(), "origin".into()),
                ("d15d".into(), "4".into(), "origin".into())
            ],
            "the queued idle being and the stale corpse are the work; the live mid-turn one is not"
        );

        // A God a window holds open is that window's to drive. The lock is
        // the same advisory file lock the editor takes, so this is exactly
        // what `open` in the snapshot answers from.
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(god_root.join("workspace.lock"))
            .unwrap();
        lock.try_lock().unwrap();
        let locked = crate::cosmos::Cosmos::read_in(&store, &registry);
        assert!(
            take(&locked).is_empty(),
            "an open God's charges are not this host's to take"
        );
        drop(lock);

        // dispatch_enabled off is a person's ask, and it outranks the host.
        let path = god_root.join("workspace.json");
        let mut state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        state["dispatch_enabled"] = json!(false);
        std::fs::write(&path, state.to_string()).unwrap();
        let held = crate::cosmos::Cosmos::read_in(&store, &registry);
        assert!(take(&held).is_empty(), "the hold is honoured");

        let god: &God = cosmos.gods.first().unwrap();
        let resolved = assignment(&cosmos, &god.id, "1", "the ledger is late").unwrap();
        assert_eq!(resolved.being_name, "Scribe");
        assert_eq!(resolved.task, "Write it down");
        assert_eq!(resolved.model, "sim");
        // An unattuned being inherits its God's mind — the same offline one.
        let inherited = assignment(&cosmos, &god.id, "2", "work").unwrap();
        assert_eq!(inherited.model, "sim");
        std::fs::remove_dir_all(&root).ok();
    }

    /// A `pass` drains a being's queue in order, one dispatch per charge,
    /// and leaves the workspace's queue empty behind it.
    #[test]
    fn a_pass_drains_a_queue_in_order() {
        let root = std::env::temp_dir().join(format!("kaos-dispatch-pass-{}", crate::stamp()));
        let store = root.join("store");
        queued_god(&store, "d15d", "Ledger");
        let registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let origin = registry.active();
        registry.place("d15d", &origin).unwrap();

        // Queue two charges by hand: the workspace is the queue's home.
        let path = store.join("d15d").join("workspace.json");
        let mut state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        state["agents"][1]["queue"] = json!([
            "Reply with exactly: KAOS ONE",
            "Reply with exactly: KAOS TWO"
        ]);
        // The stale corpse's queue is not this test's subject; silence it.
        state["agents"][4]["queue"] = json!([]);
        std::fs::write(&path, state.to_string()).unwrap();

        // Up to the per-pass cap, the queue drains: each dispatch takes the
        // head, asks, and leaves the rest for the passes after it.
        // A universe that holds no God gets no dispatch, however full the
        // store's queues are — a scoped host leaves other universes alone.
        assert!(
            pass(&registry, &store, "nowhere").is_empty(),
            "a scope that holds this God nowhere spends nothing"
        );
        let runs = pass(&registry, &store, &origin.id);
        assert_eq!(runs.len(), 2, "two queued charges, both taken: {runs:?}");
        assert_eq!(runs[0].message, "Reply with exactly: KAOS ONE", "in order");
        assert_eq!(runs[1].message, "Reply with exactly: KAOS TWO");
        let state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(
            state["agents"][1]["queue"].as_array().unwrap().is_empty(),
            "the queue is drained"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    /// A pass serves every owing being before any being's second turn —
    /// round-robin over the whole owed list, not the last being alone. Two
    /// deep queues trading every turn used to starve a third being's queue
    /// (the live case: a God's gate sat in a third queue while two q≈100
    /// beings alternated forever), so this fixture is exactly that shape.
    #[test]
    fn a_pass_serves_every_owing_being_before_any_second_turn() {
        let root = std::env::temp_dir().join(format!("kaos-dispatch-fair-{}", crate::stamp()));
        let store = root.join("store");
        let god_root = queued_god(&store, "d15d", "Ledger");
        let registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let origin = registry.active();
        registry.place("d15d", &origin).unwrap();
        let path = god_root.join("workspace.json");
        let mut state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        // The starving shape: two deep queues first, the third being's
        // short queue after them.
        state["agents"][1]["queue"] = json!(["ledger one", "ledger two", "ledger three"]);
        state["agents"][4]["queue"] = json!(["late work", "late work two"]);
        state["agents"][5]["queue"] = json!(["the third's charge"]);
        std::fs::write(&path, state.to_string()).unwrap();
        let runs = pass(&registry, &store, &origin.id);
        let served: Vec<&str> = runs.iter().map(|run| run.being.as_str()).collect();
        assert!(
            served.contains(&"1") && served.contains(&"4") && served.contains(&"5"),
            "all three owing beings were served: {served:?}"
        );
        let first = &served[..served.len().min(3)];
        let distinct = first.iter().collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            distinct.len(),
            first.len(),
            "no second turn before every owing being's first: {served:?}"
        );
        let head = std::fs::read_to_string(&path).unwrap();
        let after: serde_json::Value = serde_json::from_str(&head).unwrap();
        assert_eq!(
            after["agents"][1]["queue"],
            json!(["ledger three"]),
            "the deep queue's first two charges ran behind the others' first turns"
        );
        assert_eq!(
            after["agents"][5]["queue"].as_array().unwrap().len(),
            0,
            "the starved being's queue drained"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    /// The live failure the within-pass rotation missed: long turns meant a
    /// pass often ran only the snapshot's first owed beings, and the served
    /// set was fresh each pass — so the same first beings were re-taken
    /// every pass while later queues (a gate!) never dispatched at all. The
    /// rotation must carry across passes.
    #[test]
    fn a_rotation_carries_across_passes_so_later_queues_are_served() {
        let root = std::env::temp_dir().join(format!("kaos-dispatch-rotate-{}", crate::stamp()));
        let store = root.join("store");
        let god_root = queued_god(&store, "d15d", "Ledger");
        let registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let origin = registry.active();
        registry.place("d15d", &origin).unwrap();
        let path = god_root.join("workspace.json");
        let mut state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        // The live shape: beings 1 and 2 owe deep queues and sit first in
        // the snapshot; being 5's single charge is the one that must not be
        // starved forever. MAX_CALLS_PER_PASS = 4 with five stubbed turns
        // covers the within-pass firsts plus the cross-pass seed.
        state["agents"][1]["queue"] = json!(["first", "second", "third"]);
        state["agents"][2]["queue"] = json!(["first", "second"]);
        state["agents"][5]["queue"] = json!(["the starved one"]);
        std::fs::write(&path, state.to_string()).unwrap();
        pass(&registry, &store, &origin.id);
        let head = std::fs::read_to_string(&path).unwrap();
        let after: serde_json::Value = serde_json::from_str(&head).unwrap();
        assert_eq!(
            after["agents"][5]["queue"].as_array().unwrap().len(),
            0,
            "the later being's charge ran within the same pass once the \
             firsts were served"
        );
        // A second pass must not restart the rotation at beings 1 and 2.
        state = after;
        state["agents"][1]["queue"] = json!(["a fourth"]);
        state["agents"][2]["queue"] = json!(["a third"]);
        state["agents"][5]["queue"] = json!(["the next one"]);
        std::fs::write(&path, state.to_string()).unwrap();
        let runs = pass(&registry, &store, &origin.id);
        let served: Vec<&str> = runs.iter().map(|run| run.being.as_str()).collect();
        assert_eq!(
            served.iter().filter(|b| **b == "5").count(),
            1,
            "the later being is served again before the heavy queues get \
             their repeats: {served:?}"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    /// The live starvation (2026-10-05): once every being had been served
    /// once, the persisted served set held all of them, the "not yet served"
    /// pick found nobody, and every pick fell back to the snapshot's first
    /// owed being — the manager, whose queue never empties because links,
    /// letters and reports keep landing in it. Workers' charges sat queued
    /// for hours. The pick must be least-recently-served, not first.
    #[test]
    fn a_saturated_rotation_still_reaches_a_worker_behind_a_chatty_manager() {
        let root = std::env::temp_dir().join(format!("kaos-dispatch-lru-{}", crate::stamp()));
        let store = root.join("store");
        let god_root = queued_god(&store, "e1e1", "Ledger");
        let registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let origin = registry.active();
        registry.place("e1e1", &origin).unwrap();
        let path = god_root.join("workspace.json");
        let mut state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        state["agents"][0]["queue"] = json!(["note one", "note two", "note three", "note four", "note five"]);
        state["agents"][1]["queue"] = json!([]);
        state["agents"][4]["queue"] = json!([]);
        state["agents"][4]["status"] = "idle".into();
        state["agents"][5]["queue"] = json!(["the worker's order"]);
        crate::atomic_write(&path, &state.to_string()).unwrap();
        // Every being has been served before: the steady state of a live store.
        let served = crate::universe_dir_in(&store).join("dispatch-served-e1e1.json");
        std::fs::create_dir_all(served.parent().unwrap()).unwrap();
        std::fs::write(&served, r#"["0","1","2","3","4","5"]"#).unwrap();
        let runs = pass_with(&registry, &store, &origin.id, |_, _, god, being, message| Dispatch {
            god: god.into(),
            being: being.into(),
            model: "scripted".into(),
            message: message.into(),
            answer: Ok("done".into()),
        });
        let taken: Vec<_> = runs.iter().map(|run| (run.being.as_str(), run.message.as_str())).collect();
        assert!(
            taken.contains(&("5", "the worker's order")),
            "the worker's queued rite ran despite the manager's endless queue: {taken:?}"
        );
        assert!(
            taken.iter().filter(|(being, _)| *being == "0").count() < MAX_CALLS_PER_PASS,
            "the manager did not take every slot of the pass: {taken:?}"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    /// A queue head that exactly duplicates the charge behind it decays: the
    /// duplicate is dropped so it never buys a model turn, while a differing
    /// queue is untouched.
    #[test]
    fn an_adjacent_duplicate_charge_decays_before_it_buys_a_turn() {
        let root = std::env::temp_dir().join(format!("kaos-dispatch-decay-{}", crate::stamp()));
        let store = root.join("store");
        let god_root = queued_god(&store, "d15d", "Ledger");
        let registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let origin = registry.active();
        registry.place("d15d", &origin).unwrap();
        let path = god_root.join("workspace.json");
        let mut state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        state["agents"][1]["queue"] = json!([
            "sweep the ledger",
            "sweep the ledger",
            "sweep the ledger",
            "then close it"
        ]);
        state["agents"][4]["queue"] = json!([]);
        crate::atomic_write(&path, &state.to_string()).unwrap();
        let runs = pass(&registry, &store, &origin.id);
        let bought = |text: &str| runs.iter().filter(|run| run.message == text).count();
        assert_eq!(
            bought("sweep the ledger"),
            1,
            "three identical charges bought one turn, not three: {runs:?}"
        );
        assert_eq!(
            bought("then close it"),
            1,
            "the differing charge kept its turn"
        );
        let state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(
            state["agents"][1]["queue"].as_array().unwrap().is_empty(),
            "the pass was elastic: what remained after the decay ran too"
        );
        let log =
            std::fs::read_to_string(crate::universe_dir_in(&store).join("dispatch.log")).unwrap();
        assert!(
            log.contains("decay dropped 2 duplicate charge(s)"),
            "the decay is logged: {log}"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    /// A transient failure — the wire, not the work — puts its charge back
    /// at the queue head, capped at [`MAX_DISPATCH_RETRIES`], so a flaky
    /// network cannot silently eat charged work and a broken mind cannot
    /// buy a failing turn every pass forever.
    #[test]
    fn an_unreachable_mind_is_told_apart_from_failed_work() {
        for error in [
            "OPENAI_API_KEY is not set",
            "ollama HTTP 404: model not found",
        ] {
            assert!(unreachable_mind(error), "{error}");
        }
        // An offline (simulated) mind is a deliberate attunement, not a fault.
        for error in [
            "openrouter: bad json: timed out reading response",
            "tests failed: 3",
            "the mind \"sim\" is offline and nothing was asked",
        ] {
            assert!(!unreachable_mind(error), "{error}");
        }
    }

    #[test]
    fn a_transient_failure_requeues_up_to_the_cap_and_a_final_one_rests() {
        let root = std::env::temp_dir().join(format!("kaos-dispatch-retry-{}", crate::stamp()));
        let store = root.join("store");
        let god_root = queued_god(&store, "d15d", "Ledger");
        let registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let origin = registry.active();
        registry.place("d15d", &origin).unwrap();
        let path = god_root.join("workspace.json");
        let mut state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        state["agents"][1]["queue"] = json!(["the ledger is late"]);
        state["agents"][4]["queue"] = json!([]);
        crate::atomic_write(&path, &state.to_string()).unwrap();
        let run = |message: &str, answer: Result<&str, &str>| {
            pass_with(&registry, &store, &origin.id, |_, _, _, _, _| Dispatch {
                god: "Ledger".into(),
                being: "1".into(),
                model: "scripted".into(),
                message: message.into(),
                answer: answer.map(str::to_string).map_err(str::to_string),
            })
        };
        run("the ledger is late", Err("connection reset by peer"));
        let state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(state["agents"][1]["status"], "idle", "resting, not failed");
        assert_eq!(
            state["agents"][1]["queue"],
            json!(["the ledger is late"]),
            "the charge was not eaten"
        );
        assert_eq!(state["agents"][1]["dispatch_retries"], 1);
        // To the cap and one past it.
        for _ in 0..MAX_DISPATCH_RETRIES {
            run("the ledger is late", Err("connection reset by peer"));
        }
        let state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            state["agents"][1]["status"], "failed",
            "past the cap, the charge rests as failed"
        );
        assert!(state["agents"][1]["queue"].as_array().unwrap().is_empty());
        std::fs::remove_dir_all(&root).ok();
    }

    /// A crash mid-turn leaves a `running` label with a dead pid; the sweep
    /// reconciles it to `failed` before the pass takes anything, so recovery
    /// is a startup sweep and not archaeology.
    #[test]
    fn a_stale_running_label_is_swept_at_the_pass_gate() {
        let root = std::env::temp_dir().join(format!("kaos-dispatch-sweep-{}", crate::stamp()));
        let store = root.join("store");
        let god_root = queued_god(&store, "d15d", "Ledger");
        let registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let origin = registry.active();
        registry.place("d15d", &origin).unwrap();
        let path = god_root.join("workspace.json");
        std::fs::create_dir_all(god_root.join("headless")).unwrap();
        let mut prepared: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        prepared["agents"][5]["status"] = "running".into();
        prepared["agents"][5]["runtime_pid"] = serde_json::Value::Null;
        prepared["agents"][5]["last_prompt"] = "recover the stale turn".into();
        prepared["agents"][5]["queue"] = json!([]);
        crate::atomic_write(&path, &prepared.to_string()).unwrap();
        crate::atomic_write(&god_root.join("headless/5.trace"), "").unwrap();
        let log = crate::universe_dir_in(&store).join("dispatch.log");
        sweep_corpses(&store, &registry, "", &log);
        let state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            state["agents"][4]["status"], "failed",
            "the corpse (running, no pid) is reconciled"
        );
        assert_eq!(
            state["agents"][2]["status"], "running",
            "the live turn (running, this pid) is untouched"
        );
        assert_eq!(state["agents"][5]["status"], "queued");
        assert_eq!(
            state["agents"][5]["queue"],
            json!(["recover the stale turn"])
        );
        let log_text = std::fs::read_to_string(&log).unwrap();
        assert!(
            log_text.contains("sweep d15d"),
            "the sweep is logged: {log_text}"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_failed_no_action_turn_is_requeued_once_but_partial_work_stays_failed() {
        use kaos_core::sessions::{Role, Session, Store};
        let root = std::env::temp_dir().join(format!("kaos-dispatch-recovery-{}", crate::stamp()));
        let store = root.join("store");
        let god_root = queued_god(&store, "d15d", "Ledger");
        let registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let origin = registry.active();
        registry.place("d15d", &origin).unwrap();
        std::fs::create_dir_all(god_root.join("headless")).unwrap();

        let path = god_root.join("workspace.json");
        let mut state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        state["agents"][1]["status"] = "failed".into();
        state["agents"][1]["queue"] = json!([]);
        state["agents"][1]["last_prompt"] = "retry the protocol turn".into();
        state["agents"][1]["dispatch_retries"] = 0.into();
        crate::atomic_write(&path, &state.to_string()).unwrap();

        let mut session = Session::new("sim", root.display().to_string());
        session.id = "1".into();
        session.push(Role::User, "retry the protocol turn");
        session.push(
            Role::Model,
            "Turn failed: the mind would not speak in executable blocks",
        );
        Store::new(god_root.join("sessions"))
            .save(&session)
            .unwrap();
        crate::atomic_write(&god_root.join("headless/1.trace"), "").unwrap();
        let log = crate::universe_dir_in(&store).join("dispatch.log");

        sweep_corpses(&store, &registry, "", &log);
        let state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(state["agents"][1]["status"], "queued");
        assert_eq!(
            state["agents"][1]["queue"],
            json!(["retry the protocol turn"])
        );
        assert_eq!(state["agents"][1]["dispatch_retries"], 1);

        // A second sweep sees the queued copy and does not add another one.
        sweep_corpses(&store, &registry, "", &log);
        let state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(state["agents"][1]["queue"].as_array().unwrap().len(), 1);

        // An observed action makes a failed replay unsafe, even when the
        // retry budget remains.
        let mut state = state;
        state["agents"][1]["status"] = "failed".into();
        state["agents"][1]["queue"] = json!([]);
        state["agents"][1]["dispatch_retries"] = 0.into();
        crate::atomic_write(&path, &state.to_string()).unwrap();
        crate::atomic_write(&god_root.join("headless/1.trace"), "bash: wrote a file").unwrap();
        sweep_corpses(&store, &registry, "", &log);
        let state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(state["agents"][1]["status"], "failed");
        assert!(state["agents"][1]["queue"].as_array().unwrap().is_empty());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn stale_recovery_puts_the_interrupted_charge_before_later_queue_work() {
        let root = std::env::temp_dir().join(format!("kaos-dispatch-order-{}", crate::stamp()));
        let store = root.join("store");
        let god_root = queued_god(&store, "d15d", "Ledger");
        let registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let origin = registry.active();
        registry.place("d15d", &origin).unwrap();
        std::fs::create_dir_all(god_root.join("headless")).unwrap();

        let path = god_root.join("workspace.json");
        let mut state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        state["agents"][5]["status"] = "running".into();
        state["agents"][5]["runtime_pid"] = serde_json::Value::Null;
        state["agents"][5]["last_prompt"] = "interrupted charge".into();
        state["agents"][5]["queue"] = json!(["later charge"]);
        crate::atomic_write(&path, &state.to_string()).unwrap();
        crate::atomic_write(&god_root.join("headless/5.trace"), "").unwrap();
        let log = crate::universe_dir_in(&store).join("dispatch.log");

        sweep_corpses(&store, &registry, "", &log);
        let state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(state["agents"][5]["status"], "queued");
        assert_eq!(
            state["agents"][5]["queue"],
            json!(["interrupted charge", "later charge"])
        );
        assert_eq!(state["agents"][5]["dispatch_retries"], 1);

        // Reconciliation is idempotent even when the requeued charge has not
        // been dispatched yet.
        sweep_corpses(&store, &registry, "", &log);
        let state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            state["agents"][5]["queue"],
            json!(["interrupted charge", "later charge"])
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn stale_success_without_tools_is_not_replayed() {
        use kaos_core::sessions::{Role, Session, Store};
        let root = std::env::temp_dir().join(format!("kaos-dispatch-success-{}", crate::stamp()));
        let store = root.join("store");
        let god_root = queued_god(&store, "d15d", "Ledger");
        let registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let origin = registry.active();
        registry.place("d15d", &origin).unwrap();
        std::fs::create_dir_all(god_root.join("headless")).unwrap();

        let path = god_root.join("workspace.json");
        let mut state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        state["agents"][1]["status"] = "running".into();
        state["agents"][1]["runtime_pid"] = serde_json::Value::Null;
        state["agents"][1]["last_prompt"] = "already completed".into();
        state["agents"][1]["queue"] = json!([]);
        crate::atomic_write(&path, &state.to_string()).unwrap();

        let mut session = Session::new("sim", root.display().to_string());
        session.id = "1".into();
        session.push(Role::User, "already completed");
        session.push(Role::Model, "Completed without using tools.");
        Store::new(god_root.join("sessions"))
            .save(&session)
            .unwrap();
        crate::atomic_write(&god_root.join("headless/1.trace"), "").unwrap();
        let log = crate::universe_dir_in(&store).join("dispatch.log");

        sweep_corpses(&store, &registry, "", &log);
        let state: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(state["agents"][1]["status"], "failed");
        assert!(state["agents"][1]["queue"].as_array().unwrap().is_empty());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_note_is_one_line_even_when_the_text_carries_newlines() {
        // Live defect (Sep 23): multi-piece format! inside append_line made
        // several write syscalls, so concurrent god passes interleaved and
        // two log entries fused onto one line. note() must flatten.
        let root = std::env::temp_dir().join(format!("kaos-note-flat-{}", crate::stamp()));
        let log = root.join("dispatch.log");
        note(
            &log,
            "failed g/2: turn incomplete: **Turn result**\n\nsecond paragraph\n\twith a tab",
        );
        note(&log, "pass ends: 4 turn(s) run");
        let text = std::fs::read_to_string(&log).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "each note is exactly one line: {text:?}");
        assert!(lines[0].contains("Turn result**"));
        assert!(lines[0].contains("second paragraph"));
        assert!(lines[0].contains("with a tab"));
        assert!(!lines[0].contains('\n'));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_dispatch_records_asked_and_answered_and_a_failure_stays_a_failure() {
        let root = std::env::temp_dir().join(format!("kaos-dispatch-run-{}", crate::stamp()));
        let store = root.join("store");
        queued_god(&store, "d15d", "Ledger");
        let registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let origin = registry.active();
        registry.place("d15d", &origin).unwrap();
        let cosmos = crate::cosmos::Cosmos::read_in(&store, &registry);

        // A being that does not exist is recorded once and dropped.
        let ghost = dispatch(&cosmos, &origin, "d15d", "99", "hello");
        assert!(ghost.answer.is_err());

        // The real being, against the real mind it is attuned to. This test
        // costs one model call when a key is configured, and is skipped
        // rather than failed when there is none — an offline machine cannot
        // fail for lacking one.
        let charged = dispatch(
            &cosmos,
            &origin,
            "d15d",
            "1",
            "Reply with exactly: KAOS DISPATCH LINK UP",
        );
        match &charged.answer {
            Ok(answer) => assert!(!answer.trim().is_empty(), "an answer is not silence"),
            Err(error) => assert!(
                error.contains("offline")
                    || error.contains("OPENROUTER_API_KEY")
                    || error.contains("unavailable"),
                "an unexpected failure: {error}"
            ),
        }

        let facts = crate::chronicle::Chronicle::open(&origin).recent(10);
        let verbs: Vec<&str> = facts.iter().map(|fact| fact.verb.as_str()).collect();
        assert!(
            verbs.contains(&"dispatched"),
            "the ask is in the chronicle: {verbs:?}"
        );
        if charged.ok() {
            assert!(
                verbs.contains(&"answered"),
                "the answer is in the chronicle: {verbs:?}"
            );
        } else {
            assert!(verbs.contains(&"failed"), "so is a failure: {verbs:?}");
        }
        assert!(facts
            .iter()
            .all(|fact| fact.god == "Ledger" || fact.object == "Ledger"));
        std::fs::remove_dir_all(&root).ok();
    }
}
