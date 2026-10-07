//! What exists: every God, every being inside it, read from the store.
//!
//! A snapshot, never a lock. The visual editor holds a God's workspace open
//! and writes it; this reads the same `workspace.json` and never writes one.
//! That asymmetry is deliberate — a terminal command can always describe the
//! Universe, even while the window is running it, and can never corrupt a live
//! workspace by racing it. Changes go through [`crate::rite`] instead.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::universes::{Registry, Universe};
use crate::vigil::Vigil;

/// The small, derived part of a God workspace needed by listings and the
/// Multiverse. A mature workspace can contain tens of megabytes of immutable
/// control and message history; none of that is needed to draw its household
/// or add up its tokens.
const SNAPSHOT: &str = "cosmos-snapshot.json";

fn file_stamp(path: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((meta.len(), u64::try_from(modified).unwrap_or(u64::MAX)))
}

fn projection(state: &Value) -> Value {
    serde_json::json!({
        "cwd": state["cwd"],
        "agents": state["agents"],
        "network": { "links": state["network"]["links"] },
        "programs": state["programs"],
        "auto": state["auto"],
    })
}

/// Refresh the derived, bounded snapshot after writing `workspace.json`.
///
/// Writers call this with the state already in memory. Readers also repair a
/// missing/stale snapshot once, so workspaces made by older Kaos builds stop
/// paying for their complete history on every catalogue recount.
pub fn write_snapshot(root: &Path, state: &Value) -> Result<(), String> {
    let sheet = root.join("workspace.json");
    let (len, modified) = file_stamp(&sheet)
        .ok_or_else(|| format!("could not inspect {} after writing it", sheet.display()))?;
    let value = serde_json::json!({
        "version": 1,
        "source": { "len": len, "modified": modified },
        "workspace": projection(state),
    });
    crate::atomic_write(&root.join(SNAPSHOT), &value.to_string())
}

/// Read only what the Cosmos uses, preferring a snapshot that proves which
/// exact workspace bytes it describes.
pub(crate) fn read_projection(root: &Path) -> Option<Value> {
    let sheet = root.join("workspace.json");
    let (len, modified) = file_stamp(&sheet)?;
    if let Ok(text) = std::fs::read_to_string(root.join(SNAPSHOT)) {
        if let Ok(snapshot) = serde_json::from_str::<Value>(&text) {
            if snapshot["source"]["len"].as_u64() == Some(len)
                && snapshot["source"]["modified"].as_u64() == Some(modified)
            {
                return Some(snapshot["workspace"].clone());
            }
        }
    }
    let state: Value = serde_json::from_str(&std::fs::read_to_string(&sheet).ok()?).ok()?;
    // This is a cache, not source of truth: an unwritable old workspace still
    // reads correctly, it merely misses the optimisation until a writer saves.
    let _ = write_snapshot(root, &state);
    Some(projection(&state))
}

/// One agent inside a God: a worker, a subordinate manager, or the God itself.
#[derive(Clone, Debug)]
pub struct Being {
    pub id: u64,
    pub name: String,
    /// `manager` or `worker`.
    pub role: String,
    /// The being that manages this one; `None` only for agent 0.
    pub manager: Option<u64>,
    pub task: String,
    pub status: String,
    pub model: String,
    pub paused: bool,
    pub held: bool,
    pub queued: usize,
    /// Present when the being is permanent.
    pub vigil: Option<Vigil>,
    /// What this being has spent over every turn it has taken, in and out.
    ///
    /// Written by whichever host ran the turns — a being's work happens in a
    /// child process, so no counter in THIS process ever saw it — and read
    /// here so a God can be priced from its files alone. Zero means either a
    /// being that has not worked or one whose turns ran on a backend that
    /// reports no usage; `calls` tells the two apart.
    pub tokens: kaos_core::tokens::Usage,
}

