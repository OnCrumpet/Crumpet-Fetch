//! What an app's front page of books has, and what a title's page leads to, so that every
//! Crumpet app shows the same: which rows there are and in what order, which places the
//! person switched off, and that their own server comes before any other place.
//!
//! An app asks [`rows`] once and [`Row::read`] for each on its own, so that one slow place
//! holds up only its own row. A search is rows too ([`found`]).
//!
//! What the person chose is kept in [`Files::choices`], beside the shared library: every
//! Crumpet app on the device goes by it.

use super::following::{self, Followed};
use super::shelf::{Item, Shelf};
use super::{details, find, opds, popular, Ask, BookId, Details, Form, Kind, Place, Score, Title, Way};
use crate::error::Result;
use crate::http::Http;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// A place books come from, as a plugin the person can switch off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    pub plugin: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub page: &'static str,
}

/// In the order an app lists them.
#[rustfmt::skip]
pub const SOURCES: [Source; 8] = [
    Source { plugin: "books:mangaupdates", name: "MangaUpdates", page: "https://www.mangaupdates.com/", about: "Manga, webcomics and light novels, with links to their official translations." },
    Source { plugin: WEBTOON, name: "WEBTOON", page: "https://www.webtoons.com/", about: "New episodes of the series you follow, from WEBTOON's own feeds." },
    Source { plugin: "books:open-library", name: Place::OpenLibrary.label(), page: "https://openlibrary.org/", about: "The books most people keep on their shelves there." },
    Source { plugin: "books:gutenberg", name: Place::Gutenberg.label(), page: "https://www.gutenberg.org/", about: "Tens of thousands of older books, free to read." },
    Source { plugin: "books:librivox", name: "LibriVox", page: "https://librivox.org/", about: "Audiobooks read by volunteers, free to hear." },
    Source { plugin: "books:standard-ebooks", name: super::opds::PUBLIC[0].name, page: "https://standardebooks.org/", about: "Older books, carefully made anew and free." },
    Source { plugin: "books:kiwix", name: "Kiwix", page: "https://library.kiwix.org/", about: "Encyclopedias and other reference works to keep for reading offline." },
    Source { plugin: "books:hardcover", name: "Hardcover", page: "https://hardcover.app/", about: "Every book, found with your own key." },
];

pub(super) const WEBTOON: &str = "books:webtoon"; // (not shown)

impl Place {
    /// Which of [`SOURCES`] it is.
    pub fn plugin(self) -> &'static str {
        match self {
            Place::OpenLibrary => "books:open-library",  // (not shown)
            Place::Gutenberg => "books:gutenberg",       // (not shown)
            Place::Hardcover => "books:hardcover",       // (not shown)
            Place::LibriVox => "books:librivox",         // (not shown)
            Place::MangaUpdates => "books:mangaupdates", // (not shown)
        }
    }
}

/// Where the person's choices and what is known of their servers are kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    pub choices: PathBuf,
    pub following: PathBuf,
    /// The folder of what was read on their servers.
    pub shelves: PathBuf,
}

impl Files {
    /// Beside the shared library, by whose name a demonstration's are told apart
    /// (`demo-library.json`).
    pub fn beside(library: &Path, cache: &Path) -> Files {
        let name = library.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let before = name.strip_suffix("library.json").unwrap_or_default();
        let named = |name: &str| library.with_file_name(format!("{before}{name}"));
        Files {
            choices: named("books.json"),
            following: named("following.json"),
            shelves: cache.join(format!("{before}book-shelves")), // (not shown)
        }
    }
}

/// What the person chose.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choices {
    /// The places switched off, by [`Source::plugin`].
    pub off: Vec<String>,
}

static CHANGING: Mutex<()> = Mutex::new(());

