//! Typing on a phone instead of with a TV's remote.
//!
//! While the TV's keyboard is up, Crumpet Market answers on the home network at an address
//! with a secret in it, shown on the TV as a code to scan. The phone gets a page with
//! one box; what is sent from it goes into what the TV is typing. Nothing leaves the
//! home network and no server of anyone's is involved: the TV is the server, for as
//! long as the keyboard is up.
//!
//! What keeps it to the person in front of the TV: the secret (128 random bits, new
//! each time) is only on the TV's screen; the page is gone once something is sent,
//! once the keyboard is put away, or after ten minutes; and after a few wrong
//! addresses it stops answering at all. The words travel over plain http on the
//! home network, so a password is never asked for this way.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long the page is answered for at most.
const OPEN_FOR: Duration = Duration::from_secs(10 * 60);
/// The most that may be sent: a review of 3,000 letters, each of which may be nine bytes
/// on its way (Japanese, Chinese, Korean, Hindi), and room to spare.
const MOST: usize = 32 * 1024;
/// Wrong addresses one device may ask for before it is no longer listened to. Counted
/// for each device by itself: another device on the network asking for nonsense does
/// not close the page to the person's phone.
const WRONG_TRIES: u32 = 20;
/// How long one request has to arrive in full, from its first letter to its last. One
/// that dawdles is let go, so that it cannot hold the page while the phone waits.
const ONE_REQUEST: Duration = Duration::from_secs(5);
/// Connections one device may open and say nothing on (or not finish) before it is no
/// longer listened to. A phone's browser opens a few of these by itself; far more is
/// somebody keeping the page busy.
const IDLE_TRIES: u32 = 40;

/// A connection read against the clock: every read gets what is left of the time the
/// whole request has, and none once that is spent.
struct Hurried {
    stream: TcpStream,
    until: Instant,
}

impl Read for Hurried {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        self.stream.read(buf)
    }
}

/// The page, answering while this is kept; dropping it stops it.
pub struct Handoff {
    url: String,
    stop: Arc<AtomicBool>,
    sent: mpsc::Receiver<String>,
}

impl Handoff {
    /// The address to open on the phone (and to draw as a code to scan).
    pub fn url(&self) -> &str {
        &self.url
    }

    /// What the phone sent, if it has. The page stops answering once it has.
    pub fn take(&self) -> Option<String> {
        self.sent.try_recv().ok()
    }
}

impl Drop for Handoff {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// This device's address on its network: the one it would send from to reach the
/// internet. `None` with no network, or only the device itself. (Connecting a UDP
/// socket sends nothing; it only chooses the route.)
pub fn own_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

/// Start answering on the home network, with the words of `page` (what is being
/// typed, the button, the thanks) in the person's language.
pub fn start(page: Page) -> std::io::Result<Handoff> {
    let ip = own_address().ok_or_else(|| std::io::Error::other("no network"))?; // (not shown)
    start_on(ip, page)
}

/// The same, answering on this one address of the device's.
pub fn start_on(ip: IpAddr, page: Page) -> std::io::Result<Handoff> {
    let listener = TcpListener::bind((ip, 0))?;
    let mut secret = [0u8; 16];
    getrandom::fill(&mut secret).map_err(|e| std::io::Error::other(e.to_string()))?;
    serve_at(listener, crumpet_fetch::http::hex(&secret), page)
}

/// The same with a listener and a secret of the caller's own (see `phone`).
pub(crate) fn serve_at(listener: TcpListener, secret: String, page: Page) -> std::io::Result<Handoff> {
    listener.set_nonblocking(true)?;
    let (ip, port) = (listener.local_addr()?.ip(), listener.local_addr()?.port());
    let host = match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    };
    let url = format!("http://{host}:{port}/{secret}");
    let stop = Arc::new(AtomicBool::new(false));
    let (tell, sent) = mpsc::channel();
    let stopped = stop.clone();
    std::thread::spawn(move || serve(listener, &secret, &page, &stopped, &tell));
    Ok(Handoff { url, stop, sent })
}

