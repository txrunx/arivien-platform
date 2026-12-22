//! What every Arivien service shares: the canonical event model and its store.
//! `NormalizedEvent` is the single model behind the camera pipeline; nothing
//! downstream of the normalizer ever sees a Frigate message.

pub mod bus;
pub mod cloud_gate;
pub mod semantics;
pub mod telemetry;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const TOPIC_FRIGATE: &str = "frigate/events";
pub const TOPIC_NORMALIZED: &str = "arivien/events/normalized";
pub const TOPIC_GUARDED: &str = "arivien/events/guarded";
pub const TOPIC_PENDING: &str = "arivien/alerts/pending";
pub const TOPIC_NOTIFY: &str = "arivien/alerts/notify";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventType {
    UnauthorizedPresence,
    PotentialConcealment,
    Loitering,
    VehicleDwell,
    PersonPresence,
    Unclassified,
}

impl EventType {
    pub fn name(self) -> String {
        tag(&self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lifecycle {
    New,
    Update,
    End,
    /// No message for TRACK_TIMEOUT_S: ended by the normalizer, not by Frigate.
    TimedOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventStatus {
    Emitted,
    InsufficientEvidence,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuardrailOutcome {
    Pass,
    Suppress,
    Hold,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NormalizedEvent {
    pub event_id: String,
    pub trace_id: String,
    pub event_type: EventType,
    pub status: EventStatus,
    pub lifecycle: Lifecycle,
    pub camera: String,
    pub zone: Option<String>,
    pub label: String,
    /// None when Frigate sent no score: the guardrails then hold the event.
    pub score: Option<f64>,
    pub started_at: f64,
    pub duration_s: f64,
    pub semantics_version: String,
    /// SEAM (PII redaction): the blurred picture an agent may see. Always None in
    /// v0.1, so no picture reaches the agent at all.
    pub redacted_snapshot_ref: Option<String>,
    /// Only on arivien/events/normalized and in the raw store. See `redacted`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_payload: Option<Value>,
}

impl NormalizedEvent {
    /// One Frigate object can become several events, at most one of each type.
    pub fn key(&self) -> String {
        format!("{}:{}", self.event_id, self.event_type.name())
    }

    /// Layer 2: what may go past the guardrails. Raw messages can hold names,
    /// number plates and pictures.
    pub fn redacted(&self) -> Self {
        Self { raw_payload: None, ..self.clone() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuleResult {
    pub rule: String,
    pub passed: bool,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GuardrailDecision {
    pub event_id: String,
    pub event_type: EventType,
    pub trace_id: String,
    pub decision: GuardrailOutcome,
    pub reason: String,
    pub rules: Vec<RuleResult>,
    pub semantics_version: String,
    pub decided_at: f64,
}

/// The message on arivien/events/guarded.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GuardedEvent {
    pub decision: GuardrailDecision,
    pub event: NormalizedEvent,
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// The snake_case name serde gives a unit enum value.
pub fn tag<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

pub fn env(name: &str, default: &str) -> String {
    std::env::var(name).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| default.into())
}

/// A number from the environment. A typing mistake stops the service: a silent
/// default could quietly weaken a limit.
pub fn env_num(name: &str, default: f64) -> f64 {
    let v = env(name, &default.to_string());
    match v.parse::<f64>() {
        Ok(n) if n.is_finite() && n >= 0.0 => n,
        _ => panic!("{name} must be a number of 0 or more, not {v:?}"),
    }
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS events(
  event_key TEXT PRIMARY KEY, event_id TEXT NOT NULL, event_type TEXT NOT NULL, camera TEXT NOT NULL,
  zone TEXT, status TEXT NOT NULL, started_at REAL NOT NULL, payload TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS events_zone ON events(zone, started_at);
CREATE TABLE IF NOT EXISTS decisions(
  event_key TEXT PRIMARY KEY, event_id TEXT NOT NULL, decision TEXT NOT NULL, decided_at REAL NOT NULL, payload TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS alerts(
  event_key TEXT PRIMARY KEY, event_id TEXT NOT NULL, topic TEXT NOT NULL, created_at REAL NOT NULL, payload TEXT NOT NULL);
-- Virtual knowledge graph (A-Box) over the same rows. The T-Box is semantics/*.yaml.
CREATE VIEW IF NOT EXISTS kg_nodes AS
  SELECT DISTINCT 'camera:'||camera AS id, 'Camera' AS class FROM events
  UNION SELECT DISTINCT 'zone:'||zone, 'Zone' FROM events WHERE zone IS NOT NULL
  UNION SELECT 'event:'||event_key, event_type FROM events
  UNION SELECT 'alert:'||event_key, 'Alert' FROM alerts;
CREATE VIEW IF NOT EXISTS kg_edges AS
  SELECT 'event:'||event_key AS subject, 'observedBy' AS predicate, 'camera:'||camera AS object FROM events
  UNION ALL SELECT 'event:'||event_key, 'occurredIn', 'zone:'||zone FROM events WHERE zone IS NOT NULL
  UNION ALL SELECT 'alert:'||event_key, 'raisedBy', 'event:'||event_key FROM alerts;
";

pub struct Store {
    db: Connection,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> rusqlite::Result<Self> {
        Self::with(path.as_ref(), SCHEMA)
    }

    /// Raw Frigate messages live in a file of their own, on a volume that only
    /// the normalizer and the backup can reach.
    pub fn open_raw(path: impl AsRef<Path>) -> rusqlite::Result<Self> {
        Self::with(
            path.as_ref(),
            "CREATE TABLE IF NOT EXISTS raw_events(event_key TEXT PRIMARY KEY, stored_at REAL NOT NULL, payload TEXT NOT NULL);",
        )
    }

    fn with(path: &Path, schema: &str) -> rusqlite::Result<Self> {
        let db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(5))?; // several services start together
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.execute_batch(schema)?;
        Ok(Self { db })
    }

    pub fn has_event(&self, e: &NormalizedEvent) -> rusqlite::Result<bool> {
        self.has("events", &e.key())
    }

    pub fn has_alert(&self, e: &NormalizedEvent) -> rusqlite::Result<bool> {
        self.has("alerts", &e.key())
    }

    fn has(&self, table: &str, key: &str) -> rusqlite::Result<bool> {
        self.db.query_row(&format!("SELECT 1 FROM {table} WHERE event_key=?1"), [key], |_| Ok(())).optional().map(|r| r.is_some())
    }

    pub fn save_event(&self, e: &NormalizedEvent) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO events VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![e.key(), e.event_id, e.event_type.name(), e.camera, e.zone, tag(&e.status), e.started_at, json(&e.redacted())],
        )?;
        Ok(())
    }

    pub fn save_raw(&self, e: &NormalizedEvent) -> rusqlite::Result<()> {
        self.db.execute("INSERT OR REPLACE INTO raw_events VALUES(?1,?2,?3)", params![e.key(), now(), json(&e.raw_payload)])?;
        Ok(())
    }

    pub fn save_decision(&self, e: &NormalizedEvent, d: &GuardrailDecision) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO decisions VALUES(?1,?2,?3,?4,?5)",
            params![e.key(), e.event_id, tag(&d.decision), d.decided_at, json(d)],
        )?;
        Ok(())
    }

    pub fn save_alert(&self, e: &NormalizedEvent, topic: &str, alert: &Value) -> rusqlite::Result<()> {
        self.db.execute("INSERT OR IGNORE INTO alerts VALUES(?1,?2,?3,?4,?5)", params![e.key(), e.event_id, topic, now(), alert.to_string()])?;
        Ok(())
    }

    /// Business question behind the `zone_history` tool: how often did this kind of
    /// event happen here before? The agent never writes SQL.
    pub fn earlier_events(&self, e: &NormalizedEvent, within_s: f64) -> rusqlite::Result<u32> {
        self.db.query_row(
            "SELECT COUNT(*) FROM events WHERE zone=?1 AND event_type=?2 AND status='emitted' AND event_key<>?3 AND started_at BETWEEN ?4 AND ?5",
            params![e.zone, e.event_type.name(), e.key(), e.started_at - within_s, e.started_at],
            |r| r.get(0),
        )
    }

    /// Event, decision and alert that belong together, for audit.
    pub fn chain(&self, trace_id: &str) -> rusqlite::Result<Option<[Option<String>; 3]>> {
        self.db
            .query_row(
                "SELECT e.payload, d.payload, a.payload FROM events e LEFT JOIN decisions d USING(event_key) LEFT JOIN alerts a USING(event_key)
                 WHERE json_extract(e.payload,'$.trace_id')=?1",
                [trace_id],
                |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?]),
            )
            .optional()
    }
}

fn json<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).expect("plain data")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event() -> NormalizedEvent {
        NormalizedEvent {
            event_id: "1.2-a".into(), trace_id: "t1".into(), event_type: EventType::UnauthorizedPresence, status: EventStatus::Emitted,
            lifecycle: Lifecycle::Update, camera: "dock".into(), zone: Some("after_hours".into()), label: "person".into(), score: Some(0.9),
            started_at: 100.0, duration_s: 6.0, semantics_version: "v1".into(), redacted_snapshot_ref: None,
            raw_payload: Some(serde_json::json!({"after": {"sub_label": "Asha"}})),
        }
    }

    #[test]
    fn raw_messages_never_reach_the_shared_store() {
        let dir = tempfile::tempdir().unwrap();
        let (s, raw) = (Store::open(dir.path().join("a.db")).unwrap(), Store::open_raw(dir.path().join("r.db")).unwrap());
        s.save_event(&event()).unwrap();
        raw.save_raw(&event()).unwrap();
        assert!(!s.chain("t1").unwrap().unwrap()[0].as_ref().unwrap().contains("Asha"));
        let kept: String = raw.db.query_row("SELECT payload FROM raw_events", [], |r| r.get(0)).unwrap();
        assert!(kept.contains("Asha"));
    }

    #[test]
    fn the_store_uses_wal_and_survives_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.db");
        Store::open(&path).unwrap().save_event(&event()).unwrap();
        let s = Store::open(&path).unwrap();
        assert!(s.has_event(&event()).unwrap());
        assert_eq!(s.db.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0)).unwrap(), "wal");
    }

    #[test]
    fn the_graph_links_an_event_to_its_zone() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path().join("a.db")).unwrap();
        s.save_event(&event()).unwrap();
        let zone: String = s.db.query_row("SELECT object FROM kg_edges WHERE predicate='occurredIn'", [], |r| r.get(0)).unwrap();
        assert_eq!(zone, "zone:after_hours");
    }
}
