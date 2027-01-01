//! FreeToGame: a website's list of a few hundred games for Windows and for the browser that
//! cost nothing to play, most of them online games.
//!
//! The list is asked for once a day, whole, and searched here: the words a person looks for
//! are sent to nobody. The pictures come from FreeToGame too, each as its game is shown, so
//! the website can tell which games a device showed. No game is downloaded from it. A game's button opens its page at
//! FreeToGame, from where the person goes on to its makers.
//!
//! What it asks for ("Free for personal and commercial use; attribution to FreeToGame
//! required with an active hyperlink", freetogame.com/api-doc, read 2026-12-29) is that
//! page: every game's `homepage` and button lead to it, and its description ends in a link.
//!
//! Its entries name no store and no number at one, so a game is never said to be the same
//! as Steam's or Epic's of that name (see `merge::likeness`). Its own links to the makers
//! (`/open/...`) are left out: they can lead by way of another company's address, and nothing
//! in the list says where they end.
//! [Of the two tried on 2026-12-29, one led straight to the makers and one to a short link of
//! another site's.]

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{valid_key, AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{FormFactor, Os, Platform};
use crate::shelves::Shelf;
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

const SITE: &str = "https://www.freetogame.com/"; // (not shown)
const LIST: &str = "https://www.freetogame.com/api/games"; // (not shown)

/// How long a list is used before it is asked for again. (Its own answer says the same.)
const FRESH: Duration = Duration::from_secs(24 * 60 * 60);
/// How long it is left alone after it did not answer.
const AGAIN: Duration = Duration::from_secs(10 * 60);
/// The most that is read of an answer, and kept of what is in it: some twenty and ten times
/// what the list was on 2026-12-29 (196 kB, 420 games).
const MOST_BYTES: u64 = 4 << 20;
const MOST_GAMES: usize = 5_000;

const NEW: Shelf = Shelf { key: "new", title: "New free-to-play games", per: 40, first: 1 };
const BROWSER: Shelf = Shelf { key: "browser", title: "Free games to play in the browser", per: 40, first: 1 };

/// A game as the list has it. Only these are read; the rest may change as it likes.
#[derive(Deserialize)]
struct Entry {
    id: u64,
    title: String,
    #[serde(default, deserialize_with = "super::or_nothing")]
    thumbnail: String,
    #[serde(default, deserialize_with = "super::or_nothing")]
    short_description: String,
    #[serde(default, deserialize_with = "super::or_nothing")]
    genre: String,
    platform: String,
    #[serde(default, deserialize_with = "super::or_nothing")]
    publisher: String,
    #[serde(default, deserialize_with = "super::or_nothing")]
    developer: String,
    #[serde(default, deserialize_with = "super::or_nothing")]
    release_date: String,
    freetogame_profile_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Game {
    id: String,
    name: String,
    /// Its page at FreeToGame.
    page: String,
    about: String,
    genre: String,
    maker: String,
    /// `YYYY-MM-DD`, or empty.
    released: String,
    picture: Option<String>,
    windows: bool,
    browser: bool,
}

/// What was last read, and until when it will do. `None`: it could not be had.
struct Last {
    until: Instant,
    games: Option<Arc<Vec<Game>>>,
}

pub struct FreeToGame {
    http: Arc<dyn Http>,
    os: Os,
    /// Where the list is kept.
    kept: Option<PathBuf>,
    /// Held while the list is asked for, so that two searches at once ask once.
    last: Mutex<Option<Last>>,
}

/// Is this the address of a page of a game at FreeToGame? One word after the site's name:
/// never one of its own links that lead elsewhere (`/open/...`).
pub fn page_ok(url: &str) -> bool {
    url.strip_prefix(SITE).is_some_and(|word| {
        (1..=120).contains(&word.len())
            && word.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
    })
}

/// A picture of its own, and nobody else's.
fn picture(url: &str) -> Option<String> {
    let path = url.strip_prefix(SITE)?.strip_prefix("g/")?;
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/');
    (path.len() <= 200 && path.chars().all(plain) && !path.contains("..")).then(|| url.to_string())
}

/// A text of the list as one line, and no longer than it has any need to be.
fn line(text: &str, most: usize) -> String {
    let words: Vec<&str> =
        text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|word| !word.is_empty()).collect();
    words.join(" ").chars().take(most).collect()
}

/// A day as the list writes it, and nothing else that may stand there ("2015-00-00").
fn day(text: &str) -> String {
    let part = |range: std::ops::Range<usize>| text.get(range).and_then(|number| number.parse::<u32>().ok());
    let fits = text.len() == 10
        && text.bytes().enumerate().all(|(at, b)| if matches!(at, 4 | 7) { b == b'-' } else { b.is_ascii_digit() })
        && part(5..7).is_some_and(|month| (1..=12).contains(&month))
        && part(8..10).is_some_and(|day| (1..=31).contains(&day));
    if fits {
        text.to_string()
    } else {
        String::new()
    }
}

impl Entry {
    /// `None` for one that cannot be shown: without a name, a page to credit, or a system.
    fn read(self) -> Option<Game> {
        let id = self.id.to_string();
        let name = line(&self.title, 120);
        let platform = self.platform.to_lowercase();
        let (windows, browser) = (platform.contains("windows"), platform.contains("browser"));
        if name.is_empty()
            || !valid_key(SourceKind::FreeToGame, &id)
            || !page_ok(&self.freetogame_profile_url)
            || !(windows || browser)
        {
            return None;
        }
        let maker = Some(line(&self.developer, 120)).filter(|name| !name.is_empty());
        Some(Game {
            id,
            name,
            page: self.freetogame_profile_url,
            about: line(&self.short_description, 600),
            genre: line(&self.genre, 60),
            maker: maker.unwrap_or_else(|| line(&self.publisher, 120)),
            released: day(&self.release_date),
            picture: picture(&self.thumbnail),
            windows,
            browser,
        })
    }
}

/// The games in an answer. `None` where it is not the list at all, or has none.
fn read(text: &str) -> Option<Vec<Game>> {
    #[derive(Deserialize)]
    struct Answer(#[serde(deserialize_with = "super::each")] Vec<Entry>);
    let Answer(entries) = serde_json::from_str(text).ok()?;
    let mut seen = std::collections::HashSet::new();
    let games: Vec<Game> = entries
        .into_iter()
        .filter_map(Entry::read)
        .filter(|game| seen.insert(game.id.clone()))
        .take(MOST_GAMES)
        .collect();
    (!games.is_empty()).then_some(games)
}

/// The kind of game a genre of theirs is. Those everybody has are where every source's are.
fn kind_of(genre: &str) -> Option<&'static str> {
    match genre.to_lowercase().as_str() {
        "mmorpg" | "mmoarpg" | "arpg" | "action rpg" | "dungeon crawler" => Some("rpg"), // (not shown)
        "battle royale" => Some("shooter"),                                              // (not shown)
        _ => crate::categories::map::game_kind(genre),
    }
}

/// Is one of these words the genre, or in it?
fn is_of(genre: &str, words: &[&str]) -> bool {
    genre.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|word| words.contains(&word))
}

