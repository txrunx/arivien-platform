//! What every Arivien service shares: the canonical event model and its store.
//! `NormalizedEvent` is the single model behind the camera pipeline; nothing
//! downstream of the normalizer ever sees a Frigate message.

pub mod about;
pub mod app;
pub mod bus;
pub mod cloud_gate;
pub mod gates;
pub mod glossary;
pub mod llm;
pub mod schema;
pub mod seal;
pub mod semantics;
pub mod telemetry;
pub mod web;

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
/// A pending alert that nobody has decided for a while. Written by the console.
pub const TOPIC_REMINDER: &str = "arivien/alerts/reminder";
/// Whether phone messages arrive. Written by the notifier, shown by the console.
pub const TOPIC_PHONE: &str = "arivien/status/phone";
/// Whether Home Assistant is reached. Written by arivien-home.
pub const TOPIC_HOME: &str = "arivien/status/home";
/// How many alerts wait for an answer. Written by the console.
pub const TOPIC_WAITING: &str = "arivien/status/waiting";
/// Somebody pressed "Send a test" in the settings.
pub const TOPIC_TEST: &str = "arivien/settings/test";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventType {
    UnauthorizedPresence,
    PotentialConcealment,
    Loitering,
    VehicleDwell,
    /// Somebody or a vehicle in an area that only reports: an entrance, a counter, a car park.
    PersonEntered,
    VehicleEntered,
    /// An animal or a thing that somebody asked for, in a watched or closed area.
    ObjectEntered,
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
    /// Too little was seen to judge it at all. Stored and counted, never guessed.
    Abstain,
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
    /// Always None here: the picture is blurred only when the agent asks for it, by
    /// arivien-redactor. The alert then names it in `picture`.
    pub redacted_snapshot_ref: Option<String>,
    /// The same person or thing went on into another area, and this is about that one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub went_on: bool,
    /// Only on arivien/events/normalized and in the raw store. See `redacted`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_payload: Option<Value>,
}

