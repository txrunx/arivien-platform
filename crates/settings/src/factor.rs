//! The second factor: a code of six digits from an app on the phone, new every 30 seconds
//! (TOTP, RFC 6238). Every such app knows this kind. Nothing of it needs the internet.

use crate::auth::{fingerprint, random};
use ring::{hmac, rand::SecureRandom, rand::SystemRandom};
use serde::{Deserialize, Serialize};

const STEP_S: f64 = 30.0;
/// For the day when the phone is gone. Each one works once.
const SPARE_CODES: usize = 8;
const LETTERS: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Factor {
    /// Readable, like in every program of this kind: the code is made from it.
    secret: Vec<u8>,
    /// A code that was used once is over, also within its 30 seconds.
    last_step: u64,
    /// Fingerprints
    spare: Vec<String>,
}

pub fn new_secret() -> Vec<u8> {
    let mut b = vec![0u8; 20];
    SystemRandom::new().fill(&mut b).expect("the computer has random numbers");
    b
}

pub fn base32(bytes: &[u8]) -> String {
    let bits: Vec<u8> = bytes.iter().flat_map(|b| (0..8).rev().map(move |i| b >> i & 1)).collect();
    bits.chunks(5).map(|c| LETTERS[(0..5).fold(0, |n, i| n << 1 | usize::from(*c.get(i).unwrap_or(&0)))] as char).collect()
}

/// What an app reads from the QR code.
pub fn link(name: &str, secret: &[u8]) -> String {
    format!("otpauth://totp/Arivien:{name}?secret={}&issuer=Arivien", base32(secret))
}

pub fn code(secret: &[u8], step: u64) -> String {
    let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret), &step.to_be_bytes());
    let b = tag.as_ref();
    let at = usize::from(b[b.len() - 1] & 15);
    let n = u32::from_be_bytes([b[at] & 0x7f, b[at + 1], b[at + 2], b[at + 3]]);
    format!("{:06}", n % 1_000_000)
}

pub fn step(at: f64) -> u64 {
    (at / STEP_S) as u64
}

/// The step that this code belongs to. The clock of a phone may be half a minute off.
fn fits(secret: &[u8], typed: &str, at: f64) -> Option<u64> {
    let now = step(at);
    (now.saturating_sub(1)..=now + 1).find(|s| code(secret, *s) == typed)
}

impl Factor {
    /// Only with a right code: then the app has the secret, and nobody locks themselves out.
    /// The spare codes are shown this one time.
    pub fn begin(secret: &[u8], typed: &str, at: f64) -> Option<(Self, Vec<String>)> {
        let last_step = fits(secret, &tidy(typed), at)?;
        let codes: Vec<String> = (0..SPARE_CODES).map(|_| random(5)).collect();
        let spare = codes.iter().map(|c| fingerprint(c)).collect();
        let shown = codes.iter().map(|c| format!("{}-{}", &c[..5], &c[5..])).collect();
        Some((Self { secret: secret.into(), last_step, spare }, shown))
    }

    /// True once for each code.
    pub fn take(&mut self, typed: &str, at: f64) -> bool {
        let typed = tidy(typed);
        if let Some(step) = fits(&self.secret, &typed, at).filter(|s| *s > self.last_step) {
            self.last_step = step;
            return true;
        }
        let print = fingerprint(&typed);
        let before = self.spare.len();
        self.spare.retain(|s| *s != print);
        self.spare.len() < before
    }

    pub fn spare_left(&self) -> usize {
        self.spare.len()
    }
}

fn tidy(typed: &str) -> String {
    typed.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The key of the examples in RFC 6238
    const RFC: &[u8] = b"12345678901234567890";

    #[test]
    fn the_codes_are_those_of_the_standard() {
        for (at, wanted) in [(59.0, "287082"), (1_111_111_109.0, "081804"), (1_234_567_890.0, "005924"), (2_000_000_000.0, "279037")] {
            assert_eq!(code(RFC, step(at)), wanted, "{at}");
        }
        assert_eq!(base32(RFC), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
    }

    #[test]
    fn a_code_works_once_and_not_for_long() {
        let at = 1_000_000_000.0;
        let now = |t: f64| code(RFC, step(t));
        assert!(Factor::begin(RFC, "000000", at).is_none());
        let (mut f, _) = Factor::begin(RFC, &now(at), at).unwrap();
        assert!(!f.take(&now(at), at), "it was used to switch it on");
        assert!(f.take(&now(at + 60.0), at + 60.0) && !f.take(&now(at + 60.0), at + 61.0));
        assert!(!f.take(&now(at + 120.0), at + 300.0), "too old");
        assert!(f.take(&now(at + 330.0), at + 300.0), "a phone that is 30 seconds fast");
        for odd in ["", " ", "abc", "１２３４５６"] {
            assert!(!f.take(odd, at + 900.0), "{odd}");
        }
    }

    #[test]
    fn a_spare_code_works_once() {
        let at = 1_000_000_000.0;
        let (mut f, codes) = Factor::begin(RFC, &code(RFC, step(at)), at).unwrap();
        assert_eq!((codes.len(), f.spare_left()), (SPARE_CODES, SPARE_CODES));
        assert!(f.take(&codes[3].to_uppercase(), at) && !f.take(&codes[3], at));
        assert_eq!(f.spare_left(), SPARE_CODES - 1);
        assert!(!serde_json::to_string(&f).unwrap().contains(&codes[0].replace('-', "")), "they are not stored readable");
    }
}
