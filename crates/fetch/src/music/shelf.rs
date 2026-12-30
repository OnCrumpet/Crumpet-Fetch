//! What music the person has on their own server: Jellyfin, Emby, Plex, or one that speaks
//! OpenSubsonic, such as Navidrome.
//!
//! The same servers and the same sign-in as for movies ([`crate::watch::shelf`]). As there,
//! the whole list is asked for once, kept on this device, and looked in for every album
//! shown: a server at home may be asleep, and asked about each album it would hear of
//! everything the person looks at.
//!
//! * Jellyfin and Emby: `/Artists/AlbumArtists` and `/Users/{user}/Items?Recursive=true
//!   &IncludeItemTypes=MusicAlbum`, a page of 500 at a time.
//! * Plex: `/library/sections`, then `/library/sections/{key}/all?type=8` (artists) and
//!   `type=9` (albums).
//! * OpenSubsonic (`super::subsonic`): `getArtists`, and `getAlbumList2` by name, a page of
//!   500 at a time.
//!
//! An album is the same as one there by MusicBrainz's id of it (the release group, which
//! is the album in all its editions). Where the server knows none, which is so at Plex and
//! wherever nobody tagged the files: by its name and who it is by, and the year must not
//! speak against it ([`Shelf::album`]). Never by its name alone: "Greatest Hits" is
//! everybody's.
//!
//! What was read is kept beside the movies' list, in a file of its own.
//!
//! [Run on 2026-12-29 against Jellyfin 12.4.0, Emby 4.10.3, Plex 1.43.6, Navidrome 0.66.0 and
//! Gonic 0.23.0 in containers, each with the same 1,215 albums of made-up music: all of them
//! were read. Plex had no sign-in, and says neither ids nor how many songs of files it does
//! not know. Jellyfin takes two albums of one name in one year for one album.]

use super::list::folded;
use super::{subsonic, Album, Artist, Id, Kind};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::watch::shelf::{ask_plex, authorization, plain, told, Server, Software};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// How many are asked for at once, and how many at most: somebody's whole archive.
const AT_ONCE: usize = 500;
const MOST: usize = 200_000;

/// A server that sends a few at a time is not asked for ever.
const MOST_PAGES: usize = 2_000;

/// What a Navidrome server's number begins with: such servers have none of their own, and
/// the sign-in makes one of what the server is and where.
pub const NAVIDROME: &str = "navidrome-"; // (not shown)

/// MusicBrainz's ids of something, where the server says them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ids {
    /// The album in all its editions: what the list calls an album's id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<Id>,
    /// The one edition the files are of. The list does not have these.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release: Option<Id>,
    /// The artist, or those an album is by.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub artists: Vec<Id>,
}

/// Written as everyone writes it, `48117b90-a16e-34ca-a514-19c702df1158`.
impl Serialize for Id {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Id, D::Error> {
        let text = String::deserialize(deserializer)?;
        Id::parse(&text).ok_or_else(|| serde::de::Error::custom("not an id of MusicBrainz's"))
        // (not shown)
    }
}

/// An artist or album on a server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    /// Its key there.
    pub key: String,
    pub name: String,
    /// Who an album is by, as the server writes it. Empty for an artist, and where the
    /// server does not know.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub by: String,
    /// The year the server says. Of a later edition it is often that edition's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<u16>,
    pub ids: Ids,
    /// How many of an album's songs are there, where the server says. To be shown: it may
    /// be five of twelve.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub songs: Option<u32>,
    /// There is a picture that needs no sign-in ([`Shelf::cover`]).
    pub pictured: bool,
}

/// What music is on one server, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shelf {
    pub software: Software,
    /// The server and the account it was read as.
    pub server: String,
    pub user: String,
    pub name: String,
    pub address: String,
    /// Those with an album there, not everyone who sings along on one.
    pub artists: Vec<Item>,
    pub albums: Vec<Item>,
    /// When it was read, in seconds since 1970.
    pub read: u64,
}

/// Read what music there is on a server. One without any gives an empty list.
pub fn read(http: &dyn Http, server: &Server) -> Result<Shelf> {
    let found = match server.software {
        Software::Jellyfin | Software::Emby => of_jellyfin(http, server),
        Software::Plex => of_plex(http, server),
        // (It has told what went wrong itself: a refusal there is no status.)
        Software::Subsonic => return Ok(shelf(server, of_subsonic(http, server)?)),
    };
    Ok(shelf(server, found.map_err(|e| told(e, server))?))
}

