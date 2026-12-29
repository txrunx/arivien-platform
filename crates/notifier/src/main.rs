//! arivien-notifier: alerts in, phone messages out. It has no database. The broker is
//! its queue: an alert is confirmed only after the phone service took it.

use event_store::{app::App, app::Device, bus::Bus, env, env_num, now, telemetry, web, TOPIC_NOTIFY, TOPIC_PENDING, TOPIC_PHONE, TOPIC_REMINDER, TOPIC_TEST};
use notifier::push::{self, Sent};
use notifier::{message, Message, Phone};
use rumqttc::Publish;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::Read;
use std::time::Duration;

const SERVICE: &str = "arivien-notifier";
const FIRST_PAUSE_S: f64 = 2.0;
/// The push services want to know whom to ask when something is wrong.
/// It names nobody: PUSH_CONTACT can.
const CONTACT: &str = "mailto:admin@example.com";
/// The app and the chosen service (ntfy, Telegram) each have a lane: when one of them is broken,
/// the alerts of the other do not wait behind it, and nobody gets a message twice.
#[derive(Default)]
struct Lane {
    error: Option<String>,
    next_try: f64,
    pause: f64,
}

impl Lane {
    /// True when it is time to give up.
    fn failed(&mut self, error: String, alert: &Value, give_up_after: f64) -> bool {
        telemetry::add("arivien_phone_total", "result", "failed", 1.0);
        telemetry::log(SERVICE, "error", "not sent", json!({"alert": alert["alert_id"], "error": error}));
        self.error = Some(error);
        if now() - alert["created_at"].as_f64().unwrap_or_else(now) > give_up_after {
            return true;
        }
        self.pause = if self.pause == 0.0 { FIRST_PAUSE_S } else { (self.pause * 2.0).min(60.0) };
        self.next_try = now() + self.pause;
        false
    }
}

struct Item {
    m: Publish,
    /// What came out of each lane. The broker may forget the alert when both are done.
    app: Option<&'static str>,
    phone: Option<&'static str>,
}

