//! Keeping universes running with nothing open.
//!
//! Until now the Universe only lived while somebody was looking at it. A
//! terminal changes files and goes away; the rites that need a runtime wait in
//! an inbox until a window opens the God they were addressed to; a genesis is
//! evaluated by whichever window happens to hold that universe. Close
//! everything and the multiverse stops: castings sit undelivered, a universe
//! that was told to grow Gods grows none, and the work only resumes the next
//! time a person opens the window that was implicitly hosting it.
//!
//! A **background host** is a process whose whole job is to be that host. It
//! holds no window and draws nothing. Every tick it walks the multiverses in
//! its [`Scope`], drains each universe's inbox, applies every rite that is the
//! Universe's own — laws, memory, bonds, placements, foundings — and lets each
//! genesis think. It registers itself in [`kaos_core::processes`], so it
//! survives the shell that started it, `kaos ps` lists it, and stopping it is
//! the same command that stops any other detached run.
//!
//! ## The boundary, stated plainly
//!
//! A host without a runtime founds Gods but does not think for them. Founding
//! is files — a workspace, a name, a membership — so [`found_god`] writes the
//! same workspace a window writes when it opens a new God, and the founded
//! God's first objective is posted to its own inbox. Inviting, charging,
//! binding, consecrating and every other God-scoped rite is a message to a
//! running agent, and this process has none: those are forwarded to the inbox
//! of the God they name, exactly where a window will find them, and reported
//! as queued rather than done. Vigils belong to that same half — a permanent
//! being is charged by the runtime holding it — so a background host never
//! claims to keep one.
//!
//! ## What changed: the dispatcher
//!
//! That half was the whole story until [`crate::delivery_dispatch`]. A charge
//! that reached a closed God sat in its queue forever — charged in the
//! chronicle, answered never. A background host now also runs the
//! **dispatcher**: every pass it looks for beings with work queued and no
//! turn running, in Gods no window holds open, and takes the charge itself as
//! its work. It resolves the mind the being is attuned to (its own, else its
//! God's, else the machine's) and asks it for the turn through
//! [`kaos_agent::provider::Spec`] — the same model resolution every other
//! surface uses, so `openrouter:…` goes to OpenRouter and nothing here knows
//! a provider by name. Each turn is written back to the chronicle:
//! `dispatched` when asked, `answered` or `failed` with what came back. The
//! per-pass cap (`MAX_CALLS_PER_PASS`) keeps a queue of a hundred charges
//! from spending an hour of model time in one tick.
//!
//! What the dispatcher still does not do is drive a God a window has open —
//! that window owns the workspace and its queues — and it honours
//! `dispatch_enabled: false`, which is a person asking for no automatic
//! dispatch. Vigils still belong to the runtime holding the being.
//!
//! That is the honest shape of it: the Universe's own life continues with
//! nothing open, charged beings work their queues without a window, and a
//! charge in a God that is open in a window is that window's to apply.
//! Nothing is lost in between, and nothing is reported as having
//! happened that has not.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rayon::prelude::*;

use serde_json::{json, Value};

use crate::cosmos::Cosmos;
use crate::delivery::{self, Host, Landing, Outcome};
use crate::delivery_dispatch;
use crate::god_store_of;
use crate::multiverse::Catalog;
use crate::naming;
use crate::rite::Rite;
use crate::ritual::{Casting, Officiant};
use crate::universes::{Registry, Universe};
use crate::{library, stamp};

/// Seconds between passes. A pass is a few directory reads per universe when
/// nothing is waiting, so this is cheap enough to feel immediate and slow
/// enough to be invisible.
pub const EVERY: u64 = 15;

/// Seconds between a universe's genesis evaluations. The same slow tick the
/// window uses: a genesis that only reads the Pleroma fires no model, but the
/// rites it plans cost workspaces, so it is asked every two minutes rather
/// than every pass. One that thinks is enacted far more rarely — see
/// [`crate::theurgy::think_every`].
pub const GENESIS_EVERY: u64 = 120;

/// The label a background host registers under, and the word every surface
/// finds it by.
pub const LABEL: &str = "universe host";

/// Which part of the multiverse a host tends.
///
/// The default is everything: a background host with no scope is the answer to
/// "keep it all running". Naming a multiverse or a universe narrows it to
/// exactly that, which is what a person experimenting in one sandbox wants
/// without putting the rest of their Gods under a process they forgot about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scope {
    /// A multiverse selector, or `None` for every multiverse there is.
    pub multiverse: Option<String>,
    /// A universe selector inside those, or `None` for all of them.
    pub universe: Option<String>,
    /// Whether every pass tends every universe at once, rather than handing
    /// them round a scheduler one at a time. Off by default, and that is the
    /// considered default: a host over ten universes used to drain ten inboxes
    /// and evaluate ten geneses on every tick, all in one burst, which is the
    /// "parallel" behaviour. Sequential — the scheduler — spends each pass on
    /// the next universe in the rotation, so at any moment exactly one universe
    /// of the scope is being tended.
    pub parallel: bool,
}

impl Scope {
    /// How a person reads the scope back.
    #[must_use]
    pub fn describe(&self) -> String {
        match (&self.multiverse, &self.universe) {
            (None, None) => "every universe of every multiverse".into(),
            (Some(multiverse), None) => format!("every universe of {multiverse}"),
            (None, Some(universe)) => format!("{universe}, wherever it lives"),
            (Some(multiverse), Some(universe)) => format!("{universe} in {multiverse}"),
        }
    }

    /// The registries this scope covers, one per multiverse.
    ///
    /// A multiverse the catalogue names but that is not on disk is skipped
    /// rather than opened: opening a registry writes one, and a host that did
    /// that every tick would quietly rebuild a multiverse somebody dissolved.
    /// A multiverse named outright is opened anyway — the person asked for it
    /// by name, and refusing silently would be worse than creating it.
    ///
    /// # Errors
    ///
    /// Returns a message when the catalogue cannot be read, or when a named
    /// multiverse does not exist.
    pub fn registries(&self) -> Result<Vec<(String, Registry)>, String> {
        let catalog = Catalog::open()?;
        let mut open = Vec::new();
        match &self.multiverse {
            Some(selector) => {
                let multiverse = catalog.resolve(selector)?;
                if !catalog.is_paused(&multiverse) {
                    open.push((multiverse.name.clone(), multiverse.registry()?));
                }
            }
            None => {
                for multiverse in catalog.all() {
                    if catalog.is_paused(&multiverse) {
                        continue;
                    }
                    if let Some(registry) = multiverse.registry_where_it_exists() {
                        open.push((multiverse.name.clone(), registry));
                    }
                }
            }
        }
        Ok(open)
    }

