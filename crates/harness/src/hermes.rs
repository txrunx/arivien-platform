//! The Hermes agent: a language model that runs on this site chooses the next step. It gets
//! the redacted event and the results so far, and answers with one step in a fixed shape.
//! It decides nothing: every step goes through the same hook, budgets and checks as before.

use crate::{count, facts, tools, Observation, Planned, Planner, Step, REPEATED};
use event_store::{llm::Llm, GuardedEvent};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::time::Instant;

/// The hook checks each of these again. What is not listed cannot even be asked for.
const MORE: [&str; 5] = ["search_events", "search_history_summary", "ask_site_docs", "annotate_event", "create_ticket"];
const TELL: [&str; 2] = ["send_notification", "request_human_review"];
/// Three fixed looks, two of these, a rejected message, a person, the summary: eight steps.
const MOST_EXTRA: usize = 2;
const LONGEST_RESULT: usize = 600;

pub struct Hermes {
    pub model: Llm,
    /// policies/prompts/triage.txt. Its version is procedural_version in policy.json.
    pub prompt: String,
}

impl Hermes {
    pub fn from_env(prompts: &str) -> Result<Self, String> {
        let model = Llm::from_env("AGENT").ok_or("PLANNER is hermes, but AGENT_URL is empty")?;
        let file = format!("{prompts}/triage.txt");
        Ok(Self { model, prompt: std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))? })
    }

    /// A small model does better with few choices. It may take a few extra steps, then it tells
    /// somebody once, then it finishes. A ticket is offered only for what keeps coming back.
    fn choices(observations: &[Observation]) -> Vec<&'static str> {
        let done = |t: &str| observations.iter().any(|o| o.tool == t);
        if observations.iter().any(|o| TELL.contains(&o.tool.as_str()) && o.outcome == "ran") {
            return vec!["finish"];
        }
        let ticket = count(observations, "zone_history") >= Some(REPEATED);
        let enough = observations.iter().filter(|o| MORE.contains(&o.tool.as_str())).count() >= MOST_EXTRA;
        let more = MORE.into_iter().filter(|t| !enough && (ticket || *t != "create_ticket"));
        more.chain(TELL).filter(|t| !done(t)).collect()
    }
}

/// Models like special hyphens and spaces. They cost three bytes and look the same.
fn plain(text: &str) -> String {
    let one = |c: char| match c {
        '\u{2010}' | '\u{2011}' => '-',
        '\u{a0}' | '\u{2009}' | '\u{202f}' => ' ',
        c => c,
    };
    text.trim().chars().map(one).collect()
}

fn short(v: &Value) -> String {
    v.to_string().chars().take(LONGEST_RESULT).collect()
}

fn args(action: &str, number: f64, text: &str) -> Value {
    let text = tools::short(text.trim(), 200);
    match action {
        "search_history_summary" => json!({ "days": number.clamp(1.0, 31.0) }),
        "search_events" | "ask_site_docs" => json!({ "question": text }),
        "annotate_event" => json!({ "text": text }),
        _ => json!({}),
    }
}

/// What a summary says about the agent itself, and the step that makes it true. A ticket is only
/// ever proposed: a person opens it.
const CLAIMS: [(&[&str], &str); 4] = [
    (&["review", "escalat", "approval", "approved", "asked a person", "person was asked", "asked a human", "human was asked"], "request_human_review"),
    (&["notif", "message was sent", "was informed", "were informed", "was alerted", "were alerted"], "send_notification"),
    (&["noted", "annotat", "note was", "a note "], "annotate_event"),
    (&["ticket"], ""),
];

/// Whether something is fine is for a person to say. After such a sentence nobody would look.
const VERDICTS: [&str; 9] =
    ["harmless", "no further action", "no action", "nothing to worry", "no threat", "not a threat", "no danger", "no risk", "false alarm"];

const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
const DAYS: [&str; 10] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "yesterday", "today", "tonight"];

