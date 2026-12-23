//! Looks at a finished run from outside. It decides nothing about the alert: it says which
//! layer failed, and whether the agent used its tools in an order that nobody planned.

use crate::{policy::Risk, Observation};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Failure {
    /// policy, semantics, agent, budget or tool.
    pub layer: &'static str,
    pub what: String,
}

/// None: a reason to ask a person, but nothing is broken.
fn layer(reason: &str) -> Option<&'static str> {
    Some(match reason.split(':').next().unwrap_or(reason) {
        "policy_unavailable" => "policy",
        "validator_unavailable" | "shapes" | "policy_for_other_semantics" => "semantics",
        "agent_failed" | "summary_without_source" | "rejected_too_often" | "denied_tool" => "agent",
        "budget_exhausted" => "budget",
        _ => return None,
    })
}

pub fn failures(reasons: &[String], observations: &[Observation]) -> Vec<Failure> {
    let from_reasons = reasons.iter().filter_map(|r| Some(Failure { layer: layer(r)?, what: r.clone() }));
    let from_tools = observations.iter().filter(|o| o.outcome == "failed").map(|o| {
        let why = o.result.as_ref().err().map_or("", String::as_str);
        Failure { layer: "tool", what: format!("{}: {why}", o.tool) }
    });
    from_reasons.chain(from_tools).collect()
}

const TELL: [&str; 2] = ["send_notification", "request_human_review"];

/// The planned order is: look, perhaps write a note, then tell somebody once. A model that
/// was misled by a text usually breaks it.
pub fn unusual_order(observations: &[Observation]) -> Vec<String> {
    let mut found = vec![];
    let ran = |o: &&Observation| o.outcome == "ran";
    for (i, o) in observations.iter().enumerate() {
        let before = &observations[..i];
        let told = before.iter().filter(ran).any(|b| TELL.contains(&b.tool.as_str()));
        if before.iter().filter(ran).any(|b| b.tool == o.tool && b.args == o.args) {
            found.push(format!("{} again with the same question", o.tool));
        } else if told && o.risk == Some(Risk::Read) {
            found.push(format!("{} after somebody was told", o.tool));
        }
        if TELL.contains(&o.tool.as_str()) && !before.iter().any(|b| b.risk == Some(Risk::Read)) {
            found.push(format!("{} before looking at anything", o.tool));
        }
        if o.outcome == "denied" {
            found.push(format!("{} is not allowed", o.tool));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn did(tool: &str, risk: Risk, outcome: &'static str) -> Observation {
        Observation { tool: tool.into(), args: json!({}), risk: Some(risk), outcome, result: Ok(json!({})), times: (0.0, 0.0) }
    }

    #[test]
    fn looking_and_then_telling_is_the_plan() {
        let calls =
            [did("zone_history", Risk::Read, "ran"), did("send_notification", Risk::Write, "rejected"), did("request_human_review", Risk::Write, "ran")];
        assert!(unusual_order(&calls).is_empty());
    }

    #[test]
    fn telling_first_and_looking_later_is_noticed() {
        let calls = [did("send_notification", Risk::Write, "ran"), did("zone_history", Risk::Read, "ran"), did("zone_history", Risk::Read, "ran")];
        assert_eq!(
            unusual_order(&calls),
            ["send_notification before looking at anything", "zone_history after somebody was told", "zone_history again with the same question"]
        );
    }

    #[test]
    fn a_high_risk_event_is_no_failure() {
        let reasons = ["high_risk_event".to_string(), "budget_exhausted: steps".into()];
        assert_eq!(failures(&reasons, &[]), [Failure { layer: "budget", what: reasons[1].clone() }]);
    }
}