impl Being {
    fn restored(value: &Value) -> Option<Self> {
        Some(Self {
            id: value["id"].as_u64()?,
            name: value["name"].as_str().unwrap_or("unnamed").to_string(),
            role: value["role"].as_str().unwrap_or("worker").to_string(),
            manager: value["manager"].as_u64(),
            task: value["task"].as_str().unwrap_or_default().to_string(),
            status: value["status"].as_str().unwrap_or("idle").to_string(),
            model: value["model"]
                .as_str()
                .or(value["session"]["model"].as_str())
                .unwrap_or_default()
                .to_string(),
            paused: value["paused"].as_bool().unwrap_or(false),
            held: value["held"].as_bool().unwrap_or(false),
            queued: value["queue"].as_array().map_or(0, Vec::len),
            vigil: Vigil::restored(&value["vigil"]),
            tokens: tokens_restored(&value["tokens"]),
        })
    }

    /// Whether this being is doing or about to do something.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.queued > 0
            || matches!(
                self.status.as_str(),
                "running" | "queued" | "awaiting confirmation"
            )
    }
}

/// Read one being's spending back out of a saved workspace.
///
/// Absent — a workspace written before beings were priced, or a God that has
/// never run — is an honest zero rather than a refusal: the rest of the being
/// is still readable, and a God listing that failed because one household
/// predates a field would be a worse answer than one that says it spent
/// nothing yet.
#[must_use]
pub fn tokens_restored(value: &Value) -> kaos_core::tokens::Usage {
    let field = |name: &str| value[name].as_u64().unwrap_or(0);
    kaos_core::tokens::Usage {
        prompt: field("in"),
        output: field("out"),
        calls: field("calls"),
        cached: field("cached"),
        written: 0,
    }
}

/// What one God has spent, read from its workspace file and nothing else.
///
/// For a caller that has a God's id and wants only its cost — a universe
/// listing summing its members — rather than the whole household decoded.
#[must_use]
pub fn tokens_of(root: &Path) -> kaos_core::tokens::Usage {
    use std::sync::{Mutex, OnceLock};
    /// What each workspace was worth, against the bytes and the time it was
    /// read at. Every listing in the system rolls these up — a universe's
    /// state, a multiverse's, the ladder, the tree — and each roll-up asks
    /// once per God. Decoding a whole household to add three numbers is the
    /// single most expensive thing a quiet store does, and a workspace that
    /// has not been written since it was last added up cannot have changed
    /// what it is worth. So the answer is kept, exactly as the chronicle keeps
    /// its line counts, and a quiet God costs one `stat`.
    type Counted =
        std::collections::HashMap<PathBuf, (u64, std::time::SystemTime, kaos_core::tokens::Usage)>;
    static SEEN: OnceLock<Mutex<Counted>> = OnceLock::new();
    let seen = SEEN.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    let sheet = root.join("workspace.json");
    let stamp = std::fs::metadata(&sheet)
        .ok()
        .map(|meta| (meta.len(), meta.modified().unwrap_or(std::time::UNIX_EPOCH)));
    let Some((size, modified)) = stamp else {
        return kaos_core::tokens::Usage::default();
    };
    let mut known = seen
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((at, time, usage)) = known.get(&sheet) {
        if *at == size && *time == modified {
            return *usage;
        }
    }
    let Some(state) = read_projection(root) else {
        return kaos_core::tokens::Usage::default();
    };
    let usage = state["agents"]
        .as_array()
        .map(|agents| {
            agents
                .iter()
                .fold(kaos_core::tokens::Usage::default(), |total, agent| {
                    total + tokens_restored(&agent["tokens"])
                })
        })
        .unwrap_or_default();
    known.insert(sheet, (size, modified, usage));
    usage
}

/// One God workspace: the top-level being and its whole household.
#[derive(Clone, Debug)]
pub struct God {
    /// The directory name, which is how every rite addresses it.
    pub id: String,
    pub name: String,
    pub root: PathBuf,
    pub cwd: PathBuf,
    /// The universe it belongs to.
    pub universe: String,
    pub beings: Vec<Being>,
    /// Peer links between beings, `(lower, higher)`.
    pub links: Vec<(u64, u64)>,
    /// Program titles, newest last.
    pub programs: Vec<String>,
    pub auto: bool,
    /// Whether some window holds the workspace right now.
    pub open: bool,
    pub updated: u64,
}

