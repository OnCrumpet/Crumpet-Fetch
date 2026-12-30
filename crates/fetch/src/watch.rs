//! Movies and TV: what each streaming service has, and which of it is on a server of the
//! person's own already.
//!
//! Nothing is played or downloaded here. A title is opened where it is: in the service's
//! own app or website, or on the person's own server.
//!
//! * [`mod@services`] – the streaming services, each a plugin of its own that can be switched
//!   off (`watch:netflix`)
//! * [`open`]     – what is known of them without a key: Wikidata, TVmaze and Wikipedia
//! * [`streaming`] – with the person's own key: the Streaming Availability API by Movie of
//!   the Night, which has who shows what in which country, at which address and price
//! * [`links`]    – a title's own page at a service, by the ids Wikidata has
//! * [`shelf`]    – what the person has on their own Jellyfin, Emby or Plex
//! * [`front`]    – which rows an app's front page has and in what order, what the person
//!   switched off and marked to watch, and a title's page with their own library first
//! * [`boards`]   – the youngest age a rating means, for Family mode
//!
//! The services themselves are not asked: Netflix ended its interface for others in 2014,
//! and its terms (1.8, of April 10, 2026) allow no program to read the site; the others
//! offer none either.
//!
//! # With a key, and without
//!
//! Everyone brings a key of their own for the Streaming Availability API, which is free, or
//! none ([`Ask::key`]): no Crumpet app comes with one. [`Guide`] says which of the two
//! answers.
//!
//! | | without a key | with one |
//! |---|---|---|
//! | what a service has | what Wikidata's editors noted, for any country, now or once | what it has in the person's country now, and what it rents and sells |
//! | opening a title there | its page where Wikidata has it, else a search | its page |
//! | pictures | of shows, and the few of movies that are free to use | nearly all |
//! | search, a title's page, the person's own servers | yes | yes |
//! | films that are free for everyone, at Wikimedia Commons and Blender Studio | yes | yes |
//!
//! Only places that let an app that earns money use them are asked. The Movie Database is
//! not, with nobody's key: it is free for what earns nothing alone (its developers' FAQ,
//! read on 2026-12-29). Its *numbers* are used, which Wikidata has under CC0 and the others
//! know titles by.
//!
//! So a client says of a list without a key that a title may not be on the service in the
//! person's country ([`Details::here`], [`Page::here`]), and never that it is.
//!
//! # For a client
//!
//! 1. [`services`](fn@services) when the person opens Movies & TV, and then [`front`]: its
//!    rows for the front page and for a search, and its page of a title. For all there is on
//!    one service, [`on`]. Each asks whichever guide there is.
//! 2. Shows without a picture get theirs one at a time, as they come into view
//!    ([`open::picture`]).
//! 3. On a title's page what the person has comes first ([`front::TitlePage::own`]), then
//!    [`Details::offers`], each opened with [`links::way`]. [`open::similar`] comes last,
//!    once the page is there.
//! 4. The words in [`credits`] are shown wherever any of this is, with their links: every
//!    one of these places asks for it.
//! 5. Where a key stops being taken, or its questions for the month are used up, what is
//!    known without one is given instead, with the reason in [`Page::note`] and
//!    [`Details::note`] to show beside it.

pub mod boards;
pub mod front;
pub mod links;
pub mod open;
pub mod services;
pub mod shelf;
pub mod streaming;

use crate::error::{Error, Result};
use crate::http::{CachedHttp, Http};
use crate::parental::Policy;
use crate::told::Told;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

pub use services::Service;

/// Who answers: see the table above.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Guide {
    /// Wikidata, TVmaze and Wikipedia, which ask for no key.
    #[default]
    Open,
    /// The Streaming Availability API, with the person's own key, and those too.
    Streaming,
}

const OPEN: [(&str, &str); 3] = [
    ("Titles and services come from Wikidata.", "https://www.wikidata.org/"),
    ("Shows and their pictures come from TVmaze (CC BY-SA 4.0).", "https://www.tvmaze.com/"),
    ("Descriptions come from Wikipedia (CC BY-SA 4.0).", "https://www.wikipedia.org/"),
];

/// What a client has to show with anything from a guide: the words, and where they lead.
pub fn credits(guide: Guide) -> &'static [(&'static str, &'static str)] {
    match guide {
        // (The first in the words its terms give.)
        Guide::Streaming => &[
            (
                "Streaming availability metadata and images are provided by Streaming Availability API by Movie of the Night.",
                "https://www.movieofthenight.com/about/api", // (not shown)
            ),
            OPEN[0],
            OPEN[1],
            OPEN[2],
        ],
        Guide::Open => &OPEN,
    }
}

