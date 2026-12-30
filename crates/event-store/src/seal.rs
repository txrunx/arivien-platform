//! Encrypted files for backups: AES-256-GCM in pieces of one megabyte. Each file has a key of
//! its own, made from the key of the site and a random number at its begin. A piece that was
//! changed, moved, or is missing at the end is noticed, and then nothing is written.

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::{digest, rand::SecureRandom, rand::SystemRandom};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

const MARK: &[u8; 8] = b"ARVSEAL1";
const PIECE: usize = 1 << 20;
const TAG: usize = 16;

fn key(site: &str, salt: &[u8]) -> Result<LessSafeKey, String> {
    let site = site.trim();
    if site.len() < 32 {
        return Err("the key of the backups is too short".into());
    }
    let mut c = digest::Context::new(&digest::SHA256);
    c.update(salt);
    c.update(site.as_bytes());
    UnboundKey::new(&AES_256_GCM, c.finish().as_ref()).map(LessSafeKey::new).map_err(|_| "no key".into())
}

fn nonce(n: u64) -> Nonce {
    let mut b = [0u8; 12];
    b[4..].copy_from_slice(&n.to_be_bytes());
    Nonce::assume_unique_for_key(b)
}

fn fill(from: &mut impl Read, most: usize) -> std::io::Result<Vec<u8>> {
    let mut b = Vec::with_capacity(most + TAG);
    from.take(most as u64).read_to_end(&mut b)?;
    Ok(b)
}

/// Runs `work` into a file next to `to`, which gets its name only when everything went well.
fn into(to: &Path, work: impl FnOnce(&mut BufWriter<File>) -> Result<(), String>) -> Result<(), String> {
    let part = to.with_extension("part");
    let done = File::create(&part).map_err(|e| e.to_string()).and_then(|f| {
        let mut out = BufWriter::new(f);
        work(&mut out)?;
        out.into_inner().map_err(|e| e.to_string())?.sync_all().map_err(|e| e.to_string())
    });
    match done {
        Ok(()) => fs::rename(&part, to).map_err(|e| e.to_string()),
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(format!("{}: {e}", to.display()))
        }
    }
}

pub fn seal(site_key: &str, from: &Path, to: &Path) -> Result<(), String> {
    let mut salt = [0u8; 16];
    SystemRandom::new().fill(&mut salt).map_err(|_| "no random numbers")?;
    let key = key(site_key, &salt)?;
    let mut input = BufReader::new(File::open(from).map_err(|e| format!("{}: {e}", from.display()))?);
    into(to, |out| {
        out.write_all(MARK).and_then(|()| out.write_all(&salt)).map_err(|e| e.to_string())?;
        let mut piece = fill(&mut input, PIECE).map_err(|e| e.to_string())?;
        for n in 0.. {
            let next = fill(&mut input, PIECE).map_err(|e| e.to_string())?;
            let last = next.is_empty();
            key.seal_in_place_append_tag(nonce(n), Aad::from([u8::from(last)]), &mut piece).map_err(|_| "not encrypted")?;
            out.write_all(&piece).map_err(|e| e.to_string())?;
            if last {
                break;
            }
            piece = next;
        }
        Ok(())
    })
}

pub fn open(site_key: &str, from: &Path, to: &Path) -> Result<(), String> {
    let mut input = BufReader::new(File::open(from).map_err(|e| format!("{}: {e}", from.display()))?);
    let head = fill(&mut input, MARK.len() + 16).map_err(|e| e.to_string())?;
    if head.len() != MARK.len() + 16 || !head.starts_with(MARK) {
        return Err(format!("{}: this is no encrypted backup", from.display()));
    }
    let key = key(site_key, &head[MARK.len()..])?;
    into(to, |out| {
        let mut piece = fill(&mut input, PIECE + TAG).map_err(|e| e.to_string())?;
        for n in 0.. {
            let next = fill(&mut input, PIECE + TAG).map_err(|e| e.to_string())?;
            let last = next.is_empty();
            let plain = key.open_in_place(nonce(n), Aad::from([u8::from(last)]), &mut piece).map_err(|_| "another key, or the file was changed")?;
            out.write_all(plain).map_err(|e| e.to_string())?;
            if last {
                break;
            }
            piece = next;
        }
        Ok(())
    })
}

/// `--seal FROM TO` and `--open FROM TO` of the program that makes the backups. The key is read
/// from BACKUP_KEY_FILE. None: something else was asked for.
pub fn command() -> Option<Result<(), String>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let work = match args.first().map(String::as_str) {
        Some("--seal") => seal,
        Some("--open") => open,
        _ => return None,
    };
    let [_, from, to] = &args[..] else { return Some(Err("use: --seal FROM TO, or --open FROM TO".into())) };
    let file = crate::env("BACKUP_KEY_FILE", "/run/secrets/backup_key");
    let key = fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"));
    Some(key.and_then(|k| work(&k, Path::new(from), Path::new(to))))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn what_was_encrypted_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let f = |n: &str| dir.path().join(n);
        for size in [0, 1, PIECE - 1, PIECE, PIECE + 1, 2 * PIECE] {
            let text: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
            fs::write(f("a.db"), &text).unwrap();
            seal(KEY, &f("a.db"), &f("a.db.sealed")).unwrap();
            open(&format!("{KEY}\n"), &f("a.db.sealed"), &f("b.db")).unwrap();
            assert!(fs::read(f("b.db")).unwrap() == text, "{size} bytes");
        }
        let start = fs::read(f("a.db")).unwrap()[..20].to_vec();
        assert!(!fs::read(f("a.db.sealed")).unwrap().windows(20).any(|w| w == start));
    }

    #[test]
    fn a_wrong_key_a_change_or_a_missing_end_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let f = |n: &str| dir.path().join(n);
        fs::write(f("a"), vec![7u8; PIECE + 100]).unwrap();
        seal(KEY, &f("a"), &f("good")).unwrap();
        let good = fs::read(f("good")).unwrap();
        let mut changed = good.clone();
        changed[100] ^= 1;
        let cut = &good[..24 + PIECE + TAG]; // exactly the first piece
        for (what, bytes) in [("changed", &changed[..]), ("cut", cut), ("empty", &[][..]), ("no backup", b"SQLite format 3 and more text here")] {
            fs::write(f("bad"), bytes).unwrap();
            assert!(open(KEY, &f("bad"), &f("out")).is_err() && !f("out").exists() && !f("out.part").exists(), "{what}");
        }
        assert!(open(&KEY.replace('0', "1"), &f("good"), &f("out")).is_err_and(|e| e.contains("another key")) && !f("out").exists());
        assert!(seal("short", &f("a"), &f("out")).is_err());
    }
}
