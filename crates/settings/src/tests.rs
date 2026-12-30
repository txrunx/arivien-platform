use super::*;
use event_store::semantics::Semantics;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Arc;

const KEY: &str = "0123456789abcdef0123456789abcdef";
const FIRST: &str = "first-password";

#[derive(Clone, Default)]
struct Fake {
    refuses: Arc<AtomicBool>,
    restarts: Arc<AtomicU32>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Recorder for Fake {
    fn save(&self, _: &str) -> Saved {
        if self.refuses.load(Relaxed) {
            Saved::Refused("Line 3: no".into())
        } else {
            Saved::Yes
        }
    }
    fn restart(&self) -> bool {
        self.restarts.fetch_add(1, Relaxed);
        true
    }
    fn areas(&self, cameras: &[(String, Value)]) -> bool {
        self.asked.lock().unwrap().push(format!("areas of {}", cameras.iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join(",")));
        true
    }
    fn recorded(&self, _: &str, from: u64, _: u64) -> Result<Value, String> {
        let at = |s: f64| from as f64 + s;
        Ok(
            json!([{"start_time": at(0.0), "end_time": at(10.0)}, {"start_time": at(10.2), "end_time": at(20.0)}, {"start_time": at(60.0), "end_time": at(70.0)}]),
        )
    }
    fn seen(&self, _: &str, _: Option<(u64, u64)>) -> Result<Value, String> {
        Ok(
            json!([{"id": "2.0-b", "label": "person", "start_time": 2.0, "end_time": null, "zones": ["store"], "data": {}}, {"id": "1.0-a", "label": "car", "start_time": 1.0, "end_time": 5.0, "zones": []}]),
        )
    }
    fn stats(&self) -> Option<Value> {
        Some(
            json!({"cameras": {"gate": {"camera_fps": 5.0, "skipped_fps": 2.0}}, "service": {"uptime": 100}, "detectors": {"cpu1": {"inference_speed": 31.5}}}),
        )
    }
    fn probe(&self, address: &str) -> Result<Value, String> {
        self.asked.lock().unwrap().push(address.into());
        if address.contains("wrong") {
            return Ok(json!({"stdout": {}, "stderr": ["method DESCRIBE failed: 401 Unauthorized"]}));
        }
        Ok(json!({"stdout": {"streams": [{"codec_name": "aac"}, {"codec_name": "h264", "width": 1920, "height": 1080}]}}))
    }
    fn picture(&self, _: &str) -> Result<Vec<u8>, String> {
        Ok(vec![0xff, 0xd8, 0xff])
    }
    fn onvif(&self, _: &str, _: u16, _: &str, _: &str) -> Result<Value, String> {
        Ok(json!({"success": true, "manufacturer": "Test", "rtsp_candidates": [{"uri": "rtsp://admin:pw@192.168.1.20/stream1"}]}))
    }
}

fn places(dir: &Path) -> Places {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let sub = |n: &str| {
        let p = dir.join(n);
        fs::create_dir_all(&p).unwrap();
        p
    };
    Places {
        own: sub("own"),
        base_semantics: root.join("semantics"),
        policies: root.join("policies"),
        base_frigate: root.join("configs/frigate/config.yml"),
        base_phone: dir.join("no-phone.json"),
        semantics: sub("semantics"),
        frigate: sub("frigate"),
        certificate: dir.join("ca.crt"),
        phone: sub("phone"),
        home: sub("home"),
        push_also: String::new(),
    }
}

fn app(dir: &Path, fake: &Fake) -> App {
    App::open(places(dir), FIRST, KEY.into(), false, Box::new(fake.clone()), Box::new(|_| Ok(json!({"found": []}))), Box::new(|_| true)).unwrap()
}

fn ask(a: &App, method: &str, path: &str, role: &str, body: &Value) -> (u16, Value) {
    let body = body.to_string();
    let r = a.handle(&Request { method, path, body: &body, proxy_key: KEY, person: "admin", role, from_page: true, ..Request::default() });
    (r.status, serde_json::from_str(&r.body).unwrap_or_default())
}

fn with_camera(a: &App) -> Value {
    let mut s = ask(a, "GET", "/settings/api/state", "admin", &Value::Null).1["settings"].clone();
    s["site"]["name"] = json!("Plant 1");
    s["cameras"] = json!([{"name": "Gate", "address": "rtsp://192.168.1.20/a", "user": "admin", "password": "pw-of-camera", "areas": [
        {"name": "Store", "kind": "closed", "points": [[0, 0], [1, 0], [1, 1]], "seconds": 10}]}]);
    s
}

#[test]
fn a_new_site_runs_with_the_files_until_somebody_saves() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let a = app(dir.path(), &fake);
    let current = dir.path().join("semantics/current");
    assert!(Semantics::load(&current).unwrap().known_zone("stock_room"));
    assert!(!dir.path().join("phone/phone.json").exists());

