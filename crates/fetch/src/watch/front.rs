//! What an app's front page of movies and TV has, and what a title's page leads to, so that
//! every Crumpet app shows the same: which rows there are and in what order, which services
//! the person switched off, what they mean to watch, and that their own server comes before
//! any service.
//!
//! An app asks [`rows`] once and [`Row::read`] for each as it comes into view, so that one
//! slow place holds up only its own row, and nobody is asked for what is never looked at. A
//! search is rows too ([`found`]).
//!
//! What the person chose and what they marked is kept beside the shared library ([`Files`]):
//! every Crumpet app on the device goes by it. Neither is told to anybody.

use super::shelf::{Item, Shelf, Software};
use super::{
    details, find, on, open, Ask, Details, Guide, Ids, Kind, Offer, Paid, Place, Score, Service, Sort, Title, TitleId,
    Wanted,
};
use crate::error::Result;
use crate::http::Http;
use crate::told::Told;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

/// Where the person's choices, what they mean to watch and what is known of their servers
/// are kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    pub choices: PathBuf,
    pub watchlist: PathBuf,
    /// The folder of what was read on their servers (`shelf::Shelf`).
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
            choices: named("watch.json"),
            watchlist: named("watchlist.json"),
            shelves: cache.join(format!("{before}watch-shelves")), // (not shown)
        }
    }
}

/// An error where the file is there and cannot be read, so that nobody takes it for "nothing
/// was chosen" and writes that over it.
fn opened<T: Default + DeserializeOwned>(file: &Path) -> Result<T> {
    match std::fs::read(file) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e.into()),
    }
}

/// (Read anew first, and nobody else's turn meanwhile: another app may have changed it.)
fn changed<T: Default + Clone + PartialEq + DeserializeOwned + Serialize>(
    file: &Path,
    with: impl FnOnce(&mut T),
) -> Result<T> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let _turn = crate::turn::Turn::wait(file);
    let before: T = opened(file)?;
    let mut after = before.clone();
    with(&mut after);
    if after != before {
        crate::library::write_private(file, &serde_json::to_vec_pretty(&after)?)?;
    }
    Ok(after)
}

/// What the person chose.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choices {
    /// The plugins switched off: [`Service::plugin`] and [`Software::plugin`].
    pub off: Vec<String>,
}

impl Choices {
    pub fn open(file: &Path) -> Result<Choices> {
        opened(file)
    }

    /// Switch a plugin on or off.
    pub fn switch(file: &Path, plugin: &str, on: bool) -> Result<Choices> {
        changed(file, |choices: &mut Choices| {
            choices.off.retain(|off| off != plugin);
            if !on {
                choices.off.push(plugin.to_string());
            }
        })
    }

    pub fn has(&self, plugin: &str) -> bool {
        !self.off.iter().any(|off| off == plugin)
    }
}

/// A title the person means to watch, with what a card of it needs, so that the row is there
/// without asking anybody.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marked {
    pub title: Title,
    /// When it was marked, in seconds since 1970.
    pub since: i64,
}

/// What the person means to watch, the last marked first.
pub fn watchlist(file: &Path) -> Result<Vec<Marked>> {
    opened(file)
}

/// Mark a title to be watched, or take the mark off.
pub fn mark(file: &Path, title: &Title, to_watch: bool) -> Result<Vec<Marked>> {
    changed(file, |all: &mut Vec<Marked>| {
        let there = all.iter().any(|marked| marked.is(title));
        if to_watch && !there {
            all.insert(0, Marked { title: title.clone(), since: crate::library::now_unix() as i64 });
        } else if !to_watch {
            all.retain(|marked| !marked.is(title));
        }
    })
}

impl Marked {
    /// (By its own id too: a title may be marked before the person had a key, and have other
    /// ids beside it after.)
    fn is(&self, title: &Title) -> bool {
        self.title.id == title.id || self.title.is(title)
    }
}

/// What the person has, to look a title up in: read from this device alone.
#[derive(Debug, Clone, Default)]
pub struct Theirs {
    pub shelves: Vec<Shelf>,
    pub watchlist: Vec<Marked>,
    pub choices: Choices,
}

impl Theirs {
    fn servers(&self) -> impl Iterator<Item = &Shelf> {
        self.shelves.iter().filter(|shelf| self.choices.has(&shelf.software.plugin()))
    }

