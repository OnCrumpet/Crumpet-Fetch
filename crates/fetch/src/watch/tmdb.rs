//! The Movie Database, with the person's own key: what each streaming service has in their
//! country today (which is JustWatch's knowledge, passed on by The Movie Database), and
//! everything about a title.
//!
//! * the country's services: `/3/watch/providers/{movie|tv}?watch_region=DE`
//! * what one has: `/3/discover/{movie|tv}?watch_region=DE&with_watch_providers=8&…`
//! * by name: `/3/search/multi`
//! * a title: `/3/{movie|tv}/{id}?append_to_response=watch/providers,external_ids,…`
//! * who it is for: `/3/movie/{id}/release_dates`, `/3/tv/{id}/content_ratings`
//!
//! A key is free for anything that is not a business, and each person makes their own (an
//! account at themoviedb.org, then Settings, API). Both of the two kinds it shows there
//! are taken: the long "API Read Access Token", which goes in a header, and the short
//! "API Key", which only goes in the address. Answers are kept under the address without
//! the key, and an error is told without it.
//!
//! Its terms ask that the words in [`super::credits`] are shown, that JustWatch is named
//! wherever its data is, and that nothing is kept for longer than six months.
//!
//! [Written from its published description and from how Seerr and Jellyfin read it. Not
//! run against the real service: no key was at hand. Without one it answers 401 with a
//! line of JSON, which was seen on 2026-12-29.]

use super::services::{entry, Service};
use super::{
    boards, links, positive, Ask, Details, How, Ids, Kind, Offer, Page, Paid, Place, Score, Sort, Title, TitleId,
    Wanted, HOUR,
};
use crate::error::{Error, Result};
use crate::http::{url_encode, CachedHttp, Http};
use crate::told::Told;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::time::Duration;

const API: &str = "https://api.themoviedb.org/3";
const PICTURES: &str = "https://image.tmdb.org/t/p";
/// It answers with no more pages of one list than these.
const MOST_PAGES: u32 = 500;
/// A score from fewer people than these says little.
const ENOUGH_VOTES: u32 = 10;

/// The connection with the key: what is behind the cache, so that no address with a key in
/// it is ever written down.
struct WithKey<'a> {
    http: &'a dyn Http,
    key: &'a str,
}

impl Http for WithKey<'_> {
    fn get(&self, url: &str) -> Result<String> {
        // (The long one is a signed token in three parts, the short one 32 letters.)
        let answer = if self.key.contains('.') {
            self.http.get_signed(url, &format!("Bearer {}", self.key)) // (not shown)
        } else {
            let and = if url.contains('?') { '&' } else { '?' };
            self.http.get_private(&format!("{url}{and}api_key={}", self.key))
        };
        answer.map_err(|e| without_key(e, url))
    }

    fn download(&self, url: &str, _: &std::path::Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::Unsupported(format!("cannot download {url}"))) // (not shown)
    }
}

/// The error with the address as it was before the key went in.
fn without_key(e: Error, url: &str) -> Error {
    match e {
        Error::Status { code: 401 | 403, .. } => Told::new("The Movie Database didn't accept your key.")
            .detail("Copy it again from themoviedb.org, under Settings and then API.")
            .into(),
        Error::Status { code, .. } => Error::Status { code, url: url.to_string() },
        Error::RateLimited { .. } => Error::Status { code: 429, url: url.to_string() },
        Error::NotFound(_) => Error::NotFound(format!("Nothing was found at {url}")),
        // (Whatever else it says may have the address in it.)
        _ => Error::Network("The Movie Database could not be reached. Try again later.".into()),
    }
}

/// Is this written as one of the two kinds of key?
pub fn looks_like_a_key(key: &str) -> bool {
    let key = key.trim();
    let short = key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit());
    let long = key.len() < 2000
        && key.split('.').count() == 3
        && key.split('.').all(|part| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        });
    short || long
}

/// Ask The Movie Database whether it takes this key, before it is kept.
pub fn check(http: &dyn Http, key: &str) -> Result<()> {
    let key = key.trim();
    if !looks_like_a_key(key) {
        return Err(Told::new("This is not a key of The Movie Database.")
            .detail("It is the \"API Key\" or the longer \"API Read Access Token\" on themoviedb.org, under Settings and then API.")
            .into());
    }
    WithKey { http, key }.get(&format!("{API}/authentication")).map(|_| ())
}

