//! What the person has on their own book server: Audiobookshelf, Kavita, Komga, or any other
//! that hands out an OPDS catalogue (Calibre, Calibre-Web).
//!
//! As with movies (`watch::shelf`), the whole list is asked for once, kept on this device,
//! and looked in for every title shown.
//!
//! * Audiobookshelf: `/api/libraries`, then `/api/libraries/{id}/items`, 500 at a time.
//! * Komga: `/api/v1/series` and `/api/v1/books`, 500 at a time. A series of comics is one
//!   item. Books are one each, whatever folder they are in: Komga calls the folder a series.
//! * Kavita: its OPDS catalogue, which goes by the same key as the rest and says more of a
//!   series than its own list does.
//! * Any other: its catalogue's list of what came last, which has everything in it, and
//!   without one, the folders one after another.
//!
//! Signing in is in `crumpet-fetch-accounts` (`book_server`).
//!
//! [Run against Audiobookshelf 3.0.1, Kavita 0.9.2, Komga and Calibre-Web in containers on
//! 2026-12-29, each with three books, one of them also as an audiobook, and a comic in two
//! volumes. Calibre's own server was not tried.]

use super::{opds, plain, Ask, BookId, Form, Kind, Title};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::path::{Path, PathBuf};

/// What every server's plugin id begins with: `server:kavita`. The same as a movie server's
/// (`watch::shelf::PLUGIN`): to the person both are their own server.
pub const PLUGIN: &str = "server:"; // (not shown)

/// How many are asked for at once, and how many at most.
const AT_ONCE: usize = 500;
const MOST: usize = 100_000;
/// How many folders of a catalogue are opened to find its books, where it has no list of
/// them all.
const FOLDERS: usize = 300;
/// What Komga calls the newest, in small letters.
const RECENT: &str = "recently added"; // (not shown)
/// How many pages of one list are asked for. (A catalogue that makes up a new address for
/// every next page would never end.)
const PAGES: usize = 5_000;
/// The most one page of a catalogue may be.
const PAGE: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Software {
    Audiobookshelf,
    Kavita,
    Komga,
    /// Anything else with an OPDS catalogue.
    Catalogue,
}

impl Software {
    pub const ALL: [Software; 4] = [Software::Audiobookshelf, Software::Kavita, Software::Komga, Software::Catalogue];

    pub fn name(self) -> &'static str {
        match self {
            Software::Audiobookshelf => "Audiobookshelf", // (not shown)
            Software::Kavita => "Kavita",                 // (not shown)
            Software::Komga => "Komga",                   // (not shown)
            Software::Catalogue => "Calibre or another OPDS catalogue",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Software::Audiobookshelf => "audiobookshelf", // (not shown)
            Software::Kavita => "kavita",                 // (not shown)
            Software::Komga => "komga",                   // (not shown)
            Software::Catalogue => "opds",                // (not shown)
        }
    }

    /// What a client's list of plugins calls it: `server:komga`.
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
    /// What it calls itself, or its address where it has no name.
    pub name: String,
    /// `http://192.168.1.10:13378`, without a slash at the end. A catalogue's is the address
    /// of its first page.
    pub address: String,
    /// The name of the person's account there. Empty where none is needed.
    pub who: String,
    /// What it is asked with: Kavita's and Komga's key, what a catalogue's requests are
    /// signed with. Of Audiobookshelf what the next key is asked for with. Kept with the
    /// sign-ins, never with the list.
    pub token: String,
}

/// (The token is left out, so that no log has it.)
impl fmt::Debug for Server {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Server {{ {:?} {} }}", self.software, self.address)
    }
}

/// A book, audiobook or series of comics on a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// Its key there.
    pub key: String,
    pub kind: Kind,
    pub name: String,
    /// Another name it has there: its folder's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub also: Option<String>,
    pub by: Vec<String>,
    pub year: Option<u16>,
    pub about: String,
    /// How many volumes or chapters of a series are there.
    pub parts: Option<u32>,
    /// An audiobook's length.
    pub minutes: Option<u32>,
    /// The youngest age it is for, where the server says.
    pub min_age: Option<u8>,
    /// Its picture, where the server hands those out without a key (Audiobookshelf does).
    pub cover: Option<String>,
    /// Where it is opened, in the browser.
    pub page: String,
}

