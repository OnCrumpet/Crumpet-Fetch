//! Movies and TV without a key.
//!
//! * **Wikidata** (CC0): which titles have a page at a service, or were made for it, with
//!   their names in the person's language, their dates, ratings and ids.
//!   - lists: `https://query.wikidata.org/sparql?format=json&query=…`
//!   - search: `api.php?action=query&list=search&srsearch=<words> haswbstatement:P4947|P4983`
//!   - one title: `api.php?action=wbgetentities`, as for apps (`meta::wikidata`)
//! * **TVmaze** (CC BY-SA 4.0, for any use that names it with a link): shows, with their
//!   pictures, and what is new on the services today.
//!   - `/search/shows?q=`, `/shows/{id}`, `/lookup/shows?imdb=|thetvdb=`
//!   - `/schedule/web?date=&country=`: a country's own services, or with none named the
//!     ones that are in many
//! * **Wikipedia** (CC BY-SA 4.0): the opening of a title's article.
//! * **Wikimedia Commons**: the posters that are free to use, movies' names as drawn, and
//!   films that are free themselves, whole.
//!
//! Wikidata's editors note that a title has a page at Netflix, not in which country, nor
//! whether it still does. So a list from here is of what is known to be there or to have
//! been, and says so ([`Page::here`] is off).
//!
//! IMDb's lists are not used: their terms are for a person's own use, and not for another
//! database of movies. Wikipedia's own pictures of posters are not either: they are there
//! under a rule for its articles alone.
//!
//! Wikimedia asks to be asked one thing at a time: one list is fetched at once, and kept
//! for a week. TVmaze answers twenty questions in ten seconds.
//!
//! [Tried on 2026-12-29: 200 of Netflix's 26,557 movies with all of this took 5 to 14
//! seconds, a search a second and a half. A list of who distributes what took the
//! service's whole minute and was refused, so that is not asked.]

use super::services::{called, known_by, Exact, Free, Known, Service, KNOWN, WHOLE_FILM};
use super::{
    boards, links, positive, Ask, Deal, Details, How, Ids, Kind, Offer, Page, Place, Rater, Score, Sort, Title,
    TitleId, Wanted, HOUR,
};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::meta::wikidata::{self, is_item, language_code};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Mutex;

const LISTS: &str = "https://query.wikidata.org/sparql";
const MAZE: &str = "https://api.tvmaze.com";

/// How many titles are asked for at once, and how many of them make a page.
const BLOCK: u32 = 200;
const PAGE: u32 = 40;

/// A pornographic film, and an erotic one: the first is left out of everything here, the
/// second is for adults.
const PORNOGRAPHIC: &str = "Q185529"; // (not shown)
const EROTIC: &str = "Q599558"; // (not shown)
/// What TVmaze calls the first of these.
const ADULT: &str = "Adult"; // (not shown)

/// Held while Wikidata makes a list, so that it makes one at a time.
static LISTING: Mutex<()> = Mutex::new(());

fn exact_for(known: &Known, kind: Kind) -> impl Iterator<Item = &'static Exact> {
    known.exact.iter().filter(move |(_, only, _)| only.is_none_or(|only| only == kind))
}

/// The services of `KNOWN` there is a list for: by the ids Wikidata has of theirs, or by
/// the shows made for them.
pub fn services(country: &str) -> Vec<Service> {
    let has = |known: &Known, kind| exact_for(known, kind).next().is_some();
    let in_reach = |known: &&Known| known.countries.is_empty() || known.countries.contains(&country);
    let service = |(order, known): (usize, &Known)| Service {
        id: known.id.to_string(),
        name: known.name.to_string(),
        logo: None,
        there: None,
        movies: has(known, Kind::Movie) || known.free.is_some(),
        shows: has(known, Kind::Show) || known.item.is_some(),
        order: order as u32,
    };
    KNOWN.iter().filter(in_reach).enumerate().map(service).filter(|service| service.movies || service.shows).collect()
}

/// `pt-br`: Portuguese and Chinese are written in two ways, each with labels of its own.
fn written(language: &str) -> String {
    let full = language.to_lowercase().replace('_', "-");
    match full.contains('-') && full.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        true => full,
        false => language_code(language),
    }
}

/// `de,en,mul`: the languages names are taken in, the first there is.
fn languages(ask: &Ask) -> String {
    let mut all = vec![written(&ask.language)];
    all.push(language_code(&ask.language));
    all.push("en".into());
    all.push("mul".into());
    all.dedup();
    all.join(",")
}