fn ask_for<T: DeserializeOwned>(http: &dyn Http, ask: &Ask, url: &str, long: Duration) -> Result<T> {
    let key = ask.key.trim();
    if !looks_like_a_key(key) {
        return Err(without_key(Error::Status { code: 401, url: String::new() }, url));
    }
    let kept = CachedHttp::new(WithKey { http, key }, ask.cache.clone(), long);
    Ok(serde_json::from_str(&kept.get(url)?)?)
}

/// The language as it is asked for there.
fn language(ask: &Ask) -> String {
    let said = ask.language.replace('_', "-");
    match said.as_str() {
        "" => "en-US".into(),
        "zh" | "zh-Hans" => "zh-CN".into(), // (not shown)
        "zh-Hant" => "zh-TW".into(),        // (not shown)
        _ if said.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') => said,
        _ => "en-US".into(),
    }
}

fn country(ask: &Ask) -> String {
    crate::region::country(&ask.country).unwrap_or_else(|| "US".into())
}

fn word(kind: Kind) -> &'static str {
    match kind {
        Kind::Movie => "movie", // (not shown)
        Kind::Show => "tv",     // (not shown)
    }
}

fn picture(path: &Option<String>, size: &str) -> Option<String> {
    let path = path.as_deref()?;
    let plain = path.strip_prefix('/')?;
    let fits = !plain.is_empty() && plain.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    fits.then(|| format!("{PICTURES}/{size}{path}"))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Provider {
    provider_id: u32,
    provider_name: String,
    logo_path: Option<String>,
    display_priority: Option<u32>,
    display_priorities: BTreeMap<String, u32>,
}

#[derive(Deserialize)]
struct List<T> {
    #[serde(default = "Vec::new")]
    results: Vec<T>,
}

/// The services of the person's country.
pub fn services(http: &dyn Http, ask: &Ask) -> Result<Vec<Service>> {
    let (country, language) = (country(ask), language(ask));
    let mut found: Vec<Service> = Vec::new();
    for kind in Kind::BOTH {
        let url = format!("{API}/watch/providers/{}?watch_region={country}&language={language}", word(kind));
        let list: List<Provider> = ask_for(http, ask, &url, 24 * HOUR)?;
        for provider in list.results {
            let entry = entry(provider.provider_id, &provider.provider_name);
            // (A channel inside another service is no service of its own: it is named with a
            // title that is on it.)
            if entry.channel || entry.name.is_empty() {
                continue;
            }
            let order = provider.display_priorities.get(&country).copied();
            let order = order.or(provider.display_priority).unwrap_or(u32::MAX);
            let at = found.iter().position(|service| service.id == entry.id).unwrap_or_else(|| {
                let (id, name) = (entry.id, entry.name);
                found.push(Service { id, name, logo: None, numbers: vec![], movies: false, shows: false, order });
                found.len() - 1
            });
            let service = &mut found[at];
            // (The picture of the one listed first, not of its cheapest plan.)
            if service.logo.is_none() || order < service.order {
                service.logo = picture(&provider.logo_path, "w154").or(service.logo.take());
                // (not shown)
            }
            service.order = service.order.min(order);
            if !service.numbers.contains(&provider.provider_id) {
                service.numbers.push(provider.provider_id);
            }
            match kind {
                Kind::Movie => service.movies = true,
                Kind::Show => service.shows = true,
            }
        }
    }
    found.sort_by_key(|service| service.order);
    Ok(found)
}

/// A title in any of its lists.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Item {
    id: u64,
    /// Only where a list has several kinds.
    media_type: Option<String>,
    /// A movie's names, and a show's.
    title: Option<String>,
    name: Option<String>,
    release_date: Option<String>,
    first_air_date: Option<String>,
    overview: Option<String>,
    poster_path: Option<String>,
    backdrop_path: Option<String>,
    vote_average: Option<f32>,
    vote_count: Option<u32>,
    adult: bool,
}