impl Choices {
    /// An error where the file is there and cannot be read, so that nobody takes it for
    /// "nothing is switched off" and writes that over it.
    pub fn open(file: &Path) -> Result<Choices> {
        match std::fs::read(file) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Choices::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Switch a place on or off.
    pub fn switch(file: &Path, plugin: &str, on: bool) -> Result<Choices> {
        let _alone = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
        let mut choices = Choices::open(file)?;
        choices.off.retain(|off| off != plugin);
        if !on {
            choices.off.push(plugin.to_string());
        }
        crate::library::write_private(file, &serde_json::to_vec_pretty(&choices)?)?;
        Ok(choices)
    }
}

/// The person starts again with a file that cannot be read: it is put beside, not
/// deleted, and the new one is empty. For [`Files::choices`] and [`Files::following`].
pub fn start_again(file: &Path) -> Result<()> {
    let _alone = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    // (Another may be there from before.)
    let names = std::iter::once("json.unreadable".to_string()).chain((2..).map(|at| format!("json.unreadable-{at}")));
    let aside = names.map(|name| file.with_extension(name)).find(|aside| !aside.exists());
    match std::fs::rename(file, aside.unwrap_or_default()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// What pressing a card does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opens {
    /// Its page here ([`page`]).
    Page(BookId),
    /// An address in the browser.
    Address(String),
    /// The same, on the person's own server, which at home has no `https`.
    Own(String),
}

/// A title as a row shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    /// What it is told apart by in its row.
    pub key: String,
    pub name: String,
    pub by: Vec<String>,
    pub form: Form,
    pub cover: Option<String>,
    pub score: Option<Score>,
    /// The person has it on their own server.
    pub own: bool,
    /// For adults: an app covers it, and asks before it is opened.
    pub adult: bool,
    /// An episode's name, or how many are new; nothing for a title.
    pub episode: Option<Fresh>,
    pub opens: Opens,
}

/// What is new in a series the person follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fresh {
    /// The newest.
    pub name: String,
    pub published: i64,
    pub count: usize,
    /// Its feed, for [`following::seen`] once it was opened.
    pub feed: String,
}

/// One row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// New episodes of what the person follows.
    New,
    /// On the person's own servers.
    Own,
    Popular(Kind),
    /// One of [`opds::PUBLIC`], by its place there.
    Free(usize),
    /// Found on the person's own servers.
    OwnFound(String),
    Found(Kind, String),
}

/// What is in a row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shown {
    pub cards: Vec<Card>,
    /// There is a page after this one.
    pub more: bool,
    /// How many Family mode left out.
    pub left_out: u32,
    /// The names of the series whose feed could not be read.
    pub failed: Vec<String>,
}

/// The most cards of a page that is asked for. The person's own books are all there: only
/// an app knows how many of them it shows at once.
const MOST: usize = 60;

impl Row {
    /// What tells it apart from the others.
    pub fn key(&self) -> String {
        match self {
            Row::New => "new".into(),                                 // (not shown)
            Row::Own => "own".into(),                                 // (not shown)
            Row::Popular(kind) => format!("popular-{}", kind.word()), // (not shown)
            Row::Free(at) => format!("free-{at}"),                    // (not shown)
            Row::OwnFound(_) => "own-found".into(),                   // (not shown)
            Row::Found(kind, _) => format!("found-{}", kind.word()),  // (not shown)
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            Row::New => "New in what you follow",
            Row::Own | Row::OwnFound(_) => "On your own server",
            Row::Popular(Kind::Comic) => "Manga and webcomics most read this week",
            Row::Popular(Kind::Book) => "Books on the most shelves",
            Row::Popular(Kind::Audiobook) => "Audiobooks, free to hear",
            Row::Free(at) => opds::PUBLIC.get(*at).map_or("", |one| one.name),
            Row::Found(kind, _) => kind.label(),
        }
    }

    /// Which kind it is of, where it is of one.
    pub fn kind(&self) -> Option<Kind> {
        match self {
            Row::New => Some(Kind::Comic),
            Row::Own | Row::OwnFound(_) => None,
            Row::Free(_) => Some(Kind::Book),
            Row::Popular(kind) | Row::Found(kind, _) => Some(*kind),
        }
    }