    /// (What a server has nobody rated is left out in Family mode as anywhere.)
    fn items<'a>(&'a self, ask: &'a Ask) -> impl Iterator<Item = (&'a Shelf, &'a Item)> {
        let all = self.servers().flat_map(|shelf| shelf.items.iter().map(move |item| (shelf, item)));
        all.filter(|(_, item)| !ask.leaves_out(item.min_age))
    }

    /// The same, a few of everything first: each server's movies and each one's shows in
    /// turn, or whoever has sixty movies would never see a show, nor a second server.
    fn in_turn<'a>(&'a self, ask: &'a Ask, only: Option<Kind>) -> Vec<(&'a Shelf, &'a Item)> {
        let mut heaps: Vec<VecDeque<(&Shelf, &Item)>> = Vec::new();
        for (shelf, item) in self.items(ask).filter(|(_, item)| only.is_none_or(|only| only == item.kind)) {
            let of = |(other, one): &(&Shelf, &Item)| {
                other.software == shelf.software && other.server == shelf.server && one.kind == item.kind
            };
            match heaps.iter_mut().find(|heap| heap.front().is_some_and(of)) {
                Some(heap) => heap.push_back((shelf, item)),
                None => heaps.push(VecDeque::from([(shelf, item)])),
            }
        }
        let mut all = Vec::new();
        while all.len() <= MOST && heaps.iter().any(|heap| !heap.is_empty()) {
            all.extend(heaps.iter_mut().filter_map(VecDeque::pop_front));
        }
        all
    }

    fn marked(&self, title: &Title) -> bool {
        self.watchlist.iter().any(|marked| marked.is(title))
    }

    fn has(&self, title: &Title) -> bool {
        self.servers().any(|shelf| shelf.find(title).is_some())
    }

    /// The person's own server that an address is at, as a picture's is: it is theirs alone,
    /// and goes when they sign out there.
    pub fn at_home(&self, address: &str) -> Option<&Shelf> {
        self.shelves.iter().find(|shelf| is_at(&shelf.address, address))
    }
}

/// Is an address on the server whose own address is `home`?
pub(crate) fn is_at(home: &str, address: &str) -> bool {
    let after = address.strip_prefix(home);
    !home.is_empty() && after.is_some_and(|after| after.is_empty() || after.starts_with(['/', '?', '#']))
}

/// What pressing a card does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opens {
    /// Its page here ([`page`]).
    Page(TitleId),
    /// Its page on the person's own server, which at home has no `https`.
    Own(String),
}

/// A title as a row shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    /// What it is told apart by in its row.
    pub key: String,
    pub name: String,
    pub kind: Kind,
    pub year: Option<u16>,
    /// Upright, 2 by 3.
    pub poster: Option<String>,
    /// For where there is no poster: a wide picture without the title's name on it, and the
    /// name as it is drawn for it, on nothing.
    pub wide: Option<String>,
    pub logo: Option<String>,
    pub score: Option<Score>,
    pub min_age: Option<u8>,
    /// The person has it on their own server.
    pub own: bool,
    /// It was read from their server.
    pub(super) of_theirs: bool,
    /// They mean to watch it.
    pub marked: bool,
    /// What is new of a show, and where.
    pub episode: Option<Fresh>,
    pub opens: Opens,
    /// What else it is known by, for finding it among what the person has.
    pub ids: Ids,
    /// A picture may be had for it: [`open::picture`], asked as the card comes into view.
    pub without_picture: Option<Box<Title>>,
}

/// A new episode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fresh {
    pub season: u32,
    /// Not there for a special.
    pub number: Option<u32>,
    pub name: String,
    /// The service that has it.
    pub on: String,
}

impl Card {
    pub(super) fn of(title: Title, theirs: &Theirs) -> Card {
        Card {
            key: title.id.to_string(),
            name: title.name.clone(),
            kind: title.id.kind,
            year: title.year,
            poster: title.poster.clone(),
            wide: title.backdrop.clone(),
            logo: title.logo.clone(),
            score: title.score,
            min_age: title.min_age,
            own: theirs.has(&title),
            of_theirs: false,
            marked: theirs.marked(&title),
            episode: None,
            opens: Opens::Page(title.id),
            ids: title.ids.clone(),
            // (Movies have none beyond what the list brought.)
            without_picture: (title.poster.is_none() && title.id.kind == Kind::Show).then(|| Box::new(title)),
        }
    }

