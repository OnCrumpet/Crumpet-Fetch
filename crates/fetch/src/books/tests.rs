use super::shelf::{Item, Server, Shelf, Software};
use super::*;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

/// Answers by a part of the address, the first that fits, and remembers what it was asked:
/// the address, and what it was signed with or sent.
#[derive(Default)]
struct Web {
    answers: Vec<(&'static str, String)>,
    asked: Mutex<Vec<(String, String)>>,
}

impl Web {
    fn with(answers: Vec<(&'static str, String)>) -> Web {
        Web { answers, ..Web::default() }
    }

    fn answer(&self, url: &str, with: &str) -> Result<String> {
        self.asked.lock().unwrap().push((url.to_string(), with.to_string()));
        let found = self.answers.iter().find(|(part, _)| url.contains(part));
        found.map(|(_, said)| said.clone()).ok_or_else(|| Error::Network(format!("no connection to {url}")))
    }

    fn asked(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    fn urls(&self) -> Vec<String> {
        self.asked().into_iter().map(|(url, _)| url).collect()
    }
}

impl Http for Web {
    fn get(&self, url: &str) -> Result<String> {
        self.answer(url, "")
    }
    fn get_private(&self, url: &str) -> Result<String> {
        self.answer(url, "")
    }
    fn post_json(&self, url: &str, body: &str) -> Result<String> {
        self.answer(url, body)
    }
    fn post_signed(&self, url: &str, authorization: &str, _: &str) -> Result<String> {
        self.answer(url, authorization)
    }
    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        self.answer(url, authorization)
    }
    fn get_with_key(&self, url: &str, header: &str, key: &str) -> Result<String> {
        self.answer(url, &format!("{header}: {key}"))
    }
    fn get_signed_bytes(&self, url: &str, authorization: &str, _: &[&str], _: u64) -> Result<crate::http::Fetched> {
        self.answer(url, authorization).map(|text| (text.into_bytes(), Default::default()))
    }
    fn download(&self, url: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        use std::io::Write;
        let text = self.answer(url, "")?;
        let mut packed = flate2::write::GzEncoder::new(std::fs::File::create(dest)?, flate2::Compression::fast());
        packed.write_all(text.as_bytes())?;
        packed.finish()?;
        Ok(String::new())
    }
}

/// A folder of a test's own, gone after it, and what is asked with it.
struct Asks(Ask);

impl Asks {
    fn new() -> Asks {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let cache = std::env::temp_dir().join(format!("crumpet-books-{}-{number}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        std::fs::create_dir_all(&cache).unwrap();
        Asks(Ask { language: "en".into(), cache, ..Ask::default() })
    }

    /// Family mode, up to this age.
    fn family(mut self, up_to_age: Option<u8>) -> Asks {
        self.0.policy = Policy { family_mode: true, up_to_age, ..Policy::default() };
        self
    }

    fn speaking(mut self, language: &str) -> Asks {
        self.0.language = language.into();
        self
    }
}

impl std::ops::Deref for Asks {
    type Target = Ask;
    fn deref(&self) -> &Ask {
        &self.0
    }
}

impl Drop for Asks {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0.cache);
    }
}

fn names(page: &Page) -> Vec<&str> {
    page.titles.iter().map(|title| title.name.as_str()).collect()
}

fn id(text: &str) -> BookId {
    BookId::parse(text).unwrap()
}

// ---- Titles

#[test]
fn an_id_is_read_as_it_is_written_and_nothing_else_is_one() {
    for text in ["comic:mu-13015731700", "audiobook:lv-47", "book:ol-893414", "book:pg-84", "book:hc-1"] {
        assert_eq!(id(text).to_string(), text);
    }
    for text in ["", "comic:mu-", "comic:mu-0", "comic:mu-+5", "comic:mu--5", "comic:xx-5", "film:mu-5", "comic:mu-5/x"]
    {
        assert_eq!(BookId::parse(text), None, "{text}");
    }
}

#[test]
fn family_mode_leaves_out_what_is_for_older_people() {
    let of = |ask: &Asks| [None, Some(16), Some(18)].map(|age| ask.leaves_out(age));
    assert_eq!(of(&Asks::new()), [false, false, false]);
    assert_eq!(of(&Asks::new().family(None)), [false, true, true]);
    assert_eq!(of(&Asks::new().family(Some(16))), [false, false, true]);
    // Nobody says for whom most books are. For a small child, that is not enough.
    assert_eq!(of(&Asks::new().family(Some(9))), [true, true, true]);
}

#[test]
fn the_lists_that_come_with_fetch_can_be_read() {
    let ask = Asks::new();
    let books = openlibrary::popular(&ask, 1);
    assert!(books.titles.len() == 40 && books.more);
    assert!(books.titles.iter().all(|title| !title.name.is_empty() && !title.by.is_empty()));
    assert!(books.titles.iter().filter(|title| title.cover.is_some()).count() > 30);
    let heard = librivox::popular(&ask, 1);
    assert!(heard.titles.len() == 40 && heard.more);
    assert!(heard.titles.iter().filter(|title| title.cover.is_some()).count() > 30);
    // No page after the last.
    assert!(openlibrary::popular(&ask, 100_000).titles.is_empty());
    assert!(!openlibrary::popular(&ask, 100_000).more);
}

// ---- Open Library

/// "To Kill a Mockingbird", which stays among the most read.
const MOCKINGBIRD: &str = "book:ol-3140822";

fn wikidata_calls_it(name: &str) -> Web {
    let entity = json!({ "entities": { "Q212340": {
        "id": "Q212340",
        "labels": { "en": { "value": name } },
        "sitelinks": { "enwiki": { "title": "To Kill a Mockingbird" } },
    } } });
    Web::with(vec![
        ("list=search", json!({ "query": { "search": [{ "title": "Q212340" }] } }).to_string()),
        ("wbgetentities", entity.to_string()),
        ("wikipedia.org", json!({ "title": "To Kill a Mockingbird", "extract": "A novel by Harper Lee." }).to_string()),
    ])
}

#[test]
fn a_book_is_called_what_it_is_called_where_the_person_is() {
    let nowhere = Web::default();
    let german = openlibrary::find(&nowhere, &Asks::new().speaking("de"), "Wer die Nachtigall");
    assert_eq!(german.titles.first().map(|title| title.id), Some(id(MOCKINGBIRD)));
    assert!(german.titles[0].name.starts_with("Wer die Nachtigall"));
    // Found by any of its names, and shown under the person's own.
    let english = openlibrary::find(&nowhere, &Asks::new(), "Wer die Nachtigall");
    assert_eq!(names(&english).first(), Some(&"To Kill a Mockingbird"));
    let page = openlibrary::details(&nowhere, &Asks::new().speaking("de"), id(MOCKINGBIRD)).unwrap();
    assert!(page.title.name.starts_with("Wer die Nachtigall"));
    assert_eq!(page.also, ["To Kill a Mockingbird"]);
}

#[test]
fn what_is_said_of_another_book_is_not_said_of_this_one() {
    let told = |name: &str| {
        let found = openlibrary::details(&wikidata_calls_it(name), &Asks::new(), id(MOCKINGBIRD)).unwrap();
        (found.title.name, found.title.about, found.from.len())
    };
    let name = || "To Kill a Mockingbird".to_string();
    assert_eq!(told("To Kill a Mockingbird"), (name(), "A novel by Harper Lee.".to_string(), 1));
    assert_eq!(told("Go Set a Watchman"), (name(), String::new(), 0));
}

#[test]
fn the_most_read_books_have_none_for_adults_and_families_see_only_what_is_known_to_fit() {
    let every = |ask: &Asks| -> Vec<Option<u8>> {
        let pages = (1..).map(|page| openlibrary::popular(ask, page));
        pages.take_while(|page| !page.titles.is_empty()).flat_map(|page| page.titles).map(|t| t.min_age).collect()
    };
    let all = every(&Asks::new());
    assert!(all.len() > 3000 && all.iter().all(|age| age.is_none_or(|age| age < 18)));
    let family = every(&Asks::new().family(None));
    assert!(family.len() > 200 && family.iter().all(|age| age.is_some_and(|age| age < 16)));
}

// ---- MangaUpdates

fn series(number: u64, name: &str, genres: &[&str], votes: u32) -> Value {
    json!({ "record": {
        "series_id": number,
        "title": name,
        "url": "https://www.mangaupdates.com/series/x",
        "type": "Manhwa",
        "year": "2010",
        "bayesian_rating": 8.04,
        "rating_votes": votes,
        "genres": genres.iter().map(|genre| json!({ "genre": genre })).collect::<Vec<_>>(),
        "image": { "url": { "original": "https://cdn.mangaupdates.com/image/i1.jpg" } },
    } })
}

fn searched(all: Vec<Value>) -> Web {
    Web::with(vec![("/v1/series/search", json!({ "results": all }).to_string())])
}

#[test]
fn what_most_read_is_shown_with_its_score_and_whose_it_is() {
    let ask = Asks::new();
    let web = searched(vec![series(1, "Tower of God", &["Action"], 900), series(2, "By chance", &[], 3)]);
    let page = popular(&web, &ask, Kind::Comic, 1).unwrap();
    assert_eq!(names(&page), ["Tower of God"], "three votes put a series on a week's list by chance");
    let title = &page.titles[0];
    assert_eq!(title.score, Some(Score { of_100: 80, from: Place::MangaUpdates }));
    assert_eq!((title.form, title.year, title.min_age), (Form::Manhwa, Some(2010), None));
    let (_, body) = &web.asked()[0];
    assert!(body.contains("\"licensed\":\"yes\"") && body.contains("Lolicon"), "{body}");
}

#[test]
fn some_drawings_are_never_shown_whatever_was_chosen() {
    let ask = Asks::new();
    let mut fans = series(5, "By fans", &[], 90);
    fans["record"]["type"] = "Doujinshi".into();
    let web = searched(vec![
        series(1, "a", &["Lolicon"], 90),
        series(2, "b", &["Shotacon"], 90),
        series(3, "c", &["Hentai"], 90),
        series(4, "d", &["Adult"], 90),
        fans,
    ]);
    assert_eq!(names(&find(&web, &ask, Kind::Comic, "x").unwrap()), ["d"]);
    let page = find(&web, &Asks::new().family(None), Kind::Comic, "x").unwrap();
    assert_eq!((names(&page).len(), page.left_out), (0, 1));
    // Nor by its number.
    let record = series(1, "a", &["Hentai"], 90)["record"].to_string();
    let web = Web::with(vec![("/v1/series/1", record)]);
    assert!(details(&web, &ask, id("comic:mu-1")).is_err());
}

const TOWER: &str = "From WEBTOON:\nWhat do you desire? **Money** and wealth?\n\n**Official Translations:**\n\
    [English](http://www.webtoons.com/en/fantasy/tower-of-god/list?title_no=95), \
    [German](https://www.webtoons.com/de/fantasy/tower-of-god/list?title_no=2222), \
    [Scans](https://pirates.example.com/tower), [Fake](https://webtoons.com.example.org/en/a/b/list?title_no=1)\n\
    **Original:** [Naver](https://comic.naver.com/webtoon/list?titleId=183559)";

fn tower() -> Web {
    let mut one = series(95, "Tower of God", &["Action"], 900)["record"].clone();
    one["description"] = TOWER.into();
    one["status"] = "652 Chapters (Ongoing)\nS1: 80".into();
    one["authors"] = json!([{ "name": "SIU" }, { "name": "SIU" }]);
    one["associated"] = json!([{ "title": "Sin-ui Tap" }]);
    Web::with(vec![("/v1/series/95", one.to_string())])
}

#[test]
fn a_page_leads_only_to_official_places_and_the_persons_language_first() {
    let ask = Asks::new().speaking("de");
    let found = details(&tower(), &ask, id("comic:mu-95")).unwrap().unwrap();
    let ways: Vec<(&str, &str)> = found.ways.iter().map(|way| (way.name.as_str(), way.language.as_str())).collect();
    assert_eq!(ways, [("WEBTOON", "de"), ("WEBTOON", "en"), ("Naver Webtoon", "ko")]);
    assert!(found.ways.iter().all(|way| way.url.starts_with("https://")));
    assert_eq!(found.feed.as_deref(), Some("https://www.webtoons.com/de/fantasy/tower-of-god/rss?title_no=2222"));
    assert_eq!(found.title.about, "What do you desire? Money and wealth?");
    assert_eq!((found.title.by, found.status), (vec!["SIU".to_string()], "652 Chapters (Ongoing)".to_string()));
}

// ---- WEBTOON

/// [As WEBTOON's feed of Tower of God was on 2026-12-29, shortened.]
const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0"><channel><title><![CDATA[Tower of God]]></title>
<link>https://www.webtoons.com/en/fantasy/tower-of-god/list?title_no=95</link>
<description><![CDATA[What do you desire?]]></description>
<image><title><![CDATA[Picture]]></title></image>
<item><title><![CDATA[[Season 3] Ep. 234]]></title>
<link>https://www.webtoons.com/en/fantasy/tower-of-god/ep-234/viewer?title_no=95&amp;episode_no=652</link>
<description><![CDATA[<img src="https://swebtoon-phinf.pstatic.net/a.jpg"/>]]></description>
<pubDate>Mon, 17 Feb 2025 02:01:48 GMT</pubDate></item>
<item><title><![CDATA[[Season 3] Ep. 235]]></title>
<link>https://www.webtoons.com/en/fantasy/tower-of-god/ep-235/viewer?title_no=95&amp;episode_no=653</link>
<pubDate>Mon, 24 Feb 2025 02:01:48 GMT</pubDate></item>
<item><title>Elsewhere</title><link>https://example.com/x</link>
<pubDate>Mon, 24 Feb 2025 02:01:48 GMT</pubDate></item>
</channel></rss>"#;
const SERIES: &str = "https://www.webtoons.com/en/fantasy/tower-of-god/list?title_no=95";
const ITS_FEED: &str = "https://www.webtoons.com/en/fantasy/tower-of-god/rss?title_no=95";

#[test]
fn only_a_feed_of_webtoons_is_ever_asked_for() {
    assert_eq!(webtoon::feed_of(SERIES).as_deref(), Some(ITS_FEED));
    assert_eq!(webtoon::page_of(ITS_FEED).as_deref(), Some(SERIES));
    for not in [
        "http://www.webtoons.com/en/fantasy/tower-of-god/list?title_no=95",
        "https://www.webtoons.com.example.org/en/fantasy/tower-of-god/list?title_no=95",
        "https://ada@www.webtoons.com/en/fantasy/tower-of-god/list?title_no=95",
        "https://www.webtoons.com/en/fantasy/tower-of-god/viewer?title_no=95",
        "https://www.webtoons.com/en/../tower-of-god/list?title_no=95",
        "https://www.webtoons.com/en/fantasy/tower-of-god/list?title_no=95x",
        "https://www.webtoons.com/en/fantasy/tower-of-god/list",
        "https://www.webtoons.com/en/genres",
    ] {
        assert_eq!(webtoon::feed_of(not), None, "{not}");
        let web = Web::with(vec![("", FEED.into())]);
        assert!(webtoon::read(&web, &Asks::new(), not).is_err());
        assert!(web.urls().is_empty(), "{not}");
    }
}

#[test]
fn an_episode_is_its_name_its_day_and_a_link_and_no_picture() {
    let read = webtoon::parsed(FEED).unwrap();
    assert_eq!((read.name.as_str(), read.about.as_str()), ("Tower of God", "What do you desire?"));
    let names: Vec<&str> = read.episodes.iter().map(|episode| episode.name.as_str()).collect();
    assert_eq!(names, ["[Season 3] Ep. 235", "[Season 3] Ep. 234"], "the newest first, and only WEBTOON's own");
    assert_eq!(read.episodes[0].published, 1_740_362_508);
    assert!(read.episodes[0].url.ends_with("title_no=95&episode_no=653"));
    assert!(!format!("{read:?}").contains("pstatic"));
    assert!(webtoon::parsed("<html><title>Sorry</title></html>").is_err());
}

#[test]
fn a_followed_series_has_only_what_is_new_to_the_person() {
    let ask = Asks::new();
    let file = ask.cache.join("following.json");
    let one =
        |seen| following::Followed { feed: ITS_FEED.into(), name: "Tower of God".into(), cover: None, id: None, seen };
    following::follow(&file, one(1_740_000_000)).unwrap();
    following::follow(&file, one(0)).unwrap();
    let web = Web::with(vec![("/rss?title_no=95", FEED.into())]);
    let followed = following::all(&file).unwrap();
    assert_eq!(followed.len(), 1, "followed again, it is as it was");
    let (new, failed) = following::new(&web, &ask, &followed);
    assert_eq!((new.len(), new[0].episodes.len(), failed.len()), (1, 1, 0));
    following::seen(&file, ITS_FEED, new[0].episodes[0].published).unwrap();
    // (An older moment does not make them new again.)
    following::seen(&file, ITS_FEED, 5).unwrap();
    assert!(following::new(&web, &ask, &following::all(&file).unwrap()).0.is_empty());
    assert_eq!(web.urls(), [ITS_FEED], "asked once, and kept for three hours");
    // One that does not answer is named, not lost.
    let (_, failed) = following::new(&Web::default(), &Asks::new(), &followed);
    assert_eq!(failed, ["Tower of God"]);
    following::unfollow(&file, ITS_FEED).unwrap();
    assert!(following::all(&file).unwrap().is_empty());
}

#[test]
fn a_list_that_cannot_be_read_is_not_written_over() {
    let ask = Asks::new();
    let file = ask.cache.join("following.json");
    std::fs::write(&file, "[{ cut off").unwrap();
    let one = following::Followed { feed: ITS_FEED.into(), name: "x".into(), cover: None, id: None, seen: 0 };
    assert!(following::follow(&file, one).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "[{ cut off");
}

// ---- Project Gutenberg

/// [As its list was on 2026-12-29, shortened.]
const CATALOGUE: &str = "Text#,Type,Issued,Title,Language,Authors,Subjects,LoCC,Bookshelves\r\n\
    84,Text,1993-10-01,\"Frankenstein; or, the modern prometheus\",en,\"Shelley, Mary Wollstonecraft, 1797-1851\",x,PR,y\r\n\
    35,Text,2004-10-02,The Time Machine,en,\"Wells, H. G. (Herbert George), 1866-1946\",x,PR,y\r\n\
    22,Text,1991-01-01,\"Roget's \"\"Thesaurus\"\"\nof English\",en,\"Roget, Peter Mark, 1779-1869; Doe, Jane [Editor]\",x,P,y\r\n\
    9,Sound,1991-01-01,Moon Landing,en,NASA,x,P,y\r\n";

#[test]
fn gutenbergs_list_is_read_with_its_quotes_and_the_names_the_right_way_round() {
    let read = gutenberg::parsed(CATALOGUE);
    let of = |number: u64| read.iter().find(|book| book.0 == number).unwrap();
    assert_eq!(of(84).2, ["Mary Wollstonecraft Shelley"]);
    assert_eq!(of(35).2, ["H. G. Wells"]);
    assert_eq!((of(22).1.as_str(), of(22).2.len()), ("Roget's \"Thesaurus\" of English", 1), "an editor is no writer");
    assert_eq!(read.len(), 3, "a recording is not a book");
}

#[test]
fn a_free_book_is_opened_at_its_page_and_never_at_a_file() {
    let ask = Asks::new();
    let web = Web::with(vec![("pg_catalog.csv.gz", CATALOGUE.into())]);
    let found = gutenberg::find(&web, &ask, "time machine", 10).unwrap();
    assert_eq!((found.len(), found[0].name.as_str()), (1, "The Time Machine"));
    let page = details(&web, &ask, found[0].id).unwrap().unwrap();
    assert_eq!(page.ways[0].url, "https://www.gutenberg.org/ebooks/35");
    assert_eq!(web.urls().len(), 1, "the list is fetched once a month");
}

// ---- Hardcover

#[test]
fn hardcover_is_asked_only_with_the_persons_key_and_nothing_shows_it() {
    let web = Web::default();
    let ask = Asks::new();
    let _ = find(&web, &ask, Kind::Book, "dune");
    assert!(web.urls().iter().all(|url| !url.contains("hardcover")));
    let hit = json!({ "id": "7", "title": "Dune", "slug": "dune", "author_names": ["Frank Herbert"], "release_year": 1965,
        "rating": 4.3, "ratings_count": 5000, "image": { "url": "https://assets.hardcover.app/x.jpg" } });
    let few = json!({ "id": 8, "title": "Dune 2", "slug": "../x", "rating": 5.0, "ratings_count": 2,
        "image": { "url": "https://example.com/x.jpg" } });
    let said = json!({ "data": { "search": { "results": { "hits": [{ "document": hit }, { "document": few }] } } } });
    let web = Web::with(vec![("api.hardcover.app", said.to_string())]);
    let mut ask = Asks::new();
    ask.0.key = " Bearer s3cret ".into();
    let page = find(&web, &ask, Kind::Book, "dune").unwrap();
    assert_eq!(web.asked()[0].1, "Bearer s3cret");
    assert_eq!(page.titles[0].score, Some(Score { of_100: 86, from: Place::Hardcover }));
    assert!(page.titles[0].cover.is_some());
    assert_eq!((page.titles[1].score, &page.titles[1].cover), (None, &None), "two people, and a stranger's picture");
    assert!(!format!("{:?}", *ask).contains("s3cret"));
}

// ---- Catalogues

/// [Two entries as Calibre-Web and Kiwix wrote them on 2026-12-29, shortened, and a folder.]
const OPDS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:dc="http://purl.org/dc/terms/">
  <!-- <entry><title>Not there</title></entry> -->
  <link rel="search" href="/opds/osd" type="application/opensearchdescription+xml"/>
  <link type="application/atom+xml" rel="search" title="Search" href="/opds/search/{searchTerms}" />
  <link rel='next' href="/opds/new?offset=2&amp;x=1" type="application/atom+xml;profile=opds-catalog"/>
  <title>Calibre-Web</title>
  <entry>
    <title>Alice&#39;s Adventures &amp; more</title><id>urn:uuid:1</id>
    <author><name>Lewis Carroll</name></author><author><name>John Tenniel</name></author>
    <published>1865-01-01T00:00:00+00:00</published>
    <content type="xhtml"><div xmlns="http://www.w3.org/1999/xhtml"><p>&lt;p&gt;Down the <b>hole</b>.&lt;/p&gt;</p></div></content>
    <link rel="http://opds-spec.org/image/thumbnail" href="/opds/cover/4" type="image/jpeg"/>
    <link rel="http://opds-spec.org/acquisition" href="/opds/download/4/epub/" title="EPUB > 1" type="application/epub+zip"/>
  </entry>
  <entry>
    <id>urn:uuid:2</id><title>Projekt Euler</title><summary>Aufgaben</summary><dc:issued>2026-10-13T00:00:00Z</dc:issued>
    <language>deu</language>
    <link type="text/html" href="https://browse.library.kiwix.org/content/euler" />
    <link rel="http://opds-spec.org/acquisition/open-access" type="application/x-zim" href="https://download.kiwix.org/x.zim"/>
  </entry>
  <entry>
    <title>Authors</title><id>/opds/author</id>
    <link rel="subsection" href="author" type="application/atom+xml;profile=opds-catalog"/>
  </entry>
  <entry><title>Bad link</title><link rel="http://opds-spec.org/acquisition" href="javascript:alert(1)" type="application/epub+zip"/></entry>
</feed>"#;

#[test]
fn a_catalogue_is_read_with_its_titles_folders_and_next_page() {
    let feed = opds::parse(OPDS, "http://nas:8083/opds/new").unwrap();
    assert_eq!(feed.title, "Calibre-Web");
    assert_eq!(feed.next.as_deref(), Some("http://nas:8083/opds/new?offset=2&x=1"));
    assert_eq!(feed.search.as_deref(), Some("http://nas:8083/opds/search/{searchTerms}"));
    let [alice, euler, authors, bad] = feed.entries.as_slice() else { panic!("{:?}", feed.entries) };
    assert_eq!((alice.name.as_str(), alice.year), ("Alice's Adventures & more", Some(1865)));
    assert_eq!(alice.by, ["Lewis Carroll", "John Tenniel"]);
    assert_eq!(alice.about, "Down the hole.");
    assert_eq!(alice.kind(), Some(Kind::Book));
    assert_eq!(alice.files[0].url, "http://nas:8083/opds/download/4/epub/");
    assert_eq!(euler.page.as_deref(), Some("https://browse.library.kiwix.org/content/euler"));
    assert_eq!((euler.year, euler.language.as_str()), (Some(2026), "deu"));
    assert_eq!((authors.kind(), authors.inside.as_deref()), (None, Some("http://nas:8083/opds/author")));
    assert!(bad.files.is_empty());
    assert!(opds::parse("<html><body>Sign in</body></html>", "http://nas/").is_err());
}

/// Written by hand-made templates, these are not always as they should be.
#[test]
fn a_broken_catalogue_is_read_as_far_as_it_goes() {
    for text in [
        "<feed><entry><title>A & B</title></entry><entry><title>C</title>",
        "<feed></b><entry><title>A &amp; B</title></entry><entry><title>C</title></entry></feed>",
        "<a:feed><a:entry><a:title>A &#38; B</a:title></a:entry><a:entry><a:title>C<br></a:title></a:entry></a:feed>",
    ] {
        let feed = opds::parse(text, "http://nas/").unwrap();
        let names: Vec<&str> = feed.entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["A & B", "C"], "{text}");
    }
    // Neither how deep it goes nor where it stops is a reason to fall over.
    let _ = opds::parse(&format!("<feed>{}", "<a>".repeat(200_000)), "http://nas/");
    for end in 0..OPDS.len() {
        if OPDS.is_char_boundary(end) {
            let _ = opds::parse(&OPDS[..end], "http://nas/");
        }
    }
}

// ---- The person's own server

fn server(software: Software, address: &str, token: &str) -> Server {
    Server { software, name: "Keller".into(), address: address.into(), who: "ada".into(), token: token.into() }
}

fn lines(shelf: &Shelf) -> Vec<(Kind, &str, &str)> {
    shelf.items.iter().map(|item| (item.kind, item.name.as_str(), item.page.as_str())).collect()
}

#[test]
fn audiobookshelf_has_books_to_hear_and_to_read() {
    let entry = |id: &str, more: Value| {
        let mut media = json!({ "metadata": { "title": id, "authorName": "Neil Gaiman, Terry Pratchett", "publishedYear": "1990" } });
        media.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        json!({ "id": id, "media": media })
    };
    let all = json!({ "results": [
        entry("both", json!({ "numTracks": 3, "duration": 7260.5, "ebookFormat": "epub", "coverPath": "/metadata/x.jpg" })),
        entry("comic", json!({ "numTracks": 0, "duration": 0, "ebookFormat": "cbz" })),
        json!({ "id": "../x", "media": { "metadata": { "title": "Bad key" }, "numTracks": 1 } }),
        json!({ "id": 5 }),
    ] });
    let libraries =
        json!({ "libraries": [{ "id": "l1", "mediaType": "book" }, { "id": "l2", "mediaType": "podcast" }] });
    let web = Web::with(vec![("/libraries/l1/items", all.to_string()), ("/api/libraries", libraries.to_string())]);
    let shelf = shelf::read(&web, &server(Software::Audiobookshelf, "http://nas:13378", "never sent"), "k3y").unwrap();
    assert_eq!(
        lines(&shelf),
        [
            (Kind::Book, "both", "http://nas:13378/item/both"),
            (Kind::Audiobook, "both", "http://nas:13378/item/both"),
            (Kind::Comic, "comic", "http://nas:13378/item/comic"),
        ]
    );
    assert_eq!((shelf.items[1].minutes, shelf.items[0].minutes), (Some(121), None));
    assert_eq!(shelf.items[0].by, ["Neil Gaiman", "Terry Pratchett"]);
    assert_eq!(shelf.items[0].cover.as_deref(), Some("http://nas:13378/api/items/both/cover?width=400"));
    let asked = web.asked();
    assert!(asked.iter().all(|(url, signed)| signed == "Bearer k3y" && !url.contains("l2")));
}

#[test]
fn komgas_folders_of_books_are_books_and_its_comics_are_series() {
    let series = json!({ "last": true, "content": [
        { "id": "S1", "name": "Mary Shelley", "booksCount": 1, "metadata": { "title": "Mary Shelley", "ageRating": 16 } },
        { "id": "S2", "name": "Little Nemo", "booksCount": 2, "metadata": { "title": "Little Nemo (2)", "ageRating": null },
          "booksMetadata": { "authors": [{ "name": "Winsor McCay", "role": "writer" }, { "name": "Winsor McCay", "role": "penciller" }],
                             "releaseDate": "1905-01-01", "summary": "Dreams." } },
    ] });
    let books = json!({ "last": true, "content": [
        { "id": "B1", "seriesId": "S1", "media": { "mediaType": "application/epub+zip" },
          "metadata": { "title": "Frankenstein", "authors": [{ "name": "Mary Shelley", "role": "writer" }], "releaseDate": "1818-01-01" } },
        { "id": "B2", "seriesId": "S2", "media": { "mediaType": "application/zip" }, "metadata": { "title": "Vol. 1" } },
    ] });
    let web = Web::with(vec![("/api/v1/series", series.to_string()), ("/api/v1/books", books.to_string())]);
    let shelf = shelf::read(&web, &server(Software::Komga, "http://nas:25600", "k3y"), "k3y").unwrap();
    assert_eq!(
        lines(&shelf),
        [
            (Kind::Book, "Frankenstein", "http://nas:25600/book/B1"),
            (Kind::Comic, "Little Nemo (2)", "http://nas:25600/series/S2"),
        ]
    );
    assert_eq!((shelf.items[0].min_age, shelf.items[0].year), (Some(16), Some(1818)), "a book's age is its folder's");
    let nemo = &shelf.items[1];
    assert_eq!((nemo.parts, nemo.by.len(), nemo.about.as_str()), (Some(2), 1, "Dreams."));
    assert!(web.asked().iter().all(|(_, signed)| signed == "X-API-Key: k3y"));
    // Its folder's name finds it too.
    let title = Title { name: "Little Nemo".into(), ..plain_title("comic:mu-1") };
    assert_eq!(shelf.find(&title, &[]).len(), 1);
}

#[test]
fn kavitas_series_are_told_apart_by_what_their_files_are() {
    let library = |number: u32| {
        format!(
            "<entry><id>{number}</id><title>L{number}</title><link rel=\"subsection\" \
             type=\"application/atom+xml;kind=acquisition\" href=\"/api/opds/k3y/libraries/{number}\"/></entry>"
        )
    };
    let one = |number: u32, name: &str, format: &str| {
        format!(
            "<entry><id>{number}</id><title>{name}</title><summary>Format: {format}     Summary: Dreams.</summary>\
             <author><name>Ada</name></author>\
             <link rel=\"http://opds-spec.org/image\" href=\"/api/image/series-cover?seriesId=1&amp;apiKey=k3y\"/>\
             <link rel=\"subsection\" type=\"application/atom+xml\" href=\"/api/opds/k3y/series/{number}\"/></entry>"
        )
    };
    let next = "<link rel=\"next\" type=\"application/atom+xml\" href=\"/api/opds/k3y/libraries/1?pageNumber=2\"/>";
    let web = Web::with(vec![
        ("/libraries/1?pageNumber=2", format!("<feed>{}</feed>", one(8, "Akira", "Image"))),
        ("/libraries/1", format!("<feed>{next}{}</feed>", one(7, "Little Nemo", "Archive"))),
        ("/libraries/2", format!("<feed>{}</feed>", one(9, "Emma", "Epub"))),
        ("/libraries", format!("<feed>{}{}</feed>", library(1), library(2))),
    ]);
    let shelf = shelf::read(&web, &server(Software::Kavita, "http://nas:5000", "k3y"), "k3y").unwrap();
    assert_eq!(
        lines(&shelf),
        [
            (Kind::Comic, "Akira", "http://nas:5000/library/1/series/8"),
            (Kind::Book, "Emma", "http://nas:5000/library/2/series/9"),
            (Kind::Comic, "Little Nemo", "http://nas:5000/library/1/series/7"),
        ]
    );
    assert_eq!(shelf.items[1].about, "Dreams.");
    assert!(!format!("{shelf:?}").contains("k3y"), "the key is in none of what is kept");
}

fn book(number: u32, name: &str) -> String {
    format!(
        "<entry><id>u{number}</id><title>{name}</title><link rel=\"http://opds-spec.org/acquisition\" \
         href=\"/opds/download/{number}/epub/\" type=\"application/epub+zip\"/></entry>"
    )
}

fn folder(name: &str, to: &str) -> String {
    format!("<entry><id>{to}</id><title>{name}</title><link type=\"application/atom+xml\" href=\"{to}\"/></entry>")
}

#[test]
fn a_catalogues_newest_have_all_its_books_and_the_key_goes_nowhere_else() {
    let next = "<link rel=\"next\" href=\"/opds/new?offset=1\"/>";
    let away = "<link rel=\"next\" href=\"https://elsewhere.example.org/opds\"/>";
    let web = Web::with(vec![
        ("elsewhere.example.org", format!("<feed>{}</feed>", book(9, "Elsewhere"))),
        ("/opds/new?offset=1", format!("<feed>{away}{}</feed>", book(3, "Emma"))),
        ("/opds/new", format!("<feed>{next}{}</feed>", book(2, "Frankenstein"))),
        ("/opds", format!("<feed>{}{}</feed>", folder("Hot", "/opds/hot"), folder("Recently added", "/opds/new"))),
    ]);
    let shelf = shelf::read(&web, &server(Software::Catalogue, "http://nas:8083/opds", "Basic x"), "Basic x").unwrap();
    assert_eq!(lines(&shelf)[1], (Kind::Book, "Emma", "http://nas:8083/book/3"));
    let asked = web.asked();
    assert!(asked.iter().all(|(url, signed)| url.contains("elsewhere") == signed.is_empty()), "{asked:?}");
    assert!(asked.iter().all(|(url, _)| !url.contains("hot")));
}

#[test]
fn a_catalogue_without_such_a_list_is_gone_through_folder_by_folder_and_ends() {
    let web = Web::with(vec![
        // (A folder that leads back, and one that does not open.)
        ("/opds/a", format!("<feed>{}{}{}</feed>", folder("Up", "/opds"), folder("Gone", "/gone"), book(1, "Emma"))),
        ("/opds/b", format!("<feed>{}{}</feed>", folder("A", "/opds/a"), book(1, "Emma"))),
        ("/opds", format!("<feed>{}{}</feed>", folder("A", "/opds/a"), folder("B", "/opds/b"))),
    ]);
    let shelf = shelf::read(&web, &server(Software::Catalogue, "http://nas/opds", ""), "").unwrap();
    assert_eq!(shelf.items.len(), 1);
    assert_eq!(web.urls().len(), 4);
    // Of a library on the internet that asks for no sign-in, only the first pages.
    let shelf = shelf::read(&web, &server(Software::Catalogue, "https://free.example.org/opds", ""), "").unwrap();
    assert_eq!((shelf.items.len(), web.urls().len()), (0, 1));
}

#[test]
fn what_goes_wrong_at_a_server_is_told_without_its_key() {
    for software in Software::ALL {
        let e = shelf::read(&Web::default(), &server(software, "http://nas:5000", "s3cret"), "s3cret").unwrap_err();
        assert!(e.to_string().contains("Keller could not be reached"), "{e}");
        assert!(!format!("{e} {e:?}").contains("s3cret"));
    }
    assert!(!format!("{:?}", server(Software::Kavita, "http://nas:5000", "s3cret")).contains("s3cret"));
}

fn plain_title(number: &str) -> Title {
    Title {
        id: id(number),
        form: Form::Book,
        name: "Frankenstein".into(),
        by: Vec::new(),
        year: None,
        about: String::new(),
        cover: None,
        score: None,
        min_age: None,
    }
}

fn item(kind: Kind, name: &str, by: &[&str]) -> Item {
    Item {
        key: name.into(),
        kind,
        name: name.into(),
        also: None,
        by: by.iter().map(|by| by.to_string()).collect(),
        year: None,
        about: String::new(),
        parts: None,
        minutes: None,
        min_age: None,
        cover: None,
        page: String::new(),
    }
}

fn shelf_of(items: Vec<Item>) -> Shelf {
    let (address, who, name) = ("http://nas".into(), "ada".into(), "Keller".into());
    Shelf { software: Software::Komga, address, who, name, items, read: 0 }
}

#[test]
fn a_title_is_found_on_the_shelf_by_its_name_and_one_of_its_makers() {
    let shelf = shelf_of(vec![
        item(Kind::Book, "Frankenstein: or, The Modern Prometheus", &["Shelley, Mary Wollstonecraft"]),
        item(Kind::Audiobook, "Frankenstein", &["Mary Shelley"]),
        item(Kind::Book, "Frankenstein", &["Junji Ito"]),
        item(Kind::Comic, "Frankenstein", &["Mary Shelley"]),
        item(Kind::Book, "Frankenstein", &[]),
    ]);
    let found = |title: &Title, also: &[&str]| {
        let also: Vec<String> = also.iter().map(|name| name.to_string()).collect();
        shelf
            .find(title, &also)
            .iter()
            .map(|item| shelf.items.iter().position(|one| one == *item).unwrap())
            .collect::<Vec<_>>()
    };
    let title = Title { by: vec!["Mary Shelley".into()], ..plain_title("book:ol-1") };
    assert_eq!(found(&title, &[]), [0, 1, 4], "to read and to hear, whichever way round the name is");
    let other = Title { name: "Frankenstein in Baghdad".into(), ..title.clone() };
    assert!(found(&other, &[]).is_empty());
    // A comic goes by any of its names, as its makers' are spelled in many ways.
    let comic = Title {
        name: "Furankenshutain".into(),
        form: Form::Manga,
        by: vec!["SHELLEY Meari".into()],
        ..plain_title("comic:mu-1")
    };
    assert_eq!(found(&comic, &["Frankenstein"]), [3]);
    assert_eq!(shelf::have(std::slice::from_ref(&shelf), &[title.clone(), other]).len(), 1);
    // A name of nothing but signs is not every name of nothing but signs.
    let signs = Title { name: "…".into(), ..title };
    assert!(shelf_of(vec![item(Kind::Book, "?", &[])]).find(&signs, &[]).is_empty());
}

#[test]
fn a_shelf_is_kept_for_the_account_it_was_read_as_and_forgotten_whole() {
    let ask = Asks::new();
    let shelf = shelf_of(vec![Item { min_age: Some(18), ..item(Kind::Book, "Emma", &[]) }]);
    shelf.keep(&ask.cache).unwrap();
    let there = server(Software::Komga, "http://nas", "x");
    assert_eq!(Shelf::kept(&ask.cache, &there), Some(shelf.clone()));
    assert_eq!(Shelf::kept(&ask.cache, &Server { who: "bob".into(), ..there.clone() }), None);
    assert_eq!(Shelf::kept(&ask.cache, &server(Software::Komga, "http://nas2", "x")), None);
    Shelf::forget(&ask.cache, &there).unwrap();
    assert_eq!(Shelf::kept(&ask.cache, &there), None);
    assert_eq!((shelf.shown(&ask).count(), shelf.shown(&Asks::new().family(None)).count()), (1, 0));
}

// ---- The front page

/// The demo's made-up lists, so that these say nothing of what is most read this month.
fn made_up() -> Asks {
    let mut asks = Asks::new();
    asks.0.made_up = true;
    asks
}

fn keys(rows: &[front::Row]) -> Vec<String> {
    rows.iter().map(front::Row::key).collect()
}

fn followed(feed: &str, seen: i64) -> following::Followed {
    following::Followed { feed: feed.into(), name: "Tower of God".into(), cover: None, id: None, seen }
}

#[test]
fn what_is_the_persons_own_comes_first_and_what_is_not_there_has_no_row() {
    let ask = made_up();
    let all = ["popular-comic", "popular-book", "popular-audiobook", "free-0", "free-1"];
    assert_eq!(keys(&front::rows(&ask, &[], &[])), all);
    assert_eq!(keys(&front::rows(&ask, &[shelf_of(Vec::new())], &[])), all);

    let shelves = [shelf_of(vec![item(Kind::Book, "Middlemarch", &["George Eliot"])])];
    let rows = keys(&front::rows(&ask, &shelves, &[followed("feed", 0)]));
    assert_eq!(rows[..2], ["new", "own"]);
    assert_eq!(rows[2..], all);
}

#[test]
fn a_place_switched_off_has_no_row_is_not_asked_and_nothing_leads_there() {
    let web = Web::default();
    for source in front::SOURCES {
        let mut ask = made_up();
        ask.0.key = "the-key".into();
        ask.0.off = vec![source.plugin.into()];
        let shown = keys(&front::rows(&ask, &[], &[followed("feed", 0)]));
        let gone = match source.plugin {
            "books:mangaupdates" => "popular-comic",
            "books:webtoon" => "new",
            "books:open-library" => "popular-book",
            "books:librivox" => "popular-audiobook",
            "books:standard-ebooks" => "free-0",
            "books:kiwix" => "free-1",
            "books:gutenberg" | "books:hardcover" => continue,
            other => panic!("{other} is nowhere on the front page"),
        };
        assert!(!shown.contains(&gone.to_string()), "{}", source.plugin);
        assert_eq!(shown.len(), 5, "{}", source.plugin);
    }

    let mut ask = made_up();
    ask.0.off = front::SOURCES.iter().map(|source| source.plugin.to_string()).collect();
    assert!(front::rows(&ask, &[], &[followed("feed", 0)]).is_empty());
    assert!(front::found(&ask, &[], "sherlock").is_empty());
    for kind in Kind::ALL {
        assert!(popular(&web, &ask, kind, 1).unwrap().titles.is_empty());
        assert!(find(&web, &ask, kind, "a").unwrap().titles.is_empty());
    }
    for title in ["comic:mu-1", "audiobook:lv-47", "book:ol-1", "book:pg-84", "book:hc-1"] {
        assert!(matches!(details(&web, &ask, id(title)), Err(Error::NotFound(_))), "{title}");
    }
    assert!(web.asked().is_empty());
}

#[test]
fn a_page_of_a_book_does_not_lead_to_a_place_switched_off() {
    let ways = |ask: &Ask| -> Vec<(BookId, Vec<String>)> {
        let web = Web::default();
        let titles = popular(&web, ask, Kind::Book, 1).unwrap().titles;
        let of = |title: &Title| details(&web, ask, title.id).unwrap().unwrap().ways;
        titles.iter().map(|title| (title.id, of(title).into_iter().map(|way| way.name).collect())).collect()
    };
    let mut ask = made_up();
    let led = |all: &[(BookId, Vec<String>)], to: &str| all.iter().any(|(_, ways)| ways.iter().any(|way| way == to));
    let before = ways(&ask);
    assert!(led(&before, "Project Gutenberg") && led(&before, "LibriVox"));
    ask.0.off = vec!["books:gutenberg".into(), "books:librivox".into()];
    let after = ways(&ask);
    assert!(!led(&after, "Project Gutenberg") && !led(&after, "LibriVox"));
    assert!(led(&after, "Open Library"));
}

#[test]
fn a_small_child_sees_only_rows_whose_titles_have_an_age() {
    let ask = made_up().family(Some(9));
    let own = item(Kind::Book, "Middlemarch", &["George Eliot"]);
    let rows = keys(&front::rows(&ask, &[shelf_of(vec![own.clone()])], &[]));
    assert_eq!(rows, ["popular-comic", "popular-book", "popular-audiobook"]);
    let known = Item { min_age: Some(6), ..own };
    let shelves = [shelf_of(vec![known, item(Kind::Book, "Something else", &[])])];
    let shown = front::Row::Own.read(&Web::default(), &ask, &shelves, &[], 1).unwrap();
    assert_eq!(shown.cards.iter().map(|card| card.name.as_str()).collect::<Vec<_>>(), ["Middlemarch"]);
}

#[test]
fn a_card_says_whether_the_person_has_it_and_opens_the_right_thing() {
    let (ask, web) = (made_up(), Web::default());
    let titles = popular(&web, &ask, Kind::Book, 1).unwrap().titles;
    let first = &titles[0];
    let by: Vec<&str> = first.by.iter().map(String::as_str).collect();
    let shelves = [shelf_of(vec![item(Kind::Book, &first.name, &by)])];
    let shown = front::Row::Popular(Kind::Book).read(&web, &ask, &shelves, &[], 1).unwrap();
    assert_eq!(shown.cards.iter().filter(|card| card.own).count(), 1);
    assert!(shown.cards[0].own);
    assert_eq!(shown.cards[0].opens, front::Opens::Page(first.id));

    // Its page leads to the person's own server too, and what is there opens there at once.
    let page = front::page(&web, &ask, &shelves, &[], first.id).unwrap().unwrap();
    assert_eq!(page.own.len(), 1);
    assert_eq!(page.own[0].address, shelves[0].items[0].page);
    let words = first.name.to_uppercase();
    let found = front::found(&ask, &shelves, &format!("  {words} "));
    assert_eq!(found[0], front::Row::OwnFound(words));
    let own = found[0].read(&web, &ask, &shelves, &[], 1).unwrap();
    assert_eq!(own.cards.len(), 1);
    assert_eq!(own.cards[0].opens, front::Opens::Own(shelves[0].items[0].page.clone()));
}

#[test]
fn what_is_switched_off_is_kept_and_a_file_that_cannot_be_read_is_not_written_over() {
    let ask = Asks::new();
    let files = front::Files::beside(&ask.cache.join("library.json"), &ask.cache);
    assert_eq!(front::Choices::open(&files.choices).unwrap(), front::Choices::default());
    front::Choices::switch(&files.choices, "books:kiwix", false).unwrap();
    front::Choices::switch(&files.choices, "books:kiwix", false).unwrap();
    front::Choices::switch(&files.choices, "books:librivox", false).unwrap();
    front::Choices::switch(&files.choices, "books:librivox", true).unwrap();
    assert_eq!(front::Choices::open(&files.choices).unwrap().off, ["books:kiwix"]);

    std::fs::write(&files.choices, "{ broken").unwrap();
    assert!(front::Choices::switch(&files.choices, "books:kiwix", true).is_err());
    assert_eq!(std::fs::read_to_string(&files.choices).unwrap(), "{ broken");

    // A demonstration's are its own.
    let demo = front::Files::beside(&ask.cache.join("demo-library.json"), &ask.cache);
    for (one, other) in
        [(&files.choices, &demo.choices), (&files.following, &demo.following), (&files.shelves, &demo.shelves)]
    {
        assert_ne!(one, other);
    }
}

#[test]
fn every_place_is_a_source_the_person_can_switch_off() {
    for place in Place::ALL {
        let source = front::SOURCES.iter().find(|source| source.plugin == place.plugin());
        assert_eq!(source.map(|source| source.name), Some(place.label()));
    }
    for catalogue in opds::PUBLIC {
        let source = front::SOURCES.iter().find(|source| source.plugin == catalogue.plugin);
        assert_eq!(source.map(|source| source.name), Some(catalogue.name));
    }
}

#[test]
fn only_a_page_of_the_persons_own_server_is_opened_as_one() {
    let shelf = |address: &str| Shelf { address: address.into(), ..shelf_of(Vec::new()) };
    let home = shelf("http://192.168.1.20:8083/opds");
    assert!(home.has_page("http://192.168.1.20:8083/book/12"));
    for other in [
        "http://192.168.1.20/book/12",
        "https://192.168.1.20:8083/book/12",
        "http://192.168.1.20:8083@evil.example/book",
        "http://192.168.1.20:80835/book",
        "http://evil.example/http://192.168.1.20:8083/",
        "file:///etc/passwd",
        "http://192.168.1.20:8083/a b",
        "",
    ] {
        assert!(!home.has_page(other), "{other}");
    }
    assert!(shelf("https://books.example.org").has_page("https://books.example.org/item/1"));
    assert!(!shelf("http://books.example.org").has_page("http://books.example.org/item/1"));
}

#[test]
fn what_is_for_adults_is_on_the_front_page_only_where_the_person_wants_it_and_marked_in_a_search() {
    let mut ask = made_up();
    let grown = Item { min_age: Some(18), ..item(Kind::Comic, "Something for adults", &[]) };
    let shelves = [shelf_of(vec![grown, item(Kind::Comic, "Something else", &[])])];
    let read = |ask: &Ask, row: front::Row| -> Vec<(String, bool)> {
        let shown = row.read(&Web::default(), ask, &shelves, &[], 1).unwrap();
        shown.cards.into_iter().map(|card| (card.name, card.adult)).collect()
    };
    let (marked, plain) = (("Something for adults".to_string(), true), ("Something else".to_string(), false));
    assert_eq!(read(&ask, front::Row::Own), std::slice::from_ref(&plain));
    assert_eq!(read(&ask, front::Row::OwnFound("something".into())), [marked.clone(), plain.clone()]);
    ask.0.policy.adult_on_home = true;
    assert_eq!(read(&ask, front::Row::Own), [marked, plain]);
}
