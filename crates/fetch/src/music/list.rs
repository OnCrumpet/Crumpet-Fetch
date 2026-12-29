//! The list of artists, albums and songs: one text, searched on the device.
//!
//! ```text
//! crumpet-music  1  2026-12-29
//! artists  <how many>
//! <id> <name> <name in Latin letters> <p|g> <since> <listeners> <pages>
//! albums  <how many>
//! <id> <name> <its artists> <who it is by> <date> <kind> <listeners> <pages>
//! songs  <how many>
//! <name> <its album> <who it is by> <listeners>
//! new  <how many>
//! <album>
//! now  <how many>
//! <album>
//! end
//! ```
//!
//! With a tab between fields. An id is MusicBrainz's, its 16 bytes in base64 (URL letters,
//! no padding). An artist or album named elsewhere in the list is named by its place in its
//! own part, from nought. Who something is by is empty where that is its one artist's name.
//! A page is a letter for the service (`music::services`; `w` is Wikidata) and the id there.
//! Artists, albums and songs each stand with what the most people listen to first.
//!
//! It is kept as the text it is, with where each line starts: as many small pieces it would
//! take several times the memory, and a TV box has little.

use super::services;
use crate::error::{Error, Result};
use std::fmt;

/// A MusicBrainz id, written `48117b90-a16e-34ca-a514-19c702df1158`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id([u8; 16]);

impl Id {
    pub fn parse(text: &str) -> Option<Id> {
        let digits: Vec<u8> = text.trim().bytes().filter(|b| *b != b'-').collect();
        if digits.len() != 32 || !matches!(text.trim().len(), 32 | 36) {
            return None;
        }
        let mut id = [0; 16];
        for (byte, pair) in id.iter_mut().zip(digits.chunks(2)) {
            let digit = |at: usize| char::from(pair[at]).to_digit(16);
            *byte = (digit(0)? * 16 + digit(1)?) as u8;
        }
        Some(Id(id))
    }

    /// As the list writes it, in 22 letters.
    pub(crate) fn short(self) -> String {
        const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let number = u128::from_be_bytes(self.0);
        // (128 bits in sixes: 21 whole ones, and the last two bits with four noughts.)
        (0..22)
            .map(|at| if at < 21 { number >> (122 - 6 * at) } else { number << 4 })
            .map(|six| char::from(LETTERS[(six & 63) as usize]))
            .collect()
    }

