//! What a Steam account owns, once the person has signed in.
//!
//! Steam tells a signed-in browser which games the account owns. The store never
//! signs in itself: a browser window on Steam's own page does (a small one the store
//! opens, or Crumpet Browser on a TV), and hands back one line: the account's number and
//! the ids of what it owns. That line is all the store keeps. No password, cookie or
//! token reaches the store itself. The sign-in window (`crumpet-fetch-signin`) is a
//! browser, though, and like one it keeps the site's own cookies in its folder, so the
//! person stays signed in there; whoever starts the window chooses that folder and
//! clears it on signing out.

use crumpet_fetch::error::{Error, Result};
use serde::Deserialize;
use std::path::Path;
use std::time::{Duration, Instant};

// What is kept of the account is a record finding knows too (`account`).
pub use crumpet_fetch::account::SteamAccount as Account;

/// Steam's sign-in page. Signed in already, Steam sends the browser on to its store.
pub const SIGN_IN_PAGE: &str = "https://store.steampowered.com/login/?redir=&redir_ssl=1";

/// What Crumpet Browser is asked for, by name. Crumpet Browser decides what the name means; the
/// store cannot ask it for anything else.
pub const HAND_BACK: &str = "steam-library";

/// The most games' times taken from one sign-in: far more than any account has.
pub const MOST_PLAYED: usize = 50_000;

/// The browser said no, in so many words.
pub fn declined(line: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(line)
        .is_ok_and(|v| v.get("declined").and_then(|d| d.as_bool()) == Some(true))
}

/// Read the line a browser handed back. Anything that is not an account number and a
/// list of ids is refused.
pub fn parse(line: &str) -> Option<Account> {
    #[derive(Deserialize)]
    struct Line {
        steamid: String,
        owned: Vec<u32>,
        #[serde(default)]
        played: Vec<serde_json::Value>,
        #[serde(default)]
        wishlist: Option<Vec<serde_json::Value>>,
    }
    let line: Line = serde_json::from_str(line.trim()).ok()?;
    if !(5..=20).contains(&line.steamid.len()) || !line.steamid.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut owned = line.owned;
    owned.sort_unstable();
    owned.dedup();
    // A row that is not three plain numbers is passed over: a sign-in is not
    // refused over one odd line about how long something was played.
    let played: Vec<(u32, u64, u64)> =
        line.played.into_iter().filter_map(|row| serde_json::from_value(row).ok()).take(MOST_PLAYED).collect();
    // As the times: an id that is not a plain number is passed over.
    let wishlist = line.wishlist.map(|ids| {
        ids.iter()
            .filter_map(|id| id.as_u64().filter(|id| *id <= u32::MAX as u64).map(|id| id as u32))
            .take(MOST_PLAYED)
            .collect()
    });
    Some(Account { steamid: line.steamid, owned, played, wishlist })
}

/// What to pass Crumpet Browser so it shows Steam's sign-in page and, with the person's
/// say-so, writes the answer to `to`. A Crumpet Browser too old to know how simply opens
/// the page.
pub fn browser_args(to: &Path) -> Vec<String> {
    vec![
        format!("--hand-back={HAND_BACK}"),
        format!("--hand-back-to={}", to.display()),
        format!("--url={SIGN_IN_PAGE}"),
    ]
}

