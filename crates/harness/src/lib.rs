//! The harness around the agent: it shows the agent what it may see, runs only the
//! tools the policy allows, checks the answer, and stops it when a budget is used up.
//! When anything goes wrong the alert goes to a person. It is never dropped.

pub mod policy;

use event_store::{now, GuardedEvent, TOPIC_NOTIFY, TOPIC_PENDING};
use policy::{Policy, Verdict};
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
    Tool { name: String, args: Value },
    /// `proposed_tools` are actions for a person to approve.
    Finish { summary: String, proposed_tools: Vec<String> },
}

pub struct Planned {
    pub step: Step,
    pub tokens: u64,
    pub cost_usd: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Observation {
    pub tool: String,
    pub result: Result<Value, String>,
}

/// SEAM (Hermes and MiniCPM-V): the real agent implements this trait. It must return
/// before `deadline`. It gets the redacted event and earlier tool results, nothing else.
pub trait Planner {
    fn name(&self) -> &'static str;
    fn next(&mut self, seen: &GuardedEvent, observations: &[Observation], deadline: Instant) -> Result<Planned, String>;
}

/// v0.2 stand-in: looks up the history of the zone, then writes a fixed sentence.
pub struct MockPlanner;

impl Planner for MockPlanner {
    fn name(&self) -> &'static str {
        "mock"
    }

    fn next(&mut self, seen: &GuardedEvent, observations: &[Observation], _: Instant) -> Result<Planned, String> {
        let e = &seen.event;
        let step = match observations.first() {
            None => Step::Tool { name: "zone_history".into(), args: json!({"hours": 24}) },
            Some(history) => {
                let before = match &history.result {
                    Ok(v) => format!("{} earlier in 24 hours", v["count"]),
                    Err(_) => "history not available".into(),
                };
                let what = e.event_type.name().replace('_', " ");
                let place = e.zone.as_deref().unwrap_or("no zone");
                Step::Finish {
                    summary: format!("{what}: {} in {place} on camera {} for {:.0} s, {before} [event {}]", e.label, e.camera, e.duration_s, e.event_id),
                    proposed_tools: vec![],
                }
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
        if self.requires_human_approval { TOPIC_PENDING } else { TOPIC_NOTIFY }
    }
}

/// Without a policy no tool runs and every alert waits for a person.
pub fn run(
    seen: &GuardedEvent,
    planner: &mut dyn Planner,
    policy: Option<&Policy>,
    budget: Budget,
    mut tool: impl FnMut(&str, &Value) -> Result<Value, String>,
) -> Alert {
    let e = &seen.event;
    let deadline = Instant::now() + budget.time;
    let (mut steps, mut tokens, mut cost) = (0, 0u64, 0.0);
    let (mut observations, mut waiting, mut reasons) = (vec![], vec![], vec![]);
    let mut summary = None;
    let mut exhausted = None;

    if policy.is_none() {
        reasons.push("policy_unavailable".to_string());
    } else if policy.is_some_and(|p| p.high_risk(e.event_type)) {
        reasons.push("high_risk_event".into());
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
                let result = match policy.map_or(Verdict::Deny, |p| p.tool(&name)) {
                    Verdict::Allow => tool(&name, &args),
                    Verdict::NeedsApproval => {
                        waiting.push(name.clone());
                        Err("waits for approval".into())
                    }
                    Verdict::Deny => {
                        reasons.push(format!("denied_tool: {name}"));
                        Err("denied by policy".into())
                    }
                };
                observations.push(Observation { tool: name, result });
            }
            Step::Finish { summary: text, proposed_tools } => {
                for name in proposed_tools {
                    match policy.map_or(Verdict::Deny, |p| p.tool(&name)) {
                        Verdict::Deny => reasons.push(format!("denied_tool: {name}")),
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
    let unknown = || "unavailable".to_string();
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
        observations,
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
