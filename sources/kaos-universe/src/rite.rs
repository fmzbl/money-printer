//! Rites: the typed effects a ritual can have.
//!
//! Nothing else changes the Universe. A ritual is planned into a list of these
//! and nothing is applied until the whole program succeeded, so a ritual that
//! fails halfway leaves no half-built pantheon behind.
//!
//! Rites divide by who can carry them out. A [`Scope::Multiverse`] or
//! [`Scope::Universe`] rite is files — a registry entry, a law, a fact — and
//! any host can apply it, including a shell. A [`Scope::God`] rite needs a
//! running God workspace, because it creates or moves agents; a terminal leaves
//! those in that God's inbox, where the window applies them the moment it has
//! the workspace open.

use serde_json::{json, Value};

use crate::hints::Grant;
use crate::law::Law;
use crate::vigil::Vigil;

/// Who has to be running for a rite to happen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    /// The registry of universes itself.
    Multiverse,
    /// One universe's files: laws, memory, rituals.
    Universe,
    /// One God's agents. Needs that God open in a host with a runtime.
    God,
}

/// One effect.
#[derive(Clone, Debug, PartialEq)]
pub enum Rite {
    /// Create or reuse a being in a God. `under` is empty for the God itself.
    Invoke {
        god: String,
        name: String,
        role: String,
        under: String,
        model: String,
        domain: String,
    },
    /// Give a being a message; it wakes to act on it.
    Charge {
        god: String,
        being: String,
        message: String,
    },
    /// A peer link, so two beings may talk without their manager relaying.
    Bind { god: String, a: String, b: String },
    /// Make a being permanent.
    Consecrate {
        god: String,
        being: String,
        vigil: Vigil,
    },
    /// End a being's vigil.
    Release { god: String, being: String },
    /// Stop a being and its branch.
    Banish { god: String, being: String },
    /// Un-stop a being: run its last assignment again.
    Resume { god: String, being: String },
    /// Remove a being and its branch entirely: its transcript, its links, its
    /// mail. Stopping is reversible; this is not.
    Erase { god: String, being: String },
    /// Remove a God: its workspace, its agents, its programs and its history.
    Unmake { god: String },
    /// Set the model a being thinks with from its next turn. `being` "0" is
    /// the God itself.
    Attune {
        god: String,
        being: String,
        model: String,
    },
    /// Forget a universe's memory: every fact it has kept.
    Forget { universe: String },
    /// Publish a Rebis program in a God's Programs panel.
    Inscribe {
        god: String,
        title: String,
        explanation: String,
        source: String,
    },
    /// Found a God in a universe and wake it with an objective.
    Found {
        universe: String,
        name: String,
        objective: String,
        /// What asked for it: a person, a ritual, or the universe's own genesis.
        by: String,
    },
    /// Decree or replace a law.
    Decree { universe: String, law: Law },
    /// Repeal a law by name.
    Repeal { universe: String, name: String },
    /// Give a universe's beings hint shots, or one God's beings.
    Grant { universe: String, grant: Grant },
    /// Take a hint grant away: `god` empty for the universe-wide one.
    Withhold { universe: String, god: String },
    /// A message to the top-level God of every God the proclamation reaches.
    Proclaim { universe: String, text: String },
    /// Write one fact into the chronicle.
    Remember {
        universe: String,
        subject: String,
        verb: String,
        object: String,
        text: String,
    },
    /// Create a universe.
    Create { name: String },
    /// Bring forth a Pleroma: a multiverse of its own in the catalogue, with
    /// its own Aeons, Fates and gnosis. Nothing crosses between two of them
    /// but Abraxas.
    Pleroma { name: String },
    /// Bond one universe to another, with the flows that cross it.
    Bond {
        from: String,
        to: String,
        flows: Vec<String>,
    },
    /// Remove a bond.
    Unbond { from: String, to: String },
    /// Move a God into a universe.
    Place { god: String, universe: String },
    /// Delete a universe. What happens to its Gods is the `gods` field: they
    /// return to `origin` with their workspaces, or are unmade with it.
    Dissolve {
        universe: String,
        gods: crate::universes::Gods,
    },
}

