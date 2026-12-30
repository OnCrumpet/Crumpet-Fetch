//! What the person has on their own server: Jellyfin, Emby or Plex.
//!
//! The whole list of a server's movies and shows is asked for once (their ids, not what is
//! in them), kept on this device, and looked in for every title shown: a server at home may
//! be asleep, and asked about each title it would hear of everything the person looks at.
//!
//! * Jellyfin and Emby: `/Users/{user}/Items?Recursive=true&IncludeItemTypes=Movie,Series
//!   &Fields=ProviderIds,RecursiveItemCount`, a page of 500 at a time.
//! * Plex: `/library/sections`, then `/library/sections/{key}/all?includeGuids=1`.
//!
//! A title is the same as one there by an id both have. By its name and year only where the
//! server knows no id at all for it (a home video it could not place), and the year has to
//! be the same: "Dune" is three films.
//!
//! Signing in is in `crumpet-fetch-accounts` (`media_server`).
//!
//! [Run against Jellyfin 12.4.0, Emby and Plex 1.43.6 in containers on 2026-12-29, each
//! with four movies and a show in three episodes.]

use super::{same, Ids, Kind, Title};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};

/// What every server's plugin id begins with: `server:jellyfin`.
pub const PLUGIN: &str = "server:"; // (not shown)

/// How many are asked for at once, and how many at most: somebody's whole archive.
const AT_ONCE: usize = 500;
const MOST: usize = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Software {
    Jellyfin,
    Emby,
    Plex,
    /// Any server that speaks OpenSubsonic: Navidrome, Gonic, Ampache, Nextcloud Music. It
    /// has music only (`crate::music::shelf`).
    Subsonic,
}

impl Software {
    pub const ALL: [Software; 4] = [Software::Jellyfin, Software::Emby, Software::Plex, Software::Subsonic];

    pub fn name(self) -> &'static str {
        match self {
            Software::Jellyfin => "Jellyfin",             // (not shown)
            Software::Emby => "Emby",                     // (not shown)
            Software::Plex => "Plex",                     // (not shown)
            Software::Subsonic => "Navidrome / Subsonic", // (not shown)
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Software::Jellyfin => "jellyfin", // (not shown)
            Software::Emby => "emby",         // (not shown)
            Software::Plex => "plex",         // (not shown)
            Software::Subsonic => "subsonic", // (not shown)
        }
    }

    /// Is it one for movies and shows? (All of them have music.)
    pub fn has_movies(self) -> bool {
        self != Software::Subsonic
    }

    /// What a client's list of plugins calls it: `server:jellyfin`.
    pub fn plugin(self) -> String {
        format!("{PLUGIN}{}", self.id())
    }

    pub fn of_plugin(id: &str) -> Option<Software> {
        Software::ALL.into_iter().find(|software| id.strip_prefix(PLUGIN) == Some(software.id()))
    }
}

/// A server the person is signed in to.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub software: Software,
    /// The server's own number, which stays when its address changes.
    pub id: String,
    /// What its owner called it.
    pub name: String,
    /// `http://192.168.1.10:8096`, without a slash at the end.
    pub address: String,
    /// The number of the person's account there, and its name.
    pub user: String,
    pub who: String,
    /// What it is asked with. Kept with the sign-ins, never with the list. (At
    /// [`Software::Subsonic`] what `crate::music::subsonic::proof` makes, never the password.)
    pub token: String,
    /// The number this device signed in under, which the key goes with.
    pub device: String,
}

/// (The token is left out, so that no log has it.)
impl fmt::Debug for Server {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Server {{ {:?} {} {} }}", self.software, self.id, self.address)
    }
}

/// A movie or show on a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// Its key there.
    pub key: String,
    pub kind: Kind,
    pub name: String,
    pub year: Option<u16>,
    pub ids: Ids,
    /// How many of a show's episodes are there.
    pub episodes: Option<u32>,
    /// The youngest age it is for, where the server says.
    pub min_age: Option<u8>,
    /// Its picture, from the server itself, where that hands them out without a sign-in
    /// (Jellyfin and Emby do).
    pub poster: Option<String>,
}

/// What is on one server, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shelf {
    pub software: Software,
    /// The server and the account it was read as.
    pub server: String,
    pub user: String,
    pub name: String,
    pub address: String,
    pub items: Vec<Item>,
    /// When it was read, in seconds since 1970.
    pub read: u64,
}

