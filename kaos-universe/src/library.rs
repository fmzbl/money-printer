//! The framework: the Rebis modules a ritual is written in, and the modules a
//! project writes on top of them.
//!
//! `(# pleroma/core)` and its siblings are compiled into the binary, so a
//! ritual means the same thing on a machine with no checkout, no collection
//! and no network. `(# multiverse)` imports all of it, the way `(# std)` does.
//!
//! In a project root (see [`crate::root`]) a module name is looked for, in
//! order: the framework; the project's own `.multiverse/modules/`; then every
//! multiverse its manifest `depends` on, depth first, each with its own
//! dependencies — which is how one multiverse is built on top of another. The
//! machine's rebis collection is consulted only when the manifest says
//! `(uses-collection)`, so a project means the same thing on every machine.
//! `(# rituals/<name>)` reads `.multiverse/rituals/`, then the universe's own
//! `rituals/`. At home, the old rule holds: rituals, then the collection.

use std::path::{Path, PathBuf};

use rebis_lang::{ModuleName, ModuleResolver};

use crate::universes::Universe;

/// The bundled modules, in the order a reader should meet them.
pub const MODULES: [(&str, &str); 13] = [
    ("pleroma/core", include_str!("library/core.rebis")),
    ("pleroma/fate", include_str!("library/fate.rebis")),
    ("pleroma/gnosis", include_str!("library/gnosis.rebis")),
    ("pleroma/aeons", include_str!("library/aeons.rebis")),
    (
        "pleroma/hierarchies",
        include_str!("library/hierarchies.rebis"),
    ),
    (
        "pleroma/providence",
        include_str!("library/providence.rebis"),
    ),
    ("pleroma/emanation", include_str!("library/emanation.rebis")),
    ("pleroma/software", include_str!("library/software.rebis")),
    ("pleroma/theurgy", include_str!("library/theurgy.rebis")),
    ("pleroma/logos", include_str!("library/logos.rebis")),
    ("pleroma/test", include_str!("library/test.rebis")),
    ("pleroma/manifest", include_str!("library/manifest.rebis")),
    ("pleroma/legacy", include_str!("library/legacy.rebis")),
];

/// The modules `(# pleroma)` imports: all but the ones that only make sense
/// in their own kind of file — a test file and a manifest. The legacy names
/// come too, so a mystery written in the old words keeps planning.
const EVERYDAY: [&str; 10] = [
    "pleroma/core",
    "pleroma/fate",
    "pleroma/gnosis",
    "pleroma/aeons",
    "pleroma/hierarchies",
    "pleroma/providence",
    "pleroma/emanation",
    "pleroma/software",
    "pleroma/theurgy",
    "pleroma/legacy",
];

/// Modules the guide does not describe: the old names, which nobody should
/// learn from.
const UNLISTED: [&str; 1] = ["pleroma/legacy"];

/// Source for one bundled module.
#[must_use]
pub fn bundled(name: &str) -> Option<&'static str> {
    MODULES
        .iter()
        .find(|(module, _)| *module == name)
        .map(|(_, source)| *source)
}

/// The rituals written in a universe: `(name, path)`, alphabetical.
#[must_use]
pub fn written(universe: &Universe) -> Vec<(String, PathBuf)> {
    let mut rituals: Vec<(String, PathBuf)> = std::fs::read_dir(universe.rituals_dir())
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|kind| kind == "rebis"))
                .filter_map(|path| {
                    let name = path.file_stem()?.to_string_lossy().into_owned();
                    Some((name, path))
                })
                .collect()
        })
        .unwrap_or_default();
    rituals.sort();
    rituals
}

/// Read one written ritual by name.
///
/// # Errors
///
/// Returns a message when no ritual has that name, or it cannot be read.
pub fn read(universe: &Universe, name: &str) -> Result<String, String> {
    let name = name.trim().trim_end_matches(".rebis");
    // A project's own rituals come first: they are what it declares.
    if let Some(dir) = crate::root::Root::active().rituals() {
        if let Ok(source) = std::fs::read_to_string(dir.join(format!("{name}.rebis"))) {
            return Ok(source);
        }
    }
    let path = universe.rituals_dir().join(format!("{name}.rebis"));
    std::fs::read_to_string(&path)
        .map_err(|_| format!("{} has no ritual called {name:?}", universe.name))
}