const REPORT_EVERY_S: f64 = 20.0;
const AT_ONCE: usize = 20;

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
    let (from_app, contact, also) = (env("APP_FILE", "/phone/app.json"), env("PUSH_CONTACT", CONTACT), env("PUSH_ALSO", ""));
    let app = || -> App { std::fs::read_to_string(&from_app).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default() };
    // To every phone. What came back, and the ones that are not there any more.
    let to_apps = |app: &App, m: &Message, place: &str, only: Option<&Value>| -> (usize, Vec<String>, Vec<String>) {
        let wanted = |d: &&Device| only.is_none_or(|o| o.as_array().is_some_and(|l| l.iter().any(|i| *i == d.id)));
        let (contact, also) = (&contact, &also);
        let wanted: Vec<&Device> = app.devices.iter().filter(wanted).collect();
        let mut results: Vec<(String, Sent)> = vec![];
        // The container may have 200 threads, so many phones get it in groups.
        for group in wanted.chunks(AT_ONCE) {
            std::thread::scope(|s| {
                let all: Vec<_> = group.iter().map(|d| (d.id.clone(), s.spawn(move || push::send(app, d, m, place, contact, also, now())))).collect();
                results.extend(all.into_iter().map(|(id, t)| (id, t.join().unwrap_or_else(|_| Sent::No("Not sent to the app.".into())))));
            });
        }
        let (mut sent, mut gone, mut wrong) = (0, vec![], vec![]);
        for (id, r) in results {
            match r {
                Sent::Yes => sent += 1,
                Sent::Gone => gone.push(id),
                Sent::No(e) => wrong.push(e),
            }
        }
        wrong.dedup();
        (sent, gone, wrong)
    };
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
    let mut queue: VecDeque<Item> = VecDeque::new();
    let (mut to_app, mut to_phone) = (Lane::default(), Lane::default());
    let mut devices: Vec<Device> = vec![];
    let (mut tested_at, mut sent_at, mut chats) = (0.0, 0.0, Value::Null);
    let (mut gone, mut app_said) = (Vec::<String>::new(), Value::Null);
    let (mut settings, mut said, mut next_report) = (file(), Value::Null, 0.0);
    loop {
        if file() != settings {
            // Another phone: what went wrong before says nothing about it.
            settings = file();
            (tested_at, sent_at, chats) = (0.0, 0.0, Value::Null);
            to_phone = Lane::default();
        }
        let mut apps = app();
        if apps.devices != devices {
            devices.clone_from(&apps.devices);
            to_app = Lane::default();
        }
        gone.retain(|id| apps.devices.iter().any(|d| d.id == *id));
        let trouble: Vec<&str> = [&to_phone.error, &to_app.error].into_iter().flatten().map(String::as_str).collect();
        let mut state = match load() {
            Ok(p) if p.connected() || !devices.is_empty() => {
                if trouble.is_empty() {
                    json!({"state": "ok"})
                } else {
                    json!({"state": "failing", "error": trouble.join(" ")})
                }
            }
            Ok(p) => json!({"state": if p.telegram.is_some() { "unfinished" } else { "off" }}),
            Err(e) => json!({"state": "failing", "error": e}),
        };
        (state["tested_at"], state["sent_at"], state["chats"]) = (json!(tested_at), json!(sent_at), chats.clone());
        (state["gone"], state["app"], state["apps"]) = (json!(gone), app_said.clone(), json!(apps.devices.len()));
        if state != said || now() > next_report {
            let _ = bus.send(TOPIC_PHONE, &state);
            (said, next_report) = (state, now() + REPORT_EVERY_S);
        }
        let ready = queue.iter().any(|q| (q.app.is_none() && to_app.next_try <= now()) || (q.phone.is_none() && to_phone.next_try <= now()));
        if let Some(m) = bus.next(Duration::from_millis(if ready { 1 } else { 1000 })) {
            let v: Value = serde_json::from_slice(&m.payload).unwrap_or_default();
            // Somebody may have switched the app on while the line was quiet.
            apps = app();
            devices.clone_from(&apps.devices);
            if m.topic == TOPIC_TEST {
                if v["what"] == "phone" {
                    to_phone = Lane { error: load().and_then(|p| p.send(&test, p.link.as_deref().unwrap_or(&link), None)).err(), ..Lane::default() };
                    tested_at = now();
                } else if v["what"] == "app" {
                    let (sent, lost, wrong) = to_apps(&apps, &test, "", Some(&v["to"]));
                    gone.extend(lost);
                    let error = if sent > 0 {
                        None
                    } else {
                        Some(wrong.first().cloned().unwrap_or_else(|| "This phone does not take messages any more. Switch them on again.".into()))
                    };
                    app_said = json!({"tested_at": now(), "error": error});
                } else if v["what"] == "chats" {
                    chats = match load().and_then(|p| p.chats()) {
                        Ok(list) => json!({"at": now(), "list": list}),
                        Err(e) => json!({"at": now(), "error": e}),
                    };
                }
                bus.done(&m);
            } else if m.topic == TOPIC_NOTIFY && !load().ok().and_then(|p| p.everything).unwrap_or(everything) {
                bus.done(&m);
            } else if let Some(same) = queue.iter_mut().find(|q| q.m.topic == m.topic && q.m.payload == m.payload) {
                same.m = m; // the broker sent it again after a break
            } else {
                queue.push_back(Item { m, app: None, phone: None });
            }
        }
        // Read again each time: a phone connected meanwhile gets the message.
        let phone = load();
        let read = |m: &Publish| -> Value { serde_json::from_slice(&m.payload).unwrap_or_default() };
        let words = |m: &Publish, alert: &Value| {
            // When phone.json is broken, the app still rings, but without a place.
            let named = phone.as_ref().ok().filter(|p| p.details.unwrap_or(details)).map(|p| &p.names);
            message(&m.topic, alert, named, with_summary, now())
        };
        if let Some(q) = queue.iter_mut().find(|q| q.app.is_none()).filter(|_| to_app.next_try <= now()) {
            let alert = read(&q.m);
            if devices.is_empty() {
                q.app = Some("off");
            } else {
                let text = words(&q.m, &alert);
                let list = if text.urgent { "waiting" } else { "information" };
                let place = format!("#/alerts/{list}/{}", alert["alert_id"].as_str().unwrap_or_default());
                let (sent, lost, wrong) = to_apps(&apps, &text, &place, None);
                gone.extend(lost);
                if sent > 0 {
                    // One phone that is refused for good must not stop the others.
                    to_app = Lane { error: wrong.first().cloned(), ..Lane::default() };
                    (q.app, sent_at) = (Some("sent"), now());
                } else if wrong.is_empty() {
                    q.app = Some("off"); // every phone gave the app up
                } else if to_app.failed(wrong.join(" "), &alert, give_up_after) {
                    q.app = Some("given_up");
                }
            }
        }
        if let Some(q) = queue.iter_mut().find(|q| q.phone.is_none()).filter(|_| to_phone.next_try <= now()) {
            let alert = read(&q.m);
            let sent = match &phone {
                Ok(p) if !p.connected() => None,
                Ok(p) => {
                    let picture = alert["picture"].as_str().filter(|_| p.pictures && q.m.topic != TOPIC_REMINDER).and_then(|id| picture(&redactor, id));
                    Some(p.send(&words(&q.m, &alert), p.link.as_deref().unwrap_or(&link), picture.as_deref()))
                }
                Err(e) => Some(Err(e.clone())),
            };
            match sent {
                None => q.phone = Some("off"),
                Some(Ok(())) => {
                    to_phone = Lane::default();
                    (q.phone, sent_at) = (Some("sent"), now());
                }
                Some(Err(e)) => {
                    if to_phone.failed(e, &alert, give_up_after) {
                        q.phone = Some("given_up");
                    }
                }
            }
        }
        queue.retain(|q| {
            let (Some(app), Some(phone)) = (q.app, q.phone) else { return true };
            // Off only when both are: one that is not used says nothing.
            let result = if app == "off" {
                phone
            } else if phone == "off" || phone == app {
                app
            } else {
                "sent"
            };
            telemetry::add("arivien_phone_total", "result", result, 1.0);
            let alert = read(&q.m);
            telemetry::log(
                SERVICE,
                "info",
                "phone",
                json!({"alert": alert["alert_id"], "result": result, "app": app, "service": phone, "trace_id": alert["trace_id"]}),
            );
            bus.done(&q.m);
            false
        });
    }
}

/// Only the blurred one: the redactor gives no other.
fn picture(redactor: &str, id: &str) -> Option<Vec<u8>> {
    let r = ureq::get(&format!("{redactor}/picture/{id}")).timeout(Duration::from_secs(5)).call().ok()?;
    let mut jpeg = vec![];
    r.into_reader().take(4 << 20).read_to_end(&mut jpeg).ok()?;
    Some(jpeg).filter(|j| !j.is_empty())
}
