//! What earlier versions kept on the device of the places that are no source any more:
//! the pages of Google Play and their pictures (up to 0.13), and Microsoft's lists of the
//! games of Game Pass (0.12 and 0.13). Their terms do not allow it here, so what an update
//! finds of them in the cache is deleted. (The icons of Google Play's apps go by
//! [`crate::icons::forget_google_plays`], and the names of Game Pass's games in `catalog`.)
//!
//! Neither of the two folders says in a file's name where it came from, so each file has to
//! prove it, and one that does not stays:
//!
//! * A screenshot has a note beside it with the address it was fetched from.
//! * An answer is named after the hash of its address (see [`crate::http::CachedHttp`]). The
//!   addresses that are known in full, those of lists, are looked for by that name. A page of
//!   one app is known by the app's own link in it: the address made of that has to give the
//!   very name the file has. A maker's page that links to Google Play does not.
//! * What Microsoft was asked of many games at once has too many addresses to know, and is
//!   known by how it begins. [As the code that read it went by, and as remembered of that
//!   service: its beginning was not looked at again for this.]
//!
//! Left alone is what cannot be told from what other sources keep: pictures of games from
//! Microsoft's servers, which the Microsoft Store's own pages use too, and Amazon's.

use crate::model::{valid_key, SourceKind};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Where Google Play's pictures were fetched from.
const PLAY_PICTURES: &str = "https://play-lh.googleusercontent.com/"; // (not shown)

/// Its lists that were read, as `/store/apps/category/<name>`.
const PLAY_LISTS: [&str; 50] = [
    "ART_AND_DESIGN",
    "AUTO_AND_VEHICLES",
    "BEAUTY",
    "BOOKS_AND_REFERENCE",
    "BUSINESS",
    "COMICS",
    "COMMUNICATION",
    "DATING",
    "EDUCATION",
    "ENTERTAINMENT",
    "EVENTS",
    "FINANCE",
    "FOOD_AND_DRINK",
    "HEALTH_AND_FITNESS",
    "HOUSE_AND_HOME",
    "LIBRARIES_AND_DEMO",
    "LIFESTYLE",
    "MAPS_AND_NAVIGATION",
    "MEDICAL",
    "MUSIC_AND_AUDIO",
    "NEWS_AND_MAGAZINES",
    "PARENTING",
    "PERSONALIZATION",
    "PHOTOGRAPHY",
    "PRODUCTIVITY",
    "SHOPPING",
    "SOCIAL",
    "SPORTS",
    "TOOLS",
    "TRAVEL_AND_LOCAL",
    "VIDEO_PLAYERS",
    "WEATHER",
    "GAME",
    "GAME_ACTION",
    "GAME_ADVENTURE",
    "GAME_ARCADE",
    "GAME_BOARD",
    "GAME_CARD",
    "GAME_CASINO",
    "GAME_CASUAL",
    "GAME_EDUCATIONAL",
    "GAME_MUSIC",
    "GAME_PUZZLE",
    "GAME_RACING",
    "GAME_ROLE_PLAYING",
    "GAME_SIMULATION",
    "GAME_SPORTS",
    "GAME_STRATEGY",
    "GAME_TRIVIA",
    "GAME_WORD",
];

/// Microsoft's lists of Game Pass's games, by number.
const GAME_PASS_LISTS: [&str; 4] = [
    "609d944c-d395-4c0a-9ea4-e9f39b52c1ad",
    "163cdff5-442e-4957-97f5-1050a3546511",
    "29a81209-df6f-41fd-a528-2ae6b91f719c",
    "f13cf6b4-57e6-4459-89df-6aec18cf0538",
];

/// The most that is read of a page, and how many apps' links in it are tried.
const MOST_READ: u64 = 4 * 1024 * 1024;
const MOST_LINKS: usize = 100;

/// Delete it, from the cache folder of whoever uses this library. It looks into thousands
/// of files after a while, so it is not for the thread that draws. Done at every start: one
/// that could not be deleted goes the next time.
pub(crate) fn forget(cache: &Path) {
    forget_answers(&cache.join("http"));
    let screenshots = cache.join("screenshots");
    // (Those from before there were notes are all dropped, as when one is next fetched.)
    crate::screenshots::forget_old_keys(&screenshots);
    forget_screenshots(&screenshots);
}

/// The files (no folders, no links) in `dir`, by name. None where it cannot be read.
fn files(dir: &Path) -> impl Iterator<Item = String> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| entry.file_name().into_string().ok())
}

