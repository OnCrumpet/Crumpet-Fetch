//! The way to a TrueNAS: a WebSocket over HTTPS, in which it is asked things and answers
//! (JSON-RPC, <https://api.truenas.com>).

use super::super::pinned::{self, Line};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::told::{Action, Told};
use rustls::{ClientConnection, StreamOwned};
use serde_json::{json, Value};
use std::net::TcpStream;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket};

/// The versions of its interface this was tried with, newest first. TrueNAS goes on answering
/// the ones it had before, but not all of it does: 27.0 cannot be told a pool for apps in the
/// words of 25.10. So its own is spoken where it is known here.
const SPOKEN: [&str; 2] = ["v27.0.0", "v25.10.0"]; // (not shown)

/// How long it has to answer: whether it is one at all, and a question.
const PROBE: Duration = Duration::from_secs(5);
const ANSWER: Duration = Duration::from_secs(90);

/// What it says to more than twenty sign-ins in a minute, from all that is at one address.
const TOO_OFTEN: &str = "Rate Limit Exceeded"; // (not shown)

pub(super) fn hold<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Something that answers TrueNAS's questions: the real one, or a made-up one in tests.
pub(super) trait Asked: Send + Sync {
    /// Ask one thing and wait for the answer.
    fn ask(&self, what: &str, with: Value) -> Result<Value>;
    /// The same, not waiting for the answer to anything that was asked otherwise.
    fn beside(&self, what: &str, with: Value) -> Result<Value> {
        self.ask(what, with)
    }
    /// The last lines a container wrote.
    fn log(&self, app: &str, container: &str) -> Vec<String>;
    /// Its host, as it stands in a web address.
    fn host(&self) -> String;
}

/// One open connection.
pub(super) struct Talk {
    socket: WebSocket<StreamOwned<ClientConnection, TcpStream>>,
    asked: u64,
    last: Instant,
}

impl Talk {
    fn open(line: Line, host: &str, version: &str) -> Result<Talk> {
        let address = format!("wss://{}/api/{version}", in_address(host)); // (not shown)
        let (socket, _) = tungstenite::client(address, line.to).map_err(|e| Error::Network(e.to_string()))?;
        Ok(Talk { socket, asked: 0, last: Instant::now() })
    }

    fn hear(&mut self) -> Result<Value> {
        loop {
            match self.socket.read().map_err(|e| Error::Network(e.to_string()))? {
                Message::Text(text) => {
                    return serde_json::from_str(text.as_str()).map_err(|e| Error::Parse(e.to_string()))
                }
                Message::Close(_) => return Err(Error::Network("The connection to TrueNAS broke off.".into())),
                _ => {}
            }
        }
    }

    pub(super) fn ask(&mut self, what: &str, with: Value) -> Result<Value> {
        self.asked += 1;
        let asked = json!({"jsonrpc": "2.0", "id": self.asked, "method": what, "params": with}); // (not shown)
        self.socket.send(Message::text(asked.to_string())).map_err(|e| Error::Network(e.to_string()))?;
        loop {
            let mut said = self.hear()?;
            // (In between it tells of things that happen by themselves.)
            if said["id"] != json!(self.asked) {
                continue;
            }
            self.last = Instant::now();
            return match said.get_mut("error").map(Value::take) {
                Some(wrong) => Err(match reason(&wrong) {
                    // (No answer to what was asked: nothing may be made of it.)
                    why if why == TOO_OFTEN => Error::Network(why),
                    why => Error::Unsupported(why),
                }),
                None => Ok(said["result"].take()),
            };
        }
    }