/// What is on one server, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shelf {
    pub software: Software,
    /// The server it was read from, and the account it was read as.
    pub address: String,
    pub who: String,
    pub name: String,
    pub items: Vec<Item>,
    /// When it was read, in seconds since 1970.
    pub read: u64,
}

/// An error of a server's, told without the address it was asked by, which may have the
/// key in it.
pub fn told(e: Error, name: &str, address: &str) -> Error {
    match e {
        Error::Status { code: 401 | 403, .. } => {
            crate::told::Told::new(format!("{name} no longer accepts your sign-in. Sign in again.")).into()
        }
        Error::Status { code, .. } => Error::Status { code, url: address.to_string() },
        Error::NotFound(_) => Error::Status { code: 404, url: address.to_string() },
        Error::PlainHttp { host, .. } => Error::PlainHttp { url: address.to_string(), host },
        Error::Parse(_) => Error::Parse(format!("{name} did not answer as it should.")),
        _ => Error::Network(format!("{name} could not be reached. It may be off, or on another network.")),
    }
}

/// Read everything there is on a server. For Audiobookshelf, `key` is one that is good for
/// now (`book_server::refresh` asks for it); for any other, the server's own token.
pub fn read(http: &dyn Http, server: &Server, key: &str) -> Result<Shelf> {
    let mut items = match server.software {
        Software::Audiobookshelf => of_audiobookshelf(http, &server.address, key),
        Software::Kavita => of_kavita(http, &server.address, key),
        Software::Komga => of_komga(http, &server.address, key),
        Software::Catalogue => of_catalogue(http, &server.address, key),
    }
    .map_err(|e| told(e, &server.name, &server.address))?;
    items.retain(|item| !item.name.is_empty());
    items.sort_by_cached_key(|item| (plain(&item.name), item.key.clone()));
    Ok(Shelf {
        software: server.software,
        address: server.address.clone(),
        who: server.who.clone(),
        name: server.name.clone(),
        items,
        read: crate::library::now_unix(),
    })
}

