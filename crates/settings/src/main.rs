//! arivien-settings: login, users and settings. `--finder` starts the part that looks for
//! cameras in the network of the customer; it runs alone and holds no secret.

use event_store::{bus::Bus, env, now, telemetry, web, TOPIC_HOME, TOPIC_PHONE, TOPIC_TEST};
use serde_json::{json, Value};
use settings::{auth, find, App, Places, Recorder, Reply, Request, Saved};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tiny_http::{Header, Response, Server};

const SERVICE: &str = "arivien-settings";
const LARGEST_BODY: u64 = 1 << 20;
const THREADS: usize = 8;
/// The parts whose health the page shows, with the names people read there.
const PARTS: [(&str, &str); 10] = [
    ("arivien-normalizer", "Camera events"),
    ("arivien-semantic-validator", "Rule check"),
    ("arivien-guardrails", "Decisions"),
    ("arivien-harness", "Assistant"),
    ("arivien-redactor", "Blurred pictures"),
    ("arivien-rag", "Questions"),
    ("arivien-rag-indexer", "Search index"),
    ("arivien-console", "Alerts and reports"),
    ("arivien-notifier", "Phone messages"),
    ("arivien-home", "Home Assistant"),
];

struct Frigate(String);

impl Frigate {
    fn get(&self, path: &str, seconds: u64) -> ureq::Request {
        ureq::get(&format!("{}{path}", self.0)).timeout(Duration::from_secs(seconds))
    }
}

/// Never the address: it holds the password of the camera.
fn trouble(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, r) => format!("answered {code}: {}", r.into_string().unwrap_or_default().chars().take(300).collect::<String>()),
        ureq::Error::Transport(t) => format!("Frigate does not answer: {}", t.kind()),
    }
}