    /// The universes of one registry this scope covers.
    ///
    /// A scope naming a universe that this multiverse does not have is not an
    /// error: with no `--mv`, the host is walking every multiverse looking for
    /// the one that holds it.
    #[must_use]
    pub fn universes(&self, registry: &Registry) -> Vec<Universe> {
        match &self.universe {
            Some(selector) => registry.resolve(selector).into_iter().collect(),
            None => registry.all(),
        }
    }

    /// The scope a running host's own command line says it tends.
    ///
    /// The argv is the honest source: it is what the process was started with,
    /// it is kept by the registry for as long as the host lives, and it is the
    /// same whether the host was started from a shell, from the terminal app or
    /// from a tickbox in a window. A surface that wants to know whether
    /// something is already hosting a universe asks the processes, not itself.
    #[must_use]
    pub fn of(argv: &[String]) -> Self {
        let mut scope = Self::default();
        let mut words = argv.iter();
        while let Some(word) = words.next() {
            match word.as_str() {
                "--mv" => scope.multiverse = words.next().cloned(),
                "--in" | "--universe" => scope.universe = words.next().cloned(),
                // Present means parallel; absent means the scheduler. The word
                // itself carries no value, so a scope read back from any argv
                // agrees with the host that was started with it.
                "--parallel" | "--all-at-once" => scope.parallel = true,
                _ => {}
            }
        }
        scope
    }

    /// Whether a host with this scope is tending that universe.
    ///
    /// Each half is named by both the words that select it — its id and its
    /// name — because a person types either one and the flag keeps whichever
    /// they typed.
    #[must_use]
    pub fn covers(&self, multiverse: (&str, &str), universe: (&str, &str)) -> bool {
        fn named(selector: Option<&String>, (id, name): (&str, &str)) -> bool {
            selector.is_none_or(|selector| {
                let selector = selector.trim();
                selector.eq_ignore_ascii_case(id) || selector.eq_ignore_ascii_case(name)
            })
        }
        named(self.multiverse.as_ref(), multiverse) && named(self.universe.as_ref(), universe)
    }

    /// Whether two hosts would be tending any of the same universes.
    ///
    /// Scopes are two optional selectors, and an absent one means "all of
    /// them" — so two scopes are disjoint only when a selector they both name
    /// names different things. Anything else overlaps, including the ordinary
    /// case of a host for everything beside a host for one universe.
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        fn apart(here: Option<&String>, there: Option<&String>) -> bool {
            match (here, there) {
                (Some(here), Some(there)) => !here.trim().eq_ignore_ascii_case(there.trim()),
                _ => false,
            }
        }
        !apart(self.multiverse.as_ref(), other.multiverse.as_ref())
            && !apart(self.universe.as_ref(), other.universe.as_ref())
    }

    /// Whether this scope is one universe rather than everything above it.
    /// What a tickbox needs to know before it offers to switch a host off:
    /// ending a host that is also tending somebody else's universes is not the
    /// same decision as ending the one that was started for this one.
    #[must_use]
    pub fn is_one_universe(&self) -> bool {
        self.universe.is_some()
    }

    /// How a person reads the scheduling mode back.
    #[must_use]
    pub fn mode(&self) -> &'static str {
        if self.parallel {
            "every universe each pass"
        } else {
            "one universe per pass, in rotation"
        }
    }
}

/// The words a host is started with: the same command line whichever surface
/// starts it, so a host launched from a window is indistinguishable from one a
/// person typed — including to [`Scope::of`], which reads it back.
#[must_use]
pub fn argv(scope: &Scope, every: Duration) -> Vec<String> {
    let mut argv = vec![
        "universe".to_string(),
        "run".to_string(),
        "--foreground".to_string(),
    ];
    if let Some(multiverse) = &scope.multiverse {
        argv.push("--mv".into());
        argv.push(multiverse.clone());
    }
    if let Some(universe) = &scope.universe {
        argv.push("--in".into());
        argv.push(universe.clone());
    }
    if scope.parallel {
        argv.push("--parallel".into());
    }
    argv.push("--every".into());
    argv.push(every.as_secs().to_string());
    // Which multiverse root it tends. A project's host and home's are two
    // different worlds; without this, two projects' hosts refused each other
    // machine-wide, because their scopes named nothing that told them apart.
    argv.push("--root".into());
    argv.push(crate::root::Root::active().key());
    argv
}

/// The root a host's argv says it tends. A record written before roots existed
/// names none, and tended home.
#[must_use]
pub fn root_of(argv: &[String]) -> crate::root::Root {
    argv.iter()
        .position(|word| word == "--root")
        .and_then(|at| argv.get(at + 1))
        .map_or(crate::root::Root::Home, |key| {
            crate::root::Root::from_key(key)
        })
}

/// Every background host running on this machine, whoever started it.
#[must_use]
pub fn running() -> Vec<kaos_core::processes::Record> {
    kaos_core::processes::running()
        .into_iter()
        .filter(|record| record.label.starts_with(LABEL))
        .collect()
}

/// The running host that already tends part of `scope`, if there is one.
///
/// Two hosts over the same universe are not dangerous — every rite converges
/// and an inbox file belongs to whoever removes it first — but they would
/// evaluate the same genesis twice and write two logs each claiming the deed,
/// so they are refused. Every surface that starts a host asks this first, and
/// says which host is in the way rather than starting one that exits into a
/// log nobody opened.
#[must_use]
pub fn conflicting(scope: &Scope) -> Option<kaos_core::processes::Record> {
    running()
        .into_iter()
        // Never this process. A host is registered by whoever spawned it,
        // before it starts, so the first thing a host asking this question
        // finds is its own record — and a host that refused to run because it
        // was already running would exit into a log nobody reads, leaving the
        // surface that started it reporting a process that died on the way up.
        .filter(|record| record.pid != std::process::id())
        .filter(|record| root_of(&record.argv) == crate::root::Root::active())
        .find(|record| Scope::of(&record.argv).overlaps(scope))
}

/// End one, by the id every surface shows it under.
///
/// # Errors
///
/// Returns a message when the process cannot be signalled.
pub fn stop(process: &str) -> Result<(), String> {
    kaos_core::processes::stop(process)
}

/// What one pass over one universe did.
pub struct Pass {
    pub multiverse: String,
    pub universe: String,
    pub outcome: Outcome,
}

impl Pass {
    /// Whether the pass found nothing to do. Most of them do, which is why a
    /// host's log is readable at all: only the passes that changed something
    /// are written down.
    #[must_use]
    pub fn quiet(&self) -> bool {
        self.outcome.applied.is_empty()
            && self.outcome.queued.is_empty()
            && self.outcome.failed.is_empty()
    }

