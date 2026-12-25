//! An Amazon account the person signed in to for its games: what its sign-in page ends
//! with, what is kept in the system's keyring, and what the account owns.
//!
//! Amazon has no way for other apps to read a person's games. Nile, an open program
//! (GPL-3.0) that Heroic uses too, speaks to Amazon as the Amazon Games app does, and is
//! run as a program of its own by `crumpet-fetch-install`'s `nile`. Here is what is asked
//! of the sign-in page, what is read of Nile's answers, and what is kept. It is use on
//! tolerance, not by agreement, and can stop working whenever Amazon changes something.
//!
//! To Amazon this device becomes one of the account's own ("Amazon Games" on a list of
//! devices in the account), and signing out takes it off that list again.
//!
//! **What is kept can do more than list games**: it is the kind of key Amazon's own apps
//! have. So it goes from the keyring to Nile and nowhere else, and only the lasting half of
//! it is kept: the half that works for an hour is asked for anew each time.
//!
//! [Nile 1.2.0's own source was read for this, and that version run here with a made-up
//! account, on 2026-12-24: it takes over what [`for_nile`] writes, and what it wrote is
//! read back by [`from_nile`]. A real sign-in has not been tried.]

use crumpet_fetch::account::{amazon_key_ok, AmazonGame, AMAZON_PRODUCT};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::parental::{age_of_rating, Rating};
use serde_json::{json, Value};
use std::sync::Mutex;

/// What Crumpet Browser is asked for, by name, to sign the person in to Amazon on a TV
/// (see `gog_account::HAND_BACK`).
pub const HAND_BACK: &str = "amazon-sign-in"; // (not shown)

/// What to pass Crumpet Browser for that, the answer to be written to `to`. Waited for as
/// GOG's is (`gog_account::await_hand_back`).
pub fn browser_args(to: &std::path::Path) -> Vec<String> {
    vec![format!("--hand-back={HAND_BACK}"), format!("--hand-back-to={}", to.display())]
}

/// What a sign-in ends with. Whoever showed the page made up `serial`, this device's number
/// at Amazon, and `verifier`, without which the one-time code is worth nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedIn {
    pub code: String,
    pub verifier: String,
    pub serial: String,
}

/// The line the sign-in window or Crumpet Browser handed back. Each part becomes a word on
/// a command line, so none may look like anything else there.
pub fn signed_in(line: &str) -> Option<SignedIn> {
    let said: Value = serde_json::from_str(line.trim()).ok()?;
    let part = |name: &str, longest: usize| {
        let text = said.get(name)?.as_str()?;
        let plain = text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        ((8..=longest).contains(&text.len()) && plain && !text.starts_with('-')).then(|| text.to_string())
    };
    Some(SignedIn { code: part("code", 400)?, verifier: part("verifier", 128)?, serial: part("serial", 64)? })
}

/// What Amazon's page calls this device, from its number: the number and the kind of
/// device the Amazon Games app is, in hexadecimal.
pub fn client_id(serial: &str) -> String {
    crumpet_fetch::http::hex(format!("{serial}#A2UMVHOX7UP4V7").as_bytes()) // (not shown)
}

/// The names the parts of a kept sign-in go by.
const PARTS: [&str; 4] = ["key", "serial", "user", "name"]; // (not shown)

/// What is kept, from what Nile wrote of a sign-in.
fn kept_of(said: &Value) -> Option<String> {
    let (tokens, more) = (&said["tokens"]["bearer"], &said["extensions"]);
    let parts = [
        &tokens["refresh_token"],
        &more["device_info"]["device_serial_number"],
        &more["customer_info"]["user_id"],
        &more["customer_info"]["given_name"],
    ];
    let mut kept = serde_json::Map::new();
    for (name, value) in PARTS.iter().zip(parts) {
        let text = value.as_str().unwrap_or_default();
        // (An account can be without a name.)
        if text.is_empty() && *name != "name" {
            return None;
        }
        kept.insert(name.to_string(), text.into());
    }
    Some(Value::Object(kept).to_string())
}