fn forget_screenshots(dir: &Path) {
    for name in files(dir) {
        // (`.none` holds the address of one that could not be had.)
        let Some(key) = name.strip_suffix(".from").or_else(|| name.strip_suffix(".none")) else { continue };
        if !key.starts_with(crate::screenshots::SHOT) || !beginning(&dir.join(&name), 256).starts_with(PLAY_PICTURES) {
            continue;
        }
        // The note last: without it, a picture left behind would never be known again.
        let gone = ["png", "jpg", "download"].iter().all(|ending| {
            let file = dir.join(format!("{key}.{ending}"));
            std::fs::remove_file(&file).is_ok() || !file.exists()
        });
        if gone {
            let _ = std::fs::remove_file(dir.join(&name));
        }
    }
}

fn forget_answers(dir: &Path) {
    let answers: Vec<(String, Name)> = files(dir).filter_map(|file| named(&file).map(|name| (file, name))).collect();
    if answers.is_empty() {
        return;
    }
    let countries = countries();
    let lists = lists(&countries);
    for (file, name) in answers {
        let file = dir.join(file);
        if lists.contains(&name) || theirs(&file, &name, &countries) {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// The first half of an address's hash, which is what an answer's file is named after.
type Name = [u8; 16];

fn name_of(address: &str) -> Name {
    let mut name = Name::default();
    name.copy_from_slice(&Sha256::digest(address.as_bytes())[..16]);
    name
}

/// The same read from a file's name; nothing where that is not an answer's (or, `.part`,
/// that of one cut short while it was written).
fn named(file: &str) -> Option<Name> {
    let stem = file.strip_suffix(".json").or_else(|| file.strip_suffix(".part"))?;
    if stem.len() != 32 || !stem.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut name = Name::default();
    for (at, byte) in name.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&stem[at * 2..at * 2 + 2], 16).ok()?;
    }
    Some(name)
}

/// Every two letters a country could be: which one was set at the time is not known.
fn countries() -> Vec<String> {
    let letters = || 'A'..='Z';
    letters().flat_map(|a| letters().map(move |b| format!("{a}{b}"))).collect()
}

/// The names of the answers whose addresses are known in full, in every country.
fn lists(countries: &[String]) -> HashSet<Name> {
    let mut names = HashSet::new();
    for country in countries {
        names.extend(PLAY_LISTS.iter().map(|list| {
            name_of(&format!("https://play.google.com/store/apps/category/{list}?hl=en&gl={country}"))
            // (not shown)
        }));
        names.extend(GAME_PASS_LISTS.iter().map(|list| {
            name_of(&format!("https://catalog.gamepass.com/sigls/v2?id={list}&language=en-us&market={country}"))
            // (not shown)
        }));
    }
    names
}

/// Is this answer an app's page on Google Play, or what Microsoft said of the games on a list?
fn theirs(file: &Path, name: &Name, countries: &[String]) -> bool {
    let start = beginning(file, 4096);
    let start = start.trim_start();
    if start.starts_with('{') {
        return start.contains("\"BigIds\":[")
            || (start.contains("\"Products\":[") && start.contains("\"LocalizedProperties\":["));
    }
    // Only a page is read whole: most answers are not.
    start.starts_with('<')
        && linked(&beginning(file, MOST_READ)).iter().any(|package| {
            countries.iter().any(|country| {
                let address = format!("https://play.google.com/store/apps/details?id={package}&hl=en&gl={country}"); // (not shown)
                name_of(&address) == *name
            })
        })
}

/// The apps on Google Play that a page links to, as `/store/apps/details?id=<package>` or
/// with more between, and in its structured data with the sign written as `\u003d`.
fn linked(page: &str) -> Vec<&str> {
    let mut found: Vec<&str> = Vec::new();
    for rest in page.split("/store/apps/details").skip(1) {
        let address = rest.split(['"', '\'', '<', ' ', '\n']).next().unwrap_or_default();
        let Some((_, after)) = address.split_once("id=").or_else(|| address.split_once("id\\u003d")) else { continue };
        let package = after.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '_')).next();
        let Some(package) = package.filter(|package| valid_key(SourceKind::GooglePlay, package)) else { continue };
        if !found.contains(&package) {
            found.push(package);
        }
        if found.len() == MOST_LINKS {
            break;
        }
    }
    found
}

/// The first `most` bytes of a file as text; nothing where it cannot be read.
fn beginning(file: &Path, most: u64) -> String {
    let mut bytes = Vec::new();
    let _ = File::open(file).and_then(|file| file.take(most).read_to_end(&mut bytes));
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests;
