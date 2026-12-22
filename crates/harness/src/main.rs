//! arivien-harness: arivien/events/guarded in, arivien/alerts/pending or notify out.

use event_store::{bus::Bus, env, env_num, now, telemetry, GuardedEvent, GuardrailOutcome, Store, TOPIC_GUARDED};
use harness::{policy::Policy, run, Budget, MockPlanner};
use serde_json::json;
use std::time::Duration;

const SERVICE: &str = "arivien-harness";

fn main() {
    let store = Store::open(env("DB_PATH", "/data/arivien.db")).expect("event store");
    let budget = Budget {
        steps: env_num("HARNESS_MAX_STEPS", 4.0) as u32,
        tokens: env_num("HARNESS_MAX_TOKENS", 4000.0) as u64,
        cost_usd: env_num("HARNESS_MAX_COST_USD", 0.05),
        time: Duration::from_secs_f64(env_num("HARNESS_MAX_SECONDS", 20.0)),
    };
    let policy_file = env("POLICY_FILE", "/policies/policy.json");
    telemetry::log(SERVICE, "info", "starting", json!({"budget": format!("{budget:?}")}));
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
        let policy = Policy::load(&policy_file)
            .map_err(|error| telemetry::log(SERVICE, "error", "policy unavailable", json!({ "error": error })))
            .ok();
        let alert = run(&seen, &mut MockPlanner, policy.as_ref(), budget, |name, args| match name {
            "zone_history" => {
                let hours = args["hours"].as_f64().unwrap_or(24.0).clamp(1.0, 24.0 * 30.0);
                store.earlier_events(&seen.event, hours * 3600.0).map(|n| json!({ "count": n })).map_err(|e| e.to_string())
            }
            _ => Err("not available in v0.2".into()),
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
        telemetry::add("arivien_alerts_total", "topic", topic.rsplit('/').next().unwrap_or(topic), 1.0);
        telemetry::add("arivien_agent_steps_total", "planner", alert.planner, alert.steps_used.into());
        if alert.budget_exhausted {
            telemetry::add("arivien_budget_exhausted_total", "planner", alert.planner, 1.0);
        }
        telemetry::span(SERVICE, "triage", &alert.trace_id, started, &[("event_id", alert.event_id.clone()), ("topic", topic.into())]);
        telemetry::log(SERVICE, "info", "alert", json!({"alert": alert.alert_id, "topic": topic, "reasons": alert.escalation_reasons, "trace_id": alert.trace_id}));
        bus.done(&message);
    }
}