/// Genres for adults, and of gambling.
/// [The list had neither on 2026-12-29.]
const ADULT: &[&str] = &["adult", "adults", "erotic", "hentai", "nsfw", "sexual"]; // (not shown)
const GAMBLING: &[&str] = &["betting", "casino", "gambling", "lottery", "poker", "slot", "slots"]; // (not shown)

impl Game {
    fn shown(&self) -> AppSummary {
        let mut app = AppSummary::new(AppId::new(SourceKind::FreeToGame, self.id.clone()), self.name.clone());
        app.author = self.maker.clone();
        app.summary = self.about.clone();
        app.homepage = self.page.clone();
        app.icon_url = self.picture.clone();
        app.categories = vec!["games"];
        app.game_kind = kind_of(&self.genre);
        app.price = Some("Free".to_string()); // (not shown)
        app.adult = is_of(&self.genre, ADULT);
        app.restricted = is_of(&self.genre, GAMBLING)
            || crate::parental::speaks_of_adult_things([self.name.as_str(), &self.about, &self.genre]);
        app
    }
}

impl FreeToGame {
    pub fn new(http: Arc<dyn Http>, platform: &Platform) -> FreeToGame {
        FreeToGame { http, os: platform.os, kept: None, last: Mutex::new(None) }
    }

