//! docs/00-coverage.md must not promise more than there is: the numbers fit the rows, every
//! status is a known one with a reason where it needs one, and every file it names exists.

use std::path::Path;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const STATUSES: [&str; 5] = ["implemented", "partial", "seam_only", "not_started", "deferred"];

fn ledger() -> String {
    std::fs::read_to_string(format!("{ROOT}/docs/00-coverage.md")).unwrap().replace("\r\n", "\n")
}

fn cells(line: &str) -> Vec<&str> {
    line.trim_matches('|').split(" | ").map(str::trim).collect()
}

/// (section, cells of one capability)
fn rows(text: &str) -> Vec<(&str, Vec<&str>)> {
    let sections = text.split("\n## ").filter(|s| s.contains("| Capability |"));
    sections
        .flat_map(|s| {
            let name = s.lines().next().unwrap_or_default();
            s.lines().filter(|l| l.starts_with("| ") && !l.starts_with("| Capability |")).map(move |l| (name, cells(l)))
        })
        .collect()
}

#[test]
fn the_numbers_fit_the_rows() {
    let text = ledger();
    let rows = rows(&text);
    let count = |section: &str| STATUSES.map(|s| rows.iter().filter(|(name, r)| (section.is_empty() || *name == section) && r[2] == s).count());
    let line = |start: &str| {
        let found = text.lines().find(|l| l.starts_with(start)).unwrap_or_else(|| panic!("no line {start}"));
        cells(found)[1..].iter().map(|n| n.trim_matches('*').parse::<usize>().unwrap()).collect::<Vec<_>>()
    };
    let mut names: Vec<_> = rows.iter().map(|r| r.0).collect();
    names.dedup();
    for name in names {
        assert_eq!(line(&format!("| [{name}]")), count(name), "{name}");
    }
    assert_eq!(line(&format!("| **All {}**", rows.len())), count(""));
}

#[test]
fn every_row_has_a_status_and_what_is_missing_has_a_reason() {
    let text = ledger();
    for (_, r) in rows(&text) {
        assert!(r.len() == 7 && STATUSES.contains(&r[2]), "{r:?}");
        assert!(r[2] == "implemented" || r[4] != "-" && r[5] != "-", "no reason or next step: {r:?}");
        assert!(r[2] != "implemented" || r[3] != "-", "no evidence: {r:?}");
    }
}

#[test]
fn every_file_that_it_names_exists() {
    let text = ledger();
    for name in text.split('`').skip(1).step_by(2).filter(|n| n.contains('/') && !n.contains([' ', '*', ':', '{'])) {
        let known = ["crates/", "docs/", "policies/", "semantics/", "configs/", "scripts/", "tests/", "schemas/", "infra/", ".github/", "site-docs/"];
        if known.iter().any(|k| name.starts_with(k)) {
            assert!(Path::new(ROOT).join(name).exists(), "{name} does not exist");
        }
    }
}
