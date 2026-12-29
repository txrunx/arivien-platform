//! Semantic layer: governed business definitions, loaded from versioned YAML.

use crate::about::About;
use crate::glossary::Glossary;
use crate::EventType;
use chrono::{Datelike, NaiveDate, NaiveTime, Weekday};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Zones {
    version: String,
    site: String,
    timezone: chrono_tz::Tz,
    #[serde(default)]
    closed_on: Vec<NaiveDate>,
    zones: BTreeMap<String, Zone>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Zone {
    class: String,
    /// "mon-sat 09:00-21:00". In these hours the zone is open and no rule applies.
    #[serde(default)]
    open: Vec<Hours>,
    /// Another time than the one of the rule, for this zone only.
    #[serde(default)]
    min_duration_s: BTreeMap<EventType, f64>,
    /// false = what happens here is stored and counted, and nobody gets an alert.
    #[serde(default = "yes")]
    alert: bool,
    /// Part of the picture that it covers, 0 to 1. Of two zones that lie over each other the
    /// smaller one says more about the place.
    #[serde(default = "whole")]
    size: f64,
    /// Words of the glossary that count here too, for the rules with `if_asked`.
    #[serde(default)]
    also: Vec<String>,
}

fn whole() -> f64 {
    1.0
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "String")]
struct Hours {
    days: Vec<Weekday>,
    from: NaiveTime,
    to: NaiveTime,
}

impl TryFrom<String> for Hours {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let bad = || format!("opening hours must look like \"mon-fri 09:00-18:00\", not {text:?}");
        let (days, times) = text.trim().split_once(' ').ok_or_else(bad)?;
        let day = |d: &str| d.parse::<Weekday>().map_err(|_| bad());
        let days = match days.split_once('-') {
            None => vec![day(days)?],
            Some((a, b)) => {
                let (mut d, last) = (day(a)?, day(b)?);
                let mut all = vec![d];
                while d != last {
                    d = d.succ();
                    all.push(d);
                }
                all
            }
        };
        let (from, to) = times.trim().split_once('-').ok_or_else(bad)?;
        let time = |t: &str| NaiveTime::parse_from_str(t, "%H:%M").map_err(|_| bad());
        Ok(Self { days, from: time(from)?, to: time(to)? })
    }
}

pub type Moment = chrono::DateTime<chrono::FixedOffset>;

/// "mon-sat 09:00-21:00"
pub fn good_hours(text: &str) -> Result<(), String> {
    Hours::try_from(text.to_string()).map(|_| ())
}

/// "2026-12-25"
pub fn good_day(text: &str) -> bool {
    text.parse::<NaiveDate>().is_ok()
}

