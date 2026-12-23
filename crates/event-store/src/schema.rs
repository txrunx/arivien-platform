//! A small check of JSON Schema: only the words that ./schemas uses. The tests of each
//! service compare what it really writes with its schema, so the files cannot become wrong
//! without anybody noticing. An unknown word is an error, not a pass.

use serde_json::Value;

const IGNORED: [&str; 3] = ["$schema", "title", "description"];

fn is(kind: &str, v: &Value) -> bool {
    match kind {
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "number" => v.is_number(),
        "integer" => v.is_i64() || v.is_u64(),
        "boolean" => v.is_boolean(),
        "null" => v.is_null(),
        _ => false,
    }
}

/// Everything that does not fit, each with its place.
pub fn problems(schema: &Value, v: &Value) -> Vec<String> {
    let mut out = vec![];
    check(schema, v, "", &mut out);
    out
}

fn check(schema: &Value, v: &Value, at: &str, out: &mut Vec<String>) {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_else(|| vec![v.clone()]);
    let known = schema["properties"].as_object();
    let length = v.as_str().map(|s| s.chars().count() as f64);
    for (word, rule) in schema.as_object().into_iter().flatten() {
        let limit = rule.as_f64().unwrap_or(f64::NAN);
        let ok = match word.as_str() {
            "type" => list(rule).iter().any(|k| is(k.as_str().unwrap_or_default(), v)),
            "enum" => list(rule).contains(v),
            "minimum" => v.as_f64().map_or(true, |n| n >= limit),
            "maximum" => v.as_f64().map_or(true, |n| n <= limit),
            "minLength" => length.map_or(true, |n| n >= limit),
            "maxLength" => length.map_or(true, |n| n <= limit),
            "required" => !v.is_object() || list(rule).iter().all(|k| v.get(k.as_str().unwrap_or_default()).is_some()),
            "additionalProperties" => *rule != false || v.as_object().map_or(true, |o| o.keys().all(|k| known.is_some_and(|p| p.contains_key(k)))),
            "properties" => {
                for (name, inner) in known.into_iter().flatten() {
                    if let Some(part) = v.get(name) {
                        check(inner, part, &format!("{at}/{name}"), out);
                    }
                }
                true
            }
            "items" => {
                v.as_array().into_iter().flatten().enumerate().for_each(|(i, part)| check(rule, part, &format!("{at}/{i}"), out));
                true
            }
            other => IGNORED.contains(&other),
        };
        if !ok {
            out.push(format!("{at}: {word} {rule}"));
        }
    }
}

/// Reads a file of ./schemas. For tests.
pub fn load(name: &str) -> Value {
    let file = format!("{}/../../schemas/{name}.schema.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{file}: {e}"))).expect("a schema is JSON")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_does_not_fit_is_named_with_its_place() {
        let schema =
            json!({"type": "object", "required": ["a"], "additionalProperties": false, "properties": {"a": {"type": "array", "items": {"enum": [1, 2]}}}});
        assert!(problems(&schema, &json!({"a": [1, 2]})).is_empty());
        assert_eq!(problems(&schema, &json!({"a": [1, 3]})), ["/a/1: enum [1,2]"]);
        assert_eq!(problems(&schema, &json!({"b": 1})).len(), 2);
    }

    #[test]
    fn a_word_that_is_not_checked_is_reported() {
        assert_eq!(problems(&json!({"pattern": "^a"}), &json!("b")).len(), 1);
    }
}