/// Wait for Crumpet Browser to write its answer. `going` is asked now and then whether to
/// keep waiting.
pub fn await_hand_back(file: &Path, limit: Duration, going: &dyn Fn() -> bool) -> Result<Option<Account>> {
    let started = Instant::now();
    loop {
        if let Ok(text) = std::fs::read_to_string(file) {
            if declined(&text) {
                return Ok(None);
            }
            if let Some(account) = parse(&text) {
                return Ok(Some(account));
            }
            // Something else was written there: not an answer, and not worth waiting on.
            if !text.trim().is_empty() {
                return Err(Error::Parse("Crumpet Browser's answer could not be read.".into()));
            }
        }
        if !going() {
            return Ok(None);
        }
        if started.elapsed() >= limit {
            return Err(Error::Unsupported(
                "Crumpet Browser did not answer. Sharing your Steam library needs a newer Crumpet Browser; update it and try again.".into(),
            ));
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_of_games_only_keeps_the_add_ons_known_before() {
        let before = Account { steamid: "76561198000000001".into(), owned: vec![440, 441, 570], ..Default::default() };
        let games = Account { steamid: "76561198000000001".into(), owned: vec![440, 620], ..Default::default() };
        assert_eq!(games.clone().keeping_what_was_owned(Some(&before)).owned, [440, 441, 570, 620]);
        assert_eq!(games.clone().keeping_what_was_owned(None).owned, [440, 620]);
        let someone_else = Account { steamid: "76561198000000002".into(), ..before };
        assert_eq!(
            games.keeping_what_was_owned(Some(&someone_else)).owned,
            [440, 620],
            "another account's are not kept"
        );
    }

    #[test]
    fn a_handed_back_line_is_read_strictly() {
        let account = parse(r#"{"steamid":"76561198000000001","owned":[570,440,440]}"#).unwrap();
        assert_eq!(account.owned, [440, 570]);
        assert!(account.played.is_empty());
        // With how long each was played, where the browser learnt it. It is not
        // written with the account (the settings hold what is owned, no more).
        let timed = parse(r#"{"steamid":"76561198000000001","owned":[440],"played":[[440,125,1700000000]]}"#).unwrap();
        assert_eq!(timed.played, [(440, 125, 1_700_000_000)]);
        assert!(!serde_json::to_string(&timed).unwrap().contains("played"));
        let odd = parse(r#"{"steamid":"76561198000000001","owned":[440],"played":[[440,"x",1],[1,2],"no",[570,3,4]]}"#);
        assert_eq!(odd.unwrap().played, [(570, 3, 4)], "an odd row is passed over, not the sign-in");
        assert!(account.owns(440) && account.owns_key("570") && !account.owns(10) && !account.owns_key("x"));
        // The wishlist, where it was said; and an odd id in it passed over.
        assert_eq!(account.wishlist, None);
        let wished = parse(r#"{"steamid":"76561198000000001","owned":[],"wishlist":[620,"x",-1,10]}"#).unwrap();
        assert_eq!(wished.wishlist, Some(vec![620, 10]));
        assert!(!serde_json::to_string(&wished).unwrap().contains("wishlist"), "not kept with the account");
        for bad in [
            "",
            "{}",
            r#"{"steamid":"me","owned":[]}"#,
            r#"{"steamid":"76561198000000001"}"#,
            r#"{"steamid":"76561198000000001","owned":["440"]}"#,
            r#"{"steamid":"76561198000000001","owned":[-1]}"#,
        ] {
            assert!(parse(bad).is_none(), "{bad}");
        }
        assert!(declined(r#"{"declined":true}"#) && !declined(r#"{"declined":false}"#) && !declined("no"));
    }

    #[test]
    fn the_browser_is_asked_by_name_and_waited_for() {
        let dir = std::env::temp_dir().join(format!("bilby-steam-account-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("answer.json");
        let _ = std::fs::remove_file(&file);
        let args = browser_args(&file);
        assert_eq!(args[0], "--hand-back=steam-library");
        assert!(args[1].ends_with("answer.json") && args[2].starts_with("--url=https://store.steampowered.com/login/"));

        // Nothing written and told to stop: no account, no error.
        assert_eq!(await_hand_back(&file, Duration::from_secs(5), &|| false).unwrap(), None);
        // Nothing written in time: says what is probably wrong.
        let late = await_hand_back(&file, Duration::ZERO, &|| true).unwrap_err().to_string();
        assert!(late.contains("newer Crumpet Browser"), "{late}");
        std::fs::write(&file, r#"{"declined":true}"#).unwrap();
        assert_eq!(await_hand_back(&file, Duration::from_secs(5), &|| true).unwrap(), None);
        std::fs::write(&file, r#"{"steamid":"76561198000000001","owned":[440]}"#).unwrap();
        assert_eq!(await_hand_back(&file, Duration::from_secs(5), &|| true).unwrap().unwrap().owned, [440]);
        std::fs::write(&file, "<html>").unwrap();
        assert!(await_hand_back(&file, Duration::from_secs(5), &|| true).is_err());
    }
}
