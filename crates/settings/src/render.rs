//! From the settings of the customer to the files that the services read.

use crate::model::{surface, Area, Camera, Kind, Settings, Site, Watch, When};
use event_store::about::{self, About};
use event_store::semantics::Semantics;
use semantic_validator::Validator;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The number Frigate 0.18 writes into its own file. Without it Frigate would rewrite ours.
const FRIGATE_CONFIG: &str = "0.18-0";

fn yaml(file: &Path) -> Result<Value, String> {
    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let text = fs::read_to_string(file).map_err(|e| format!("{name}: {e}"))?;
    serde_yaml::from_str(&text).map_err(|e| format!("{name}: {e}"))
}

pub fn copy(from: &Path, to: &Path) -> Result<(), String> {
    let copy = || -> std::io::Result<()> {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let target = to.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                copy(&entry.path(), &target).map_err(std::io::Error::other)?;
            } else {
                fs::write(&target, fs::read(entry.path())?)?;
            }
        }
        Ok(())
    };
    copy().map_err(|e| format!("{}: {e}", from.display()))
}

/// Writes a whole semantics folder into `to` and lets the real loaders judge it. `revision`
/// goes into the versions, so every event and alert says which settings it was judged with.
pub fn semantics(s: &Settings, base: &Path, policies: &Path, to: &Path, revision: u64) -> Result<(), String> {
    copy(base, to)?;
    let stamp = |v: &Value| json!(format!("{}+s{revision}", v["version"].as_str().unwrap_or_default()));
    let write = |name: &str, text: String| fs::write(to.join(name), text).map_err(|e| format!("{name}: {e}"));

    let mut zones = yaml(&base.join("zones.yaml"))?;
    let mut classes = BTreeSet::new();
    let mut list = Map::new();
    for a in s.cameras.iter().flat_map(|c| &c.areas) {
        let (class, events) = a.kind.class();
        classes.insert(class);
        let open = match a.hours {
            When::Always => &[][..],
            When::Site => &s.site.hours,
            When::Own => &a.open,
        };
        let entered = matches!(a.kind, Kind::Closed | Kind::Watched | Kind::Counted).then_some(["vehicle_entered", "object_entered"]);
        let times: Map<_, _> = events.iter().copied().chain(entered.into_iter().flatten()).map(|e| (e.to_string(), json!(a.seconds))).collect();
        list.insert(
            a.id.clone(),
            json!({"class": class, "open": open, "min_duration_s": times, "alert": a.kind != Kind::Counted, "size": surface(&a.points), "also": a.also}),
        );
    }
    zones["version"] = stamp(&zones);
    zones["timezone"] = json!(s.site.timezone);
    zones["closed_on"] = json!(s.site.closed_on);
    zones["zones"] = list.into();
    write("zones.yaml", zones.to_string())?;

    let mut thresholds = yaml(&base.join("thresholds.yaml"))?;
    thresholds["version"] = stamp(&thresholds);
    thresholds["cooldown_s"] = json!(s.alerts.pause_s);
    write("thresholds.yaml", thresholds.to_string())?;

    // Rules for kinds of areas that nobody drew would be a mistake for the loader.
    let mut events = yaml(&base.join("events.yaml"))?;
    events["version"] = stamp(&events);
    if let Some(rules) = events["rules"].as_array_mut() {
        for r in rules.iter_mut() {
            r["zone_classes"].as_array_mut().into_iter().for_each(|c| c.retain(|c| c.as_str().is_some_and(|c| classes.contains(c))));
        }
        rules.retain(|r| r["zone_classes"].as_array().is_some_and(|c| !c.is_empty()));
    }
    write("events.yaml", events.to_string())?;

    let site = zones["site"].as_str().unwrap_or("main");
    let kg = graph(s, site, revision);
    write("kg.rdf.ttl", kg)?;
    write("about.yaml", serde_json::to_string(&about(s)).expect("plain data"))?;
    let _ = fs::remove_file(to.join("kg.inferred.ttl"));
    Semantics::load(to)?;
    let v = Validator::load(to, policies)?;
    write("kg.inferred.ttl", v.inferred_file())
}

