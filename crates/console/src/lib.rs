//! Answers to alerts. Caddy checks the login and says who it is; the console only
//! believes Caddy, because both know the proxy key. So a broken service or the agent
//! inside the same network cannot approve its own alerts.

use event_store::gates::ShaclReport;
use event_store::{now, title, AlertList, NormalizedEvent, Store};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;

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
    /// admin, guard or viewer. Caddy says it, from the login.
    pub role: &'a str,
    pub query: &'a str,
    /// The page sends X-Arivien-Action. Another website cannot.
    pub from_page: bool,
    pub body: &'a str,
}

#[derive(Debug, PartialEq)]
pub enum Reply {
    /// (content type, text)
    File(&'static str, &'static str),
    /// For the spreadsheet of a customer
    Csv(String),
    Json(u16, Value),
}

fn error(status: u16, text: &str) -> Reply {
    Reply::Json(status, json!({ "error": text }))
}

/// Sends a question to arivien-rag and returns its answer.
pub type Ask<'a> = dyn Fn(&str) -> Result<Value, String> + 'a;

/// May this tool run for this event, now that a person approved it? Shapes and OPA answer.
pub type Allowed<'a> = dyn Fn(&NormalizedEvent, &str) -> Result<(), String> + 'a;

/// The fixed rules look at an event again before a ticket is opened. An alert can wait for days,
/// and its area may be another one by then, or gone. What the rules said about the area when it
/// happened counts, every other objection still stops the ticket.
pub fn shapes_agree(today: &ShaclReport, event: &NormalizedEvent, store: &Store) -> Result<(), String> {
    if today.conforms {
        return Ok(());
    }
    if today.only_the_area_changed() {
        if let Some(rules) = store.accepted_by(&event.key()).map_err(|e| e.to_string())? {
            let what = json!({"event": event.key(), "area": event.zone, "rules_then": rules});
            event_store::telemetry::log("arivien-console", "info", "the area has changed since this alert", what);
            return Ok(());
        }
    }
    Err(today.messages.join(", "))
}

const TICKET: &str = "create_ticket";
/// An old yes must not start something today.
const APPROVAL_LASTS_S: f64 = 86_400.0;

pub struct Neighbours<'a> {
    pub ask: &'a Ask<'a>,
    pub allowed: &'a Allowed<'a>,
}

pub fn handle(r: &Request, store: &Store, keys: &Keys, phone: &Value, near: &Neighbours) -> Reply {
    // Comparing signatures takes the same time however much of the key is right.
    let through_caddy = verify(&keys.proxy, "proxy", &sign(r.proxy_key, "proxy"));
    if !through_caddy || r.person.is_empty() {
        return error(401, "Sign in first.");
    }
    let done = |result: Result<Reply, String>| result.unwrap_or_else(|e| error(500, &format!("The database does not answer: {e}")));
    let answers = r.from_page && ["admin", "guard"].contains(&r.role);
    let script = "text/javascript; charset=utf-8";
    match (r.method, r.path) {
        ("GET", "/") => Reply::File("text/html; charset=utf-8", include_str!("page.html")),
        ("GET", "/app.css") => Reply::File("text/css; charset=utf-8", include_str!("app.css")),
        ("GET", "/app.js") => Reply::File(script, include_str!("app.js")),
        ("GET", "/play.js") => Reply::File(script, include_str!("play.js")),
        ("GET", "/film.js") => Reply::File(script, include_str!("film.js")),
        ("GET", "/phone.js") => Reply::File(script, include_str!("phone.js")),
        ("GET", "/sw.js") => Reply::File(script, include_str!("sw.js")),
        ("GET", "/setup.js") => Reply::File(script, include_str!("setup.js")),
        ("GET", "/api/waiting") => done(list(store, AlertList::Waiting, r.person, phone)),
        ("GET", "/api/decided") => done(list(store, AlertList::Decided, r.person, phone)),
        ("GET", "/api/information") => done(list(store, AlertList::Information, r.person, phone)),
        ("POST", "/api/decide") if answers => done(decide(r, store, keys, near.allowed)),
        ("POST", "/api/ask") if r.from_page => question(r, near.ask),
        ("POST", "/api/ticket") if answers => done(ticket(r, store, keys, near.allowed)),
        ("POST", "/api/trace") if r.from_page => done(trace(r, store)),
        ("GET", "/api/report") => done(report(r.query, store)),
        ("GET", "/api/report.csv") => done(csv(r.query, store)),
        ("POST", _) if r.from_page => error(403, "You may look, but not answer. Ask an administrator."),
        ("POST", _) => error(403, "Use the page."),
        _ => error(404, "Not found."),
    }
}

