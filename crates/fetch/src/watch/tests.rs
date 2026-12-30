use super::*;
use crate::error::Error;
use crate::watch::shelf::{Server, Shelf, Software};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

/// Answers by a part of the address, and remembers what it was asked, and with what.
#[derive(Default)]
struct Web {
    answers: Vec<(&'static str, String)>,
    asked: Mutex<Vec<String>>,
    signed: Mutex<Vec<String>>,
    /// The header and the key of each question that had one.
    keys: Mutex<Vec<(String, String)>>,
    /// Every question fails with this status.
    refuses: Option<u16>,
    /// The same for those to an address with this in it.
    fails: Mutex<Option<(&'static str, u16)>>,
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
        if let Some((_, code)) = self.fails.lock().unwrap().filter(|(part, _)| url.contains(part)) {
            return Err(Error::Status { code, url: url.to_string() });
        }
        let found = self.answers.iter().find(|(part, _)| url.contains(part));
        found.map(|(_, said)| said.clone()).ok_or_else(|| Error::NotFound(format!("Nothing was found at {url}")))
    }

    fn fail(&self, part: &'static str, code: u16) {
        *self.fails.lock().unwrap() = Some((part, code));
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
    fn get_with_key(&self, url: &str, header: &str, key: &str) -> Result<String> {
        self.keys.lock().unwrap().push((header.to_string(), key.to_string()));
        self.answer(url)
    }
    fn download(&self, _: &str, _: &std::path::Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

/// Make every answer that is kept so many days older.
fn grow_older(ask: &Ask, days: u64) {
    for file in std::fs::read_dir(&ask.cache).unwrap().flatten() {
        let then = std::time::SystemTime::now() - 24 * HOUR * days as u32;
        std::fs::File::options().write(true).open(file.path()).unwrap().set_modified(then).unwrap();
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

const KEY: &str = "Zk3-made_up-key-0123456789";

fn with_key() -> Ask {
    Ask { key: KEY.into(), ..ask() }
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
    let id = |name: &str| services::called(name).map(|known| known.id);
    for (name, service) in [
        ("Netflix", "netflix"),
        ("Prime Video", "prime-video"),
        ("Disney+", "disney-plus"),
        ("HBO Max", "hbo-max"),
        ("Apple TV", "apple-tv"),
        ("Paramount+", "paramount-plus"),
        ("YouTube Premium", "youtube"),
        ("BBC iPlayer", "bbc-iplayer"),
    ] {
        assert_eq!(id(name), Some(service), "{name}");
    }
    // Another thing altogether, though it begins with the same word.
    assert_eq!((id("YouTube TV"), id("Hoichoi"), id("")), (None, None, None));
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
    assert!(!page.here && !page.more);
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
fn films_that_are_free_for_everyone_are_listed_too() {
    let list = rows(vec![
        row(
            "Q40",
            "Nachtexpress",
            &[
                ("movie", "40"),
                ("day", "1922-03-04T00:00:00Z"),
                ("film", "http://commons.wikimedia.org/wiki/Special:FilePath/Nachtexpress%20%281922%29.webm"),
            ],
        ),
        row("Q41", "Ohne Nummer", &[]),
    ]);
    let web = Web::with(vec![("query.wikidata.org", list)]);
    // They need no key, and none is sent where there is one.
    for ask in [ask(), with_key()] {
        let web = Web { answers: web.answers.clone(), ..Web::default() };
        let page = |id: &str, kind: Kind| on(&web, &ask, &service(&ask, id), Wanted::first(kind)).unwrap();
        let films = page("wikimedia-commons", Kind::Movie);
        assert_eq!((names(&films), films.here), (vec!["Nachtexpress", "Ohne Nummer"], true));
        assert_eq!(films.titles[0].poster, None);
        let frame = "https://commons.wikimedia.org/wiki/Special:FilePath/Nachtexpress%20%281922%29.webm?width=500";
        assert_eq!(films.titles[0].backdrop.as_deref(), Some(frame));
        assert!(page("blender-studio", Kind::Movie).here);
        let asked = queries(&web);
        let whole = "{ ?i p:P10 ?whole . ?whole pq:P3831 wd:Q89347362 }";
        assert!(asked[0].contains(whole) && asked[0].contains("wdt:P4947 []"), "{}", asked[0]);
        assert!(asked[0].contains("ps:P10 ?fi") && asked[0].contains("AS ?film"), "{}", asked[0]);
        // Blender's are named one by one, and not each has a number.
        assert!(asked[1].contains("VALUES ?i { wd:Q825197 wd:Q282456 "), "{}", asked[1]);
        assert!(!asked[1].contains("wdt:P4947 []"), "{}", asked[1]);
        // There are no shows among them, and nothing is asked for that.
        assert!(page("wikimedia-commons", Kind::Show).titles.is_empty());
        assert!(page("blender-studio", Kind::Show).titles.is_empty());
        assert_eq!((web.asked().len(), web.keys.lock().unwrap().len()), (2, 0));
        let free = service(&ask, "blender-studio");
        assert!(free.movies && !free.shows && free.offers(Paid::Included) && !free.offers(Paid::RentOrBuy));
    }
    // (A list of another service is not asked for their files, which would take it twice as long.)
    on(&web, &ask(), &service(&ask(), "netflix"), Wanted::first(Kind::Movie)).unwrap();
    assert!(!queries(&web)[0].contains("P10 "), "{}", queries(&web)[0]);
}

/// Sintel's item, with its film: the files are all of it, a trailer, or not said to be either.
fn a_free_film(files: &[(&str, Option<&str>)]) -> Web {
    let files: Vec<Value> = files
        .iter()
        .map(|(name, role)| {
            let mut file = claim(name, "normal");
            if let Some(role) = role {
                file["qualifiers"] = json!({ "P3831": [{ "datavalue": { "value": { "id": role } } }] });
            }
            file
        })
        .collect();
    let item = json!({ "entities": { "Q925587": { "id": "Q925587", "labels": { "en": { "value": "Sintel" } },
        "claims": { "P10": files, "P1874": [claim("80057281", "normal")], "P4947": [claim("45745", "normal")] } } } });
    Web::with(vec![("ids=Q925587&", item), ("/v4/shows/movie/45745", the_lantern()), ("props=labels", json!({}))])
}

#[test]
fn a_free_film_opens_where_it_can_be_seen_for_nothing() {
    let (whole, trailer) = (Some("Q89347362"), Some("Q622550"));
    let id = TitleId::parse("movie:Q925587").unwrap();
    let web = a_free_film(&[("Trailer.webm", trailer), ("Clip.webm", None), ("Sintel (4K) & more.webm", whole)]);
    let page = details(&web, &ask(), id).unwrap().unwrap();
    let on: Vec<(&str, Vec<How>)> = page
        .offers
        .iter()
        .map(|offer| (offer.service.as_str(), offer.deals.iter().map(|deal| deal.how).collect()))
        .collect();
    assert_eq!(on, [("wikimedia-commons", vec![How::Free]), ("blender-studio", vec![How::Free]), ("netflix", vec![])]);
    let way = |service: usize| links::way(&page.offers[service], &page).unwrap();
    let file = "https://commons.wikimedia.org/wiki/File:Sintel_%284K%29_%26_more.webm";
    assert_eq!(way(0), links::Way { url: file.into(), leads: links::Leads::Title });
    assert_eq!(way(1).url, "https://studio.blender.org/projects/sintel/");
    let frame = "https://commons.wikimedia.org/wiki/Special:FilePath/Sintel_%284K%29_%26_more.webm?width=1280";
    assert_eq!(page.title.backdrop.as_deref(), Some(frame));
    assert!(page.from.contains(&("Wikimedia Commons".into(), file.into())), "whoever made it is named there");
    // A trailer is not the film.
    let web = a_free_film(&[("Trailer.webm", trailer), ("Clip.webm", None)]);
    let page = details(&web, &ask(), id).unwrap().unwrap();
    assert!(!page.pages.contains_key("wikimedia-commons") && page.title.backdrop.is_none());
    // With a key they stay, before what is to be paid for.
    let web = a_free_film(&[("Sintel.webm", whole)]);
    let page = details(&web, &with_key(), id).unwrap().unwrap();
    let on: Vec<&str> = page.offers.iter().map(|offer| offer.service.as_str()).collect();
    assert_eq!(on, ["prime-video", "joyn", "wikimedia-commons", "blender-studio", "prime-video", "apple-tv"]);
    assert!(page.here);
}

#[test]
fn a_number_that_two_items_have_is_neithers() {
    let two = json!({ "query": { "search": [{ "title": "Q30" }, { "title": "Q31" }] } });
    let mut web = the_open_web();
    web.answers.insert(0, ("haswbstatement%3AP4983%3D30", two.to_string()));
    let missing = details(&web, &ask(), TitleId::parse("show:30").unwrap()).unwrap_err();
    assert!(matches!(missing, Error::NotFound(_)), "{missing:?}");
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
    assert_eq!(show.score, Some(Score { of_100: 84, from: Rater::TvMaze }));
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

#[test]
fn nothing_found_is_only_said_where_everybody_was_asked() {
    // Wikidata does not answer, and TVmaze has no movies.
    let web = Web::with(vec![("search/shows", json!([]))]);
    web.fail("wikidata.org", 503);
    assert!(find(&web, &ask(), "laterne").is_err());
    // With something to show, that some of it is missing is said beside it.
    let web = Web::with(vec![("search/shows", json!([{ "show": a_show(7, "Laterne", json!({})) }]))]);
    web.fail("wikidata.org", 503);
    let page = find(&web, &ask(), "laterne").unwrap();
    assert!(names(&page) == ["Laterne"] && page.note.is_some());
    // Who it is for is not known: that is no "nobody rated it".
    assert!(find(&web, &Ask { policy: family(None), ..ask() }, "laterne").is_err());
    // The same with a key: one half finds nothing, the other could not be asked.
    let mut web = movie_of_the_night();
    web.answers.insert(0, ("/v4/shows/search/title", "[]".into()));
    web.fail("wikidata.org", 503);
    assert!(find(&web, &with_key(), "laterne").is_err());
    let web = movie_of_the_night();
    web.fail("wikidata.org", 503);
    let page = find(&web, &Ask { language: "en".into(), ..with_key() }, "lantern").unwrap();
    assert!(names(&page) == ["The Lantern"] && page.note.is_some());
}

#[test]
fn an_answer_that_is_none_is_not_kept() {
    let good = rows(vec![row("Q1", "Laterne", &[("movie", "11")])]);
    for odd in ["{\"results\": {\"bind", "<html>Busy</html>", "{\"error\": {\"code\": \"maxlag\"}}"] {
        let ask = ask();
        let netflix = service(&ask, "netflix");
        let web = Web { answers: vec![("query.wikidata.org", odd.into())], ..Web::default() };
        assert!(on(&web, &ask, &netflix, Wanted::first(Kind::Movie)).is_err(), "{odd}");
        let web = Web::with(vec![("query.wikidata.org", good.clone())]);
        assert_eq!(names(&on(&web, &ask, &netflix, Wanted::first(Kind::Movie)).unwrap()), ["Laterne"], "{odd}");
        // And what there was before is better than it.
        grow_older(&ask, 20);
        let web = Web { answers: vec![("query.wikidata.org", odd.into())], ..Web::default() };
        assert_eq!(names(&on(&web, &ask, &netflix, Wanted::first(Kind::Movie)).unwrap()), ["Laterne"], "{odd}");
    }
}

#[test]
fn names_are_found_however_their_accents_are_written() {
    let shogun = json!([{ "show": a_show(8, "Shōgun", json!({})) }]);
    let web = Web::with(vec![
        ("search/shows", shogun),
        ("srsearch", json!({ "query": { "search": [] } })),
        ("query.wikidata.org", rows(vec![])),
    ]);
    assert_eq!(names(&find(&web, &ask(), "shogun").unwrap()), ["Shōgun"]);
    // A mark that is a character of its own is part of its word; the search's own signs are not.
    find(&web, &ask(), "Poke\u{301}mon \"a\"|b हिन्दी").unwrap();
    let asked = web.asked().into_iter().rfind(|url| url.contains("srsearch")).unwrap();
    assert!(asked.contains(&crate::http::url_encode("Poke\u{301}mon a b हिन्दी haswbstatement")), "{asked}");
    // Nothing for adults only, which TVmaze has a name for.
    let web = Web { answers: web.answers.clone(), ..Web::default() };
    let mut adult = web;
    adult.answers[0].1 = json!([{ "show": a_show(8, "Shōgun", json!({ "genres": ["Adult"] })) }]).to_string();
    assert!(find(&adult, &ask(), "shogun").unwrap().titles.is_empty());
}

#[test]
fn two_items_with_one_number_are_each_known_by_their_own() {
    // (The other one need not be on the same list.)
    let list = rows(vec![
        row("Q30", "Laterne", &[("show", "30"), ("othershow", "Q31"), ("imdb", "tt30")]),
        row("Q32", "Kerze", &[("show", "32"), ("othermovie", "Q9")]),
    ]);
    let web = Web::with(vec![("query.wikidata.org", list)]);
    let page = on(&web, &ask(), &service(&ask(), "netflix"), Wanted::first(Kind::Show)).unwrap();
    let ids: Vec<String> = page.titles.iter().map(|title| title.id.to_string()).collect();
    assert_eq!(ids, ["show:Q30", "show:32"]);
    let asked = queries(&web);
    assert!(asked[0].contains("OPTIONAL { ?os wdt:P4983 ?s FILTER(?os != ?i) }"), "{asked:?}");
    assert!(asked[0].contains("OPTIONAL { ?om wdt:P4947 ?m FILTER(?om != ?i) }"), "{asked:?}");
}

#[test]
fn a_title_that_shares_its_number_keeps_its_own_page_and_its_own_services() {
    let mut web = movie_of_the_night();
    web.answers.splice(0..0, the_open_web().answers);
    let two = json!({ "query": { "search": [{ "title": "Q30" }, { "title": "Q31" }] } });
    web.answers.insert(0, ("haswbstatement%3AP4983%3D30", two.to_string()));
    let ways = |id: &str| json!({ "streamingOptions": { "de": [ a_way(its_service(id, id), "subscription", "https://www.netflix.com/title/1", json!({})) ] } });
    web.answers.insert(0, ("/v4/shows/tv/30?", its_title("tv/30", "The other", ways("prime")).to_string()));
    web.answers.insert(0, ("/v4/shows/tt30?", its_title("tv/30", "The Lantern", ways("netflix")).to_string()));
    let own = TitleId::parse("show:Q30").unwrap();
    let page = details(&web, &with_key(), own).unwrap().unwrap();
    assert_eq!((page.title.id, page.title.ids.tmdb), (own, None), "it can be opened again");
    let on: Vec<&str> = page.offers.iter().map(|offer| offer.service.as_str()).collect();
    assert_eq!(on, ["netflix"], "not where the other one is");
    // With the number to itself, that is what it goes by.
    let alone = json!({ "query": { "search": [{ "title": "Q30" }] } });
    web.answers.insert(0, ("haswbstatement%3AP4983%3D30", alone.to_string()));
    let page = details(&web, &ask(), own).unwrap().unwrap();
    assert_eq!(page.title.id.to_string(), "show:30");
}

#[test]
fn a_search_shows_a_show_that_shares_its_number_once() {
    let hits = json!({ "query": { "search": [{ "title": "Q30" }] } });
    let known =
        rows(vec![row("Q30", "Laterne", &[("show", "30"), ("othershow", "Q31"), ("maze", "5"), ("imdb", "tt5")])]);
    let shows = json!([{ "score": 0.9, "show": a_show(5, "Laterne", json!({})) }]);
    let web = Web::with(vec![("srsearch", hits), ("query.wikidata.org", known), ("search/shows", shows)]);
    let page = find(&web, &ask(), "laterne").unwrap();
    let ids: Vec<String> = page.titles.iter().map(|title| title.id.to_string()).collect();
    assert_eq!(ids, ["show:Q30"]);
    assert!(page.titles[0].poster.is_some());
}

#[test]
fn a_wrong_id_at_imdb_does_not_bring_another_shows_page() {
    // Found by the id at IMDb: called otherwise, of another time, with another id at TheTVDB.
    let other = json!({ "premiered": "1994-01-01", "externals": { "thetvdb": 1, "imdb": "tt30" } });
    let page = |name: &str, more: Value| {
        let mut item = an_item();
        item["entities"]["Q30"]["claims"]["P8600"] = json!([]);
        let mut web = the_open_web();
        web.answers.insert(0, ("ids=Q30&", item.to_string()));
        web.answers.insert(0, ("lookup/shows?imdb=tt30", a_show(77, name, more).to_string()));
        details(&web, &ask(), TitleId::parse("show:30").unwrap()).unwrap().unwrap()
    };
    let wrong = page("Harbour Nights", other.clone());
    assert_eq!((wrong.title.poster, wrong.title.score, wrong.title.ids.tvmaze), (None, None, None));
    assert!(!wrong.from.iter().any(|(name, _)| name == "TVmaze"));
    assert!(page("The Lantern", other).title.poster.is_some(), "by its English name");
    let year = page("Harbour Nights", json!({})).title.year.unwrap();
    let of_then = json!({ "premiered": format!("{}-12-31", year - 1), "externals": null });
    assert!(page("El farol", of_then).title.poster.is_some(), "by its time");
}

#[test]
fn a_page_names_the_service_its_list_had_it_on() {
    let mut item = an_item();
    let claims = &mut item["entities"]["Q30"]["claims"];
    claims["P449"] = json!([points_to("Q27903045"), points_to("Q1")]);
    claims["P1874"] = json!([]);
    claims["P9751"] = json!([]);
    let mut web = the_open_web();
    web.answers.insert(0, ("ids=Q30&", item.to_string()));
    let on_starz = json!({ "webChannel": null, "network": { "name": "Starz" } });
    web.answers.insert(0, ("api.tvmaze.com/shows/5", a_show(5, "The Lantern", on_starz).to_string()));
    let page = details(&web, &ask(), TitleId::parse("show:30").unwrap()).unwrap().unwrap();
    let on: Vec<&str> = page.offers.iter().map(|offer| offer.service.as_str()).collect();
    assert_eq!(on, ["paramount-plus", "starz"]);
}

#[test]
fn a_pages_name_is_the_one_its_list_had() {
    let mut item = an_item();
    item["entities"]["Q30"]["labels"] = json!({ "pt": { "value": "A Lanterna" }, "pt-br": { "value": "O Lampião" } });
    let mut web = the_open_web();
    web.answers.insert(0, ("ids=Q30&", item.to_string()));
    let name = |language: &str| {
        let ask = Ask { language: language.into(), ..ask() };
        details(&web, &ask, TitleId::parse("show:30").unwrap()).unwrap().unwrap().title.name
    };
    assert_eq!((name("pt-BR"), name("pt")), ("O Lampião".to_string(), "A Lanterna".to_string()));
    let of_the_item = |url: &String| url.contains("ids=Q30&") && url.contains("languages=pt-br%7Cpt%7Cen%7Cmul");
    assert!(web.asked().iter().any(of_the_item), "{:?}", web.asked());
    assert!(!web.asked().iter().any(|url| url.contains("pt-brwiki")));
}

#[test]
fn what_is_for_adults_is_so_on_its_page_and_beside_another_too() {
    let mut item = an_item();
    item["entities"]["Q30"]["claims"]["P31"] = json!([points_to("Q599558")]);
    let mut web = the_open_web();
    web.answers.insert(0, ("ids=Q30&", item.to_string()));
    let id = TitleId::parse("show:30").unwrap();
    assert_eq!(details(&web, &ask(), id).unwrap().unwrap().title.min_age, Some(18));
    assert!(details(&web, &Ask { policy: family(Some(16)), ..ask() }, id).unwrap().is_none());
    // And among those like another.
    let rated = |item: &str, name: &str, by: &str| {
        row(item, name, &[("movie", &item[1..]), ("german", &format!("http://www.wikidata.org/entity/{by}"))])
    };
    let list = rows(vec![rated("Q7", "Leise", "Q20644795"), rated("Q8", "Laut", "Q20644798")]);
    web.answers.insert(0, ("query.wikidata.org", list.to_string()));
    let like = title(Kind::Show, "Die Laterne", 2016, Ids { wikidata: Some("Q30".into()), ..Ids::default() });
    let names = |policy: Policy| {
        let all = open::similar(&web, &Ask { policy, ..ask() }, &like).unwrap();
        all.into_iter().map(|title| title.name).collect::<Vec<_>>()
    };
    assert_eq!(names(Policy::default()), ["Leise", "Laut"]);
    assert_eq!(names(family(Some(12))), ["Leise"]);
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
    assert!(!page.here && page.offers.iter().all(|offer| offer.deals.is_empty()));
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

/// Its answers as they are written. [After the examples it publishes, read on 2026-12-29:
/// the shape is theirs, the titles, people and prices are made up.]
fn its_service(id: &str, name: &str) -> Value {
    let logo = |ground: &str| format!("https://media.movieofthenight.com/services/{id}/logo-{ground}.svg");
    json!({ "id": id, "name": name, "homePage": format!("https://{id}.example/"), "themeColorCode": "#E50914",
            "imageSet": { "lightThemeImage": logo("light-theme"), "darkThemeImage": logo("dark-theme"), "whiteImage": logo("white") } })
}

fn in_country(id: &str, name: &str, ways: &[&str]) -> Value {
    let mut service = its_service(id, name);
    let has = |way: &str| ways.contains(&way);
    service["streamingOptionTypes"] = json!({ "addon": has("addon"), "buy": has("buy"), "rent": has("rent"),
        "free": has("free"), "subscription": has("subscription") });
    service["addons"] = json!([]);
    service
}

fn a_way(service: Value, how: &str, link: &str, more: Value) -> Value {
    let mut way = json!({ "service": service, "type": how, "link": link, "quality": "hd",
        "audios": [{ "language": "deu" }], "subtitles": [{ "closedCaptions": false, "locale": { "language": "deu" } }],
        "expiresSoon": false, "availableSince": 1729176599 });
    for (key, value) in more.as_object().unwrap() {
        way[key] = value.clone();
    }
    way
}

fn a_price(amount: &str) -> Value {
    json!({ "price": { "amount": amount, "currency": "EUR", "formatted": format!("{amount} EUR") } })
}

fn its_title(id: &str, name: &str, more: Value) -> Value {
    let pictures = |what: &str, all: [u32; 3]| -> Value {
        let one = |wide: u32| {
            (format!("w{wide}"), json!(format!("https://cdn.movieofthenight.com/show/1/{what}/{wide}.jpg?Expires=1844942522&Signature=a~b-c__&Key-Pair-Id=K1")))
        };
        Value::Object(all.into_iter().map(one).collect())
    };
    let kind = if id.starts_with("movie/") { "movie" } else { "series" };
    let mut show = json!({
        "itemType": "show", "showType": kind, "id": "82", "imdbId": "tt0000011", "tmdbId": id, "title": name,
        "overview": "A lantern goes out.", "originalTitle": name, "genres": [{ "id": "drama", "name": "Drama" }],
        "cast": ["Ben Reed"], "rating": 78,
        "imageSet": { "verticalPoster": pictures("poster", [240, 360, 480]), "horizontalPoster": pictures("wide", [360, 720, 1080]),
                      "horizontalBackdrop": pictures("backdrop", [360, 720, 1080]) },
        "streamingOptions": {} });
    if kind == "movie" {
        show["releaseYear"] = json!(1997);
        show["runtime"] = json!(118);
        show["directors"] = json!(["Ada Moss"]);
    } else {
        show["firstAirYear"] = json!(2016);
        show["seasonCount"] = json!(3);
        show["episodeCount"] = json!(24);
        show["creators"] = json!(["Cara Holt"]);
    }
    for (key, value) in more.as_object().unwrap() {
        show[key] = value.clone();
    }
    show
}

fn the_lantern() -> Value {
    let (prime, apple) = (|| its_service("prime", "Prime Video"), || its_service("apple", "Apple TV"));
    let here = json!([
        a_way(apple(), "buy", "https://tv.apple.com/de/movie/x/umc.1", a_price("12.99")),
        a_way(prime(), "rent", "https://www.amazon.de/gp/video/detail/A1", a_price("4.99")),
        a_way(prime(), "rent", "https://www.amazon.de/gp/video/detail/A1", a_price("3.99")),
        a_way(prime(), "addon", "https://www.amazon.de/gp/video/detail/A1", json!({ "addon": its_service("mubi", "MUBI") })),
        a_way(prime(), "subscription", "https://www.amazon.de/gp/video/detail/A1", json!({ "expiresOn": 1893455940 })),
        a_way(its_service("joyn", "Joyn"), "free", "javascript:alert(1)", json!({})),
        a_way(prime(), "smell", "https://www.amazon.de/", json!({})),
        { "type": 5 },
    ]);
    let elsewhere =
        json!([a_way(its_service("hulu", "Hulu"), "subscription", "https://www.hulu.com/movie/x", json!({}))]);
    its_title("movie/11", "The Lantern", json!({ "streamingOptions": { "de": here, "us": elsewhere } }))
}

fn movie_of_the_night() -> Web {
    let country = json!({ "countryCode": "de", "name": "Germany", "services": [
        in_country("netflix", "Netflix", &["subscription"]),
        in_country("prime", "Prime Video", &["addon", "buy", "rent", "free", "subscription"]),
        in_country("joyn", "Joyn", &["free"]),
        in_country("../x", "Not one", &["free"]),
    ] });
    let list = |titles: Value, next: Option<&str>| {
        let mut list = json!({ "shows": titles, "hasMore": next.is_some() });
        if let Some(next) = next {
            list["nextCursor"] = json!(next);
        }
        list
    };
    let first = json!([
        its_title("movie/11", "The Lantern", json!({})),
        its_title("movie/12", "Seldom Seen", json!({ "imdbId": "", "rating": 0, "imageSet": { "verticalPoster": { "w360": "https://elsewhere.example/x.jpg" } } })),
        its_title("tv/30", "Not a movie", json!({})),
        { "title": 7 },
    ]);
    let second = json!([its_title("movie/13", "The Candle", json!({ "imdbId": "tt0000013" }))]);
    let known = rows(vec![
        row(
            "Q11",
            "Die Laterne",
            &[
                ("movie", "11"),
                ("iDescription", "Film von Ada Moss (1997)"),
                ("german", "http://www.wikidata.org/entity/Q20644796"),
            ],
        ),
        row("Q13", "Die Kerze", &[("movie", "13"), ("german", "http://www.wikidata.org/entity/Q20644797")]),
    ]);
    Web::with(vec![
        ("/v4/countries/de", country),
        ("cursor=2546%3A80", list(second, None)),
        ("/v4/shows/search/filters", list(first, Some("2546:80"))),
        ("/v4/shows/search/title", json!([its_title("movie/11", "The Lantern", json!({}))])),
        ("/v4/shows/", the_lantern()),
        ("/v4/genres", json!([])),
        ("query.wikidata.org", known),
        ("srsearch", json!({ "query": { "search": [{ "title": "Q11" }, { "title": "Q13" }] } })),
        ("search/shows", json!([])),
    ])
}

fn of_the_api(web: &Web) -> Vec<String> {
    web.asked().into_iter().filter(|url| url.contains("movieofthenight")).collect()
}

#[test]
fn with_a_key_the_services_are_those_of_the_country() {
    let web = movie_of_the_night();
    let all = services(&web, &with_key());
    let seen: Vec<_> = all.iter().map(|s| (s.id.as_str(), s.name.as_str())).collect();
    // The country's own first, then YouTube, which is in no country's list there. (Hulu is
    // known here, and is not in Germany.)
    assert_eq!(
        seen,
        [
            ("netflix", "Netflix"),
            ("prime-video", "Prime Video"),
            ("joyn", "Joyn"),
            ("youtube", "YouTube"),
            ("wikimedia-commons", "Wikimedia Commons"),
            ("blender-studio", "Blender Studio")
        ]
    );
    assert!(all.is_sorted_by_key(|service| service.order));
    assert_eq!(all[2].plugin(), "watch:joyn");
    let logo = all[0].logo.clone().unwrap();
    assert_eq!(logo.on_dark, "https://media.movieofthenight.com/services/netflix/logo-dark-theme.svg");
    assert!(all[0].offers(Paid::Included) && !all[0].offers(Paid::RentOrBuy), "Netflix sells nothing by the piece");
    assert!(all[1].offers(Paid::RentOrBuy));
    assert!(all[3].there.is_none() && !all[3].offers(Paid::RentOrBuy));
    // Asked once a week.
    let ask = with_key();
    services(&web, &ask);
    services(&web, &ask);
    assert_eq!(web.asked().len(), 2);
    // A key that is not taken leaves what is known without one.
    let down = Web { refuses: Some(401), ..Web::default() };
    assert_eq!(services(&down, &with_key()), open::services("DE"));
}

#[test]
fn with_a_key_a_service_shows_what_it_has_here() {
    let web = movie_of_the_night();
    let ask = Ask { language: "en".into(), ..with_key() };
    let prime = services(&web, &ask).remove(1);
    let page = on(&web, &ask, &prime, Wanted::first(Kind::Movie)).unwrap();
    assert_eq!(names(&page), ["The Lantern", "Seldom Seen"]);
    assert!(page.here && page.more && page.note.is_none());
    let first = &page.titles[0];
    assert_eq!((first.id.to_string().as_str(), first.year), ("movie:11", Some(1997)));
    assert!(first.poster.as_deref().unwrap().contains("/poster/360.jpg?Expires="));
    assert_eq!(first.score, Some(Score { of_100: 78, from: Rater::MovieOfTheNight }));
    let second = &page.titles[1];
    assert_eq!((second.score, second.poster.clone(), second.ids.imdb.clone()), (None, None, None));
    let asked = of_the_api(&web).pop().unwrap();
    for part in [
        "country=de&",
        "catalogs=prime.subscription%2Cprime.free%2Cprime.addon&",
        "show_type=movie",
        "output_language=en",
    ] {
        assert!(asked.contains(part), "{part} in {asked}");
    }
    assert!(!web.asked().iter().any(|url| url.contains("wikidata")), "there is nothing it could add");
    let wanted = Wanted { paid: Paid::RentOrBuy, sort: Sort::Newest, ..Wanted::first(Kind::Show) };
    on(&web, &ask, &prime, wanted).unwrap();
    let asked = of_the_api(&web).pop().unwrap();
    assert!(asked.contains("prime.rent%2Cprime.buy&show_type=series"), "{asked}");
    assert!(asked.contains("order_by=release_date&order_direction=desc"), "{asked}");
    // What it does not have in any way costs no question.
    let before = web.asked().len();
    let netflix = services(&web, &ask).remove(0);
    let none = on(&web, &ask, &netflix, Wanted { paid: Paid::RentOrBuy, ..Wanted::first(Kind::Movie) }).unwrap();
    assert!(none.titles.is_empty() && none.here && web.asked().len() == before);
    // One remembered from before there was a key is looked up.
    let old = Service { there: None, ..prime };
    assert!(on(&web, &ask, &old, Wanted::first(Kind::Movie)).unwrap().here);
}

#[test]
fn a_long_list_with_a_key_goes_on_where_the_last_page_ended() {
    let web = movie_of_the_night();
    let ask = Ask { language: "en".into(), ..with_key() };
    let netflix = services(&web, &ask).remove(0);
    let page = |page: u32| on(&web, &ask, &netflix, Wanted { page, ..Wanted::first(Kind::Movie) }).unwrap();
    page(1);
    let before = web.asked().len();
    let second = page(2);
    assert_eq!((names(&second), second.more, second.page), (vec!["The Candle"], false, 2));
    assert_eq!(web.asked().len(), before + 1, "the first page is kept: a question saved");
    let third = page(3);
    assert!(third.titles.is_empty() && !third.more);
    assert_eq!(web.asked().len(), before + 1);
}

#[test]
fn a_language_it_does_not_have_gets_its_names_from_wikidata() {
    let web = movie_of_the_night();
    let ask = with_key(); // (German)
    let netflix = services(&web, &ask).remove(0);
    let page = on(&web, &ask, &netflix, Wanted::first(Kind::Movie)).unwrap();
    assert_eq!(names(&page), ["Die Laterne", "Seldom Seen"], "in English where there is no other");
    assert_eq!(page.titles[0].about, "Film von Ada Moss (1997)");
    assert_eq!(page.titles[0].ids.wikidata.as_deref(), Some("Q11"));
    let asked = queries(&web).pop().unwrap();
    assert!(asked.contains("VALUES ?number { \"11\" \"12\" } ?i wdt:P4947 ?number"), "{asked}");
    for (language, spoken) in [("es-MX", "es"), ("fr", "fr"), ("tr", "tr"), ("ja", "en")] {
        on(&web, &Ask { language: language.into(), ..with_key() }, &netflix, Wanted::first(Kind::Movie)).unwrap();
        let asked = of_the_api(&web).pop().unwrap();
        assert!(asked.contains(&format!("output_language={spoken}&")), "{language}: {asked}");
    }
}

#[test]
fn family_mode_goes_by_wikidatas_ratings_with_a_key() {
    let web = movie_of_the_night();
    let kids = Ask { policy: family(Some(12)), language: "en".into(), ..with_key() };
    let netflix = services(&web, &kids).remove(0);
    let page = |page: u32| on(&web, &kids, &netflix, Wanted { page, ..Wanted::first(Kind::Movie) }).unwrap();
    let (first, second) = (page(1), page(2));
    // FSK 12 is let in. What nobody rated is not, nor what is for sixteen.
    assert_eq!((names(&first), first.left_out), (vec!["The Lantern"], 1));
    assert_eq!((names(&second), second.left_out), (vec![], 1));
    assert_eq!(names(&find(&web, &kids, "lantern").unwrap()), ["The Lantern"]);
    // Not knowing for want of an answer is said, not taken for "nobody rated it".
    let web = Web {
        answers: movie_of_the_night().answers.into_iter().filter(|(part, _)| *part != "query.wikidata.org").collect(),
        ..Web::default()
    };
    let kids = Ask { cache: folder(), ..kids };
    assert!(on(&web, &kids, &netflix, Wanted::first(Kind::Movie)).is_err());
    assert!(details(&web, &kids, TitleId::parse("movie:11").unwrap()).is_err());
}

#[test]
fn an_old_answer_is_told_as_one() {
    let (web, ask) = (movie_of_the_night(), Ask { language: "en".into(), ..with_key() });
    let prime = services(&web, &ask).remove(1);
    let id = TitleId::parse("movie:11").unwrap();
    let look = || {
        let page = on(&web, &ask, &prime, Wanted::first(Kind::Movie)).unwrap();
        (page, details(&web, &ask, id).unwrap().unwrap())
    };
    let (page, film) = look();
    assert!(page.note.is_none() && film.note.is_none());
    // Seven weeks later, and the month's questions are used up.
    grow_older(&ask, 50);
    web.fail("movieofthenight", 429);
    let (page, film) = look();
    assert_eq!(names(&page), ["The Lantern", "Seldom Seen"]);
    for note in [page.note, film.note] {
        assert!(note.unwrap().summary.contains("may have changed"));
    }
}

#[test]
fn what_has_left_a_service_is_not_offered_there() {
    let gone = json!({ "streamingOptions": { "de": [
        a_way(its_service("prime", "Prime Video"), "subscription", "https://www.amazon.de/a", json!({ "expiresOn": 1600000000 })),
        a_way(its_service("prime", "Prime Video"), "rent", "https://www.amazon.de/a", a_price("3.99")),
        a_way(its_service("mubi", "MUBI"), "subscription", "https://mubi.com/a", json!({ "expiresOn": 1600000000 })),
    ] } });
    let mut web = movie_of_the_night();
    web.answers.insert(0, ("/v4/shows/movie/11", its_title("movie/11", "The Lantern", gone).to_string()));
    let page = details(&web, &with_key(), TitleId::parse("movie:11").unwrap()).unwrap().unwrap();
    assert_eq!(page.offers.len(), 1);
    assert_eq!(page.offers[0].deals.iter().map(|deal| deal.how).collect::<Vec<_>>(), [How::Rent]);
}

#[test]
fn a_later_page_is_not_another_lists() {
    let (web, ask) = (movie_of_the_night(), Ask { language: "en".into(), ..with_key() });
    let netflix = services(&web, &ask).remove(0);
    on(&web, &ask, &netflix, Wanted::first(Kind::Movie)).unwrap();
    web.fail("cursor=", 429);
    let later = on(&web, &ask, &netflix, Wanted { page: 2, ..Wanted::first(Kind::Movie) });
    assert!(later.unwrap_err().to_string().contains("reached its limit"));
    assert!(!web.asked().iter().any(|url| url.contains("query.wikidata.org")));
}

#[test]
fn a_list_that_began_without_the_key_goes_on_without_it() {
    let film = |n: usize| row(&format!("Q{}", n + 1), &format!("Film {n}"), &[("movie", &(n + 1).to_string())]);
    let (mut web, ask) = (movie_of_the_night(), with_key());
    web.answers.insert(0, ("query.wikidata.org", rows((0..50).map(film).collect()).to_string()));
    let netflix = services(&web, &ask).remove(0);
    let theirs = on(&web, &ask, &netflix, Wanted::first(Kind::Movie)).unwrap();
    assert_eq!(theirs.guide, Guide::Streaming);
    let ask = Ask { cache: folder(), ..ask };
    web.fail("api.movieofthenight.com", 429);
    let first = on(&web, &ask, &netflix, Wanted::first(Kind::Movie)).unwrap();
    assert!(first.guide == Guide::Open && first.more && first.note.is_some());
    // (Also when the key helps again in between.)
    for part in ["api.movieofthenight.com", "nothing"] {
        web.fail(part, 429);
        let wanted = Wanted { page: 2, guide: Some(first.guide), ..Wanted::first(Kind::Movie) };
        assert_eq!(on(&web, &ask, &netflix, wanted).unwrap().titles.len(), 10);
    }
}

#[test]
fn a_title_whose_number_is_not_known_there_is_asked_for_by_its_id_at_imdb() {
    let offers = |number: &str| {
        let mut web = the_open_web();
        let ways = json!({ "tmdbId": number, "streamingOptions": { "de": [
            a_way(its_service("prime", "Prime Video"), "subscription", "https://www.amazon.de/x", json!({})) ] } });
        web.answers.insert(0, ("/v4/shows/tt30?", its_title("tv/30", "The Lantern", ways).to_string()));
        let page = details(&web, &with_key(), TitleId::parse("show:30").unwrap()).unwrap().unwrap();
        page.offers.iter().any(|offer| offer.service == "prime-video")
    };
    assert!(offers("") && offers("tv/30"));
    assert!(!offers("tv/99"), "that is another show");
}

#[test]
fn an_item_with_two_numbers_is_the_one_it_was_opened_by() {
    let mut item = an_item();
    item["entities"]["Q30"]["claims"]["P4983"] = json!([claim("77", "normal"), claim("30", "normal")]);
    let mut web = the_open_web();
    web.answers.insert(0, ("ids=Q30&", item.to_string()));
    web.answers.insert(0, ("/v4/shows/tv/30?", its_title("tv/30", "The Lantern", json!({})).to_string()));
    let page = details(&web, &with_key(), TitleId::parse("show:30").unwrap()).unwrap().unwrap();
    assert_eq!(page.title.id.to_string(), "show:30");
    let asked = of_the_api(&web);
    assert!(asked.iter().all(|url| !url.contains("tv/77")) && !asked.is_empty(), "{asked:?}");
}

#[test]
fn an_answer_that_is_none_is_not_kept_with_a_key_either() {
    let (mut web, ask) = (movie_of_the_night(), with_key());
    let netflix = services(&web, &ask).remove(0);
    let good = std::mem::take(&mut web.answers);
    web.answers = vec![("/shows/search/filters", r#"{"error": "busy"}"#.to_string())];
    assert!(on(&web, &ask, &netflix, Wanted::first(Kind::Movie)).is_err());
    web.answers = good;
    assert_eq!(on(&web, &ask, &netflix, Wanted::first(Kind::Movie)).unwrap().guide, Guide::Streaming);
}

#[test]
fn a_search_with_a_key_says_what_did_not_answer() {
    let (web, ask) = (movie_of_the_night(), with_key());
    web.fail("api.movieofthenight.com", 429);
    assert!(find(&web, &ask, "kerze").unwrap().note.is_some());
    // The key's list did not answer and the others know nothing of the name.
    let nothing = json!({ "query": { "search": [] } });
    let web = Web::with(vec![("srsearch", nothing), ("search/shows", json!([]))]);
    web.fail("api.movieofthenight.com", 429);
    let ask = Ask { cache: folder(), ..ask };
    assert!(find(&web, &ask, "kerze").is_err());
    // Both answered, but TVmaze did not.
    let web = movie_of_the_night();
    web.fail("search/shows", 503);
    let page = find(&web, &Ask { cache: folder(), ..ask }, "kerze").unwrap();
    assert!(page.note.is_some() && !page.titles.is_empty());
}

#[test]
fn family_mode_says_what_it_left_out_whether_tvmaze_answers_or_not() {
    let hits = json!({ "query": { "search": [{ "title": "Q20" }] } });
    let web = Web::with(vec![
        ("srsearch", hits),
        ("query.wikidata.org", rows(vec![row("Q20", "Lampe", &[("movie", "20")])])),
    ]);
    let page = find(&web, &Ask { policy: family(None), ..ask() }, "lampe").unwrap();
    assert_eq!((page.titles.len(), page.left_out, page.note), (0, 1, None));
}

#[test]
fn a_number_two_items_have_is_for_the_older_of_the_two() {
    let two = rows(vec![
        row("Q11", "Die Laterne", &[("movie", "11"), ("german", "http://www.wikidata.org/entity/Q20644794")]),
        row("Q12", "Die Laterne (Schnitt)", &[("movie", "11"), ("german", "http://www.wikidata.org/entity/Q20644798")]),
    ]);
    let mut web = movie_of_the_night();
    web.answers.insert(0, ("query.wikidata.org", two.to_string()));
    let page = |policy: Policy| {
        let ask = Ask { policy, ..with_key() };
        let netflix = services(&web, &ask).remove(0);
        on(&web, &ask, &netflix, Wanted::first(Kind::Movie)).unwrap()
    };
    assert_eq!(page(Policy::default()).titles[0].min_age, Some(18));
    assert!(page(family(Some(6))).titles.is_empty());
}

#[test]
fn a_title_is_asked_for_by_the_number_it_was_opened_by() {
    // Its item has another film's id at IMDb.
    let mut web = the_open_web();
    let other = its_title(
        "tv/99",
        "Another",
        json!({ "streamingOptions": { "de": [
        a_way(its_service("prime", "Prime Video"), "subscription", "https://www.amazon.de/x", json!({})) ] } }),
    );
    web.answers.insert(0, ("/v4/shows/tt30?", other.to_string()));
    let page = details(&web, &with_key(), TitleId::parse("show:30").unwrap()).unwrap().unwrap();
    assert!(!page.offers.iter().any(|offer| offer.service == "prime-video"), "{:?}", page.offers);
}

#[test]
fn a_search_with_a_key_has_the_names_of_both() {
    let web = movie_of_the_night();
    let page = find(&web, &with_key(), "kerze").unwrap();
    assert_eq!(names(&page), ["Die Laterne", "Die Kerze"]);
    assert!(page.titles[0].poster.is_some(), "one that both have, once, with its picture");
    let page = find(&web, &with_key(), "Die Kerze").unwrap();
    assert_eq!(names(&page), ["Die Kerze", "Die Laterne"]);
    assert_eq!(page.note, None);
}

#[test]
fn a_page_with_a_key_says_who_has_it_here_and_how() {
    let web = movie_of_the_night();
    let page = details(&web, &with_key(), TitleId::parse("movie:11").unwrap()).unwrap().unwrap();
    let offers: Vec<_> = page
        .offers
        .iter()
        .map(|offer| {
            let deals: Vec<_> = offer
                .deals
                .iter()
                .map(|deal| (deal.how, deal.price.as_ref().map(|(amount, _)| amount.as_str())))
                .collect();
            (offer.service.as_str(), offer.channel.as_deref(), deals)
        })
        .collect();
    assert_eq!(
        offers,
        [
            ("prime-video", None, vec![(How::Subscription, None), (How::Rent, Some("3.99"))]),
            ("joyn", None, vec![(How::Free, None)]),
            ("prime-video", Some("MUBI"), vec![(How::Channel, None)]),
            ("apple-tv", None, vec![(How::Buy, Some("12.99"))]),
        ]
    );
    assert_eq!(page.offers[0].deals[0].until, Some(1893455940));
    assert_eq!(page.offers[0].name, "Prime Video");
    assert!(page.here && page.note.is_none());
    assert_eq!((page.by, page.minutes), (vec!["Ada Moss".to_string()], Some(118)));
    assert!(page.title.poster.unwrap().contains("/poster/480.jpg"));
    assert!(page.title.backdrop.unwrap().contains("/backdrop/1080.jpg"));
    assert!(page.from.iter().any(|(name, _)| name == "Movie of the Night"));
    let asked = of_the_api(&web);
    assert!(asked[0].contains("/v4/shows/movie/11?country=de&series_granularity=show"), "{asked:?}");
}

#[test]
fn what_both_know_of_a_title_is_one_page() {
    let mut web = the_open_web();
    let known = its_title(
        "tv/30",
        "The Lantern",
        json!({ "streamingOptions": { "de": [
        a_way(its_service("prime", "Prime Video"), "subscription", "https://www.amazon.de/gp/video/detail/B2", json!({})) ] } }),
    );
    web.answers.insert(0, ("/v4/shows/tv/30?", known.to_string()));
    let page = details(&web, &with_key(), TitleId::parse("show:30").unwrap()).unwrap().unwrap();
    // The name and the words in the person's language; who has it, and the picture, theirs.
    assert_eq!((page.title.name.as_str(), page.title.about.as_str()), ("Die Laterne", "Die Laterne ist eine Serie."));
    assert_eq!((page.title.min_age, page.seasons, page.episodes), (Some(13), Some(3), Some(42)));
    // Netflix and Hulu, where it was once or is elsewhere, do not have it here.
    assert_eq!(page.offers.iter().map(|offer| offer.service.as_str()).collect::<Vec<_>>(), ["prime-video"]);
    assert!(page.here && page.offers_page.is_none());
    assert!(page.title.poster.unwrap().starts_with("https://cdn.movieofthenight.com/"));
}

#[test]
fn a_movie_is_not_taken_for_the_show_with_its_id() {
    let mut web = the_open_web();
    web.answers.insert(0, ("/v4/shows/tv/30?", the_lantern().to_string()));
    let page = details(&web, &with_key(), TitleId::parse("show:30").unwrap()).unwrap().unwrap();
    assert_eq!(page.offers.iter().map(|offer| offer.service.as_str()).collect::<Vec<_>>()[0], "netflix");
    assert!(!page.here && page.minutes == Some(90) && page.seasons.is_none());
}

#[test]
fn where_the_key_does_not_help_the_rest_is_shown_with_the_reason() {
    // The month's questions are used up.
    struct UsedUp(Web, u16);
    impl Http for UsedUp {
        fn get(&self, url: &str) -> Result<String> {
            self.0.get(url)
        }
        fn get_with_key(&self, url: &str, _: &str, _: &str) -> Result<String> {
            Err(Error::Status { code: self.1, url: url.into() })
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
    for (code, reason) in [(429, "reached its limit"), (401, "didn't accept your key")] {
        let web = UsedUp(the_open_web(), code);
        let page = details(&web, &with_key(), TitleId::parse("show:30").unwrap()).unwrap().unwrap();
        assert!(!page.here && page.offers.len() == 3);
        assert!(page.note.unwrap().summary.contains(reason));
        let web = UsedUp(movie_of_the_night(), code);
        let netflix = service(&ask(), "netflix");
        let page = on(&web, &with_key(), &netflix, Wanted::first(Kind::Movie)).unwrap();
        assert!(!page.here && !page.titles.is_empty());
        assert!(page.note.unwrap().summary.contains(reason));
        assert!(find(&web, &with_key(), "kerze").unwrap().note.unwrap().summary.contains(reason));
        // Where nothing is known without a key either, the reason is all there is.
        let joyn = Service {
            id: "joyn".into(),
            there: Some(services::There { id: "joyn".into(), how: vec![How::Free] }),
            ..netflix
        };
        assert!(on(&web, &with_key(), &joyn, Wanted::first(Kind::Movie)).is_err());
    }
}

#[test]
fn the_key_is_never_written_down_nor_told() {
    let web = movie_of_the_night();
    let ask = Ask { key: format!(" {KEY}\n"), ..ask() };
    let netflix = services(&web, &ask).remove(0);
    on(&web, &ask, &netflix, Wanted::first(Kind::Movie)).unwrap();
    assert!(!web.asked().iter().any(|url| url.contains(KEY)), "it goes in a header");
    let keys = web.keys.lock().unwrap().clone();
    assert!(!keys.is_empty() && keys.iter().all(|(header, key)| header == "X-API-Key" && key == KEY), "{keys:?}");
    let kept: Vec<_> = std::fs::read_dir(&ask.cache).unwrap().flatten().collect();
    assert!(kept.len() >= 3);
    for file in kept {
        assert!(!std::fs::read_to_string(file.path()).unwrap().contains(KEY));
    }
    assert!(!format!("{ask:?}").contains(KEY));
    for code in [401, 404, 429, 500] {
        let down = Web { refuses: Some(code), ..Web::default() };
        let ask = Ask { cache: folder(), ..ask.clone() };
        let e = streaming::services(&down, &ask).unwrap_err();
        assert!(!format!("{e} {e:?} {:?}", e.told("")).contains(KEY), "{code}: {e:?}");
    }
    assert!(streaming::check(&web, KEY).is_ok());
    let down = Web { refuses: Some(401), ..Web::default() };
    let e = streaming::check(&down, KEY).unwrap_err();
    assert!(e.to_string().contains("didn't accept your key"), "{e}");
}

#[test]
fn what_is_no_key_is_not_sent_anywhere() {
    let web = movie_of_the_night();
    for wrong in ["hunter2", "two words are not a key", "a-key-with-a\r\nHeader: of-its-own", "schlüssel-schlüssel"] {
        assert!(!streaming::looks_like_a_key(wrong), "{wrong}");
        assert!(streaming::check(&web, wrong).is_err());
        assert!(streaming::services(&web, &Ask { key: wrong.into(), ..ask() }).is_err());
    }
    assert!(web.asked().is_empty());
    assert_eq!(ask().guide(), Guide::Open);
    assert_eq!(Ask { key: "  ".into(), ..ask() }.guide(), Guide::Open);
    assert_eq!(with_key().guide(), Guide::Streaming);
}

#[test]
fn a_title_opens_at_its_own_page_else_in_the_search_else_at_the_front() {
    use links::Leads;
    let web = the_open_web();
    let mut page = details(&web, &ask(), TitleId::parse("show:30").unwrap()).unwrap().unwrap();
    page.title.name = "Licht & Schatten".into();
    let offer = |service: &str, url: Option<&str>| Offer {
        service: service.into(),
        name: String::new(),
        channel: None,
        logo: None,
        deals: vec![],
        url: url.map(str::to_string),
    };
    let way = |offer: Offer, page: &Details| {
        let way = links::way(&offer, page).unwrap();
        (way.leads, way.url)
    };
    let theirs = "https://www.netflix.com/title/1";
    assert_eq!(way(offer("netflix", Some(theirs)), &page), (Leads::Title, theirs.into()), "their word for it first");
    assert_eq!(way(offer("netflix", None), &page), (Leads::Title, "https://www.netflix.com/title/80057281".into()));
    assert_eq!(
        way(offer("tubi", None), &page),
        (Leads::Search, "https://tubitv.com/search/Licht%20%26%20Schatten".into())
    );
    assert_eq!(way(offer("hulu", None), &page), (Leads::Front, "https://www.hulu.com/".into()));
    assert!(!way(offer("youtube", None), &page).1.contains("sp="));
    // A service nobody here knows, whose address was none to open.
    let nowhere = Details { offers_page: None, ..page.clone() };
    assert_eq!(links::way(&offer("joyn", None), &nowhere), None);
    // On YouTube a movie is looked for among its movies.
    page.title.id.kind = Kind::Movie;
    let (leads, url) = way(offer("youtube", None), &page);
    assert!(leads == Leads::Search && url.ends_with("&sp=EgIQBA%253D%253D"), "{url}");
}

#[test]
fn a_guides_words_are_there_to_show() {
    let said = |guide: Guide| {
        credits(guide).iter().map(|(words, link)| format!("{words} {link}")).collect::<Vec<_>>().join(" ")
    };
    // Word for word: its terms have it so, with the link.
    assert!(said(Guide::Streaming).contains(
        "metadata and images are provided by Streaming Availability API by Movie of the Night. https://www.movieofthenight.com/about/api"));
    for name in ["Wikidata", "TVmaze", "Wikipedia"] {
        assert!(said(Guide::Open).contains(name) && said(Guide::Streaming).contains(name), "{name}");
    }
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

/// A server that has the same page for every question, however often it is asked.
#[test]
fn a_server_that_repeats_itself_is_not_read_for_ever() {
    let film = |n: usize| json!({ "Name": "x", "Id": format!("i{n}"), "Type": "Movie" });
    let web = Web::with(vec![("/Items?", json!({ "Items": (0..500).map(film).collect::<Vec<_>>() }))]);
    assert_eq!(shelf::read(&web, &server(Software::Jellyfin)).unwrap().items.len(), 500);
    assert_eq!(web.asked().len(), 2);
    let film = |n: usize| json!({ "ratingKey": n.to_string(), "title": "x" });
    let sections: Vec<Value> = (1..6).map(|n| json!({ "key": n.to_string(), "type": "movie" })).collect();
    let web = Web::with(vec![
        ("/all?", json!({ "MediaContainer": { "Metadata": (0..500).map(film).collect::<Vec<_>>() } })),
        ("/library/sections?", json!({ "MediaContainer": { "Directory": sections } })),
    ]);
    assert_eq!(shelf::read(&web, &server(Software::Plex)).unwrap().items.len(), 500);
    assert_eq!(web.asked().len(), 7, "a second page of the first section, and none of the others'");
    assert!(web.asked()[2].contains("X-Plex-Container-Start=500&"));
}

#[test]
fn a_plex_library_is_read_with_its_other_ids() {
    // [As Plex 1.43.6 answered on 2026-12-29, shortened; the names are others.]
    let sections = json!({ "MediaContainer": { "size": 3, "Directory": [
        { "type": "movie", "title": "No key" }, { "key": "../9", "type": "movie", "title": "An odd one" },
        { "key": "1", "type": "movie", "title": "Filme" }, { "key": "2", "type": "show", "title": "Serien" },
        { "key": "3", "type": "artist", "title": "Musik" } ] } });
    let movies = json!({ "MediaContainer": { "size": 2, "Metadata": [
        { "ratingKey": "3", "type": "movie", "title": "Laterne", "year": 1997, "contentRating": "de/12",
          "guid": "plex://movie/5d77", "Guid": [{ "id": "imdb://tt0000011" }, { "id": "tmdb://11" }, { "id": "tvdb://9413" }] },
        { "ratingKey": 5, "type": "movie" }, { "ratingKey": "../a5", "type": "movie", "title": "An odd one" },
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
    // The key is in a header, and stays out of addresses and of what is told.
    assert!(!web.asked().iter().any(|url| url.contains("s3cretT0ken")));
    let keys = web.keys.lock().unwrap().clone();
    assert!(keys.len() == 3 && keys.iter().all(|(header, key)| header == "X-Plex-Token" && key == "s3cretT0ken"));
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

// ---- The front page, the watchlist and what is switched off

fn item(name: &str, kind: Kind, ids: Ids, min_age: Option<u8>) -> shelf::Item {
    let key = format!("k{name}");
    shelf::Item { key, kind, name: name.into(), year: Some(2016), ids, episodes: None, min_age, poster: None }
}

fn theirs(items: Vec<shelf::Item>) -> front::Theirs {
    let (software, server) = (Software::Jellyfin, server(Software::Jellyfin));
    let shelf = Shelf {
        software,
        server: server.id,
        user: server.user,
        name: "Keller".into(),
        address: server.address,
        items,
        read: 0,
    };
    front::Theirs { shelves: vec![shelf], ..front::Theirs::default() }
}

fn keys(rows: &[front::Row]) -> Vec<String> {
    rows.iter().map(front::Row::key).collect()
}

#[test]
fn the_front_page_begins_with_what_is_the_persons_own() {
    let ask = ask();
    let services = open::services("DE");
    let rows = |theirs: &front::Theirs, only: Option<Kind>| keys(&front::rows(&ask, &services, theirs, only));
    let nothing = rows(&front::Theirs::default(), None);
    // (Shows first: without a key movies have no pictures.)
    assert_eq!(nothing[..4], ["today", "netflix-show", "netflix-movie", "prime-video-show"]);
    assert_eq!(nothing.last().unwrap(), "blender-studio-movie", "what is free has its row, however many come before");
    assert_eq!(nothing.iter().filter(|key| key.ends_with("-show")).count(), 6);
    let mut mine = theirs(vec![item("Laterne", Kind::Show, tmdb_id(30), None)]);
    mine.watchlist = vec![front::Marked { title: title(Kind::Movie, "Kerze", 2020, tmdb_id(13)), since: 1 }];
    assert_eq!(rows(&mine, None)[..3], ["marked", "own", "today"]);
    // One kind alone: neither the other's rows, nor a row of the person's with nothing of it.
    let movies = rows(&mine, Some(Kind::Movie));
    assert!(movies[0] == "marked-movie" && movies[1..].iter().all(|key| key.ends_with("-movie")), "{movies:?}");
    // A service that is switched off makes room for the next.
    mine.choices.off = vec!["watch:netflix".into(), "server:jellyfin".into()];
    let rows = rows(&mine, None);
    assert!(!rows.iter().any(|key| key.starts_with("netflix") || key == "own"), "{rows:?}");
    assert_eq!(rows.iter().filter(|key| key.ends_with("-show")).count(), 6);
    let keyed = front::rows(&with_key(), &services, &front::Theirs::default(), None);
    assert_eq!(keys(&keyed)[1..3], ["netflix-movie", "netflix-show"]);
}

#[test]
fn family_mode_leaves_the_persons_own_out_by_the_same_rule() {
    let kids = Ask { policy: family(Some(12)), ..ask() };
    let mut mine = theirs(vec![
        item("Laterne", Kind::Movie, tmdb_id(1), Some(6)),
        item("Kerze", Kind::Movie, tmdb_id(2), Some(16)),
        item("Docht", Kind::Movie, tmdb_id(3), None),
    ]);
    mine.watchlist = vec![front::Marked { title: title(Kind::Movie, "Kerze", 2020, tmdb_id(2)), since: 1 }];
    let web = Web::default();
    let row = |ask: &Ask, row: front::Row| {
        let cards = row.read(&web, ask, &mine, 0).unwrap().cards;
        cards.into_iter().map(|card| card.name).collect::<Vec<_>>()
    };
    assert_eq!(row(&kids, front::Row::Own(None)), ["Laterne"]);
    assert!(row(&kids, front::Row::Marked(None)).is_empty());
    assert_eq!(row(&kids, front::Row::OwnFound("e".into())), ["Laterne"]);
    assert_eq!(row(&ask(), front::Row::OwnFound("KÉRZE".into())), ["Kerze"]);
    let rows = keys(&front::rows(&kids, &open::services("DE"), &mine, None));
    assert_eq!(rows[..2], ["own", "netflix-show"], "neither a row with nothing in it, nor one nobody rated");
}

#[test]
fn a_card_says_what_the_person_has_and_means_to_watch() {
    let list = rows(vec![
        row("Q30", "Die Laterne", &[("show", "30"), ("imdb", "tt30")]),
        row("Q32", "Kerze", &[("show", "32")]),
    ]);
    let web = Web::with(vec![("query.wikidata.org", list)]);
    let imdb = Ids { imdb: Some("tt30".into()), ..Ids::default() };
    let mut mine = theirs(vec![item("The Lantern", Kind::Show, imdb, None)]);
    mine.watchlist = vec![front::Marked { title: title(Kind::Show, "Kerze", 2020, tmdb_id(32)), since: 1 }];
    let netflix = front::Row::On(Box::new(service(&ask(), "netflix")), Kind::Show);
    let shown = netflix.read(&web, &ask(), &mine, 0).unwrap();
    let said: Vec<_> = shown.cards.iter().map(|card| (card.name.as_str(), card.own, card.marked)).collect();
    assert_eq!(said, [("Die Laterne", true, false), ("Kerze", false, true)]);
    assert!(!shown.here && shown.cards[0].without_picture.is_some());
    // What is on the server opens its page here, and at the server where nobody knows it.
    let named = front::Theirs {
        choices: mine.choices.clone(),
        ..theirs(vec![
            item("The Lantern", Kind::Show, tmdb_id(30), None),
            item("Our holidays", Kind::Movie, Ids::default(), None),
        ])
    };
    let own = front::Row::Own(None).read(&web, &ask(), &named, 0).unwrap().cards;
    assert_eq!(own[0].opens, front::Opens::Page(TitleId::parse("show:30").unwrap()));
    assert!(matches!(&own[1].opens, front::Opens::Own(at) if at.contains("/web/#/details?id=")), "{:?}", own[1].opens);
    // Switched off, the server is not looked in.
    mine.choices.off.push("server:jellyfin".into());
    assert!(!netflix.read(&web, &ask(), &mine, 0).unwrap().cards[0].own);
}

#[test]
fn a_titles_page_has_the_persons_own_first_and_no_service_that_is_switched_off() {
    let web = the_open_web();
    let id = TitleId::parse("show:30").unwrap();
    let mut mine = theirs(vec![item("The Lantern", Kind::Show, tmdb_id(30), None)]);
    let page = front::page(&web, &ask(), &mine, id).unwrap().unwrap();
    assert_eq!((page.own.len(), page.own[0].server.as_str(), page.marked), (1, "Keller", false));
    let on =
        |page: &front::TitlePage| page.details.offers.iter().map(|offer| offer.service.clone()).collect::<Vec<_>>();
    assert!(on(&page).contains(&"netflix".to_string()) && page.switched_off.is_empty());
    mine.choices.off = vec!["watch:netflix".into(), "server:jellyfin".into()];
    mine.watchlist = vec![front::Marked { title: page.details.title.clone(), since: 1 }];
    let page = front::page(&web, &ask(), &mine, id).unwrap().unwrap();
    assert!(page.own.is_empty() && page.marked && !on(&page).contains(&"netflix".to_string()));
    assert_eq!(page.switched_off, ["Netflix"]);
}

/// The internet is away, and the films in the house are not.
#[test]
fn an_own_title_has_a_page_when_nobody_answers() {
    let mine = theirs(vec![item("The Lantern", Kind::Show, tmdb_id(30), Some(12))]);
    let page = front::at_once(&mine, TitleId::parse("show:30").unwrap(), None).unwrap();
    assert_eq!((page.details.title.name.as_str(), page.own.len()), ("The Lantern", 1));
    // One only a list told of begins with what its card has, and with where to look for it.
    let other = TitleId::parse("show:31").unwrap();
    assert!(front::at_once(&mine, other, None).is_none());
    let card =
        front::Card { min_age: Some(12), ..front::Card::of(title(Kind::Show, "Kerze", 2020, tmdb_id(31)), &mine) };
    let page = front::at_once(&mine, other, card.title()).unwrap();
    assert_eq!((page.details.title.name.as_str(), page.details.title.min_age), ("Kerze", Some(12)));
    assert_eq!(page.details.title.ids, tmdb_id(31));
}

#[test]
fn what_is_marked_and_switched_off_is_kept_for_every_app() {
    let folder = folder();
    let files = front::Files::beside(&folder.join("demo-library.json"), &folder);
    assert_eq!(files.watchlist, folder.join("demo-watchlist.json"), "a demonstration's is its own");
    let files = front::Files::beside(&folder.join("library.json"), &folder);
    let (laterne, kerze) =
        (title(Kind::Show, "Laterne", 2016, tmdb_id(30)), title(Kind::Movie, "Kerze", 2020, tmdb_id(30)));
    front::mark(&files.watchlist, &laterne, true).unwrap();
    front::mark(&files.watchlist, &kerze, true).unwrap();
    let all = front::mark(&files.watchlist, &laterne, true).unwrap();
    let names = |all: &[front::Marked]| all.iter().map(|marked| marked.title.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&all), ["Kerze", "Laterne"], "the last first, and each once");
    // The same show, as it is known once there is a key.
    let known = Title { ids: Ids { imdb: Some("tt30".into()), ..tmdb_id(30) }, ..laterne.clone() };
    front::mark(&files.watchlist, &known, false).unwrap();
    assert_eq!(names(&front::watchlist(&files.watchlist).unwrap()), ["Kerze"]);
    let of_tvmaze = Ids { tvmaze: Some(5), imdb: Some("tt30".into()), ..Ids::default() };
    front::mark(&files.watchlist, &title(Kind::Show, "The Lantern", 2016, of_tvmaze), true).unwrap();
    assert_eq!(names(&front::mark(&files.watchlist, &known, true).unwrap()), ["The Lantern", "Kerze"]);
    front::mark(&files.watchlist, &known, false).unwrap();

    front::Choices::switch(&files.choices, "watch:netflix", false).unwrap();
    front::Choices::switch(&files.choices, "watch:netflix", false).unwrap();
    let choices = front::Choices::switch(&files.choices, "watch:hulu", false).unwrap();
    assert_eq!(choices.off, ["watch:netflix", "watch:hulu"]);
    front::Choices::switch(&files.choices, "watch:netflix", true).unwrap();
    let choices = front::Choices::open(&files.choices).unwrap();
    assert!(choices.has("watch:netflix") && !choices.has("watch:hulu"));
    // One that cannot be read is not written over.
    std::fs::write(&files.watchlist, "[{").unwrap();
    assert!(front::watchlist(&files.watchlist).is_err() && front::mark(&files.watchlist, &kerze, true).is_err());
    assert_eq!(std::fs::read_to_string(&files.watchlist).unwrap(), "[{");
}

/// As two apps, or two presses in one, may do at the same moment.
#[test]
fn marks_set_at_once_are_all_kept() {
    let file = folder().join("watchlist.json");
    std::thread::scope(|scope| {
        for number in 1..=12 {
            let file = &file;
            scope.spawn(move || front::mark(file, &title(Kind::Movie, "Kerze", 2020, tmdb_id(number)), true).unwrap());
        }
    });
    assert_eq!(front::watchlist(&file).unwrap().len(), 12);
}

#[test]
fn a_new_episode_is_on_a_service_that_is_switched_on() {
    let aired = |id: u64, name: &str, on: &str| json!({ "name": "Glut", "season": 2, "number": 3, "_embedded": { "show": a_show(id, name, json!({ "webChannel": { "name": on } })) } });
    let web = Web::with(vec![("schedule/web", json!([aired(5, "Laterne", "Netflix"), aired(6, "Kerze", "Hulu")]))]);
    let mut mine = front::Theirs::default();
    let cards = front::Row::Today.read(&web, &ask(), &mine, 0).unwrap().cards;
    let fresh = cards[0].episode.as_ref().unwrap();
    assert_eq!((cards.len(), fresh.season, fresh.number, fresh.on.as_str()), (2, 2, Some(3), "Netflix"));
    mine.choices.off = vec!["watch:netflix".into()];
    let cards = front::Row::Today.read(&web, &ask(), &mine, 0).unwrap().cards;
    assert_eq!(cards.iter().map(|card| card.name.as_str()).collect::<Vec<_>>(), ["Kerze"]);
}

/// Whoever has more movies than a row holds sees their shows in it all the same, and what is
/// on their second server.
#[test]
fn a_large_library_does_not_push_the_rest_out_of_the_row() {
    let movies = (1..=80).map(|n| item(&format!("Movie {n}"), Kind::Movie, tmdb_id(n), None));
    let shows = (1..=3).map(|n| item(&format!("Show {n}"), Kind::Show, tmdb_id(100 + n), None));
    let mut mine = theirs(movies.chain(shows).collect());
    // (Of the same software: what tells them apart is which server it is.)
    let second = theirs(vec![item("Elsewhere", Kind::Movie, tmdb_id(200), None)]);
    mine.shelves.extend(second.shelves.into_iter().map(|shelf| Shelf { server: "another".into(), ..shelf }));
    let row = |only: Option<Kind>| front::Row::Own(only).read(&Web::default(), &ask(), &mine, 0).unwrap();
    let names = |shown: &front::Shown| shown.cards.iter().map(|card| card.name.clone()).collect::<Vec<_>>();
    let all = row(None);
    assert!(all.more && all.cards.len() == 60);
    assert_eq!(names(&all)[..4], ["Movie 1", "Show 1", "Elsewhere", "Movie 2"]);
    assert_eq!(names(&row(Some(Kind::Show))), ["Show 1", "Show 2", "Show 3"]);
    let both = [front::Row::Own(None).key(), front::Row::Own(Some(Kind::Show)).key()];
    assert_eq!(both, ["own", "own-show"]);
}

/// Nobody is asked for new episodes where no service is on that could have one.
#[test]
fn with_every_service_off_nobody_is_asked_for_new_episodes() {
    let services = open::services("DE");
    let mut mine = front::Theirs::default();
    mine.choices.off = services.iter().filter(|one| !one.is_free_for_everyone()).map(Service::plugin).collect();
    let rows = keys(&front::rows(&ask(), &services, &mine, None));
    assert!(!rows.is_empty() && !rows.contains(&"today".to_string()), "{rows:?}");
    mine.choices.off = services.iter().map(Service::plugin).collect();
    assert!(front::rows(&ask(), &services, &mine, None).is_empty());
}

/// What a search finds has the person's own before the rest, by every word that was typed.
#[test]
fn a_search_looks_on_the_persons_own_server_first() {
    let mine = theirs(vec![
        item("Die alte Laterne", Kind::Movie, tmdb_id(1), None),
        item("Die Laterne", Kind::Movie, tmdb_id(2), None),
    ]);
    assert_eq!(keys(&front::found(&ask(), &mine, " laterne   alte ")), ["own-found", "found"]);
    let row = &front::found(&ask(), &mine, " laterne   alte ")[0];
    let cards = row.read(&Web::default(), &ask(), &mine, 0).unwrap().cards;
    assert_eq!(cards.iter().map(|card| card.name.as_str()).collect::<Vec<_>>(), ["Die alte Laterne"]);
    assert_eq!(keys(&front::found(&ask(), &front::Theirs::default(), "laterne")), ["found"]);
    assert!(front::found(&ask(), &mine, "  ").is_empty());
}

/// Why a row is shorter than it would be, and that there is more, stays with it.
#[test]
fn a_row_says_what_its_list_said() {
    let web = movie_of_the_night();
    let row = front::Row::On(Box::new(service(&with_key(), "netflix")), Kind::Movie);
    let read = |web: &Web| row.read(web, &with_key(), &front::Theirs::default(), 0).unwrap();
    assert!(read(&web).more);
    web.fail("/v4/", 429);
    let shown = row.read(&web, &with_key(), &front::Theirs::default(), 0).unwrap();
    assert!(shown.note.unwrap().summary.contains("reached its limit") && !shown.here);
    let list = rows(vec![row_with_age("Q1", "Laterne", 1), row_with_age("Q2", "Kerze", 2)]);
    let web = Web::with(vec![("query.wikidata.org", list)]);
    let kids = Ask { policy: family(Some(12)), ..ask() };
    let shown = row.read(&web, &kids, &front::Theirs::default(), 0).unwrap();
    assert_eq!((shown.cards.len(), shown.left_out), (0, 2), "nobody rated them");
}

fn row_with_age(item: &str, name: &str, number: u64) -> Value {
    row(item, name, &[("movie", &number.to_string())])
}

/// After signing in or out, or a mark, what is on the screen is right without asking anybody.
#[test]
fn a_card_and_a_page_are_said_again_from_what_the_person_has_now() {
    let web = the_open_web();
    let id = TitleId::parse("show:30").unwrap();
    let nothing = front::Theirs::default();
    let mut mine =
        theirs(vec![item("Another name", Kind::Show, Ids { imdb: Some("tt30".into()), ..Ids::default() }, None)]);
    let mut page = front::page(&web, &ask(), &nothing, id).unwrap().unwrap();
    let ids = Ids { imdb: Some("tt30".into()), ..tmdb_id(30) };
    let mut card = front::Card::of(title(Kind::Show, "The Lantern", 2016, ids), &nothing);
    assert!(!card.own && page.own.is_empty());
    let before: Vec<String> = page.details.offers.iter().map(|offer| offer.service.clone()).collect();
    mine.watchlist = vec![front::Marked { title: page.details.title.clone(), since: 1 }];
    mine.choices.off = vec!["watch:netflix".into()];
    card.renew(&mine);
    page.renew(&mine);
    assert!(card.own && card.marked && page.own.len() == 1 && page.marked);
    assert_eq!(page.switched_off, ["Netflix"]);
    card.renew(&nothing);
    page.renew(&nothing);
    assert!(!card.own && !card.marked && page.own.is_empty() && !page.marked && page.switched_off.is_empty());
    let after: Vec<String> = page.details.offers.iter().map(|offer| offer.service.clone()).collect();
    assert_eq!(after, before, "in the order it had");
}

#[test]
fn a_picture_on_the_persons_own_server_is_known_by_its_address() {
    let mine = theirs(Vec::new());
    assert!(mine.at_home("http://192.168.1.10:8096/Items/1/Images/Primary").is_some());
    for other in ["http://192.168.1.10:80961/x", "https://static.tvmaze.com/1.jpg", ""] {
        assert!(mine.at_home(other).is_none(), "{other}");
    }
}

/// A title it does not know is asked for once, not each time its page is opened: every
/// question is one of the month's thousand.
#[test]
fn what_is_not_known_with_the_key_is_not_asked_for_again_at_once() {
    let (web, ask) = (the_open_web(), with_key());
    let id = TitleId::parse("show:30").unwrap();
    assert!(details(&web, &ask, id).unwrap().is_some());
    let first = of_the_api(&web).len();
    assert!(first > 0 && details(&web, &ask, id).unwrap().is_some());
    assert_eq!(of_the_api(&web).len(), first);
}

/// One entry of a search that is not as expected does not lose the others.
#[test]
fn a_search_with_a_key_does_not_lose_all_for_one() {
    let found = json!([{ "title": 7 }, its_title("movie/13", "Kerze", json!({ "showType": "movie" }))]);
    let web = Web::with(vec![("/shows/search/title", found)]);
    assert_eq!(names(&streaming::find(&web, &with_key(), "kerze").unwrap()), ["Kerze"]);
}
