//! Answers to alerts. Caddy checks the login and says who it is; the console only
//! believes Caddy, because both know the proxy key. So a broken service or the agent
//! inside the same network cannot approve its own alerts.

use event_store::{now, title, AlertList, Store};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;

const PAGE: &str = include_str!("page.html");
const LONGEST_NOTE: usize = 500;
const LONGEST_QUESTION: usize = 300;

pub struct Keys {
    pub proxy: String,
    pub approval: String,
}

#[derive(Default)]
pub struct Request<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub proxy_key: &'a str,
    pub person: &'a str,
    /// The page sends X-Arivien-Action. Another website cannot.
    pub from_page: bool,
    pub body: &'a str,
}

#[derive(Debug, PartialEq)]
pub enum Reply {
    Page(&'static str),
    Json(u16, Value),
}

fn error(status: u16, text: &str) -> Reply {
    Reply::Json(status, json!({ "error": text }))
}

/// Sends a question to arivien-rag and returns its answer.
pub type Ask<'a> = dyn Fn(&str) -> Result<Value, String> + 'a;

pub fn handle(r: &Request, store: &Store, keys: &Keys, phone: &Value, ask: &Ask) -> Reply {
    // Comparing signatures takes the same time however much of the key is right.
    let through_caddy = verify(&keys.proxy, "proxy", &sign(r.proxy_key, "proxy"));
    if !through_caddy || r.person.is_empty() {
        return error(401, "Sign in first.");
    }
    let done = |result: Result<Reply, String>| result.unwrap_or_else(|e| error(500, &format!("The database does not answer: {e}")));
    match (r.method, r.path) {
        ("GET", "/") => Reply::Page(PAGE),
        ("GET", "/api/waiting") => done(list(store, AlertList::Waiting, r.person, phone)),
        ("GET", "/api/decided") => done(list(store, AlertList::Decided, r.person, phone)),
        ("GET", "/api/information") => done(list(store, AlertList::Information, r.person, phone)),
        ("POST", "/api/decide") if r.from_page => done(decide(r, store, keys)),
        ("POST", "/api/ask") if r.from_page => question(r, ask),
        ("POST", "/api/trace") if r.from_page => done(trace(r, store)),
        ("POST", _) => error(403, "Use the page."),
        _ => error(404, "Not found."),
    }
}

fn question(r: &Request, ask: &Ask) -> Reply {
    let body: Value = serde_json::from_str(r.body).unwrap_or_default();
    let text = body["question"].as_str().unwrap_or_default().trim();
    if text.is_empty() || text.chars().count() > LONGEST_QUESTION {
        return error(400, "Please ask in 1 to 300 letters.");
    }
    ask(text).map_or_else(|_| error(502, "The question service does not answer."), |v| Reply::Json(200, v))
}

/// How one event was understood, checked and handled.
fn trace(r: &Request, store: &Store) -> Result<Reply, String> {
    let body: Value = serde_json::from_str(r.body).unwrap_or_default();
    let found = store.trace(body["event"].as_str().unwrap_or_default()).map_err(|e| e.to_string())?;
    Ok(if found.is_empty() { error(404, "This event is not stored.") } else { Reply::Json(200, json!({ "trace": found })) })
}

fn list(store: &Store, which: AlertList, person: &str, phone: &Value) -> Result<Reply, String> {
    let rows = store.alerts(which, 100).map_err(|e| e.to_string())?;
    let alerts: Vec<_> = rows
        .into_iter()
        .map(|(alert, answer)| json!({"title": title(alert["event_type"].as_str().unwrap_or_default()), "alert": alert, "answer": answer}))
        .collect();
    let (held, held_reason) = store.held_since(now() - 86400.0).map_err(|e| e.to_string())?;
    let waiting = store.waiting_count().map_err(|e| e.to_string())?;
    Ok(Reply::Json(200, json!({"alerts": alerts, "waiting": waiting, "person": person, "phone": phone, "held": held, "held_reason": held_reason})))
}

fn decide(r: &Request, store: &Store, keys: &Keys) -> Result<Reply, String> {
    let Ok(body) = serde_json::from_str::<Value>(r.body) else { return Ok(error(400, "Not readable.")) };
    let (key, verdict) = (body["alert_id"].as_str().unwrap_or_default(), body["verdict"].as_str().unwrap_or_default());
    let note = body["note"].as_str().unwrap_or_default().trim();
    if !["approved", "rejected"].contains(&verdict) {
        return Ok(error(400, "The answer must be approved or rejected."));
    }
    if note.chars().count() > LONGEST_NOTE {
        return Ok(error(400, "The note is too long."));
    }
    let Some(alert) = store.pending_alert(key).map_err(|e| e.to_string())? else { return Ok(error(404, "This alert does not wait for an answer.")) };
    let decided_at = now();
    let payload = json!({
        "alert_id": key, "trace_id": alert["trace_id"], "verdict": verdict, "person": r.person, "note": note, "decided_at": decided_at,
        "actions": alert["actions_awaiting_approval"], "policy_version": alert["policy_version"],
    });
    let text = payload.to_string();
    let first = store.save_approval(key, r.person, verdict, decided_at, &text, &sign(&keys.approval, &text)).map_err(|e| e.to_string())?;
    Ok(if first { Reply::Json(200, payload) } else { error(409, "Somebody has answered already.") })
}

fn mac(key: &str, text: &str) -> Hmac<Sha256> {
    let mut m = Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("any length works");
    m.update(text.as_bytes());
    m
}

fn sign(key: &str, text: &str) -> String {
    mac(key, text).finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

fn verify(key: &str, text: &str, signature: &str) -> bool {
    let bytes: Option<Vec<u8>> = (0..signature.len()).step_by(2).map(|i| signature.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect();
    bytes.is_some_and(|b| mac(key, text).verify_slice(&b).is_ok())
}

/// Answers that were changed in the database after they were given.
pub fn audit(store: &Store, keys: &Keys) -> Result<(usize, Vec<String>), String> {
    let all = store.approvals().map_err(|e| e.to_string())?;
    let bad = all.iter().filter(|[key, person, verdict, payload, signature]| {
        let p: Value = serde_json::from_str(payload).unwrap_or_default();
        let same = p["alert_id"] == **key && p["person"] == **person && p["verdict"] == **verdict;
        !same || !verify(&keys.approval, payload, signature)
    });
    Ok((all.len(), bad.map(|a| a[0].clone()).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use event_store::{EventStatus, EventType, Lifecycle, NormalizedEvent, TOPIC_NOTIFY, TOPIC_PENDING};

    struct Site {
        store: Store,
        keys: Keys,
        _dir: tempfile::TempDir,
    }

    fn site() -> Site {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("a.db")).unwrap();
        for (id, topic) in [("1", TOPIC_PENDING), ("2", TOPIC_NOTIFY)] {
            let e = NormalizedEvent {
                event_id: id.into(), trace_id: format!("t{id}"), event_type: EventType::UnauthorizedPresence, status: EventStatus::Emitted,
                lifecycle: Lifecycle::End, camera: "dock".into(), zone: None, label: "person".into(), score: None, started_at: 0.0,
                duration_s: 6.0, semantics_version: String::new(), redacted_snapshot_ref: None, raw_payload: None,
            };
            let alert = json!({"alert_id": e.key(), "trace_id": e.trace_id, "event_type": "unauthorized_presence", "actions_awaiting_approval": []});
            store.save_alert(&e, topic, &alert).unwrap();
        }
        Site { store, keys: Keys { proxy: "p".into(), approval: "a".into() }, _dir: dir }
    }

    const ID: &str = "1:unauthorized_presence";

    impl Site {
        fn ask(&self, r: Request) -> (u16, Value) {
            match handle(&r, &self.store, &self.keys, &Value::Null, &|q| if q == "down" { Err("no".into()) } else { Ok(json!({"answer": q})) }) {
                Reply::Json(status, v) => (status, v),
                Reply::Page(_) => (200, Value::Null),
            }
        }
        fn get(&self, path: &str) -> Value {
            self.ask(Request { method: "GET", path, proxy_key: "p", person: "asha", ..Default::default() }).1
        }
        fn answer(&self, id: &str, verdict: &str) -> u16 {
            let body = json!({"alert_id": id, "verdict": verdict, "note": "guard checked"}).to_string();
            self.ask(Request { method: "POST", path: "/api/decide", proxy_key: "p", person: "asha", from_page: true, body: &body }).0
        }
    }

    #[test]
    fn an_answer_moves_the_alert_to_decided() {
        let s = site();
        assert_eq!(s.get("/api/waiting")["alerts"].as_array().unwrap().len(), 1);
        assert_eq!(s.answer(ID, "approved"), 200);
        assert_eq!(s.get("/api/waiting")["waiting"], 0);
        assert_eq!(s.get("/api/decided")["alerts"][0]["answer"]["person"], "asha");
    }

    #[test]
    fn the_first_answer_counts() {
        let s = site();
        s.answer(ID, "rejected");
        assert_eq!(s.answer(ID, "approved"), 409);
        assert_eq!(s.get("/api/decided")["alerts"][0]["answer"]["verdict"], "rejected");
    }

    #[test]
    fn nobody_answers_without_going_through_the_login() {
        let s = site();
        let body = json!({"alert_id": ID, "verdict": "approved"}).to_string();
        let good = || Request { method: "POST", path: "/api/decide", proxy_key: "p", person: "asha", from_page: true, body: &body };
        assert_eq!(s.ask(Request { proxy_key: "", ..good() }).0, 401);
        assert_eq!(s.ask(Request { proxy_key: "wrong", ..good() }).0, 401);
        assert_eq!(s.ask(Request { person: "", ..good() }).0, 401);
        assert_eq!(s.ask(Request { from_page: false, ..good() }).0, 403);
        assert_eq!(s.get("/api/waiting")["waiting"], 1);
    }

    #[test]
    fn only_waiting_alerts_and_known_answers_are_accepted() {
        let s = site();
        assert_eq!(s.answer("2:unauthorized_presence", "approved"), 404);
        assert_eq!(s.answer("nothing", "approved"), 404);
        assert_eq!(s.answer(ID, "maybe"), 400);
    }

    #[test]
    fn a_changed_answer_is_found() {
        let s = site();
        s.answer(ID, "approved");
        assert_eq!(audit(&s.store, &s.keys).unwrap(), (1, vec![]));
        assert_eq!(audit(&s.store, &Keys { proxy: "p".into(), approval: "other".into() }).unwrap().1, [ID]);
    }

    #[test]
    fn a_question_goes_to_the_question_service() {
        let s = site();
        let ask = |text: &str, from_page| {
            let body = json!({ "question": text }).to_string();
            s.ask(Request { method: "POST", path: "/api/ask", proxy_key: "p", person: "asha", from_page, body: &body })
        };
        assert_eq!(ask("trucks today", true), (200, json!({"answer": "trucks today"})));
        assert_eq!([ask("", true).0, ask("down", true).0, ask("trucks", false).0], [400, 502, 403]);
    }

    #[test]
    fn the_trace_of_an_unknown_event_is_not_found() {
        let body = json!({"event": "x"}).to_string();
        assert_eq!(site().ask(Request { method: "POST", path: "/api/trace", proxy_key: "p", person: "asha", from_page: true, body: &body }).0, 404);
    }

    #[test]
    fn a_reminder_is_due_once() {
        let s = site();
        let due = || s.store.due_reminders(0.0, now() + 1.0).unwrap().len();
        assert_eq!(due(), 1);
        s.store.save_reminder(ID).unwrap();
        assert_eq!(due(), 0);
    }
}
