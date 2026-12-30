//! What an app's front page of music has, and what an artist's or album's page leads to, so
//! that every Crumpet app shows the same: which rows there are and in what order, which
//! services the person switched off, and that their own server comes before any service.
//!
//! All of it is read from this device: the list ([`super::load`]) and what was read on the
//! person's servers. Only pictures, words and an album's songs are asked for, by the pages
//! ([`super::about`], [`songs`]).
//!
//! What is switched off and what was read on their servers is kept where movies and TV keep
//! theirs ([`Files`]): a server switched off there is off here too.

use super::list::{Album, Artist, Id, Kind, List, Song};
use super::services::{self, way, Leads, Service, Way, What};
use super::shelf::{Item, Shelf};
use super::{Ask, Track};
use crate::error::Result;
use crate::http::Http;
use crate::parental::{speaks_of_adult_things, Policy};
use crate::watch::shelf::Software;
use std::collections::HashSet;

pub use crate::watch::front::{Choices, Files};

/// What the person has and chose: read from this device alone.
#[derive(Debug, Clone, Default)]
pub struct Theirs {
    pub shelves: Vec<Shelf>,
    pub choices: Choices,
    pub policy: Policy,
}

impl Theirs {
    fn servers(&self) -> impl Iterator<Item = &Shelf> {
        self.shelves.iter().filter(|shelf| self.choices.has(&shelf.software.plugin()))
    }

    /// The person's own server that an address is at, as a cover's is
    /// ([`crate::watch::front::Theirs::at_home`]).
    pub fn at_home(&self, address: &str) -> Option<&Shelf> {
        self.shelves.iter().find(|shelf| crate::watch::front::is_at(&shelf.address, address))
    }

    /// Is this left out in Family mode? Nobody rates music for its age, so it goes by the
    /// words in its name and its artist's. (Nothing is played here: the service that does
    /// has its own mark for explicit songs, and its own switch.)
    fn leaves_out(&self, words: &[&str]) -> bool {
        self.policy.family_mode && speaks_of_adult_things(words.iter().copied())
    }

    fn leaves_out_artist(&self, artist: &Artist) -> bool {
        self.leaves_out(&[&artist.name])
    }

    /// (By its artists too: it may be credited to them in other words.)
    fn leaves_out_album(&self, list: &List, album: &Album) -> bool {
        self.leaves_out(&[&album.name, &album.by])
            || self.policy.family_mode
                && album.artists.iter().filter_map(|at| list.artist(*at)).any(|artist| self.leaves_out_artist(&artist))
    }

    /// (A song leads to its album, so one on an album that is left out is too.)
    fn leaves_out_song(&self, list: &List, song: &Song) -> bool {
        self.leaves_out(&[&song.name, &song.by])
            || self.policy.family_mode && list.album(song.album).is_none_or(|album| self.leaves_out_album(list, &album))
    }

    /// The artist on a server. Where that knows them only by a name others have too, one of
    /// their albums has to be there as well.
    fn artist_on<'a>(&self, shelf: &'a Shelf, list: &List, artist: &Artist) -> Option<&'a Item> {
        let item = shelf.artist(artist)?;
        let sure = item.ids.artists.contains(&artist.id)
            || !list.has_namesakes(artist)
            || list.albums_of(artist).iter().any(|album| shelf.album(album).is_some());
        sure.then_some(item)
    }
}

/// What pressing a card does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opens {
    /// An artist's page here ([`artist`]).
    Artist(Id),
    /// An album's page here ([`album`]).
    Album(Id),
    /// Its page on the person's own server, which at home has no `https`. For what the list
    /// does not have.
    Own(String),
}

/// An artist, album or song as a row shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    /// What it is told apart by in its row.
    pub key: String,
    pub name: String,
    /// Who it is by. Empty for an artist.
    pub by: String,
    pub year: Option<u16>,
    /// Only of an album.
    pub kind: Option<Kind>,
    /// From the person's own server. Of others there is none: a client draws a tile.
    pub picture: Option<String>,
    /// An artist's Wikidata item, by which a picture may be had as the card comes into view
    /// ([`super::about::portraits`]).
    pub item: Option<String>,
    /// The person has it on their own server.
    pub own: bool,
    pub opens: Opens,
}