/// Which titles, as a list of `?i` with `?n`, how many Wikipedias have an article on each:
/// the nearest there is to how well known it is.
fn which(known: &Known, kind: Kind, sort: Sort, block: u32) -> Option<String> {
    let mut at: Vec<String> =
        exact_for(known, kind).map(|(property, _, _)| format!("{{ ?i wdt:{property} [] }}")).collect();
    // (P449: the network or service it was made for.)
    let made_for = known.item.filter(|_| kind == Kind::Show).map(|item| format!("{{ ?i wdt:P449 wd:{item} }}"));
    at.extend(made_for);
    let free = known.free.filter(|_| kind == Kind::Movie);
    at.extend(free.map(|free| match free {
        Free::Commons => format!("{{ ?i p:P10 ?whole . ?whole pq:P3831 wd:{WHOLE_FILM} }}"), // (not shown)
        Free::These(films, _) => {
            let items: Vec<String> = films.iter().map(|(item, _)| format!("wd:{item}")).collect();
            format!("{{ VALUES ?i {{ {} }} }}", items.join(" "))
        }
    }));
    if at.is_empty() {
        return None;
    }
    let (number, dated) = match kind {
        Kind::Movie => ("P4947", "wdt:P577"),
        Kind::Show => ("P4983", "wdt:P580|wdt:P577"),
    };
    // (A title without a number is most often not a movie at all but a clip, an episode or
    // a talk. Those named here one by one are movies, and not all of them have one.)
    let numbered = match known.free {
        Some(Free::These(..)) => String::new(),
        _ => format!("wdt:{number} []; "),
    };
    let (at, skip) = (at.join(" UNION "), block * BLOCK);
    Some(match sort {
        Sort::Popular => format!(
            "SELECT ?i (MAX(?links) AS ?n) WHERE {{ {at} ?i {numbered}wikibase:sitelinks ?links }} \
             GROUP BY ?i ORDER BY DESC(?n) ?i LIMIT {BLOCK} OFFSET {skip}" // (not shown)
        ),
        Sort::Newest => format!(
            "SELECT ?i (MIN(?d) AS ?n) WHERE {{ {at} ?i {numbered}{dated} ?d }} \
             GROUP BY ?i HAVING(?n <= NOW()) ORDER BY DESC(?n) ?i LIMIT {BLOCK} OFFSET {skip}"
        ),
    })
}

/// What is asked of each title, whichever list it is on. With `film`, the file of the whole
/// film too: a frame of it is the picture of those without a poster, which is most of the
/// free ones. (Asked for everywhere it would double the time a list takes.)
fn list(ask: &Ask, which: &str, film: bool) -> String {
    let (frame, file) = match film {
        true => (
            " (SAMPLE(?fi) AS ?film)",
            format!(" OPTIONAL {{ ?i p:P10 ?all . ?all pq:P3831 wd:{WHOLE_FILM} ; ps:P10 ?fi }}"), // (not shown)
        ),
        false => ("", String::new()),
    };
    // (Each is one property: P4947 and P4983 TMDB's numbers, P345 IMDb's, P4835 TheTVDB's,
    // P8600 TVmaze's, P1657 and P1981 the ratings of America and Germany, P3383 a poster
    // and P154 a logo at Commons. `om` and `os` are another item with the same number: about
    // one show in fifty has one.)
    format!(
        "SELECT ?i ?iLabel ?iDescription ?n (MIN(?d) AS ?day) (SAMPLE(?m) AS ?movie) (SAMPLE(?s) AS ?show) \
         (SAMPLE(?im) AS ?imdb) (SAMPLE(?tv) AS ?tvdb) (SAMPLE(?mz) AS ?maze) \
         (GROUP_CONCAT(DISTINCT ?us; separator=\" \") AS ?american) \
         (GROUP_CONCAT(DISTINCT ?de; separator=\" \") AS ?german) \
         (GROUP_CONCAT(DISTINCT ?ad; separator=\" \") AS ?adult) \
         (SAMPLE(?om) AS ?othermovie) (SAMPLE(?os) AS ?othershow) \
         (SAMPLE(?po) AS ?poster) (SAMPLE(?lo) AS ?logo){frame} WHERE {{ {which} \
         OPTIONAL {{ ?i wdt:P577|wdt:P580 ?d }} \
         OPTIONAL {{ ?i wdt:P4947 ?m OPTIONAL {{ ?om wdt:P4947 ?m FILTER(?om != ?i) }} }} \
         OPTIONAL {{ ?i wdt:P4983 ?s OPTIONAL {{ ?os wdt:P4983 ?s FILTER(?os != ?i) }} }} \
         OPTIONAL {{ ?i wdt:P345 ?im }} OPTIONAL {{ ?i wdt:P4835 ?tv }} OPTIONAL {{ ?i wdt:P8600 ?mz }} \
         OPTIONAL {{ ?i wdt:P1657 ?us }} OPTIONAL {{ ?i wdt:P1981 ?de }} \
         OPTIONAL {{ VALUES ?ad {{ wd:{PORNOGRAPHIC} wd:{EROTIC} }} ?i wdt:P136|wdt:P31 ?ad }} \
         OPTIONAL {{ ?i wdt:P3383 ?po }} OPTIONAL {{ ?i wdt:P154 ?lo }}{file} \
         SERVICE wikibase:label {{ bd:serviceParam wikibase:language \"{}\". }} }} \
         GROUP BY ?i ?iLabel ?iDescription ?n ORDER BY DESC(?n) ?i",
        languages(ask)
    )
}

/// A title of a list, and whether it is to be shown at all.
struct Row {
    title: Title,
    shown: bool,
    /// Another item has its number too.
    shared: bool,
}

fn listed(http: &dyn Http, ask: &Ask, which: &str) -> Result<Vec<Row>> {
    Ok(apart(read_all(http, ask, which, false)?.0))
}

/// Two items with one number: it is neither's, and each is known by its own instead. (By
/// that number neither could be opened, whether or not the other is on the same list.)
fn apart(mut rows: Vec<Row>) -> Vec<Row> {
    for title in rows.iter_mut().filter(|row| row.shared).map(|row| &mut row.title) {
        title.ids.tmdb = None;
        title.id = TitleId::of(title.id.kind, &title.ids).unwrap_or(title.id);
    }
    rows
}