    /// One line per rite, for a log a person reads days later.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let here = format!("{} · {}", self.multiverse, self.universe);
        for (rite, answer) in &self.outcome.applied {
            lines.push(format!("{here} ✔ {rite} — {answer}"));
        }
        for (rite, answer) in &self.outcome.queued {
            lines.push(format!("{here} ⋯ {rite} — {answer}"));
        }
        for (rite, error) in &self.outcome.failed {
            lines.push(format!("{here} ✘ {rite} — {error}"));
        }
        lines
    }
}

/// The host a background process is.
///
/// Everything universe-scoped is applied by [`delivery::apply`] itself, which
/// is why this looks small: what is left is the half that needs somewhere to
/// put a God, and the one rite — founding — that a host without a runtime can
/// nevertheless carry out in full.
pub struct Background<'a> {
    /// The God store these universes' Gods live in.
    pub store: PathBuf,
    /// The directory a founded God works in. A God is a workspace over a
    /// project, so this is where the host was started.
    pub cwd: PathBuf,
    /// What existed when the pass began. Gods founded during it are in
    /// `founded`, because a snapshot cannot know about them.
    pub cosmos: &'a Cosmos,
    /// The registry directory to place a founded God through. Held as a path
    /// rather than a registry because [`delivery::apply`] owns the live one
    /// while it is calling this host.
    pub registry_root: PathBuf,
    /// `(lowercased name, id)` for every God founded in this pass.
    pub founded: Vec<(String, String)>,
}

impl Background<'_> {
    fn god_root(&self, god: &str) -> Option<PathBuf> {
        let root = self.store.join(god);
        root.join("workspace.json").is_file().then_some(root)
    }

    /// Whether a window is holding this God open. The snapshot is what a
    /// window writes when it takes one up, so it is also the lock: two
    /// writers on one workspace file is the one thing this must not cause.
    fn is_open(&self, god: &str) -> bool {
        self.cosmos
            .gods
            .iter()
            .any(|candidate| candidate.id == god && candidate.open)
    }

    /// Apply a rite straight to a closed God's workspace, or `None` when it is
    /// not one of the lifecycle rites this host can perform.
    fn write_through(&self, root: &Path, rite: &Rite) -> Option<Result<String, String>> {
        write_through(root, rite)
    }
}

/// Apply a rite straight to a God's workspace whose lock the caller holds, or
/// `None` when it is not one of the lifecycle rites a host can perform.
pub(crate) fn write_through(root: &Path, rite: &Rite) -> Option<Result<String, String>> {
    match rite {
        Rite::Invoke {
            name,
            role,
            under,
            model,
            domain,
            ..
        } => Some(crate::workspace::invoke(
            root, name, role, under, model, domain,
        )),
        Rite::Charge { being, message, .. } => {
            Some(crate::workspace::charge(root, being, message))
        }
        Rite::Bind { a, b, .. } => Some(crate::workspace::bind(root, a, b)),
        Rite::Consecrate { being, vigil, .. } => Some(crate::workspace::consecrate(
            root,
            being,
            vigil.every,
            &vigil.charge,
        )),
        Rite::Attune { being, model, .. } => Some(crate::workspace::attune(root, being, model)),
        Rite::Resume { being, .. } => Some(crate::workspace::resume(root, being)),
        _ => None,
    }
}

impl Host for Background<'_> {
    fn god_rite(&mut self, god: &str, rite: &Rite) -> Result<Landing, String> {
        let Some(root) = self.god_root(god) else {
            // A rite for a God that does not exist is dropped here rather than
            // put back: the inbox it came from is the one this host drains, so
            // re-queueing it would carry the same dead rite around forever, one
            // pass at a time, for as long as the machine is on.
            return Err(format!("no God {god} in this store — the rite was dropped"));
        };
        // Unmaking is the one God-scoped rite that needs no runtime: it is a
        // directory and a membership, and `unmake_god` refuses one a window is
        // holding open. Left in an inbox it would be lost, because no host
        // drains an `unmake` out of one.
        if matches!(rite, Rite::Unmake { .. }) {
            crate::unmake_god(&self.store, god)?;
            return Ok(Landing::done("unmade, with everything in it"));
        }
        // Accepted work, including resuming an inactive being, does not need
        // a window. Hold the same writer lock as the visual host throughout
        // the edit; a snapshot alone cannot exclude a newly opened window.
        if !self.is_open(god) {
            if let Ok(_lock) = crate::workspace::Lock::acquire(&root) {
                if let Some(landed) = self.write_through(&root, rite) {
                    return landed.map(Landing::done);
                }
            }
        }
        delivery::post(
            &root.join("universe").join("inbox"),
            std::slice::from_ref(rite),
        )?;
        let name = self
            .cosmos
            .gods
            .iter()
            .find(|candidate| candidate.id == god)
            .map_or_else(|| god.to_string(), |found| found.name.clone());
        Ok(Landing::waiting(format!(
            "queued for {name} — it applies when that God is open"
        )))
    }

    fn found(
        &mut self,
        universe: &Universe,
        name: &str,
        objective: &str,
    ) -> Result<Landing, String> {
        // Converges like every rite, and for the loudest reason in the system:
        // a God is a workspace with a lock and a budget, so a founding that ran
        // twice would be two of them answering the same objective.
        if let Some(id) = self.founded(universe, name) {
            return Ok(Landing::done(format!(
                "{name} already lives in {} ({id})",
                universe.name
            )));
        }
        let id = found_god(&self.store, &self.cwd, name)?;
        let registry = Registry::open_in(&self.registry_root)?;
        crate::place(&registry, &id, universe)?;
        // The objective goes where the runtime will find it. A God that has
        // been founded but never opened is a God that has not started thinking
        // — which is the truth, and is why this reads "waits" rather than
        // "woken".
        if !objective.trim().is_empty() {
            delivery::post(
                &self.store.join(&id).join("universe").join("inbox"),
                &[Rite::Charge {
                    god: id.clone(),
                    being: "0".into(),
                    message: objective.to_string(),
                }],
            )?;
        }
        self.founded.push((name.trim().to_lowercase(), id.clone()));
        Ok(Landing::done(format!(
            "God {id} founded in {} · its objective waits in its inbox",
            universe.name
        )))
    }

    fn founded(&mut self, universe: &Universe, name: &str) -> Option<String> {
        let wanted = name.trim().to_lowercase();
        self.founded
            .iter()
            .find(|(founded, _)| *founded == wanted)
            .map(|(_, id)| id.clone())
            .or_else(|| delivery::founded_god(self.cosmos, universe, name))
    }
}