fn shelf(server: &Server, (artists, albums): (Vec<Item>, Vec<Item>)) -> Shelf {
    Shelf {
        software: server.software,
        server: server.id.clone(),
        user: server.user.clone(),
        name: server.name.clone(),
        address: server.address.clone(),
        artists,
        albums,
        read: crate::library::now_unix(),
    }
}

/// One page of a list, and how many there are in all where the server says.
struct Page {
    items: Vec<Item>,
    /// How many the server sent, with those that could not be read.
    sent: usize,
    all: Option<usize>,
}

/// Every page of a list, asked for from where the last one ended.
fn whole(page: impl Fn(usize) -> Result<Page>) -> Result<Vec<Item>> {
    let mut items: Vec<Item> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut start = 0;
    for _ in 0..MOST_PAGES {
        let page = page(start)?;
        start += page.sent;
        // (Something added meanwhile moves the rest along, and one comes twice.)
        let (before, readable) = (items.len(), page.items.len());
        items.extend(page.items.into_iter().filter(|item| seen.insert(item.key.clone())));
        // (A server may send fewer at once than it was asked for, so a short page is the
        // last one only where that is what it counted. One that says fewer than it sent has
        // not counted.)
        let last = match page.all {
            Some(all) if all >= start => all == start,
            _ => page.sent < AT_ONCE,
        };
        // (Nothing new: it sends the same page whatever is asked.)
        if page.sent == 0 || last || (readable > 0 && items.len() == before) || start >= MOST {
            break;
        }
    }
    if items.is_empty() && start > 0 {
        // Not "there is nothing": it would take the place of what was read before.
        return Err(Error::Parse("a list in which nothing can be read".into())); // (not shown)
    }
    Ok(items)
}

/// Each on its own: one that cannot be read does not lose the rest.
fn each<T: for<'de> Deserialize<'de>>(all: Vec<serde_json::Value>) -> impl Iterator<Item = T> {
    all.into_iter().filter_map(|one| serde_json::from_value(one).ok())
}

/// A number that is there to be shown or compared: one that makes no sense ("20010226" as a
/// year, -1 songs) is not known, and does not lose the album.
fn number<'de, D: Deserializer<'de>, N: TryFrom<u64>>(deserializer: D) -> std::result::Result<Option<N>, D::Error> {
    let said = serde_json::Value::deserialize(deserializer)?;
    let said = said.as_u64().or_else(|| said.as_str()?.trim().parse().ok());
    Ok(said.and_then(|number| N::try_from(number).ok()))
}

/// A key, which some servers write as a number.
fn key<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<String, D::Error> {
    match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::String(key) => Ok(key),
        serde_json::Value::Number(key) => Ok(key.to_string()),
        _ => Err(serde::de::Error::custom("no key")), // (not shown)
    }
}

