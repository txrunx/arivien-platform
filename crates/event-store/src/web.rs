//! A small JSON server for services inside arivien-core, and its healthcheck.

use crate::env;
use serde_json::{json, Value};
use std::io::Read;
use std::time::Duration;
use tiny_http::{Header, Response, Server};

const LONGEST_BODY: u64 = 256 * 1024;

/// Every thread gets a handler of its own, so a handler may hold a database connection.
/// `handler(method, path, body)` returns the status and the answer.
pub fn serve<H: FnMut(&str, &str, &str) -> (u16, Value)>(address: &str, threads: usize, make: impl Fn() -> H + Sync) {
    let server = Server::http(address).unwrap_or_else(|e| panic!("{address}: {e}"));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let mut handler = make();
                for mut request in server.incoming_requests() {
                    let mut body = String::new();
                    let readable = request.as_reader().take(LONGEST_BODY + 1).read_to_string(&mut body).is_ok() && body.len() as u64 <= LONGEST_BODY;
                    let path = request.url().split('?').next().unwrap_or("/").to_string();
                    let (status, answer) = if readable { handler(request.method().as_str(), &path, &body) } else { (413, json!({"error": "too long"})) };
                    let kind = Header::from_bytes("Content-Type", "application/json").expect("fixed header");
                    let _ = request.respond(Response::from_string(answer.to_string()).with_status_code(status).with_header(kind));
                }
            });
        }
    });
}

/// `service --health`: asks the running service in the same container, then exits.
pub fn health_command(address: &str) {
    if std::env::args().nth(1).as_deref() != Some("--health") {
        return;
    }
    let url = format!("http://127.0.0.1:{}/health", address.rsplit(':').next().unwrap_or("8080"));
    match get(&url, Duration::from_secs(4)) {
        Ok(v) => println!("{v}"),
        Err(e) => {
            println!("{e}");
            std::process::exit(1)
        }
    }
    std::process::exit(0)
}

pub fn get(url: &str, wait: Duration) -> Result<Value, String> {
    read(ureq::get(url).timeout(wait).call())
}

pub fn post(url: &str, body: &Value, wait: Duration) -> Result<Value, String> {
    read(ureq::post(url).timeout(wait).set("Content-Type", "application/json").send_string(&body.to_string()))
}

fn read(reply: Result<ureq::Response, ureq::Error>) -> Result<Value, String> {
    let reply = reply.map_err(|e| match e {
        ureq::Error::Status(code, r) => format!("status {code}: {}", r.into_string().unwrap_or_default().chars().take(200).collect::<String>()),
        ureq::Error::Transport(t) => t.kind().to_string(),
    })?;
    serde_json::from_str(&reply.into_string().map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// Address of a neighbour service, for example VALIDATOR_URL.
pub fn url(name: &str, default: &str) -> String {
    env(name, default).trim_end_matches('/').to_string()
}
