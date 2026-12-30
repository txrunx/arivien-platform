//! arivien-normalizer: frigate/events in, arivien/events/normalized out.

use event_store::semantics::Semantics;
use event_store::{bus::Bus, env, env_num, now, tag, telemetry, NormalizedEvent, Store, TOPIC_FRIGATE, TOPIC_NORMALIZED};
use frigate_normalizer::Normalizer;
use serde_json::json;
use std::time::Duration;

const SERVICE: &str = "arivien-normalizer";

fn main() {
    // For scripts/backup.sh, which runs in this image
    if let Some(done) = event_store::seal::command() {
        if let Err(e) = done {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    // A wrong business definition must not run: stop, and let the healthcheck show it.
    let semantics = Semantics::load(env("SEMANTICS_DIR", "/semantics")).unwrap_or_else(|e| {
        eprintln!("semantics: {e}");
        std::process::exit(1)
    });
    if std::env::args().nth(1).as_deref() == Some("--check-semantics") {
        println!("semantics ok: {}", semantics.version());
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--test-area") {
        // For the smoke test: an area of this site where a person needs an answer right now
        let Some((zone, seconds)) = semantics.closed_area(now()) else { std::process::exit(1) };
        let camera = semantics.about.areas().find(|(_, a)| a.id == zone).map_or("dock", |(c, _)| c.id.as_str());
        return println!("{zone} {} {camera}", seconds.ceil());
    }
    let store = Store::open(env("DB_PATH", "/data/arivien.db")).expect("event store");
    let raw = Store::open_raw(env("RAW_DB_PATH", "/raw/raw.db")).expect("raw store");
    if std::env::args().nth(1).as_deref() == Some("--quarantine") {
        for (at, error, message) in raw.quarantined(20).expect("raw store") {
            println!("{at:.0} {error}: {}", message.chars().take(300).collect::<String>());
        }
        return;
    }
    telemetry::log(SERVICE, "info", "starting", json!({"semantics": semantics.version()}));
    for metric in ["events_received_total", "events_normalized_total", "events_quarantined_total"] {
        telemetry::count(metric, 0.0);
    }
    telemetry::zero("arivien_events_total", "result", &["emitted", "insufficient_evidence", "duplicate", "not_sent", "malformed"]);
    telemetry::zero("arivien_store_errors_total", "service", &[SERVICE]);
    telemetry::serve_metrics();
    let dir = env("SEMANTICS_DIR", "/semantics");
    let mut place = std::fs::canonicalize(&dir).ok();
    let mut normalizer = Normalizer::new(semantics, env_num("TRACK_TIMEOUT_S", 300.0));
    let (keep, keep_raw) = (env_num("RETAIN_DAYS", 0.0), env_num("RAW_RETAIN_DAYS", 30.0));
    let mut next_cleaning = 0.0;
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
        telemetry::count("events_normalized_total", 1.0);
        telemetry::span(SERVICE, "normalize", &e.trace_id, started, &[("event_id", e.event_id.clone()), ("event_type", e.event_type.name())]);
        telemetry::log(SERVICE, "info", "event", json!({"event": e.key(), "status": e.status, "duration_s": e.duration_s, "trace_id": e.trace_id}));
    };

    loop {
        if let Some(message) = bus.next(Duration::from_secs(1)) {
            telemetry::count("events_received_total", 1.0);
            let parsed = serde_json::from_slice(&message.payload).map_err(|e| e.to_string());
            match parsed.and_then(|m| normalizer.message(&m, now())) {
                Ok(events) => events.iter().for_each(&publish),
                Err(error) => {
                    telemetry::add("arivien_events_total", "result", "malformed", 1.0);
                    telemetry::count("events_quarantined_total", 1.0);
                    let kept = raw.quarantine(&error, &message.payload).is_ok();
                    telemetry::log(SERVICE, "error", "malformed message", json!({"error": error, "kept": kept}));
                }
            }
            bus.done(&message);
        }
        if now() >= next_cleaning {
            next_cleaning = now() + 3600.0;
            // 0 days = keep for ever
            let before = |days: f64| (days > 0.0).then(|| now() - days * 86400.0);
            let events = before(keep).map_or(Ok(0), |t| store.forget_before(t));
            let messages = before(keep_raw).map_or(Ok(0), |t| raw.forget_raw_before(t));
            match events.and_then(|e| messages.map(|m| (e, m))) {
                Ok((0, 0)) => {}
                Ok((events, messages)) => telemetry::log(SERVICE, "info", "old data deleted", json!({"events": events, "raw_messages": messages})),
                Err(error) => telemetry::log(SERVICE, "error", "old data not deleted", json!({"error": error.to_string()})),
            }
        }
        // The settings page put other rules in place. Taken while running: a new start would forget
        // who stands in the picture, and a new area would stay silent until somebody else comes.
        let there = std::fs::canonicalize(&dir).ok();
        if there.is_some() && there != place {
            let new = Semantics::load(&dir).unwrap_or_else(|e| {
                eprintln!("semantics: {e}");
                std::process::exit(1)
            });
            telemetry::log(SERVICE, "info", "new settings", json!({"semantics": new.version(), "in_the_picture": normalizer.active()}));
            normalizer.use_rules(new);
            place = there;
        }
        normalizer.tick(now()).iter().for_each(&publish);
    }
}
