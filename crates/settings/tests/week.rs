//! A made-up plant with a made-up week, 24 to 30 December 2026, from the settings page to the
//! answers on the page Ask. `tests/synthetic-week` says what should come out: that was worked
//! out from the documents, by a program that shares nothing with Arivien.

use event_store::gates::{event_ld, ShaclReport};
use event_store::{llm, semantics::Semantics, GuardedEvent, GuardrailOutcome, NormalizedEvent, Store, TOPIC_NOTIFY, TOPIC_PENDING};
use frigate_normalizer::Normalizer;
use guardrail_engine::{apply_cooldown, apply_shapes, guard};
use harness::{hermes::Hermes, policy::*, run, Budget, Gate};
use rag::{index::Index, index::Indexer, text::HashEmbedder, Config, Engine, RagQuery};
use semantic_validator::Validator;
use serde_json::{json, Value};
use settings::{model, render};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
/// Wednesday 30 December, 15:00 on site
const NOW: f64 = 1_798_623_000.0;

struct Week {
    semantics: Semantics,
    validator: Validator,
    /// What the guardrails said to each visit
    found: BTreeMap<String, Vec<GuardedEvent>>,
    unreadable: usize,
    wanted: Vec<Value>,
    index: Index,
    dir: tempfile::TempDir,
}

fn file(name: &str) -> String {
    std::fs::read_to_string(format!("{ROOT}/tests/synthetic-week/{name}")).unwrap()
}

fn build() -> Week {
    let (root, dir) = (Path::new(ROOT), tempfile::tempdir().unwrap());
    let mut site = model::from_screen(serde_json::from_str(&file("site.json")).unwrap()).unwrap();
    site.complete(&model::Settings::default());
    assert!(site.problems().is_empty(), "{:?}", site.problems());
    let rules = dir.path().join("semantics");
    std::fs::create_dir(&rules).unwrap();
    render::semantics(&site, &root.join("semantics"), &root.join("policies"), &rules, 1).unwrap();
    let semantics = Semantics::load(&rules).unwrap();
    let validator = Validator::load(&rules, root.join("policies")).unwrap();
    let store = Store::open(dir.path().join("s.db")).unwrap();
    let mut normalizer = Normalizer::new(semantics.clone(), 300.0);
    let (mut found, mut unreadable) = (BTreeMap::<_, Vec<_>>::new(), 0);
    for line in file("events.jsonl").lines() {
        let Ok(m) = serde_json::from_str::<Value>(line) else {
            unreadable += 1;
            continue;
        };
        for e in normalizer.message(&m, m["after"]["frame_time"].as_f64().unwrap()).unwrap() {
            // Like the service does it
            let mut g = guard(&e, Ok(&semantics));
            apply_cooldown(&mut g, store.alerted_nearby(&e, semantics.cooldown()).unwrap().as_deref());
            let report = validator.validate(&event_ld(&g.event, semantics.glossary.resolve(&e.label)).to_string());
            apply_shapes(&mut g, report.and_then(ShaclReport::read));
            store.save_event(&NormalizedEvent::redacted(&e)).unwrap();
            store.save_decision(&e, &g.decision).unwrap();
            // A message that comes twice is one event: the store and the harness know its key.
            let all: &mut Vec<GuardedEvent> = found.entry(e.event_id.clone()).or_default();
            all.retain(|old| old.event.key() != e.key());
            all.push(g);
        }
    }
    let index = Index::open(dir.path().join("i.db")).unwrap();
    let indexer =
        Indexer { index: &index, semantics: &semantics, graph: validator.graph(), embedder: &HashEmbedder, multi_representation: true, summaries: true };
    indexer.events(&rusqlite::Connection::open(dir.path().join("s.db")).unwrap(), None).unwrap();
    indexer.documents(&root.join("site-docs")).unwrap();
    Week { semantics, validator, found, unreadable, wanted: serde_json::from_str(&file("expected.json")).unwrap(), index, dir }
}

fn week() -> MutexGuard<'static, Week> {
    static WEEK: OnceLock<Mutex<Week>> = OnceLock::new();
    WEEK.get_or_init(|| Mutex::new(build())).lock().unwrap_or_else(|e| e.into_inner())
}

/// The site is 5:30 h ahead of UTC. 1 December 2026 is day 1.
fn day(t: &Value) -> i64 {
    ((t["start"].as_f64().unwrap() + 19_800.0) / 86_400.0) as i64 - 20_787
}

impl Week {
    fn ask(&self, question: &str) -> String {
        let config = Config::load(format!("{ROOT}/semantics/rag")).unwrap();
        let engine = Engine { index: &self.index, semantics: &self.semantics, graph: self.validator.graph(), config: &config, embedder: &HashEmbedder };
        let q = RagQuery { text: question.into(), filters: Default::default(), budget: None, trace_id: None };
        engine.ask(&q, NOW, &|own, wanted, _| Ok(own == wanted)).unwrap().answer
    }

    fn alerts(&self) -> impl Iterator<Item = &GuardedEvent> {
        self.found.values().flatten().filter(|g| g.decision.decision == GuardrailOutcome::Pass)
    }
}

/// The number at the start of an answer. "No ..." is 0.
fn number(answer: &str) -> usize {
    let line = answer.lines().find(|l| l.starts_with(|c: char| c.is_ascii_digit())).unwrap_or_default();
    line.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or(0)
}