fn read(r: ureq::Response) -> Result<Value, String> {
    serde_json::from_str(&r.into_string().map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

impl Recorder for Frigate {
    fn save(&self, config: &str) -> Saved {
        let request = ureq::post(&format!("{}/api/config/save", self.0)).query("save_option", "saveonly").timeout(Duration::from_secs(20));
        match request.set("Content-Type", "text/plain").send_string(config) {
            Ok(_) => Saved::Yes,
            Err(ureq::Error::Status(400, r)) => {
                let said = read(r).ok().and_then(|v| v["message"].as_str().map(String::from)).unwrap_or_default();
                Saved::Refused(said.lines().last().unwrap_or("no reason given").chars().take(300).collect())
            }
            Err(_) => Saved::Away,
        }
    }

    fn restart(&self) -> bool {
        ureq::post(&format!("{}/api/restart", self.0)).timeout(Duration::from_secs(10)).call().is_ok()
    }

    fn areas(&self, cameras: &[(String, Value)]) -> bool {
        let Some((first, _)) = cameras.first() else { return true };
        // The file is saved already. Frigate reads it again when any value is set, so this sets
        // one to what it is, and says that the areas are new.
        let config = self.get("/api/config", 10).call().ok().and_then(|r| read(r).ok()).unwrap_or_default();
        let name = config["cameras"][first]["friendly_name"].clone();
        let body = json!({"requires_restart": 0, "update_topic": "config/cameras/*/zones", "config_data": {"cameras": {first: {"friendly_name": name}}}});
        name.is_string()
            && ureq::put(&format!("{}/api/config/set", self.0))
                .timeout(Duration::from_secs(20))
                .set("Content-Type", "application/json")
                .send_string(&body.to_string())
                .is_ok()
    }

    fn recorded(&self, camera: &str, from: u64, to: u64) -> Result<Value, String> {
        let r = self.get(&format!("/api/{camera}/recordings"), 20).query("after", &from.to_string()).query("before", &to.to_string());
        r.call().map_err(trouble).and_then(read)
    }

    fn seen(&self, camera: &str, span: Option<(u64, u64)>) -> Result<Value, String> {
        let r = self.get("/api/events", 20).query("cameras", camera).query("include_thumbnails", "0").query("limit", "1000");
        let r = match span {
            Some((from, to)) => r.query("after", &from.to_string()).query("before", &to.to_string()),
            None => r.query("in_progress", "1"),
        };
        r.call().map_err(trouble).and_then(read)
    }

    fn stats(&self) -> Option<Value> {
        self.get("/api/stats", 2).call().ok().and_then(|r| read(r).ok())
    }

    fn probe(&self, address: &str) -> Result<Value, String> {
        let v = self.get("/api/ffprobe", 25).query("paths", address).query("detailed", "true").call().map_err(trouble).and_then(read)?;
        Ok(v[0].clone())
    }

    fn picture(&self, address: &str) -> Result<Vec<u8>, String> {
        let r = self.get("/api/ffprobe/snapshot", 25).query("url", address).call().map_err(trouble)?;
        let mut out = vec![];
        r.into_reader().take(8 << 20).read_to_end(&mut out).map_err(|e| e.to_string())?;
        Ok(out)
    }

    fn onvif(&self, host: &str, port: u16, user: &str, password: &str) -> Result<Value, String> {
        let r = self.get("/api/onvif/probe", 25).query("host", host).query("port", &port.to_string()).query("username", user).query("password", password);
        r.call().map_err(trouble).and_then(read)
    }
}

fn secret(name: &str, default: &str) -> String {
    let file = env(name, default);
    std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{file}: {e}")).trim().into()
}

fn main() {
    let address = env("SETTINGS_ADDR", "0.0.0.0:8080");
    web::health_command(&address);
    let first = std::env::args().nth(1).unwrap_or_default();
    if first == "--finder" {
        telemetry::log("arivien-finder", "info", "starting", json!({}));
        return web::serve(&address, 2, || find::answer);
    }
    let place = |name: &str, default: &str| PathBuf::from(env(name, default));
    let places = Places {
        own: place("SETTINGS_DIR", "/settings"),
        base_semantics: place("BASE_SEMANTICS_DIR", "/base/semantics"),
        policies: place("POLICIES_DIR", "/policies"),
        base_frigate: place("BASE_FRIGATE_FILE", "/base/frigate/config.yml"),
        base_phone: place("PHONE_FILE", "/run/secrets/phone"),
        semantics: place("SEMANTICS_OUT", "/semantics"),
        frigate: place("FRIGATE_OUT", "/frigate"),
        phone: place("PHONE_OUT", "/phone"),
        home: place("HOME_OUT", "/home-assistant"),
        certificate: place("CERTIFICATE_FILE", "/run/secrets/tls_ca"),
        push_also: env("PUSH_ALSO", ""),
    };
    if first == "--add-user" {
        return add_user(&places);
    }
    if first == "--first-password" {
        // yes: admin still signs in with the password that the installation made
        let users = std::fs::read_to_string(places.own.join("users.json")).unwrap_or_default();
        let users: Value = serde_json::from_str(&users).unwrap_or_default();
        return println!("{}", if users["admin"]["first_password"] == true { "yes" } else { "no" });
    }
    let proxy_key = secret("PROXY_KEY_FILE", "/run/secrets/console_proxy_key");
    assert!(proxy_key.len() >= 32, "the proxy key is too short");
    let (send_test, tests) = channel::<Value>();
    let send_test = Mutex::new(send_test);
    let finder = web::url("FINDER_URL", "http://arivien-finder:8080");
    let scan = move |net: &str| {
        if find::network(net).is_none() {
            return Err("Write the start of the network, for example 192.168.1".into());
        }
        web::post(&format!("{finder}/scan"), &json!({"network": net}), Duration::from_secs(20)).map_err(|_| "The search did not finish. Try again.".into())
    };
    let app = App::open(
        places,
        &secret("FIRST_PASSWORD_FILE", "/run/secrets/caddy_admin"),
        proxy_key,
        env("WEBCAM", "off") == "on",
        Box::new(Frigate(web::url("FRIGATE_URL", "http://frigate:5000"))),
        Box::new(scan),
        Box::new(move |v| send_test.lock().is_ok_and(|s| s.send(v.clone()).is_ok())),
    );
    let app = Arc::new(app.unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    }));
    telemetry::log(SERVICE, "info", "starting", json!({}));
    telemetry::zero("arivien_settings_total", "result", &["saved", "refused"]);
    telemetry::serve_metrics();

    // What the notifier and the bridge say about themselves, and tests for them.
    let heard = app.clone();
    std::thread::spawn(move || {
        let bus = Bus::connect(SERVICE, &[TOPIC_PHONE, TOPIC_HOME]);
        loop {
            if let Some(m) = bus.next(Duration::from_millis(300)) {
                let v: Value = serde_json::from_slice(&m.payload).unwrap_or_default();
                if let Err(e) = heard.devices.forget(&v["gone"]) {
                    telemetry::log(SERVICE, "error", "app not removed", json!({ "error": e }));
                }
                heard.heard()[if m.topic == TOPIC_PHONE { "phone" } else { "home" }] = v;
                bus.done(&m);
            }
            while let Ok(v) = tests.try_recv() {
                let _ = bus.send(TOPIC_TEST, &v);
            }
        }
    });
    let (watched, dashboards) = (app.clone(), web::url("GRAFANA_URL", "http://grafana:3000"));
    std::thread::spawn(move || loop {
        let parts: BTreeMap<_, _> = PARTS
            .iter()
            .map(|(host, name)| (*name, ureq::get(&format!("http://{host}:9100/metrics")).timeout(Duration::from_secs(2)).call().is_ok()))
            .collect();
        let up = ureq::get(&format!("{dashboards}/api/health")).timeout(Duration::from_secs(2)).call().is_ok();
        {
            let mut heard = watched.heard();
            heard["parts"] = json!(parts);
            heard["dashboards"] = json!(up);
        }
        // A change in the files counts too, as long as nobody saved on the screen.
        let trouble = watched.sync().err();
        if let Some(e) = &trouble {
            telemetry::log(SERVICE, "error", "settings not used", json!({"error": e}));
        }
        watched.heard()["trouble"] = json!(trouble);
        std::thread::sleep(Duration::from_secs(5));
    });

    let server = Server::http(&address).unwrap_or_else(|e| panic!("{address}: {e}"));
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(|| server.incoming_requests().for_each(|r| answer(&app, r)));
        }
    });
}

