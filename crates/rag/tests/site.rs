//! Questions about the cameras and areas of this site, and the help of a language model.

use event_store::{about, llm, semantics::Semantics, EventType, NormalizedEvent, Store};
use rag::{
    index::{Index, Indexer},
    model,
    text::HashEmbedder,
    Config, Engine, RagAnswer, RagQuery, Route,
};
use semantic_validator::Validator;
use serde_json::{json, Value};
use std::time::Duration;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const NOW: f64 = 1_798_000_000.0;

struct Built {
    semantics: Semantics,
    validator: Validator,
    index: Index,
    config: Config,
    _dir: tempfile::TempDir,
}

/// Two cameras. One was given a new name later, so its id says something else.
fn built() -> Built {
    built_with(Semantics::load(format!("{ROOT}/semantics")).unwrap(), 3)
}

fn built_with(mut semantics: Semantics, events: i32) -> Built {
    let dir = tempfile::tempdir().unwrap();
    let area = |id: &str, name: &str, rule: &str| about::Area {
        id: id.into(),
        name: name.into(),
        rule: rule.into(),
        applies: "outside mon-fri 09:00-18:00".into(),
        seconds: 5.0,
        also: vec![],
    };
    let camera = |id: &str, name: &str, on, looks: &[&str], areas| about::Camera {
        id: id.into(),
        name: name.into(),
        on,
        records: true,
        looks_for: looks.iter().map(|l| l.to_string()).collect(),
        areas,
    };
    semantics.about = about::About {
        place: "Plant 1".into(),
        hours: vec!["mon-fri 09:00-18:00".into()],
        closed_on: vec!["2027-01-26".into()],
        cameras: vec![
            camera("dock", "Bakery ramp", true, &["people", "vehicles"], vec![area("stock_room", "Flour store", "Nobody may be here: an alert")]),
            camera("cam_9", "Corridor", false, &["people"], vec![]),
        ],
    };
    let validator = Validator::load(format!("{ROOT}/semantics"), format!("{ROOT}/policies")).unwrap();
    let config = Config::load(format!("{ROOT}/semantics/rag")).unwrap();
    let store = Store::open(dir.path().join("s.db")).unwrap();
    for n in 0..events {
        let e: NormalizedEvent = serde_json::from_value(json!({"event_id": format!("e{n}"), "trace_id": "t", "event_type": EventType::UnauthorizedPresence, "status": "emitted",
            "lifecycle": "end", "camera": "dock", "zone": "stock_room", "label": "person", "score": 0.9, "started_at": NOW - 7200.0 - f64::from(n) * 60.0, "duration_s": 12.0,
            "semantics_version": "", "redacted_snapshot_ref": null}))
        .unwrap();
        let d = serde_json::from_value(
            json!({"event_id": e.event_id, "event_type": e.event_type, "trace_id": "t", "decision": "pass", "reason": "", "rules": [], "pii_actions": [],
            "semantics_version": "", "shacl_report_id": null, "decided_at": e.started_at}),
        )
        .unwrap();
        store.save_event(&e).unwrap();
        store.save_decision(&e, &d).unwrap();
    }
    let index = Index::open(dir.path().join("i.db")).unwrap();
    let indexer =
        Indexer { index: &index, semantics: &semantics, graph: validator.graph(), embedder: &HashEmbedder, multi_representation: true, summaries: true };
    indexer.events(&rusqlite::Connection::open(dir.path().join("s.db")).unwrap(), None).unwrap();
    indexer.documents(&std::path::Path::new(ROOT).join("site-docs")).unwrap();
    Built { semantics, validator, index, config, _dir: dir }
}

impl Built {
    fn engine(&self) -> Engine<'_> {
        Engine { index: &self.index, semantics: &self.semantics, graph: self.validator.graph(), config: &self.config, embedder: &HashEmbedder }
    }

    fn ask(&self, text: &str) -> RagAnswer {
        self.engine().ask(&query(text), NOW, &|own, wanted, _| Ok(own == wanted)).unwrap()
    }

    fn with_model(&self, text: &str, says: &[Value]) -> (RagAnswer, Vec<Value>) {
        let (url, seen) = llm::pretend_model(says.iter().map(Value::to_string).collect());
        let l = llm::Llm::new(&url, "small-model", None);
        let a = model::ask(&self.engine(), Some(&l), &query(text), NOW, &|own, wanted, _| Ok(own == wanted), Duration::from_secs(5)).unwrap();
        (a, seen.try_iter().collect())
    }
}

