//! Made-up books, audiobooks and manga, at the real places: what the demo has of
//! [`crate::books`]. None of the titles or people exist. The two lists that come with Fetch
//! are swapped for the ones here (`books::Ask::made_up`); the rest is answered in the shapes
//! of MangaUpdates, LibriVox, WEBTOON's feeds, Standard Ebooks' and Kiwix's catalogues and an
//! Audiobookshelf of the person's own.

use super::encode_png;
use crate::error::{Error, Result};
use serde_json::{json, Value};

/// The person's own Audiobookshelf in the demo, and the sign-in it takes.
pub const SERVER: &str = "http://192.168.1.20:13378";
pub const SERVER_NAME: &str = "ana";
pub const SERVER_PASSWORD: &str = "demo";
const SERVER_KEY: &str = "demo-audiobookshelf-key";

/// In the form of `data/books.tsv.gz`.
pub(crate) const BOOKS: &str = "\
9200001\tThe Lighthouse Ledger\tMarta Quill\t2021\t9200001\t\t\tde=Das Leuchtturmbuch|fr=Le registre du phare|es=El libro del faro
9200002\tA Field Guide to Small Hours\tJonas Verity\t2019\t9200002\t\t\tde=Kleine Stunden, bestimmt
9200003\tNine Maps of the Same River\tAdaeze Okafor\t2023\t9200003\t\t\tja=おなじ川の九つの地図
9200004\tThe Clockmaker's Apprentice\tTobias Fenn\t2016\t9200004\t\t12\tfr=L'apprentie de l'horloger
9200005\tSalt Letters\tInes Calder\t2020\t9200005\t\t\t
9200006\tHow Bread Remembers\tPaolo Riva\t2018\t9200006\t\t\tit=Come ricorda il pane
9200007\tThe Fox Who Kept the Post\tLena Birch\t2015\t9200007\t\t6\tde=Der Fuchs mit der Post
9200008\tQuiet Engines\tHana Sato\t2024\t9200008\t\t\tja=しずかな機関
9200009\tThe Winter Orchard\tEdith Marlowe\t1911\t9200009\t9200009\t\t
9200010\tAn Island Called Tuesday\tCormac Dean\t2022\t9200010\t\t12\t
9200011\tThe Cartographer's Daughter\tNadia Voss\t2017\t9200011\t\t\t
9200012\tLetters to a Slow Comet\tIvo Lindqvist\t2025\t9200012\t\t\t
";

/// In the form of `data/librivox.tsv.gz`.
pub(crate) const AUDIOBOOKS: &str = "\
9300001\tThe Winter Orchard\tEdith Marlowe\ten\t412\t1911\tthe-winter-orchard-by-edith-marlowe/\tdemo/9300001.jpg
9300002\tTen Walks Before Breakfast\tH. P. Lowell\ten\t238\t1897\tten-walks-before-breakfast-by-h-p-lowell/\tdemo/9300002.jpg
9300003\tThe Tin Astronomer\tClara Whitcombe\ten\t655\t1904\tthe-tin-astronomer-by-clara-whitcombe/\tdemo/9300003.jpg
9300004\tDie stille Mühle\tKarl Ostermann\tde\t301\t1888\tdie-stille-muehle-by-karl-ostermann/\tdemo/9300004.jpg
9300005\tA Harbour in the Hills\tSamuel Thorne\ten\t529\t1915\ta-harbour-in-the-hills-by-samuel-thorne/\tdemo/9300005.jpg
9300006\tThe Botanist's Holiday\tAgnes Pell\ten\t187\t1899\tthe-botanists-holiday-by-agnes-pell/\tdemo/9300006.jpg
9300007\tMoonrise at Farrow End\tEdith Marlowe\ten\t744\t1908\tmoonrise-at-farrow-end-by-edith-marlowe/\tdemo/9300007.jpg
";

struct Comic {
    number: u64,
    name: &'static str,
    kind: &'static str,
    by: &'static str,
    year: &'static str,
    genres: &'static [&'static str],
    /// Out of ten.
    score: f32,
    chapters: &'static str,
    about: &'static str,
    /// Its official translations, as MangaUpdates' editors write them.
    links: &'static str,
}