/// The titles of a list, and how many it had with those that could not be read.
fn read_all(http: &dyn Http, ask: &Ask, which: &str, film: bool) -> Result<(Vec<Row>, usize)> {
    let kept = ask.keeping(http, 7 * 24 * HOUR);
    let url = format!("{LISTS}?format=json&query={}", url_encode(&list(ask, which, film)));
    // (What is kept already is not waited for.)
    let _turn = (!kept.fresh(&url)).then(|| LISTING.lock().unwrap_or_else(|e| e.into_inner()));
    let answer: Value = serde_json::from_str(&kept.get(&url)?)?;
    let rows = answer.pointer("/results/bindings").and_then(Value::as_array);
    let rows = rows.ok_or_else(|| Error::Parse("Wikidata's list was not one".into()))?; // (not shown)
    Ok((rows.iter().filter_map(|row| read(row, ask)).collect(), rows.len()))
}

fn read(row: &Value, ask: &Ask) -> Option<Row> {
    let text = |name: &str| {
        let said = row.pointer(&format!("/{name}/value"))?.as_str()?.trim();
        (!said.is_empty()).then(|| said.to_string())
    };
    let number = |name: &str| positive(&text(name)?);
    let item = |address: &str| address.rsplit('/').next().unwrap_or_default().to_string();
    let items = |name: &str| text(name).map(|all| all.split(' ').map(item).collect::<Vec<_>>()).unwrap_or_default();
    let wikidata = text("i").map(|at| item(&at)).filter(|item| is_item(item))?;
    // An item without a name in any of these languages is called by its number.
    let name = text("iLabel").filter(|name| *name != wikidata)?;
    let (movie, show) = (number("movie"), number("show"));
    let maze = number("maze");
    // (Some are both, a series in few parts most often.)
    let kind = if show.is_some() && (movie.is_none() || maze.is_some()) { Kind::Show } else { Kind::Movie };
    let ids = Ids {
        tmdb: if kind == Kind::Show { show } else { movie },
        imdb: text("imdb").filter(|id| imdb(id)),
        tvdb: number("tvdb"),
        tvmaze: maze,
        wikidata: Some(wikidata),
    };
    let adult = items("adult");
    let rated = boards::of_items(&items("american"), &items("german"), &ask.country).map(|(_, age)| age);
    let min_age = if adult.iter().any(|genre| genre == EROTIC) { Some(18) } else { rated };
    let title = Title {
        id: TitleId::of(kind, &ids)?,
        name,
        year: text("day").and_then(|day| year(&day)),
        about: text("iDescription").unwrap_or_default(),
        poster: text("poster").and_then(|at| picture_at_commons(&at, 330)),
        logo: text("logo").and_then(|at| picture_at_commons(&at, 500)),
        backdrop: text("film").and_then(|at| picture_at_commons(&at, 500)),
        score: None,
        min_age,
        ids,
    };
    let shown = !adult.iter().any(|genre| genre == PORNOGRAPHIC) && !ask.leaves_out(min_age);
    let shared = text(if kind == Kind::Show { "othershow" } else { "othermovie" }).is_some();
    Some(Row { title, shown, shared })
}

pub(super) fn imdb(id: &str) -> bool {
    id.strip_prefix("tt").is_some_and(|number| positive(number).is_some())
}

pub(super) fn year(day: &str) -> Option<u16> {
    day.get(..4)?.parse().ok().filter(|year| (1870..2200).contains(year))
}

/// A picture at Commons so many pixels wide, over https. (Commons makes the widths it
/// lists itself, 330 and 500 among them, draws an SVG as a PNG, and of a film it gives a
/// frame.)
fn picture_at_commons(at: &str, wide: u32) -> Option<String> {
    let name = at.split_once("//commons.wikimedia.org/wiki/Special:FilePath/")?.1;
    let plain = !name.is_empty() && !name.contains(['/', '?', '#']);
    plain.then(|| format!("https://commons.wikimedia.org/wiki/Special:FilePath/{name}?width={wide}"))
}

/// A file's own page there: who made it, and under what licence it is.
pub(super) fn page_at_commons(file: &str) -> String {
    format!("https://commons.wikimedia.org/wiki/File:{}", url_encode(&file.replace(' ', "_")))
}

/// One page of what is known to be, or to have been, on a service.
pub fn on(http: &dyn Http, ask: &Ask, service: &Service, wanted: Wanted) -> Result<Page> {
    let Wanted { kind, sort, page, .. } = wanted;
    let each = BLOCK / PAGE;
    let (block, within) = ((page - 1) / each, (page - 1) % each);
    let free = known_by(&service.id).and_then(|known| known.free);
    // (What is free for everyone is there in every country.)
    let nothing = Page { page, here: free.is_some(), ..Page::default() };
    let Some(which) = known_by(&service.id).and_then(|known| which(known, kind, sort, block)) else {
        return Ok(nothing);
    };
    let (rows, all) = read_all(http, ask, &format!("{{ {which} }}"), free.is_some())?;
    let rows = apart(rows);
    let (full, start) = (all >= BLOCK as usize, (within * PAGE) as usize);
    let more = rows.len() > start + PAGE as usize || full;
    let rows: Vec<Row> = rows.into_iter().skip(start).take(PAGE as usize).collect();
    let left_out = rows.iter().filter(|row| !row.shown).count() as u32;
    // (Of a list of shows, the one or two that are movies too are shows.)
    let titles = rows.into_iter().filter(|row| row.shown && row.title.id.kind == kind).map(|row| row.title).collect();
    Ok(Page { titles, more, left_out, ..nothing })
}