/// What signs a request to Jellyfin and Emby: the app, this device and the person's key.
/// Emby wants its own word at the start.
pub fn authorization(software: Software, device: &str, token: &str) -> String {
    let scheme = if software == Software::Emby { "Emby" } else { "MediaBrowser" }; // (not shown)
    let version = env!("CARGO_PKG_VERSION");
    // (Only what cannot end the quotes.)
    let plain = |text: &str| text.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>();
    let mut signed = format!(
        "{scheme} Client=\"Crumpet\", Device=\"Crumpet\", DeviceId=\"{}\", Version=\"{version}\"",
        plain(device)
    );
    if !token.is_empty() {
        signed.push_str(&format!(", Token=\"{}\"", plain(token)));
    }
    signed
}

/// A Plex address with who asks. (The key goes in a header, [`ask_plex`]: an address is
/// written into the logs of whoever is asked.)
pub fn plex_address(address: &str, path: &str, device: &str) -> String {
    let and = if path.contains('?') { '&' } else { '?' };
    format!("{address}{path}{and}X-Plex-Client-Identifier={}&X-Plex-Product=Crumpet", url_encode(device))
}

/// Ask Plex, or a Plex server, with the key where there is one. Never kept, and in JSON.
pub fn ask_plex(http: &dyn Http, address: &str, path: &str, device: &str, token: &str) -> Result<String> {
    let url = plex_address(address, path, device);
    match token {
        // (Its answers are in XML unless JSON is asked for, which `get_signed` does. The
        // header that goes with it is one Plex does not look at.)
        "" => http.get_signed(&url, "Crumpet"),                  // (not shown)
        token => http.get_with_key(&url, "X-Plex-Token", token), // (not shown)
    }
}

/// An error of a server's, told without the address it was asked by, which may have the
/// key in it.
pub(crate) fn told(e: Error, server: &Server) -> Error {
    match e {
        Error::Status { code: 401 | 403, .. } => {
            crate::told::Told::new(format!("{} no longer accepts your sign-in. Sign in again.", server.name)).into()
        }
        Error::Status { code, .. } => Error::Status { code, url: server.address.clone() },
        Error::Parse(_) => Error::Parse(format!("{} did not answer as it should.", server.name)),
        _ => Error::Network(format!("{} could not be reached. It may be off, or on another network.", server.name)),
    }
}

