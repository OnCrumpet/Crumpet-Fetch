//! What is noted about the person's Steam Web API key, beside the settings that every
//! Crumpet app shares: never the key itself, which is in the keyring
//! (`secrets::STEAM_KEY`).
//!
//! A key a Crumpet app had Steam make is the app's to take away again when the person
//! removes it or signs out. That is asked in the sign-in window (`steam-key-revoke`), and
//! may not get through; so it is noted first, with whose key it is: whoever signs in
//! next may have a key of their own, made for something else, which is not to be touched.

use crumpet_fetch::error::Result;
use std::path::{Path, PathBuf};

/// A key that is kept: whether a Crumpet app had Steam make it, and whose it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub made: bool,
    /// The account's number, "" where an old note does not say.
    pub account: String,
}

fn marker(config: &Path) -> PathBuf {
    config.join("steam-key") // (not shown)
}

fn owed_note(config: &Path) -> PathBuf {
    config.join("steam-key-revoke-owed") // (not shown)
}

/// Note that this account's key is kept now.
pub fn keep(config: &Path, account: &str, made: bool) -> Result<()> {
    let how = if made { "made" } else { "read" }; // (not shown)
    crumpet_fetch::library::write_private(&marker(config), format!("{how} {account}").as_bytes())
}

/// What is noted of the key that is kept, if one is.
pub fn kept(config: &Path) -> Option<Kept> {
    let said = std::fs::read_to_string(marker(config)).ok()?;
    // (Earlier versions wrote it so that others on this computer could read it.)
    crumpet_fetch::library::keep_private(&marker(config));
    let account = said.split_whitespace().nth(1).unwrap_or_default().to_string();
    Some(Kept { made: said.starts_with("made"), account }) // (not shown)
}

/// The key is kept no more. One that a Crumpet app had Steam make is now to be taken
/// away there: noted, and said (`true`), for whoever can ask Steam to do so.
pub fn forget(config: &Path) -> bool {
    let made = kept(config).filter(|key| key.made);
    if let Some(key) = &made {
        let _ = crumpet_fetch::library::write_private(&owed_note(config), key.account.as_bytes());
    }
    let _ = std::fs::remove_file(marker(config));
    made.is_some()
}

/// Steam said the key is gone, or the person has been told to remove it themselves.
pub fn settled(config: &Path) {
    let _ = std::fs::remove_file(owed_note(config));
}

/// The session that key was to be taken away with is going: the person is told instead. (It
/// is no longer said whose it is, so whoever signs in next is not asked for theirs.)
pub fn no_session_for_it(config: &Path) {
    if owed_note(config).exists() {
        let _ = crumpet_fetch::library::write_private(&owed_note(config), b"");
    }
}

/// What to do about a key that is still to be taken away on Steam.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owed {
    /// Nothing is owed.
    Nothing,
    /// The window is signed in as that account: ask Steam there.
    Ask,
    /// It cannot be asked, or not without touching somebody else's key: tell the person
    /// it may still be there and that they can remove it on Steam's own page. Then
    /// [`settled`].
    Tell,
}

/// What is owed now. `signed_in` is the number of the Steam account that is signed in,
/// and `session` whether the sign-in window still holds a session (`window::session_kept`).
pub fn owed(config: &Path, signed_in: Option<&str>, session: bool) -> Owed {
    let Ok(whose) = std::fs::read_to_string(owed_note(config)) else { return Owed::Nothing };
    let whose = whose.trim();
    // The same account has a key again, and Steam gives each only one: it is that one.
    if !whose.is_empty() && kept(config).is_some_and(|key| key.account == whose) {
        settled(config);
        return Owed::Nothing;
    }
    // Nobody signed in, and a session: closed in the middle of signing out.
    let same = signed_in.is_none_or(|account| account == whose);
    match session && same && !whose.is_empty() {
        true => Owed::Ask,
        false => Owed::Tell,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_to_take_away_is_asked_for_as_its_own_account_only() {
        let config = std::env::temp_dir().join(format!("crumpet-steam-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&config);
        assert_eq!((kept(&config), owed(&config, Some("1"), true)), (None, Owed::Nothing));

        // One the person had before is theirs: forgotten here, and left on Steam.
        keep(&config, "1", false).unwrap();
        assert_eq!(kept(&config), Some(Kept { made: false, account: "1".into() }));
        assert!(!forget(&config));
        assert_eq!((kept(&config), owed(&config, Some("1"), true)), (None, Owed::Nothing));

        keep(&config, "1", true).unwrap();
        assert!(forget(&config));
        assert_eq!(owed(&config, Some("1"), true), Owed::Ask);
        assert_eq!(owed(&config, None, true), Owed::Ask, "closed while signing out");
        assert_eq!(owed(&config, Some("2"), true), Owed::Tell, "not the key of whoever signed in since");
        assert_eq!(owed(&config, None, false), Owed::Tell, "nothing left to ask with");
        // The account has one again: that is not the one to take away.
        keep(&config, "1", true).unwrap();
        assert_eq!(owed(&config, Some("1"), true), Owed::Nothing);
        assert_eq!(owed(&config, Some("1"), true), Owed::Nothing);

        // A note from an earlier version does not say whose it is.
        std::fs::remove_file(marker(&config)).unwrap();
        std::fs::write(owed_note(&config), "").unwrap();
        assert_eq!(owed(&config, Some("1"), true), Owed::Tell);
        settled(&config);
        assert_eq!(owed(&config, Some("1"), true), Owed::Nothing);
        let _ = std::fs::remove_dir_all(&config);
    }
}
