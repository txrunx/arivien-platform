//! The Arivien app on phones and computers: which devices get messages, and the key of the
//! site for them. arivien-settings writes the file, arivien-notifier reads it.

use base64::{engine::general_purpose::STANDARD, engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub id: String,
    /// The login that switched it on
    pub person: String,
    pub name: String,
    pub added: f64,
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    /// Secret: PKCS 8. With it somebody could write to the phones of this site.
    pub key: String,
    /// The other half, for the browsers
    pub public: String,
    #[serde(default)]
    pub devices: Vec<Device>,
}

impl App {
    pub fn new() -> Result<Self, String> {
        let random = SystemRandom::new();
        let made = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &random).map_err(|_| "no key for the app")?;
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, made.as_ref(), &random).map_err(|_| "no key for the app")?;
        Ok(Self { key: STANDARD.encode(made.as_ref()), public: URL_SAFE_NO_PAD.encode(pair.public_key().as_ref()), devices: vec![] })
    }
}

/// The push services of the browsers. Everything else is refused: the address comes from a
/// browser, and the notifier could reach machines that the person cannot.
const SERVICES: [&str; 3] = ["fcm.googleapis.com", "updates.push.services.mozilla.com", "web.push.apple.com"];
const FAMILIES: [&str; 3] = [".push.services.mozilla.com", ".push.apple.com", ".notify.windows.com"];

/// `also`: the start of an address that counts too. Only for tests.
pub fn allowed(endpoint: &str, also: &str) -> bool {
    if endpoint.len() > 1000 || !endpoint.bytes().all(|b| b.is_ascii_graphic()) || endpoint.contains('\\') {
        return false;
    }
    if also.ends_with('/') && endpoint.starts_with(also) {
        return true;
    }
    let Some((host, _)) = endpoint.strip_prefix("https://").and_then(|r| r.split_once('/')) else { return false };
    SERVICES.contains(&host)
        || FAMILIES.iter().any(|f| host.strip_suffix(f).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_push_services_of_browsers_are_asked() {
        for good in [
            "https://fcm.googleapis.com/fcm/send/abc:APA91b",
            "https://updates.push.services.mozilla.com/wpush/v2/gAAA",
            "https://web.push.apple.com/QGuQ",
            "https://wns2-by3p.notify.windows.com/w/?token=BQ",
        ] {
            assert!(allowed(good, ""), "{good}");
        }
        for bad in [
            "",
            "http://fcm.googleapis.com/x",
            "https://fcm.googleapis.com",
            "https://fcm.googleapis.com.evil.example/x",
            "https://fcm.googleapis.com@10.0.0.1/x",
            "https://fcm.googleapis.com:8443/x",
            "https://10.0.0.1/x#.push.apple.com/",
            "https://evil.example?.push.apple.com/x",
            "https://user:pw@x.push.apple.com/x",
            "https://.push.apple.com/x",
            "https://evilpush.apple.com/x",
            "https://opa:8181/v1/data/",
            "https://127.0.0.1\\.push.apple.com/x",
            "https://fcm.googleapis.com/x\r\nHost: opa",
            "file:///etc/passwd",
        ] {
            assert!(!allowed(bad, ""), "{bad}");
        }
        assert!(!allowed(&format!("https://web.push.apple.com/{}", "a".repeat(1000)), ""));
    }

    #[test]
    fn the_pretend_service_counts_only_when_it_is_named() {
        assert!(allowed("http://push-stub:8080/1", "http://push-stub:8080/"));
        assert!(!allowed("http://push-stub:8080/1", ""));
        assert!(!allowed("http://push-stub:80801/1", "http://push-stub:8080"));
    }

    #[test]
    fn every_site_has_a_key_of_its_own() {
        let (a, b) = (App::new().unwrap(), App::new().unwrap());
        assert!(a.key != b.key && a.public != b.public && URL_SAFE_NO_PAD.decode(&a.public).unwrap().len() == 65);
    }
}
