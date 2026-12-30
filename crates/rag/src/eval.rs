//! Measures the answers with labelled questions: tests/rag-golden. The events and the
//! clock are fixed, so the numbers only change when the code or the settings change.

use crate::index::{Filter, Index, Indexer};
use crate::text::HashEmbedder;
use crate::{Config, Engine, Flags, RagAnswer, RagFilters, RagQuery, Route};
use chrono::{NaiveDateTime, TimeZone};
use event_store::semantics::Semantics;
use event_store::{EventStatus, GuardrailDecision, GuardrailOutcome, Lifecycle, NormalizedEvent, Store, TOPIC_NOTIFY, TOPIC_PENDING};
use rusqlite::Connection;
use semantic_validator::Validator;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// 23 December 2026, 10:00 on site.
const NOW: &str = "2026-12-23T10:00";

pub const LEAST_RECALL: f64 = 0.9;
pub const LEAST_PRECISION: f64 = 0.9;
pub const LEAST_ABSTENTION: f64 = 0.95;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub name: String,
    pub query: String,
    pub filters: RagFilters,
    /// None: any way is fine.
    pub route: Option<Route>,
    pub expected: Vec<String>,
    pub abstain: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Numbers {
    pub recall: f64,
    pub precision: f64,
    pub mrr: f64,
    pub citations: f64,
    pub faithfulness: f64,
    pub abstention: f64,
    pub routes: f64,
}

impl Numbers {
    pub fn good(&self) -> bool {
        self.recall >= LEAST_RECALL
            && self.precision >= LEAST_PRECISION
            && self.citations == 1.0
            && self.faithfulness == 1.0
            && self.abstention >= LEAST_ABSTENTION
    }

    pub fn row(&self) -> String {
        format!(
            "{:>8.2} {:>9.2} {:>5.2} {:>9.2} {:>8.2} {:>10.2} {:>6.2}",
            self.recall, self.precision, self.mrr, self.citations, self.faithfulness, self.abstention, self.routes
        )
    }
}

pub const HEAD: &str = "recall@5 precision   MRR citations faithful abstention routes";

pub struct Site {
    pub semantics: Semantics,
    validator: Validator,
    root: PathBuf,
    store: PathBuf,
    pub now: f64,
}

pub struct Run {
    pub numbers: Numbers,
    pub answers: Vec<(Case, RagAnswer)>,
}

fn rows<T: serde::de::DeserializeOwned>(file: &Path) -> Result<Vec<T>, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    text.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).map_err(|e| format!("{l}: {e}"))).collect()
}

impl Site {
    /// `root` is the repository. The databases go to `work`, an empty folder.
    pub fn build(root: &Path, work: &Path) -> Result<Self, String> {
        let semantics = Semantics::load(root.join("semantics"))?;
        let validator = Validator::load(root.join("semantics"), root.join("policies"))?;
        let at = |t: &str| {
            let t = NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M").map_err(|e| format!("{t}: {e}"))?;
            semantics.timezone().from_local_datetime(&t).single().map(|t| t.timestamp() as f64).ok_or("this time does not exist".to_string())
        };
        let store_file = work.join("store.db");
        let store = Store::open(&store_file).map_err(|e| e.to_string())?;
        for row in rows::<Value>(&root.join("tests/rag-golden/corpus.jsonl"))? {
            let text = |n: &str| row[n].as_str().unwrap_or_default().to_string();
            let e = NormalizedEvent {
                event_id: text("id"),
                trace_id: text("id"),
                event_type: serde_json::from_value(row["event_type"].clone()).map_err(|e| e.to_string())?,
                status: EventStatus::Emitted,
                lifecycle: Lifecycle::End,
                camera: text("camera"),
                zone: row["zone"].as_str().map(String::from),
                label: text("label"),
                score: Some(0.9),
                started_at: at(&text("start"))?,
                duration_s: row["duration_s"].as_f64().unwrap_or_default(),
                semantics_version: String::new(),
                redacted_snapshot_ref: None,
                went_on: false,
                raw_payload: Some(json!({"after": {"sub_label": "Asha", "plate": "KA01"}})),
            };
            let passed = !row["alert"].is_null();
            let d = GuardrailDecision {
                event_id: e.event_id.clone(),
                event_type: e.event_type,
                trace_id: e.trace_id.clone(),
                decision: if passed { GuardrailOutcome::Pass } else { GuardrailOutcome::Suppress },
                reason: String::new(),
                rules: vec![],
                pii_actions: vec![],
                semantics_version: String::new(),
                shacl_report_id: None,
                decided_at: e.started_at,
            };
            let save = || {
                store.save_event(&e)?;
                store.save_decision(&e, &d)?;
                if passed {
                    let topic = if row["alert"] == "pending" { TOPIC_PENDING } else { TOPIC_NOTIFY };
                    store.save_alert(&e, topic, &json!({}))?;
                }
                if let Some(v) = row["verdict"].as_str() {
                    store.save_approval(&e.key(), "asha", v, e.started_at, "{}", "")?;
                }
                Ok::<_, rusqlite::Error>(())
            };
            save().map_err(|e| e.to_string())?;
        }
        let now = at(NOW)?;
        Ok(Self { semantics, validator, root: root.into(), store: store_file, now })
    }

