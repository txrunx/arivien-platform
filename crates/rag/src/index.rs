//! What can be found: events that passed the guardrails, summaries of them, and the
//! documents of the site. One SQLite file with words (FTS5) and vectors.
//!
//! The indexer reads the event store, which never holds raw camera messages, and takes
//! only named fields from it. So nothing private can slip in with a new field.

use crate::text::{mask, Embedder};
use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveTime, TimeZone};
use chrono_tz::Tz;
use event_store::semantics::Semantics;
use event_store::{gates, title, TOPIC_PENDING};
use rusqlite::{params, Connection, OptionalExtension, Row};
use semantic_validator::graph::{arv, Graph, TYPE};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS chunks(
  id INTEGER PRIMARY KEY, kind TEXT NOT NULL, ref_id TEXT NOT NULL UNIQUE, site TEXT NOT NULL, camera TEXT, zone TEXT, label TEXT,
  event_type TEXT, starts REAL, ends REAL, text TEXT NOT NULL, synonyms TEXT NOT NULL, vector BLOB NOT NULL, synonym_vector BLOB NOT NULL);
CREATE INDEX IF NOT EXISTS chunks_time ON chunks(kind, site, starts);
CREATE VIRTUAL TABLE IF NOT EXISTS words USING fts5(text, tokenize='porter unicode61');
CREATE TABLE IF NOT EXISTS meta(name TEXT PRIMARY KEY, value TEXT NOT NULL);
-- Seen, but no alert came of it, and why. Never mixed with the sources of an answer.
CREATE TABLE IF NOT EXISTS quiet(
  ref_id TEXT PRIMARY KEY, site TEXT NOT NULL, camera TEXT, zone TEXT, label TEXT, event_type TEXT, starts REAL, ends REAL, why TEXT NOT NULL);
-- What was asked and which sources were given: the audit of answers.
CREATE TABLE IF NOT EXISTS questions(
  asked_at REAL NOT NULL, question TEXT NOT NULL, route TEXT NOT NULL, abstained INTEGER NOT NULL, reason TEXT, citations TEXT NOT NULL);
";

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Chunk {
    pub kind: String,
    pub ref_id: String,
    pub site: String,
    pub camera: Option<String>,
    pub zone: Option<String>,
    pub label: Option<String>,
    pub event_type: Option<String>,
    pub starts: Option<f64>,
    pub ends: Option<f64>,
    pub text: String,
    pub synonyms: String,
}

/// Two events with the same sentence are equally good. People then mean the last one.
pub fn best_then_newest(a: &(f32, Chunk), b: &(f32, Chunk)) -> std::cmp::Ordering {
    let start = |c: &Chunk| c.starts.unwrap_or(f64::MIN);
    b.0.total_cmp(&a.0).then_with(|| start(&b.1).total_cmp(&start(&a.1))).then_with(|| a.1.ref_id.cmp(&b.1.ref_id))
}

const FIELDS: &str = "kind, ref_id, site, camera, zone, label, event_type, starts, ends, text, synonyms";

fn chunk(r: &Row) -> rusqlite::Result<Chunk> {
    Ok(Chunk {
        kind: r.get(0)?,
        ref_id: r.get(1)?,
        site: r.get(2)?,
        camera: r.get(3)?,
        zone: r.get(4)?,
        label: r.get(5)?,
        event_type: r.get(6)?,
        starts: r.get(7)?,
        ends: r.get(8)?,
        text: r.get(9)?,
        synonyms: r.get(10)?,
    })
}

/// Only what is written here can narrow a search. `site` is always set.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub site: String,
    pub kinds: Vec<String>,
    pub cameras: Option<BTreeSet<String>>,
    pub zones: Option<BTreeSet<String>>,
    pub labels: Option<BTreeSet<String>>,
    pub event_types: Option<BTreeSet<String>>,
    pub range: Option<(f64, f64)>,
}

impl Filter {
    fn allows(&self, c: &Chunk) -> bool {
        let one = |wanted: &Option<BTreeSet<String>>, has: &Option<String>| wanted.as_ref().is_none_or(|w| has.as_ref().is_some_and(|h| w.contains(h)));
        c.site == self.site
            && (self.kinds.is_empty() || self.kinds.contains(&c.kind))
            && one(&self.cameras, &c.camera)
            && one(&self.zones, &c.zone)
            && one(&self.labels, &c.label)
            && one(&self.event_types, &c.event_type)
            && self.range.is_none_or(|(from, to)| c.starts.is_some_and(|s| s < to) && c.ends.is_some_and(|e| e >= from))
    }
}

