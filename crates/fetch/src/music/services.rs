//! The music services, each a plugin of its own, and how an artist, album or song is
//! opened at one: its own page where MusicBrainz knows it, else the service's search for
//! it.
//!
//! Most well-known albums have a page at Spotify, Apple Music and Deezer in the list, and
//! few at YouTube Music or SoundCloud, which are searched for the rest. So every service
//! that is switched on is offered for every album, and nothing here says that it has it.

use super::list::{Album, Artist, Pages};
use super::Ask;
use crate::http::url_encode;

pub use crate::watch::links::{Leads, Way};

/// What every service's plugin id begins with.
pub const PLUGIN: &str = "music:"; // (not shown)

/// A music service. In each address `{}` is where the id or the words go.
#[derive(Debug, PartialEq, Eq)]
pub struct Service {
    /// `spotify`.
    pub id: &'static str,
    pub name: &'static str,
    /// Its letter in the list.
    pub(super) letter: u8,
    pub front: &'static str,
    /// `{country}` is the person's, in small letters.
    search: Option<&'static str>,
    artist: &'static str,
    album: &'static str,
}

const fn service(
    id: &'static str,
    name: &'static str,
    letter: u8,
    front: &'static str,
    search: Option<&'static str>,
    artist: &'static str,
    album: &'static str,
) -> Service {
    Service { id, name, letter, front, search, artist, album }
}

/// All of them, the most used first.
#[rustfmt::skip]
pub const ALL: &[Service] = &[
    service("spotify", "Spotify", b's', "https://open.spotify.com/", // (not shown)
        Some("https://open.spotify.com/search/{}"),
        "https://open.spotify.com/artist/{}", "https://open.spotify.com/album/{}"),
    service("youtube-music", "YouTube Music", b'y', "https://music.youtube.com/", // (not shown)
        Some("https://music.youtube.com/search?q={}"),
        "https://music.youtube.com/channel/{}", "https://music.youtube.com/playlist?list={}"),
    service("apple-music", "Apple Music", b'a', "https://music.apple.com/", // (not shown)
        Some("https://music.apple.com/{country}/search?term={}"),
        "https://music.apple.com/{country}/artist/{}", "https://music.apple.com/{country}/album/{}"),
    service("soundcloud", "SoundCloud", b'c', "https://soundcloud.com/", // (not shown)
        Some("https://soundcloud.com/search?q={}"),
        "https://soundcloud.com/{}", "https://soundcloud.com/{}"),
    service("amazon-music", "Amazon Music", b'z', "https://music.amazon.com/", // (not shown)
        Some("https://music.amazon.com/search/{}"),
        "https://music.amazon.com/artists/{}", "https://music.amazon.com/albums/{}"),
    service("tidal", "TIDAL", b't', "https://tidal.com/", // (not shown)
        Some("https://tidal.com/search?q={}"),
        "https://tidal.com/artist/{}", "https://tidal.com/album/{}"),
    service("deezer", "Deezer", b'd', "https://www.deezer.com/", // (not shown)
        Some("https://www.deezer.com/search/{}"),
        "https://www.deezer.com/artist/{}", "https://www.deezer.com/album/{}"),
    service("bandcamp", "Bandcamp", b'b', "https://bandcamp.com/", // (not shown)
        Some("https://bandcamp.com/search?q={}"),
        "https://{}.bandcamp.com/", "https://{}"),
    service("qobuz", "Qobuz", b'q', "https://www.qobuz.com/", None, // (not shown)
        "https://open.qobuz.com/artist/{}", "https://open.qobuz.com/album/{}"),
];

impl Service {
    /// What a client's list of plugins calls it: `music:spotify`.
    pub fn plugin(&self) -> String {
        format!("{PLUGIN}{}", self.id)
    }

    pub fn of_plugin(id: &str) -> Option<&'static Service> {
        by_id(id.strip_prefix(PLUGIN)?)
    }
}

pub fn by_id(id: &str) -> Option<&'static Service> {
    ALL.iter().find(|service| service.id == id)
}

/// What is to be opened.
#[derive(Debug, Clone, Copy)]
pub enum What<'a> {
    Artist(&'a Artist),
    Album(&'a Album),
    /// A song by its name and who it is by. The list has no pages of songs, so it is
    /// always searched for.
    Song(&'a str, &'a str),
}

/// How to open it at a service.
pub fn way(service: &Service, what: What, ask: &Ask) -> Way {
    // (Apple's site has a part for each country, and America's is there for everyone.)
    let country = ask.country.to_lowercase();
    let country = if country.len() == 2 && country.bytes().all(|b| b.is_ascii_lowercase()) { &country } else { "us" };
    let to = |address: &str, with: &str| address.replace("{country}", country).replace("{}", with);
    let page = |pages: &Pages, address| pages.at(service.letter).map(|id| to(address, id));
    let (page, words) = match what {
        What::Artist(artist) => (page(&artist.pages, service.artist), artist.name.clone()),
        What::Album(album) => (page(&album.pages, service.album), format!("{} {}", album.by, album.name)),
        What::Song(name, by) => (None, format!("{by} {name}")),
    };
    match (page, service.search) {
        (Some(url), _) => Way { url, leads: Leads::Title },
        (None, Some(search)) => Way { url: to(search, &url_encode(words.trim())), leads: Leads::Search },
        (None, None) => Way { url: service.front.to_string(), leads: Leads::Front },
    }
}

/// Is an id of the list written as this service writes them? The list is made from what
/// anyone can write at MusicBrainz, and an id becomes part of an address.
pub(super) fn fits(letter: u8, id: &str) -> bool {
    let digits = |id: &str| !id.is_empty() && id.len() <= 12 && id.bytes().all(|b| b.is_ascii_digit());
    let plain = |id: &str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    match letter {
        b's' => id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric()),
        b'a' | b'd' | b't' | b'w' => digits(id),
        b'y' => id.len() <= 60 && plain(id),
        b'z' | b'q' => id.len() <= 20 && id.bytes().all(|b| b.is_ascii_alphanumeric()),
        // (An artist's name there, or `artist/sets/album`.)
        b'c' => match id.split_once('/') {
            Some((artist, album)) => plain(artist) && album.strip_prefix("sets/").is_some_and(plain),
            None => plain(id),
        },
        // (`artist`, or `artist.bandcamp.com/album/name`: a host is only ever theirs.)
        b'b' => match id.split_once(".bandcamp.com/album/") {
            Some((artist, album)) => host(artist) && plain(album),
            None => host(id),
        },
        _ => false,
    }
}

fn host(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