impl Card {
    fn artist(artist: &Artist, list: &List, theirs: &Theirs) -> Card {
        Card {
            key: artist.id.to_string(),
            name: artist.name.clone(),
            by: String::new(),
            year: None,
            kind: None,
            picture: None,
            item: artist.pages.wikidata(),
            own: theirs.servers().any(|shelf| theirs.artist_on(shelf, list, artist).is_some()),
            opens: Opens::Artist(artist.id),
        }
    }

    fn album(album: &Album, theirs: &Theirs) -> Card {
        let own = theirs.servers().find_map(|shelf| Some((shelf, shelf.album(album)?)));
        Card {
            key: album.id.to_string(),
            name: album.name.clone(),
            by: album.by.clone(),
            year: album.year(),
            kind: Some(album.kind),
            picture: own.and_then(|(shelf, item)| shelf.cover(item)),
            item: None,
            own: own.is_some(),
            opens: Opens::Album(album.id),
        }
    }

    /// A song opens the album it is on.
    fn song(song: &Song, list: &List) -> Option<Card> {
        let album = list.album(song.album)?;
        Some(Card {
            // (Two songs may have one name, and an album has many.)
            key: format!("song-{}", song.place), // (not shown)
            name: song.name.clone(),
            by: song.by.clone(),
            year: album.year(),
            kind: None,
            picture: None,
            item: None,
            own: false,
            opens: Opens::Album(album.id),
        })
    }

    /// An album on the person's own server. It has a page here where the server knows which
    /// album of the list it is.
    fn own(shelf: &Shelf, item: &Item, listed: &HashSet<Id>) -> Card {
        let known = item.ids.group.filter(|id| listed.contains(id));
        Card {
            // (Two servers may number theirs alike.)
            key: format!("{}#{}", shelf.server, item.key),
            name: item.name.clone(),
            by: item.by.clone(),
            year: item.year,
            kind: None,
            picture: shelf.cover(item),
            item: None,
            own: true,
            opens: known.map_or_else(|| Opens::Own(shelf.link(item)), Opens::Album),
        }
    }
}

/// One row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// Albums on the person's own servers.
    Own,
    /// Albums that came out in the last two months.
    New,
    /// Albums the most people listen to just now.
    Now,
    Artists,
    /// Albums the most people ever listened to.
    Best,
    OwnFound(String),
    ArtistsFound(String),
    AlbumsFound(String),
    SongsFound(String),
}

/// What is in a row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shown {
    pub cards: Vec<Card>,
    /// There is more of it than a row holds: [`Row::cards`] gives as many as are asked for.
    pub more: bool,
}

/// The cards of one row: more than anybody scrolls past.
const MOST: usize = 60;

