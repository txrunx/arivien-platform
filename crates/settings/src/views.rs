//! Who looked at pictures and video that are not blurred. One line for each look, in a file
//! that only this service has. The same person at the same thing counts once in ten minutes.

use event_store::now;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

const SAME_LOOK_S: f64 = 600.0;
pub const KEEP_DAYS: f64 = 180.0;
const MOST: usize = 20_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub at: f64,
    pub person: String,
    /// live, film, photo, video, recorder
    pub what: String,
    /// The camera, or the event of a photo or video
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub which: String,
    /// The part of a film
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<(u64, u64)>,
}

/// What is seen, which one, and the part of a film
type Look = (&'static str, String, Option<(u64, u64)>);

/// What an address shows, or None when nothing clear is behind it.
fn look(port: &str, path: &str) -> Option<Look> {
    if port == "8444" {
        return Some(("recorder", String::new(), None));
    }
    let parts = plain(path);
    let mut parts = parts.iter().map(String::as_str);
    parts.next().filter(|p| *p == "camera")?;
    let (kind, which) = (parts.next()?, parts.next().filter(|w| !w.is_empty() && w.len() <= 80)?);
    let span = parts.next().and_then(|f| f.parse().ok()).zip(parts.next().and_then(|t| t.parse().ok()));
    let what = match kind {
        "stream" | "live" => "live",
        "film" | "hls" => "film",
        "photo" => "photo",
        "video" => "video",
        _ => return None, // blurred ones
    };
    Some((what, which.into(), span.filter(|_| what == "film")))
}

/// The parts of the address as Caddy understands it: `/x/..//%63amera/live/gate` is the live
/// picture too, and nobody shall look at it without a line here.
fn plain(path: &str) -> Vec<String> {
    let b = path.split('?').next().unwrap_or_default().as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let code = b.get(i + 1..i + 3).filter(|_| b[i] == b'%').and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    let mut parts: Vec<String> = vec![];
    for p in String::from_utf8_lossy(&out).split('/') {
        match p {
            "" | "." => {}
            ".." => drop(parts.pop()),
            p => parts.push(p.into()),
        }
    }
    parts
}

#[derive(Default)]
struct Inside {
    /// When somebody last began to look at something
    recent: HashMap<String, f64>,
    lines: usize,
    tidied: f64,
}

pub struct Views {
    file: PathBuf,
    inside: Mutex<Inside>,
}

impl Views {
    pub fn open(dir: &std::path::Path) -> Self {
        Self { file: dir.join("views.jsonl"), inside: Mutex::default() }
    }

    fn lock(&self) -> MutexGuard<'_, Inside> {
        self.inside.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn read(&self) -> Vec<View> {
        let text = fs::read_to_string(&self.file).unwrap_or_default();
        // A power cut can leave half a line.
        text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    /// Called for every request of somebody who is signed in.
    pub fn saw(&self, person: &str, port: &str, path: &str) -> Result<(), String> {
        let Some((what, which, span)) = look(port, path) else { return Ok(()) };
        self.add(View { at: now(), person: person.into(), what: what.into(), which, span })
    }

    fn add(&self, v: View) -> Result<(), String> {
        let key = format!("{} {} {} {:?}", v.person, v.what, v.which, v.span);
        let mut i = self.lock();
        if i.recent.get(&key).is_some_and(|t| v.at - t < SAME_LOOK_S) {
            return Ok(());
        }
        if v.at - i.tidied > 86400.0 || i.lines > MOST + MOST / 10 {
            let mut all = self.read();
            all.retain(|old| v.at - old.at < KEEP_DAYS * 86400.0);
            all.drain(..all.len().saturating_sub(MOST));
            let text: String = all.iter().map(|v| serde_json::to_string(v).expect("plain data") + "\n").collect();
            crate::auth::save(&self.file, &text)?;
            (i.lines, i.tidied) = (all.len(), v.at);
        }
        i.recent.retain(|_, t| v.at - *t < SAME_LOOK_S);
        let line = serde_json::to_string(&v).expect("plain data") + "\n";
        let mut file = fs::OpenOptions::new().create(true).append(true).open(&self.file).map_err(|e| e.to_string())?;
        file.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
        i.recent.insert(key, v.at);
        i.lines += 1;
        Ok(())
    }

    /// Newest first
    pub fn last(&self, most: usize) -> Vec<View> {
        let _one = self.lock();
        let mut all = self.read();
        all.reverse();
        all.truncate(most);
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(at: f64, person: &str) -> View {
        View { at, person: person.into(), what: "live".into(), which: "gate".into(), span: None }
    }

    #[test]
    fn only_clear_pictures_and_video_count() {
        let what = |path: &str| look("8443", path);
        assert_eq!(what("/camera/stream/gate"), Some(("live", "gate".into(), None)));
        assert_eq!(what("/camera/live/gate?t=1"), Some(("live", "gate".into(), None)));
        assert_eq!(what("/camera/hls/gate/1798000000/1798000060/a.m4s"), Some(("film", "gate".into(), Some((1_798_000_000, 1_798_000_060)))));
        assert_eq!(what("/camera/photo/1798000000.5-ab"), Some(("photo", "1798000000.5-ab".into(), None)));
        for path in ["/camera/%6cive/gate", "//camera//live/gate", "/x/../camera/./live/gate"] {
            assert_eq!(what(path), Some(("live", "gate".into(), None)), "{path}");
        }
        for path in ["/camera/blurred/1798000000.5-ab", "/", "/api/waiting", "/camera/", "/camera/photo/", "/settings/api/state"] {
            assert_eq!(what(path), None, "{path}");
        }
        assert_eq!(look("8444", "/api/x").map(|l| l.0), Some("recorder"));
    }

    #[test]
    fn a_look_is_written_once_and_stays_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let v = Views::open(dir.path());
        for (at, person) in [(1000.0, "asha"), (1200.0, "asha"), (1300.0, "ravi"), (1700.0, "asha")] {
            v.add(view(at, person)).unwrap();
        }
        let found: Vec<_> = Views::open(dir.path()).last(10).into_iter().map(|v| (v.at, v.person)).collect();
        assert_eq!(found, [(1700.0, "asha".into()), (1300.0, "ravi".into()), (1000.0, "asha".into())]);
    }

    #[test]
    fn old_looks_and_half_lines_go() {
        let dir = tempfile::tempdir().unwrap();
        let now = 400.0 * 86400.0;
        let line = |v: &View| serde_json::to_string(v).unwrap();
        fs::write(dir.path().join("views.jsonl"), format!("{}\n{}\n{{\"at\": 12", line(&view(86400.0, "old")), line(&view(now - 86400.0, "new")))).unwrap();
        let v = Views::open(dir.path());
        v.add(view(now, "asha")).unwrap();
        assert_eq!(v.last(10).into_iter().map(|v| v.person).collect::<Vec<_>>(), ["asha", "new"]);
    }

    #[test]
    fn a_disk_that_cannot_be_written_is_said() {
        assert!(Views::open(std::path::Path::new("/nowhere/at/all")).add(view(1.0, "asha")).is_err());
    }
}