impl NormalizedEvent {
    /// One Frigate object can become several events, at most one of each type in each area.
    pub fn key(&self) -> String {
        let first = format!("{}:{}", self.event_id, self.event_type.name());
        match &self.zone {
            Some(zone) if self.went_on => format!("{first}@{zone}"),
            _ => first,
        }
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
    /// What was done to protect people before anything else sees the event.
    #[serde(default)]
    pub pii_actions: Vec<String>,
    pub semantics_version: String,
    /// The stored sh:ValidationReport. None when the validator did not answer.
    #[serde(default)]
    pub shacl_report_id: Option<String>,
    pub decided_at: f64,
}

/// The message on arivien/events/guarded.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GuardedEvent {
    pub decision: GuardrailDecision,
    pub event: NormalizedEvent,
    #[serde(default)]
    pub shacl_report: Option<Value>,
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
CREATE INDEX IF NOT EXISTS events_time ON events(started_at);
CREATE TABLE IF NOT EXISTS decisions(
  event_key TEXT PRIMARY KEY, event_id TEXT NOT NULL, decision TEXT NOT NULL, decided_at REAL NOT NULL, payload TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS alerts(
  event_key TEXT PRIMARY KEY, event_id TEXT NOT NULL, topic TEXT NOT NULL, created_at REAL NOT NULL, payload TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS alerts_topic ON alerts(topic, created_at);
-- One answer for each alert, never changed. The signature covers the payload.
CREATE TABLE IF NOT EXISTS approvals(
  event_key TEXT PRIMARY KEY, person TEXT NOT NULL, verdict TEXT NOT NULL, decided_at REAL NOT NULL, payload TEXT NOT NULL, signature TEXT NOT NULL);
-- What the semantic validator was asked and what it said. Stage: event, tool1..n, alert.
CREATE TABLE IF NOT EXISTS shacl_reports(
  report_id TEXT PRIMARY KEY, event_key TEXT NOT NULL, stage TEXT NOT NULL, conforms INTEGER NOT NULL, checked_at REAL NOT NULL,
  data TEXT NOT NULL, report TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS shacl_event ON shacl_reports(event_key, checked_at);
-- Every tool the agent asked for, also those that did not run.
CREATE TABLE IF NOT EXISTS tool_calls(
  event_key TEXT NOT NULL, step INTEGER NOT NULL, tool TEXT NOT NULL, outcome TEXT NOT NULL, called_at REAL NOT NULL, payload TEXT NOT NULL,
  PRIMARY KEY(event_key, step));
-- What a local model said about the blurred picture. It can be wrong.
CREATE TABLE IF NOT EXISTS captions(event_key TEXT PRIMARY KEY, text TEXT NOT NULL, model TEXT NOT NULL, created_at REAL NOT NULL);
-- Work that a person approved. The number is what people call it.
CREATE TABLE IF NOT EXISTS tickets(
  ticket_id INTEGER PRIMARY KEY, event_key TEXT NOT NULL UNIQUE, opened_at REAL NOT NULL, opened_by TEXT NOT NULL, title TEXT NOT NULL,
  closed_at REAL, closed_by TEXT);
CREATE TABLE IF NOT EXISTS reminders(event_key TEXT PRIMARY KEY, sent_at REAL NOT NULL);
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

const RAW_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS raw_events(event_key TEXT PRIMARY KEY, stored_at REAL NOT NULL, payload TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS quarantine(id INTEGER PRIMARY KEY AUTOINCREMENT, stored_at REAL NOT NULL, error TEXT NOT NULL, payload TEXT NOT NULL);
";
const QUARANTINE_MOST: i64 = 1000;
const QUARANTINE_LONGEST: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertList {
    Waiting,
    Decided,
    Information,
}

/// What an event is called on the screen and on the phone.
pub fn title(event_type: &str) -> &'static str {
    match event_type {
        "unauthorized_presence" => "Person in a closed area",
        "potential_concealment" => "Long stay at valuable goods",
        "loitering" => "Person stays for a long time",
        "vehicle_dwell" => "Vehicle waits at the dock",
        "person_entered" => "Person came in",
        "vehicle_entered" => "Vehicle came in",
        "object_entered" => "Animal or object seen",
        _ => "New alert",
    }
}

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
        Self::with(path.as_ref(), RAW_SCHEMA)
    }

    /// A message that nobody can read is kept here for a look by hand. Only the newest ones,
    /// so that a broken camera cannot fill the disk.
    pub fn quarantine(&self, error: &str, payload: &[u8]) -> rusqlite::Result<()> {
        let text = String::from_utf8_lossy(&payload[..payload.len().min(QUARANTINE_LONGEST)]);
        self.db.execute("INSERT INTO quarantine(stored_at, error, payload) VALUES(?1,?2,?3)", params![now(), error, text])?;
        self.db.execute("DELETE FROM quarantine WHERE id <= last_insert_rowid() - ?1", [QUARANTINE_MOST])?;
        Ok(())
    }

    /// (time, error, message), newest first.
    pub fn quarantined(&self, limit: u32) -> rusqlite::Result<Vec<(f64, String, String)>> {
        let mut query = self.db.prepare("SELECT stored_at, error, payload FROM quarantine ORDER BY id DESC LIMIT ?1")?;
        let rows = query.query_map([limit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        rows.collect()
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
        self.db.execute("INSERT OR REPLACE INTO decisions VALUES(?1,?2,?3,?4,?5)", params![e.key(), e.event_id, tag(&d.decision), d.decided_at, json(d)])?;
        Ok(())
    }

    pub fn save_alert(&self, e: &NormalizedEvent, topic: &str, alert: &Value) -> rusqlite::Result<()> {
        self.db.execute("INSERT OR IGNORE INTO alerts VALUES(?1,?2,?3,?4,?5)", params![e.key(), e.event_id, topic, now(), alert.to_string()])?;
        Ok(())
    }

    /// Newest first. Each alert comes with its answer, if there is one.
    pub fn alerts(&self, list: AlertList, limit: u32) -> rusqlite::Result<Vec<(Value, Option<Value>)>> {
        let filter = match list {
            AlertList::Waiting => "a.topic=?1 AND p.event_key IS NULL",
            AlertList::Decided => "a.topic=?1 AND p.event_key IS NOT NULL",
            AlertList::Information => "a.topic<>?1",
        };
        let sql =
            format!("SELECT a.payload, p.payload FROM alerts a LEFT JOIN approvals p USING(event_key) WHERE {filter} ORDER BY a.created_at DESC LIMIT ?2");
        let parse = |s: String| serde_json::from_str(&s).unwrap_or(Value::Null);
        let mut query = self.db.prepare(&sql)?;
        let rows = query.query_map(params![TOPIC_PENDING, limit], |r| Ok((parse(r.get(0)?), r.get::<_, Option<String>>(1)?.map(parse))))?;
        rows.collect()
    }

    pub fn waiting_count(&self) -> rusqlite::Result<u32> {
        let sql = "SELECT COUNT(*) FROM alerts a LEFT JOIN approvals p USING(event_key) WHERE a.topic=?1 AND p.event_key IS NULL";
        self.db.query_row(sql, [TOPIC_PENDING], |r| r.get(0))
    }

    /// Events that could not be judged. Nobody gets an alert for them, so people must know.
    pub fn held_since(&self, time: f64) -> rusqlite::Result<(u32, Option<String>)> {
        let sql = "SELECT COUNT(*), (SELECT json_extract(payload,'$.reason') FROM decisions WHERE decision='hold' AND decided_at>=?1 ORDER BY decided_at DESC LIMIT 1)
                   FROM decisions WHERE decision='hold' AND decided_at>=?1";
        self.db.query_row(sql, [time], |r| Ok((r.get(0)?, r.get(1)?)))
    }

    /// An alert that waits for a person.
    pub fn pending_alert(&self, key: &str) -> rusqlite::Result<Option<Value>> {
        let found: Option<String> =
            self.db.query_row("SELECT payload FROM alerts WHERE event_key=?1 AND topic=?2", [key, TOPIC_PENDING], |r| r.get(0)).optional()?;
        Ok(found.and_then(|s| serde_json::from_str(&s).ok()))
    }

    /// False when somebody was faster: the first answer counts.
    pub fn save_approval(&self, key: &str, person: &str, verdict: &str, decided_at: f64, payload: &str, signature: &str) -> rusqlite::Result<bool> {
        let sql = "INSERT OR IGNORE INTO approvals VALUES(?1,?2,?3,?4,?5,?6)";
        Ok(self.db.execute(sql, params![key, person, verdict, decided_at, payload, signature])? == 1)
    }

    /// (key, person, verdict, payload, signature) of every answer, for the audit.
    pub fn approvals(&self) -> rusqlite::Result<Vec<[String; 5]>> {
        let mut query = self.db.prepare("SELECT event_key, person, verdict, payload, signature FROM approvals ORDER BY decided_at")?;
        let rows = query.query_map([], |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?]))?;
        rows.collect()
    }

    /// Pending alerts created between the two times that nobody was reminded of yet.
    pub fn due_reminders(&self, from: f64, to: f64) -> rusqlite::Result<Vec<(String, Value)>> {
        let mut query = self.db.prepare(
            "SELECT a.event_key, a.payload FROM alerts a LEFT JOIN approvals p USING(event_key) LEFT JOIN reminders r USING(event_key)
             WHERE a.topic=?1 AND p.event_key IS NULL AND r.event_key IS NULL AND a.created_at BETWEEN ?2 AND ?3 ORDER BY a.created_at LIMIT 20",
        )?;
        let rows = query.query_map(params![TOPIC_PENDING, from, to], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?;
        rows.map(|r| r.map(|(k, p)| (k, serde_json::from_str(&p).unwrap_or(Value::Null)))).collect()
    }

    pub fn save_reminder(&self, key: &str) -> rusqlite::Result<()> {
        self.db.execute("INSERT OR IGNORE INTO reminders VALUES(?1,?2)", params![key, now()])?;
        Ok(())
    }

    /// An alert of the same kind at the same place just before or after this one. A camera
    /// often loses a person for a moment and then reports somebody new.
    pub fn alerted_nearby(&self, e: &NormalizedEvent, within_s: f64) -> rusqlite::Result<Option<String>> {
        let sql = "SELECT e.event_key FROM events e JOIN decisions d USING(event_key) WHERE d.decision='pass' AND e.camera=?1 AND e.zone IS ?2
                   AND e.event_type=?3 AND e.event_key<>?4 AND ABS(e.started_at-?5)<?6 LIMIT 1";
        self.db.query_row(sql, params![e.camera, e.zone, e.event_type.name(), e.key(), e.started_at, within_s], |r| r.get(0)).optional()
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

    /// Behind the tool `related_events`: what other cameras saw at about the same time.
    pub fn related_events(&self, e: &NormalizedEvent, within_s: f64) -> rusqlite::Result<Vec<Value>> {
        let mut q = self.db.prepare(
            "SELECT e.event_key, e.event_type, e.camera, e.zone, json_extract(e.payload,'$.label'), e.started_at FROM events e JOIN decisions d USING(event_key)
             WHERE d.decision='pass' AND e.camera<>?1 AND ABS(e.started_at-?2)<=?3 ORDER BY ABS(e.started_at-?2), e.event_key LIMIT 5",
        )?;
        let rows = q.query_map(params![e.camera, e.started_at, within_s], |r| {
            let (kind, camera, zone, label) = (r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, String>(4)?);
            let apart = r.get::<_, f64>(5)? - e.started_at;
            let when =
                if apart.abs() < 1.0 { "at the same time".into() } else { format!("{:.0} s {}", apart.abs(), if apart < 0.0 { "before" } else { "after" }) };
            let snippet = format!("{}: {label} in {}, camera {camera}, {when}", title(&kind), zone.as_deref().unwrap_or("no zone").replace('_', " "));
            Ok(serde_json::json!({"kind": "event", "ref_id": r.get::<_, String>(0)?, "snippet": snippet, "score": 1.0}))
        })?;
        rows.collect()
    }

    /// The numbers of a time span, in steps of `step` seconds. One object counts once in
    /// each area, however long it stayed. A person who came into any area came in, also when
    /// the visit has another name: a closed area, a long stay, or nothing that a rule asks for.
    pub fn report(&self, from: f64, to: f64, step: f64) -> rusqlite::Result<Value> {
        let rows = |sql: &str, names: &[&str]| -> rusqlite::Result<Vec<Value>> {
            let mut q = self.db.prepare(sql)?;
            let used = q.parameter_count();
            let all = params![from, to, step];
            let found = q.query_map(&all[..used], |r| {
                let one =
                    names.iter().enumerate().map(|(i, n)| Ok((n.to_string(), sql_value(r.get(i)?)))).collect::<rusqlite::Result<serde_json::Map<_, _>>>()?;
                Ok(Value::Object(one))
            })?;
            found.collect()
        };
        // A stay that became something with a name of its own is not told twice.
        let once = "NOT (e.event_type='person_presence' AND EXISTS(SELECT 1 FROM events o WHERE o.event_key>e.event_id||':' AND o.event_key<e.event_id||';'
                    AND o.event_key<>e.event_key AND o.event_type<>'unclassified' AND o.status='emitted' AND (o.zone IS e.zone OR e.zone IS NULL)))";
        let kind = "CASE WHEN e.event_type='person_presence' AND e.zone IS NOT NULL THEN 'person_entered' ELSE e.event_type END";
        let time = "e.started_at>=?1 AND e.started_at<?2 AND e.event_type<>'unclassified'";
        let span = format!("{time} AND e.status='emitted'");
        let by_area = rows(
            &format!("SELECT e.zone, {kind}, COUNT(*), SUM(COALESCE(d.decision,'')='pass'), CAST((e.started_at-?1)/?3 AS INTEGER) FROM events e LEFT JOIN decisions d USING(event_key) WHERE {span} AND {once} GROUP BY 1,2,5"),
            &["area", "event_type", "count", "alerts", "step"],
        )?;
        let answers = rows(
            "SELECT p.verdict, COUNT(*), AVG(p.decided_at-a.created_at) FROM alerts a JOIN approvals p USING(event_key) WHERE a.created_at>=?1 AND a.created_at<?2 GROUP BY 1",
            &["verdict", "count", "seconds"],
        )?;
        let alerts = rows(
            "SELECT COUNT(*), COALESCE(SUM(topic='arivien/alerts/pending'),0) FROM alerts WHERE created_at>=?1 AND created_at<?2",
            &["all", "needed_answer"],
        )?;
        let came_in = rows(
            &format!(
                "SELECT COUNT(DISTINCT CASE WHEN e.event_type IN ('person_entered','person_presence','unauthorized_presence','potential_concealment','loitering') THEN e.event_id END),
                   COUNT(DISTINCT CASE WHEN e.event_type IN ('vehicle_entered','vehicle_dwell') THEN e.event_id END) FROM events e WHERE {span} AND e.zone IS NOT NULL"
            ),
            &["people", "vehicles"],
        )?;
        // The newest ones by name, also those that were too short to count.
        let latest = rows(
            &format!(
                "SELECT e.event_key, {kind}, e.zone, e.camera, json_extract(e.payload,'$.label'), e.started_at, e.status='emitted', a.topic
                 FROM events e LEFT JOIN alerts a USING(event_key) WHERE {time} AND {once} ORDER BY e.started_at DESC LIMIT 30"
            ),
            &["event", "event_type", "area", "camera", "label", "started_at", "counted", "topic"],
        )?;
        Ok(
            serde_json::json!({"from": from, "to": to, "step": step, "rows": by_area, "answers": answers, "alerts": alerts.first(), "came_in": came_in.first(), "latest": latest}),
        )
    }

    /// Every event of a time span with its decision and answer, oldest first.
    pub fn event_rows(&self, from: f64, to: f64) -> rusqlite::Result<Vec<Vec<Value>>> {
        let mut q = self.db.prepare(
            "SELECT strftime('%Y-%m-%d %H:%M:%S', e.started_at, 'unixepoch'), json_extract(e.payload,'$.duration_s'), e.event_type, e.zone, e.camera, json_extract(e.payload,'$.label'),
               json_extract(e.payload,'$.score'), d.decision, json_extract(d.payload,'$.reason'), p.verdict, p.person, json_extract(p.payload,'$.note')
             FROM events e LEFT JOIN decisions d USING(event_key) LEFT JOIN approvals p USING(event_key) WHERE e.started_at>=?1 AND e.started_at<?2 ORDER BY e.started_at LIMIT 100000",
        )?;
        let rows = q.query_map(params![from, to], |r| (0..12).map(|i| Ok(sql_value(r.get(i)?))).collect())?;
        rows.collect()
    }

    /// Kept for questions: the search index reads it.
    pub fn save_caption(&self, key: &str, text: &str, model: &str) -> rusqlite::Result<()> {
        self.db.execute("INSERT OR REPLACE INTO captions VALUES(?1,?2,?3,?4)", params![key, text, model, now()])?;
        Ok(())
    }

    pub fn event(&self, key: &str) -> rusqlite::Result<Option<NormalizedEvent>> {
        let found: Option<String> = self.db.query_row("SELECT payload FROM events WHERE event_key=?1", [key], |r| r.get(0)).optional()?;
        Ok(found.and_then(|s| serde_json::from_str(&s).ok()))
    }

    /// The version of the rules that found nothing wrong with this event when it came in.
    /// Areas change later, what happened does not.
    pub fn accepted_by(&self, key: &str) -> rusqlite::Result<Option<String>> {
        let sql = "SELECT report FROM shacl_reports WHERE event_key=?1 AND stage='event' AND conforms ORDER BY checked_at DESC LIMIT 1";
        let report: Option<String> = self.db.query_row(sql, [key], |r| r.get(0)).optional()?;
        Ok(report.map(|r| serde_json::from_str::<Value>(&r).unwrap_or_default()["arv:version"].as_str().unwrap_or("unknown").to_string()))
    }

    /// The number of the ticket. A second call gives the same one.
    pub fn open_ticket(&self, key: &str, person: &str, title: &str) -> rusqlite::Result<i64> {
        self.db.execute("INSERT OR IGNORE INTO tickets(event_key, opened_at, opened_by, title) VALUES(?1,?2,?3,?4)", params![key, now(), person, title])?;
        self.db.query_row("SELECT ticket_id FROM tickets WHERE event_key=?1", [key], |r| r.get(0))
    }

    /// False when it is closed already or was never there.
    pub fn close_ticket(&self, id: i64, person: &str) -> rusqlite::Result<bool> {
        Ok(self.db.execute("UPDATE tickets SET closed_at=?2, closed_by=?3 WHERE ticket_id=?1 AND closed_at IS NULL", params![id, now(), person])? == 1)
    }

    pub fn ticket(&self, key: &str) -> rusqlite::Result<Option<Value>> {
        let sql = "SELECT ticket_id, title, opened_by, closed_by FROM tickets WHERE event_key=?1";
        let read = |r: &rusqlite::Row| {
            let closed: Option<String> = r.get(3)?;
            Ok(
                serde_json::json!({"id": r.get::<_, i64>(0)?, "title": r.get::<_, String>(1)?, "opened_by": r.get::<_, String>(2)?, "open": closed.is_none(), "closed_by": closed}),
            )
        };
        self.db.query_row(sql, [key], read).optional()
    }

    /// Returns the id of the report.
    pub fn save_shacl(&self, event_key: &str, stage: &str, data: &Value, r: &gates::ShaclReport) -> rusqlite::Result<String> {
        let id = format!("{event_key}:{stage}");
        self.db.execute(
            "INSERT OR REPLACE INTO shacl_reports VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![id, event_key, stage, r.conforms, now(), data.to_string(), r.report.to_string()],
        )?;
        Ok(id)
    }

    pub fn save_tool_call(&self, event_key: &str, step: usize, tool: &str, outcome: &str, payload: &Value) -> rusqlite::Result<()> {
        let sql = "INSERT OR REPLACE INTO tool_calls VALUES(?1,?2,?3,?4,?5,?6)";
        self.db.execute(sql, params![event_key, step as i64, tool, outcome, now(), payload.to_string()])?;
        Ok(())
    }

    /// The same for what a person approved: it comes after the steps of the agent.
    pub fn add_tool_call(&self, event_key: &str, tool: &str, outcome: &str, payload: &Value) -> rusqlite::Result<()> {
        let sql = "INSERT INTO tool_calls SELECT ?1, COALESCE(MAX(step),0)+1, ?2, ?3, ?4, ?5 FROM tool_calls WHERE event_key=?1";
        self.db.execute(sql, params![event_key, tool, outcome, now(), payload.to_string()])?;
        Ok(())
    }

    /// The semantic trace of one event: which word became which concept and class, where
    /// it is in the graph, what the shapes said, what the agent did, what a person said.
    pub fn trace(&self, event_id: &str) -> rusqlite::Result<Vec<Value>> {
        let parse = |s: Option<String>| s.and_then(|s| serde_json::from_str::<Value>(&s).ok()).unwrap_or(Value::Null);
        let mut events = self.db.prepare(
            "SELECT e.event_key, e.payload, d.payload, a.topic, p.payload, a.payload FROM events e LEFT JOIN decisions d USING(event_key)
             LEFT JOIN alerts a USING(event_key) LEFT JOIN approvals p USING(event_key) WHERE e.event_id=?1 OR e.event_key=?1 ORDER BY e.event_key",
        )?;
        let rows = events.query_map([event_id], |r| {
            Ok((r.get::<_, String>(0)?, parse(r.get(1)?), parse(r.get(2)?), r.get::<_, Option<String>>(3)?, parse(r.get(4)?), parse(r.get(5)?)))
        })?;
        let mut out = vec![];
        for row in rows {
            let (key, event, decision, topic, answer, alert) = row?;
            let mut q = self.db.prepare("SELECT stage, conforms, data, report FROM shacl_reports WHERE event_key=?1 ORDER BY checked_at, stage")?;
            let reports = q
                .query_map([&key], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?, parse(r.get(2)?), parse(r.get(3)?))))?
                .collect::<Result<Vec<_>, _>>()?;
            let mut q = self.db.prepare("SELECT tool, outcome, payload FROM tool_calls WHERE event_key=?1 ORDER BY step")?;
            let calls = q.query_map([&key], |r| {
                Ok(serde_json::json!({"tool": r.get::<_, String>(0)?, "outcome": r.get::<_, String>(1)?, "detail": parse(r.get(2)?)}))
            })?;
            let calls = calls.collect::<Result<Vec<_>, _>>()?;
            let node = reports.iter().find(|r| r.0 == "event").map(|r| r.2.clone()).unwrap_or_default();
            let checks: Vec<_> = reports
                .iter()
                .map(|(stage, conforms, _, report)| {
                    let messages: Vec<_> = report["sh:result"].as_array().into_iter().flatten().map(|r| r["sh:resultMessage"].clone()).collect();
                    serde_json::json!({"stage": stage, "conforms": conforms, "messages": messages, "version": report["arv:version"]})
                })
                .collect();
            out.push(serde_json::json!({
                "event_key": key, "trace_id": event["trace_id"],
                "glossary": {"word": event["label"], "concept": node["labelConcept"]["@id"]},
                "ontology_class": node["@type"][0], "graph": {"event": node["@id"], "zone": node["occurredIn"]["@id"], "camera": node["observedBy"]["@id"]},
                "decision": {"result": decision["decision"], "reason": decision["reason"], "semantics_version": decision["semantics_version"]},
                "shacl": checks, "agent": calls, "alert": topic,
                "audit": {"failures": alert["failures"], "degraded_context": alert["degraded_context"], "unusual_order": alert["unusual_order"]}, "answer": answer, "ticket": self.ticket(&key)?,
            }));
        }
        Ok(out)
    }

