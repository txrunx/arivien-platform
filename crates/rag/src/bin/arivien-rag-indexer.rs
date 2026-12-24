//! arivien-rag-indexer: reads the event store and the site documents, writes the index.
//! `--once` builds everything anew and stops (make rag-index).

use event_store::{env, env_num, now, semantics::Semantics, telemetry};
use rag::index::{Index, Indexer};
use rag::text::{Embedder, HashEmbedder};
use rag::Config;
use rusqlite::{Connection, OpenFlags};
use semantic_validator::Validator;
use serde_json::json;
use std::path::PathBuf;
use std::time::Duration;

const SERVICE: &str = "arivien-rag-indexer";
/// Everything is compared again this often, so that deleted events disappear.
const FULL_EVERY_S: f64 = 3600.0;

fn main() {
    let once = std::env::args().any(|a| a == "--once");
    let dir = env("SEMANTICS_DIR", "/semantics");
    let stop = |e: String| -> ! {
        eprintln!("{e}");
        std::process::exit(1)
    };
    let semantics = Semantics::load(&dir).unwrap_or_else(|e| stop(e));
    let validator = Validator::load(&dir, env("POLICIES_DIR", "/policies")).unwrap_or_else(|e| stop(e));
    let config = Config::load(format!("{dir}/rag")).unwrap_or_else(|e| stop(e));
    let index = Index::open(env("INDEX_PATH", "/index/rag.db")).unwrap_or_else(|e| stop(format!("index: {e}")));
    let indexer = Indexer {
        index: &index,
        semantics: &semantics,
        graph: validator.graph(),
        embedder: &HashEmbedder,
        multi_representation: config.flags.multi_representation,
        summaries: config.flags.summaries,
    };
    // Vectors of another model, or texts made with other settings, cannot be mixed.
    let version = format!("{};{};{};{:?}", HashEmbedder.name(), semantics.version(), validator.version(), config.flags);
    if once || index.meta("version").as_deref() != Some(&version) {
        index
            .db
            .execute_batch("DELETE FROM chunks; DELETE FROM words;")
            .and_then(|()| index.set_meta("version", &version))
            .unwrap_or_else(|e| stop(e.to_string()));
    }
    let (events_db, docs) = (env("DB_PATH", "/data/arivien.db"), PathBuf::from(env("DOCS_DIR", "/site-docs")));
    let pause = Duration::from_secs_f64(env_num("RAG_INDEX_EVERY_S", 10.0).max(1.0));
    let keep_questions = env_num("RAG_KEEP_QUESTIONS_DAYS", 30.0) * 86400.0;
    if !once {
        event_store::semantics::restart_on_change(SERVICE, dir.clone());
        telemetry::log(SERVICE, "info", "starting", json!({"version": version}));
        telemetry::serve_metrics();
    }
    let (mut last, mut full) = (None::<f64>, 0.0);
    let mut good_at = now();
    loop {
        let started = now();
        // Two minutes twice: a decision may be stored a moment after its time stamp.
        let since = last.map(|t| t - 120.0).filter(|_| started - full < FULL_EVERY_S);
        let work = || {
            let store =
                Connection::open_with_flags(&events_db, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(|e| e.to_string())?;
            store.busy_timeout(Duration::from_secs(5)).map_err(|e| e.to_string())?;
            let events = indexer.events(&store, since).map_err(|e| e.to_string())?;
            let documents = indexer.documents(&docs)?;
            index.db.execute("DELETE FROM questions WHERE asked_at < ?1", [started - keep_questions]).map_err(|e| e.to_string())?;
            index.set_meta("indexed_at", &started.to_string()).map_err(|e| e.to_string())?;
            Ok::<_, String>((events, documents))
        };
        match work() {
            Ok((events, documents)) => {
                if since.is_none() {
                    full = started;
                }
                (last, good_at) = (Some(started), started);
                let _ = std::fs::write("/tmp/alive", "");
                if events != Default::default() || documents != Default::default() || once {
                    let counts = json!({"events": index.count("event"), "summaries": index.count("summary"), "documents": index.count("document")});
                    telemetry::log(
                        SERVICE,
                        "info",
                        "indexed",
                        json!({"changed": events.new_or_changed + documents.new_or_changed, "removed": events.removed + documents.removed, "index": counts}),
                    );
                }
            }
            Err(error) => {
                telemetry::log(SERVICE, "error", "not indexed", json!({ "error": error }));
                if once {
                    std::process::exit(1);
                }
            }
        }
        if once {
            return;
        }
        telemetry::set("rag_index_lag_seconds", now() - good_at);
        std::thread::sleep(pause);
    }
}