impl Rite {
    #[must_use]
    pub const fn scope(&self) -> Scope {
        match self {
            Self::Invoke { .. }
            | Self::Charge { .. }
            | Self::Bind { .. }
            | Self::Consecrate { .. }
            | Self::Release { .. }
            | Self::Banish { .. }
            | Self::Resume { .. }
            | Self::Erase { .. }
            | Self::Unmake { .. }
            | Self::Attune { .. }
            | Self::Inscribe { .. } => Scope::God,
            Self::Decree { .. }
            | Self::Repeal { .. }
            | Self::Grant { .. }
            | Self::Withhold { .. }
            | Self::Proclaim { .. }
            | Self::Remember { .. }
            | Self::Forget { .. }
            | Self::Found { .. } => Scope::Universe,
            Self::Create { .. }
            | Self::Pleroma { .. }
            | Self::Bond { .. }
            | Self::Unbond { .. }
            | Self::Place { .. }
            | Self::Dissolve { .. } => Scope::Multiverse,
        }
    }

    /// The God this rite acts on, when it acts on one.
    #[must_use]
    pub fn god(&self) -> Option<&str> {
        match self {
            Self::Invoke { god, .. }
            | Self::Charge { god, .. }
            | Self::Bind { god, .. }
            | Self::Consecrate { god, .. }
            | Self::Release { god, .. }
            | Self::Banish { god, .. }
            | Self::Resume { god, .. }
            | Self::Erase { god, .. }
            | Self::Unmake { god }
            | Self::Attune { god, .. }
            | Self::Inscribe { god, .. } => Some(god),
            _ => None,
        }
    }

    /// The same rite addressed to another God — how a rite written for
    /// `name:<God>` reaches that God once founding has given it an id.
    #[must_use]
    pub fn for_god(&self, id: &str) -> Self {
        let mut rite = self.clone();
        match &mut rite {
            Self::Invoke { god, .. }
            | Self::Charge { god, .. }
            | Self::Bind { god, .. }
            | Self::Consecrate { god, .. }
            | Self::Release { god, .. }
            | Self::Banish { god, .. }
            | Self::Resume { god, .. }
            | Self::Erase { god, .. }
            | Self::Unmake { god }
            | Self::Attune { god, .. }
            | Self::Inscribe { god, .. } => *god = id.to_string(),
            _ => {}
        }
        rite
    }

    /// Whether applying this destroys work that cannot be recovered. Hosts ask
    /// before these, however much authority the caster has.
    #[must_use]
    pub const fn destructive(&self) -> bool {
        matches!(
            self,
            Self::Banish { .. }
                | Self::Dissolve { .. }
                | Self::Erase { .. }
                | Self::Unmake { .. }
                | Self::Forget { .. }
        )
    }

    /// One line a person can read without knowing the protocol.
    #[must_use]
    pub fn describe(&self) -> String {
        // An Archon still being enthroned is addressed `name:<Archon>` on the
        // wire; a person reads its name.
        fn archon(god: &str) -> &str {
            god.strip_prefix("name:").unwrap_or(god)
        }
        match self {
            Self::Invoke {
                name,
                role,
                under,
                god,
                domain,
                ..
            } => format!(
                "{} {name:?} for archon {}{} · {}",
                if role == "manager" {
                    "invest power"
                } else {
                    "emanate angel"
                },
                archon(god),
                if under.is_empty() {
                    String::new()
                } else {
                    format!(" under {under}")
                },
                excerpt(domain)
            ),
            Self::Charge { being, message, .. } => {
                format!("command {being} · {}", excerpt(message))
            }
            Self::Bind { a, b, .. } => format!("yoke {a} ↔ {b}"),
            Self::Consecrate { being, vigil, .. } => format!(
                "set {being} to watch · every {}s · {}",
                vigil.every,
                excerpt(&vigil.charge)
            ),
            Self::Release { being, .. } => format!("release {being} from its watch"),
            Self::Banish { being, .. } => format!("cast down {being} and all below it"),
            Self::Resume { being, .. } => format!("raise {being} to its last task"),
            Self::Erase { being, god } => {
                format!(
                    "annihilate {being} and all below it in archon {}",
                    archon(god)
                )
            }
            Self::Unmake { god } => {
                format!("dethrone archon {}, with its whole sphere", archon(god))
            }
            Self::Attune { god, being, model } => {
                if being == "0" {
                    format!("ensoul archon {} with {model}", archon(god))
                } else {
                    format!("ensoul {being} of archon {} with {model}", archon(god))
                }
            }
            Self::Forget { universe } => format!("aeon {universe} forgets all it knew"),
            Self::Inscribe { title, god, .. } => {
                format!("inscribe program {title:?} in archon {}", archon(god))
            }
            Self::Found {
                name,
                universe,
                objective,
                ..
            } => {
                format!(
                    "enthrone archon {name:?} in aeon {universe} · {}",
                    excerpt(objective)
                )
            }
            Self::Decree { universe, law } => format!(
                "decree fate {:?} in aeon {universe}{} · {}",
                law.name,
                if law.god.is_empty() {
                    String::new()
                } else {
                    format!(" for archon {} alone", archon(&law.god))
                },
                excerpt(&law.text)
            ),
            Self::Repeal { universe, name } => format!("repeal fate {name:?} in aeon {universe}"),
            Self::Grant { universe, grant } => format!(
                "grant {}{} in aeon {universe}",
                grant.describe(),
                if grant.god.is_empty() {
                    String::new()
                } else {
                    format!(" to archon {}", archon(&grant.god))
                }
            ),
            Self::Withhold { universe, god } => {
                if god.is_empty() {
                    format!("withhold sophia in aeon {universe}")
                } else {
                    format!(
                        "withhold archon {}'s own sophia in aeon {universe}",
                        archon(god)
                    )
                }
            }
            Self::Proclaim { universe, text } => {
                format!("reveal across aeon {universe} · {}", excerpt(text))
            }
            Self::Remember {
                subject,
                verb,
                object,
                ..
            } => {
                format!("remember {subject} {verb} {object}")
            }
            Self::Create { name } => format!("bring forth aeon {name:?}"),
            Self::Pleroma { name } => format!("bring forth the Pleroma {name:?}"),
            Self::Bond { from, to, flows } => {
                format!("syzygy {from} ← {to} carrying {}", flows.join(", "))
            }
            Self::Unbond { from, to } => format!("sever syzygy {from} ← {to}"),
            Self::Place { god, universe } => {
                format!("place archon {} in aeon {universe}", archon(god))
            }
            Self::Dissolve { universe, gods } => match gods {
                crate::universes::Gods::Return => format!("dissolve aeon {universe}"),
                crate::universes::Gods::Unmake => {
                    format!("dissolve aeon {universe} and dethrone its archons with their spheres")
                }
            },
        }
    }

