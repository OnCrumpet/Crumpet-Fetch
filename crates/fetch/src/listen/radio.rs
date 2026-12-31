//! Radio stations, from Radio Browser (<https://www.radio-browser.info>), a directory that
//! anybody can add a station to and that looks every day whether each is on the air.
//!
//! * `GET /json/servers` – its servers, one of which is asked for everything
//! * `GET /json/stations/search?...` – stations by country, tag, language or name
//! * `GET /json/url/{id}` – says that a station was played. The directory asks for this:
//!   it is what its order goes by. It counts an address once a day for each station.
//!
//! Its rules for a program (<https://docs.radio-browser.info>): say who is asking, as every
//! request here does, and do not lean on one server.

use super::{left_out, line, may_ask, over_https, picture, Ask, FORGOTTEN, HOUR};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Any of the servers, by a name that leads to one that is up.
const ANY: &str = "https://all.api.radio-browser.info";
/// What every server's name ends in: one that ends in anything else is not asked.
const SERVERS: &str = ".api.radio-browser.info"; // (not shown)

/// How many stations a page of the list has.
pub const PAGE: u32 = 60;

/// How long a list of stations is kept. (The directory's own answers are ten minutes old at
/// most; what is played most does not change by the minute.)
const KEPT: Duration = Duration::from_secs(6 * 60 * 60);

/// A station, as a list shows it and as it is remembered when somebody keeps it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Station {
    /// The directory's own id for it, which stays when its name or address changes.
    pub id: String,
    pub name: String,
    /// Where its sound comes from, or a playlist that leads there (see [`super::stream`]).
    pub address: String,
    /// Its website.
    pub site: Option<String>,
    pub picture: Option<String>,
    /// What it plays or talks about, as its listeners wrote it: "jazz", "news".
    pub tags: Vec<String>,
    /// Two capital letters. Empty where nobody said.
    pub country: String,
    /// Kilobits a second, where known.
    pub bitrate: Option<u32>,
}

/// Kinds of station, with the word the directory files them under. These are the ones many
/// stations have [counted among the 10,000 most played, 2026-12-29].
pub const KINDS: &[(&str, &str)] = &[
    ("news", "The news"),
    ("talk", "Talk"),
    ("pop", "Pop"),
    ("rock", "Rock"),
    ("dance", "Dance"),
    ("electronic", "Electronic"),
    ("classical", "Classical"),
    ("jazz", "Jazz"),
    ("hip hop", "Hip hop"),
    ("country", "Country music"),
    ("oldies", "Oldies"),
    ("ambient", "Ambient"),
    ("metal", "Metal"),
    ("folk", "Folk"),
    ("reggae", "Reggae"),
    ("sports", "Sports"),
];

/// Which stations.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wanted {
    /// Part of the name.
    pub words: String,
    /// One of [`KINDS`], or any other tag.
    pub kind: Option<String>,
    /// Two capital letters: only that country's.
    pub country: Option<String>,
    /// From 0.
    pub page: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Page {
    pub stations: Vec<Station>,
    /// There are more after these.
    pub more: bool,
}

