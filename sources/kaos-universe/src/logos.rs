//! The Logos: the whole Pleroma, spoken as one Rebis program.
//!
//! Everything a Pleroma is — its Aeons and the syzygies between them, the
//! Fates they decree, every Archon with its Powers, Angels, watches, yokes and
//! minds, every program an Angel is animated by, every genesis and every
//! ritual — is written here as the Rebis that brings it forth, in the words of
//! the framework (`(# pleroma)`). Nothing is kept beside it: the Logos is
//! spoken from the store, so it is exactly what is there.
//!
//! It is alive. The Demiurge speaks it again on every pass and so does a window
//! watching the Pleroma; whenever it came out different, the new text is kept
//! as the next **generation**, with what changed and why. The programs inside
//! it evolve too — a genesis enthrones, a program Angel is rewritten by
//! [`crate::theurgy::evolve`] once its performances show how it could do
//! better — and each of those changes is one more generation of one program.
//!
//! The Logos plans: it is a mystery in the framework's own words, so it is
//! type-checked like any other and, cast into an empty Pleroma, it would
//! bring forth this one. What lives rather than happens once — a genesis, a
//! ritual — is declared with `pleroma/logos`, which a plan holds rather than
//! casts: the Demiurge is what performs those.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::cosmos::{Being, Cosmos, God};
use crate::universes::{Registry, Universe};

/// How many generations a Pleroma keeps. Older ones are let go of, the log
/// line with them; the count keeps rising.
pub const KEPT: usize = 256;

/// What a part of the Logos is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    Aeon,
    Syzygy,
    Fate,
    Archon,
    Angel,
    Program,
    Inscription,
    Genesis,
    Ritual,
}

impl Kind {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Aeon => "Aeon",
            Self::Syzygy => "Syzygy",
            Self::Fate => "Fate",
            Self::Archon => "Archon",
            Self::Angel => "Angel",
            Self::Program => "Program",
            Self::Inscription => "Inscription",
            Self::Genesis => "Genesis",
            Self::Ritual => "Ritual",
        }
    }

    /// Whether this part runs rather than only exists: a program the
    /// Demiurge performs, as against a thing it keeps.
    #[must_use]
    pub const fn lives(self) -> bool {
        matches!(self, Self::Program | Self::Genesis | Self::Ritual)
    }
}

/// One part of the Logos: what it is, whose it is, and its lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub kind: Kind,
    /// "Aeon/Archon/Angel" as far down as it goes.
    pub path: String,
    /// The first and one-past-last line of the part in [`Logos::source`].
    pub lines: (usize, usize),
    /// The part's own text, which is what a change to it is judged by.
    pub text: String,
}

impl Part {
    /// What a generation calls it: "Angel Origin/Ledger/Scribe".
    #[must_use]
    pub fn key(&self) -> String {
        format!("{} {}", self.kind.label(), self.path)
    }
}

/// The spoken Pleroma.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Logos {
    pub source: String,
    pub parts: Vec<Part>,
}

impl Logos {
    /// A short fingerprint of the text, which is what a generation is.
    #[must_use]
    pub fn hash(&self) -> String {
        hash(&self.source)
    }

    /// How many of each kind, for the census line. An Angel spoken in
    /// several lines — brought forth, ensouled, set on watch — is one Angel.
    #[must_use]
    pub fn census(&self) -> BTreeMap<Kind, usize> {
        let mut census = BTreeMap::new();
        for part in self.distinct() {
            *census.entry(part.kind).or_insert(0) += 1;
        }
        census
    }

    /// Each thing once, at the first line that speaks of it.
    #[must_use]
    pub fn distinct(&self) -> Vec<&Part> {
        let mut seen = BTreeSet::new();
        self.parts
            .iter()
            .filter(|part| seen.insert(part.key()))
            .collect()
    }
}

/// FNV-1a over the text, as hex.
fn hash(text: &str) -> String {
    let value = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!("{value:016x}")
}

