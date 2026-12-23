//! arivien-notifier: alerts in, phone messages out. It has no database. The broker is
//! its queue: an alert is confirmed only after the phone service took it.

use event_store::{bus::Bus, env, env_num, now, telemetry, TOPIC_NOTIFY, TOPIC_PENDING, TOPIC_PHONE, TOPIC_REMINDER};
use notifier::{message, Message, Phone};
use serde_json::{json, Value};
use std::time::Duration;

const SERVICE: &str = "arivien-notifier";

fn main() {
    let file = env("PHONE_FILE", "/run/secrets/phone");
    let link = env("ARIVIEN_URL", "");
    let details = env("PHONE_DETAILS", "off") == "on";
    let everything = env("PHONE_FOR", "pending") == "all";
    let give_up_after = env_num("PHONE_GIVE_UP_S", 86400.0);
    if std::env::args().nth(1).as_deref() == Some("--test") {
        let test = Message { title: "Arivien test".into(), text: "Phone alerts work.".into(), urgent: false };
        match Phone::load(&file).and_then(|p| p.send(&test, &link)) {
            Ok(()) => return println!("The test message was handed over. Look at your phone."),
            Err(e) => {
                eprintln!("Not sent: {e}");
                std::process::exit(1);
            }
        }
    }
    telemetry::log(SERVICE, "info", "starting", json!({"details": details, "everything": everything}));
    telemetry::zero("arivien_phone_total", "result", &["sent", "failed", "given_up", "off"]);
    telemetry::serve_metrics();
    let bus = Bus::connect(SERVICE, &[TOPIC_PENDING, TOPIC_NOTIFY, TOPIC_REMINDER]);
    let mut last_error: Option<String> = None;
    let report = |error: &Option<String>| {
        let state = match Phone::load(&file) {
            Ok(p) if !p.connected() => json!({"state": "off"}),
            Ok(_) if error.is_none() => json!({"state": "ok"}),
            Ok(_) => json!({"state": "failing", "error": error}),
            Err(e) => json!({"state": "failing", "error": e}),
        };
        let _ = bus.send(TOPIC_PHONE, &state);
    };
    loop {
        report(&last_error);
        let Some(m) = bus.next(Duration::from_secs(20)) else { continue };
        let alert: Value = serde_json::from_slice(&m.payload).unwrap_or_default();
        if m.topic == TOPIC_NOTIFY && !everything {
            bus.done(&m);
            continue;
        }
        let created = alert["created_at"].as_f64().unwrap_or_else(now);
        let mut wait = 2;
        let result = loop {
            // Read again each time: a phone connected meanwhile gets the message.
            let phone = Phone::load(&file);
            if phone.as_ref().is_ok_and(|p| !p.connected()) {
                break "off";
            }
            match phone.and_then(|p| p.send(&message(&m.topic, &alert, details, now()), &link)) {
                Ok(()) => {
                    last_error = None;
                    break "sent";
                }
                Err(error) => {
                    telemetry::add("arivien_phone_total", "result", "failed", 1.0);
                    telemetry::log(SERVICE, "error", "not sent", json!({"alert": alert["alert_id"], "error": error}));
                    last_error = Some(error);
                    report(&last_error);
                }
            }
            if now() - created > give_up_after {
                break "given_up";
            }
            std::thread::sleep(Duration::from_secs(wait));
            wait = (wait * 2).min(60);
        };
        telemetry::add("arivien_phone_total", "result", result, 1.0);
        telemetry::log(SERVICE, "info", "phone", json!({"alert": alert["alert_id"], "result": result, "trace_id": alert["trace_id"]}));
        bus.done(&m);
    }
}
