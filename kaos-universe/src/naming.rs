//! Generated names: every universe, God and being gets a real one.
//!
//! A multiverse of things called "God", "Untitled God" and "Universe 3" is a
//! registry nobody can read. Every surface that creates something without
//! being given a name asks this module for one, and the names it hands out
//! are proper nouns in the house style the framework already writes in — a
//! God named `Ledger`, a universe named `Vespera`, a being named for the
//! craft it was summoned to do.
//!
//! Two guarantees matter. Names handed out *live* (a stamp suffix) are unique
//! enough that two Gods founded in the same millisecond do not converge into
//! one; names handed out *deterministically* from an id ([`for_id`]) are
//! stable, so a workspace that predates naming reads back as the same name
//! every time instead of an anonymous "Untitled".

use crate::stamp;

/// Worlds a ritual might open, in the register of the framework.
const UNIVERSES: [&str; 16] = [
    "Aethera", "Nyxos", "Vespera", "Aurelia", "Thalassa", "Zephyra", "Erebia", "Solmara",
    "Okeanos", "Astraea", "Elysion", "Hyperion", "Borealis", "Eosphora", "Umbriel", "Khaion",
];

/// Multiverses: the things above worlds, named grander.
const MULTIVERSES: [&str; 12] = [
    "Pleroma",
    "Ouroboros",
    "Ginnungagap",
    "Brahmanda",
    "Taiji",
    "Ananke",
    "Yggdrasil",
    "Tiamat",
    "Nun",
    "Ain-Soph",
    "Monade",
    "Tirnanog",
];

/// Gods: the managers of work, named as deities and personifications are.
const GODS: [&str; 20] = [
    "Mnemosyne",
    "Hermes",
    "Hestia",
    "Janus",
    "Veritas",
    "Aion",
    "Nemesis",
    "Eunomia",
    "Iris",
    "Selene",
    "Helios",
    "Themis",
    "Aether",
    "Nyx",
    "Terminus",
    "Minerva",
    "Vesta",
    "Harpocrates",
    "Eiresione",
    "Kairos",
];

/// Beings: the workers, named for mythic craft — builders, messengers,
/// keepers of records — which is what a worker is.
const WORKERS: [&str; 18] = [
    "Daedalos",
    "Hephaistos",
    "Argos",
    "Talos",
    "Kalliope",
    "Klio",
    "Ourania",
    "Brontes",
    "Steropes",
    "Arachne",
    "Ictinus",
    "Kallikrates",
    "Phidias",
    "Euclid",
    "Herodot",
    "Pindar",
    "Sappho",
    "Ikaros",
];

/// A fresh universe name: a world, made distinct by the moment it was asked
/// for. The registry still refuses an id collision on its own; the suffix
/// keeps two universes opened in the same tick from sharing a name and
/// reading as one.
#[must_use]
pub fn universe() -> String {
    fresh(UNIVERSES[(stamp() as usize) % UNIVERSES.len()])
}

/// A fresh multiverse name.
#[must_use]
pub fn multiverse() -> String {
    fresh(MULTIVERSES[(stamp() as usize) % MULTIVERSES.len()])
}

/// A fresh God name: what a founding with no name of its own is called.
#[must_use]
pub fn god() -> String {
    fresh(GODS[(stamp() as usize) % GODS.len()])
}

/// A fresh being name, for the `role` it will hold and the `task` it was
/// summoned to. Managers are named as Gods are; workers as craftfolk are.
#[must_use]
pub fn agent(task: &str, role: &str) -> String {
    let _ = task;
    let list: &[&str] = if role == "manager" { &GODS } else { &WORKERS };
    fresh(list[(stamp() as usize) % list.len()])
}

/// The name a God with no recorded name reads back as, derived from its id.
///
/// Deterministic on purpose: a God created before names were generated must
/// show the same name in every listing, in every window, on every tick — an
/// anonymous thing with a different name each time would be worse than one
/// with a fixed invented one.
#[must_use]
pub fn for_id(id: &str) -> String {
    let seed = id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    GODS[(seed % GODS.len() as u64) as usize].to_string()
}

/// `Vespera` → `Vespera-1a2b`: the same name with a short stamp and a count,
/// so two things named in the same millisecond stay distinct. Convergence is
/// for names a person chose, never for two things named in one breath.
fn fresh(base: &str) -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{base}-{:x}{:x}", stamp() % 0xffff, n % 0xf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_proper_distinct_and_deterministic_where_they_must_be() {
        for name in [
            universe(),
            multiverse(),
            god(),
            agent("count", "worker"),
            agent("rule", "manager"),
        ] {
            assert!(!name.is_empty());
            assert!(
                !name.eq_ignore_ascii_case("god")
                    && !name.eq_ignore_ascii_case("untitled")
                    && !name.contains("Untitled"),
                "{name} is a placeholder, not a name"
            );
        }
        // Two asks in a row always differ — convergence is for names a person
        // chose, never for two things named in one breath.
        let first = god();
        let second = god();
        assert_ne!(first, second, "the suffix keeps same-tick names apart");
        // A legacy id reads back as the same invented name every time.
        assert_eq!(for_id("a1b2c3"), for_id("a1b2c3"));
        assert_ne!(for_id("a1b2c3"), for_id("deadbeef"));
    }
}