impl God {
    /// Find a being by id, by name, or by a case-insensitive name prefix.
    #[must_use]
    pub fn being(&self, selector: &str) -> Option<&Being> {
        let selector = selector.trim();
        if let Ok(id) = selector.parse::<u64>() {
            return self.beings.iter().find(|being| being.id == id);
        }
        let lowered = selector.to_lowercase();
        self.beings
            .iter()
            .find(|being| being.name.to_lowercase() == lowered)
            .or_else(|| {
                self.beings
                    .iter()
                    .find(|being| being.name.to_lowercase().starts_with(&lowered))
            })
    }

    /// The beings reporting to `id`.
    #[must_use]
    pub fn reports(&self, id: u64) -> Vec<&Being> {
        self.beings
            .iter()
            .filter(|being| being.manager == Some(id))
            .collect()
    }

    /// The permanent beings.
    #[must_use]
    pub fn vigilant(&self) -> Vec<&Being> {
        self.beings
            .iter()
            .filter(|being| being.vigil.is_some())
            .collect()
    }

    #[must_use]
    pub fn active(&self) -> usize {
        self.beings.iter().filter(|being| being.busy()).count()
    }

    /// What this whole household has spent, in and out.
    ///
    /// The sum over beings rather than a figure of its own, so it can never
    /// disagree with the beings it is made of: a God's cost IS its household's
    /// cost, and there is nothing else in a workspace that spends.
    #[must_use]
    pub fn tokens(&self) -> kaos_core::tokens::Usage {
        self.beings
            .iter()
            .fold(kaos_core::tokens::Usage::default(), |total, being| {
                total + being.tokens
            })
    }

    fn read(root: &Path, universe: &str) -> Option<Self> {
        let path = root.join("workspace.json");
        let state = read_projection(root)?;
        let meta: Value = std::fs::read_to_string(root.join("meta.json"))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or(Value::Null);
        let updated = std::fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |since| since.as_millis() as u64);
        Some(Self {
            id: root.file_name()?.to_string_lossy().into_owned(),
            // A workspace that predates naming still reads as a proper noun —
            // the same one in every listing, derived from its id — never an
            // "Untitled".
            name: meta["name"]
                .as_str()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map_or_else(
                    || {
                        let id = root.file_name()?.to_string_lossy().into_owned();
                        Some(crate::naming::for_id(&id))
                    },
                    |name| Some(name.to_string()),
                )
                .unwrap_or_default(),
            root: root.to_path_buf(),
            cwd: PathBuf::from(state["cwd"].as_str().unwrap_or_default()),
            universe: universe.to_string(),
            beings: state["agents"]
                .as_array()
                .map(|agents| agents.iter().filter_map(Being::restored).collect())
                .unwrap_or_default(),
            links: state["network"]["links"]
                .as_array()
                .map(|links| {
                    links
                        .iter()
                        .filter_map(|link| Some((link[0].as_u64()?, link[1].as_u64()?)))
                        .collect()
                })
                .unwrap_or_default(),
            programs: state["programs"]
                .as_array()
                .map(|programs| {
                    programs
                        .iter()
                        .filter_map(|program| {
                            program["revisions"].as_array()?.last()?["title"]
                                .as_str()
                                .map(str::to_string)
                        })
                        .collect()
                })
                .unwrap_or_default(),
            auto: state["auto"].as_bool().unwrap_or(true),
            open: locked(root),
            updated,
        })
    }
}

/// What a God was read from: how big each of its two files was, and when each
/// was last written.
///
/// Both, not just the time: a filesystem's write time has a granularity, and
/// two writes inside one tick of it are one time. A God whose household
/// changed would then read as a God that had not moved, and the window would
/// go on showing the turn before. The bytes settle almost every such pair, and
/// they cost nothing — the same `stat` answers for both.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stamp {
    sheet: (u64, std::time::SystemTime),
    named: (u64, std::time::SystemTime),
}