    let s = with_camera(&a);
    let (status, said) = ask(&a, "POST", "/settings/api/save", "admin", &json!({"revision": 0, "settings": s, "what": "Camera Gate added"}));
    assert_eq!((status, &said["revision"], &said["restarting"]), (200, &json!(1), &json!(true)), "{said}");
    let now = Semantics::load(&current).unwrap();
    assert!(now.known_zone("store") && !now.known_zone("stock_room") && now.version().starts_with("zones-1.2.0+s1"));
    assert_eq!(fs::read_to_string(dir.path().join("home/home.json")).unwrap().matches("\"name\":\"Store\"").count(), 1);
    assert_eq!(ask(&a, "GET", "/settings/api/status", "viewer", &Value::Null).1["cameras"]["gate"], "live");

    // After a restart everything is the same.
    let again = app(dir.path(), &fake);
    let state = ask(&again, "GET", "/settings/api/state", "admin", &Value::Null).1;
    assert_eq!((&state["revision"], &state["managed"], &state["history"][0]["what"]), (&json!(1), &json!(true), &json!("Camera Gate added")));
    assert!(!state.to_string().contains("pw-of-camera"));
}

#[test]
fn what_is_refused_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let a = app(dir.path(), &fake);
    let s = with_camera(&a);
    let save = |revision: u64, s: &Value| ask(&a, "POST", "/settings/api/save", "admin", &json!({"revision": revision, "settings": s}));
    fake.refuses.store(true, Relaxed);
    let (status, said) = save(0, &s);
    assert!(status == 422 && said["error"].as_str().unwrap().contains("Line 3"), "{said}");
    fake.refuses.store(false, Relaxed);
    let mut bad = s.clone();
    bad["cameras"][0]["areas"][0]["seconds"] = json!(1);
    assert_eq!(save(0, &bad).1["problems"][0]["field"], "cameras.0.areas.0.seconds");
    assert!(Semantics::load(dir.path().join("semantics/current")).unwrap().known_zone("stock_room"));
    assert_eq!(fake.restarts.load(Relaxed), 0);
    assert_eq!(save(0, &s).0, 200);
    assert_eq!(save(0, &s).0, 409, "somebody was faster");
}

#[test]
fn a_change_that_is_not_about_cameras_leaves_them_running_and_can_be_taken_back() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let a = app(dir.path(), &fake);
    ask(&a, "POST", "/settings/api/save", "admin", &json!({"revision": 0, "settings": with_camera(&a)}));
    let mut s = ask(&a, "GET", "/settings/api/state", "admin", &Value::Null).1["settings"].clone();
    s["phone"] = json!({"way": "ntfy", "details": true});
    let (status, said) = ask(&a, "POST", "/settings/api/save", "admin", &json!({"revision": 1, "settings": s}));
    assert_eq!((status, &said["restarting"], fake.restarts.load(Relaxed)), (200, &json!(false), 1), "{said}");
    let phone: Value = serde_json::from_str(&fs::read_to_string(dir.path().join("phone/phone.json")).unwrap()).unwrap();
    assert!(phone["ntfy"]["topic"].as_str().unwrap().len() == 32 && phone["ntfy"]["server"] == PUBLIC_NTFY && phone["details"] == true);
    assert!(ask(&a, "GET", "/settings/api/state", "admin", &Value::Null).1["phone_qr"].as_str().unwrap().starts_with("<svg"));
    assert_eq!(ask(&a, "POST", "/settings/api/back", "admin", &json!({"revision": 1})).0, 200);
    let state = ask(&a, "GET", "/settings/api/state", "admin", &Value::Null).1;
    assert_eq!(
        (&state["revision"], &state["settings"]["phone"]["way"], &state["settings"]["cameras"][0]["has_password"]),
        (&json!(3), &json!("off"), &json!(true))
    );
}

