//! The labelled questions of tests/rag-golden, and what must never come out.

use rag::{eval::*, index::Index, text::HashEmbedder, Config, Engine, RagBudget, RagQuery, Route};
use semantic_validator::Validator;
use std::path::Path;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

struct Built {
    site: Site,
    index: Index,
    config: Config,
    _dir: tempfile::TempDir,
}

fn built() -> Built {
    let dir = tempfile::tempdir().unwrap();
    let config = Config::load(format!("{ROOT}/semantics/rag")).unwrap();
    let site = Site::build(Path::new(ROOT), dir.path()).unwrap();
    let index = site.index(&dir.path().join("i.db"), &config).unwrap();
    Built { site, index, config, _dir: dir }
}

#[test]
fn golden_questions() {
    let b = built();
    let run = b.site.run(&b.index, &b.config).unwrap();
    assert!(run.numbers.good(), "{HEAD}\n{}", run.numbers.row());
}

#[test]
fn every_record_fits_its_schema() {
    let b = built();
    let all = b.index.list(&rag::index::Filter { site: "main".into(), ..Default::default() }).unwrap();
    assert!(all.len() > 10);
    for c in all {
        assert_eq!(event_store::schema::problems(&event_store::schema::load("memory-record"), &serde_json::json!(c)), [""; 0]);
    }
}

#[test]
fn nothing_private_is_in_the_index() {
    let b = built();
    let all: String = b.index.db.query_row("SELECT group_concat(ref_id || text || synonyms || coalesce(label,'')) FROM chunks", [], |r| r.get(0)).unwrap();
    // The camera message of each test event holds this name and this number plate.
    assert!(!["Asha", "asha", "KA01", "raw", "snapshot", "payload"].iter().any(|p| all.contains(p)), "{all}");
}

