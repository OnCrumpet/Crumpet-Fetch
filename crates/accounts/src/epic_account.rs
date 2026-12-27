//! An Epic account the person signed in to: the code its sign-in page ends with, the
//! session kept in the system's keyring, and what the account owns.
//!
//! Epic has no way for other apps to read a person's library. Legendary, an open
//! program (GPL-3.0) that Heroic uses too, speaks to Epic as Epic's own launcher does,
//! and is run as a program of its own by `crumpet-fetch-install`'s `legendary`: it swaps
//! the code for a session, lists what is owned and downloads it. Here is what is read
//! of its answers, and what is kept. It is use on tolerance, not by agreement, and can
//! stop working whenever Epic changes something.
//!
//! [Legendary 0.21.1's own source was read for this on 2026-12-24. A made-up code was
//! refused by Epic, as it should be; a real sign-in has not been tried.]

use crate::secrets::{Keeper, EPIC};
use crumpet_fetch::account::{epic_app_ok, EpicGame};
use crumpet_fetch::error::{Error, Result};
use serde_json::Value;
use std::sync::{Arc, Mutex};

/// Epic's sign-in page, which ends by showing a one-time code as a line of JSON. The id
/// in it is that of Epic's own launcher.
pub const SIGN_IN: &str = "https://www.epicgames.com/id/login?redirectUrl=https%3A//www.epicgames.com/id/api/redirect%3FclientId%3D34a02cf8f4414e29b15921876da36f9a%26responseType%3Dcode"; // (not shown)

/// What Crumpet Browser is asked for, by name, to sign the person in to Epic on a TV (see
/// `gog_account::HAND_BACK`).
pub const HAND_BACK: &str = "epic-sign-in"; // (not shown)

/// What to pass Crumpet Browser for that, the answer to be written to `to`. Waited for as
/// GOG's is (`gog_account::await_hand_back`).
pub fn browser_args(to: &std::path::Path) -> Vec<String> {
    vec![format!("--hand-back={HAND_BACK}"), format!("--hand-back-to={}", to.display())]
}

/// The one-time code in the line the sign-in window or Crumpet Browser handed back, or in
/// what Epic's last page shows, which a person may copy whole.
pub fn code_of(line: &str) -> Option<String> {
    let plain =
        |code: &str| (code.len() == 32 && code.chars().all(|c| c.is_ascii_hexdigit())).then(|| code.to_string());
    let text = line.trim().trim_matches('"');
    if let Some(code) = plain(text) {
        return Some(code);
    }
    let said: Value = serde_json::from_str(text).ok()?;
    ["code", "authorizationCode"].iter().find_map(|name| plain(said.get(*name)?.as_str()?))
}

/// What of Legendary's session is worth keeping: enough to go on with, and no more.
/// `None` for what is no session. `small` leaves out the key that works for some hours,
/// where little room is given to an entry (Windows' Credential Manager takes 2560
/// bytes): the lasting one is then swapped for a new pair each time.
pub fn session_of(text: &str, small: bool) -> Option<String> {
    let all: Value = serde_json::from_str(text).ok()?;
    let said = |name: &str| all.get(name).and_then(Value::as_str).filter(|value| !value.is_empty());
    let mut kept = serde_json::Map::new();
    for name in ["refresh_token", "account_id"] {
        kept.insert(name.to_string(), said(name)?.into());
    }
    kept.insert("displayName".into(), said("displayName").unwrap_or_default().into());
    match (said("access_token"), said("expires_at")) {
        (Some(access), Some(until)) if !small => {
            kept.insert("access_token".into(), access.into());
            kept.insert("expires_at".into(), until.into());
        }
        // (Legendary reads the day whatever it is: one long past means "ask for another".)
        _ => {
            kept.insert("expires_at".into(), "1970-01-01T00:00:00.000Z".into());
        }
    }
    Some(Value::Object(kept).to_string())
}

