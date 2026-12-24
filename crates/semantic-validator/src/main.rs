//! arivien-semantic-validator: POST /validate, /infer and /glossary/resolve, GET /health.

use event_store::{env, telemetry, web};
use semantic_validator::Validator;
use serde_json::{json, Value};
use std::time::Instant;

const SERVICE: &str = "arivien-semantic-validator";

fn main() {
    let address = env("VALIDATOR_ADDR", "0.0.0.0:8080");
    web::health_command(&address);
    // A mistake in the ontology or in a shape must not run: stop, and nothing passes.
    let v = Validator::load(env("SEMANTICS_DIR", "/semantics"), env("POLICIES_DIR", "/policies")).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    });
    match std::env::args().nth(1).as_deref() {
        Some("--infer") => return print!("{}", v.inferred_file()),
        Some("--check") => return check(&v, &std::env::args().nth(2).expect("which file with cases?")),
        _ => {}
    }
    telemetry::log(SERVICE, "info", "starting", json!({"version": v.version(), "shapes": v.shape_names()}));
    event_store::semantics::restart_on_change(SERVICE, env("SEMANTICS_DIR", "/semantics"));
    telemetry::zero("shacl_validations_total", "conforms", &["true", "false", "error"]);
    telemetry::serve_metrics();
    web::serve(&address, 4, || |method: &str, path: &str, body: &str| answer(&v, method, path, body));
}

fn answer(v: &Validator, method: &str, path: &str, body: &str) -> (u16, Value) {
    let bad = |e: String| (400, json!({ "error": e }));
    match (method, path) {
        ("GET", "/health") => (200, json!({"ok": true, "version": v.version(), "shapes": v.shape_names()})),
        ("POST", "/validate") => {
            let started = Instant::now();
            let report = v.validate(body);
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            telemetry::observe("shacl_validation_latency_ms", ms);
            match report {
                Ok(mut r) => {
                    telemetry::add("shacl_validations_total", "conforms", if r["sh:conforms"] == true { "true" } else { "false" }, 1.0);
                    r["arv:tookMs"] = json!((ms * 1000.0).round() / 1000.0);
                    (200, r)
                }
                Err(e) => {
                    telemetry::add("shacl_validations_total", "conforms", "error", 1.0);
                    bad(e)
                }
            }
        }
        ("POST", "/infer") => match v.infer(body) {
            Ok(facts) => (200, json!({ "inferred": facts })),
            Err(e) => bad(e),
        },
        ("POST", "/glossary/resolve") => {
            let asked: Value = serde_json::from_str(body).unwrap_or_default();
            match v.glossary.resolve(asked["term"].as_str().unwrap_or_default()) {
                Some(c) => (200, json!({"uri": format!("{}{c}", event_store::glossary::NS), "labels": v.glossary.labels(c)})),
                None => (404, json!({"error": "this word is not in the glossary"})),
            }
        }
        _ => (404, json!({"error": "not found"})),
    }
}

/// Runs tests/golden-set/semantics.jsonl and measures the time.
fn check(v: &Validator, file: &str) {
    let text = std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{file}: {e}"));
    let (mut wrong, mut times) = (0, vec![]);
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let case: Value = serde_json::from_str(line).expect("one JSON object in each line");
        let started = Instant::now();
        let report = v.validate(&case["data"].to_string()).unwrap_or_else(|e| json!({"sh:conforms": false, "sh:result": [{"sh:resultMessage": e}]}));
        times.push(started.elapsed().as_secs_f64() * 1000.0);
        let ok = report["sh:conforms"] == case["conforms"] && report["sh:result"].to_string().contains(case["message"].as_str().unwrap_or_default());
        println!(
            "{:<44} {:<13} {}",
            case["name"].as_str().unwrap_or("?"),
            if report["sh:conforms"] == true { "conforms" } else { "refused" },
            if ok { "ok" } else { "WRONG" }
        );
        if !ok {
            println!("  {report}");
            wrong += 1;
        }
    }
    let slowest = times.iter().copied().fold(0.0, f64::max);
    println!(
        "{} cases, {wrong} wrong, {} shapes, slowest {slowest:.2} ms, mean {:.2} ms",
        times.len(),
        v.shape_names().len(),
        times.iter().sum::<f64>() / times.len() as f64
    );
    std::process::exit(i32::from(wrong > 0 || times.is_empty()));
}
