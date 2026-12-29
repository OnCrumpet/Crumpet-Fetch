//! Books, audiobooks, manga and webcomics: what there is, and where it is read or heard
//! with its maker's leave.
//!
//! Nothing is read or played here. A title is opened where it is: at the shop, app or
//! library that has it, or on the person's own server.
//!
//! * [`mangaupdates`] - manga, webcomics and light novels, with links to their official
//!   translations. No key.
//! * [`official`]     - the shops and readers those links may lead to. Any other is left out.
//! * [`webtoon`]      - new episodes at WEBTOON, from the feed it has for each series, and
//!   only for the series the person follows
//! * [`following`]    - those series, kept on this device
//! * [`librivox`]     - audiobooks read by volunteers, all in the public domain. No key.
//! * [`openlibrary`]  - the books most people keep on their shelves, from a list that comes
//!   with Fetch
//! * [`gutenberg`]    - tens of thousands of older books, free to read. No key.
//! * [`hardcover`]    - every book, with the person's own key
//! * [`opds`]         - the catalogues of free libraries, and of book servers
//! * [`shelf`]        - what is on the person's own server: Audiobookshelf, Kavita, Komga,
//!   Calibre and others
//! * [`front`]        - which of this an app's front page, search and title's page have
//!
//! Every place here allows use in an app that earns money (read on 2026-12-29).
//! MyAnimeList, AniList and MangaDex do not, or only under conditions, and are not asked.
//!
//! # For a client
//!
//! 1. [`front::rows`] for the front page, [`front::found`] for a search and [`front::page`]
//!    for a title's page. They put the person's own server first and leave out what is
//!    switched off, the same in every Crumpet app.
//! 2. [`popular`], [`find`] and [`details`] are what those are made of. [`Details::ways`]
//!    are the places that have a title, those in the person's language first.
//! 3. The words in [`credits`] are shown wherever any of this is, with their links.

pub mod following;
pub mod front;
pub mod gutenberg;
pub mod hardcover;
pub mod librivox;
pub mod mangaupdates;
pub mod official;
pub mod opds;
pub mod openlibrary;
pub mod shelf;
pub mod webtoon;

use crate::error::{Error, Result};
use crate::http::{CachedHttp, Http};
use crate::meta::Credit;
use crate::parental::Policy;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

const HOUR: Duration = Duration::from_secs(60 * 60);
/// What nobody has looked at for this long is dropped.
const FORGOTTEN: Duration = Duration::from_secs(60 * 24 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Kind {
    Book,
    Audiobook,
    /// Manga, webcomics and other comics.
    Comic,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Book, Kind::Audiobook, Kind::Comic];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Book => "Books",
            Kind::Audiobook => "Audiobooks",
            Kind::Comic => "Manga and webcomics",
        }
    }

    fn word(self) -> &'static str {
        match self {
            Kind::Book => "book",           // (not shown)
            Kind::Audiobook => "audiobook", // (not shown)
            Kind::Comic => "comic",         // (not shown)
        }
    }
}

/// Who knows a title, and by whose number it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Place {
    OpenLibrary,
    Gutenberg,
    Hardcover,
    LibriVox,
    MangaUpdates,
}

impl Place {
    const ALL: [Place; 5] =
        [Place::OpenLibrary, Place::Gutenberg, Place::Hardcover, Place::LibriVox, Place::MangaUpdates];

    pub const fn label(self) -> &'static str {
        match self {
            Place::OpenLibrary => "Open Library",    // (not shown)
            Place::Gutenberg => "Project Gutenberg", // (not shown)
            Place::Hardcover => "Hardcover",
            Place::LibriVox => "LibriVox",
            Place::MangaUpdates => "MangaUpdates",
        }
    }

    fn word(self) -> &'static str {
        match self {
            Place::OpenLibrary => "ol",  // (not shown)
            Place::Gutenberg => "pg",    // (not shown)
            Place::Hardcover => "hc",    // (not shown)
            Place::LibriVox => "lv",     // (not shown)
            Place::MangaUpdates => "mu", // (not shown)
        }
    }
}

