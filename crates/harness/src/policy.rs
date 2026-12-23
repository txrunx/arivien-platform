//! What a tool call may do. The agent proposes, this decides.
//! OPA answers the same questions from the same policies/policy.json (policies/rego), and
//! the stricter of the two answers counts.

use event_store::EventType;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Risk {
    Read,
    Write,
    Execute,
    Critical,
}

/// From harmless to strict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Allow,
    NeedsApproval,
    Deny,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub policy_version: String,
    /// Procedural memory: the version of the triage procedure that was followed.
    pub procedural_version: String,
    high_risk_events: BTreeSet<EventType>,
    tools: BTreeMap<String, Risk>,
    /// When a model saw one of these in the blurred picture, a person looks. It can only add
    /// a person: a model that saw nothing changes nothing.
    picture_words: BTreeSet<String>,
    /// Read by OPA: the main versions of ./semantics that these rules were written for.
    #[serde(rename = "semantics")]
    _semantics: BTreeMap<String, u32>,
    /// Read by OPA: what a question may search.
    #[serde(rename = "corpora")]
    _corpora: Vec<String>,
}

impl Policy {
    pub fn load(file: impl AsRef<Path>) -> Result<Self, String> {
        let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }

    pub fn tool(&self, name: &str) -> Verdict {
        match self.tools.get(name) {
            Some(Risk::Read | Risk::Write) => Verdict::Allow,
            Some(Risk::Execute) => Verdict::NeedsApproval,
            Some(Risk::Critical) | None => Verdict::Deny,
        }
    }

    /// None for a tool that nobody has classified. It is denied.
    pub fn risk(&self, name: &str) -> Option<Risk> {
        self.tools.get(name).copied()
    }

    pub fn picture_word(&self, caption: &str) -> Option<&str> {
        let words: BTreeSet<String> = caption.to_lowercase().split(|c: char| !c.is_alphabetic()).map(String::from).collect();
        self.picture_words.iter().find(|w| words.contains(*w)).map(String::as_str)
    }

    pub fn high_risk(&self, t: EventType) -> bool {
        self.high_risk_events.contains(&t)
    }
}
