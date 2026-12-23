//! arivien-gateway: finished alerts in, their classified part out to a cloud. The broker is
//! its queue: an alert is confirmed only after the cloud took it. It has no database.
//!
//! SEAM (proposals from a cloud): nothing comes back in. A cloud may later write to
//! arivien/proposals/inbox, and a person on site decides about each proposal.

use event_store::{bus::Bus, env, env_num, now, telemetry, TOPIC_NOTIFY, TOPIC_PENDING};
use gateway::{Cloud, Sent};
use serde_json::{json, Value};
use std::time::Duration;

const SERVICE: &str = "arivien-gateway";

fn main() {
    let file = |name: &str, default: &str| env(name, default);
    let cloud = Cloud::new(
        &env("CLOUD_URL", ""),
        file("CLOUD_CA_FILE", "/run/secrets/cloud_ca"),
        file("CLOUD_CERT_FILE", "/run/secrets/cloud_cert"),
        file("CLOUD_KEY_FILE", "/run/secrets/cloud_key"),
    )
    .unwrap_or_else(|e| {
        telemetry::log(SERVICE, "error", "not started", json!({ "error": e }));
        std::process::exit(1)
    });
    let give_up_after = env_num("CLOUD_GIVE_UP_S", 86400.0);
    telemetry::log(SERVICE, "info", "starting", json!({}));
    telemetry::zero("arivien_cloud_total", "result", &["sent", "failed", "dropped", "given_up"]);
    telemetry::serve_metrics();
    let bus = Bus::connect(SERVICE, &[TOPIC_PENDING, TOPIC_NOTIFY]);
    loop {
        let Some(m) = bus.next(Duration::from_secs(20)) else { continue };
        let started = now();
        let alert: Value = serde_json::from_slice(&m.payload).unwrap_or_default();
        let created = alert["created_at"].as_f64().unwrap_or_else(now);
        let (mut wait, mut sha256) = (2, None);
        let (result, why) = loop {
            match cloud.send(&alert) {
                Sent::Yes(hash) => {
                    sha256 = Some(hash);
                    break ("sent", None);
                }
                Sent::Dropped(why) => break ("dropped", Some(why)),
                Sent::Later(error) => {
                    telemetry::add("arivien_cloud_total", "result", "failed", 1.0);
                    telemetry::log(SERVICE, "error", "not sent", json!({"alert": alert["alert_id"], "error": error}));
                    if now() - created > give_up_after {
                        break ("given_up", Some(error));
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(wait));
            wait = (wait * 2).min(60);
        };
        telemetry::add("arivien_cloud_total", "result", result, 1.0);
        telemetry::log(
            SERVICE,
            if why.is_some() { "error" } else { "info" },
            "cloud",
            json!({"alert": alert["alert_id"], "result": result, "why": why, "sha256": sha256}),
        );
        if let Some(trace) = alert["trace_id"].as_str() {
            telemetry::span(SERVICE, "cloud", trace, started, &[("result", result.into()), ("sha256", sha256.unwrap_or_default())]);
        }
        bus.done(&m);
    }
}