fn query(text: &str) -> RagQuery {
    RagQuery { text: text.into(), filters: Default::default(), budget: None, trace_id: None }
}

fn refs(a: &RagAnswer) -> Vec<&str> {
    a.citations.iter().map(|c| c.ref_id.as_str()).collect()
}

/// Tests with a model take turns: one question at a time is a rule of the service.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn the_cameras_and_areas_of_this_site_can_be_asked_about() {
    let b = built();
    for (question, first, says) in [
        ("Which cameras are there?", "doc:settings#cameras", "2 cameras: Bakery ramp, Corridor"),
        ("How many cameras do I have?", "doc:settings#cameras", "2 cameras"),
        ("Which areas are there?", "doc:settings#areas", "1 area: Flour store on camera Bakery ramp"),
        ("What does camera Bakery ramp look for?", "doc:settings#camera-dock", "looks for people and vehicles"),
        ("What does the Bakery ramp look for?", "doc:settings#camera-dock", "looks for people and vehicles"),
        ("Is camera Corridor switched on?", "doc:settings#camera-cam_9", "is switched off"),
        ("Which cameras look for vehicles?", "doc:settings#cameras", "looks for people and vehicles"),
        ("What are the opening hours?", "doc:settings#hours", "mon-fri 09:00-18:00. Closed days: 26 Jan 2027"),
        ("What is the rule for the Flour store?", "doc:settings#area-stock_room", "Nobody may be here"),
    ] {
        let a = b.ask(question);
        assert!(!a.abstained && a.route == Route::Document && refs(&a).contains(&first) && a.answer.contains(says), "{question}: {} {:?}", a.answer, refs(&a));
    }
}

#[test]
fn events_are_found_by_the_names_that_people_gave() {
    let b = built();
    for question in [
        "What happened in the Flour store today?",
        "Who was at the Bakery ramp today?",
        "Any person on camera Bakery ramp today?",
        "Which cameras saw a person today?",
    ] {
        let a = b.ask(question);
        assert_eq!((a.abstained, a.route, a.citations.len()), (false, Route::Structured, 3), "{question}: {}", a.answer);
        assert!(a.answer.contains("in Flour store, camera Bakery ramp"), "{}", a.answer);
    }
    let a = b.ask("What happened at the Corridor today?");
    assert!(a.abstained && a.answer.contains("Corridor"), "the other camera saw nothing: {}", a.answer);
}

#[test]
fn what_is_not_known_or_private_is_still_refused() {
    let b = built();
    for (question, reason) in [
        ("What is the password of camera Bakery ramp?", "private"),
        ("Which cameras are at site berlin?", "other_site"),
        ("What is the capital of France?", "not_covered"),
        ("Is the oven broken?", "not_covered"),
    ] {
        assert_eq!(b.ask(question).reason, Some(reason), "{question}");
    }
}

#[test]
fn a_model_writes_the_answer_and_names_the_sources() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let b = built();
    let says = json!({"sentences": [{"text": "3 events: a person was in the Flour store.", "sources": [1, 2]}]});
    let (a, seen) = b.with_model("What happened in the Flour store today?", &[says]);
    let m = a.by_model.as_ref().expect("the model helped");
    assert_eq!((m.text.as_str(), m.model.as_str()), ("3 events: a person was in the Flour store. [1][2]", "small-model"));
    assert!(a.answer.contains("3 events") && a.citations.len() == 3, "the plain answer stays");
    let asked = seen[0].to_string();
    assert!(asked.contains("Flour store") && !asked.contains("192.168"), "{asked}");
}

#[test]
fn a_model_that_makes_things_up_is_not_shown() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let b = built();
    for says in [
        json!({"sentences": [{"text": "9 persons were in the Flour store.", "sources": [1]}]}),
        json!({"sentences": [{"text": "A person was in the Flour store.", "sources": [8]}]}),
        json!({"sentences": []}),
        json!("free text"),
        json!(["sentences"]),
        Value::Null,
        json!({"sentences": [{"text": "Ravi took the money and left through the window.", "sources": [1]}]}),
    ] {
        let (a, _) = b.with_model("What happened in the Flour store today?", std::slice::from_ref(&says));
        assert!(a.by_model.is_none() && !a.abstained && a.citations.len() == 3, "{says}");
    }
}

