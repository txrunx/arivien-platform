//! Pass, suppress or hold: fixed rules only. No model has a say here.
//! Stage 1 condition, 2 confidence, 3 privacy (redaction), 4 fail-closed.

use event_store::gates::ShaclReport;
use event_store::semantics::Semantics;
use event_store::{now, EventStatus, GuardedEvent, GuardrailDecision, GuardrailOutcome, NormalizedEvent, RuleResult};
use GuardrailOutcome::{Hold, Pass, Suppress};

/// Decide, and return the event without its raw payload. An error in `semantics`
/// means that the rules cannot run: the event is held, never passed.
pub fn guard(event: &NormalizedEvent, semantics: Result<&Semantics, &str>) -> GuardedEvent {
    let (rules, decision) = match semantics {
        Ok(s) => evaluate(event, s),
        Err(e) => (vec![rule("rules_available", false, e.into())], Hold),
    };
    let failed: Vec<_> = rules.iter().filter(|r| !r.passed).map(|r| r.rule.as_str()).collect();
    GuardedEvent {
        decision: GuardrailDecision {
            event_id: event.event_id.clone(),
            event_type: event.event_type,
            trace_id: event.trace_id.clone(),
            decision,
            reason: if failed.is_empty() { "all rules passed".into() } else { failed.join(", ") },
            rules,
            semantics_version: semantics.map_or_else(|_| "unavailable".into(), Semantics::version),
            shacl_report_id: None,
            decided_at: now(),
        },
        event: event.redacted(),
        shacl_report: None,
    }
}

/// The shapes have the last word on a pass. What the rules suppressed stays suppressed.
pub fn apply_shapes(g: &mut GuardedEvent, report: Result<ShaclReport, String>) {
    let (passed, detail) = match &report {
        Ok(r) if r.conforms => (true, "conforms".into()),
        Ok(r) => (false, r.messages.join("; ")),
        Err(e) => (false, format!("the validator does not answer: {e}")),
    };
    g.decision.rules.push(rule("semantic_shapes", passed, detail));
    if !passed {
        let earlier = Some(g.decision.reason.clone()).filter(|_| g.decision.decision != Pass);
        g.decision.reason = earlier.into_iter().chain(["semantic_shapes".into()]).collect::<Vec<_>>().join(", ");
        if g.decision.decision == Pass {
            g.decision.decision = Hold;
        }
    }
    g.shacl_report = report.ok().map(|r| r.report);
}

/// A decision that could not be stored cannot be audited: hold it.
pub fn hold_unstored(g: &mut GuardedEvent, error: &str) {
    g.decision.decision = Hold;
    g.decision.reason = "decision_stored".into();
    g.decision.rules.push(rule("decision_stored", false, error.into()));
}

fn rule(name: &str, passed: bool, detail: String) -> RuleResult {
    RuleResult { rule: name.into(), passed, detail }
}

fn evaluate(e: &NormalizedEvent, s: &Semantics) -> (Vec<RuleResult>, GuardrailOutcome) {
    let (min_score, min_duration) = (s.min_score(e.event_type), s.min_duration(e.event_type));
    let zone = e.zone.as_deref();
    // (result, what happens when it fails)
    let checks = [
        (rule("actionable_type", s.actionable(e.event_type), format!("{} in {}", e.label, zone.unwrap_or("no zone"))), Suppress),
        (rule("emitted_status", e.status == EventStatus::Emitted, format!("{:?}", e.status)), Suppress),
        (rule("min_duration", e.duration_s >= min_duration, format!("{} s, needs {min_duration} s", e.duration_s)), Suppress),
        match e.score {
            Some(v) if v.is_finite() => (rule("min_score", v >= min_score, format!("{v}, needs {min_score}")), Suppress),
            _ => (rule("min_score", false, "no score to check".into()), Hold),
        },
        match zone {
            None => (rule("known_zone", false, "in no zone".into()), Suppress),
            Some(z) => (rule("known_zone", s.known_zone(z), z.into()), Hold), // the setup is wrong: a person must look
        },
    ];
    let failed = |o| checks.iter().any(|(r, on_fail)| !r.passed && *on_fail == o);
    let decision = if failed(Suppress) { Suppress } else if failed(Hold) { Hold } else { Pass };
    (checks.into_iter().map(|(r, _)| r).collect(), decision)
}

#[cfg(test)]
mod tests {
    use super::*;
    use event_store::{EventType, Lifecycle};
    use serde_json::json;

    fn semantics() -> Semantics {
        Semantics::load(concat!(env!("CARGO_MANIFEST_DIR"), "/../../semantics")).unwrap()
    }

    fn event() -> NormalizedEvent {
        NormalizedEvent {
            event_id: "1.0-a".into(), trace_id: "t".into(), event_type: EventType::UnauthorizedPresence, status: EventStatus::Emitted,
            lifecycle: Lifecycle::Update, camera: "dock".into(), zone: Some("after_hours".into()), label: "person".into(), score: Some(0.9),
            started_at: 0.0, duration_s: 6.0, semantics_version: String::new(), redacted_snapshot_ref: None,
            raw_payload: Some(json!({"after": {"sub_label": "Asha"}})),
        }
    }

    fn decide(e: &NormalizedEvent) -> GuardrailOutcome {
        guard(e, Ok(&semantics())).decision.decision
    }

    #[test]
    fn a_good_event_passes_without_its_raw_payload() {
        let g = guard(&event(), Ok(&semantics()));
        assert_eq!(g.decision.decision, Pass);
        assert!(!serde_json::to_string(&g).unwrap().contains("Asha"));
    }

    #[test]
    fn without_rules_everything_is_held() {
        assert_eq!(guard(&event(), Err("thresholds.yaml: gone")).decision.decision, Hold);
    }

    #[test]
    fn what_cannot_be_checked_is_held() {
        assert_eq!(decide(&NormalizedEvent { score: None, ..event() }), Hold);
        assert_eq!(decide(&NormalizedEvent { zone: Some("typo_zone".into()), ..event() }), Hold);
    }

    #[test]
    fn weak_or_irrelevant_events_are_suppressed() {
        for e in [
            NormalizedEvent { score: Some(0.6), ..event() },
            NormalizedEvent { duration_s: 2.0, ..event() },
            NormalizedEvent { status: EventStatus::InsufficientEvidence, ..event() },
            NormalizedEvent { event_type: EventType::Unclassified, label: "dog".into(), ..event() },
            NormalizedEvent { zone: None, ..event() },
        ] {
            assert_eq!(decide(&e), Suppress, "{e:?}");
        }
    }

    #[test]
    fn the_shapes_can_stop_a_pass_but_never_cause_one() {
        let report = |conforms| Ok(ShaclReport { conforms, messages: vec!["too weak".into()], report: json!({}) });
        for (event, report, expected) in [
            (event(), report(true), Pass),
            (event(), report(false), Hold),
            (event(), Err("offline".into()), Hold),
            (NormalizedEvent { score: Some(0.3), ..super::tests::event() }, report(false), Suppress),
            (NormalizedEvent { score: Some(0.3), ..super::tests::event() }, report(true), Suppress),
        ] {
            let mut g = guard(&event, Ok(&semantics()));
            apply_shapes(&mut g, report);
            assert_eq!(g.decision.decision, expected, "{:?}", g.decision);
        }
    }

    #[test]
    fn a_decision_that_cannot_be_stored_is_held() {
        let mut g = guard(&event(), Ok(&semantics()));
        hold_unstored(&mut g, "disk full");
        assert_eq!(g.decision.decision, Hold);
    }
}