/// from, to and step in seconds, out of ?from=1&to=2&step=3600
fn span(query: &str) -> Option<(f64, f64, f64)> {
    let get = |name: &str| query.split('&').find_map(|p| p.split_once('=').filter(|(k, _)| *k == name)).and_then(|(_, v)| v.parse::<f64>().ok());
    let (from, to, step) = (get("from")?, get("to")?, get("step").unwrap_or(3600.0));
    (from.is_finite() && to > from && to - from <= 400.0 * 86400.0 && step >= 3600.0 && (to - from) / step <= 800.0).then_some((from, to, step))
}

fn report(query: &str, store: &Store) -> Result<Reply, String> {
    let Some((from, to, step)) = span(query) else { return Ok(error(400, "This time is not possible.")) };
    store.report(from, to, step).map(|v| Reply::Json(200, v)).map_err(|e| e.to_string())
}

/// A spreadsheet program runs what looks like a formula, so such a text gets a mark in front.
fn cell(v: &Value) -> String {
    let text = v.as_str().map_or_else(|| if v.is_null() { String::new() } else { v.to_string() }, String::from);
    let safe = if v.is_string() && text.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{text}") } else { text };
    format!("\"{}\"", safe.replace('"', "\"\""))
}

fn csv(query: &str, store: &Store) -> Result<Reply, String> {
    let Some((from, to, _)) = span(query) else { return Ok(error(400, "This time is not possible.")) };
    let head = ["started_at_utc", "seconds", "event", "area", "camera", "seen", "score", "decision", "reason", "answer", "answered_by", "note"];
    let rows = store.event_rows(from, to).map_err(|e| e.to_string())?;
    let lines = rows.iter().map(|r| r.iter().map(cell).collect::<Vec<_>>().join(","));
    // The mark at the start tells Excel that the text is UTF-8.
    Ok(Reply::Csv(format!("\u{feff}{}\r\n{}\r\n", head.join(","), lines.collect::<Vec<_>>().join("\r\n"))))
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
        .map(|(alert, answer)| {
            let ticket = store.ticket(alert["alert_id"].as_str().unwrap_or_default()).ok().flatten();
            json!({"title": title(alert["event_type"].as_str().unwrap_or_default()), "alert": alert, "answer": answer, "ticket": ticket})
        })
        .collect();
    let (held, held_reason) = store.held_since(now() - 86400.0).map_err(|e| e.to_string())?;
    let waiting = store.waiting_count().map_err(|e| e.to_string())?;
    Ok(Reply::Json(200, json!({"alerts": alerts, "waiting": waiting, "person": person, "phone": phone, "held": held, "held_reason": held_reason})))
}

fn decide(r: &Request, store: &Store, keys: &Keys, allowed: &Allowed) -> Result<Reply, String> {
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
        "expires_at": decided_at + APPROVAL_LASTS_S,
        // The person disagrees with the system. Such answers show which rule needs work.
        "intervention": if verdict == "rejected" { json!({"overruled": alert["event_type"], "raised_because": alert["escalation_reasons"]}) } else { Value::Null },
    });
    let text = payload.to_string();
    let first = store.save_approval(key, r.person, verdict, decided_at, &text, &sign(&keys.approval, &text)).map_err(|e| e.to_string())?;
    if !first {
        return Ok(error(409, "Somebody has answered already."));
    }
    let mut reply = payload;
    if verdict == "approved" && has(&alert["actions_awaiting_approval"], TICKET) {
        // The answer counts in any case. A ticket that fails now can be opened again later.
        match open_ticket(store, keys, allowed, key) {
            Ok(id) => reply["ticket"] = json!(id),
            Err(why) => reply["ticket_error"] = json!(why),
        }
    }
    Ok(Reply::Json(200, reply))
}

fn has(list: &Value, what: &str) -> bool {
    list.as_array().is_some_and(|l| l.iter().any(|x| x == what))
}