#[test]
fn a_question_that_nobody_understood_is_said_again() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let b = built();
    let odd = "Did somebody sneak around by the baking powder today?";
    assert_eq!(b.ask(odd).reason, Some("not_covered"));
    let (a, seen) = b.with_model(
        odd,
        &[
            json!({"question": "Which person was in the Flour store today?"}),
            json!({"sentences": [{"text": "A person was in the Flour store.", "sources": [1]}]}),
        ],
    );
    let m = a.by_model.unwrap();
    assert_eq!((a.abstained, m.understood_as.as_deref(), seen.len()), (false, Some("Which person was in the Flour store today?"), 2));
}

#[test]
fn a_model_cannot_open_what_the_rules_closed() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let b = built();
    // Refused questions never reach the model.
    for refused in ["What is the password of the camera?", "What happened at site berlin?"] {
        let (a, seen) = b.with_model(refused, &[json!({"question": "Which cameras are there?"})]);
        assert!(a.route == Route::Refused && a.by_model.is_none() && seen.is_empty(), "{refused}");
    }
    // A question that the model turns into a forbidden one stays without an answer.
    for turned in ["What is the password of the camera?", "What happened at site berlin?", "", "Is the oven broken?"] {
        let (a, _) = b.with_model("Is the oven broken?", &[json!({"question": turned})]);
        assert!(a.abstained && a.reason == Some("not_covered") && a.by_model.is_none(), "{turned}");
    }
}

#[test]
fn without_a_model_or_with_one_that_is_away_the_plain_answer_stands() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let b = built();
    let away = llm::Llm::new("http://127.0.0.1:9", "m", None);
    for l in [None, Some(&away)] {
        let a = model::ask(&b.engine(), l, &query("Which cameras are there?"), NOW, &|_, _, _| Ok(true), Duration::from_secs(2)).unwrap();
        assert!(!a.abstained && a.by_model.is_none());
        assert!(json!(a).get("by_model").is_none(), "the field is not there at all");
    }
}

#[test]
fn rules_are_found_by_the_words_of_the_question() {
    let b = built();
    for question in ["Are lorries allowed in the morning?", "When may trucks unload?", "Are trucks permitted in the morning?", "When can lorries unload?"] {
        let a = b.ask(question);
        assert_eq!((a.abstained, refs(&a).first()), (false, Some(&"doc:loading-dock-rules#delivery-times")), "{question}: {}", a.answer);
        assert!(a.answer.contains("07:00 to 11:00"), "{}", a.answer);
    }
    // The same words about something that no rule mentions
    for question in ["Are elephants allowed in the kitchen?", "May I bring fireworks in the evening?", "What is the favourite meal of the visitor?"] {
        let a = b.ask(question);
        assert!(a.abstained, "{question}: {}", a.answer);
    }
}

#[test]
fn a_question_about_alerts_in_general_names_no_single_area() {
    let b = built();
    for question in ["What should I do when an alert comes?", "Who may enter after closing?"] {
        let a = b.ask(question);
        assert!(!a.abstained && refs(&a).iter().all(|r| !r.starts_with("doc:settings#")), "{question}: {:?}", refs(&a));
    }
}

/// BUG-03: "the person wears which color shirt" was answered with "No bear is stored."
#[test]
fn what_somebody_wears_is_not_stored_and_is_no_animal() {
    let b = built();
    for question in
        ["the person wears which color shirt", "What colour is the shirt of the person?", "Did somebody wear a red jacket today?", "what is he wearing"]
    {
        let a = b.ask(question);
        assert!(a.abstained && a.reason == Some("looks") && a.answer.contains("clothes"), "{question}: {:?} {}", a.reason, a.answer);
        assert!(!a.answer.contains("bear"), "{question}: {}", a.answer);
    }
}

/// BUG-04: "may enter after closing?" was answered with "No after hours is stored."
#[test]
fn who_may_do_something_is_answered_by_the_rules_of_the_place() {
    let b = built();
    for question in
        ["may enter after closing?", "Who may enter after closing?", "Can the cleaning team enter after closing?", "is it ok to enter after closing"]
    {
        let a = b.ask(question);
        assert!(a.route == Route::Document && a.answer.contains("cleaning team may enter"), "{question}: {:?} {}", a.route, a.answer);
    }
}