/// A Rebis prompt literal.
#[must_use]
pub fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.trim().chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => {}
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// A program as quoted syntax, indented under `pad`: what `animate`,
/// `inscribe` and the declarations take. Several top-level forms are
/// grouped so they stay one argument; anything that is not Rebis is kept as a
/// prompt, so the Logos still parses and nothing is lost.
fn program(source: &str, pad: &str) -> String {
    // Line comments cannot be kept inside one line of the Logos without
    // swallowing what follows them, so a program keeps its own lines.
    let source = source.trim();
    if rebis_lang::parse(source).is_err() {
        return quoted(source);
    }
    let body: Vec<&str> = source.lines().collect();
    let single = source.starts_with('(') && balanced_once(source);
    let mut out = String::from(if single { "'" } else { "'(" });
    for (at, line) in body.iter().enumerate() {
        if at > 0 {
            out.push('\n');
            out.push_str(pad);
            if !single {
                out.push(' ');
            }
        }
        out.push_str(line.trim_end());
    }
    if !single {
        out.push(')');
    }
    out
}

/// Whether `source` is exactly one parenthesised form (comments and strings
/// honoured), so it can be quoted as it is.
fn balanced_once(source: &str) -> bool {
    let mut depth = 0_i64;
    let mut closed_at = None;
    let mut chars = source.char_indices().peekable();
    let mut in_prompt = false;
    while let Some((at, ch)) = chars.next() {
        if in_prompt {
            match ch {
                '\\' => {
                    chars.next();
                }
                '"' => in_prompt = false,
                _ => {}
            }
            continue;
        }
        match ch {
            '"' => in_prompt = true,
            ';' => {
                for (_, c) in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 && closed_at.is_none() {
                    closed_at = Some(at);
                }
            }
            _ if closed_at.is_some() && !ch.is_whitespace() => return false,
            _ => {}
        }
    }
    depth == 0 && closed_at.is_some()
}

/// Writes the Logos, remembering where each part starts and ends.
struct Scribe {
    out: String,
    parts: Vec<Part>,
}

impl Scribe {
    fn line(&self) -> usize {
        self.out.matches('\n').count()
    }

    fn comment(&mut self, text: &str) {
        for line in text.lines() {
            let _ = writeln!(self.out, "; {line}");
        }
    }

    fn part(&mut self, kind: Kind, path: &str, text: &str) {
        let from = self.line();
        self.out.push_str(text);
        if !text.ends_with('\n') {
            self.out.push('\n');
        }
        self.parts.push(Part {
            kind,
            path: path.to_string(),
            lines: (from, self.line()),
            text: text.to_string(),
        });
    }
}

/// Speak the Pleroma `name` — its registry and the Gods in it — as Rebis.
#[must_use]
pub fn speak(name: &str, registry: &Registry, cosmos: &Cosmos) -> Logos {
    let mut scribe = Scribe {
        out: String::new(),
        parts: Vec::new(),
    };
    scribe.comment(&format!(
        "The Logos of {name}: this Pleroma, as the Rebis that brings it forth.\n\
         Spoken from the store by the Demiurge on every pass; every change is a\n\
         generation. Programs marked `lives` are performed, not only kept."
    ));
    scribe.out.push_str("(# pleroma)\n(# pleroma/logos)\n(\n");
    let universes = registry.all();
    let names: BTreeMap<String, String> = universes
        .iter()
        .map(|u| (u.id.clone(), u.name.clone()))
        .collect();
    for universe in &universes {
        speak_aeon(&mut scribe, registry, cosmos, universe, &names);
    }
    scribe.out.push_str(")\n");
    Logos {
        source: scribe.out,
        parts: scribe.parts,
    }
}