/// Movies and shows by name: Wikidata's, and TVmaze's shows, which come with a picture.
pub fn find(http: &dyn Http, ask: &Ask, words: &str) -> Result<Page> {
    let (known, shows) = (find_known(http, ask, words), find_shows(http, ask, words));
    let (known, shows, failed) = match (known, shows) {
        // (Who the shows are for is Wikidata's to say, so in Family mode nothing is known then.)
        (Err(e), shows) if shows.is_err() || ask.policy.family_mode => return Err(e),
        // (Nor would TVmaze add a title then: pictures alone.)
        (Ok(known), Err(_)) if ask.policy.family_mode => (known, Vec::new(), None),
        (known, shows) => {
            let mut failed = None;
            let known = known.unwrap_or_else(|e| {
                failed = Some(e);
                Vec::new()
            });
            let shows = shows.unwrap_or_else(|e| {
                failed = Some(e);
                Vec::new()
            });
            (known, shows, failed)
        }
    };
    let mut left_out = known.iter().filter(|row| !row.shown).count() as u32;
    // What Wikidata knows is left out stays so when TVmaze, which rates nothing, has it too.
    let mut all = known;
    for show in shows {
        match all.iter_mut().find(|row| row.title.is(&show)) {
            Some(row) => {
                let title = &mut row.title;
                title.poster = title.poster.take().or(show.poster);
                title.score = title.score.or(show.score);
                title.ids.tvmaze = title.ids.tvmaze.or(show.ids.tvmaze);
            }
            None => {
                let shown = !ask.leaves_out(show.min_age);
                left_out += u32::from(!shown);
                all.push(Row { title: show, shown, shared: false });
            }
        }
    }
    let mut titles: Vec<Title> = all.into_iter().filter(|row| row.shown).map(|row| row.title).collect();
    let note = match failed {
        // (Nothing was found where it could be looked: that is not that there is nothing.)
        Some(e) if titles.is_empty() => return Err(e),
        failed => failed.map(|e| e.told("")),
    };
    // The ones called exactly that first; the order is kept otherwise.
    let said = crate::meta::plain_name(words);
    titles.sort_by_key(|title| crate::meta::plain_name(&title.name) != said);
    Ok(Page { titles, page: 1, left_out, note, ..Page::default() })
}

fn find_known(http: &dyn Http, ask: &Ask, words: &str) -> Result<Vec<Row>> {
    // (Its search has a language of its own, all in ASCII's signs: only the words are taken from
    // what was typed. A mark that is set on a letter by itself is part of a word.)
    let of_a_word = |c: char| c.is_alphanumeric() || c == '\'' || (!c.is_ascii() && !c.is_control());
    let words: String = words.chars().map(|c| if of_a_word(c) { c } else { ' ' }).collect();
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let query = format!("{words} haswbstatement:P4947|P4983 -haswbstatement:P136={PORNOGRAPHIC}|P31={PORNOGRAPHIC}");
    let url = format!(
        "{}?action=query&list=search&srsearch={}&srlimit=30&srprop=&format=json",
        wikidata::API,
        url_encode(&query)
    );
    let answer: Value = serde_json::from_str(&ask.keeping(http, 24 * HOUR).get(&url)?)?;
    let hits = answer.pointer("/query/search").and_then(Value::as_array);
    let hits = hits.ok_or_else(|| Error::Parse("Wikidata's search did not answer as it does".into()))?; // (not shown)
    let items: Vec<&str> = hits.iter().filter_map(|hit| hit.get("title")?.as_str()).filter(|id| is_item(id)).collect();
    if items.is_empty() {
        return Ok(Vec::new());
    }
    of_these(http, ask, &items)
}

fn of_these(http: &dyn Http, ask: &Ask, items: &[&str]) -> Result<Vec<Row>> {
    let items: Vec<String> = items.iter().map(|item| format!("wd:{item}")).collect();
    listed(http, ask, &format!("VALUES ?i {{ {} }} ?i wikibase:sitelinks ?n .", items.join(" ")))
}

/// What is known here of titles another place listed, by their numbers: each with whether
/// it is to be shown at all.
pub(super) fn by_number(http: &dyn Http, ask: &Ask, titles: &[Title]) -> Result<Vec<(Title, bool)>> {
    let mut at = Vec::new();
    for (kind, property) in [(Kind::Movie, "P4947"), (Kind::Show, "P4983")] {
        let of_kind = titles.iter().filter(|title| title.id.kind == kind);
        let mut numbers: Vec<u64> = of_kind.filter_map(|title| title.ids.tmdb).collect();
        // (In one order, so that the same titles are the same question.)
        numbers.sort_unstable();
        if !numbers.is_empty() {
            let numbers: Vec<String> = numbers.iter().map(|number| format!("\"{number}\"")).collect();
            at.push(format!("{{ VALUES ?number {{ {} }} ?i wdt:{property} ?number }}", numbers.join(" ")));
        }
    }
    if at.is_empty() {
        return Ok(Vec::new());
    }
    let (rows, _) = read_all(http, ask, &format!("{} ?i wikibase:sitelinks ?n .", at.join(" UNION ")), false)?;
    Ok(rows.into_iter().map(|row| (row.title, row.shown)).collect())
}