#[test]
fn a_moved_area_counts_at_once_without_a_new_start_of_the_cameras() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let a = app(dir.path(), &fake);
    ask(&a, "POST", "/settings/api/save", "admin", &json!({"revision": 0, "settings": with_camera(&a)}));
    let mut s = ask(&a, "GET", "/settings/api/state", "admin", &Value::Null).1["settings"].clone();
    s["cameras"][0]["areas"][0]["points"] = json!([[0.1, 0], [1, 0], [1, 1], [0.5, 0.9], [0.2, 0.8]]);
    let (status, said) = ask(&a, "POST", "/settings/api/save", "admin", &json!({"revision": 1, "settings": s}));
    assert_eq!((status, &said["restarting"], fake.restarts.load(Relaxed)), (200, &json!(false), 1), "{said}");
    assert_eq!(fake.asked.lock().unwrap().last().unwrap(), "areas of gate");
    s["cameras"][0]["record"] = json!(false);
    assert_eq!(ask(&a, "POST", "/settings/api/save", "admin", &json!({"revision": 2, "settings": s})).1["restarting"], true);
    // After an update that writes the file of Frigate differently, Frigate is told once.
    a.sync().unwrap();
    assert_eq!(fake.restarts.load(Relaxed), 2);
    fs::write(dir.path().join("own/frigate.last"), "of an older version").unwrap();
    a.sync().unwrap();
    a.sync().unwrap();
    assert_eq!(fake.restarts.load(Relaxed), 3);
}

#[test]
fn everybody_can_see_when_there_is_video_and_what_is_there_now() {
    let dir = tempfile::tempdir().unwrap();
    let a = app(dir.path(), &Fake::default());
    ask(&a, "POST", "/settings/api/save", "admin", &json!({"revision": 0, "settings": with_camera(&a)}));
    let get = |path: &str| ask(&a, "GET", path, "viewer", &Value::Null);
    let (status, v) = get("/settings/api/film/gate/1000/87400");
    assert_eq!((status, &v["ranges"]), (200, &json!([[1000.0, 1020.0], [1060.0, 1070.0]])));
    assert_eq!((&v["events"][0]["label"], &v["events"][1]["areas"]), (&json!("car"), &json!(["store"])));
    assert_eq!((get("/settings/api/film/other/1/2").0, get("/settings/api/film/gate/5/5").0, get("/settings/api/film/gate/0/999999").0), (404, 400, 400));
    assert_eq!(get("/settings/api/now/gate").1["seen"][1]["label"], "person");
    let status = get("/settings/api/status").1;
    assert_eq!((&status["speed"], &status["paused"]), (&json!({"ms": 31.5, "slow": ["gate"]}), &json!([])));
}

#[test]
fn only_an_administrator_sees_and_changes_settings() {
    let dir = tempfile::tempdir().unwrap();
    let a = app(dir.path(), &Fake::default());
    for role in ["guard", "viewer"] {
        assert_eq!(ask(&a, "GET", "/settings/api/state", role, &Value::Null).0, 403);
        assert_eq!(ask(&a, "POST", "/settings/api/save", role, &json!({})).0, 403);
        assert_eq!(ask(&a, "GET", "/settings/api/public", role, &Value::Null).0, 200);
    }
    assert_eq!(ask(&a, "GET", "/settings/api/public", "", &Value::Null).0, 401);
    let forged = Request { method: "GET", path: "/settings/api/state", role: "admin", person: "admin", proxy_key: "guess", ..Request::default() };
    assert_eq!(a.handle(&forged).status, 401);
    let other_site = Request { method: "POST", path: "/settings/api/save", role: "admin", person: "admin", proxy_key: KEY, ..Request::default() };
    assert_eq!(a.handle(&other_site).status, 403);
}