    #[must_use]
    pub fn saved(&self) -> Value {
        match self {
            Self::Invoke {
                god,
                name,
                role,
                under,
                model,
                domain,
            } => json!({"rite":"invoke",
                "god":god,"name":name,"role":role,"under":under,"model":model,"domain":domain}),
            Self::Charge {
                god,
                being,
                message,
            } => {
                json!({"rite":"charge","god":god,"being":being,"message":message})
            }
            Self::Bind { god, a, b } => json!({"rite":"bind","god":god,"a":a,"b":b}),
            Self::Consecrate { god, being, vigil } => {
                json!({"rite":"consecrate","god":god,"being":being,"vigil":vigil.saved()})
            }
            Self::Release { god, being } => json!({"rite":"release","god":god,"being":being}),
            Self::Banish { god, being } => json!({"rite":"banish","god":god,"being":being}),
            Self::Resume { god, being } => json!({"rite":"resume","god":god,"being":being}),
            Self::Erase { god, being } => json!({"rite":"erase","god":god,"being":being}),
            Self::Unmake { god } => json!({"rite":"unmake","god":god}),
            Self::Attune { god, being, model } => {
                json!({"rite":"attune","god":god,"being":being,"model":model})
            }
            Self::Forget { universe } => json!({"rite":"forget","universe":universe}),
            Self::Inscribe {
                god,
                title,
                explanation,
                source,
            } => json!({"rite":"inscribe",
                "god":god,"title":title,"explanation":explanation,"source":source}),
            Self::Found {
                universe,
                name,
                objective,
                by,
            } => json!({"rite":"found",
                "universe":universe,"name":name,"objective":objective,"by":by}),
            Self::Decree { universe, law } => {
                json!({"rite":"decree","universe":universe,"law":law.saved()})
            }
            Self::Repeal { universe, name } => {
                json!({"rite":"repeal","universe":universe,"name":name})
            }
            Self::Grant { universe, grant } => {
                json!({"rite":"grant","universe":universe,"grant":grant.saved()})
            }
            Self::Withhold { universe, god } => {
                json!({"rite":"withhold","universe":universe,"god":god})
            }
            Self::Proclaim { universe, text } => {
                json!({"rite":"proclaim","universe":universe,"text":text})
            }
            Self::Remember {
                universe,
                subject,
                verb,
                object,
                text,
            } => json!({"rite":"remember",
                "universe":universe,"subject":subject,"verb":verb,"object":object,"text":text}),
            Self::Create { name } => json!({"rite":"create","name":name}),
            Self::Pleroma { name } => json!({"rite":"pleroma","name":name}),
            Self::Bond { from, to, flows } => {
                json!({"rite":"bond","from":from,"to":to,"flows":flows})
            }
            Self::Unbond { from, to } => json!({"rite":"unbond","from":from,"to":to}),
            Self::Place { god, universe } => json!({"rite":"place","god":god,"universe":universe}),
            Self::Dissolve { universe, gods } => {
                json!({"rite":"dissolve","universe":universe,"gods":gods.label()})
            }
        }
    }

