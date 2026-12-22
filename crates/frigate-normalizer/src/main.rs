//! arivien-normalizer: frigate/events in, arivien/events/normalized out.

use event_store::semantics::Semantics;
use event_store::{bus::Bus, env, env_num, now, tag, telemetry, NormalizedEvent, Store, TOPIC_FRIGATE, TOPIC_NORMALIZED};
use frigate_normalizer::Normalizer;
use serde_json::json;
use std::time::Duration;

const SERVICE: &str = "arivien-normalizer";

fn main() {
    // A wrong business definition must not run: stop, and let the healthcheck show it.
    let semantics = Semantics::load(env("SEMANTICS_DIR", "/semantics")).unwrap_or_else(|e| {
        eprintln!("semantics: {e}");
        std::process::exit(1)
    });
    if std::env::args().nth(1).as_deref() == Some("--check-semantics") {
        println!("semantics ok: {}", semantics.version());
        return;
    }
    let store = Store::open(env("DB_PATH", "/data/arivien.db")).expect("event store");
    let raw = Store::open_raw(env("RAW_DB_PATH", "/raw/raw.db")).expect("raw store");
    telemetry::log(SERVICE, "info", "starting", json!({"semantics": semantics.version()}));
    telemetry::serve_metrics();
    let mut normalizer = Normalizer::new(semantics, env_num("TRACK_TIMEOUT_S", 300.0));
    let bus = Bus::connect(SERVICE, &[TOPIC_FRIGATE]);

    let publish = |e: &NormalizedEvent| {
        let started = now();
        // After a restart the same object is met again; the store remembers it.
        if store.has_event(e).unwrap_or(false) {
            return telemetry::add("arivien_events_total", "result", "duplicate", 1.0);
        }
        // Published first: a full disk must not silence an alarm. The guardrails
        // hold the event when they cannot store their decision.
        if !bus.send(TOPIC_NORMALIZED, &json!(e)) {
            telemetry::add("arivien_events_total", "result", "not_sent", 1.0);
            return telemetry::log(SERVICE, "error", "queue full", json!({"event": e.key()}));
        }
        if let Err(error) = raw.save_raw(e).and_then(|()| store.save_event(e)) {
            telemetry::add("arivien_store_errors_total", "service", SERVICE, 1.0);
            telemetry::log(SERVICE, "error", "not stored", json!({"event": e.key(), "error": error.to_string()}));
        }
        telemetry::add("arivien_events_total", "result", &tag(&e.status), 1.0);
        telemetry::span(SERVICE, "normalize", &e.trace_id, started, &[("event_id", e.event_id.clone()), ("event_type", e.event_type.name())]);
        telemetry::log(SERVICE, "info", "event", json!({"event": e.key(), "status": e.status, "duration_s": e.duration_s, "trace_id": e.trace_id}));
    };

    loop {
        if let Some(message) = bus.next(Duration::from_secs(1)) {
            let parsed = serde_json::from_slice(&message.payload).map_err(|e| e.to_string());
            match parsed.and_then(|m| normalizer.message(&m, now())) {
                Ok(events) => events.iter().for_each(&publish),
                Err(error) => {
                    telemetry::add("arivien_events_total", "result", "malformed", 1.0);
                    telemetry::log(SERVICE, "error", "malformed message", json!({ "error": error }));
                }
            }
            bus.done(&message);
        }
        normalizer.tick(now()).iter().for_each(&publish);
    }
}
