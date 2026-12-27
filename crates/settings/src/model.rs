//! What a customer sets on the screen. One file holds all of it; the rules, the site graph
//! and the camera settings of Frigate are made from it, never the other way round.

use event_store::semantics::good_hours;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub site: Site,
    #[serde(default)]
    pub cameras: Vec<Camera>,
    #[serde(default)]
    pub keep: Keep,
    #[serde(default)]
    pub alerts: Alerts,
    #[serde(default)]
    pub phone: Phone,
    #[serde(default)]
    pub home: Home,
    /// Opens when somebody taps a phone message: https://192.168.1.20:8443
    #[serde(default)]
    pub link: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Site {
    pub name: String,
    /// Which ready setup the areas are offered from. Empty until somebody chose.
    #[serde(default)]
    pub industry: String,
    pub timezone: String,
    #[serde(default)]
    pub hours: Vec<String>,
    #[serde(default)]
    pub closed_on: Vec<String>,
}

impl Default for Site {
    fn default() -> Self {
        Self { name: String::new(), industry: String::new(), timezone: "Asia/Kolkata".into(), hours: vec![], closed_on: vec![] }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    /// Stays when the name changes, so that old events keep their camera.
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// The stream that is recorded, and watched too when there is no smaller one.
    pub address: String,
    #[serde(default)]
    pub small: String,
    #[serde(default)]
    pub user: String,
    /// None from the screen: keep the one that is stored.
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "yes")]
    pub record: bool,
    #[serde(default = "watch")]
    pub watch: BTreeSet<Watch>,
    /// More things to look for, by the names of the detection model.
    #[serde(default)]
    pub things: BTreeSet<String>,
    /// Of the watched stream, from the test. Without it Frigate finds out by itself.
    #[serde(default)]
    pub size: Option<[u32; 2]>,
    #[serde(default)]
    pub areas: Vec<Area>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Watch {
    Person,
    Vehicle,
    Animal,
}

/// What the model that comes with Frigate can find besides people, vehicles and animals, and
/// that somebody may want to know about. The words are in semantics/glossary.ttl too.
pub const THINGS: [&str; 13] =
    ["bicycle", "backpack", "handbag", "suitcase", "umbrella", "bottle", "cup", "knife", "scissors", "laptop", "cell phone", "book", "boat"];

/// What counts in an area besides the main rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Also {
    Vehicle,
    Animal,
    Thing,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Area {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// Corners as parts of the picture: 0 is left or top, 1 is right or bottom.
    pub points: Vec<[f64; 2]>,
    #[serde(default)]
    pub hours: When,
    #[serde(default)]
    pub open: Vec<String>,
    pub seconds: f64,
    #[serde(default)]
    pub also: BTreeSet<Also>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Nobody may be here
    Closed,
    /// A long stay at valuable goods
    Valuable,
    /// A long stay at a door or in a corridor
    Waiting,
    /// A vehicle that waits
    Loading,
    /// Says who comes in
    Watched,
    /// The same without an alert, only for the numbers
    Counted,
}

/// When the rule of an area does not apply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// It always applies
    #[default]
    Always,
    /// Not in the opening hours of the site
    Site,
    /// Not in the hours of this area
    Own,
}

