//! Who may come in. One login for the screen, the video recorder and the dashboards.

use crate::factor::{self, Factor};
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
    /// Then the password alone opens nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    factor: Option<Factor>,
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
    /// Shown to somebody as a QR code and not confirmed yet
    offered: HashMap<String, Vec<u8>>,
}

/// What the door says to a name and a password.
#[derive(Debug, PartialEq)]
pub enum Enter {
    /// The cookie and how long it is good
    In(String, u32),
    /// The password is right. The code is missing.
    Code,
    WrongCode,
    No,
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

pub(crate) fn fingerprint(text: &str) -> String {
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
            let user = User { hash: hash(first_password), role: Role::Admin, first_password: true, factor: None };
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

    /// The cookie for this person and how long it is good. Err says how long to wait.
    pub fn enter(&self, from: &str, name: &str, password: &str, code: &str, stay: bool) -> Result<Enter, u32> {
        let Some(p) = self.check(from, name, password)? else { return Ok(Enter::No) };
        if self.has_factor(&p.name) {
            if code.trim().is_empty() {
                return Ok(Enter::Code);
            }
            if !self.right_code(&p.name, code)? {
                return Ok(Enter::WrongCode);
            }
        }
        let (cookie, lasts) = self.session(&p.name, stay);
        Ok(Enter::In(cookie, lasts))
    }

    /// Is it the password of this person? For somebody who is signed in already.
    pub fn knows(&self, from: &str, name: &str, password: &str) -> Result<bool, u32> {
        self.check(from, name, password).map(|p| p.is_some())
    }

    /// Lets somebody in who has shown everything that is needed.
    pub fn session(&self, name: &str, stay: bool) -> (String, u32) {
        let (cookie, lasts) = (random(32), if stay { LONG_S } else { SHORT_S });
        self.lock().sessions.insert(fingerprint(&cookie), Session { name: name.into(), until: now() + lasts });
        self.save_sessions();
        (cookie, lasts as u32)
    }

    pub fn has_factor(&self, name: &str) -> bool {
        self.lock().users.get(name).is_some_and(|u| u.factor.is_some())
    }

    /// Spare codes that are left, for somebody with a second factor.
    pub fn spare_codes(&self, name: &str) -> Option<usize> {
        self.lock().users.get(name)?.factor.as_ref().map(Factor::spare_left)
    }

    /// Whoever comes here knows the password. The tries count for the name, from wherever they
    /// come, because there are only a million codes.
    fn right_code(&self, name: &str, code: &str) -> Result<bool, u32> {
        let who = format!("code {name}");
        let ok = {
            let mut i = self.lock();
            i.wrong.retain(|_, t| t.last().is_some_and(|t| now() - t.0 < TRIES_WITHIN_S));
            if let Some(t) = i.wrong.get(&who).filter(|t| t.len() >= TRIES) {
                return Err((TRIES_WITHIN_S - (now() - t[t.len() - 1].0)).ceil() as u32);
            }
            let ok = i.users.get_mut(name).and_then(|u| u.factor.as_mut()).is_some_and(|f| f.take(code, now()));
            if ok {
                i.wrong.remove(&who);
            } else {
                i.wrong.entry(who).or_default().push((now(), String::new()));
            }
            ok
        };
        // A used code must be over after a restart too. When this cannot be written, nobody comes in.
        Ok(ok && self.save_users().is_ok())
    }

    /// The first step: a secret for the app on the phone. It counts after `factor_on`.
    pub fn offer_factor(&self, name: &str) -> Vec<u8> {
        let secret = factor::new_secret();
        self.lock().offered.insert(name.into(), secret.clone());
        secret
    }

    /// The second step: a right code shows that the app has it. Gives the spare codes. Other
    /// devices of this person must sign in again.
    pub fn factor_on(&self, name: &str, code: &str, keep: &str) -> Result<Vec<String>, String> {
        let codes = {
            let mut i = self.lock();
            let secret = i.offered.get(name).cloned().ok_or("Begin again: the QR code is too old.")?;
            let (f, codes) = Factor::begin(&secret, code, now()).ok_or("This code is not right. Is the clock of the phone set by itself?")?;
            i.users.get_mut(name).ok_or("This person is not there")?.factor = Some(f);
            i.offered.remove(name);
            i.basic.clear();
            let keep = fingerprint(keep);
            i.sessions.retain(|c, s| s.name != name || *c == keep);
            codes
        };
        self.save_sessions();
        self.save_users().map(|()| codes)
    }

    /// Switched off by the person, with a code. Err(None): this code is not right.
    pub fn factor_off_with(&self, name: &str, code: &str) -> Result<(), Option<u32>> {
        if !self.right_code(name, code).map_err(Some)? {
            return Err(None);
        }
        self.factor_off(name).map_err(|_| None)
    }

    /// For somebody whose phone is gone: another administrator, or the computer itself.
    pub fn factor_off(&self, name: &str) -> Result<(), String> {
        self.lock().users.get_mut(name).ok_or("This person is not there")?.factor = None;
        self.save_users()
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
    /// because checking them is slow. A program cannot read a code from a phone, so this way is
    /// closed for everybody with a second factor. Give a program a login of its own.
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
        let found = self.check(from, name, password)?.filter(|p| !self.has_factor(&p.name));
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
                (None, Some(hash)) => User { hash, role: role.unwrap_or(Role::Viewer), first_password: false, factor: None },
                (Some(old), hash) => User {
                    first_password: old.first_password && hash.is_none(),
                    hash: hash.unwrap_or(old.hash),
                    role: role.unwrap_or(old.role),
                    factor: old.factor,
                },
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
            i.offered.remove(name);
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

    /// Without a second factor
    fn sign_in(d: &Door, from: &str, name: &str, password: &str) -> Result<Option<String>, u32> {
        d.enter(from, name, password, "", true).map(|e| if let Enter::In(cookie, _) = e { Some(cookie) } else { None })
    }

    fn basic(text: &str) -> String {
        format!("Basic {}", STANDARD.encode(text))
    }

    #[test]
    fn a_cookie_lasts_over_a_restart_and_ends_with_the_password() {
        let dir = tempfile::tempdir().unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        assert_eq!(sign_in(&door, "a", "admin", "wrong"), Ok(None));
        let cookie = sign_in(&door, "a", "admin", FIRST).unwrap().unwrap();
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
        assert!(sign_in(&door, "a", "Admin", FIRST).unwrap().is_some());
        assert_eq!(sign_in(&door, "a", "Root", FIRST), Ok(None));
    }

    #[test]
    fn five_wrong_passwords_and_the_door_stays_closed_for_this_one() {
        let dir = tempfile::tempdir().unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        for n in 0..TRIES {
            assert_eq!(sign_in(&door, "a", "admin", &format!("wrong {n}")), Ok(None));
        }
        assert!(sign_in(&door, "a", "admin", FIRST).is_err());
        assert!(sign_in(&door, "b", "admin", FIRST).unwrap().is_some());
    }

    #[test]
    fn an_old_password_sent_again_and_again_locks_nobody_out() {
        let dir = tempfile::tempdir().unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        for _ in 0..3 * TRIES {
            assert_eq!(door.by_basic("a", &basic("admin:the-old-one")), Ok(None));
        }
        assert!(sign_in(&door, "a", "admin", FIRST).unwrap().is_some());
        // A password that was wrong becomes the right one
        assert_eq!(sign_in(&door, "a", "admin", "the-next-one"), Ok(None));
        door.set_user("admin", Some("the-next-one"), None).unwrap();
        assert!(sign_in(&door, "a", "admin", "the-next-one").unwrap().is_some());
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
        let cookie = sign_in(&door, "a", "admin", FIRST).unwrap().unwrap();
        // The same file, or an empty one, changes nothing.
        assert_eq!((door.follow_first_password(FIRST), door.follow_first_password("")), (Ok(false), Ok(false)));
        assert!(door.by_cookie(&cookie).is_some());
        // The secrets were made anew, the users stayed.
        let again = Door::open(dir.path(), "a-new-first-password").unwrap();
        assert_eq!(again.follow_first_password("a-new-first-password"), Ok(true));
        assert_eq!(sign_in(&again, "a", "admin", FIRST), Ok(None), "the old one is over");
        assert!(sign_in(&again, "a", "admin", "a-new-first-password").unwrap().is_some());
        assert!(again.by_cookie(&cookie).is_none(), "who came in with the old one must sign in again");
        // A password of one's own is never replaced by the file.
        again.set_user("admin", Some("chosen-by-asha"), None).unwrap();
        let later = Door::open(dir.path(), "a-third-password").unwrap();
        assert_eq!(later.follow_first_password("a-third-password"), Ok(false));
        assert!(sign_in(&later, "a", "admin", "chosen-by-asha").unwrap().is_some());
        assert_eq!(sign_in(&later, "a", "admin", "a-third-password"), Ok(None));
    }

    fn with_factor(door: &Door) -> (Vec<u8>, Vec<String>) {
        let secret = door.offer_factor("admin");
        let spare = door.factor_on("admin", &factor::code(&secret, factor::step(now())), "").unwrap();
        (secret, spare)
    }

    #[test]
    fn with_a_second_factor_the_password_alone_opens_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        let program = basic(&format!("admin:{FIRST}"));
        assert!(door.by_basic("a", &program).unwrap().is_some());
        let (_, spare) = with_factor(&door);
        assert_eq!(door.by_basic("a", &program), Ok(None), "also not for a program that was in before");
        assert_eq!(door.enter("a", "admin", FIRST, "", false), Ok(Enter::Code));
        assert_eq!(door.enter("a", "admin", "wrong", &spare[0], false), Ok(Enter::No), "the code alone neither");
        // After a restart too
        let again = Door::open(dir.path(), FIRST).unwrap();
        assert!(matches!(again.enter("a", "admin", FIRST, &spare[0], false), Ok(Enter::In(..))));
        let later = Door::open(dir.path(), FIRST).unwrap();
        assert_eq!(later.enter("a", "admin", FIRST, &spare[0], false), Ok(Enter::WrongCode), "a used one is over");
    }

    #[test]
    fn a_code_from_the_phone_opens_the_door() {
        let dir = tempfile::tempdir().unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        let (secret, _) = with_factor(&door);
        let next = factor::code(&secret, factor::step(now()) + 1);
        assert!(matches!(door.enter("a", "admin", FIRST, &next, false), Ok(Enter::In(..))));
        assert_eq!(door.enter("a", "admin", FIRST, &next, false), Ok(Enter::WrongCode));
    }

    #[test]
    fn nobody_can_try_out_all_codes() {
        let dir = tempfile::tempdir().unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        let (_, spare) = with_factor(&door);
        for n in 0..TRIES {
            assert_eq!(door.enter(&format!("computer {n}"), "admin", FIRST, "no-code", false), Ok(Enter::WrongCode));
        }
        assert!(door.enter("another", "admin", FIRST, &spare[0], false).is_err(), "it counts for the name, not for the computer");
    }

    #[test]
    fn a_second_factor_begins_only_with_a_right_code() {
        let dir = tempfile::tempdir().unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        assert!(door.factor_on("admin", "123456", "").is_err());
        door.offer_factor("admin");
        assert!(door.factor_on("admin", "no-code", "").is_err() && !door.has_factor("admin"));
    }

    #[test]
    fn switching_it_on_signs_the_other_devices_out() {
        let dir = tempfile::tempdir().unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        let [here, there] = [(); 2].map(|()| sign_in(&door, "a", "admin", FIRST).unwrap().unwrap());
        let secret = door.offer_factor("admin");
        door.factor_on("admin", &factor::code(&secret, factor::step(now())), &here).unwrap();
        assert!(door.by_cookie(&here).is_some() && door.by_cookie(&there).is_none());
    }

    #[test]
    fn a_new_password_does_not_switch_the_second_factor_off() {
        let dir = tempfile::tempdir().unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        let (_, spare) = with_factor(&door);
        door.set_user("admin", Some("another-long-one"), None).unwrap();
        assert_eq!(door.enter("a", "admin", "another-long-one", "", false), Ok(Enter::Code));
        assert_eq!(door.factor_off_with("admin", "no-code"), Err(None));
        assert_eq!(door.factor_off_with("admin", &spare[1]), Ok(()));
        assert!(sign_in(&door, "a", "admin", "another-long-one").unwrap().is_some());
    }

    #[test]
    fn a_file_of_users_from_before_is_read() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("users.json"), format!(r#"{{"asha":{{"hash":"{}","role":"admin"}}}}"#, hash("long-enough"))).unwrap();
        let door = Door::open(dir.path(), FIRST).unwrap();
        assert!(sign_in(&door, "a", "asha", "long-enough").unwrap().is_some());
    }
}
