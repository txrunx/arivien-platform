//! The harness around the agent: it shows the agent what it may see, runs only the
//! tools the policy allows, checks the answer, and stops it when a budget is used up.
//! When anything goes wrong the alert goes to a person. It is never dropped.

pub mod audit;
pub mod hermes;
pub mod policy;
pub mod tools;

use event_store::gates::{alert_ld, tool_ld, ShaclReport};
use event_store::{now, GuardedEvent, NormalizedEvent, TOPIC_NOTIFY, TOPIC_PENDING};
use policy::{Policy, Risk, Verdict};
use serde::Serialize;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub steps: u32,
    pub tokens: u64,
    pub cost_usd: f64,
    pub time: Duration,
}

pub enum Step {
    Tool {
        name: String,
        args: Value,
    },
    /// `proposed_tools` are actions for a person to approve.
    Finish {
        summary: String,
        proposed_tools: Vec<String>,
    },
}

pub struct Planned {
    pub step: Step,
    pub tokens: u64,
    pub cost_usd: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Observation {
    pub tool: String,
    pub args: Value,
    /// From policy.json. None: nobody has classified this tool, so it is denied.
    pub risk: Option<Risk>,
    /// What the hook decided: ran, failed, rejected, waits_for_approval, denied.
    pub outcome: &'static str,
    pub result: Result<Value, String>,
    /// Begin and end, for the trace.
    #[serde(skip)]
    pub times: (f64, f64),
}

/// Asked before every tool call and before the alert leaves.
pub trait Gate {
    /// SHACL. `stage` names the check in the audit: tool1, tool2, alert.
    fn shapes(&mut self, stage: &str, data: &Value) -> Result<ShaclReport, String>;
    /// OPA: may this tool run?
    fn tool(&mut self, name: &str) -> Result<Verdict, String>;
    /// OPA: must a person decide?
    fn approval(&mut self, event_type: &str, reasons: &[String], waiting: &[String]) -> Result<bool, String>;
    /// OPA: was the policy written for these business definitions?
    fn semantics(&mut self, version: &str) -> Result<bool, String>;
    /// Checkpoint after each step, so that a crash leaves what was done until then.
    fn done(&mut self, _step: usize, _what: &Observation) {}
}

/// How often the agent may correct a rejected call before a person takes over.
pub const REJECTIONS: usize = 2;

/// So many earlier events of the same kind in a day lead to the proposal of a ticket.
pub const REPEATED: u64 = 3;

/// Chooses the next step: `MockPlanner` with fixed steps, or `hermes::Hermes` with a model. It
/// must return before `deadline`. It gets the redacted event and earlier results, nothing else.
pub trait Planner {
    fn name(&self) -> &'static str;
    fn next(&mut self, seen: &GuardedEvent, observations: &[Observation], deadline: Instant) -> Result<Planned, String>;
}

fn place(e: &NormalizedEvent) -> String {
    e.zone.as_deref().unwrap_or("no zone").replace('_', " ")
}

fn count(observations: &[Observation], tool: &str) -> Option<u64> {
    observations.iter().find(|o| o.tool == tool).and_then(|o| o.result.as_ref().ok()).and_then(|v| v["count"].as_u64())
}

/// The summary without a model: only what the event and the look-ups say.
pub fn facts(e: &NormalizedEvent, observations: &[Observation]) -> String {
    let before = count(observations, "zone_history").map_or("history not available".into(), |n| format!("{n} earlier in 24 hours"));
    let also = count(observations, "related_events").filter(|n| *n > 0).map_or(String::new(), |n| format!(", {n} on other cameras within 5 minutes"));
    let what = e.event_type.name().replace('_', " ");
    format!("{what}: {} in {} on camera {} for {:.0} s, {before}{also} [event {}]", e.label, place(e), e.camera, e.duration_s, e.event_id)
}

/// Works without a model, always the same steps: how often was this before, what did other
/// cameras see, what does the blurred picture show, what else is known, tell
/// somebody. Its first idea for a high-risk event is a plain message.
/// The shapes reject that, and it corrects itself: a person must decide.
pub struct MockPlanner;

impl Planner for MockPlanner {
    fn name(&self) -> &'static str {
        "mock"
    }