/// The same settings in words, so that questions about cameras and areas have an answer.
fn about(s: &Settings) -> About {
    let camera = |c: &Camera| about::Camera {
        id: c.id.clone(),
        name: c.name.clone(),
        on: c.enabled,
        records: c.record && s.keep.video_days > 0,
        looks_for: c.watch.iter().map(|w| ["people", "vehicles", "animals"][*w as usize].to_string()).chain(c.things.iter().cloned()).collect(),
        areas: c.areas.iter().map(area).collect(),
    };
    fn area(a: &Area) -> about::Area {
        about::Area {
            id: a.id.clone(),
            name: a.name.clone(),
            rule: match a.kind {
                Kind::Closed => "Nobody may be here: an alert",
                Kind::Valuable => "A long stay at valuable goods is an alert",
                Kind::Waiting => "A long stay is an alert",
                Kind::Loading => "A vehicle that waits long is an alert",
                Kind::Watched => "Everybody who comes in is reported",
                Kind::Counted => "Who comes in is only counted, without an alert",
            }
            .into(),
            applies: String::new(),
            seconds: a.seconds,
            also: a.also.iter().map(|a| ["vehicles", "animals", "things"][*a as usize].to_string()).collect(),
        }
    }
    let mut out =
        About { place: s.site.name.clone(), hours: s.site.hours.clone(), closed_on: s.site.closed_on.clone(), cameras: s.cameras.iter().map(camera).collect() };
    for (a, drawn) in out.cameras.iter_mut().flat_map(|c| &mut c.areas).zip(s.cameras.iter().flat_map(|c| &c.areas)) {
        let open = match drawn.hours {
            When::Always => &[][..],
            When::Site => &s.site.hours,
            When::Own => &drawn.open,
        };
        a.applies = if open.is_empty() { "always".into() } else { format!("outside {}", open.join(", ")) };
    }
    out
}

fn graph(s: &Settings, site: &str, revision: u64) -> String {
    let mut out = String::from("# Made by the settings page. Changes in this file are overwritten.\n");
    for (prefix, rest) in [("arv", "ns#"), ("zone", "id/zone/"), ("cam", "id/camera/"), ("site", "id/site/")] {
        out += &format!("@prefix {prefix}: <https://arivien.local/{rest}> .\n");
    }
    out += &format!("@prefix owl: <http://www.w3.org/2002/07/owl#> .\narv:graph owl:versionInfo \"kg-1.2.0+s{revision}\" .\nsite:{site} a arv:Site .\n");
    for c in &s.cameras {
        out += &format!("site:{site} arv:hasCamera cam:{} .\ncam:{} a arv:Camera", c.id, c.id);
        // Where it hangs must be one place. The first area is as good as any.
        if let Some(a) = c.areas.first() {
            out += &format!(" ; arv:hangsIn zone:{}", a.id);
        }
        out += " .\n";
        for (i, a) in c.areas.iter().enumerate() {
            let class: String = a.kind.class().0.split('_').map(|w| w[..1].to_uppercase() + &w[1..]).collect();
            out += &format!("zone:{} a arv:{class}Zone ; arv:locatedIn site:{site} .\n", a.id);
            c.areas[..i].iter().for_each(|b| out += &format!("zone:{} arv:adjacentTo zone:{} .\n", a.id, b.id));
        }
    }
    out
}

/// The model that Frigate brings along calls a truck a car, so it is asked for only when the
/// installer gave Frigate another model.
fn labels(watch: &BTreeSet<Watch>, trucks: bool) -> Vec<&'static str> {
    let of = |w: &Watch| match w {
        Watch::Person => &["person"][..],
        Watch::Vehicle => &["car", "truck", "bus", "motorcycle"],
        Watch::Animal => &["dog", "cat", "bird", "cow", "horse", "sheep"],
    };
    watch.iter().flat_map(of).copied().filter(|l| trucks || *l != "truck").collect()
}

/// At most 1280x720 for the detector, with the same shape and even numbers.
fn detect_size([w, h]: [u32; 2]) -> [u32; 2] {
    let shrink = (f64::from(w) / 1280.0).max(f64::from(h) / 1280.0).max(1.0);
    [w, h].map(|v| ((f64::from(v) / shrink / 2.0).round() as u32).max(8) * 2)
}

