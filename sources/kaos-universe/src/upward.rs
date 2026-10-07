//! Durable messages rising from Gods to Abraxas.
//!
//! Agent-to-manager delivery belongs to a God workspace. This is the one edge
//! above that tree: the root manager can leave a message in the Pleroma's
//! catalogue, and whichever window owns Abraxas relays it to the person. Files
//! make that edge survive closed windows, process exits, and background hosts.

use std::path::Path;

/// One message at the top of a God's management tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub id: String,
    pub from_god: String,
    pub from_name: String,
    pub multiverse: String,
    pub universe: String,
    /// `update`, `question`, `request`, or `blocked`.
    pub kind: String,
    pub text: String,
    pub at: u64,
}

impl Message {
    fn saved(&self) -> serde_json::Value {
        serde_json::json!({"id":self.id,"from_god":self.from_god,"from_name":self.from_name,
            "multiverse":self.multiverse,"universe":self.universe,"kind":self.kind,
            "text":self.text,"at":self.at})
    }

    fn restored(value: &serde_json::Value) -> Result<Self, String> {
        let field = |key: &str| {
            value[key]
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| format!("upward message has no {key}"))
        };
        let message = Self {
            id: field("id")?,
            from_god: field("from_god")?,
            from_name: field("from_name")?,
            multiverse: field("multiverse")?,
            universe: field("universe")?,
            kind: field("kind")?,
            text: field("text")?,
            at: value["at"].as_u64().ok_or("upward message has no time")?,
        };
        kind(&message.kind)?;
        Ok(message)
    }
}

fn directory(catalogue: &Path, leaf: &str) -> std::path::PathBuf {
    catalogue.join("upward").join(leaf)
}

fn kind(value: &str) -> Result<&str, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "update" => Ok("update"),
        "question" => Ok("question"),
        "request" => Ok("request"),
        "blocked" => Ok("blocked"),
        _ => Err("an upward message kind must be update, question, request, or blocked".into()),
    }
}

/// Classify an ordinary completed manager answer. Managers may use
/// [`post`] directly when they need a more precise kind before completing.
#[must_use]
pub fn completion_kind(status: &str, text: &str) -> &'static str {
    if status == "failed" || text.to_ascii_lowercase().contains("blocked:") {
        "blocked"
    } else if text.contains('?')
        || ["need your opinion", "need your input", "need you to decide"]
            .iter()
            .any(|phrase| text.to_ascii_lowercase().contains(phrase))
    {
        "question"
    } else {
        "update"
    }
}

/// Atomically leave a message for Abraxas in the catalogue shared by every
/// multiverse of this Pleroma.
#[allow(clippy::too_many_arguments)]
pub fn post(
    catalogue: &Path,
    from_god: &str,
    from_name: &str,
    multiverse: &str,
    universe: &str,
    message_kind: &str,
    text: &str,
) -> Result<String, String> {
    if from_god.trim().is_empty() || text.trim().is_empty() {
        return Err("an upward message needs a God and nonempty text".into());
    }
    let message_kind = kind(message_kind)?;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let id = format!(
        "{}-{}-{}",
        crate::stamp(),
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let message = Message {
        id: id.clone(),
        from_god: from_god.trim().to_string(),
        from_name: from_name.trim().to_string(),
        multiverse: multiverse.trim().to_string(),
        universe: universe.trim().to_string(),
        kind: message_kind.to_string(),
        text: text.trim().to_string(),
        at: crate::stamp(),
    };
    let inbox = directory(catalogue, "inbox");
    std::fs::create_dir_all(&inbox).map_err(|error| error.to_string())?;
    crate::atomic_write(
        &inbox.join(format!("{id}.json")),
        &message.saved().to_string(),
    )?;
    Ok(id)
}

/// Claim the oldest waiting messages. Each file is moved to `delivered/`
/// before it is returned, so two Abraxas windows cannot relay it twice. A bad
/// file is returned as an error in its own slot and cannot block later mail.
#[must_use]
pub fn drain(catalogue: &Path) -> Vec<Result<Message, String>> {
    let inbox = directory(catalogue, "inbox");
    let mut paths: Vec<_> = std::fs::read_dir(&inbox)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    paths.sort();
    let delivered = directory(catalogue, "delivered");
    let mut messages = Vec::new();
    for path in paths.into_iter().take(64) {
        if let Err(error) = std::fs::create_dir_all(&delivered) {
            messages.push(Err(error.to_string()));
            break;
        }
        let Some(name) = path.file_name() else {
            continue;
        };
        let claimed = delivered.join(name);
        match std::fs::rename(&path, &claimed) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                messages.push(Err(error.to_string()));
                continue;
            }
        }
        messages.push(
            std::fs::read_to_string(&claimed)
                .map_err(|error| error.to_string())
                .and_then(|text| {
                    serde_json::from_str::<serde_json::Value>(&text)
                        .map_err(|error| error.to_string())
                })
                .and_then(|value| Message::restored(&value)),
        );
    }
    messages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upward_mail_is_durable_claimed_once_and_keeps_provenance() {
        let root = std::env::temp_dir().join(format!("kaos-upward-{}", crate::stamp()));
        let id = post(
            &root,
            "a1b2",
            "Ledger",
            "pm-lab",
            "origin",
            "question",
            "Should the hedge stay open?",
        )
        .unwrap();
        let first = drain(&root).into_iter().next().unwrap().unwrap();
        assert_eq!(first.id, id);
        assert_eq!(first.from_god, "a1b2");
        assert_eq!(first.kind, "question");
        assert_eq!(first.text, "Should the hedge stay open?");
        assert!(drain(&root).is_empty(), "a claimed message is relayed once");
        assert!(directory(&root, "delivered")
            .join(format!("{id}.json"))
            .is_file());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn completion_classification_lifts_questions_and_blockers() {
        assert_eq!(completion_kind("done", "Everything passed."), "update");
        assert_eq!(
            completion_kind("done", "Which route should I take?"),
            "question"
        );
        assert_eq!(completion_kind("failed", "provider offline"), "blocked");
        assert_eq!(
            completion_kind("done", "Blocked: API key missing"),
            "blocked"
        );
    }
}