    fn next(&mut self, seen: &GuardedEvent, observations: &[Observation], _: Instant) -> Result<Planned, String> {
        let e = &seen.event;
        let what = e.event_type.name().replace('_', " ");
        let place = place(e);
        let result = |tool: &str| observations.iter().find(|o| o.tool == tool);
        let call = |name: &str, args: Value| Step::Tool { name: name.into(), args };
        let step = match observations.last() {
            None => call("zone_history", json!({"hours": 24})),
            Some(o) if o.tool == "zone_history" => call("related_events", json!({"minutes": 5})),
            Some(o) if o.tool == "related_events" => call("redacted_snapshot", json!({})),
            Some(o) if o.tool == "redacted_snapshot" => call("search_events", json!({"question": format!("{what} in {place} in the last 7 days")})),
            Some(o) if o.tool == "search_events" => call("send_notification", json!({})),
            Some(o) if o.tool == "send_notification" && o.outcome == "rejected" => call("request_human_review", json!({})),
            Some(_) => {
                // A serious event that comes back needs more than an answer: somebody should fix the cause.
                let again = result("request_human_review").is_some() && count(observations, "zone_history") >= Some(REPEATED);
                Step::Finish { summary: facts(e, observations), proposed_tools: if again { vec!["create_ticket".into()] } else { vec![] } }
            }
        };
        Ok(Planned { step, tokens: 0, cost_usd: 0.0 })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Alert {
    pub alert_id: String,
    pub trace_id: String,
    pub event_id: String,
    pub event_type: String,
    pub camera: String,
    pub zone: Option<String>,
    pub label: String,
    pub started_at: f64,
    pub duration_s: f64,
    pub severity: &'static str,
    pub summary: String,
    pub requires_human_approval: bool,
    pub escalation_reasons: Vec<String>,
    pub actions_awaiting_approval: Vec<String>,
    pub observations: Vec<Observation>,
    /// Earlier events and documents that the agent found, each with its reference.
    pub citations: Vec<Value>,
    /// The blurred picture at arivien-redactor, and what a local model said about it.
    pub picture: Option<String>,
    pub caption: Option<String>,
    pub caption_model: Option<String>,
    pub shacl_report_id: Option<String>,
    /// Which layer failed, when one did. See `audit::failures`.
    pub failures: Vec<audit::Failure>,
    /// A source could not be read, so the summary knows less than it could.
    pub degraded_context: bool,
    /// Tool calls in an order that nobody planned. For people who check the agent.
    pub unusual_order: Vec<String>,
    pub budget_exhausted: bool,
    pub steps_used: u32,
    pub tokens_used: u64,
    pub cost_usd: f64,
    pub planner: &'static str,
    pub procedural_version: String,
    pub policy_version: String,
    pub semantics_version: String,
    pub created_at: f64,
}

impl Alert {
    pub fn topic(&self) -> &'static str {
        if self.requires_human_approval {
            TOPIC_PENDING
        } else {
            TOPIC_NOTIFY
        }
    }
}

enum Hook {
    Run,
    Reject(String),
    Wait,
    Deny(String),
}

/// Before every tool call: arguments, then meaning (SHACL), then permission (OPA).
fn hook(gate: &mut dyn Gate, policy: Option<&Policy>, stage: &str, call: &Value, name: &str, args: &Value) -> Hook {
    if let Err(why) = tools::check(name, args) {
        return Hook::Reject(why);
    }
    match gate.shapes(stage, call) {
        Ok(r) if r.conforms => {}
        Ok(r) => return Hook::Reject(r.messages.join("; ")),
        Err(_) => return Hook::Deny("validator_unavailable".into()),
    }
    match verdict(gate, policy, name) {
        Ok(Verdict::Allow) => Hook::Run,
        Ok(Verdict::NeedsApproval) => Hook::Wait,
        Ok(Verdict::Deny) => Hook::Deny(format!("denied_tool: {name}")),
        Err(reason) => Hook::Deny(reason),
    }
}

/// The stricter answer of OPA and the policy file.
fn verdict(gate: &mut dyn Gate, policy: Option<&Policy>, name: &str) -> Result<Verdict, String> {
    let file = policy.ok_or("policy_unavailable")?.tool(name);
    Ok(file.max(gate.tool(name).map_err(|_| "policy_unavailable")?))
}

/// Without a policy, or without an answer from SHACL or OPA, no tool runs and every alert waits for a person.
pub fn run(
    seen: &GuardedEvent,
    planner: &mut dyn Planner,
    policy: Option<&Policy>,
    gate: &mut dyn Gate,
    budget: Budget,
    mut tool: impl FnMut(&str, &Value) -> Result<Value, String>,
) -> Alert {
    let e = &seen.event;
    let deadline = Instant::now() + budget.time;
    let (mut steps, mut tokens, mut cost) = (0, 0u64, 0.0);
    let (mut observations, mut waiting, mut reasons): (Vec<Observation>, Vec<String>, Vec<String>) = (vec![], vec![], vec![]);
    let mut summary = None;
    let mut exhausted = None;

    if policy.is_none() {
        reasons.push("policy_unavailable".to_string());
    } else if policy.is_some_and(|p| p.high_risk(e.event_type)) {
        reasons.push("high_risk_event".into());
    }
    match gate.semantics(&seen.decision.semantics_version) {
        Ok(true) => {}
        Ok(false) => reasons.push("policy_for_other_semantics".into()),
        Err(_) => reasons.push("policy_unavailable".into()),
    }
    while summary.is_none() {
        if steps >= budget.steps {
            exhausted = Some("steps");
            break;
        }
        let planned = match planner.next(seen, &observations, deadline) {
            Ok(p) => p,
            Err(error) => {
                reasons.push(format!("agent_failed: {error}"));
                break;
            }
        };
        steps += 1;
        tokens = tokens.saturating_add(planned.tokens);
        cost += planned.cost_usd;
        exhausted = if tokens > budget.tokens {
            Some("tokens")
        } else if cost.is_nan() || cost > budget.cost_usd {
            Some("cost")
        } else if Instant::now() > deadline {
            Some("time")
        } else {
            None
        };
        if exhausted.is_some() {
            break; // what it wanted to do next is not done
        }
        match planned.step {
            Step::Tool { name, args } => {
                let stage = format!("tool{}", observations.len() + 1);
                let began = now();
                let (outcome, result) = match hook(gate, policy, &stage, &tool_ld(e, steps, &name, None), &name, &args) {
                    Hook::Run => match tool(&name, &args) {
                        Ok(v) => {
                            // A tool may ask a model too, and that counts.
                            tokens = tokens.saturating_add(v["tokens"].as_u64().unwrap_or(0));
                            ("ran", Ok(tools::limit(v)))
                        }
                        Err(error) => ("failed", Err(error)),
                    },
                    Hook::Reject(why) => ("rejected", Err(format!("rejected: {why}"))),
                    Hook::Wait => {
                        waiting.push(name.clone());
                        ("waits_for_approval", Err("waits for approval".into()))
                    }
                    Hook::Deny(reason) => {
                        reasons.push(reason);
                        ("denied", Err("denied by policy".into()))
                    }
                };
                let risk = policy.and_then(|p| p.risk(&name));
                observations.push(Observation { tool: name, args, risk, outcome, result, times: (began, now()) });
                gate.done(observations.len(), &observations[observations.len() - 1]);
                if observations.iter().filter(|o| o.outcome == "rejected").count() > REJECTIONS {
                    reasons.push("rejected_too_often".into());
                    break;
                }
            }
            Step::Finish { summary: text, proposed_tools } => {
                for name in proposed_tools {
                    match verdict(gate, policy, &name) {
                        Ok(Verdict::Deny) => reasons.push(format!("denied_tool: {name}")),
                        Err(reason) => reasons.push(reason),
                        _ => waiting.push(name),
                    }
                }
                // Verification: an answer must name the event it talks about.
                if !text.contains(&e.event_id) {
                    reasons.push("summary_without_source".into());
                }
                summary = Some(text);
            }
        }
    }
    if let Some(what) = exhausted {
        reasons.push(format!("budget_exhausted: {what}"));
    }
    if observations.iter().any(|o| o.tool == "request_human_review" && o.outcome == "ran") && reasons.is_empty() {
        reasons.push("agent_asks_a_person".into());
    }
    let scene = |field: &str| {
        observations.iter().filter_map(|o| o.result.as_ref().ok().filter(|_| o.tool == "redacted_snapshot")).find_map(|v| v[field].as_str().map(String::from))
    };
    let (picture, caption, caption_model) = (scene("picture"), scene("caption"), scene("model"));
    if let Some(word) = caption.as_deref().zip(policy).and_then(|(c, p)| p.picture_word(c)) {
        reasons.push(format!("picture_shows: {word}"));
    }
    // Last check. It can only add a person, never take one away.
    let ask = !reasons.is_empty() || !waiting.is_empty();
    match gate.approval(&e.event_type.name(), &reasons, &waiting) {
        Ok(false) => {}
        Ok(true) if ask => {}
        Ok(true) => reasons.push("policy_asks_a_person".into()),
        Err(_) => reasons.push("policy_unavailable".into()),
    }
    match gate.shapes("alert", &alert_ld(e, !reasons.is_empty() || !waiting.is_empty())) {
        Ok(r) if r.conforms => {}
        Ok(r) => reasons.push(format!("shapes: {}", r.messages.join("; "))),
        Err(_) => reasons.push("validator_unavailable".into()),
    }
    let mut told = std::collections::BTreeSet::new();
    reasons.retain(|r| told.insert(r.clone()));
    let citations = observations.iter().filter_map(|o| o.result.as_ref().ok()).flat_map(|v| v["citations"].as_array().cloned().unwrap_or_default()).collect();
    let unknown = || "unavailable".to_string();
    let failures = audit::failures(&reasons, &observations);
    Alert {
        alert_id: e.key(),
        trace_id: e.trace_id.clone(),
        event_id: e.event_id.clone(),
        event_type: e.event_type.name(),
        camera: e.camera.clone(),
        zone: e.zone.clone(),
        label: e.label.clone(),
        started_at: e.started_at,
        duration_s: e.duration_s,
        severity: if reasons.is_empty() { "normal" } else { "high" },
        summary: summary.unwrap_or_else(|| format!("No summary: the agent did not finish. Please look at event {}.", e.event_id)),
        requires_human_approval: !reasons.is_empty() || !waiting.is_empty(),
        escalation_reasons: reasons,
        actions_awaiting_approval: waiting,
        failures,
        degraded_context: observations.iter().any(|o| o.risk == Some(Risk::Read) && o.result.is_err()),
        unusual_order: audit::unusual_order(&observations),
        observations,
        citations,
        picture,
        caption,
        caption_model,
        shacl_report_id: seen.decision.shacl_report_id.clone(),
        budget_exhausted: exhausted.is_some(),
        steps_used: steps,
        tokens_used: tokens,
        cost_usd: cost,
        planner: planner.name(),
        procedural_version: policy.map_or_else(unknown, |p| p.procedural_version.clone()),
        policy_version: policy.map_or_else(unknown, |p| p.policy_version.clone()),
        semantics_version: seen.decision.semantics_version.clone(),
        created_at: now(),
    }
}