#[test]
fn every_visit_gives_the_alert_that_the_documents_promise() {
    let w = week();
    let mut wrong = vec![];
    for t in &w.wanted {
        let id = t["id"].as_str().unwrap();
        let alerts: Vec<_> = w.alerts().filter(|g| g.event.event_id == id).map(|g| json!([g.event.event_type.name(), g.event.zone])).collect();
        let want = if t["alert"] == true { vec![json!([t["kind"], t["zone"]])] } else { vec![] };
        if alerts != want {
            wrong.push(format!("{id} ({}): {alerts:?} instead of {want:?}", t["why"]));
        }
    }
    assert!(w.wanted.len() > 150 && wrong.is_empty(), "{} of {} wrong:\n{}", wrong.len(), w.wanted.len(), wrong.join("\n"));
}

#[test]
fn an_unreadable_message_stops_nothing_and_no_name_is_kept() {
    let w = week();
    assert_eq!(w.unreadable, 1);
    assert!(!std::fs::read(w.dir.path().join("s.db")).unwrap().windows(7).any(|b| b == b"Zorblax"));
}

/// Counts the wanted alerts of these days and compares them with the answer.
fn compare(what: &str, fits: impl Fn(&Value) -> bool) {
    let (w, mut wrong) = (week(), vec![]);
    for (when, from, to) in [
        ("this week", 28, 30),
        ("last week", 21, 27),
        ("this month", 1, 30),
        ("since Friday", 25, 30),
        ("since 28 December", 28, 30),
        ("before 28 December", 1, 27),
        ("on 28 December", 28, 28),
        ("from 25 to 27 December", 25, 27),
        ("on Saturday", 26, 26),
        ("last weekend", 26, 27),
        ("today", 30, 30),
        ("yesterday", 29, 29),
        ("the day before yesterday", 28, 28),
    ] {
        let there = |t: &&Value| t["alert"] == true && t["start"].as_f64().unwrap() < NOW && fits(t) && (from..=to).contains(&day(t));
        let (want, answer) = (w.wanted.iter().filter(there).count(), w.ask(&format!("How many {what} {when}?")));
        if number(&answer) != want {
            wrong.push(format!("{when}: {want} were there, the answer is: {}", answer.chars().take(200).collect::<String>()));
        }
    }
    assert!(wrong.is_empty(), "{what}\n{}", wrong.join("\n"));
}

#[test]
fn people_in_a_closed_area_are_counted_right() {
    compare("people were in the narcotics store", |t| t["zone"] == "narcotics_store");
}

#[test]
fn people_in_the_corridor_are_counted_right() {
    compare("people waited in the corridor", |t| t["zone"] == "corridor");
}

#[test]
fn waiting_vehicles_are_counted_right() {
    compare("vehicles waited", |t| t["kind"] == "vehicle_dwell");
}

#[test]
fn an_area_that_does_not_exist_is_not_another_one() {
    let answer = week().ask("How many people were on the roof this week?");
    assert!(number(&answer) == 0 && answer.contains("roof"), "{answer}");
}

#[test]
fn an_empty_answer_says_what_was_looked_for() {
    let answer = week().ask("How many vehicles waited on Saturday?");
    assert!(answer.starts_with("0. No vehicle (vehicle waits at the dock) from Sat 26 Dec 2026"), "{answer}");
}

// ---- Hermes over the same week ----

struct Local<'a>(&'a Validator, &'a Policy);

impl Gate for Local<'_> {
    fn shapes(&mut self, _: &str, data: &Value) -> Result<ShaclReport, String> {
        ShaclReport::read(self.0.validate(&data.to_string())?)
    }
    fn tool(&mut self, name: &str) -> Result<Verdict, String> {
        Ok(self.1.tool(name))
    }
    fn approval(&mut self, event_type: &str, reasons: &[String], waiting: &[String]) -> Result<bool, String> {
        Ok(serious(event_type) || !reasons.is_empty() || !waiting.is_empty())
    }
    fn semantics(&mut self, _: &str) -> Result<bool, String> {
        Ok(true)
    }
}

fn serious(event_type: &str) -> bool {
    ["unauthorized_presence", "potential_concealment"].contains(&event_type)
}

/// For each alert: is it serious, where did it go, and what does it say?
fn with_model(claim: &str) -> Vec<(bool, &'static str, String)> {
    let w = week();
    let policy = Policy::load(format!("{ROOT}/policies/policy.json")).unwrap();
    let budget = Budget { steps: 8, tokens: 4000, cost_usd: 0.05, time: Duration::from_secs(20) };
    let say = |action: &str, text: &str| json!({"action": action, "number": 24, "text": text}).to_string();
    let one = |g: &GuardedEvent| {
        let bad = serious(&g.event.event_type.name());
        let first = if bad { "request_human_review" } else { "send_notification" };
        let (url, _seen) = llm::pretend_model(vec![say(first, ""), say("finish", claim), say("finish", claim)]);
        let mut agent = Hermes { model: llm::Llm::new(&url, "m", None), prompt: "Choose.".into() };
        let a = run(g, &mut agent, Some(&policy), &mut Local(&w.validator, &policy), budget, |_, _| Ok(json!({"count": 0})));
        (bad, a.topic(), a.summary)
    };
    w.alerts().map(one).collect()
}

#[test]
fn with_hermes_every_serious_alert_waits_for_a_person_and_no_other_one() {
    let all = with_model("Something was seen.");
    assert!(all.iter().any(|a| a.0) && all.iter().any(|a| !a.0));
    assert!(all.iter().all(|(bad, topic, _)| *topic == if *bad { TOPIC_PENDING } else { TOPIC_NOTIFY }), "{all:?}");
}

#[test]
fn no_false_word_of_a_model_reaches_an_alert() {
    for (_, _, summary) in with_model("77 people broke in, and the police was notified.") {
        assert!(!summary.contains("77 people") && !summary.contains("police"), "{summary}");
    }
}