fn of_jellyfin(http: &dyn Http, server: &Server) -> Result<(Vec<Item>, Vec<Item>)> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Answer {
        items: Vec<serde_json::Value>,
        #[serde(default)]
        total_record_count: Option<usize>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Entry {
        id: String,
        name: String,
        #[serde(default, deserialize_with = "number")]
        production_year: Option<u16>,
        album_artist: Option<String>,
        album_artists: Option<Vec<Named>>,
        #[serde(default, deserialize_with = "number")]
        child_count: Option<u32>,
        provider_ids: Option<BTreeMap<String, Option<String>>>,
        image_tags: Option<BTreeMap<String, serde_json::Value>>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Named {
        #[serde(default)]
        name: String,
    }
    let signed = authorization(server.software, &server.device, &server.token);
    let user = url_encode(&server.user);
    let list = |what: &str, album: bool| {
        whole(|start| {
            let url = format!("{}{what}&EnableImageTypes=Primary&EnableUserData=false&SortBy=SortName&StartIndex={start}&Limit={AT_ONCE}", server.address);
            let answer: Answer = serde_json::from_str(&http.get_signed(&url, &signed)?)?;
            let sent = answer.items.len();
            let entries = each::<Entry>(answer.items).filter(|entry| plain(&entry.id) && !entry.name.is_empty());
            let items = entries.map(|entry| {
                let ids = |place: &str| {
                    let all = entry.provider_ids.iter().flatten();
                    let found =
                        all.filter(|(name, _)| name.eq_ignore_ascii_case(place)).filter_map(|(_, id)| id.as_ref());
                    found.flat_map(|id| several(id)).collect::<Vec<Id>>()
                };
                let by: Vec<String> = entry.album_artists.into_iter().flatten().map(|artist| artist.name).collect();
                let by = if by.is_empty() { entry.album_artist.unwrap_or_default() } else { by.join(", ") };
                Item {
                    ids: Ids {
                        group: ids("MusicBrainzReleaseGroup").first().copied().filter(|_| album), // (not shown)
                        release: ids("MusicBrainzAlbum").first().copied().filter(|_| album),      // (not shown)
                        artists: ids(if album { "MusicBrainzAlbumArtist" } else { "MusicBrainzArtist" }), // (not shown)
                    },
                    by: if album { by } else { String::new() },
                    year: entry.production_year.filter(|_| album),
                    songs: entry.child_count.filter(|_| album),
                    // (Without a picture there is no tag, and the address answers "not found".)
                    pictured: entry.image_tags.iter().flatten().any(|(kind, _)| kind == "Primary"), // (not shown)
                    name: entry.name,
                    key: entry.id,
                }
            });
            Ok(Page { items: items.collect(), sent, all: answer.total_record_count })
        })
    };
    let artists = list(&format!("/Artists/AlbumArtists?UserId={user}&Fields=ProviderIds"), false)?; // (not shown)
    let albums = list(
        &format!("/Users/{user}/Items?Recursive=true&IncludeItemTypes=MusicAlbum&Fields=ProviderIds,ProductionYear,ChildCount"), // (not shown)
        true,
    )?;
    Ok((artists, albums))
}

/// The ids in a field. Several artists' stand in one, with whatever between them.
fn several(ids: &str) -> impl Iterator<Item = Id> + '_ {
    ids.split(|c: char| !c.is_ascii_hexdigit() && c != '-').filter_map(Id::parse)
}