    fn of_short(text: &str) -> Option<Id> {
        if text.len() != 22 {
            return None;
        }
        let mut number: u128 = 0;
        for (at, letter) in text.bytes().enumerate() {
            let six = match letter {
                b'A'..=b'Z' => letter - b'A',
                b'a'..=b'z' => letter - b'a' + 26,
                b'0'..=b'9' => letter - b'0' + 52,
                b'-' => 62,
                b'_' => 63,
                _ => return None,
            };
            let six = u128::from(six);
            number |= if at < 21 { six << (122 - 6 * at) } else { six >> 4 };
        }
        Some(Id(number.to_be_bytes()))
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hex = crate::http::hex(&self.0);
        write!(f, "{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// The ids something has at the services, and at Wikidata.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pages {
    ids: String,
    /// These are an album's: a service writes them in another way than an artist's.
    album: bool,
}

impl Pages {
    pub(super) fn at(&self, letter: u8) -> Option<&str> {
        let ids = self.ids.split(' ').filter(|page| page.as_bytes().first() == Some(&letter));
        ids.map(|page| &page[1..]).find(|id| services::fits(letter, id, self.album))
    }

    /// Its Wikidata item (`Q185828`).
    pub fn wikidata(&self) -> Option<String> {
        self.at(b'w').map(|number| format!("Q{number}"))
    }

    /// The services it has a page of its own at.
    pub fn services(&self) -> impl Iterator<Item = &'static services::Service> + '_ {
        services::ALL.iter().filter(|service| self.at(service.letter).is_some())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artist {
    /// Its place in the list, by which its albums name it. Another list has another.
    pub place: usize,
    pub id: Id,
    pub name: String,
    /// A band, an orchestra or a choir; else one person, or not known.
    pub group: bool,
    /// The year a band began. (Of a person it would be the year they were born.)
    pub since: Option<u16>,
    /// How many of ListenBrainz's people listen to it.
    pub listeners: u32,
    pub pages: Pages,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Album,
    /// Shorter than an album, longer than a single.
    Ep,
    Single,
    Live,
    Compilation,
    Soundtrack,
    Remix,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Album => "Album",
            Kind::Ep => "EP",
            Kind::Single => "Single",
            Kind::Live => "Live album",
            Kind::Compilation => "Compilation",
            Kind::Soundtrack => "Soundtrack",
            Kind::Remix => "Remixes",
        }
    }

    /// `a` an album, `e` an EP, `s` a single; then `l` live, `c` a compilation, `o` a
    /// soundtrack, `r` remixes, which say more.
    fn read(letters: &str) -> Kind {
        let more = [('c', Kind::Compilation), ('l', Kind::Live), ('r', Kind::Remix), ('o', Kind::Soundtrack)];
        let second = more.into_iter().find(|(letter, _)| letters.get(1..).is_some_and(|rest| rest.contains(*letter)));
        second.map(|(_, kind)| kind).unwrap_or(match letters.as_bytes().first() {
            Some(b'e') => Kind::Ep,
            Some(b's') => Kind::Single,
            _ => Kind::Album,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Album {
    pub place: usize,
    pub id: Id,
    pub name: String,
    /// Who it is by, as it says itself ("Daft Punk feat. Pharrell Williams").
    pub by: String,
    /// The places of those of them who are in the list.
    pub artists: Vec<usize>,
    /// The day it first came out: `2001-02-26`, or less where less is known.
    pub released: String,
    pub kind: Kind,
    pub listeners: u32,
    pub pages: Pages,
}

impl Album {
    pub fn year(&self) -> Option<u16> {
        self.released.get(..4)?.parse().ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    pub place: usize,
    pub name: String,
    pub by: String,
    /// The place of the album it is on.
    pub album: usize,
    pub listeners: u32,
}

/// What a search found, the best first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub songs: Vec<Song>,
}

/// One part's lines: the text, and where each starts.
struct Part {
    text: String,
    starts: Vec<u32>,
}

impl Part {
    fn new() -> Part {
        Part { text: String::new(), starts: Vec::new() }
    }

    fn push(&mut self, line: &str) {
        self.starts.push(self.text.len() as u32);
        self.text.push_str(line);
    }

    fn len(&self) -> usize {
        self.starts.len()
    }

    fn line(&self, at: usize) -> &str {
        let Some(start) = self.starts.get(at) else { return "" };
        let end = self.starts.get(at + 1).map_or(self.text.len(), |next| *next as usize);
        &self.text[*start as usize..end]
    }

    fn field(&self, at: usize, field: usize) -> &str {
        self.line(at).split('\t').nth(field).unwrap_or_default()
    }

    /// The line whose first field is this.
    fn holding(&self, id: Id) -> Option<usize> {
        let id = id.short();
        (0..self.len()).find(|at| self.line(*at).starts_with(&id))
    }
}

/// The list. Making it is work for another thread than the screen's.
pub struct List {
    /// The day it was made of.
    pub day: String,
    artists: Part,
    albums: Part,
    songs: Part,
    /// The names again, as a search compares them ([`folded`]).
    artist_names: Part,
    album_names: Part,
    song_names: Part,
    new: Vec<u32>,
    now: Vec<u32>,
}

impl fmt::Debug for List {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (artists, albums, songs) = (self.artists.len(), self.albums.len(), self.songs.len());
        write!(f, "List {{ {}, {artists} artists, {albums} albums, {songs} songs }}", self.day)
        // (not shown)
    }
}

impl List {
    pub fn read(text: &str) -> Result<List> {
        let wrong = |line: &str| Error::Parse(format!("a music list has \"{line}\"")); // (not shown)
        let mut lines = text.lines();
        let head = lines.next().unwrap_or_default();
        let date = |day: &&str| day.len() == 10 && day.bytes().all(|b| b.is_ascii_digit() || b == b'-');
        let day = head.strip_prefix("crumpet-music\t1\t").filter(date).ok_or_else(|| wrong(head))?;
        let mut part = |name: &str, fields: usize| -> Result<Part> {
            let line = lines.next().unwrap_or_default();
            let many = line.split_once('\t').filter(|(said, _)| *said == name).and_then(|(_, many)| many.parse().ok());
            let many: usize = many.ok_or_else(|| wrong(line))?;
            let mut part = Part::new();
            for line in lines.by_ref().take(many) {
                if line.split('\t').count() < fields {
                    return Err(wrong(line));
                }
                part.push(line);
            }
            if part.len() == many {
                Ok(part)
            } else {
                Err(wrong(name))
            }
        };
        let (artists, albums, songs) = (part("artists", 7)?, part("albums", 8)?, part("songs", 4)?);
        let (new, now) = (part("new", 1)?, part("now", 1)?);
        // Everything that names a place names one there is.
        let places = |of: &Part| -> Result<Vec<u32>> {
            let place = |at: usize| {
                let line = of.line(at);
                line.parse().ok().filter(|place| (*place as usize) < albums.len()).ok_or_else(|| wrong(line))
            };
            (0..of.len()).map(place).collect()
        };
        let (new, now) = (places(&new)?, places(&now)?);
        let end = lines.next().unwrap_or_default();
        if end != "end" {
            return Err(wrong(end));
        }
        let names = |of: &Part, field: usize, also: Option<usize>| {
            let mut names = Part::new();
            for at in 0..of.len() {
                let other = also.map(|also| folded(of.field(at, also))).filter(|other| !other.is_empty());
                let other = other.map(|other| format!("{ALSO}{other}")).unwrap_or_default();
                names.push(&(folded(of.field(at, field)) + &other));
            }
            names
        };
        Ok(List {
            day: day.to_string(),
            artist_names: names(&artists, 1, Some(2)),
            album_names: names(&albums, 1, None),
            song_names: names(&songs, 0, None),
            artists,
            albums,
            songs,
            new,
            now,
        })
    }

    /// The artist at this place, 0 the one the most people listen to.
    pub fn artist(&self, place: usize) -> Option<Artist> {
        let mut fields = self.artists.line(place).split('\t');
        let mut next = || fields.next().unwrap_or_default();
        let (id, name, _, kind, since, listeners, pages) = (next(), next(), next(), next(), next(), next(), next());
        Some(Artist {
            place,
            id: Id::of_short(id)?,
            name: name.to_string(),
            group: kind == "g",
            since: since.parse().ok().filter(|_| kind == "g"),
            listeners: listeners.parse().unwrap_or_default(),
            pages: Pages { ids: pages.to_string(), album: false },
        })
    }

    /// The album at this place, 0 the one the most people listen to.
    pub fn album(&self, place: usize) -> Option<Album> {
        let mut fields = self.albums.line(place).split('\t');
        let mut next = || fields.next().unwrap_or_default();
        let (id, name, artists, by) = (next(), next(), next(), next());
        let (released, kind, listeners, pages) = (next(), next(), next(), next());
        let artists: Vec<usize> = places(artists).filter(|place| *place < self.artists.len()).collect();
        Some(Album {
            place,
            id: Id::of_short(id)?,
            name: name.to_string(),
            by: if by.is_empty() { self.name_of(&artists) } else { by.to_string() },
            artists,
            released: released.to_string(),
            kind: Kind::read(kind),
            listeners: listeners.parse().unwrap_or_default(),
            pages: Pages { ids: pages.to_string(), album: true },
        })
    }

    fn name_of(&self, artists: &[usize]) -> String {
        artists.first().map(|place| self.artists.field(*place, 1).to_string()).unwrap_or_default()
    }

    pub fn song(&self, place: usize) -> Option<Song> {
        let mut fields = self.songs.line(place).split('\t');
        let mut next = || fields.next().unwrap_or_default();
        let (name, album, by, listeners) = (next(), next(), next(), next());
        let album = album.parse().ok().filter(|album| *album < self.albums.len())?;
        Some(Song {
            place,
            name: name.to_string(),
            by: if by.is_empty() { self.by(album) } else { by.to_string() },
            album,
            listeners: listeners.parse().unwrap_or_default(),
        })
    }

    /// Who an album is by.
    fn by(&self, album: usize) -> String {
        match self.albums.field(album, 3) {
            "" => self.name_of(&places(self.albums.field(album, 2)).collect::<Vec<_>>()),
            by => by.to_string(),
        }
    }

    /// Artists, the best known first.
    pub fn artists(&self) -> impl Iterator<Item = Artist> + '_ {
        (0..self.artists.len()).filter_map(|place| self.artist(place))
    }

    /// Albums, the best known first.
    pub fn albums(&self) -> impl Iterator<Item = Album> + '_ {
        (0..self.albums.len()).filter_map(|place| self.album(place))
    }

    /// Songs, the best known first.
    pub fn songs(&self) -> impl Iterator<Item = Song> + '_ {
        (0..self.songs.len()).filter_map(|place| self.song(place))
    }

    /// What came out in the two months before the list was made, by the best known artists
    /// first.
    pub fn new_albums(&self) -> impl Iterator<Item = Album> + '_ {
        self.new.iter().filter_map(|place| self.album(*place as usize))
    }

    /// What the most people listened to in the month before the list was made.
    pub fn now(&self) -> impl Iterator<Item = Album> + '_ {
        self.now.iter().filter_map(|place| self.album(*place as usize))
    }