    /// Read a rite back from a casting file.
    ///
    /// # Errors
    ///
    /// Returns a message when the value names no rite or omits a field.
    pub fn restored(value: &Value) -> Result<Self, String> {
        let text = |key: &str| -> String { value[key].as_str().unwrap_or_default().to_string() };
        let required = |key: &str| -> Result<String, String> {
            value[key]
                .as_str()
                .filter(|field| !field.trim().is_empty())
                .map(str::to_string)
                .ok_or_else(|| format!("rite is missing {key}"))
        };
        Ok(match value["rite"].as_str().unwrap_or_default() {
            "invoke" => Self::Invoke {
                god: required("god")?,
                name: required("name")?,
                role: required("role")?,
                under: text("under"),
                model: text("model"),
                domain: text("domain"),
            },
            "charge" => Self::Charge {
                god: required("god")?,
                being: required("being")?,
                message: required("message")?,
            },
            "bind" => Self::Bind {
                god: required("god")?,
                a: required("a")?,
                b: required("b")?,
            },
            "consecrate" => Self::Consecrate {
                god: required("god")?,
                being: required("being")?,
                vigil: Vigil::restored(&value["vigil"]).ok_or("rite has no vigil")?,
            },
            "release" => Self::Release {
                god: required("god")?,
                being: required("being")?,
            },
            "banish" => Self::Banish {
                god: required("god")?,
                being: required("being")?,
            },
            "resume" => Self::Resume {
                god: required("god")?,
                being: required("being")?,
            },
            "erase" => Self::Erase {
                god: required("god")?,
                being: required("being")?,
            },
            "unmake" => Self::Unmake {
                god: required("god")?,
            },
            "attune" => Self::Attune {
                god: required("god")?,
                being: required("being")?,
                model: required("model")?,
            },
            "forget" => Self::Forget {
                universe: required("universe")?,
            },
            "inscribe" => Self::Inscribe {
                god: required("god")?,
                title: required("title")?,
                explanation: text("explanation"),
                source: required("source")?,
            },
            "found" => Self::Found {
                universe: required("universe")?,
                name: required("name")?,
                objective: required("objective")?,
                by: text("by"),
            },
            "decree" => Self::Decree {
                universe: required("universe")?,
                law: Law {
                    name: value["law"]["name"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    text: value["law"]["text"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    universe: value["law"]["universe"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    god: value["law"]["god"].as_str().unwrap_or_default().to_string(),
                    decreed: value["law"]["decreed"].as_u64().unwrap_or_default(),
                },
            },
            "repeal" => Self::Repeal {
                universe: required("universe")?,
                name: required("name")?,
            },
            "grant" => Self::Grant {
                universe: required("universe")?,
                grant: Grant::restored(&value["grant"]).ok_or("rite is missing its grant")?,
            },
            "withhold" => Self::Withhold {
                universe: required("universe")?,
                god: text("god"),
            },
            "proclaim" => Self::Proclaim {
                universe: required("universe")?,
                text: required("text")?,
            },
            "remember" => Self::Remember {
                universe: required("universe")?,
                subject: required("subject")?,
                verb: required("verb")?,
                object: text("object"),
                text: text("text"),
            },
            "create" => Self::Create {
                name: required("name")?,
            },
            "pleroma" => Self::Pleroma {
                name: required("name")?,
            },
            "bond" => Self::Bond {
                from: required("from")?,
                to: required("to")?,
                flows: value["flows"]
                    .as_array()
                    .map(|flows| {
                        flows
                            .iter()
                            .filter_map(|flow| flow.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default(),
            },
            "unbond" => Self::Unbond {
                from: required("from")?,
                to: required("to")?,
            },
            "place" => Self::Place {
                god: required("god")?,
                universe: required("universe")?,
            },
            "dissolve" => Self::Dissolve {
                universe: required("universe")?,
                // A casting written before `gods` existed — including one
                // already sitting in an inbox — says nothing about the Gods,
                // and the careful reading of silence is that they survive.
                gods: crate::universes::Gods::parse(value["gods"].as_str().unwrap_or_default()),
            },
            other => return Err(format!("unknown rite {other:?}")),
        })
    }
}

fn excerpt(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let short: String = line.chars().take(72).collect();
    if line.chars().count() > 72 {
        format!("{short}…")
    } else {
        short
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rite_round_trips_and_knows_who_must_be_running() {
        let rites = vec![
            Rite::Invoke {
                god: "a1".into(),
                name: "Warden".into(),
                role: "manager".into(),
                under: String::new(),
                model: String::new(),
                domain: "Keep the build green".into(),
            },
            Rite::Consecrate {
                god: "a1".into(),
                being: "Warden".into(),
                vigil: Vigil::new(600, "Check CI").unwrap(),
            },
            Rite::Decree {
                universe: "origin".into(),
                law: Law::new("tone", "Be brief.", "origin"),
            },
            Rite::Remember {
                universe: "origin".into(),
                subject: "Warden".into(),
                verb: "found".into(),
                object: "regression".into(),
                text: "in the payment tests".into(),
            },
            Rite::Bond {
                from: "a".into(),
                to: "b".into(),
                flows: vec!["law".into()],
            },
            Rite::Dissolve {
                universe: "b".into(),
                gods: crate::universes::Gods::Return,
            },
            Rite::Dissolve {
                universe: "b".into(),
                gods: crate::universes::Gods::Unmake,
            },
            Rite::Resume {
                god: "a1".into(),
                being: "Warden".into(),
            },
            Rite::Grant {
                universe: "origin".into(),
                grant: Grant::new(3, 20, "").unwrap().for_god("a1"),
            },
            Rite::Withhold {
                universe: "origin".into(),
                god: String::new(),
            },
        ];
        for rite in &rites {
            assert_eq!(&Rite::restored(&rite.saved()).unwrap(), rite);
            assert!(!rite.describe().is_empty());
        }
        assert_eq!(rites[0].scope(), Scope::God);
        assert_eq!(rites[0].god(), Some("a1"));
        assert_eq!(rites[2].scope(), Scope::Universe);
        assert_eq!(rites[4].scope(), Scope::Multiverse);
        assert_eq!(rites[7].scope(), Scope::God);
        assert_eq!(rites[7].god(), Some("a1"));
        assert!(!rites[7].destructive(), "resuming a being loses nothing");
        assert_eq!(rites[8].scope(), Scope::Universe);
        assert_eq!(rites[9].scope(), Scope::Universe);
        // The two ways to dissolve a universe round-trip apart: a casting that
        // says the Gods go must not read back as one that says they stay.
        assert_ne!(rites[5].saved(), rites[6].saved());
        assert!(
            rites[6].describe().contains("dethrone"),
            "{}",
            rites[6].describe()
        );
        assert!(
            !rites[5].describe().contains("unmake"),
            "the careful word says nothing about unmaking: {}",
            rites[5].describe()
        );
        let written = Rite::restored(&json!({"rite":"dissolve","universe":"b"})).unwrap();
        assert_eq!(
            written, rites[5],
            "a casting older than this option keeps its Gods"
        );
        for rite in [
            Rite::Erase {
                god: "a1".into(),
                being: "3".into(),
            },
            Rite::Unmake { god: "a1".into() },
            Rite::Forget {
                universe: "origin".into(),
            },
        ] {
            assert_eq!(Rite::restored(&rite.saved()).unwrap(), rite);
        }
        let attune = Rite::Attune {
            god: "a1".into(),
            being: "0".into(),
            model: "claude:opus".into(),
        };
        assert_eq!(Rite::restored(&attune.saved()).unwrap(), attune);
        assert_eq!(attune.scope(), Scope::God);
        assert!(!attune.destructive(), "changing a model loses nothing");
        for rite in [
            Rite::Erase {
                god: "a1".into(),
                being: "3".into(),
            },
            Rite::Unmake { god: "a1".into() },
            Rite::Forget {
                universe: "origin".into(),
            },
        ] {
            assert_eq!(Rite::restored(&rite.saved()).unwrap(), rite);
            assert!(rite.destructive(), "{}", rite.describe());
        }
        assert_eq!(Rite::Unmake { god: "a1".into() }.god(), Some("a1"));
        assert_eq!(
            Rite::Forget {
                universe: "origin".into()
            }
            .scope(),
            Scope::Universe
        );
        assert!(rites[5].destructive());
        assert!(!rites[1].destructive());
        assert!(Rite::restored(&json!({"rite":"nonsense"})).is_err());
        assert!(Rite::restored(&json!({"rite":"charge","god":"a1"})).is_err());
    }
}