/// Which title: `comic:mu-13015731700`, `audiobook:lv-47`, `book:ol-893414`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BookId {
    pub kind: Kind,
    pub place: Place,
    pub number: u64,
}

impl BookId {
    pub fn parse(text: &str) -> Option<BookId> {
        let (kind, rest) = text.trim().split_once(':')?;
        let (place, number) = rest.split_once('-')?;
        let kind = Kind::ALL.into_iter().find(|known| known.word() == kind)?;
        let place = Place::ALL.into_iter().find(|known| known.word() == place)?;
        let plain = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
        let number = number.parse().ok().filter(|number| plain && *number > 0)?;
        Some(BookId { kind, place, number })
    }
}

impl fmt::Display for BookId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}-{}", self.kind.word(), self.place.word(), self.number)
    }
}

/// What sort of comic or book it is, as a line under its name says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Form {
    Book,
    LightNovel,
    Audiobook,
    /// From Japan.
    Manga,
    /// From Korea, most of them made for the web.
    Manhwa,
    /// From China and Taiwan.
    Manhua,
    /// From anywhere else.
    Comic,
}

impl Form {
    pub fn label(self) -> &'static str {
        match self {
            Form::Book => "Book",
            Form::LightNovel => "Light novel",
            Form::Audiobook => "Audiobook",
            Form::Manga => "Manga",
            Form::Manhwa => "Manhwa",
            Form::Manhua => "Manhua",
            Form::Comic => "Comic",
        }
    }
}

/// What the person's device and choices add to a question.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Ask {
    /// The person's own key for Hardcover. Empty for none, and it is never asked then.
    pub key: String,
    /// The language titles are wanted in (`de`, `pt-BR`).
    pub language: String,
    /// What Family mode leaves out.
    pub policy: Policy,
    /// Where answers are kept: a folder of their own in Crumpet's cache. Never a key.
    pub cache: PathBuf,
    /// The demo: its made-up books in place of the lists that come with Fetch.
    pub made_up: bool,
    /// The places the person switched off, by [`front::Source::plugin`]. None of them is
    /// asked, and nothing leads there.
    pub off: Vec<String>,
}

/// (The key is left out, so that no log has it.)
impl fmt::Debug for Ask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Ask {{ {} {:?} }}", self.language, self.policy)
    }
}

impl Ask {
    fn keeping<'a>(&self, http: &'a dyn Http, long: Duration) -> CachedHttp<Lent<'a>> {
        CachedHttp::new(Lent(http), self.cache.clone(), long)
    }

    /// Is this place switched on, by its plugin's name?
    pub fn has(&self, plugin: &str) -> bool {
        self.off.iter().all(|off| off != plugin)
    }

    /// May this place be asked? Hardcover only with the person's own key.
    pub fn uses(&self, place: Place) -> bool {
        self.has(place.plugin()) && (place != Place::Hardcover || !self.key.trim().is_empty())
    }

    /// Does Family mode leave this out? Nobody rates books, so unlike a movie one without
    /// an age stays, as an app does: what is for adults is marked as such. For a child
    /// younger than twelve that is not enough, and only what has an age is shown.
    pub fn leaves_out(&self, age: Option<u8>) -> bool {
        let youngest = self.policy.up_to_age;
        self.policy.family_mode
            && match age {
                Some(age) => age > youngest.unwrap_or(15),
                None => youngest.is_some_and(|youngest| youngest < 12),
            }
    }
}

/// A connection that is somebody else's, for a [`CachedHttp`] of this module's own.
struct Lent<'a>(&'a dyn Http);

impl Http for Lent<'_> {
    fn get(&self, url: &str) -> Result<String> {
        crate::meta::get(self.0, url)
    }

    fn post_json(&self, url: &str, body: &str) -> Result<String> {
        self.0.post_json(url, body)
    }

    fn download(
        &self,
        url: &str,
        dest: &std::path::Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        self.0.download(url, dest, progress)
    }
}

