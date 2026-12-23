//! Follows every Frigate object from new to end and decides when it has become an
//! event. No clock and no network in here, so recorded messages can be replayed.

use event_store::semantics::Semantics;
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
        });
        t.duration_s = t.duration_s.max(seen_at - started_at);
        t.score = after["top_score"].as_f64().or(after["score"].as_f64()).or(t.score);
        (t.camera, t.label, t.zones, t.heard_at, t.lifecycle, t.raw) = (camera, label, zones, now, lifecycle, m.clone());

        if lifecycle == Lifecycle::End {
            let mut t = self.tracks.remove(&id).expect("just stored");
            let duration = t.duration_s;
            return Ok(emit(&self.semantics, &id, &mut t, duration, true).into_iter().collect());
        }
        let duration = t.duration_s;
        Ok(emit(&self.semantics, &id, t, duration, false).into_iter().collect())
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
            true
        });
        out
    }
}

/// At most one event of each type for one object. Before the end it must be certain
/// (long enough and a good score); at the end the best explanation is emitted, so
/// that every object leaves a record.
fn emit(semantics: &Semantics, id: &str, t: &mut Track, duration_s: f64, ended: bool) -> Option<NormalizedEvent> {
    let m = semantics.classify(&t.label, &t.zones, duration_s, t.started_at + duration_s);
    let certain = m.reached && t.score.is_some_and(|s| s >= semantics.min_score(m.event_type));
    if !(certain || ended && t.emitted.is_empty()) || !t.emitted.insert(m.event_type) {
        return None;
    }
    Some(NormalizedEvent {
        event_id: id.into(),
        trace_id: t.trace_id.clone(),
        event_type: m.event_type,
        status: if semantics.enough_evidence(duration_s) { EventStatus::Emitted } else { EventStatus::InsufficientEvidence },
        lifecycle: t.lifecycle,
        camera: t.camera.clone(),
        zone: m.zone,
        label: t.label.clone(),
        score: t.score,
        started_at: t.started_at,
        duration_s: (duration_s * 1000.0).round() / 1000.0,
        semantics_version: semantics.version(),
        redacted_snapshot_ref: None,
        raw_payload: Some(t.raw.clone()),
    })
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
}