#[derive(Deserialize)]
struct Server {
    name: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Entry {
    #[serde(deserialize_with = "crate::source::or_nothing")]
    stationuuid: String,
    #[serde(deserialize_with = "crate::source::or_nothing")]
    name: String,
    #[serde(deserialize_with = "crate::source::or_nothing")]
    url: String,
    #[serde(deserialize_with = "crate::source::or_nothing")]
    homepage: String,
    #[serde(deserialize_with = "crate::source::or_nothing")]
    favicon: String,
    #[serde(deserialize_with = "crate::source::or_nothing")]
    tags: String,
    #[serde(deserialize_with = "crate::source::or_nothing")]
    countrycode: String,
    #[serde(deserialize_with = "crate::source::or_nothing")]
    codec: String,
    #[serde(deserialize_with = "crate::source::or_nothing")]
    bitrate: u32,
}

/// The id of a station: 36 letters, digits and hyphens. It goes into an address.
fn is_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// What the directory calls a tag: in small letters, one space between words.
fn tag(words: &str) -> String {
    words.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

impl Entry {
    fn station(self) -> Option<Station> {
        let name = line(&self.name, 120);
        // (One with pictures is television.)
        let film = self.codec.contains("H.26") || self.codec.contains("FLV"); // (not shown)
        if !is_id(&self.stationuuid) || name.is_empty() || film || !may_ask(self.url.trim()) {
            return None;
        }
        let site = over_https(self.homepage.trim());
        Some(Station {
            id: self.stationuuid.to_ascii_lowercase(),
            name,
            address: self.url.trim().to_string(),
            site: may_ask(&site).then_some(site),
            picture: picture(&self.favicon),
            tags: self.tags.split(',').map(tag).map(|t| line(&t, 40)).filter(|t| !t.is_empty()).take(8).collect(),
            country: crate::region::country(&self.countrycode).unwrap_or_default(),
            // (A few say it in bits.)
            bitrate: Some(if self.bitrate >= 8000 { self.bitrate / 1000 } else { self.bitrate })
                .filter(|rate| *rate > 0),
        })
    }
}

/// The servers to ask, in the order to ask them: a different one first on each device, and
/// the same one each time on this one, so that what it said is found again.
fn servers(http: &dyn Http, ask: &Ask) -> Vec<String> {
    let said = ask.keeping(http, 24 * HOUR).get(&format!("{ANY}/json/servers")).unwrap_or_default(); // (not shown)
    let mut names: Vec<String> = serde_json::from_str::<Vec<Server>>(&said)
        .unwrap_or_default()
        .into_iter()
        .map(|server| server.name.to_ascii_lowercase())
        .filter(|name| {
            let own = name.strip_suffix(SERVERS).unwrap_or_default();
            !own.is_empty() && own.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        .collect();
    names.sort();
    names.dedup();
    if !names.is_empty() {
        // (By where its cache is, which has the person's name in it: enough to tell two
        // devices apart, and nothing of it is sent.)
        let mut turn = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(&ask.cache, &mut turn);
        let first = std::hash::Hasher::finish(&turn) % names.len() as u64;
        names.rotate_left(first as usize);
    }
    names.into_iter().map(|name| format!("https://{name}")).chain([ANY.to_string()]).collect()
}

/// Ask one server after another until one answers.
fn asked(http: &dyn Http, ask: &Ask, path: &str) -> Result<String> {
    let kept = ask.keeping(http, KEPT);
    let mut why = None;
    for server in servers(http, ask) {
        match kept.get(&format!("{server}{path}")) {
            Ok(said) => return Ok(said),
            Err(e) => why = Some(e),
        }
    }
    Err(why.unwrap_or_else(|| Error::Network("Radio Browser did not answer. Try again later.".into())))
}

/// Stations on the air, the most played first.
pub fn stations(http: &dyn Http, ask: &Ask, wanted: &Wanted) -> Result<Page> {
    crate::http::forget_older_than(&ask.cache, FORGOTTEN);
    let mut path = format!(
        "/json/stations/search?hidebroken=true&order=clickcount&reverse=true&limit={}&offset={}",
        PAGE + 1,
        wanted.page.saturating_mul(PAGE)
    );
    let words = wanted.words.split_whitespace().collect::<Vec<_>>().join(" ");
    if !words.is_empty() {
        path += &format!("&name={}", url_encode(&words));
    }
    if let Some(kind) = wanted.kind.as_deref().map(tag).filter(|kind| !kind.is_empty()) {
        // (Exactly: "pop" is not "k-pop", nor "country" everything about a country.)
        path += &format!("&tagExact=true&tag={}", url_encode(&kind));
    }
    if let Some(country) = wanted.country.as_deref().and_then(crate::region::country) {
        path += &format!("&countrycode={country}");
    }
    let said = asked(http, ask, &path)?;
    let entries: Vec<serde_json::Value> = serde_json::from_str(&said)?;
    let more = entries.len() > PAGE as usize;
    // One entry in a shape nobody expected costs that entry.
    let entries = entries.into_iter().take(PAGE as usize).filter_map(|entry| serde_json::from_value(entry).ok());
    let mut stations: Vec<Station> = Vec::new();
    for station in entries.filter_map(Entry::station) {
        if hidden(ask, &station) {
            continue;
        }
        // The same station is often there several times, once for each quality: the one most
        // people play stands for it.
        let same = |known: &Station| {
            known.country == station.country && known.name.to_lowercase() == station.name.to_lowercase()
        };
        if !stations.iter().any(same) {
            stations.push(station);
        }
    }
    Ok(Page { stations, more })
}

/// Is it left out in Family mode? Asked again for what the person kept before it was on.
pub fn hidden(ask: &Ask, station: &Station) -> bool {
    let texts = [station.name.as_str(), station.site.as_deref().unwrap_or_default()];
    left_out(ask, texts.into_iter().chain(station.tags.iter().map(String::as_str)))
}

/// Tell the directory that a station was played. Said once it is heard; an answer is not
/// waited for by anybody, and none is no fault.
pub fn played(http: &dyn Http, ask: &Ask, station: &Station) {
    if !is_id(&station.id) {
        return;
    }
    if let Some(server) = servers(http, ask).first() {
        let _ = http.get(&format!("{server}/json/url/{}", station.id)); // (not shown)
    }
}