/// Write a God workspace into the store, and answer its id.
///
/// This is the one place outside a window that creates a God, so it writes
/// exactly what a window restores: `workspace.json` with agent 0 in it, that
/// agent's transcript beside it in `sessions/0.session`, and the name in
/// `meta.json`. A God missing any of the three is not a God — the Cosmos skips
/// a directory with no `workspace.json`, and a window refuses one whose agents
/// have no agent 0 — so a founding that wrote two of them would leave a
/// workspace that lists nowhere and opens nowhere.
///
/// The directory it works in is canonicalised, because a window compares the
/// saved path against the canonical one when it opens the workspace and
/// refuses the God outright if they differ.
///
/// # Errors
///
/// Returns a message when the workspace cannot be written.
pub fn found_god(store: &Path, cwd: &Path, name: &str) -> Result<String, String> {
    // An empty name is the Universe naming its own God: never "Untitled",
    // never a bare "God" in a listing.
    let name = match name.trim() {
        "" => naming::god(),
        given => given.to_string(),
    };
    let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    let id = fresh_id(store, &cwd);
    let root = store.join(&id);
    // The roles are model variables, so `KAOS_MODEL = chaos:expert` binds the
    // fresh God to the mind that role names on this machine. Read the raw
    // binding only to know whether anything was configured at all; the value
    // carried into the session is the resolved one.
    let configured = kaos_core::config::setting("KAOS_MODEL").filter(|m| !m.trim().is_empty());
    let model = match configured {
        Some(_) => kaos_agent::provider::global_model(),
        None => "claude".to_string(),
    };
    let mut session = kaos_core::sessions::Session::new(model.clone(), cwd.display().to_string());
    session.id = format!("god-{}-0-{}", stamp(), std::process::id());
    crate::atomic_write(&root.join("sessions").join("0.session"), &session.encode())?;
    let god = json!({
        "id": 0,
        // The workspace's agent 0 carries the God's name, not a placeholder —
        // this is the name every listing, ritual and chronicle shows.
        "name": name.trim(),
        "task": "Manage this KAOS workspace for the user.",
        "role": "manager",
        "manager": Value::Null,
        "status": "idle",
        "paused": false,
        "held": false,
        "queue": [],
        "batch_next_turn": false,
        "last_prompt": "",
        "think": kaos_core::config::think().label(),
        "model": model,
        "vigil": Value::Null,
        "on_vigil": false,
    });
    crate::atomic_write(
        &root.join("workspace.json"),
        &json!({
            "version": 1,
            "cwd": cwd.display().to_string(),
            "agents": [god],
            "next_agent": 1,
            "auto": true,
            "dispatch_enabled": true,
        })
        .to_string(),
    )?;
    crate::atomic_write(
        &root.join("meta.json"),
        &json!({"created": stamp(), "name": name.trim()}).to_string(),
    )?;
    Ok(id)
}

/// A directory name no God in this store has: the working directory's hash,
/// then the same with a stamp after it. The same rule a window uses, so a God
/// founded in the background and one founded in a window are named alike.
fn fresh_id(store: &Path, cwd: &Path) -> String {
    let base = cwd
        .to_string_lossy()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        });
    let base = format!("{base:016x}");
    if !store.join(&base).exists() {
        return base;
    }
    let mut n = stamp();
    loop {
        let id = format!("{base}-{n:x}");
        if !store.join(&id).exists() {
            return id;
        }
        n += 1;
    }
}

/// One pass over one universe: the work waiting in its inbox, then — when it is
/// due — whatever its genesis decides it is missing.
///
/// The genesis is evaluated after the inbox is drained and only when the drain
/// left nothing behind. A universe with work still queued is one whose hosts
/// are behind, not one that is starving, and founding into it would add a God
/// to the queue rather than empty it.
pub fn tick(
    registry: &mut Registry,
    store: &Path,
    cwd: &Path,
    universe: &Universe,
    genesis: bool,
) -> Outcome {
    tick_without_dispatch(registry, store, cwd, universe, genesis, None)
}

/// The same tick, with the charged-dispatch runs already computed — what a
/// parallel sweep hands in after running every universe's dispatches at
/// once. `None` makes this the plain tick: the dispatch is run here, at the
/// end, exactly as it always was.
pub fn tick_without_dispatch(
    registry: &mut Registry,
    store: &Path,
    cwd: &Path,
    universe: &Universe,
    genesis: bool,
    runs: Option<&Vec<delivery_dispatch::Dispatch>>,
) -> Outcome {
    let mut outcome = Outcome::default();
    let waiting = delivery::collect(&universe.inbox_dir());
    if !waiting.is_empty() {
        absorb(
            &mut outcome,
            cast(registry, store, cwd, universe, waiting, "host"),
        );
    }
    // And each God's own inbox, for the Gods of this universe that no window
    // holds open. A rite written for a God that did not exist yet waits there
    // once the God is founded, and until a host drained it the team a ritual
    // asked for appeared only if somebody later opened that God by hand.
    let homes: Vec<PathBuf> = Cosmos::read_in(store, registry)
        .in_universe(universe)
        .into_iter()
        .filter(|god| !god.open)
        .map(|god| god.root.clone())
        .collect();
    for home in homes {
        let waiting = delivery::collect(&home.join("universe").join("inbox"));
        if !waiting.is_empty() {
            absorb(
                &mut outcome,
                cast(registry, store, cwd, universe, waiting, "host"),
            );
        }
    }
    // The dispatcher's own beat: charged-but-not-started work, in Gods no
    // window holds open, is taken and run here. It rides the slow tick the
    // founding half uses — cheap enough to run every pass, and its cap spends
    // at most a few calls per pass however long the queues.
    dispatch_charged(registry, store, universe, &mut outcome, runs);
    if !genesis {
        return outcome;
    }
    evolve_programs(registry, store, universe, &mut outcome);
    let Some(source) = library::genesis(universe) else {
        return outcome;
    };
    let cosmos = Cosmos::read_in(store, registry);
    let planned = kaos_agent::inference::in_scope(&registry.root, || {
        let officiant = Officiant {
            registry,
            cosmos: &cosmos,
            universe: universe.clone(),
            god: cosmos
                .in_universe(universe)
                .first()
                .map(|god| god.id.clone())
                .unwrap_or_default(),
            by: "genesis".into(),
        };
        crate::theurgy::genesis(&source, &officiant)
    });
    match planned {
        Ok(None) => {}
        Ok(Some(casting)) if casting.rites.is_empty() => {}
        Ok(Some(casting)) => absorb(
            &mut outcome,
            cast(registry, store, cwd, universe, casting.rites, "genesis"),
        ),
        Err(error) => outcome
            .failed
            .push((format!("the genesis of {}", universe.name), error)),
    }
    outcome
}