/// The words of the phone's page, in the person's language.
#[derive(Clone, Debug, Default)]
pub struct Page {
    /// The line over the box's name: "You are typing into".
    pub what: String,
    /// The box on the TV, by the name it has there: "Address of Prowlarr or Jackett".
    pub into: String,
    /// The button: "Send to TV".
    pub send: String,
    /// Several lines may be written (a review). Otherwise the phone's own Enter sends.
    pub lines: bool,
    /// The language of these words, as a page names it: "de". A screen reader goes by
    /// it, and the page reads from the right where the language does.
    pub language: String,
    /// Said once it is sent: "Sent. You can put your phone away."
    pub done: String,
    /// The page is not for typing at all: what arrives is words another page sealed
    /// for this device (`sealed`), handed over in the address the phone's browser is
    /// sent to (`/<secret>?d=<sealed words>`). No box is shown and nothing typed is
    /// taken; `what` is what a browser that comes without sealed words is told.
    pub sealed: bool,
}

fn serve(listener: TcpListener, secret: &str, page: &Page, stop: &AtomicBool, tell: &mpsc::Sender<String>) {
    let started = Instant::now();
    let mut wrong: std::collections::HashMap<IpAddr, u32> = std::collections::HashMap::new();
    let mut idle: std::collections::HashMap<IpAddr, u32> = std::collections::HashMap::new();
    while !stop.load(Ordering::SeqCst) && started.elapsed() < OPEN_FOR {
        let Ok((stream, from)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(150));
            continue;
        };
        // A device that has guessed too often is hung up on unheard.
        let shut_out = wrong.get(&from.ip()).is_some_and(|tries| *tries >= WRONG_TRIES)
            || idle.get(&from.ip()).is_some_and(|tries| *tries >= IDLE_TRIES);
        if shut_out {
            continue;
        }
        match answer(stream, secret, page) {
            Answered::Sent(text) => {
                let _ = tell.send(text);
                // Typed words are taken once. Sealed words are judged by whoever
                // holds the key, not here: the page goes on answering, so that
                // something made up cannot end it before the real words come. It
                // stops when it is let go of, as ever.
                if !page.sealed {
                    return;
                }
            }
            Answered::Wrong => *wrong.entry(from.ip()).or_default() += 1,
            Answered::Nothing => *idle.entry(from.ip()).or_default() += 1,
            Answered::Page => {}
        }
    }
}

enum Answered {
    Page,
    /// Nothing came on the connection, or not a whole request in its time.
    Nothing,
    Sent(String),
    Wrong,
}

/// One request: the page, the words sent from it, or nothing for a wrong address.
fn answer(stream: TcpStream, secret: &str, page: &Page) -> Answered {
    let _ = stream.set_nonblocking(false);
    let Ok(mut stream_out) = stream.try_clone() else { return Answered::Page };
    // Headers and body are read through one buffer: it may hold some of the body. All
    // of it against one clock.
    let hurried = Hurried { stream, until: Instant::now() + ONE_REQUEST };
    let mut reader = BufReader::new(hurried.take(MOST as u64 + 16 * 1024));
    let mut line = String::new();
    // A browser may open a connection ahead of time and send nothing on it: not a
    // wrong guess, only nothing.
    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
        return Answered::Nothing;
    }
    let mut parts = line.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let mut length = 0usize;
    loop {
        let mut header = String::new();
        match reader.read_line(&mut header) {
            // Cut off or out of time before the headers ended: not a request.
            Err(_) => return Answered::Nothing,
            Ok(_) if header.trim().is_empty() => break,
            Ok(_) => {}
        }
        if let Some((name, value)) = header.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap_or(0);
            }
        }
    }
    let stream = &mut stream_out;
    // Sealed words come in the address itself, after the secret. They are sealed:
    // that they pass over the home network as they are is the point of sealing them.
    if page.sealed {
        let (place, handed) = path.split_once("?d=").unwrap_or((path, ""));
        let plain = !handed.is_empty()
            && handed.len() <= MOST
            && handed.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        return match (method, place.trim_start_matches('/') == secret) {
            ("GET", true) if plain => {
                let _ = reply(stream, "200 OK", &thanks(page));
                Answered::Sent(handed.to_string())
            }
            ("GET", true) => {
                let _ = reply(stream, "200 OK", &said(page, &page.what));
                Answered::Page
            }
            ("GET", false) if path == "/favicon.ico" => {
                let _ = reply(stream, "404 Not Found", ""); // (not shown)
                Answered::Page
            }
            _ => {
                let _ = reply(stream, "404 Not Found", ""); // (not shown)
                Answered::Wrong
            }
        };
    }
    let ours = path.trim_start_matches('/') == secret;
    match (method, ours) {
        ("GET", true) => {
            let _ = reply(stream, "200 OK", &form(page));
            Answered::Page
        }
        ("POST", true) if length <= MOST => {
            let mut body = vec![0u8; length];
            if reader.read_exact(&mut body).is_err() {
                return Answered::Nothing;
            }
            match field(&String::from_utf8_lossy(&body), "text") {
                Some(text) if !text.trim().is_empty() => {
                    let _ = reply(stream, "200 OK", &thanks(page));
                    Answered::Sent(text)
                }
                // Nothing was written, so nothing was sent, and the page does not say so.
                _ => {
                    let _ = reply(stream, "200 OK", &form(page));
                    Answered::Page
                }
            }
        }
        // A favicon a phone's browser asks for by itself is not a wrong guess.
        ("GET", false) if path == "/favicon.ico" => {
            let _ = reply(stream, "404 Not Found", ""); // (not shown)
            Answered::Page
        }
        _ => {
            let _ = reply(stream, "404 Not Found", ""); // (not shown)
            Answered::Wrong
        }
    }
}

