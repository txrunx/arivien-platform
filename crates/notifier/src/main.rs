//! arivien-notifier: alerts in, phone messages out. It has no database. The broker is
//! its queue: an alert is confirmed only after the phone service took it.

use event_store::{bus::Bus, env, env_num, now, telemetry, TOPIC_NOTIFY, TOPIC_PENDING, TOPIC_PHONE, TOPIC_REMINDER, TOPIC_TEST};
use notifier::{message, Message, Phone};
use serde_json::{json, Value};
use std::time::Duration;

const SERVICE: &str = "arivien-notifier";

fn main() {
    // What the settings page wrote counts, as soon as somebody used it.
    let (from_page, from_files) = (env("PHONE_PAGE_FILE", "/phone/phone.json"), env("PHONE_FILE", "/run/secrets/phone"));
    let load = || Phone::load(if std::path::Path::new(&from_page).exists() { &from_page } else { &from_files });
    let test = Message { title: "Arivien test".into(), text: "Phone alerts work.".into(), urgent: false };
    let link = env("ARIVIEN_URL", "");
    let details = env("PHONE_DETAILS", "off") == "on";
    let everything = env("PHONE_FOR", "pending") == "all";
    let give_up_after = env_num("PHONE_GIVE_UP_S", 86400.0);
    if std::env::args().nth(1).as_deref() == Some("--test") {
        match load().and_then(|p| p.send(&test, &link)) {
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
    let bus = Bus::connect(SERVICE, &[TOPIC_PENDING, TOPIC_NOTIFY, TOPIC_REMINDER, TOPIC_TEST]);
    let mut last_error: Option<String> = None;
    let mut tested_at = 0.0;
    let report = |error: &Option<String>, tested_at: f64| {
        let state = match load() {
            Ok(p) if !p.connected() => json!({"state": "off"}),
            Ok(_) if error.is_none() => json!({"state": "ok", "tested_at": tested_at}),
            Ok(_) => json!({"state": "failing", "error": error, "tested_at": tested_at}),
            Err(e) => json!({"state": "failing", "error": e}),
        };
        let _ = bus.send(TOPIC_PHONE, &state);
    };
    loop {
        report(&last_error, tested_at);
        let Some(m) = bus.next(Duration::from_secs(20)) else { continue };
        let alert: Value = serde_json::from_slice(&m.payload).unwrap_or_default();
        if m.topic == TOPIC_TEST {
            if alert["what"] == "phone" {
                last_error = load().and_then(|p| p.send(&test, p.link.as_deref().unwrap_or(&link))).err();
                tested_at = now();
            }
            bus.done(&m);
            continue;
        }
        if m.topic == TOPIC_NOTIFY && !load().ok().and_then(|p| p.everything).unwrap_or(everything) {
            bus.done(&m);
            continue;
        }
        let created = alert["created_at"].as_f64().unwrap_or_else(now);
        let mut wait = 2;
        let result = loop {
            // Read again each time: a phone connected meanwhile gets the message.
            let phone = load();
            if phone.as_ref().is_ok_and(|p| !p.connected()) {
                break "off";
            }
            match phone.and_then(|p| p.send(&message(&m.topic, &alert, p.details.unwrap_or(details), now()), p.link.as_deref().unwrap_or(&link))) {
                Ok(()) => {
                    last_error = None;
                    break "sent";
                }
                Err(error) => {
                    telemetry::add("arivien_phone_total", "result", "failed", 1.0);
                    telemetry::log(SERVICE, "error", "not sent", json!({"alert": alert["alert_id"], "error": error}));
                    last_error = Some(error);
                    report(&last_error, tested_at);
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
