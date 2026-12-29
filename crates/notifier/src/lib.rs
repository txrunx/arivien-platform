//! What goes to the phone. The way there leads over the internet, so every alert goes
//! through the cloud gate first. Camera and zone names are added only on request.

pub mod push;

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
    /// What people call the areas and cameras, by their id
    #[serde(default)]
    pub names: Names,
    /// Send the blurred picture too. Off unless an administrator wants it.
    #[serde(default)]
    pub pictures: bool,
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
    /// Empty until somebody chose who gets the messages
    pub chat: String,
    /// Only for tests: a pretend Telegram
    pub server: Option<String>,
}

impl Telegram {
    fn url(&self, method: &str) -> String {
        format!("{}/bot{}/{method}", self.server.as_deref().unwrap_or("https://api.telegram.org"), self.token)
    }
}

pub type Names = std::collections::BTreeMap<String, String>;

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub title: String,
    pub text: String,
    pub urgent: bool,
}

/// `details`: the names for area and camera, or None when they stay in the building.
/// The summary is free text, perhaps by a language model, and a phone message leaves the site.
const LONGEST_SUMMARY: usize = 240;

fn summary(alert: &Value) -> String {
    // "[event 1766400000.1-abc]" is for the screen, not for a phone.
    let parts = alert["summary"].as_str().unwrap_or_default().split('[').map(|p| p.split_once(']').map_or(p, |(_, after)| after));
    let text = parts.flat_map(str::split_whitespace).collect::<Vec<_>>().join(" ");
    let cut: String = text.chars().take(LONGEST_SUMMARY).collect();
    if cut.len() < text.len() {
        format!("{cut}...")
    } else {
        cut
    }
}