/// A key of an item: it goes into addresses.
fn is_plain(key: &str) -> bool {
    !key.is_empty() && key.len() <= 64 && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

/// Entries of a list, without those that are not as they should be.
fn those<T: serde::de::DeserializeOwned>(all: Vec<serde_json::Value>) -> impl Iterator<Item = T> {
    all.into_iter().filter_map(|one| serde_json::from_value(one).ok())
}

fn names(said: &str) -> Vec<String> {
    said.split(", ").map(str::trim).filter(|name| !name.is_empty()).map(str::to_string).collect()
}

fn of_audiobookshelf(http: &dyn Http, at: &str, key: &str) -> Result<Vec<Item>> {
    #[derive(Deserialize)]
    struct Libraries {
        libraries: Vec<serde_json::Value>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Library {
        id: String,
        #[serde(default)]
        media_type: String,
    }
    #[derive(Deserialize)]
    struct Listed {
        results: Vec<serde_json::Value>,
    }
    #[derive(Deserialize)]
    struct Entry {
        id: String,
        media: Media,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Media {
        metadata: About,
        #[serde(default)]
        num_tracks: u32,
        #[serde(default)]
        duration: Option<f64>,
        #[serde(default)]
        ebook_format: Option<String>,
        #[serde(default)]
        cover_path: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct About {
        title: Option<String>,
        #[serde(default)]
        author_name: Option<String>,
        #[serde(default)]
        published_year: Option<String>,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        explicit: Option<bool>,
    }
    let signed = format!("Bearer {key}"); // (not shown)
    let libraries: Libraries = serde_json::from_str(&http.get_signed(&format!("{at}/api/libraries"), &signed)?)?;
    let mut items = Vec::new();
    // (Podcasts are left out: they are not books.)
    for library in those::<Library>(libraries.libraries).filter(|one| one.media_type == "book" && is_plain(&one.id)) {
        for page in 0..MOST / AT_ONCE {
            let url = format!("{at}/api/libraries/{}/items?limit={AT_ONCE}&page={page}&minified=1", library.id);
            let listed: Listed = serde_json::from_str(&http.get_signed(&url, &signed)?)?;
            let here = listed.results.len();
            for entry in those::<Entry>(listed.results).filter(|entry| is_plain(&entry.id)) {
                let Media { metadata: about, num_tracks, duration, ebook_format, cover_path } = entry.media;
                let written = ebook_format.as_deref().filter(|format| !format.is_empty());
                let comic = written.is_some_and(|format| ["cbz", "cbr"].contains(&format)); // (not shown)
                let item = Item {
                    kind: Kind::Audiobook,
                    name: about.title.unwrap_or_default(),
                    also: None,
                    by: names(&about.author_name.unwrap_or_default()),
                    year: about.published_year.as_deref().and_then(super::year),
                    about: super::short(&about.description.unwrap_or_default()),
                    parts: None,
                    minutes: duration.filter(|long| *long >= 60.0).map(|long| (long / 60.0) as u32),
                    min_age: about.explicit.unwrap_or_default().then_some(18),
                    cover: cover_path
                        .is_some_and(|path| !path.is_empty())
                        .then(|| format!("{at}/api/items/{}/cover?width=400", entry.id)),
                    page: format!("{at}/item/{}", entry.id),
                    key: entry.id,
                };
                // (One may be there both to hear and to read.)
                if written.is_some() {
                    let kind = if comic { Kind::Comic } else { Kind::Book };
                    items.push(Item { kind, minutes: None, ..item.clone() });
                }
                if num_tracks > 0 {
                    items.push(item);
                }
            }
            if here < AT_ONCE {
                break;
            }
        }
    }
    Ok(items)
}

/// Every page of one of Komga's lists.
fn komga<T: serde::de::DeserializeOwned>(http: &dyn Http, at: &str, list: &str, key: &str) -> Result<Vec<T>> {
    #[derive(Deserialize)]
    struct Listed {
        content: Vec<serde_json::Value>,
        #[serde(default)]
        last: bool,
    }
    let mut all = Vec::new();
    for page in 0..MOST / AT_ONCE {
        let url = format!("{at}/api/v1/{list}?size={AT_ONCE}&page={page}&deleted=false");
        let listed: Listed = serde_json::from_str(&http.get_with_key(&url, "X-API-Key", key)?)?; // (not shown)
        let done = listed.last || listed.content.is_empty();
        all.extend(those::<T>(listed.content));
        if done {
            break;
        }
    }
    Ok(all)
}

fn of_komga(http: &dyn Http, at: &str, key: &str) -> Result<Vec<Item>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Series {
        id: String,
        name: String,
        #[serde(default)]
        books_count: u32,
        metadata: About,
        #[serde(default)]
        books_metadata: About,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Book {
        id: String,
        series_id: String,
        media: Media,
        metadata: About,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Media {
        #[serde(default)]
        media_type: Option<String>,
    }
    #[derive(Default, Deserialize)]
    #[serde(default, rename_all = "camelCase")]
    struct About {
        title: String,
        summary: String,
        age_rating: Option<u8>,
        release_date: Option<String>,
        authors: Vec<Author>,
    }
    #[derive(Deserialize)]
    struct Author {
        name: String,
        #[serde(default)]
        role: String,
    }
    impl About {
        fn by(&self) -> Vec<String> {
            let mut by: Vec<String> = Vec::new();
            for author in self.authors.iter().filter(|one| ["writer", "penciller"].contains(&one.role.as_str())) {
                if !by.contains(&author.name) {
                    by.push(author.name.clone());
                }
            }
            by
        }
        fn year(&self) -> Option<u16> {
            self.release_date.as_deref().and_then(super::year)
        }
    }
    let series: Vec<Series> = komga(http, at, "series", key)?;
    let books: Vec<Book> = komga(http, at, "books", key)?;
    let ages: BTreeMap<&str, u8> =
        series.iter().filter_map(|one| Some((one.id.as_str(), one.metadata.age_rating?))).collect();
    let mut written = BTreeSet::new();
    let mut items = Vec::new();
    for book in &books {
        let sort = book.media.media_type.as_deref().unwrap_or_default();
        if !["application/epub+zip", "application/pdf"].contains(&sort) || !is_plain(&book.id) {
            continue;
        }
        written.insert(book.series_id.as_str());
        items.push(Item {
            key: book.id.clone(),
            kind: Kind::Book,
            name: book.metadata.title.clone(),
            also: None,
            by: book.metadata.by(),
            year: book.metadata.year(),
            about: super::short(&book.metadata.summary),
            parts: None,
            minutes: None,
            min_age: ages.get(book.series_id.as_str()).copied(),
            cover: None,
            page: format!("{at}/book/{}", book.id),
        });
    }
    items.extend(series.iter().filter(|one| !written.contains(one.id.as_str()) && is_plain(&one.id)).map(|one| {
        let named = !one.metadata.title.is_empty();
        let about = if one.metadata.summary.is_empty() { &one.books_metadata } else { &one.metadata };
        Item {
            key: one.id.clone(),
            kind: Kind::Comic,
            name: if named { one.metadata.title.clone() } else { one.name.clone() },
            also: Some(one.name.clone()).filter(|name| named && *name != one.metadata.title),
            by: one.books_metadata.by(),
            year: one.books_metadata.year(),
            about: super::short(&about.summary),
            parts: Some(one.books_count).filter(|count| *count > 0),
            minutes: None,
            min_age: one.metadata.age_rating,
            cover: None,
            page: format!("{at}/series/{}", one.id),
        }
    }));
    Ok(items)
}

/// Read a page of a catalogue, signed where there is something to sign with. The key goes
/// to the catalogue's own address and nowhere else, wherever a page of it leads.
fn feed(http: &dyn Http, root: &str, url: &str, signed: &str) -> Result<opds::Feed> {
    let text = if signed.is_empty() || origin(root) != origin(url) {
        http.get_private(url)?
    } else {
        // (`get_signed` asks for JSON, which some catalogues answer with an error.)
        let (bytes, _) = http.get_signed_bytes(url, signed, &[], PAGE)?;
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let mut read = opds::parse(&text, url)?;
    // A server behind another that adds the encryption may name its own pages without it.
    let host = |url: &str| origin(url).split_once("://").map_or(String::new(), |(_, host)| host.to_string());
    let (from, own) = (host(root), origin(root).to_string());
    let same_way = |there: &mut String| {
        if host(there) == from && origin(there) != own {
            *there = format!("{own}{}", &there[origin(there).len()..]);
        }
    };
    read.next.iter_mut().chain(&mut read.newest).for_each(same_way);
    for entry in &mut read.entries {
        entry.inside.iter_mut().chain(&mut entry.page).chain(&mut entry.cover).for_each(same_way);
        entry.files.iter_mut().for_each(|file| same_way(&mut file.url));
    }
    Ok(read)
}

/// `http://nas:8083`
fn origin(url: &str) -> &str {
    let from = url.find("://").map_or(0, |at| at + 3);
    url[from..].find(['/', '?', '#']).map_or(url, |at| &url[..from + at])
}

/// Read the first page of a catalogue: what signing in tries.
pub fn catalogue(http: &dyn Http, root: &str, signed: &str) -> Result<opds::Feed> {
    feed(http, root, root, signed)
}

/// A page and all that follow it, as far as they are at the catalogue's own address: a
/// catalogue on the internet has no business naming something in the person's home.
fn pages(
    http: &dyn Http,
    root: &str,
    first: opds::Feed,
    signed: &str,
    most: usize,
    take: &mut dyn FnMut(opds::Entry),
) -> Result<()> {
    let (mut page, mut seen, mut taken) = (first, BTreeSet::new(), 0);
    for _ in 0..PAGES {
        let here = page.entries.len();
        taken += here;
        page.entries.into_iter().for_each(&mut *take);
        let next = page.next.filter(|next| origin(next) == origin(root) && here > 0 && taken < most);
        // (One that leads back to a page before it would never end.)
        let Some(next) = next.filter(|next| seen.insert(next.clone())) else { break };
        page = feed(http, root, &next, signed)?;
    }
    Ok(())
}

fn of_kavita(http: &dyn Http, at: &str, key: &str) -> Result<Vec<Item>> {
    let root = format!("{at}/api/opds/{}/libraries", url_encode(key));
    let mut items = Vec::new();
    for library in feed(http, &root, &root, "")?.entries {
        // `/api/opds/{key}/libraries/3`
        let Some(inside) = library.inside.filter(|inside| origin(inside) == origin(at)) else { continue };
        let number = inside.split('?').next().and_then(|path| path.rsplit('/').next()).unwrap_or_default();
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let first = feed(http, &root, &inside, "")?;
        pages(http, &root, first, "", MOST, &mut |entry| {
            if !is_plain(&entry.id) {
                return;
            }
            // "Format: Epub     Summary: ..."
            let (format, about) = entry.about.split_once("Summary:").unwrap_or((&entry.about, "")); // (not shown)
            let format = format.to_ascii_lowercase();
            let book = ["epub", "pdf"].iter().any(|sort| format.contains(sort)); // (not shown)
            items.push(Item {
                kind: if book { Kind::Book } else { Kind::Comic },
                name: entry.name,
                also: None,
                by: entry.by,
                year: entry.year,
                about: about.trim().to_string(),
                parts: None,
                minutes: None,
                // (It leaves out by itself what the person's account is too young for.)
                min_age: None,
                // (Its pictures' addresses have the key in them.)
                cover: None,
                page: format!("{at}/library/{number}/series/{}", entry.id),
                key: entry.id,
            });
        })?;
    }
    Ok(items)
}

/// The list in a catalogue that has all its books: what came last comes first in it, and
/// everything else after that.
fn whole(first: &opds::Feed) -> Option<String> {
    let folders = || first.entries.iter().filter_map(|entry| Some((entry, entry.inside.clone()?)));
    first.newest.clone().or_else(|| {
        // Calibre-Web's `/opds/new`, Calibre's "By Newest", Komga's "Latest books".
        let says = |entry: &opds::Entry, word: &str| entry.name.to_lowercase().contains(word);
        let new = |url: &str| url.split('?').next().is_some_and(|path| path.trim_end_matches('/').ends_with("/new"));
        let found = folders().find(|(_, inside)| new(inside));
        let found = found.or_else(|| folders().find(|(entry, _)| says(entry, "newest"))); // (not shown)
        found.or_else(|| folders().find(|(entry, _)| says(entry, RECENT))).map(|(_, inside)| inside)
        // (not shown)
    })
}

fn of_catalogue(http: &dyn Http, root: &str, signed: &str) -> Result<Vec<Item>> {
    let first = feed(http, root, root, signed)?;
    // Somebody else's catalogue may be a library of thousands: of one that is neither at
    // home nor asks who this is, only what is on its first pages.
    let own = !signed.is_empty() || crate::http::is_local(root);
    let (most, folders) = if own { (MOST, FOLDERS) } else { (100, 0) };
    let mut found: BTreeMap<String, Item> = BTreeMap::new();
    let mut waiting = VecDeque::new();
    let mut take = |entry: opds::Entry, waiting: &mut VecDeque<String>| match (entry.kind(), entry.inside.clone()) {
        (Some(kind), _) => {
            let item = of_entry(entry, kind, root);
            found.entry(item.key.clone()).or_insert(item);
        }
        (None, Some(inside)) => waiting.push_back(inside),
        (None, None) => {}
    };
    if let Some(list) = whole(&first).filter(|list| origin(list) == origin(root)) {
        let list = feed(http, root, &list, signed)?;
        let mut deeper = VecDeque::new();
        pages(http, root, list, signed, most, &mut |entry| take(entry, &mut deeper))?;
    } else {
        let mut seen = BTreeSet::from([root.to_string()]);
        pages(http, root, first, signed, most, &mut |entry| take(entry, &mut waiting))?;
        while let Some(inside) = waiting.pop_front().filter(|_| seen.len() <= folders) {
            if origin(&inside) != origin(root) || !seen.insert(inside.clone()) {
                continue;
            }
            // (A folder that does not open is no reason to lose the others.)
            let Ok(page) = feed(http, root, &inside, signed) else { continue };
            pages(http, root, page, signed, most, &mut |entry| take(entry, &mut waiting))?;
        }
    }
    Ok(found.into_values().collect())
}

fn of_entry(entry: opds::Entry, kind: Kind, root: &str) -> Item {
    let file = entry.files.first().map(|file| file.url.clone()).unwrap_or_default();
    let page = entry.page.or_else(|| page_of_file(&file)).unwrap_or(file);
    Item {
        key: if entry.id.is_empty() { page.clone() } else { entry.id },
        kind,
        name: entry.name,
        also: None,
        by: entry.by,
        year: entry.year,
        about: entry.about,
        parts: None,
        minutes: None,
        min_age: None,
        // (One at home may want the sign-in for its pictures too, which a picture's address
        // does not have. One on the internet names no picture at home.)
        cover: entry.cover.filter(|cover| {
            let is_local = crate::http::is_local;
            origin(cover) != origin(root) && (is_local(root) || (cover.starts_with("https://") && !is_local(cover)))
        }),
        page,
    }
}

/// The page of a book whose catalogue names only its files. Calibre-Web: from
/// `/opds/download/12/epub/` to `/book/12`.
fn page_of_file(file: &str) -> Option<String> {
    let (site, rest) = file.split_once("/opds/download/")?;
    let number = rest.split('/').next().filter(|number| number.bytes().all(|b| b.is_ascii_digit()))?;
    (!number.is_empty()).then(|| format!("{site}/book/{number}"))
}

impl Item {
    /// What a line under its name says it is.
    pub fn form(&self) -> Form {
        match self.kind {
            Kind::Book => Form::Book,
            Kind::Audiobook => Form::Audiobook,
            Kind::Comic => Form::Comic,
        }
    }

    /// Is this the title a page is about? The same name, and one maker in common where both
    /// sides say who made it.
    fn is(&self, names: &[Name], by: &[BTreeSet<String>]) -> bool {
        let own = [Some(&self.name), self.also.as_ref()].into_iter().flatten().map(|name| Name::of(name));
        let same: Vec<Name> = own.filter(|own| names.iter().any(|name| name.is(own))).collect();
        if same.is_empty() {
            return false;
        }
        let makers: Vec<BTreeSet<String>> = self.by.iter().map(|name| parts(name)).collect();
        if self.kind != Kind::Comic {
            return by.is_empty()
                || makers.is_empty()
                || makers.iter().any(|own| by.iter().any(|other| alike(own, other)));
        }
        // A comic's makers are written in too many ways to ask for: a Japanese name in letters
        // of ours is spelled differently from one list to the next, and many have a pen name.
        // Only a name of one word, which two comics may well have, wants one word in common,
        // where both sides use our letters.
        let ours = |all: &[BTreeSet<String>]| all.iter().flatten().any(|word| word.is_ascii());
        let shared = || makers.iter().flatten().any(|word| by.iter().any(|other| other.contains(word)));
        same.iter().any(|name| !name.one_word) || !ours(&makers) || !ours(by) || shared()
    }
}

/// A name as it is compared.
pub(super) struct Name {
    whole: String,
    /// It is a word like any other: "Emma", "Pluto".
    one_word: bool,
    subtitle: Option<Subtitle>,
}

/// What stands before it, and it, without an "or" at its start.
struct Subtitle {
    before: String,
    words: Vec<String>,
}

impl Name {
    pub(super) fn of(name: &str) -> Name {
        // ("Dune (Penguin)": what is in brackets is about the edition.)
        let bare = name.split('(').next().filter(|bare| !plain(bare).is_empty()).unwrap_or(name);
        // ("Re:Zero" has no subtitle.)
        let cut = [": ", ";"].iter().filter_map(|mark| bare.split_once(*mark)).min_by_key(|(before, _)| before.len());
        let subtitle = cut.map(|(before, after)| {
            let words: Vec<&str> = after.split_whitespace().collect();
            let or = words.first().is_some_and(|word| ["or", "or,"].contains(&word.to_lowercase().as_str()));
            let words = &words[usize::from(or)..];
            let words = words.iter().map(|word| plain(word)).filter(|word| !word.is_empty());
            Subtitle { before: plain(before), words: words.collect() }
        });
        let subtitle = subtitle.filter(|cut| !cut.before.is_empty() && !cut.words.is_empty());
        Name { whole: plain(bare), one_word: bare.split_whitespace().count() < 2, subtitle }
    }

    /// The same, where one side may leave the subtitle out, or some of it. Two with different
    /// ones are two books of a series.
    pub(super) fn is(&self, other: &Name) -> bool {
        let without = |one: &Name, other: &Name| {
            other.subtitle.is_none() && one.subtitle.as_ref().is_some_and(|cut| cut.before == other.whole)
        };
        if self.whole.is_empty() || other.whole.is_empty() {
            return false;
        }
        if self.whole == other.whole || without(self, other) || without(other, self) {
            return true;
        }
        let (Some(one), Some(other)) = (&self.subtitle, &other.subtitle) else { return false };
        let (short, long) = if one.words.len() <= other.words.len() { (one, other) } else { (other, one) };
        // ("Thrawn" is not "Thrawn Ascendancy"; "A Brief History" says enough.)
        let starts = long.words.starts_with(&short.words) && short.words.len() >= 3;
        short.before == long.before && (starts || short.words.concat() == long.words.concat())
    }
}

/// The words of a person's name, whichever way round it is written.
fn parts(name: &str) -> BTreeSet<String> {
    let name = super::unmarked(name).to_lowercase();
    let words = name.split(|c: char| !c.is_alphanumeric()).filter(|part| part.chars().count() > 1);
    words.map(str::to_string).collect()
}

/// "Shelley, Mary" is "Mary Wollstonecraft Shelley": all the words of the shorter one are in
/// the longer. ("Homer" has only the one.)
fn alike(one: &BTreeSet<String>, other: &BTreeSet<String>) -> bool {
    let (short, long) = if one.len() <= other.len() { (one, other) } else { (other, one) };
    !short.is_empty() && short.is_subset(long)
}

impl Shelf {
    /// This title on the server, with the other names it goes by: to read and to hear, if it
    /// is there as both.
    pub fn find(&self, title: &Title, also: &[String]) -> Vec<&Item> {
        let names: Vec<Name> = std::iter::once(&title.name).chain(also).map(|name| Name::of(name)).collect();
        let by: Vec<BTreeSet<String>> = title.by.iter().map(|name| parts(name)).filter(|by| !by.is_empty()).collect();
        let comic = title.id.kind == Kind::Comic && title.form != Form::LightNovel;
        self.items.iter().filter(|item| (item.kind == Kind::Comic) == comic && item.is(&names, &by)).collect()
    }

    /// Is this address a page of this server, and one to open in a browser? At home, servers
    /// have no `https`; anywhere else only `https` is opened. (Whoever runs a server could
    /// otherwise name any address at all as a book's page.)
    pub fn has_page(&self, url: &str) -> bool {
        let safe = url.starts_with("https://") || (url.starts_with("http://") && crate::http::is_local(url));
        safe && !url.contains(|c: char| c.is_whitespace() || c.is_control() || c == '\\')
            && origin(url) == origin(&self.address)
    }

    /// What of it may be shown.
    pub fn shown<'a>(&'a self, ask: &'a Ask) -> impl Iterator<Item = &'a Item> {
        self.items.iter().filter(|item| !ask.leaves_out(item.min_age))
    }

    fn file(folder: &Path, software: Software, address: &str) -> PathBuf {
        use sha2::Digest;
        let number = crate::http::hex(&sha2::Sha256::digest(address.as_bytes()));
        folder.join(format!("books-{}-{}.json", software.id(), &number[..16]))
    }

    /// Keep it on this device, where only the person can read it.
    pub fn keep(&self, folder: &Path) -> Result<()> {
        crate::library::write_private(&Shelf::file(folder, self.software, &self.address), &serde_json::to_vec(self)?)
    }

    /// What is kept of a server, if it was read as this account.
    pub fn kept(folder: &Path, server: &Server) -> Option<Shelf> {
        let bytes = std::fs::read(Shelf::file(folder, server.software, &server.address)).ok()?;
        let shelf: Shelf = serde_json::from_slice(&bytes).ok()?;
        (shelf.address == server.address && shelf.who == server.who).then_some(shelf)
    }

    /// Signed out: nothing of it stays.
    pub fn forget(folder: &Path, server: &Server) -> Result<()> {
        match std::fs::remove_file(Shelf::file(folder, server.software, &server.address)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

/// Which of these titles are on one of the person's servers: for a mark in a list.
pub fn have(shelves: &[Shelf], titles: &[Title]) -> BTreeSet<BookId> {
    let there = |title: &&Title| shelves.iter().any(|shelf| !shelf.find(title, &[]).is_empty());
    titles.iter().filter(there).map(|title| title.id).collect()
}