/// A kept sign-in as Nile takes it over, in a file called `user.json`. The key of an hour is
/// left empty and long past, so that Nile asks for one.
pub fn for_nile(kept: &str) -> Option<String> {
    let said: Value = serde_json::from_str(kept).ok()?;
    let part = |name: &str| said.get(name).and_then(Value::as_str);
    let [key, serial, user, name] = PARTS.map(part);
    Some(
        json!({
            "tokens": { "bearer": { "access_token": "", "refresh_token": key?, "expires_in": "1" } },
            "extensions": {
                "device_info": { "device_serial_number": serial? },
                "customer_info": { "given_name": name?, "user_id": user? },
            },
            "NILE": { "token_obtain_time": 1 },
        })
        .to_string(),
    )
}

/// What is kept, from the files Nile wrote when it signed in: `current` says who, and the
/// name of the other, `<store_name>.enc`, which is AES in blocks chained to one another,
/// under a key made of that same number. (It hides nothing from anyone who has both.)
pub fn from_nile(current: &str, stored: &[u8]) -> Option<String> {
    use aes_gcm::aes::cipher::{BlockCipherDecrypt, KeyInit};
    use sha2::Digest;
    let user = user_in(current)?;
    let cipher = aes_gcm::aes::Aes256::new_from_slice(&sha2::Sha256::digest(user.as_bytes())).ok()?;
    let open = |block: &[u8]| -> Option<[u8; 16]> {
        let mut block: [u8; 16] = block.try_into().ok()?;
        cipher.decrypt_block((&mut block).into());
        Some(block)
    };
    if stored.len() < 32 || !stored.len().is_multiple_of(16) {
        return None;
    }
    let mut before = open(&stored[..16])?;
    let mut text = Vec::with_capacity(stored.len());
    for block in stored[16..].chunks(16) {
        text.extend(open(block)?.iter().zip(before).map(|(a, b)| a ^ b));
        before = block.try_into().ok()?;
    }
    // The last byte says how many were added to fill the last block.
    let added = usize::from(*text.last()?);
    if !(1..=16).contains(&added) {
        return None;
    }
    text.truncate(text.len() - added);
    kept_of(&serde_json::from_slice(&text).ok()?)
}

fn user_in(current: &str) -> Option<String> {
    let said: Value = serde_json::from_str(current).ok()?;
    said.get("user_id")?.as_str().filter(|user| !user.is_empty()).map(str::to_string)
}

/// What Nile calls the file it keeps a sign-in in, from its `current_user.json`.
pub fn store_name(current: &str) -> Option<String> {
    use md5::Digest;
    Some(format!("{}.enc", crumpet_fetch::http::hex(&md5::Md5::digest(user_in(current)?.as_bytes()))))
    // (not shown)
}

/// The name the account shows, from what is kept.
pub fn name_in(kept: &str) -> String {
    let said: Value = serde_json::from_str(kept).unwrap_or_default();
    said["name"].as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(80).collect()
}

/// Lent to an install, which is given the file to install and little else (as
/// `gog_account::lend` does for GOG). Amazon's lasting key stays the same as it is used.
static LENT: Mutex<Option<String>> = Mutex::new(None);

pub fn lend(kept: String) {
    *LENT.lock().unwrap() = Some(kept);
}

pub fn take_back() {
    *LENT.lock().unwrap() = None;
}

pub fn lent() -> Option<String> {
    LENT.lock().unwrap().clone()
}

