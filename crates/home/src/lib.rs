//! What Home Assistant gets to know. It finds the devices by itself (MQTT discovery). The
//! way is one-directional: Home Assistant can switch on lamps and sirens, and only a person
//! who is signed in to Arivien can answer an alert.

use event_store::title;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// home.json, written by the settings page.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Home {
    pub on: bool,
    /// Tells two sites at one Home Assistant apart. Made once, never changed.
    pub id: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: Option<String>,
    pub pictures: bool,
    pub site: String,
    pub link: String,
    pub areas: BTreeMap<String, Area>,
    pub cameras: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Area {
    pub name: String,
    pub kind: String,
}

/// An area is "on" for this long after an alert. Home Assistant switches it off by itself.
const ON_FOR_S: u32 = 60;
/// After a break in the connection old alerts must not start a siren.
pub const TOO_OLD_S: f64 = 600.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub topic: String,
    pub body: String,
    pub retain: bool,
}

fn message(topic: String, body: &Value, retain: bool) -> Message {
    Message { topic, body: body.as_str().map_or_else(|| body.to_string(), String::from), retain }
}

impl Home {
    pub fn node(&self) -> String {
        format!("arivien_{}", if self.id.is_empty() { "site" } else { &self.id })
    }

    /// "This computer" means the computer, not the container that this program runs in.
    pub fn address(&self) -> String {
        let here = self.host == "localhost" || self.host.starts_with("127.") || self.host == "::1";
        if here {
            "host.docker.internal".into()
        } else {
            self.host.clone()
        }
    }

    pub fn topic(&self, what: &str) -> String {
        format!("arivien/{}/{what}", self.node())
    }

    /// Everything that Home Assistant shows for this site.
    pub fn discovery(&self) -> Vec<Message> {
        let node = self.node();
        let mut device = json!({"identifiers": [node], "name": format!("Arivien {}", self.site).trim(), "manufacturer": "Arivien", "model": "Arivien Platform", "sw_version": env!("CARGO_PKG_VERSION")});
        if !self.link.is_empty() {
            device["configuration_url"] = json!(self.link);
        }
        let entity = |component: &str, id: &str, name: &str, more: Value| {
            let mut v = json!({"name": name, "unique_id": format!("{node}_{id}"), "object_id": format!("{node}_{id}"), "availability_topic": self.topic("online"), "device": device});
            more.as_object().into_iter().flatten().for_each(|(k, x)| v[k] = x.clone());
            message(format!("homeassistant/{component}/{node}/{id}/config"), &v, true)
        };
        let mut out: Vec<_> = self
            .areas
            .iter()
            .filter(|(_, a)| a.kind != "counted")
            .map(|(id, a)| {
                let class = if ["closed", "valuable"].contains(&a.kind.as_str()) { "safety" } else { "motion" };
                let state = self.topic(&format!("area/{id}"));
                entity(
                    "binary_sensor",
                    &format!("area_{id}"),
                    &a.name,
                    json!({"device_class": class, "state_topic": state, "off_delay": ON_FOR_S, "json_attributes_topic": format!("{state}/attributes")}),
                )
            })
            .collect();
        let waiting = self.topic("waiting");
        out.push(entity(
            "sensor",
            "waiting",
            "Alerts waiting",
            json!({"state_topic": waiting, "state_class": "measurement", "icon": "mdi:shield-alert-outline"}),
        ));
        out.push(entity(
            "binary_sensor",
            "needs_answer",
            "Needs an answer",
            json!({"device_class": "problem", "state_topic": waiting, "value_template": "{{ 'ON' if value | int > 0 else 'OFF' }}"}),
        ));
        let last = self.topic("last");
        out.push(entity(
            "sensor",
            "last_alert",
            "Last alert",
            json!({"state_topic": last, "json_attributes_topic": format!("{last}/attributes"), "icon": "mdi:cctv"}),
        ));
        if self.pictures {
            out.push(entity("image", "last_picture", "Last alert picture", json!({"image_topic": self.topic("picture"), "content_type": "image/jpeg"})));
        }
        out
    }

