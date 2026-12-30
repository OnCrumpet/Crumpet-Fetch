//! The Streaming Availability API by Movie of the Night, with the person's own key: what
//! each streaming service has in their country now, the title's own page there, and what it
//! costs to rent or buy.
//!
//! * the country's services: `/countries/de`
//! * what one has: `/shows/search/filters?country=de&catalogs=netflix.subscription&…`
//! * by name: `/shows/search/title?country=de&title=…`
//! * a title: `/shows/{an IMDb id, or movie/155}?country=de`
//!
//! A key is free for 1,000 questions a month, and each person makes their own at
//! developers.movieofthenight.com. So answers are kept for days, and nothing is asked that
//! is known without. Answers are kept under the address, which has no key in it: that goes
//! in a header.
//!
//! Its terms (of December 7, 2026) allow every plan, the free one too, in apps that earn
//! money, name apps that help to find something to watch as allowed, and let answers be
//! kept as long as they are needed. They ask for the words in [`super::credits`]. The
//! posters and the services' logos are not theirs to give leave for, and they say so: those
//! belong to the studios and the services.
//!
//! It answers in English, Spanish, French or Turkish, and says nothing about who a title is
//! for. Names in the other languages, and ages for Family mode, are Wikidata's.
//!
//! [Written from its published description, version 4, and read against the answers it
//! publishes as examples (www.movieofthenight.com/v4/examples/…) on 2026-12-29. Not run
//! with a key: none was at hand. Without one it answers 401 with a line of JSON.]

use super::services::{Service, There, KNOWN};
use super::{
    open, positive, Ask, Deal, Details, Guide, How, Ids, Kind, Logo, Offer, Page, Place, Rater, Score, Sort, Title,
    TitleId, Wanted, HOUR,
};
use crate::error::{Error, Result};
use crate::http::{url_encode, CachedHttp, Http};
use crate::told::Told;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::Duration;

const API: &str = "https://api.movieofthenight.com/v4";
/// Where a person makes a key of their own.
pub const KEYS: &str = "https://developers.movieofthenight.com/";
/// The languages it answers in.
const LANGUAGES: [&str; 4] = ["en", "es", "fr", "tr"];
/// Lists change by the day, and each costs one of the month's questions.
const LISTS: Duration = Duration::from_secs(2 * 24 * 3600);

/// Where one title is asked for by its number.
const ONE: &str = "https://api.movieofthenight.com/v4/shows/"; // (not shown)

/// The connection with the key, behind the cache.
struct WithKey<'a> {
    http: &'a dyn Http,
    key: &'a str,
}

impl Http for WithKey<'_> {
    fn get(&self, url: &str) -> Result<String> {
        match self.http.get_with_key(url, "X-API-Key", self.key) {
            Ok(said) => super::whole(said),
            // (That it does not know a title is an answer too, and kept as one: asked again each
            // time the page is opened, it would cost one of the month's questions each time.)
            Err(Error::NotFound(_) | Error::Status { code: 404, .. }) if url.starts_with(ONE) => Ok("null".into()),
            Err(e) => Err(e),
        }
    }

    fn download(&self, url: &str, _: &std::path::Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::Unsupported(format!("cannot download {url}"))) // (not shown)
    }
}

/// What went wrong, in words for the person where they can do something about it.
fn told(e: Error) -> Error {
    match e {
        Error::Status { code: 401 | 403, .. } => refused(),
        Error::Status { code: 429, .. } => Told::new("Your key for Movie of the Night has reached its limit for now.")
            .detail("A free key allows 1,000 requests a month. Until then, what is known without a key is shown.")
            .into(),
        other => other,
    }
}

fn refused() -> Error {
    Told::new("Movie of the Night didn't accept your key.")
        .detail("Copy it again from developers.movieofthenight.com.")
        .into()
}

/// Can this be a key? (What one looks like is not published: it is only made sure that it
/// is one word that can go in a header.)
pub fn looks_like_a_key(key: &str) -> bool {
    let key = key.trim();
    (16..=512).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.=+/".contains(&b))
}