/// A show as TVmaze has it.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Show {
    id: u64,
    url: String,
    name: String,
    #[serde(rename = "type")]
    kind: String,
    genres: Vec<String>,
    premiered: Option<String>,
    #[serde(rename = "averageRuntime")]
    minutes: Option<u32>,
    rating: Option<Rating>,
    weight: u32,
    #[serde(rename = "webChannel")]
    web_channel: Option<Channel>,
    /// The broadcaster, for a show that is made for one: some of the services are one's.
    network: Option<Channel>,
    externals: Option<Externals>,
    image: Option<Image>,
    summary: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Rating {
    average: Option<f32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Channel {
    name: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Externals {
    thetvdb: Option<u64>,
    imdb: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Image {
    medium: Option<String>,
    original: Option<String>,
}

impl Show {
    fn title(&self) -> Option<Title> {
        if self.genres.iter().any(|genre| genre == ADULT) {
            return None;
        }
        let ids = Ids {
            tvmaze: Some(self.id).filter(|id| *id > 0),
            imdb: self.externals.as_ref().and_then(|other| other.imdb.clone()).filter(|id| imdb(id)),
            tvdb: self.externals.as_ref().and_then(|other| other.thetvdb),
            ..Ids::default()
        };
        let average =
            self.rating.as_ref().and_then(|rating| rating.average).filter(|of_ten| (0.1..=10.0).contains(of_ten));
        Some(Title {
            id: TitleId::of(Kind::Show, &ids)?,
            name: Some(self.name.trim().to_string()).filter(|name| !name.is_empty())?,
            year: self.premiered.as_deref().and_then(year),
            about: self.summary.as_deref().map(crate::source::flathub::strip_html).unwrap_or_default(),
            poster: self.picture(false),
            logo: None,
            backdrop: None,
            score: average.map(|of_ten| Score { of_100: (of_ten * 10.0).round() as u8, from: Rater::TvMaze }),
            min_age: None,
            ids,
        })
    }

    fn picture(&self, large: bool) -> Option<String> {
        let image = self.image.as_ref()?;
        let (first, second) = if large { (&image.original, &image.medium) } else { (&image.medium, &image.original) };
        first.clone().or_else(|| second.clone()).filter(|url| url.starts_with("https://static.tvmaze.com/"))
    }

    /// The service it is made for, as `KNOWN` has it.
    fn service(&self) -> Option<&'static Known> {
        let of = |channel: &Option<Channel>| called(&channel.as_ref()?.name);
        of(&self.web_channel).or_else(|| of(&self.network))
    }
}

fn find_shows(http: &dyn Http, ask: &Ask, words: &str) -> Result<Vec<Title>> {
    #[derive(Deserialize)]
    struct Hit {
        show: Value,
    }
    let url = format!("{MAZE}/search/shows?q={}", url_encode(words));
    let hits: Vec<Hit> = serde_json::from_str(&ask.keeping(http, 24 * HOUR).get(&url)?)?;
    // (One entry that is not as expected does not lose the others.)
    // (It finds what is spelt a little like it too: "Sister" for "Sintel". What goes by
    // another name in the person's language is found at Wikidata, by that name.)
    let plain = |text: &str| crate::meta::plain_name(&crate::absent::folded(text));
    let said: Vec<String> = words.split_whitespace().map(plain).collect();
    let named = |title: &Title| {
        let name = plain(&title.name);
        said.iter().all(|word| name.contains(word.as_str()))
    };
    let show = |hit: Hit| serde_json::from_value::<Show>(hit.show).ok()?.title().filter(named);
    Ok(hits.into_iter().filter_map(show).collect())
}

/// Something new to see today.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Episode {
    pub show: Title,
    /// The plugin of the service it is on, and its name.
    pub service: String,
    pub on: String,
    pub season: u32,
    /// Not there for a special.
    pub number: Option<u32>,
    pub name: String,
}

/// The shows with a new episode today on the services of `KNOWN`, the best known first,
/// each once. Empty in Family mode: TVmaze does not say who a show is for.
pub fn new_episodes(http: &dyn Http, ask: &Ask, unix: u64) -> Result<Vec<Episode>> {
    #[derive(Deserialize)]
    struct Aired {
        #[serde(default)]
        name: String,
        #[serde(default)]
        season: u32,
        #[serde(default)]
        number: Option<u32>,
        #[serde(rename = "_embedded")]
        with: With,
    }
    #[derive(Deserialize)]
    struct With {
        show: Show,
    }
    /// What is made to be watched again, not the day's news and talk.
    const KINDS: [&str; 5] = ["Scripted", "Animation", "Documentary", "Reality", "Variety"]; // (not shown)
    if ask.policy.family_mode {
        return Ok(Vec::new());
    }
    let day = crate::model::date_from_unix(unix as i64);
    let mut countries = vec![String::new()];
    countries.extend(crate::region::country(&ask.country));
    let kept = ask.keeping(http, 3 * HOUR);
    let mut found: Vec<(u32, Episode)> = Vec::new();
    let mut failed = None;
    for country in &countries {
        let answer = kept.get(&format!("{MAZE}/schedule/web?date={day}&country={country}"));
        let aired: Vec<Value> = match answer.and_then(|text| Ok(serde_json::from_str(&text)?)) {
            Ok(aired) => aired,
            Err(e) => {
                failed = Some(e);
                continue;
            }
        };
        for aired in aired.into_iter().filter_map(|aired| serde_json::from_value::<Aired>(aired).ok()) {
            let show = &aired.with.show;
            let (Some(title), Some(known)) = (show.title(), show.service()) else { continue };
            let seen = found.iter().any(|(_, episode)| episode.show.id == title.id);
            if seen || !KINDS.contains(&show.kind.as_str()) {
                continue;
            }
            let (service, on) = (known.id.to_string(), known.name.to_string());
            let Aired { name, season, number, .. } = aired;
            found.push((show.weight, Episode { show: title, service, on, season, number, name }));
        }
    }
    if let Some(e) = failed.filter(|_| found.is_empty()) {
        return Err(e);
    }
    found.sort_by_key(|(weight, _)| std::cmp::Reverse(*weight));
    Ok(found.into_iter().map(|(_, episode)| episode).collect())
}

/// A picture for a show that came without one. To be asked as it comes into view, one at a
/// time. Movies have none here beyond what the list brought.
pub fn picture(http: &dyn Http, ask: &Ask, title: &Title) -> Result<Option<String>> {
    if title.poster.is_some() || title.id.kind == Kind::Movie {
        return Ok(title.poster.clone());
    }
    Ok(show(http, ask, &title.ids, &[&title.name], title.year)?.and_then(|show| show.picture(false)))
}

/// TVmaze's own entry of a show, by any of the ids it is known by there. One found by
/// another place's id has to be called the same or be of the same time too: a slip among
/// the ids Wikidata has would show another one's picture.
fn show(http: &dyn Http, ask: &Ask, ids: &Ids, names: &[&str], from: Option<u16>) -> Result<Option<Show>> {
    let url = match (ids.tvmaze, ids.imdb.as_deref().filter(|id| imdb(id)), ids.tvdb) {
        (Some(id), _, _) => format!("{MAZE}/shows/{id}"),
        (_, Some(id), _) => format!("{MAZE}/lookup/shows?imdb={id}"),
        (_, _, Some(id)) => format!("{MAZE}/lookup/shows?thetvdb={id}"),
        _ => return Ok(None),
    };
    let found: Show = match ask.keeping(http, 7 * 24 * HOUR).get(&url) {
        Ok(text) => serde_json::from_str(&text)?,
        Err(Error::NotFound(_) | Error::Status { code: 404, .. }) => return Ok(None),
        Err(e) => return Err(e),
    };
    let plain = |name: &str| crate::meta::plain_name(&crate::absent::folded(name));
    let named = names.iter().any(|name| plain(name) == plain(&found.name));
    let of_then =
        from.zip(found.premiered.as_deref().and_then(year)).is_some_and(|(one, other)| one.abs_diff(other) < 2);
    let both = ids.imdb.is_some() && ids.tvdb.is_some();
    let other_id = both && found.externals.as_ref().is_some_and(|other| other.thetvdb == ids.tvdb);
    Ok((ids.tvmaze.is_some() || named || of_then || other_id).then_some(found))
}

/// The Wikidata item of a title, by whichever id is known.
pub(super) fn entity(http: &dyn Http, ids: &Ids, kind: Kind, language: &str) -> Result<Option<Value>> {
    let language = written(language);
    let item = match ids.wikidata.clone().filter(|item| is_item(item)) {
        Some(item) => Some(item),
        None => {
            let mut by = Vec::new();
            by.extend(ids.tmdb.map(|number| format!("{}={number}", numbered(kind))));
            by.extend(ids.tvmaze.map(|number| format!("P8600={number}")));
            by.extend(ids.imdb.as_deref().filter(|id| imdb(id)).map(|id| format!("P345={id}")));
            let mut found = None;
            for statement in by {
                // (Two items with one number: neither is known to be it.)
                if let [only] = wikidata::holding(http, &[statement])?.as_slice() {
                    found = Some(only.clone());
                    break;
                }
            }
            found
        }
    };
    let Some(item) = item else { return Ok(None) };
    Ok(wikidata::entities(http, &[item], &language)?.into_iter().next())
}

/// Where Wikidata has TMDB's number of a movie, and of a show.
fn numbered(kind: Kind) -> &'static str {
    match kind {
        Kind::Movie => "P4947", // (not shown)
        Kind::Show => "P4983",  // (not shown)
    }
}

