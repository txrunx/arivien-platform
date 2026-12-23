//! The Hermes agent: a language model that runs on this site chooses the next step. It gets
//! the redacted event and the results so far, and answers with one step in a fixed shape.
//! It decides nothing: every step goes through the same hook, budgets and checks as before.

use crate::{tools, Observation, Planned, Planner, Step, REPEATED};
use event_store::{llm::Llm, GuardedEvent};
use serde_json::{json, Value};
use std::time::Instant;

/// The hook checks each of these again. What is not listed cannot even be asked for.
const MORE: [&str; 5] = ["search_events", "search_history_summary", "ask_site_docs", "annotate_event", "create_ticket"];
const TELL: [&str; 2] = ["send_notification", "request_human_review"];
/// Three fixed looks, two of these, a rejected message, a person, the summary: eight steps.
const MOST_EXTRA: usize = 2;
const LONGEST_RESULT: usize = 600;

pub struct Hermes {
    pub model: Llm,
    /// policies/prompts/triage.txt. Its version is procedural_version in policy.json.
    pub prompt: String,
}

impl Hermes {
    pub fn from_env(prompts: &str) -> Result<Self, String> {
        let model = Llm::from_env("AGENT").ok_or("PLANNER is hermes, but AGENT_URL is empty")?;
        let file = format!("{prompts}/triage.txt");
        Ok(Self { model, prompt: std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))? })
    }

    /// A small model does better with few choices. It may take a few extra steps, then it tells
    /// somebody once, then it finishes. A ticket is offered only for what keeps coming back.
    fn choices(observations: &[Observation]) -> Vec<&'static str> {
        let done = |t: &str| observations.iter().any(|o| o.tool == t);
        if observations.iter().any(|o| TELL.contains(&o.tool.as_str()) && o.outcome == "ran") {
            return vec!["finish"];
        }
        let earlier = observations.iter().find(|o| o.tool == "zone_history").and_then(|o| o.result.as_ref().ok()).and_then(|v| v["count"].as_u64());
        let ticket = earlier >= Some(REPEATED);
        let enough = observations.iter().filter(|o| MORE.contains(&o.tool.as_str())).count() >= MOST_EXTRA;
        let more = MORE.into_iter().filter(|t| !enough && (ticket || *t != "create_ticket"));
        more.chain(TELL).filter(|t| !done(t)).collect()
    }
}

fn short(v: &Value) -> String {
    v.to_string().chars().take(LONGEST_RESULT).collect()
}

fn args(action: &str, number: f64, text: &str) -> Value {
    let text = tools::short(text.trim(), 200);
    match action {
        "search_history_summary" => json!({ "days": number.clamp(1.0, 31.0) }),
        "search_events" | "ask_site_docs" => json!({ "question": text }),
        "annotate_event" => json!({ "text": text }),
        _ => json!({}),
    }
}

impl Planner for Hermes {
    fn name(&self) -> &'static str {
        "hermes"
    }

    fn next(&mut self, seen: &GuardedEvent, observations: &[Observation], deadline: Instant) -> Result<Planned, String> {
        // These looks are always needed, so they cost no question to the model.
        if let Some((name, args)) = [("zone_history", json!({"hours": 24})), ("related_events", json!({"minutes": 5})), ("redacted_snapshot", json!({}))]
            .into_iter()
            .find(|(t, _)| !observations.iter().any(|o| o.tool == *t))
        {
            return Ok(Planned { step: Step::Tool { name: name.into(), args }, tokens: 0, cost_usd: 0.0 });
        }
        let e = &seen.event;
        let event = json!({
            "event_id": e.event_id, "event_type": e.event_type.name(), "label": e.label, "camera": e.camera, "zone": e.zone,
            "seconds": e.duration_s.round(), "score": e.score,
        });
        let done: Vec<Value> = observations
            .iter()
            .map(|o| json!({"action": o.tool, "outcome": o.outcome, "result": match &o.result { Ok(v) => short(v), Err(why) => why.chars().take(LONGEST_RESULT).collect() }}))
            .collect();
        let messages = json!([
            {"role": "system", "content": self.prompt},
            {"role": "user", "content": json!({"event": event, "results": done, "end_the_summary_with": format!("[{}]", e.event_id)}).to_string()},
        ]);
        let shape = json!({
            "type": "object", "additionalProperties": false, "required": ["action", "number", "text"],
            "properties": {"action": {"enum": Self::choices(observations)}, "number": {"type": "integer", "minimum": 0, "maximum": 720}, "text": {"type": "string", "maxLength": 240}},
        });
        let said = self.model.chat(messages, Some(shape), 200, deadline)?;
        let v: Value = serde_json::from_str(&said.text).map_err(|_| "it did not answer in the agreed shape")?;
        let (action, text) = (v["action"].as_str().ok_or("it chose no step")?, v["text"].as_str().unwrap_or_default());
        let step = match action {
            "finish" => Step::Finish { summary: tools::short(text.trim(), tools::LONGEST_TEXT), proposed_tools: vec![] },
            tool => Step::Tool { name: tool.into(), args: args(tool, v["number"].as_f64().unwrap_or_default(), text) },
        };
        Ok(Planned { step, tokens: said.tokens, cost_usd: 0.0 })
    }
}