    /// Whose it is, to be said under it with a link. Nothing where a place's own name is the
    /// title, or it is the person's.
    pub fn credit(&self, ask: &Ask) -> Option<(&'static str, &'static str)> {
        let place = match self {
            Row::Popular(Kind::Comic) | Row::Found(Kind::Comic, _) => Place::MangaUpdates,
            Row::Popular(Kind::Audiobook) | Row::Found(Kind::Audiobook, _) => Place::LibriVox,
            Row::Found(Kind::Book, _) if ask.uses(Place::Hardcover) => Place::Hardcover,
            Row::Popular(Kind::Book) | Row::Found(Kind::Book, _) => Place::OpenLibrary,
            Row::New | Row::Own | Row::OwnFound(_) | Row::Free(_) => return None,
        };
        Some(super::credits(place))
    }

    /// It stands on the front page, not in a search.
    fn is_on_the_front(&self) -> bool {
        !matches!(self, Row::OwnFound(_) | Row::Found(..))
    }

    /// Ask for a page of it, from 1. Only [`Row::Popular`] has more than one. What is for
    /// adults is left out on the front page unless the person wants it there.
    pub fn read(
        &self,
        http: &dyn Http,
        ask: &Ask,
        shelves: &[Shelf],
        followed: &[Followed],
        page: u32,
    ) -> Result<Shown> {
        let mut shown = self.read_all(http, ask, shelves, followed, page)?;
        if self.is_on_the_front() && !ask.policy.adult_on_home {
            shown.cards.retain(|card| !card.adult);
        }
        if !matches!(self, Row::Own | Row::OwnFound(_)) {
            shown.cards.truncate(MOST);
        }
        Ok(shown)
    }

    fn read_all(
        &self,
        http: &dyn Http,
        ask: &Ask,
        shelves: &[Shelf],
        followed: &[Followed],
        page: u32,
    ) -> Result<Shown> {
        let of_titles = |page: super::Page| Shown {
            cards: page.titles.iter().map(|title| Card::of(title, ask, shelves)).collect(),
            more: page.more,
            left_out: page.left_out,
            failed: Vec::new(),
        };
        Ok(match self {
            Row::New => {
                let (new, failed) = following::new(http, ask, followed);
                Shown { cards: new.into_iter().filter_map(Card::new).collect(), failed, ..Shown::default() }
            }
            Row::Own => {
                // The last read come last in a server's own list; which came last is not
                // known of all of them, so each server's are in its own order.
                Shown { cards: own(ask, shelves).map(Card::own).collect(), ..Shown::default() }
            }
            Row::OwnFound(words) => {
                let mut found: Vec<(u8, &Item)> = own(ask, shelves)
                    .filter_map(|item| {
                        let names = std::iter::once(&item.name).chain(&item.also);
                        Some((names.filter_map(|name| super::fits(name, &item.by, words)).min()?, item))
                    })
                    .collect();
                found.sort_by_key(|(fit, _)| *fit);
                Shown { cards: found.into_iter().map(|(_, item)| Card::own(item)).collect(), ..Shown::default() }
            }
            Row::Popular(kind) => of_titles(popular(http, ask, *kind, page)?),
            Row::Found(kind, words) => of_titles(find(http, ask, *kind, words)?),
            Row::Free(at) => {
                let Some(catalogue) = opds::PUBLIC.get(*at) else { return Ok(Shown::default()) };
                let feed = opds::public(http, ask, catalogue)?;
                Shown { cards: feed.entries.into_iter().filter_map(Card::free).collect(), ..Shown::default() }
            }
        })
    }
}

/// (A book for adults says so by its age. One without an age is not marked by anybody.)
pub fn is_for_adults(min_age: Option<u8>) -> bool {
    min_age.is_some_and(|age| age >= 18)
}