/// A movie or a show. (Music, when it comes, is not one of these: it has no country's
/// services, no seasons and other pages.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Kind {
    Movie,
    Show,
}

impl Kind {
    pub const BOTH: [Kind; 2] = [Kind::Movie, Kind::Show];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Movie => "Movies",
            Kind::Show => "TV shows",
        }
    }

    fn word(self) -> &'static str {
        match self {
            Kind::Movie => "movie", // (not shown)
            Kind::Show => "show",   // (not shown)
        }
    }
}

/// Whose number a title is known by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Place {
    /// Its number at The Movie Database, which most titles have at Wikidata and everywhere
    /// else: the one used wherever it is known, so that a title marked before the person had a key is the same after.
    Tmdb,
    Wikidata,
    TvMaze,
}

impl Place {
    pub fn label(self) -> &'static str {
        match self {
            Place::Tmdb => "TMDB",
            Place::Wikidata => "Wikidata",
            Place::TvMaze => "TVmaze",
        }
    }

    fn before(self) -> &'static str {
        match self {
            Place::Tmdb => "",
            Place::Wikidata => "Q",   // (not shown)
            Place::TvMaze => "maze-", // (not shown)
        }
    }
}

/// Which title: its kind, and its number at one of the places that know it. Written
/// `movie:45745`, `movie:Q1234` or `show:maze-83`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TitleId {
    pub kind: Kind,
    pub place: Place,
    pub number: u64,
}

impl TitleId {
    pub fn new(kind: Kind, place: Place, number: u64) -> TitleId {
        TitleId { kind, place, number }
    }

    pub fn parse(text: &str) -> Option<TitleId> {
        let (kind, rest) = text.trim().split_once(':')?;
        let kind = Kind::BOTH.into_iter().find(|known| known.word() == kind)?;
        let places = [Place::Wikidata, Place::TvMaze, Place::Tmdb];
        let (place, number) = places.into_iter().find_map(|place| Some((place, rest.strip_prefix(place.before())?)))?;
        Some(TitleId { kind, place, number: positive(number)? })
    }

    /// By the best of the ids a title has.
    pub fn of(kind: Kind, ids: &Ids) -> Option<TitleId> {
        let item = || positive(ids.wikidata.as_deref()?.strip_prefix('Q')?);
        let at = |place: Place| move |number: u64| TitleId { kind, place, number };
        ids.tmdb.map(at(Place::Tmdb)).or_else(|| item().map(at(Place::Wikidata))).or(ids.tvmaze.map(at(Place::TvMaze)))
    }
}

impl fmt::Display for TitleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}{}", self.kind.word(), self.place.before(), self.number)
    }
}

/// A number written in digits alone, above nought. (`parse` would take a "+" too.)
fn positive(text: &str) -> Option<u64> {
    let plain = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    text.parse().ok().filter(|number| plain && *number > 0)
}

/// What the person's device and choices add to a question.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Ask {
    /// The person's own key for the Streaming Availability API. Empty for none, and it is
    /// never asked then.
    pub key: String,
    /// The language names and descriptions are wanted in (`de`, `pt-BR`).
    pub language: String,
    /// The country whose services count, as two capital letters.
    pub country: String,
    /// What Family mode leaves out.
    pub policy: Policy,
    /// Where answers are kept: a folder of their own in Crumpet's cache. Never a key.
    pub cache: PathBuf,
}

impl Ask {
    pub fn guide(&self) -> Guide {
        if self.key.trim().is_empty() {
            Guide::Open
        } else {
            Guide::Streaming
        }
    }

    /// The same connection, with answers kept for so long.
    fn keeping<'a>(&self, http: &'a dyn Http, long: Duration) -> CachedHttp<Lent<'a>> {
        CachedHttp::new(Lent(http), self.cache.clone(), long)
    }

    /// Does Family mode leave out what is for this age? What nobody rated is left out too:
    /// here that is most of TV, some of it for adults only, and nothing else would tell.
    /// (An app without a rating stays: most have none, and few are for adults.) With no
    /// age chosen, what is for adults is what America rates R or TV-MA, and up.
    pub fn leaves_out(&self, age: Option<u8>) -> bool {
        self.policy.family_mode && age.is_none_or(|age| age > self.policy.up_to_age.unwrap_or(16))
    }
}

