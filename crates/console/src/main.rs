//! arivien-console: the approval screen, and reminders for alerts nobody answered.

use console::{audit, handle, Keys, Reply, Request};
use event_store::{bus::Bus, env, env_num, now, telemetry, web, Store, TOPIC_PHONE, TOPIC_REMINDER};
use serde_json::{json, Value};
use std::io::Read;
use std::time::Duration;
use tiny_http::{Header, Response, Server};

const SERVICE: &str = "arivien-console";
const REMIND_NO_LONGER_AFTER_S: f64 = 24.0 * 3600.0;

fn key(name: &str, default: &str) -> String {
    let file = env(name, default);
    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{file}: {e}"));
    assert!(text.trim().len() >= 32, "{file} is too short for a key");
    text.trim().into()
}

fn main() {
    let store = Store::open(env("DB_PATH", "/data/arivien.db")).expect("event store");
    let keys = Keys { proxy: key("PROXY_KEY_FILE", "/run/secrets/console_proxy_key"), approval: key("APPROVAL_KEY_FILE", "/run/secrets/approval_key") };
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
    telemetry::serve_metrics();
    let server = Server::http(env("CONSOLE_ADDR", "0.0.0.0:8080")).expect("CONSOLE_ADDR");
    let bus = Bus::connect(SERVICE, &[TOPIC_PHONE]);
    let mut phone = Value::Null;
    let mut next_check = 0.0;
    loop {
        if let Ok(Some(request)) = server.recv_timeout(Duration::from_secs(1)) {
            while let Some(m) = bus.next(Duration::ZERO) {
                phone = serde_json::from_slice(&m.payload).unwrap_or_default();
                bus.done(&m);
            }
            answer(request, &store, &keys, &phone);
        }
        if remind_after > 0.0 && now() >= next_check {
            next_check = now() + 5.0;
            let due = store.due_reminders(now() - REMIND_NO_LONGER_AFTER_S, now() - remind_after).unwrap_or_default();
            for (alert_id, alert) in due {
                if bus.send(TOPIC_REMINDER, &alert) {
                    let _ = store.save_reminder(&alert_id);
                    telemetry::add("arivien_reminders_total", "service", SERVICE, 1.0);
                }
            }
        }
    }
}

fn answer(mut request: tiny_http::Request, store: &Store, keys: &Keys, phone: &Value) {
    let mut body = String::new();
    let readable = request.as_reader().take(10_000).read_to_string(&mut body).is_ok();
    let header = |name: &'static str| request.headers().iter().find(|h| h.field.equiv(name)).map_or("", |h| h.value.as_str()).to_string();
    let (proxy_key, person) = (header("X-Arivien-Proxy"), header("X-Arivien-User"));
    let (method, url) = (request.method().to_string(), request.url().to_string());
    let reply = handle(
        &Request {
            method: &method,
            path: url.split('?').next().unwrap_or("/"),
            proxy_key: &proxy_key,
            person: &person,
            from_page: header("X-Arivien-Action") == "1" && readable,
            body: &body,
        },
        store, keys, phone, &|q| web::post(&format!("{}/query", web::url("RAG_URL", "http://arivien-rag:8080")), &json!({ "text": q }), Duration::from_secs(5)),
    );
    let (status, kind, text) = match reply {
        Reply::Page(html) => (200, "text/html; charset=utf-8", html.to_string()),
        Reply::Json(status, v) => (status, "application/json", v.to_string()),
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
        ("Content-Security-Policy", "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; img-src data:; frame-ancestors 'none'; base-uri 'none'"),
    ] {
        response.add_header(Header::from_bytes(name, value).expect("fixed header"));
    }
    let _ = request.respond(response);
}