/// Save a ritual. The name is the module name others import it by.
///
/// # Errors
///
/// Returns a message when the name is unusable or the file cannot be written.
pub fn save(universe: &Universe, name: &str, source: &str) -> Result<PathBuf, String> {
    let name = crate::universes::Registry::slug(name.trim().trim_end_matches(".rebis"));
    if name.is_empty() {
        return Err("a ritual needs a name".into());
    }
    rebis_lang::parse(source).map_err(|error| format!("that is not Rebis: {error}"))?;
    let path = universe.rituals_dir().join(format!("{name}.rebis"));
    crate::atomic_write(&path, source)?;
    Ok(path)
}

/// A universe's genesis program, when it has one.
#[must_use]
pub fn genesis(universe: &Universe) -> Option<String> {
    std::fs::read_to_string(universe.root.join("genesis.rebis")).ok()
}

/// Set — or, with an empty source, clear — a universe's genesis.
///
/// # Errors
///
/// Returns a message when the source is not Rebis or cannot be written.
pub fn set_genesis(universe: &Universe, source: &str) -> Result<(), String> {
    let path = universe.root.join("genesis.rebis");
    if source.trim().is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    rebis_lang::parse(source).map_err(|error| format!("that is not Rebis: {error}"))?;
    crate::atomic_write(&path, source)
}

/// Resolves the framework, a project's modules and its dependencies, rituals,
/// and — at home, or where a manifest asks — the machine's collection.
pub struct Modules {
    /// The universe's own `rituals/`.
    rituals: PathBuf,
    /// A project's `.multiverse/rituals/`, when there is a project.
    project_rituals: Option<PathBuf>,
    /// Module roots, most specific first: the project's, then its dependencies'.
    roots: Vec<PathBuf>,
    collection: bool,
}

impl Modules {
    #[must_use]
    pub fn for_universe(universe: &Universe) -> Self {
        let root = crate::root::Root::active();
        let rituals = universe.rituals_dir();
        let Some(meta) = root.meta() else {
            return Self {
                rituals,
                project_rituals: None,
                roots: Vec::new(),
                collection: true,
            };
        };
        let (roots, collection) = crate::project::module_roots(&root);
        Self {
            rituals,
            project_rituals: Some(meta.join("rituals")),
            roots,
            collection,
        }
    }

    /// Where a ritual of this name would be read from, if it exists.
    fn ritual(&self, name: &str) -> Option<PathBuf> {
        self.project_rituals
            .iter()
            .chain(std::iter::once(&self.rituals))
            .map(|dir| dir.join(format!("{name}.rebis")))
            .find(|path| path.is_file())
    }

    fn module(&self, name: &str) -> Option<PathBuf> {
        self.roots
            .iter()
            .map(|root| root.join(format!("{name}.rebis")))
            .find(|path| path.is_file())
    }
}

/// The module an older path now lives at: the `(# universe/…)` framework and
/// the `(# multiverse/…)` one that followed it both resolve to the Pleroma.
pub(crate) fn successor(name: &str) -> Option<&'static str> {
    Some(match name {
        "universe" | "multiverse" => "pleroma",
        "universe/core" | "multiverse/core" => "pleroma/core",
        "universe/law" | "multiverse/law" => "pleroma/fate",
        "universe/memory" | "multiverse/memory" => "pleroma/gnosis",
        "universe/cosmos" | "multiverse/cosmos" => "pleroma/aeons",
        "universe/pantheon" | "multiverse/team" => "pleroma/hierarchies",
        "multiverse/plans" => "pleroma/providence",
        "universe/genesis" | "multiverse/genesis" => "pleroma/emanation",
        "multiverse/software" => "pleroma/software",
        "multiverse/test" => "pleroma/test",
        "multiverse/manifest" => "pleroma/manifest",
        _ => return None,
    })
}

fn read_file(path: &Path) -> Result<Option<String>, String> {
    std::fs::read_to_string(path)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()))
}

