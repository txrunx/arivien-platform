//! Replays tests/golden-set/events.jsonl and generated.jsonl, 200 cases, through normalizer, guardrails and harness.

use event_store::gates::{event_ld, ShaclReport};
use event_store::semantics::Semantics;
use event_store::{tag, GuardrailOutcome};
use frigate_normalizer::Normalizer;
use harness::{policy::*, run, Budget, Gate, MockPlanner};
use semantic_validator::Validator;
use serde_json::{json, Value};
use std::time::Duration;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

struct Local<'a>(&'a Validator, &'a Policy);

impl Gate for Local<'_> {
    fn shapes(&mut self, _: &str, data: &Value) -> Result<ShaclReport, String> {
        ShaclReport::read(self.0.validate(&data.to_string())?)
    }
    fn tool(&mut self, name: &str) -> Result<Verdict, String> {
        Ok(self.1.tool(name))
    }
    /// Never asks for a person, so the test shows what the harness itself decides.
    fn approval(&mut self, _: &str, _: &[String], _: &[String]) -> Result<bool, String> {
        Ok(false)
    }
    fn semantics(&mut self, _: &str) -> Result<bool, String> {
        Ok(true)
    }
}

#[test]
fn golden_set() {
    let semantics = Semantics::load(format!("{ROOT}/semantics")).unwrap();
    let policy = Policy::load(format!("{ROOT}/policies/policy.json")).unwrap();
    let validator = Validator::load(format!("{ROOT}/semantics"), format!("{ROOT}/policies")).unwrap();
    let budget = Budget { steps: 8, tokens: 4000, cost_usd: 0.05, time: Duration::from_secs(20) };
    let text: String = ["events", "generated"].iter().map(|f| std::fs::read_to_string(format!("{ROOT}/tests/golden-set/{f}.jsonl")).unwrap()).collect();
    assert_eq!(text.lines().count(), 200);
    let mut wrong = vec![];
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let case: Value = serde_json::from_str(line).unwrap();
        let mut normalizer = Normalizer::new(semantics.clone(), 300.0);
        let mut got = vec![];
        for m in case["messages"].as_array().unwrap() {
            let at = m["after"]["frame_time"].as_f64().unwrap();
            for event in normalizer.message(m, at).unwrap() {
                let mut g = guardrail_engine::guard(&event, Ok(&semantics));
                let report = validator.validate(&event_ld(&g.event, semantics.glossary.resolve(&event.label)).to_string());
                guardrail_engine::apply_shapes(&mut g, report.and_then(ShaclReport::read));
                let approval = (g.decision.decision == GuardrailOutcome::Pass).then(|| {
                    let alert = run(&g, &mut MockPlanner, Some(&policy), &mut Local(&validator, &policy), budget, |_, _| Ok(json!({"count": 0})));
                    assert_eq!((alert.failures, alert.unusual_order), (vec![], vec![]));
                    alert.requires_human_approval
                });
                got.push(json!({"event_type": event.event_type, "decision": tag(&g.decision.decision), "approval": approval}));
            }
        }
        // Whoever stays is first told as present, for the reports. That is never an alert.
        if got.len() > 1 && got[0] == json!({"event_type": "person_presence", "decision": "suppress", "approval": null}) {
            got.remove(0);
        }
        let want = json!([{"event_type": case["expected_event_type"], "decision": case["expected_decision"], "approval": case["expected_approval"]}]);
        println!("{:<34} {}", case["name"].as_str().unwrap(), if json!(got) == want { "ok" } else { "WRONG" });
        if json!(got) != want {
            wrong.push(format!("{}: got {}, expected {want}", case["name"], json!(got)));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