/// Runs only on an answer that is signed, says yes, and was asked about a ticket.
fn open_ticket(store: &Store, keys: &Keys, allowed: &Allowed, key: &str) -> Result<i64, String> {
    let all = store.approvals().map_err(|e| e.to_string())?;
    let answer = all.iter().find(|a| a[0] == key).filter(|a| signed(a, keys)).ok_or("there is no valid answer")?;
    let said: Value = serde_json::from_str(&answer[3]).unwrap_or_default();
    if said["verdict"] != "approved" || !has(&said["actions"], TICKET) {
        return Err("nobody approved a ticket for this alert".into());
    }
    let until = said["expires_at"].as_f64().unwrap_or_else(|| said["decided_at"].as_f64().unwrap_or_default() + APPROVAL_LASTS_S);
    if now() > until {
        return Err("the approval is older than a day".into());
    }
    let event = store.event(key).map_err(|e| e.to_string())?.ok_or("the event is not stored")?;
    let result = allowed(&event, TICKET).and_then(|()| {
        let what = format!("{}: {}", title(&event.event_type.name()), event.zone.as_deref().unwrap_or(&event.camera).replace('_', " "));
        store.open_ticket(key, &answer[1], &what).map_err(|e| e.to_string())
    });
    let detail = json!({"tool": TICKET, "args": {}, "result": match &result { Ok(id) => json!({"Ok": {"ticket": id}}), Err(why) => json!({"Err": why}) }});
    store.add_tool_call(key, TICKET, if result.is_ok() { "ran" } else { "rejected" }, &detail).map_err(|e| e.to_string())?;
    result
}

