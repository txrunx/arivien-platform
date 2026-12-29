//! Messages for the Arivien app, over Web Push. The services of Google, Apple, Mozilla and
//! Microsoft carry them to the phone, and each message is encrypted for one phone (RFC 8291):
//! they see that something came, and not what it says.

use crate::Message;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use event_store::app::{allowed, App, Device};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_128_GCM};
use ring::agreement::{agree_ephemeral, EphemeralPrivateKey, UnparsedPublicKey, ECDH_P256};
use ring::hkdf::{KeyType, Salt, HKDF_SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{EcdsaKeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use serde_json::json;
use std::time::Duration;

/// Every message has this size, so that its length says nothing. The services take up to 4096.
const SIZE: usize = 2048;
const LASTS_S: u32 = 86_400;

#[derive(Debug, PartialEq)]
pub enum Sent {
    Yes,
    /// The app was removed from this phone, or it does not want messages any more.
    Gone,
    No(String),
}

struct Length(usize);

impl KeyType for Length {
    fn len(&self) -> usize {
        self.0
    }
}

fn expand<const N: usize>(salt: &[u8], secret: &[u8], info: &[&[u8]]) -> Result<[u8; N], &'static str> {
    let mut out = [0; N];
    Salt::new(HKDF_SHA256, salt).extract(secret).expand(info, Length(N)).and_then(|k| k.fill(&mut out)).map_err(|_| "no key")?;
    Ok(out)
}

/// Key and nonce of RFC 8291, 3.4, from what both sides know.
fn keys(shared: &[u8], auth: &[u8], phone: &[u8], ours: &[u8], salt: &[u8]) -> Result<([u8; 16], [u8; 12]), &'static str> {
    let secret: [u8; 32] = expand(auth, shared, &[b"WebPush: info\0", phone, ours])?;
    Ok((expand(salt, &secret, &[b"Content-Encoding: aes128gcm\0"])?, expand(salt, &secret, &[b"Content-Encoding: nonce\0"])?))
}

/// One message for one phone, with new keys each time.
pub fn encrypt(d: &Device, text: &[u8]) -> Result<Vec<u8>, &'static str> {
    let read = |s: &str| URL_SAFE_NO_PAD.decode(s).map_err(|_| "the keys of this phone are not readable");
    let (phone, auth) = (read(&d.p256dh)?, read(&d.auth)?);
    if text.len() >= SIZE {
        return Err("the message is too long");
    }
    let random = SystemRandom::new();
    let mut salt = [0; 16];
    random.fill(&mut salt).map_err(|_| "no random numbers")?;
    let mine = EphemeralPrivateKey::generate(&ECDH_P256, &random).map_err(|_| "no random numbers")?;
    let public = mine.compute_public_key().map_err(|_| "no key")?;
    let (key, nonce) = agree_ephemeral(mine, &UnparsedPublicKey::new(&ECDH_P256, &phone), |shared| keys(shared, &auth, &phone, public.as_ref(), &salt))
        .map_err(|_| "the keys of this phone are not right")??;
    // The text, the mark of the last piece, and zeros up to the fixed size
    let mut body = text.to_vec();
    body.push(2);
    body.resize(SIZE, 0);
    let key = LessSafeKey::new(UnboundKey::new(&AES_128_GCM, &key).map_err(|_| "no key")?);
    key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut body).map_err(|_| "not encrypted")?;
    let mut out = salt.to_vec();
    out.extend(4096u32.to_be_bytes());
    out.push(public.as_ref().len() as u8);
    out.extend(public.as_ref());
    out.extend(body);
    Ok(out)
}

/// Says to the push service that this site may write to its own phones (RFC 8292).
pub fn permit(app: &App, endpoint: &str, contact: &str, now: f64) -> Result<String, &'static str> {
    let random = SystemRandom::new();
    let pair = base64::engine::general_purpose::STANDARD.decode(&app.key).map_err(|_| "the key of the app is not readable")?;
    let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &pair, &random).map_err(|_| "the key of the app is not right")?;
    let host = endpoint.split('/').take(3).collect::<Vec<_>>().join("/");
    let claims = json!({"aud": host, "exp": now as u64 + 12 * 3600, "sub": contact});
    let text = [json!({"typ": "JWT", "alg": "ES256"}), claims].map(|v| URL_SAFE_NO_PAD.encode(v.to_string())).join(".");
    let signature = pair.sign(&random, text.as_bytes()).map_err(|_| "not signed")?;
    Ok(format!("vapid t={text}.{}, k={}", URL_SAFE_NO_PAD.encode(signature.as_ref()), app.public))
}