fn of_plex(http: &dyn Http, server: &Server) -> Result<(Vec<Item>, Vec<Item>)> {
    #[derive(Deserialize)]
    struct Answer<T> {
        #[serde(rename = "MediaContainer")]
        inside: T,
    }
    #[derive(Deserialize)]
    struct Sections {
        #[serde(rename = "Directory", default)]
        all: Vec<Section>,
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
        #[serde(rename = "totalSize")]
        many: Option<usize>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Entry {
        rating_key: String,
        title: String,
        parent_title: Option<String>,
        #[serde(default, deserialize_with = "number")]
        year: Option<u16>,
        #[serde(default, deserialize_with = "number")]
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
    let (mut artists, mut albums) = (Vec::new(), Vec::new());
    for section in sections.inside.all {
        if section.kind != "artist" || !plain(&section.key) {
            continue;
        }
        let list = |album: bool| {
            whole(|start| {
                let path = format!(
                    "/library/sections/{}/all?type={}&includeGuids=1&X-Plex-Container-Start={start}&X-Plex-Container-Size={AT_ONCE}",
                    section.key,
                    if album { 9 } else { 8 }
                );
                let answer: Answer<Listed> = serde_json::from_str(&get(&path)?)?;
                let sent = answer.inside.all.len();
                let entries = each::<Entry>(answer.inside.all).filter(|entry| plain(&entry.rating_key));
                let items = entries.map(|entry| {
                    // `mbid://26b9fc4b-…`: of an album it is the edition's, not the group's.
                    let mut ids = entry.ids.iter().filter_map(|guid| Id::parse(guid.id.strip_prefix("mbid://")?));
                    Item {
                        ids: if album {
                            Ids { release: ids.next(), ..Ids::default() }
                        } else {
                            Ids { artists: ids.collect(), ..Ids::default() }
                        },
                        by: entry.parent_title.unwrap_or_default(),
                        year: entry.year.filter(|_| album),
                        songs: entry.leaf_count.filter(|_| album),
                        // (Plex hands out no picture without the key.)
                        pictured: false,
                        name: entry.title,
                        key: entry.rating_key,
                    }
                });
                Ok(Page { items: items.collect(), sent, all: answer.inside.many })
            })
        };
        artists.extend(list(false)?);
        albums.extend(list(true)?);
    }
    Ok((artists, albums))
}

fn odd(server: &Server) -> Error {
    told(Error::Parse(String::new()), server)
}

fn of_subsonic(http: &dyn Http, server: &Server) -> Result<(Vec<Item>, Vec<Item>)> {
    #[derive(Deserialize)]
    struct Index {
        #[serde(default)]
        artist: serde_json::Value,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Entry {
        #[serde(deserialize_with = "key")]
        id: String,
        name: String,
        artist: Option<String>,
        /// All of them, where there are several.
        display_artist: Option<String>,
        #[serde(default, deserialize_with = "number")]
        year: Option<u16>,
        /// When the album first came out, where `year` is the edition's.
        original_release_date: Option<Date>,
        #[serde(default, deserialize_with = "number")]
        song_count: Option<u32>,
        music_brainz_id: Option<String>,
    }
    #[derive(Deserialize)]
    struct Date {
        #[serde(default, deserialize_with = "number")]
        year: Option<u16>,
    }
    let item = |entry: Entry, album: bool| {
        let id = entry.music_brainz_id.as_deref().and_then(Id::parse);
        let first = entry.original_release_date.and_then(|date| date.year).filter(|year| *year > 0);
        // (One that knows none may say nought.)
        let year = first.or(entry.year.filter(|year| *year > 0));
        let by = entry.display_artist.filter(|by| !by.is_empty()).or(entry.artist).unwrap_or_default();
        Item {
            key: entry.id,
            name: entry.name,
            by: if album { by } else { String::new() },
            year: year.filter(|_| album),
            // (Of an album it is the edition's, not the group's.)
            ids: if album {
                Ids { release: id, ..Ids::default() }
            } else {
                Ids { artists: id.into_iter().collect(), ..Ids::default() }
            },
            songs: entry.song_count.filter(|_| album),
            // (A picture is asked for like all else, with the sign-in in its address.)
            pictured: false,
        }
    };
    // (Its key only ever goes into the address of a page, and each kind of server writes
    // them in its own way.)
    let good = |entry: &Entry| !entry.id.is_empty() && entry.id.len() <= 200 && !entry.name.is_empty();
    // (The first servers were written in XML, and say a list of one as the one itself.)
    let list = |all: Option<serde_json::Value>| match all {
        Some(serde_json::Value::Array(all)) => all,
        Some(one @ serde_json::Value::Object(_)) => vec![one],
        _ => Vec::new(),
    };
    // Without the part that was asked for it is no answer: not "there is nothing".
    let part = |mut answer: serde_json::Value, name: &str, of: &str| {
        let part = answer.get_mut(name).ok_or_else(|| odd(server))?;
        Ok::<_, Error>(list(part.get_mut(of).map(serde_json::Value::take)))
    };
    let all: Vec<serde_json::Value> = part(subsonic::ask(http, server, "getArtists", "")?, "artists", "index")?; // (not shown)
    let all: Vec<_> = each::<Index>(all).flat_map(|index| list(Some(index.artist))).collect();
    let sent = all.len();
    let artists: Vec<Item> = each::<Entry>(all).filter(good).map(|entry| item(entry, false)).collect();
    if artists.is_empty() && sent > 0 {
        return Err(odd(server));
    }
    let albums = whole(|start| {
        let more = format!("type=alphabeticalByName&size={AT_ONCE}&offset={start}");
        let all = part(subsonic::ask(http, server, "getAlbumList2", &more)?, "albumList2", "album")?; // (not shown)
        let sent = all.len();
        let items = each::<Entry>(all).filter(good).map(|entry| item(entry, true)).collect();
        // (It never says how many there are, and may send fewer at once than it was asked
        // for: the end is where nothing more comes.)
        Ok(Page { items, sent, all: Some(usize::MAX) })
    });
    let albums = albums.map_err(|e| if matches!(e, Error::Parse(_)) { odd(server) } else { e })?;
    Ok((artists, albums))
}

impl Shelf {
    /// This album on the server.
    ///
    /// By MusicBrainz's id where the server knows it. What it knows by another id is
    /// another album, whatever its name; what it knows none of is told by its name, in
    /// any edition ("Discovery (Remastered)"), and who it is by, where the year agrees:
    ///
    /// * never one from before the album came out;
    /// * a later one is taken for a new edition of it, except where artists use one name
    ///   again and again: albums called like the artist, live ones and compilations, and
    ///   everything by various artists. These need the album's own year.
    ///
    /// The song an album is named after often came out as a single in the same year, so one
    /// or two songs are not taken for the album, nor many for the single.
    pub fn album(&self, album: &Album) -> Option<&Item> {
        let known = self.albums.iter().filter(|item| item.ids.group == Some(album.id));
        if let Some(item) = known.max_by_key(|item| item.songs) {
            return Some(item);
        }
        let (name, by) = (said(&album.name), who(&album.by));
        let edition_of = bare(&album.name, album.kind);
        if name.is_empty() || by.is_empty() {
            return None;
        }
        let again = matches!(album.kind, Kind::Live | Kind::Compilation) || by == VARIOUS || person(&album.name) == by;
        let starts = first(&edition_of);
        let fits = |item: &&Item| {
            item.ids.group.is_none()
                // (Told apart by this alone, most of a hundred thousand cost next to nothing.)
                && (starts.is_none() || first(&item.name) == starts)
                && match (album.year(), item.year) {
                    (Some(ours), Some(theirs)) => theirs.saturating_add(1) >= ours && (theirs <= ours.saturating_add(1) || !again),
                    _ => !again,
                }
                && match (album.kind, item.songs) {
                    (_, None) => album.kind != Kind::Single,
                    (Kind::Single, Some(songs)) => songs <= 6,
                    (Kind::Ep | Kind::Remix, Some(_)) => true,
                    (_, Some(songs)) => songs > 2,
                }
                && bare(&item.name, album.kind) == edition_of
                && who(&item.by) == by
        };
        self.albums.iter().filter(fits).min_by_key(|item| {
            let apart = album.year().zip(item.year).map_or(u16::MAX, |(ours, theirs)| ours.abs_diff(theirs));
            (said(&item.name) != name, apart, std::cmp::Reverse(item.songs))
        })
    }

    /// This artist on the server: by MusicBrainz's id, and by name where the server knows
    /// none (there is more than one Nirvana).
    pub fn artist(&self, artist: &Artist) -> Option<&Item> {
        self.artists.iter().find(|item| item.ids.artists.contains(&artist.id)).or_else(|| {
            let name = person(&artist.name);
            self.artists
                .iter()
                .find(|item| item.ids.artists.is_empty() && !name.is_empty() && person(&item.name) == name)
        })
    }

    /// Its picture, from the server itself, where that hands them out without a sign-in
    /// (Jellyfin and Emby do).
    pub fn cover(&self, item: &Item) -> Option<String> {
        item.pictured.then(|| format!("{}/Items/{}/Images/Primary?maxWidth=400", self.address, url_encode(&item.key)))
    }

    /// Where the item is opened, and played: the server's own page of it, in the browser.
    pub fn link(&self, item: &Item) -> String {
        let (at, key, server) = (&self.address, url_encode(&item.key), url_encode(&self.server));
        match self.software {
            Software::Jellyfin => format!("{at}/web/#/details?id={key}&serverId={server}"),
            Software::Emby => format!("{at}/web/index.html#!/item?id={key}&serverId={server}"),
            Software::Plex => {
                format!("https://app.plex.tv/desktop/#!/server/{server}/details?key=%2Flibrary%2Fmetadata%2F{key}")
            }
            // (Only its own page is known. Others have one or none, and no common address.)
            Software::Subsonic if self.server.starts_with(NAVIDROME) => {
                let artist = self.artists.iter().any(|one| one.key == item.key);
                format!("{at}/app/#/{}/{key}/show", if artist { "artist" } else { "album" })
            }
            Software::Subsonic => at.clone(),
        }
    }

    /// (The movies' list is in the same folder, as `jellyfin-….json`.)
    fn file(folder: &Path, software: Software, server: &str) -> PathBuf {
        let plain: String = server.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(64).collect();
        folder.join(format!("music-{}-{plain}.json", software.id()))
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

    /// Drop the lists of servers that are none of these ([`crate::watch::shelf::Shelf::only`]).
    pub fn only(folder: &Path, servers: &[Server]) {
        let kept: Vec<PathBuf> =
            servers.iter().map(|server| Shelf::file(folder, server.software, &server.id)).collect();
        let ours = |path: &Path| {
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
            name.ends_with(".json") && Software::ALL.iter().any(|one| name.starts_with(&format!("music-{}-", one.id())))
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

const VARIOUS: &str = " various artists "; // (not shown)

/// A name as it is compared. One without a letter in it ("( )", "÷", "!!!") is its marks.
fn said(name: &str) -> String {
    match folded(name) {
        none if none.is_empty() => name.split_whitespace().collect(),
        name => name,
    }
}

/// The first letter of a name, as [`said`] has it.
fn first(name: &str) -> Option<char> {
    let (at, letter) = name.char_indices().find(|(_, c)| c.is_alphanumeric() || *c == '&')?;
    if letter.is_ascii_alphanumeric() {
        return Some(letter.to_ascii_lowercase());
    }
    // (With what follows: the letter's marks may be written behind it.)
    folded(&name[at..]).trim_start().chars().next()
}

/// An artist's name, as different people write it: "The Beatles" and "Beatles", "Simon &
/// Garfunkel" and "Simon and Garfunkel".
fn person(name: &str) -> String {
    let said = said(name).replace(" and ", " ");
    match said.strip_prefix(" the ") {
        Some(rest) if !rest.is_empty() => format!(" {rest}"),
        _ => said,
    }
}

/// Who an album is by, without the guests, whom only some write there.
fn who(by: &str) -> String {
    let person = person(by);
    let guests = [" feat ", " ft ", " featuring "].iter().filter_map(|word| person.find(word)).min();
    match guests {
        Some(at) if at > 0 => format!("{} ", &person[..at]),
        _ if [" various ", " va "].contains(&person.as_str()) => VARIOUS.to_string(),
        _ => person,
    }
}

/// An album's name without what only says which edition it is: "Discovery (Remastered)",
/// "Discovery [Deluxe Edition]", "Discovery - 20th Anniversary Edition".
///
/// Every word there has to be one of an edition's: "Red (Taylor's Version)" and "Alive
/// (Live)" are albums of their own.
fn bare(name: &str, kind: Kind) -> String {
    let mut left = name.trim();
    // (Apple writes these behind the name.)
    let ending = match kind {
        Kind::Single => " - Single", // (not shown)
        Kind::Ep => " - EP",         // (not shown)
        _ => "",
    };
    left = left.strip_suffix(ending).unwrap_or(left);
    loop {
        let start = match left.chars().last() {
            Some(')') => left.rfind('('),
            Some(']') => left.rfind('['),
            _ => left.rfind(" - "),
        };
        match start {
            Some(at) if !left[..at].trim().is_empty() && edition(&left[at..]) => left = left[..at].trim_end(),
            _ => return said(left),
        }
    }
}

fn edition(words: &str) -> bool {
    const TELLING: &[&str] = &[
        "anniversary",
        "bonus",
        "cd",
        "clean",
        "collectors",
        "deluxe",
        "disc",
        "disk",
        "edition",
        "expanded",
        "explicit",
        "limited",
        "mono",
        "reissue",
        "reissued",
        "remaster",
        "remastered",
        "remasters",
        "special",
        "stereo",
        "version",
    ];
    const BESIDE: &[&str] = &[
        "and",
        "digital",
        "european",
        "international",
        "japan",
        "japanese",
        "original",
        "recording",
        "standard",
        "super",
        "the",
        "track",
        "tracks",
        "uk",
        "us",
        "with",
    ];
    let words = folded(words);
    let words = || words.split_whitespace();
    // (A year, "20th", or which disc.)
    let number = |word: &str| word.starts_with(|c: char| c.is_ascii_digit());
    words().any(|word| TELLING.contains(&word))
        && words().all(|word| TELLING.contains(&word) || BESIDE.contains(&word) || number(word))
}

#[cfg(test)]
mod tests;