/// Let every program Angel of the universe evolve, if it is due: its program
/// rewritten from its recent performances, adopted only when the rewrite
/// passes its rehearsal. Rides the genesis beat; each Angel evolves at most
/// once per [`crate::theurgy::evolve_every`], and only after it performed.
fn evolve_programs(registry: &Registry, store: &Path, universe: &Universe, outcome: &mut Outcome) {
    let every = crate::theurgy::evolve_every();
    if every.is_zero() {
        return;
    }
    let cosmos = Cosmos::read_in(store, registry);
    for god in cosmos.in_universe(universe) {
        for being in god.beings.iter().filter(|b| b.role == "program") {
            let mut mind = crate::theurgy::ModelMind::configured();
            if !being.model.trim().is_empty() {
                mind.model.clone_from(&being.model);
            }
            let what = format!("evolve {} in {}", being.name, god.name);
            let evolved = kaos_agent::inference::in_scope(&registry.root, || {
                crate::theurgy::evolve(&cosmos, registry, universe, god, being, &mind, every)
            });
            match evolved {
                Ok(crate::theurgy::Evolution::Resting) => {}
                Ok(crate::theurgy::Evolution::Adopted { generation, reason }) => outcome
                    .applied
                    .push((what, format!("generation {generation} · {reason}"))),
                Ok(crate::theurgy::Evolution::Rejected(why)) => {
                    outcome
                        .applied
                        .push((what, format!("kept its program · {why}")));
                }
                Err(error) => outcome.failed.push((what, error)),
            }
        }
    }
}

/// Run whatever charged work the store is waiting on, and say what it did.
///
/// One dispatch is a founding in reverse: instead of a rite creating work for
/// a being, a being's own queue is carried out. Each turn taken is recorded
/// in the being's universe's chronicle — `dispatched` when the model is
/// asked, `answered` or `failed` with what came back — so the fold shows the
/// charge being worked, not only the charge being given.
fn dispatch_charged(
    registry: &Registry,
    store: &Path,
    universe: &Universe,
    outcome: &mut Outcome,
    runs: Option<&Vec<delivery_dispatch::Dispatch>>,
) {
    let owned;
    let runs = match runs {
        Some(runs) => runs,
        None => {
            owned = delivery_dispatch::pass(registry, store, &universe.id);
            &owned
        }
    };
    for run in runs {
        let description = format!("dispatch charge for {} in {}", run.being, run.god);
        match &run.answer {
            Ok(answer) => {
                let head: String = answer.trim().lines().next().unwrap_or_default().into();
                let head = if head.chars().count() > 120 {
                    format!("{}…", head.chars().take(120).collect::<String>())
                } else {
                    head
                };
                outcome
                    .applied
                    .push((description, format!("{} answered · {}", run.model, head)));
            }
            Err(error) => {
                // The rite itself was done: the charge left the queue and its
                // failure is a `failed` fact in the chronicle, which is the
                // record of turns taken. `Outcome.failed` means a rite could
                // not be performed at all — a charge for a God nobody founded,
                // a founding the law forbids — and a mind that could not be
                // asked is not that. Counting it as a refused rite made every
                // pass over a God whose model is merely offline look broken.
                outcome
                    .applied
                    .push((description, format!("failed · {}", error)));
            }
        }
    }
}

/// Apply a list of rites as one casting, with a background host under it.
fn cast(
    registry: &mut Registry,
    store: &Path,
    cwd: &Path,
    universe: &Universe,
    rites: Vec<Rite>,
    by: &str,
) -> Outcome {
    let cosmos = Cosmos::read_in(store, registry);
    let casting = Casting {
        source: String::new(),
        universe: universe.id.clone(),
        god: String::new(),
        by: by.to_string(),
        at: stamp(),
        rites,
        steps: Vec::new(),
    };
    let mut host = Background {
        store: store.to_path_buf(),
        cwd: cwd.to_path_buf(),
        cosmos: &cosmos,
        registry_root: registry.root.clone(),
        founded: Vec::new(),
    };
    delivery::apply(registry, &casting, &mut host)
}

fn absorb(into: &mut Outcome, from: Outcome) {
    into.applied.extend(from.applied);
    into.queued.extend(from.queued);
    into.failed.extend(from.failed);
}

/// Where the scheduler keeps its place between passes.
///
/// Under `<god store>/.universe/hosts/`, beside the scope locks: the rotation
/// is the host's own bookkeeping, and a host that forgot which universe came
/// next after a restart would simply start over, which is harmless.
fn schedule_path(store: &Path) -> PathBuf {
    crate::universe_dir_in(store)
        .join("hosts")
        .join("schedule.json")
}

/// The scheduler's hand-off between passes.
///
/// A sequential host holds nothing in memory — every pass re-reads the world,
/// by the same rule as everything else here — so the rotation lives in one
/// small JSON file: the universe the NEXT pass should start from. Absent or
/// unreadable means "begin at the beginning", which is what a first pass, a
/// restarted host and a corrupted file all want.
fn read_schedule(store: &Path) -> String {
    std::fs::read_to_string(schedule_path(store))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| {
            value["next"]
                .as_str()
                .map(str::to_string)
                .filter(|next| !next.trim().is_empty())
        })
        .unwrap_or_default()
}

fn write_schedule(store: &Path, next: &str) {
    if let Some(directory) = schedule_path(store).parent() {
        let _ = std::fs::create_dir_all(directory);
    }
    let _ = crate::atomic_write(&schedule_path(store), &json!({"next": next}).to_string());
}