#[test]
fn the_door_sends_people_to_the_login_and_programs_away() {
    let dir = tempfile::tempdir().unwrap();
    let a = app(dir.path(), &Fake::default());
    let check = |host: &str, accept: &str, cookie: &str| {
        a.handle(&Request {
            method: "GET",
            path: "/auth/check",
            proxy_key: KEY,
            accept,
            cookie,
            wanted_host: host,
            wanted_path: "/d/x?a=1",
            ..Request::default()
        })
    };
    assert_eq!(check("pc:8443", "*/*", "").status, 401);
    let to = |r: Reply| r.headers.into_iter().find(|h| h.0 == "Location").unwrap().1;
    assert_eq!(to(check("pc:8443", "text/html", "")), "/login?to=/d/x%3Fa%3D1");
    assert_eq!(to(check("pc:8445", "text/html", "")), "https://pc:8443/login?to=:8445/d/x%3Fa%3D1");
    let body = json!({"name": "admin", "password": FIRST}).to_string();
    let r = a.handle(&Request { method: "POST", path: "/login/in", proxy_key: KEY, from_page: true, body: &body, ..Request::default() });
    let cookie = &r.headers[0].1;
    assert!(cookie.contains("HttpOnly; Secure; SameSite=Lax"));
    let value = cookie.split(['=', ';']).nth(1).unwrap();
    let ok = check("pc:8443", "*/*", value);
    assert_eq!((ok.status, ok.headers), (200, vec![("X-Arivien-User", "admin".to_string()), ("X-Arivien-Role", "admin".to_string())]));
}

#[test]
fn a_camera_is_tried_before_it_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let a = app(dir.path(), &fake);
    ask(&a, "POST", "/settings/api/save", "admin", &json!({"revision": 0, "settings": with_camera(&a)}));
    let test = |c: Value| ask(&a, "POST", "/settings/api/test-camera", "admin", &json!({"camera": c}));
    let (_, good) = test(json!({"id": "gate", "name": "", "address": "rtsp://192.168.1.20/a", "user": "admin"}));
    assert!(good["ok"] == true && good["streams"][0]["width"] == 1920 && good["picture"].as_str().unwrap().starts_with("data:image/jpeg"), "{good}");
    assert_eq!(fake.asked.lock().unwrap().last().unwrap(), "rtsp://admin:pw-of-camera@192.168.1.20/a", "the stored password is used");
    let (_, bad) = test(json!({"name": "x", "address": "rtsp://192.168.1.20/wrong"}));
    assert_eq!(bad["message"], "The camera refuses the user name or the password.");
    assert_eq!(test(json!({"name": "x", "address": "/etc/passwd"})).0, 400);
    let (_, found) = ask(&a, "POST", "/settings/api/onvif", "admin", &json!({"host": "192.168.1.20", "user": "admin", "password": "pw"}));
    assert_eq!(found["streams"], json!(["rtsp://192.168.1.20/stream1"]));
}