pub(super) fn ids_of(id: TitleId) -> Ids {
    let mut ids = Ids::default();
    match id.place {
        Place::Tmdb => ids.tmdb = Some(id.number),
        Place::Wikidata => ids.wikidata = Some(format!("Q{}", id.number)), // (not shown)
        Place::TvMaze => ids.tvmaze = Some(id.number),
    }
    ids
}

fn ids(entity: &Value, kind: Kind) -> Ids {
    let first = |property: &str| wikidata::strings(entity, property).into_iter().next();
    Ids {
        tmdb: first(numbered(kind)).and_then(|id| positive(&id)),
        imdb: first("P345").filter(|id| imdb(id)),
        tvdb: first("P4835").and_then(|id| positive(&id)),
        tvmaze: first("P8600").and_then(|id| positive(&id)),
        wikidata: entity.get("id").and_then(Value::as_str).map(str::to_string),
    }
}

/// A number with a unit (a length in minutes), or without.
fn amount(entity: &Value, property: &str) -> Option<u32> {
    /// Hours and seconds, for the few given in those.
    const UNITS: [(&str, f64); 2] = [("Q25235", 60.0), ("Q11574", 1.0 / 60.0)]; // (not shown)
    let value = wikidata::value_of(wikidata::statements(entity, property).first()?)?;
    let amount: f64 = value.get("amount")?.as_str()?.trim_start_matches('+').parse().ok()?;
    let unit = value.get("unit").and_then(Value::as_str).unwrap_or_default();
    let times = UNITS.iter().find(|(item, _)| unit.ends_with(item)).map_or(1.0, |(_, times)| *times);
    Some((amount * times).round() as u32).filter(|amount| *amount > 0)
}

