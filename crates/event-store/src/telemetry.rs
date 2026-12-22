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
            let _ = stream.read(&mut [0; 2048]);
            let body = exposition();
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/plain; version=0.0.4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
}

/// One finished piece of work. All services use the trace id of the event, so a
/// trace shows camera event, decision and alert together.
pub fn span(service: &'static str, name: &'static str, trace_id: &str, started: f64, attributes: &[(&str, String)]) {
    static QUEUE: OnceLock<Option<SyncSender<Value>>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let endpoint = env("OTEL_EXPORTER_OTLP_ENDPOINT", "");
        let host = endpoint.strip_prefix("http://")?.trim_end_matches('/').to_string();
        let (tx, rx) = sync_channel::<Value>(256);
        std::thread::spawn(move || rx.iter().for_each(|body| drop(post(&host, &body.to_string()))));
        Some(tx)
    });
    if let Some(q) = queue {
        let _ = q.try_send(otlp(service, name, trace_id, started, attributes));
    }
}

fn otlp(service: &str, name: &str, trace_id: &str, started: f64, attributes: &[(&str, String)]) -> Value {
    let mut hash = DefaultHasher::new();
    (trace_id, service, name).hash(&mut hash);
    let text = |k: &str, v: &str| json!({"key": k, "value": {"stringValue": v}});
    let nanos = |t: f64| format!("{:.0}", t * 1e9);
    json!({"resourceSpans": [{
        "resource": {"attributes": [text("service.name", service)]},
        "scopeSpans": [{"scope": {"name": "arivien"}, "spans": [{
            "traceId": trace_id, "spanId": format!("{:016x}", hash.finish().max(1)), "name": name, "kind": 1,
            "startTimeUnixNano": nanos(started), "endTimeUnixNano": nanos(now()),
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
    write!(s, "POST /v1/traces HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())?;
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
        post(&host, &otlp("svc", "work", &"a".repeat(32), now(), &[("k", "v".into())]).to_string()).unwrap();
        assert!(server.join().unwrap().starts_with("POST /v1/traces"));
    }
}
