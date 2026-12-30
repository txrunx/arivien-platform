//! The settings page and the login. A change is checked by the same loaders that the other
//! services use, and by Frigate itself, before anything is put in place.

pub mod auth;
pub mod devices;
pub mod factor;
pub mod find;
pub mod model;
pub mod qr;
pub mod render;
pub mod views;

use auth::{random, save, Door, Enter, Person, Role};
use base64::{engine::general_purpose::STANDARD, Engine};
use devices::Devices;
use event_store::now;
use event_store::semantics::Semantics;
use model::{Camera, Problem, Settings, Way};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

const KEEP_REVISIONS: u64 = 30;
const PUBLIC_NTFY: &str = "https://ntfy.sh";

/// What Frigate said to a new configuration.
#[derive(Debug, PartialEq)]
pub enum Saved {
    Yes,
    Refused(String),
    /// It does not run. It reads the file when it starts.
    Away,
}

/// The camera program of this site.
pub trait Recorder: Send + Sync {
    fn save(&self, config: &str) -> Saved;
    fn restart(&self) -> bool;
    /// Takes the areas from the saved file without a new start.
    fn areas(&self, cameras: &[(String, Value)]) -> bool;
    /// Pieces of video of one camera, oldest first.
    fn recorded(&self, camera: &str, from: u64, to: u64) -> Result<Value, String>;
    /// What was seen: also what is in the picture right now.
    fn seen(&self, camera: &str, span: Option<(u64, u64)>) -> Result<Value, String>;
    fn stats(&self) -> Option<Value>;
    fn probe(&self, address: &str) -> Result<Value, String>;
    fn picture(&self, address: &str) -> Result<Vec<u8>, String>;
    fn onvif(&self, host: &str, port: u16, user: &str, password: &str) -> Result<Value, String>;
}

/// The folders of the service.
#[derive(Clone)]
pub struct Places {
    /// Settings, users and old versions. Nobody else can read it.
    pub own: PathBuf,
    pub base_semantics: PathBuf,
    pub policies: PathBuf,
    pub base_frigate: PathBuf,
    pub base_phone: PathBuf,
    /// Read by the other services: `current` leads to the settings that count.
    pub semantics: PathBuf,
    pub frigate: PathBuf,
    pub phone: PathBuf,
    pub home: PathBuf,
    /// What a browser must trust to open this site without a warning
    pub certificate: PathBuf,
    /// Start of the address of a pretend push service. Empty, except in tests.
    pub push_also: String,
}

struct Kept {
    settings: Settings,
    revision: u64,
    /// False while the site still runs with the files that came with it.
    managed: bool,
}

type Tell = dyn Fn(&Value) -> bool + Send + Sync;
type Scan = dyn Fn(&str) -> Result<Value, String> + Send + Sync;

pub struct App {
    pub door: Door,
    pub devices: Devices,
    pub views: views::Views,
    pub places: Places,
    pub recorder: Box<dyn Recorder>,
    pub scan: Box<Scan>,
    /// Asks the notifier and the bridge to Home Assistant for a test.
    pub tell: Box<Tell>,
    /// The last word of the notifier, the bridge and the health check.
    pub heard: Mutex<Value>,
    pub proxy_key: String,
    pub webcam: bool,
    kept: Mutex<Kept>,
}

#[derive(Default)]
pub struct Request<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub body: &'a str,
    pub proxy_key: &'a str,
    pub person: &'a str,
    pub role: &'a str,
    pub from_page: bool,
    pub cookie: &'a str,
    pub basic: &'a str,
    /// Address of the browser, as Caddy saw it
    pub from: &'a str,
    pub accept: &'a str,
    /// Where the browser wanted to go
    pub wanted_host: &'a str,
    pub wanted_path: &'a str,
    /// The door of Caddy that it came through. The host is written by the browser.
    pub wanted_port: &'a str,
}

