//! Semantic layer: governed business definitions, loaded from versioned YAML.

use crate::EventType;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Zones {
    version: String,
    zones: BTreeMap<String, Zone>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Zone {
    class: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Thresholds {
    version: String,
    min_duration_s: f64,
    min_score: f64,
    #[serde(default)]
    min_score_by_event: BTreeMap<EventType, f64>,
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
}

#[derive(Clone, Debug)]
pub struct Semantics {
    zones: Zones,
    thresholds: Thresholds,
    events: Events,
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
        let dir = dir.as_ref();
        let mut s = Self { zones: read(dir, "zones.yaml")?, thresholds: read(dir, "thresholds.yaml")?, events: read(dir, "events.yaml")? };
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
        }
        let t = &self.thresholds;
        if !std::iter::once(&t.min_score).chain(t.min_score_by_event.values()).all(|s| (0.0..=1.0).contains(s)) {
            return Err("thresholds.yaml: scores must be between 0 and 1".into());
        }
        let positive = |v: f64| v.is_finite() && v >= 0.0;
        if !positive(t.min_duration_s) || !self.events.rules.iter().filter_map(|r| r.min_duration_s).all(positive) {
            return Err("durations must be 0 or more".into());
        }
        Ok(())
    }

    /// Written into every event, decision and alert.
    pub fn version(&self) -> String {
        format!("{};{};{}", self.zones.version, self.thresholds.version, self.events.version)
    }

    pub fn known_zone(&self, zone: &str) -> bool {
        self.zones.zones.contains_key(zone)
    }

    pub fn actionable(&self, t: EventType) -> bool {
        self.events.actionable.contains(&t)
    }

    pub fn min_score(&self, t: EventType) -> f64 {
        *self.thresholds.min_score_by_event.get(&t).unwrap_or(&self.thresholds.min_score)
    }

    pub fn min_duration(&self, t: EventType) -> f64 {
        self.events.rules.iter().find(|r| r.event_type == t).and_then(|r| r.min_duration_s).unwrap_or(self.thresholds.min_duration_s)
    }

    pub fn classify(&self, label: &str, zones: &[String], duration_s: f64) -> Match {
        let mut waiting = None;
        for r in self.events.rules.iter().filter(|r| r.labels.iter().any(|l| l == label)) {
            let hit = zones.iter().find(|z| self.zones.zones.get(*z).is_some_and(|z| r.zone_classes.contains(&z.class)));
            let Some(zone) = hit else { continue };
            let m = Match { event_type: r.event_type, zone: Some(zone.clone()), reached: duration_s >= r.min_duration_s.unwrap_or(self.thresholds.min_duration_s) };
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
                event_type: if label == "person" { EventType::PersonPresence } else { EventType::Unclassified },
                zone: zones.iter().find(|z| self.known_zone(z)).or(zones.first()).cloned(),
                reached: false,
            },
        }
    }

    pub fn enough_evidence(&self, duration_s: f64) -> bool {
        duration_s >= self.thresholds.min_duration_s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../semantics");

    fn copy_with(file: &str, from: &str, to: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for f in ["zones.yaml", "thresholds.yaml", "events.yaml"] {
            let text = std::fs::read_to_string(Path::new(DIR).join(f)).unwrap();
            assert!(f != file || text.contains(from));
            std::fs::write(dir.path().join(f), if f == file { text.replace(from, to) } else { text }).unwrap();
        }
        dir
    }

    #[test]
    fn a_new_version_stamp_is_reported() {
        let dir = copy_with("thresholds.yaml", "thresholds-1.0.0", "thresholds-1.1.0");
        assert!(Semantics::load(dir.path()).unwrap().version().contains("thresholds-1.1.0"));
    }

    #[test]
    fn mistakes_in_the_files_are_refused() {
        for (file, from, to) in [
            ("thresholds.yaml", "min_score: 0.60", "min_score: 60"),
            ("thresholds.yaml", "min_score: 0.60", "min_scor: 0.60"),
            ("events.yaml", "[restricted]", "[restrictd]"),
            ("zones.yaml", "zones-1.0.0", ""),
        ] {
            assert!(Semantics::load(copy_with(file, from, to).path()).is_err(), "{to}");
        }
    }

    #[test]
    fn a_short_stay_in_the_public_area_is_not_loitering() {
        let s = Semantics::load(DIR).unwrap();
        assert_eq!(s.classify("person", &["entrance".into()], 30.0).event_type, EventType::PersonPresence);
        assert_eq!(s.classify("person", &["entrance".into()], 130.0).event_type, EventType::Loitering);
    }
}