#[test]
fn every_ready_setup_can_be_saved() {
    let list: Value = serde_json::from_str(include_str!("industries.json")).unwrap();
    for i in list.as_array().unwrap() {
        let areas: Vec<_> = i["areas"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| {
                let mut a = a.clone();
                a.as_object_mut().unwrap().remove("why").unwrap();
                a["points"] = json!([[0, 0], [1, 0], [1, 1]]);
                a
            })
            .collect();
        let s = json!({"site": {"name": i["name"], "industry": i["id"], "timezone": "Asia/Kolkata", "hours": i["hours"]}, "cameras": [{"name": "c", "address": "rtsp://10.0.0.1/", "areas": areas}]});
        let mut s = model::from_screen(s).unwrap();
        s.complete(&Settings::default());
        assert!(s.problems().is_empty(), "{}: {:?}", i["id"], s.problems());
        let (dir, root) = (tempfile::tempdir().unwrap(), Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
        render::semantics(&s, &root.join("semantics"), &root.join("policies"), dir.path(), 1).unwrap();
    }
}

const P256: &str = "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";

fn phone(n: usize) -> Value {
    json!({"endpoint": format!("https://fcm.googleapis.com/fcm/send/{n}"), "keys": {"p256dh": P256, "auth": "BTBZMqHH6r4Tts7J_aSIgg"}, "name": format!("Phone {n}")})
}

/// Somebody with this name and role asks. Everybody has an app, not only an administrator.
fn as_person(a: &App, person: &str, role: &str, method: &str, path: &str, body: &Value) -> (u16, Value) {
    let body = body.to_string();
    let r =
        a.handle(&Request { method, path, body: &body, proxy_key: KEY, person, role, from_page: true, wanted_host: "192.168.1.5:8443", ..Request::default() });
    (r.status, serde_json::from_str(&r.body).unwrap_or_default())
}

fn for_the_notifier(dir: &Path) -> event_store::app::App {
    serde_json::from_str(&fs::read_to_string(dir.join("phone/app.json")).unwrap()).unwrap()
}

#[test]
fn everybody_switches_the_app_on_for_their_own_phone_only() {
    let dir = tempfile::tempdir().unwrap();
    let a = app(dir.path(), &Fake::default());
    let on = |who: &str, role: &str, n: usize| as_person(&a, who, role, "POST", "/settings/api/app/on", &phone(n));
    let mine = |who: &str| as_person(&a, who, "viewer", "GET", "/settings/api/app", &Value::Null).1;
    let (status, one) = on("ravi", "viewer", 1);
    assert_eq!((status, on("asha", "guard", 2).0), (200, 200));
    assert_eq!((mine("ravi")["devices"].as_array().unwrap().len(), &mine("ravi")["devices"][0]["name"]), (1, &json!("Phone 1")));
    let shown = mine("ravi").to_string();
    for secret in ["fcm.googleapis", P256, "BTBZ", "Phone 2", &for_the_notifier(dir.path()).key] {
        assert!(!shown.contains(secret), "{secret} in {shown}");
    }
    // Nobody removes the phone of somebody else.
    as_person(&a, "asha", "guard", "POST", "/settings/api/app/off", &json!({"device": one["id"]}));
    assert_eq!(for_the_notifier(dir.path()).devices.len(), 2);
    as_person(&a, "ravi", "viewer", "POST", "/settings/api/app/off", &json!({"device": one["id"]}));
    assert_eq!(for_the_notifier(dir.path()).devices.iter().map(|d| d.person.as_str()).collect::<Vec<_>>(), ["asha"]);
    // Without the header of our page, and without a login
    let body = phone(3).to_string();
    let other_site =
        Request { method: "POST", path: "/settings/api/app/on", body: &body, proxy_key: KEY, person: "ravi", role: "viewer", ..Request::default() };
    assert_eq!(a.handle(&other_site).status, 403);
    assert_eq!(a.handle(&Request { person: "", role: "", from_page: true, ..other_site }).status, 401);
}

#[test]
fn a_browser_keeps_its_place_and_the_list_has_an_end() {
    let dir = tempfile::tempdir().unwrap();
    let a = app(dir.path(), &Fake::default());
    let on = |who: &str, v: &Value| as_person(&a, who, "guard", "POST", "/settings/api/app/on", v);
    let id = on("ravi", &phone(1)).1["id"].clone();
    assert_eq!(on("ravi", &phone(1)).1["id"], id);
    let mut moved = phone(2);
    moved["was"] = phone(1)["endpoint"].clone();
    assert_eq!(on("ravi", &moved).1["id"], id, "the browser got a new address");
    let mut stolen = phone(3);
    (stolen["was"], stolen["device"]) = (phone(2)["endpoint"].clone(), id.clone());
    assert_ne!(on("asha", &stolen).1["id"], id, "somebody else cannot move it");
    assert_eq!(for_the_notifier(dir.path()).devices.len(), 2);
    // The next person at the same browser gets it alone.
    on("asha", &phone(2));
    assert!(for_the_notifier(dir.path()).devices.iter().all(|d| d.person == "asha"));
    for n in 10..30 {
        assert_eq!(on("asha", &phone(n)).0, 200);
    }
    let left = for_the_notifier(dir.path()).devices;
    assert!(left.len() == 10 && left.iter().any(|d| d.name == "Phone 29") && left.iter().all(|d| d.name != "Phone 2"), "{left:?}");
}

#[test]
fn strange_addresses_and_keys_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let a = app(dir.path(), &Fake::default());
    let with = |k: &str, v: Value| {
        let mut p = phone(1);
        *p.pointer_mut(k).unwrap() = v;
        as_person(&a, "ravi", "guard", "POST", "/settings/api/app/on", &p).0
    };
    for bad in ["http://fcm.googleapis.com/x", "https://opa:8181/v1/", "https://169.254.169.254/latest", "https://evil.example/", ""] {
        assert_eq!(with("/endpoint", json!(bad)), 400, "{bad}");
    }
    assert_eq!((with("/keys/p256dh", json!("AAAA")), with("/keys/auth", json!("no base64 !")), with("/keys", Value::Null)), (400, 400, 400));
    assert_eq!(as_person(&a, "ravi", "guard", "POST", "/settings/api/app/on", &Value::Null).0, 400);
    assert!(for_the_notifier(dir.path()).devices.is_empty());
    assert_eq!(with("/name", json!("x\n".repeat(500))), 200);
    assert_eq!(for_the_notifier(dir.path()).devices[0].name, "x".repeat(40));
}