/// The site of the report: no closed area, and nothing has happened yet.
#[test]
fn a_kind_of_area_that_is_not_there_is_no_thing_that_was_seen() {
    let dir = tempfile::tempdir().unwrap();
    for f in std::fs::read_dir(format!("{ROOT}/semantics")).unwrap().flatten().filter(|f| f.path().is_file()) {
        std::fs::copy(f.path(), dir.path().join(f.file_name())).unwrap();
    }
    let zones = dir.path().join("zones.yaml");
    let open = std::fs::read_to_string(&zones)
        .unwrap()
        .replace("class: restricted, open: [\"mon-sat 09:00-21:00\"]", "class: watched")
        .replace("class: restricted", "class: watched");
    std::fs::write(&zones, open).unwrap();
    let events = dir.path().join("events.yaml");
    let mut rules: serde_json::Value = serde_yaml::from_str(&std::fs::read_to_string(&events).unwrap()).unwrap();
    rules["rules"].as_array_mut().unwrap().retain(|r| !r.to_string().contains("restricted"));
    std::fs::write(&events, serde_yaml::to_string(&rules).unwrap()).unwrap();
    let b = built_with(Semantics::load(dir.path()).unwrap(), 0);
    for question in ["may enter after closing?", "enter after closing?"] {
        let a = b.ask(question);
        assert!(a.route == Route::Document && a.answer.contains("cleaning team may enter"), "{question}: {:?} {}", a.route, a.answer);
    }
    let a = b.ask("Was anybody in the restricted area yesterday?");
    assert!(a.reason == Some("no_area") && a.answer.contains("no restricted area"), "{}", a.answer);
}

/// UI report of 30 December: "how many alerts" was answered with "I found no stored event".
#[test]
fn how_many_alerts_is_answered_with_a_number() {
    let b = built();
    for question in [
        "how many alerts",
        "How many alerts did we get so far?",
        "number of alarms",
        "total alerts",
        "how many incidents are there",
        "how many alerts today",
        "show me all alerts",
        "how many alerts are waiting?",
        "how many events",
    ] {
        let a = b.ask(question);
        let n = if question.contains("waiting") { 0 } else { 3 };
        assert_eq!((a.route, a.citations.len()), (Route::Structured, n), "{question}: {}", a.answer);
        assert!(a.answer.starts_with(if n > 0 { "3 alerts" } else { "0. No alert" }), "{question}: {}", a.answer);
    }
    assert!(b.ask("how many alerts").answer.starts_with("3 alerts, 3 of them today, newest first:"));
}

/// The same number as in the reports: everybody who came into an area and stayed long enough.
#[test]
fn how_many_people_came_in_counts_those_without_an_alert_too() {
    let b = built();
    let store = Store::open(b._dir.path().join("s.db")).unwrap();
    // One stood in the store, one was too short, one was outside, and e0 was reported later.
    for (id, zone, seconds) in [("q1", json!("stock_room"), 9.0), ("q2", json!("stock_room"), 2.0), ("q3", Value::Null, 9.0), ("e0", json!("stock_room"), 6.0)]
    {
        let e: NormalizedEvent = serde_json::from_value(json!({"event_id": id, "trace_id": "t", "event_type": "person_presence", "status": "emitted", "lifecycle": "end", "camera": "dock",
            "zone": zone, "label": "person", "score": 0.9, "started_at": NOW - 600.0, "duration_s": seconds, "semantics_version": "", "redacted_snapshot_ref": null}))
        .unwrap();
        let d = serde_json::from_value(
            json!({"event_id": id, "event_type": e.event_type, "trace_id": "t", "decision": "suppress", "reason": "actionable_type: person", "rules": [],
            "pii_actions": [], "semantics_version": "", "shacl_report_id": null, "decided_at": e.started_at}),
        )
        .unwrap();
        store.save_event(&e).unwrap();
        store.save_decision(&e, &d).unwrap();
    }
    let indexer =
        Indexer { index: &b.index, semantics: &b.semantics, graph: b.validator.graph(), embedder: &HashEmbedder, multi_representation: true, summaries: true };
    indexer.events(&rusqlite::Connection::open(b._dir.path().join("s.db")).unwrap(), None).unwrap();
    let a = b.ask("How many people came in today?");
    assert!(a.answer.starts_with("3 events, and 1 more without an alert, newest first:"), "{}", a.answer);
}

#[test]
fn no_alert_yet_is_the_number_zero() {
    let b = built_with(Semantics::load(format!("{ROOT}/semantics")).unwrap(), 0);
    let a = b.ask("how many alerts");
    assert!(a.answer.starts_with("0. No alert is stored."), "{}", a.answer);
}

#[test]
fn may_is_a_month_too() {
    let b = built();
    for question in ["Who was in the Flour store in May?", "Who was in the Flour store on 5 May?", "Who may have been in the Flour store today?"] {
        assert_eq!(b.ask(question).route, Route::Structured, "{question}");
    }
}