/// A date or a time of day. The results are full of the times of similar events, and a small model
/// takes one of those. The right time stands beside the summary on every screen.
fn has_a_time(text: &str) -> bool {
    let small = text.to_lowercase();
    let words: Vec<&str> = small.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let digit = |w: Option<&&str>| w.is_some_and(|w| w.starts_with(|c: char| c.is_ascii_digit()));
    let beside_a_number = |i: usize| digit(words.get(i + 1)) || i > 0 && digit(words.get(i - 1));
    let clock = small.as_bytes().windows(4).any(|w| w[0].is_ascii_digit() && w[1] == b':' && w[2].is_ascii_digit() && w[3].is_ascii_digit());
    clock
        || words.iter().enumerate().any(|(i, w)| {
            let month = w.len() >= 3 && MONTHS.iter().any(|m| m.starts_with(w)) || *w == "sept";
            let half_day = matches!(*w, "am" | "pm") && i > 0 && digit(words.get(i - 1));
            let joined = digit(Some(w)) && (w.ends_with("am") || w.ends_with("pm"));
            let year = w.len() == 4
                && w.starts_with("20")
                && w.bytes().all(|b| b.is_ascii_digit())
                && i + 2 < words.len()
                && digit(words.get(i + 1))
                && digit(words.get(i + 2));
            DAYS.contains(w) || month && beside_a_number(i) || half_day || joined || year
        })
}

const NUMBERS: [&str; 21] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
];

/// "three minutes" for an event of 15 minutes, or "six times" for two. Digits alone are looked up
/// elsewhere, but a model also writes numbers as words, or a true number with another unit.
fn has_a_wrong_amount(text: &str, seconds: f64, earlier: Option<u64>) -> bool {
    let small = text.to_lowercase();
    let words: Vec<&str> = small.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    words.windows(2).enumerate().any(|(i, w)| {
        let word = NUMBERS.iter().position(|n| *n == w[0]).map(|n| n as f64);
        let Some(n) = word.or_else(|| w[0].parse().ok()) else { return false };
        let looked = i > 0 && matches!(words[i - 1], "within" | "last" | "past");
        match w[1] {
            "second" | "seconds" => word.is_some() && (n - seconds).abs() > 1.0,
            "minute" | "minutes" | "min" => (n * 60.0 - seconds).abs() >= 60.0 && !(looked && n == 5.0),
            "hour" | "hours" => (n * 3600.0 - seconds).abs() >= 3600.0 && !(looked && n == 24.0),
            "time" | "times" => earlier.is_some_and(|e| n != e as f64 && n != e as f64 + 1.0),
            _ => false,
        }
    })
}

/// Why this summary cannot be shown, or None. People act on it, so a sentence like "a review
/// was requested" must be true: with it, nobody would look.
fn wrong(text: &str, seen: &GuardedEvent, observations: &[Observation]) -> Option<&'static str> {
    let e = &seen.event;
    let about = text.replace(&e.event_id, " ");
    let small = format!("{} ", about.to_lowercase());
    // The beginning of an event id is its time in seconds.
    let raw_time = e.event_id.split('.').next().filter(|t| t.len() >= 9);
    if has_a_time(&about) || raw_time.is_some_and(|t| about.contains(t)) {
        return Some("It has a date or a time of day. People see the right one next to it. Leave it out.");
    }
    if VERDICTS.iter().any(|w| small.contains(w)) {
        return Some("It judges the event. A person does that. Say only what was seen.");
    }
    if small.contains("end_the_summary") {
        return Some("It has the name end_the_summary_with in it. Write only what stands behind that name.");
    }
    let ran = |tool: &str| observations.iter().any(|o| o.tool == tool && o.outcome == "ran");
    if CLAIMS.iter().any(|(words, tool)| words.iter().any(|w| small.contains(w)) && !ran(tool)) {
        return Some("It says that something was done that was not done. Say only what was seen.");
    }
    let known = json!({"event": e.redacted(), "seconds": e.duration_s.round(), "whole": e.duration_s.floor(), "results": observations}).to_string();
    let numbers = |t: &str| -> BTreeSet<String> {
        t.split(|c: char| !c.is_ascii_digit()).map(|n| n.trim_start_matches('0').to_string()).filter(|n| !n.is_empty()).collect()
    };
    // "1 person" is only another way to say "a person".
    let known_numbers = &numbers(&known) | &BTreeSet::from(["1".to_string()]);
    if !numbers(&about).is_subset(&known_numbers) {
        return Some("It has a number that neither the event nor the results have.");
    }
    if has_a_wrong_amount(&about, e.duration_s, count(observations, "zone_history")) {
        return Some("It has a wrong duration or count. Write the seconds of the event as they are given.");
    }
    // Small models slip into another language, mostly where the text was cut.
    if about.chars().any(|c| c.is_alphabetic() && c > '\u{24f}' && !known.contains(c)) {
        return Some("It has letters of another language. Write plain English.");
    }
    (!text.contains(&e.event_id)).then_some("It is too long, or it does not end with the text in end_the_summary_with.")
}