#[rustfmt::skip]
const COMICS: &[Comic] = &[
    // (not shown)
    Comic { number: 9100001, name: "Moonlit Courier", kind: "Manhwa", by: "Seo Haneul", year: "2022", genres: &["Action", "Fantasy"], score: 8.7, chapters: "142 Chapters (Ongoing)",
        about: "She delivers what nobody else will carry, and only at night. Tonight the parcel is asking questions.",
        links: "[English](https://www.webtoons.com/en/fantasy/moonlit-courier/list?title_no=9100001), [German](https://www.webtoons.com/de/fantasy/moonlit-courier/list?title_no=9200101)" },
    Comic { number: 9100002, name: "Clockwork Blossom", kind: "Manga", by: "Mori Kaede", year: "2020", genres: &["Romance", "Science Fiction"], score: 8.4, chapters: "11 Volumes (Ongoing)",
        about: "Every spring the town winds up its cherry tree. This year it runs a day ahead of everyone.",
        links: "[English](https://mangaplus.shueisha.co.jp/titles/9100002), [English](https://www.viz.com/clockwork-blossom)" },
    Comic { number: 9100003, name: "The Dragon Files Taxes", kind: "Manhwa", by: "Baek Jiho", year: "2023", genres: &["Comedy", "Fantasy"], score: 8.9, chapters: "88 Chapters (Ongoing)",
        about: "Four hundred years of treasure, not one receipt. A junior clerk is sent up the mountain.",
        links: "[English](https://www.webtoons.com/en/comedy/the-dragon-files-taxes/list?title_no=9100003)" },
    Comic { number: 9100004, name: "Station Cat", kind: "Manga", by: "Hoshino Rei", year: "2017", genres: &["Slice of Life"], score: 8.2, chapters: "9 Volumes (Complete)",
        about: "The last station of a small line is run by a cat, and it is run well.",
        links: "[English](https://yenpress.com/series/station-cat), [German](https://www.carlsen.de/serie/station-cat)" },
    Comic { number: 9100005, name: "Tea House of Nine Winds", kind: "Manhua", by: "Lin Yue", year: "2021", genres: &["Historical", "Martial Arts"], score: 7.9, chapters: "203 Chapters (Ongoing)",
        about: "Nine doors, nine winds, and a cook who has been hiding from one of them.",
        links: "[English](https://tapas.io/series/tea-house-of-nine-winds)" },
    Comic { number: 9100006, name: "Level Zero Gardener", kind: "Manhwa", by: "Kang Mina", year: "2024", genres: &["Adventure", "Fantasy"], score: 8.1, chapters: "61 Chapters (Ongoing)",
        about: "In a world of heroes he has one skill: watering. The dungeons begin to bloom.",
        links: "[English](https://tapas.io/series/level-zero-gardener)" },
    Comic { number: 9100007, name: "Ink and Thunder", kind: "Manga", by: "Arai Sota", year: "2019", genres: &["Drama", "School Life"], score: 8.5, chapters: "14 Volumes (Ongoing)",
        about: "The calligraphy club has one member, one brush, and a storm that answers to it.",
        links: "[English](https://mangaplus.shueisha.co.jp/titles/9100007)" },
    // For adults: only a search finds it, and it is covered until the person chooses it.
    Comic { number: 9100008, name: "After the Last Tram", kind: "Manga", by: "Nagai Fumi", year: "2018", genres: &["Adult", "Romance"], score: 7.4, chapters: "3 Volumes (Complete)",
        about: "Two people who keep missing the same tram stop pretending that it is by chance.",
        links: "[English](https://www.viz.com/after-the-last-tram)" },
];