impl Stamp {
    /// The stamp of the two files a God is read from.
    #[must_use]
    pub fn of(root: &Path) -> Self {
        let at = |file: PathBuf| {
            std::fs::metadata(file).map_or((0, std::time::UNIX_EPOCH), |meta| {
                (meta.len(), meta.modified().unwrap_or(std::time::UNIX_EPOCH))
            })
        };
        Self {
            sheet: at(root.join("workspace.json")),
            named: at(root.join("meta.json")),
        }
    }
}

/// Every God as last read, against the stamp it was read at. A workspace that
/// has not been touched since costs one `stat` rather than a decode, and a
/// God that has not moved is shared out of the cache rather than copied.
pub type GodCache = BTreeMap<PathBuf, (Stamp, std::sync::Arc<God>)>;

/// Whether a window, in this or another process, holds that workspace.
#[must_use]
pub fn locked(root: &Path) -> bool {
    let Ok(file) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(root.join("workspace.lock"))
    else {
        return false;
    };
    match file.try_lock() {
        Ok(()) => {
            let _ = file.unlock();
            false
        }
        Err(_) => true,
    }
}

/// Every God there is, with the universe each belongs to.
pub struct Cosmos {
    pub store: PathBuf,
    /// Shared rather than owned. A cosmos is read again on every beat of every
    /// window watching the store, and a God is a whole household: copying a
    /// thousand of them to learn that none of them moved is the largest thing
    /// a quiet store used to do. A God that has not been rewritten is handed
    /// out, not copied.
    pub gods: Vec<std::sync::Arc<God>>,
}

impl Cosmos {
    /// Read the whole multiverse.
    #[must_use]
    pub fn read(registry: &Registry) -> Self {
        Self::read_in(&crate::god_store(), registry)
    }

    /// Read a specific God store, which is how the tests get a scratch one.
    #[must_use]
    pub fn read_in(store: &Path, registry: &Registry) -> Self {
        let mut gone = std::collections::BTreeMap::new();
        Self::walk(store, registry, &mut gone)
    }

    /// Read a specific God store again, reusing every God whose files have not
    /// changed since the last read.
    ///
    /// A place that watches the store — the Multiverse, twice a second — does
    /// not need a hundred workspaces decoded to learn that none of them moved.
    /// A hit costs one `stat`; the two things a workspace cannot answer for
    /// itself, which universe the God is placed in and whether a window holds
    /// it, are refreshed from the registry and the lock either way.
    #[must_use]
    pub fn read_cached(store: &Path, registry: &Registry, cache: &mut GodCache) -> Self {
        Self::walk(store, registry, cache)
    }