/// What nobody has looked at for this long is dropped.
const FORGOTTEN: Duration = Duration::from_secs(60 * 24 * 60 * 60);
const HOUR: Duration = Duration::from_secs(60 * 60);

/// A connection that is somebody else's, for a [`CachedHttp`] of this module's own.
pub(crate) struct Lent<'a>(pub(crate) &'a dyn Http);

impl Http for Lent<'_> {
    fn get(&self, url: &str) -> Result<String> {
        whole(crate::meta::get(self.0, url)?)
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

/// An answer worth keeping: a whole one, and no word of trouble sent as one (Wikimedia says
/// "too busy" with a status that says all is well). Else what was kept before is given, and
/// it is asked again the next time.
fn whole(text: String) -> Result<String> {
    let odd = || Error::Network("The answer could not be read. Try again later.".into());
    let read: serde_json::Value = serde_json::from_str(&text).map_err(|_| odd())?;
    match read.get("error").is_none_or(serde_json::Value::is_null) {
        true => Ok(text),
        false => Err(odd()),
    }
}

/// (The key is left out, so that no log has it.)
impl fmt::Debug for Ask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Ask {{ {} {} {:?} }}", self.language, self.country, self.policy)
    }
}

/// The ids other places know a title by.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ids {
    pub tmdb: Option<u64>,
    /// `tt1727587`.
    pub imdb: Option<String>,
    pub tvdb: Option<u64>,
    pub tvmaze: Option<u64>,
    /// Its Wikidata item (`Q19798734`).
    pub wikidata: Option<String>,
}

/// Whose score a title has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Rater {
    TvMaze,
    MovieOfTheNight,
}

impl Rater {
    pub fn label(self) -> &'static str {
        match self {
            Rater::TvMaze => "TVmaze",                      // (not shown)
            Rater::MovieOfTheNight => "Movie of the Night", // (not shown)
        }
    }
}

/// What people make of a title.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Score {
    /// Out of a hundred.
    pub of_100: u8,
    /// Whose people. To be said beside it.
    pub from: Rater,
}

/// A movie or show as a list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Title {
    pub id: TitleId,
    /// In the person's language, where it has a name there.
    pub name: String,
    pub year: Option<u16>,
    /// A line or more about it.
    pub about: String,
    /// Upright, 2 by 3.
    pub poster: Option<String>,
    /// Its name as it is drawn for it, on nothing: for a card without a poster.
    pub logo: Option<String>,
    /// Wide, for the top of its page.
    pub backdrop: Option<String>,
    /// `None` where nobody, or too few, have said.
    pub score: Option<Score>,
    /// The youngest age it is for, where a list says so.
    pub min_age: Option<u8>,
    pub ids: Ids,
}

impl Title {
    /// Are these the same title? By an id both have, never by the name.
    pub fn is(&self, other: &Title) -> bool {
        self.id.kind == other.id.kind && same(&self.ids, &other.ids)
    }
}

/// Do these share an id? The first both have decides: a slip in one place's list of the
/// others' ids is not made up for by another.
pub(crate) fn same(one: &Ids, other: &Ids) -> bool {
    fn both<T: PartialEq>(one: &Option<T>, other: &Option<T>) -> Option<bool> {
        Some(one.as_ref()? == other.as_ref()?)
    }
    both(&one.tmdb, &other.tmdb)
        .or_else(|| both(&one.imdb, &other.imdb))
        .or_else(|| both(&one.tvdb, &other.tvdb))
        .or_else(|| both(&one.tvmaze, &other.tvmaze))
        .or_else(|| both(&one.wikidata, &other.wikidata))
        .unwrap_or(false)
}

/// What comes first in a list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Sort {
    #[default]
    Popular,
    Newest,
}

impl Sort {
    pub const ALL: [Sort; 2] = [Sort::Popular, Sort::Newest];

    pub fn label(self) -> &'static str {
        match self {
            Sort::Popular => "Popular",
            Sort::Newest => "Newest",
        }
    }
}

/// What is paid for a title on a service: nothing more than the service itself, or the
/// title. Some have both (Prime Video, Apple TV, YouTube), and a client offers the two
/// apart ([`Service::offers`]). Without a key it makes no difference.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Paid {
    /// With a subscription, free or with ads.
    #[default]
    Included,
    RentOrBuy,
}

impl Paid {
    pub const ALL: [Paid; 2] = [Paid::Included, Paid::RentOrBuy];

