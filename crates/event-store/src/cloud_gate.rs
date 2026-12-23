//! Classification gate for the only way out of the site.
//! `arivien-gateway` (profile cloud-gateway) sends only what comes out here, and
//! `arivien-notifier` builds its phone messages from it.

use serde_json::{Map, Value};

/// Only these fields may leave, and only when nothing forbidden is present.
const ALLOWED: [&str; 12] = [
    "alert_id",
    "trace_id",
    "event_type",
    "severity",
    "requires_human_approval",
    "budget_exhausted",
    "steps_used",
    "created_at",
    "semantics_version",
    "policy_version",
    "procedural_version",
    "planner",
];
const FORBIDDEN: [&str; 14] = [
    "raw_payload",
    "snapshot",
    "thumbnail",
    "image",
    "frame",
    "video",
    "clip",
    "sub_label",
    "recognized_license_plate",
    "plate",
    "face",
    "name",
    "path_data",
    "redacted_snapshot_ref",
];
const LONGEST_TEXT: usize = 256; // no field above needs more; pictures as text do

/// The record that may be sent, or the reason why the whole payload is dropped.
pub fn classify(payload: &Value) -> Result<Value, String> {
    inspect(payload)?;
    let fields = payload.as_object().ok_or("not an object")?;
    Ok(Value::Object(fields.iter().filter(|(k, _)| ALLOWED.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect::<Map<_, _>>()))
}

fn inspect(v: &Value) -> Result<(), String> {
    match v {
        Value::Object(m) => m.iter().try_for_each(|(k, v)| {
            if !v.is_null() && FORBIDDEN.contains(&k.to_ascii_lowercase().as_str()) {
                return Err(format!("forbidden field {k}"));
            }
            inspect(v)
        }),
        Value::Array(a) => a.iter().try_for_each(inspect),
        Value::String(s) if s.len() > LONGEST_TEXT => Err("text long enough to hold a picture".into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn private_data_drops_the_whole_payload() {
        for bad in [
            json!({"alert_id": "a", "raw_payload": {"after": {}}}),
            json!({"alert_id": "a", "evidence": [{"Snapshot": "x"}]}),
            json!({"alert_id": "a", "evidence": {"sub_label": "Asha"}}),
            json!({"alert_id": "a".repeat(5000)}),
            json!(["a"]),
        ] {
            assert!(classify(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_listed_fields_leave() {
        let out = classify(&json!({"alert_id": "a", "severity": "high", "camera": "ward 3", "summary": "Person in ward 3"})).unwrap();
        assert_eq!(out, json!({"alert_id": "a", "severity": "high"}));
    }
}