/// `details`: the place too. `with_summary`: also what the assistant wrote, and only together
/// with the place.
pub fn message(topic: &str, alert: &Value, details: Option<&Names>, with_summary: bool, now: f64) -> Message {
    // When the gate refuses, the phone still rings, but without any content.
    let safe = cloud_gate::classify(alert).unwrap_or(Value::Null);
    let urgent = safe["requires_human_approval"].as_bool().unwrap_or(true);
    let mut text = String::new();
    if let (Some(names), false) = (details, safe.is_null()) {
        let place = |k: &str| alert[k].as_str().map(|s| names.get(s).cloned().unwrap_or_else(|| s.replace('_', " ")));
        let parts = [place("zone"), place("camera").map(|c| format!("camera {c}")), alert["duration_s"].as_f64().map(|s| format!("{s:.0} seconds"))];
        text = parts.into_iter().flatten().collect::<Vec<_>>().join(", ") + ". ";
        let said = if with_summary { summary(alert) } else { String::new() };
        if !said.is_empty() {
            text += said.trim_end_matches('.');
            text += ". ";
        }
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
        self.ntfy.is_some() || self.telegram.as_ref().is_some_and(|t| !t.chat.is_empty())
    }

    /// Who wrote to the bot: their numbers are needed to send them something.
    pub fn chats(&self) -> Result<Vec<Value>, String> {
        let t = self.telegram.as_ref().ok_or("Save the token of the bot first.")?;
        let r = ureq::get(&t.url("getUpdates")).timeout(Duration::from_secs(15)).call().map_err(|e| explain("Telegram", e))?;
        let v: Value = r.into_string().ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let mut out: Vec<Value> = vec![];
        for u in v["result"].as_array().into_iter().flatten().rev() {
            let Some(chat) = ["message", "channel_post", "my_chat_member"].iter().map(|k| &u[k]["chat"]).find(|c| c["id"].is_i64()) else { continue };
            let name = ["title", "first_name", "last_name"].iter().filter_map(|k| chat[k].as_str()).collect::<Vec<_>>().join(" ");
            let id = json!(chat["id"].to_string());
            if out.len() < 10 && !out.iter().any(|c| c["id"] == id) {
                out.push(json!({"id": id, "name": name}));
            }
        }
        if out.is_empty() {
            return Err("Nobody wrote to the bot yet. Open the bot in Telegram, press Start, write \"hello\", and try again.".into());
        }
        Ok(out)
    }

    /// Ok when at least one way worked. Errors never contain an address, because the
    /// Telegram token is part of it.
    pub fn send(&self, m: &Message, link: &str, picture: Option<&[u8]>) -> Result<(), String> {
        let mut errors = vec![];
        let mut sent = false;
        let mut attempt = |way: &str, request: ureq::Request, body: &[u8]| match request.timeout(Duration::from_secs(15)).send_bytes(body) {
            Ok(_) => sent = true,
            Err(e) => errors.push(explain(way, e)),
        };
        let json = |url: &str| ureq::post(url).set("Content-Type", "application/json");
        if let Some(n) = &self.ntfy {
            let (server, priority) = (n.server.trim_end_matches('/'), if m.urgent { 5 } else { 3 });
            let signed = |r: ureq::Request| match &n.token {
                Some(token) => r.set("Authorization", &format!("Bearer {token}")),
                None => r,
            };
            if let Some(jpeg) = picture {
                let mut r = ureq::put(&format!("{server}/{}", n.topic)).query("title", &m.title).query("message", &m.text).query("filename", "alert.jpg");
                r = r.query("priority", &priority.to_string());
                if !link.is_empty() {
                    r = r.query("click", link);
                }
                attempt("ntfy", signed(r), jpeg);
            } else {
                let mut body = json!({"topic": n.topic, "title": m.title, "message": m.text, "priority": priority});
                if !link.is_empty() {
                    body["click"] = json!(link);
                }
                attempt("ntfy", signed(json(server)), body.to_string().as_bytes());
            }
        }
        if let Some(t) = self.telegram.as_ref().filter(|t| !t.chat.is_empty()) {
            let text = format!("{}\n{}\n{link}", m.title, m.text);
            if let Some(jpeg) = picture {
                let (kind, body) =
                    form(&[("chat_id", &t.chat), ("caption", text.trim()), ("disable_notification", if m.urgent { "false" } else { "true" })], jpeg);
                attempt("Telegram", ureq::post(&t.url("sendPhoto")).set("Content-Type", &kind), &body);
            } else {
                let body = json!({"chat_id": t.chat, "text": text.trim(), "disable_notification": !m.urgent, "link_preview_options": {"is_disabled": true}});
                attempt("Telegram", json(&t.url("sendMessage")), body.to_string().as_bytes());
            }
        }
        if sent {
            Ok(())
        } else if errors.is_empty() {
            Err("no phone is connected".into())
        } else {
            Err(errors.join(" "))
        }
    }
}

/// A picture with some words, as a browser would send a form.
fn form(fields: &[(&str, &str)], jpeg: &[u8]) -> (String, Vec<u8>) {
    const LINE: &str = "arivien-7d1c40f2b9e8";
    let mut out = vec![];
    for (name, value) in fields {
        out.extend(format!("--{LINE}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").bytes());
    }
    out.extend(format!("--{LINE}\r\nContent-Disposition: form-data; name=\"photo\"; filename=\"alert.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n").bytes());
    out.extend(jpeg);
    out.extend(format!("\r\n--{LINE}--\r\n").bytes());
    (format!("multipart/form-data; boundary={LINE}"), out)
}