impl Kind {
    /// The class in zones.yaml and the events that `seconds` is for.
    pub fn class(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Kind::Closed => ("restricted", &["unauthorized_presence"]),
            Kind::Valuable => ("high_value", &["potential_concealment"]),
            Kind::Waiting => ("public", &["loitering"]),
            Kind::Loading => ("loading", &["vehicle_dwell"]),
            Kind::Watched | Kind::Counted => ("watched", &["person_entered", "vehicle_entered"]),
        }
    }

    pub fn from_class(class: &str, alert: bool) -> Self {
        match class {
            "high_value" => Kind::Valuable,
            "public" => Kind::Waiting,
            "loading" => Kind::Loading,
            "watched" if alert => Kind::Watched,
            "watched" => Kind::Counted,
            _ => Kind::Closed,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keep {
    pub video_days: u32,
    pub picture_days: u32,
}

impl Default for Keep {
    fn default() -> Self {
        Self { video_days: 3, picture_days: 7 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alerts {
    /// One alert of a kind for each area in this time
    pub pause_s: f64,
}

impl Default for Alerts {
    fn default() -> Self {
        Self { pause_s: 30.0 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    #[default]
    Off,
    Ntfy,
    Telegram,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Phone {
    #[serde(default)]
    pub way: Way,
    #[serde(default)]
    pub server: String,
    /// Whoever knows it can read the messages. Made here, long and random.
    #[serde(default)]
    pub topic: String,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub chat: String,
    /// Also alerts that need no answer
    #[serde(default)]
    pub everything: bool,
    /// Also area, camera and duration
    #[serde(default)]
    pub details: bool,
    /// Also the blurred picture
    #[serde(default)]
    pub pictures: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Home {
    #[serde(default)]
    pub on: bool,
    /// Tells two sites at one Home Assistant apart
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub host: String,
    #[serde(default = "mqtt_port")]
    pub port: u16,
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub password: Option<String>,
    /// Send the blurred picture of each alert
    #[serde(default = "yes")]
    pub pictures: bool,
}

impl Default for Home {
    fn default() -> Self {
        Self { on: false, id: String::new(), host: String::new(), port: mqtt_port(), user: String::new(), password: None, pictures: true }
    }
}

fn yes() -> bool {
    true
}

fn mqtt_port() -> u16 {
    1883
}

fn watch() -> BTreeSet<Watch> {
    [Watch::Person, Watch::Vehicle].into()
}

/// Where the mistake is, so that the page can mark the field, and what is wrong.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub field: String,
    pub text: String,
}

fn problem(field: impl Into<String>, text: impl Into<String>) -> Problem {
    Problem { field: field.into(), text: text.into() }
}

/// A name that Frigate, MQTT and the graph all accept. "Stock room" -> stock_room
fn slug(name: &str, fallback: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
    }
    let out: String = out.trim_matches('_').chars().take(40).collect();
    let out = out.trim_end_matches('_');
    match out.chars().next() {
        Some(c) if c.is_ascii_alphabetic() => out.into(),
        Some(_) => format!("{fallback}_{out}"),
        None => fallback.into(),
    }
}

fn unique(wanted: String, used: &mut BTreeSet<String>) -> String {
    let mut name = wanted.clone();
    let mut n = 2;
    while !used.insert(name.clone()) {
        name = format!("{wanted}_{n}");
        n += 1;
    }
    name
}

/// user:password@ out of a pasted address, so that a password is never shown as part of it.
fn take_login(c: &mut Camera) {
    for small in [false, true] {
        let address = if small { &mut c.small } else { &mut c.address };
        *address = address.trim().into();
        let Some((scheme, rest)) = address.split_once("://") else { continue };
        let host_end = rest.find(['/', '?']).unwrap_or(rest.len());
        let Some(at) = rest[..host_end].rfind('@') else { continue };
        let (login, host) = (rest[..at].to_string(), rest[at + 1..].to_string());
        let (user, password) = login.split_once(':').unwrap_or((&login, ""));
        c.user = decode(user);
        c.password = Some(decode(password));
        *address = format!("{scheme}://{host}");
    }
}

fn decode(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn encode(text: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
    text.bytes().map(|b| if plain(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

impl Camera {
    /// The whole address with its login, only for Frigate.
    pub fn stream(&self, small: bool) -> String {
        let address = if small && !self.small.is_empty() { &self.small } else { &self.address };
        // Frigate puts its own secrets where it finds braces.
        let address = address.replace('{', "%7B").replace('}', "%7D");
        let Some((scheme, rest)) = address.split_once("://").filter(|_| !self.user.is_empty()) else { return address };
        format!("{scheme}://{}:{}@{rest}", encode(&self.user), encode(self.password.as_deref().unwrap_or_default()))
    }
}

/// Only streams from a network. ffmpeg would also open files and run other things.
pub fn good_address(a: &str) -> Result<(), &'static str> {
    let Some((scheme, rest)) = a.split_once("://") else { return Err("An address starts with rtsp:// or http://") };
    if !["rtsp", "rtsps", "rtmp", "http", "https"].contains(&scheme) {
        return Err("An address starts with rtsp:// or http://");
    }
    let host = rest.split(['/', '?']).next().unwrap_or_default();
    if host.is_empty() || !host.chars().all(|c| c.is_ascii_alphanumeric() || ".-_:[]".contains(c)) {
        return Err("The address has no computer name or number");
    }
    if a.len() > 500 || a.chars().any(|c| c.is_whitespace() || c.is_control() || "\"'`\\|<>,#".contains(c)) {
        return Err("The address has a letter that is not allowed");
    }
    Ok(())
}

fn good_name(name: &str) -> bool {
    let n = name.trim().chars().count();
    (1..=60).contains(&n) && !name.chars().any(char::is_control)
}

fn good_host(host: &str) -> bool {
    !host.is_empty() && host.len() <= 200 && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-_:".contains(c))
}

pub fn surface(p: &[[f64; 2]]) -> f64 {
    let next = p.iter().cycle().skip(1);
    p.iter().zip(next).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>().abs() / 2.0
}

/// People leave out the start of an address, or write http for the screen, which speaks https.
fn good_link(typed: &str) -> String {
    let t = typed.trim().trim_end_matches('/');
    match t.split_once("://") {
        Some(("http", rest)) if rest.ends_with(":8443") => format!("https://{rest}"),
        None if !t.is_empty() => format!("https://{t}"),
        _ => t.into(),
    }
}

impl Settings {
    /// Fills in what the screen leaves out: names for machines, and passwords it never sees.
    pub fn complete(&mut self, before: &Settings) {
        let mut used: BTreeSet<String> = ["birdseye", "main", "all", "unknown"].map(String::from).into();
        used.extend(self.cameras.iter().map(|c| c.id.clone()));
        used.extend(self.cameras.iter().flat_map(|c| &c.areas).map(|a| a.id.clone()));
        for c in &mut self.cameras {
            c.name = c.name.trim().into();
            if c.id.is_empty() {
                c.id = unique(slug(&c.name, "camera"), &mut used);
            }
            if c.password.is_none() {
                c.password = before.cameras.iter().find(|b| b.id == c.id).and_then(|b| b.password.clone());
            }
            take_login(c);
            for a in &mut c.areas {
                a.name = a.name.trim().into();
                if a.id.is_empty() {
                    a.id = unique(slug(&a.name, "area"), &mut used);
                }
                for v in a.points.iter_mut().flatten() {
                    *v = (*v * 10_000.0).round() / 10_000.0;
                }
            }
        }
        self.phone.token = self.phone.token.take().or_else(|| before.phone.token.clone().filter(|_| before.phone.way == self.phone.way));
        self.home.password = self.home.password.take().or_else(|| before.home.password.clone());
        if self.home.id.is_empty() {
            self.home.id = if before.home.id.is_empty() { crate::auth::random(3) } else { before.home.id.clone() };
        }
        self.link = good_link(&self.link);
    }

    /// Everything that is wrong, with the field it is about.
    pub fn problems(&self) -> Vec<Problem> {
        let mut out = vec![];
        let mut check = |ok: bool, field: String, text: &str| {
            if !ok {
                out.push(problem(field, text));
            }
        };
        check(good_name(&self.site.name), "site.name".into(), "Give this place a name of 1 to 60 letters");
        check(self.site.timezone.parse::<chrono_tz::Tz>().is_ok(), "site.timezone".into(), "This time zone is not known");
        for (i, h) in self.site.hours.iter().enumerate() {
            check(good_hours(h).is_ok(), format!("site.hours.{i}"), "These opening hours are not complete");
        }
        for (i, d) in self.site.closed_on.iter().enumerate() {
            check(event_store::semantics::good_day(d), format!("site.closed_on.{i}"), "This is not a day");
        }
        check(self.cameras.len() <= 64, "cameras".into(), "One computer can look after 64 cameras at most");
        let (mut ids, mut names) = (BTreeSet::new(), BTreeSet::new());
        for (i, c) in self.cameras.iter().enumerate() {
            let at = |f: &str| format!("cameras.{i}.{f}");
            let id = |s: &str| !s.is_empty() && s.len() <= 48 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
            check(id(&c.id) && ids.insert(&c.id), at("id"), "This camera is there twice");
            check(good_name(&c.name), at("name"), "Give the camera a name of 1 to 60 letters");
            check(names.insert(c.name.to_lowercase()), at("name"), "Another camera has this name");
            for (field, a) in [("address", &c.address), ("small", &c.small)] {
                if field == "address" || !a.is_empty() {
                    let good = good_address(a);
                    check(good.is_ok(), at(field), good.err().unwrap_or_default());
                }
            }
            check(!c.watch.is_empty() || !c.things.is_empty(), at("watch"), "Choose at least one thing to look for");
            check(c.things.iter().all(|t| THINGS.contains(&t.as_str())), at("things"), "The camera program does not know this thing");
            check(c.size.is_none_or(|[w, h]| (16..=8192).contains(&w) && (16..=8192).contains(&h)), at("size"), "This picture size cannot be right");
            check(c.areas.len() <= 20, at("areas"), "20 areas for one camera at most");
            for (j, a) in c.areas.iter().enumerate() {
                let at = |f: &str| format!("cameras.{i}.areas.{j}.{f}");
                check(id(&a.id) && ids.insert(&a.id), at("id"), "This area is there twice");
                check(good_name(&a.name), at("name"), "Give the area a name of 1 to 60 letters");
                check(names.insert(format!("area {}", a.name.to_lowercase())), at("name"), "Another area has this name");
                let inside = a.points.iter().flatten().all(|v| (0.0..=1.0).contains(v));
                check(
                    (3..=30).contains(&a.points.len()) && inside && surface(&a.points) > 0.0005,
                    at("points"),
                    "Draw the area on the picture, with at least three corners",
                );
                check((5.0..=3600.0).contains(&a.seconds), at("seconds"), "Between 5 seconds and one hour");
                check(a.hours != When::Own || !a.open.is_empty(), at("open"), "Say in which hours, or choose \"Always\"");
                for (k, h) in a.open.iter().enumerate() {
                    check(good_hours(h).is_ok(), at(&format!("open.{k}")), "These hours are not complete");
                }
            }
        }
        check((0..=365).contains(&self.keep.video_days), "keep.video_days".into(), "0 to 365 days");
        check((1..=365).contains(&self.keep.picture_days), "keep.picture_days".into(), "1 to 365 days");
        check((0.0..=3600.0).contains(&self.alerts.pause_s), "alerts.pause_s".into(), "Up to one hour");
        let web = |s: &str| (s.starts_with("https://") || s.starts_with("http://")) && good_address(s).is_ok();
        match self.phone.way {
            Way::Off => {}
            Way::Ntfy => {
                check(web(&self.phone.server), "phone.server".into(), "The address of the message service starts with https://");
                let good =
                    self.phone.topic.len() >= 20 && self.phone.topic.len() <= 64 && self.phone.topic.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
                check(good, "phone.topic".into(), "The channel must be long and hard to guess");
            }
            Way::Telegram => {
                let token = self.phone.token.as_deref().unwrap_or_default();
                let good = token
                    .split_once(':')
                    .is_some_and(|(a, b)| a.parse::<u64>().is_ok() && b.len() >= 20 && b.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)));
                check(good, "phone.token".into(), "Paste the token that BotFather gave you");
                // Empty: the token is new, and the number is looked for next.
                let chat = &self.phone.chat;
                check(
                    chat.is_empty() || chat.trim_start_matches('-').parse::<u64>().is_ok(),
                    "phone.chat".into(),
                    "The number of the chat, for example 123456789",
                );
            }
        }
        check(!self.home.on || good_host(&self.home.host), "home.host".into(), "The address of Home Assistant, for example 192.168.1.10");
        check(!self.home.on || self.home.port > 0, "home.port".into(), "The port is 1883 in most cases");
        check(self.link.is_empty() || web(&self.link), "link".into(), "An address like https://192.168.1.20:8443");
        out
    }

    /// For the screen: every password is replaced by the fact that there is one.
    pub fn without_secrets(&self) -> serde_json::Value {
        let mut v = serde_json::to_value(self).expect("plain data");
        let hide = |v: &mut serde_json::Value, field: &str| {
            let there = v[field].as_str().is_some_and(|s| !s.is_empty());
            v[field] = serde_json::Value::Null;
            v[format!("has_{field}")] = there.into();
        };
        v["cameras"].as_array_mut().into_iter().flatten().for_each(|c| hide(c, "password"));
        hide(&mut v["phone"], "token");
        hide(&mut v["home"], "password");
        v
    }
}

/// What the screen sends back: the same, with the marks taken out again.
pub fn from_screen(mut v: serde_json::Value) -> Result<Settings, String> {
    let drop = |v: &mut serde_json::Value, field: &str| {
        v.as_object_mut().map(|o| o.remove(field));
    };
    v["cameras"].as_array_mut().into_iter().flatten().for_each(|c| drop(c, "has_password"));
    if v["phone"].is_object() {
        drop(&mut v["phone"], "has_token");
    }
    if v["home"].is_object() {
        drop(&mut v["home"], "has_password");
    }
    serde_json::from_value(v).map_err(|e| e.to_string())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    pub fn example() -> Settings {
        let mut s: Settings = serde_json::from_value(json!({
            "site": {"name": "City Mall", "industry": "mall", "timezone": "Asia/Kolkata", "hours": ["mon-sun 10:00-22:00"], "closed_on": ["2027-01-26"]},
            "cameras": [
                {"name": "Back door", "address": "rtsp://admin:p%40ss%7B1@192.168.1.20:554/Streaming/Channels/101", "small": "rtsp://192.168.1.20:554/Streaming/Channels/102",
                 "areas": [{"name": "Staff only", "kind": "closed", "points": [[0, 0], [0.5, 0], [0.5, 1], [0, 1]], "hours": "site", "seconds": 8},
                           {"name": "Entrance", "kind": "counted", "points": [[0.5, 0], [1, 0], [1, 1]], "seconds": 5}]},
                {"name": "2. कैमरा", "address": "http://192.168.1.30/video", "record": false, "watch": ["animal"]}
            ],
            "home": {"on": true, "host": "192.168.1.10", "password": "secret-home"}
        }))
        .unwrap();
        s.complete(&Settings::default());
        s
    }

    #[test]
    fn names_for_machines_are_made_once_and_stay() {
        let mut s = example();
        assert!(s.problems().is_empty(), "{:?}", s.problems());
        assert_eq!((s.cameras[0].id.as_str(), s.cameras[1].id.as_str()), ("back_door", "camera_2"));
        assert_eq!(s.cameras[0].areas[0].id, "staff_only");
        s.cameras[0].name = "Rear gate".into();
        s.cameras.push(Camera { name: "Back door".into(), address: "rtsp://1.2.3.4/x".into(), watch: watch(), ..Camera::default() });
        s.complete(&example());
        assert_eq!((s.cameras[0].id.as_str(), s.cameras[2].id.as_str()), ("back_door", "back_door_2"));
    }

    #[test]
    fn a_password_goes_to_frigate_only() {
        let s = example();
        let c = &s.cameras[0];
        assert_eq!((c.user.as_str(), c.password.as_deref(), c.address.as_str()), ("admin", Some("p@ss{1"), "rtsp://192.168.1.20:554/Streaming/Channels/101"));
        assert_eq!(c.stream(true), "rtsp://admin:p%40ss%7B1@192.168.1.20:554/Streaming/Channels/102");
        let shown = s.without_secrets();
        assert!(!shown.to_string().contains("p@ss") && !shown.to_string().contains("secret-home"));
        assert_eq!((&shown["cameras"][0]["has_password"], &shown["cameras"][1]["has_password"]), (&json!(true), &json!(false)));
        // Saved without a word about the password: it stays. Another text replaces it.
        let mut back = from_screen(shown.clone()).unwrap();
        back.complete(&s);
        assert_eq!(back, s);
        let mut other = shown;
        other["cameras"][0]["password"] = json!("new");
        let mut other = from_screen(other).unwrap();
        other.complete(&s);
        assert_eq!(other.cameras[0].password.as_deref(), Some("new"));
    }

    #[test]
    fn a_short_address_becomes_a_whole_one() {
        for (typed, whole) in [
            ("192.168.1.5:8443/", "https://192.168.1.5:8443"),
            ("http://192.168.1.5:8443", "https://192.168.1.5:8443"),
            ("http://box/arivien", "http://box/arivien"),
            (" ", ""),
        ] {
            assert_eq!(good_link(typed), whole);
        }
    }

    #[test]
    fn mistakes_name_their_field() {
        let wrong = |change: &dyn Fn(&mut Settings)| {
            let mut s = example();
            change(&mut s);
            s.problems().into_iter().map(|p| p.field).collect::<Vec<_>>()
        };
        assert_eq!(wrong(&|s| s.site.name = " ".into()), ["site.name"]);
        assert_eq!(wrong(&|s| s.site.timezone = "Mars/Base".into()), ["site.timezone"]);
        assert_eq!(wrong(&|s| s.site.hours = vec!["mon 9-5".into()]), ["site.hours.0"]);
        assert_eq!(wrong(&|s| s.cameras[1].name = "back DOOR".into()), ["cameras.1.name"]);
        assert_eq!(wrong(&|s| s.cameras[0].areas[0].seconds = 2.0), ["cameras.0.areas.0.seconds"]);
        assert_eq!(wrong(&|s| s.cameras[0].areas[1].points = vec![[0.1, 0.1], [0.2, 0.2], [0.3, 0.3]]), ["cameras.0.areas.1.points"]);
        assert_eq!(wrong(&|s| s.cameras[0].areas[1].hours = When::Own), ["cameras.0.areas.1.open"]);
        assert_eq!(wrong(&|s| s.phone.way = Way::Telegram), ["phone.token"]);
        assert_eq!(wrong(&|s| s.home.host = "http://x/".into()), ["home.host"]);
        for a in ["/etc/passwd", "file:///etc/passwd", "exec:rm", "rtsp://", "rtsp://a b/", "rtsp://h/x|y", "rtsp://h/x#video=raw", "concat:rtsp://h/"] {
            assert_eq!(wrong(&|s| s.cameras[1].address = a.into()), ["cameras.1.address"], "{a}");
        }
    }
}
