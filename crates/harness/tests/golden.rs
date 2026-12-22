//! Replays tests/golden-set/events.jsonl through normalizer, guardrails and harness.

use event_store::semantics::Semantics;
use event_store::{tag, GuardrailOutcome};
use frigate_normalizer::Normalizer;
use harness::{policy::Policy, run, Budget, MockPlanner};
use serde_json::{json, Value};
use std::time::Duration;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

#[test]
fn golden_set() {
    let semantics = Semantics::load(format!("{ROOT}/semantics")).unwrap();
    let policy = Policy::load(format!("{ROOT}/policies/policy.json")).unwrap();
    let budget = Budget { steps: 4, tokens: 4000, cost_usd: 0.05, time: Duration::from_secs(20) };
    let text = std::fs::read_to_string(format!("{ROOT}/tests/golden-set/events.jsonl")).unwrap();
    let mut wrong = vec![];
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let case: Value = serde_json::from_str(line).unwrap();
        let mut normalizer = Normalizer::new(semantics.clone(), 300.0);
        let mut got = vec![];
        for m in case["messages"].as_array().unwrap() {
            let at = m["after"]["frame_time"].as_f64().unwrap();
            for event in normalizer.message(m, at).unwrap() {
                let g = guardrail_engine::guard(&event, Ok(&semantics));
                let approval = (g.decision.decision == GuardrailOutcome::Pass)
                    .then(|| run(&g, &mut MockPlanner, Some(&policy), budget, |_, _| Ok(json!({"count": 0}))).requires_human_approval);
                got.push(json!({"event_type": event.event_type, "decision": tag(&g.decision.decision), "approval": approval}));
            }
        }
        let want = json!([{"event_type": case["expected_event_type"], "decision": case["expected_decision"], "approval": case["expected_approval"]}]);
        println!("{:<34} {}", case["name"].as_str().unwrap(), if json!(got) == want { "ok" } else { "WRONG" });
        if json!(got) != want {
            wrong.push(format!("{}: got {}, expected {want}", case["name"], json!(got)));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
