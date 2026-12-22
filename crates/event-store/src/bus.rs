//! MQTT with nothing lost: the broker keeps messages while a service is down
//! (persistent session, QoS 1), and a message is only confirmed after it is handled.

use crate::{env, telemetry};
use rumqttc::{Client, Event, MqttOptions, Packet, Publish, QoS};
use serde_json::{json, Value};
use std::sync::mpsc::{sync_channel, Receiver};
use std::time::Duration;

pub struct Bus {
    client: Client,
    incoming: Receiver<Publish>,
}

impl Bus {
    pub fn connect(service: &'static str, topics: &'static [&'static str]) -> Self {
        let port = env("MQTT_PORT", "1883").parse().expect("MQTT_PORT must be a port number");
        let mut options = MqttOptions::new(service, env("MQTT_HOST", "mosquitto"), port);
        options.set_keep_alive(Duration::from_secs(10)).set_clean_session(false).set_manual_acks(true).set_max_packet_size(4 << 20, 4 << 20);
        let password_file = env("MQTT_PASSWORD_FILE", "");
        if !password_file.is_empty() {
            let password = std::fs::read_to_string(&password_file).unwrap_or_else(|e| panic!("{password_file}: {e}"));
            options.set_credentials(service, password.trim());
        }
        let (client, mut connection) = Client::new(options, 1000);
        let (tx, incoming) = sync_channel(100);
        let subscriber = client.clone();
        let alive = std::env::temp_dir().join("alive"); // the container healthcheck wants it younger than a minute
        std::thread::spawn(move || {
            for event in connection.iter() {
                match event {
                    Ok(Event::Incoming(packet)) => {
                        let _ = std::fs::write(&alive, "");
                        match packet {
                            Packet::ConnAck(_) => {
                                telemetry::log(service, "info", "connected", json!({ "topics": topics }));
                                for topic in topics {
                                    let _ = subscriber.try_subscribe(*topic, QoS::AtLeastOnce);
                                }
                            }
                            Packet::Publish(p) => {
                                if tx.send(p).is_err() {
                                    return;
                                }
                            }
                            _ => {}
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        telemetry::log(service, "error", "mqtt", json!({ "error": e.to_string() }));
                        std::thread::sleep(Duration::from_secs(1));
                    }
                }
            }
        });
        Self { client, incoming }
    }

    pub fn next(&self, wait: Duration) -> Option<Publish> {
        self.incoming.recv_timeout(wait).ok()
    }

    /// Queue a message. It is sent before any `done` that follows it.
    #[must_use]
    pub fn send(&self, topic: &str, body: &Value) -> bool {
        self.client.try_publish(topic, QoS::AtLeastOnce, false, body.to_string()).is_ok()
    }

    pub fn done(&self, message: &Publish) {
        let _ = self.client.try_ack(message);
    }
}