fn speak_aeon(
    scribe: &mut Scribe,
    registry: &Registry,
    cosmos: &Cosmos,
    universe: &Universe,
    names: &BTreeMap<String, String>,
) {
    let aeon = &universe.name;
    let _ = writeln!(
        scribe.out,
        "\n  ; ── Aeon {aeon} {}",
        "─".repeat(60_usize.saturating_sub(aeon.chars().count()))
    );
    scribe.part(Kind::Aeon, aeon, &format!("  (aeon {})", quoted(aeon)));
    for (to, flows) in registry.bonds_from(&universe.id) {
        let other = names.get(&to).cloned().unwrap_or(to);
        let flows: Vec<&str> = flows.iter().map(|flow| flow.label()).collect();
        scribe.part(
            Kind::Syzygy,
            &format!("{aeon}→{other}"),
            &format!(
                "  (syzygy {} {} {})",
                quoted(aeon),
                quoted(&other),
                quoted(&flows.join(","))
            ),
        );
    }
    let fates = crate::law::read(universe);
    for fate in fates.iter().filter(|fate| fate.god.is_empty()) {
        scribe.part(
            Kind::Fate,
            &format!("{aeon}/{}", fate.name),
            &format!(
                "  (in-aeon {} {} {})",
                quoted(aeon),
                quoted(&fate.name),
                quoted(&fate.text)
            ),
        );
    }
    let mut gods: Vec<&God> = cosmos.in_universe(universe);
    gods.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    for god in gods {
        speak_archon(scribe, universe, god, &fates);
    }
    if let Some(genesis) = crate::library::genesis(universe) {
        let _ = writeln!(
            scribe.out,
            "  ; lives · the genesis of {aeon}, evaluated by the Demiurge every {}s",
            crate::host::GENESIS_EVERY
        );
        scribe.part(
            Kind::Genesis,
            aeon,
            &format!(
                "  (genesis-of {}\n    {})",
                quoted(aeon),
                program(&genesis, "    ")
            ),
        );
    }
    for (ritual, path) in crate::library::written(universe) {
        let Ok(source) = std::fs::read_to_string(&path) else {
            continue;
        };
        scribe.part(
            Kind::Ritual,
            &format!("{aeon}/{ritual}"),
            &format!(
                "  (ritual-of {} {}\n    {})",
                quoted(aeon),
                quoted(&ritual),
                program(&source, "    ")
            ),
        );
    }
}