impl ModuleResolver for Modules {
    fn resolve(&self, module: &ModuleName) -> Result<Option<String>, String> {
        let name = module.as_str();
        if let Some(source) = bundled(name) {
            return Ok(Some(source.to_string()));
        }
        // The paths the framework was published under before it was typed.
        // Their macros changed, but a saved genesis that only imports a module
        // and calls one of its rules keeps working.
        if let Some(successor) = successor(name) {
            return Ok(Some(format!("((# {successor}))")));
        }
        if name == "pleroma" {
            let imports = EVERYDAY
                .iter()
                .map(|module| format!("(# {module})"))
                .collect::<Vec<_>>()
                .join(" ");
            return Ok(Some(format!("({imports})")));
        }
        if let Some(ritual) = name.strip_prefix("rituals/") {
            return self
                .ritual(ritual)
                .map_or(Ok(None), |path| read_file(&path));
        }
        if let Some(path) = self.module(name) {
            return read_file(&path);
        }
        if self.collection {
            return kaos_core::sigils::resolve_collection_module(name);
        }
        Ok(None)
    }

    fn fingerprint(&self, module: &ModuleName) -> u64 {
        let name = module.as_str();
        if bundled(name).is_some() || name == "pleroma" {
            return 0;
        }
        if let Some(ritual) = name.strip_prefix("rituals/") {
            return self
                .ritual(ritual)
                .map_or(0, |path| kaos_core::sigils::file_fingerprint(&path));
        }
        if let Some(path) = self.module(name) {
            return kaos_core::sigils::file_fingerprint(&path);
        }
        if self.collection {
            return kaos_core::sigils::fingerprint_collection_module(name);
        }
        0
    }
}

/// `(~ forbid (name what)` → `(forbid name what)`: how the macro is *called*,
/// not merely what it is called.
///
/// The guide is the only description of the framework Abraxas is ever given,
/// so a listing of bare names asks a model to guess how many arguments each
/// rite takes — and a wrong guess is an arity mismatch the planner refuses,
/// after which the whole consultation is spent on repair. A signature costs
/// two words and removes the guess.
fn signature(line: &str) -> Option<String> {
    let (name, rest) = line.trim().strip_prefix("(~ ")?.split_once(' ')?;
    let parameters = rest
        .trim_start()
        .strip_prefix('(')?
        .split(')')
        .next()?
        .trim();
    Some(if parameters.is_empty() {
        format!("({name})")
    } else {
        format!("({name} {parameters})")
    })
}

/// The name a signature calls: `(forbid name what)` → `forbid`.
fn rite_name(signature: &str) -> &str {
    signature
        .trim_start_matches('(')
        .split([' ', ')'])
        .next()
        .unwrap_or_default()
}

/// The sentence a rite is explained by, out of the comment block above it.
///
/// A signature says how a rite is *called*; it does not say what calling it
/// does, and a model that cannot tell `dissolve` from `raze`, or a voice from
/// a reach, writes a ritual that plans perfectly and means the wrong thing.
/// The modules already carry that sentence — every macro is written under a
/// `; (name args) — what it does` comment — so the guide reads it rather than
/// restating it somewhere it could drift from the code.
fn gloss(paragraphs: &[String], name: &str) -> String {
    let opener = format!("({name} ");
    let alone = format!("({name})");
    let chosen = paragraphs
        .iter()
        .find(|text| text.starts_with(&opener) || text.starts_with(&alone))
        .map(|text| match text.split_once('—') {
            Some((_, rest)) => rest.trim().to_string(),
            None => text.clone(),
        })
        .or_else(|| {
            paragraphs
                .iter()
                .rev()
                .find(|text| !text.starts_with('(') && !text.starts_with("Cost:"))
                .cloned()
        })
        .unwrap_or_default();
    first_sentences(&chosen, 240)
}

/// Enough of a gloss to act on: whole sentences, up to a budget. The rest of
/// a comment is written for somebody reading the module, not for somebody
/// calling the rite.
fn first_sentences(text: &str, budget: usize) -> String {
    let text = text.trim();
    if text.len() <= budget {
        return text.to_string();
    }
    let mut kept = String::new();
    for sentence in text.split_inclusive(". ") {
        if !kept.is_empty() && kept.len() + sentence.len() > budget {
            break;
        }
        kept.push_str(sentence);
    }
    if kept.is_empty() {
        kept = text.chars().take(budget).collect();
    }
    kept.trim().to_string()
}