/// `to`: the place in Arivien that opens. `also`: a pretend push service, only for tests.
pub fn send(app: &App, d: &Device, m: &Message, to: &str, contact: &str, also: &str, now: f64) -> Sent {
    if !allowed(&d.endpoint, also) {
        return Sent::No("This is not a push service that Arivien knows.".into());
    }
    let text = json!({"title": m.title, "text": m.text, "urgent": m.urgent, "to": to}).to_string();
    let (body, permit) = match encrypt(d, text.as_bytes()).and_then(|b| Ok((b, permit(app, &d.endpoint, contact, now)?))) {
        Ok(x) => x,
        Err(e) => return Sent::No(format!("Not sent to the app: {e}.")),
    };
    // Never follow the service to another address: only the known ones are asked.
    let web = ureq::AgentBuilder::new().redirects(0).timeout(Duration::from_secs(10)).build();
    let mut wrong = String::new();
    for pause in [0, 1, 3] {
        std::thread::sleep(Duration::from_secs(pause));
        let request = web.post(&d.endpoint).set("Authorization", &permit).set("Content-Encoding", "aes128gcm").set("Content-Type", "application/octet-stream");
        let request = request.set("TTL", &LASTS_S.to_string()).set("Urgency", if m.urgent { "high" } else { "normal" });
        wrong = match request.send_bytes(&body) {
            Ok(r) if r.status() < 300 => return Sent::Yes,
            Ok(r) => format!("The push service answered {}.", r.status()),
            Err(ureq::Error::Status(404 | 410, _)) => return Sent::Gone,
            Err(ureq::Error::Status(code, _)) if code != 429 && code < 500 => return Sent::No(format!("The push service refuses the message ({code}).")),
            Err(ureq::Error::Status(code, _)) => format!("The push service answered {code}."),
            Err(ureq::Error::Transport(_)) => "The push service does not answer. Does this computer reach the internet?".into(),
        };
    }
    Sent::No(wrong)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{KeyPair, UnparsedPublicKey as Verify, ECDSA_P256_SHA256_FIXED};
    use std::io::{Read, Write};

    fn b(s: &str) -> Vec<u8> {
        URL_SAFE_NO_PAD.decode(s).unwrap()
    }

    fn device(phone: &[u8], endpoint: &str) -> Device {
        Device { id: "d1".into(), endpoint: endpoint.into(), p256dh: URL_SAFE_NO_PAD.encode(phone), auth: URL_SAFE_NO_PAD.encode([7; 16]), ..Device::default() }
    }

    fn app() -> App {
        App::new().unwrap()
    }

    fn message() -> Message {
        Message { title: "Person in a closed area".into(), text: "Please decide in Arivien.".into(), urgent: true }
    }

    /// The numbers of RFC 8291, appendix A.
    #[test]
    fn keys_are_the_ones_of_the_standard() {
        let shared = b("kyrL1jIIOHEzg3sM2ZWRHDRB62YACZhhSlknJ672kSs");
        let phone = b("BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4");
        let ours = b("BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8");
        let (key, nonce) = keys(&shared, &b("BTBZMqHH6r4Tts7J_aSIgg"), &phone, &ours, &b("DGv6ra1nlYgDCS1FRnbzlw")).unwrap();
        assert_eq!((key.to_vec(), nonce.to_vec()), (b("oIhVW04MRdy2XN9CiKLxTg"), b("4h_95klXJ5E_qnoN")));
    }

    #[test]
    fn only_the_phone_can_read_it_and_the_size_says_nothing() {
        let random = SystemRandom::new();
        let open = |text: &[u8]| {
            let own = EphemeralPrivateKey::generate(&ECDH_P256, &random).unwrap();
            let public = own.compute_public_key().unwrap();
            let sealed = encrypt(&device(public.as_ref(), ""), text).unwrap();
            assert!(!sealed.windows(6).any(|w| w == b"person"));
            let (salt, ours, body) = (&sealed[..16], &sealed[21..86], &sealed[86..]);
            let (key, nonce) =
                agree_ephemeral(own, &UnparsedPublicKey::new(&ECDH_P256, ours), |s| keys(s, &[7; 16], public.as_ref(), ours, salt).unwrap()).unwrap();
            let mut body = body.to_vec();
            let key = LessSafeKey::new(UnboundKey::new(&AES_128_GCM, &key).unwrap());
            let clear = key.open_in_place(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut body).unwrap().to_vec();
            let end = clear.iter().rposition(|b| *b != 0).unwrap();
            assert_eq!(clear[end], 2);
            (clear[..end].to_vec(), sealed.len())
        };
        let (short, long) = (open(b"a person"), open(&b"person ".repeat(200)));
        assert_eq!((short.0.as_slice(), short.1), (&b"a person"[..], long.1));
    }

    #[test]
    fn wrong_keys_and_endless_messages_are_refused() {
        for phone in [&b""[..], &[4; 65], &[1; 64]] {
            assert!(encrypt(&device(phone, ""), b"x").is_err());
        }
        assert!(encrypt(&Device { p256dh: "not base64 !".into(), ..Device::default() }, b"x").is_err());
        assert!(encrypt(&device(&[4; 65], ""), &[b'x'; SIZE]).is_err());
    }

    #[test]
    fn the_permit_is_signed_for_one_service_and_ends() {
        let app = app();
        let p = permit(&app, "https://fcm.googleapis.com/fcm/send/abc", "https://example.com", 1000.0).unwrap();
        let (text, key) = p.strip_prefix("vapid t=").unwrap().split_once(", k=").unwrap();
        let (signed, signature) = text.rsplit_once('.').unwrap();
        assert_eq!(key, app.public);
        Verify::new(&ECDSA_P256_SHA256_FIXED, b(key)).verify(signed.as_bytes(), &b(signature)).unwrap();
        let claims: serde_json::Value = serde_json::from_slice(&b(signed.split_once('.').unwrap().1)).unwrap();
        assert_eq!(claims, json!({"aud": "https://fcm.googleapis.com", "exp": 1000 + 12 * 3600, "sub": "https://example.com"}));
        let pair = base64::engine::general_purpose::STANDARD.decode(&app.key).unwrap();
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &pair, &SystemRandom::new()).unwrap();
        assert_eq!(URL_SAFE_NO_PAD.encode(pair.public_key().as_ref()), app.public);
    }

    /// A pretend push service that gives these answers, one after the other.
    fn service(answers: &'static [&'static str]) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", listener.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            let mut heads = vec![];
            for answer in answers {
                let (mut s, _) = listener.accept().unwrap();
                let mut got = vec![];
                loop {
                    let mut b = [0; 4096];
                    let n = s.read(&mut b).unwrap();
                    got.extend(&b[..n]);
                    let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                    if n == 0 || got.len() >= end + 4 + SIZE + 16 + 86 {
                        heads.push(String::from_utf8_lossy(&got[..end]).to_string());
                        break;
                    }
                }
                write!(s, "HTTP/1.1 {answer}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            }
            heads
        });
        (address, thread)
    }

    fn try_with(answers: &'static [&'static str]) -> (Sent, Vec<String>) {
        let own = EphemeralPrivateKey::generate(&ECDH_P256, &SystemRandom::new()).unwrap();
        let (address, got) = service(answers);
        let d = device(own.compute_public_key().unwrap().as_ref(), &format!("{address}push/1"));
        (send(&app(), &d, &message(), "#/alerts", "https://example.com", &address, 1000.0), got.join().unwrap())
    }

    #[test]
    fn the_service_gets_what_the_standard_asks_for() {
        let (sent, heads) = try_with(&["201 Created"]);
        assert_eq!(sent, Sent::Yes);
        for part in ["POST /push/1 ", "Content-Encoding: aes128gcm", "TTL: 86400", "Urgency: high", "Authorization: vapid t="] {
            assert!(heads[0].contains(part), "{part}: {}", heads[0]);
        }
    }

    #[test]
    fn a_removed_app_is_told_apart_from_a_service_in_trouble() {
        assert_eq!(try_with(&["410 Gone"]).0, Sent::Gone);
        assert_eq!(try_with(&["404 Not Found"]).0, Sent::Gone);
        assert_eq!(try_with(&["503 Busy", "201 Created"]).0, Sent::Yes);
        assert!(matches!(try_with(&["403 Forbidden"]).0, Sent::No(e) if e.contains("403")));
    }

    #[test]
    fn a_service_cannot_lead_somewhere_else() {
        let (sent, heads) = try_with(&["307 Temporary Redirect\r\nLocation: http://127.0.0.1:1/", "302 Found\r\nLocation: http://127.0.0.1:1/", "201 Created"]);
        assert_eq!((sent, heads.len()), (Sent::Yes, 3));
    }

    #[test]
    fn an_unknown_address_is_never_asked() {
        let d = device(&[4; 65], "https://10.0.0.1/admin");
        assert!(matches!(send(&app(), &d, &message(), "", "", "", 0.0), Sent::No(e) if e.contains("not a push service")));
    }
}