    /// Everything about events that ended up older than this time. Alerts that still wait
    /// for a person stay.
    pub fn forget_before(&self, time: f64) -> rusqlite::Result<usize> {
        let old = "SELECT e.event_key FROM events e LEFT JOIN alerts a USING(event_key) LEFT JOIN approvals p USING(event_key)
                   WHERE e.started_at < ?1 AND NOT (a.topic IS NOT NULL AND a.topic = ?2 AND p.event_key IS NULL)";
        let tx = self.db.unchecked_transaction()?;
        self.db.execute_batch("CREATE TEMP TABLE IF NOT EXISTS old(event_key TEXT PRIMARY KEY); DELETE FROM old;")?;
        self.db.execute(&format!("INSERT INTO old {old}"), params![time, TOPIC_PENDING])?;
        for table in ["decisions", "alerts", "approvals", "reminders", "shacl_reports", "tool_calls", "captions", "tickets", "events"] {
            self.db.execute(&format!("DELETE FROM {table} WHERE event_key IN (SELECT event_key FROM old)"), [])?;
        }
        let n = self.db.query_row("SELECT COUNT(*) FROM old", [], |r| r.get::<_, i64>(0))?;
        tx.commit()?;
        Ok(n as usize)
    }

    pub fn forget_raw_before(&self, time: f64) -> rusqlite::Result<usize> {
        self.db
            .execute("DELETE FROM raw_events WHERE stored_at < ?1", [time])
            .and_then(|n| self.db.execute("DELETE FROM quarantine WHERE stored_at < ?1", [time]).map(|m| n + m))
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

fn sql_value(v: rusqlite::types::Value) -> Value {
    use rusqlite::types::Value as Sql;
    match v {
        Sql::Null | Sql::Blob(_) => Value::Null,
        Sql::Integer(n) => n.into(),
        Sql::Real(n) => n.into(),
        Sql::Text(t) => t.into(),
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
            event_id: "1.2-a".into(),
            trace_id: "t1".into(),
            event_type: EventType::UnauthorizedPresence,
            status: EventStatus::Emitted,
            lifecycle: Lifecycle::Update,
            camera: "dock".into(),
            zone: Some("after_hours".into()),
            label: "person".into(),
            score: Some(0.9),
            started_at: 100.0,
            duration_s: 6.0,
            semantics_version: "v1".into(),
            redacted_snapshot_ref: None,
            went_on: false,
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
    fn unreadable_messages_are_kept_apart_and_the_oldest_go() {
        let dir = tempfile::tempdir().unwrap();
        let raw = Store::open_raw(dir.path().join("r.db")).unwrap();
        for n in 0..=QUARANTINE_MOST {
            raw.quarantine("no JSON", format!("broken {n}").as_bytes()).unwrap();
        }
        let kept = raw.quarantined(5000).unwrap();
        assert_eq!((kept.len() as i64, kept.last().unwrap().2.as_str()), (QUARANTINE_MOST, "broken 1"));
    }

    #[test]
    fn a_second_alert_at_the_same_place_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path().join("a.db")).unwrap();
        s.save_event(&event()).unwrap();
        s.db.execute("INSERT INTO decisions VALUES(?1,'1.2-a','pass',0,'{}')", [event().key()]).unwrap();
        let next = |camera: &str, started_at| NormalizedEvent { event_id: "2.0-b".into(), camera: camera.into(), started_at, ..event() };
        let near = |e: &NormalizedEvent| s.alerted_nearby(e, 30.0).unwrap().is_some();
        assert!(near(&next("dock", 120.0)) && !near(&next("dock", 131.0)) && !near(&next("gate", 120.0)) && !near(&event()));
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
    fn old_events_are_forgotten_but_not_what_still_waits() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path().join("a.db")).unwrap();
        for (id, topic) in [("done", TOPIC_NOTIFY), ("waits", TOPIC_PENDING)] {
            let e = NormalizedEvent { event_id: id.into(), ..event() };
            s.save_event(&e).unwrap();
            s.save_alert(&e, topic, &serde_json::json!({})).unwrap();
        }
        assert_eq!(s.forget_before(200.0).unwrap(), 1);
        assert_eq!(s.trace("waits").unwrap().len() + s.trace("done").unwrap().len(), 1);
    }

