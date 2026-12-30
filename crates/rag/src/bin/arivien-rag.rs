//! arivien-rag: POST /query (answer with sources), POST /search (sources only), GET /health.
//! It sees the index only: no event store, no internet.

use event_store::{env, env_num, gates::Gates, llm::Llm, now, semantics::Semantics, telemetry, web};
use rag::{index::Index, text::HashEmbedder, Config, Engine, RagQuery};
use semantic_validator::Validator;
use serde_json::{json, Value};
use std::time::Duration;

const SERVICE: &str = "arivien-rag";
/// The indexer looks every ten seconds. After this long it must have stopped.
const TOO_OLD_S: f64 = 180.0;

fn main() {
    let address = env("RAG_ADDR", "0.0.0.0:8080");
    web::health_command(&address);
    let load = || {
        let dir = env("SEMANTICS_DIR", "/semantics");
        let config = Config::load(format!("{dir}/rag"))?;
        Ok::<_, String>((Semantics::load(&dir)?, Validator::load(&dir, env("POLICIES_DIR", "/policies"))?, config))
    };
    let (semantics, validator, config) = load().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    });
    let gates = Gates::from_env();
    telemetry::log(SERVICE, "info", "starting", json!({"version": config.version, "site": semantics.site()}));
    event_store::semantics::restart_on_change(SERVICE, env("SEMANTICS_DIR", "/semantics"));
    telemetry::zero("rag_queries_total", "route", &["structured", "graph", "summary", "document", "semantic", "refused"]);
    telemetry::zero("rag_abstain_total", "reason", &["nothing_found", "not_covered", "private", "other_site", "scope_unavailable", "looks", "no_area"]);
    telemetry::serve_metrics();
    // A model takes seconds. Enough hands stay free for the health check and the assistant.
    let (llm, wait) = (Llm::from_env("AGENT"), Duration::from_secs_f64(env_num("RAG_MODEL_SECONDS", 25.0).clamp(1.0, 120.0)));
    web::serve(&address, 6, || {
        let index = Index::open(env("INDEX_PATH", "/index/rag.db")).expect("index");
        let (semantics, validator, config, gates, llm) = (&semantics, &validator, &config, &gates, llm.as_ref());
        move |method: &str, path: &str, body: &str| {
            let engine = Engine { index: &index, semantics, graph: validator.graph(), config, embedder: &HashEmbedder };
            match (method, path) {
                ("GET", "/health") => health(&engine),
                ("POST", "/query" | "/search") => ask(&engine, gates, path == "/query", llm.map(|l| (l, wait)), body),
                _ => (404, json!({"error": "not found"})),
            }
        }
    });
}

fn health(e: &Engine) -> (u16, Value) {
    let number = |name: &str| e.index.meta(name).and_then(|v| v.parse::<f64>().ok());
    for name in ["rag_eval_recall_at_k", "rag_eval_citation_accuracy", "rag_eval_abstention"] {
        number(name).into_iter().for_each(|v| telemetry::set(name, v));
    }
    let age = number("indexed_at").map(|t| now() - t);
    let fresh = age.is_some_and(|a| a < TOO_OLD_S);
    let counts = json!({"events": e.index.count("event"), "summaries": e.index.count("summary"), "documents": e.index.count("document"), "clips": e.index.count("clip")});
    let body = json!({"ok": fresh, "index_age_s": age.map(f64::round), "index": counts, "version": e.config.version, "site": e.semantics.site()});
    (if fresh { 200 } else { 503 }, body)
}

fn ask(e: &Engine, gates: &Gates, with_answer: bool, llm: Option<(&Llm, Duration)>, body: &str) -> (u16, Value) {
    let q: RagQuery = match serde_json::from_str(body) {
        Ok(q) => q,
        Err(error) => return (400, json!({"error": error.to_string()})),
    };
    if q.text.trim().is_empty() || q.text.chars().count() > 300 {
        return (400, json!({"error": "a question has 1 to 300 letters"}));
    }
    let scope = |own: &str, wanted: &str, corpora: &[&str]| {
        let input = json!({"own_site": own, "requested_site": wanted, "corpora": corpora});
        gates.opa("retrieval/allow", &input)?.as_bool().ok_or("OPA did not say yes or no".to_string())
    };
    let started = now();
    let trace = q.trace_id.clone().filter(|t| t.len() == 32).unwrap_or_else(telemetry::new_trace);
    // Only a person who asks on the page waits for a model. The assistant gets the sources alone.
    let llm = llm.filter(|_| with_answer && serde_json::from_str::<Value>(body).is_ok_and(|v| v["write"] == true));
    match rag::model::ask(e, llm.map(|l| l.0), &q, started, &scope, llm.map_or(Duration::ZERO, |l| l.1)) {
        Ok(a) => {
            // Several questions can belong to one event, so the time tells them apart.
            let about = [
                ("route", event_store::tag(&a.route)),
                ("reason", a.reason.unwrap_or("answered").into()),
                ("sources", a.citations.len().to_string()),
                ("tries", a.budget_used.max_loops.to_string()),
                ("compared", a.budget_used.max_rerank.to_string()),
                ("context_tokens", a.budget_used.max_context_tokens.to_string()),
            ];
            telemetry::child(SERVICE, ("question", (started * 1000.0) as usize), None, &trace, (started, now()), &about);
            e.record(&q.text, &a);
            telemetry::log(
                SERVICE,
                "info",
                "question",
                json!({"route": a.route, "abstained": a.abstained, "reason": a.reason, "sources": a.citations.len(), "loops": a.budget_used.max_loops, "model": a.by_model.is_some()}),
            );
            let mut v = json!(a);
            if !with_answer {
                v.as_object_mut().expect("an answer").remove("answer");
            }
            (200, v)
        }
        Err(error) => {
            telemetry::log(SERVICE, "error", "question failed", json!({ "error": error }));
            (500, json!({"error": "the index does not answer"}))
        }
    }
}
