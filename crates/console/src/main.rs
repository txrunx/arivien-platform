//! arivien-console: the approval screen, and reminders for alerts nobody answered.

use console::{audit, handle, Keys, Neighbours, Reply, Request};
use event_store::{
    bus::Bus,
    env, env_num,
    gates::{tool_ld, Gates},
    now, telemetry, web, Store, TOPIC_PHONE, TOPIC_REMINDER, TOPIC_WAITING,
};
use serde_json::{json, Value};
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tiny_http::{Header, Response, Server};

const SERVICE: &str = "arivien-console";
/// So many questions at the same time
const MOST_QUESTIONS: usize = 4;
const REMIND_NO_LONGER_AFTER_S: f64 = 24.0 * 3600.0;

fn key(name: &str, default: &str) -> String {
    let file = env(name, default);
    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{file}: {e}"));
    assert!(text.trim().len() >= 32, "{file} is too short for a key");
    text.trim().into()
}

fn main() {
    let store = Store::open(env("DB_PATH", "/data/arivien.db")).expect("event store");
    let keys =
        Arc::new(Keys { proxy: key("PROXY_KEY_FILE", "/run/secrets/console_proxy_key"), approval: key("APPROVAL_KEY_FILE", "/run/secrets/approval_key") });
    if std::env::args().nth(1).as_deref() == Some("--audit") {
        let (all, bad) = audit(&store, &keys).expect("approvals");
        println!("{all} answers, {} changed afterwards", bad.len());
        bad.iter().for_each(|k| println!("CHANGED {k}"));
        std::process::exit(i32::from(!bad.is_empty()));
    }
    if std::env::args().nth(1).as_deref() == Some("--trace") {
        let found = store.trace(&std::env::args().nth(2).expect("which event?")).expect("event store");
        println!("{}", serde_json::to_string_pretty(&found).expect("plain data"));
        std::process::exit(i32::from(found.is_empty()));
    }
    let remind_after = env_num("REMIND_AFTER_S", 300.0);
    telemetry::log(SERVICE, "info", "starting", json!({"remind_after_s": remind_after}));
    for metric in ["human_approval_timeout_total", "human_interventions_total"] {
        telemetry::count(metric, 0.0);
    }
    telemetry::zero("arivien_reminders_total", "service", &[SERVICE]);
    telemetry::serve_metrics();
    let gates = Gates::from_env();
    let server = Server::http(env("CONSOLE_ADDR", "0.0.0.0:8080")).expect("CONSOLE_ADDR");
    let bus = Bus::connect(SERVICE, &[TOPIC_PHONE]);
    let mut phone = Value::Null;
    let mut next_check = 0.0;
    let asking = Arc::new(AtomicUsize::new(0));
    let (mut told, mut next_word) = (None, 0.0);
    loop {
        if let Ok(Some(request)) = server.recv_timeout(Duration::from_secs(1)) {
            while let Some(m) = bus.next(Duration::ZERO) {
                phone = serde_json::from_slice(&m.payload).unwrap_or_default();
                phone["chats"] = Value::Null; // names of people, for administrators only
                bus.done(&m);
            }
            if request.url() == "/api/ask" && asking.load(Ordering::Relaxed) < MOST_QUESTIONS {
                // A language model needs seconds for a question. Nobody waits with an answer to an
                // alert for that.
                let (asking, keys) = (asking.clone(), keys.clone());
                asking.fetch_add(1, Ordering::Relaxed);
                std::thread::spawn(move || {
                    match Store::open(env("DB_PATH", "/data/arivien.db")) {
                        Ok(store) => answer(request, &store, &keys, &Value::Null, &Gates::from_env()),
                        Err(_) => drop(request.respond(Response::from_string("{}").with_status_code(503))),
                    }
                    asking.fetch_sub(1, Ordering::Relaxed);
                });
            } else if request.url() == "/api/ask" {
                let busy = json!({"error": "Many questions are asked right now. Please try again in a moment."});
                let _ = request.respond(Response::from_string(busy.to_string()).with_status_code(503));
            } else {
                answer(request, &store, &keys, &phone, &gates);
            }
        }
        if now() < next_check {
            continue;
        }
        next_check = now() + 5.0;
        if let Ok(waiting) = store.waiting_count() {
            telemetry::set("human_approval_pending", waiting.into());
            if told != Some(waiting) || now() > next_word {
                let _ = bus.send(TOPIC_WAITING, &json!({ "waiting": waiting }));
                (told, next_word) = (Some(waiting), now() + 60.0);
            }
        }
        if remind_after > 0.0 {
            let due = store.due_reminders(now() - REMIND_NO_LONGER_AFTER_S, now() - remind_after).unwrap_or_default();
            for (alert_id, alert) in due {
                if bus.send(TOPIC_REMINDER, &alert) {
                    let _ = store.save_reminder(&alert_id);
                    telemetry::add("arivien_reminders_total", "service", SERVICE, 1.0);
                    telemetry::count("human_approval_timeout_total", 1.0);
                }
            }
        }
    }
}

