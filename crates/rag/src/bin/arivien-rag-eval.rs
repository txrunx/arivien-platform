//! make rag-eval: answers tests/rag-golden/queries.jsonl and measures. Exit code 1 when a
//! number is below its limit. `--publish` keeps the numbers for Prometheus.

use event_store::{env, now};
use rag::{eval::*, index::Index, Config};
use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(env("SITE_ROOT", "."));
    let work = std::env::temp_dir().join(format!("rag-eval-{}", std::process::id()));
    std::fs::create_dir_all(&work).expect("a folder for the test databases");
    let good = report(&root, &work).unwrap_or_else(|e| {
        println!("{e}");
        false
    });
    let _ = std::fs::remove_dir_all(&work);
    std::process::exit(i32::from(!good));
}

fn report(root: &std::path::Path, work: &std::path::Path) -> Result<bool, String> {
    let config = Config::load(root.join("semantics/rag"))?;
    let site = Site::build(root, work)?;
    let run = site.run(&site.index(&work.join("full.db"), &config)?, &config)?;
    for (case, a) in &run.answers {
        let refs: Vec<&str> = a.citations.iter().map(|c| c.ref_id.as_str()).collect();
        let ok = case.abstain == a.abstained
            && case.expected.iter().all(|e| refs.contains(&e.as_str()))
            && refs.iter().all(|r| case.expected.iter().any(|e| e == r))
            && case.route.is_none_or(|r| r == a.route);
        println!(
            "{} {:<34} {:<10} {}",
            if ok { "ok   " } else { "WRONG" },
            case.name,
            event_store::tag(&a.route),
            a.reason.map_or_else(|| refs.join(", "), |r| format!("no answer: {r}"))
        );
    }
    println!("\n{:<30} {HEAD}", format!("{} questions", run.answers.len()));
    println!("{:<30} {}", "as configured", run.numbers.row());
    for (i, (name, c)) in switched(&config).into_iter().enumerate() {
        println!("{:<30} {}", name, site.run(&site.index(&work.join(format!("{i}.db")), &c)?, &c)?.numbers.row());
    }
    println!("\nlimits: recall {LEAST_RECALL}, precision {LEAST_PRECISION}, citations 1, faithful 1, abstention {LEAST_ABSTENTION}");
    if std::env::args().any(|a| a == "--publish") {
        let index = Index::open(env("INDEX_PATH", "/index/rag.db")).map_err(|e| e.to_string())?;
        for (name, v) in
            [("recall_at_k", run.numbers.recall), ("citation_accuracy", run.numbers.citations), ("abstention", run.numbers.abstention), ("timestamp", now())]
        {
            index.set_meta(&format!("rag_eval_{name}"), &v.to_string()).map_err(|e| e.to_string())?;
        }
    }
    println!("{}", if run.numbers.good() { "RAG EVALUATION PASSED" } else { "RAG EVALUATION FAILED" });
    Ok(run.numbers.good())
}
