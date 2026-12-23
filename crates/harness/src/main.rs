//! arivien-harness: arivien/events/guarded in, arivien/alerts/pending or notify out.

use event_store::gates::{Gates, ShaclReport};
use event_store::{bus::Bus, env, env_num, now, telemetry, web, GuardedEvent, GuardrailOutcome, Store, TOPIC_GUARDED};
use harness::{hermes::Hermes, policy::*, run, Budget, Gate, MockPlanner, Observation, Planner};
use serde_json::{json, Value};
use std::time::Duration;

const SERVICE: &str = "arivien-harness";

/// Asks the two services and writes down what the validator said.
struct Remote<'a> {
    gates: &'a Gates,
    store: &'a Store,
    event_key: String,
}

impl Gate for Remote<'_> {
    fn shapes(&mut self, stage: &str, data: &Value) -> Result<ShaclReport, String> {
        let report = self.gates.validate(data)?;
        // A check that cannot be audited does not count.
        self.store.save_shacl(&self.event_key, stage, data, &report).map_err(|e| e.to_string())?;
        Ok(report)
    }

    fn tool(&mut self, name: &str) -> Result<Verdict, String> {
        self.gates.opa("tools/verdict", &json!({ "tool": name })).and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
    }

    fn approval(&mut self, event_type: &str, reasons: &[String], waiting: &[String]) -> Result<bool, String> {
        let input = json!({"event_type": event_type, "escalation_reasons": reasons, "actions_awaiting_approval": waiting});
        self.gates.opa("approval/required", &input)?.as_bool().ok_or("OPA did not say yes or no".into())
    }

    fn semantics(&mut self, version: &str) -> Result<bool, String> {
        self.gates.opa("semantics/fits", &json!({ "semantics_version": version }))?.as_bool().ok_or("OPA did not say yes or no".into())
    }

    fn done(&mut self, step: usize, o: &Observation) {
        if let Err(error) = self.store.save_tool_call(&self.event_key, step, &o.tool, o.outcome, &json!(o)) {
            telemetry::log(SERVICE, "error", "tool call not stored", json!({"alert": self.event_key, "error": error.to_string()}));
        }
    }
}