/// A title's page, from Wikidata, with TVmaze's and Wikipedia's words where they answer.
/// (Whoever asks here looks at who it is for: [`super::details`] does.)
pub(super) fn details(http: &dyn Http, ask: &Ask, id: TitleId) -> Result<Details> {
    let kept = ask.keeping(http, 3 * 24 * HOUR);
    let entity = entity(&kept, &ids_of(id), id.kind, &ask.language)?;
    let mut known = entity.as_ref().map(|entity| ids(entity, id.kind)).unwrap_or_else(|| ids_of(id));
    match (id.place, known.tmdb) {
        // (An item can have two: the one it was opened by is the one that goes on.)
        (Place::Tmdb, _) => known.tmdb = Some(id.number),
        // Its number, if no other item has it too: else the page would be the other's the
        // next time, and with a key it would have the other's services now.
        (_, Some(number)) => {
            let held = wikidata::holding(&kept, &[format!("{}={number}", numbered(id.kind))]);
            known.tmdb = known.tmdb.filter(|_| !held.is_ok_and(|items| items.len() > 1));
        }
        _ => {}
    }
    let page = entity.as_ref().map(|entity| of_entity(&kept, ask, entity, id, &known)).transpose()?;
    // (A title without an item can still be a show of TVmaze's.)
    let english = entity.as_ref().and_then(|entity| wikidata::text_in(entity, "labels", "en"));
    let title = page.as_ref().map(|page| &page.title);
    let names: Vec<&str> = title.map(|title| title.name.as_str()).into_iter().chain(english.as_deref()).collect();
    let show = match id.kind {
        Kind::Show => show(http, ask, &known, &names, title.and_then(|title| title.year)),
        Kind::Movie => Ok(None),
    };
    let show = match (show, &entity) {
        (Ok(show), _) => show,
        (Err(_), Some(_)) => None,
        (Err(e), None) => return Err(e),
    };
    let from_show = show.as_ref().and_then(Show::title);
    let mut page = match (page, from_show.clone()) {
        (Some(page), _) => page,
        (None, Some(title)) => bare(title),
        (None, None) => return Err(Error::NotFound("This title could not be found.".into())),
    };
    if let (Some(show), Some(title)) = (&show, from_show) {
        known = page.title.ids.clone();
        let mine = &mut page.title;
        mine.poster = show.picture(true).or(mine.poster.take());
        mine.score = title.score;
        if mine.about.is_empty() || !page.from.iter().any(|(name, _)| name == "Wikipedia") {
            mine.about = if title.about.is_empty() { std::mem::take(&mut mine.about) } else { title.about };
        }
        mine.year = mine.year.or(title.year);
        mine.ids.tvmaze = known.tvmaze.or(title.ids.tvmaze);
        mine.ids.imdb = known.imdb.or(title.ids.imdb);
        mine.ids.tvdb = known.tvdb.or(title.ids.tvdb);
        page.minutes = page.minutes.or(show.minutes);
        if page.genres.is_empty() {
            page.genres = show.genres.clone();
        }
        if show.url.starts_with("https://www.tvmaze.com/") {
            page.from.push(("TVmaze".into(), show.url.clone()));
        }
        let on = show.service().filter(|on| !page.offers.iter().any(|offer| offer.service == on.id));
        page.offers.extend(on.map(offer));
    }
    Ok(page)
}

fn offer(known: &Known) -> Offer {
    Offer {
        service: known.id.to_string(),
        name: known.name.to_string(),
        channel: None,
        logo: None,
        // (Of the others it is not known what they ask for it, nor whether they still have it.)
        deals: known.free.iter().map(|_| Deal { how: How::Free, price: None, until: None }).collect(),
        url: None,
    }
}

pub(super) fn bare(title: Title) -> Details {
    Details {
        title,
        original: None,
        genres: Vec::new(),
        minutes: None,
        seasons: None,
        episodes: None,
        released: String::new(),
        rating: None,
        by: Vec::new(),
        cast: Vec::new(),
        offers: Vec::new(),
        here: false,
        offers_page: None,
        pages: links::Pages::new(),
        from: Vec::new(),
        note: None,
    }
}