/// The programs a God has inscribed: `(title, explanation, source)`, from its
/// workspace, newest revision of each.
fn inscriptions(god: &God) -> Vec<(String, String, String)> {
    // The full workspace carries append-only control/message history and may
    // be tens of megabytes. Cosmos maintains an exact, freshness-checked
    // projection with the complete current programs; Logos needs only that.
    let Some(state) = crate::cosmos::read_projection(&god.root) else {
        return Vec::new();
    };
    state["programs"]
        .as_array()
        .map(|programs| {
            programs
                .iter()
                .filter_map(|program| {
                    let last = program["revisions"].as_array()?.last()?;
                    Some((
                        last["title"].as_str()?.to_string(),
                        last["explanation"].as_str().unwrap_or_default().to_string(),
                        last["source"].as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn speak_archon(scribe: &mut Scribe, universe: &Universe, god: &God, fates: &[crate::Law]) {
    let aeon = &universe.name;
    let archon = format!("{aeon}/{}", god.name);
    let objective = god
        .beings
        .iter()
        .find(|being| being.id == 0)
        .map(|being| being.task.clone())
        .unwrap_or_default();
    let head = format!(
        "  (in-archon (enthrone-in {} {} {})\n    (",
        quoted(aeon),
        quoted(&god.name),
        quoted(&objective)
    );
    let from = scribe.line();
    let mut body: Vec<(Kind, String, String)> = Vec::new();
    let by_id: BTreeMap<u64, &Being> = god.beings.iter().map(|b| (b.id, b)).collect();
    let lord = |being: &Being| -> Option<String> {
        being
            .manager
            .filter(|id| *id != 0)
            .and_then(|id| by_id.get(&id))
            .map(|lord| lord.name.clone())
    };
    let god_model = by_id.get(&0).map(|b| b.model.clone()).unwrap_or_default();
    if !god_model.trim().is_empty() {
        body.push((
            Kind::Archon,
            archon.clone(),
            format!("(ensoul \".\" {})", quoted(&god_model)),
        ));
    }
    for fate in fates.iter().filter(|fate| fate.god == god.id) {
        body.push((
            Kind::Fate,
            format!("{archon}/{}", fate.name),
            format!("(ordain {} {})", quoted(&fate.name), quoted(&fate.text)),
        ));
    }
    // Lords before the beings under them, so every name a line uses has
    // already been brought forth.
    let mut order: Vec<&Being> = Vec::new();
    let mut placed: BTreeSet<u64> = BTreeSet::from([0]);
    let mut left: Vec<&Being> = god.beings.iter().filter(|b| b.id != 0).collect();
    while !left.is_empty() {
        let before = left.len();
        left.retain(|being| {
            let ready = being
                .manager
                .is_none_or(|m| placed.contains(&m) || !by_id.contains_key(&m));
            if ready {
                placed.insert(being.id);
                order.push(being);
            }
            !ready
        });
        if left.len() == before {
            order.append(&mut left);
        }
    }
    for being in order {
        let path = format!("{archon}/{}", being.name);
        let name = quoted(&being.name);
        let line = match (being.role.as_str(), lord(being)) {
            ("program", _) => {
                let evolved = crate::theurgy::evolved(&god.root, &being.name);
                let source = evolved
                    .as_ref()
                    .map_or(being.task.as_str(), |e| e.program.as_str());
                let mark = evolved.as_ref().map_or(String::new(), |e| {
                    format!(
                        "; lives · generation {} of its program\n      ",
                        e.generation
                    )
                });
                body.push((
                    Kind::Program,
                    path.clone(),
                    format!(
                        "{mark}(animate {name}\n        {})",
                        program(source, "        ")
                    ),
                ));
                None
            }
            ("manager", None) => Some(format!("(invest {name} {})", quoted(&being.task))),
            ("manager", Some(lord)) => Some(format!(
                "(invest-under {} {name} {})",
                quoted(&lord),
                quoted(&being.task)
            )),
            (_, None) => Some(format!("(emanate {name} {})", quoted(&being.task))),
            (_, Some(lord)) => Some(format!(
                "(emanate-under {} {name} {})",
                quoted(&lord),
                quoted(&being.task)
            )),
        };
        if let Some(line) = line {
            body.push((Kind::Angel, path.clone(), line));
        }
        if !being.model.trim().is_empty() && being.model != god_model {
            body.push((
                Kind::Angel,
                path.clone(),
                format!("(ensoul {name} {})", quoted(&being.model)),
            ));
        }
        if let Some(vigil) = &being.vigil {
            body.push((
                Kind::Angel,
                path.clone(),
                format!(
                    "(set-watch {name} {} {})",
                    quoted(&vigil.every.to_string()),
                    quoted(&vigil.charge)
                ),
            ));
        }
    }
    for (a, b) in &god.links {
        let (Some(a), Some(b)) = (by_id.get(a), by_id.get(b)) else {
            continue;
        };
        if a.id == 0 || b.id == 0 {
            continue;
        }
        body.push((
            Kind::Angel,
            format!("{archon}/{}", a.name),
            format!("(yoke {} {})", quoted(&a.name), quoted(&b.name)),
        ));
    }
    for (title, explanation, source) in inscriptions(god) {
        body.push((
            Kind::Inscription,
            format!("{archon}/{title}"),
            format!(
                "(inscribe {} {}\n        {})",
                quoted(&title),
                quoted(&explanation),
                program(&source, "        ")
            ),
        ));
    }
    // The Archon's own part is its whole sphere; the lines inside it are
    // parts of their own, so a change to one Angel reads as that Angel.
    scribe.out.push_str(&head);
    let mut inner = Vec::new();
    for (at, (kind, path, text)) in body.into_iter().enumerate() {
        if at > 0 {
            scribe.out.push_str("\n     ");
        }
        let start = scribe.line();
        scribe.out.push_str(&text);
        inner.push(Part {
            kind,
            path,
            lines: (start, scribe.line() + 1),
            text,
        });
    }
    scribe.out.push_str("))\n");
    scribe.parts.push(Part {
        kind: Kind::Archon,
        path: archon,
        lines: (from, scribe.line()),
        // What the Archon itself is: its name and objective. Its beings are
        // judged as themselves.
        text: head,
    });
    scribe.parts.extend(inner);
}

// ── generations ─────────────────────────────────────────────────────────

/// One generation of the Logos, as the log keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Generation {
    pub n: u64,
    pub at: u64,
    pub hash: String,
    pub lines: usize,
    pub added: usize,
    pub removed: usize,
    /// What changed, part by part: "+ Angel Origin/Ledger/Scribe".
    pub cause: Vec<String>,
}

impl Generation {
    fn saved(&self) -> Value {
        json!({"n":self.n,"at":self.at,"hash":self.hash,"lines":self.lines,
               "added":self.added,"removed":self.removed,"cause":self.cause})
    }

    fn restored(value: &Value) -> Option<Self> {
        Some(Self {
            n: value["n"].as_u64()?,
            at: value["at"].as_u64().unwrap_or(0),
            hash: value["hash"].as_str()?.to_string(),
            lines: value["lines"].as_u64().unwrap_or(0) as usize,
            added: value["added"].as_u64().unwrap_or(0) as usize,
            removed: value["removed"].as_u64().unwrap_or(0) as usize,
            cause: value["cause"]
                .as_array()
                .map(|c| {
                    c.iter()
                        .filter_map(|l| l.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    /// One line: "gen 12 · +3 −1 · + Angel Origin/Ledger/Scribe".
    #[must_use]
    pub fn describe(&self) -> String {
        let mut line = format!("gen {} · +{} −{}", self.n, self.added, self.removed);
        if let Some(first) = self.cause.first() {
            line.push_str(" · ");
            line.push_str(first);
            if self.cause.len() > 1 {
                let _ = write!(line, " (+{} more)", self.cause.len() - 1);
            }
        }
        line
    }
}

/// Where a Pleroma keeps its Logos.
#[must_use]
pub fn dir(registry_root: &Path) -> PathBuf {
    registry_root.join("logos")
}

fn log_path(registry_root: &Path) -> PathBuf {
    dir(registry_root).join("generations.jsonl")
}

fn source_path(registry_root: &Path, n: u64) -> PathBuf {
    dir(registry_root)
        .join("generations")
        .join(format!("{n:06}.rebis"))
}

/// Every generation still kept, oldest first.
#[must_use]
pub fn generations(registry_root: &Path) -> Vec<Generation> {
    std::fs::read_to_string(log_path(registry_root))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|value| Generation::restored(&value))
        .collect()
}

/// The text of generation `n`, while it is kept.
#[must_use]
pub fn source_of(registry_root: &Path, n: u64) -> Option<String> {
    std::fs::read_to_string(source_path(registry_root, n)).ok()
}

/// What changed between two spoken Pleromas, part by part.
#[must_use]
pub fn cause(before: &[Part], after: &[Part]) -> Vec<String> {
    let index = |parts: &[Part]| -> BTreeMap<String, String> {
        let mut map: BTreeMap<String, String> = BTreeMap::new();
        for part in parts {
            map.entry(part.key()).or_default().push_str(&part.text);
        }
        map
    };
    let (was, now) = (index(before), index(after));
    let mut cause = Vec::new();
    for (key, text) in &now {
        match was.get(key) {
            None => cause.push(format!("+ {key}")),
            Some(old) if old != text => cause.push(format!("~ {key}")),
            Some(_) => {}
        }
    }
    for key in was.keys().filter(|key| !now.contains_key(*key)) {
        cause.push(format!("− {key}"));
    }
    cause
}

/// Speak the Pleroma and keep it as a new generation when it changed. The
/// Demiurge does this every pass and a window watching the Pleroma on its slow
/// beat; the hash makes the two agree, so one change is one generation
/// whoever noticed it first.
///
/// # Errors
///
/// When the Logos cannot be written.
pub fn breathe(
    name: &str,
    registry: &Registry,
    cosmos: &Cosmos,
) -> Result<(Logos, Option<Generation>), String> {
    let logos = speak(name, registry, cosmos);
    let root = &registry.root;
    let kept = generations(root);
    let hash = logos.hash();
    if kept.last().is_some_and(|last| last.hash == hash) {
        return Ok((logos, None));
    }
    let previous = kept
        .last()
        .and_then(|last| source_of(root, last.n))
        .unwrap_or_default();
    let (added, removed) = line_changes(&previous, &logos.source);
    let before = kept
        .last()
        .and_then(|last| {
            std::fs::read_to_string(dir(root).join("parts.json"))
                .ok()
                .map(|t| (last, t))
        })
        .and_then(|(_, text)| serde_json::from_str::<Value>(&text).ok())
        .map(|value| parts_restored(&value))
        .unwrap_or_default();
    let generation = Generation {
        n: kept.last().map_or(1, |last| last.n + 1),
        at: crate::stamp(),
        hash,
        lines: logos.source.lines().count(),
        added,
        removed,
        cause: if kept.is_empty() {
            vec!["the Logos is first spoken".into()]
        } else {
            cause(&before, &logos.parts)
        },
    };
    let path = source_path(root, generation.n);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    crate::atomic_write(&path, &logos.source)?;
    crate::atomic_write(&dir(root).join("current.rebis"), &logos.source)?;
    crate::atomic_write(
        &dir(root).join("parts.json"),
        &parts_saved(&logos.parts).to_string(),
    )?;
    let mut lines: Vec<String> = kept.iter().map(|g| g.saved().to_string()).collect();
    lines.push(generation.saved().to_string());
    let from = lines.len().saturating_sub(KEPT);
    for gone in &kept[..from.min(kept.len())] {
        let _ = std::fs::remove_file(source_path(root, gone.n));
    }
    crate::atomic_write(&log_path(root), &(lines[from..].join("\n") + "\n"))?;
    Ok((logos, Some(generation)))
}

fn parts_saved(parts: &[Part]) -> Value {
    Value::Array(
        parts
            .iter()
            .map(|p| json!({"kind":p.kind.label(),"path":p.path,"text":p.text}))
            .collect(),
    )
}

fn parts_restored(value: &Value) -> Vec<Part> {
    let kinds = [
        Kind::Aeon,
        Kind::Syzygy,
        Kind::Fate,
        Kind::Archon,
        Kind::Angel,
        Kind::Program,
        Kind::Inscription,
        Kind::Genesis,
        Kind::Ritual,
    ];
    value
        .as_array()
        .map(|parts| {
            parts
                .iter()
                .filter_map(|p| {
                    let kind = {
                        let label = p["kind"].as_str()?;
                        kinds.into_iter().find(|k| k.label() == label)?
                    };
                    Some(Part {
                        kind,
                        path: p["path"].as_str()?.to_string(),
                        lines: (0, 0),
                        text: p["text"].as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

// ── the difference between two generations ─────────────────────────────

/// One line of a difference.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Change {
    Same,
    Added,
    Removed,
}

/// The line difference from `before` to `after`: the longest common
/// subsequence, so a line moved is a line removed and added. Past a size the
/// table would not fit, everything not in the common head and tail is said to
/// have changed, which is still true.
#[must_use]
pub fn diff<'a>(before: &'a str, after: &'a str) -> Vec<(Change, &'a str)> {
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (am, bm) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let mut out: Vec<(Change, &str)> = a[..head].iter().map(|l| (Change::Same, *l)).collect();
    if am.len().saturating_mul(bm.len()) > 4_000_000 {
        out.extend(am.iter().map(|l| (Change::Removed, *l)));
        out.extend(bm.iter().map(|l| (Change::Added, *l)));
    } else {
        let (n, m) = (am.len(), bm.len());
        let mut table = vec![0_u32; (n + 1) * (m + 1)];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                table[i * (m + 1) + j] = if am[i] == bm[j] {
                    table[(i + 1) * (m + 1) + j + 1] + 1
                } else {
                    table[(i + 1) * (m + 1) + j].max(table[i * (m + 1) + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n || j < m {
            if i < n && j < m && am[i] == bm[j] {
                out.push((Change::Same, am[i]));
                i += 1;
                j += 1;
            } else if j < m
                && (i == n || table[i * (m + 1) + j + 1] >= table[(i + 1) * (m + 1) + j])
            {
                out.push((Change::Added, bm[j]));
                j += 1;
            } else {
                out.push((Change::Removed, am[i]));
                i += 1;
            }
        }
    }
    out.extend(a[a.len() - tail..].iter().map(|l| (Change::Same, *l)));
    out
}

fn line_changes(before: &str, after: &str) -> (usize, usize) {
    diff(before, after)
        .iter()
        .fold((0, 0), |(added, removed), (change, _)| match change {
            Change::Added => (added + 1, removed),
            Change::Removed => (added, removed + 1),
            Change::Same => (added, removed),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diff_says_what_was_added_and_removed() {
        let d = diff("a\nb\nc\n", "a\nx\nc\nd\n");
        let changed: Vec<_> = d.iter().filter(|(c, _)| *c != Change::Same).collect();
        assert_eq!(
            changed,
            vec![
                &(Change::Added, "x"),
                &(Change::Removed, "b"),
                &(Change::Added, "d")
            ]
        );
    }

    #[test]
    fn programs_are_quoted_as_one_form() {
        assert_eq!(program("(-> \"a\" \"b\")", ""), "'(-> \"a\" \"b\")");
        assert_eq!(program("(a)\n(b)", ""), "'((a)\n (b))");
        assert!(balanced_once("(a ; ) comment\n b)"));
        assert!(!balanced_once("(a) (b)"));
    }
}
