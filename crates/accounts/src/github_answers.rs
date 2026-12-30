//! The sign-in that posts what a person says of their apps (`crumpet_fetch::works_with`),
//! and can do nothing else with their GitHub account.
//!
//! It is one of GitHub's "GitHub Apps", not the kind of sign-in `github_login` is: what it
//! may do was settled when it was registered (write issues), and it may do it only in the
//! repository it is installed on, the one the answers are kept in. So the page that asks
//! for it can say so. <https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/generating-a-user-access-token-for-a-github-app>
//!
//! The person enters a code at GitHub, as for the other. The token they allow is good for
//! eight hours, and comes with another that is good for six months and is swapped for a new
//! pair when it is needed ([`renew`]). Each works once: the new pair has to be kept before
//! it is used.
//!
//! Run for real on 30 December 2026: the sign-in, a renewal and an answer.

use crate::github_login::{poll_as, start_as, DeviceCode, Poll, TOKEN_URL};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::{url_encode, Http};
use serde::{Deserialize, Serialize};

/// Identifies the app ("Crumpet Market Answers", <https://github.com/apps/crumpet-market-answers>)
/// to GitHub. Not a secret (see `github_login::CLIENT_ID`).
pub const CLIENT_ID: &str = "Iv23liAn2cOxxcDy9I5O";

/// Where the person sees what they allowed, and can take it back.
pub const ALLOWED: &str = "https://github.com/settings/apps/authorizations";

/// How long before its end a token is renewed, in seconds.
const EARLY: u64 = 10 * 60;

/// The sign-in, as it is kept: one line of text among the other sign-ins.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Key {
    /// The person's name at GitHub, which their answers carry.
    pub name: String,
    pub token: String,
    /// Until when the token is good, in Unix seconds; 0 for one without an end.
    pub until: u64,
    /// What it is renewed with. Empty for a token without an end.
    pub renew: String,
}

impl Key {
    pub fn read(kept: &str) -> Option<Key> {
        serde_json::from_str(kept).ok().filter(|key: &Key| !key.token.is_empty())
    }

    pub fn kept(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Has it to be renewed before it is used at `now`?
    pub fn is_spent(&self, now: u64) -> bool {
        self.until != 0 && now + EARLY >= self.until
    }
}

/// Is there anything to sign in to yet?
pub fn is_ready() -> bool {
    !CLIENT_ID.is_empty()
}

/// Ask GitHub for a code.
pub fn start(http: &dyn Http) -> Result<DeviceCode> {
    start_as(http, CLIENT_ID, "")
}

/// Where a sign-in stands: `github_login::Poll`, and the key once it is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Waiting(Poll),
    Done(Key),
}

/// Ask whether the person has entered the code yet. (See `github_login::poll`.)
pub fn poll(http: &dyn Http, code: &DeviceCode, now: u64) -> Result<Step> {
    match poll_as(http, CLIENT_ID, code)? {
        (Poll::Done(_), said) => {
            let mut key = key_in(&said, now)?;
            // Only to say who is signed in: without it the sign-in is as good.
            key.name = name(http, &key.token).unwrap_or_default();
            Ok(Step::Done(key))
        }
        (other, _) => Ok(Step::Waiting(other)),
    }
}

/// Swap a key for a new one. The old one is worth nothing from then on. `None` where GitHub
/// says it is not good any more (six months without an answer, or taken back): the person
/// has to sign in again.
pub fn renew(http: &dyn Http, key: &Key, now: u64) -> Result<Option<Key>> {
    if key.renew.is_empty() {
        return Ok(None);
    }
    let body = format!("client_id={CLIENT_ID}&grant_type=refresh_token&refresh_token={}", url_encode(&key.renew)); // (not shown)
    let said = http.post_form(TOKEN_URL, &body)?;
    #[derive(Deserialize)]
    struct Refused {
        error: Option<String>,
    }
    match serde_json::from_str::<Refused>(&said)?.error.as_deref() {
        // (The last three: GitHub does not take the key from this app any more, and trying
        // again would never end.)
        Some("bad_refresh_token") => Ok(None), // (not shown)
        Some("incorrect_client_credentials" | "unauthorized_client" | "unsupported_grant_type") => Ok(None), // (not shown)
        // (Another reason is no word on the key: it is kept, and tried again later.)
        Some(other) => Err(Error::Unsupported(format!("GitHub would not renew the sign-in: {other}"))),
        None => key_in(&said, now).map(|new| Some(Key { name: key.name.clone(), ..new })),
    }
}