fn reply(stream: &mut TcpStream, status: &str, html: &str) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; form-action 'self'\r\nConnection: close\r\n\r\n{html}", // (not shown)
        html.len()
    )?;
    stream.flush()
}

/// Text put into a page, unable to be taken for anything but text.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A whole page in the look all of them share, around `inside`.
fn whole(page: &Page, inside: &str) -> String {
    let language = escape(&page.language);
    let first = page.language.split(['-', '_']).next().unwrap_or("");
    let direction = if matches!(first, "ar" | "fa" | "he" | "ur") { "rtl" } else { "ltr" };
    format!(
        r#"<!doctype html><html lang="{language}" dir="{direction}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Crumpet Market</title><style>{STYLE}</style></head><body>{inside}</body></html>"#, // (not shown)
    )
}

/// The same shapes as the page of Crumpet Browser that a phone opens, in Crumpet
/// Market's colours.
const STYLE: &str = "*{box-sizing:border-box}body{font:18px/1.35 system-ui,sans-serif;max-width:480px;margin:0 auto;padding:16px;background:#0e1014;color:#eceef3}\
    .card{margin:0 0 20px;padding:14px 16px;border-radius:14px;background:#1c2233;overflow-wrap:anywhere}.card span{display:block;font-size:16px;color:#b9c3e0}.card label,.card b{display:block;font-size:22px;font-weight:700}\
    input,textarea{display:block;width:100%;font:inherit;padding:14px;border-radius:14px;border:2px solid #8a93a8;background:#161920;color:inherit}textarea{min-height:8em}\
    input:focus,textarea:focus{outline:0;border-color:#8aa6ff}button{margin-top:12px;width:100%;min-height:56px;padding:14px;font:inherit;font-weight:700;border:0;border-radius:14px;background:#8aa6ff;color:#0a1022}button:focus-visible{outline:3px solid #eceef3;outline-offset:3px}"; // (not shown)

fn form(page: &Page) -> String {
    let same = r#"id="text" name="text" required autofocus autocapitalize="off" autocomplete="off" spellcheck="false" dir="auto""#; // (not shown)
    let field = match page.lines {
        true => format!("<textarea {same}></textarea>"),           // (not shown)
        false => format!(r#"<input {same} enterkeyhint="send">"#), // (not shown)
    };
    let inside = format!(
        r#"<form method="post"><div class="card"><span>{}</span><label for="text">{}</label></div>{field}<button>{}</button></form>"#, // (not shown)
        escape(&page.what),
        escape(&page.into),
        escape(&page.send)
    );
    whole(page, &inside)
}

/// A page that only says something.
fn said(page: &Page, words: &str) -> String {
    whole(page, &format!(r#"<p class="card" role="status"><b>{}</b></p>"#, escape(words)))
    // (not shown)
}

fn thanks(page: &Page) -> String {
    said(page, &page.done)
}

/// A field of a form as a browser sends it (`text=a+b%2Fc`).
fn field(body: &str, name: &str) -> Option<String> {
    body.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name).then(|| decode(value))
    })
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        out.push(byte);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            other => out.push(other),
        }
        i += 1;
    }
    // A browser sends lines as \r\n; one line in the TV's box is one line.
    String::from_utf8_lossy(&out).replace("\r\n", "\n")
}

#[cfg(test)]
mod tests;