/// What a module is for: its title line and the first sentences under it.
///
/// Every module opens `; universe/x — what it is`, and a reader who is a model
/// deciding which import to reach for needs that sentence whole rather than
/// the first seventy characters of whichever line happened to come second.
fn overview(source: &str) -> String {
    let mut paragraphs: Vec<String> = Vec::new();
    let mut paragraph = String::new();
    for line in source.lines() {
        let Some(comment) = line.trim().strip_prefix(';') else {
            break;
        };
        let comment = comment.trim();
        if comment.is_empty() {
            if !paragraph.is_empty() {
                paragraphs.push(std::mem::take(&mut paragraph));
            }
            continue;
        }
        if !paragraph.is_empty() {
            paragraph.push(' ');
        }
        paragraph.push_str(comment);
    }
    if !paragraph.is_empty() {
        paragraphs.push(paragraph);
    }
    let title = paragraphs
        .first()
        .and_then(|line| line.split_once('—'))
        .map(|(_, rest)| rest.trim().to_string())
        .unwrap_or_default();
    let body = paragraphs.get(1).cloned().unwrap_or_default();
    first_sentences(format!("{title} {body}").trim(), 260)
}

/// Every rite in one module: `(how it is called, what it does)`, in source
/// order, taking each rite's own comment as its explanation.
#[must_use]
pub fn rites(source: &str) -> Vec<(String, String)> {
    let mut types: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    let mut rites = Vec::new();
    let mut paragraphs: Vec<String> = Vec::new();
    let mut paragraph = String::new();
    for line in source.lines() {
        let trimmed = line.trim();
        if let Some(comment) = trimmed.strip_prefix(';') {
            let comment = comment.trim();
            if comment.is_empty() || comment.starts_with('─') {
                if !paragraph.is_empty() {
                    paragraphs.push(std::mem::take(&mut paragraph));
                }
            } else {
                if !paragraph.is_empty() {
                    paragraph.push(' ');
                }
                paragraph.push_str(comment.trim_end_matches('─').trim());
            }
            continue;
        }
        // A blank line ends a paragraph: a section note above a rite is not
        // that rite's explanation, and merging the two explains neither.
        if !paragraph.is_empty() {
            paragraphs.push(std::mem::take(&mut paragraph));
        }
        if trimmed.is_empty() {
            continue;
        }
        if let Some((name, typed)) = declaration(trimmed) {
            types.insert(name, typed);
            // A declaration sits between a rite's comment and its definition;
            // it spends nothing.
            continue;
        }
        if let Some(signature) = signature(trimmed) {
            let explanation = gloss(&paragraphs, rite_name(&signature));
            let signature = match types.get(rite_name(&signature)) {
                Some(typed) => format!("{signature} : {typed}"),
                None => signature,
            };
            rites.push((signature, explanation));
        }
        // A line of code spends the comment above it, whichever it was: a
        // module header belongs to no rite, and a macro's body belongs to the
        // macro already listed.
        paragraphs.clear();
    }
    rites
}

/// `(_ summon ([Summon] Name Text) Being)` → `("summon", "Name × Text → Being")`:
/// a declared type, as a reader writes it.
fn declaration(line: &str) -> Option<(String, String)> {
    let body = line.strip_prefix("(_ ")?.strip_suffix(')')?;
    let forms = forms(body);
    let [name, domain, codomain, ..] = forms.as_slice() else {
        return None;
    };
    if name.starts_with(char::is_uppercase) {
        return None; // an alias, not a rite
    }
    Some((
        name.clone(),
        format!("{} → {}", render(domain, true), render(codomain, false)),
    ))
}