/// One pass over everything in scope.
///
/// Parallel is the old behaviour: every universe is tended on every pass. The
/// default — the scheduler — spends the pass on the universes from the recorded
/// hand-off onwards, and leaves the next pass a rotation advanced by exactly
/// what it did, so a scope of many universes is still walked whole, one
/// universe per pass, instead of everything at once. The rotation is by
/// multiverse and then universe, the same order `registries` and `universes`
/// yield them in, and it is kept in the `<god store>/.universe` this host
/// already owns — which is why nothing here can drift into another host's
/// round.
///
/// Within one pass, the charged-dispatch halves of the universes' ticks run
/// concurrently — they are model calls waiting on the network — while the
/// halves that write the registry (draining inboxes, founding, genesis)
/// stay serialized on this host's own rotation, which is theirs alone.
///
/// # Errors
///
/// Returns a message when the catalogue cannot be read or a named multiverse
/// does not exist. A universe that fails is reported in its own [`Pass`], not
/// here: one broken genesis does not stop the host tending the rest.
pub fn sweep(scope: &Scope, store: &Path, cwd: &Path, genesis: bool) -> Result<Vec<Pass>, String> {
    let mut passes = Vec::new();
    let mut entries: Vec<(String, Universe)> = Vec::new();
    for (name, registry) in scope.registries()? {
        for universe in scope.universes(&registry) {
            entries.push((name.clone(), universe));
        }
    }
    if scope.parallel || entries.len() <= 1 {
        // One universe is the same either way, and the scheduler has no rotation
        // to advance when there is nothing to rotate.
        let dispatched = dispatch_every(scope, store)?
            .into_iter()
            .collect::<std::collections::BTreeMap<String, Vec<delivery_dispatch::Dispatch>>>();
        for (name, universe) in entries {
            let mut registry = scope_registry(scope, &name)?;
            let outcome = tick_without_dispatch(
                &mut registry,
                store,
                cwd,
                &universe,
                genesis,
                dispatched.get(&universe.id),
            );
            passes.push(Pass {
                multiverse: name,
                universe: universe.name.clone(),
                outcome,
            });
        }
        if !scope.parallel {
            write_schedule(store, "");
        }
        breathe_every(scope, &mut passes);
        return Ok(passes);
    }
    // The scheduler. A pass runs from the hand-off to the end of the
    // rotation — so a universe founded since is reached in order rather than
    // jumped to — and never wraps: wrapping would tend the same universes
    // twice in one burst of ticks, which is the parallel behaviour wearing the
    // scheduler's clothes. What is left over — the universes this pass did not
    // reach — is exactly what the next pass owes, so the hand-off is the id of
    // the first one of those.
    // The model-call half is hoisted exactly as the parallel branch hoists it,
    // but only for the universes this pass will actually reach: every dispatch
    // is asked at once, in parallel, so one god's long turn no longer freezes
    // the universes behind it in the rotation. The registry-writing halves —
    // casts, sweeps, the schedule itself — stay serial here, exactly as the
    // scheduler's contract requires; only the network-waiting half runs wide.
    let from = read_schedule(store);
    let start = entries
        .iter()
        .position(|(_, universe)| universe.id == from)
        .unwrap_or(0);
    let next = entries
        .get(start)
        .map(|(_, universe)| universe.id.clone())
        .unwrap_or_default();
    let reached: Vec<(String, Universe)> = entries.iter().skip(start).cloned().collect();
    let dispatched: std::collections::BTreeMap<String, Vec<delivery_dispatch::Dispatch>> =
        dispatch_every(scope, store)?.into_iter().collect();
    for (name, universe) in reached {
        let mut registry = scope_registry(scope, &name)?;
        let outcome = tick_without_dispatch(
            &mut registry,
            store,
            cwd,
            &universe,
            genesis,
            dispatched.get(&universe.id),
        );
        passes.push(Pass {
            multiverse: name,
            universe: universe.name.clone(),
            outcome,
        });
    }
    write_schedule(store, &next);
    breathe_every(scope, &mut passes);
    Ok(passes)
}

/// Speak the Logos of every Pleroma in scope, keeping a generation where it
/// changed: the pass's own record of what the ecosystem now is.
fn breathe_every(scope: &Scope, passes: &mut Vec<Pass>) {
    let Ok(registries) = scope.registries() else {
        return;
    };
    for (name, registry) in registries {
        let cosmos = Cosmos::read_in(&god_store_of(&registry.root), &registry);
        let mut outcome = Outcome::default();
        match crate::logos::breathe(&name, &registry, &cosmos) {
            Ok((_, None)) => continue,
            Ok((_, Some(generation))) => outcome
                .applied
                .push(("the Logos".into(), generation.describe())),
            Err(error) => outcome.failed.push(("the Logos".into(), error)),
        }
        passes.push(Pass {
            multiverse: name,
            universe: "Logos".into(),
            outcome,
        });
    }
}

/// Ask every given universe's charged-dispatch work at once — the network
/// half of a pass — so a host can hand the answers in rather than run them
/// universe by universe. Each call opens its own multiverse's registry, which
/// is a read; the writes stay with the caller's serial loop.
fn dispatch_every(
    scope: &Scope,
    store: &Path,
) -> Result<Vec<(String, Vec<delivery_dispatch::Dispatch>)>, String> {
    // `Scope::registries` opens the multiverses this scope covers — one under
    // `--mv`, or, over everything, every multiverse whose world is actually on
    // disk, so a dissolved world is never rebuilt by the sweep. When the scope
    // covers one multiverse the caller's store is the store; the dispatches
    // are still handed back for every universe the caller will tick, because
    // its serial loop consumes runs by universe id and `pass_with`'s within
    // filter gives every out-of-scope universe an empty answer. A scope over
    // everything may cross multiverses living in different stores, so each
    // registry there answers with its own — the layout rule `god_store_of`
    // has always applied.
    let registries: Vec<(Registry, std::path::PathBuf)> = match &scope.multiverse {
        Some(_) => scope
            .registries()?
            .into_iter()
            .map(|(_, registry)| (registry, store.to_path_buf()))
            .collect(),
        None => scope
            .registries()?
            .into_iter()
            .map(|(_, registry)| {
                let its_store = god_store_of(&registry.root);
                (registry, its_store)
            })
            .collect(),
    };
    registries
        .par_iter()
        .flat_map(|(registry, its_store): &(Registry, std::path::PathBuf)| {
            registry.all().into_par_iter().map(move |universe| {
                let runs = delivery_dispatch::pass(registry, its_store, &universe.id);
                Ok((universe.id.clone(), runs))
            })
        })
        .collect()
}

/// The registry of one multiverse this scope covers, for a scheduler pass that
/// tends one universe at a time. Only ever asked for a multiverse
/// `registries` has already yielded, so it re-opens the same file the
/// listing pass read.
fn scope_registry(scope: &Scope, multiverse: &str) -> Result<Registry, String> {
    scope
        .registries()?
        .into_iter()
        .find(|(name, _)| name == multiverse)
        .map(|(_, registry)| registry)
        .ok_or_else(|| format!("the multiverse {multiverse} is no longer in the catalogue"))
}

/// Claim a scope for this process, and hold it for as long as the file is kept.
///
/// [`conflicting`] is the question a person's command answers with a message;
/// this is the one the operating system answers, and it is the one that holds
/// when a host is killed rather than stopped — the lock goes with the process,
/// so nothing has to be cleaned up afterwards. One file per scope, so two hosts
/// tending different universes are not each other's problem.
///
/// # Errors
///
/// Returns a message when another host already holds this scope, or when the
/// lock file cannot be created.
pub fn hold(store: &Path, scope: &Scope) -> Result<std::fs::File, String> {
    let directory = crate::universe_dir_in(store).join("hosts");
    std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join(format!("{}.lock", lock_name(scope))))
        .map_err(|e| e.to_string())?;
    kaos_core::processes::try_lock(&file).map_err(|_| {
        format!(
            "a background host is already running for {}",
            scope.describe()
        )
    })?;
    Ok(file)
}

