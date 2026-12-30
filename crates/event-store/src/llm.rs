//! A model that runs on this site, asked over the chat interface that llama.cpp, vLLM and
//! Ollama share. No address, no model: nothing is ever sent to a service by default.

use crate::env;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct Llm {
    url: String,
    model: String,
    key: Option<String>,
    /// Learned from the first empty answer: this model thinks until nothing is left to say.
    no_thinking: Arc<AtomicBool>,
}

pub struct Said {
    pub text: String,
    pub tokens: u64,
}

impl Llm {
    /// `AGENT` reads AGENT_URL, AGENT_MODEL and AGENT_KEY_FILE. None without an address.
    pub fn from_env(prefix: &str) -> Option<Self> {
        let url = env(&format!("{prefix}_URL"), "");
        let file = env(&format!("{prefix}_KEY_FILE"), "");
        let key = (!file.is_empty()).then(|| std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{file}: {e}")).trim().to_string());
        (!url.is_empty()).then(|| Self::new(&url, &env(&format!("{prefix}_MODEL"), "local"), key))
    }

    pub fn new(url: &str, model: &str, key: Option<String>) -> Self {
        Self { url: url.trim_end_matches('/').into(), model: model.into(), key: key.filter(|k| !k.is_empty()), no_thinking: Arc::default() }
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    /// `schema` forces the answer into this JSON shape. Returns before `deadline`.
    ///
    /// Models that think first can use up their words before they answer. llama.cpp and vLLM stop
    /// that with `enable_thinking`. Ollama does not know this word and wants `reasoning_effort`,
    /// which others may refuse, so it is sent only after an empty answer.
    pub fn chat(&self, messages: Value, schema: Option<Value>, longest: u32, deadline: Instant) -> Result<Said, String> {
        let quiet = self.no_thinking.load(Ordering::Relaxed);
        let first = self.once(&messages, &schema, longest, deadline, quiet)?;
        if !first.text.is_empty() {
            return Ok(first);
        }
        if quiet {
            return Err("the model said nothing".into());
        }
        let again = self.once(&messages, &schema, longest, deadline, true)?;
        if again.text.is_empty() {
            return Err("the model said nothing".into());
        }
        self.no_thinking.store(true, Ordering::Relaxed);
        Ok(Said { tokens: first.tokens.saturating_add(again.tokens), ..again })
    }

    fn once(&self, messages: &Value, schema: &Option<Value>, longest: u32, deadline: Instant, no_thinking: bool) -> Result<Said, String> {
        let left = deadline.saturating_duration_since(Instant::now());
        if left < Duration::from_millis(50) {
            return Err("no time left".into());
        }
        let mut body =
            json!({"model": self.model, "messages": messages, "max_tokens": longest, "temperature": 0, "chat_template_kwargs": {"enable_thinking": false}});
        if no_thinking {
            body["reasoning_effort"] = json!("none");
        }
        if let Some(schema) = schema {
            body["response_format"] = json!({"type": "json_schema", "json_schema": {"name": "answer", "strict": true, "schema": schema}});
        }
        let mut request = ureq::post(&format!("{}/v1/chat/completions", self.url)).timeout(left).set("Content-Type", "application/json");
        if let Some(key) = &self.key {
            request = request.set("Authorization", &format!("Bearer {key}"));
        }
        // Only the kind of error is told: an answer of the model may repeat what it was asked.
        let reply = request.send_string(&body.to_string()).map_err(|e| match e {
            ureq::Error::Status(code, _) => format!("the model answered {code}"),
            ureq::Error::Transport(t) => format!("the model does not answer: {}", t.kind()),
        })?;
        let v: Value = serde_json::from_str(&reply.into_string().map_err(|e| e.to_string())?).map_err(|_| "the model sent no JSON")?;
        let message = v["choices"][0]["message"].as_object().ok_or("the model said nothing")?;
        let said = message.get("content").and_then(Value::as_str).unwrap_or_default();
        // Some servers leave the thoughts in the answer. Thoughts without an end are no answer.
        let text = match said.trim_start().strip_prefix("<think>") {
            Some(thoughts) => thoughts.split_once("</think>").map_or("", |(_, answer)| answer),
            None => said,
        };
        let text = text.trim().to_string();
        // A server that does not count must not make the budget endless: four letters are a token.
        let tokens = v["usage"]["total_tokens"].as_u64().unwrap_or((body.to_string().len() + text.len()) as u64 / 4);
        Ok(Said { text, tokens })
    }
}

/// Answers each request with the next of these texts. For tests of everything that asks a model.
pub fn pretend_model(answers: Vec<String>) -> (String, std::sync::mpsc::Receiver<Value>) {
    let server = tiny_http::Server::http("127.0.0.1:0").expect("a free port");
    let url = format!("http://{}", server.server_addr().to_ip().expect("an address"));
    let (tx, seen) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for text in answers {
            let Ok(mut request) = server.recv() else { return };
            let mut body = String::new();
            let _ = request.as_reader().read_to_string(&mut body);
            let _ = tx.send(serde_json::from_str(&body).unwrap_or_default());
            let answer = json!({"choices": [{"message": {"content": text}}], "usage": {"total_tokens": 100}});
            let _ = request.respond(tiny_http::Response::from_string(answer.to_string()));
        }
    });
    (url, seen)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn soon() -> Instant {
        Instant::now() + Duration::from_secs(5)
    }

    #[test]
    fn the_shape_of_the_answer_is_asked_for() {
        let (url, seen) = pretend_model(vec!["{}".into()]);
        let said = Llm::new(&url, "m", None).chat(json!([]), Some(json!({"type": "object"})), 10, soon()).unwrap();
        assert_eq!((said.text.as_str(), said.tokens), ("{}", 100));
        assert_eq!(seen.recv().unwrap()["response_format"]["json_schema"]["schema"]["type"], "object");
    }

    #[test]
    fn a_model_that_only_thinks_is_asked_again_without_thinking() {
        let (url, seen) = pretend_model(vec!["".into(), "yes".into(), "again".into()]);
        let m = Llm::new(&url, "m", None);
        let said = m.chat(json!([]), None, 10, soon()).unwrap();
        assert_eq!((said.text.as_str(), said.tokens), ("yes", 200), "both answers count");
        assert_eq!(m.clone().chat(json!([]), None, 10, soon()).unwrap().text, "again");
        let asked: Vec<Value> = seen.try_iter().map(|v| v["reasoning_effort"].clone()).collect();
        assert_eq!(asked, [Value::Null, json!("none"), json!("none")], "it is learned once");
    }

    #[test]
    fn thoughts_are_no_answer() {
        let (url, _seen) = pretend_model(vec!["<think>hm</think> {}".into(), "<think>hm".into(), "".into()]);
        let m = Llm::new(&url, "m", None);
        assert_eq!(m.chat(json!([]), None, 10, soon()).unwrap().text, "{}");
        assert!(m.chat(json!([]), None, 10, soon()).is_err_and(|e| e == "the model said nothing"));
    }

    #[test]
    fn a_model_that_is_away_is_an_error_and_not_a_wait() {
        let started = Instant::now();
        assert!(Llm::new("http://127.0.0.1:9", "m", None).chat(json!([]), None, 10, soon()).is_err());
        assert!(Llm::new("http://127.0.0.1:9", "m", None).chat(json!([]), None, 10, Instant::now()).is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