/// {"alert_id", "do": "open" | "close"}
fn ticket(r: &Request, store: &Store, keys: &Keys, allowed: &Allowed) -> Result<Reply, String> {
    let body: Value = serde_json::from_str(r.body).unwrap_or_default();
    let key = body["alert_id"].as_str().unwrap_or_default();
    let there = store.ticket(key).map_err(|e| e.to_string())?;
    match (body["do"].as_str(), there) {
        (Some("open"), Some(t)) => Ok(Reply::Json(200, t)),
        (Some("open"), None) => match open_ticket(store, keys, allowed, key) {
            Ok(_) => Ok(Reply::Json(200, json!(store.ticket(key).map_err(|e| e.to_string())?))),
            Err(why) => Ok(error(409, &why)),
        },
        (Some("close"), Some(t)) => {
            store.close_ticket(t["id"].as_i64().unwrap_or_default(), r.person).map_err(|e| e.to_string())?;
            Ok(Reply::Json(200, json!(store.ticket(key).map_err(|e| e.to_string())?)))
        }
        _ => Ok(error(404, "There is no such ticket.")),
    }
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

fn signed([key, person, verdict, payload, signature]: &[String; 5], keys: &Keys) -> bool {
    let p: Value = serde_json::from_str(payload).unwrap_or_default();
    p["alert_id"] == **key && p["person"] == **person && p["verdict"] == **verdict && verify(&keys.approval, payload, signature)
}

/// Answers that were changed in the database after they were given.
pub fn audit(store: &Store, keys: &Keys) -> Result<(usize, Vec<String>), String> {
    let all = store.approvals().map_err(|e| e.to_string())?;
    let bad = all.iter().filter(|a| !signed(a, keys));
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
                event_id: id.into(),
                trace_id: format!("t{id}"),
                event_type: EventType::UnauthorizedPresence,
                status: EventStatus::Emitted,
                lifecycle: Lifecycle::End,
                camera: "dock".into(),
                zone: None,
                label: "person".into(),
                score: None,
                started_at: 0.0,
                duration_s: 6.0,
                semantics_version: String::new(),
                redacted_snapshot_ref: None,
                went_on: false,
                raw_payload: None,
            };
            let alert =
                json!({"alert_id": e.key(), "trace_id": e.trace_id, "event_type": "unauthorized_presence", "actions_awaiting_approval": ["create_ticket"]});
            store.save_event(&e).unwrap();
            store.save_alert(&e, topic, &alert).unwrap();
        }
        Site { store, keys: Keys { proxy: "p".into(), approval: "a".into() }, _dir: dir }
    }

    const ID: &str = "1:unauthorized_presence";

    impl Site {
        fn ask(&self, r: Request) -> (u16, Value) {
            self.ask_with(r, &|_, _| Ok(()))
        }
        fn ask_with(&self, r: Request, allowed: &Allowed) -> (u16, Value) {
            let near = Neighbours { ask: &|q| if q == "down" { Err("no".into()) } else { Ok(json!({"answer": q})) }, allowed };
            match handle(&r, &self.store, &self.keys, &Value::Null, &near) {
                Reply::Json(status, v) => (status, v),
                Reply::File(kind, text) => (200, json!([kind, text])),
                Reply::Csv(text) => (200, json!(text)),
            }
        }
        fn get(&self, path: &str) -> Value {
            self.ask(Request { method: "GET", path, proxy_key: "p", person: "asha", role: "guard", ..Default::default() }).1
        }
        fn answer(&self, id: &str, verdict: &str) -> u16 {
            let body = json!({"alert_id": id, "verdict": verdict, "note": "guard checked"}).to_string();
            self.ask(Request {
                method: "POST",
                path: "/api/decide",
                proxy_key: "p",
                person: "asha",
                role: "guard",
                from_page: true,
                body: &body,
                ..Default::default()
            })
            .0
        }
    }

    #[test]
    fn who_may_only_look_cannot_answer() {
        let s = site();
        let body = json!({"alert_id": ID, "verdict": "approved"}).to_string();
        let r =
            |role| Request { method: "POST", path: "/api/decide", proxy_key: "p", person: "ravi", role, from_page: true, body: &body, ..Default::default() };
        assert_eq!((s.ask(r("viewer")).0, s.ask(r("")).0, s.ask(r("guard")).0), (403, 403, 200));
    }

    #[test]
    fn the_report_counts_and_the_spreadsheet_runs_no_formula() {
        let s = site();
        let body = json!({"alert_id": ID, "verdict": "rejected", "note": "=HYPERLINK(1)"}).to_string();
        s.ask(Request {
            method: "POST",
            path: "/api/decide",
            proxy_key: "p",
            person: "asha",
            role: "guard",
            from_page: true,
            body: &body,
            ..Default::default()
        });
        let get = |path, query| s.ask(Request { method: "GET", path, query, proxy_key: "p", person: "asha", ..Default::default() });
        let (_, v) = get("/api/report", "from=0&to=7200&step=3600");
        assert_eq!(
            (&v["rows"][0]["count"], &v["rows"][0]["step"], &v["rows"][0]["event_type"]),
            (&json!(2), &json!(0), &json!("unauthorized_presence")),
            "{v}"
        );
        let text = get("/api/report.csv", "from=0&to=7200").1;
        assert!(text.as_str().unwrap().contains("\"'=HYPERLINK(1)\"") && text.as_str().unwrap().contains("1970-01-01 00:00:00"), "{text}");
        for bad in ["", "from=5&to=1", "from=0&to=x", "from=0&to=1e12"] {
            assert_eq!(get("/api/report", bad).0, 400, "{bad}");
        }
    }

    /// UI report of 30 December: "Person came in" does not show
    #[test]
    fn who_came_in_is_counted_whatever_the_area_is_for() {
        let s = site();
        let seen = |id: &str, kind: &str, zone: Value, status: &str| {
            let e = serde_json::from_value(json!({"event_id": id, "trace_id": "t", "event_type": kind, "status": status, "lifecycle": "end", "camera": "dock",
                "zone": zone, "label": "person", "score": 0.9, "started_at": 9000.0, "duration_s": 9.0, "semantics_version": "", "redacted_snapshot_ref": null}));
            s.store.save_event(&e.unwrap()).unwrap();
        };
        seen("a", "person_entered", json!("gate"), "emitted");
        seen("b", "unauthorized_presence", json!("vault"), "emitted");
        seen("c", "person_presence", json!("hall"), "emitted");
        seen("d", "person_presence", json!("hall"), "emitted"); // first came in, then stayed long
        seen("d", "loitering", json!("hall"), "emitted");
        seen("e", "person_presence", Value::Null, "emitted");
        seen("f", "person_entered", json!("gate"), "insufficient_evidence");
        let v = s
            .ask(Request { method: "GET", path: "/api/report", query: "from=7200&to=10800&step=3600", proxy_key: "p", person: "asha", ..Default::default() })
            .1;
        assert_eq!(v["came_in"]["people"], 4, "{v}");
        let rows: Vec<_> = v["rows"].as_array().unwrap().iter().map(|r| (r["area"].as_str(), r["event_type"].as_str().unwrap(), r["count"].as_i64())).collect();
        for row in [
            (Some("gate"), "person_entered", Some(1)),
            (Some("hall"), "person_entered", Some(1)),
            (Some("hall"), "loitering", Some(1)),
            (None, "person_presence", Some(1)),
        ] {
            assert!(rows.contains(&row), "{row:?} in {rows:?}");
        }
        let latest = v["latest"].as_array().unwrap();
        assert_eq!((latest.len(), latest.iter().filter(|x| x["counted"] == 0).count()), (6, 1), "the short one is listed too: {latest:?}");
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
    fn a_false_alarm_is_recorded_as_an_intervention() {
        let s = site();
        s.answer(ID, "rejected");
        assert_eq!(s.get("/api/decided")["alerts"][0]["answer"]["intervention"]["overruled"], "unauthorized_presence");
    }

    #[test]
    fn an_answer_fits_its_schema() {
        use event_store::schema::{load, problems};
        let s = site();
        s.answer(ID, "rejected");
        let payload: Value = serde_json::from_str(&s.store.approvals().unwrap()[0][3]).unwrap();
        assert_eq!(problems(&load("approval-artifact"), &payload), [""; 0]);
    }

    #[test]
    fn an_old_approval_opens_nothing() {
        let s = site();
        let old = json!({"alert_id": ID, "person": "asha", "verdict": "approved", "actions": ["create_ticket"], "decided_at": 0.0, "expires_at": 86_400.0});
        let text = old.to_string();
        s.store.save_approval(ID, "asha", "approved", 0.0, &text, &sign(&s.keys.approval, &text)).unwrap();
        assert_eq!(open_ticket(&s.store, &s.keys, &|_, _| Ok(()), ID), Err("the approval is older than a day".into()));
    }

    #[test]
    fn nobody_answers_without_going_through_the_login() {
        let s = site();
        let body = json!({"alert_id": ID, "verdict": "approved"}).to_string();
        let good = || Request {
            method: "POST",
            path: "/api/decide",
            proxy_key: "p",
            person: "asha",
            role: "guard",
            from_page: true,
            body: &body,
            ..Default::default()
        };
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
            s.ask(Request { method: "POST", path: "/api/ask", proxy_key: "p", person: "asha", role: "guard", from_page, body: &body, ..Default::default() })
        };
        assert_eq!(ask("trucks today", true), (200, json!({"answer": "trucks today"})));
        assert_eq!([ask("", true).0, ask("down", true).0, ask("trucks", false).0], [400, 502, 403]);
    }

    #[test]
    fn the_trace_of_an_unknown_event_is_not_found() {
        let body = json!({"event": "x"}).to_string();
        assert_eq!(
            site()
                .ask(Request {
                    method: "POST",
                    path: "/api/trace",
                    proxy_key: "p",
                    person: "asha",
                    role: "guard",
                    from_page: true,
                    body: &body,
                    ..Default::default()
                })
                .0,
            404
        );
    }

    fn post<'a>(path: &'a str, body: &'a str) -> Request<'a> {
        Request { method: "POST", path, proxy_key: "p", person: "asha", role: "guard", from_page: true, body, ..Default::default() }
    }

    #[test]
    fn an_approved_ticket_is_opened_and_can_be_closed() {
        let s = site();
        s.answer(ID, "approved");
        assert_eq!(s.get("/api/decided")["alerts"][0]["ticket"]["opened_by"], "asha");
        let body = json!({"alert_id": ID, "do": "close"}).to_string();
        assert_eq!(s.ask(post("/api/ticket", &body)).1["open"], false);
    }

    #[test]
    fn a_false_alarm_opens_no_ticket() {
        let s = site();
        s.answer(ID, "rejected");
        let body = json!({"alert_id": ID, "do": "open"}).to_string();
        assert_eq!(s.ask(post("/api/ticket", &body)).0, 409);
        assert_eq!(s.store.ticket(ID).unwrap(), None);
    }

    #[test]
    fn a_changed_answer_opens_no_ticket() {
        let s = site();
        s.answer(ID, "rejected");
        rusqlite::Connection::open(s._dir.path().join("a.db"))
            .unwrap()
            .execute("UPDATE approvals SET verdict='approved', payload=replace(payload,'rejected','approved')", [])
            .unwrap();
        let body = json!({"alert_id": ID, "do": "open"}).to_string();
        assert_eq!(s.ask(post("/api/ticket", &body)).0, 409);
    }

    #[test]
    fn a_ticket_waits_until_the_rules_answer() {
        let s = site();
        let body = json!({"alert_id": ID, "verdict": "approved", "note": ""}).to_string();
        let (status, reply) = s.ask_with(post("/api/decide", &body), &|_, _| Err("OPA is down".into()));
        assert_eq!((status, reply["ticket_error"].as_str()), (200, Some("OPA is down")));
        let again = json!({"alert_id": ID, "do": "open"}).to_string();
        assert_eq!(s.ask(post("/api/ticket", &again)).1["open"], true);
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