#[derive(Debug, Default)]
pub struct Reply {
    pub status: u16,
    pub kind: &'static str,
    pub body: String,
    pub headers: Vec<(&'static str, String)>,
    /// A picture, in place of the text
    pub picture: &'static [u8],
}

fn reply(status: u16, v: &Value) -> Reply {
    Reply { status, kind: "application/json", body: v.to_string(), ..Reply::default() }
}

fn error(status: u16, text: &str) -> Reply {
    reply(status, &json!({ "error": text }))
}

fn too_many(wait: u32) -> Reply {
    error(429, &format!("Too many tries. Please wait {} minutes.", wait.div_ceil(60)))
}

fn wrong(p: &[Problem]) -> Reply {
    let list: Vec<_> = p.iter().map(|p| json!({"field": p.field, "text": p.text})).collect();
    reply(400, &json!({"error": p.first().map(|p| p.text.as_str()), "problems": list}))
}

fn fingerprint(dir: &Path) -> Result<String, String> {
    fn add(dir: &Path, h: &mut Sha256) -> std::io::Result<()> {
        let mut names: Vec<_> = fs::read_dir(dir)?.map(|e| e.map(|e| e.path())).collect::<Result<_, _>>()?;
        names.sort();
        for p in names {
            h.update(p.file_name().unwrap_or_default().as_encoded_bytes());
            if p.is_dir() {
                add(&p, h)?;
            } else {
                h.update(fs::read(&p)?);
            }
        }
        Ok(())
    }
    let mut h = Sha256::new();
    add(dir, &mut h).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(h.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect())
}

/// A name that says what is inside. The number alone does not: after a restored backup it
/// can come a second time with other settings.
fn folder(revision: u64, s: &Settings, base: &str) -> String {
    let text = serde_json::to_vec(s).expect("plain data");
    let hash: String = Sha256::digest(text).iter().take(4).map(|b| format!("{b:02x}")).collect();
    format!("s{revision}-{hash}-{base}")
}

/// Puts a finished folder in place with one step: a service sees the old one or the new one.
fn publish(semantics: &Path, name: &str) -> Result<(), String> {
    let link = semantics.join("current");
    if fs::read_link(&link).is_ok_and(|l| l == Path::new(name)) {
        return Ok(());
    }
    let old = fs::read_link(&link).ok();
    let part = semantics.join("current.part");
    let _ = fs::remove_file(&part);
    std::os::unix::fs::symlink(name, &part).and_then(|()| fs::rename(&part, &link)).map_err(|e| format!("current: {e}"))?;
    // The one before stays a while: a service may be reading it right now.
    for e in fs::read_dir(semantics).into_iter().flatten().flatten() {
        let n = e.file_name();
        if e.file_type().is_ok_and(|t| t.is_dir()) && n != name && old.as_ref().is_none_or(|o| o.as_os_str() != n) {
            let _ = fs::remove_dir_all(e.path());
        }
    }
    Ok(())
}

/// From the words of ffprobe to something a person can act on.
fn camera_trouble(said: &str) -> &'static str {
    let s = said.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| s.contains(w));
    if has(&["401", "unauthorized", "403", "forbidden", "authorization failed"]) {
        "The camera refuses the user name or the password."
    } else if has(&["404", "not found", "454", "stream not"]) {
        "The camera answers, but it has no such stream. Try another brand or channel number."
    } else if has(&["refused"]) {
        "A computer answers at this address, but it gives no video on this port."
    } else if has(&["no route", "unreachable", "timed out", "timeout", "resolve", "not known"]) {
        "Nothing answers at this address. Is the camera on, and in the same network?"
    } else if has(&["does not answer"]) {
        "The camera program is still starting. Try again in a minute."
    } else {
        "The camera gives no picture. Check the address, user name and password."
    }
}