impl Item {
    fn title(self, kind: Kind) -> Option<Title> {
        let day = self.release_date.filter(|day| !day.is_empty()).or(self.first_air_date);
        let ids = Ids { tmdb: Some(self.id).filter(|id| *id > 0), ..Ids::default() };
        let enough = self.vote_count.unwrap_or(0) >= ENOUGH_VOTES;
        let score = self.vote_average.filter(|of_ten| enough && (0.1..=10.0).contains(of_ten));
        Some(Title {
            id: TitleId::of(kind, &ids)?,
            name: self.title.or(self.name).filter(|name| !name.trim().is_empty())?,
            year: day.as_deref().and_then(super::open::year),
            about: self.overview.unwrap_or_default().trim().to_string(),
            poster: picture(&self.poster_path, "w342"),
            logo: None,
            backdrop: picture(&self.backdrop_path, "w1280"), // (not shown)
            score: score.map(|of_ten| Score { of_100: (of_ten * 10.0).round() as u8, from: Place::Tmdb }),
            min_age: None,
            ids,
        })
    }
}

#[derive(Deserialize)]
struct Listed {
    #[serde(default = "Vec::new")]
    results: Vec<serde_json::Value>,
    #[serde(default)]
    total_pages: u32,
    #[serde(default)]
    total_results: u32,
}

impl Listed {
    /// Its movies and shows: `kind` where the list has one kind. One entry that is not as
    /// expected does not lose the others, and nothing marked for adults is taken.
    fn titles(self, kind: Option<Kind>) -> Vec<Title> {
        let item = |value| serde_json::from_value::<Item>(value).ok();
        let title = |item: Item| {
            let kind = match (kind, item.media_type.as_deref()) {
                (Some(kind), _) => kind,
                (None, Some("movie")) => Kind::Movie, // (not shown)
                (None, Some("tv")) => Kind::Show,     // (not shown)
                _ => return None,
            };
            if item.adult {
                None
            } else {
                item.title(kind)
            }
        };
        self.results.into_iter().filter_map(item).filter_map(title).collect()
    }
}

/// What Family mode leaves of these. A list does not say who a title is for, so each one's
/// own ratings are asked for, and kept.
fn for_the_family(http: &dyn Http, ask: &Ask, titles: Vec<Title>) -> Result<(Vec<Title>, u32)> {
    if !ask.policy.family_mode {
        return Ok((titles, 0));
    }
    let (all, mut kept) = (titles.len(), Vec::new());
    for mut title in titles {
        let (kind, number) = (title.id.kind, title.id.number);
        let what = if kind == Kind::Movie { "release_dates" } else { "content_ratings" }; // (not shown)
        let answer: Result<List<Rated>> =
            ask_for(http, ask, &format!("{API}/{}/{number}/{what}", word(kind)), 30 * 24 * HOUR);
        title.min_age = match answer {
            Ok(ratings) => rating(&ratings.results, &country(ask)).map(|(_, age)| age),
            Err(Error::NotFound(_) | Error::Status { code: 404, .. }) => None,
            Err(e) => return Err(e),
        };
        if !ask.leaves_out(title.min_age) {
            kept.push(title);
        }
    }
    let left_out = (all - kept.len()) as u32;
    Ok((kept, left_out))
}

/// What a service has in the person's country.
pub fn on(http: &dyn Http, ask: &Ask, service: &Service, wanted: Wanted) -> Result<Page> {
    let Wanted { kind, sort, paid, page } = wanted;
    // (One remembered from before there was a key has no numbers.)
    let numbers = match service.numbers.is_empty() {
        true => services(http, ask)?.into_iter().find(|here| here.id == service.id).map(|here| here.numbers),
        false => Some(service.numbers.clone()),
    };
    let numbers = numbers.unwrap_or_default().iter().map(u32::to_string).collect::<Vec<_>>().join("%7C");
    if numbers.is_empty() || page > MOST_PAGES {
        return Ok(Page { page, here: true, ..Page::default() });
    }
    let today = crate::model::date_from_unix(crate::library::now_unix() as i64);
    let sort = match (sort, kind) {
        (Sort::Popular, _) => "popularity.desc".to_string(),
        (Sort::Newest, Kind::Movie) => format!("primary_release_date.desc&primary_release_date.lte={today}"),
        (Sort::Newest, Kind::Show) => format!("first_air_date.desc&first_air_date.lte={today}"),
    };
    let ways = match paid {
        Paid::Included => "flatrate%7Cfree%7Cads", // (not shown)
        Paid::RentOrBuy => "rent%7Cbuy",           // (not shown)
    };
    let url = format!(
        "{API}/discover/{}?watch_region={}&with_watch_providers={numbers}&with_watch_monetization_types={ways}\
         &language={}&include_adult=false&sort_by={sort}&page={page}",
        word(kind),
        country(ask),
        language(ask)
    );
    let found: Listed = ask_for(http, ask, &url, 6 * HOUR)?;
    let (total, more) = (found.total_results, page < found.total_pages.min(MOST_PAGES));
    let (titles, left_out) = for_the_family(http, ask, found.titles(Some(kind)))?;
    Ok(Page { titles, page, more, total: Some(total), left_out, here: true })
}