    pub fn artist_by_id(&self, id: Id) -> Option<Artist> {
        self.artist(self.artists.holding(id)?)
    }

    pub fn album_by_id(&self, id: Id) -> Option<Album> {
        self.album(self.albums.holding(id)?)
    }

    /// Which of these albums are in the list.
    pub(super) fn known(&self, ids: &std::collections::HashSet<Id>) -> std::collections::HashSet<Id> {
        if ids.is_empty() {
            return Default::default();
        }
        let all = (0..self.albums.len()).filter_map(|at| Id::of_short(self.albums.field(at, 0)));
        all.filter(|id| ids.contains(id)).collect()
    }

    /// Everything of an artist's, the newest first.
    pub fn albums_of(&self, artist: &Artist) -> Vec<Album> {
        let theirs = |at: &usize| places(self.albums.field(*at, 2)).any(|place| place == artist.place);
        let mut albums: Vec<Album> =
            (0..self.albums.len()).filter(theirs).filter_map(|place| self.album(place)).collect();
        albums.sort_by(|a, b| b.released.cmp(&a.released));
        albums
    }

    /// Are there others of this name? Then the name alone does not say who is meant.
    pub(super) fn has_namesakes(&self, artist: &Artist) -> bool {
        let name = self.artist_names.line(artist.place);
        !name.is_empty() && (0..self.artists.len()).any(|at| at != artist.place && self.artist_names.line(at) == name)
    }

