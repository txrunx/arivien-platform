//! Follows every Frigate object from new to end and decides when it has become an
//! event. No clock and no network in here, so recorded messages can be replayed.

use event_store::semantics::{Match, Semantics};
use event_store::{EventStatus, EventType, Lifecycle, NormalizedEvent};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

struct Track {
    trace_id: String,
    camera: String,
    label: String,
    zones: Vec<String>,
    score: Option<f64>,
    started_at: f64,
    duration_s: f64,
    heard_at: f64,
    lifecycle: Lifecycle,
    raw: Value,
    emitted: HashSet<EventType>,
    /// Where it is now, and since when. Leaving an area starts its clock again.
    inside: HashMap<String, f64>,
    /// Areas that were part of the picture when an event of this type was sent.
    told: HashSet<(EventType, String)>,
}

pub struct Normalizer {
    semantics: Semantics,
    timeout_s: f64,
    tracks: HashMap<String, Track>,
}

impl Normalizer {
    pub fn new(semantics: Semantics, timeout_s: f64) -> Self {
        Self { semantics, timeout_s, tracks: HashMap::new() }
    }

    /// Other rules from now on. Whoever is in the picture stays known: Frigate says nothing
    /// again about somebody who stands still.
    pub fn use_rules(&mut self, semantics: Semantics) {
        self.semantics = semantics;
    }

    pub fn active(&self) -> usize {
        self.tracks.len()
    }

    /// One message from frigate/events. `now` is only used for the ticks in between.
    pub fn message(&mut self, m: &Value, now: f64) -> Result<Vec<NormalizedEvent>, String> {
        let after = &m["after"];
        let text = |k: &str| after[k].as_str().filter(|s| !s.is_empty()).ok_or(format!("after.{k} is missing"));
        let lifecycle = match m["type"].as_str() {
            Some("new") => Lifecycle::New,
            Some("update") => Lifecycle::Update,
            Some("end") => Lifecycle::End,
            other => return Err(format!("unknown type {other:?}")),
        };
        let (id, camera, label) = (text("id")?.to_string(), text("camera")?.to_string(), text("label")?.to_string());
        let started_at = after["start_time"].as_f64().ok_or("after.start_time is missing")?;
        if after["false_positive"].as_bool() == Some(true) {
            self.tracks.remove(&id); // Frigate took it back
            return Ok(vec![]);
        }
        let list = |k: &str| after[k].as_array().into_iter().flatten().filter_map(|z| z.as_str().map(String::from)).collect::<Vec<_>>();
        let zones = Some(list("entered_zones")).filter(|z| !z.is_empty()).unwrap_or_else(|| list("current_zones"));
        let seen_at = after["end_time"].as_f64().or(after["frame_time"].as_f64()).unwrap_or(now);

        let t = self.tracks.entry(id.clone()).or_insert_with(|| Track {
            trace_id: uuid::Uuid::new_v4().simple().to_string(),
            camera: String::new(),
            label: String::new(),
            zones: vec![],
            score: None,
            started_at,
            duration_s: 0.0,
            heard_at: now,
            lifecycle,
            raw: Value::Null,
            emitted: HashSet::new(),
            inside: HashMap::new(),
            told: HashSet::new(),
        });
        t.duration_s = t.duration_s.max(seen_at - started_at);
        t.score = after["top_score"].as_f64().or(after["score"].as_f64()).or(t.score);
        (t.camera, t.label, t.zones, t.heard_at, t.lifecycle, t.raw) = (camera, label, zones, now, lifecycle, m.clone());

        if lifecycle == Lifecycle::End {
            // Where it was until now counts. Frigate may name no area any more at the end.
            let mut t = self.tracks.remove(&id).expect("just stored");
            let duration = t.duration_s;
            let first = emit(&self.semantics, &id, &mut t, duration, true);
            return Ok(first.into_iter().chain(went_on(&self.semantics, &id, &mut t, duration)).collect());
        }
        let here = list("current_zones");
        t.inside.retain(|z, _| here.contains(z));
        for z in here {
            t.inside.entry(z).or_insert(seen_at);
        }
        let duration = t.duration_s;
        let first = emit(&self.semantics, &id, t, duration, false);
        Ok(first.into_iter().chain(went_on(&self.semantics, &id, t, duration)).collect())
    }

