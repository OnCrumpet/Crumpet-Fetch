//! HTTPS to something at home that made its own certificate, which nobody vouches for:
//! TrueNAS, and Sunshine on this computer. It is held to the certificate it showed the first
//! time, as a computer reached over SSH is held to its key. One with a certificate that is
//! vouched for, as every website's is, may change it, as websites do.

use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::hex;
use crumpet_fetch::told::{Action, Told};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::WebPkiServerVerifier;
use rustls::crypto::{aws_lc_rs, verify_tls12_signature, verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// What is kept of a certificate that is vouched for.
pub const VOUCHED: &str = "vouched for"; // (not shown)

/// The most that is read of one answer.
pub(super) const MOST: usize = 8_000_000;

/// What a certificate (its bytes, as sent) adds up to.
pub fn sum(certificate: &[u8]) -> String {
    hex(&Sha256::digest(certificate))
}

/// The certificate in a `.pem` file, as it is sent.
pub fn from_pem(text: &str) -> Option<Vec<u8>> {
    use rustls::pki_types::pem::PemObject;
    CertificateDer::from_pem_slice(text.as_bytes()).ok().map(|one| one.to_vec())
}

#[derive(Debug)]
struct Held {
    /// The sum it has to have, or [`VOUCHED`]; none the first time.
    before: Option<String>,
    now: Mutex<String>,
    usual: Arc<WebPkiServerVerifier>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Held {
    fn verify_server_cert(
        &self,
        shown: &CertificateDer<'_>,
        between: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        let vouched = self.usual.verify_server_cert(shown, between, name, ocsp, now).is_ok();
        let this = if vouched { VOUCHED.to_string() } else { sum(shown) };
        let fits = vouched || self.before.as_ref().is_none_or(|before| *before == this);
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) = this;
        if fits {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(CertificateError::ApplicationVerificationFailure.into())
        }
    }

    fn verify_tls12_signature(
        &self,
        said: &[u8],
        by: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(said, by, signed, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        said: &[u8],
        by: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(said, by, signed, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// A sealed connection, and what to hold it to the next time.
pub struct Line {
    pub to: StreamOwned<ClientConnection, TcpStream>,
    pub certificate: String,
}

fn no_answer(why: String) -> Error {
    Told::new("That computer doesn't answer.")
        .detail(format!("Is it on, and on the same network as this device? {why}"))
        .action(Action::TryAgain)
        .into()
}

/// Reach `host` at `port`, which has to show the certificate `before` stands for. It has
/// `patience` to answer, each time it is waited for.
pub fn reach(host: &str, port: u16, before: Option<&str>, patience: Duration) -> Result<Line> {
    let broken = |e: rustls::Error| Error::Network(e.to_string());
    let provider = Arc::new(aws_lc_rs::default_provider());
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let usual = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone())
        .build()
        .map_err(|e| Error::Network(e.to_string()))?;
    let before = before.map(str::to_string);
    let held = Arc::new(Held { before, now: Mutex::default(), usual, provider: provider.clone() });
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(broken)?
        .dangerous()
        .with_custom_certificate_verifier(held.clone())
        .with_no_client_auth();
    let name = ServerName::try_from(host.to_string()).map_err(|_| no_answer(host.to_string()))?;
    let mut sealed = ClientConnection::new(Arc::new(config), name).map_err(broken)?;

    let places = (host, port).to_socket_addrs().map_err(|e| no_answer(e.to_string()))?;
    let mut why = String::new();
    let line = places
        .into_iter()
        .find_map(|place| TcpStream::connect_timeout(&place, patience).map_err(|e| why = e.to_string()).ok());
    let mut line = line.ok_or_else(|| no_answer(why))?;
    line.set_read_timeout(Some(patience))?;
    line.set_write_timeout(Some(patience))?;
    let _ = line.set_nodelay(true);
    while sealed.is_handshaking() {
        if let Err(e) = sealed.complete_io(&mut line) {
            let known = held.before.is_some();
            let other = e.get_ref().and_then(|e| e.downcast_ref::<rustls::Error>()).is_some_and(|e| {
                matches!(e, rustls::Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure))
            });
            return Err(if known && other {
                Told::new("Another computer answers at that address.")
                    .detail(
                        "Its key is not the one from when you added it. If it was set up anew, remove it here and add it again.",
                    )
                    .into()
            } else {
                no_answer(e.to_string())
            });
        }
    }
    let certificate = held.now.lock().unwrap_or_else(PoisonError::into_inner).clone();
    Ok(Line { to: StreamOwned::new(sealed, line), certificate })
}

impl Line {
    /// Ask once over it: `POST` with something to tell, `GET` without. The status, and what
    /// was answered. `who` is a name and a password.
    pub fn ask(
        mut self,
        host: &str,
        path: &str,
        who: Option<(&str, &str)>,
        tell: Option<&str>,
    ) -> Result<(u16, String)> {
        let verb = if tell.is_some() { "POST" } else { "GET" }; // (not shown)
        let mut asked = format!("{verb} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nAccept: */*\r\n"); // (not shown)
        if let Some((name, password)) = who {
            let word = super::remote::base64(format!("{name}:{password}").as_bytes()); // (not shown)
            asked += &format!("Authorization: Basic {word}\r\n"); // (not shown)
        }
        if let Some(tell) = tell {
            asked += &format!("Content-Type: application/json\r\nContent-Length: {}\r\n", tell.len());
            // (not shown)
        }
        asked += "\r\n";
        asked += tell.unwrap_or("");
        self.to.write_all(asked.as_bytes())?;
        self.to.flush()?;
        let mut said = Vec::new();
        let mut part = [0u8; 16 * 1024];
        while !whole(&said) {
            if said.len() > MOST {
                return Err(Error::Parse("the answer is too long".into())); // (not shown)
            }
            match self.to.read(&mut part) {
                Ok(0) => break,
                Ok(read) => said.extend_from_slice(&part[..read]),
                // (Hung up on without a goodbye, as many do.)
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(Error::Network(e.to_string())),
            }
        }
        let unread = "no answer that can be read"; // (not shown)
        read_answer(&said).ok_or_else(|| Error::Parse(unread.into()))
    }
}

/// The first lines of an answer, and where what it says begins.
fn head(said: &[u8]) -> Option<(String, usize)> {
    let end = said.windows(4).position(|four| four == b"\r\n\r\n")?;
    Some((String::from_utf8_lossy(&said[..end]).into_owned(), end + 4))
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    let mut lines = head.lines().skip(1).filter_map(|line| line.split_once(':'));
    lines.find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.trim())
}

/// Is all of it here? (Where it does not say how long it is, the end of the connection is
/// the end.)
pub(super) fn whole(said: &[u8]) -> bool {
    let Some((head, from)) = head(said) else { return false };
    let long = header(&head, "content-length").and_then(|long| long.parse::<usize>().ok()); // (not shown)
    long.is_some_and(|long| said.len() - from >= long)
}

pub(super) fn read_answer(said: &[u8]) -> Option<(u16, String)> {
    let (head, from) = head(said)?;
    let status = head.lines().next()?.split_whitespace().nth(1)?.parse().ok()?;
    let body = &said[from..];
    let body = match header(&head, "transfer-encoding") {
        // (not shown)
        Some(way) if way.eq_ignore_ascii_case("chunked") => joined(body), // (not shown)
        _ => body.to_vec(),
    };
    Some((status, String::from_utf8_lossy(&body).into_owned()))
}

/// An answer sent in pieces, each with its length in front.
fn joined(mut body: &[u8]) -> Vec<u8> {
    let mut all = Vec::new();
    while let Some(end) = body.windows(2).position(|two| two == b"\r\n") {
        let long = String::from_utf8_lossy(&body[..end]);
        let long = usize::from_str_radix(long.split(';').next().unwrap_or("").trim(), 16).unwrap_or(0);
        let from = end + 2;
        // (It says how long it is itself, and may say anything.)
        if long == 0 || body.len() - from < long {
            break;
        }
        all.extend_from_slice(&body[from..from + long]);
        body = body.get(from + long + 2..).unwrap_or(&[]);
    }
    all
}

/// Something at home with a certificate of its own, for tests: it answers each connection
/// with what `answers` makes of the request.
#[cfg(test)]
pub(super) mod stand_in {
    use super::*;
    use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    use rustls::{ServerConfig, ServerConnection};

    /// (Made for these tests alone, with `openssl req -x509 -newkey ec`, named as nobody is.)
    pub const CERTIFICATES: [(&str, &str); 2] = [
        (include_str!("testdata/one.pem"), include_str!("testdata/one.key")),
        (include_str!("testdata/two.pem"), include_str!("testdata/two.key")),
    ];

    pub fn open(
        which: usize,
        answers: impl Fn(StreamOwned<ServerConnection, TcpStream>) + Send + Sync + 'static,
    ) -> (u16, std::thread::JoinHandle<()>) {
        use rustls::pki_types::pem::PemObject;
        let (certificate, key) = CERTIFICATES[which];
        let certificate = CertificateDer::from_pem_slice(certificate.as_bytes()).unwrap();
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from_pem_slice(key.as_bytes()).unwrap());
        let config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate], key)
            .unwrap();
        let config = Arc::new(config);
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = door.local_addr().unwrap().port();
        let open = std::thread::spawn(move || {
            for from in door.incoming().flatten() {
                answers(StreamOwned::new(ServerConnection::new(config.clone()).unwrap(), from));
            }
        });
        (port, open)
    }

    /// One request: its first line and what is told, answered with a status and words.
    pub fn web(which: usize, answers: impl Fn(&str, &str, &str) -> (u16, String) + Send + Sync + 'static) -> u16 {
        let (port, _) = open(which, move |mut from| {
            let mut said = Vec::new();
            let mut part = [0u8; 4096];
            loop {
                let all_here =
                    head(&said).is_some_and(|(top, _)| header(&top, "content-length").is_none()) || whole(&said);
                if all_here {
                    break;
                }
                match from.read(&mut part) {
                    Ok(read) if read > 0 => said.extend_from_slice(&part[..read]),
                    // (It would not take our certificate.)
                    _ => return,
                }
            }
            let (top, at) = head(&said).unwrap();
            let line = top.lines().next().unwrap().rsplit_once(' ').unwrap().0.to_string();
            let who = header(&top, "authorization").unwrap_or("").to_string();
            let (code, words) = answers(&line, &who, &String::from_utf8_lossy(&said[at..]));
            let _ = write!(from, "HTTP/1.1 {code} So\r\nContent-Length: {}\r\n\r\n{words}", words.len());
            let _ = from.flush();
        });
        port
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOON: Duration = Duration::from_secs(5);

    #[test]
    fn it_is_held_to_the_certificate_it_showed_first() {
        let answer = |line: &str, _: &str, _: &str| (200, format!("you said {line}"));
        let port = stand_in::web(0, answer);
        let first = reach("localhost", port, None, SOON).unwrap();
        let kept = first.certificate.clone();
        assert_eq!(kept, sum(&from_pem(stand_in::CERTIFICATES[0].0).unwrap()));
        assert_eq!(first.ask("localhost", "/a", None, None).unwrap(), (200, "you said GET /a".into()));
        assert!(reach("localhost", port, Some(&kept), SOON).is_ok());

        // Another one in its place, and one that says it was vouched for and is not.
        let other = stand_in::web(1, answer);
        for before in [kept.as_str(), VOUCHED] {
            let said = reach("localhost", other, Some(before), SOON).err().unwrap();
            assert_eq!(said.told("").summary, "Another computer answers at that address.");
        }
    }

    #[test]
    fn the_name_and_the_password_go_along_and_answers_in_pieces_are_read() {
        let port = stand_in::web(0, |line, who, told| (401, format!("{line}|{who}|{told}")));
        let line = reach("localhost", port, None, SOON).unwrap();
        let said = line.ask("localhost", "/b", Some(("sam", "a b")), Some("{}")).unwrap();
        assert_eq!(said, (401, "POST /b|Basic c2FtOmEgYg==|{}".into()));
        let pieces = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nWiki\r\n6;x\r\npedia \r\n0\r\n\r\n";
        assert_eq!(read_answer(pieces), Some((200, "Wikipedia ".into())));
        assert_eq!(read_answer(b"hello"), None);
    }

    #[test]
    fn nobody_there_is_said_in_words() {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let said = reach("127.0.0.1", port, None, SOON).err().unwrap();
        assert_eq!(said.told("").summary, "That computer doesn't answer.");
    }
}
