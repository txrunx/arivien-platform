//! Looks for cameras in the network of the site: which computers answer on the port that
//! cameras stream on. It runs as a service of its own that holds no secret, because it is
//! the only part of the settings that reaches the network of the customer.

use serde_json::{json, Value};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicU16, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;

const PORTS: [u16; 2] = [554, 8554];
const WAIT: Duration = Duration::from_millis(500);
const WORKERS: usize = 64;

/// "192.168.1.0/24", "192.168.1.20" and "192.168.1" are the same network. Only private ones.
pub fn network(text: &str) -> Option<[u8; 3]> {
    let parts: Vec<u8> = text.trim().split('/').next()?.split('.').take(3).map(str::parse).collect::<Result<_, _>>().ok()?;
    let net: [u8; 3] = parts.try_into().ok()?;
    Ipv4Addr::new(net[0], net[1], net[2], 1).is_private().then_some(net)
}

pub fn scan(net: [u8; 3]) -> Vec<Value> {
    let (next, found) = (AtomicU16::new(1), Mutex::new(vec![]));
    std::thread::scope(|s| {
        for _ in 0..WORKERS {
            s.spawn(|| loop {
                let n = next.fetch_add(1, Relaxed);
                if n > 254 {
                    return;
                }
                let ip = Ipv4Addr::new(net[0], net[1], net[2], n as u8);
                if let Some(port) = PORTS.into_iter().find(|p| TcpStream::connect_timeout(&SocketAddr::from((ip, *p)), WAIT).is_ok()) {
                    found.lock().expect("no panic above").push((n, json!({"ip": ip.to_string(), "port": port})));
                }
            });
        }
    });
    let mut found = found.into_inner().expect("no panic above");
    found.sort_by_key(|(n, _)| *n);
    found.into_iter().map(|(_, v)| v).collect()
}

pub fn answer(method: &str, path: &str, body: &str) -> (u16, Value) {
    let asked: Value = serde_json::from_str(body).unwrap_or_default();
    match (method, path) {
        ("GET", "/health") => (200, json!({"ok": true})),
        ("POST", "/scan") => match network(asked["network"].as_str().unwrap_or_default()) {
            Some(net) => (200, json!({"found": scan(net)})),
            None => (400, json!({"error": "Write the start of the network, for example 192.168.1"})),
        },
        _ => (404, json!({"error": "not found"})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_private_networks_are_searched() {
        assert_eq!(network("192.168.1.0/24"), Some([192, 168, 1]));
        assert_eq!(network(" 10.0.7 "), Some([10, 0, 7]));
        for bad in ["8.8.8.8", "192.168", "a.b.c", "", "127.0.0.1", "300.1.1.1"] {
            assert_eq!(network(bad), None, "{bad}");
        }
    }
}
