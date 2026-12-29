//! Music: artists, albums and songs, where each is, and which of it is on a server of the
//! person's own already.
//!
//! Nothing is played or downloaded here. An album is opened where it is: in the service's
//! own app or website, or on the person's own server.
//!
//! * [`list`]     – what there is, in one file that is searched on the device
//! * [`services`] – the music services, each a plugin of its own that can be switched off
//!   (`music:spotify`), and how an artist or album is opened there
//! * [`about`]    – an artist's picture and a few lines, from Wikidata, Wikipedia and
//!   Wikimedia Commons
//! * [`shelf`]    – what the person has on their own server (Jellyfin, Emby, Plex, and those
//!   that speak OpenSubsonic, such as Navidrome)
//! * [`subsonic`] – how the last kind is asked
//!
//! # Where it comes from, and why not from the services
//!
//! Every source here may be used by an app that earns money, which is the rule for
//! anything Crumpet reads:
//!
//! * **MusicBrainz**, its core data (CC0): who made what, when, and its page at each
//!   service. From the file it publishes for everyone, never from its web service, which is
//!   free for non-commercial use only. Its tags and ratings are under such terms too, and are
//!   not used.
//! * **ListenBrainz**, its statistics (CC0): how many people listen to something. Only that
//!   number is kept, of what at least three people listen to.
//! * **Wikidata** (CC0), **Wikipedia** (CC BY-SA 4.0) and **Wikimedia Commons** (each
//!   picture under its own free licence, which is passed on with it).
//!
//! The services themselves are not asked. Spotify lets an app of this kind have five users,
//! and none that shows another service's music beside its own; SoundCloud wants a paid
//! plan for a key, and a secret kept where an open app has none; Apple wants a membership;
//! YouTube Music and Amazon Music have nothing open to others. [Read on 2026-12-29.]
//!
//! There are no album covers: they belong to the record companies, and the archive that
//! has them offers them for research. A client draws a tile of its own.
//!
//! # For a client
//!
//! 1. [`load`] when the person opens Music, away from the screen's thread. The first time
//!    it fetches the list; after that it is there at once, and looked for again after a week.
//! 2. [`List::now`], [`List::new_albums`], [`List::artists`] and [`List::albums`] (both the
//!    best known first) for its rows, and [`List::find`] to search. What is typed never
//!    leaves the device.
//! 3. [`about::portraits`] for the artists that come into view, [`about::artist`] and
//!    [`about::album`] for a page, [`songs`] for an album's songs.
//! 4. On a page, what the person has on their own server comes first
//!    ([`shelf::Shelf::album`], [`shelf::Shelf::artist`]), then every service
//!    that is switched on, opened with [`services::way`]: a button says whether that is the
//!    album itself or a search for it.
//! 5. The words in [`CREDITS`] are shown with their links, and each picture's own
//!    [`about::Portrait::credit`] on the artist's page.

pub mod about;
pub mod list;
pub mod services;
pub mod shelf;
pub mod subsonic;

use crate::error::{Error, Result};
use crate::http::Http;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub use list::{Album, Artist, Found, Id, Kind, List, Pages, Song};
pub use services::Service;

/// Where the list is published: a folder with `music-v1.txt.zst`, and the songs of the
/// albums in `songs-v1/00.txt.zst` to `ff.txt.zst`.
pub const PUBLISHED: &str = "https://raw.githubusercontent.com/OnCrumpet/Crumpet-Fetch-Music/published"; // (not shown)

/// What a client has to show with music: the words, and where they lead.
pub const CREDITS: &[(&str, &str)] = &[
    ("Artists, albums and songs come from MusicBrainz (CC0).", "https://musicbrainz.org/"),
    ("How many people listen comes from ListenBrainz (CC0).", "https://listenbrainz.org/"),
    ("Pictures come from Wikimedia Commons, each under its own licence.", "https://commons.wikimedia.org/"),
    ("Descriptions come from Wikipedia (CC BY-SA 4.0).", "https://www.wikipedia.org/"),
];

/// What the person's device and choices add to a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    /// The language names and descriptions are wanted in (`de`, `pt-BR`).
    pub language: String,
    /// The person's country, as two capital letters: Apple Music has a site for each.
    pub country: String,
    /// Where the list and other answers are kept: a folder of their own in Crumpet's cache.
    pub cache: PathBuf,
    /// Where the list is: [`PUBLISHED`], or a folder of the same form somewhere else.
    pub from: String,
}

impl Ask {
    pub fn new(language: &str, country: &str, cache: PathBuf) -> Ask {
        Ask { language: language.into(), country: country.into(), cache, from: PUBLISHED.into() }
    }
}

const HOUR: Duration = Duration::from_secs(60 * 60);
/// How long the list is used before it is looked for again. (It is made anew each month.)
const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// What nobody has looked at for this long is dropped.
const FORGOTTEN: Duration = Duration::from_secs(60 * 24 * 60 * 60);
/// More than the list ever is, packed and unpacked: a file that says it is larger is not
/// one, and is not let fill the device.
const MOST_PACKED: u64 = 64 << 20;
const MOST: u64 = 256 << 20;

/// What tells the kept copy of a file from a newer one.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Stamp {
    /// Where it is from: another place's copy is not this one's.
    from: String,
    etag: Option<String>,
    modified: Option<String>,
    /// When it was last looked for, in seconds since 1970.
    looked: u64,
}