    /// For one alert: the area goes on, and the text says what it was.
    pub fn alert(&self, a: &Value, must_answer: bool) -> Vec<Message> {
        let text = |k: &str| a[k].as_str().unwrap_or_default();
        let (zone, camera) = (text("zone"), text("camera"));
        let what = title(text("event_type"));
        let area = self.areas.get(zone).map_or_else(|| zone.replace('_', " "), |a| a.name.clone());
        let more = json!({"what": what, "area": area, "camera": self.cameras.get(camera).map_or(camera, String::as_str), "needs_answer": must_answer, "seconds": a["duration_s"],
            "started_at": a["started_at"], "link": self.link});
        let mut out = vec![];
        if self.areas.contains_key(zone) {
            let state = self.topic(&format!("area/{zone}"));
            out.push(message(format!("{state}/attributes"), &more, false));
            out.push(message(state, &json!("ON"), false));
        }
        let last = self.topic("last");
        out.push(message(format!("{last}/attributes"), &more, true));
        out.push(message(last, &json!(if area.is_empty() { what.to_string() } else { format!("{what}: {area}") }), true));
        out
    }
}

/// What went wrong, for a person. The address is no secret, the password is not in it.
pub fn trouble(e: &str) -> &'static str {
    let e = e.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| e.contains(w));
    if has(&["badusername", "notauthorized", "not authorized", "bad user"]) {
        "Home Assistant refuses the user name or the password."
    } else if has(&["refused"]) {
        "A computer answers at this address, but no MQTT broker runs there. Install and start \"Mosquitto broker\" in Home Assistant, and check the port (1883)."
    } else if has(&["lookup", "resolve", "name or service"]) {
        "This name is not known in the network. Use the number of Home Assistant, for example 192.168.1.10."
    } else {
        "Home Assistant does not answer at this address."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> Home {
        serde_json::from_value(json!({"on": true, "id": "ab12", "host": "h", "port": 1883, "pictures": true, "site": "Plant 1", "link": "https://10.0.0.5:8443",
            "areas": {"store": {"name": "Medicine store", "kind": "closed"}, "door": {"name": "Door", "kind": "watched"}, "line": {"name": "Line", "kind": "counted"}}, "cameras": {"cam1": "Camera 1"}}))
        .unwrap()
    }

    #[test]
    fn this_computer_is_not_the_container() {
        assert_eq!(home().address(), "h");
        assert_eq!(Home { host: "127.0.0.1".into(), ..home() }.address(), "host.docker.internal");
    }

    #[test]
    fn home_assistant_finds_every_area_that_alerts() {
        let all = home().discovery();
        let topics: Vec<_> = all.iter().map(|m| m.topic.as_str()).collect();
        assert!(topics.contains(&"homeassistant/binary_sensor/arivien_ab12/area_store/config") && !topics.iter().any(|t| t.contains("area_line")));
        assert_eq!(all.len(), 6);
        let store: Value = serde_json::from_str(&all.iter().find(|m| m.topic.contains("area_store")).unwrap().body).unwrap();
        assert_eq!((&store["name"], &store["device_class"], &store["device"]["name"]), (&json!("Medicine store"), &json!("safety"), &json!("Arivien Plant 1")));
        assert!(all.iter().all(|m| m.retain));
    }

    #[test]
    fn an_alert_switches_its_area_on() {
        let sent = home().alert(&json!({"event_type": "unauthorized_presence", "zone": "store", "camera": "cam1", "duration_s": 8.0}), true);
        assert!(sent.contains(&Message { topic: "arivien/arivien_ab12/area/store".into(), body: "ON".into(), retain: false }));
        assert_eq!(sent.last().unwrap().body, "Person in a closed area: Medicine store");
        let more: Value = serde_json::from_str(&sent[0].body).unwrap();
        assert_eq!((&more["camera"], &more["needs_answer"]), (&json!("Camera 1"), &json!(true)));
        // An area that is gone from the settings still gives the text.
        assert_eq!(home().alert(&json!({"event_type": "loitering", "zone": "old_gate"}), false).len(), 2);
    }
}