/// The file of Frigate. What an installer wrote about hardware in the base file stays.
/// JSON is YAML too, and needs no care about quotes.
pub fn frigate(s: &Settings, base: &Path) -> Result<String, String> {
    let mut f = yaml(base)?;
    f["version"] = json!(FRIGATE_CONFIG);
    let trucks = f["model"].is_object();
    let days = s.keep.video_days;
    f["record"] = json!({"enabled": days > 0, "continuous": {"days": 0}, "motion": {"days": days},
        "alerts": {"retain": {"days": days}}, "detections": {"retain": {"days": days}}});
    f["snapshots"] = json!({"enabled": true, "retain": {"default": s.keep.picture_days}});
    let streams: Map<_, _> = s.cameras.iter().filter(|c| c.enabled).flat_map(streams).collect();
    f["go2rtc"] = json!({ "streams": streams });
    f["cameras"] = s.cameras.iter().map(|c| (c.id.clone(), camera(c, days > 0, trucks))).collect::<Map<_, _>>().into();
    Ok(format!("{FIRST_LINE}{f}"))
}

/// Frigate 0.18 takes a file that begins with `{` for JSON and then fails when areas change.
const FIRST_LINE: &str = "# Made by the settings page. Changes in this file are overwritten.\n";

/// The end of the name of the big stream. Names of cameras never have two of these.
pub const LARGE: &str = "--large";
/// Single pictures carry no time. This takes the time from the clock of the computer; without
/// it the video runs at a wrong speed. Frigate 0.18.4 refuses templates of our own over its
/// API (`go2rtc.ffmpeg.*`, `#input=`), and `async` is one of the words that it allows.
const PICTURES: &str = "#async#video=h264";

/// No browser plays a recording made of single pictures, so this computer makes video of them.
/// A key picture every two seconds, for pieces of ten seconds and quick jumps. Not more than 4
/// Mbit/s: a noisy webcam in a dark room made 9, too much for a slow network.
const RECORD_PICTURES: &str = "-f segment -segment_time 10 -segment_format mp4 -reset_timestamps 1 -strftime 1 -c:v libx264 -preset ultrafast -crf 26 -maxrate 4M -bufsize 8M -pix_fmt yuv420p -force_key_frames expr:gte(t,n_forced*2) -an";

/// A simple camera (many webcams) that sends one picture after the other instead of video.
fn single_pictures(address: &str) -> bool {
    address.starts_with("http") && !address.contains(".m3u8") && !address.contains(".flv")
}

/// Live video for the browser. The camera is asked only while somebody looks. A browser that
/// does not know the format of the camera gets the second source, made by this computer.
fn streams(c: &Camera) -> Vec<(String, Value)> {
    let own = if c.small.is_empty() { &c.address } else { &c.small };
    let first = if single_pictures(own) { format!("ffmpeg:{}{PICTURES}", c.stream(true)) } else { c.stream(true) };
    let mut out = vec![(c.id.clone(), json!([first, format!("ffmpeg:{}#video=h264", c.id)]))];
    if !c.small.is_empty() && !single_pictures(&c.address) {
        out.push((format!("{}{LARGE}", c.id), json!([c.stream(false)])));
    }
    out
}

/// Cameras of which only the areas are different. None: something else changed too, so
/// Frigate must start again.
pub fn only_areas(before: &str, after: &str) -> Option<Vec<(String, Value)>> {
    let [mut a, mut b]: [Value; 2] = [serde_yaml::from_str(before).ok()?, serde_yaml::from_str(after).ok()?];
    let names: Vec<String> = b["cameras"].as_object()?.keys().cloned().collect();
    let mut out = vec![];
    for n in names {
        let (old, new) = (a["cameras"].get_mut(&n)?["zones"].take(), b["cameras"][&n]["zones"].take());
        if old != new {
            out.push((n, new));
        }
    }
    (a == b).then_some(out)
}

