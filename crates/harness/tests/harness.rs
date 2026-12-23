//! Budgets, tool policy and escalation, with scripted agents.

use event_store::{gates::ShaclReport, semantics::Semantics, *};
use harness::{policy::*, *};
use serde_json::{json, Value};
use semantic_validator::Validator;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const BUDGET: Budget = Budget { steps: 8, tokens: 1000, cost_usd: 0.05, time: Duration::from_secs(5) };

fn policy() -> Policy {
    Policy::load(format!("{ROOT}/policies/policy.json")).unwrap()
}

/// The real ontology and policy, asked without a network. `true` switches one off.
struct Local {
    shacl_down: bool,
    opa_down: bool,
    asked: Vec<String>,
}

fn gate() -> Local {
    Local { shacl_down: false, opa_down: false, asked: vec![] }
}

fn validator() -> &'static Validator {
    static V: OnceLock<Validator> = OnceLock::new();
    V.get_or_init(|| Validator::load(format!("{ROOT}/semantics"), format!("{ROOT}/policies")).unwrap())
}

impl Gate for Local {
    fn shapes(&mut self, stage: &str, data: &Value) -> Result<ShaclReport, String> {
        self.asked.push(stage.into());
        if self.shacl_down { Err("down".into()) } else { ShaclReport::read(validator().validate(&data.to_string())?) }
    }
    fn tool(&mut self, name: &str) -> Result<Verdict, String> {
        if self.opa_down { Err("down".into()) } else { Ok(policy().tool(name)) }
    }
    fn approval(&mut self, event_type: &str, reasons: &[String], waiting: &[String]) -> Result<bool, String> {
        let high = ["unauthorized_presence", "potential_concealment"].contains(&event_type);
        if self.opa_down { Err("down".into()) } else { Ok(high || !reasons.is_empty() || !waiting.is_empty()) }
    }
}

fn high_risk() -> GuardedEvent {
    seen(EventType::UnauthorizedPresence, "after_hours", 6.0)
}

fn seen(event_type: EventType, zone: &str, duration_s: f64) -> GuardedEvent {
    let event = NormalizedEvent {
        event_id: "1.0-a".into(), trace_id: "t".into(), event_type, status: EventStatus::Emitted, lifecycle: Lifecycle::Update,
        camera: "dock".into(), zone: Some(zone.into()), label: "truck".into(), score: Some(0.9), started_at: 0.0, duration_s,
        semantics_version: String::new(), redacted_snapshot_ref: None, raw_payload: None,
    };
    let g = guardrail_engine::guard(&event, Ok(&Semantics::load(format!("{ROOT}/semantics")).unwrap()));
    assert_eq!(g.decision.decision, GuardrailOutcome::Pass);
    g
}

fn low_risk() -> GuardedEvent {
    seen(EventType::VehicleDwell, "loading_dock", 60.0)
}

fn history(_: &str, _: &Value) -> Result<Value, String> {
    Ok(json!({"count": 2}))
}

/// Plays fixed steps, each with a price.
struct Script(Vec<Step>, u64, f64, Duration);

impl Planner for Script {
    fn name(&self) -> &'static str {
        "script"
    }
    fn next(&mut self, _: &GuardedEvent, _: &[Observation], _: Instant) -> Result<Planned, String> {
        std::thread::sleep(self.3);
        if self.0.is_empty() {
            return Err("offline".into());
        }
        Ok(Planned { step: self.0.remove(0), tokens: self.1, cost_usd: self.2 })
    }
}

fn call(name: &str) -> Step {
    let args = if name == "zone_history" { json!({"hours": 24}) } else { json!({}) };
    Step::Tool { name: name.into(), args }
}

fn finish(tools: &[&str]) -> Step {
    Step::Finish { summary: "Truck waits [event 1.0-a]".into(), proposed_tools: tools.iter().map(|t| t.to_string()).collect() }
}

fn play(steps: Vec<Step>) -> Alert {
    run(&low_risk(), &mut Script(steps, 0, 0.0, Duration::ZERO), Some(&policy()), &mut gate(), BUDGET, history)
}

#[test]
fn a_low_risk_event_only_notifies() {
    let a = run(&low_risk(), &mut MockPlanner, Some(&policy()), &mut gate(), BUDGET, history);
    assert_eq!((a.topic(), a.requires_human_approval), (TOPIC_NOTIFY, false));
    assert!(a.summary.contains("2 earlier in 24 hours"), "{}", a.summary);
}

#[test]
fn a_high_risk_event_waits_for_a_person() {
    let a = run(&high_risk(), &mut MockPlanner, Some(&policy()), &mut gate(), BUDGET, history);
    assert_eq!((a.topic(), a.requires_human_approval), (TOPIC_PENDING, true));
}