/// What the account owns, from Nile's `library.json`. One whose name could not be a file's
/// is left out, and so is one Amazon gives no title.
pub fn owned(library: &str) -> Result<Vec<AmazonGame>> {
    let unreadable = || Error::Parse("Nile's answer could not be read.".into());
    let all: Vec<Value> = serde_json::from_str(library).map_err(|_| unreadable())?;
    let text = |value: &Value, longest: usize| -> String {
        value.as_str().unwrap_or_default().trim().chars().take(longest).collect()
    };
    let address = |value: &Value| {
        let url = value.as_str().unwrap_or_default();
        if url.starts_with("https://") {
            url.to_string()
        } else {
            String::new()
        }
    };
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let mut games: Vec<AmazonGame> = all
        .iter()
        .filter_map(|one| {
            let product = &one["product"];
            let (more, details) = (&product["productDetail"], &product["productDetail"]["details"]);
            let released: String = text(&details["releaseDate"], 10);
            let pictures = list(&details["screenshots"]);
            let game = AmazonGame {
                key: product["id"].as_str()?.strip_prefix(AMAZON_PRODUCT)?.to_string(),
                title: text(&product["title"], 200),
                about: text(&details["shortDescription"], 4000),
                maker: [&details["developer"], &details["publisher"]]
                    .iter()
                    .map(|name| text(name, 120))
                    .find(|name| !name.is_empty())
                    .unwrap_or_default(),
                genres: list(&details["genres"]).iter().map(|genre| text(genre, 40)).take(8).collect(),
                released: crumpet_fetch::model::days_since(&released, crumpet_fetch::library::now_unix())
                    .map(|_| released)
                    .unwrap_or_default(),
                icon: address(&more["iconUrl"]),
                wide: [&details["backgroundUrl1"], &details["backgroundUrl2"]]
                    .iter()
                    .map(|url| address(url))
                    .find(|url| !url.is_empty())
                    .unwrap_or_default(),
                pictures: pictures.iter().map(address).filter(|url| !url.is_empty()).take(8).collect(),
                ratings: [("ESRB", "esrbRating"), ("PEGI", "pegiRating"), ("USK", "uskRating")]
                    .into_iter()
                    .filter_map(|(board, said)| rating(board, &details[said]))
                    .collect(),
            };
            (amazon_key_ok(&game.key) && !game.title.is_empty()).then_some(game)
        })
        .collect();
    games.sort_by(|a, b| a.key.cmp(&b.key));
    games.dedup_by(|a, b| a.key == b.key);
    Ok(games)
}