impl Row {
    /// What tells it apart from the others.
    pub fn key(&self) -> &'static str {
        match self {
            Row::Own => "own",                       // (not shown)
            Row::New => "new",                       // (not shown)
            Row::Now => "now",                       // (not shown)
            Row::Artists => "artists",               // (not shown)
            Row::Best => "best",                     // (not shown)
            Row::OwnFound(_) => "own-found",         // (not shown)
            Row::ArtistsFound(_) => "artists-found", // (not shown)
            Row::AlbumsFound(_) => "albums-found",   // (not shown)
            Row::SongsFound(_) => "songs-found",     // (not shown)
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            Row::Own | Row::OwnFound(_) => "On your own server",
            Row::New => "New albums",
            Row::Now => "Popular now",
            Row::Artists | Row::ArtistsFound(_) => "Artists",
            Row::Best => "Most listened to",
            Row::AlbumsFound(_) => "Albums",
            Row::SongsFound(_) => "Songs",
        }
    }

    /// What is in it. Nobody is asked, but a search goes through the whole list: work for
    /// another thread than the screen's.
    pub fn read(&self, list: &List, theirs: &Theirs) -> Shown {
        let mut cards = self.cards(list, theirs, MOST + 1);
        let more = cards.len() > MOST;
        cards.truncate(MOST);
        Shown { cards, more }
    }

    /// The first so many of it, for a page of its own.
    pub fn cards(&self, list: &List, theirs: &Theirs, most: usize) -> Vec<Card> {
        // (A few more are looked for than are wanted, as Family mode may leave some out.)
        let found = |words: &str| list.find(words, most.saturating_mul(2));
        let artists = |all: &mut dyn Iterator<Item = Artist>| -> Vec<Card> {
            let all = all.filter(|artist| !theirs.leaves_out_artist(artist));
            all.take(most).map(|artist| Card::artist(&artist, list, theirs)).collect()
        };
        let albums = |all: &mut dyn Iterator<Item = Album>| -> Vec<Card> {
            let all = all.filter(|album| !theirs.leaves_out_album(list, album));
            all.take(most).map(|album| Card::album(&album, theirs)).collect()
        };
        match self {
            Row::Own => own_cards(list, theirs, most, |_| true),
            Row::New => albums(&mut list.new_albums()),
            Row::Now => albums(&mut list.now()),
            Row::Artists => artists(&mut list.artists()),
            Row::Best => albums(&mut list.albums()),
            Row::OwnFound(words) => {
                let said = super::list::starts(&super::list::folded(words));
                own_cards(list, theirs, most, |item| {
                    let name = super::list::folded(&format!("{} {}", item.name, item.by));
                    said.iter().all(|word| name.contains(word.as_str()))
                })
            }
            Row::ArtistsFound(words) => artists(&mut found(words).artists.into_iter()),
            Row::AlbumsFound(words) => albums(&mut found(words).albums.into_iter()),
            Row::SongsFound(words) => {
                let songs = found(words).songs.into_iter().filter(|song| !theirs.leaves_out_song(list, song));
                songs.take(most).filter_map(|song| Card::song(&song, list)).collect()
            }
        }
    }
}

fn own_cards(list: &List, theirs: &Theirs, most: usize, wanted: impl Fn(&Item) -> bool) -> Vec<Card> {
    let all = theirs.servers().flat_map(|shelf| shelf.albums.iter().map(move |item| (shelf, item)));
    let all = all.filter(|(_, item)| wanted(item) && !theirs.leaves_out(&[&item.name, &item.by]));
    let these: Vec<_> = all.take(most).collect();
    // (All are looked for at once: one by one each would go through the whole list.)
    let listed = list.known(&these.iter().filter_map(|(_, item)| item.ids.group).collect());
    these.into_iter().map(|(shelf, item)| Card::own(shelf, item, &listed)).collect()
}

/// The rows of the front page, in their order: what is the person's own first. One with
/// nothing in it is left out once it was read.
pub fn rows(theirs: &Theirs) -> Vec<Row> {
    let own = theirs.servers().any(|shelf| !shelf.albums.is_empty()).then_some(Row::Own);
    own.into_iter().chain([Row::New, Row::Now, Row::Artists, Row::Best]).collect()
}

/// The rows of a search.
pub fn found(theirs: &Theirs, words: &str) -> Vec<Row> {
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() {
        return Vec::new();
    }
    let own = theirs.servers().any(|shelf| !shelf.albums.is_empty()).then(|| Row::OwnFound(words.clone()));
    let rows = [Row::ArtistsFound(words.clone()), Row::AlbumsFound(words.clone()), Row::SongsFound(words)];
    own.into_iter().chain(rows).collect()
}

/// Where the person has something on a server of their own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnWay {
    pub software: Software,
    /// What its owner called it.
    pub server: String,
    /// The server's page of it, for the browser.
    pub address: String,
    /// How many of an album's songs are there.
    pub songs: Option<u32>,
}