/// A filename for a scope: the selectors, with anything that is not a plain
/// word turned into `-`, so a universe called "Far Shore / 2" cannot name a
/// file outside the directory it belongs in.
fn lock_name(scope: &Scope) -> String {
    let mut name = String::from("host");
    for (flag, selector) in [("mv", &scope.multiverse), ("in", &scope.universe)] {
        if let Some(selector) = selector {
            name.push('-');
            name.push_str(flag);
            name.push('-');
            name.extend(selector.trim().to_lowercase().chars().map(|letter| {
                if letter.is_ascii_alphanumeric() {
                    letter
                } else {
                    '-'
                }
            }));
        }
    }
    name
}

/// Run until the process is stopped, telling `say` what happened.
///
/// The loop is deliberately dull: a pass, a report of whatever it did, a sleep.
/// Nothing is held between passes — the registry, the Cosmos and the inboxes
/// are all re-read — so a host that has been running for a week sees exactly
/// what a host started a second ago sees, including universes created since.
///
/// # Errors
///
/// Returns a message when the store is already held by another host, or when
/// the first pass cannot resolve the scope. A failure inside a universe is
/// reported through `say` and the host keeps going.
pub fn serve(
    scope: &Scope,
    store: &Path,
    cwd: &Path,
    every: Duration,
    mut say: impl FnMut(&str),
) -> Result<(), String> {
    if let Some(other) = conflicting(scope) {
        return Err(format!(
            "a background host ({}) is already tending {} — stop it first",
            other.id,
            Scope::of(&other.argv).describe()
        ));
    }
    let _held = hold(store, scope)?;
    // Resolved once before the loop so a mistyped `--mv` is a message on the
    // terminal that started it rather than a line in a log nobody opened.
    scope.registries()?;
    say(&format!(
        "universe host · {} · every {}s · {} · founding into {}",
        scope.describe(),
        every.as_secs(),
        scope.mode(),
        cwd.display()
    ));
    let mut genesis_at: Option<Instant> = None;
    loop {
        // Read before the pass, so a wake that lands during it (a rite applied,
        // a worker's report waking its manager) starts the next pass at once.
        let seen = std::fs::read_to_string(wake_path(store)).unwrap_or_default();
        let genesis =
            genesis_at.is_none_or(|last| last.elapsed() >= Duration::from_secs(GENESIS_EVERY));
        if genesis {
            genesis_at = Some(Instant::now());
        }
        match sweep(scope, store, cwd, genesis) {
            Ok(passes) => {
                for line in passes
                    .iter()
                    .filter(|pass| !pass.quiet())
                    .flat_map(Pass::lines)
                {
                    say(&line);
                }
            }
            Err(error) => say(&format!("the host could not read the multiverse: {error}")),
        }
        rest(store, every, &seen);
    }
}

/// Where an apply tells a sleeping host that there is work.
pub(crate) fn wake_path(store: &Path) -> PathBuf {
    crate::universe_dir_in(store).join("hosts").join("wake")
}

/// Wake the host tending `store` so accepted rites start now, not after its
/// sleep. A host that is not running loses nothing: the next one reads the
/// same queues.
pub fn wake(store: &Path) {
    let path = wake_path(store);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, crate::stamp().to_string());
}

