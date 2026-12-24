//! arivien-home: alerts in, Home Assistant out. Without settings it waits and does nothing.

use event_store::{bus::Bus, env, now, telemetry, web, TOPIC_HOME, TOPIC_NOTIFY, TOPIC_PENDING, TOPIC_TEST, TOPIC_WAITING};
use home::{trouble, Home, TOO_OLD_S};
use rumqttc::{Client, Event, LastWill, MqttOptions, Packet, QoS};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SERVICE: &str = "arivien-home";
const REPORT_EVERY_S: f64 = 20.0;

fn main() {
    let file = env("HOME_FILE", "/home-assistant/home.json");
    let text = || std::fs::read_to_string(&file).unwrap_or_default();
    let started_with = text();
    let home: Home = serde_json::from_str(&started_with).unwrap_or_default();
    telemetry::log(SERVICE, "info", "starting", json!({"on": home.on}));
    telemetry::zero("arivien_home_total", "result", &["sent", "too_old", "not_sent"]);
    telemetry::serve_metrics();
    let bus = Bus::connect(SERVICE, &[TOPIC_PENDING, TOPIC_NOTIFY, TOPIC_WAITING, TOPIC_TEST]);
    // None: connected. Some: why not.
    let state = Arc::new(Mutex::new(Some("Connecting to Home Assistant.".to_string())));
    let there = home.on.then(|| connect(&home, state.clone()));
    let redactor = web::url("REDACTOR_URL", "http://arivien-redactor:8080");
    let (mut next_report, mut tested_at, mut said) = (0.0, 0.0, Value::Null);
    loop {
        // Other settings: Docker starts this service again with them.
        if text() != started_with {
            telemetry::log(SERVICE, "info", "new settings, starting again", json!({}));
            return;
        }
        let trouble = state.lock().expect("no panic").clone();
        let report = match (&there, &trouble) {
            (None, _) => json!({"state": "off"}),
            (_, None) => json!({"state": "ok", "tested_at": tested_at}),
            (_, Some(e)) => json!({"state": "failing", "error": e}),
        };
        if report != said || now() > next_report {
            let _ = bus.send(TOPIC_HOME, &report);
            (said, next_report) = (report, now() + REPORT_EVERY_S);
        }
        let Some(m) = bus.next(Duration::from_secs(1)) else { continue };
        let v: Value = serde_json::from_slice(&m.payload).unwrap_or_default();
        if let Some(client) = &there {
            let send = |topic: String, body: Vec<u8>, retain: bool| client.try_publish(topic, QoS::AtLeastOnce, retain, body).is_ok();
            match m.topic.as_str() {
                TOPIC_WAITING => {
                    send(home.topic("waiting"), v["waiting"].to_string().into(), true);
                }
                TOPIC_TEST if v["what"] == "home" => {
                    if trouble.is_none() && send(home.topic("last"), b"Test from Arivien".to_vec(), true) {
                        tested_at = now();
                    }
                }
                TOPIC_TEST => {}
                _ if now() - v["created_at"].as_f64().unwrap_or_else(now) > TOO_OLD_S => telemetry::add("arivien_home_total", "result", "too_old", 1.0),
                topic => {
                    let ok = home.alert(&v, topic == TOPIC_PENDING).into_iter().all(|m| send(m.topic, m.body.into(), m.retain));
                    telemetry::add("arivien_home_total", "result", if ok { "sent" } else { "not_sent" }, 1.0);
                    // Only the blurred one leaves Arivien.
                    if let Some(id) = v["picture"].as_str().filter(|_| home.pictures) {
                        if let Ok(r) = ureq::get(&format!("{redactor}/picture/{id}")).timeout(Duration::from_secs(4)).call() {
                            let mut jpeg = vec![];
                            if r.into_reader().take(4 << 20).read_to_end(&mut jpeg).is_ok() {
                                send(home.topic("picture"), jpeg, true);
                            }
                        }
                    }
                }
            }
        }
        bus.done(&m);
    }
}

fn connect(home: &Home, state: Arc<Mutex<Option<String>>>) -> Client {
    let mut options = MqttOptions::new(home.node(), home.host.clone(), home.port);
    options.set_keep_alive(Duration::from_secs(30)).set_max_packet_size(4 << 20, 8 << 20);
    options.set_last_will(LastWill::new(home.topic("online"), "offline", QoS::AtLeastOnce, true));
    if !home.user.is_empty() {
        options.set_credentials(home.user.clone(), home.password.clone().unwrap_or_default());
    }
    let (client, mut connection) = Client::new(options, 200);
    let (publisher, home) = (client.clone(), home.clone());
    std::thread::spawn(move || {
        let ours = home.discovery();
        let names: BTreeSet<_> = ours.iter().map(|m| m.topic.clone()).collect();
        for event in connection.iter() {
            match event {
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    telemetry::log(SERVICE, "info", "connected to Home Assistant", json!({}));
                    // What an earlier version of the settings left there is taken away below.
                    let _ = publisher.try_subscribe(format!("homeassistant/+/{}/+/config", home.node()), QoS::AtLeastOnce);
                    for m in &ours {
                        let _ = publisher.try_publish(&m.topic, QoS::AtLeastOnce, m.retain, m.body.clone());
                    }
                    let _ = publisher.try_publish(home.topic("online"), QoS::AtLeastOnce, true, "online");
                    *state.lock().expect("no panic") = None;
                }
                Ok(Event::Incoming(Packet::Publish(p))) if !p.payload.is_empty() && !names.contains(&p.topic) => {
                    let _ = publisher.try_publish(p.topic, QoS::AtLeastOnce, true, "");
                }
                Ok(_) => {}
                Err(e) => {
                    let e = format!("{e:?} {e}");
                    let text = trouble(&e).to_string();
                    let mut s = state.lock().expect("no panic");
                    if s.as_ref() != Some(&text) {
                        telemetry::log(SERVICE, "error", "Home Assistant", json!({"error": e}));
                        *s = Some(text);
                    }
                    drop(s);
                    std::thread::sleep(Duration::from_secs(5));
                }
            }
        }
    });
    client
}