fn answer(mut request: tiny_http::Request, store: &Store, keys: &Keys, phone: &Value, gates: &Gates) {
    let mut body = String::new();
    let readable = request.as_reader().take(10_000).read_to_string(&mut body).is_ok();
    let header = |name: &'static str| request.headers().iter().find(|h| h.field.equiv(name)).map_or("", |h| h.value.as_str()).to_string();
    let (proxy_key, person, role) = (header("X-Arivien-Proxy"), header("X-Arivien-User"), header("X-Arivien-Role"));
    let (method, url) = (request.method().to_string(), request.url().to_string());
    // The approval is the id of the alert that the person answered. Both gates look again.
    let allowed = |event: &event_store::NormalizedEvent, tool: &str| {
        let shapes = gates.validate(&tool_ld(event, 0, tool, Some(&event.key())))?;
        if !shapes.conforms {
            return Err(shapes.messages.join(", "));
        }
        match gates.opa("tools/verdict", &json!({ "tool": tool }))?.as_str() {
            Some("needs_approval" | "allow") => Ok(()),
            _ => Err("the policy forbids this".into()),
        }
    };
    let wait = Duration::from_secs_f64(env_num("ASK_SECONDS", 5.0).clamp(1.0, 180.0));
    let ask = |q: &str| web::post(&format!("{}/query", web::url("RAG_URL", "http://arivien-rag:8080")), &json!({ "text": q, "write": true }), wait);
    let reply = handle(
        &Request {
            method: &method,
            path: url.split('?').next().unwrap_or("/"),
            proxy_key: &proxy_key,
            person: &person,
            role: &role,
            query: url.split_once('?').map_or("", |u| u.1),
            from_page: header("X-Arivien-Action") == "1" && readable,
            body: &body,
        },
        store,
        keys,
        phone,
        &Neighbours { ask: &ask, allowed: &allowed },
    );
    let (status, kind, text) = match reply {
        Reply::File(kind, text) => (200, kind, text.to_string()),
        Reply::Csv(text) => (200, "text/csv; charset=utf-8", text),
        Reply::Json(status, v) => {
            telemetry::count("human_interventions_total", f64::from(u8::from(v["intervention"].is_object())));
            (status, "application/json", v.to_string())
        }
    };
    if url == "/api/decide" {
        telemetry::add("arivien_answers_total", "status", &status.to_string(), 1.0);
        telemetry::log(SERVICE, "info", "answer", json!({"person": person, "status": status}));
    }
    let mut response = Response::from_string(text).with_status_code(status);
    for (name, value) in [
        ("Content-Type", kind),
        ("Cache-Control", "no-store"),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
        ("Content-Security-Policy", "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; media-src 'self' blob:; manifest-src 'self'; worker-src 'self'; frame-ancestors 'none'; base-uri 'none'"),
    ] {
        response.add_header(Header::from_bytes(name, value).expect("fixed header"));
    }
    let _ = request.respond(response);
}