    /// The title as this card has it, for its page to begin with ([`at_once`]). `None` for
    /// one that only the person's own server knows.
    pub fn title(&self) -> Option<Title> {
        let Opens::Page(id) = self.opens else { return None };
        // (Its own number is among them, whoever else knows it.)
        let mut ids = self.ids.clone();
        match id.place {
            Place::Tmdb => ids.tmdb = Some(id.number),
            Place::TvMaze => ids.tvmaze = Some(id.number),
            Place::Wikidata => ids.wikidata = Some(format!("Q{}", id.number)), // (not shown)
        }
        Some(Title {
            id,
            name: self.name.clone(),
            year: self.year,
            about: String::new(),
            poster: self.poster.clone(),
            logo: self.logo.clone(),
            backdrop: self.wide.clone(),
            score: self.score,
            min_age: self.min_age,
            ids,
        })
    }

    /// Say again whether the person has it or means to watch it, after either changed: a card
    /// on the screen is not to be asked for anew for that.
    pub fn renew(&mut self, theirs: &Theirs) {
        let Some(title) = self.title() else { return };
        self.marked = theirs.marked(&title);
        // (One of the person's own server's cards is there because they have it.)
        self.own = self.of_theirs || theirs.has(&title);
    }

    fn own(shelf: &Shelf, item: &Item, theirs: &Theirs) -> Card {
        // (Its page has more than the server's: who else has it, and what is like it.)
        let id = TitleId::of(item.kind, &item.ids);
        let marked =
            id.is_some_and(|id| theirs.watchlist.iter().any(|marked| marked.title.id == id || is(&marked.title, item)));
        Card {
            // (Two servers may number theirs alike.)
            key: format!("{}#{}", shelf.server, item.key),
            name: item.name.clone(),
            kind: item.kind,
            year: item.year,
            poster: item.poster.clone(),
            wide: None,
            logo: None,
            score: None,
            min_age: item.min_age,
            own: true,
            of_theirs: true,
            marked,
            episode: None,
            opens: id.map_or_else(|| Opens::Own(shelf.link(item)), Opens::Page),
            ids: item.ids.clone(),
            without_picture: None,
        }
    }
}

fn is(title: &Title, item: &Item) -> bool {
    title.id.kind == item.kind && super::same(&title.ids, &item.ids)
}

/// One row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// What the person means to watch, or of it only the movies or the shows.
    Marked(Option<Kind>),
    /// On the person's own servers; again all of it, or one kind.
    Own(Option<Kind>),
    /// Shows with a new episode today.
    Today,
    /// What a service has.
    On(Box<Service>, Kind),
    /// Found on the person's own servers.
    OwnFound(String),
    Found(String),
}

/// What is in a row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shown {
    pub cards: Vec<Card>,
    /// There is more of it: for a service, all of it is a page of its own ([`on`]).
    pub more: bool,
    /// How many Family mode left out.
    pub left_out: u32,
    /// The service has them in the person's country now, not just somewhere or once. (True
    /// for a row that is not a service's.)
    pub here: bool,
    /// Why this is not all there would be, to be shown.
    pub note: Option<Told>,
}

/// The cards of one row: more than anybody scrolls past.
const MOST: usize = 60;
/// How many services have rows of their own on the front page. The others have their page.
const SERVICES: usize = 6;

impl Row {
    /// What tells it apart from the others.
    pub fn key(&self) -> String {
        let of = |what: &str, only: &Option<Kind>| match only {
            Some(kind) => format!("{what}-{}", kind.word()), // (not shown)
            None => what.to_string(),
        };
        match self {
            Row::Marked(only) => of("marked", only), // (not shown)
            Row::Own(only) => of("own", only),       // (not shown)
            Row::Today => "today".into(),            // (not shown)
            Row::On(service, kind) => format!("{}-{}", service.id, kind.word()), // (not shown)
            Row::OwnFound(_) => "own-found".into(),  // (not shown)
            Row::Found(_) => "found".into(),         // (not shown)
        }
    }

