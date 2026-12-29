//! What people named and drew: cameras, areas and their rules in words, for the page Ask. The
//! settings page writes it. No address, no login and no password of a camera is in here.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct About {
    pub place: String,
    #[serde(default)]
    pub hours: Vec<String>,
    #[serde(default)]
    pub closed_on: Vec<String>,
    #[serde(default)]
    pub cameras: Vec<Camera>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub id: String,
    pub name: String,
    pub on: bool,
    pub records: bool,
    /// "people", "vehicles", "bottle"
    pub looks_for: Vec<String>,
    #[serde(default)]
    pub areas: Vec<Area>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Area {
    pub id: String,
    pub name: String,
    /// "Nobody may be here"
    pub rule: String,
    /// "always" or "outside mon-fri 09:00-18:00"
    pub applies: String,
    pub seconds: f64,
    pub also: Vec<String>,
}

fn list(words: &[String]) -> String {
    match words {
        [] => "nothing".into(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

impl Camera {
    pub fn sentence(&self) -> String {
        let state = match (self.on, self.records) {
            (false, _) => "is switched off in the settings",
            (true, true) => "is switched on and records video",
            (true, false) => "is switched on and records no video",
        };
        let areas: Vec<_> = self.areas.iter().map(|a| a.name.clone()).collect();
        let areas = if areas.is_empty() { "No area is drawn on it, so it gives no alert".into() } else { format!("Areas: {}", list(&areas)) };
        format!("Camera {} {state}. It looks for {}. {areas}", self.name, list(&self.looks_for))
    }
}

impl Area {
    pub fn sentence(&self, camera: &str) -> String {
        let also = if self.also.is_empty() { String::new() } else { format!(". Besides people it counts {}", list(&self.also)) };
        format!("Area {} on camera {camera}. {}, after {:.0} seconds. The rule applies {}{also}", self.name, self.rule, self.seconds, self.applies)
    }
}

impl About {
    /// What people call a camera or an area with this id.
    pub fn name(&self, id: &str) -> Option<&str> {
        let camera = self.cameras.iter().find(|c| c.id == id).map(|c| c.name.as_str());
        camera.or_else(|| self.areas().find(|(_, a)| a.id == id).map(|(_, a)| a.name.as_str()))
    }

    pub fn areas(&self) -> impl Iterator<Item = (&Camera, &Area)> {
        self.cameras.iter().flat_map(|c| c.areas.iter().map(move |a| (c, a)))
    }

    pub fn is_empty(&self) -> bool {
        self.cameras.is_empty()
    }
}
