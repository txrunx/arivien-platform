//! arivien-redactor: the only service that takes pictures from Frigate. It blurs them, keeps
//! the blurred one, and lets a local model describe that one. The clear picture is never
//! stored and never leaves this process.
//!
//! POST /scene {"event_id"}   a blurred picture is ready, and what a model says about it
//! GET  /picture/<event_id>   the blurred picture

use base64::Engine;
use event_store::{env, env_num, llm::Llm, now, telemetry, web};
use redactor::{caption, good_id, redact_jpeg, thing};
use serde_json::{json, Value};
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tiny_http::{Header, Response, Server};

const SERVICE: &str = "arivien-redactor";
const WAIT: Duration = Duration::from_secs(4);
const LARGEST_FILE: u64 = 8 << 20;

struct Redactor {
    frigate: String,
    dir: PathBuf,
    model: Option<Llm>,
    prompt: String,
    patience: Duration,
    /// Checked every ten seconds, so that an event never waits for a Frigate that is not there.
    frigate_answers: AtomicBool,
}

impl Redactor {
    fn jpeg(&self, id: &str) -> Result<Vec<u8>, String> {
        let address = format!("{}/api/events/{id}/snapshot.jpg", self.frigate);
        let reply = ureq::get(&address).timeout(WAIT).call().map_err(|e| match e {
            ureq::Error::Status(404, _) => "Frigate has no picture of this event".to_string(),
            ureq::Error::Status(code, _) => format!("Frigate answered {code}"),
            ureq::Error::Transport(t) => format!("Frigate does not answer: {}", t.kind()),
        })?;
        let mut out = vec![];
        reply.into_reader().take(LARGEST_FILE).read_to_end(&mut out).map_err(|e| e.to_string())?;
        Ok(out)
    }

    /// The blurred picture. It is made once and then kept.
    fn picture(&self, id: &str) -> Result<Vec<u8>, String> {
        if !good_id(id) {
            return Err("this is no event id".into());
        }
        let file = self.dir.join(format!("{id}.jpg"));
        if let Ok(there) = std::fs::read(&file) {
            return Ok(there);
        }
        if !self.frigate_answers.load(Relaxed) {
            return Err("Frigate does not answer".into());
        }
        let clear = self.jpeg(id)?;
        // Without the box, or when Frigate does not tell it, everything gets the strong blur.
        let about = web::get(&format!("{}/api/events/{id}", self.frigate), WAIT).ok();
        let blurred = redact_jpeg(&clear, about.as_ref().and_then(thing).as_ref())?;
        let part = self.dir.join(format!("{id}.part"));
        std::fs::write(&part, &blurred).and_then(|()| std::fs::rename(&part, &file)).map_err(|e| e.to_string())?;
        telemetry::add("arivien_pictures_total", "result", "blurred", 1.0);
        Ok(blurred)
    }

    fn scene(&self, body: &str) -> (u16, Value) {
        let started = now();
        let asked: Value = serde_json::from_str(body).unwrap_or_default();
        let id = asked["event_id"].as_str().unwrap_or_default();
        let picture = match self.picture(id) {
            Ok(p) => p,
            Err(error) => {
                telemetry::add("arivien_pictures_total", "result", "none", 1.0);
                return (404, json!({ "error": error }));
            }
        };
        let said = self.model.as_ref().map(|m| {
            let data = format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(&picture));
            let messages = json!([{"role": "user", "content": [{"type": "image_url", "image_url": {"url": data}}, {"type": "text", "text": self.prompt}]}]);
            let asked = Instant::now();
            let said = m.chat(messages, None, 80, asked + self.patience);
            telemetry::observe("vlm_latency_ms", asked.elapsed().as_secs_f64() * 1000.0);
            said
        });
        let (words, tokens) = match &said {
            Some(Ok(s)) => (caption(&s.text), s.tokens),
            Some(Err(error)) => {
                telemetry::log(SERVICE, "error", "not described", json!({"event": id, "error": error}));
                (None, 0)
            }
            None => (None, 0),
        };
        if let Some(trace) = asked["trace_id"].as_str().filter(|t| t.len() == 32) {
            telemetry::span(SERVICE, "scene", trace, started, &[("event_id", id.into()), ("described", words.is_some().to_string())]);
        }
        let model = self.model.as_ref().filter(|_| words.is_some()).map(|m| m.model());
        (200, json!({"picture": id, "blurred": true, "caption": words, "model": model, "tokens": tokens}))
    }

    /// Pictures older than `days` go, so that this does not become a second archive.
    fn tidy(&self, days: f64) {
        let old = |f: &std::fs::DirEntry| {
            f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs_f64() > days * 86400.0)
        };
        for f in std::fs::read_dir(&self.dir).into_iter().flatten().flatten().filter(old) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

fn main() {
    let address = env("REDACTOR_ADDR", "0.0.0.0:8080");
    web::health_command(&address);
    let prompts = env("PROMPTS_DIR", "/policies/prompts");
    let r = Redactor {
        frigate: web::url("FRIGATE_URL", "http://frigate:5000"),
        dir: env("PICTURES_DIR", "/pictures").into(),
        model: Llm::from_env("VISION"),
        prompt: std::fs::read_to_string(format!("{prompts}/scene.txt")).unwrap_or_else(|e| panic!("{prompts}/scene.txt: {e}")),
        patience: Duration::from_secs_f64(env_num("VISION_SECONDS", 12.0)),
        frigate_answers: AtomicBool::new(false),
    };
    let keep = env_num("PICTURES_KEEP_DAYS", 7.0);
    telemetry::log(SERVICE, "info", "starting", json!({"model": r.model.as_ref().map(|m| m.model())}));
    telemetry::zero("arivien_pictures_total", "result", &["blurred", "none"]);
    telemetry::serve_metrics();
    let server = Server::http(&address).unwrap_or_else(|e| panic!("{address}: {e}"));
    std::thread::scope(|s| {
        s.spawn(|| loop {
            r.tidy(keep);
            std::thread::sleep(Duration::from_secs(3600));
        });
        s.spawn(|| loop {
            r.frigate_answers.store(ureq::get(&format!("{}/api/version", r.frigate)).timeout(WAIT).call().is_ok(), Relaxed);
            std::thread::sleep(Duration::from_secs(10));
        });
        for _ in 0..2 {
            s.spawn(|| {
                for mut request in server.incoming_requests() {
                    let mut body = String::new();
                    let _ = request.as_reader().take(4096).read_to_string(&mut body);
                    let (method, path) = (request.method().to_string(), request.url().split('?').next().unwrap_or("/").to_string());
                    let header = |name: &str, value: &str| Header::from_bytes(name, value).expect("fixed header");
                    if let ("GET", Some(id)) = (method.as_str(), path.strip_prefix("/picture/")) {
                        if let Ok(jpeg) = r.picture(id) {
                            let _ = request.respond(Response::from_data(jpeg).with_header(header("Content-Type", "image/jpeg")));
                            continue;
                        }
                    }
                    let (status, answer) = match (method.as_str(), path.as_str()) {
                        ("GET", "/health") => {
                            (200, json!({"ok": true, "frigate": r.frigate_answers.load(Relaxed), "model": r.model.as_ref().map(|m| m.model())}))
                        }
                        ("POST", "/scene") => r.scene(&body),
                        _ => (404, json!({"error": "not found"})),
                    };
                    let _ = request
                        .respond(Response::from_string(answer.to_string()).with_status_code(status).with_header(header("Content-Type", "application/json")));
                }
            });
        }
    });
}