/// What a board says of a game: "Teen" and "PEGI 12", or "EVERYONE_10_PLUS" and 12. None for
/// what names no age ("Unrated", "RATING_PENDING").
/// [Both ways of writing are from other programs that read this list, luducat and Irori, on
/// 2026-12-24: none was seen here, for want of an account.]
fn rating(board: &str, said: &Value) -> Option<Rating> {
    let number = || said.as_f64().filter(|age| *age >= 0.0).map(|age| (age as i64).to_string());
    let said = said.as_str().map(str::to_string).or_else(number)?;
    // (The number alone, of "PEGI 12" and of "16.0"; what is below nought is no age.)
    let digits: String = match said.trim().starts_with('-') {
        true => String::new(),
        false => said.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect(),
    };
    let words = said.to_ascii_lowercase().replace(['_', '-'], " ");
    let age = match digits.parse::<i32>() {
        Ok(age) => age,
        Err(_) if board == "ESRB" => match words.trim() {
            "early childhood" => 3, // (not shown)
            "everyone" => 6,
            "teen" => 13,
            "mature" => 17,
            "adults only" => 18, // (not shown)
            letter => age_of_rating(1, letter)?.into(),
        },
        Err(_) => return None,
    };
    (0..=21).contains(&age).then(|| Rating { board: board.to_string(), age })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_ins_answer_is_plain_words_or_nothing() {
        let line = r#"{"code":"ANabcdefgh","verifier":"bFAbZImdqJ_K-BQZ","serial":"0A1B2C3D4E5F"}"#;
        let said = signed_in(line).unwrap();
        assert_eq!((said.code.as_str(), said.serial.as_str()), ("ANabcdefgh", "0A1B2C3D4E5F"));
        for no in [
            "",
            r#"{"code":"ANabcdefgh"}"#,
            r#"{"code":"--config x","verifier":"bFAbZImdqJ","serial":"0A1B2C3D4E5F"}"#,
            r#"{"code":"--helpful","verifier":"bFAbZImdqJ","serial":"0A1B2C3D4E5F"}"#,
        ] {
            assert_eq!(signed_in(no), None, "{no}");
        }
        assert_eq!(client_id("0A"), "3041234132554d56484f58375550345637");
    }

    /// What Nile 1.2.0 itself wrote when it was given [`for_nile`]'s file for a made-up account.
    const CURRENT: &str = r#"{"name": "Ada", "user_id": "amzn1.account.MADEUP"}"#;

    #[test]
    fn what_is_kept_goes_to_nile_and_comes_back() {
        let kept = r#"{"key":"Atnr|made-up","name":"Ada","serial":"0A1B","user":"amzn1.account.MADEUP"}"#;
        assert_eq!(store_name(CURRENT).as_deref(), Some("1bca8290dd2b1dd9d106a71c91a04892.enc"));
        let stored = include_bytes!("../tests/fixtures/nile-1.2.0.enc");
        assert_eq!(from_nile(CURRENT, stored).as_deref(), Some(kept));
        let written: Value = serde_json::from_str(&for_nile(kept).unwrap()).unwrap();
        assert_eq!(kept_of(&written).as_deref(), Some(kept));
        assert_eq!(name_in(kept), "Ada");
        // Cut short, or someone else's.
        assert_eq!(from_nile(CURRENT, &stored[..40]), None);
        assert_eq!(from_nile(r#"{"user_id":"other"}"#, stored), None);
        assert_eq!(for_nile("{}"), None);
    }

    #[test]
    fn what_is_owned_is_read_from_niles_library() {
        let library = r#"[
          {"id":"e1","product":{"id":"amzn1.adg.product.0a1b-2c","title":"Tidewater","sku":"S","productDetail":{
            "iconUrl":"https://m.example.com/i.png","details":{"shortDescription":"Boats.","developer":"","publisher":"Tarn",
            "genres":["Strategy"],"esrbRating":"Teen","pegiRating":"PEGI 12","uskRating":"Unrated","releaseDate":"2019-03-04T00:00:00Z","backgroundUrl2":"https://m.example.com/w.jpg",
            "screenshots":["https://m.example.com/1.jpg","javascript:x"]}}}},
          {"id":"e2","product":{"id":"amzn1.adg.product.0a1b-2c","title":"Tidewater"}},
          {"id":"e3","product":{"id":"amzn1.adg.product.no-name"}},
          {"id":"e4","product":{"id":"../x","title":"Not a file"}},
          7]"#;
        let games = owned(library).unwrap();
        assert_eq!(games.len(), 1);
        let game = &games[0];
        assert_eq!((game.key.as_str(), game.maker.as_str(), game.released.as_str()), ("0a1b-2c", "Tarn", "2019-03-04"));
        assert_eq!((game.wide.as_str(), game.pictures.len()), ("https://m.example.com/w.jpg", 1));
        let rated: Vec<_> = game.ratings.iter().map(|said| (said.board.as_str(), said.age)).collect();
        assert_eq!(rated, [("ESRB", 13), ("PEGI", 12)]);
        let read = |board: &str, said: Value| rating(board, &said).map(|said| said.age);
        assert_eq!(read("ESRB", json!("EVERYONE_10_PLUS")), Some(10));
        assert_eq!(read("ESRB", json!("Mature 17+")), Some(17));
        assert_eq!(read("ESRB", json!("ADULTS_ONLY")), Some(18));
        assert_eq!((read("ESRB", json!("M")), read("ESRB", json!("Early Childhood"))), (Some(17), Some(3)));
        assert_eq!((read("PEGI", json!(16.0)), read("PEGI", json!(-1))), (Some(16), None));
        assert_eq!((read("PEGI", json!("16.0")), read("PEGI", json!("-1"))), (Some(16), None));
        assert_eq!((read("PEGI", json!(16)), read("USK", json!("USK_6"))), (Some(16), Some(6)));
        assert_eq!((read("ESRB", json!("RATING_PENDING")), read("PEGI", Value::Null)), (None, None));
        assert!(owned("Traceback (most recent call last):").is_err());
    }
}