/// Where a service that is switched on is opened. A button says whether that is the thing
/// itself or a search for it ([`Way::leads`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct At {
    pub service: &'static Service,
    pub way: Way,
}

/// The services that are switched on: those with a page of it first, then the others.
pub fn at(theirs: &Theirs, what: What, ask: &Ask) -> Vec<At> {
    let on = services::ALL.iter().filter(|service| theirs.choices.has(&service.plugin()));
    let mut all: Vec<At> = on.map(|service| At { service, way: way(service, what, ask) }).collect();
    all.sort_by_key(|at| at.way.leads != Leads::Title);
    all
}

/// An artist's page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtistPage {
    pub artist: Artist,
    /// On the person's own servers: before every service.
    pub own: Vec<OwnWay>,
    pub at: Vec<At>,
    /// What they made, the newest first.
    pub albums: Vec<Card>,
    /// What the most people listen to.
    pub songs: Vec<Card>,
}

impl ArtistPage {
    /// How many albums they made: singles and the like are in [`ArtistPage::albums`] too, and
    /// "22 albums" of somebody who made nine would be wrong.
    pub fn how_many_albums(&self) -> usize {
        let short = |card: &&Card| matches!(card.kind, Some(Kind::Single | Kind::Ep | Kind::Remix));
        self.albums.iter().filter(|card| !short(card)).count()
    }
}

/// `None` where the list does not have the artist, or Family mode leaves them out.
pub fn artist(list: &List, theirs: &Theirs, ask: &Ask, id: Id) -> Option<ArtistPage> {
    let artist = list.artist_by_id(id).filter(|artist| !theirs.leaves_out_artist(artist))?;
    let own = |shelf| Some(own_way(shelf, theirs.artist_on(shelf, list, &artist)?));
    let own = theirs.servers().filter_map(own).collect();
    let albums = list.albums_of(&artist).into_iter().filter(|album| !theirs.leaves_out_album(list, album));
    let songs = list.songs_of(&artist, 20).into_iter().filter(|song| !theirs.leaves_out_song(list, song)).take(10);
    Some(ArtistPage {
        own,
        at: at(theirs, What::Artist(&artist), ask),
        albums: albums.map(|album| Card::album(&album, theirs)).collect(),
        songs: songs.filter_map(|song| Card::song(&song, list)).collect(),
        artist,
    })
}

/// An album's page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumPage {
    pub album: Album,
    /// Who made it, of those who have a page here.
    pub artists: Vec<Artist>,
    pub own: Vec<OwnWay>,
    pub at: Vec<At>,
    /// From the person's own server.
    pub picture: Option<String>,
}

/// `None` where the list does not have the album, or Family mode leaves it out.
pub fn album(list: &List, theirs: &Theirs, ask: &Ask, id: Id) -> Option<AlbumPage> {
    let album = list.album_by_id(id).filter(|album| !theirs.leaves_out_album(list, album))?;
    let on: Vec<(&Shelf, &Item)> = theirs.servers().filter_map(|shelf| Some((shelf, shelf.album(&album)?))).collect();
    Some(AlbumPage {
        artists: album.artists.iter().filter_map(|place| list.artist(*place)).collect(),
        own: on.iter().map(|(shelf, item)| own_way(shelf, item)).collect(),
        at: at(theirs, What::Album(&album), ask),
        picture: on.iter().find_map(|(shelf, item)| shelf.cover(item)),
        album,
    })
}

/// The songs of an album that is shown ([`album`]), asked for as its page opens. Those
/// Family mode leaves out are not among them.
pub fn songs(http: &dyn Http, theirs: &Theirs, ask: &Ask, album: Id) -> Result<Vec<Track>> {
    let mut songs = super::songs(http, ask, album)?;
    songs.retain(|song| !theirs.leaves_out(&[&song.name, &song.by]));
    Ok(songs)
}

fn own_way(shelf: &Shelf, item: &Item) -> OwnWay {
    OwnWay { software: shelf.software, server: shelf.name.clone(), address: shelf.link(item), songs: item.songs }
}
