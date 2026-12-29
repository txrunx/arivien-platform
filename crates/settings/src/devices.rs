//! Who gets messages in the Arivien app: every person switches it on for their own phone.

use crate::auth::{random, save};
use event_store::app::{allowed, App, Device};
use event_store::now;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

const MOST_FOR_ONE: usize = 10;
const MOST: usize = 200;

pub struct Devices {
    /// Kept with the users
    own: PathBuf,
    /// For the notifier
    out: PathBuf,
    also: String,
    app: Mutex<App>,
}

impl Devices {
    pub fn open(own: &Path, phone: &Path, also: String) -> Result<Self, String> {
        let own = own.join("app.json");
        let app = match std::fs::read_to_string(&own) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| format!("app.json: {e}"))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => App::new()?,
            Err(e) => return Err(format!("app.json: {e}")),
        };
        let devices = Self { own, out: phone.join("app.json"), also, app: Mutex::new(app) };
        devices.write(&devices.lock())?;
        Ok(devices)
    }

    fn lock(&self) -> MutexGuard<'_, App> {
        self.app.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn write(&self, app: &App) -> Result<(), String> {
        let text = serde_json::to_string(app).map_err(|e| e.to_string())?;
        for file in [&self.own, &self.out] {
            if std::fs::read_to_string(file).ok().as_deref() != Some(&text) {
                save(file, &text)?;
            }
        }
        Ok(())
    }

    /// Takes the change only when it is on the disk.
    fn change(&self, f: impl FnOnce(&mut App)) -> Result<(), String> {
        let mut app = self.lock();
        let mut new = app.clone();
        f(&mut new);
        if new != *app {
            self.write(&new)?;
            *app = new;
        }
        Ok(())
    }

    /// Never an address or a key of a device: they would let somebody else write to it.
    pub fn of(&self, person: &str) -> Value {
        let app = self.lock();
        let mine: Vec<_> = app.devices.iter().filter(|d| d.person == person).map(|d| json!({"id": d.id, "name": d.name, "added": d.added})).collect();
        json!({"key": app.public, "devices": mine, "all": app.devices.len()})
    }

    pub fn ids(&self, person: &str) -> Vec<String> {
        self.lock().devices.iter().filter(|d| d.person == person).map(|d| d.id.clone()).collect()
    }

    /// A browser that comes again keeps its place, also with a new address: then it says its id
    /// or the old address. One that another person used before now
    /// belongs to the one who is signed in.
    pub fn add(&self, person: &str, v: &Value) -> Result<String, String> {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let (endpoint, p256dh, auth) = (text(&v["endpoint"]), text(&v["keys"]["p256dh"]), text(&v["keys"]["auth"]));
        if !allowed(&endpoint, &self.also) {
            return Err("This browser uses a push service that Arivien does not know. Try Chrome, Edge, Firefox or Safari.".into());
        }
        let key = |s: &str, bytes: usize| {
            use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
            URL_SAFE_NO_PAD.decode(s).is_ok_and(|k| k.len() == bytes)
        };
        if !key(&p256dh, 65) || !key(&auth, 16) {
            return Err("The keys of this browser are not readable.".into());
        }
        let name: String = text(&v["name"]).chars().filter(|c| !c.is_control()).take(40).collect();
        let name = if name.trim().is_empty() { "Device".into() } else { name.trim().to_string() };
        let mut id = random(8);
        let mut full = false;
        self.change(|app| {
            let same = |d: &Device| d.endpoint == endpoint || (d.person == person && (v["was"] == d.endpoint || v["device"] == d.id));
            let old = app.devices.iter().position(same).map(|i| app.devices.remove(i));
            let added = old.as_ref().filter(|d| d.person == person).map_or_else(now, |d| d.added);
            if let Some(d) = old {
                id = d.id;
            }
            if app.devices.iter().filter(|d| d.person == person).count() >= MOST_FOR_ONE {
                let oldest = app.devices.iter().enumerate().filter(|(_, d)| d.person == person).min_by(|a, b| a.1.added.total_cmp(&b.1.added)).map(|(i, _)| i);
                oldest.map(|i| app.devices.remove(i));
            }
            full = app.devices.len() >= MOST;
            if !full {
                app.devices.push(Device { id: id.clone(), person: person.into(), name, added, endpoint, p256dh, auth });
            }
        })?;
        if full {
            return Err("Too many phones get messages. Remove one first.".into());
        }
        Ok(id)
    }

    /// By its id, or by the address that only this browser knows.
    pub fn remove(&self, person: &str, which: &str) -> Result<(), String> {
        self.change(|app| app.devices.retain(|d| d.person != person || (d.id != which && d.endpoint != which)))
    }

    /// The person is gone or has another password: a lost phone must not go on getting alerts.
    pub fn forget_person(&self, person: &str) -> Result<(), String> {
        self.change(|app| app.devices.retain(|d| d.person != person))
    }

    /// The push service says that the app is not there any more.
    pub fn forget(&self, ids: &Value) -> Result<(), String> {
        let gone = |id: &str| ids.as_array().is_some_and(|l| l.iter().any(|g| g == id));
        self.change(|app| app.devices.retain(|d| !gone(&d.id)))
    }
}