#[test]
fn one_step_is_not_enough_and_escalates() {
    let a = run(&low_risk(), &mut MockPlanner, Some(&policy()), &mut gate(), Budget { steps: 1, ..BUDGET }, history);
    assert_eq!((a.topic(), a.budget_exhausted, a.steps_used), (TOPIC_PENDING, true, 1));
}

#[test]
fn every_budget_stops_the_agent() {
    for (tokens, cost, slow, name) in [(2000, 0.0, 0, "tokens"), (0, 1.0, 0, "cost"), (0, f64::NAN, 0, "cost"), (0, 0.0, 30, "time")] {
        let budget = Budget { time: Duration::from_millis(if slow > 0 { 5 } else { 5000 }), ..BUDGET };
        let mut agent = Script(vec![finish(&[])], tokens, cost, Duration::from_millis(slow));
        let a = run(&low_risk(), &mut agent, Some(&policy()), &mut gate(), budget, history);
        assert_eq!(a.escalation_reasons, [format!("budget_exhausted: {name}")]);
    }
}

#[test]
fn critical_and_unknown_tools_never_run() {
    for name in ["unlock_door", "shell"] {
        let mut ran = false;
        let a = run(&low_risk(), &mut Script(vec![call(name), finish(&[])], 0, 0.0, Duration::ZERO), Some(&policy()), &mut gate(), BUDGET, |_, _| {
            ran = true;
            Ok(json!(1))
        });
        assert!(!ran && a.topic() == TOPIC_PENDING && a.escalation_reasons == [format!("denied_tool: {name}")]);
    }
}

#[test]
fn an_action_waits_for_approval() {
    let a = play(vec![finish(&["create_ticket"])]);
    assert_eq!((a.actions_awaiting_approval.as_slice(), a.topic()), (["create_ticket".to_string()].as_slice(), TOPIC_PENDING));
}

#[test]
fn no_policy_means_no_tools_and_a_person_decides() {
    let a = run(&low_risk(), &mut MockPlanner, None, &mut gate(), BUDGET, |_, _| panic!("a tool ran without a policy"));
    assert_eq!((a.topic(), a.policy_version.as_str()), (TOPIC_PENDING, "unavailable"));
}

#[test]
fn a_failing_agent_still_leads_to_an_alert() {
    assert_eq!(play(vec![]).escalation_reasons, ["agent_failed: offline"]);
}

#[test]
fn a_summary_must_name_its_event() {
    let a = play(vec![Step::Finish { summary: "All is fine".into(), proposed_tools: vec![] }]);
    assert_eq!(a.escalation_reasons, ["summary_without_source"]);
}

fn calls(a: &Alert) -> Vec<(&str, &str)> {
    a.observations.iter().map(|o| (o.tool.as_str(), o.outcome)).collect()
}

#[test]
fn a_message_about_a_high_risk_event_is_rejected_and_corrected() {
    let a = run(&high_risk(), &mut MockPlanner, Some(&policy()), &mut gate(), BUDGET, history);
    assert_eq!(calls(&a)[2..], [("send_notification", "rejected"), ("request_human_review", "ran")]);
    assert!(a.observations[2].result.as_ref().unwrap_err().contains("needs an approval"));
}

#[test]
fn an_agent_that_does_not_learn_is_stopped() {
    let steps = (0..6).map(|_| call("send_notification")).collect();
    let a = run(&high_risk(), &mut Script(steps, 0, 0.0, Duration::ZERO), Some(&policy()), &mut gate(), BUDGET, history);
    assert_eq!((a.steps_used, a.escalation_reasons.last().unwrap().as_str()), (REJECTIONS as u32 + 1, "rejected_too_often"));
}

#[test]
fn when_a_gate_is_down_no_tool_runs_and_a_person_decides() {
    for (mut g, reason) in [(Local { shacl_down: true, ..gate() }, "validator_unavailable"), (Local { opa_down: true, ..gate() }, "policy_unavailable")] {
        let a = run(&low_risk(), &mut MockPlanner, Some(&policy()), &mut g, BUDGET, |_, _| panic!("a tool ran"));
        assert_eq!((a.topic(), a.escalation_reasons.as_slice()), (TOPIC_PENDING, [reason.to_string()].as_slice()));
    }
}

#[test]
fn wrong_arguments_never_reach_a_tool() {
    let step = Step::Tool { name: "zone_history".into(), args: json!({"hours": 24, "sql": "SELECT 1"}) };
    let a = run(&low_risk(), &mut Script(vec![step, finish(&[])], 0, 0.0, Duration::ZERO), Some(&policy()), &mut gate(), BUDGET, |_, _| panic!("a tool ran"));
    assert_eq!(calls(&a), [("zone_history", "rejected")]);
}

#[test]
fn every_call_and_the_alert_are_checked() {
    let mut g = gate();
    run(&low_risk(), &mut MockPlanner, Some(&policy()), &mut g, BUDGET, history);
    assert_eq!(g.asked, ["tool1", "tool2", "tool3", "alert"]);
}