    pub fn kept_in(mut self, file: PathBuf) -> FreeToGame {
        self.kept = Some(file);
        self
    }

    /// The list: as read today, else as it answers now, else as it last was.
    fn games(&self) -> Result<Arc<Vec<Game>>> {
        let mut last = self.last.lock().unwrap_or_else(|gone| gone.into_inner());
        if last.as_ref().is_none_or(|last| last.until <= Instant::now()) {
            *last = Some(self.read_again());
        }
        last.as_ref()
            .and_then(|last| last.games.clone())
            .ok_or_else(|| Error::Network(format!("{LIST} gave no list of games")))
        // (not shown)
    }

    fn read_again(&self) -> Last {
        let from_file = || {
            let file = self.kept.as_deref()?;
            let about = std::fs::metadata(file).ok().filter(|about| about.len() <= MOST_BYTES)?;
            // (One from the future, by a clock that was put right since, is of no known age.)
            let age = about.modified().ok().and_then(|then| SystemTime::now().duration_since(then).ok());
            Some((age.unwrap_or(FRESH), read(&std::fs::read_to_string(file).ok()?)?))
        };
        let kept = from_file();
        let last = |lasts: Duration, games: Option<Vec<Game>>| Last {
            until: Instant::now() + lasts,
            games: games.map(Arc::new),
        };
        if let Some((age, _)) = kept.as_ref().filter(|(age, _)| *age < FRESH) {
            return last(FRESH - *age, kept.map(|(_, games)| games));
        }
        let on_site = |url: &str| url.starts_with(SITE);
        let text = self.http.get_only_now(LIST, &on_site, MOST_BYTES).ok().and_then(|all| String::from_utf8(all).ok());
        match text.as_deref().and_then(|text| Some((text, read(text)?))) {
            Some((text, games)) => {
                if let Some(file) = &self.kept {
                    let _ = crate::published::keep(file, text);
                }
                last(FRESH, Some(games))
            }
            None => last(AGAIN, kept.map(|(_, games)| games)),
        }
    }

    /// Those that can be played on this device: a game for Windows on Windows only.
    /// [Whether one runs through Proton is not known here: they have no number at Steam.]
    fn here(&self, game: &Game) -> bool {
        game.browser || self.os == Os::Windows
    }

    fn find(&self, key: &str) -> Result<Game> {
        let found = self.games()?.iter().find(|game| game.id == key).cloned();
        found.ok_or_else(|| Error::NotFound("This game is no longer on FreeToGame's list.".to_string()))
    }
}

impl Source for FreeToGame {
    fn kind(&self) -> SourceKind {
        SourceKind::FreeToGame
    }

    /// Computers: its browser games are made for a mouse and a keyboard.
    fn available_on(&self, platform: &Platform) -> bool {
        matches!(platform.os, Os::Windows | Os::Linux | Os::MacOs) && platform.form_factor == FormFactor::Desktop
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        self.search_in_full(query, limit).map(|(hits, _)| hits)
    }

    /// (Quiet where the list could not be had: the person can do nothing about it.)
    fn search_in_full(&self, query: &str, limit: usize) -> Result<(Vec<AppSummary>, bool)> {
        let query = super::searched(query);
        let words: Vec<&str> = query.split_whitespace().collect();
        if words.concat().chars().count() < 2 {
            return Ok((Vec::new(), true));
        }
        let Ok(games) = self.games() else { return Ok((Vec::new(), false)) };
        let named = |game: &&Game| {
            let name = super::searched(&game.name);
            words.iter().all(|word| name.contains(word))
        };
        let hits = games.iter().filter(|game| self.here(game)).filter(named).take(limit.max(1));
        Ok((hits.map(Game::shown).collect(), true))
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(SourceKind::FreeToGame.label())
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        self.find(key).map(|game| game.shown())
    }