/// What went wrong and what to do about it, without the address: the token is part of it.
fn explain(way: &str, e: ureq::Error) -> String {
    let (code, said) = match e {
        ureq::Error::Status(code, r) => (code, r.into_string().unwrap_or_default().to_lowercase()),
        ureq::Error::Transport(t) if t.kind() == ureq::ErrorKind::Dns => return format!("{way} is not found. This computer has no way to the internet."),
        ureq::Error::Transport(_) => return format!("{way} does not answer. Does this computer reach the internet?"),
    };
    match (way, code) {
        ("Telegram", 401 | 404) => "Telegram does not know this token. Copy the whole token from BotFather again.".into(),
        ("Telegram", 400) if said.contains("chat not found") => {
            "Telegram does not find this chat. Write \"hello\" to your bot first, then press \"Find my number\".".into()
        }
        ("Telegram", 403) => "The bot may not write there. Open the chat with your bot in Telegram and press Start.".into(),
        ("Telegram", 409) => "Another program uses this bot. Make a bot only for Arivien.".into(),
        ("ntfy", 401 | 403) => "ntfy refuses this channel. Does the server need an access token?".into(),
        (_, 429) => format!("{way} got too many messages. Arivien tries again."),
        _ => format!("{way} answered {code}."),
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
        let m = message(TOPIC_PENDING, &alert(), None, false, 1000.0);
        assert_eq!((m.title.as_str(), m.text.as_str()), ("Person in a closed area", "Please decide in Arivien."));
        assert_eq!(message(TOPIC_PENDING, &alert(), Some(&Names::new()), false, 1000.0).text, "cold room, camera ward 3, 6 seconds. Please decide in Arivien.");
        let names = [("cold_room".to_string(), "Cold room 2".to_string())].into();
        assert!(message(TOPIC_PENDING, &alert(), Some(&names), false, 1000.0).text.starts_with("Cold room 2, camera ward 3"));
    }

    #[test]
    fn private_data_is_not_sent_but_the_phone_rings() {
        let mut a = alert();
        a["raw_payload"] = json!({"after": {"sub_label": "Asha"}});
        assert_eq!(
            message(TOPIC_PENDING, &a, Some(&Names::new()), false, 1000.0),
            Message { title: "New alert".into(), text: "Please decide in Arivien.".into(), urgent: true }
        );
    }

    #[test]
    fn a_late_message_says_so() {
        assert!(message(TOPIC_PENDING, &alert(), None, false, 1600.0).text.contains("10 minutes ago"));
    }

    #[test]
    fn a_reminder_is_recognisable() {
        assert_eq!(message(TOPIC_REMINDER, &alert(), None, false, 1600.0).title, "Still waiting: Person in a closed area");
    }

    /// Answers one request and gives back what it got. The request ends with `end`.
    fn server_until(status: &'static str, body: &'static str, end: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut got = String::new();
            while !got.ends_with(end) {
                let mut b = [0; 2048];
                let n = s.read(&mut b).unwrap();
                got += &String::from_utf8_lossy(&b[..n]);
            }
            write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            got
        });
        (address, thread)
    }

    fn server(status: &'static str) -> (String, std::thread::JoinHandle<String>) {
        server_until(status, "", "}")
    }

    fn telegram(server: String, chat: &str) -> Phone {
        Phone { telegram: Some(Telegram { token: "1:secret".into(), chat: chat.into(), server: Some(server) }), ..Phone::default() }
    }

    #[test]
    fn telegram_says_what_to_do_and_never_the_token() {
        for (status, body, word) in [
            ("401 Unauthorized", "", "token"),
            ("400 Bad Request", r#"{"description":"Bad Request: chat not found"}"#, "Find my number"),
            ("403 Forbidden", "", "press Start"),
        ] {
            let (address, _got) = server_until(status, body, "}");
            let said = telegram(address, "5").send(&message(TOPIC_PENDING, &alert(), None, false, 1000.0), "", None).unwrap_err();
            assert!(said.contains(word) && !said.contains("secret"), "{said}");
        }
    }

    #[test]
    fn the_blurred_picture_goes_along_when_wanted() {
        let m = message(TOPIC_PENDING, &alert(), None, false, 1000.0);
        let (address, got) = server_until("200 OK", "", "JPEG");
        ntfy(address).send(&m, "https://box:8443", Some(b"JPEG")).unwrap();
        let got = got.join().unwrap();
        assert!(got.starts_with("PUT /secret-topic?title=Person+in") || got.starts_with("PUT /secret-topic?title=Person%20in"), "{got}");
        let (address, got) = server_until("200 OK", "", "--\r\n");
        telegram(address, "5").send(&m, "", Some(b"JPEG")).unwrap();
        let got = got.join().unwrap();
        assert!(got.starts_with("POST /bot1:secret/sendPhoto") && got.contains("\r\n\r\nJPEG\r\n") && got.contains("Person in a closed area"), "{got}");
    }

    #[test]
    fn who_wrote_to_the_bot_can_be_chosen() {
        let said = r#"{"ok":true,"result":[{"message":{"chat":{"id":7,"first_name":"Asha"}}},{"message":{"chat":{"id":-100,"title":"Guards"}}},{"message":{"chat":{"id":7,"first_name":"Asha"}}}]}"#;
        let (address, _got) = server_until("200 OK", said, "\r\n\r\n");
        let phone = telegram(address, "");
        assert!(!phone.connected());
        assert_eq!(phone.chats().unwrap(), [json!({"id": "7", "name": "Asha"}), json!({"id": "-100", "name": "Guards"})]);
    }

    fn ntfy(server: String) -> Phone {
        Phone { ntfy: Some(Ntfy { server, topic: "secret-topic".into(), token: None }), ..Phone::default() }
    }

    #[test]
    fn ntfy_gets_the_message_with_its_link() {
        let (address, got) = server("200 OK");
        ntfy(address).send(&message(TOPIC_PENDING, &alert(), None, false, 1000.0), "https://box:8443", None).unwrap();
        let got = got.join().unwrap();
        assert!(got.contains("\"topic\":\"secret-topic\"") && got.contains("\"click\":\"https://box:8443\"") && got.contains("\"priority\":5"), "{got}");
    }

    #[test]
    fn a_refusal_is_reported_without_secrets() {
        let (address, _got) = server("403 Forbidden");
        let said = ntfy(address).send(&message(TOPIC_PENDING, &alert(), None, false, 1000.0), "", None).unwrap_err();
        assert!(said.starts_with("ntfy refuses") && !said.contains("secret-topic"), "{said}");
    }

    #[test]
    fn without_a_phone_nothing_is_sent() {
        assert!(!Phone::default().connected());
        assert!(Phone::default().send(&message(TOPIC_PENDING, &alert(), None, false, 1000.0), "", None).is_err());
    }

    #[test]
    fn the_summary_is_sent_only_when_it_is_wanted_together_with_the_place() {
        let mut a = alert();
        a["summary"] = json!("unauthorized presence: person in cold room, 2 earlier in 24 hours [event 1766400000.1-abc]");
        let text = |a: &Value, details, wanted| message(TOPIC_PENDING, a, details, wanted, 1000.0).text;
        let names = Names::new();
        assert!(text(&a, Some(&names), true).contains("6 seconds. unauthorized presence: person in cold room, 2 earlier in 24 hours. Please decide"));
        for (details, wanted) in [(None, true), (None, false), (Some(&names), false)] {
            assert!(!text(&a, details, wanted).contains("earlier"), "{details:?} {wanted}");
        }
        assert!(!text(&a, Some(&names), true).contains("abc"));
        // An alert that the gate refuses is sent without any content.
        a["raw_payload"] = json!({"after": {}});
        assert_eq!(text(&a, Some(&names), true), "Please decide in Arivien.");
    }

    #[test]
    fn a_missing_or_endless_summary_does_no_harm() {
        let names = Names::new();
        let with = |s: Value| {
            let mut a = alert();
            a["summary"] = s;
            message(TOPIC_PENDING, &a, Some(&names), true, 1000.0).text
        };
        for odd in [Value::Null, json!(""), json!(7), json!("[event 1]")] {
            assert_eq!(with(odd), "cold room, camera ward 3, 6 seconds. Please decide in Arivien.");
        }
        assert!(with(json!("\u{e4}".repeat(5000))).chars().count() < 340);
        assert!(with(json!("an open [ bracket ]] stays harmless")).contains("harmless"));
    }
}