/// On the person's own server: number, name, writer, year, minutes, a file to read.
const OWN: &[(u64, &str, &str, &str, u32, &str)] = &[
    (9400001, "The Lighthouse Ledger", "Marta Quill", "2021", 612, "epub"),
    (9400002, "Station Cat", "Hoshino Rei", "2017", 0, "cbz"),
    (9400003, "Recipes from the Night Ferry", "Paolo Riva", "2020", 0, "epub"),
    (9400004, "Letters to a Slow Comet", "Ivo Lindqvist", "2025", 488, ""),
];

impl Comic {
    fn record(&self) -> Value {
        json!({
            "series_id": self.number,
            "title": self.name,
            "url": format!("https://www.mangaupdates.com/series/{}", self.number),
            "description": format!("{}\n\n**Official Translations:**\n{}", self.about, self.links),
            "type": self.kind,
            "year": self.year,
            "bayesian_rating": self.score,
            "rating_votes": 4200,
            "genres": self.genres.iter().map(|genre| json!({ "genre": genre })).collect::<Vec<_>>(),
            "image": { "url": { "original": format!("https://cdn.mangaupdates.com/image/{}.jpg", self.number) } },
            "status": self.chapters,
            "completed": self.chapters.contains("Complete"),
            "authors": [{ "name": self.by }],
            "publishers": [],
            "associated": [],
            "recommendations": [],
        })
    }
}

fn item(own: &(u64, &str, &str, &str, u32, &str)) -> Value {
    let (number, name, by, year, minutes, format) = own;
    json!({ "id": format!("li-{number}"), "media": {
        "metadata": { "title": name, "authorName": by, "publishedYear": year },
        "numTracks": u32::from(*minutes > 0),
        "duration": minutes * 60,
        "ebookFormat": (!format.is_empty()).then_some(format),
        "coverPath": "/metadata/cover.jpg",
    } })
}

/// A catalogue with these books in it, each with its page.
fn catalogue(title: &str, books: &[(u64, &str, &str)]) -> String {
    let entries = books.iter().map(|(number, name, by)| {
        format!(
            "<entry><id>https://books.example/{number}</id><title>{name}</title><author><name>{by}</name></author>\
             <link rel=\"alternate\" type=\"text/html\" href=\"https://books.example/{number}\"/>\
             <link rel=\"http://opds-spec.org/image/thumbnail\" href=\"https://books.example/cover/{number}.jpg\"/>\
             <link rel=\"http://opds-spec.org/acquisition/open-access\" type=\"application/epub+zip\" href=\"https://books.example/{number}.epub\"/></entry>"
        )
    });
    format!("<feed xmlns=\"http://www.w3.org/2005/Atom\"><title>{title}</title>{}</feed>", entries.collect::<String>())
    // (not shown)
}

pub(super) fn get(url: &str) -> Option<Result<String>> {
    if let Some(number) = url.strip_prefix("https://api.mangaupdates.com/v1/series/") {
        let found = COMICS.iter().find(|comic| comic.number.to_string() == number);
        return Some(found.map(|comic| comic.record().to_string()).ok_or_else(|| Error::NotFound(url.to_string())));
    }
    if let Some(rest) = url.strip_prefix("https://www.webtoons.com/").filter(|rest| rest.contains("/rss?title_no=")) {
        let name = rest.split('/').nth(2)?;
        let comic = COMICS.iter().find(|comic| comic.links.contains(&format!("/{name}/")))?;
        let page = format!("https://www.webtoons.com/{}", rest.split("/rss?").next()?); // (not shown)
        let number = rest.rsplit('=').next()?;
        let episodes = [(142, "Mon, 28 Dec 2026"), (141, "Mon, 21 Dec 2026"), (140, "Mon, 14 Dec 2026")]; // (not shown)
        let items = episodes.map(|(at, day)| {
            format!(
                "<item><title>Episode {at}</title><link>{page}/episode-{at}/viewer?title_no={number}&amp;episode_no={at}</link><pubDate>{day} 02:00:00 GMT</pubDate></item>"
            )
        });
        return Some(Ok(format!("<rss><channel><title>{}</title>{}</channel></rss>", comic.name, items.concat())));
    }
    if url.starts_with("https://librivox.org/api/feed/audiobooks/?id=") {
        return Some(Ok(json!({ "books": [{
            "description": "<p>Read by volunteers, one chapter an evening. (Made-up audiobook.)</p>",
            "genres": [{ "name": "General Fiction" }],
        }] })
        .to_string()));
    }
    let public = crate::books::opds::PUBLIC.iter().position(|catalogue| catalogue.feed == url)?;
    Some(Ok(match public {
        0 => catalogue(
            "Standard Ebooks",
            &[(9500001, "The Winter Orchard", "Edith Marlowe"), (9500002, "A Harbour in the Hills", "Samuel Thorne")],
        ),
        _ => catalogue(
            "Kiwix",
            &[(9500003, "Encyclopedia of Small Things", "Kiwix"), (9500004, "Bicycle Repair", "Kiwix")],
        ),
    }))
}

