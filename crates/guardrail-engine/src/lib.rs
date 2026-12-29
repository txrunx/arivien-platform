//! Pass, suppress, hold or abstain: fixed rules only. No model has a say here.
//! Stage 1 condition, 2 confidence, 3 privacy (redaction), 4 fail-closed.

use event_store::gates::ShaclReport;
use event_store::semantics::Semantics;
use event_store::{now, EventStatus, GuardedEvent, GuardrailDecision, GuardrailOutcome, NormalizedEvent, RuleResult};
use GuardrailOutcome::{Abstain, Hold, Pass, Suppress};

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
            pii_actions: event.raw_payload.iter().map(|_| "raw_payload_removed".into()).collect(),
            semantics_version: semantics.map_or_else(|_| "unavailable".into(), Semantics::version),
            shacl_report_id: None,
            decided_at: now(),
        },
        event: event.redacted(),
        shacl_report: None,
    }
}

/// One alert of a kind for each place in the cooldown. `other` is the alert that is there
/// already. The event stays stored, with the reason and the name of the other one.
pub fn apply_cooldown(g: &mut GuardedEvent, other: Option<&str>) {
    let Some(other) = other.filter(|_| g.decision.decision == Pass) else { return };
    g.decision.decision = Suppress;
    g.decision.reason = "cooldown".into();
    g.decision.rules.push(rule("cooldown", false, format!("there is an alert already: {other}")));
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
        let earlier = (g.decision.decision != Pass).then(|| g.decision.reason.clone());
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
    let (min_score, min_duration) = (s.min_score(e.event_type), s.min_duration(e.event_type, e.zone.as_deref()));
    let zone = e.zone.as_deref();
    let short = if e.status == EventStatus::Emitted { Suppress } else { Abstain };
    // (result, what happens when it fails)
    let checks = [
        (rule("actionable_type", s.actionable(e.event_type), format!("{} in {}", e.label, zone.unwrap_or("no zone"))), Suppress),
        (rule("alert_wanted", zone.is_none_or(|z| s.alerts_wanted(z)), "whether this place is only counted".into()), Suppress),
        (rule("emitted_status", e.status == EventStatus::Emitted, format!("{:?}", e.status)), Abstain),
        (rule("min_duration", e.duration_s >= min_duration, format!("{} s, needs {min_duration} s", e.duration_s)), short),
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
    let decision = if failed(Suppress) {
        Suppress
    } else if failed(Abstain) {
        Abstain
    } else if failed(Hold) {
        Hold
    } else {
        Pass
    };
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
            event_id: "1.0-a".into(),
            trace_id: "t".into(),
            event_type: EventType::UnauthorizedPresence,
            status: EventStatus::Emitted,
            lifecycle: Lifecycle::Update,
            camera: "dock".into(),
            zone: Some("after_hours".into()),
            label: "person".into(),
            score: Some(0.9),
            started_at: 0.0,
            duration_s: 6.0,
            semantics_version: String::new(),
            redacted_snapshot_ref: None,
            went_on: false,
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
    fn event_decision_and_message_fit_their_schemas() {
        use event_store::schema::{load, problems};
        let g = guard(&event(), Ok(&semantics()));
        assert_eq!(problems(&load("normalized-event"), &json!(event())), [""; 0]);
        assert_eq!(problems(&load("guardrail-decision"), &json!(g.decision)), [""; 0]);
        assert_eq!(problems(&load("agent-request"), &json!(g)), [""; 0]);
    }

    #[test]
    fn the_agent_request_does_not_allow_a_raw_message() {
        let g = GuardedEvent { event: event(), ..guard(&event(), Ok(&semantics())) };
        assert_eq!(event_store::schema::problems(&event_store::schema::load("agent-request"), &json!(g)), ["/event: additionalProperties false"]);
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
            NormalizedEvent { event_type: EventType::Unclassified, label: "dog".into(), ..event() },
            NormalizedEvent { zone: None, ..event() },
        ] {
            assert_eq!(decide(&e), Suppress, "{e:?}");
        }
    }

    #[test]
    fn too_little_evidence_is_no_judgement() {
        assert_eq!(decide(&NormalizedEvent { status: EventStatus::InsufficientEvidence, duration_s: 2.0, ..event() }), Abstain);
    }

    #[test]
    fn a_second_alert_in_the_cooldown_is_suppressed_and_names_the_first() {
        let mut g = guard(&event(), Ok(&semantics()));
        apply_cooldown(&mut g, None);
        assert_eq!(g.decision.decision, Pass);
        apply_cooldown(&mut g, Some("1.0-b:unauthorized_presence"));
        assert_eq!((g.decision.decision, g.decision.reason.as_str()), (Suppress, "cooldown"));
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