    /// Whether the store is exactly as `cache` last answered for it.
    ///
    /// True when every God's two files are as they were, each is placed where
    /// it was, the same windows hold the same workspaces, and none has come or
    /// gone. That is what a store looks like almost every time it is asked — a
    /// beat is twice a second and a God is not rewritten twice a second — and
    /// a caller that learns it by reading the whole cosmos has copied every
    /// household in the store to arrive at what it already had. Asking first
    /// costs the `stat` sweep a cached read does anyway, so nothing is read
    /// twice to answer it.
    #[must_use]
    pub fn unmoved(store: &Path, registry: &Registry, cache: &GodCache) -> bool {
        let placements = registry.placements();
        let origin = crate::universes::ORIGIN.to_string();
        let Ok(entries) = std::fs::read_dir(store) else {
            return cache.is_empty();
        };
        let mut seen = 0usize;
        for path in entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && valid_id(path))
        {
            let Some(id) = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                return false;
            };
            let stamp = Stamp::of(&path);
            let Some((seen_at, known)) = cache.get(&path) else {
                return false;
            };
            if *seen_at != stamp
                || known.id != id
                || known.universe != *placements.get(&id).unwrap_or(&origin)
                || known.open != locked(&path)
            {
                return false;
            }
            seen += 1;
        }
        seen == cache.len()
    }

    fn walk(store: &Path, registry: &Registry, cache: &mut GodCache) -> Self {
        let placements = registry.placements();
        let origin = crate::universes::ORIGIN.to_string();
        let mut gods: Vec<std::sync::Arc<God>> = std::fs::read_dir(store)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.path())
                    .filter(|path| path.is_dir() && valid_id(path))
                    .filter_map(|path| {
                        let id = path.file_name()?.to_string_lossy().into_owned();
                        let universe = placements.get(&id).unwrap_or(&origin).clone();
                        // Both files a God is read from: `workspace.json` holds
                        // the household and `meta.json` its name, and a rename
                        // touches only the second.
                        let stamp = Stamp::of(&path);
                        // A hit keeps the cache exactly as it answers, rather
                        // than as it was decoded: the two things a workspace
                        // cannot answer for itself are written back into it,
                        // so [`Cosmos::unmoved`] can ask the cache whether
                        // anything moved and be right about a God that was
                        // placed elsewhere or opened in a window. Writing them
                        // back is also what makes the sharing pay — a God only
                        // has to be copied when one of them actually changed.
                        let open = locked(&path);
                        let hit = cache.get_mut(&path).and_then(|(seen, known)| {
                            (*seen == stamp && known.id == id).then(|| {
                                if known.universe != universe || known.open != open {
                                    let fresh = std::sync::Arc::make_mut(known);
                                    fresh.universe.clone_from(&universe);
                                    fresh.open = open;
                                }
                                known.clone()
                            })
                        });
                        if let Some(god) = hit {
                            return Some(god);
                        }
                        let god = std::sync::Arc::new(God::read(&path, &universe)?);
                        cache.insert(path.clone(), (stamp, god.clone()));
                        Some(god)
                    })
                    .collect()
            })
            .unwrap_or_default();
        gods.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id)));
        // A God that is gone is not kept alive by the cache. Asked of the
        // whole list per entry, that sweep is the square of the store — a
        // thousand Gods is a million path comparisons, twice a second, to
        // answer a question that is almost always "all of them". The live
        // roots are gathered once and asked as a set instead.
        let live: std::collections::HashSet<&Path> =
            gods.iter().map(|god| god.root.as_path()).collect();
        cache.retain(|path, _| live.contains(path.as_path()));
        Self {
            store: store.to_path_buf(),
            gods,
        }
    }

    /// The Gods of one universe.
    #[must_use]
    pub fn in_universe<'a>(&'a self, universe: &Universe) -> Vec<&'a God> {
        self.gods
            .iter()
            .map(std::sync::Arc::as_ref)
            .filter(|god| god.universe == universe.id)
            .collect()
    }

    /// Resolve what a person typed into one God: an id, a name, a prefix, or
    /// empty for the most recently used God of `universe`.
    ///
    /// # Errors
    ///
    /// Returns a message when nothing matches or a prefix is ambiguous.
    pub fn god(&self, selector: &str, universe: &Universe) -> Result<&God, String> {
        let selector = selector.trim();
        if selector.is_empty() {
            return self
                .in_universe(universe)
                .into_iter()
                .next()
                .ok_or_else(|| format!("{} has no Gods yet", universe.name));
        }
        let lowered = selector.to_lowercase();
        let matches: Vec<&God> = self
            .gods
            .iter()
            .map(std::sync::Arc::as_ref)
            .filter(|god| {
                god.id == lowered
                    || god.name.to_lowercase() == lowered
                    || god.id.starts_with(&lowered)
                    || god.name.to_lowercase().starts_with(&lowered)
            })
            .collect();
        match matches.len() {
            0 => Err(format!("no God called {selector:?}")),
            1 => Ok(matches[0]),
            _ => Err(format!(
                "{selector:?} matches {}",
                matches
                    .iter()
                    .map(|god| format!("{} ({})", god.name, god.id))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    /// Resolve an address — `being`, `god/being`, or `god/` — against a
    /// default God.
    ///
    /// # Errors
    ///
    /// Returns a message naming what was not found.
    pub fn address<'a>(
        &'a self,
        address: &str,
        default: &'a God,
    ) -> Result<(&'a God, Option<&'a Being>), String> {
        let (god, being) = match address.trim().split_once('/') {
            Some((god, being)) => (
                self.god(
                    god,
                    &Universe {
                        id: default.universe.clone(),
                        name: default.universe.clone(),
                        root: PathBuf::new(),
                    },
                )?,
                being.trim().to_string(),
            ),
            None => (default, address.trim().to_string()),
        };
        if being.is_empty() {
            return Ok((god, None));
        }
        let found = god
            .being(&being)
            .ok_or_else(|| format!("{} has no being called {being:?}", god.name))?;
        Ok((god, Some(found)))
    }

    /// What every God in this cosmos has spent, in and out.
    #[must_use]
    pub fn tokens(&self) -> kaos_core::tokens::Usage {
        self.gods
            .iter()
            .fold(kaos_core::tokens::Usage::default(), |total, god| {
                total + god.tokens()
            })
    }

    /// What the Gods of one universe have spent.
    #[must_use]
    pub fn tokens_in(&self, universe: &Universe) -> kaos_core::tokens::Usage {
        self.in_universe(universe)
            .into_iter()
            .fold(kaos_core::tokens::Usage::default(), |total, god| {
                total + god.tokens()
            })
    }

    /// Counts for a listing: how much is alive right now.
    #[must_use]
    pub fn census(&self) -> BTreeMap<String, usize> {
        let mut census = BTreeMap::new();
        census.insert("gods".into(), self.gods.len());
        census.insert(
            "beings".into(),
            self.gods.iter().map(|god| god.beings.len()).sum(),
        );
        census.insert(
            "vigils".into(),
            self.gods.iter().map(|god| god.vigilant().len()).sum(),
        );
        census.insert(
            "active".into(),
            self.gods.iter().map(|god| god.active()).sum(),
        );
        census.insert(
            "open".into(),
            self.gods.iter().filter(|god| god.open).count(),
        );
        // Counted beside the living, because spending is the other thing a
        // person wants from a listing: what is running, and what it has cost.
        let tokens = self.tokens();
        census.insert("tokens_in".into(), tokens.prompt as usize);
        census.insert("tokens_out".into(), tokens.output as usize);
        census
    }
}

/// God ids are hex directory names; `.universe` and anything else is not one.
pub(crate) fn valid_id(path: &Path) -> bool {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .is_some_and(|name| {
            !name.is_empty()
                && name.len() <= 64
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_god(store: &Path, id: &str, name: &str) {
        let root = store.join(id);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("workspace.json"),
            serde_json::json!({"version":1,"cwd":"/tmp","agents":[
                {"id":0,"name":name,"role":"manager","manager":null,"status":"idle","task":"","queue":[]}]})
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            root.join("meta.json"),
            serde_json::json!({ "name": name }).to_string(),
        )
        .unwrap();
    }

    #[test]
    fn the_cosmos_reads_a_bounded_snapshot_instead_of_workspace_history() {
        let store = std::env::temp_dir().join(format!(
            "kaos-cosmos-snapshot-{}-{}",
            std::process::id(),
            crate::stamp()
        ));
        let root = store.join("aaaa");
        std::fs::create_dir_all(&root).unwrap();
        let state = serde_json::json!({
            "cwd":"/tmp",
            "agents":[{"id":0,"name":"Warden","role":"manager","status":"idle",
                "queue":[],"tokens":{"in":3,"out":5,"calls":1}}],
            "network":{"links":[]},
            "programs":[],
            "auto":true,
            "controls":["history that the cosmos must not copy".repeat(100_000)],
        });
        crate::atomic_write(&root.join("workspace.json"), &state.to_string()).unwrap();

        assert_eq!(tokens_of(&root).prompt, 3);
        let snapshot = root.join(SNAPSHOT);
        assert!(snapshot.is_file());
        assert!(
            snapshot.metadata().unwrap().len() < 8_192,
            "the snapshot stays independent of archive size"
        );
        assert_eq!(
            read_projection(&root).unwrap()["agents"][0]["name"],
            "Warden"
        );

        let mut changed = state;
        changed["agents"][0]["name"] = "Warden the Second".into();
        crate::atomic_write(&root.join("workspace.json"), &changed.to_string()).unwrap();
        assert_eq!(
            read_projection(&root).unwrap()["agents"][0]["name"],
            "Warden the Second",
            "a stale snapshot never masks a workspace write"
        );
        std::fs::remove_dir_all(store).ok();
    }

    /// The question every beat of the window asks first: has anything moved?
    ///
    /// It has to be right about all four ways a store changes, because a wrong
    /// "no" is a window that stops showing what the Gods are doing — and a
    /// wrong "yes" is the copy of every household that asking was meant to
    /// save.
    #[test]
    fn a_store_that_has_not_moved_says_so_and_every_way_it_moves_says_that() {
        let store = std::env::temp_dir().join(format!(
            "kaos-unmoved-{}-{}",
            std::process::id(),
            crate::stamp()
        ));
        std::fs::remove_dir_all(&store).ok();
        std::fs::create_dir_all(&store).unwrap();
        write_god(&store, "aaaa", "Warden");
        write_god(&store, "bbbb", "Scribe");
        let mut registry = Registry::open_in(&crate::universe_dir_in(&store)).unwrap();
        let mut cache = BTreeMap::new();

        assert!(
            !Cosmos::unmoved(&store, &registry, &cache),
            "a cold cache knows nothing yet"
        );
        let world = Cosmos::read_cached(&store, &registry, &mut cache);
        assert_eq!(world.gods.len(), 2);
        assert!(
            Cosmos::unmoved(&store, &registry, &cache),
            "and nothing moved between one read and the next"
        );

        // A God written.
        write_god(&store, "aaaa", "Warden the Second");
        assert!(
            !Cosmos::unmoved(&store, &registry, &cache),
            "a rewritten workspace has moved"
        );
        let world = Cosmos::read_cached(&store, &registry, &mut cache);
        assert!(world.gods.iter().any(|god| god.name == "Warden the Second"));
        assert!(Cosmos::unmoved(&store, &registry, &cache), "and settles");

        // A God placed elsewhere, which touches no file of the God's own.
        let sandbox = registry.create("sandbox", "Sandbox").unwrap();
        registry.place("aaaa", &sandbox).unwrap();
        assert!(
            !Cosmos::unmoved(&store, &registry, &cache),
            "a God that moved universe has moved"
        );
        let world = Cosmos::read_cached(&store, &registry, &mut cache);
        assert_eq!(
            world
                .gods
                .iter()
                .find(|god| god.id == "aaaa")
                .map(|god| god.universe.as_str()),
            Some("sandbox")
        );
        assert!(Cosmos::unmoved(&store, &registry, &cache), "and settles");

        // A God founded, and a God gone.
        write_god(&store, "cccc", "Herald");
        assert!(
            !Cosmos::unmoved(&store, &registry, &cache),
            "a new God has moved"
        );
        let _ = Cosmos::read_cached(&store, &registry, &mut cache);
        std::fs::remove_dir_all(store.join("cccc")).unwrap();
        assert!(
            !Cosmos::unmoved(&store, &registry, &cache),
            "and so has one that is gone"
        );
        let world = Cosmos::read_cached(&store, &registry, &mut cache);
        assert_eq!(world.gods.len(), 2);
        assert_eq!(cache.len(), 2, "the cache does not keep a God that is gone");
        assert!(Cosmos::unmoved(&store, &registry, &cache));

        std::fs::remove_dir_all(&store).ok();
    }
}