impl Hermes {
    fn ask(&self, messages: &Value, observations: &[Observation], deadline: Instant) -> Result<(String, f64, String, u64), String> {
        let shape = json!({
            "type": "object", "additionalProperties": false, "required": ["action", "number", "text"],
            "properties": {"action": {"enum": Self::choices(observations)}, "number": {"type": "integer", "minimum": 0, "maximum": 720}, "text": {"type": "string", "maxLength": 240}},
        });
        let said = self.model.chat(messages.clone(), Some(shape), 300, deadline)?;
        let v: Value = serde_json::from_str(&said.text).map_err(|_| "it did not answer in the agreed shape")?;
        let action = v["action"].as_str().ok_or("it chose no step")?;
        Ok((action.into(), v["number"].as_f64().unwrap_or_default(), plain(v["text"].as_str().unwrap_or_default()), said.tokens))
    }

    /// The model may correct its summary once. After that the facts are written without it.
    fn summary(&self, first: String, messages: Value, seen: &GuardedEvent, observations: &[Observation], deadline: Instant) -> (String, u64) {
        // It is judged as it will be shown: a long one loses its end.
        let first = tools::short(&first, tools::LONGEST_TEXT);
        let Some(why) = wrong(&first, seen, observations) else { return (first, 0) };
        let mut more = messages;
        let list = more.as_array_mut().expect("a list of messages");
        list.push(json!({"role": "assistant", "content": json!({"action": "finish", "number": 0, "text": first}).to_string()}));
        list.push(json!({"role": "user", "content": format!("This summary cannot be used. {why} Write it again.")}));
        let (text, tokens) = match self.ask(&more, observations, deadline) {
            Ok((action, _, text, tokens)) if action == "finish" => (tools::short(&text, tools::LONGEST_TEXT), tokens),
            Ok((.., tokens)) => (String::new(), tokens),
            Err(_) => (String::new(), 0),
        };
        if wrong(&text, seen, observations).is_none() {
            return (text, tokens);
        }
        (facts(&seen.event, observations), tokens)
    }
}

impl Planner for Hermes {
    fn name(&self) -> &'static str {
        "hermes"
    }

    fn next(&mut self, seen: &GuardedEvent, observations: &[Observation], deadline: Instant) -> Result<Planned, String> {
        // These looks are always needed, so they cost no question to the model.
        if let Some((name, args)) = [("zone_history", json!({"hours": 24})), ("related_events", json!({"minutes": 5})), ("redacted_snapshot", json!({}))]
            .into_iter()
            .find(|(t, _)| !observations.iter().any(|o| o.tool == *t))
        {
            return Ok(Planned { step: Step::Tool { name: name.into(), args }, tokens: 0, cost_usd: 0.0 });
        }
        let e = &seen.event;
        let event = json!({
            "event_id": e.event_id, "event_type": e.event_type.name(), "label": e.label, "camera": e.camera, "zone": e.zone,
            "seconds": e.duration_s.round(), "score": e.score,
        });
        let done: Vec<Value> = observations
            .iter()
            .map(|o| json!({"action": o.tool, "outcome": o.outcome, "result": match &o.result { Ok(v) => short(v), Err(why) => why.chars().take(LONGEST_RESULT).collect() }}))
            .collect();
        let messages = json!([
            {"role": "system", "content": self.prompt},
            {"role": "user", "content": json!({"event": event, "results": done, "end_the_summary_with": format!("[{}]", e.event_id)}).to_string()},
        ]);
        let (action, number, text, mut tokens) = self.ask(&messages, observations, deadline)?;
        let step = match action.as_str() {
            "finish" => {
                let (summary, more) = self.summary(text, messages, seen, observations, deadline);
                tokens = tokens.saturating_add(more);
                Step::Finish { summary: tools::short(&summary, tools::LONGEST_TEXT), proposed_tools: vec![] }
            }
            tool => Step::Tool { name: tool.into(), args: args(tool, number, &text) },
        };
        Ok(Planned { step, tokens, cost_usd: 0.0 })
    }
}