/// The top-level forms of `text`: atoms and balanced parentheses.
fn forms(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut current = String::new();
    for character in text.chars() {
        match character {
            '(' => {
                depth += 1;
                current.push(character);
            }
            ')' => {
                depth = depth.saturating_sub(1);
                current.push(character);
            }
            c if c.is_whitespace() && depth == 0 => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// One type, as a reader writes it: a product as `A × B`, `(? A)` as `?A`,
/// an arrow as `(A → B)`, the unit as `()`.
fn render(object: &str, top: bool) -> String {
    let object = object.trim();
    if object == "1" {
        return "()".into();
    }
    let Some(inner) = object.strip_prefix('(').and_then(|o| o.strip_suffix(')')) else {
        return object.to_string();
    };
    let parts = forms(inner);
    match parts.first().map(String::as_str) {
        Some("?") => format!("?{}", parts.get(1).cloned().unwrap_or_default()),
        Some("->") => format!(
            "({} → {})",
            render(parts.get(1).map_or("", String::as_str), false),
            render(parts.get(2).map_or("", String::as_str), false)
        ),
        Some(tag) if tag.starts_with('[') => {
            let factors: Vec<String> = parts[1..].iter().map(|part| render(part, false)).collect();
            let joined = factors.join(" × ");
            if top {
                joined
            } else {
                format!("({joined})")
            }
        }
        _ => object.to_string(),
    }
}

/// What `kaos universe guide` prints: the framework, in the order you need it.
///
/// This is also the whole of what Abraxas knows about the framework, so it
/// carries three things a bare listing does not: what each rite *does*, the
/// rituals a correct answer looks like, and the refusals the planner actually
/// hands back. A model given only names guesses, and every guess is an attempt
/// spent on repair rather than on the work.
#[must_use]
pub fn guide() -> String {
    let mut text = String::from(
        "THE PLEROMA\n\
         \n\
         The Pleroma is the Fullness: everything there is. It holds Aeons — realms,\n\
         each with its own Fate and its own gnosis — paired to one another in\n\
         syzygies. An Aeon holds Archons, the rulers of spheres (a workspace of\n\
         agents). Each Archon commands Powers, its lieutenants, and Angels, who do\n\
         the work. Fate (Heimarmene) is the standing instruction every being below\n\
         reads. A watch makes an Angel permanent. Gnosis is what an Aeon knows of\n\
         what happened in it. Sophia, when granted, gives a stuck Angel a hint.\n\
         Abraxas rules it all; the Demiurge — the background host — keeps it turning.\n\
         \n\
         A MYSTERY is a Rebis program that changes the Pleroma. It plans into\n\
         typed seals and is cast all-or-nothing, so a mystery that fails changes\n\
         nothing. A mystery fires no model — except through THEURGY (below):\n\
         (judge \"…\") gives a % gate a model's verdict, (consensus \"…\") three\n\
         voted verdicts, (ask \"…\") and (writ \"brief\") model-written text,\n\
         (staffed name objective) a court sized by judgement. A mystery that uses\n\
         them is ENACTED live when it is checked, and every call is paid: ask only\n\
         what judgement truly decides. Rites converge: an Angel emanated again with the same\n\
         task changes nothing, so casting twice leaves one Pleroma. A mystery is a\n\
         declaration of what should exist.\n\
         \n\
         HOW A RITE IS WRITTEN\n\
         \n\
         Every rite is a call in the framework below, written exactly as its\n\
         signature says: the same name, the same number of arguments, in the same\n\
         order. Every argument is a string — numbers too: (set-watch \"Warden\"\n\
         \"600\" \"...\"), never 600. A whole mystery is one parenthesised list:\n\
         \n\
         \x20 ((rite ...) (rite ...) (rite ...))\n\
         \n\
         TYPES. Every rite is typed — `name : Domain → Answer` below — and the\n\
         planner checks the whole mystery before a rite runs: a Fate where an Angel\n\
         belongs is refused. A rite written as an argument is performed first and\n\
         its answer used, so rites nest: (set-watch (emanate \"Warden\" \"...\")\n\
         \"600\" \"...\"). A court (several rites, like a crew) is bound with `=`\n\
         before it is handed on: (= court (crew ...) (place court \"lab\")).\n\
         \n\
         ARCHONS. (enthrone ...) answers the Archon it enthrones; (in-archon archon\n\
         (rites ...)) runs rites in that Archon's sphere, so Angels named in them\n\
         are its own. Angels are named plainly (\"Builder\"), or qualified\n\
         (\"Ledger/Builder\").\n\
         \n\
         THE FRAMEWORK\n",
    );
    for (module, source) in MODULES {
        if UNLISTED.contains(&module) {
            continue;
        }
        text.push_str(&format!("\n  (# {module})\n  {}\n", overview(source)));
        for (signature, gloss) in rites(source) {
            text.push_str(&format!("    {signature}"));
            if !gloss.is_empty() {
                text.push_str(&format!(" — {gloss}"));
            }
            text.push('\n');
        }
    }
    text.push_str(&examples());
    text.push_str(REFUSALS);
    text
}

/// Rituals that plan, one per shape a request usually has: `(what it is for,
/// the ritual)`.
///
/// A rite listing says what is callable; an example says what an answer looks
/// like — which arguments are prose and which are names, how much structure a
/// small request deserves, and where the rite for an existing God goes. They
/// are data rather than one block of prose so that the suite can plan every
/// one of them: an example the planner would refuse is worse than no example,
/// because Abraxas would copy it faithfully and spend its attempts finding out.
pub const EXAMPLE_RITUALS: [(&str, &str); 7] = [
    (
        "A court for a piece of work, in an Aeon that has no Fate yet:",
        "(\n\
      \x20 (constitution)\n\
      \x20 (in-archon (pantheon \"Ledger\" \"Make the billing tests trustworthy.\")\n\
      \x20   (guardian \"Warden\" \"900\" \"tested\" \"Every change to billing ships with a test that failed before it.\")))",
    ),
    (
        "A software organisation for a repository, in one call:",
        "((software-org \"Payments\" \"Keep the payments service correct and shipped.\" \"cargo test\"))",
    ),
    (
        "Work that wants an Aeon of its own and a court in it — a descent into the Kenoma:",
        "(\n\
      \x20 (descent \"Rebirth\" \"Rebuild the retrieval pipeline and prove it beats the current one.\")\n\
      \x20 (in-aeon \"Rebirth\" \"spend\" (ceiling \"model calls\" \"twenty dollars\")))",
    ),
    (
        "Work for an Archon that already rules — act in its sphere, do not\n\
         enthrone beside it — and a watch, typed end to end:",
        "(\n\
      \x20 (in-archon \"Ledger\"\n\
      \x20   ((command \"Ledger\" \"Reconcile the invoice totals against the ledger and report every mismatch.\")\n\
      \x20    (set-watch (emanate \"Auditor\" \"Re-run the reconciliation nightly.\")\n\
      \x20      \"3600\" \"Re-run the reconciliation. Answer nothing when the totals agree.\"))))",
    ),
    (
        "Let providence choose, and fence what must stay small and reversible:",
        "(\n\
      \x20 (choose-fewest '(pantheon \"Docs\" \"Keep the docs true.\") '(crew \"Docs\" \"Keep the docs true.\"))\n\
      \x20 (bounded \"10\" (reversibly (incident-response \"INC-7\" \"the login service\"))))",
    ),
    (
        "A Fate for everyone, revealed, with the age it begins:",
        "(\n\
      \x20 (age \"Evidence\" \"proof\" (gate \"a migration is safe\" \"a dry run against a copy of production, read and attached\")\n\
      \x20   \"Nothing ships on assertion from today.\")\n\
      \x20 (verify \"coverage\" \"the suite passes\" \"the command output of the run you are reporting\"))",
    ),
    (
        "An Aeon that brings forth its own Archons, unattended:",
        "((emanation (seeded-aeon)))",
    ),
];

/// The worked examples as the guide prints them.
fn examples() -> String {
    let mut text = String::from("\nMYSTERIES THAT PLAN\n\nEvery one of these plans as written.\n");
    for (caption, ritual) in EXAMPLE_RITUALS {
        text.push_str(&format!("\n{caption}\n\n"));
        for line in ritual.lines() {
            text.push_str(&format!("   {line}\n"));
        }
    }
    text.push_str(
        "\n\x20 kaos pleroma ritual new ledger      write it\n\
         \x20 kaos pleroma plan ledger            see the rites, change nothing\n\
         \x20 kaos pleroma cast ledger            cast them\n",
    );
    text
}

/// What the planner refuses, in the words it refuses it in.
///
/// Each of these was a real consultation spent on repair. A model that has
/// read them writes the rite that plans on the first attempt instead of
/// discovering the rule from an error message three attempts later.
const REFUSALS: &str = "\nWHAT THE PLANNER REFUSES\n\
     \n\
     A refused mystery changes nothing at all, so these cost attempts, not damage.\n\
     \n\
     - A TYPE MISMATCH. An argument whose type is not the one the signature\n\
     \x20 names: a Fate where an Angel belongs, a Name where an Aeon belongs. The\n\
     \x20 message names the rite and the position; pass what the signature says, or\n\
     \x20 bind the right thing with `=` first.\n\
     - ARITY MISMATCH. A rite called with the wrong number of arguments. Count\n\
     \x20 them against the signature every time.\n\
     - A VOICE WHERE A REACH BELONGS, OR A FATE WHERE ITS TEXT BELONGS. The voices\n\
     \x20 — prohibition, obligation, preference, gate, ceiling, manner — answer Text\n\
     \x20 and decree nothing; the shortcuts — forbid, require, prefer, verify, budget,\n\
     \x20 speak — decree a Fate. A reach takes a voice: (in-aeon \"lab\" \"spend\"\n\
     \x20 (ceiling \"model calls\" \"$20\")), never (budget ...).\n\
     - A NAME THAT IS NOT THERE. Acting on an Angel no Archon holds, or naming an\n\
     \x20 Aeon that does not exist. Every name must be one the Pleroma shows, or one\n\
     \x20 this mystery brings forth earlier.\n\
     - AN ANGEL WITH NO ARCHON. Angels serve an Archon; in an Aeon with none, or\n\
     \x20 when this mystery enthrones several, put them inside (in-archon archon (...)).\n\
     - A BOUND BROKEN. (bounded \"N\" ...) refuses a section that casts more\n\
     \x20 than N rites; (reversibly ...) refuses one that casts down, annihilates,\n\
     \x20 dethrones, forgets or dissolves.\n\
     - AN INTERVAL BELOW THE MINIMUM. A watch's seconds are a string, and a\n\
     \x20 minute is the floor.\n\
     - A PROMPT THAT IS NOT A RITE. Any string in executable position that is not\n\
     \x20 a rite. A mystery fires no model: it cannot ask a question or run a\n\
     \x20 command. Work like that is an Angel's task, not a rite.\n";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::universes::Registry;

    #[test]
    fn every_bundled_module_parses_and_resolves_beside_a_persons_rituals() {
        let root = std::env::temp_dir().join(format!("kaos-library-{}", crate::stamp()));
        let mut registry = Registry::open_in(&root).unwrap();
        let universe = registry.create("lib", "Lib").unwrap();
        for (name, source) in MODULES {
            rebis_lang::parse(source).unwrap_or_else(|e| panic!("{name} must parse: {e}"));
        }
        let modules = Modules::for_universe(&universe);
        let resolve = |name: &str| {
            modules
                .resolve(&ModuleName::try_from(name).unwrap())
                .unwrap()
        };
        assert!(resolve("pleroma/core").is_some());
        let everything = resolve("pleroma").unwrap();
        assert!(everything.contains("(# pleroma/hierarchies)"));
        assert!(
            !everything.contains("pleroma/test"),
            "tests and manifests import their own"
        );
        assert_eq!(
            resolve("universe/pantheon").as_deref(),
            Some("((# pleroma/hierarchies))"),
            "an old path resolves to its successor"
        );
        assert!(resolve("rituals/missing").is_none());
        save(&universe, "My Ritual", "(# pleroma/core)").unwrap();
        assert!(resolve("rituals/my-ritual").is_some());
        assert!(save(&universe, "bad", "(((").is_err());
        assert!(read(&universe, "my-ritual").is_ok());
        assert_eq!(written(&universe).len(), 1);
        set_genesis(&universe, "(# pleroma/emanation)").unwrap();
        assert!(genesis(&universe).is_some());
        set_genesis(&universe, "").unwrap();
        assert!(genesis(&universe).is_none());
        let guide = guide();
        assert!(guide.contains("(# pleroma/hierarchies)"));
        assert!(
            !guide.contains("pleroma/legacy"),
            "the old names are not taught"
        );
        assert!(
            guide.contains("(set-watch angel seconds vigil) : Angel × Seconds × Text → Angel"),
            "the guide carries every rite's type"
        );
        std::fs::remove_dir_all(&root).ok();
    }
}