    pub fn label(self) -> &'static str {
        match self {
            Paid::Included => "Included",
            Paid::RentOrBuy => "Rent or buy",
        }
    }
}

/// Which of what a service has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Wanted {
    pub kind: Kind,
    pub sort: Sort,
    pub paid: Paid,
    /// From 1.
    pub page: u32,
    /// Whose list it goes on with: [`Page::guide`] of the page before it. The two are not in
    /// one order, so a list that began without the key ends without it.
    pub guide: Option<Guide>,
}

impl Wanted {
    pub fn first(kind: Kind) -> Wanted {
        Wanted { kind, sort: Sort::default(), paid: Paid::default(), page: 1, guide: None }
    }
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
    /// The service has them in the person's country now, not just somewhere or once.
    pub here: bool,
    /// Whose list it is, for the next page of it ([`Wanted::guide`]).
    pub guide: Guide,
    /// Why this is not all there would be, to be shown: the key did not help, or somebody
    /// did not answer.
    pub note: Option<Told>,
}

/// How a service offers a title.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum How {
    /// Part of a subscription.
    Subscription,
    /// Without paying, with advertising most often.
    Free,
    /// Part of a channel that is paid for apart, inside the service.
    Channel,
    Rent,
    Buy,
}

impl How {
    pub fn label(self) -> &'static str {
        match self {
            How::Subscription => "With a subscription",
            How::Free => "Free",
            How::Channel => "With a channel",
            How::Rent => "Rent",
            How::Buy => "Buy",
        }
    }

    /// Is the title paid for, or the service? (A channel is one more service.)
    pub fn paid(self) -> Paid {
        match self {
            How::Subscription | How::Free | How::Channel => Paid::Included,
            How::Rent | How::Buy => Paid::RentOrBuy,
        }
    }
}

/// One way a service has a title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deal {
    pub how: How,
    /// What it costs, as an amount ("3.99") and its currency ("EUR"), where the whole title
    /// can be had for one.
    pub price: Option<(String, String)>,
    /// The last day it is there, in seconds since 1970, where that is known.
    pub until: Option<i64>,
}

/// A service's name as it draws it: for a light ground and for a dark one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Logo {
    pub on_light: String,
    pub on_dark: String,
}

/// One service that has a title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// The plugin it belongs to, `netflix`: what a client switches off, and what
    /// [`links::way`] opens.
    pub service: String,
    pub name: String,
    /// The channel inside the service that has it ("Paramount+" in Prime Video), where it
    /// is not the service itself.
    pub channel: Option<String>,
    pub logo: Option<Logo>,
    /// Every way it has it, the cheapest to the person first. Empty where nobody said that
    /// it has it now and here, only that it did once, somewhere, or that it was made for it:
    /// a client says so of each such offer, whatever [`Details::here`] is.
    pub deals: Vec<Deal>,
    /// The title's own page there, for this country.
    pub url: Option<String>,
}

/// What a title's page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Details {
    pub title: Title,
    /// The name it came out under, where that is another.
    pub original: Option<String>,
    /// The names of its genres.
    pub genres: Vec<String>,
    /// A movie's length in minutes, or an episode's.
    pub minutes: Option<u32>,
    pub seasons: Option<u32>,
    pub episodes: Option<u32>,
    /// The day it came out, or a show's first: `2010-09-27`, or less where less is known.
    pub released: String,
    /// Who it is for, as a board writes it ("PG-13"). The age is [`Title::min_age`].
    pub rating: Option<String>,
    /// A movie's directors, or who made the show.
    pub by: Vec<String>,
    pub cast: Vec<String>,
    /// The services that have it.
    pub offers: Vec<Offer>,
    /// They have it in the person's country now. Else it is only known to be, or to have
    /// been, on them somewhere, and a client says so: but for an offer that says how
    /// ([`Offer::deals`]), of a film that is free for everyone.
    pub here: bool,
    /// The page that lists who has it in the person's country, for the browser.
    pub offers_page: Option<String>,
    /// Its own pages at the services.
    pub pages: links::Pages,
    /// Where this title's own words and picture are from, by name and page.
    pub from: Vec<(String, String)>,
    /// Why this is not all there would be, to be shown: the key did not help, or somebody
    /// did not answer.
    pub note: Option<Told>,
}