/// Read the movies and shows there are on a server. One that has none by its nature
/// ([`Software::has_movies`]) is not asked.
pub fn read(http: &dyn Http, server: &Server) -> Result<Shelf> {
    let items = match server.software {
        Software::Jellyfin | Software::Emby => of_jellyfin(http, server),
        Software::Plex => of_plex(http, server),
        Software::Subsonic => Ok(Vec::new()),
    };
    Ok(Shelf {
        software: server.software,
        server: server.id.clone(),
        user: server.user.clone(),
        name: server.name.clone(),
        address: server.address.clone(),
        items: items.map_err(|e| told(e, server))?,
        read: crate::library::now_unix(),
    })
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Entry {
    id: String,
    name: String,
    #[serde(rename = "Type")]
    kind: String,
    production_year: Option<u16>,
    /// `{"Imdb": "tt1727587", "Tmdb": "45745"}`: the names' case has changed before.
    provider_ids: std::collections::BTreeMap<String, Option<String>>,
    recursive_item_count: Option<u32>,
    official_rating: Option<String>,
    image_tags: std::collections::BTreeMap<String, serde_json::Value>,
}

/// A key of an item: it goes into addresses.
pub(crate) fn plain(key: &str) -> bool {
    !key.is_empty() && key.len() <= 64 && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn of_jellyfin(http: &dyn Http, server: &Server) -> Result<Vec<Item>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Answer {
        items: Vec<serde_json::Value>,
    }
    let signed = authorization(server.software, &server.device, &server.token);
    let mut items = Read::default();
    for start in (0..MOST).step_by(AT_ONCE) {
        let url = format!(
            "{}/Users/{}/Items?Recursive=true&IncludeItemTypes=Movie,Series&Fields=ProviderIds,RecursiveItemCount,\
             ProductionYear,OfficialRating&EnableImageTypes=Primary&SortBy=DateCreated&SortOrder=Descending&StartIndex={start}&Limit={AT_ONCE}",
            server.address,
            url_encode(&server.user)
        );
        let answer: Answer = serde_json::from_str(&http.get_signed(&url, &signed)?)?;
        let here = answer.items.len();
        let entries = answer.items.into_iter().filter_map(|entry| serde_json::from_value::<Entry>(entry).ok());
        let new = items.add(entries.filter_map(|entry| {
            let kind = match entry.kind.as_str() {
                "Movie" => Kind::Movie, // (not shown)
                "Series" => Kind::Show, // (not shown)
                _ => return None,
            };
            let id = |place: &str| {
                let found = entry.provider_ids.iter().find(|(name, _)| name.eq_ignore_ascii_case(place));
                found.and_then(|(_, id)| id.clone())
            };
            let number = |place: &str| super::positive(id(place)?.trim());
            // (Without a picture there is no tag, and the address answers "not found".)
            let pictured = entry.image_tags.keys().any(|kind| kind == "Primary");
            let poster = format!("{}/Items/{}/Images/Primary?maxWidth=400", server.address, entry.id);
            plain(&entry.id).then(|| Item {
                kind,
                year: entry.production_year,
                ids: Ids {
                    tmdb: number("Tmdb"),                                // (not shown)
                    imdb: id("Imdb").filter(|id| super::open::imdb(id)), // (not shown)
                    tvdb: number("Tvdb"),                                // (not shown)
                    tvmaze: number("TvMaze"),                            // (not shown)
                    wikidata: None,
                },
                episodes: entry.recursive_item_count.filter(|_| kind == Kind::Show),
                min_age: entry.official_rating.as_deref().and_then(super::boards::age),
                poster: pictured.then_some(poster),
                name: entry.name,
                key: entry.id,
            })
        }));
        if here < AT_ONCE || !new {
            break;
        }
    }
    Ok(items.items)
}

/// What was read so far, each item once. (A server that gives the same page again whatever
/// it is asked for would else be read for hours.)
#[derive(Default)]
struct Read {
    items: Vec<Item>,
    seen: std::collections::HashSet<String>,
}

impl Read {
    /// Says whether there was anything new, and room for more.
    fn add(&mut self, items: impl Iterator<Item = Item>) -> bool {
        let before = self.items.len();
        let Read { items: all, seen } = self;
        all.extend(items.filter(|item| seen.insert(item.key.clone())));
        all.truncate(MOST);
        self.items.len() > before && self.items.len() < MOST
    }
}

fn of_plex(http: &dyn Http, server: &Server) -> Result<Vec<Item>> {
    #[derive(Deserialize)]
    struct Answer<T> {
        #[serde(rename = "MediaContainer")]
        inside: T,
    }
    #[derive(Deserialize)]
    struct Sections {
        #[serde(rename = "Directory", default)]
        all: Vec<serde_json::Value>,
    }
    #[derive(Deserialize)]
    struct Section {
        key: String,
        #[serde(rename = "type", default)]
        kind: String,
    }
    #[derive(Deserialize)]
    struct Listed {
        #[serde(rename = "Metadata", default)]
        all: Vec<serde_json::Value>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Entry {
        rating_key: String,
        title: String,
        #[serde(default)]
        year: Option<u16>,
        #[serde(default)]
        content_rating: Option<String>,
        #[serde(default)]
        leaf_count: Option<u32>,
        #[serde(rename = "Guid", default)]
        ids: Vec<Guid>,
    }
    #[derive(Deserialize)]
    struct Guid {
        id: String,
    }
    let get = |path: &str| ask_plex(http, &server.address, path, &server.device, &server.token);
    let sections: Answer<Sections> = serde_json::from_str(&get("/library/sections")?)?;
    let mut items = Read::default();
    // (A library that is not as expected does not lose the others.)
    let all = sections.inside.all.iter().filter_map(|section| Section::deserialize(section).ok());
    for section in all {
        let kind = match section.kind.as_str() {
            "movie" => Kind::Movie, // (not shown)
            "show" => Kind::Show,   // (not shown)
            _ => continue,
        };
        if !plain(&section.key) {
            continue;
        }
        for start in (0..MOST).step_by(AT_ONCE) {
            let path = format!(
                "/library/sections/{}/all?includeGuids=1&sort=addedAt%3Adesc&X-Plex-Container-Start={start}&X-Plex-Container-Size={AT_ONCE}",
                section.key
            );
            let answer: Answer<Listed> = serde_json::from_str(&get(&path)?)?;
            let here = answer.inside.all.len();
            let entries = answer.inside.all.into_iter().filter_map(|entry| serde_json::from_value::<Entry>(entry).ok());
            let new = items.add(entries.filter(|entry| plain(&entry.rating_key)).map(|entry| {
                // `tmdb://45745`
                let id = |place: &str| {
                    entry
                        .ids
                        .iter()
                        .find_map(|guid| guid.id.strip_prefix(place)?.strip_prefix("://"))
                        .map(str::to_string)
                };
                let number = |place: &str| super::positive(&id(place)?);
                Item {
                    kind,
                    ids: Ids {
                        tmdb: number("tmdb"),                                // (not shown)
                        imdb: id("imdb").filter(|id| super::open::imdb(id)), // (not shown)
                        tvdb: number("tvdb"),                                // (not shown)
                        ..Ids::default()
                    },
                    episodes: entry.leaf_count.filter(|_| kind == Kind::Show),
                    min_age: entry.content_rating.as_deref().and_then(super::boards::age),
                    // (Plex hands out no picture without the key.)
                    poster: None,
                    year: entry.year,
                    name: entry.title,
                    key: entry.rating_key,
                }
            }));
            if here < AT_ONCE || !new {
                break;
            }
        }
    }
    Ok(items.items)
}

impl Shelf {
    /// This title on the server. By name and year only for what it knows no id for.
    pub fn find(&self, title: &Title) -> Option<&Item> {
        let of_kind = || self.items.iter().filter(|item| item.kind == title.id.kind);
        let wanted = crate::meta::plain_name(&title.name);
        of_kind().find(|item| same(&item.ids, &title.ids)).or_else(|| {
            let year = title.year?;
            of_kind().find(|item| {
                item.ids == Ids::default()
                    && item.year == Some(year)
                    && !wanted.is_empty()
                    && crate::meta::plain_name(&item.name) == wanted
            })
        })
    }

    /// Where the item is opened: the server's own page of it, in the browser.
    pub fn link(&self, item: &Item) -> String {
        let (at, key, server) = (&self.address, url_encode(&item.key), url_encode(&self.server));
        match self.software {
            Software::Jellyfin => format!("{at}/web/#/details?id={key}&serverId={server}"),
            Software::Emby => format!("{at}/web/index.html#!/item?id={key}&serverId={server}"),
            Software::Plex => {
                format!("https://app.plex.tv/desktop/#!/server/{server}/details?key=%2Flibrary%2Fmetadata%2F{key}")
            }
            Software::Subsonic => at.clone(),
        }
    }

    fn file(folder: &Path, software: Software, server: &str) -> PathBuf {
        let plain: String = server.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(64).collect();
        folder.join(format!("{}-{plain}.json", software.id()))
    }

    /// Keep it on this device, where only the person can read it.
    pub fn keep(&self, folder: &Path) -> Result<()> {
        crate::library::write_private(&Shelf::file(folder, self.software, &self.server), &serde_json::to_vec(self)?)
    }

    /// What is kept of a server, if it was read as this account.
    pub fn kept(folder: &Path, server: &Server) -> Option<Shelf> {
        let bytes = std::fs::read(Shelf::file(folder, server.software, &server.id)).ok()?;
        let shelf: Shelf = serde_json::from_slice(&bytes).ok()?;
        (shelf.server == server.id && shelf.user == server.user).then_some(shelf)
    }

    /// Drop the lists of servers that are none of these: signing out leaves one behind where
    /// its file could not be removed just then.
    pub fn only(folder: &Path, servers: &[Server]) {
        let kept: Vec<PathBuf> =
            servers.iter().map(|server| Shelf::file(folder, server.software, &server.id)).collect();
        let ours = |path: &Path| {
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
            name.ends_with(".json") && Software::ALL.iter().any(|one| name.starts_with(&format!("{}-", one.id())))
        };
        let there = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
        for path in there.filter(|path| ours(path) && !kept.contains(path)) {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Signed out: nothing of it stays.
    pub fn forget(folder: &Path, server: &Server) -> Result<()> {
        match std::fs::remove_file(Shelf::file(folder, server.software, &server.id)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}
