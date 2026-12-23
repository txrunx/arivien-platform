//! JSON logs, Prometheus counters on /metrics and OTLP spans over plain HTTP.
//! Telemetry never blocks or stops the pipeline: when it fails, it is dropped.

use crate::{env, now};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

static COUNTERS: Mutex<BTreeMap<String, f64>> = Mutex::new(BTreeMap::new());

pub fn log(service: &str, level: &str, message: &str, fields: Value) {
    println!("{}", json!({"ts": now(), "service": service, "level": level, "message": message, "fields": fields}));
}

/// `add("arivien_decisions_total", "decision", "pass", 1.0)`
pub fn add(metric: &str, label: &str, value: &str, n: f64) {
    let mut c = COUNTERS.lock().unwrap_or_else(|e| e.into_inner());
    *c.entry(format!("{metric}{{{label}=\"{value}\"}}")).or_insert(0.0) += n;
}

/// Shows these values as 0 from the start. Prometheus sees no increase when a counter appears
/// with its first event, so the first held event or failure would cause no warning.
pub fn zero(metric: &str, label: &str, values: &[&str]) {
    values.iter().for_each(|v| add(metric, label, v, 0.0));
}

/// The same without a label. With 0 it appears before the first time it happens, so that
/// "nothing yet" and "not measured" look different.
pub fn count(metric: &str, n: f64) {
    *COUNTERS.lock().unwrap_or_else(|e| e.into_inner()).entry(metric.into()).or_insert(0.0) += n;
}

/// A value that goes up and down, for example an age.
pub fn set(metric: &str, value: f64) {
    COUNTERS.lock().unwrap_or_else(|e| e.into_inner()).insert(metric.into(), value);
}

/// One measured time, as a Prometheus histogram.
pub fn observe(metric: &str, ms: f64) {
    let mut c = COUNTERS.lock().unwrap_or_else(|e| e.into_inner());
    for limit in ["0.5", "1", "2", "5", "10", "25", "50", "100", "250", "1000", "2500", "10000", "30000", "+Inf"] {
        let within = limit.parse::<f64>().map_or(true, |l| ms <= l);
        *c.entry(format!("{metric}_bucket{{le=\"{limit}\"}}")).or_insert(0.0) += f64::from(u8::from(within));
    }
    *c.entry(format!("{metric}_sum")).or_insert(0.0) += ms;
    *c.entry(format!("{metric}_count")).or_insert(0.0) += 1.0;
}

fn exposition() -> String {
    COUNTERS.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(k, v)| format!("{k} {v}\n")).collect()
}

pub fn serve_metrics() {
    let address = env("METRICS_ADDR", "0.0.0.0:9100");
    if address == "off" {
        return;
    }
    let listener = TcpListener::bind(&address).unwrap_or_else(|e| panic!("METRICS_ADDR {address}: {e}"));
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            read_head(&mut stream);
            let body = exposition();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain; version=0.0.4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
}

/// Reads to the empty line. A request can come in pieces, and closing a connection with
/// unread bytes cuts off the answer.
fn read_head(stream: &mut impl Read) {
    let (mut head, mut part) = (Vec::new(), [0; 2048]);
    while head.len() < 16_384 && !head.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut part) {
            Ok(n) if n > 0 => head.extend_from_slice(&part[..n]),
            _ => break,
        }
    }
}

/// A trace id for work that does not begin with an event, such as a question.
pub fn new_trace() -> String {
    let part = || std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), now().to_bits());
    format!("{:016x}{:016x}", part(), part())
}

/// One finished piece of work. All services use the trace id of the event, so a
/// trace shows camera event, decision and alert together.
pub fn span(service: &'static str, name: &'static str, trace_id: &str, started: f64, attributes: &[(&str, String)]) {
    queue(|| otlp((service, name, 0), None, trace_id, (started, now()), attributes));
}

/// A step inside the span `parent` of the same service. `n` tells equal steps apart.
pub fn child(
    service: &'static str,
    (name, n): (&'static str, usize),
    parent: Option<&'static str>,
    trace_id: &str,
    times: (f64, f64),
    attributes: &[(&str, String)],
) {
    queue(|| otlp((service, name, n), parent, trace_id, times, attributes));
}

fn queue(body: impl FnOnce() -> Value) {
    static QUEUE: OnceLock<Option<SyncSender<Value>>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let endpoint = env("OTEL_EXPORTER_OTLP_ENDPOINT", "");
        let host = endpoint.strip_prefix("http://")?.trim_end_matches('/').to_string();
        let (tx, rx) = sync_channel::<Value>(256);
        std::thread::spawn(move || rx.iter().for_each(|body| drop(post(&host, &body.to_string()))));
        Some(tx)
    });
    if let Some(q) = queue {
        let _ = q.try_send(body());
    }
}