/// `--add-user NAME [admin|guard|viewer]`: for somebody who forgot the password too.
fn add_user(places: &Places) {
    let mut args = std::env::args().skip(2);
    let name = args.next().unwrap_or_default();
    let role = args.next().filter(|r| !r.is_empty()).map(|r| serde_json::from_value(json!(r)).expect("the role is admin, guard or viewer"));
    let password = auth::random(8);
    let door = auth::Door::open(&places.own, &auth::random(16)).expect("users");
    let role = role.or_else(|| (!door.users().iter().any(|u| u.0 == name)).then_some(auth::Role::Guard));
    // Whoever sits at this computer may help somebody whose phone is gone.
    match door.set_user(&name, Some(&password), role).and_then(|()| door.factor_off(&name)) {
        Ok(()) => println!("Login {name}, password {password}   (shown only now)"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1)
        }
    }
}

fn answer(app: &App, mut request: tiny_http::Request) {
    let mut body = String::new();
    // Only a POST has a body. A live connection never ends, and reading it would wait for ever.
    let readable = request.method() != &tiny_http::Method::Post || request.as_reader().take(LARGEST_BODY).read_to_string(&mut body).is_ok();
    let header = |name: &'static str| request.headers().iter().find(|h| h.field.equiv(name)).map_or("", |h| h.value.as_str()).to_string();
    let (method, url) = (request.method().to_string(), request.url().to_string());
    let path = url.split('?').next().unwrap_or("/");
    if path == "/health" {
        let _ = request.respond(Response::from_string("{\"ok\":true}"));
        return;
    }
    let cookies = header("Cookie");
    let cookie = cookies.split(';').find_map(|c| c.trim().strip_prefix("arivien_session=")).unwrap_or_default();
    let forwarded = header("X-Forwarded-For");
    let (key, person, role) = (header("X-Arivien-Proxy"), header("X-Arivien-User"), header("X-Arivien-Role"));
    let (basic, accept, host, wanted) = (header("Authorization"), header("Accept"), header("X-Forwarded-Host"), header("X-Forwarded-Uri"));
    let port = header("X-Arivien-Port");
    let started = now();
    let Reply { status, kind, body, headers, picture } = app.handle(&Request {
        method: &method,
        path,
        body: &body,
        proxy_key: &key,
        person: &person,
        role: &role,
        from_page: header("X-Arivien-Action") == "1" && readable,
        cookie,
        basic: &basic,
        from: forwarded.rsplit(',').next().unwrap_or_default().trim(),
        accept: &accept,
        wanted_host: &host,
        wanted_path: &wanted,
        wanted_port: &port,
    });
    if method == "POST" && path != "/auth/check" {
        telemetry::log(SERVICE, "info", "request", json!({"path": path, "person": person, "status": status, "ms": ((now() - started) * 1000.0).round()}));
    }
    if path == "/settings/api/save" {
        telemetry::add("arivien_settings_total", "result", if status == 200 { "saved" } else { "refused" }, 1.0);
    }
    let body = if picture.is_empty() { body.into_bytes() } else { picture.to_vec() };
    let mut response = Response::from_data(body).with_status_code(status);
    let fixed = [
        ("Content-Type", kind),
        ("Cache-Control", "no-store"),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
        ("Content-Security-Policy", "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; manifest-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'"),
    ];
    for (name, value) in fixed.into_iter().map(|(n, v)| (n, v.to_string())).chain(headers) {
        if let Ok(h) = Header::from_bytes(name, value) {
            response.add_header(h);
        }
    }
    let _ = request.respond(response);
}
