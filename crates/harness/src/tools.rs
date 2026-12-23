//! What each tool accepts and how much it may answer. A tool that is not listed here has
//! no arguments to check, and the policy denies it.

use serde_json::{json, Value};

pub const LONGEST_RESULT: usize = 4000;

enum Arg {
    Text(usize),
    Number(f64, f64),
}

/// (name, arguments). All arguments must be given, no other is allowed.
fn schema(tool: &str) -> Option<&'static [(&'static str, Arg)]> {
    Some(match tool {
        "zone_history" => &[("hours", Arg::Number(1.0, 720.0))],
        "search_events" | "ask_site_docs" => &[("question", Arg::Text(300))],
        "search_history_summary" => &[("days", Arg::Number(1.0, 31.0))],
        "send_notification" | "request_human_review" => &[],
        _ => return None,
    })
}

pub fn check(tool: &str, args: &Value) -> Result<(), String> {
    let Some(schema) = schema(tool) else { return Ok(()) };
    let given = args.as_object().ok_or("the arguments must be an object")?;
    if let Some(extra) = given.keys().find(|k| !schema.iter().any(|(name, _)| name == k)) {
        return Err(format!("{tool} does not know {extra:?}"));
    }
    for (name, arg) in schema {
        let ok = match arg {
            Arg::Text(longest) => given.get(*name).and_then(Value::as_str).is_some_and(|t| !t.trim().is_empty() && t.chars().count() <= *longest),
            Arg::Number(from, to) => given.get(*name).and_then(Value::as_f64).is_some_and(|n| n >= *from && n <= *to),
        };
        if !ok {
            return Err(format!("{tool} needs a valid {name:?}"));
        }
    }
    Ok(())
}

/// A long answer would fill the context of the agent.
pub fn limit(result: Value) -> Value {
    let text = result.to_string();
    if text.len() <= LONGEST_RESULT { result } else { json!({"cut": true, "text": text.chars().take(LONGEST_RESULT).collect::<String>()}) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_checked() {
        assert!(check("zone_history", &json!({"hours": 24})).is_ok() && check("send_notification", &json!({})).is_ok());
        for (tool, args) in [
            ("zone_history", json!({"hours": 9000})),
            ("zone_history", json!({"hours": 24, "sql": "DROP"})),
            ("search_events", json!({"question": " "})),
            ("search_events", json!({"question": "x".repeat(301)})),
            ("send_notification", json!("now")),
        ] {
            assert!(check(tool, &args).is_err(), "{tool} {args}");
        }
    }

    #[test]
    fn a_long_answer_is_cut() {
        assert!(limit(json!("x".repeat(9000))).to_string().len() < LONGEST_RESULT + 100);
    }
}