    /// Its heading. A service's row has the service's name beside it ([`Row::service`]).
    pub fn title(&self) -> &'static str {
        match self {
            Row::Marked(_) => "To watch",
            Row::Own(_) | Row::OwnFound(_) => "On your own server",
            Row::Today => "New episodes today",
            Row::On(_, kind) => kind.label(),
            Row::Found(_) => "Movies and TV shows",
        }
    }

    pub fn service(&self) -> Option<&Service> {
        match self {
            Row::On(service, _) => Some(service),
            _ => None,
        }
    }

    /// Ask for it.
    pub fn read(&self, http: &dyn Http, ask: &Ask, theirs: &Theirs, unix: u64) -> Result<Shown> {
        let of_page = |page: super::Page, here: bool| Shown {
            more: page.more,
            left_out: page.left_out,
            here: page.here || here,
            note: page.note,
            cards: page.titles.into_iter().map(|title| Card::of(title, theirs)).collect(),
        };
        let of_cards = |cards: Vec<Card>| Shown { cards, here: true, ..Shown::default() };
        let mut shown = match self {
            Row::Marked(only) => {
                let titles = theirs.watchlist.iter().map(|marked| &marked.title);
                let titles = titles.filter(|title| only.is_none_or(|only| only == title.id.kind));
                let shown = titles.filter(|title| !ask.leaves_out(title.min_age));
                of_cards(shown.map(|title| Card::of(title.clone(), theirs)).collect())
            }
            Row::Own(only) => {
                let items = theirs.in_turn(ask, *only).into_iter();
                of_cards(items.map(|(shelf, item)| Card::own(shelf, item, theirs)).collect())
            }
            Row::OwnFound(words) => {
                let plain = |text: &str| crate::meta::plain_name(&crate::absent::folded(text));
                let said: Vec<String> = words.split_whitespace().map(plain).collect();
                let named = |item: &Item| said.iter().all(|word| plain(&item.name).contains(word.as_str()));
                let found = theirs.items(ask).filter(|(_, item)| named(item));
                of_cards(found.map(|(shelf, item)| Card::own(shelf, item, theirs)).collect())
            }
            Row::Today => {
                let on = |episode: &open::Episode| {
                    theirs.choices.has(&format!("{}{}", super::services::PLUGIN, episode.service))
                };
                let new = open::new_episodes(http, ask, unix)?.into_iter().filter(on);
                let card = |new: open::Episode| {
                    let open::Episode { show, on, season, number, name, .. } = new;
                    Card { episode: Some(Fresh { season, number, name, on }), ..Card::of(show, theirs) }
                };
                of_cards(new.map(card).collect())
            }
            Row::On(service, kind) => of_page(on(http, ask, service, first(service, *kind))?, false),
            Row::Found(words) => of_page(find(http, ask, words)?, true),
        };
        shown.more |= shown.cards.len() > MOST;
        shown.cards.truncate(MOST);
        Ok(shown)
    }
}

/// The first page of a service. One that has nothing included begins with what is sold.
pub fn first(service: &Service, kind: Kind) -> Wanted {
    let paid = if service.offers(Paid::Included) { Paid::Included } else { Paid::RentOrBuy };
    // (Of the old films that are free the newest is no more to be seen than the oldest.)
    Wanted { paid, sort: Sort::Popular, ..Wanted::first(kind) }
}

/// The services the person did not switch off, in their order.
pub fn switched_on(services: &[Service], choices: &Choices) -> Vec<Service> {
    services.iter().filter(|service| choices.has(&service.plugin())).cloned().collect()
}

/// The rows of the front page, in their order: what is the person's own first. With `only`
/// a kind, that alone. One with nothing in it is left out once it was read.
pub fn rows(ask: &Ask, services: &[Service], theirs: &Theirs, only: Option<Kind>) -> Vec<Row> {
    let wanted = |kind: Kind| only.is_none_or(|only| only == kind);
    let mut rows = Vec::new();
    if theirs.watchlist.iter().any(|marked| wanted(marked.title.id.kind) && !ask.leaves_out(marked.title.min_age)) {
        rows.push(Row::Marked(only));
    }
    if theirs.items(ask).any(|(_, item)| wanted(item.kind)) {
        rows.push(Row::Own(only));
    }
    let on = switched_on(services, &theirs.choices);
    // (Who a show is for is not known of these. And nobody is asked where no service is on
    // that a new episode could be at.)
    let could_be = on.iter().any(|service| service.has(Kind::Show) && !service.is_free_for_everyone());
    if wanted(Kind::Show) && !ask.policy.family_mode && could_be {
        rows.push(Row::Today);
    }
    // Without a key most movies have no picture, and shows do: they come first then.
    let kinds = match ask.guide() {
        Guide::Open => [Kind::Show, Kind::Movie],
        Guide::Streaming => [Kind::Movie, Kind::Show],
    };
    // (What is free for everyone has its row however many services there are.)
    let (free, paid): (Vec<Service>, Vec<Service>) = on.into_iter().partition(Service::is_free_for_everyone);
    for service in paid.into_iter().take(SERVICES).chain(free) {
        let has = kinds.into_iter().filter(|kind| wanted(*kind) && service.has(*kind));
        rows.extend(has.map(|kind| Row::On(Box::new(service.clone()), kind)));
    }
    rows
}