#[test]
fn whoever_leaves_gets_no_alerts_any_more() {
    let dir = tempfile::tempdir().unwrap();
    let a = app(dir.path(), &Fake::default());
    let left = || for_the_notifier(dir.path()).devices.iter().map(|d| d.person.clone()).collect::<Vec<_>>();
    for (n, who) in ["ravi", "asha", "admin"].iter().enumerate() {
        ask(&a, "POST", "/settings/api/users", "admin", &json!({"name": who, "password": "long-password-1", "role": "guard"}));
        as_person(&a, who, "guard", "POST", "/settings/api/app/on", &phone(n));
    }
    ask(&a, "POST", "/settings/api/users", "admin", &json!({"do": "remove", "name": "ravi"}));
    assert_eq!(left(), ["asha", "admin"]);
    ask(&a, "POST", "/settings/api/users", "admin", &json!({"name": "asha", "role": "viewer"}));
    assert_eq!(left(), ["asha", "admin"], "another role is not another phone");
    ask(&a, "POST", "/settings/api/users", "admin", &json!({"name": "asha", "password": "another-password-2"}));
    assert_eq!(left(), ["admin"]);
    // The push service said that the app was removed.
    let id = for_the_notifier(dir.path()).devices[0].id.clone();
    a.devices.forget(&json!(["other"])).unwrap();
    assert_eq!(left().len(), 1);
    a.devices.forget(&json!([id])).unwrap();
    assert!(left().is_empty());
}

#[test]
fn the_app_is_the_same_after_a_restart_and_has_what_a_phone_asks_for() {
    let dir = tempfile::tempdir().unwrap();
    let a = app(dir.path(), &Fake::default());
    as_person(&a, "ravi", "viewer", "POST", "/settings/api/app/on", &phone(1));
    let before = for_the_notifier(dir.path());
    fs::remove_file(dir.path().join("phone/app.json")).unwrap();
    let a = app(dir.path(), &Fake::default());
    assert_eq!(for_the_notifier(dir.path()), before);
    let v = as_person(&a, "ravi", "viewer", "GET", "/settings/api/app", &Value::Null).1;
    assert_eq!((&v["key"], &v["link"]), (&json!(before.public), &json!("https://192.168.1.5:8443")));
    assert!(v["qr"].as_str().unwrap().starts_with("<svg"));
    // No login: a phone asks for these on its own.
    let open = |path: &str| a.handle(&Request { method: "GET", path, proxy_key: KEY, ..Request::default() });
    let manifest: Value = serde_json::from_str(&open("/login/app.webmanifest").body).unwrap();
    for icon in manifest["icons"].as_array().unwrap() {
        let r = open(icon["src"].as_str().unwrap());
        assert!(r.status == 200 && r.kind == "image/png" && r.picture.starts_with(b"\x89PNG"), "{icon}");
        let side = |at: usize| u32::from_be_bytes(r.picture[at..at + 4].try_into().unwrap());
        assert_eq!(icon["sizes"], format!("{}x{}", side(16), side(20)));
    }
}

