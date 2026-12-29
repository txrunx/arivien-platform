//! The real ontology, site graph and shapes against tests/golden-set/semantics.jsonl.

use semantic_validator::{graph::arv, Validator};
use serde_json::{json, Value};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn validator() -> Validator {
    Validator::load(format!("{ROOT}/semantics"), format!("{ROOT}/policies")).unwrap()
}

#[test]
fn golden_cases() {
    let v = validator();
    for line in std::fs::read_to_string(format!("{ROOT}/tests/golden-set/semantics.jsonl")).unwrap().lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let report = v.validate(&case["data"].to_string()).unwrap();
        assert_eq!(report["sh:conforms"], case["conforms"], "{}: {report}", case["name"]);
        assert!(report["sh:result"].to_string().contains(case["message"].as_str().unwrap()), "{}: {report}", case["name"]);
    }
}

/// Random messages. What is right was said by other programs, pyshacl 0.40.2 and owlrl 7.6.2,
/// with the same ontology, site graph and shapes: our engine must judge like the standards.
#[test]
fn random_cases_are_judged_like_the_reference_engines() {
    let v = validator();
    let text = std::fs::read_to_string(format!("{ROOT}/tests/golden-set/semantics-random.jsonl")).unwrap();
    let wrong: Vec<_> = text
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|case| v.validate(&case["data"].to_string()).unwrap()["sh:conforms"] != case["conforms"])
        .map(|case| case["name"].to_string())
        .collect();
    assert!(text.lines().count() == 300 && wrong.is_empty(), "{wrong:?}");
}

#[test]
fn a_camera_in_a_zone_is_in_the_site() {
    let new = json!({"@context": {"@vocab": "https://arivien.local/ns#"}, "@id": "https://arivien.local/id/camera/new", "locatedIn": {"@id": "https://arivien.local/id/zone/stock_room"}});
    let found = validator().infer(&new.to_string()).unwrap();
    assert!(found.contains(&["<https://arivien.local/id/camera/new>".into(), arv("locatedIn"), "<https://arivien.local/id/site/main>".into()]), "{found:?}");
}

#[test]
fn a_message_cannot_change_the_ontology() {
    let v = validator();
    for data in [
        json!({"@id": "https://arivien.local/id/zone/entrance", "@type": "https://arivien.local/ns#RestrictedZone"}),
        json!({"@id": "https://arivien.local/ns#New", "http://www.w3.org/2000/01/rdf-schema#subClassOf": {"@id": "https://arivien.local/ns#Event"}}),
    ] {
        assert!(v.validate(&data.to_string()).unwrap_err().contains("may not change"));
    }
}

#[test]
fn a_context_from_the_network_is_refused() {
    assert!(validator().validate(r#"{"@context": "https://example.com/c.jsonld", "@id": "urn:x", "name": "y"}"#).is_err());
}

/// Copies semantics and policies, changes one file, and loads the copy.
fn load_with(file: &str, from: &str, to: &str) -> Result<Validator, String> {
    let dir = tempfile::tempdir().unwrap();
    for folder in ["semantics", "policies", "policies/shacl"] {
        std::fs::create_dir_all(dir.path().join(folder)).unwrap();
        for f in std::fs::read_dir(format!("{ROOT}/{folder}")).unwrap().flatten().filter(|f| f.path().is_file()) {
            std::fs::copy(f.path(), dir.path().join(folder).join(f.file_name())).unwrap();
        }
    }
    let path = dir.path().join(file);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(from), "{file} has no {from:?}");
    std::fs::write(&path, text.replace(from, to)).unwrap();
    Validator::load(dir.path().join("semantics"), dir.path().join("policies"))
}

#[test]
fn files_that_disagree_stop_the_service() {
    for (file, from, to, says) in [
        ("semantics/zones.yaml", "stock_room: { class: restricted }", "stock_room: { class: public }", "stock_room"),
        ("semantics/kg.rdf.ttl", "zone:entrance a arv:PublicZone", "zone:door a arv:PublicZone", "entrance"),
        ("policies/policy.json", "\"unauthorized_presence\", ", "", "high-risk"),
        ("policies/shacl/guardrails.shacl.ttl", "sh:maxCount 1", "sh:maxLength 1", "not supported"),
        ("semantics/kg.rdf.ttl", "arv:hangsIn zone:loading_dock", "arv:hangsIn zone:loading_dock, zone:entrance", "one zone only"),
    ] {
        let error = load_with(file, from, to).err().unwrap_or_default();
        assert!(error.contains(says), "{file}: {error:?}");
    }
}

#[test]
fn an_empty_message_is_not_valid() {
    assert!(validator().validate("{}").is_err());
}

#[test]
fn the_inferred_file_is_up_to_date() {
    let file = std::fs::read_to_string(format!("{ROOT}/semantics/kg.inferred.ttl")).unwrap_or_default();
    assert_eq!(file, validator().inferred_file(), "run: make kg-infer");
}