fn camera(c: &Camera, record: bool, trucks: bool) -> Value {
    let record = record && c.record;
    let input = |small: bool, roles: &[&str]| {
        let path = c.stream(small);
        let mut i = json!({"path": path, "roles": roles});
        let address = if small { &c.small } else { &c.address };
        if single_pictures(address) {
            i["input_args"] = json!("preset-http-mjpeg-generic");
        }
        i
    };
    let inputs = match (c.small.is_empty(), record) {
        (true, true) => vec![input(false, &["detect", "record"])],
        (true, false) => vec![input(false, &["detect"])],
        (false, true) => vec![input(true, &["detect"]), input(false, &["record"])],
        (false, false) => vec![input(true, &["detect"])],
    };
    let mut detect = json!({"enabled": true, "fps": 5});
    if let Some(size) = c.size {
        let [w, h] = detect_size(size);
        detect["width"] = json!(w);
        detect["height"] = json!(h);
    }
    let zones: Map<_, _> = c.areas.iter().map(|a| (a.id.clone(), json!({"friendly_name": a.name, "coordinates": corners(a)}))).collect();
    let mut ffmpeg = json!({"inputs": inputs});
    if record && single_pictures(&c.address) {
        ffmpeg["output_args"] = json!({"record": RECORD_PICTURES});
    }
    json!({"enabled": c.enabled, "friendly_name": c.name, "ffmpeg": ffmpeg, "detect": detect, "record": {"enabled": record},
        "objects": {"track": labels(&c.watch, trucks).into_iter().chain(c.things.iter().map(String::as_str)).collect::<Vec<_>>()}, "zones": zones})
}

/// A person whose legs are cut off by the picture has the feet at 0.998 or so. Nobody draws to
/// the last line by hand, so a corner this near to the lower edge means the edge.
const LOWER_EDGE: f64 = 0.97;

fn corners(a: &Area) -> String {
    let down: Vec<[f64; 2]> = a.points.iter().map(|&[x, y]| [x, if y >= LOWER_EDGE { 1.0 } else { y }]).collect();
    // A flat strip along the edge would lose its height: that one stays as it is drawn.
    let points = if surface(&down) < surface(&a.points) { &a.points } else { &down };
    points.iter().flatten().map(f64::to_string).collect::<Vec<_>>().join(",")
}