    /// Sign in as the person. With a second step switched on, its code is typed behind the
    /// password with a space.
    fn sign_in(&mut self, user: &str, password: &str) -> Result<()> {
        let mut with = |password: &str| {
            self.ask(
                "auth.login_ex", // (not shown)
                json!([{"mechanism": "PASSWORD_PLAIN", "username": user, "password": password}]),
            )
        };
        let mut said = with(password)?;
        let mut code = None;
        if said["response_type"] == "AUTH_ERR" {
            let behind = password
                .rsplit_once(' ')
                .filter(|(_, last)| (6..=8).contains(&last.len()) && last.bytes().all(|digit| digit.is_ascii_digit()));
            if let Some((before, last)) = behind {
                said = with(before)?;
                code = Some(last.to_string());
            }
        }
        if said["response_type"] == "OTP_REQUIRED" {
            let Some(code) = code else {
                return Err(Told::new("This TrueNAS asks for a second step.")
                    .detail(
                        "Type the code from your authenticator app behind your password, with a space between them.",
                    )
                    .into());
            };
            said = self.ask("auth.login_ex_continue", json!([{"mechanism": "OTP_TOKEN", "otp_token": code}]))?;
        }
        match said["response_type"].as_str() {
            Some("SUCCESS") => Ok(()),
            _ => Err(Told::new("That name or password isn't right.")
                .detail("They are the ones you sign in to that computer with.")
                .into()),
        }
    }
}

/// Why it would not, in its own words.
pub(super) fn reason(wrong: &Value) -> String {
    let data = &wrong["data"];
    // (What was wrong with each thing it was told.)
    let each = data["extra"].as_array().into_iter().flatten().filter_map(|one| one[1].as_str());
    let each = each.collect::<Vec<_>>().join(" ");
    let whole = data["reason"].as_str().or(wrong["message"].as_str()).unwrap_or_default();
    let said = if each.is_empty() { whole } else { each.as_str() };
    // ("[EFAULT] Failed 'up' action…": the word in front is for programs.)
    let said = match said.strip_prefix('[').and_then(|rest| rest.split_once("] ")) {
        Some((word, rest)) if word.bytes().all(|c| c.is_ascii_uppercase()) => rest,
        _ => said,
    };
    said.trim().chars().take(400).collect()
}

/// `nas.local:444` as the host and the port of its own page.
fn place(address: &str) -> (String, u16) {
    let address = address.trim();
    let address = address.strip_prefix("https://").or(address.strip_prefix("http://")).unwrap_or(address);
    let address = address.split('/').next().unwrap_or(address);
    let bare = |host: &str| host.trim_matches(['[', ']']).to_string();
    match address.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') || host.ends_with(']') => match port.parse() {
            Ok(port) => (bare(host), port),
            Err(_) => (bare(address), 443),
        },
        _ => (bare(address), 443),
    }
}

fn in_address(host: &str) -> String {
    if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    }
}

/// The version of its interface to speak, of those it says it has: one that is known here, or
/// else the first after them.
fn spoken(versions: &[String]) -> Option<&String> {
    if let Some(known) = SPOKEN.iter().find_map(|known| versions.iter().find(|one| one == known)) {
        return Some(known);
    }
    let number = |version: &str| -> Option<Vec<u32>> {
        version.strip_prefix('v')?.split('.').map(|part| part.parse().ok()).collect()
    };
    let newest = number(SPOKEN[0])?;
    let later = versions.iter().filter_map(|version| number(version).filter(|n| *n > newest).map(|n| (n, version)));
    later.min_by_key(|(number, _)| number.clone()).map(|(_, version)| version)
}

fn too_old() -> Error {
    Told::new("This TrueNAS is too old for home server apps.")
        .detail("Update it to version 25.10 or later, on its own page under System.")
        .into()
}

/// A TrueNAS that was reached over SSH, though not on its own page: too old, or the page is
/// elsewhere. `version` is what it says of itself (`25.10.1`, `TrueNAS-SCALE-24.04.2`).
pub(in super::super) fn not_found(version: &str) -> Error {
    let from = version.find(|c: char| c.is_ascii_digit()).unwrap_or(version.len());
    let mut numbers = version[from..].split('.').map(|part| part.trim().parse::<u32>().unwrap_or(0));
    if (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0)) < (25, 10) {
        return too_old();
    }
    Told::new("This TrueNAS doesn't answer on its own page.")
        .detail("Type the address you open that page with, with its port if there is one, such as nas.local:8443.")
        .action(Action::TryAgain)
        .into()
}

