//! arivien-guardrails: arivien/events/normalized in, arivien/events/guarded out.
//! While this service is down the broker keeps its messages: nothing passes by.

use event_store::semantics::Semantics;
use event_store::gates::{event_ld, Gates, ShaclReport};
use event_store::{bus::Bus, env, now, tag, telemetry, NormalizedEvent, Store, TOPIC_GUARDED, TOPIC_NORMALIZED};
use guardrail_engine::{apply_shapes, guard, hold_unstored};
use serde_json::{json, Value};
use std::time::Duration;

const SERVICE: &str = "arivien-guardrails";

/// Three tries: a validator that restarts must not cost an alarm. Then the event is held.
fn validate(gates: &Gates, data: &Value) -> Result<ShaclReport, String> {
    let mut last = String::new();
    for _ in 0..3 {
        match gates.validate(data) {
            Ok(r) => return Ok(r),
            Err(e) => last = e,
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    Err(last)
}

fn main() {
    let store = Store::open(env("DB_PATH", "/data/arivien.db")).expect("event store");
    let gates = Gates::from_env();
    let dir = env("SEMANTICS_DIR", "/semantics");
    telemetry::log(SERVICE, "info", "starting", json!({}));
    telemetry::serve_metrics();
    let bus = Bus::connect(SERVICE, &[TOPIC_NORMALIZED]);
    loop {
        let Some(message) = bus.next(Duration::from_secs(60)) else { continue };
        let started = now();
        match serde_json::from_slice::<NormalizedEvent>(&message.payload) {
            Err(error) => {
                telemetry::add("arivien_decisions_total", "decision", "malformed", 1.0);
                telemetry::log(SERVICE, "error", "malformed message", json!({"error": error.to_string()}));
            }
            Ok(event) => {
                // Read for every event: a file that breaks while running holds events
                // instead of being judged with old rules.
                let semantics = Semantics::load(&dir);
                let mut g = guard(&event, semantics.as_ref().map_err(String::as_str));
                let concept = semantics.as_ref().ok().and_then(|s| s.glossary.resolve(&event.label));
                let data = event_ld(&g.event, concept);
                let report = validate(&gates, &data);
                let stored = report.as_ref().ok().map(|r| store.save_shacl(&event.key(), "event", &data, r)).transpose();
                apply_shapes(&mut g, report);
                let stored = stored.map(|id| g.decision.shacl_report_id = id);
                if let Err(error) = stored.and_then(|()| store.save_decision(&event, &g.decision)) {
                    telemetry::add("arivien_store_errors_total", "service", SERVICE, 1.0);
                    hold_unstored(&mut g, &error.to_string());
                }
                let decision = tag(&g.decision.decision);
                if !bus.send(TOPIC_GUARDED, &json!(g)) {
                    telemetry::log(SERVICE, "error", "queue full", json!({"event": event.key()}));
                    continue; // not confirmed, so the broker sends it again
                }
                telemetry::add("arivien_decisions_total", "decision", &decision, 1.0);
                telemetry::span(SERVICE, "guard", &event.trace_id, started, &[("event_id", event.event_id.clone()), ("decision", decision)]);
                telemetry::log(SERVICE, "info", "decision", json!({"event": event.key(), "decision": g.decision.decision, "reason": g.decision.reason, "trace_id": event.trace_id}));
            }
        }
        bus.done(&message);
    }
}