/// The rows of a search.
pub fn found(ask: &Ask, theirs: &Theirs, words: &str) -> Vec<Row> {
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() {
        return Vec::new();
    }
    let own = theirs.items(ask).next().is_some().then(|| Row::OwnFound(words.clone()));
    own.into_iter().chain([Row::Found(words)]).collect()
}

/// Where a title can be watched on a server of the person's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnWay {
    pub software: Software,
    /// What its owner called it.
    pub server: String,
    /// The server's page of it, for the browser.
    pub address: String,
    /// How many of a show's episodes are there.
    pub episodes: Option<u32>,
}

/// A title's page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitlePage {
    pub details: Details,
    /// On the person's own servers: before every service.
    pub own: Vec<OwnWay>,
    /// They mean to watch it.
    pub marked: bool,
    /// The names of services that have it and are switched off. (They are not among the
    /// offers, but it is worth a line that they would have it.)
    pub switched_off: Vec<String>,
    /// Everyone who has it, on or off, in the order they were told.
    offers: Vec<Offer>,
}

impl TitlePage {
    /// Say again who has it, after the person signed in or out somewhere, switched a service
    /// on or off or marked it: nobody is asked anew for that.
    pub fn renew(&mut self, theirs: &Theirs) {
        let details = Details { offers: std::mem::take(&mut self.offers), ..self.details.clone() };
        *self = beside(theirs, details);
    }
}

/// A title's page, with where the person has it already. `None` where Family mode leaves it
/// out.
pub fn page(http: &dyn Http, ask: &Ask, theirs: &Theirs, id: TitleId) -> Result<Option<TitlePage>> {
    Ok(details(http, ask, id)?.map(|details| beside(theirs, details)))
}

fn beside(theirs: &Theirs, mut details: Details) -> TitlePage {
    let has = |offer: &Offer| theirs.choices.has(&format!("{}{}", super::services::PLUGIN, offer.service));
    let offers = std::mem::take(&mut details.offers);
    let (on, off): (Vec<Offer>, Vec<Offer>) = offers.iter().cloned().partition(has);
    details.offers = on;
    let mut switched_off: Vec<String> = off.into_iter().map(|offer| offer.name).collect();
    switched_off.dedup();
    let (own, marked) = (own(theirs, &details.title), theirs.marked(&details.title));
    TitlePage { own, marked, switched_off, offers, details }
}

/// Where the person has a title already.
pub fn own(theirs: &Theirs, title: &Title) -> Vec<OwnWay> {
    let way = |shelf: &Shelf| {
        let item = shelf.find(title)?;
        Some(OwnWay {
            software: shelf.software,
            server: shelf.name.clone(),
            address: shelf.link(item),
            episodes: item.episodes,
        })
    };
    theirs.servers().filter_map(way).collect()
}

/// What a title's page has before anybody was asked, and where nobody answers: what the
/// person's own list or server knows of it, or else the list it was opened from.
pub fn at_once(theirs: &Theirs, id: TitleId, listed: Option<Title>) -> Option<TitlePage> {
    let by_id = |item: &Item| TitleId::of(item.kind, &item.ids) == Some(id);
    let item = theirs.servers().flat_map(|shelf| &shelf.items).find(|item| by_id(item));
    let of_item = |item: &Item| Title {
        id,
        name: item.name.clone(),
        year: item.year,
        about: String::new(),
        poster: item.poster.clone(),
        logo: None,
        backdrop: None,
        score: None,
        min_age: item.min_age,
        ids: item.ids.clone(),
    };
    let marked = theirs.watchlist.iter().find(|marked| marked.title.id == id).map(|marked| marked.title.clone());
    let title = marked.or_else(|| item.map(of_item)).or(listed)?;
    Some(beside(theirs, open::bare(title)))
}
