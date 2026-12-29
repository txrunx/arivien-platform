//! Who may come in. One login for the screen, the video recorder and the dashboards.

use base64::{engine::general_purpose::STANDARD, Engine};
use event_store::now;
use ring::{pbkdf2, rand::SecureRandom, rand::SystemRandom};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Slow on purpose: a stolen file cannot be tried out quickly.
const ROUNDS: u32 = if cfg!(debug_assertions) { 1_000 } else { 600_000 };
const SHORT_S: f64 = 12.0 * 3600.0;
const LONG_S: f64 = 30.0 * 86400.0;
const TRIES: usize = 5;
const TRIES_WITHIN_S: f64 = 300.0;
const REMEMBER_BASIC_S: f64 = 600.0;
pub const SHORTEST_PASSWORD: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Changes settings and answers alerts
    Admin,
    /// Answers alerts
    Guard,
    /// Only looks
    Viewer,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct User {
    hash: String,
    role: Role,
    /// Still the password that the installation made
    #[serde(default)]
    first_password: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Session {
    name: String,
    until: f64,
}

#[derive(Default)]
struct Inside {
    users: BTreeMap<String, User>,
    /// Under the fingerprint of the cookie: who reads the file cannot use it.
    sessions: HashMap<String, Session>,
    wrong: HashMap<String, Vec<(f64, String)>>,
    basic: HashMap<String, Session>,
}

pub struct Door {
    dir: PathBuf,
    inside: Mutex<Inside>,
    /// One password at a time, so that a storm of tries cannot use up the computer.
    slow: Mutex<()>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub name: String,
    pub role: Role,
}

fn fingerprint(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn random(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    SystemRandom::new().fill(&mut b).expect("the computer has random numbers");
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn hash(password: &str) -> String {
    let (salt, mut key) = (random(16), [0u8; 32]);
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, NonZeroU32::new(ROUNDS).expect("not zero"), salt.as_bytes(), password.as_bytes(), &mut key);
    format!("pbkdf2-sha256${ROUNDS}${salt}${}", STANDARD.encode(key))
}

fn right(hash: &str, password: &str) -> bool {
    let parts: Vec<_> = hash.split('$').collect();
    let ["pbkdf2-sha256", rounds, salt, key] = parts[..] else { return false };
    let (Some(rounds), Ok(key)) = (rounds.parse().ok().and_then(NonZeroU32::new), STANDARD.decode(key)) else { return false };
    pbkdf2::verify(pbkdf2::PBKDF2_HMAC_SHA256, rounds, salt.as_bytes(), password.as_bytes(), &key).is_ok()
}

/// Written next to the old file first, so that a power cut leaves the old one.
pub fn save(file: &Path, text: &str) -> Result<(), String> {
    let part = file.with_extension("part");
    std::fs::write(&part, text).and_then(|()| std::fs::rename(&part, file)).map_err(|e| format!("{}: {e}", file.display()))
}

fn read<T: for<'a> Deserialize<'a> + Default>(file: &Path) -> Result<T, String> {
    match std::fs::read_to_string(file) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(format!("{}: {e}", file.display())),
    }
}

impl Door {
    /// On the first start there is one person: admin, with the password of the installation.
    pub fn open(dir: &Path, first_password: &str) -> Result<Self, String> {
        let users = read(&dir.join("users.json"))?;
        let sessions = read(&dir.join("sessions.json")).unwrap_or_default();
        let door = Self { dir: dir.into(), inside: Mutex::new(Inside { users, sessions, ..Inside::default() }), slow: Mutex::new(()) };
        if door.lock().users.is_empty() {
            let user = User { hash: hash(first_password), role: Role::Admin, first_password: true };
            door.lock().users.insert("admin".into(), user);
            door.save_users()?;
        }
        Ok(door)
    }

    /// The file with the first password was made anew while the users stayed in their volume.
    /// As long as admin never chose a password, the one in the file is the right one. True when
    /// it was taken.
    pub fn follow_first_password(&self, first_password: &str) -> Result<bool, String> {
        let old = self.lock().users.get("admin").filter(|u| u.first_password).map(|u| u.hash.clone());
        if first_password.is_empty() || old.is_none_or(|old| right(&old, first_password)) {
            return Ok(false);
        }
        let new = hash(first_password);
        {
            let mut i = self.lock();
            i.users.entry("admin".into()).and_modify(|u| u.hash = new);
            i.sessions.retain(|_, s| s.name != "admin");
        }
        self.save_sessions();
        self.save_users().map(|()| true)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inside> {
        self.inside.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save_users(&self) -> Result<(), String> {
        let text = serde_json::to_string(&self.lock().users).expect("plain data");
        save(&self.dir.join("users.json"), &text)
    }

    fn save_sessions(&self) {
        let text = {
            let mut i = self.lock();
            i.sessions.retain(|_, s| s.until > now());
            serde_json::to_string(&i.sessions).expect("plain data")
        };
        let _ = save(&self.dir.join("sessions.json"), &text);
    }

    fn person(&self, name: &str) -> Option<Person> {
        self.lock().users.get(name).map(|u| Person { name: name.into(), role: u.role })
    }

    /// Is it the right password? Err says how long to wait.
    fn check(&self, from: &str, name: &str, password: &str) -> Result<Option<Person>, u32> {
        // A phone likes to write Admin.
        let small = name.to_lowercase();
        let name = if !self.lock().users.contains_key(name) && self.lock().users.contains_key(&small) { &small } else { name };
        let who = format!("{from} {name}");
        let _one = self.slow.lock().unwrap_or_else(|e| e.into_inner());
        {
            let mut i = self.lock();
            i.wrong.retain(|_, t| t.last().is_some_and(|t| now() - t.0 < TRIES_WITHIN_S));
            if let Some(t) = i.wrong.get(&who).filter(|t| t.len() >= TRIES) {
                return Err((TRIES_WITHIN_S - (now() - t[t.len() - 1].0)).ceil() as u32);
            }
        }
        // The same wrong password again is a device that nobody told about a new one. It guesses
        // nothing, so it must not lock its owner out.
        let tried = fingerprint(password);
        if self.lock().wrong.get(&who).is_some_and(|t| t.iter().any(|t| t.1 == tried)) {
            return Ok(None);
        }
        // The same work for a name that does not exist, so that the time tells nothing.
        let known = self.lock().users.get(name).map(|u| u.hash.clone());
        let ok = right(known.as_deref().unwrap_or("pbkdf2-sha256$600000$00$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="), password) && known.is_some();
        if ok {
            self.lock().wrong.remove(&who);
            return Ok(self.person(name));
        }
        self.lock().wrong.entry(who).or_default().push((now(), tried));
        Ok(None)
    }

    /// The cookie for this person and how long it is good.
    pub fn sign_in(&self, from: &str, name: &str, password: &str, stay: bool) -> Result<Option<(String, u32)>, u32> {
        let Some(p) = self.check(from, name, password)? else { return Ok(None) };
        let (cookie, lasts) = (random(32), if stay { LONG_S } else { SHORT_S });
        self.lock().sessions.insert(fingerprint(&cookie), Session { name: p.name, until: now() + lasts });
        self.save_sessions();
        Ok(Some((cookie, lasts as u32)))
    }

    pub fn sign_out(&self, cookie: &str) {
        self.lock().sessions.remove(&fingerprint(cookie));
        self.save_sessions();
    }

    pub fn by_cookie(&self, cookie: &str) -> Option<Person> {
        let name = self.lock().sessions.get(&fingerprint(cookie)).filter(|s| s.until > now())?.name.clone();
        self.person(&name)
    }

    /// For programs: the name and password with every request. Remembered for a short time,
    /// because checking them is slow.
    pub fn by_basic(&self, from: &str, header: &str) -> Result<Option<Person>, u32> {
        let Some(text) = header.strip_prefix("Basic ").and_then(|b| STANDARD.decode(b.trim()).ok()).and_then(|b| String::from_utf8(b).ok()) else {
            return Ok(None);
        };
        let Some((name, password)) = text.split_once(':') else { return Ok(None) };
        let key = fingerprint(&text);
        let known = self.lock().basic.get(&key).filter(|s| s.until > now()).map(|s| s.name.clone());
        if let Some(name) = known {
            return Ok(self.person(&name));
        }
        let found = self.check(from, name, password)?;
        if let Some(p) = &found {
            let mut i = self.lock();
            i.basic.retain(|_, s| s.until > now());
            i.basic.insert(key, Session { name: p.name.clone(), until: now() + REMEMBER_BASIC_S });
        }
        Ok(found)
    }

    /// (name, role, still the first password)
    pub fn users(&self) -> Vec<(String, Role, bool)> {
        self.lock().users.iter().map(|(n, u)| (n.clone(), u.role, u.first_password)).collect()
    }

    /// A new person, or another password or role for one that is there.
    pub fn set_user(&self, name: &str, password: Option<&str>, role: Option<Role>) -> Result<(), String> {
        let good = (2..=40).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
        if !good {
            return Err("A login name has 2 to 40 letters: a-z, 0-9, dot, dash".into());
        }
        if password.is_some_and(|p| p.chars().count() < SHORTEST_PASSWORD || p.len() > 200) {
            return Err(format!("A password needs at least {SHORTEST_PASSWORD} letters"));
        }
        let new_hash = password.map(hash);
        {
            let mut i = self.lock();
            let last = i.users.iter().filter(|(n, u)| u.role == Role::Admin && *n != name).count() == 0;
            let there = i.users.get(name).cloned();
            if last && there.as_ref().is_some_and(|u| u.role == Role::Admin) && role.is_some_and(|r| r != Role::Admin) {
                return Err("One person must stay who may change settings".into());
            }
            let user = match (there, new_hash) {
                (None, None) => return Err("A new person needs a password".into()),
                (None, Some(hash)) => User { hash, role: role.unwrap_or(Role::Viewer), first_password: false },
                (Some(old), hash) => {
                    User { first_password: old.first_password && hash.is_none(), hash: hash.unwrap_or(old.hash), role: role.unwrap_or(old.role) }
                }
            };
            i.users.insert(name.into(), user);
            if password.is_some() {
                i.sessions.retain(|_, s| s.name != name);
                // What was wrong before may be the right one now
                i.wrong.retain(|who, _| who.split_once(' ').is_none_or(|(_, n)| n != name));
            }
            i.basic.clear();
        }
        self.save_sessions();
        self.save_users()
    }

    pub fn remove_user(&self, name: &str) -> Result<(), String> {
        {
            let mut i = self.lock();
            let Some(user) = i.users.get(name) else { return Err("This person is not there".into()) };
            if user.role == Role::Admin && i.users.values().filter(|u| u.role == Role::Admin).count() == 1 {
                return Err("One person must stay who may change settings".into());
            }
            i.users.remove(name);
            i.sessions.retain(|_, s| s.name != name);
            i.basic.clear();
        }
        self.save_sessions();
        self.save_users()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &str = "first-password";

    fn basic(text: &str) -> String {
        format!("Basic {}", STANDARD.encode(text))
    }

    #[test]
    fn a_cookie_lasts_over_a_restart_and_ends_with_the_password() {
        let dir = tempfile::tempdir().unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        assert_eq!(door.sign_in("a", "admin", "wrong", false), Ok(None));
        let (cookie, _) = door.sign_in("a", "admin", FIRST, true).unwrap().unwrap();
        let again = Door::open(dir.path(), "another").unwrap();
        assert_eq!(again.by_cookie(&cookie), Some(Person { name: "admin".into(), role: Role::Admin }));
        for file in ["users.json", "sessions.json"] {
            let text = std::fs::read_to_string(dir.path().join(file)).unwrap();
            assert!(!text.contains(&cookie) && !text.contains(FIRST));
        }
        assert!(again.users()[0].2);
        again.set_user("admin", Some("a-better-one"), None).unwrap();
        assert!(again.by_cookie(&cookie).is_none() && !again.users()[0].2);
    }

    #[test]
    fn a_large_letter_in_the_name_does_no_harm() {
        let dir = tempfile::tempdir().unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        assert!(door.sign_in("a", "Admin", FIRST, false).unwrap().is_some());
        assert_eq!(door.sign_in("a", "Root", FIRST, false), Ok(None));
    }

    #[test]
    fn five_wrong_passwords_and_the_door_stays_closed_for_this_one() {
        let dir = tempfile::tempdir().unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        for n in 0..TRIES {
            assert_eq!(door.sign_in("a", "admin", &format!("wrong {n}"), false), Ok(None));
        }
        assert!(door.sign_in("a", "admin", FIRST, false).is_err());
        assert!(door.sign_in("b", "admin", FIRST, false).unwrap().is_some());
    }

    #[test]
    fn an_old_password_sent_again_and_again_locks_nobody_out() {
        let dir = tempfile::tempdir().unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        for _ in 0..3 * TRIES {
            assert_eq!(door.by_basic("a", &basic("admin:the-old-one")), Ok(None));
        }
        assert!(door.sign_in("a", "admin", FIRST, false).unwrap().is_some());
        // A password that was wrong becomes the right one
        assert_eq!(door.sign_in("a", "admin", "the-next-one", false), Ok(None));
        door.set_user("admin", Some("the-next-one"), None).unwrap();
        assert!(door.sign_in("a", "admin", "the-next-one", false).unwrap().is_some());
    }

    #[test]
    fn programs_send_name_and_password() {
        let dir = tempfile::tempdir().unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        door.set_user("asha", Some("long-enough"), Some(Role::Guard)).unwrap();
        for _ in 0..2 {
            assert_eq!(door.by_basic("a", &basic("asha:long-enough")).unwrap().unwrap().role, Role::Guard);
        }
        assert_eq!(door.by_basic("a", &basic("asha:no")), Ok(None));
        door.remove_user("asha").unwrap();
        assert_eq!(door.by_basic("a", &basic("asha:long-enough")), Ok(None));
    }

    #[test]
    fn the_last_admin_cannot_be_locked_out() {
        let dir = tempfile::tempdir().unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        assert!(door.remove_user("admin").is_err());
        assert!(door.set_user("admin", None, Some(Role::Viewer)).is_err());
        assert!(door.set_user("x y", Some("long-enough"), None).is_err());
        assert!(door.set_user("ravi", Some("short"), None).is_err());
    }

    #[test]
    fn a_new_first_password_counts_until_somebody_chose_one() {
        let dir = tempfile::tempdir().unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        let (cookie, _) = door.sign_in("a", "admin", FIRST, true).unwrap().unwrap();
        // The same file, or an empty one, changes nothing.
        assert_eq!((door.follow_first_password(FIRST), door.follow_first_password("")), (Ok(false), Ok(false)));
        assert!(door.by_cookie(&cookie).is_some());
        // The secrets were made anew, the users stayed.
        let again = Door::open(dir.path(), "a-new-first-password").unwrap();
        assert_eq!(again.follow_first_password("a-new-first-password"), Ok(true));
        assert_eq!(again.sign_in("a", "admin", FIRST, false), Ok(None), "the old one is over");
        assert!(again.sign_in("a", "admin", "a-new-first-password", false).unwrap().is_some());
        assert!(again.by_cookie(&cookie).is_none(), "who came in with the old one must sign in again");
        // A password of one's own is never replaced by the file.
        again.set_user("admin", Some("chosen-by-asha"), None).unwrap();
        let later = Door::open(dir.path(), "a-third-password").unwrap();
        assert_eq!(later.follow_first_password("a-third-password"), Ok(false));
        assert!(later.sign_in("a", "admin", "chosen-by-asha", false).unwrap().is_some());
        assert_eq!(later.sign_in("a", "admin", "a-third-password", false), Ok(None));
    }
}
