//! arivien-notifier: alerts in, phone messages out. It has no database. The broker is
//! its queue: an alert is confirmed only after the phone service took it.

use event_store::{bus::Bus, env, env_num, now, telemetry, web, TOPIC_NOTIFY, TOPIC_PENDING, TOPIC_PHONE, TOPIC_REMINDER, TOPIC_TEST};
use notifier::{message, Message, Phone};
use rumqttc::Publish;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::Read;
use std::time::Duration;

const SERVICE: &str = "arivien-notifier";
const FIRST_PAUSE_S: f64 = 2.0;
const REPORT_EVERY_S: f64 = 20.0;

fn main() {
    // What the settings page wrote counts, as soon as somebody used it.
    let (from_page, from_files) = (env("PHONE_PAGE_FILE", "/phone/phone.json"), env("PHONE_FILE", "/run/secrets/phone"));
    let chosen = || if std::path::Path::new(&from_page).exists() { &from_page } else { &from_files };
    let (load, file) = (|| Phone::load(chosen()), || std::fs::read_to_string(chosen()).unwrap_or_default());
    let test = Message { title: "Arivien test".into(), text: "Phone alerts work.".into(), urgent: false };
    let link = env("ARIVIEN_URL", "");
    let details = env("PHONE_DETAILS", "off") == "on";
    let with_summary = env("PHONE_SUMMARY", "off") == "on";
    let everything = env("PHONE_FOR", "pending") == "all";
    let give_up_after = env_num("PHONE_GIVE_UP_S", 86400.0);
    if std::env::args().nth(1).as_deref() == Some("--test") {
        match load().and_then(|p| p.send(&test, &link, None)) {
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
    let redactor = web::url("REDACTOR_URL", "http://arivien-redactor:8080");
    // Alerts that nobody took yet, oldest first. A test does not wait behind them.
    let mut queue: VecDeque<Publish> = VecDeque::new();
    let (mut pause, mut next_try) = (FIRST_PAUSE_S, 0.0);
    let (mut last_error, mut tested_at, mut sent_at, mut chats) = (None::<String>, 0.0, 0.0, Value::Null);
    let (mut settings, mut said, mut next_report) = (file(), Value::Null, 0.0);
    loop {
        if file() != settings {
            // Another phone: what went wrong before says nothing about it.
            settings = file();
            (last_error, tested_at, sent_at, chats) = (None, 0.0, 0.0, Value::Null);
            (pause, next_try) = (FIRST_PAUSE_S, 0.0);
        }
        let mut state = match load() {
            Ok(p) if p.connected() && last_error.is_none() => json!({"state": "ok"}),
            Ok(p) if p.connected() => json!({"state": "failing", "error": last_error}),
            Ok(p) => json!({"state": if p.telegram.is_some() { "unfinished" } else { "off" }}),
            Err(e) => json!({"state": "failing", "error": e}),
        };
        (state["tested_at"], state["sent_at"], state["chats"]) = (json!(tested_at), json!(sent_at), chats.clone());
        if state != said || now() > next_report {
            let _ = bus.send(TOPIC_PHONE, &state);
            (said, next_report) = (state, now() + REPORT_EVERY_S);
        }
        if let Some(m) = bus.next(Duration::from_millis(if queue.is_empty() || next_try > now() { 1000 } else { 1 })) {
            let v: Value = serde_json::from_slice(&m.payload).unwrap_or_default();
            if m.topic == TOPIC_TEST {
                if v["what"] == "phone" {
                    last_error = load().and_then(|p| p.send(&test, p.link.as_deref().unwrap_or(&link), None)).err();
                    tested_at = now();
                    next_try = 0.0;
                } else if v["what"] == "chats" {
                    chats = match load().and_then(|p| p.chats()) {
                        Ok(list) => json!({"at": now(), "list": list}),
                        Err(e) => json!({"at": now(), "error": e}),
                    };
                }
                bus.done(&m);
            } else if m.topic == TOPIC_NOTIFY && !load().ok().and_then(|p| p.everything).unwrap_or(everything) {
                bus.done(&m);
            } else if let Some(same) = queue.iter_mut().find(|q| q.topic == m.topic && q.payload == m.payload) {
                *same = m; // the broker sent it again after a break
            } else {
                queue.push_back(m);
            }
        }
        if next_try > now() {
            continue;
        }
        let Some(m) = queue.front() else { continue };
        let alert: Value = serde_json::from_slice(&m.payload).unwrap_or_default();
        // Read again each time: a phone connected meanwhile gets the message.
        let phone = load();
        let result = if phone.as_ref().is_ok_and(|p| !p.connected()) {
            "off"
        } else {
            let sent = phone.and_then(|p| {
                let picture = alert["picture"].as_str().filter(|_| p.pictures && m.topic != TOPIC_REMINDER).and_then(|id| picture(&redactor, id));
                p.send(
                    &message(&m.topic, &alert, p.details.unwrap_or(details).then_some(&p.names), with_summary, now()),
                    p.link.as_deref().unwrap_or(&link),
                    picture.as_deref(),
                )
            });
            match sent {
                Ok(()) => {
                    (last_error, sent_at) = (None, now());
                    "sent"
                }
                Err(error) => {
                    telemetry::add("arivien_phone_total", "result", "failed", 1.0);
                    telemetry::log(SERVICE, "error", "not sent", json!({"alert": alert["alert_id"], "error": error}));
                    last_error = Some(error);
                    if now() - alert["created_at"].as_f64().unwrap_or_else(now) <= give_up_after {
                        next_try = now() + pause;
                        pause = (pause * 2.0).min(60.0);
                        continue;
                    }
                    "given_up"
                }
            }
        };
        (pause, next_try) = (FIRST_PAUSE_S, 0.0);
        telemetry::add("arivien_phone_total", "result", result, 1.0);
        telemetry::log(SERVICE, "info", "phone", json!({"alert": alert["alert_id"], "result": result, "trace_id": alert["trace_id"]}));
        bus.done(m);
        queue.pop_front();
    }
}

/// Only the blurred one: the redactor gives no other.
fn picture(redactor: &str, id: &str) -> Option<Vec<u8>> {
    let r = ureq::get(&format!("{redactor}/picture/{id}")).timeout(Duration::from_secs(5)).call().ok()?;
    let mut jpeg = vec![];
    r.into_reader().take(4 << 20).read_to_end(&mut jpeg).ok()?;
    Some(jpeg).filter(|j| !j.is_empty())
}
