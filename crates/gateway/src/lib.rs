//! The way to a cloud. Only what the cloud gate lets through leaves, only over TLS, only to
//! a server with a certificate of the agreed authority, and only with a certificate of this
//! site. The public list of authorities is not used, so no other server is ever trusted.

use event_store::cloud_gate;
use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
use rustls::{ClientConfig, RootCertStore};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// rustls prefers aws-lc for keys that a quantum computer cannot break. ring is what the
/// other libraries here use already, and it needs no C compiler for the image.
#[allow(deprecated)]
fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

pub struct Cloud {
    url: String,
    agent: ureq::Agent,
}

#[derive(Debug, PartialEq)]
pub enum Sent {
    /// With the SHA-256 of exactly what left, for the audit.
    Yes(String),
    /// The gate refused it. It is not tried again.
    Dropped(String),
    /// The cloud does not take it now. Try again later.
    Later(String),
}

impl Cloud {
    pub fn new(url: &str, authority: impl AsRef<Path>, certificate: impl AsRef<Path>, key: impl AsRef<Path>) -> Result<Self, String> {
        if !url.starts_with("https://") {
            return Err("CLOUD_URL must begin with https://".into());
        }
        let certificates = |file: &Path| -> Result<Vec<CertificateDer<'static>>, String> {
            let all = CertificateDer::pem_file_iter(file).and_then(|all| all.collect::<Result<Vec<_>, _>>()).map_err(|e| format!("{}: {e}", file.display()))?;
            if all.is_empty() {
                Err(format!("{}: no certificate", file.display()))
            } else {
                Ok(all)
            }
        };
        let mut roots = RootCertStore::empty();
        for c in certificates(authority.as_ref())? {
            roots.add(c).map_err(|e| e.to_string())?;
        }
        let key = PrivateKeyDer::from_pem_file(key.as_ref()).map_err(|e| format!("{}: {e}", key.as_ref().display()))?;
        let tls = ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_root_certificates(roots)
            .with_client_auth_cert(certificates(certificate.as_ref())?, key)
            .map_err(|e| e.to_string())?;
        // A redirect could lead somewhere else.
        let agent = ureq::AgentBuilder::new().tls_config(Arc::new(tls)).https_only(true).redirects(0).timeout(Duration::from_secs(10)).build();
        Ok(Self { url: url.into(), agent })
    }

    pub fn send(&self, alert: &Value) -> Sent {
        let safe = match cloud_gate::classify(alert) {
            Ok(safe) => safe,
            Err(why) => return Sent::Dropped(why),
        };
        let request = self.agent.post(&self.url).set("Content-Type", "application/json");
        // The same alert may arrive twice after a broken connection. The cloud can tell.
        let request = request.set("Idempotency-Key", safe["alert_id"].as_str().unwrap_or_default());
        let body = safe.to_string();
        match request.send_string(&body) {
            Ok(r) if (200..300).contains(&r.status()) => Sent::Yes(fingerprint(&body)),
            Ok(r) => Sent::Later(format!("the cloud answered {}", r.status())),
            Err(ureq::Error::Status(code, _)) => Sent::Later(format!("the cloud answered {code}")),
            Err(ureq::Error::Transport(t)) => Sent::Later(t.kind().to_string()),
        }
    }
}