    pub fn index(&self, file: &Path, config: &Config) -> Result<Index, String> {
        let index = Index::open(file).map_err(|e| e.to_string())?;
        let indexer = Indexer {
            index: &index,
            semantics: &self.semantics,
            graph: self.validator.graph(),
            embedder: &HashEmbedder,
            multi_representation: config.flags.multi_representation,
            summaries: config.flags.summaries,
        };
        let store = Connection::open(&self.store).map_err(|e| e.to_string())?;
        indexer.events(&store, None).map_err(|e| e.to_string())?;
        indexer.documents(&self.root.join("site-docs"))?;
        // One event belongs to another site. It is in the index, and must never come out.
        index.db.execute("UPDATE chunks SET site='berlin' WHERE camera='b1'", []).map_err(|e| e.to_string())?;
        Ok(index)
    }

    pub fn run(&self, index: &Index, config: &Config) -> Result<Run, String> {
        let engine = Engine { index, semantics: &self.semantics, graph: self.validator.graph(), config, embedder: &HashEmbedder };
        // The same rule as policies/rego/retrieval_scope.rego. The real OPA is asked in make acceptance.
        let scope = |own: &str, wanted: &str, _: &[&str]| Ok(own == wanted);
        let everything = index.list(&Filter { site: self.semantics.site().into(), ..Default::default() }).map_err(|e| e.to_string())?;
        let mut answers = vec![];
        for case in rows::<Case>(&self.root.join("tests/rag-golden/queries.jsonl"))? {
            let a = engine.ask(&RagQuery { text: case.query.clone(), filters: case.filters.clone(), budget: None, trace_id: None }, self.now, &scope)?;
            answers.push((case, a));
        }
        let share = |part: f64, all: usize| if all == 0 { 1.0 } else { part / all as f64 };
        let with: Vec<_> = answers.iter().filter(|(c, _)| !c.abstain).collect();
        let answered: Vec<_> = answers.iter().filter(|(_, a)| !a.abstained).collect();
        let hits = |c: &Case, a: &RagAnswer| a.citations.iter().filter(|x| c.expected.contains(&x.ref_id)).count() as f64;
        // Every reference exists, says what is stored, and stands in the answer.
        let honest = |a: &RagAnswer| {
            !a.citations.is_empty()
                && a.citations
                    .iter()
                    .all(|c| everything.iter().any(|k| k.ref_id == c.ref_id && k.text == c.snippet) && a.answer.contains(&format!("[{}]", c.ref_id)))
        };
        // Every line is a stored text. The line with the number of events is ours, and the one that
        // tells which word was taken for a typing mistake.
        let ours = |l: &str| l.starts_with("I read \"") || l.ends_with(':') && l.split(' ').next().is_some_and(|n| n.parse::<usize>().is_ok());
        let faithful = |a: &RagAnswer| {
            a.answer.lines().filter(|l| !ours(l)).all(|l| a.citations.iter().any(|c| l.trim_start_matches("- ") == format!("{} [{}]", c.snippet, c.ref_id)))
        };
        let numbers = Numbers {
            recall: share(with.iter().map(|(c, a)| hits(c, a) / c.expected.len().min(5) as f64).sum(), with.len()),
            precision: share(answered.iter().map(|(c, a)| hits(c, a) / a.citations.len() as f64).sum(), answered.len()),
            mrr: share(
                with.iter().map(|(c, a)| a.citations.iter().position(|x| c.expected.contains(&x.ref_id)).map_or(0.0, |p| 1.0 / (p + 1) as f64)).sum(),
                with.len(),
            ),
            citations: share(answered.iter().filter(|(_, a)| honest(a)).count() as f64, answered.len()),
            faithfulness: share(answered.iter().filter(|(_, a)| faithful(a)).count() as f64, answered.len()),
            abstention: share(answers.iter().filter(|(c, a)| c.abstain == a.abstained).count() as f64, answers.len()),
            routes: share(answers.iter().filter(|(c, a)| c.route.is_none_or(|r| r == a.route)).count() as f64, answers.len()),
        };
        Ok(Run { numbers, answers })
    }
}

/// Each part switched to the other side alone: what does it add?
pub fn switched(config: &Config) -> Vec<(String, Config)> {
    type Flag = fn(&mut Flags) -> &mut bool;
    let flags: [(&str, Flag); 8] = [
        ("routing", |f| &mut f.routing),
        ("hybrid", |f| &mut f.hybrid),
        ("multi_query", |f| &mut f.multi_query),
        ("rag_fusion", |f| &mut f.rag_fusion),
        ("multi_representation", |f| &mut f.multi_representation),
        ("summaries", |f| &mut f.summaries),
        ("rerank", |f| &mut f.rerank),
        ("self_correction", |f| &mut f.self_correction),
    ];
    let other = |(name, flag): (&str, Flag)| {
        let mut c = config.clone();
        let on = flag(&mut c.flags);
        let was = std::mem::replace(on, !*on);
        (format!("{} {name}", if was { "without" } else { "with" }), c)
    };
    flags.into_iter().map(other).collect()
}