fn of_entity(http: &dyn Http, ask: &Ask, entity: &Value, id: TitleId, ids: &Ids) -> Result<Details> {
    let language = written(&ask.language);
    let name = wikidata::text_in(entity, "labels", &language);
    let name = name.ok_or_else(|| Error::NotFound("This title could not be found.".into()))?;
    let items = |property: &str, most: usize| -> Vec<String> {
        wikidata::items(entity, property).into_iter().take(most).collect()
    };
    let (by, cast, genres) = match id.kind {
        Kind::Movie => (items("P57", 3), items("P161", 10), items("P136", 5)), // (not shown)
        Kind::Show => (items("P170", 3), items("P161", 10), items("P136", 5)), // (not shown)
    };
    let all: Vec<String> = by.iter().chain(&cast).chain(&genres).cloned().collect();
    // (Who is in it is worth less than the page.)
    let names = wikidata::labels(http, &all, &language).unwrap_or_default();
    let named = |items: &[String]| items.iter().filter_map(|item| names.get(item).cloned()).collect::<Vec<_>>();
    let rated = boards::of_items(&items("P1657", 9), &items("P1981", 9), &ask.country); // (not shown)
    let marks = [items("P136", 50), items("P31", 50)].concat(); // (not shown)
    let adult = marks.iter().any(|mark| mark == EROTIC || mark == PORNOGRAPHIC);
    let made_for = items("P449", 9); // (not shown)
    let released = match id.kind {
        Kind::Movie => wikidata::earliest(entity, "P577"), // (not shown)
        Kind::Show => wikidata::earliest(entity, "P580").or_else(|| wikidata::earliest(entity, "P577")), // (not shown)
    };
    let released = released.unwrap_or_default();
    let drawn = |name: &str, wide: u32| {
        let name = url_encode(&name.replace(' ', "_"));
        format!("https://commons.wikimedia.org/wiki/Special:FilePath/{name}?width={wide}")
    };
    let commons = |property: &str, wide: u32| {
        wikidata::strings(entity, property).into_iter().next().map(|name| drawn(&name, wide))
    };
    let spoken = language_code(&language);
    let articles: BTreeMap<String, String> = [spoken.as_str(), "en"]
        .iter()
        .filter_map(|code| {
            let title = entity.pointer(&format!("/sitelinks/{code}wiki/title"))?.as_str()?;
            Some((code.to_string(), title.to_string()))
        })
        .collect();
    let article = crate::meta::wikipedia::opening(http, &articles, &spoken).ok().flatten();
    let mut from = Vec::new();
    from.extend(ids.wikidata.as_ref().map(|item| ("Wikidata".into(), format!("https://www.wikidata.org/wiki/{item}"))));
    from.extend(article.as_ref().map(|article| ("Wikipedia".into(), article.credit.link.clone())));
    let poster = commons("P3383", 500); // (not shown)
                                        // Whoever made a picture there is named on its own page.
    let film = links::whole_film(entity);
    let files = wikidata::strings(entity, "P3383").into_iter().take(1).chain(film.clone()); // (not shown)
    from.extend(files.map(|name| ("Wikimedia Commons".into(), page_at_commons(&name))));
    let pages = links::read(entity, id.kind);
    let kind = if id.kind == Kind::Movie { "movie" } else { "tv" }; // (not shown)
    let country = crate::region::country(&ask.country).unwrap_or_else(|| "US".into());
    let list = ids.tmdb.map(|number| format!("https://www.themoviedb.org/{kind}/{number}/watch?locale={country}"));
    let title = Title {
        id: TitleId::of(id.kind, ids).unwrap_or(id),
        name,
        year: year(&released),
        about: article
            .map(|article| article.text)
            .or_else(|| wikidata::text_in(entity, "descriptions", &language))
            .unwrap_or_default(),
        poster,
        logo: commons("P154", 500), // (not shown)
        backdrop: film.map(|name| drawn(&name, 1280)),
        score: None,
        min_age: if adult { Some(18) } else { rated.map(|(_, age)| age) },
        ids: ids.clone(),
    };
    Ok(Details {
        genres: named(&genres),
        minutes: amount(entity, "P2047"),  // (not shown)
        seasons: amount(entity, "P2437"),  // (not shown)
        episodes: amount(entity, "P1113"), // (not shown)
        released,
        rating: rated.map(|(name, _)| name.to_string()),
        by: named(&by),
        cast: named(&cast),
        offers: {
            let pages = &pages;
            // (A list has what was made for a service too, so its page names that one.)
            let made_for = |known: &Known| {
                id.kind == Kind::Show && known.item.is_some_and(|item| made_for.iter().any(|on| on == item))
            };
            let on = |known: &Known| pages.contains_key(known.id) || made_for(known);
            let has = |free: bool| KNOWN.iter().filter(move |known| known.free.is_some() == free && on(known));
            // What is sure, and costs nothing, comes first.
            has(true).chain(has(false)).map(offer).collect()
        },
        offers_page: list,
        pages,
        from,
        ..bare(title)
    })
}

/// Others of its series, and by the same people. (It takes a few seconds: to be asked once
/// the page is there.)
pub fn similar(http: &dyn Http, ask: &Ask, title: &Title) -> Result<Vec<Title>> {
    let kept = ask.keeping(http, 3 * 24 * HOUR);
    let Some(entity) = entity(&kept, &title.ids, title.id.kind, &ask.language)? else { return Ok(Vec::new()) };
    let items = |property: &str| -> Vec<String> {
        let all = wikidata::items(&entity, property).into_iter().filter(|item| is_item(item));
        all.take(3).map(|item| format!("wd:{item}")).collect()
    };
    // (P179 the series, P57 a movie's director, P170 who made a show. Each is looked up by
    // what it points to: asked for by this title instead, the list took half a minute.)
    let by = if title.id.kind == Kind::Movie { "P57" } else { "P170" }; // (not shown)
    let mut at = Vec::new();
    for (property, first) in [("P179", 1000), (by, 0)] {
        let all = items(property);
        if !all.is_empty() {
            let shared = format!("VALUES ?x {{ {} }}", all.join(" ")); // (not shown)
            let same = format!("BIND({first} AS ?same)"); // (not shown)
            at.push(format!("{{ {shared} ?i wdt:{property} ?x . {same} }}")); // (not shown)
        }
    }
    let Some(own) = entity.get("id").and_then(Value::as_str).filter(|item| is_item(item) && !at.is_empty()) else {
        return Ok(Vec::new());
    };
    let which = format!(
        "{{ SELECT ?i (MAX(?links + ?same) AS ?n) WHERE {{ {} ?i wdt:P4947|wdt:P4983 []; wikibase:sitelinks ?links \
         FILTER(?i != wd:{own}) }} GROUP BY ?i ORDER BY DESC(?n) ?i LIMIT 20 }}",
        at.join(" UNION ")
    );
    Ok(listed(http, ask, &which)?.into_iter().filter(|row| row.shown).map(|row| row.title).collect())
}