pub fn fingerprint(body: &str) -> String {
    Sha256::digest(body.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::server::WebPkiClientVerifier;
    use serde_json::json;
    use std::io::{Read, Write};
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::mpsc::{channel, Receiver};

    /// Certificates for one test: an authority, a server and a site. Made by openssl, so no
    /// key is in this repository.
    struct Pki(tempfile::TempDir);

    impl Pki {
        fn new() -> Self {
            let pki = Self(tempfile::tempdir().unwrap());
            for (name, extra) in [("ca", ""), ("other-ca", ""), ("server", "ca"), ("site", "ca"), ("stranger", "other-ca")] {
                let (key, crt) = (pki.file(&format!("{name}.key")), pki.file(&format!("{name}.crt")));
                let mut c = Command::new("openssl");
                c.args(["req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-days", "2", "-subj"])
                    .arg(format!("/CN={name}"));
                c.arg("-keyout").arg(key).arg("-out").arg(crt);
                if !extra.is_empty() {
                    c.arg("-CA").arg(pki.file(&format!("{extra}.crt"))).arg("-CAkey").arg(pki.file(&format!("{extra}.key")));
                    c.args(["-addext", "subjectAltName=DNS:localhost", "-addext", "basicConstraints=critical,CA:FALSE"]);
                }
                assert!(c.output().expect("openssl is installed").status.success(), "{name}");
            }
            pki
        }

        fn file(&self, name: &str) -> PathBuf {
            self.0.path().join(name)
        }

        fn cloud(&self, url: &str, authority: &str, site: &str) -> Cloud {
            Cloud::new(url, self.file(&format!("{authority}.crt")), self.file(&format!("{site}.crt")), self.file(&format!("{site}.key"))).unwrap()
        }

        /// A cloud that asks for a certificate, takes one request and gives this answer.
        fn server(&self, status: &'static str) -> (String, Receiver<String>) {
            let certs = |name: &str| CertificateDer::pem_file_iter(self.file(name)).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
            let provider = provider();
            let mut roots = RootCertStore::empty();
            roots.add(certs("ca.crt").remove(0)).unwrap();
            let clients = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider.clone()).build().unwrap();
            let config = rustls::ServerConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_client_cert_verifier(clients)
                .with_single_cert(certs("server.crt"), PrivateKeyDer::from_pem_file(self.file("server.key")).unwrap())
                .unwrap();
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("https://localhost:{}/alerts", listener.local_addr().unwrap().port());
            let (tx, seen) = channel();
            std::thread::spawn(move || {
                let (tcp, _) = listener.accept().unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut tls = rustls::StreamOwned::new(rustls::ServerConnection::new(Arc::new(config)).unwrap(), tcp);
                let (mut got, mut part) = (String::new(), [0; 4096]);
                while !got.ends_with('}') {
                    match tls.read(&mut part) {
                        Ok(n) if n > 0 => got += &String::from_utf8_lossy(&part[..n]),
                        _ => break,
                    }
                }
                let _ = tls.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
                let _ = tls.flush();
                let _ = tx.send(got);
            });
            (url, seen)
        }
    }

    fn alert() -> Value {
        json!({"alert_id": "1.0-a:loitering", "event_type": "loitering", "camera": "ward 3", "summary": "Person in ward 3"})
    }

    #[test]
    fn only_the_classified_part_arrives() {
        let pki = Pki::new();
        let (url, seen) = pki.server("200 OK");
        let sent = pki.cloud(&url, "ca", "site").send(&alert());
        let got = seen.recv().unwrap();
        assert_eq!(sent, Sent::Yes(fingerprint(got.split_once("\r\n\r\n").unwrap().1)));
        assert!(got.contains("Idempotency-Key: 1.0-a:loitering") && got.contains("loitering") && !got.contains("ward 3"), "{got}");
    }

    #[test]
    fn a_site_without_the_right_certificate_is_refused() {
        let pki = Pki::new();
        let (url, seen) = pki.server("200 OK");
        assert!(matches!(pki.cloud(&url, "ca", "stranger").send(&alert()), Sent::Later(_)));
        assert_eq!(seen.recv().unwrap(), "");
    }

    #[test]
    fn a_cloud_of_another_authority_gets_nothing() {
        let pki = Pki::new();
        let (url, seen) = pki.server("200 OK");
        assert!(matches!(pki.cloud(&url, "other-ca", "site").send(&alert()), Sent::Later(_)));
        assert_eq!(seen.recv().unwrap(), "");
    }

    #[test]
    fn a_busy_cloud_and_a_redirect_mean_later() {
        for status in ["503 Busy", "302 Found"] {
            let pki = Pki::new();
            let (url, _seen) = pki.server(status);
            assert!(matches!(pki.cloud(&url, "ca", "site").send(&alert()), Sent::Later(_)), "{status}");
        }
    }

    #[test]
    fn private_data_is_dropped_without_a_connection() {
        let pki = Pki::new();
        let cloud = pki.cloud("https://localhost:9/", "ca", "site");
        assert!(matches!(cloud.send(&json!({"alert_id": "a", "snapshot": "x"})), Sent::Dropped(_)));
    }

    #[test]
    fn a_way_without_encryption_is_refused() {
        assert!(Cloud::new("http://cloud", "a", "b", "c").is_err());
    }
}