/// A site that was set up with files until now: its cameras and areas, for the screen.
pub fn import(base: &Path, frigate: &Path) -> Result<Settings, String> {
    let (zones, f) = (yaml(&base.join("zones.yaml"))?, yaml(frigate)?);
    let (thresholds, events) = (yaml(&base.join("thresholds.yaml"))?, yaml(&base.join("events.yaml"))?);
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let texts = |v: &Value| v.as_array().into_iter().flatten().map(text).collect::<Vec<_>>();
    let title = |id: &str| {
        let s = id.replace(['_', '-'], " ");
        s[..1].to_uppercase() + &s[1..]
    };
    let mut s = Settings { site: Site { timezone: text(&zones["timezone"]), closed_on: texts(&zones["closed_on"]), ..Site::default() }, ..Settings::default() };
    s.alerts.pause_s = thresholds["cooldown_s"].as_f64().unwrap_or(30.0);
    s.keep.video_days = if f["record"]["enabled"] == true { f["record"]["motion"]["days"].as_u64().unwrap_or(3) as u32 } else { 0 };
    s.keep.picture_days = f["snapshots"]["retain"]["default"].as_u64().unwrap_or(7) as u32;
    for (id, c) in f["cameras"].as_object().into_iter().flatten().filter(|(_, c)| c["enabled"] != false) {
        let inputs = || c["ffmpeg"]["inputs"].as_array().into_iter().flatten();
        let with = |role: &str| inputs().find(|i| texts(&i["roles"]).iter().any(|r| r == role)).map(|i| text(&i["path"]));
        let small = with("detect").unwrap_or_default();
        let main = with("record").unwrap_or_else(|| small.clone());
        let track = if c["objects"]["track"].is_array() { texts(&c["objects"]["track"]) } else { texts(&f["objects"]["track"]) };
        let kinds = [Watch::Person, Watch::Vehicle, Watch::Animal].into_iter();
        let size = c["detect"]["width"].as_u64().zip(c["detect"]["height"].as_u64()).map(|(w, h)| [w as u32, h as u32]);
        let areas = c["zones"].as_object().into_iter().flatten().filter_map(|(zone, z)| {
            let known = &zones["zones"][zone];
            let class = known["class"].as_str()?;
            let kind = Kind::from_class(class, known["alert"] != false);
            let numbers: Vec<f64> = z["coordinates"].as_str()?.split(',').filter_map(|n| n.trim().parse().ok()).collect();
            let event = kind.class().1[0];
            let rule = events["rules"].as_array().into_iter().flatten().find(|r| r["event_type"] == event).and_then(|r| r["min_duration_s"].as_f64());
            let seconds = known["min_duration_s"][event].as_f64().or(rule).or(thresholds["min_duration_s"].as_f64()).unwrap_or(5.0).max(5.0);
            let open = texts(&known["open"]);
            let hours = if open.is_empty() { When::Always } else { When::Own };
            Some(Area { id: zone.clone(), name: title(zone), kind, points: numbers.as_chunks::<2>().0.to_vec(), hours, open, seconds, also: BTreeSet::new() })
        });
        s.cameras.push(Camera {
            id: id.clone(),
            name: title(id),
            small: if small == main { String::new() } else { small },
            address: main,
            enabled: true,
            record: with("record").is_some(),
            watch: kinds.filter(|k| labels(&[*k].into(), true).iter().any(|l| track.iter().any(|t| t == l))).collect(),
            size,
            areas: areas.collect(),
            ..Camera::default()
        });
    }
    s.complete(&Settings::default());
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{tests::example, Also};
    use event_store::EventType;
    use std::path::PathBuf;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn rendered(s: &Settings) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        semantics(s, &root().join("semantics"), &root().join("policies"), dir.path(), 7).unwrap();
        dir
    }

    #[test]
    fn the_real_loader_takes_the_rules_and_judges_by_them() {
        let dir = rendered(&example());
        let s = Semantics::load(dir.path()).unwrap();
        assert!(s.version().starts_with("zones-1.2.0+s7;"), "{}", s.version());
        let at = |t: &str| t.parse::<event_store::semantics::Moment>().unwrap().timestamp() as f64;
        let seen = |zone: &str, seconds: f64, t: &str| s.classify("person", &[zone.into()], seconds, at(t));
        let night = "2026-12-22T23:30:00+05:30";
        assert!(seen("staff_only", 9.0, night).reached && !seen("staff_only", 7.0, night).reached);
        assert_eq!(seen("staff_only", 60.0, "2026-12-22T15:00:00+05:30").event_type, EventType::PersonPresence);
        assert_eq!(seen("staff_only", 60.0, "2027-01-26T15:00:00+05:30").event_type, EventType::UnauthorizedPresence, "a holiday");
        assert_eq!(seen("entrance", 6.0, night).event_type, EventType::PersonEntered);
        assert!(!s.alerts_wanted("entrance") && s.alerts_wanted("staff_only"));
    }

    #[test]
    fn every_kind_of_area_and_a_site_without_cameras_load() {
        let mut s = example();
        for (i, kind) in [Kind::Valuable, Kind::Waiting, Kind::Loading, Kind::Watched].into_iter().enumerate() {
            s.cameras[1].areas.push(Area {
                id: format!("a{i}"),
                name: format!("a{i}"),
                kind,
                points: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
                hours: When::Always,
                open: vec![],
                seconds: 9.0,
                also: [Also::Animal, Also::Thing].into(),
            });
        }
        rendered(&s);
        rendered(&Settings::default());
    }

    #[test]
    fn frigate_gets_two_streams_areas_and_the_hardware_of_the_installer() {
        let f: Value = serde_yaml::from_str(&frigate(&example(), &root().join("configs/frigate/config.yml")).unwrap()).unwrap();
        assert!(f["detectors"]["cpu1"].is_object() && f["mqtt"]["host"] == "mosquitto" && f["cameras"]["dock"].is_null());
        let door = &f["cameras"]["back_door"];
        assert_eq!(door["ffmpeg"]["inputs"][0], json!({"path": "rtsp://admin:p%40ss%7B1@192.168.1.20:554/Streaming/Channels/102", "roles": ["detect"]}));
        assert_eq!(door["ffmpeg"]["inputs"][1]["roles"], json!(["record"]));
        assert_eq!(door["zones"]["staff_only"]["coordinates"], "0,0,0.5,0,0.5,1,0,1");
        let other = &f["cameras"]["camera_2"];
        assert_eq!((&other["ffmpeg"]["inputs"][0]["input_args"], &other["record"]["enabled"]), (&json!("preset-http-mjpeg-generic"), &json!(false)));
        assert_eq!(other["objects"]["track"], json!(["dog", "cat", "bird", "cow", "horse", "sheep"]));
        // Live video: from the camera itself, or made here when the camera sends only pictures.
        let live = &f["go2rtc"]["streams"];
        assert_eq!(live["back_door"][0], "rtsp://admin:p%40ss%7B1@192.168.1.20:554/Streaming/Channels/102");
        assert_eq!(live["back_door--large"], json!(["rtsp://admin:p%40ss%7B1@192.168.1.20:554/Streaming/Channels/101"]));
        assert_eq!(live["camera_2"][0], "ffmpeg:http://192.168.1.30/video#async#video=h264");
        assert_eq!((detect_size([3840, 2160]), detect_size([640, 480]), detect_size([1080, 1920])), ([1280, 720], [640, 480], [720, 1280]));
    }

    #[test]
    fn single_pictures_are_recorded_as_video() {
        let mut s = example();
        s.cameras[1].record = true;
        let text = frigate(&s, &root().join("configs/frigate/config.yml")).unwrap();
        assert!(!text.starts_with('{'), "Frigate would take it for JSON");
        let f: Value = serde_yaml::from_str(&text).unwrap();
        assert!(f["cameras"]["camera_2"]["ffmpeg"]["output_args"]["record"].as_str().unwrap().contains("libx264 -preset ultrafast -crf 26 -maxrate 4M"));
        assert!(f["cameras"]["back_door"]["ffmpeg"]["output_args"].is_null());
    }

    #[test]
    fn a_change_of_areas_needs_no_new_start() {
        let base = root().join("configs/frigate/config.yml");
        let made = |change: &dyn Fn(&mut Settings)| {
            let mut s = example();
            change(&mut s);
            frigate(&s, &base).unwrap()
        };
        let before = made(&|_| {});
        let moved = only_areas(&before, &made(&|s| s.cameras[0].areas[0].points[0] = [0.1, 0.1])).unwrap();
        assert_eq!((moved.len(), moved[0].0.as_str()), (1, "back_door"));
        assert_eq!(only_areas(&before, &made(&|s| s.cameras[0].areas.clear())).unwrap(), [("back_door".to_string(), json!({}))]);
        assert!(only_areas(&before, &made(&|s| s.cameras[0].record = false)).is_none());
        assert!(only_areas(&before, &made(&|s| drop(s.cameras.pop()))).is_none());
    }

    #[test]
    fn what_else_counts_in_an_area_is_reported() {
        let mut s = example();
        s.cameras[0].areas[0].also = [Also::Animal].into();
        s.cameras[0].things = ["bottle".into()].into();
        assert!(s.problems().is_empty());
        let rules = Semantics::load(rendered(&s).path()).unwrap();
        let night = "2026-12-22T23:30:00+05:30".parse::<event_store::semantics::Moment>().unwrap().timestamp() as f64;
        let seen = |label: &str, seconds: f64| rules.classify(label, &["staff_only".into()], seconds, night);
        assert!(seen("dog", 9.0).reached && !seen("dog", 7.0).reached);
        assert_eq!((seen("dog", 9.0).event_type, seen("bottle", 9.0).event_type), (EventType::ObjectEntered, EventType::Unclassified));
        // Every word on the page is in the glossary.
        assert!(crate::model::THINGS.iter().all(|t| rules.glossary.resolve(t).is_some_and(|c| rules.glossary.is_a(c, "Thing"))));
        s.cameras[0].things.insert("unicorn".into());
        assert_eq!(s.problems()[0].field, "cameras.0.things");
    }

    #[test]
    fn a_site_made_with_files_can_be_opened_on_the_screen() {
        let s = import(&root().join("semantics"), &root().join("configs/frigate/webcam.yml")).unwrap();
        assert_eq!((s.cameras.len(), s.cameras[0].id.as_str(), s.keep.video_days), (1, "webcam", 0));
        let a = &s.cameras[0].areas[0];
        assert_eq!((a.id.as_str(), a.name.as_str(), a.kind, a.points.len(), a.seconds), ("after_hours", "After hours", Kind::Closed, 4, 5.0));
        // The example camera is switched off, so a new site starts empty.
        assert!(import(&root().join("semantics"), &root().join("configs/frigate/config.yml")).unwrap().cameras.is_empty());
    }

    /// The list of Frigate 0.18.4, in config/camera/ffmpeg safety: other words are refused over its API.
    #[test]
    fn frigate_accepts_the_streams_over_its_api() {
        let allowed = ["video", "audio", "hardware", "width", "height", "rotate", "bitrate", "timeout", "async"];
        let f: Value = serde_yaml::from_str(&frigate(&example(), &root().join("configs/frigate/config.yml")).unwrap()).unwrap();
        assert_eq!(f["go2rtc"].as_object().unwrap().keys().collect::<Vec<_>>(), ["streams"], "no templates of our own");
        let sources: Vec<String> =
            f["go2rtc"]["streams"].as_object().unwrap().values().flat_map(|s| s.as_array().unwrap()).map(|s| s.as_str().unwrap().into()).collect();
        assert!(sources.len() > 3);
        for s in sources.iter().filter(|s| s.starts_with("ffmpeg:")) {
            assert!(s.split('#').skip(1).all(|p| allowed.contains(&p.split('=').next().unwrap())), "{s}");
        }
        assert!(!sources.iter().any(|s| s.starts_with("exec:") || s.starts_with("echo:") || s.contains("#input=")));
    }

    #[test]
    fn a_corner_near_the_lower_edge_means_the_edge() {
        let area = |points: &[[f64; 2]]| {
            let mut a = example().cameras[0].areas[0].clone();
            a.points = points.to_vec();
            corners(&a)
        };
        assert_eq!(area(&[[0.1, 0.5], [0.9, 0.5], [0.9, 0.985], [0.1, 0.971]]), "0.1,0.5,0.9,0.5,0.9,1,0.1,1");
        assert_eq!(area(&[[0.1, 0.5], [0.9, 0.5], [0.9, 0.96], [0.1, 0.9]]), "0.1,0.5,0.9,0.5,0.9,0.96,0.1,0.9", "well above the edge it stays");
        assert_eq!(area(&[[0.0, 0.01], [0.99, 0.01], [0.99, 0.5]]), "0,0.01,0.99,0.01,0.99,0.5", "the other edges stay");
        let flat = "0,0.975,1,0.975,1,0.99,0,0.99";
        assert_eq!(area(&[[0.0, 0.975], [1.0, 0.975], [1.0, 0.99], [0.0, 0.99]]), flat, "a flat strip keeps its height");
    }

    #[test]
    fn the_page_ask_learns_names_and_rules_but_no_address() {
        let mut s = example();
        s.cameras[0].name = "Back entrance".into();
        let dir = rendered(&s);
        let text = std::fs::read_to_string(dir.path().join("about.yaml")).unwrap();
        for private in ["192.168", "rtsp", "p@ss", "p%40ss", "admin", "password"] {
            assert!(!text.contains(private), "{private} in {text}");
        }
        let about = Semantics::load(dir.path()).unwrap().about;
        assert_eq!((about.name("back_door"), about.name("nothing")), (Some("Back entrance"), None));
        let staff = about.areas().find(|(_, a)| a.id == "staff_only").unwrap().1;
        assert!(staff.rule.contains("Nobody") && staff.applies.starts_with("outside ") && staff.seconds == 8.0, "{staff:?}");
    }
}
