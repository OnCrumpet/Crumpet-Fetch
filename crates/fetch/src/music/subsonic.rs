//! Asking a music server that speaks OpenSubsonic: Navidrome, Gonic, Ampache, Nextcloud
//! Music and others. One language for all of them: https://opensubsonic.netlify.app/
//!
//! Every request names who asks in its address, in one of two ways:
//!
//! * `u=<name>&t=<md5 of the password and the salt>&s=<salt>`, made on this device
//!   ([`proof`]): the password goes nowhere and is not kept.
//! * `apiKey=<key>`, where the server has the extension `apiKeyAuthentication`: a key the
//!   person made on the server's own page and can take back there.
//!
//! Either is as good as the password for asking this server, so it is kept with the
//! sign-ins ([`Server::token`]), and an address with it goes into no error and no log
//! ([`ask`]). A salted sum cannot be read back, but a short password can be guessed from it,
//! and it ends only when the password is changed: a key is the better one of the two.
//!
//! [Run on 2026-12-29 against Navidrome 0.66.0 and Gonic 0.23.0 in containers, with 1,215
//! albums of made-up music: found, signed in with a password, a wrong one told, all of it
//! read, and signed out. Signing in with a key is written from the protocol's description:
//! nobody has made one there yet.]

use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::watch::shelf::{told, Server};
use serde_json::Value;

/// The lowest version that knows salted sums: a server refuses one above its own.
const VERSION: &str = "1.13.0";

/// More than the artists of any library ever are.
const MOST: u64 = 100 << 20;

/// What a server said to a request.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    Yes(Value),
    /// It answered that it would not, with a number of the protocol's (see [`refusal`]).
    No(Value, u64),
}

/// The numbers a refusal comes with.
pub mod refusal {
    pub const WRONG_PASSWORD: u64 = 40;
    /// It takes no salted sums: of this account, or at all.
    pub const NO_SUMS_HERE: u64 = 41;
    pub const NO_SUCH_WAY: u64 = 42;
    pub const WRONG_KEY: u64 = 44;
    pub const NOT_ALLOWED: u64 = 50;
}

/// What stands for a name and password in every address. The salt is made up for this
/// sign-in, and has at least six letters.
pub fn proof(name: &str, password: &str, salt: &str) -> String {
    let sum = crate::gog_titles::md5_hex(format!("{password}{salt}").as_bytes());
    format!("u={}&t={sum}&s={}", url_encode(name), url_encode(salt))
}

/// The same for a key the server gave out.
pub fn key_proof(key: &str) -> String {
    format!("apiKey={}", url_encode(key))
}

/// Where a question is asked. `proof` is empty for the few that need none.
pub fn address(server: &str, question: &str, more: &str, proof: &str) -> String {
    // (With `.view`, which the first servers want and every later one takes.)
    let ours = format!("{server}/rest/{question}.view?v={VERSION}&c=Crumpet&f=json"); // (not shown)
    let and = |part: &str| if part.is_empty() { String::new() } else { format!("&{part}") };
    format!("{ours}{}{}", and(more), and(proof))
}

/// `None` where it is no answer of such a server's.
pub fn said(text: &str) -> Option<Said> {
    let mut whole: Value = serde_json::from_str(text).ok()?;
    let inside = whole.get_mut("subsonic-response")?.take();
    match inside.get("status")?.as_str()? {
        "ok" => Some(Said::Yes(inside)),
        _ => {
            let number = inside.pointer("/error/code").and_then(Value::as_u64).unwrap_or_default();
            Some(Said::No(inside, number))
        }
    }
}

/// Ask a server the person is signed in to. (`Http::get_private`: what it answers is not
/// kept, nor is the address.)
pub(super) fn ask(http: &dyn Http, server: &Server, question: &str, more: &str) -> Result<Value> {
    // (All artists come in one answer.)
    let text = http.get_private_up_to(&address(&server.address, question, more, &server.token), MOST);
    let odd = |what: String| told(Error::Parse(what), server);
    match said(&text.map_err(|e| told(e, server))?) {
        Some(Said::Yes(inside)) => Ok(inside),
        // (Refused with "OK" as its status: told like any other sign-in that has ended.)
        Some(Said::No(
            _,
            refusal::WRONG_PASSWORD | refusal::NO_SUMS_HERE | refusal::NO_SUCH_WAY | refusal::WRONG_KEY,
        )) => Err(told(Error::Status { code: 401, url: String::new() }, server)),
        Some(Said::No(_, refusal::NOT_ALLOWED)) => {
            Err(crate::told::Told::new(format!("{} doesn't let your account do this.", server.name)).into())
        }
        Some(Said::No(_, number)) => Err(odd(format!("refused with {number}"))), // (not shown)
        None => Err(odd("no answer of its kind".into())),                        // (not shown)
    }
}

#[cfg(test)]
mod tests;