/// What people make of a title, out of a hundred, and whose people. To be said beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Score {
    pub of_100: u8,
    pub from: Place,
}

/// A title as a list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Title {
    pub id: BookId,
    pub form: Form,
    pub name: String,
    pub by: Vec<String>,
    pub year: Option<u16>,
    pub about: String,
    pub cover: Option<String>,
    /// `None` where nobody, or too few, have said.
    pub score: Option<Score>,
    /// The youngest age it is for, where its genres say so.
    pub min_age: Option<u8>,
}

/// A place that has a title, with its maker's leave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Way {
    /// "WEBTOON", "MANGA Plus".
    pub name: String,
    pub url: String,
    /// The language it is in there: `en`, `zh-hant`. Empty where that is not known.
    pub language: String,
}

/// What a title's page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Details {
    pub title: Title,
    /// Other names it goes by.
    pub also: Vec<String>,
    pub genres: Vec<String>,
    pub publishers: Vec<String>,
    /// How far it has come: "652 Chapters (Ongoing)".
    pub status: String,
    /// It has ended, where that is known.
    pub complete: Option<bool>,
    /// An audiobook's length.
    pub minutes: Option<u32>,
    /// Where it is, those in the person's language first, then in English.
    pub ways: Vec<Way>,
    /// WEBTOON's feed of its episodes, in the first of the person's languages it has.
    pub feed: Option<String>,
    /// Where words of it are from that are not from the place itself, and their licence.
    pub from: Vec<Credit>,
    /// Its page at the place that told all this.
    pub page: String,
}

/// One page of a list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Page {
    pub titles: Vec<Title>,
    /// From 1.
    pub page: u32,
    pub more: bool,
    /// How many of this page Family mode left out.
    pub left_out: u32,
}

impl Page {
    fn of(titles: Vec<Title>, ask: &Ask, page: u32, more: bool) -> Page {
        let before = titles.len();
        let titles: Vec<Title> = titles.into_iter().filter(|title| !ask.leaves_out(title.min_age)).collect();
        Page { page, more, left_out: (before - titles.len()) as u32, titles }
    }
}

/// What a client has to show with anything from a place: the words, and where they lead.
pub fn credits(place: Place) -> (&'static str, &'static str) {
    match place {
        Place::OpenLibrary => ("Books come from Open Library.", "https://openlibrary.org/"),
        Place::Gutenberg => ("Free books come from Project Gutenberg.", "https://www.gutenberg.org/"),
        Place::Hardcover => ("Books come from Hardcover.", "https://hardcover.app/"),
        Place::LibriVox => ("Audiobooks come from LibriVox.", "https://librivox.org/"),
        Place::MangaUpdates => ("Manga and webcomics come from MangaUpdates.", "https://www.mangaupdates.com/"),
    }
}

/// What most people read or listen to now.
pub fn popular(http: &dyn Http, ask: &Ask, kind: Kind, page: u32) -> Result<Page> {
    crate::http::forget_older_than(&ask.cache, FORGOTTEN);
    let page = page.max(1);
    let place = match kind {
        Kind::Comic => Place::MangaUpdates,
        Kind::Audiobook => Place::LibriVox,
        Kind::Book => Place::OpenLibrary,
    };
    if !ask.uses(place) {
        return Ok(Page { page, ..Page::default() });
    }
    match kind {
        Kind::Comic => mangaupdates::popular(http, ask, page),
        Kind::Audiobook => Ok(librivox::popular(ask, page)),
        Kind::Book => Ok(openlibrary::popular(ask, page)),
    }
}

/// Titles by name or maker.
pub fn find(http: &dyn Http, ask: &Ask, kind: Kind, words: &str) -> Result<Page> {
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() {
        return Ok(Page { page: 1, ..Page::default() });
    }
    match kind {
        Kind::Comic if ask.uses(Place::MangaUpdates) => mangaupdates::find(http, ask, &words),
        Kind::Audiobook if ask.uses(Place::LibriVox) => Ok(librivox::find(ask, &words)),
        Kind::Book if ask.uses(Place::Hardcover) => hardcover::find(http, ask, &words),
        Kind::Book => openlibrary::find(http, ask, &words),
        Kind::Comic | Kind::Audiobook => Ok(Page { page: 1, ..Page::default() }),
    }
}

