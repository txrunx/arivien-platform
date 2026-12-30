//! BUG-02: a ticket for an alert whose area was changed or removed before anybody answered. The
//! real shapes and the real site graph, once as they were and once after the change.

use console::shapes_agree;
use event_store::gates::{event_ld, tool_ld, ShaclReport};
use event_store::{NormalizedEvent, Store};
use semantic_validator::Validator;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

struct Site {
    dir: tempfile::TempDir,
    store: Store,
}

fn edit(file: PathBuf, change: impl Fn(&str) -> String) {
    let text = fs::read_to_string(&file).unwrap();
    let new = change(&text);
    assert_ne!(text, new, "{}", file.display());
    fs::write(file, new).unwrap();
}

/// The rules of the site after `kind` was written for the stock room. None: the area is removed.
fn rules(dir: &Path, kind: Option<(&str, &str)>) -> Validator {
    for f in ["ontology.owl.ttl", "kg.rdf.ttl", "glossary.ttl", "zones.yaml", "events.yaml", "thresholds.yaml"] {
        fs::copy(format!("{ROOT}/semantics/{f}"), dir.join(f)).unwrap();
    }
    let lines = |t: &str, with: &str, new: String| t.lines().map(|l| if l.contains(with) { new.clone() } else { l.into() }).collect::<Vec<_>>().join("\n");
    let (yaml, graph) = match kind {
        Some((class, in_graph)) => (format!("  stock_room: {{ class: {class} }}"), format!("zone:stock_room a arv:{in_graph} ; arv:locatedIn site:main .")),
        None => Default::default(),
    };
    edit(dir.join("zones.yaml"), |t| lines(t, "stock_room:", yaml.clone()));
    edit(dir.join("kg.rdf.ttl"), |t| lines(&t.replace(", zone:stock_room", "").replace("zone:stock_room, ", ""), "zone:stock_room", graph.clone()));
    Validator::load(dir, format!("{ROOT}/policies")).unwrap()
}

fn event(change: Value) -> NormalizedEvent {
    let mut e = json!({"event_id": "1.5-a", "trace_id": "t", "event_type": "unauthorized_presence", "status": "emitted", "lifecycle": "end", "camera": "dock",
        "zone": "stock_room", "label": "person", "score": 0.9, "started_at": 1000.0, "duration_s": 12.0, "semantics_version": "", "redacted_snapshot_ref": null});
    e.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
    serde_json::from_value(e).unwrap()
}

fn ask(v: &Validator, data: &Value) -> ShaclReport {
    ShaclReport::read(v.validate(&data.to_string()).unwrap()).unwrap()
}

fn ticket(v: &Validator, e: &NormalizedEvent) -> ShaclReport {
    ask(v, &tool_ld(e, 0, "create_ticket", Some(&e.key())))
}

/// An alert that came in while the stock room was closed
fn site(e: &NormalizedEvent) -> Site {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("s.db")).unwrap();
    let then = Validator::load(format!("{ROOT}/semantics"), format!("{ROOT}/policies")).unwrap();
    let data = event_ld(e, Some("Person"));
    store.save_event(e).unwrap();
    store.save_shacl(&e.key(), "event", &data, &ask(&then, &data)).unwrap();
    assert!(ticket(&then, e).conforms || e.duration_s < 5.0);
    Site { dir, store }
}

#[test]
fn a_changed_or_removed_area_does_not_stop_the_ticket_of_an_older_alert() {
    let e = event(json!({}));
    for kind in [Some(("watched", "WatchedZone")), Some(("public", "PublicZone")), None] {
        let s = site(&e);
        let today = ticket(&rules(s.dir.path(), kind), &e);
        assert_eq!(today.messages, ["unauthorized presence needs a restricted zone"], "this is what the report shows: {kind:?}");
        assert_eq!(shapes_agree(&today, &e, &s.store), Ok(()), "{kind:?}");
    }
}

#[test]
fn an_event_that_nobody_checked_then_gets_no_ticket_now() {
    let (e, other) = (event(json!({})), event(json!({"event_id": "2.5-b"})));
    let s = site(&other);
    let today = ticket(&rules(s.dir.path(), None), &e);
    assert_eq!(shapes_agree(&today, &e, &s.store), Err("unauthorized presence needs a restricted zone".into()));
}

#[test]
fn an_event_that_was_refused_then_stays_refused() {
    let e = event(json!({"duration_s": 2.0}));
    let s = site(&e);
    assert_eq!(s.store.accepted_by(&e.key()).unwrap(), None);
    assert!(shapes_agree(&ticket(&rules(s.dir.path(), None), &e), &e, &s.store).is_err());
}

#[test]
fn every_other_objection_still_stops_the_ticket() {
    let e = event(json!({}));
    let s = site(&e);
    let today = rules(s.dir.path(), None);
    for bad in [json!({"duration_s": 2.0}), json!({"score": 0.2}), json!({"zone": null}), json!({"raw_payload": {"plate": "x"}})] {
        assert!(shapes_agree(&ticket(&today, &event(bad.clone())), &e, &s.store).is_err(), "{bad}");
    }
}