    /// Frigate sends nothing while somebody stands still, so time is counted here too.
    pub fn tick(&mut self, now: f64) -> Vec<NormalizedEvent> {
        let (semantics, timeout) = (&self.semantics, self.timeout_s);
        let mut out = vec![];
        self.tracks.retain(|id, t| {
            let silence = (now - t.heard_at).max(0.0);
            if silence > timeout {
                // Silence is not evidence: only the time Frigate confirmed counts.
                t.lifecycle = Lifecycle::TimedOut;
                let duration = t.duration_s;
                out.extend(emit(semantics, id, t, duration, true));
                return false;
            }
            let duration = t.duration_s + silence;
            out.extend(emit(semantics, id, t, duration, false));
            out.extend(went_on(semantics, id, t, duration));
            true
        });
        out
    }
}

/// At most one event of each type for one object. Before the end it must be certain
/// (long enough and a good score); at the end the best explanation is emitted, so
/// that every object leaves a record. A person in an area is also told when no rule asks for
/// it: who stands there must not wait for the end to be seen in the reports.
fn emit(semantics: &Semantics, id: &str, t: &mut Track, duration_s: f64, ended: bool) -> Option<NormalizedEvent> {
    let m = semantics.classify(&t.label, &t.zones, duration_s, t.started_at + duration_s);
    let certain = m.reached && t.score.is_some_and(|s| s >= semantics.min_score(m.event_type));
    let present = m.event_type == EventType::PersonPresence
        && t.emitted.is_empty()
        && semantics.enough_evidence(duration_s)
        && m.zone.as_deref().is_some_and(|z| semantics.known_zone(z))
        && t.score.is_some_and(|s| s >= semantics.min_score(m.event_type));
    // "Was here" is no explanation yet: the end may know a better one.
    let unexplained = t.emitted.iter().all(|e| *e == EventType::PersonPresence);
    if !(certain || present || ended && unexplained) || !t.emitted.insert(m.event_type) {
        return None;
    }
    t.told.extend(t.inside.keys().chain(&m.zone).map(|z| (m.event_type, z.clone())));
    Some(event(semantics, id, t, m, t.started_at, duration_s, false))
}

/// Somebody who was reported in one area goes on into another one. Without this the second
/// area stays silent until the camera loses the person and finds a new one. Its time counts
/// from the step into it, and areas that lie over each other are one place.
fn went_on(semantics: &Semantics, id: &str, t: &mut Track, duration_s: f64) -> Option<NormalizedEvent> {
    let at = t.started_at + duration_s;
    let look = |zone: &String, since: &f64| {
        let m = semantics.classify(&t.label, std::slice::from_ref(zone), at - since, at);
        let new = m.reached && t.emitted.contains(&m.event_type) && !t.told.contains(&(m.event_type, zone.clone()));
        (new && semantics.alerts_wanted(zone) && t.score.is_some_and(|s| s >= semantics.min_score(m.event_type))).then_some((m, *since))
    };
    let (m, since) = t.inside.iter().filter_map(|(z, since)| look(z, since)).min_by(|a, b| a.0.zone.cmp(&b.0.zone))?;
    t.told.extend(t.inside.keys().map(|z| (m.event_type, z.clone())));
    Some(event(semantics, id, t, m, since, at - since, true))
}