/// Ask whether this key is taken, before it is kept. Costs one question.
pub fn check(http: &dyn Http, key: &str) -> Result<()> {
    let key = key.trim();
    if !looks_like_a_key(key) {
        return Err(Told::new("This doesn't look like a key.")
            .detail("Copy it from developers.movieofthenight.com, where it is shown once you have an account.")
            .into());
    }
    WithKey { http, key }.get(&format!("{API}/genres")).map(|_| ()).map_err(told)
}

/// What an address says, and whether that is an old answer, given for want of a new one.
fn ask_for<T: DeserializeOwned>(http: &dyn Http, ask: &Ask, url: &str, long: Duration) -> Result<(T, bool)> {
    let key = ask.key.trim();
    if !looks_like_a_key(key) {
        return Err(refused());
    }
    let kept = CachedHttp::new(WithKey { http, key }, ask.cache.clone(), long);
    // (Told after the cache, which gives an older answer where the limit is reached.)
    let said = serde_json::from_str(&kept.get(url).map_err(told)?)?;
    Ok((said, kept.stale(url)))
}

/// What is said beside an old answer: a service may have added and dropped things since.
fn of_before() -> Told {
    Told::new("This is what Movie of the Night said a while ago, and may have changed.")
        .detail("It could not be asked again: it did not answer, or your key has reached its limit for now.")
}

fn now() -> i64 {
    crate::library::now_unix() as i64
}

fn country(ask: &Ask) -> String {
    crate::region::country(&ask.country).unwrap_or_else(|| "US".into()).to_lowercase()
}

fn language(ask: &Ask) -> Option<&'static str> {
    let said = crate::meta::wikidata::language_code(&ask.language);
    LANGUAGES.into_iter().find(|known| *known == said)
}

fn in_language(ask: &Ask) -> &'static str {
    language(ask).unwrap_or("en")
}

/// An address of the web, for the browser: what a service's page has to be.
fn page(url: &str) -> Option<String> {
    let plain = url.len() < 2000 && !url.contains(|c: char| c.is_whitespace() || c.is_control() || c == '"');
    let host = url.strip_prefix("https://")?.split(['/', '?', '#']).next()?;
    let named = host.contains('.') && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'));
    (plain && named).then(|| url.to_string())
}