/// A question to MangaUpdates.
pub(super) fn sent(url: &str, body: &str) -> Option<Result<String>> {
    if url != "https://api.mangaupdates.com/v1/series/search" {
        return None;
    }
    let asked: Value = serde_json::from_str(body).unwrap_or_default();
    let words = asked["search"].as_str().unwrap_or_default().to_lowercase();
    let first = asked["page"].as_u64().unwrap_or(1) < 2;
    let not = asked["exclude_genre"].as_array().cloned().unwrap_or_default();
    let found = COMICS
        .iter()
        .filter(|comic| first && comic.name.to_lowercase().contains(&words))
        .filter(|comic| !not.iter().any(|genre| comic.genres.iter().any(|one| genre == one)));
    Some(Ok(
        json!({ "results": found.map(|comic| json!({ "record": comic.record() })).collect::<Vec<_>>() }).to_string()
    ))
}

/// The server at home, before anybody has signed in to it.
pub(super) fn private(url: &str) -> Option<Result<String>> {
    let path = url.strip_prefix(SERVER)?;
    Some(match path {
        "/status" => Ok(json!({ "app": "audiobookshelf", "serverVersion": "3.0.1", "isInit": true }).to_string()),
        _ => Err(Error::NotFound(url.to_string())),
    })
}

/// Signing in to it.
pub(super) fn talk(url: &str, form: &str) -> Option<Result<(String, Option<String>)>> {
    let path = url.strip_prefix(SERVER)?;
    let right = form == format!("username={SERVER_NAME}&password={SERVER_PASSWORD}");
    Some(match path {
        "/login" if right => Ok((json!({ "user": { "token": SERVER_KEY } }).to_string(), None)),
        "/login" => Err(Error::Status { code: 401, url: url.to_string() }),
        "/logout" => Ok((String::new(), None)),
        _ => Err(Error::NotFound(url.to_string())),
    })
}

/// What is on it, for whoever shows its key.
pub(super) fn signed(url: &str, authorization: &str) -> Option<Result<String>> {
    let path = url.strip_prefix(SERVER)?;
    if authorization != format!("Bearer {SERVER_KEY}") {
        return Some(Err(Error::Status { code: 401, url: url.to_string() }));
    }
    Some(match path {
        "/api/libraries" => Ok(json!({ "libraries": [{ "id": "books", "mediaType": "book" }] }).to_string()),
        _ if path.starts_with("/api/libraries/books/items") => {
            Ok(json!({ "results": OWN.iter().map(item).collect::<Vec<_>>() }).to_string())
        }
        _ => Err(Error::NotFound(url.to_string())),
    })
}