/// Movies and shows by name, on a service or not.
pub fn find(http: &dyn Http, ask: &Ask, words: &str) -> Result<Page> {
    let url =
        format!("{API}/search/multi?query={}&include_adult=false&language={}&page=1", url_encode(words), language(ask));
    let found: Listed = ask_for(http, ask, &url, 24 * HOUR)?;
    let (titles, left_out) = for_the_family(http, ask, found.titles(None))?;
    Ok(Page { titles, page: 1, more: false, total: None, left_out, here: false })
}

/// A country's ratings: a movie's by each way it came out there, a show's as one.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Rated {
    iso_3166_1: String,
    rating: String,
    release_dates: Vec<Release>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Release {
    certification: String,
}

/// What the board of the person's country says, else America's, else the strictest of
/// what there is. Of several from one board, the strictest.
fn rating(all: &[Rated], country: &str) -> Option<(String, u8)> {
    let strictest = |of: &Rated| {
        let said = of.release_dates.iter().map(|release| &release.certification).chain([&of.rating]);
        said.filter_map(|said| Some((said.trim().to_string(), boards::age(said)?))).max_by_key(|(_, age)| *age)
    };
    let of = |code: &str| all.iter().filter(|rated| rated.iso_3166_1 == code).find_map(strictest);
    of(country).or_else(|| of("US")).or_else(|| all.iter().filter_map(strictest).max_by_key(|(_, age)| *age))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Named {
    name: String,
    job: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Credits {
    cast: Vec<Named>,
    crew: Vec<Named>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct OtherIds {
    imdb_id: Option<String>,
    tvdb_id: Option<u64>,
    wikidata_id: Option<String>,
}

/// Who has a title in one country.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Sellers {
    link: Option<String>,
    flatrate: Vec<Provider>,
    free: Vec<Provider>,
    ads: Vec<Provider>,
    rent: Vec<Provider>,
    buy: Vec<Provider>,
}

#[derive(Deserialize)]
struct Whole {
    #[serde(flatten)]
    item: Item,
    #[serde(default)]
    original_title: Option<String>,
    #[serde(default)]
    original_name: Option<String>,
    #[serde(default = "Vec::new")]
    genres: Vec<Named>,
    #[serde(default)]
    runtime: Option<u32>,
    #[serde(default = "Vec::new")]
    episode_run_time: Vec<u32>,
    #[serde(default)]
    number_of_seasons: Option<u32>,
    #[serde(default)]
    number_of_episodes: Option<u32>,
    #[serde(default = "Vec::new")]
    created_by: Vec<Named>,
    #[serde(default)]
    credits: Credits,
    #[serde(default)]
    external_ids: OtherIds,
    #[serde(default)]
    release_dates: Option<List<Rated>>,
    #[serde(default)]
    content_ratings: Option<List<Rated>>,
    #[serde(default, rename = "watch/providers")]
    providers: Option<ByCountry>,
    #[serde(default)]
    recommendations: Option<Listed>,
}

#[derive(Deserialize)]
struct ByCountry {
    #[serde(default)]
    results: BTreeMap<String, Sellers>,
}

/// The services that have it, those the person pays nothing more for first.
fn offers(sellers: Sellers) -> Vec<Offer> {
    let Sellers { flatrate, free, ads, rent, buy, .. } = sellers;
    let ways =
        [(How::Subscription, flatrate), (How::Free, free), (How::WithAds, ads), (How::Rent, rent), (How::Buy, buy)];
    let mut offers: Vec<Offer> = Vec::new();
    for (how, mut providers) in ways {
        providers.sort_by_key(|provider| provider.display_priority.unwrap_or(u32::MAX));
        for provider in providers {
            let entry = entry(provider.provider_id, &provider.provider_name);
            if entry.name.is_empty() {
                continue;
            }
            // (By the name too: a channel inside a service is not the service.)
            match offers.iter_mut().find(|offer| offer.service == entry.id && offer.name == entry.name) {
                Some(offer) if offer.how.contains(&how) => {}
                Some(offer) => offer.how.push(how),
                None => offers.push(Offer {
                    service: entry.id,
                    name: entry.name,
                    logo: picture(&provider.logo_path, "w154"), // (not shown)
                    how: vec![how],
                }),
            }
        }
    }
    offers
}

/// A title's page.
pub fn details(http: &dyn Http, ask: &Ask, kind: Kind, number: u64) -> Result<Details> {
    let ratings = if kind == Kind::Movie { "release_dates" } else { "content_ratings" }; // (not shown)
    let url = format!(
        "{API}/{}/{number}?language={}&append_to_response=watch%2Fproviders,external_ids,credits,{ratings},recommendations",
        word(kind),
        language(ask)
    );
    let mut whole: Whole = match ask_for(http, ask, &url, 6 * HOUR) {
        Err(Error::NotFound(_) | Error::Status { code: 404, .. }) => {
            return Err(Error::NotFound("This title could not be found.".into()))
        }
        whole => whole?,
    };
    if whole.item.adult {
        return Err(Error::NotFound("This title could not be found.".into()));
    }
    let country = country(ask);
    let released = whole.item.release_date.clone().filter(|day| !day.is_empty());
    let released = released.or(whole.item.first_air_date.clone()).unwrap_or_default();
    let (poster, backdrop) = (whole.item.poster_path.clone(), whole.item.backdrop_path.clone());
    let Some(mut title) = std::mem::take(&mut whole.item).title(kind) else {
        return Err(Error::NotFound("This title could not be found.".into()));
    };
    title.poster = picture(&poster, "w500"); // (not shown)
    title.backdrop = picture(&backdrop, "w1280"); // (not shown)
    let other = whole.external_ids;
    title.ids.imdb = other.imdb_id.filter(|id| super::open::imdb(id));
    title.ids.tvdb = other.tvdb_id.filter(|id| *id > 0);
    let item = other.wikidata_id.filter(|item| crate::meta::wikidata::is_item(item));
    title.ids.wikidata = item.filter(|item| positive(&item[1..]).is_some());
    let rated = whole.release_dates.or(whole.content_ratings).map(|all| all.results).unwrap_or_default();
    let rated = rating(&rated, &country);
    title.min_age = rated.as_ref().map(|(_, age)| *age);
    let names = |all: Vec<Named>, most: usize| -> Vec<String> {
        all.into_iter().map(|one| one.name).filter(|name| !name.is_empty()).take(most).collect()
    };
    let directors = whole.credits.crew.into_iter().filter(|one| one.job == "Director").collect(); // (not shown)
    let sellers = whole.providers.and_then(|mut all| all.results.remove(&country)).unwrap_or_default();
    let own_page = format!("https://www.themoviedb.org/{}/{number}", word(kind));
    let link = sellers.link.clone().filter(|link| link.starts_with("https://www.themoviedb.org/"));
    // Its own pages at the services are Wikidata's knowledge: without them each is searched.
    let kept = ask.keeping(http, 7 * 24 * HOUR);
    let pages = links::pages(&kept, &title.ids, kind).unwrap_or_default();
    let similar = whole.recommendations.map(|list| list.titles(Some(kind))).unwrap_or_default();
    Ok(Details {
        original: whole.original_title.or(whole.original_name).filter(|name| *name != title.name && !name.is_empty()),
        genres: names(whole.genres, 5),
        minutes: whole.runtime.or(whole.episode_run_time.first().copied()).filter(|minutes| *minutes > 0),
        seasons: whole.number_of_seasons.filter(|count| *count > 0),
        episodes: whole.number_of_episodes.filter(|count| *count > 0),
        released,
        rating: rated.map(|(name, _)| name),
        by: if kind == Kind::Movie { names(directors, 3) } else { names(whole.created_by, 3) },
        cast: names(whole.credits.cast, 10),
        offers: offers(sellers),
        here: true,
        offers_page: Some(link.unwrap_or_else(|| format!("{own_page}/watch?locale={country}"))),
        pages,
        // (Nobody has said who those are for.)
        similar: if ask.policy.family_mode { Vec::new() } else { similar },
        from: vec![("TMDB".into(), own_page)],
        title,
    })
}
