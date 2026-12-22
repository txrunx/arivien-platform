//! What a tool call may do. The agent proposes, this decides.
//! SEAM (OPA runtime): `Policy::tool` and `Policy::high_risk` answer from the same
//! policies/policy.json as policies/rego/*.rego. A call to OPA replaces them.

use event_store::EventType;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Risk {
    Read,
    Write,
    Execute,
    Critical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

    pub fn high_risk(&self, t: EventType) -> bool {
        self.high_risk_events.contains(&t)
    }
}