fn key_in(said: &str, now: u64) -> Result<Key> {
    #[derive(Deserialize)]
    struct Given {
        access_token: String,
        #[serde(default)]
        expires_in: u64,
        #[serde(default)]
        refresh_token: String,
    }
    let given: Given = serde_json::from_str(said)?;
    if given.access_token.trim().is_empty() {
        return Err(Error::Parse("GitHub's sign-in answer was not in the expected form".to_string()));
    }
    Ok(Key {
        name: String::new(),
        token: given.access_token,
        until: if given.expires_in == 0 { 0 } else { now + given.expires_in },
        renew: given.refresh_token,
    })
}

fn name(http: &dyn Http, token: &str) -> Result<String> {
    #[derive(Deserialize)]
    struct User {
        login: String,
    }
    let said = http.get_signed("https://api.github.com/user", &format!("Bearer {token}"))?; // (not shown)
    let login = serde_json::from_str::<User>(&said)?.login;
    let fits = login.len() <= 39 && login.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    fits.then_some(login).ok_or_else(|| Error::Parse("GitHub's answer was not in the expected form".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::Mutex;

    struct GitHub {
        says: &'static str,
        asked: Mutex<Vec<String>>,
    }

    impl Http for GitHub {
        fn get(&self, _: &str) -> Result<String> {
            unreachable!()
        }
        fn post_form(&self, url: &str, body: &str) -> Result<String> {
            assert_eq!(url, TOKEN_URL);
            self.asked.lock().unwrap().push(body.to_string());
            Ok(self.says.to_string())
        }
        fn get_signed(&self, _: &str, authorization: &str) -> Result<String> {
            assert_eq!(authorization, "Bearer ghu_new");
            Ok(r#"{"login": "octo-cat", "id": 1}"#.to_string())
        }
        fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            unreachable!()
        }
    }

    fn github(says: &'static str) -> GitHub {
        GitHub { says, asked: Default::default() }
    }

    const PAIR: &str = r#"{"access_token":"ghu_new","expires_in":28800,"refresh_token":"ghr_new",
        "refresh_token_expires_in":15897600,"scope":"","token_type":"bearer"}"#;

    fn code() -> DeviceCode {
        DeviceCode { interval: 5, ..crate::github_login::start(&crumpet_fetch::demo::DemoHttp).unwrap() }
    }

    #[test]
    fn a_sign_in_is_kept_whole_and_read_back() {
        let Step::Done(key) = poll(&github(PAIR), &code(), 1000).unwrap() else { panic!("not signed in") };
        let whole = Key { name: "octo-cat".into(), token: "ghu_new".into(), until: 29800, renew: "ghr_new".into() };
        assert_eq!(key, whole);
        assert_eq!(Key::read(&key.kept()), Some(key.clone()));
        assert!(!key.is_spent(1000) && !key.is_spent(29199) && key.is_spent(29200), "ten minutes early");
        assert_eq!(Key::read(""), None);
        assert_eq!(Key::read("ghp_pasted"), None);
        let waiting = poll(&github(r#"{"error":"authorization_pending"}"#), &code(), 0).unwrap();
        assert_eq!(waiting, Step::Waiting(Poll::Pending));
    }

    #[test]
    fn a_token_without_an_end_is_never_renewed() {
        let http = github(r#"{"access_token":"ghu_new","token_type":"bearer"}"#);
        let Step::Done(key) = poll(&http, &code(), 1000).unwrap() else { panic!("not signed in") };
        assert!(!key.is_spent(u64::MAX - EARLY));
        assert_eq!(renew(&http, &key, 1000).unwrap(), None);
    }

    #[test]
    fn a_key_is_renewed_with_its_own_and_keeps_the_name() {
        let old = Key { name: "octo-cat".into(), token: "ghu_old".into(), until: 1, renew: "ghr_old".into() };
        let http = github(PAIR);
        let new = renew(&http, &old, 1000).unwrap().unwrap();
        assert_eq!((new.name.as_str(), new.token.as_str(), new.renew.as_str()), ("octo-cat", "ghu_new", "ghr_new"));
        let asked = http.asked.lock().unwrap();
        assert!(asked[0].contains("grant_type=refresh_token&refresh_token=ghr_old"), "{}", asked[0]);
        assert!(!asked[0].contains("secret"), "there is none in a program anyone can read");
        // Refused for good, and refused for now.
        assert_eq!(renew(&github(r#"{"error":"bad_refresh_token"}"#), &old, 0).unwrap(), None);
        assert!(renew(&github(r#"{"error":"server_error"}"#), &old, 0).is_err());
    }
}
