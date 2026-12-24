//! What goes to the phone. The way there leads over the internet, so every alert goes
//! through the cloud gate first. Camera and zone names are added only on request.

use event_store::{cloud_gate, title, TOPIC_REMINDER};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Phone {
    pub ntfy: Option<Ntfy>,
    pub telegram: Option<Telegram>,
    /// From the settings page. Without it the service keeps what its environment says.
    pub everything: Option<bool>,
    pub details: Option<bool>,
    pub link: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ntfy {
    pub server: String,
    pub topic: String,
    pub token: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Telegram {
    pub token: String,
    pub chat: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub title: String,
    pub text: String,
    pub urgent: bool,
}

pub fn message(topic: &str, alert: &Value, details: bool, now: f64) -> Message {
    // When the gate refuses, the phone still rings, but without any content.
    let safe = cloud_gate::classify(alert).unwrap_or(Value::Null);
    let urgent = safe["requires_human_approval"].as_bool().unwrap_or(true);
    let mut text = String::new();
    if details && !safe.is_null() {
        let place = |k: &str| alert[k].as_str().map(|s| s.replace('_', " "));
        let parts = [place("zone"), place("camera").map(|c| format!("camera {c}")), alert["duration_s"].as_f64().map(|s| format!("{s:.0} seconds"))];
        text = parts.into_iter().flatten().collect::<Vec<_>>().join(", ") + ". ";
    }
    text += if urgent { "Please decide in Arivien." } else { "For your information." };
    let minutes = (now - safe["created_at"].as_f64().unwrap_or(now)) / 60.0;
    if topic != TOPIC_REMINDER && minutes >= 2.0 {
        text += &format!(" This message is late: it happened {minutes:.0} minutes ago.");
    }
    let what = title(safe["event_type"].as_str().unwrap_or_default());
    Message { title: if topic == TOPIC_REMINDER { format!("Still waiting: {what}") } else { what.into() }, text, urgent }
}

impl Phone {
    pub fn load(file: &str) -> Result<Self, String> {
        let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
        serde_json::from_str(&text).map_err(|e| format!("phone.json: {e}"))
    }

    pub fn connected(&self) -> bool {
        self.ntfy.is_some() || self.telegram.is_some()
    }

    /// Ok when at least one way worked. Errors never contain an address, because the
    /// Telegram token is part of it.
    pub fn send(&self, m: &Message, link: &str) -> Result<(), String> {
        let mut errors = vec![];
        let mut sent = false;
        let mut attempt = |way: &str, request: ureq::Request, body: Value| match request.send_string(&body.to_string()) {
            Ok(_) => sent = true,
            Err(ureq::Error::Status(code, _)) => errors.push(format!("{way} answered {code}")),
            Err(ureq::Error::Transport(t)) => errors.push(format!("{way}: {}", t.kind())),
        };
        let post = |url: &str| ureq::post(url).timeout(Duration::from_secs(15)).set("Content-Type", "application/json");
        if let Some(n) = &self.ntfy {
            let mut body = json!({"topic": n.topic, "title": m.title, "message": m.text, "priority": if m.urgent { 5 } else { 3 }});
            if !link.is_empty() {
                body["click"] = json!(link);
            }
            let mut request = post(n.server.trim_end_matches('/'));
            if let Some(token) = &n.token {
                request = request.set("Authorization", &format!("Bearer {token}"));
            }
            attempt("ntfy", request, body);
        }
        if let Some(t) = &self.telegram {
            let text = format!("{}\n{}\n{link}", m.title, m.text);
            let body = json!({"chat_id": t.chat, "text": text.trim(), "disable_notification": !m.urgent, "link_preview_options": {"is_disabled": true}});
            attempt("Telegram", post(&format!("https://api.telegram.org/bot{}/sendMessage", t.token)), body);
        }
        if sent {
            Ok(())
        } else if errors.is_empty() {
            Err("no phone is connected".into())
        } else {
            Err(errors.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use event_store::TOPIC_PENDING;
    use std::io::{Read, Write};

    fn alert() -> Value {
        json!({"event_type": "unauthorized_presence", "requires_human_approval": true, "created_at": 1000.0, "zone": "cold_room", "camera": "ward_3", "duration_s": 6.2})
    }

    #[test]
    fn names_of_places_stay_home_unless_asked_for() {
        let m = message(TOPIC_PENDING, &alert(), false, 1000.0);
        assert_eq!((m.title.as_str(), m.text.as_str()), ("Person in a closed area", "Please decide in Arivien."));
        assert_eq!(message(TOPIC_PENDING, &alert(), true, 1000.0).text, "cold room, camera ward 3, 6 seconds. Please decide in Arivien.");
    }

    #[test]
    fn private_data_is_not_sent_but_the_phone_rings() {
        let mut a = alert();
        a["raw_payload"] = json!({"after": {"sub_label": "Asha"}});
        assert_eq!(message(TOPIC_PENDING, &a, true, 1000.0), Message { title: "New alert".into(), text: "Please decide in Arivien.".into(), urgent: true });
    }

    #[test]
    fn a_late_message_says_so() {
        assert!(message(TOPIC_PENDING, &alert(), false, 1600.0).text.contains("10 minutes ago"));
    }

    #[test]
    fn a_reminder_is_recognisable() {
        assert_eq!(message(TOPIC_REMINDER, &alert(), false, 1600.0).title, "Still waiting: Person in a closed area");
    }

    fn server(status: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut got = String::new();
            while !got.ends_with('}') {
                let mut b = [0; 2048];
                let n = s.read(&mut b).unwrap();
                got += &String::from_utf8_lossy(&b[..n]);
            }
            write!(s, "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            got
        });
        (address, thread)
    }

    fn ntfy(server: String) -> Phone {
        Phone { ntfy: Some(Ntfy { server, topic: "secret-topic".into(), token: None }), ..Phone::default() }
    }

    #[test]
    fn ntfy_gets_the_message_with_its_link() {
        let (address, got) = server("200 OK");
        ntfy(address).send(&message(TOPIC_PENDING, &alert(), false, 1000.0), "https://box:8443").unwrap();
        let got = got.join().unwrap();
        assert!(got.contains("\"topic\":\"secret-topic\"") && got.contains("\"click\":\"https://box:8443\"") && got.contains("\"priority\":5"), "{got}");
    }

    #[test]
    fn a_refusal_is_reported_without_secrets() {
        let (address, _got) = server("403 Forbidden");
        assert_eq!(ntfy(address).send(&message(TOPIC_PENDING, &alert(), false, 1000.0), ""), Err("ntfy answered 403".into()));
    }

    #[test]
    fn without_a_phone_nothing_is_sent() {
        assert!(!Phone::default().connected());
        assert!(Phone::default().send(&message(TOPIC_PENDING, &alert(), false, 1000.0), "").is_err());
    }
}