#[test]
fn a_test_goes_only_to_the_own_phones() {
    let dir = tempfile::tempdir().unwrap();
    let told = Arc::new(Mutex::new(vec![]));
    let heard = told.clone();
    let tell = Box::new(move |v: &Value| {
        heard.lock().unwrap().push(v.clone());
        true
    });
    let a = App::open(places(dir.path()), FIRST, KEY.into(), false, Box::new(Fake::default()), Box::new(|_| Ok(json!({"found": []}))), tell).unwrap();
    let test = |who: &str| as_person(&a, who, "viewer", "POST", "/settings/api/app/test", &json!({"to": ["x"]})).0;
    assert_eq!(test("ravi"), 400);
    let id = as_person(&a, "ravi", "viewer", "POST", "/settings/api/app/on", &phone(1)).1["id"].clone();
    as_person(&a, "asha", "viewer", "POST", "/settings/api/app/on", &phone(2));
    assert_eq!(test("ravi"), 200);
    let last = told.lock().unwrap().last().unwrap().clone();
    assert_eq!((&last["what"], &last["to"]), (&json!("app"), &json!([id])));
}

/// Signs in like the page does: (status, answer, cookie)
fn enter(a: &App, password: &str, code: &str) -> (u16, Value, String) {
    let body = json!({"name": "admin", "password": password, "code": code}).to_string();
    let r = a.handle(&Request { method: "POST", path: "/login/in", body: &body, proxy_key: KEY, from_page: true, from: "10.0.0.1", ..Request::default() });
    let cookie = r.headers.iter().find(|h| h.0 == "Set-Cookie").and_then(|h| h.1.strip_prefix("arivien_session=")?.split(';').next()).unwrap_or_default();
    (r.status, serde_json::from_str(&r.body).unwrap(), cookie.into())
}

fn code_now(secret: &Value) -> String {
    let bits: Vec<u8> = secret
        .as_str()
        .unwrap()
        .bytes()
        .flat_map(|c| (0..5).rev().map(move |i| (if c.is_ascii_digit() { c - b'2' + 26 } else { c - b'A' }) >> i & 1))
        .collect();
    let key: Vec<u8> = bits.as_chunks::<8>().0.iter().map(|c| c.iter().fold(0, |n, b| n << 1 | b)).collect();
    factor::code(&key, factor::step(now()))
}

#[test]
fn an_administrator_switches_the_second_factor_on_and_off() {
    let dir = tempfile::tempdir().unwrap();
    let a = app(dir.path(), &Fake::default());
    let factor = |b: Value| ask(&a, "POST", "/settings/api/factor", "admin", &b);
    assert_eq!(factor(json!({"do": "new", "password": "wrong"})).0, 400, "nobody at a screen that was left open");
    let (_, offer) = factor(json!({"do": "new", "password": FIRST}));
    assert!(offer["qr"].as_str().unwrap().starts_with("<svg"), "{offer}");
    assert_eq!(enter(&a, FIRST, "").0, 200, "it counts only after the first right code");
    let (status, on) = factor(json!({"do": "on", "code": code_now(&offer["secret"])}));
    assert_eq!((status, on["spare"].as_array().unwrap().len()), (200, 8));
    let public = || ask(&a, "GET", "/settings/api/public", "admin", &Value::Null).1["spare_codes"].clone();
    assert_eq!(public(), 8);

    let (status, said, cookie) = enter(&a, FIRST, "");
    assert_eq!((status, &said["code"], cookie.as_str()), (401, &json!(true), ""));
    assert_eq!(enter(&a, "wrong", "").1["code"], Value::Null, "a wrong password does not learn that there is a code");
    let spare = |n: usize| on["spare"][n].as_str().unwrap();
    assert!(enter(&a, FIRST, spare(0)).0 == 200 && public() == 7);
    assert_eq!(factor(json!({"do": "off", "code": spare(0)})).0, 400);
    assert_eq!(factor(json!({"do": "off", "code": spare(1)})).0, 200);
    assert_eq!((enter(&a, FIRST, "").0, public()), (200, Value::Null));
}