/// A published file, from this device where a copy looked for within the last week is
/// there. An older copy is used where nothing newer can be had: without a connection, or
/// when what comes is not what it should be, which `read` says.
fn published<T>(http: &dyn Http, ask: &Ask, file: &str, read: impl Fn(&str) -> Result<T>) -> Result<T> {
    let name = file.replace('/', "-");
    let (packed, stamped) = (ask.cache.join(&name), ask.cache.join(format!("{name}.json")));
    let url = format!("{}/{file}", ask.from.trim_end_matches('/'));
    let read = |bytes: &[u8]| read(&unpack(bytes)?);
    let stamp: Option<Stamp> = std::fs::read(&stamped).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let stamp = stamp.filter(|stamp| stamp.from == url);
    let had = stamp.as_ref().and_then(|_| read(&std::fs::read(&packed).ok()?).ok());
    let now = crate::library::now_unix();
    let recent = |stamp: &Stamp| stamp.looked <= now && now - stamp.looked < WEEK.as_secs();
    let had = match (had, &stamp) {
        (Some(had), Some(stamp)) if recent(stamp) => return Ok(had),
        (had, _) => had,
    };
    // (Without a copy that can be read there is nothing that "unchanged" could be said of.)
    let known = stamp.filter(|_| had.is_some()).unwrap_or_default();
    match (fetch(http, &url, &known, &packed, &stamped, read), had) {
        (Ok(Some(newer)), _) => Ok(newer),
        (_, Some(had)) => Ok(had),
        (Ok(None), None) => Err(Error::Parse(format!("{url} gave nothing"))), // (not shown)
        (Err(e), None) => Err(e),
    }
}

/// `Ok(None)` where it has not changed.
fn fetch<T>(
    http: &dyn Http,
    url: &str,
    known: &Stamp,
    packed: &Path,
    stamped: &Path,
    read: impl Fn(&[u8]) -> Result<T>,
) -> Result<Option<T>> {
    let changed = http.get_if_changed(url, known.etag.as_deref(), known.modified.as_deref(), MOST_PACKED)?;
    let looked = crate::library::now_unix();
    let (etag, modified, found) = match changed {
        None => (known.etag.clone(), known.modified.clone(), None),
        Some(changed) => {
            let found = read(&changed.bytes)?;
            crate::library::write_private(packed, &changed.bytes)?;
            (changed.etag, changed.modified, Some(found))
        }
    };
    let stamp = Stamp { from: url.to_string(), etag, modified, looked };
    crate::library::write_private(stamped, &serde_json::to_vec(&stamp)?)?;
    Ok(found)
}

fn unpack(bytes: &[u8]) -> Result<String> {
    use std::io::Read;
    let wrong = |e: String| Error::Parse(format!("a music list that cannot be unpacked: {e}")); // (not shown)
    let unpacked = ruzstd::decoding::StreamingDecoder::new(bytes).map_err(|e| wrong(e.to_string()))?;
    let mut text = String::new();
    unpacked.take(MOST).read_to_string(&mut text).map_err(|e| wrong(e.to_string()))?;
    Ok(text)
}

/// The list itself. The first time it is fetched, which takes as long as the connection
/// needs for it.
pub fn load(http: &dyn Http, ask: &Ask) -> Result<List> {
    crate::http::forget_older_than(&ask.cache, FORGOTTEN);
    published(http, ask, "music-v1.txt.zst", List::read) // (not shown)
}

/// One song of an album, in its order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// Which disc, from 1, and which song on it.
    pub disc: u32,
    pub number: u32,
    pub name: String,
    pub seconds: Option<u32>,
    /// Who it is by, where that is not who the album is by.
    pub by: String,
}

/// An album's songs. Empty where nothing is known of them.
///
/// They come in files of some hundred albums each, by the first two letters of the album's
/// id, so whoever has the files does not learn which album was looked at.
pub fn songs(http: &dyn Http, ask: &Ask, album: Id) -> Result<Vec<Track>> {
    let id = album.to_string();
    let shelf = &id[..2];
    published(http, ask, &format!("songs-v1/{shelf}.txt.zst"), |text| tracks(text, shelf, &id))
}

fn tracks(text: &str, shelf: &str, id: &str) -> Result<Vec<Track>> {
    let wrong = |line: &str| Error::Parse(format!("a list of songs has \"{line}\"")); // (not shown)
    let mut lines = text.lines();
    let head = lines.next().unwrap_or_default();
    if head != format!("crumpet-songs\t1\t{shelf}") {
        return Err(wrong(head));
    }
    while let Some(line) = lines.next() {
        let (whose, count) = line.split_once('\t').ok_or_else(|| wrong(line))?;
        let count: usize = count.parse().map_err(|_| wrong(line))?;
        // (All of an album's are taken either way, so that the next line is an album.)
        let its = lines.by_ref().take(count);
        if whose == id {
            return Ok(its.filter_map(track).collect());
        }
        its.for_each(drop);
    }
    Ok(Vec::new())
}

fn track(line: &str) -> Option<Track> {
    let mut fields = line.split('\t');
    let mut next = || fields.next().unwrap_or_default();
    let (disc, number, name, seconds, by) = (next(), next(), next(), next(), next());
    Some(Track {
        disc: disc.parse().ok()?,
        number: number.parse().ok()?,
        name: Some(name.to_string()).filter(|name| !name.is_empty())?,
        seconds: seconds.parse().ok().filter(|seconds| *seconds > 0),
        by: by.to_string(),
    })
}

#[cfg(test)]
mod tests;
