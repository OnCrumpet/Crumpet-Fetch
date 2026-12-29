use super::*;
use crate::error::Error;
use crate::watch::shelf::{Server, Shelf, Software};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

/// Answers by a part of the address, and remembers what it was asked, and with what.
#[derive(Default)]
struct Web {
    answers: Vec<(&'static str, String)>,
    asked: Mutex<Vec<String>>,
    signed: Mutex<Vec<String>>,
    /// Every question fails with this status.
    refuses: Option<u16>,
}

impl Web {
    fn with(answers: Vec<(&'static str, Value)>) -> Web {
        Web { answers: answers.into_iter().map(|(part, said)| (part, said.to_string())).collect(), ..Web::default() }
    }

    fn answer(&self, url: &str) -> Result<String> {
        self.asked.lock().unwrap().push(url.to_string());
        if let Some(code) = self.refuses {
            return Err(Error::Status { code, url: url.to_string() });
        }
        let found = self.answers.iter().find(|(part, _)| url.contains(part));
        found.map(|(_, said)| said.clone()).ok_or_else(|| Error::NotFound(format!("Nothing was found at {url}")))
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl Http for Web {
    fn get(&self, url: &str) -> Result<String> {
        self.answer(url)
    }
    fn get_private(&self, url: &str) -> Result<String> {
        self.answer(url)
    }
    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        self.signed.lock().unwrap().push(authorization.to_string());
        self.answer(url)
    }
    fn download(&self, _: &str, _: &std::path::Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

/// A folder of a test's own.
fn folder() -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let name = format!("crumpet-watch-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    let folder = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn ask() -> Ask {
    Ask { language: "de".into(), country: "DE".into(), cache: folder(), ..Ask::default() }
}

const SHORT_KEY: &str = "0123456789abcdef0123456789abcdef";

fn with_key() -> Ask {
    Ask { key: SHORT_KEY.into(), ..ask() }
}

fn family(age: Option<u8>) -> Policy {
    Policy { family_mode: true, up_to_age: age, ..Policy::default() }
}

fn title(kind: Kind, name: &str, year: u16, ids: Ids) -> Title {
    Title {
        id: TitleId::of(kind, &ids).unwrap_or(TitleId::new(kind, Place::Tmdb, 1)),
        name: name.into(),
        year: Some(year),
        about: String::new(),
        poster: None,
        logo: None,
        backdrop: None,
        score: None,
        min_age: None,
        ids,
    }
}

fn tmdb_id(number: u64) -> Ids {
    Ids { tmdb: Some(number), ..Ids::default() }
}

/// A row as Wikidata's query service writes one.
fn row(item: &str, name: &str, more: &[(&str, &str)]) -> Value {
    let mut row = json!({
        "i": { "type": "uri", "value": format!("http://www.wikidata.org/entity/{item}") },
        "iLabel": { "type": "literal", "value": name },
        "american": { "type": "literal", "value": "" }, "german": { "type": "literal", "value": "" },
        "adult": { "type": "literal", "value": "" } });
    for (key, value) in more {
        row[*key] = json!({ "type": "literal", "value": value });
    }
    row
}

fn rows(rows: Vec<Value>) -> Value {
    json!({ "head": {}, "results": { "bindings": rows } })
}

fn names(page: &Page) -> Vec<&str> {
    page.titles.iter().map(|title| title.name.as_str()).collect()
}

fn service(ask: &Ask, id: &str) -> Service {
    open::services(&ask.country).into_iter().find(|service| service.id == id).unwrap()
}

/// What the addresses asked for a list say, as they were before they were packed.
fn queries(web: &Web) -> Vec<String> {
    let unpacked = |url: String| {
        let (mut bytes, mut out) = (url.bytes(), Vec::new());
        while let Some(b) = bytes.next() {
            if b == b'%' {
                let two = [bytes.next().unwrap(), bytes.next().unwrap()];
                out.push(u8::from_str_radix(std::str::from_utf8(&two).unwrap(), 16).unwrap());
            } else {
                out.push(if b == b'+' { b' ' } else { b });
            }
        }
        String::from_utf8(out).unwrap()
    };
    web.asked().into_iter().filter(|url| url.contains("query.wikidata.org")).map(unpacked).collect()
}

#[test]
fn a_title_is_written_and_read_the_same_way() {
    for written in ["movie:45745", "show:66732", "movie:Q925587", "show:maze-2993"] {
        assert_eq!(TitleId::parse(written).unwrap().to_string(), written);
    }
    assert_ne!(TitleId::parse("movie:5"), TitleId::parse("show:5"), "they are counted apart");
    for wrong in ["", "movie:", "movie:+5", "movie:0", "film:5", "movie:Q", "show:maze-", "movie:5/../6", "movie:5 6"] {
        assert_eq!(TitleId::parse(wrong), None, "{wrong}");
    }
    // Known by the number that stays when a key is added, wherever there is one.
    let all = Ids { tmdb: Some(7), wikidata: Some("Q8".into()), tvmaze: Some(9), ..Ids::default() };
    assert_eq!(TitleId::of(Kind::Show, &all).unwrap().to_string(), "show:7");
    assert_eq!(TitleId::of(Kind::Show, &Ids { tmdb: None, ..all.clone() }).unwrap().to_string(), "show:Q8");
    assert_eq!(TitleId::of(Kind::Show, &Ids { tvmaze: Some(9), ..Ids::default() }).unwrap().to_string(), "show:maze-9");
    assert_eq!(TitleId::of(Kind::Show, &Ids::default()), None);
}

#[test]
fn two_titles_are_the_same_by_an_id_both_have() {
    let one = Ids { tmdb: Some(1), imdb: Some("tt1".into()), ..Ids::default() };
    assert!(same(&one, &Ids { imdb: Some("tt1".into()), ..Ids::default() }));
    // The first both have decides, whatever another says.
    assert!(!same(&one, &Ids { tmdb: Some(2), imdb: Some("tt1".into()), ..Ids::default() }));
    assert!(!same(&one, &Ids { tvdb: Some(1), ..Ids::default() }), "none in common is no match");
    assert!(!same(&Ids::default(), &Ids::default()));
    // A movie and a show may have the same number.
    assert!(!title(Kind::Movie, "A", 2000, tmdb_id(1)).is(&title(Kind::Show, "A", 2000, tmdb_id(1))));
}

#[test]
fn what_a_rating_means_is_the_age_its_board_says() {
    for (said, age) in [
        ("G", 0),
        ("TV-Y", 0),
        ("TV-Y7", 7),
        ("PG", 8),
        ("TV-PG", 8),
        ("PG-13", 13),
        ("TV-14", 14),
        ("R", 17),
        ("TV-MA", 17),
        ("NC-17", 18),
        ("FSK 0", 0),
        ("FSK-12", 12),
        ("de/16", 16),
        ("gb/U", 0),
        ("12A", 12),
        ("MA15+", 15),
        ("R18+", 18),
        ("18", 18),
        ("21", 18),
        (" tv-ma ", 17),
        ("X", 18),
    ] {
        assert_eq!(boards::age(said), Some(age), "{said}");
    }
    for unknown in ["", "NR", "Unrated", "Not Rated", "Approved", "1968", "99"] {
        assert_eq!(boards::age(unknown), None, "{unknown}");
    }
    let (pg13, fsk16) = (vec!["Q18665339".to_string()], vec!["Q20644797".to_string()]);
    assert_eq!(boards::of_items(&pg13, &fsk16, "US"), Some(("PG-13", 13)));
    assert_eq!(boards::of_items(&pg13, &fsk16, "DE"), Some(("FSK 16", 16)));
    assert_eq!(boards::of_items(&pg13, &fsk16, "FR"), Some(("FSK 16", 16)), "the stricter, where neither is its own");
    assert_eq!(boards::of_items(&pg13, &[], "DE"), Some(("PG-13", 13)));
    assert_eq!(boards::of_items(&["Q43229".into()], &[], "US"), None);
}

#[test]
fn family_mode_leaves_out_what_is_too_old_and_what_nobody_rated() {
    let plain = ask();
    assert!(!plain.leaves_out(Some(18)) && !plain.leaves_out(None));
    let grown = Ask { policy: family(None), ..ask() };
    assert!(!grown.leaves_out(Some(16)));
    assert!(grown.leaves_out(Some(17)), "R and TV-MA");
    assert!(grown.leaves_out(None), "nobody says who it is for");
    let twelve = Ask { policy: family(Some(12)), ..ask() };
    assert!(!twelve.leaves_out(Some(12)));
    assert!(twelve.leaves_out(Some(13)) && twelve.leaves_out(None));
}

#[test]
fn a_service_is_one_whatever_its_plans_are_called() {
    let id = |name: &str| services::entry(77, name).id;
    // [As JustWatch names them for the United States, read on 2026-12-29.]
    for (name, service) in [
        ("Netflix", "netflix"),
        ("Netflix Standard with Ads", "netflix"),
        ("Netflix Kids", "netflix"),
        ("Amazon Prime Video", "prime-video"),
        ("Amazon Prime Video with Ads", "prime-video"),
        ("Amazon Prime Video Free with Ads", "prime-video"),
        ("Amazon Video", "prime-video"),
        ("Disney Plus", "disney-plus"),
        ("HBO Max", "hbo-max"),
        ("Apple TV", "apple-tv"),
        ("Apple TV Store", "apple-tv"),
        ("Paramount Plus Essential", "paramount-plus"),
        ("Paramount Plus Premium", "paramount-plus"),
        ("Peacock Premium", "peacock"),
        ("Peacock Premium Plus", "peacock"),
        ("YouTube", "youtube"),
        ("YouTube Premium", "youtube"),
        ("YouTube Free", "youtube"),
        ("Tubi TV", "tubi"),
        ("Fandango At Home", "fandango-at-home"),
        ("Fandango at Home Free", "fandango-at-home"),
        ("The Roku Channel", "roku-channel"),
        ("Plex", "plex"),
        // Another thing altogether, though it begins with the same word.
        ("YouTube TV", "tmdb-77"),
        ("Peacock TV Live", "tmdb-77"),
        ("Hoichoi", "tmdb-77"),
    ] {
        assert_eq!(id(name), service, "{name}");
        assert!(!services::entry(77, name).channel, "{name}");
    }
    for (name, service) in [
        ("MUBI Amazon Channel", "prime-video"),
        ("ALLBLK Amazon channel", "prime-video"),
        ("Starz Apple TV channel", "apple-tv"),
        ("AMC+ Roku Premium Channel", "roku-channel"),
    ] {
        let entry = services::entry(77, name);
        assert_eq!((entry.id.as_str(), entry.name.as_str(), entry.channel), (service, name, true));
    }
}

#[test]
fn without_a_key_the_services_are_those_something_is_known_of() {
    let ids = |country: &str| open::services(country).into_iter().map(|service| service.id).collect::<Vec<_>>();
    let (german, american) = (ids("DE"), ids("US"));
    assert_eq!(german[0], "netflix");
    assert!(!german.contains(&"hulu".into()) && american.contains(&"hulu".into()), "{german:?}");
    assert!(ids("GB").contains(&"bbc-iplayer".into()) && !american.contains(&"bbc-iplayer".into()));
    assert!(!american.contains(&"shudder".into()), "there is no list of what it has");
    let of = |id: &str| service(&ask(), id);
    assert!(of("netflix").movies && of("netflix").shows);
    assert!(!of("paramount-plus").movies && of("paramount-plus").shows, "only what was made for it is known");
    assert_eq!(of("netflix").plugin(), "watch:netflix");
}

#[test]
fn a_services_list_is_asked_for_by_its_ids_and_by_what_was_made_for_it() {
    let web = Web::with(vec![("query.wikidata.org", rows(vec![]))]);
    let ask = Ask { language: "pt-BR".into(), ..ask() };
    let page = |id: &str, wanted: Wanted| on(&web, &ask, &service(&ask, id), wanted).unwrap();
    page("netflix", Wanted::first(Kind::Movie));
    page("netflix", Wanted::first(Kind::Show));
    page("netflix", Wanted { sort: Sort::Newest, page: 6, ..Wanted::first(Kind::Movie) });
    let asked = queries(&web);
    assert!(asked[0].contains("{ ?i wdt:P1874 [] }") && asked[0].contains("P4947 []"), "{}", asked[0]);
    assert!(!asked[0].contains("P449 "), "a movie is not made for a service's schedule: {}", asked[0]);
    assert!(asked[0].contains("LIMIT 200 OFFSET 0") && asked[0].contains("\"pt-br,pt,en,mul\""), "{}", asked[0]);
    assert!(asked[1].contains("UNION { ?i wdt:P449 wd:Q907311 }") && asked[1].contains("P4983 []"), "{}", asked[1]);
    assert!(asked[2].contains("LIMIT 200 OFFSET 200") && asked[2].contains("HAVING(?n <= NOW())"), "{}", asked[2]);
    // Nothing is known of Paramount+'s movies: nothing is asked.
    assert_eq!(page("paramount-plus", Wanted::first(Kind::Movie)).titles, []);
    assert_eq!(web.asked().len(), 3);
}

#[test]
fn a_list_without_a_key_is_read_and_says_that_it_is_not_of_this_country() {
    let list = rows(vec![
        row(
            "Q1",
            "Laterne",
            &[
                ("movie", "11"),
                ("imdb", "tt0000011"),
                ("day", "1997-11-01T00:00:00Z"),
                ("iDescription", "Film von Ada Moss (1997)"),
                ("german", "http://www.wikidata.org/entity/Q20644796 http://www.wikidata.org/entity/Q20644797"),
                ("logo", "http://commons.wikimedia.org/wiki/Special:FilePath/Laterne%20logo.svg"),
            ],
        ),
        // Without a name in a language that was asked for.
        row("Q2", "Q2", &[("movie", "12")]),
        row("Q3", "Unter uns", &[("movie", "13"), ("adult", "http://www.wikidata.org/entity/Q185529")]),
        row(
            "Q4",
            "Nachts",
            &[
                ("movie", "14"),
                ("adult", "http://www.wikidata.org/entity/Q599558"),
                ("poster", "http://elsewhere.example/Special:FilePath/x.jpg"),
            ],
        ),
        row("Q5", "Ohne Nummer", &[("imdb", "nm5")]),
    ]);
    let web = Web::with(vec![("query.wikidata.org", list)]);
    let ask = ask();
    let netflix = service(&ask, "netflix");
    let page = on(&web, &ask, &netflix, Wanted::first(Kind::Movie)).unwrap();
    assert_eq!(names(&page), ["Laterne", "Nachts", "Ohne Nummer"]);
    assert!(!page.here && !page.more && page.total.is_none());
    let first = &page.titles[0];
    assert_eq!((first.id.to_string().as_str(), first.year, first.min_age), ("movie:11", Some(1997), Some(16)));
    let logo = "https://commons.wikimedia.org/wiki/Special:FilePath/Laterne%20logo.svg?width=500";
    assert_eq!((first.logo.as_deref(), first.poster.as_deref()), (Some(logo), None));
    assert_eq!(first.about, "Film von Ada Moss (1997)");
    assert_eq!((page.titles[1].min_age, page.titles[1].poster.clone()), (Some(18), None), "a picture of nobody's");
    assert_eq!((page.titles[2].id.to_string().as_str(), page.titles[2].ids.imdb.clone()), ("movie:Q5", None));
    // Kept: the same list again asks nothing.
    on(&web, &ask, &netflix, Wanted::first(Kind::Movie)).unwrap();
    assert_eq!(web.asked().len(), 1);
    // In Family mode from the same answer.
    let kids = Ask { policy: family(Some(16)), ..ask.clone() };
    let page = on(&web, &kids, &netflix, Wanted::first(Kind::Movie)).unwrap();
    assert_eq!((names(&page), page.left_out), (vec!["Laterne"], 3));
}

#[test]
fn a_long_list_is_cut_into_pages() {
    let many = |count: usize| {
        let row = |n: usize| row(&format!("Q{}", n + 1), &format!("Film {n}"), &[("movie", &(n + 1).to_string())]);
        Web::with(vec![("query.wikidata.org", rows((0..count).map(row).collect()))])
    };
    let page = |web: &Web, page: u32| {
        let ask = ask();
        on(web, &ask, &service(&ask, "mubi"), Wanted { page, ..Wanted::first(Kind::Movie) }).unwrap()
    };
    let web = many(90);
    let (first, last) = (page(&web, 1), page(&web, 3));
    assert_eq!((first.titles.len(), first.titles[0].name.as_str(), first.more), (40, "Film 0", true));
    assert_eq!((last.titles.len(), last.titles[0].name.as_str(), last.more), (10, "Film 80", false));
    // A full list has another after it.
    assert!(page(&many(200), 5).more);
    assert!(!page(&many(150), 4).more);
}

fn a_show(id: u64, name: &str, more: Value) -> Value {
    let mut show = json!({
        "id": id, "url": format!("https://www.tvmaze.com/shows/{id}/x"), "name": name, "type": "Scripted",
        "genres": ["Drama"], "premiered": "2016-07-15", "averageRuntime": 65, "rating": { "average": 8.4 },
        "weight": 50, "webChannel": { "id": 1, "name": "Netflix", "country": null },
        "externals": { "tvrage": null, "thetvdb": id + 1000, "imdb": format!("tt{id}") },
        "image": { "medium": format!("https://static.tvmaze.com/m/{id}.jpg"), "original": format!("https://static.tvmaze.com/o/{id}.jpg") },
        "summary": "<p>A <b>lamp</b> goes out.</p>" });
    for (key, value) in more.as_object().unwrap() {
        show[key] = value.clone();
    }
    show
}

#[test]
fn a_search_joins_what_both_know_and_leaves_out_what_only_sounds_alike() {
    let hits = json!({ "query": { "search": [{ "title": "Q20" }, { "title": "Q21" }, { "title": "P31" }] } });
    let known = rows(vec![
        row("Q20", "Lampe und Licht", &[("movie", "20")]),
        row("Q21", "Lampe", &[("show", "21"), ("maze", "5"), ("imdb", "tt5")]),
    ]);
    let shows = json!([
        { "score": 0.9, "show": a_show(5, "The Lampe", json!({})) },
        { "score": 0.8, "show": a_show(6, "Lampe Zwei", json!({})) },
        { "score": 0.2, "show": a_show(7, "Lambert", json!({})) },
        { "score": 0.1, "show": { "id": "broken" } },
    ]);
    let web = Web::with(vec![("srsearch", hits), ("query.wikidata.org", known), ("search/shows", shows)]);
    let page = find(&web, &ask(), "  lampe ").unwrap();
    // The one called exactly that is first.
    assert_eq!(names(&page), ["Lampe", "Lampe und Licht", "Lampe Zwei"]);
    let show = &page.titles[0];
    assert_eq!(show.poster.as_deref(), Some("https://static.tvmaze.com/m/5.jpg"), "Wikidata had none");
    assert_eq!(show.score, Some(Score { of_100: 84, from: Place::TvMaze }));
    let asked = queries(&web);
    assert!(asked[0].contains("VALUES ?i { wd:Q20 wd:Q21 }"), "{}", asked[0]);
    // Family mode: nobody rated any of them.
    let kids = Ask { policy: family(None), ..ask() };
    let page = find(&web, &kids, "lampe").unwrap();
    assert_eq!((page.titles.len(), page.left_out), (0, 3));
    // Nothing typed asks nothing.
    let before = web.asked().len();
    assert_eq!(find(&web, &ask(), "   ").unwrap().titles, []);
    assert_eq!(web.asked().len(), before);
}

#[test]
fn a_search_goes_on_without_the_one_that_does_not_answer() {
    let shows = json!([{ "score": 0.9, "show": a_show(5, "Lampe", json!({})) }]);
    let web = Web::with(vec![("search/shows", shows)]);
    assert_eq!(names(&find(&web, &ask(), "lampe").unwrap()), ["Lampe"]);
    let down = Web { refuses: Some(503), ..Web::default() };
    assert!(find(&down, &ask(), "lampe").is_err(), "nothing found is not what happened");
}

fn claim(value: &str, rank: &str) -> Value {
    json!({ "rank": rank, "mainsnak": { "datavalue": { "value": value } } })
}

fn points_to(item: &str) -> Value {
    json!({ "rank": "normal", "mainsnak": { "datavalue": { "value": { "id": item } } } })
}

fn an_item() -> Value {
    json!({ "entities": { "Q30": {
        "id": "Q30",
        "labels": { "de": { "value": "Die Laterne" }, "en": { "value": "The Lantern" } },
        "descriptions": { "de": { "value": "Serie" } },
        "sitelinks": { "dewiki": { "title": "Die Laterne" } },
        "claims": {
            "P4983": [claim("30", "normal")], "P345": [claim("tt30", "normal")], "P8600": [claim("5", "normal")],
            "P1874": [claim("80057281", "normal")],
            "P9751": [claim("umc.cmc.old", "normal"), claim("umc.cmc.new", "preferred")],
            // Two, and nothing says which; and one that is no part of a path.
            "P13902": [claim("one", "normal"), claim("two", "normal")],
            "P6467": [claim("../../logout", "normal")],
            "P170": [points_to("Q31")], "P161": [points_to("Q32")], "P136": [points_to("Q33")],
            "P1113": [{ "rank": "normal", "mainsnak": { "datavalue": { "value": { "amount": "+42", "unit": "1" } } } }],
            "P2047": [{ "rank": "normal", "mainsnak": { "datavalue": { "value": { "amount": "+1.5", "unit": "http://www.wikidata.org/entity/Q25235" } } } }],
            "P580": [{ "rank": "normal", "mainsnak": { "datavalue": { "value": { "time": "+2016-07-15T00:00:00Z", "precision": 11 } } } }],
            "P1657": [points_to("Q18665339")]
        } } } })
}

fn the_open_web() -> Web {
    let names = json!({ "entities": {
        "Q31": { "labels": { "de": { "value": "Ada Moss" } } }, "Q32": { "labels": { "en": { "value": "Ben Reed" } } },
        "Q33": { "labels": { "de": { "value": "Drama" } } } } });
    let summary = json!({ "type": "standard", "title": "Die Laterne", "extract": "Die Laterne ist eine Serie.",
        "content_urls": { "desktop": { "page": "https://de.wikipedia.org/wiki/Die_Laterne" } } });
    Web::with(vec![
        ("haswbstatement%3AP4983%3D30", json!({ "query": { "search": [{ "title": "Q30" }] } })),
        ("ids=Q30&", an_item()),
        ("props=labels", names),
        ("de.wikipedia.org", summary),
        ("api.tvmaze.com/shows/5", a_show(5, "The Lantern", json!({ "webChannel": { "name": "Hulu" } }))),
    ])
}

#[test]
fn a_page_without_a_key_has_what_the_open_places_know() {
    let web = the_open_web();
    let page = details(&web, &ask(), TitleId::parse("show:30").unwrap()).unwrap().unwrap();
    assert_eq!((page.title.name.as_str(), page.title.year), ("Die Laterne", Some(2016)));
    assert_eq!(page.title.about, "Die Laterne ist eine Serie.");
    assert_eq!(page.title.poster.as_deref(), Some("https://static.tvmaze.com/o/5.jpg"));
    assert_eq!(
        (page.by, page.cast, page.genres),
        (vec!["Ada Moss".into()], vec!["Ben Reed".into()], vec!["Drama".to_string()])
    );
    assert_eq!((page.minutes, page.episodes, page.released.as_str()), (Some(90), Some(42), "2016-07-15"));
    assert_eq!((page.rating.as_deref(), page.title.min_age), (Some("PG-13"), Some(13)));
    // Its own pages, by ids that can be nothing but a part of the address.
    let pages: Vec<(&str, &str)> = page.pages.iter().map(|(id, url)| (id.as_str(), url.as_str())).collect();
    assert_eq!(
        pages,
        [("apple-tv", "https://tv.apple.com/show/umc.cmc.new"), ("netflix", "https://www.netflix.com/title/80057281"),]
    );
    // Those, and the one TVmaze names; and no word that they have it here.
    assert_eq!(
        page.offers.iter().map(|offer| offer.service.as_str()).collect::<Vec<_>>(),
        ["netflix", "apple-tv", "hulu"]
    );
    assert!(!page.here && page.offers.iter().all(|offer| offer.how.is_empty()));
    assert_eq!(page.offers_page.as_deref(), Some("https://www.themoviedb.org/tv/30/watch?locale=DE"));
    let from: Vec<&str> = page.from.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(from, ["Wikidata", "Wikipedia", "TVmaze"]);
    // The same in Family mode, or nothing.
    let id = TitleId::parse("show:30").unwrap();
    assert!(details(&web, &Ask { policy: family(Some(12)), ..ask() }, id).unwrap().is_none());
    assert!(details(&web, &Ask { policy: family(Some(16)), ..ask() }, id).unwrap().is_some());
}

#[test]
fn a_show_only_tvmaze_knows_has_a_page_too() {
    let web = Web::with(vec![
        ("list=search", json!({ "query": { "search": [] } })),
        ("api.tvmaze.com/shows/6", a_show(6, "Lampe Zwei", json!({}))),
    ]);
    let page = details(&web, &ask(), TitleId::parse("show:maze-6").unwrap()).unwrap().unwrap();
    assert_eq!((page.title.name.as_str(), page.title.about.as_str()), ("Lampe Zwei", "A lamp goes out."));
    assert_eq!(page.offers[0].service, "netflix");
    let none = details(&web, &ask(), TitleId::parse("movie:9").unwrap());
    assert!(matches!(none, Err(Error::NotFound(_))), "{none:?}");
}

#[test]
fn new_episodes_are_of_shows_on_the_services_each_once() {
    let aired = |id: u64, name: &str, number: u32, more: Value| {
        json!({ "id": 1, "name": format!("Folge {number}"), "season": 2, "number": number,
                "_embedded": { "show": a_show(id, name, more) } })
    };
    let everywhere = json!([
        aired(1, "Wenig bekannt", 1, json!({ "weight": 10 })),
        aired(2, "Bekannt", 4, json!({ "weight": 90 })),
        aired(2, "Bekannt", 5, json!({ "weight": 90 })),
        aired(3, "Heute um acht", 1, json!({ "type": "News" })),
        aired(4, "Anderswo", 1, json!({ "webChannel": { "name": "Kleiner Kanal" } })),
        { "broken": true },
    ]);
    let here = json!([aired(5, "Von hier", 1, json!({ "weight": 50, "webChannel": { "name": "Disney+" } }))]);
    let web = Web::with(vec![("date=2026-12-29&country=DE", here), ("date=2026-12-29&country=", everywhere)]);
    let noon = 1_798_545_600; // 2026-12-29
    let new = open::new_episodes(&web, &ask(), noon).unwrap();
    let new: Vec<_> = new.iter().map(|new| (new.show.name.as_str(), new.on.as_str(), new.number)).collect();
    assert_eq!(
        new,
        [("Bekannt", "Netflix", Some(4)), ("Von hier", "Disney+", Some(1)), ("Wenig bekannt", "Netflix", Some(1))]
    );
    // Nobody says who they are for.
    let kids = Ask { policy: family(None), ..ask() };
    assert!(open::new_episodes(&web, &kids, noon).unwrap().is_empty());
    let down = Web { refuses: Some(500), ..Web::default() };
    assert!(open::new_episodes(&down, &ask(), noon).is_err());
}

#[test]
fn a_show_without_a_picture_gets_tvmazes() {
    let web = the_open_web();
    let mut show = title(Kind::Show, "Die Laterne", 2016, Ids { tvmaze: Some(5), ..tmdb_id(30) });
    assert_eq!(open::picture(&web, &ask(), &show).unwrap().as_deref(), Some("https://static.tvmaze.com/m/5.jpg"));
    show.ids.tvmaze = Some(99);
    assert_eq!(open::picture(&web, &ask(), &show).unwrap(), None);
    let before = web.asked().len();
    let movie = title(Kind::Movie, "Laterne", 1997, tmdb_id(11));
    assert_eq!(open::picture(&web, &ask(), &movie).unwrap(), None);
    assert_eq!(web.asked().len(), before, "it only has shows");
}

fn the_movie_database() -> Web {
    let provider = |id: u32, name: &str, order: u32| {
        json!({ "provider_id": id, "provider_name": name, "logo_path": format!("/{id}.jpg"),
                "display_priority": 500, "display_priorities": { "DE": order, "US": 1 } })
    };
    let movies = json!({ "results": [
        provider(1796, "Netflix Standard with Ads", 9), provider(8, "Netflix", 0), provider(11, "MUBI", 5),
        provider(201, "MUBI Amazon Channel", 6), provider(777, "Kino Daheim", 3) ] });
    let shows = json!({ "results": [provider(8, "Netflix", 0), provider(778, "Serienkiste", 4)] });
    let listed = json!({ "page": 1, "total_pages": 900, "total_results": 18000, "results": [
        { "id": 11, "title": "Laterne", "release_date": "1997-11-01", "overview": " Eine Laterne. ",
          "poster_path": "/lat.jpg", "backdrop_path": "/../x.jpg", "vote_average": 7.84, "vote_count": 900, "adult": false },
        { "id": 12, "title": "Kaum gesehen", "release_date": "", "vote_average": 10.0, "vote_count": 2, "poster_path": null },
        { "id": 13, "title": "Nur für Erwachsene", "adult": true },
        { "id": "broken" } ] });
    let found = json!({ "page": 1, "total_pages": 1, "total_results": 3, "results": [
        { "id": 5, "media_type": "person", "name": "Ada Moss" },
        { "id": 30, "media_type": "tv", "name": "Die Laterne", "first_air_date": "2016-07-15" },
        { "id": 11, "media_type": "movie", "title": "Laterne", "release_date": "1997-11-01" } ] });
    let whole = json!({
        "id": 11, "title": "Laterne", "original_title": "Lantern", "release_date": "1997-11-01", "overview": "Eine Laterne.",
        "poster_path": "/lat.jpg", "backdrop_path": "/wide.jpg", "vote_average": 7.8, "vote_count": 900, "runtime": 118,
        "genres": [{ "id": 18, "name": "Drama" }],
        "credits": { "cast": [{ "name": "Ben Reed" }], "crew": [{ "name": "Cara Holt", "job": "Editor" }, { "name": "Ada Moss", "job": "Director" }] },
        "external_ids": { "imdb_id": "tt0000011", "wikidata_id": "Q30" },
        "release_dates": { "results": [
            { "iso_3166_1": "US", "release_dates": [{ "certification": "R", "type": 3 }] },
            { "iso_3166_1": "DE", "release_dates": [{ "certification": "", "type": 1 }, { "certification": "12", "type": 3 }] } ] },
        "watch/providers": { "results": {
            "US": { "link": "https://www.themoviedb.org/movie/11/watch?locale=US", "flatrate": [provider(15, "Hulu", 1)] },
            "DE": { "link": "https://www.themoviedb.org/movie/11-laterne/watch?locale=DE",
                "buy": [provider(3, "Apple TV Store", 1), provider(8, "Netflix", 0)],
                "rent": [provider(3, "Apple TV Store", 1)],
                "flatrate": [provider(8, "Netflix", 0), provider(1796, "Netflix Standard with Ads", 9), provider(201, "MUBI Amazon Channel", 6)] } } },
        "recommendations": { "page": 1, "total_pages": 1, "total_results": 1, "results": [{ "id": 14, "title": "Kerze" }] } });
    Web::with(vec![
        ("watch/providers/movie", movies),
        ("watch/providers/tv", shows),
        ("discover/movie", listed),
        ("search/multi", found),
        (
            "movie/11/release_dates",
            json!({ "results": [{ "iso_3166_1": "DE", "release_dates": [{ "certification": "12" }] }] }),
        ),
        ("movie/12/release_dates", json!({ "results": [] })),
        ("tv/30/content_ratings", json!({ "results": [{ "iso_3166_1": "US", "rating": "TV-MA" }] })),
        ("3/movie/11?", whole),
        ("ids=Q30&", an_item()),
    ])
}

#[test]
fn with_a_key_the_services_are_those_of_the_country() {
    let web = the_movie_database();
    let all = services(&web, &with_key()).unwrap();
    let seen: Vec<_> = all.iter().map(|s| (s.id.as_str(), s.name.as_str(), s.movies, s.shows)).collect();
    assert_eq!(
        seen,
        [
            ("netflix", "Netflix", true, true),
            ("tmdb-777", "Kino Daheim", true, false),
            ("tmdb-778", "Serienkiste", false, true),
            ("mubi", "MUBI", true, false),
        ]
    );
    let mut numbers = all[0].numbers.clone();
    numbers.sort();
    assert_eq!(numbers, [8, 1796], "every plan of it");
    assert_eq!(all[0].logo.as_deref(), Some("https://image.tmdb.org/t/p/w154/8.jpg"), "its own, not a plan's");
    assert!(web.asked()[0].contains("watch_region=DE"));
}

#[test]
fn with_a_key_a_service_shows_what_it_has_here() {
    let web = the_movie_database();
    let ask = with_key();
    let netflix = services(&web, &ask).unwrap().remove(0);
    let page = on(&web, &ask, &netflix, Wanted::first(Kind::Movie)).unwrap();
    assert_eq!(names(&page), ["Laterne", "Kaum gesehen"]);
    assert!(page.here && page.more);
    assert_eq!(page.total, Some(18000));
    let first = &page.titles[0];
    assert_eq!(first.poster.as_deref(), Some("https://image.tmdb.org/t/p/w342/lat.jpg"));
    assert_eq!(first.backdrop, None, "not a file's name");
    assert_eq!(first.score, Some(Score { of_100: 78, from: Place::Tmdb }));
    assert_eq!(page.titles[1].score, None, "two people say little");
    let asked = web.asked().pop().unwrap();
    for part in
        ["watch_region=DE", "language=de", "include_adult=false", "with_watch_monetization_types=flatrate%7Cfree%7Cads"]
    {
        assert!(asked.contains(part), "{part} in {asked}");
    }
    let plans = ["with_watch_providers=1796%7C8&", "with_watch_providers=8%7C1796&"];
    assert!(plans.iter().any(|plans| asked.contains(plans)), "{asked}");
    on(&web, &ask, &netflix, Wanted { paid: Paid::RentOrBuy, sort: Sort::Newest, ..Wanted::first(Kind::Movie) })
        .unwrap();
    let asked = web.asked().pop().unwrap();
    assert!(asked.contains("types=rent%7Cbuy") && asked.contains("primary_release_date.lte=20"), "{asked}");
    // The last page it gives.
    let last = on(&web, &ask, &netflix, Wanted { page: 500, ..Wanted::first(Kind::Movie) }).unwrap();
    assert!(!last.more);
    // One remembered from before there was a key is looked up.
    let old = Service { numbers: vec![], ..netflix };
    assert_eq!(on(&web, &ask, &old, Wanted::first(Kind::Movie)).unwrap().titles.len(), 2);
}

#[test]
fn family_mode_asks_who_each_title_is_for() {
    let web = the_movie_database();
    let kids = Ask { policy: family(Some(12)), ..with_key() };
    let netflix = services(&web, &kids).unwrap().remove(0);
    let page = on(&web, &kids, &netflix, Wanted::first(Kind::Movie)).unwrap();
    assert_eq!((names(&page), page.left_out), (vec!["Laterne"], 1), "12 is let in; what has no rating is not");
    let page = find(&web, &kids, "laterne").unwrap();
    assert_eq!((names(&page), page.left_out), (vec!["Laterne"], 1), "TV-MA is left out");
    // A page of its own is another way in.
    let younger = Ask { policy: family(Some(7)), ..with_key() };
    assert!(details(&web, &younger, TitleId::parse("movie:11").unwrap()).unwrap().is_none());
    // Not knowing for want of an answer is said, not taken for "nobody rated it".
    struct Busy(Web);
    impl Http for Busy {
        fn get(&self, url: &str) -> Result<String> {
            self.0.get(url)
        }
        fn get_private(&self, url: &str) -> Result<String> {
            if url.contains("release_dates?") {
                Err(Error::Status { code: 500, url: url.into() })
            } else {
                self.0.get(url)
            }
        }
        fn download(
            &self,
            _: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            unreachable!()
        }
    }
    let busy = Busy(the_movie_database());
    let kids = Ask { cache: folder(), ..kids };
    assert!(on(&busy, &kids, &netflix, Wanted::first(Kind::Movie)).is_err());
}

#[test]
fn a_page_with_a_key_says_who_has_it_here_and_how() {
    let web = the_movie_database();
    let page = details(&web, &with_key(), TitleId::parse("movie:11").unwrap()).unwrap().unwrap();
    let offers: Vec<_> = page.offers.iter().map(|o| (o.service.as_str(), o.name.as_str(), o.how.clone())).collect();
    assert_eq!(
        offers,
        [
            ("netflix", "Netflix", vec![How::Subscription, How::Buy]),
            ("prime-video", "MUBI Amazon Channel", vec![How::Subscription]),
            ("apple-tv", "Apple TV", vec![How::Rent, How::Buy]),
        ]
    );
    assert!(page.here);
    assert_eq!(page.offers_page.as_deref(), Some("https://www.themoviedb.org/movie/11-laterne/watch?locale=DE"));
    assert_eq!((page.rating.as_deref(), page.title.min_age), (Some("12"), Some(12)), "the country's own board");
    assert_eq!(
        (page.by, page.original.as_deref(), page.minutes),
        (vec!["Ada Moss".to_string()], Some("Lantern"), Some(118))
    );
    assert_eq!(page.title.ids.imdb.as_deref(), Some("tt0000011"));
    assert_eq!(page.pages.get("netflix").map(String::as_str), Some("https://www.netflix.com/title/80057281"));
    assert_eq!(page.similar[0].name, "Kerze");
}

#[test]
fn the_key_is_never_written_down_nor_told() {
    let long_key = "eyJhbGciOiJIUzI1NiJ9.eyJhdWQiOiIwMTIz.c2lnbmF0dXJl";
    for key in [SHORT_KEY, long_key] {
        let web = the_movie_database();
        let ask = Ask { key: format!(" {key}\n"), ..ask() };
        services(&web, &ask).unwrap();
        let asked = web.asked();
        if key == long_key {
            assert!(!asked.iter().any(|url| url.contains(key)), "{asked:?}");
            assert_eq!(web.signed.lock().unwrap()[0], format!("Bearer {key}"));
        } else {
            assert!(asked[0].ends_with(&format!("&api_key={key}")), "{asked:?}");
        }
        let kept: Vec<_> = std::fs::read_dir(&ask.cache).unwrap().flatten().collect();
        assert_eq!(kept.len(), 2);
        for file in kept {
            assert!(!std::fs::read_to_string(file.path()).unwrap().contains(key));
        }
        assert!(!format!("{ask:?}").contains(key));
        for code in [401, 404, 429, 500] {
            let down = Web { refuses: Some(code), ..Web::default() };
            let ask = Ask { cache: folder(), ..ask.clone() };
            let e = services(&down, &ask).unwrap_err();
            assert!(!format!("{e} {e:?} {:?}", e.told("")).contains(key), "{code}: {e:?}");
        }
    }
    let down = Web { refuses: Some(401), ..Web::default() };
    let e = tmdb::check(&down, SHORT_KEY).unwrap_err();
    assert!(e.to_string().contains("didn't accept your key"), "{e}");
}

#[test]
fn what_is_no_key_is_not_sent_anywhere() {
    let web = the_movie_database();
    for wrong in ["hunter2", "0123456789abcdef", "a.b", "a.b.c&x=y", "https://www.themoviedb.org/settings/api"] {
        assert!(!tmdb::looks_like_a_key(wrong), "{wrong}");
        assert!(tmdb::check(&web, wrong).is_err());
        assert!(services(&web, &Ask { key: wrong.into(), ..ask() }).is_err());
    }
    assert!(web.asked().is_empty());
    assert_eq!(ask().guide(), Guide::Open);
    assert_eq!(Ask { key: "  ".into(), ..ask() }.guide(), Guide::Open);
    assert_eq!(with_key().guide(), Guide::Tmdb);
}

#[test]
fn a_title_opens_at_its_own_page_else_in_the_search_else_at_the_front() {
    let web = the_movie_database();
    let mut page = details(&web, &with_key(), TitleId::parse("movie:11").unwrap()).unwrap().unwrap();
    page.title.name = "Licht & Schatten".into();
    let way = |service: &str, page: &Details| {
        let way = links::way(service, page);
        (way.leads, way.url)
    };
    use links::Leads;
    assert_eq!(way("netflix", &page), (Leads::Title, "https://www.netflix.com/title/80057281".into()));
    assert_eq!(way("tubi", &page), (Leads::Search, "https://tubitv.com/search/Licht%20%26%20Schatten".into()));
    assert_eq!(way("hulu", &page), (Leads::Front, "https://www.hulu.com/".into()));
    assert_eq!(way("tmdb-777", &page), (Leads::List, page.offers_page.clone().unwrap()));
    // On YouTube a movie is looked for among its movies.
    let (leads, url) = way("youtube", &page);
    assert!(leads == Leads::Search && url.ends_with("&sp=EgIQBA%253D%253D"), "{url}");
    page.title.id.kind = Kind::Show;
    assert!(!way("youtube", &page).1.contains("sp="));
}

fn server(software: Software) -> Server {
    Server {
        software,
        id: "abc123".into(),
        name: "Keller".into(),
        address: "http://192.168.1.10:8096".into(),
        user: "u1".into(),
        who: "Ada".into(),
        token: "s3cretT0ken".into(),
        device: "d1".into(),
    }
}

fn of_jellyfin() -> Value {
    // [As Jellyfin 12.4.0 answered on 2026-12-29, shortened; the names are others.]
    json!({ "TotalRecordCount": 5, "Items": [
        { "Name": "Laterne", "Id": "a1", "Type": "Movie", "ProductionYear": 1997, "OfficialRating": "PG",
          "ProviderIds": { "Imdb": "tt0000011", "Tmdb": "11" }, "ImageTags": { "Primary": "x" } },
        { "Name": "Kerze", "Id": "a2", "Type": "Movie", "ProductionYear": 2012, "ProviderIds": {}, "ImageTags": {} },
        { "Name": "Dune", "Id": "a3", "Type": "Movie", "ProductionYear": 1984, "ProviderIds": { "Tmdb": "841" } },
        { "Name": "Die Laterne", "Id": "a4", "Type": "Series", "ProductionYear": 2016, "RecursiveItemCount": 12,
          "ProviderIds": { "Tvdb": "1005", "Zap2It": null } },
        { "Name": "Schlecht", "Id": "../a5", "Type": "Movie" },
        { "Name": 7 } ] })
}

#[test]
fn a_title_on_the_persons_own_server_is_found() {
    let web = Web::with(vec![("/Users/u1/Items?", of_jellyfin())]);
    let shelf = shelf::read(&web, &server(Software::Jellyfin)).unwrap();
    assert_eq!(shelf.items.len(), 4);
    let find = |title: &Title| shelf.find(title).map(|item| item.key.as_str());
    assert_eq!(find(&title(Kind::Movie, "Lantern", 2001, tmdb_id(11))), Some("a1"), "by its id, whatever its name");
    assert_eq!(find(&title(Kind::Show, "Lantern", 2001, tmdb_id(11))), None, "a show of the same number");
    let tvdb = Ids { tvdb: Some(1005), ..Ids::default() };
    assert_eq!(find(&title(Kind::Show, "The Lantern", 2016, tvdb)), Some("a4"));
    // What the server could place nowhere goes by its name and year; nothing else does.
    assert_eq!(find(&title(Kind::Movie, "kerze", 2012, tmdb_id(99))), Some("a2"));
    assert_eq!(find(&title(Kind::Movie, "Kerze", 2013, tmdb_id(99))), None);
    assert_eq!(find(&title(Kind::Movie, "Dune", 1984, tmdb_id(438631))), None, "it is known to be another");
    let (laterne, show) = (&shelf.items[0], &shelf.items[3]);
    assert_eq!((show.episodes, laterne.episodes, laterne.min_age), (Some(12), None, Some(8)));
    assert_eq!(laterne.poster.as_deref(), Some("http://192.168.1.10:8096/Items/a1/Images/Primary?maxWidth=400"));
    assert_eq!(shelf.items[1].poster, None, "it has none");
    assert_eq!(shelf.link(laterne), "http://192.168.1.10:8096/web/#/details?id=a1&serverId=abc123");
    let signed = web.signed.lock().unwrap()[0].clone();
    assert!(
        signed.starts_with("MediaBrowser ")
            && signed.contains("DeviceId=\"d1\"")
            && signed.ends_with("Token=\"s3cretT0ken\""),
        "{signed}"
    );
    // Emby has a word and a page of its own.
    let shelf = shelf::read(&web, &server(Software::Emby)).unwrap();
    assert!(web.signed.lock().unwrap()[1].starts_with("Emby "));
    assert_eq!(shelf.link(&shelf.items[0]), "http://192.168.1.10:8096/web/index.html#!/item?id=a1&serverId=abc123");
}

#[test]
fn a_large_library_is_read_to_its_end() {
    struct Large(Mutex<Vec<String>>);
    impl Http for Large {
        fn get(&self, _: &str) -> Result<String> {
            unreachable!()
        }
        fn get_signed(&self, url: &str, _: &str) -> Result<String> {
            self.0.lock().unwrap().push(url.into());
            let start: usize = url.split("StartIndex=").nth(1).unwrap().split('&').next().unwrap().parse().unwrap();
            let items = (start..(start + 500).min(1200))
                .map(|n| json!({ "Name": "x", "Id": format!("i{n}"), "Type": "Movie" }));
            Ok(json!({ "Items": items.collect::<Vec<_>>() }).to_string())
        }
        fn download(
            &self,
            _: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            unreachable!()
        }
    }
    let web = Large(Mutex::default());
    assert_eq!(shelf::read(&web, &server(Software::Jellyfin)).unwrap().items.len(), 1200);
    assert_eq!(web.0.lock().unwrap().len(), 3);
}

#[test]
fn a_plex_library_is_read_with_its_other_ids() {
    // [As Plex 1.43.6 answered on 2026-12-29, shortened; the names are others.]
    let sections = json!({ "MediaContainer": { "size": 3, "Directory": [
        { "key": "1", "type": "movie", "title": "Filme" }, { "key": "2", "type": "show", "title": "Serien" },
        { "key": "3", "type": "artist", "title": "Musik" } ] } });
    let movies = json!({ "MediaContainer": { "size": 2, "Metadata": [
        { "ratingKey": "3", "type": "movie", "title": "Laterne", "year": 1997, "contentRating": "de/12",
          "guid": "plex://movie/5d77", "Guid": [{ "id": "imdb://tt0000011" }, { "id": "tmdb://11" }, { "id": "tvdb://9413" }] },
        { "ratingKey": "4", "type": "movie", "title": "Urlaub" } ] } });
    let shows = json!({ "MediaContainer": { "size": 1, "Metadata": [
        { "ratingKey": "6", "type": "show", "title": "Die Laterne", "year": 2016, "leafCount": 3, "childCount": 1, "Guid": [] } ] } });
    let web =
        Web::with(vec![("/sections/1/all", movies), ("/sections/2/all", shows), ("/library/sections?", sections)]);
    let plex = server(Software::Plex);
    let shelf = shelf::read(&web, &plex).unwrap();
    assert_eq!(
        shelf.items.iter().map(|item| item.name.as_str()).collect::<Vec<_>>(),
        ["Laterne", "Urlaub", "Die Laterne"]
    );
    let first = &shelf.items[0];
    assert_eq!((first.ids.tmdb, first.ids.imdb.as_deref(), first.min_age), (Some(11), Some("tt0000011"), Some(12)));
    assert_eq!(shelf.items[2].episodes, Some(3));
    let link = "https://app.plex.tv/desktop/#!/server/abc123/details?key=%2Flibrary%2Fmetadata%2F3";
    assert_eq!(shelf.link(first), link);
    // The key is in the address there, and stays out of what is told.
    assert!(web.asked().iter().all(|url| url.contains("X-Plex-Token=s3cretT0ken")));
    for code in [401, 500, 404] {
        let e = shelf::read(&Web { refuses: Some(code), ..Web::default() }, &plex).unwrap_err();
        assert!(!format!("{e} {e:?} {:?}", e.told("")).contains("s3cretT0ken"), "{e:?}");
    }
    assert!(!format!("{plex:?}").contains("s3cretT0ken"));
}

#[test]
fn what_is_on_a_server_is_kept_for_its_account_until_signing_out() {
    let web = Web::with(vec![("/Users/", of_jellyfin())]);
    let (folder, jellyfin) = (folder(), server(Software::Jellyfin));
    let shelf = shelf::read(&web, &jellyfin).unwrap();
    shelf.keep(&folder).unwrap();
    assert_eq!(Shelf::kept(&folder, &jellyfin), Some(shelf));
    let file = std::fs::read_dir(&folder).unwrap().flatten().next().unwrap().path();
    assert!(!std::fs::read_to_string(&file).unwrap().contains("s3cretT0ken"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    // Somebody else's list is not this account's.
    assert_eq!(Shelf::kept(&folder, &Server { user: "u2".into(), ..jellyfin.clone() }), None);
    assert_eq!(Shelf::kept(&folder, &server(Software::Emby)), None);
    Shelf::forget(&folder, &jellyfin).unwrap();
    assert!(!file.exists());
    Shelf::forget(&folder, &jellyfin).unwrap();
}

#[test]
fn a_guides_words_are_there_to_show() {
    let said: BTreeMap<_, _> = credits(Guide::Tmdb).iter().copied().collect();
    // Word for word: The Movie Database's terms have it so.
    assert!(said.contains_key("This product uses the TMDB API but is not endorsed or certified by TMDB."));
    assert!(credits(Guide::Tmdb).iter().any(|(words, _)| words.contains("JustWatch")));
    for name in ["Wikidata", "TVmaze", "Wikipedia"] {
        assert!(credits(Guide::Open).iter().any(|(words, _)| words.contains(name)), "{name}");
    }
}