#[test]
fn only_somebody_else_can_help_when_the_phone_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let a = app(dir.path(), &Fake::default());
    let offer = ask(&a, "POST", "/settings/api/factor", "admin", &json!({"do": "new", "password": FIRST})).1;
    ask(&a, "POST", "/settings/api/factor", "admin", &json!({"do": "on", "code": code_now(&offer["secret"])}));
    let off = |who: &str, role: &str| as_person(&a, who, role, "POST", "/settings/api/users", &json!({"do": "factor_off", "name": "admin"}));
    assert_eq!((off("admin", "admin").0, off("ravi", "guard").0, enter(&a, FIRST, "").0), (400, 403, 401));
    assert_eq!(off("asha", "admin").1["users"][0]["factor"], false);
    assert_eq!(enter(&a, FIRST, "").0, 200);
}

#[test]
fn it_is_recorded_who_looked_at_clear_pictures() {
    let dir = tempfile::tempdir().unwrap();
    let a = app(dir.path(), &Fake::default());
    let cookie = enter(&a, FIRST, "").2;
    let go = |cookie: &str, port: &str, path: &str| {
        a.handle(&Request { method: "GET", path: "/auth/check", proxy_key: KEY, cookie, wanted_port: port, wanted_path: path, ..Request::default() }).status
    };
    for path in ["/camera/stream/gate", "/camera/stream/gate", "/camera/blurred/1.0-a", "/camera/photo/1.0-a"] {
        assert_eq!(go(&cookie, "8443", path), 200);
    }
    assert_eq!((go(&cookie, "8444", "/"), go("nobody", "8443", "/camera/live/door")), (200, 401));
    let (_, v) = ask(&a, "GET", "/settings/api/views", "admin", &Value::Null);
    let found: Vec<_> = v["views"].as_array().unwrap().iter().map(|v| format!("{} {} {}", v["person"], v["what"], v["which"])).collect();
    assert_eq!(found, [r#""admin" "recorder" null"#, r#""admin" "photo" "1.0-a""#, r#""admin" "live" "gate""#]);
    assert_eq!(ask(&a, "GET", "/settings/api/views", "guard", &Value::Null).0, 403);
}

#[test]
fn a_full_disk_does_not_make_the_guard_blind() {
    let dir = tempfile::tempdir().unwrap();
    let a = app(dir.path(), &Fake::default());
    let cookie = enter(&a, FIRST, "").2;
    fs::create_dir(dir.path().join("own/views.jsonl")).unwrap(); // cannot be written
    let r = a.handle(&Request {
        method: "GET",
        path: "/auth/check",
        proxy_key: KEY,
        cookie: &cookie,
        wanted_port: "8443",
        wanted_path: "/camera/live/gate",
        ..Request::default()
    });
    assert_eq!(r.status, 200);
}

/// What Frigate is told to look for at a camera that watches vehicles.
fn looks_for(model: &str) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../configs/frigate/config.yml");
    let file = dir.path().join("config.yml");
    fs::write(&file, fs::read_to_string(base).unwrap() + model).unwrap();
    let mut s = model::from_screen(json!({"site": {"name": "Plant", "timezone": "Asia/Kolkata"}, "cameras": [{"name": "Gate", "address": "rtsp://192.0.2.1/a", "watch": ["vehicle"], "areas": []}]})).unwrap();
    s.complete(&Settings::default());
    let f: Value = serde_yaml::from_str(&render::frigate(&s, &file).unwrap()).unwrap();
    f["cameras"]["gate"]["objects"]["track"].clone()
}

#[test]
fn trucks_are_asked_for_only_when_the_model_knows_them() {
    assert_eq!(looks_for(""), json!(["car", "bus", "motorcycle"]), "the model of Frigate calls a truck a car");
    assert_eq!(looks_for("model: { path: /config/own.onnx }\n"), json!(["car", "truck", "bus", "motorcycle"]));
}

#[test]
fn the_camera_file_that_comes_with_arivien_asks_for_nothing_unknown() {
    let text = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../configs/frigate/config.yml")).unwrap();
    let f: Value = serde_yaml::from_str(&text).unwrap();
    assert!(!f.to_string().contains("\"truck\""));
}