impl Hours {
    /// 22:00-06:00 belongs to the day on which it starts.
    fn contain(&self, day: Weekday, time: NaiveTime) -> bool {
        if self.from < self.to {
            self.days.contains(&day) && time >= self.from && time < self.to
        } else {
            self.days.contains(&day) && time >= self.from || self.days.contains(&day.pred()) && time < self.to
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Thresholds {
    version: String,
    min_duration_s: f64,
    min_score: f64,
    #[serde(default)]
    min_score_by_event: BTreeMap<EventType, f64>,
    #[serde(default)]
    cooldown_s: f64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Events {
    version: String,
    rules: Vec<Rule>,
    actionable: BTreeSet<EventType>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    event_type: EventType,
    labels: Vec<String>,
    zone_classes: Vec<String>,
    min_duration_s: Option<f64>,
    /// Applies only in zones whose `also` names the label.
    #[serde(default)]
    if_asked: bool,
}

#[derive(Clone, Debug)]
pub struct Semantics {
    zones: Zones,
    thresholds: Thresholds,
    events: Events,
    pub glossary: Glossary,
    /// Empty while the site is set up with files.
    pub about: About,
}

/// What an object is so far. `reached` says whether it lasted long enough.
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub event_type: EventType,
    pub zone: Option<String>,
    pub reached: bool,
}

impl Semantics {
    pub fn load(dir: impl AsRef<Path>) -> Result<Self, String> {
        fn read<T: for<'a> Deserialize<'a>>(dir: &Path, file: &str) -> Result<T, String> {
            let text = std::fs::read_to_string(dir.join(file)).map_err(|e| format!("{file}: {e}"))?;
            serde_yaml::from_str(&text).map_err(|e| format!("{file}: {e}"))
        }
        // Follows the link "current" once, so that all files are from the same settings.
        let dir = &dir.as_ref().canonicalize().map_err(|e| format!("{}: {e}", dir.as_ref().display()))?;
        let mut s = Self {
            zones: read(dir, "zones.yaml")?,
            thresholds: read(dir, "thresholds.yaml")?,
            events: read(dir, "events.yaml")?,
            glossary: Glossary::load(dir.join("glossary.ttl"))?,
            about: if dir.join("about.yaml").exists() { read(dir, "about.yaml")? } else { About::default() },
        };
        // MIN_DURATION_S overrides the file for a test; the version then says so.
        if let Ok(v) = std::env::var("MIN_DURATION_S").map(|v| v.trim().to_string()) {
            if !v.is_empty() {
                s.thresholds.min_duration_s = v.parse().map_err(|_| format!("MIN_DURATION_S is not a number: {v:?}"))?;
                s.thresholds.version += &format!("+min_duration_s={v}");
            }
        }
        s.check()?;
        Ok(s)
    }

    fn check(&self) -> Result<(), String> {
        for (file, v) in [("zones", &self.zones.version), ("thresholds", &self.thresholds.version), ("events", &self.events.version)] {
            if v.trim().is_empty() {
                return Err(format!("{file}.yaml: version is empty"));
            }
        }
        let classes: BTreeSet<_> = self.zones.zones.values().map(|z| &z.class).collect();
        for r in &self.events.rules {
            if let Some(c) = r.zone_classes.iter().find(|c| !classes.contains(c)) {
                return Err(format!("events.yaml: no zone has the class {c:?}"));
            }
            if let Some(l) = r.labels.iter().find(|l| self.glossary.resolve(l).is_none()) {
                return Err(format!("events.yaml: the label {l:?} is not in glossary.ttl"));
            }
        }
        if let Some(word) = self.zones.zones.values().flat_map(|z| &z.also).find(|w| self.glossary.resolve(w).is_none()) {
            return Err(format!("zones.yaml: {word:?} is not in glossary.ttl"));
        }
        let t = &self.thresholds;
        if !std::iter::once(&t.min_score).chain(t.min_score_by_event.values()).all(|s| (0.0..=1.0).contains(s)) {
            return Err("thresholds.yaml: scores must be between 0 and 1".into());
        }
        let positive = |v: f64| v.is_finite() && v >= 0.0;
        if !positive(t.min_duration_s)
            || !positive(t.cooldown_s)
            || !self.events.rules.iter().filter_map(|r| r.min_duration_s).all(positive)
            || !self.zones.zones.values().flat_map(|z| z.min_duration_s.values().copied()).all(positive)
        {
            return Err("durations must be 0 or more".into());
        }
        Ok(())
    }

    /// Written into every event, decision and alert.
    pub fn version(&self) -> String {
        format!("{};{};{};{}", self.zones.version, self.thresholds.version, self.events.version, self.glossary.version)
    }

    pub fn known_zone(&self, zone: &str) -> bool {
        self.zones.zones.contains_key(zone)
    }

    /// Zone name and class, as in the file.
    pub fn zones(&self) -> impl Iterator<Item = (&str, &str)> {
        self.zones.zones.iter().map(|(name, z)| (name.as_str(), z.class.as_str()))
    }

    pub fn site(&self) -> &str {
        &self.zones.site
    }

    pub fn timezone(&self) -> chrono_tz::Tz {
        self.zones.timezone
    }

    fn is_open(&self, zone: &Zone, at: f64) -> bool {
        if zone.open.is_empty() {
            return false;
        }
        let Some(t) = chrono::DateTime::from_timestamp(at as i64, 0) else { return false };
        let t = t.with_timezone(&self.zones.timezone);
        !self.zones.closed_on.contains(&t.date_naive()) && zone.open.iter().any(|h| h.contain(t.weekday(), t.time()))
    }

    /// Is this zone inside its opening hours, so that its rule has a pause?
    pub fn paused(&self, zone: &str, at: f64) -> bool {
        self.zones.zones.get(zone).is_some_and(|z| self.is_open(z, at))
    }

    pub fn actionable(&self, t: EventType) -> bool {
        self.events.actionable.contains(&t)
    }

    pub fn min_score(&self, t: EventType) -> f64 {
        *self.thresholds.min_score_by_event.get(&t).unwrap_or(&self.thresholds.min_score)
    }

    /// One alert of a kind for each place in this time. 0 = every event on its own.
    pub fn cooldown(&self) -> f64 {
        self.thresholds.cooldown_s
    }

    pub fn min_duration(&self, t: EventType, zone: Option<&str>) -> f64 {
        let rule = self.events.rules.iter().find(|r| r.event_type == t).and_then(|r| r.min_duration_s);
        let here = zone.and_then(|z| self.zones.zones.get(z)).and_then(|z| z.min_duration_s.get(&t).copied());
        here.or(rule).unwrap_or(self.thresholds.min_duration_s)
    }

    /// Does anybody want to hear about this place, or is it only counted?
    pub fn alerts_wanted(&self, zone: &str) -> bool {
        self.zones.zones.get(zone).is_none_or(|z| z.alert)
    }

    /// `at` is the moment of the look, for the opening hours.
    pub fn classify(&self, label: &str, zones: &[String], duration_s: f64, at: f64) -> Match {
        let concept = self.glossary.resolve(label);
        let means = |word: &String| concept.zip(self.glossary.resolve(word)).is_some_and(|(c, wanted)| self.glossary.is_a(c, wanted));
        let mut waiting = None;
        for r in self.events.rules.iter().filter(|r| r.labels.iter().any(means)) {
            let known = zones.iter().filter_map(|name| Some((name, self.zones.zones.get(name)?)));
            let asked = |z: &Zone| !r.if_asked || z.also.iter().any(means);
            let hits = known.filter(|(_, z)| r.zone_classes.contains(&z.class) && asked(z) && !self.is_open(z, at));
            let reached = |name: &str| duration_s >= self.min_duration(r.event_type, Some(name));
            // One that already counts, then one that alerts, then the smallest.
            let order = |(name, z): &(&String, &Zone)| (!reached(name), !z.alert, z.size);
            let best = hits.min_by(|a, b| order(a).partial_cmp(&order(b)).unwrap_or(std::cmp::Ordering::Equal));
            let Some((zone, _)) = best else { continue };
            let m = Match { event_type: r.event_type, zone: Some(zone.clone()), reached: reached(zone) };
            if m.reached {
                return m;
            }
            waiting.get_or_insert(m);
        }
        // Too short for anything: say what it might have become. Long enough, but
        // not for its rule: just a person or an object.
        match waiting {
            Some(m) if duration_s < self.thresholds.min_duration_s => m,
            _ => Match {
                event_type: if concept == Some("Person") { EventType::PersonPresence } else { EventType::Unclassified },
                zone: zones.iter().find(|z| self.known_zone(z)).or(zones.first()).cloned(),
                reached: false,
            },
        }
    }

    /// What people call this camera or area
    pub fn called(&self, id: &str) -> String {
        self.about.name(id).map_or_else(|| id.replace('_', " "), String::from)
    }

    /// The area where a person is reported soonest, with an alert that waits for an answer, and
    /// after how many seconds. None when no such area is drawn, or all of them are open now.
    pub fn closed_area(&self, at: f64) -> Option<(&str, f64)> {
        let t = EventType::UnauthorizedPresence;
        let closed = self.zones.zones.iter().filter(|(_, z)| z.class == "restricted" && z.alert && !self.is_open(z, at));
        closed.map(|(name, _)| (name.as_str(), self.min_duration(t, Some(name)))).min_by(|a, b| a.1.total_cmp(&b.1))
    }

    pub fn enough_evidence(&self, duration_s: f64) -> bool {
        duration_s >= self.thresholds.min_duration_s
    }
}

/// Ends this service when the settings page puts other settings in place. Docker starts it
/// again with the new ones, so no service runs with a mixture of old and new.
pub fn restart_on_change(service: &'static str, dir: String) {
    let place = move || std::fs::canonicalize(&dir).ok();
    let started_with = place();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
        if place().is_some_and(|p| Some(p) != started_with) {
            crate::telemetry::log(service, "info", "new settings, starting again", serde_json::json!({}));
            std::process::exit(0);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../semantics");

    fn copy_with(file: &str, from: &str, to: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for f in ["zones.yaml", "thresholds.yaml", "events.yaml", "glossary.ttl"] {
            let text = std::fs::read_to_string(Path::new(DIR).join(f)).unwrap();
            assert!(f != file || text.contains(from));
            std::fs::write(dir.path().join(f), if f == file { text.replace(from, to) } else { text }).unwrap();
        }
        dir
    }

    #[test]
    fn a_zone_can_have_its_own_time_and_can_be_counted_only() {
        let dir = copy_with(
            "zones.yaml",
            "stock_room: { class: restricted }",
            "stock_room: { class: restricted, alert: false, min_duration_s: { unauthorized_presence: 20 } }",
        );
        let s = Semantics::load(dir.path()).unwrap();
        let reached = |zone: &str| s.classify("person", &[zone.into()], 10.0, 0.0).reached;
        assert!(reached("after_hours") && !reached("stock_room"));
        assert_eq!(s.min_duration(EventType::UnauthorizedPresence, Some("stock_room")), 20.0);
        assert!(s.alerts_wanted("after_hours") && !s.alerts_wanted("stock_room"));
    }

    #[test]
    fn an_area_that_reports_tells_people_and_vehicles_apart() {
        let s = Semantics::load(DIR).unwrap();
        let kind = |label: &str| s.classify(label, &["parking".into()], 6.0, 0.0).event_type;
        assert_eq!((kind("person"), kind("truck"), kind("motorcycle")), (EventType::PersonEntered, EventType::VehicleEntered, EventType::VehicleEntered));
        // A closed area that the same person stands in counts first.
        assert_eq!(s.classify("person", &["parking".into(), "after_hours".into()], 6.0, 0.0).event_type, EventType::UnauthorizedPresence);
    }

    #[test]
    fn animals_and_things_count_only_where_somebody_asked_for_them() {
        let dir = copy_with("zones.yaml", "stock_room: { class: restricted }", "stock_room: { class: restricted, also: [animal, bottle] }");
        let s = Semantics::load(dir.path()).unwrap();
        let kind = |label: &str, zone: &str| s.classify(label, &[zone.into()], 6.0, 0.0).event_type;
        assert_eq!((kind("dog", "stock_room"), kind("bottle", "stock_room")), (EventType::ObjectEntered, EventType::ObjectEntered));
        assert_eq!(
            (kind("dog", "after_hours"), kind("cup", "stock_room"), kind("truck", "stock_room")),
            (EventType::Unclassified, EventType::Unclassified, EventType::Unclassified)
        );
        assert_eq!(kind("person", "stock_room"), EventType::UnauthorizedPresence);
        assert!(Semantics::load(copy_with("zones.yaml", "{ class: high_value }", "{ class: high_value, also: [unicorn] }").path()).is_err());
    }

    #[test]
    fn of_two_areas_over_each_other_the_smaller_one_is_named() {
        let dir = copy_with("zones.yaml", "stock_room: { class: restricted", "stock_room: { size: 0.2, class: restricted");
        let s = Semantics::load(dir.path()).unwrap();
        let both = ["after_hours".into(), "stock_room".into()];
        assert_eq!(s.classify("person", &both, 9.0, 0.0).zone.as_deref(), Some("stock_room"));
        assert_eq!(s.classify("person", &both[..1], 9.0, 0.0).zone.as_deref(), Some("after_hours"));
    }

    #[test]
    fn a_new_version_stamp_is_reported() {
        let dir = copy_with("thresholds.yaml", "thresholds-1.1.0", "thresholds-1.2.0");
        assert!(Semantics::load(dir.path()).unwrap().version().contains("thresholds-1.2.0"));
    }

    #[test]
    fn mistakes_in_the_files_are_refused() {
        for (file, from, to) in [
            ("thresholds.yaml", "min_score: 0.60", "min_score: 60"),
            ("thresholds.yaml", "min_score: 0.60", "min_scor: 0.60"),
            ("events.yaml", "[restricted]", "[restrictd]"),
            ("zones.yaml", "zones-1.2.0", ""),
            ("zones.yaml", "mon-sat 09:00", "mon-sat 9 o'clock"),
            ("zones.yaml", "Asia/Kolkata", "Asia/Kolkatta"),
            ("events.yaml", "[vehicle]", "[vehicel]"),
        ] {
            assert!(Semantics::load(copy_with(file, from, to).path()).is_err(), "{to}");
        }
    }

    #[test]
    fn a_short_stay_in_the_public_area_is_not_loitering() {
        let s = Semantics::load(DIR).unwrap();
        assert_eq!(s.classify("person", &["entrance".into()], 30.0, 0.0).event_type, EventType::PersonPresence);
        assert_eq!(s.classify("person", &["entrance".into()], 130.0, 0.0).event_type, EventType::Loitering);
    }
    fn at(text: &str) -> f64 {
        chrono::DateTime::parse_from_rfc3339(text).unwrap().timestamp() as f64
    }

    #[test]
    fn a_shop_is_closed_only_outside_its_hours() {
        let s = Semantics::load(DIR).unwrap();
        let kind = |t: &str| s.classify("person", &["shop_floor".into()], 6.0, at(t)).event_type;
        assert_eq!(kind("2026-12-22T14:00:00+05:30"), EventType::PersonPresence); // Tuesday
        assert_eq!(kind("2026-12-22T21:00:00+05:30"), EventType::UnauthorizedPresence);
        assert_eq!(kind("2026-12-20T14:00:00+05:30"), EventType::UnauthorizedPresence);
        // Sunday
    }

    #[test]
    fn a_holiday_has_no_opening_hours() {
        let s = Semantics::load(copy_with("zones.yaml", "closed_on: []", "closed_on: [2026-12-25]").path()).unwrap();
        assert_eq!(s.classify("person", &["shop_floor".into()], 6.0, at("2026-12-25T14:00:00+05:30")).event_type, EventType::UnauthorizedPresence);
    }

    #[test]
    fn hours_can_pass_midnight() {
        let h = Hours::try_from("fri 22:00-06:00".to_string()).unwrap();
        let t = |h| NaiveTime::from_hms_opt(h, 0, 0).unwrap();
        assert!(h.contain(Weekday::Fri, t(23)) && h.contain(Weekday::Sat, t(5)) && !h.contain(Weekday::Fri, t(5)));
    }

    #[test]
    fn the_smoke_test_finds_a_closed_area_or_none() {
        let s = Semantics::load(DIR).unwrap();
        let (zone, seconds) = s.closed_area(1766400000.0).expect("the example has one");
        assert!(s.classify("person", &[zone.to_string()], seconds, 1766400000.0).event_type == EventType::UnauthorizedPresence && s.alerts_wanted(zone));
        let mut none = Semantics::load(DIR).unwrap();
        none.zones.zones.values_mut().for_each(|z| z.alert = false);
        assert_eq!(none.closed_area(1766400000.0), None, "an area that is only counted leads to no alert");
        none.zones.zones.clear();
        assert_eq!(none.closed_area(1766400000.0), None);
    }
}