/// A cover: two colours, a band and a sign of its own for each.
pub(super) fn picture(url: &str) -> Option<Vec<u8>> {
    let own = format!("{SERVER}/api/items/");
    let ours = [
        "https://cdn.mangaupdates.com/image/",
        "https://covers.openlibrary.org/b/id/",
        "https://archive.org/download/demo/",
        "https://books.example/cover/",
        own.as_str(),
    ];
    let rest = ours.iter().find_map(|at| url.strip_prefix(at))?;
    let number: String = rest.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
    let number: usize = number.parse().ok().filter(|number| (9_100_000..9_600_000).contains(number))?;
    const PAPERS: [[(u8, u8, u8); 2]; 8] = [
        [(33, 58, 92), (240, 196, 110)],
        [(122, 44, 58), (244, 220, 196)],
        [(28, 92, 84), (236, 232, 190)],
        [(84, 52, 120), (248, 180, 160)],
        [(196, 98, 52), (252, 236, 210)],
        [(38, 40, 58), (120, 200, 210)],
        [(70, 104, 52), (240, 240, 210)],
        [(168, 70, 96), (252, 214, 150)],
    ];
    // (An audiobook's cover is a square.)
    let (w, h) = if url.contains("/demo/") { (400usize, 400usize) } else { (300, 450) };
    let [paper, ink] = PAPERS[number % PAPERS.len()];
    let petals = (number % 5 + 3) as f32;
    let (middle_x, middle_y) = (w as f32 / 2.0, h as f32 * 0.42);
    let size = w as f32 * 0.3;
    let mut pixels = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f32 - middle_x, y as f32 - middle_y);
            let far = (dx * dx + dy * dy).sqrt();
            let turn = dy.atan2(dx) + number as f32;
            let flower = far < size * (0.72 + 0.28 * (turn * petals).cos()) && far > size * 0.18;
            let band = (h * 78 / 100..h * 80 / 100).contains(&y) || (h * 88 / 100..h * 89 / 100).contains(&y);
            let edge = x < w / 40;
            let c = if flower || (band && x > w / 8 && x < w * 7 / 8) { ink } else { paper };
            let shade = |part: u8| if edge { part / 2 } else { part };
            pixels.extend([shade(c.0), shade(c.1), shade(c.2)]);
        }
    }
    Some(encode_png(w, h, &pixels))
}

#[cfg(test)]
mod tests {
    use super::super::DemoHttp;
    use crate::books::{self, following, opds, webtoon, Ask, Kind};

    fn ask(name: &str) -> Ask {
        let cache = std::env::temp_dir().join(format!("crumpet-demo-books-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        std::fs::create_dir_all(&cache).unwrap();
        Ask { language: "en".into(), made_up: true, cache, ..Ask::default() }
    }

    #[test]
    fn the_demo_has_some_of_everything_and_each_has_a_page() {
        let ask = ask("pages");
        for kind in Kind::ALL {
            let page = books::popular(&DemoHttp, &ask, kind, 1).unwrap();
            assert!(page.titles.len() >= 5 && !page.more, "{kind:?}");
            for title in page.titles {
                let details = books::details(&DemoHttp, &ask, title.id).unwrap().unwrap();
                assert_eq!(details.title.name, title.name);
                assert!(!details.ways.is_empty(), "{}", title.name);
                assert!(super::picture(&title.cover.unwrap()).is_some(), "{}", title.name);
                let found = books::find(&DemoHttp, &ask, kind, &title.name).unwrap();
                assert!(found.titles.iter().any(|one| one.id == title.id), "{}", title.name);
            }
        }
        let _ = std::fs::remove_dir_all(&ask.cache);
    }

    #[test]
    fn a_series_can_be_followed_and_the_free_libraries_read() {
        let ask = ask("feeds");
        let id = books::popular(&DemoHttp, &ask, Kind::Comic, 1).unwrap().titles[0].id;
        let feed = books::details(&DemoHttp, &ask, id).unwrap().unwrap().feed.unwrap();
        assert_eq!(webtoon::read(&DemoHttp, &ask, &feed).unwrap().episodes.len(), 3);
        let series = following::Followed {
            feed,
            name: "Moonlit Courier".into(),
            cover: None,
            id: Some(id),
            min_age: None,
            seen: 0,
        };
        assert_eq!(following::new(&DemoHttp, &ask, &[series]).0[0].episodes.len(), 3);
        for catalogue in opds::PUBLIC {
            assert_eq!(opds::public(&DemoHttp, &ask, &catalogue).unwrap().entries.len(), 2);
        }
        let _ = std::fs::remove_dir_all(&ask.cache);
    }
}