fn versions(line: Line, host: &str) -> Result<Vec<String>> {
    let (code, said) = line.ask(&in_address(host), "/api/versions", None, None)?; // (not shown)
    match code {
        200 => serde_json::from_str(&said).map_err(|e| Error::Parse(e.to_string())),
        code => Err(Error::Parse(format!("it answered with {code}"))), // (not shown)
    }
}

/// What came of asking at an address where there is a TrueNAS: the person signed in, and
/// what the certificate is.
pub(super) struct Met {
    pub talk: Talk,
    pub certificate: String,
    pub host: String,
}

/// Sign in at `address` with the person's password, if there is a TrueNAS.
pub(super) fn meet(address: &str, user: &str, password: &str) -> Result<Option<Met>> {
    let (host, port) = place(address);
    let Ok(line) = pinned::reach(&host, port, None, PROBE) else { return Ok(None) };
    let certificate = line.certificate.clone();
    let all = match versions(line, &host) {
        Ok(all) if !all.is_empty() => all,
        _ => return Ok(None),
    };
    let version = spoken(&all).ok_or_else(too_old)?;
    let line = pinned::reach(&host, port, Some(&certificate), ANSWER)?;
    let mut talk = Talk::open(line, &host, version)?;
    talk.sign_in(user, password).map_err(|e| match e {
        Error::Network(why) if why == TOO_OFTEN => {
            Told::new("Too many sign-ins there in a short time.").detail("Try again in a minute.").into()
        }
        e => e,
    })?;
    Ok(Some(Met { talk, certificate, host }))
}

/// The way to one TrueNAS that was added, with the key it made for this device.
pub(super) struct Wire {
    host: String,
    port: u16,
    certificate: String,
    user: String,
    key: String,
    talk: Mutex<Option<Talk>>,
    /// A second one, for `beside`.
    other: Mutex<Option<Talk>>,
}

impl Wire {
    pub(super) fn new(address: &str, certificate: &str, user: &str, key: &str) -> Wire {
        let (host, port) = place(address);
        let (certificate, user, key) = (certificate.into(), user.into(), key.into());
        Wire { host, port, certificate, user, key, talk: Mutex::default(), other: Mutex::default() }
    }

    /// (What goes wrong on the way says nothing of the apps there: a TrueNAS that is still
    /// starting answers with an error page.)
    fn connect(&self) -> Result<Talk> {
        self.sign_in().map_err(|e| match e {
            Error::Parse(why) | Error::Unsupported(why) => Error::Network(why),
            e => e,
        })
    }

    fn sign_in(&self) -> Result<Talk> {
        let reach = || pinned::reach(&self.host, self.port, Some(&self.certificate), ANSWER);
        let all = versions(reach()?, &self.host)?;
        let mut talk = Talk::open(reach()?, &self.host, spoken(&all).ok_or_else(too_old)?)?;
        let key = json!([{"mechanism": "API_KEY_PLAIN", "username": self.user, "api_key": self.key}]);
        match talk.ask("auth.login_ex", key)?["response_type"].as_str() {
            Some("SUCCESS") => Ok(talk),
            _ => Err(Told::new("That computer doesn't let this device in any more.")
                .detail("Remove it here and add it again, with your password there.")
                .into()),
        }
    }

    fn with<T>(&self, talk: &Mutex<Option<Talk>>, mut what: impl FnMut(&mut Talk) -> Result<T>) -> Result<T> {
        let mut talk = hold(talk);
        // (One that was left alone for a while may be gone, without a word about it.)
        let gone = |talk: &mut Talk| {
            talk.last.elapsed() > Duration::from_secs(10) && talk.ask("core.ping", json!([])).is_err()
        };
        if talk.as_mut().is_some_and(gone) {
            *talk = None;
        }
        let mut open = match talk.take() {
            Some(open) => open,
            None => self.connect()?,
        };
        let said = what(&mut open);
        // (After it broke off it is of no more use.)
        if !matches!(said, Err(Error::Network(_))) {
            *talk = Some(open);
        }
        said
    }
}