/// A title's page. `None` where Family mode leaves it out.
pub fn details(http: &dyn Http, ask: &Ask, id: BookId) -> Result<Option<Details>> {
    if !ask.uses(id.place) {
        return Err(gone(id));
    }
    let mut found = match id.place {
        Place::MangaUpdates => mangaupdates::details(http, ask, id)?,
        Place::LibriVox => librivox::details(http, ask, id)?,
        Place::OpenLibrary => openlibrary::details(http, ask, id)?,
        Place::Gutenberg => gutenberg::details(http, ask, id)?,
        Place::Hardcover => hardcover::details(http, ask, id)?,
    };
    let off = |place: &Place| !ask.has(place.plugin());
    let off: Vec<&str> = Place::ALL.iter().filter(|place| off(place)).map(|place| place.label()).collect();
    found.ways.retain(|way| !off.contains(&way.name.as_str()));
    Ok(Some(found).filter(|found| !ask.leaves_out(found.title.min_age)))
}

/// The lines of a list that comes with Fetch. Unpacked once and kept: whoever asks for a
/// list's lines keeps what it makes of them, which points into it.
fn table(packed: &'static [u8]) -> std::str::Lines<'static> {
    use std::io::Read;
    let mut text = String::new();
    // (A list that cannot be read is an empty one: a test sees to it that they can.)
    let _ = flate2::read::GzDecoder::new(packed).read_to_string(&mut text);
    let text: &'static str = Box::leak(text.into_boxed_str());
    text.lines()
}

fn gone(id: BookId) -> Error {
    Error::NotFound(id.to_string())
}

/// What something is about, in as many words as a page has room for.
fn short(said: &str) -> String {
    const MOST: usize = 1500;
    let mut out = String::new();
    for word in said.split_whitespace() {
        if out.len() + word.len() > MOST {
            out.push('…');
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// A year as people write one.
fn year(text: &str) -> Option<u16> {
    text.get(..4)?.parse().ok().filter(|year| (1000..2200).contains(year))
}

/// Letters without their marks, and those that are two in one taken apart: "Brontë" and
/// "Bronte", "Nesbø" and "Nesbo". Lists write them in several ways, and few people type them.
/// Only the marks of Latin, Greek and Cyrillic: in other scripts a mark makes another letter.
fn unmarked(name: &str) -> std::borrow::Cow<'_, str> {
    use unicode_normalization::UnicodeNormalization;
    if name.is_ascii() {
        return name.into();
    }
    let mut out = String::with_capacity(name.len());
    for c in name.nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)) {
        match c {
            'ø' | 'Ø' => out.push('o'),
            'ł' | 'Ł' => out.push('l'),
            'đ' | 'Đ' => out.push('d'),
            'ß' => out.push_str("ss"),
            'æ' | 'Æ' => out.push_str("ae"),
            'œ' | 'Œ' => out.push_str("oe"),
            c => out.push(c),
        }
    }
    // (Put together again: a Korean syllable is one letter.)
    out.nfc().collect::<String>().into()
}

/// A name as names are compared: letters and digits only, without marks.
fn plain(name: &str) -> String {
    crate::meta::plain_name(&unmarked(name))
}

/// How well a name fits what was typed: exactly, from its start, with every word, or not.
fn fits(name: &str, by: &[String], words: &str) -> Option<u8> {
    let (name, said) = (plain(name), plain(words));
    if said.is_empty() {
        return None;
    }
    if name == said {
        return Some(0);
    }
    if name.starts_with(&said) {
        return Some(1);
    }
    let whole = format!("{name} {}", by.iter().map(|by| plain(by)).collect::<Vec<_>>().join(" "));
    words.split_whitespace().map(plain).all(|word| whole.contains(&word)).then_some(2)
}

#[cfg(test)]
mod tests;