    #[test]
    fn the_graph_links_an_event_to_its_zone() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path().join("a.db")).unwrap();
        s.save_event(&event()).unwrap();
        let zone: String = s.db.query_row("SELECT object FROM kg_edges WHERE predicate='occurredIn'", [], |r| r.get(0)).unwrap();
        assert_eq!(zone, "zone:after_hours");
    }

    #[test]
    fn only_other_cameras_at_about_the_same_time_are_related() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path().join("a.db")).unwrap();
        for (id, camera, at, decision) in
            [("near", "gate", 160.0, "pass"), ("same camera", "dock", 160.0, "pass"), ("late", "gate", 9000.0, "pass"), ("ignored", "gate", 120.0, "suppress")]
        {
            let e = NormalizedEvent { event_id: id.into(), camera: camera.into(), started_at: at, ..event() };
            s.save_event(&e).unwrap();
            s.db.execute("INSERT INTO decisions VALUES(?1,?2,?3,0,'{}')", params![e.key(), id, decision]).unwrap();
        }
        let found = s.related_events(&event(), 300.0).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["snippet"], "Person in a closed area: person in after hours, camera gate, 60 s after");
    }

    #[test]
    fn a_ticket_is_opened_and_closed_once() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path().join("a.db")).unwrap();
        let id = s.open_ticket("k", "asha", "Lock the door").unwrap();
        assert_eq!(s.open_ticket("k", "ben", "again").unwrap(), id);
        assert!(s.close_ticket(id, "ben").unwrap() && !s.close_ticket(id, "ben").unwrap());
        assert_eq!(s.ticket("k").unwrap().unwrap()["closed_by"], "ben");
    }
}
