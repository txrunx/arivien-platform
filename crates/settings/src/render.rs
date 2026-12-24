//! From the settings of the customer to the files that the services read.

use crate::model::{Area, Camera, Kind, Settings, Site, Watch, When};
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
        let times: Map<_, _> = events.iter().map(|e| (e.to_string(), json!(a.seconds))).collect();
        list.insert(
            a.id.clone(),
            json!({"class": class, "open": open, "min_duration_s": times, "alert": a.kind != Kind::Counted, "size": crate::model::surface(&a.points)}),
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
    let _ = fs::remove_file(to.join("kg.inferred.ttl"));
    Semantics::load(to)?;
    let v = Validator::load(to, policies)?;
    write("kg.inferred.ttl", v.inferred_file())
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

fn labels(watch: &BTreeSet<Watch>) -> Vec<&'static str> {
    let of = |w: &Watch| match w {
        Watch::Person => &["person"][..],
        Watch::Vehicle => &["car", "truck", "bus", "motorcycle"],
        Watch::Animal => &["dog", "cat", "bird"],
    };
    watch.iter().flat_map(of).copied().collect()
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
    let days = s.keep.video_days;
    f["record"] = json!({"enabled": days > 0, "continuous": {"days": 0}, "motion": {"days": days},
        "alerts": {"retain": {"days": days}}, "detections": {"retain": {"days": days}}});
    f["snapshots"] = json!({"enabled": true, "retain": {"default": s.keep.picture_days}});
    f["cameras"] = s.cameras.iter().map(|c| (c.id.clone(), camera(c, days > 0))).collect::<Map<_, _>>().into();
    Ok(f.to_string())
}

fn camera(c: &Camera, record: bool) -> Value {
    let record = record && c.record;
    let input = |small: bool, roles: &[&str]| {
        let path = c.stream(small);
        let mut i = json!({"path": path, "roles": roles});
        let address = if small { &c.small } else { &c.address };
        if address.starts_with("http") && !address.contains(".m3u8") && !address.contains(".flv") {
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
    json!({"enabled": c.enabled, "friendly_name": c.name, "ffmpeg": {"inputs": inputs}, "detect": detect, "record": {"enabled": record},
        "objects": {"track": labels(&c.watch)}, "zones": zones})
}

fn corners(a: &Area) -> String {
    a.points.iter().flatten().map(f64::to_string).collect::<Vec<_>>().join(",")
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
            Some(Area { id: zone.clone(), name: title(zone), kind, points: numbers.chunks_exact(2).map(|p| [p[0], p[1]]).collect(), hours, open, seconds })
        });
        s.cameras.push(Camera {
            id: id.clone(),
            name: title(id),
            small: if small == main { String::new() } else { small },
            address: main,
            enabled: true,
            record: with("record").is_some(),
            watch: kinds.filter(|k| labels(&[*k].into()).iter().any(|l| track.iter().any(|t| t == l))).collect(),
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
    use crate::model::tests::example;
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
            });
        }
        rendered(&s);
        rendered(&Settings::default());
    }

    #[test]
    fn frigate_gets_two_streams_areas_and_the_hardware_of_the_installer() {
        let f: Value = serde_json::from_str(&frigate(&example(), &root().join("configs/frigate/config.yml")).unwrap()).unwrap();
        assert!(f["detectors"]["cpu1"].is_object() && f["mqtt"]["host"] == "mosquitto" && f["cameras"]["dock"].is_null());
        let door = &f["cameras"]["back_door"];
        assert_eq!(door["ffmpeg"]["inputs"][0], json!({"path": "rtsp://admin:p%40ss%7B1@192.168.1.20:554/Streaming/Channels/102", "roles": ["detect"]}));
        assert_eq!(door["ffmpeg"]["inputs"][1]["roles"], json!(["record"]));
        assert_eq!(door["zones"]["staff_only"]["coordinates"], "0,0,0.5,0,0.5,1,0,1");
        let other = &f["cameras"]["camera_2"];
        assert_eq!((&other["ffmpeg"]["inputs"][0]["input_args"], &other["record"]["enabled"]), (&json!("preset-http-mjpeg-generic"), &json!(false)));
        assert_eq!(other["objects"]["track"], json!(["dog", "cat", "bird"]));
        assert_eq!((detect_size([3840, 2160]), detect_size([640, 480]), detect_size([1080, 1920])), ([1280, 720], [640, 480], [720, 1280]));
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
}