impl Asked for Wire {
    fn ask(&self, what: &str, with: Value) -> Result<Value> {
        self.with(&self.talk, |talk| talk.ask(what, with.clone()))
    }

    fn beside(&self, what: &str, with: Value) -> Result<Value> {
        self.with(&self.other, |talk| talk.ask(what, with.clone()))
    }

    /// (It only offers to follow what is written, so it is followed for a moment, over a
    /// connection of its own.)
    fn log(&self, app: &str, container: &str) -> Vec<String> {
        let about = json!({"app_name": app, "container_id": container, "tail_lines": 40});
        let name = format!("app.container_log_follow:{about}"); // (not shown)
        let mut lines = Vec::new();
        let Ok(mut talk) = self.connect() else { return lines };
        if talk.ask("core.subscribe", json!([name])).is_err() {
            return lines;
        }
        let _ = talk.socket.get_ref().sock.set_read_timeout(Some(Duration::from_secs(2)));
        while let Ok(said) = talk.hear() {
            lines.extend(said["params"]["fields"]["data"].as_str().map(str::to_string));
            if lines.len() >= 40 {
                break;
            }
        }
        lines
    }

    fn host(&self) -> String {
        in_address(&self.host)
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::pinned::stand_in;
    use super::*;

    #[test]
    fn an_address_is_read_however_it_is_written() {
        for (address, host, port) in [
            ("nas.local", "nas.local", 443),
            (" https://192.168.1.9/ui/ ", "192.168.1.9", 443),
            ("nas:8443", "nas", 8443),
            ("fd00::9", "fd00::9", 443),
            ("[fd00::9]:444", "fd00::9", 444),
        ] {
            assert_eq!(place(address), (host.to_string(), port), "{address}");
        }
    }

    #[test]
    fn a_version_that_is_known_is_spoken() {
        let of = |all: &[&str]| spoken(&all.iter().map(|one| one.to_string()).collect::<Vec<_>>()).cloned();
        assert_eq!(of(&["v25.04.2", "v25.10.0", "v25.10.1"]).as_deref(), Some("v25.10.0"));
        assert_eq!(of(&["v25.10.0", "v27.0.0", "v28.0.0"]).as_deref(), Some("v27.0.0"));
        // (Once those are given up, the first after them.)
        assert_eq!(of(&["v29.0.0", "v28.0.0"]).as_deref(), Some("v28.0.0"));
        assert_eq!(of(&["v25.04.0", "v25.04.2"]), None);
    }

    #[test]
    fn a_new_one_whose_page_is_elsewhere_is_not_called_too_old() {
        for (version, old) in
            [("25.10.1", false), ("27.0.0-BETA.1", false), ("TrueNAS-SCALE-24.04.2", true), ("25.04", true), ("", true)]
        {
            assert_eq!(not_found(version).told("").summary.contains("too old"), old, "{version}");
        }
    }

    #[test]
    fn what_was_wrong_is_said_in_its_words_and_not_its_codes() {
        let wrong = json!({"message": "Method call error", "data": {"reason": "[EFAULT] Failed 'up' action."}});
        assert_eq!(reason(&wrong), "Failed 'up' action.");
        let wrong = json!({"data": {"reason": "[EINVAL] x: No", "extra": [["x", "No such pool.", 22], ["y", "Too long.", 22]]}});
        assert_eq!(reason(&wrong), "No such pool. Too long.");
    }

    #[test]
    fn a_website_at_that_address_is_no_truenas() {
        let port = stand_in::web(0, |_, _, _| (200, "<html>hello</html>".into()));
        assert!(meet(&format!("localhost:{port}"), "ada", "x").unwrap().is_none());
        let port = stand_in::web(0, |_, _, _| (200, "[\"v25.04.0\"]".into()));
        let old = meet(&format!("localhost:{port}"), "ada", "x").err().unwrap();
        assert_eq!(old.told("").summary, "This TrueNAS is too old for home server apps.");
    }
}