/// A picture of theirs.
fn picture(url: &str) -> Option<String> {
    let theirs = ["https://cdn.movieofthenight.com/", "https://media.movieofthenight.com/"];
    page(url).filter(|url| theirs.iter().any(|at| url.starts_with(at)))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Logos {
    light_theme_image: String,
    dark_theme_image: String,
}

impl Logos {
    fn logo(&self) -> Option<Logo> {
        let (on_light, on_dark) = (picture(&self.light_theme_image)?, picture(&self.dark_theme_image)?);
        Some(Logo { on_light, on_dark })
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Named {
    id: String,
    name: String,
    image_set: Logos,
    /// Only in a country's list: which ways it has anything at all.
    streaming_option_types: BTreeMap<String, bool>,
}

/// The ways it has something, by its words for them.
const WAYS: [(&str, How); 5] = [
    ("subscription", How::Subscription), // (not shown)
    ("free", How::Free),                 // (not shown)
    ("addon", How::Channel),             // (not shown)
    ("rent", How::Rent),                 // (not shown)
    ("buy", How::Buy),                   // (not shown)
];

fn word(how: How) -> &'static str {
    WAYS.iter().find(|(_, known)| *known == how).map_or("", |(word, _)| word)
}

/// What a service of theirs is called here: its id among `KNOWN`, else theirs.
fn own_id(there: &str) -> Option<String> {
    let known = KNOWN.iter().find(|known| known.there == there && !there.is_empty());
    let plain = !there.is_empty() && there.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    known.map(|known| known.id.to_string()).or_else(|| plain.then(|| there.to_string()))
}

/// The services of the person's country, the best liked first; then those of `KNOWN` it
/// has no word for (YouTube), with what is known of them without a key.
pub fn services(http: &dyn Http, ask: &Ask) -> Result<Vec<Service>> {
    #[derive(Deserialize)]
    struct Country {
        #[serde(default)]
        services: Vec<Named>,
    }
    let url = format!("{API}/countries/{}?output_language=en", country(ask));
    let (here, _): (Country, _) = ask_for(http, ask, &url, 7 * 24 * HOUR)?;
    let read = |(order, named): (usize, Named)| {
        let id = own_id(&named.id)?;
        let has = |word: &str| named.streaming_option_types.get(word).copied().unwrap_or(false);
        let how = WAYS.iter().filter(|(word, _)| has(word)).map(|(_, how)| *how).collect();
        let name = KNOWN.iter().find(|known| known.id == id).map_or(named.name.trim(), |known| known.name).to_string();
        let logo = named.image_set.logo();
        let there = Some(There { id: named.id, how });
        (!name.is_empty()).then_some(Service { id, name, logo, there, movies: true, shows: true, order: order as u32 })
    };
    let mut found: Vec<Service> = here.services.into_iter().enumerate().filter_map(read).collect();
    let after = found.len() as u32;
    let unheard = |service: &Service| KNOWN.iter().any(|known| known.id == service.id && known.there.is_empty());
    let others = open::services(&ask.country).into_iter().filter(unheard);
    found.extend(others.map(|service| Service { order: after + service.order, ..service }));
    Ok(found)
}

/// A title as it has it.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Show {
    show_type: String,
    imdb_id: String,
    tmdb_id: String,
    title: String,
    original_title: String,
    overview: String,
    release_year: Option<u16>,
    first_air_year: Option<u16>,
    genres: Vec<Named>,
    directors: Vec<String>,
    creators: Vec<String>,
    cast: Vec<String>,
    rating: u8,
    season_count: Option<u32>,
    episode_count: Option<u32>,
    runtime: Option<u32>,
    image_set: Pictures,
    streaming_options: BTreeMap<String, Vec<Value>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Pictures {
    vertical_poster: BTreeMap<String, String>,
    horizontal_backdrop: BTreeMap<String, String>,
}

/// One way to see a title in a country.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Way {
    service: Named,
    #[serde(rename = "type")]
    how: String,
    addon: Option<Named>,
    link: String,
    price: Option<Price>,
    expires_on: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Price {
    amount: String,
    currency: String,
}

impl Show {
    fn kind(&self) -> Option<Kind> {
        match self.show_type.as_str() {
            "movie" => Some(Kind::Movie), // (not shown)
            "series" => Some(Kind::Show), // (not shown)
            _ => None,
        }
    }

    /// Its number at TMDB. (`movie/155`, `tv/87108`)
    fn number(&self) -> Option<u64> {
        self.tmdb_id.split_once('/').and_then(|(_, number)| positive(number))
    }

    fn ids(&self) -> Ids {
        let imdb = Some(self.imdb_id.clone()).filter(|id| open::imdb(id));
        Ids { tmdb: self.number(), imdb, ..Ids::default() }
    }

    fn title(&self, large: bool) -> Option<Title> {
        self.title_of(TitleId::of(self.kind()?, &self.ids())?, large)
    }

    fn title_of(&self, id: TitleId, large: bool) -> Option<Title> {
        let size = |all: &BTreeMap<String, String>, wide: &str| all.get(wide).and_then(|url| picture(url));
        Some(Title {
            id,
            name: Some(self.title.trim().to_string()).filter(|name| !name.is_empty())?,
            year: self.release_year.or(self.first_air_year),
            about: self.overview.trim().to_string(),
            poster: size(&self.image_set.vertical_poster, if large { "w480" } else { "w360" }), // (not shown)
            logo: None,
            backdrop: size(&self.image_set.horizontal_backdrop, "w1080"), // (not shown)
            score: Some(self.rating)
                .filter(|of_100| (1..=100).contains(of_100))
                .map(|of_100| Score { of_100, from: Rater::MovieOfTheNight }),
            min_age: None,
            ids: self.ids(),
        })
    }

    /// Who has it in this country, each service once, and each channel inside one.
    fn offers(&self, country: &str) -> Vec<Offer> {
        let mut offers: Vec<Offer> = Vec::new();
        let ways = self.streaming_options.get(country).into_iter().flatten();
        // (One that is not as expected does not lose the others.)
        for way in ways.filter_map(|way| Way::deserialize(way).ok()) {
            let Some(how) = WAYS.iter().find(|(word, _)| *word == way.how).map(|(_, how)| *how) else { continue };
            let (Some(service), url) = (own_id(&way.service.id), page(&way.link)) else { continue };
            let channel = way.addon.map(|addon| addon.name.trim().to_string()).filter(|name| !name.is_empty());
            // (An old answer has what was there for a time as well.)
            if way.expires_on.is_some_and(|unix| unix > 0 && unix < now()) {
                continue;
            }
            let price = way.price.filter(|price| !price.amount.is_empty() && !price.currency.is_empty());
            let deal = Deal {
                how,
                price: price.map(|price| (price.amount, price.currency)),
                until: way.expires_on.filter(|unix| *unix > 0),
            };
            let at = offers.iter().position(|offer| offer.service == service && offer.channel == channel);
            let offer = match at {
                Some(at) => &mut offers[at],
                None => {
                    let known = KNOWN.iter().find(|known| known.id == service).map(|known| known.name);
                    let name = known.unwrap_or(way.service.name.trim()).to_string();
                    let logo = way.service.image_set.logo();
                    offers.push(Offer { service, name, channel, logo, deals: Vec::new(), url: None });
                    offers.last_mut().expect("just put in") // (not shown)
                }
            };
            offer.url = offer.url.take().or(url);
            // (Of two at different prices, as in two qualities, the cheaper is named.)
            match offer.deals.iter_mut().find(|known| known.how == how) {
                Some(known) if cheaper(&deal, known) => *known = deal,
                Some(_) => {}
                None => offer.deals.push(deal),
            }
        }
        offers.iter_mut().for_each(|offer| offer.deals.sort_by_key(|deal| deal.how));
        // Those the person may pay nothing more for first; its own order is kept otherwise.
        offers.sort_by_key(|offer| offer.deals.first().map(|deal| deal.how));
        offers
    }
}

fn cheaper(one: &Deal, other: &Deal) -> bool {
    let amount = |deal: &Deal| deal.price.as_ref().and_then(|(amount, _)| amount.parse::<f64>().ok());
    match (amount(one), amount(other)) {
        (Some(one), Some(other)) => one < other,
        (one, other) => one.is_some() && other.is_none(),
    }
}

/// Names in the person's language and who each is for, which it does not say: Wikidata's.
/// And what Family mode leaves of them.
fn made_known(http: &dyn Http, ask: &Ask, mut titles: Vec<Title>) -> Result<(Vec<Title>, u32)> {
    let family = ask.policy.family_mode;
    if titles.is_empty() || (!family && language(ask).is_some()) {
        return Ok((titles, 0));
    }
    let all = titles.len();
    let known = match open::by_number(http, ask, &titles) {
        Ok(known) => known,
        // (In Family mode that nobody answered is not "nobody rated it".)
        Err(e) if family => return Err(e),
        Err(_) => return Ok((titles, 0)),
    };
    titles.retain_mut(|title| {
        // (Of two items with its number, the one for the older counts, and either's "no".)
        let these = || known.iter().filter(|(there, _)| there.is(title));
        let (age, shown) = (these().filter_map(|(there, _)| there.min_age).max(), these().all(|(_, shown)| *shown));
        let Some((there, _)) = these().next() else {
            return !ask.leaves_out(None);
        };
        title.min_age = age;
        title.ids.wikidata = there.ids.wikidata.clone();
        title.ids.tvmaze = there.ids.tvmaze;
        title.ids.tvdb = there.ids.tvdb;
        if language(ask).is_none() {
            title.name = there.name.clone();
            if !there.about.is_empty() {
                title.about = there.about.clone();
            }
        }
        shown
    });
    let left_out = (all - titles.len()) as u32;
    Ok((titles, left_out))
}

/// What a service has in the person's country.
pub fn on(http: &dyn Http, ask: &Ask, there: &There, wanted: Wanted) -> Result<Page> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Listed {
        shows: Vec<Value>,
        #[serde(default)]
        has_more: bool,
        #[serde(default)]
        next_cursor: Option<String>,
    }
    let Wanted { kind, sort, paid, page, .. } = wanted;
    let nothing = Page { page, here: true, guide: Guide::Streaming, ..Page::default() };
    let catalogs: Vec<String> =
        there.how.iter().filter(|how| how.paid() == paid).map(|how| format!("{}.{}", there.id, word(*how))).collect();
    if catalogs.is_empty() {
        return Ok(nothing);
    }
    let first = format!(
        "{API}/shows/search/filters?country={}&catalogs={}&show_type={}&series_granularity=show&output_language={}\
         &order_by={}&order_direction=desc",
        country(ask),
        catalogs.join("%2C"),
        if kind == Kind::Movie { "movie" } else { "series" }, // (not shown)
        in_language(ask),
        match sort {
            Sort::Popular => "popularity_1month", // (not shown)
            Sort::Newest => "release_date",       // (not shown)
        }
    );
    // Each page says where the next begins. (Those before this one were just looked at, and
    // are kept.)
    let (mut listed, mut old): (Listed, _) = ask_for(http, ask, &first, LISTS)?;
    for _ in 1..page {
        let next = listed.next_cursor.filter(|next| listed.has_more && !next.is_empty());
        let Some(next) = next else { return Ok(nothing) };
        (listed, old) = ask_for(http, ask, &format!("{first}&cursor={}", url_encode(&next)), LISTS)?;
    }
    let more = listed.has_more && listed.next_cursor.is_some_and(|next| !next.is_empty());
    let shows = listed.shows.iter().filter_map(|show| Show::deserialize(show).ok());
    let titles = shows.filter_map(|show| show.title(false)).filter(|title| title.id.kind == kind).collect();
    let (titles, left_out) = made_known(http, ask, titles)?;
    Ok(Page { titles, more, left_out, note: old.then(of_before), ..nothing })
}

/// Movies and shows by name, on a service or not.
pub fn find(http: &dyn Http, ask: &Ask, words: &str) -> Result<Page> {
    let url = format!(
        "{API}/shows/search/title?country={}&title={}&series_granularity=show&output_language={}",
        country(ask),
        url_encode(words),
        in_language(ask)
    );
    // (Who has them is not said of what is found, so an old answer does no harm.)
    let (found, _): (Vec<Value>, _) = ask_for(http, ask, &url, LISTS)?;
    let shows = found.iter().filter_map(|show| Show::deserialize(show).ok());
    let (titles, left_out) = made_known(http, ask, shows.filter_map(|show| show.title(false)).collect())?;
    Ok(Page { titles, page: 1, left_out, ..Page::default() })
}

/// A title by its ids, and whether that is an old answer. `None` where it is not known
/// there. Its number first, which is what it was opened by: a slip among the ids Wikidata
/// has for a title would show another one's services. Where that number is not known there,
/// by the id at IMDb, unless what is found has another number.
pub(super) fn show(http: &dyn Http, ask: &Ask, kind: Kind, ids: &Ids) -> Result<Option<(Show, bool)>> {
    let numbered = ids.tmdb.map(|number| match kind {
        Kind::Movie => format!("movie/{number}"), // (not shown)
        Kind::Show => format!("tv/{number}"),     // (not shown)
    });
    let at_imdb = ids.imdb.clone().filter(|id| open::imdb(id));
    let ways = [(numbered, false), (at_imdb, true)];
    for (id, by_imdb) in ways.into_iter().filter_map(|(id, by_imdb)| Some((id?, by_imdb))) {
        let url = format!(
            "{API}/shows/{id}?country={}&series_granularity=show&output_language={}",
            country(ask),
            in_language(ask)
        );
        let (Some(show), old) = ask_for::<Option<Show>>(http, ask, &url, LISTS)? else { continue };
        let another = by_imdb && ids.tmdb.zip(show.number()).is_some_and(|(one, other)| one != other);
        if show.kind() == Some(kind) && !another {
            return Ok(Some((show, old)));
        }
    }
    Ok(None)
}

/// What it adds to what is known of a title without it: who has it in the person's country,
/// how, and at what address; a poster; and what else the page has no word for.
pub(super) fn add(ask: &Ask, page: Option<Details>, (show, old): (Show, bool)) -> Option<Details> {
    // (One found by its id at IMDb need not have a number there.)
    let title = match &page {
        Some(page) => show.title_of(page.title.id, true)?,
        None => show.title(true)?,
    };
    let known = page.is_some();
    let mut page = page.unwrap_or_else(|| open::bare(title.clone()));
    let mine = &mut page.title;
    mine.poster = title.poster.or(mine.poster.take());
    mine.backdrop = title.backdrop.or(mine.backdrop.take());
    mine.score = title.score.or(mine.score);
    mine.year = mine.year.or(title.year);
    // (Of one that is known by its item, the number is another title's too.)
    mine.ids.tmdb = mine.ids.tmdb.or(title.ids.tmdb.filter(|_| mine.id.place != Place::Wikidata));
    mine.ids.imdb = mine.ids.imdb.take().or(title.ids.imdb);
    // (An article's opening, in the person's language, is better than a line in English.)
    let article = page.from.iter().any(|(name, _)| name == "Wikipedia" || name == "TVmaze");
    if !title.about.is_empty()
        && (!article || mine.about.is_empty())
        && (mine.about.is_empty() || language(ask).is_some())
    {
        mine.about = title.about;
    }
    let fill = |mine: &mut Vec<String>, theirs: Vec<String>| {
        if mine.is_empty() {
            *mine = theirs.into_iter().filter(|name| !name.trim().is_empty()).take(10).collect();
        }
    };
    fill(&mut page.by, if show.show_type == "movie" { show.directors.clone() } else { show.creators.clone() }); // (not shown)
    fill(&mut page.cast, show.cast.clone());
    fill(&mut page.genres, show.genres.iter().map(|genre| genre.name.clone()).collect());
    let some = |number: Option<u32>| number.filter(|number| *number > 0);
    page.minutes = page.minutes.or(some(show.runtime));
    page.seasons = page.seasons.or(some(show.season_count));
    page.episodes = page.episodes.or(some(show.episode_count));
    if !known {
        let original = show.original_title.trim();
        page.original = Some(original.to_string()).filter(|name| !name.is_empty() && *name != page.title.name);
    }
    let mut offers = show.offers(&country(ask));
    // What it has no word for at all stays as it was known: a film that is free, and what
    // was made for YouTube, of which nobody says that it is there now (no deals).
    let unheard = |offer: &Offer| KNOWN.iter().any(|known| known.id == offer.service && known.there.is_empty());
    offers.extend(std::mem::take(&mut page.offers).into_iter().filter(unheard));
    // Those the person may pay nothing more for first, also of these.
    offers.sort_by_key(|offer| offer.deals.first().map_or((true, None), |deal| (false, Some(deal.how))));
    page.offers = offers;
    page.here = true;
    page.offers_page = None;
    page.note = old.then(of_before);
    page.from.push(("Movie of the Night".into(), "https://www.movieofthenight.com/about/api".into()));
    Some(page)
}