    /// An artist's songs the most people listen to.
    pub fn songs_of(&self, artist: &Artist, most: usize) -> Vec<Song> {
        // (With guests too: "Daft Punk feat. Pharrell Williams". On an album of several
        // artists not those of the others.)
        let name = folded(&artist.name);
        let theirs = |song: &Song| {
            places(self.albums.field(song.album, 2)).any(|place| place == artist.place)
                && (self.songs.field(song.place, 2).is_empty() || folded(&song.by).contains(&name))
        };
        self.songs().filter(theirs).take(most).collect()
    }

    /// Artists, albums and songs by name, at most so many of each. Every word has to be
    /// the start of one in the name; an album or song may also be told by who it is by
    /// ("discovery daft punk").
    pub fn find(&self, words: &str, most: usize) -> Found {
        let said = folded(words);
        let words = starts(&said);
        if words.is_empty() {
            return Found::default();
        }
        let search = Search { whole: said.replace(' ', ""), said, words };
        let best = |names: &Part, by: &dyn Fn(usize) -> Vec<usize>| -> Vec<usize> {
            let rated = |at: usize| Some((search.rate(names.line(at), || self.folded_names(&by(at)))?, at));
            let mut found: Vec<(u8, usize)> = (0..names.len()).filter_map(rated).collect();
            found.sort_unstable();
            found.into_iter().take(most).map(|(_, at)| at).collect()
        };
        let by_album = |album: usize| places(self.albums.field(album, 2)).collect::<Vec<_>>();
        let by_song = |song: usize| self.songs.field(song, 1).parse().map(by_album).unwrap_or_default();
        Found {
            artists: best(&self.artist_names, &|_| Vec::new()).into_iter().filter_map(|at| self.artist(at)).collect(),
            albums: best(&self.album_names, &by_album).into_iter().filter_map(|at| self.album(at)).collect(),
            songs: best(&self.song_names, &by_song).into_iter().filter_map(|at| self.song(at)).collect(),
        }
    }

    fn folded_names(&self, artists: &[usize]) -> String {
        artists.iter().map(|place| self.artist_names.line(*place)).collect()
    }
}