fn span_id(trace_id: &str, service: &str, name: &str, n: usize) -> String {
    let mut hash = DefaultHasher::new();
    (trace_id, service, name, n).hash(&mut hash);
    format!("{:016x}", hash.finish().max(1))
}

fn otlp((service, name, n): (&str, &str, usize), parent: Option<&str>, trace_id: &str, (started, ended): (f64, f64), attributes: &[(&str, String)]) -> Value {
    let text = |k: &str, v: &str| json!({"key": k, "value": {"stringValue": v}});
    let nanos = |t: f64| format!("{:.0}", t * 1e9);
    json!({"resourceSpans": [{
        "resource": {"attributes": [text("service.name", service)]},
        "scopeSpans": [{"scope": {"name": "arivien"}, "spans": [{
            "traceId": trace_id, "spanId": span_id(trace_id, service, name, n), "name": name, "kind": 1,
            "parentSpanId": parent.map_or_else(String::new, |p| span_id(trace_id, service, p, 0)),
            "startTimeUnixNano": nanos(started), "endTimeUnixNano": nanos(ended),
            "attributes": attributes.iter().map(|(k, v)| text(k, v)).collect::<Vec<_>>(),
        }]}],
    }]})
}

fn post(host: &str, body: &str) -> std::io::Result<()> {
    let wait = Duration::from_secs(2);
    let address = host.to_socket_addrs()?.next().ok_or(std::io::ErrorKind::NotFound)?;
    let mut s = TcpStream::connect_timeout(&address, wait)?;
    s.set_read_timeout(Some(wait))?;
    s.set_write_timeout(Some(wait))?;
    write!(
        s,
        "POST /v1/traces HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    let _ = s.read(&mut [0; 512])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_are_in_prometheus_format() {
        add("arivien_test_total", "decision", "pass", 1.0);
        add("arivien_test_total", "decision", "pass", 1.0);
        assert!(exposition().contains("arivien_test_total{decision=\"pass\"} 2\n"));
    }

    #[test]
    fn a_counter_is_there_before_the_first_event() {
        zero("arivien_zero_total", "decision", &["hold"]);
        assert!(exposition().contains("arivien_zero_total{decision=\"hold\"} 0\n"));
    }

    #[test]
    fn a_span_fits_its_schema() {
        let sent = otlp(("s", "tool", 1), Some("triage"), &new_trace(), (1.0, 2.0), &[("tool", "zone_history".into())]);
        let span = &sent["resourceSpans"][0]["scopeSpans"][0]["spans"][0];
        assert_eq!(crate::schema::problems(&crate::schema::load("trace-span"), span), [""; 0]);
    }

    #[test]
    fn a_time_lands_in_its_buckets() {
        observe("arivien_test_ms", 3.0);
        let text = exposition();
        assert!(text.contains("arivien_test_ms_bucket{le=\"2\"} 0\n") && text.contains("arivien_test_ms_bucket{le=\"5\"} 1\n"), "{text}");
    }

    #[test]
    fn a_request_in_pieces_is_read_to_its_end() {
        let mut rest = (&b"GET /metrics HTTP/1.1\r\n"[..]).chain(&b"Host: x\r\n\r\n"[..]);
        read_head(&mut rest);
        assert_eq!(rest.read(&mut [0; 9]).unwrap(), 0);
    }

    #[test]
    fn a_step_names_the_span_it_belongs_to() {
        let one =
            |id: (&'static str, &'static str, usize), parent| otlp(id, parent, "t", (0.0, 1.0), &[])["resourceSpans"][0]["scopeSpans"][0]["spans"][0].clone();
        let (whole, first, second) = (one(("svc", "triage", 0), None), one(("svc", "tool", 1), Some("triage")), one(("svc", "tool", 2), Some("triage")));
        assert_eq!(first["parentSpanId"], whole["spanId"]);
        assert_ne!(first["spanId"], second["spanId"]);
    }

    #[test]
    fn a_span_is_posted_as_otlp() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = listener.local_addr().unwrap().to_string();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut got = String::new();
            while !got.contains("resourceSpans") {
                let mut b = [0; 4096];
                let n = s.read(&mut b).unwrap();
                got += &String::from_utf8_lossy(&b[..n]);
            }
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
            got
        });
        post(&host, &otlp(("svc", "work", 0), None, &"a".repeat(32), (now(), now()), &[("k", "v".into())]).to_string()).unwrap();
        assert!(server.join().unwrap().starts_with("POST /v1/traces"));
    }
}