fn main() {
    let store = Store::open(env("DB_PATH", "/data/arivien.db")).expect("event store");
    let budget = Budget {
        steps: env_num("HARNESS_MAX_STEPS", 8.0) as u32,
        tokens: env_num("HARNESS_MAX_TOKENS", 4000.0) as u64,
        cost_usd: env_num("HARNESS_MAX_COST_USD", 0.05),
        time: Duration::from_secs_f64(env_num("HARNESS_MAX_SECONDS", 20.0)),
    };
    let (gates, rag) = (Gates::from_env(), web::url("RAG_URL", "http://arivien-rag:8080"));
    let redactor = web::url("REDACTOR_URL", "http://arivien-redactor:8080");
    let policy_file = env("POLICY_FILE", "/policies/policy.json");
    let mut planner: Box<dyn Planner> = match env("PLANNER", "mock").as_str() {
        "mock" => Box::new(MockPlanner),
        "hermes" => Box::new(Hermes::from_env(&env("PROMPTS_DIR", "/policies/prompts")).unwrap_or_else(|e| panic!("{e}"))),
        other => panic!("PLANNER must be mock or hermes, not {other:?}"),
    };
    telemetry::log(SERVICE, "info", "starting", json!({"budget": format!("{budget:?}"), "planner": planner.name()}));
    for metric in ["agent_invocations_total", "agent_budget_exhausted_total", "policy_denials_total", "agent_unusual_order_total"] {
        telemetry::count(metric, 0.0);
    }
    telemetry::zero("arivien_alerts_total", "topic", &["pending", "notify", "malformed"]);
    telemetry::zero("arivien_tool_calls_total", "outcome", &["ran", "rejected", "failed", "denied", "waits_for_approval"]);
    telemetry::zero("tool_invocations_total", "risk_level", &["READ", "WRITE", "EXECUTE", "CRITICAL", "unknown"]);
    telemetry::zero("agent_failures_total", "layer", &["policy", "semantics", "agent", "budget", "tool"]);
    telemetry::zero("arivien_store_errors_total", "service", &[SERVICE]);
    telemetry::zero("arivien_budget_exhausted_total", "planner", &[planner.name()]);
    telemetry::serve_metrics();
    let bus = Bus::connect(SERVICE, &[TOPIC_GUARDED]);
    loop {
        let Some(message) = bus.next(Duration::from_secs(60)) else { continue };
        let started = now();
        let seen = match serde_json::from_slice::<GuardedEvent>(&message.payload) {
            Ok(g) => GuardedEvent { event: g.event.redacted(), ..g },
            Err(error) => {
                telemetry::add("arivien_alerts_total", "topic", "malformed", 1.0);
                telemetry::log(SERVICE, "error", "malformed message", json!({"error": error.to_string()}));
                bus.done(&message);
                continue;
            }
        };
        // A message can arrive twice; the alert goes out once.
        if seen.decision.decision != GuardrailOutcome::Pass || store.has_alert(&seen.event).unwrap_or(false) {
            bus.done(&message);
            continue;
        }
        let policy = Policy::load(&policy_file).map_err(|error| telemetry::log(SERVICE, "error", "policy unavailable", json!({ "error": error }))).ok();
        let search = |question: &str| web::post(&format!("{rag}/search"), &json!({"text": question, "trace_id": seen.event.trace_id}), Duration::from_secs(5));
        let mut gate = Remote { gates: &gates, store: &store, event_key: seen.event.key() };
        let alert = run(&seen, planner.as_mut(), policy.as_ref(), &mut gate, budget, |name, args| match name {
            "zone_history" => {
                let hours = args["hours"].as_f64().unwrap_or(24.0).clamp(1.0, 24.0 * 30.0);
                store.earlier_events(&seen.event, hours * 3600.0).map(|n| json!({ "count": n })).map_err(|e| e.to_string())
            }
            "related_events" => store
                .related_events(&seen.event, args["minutes"].as_f64().unwrap_or(5.0).clamp(1.0, 60.0) * 60.0)
                .map(|found| json!({"count": found.len(), "citations": found}))
                .map_err(|e| e.to_string()),
            "redacted_snapshot" => {
                let asked = json!({"event_id": seen.event.event_id, "trace_id": seen.event.trace_id});
                web::post(&format!("{redactor}/scene"), &asked, budget.time.mul_f64(0.8))
            }
            "search_events" => search(args["question"].as_str().unwrap_or_default()),
            "search_history_summary" => search(&format!("summary of the last {} days", args["days"])),
            "ask_site_docs" => search(&format!("what does the document say: {}", args["question"].as_str().unwrap_or_default())),
            // These only record the wish. Where the alert goes is decided below, by rules. The
            // note is kept with the tool call.
            "send_notification" | "request_human_review" | "annotate_event" => Ok(json!({"noted": true})),
            _ => Err("this tool cannot be run here".into()),
        });
        let topic = alert.topic();
        if !bus.send(topic, &json!(alert)) {
            telemetry::log(SERVICE, "error", "queue full", json!({"alert": alert.alert_id}));
            continue; // not confirmed, so the broker sends it again
        }
        if let Err(error) = store.save_alert(&seen.event, topic, &json!(alert)) {
            telemetry::add("arivien_store_errors_total", "service", SERVICE, 1.0);
            telemetry::log(SERVICE, "error", "not stored", json!({"alert": alert.alert_id, "error": error.to_string()}));
        }
        if let (Some(text), Some(model)) = (&alert.caption, &alert.caption_model) {
            if let Err(error) = store.save_caption(&alert.alert_id, text, model) {
                telemetry::log(SERVICE, "error", "caption not stored", json!({"alert": alert.alert_id, "error": error.to_string()}));
            }
        }
        for (i, o) in alert.observations.iter().enumerate() {
            telemetry::child(SERVICE, ("tool", i + 1), Some("triage"), &alert.trace_id, o.times, &[("tool", o.tool.clone()), ("outcome", o.outcome.into())]);
            telemetry::add("arivien_tool_calls_total", "outcome", o.outcome, 1.0);
            telemetry::add("tool_invocations_total", "risk_level", &o.risk.map_or("unknown".into(), |r| event_store::tag(&r)), 1.0);
            telemetry::count("policy_denials_total", f64::from(u8::from(o.outcome == "denied")));
        }
        telemetry::add("arivien_alerts_total", "topic", topic.rsplit('/').next().unwrap_or(topic), 1.0);
        telemetry::add("arivien_agent_steps_total", "planner", alert.planner, alert.steps_used.into());
        telemetry::count("agent_invocations_total", 1.0);
        telemetry::count("agent_tokens_total", alert.tokens_used as f64);
        telemetry::count("agent_cost_usd_total", alert.cost_usd);
        telemetry::count("agent_unusual_order_total", f64::from(u8::from(!alert.unusual_order.is_empty())));
        for f in &alert.failures {
            telemetry::add("agent_failures_total", "layer", f.layer, 1.0);
        }
        if alert.budget_exhausted {
            telemetry::count("agent_budget_exhausted_total", 1.0);
            telemetry::add("arivien_budget_exhausted_total", "planner", alert.planner, 1.0);
        }
        telemetry::span(SERVICE, "triage", &alert.trace_id, started, &[("event_id", alert.event_id.clone()), ("topic", topic.into())]);
        telemetry::log(
            SERVICE,
            "info",
            "alert",
            json!({"alert": alert.alert_id, "topic": topic, "reasons": alert.escalation_reasons, "trace_id": alert.trace_id}),
        );
        bus.done(&message);
    }
}