/// Sleep between passes, ending early when [`wake`] is called.
///
/// The sleep was unconditional, so a rite applied just after a pass waited
/// the whole interval before its charge was even looked at. Polled rather than
/// watched: a stat every quarter second is nothing beside a model turn, and
/// it needs no platform API.
fn rest(store: &Path, every: Duration, seen: &str) {
    let path = wake_path(store);
    let began = Instant::now();
    while began.elapsed() < every {
        if std::fs::read_to_string(&path).unwrap_or_default() != seen {
            return;
        }
        std::thread::sleep(Duration::from_millis(250).min(every));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "kaos-host-{label}-{}-{}",
            std::process::id(),
            stamp()
        ));
        std::fs::create_dir_all(root.join("god")).unwrap();
        root
    }

    #[test]
    fn a_paused_multiverse_is_not_dispatched_by_a_running_host() {
        let project = scratch("paused-multiverse");
        let root = crate::root::Root::Project(project.clone());
        root.scoped(|| {
            let store = root.god_store();
            std::fs::create_dir_all(&store).unwrap();
            let mut catalog = Catalog::open_in(&crate::universe_dir_in(&store)).unwrap();
            let multiverse = catalog.open_one();
            let scope = Scope {
                multiverse: Some(multiverse.id.clone()),
                universe: None,
                parallel: false,
            };
            assert_eq!(scope.registries().unwrap().len(), 1);
            catalog.pause(&multiverse).unwrap();
            assert!(
                scope.registries().unwrap().is_empty(),
                "an already-running host must observe the stop state"
            );
        });
        let _ = std::fs::remove_dir_all(project);
    }

    /// The whole promise of a background host, in one pass: a founding left by
    /// a terminal becomes a God that exists, belongs to the universe, and has
    /// its objective waiting where a runtime will find it.
    #[test]
    fn a_founding_left_in_a_universe_inbox_is_carried_out_with_no_window_open() {
        let root = scratch("founding");
        let store = root.join("god");
        let mut registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let origin = registry.active();
        delivery::post(
            &origin.inbox_dir(),
            &[Rite::Found {
                universe: origin.id.clone(),
                name: "Ledger".into(),
                objective: "Keep the books.".into(),
                by: "terminal".into(),
            }],
        )
        .unwrap();

        // The dispatch this test provokes must never consult a real model.
        // Without a pin, the founded God's mind falls back through
        // `config::setting("KAOS_MODEL")` to the machine's persistent config —
        // a real billed turn under ambient credentials, which once burned 1M+
        // tokens here. `sim` is the honest pin: `consult` short-circuits
        // `Kind::Simulated` offline with a deterministic Err, no network and
        // no luck involved (the old `debug:noop` only "worked" by failing a
        // network call fast). Env is saved and restored because the tests of
        // one crate share one process, after the auth.rs convention.
        let had_model = std::env::var("KAOS_MODEL").ok();
        std::env::set_var("KAOS_MODEL", "sim");
        let outcome = tick(&mut registry, &store, &root, &origin, false);
        assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
        // The founding, the charge of its objective, and — with the `api`
        // feature on — the first dispatch of that objective, all in one pass.
        // A failed dispatch is recorded in `applied`, not `failed`, so the
        // offline Err still satisfies every assertion below.
        assert!(
            !outcome.applied.is_empty() && outcome.applied.len() <= 3,
            "the founding happened here, then the charge, then the turn: {:?}",
            outcome.applied
        );
        assert!(
            outcome
                .applied
                .iter()
                .any(|(rite, _)| rite.starts_with("enthrone archon")),
            "the founding is the first thing that happened: {:?}",
            outcome.applied
        );

        let cosmos = Cosmos::read_in(&store, &registry);
        let god = delivery::founded_god(&cosmos, &origin, "Ledger").expect("the God exists");
        assert_eq!(origin.members(), vec![god.clone()], "and belongs to origin");
        // The objective was charged and the write-through took it straight into
        // the being's queue rather than parking it in an inbox.
        assert!(
            delivery::collect(&store.join(&god).join("universe").join("inbox")).is_empty(),
            "the objective did not wait in an inbox — it was taken"
        );
        match had_model {
            Some(v) => std::env::set_var("KAOS_MODEL", v),
            None => std::env::remove_var("KAOS_MODEL"),
        }
        std::fs::remove_dir_all(&root).ok();
    }

    /// A God-scoped rite is forwarded, never performed and never lost — and a
    /// rite for a God that does not exist is dropped rather than carried around
    /// by every pass for the rest of the machine's life.
    #[test]
    fn work_that_needs_a_runtime_is_forwarded_and_work_for_nobody_is_dropped() {
        let root = scratch("forward");
        let store = root.join("god");
        let mut registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let origin = registry.active();
        // Pin BEFORE the founding: `found_god` bakes the God's mind from
        // `KAOS_MODEL` (via the machine's persistent config when the env is
        // silent), and the charge below dispatches with the mind recorded at
        // founding — a pin placed only around `tick` arrives too late and the
        // test burns a real billed turn. Same saved/restored convention.
        let had_model = std::env::var("KAOS_MODEL").ok();
        std::env::set_var("KAOS_MODEL", "sim");
        let god = found_god(&store, &root, "Ledger").unwrap();
        crate::place(&registry, &god, &origin).unwrap();
        delivery::post(
            &origin.inbox_dir(),
            &[
                Rite::Charge {
                    god: god.clone(),
                    being: "0".into(),
                    message: "Close the month.".into(),
                },
                Rite::Charge {
                    god: "name:Nobody".into(),
                    being: "0".into(),
                    message: "Answer from beyond.".into(),
                },
            ],
        )
        .unwrap();

        let outcome = tick(&mut registry, &store, &root, &origin, false);
        // The charge for the real God is written straight through — the host's
        // own to do, with no window open — and the charge for a God nobody
        // founded is dropped, never carried around by every pass.
        assert_eq!(
            outcome.queued.len(),
            0,
            "nothing queues with no window open"
        );
        assert_eq!(
            outcome.applied.len(),
            2,
            "the real God's charge was taken and dispatched"
        );
        assert_eq!(
            outcome.failed.len(),
            1,
            "the charge for a God nobody founded"
        );
        assert!(
            delivery::collect(&origin.inbox_dir()).is_empty(),
            "and nothing is left to be picked up again next pass"
        );
        match had_model {
            Some(v) => std::env::set_var("KAOS_MODEL", v),
            None => std::env::remove_var("KAOS_MODEL"),
        }
        std::fs::remove_dir_all(&root).ok();
    }

    /// Founding converges across passes: a genesis whose gate is still open
    /// when its own answer exists must not build a second workspace.
    #[test]
    fn founding_the_same_god_twice_answers_with_the_first_one() {
        let root = scratch("converge");
        let store = root.join("god");
        let registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let origin = registry.active();
        let cosmos = Cosmos::read_in(&store, &registry);
        let mut host = Background {
            store: store.clone(),
            cwd: root.clone(),
            cosmos: &cosmos,
            registry_root: registry.root.clone(),
            founded: Vec::new(),
        };
        let first = host.found(&origin, "Warden", "Watch the build.").unwrap();
        let again = host.found(&origin, "Warden", "Watch the build.").unwrap();
        assert!(first.here && again.here);
        assert!(again.message.contains("already lives"), "{}", again.message);
        assert_eq!(
            std::fs::read_dir(&store)
                .unwrap()
                .filter_map(Result::ok)
                .filter(|entry| entry.path().join("workspace.json").is_file())
                .count(),
            1,
            "one workspace, however many times the rite ran"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    /// A surface asking "is this universe already being hosted?" reads the
    /// answer off the processes, so the words a host was started with have to
    /// come back as the scope they named.
    #[test]
    fn a_running_hosts_command_line_reads_back_as_the_scope_it_tends() {
        let everything = Scope::default();
        let sandbox = Scope {
            parallel: false,
            multiverse: Some("Primordial".into()),
            universe: Some("sandbox".into()),
        };
        for scope in [&everything, &sandbox] {
            assert_eq!(
                Scope::of(&argv(scope, Duration::from_secs(EVERY))),
                *scope,
                "the argv a host is started with is the scope it reads back as"
            );
        }
        assert!(
            everything.covers(("primordial", "Primordial"), ("sandbox", "Sandbox")),
            "a host with no scope tends everything"
        );
        assert!(
            sandbox.covers(("primordial", "Primordial"), ("sandbox", "Sandbox")),
            "by name or by id, whichever was typed"
        );
        assert!(
            !sandbox.covers(("primordial", "Primordial"), ("origin", "Origin")),
            "and nothing it was not started for"
        );
        assert!(sandbox.is_one_universe() && !everything.is_one_universe());
    }

    /// A scope belongs to one host at a time — and two hosts tending different
    /// universes are not each other's problem.
    #[test]
    fn a_second_host_over_the_same_scope_is_refused_and_a_disjoint_one_is_not() {
        let root = scratch("hold");
        let store = root.join("god");
        let here = Scope {
            parallel: false,
            multiverse: Some("primordial".into()),
            universe: Some("sandbox".into()),
        };
        let elsewhere = Scope {
            parallel: false,
            multiverse: Some("primordial".into()),
            universe: Some("origin".into()),
        };
        let held = hold(&store, &here).unwrap();
        assert!(hold(&store, &here).is_err(), "one host per scope");
        let other = hold(&store, &elsewhere).expect("another universe is another host's to tend");
        assert!(
            here.overlaps(&Scope::default()),
            "everything covers something"
        );
        assert!(!here.overlaps(&elsewhere), "two universes are disjoint");
        drop((held, other));
        assert!(
            hold(&store, &here).is_ok(),
            "and the lock goes with the process"
        );
        std::fs::remove_dir_all(&root).ok();
    }
}