/// The name the account shows, from a session.
pub fn name_in(session: &str) -> String {
    let said: Value = serde_json::from_str(session).unwrap_or_default();
    said["displayName"].as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(80).collect()
}

/// Where the session is kept while no game is being fetched: the keyring, seen by those
/// who are given nothing else of an app.
pub trait Kept: Send + Sync {
    /// `None` when signed out; an error when the keyring could not be asked.
    fn session(&self) -> Result<Option<String>>;
    /// How often the person has signed out: asked before `session`, and handed to `keep`.
    fn sign_outs(&self) -> u32;
    /// Keep a renewed session, unless the person has signed out since `sign_outs` was asked.
    fn keep(&self, session: &str, sign_outs: u32) -> Result<()>;
}

impl Kept for Keeper {
    fn session(&self) -> Result<Option<String>> {
        self.look(EPIC).ok_or_else(|| Error::Unsupported("The system's keyring did not answer.".into()))
    }
    fn sign_outs(&self) -> u32 {
        Keeper::sign_outs(self, EPIC)
    }
    fn keep(&self, session: &str, sign_outs: u32) -> Result<()> {
        self.put_since(EPIC, session, sign_outs)
    }
}

/// Lent to an install, which is given the file to install and little else (as
/// `gog_account::lend` does for GOG). Epic's key changes as it is used, so what is lent
/// is where it is kept, not the key.
static LENT: Mutex<Option<Arc<dyn Kept>>> = Mutex::new(None);

pub fn lend(kept: Arc<dyn Kept>) {
    *LENT.lock().unwrap() = Some(kept);
}

pub fn take_back() {
    *LENT.lock().unwrap() = None;
}

pub fn lent() -> Option<Arc<dyn Kept>> {
    LENT.lock().unwrap().clone()
}