    fn glance(&self, key: &str) -> Result<(AppSummary, String)> {
        self.find(key).map(|game| (game.shown(), game.released))
    }

    /// Its genre, and that it is played in a browser where it is.
    fn tags(&self, key: &str) -> Vec<String> {
        let Ok(game) = self.find(key) else { return Vec::new() };
        let browser = game.browser.then(|| "Browser game".to_string()); // (not shown)
        Some(game.genre).filter(|genre| !genre.is_empty()).into_iter().chain(browser).collect()
    }

    /// What the list says of it, with the credit it asks for: a link that can be pressed.
    fn about(&self, key: &str) -> Result<Option<String>> {
        let game = self.find(key)?;
        // (Its words as words: without what would make a link or a picture of its own of them.)
        let text: String = game.about.chars().filter(|c| !matches!(c, '[' | ']' | '<' | '>' | '`' | '\\')).collect();
        // (In English, as all the list says is.)
        let credit = format!("Listed on [FreeToGame.com]({}).", game.page); // (not shown)
        Ok(Some(if text.is_empty() { credit } else { format!("{text}\n\n{credit}") }))
        // (not shown)
    }

    fn standing(&self, key: &str, _language: &str) -> crate::standing::Standing {
        let released = self.find(key).map(|game| game.released).unwrap_or_default();
        crate::standing::Standing { released, ..Default::default() }
    }

    fn shelves(&self) -> Vec<Shelf> {
        // (Where only browser games can be played, both lists would be the same one.)
        if self.os == Os::Windows {
            vec![NEW, BROWSER]
        } else {
            vec![BROWSER]
        }
    }

    /// The newest first. (What is not out yet is on the list too, and waits for its day.)
    fn shelf(&self, key: &str, page: usize) -> Result<Option<(Vec<AppSummary>, bool)>> {
        let Some(shelf) = self.shelves().into_iter().find(|shelf| shelf.key == key) else { return Ok(None) };
        let games = self.games()?;
        let today = crate::model::date_from_unix(crate::library::now_unix() as i64);
        let mut some: Vec<&Game> = games
            .iter()
            .filter(|game| if key == BROWSER.key { game.browser } else { self.here(game) })
            .filter(|game| !game.released.is_empty() && game.released <= today)
            .collect();
        some.sort_by(|a, b| b.released.cmp(&a.released));
        let start = page.saturating_sub(1).saturating_mul(shelf.per);
        let apps: Vec<AppSummary> = some.iter().skip(start).take(shelf.per).map(|game| game.shown()).collect();
        Ok((!apps.is_empty()).then_some((apps, start + shelf.per >= some.len())))
    }

    /// One entry for each system it is for: its page. The list says no version.
    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let game = self.find(key)?;
        let mut systems = Vec::new();
        if game.browser {
            systems.push(self.os);
        }
        if game.windows && !systems.contains(&Os::Windows) {
            systems.push(Os::Windows);
        }
        let asset = |os: Os| Asset {
            name: SourceKind::FreeToGame.label().to_string(),
            size: 0,
            url: game.page.clone(),
            digest: None,
            info: Some(AssetInfo {
                format: Format::StoreApp,
                os: TargetOs::Known(os),
                arch: TargetArch::Unknown,
                libc: None,
                tv: false,
                debug: false,
                android: None,
            }),
            adds_source: None,
            classic: false,
        };
        Ok(vec![Release {
            version: "latest".to_string(),
            published: game.released.clone(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: systems.into_iter().map(asset).collect(),
        }])
    }
}

#[cfg(test)]
mod tests;
