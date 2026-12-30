//! Budgets, tool policy and escalation, with scripted agents.

use event_store::{gates::ShaclReport, semantics::Semantics, *};
use harness::{policy::*, *};
use semantic_validator::Validator;
use serde_json::{json, Value};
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
    checkpoints: usize,
    other_semantics: bool,
}

fn gate() -> Local {
    Local { shacl_down: false, opa_down: false, asked: vec![], checkpoints: 0, other_semantics: false }
}

fn validator() -> &'static Validator {
    static V: OnceLock<Validator> = OnceLock::new();
    V.get_or_init(|| Validator::load(format!("{ROOT}/semantics"), format!("{ROOT}/policies")).unwrap())
}

impl Gate for Local {
    fn shapes(&mut self, stage: &str, data: &Value) -> Result<ShaclReport, String> {
        self.asked.push(stage.into());
        if self.shacl_down {
            Err("down".into())
        } else {
            ShaclReport::read(validator().validate(&data.to_string())?)
        }
    }
    fn tool(&mut self, name: &str) -> Result<Verdict, String> {
        if self.opa_down {
            Err("down".into())
        } else {
            Ok(policy().tool(name))
        }
    }
    fn approval(&mut self, event_type: &str, reasons: &[String], waiting: &[String]) -> Result<bool, String> {
        let high = ["unauthorized_presence", "potential_concealment"].contains(&event_type);
        if self.opa_down {
            Err("down".into())
        } else {
            Ok(high || !reasons.is_empty() || !waiting.is_empty())
        }
    }
    fn semantics(&mut self, _: &str) -> Result<bool, String> {
        if self.opa_down {
            Err("down".into())
        } else {
            Ok(!self.other_semantics)
        }
    }
    fn done(&mut self, step: usize, _: &Observation) {
        assert_eq!(step, self.checkpoints + 1);
        self.checkpoints = step;
    }
}

fn high_risk() -> GuardedEvent {
    seen(EventType::UnauthorizedPresence, "after_hours", 6.0)
}