fn own<'a>(ask: &'a Ask, shelves: &'a [Shelf]) -> impl Iterator<Item = &'a Item> {
    shelves.iter().flat_map(|shelf| shelf.shown(ask))
}

impl Card {
    fn of(title: &Title, ask: &Ask, shelves: &[Shelf]) -> Card {
        Card {
            key: title.id.to_string(),
            name: title.name.clone(),
            by: title.by.clone(),
            form: title.form,
            cover: title.cover.clone(),
            score: title.score,
            own: shelves.iter().any(|shelf| shelf.find(title, &[]).iter().any(|item| !ask.leaves_out(item.min_age))),
            adult: is_for_adults(title.min_age),
            episode: None,
            opens: Opens::Page(title.id),
        }
    }

    fn own(item: &Item) -> Card {
        Card {
            // (Two servers may number theirs alike, and a book to read and to hear is two.)
            key: format!("{}#{}", item.page, item.form().label()),
            name: item.name.clone(),
            by: item.by.clone(),
            form: item.form(),
            cover: item.cover.clone(),
            score: None,
            own: true,
            adult: is_for_adults(item.min_age),
            episode: None,
            opens: Opens::Own(item.page.clone()),
        }
    }

    fn new(new: following::New) -> Option<Card> {
        let newest = new.episodes.first()?;
        Some(Card {
            key: new.series.feed.clone(),
            name: new.series.name.clone(),
            by: Vec::new(),
            form: Form::Comic,
            cover: new.series.cover.clone(),
            score: None,
            own: false,
            adult: is_for_adults(new.series.min_age),
            episode: Some(Fresh {
                name: newest.name.clone(),
                published: newest.published,
                count: new.episodes.len(),
                feed: new.series.feed.clone(),
            }),
            opens: Opens::Address(newest.url.clone()),
        })
    }

    /// A book of a free library: its page, never one of its files.
    fn free(entry: opds::Entry) -> Option<Card> {
        let form = match entry.kind() {
            Some(Kind::Audiobook) => Form::Audiobook,
            Some(Kind::Comic) => Form::Comic,
            _ => Form::Book,
        };
        let page = entry.page.filter(|page| page.starts_with("https://"))?;
        Some(Card {
            key: page.clone(),
            name: entry.name,
            by: entry.by,
            form,
            cover: entry.cover,
            score: None,
            own: false,
            adult: false,
            episode: None,
            opens: Opens::Address(page),
        })
    }
}

/// The rows of the front page, in their order: what is the person's own first. One with
/// nothing in it is left out once it was read.
pub fn rows(ask: &Ask, shelves: &[Shelf], followed: &[Followed]) -> Vec<Row> {
    let mut rows = Vec::new();
    if following::shown(ask, followed).next().is_some() && ask.has(WEBTOON) {
        rows.push(Row::New);
    }
    if own(ask, shelves).next().is_some() {
        rows.push(Row::Own);
    }
    for (kind, place) in
        [(Kind::Comic, Place::MangaUpdates), (Kind::Book, Place::OpenLibrary), (Kind::Audiobook, Place::LibriVox)]
    {
        if ask.uses(place) {
            rows.push(Row::Popular(kind));
        }
    }
    // (Nobody says for whom these are. For a small child only what has an age is shown.)
    if !ask.leaves_out(None) {
        let free = opds::PUBLIC.iter().enumerate().filter(|(_, catalogue)| ask.has(catalogue.plugin));
        rows.extend(free.map(|(at, _)| Row::Free(at)));
    }
    rows
}

/// The rows of a search.
pub fn found(ask: &Ask, shelves: &[Shelf], words: &str) -> Vec<Row> {
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() {
        return Vec::new();
    }
    let mut rows = Vec::new();
    if own(ask, shelves).next().is_some() {
        rows.push(Row::OwnFound(words.clone()));
    }
    if [Place::OpenLibrary, Place::Gutenberg, Place::Hardcover].into_iter().any(|place| ask.uses(place)) {
        rows.push(Row::Found(Kind::Book, words.clone()));
    }
    if ask.uses(Place::MangaUpdates) {
        rows.push(Row::Found(Kind::Comic, words.clone()));
    }
    if ask.uses(Place::LibriVox) {
        rows.push(Row::Found(Kind::Audiobook, words));
    }
    rows
}