pub struct Index {
    pub db: Connection,
}

fn bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn floats(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect()
}

impl Index {
    pub fn open(path: impl AsRef<Path>) -> rusqlite::Result<Self> {
        let db = Connection::open(path)?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.execute_batch(SCHEMA)?;
        Ok(Self { db })
    }

    pub fn meta(&self, name: &str) -> Option<String> {
        self.db.query_row("SELECT value FROM meta WHERE name=?1", [name], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn set_meta(&self, name: &str, value: &str) -> rusqlite::Result<()> {
        self.db.execute("INSERT OR REPLACE INTO meta VALUES(?1,?2)", [name, value]).map(drop)
    }

    pub fn count(&self, kind: &str) -> i64 {
        self.db.query_row("SELECT COUNT(*) FROM chunks WHERE kind=?1", [kind], |r| r.get(0)).unwrap_or(0)
    }

    /// False when the same text is there already.
    pub fn put(&self, c: &Chunk, e: &dyn Embedder) -> rusqlite::Result<bool> {
        let there: Option<Chunk> = self.db.query_row(&format!("SELECT {FIELDS} FROM chunks WHERE ref_id=?1"), [&c.ref_id], chunk).optional()?;
        if there.as_ref() == Some(c) {
            return Ok(false);
        }
        self.remove(&c.ref_id)?;
        self.db.execute(
            &format!("INSERT INTO chunks({FIELDS}, vector, synonym_vector) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)"),
            params![
                c.kind,
                c.ref_id,
                c.site,
                c.camera,
                c.zone,
                c.label,
                c.event_type,
                c.starts,
                c.ends,
                c.text,
                c.synonyms,
                bytes(&e.embed(&c.text)),
                bytes(&e.embed(&c.synonyms))
            ],
        )?;
        self.db.execute("INSERT INTO words(rowid, text) VALUES(?1,?2)", params![self.db.last_insert_rowid(), format!("{} {}", c.text, c.synonyms)])?;
        Ok(true)
    }

    pub fn remove(&self, ref_id: &str) -> rusqlite::Result<()> {
        self.db.execute("DELETE FROM words WHERE rowid IN (SELECT id FROM chunks WHERE ref_id=?1)", [ref_id])?;
        self.db.execute("DELETE FROM chunks WHERE ref_id=?1", [ref_id]).map(drop)
    }

    /// Newest first.
    pub fn list(&self, f: &Filter) -> rusqlite::Result<Vec<Chunk>> {
        let (from, to) = f.range.unwrap_or((f64::MIN, f64::MAX));
        let timed = f.range.is_some();
        let sql = format!("SELECT {FIELDS} FROM chunks WHERE site=?1 AND (NOT ?2 OR (starts < ?4 AND ends >= ?3)) ORDER BY starts DESC, ref_id");
        let mut q = self.db.prepare(&sql)?;
        let rows = q.query_map(params![f.site, timed, from, to], chunk)?;
        rows.filter(|c| c.as_ref().map_or(true, |c| f.allows(c))).collect()
    }

    /// Best word matches first.
    pub fn by_words(&self, f: &Filter, terms: &[String], limit: usize) -> rusqlite::Result<Vec<Chunk>> {
        if terms.is_empty() {
            return Ok(vec![]);
        }
        let query = terms.iter().map(|t| format!("\"{}\"", t.replace('"', ""))).collect::<Vec<_>>().join(" OR ");
        let fields = FIELDS.split(", ").map(|n| format!("c.{n}")).collect::<Vec<_>>().join(", ");
        let mut q = self.db.prepare(&format!(
            "SELECT {fields} FROM words w JOIN chunks c ON c.id=w.rowid WHERE words MATCH ?1 AND c.site=?2 ORDER BY bm25(words), c.starts DESC, c.ref_id"
        ))?;
        let rows = q.query_map(params![query, f.site], chunk)?;
        rows.filter(|c| c.as_ref().map_or(true, |c| f.allows(c))).take(limit).collect()
    }

    /// Nearest vectors first. Compares with every vector: fast enough up to about
    /// 100 000 events, see docs/06-rag.md.
    pub fn by_vector(&self, f: &Filter, v: &[f32], synonyms: bool, limit: usize) -> rusqlite::Result<Vec<Chunk>> {
        let mut q = self.db.prepare(&format!("SELECT {FIELDS}, vector, synonym_vector FROM chunks WHERE site=?1"))?;
        let rows = q.query_map([&f.site], |r| {
            let near = |i| Ok::<_, rusqlite::Error>(crate::text::cosine(v, &floats(r.get_ref(i)?.as_blob()?)));
            let best = if synonyms { near(11)?.max(near(12)?) } else { near(11)? };
            Ok((best, chunk(r)?))
        })?;
        let mut all = rows.filter(|c| c.as_ref().map_or(true, |(_, c)| f.allows(c))).collect::<rusqlite::Result<Vec<_>>>()?;
        all.sort_by(best_then_newest);
        Ok(all.into_iter().filter(|(near, _)| *near > 0.05).take(limit).map(|(_, c)| c).collect())
    }

    /// What was seen and led to no alert, newest first, with the reason.
    pub fn quiet(&self, f: &Filter) -> rusqlite::Result<Vec<Chunk>> {
        let mut q =
            self.db.prepare("SELECT ref_id, site, camera, zone, label, event_type, starts, ends, why FROM quiet WHERE site=?1 ORDER BY starts DESC, ref_id")?;
        let rows = q.query_map([&f.site], |r| {
            Ok(Chunk {
                kind: "event".into(),
                ref_id: r.get(0)?,
                site: r.get(1)?,
                camera: r.get(2)?,
                zone: r.get(3)?,
                label: r.get(4)?,
                event_type: r.get(5)?,
                starts: r.get(6)?,
                ends: r.get(7)?,
                text: r.get(8)?,
                synonyms: String::new(),
            })
        })?;
        rows.filter(|c| c.as_ref().map_or(true, |c| f.allows(c))).collect()
    }

    pub fn cameras(&self) -> Vec<String> {
        let mut q = self.db.prepare("SELECT DISTINCT camera FROM chunks WHERE camera IS NOT NULL ORDER BY 1").expect("fixed query");
        let rows = q.query_map([], |r| r.get(0)).map(|r| r.flatten().collect());
        rows.unwrap_or_default()
    }
}

pub fn local(t: f64, tz: Tz) -> DateTime<Tz> {
    DateTime::from_timestamp(t as i64, 0).unwrap_or_default().with_timezone(&tz)
}

pub fn midnight(d: NaiveDate, tz: Tz) -> f64 {
    // Where a clock change skips midnight, the day starts an hour later.
    let at = |h| tz.from_local_datetime(&d.and_time(NaiveTime::from_hms_opt(h, 0, 0).expect("a full hour"))).earliest();
    at(0).or_else(|| at(1)).map_or(0.0, |t| t.timestamp() as f64)
}

pub struct Indexer<'a> {
    pub index: &'a Index,
    pub semantics: &'a Semantics,
    /// The site graph with everything that follows from it.
    pub graph: &'a Graph,
    pub embedder: &'a dyn Embedder,
    pub multi_representation: bool,
    pub summaries: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Changed {
    pub new_or_changed: usize,
    pub removed: usize,
}

impl Indexer<'_> {
    /// Brings the index up to date with the store. `since` limits the work to what changed
    /// after that time; None compares everything and removes what is gone.
    pub fn events(&self, store: &Connection, since: Option<f64>) -> rusqlite::Result<Changed> {
        let mut q = store.prepare(
            "SELECT e.event_key, e.payload, a.topic, p.verdict, c.text FROM events e JOIN decisions d USING(event_key)
             LEFT JOIN alerts a USING(event_key) LEFT JOIN approvals p USING(event_key) LEFT JOIN captions c USING(event_key)
             WHERE d.decision='pass' AND (d.decided_at>=?1 OR a.created_at>=?1 OR p.decided_at>=?1 OR c.created_at>=?1)",
        )?;
        let rows = q.query_map([since.unwrap_or(f64::MIN)], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Option<String>>(4)?))
        })?;
        self.quiet_events(store, since)?;
        let (mut changed, mut days, mut there) = (Changed::default(), BTreeSet::new(), BTreeSet::new());
        let tx = self.index.db.unchecked_transaction()?;
        for row in rows {
            let (key, payload, topic, verdict, caption) = row?;
            let c = self.event(&key, &serde_json::from_str(&payload).unwrap_or_default(), topic.as_deref(), verdict.as_deref());
            let day = local(c.starts.unwrap_or_default(), self.semantics.timezone()).date_naive();
            there.insert(c.ref_id.clone());
            if let Some(said) = caption {
                let clip = Chunk {
                    kind: "clip".into(),
                    ref_id: format!("clip:{key}"),
                    text: mask(&format!("Picture of camera {}: {said}", c.camera.as_deref().map_or("", |c| self.semantics.about.name(c).unwrap_or(c)))),
                    ..c.clone()
                };
                there.insert(clip.ref_id.clone());
                changed.new_or_changed += usize::from(self.index.put(&clip, self.embedder)?);
            }
            if self.index.put(&c, self.embedder)? {
                changed.new_or_changed += 1;
                days.insert(day);
            }
        }
        if since.is_none() {
            let mut q = self.index.db.prepare("SELECT ref_id, starts FROM chunks WHERE kind IN ('event','clip') AND site=?1")?;
            let known = q.query_map([self.semantics.site()], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
            for (gone, starts) in known.into_iter().filter(|(id, _)| !there.contains(id)) {
                self.index.remove(&gone)?;
                changed.removed += 1;
                days.insert(local(starts, self.semantics.timezone()).date_naive());
            }
        }
        if self.summaries {
            self.summarize(&days)?;
        }
        tx.commit()?;
        Ok(changed)
    }

    fn quiet_events(&self, store: &Connection, since: Option<f64>) -> rusqlite::Result<()> {
        let tx = self.index.db.unchecked_transaction()?;
        if since.is_none() {
            tx.execute("DELETE FROM quiet", [])?;
        }
        let mut q = store.prepare(
            "SELECT e.event_key, e.payload, d.payload FROM events e JOIN decisions d USING(event_key) WHERE d.decision<>'pass' AND d.decided_at>=?1",
        )?;
        let rows = q.query_map([since.unwrap_or(f64::MIN)], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
        for row in rows {
            let (key, event, decision) = row?;
            let (e, d): (Value, Value) = (serde_json::from_str(&event).unwrap_or_default(), serde_json::from_str(&decision).unwrap_or_default());
            let (camera, starts) = (e["camera"].as_str().unwrap_or_default(), e["started_at"].as_f64().unwrap_or_default());
            tx.execute(
                "INSERT OR REPLACE INTO quiet VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![
                    key,
                    self.site_of(camera),
                    camera,
                    e["zone"].as_str(),
                    e["label"].as_str(),
                    e["event_type"].as_str(),
                    starts,
                    starts + e["duration_s"].as_f64().unwrap_or_default(),
                    why(d["reason"].as_str().unwrap_or_default())
                ],
            )?;
        }
        drop(q);
        tx.commit()
    }

    fn event(&self, key: &str, e: &Value, topic: Option<&str>, verdict: Option<&str>) -> Chunk {
        let text = |name: &str| e[name].as_str().unwrap_or_default().to_string();
        let (kind, label, camera, zone) = (text("event_type"), text("label"), text("camera"), e["zone"].as_str().map(String::from));
        let (starts, seconds) = (e["started_at"].as_f64().unwrap_or_default(), e["duration_s"].as_f64().unwrap_or_default());
        let state = match (topic, verdict) {
            (_, Some("approved")) => ", confirmed as real",
            (_, Some(_)) => ", answered as a false alarm",
            (Some(TOPIC_PENDING), None) => ", waits for an answer",
            _ => "",
        };
        let sentence = format!(
            "{}: {label} in {}, camera {}, {}, for {seconds:.0} s when it was reported{state}",
            title(&kind),
            zone.as_deref().map_or("no zone".into(), |z| self.semantics.called(z)),
            self.semantics.about.name(&camera).unwrap_or(&camera),
            local(starts, self.semantics.timezone()).format("%a %-d %b %Y %H:%M"),
        );
        let mut synonyms = BTreeSet::new();
        if self.multi_representation {
            let g = &self.semantics.glossary;
            let class = zone.as_deref().and_then(|z| self.semantics.zones().find(|(n, _)| *n == z)).map(|(_, class)| zone_concept(class));
            for concept in [g.resolve(&label), g.resolve(&kind), class.as_deref()].into_iter().flatten() {
                synonyms.extend(g.labels(concept).iter().cloned());
            }
        }
        Chunk {
            kind: "event".into(),
            ref_id: key.into(),
            site: self.site_of(&camera),
            camera: Some(camera),
            zone,
            label: Some(label),
            event_type: Some(kind),
            starts: Some(starts),
            ends: Some(starts + seconds),
            text: sentence,
            synonyms: synonyms.into_iter().collect::<Vec<_>>().join(", "),
        }
    }

    /// From the graph: a camera hangs in a zone, the zone is in a site, so the camera is too.
    fn site_of(&self, camera: &str) -> String {
        let camera = format!("<{}>", gates::iri("camera", camera));
        let mut places = self.graph.objects(&camera, &arv("locatedIn")).filter(|p| self.graph.has(p, TYPE, &arv("Site")));
        let site = places.next().and_then(|s| s.trim_end_matches('>').rsplit('/').next());
        site.unwrap_or(self.semantics.site()).to_string()
    }

    /// Days, nights (18:00 to 06:00) and weeks that hold one of these days.
    fn summarize(&self, days: &BTreeSet<NaiveDate>) -> rusqlite::Result<()> {
        let (tz, site) = (self.semantics.timezone(), self.semantics.site());
        let mut periods = BTreeMap::new();
        for d in days {
            let (next, before) = (*d + Days::new(1), *d - Days::new(1));
            periods.insert(format!("summary:day:{d}"), (d.format("%A %-d %B %Y").to_string(), midnight(*d, tz), midnight(next, tz)));
            for evening in [before, *d] {
                let from = midnight(evening, tz) + 18.0 * 3600.0;
                periods.insert(
                    format!("summary:night:{evening}"),
                    (format!("Night from {} to {}", evening.format("%A %-d %B %Y"), (evening + Days::new(1)).format("%A")), from, from + 12.0 * 3600.0),
                );
            }
            let monday = *d - Days::new(d.weekday().num_days_from_monday().into());
            periods.insert(
                format!("summary:week:{monday}"),
                (format!("Week from {}", monday.format("%A %-d %B %Y")), midnight(monday, tz), midnight(monday + Days::new(7), tz)),
            );
        }
        for (ref_id, (name, from, to)) in periods {
            let events = self.index.list(&Filter { site: site.into(), kinds: vec!["event".into()], range: Some((from, to)), ..Default::default() })?;
            // An event belongs to the period in which it starts.
            let events: Vec<_> = events.into_iter().filter(|e| e.starts.is_some_and(|s| s >= from)).collect();
            if events.is_empty() {
                self.index.remove(&ref_id)?;
                continue;
            }
            let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
            for e in &events {
                *kinds
                    .entry(format!(
                        "{} in {}",
                        title(e.event_type.as_deref().unwrap_or_default()),
                        e.zone.as_deref().map_or("no zone".into(), |z| self.semantics.called(z))
                    ))
                    .or_default() += 1;
            }
            let mut kinds: Vec<_> = kinds.into_iter().collect();
            kinds.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let parts = kinds.iter().map(|(what, n)| format!("{n} x {what}")).collect::<Vec<_>>().join(", ");
            let clock = |e: Option<&Chunk>| local(e.and_then(|e| e.starts).unwrap_or_default(), tz).format("%a %H:%M").to_string();
            let waiting = events.iter().filter(|e| e.text.ends_with("waits for an answer")).count();
            let text = format!(
                "{name}: {} event{}. {parts}. First {}, last {}. {waiting} still wait{} for an answer",
                events.len(),
                if events.len() == 1 { "" } else { "s" },
                clock(events.last()),
                clock(events.first()),
                if waiting == 1 { "s" } else { "" },
            );
            self.index.put(
                &Chunk { kind: "summary".into(), ref_id, site: site.into(), starts: Some(from), ends: Some(to), text, ..Default::default() },
                self.embedder,
            )?;
        }
        Ok(())
    }

    /// The cameras, areas and opening hours of the settings page, one source each.
    fn setup(&self) -> Vec<(String, String, String)> {
        let about = &self.semantics.about;
        if about.is_empty() {
            return vec![];
        }
        let many = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
        let named = |names: Vec<String>| if names.is_empty() { String::new() } else { format!(": {}", names.join(", ")) };
        // "2027-01-26" looks like a phone number to mask()
        let day = |d: &String| d.parse::<NaiveDate>().map_or_else(|_| d.clone(), |d| d.format("%-d %b %Y").to_string());
        let cameras: Vec<_> = about.cameras.iter().map(|c| c.name.clone()).collect();
        let areas: Vec<_> = about.areas().map(|(c, a)| format!("{} on camera {}", a.name, c.name)).collect();
        let hours = if about.hours.is_empty() { "No opening hours are set".to_string() } else { format!("Opening hours: {}", about.hours.join(", ")) };
        let closed = if about.closed_on.is_empty() {
            String::new()
        } else {
            format!(". Closed days: {}", about.closed_on.iter().map(day).collect::<Vec<_>>().join(", "))
        };
        let mut out = vec![
            (setup_ref("camera", ""), format!("{} {}", many(cameras.len(), "camera"), named(cameras.clone())).replace(" :", ":"), String::new()),
            (setup_ref("area", ""), format!("{} {}", many(areas.len(), "area"), named(areas.clone())).replace(" :", ":").trim().into(), String::new()),
            (setup_ref("hours", ""), format!("{hours}{closed}"), "holidays, closing time".into()),
        ];
        out.extend(about.cameras.iter().map(|c| (setup_ref("camera", &c.id), c.sentence(), String::new())));
        out.extend(about.areas().map(|(c, a)| (setup_ref("area", &a.id), a.sentence(&c.name), String::new())));
        out
    }

    /// Every part under a "## " heading of DIR/<site>/*.md is one source.
    pub fn documents(&self, dir: &Path) -> Result<Changed, String> {
        let site = self.semantics.site();
        let (mut changed, mut there) = (Changed::default(), BTreeSet::new());
        let files = match std::fs::read_dir(dir.join(site)) {
            Ok(files) => files.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "md")).collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
            Err(e) => return Err(e.to_string()),
        };
        for file in files {
            let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(&file).map_err(|e| format!("{name}: {e}"))?;
            let about = text.lines().next().unwrap_or_default().trim_start_matches('#').trim().to_string();
            for part in format!("\n{text}").split("\n## ").skip(1) {
                let (heading, body) = part.split_once('\n').unwrap_or((part, ""));
                let slug = crate::text::words(heading).join("-");
                let body = body.split_whitespace().collect::<Vec<_>>().join(" ");
                if body.is_empty() {
                    continue;
                }
                let c = Chunk {
                    kind: "document".into(),
                    ref_id: format!("doc:{name}#{slug}"),
                    site: site.into(),
                    text: mask(&format!("{}: {body}", heading.trim())),
                    synonyms: about.clone(),
                    ..Default::default()
                };
                there.insert(c.ref_id.clone());
                changed.new_or_changed += usize::from(self.index.put(&c, self.embedder).map_err(|e| e.to_string())?);
            }
        }
        for (ref_id, text, synonyms) in self.setup() {
            let c = Chunk { kind: "document".into(), ref_id, site: site.into(), text: mask(&text), synonyms, ..Default::default() };
            there.insert(c.ref_id.clone());
            changed.new_or_changed += usize::from(self.index.put(&c, self.embedder).map_err(|e| e.to_string())?);
        }
        let gone = self.index.list(&Filter { site: site.into(), kinds: vec!["document".into()], ..Default::default() }).map_err(|e| e.to_string())?;
        for c in gone.iter().filter(|c| !there.contains(&c.ref_id)) {
            self.index.remove(&c.ref_id).map_err(|e| e.to_string())?;
            changed.removed += 1;
        }
        Ok(changed)
    }
}

/// The source for a camera, an area, or all of them. It is named like a part of a site document.
pub fn setup_ref(kind: &str, id: &str) -> String {
    match (kind, id) {
        (one, "") => format!("doc:settings#{}s", one.trim_end_matches('s')),
        _ => format!("doc:settings#{kind}-{id}"),
    }
}

/// high_value -> HighValueZone, as in ontology.owl.ttl
pub fn zone_concept(class: &str) -> String {
    class.split('_').filter(|w| !w.is_empty()).map(|w| w[..1].to_uppercase() + &w[1..]).collect::<String>() + "Zone"
}

/// Why nothing came of it, in words. The rule names are those of the guardrail engine.
fn why(reason: &str) -> &'static str {
    let first = reason.split(',').next().unwrap_or_default().trim();
    match first {
        "actionable_type" => "it was too short for the rule of this area, or no rule asks for it",
        "alert_wanted" => "this area is only counted",
        "min_duration" | "emitted_status" => "it was too short",
        "min_score" => "the camera was not sure enough",
        "known_zone" => "it was in no area",
        "cooldown" => "there was an alert for the same thing a moment before",
        "" => "the fixed rules let it pass by",
        _ => "it could not be judged safely",
    }
}