/// What each word of a folded search has to be in a folded name: the start of a word.
pub(super) fn starts(said: &str) -> Vec<String> {
    let anywhere = |word: &str| word.chars().next().is_some_and(without_spaces);
    said.split_whitespace().map(|word| if anywhere(word) { word.into() } else { format!(" {word}") }).collect()
}

fn places(field: &str) -> impl Iterator<Item = usize> + '_ {
    field.split(' ').filter_map(|place| place.parse().ok())
}

/// Between an artist's name and the same in Latin letters, where a search looks for them.
const ALSO: char = '\n';

struct Search {
    said: String,
    /// All of it as one word: "acdc" is "AC/DC".
    whole: String,
    words: Vec<String>,
}

impl Search {
    /// How well a name fits, 0 the best. `None` where it does not.
    fn rate(&self, name: &str, by: impl Fn() -> String) -> Option<u8> {
        // (An artist may have two: as they write it, and in Latin letters.)
        if name.split(ALSO).any(|name| name == self.said) {
            return Some(0);
        }
        let missing = self.words.iter().filter(|word| !name.contains(word.as_str())).count();
        if missing == 0 {
            let begins = name.split(ALSO).any(|name| name.starts_with(self.said.trim_end()));
            return Some(if begins { 1 } else { 2 });
        }
        if self.whole.len() >= 3 && self.is_whole(name) {
            return Some(1);
        }
        // (Who it is by is looked at last, and only where some word is in the name: else
        // an artist's name would find all they ever made instead of them.)
        if missing == self.words.len() {
            return None;
        }
        let by = by();
        self.words.iter().all(|word| name.contains(word.as_str()) || by.contains(word.as_str())).then_some(3)
    }

    /// The same letters without looking at where words end.
    fn is_whole(&self, name: &str) -> bool {
        name.split(ALSO).any(|name| name.bytes().filter(|b| *b != b' ').eq(self.whole.bytes()))
    }
}

/// A name as a search compares it: small letters without their marks, one space before
/// each word and one at the end (" sigur ros ").
pub(super) fn folded(name: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    let mut out = String::with_capacity(name.len() + 2);
    let letter = |out: &mut String, letters: &str| {
        if out.is_empty() {
            out.push(' ');
        }
        out.push_str(letters);
    };
    // (Taken apart into letters and marks, so that each mark can be left out; and put
    // together again, as Korean syllables come apart too.)
    let apart = name.chars().flat_map(char::to_lowercase).nfkd().filter(|c| !matches!(c, '\u{300}'..='\u{36f}'));
    for c in apart.nfc() {
        match plain(c) {
            Some(letters) => letter(&mut out, letters),
            // (An apostrophe is no gap: "Don't" is one word, also typed without it. Nor is
            // the dot in the Catalan "col·lecció".)
            None if matches!(c, '\'' | '’' | '‘' | 'ʼ' | '`' | '·') => {}
            None if c.is_alphanumeric() => letter(&mut out, c.encode_utf8(&mut [0; 4])),
            // (A voiced kana that has no letter of its own, and the vowels Indian scripts
            // write as marks: part of the word.)
            None if unicode_normalization::char::is_combining_mark(c) => letter(&mut out, c.encode_utf8(&mut [0; 4])),
            None if c == '&' => out.push_str(if out.ends_with(' ') { "and " } else { " and " }),
            None if !out.is_empty() && !out.ends_with(' ') => out.push(' '),
            None => {}
        }
    }
    if !out.is_empty() && !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

/// Letters that are more than one with a mark, as people type them.
fn plain(c: char) -> Option<&'static str> {
    Some(match c {
        'æ' => "ae",
        'đ' | 'ð' => "d",
        'ħ' => "h",
        'ı' => "i",
        'ł' => "l",
        'ŋ' => "n",
        'ø' => "o",
        'œ' => "oe",
        'ß' => "ss",
        'þ' => "th",
        'ŧ' => "t",
        'ς' => "σ",
        _ => return None,
    })
}

/// Is this a letter of a script that has no spaces between words? A name in it is found
/// from anywhere within: "月光" is in "城里的月光".
fn without_spaces(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'
        | '\u{0e00}'..='\u{0eff}' | '\u{1780}'..='\u{17ff}' | '\u{20000}'..='\u{3ffff}')
}