/// Where a title can be opened on a server of the person's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnWay {
    pub server: String,
    pub form: Form,
    pub address: String,
    /// The server marks it for adults, which the title's own place may not: an app asks
    /// before it is opened.
    pub adult: bool,
}

/// A title's page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitlePage {
    pub details: Details,
    /// On the person's own servers: before every other way.
    pub own: Vec<OwnWay>,
    /// The feed the person follows it by. It may be another than [`Details::feed`], which
    /// goes by the language, and be there where that is not.
    pub followed: Option<String>,
    /// No place that has it is known: its only way leads to what is said of it.
    pub nowhere: bool,
}

impl TitlePage {
    /// The other places, without those switched off.
    pub fn ways(&self) -> &[Way] {
        &self.details.ways
    }

    /// How many of those are for this person: in their language, in English, or in one that is
    /// not said. They come first. A series that many publishers translate has more places than
    /// fit a page, and most say nothing to them. Where there are only such, all are.
    pub fn near(&self, ask: &Ask) -> usize {
        let near = |way: &&Way| super::official::nearness(&way.language, &ask.language) < 2;
        match self.ways().iter().take_while(near).count() {
            0 => self.ways().len(),
            near => near,
        }
    }

    /// Following it is offered: WEBTOON has a feed of it. Stopping always is.
    pub fn can_follow(&self, ask: &Ask) -> bool {
        self.followed.is_some() || (self.details.feed.is_some() && ask.has(WEBTOON))
    }

    /// What is kept once the person follows it: everything up to the newest episode there is
    /// now is not new to them.
    pub fn follow(&self, http: &dyn Http, ask: &Ask) -> Result<Option<Followed>> {
        let Some(feed) = self.details.feed.clone().filter(|_| ask.has(WEBTOON)) else { return Ok(None) };
        let series = super::webtoon::read(http, ask, &feed)?;
        Ok(Some(Followed {
            feed,
            name: self.details.title.name.clone(),
            cover: self.details.title.cover.clone(),
            id: Some(self.details.title.id),
            min_age: self.details.title.min_age,
            seen: series.episodes.first().map_or(0, |episode| episode.published),
        }))
    }
}

/// A title's page, with where the person has it already. `None` where Family mode leaves it
/// out.
pub fn page(
    http: &dyn Http,
    ask: &Ask,
    shelves: &[Shelf],
    followed: &[Followed],
    id: BookId,
) -> Result<Option<TitlePage>> {
    let Some(mut details) = details(http, ask, id)? else { return Ok(None) };
    // (Only this: which of the others comes first is for the place that names them.)
    details.ways.sort_by_key(|way| super::official::nearness(&way.language, &ask.language) == 2);
    let own = shelves.iter().flat_map(|shelf| {
        let there = shelf.find(&details.title, &details.also);
        there.into_iter().filter(|item| !ask.leaves_out(item.min_age)).map(|item| OwnWay {
            server: shelf.name.clone(),
            form: item.form(),
            address: item.page.clone(),
            adult: is_for_adults(item.min_age),
        })
    });
    let own = own.collect();
    let same = |known: &&Followed| known.id == Some(id) || Some(&known.feed) == details.feed.as_ref();
    let followed = followed.iter().find(same).map(|known| known.feed.clone());
    let nowhere = details.ways.is_empty() && details.page.starts_with("https://");
    if nowhere {
        let (name, url) = (id.place.label().to_string(), details.page.clone());
        details.ways.push(Way { name, url, language: String::new() });
    }
    Ok(Some(TitlePage { details, own, followed, nowhere }))
}