#[test]
fn a_suppressed_event_is_not_indexed() {
    let b = built();
    assert_eq!(b.index.db.query_row("SELECT COUNT(*) FROM chunks WHERE ref_id LIKE 'x01%'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

fn ask(b: &Built, text: &str, budget: Option<RagBudget>, scope: &rag::Scope) -> rag::RagAnswer {
    let v = Validator::load(format!("{ROOT}/semantics"), format!("{ROOT}/policies")).unwrap();
    let e = Engine { index: &b.index, semantics: &b.site.semantics, graph: v.graph(), config: &b.config, embedder: &HashEmbedder };
    e.ask(&RagQuery { text: text.into(), filters: Default::default(), budget, trace_id: None }, b.site.now, scope).unwrap()
}

#[test]
fn without_opa_there_is_no_answer() {
    let a = ask(&built(), "trucks yesterday", None, &|_, _, _| Err("down".into()));
    assert_eq!((a.abstained, a.route, a.reason), (true, Route::Refused, Some("scope_unavailable")));
}

#[test]
fn a_question_can_only_make_the_budget_smaller() {
    let b = built();
    let budget = |n| Some(RagBudget { top_k: n, max_rerank: 1000, max_context_tokens: 100_000, max_loops: 99 });
    let count = |n| ask(&b, "person", budget(n), &|_, _, _| Ok(true)).citations.len();
    assert_eq!((count(2), count(500)), (2, b.config.budget.top_k));
}

#[test]
fn of_two_equal_answers_the_newest_comes_first() {
    let entry = |id: &str, starts| (0.8, rag::index::Chunk { ref_id: id.into(), starts: Some(starts), ..Default::default() });
    let mut found = [entry("a", 1.0), entry("b", 2.0)];
    found.sort_by(rag::index::best_then_newest);
    assert_eq!(found[0].1.ref_id, "b");
}

#[test]
fn an_event_that_is_gone_leaves_the_index() {
    let b = built();
    let dir = tempfile::tempdir().unwrap();
    let v = Validator::load(format!("{ROOT}/semantics"), format!("{ROOT}/policies")).unwrap();
    let store = dir.path().join("empty.db");
    event_store::Store::open(&store).unwrap();
    let indexer = rag::index::Indexer {
        index: &b.index,
        semantics: &b.site.semantics,
        graph: v.graph(),
        embedder: &HashEmbedder,
        multi_representation: true,
        summaries: true,
    };
    indexer.events(&rusqlite::Connection::open(&store).unwrap(), None).unwrap();
    assert_eq!((b.index.count("event"), b.index.count("summary")), (1, 0)); // the one left is of the other site
}

#[test]
fn a_part_that_is_not_built_cannot_be_switched_on() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("prompts")).unwrap();
    std::fs::copy(format!("{ROOT}/semantics/rag/prompts/answers.yaml"), dir.path().join("prompts/answers.yaml")).unwrap();
    let text = std::fs::read_to_string(format!("{ROOT}/semantics/rag/retrievers.yaml")).unwrap();
    std::fs::write(dir.path().join("retrievers.yaml"), text.replace("hyde: false", "hyde: true")).unwrap();
    assert!(Config::load(dir.path()).unwrap_err().contains("not built"));
}

#[test]
fn an_empty_answer_says_what_was_looked_for() {
    let b = built();
    let ask = |t: &str| ask(&b, t, None, &|_, _, _| Ok(true));
    let none = ask("How many boats were there yesterday?");
    assert!(none.abstained && none.answer.starts_with("0. No boat from ") && none.answer.contains("does not prove"), "{}", none.answer);
    let now = ask("Is there a person in the stock room right now?");
    assert!(now.abstained && now.answer.contains("page Live"), "{}", now.answer);
}

#[test]
fn an_empty_answer_names_what_else_is_stored() {
    let b = built();
    let ask = |t: &str| ask(&b, t, None, &|_, _, _| Ok(true));
    let wait = ask("How much loitering was there in the stock room this month?");
    assert!(wait.abstained && wait.answer.starts_with("No ") && wait.answer.contains("stored for the rest of your question"), "{}", wait.answer);
    // Who was in a closed area came in too.
    let came = ask("How many people came in yesterday?");
    assert!(
        !came.abstained && came.answer.starts_with("2 events, newest first") && came.citations.iter().all(|c| c.snippet.contains("person")),
        "{}",
        came.answer
    );
    let what = ask("Which camera is active?");
    assert!(what.abstained && what.answer.contains("for example"), "{}", what.answer);
}

#[test]
fn what_led_to_no_alert_is_found_only_when_somebody_asks_for_it() {
    let b = built();
    let ask = |t: &str| ask(&b, t, None, &|_, _, _| Ok(true));
    let dog = ask("Was there a dog last night?");
    assert!(dog.abstained && dog.citations.is_empty() && dog.answer.contains("seen without an alert"), "{}", dog.answer);
    let ignored = ask("Which animals were ignored?");
    assert!(!ignored.abstained && ignored.citations.iter().any(|c| c.ref_id.starts_with("x01")), "{}", ignored.answer);
}

#[test]
fn a_bus_that_the_camera_calls_a_truck_is_found_with_a_note() {
    let b = built();
    let a = ask(&b, "How many buses waited at the dock yesterday?", None, &|_, _, _| Ok(true));
    assert!(!a.abstained && a.answer.contains("all vehicles are listed") && a.citations.len() == 2, "{}", a.answer);
}

#[test]
fn a_new_installation_says_what_is_missing() {
    let b = built();
    let ask = |t: &str| ask(&b, t, None, &|_, _, _| Ok(true));
    let (cameras, areas) = (ask("Which cameras are there?"), ask("Which areas are there?"));
    assert!(!cameras.abstained && cameras.answer.contains("No camera is set up"), "{}", cameras.answer);
    assert!(!areas.abstained && areas.answer.contains("stock room") && areas.answer.contains("zones.yaml"), "{}", areas.answer);
}

#[test]
fn a_corrected_word_is_told() {
    let b = built();
    let ask = |t: &str| ask(&b, t, None, &|_, _, _| Ok(true));
    let a = ask("truk at the loadng dock yesterday");
    assert!(a.answer.contains(r#""truk" as "truck""#), "{}", a.answer);
    assert!(!ask("trucks at the loading dock yesterday").answer.contains("I read"));
}

#[test]
fn an_area_that_does_not_exist_is_named() {
    let b = built();
    for t in ["What happened on the roof?", "What happened on the roof yesterday?", "Who was on the roof on 1 November?"] {
        let a = ask(&b, t, None, &|_, _, _| Ok(true));
        assert_eq!((a.reason, a.answer.contains("about roof")), (Some("not_covered"), true), "{t}: {}", a.answer);
    }
}

#[test]
fn near_an_area_is_the_area_too() {
    let b = built();
    let refs = |t: &str| ask(&b, t, None, &|_, _, _| Ok(true)).citations.into_iter().map(|c| c.ref_id).collect::<Vec<_>>();
    assert!(refs("Who was near the stock room this week?").contains(&"e01:unauthorized_presence".to_string()));
    assert!(!refs("Who was next to the stock room this week?").contains(&"e01:unauthorized_presence".to_string()));
}
