//! One being per Pleroma speaks with Abraxas: its steward.
//!
//! Abraxas used to address every Archon directly: it reviewed each God's
//! report, re-verified it with its own commands and charged individual
//! Angels across Gods — 1,364 shell commands against 2 rites over 127 turns.
//! The hierarchy below it existed and was bypassed. Now each Pleroma names
//! one Archon its steward. Abraxas charges only the steward's Power; every
//! other Archon reports to the steward, which charges, links and founds what
//! the work needs inside the Pleroma. Abraxas hears only what the steward
//! raises to it.
//!
//! A steward is recorded on the catalogue entry, set by the `(steward archon)`
//! mystery (a `remember` fact with the verb [`VERB`], so the Rite enum is
//! unchanged and the chronicle says who stewards and since when). A Pleroma
//! with no steward behaves as before for its Gods' reports; Abraxas's only
//! work there is to name or found one.

use std::path::Path;

use crate::multiverse::{Catalog, Multiverse};
use crate::rite::Rite;

/// The chronicle verb that designates a steward.
pub const VERB: &str = "stewards";

/// Whether a God workspace exists in `store`.
fn exists(store: &Path, god: &str) -> bool {
    store.join(god).join("workspace.json").is_file()
}

/// A God's display name, from its `meta.json`, else its id.
#[must_use]
pub fn name_of(store: &Path, god: &str) -> String {
    std::fs::read_to_string(store.join(god).join("meta.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|meta| meta["name"].as_str().map(str::to_string))
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| god.to_string())
}

/// The steward God of `multiverse`: the one recorded, while its workspace
/// still exists; else, when the Pleroma holds exactly one Archon, that one —
/// a Pleroma of one has nobody else to speak for it.
#[must_use]
pub fn of(catalog: &Catalog, multiverse: &Multiverse) -> Option<String> {
    let store = crate::god_store_of(&catalog.root);
    match catalog.steward_id(multiverse) {
        // Named before it was founded (a host founds queued Archons later).
        Some(recorded) if recorded.starts_with("name:") => {
            if let Some(god) = find_god(&store, multiverse, &recorded["name:".len()..]) {
                return Some(god);
            }
        }
        Some(god) if exists(&store, &god) => return Some(god),
        _ => {}
    }
    let registry = multiverse.registry_where_it_exists()?;
    let mut gods = registry
        .placements()
        .into_keys()
        .filter(|god| exists(&store, god));
    match (gods.next(), gods.next()) {
        (Some(only), None) => Some(only),
        _ => None,
    }
}

/// The steward of the Pleroma a God lives in, with that Pleroma.
#[must_use]
pub fn of_god(catalogue: &Path, god: &str) -> Option<(Multiverse, String)> {
    let catalog = Catalog::open_in(catalogue).ok()?;
    let home = catalog.home_of(god);
    of(&catalog, &home).map(|steward| (home, steward))
}

/// Find a God in `store` by id or (case-insensitive) display name, among the
/// Gods placed in `multiverse`.
fn find_god(store: &Path, multiverse: &Multiverse, selector: &str) -> Option<String> {
    let selector = selector.trim();
    let registry = multiverse.registry().ok()?;
    let placed: Vec<String> = registry.placements().into_keys().collect();
    placed
        .iter()
        .find(|god| god.as_str() == selector)
        .or_else(|| {
            placed
                .iter()
                .find(|god| name_of(store, god).eq_ignore_ascii_case(selector))
        })
        .cloned()
}

/// Whether `being` names a God's Power (agent 0): by its own name or the
/// God's display name, which is how `(command "Archon" ...)` addresses it.
fn is_power(store: &Path, god: &str, being: &str) -> bool {
    if name_of(store, god).eq_ignore_ascii_case(being) {
        return true;
    }
    std::fs::read_to_string(store.join(god).join("workspace.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|state| {
            state["agents"].as_array()?.iter().find(|agent| agent["id"] == 0).cloned()
        })
        .and_then(|power| power["name"].as_str().map(str::to_string))
        .is_some_and(|name| name.eq_ignore_ascii_case(being))
}

/// Record the steward named by an applied `stewards` fact. `founded` resolves
/// a God the same casting founded by name.
///
/// An Archon not founded yet is recorded by name and resolved when it is.
///
/// # Errors
///
/// When the catalogue cannot be written.
pub fn designate(
    registry_root: &Path,
    selector: &str,
    mut founded: impl FnMut(&str) -> Option<String>,
) -> Result<String, String> {
    let (mut catalog, multiverse) = Catalog::around(registry_root)?;
    let store = crate::god_store_of(&catalog.root);
    let named = selector.trim();
    let bare = named.strip_prefix("name:").unwrap_or(named);
    let god = founded(bare)
        .or_else(|| find_god(&store, &multiverse, bare))
        // Founded by this mystery but queued for a host: keep the name, and
        // [`of`] resolves it once the Archon exists.
        .unwrap_or_else(|| format!("name:{bare}"));
    catalog.set_steward(&multiverse, Some(&god))?;
    Ok(god)
}

/// What a God's Power reads about its place in the Pleroma: the steward
/// learns it runs the Pleroma; every other root learns who it reports to.
/// `None` for a Pleroma with no steward, and for beings other than agent 0.
#[must_use]
pub fn doctrine(store: &Path, god: &str, being: u64) -> Option<String> {
    if being != 0 {
        return None;
    }
    let catalogue = crate::universe_dir_in(store);
    let (multiverse, steward) = of_god(&catalogue, god)?;
    if steward != god {
        let name = name_of(store, &steward);
        return Some(format!(
            "\nYOUR PLEROMA'S STEWARD is {name}. You report to it, not to Abraxas: your \
             finished answers reach it automatically. Settle what you can with the Archons \
             around you directly (bash `kaos pleroma send \"Archon\" \"message\" --from \
             \"<your Archon>/<your name>\"`); bring {name} only what needs its decision or \
             what you cannot settle. Do not send acknowledgements.\n"
        ));
    }
    let others: Vec<String> = multiverse
        .registry()
        .map(|registry| registry.placements().into_keys().collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|other| other != god && exists(store, other))
        .map(|other| name_of(store, &other))
        .collect();
    let archons = if others.is_empty() {
        "none yet".to_string()
    } else {
        others.join(", ")
    };
    Some(format!(
        "\nYOU ARE THE STEWARD OF THE PLEROMA {}. Abraxas speaks to you and to no other \
         being here; every other Archon reports to you. Archons in your Pleroma: {archons}. \
         Run it: hand work to the Archon suited to it (bash `kaos pleroma send \"Archon\" \
         \"brief\" --from \"<your Archon>/<your name>\"`, an Archon alone reaches its Power), \
         found new Archons or Angels when nothing suits, link Archons that should talk, and \
         recover stalled ones. Do not do their work and do not re-verify what they report; \
         ask the reporter for missing evidence. Their reports arrive as your charges; answer \
         with action, never acknowledgement. Raise to Abraxas only what needs the person — \
         a decision, a permission, money — or what the Pleroma cannot settle, and say so \
         plainly with a question.\n",
        multiverse.name
    ))
}

/// Where a God's root report goes: `Some(steward)` when its Pleroma has a
/// steward and it is not that steward, `None` when it rises to Abraxas.
#[must_use]
pub fn report_target(catalogue: &Path, god: &str) -> Option<String> {
    of_god(catalogue, god)
        .map(|(_, steward)| steward)
        .filter(|steward| steward != god)
}

/// Deliver a root God's finished report to its Pleroma's steward, or say it
/// should rise to Abraxas (`Ok(false)`). An acknowledgement is not mail and is
/// dropped (`Ok(true)`): it would wake the steward for nothing.
///
/// # Errors
///
/// When the steward exists but the letter cannot be delivered (the caller
/// then lets the report rise, so nothing is lost).
pub fn route_report(catalogue: &Path, god: &str, god_name: &str, kind: &str, text: &str) -> Result<bool, String> {
    let Some(steward) = report_target(catalogue, god) else {
        return Ok(false);
    };
    let letter = format!("REPORT FROM {god_name} ({kind}):\n\n{}", text.trim());
    match crate::mail::send(&steward, &letter, &format!("{god_name}/{god_name}")) {
        Ok(_) => Ok(true),
        Err(error) if error.starts_with("not sent: an acknowledgement") => Ok(true),
        Err(error) => Err(error),
    }
}

/// Hold Abraxas's mystery to the one being it may address in this Pleroma.
///
/// An empty Pleroma admits anything: there is no one to go through yet.
/// Otherwise allowed: a new Pleroma; naming a steward (`stewards` fact) and founding
/// the Archon it names; rites inside that newly founded steward; and charges,
/// resumes and attunements of the steward's Power. Everything else — laws,
/// Aeons, other Archons' beings — is the steward's to decide.
///
/// # Errors
///
/// A refusal Abraxas can repair, naming the steward and the rite to write.
pub fn admit_abraxas(registry_root: &Path, rites: &[Rite]) -> Result<(), String> {
    let Ok((catalog, multiverse)) = Catalog::around(registry_root) else {
        return Ok(());
    };
    let store = crate::god_store_of(&catalog.root);
    let steward = of(&catalog, &multiverse);
    // An empty Pleroma has nobody to speak to yet: Abraxas builds it, and
    // the first Archon it founds is its steward (see [`of`]).
    let empty = multiverse.registry_where_it_exists().is_none_or(|registry| {
        !registry
            .placements()
            .into_keys()
            .any(|god| exists(&store, &god))
    });
    if steward.is_none() && empty {
        return Ok(());
    }
    let designated: Vec<String> = rites
        .iter()
        .filter_map(|rite| match rite {
            Rite::Remember { verb, subject, .. } if verb == VERB => Some(
                subject.trim().trim_start_matches("name:").to_string(),
            ),
            _ => None,
        })
        .collect();
    let founded_steward = |name: &str| {
        designated
            .iter()
            .any(|designated| designated.eq_ignore_ascii_case(name.trim()))
    };
    let steward_god = |god: &str| {
        let god = god.trim();
        if let Some(name) = god.strip_prefix("name:") {
            return founded_steward(name);
        }
        steward.as_deref() == Some(god)
            || designated.iter().any(|name| {
                find_god(&store, &multiverse, name).as_deref() == Some(god)
            })
    };
    let steward_power = |god: &str, being: &str| {
        let being = being.trim();
        being.is_empty() || being == "0" || is_power(&store, god, being)
    };
    let mut refused = Vec::new();
    for rite in rites {
        let fine = match rite {
            Rite::Pleroma { .. } => true,
            Rite::Remember { verb, .. } => verb == VERB,
            Rite::Found { name, .. } => founded_steward(name),
            Rite::Charge { god, being, .. }
            | Rite::Resume { god, being }
            | Rite::Attune { god, being, .. } => {
                steward_god(god) && (steward_power(god, being) || god.starts_with("name:"))
            }
            // Building the household of a steward founded in this mystery.
            Rite::Invoke { god, .. }
            | Rite::Bind { god, .. }
            | Rite::Consecrate { god, .. } => god.starts_with("name:") && steward_god(god),
            _ => false,
        };
        if !fine {
            refused.push(rite.describe());
        }
    }
    if refused.is_empty() {
        return Ok(());
    }
    let shown = refused
        .iter()
        .take(4)
        .map(|rite| format!("  - {rite}"))
        .collect::<Vec<_>>()
        .join("\n");
    Err(match steward {
        Some(god) => {
            let name = name_of(&store, &god);
            format!(
                "Abraxas speaks to one being in the Pleroma {}: its steward, {name}. These rites go \
                 past it:\n{shown}\nCharge the steward with \
                 the outcome instead and let it decide who does what: (command \"{name}\" \
                 \"the goal, where, and how to check it is done\").",
                multiverse.name
            )
        }
        None => format!(
            "The Pleroma {} has no steward, and Abraxas speaks only to a steward. These rites go past \
             any steward:\n{shown}\nName an existing Archon (steward \"Archon\"), or \
             found one with (steward (enthrone \"Steward\" \"Run this Pleroma: ...\")); then \
             charge it with (command \"Steward\" \"...\").",
            multiverse.name
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::root::Root;

    /// A scratch Pleroma with two placed Archons, Hub and Shop.
    fn world(name: &str) -> (Root, std::path::PathBuf) {
        let project = std::env::temp_dir().join(format!(
            "kaos-steward-{name}-{}-{}",
            std::process::id(),
            crate::stamp()
        ));
        let root = Root::Project(project.clone());
        root.scoped(|| {
            let store = root.god_store();
            let catalog = Catalog::open_in(&crate::universe_dir_in(&store)).unwrap();
            let registry = catalog.open_one().registry().unwrap();
            for (id, name) in [("a1", "Hub"), ("b2", "Shop")] {
                crate::atomic_write(
                    &store.join(id).join("workspace.json"),
                    &serde_json::json!({"version":1,"cwd":"/tmp","agents":[
                        {"id":0,"name":name,"role":"manager","manager":null,"status":"idle","queue":[]}
                    ]})
                    .to_string(),
                )
                .unwrap();
                crate::atomic_write(
                    &store.join(id).join("meta.json"),
                    &serde_json::json!({"name": name}).to_string(),
                )
                .unwrap();
                registry.place(id, &registry.active()).unwrap();
            }
        });
        (root, project)
    }

    fn charge(god: &str) -> Rite {
        Rite::Charge { god: god.into(), being: "0".into(), message: "do it".into() }
    }

    #[test]
    fn abraxas_speaks_only_to_the_steward() {
        let (root, project) = world("admit");
        root.scoped(|| {
            let catalogue = crate::universe_dir_in(&root.god_store());
            let registry_root = catalogue.clone();
            // Two Archons, nobody named: only naming one is admitted.
            let refused = admit_abraxas(&registry_root, &[charge("b2")]).unwrap_err();
            assert!(refused.contains("has no steward"), "{refused}");
            let naming = Rite::Remember {
                universe: "origin".into(),
                subject: "Hub".into(),
                verb: VERB.into(),
                object: "pleroma".into(),
                text: String::new(),
            };
            admit_abraxas(&registry_root, &[naming, charge("a1")]).unwrap();

            designate(&registry_root, "Hub", |_| None).unwrap();
            assert_eq!(of_god(&catalogue, "b2").unwrap().1, "a1");
            admit_abraxas(&registry_root, &[charge("a1")]).unwrap();
            let refused = admit_abraxas(&registry_root, &[charge("b2")]).unwrap_err();
            assert!(refused.contains("its steward, Hub"), "{refused}");
            assert!(refused.contains("(command \"Hub\""), "{refused}");
            // A worker of the steward is the steward's to charge, too.
            let worker = Rite::Charge { god: "a1".into(), being: "3".into(), message: "x".into() };
            assert!(admit_abraxas(&registry_root, &[worker]).is_err());
            // `(command "Hub" ...)` names the Power by name.
            let by_name = Rite::Charge { god: "a1".into(), being: "Hub".into(), message: "x".into() };
            admit_abraxas(&registry_root, &[by_name]).unwrap();

            // Who reports where, and what each Power is told.
            assert_eq!(report_target(&catalogue, "b2").as_deref(), Some("a1"));
            assert_eq!(report_target(&catalogue, "a1"), None);
            let store = root.god_store();
            assert!(doctrine(&store, "a1", 0).unwrap().contains("YOU ARE THE STEWARD"));
            assert!(doctrine(&store, "a1", 0).unwrap().contains("Shop"));
            assert!(doctrine(&store, "b2", 0).unwrap().contains("STEWARD is Hub"));
            assert!(doctrine(&store, "b2", 1).is_none());
        });
        let _ = std::fs::remove_dir_all(project);
    }

    #[test]
    fn a_report_goes_to_the_steward_and_an_acknowledgement_nowhere() {
        let (root, project) = world("route");
        root.scoped(|| {
            let catalogue = crate::universe_dir_in(&root.god_store());
            // No steward: the report rises to Abraxas.
            assert!(!route_report(&catalogue, "b2", "Shop", "update", "Shipped v2.").unwrap());
            designate(&catalogue, "Hub", |_| None).unwrap();
            assert!(route_report(&catalogue, "b2", "Shop", "update", "Shipped v2; 14 tests pass.").unwrap());
            assert!(route_report(&catalogue, "b2", "Shop", "update", "OK").unwrap());
            // The steward's own report rises.
            assert!(!route_report(&catalogue, "a1", "Hub", "question", "Raise the budget?").unwrap());
            let store = root.god_store();
            let state: serde_json::Value = serde_json::from_str(
                &std::fs::read_to_string(store.join("a1/workspace.json")).unwrap(),
            )
            .unwrap();
            let queue = state["agents"][0]["queue"].to_string();
            let inbox = std::fs::read_dir(store.join("a1/mail/inbox"))
                .map(|dir| dir.count())
                .unwrap_or(0);
            assert!(
                queue.contains("REPORT FROM Shop") || inbox == 1,
                "the steward holds exactly the one real report: {queue}"
            );
            assert!(!queue.contains("\"OK\""));
        });
        let _ = std::fs::remove_dir_all(project);
    }
}