/// What the account owns, from what `legendary list --json` answered. Things that are
/// no games (the Unreal Engine's parts, a soundtrack) are left out, and so is one whose
/// name could not be a folder's.
pub fn owned(answer: &str) -> Result<Vec<EpicGame>> {
    let unreadable = || Error::Parse("Legendary's answer could not be read.".into());
    let all: Vec<Value> = serde_json::from_str(answer.trim()).map_err(|_| unreadable())?;
    let text = |value: &Value| value.as_str().unwrap_or_default().trim().to_string();
    let mut games: Vec<EpicGame> = all
        .iter()
        .filter_map(|one| {
            let metadata = &one["metadata"];
            let paths: Vec<&str> =
                metadata["categories"].as_array().into_iter().flatten().filter_map(|c| c["path"].as_str()).collect();
            if paths.iter().any(|path| matches!(*path, "engines" | "plugins" | "digitalextras" | "mods")) {
                return None;
            }
            let build = |os: &str| one["asset_infos"][os]["build_version"].as_str().map(str::to_string);
            let images = metadata["keyImages"].as_array();
            let picture = ["DieselGameBox", "OfferImageWide", "DieselGameBoxTall"].iter().find_map(|kind| {
                images?
                    .iter()
                    .find(|image| image["type"] == **kind)
                    .and_then(|image| crumpet_fetch::source::epic::own_picture(image["url"].as_str()?))
            });
            let through = ["ThirdPartyManagedApp", "ThirdPartyManagedProvider"]
                .iter()
                .map(|name| text(&metadata["customAttributes"][*name]["value"]))
                .find(|name| !name.is_empty());
            let game = EpicGame {
                app: text(&one["app_name"]),
                namespace: text(&metadata["namespace"]),
                title: text(&one["app_title"]).chars().take(200).collect(),
                picture: picture.unwrap_or_default(),
                windows: build("Windows"),
                mac: build("Mac"),
                through: through.unwrap_or_default(),
            };
            let key = crumpet_fetch::model::valid_key(crumpet_fetch::model::SourceKind::Epic, &game.namespace);
            // (An account also holds things with nothing to download, that are no games.)
            let there = game.windows.is_some() || game.mac.is_some() || !game.through.is_empty();
            (key && there && epic_app_ok(&game.app) && !game.title.is_empty()).then_some(game)
        })
        .collect();
    games.sort_by(|a, b| (&a.namespace, &a.app).cmp(&(&b.namespace, &b.app)));
    games.dedup_by(|a, b| a.app == b.app);
    Ok(games)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_is_read_however_it_comes() {
        let code = "0123456789abcdef0123456789abcdef";
        for said in [
            code.to_string(),
            format!(" \"{code}\"\n"),
            format!(r#"{{"code":"{code}"}}"#),
            format!(r#"{{"redirectUrl":"https://localhost/x?code={code}","authorizationCode":"{code}","sid":null}}"#),
        ] {
            assert_eq!(code_of(&said).as_deref(), Some(code), "{said}");
        }
        for none in ["", "abc", r#"{"authorizationCode":null}"#, r#"{"code":"--config-file /etc/passwd aaaaaaaaaa"}"#] {
            assert_eq!(code_of(none), None, "{none}");
        }
    }

    #[test]
    fn only_what_a_session_needs_is_kept() {
        let whole = r#"{"access_token":"a","refresh_token":"r","account_id":"1","displayName":"Ada","expires_at":"2026-12-24T20:00:00.000Z","acr":"x","scope":[]}"#;
        let kept = session_of(whole, false).unwrap();
        assert!(kept.contains("access_token") && !kept.contains("acr"));
        assert_eq!(session_of(&kept, false).as_deref(), Some(kept.as_str()), "the same again");
        let small = session_of(whole, true).unwrap();
        assert!(!small.contains("access_token") && small.contains("1970-01-01"));
        assert_eq!(name_in(&small), "Ada");
        assert_eq!(session_of(r#"{"refresh_token":"r"}"#, false), None);
        assert_eq!(session_of("", false), None);
    }

    #[test]
    fn what_is_owned_is_read_from_legendarys_list() {
        let answer = r#"[
          {"app_name":"Tide","app_title":"Tidewater","asset_infos":{"Windows":{"build_version":"1.2"},"Mac":{"build_version":"1.1"}},
           "metadata":{"namespace":"0a1b","categories":[{"path":"games"}],"keyImages":[{"type":"DieselGameBox","url":"https://cdn1.epicgames.com/a.jpg"}],"customAttributes":{}},
           "dlcs":[{"app_name":"TideMore","asset_infos":{"Windows":{}}},{"app_name":"InTheGame","asset_infos":{}}]},
          {"app_name":"Orchard","app_title":"Orchard","asset_infos":{},
           "metadata":{"namespace":"bb22","keyImages":[{"type":"DieselGameBox","url":"https://elsewhere.example/a.jpg"}],"customAttributes":{"ThirdPartyManagedApp":{"value":"The EA App"}}},"dlcs":[]},
          {"app_name":"UE_5","app_title":"Unreal Engine","asset_infos":{"Windows":{}},"metadata":{"namespace":"ue","categories":[{"path":"engines"}]}},
          {"app_name":"../x","app_title":"Not a folder","asset_infos":{"Windows":{"build_version":"1"}},"metadata":{"namespace":"cc"}},
          {"app_name":"Coupon","app_title":"A thing with nothing to download","asset_infos":{},"metadata":{"namespace":"dd"}},
          7]"#;
        let games = owned(answer).unwrap();
        assert_eq!(games.iter().map(|g| g.app.as_str()).collect::<Vec<_>>(), ["Tide", "Orchard"]);
        assert_eq!((games[0].windows.as_deref(), games[0].mac.as_deref()), (Some("1.2"), Some("1.1")));
        assert_eq!((games[1].picture.as_str(), games[1].through.as_str()), ("", "The EA App"));
        assert!(owned("Traceback (most recent call last):").is_err());
    }
}