impl App {
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        places: Places,
        first_password: &str,
        proxy_key: String,
        webcam: bool,
        recorder: Box<dyn Recorder>,
        scan: Box<Scan>,
        tell: Box<Tell>,
    ) -> Result<Self, String> {
        let door = Door::open(&places.own, first_password)?;
        if door.follow_first_password(first_password)? {
            event_store::telemetry::log("arivien-settings", "info", "first password taken from its file again", json!({"name": "admin"}));
        }
        let kept = match fs::read_to_string(places.own.join("settings.json")) {
            Ok(text) => {
                let v: Value = serde_json::from_str(&text).map_err(|e| format!("settings.json: {e}"))?;
                let settings = serde_json::from_value(v["settings"].clone()).map_err(|e| format!("settings.json: {e}"))?;
                Kept { settings, revision: v["revision"].as_u64().unwrap_or(1), managed: true }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut settings = render::import(&places.base_semantics, &places.base_frigate)?;
                import_phone(&mut settings, &places.base_phone);
                Kept { settings, revision: 0, managed: false }
            }
            Err(e) => return Err(format!("settings.json: {e}")),
        };
        let devices = Devices::open(&places.own, &places.phone, places.push_also.clone())?;
        let views = views::Views::open(&places.own);
        let app = Self { door, devices, views, places, recorder, scan, tell, heard: Mutex::new(json!({})), proxy_key, webcam, kept: Mutex::new(kept) };
        app.sync()?;
        Ok(app)
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn heard(&self) -> MutexGuard<'_, Value> {
        self.heard.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Makes the files of the other services from what counts now. Called at the start, and
    /// again and again while the site is set up with files, so that a change there is taken.
    pub fn sync(&self) -> Result<(), String> {
        let kept = self.kept();
        let base = fingerprint(&self.places.base_semantics)?;
        let name = if kept.managed { folder(kept.revision, &kept.settings, &base) } else { format!("files-{base}") };
        let there = fs::read_link(self.places.semantics.join("current")).is_ok_and(|l| l == Path::new(&name));
        if !there {
            let dir = self.fresh(&name)?;
            if kept.managed {
                render::semantics(&kept.settings, &self.places.base_semantics, &self.places.policies, &dir, kept.revision)?;
            } else {
                render::copy(&self.places.base_semantics, &dir)?;
                semantic_validator::Validator::load(&dir, &self.places.policies)?;
            }
            publish(&self.places.semantics, &name)?;
        }
        let config = if kept.managed {
            render::frigate(&kept.settings, &self.places.base_frigate)?
        } else {
            fs::read_to_string(&self.places.base_frigate).map_err(|e| format!("Frigate config: {e}"))?
        };
        if self.last_config().as_deref() != Some(&config) || !self.places.frigate.join("config.yml").exists() {
            let update = kept.managed && self.last_config().is_some();
            self.write_config(&config)?;
            // A new version of Arivien wrote it differently. A Frigate that runs would not notice.
            if update {
                self.recorder.restart();
            }
        }
        if kept.managed {
            self.write_neighbours(&kept.settings)?;
        }
        Ok(())
    }

    fn fresh(&self, name: &str) -> Result<PathBuf, String> {
        let dir = self.places.semantics.join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(dir)
    }

    /// Frigate rewrites its file now and then, so what we gave it last is kept apart.
    fn last_config(&self) -> Option<String> {
        fs::read_to_string(self.places.own.join("frigate.last")).ok()
    }

    fn write_config(&self, config: &str) -> Result<(), String> {
        save(&self.places.frigate.join("config.yml"), config)?;
        save(&self.places.own.join("frigate.last"), config)
    }

    /// The files of the notifier and of the bridge to Home Assistant.
    fn write_neighbours(&self, s: &Settings) -> Result<(), String> {
        let p = &s.phone;
        let mut phone = json!({"everything": p.everything, "details": p.details, "pictures": p.pictures, "link": s.link});
        let names = s.cameras.iter().flat_map(|c| std::iter::once((&c.id, &c.name)).chain(c.areas.iter().map(|a| (&a.id, &a.name))));
        phone["names"] = names.map(|(id, name)| (id.clone(), json!(name))).collect::<serde_json::Map<_, _>>().into();
        match p.way {
            Way::Off => {}
            Way::Ntfy => phone["ntfy"] = json!({"server": p.server, "topic": p.topic, "token": p.token.as_deref().filter(|t| !t.is_empty())}),
            Way::Telegram => phone["telegram"] = json!({"token": p.token, "chat": p.chat}),
        }
        let cameras: serde_json::Map<_, _> = s.cameras.iter().map(|c| (c.id.clone(), json!(c.name))).collect();
        let areas: serde_json::Map<_, _> = s.cameras.iter().flat_map(|c| &c.areas).map(|a| (a.id.clone(), json!({"name": a.name, "kind": a.kind}))).collect();
        let home = json!({"on": s.home.on, "id": s.home.id, "host": s.home.host, "port": s.home.port, "user": s.home.user, "password": s.home.password, "pictures": s.home.pictures,
            "site": s.site.name, "link": s.link, "areas": areas, "cameras": cameras});
        for (dir, file, v) in [(&self.places.phone, "phone.json", phone), (&self.places.home, "home.json", home)] {
            let (file, text) = (dir.join(file), v.to_string());
            if fs::read_to_string(&file).ok().as_deref() != Some(&text) {
                save(&file, &text)?;
            }
        }
        Ok(())
    }

    /// Checks everything first. Only then the new settings count, and the old ones are kept.
    pub fn change(&self, person: &str, revision: u64, mut new: Settings, what: &str) -> Reply {
        let mut kept = self.kept();
        if revision != kept.revision {
            return error(409, "Somebody else changed the settings a moment ago. The page shows them now: please make your change again.");
        }
        if new.phone.way == Way::Ntfy {
            if new.phone.topic.is_empty() {
                new.phone.topic = format!("arivien-{}", random(12));
            }
            if new.phone.server.trim().is_empty() {
                new.phone.server = PUBLIC_NTFY.into();
            }
        }
        new.complete(&kept.settings);
        let problems = new.problems();
        if !problems.is_empty() {
            return wrong(&problems);
        }
        match self.put(&kept, &new, person, what) {
            Ok(restarting) => {
                kept.settings = new;
                kept.revision += 1;
                kept.managed = true;
                reply(200, &json!({"revision": kept.revision, "restarting": restarting}))
            }
            Err(e) => error(422, &e),
        }
    }

    fn put(&self, kept: &Kept, new: &Settings, person: &str, what: &str) -> Result<bool, String> {
        let next = kept.revision + 1;
        let name = folder(next, new, &fingerprint(&self.places.base_semantics)?);
        let dir = self.fresh(&name)?;
        render::semantics(new, &self.places.base_semantics, &self.places.policies, &dir, next)
            .map_err(|e| format!("The rules cannot be made from this: {e}"))?;
        let config = render::frigate(new, &self.places.base_frigate)?;
        let last = self.last_config();
        let cameras_changed = last.as_deref() != Some(&config);
        let mut running = false;
        if cameras_changed {
            match self.recorder.save(&config) {
                Saved::Refused(why) => {
                    let _ = fs::remove_dir_all(&dir);
                    return Err(format!("The camera program does not take this: {why}"));
                }
                Saved::Yes => {
                    running = true;
                    save(&self.places.own.join("frigate.last"), &config)?;
                }
                Saved::Away => self.write_config(&config)?,
            }
        }
        let what: String = what.chars().filter(|c| !c.is_control()).take(120).collect();
        let text = json!({"revision": next, "at": now(), "by": person, "what": what, "settings": new}).to_string();
        let history = self.places.own.join("history");
        fs::create_dir_all(&history).map_err(|e| e.to_string())?;
        save(&history.join(format!("{next}.json")), &text)?;
        save(&self.places.own.join("settings.json"), &text)?;
        let _ = fs::remove_file(history.join(format!("{}.json", next.saturating_sub(KEEP_REVISIONS))));
        publish(&self.places.semantics, &name)?;
        self.write_neighbours(new)?;
        let areas = last.and_then(|l| render::only_areas(&l, &config));
        if running && areas.is_some_and(|a| self.recorder.areas(&a)) {
            return Ok(false);
        }
        Ok(running && self.recorder.restart())
    }

    fn history(&self) -> Vec<Value> {
        let mut all: Vec<Value> = fs::read_dir(self.places.own.join("history"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| serde_json::from_str::<Value>(&fs::read_to_string(e.path()).ok()?).ok())
            .map(|v| json!({"revision": v["revision"], "at": v["at"], "by": v["by"], "what": v["what"]}))
            .collect();
        all.sort_by_key(|v| std::cmp::Reverse(v["revision"].as_u64()));
        all
    }

    fn go_back(&self, person: &str, to: u64) -> Reply {
        let file = self.places.own.join("history").join(format!("{to}.json"));
        let old = fs::read_to_string(file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
        let Some(old) = old.and_then(|v| serde_json::from_value::<Settings>(v["settings"].clone()).ok()) else {
            return error(404, "These settings are not kept any more.");
        };
        let revision = self.kept().revision;
        self.change(person, revision, old, &format!("Back to version {to}"))
    }

    pub fn handle(&self, r: &Request) -> Reply {
        if r.proxy_key != self.proxy_key {
            return error(401, "Sign in first.");
        }
        match (r.method, r.path) {
            ("GET", "/login") => Reply { status: 200, kind: "text/html; charset=utf-8", body: include_str!("login.html").into(), ..Reply::default() },
            ("GET", "/login/login.js") => {
                Reply { status: 200, kind: "text/javascript; charset=utf-8", body: include_str!("login.js").into(), ..Reply::default() }
            }
            ("GET", "/login/login.css") => Reply { status: 200, kind: "text/css; charset=utf-8", body: include_str!("login.css").into(), ..Reply::default() },
            // What a phone needs to put the app on its first page. It asks without a login.
            ("GET", "/login/app.webmanifest") => {
                Reply { status: 200, kind: "application/manifest+json", body: include_str!("app.webmanifest").into(), ..Reply::default() }
            }
            ("GET", "/login/icon-192.png") => Reply { status: 200, kind: "image/png", picture: include_bytes!("icon-192.png"), ..Reply::default() },
            ("GET", "/login/icon-512.png") => Reply { status: 200, kind: "image/png", picture: include_bytes!("icon-512.png"), ..Reply::default() },
            // So that a phone or a browser can trust this site. It is public, the key is not here.
            ("GET", "/login/certificate.crt") => match fs::read_to_string(&self.places.certificate) {
                Ok(body) => Reply {
                    status: 200,
                    kind: "application/x-x509-ca-cert",
                    body,
                    headers: vec![("Content-Disposition", "attachment; filename=\"arivien.crt\"".into())],
                    ..Reply::default()
                },
                Err(_) => error(404, "This site has no certificate of its own."),
            },
            ("POST", "/login/in") if r.from_page => self.sign_in(r),
            ("POST", "/login/out") if r.from_page => {
                self.door.sign_out(r.cookie);
                Reply { headers: vec![("Set-Cookie", cookie("", 0))], ..reply(200, &json!({"ok": true})) }
            }
            (_, "/auth/check") => self.may_pass(r),
            _ => self.api(r),
        }
    }

    fn sign_in(&self, r: &Request) -> Reply {
        let v: Value = serde_json::from_str(r.body).unwrap_or_default();
        let text = |k: &str| v[k].as_str().unwrap_or_default();
        match self.door.enter(r.from, text("name").trim(), text("password"), text("code"), v["stay"] == true) {
            Ok(Enter::In(c, lasts)) => Reply { headers: vec![("Set-Cookie", cookie(&c, lasts))], ..reply(200, &json!({"ok": true})) },
            Ok(Enter::Code) => reply(401, &json!({"code": true, "error": "Now the code from the app on your phone."})),
            Ok(Enter::WrongCode) => reply(401, &json!({"code": true, "error": "This code is not right, or it was used already. Wait for the next one."})),
            Ok(Enter::No) => error(401, "The name or the password is not right."),
            Err(wait) => too_many(wait),
        }
    }

    /// Caddy asks this before every request to any page of the site.
    fn may_pass(&self, r: &Request) -> Reply {
        let person = match self.door.by_cookie(r.cookie).map_or_else(|| self.door.by_basic(r.from, r.basic), |p| Ok(Some(p))) {
            Ok(p) => p,
            Err(wait) => return too_many(wait),
        };
        if let Some(Person { name, role }) = person {
            // A full disk must not make the guard blind, so this lets through and says so in the log.
            if let Err(e) = self.views.saw(&name, r.wanted_port, r.wanted_path) {
                event_store::telemetry::log("arivien-settings", "error", "not recorded who looked", json!({"person": name, "error": e}));
            }
            return Reply { headers: vec![("X-Arivien-User", name), ("X-Arivien-Role", event_store::tag(&role))], ..reply(200, &json!({"ok": true})) };
        }
        if !r.accept.contains("text/html") {
            return error(401, "Sign in first.");
        }
        // The recorder and the dashboards have other ports, and the login page is on this one.
        let (host, port) = r.wanted_host.rsplit_once(':').unwrap_or((r.wanted_host, "8443"));
        let path: String = r
            .wanted_path
            .bytes()
            .map(|b| if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
            .collect();
        let to = if port == "8443" { format!("/login?to={path}") } else { format!("https://{host}:8443/login?to=:{port}{path}") };
        Reply { headers: vec![("Location", to)], ..reply(302, &json!({"error": "Sign in first."})) }
    }

    fn api(&self, r: &Request) -> Reply {
        let role = match r.role {
            "admin" => Role::Admin,
            "guard" => Role::Guard,
            "viewer" => Role::Viewer,
            _ => return error(401, "Sign in first."),
        };
        if r.method == "POST" && !r.from_page {
            return error(403, "Use the page.");
        }
        let body: Value = serde_json::from_str(r.body).unwrap_or_default();
        match (r.method, r.path) {
            ("GET", "/settings/api/public") => return reply(200, &self.public(r, role)),
            ("GET", "/settings/api/status") => return reply(200, &self.status(role)),
            ("POST", "/settings/api/password") => return self.own_password(r, &body),
            ("POST", "/settings/api/factor") => return self.own_factor(r, &body),
            ("GET", "/settings/api/app") => return self.my_app(r),
            ("POST", "/settings/api/app/on") => {
                return self.devices.add(r.person, &body).map_or_else(|e| error(400, &e), |id| reply(200, &json!({ "id": id })))
            }
            ("POST", "/settings/api/app/off") => {
                let which = body["device"].as_str().unwrap_or_default();
                return self.devices.remove(r.person, which).map_or_else(|e| error(500, &e), |()| reply(200, &json!({"ok": true})));
            }
            ("POST", "/settings/api/app/test") => {
                let to = self.devices.ids(r.person);
                if to.is_empty() {
                    return error(400, "Switch the messages on first.");
                }
                return self.ask_for_test(&json!({"what": "app", "to": to, "at": now()}));
            }
            ("GET", path) if path.starts_with("/settings/api/film/") => return self.film(path),
            ("GET", path) if path.starts_with("/settings/api/now/") => return self.now(path),
            _ if role != Role::Admin => return error(403, "Only an administrator can change settings."),
            _ => {}
        }
        let text = |k: &str| body[k].as_str().unwrap_or_default().trim().to_string();
        match (r.method, r.path) {
            ("GET", "/settings/api/state") => reply(200, &self.state()),
            ("GET", "/settings/api/views") => reply(200, &json!({"views": self.views.last(500), "days": views::KEEP_DAYS})),
            ("POST", "/settings/api/save") => match model::from_screen(body["settings"].clone()) {
                Ok(new) => self.change(r.person, body["revision"].as_u64().unwrap_or(u64::MAX), new, &text("what")),
                Err(e) => error(400, &format!("Not readable: {e}")),
            },
            ("POST", "/settings/api/back") => self.go_back(r.person, body["revision"].as_u64().unwrap_or_default()),
            ("POST", "/settings/api/test-camera") => self.test_camera(&body["camera"]),
            ("POST", "/settings/api/find") => (self.scan)(&text("network")).map_or_else(|e| error(502, &e), |v| reply(200, &v)),
            ("POST", "/settings/api/onvif") => self.onvif(&body),
            ("POST", "/settings/api/test") => {
                let what = text("what");
                if !["phone", "home", "chats"].contains(&what.as_str()) {
                    return error(400, "Test what?");
                }
                self.ask_for_test(&json!({"what": what, "at": now()}))
            }
            ("POST", "/settings/api/users") => self.change_user(r, &body),
            _ => error(404, "Not found."),
        }
    }

    fn ask_for_test(&self, v: &Value) -> Reply {
        if (self.tell)(v) {
            reply(200, &json!({"ok": true}))
        } else {
            error(502, "The message service inside Arivien does not answer.")
        }
    }

    /// The phones of this person, and the way for one more.
    fn my_app(&self, r: &Request) -> Reply {
        let mut v = self.devices.of(r.person);
        let link = self.kept().settings.link.clone();
        let host = r.wanted_host.split(':').next().unwrap_or_default();
        // This computer has a name that means another one on the phone.
        let here = matches!(host, "" | "localhost") || host.starts_with("127.");
        let link = if !link.is_empty() || here { link } else { format!("https://{host}:8443") };
        v["qr"] = json!(Some(&link).filter(|l| !l.is_empty()).and_then(|l| qr::svg(l)));
        v["link"] = json!(link);
        reply(200, &v)
    }

    /// `/settings/api/film/CAMERA/FROM/TO`: when there is video, and what was seen then.
    fn film(&self, path: &str) -> Reply {
        let mut parts = path.trim_start_matches("/settings/api/film/").split('/');
        let camera = parts.next().unwrap_or_default();
        let (from, to) = (parts.next().and_then(|p| p.parse::<u64>().ok()), parts.next().and_then(|p| p.parse::<u64>().ok()));
        let Some((from, to)) = from.zip(to).filter(|(a, b)| a < b && b - a <= 2 * 86400) else { return error(400, "Which time?") };
        if !self.kept().settings.cameras.iter().any(|c| c.id == camera) {
            return error(404, "This camera is gone.");
        }
        match (self.recorder.recorded(camera, from, to), self.recorder.seen(camera, Some((from, to)))) {
            (Ok(pieces), Ok(events)) => reply(200, &json!({"ranges": ranges(&pieces), "events": sightings(&events)})),
            _ => error(502, "The camera program does not answer. It may be starting."),
        }
    }

    /// `/settings/api/now/CAMERA`: what the camera follows at this moment.
    fn now(&self, path: &str) -> Reply {
        let camera = path.trim_start_matches("/settings/api/now/");
        if !self.kept().settings.cameras.iter().any(|c| c.id == camera) {
            return error(404, "This camera is gone.");
        }
        let seen = self.recorder.seen(camera, None);
        seen.map_or_else(
            |_| error(502, "The camera program does not answer. It may be starting."),
            |v| reply(200, &json!({"seen": sightings(&v), "at": now()})),
        )
    }

    fn own_password(&self, r: &Request, body: &Value) -> Reply {
        let text = |k: &str| body[k].as_str().unwrap_or_default();
        match self.door.knows(r.from, r.person, text("old")) {
            Ok(true) => {}
            Ok(false) => return error(400, "The old password is not right."),
            Err(wait) => return too_many(wait),
        }
        if let Err(e) = self.door.set_user(r.person, Some(text("new")), None) {
            return error(400, &e);
        }
        // The page switches this browser on again at once. The others stay off.
        if let Err(e) = self.devices.forget_person(r.person) {
            return error(500, &e);
        }
        // Everybody else with the old password is out. This browser stays in.
        let (c, lasts) = self.door.session(r.person, false);
        Reply { headers: vec![("Set-Cookie", cookie(&c, lasts))], ..reply(200, &json!({"ok": true})) }
    }

    /// Codes from an app at the login: `new` shows the QR code, `on` and `off` need a code.
    fn own_factor(&self, r: &Request, body: &Value) -> Reply {
        let text = |k: &str| body[k].as_str().unwrap_or_default();
        match text("do") {
            // Nobody at a screen that was left open can lock its owner out.
            "new" => match self.door.knows(r.from, r.person, text("password")) {
                Ok(true) if self.door.has_factor(r.person) => error(400, "It is on already."),
                Ok(true) => {
                    let secret = self.door.offer_factor(r.person);
                    reply(200, &json!({"qr": qr::svg(&factor::link(r.person, &secret)), "secret": factor::base32(&secret)}))
                }
                Ok(false) => error(400, "The password is not right."),
                Err(wait) => too_many(wait),
            },
            "on" => self.door.factor_on(r.person, text("code"), r.cookie).map_or_else(|e| error(400, &e), |spare| reply(200, &json!({ "spare": spare }))),
            "off" => match self.door.factor_off_with(r.person, text("code")) {
                Ok(()) => reply(200, &json!({"ok": true})),
                Err(None) => error(400, "This code is not right, or it was used already. Wait for the next one."),
                Err(Some(wait)) => too_many(wait),
            },
            _ => error(400, "What?"),
        }
    }

    fn change_user(&self, r: &Request, body: &Value) -> Reply {
        let name = body["name"].as_str().unwrap_or_default().trim();
        let role: Option<Role> = serde_json::from_value(body["role"].clone()).ok();
        // For a phone that is gone. Your own needs a code, under Your account.
        if body["do"] == "factor_off" {
            if name == r.person {
                return error(400, "Switch your own off under Your account.");
            }
            event_store::telemetry::log("arivien-settings", "info", "second factor taken away", json!({"name": name, "by": r.person}));
            return self.door.factor_off(name).map_or_else(|e| error(400, &e), |()| reply(200, &json!({"users": self.users()})));
        }
        let done = if body["do"] == "remove" { self.door.remove_user(name) } else { self.door.set_user(name, body["password"].as_str(), role) };
        let out = body["do"] == "remove" || body["password"].is_string();
        let done = done.and_then(|()| if out { self.devices.forget_person(name) } else { Ok(()) });
        done.map_or_else(|e| error(400, &e), |()| reply(200, &json!({"users": self.users()})))
    }

    fn users(&self) -> Vec<Value> {
        self.door
            .users()
            .into_iter()
            .map(|(name, role, first)| json!({"factor": self.door.has_factor(&name), "name": name, "role": role, "first_password": first}))
            .collect()
    }

    /// For everybody who is signed in: names and areas, no addresses.
    fn public(&self, r: &Request, role: Role) -> Value {
        let k = self.kept();
        let cameras: Vec<_> = k
            .settings
            .cameras
            .iter()
            .map(|c| {
                let areas: Vec<_> = c.areas.iter().map(|a| json!({"id": a.id, "name": a.name, "kind": a.kind, "points": a.points, "hours": a.hours})).collect();
                json!({"id": c.id, "name": c.name, "enabled": c.enabled, "record": c.record && k.settings.keep.video_days > 0, "large": !c.small.is_empty(), "areas": areas})
            })
            .collect();
        let first = self.door.users().into_iter().any(|(n, _, first)| n == r.person && first);
        json!({"person": r.person, "role": role, "first_password": first, "spare_codes": self.door.spare_codes(r.person), "site": k.settings.site.name, "timezone": k.settings.site.timezone,
            "industry": k.settings.site.industry, "revision": k.revision, "managed": k.managed, "cameras": cameras, "phone": k.settings.phone.way, "home": k.settings.home.on,
            "users": self.door.users().len()})
    }

    fn status(&self, role: Role) -> Value {
        let mut v = self.heard().clone();
        if role != Role::Admin {
            v["phone"]["chats"] = Value::Null; // names of people
        }
        let stats = self.recorder.stats();
        let k = self.kept();
        let state = |c: &Camera| {
            let Some(s) = &stats else { return "starting" };
            match (c.enabled, s["cameras"][&c.id]["camera_fps"].as_f64()) {
                (false, _) => "off",
                (true, Some(fps)) if fps > 0.0 => "live",
                (true, _) if s["service"]["uptime"].as_f64().unwrap_or(0.0) < 60.0 => "starting",
                _ => "failing",
            }
        };
        v["cameras"] = k.settings.cameras.iter().map(|c| (c.id.clone(), json!(state(c)))).collect::<serde_json::Map<_, _>>().into();
        v["recorder"] = json!(stats.is_some());
        // Opening hours: the rule of these areas has a pause right now.
        let rules = Semantics::load(self.places.semantics.join("current"));
        let areas = k.settings.cameras.iter().flat_map(|c| &c.areas);
        v["paused"] = rules.map(|r| areas.filter(|a| r.paused(&a.id, now())).map(|a| a.id.clone()).collect::<Vec<_>>()).unwrap_or_default().into();
        if let Some(s) = &stats {
            let disk = &s["service"]["storage"]["/media/frigate/recordings"];
            v["disk"] =
                json!({"free_gb": disk["free"].as_f64().map(|m| (m / 1024.0).round()), "total_gb": disk["total"].as_f64().map(|m| (m / 1024.0).round())});
            v["recorder_version"] = s["service"]["version"].clone();
            v["speed"] = speed(s);
        }
        v
    }

    fn state(&self) -> Value {
        let k = self.kept();
        let p = &k.settings.phone;
        let link = (p.way == Way::Ntfy).then(|| {
            let (scheme, host) = p.server.split_once("://").unwrap_or(("https", &p.server));
            format!("ntfy://{}/{}{}", host.trim_end_matches('/'), p.topic, if scheme == "http" { "?secure=false" } else { "" })
        });
        json!({"settings": k.settings.without_secrets(), "revision": k.revision, "managed": k.managed, "webcam": self.webcam,
            "industries": serde_json::from_str::<Value>(include_str!("industries.json")).expect("checked by a test"),
            "phone_qr": link.as_deref().and_then(qr::svg), "users": self.users(), "history": self.history(), "version": env!("CARGO_PKG_VERSION")})
    }

    /// One picture from an address that is not saved yet.
    fn test_camera(&self, v: &Value) -> Reply {
        let mut one = json!({"site": {"name": "test", "timezone": "UTC"}, "cameras": [v]});
        if one["cameras"][0]["name"].as_str().is_none_or(|n| n.trim().is_empty()) {
            one["cameras"][0]["name"] = json!("Test");
        }
        one["cameras"][0]["areas"] = json!([]);
        let mut one = match model::from_screen(one) {
            Ok(s) => s,
            Err(e) => return error(400, &format!("Not readable: {e}")),
        };
        one.complete(&self.kept().settings);
        let problems: Vec<_> = one.problems().into_iter().filter(|p| p.field.ends_with("address") || p.field.ends_with("small")).collect();
        if !problems.is_empty() {
            return wrong(&problems);
        }
        let c = &one.cameras[0];
        let mut streams = vec![];
        for small in [false, true] {
            if small && c.small.is_empty() {
                continue;
            }
            let probed = self.recorder.probe(&c.stream(small)).and_then(|v| {
                let found = v["stdout"]["streams"].as_array().into_iter().flatten().find(|s| s["width"].as_u64().is_some_and(|w| w > 0)).cloned();
                found.ok_or_else(|| v["stderr"].to_string())
            });
            match probed {
                Ok(s) => streams.push(json!({"width": s["width"], "height": s["height"], "codec": s["codec_name"]})),
                Err(e) if small => {
                    return reply(200, &json!({"ok": false, "message": format!("The main stream works, the small one does not: {}", camera_trouble(&e))}))
                }
                Err(e) => return reply(200, &json!({"ok": false, "message": camera_trouble(&e)})),
            }
        }
        match self.recorder.picture(&c.stream(true)) {
            Ok(jpeg) => reply(200, &json!({"ok": true, "streams": streams, "picture": format!("data:image/jpeg;base64,{}", STANDARD.encode(jpeg))})),
            Err(e) => reply(200, &json!({"ok": false, "message": camera_trouble(&e)})),
        }
    }

    /// Asks a camera itself which streams it has. Most brands understand this.
    fn onvif(&self, body: &Value) -> Reply {
        let text = |k: &str| body[k].as_str().unwrap_or_default().trim().to_string();
        let host = text("host");
        if model::good_address(&format!("rtsp://{host}")).is_err() || host.contains(':') {
            return error(400, "Write the number of the camera, for example 192.168.1.20");
        }
        let port = body["port"].as_u64().and_then(|p| u16::try_from(p).ok()).unwrap_or(80);
        match self.recorder.onvif(&host, port, &text("user"), body["password"].as_str().unwrap_or_default()) {
            Ok(v) if v["success"] == true => {
                let found = v["rtsp_candidates"].as_array().into_iter().flatten();
                let streams: Vec<_> = found.filter_map(|c| c["uri"].as_str().or(c.as_str())).map(without_login).collect();
                reply(
                    200,
                    &json!({"ok": !streams.is_empty(), "maker": v["manufacturer"], "model": v["model"], "streams": streams,
                    "message": if streams.is_empty() { "The camera answers, but it names no stream. Choose the brand instead." } else { "" }}),
                )
            }
            Ok(_) | Err(_) => reply(
                200,
                &json!({"ok": false, "message": "The camera did not answer this question. Choose the brand instead, or switch on ONVIF in the camera."}),
            ),
        }
    }
}

/// Pieces of ten seconds make one long piece when nothing is missing between them.
fn ranges(pieces: &Value) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = vec![];
    for p in pieces.as_array().into_iter().flatten() {
        let (Some(from), Some(to)) = (p["start_time"].as_f64(), p["end_time"].as_f64()) else { continue };
        match out.last_mut().filter(|l| from - l[1] < 1.5) {
            Some(l) => l[1] = l[1].max(to),
            None => out.push([from, to]),
        }
    }
    out
}

fn sightings(events: &Value) -> Vec<Value> {
    let all = events.as_array().into_iter().flatten();
    let mut out: Vec<Value> =
        all.map(|e| json!({"id": e["id"], "label": e["label"], "from": e["start_time"], "to": e["end_time"], "areas": e["zones"]})).collect();
    out.sort_by(|a, b| a["from"].as_f64().unwrap_or_default().total_cmp(&b["from"].as_f64().unwrap_or_default()));
    out
}

/// Can this computer keep up with its cameras? `ms` for one look, and cameras that lose looks.
fn speed(stats: &Value) -> Value {
    let ms = stats["detectors"].as_object().into_iter().flatten().filter_map(|(_, d)| d["inference_speed"].as_f64()).fold(0.0, f64::max);
    let slow: Vec<_> =
        stats["cameras"].as_object().into_iter().flatten().filter(|(_, c)| c["skipped_fps"].as_f64().is_some_and(|f| f >= 1.0)).map(|(n, _)| n).collect();
    json!({"ms": ms, "slow": slow})
}

fn without_login(address: &str) -> String {
    let Some((scheme, rest)) = address.split_once("://") else { return address.into() };
    let end = rest.find('/').unwrap_or(rest.len());
    rest[..end].rfind('@').map_or_else(|| address.into(), |at| format!("{scheme}://{}", &rest[at + 1..]))
}

/// The login works in every page of the site, never in a script and never without TLS.
fn cookie(value: &str, lasts: u32) -> String {
    format!("arivien_session={value}; Path=/; Max-Age={lasts}; HttpOnly; Secure; SameSite=Lax")
}

/// A phone that was connected with `make phone`.
fn import_phone(s: &mut Settings, file: &Path) {
    let v: Value = fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    if v["ntfy"].is_object() {
        s.phone.way = Way::Ntfy;
        s.phone.server = text(&v["ntfy"]["server"]);
        s.phone.topic = text(&v["ntfy"]["topic"]);
        s.phone.token = v["ntfy"]["token"].as_str().map(String::from);
    } else if v["telegram"].is_object() {
        s.phone.way = Way::Telegram;
        s.phone.token = Some(text(&v["telegram"]["token"]));
        s.phone.chat = text(&v["telegram"]["chat"]);
    }
}

#[cfg(test)]
mod tests;
