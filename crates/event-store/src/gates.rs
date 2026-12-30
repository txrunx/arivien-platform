//! The two questions before anything goes on. SHACL: does this make sense against the
//! ontology? OPA: is it allowed? Both answer, or it does not happen.

use crate::glossary::NS;
use crate::{web, EventType, NormalizedEvent};
use serde_json::{json, Value};
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(2);

/// What the validator said about one piece of data.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaclReport {
    pub conforms: bool,
    pub messages: Vec<String>,
    /// The sh:ValidationReport as it came.
    pub report: Value,
}

impl ShaclReport {
    pub fn read(report: Value) -> Result<Self, String> {
        let conforms = report["sh:conforms"].as_bool().ok_or("the validator sent no report")?;
        let results = report["sh:result"].as_array().cloned().unwrap_or_default();
        let messages = results.iter().filter_map(|r| r["sh:resultMessage"].as_str().map(String::from)).collect();
        Ok(Self { conforms, messages, report })
    }

    /// The only objection is what kind of area it was: somebody has changed or removed the area.
    /// An event without any area, or any other objection, is not meant.
    pub fn only_the_area_changed(&self) -> bool {
        let about_area = |r: &Value| {
            r["sh:resultPath"]["@id"] == format!("{NS}occurredIn").as_str() && r["sh:sourceConstraintComponent"]["@id"] == "sh:ClassConstraintComponent"
        };
        !self.conforms && self.report["sh:result"].as_array().is_some_and(|all| !all.is_empty() && all.iter().all(about_area))
    }
}

#[derive(Clone, Debug)]
pub struct Gates {
    validator: String,
    opa: String,
}

impl Gates {
    pub fn from_env() -> Self {
        Self { validator: web::url("VALIDATOR_URL", "http://arivien-semantic-validator:8080"), opa: web::url("OPA_URL", "http://opa:8181") }
    }

    pub fn validate(&self, data: &Value) -> Result<ShaclReport, String> {
        web::post(&format!("{}/validate", self.validator), data, WAIT).and_then(ShaclReport::read)
    }

    /// `rule` is a path below arivien, for example "tools/verdict".
    pub fn opa(&self, rule: &str, input: &Value) -> Result<Value, String> {
        let answer = web::post(&format!("{}/v1/data/arivien/{rule}", self.opa), &json!({ "input": input }), WAIT)?;
        answer.get("result").cloned().ok_or_else(|| format!("OPA has no answer for {rule}"))
    }
}

/// A name as part of an IRI: everything unusual is escaped.
pub fn iri(kind: &str, name: &str) -> String {
    let safe: String =
        name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"._-:".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("https://arivien.local/id/{kind}/{safe}")
}

fn class(t: EventType) -> String {
    format!("{t:?}")
}

/// The event as the agent would see it. `concept` comes from the glossary.
pub fn event_ld(e: &NormalizedEvent, concept: Option<&str>) -> Value {
    let mut v = event_node(e);
    v["@context"] = json!({"@vocab": NS});
    if let Some(c) = concept {
        v["labelConcept"] = json!({"@id": format!("{NS}{c}")});
    }
    v
}

/// Alerts and tool calls carry the whole event, so its own shape is checked each time.
fn event_node(e: &NormalizedEvent) -> Value {
    let mut v = json!({
        "@id": iri("event", &e.key()),
        "@type": [class(e.event_type), "AgentPayload"],
        "label": e.label,
        "observedBy": {"@id": iri("camera", &e.camera)},
        "durationSeconds": e.duration_s,
        "startTime": e.started_at,
        "endTime": e.started_at + e.duration_s,
    });
    if let Some(z) = &e.zone {
        v["occurredIn"] = json!({"@id": iri("zone", z)});
    }
    if let Some(s) = e.score.filter(|s| s.is_finite()) {
        v["score"] = json!(s);
    }
    if e.raw_payload.is_some() {
        v["rawPayload"] = json!("present"); // the shape refuses it; the content is not needed
    }
    v
}

pub fn alert_ld(e: &NormalizedEvent, requires_human_approval: bool) -> Value {
    json!({"@context": {"@vocab": NS}, "@id": iri("alert", &e.key()), "@type": "Alert", "about": event_node(e), "requiresHumanApproval": requires_human_approval})
}

/// `approval` is the id of an answer that a person gave, never something the agent says.
pub fn tool_ld(e: &NormalizedEvent, step: u32, tool: &str, approval: Option<&str>) -> Value {
    let kind = if tool == "send_notification" { "SendNotification" } else { "ToolCall" };
    let mut v = json!({"@context": {"@vocab": NS}, "@id": iri("call", &format!("{}:{step}", e.key())), "@type": kind, "tool": tool, "about": event_node(e)});
    if let Some(a) = approval {
        v["approvedBy"] = json!({"@id": iri("approval", a)});
    }
    v
}