/// The streaming services there are for the person, the big ones first. Where the key does
/// not help just now, those that are known without.
pub fn services(http: &dyn Http, ask: &Ask) -> Vec<Service> {
    crate::http::forget_older_than(&ask.cache, FORGOTTEN);
    let here = match ask.guide() {
        Guide::Open => None,
        Guide::Streaming => streaming::services(http, ask).ok(),
    };
    here.unwrap_or_else(|| open::services(&ask.country))
}

/// What a service has.
pub fn on(http: &dyn Http, ask: &Ask, service: &Service, wanted: Wanted) -> Result<Page> {
    let wanted = Wanted { page: wanted.page.max(1), ..wanted };
    // (Nor is it asked about one it has no word for.)
    let open = ask.guide() == Guide::Open || wanted.guide == Some(Guide::Open);
    if open || services::known_by(&service.id).is_some_and(|known| known.there.is_empty()) {
        return open::on(http, ask, service, wanted);
    }
    // (One remembered from before there was a key does not know what it is there.)
    let there = match &service.there {
        Some(there) => Ok(Some(there.clone())),
        None => streaming::services(http, ask)
            .map(|all| all.into_iter().find(|known| known.id == service.id).and_then(|known| known.there)),
    };
    let e = match there {
        Ok(None) => return open::on(http, ask, service, wanted),
        Ok(Some(there)) => match streaming::on(http, ask, &there, wanted) {
            Ok(page) => return Ok(page),
            Err(e) => e,
        },
        Err(e) => e,
    };
    // (A later page of the one list is not the next page of the other.)
    if wanted.page > 1 {
        return Err(e);
    }
    match open::on(http, ask, service, wanted) {
        Ok(page) if !page.titles.is_empty() => Ok(Page { note: Some(e.told("")), ..page }),
        _ => Err(e),
    }
}

/// Movies and shows by name.
pub fn find(http: &dyn Http, ask: &Ask, words: &str) -> Result<Page> {
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() {
        return Ok(Page { page: 1, ..Page::default() });
    }
    if ask.guide() == Guide::Open {
        return open::find(http, ask, &words);
    }
    // Both: the one has the pictures, the other the names in every language.
    let (theirs, known) = (streaming::find(http, ask, &words), open::find(http, ask, &words));
    let (theirs, known) = match (theirs, known) {
        (Ok(theirs), Ok(known)) => (theirs, known),
        // (That one found nothing is not that there is nothing, while the other did not answer.)
        (Ok(theirs), Err(e)) if theirs.titles.is_empty() => return Err(e),
        (Ok(theirs), Err(e)) => return Ok(Page { note: theirs.note.or(Some(e.told(""))), ..theirs }),
        (Err(e), Ok(known)) if known.titles.is_empty() => return Err(e),
        (Err(e), Ok(known)) => return Ok(Page { note: Some(e.told("")), ..known }),
        (Err(e), Err(_)) => return Err(e),
    };
    // (Each has left out already what Family mode does.)
    let left_out = theirs.left_out.max(known.left_out);
    let mut titles = theirs.titles;
    for title in known.titles {
        match titles.iter_mut().find(|known| known.is(&title)) {
            Some(known) => known.min_age = known.min_age.or(title.min_age),
            None => titles.push(title),
        }
    }
    let said = crate::meta::plain_name(&words);
    titles.sort_by_key(|title| crate::meta::plain_name(&title.name) != said);
    Ok(Page { titles, page: 1, left_out, note: theirs.note.or(known.note), ..Page::default() })
}

/// A title's page. `None` where Family mode leaves it out.
pub fn details(http: &dyn Http, ask: &Ask, id: TitleId) -> Result<Option<Details>> {
    let known = open::details(http, ask, id);
    let found = match (ask.guide(), known) {
        (Guide::Open, known) => known?,
        // (Who it is for is not known then.)
        (Guide::Streaming, Err(e)) if ask.policy.family_mode => return Err(e),
        (Guide::Streaming, known) => {
            let ids = known.as_ref().map_or_else(|_| open::ids_of(id), |page| page.title.ids.clone());
            match (streaming::show(http, ask, id.kind, &ids), known) {
                (Ok(Some(show)), known) => streaming::add(ask, known.ok(), show)
                    .ok_or_else(|| Error::NotFound("This title could not be found.".into()))?,
                (Ok(None), known) => known?,
                (Err(e), Ok(page)) => Details { note: Some(e.told("")), ..page },
                (Err(e), Err(_)) => return Err(e),
            }
        }
    };
    Ok(Some(found).filter(|found| !ask.leaves_out(found.title.min_age)))
}

#[cfg(test)]
mod tests;