fn event(semantics: &Semantics, id: &str, t: &Track, m: Match, started_at: f64, duration_s: f64, went_on: bool) -> NormalizedEvent {
    NormalizedEvent {
        event_id: id.into(),
        trace_id: t.trace_id.clone(),
        event_type: m.event_type,
        status: if semantics.enough_evidence(duration_s) { EventStatus::Emitted } else { EventStatus::InsufficientEvidence },
        lifecycle: t.lifecycle,
        camera: t.camera.clone(),
        zone: m.zone,
        label: t.label.clone(),
        score: t.score,
        started_at,
        duration_s: (duration_s * 1000.0).round() / 1000.0,
        semantics_version: semantics.version(),
        redacted_snapshot_ref: None,
        went_on,
        raw_payload: Some(t.raw.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn normalizer() -> Normalizer {
        Normalizer::new(Semantics::load(concat!(env!("CARGO_MANIFEST_DIR"), "/../../semantics")).unwrap(), 300.0)
    }

    fn msg(kind: &str, seen_at: f64, score: f64) -> Value {
        json!({"type": kind, "after": {"id": "1.0-a", "camera": "dock", "label": "person", "top_score": score, "start_time": 1000.0,
            "frame_time": seen_at, "end_time": (kind == "end").then_some(seen_at), "entered_zones": ["after_hours"]}})
    }

    #[test]
    fn standing_still_becomes_an_event_without_another_message() {
        let mut n = normalizer();
        assert!(n.message(&msg("new", 1000.0, 0.9), 1000.0).unwrap().is_empty());
        assert!(n.tick(1004.0).is_empty());
        assert_eq!(n.tick(1005.0)[0].event_type, EventType::UnauthorizedPresence);
    }

    #[test]
    fn each_event_is_sent_once() {
        let mut n = normalizer();
        n.message(&msg("new", 1000.0, 0.9), 1000.0).unwrap();
        assert_eq!(n.message(&msg("update", 1006.0, 0.9), 1006.0).unwrap().len(), 1);
        assert!(n.message(&msg("update", 1007.0, 0.9), 1007.0).unwrap().is_empty());
        assert!(n.message(&msg("end", 1008.0, 0.9), 1008.0).unwrap().is_empty());
    }

    #[test]
    fn a_short_visit_is_insufficient_evidence() {
        let mut n = normalizer();
        n.message(&msg("new", 1000.0, 0.9), 1000.0).unwrap();
        assert_eq!(n.message(&msg("end", 1002.0, 0.9), 1002.0).unwrap()[0].status, EventStatus::InsufficientEvidence);
    }

    #[test]
    fn a_weak_score_waits_for_a_better_one() {
        let mut n = normalizer();
        assert!(n.message(&msg("new", 1006.0, 0.4), 1006.0).unwrap().is_empty());
        assert_eq!(n.message(&msg("update", 1007.0, 0.9), 1007.0).unwrap()[0].score, Some(0.9));
    }

    #[test]
    fn a_lost_camera_ends_the_track_without_inventing_time() {
        let mut n = Normalizer::new(normalizer().semantics, 3.0);
        n.message(&msg("new", 1001.0, 0.9), 1001.0).unwrap();
        let e = n.tick(1100.0);
        assert_eq!((e[0].lifecycle, e[0].status), (Lifecycle::TimedOut, EventStatus::InsufficientEvidence));
        assert_eq!(n.active(), 0);
    }

    /// "Person came in" was missing in the reports until the person had left again.
    #[test]
    fn who_stands_where_no_rule_asks_is_told_at_once_and_only_once() {
        let mut n = normalizer();
        let at = |kind: &str, t: f64| {
            let mut m = msg(kind, t, 0.9);
            m["after"]["entered_zones"] = json!(["entrance"]);
            m
        };
        n.message(&at("new", 1000.0), 1000.0).unwrap();
        assert!(n.tick(1004.0).is_empty());
        let first = n.tick(1005.0);
        assert_eq!((first.len(), first[0].event_type, first[0].status), (1, EventType::PersonPresence, EventStatus::Emitted));
        assert!(n.tick(1030.0).is_empty());
        assert_eq!(n.tick(1120.0)[0].event_type, EventType::Loitering, "the long stay is still reported");
        assert!(n.message(&at("end", 1130.0), 1130.0).unwrap().is_empty());
    }

    #[test]
    fn broken_messages_are_refused() {
        for bad in [json!({}), json!({"type": "new"}), json!({"type": "new", "after": {"id": "1", "camera": "a", "label": "person"}})] {
            assert!(normalizer().message(&bad, 0.0).is_err());
        }
    }

    #[test]
    fn the_raw_message_is_kept() {
        let mut n = normalizer();
        let m = msg("update", 1006.0, 0.9);
        assert_eq!(n.message(&m, 1006.0).unwrap()[0].raw_payload, Some(m));
    }

    /// Zones of the example: after_hours and stock_room are closed areas.
    fn walk(seen_at: f64, entered: &[&str], current: &[&str]) -> Value {
        let mut m = msg("update", seen_at, 0.9);
        (m["after"]["entered_zones"], m["after"]["current_zones"]) = (json!(entered), json!(current));
        m
    }

    /// Areas as the settings page writes them
    fn site(areas: &[(&str, bool)]) -> Semantics {
        let dir = tempfile::tempdir().unwrap();
        let from = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../semantics");
        for file in std::fs::read_dir(from).unwrap().flatten().filter(|f| f.path().is_file()) {
            std::fs::copy(file.path(), dir.path().join(file.file_name())).unwrap();
        }
        let zones: serde_json::Map<_, _> = areas.iter().map(|(name, alert)| (name.to_string(), json!({"class": "restricted", "alert": alert}))).collect();
        // Only the rule for closed areas: the others name kinds of areas that are not here.
        let events = json!({"version": "events-t", "rules": [{"event_type": "unauthorized_presence", "labels": ["person"], "zone_classes": ["restricted"]}], "actionable": ["unauthorized_presence"]});
        std::fs::write(dir.path().join("events.yaml"), events.to_string()).unwrap();
        std::fs::write(dir.path().join("zones.yaml"), json!({"version": "zones-t", "site": "main", "timezone": "UTC", "zones": zones}).to_string()).unwrap();
        Semantics::load(dir.path()).unwrap()
    }

    fn zones(events: &[NormalizedEvent]) -> Vec<(&str, bool)> {
        events.iter().map(|e| (e.zone.as_deref().unwrap_or(""), e.went_on)).collect()
    }

    #[test]
    fn who_goes_on_into_another_area_is_reported_there_too() {
        let mut n = Normalizer::new(site(&[("yard", true), ("vault", true)]), 300.0);
        n.message(&walk(1000.0, &["yard"], &["yard"]), 1000.0).unwrap();
        let first = n.tick(1005.0);
        assert_eq!(zones(&first), [("yard", false)]);
        n.message(&walk(1020.0, &["yard", "vault"], &["vault"]), 1020.0).unwrap();
        assert!(n.tick(1024.0).is_empty(), "the time in the other area does not count");
        let second = n.tick(1025.0);
        assert_eq!(zones(&second), [("vault", true)]);
        assert_eq!((second[0].started_at, second[0].duration_s, second[0].event_type), (1020.0, 5.0, first[0].event_type));
        assert!(second[0].key().ends_with("@vault") && second[0].key() != first[0].key());
        assert!(n.tick(1100.0).is_empty(), "each area once");
    }

    #[test]
    fn walking_through_or_areas_over_each_other_give_no_second_alert() {
        let mut n = Normalizer::new(site(&[("yard", true), ("vault", true), ("desk", false)]), 300.0);
        n.message(&walk(1000.0, &["yard", "vault"], &["yard", "vault"]), 1000.0).unwrap();
        assert_eq!(n.tick(1005.0).len(), 1);
        assert!(n.tick(1050.0).is_empty(), "both areas were there at the first alert");
        // Through the vault in three seconds
        let mut n = Normalizer::new(site(&[("yard", true), ("vault", true), ("desk", false)]), 300.0);
        n.message(&walk(1000.0, &["yard"], &["yard"]), 1000.0).unwrap();
        n.tick(1005.0);
        n.message(&walk(1010.0, &["yard", "vault"], &["vault"]), 1010.0).unwrap();
        assert!(n.message(&walk(1013.0, &["yard", "vault"], &["yard"]), 1013.0).unwrap().is_empty());
        assert!(n.tick(1060.0).is_empty());
        // An area without alerts stays quiet
        n.message(&walk(1070.0, &["yard", "vault", "desk"], &["desk"]), 1070.0).unwrap();
        assert!(n.tick(1090.0).is_empty());
    }

    #[test]
    fn a_new_area_counts_at_once_for_somebody_who_stands_there() {
        let mut n = Normalizer::new(site(&[("yard", true)]), 300.0);
        n.message(&walk(1000.0, &["dock_door"], &["dock_door"]), 1000.0).unwrap();
        let before = n.tick(1030.0);
        assert!(before.iter().all(|e| e.zone.is_none()), "nobody knows this area yet: {before:?}");
        n.use_rules(site(&[("yard", true), ("dock_door", true)]));
        assert_eq!(n.active(), 1, "the person is not forgotten");
        assert_eq!(zones(&n.tick(1031.0)), [("dock_door", false)]);
    }

    #[test]
    fn the_end_counts_the_area_where_it_was() {
        let mut n = Normalizer::new(site(&[("yard", true), ("vault", true)]), 300.0);
        n.message(&walk(1000.0, &["yard"], &["yard"]), 1000.0).unwrap();
        n.tick(1005.0);
        n.message(&walk(1010.0, &["yard", "vault"], &["vault"]), 1010.0).unwrap();
        let mut end = walk(1018.0, &["yard", "vault"], &[]);
        (end["type"], end["after"]["end_time"]) = (json!("end"), json!(1018.0));
        assert_eq!(zones(&n.message(&end, 1018.0).unwrap()), [("vault", true)]);
    }
}