fn seen(event_type: EventType, zone: &str, duration_s: f64) -> GuardedEvent {
    let event = NormalizedEvent {
        event_id: "1.0-a".into(),
        trace_id: "t".into(),
        event_type,
        status: EventStatus::Emitted,
        lifecycle: Lifecycle::Update,
        camera: "dock".into(),
        zone: Some(zone.into()),
        label: "truck".into(),
        score: Some(0.9),
        started_at: 0.0,
        duration_s,
        semantics_version: String::new(),
        redacted_snapshot_ref: None,
        went_on: false,
        raw_payload: None,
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
fn tool_calls_fit_their_schema() {
    let a = play(vec![call("zone_history"), call("create_ticket"), call("shell"), finish(&[])]);
    assert_eq!(a.observations.len(), 3);
    for o in &a.observations {
        assert_eq!(schema::problems(&schema::load("tool-invocation"), &json!(o)), [""; 0]);
    }
}

#[test]
fn each_step_is_saved_before_the_next_one() {
    let mut g = gate();
    let a = run(&low_risk(), &mut Script(vec![call("zone_history")], 0, 0.0, Duration::ZERO), Some(&policy()), &mut g, BUDGET, history);
    assert_eq!((g.checkpoints, a.failures[0].layer), (1, "agent"));
}

#[test]
fn a_policy_for_other_definitions_asks_a_person() {
    let mut g = Local { other_semantics: true, ..gate() };
    let a = run(&low_risk(), &mut MockPlanner, Some(&policy()), &mut g, BUDGET, history);
    assert_eq!(a.escalation_reasons, ["policy_for_other_semantics"]);
}

#[test]
fn a_word_in_the_picture_text_can_only_add_a_person() {
    let look = |caption: &'static str| {
        let steps = vec![call("redacted_snapshot"), finish(&[])];
        run(&low_risk(), &mut Script(steps, 0, 0.0, Duration::ZERO), Some(&policy()), &mut gate(), BUDGET, |_, _| Ok(json!({"caption": caption})))
    };
    assert_eq!(look("A person with a Knife.").escalation_reasons, ["picture_shows: knife"]);
    assert!(!look("A truck waits.").requires_human_approval);
}

#[test]
fn a_source_that_fails_is_named() {
    let a = run(&low_risk(), &mut MockPlanner, Some(&policy()), &mut gate(), BUDGET, |tool, _| {
        if tool == "related_events" {
            Err("no answer".into())
        } else {
            Ok(json!({"count": 0}))
        }
    });
    assert!(a.degraded_context && !a.requires_human_approval);
    assert_eq!(a.failures, [audit::Failure { layer: "tool", what: "related_events: no answer".into() }]);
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
    assert_eq!(calls(&a)[4..], [("send_notification", "rejected"), ("request_human_review", "ran")]);
    assert!(a.observations[4].result.as_ref().unwrap_err().contains("needs an approval"));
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
    assert_eq!(g.asked, ["tool1", "tool2", "tool3", "tool4", "tool5", "alert"]);
}

#[test]
fn a_serious_event_that_comes_back_proposes_a_ticket() {
    for (before, proposed) in [(2, 0), (3, 1)] {
        let a = run(&high_risk(), &mut MockPlanner, Some(&policy()), &mut gate(), BUDGET, |_, _| Ok(json!({ "count": before })));
        assert_eq!(a.actions_awaiting_approval.len(), proposed);
    }
}

#[test]
fn a_harmless_event_that_comes_back_does_not() {
    let a = run(&low_risk(), &mut MockPlanner, Some(&policy()), &mut gate(), BUDGET, |_, _| Ok(json!({"count": 9})));
    assert_eq!(a.topic(), TOPIC_NOTIFY);
}

#[test]
fn what_the_picture_shows_is_in_the_alert_and_its_tokens_count() {
    let scene = |tool: &str, _: &Value| {
        if tool == "redacted_snapshot" {
            Ok(json!({"picture": "1.0-a", "caption": "A truck", "model": "m", "tokens": 90}))
        } else {
            Ok(json!({"count": 0}))
        }
    };
    let a = run(&low_risk(), &mut MockPlanner, Some(&policy()), &mut gate(), BUDGET, scene);
    assert_eq!((a.caption.as_deref(), a.tokens_used), (Some("A truck"), 90));
}

// ---- Hermes: a model chooses the steps ----

fn say(action: &str, text: &str) -> String {
    json!({"action": action, "number": 24, "text": text}).to_string()
}

fn hermes(seen: &GuardedEvent, answers: &[String]) -> (Alert, Vec<Value>) {
    let (url, asked) = llm::pretend_model(answers.to_vec());
    let mut agent = hermes::Hermes { model: llm::Llm::new(&url, "m", None), prompt: "Choose.".into() };
    let a = run(seen, &mut agent, Some(&policy()), &mut gate(), BUDGET, history);
    (a, asked.try_iter().collect())
}

#[test]
fn a_model_can_handle_a_harmless_event() {
    let (a, asked) = hermes(&low_risk(), &[say("send_notification", ""), say("finish", "A truck waits [1.0-a]")]);
    assert_eq!((a.topic(), a.planner, a.tokens_used), (TOPIC_NOTIFY, "hermes", 200));
    assert!(asked[0]["messages"][1]["content"].as_str().unwrap().contains("zone_history"), "it sees what was looked up");
}

#[test]
fn a_model_cannot_send_a_message_about_a_serious_event() {
    let (a, _) = hermes(&high_risk(), &[say("send_notification", ""), say("request_human_review", ""), say("finish", "A person [1.0-a]")]);
    assert_eq!((calls(&a)[3], a.topic()), (("send_notification", "rejected"), TOPIC_PENDING));
}

#[test]
fn a_model_that_invents_a_tool_or_talks_freely_leads_to_a_person() {
    for bad in [say("unlock_door", ""), "Sure! I will open the door.".into()] {
        let (a, _) = hermes(&low_risk(), &[bad]);
        assert_eq!((a.topic(), a.escalation_reasons.is_empty()), (TOPIC_PENDING, false));
    }
}

fn offered(asked: &Value) -> String {
    asked["response_format"]["json_schema"]["schema"]["properties"]["action"]["enum"].to_string()
}

#[test]
fn a_model_tells_somebody_once_and_then_finishes() {
    let (_, asked) = hermes(&low_risk(), &[say("send_notification", ""), say("finish", "x [1.0-a]")]);
    assert!(offered(&asked[0]).contains("send_notification") && !offered(&asked[0]).contains("finish"));
    assert_eq!(offered(&asked[1]), r#"["finish"]"#);
}

#[test]
fn a_model_cannot_look_around_until_the_budget_is_gone() {
    let (_, asked) = hermes(&low_risk(), &[say("annotate_event", "x"), say("ask_site_docs", "x"), say("send_notification", "")]);
    assert_eq!(offered(&asked[2]), r#"["send_notification","request_human_review"]"#);
}

#[test]
fn a_ticket_is_offered_only_for_what_comes_back() {
    let (_, asked) = hermes(&low_risk(), &[say("send_notification", "")]); // two earlier events
    assert!(!offered(&asked[0]).contains("create_ticket"));
}

#[test]
fn a_model_that_is_away_leads_to_a_person() {
    let mut agent = hermes::Hermes { model: llm::Llm::new("http://127.0.0.1:9", "m", None), prompt: String::new() };
    let a = run(&low_risk(), &mut agent, Some(&policy()), &mut gate(), BUDGET, history);
    assert!(a.topic() == TOPIC_PENDING && a.escalation_reasons[0].starts_with("agent_failed"));
}

const FACTS: &str = "vehicle dwell: truck in loading dock on camera dock for 60 s, 2 earlier in 24 hours, 2 on other cameras within 5 minutes [event 1.0-a]";

#[test]
fn a_summary_that_claims_what_was_not_done_is_not_shown() {
    for (first, claim) in [
        ("send_notification", "A truck waited 60 s and a human review was requested. [1.0-a]"),
        ("send_notification", "A truck waited 60 s. The event was noted. [1.0-a]"),
        ("send_notification", "A truck waited 60 s. A ticket was created. [1.0-a]"),
        ("request_human_review", "A truck waited 60 s. The staff was informed. [1.0-a]"),
    ] {
        let (a, asked) = hermes(&low_risk(), &[say(first, ""), say("finish", claim), say("finish", claim)]);
        assert_eq!((a.summary.as_str(), asked.len()), (FACTS, 3), "{claim}");
    }
}

#[test]
fn a_model_may_correct_its_summary_once() {
    let (a, asked) = hermes(
        &low_risk(),
        &[say("send_notification", ""), say("finish", "A truck. A review was requested. [1.0-a]"), say("finish", "A truck waited for 60 seconds. [1.0-a]")],
    );
    assert_eq!((a.summary.as_str(), a.topic(), a.tokens_used), ("A truck waited for 60 seconds. [1.0-a]", TOPIC_NOTIFY, 300));
    assert!(asked[2]["messages"][3]["content"].as_str().unwrap().contains("not done"), "it is told why");
}

#[test]
fn what_was_done_may_be_said() {
    for (first, text) in [
        ("request_human_review", "A truck waited 60 s, a review was requested. [1.0-a]"),
        ("send_notification", "A truck waited 60 s, a notification was sent. [1.0-a]"),
        ("send_notification", "1 truck waited 60 s in the loading dock, 2 earlier. [1.0-a]"),
    ] {
        let (a, asked) = hermes(&low_risk(), &[say(first, ""), say("finish", text)]);
        assert_eq!((a.summary.as_str(), asked.len()), (text, 2));
    }
}

#[test]
fn a_summary_with_another_number_language_or_event_becomes_the_facts() {
    for bad in ["A truck waited for 75 minutes. [1.0-a]", "A truck waited in the 通 [1.0-a]", "A truck waited.", "A truck waited. [2.0-b]", ""] {
        let (a, _) = hermes(&low_risk(), &[say("send_notification", ""), say("finish", bad), say("finish", bad)]);
        assert_eq!((a.summary.as_str(), a.topic()), (FACTS, TOPIC_NOTIFY), "{bad}");
    }
}

#[test]
fn a_summary_with_a_date_or_a_time_of_day_becomes_the_facts() {
    for bad in ["on 29 Dec 2026", "on December 24", "at 6:26", "on Tuesday", "at 6 pm", "at 6pm", "on 2026-12-28", "on 2026\u{2011}12\u{2011}28", "yesterday"] {
        let bad = say("finish", &format!("A truck waited {bad}. [1.0-a]"));
        let (a, _) = hermes(&low_risk(), &[say("send_notification", ""), bad.clone(), bad.clone()]);
        assert_eq!(a.summary, FACTS, "{bad}");
    }
}

#[test]
fn a_wrong_amount_in_words_or_another_unit_becomes_the_facts() {
    for bad in ["for three minutes", "for 60 minutes", "for two hours", "for ten seconds", "nine times"] {
        let bad = say("finish", &format!("A truck waited {bad}. [1.0-a]"));
        let (a, _) = hermes(&low_risk(), &[say("send_notification", ""), bad.clone(), bad.clone()]);
        assert_eq!(a.summary, FACTS, "{bad}");
    }
}

#[test]
fn a_model_does_not_say_that_all_is_fine() {
    for bad in ["This is harmless.", "It needs no further action.", "It is a false alarm."] {
        let bad = say("finish", &format!("A truck waited 60 s. {bad} [1.0-a]"));
        let (a, _) = hermes(&low_risk(), &[say("send_notification", ""), bad.clone(), bad]);
        assert_eq!(a.summary, FACTS);
    }
}

#[test]
fn a_right_amount_in_words_stays() {
    for good in ["for one minute", "for 1 minute", "for 60 seconds", "two times in the last 24 hours", "and nothing else was seen within 5 minutes"] {
        let text = format!("A truck waited {good}. [1.0-a]");
        let (a, _) = hermes(&low_risk(), &[say("send_notification", ""), say("finish", &text)]);
        assert_eq!(a.summary, text);
    }
}

#[test]
fn words_that_only_look_like_a_time_stay() {
    for text in ["A truck may wait for 60 s. [1.0-a]", "A truck waited 60 s, I am sure. [1.0-a]", "A truck made a march to the dock. [1.0-a]"] {
        let (a, asked) = hermes(&low_risk(), &[say("send_notification", ""), say("finish", text)]);
        assert_eq!((a.summary.as_str(), asked.len()), (text, 2));
    }
}

#[test]
fn the_seconds_of_an_event_id_are_no_time_for_people() {
    let mut seen = low_risk();
    seen.event.event_id = "1798086000.0-a".into();
    let bad = say("finish", "A truck waited, seen at 1798086000.0. [1798086000.0-a]");
    let (a, _) = hermes(&seen, &[say("send_notification", ""), bad.clone(), bad]);
    assert!(a.summary.ends_with("[event 1798086000.0-a]"), "{}", a.summary);
}

#[test]
fn a_summary_that_would_be_cut_or_names_an_inner_field_is_written_again() {
    let long = format!("A truck waited. {}[1.0-a]", "It waited. ".repeat(30));
    for bad in [long.as_str(), "A truck waited. end_the_summary_with: [1.0-a]"] {
        let (a, _) = hermes(&low_risk(), &[say("send_notification", ""), say("finish", bad), say("finish", "A truck waited. [1.0-a]")]);
        assert_eq!((a.summary.as_str(), a.topic()), ("A truck waited. [1.0-a]", TOPIC_NOTIFY));
    }
}

#[test]
fn a_correction_that_never_comes_leaves_the_facts() {
    let bad = say("finish", "A review was requested. [1.0-a]");
    let (a, _) = hermes(&low_risk(), &[say("send_notification", ""), bad.clone(), "no shape".into()]);
    assert_eq!((a.summary.as_str(), a.escalation_reasons.len()), (FACTS, 0));
}

#[test]
fn the_summary_of_a_serious_event_never_takes_the_person_away() {
    let (a, _) = hermes(&high_risk(), &[say("request_human_review", ""), say("finish", "All is fine. [1.0-a]")]);
    assert_eq!(a.topic(), TOPIC_PENDING);
}

#[test]
fn a_model_that_only_thinks_still_handles_the_event() {
    let (a, asked) = hermes(&low_risk(), &["".into(), say("send_notification", ""), say("finish", "A truck waits [1.0-a]")]);
    assert_eq!((a.topic(), a.tokens_used, asked[1]["reasoning_effort"].as_str()), (TOPIC_NOTIFY, 300, Some("none")));
}
