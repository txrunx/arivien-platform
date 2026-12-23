//! What each tool accepts and how much it may answer. A tool that is not listed here has
//! no arguments to check, and the policy denies it.

use serde_json::{json, Value};

pub const LONGEST_RESULT: usize = 4000;
/// A longer text in an alert looks like a picture to the cloud gate, and then the phone
/// message has no content.
pub const LONGEST_TEXT: usize = 240;

enum Arg {
    Text(usize),
    Number(f64, f64),
}

/// (name, arguments). All arguments must be given, no other is allowed.
fn schema(tool: &str) -> Option<&'static [(&'static str, Arg)]> {
    Some(match tool {
        "zone_history" => &[("hours", Arg::Number(1.0, 720.0))],
        "search_events" | "ask_site_docs" => &[("question", Arg::Text(300))],
        "related_events" => &[("minutes", Arg::Number(1.0, 60.0))],
        "annotate_event" => &[("text", Arg::Text(200))],
        "search_history_summary" => &[("days", Arg::Number(1.0, 31.0))],
        "send_notification" | "request_human_review" | "redacted_snapshot" | "create_ticket" => &[],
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

/// The first `most` bytes, never half a letter.
pub fn short(text: &str, most: usize) -> String {
    let end = (0..=most.min(text.len())).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
    text[..end].into()
}

/// A long answer would fill the context of the agent.
pub fn limit(mut result: Value) -> Value {
    fn cut(v: &mut Value) {
        match v {
            Value::String(s) if s.len() > LONGEST_TEXT => *s = short(s, LONGEST_TEXT),
            Value::Array(a) => a.iter_mut().for_each(cut),
            Value::Object(m) => m.values_mut().for_each(cut),
            _ => {}
        }
    }
    cut(&mut result);
    if result.to_string().len() <= LONGEST_RESULT {
        result
    } else {
        json!({"cut": true, "text": short(&result.to_string(), LONGEST_TEXT)})
    }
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
        assert!(limit(json!("x".repeat(9000))).to_string().len() < 300);
        assert!(limit(json!(vec!["x"; 9000])).to_string().len() < 600);
        assert_eq!(short("aé", 2), "a");
    }
}
