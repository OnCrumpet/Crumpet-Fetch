//! Made-up movies and shows, on the real services: what the demo has of
//! [`crate::watch`]. None of the titles, people or prices exist. They are answered in the
//! shapes of Wikidata, TVmaze, Wikipedia, the Streaming Availability API and a Jellyfin
//! server of the person's own.

use super::{encode_png, url_decode};
use crate::error::{Error, Result};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU32, Ordering};

/// The key the demo's Streaming Availability API takes.
pub const KEY: &str = "demo-streaming-availability-key";
/// The person's own Jellyfin in the demo, and the sign-in it takes.
pub const SERVER: &str = "http://192.168.1.20:8096";
pub const SERVER_NAME: &str = "ana";
pub const SERVER_PASSWORD: &str = "demo";
/// The code it shows for its Quick Connect.
pub const SERVER_CODE: &str = "482913";

struct Made {
    /// Its number at The Movie Database, and its Wikidata item (`Q9000011`).
    number: u32,
    show: bool,
    name: &'static str,
    year: u16,
    about: &'static str,
    genre: &'static str,
    by: &'static str,
    cast: [&'static str; 3],
    /// Whom it is for, as Germany's board says it and as an item; `0` where nobody did.
    age: u8,
    score: u8,
    /// A movie's minutes; a show's seasons.
    long: u32,
    /// Who has it: the service's id at the Streaming Availability API and how.
    on: &'static [(&'static str, &'static str, &'static str)],
    /// It is on the person's own server.
    own: bool,
}

#[rustfmt::skip]
const MADE: &[Made] = &[
    Made { number: 9000011, show: false, name: "The Lantern Keeper", year: 2024, genre: "Drama", by: "Ada Moss", cast: ["Ben Reed", "Cara Holt", "Idris Vane"], age: 6, score: 84, long: 118,
        about: "On an island without electricity, a keeper has to choose between the last lamp and the ship it brings home.", on: &[("netflix", "subscription", "")], own: true },
    Made { number: 9000012, show: false, name: "Paper Comets", year: 2025, genre: "Animation", by: "Juno Park", cast: ["Mina Okoro", "Teo Lind", "Sol Arden"], age: 0, score: 91, long: 94,
        about: "Two sisters fold a comet out of paper, and it leaves without them.", on: &[("disney", "subscription", ""), ("apple", "buy", "12.99")], own: false },
    Made { number: 9000013, show: false, name: "Night Train to Varda", year: 2023, genre: "Thriller", by: "Emil Strand", cast: ["Rosa Quill", "Ben Reed", "Otto Falk"], age: 16, score: 77, long: 131,
        about: "Eleven passengers, twelve tickets, and nobody who remembers the stop before.", on: &[("prime", "subscription", ""), ("apple", "rent", "3.99")], own: false },
    Made { number: 9000014, show: false, name: "A Slow Summer", year: 2022, genre: "Comedy", by: "Cara Holt", cast: ["Sol Arden", "Ada Moss", "Pia Wren"], age: 6, score: 72, long: 102,
        about: "A village tries to win a competition for doing as little as possible.", on: &[("netflix", "subscription", ""), ("prime", "rent", "2.99")], own: false },
    Made { number: 9000015, show: false, name: "Salt and Copper", year: 2021, genre: "History", by: "Idris Vane", cast: ["Otto Falk", "Mina Okoro", "Cara Holt"], age: 12, score: 80, long: 146,
        about: "The year a harbour town minted its own money, and what it bought.", on: &[("hbo", "subscription", "")], own: true },
    Made { number: 9000016, show: false, name: "Underneath the Orchard", year: 2025, genre: "Fantasy", by: "Pia Wren", cast: ["Teo Lind", "Rosa Quill", "Juno Park"], age: 12, score: 86, long: 124,
        about: "The roots of one old tree reach all the way to another spring.", on: &[("netflix", "subscription", "")], own: false },
    Made { number: 9000017, show: false, name: "Seven Quiet Robots", year: 2024, genre: "Science fiction", by: "Teo Lind", cast: ["Pia Wren", "Emil Strand", "Mina Okoro"], age: 6, score: 88, long: 109,
        about: "They were built to say nothing. On the last day, one of them hums.", on: &[("apple", "subscription", ""), ("prime", "buy", "9.99")], own: false },
    Made { number: 9000018, show: false, name: "The Weather House", year: 2020, genre: "Mystery", by: "Rosa Quill", cast: ["Ada Moss", "Otto Falk", "Sol Arden"], age: 0, score: 69, long: 97,
        about: "Every room has another season, and somebody has locked November.", on: &[("tubi", "free", "")], own: false },
    Made { number: 9000019, show: false, name: "The Clockwork Ferry", year: 1927, genre: "Adventure", by: "Otto Falk", cast: ["Pia Wren", "Emil Strand", "Ada Moss"], age: 6, score: 82, long: 71,
        about: "A silent film about a ferry that is wound up every morning, and the day it is not.", on: &[("commons", "free", "")], own: false },
    Made { number: 9000031, show: true, name: "Harbour Lights", year: 2022, genre: "Drama", by: "Mina Okoro", cast: ["Rosa Quill", "Idris Vane", "Pia Wren"], age: 12, score: 85, long: 3,
        about: "Three families, one ferry, and a timetable nobody dares to change.", on: &[("netflix", "subscription", "")], own: true },
    Made { number: 9000032, show: true, name: "Second Moon", year: 2025, genre: "Science fiction", by: "Emil Strand", cast: ["Ben Reed", "Juno Park", "Teo Lind"], age: 12, score: 90, long: 1,
        about: "A small moon turns up overnight. The astronomers of a village school saw it first.", on: &[("apple", "subscription", "")], own: false },
    Made { number: 9000033, show: true, name: "The Tea Detectives", year: 2023, genre: "Mystery", by: "Pia Wren", cast: ["Cara Holt", "Otto Falk", "Ada Moss"], age: 6, score: 81, long: 2,
        about: "No crime is too small, if there is cake while it is solved.", on: &[("netflix", "subscription", ""), ("prime", "addon", "")], own: false },
    Made { number: 9000034, show: true, name: "Cold Harvest", year: 2021, genre: "Thriller", by: "Otto Falk", cast: ["Emil Strand", "Rosa Quill", "Ben Reed"], age: 16, score: 78, long: 4,
        about: "A seed bank under the ice opens from the inside.", on: &[("hbo", "subscription", ""), ("prime", "buy", "14.99")], own: false },
    Made { number: 9000035, show: true, name: "Tiny Kingdoms", year: 2024, genre: "Documentary", by: "Sol Arden", cast: ["Mina Okoro", "Teo Lind", "Juno Park"], age: 6, score: 93, long: 1,
        about: "A year in the life of a garden wall, filmed from ant height.", on: &[("disney", "subscription", "")], own: false },
    Made { number: 9000036, show: true, name: "Northbound", year: 2020, genre: "Drama", by: "Ada Moss", cast: ["Idris Vane", "Cara Holt", "Sol Arden"], age: 0, score: 74, long: 2,
        about: "A bus driver takes a wrong turn on purpose.", on: &[("prime", "subscription", "")], own: false },
];

const SERVICES: &[(&str, &str, &str, &[&str])] = &[
    ("netflix", "Netflix", "https://www.netflix.com/title/", &["subscription"]), // (not shown)
    ("prime", "Prime Video", "https://www.primevideo.com/detail/", &["addon", "buy", "rent", "subscription"]), // (not shown)
    ("disney", "Disney+", "https://www.disneyplus.com/browse/", &["subscription"]), // (not shown)
    ("hbo", "HBO Max", "https://play.hbomax.com/show/", &["subscription"]),         // (not shown)
    ("apple", "Apple TV", "https://tv.apple.com/movie/", &["buy", "rent", "subscription"]), // (not shown)
    ("tubi", "Tubi", "https://tubitv.com/movies/", &["free"]),                      // (not shown)
];

/// What Wikidata's lists are asked by, and which service that is.
const LISTED_BY: [(&str, &str); 10] = [
    ("?whole pq:P3831", "commons"),
    ("P1874 ", "netflix"),
    ("Q907311", "netflix"),
    ("P14462", "prime"),
    ("Q4740856", "prime"),
    ("P13902", "disney"),
    ("P8298", "hbo"),
    ("P9586", "apple"),
    ("P9751", "apple"),
    ("P7760", "tubi"),
];

impl Made {
    fn item(&self) -> String {
        format!("Q{}", self.number)
    }

    fn imdb(&self) -> String {
        format!("tt{}", self.number)
    }

    fn is_on(&self, service: &str) -> bool {
        self.on.iter().any(|(on, _, _)| *on == service)
    }

    /// The file at Wikimedia Commons, of one that is free for everyone.
    fn film(&self) -> Option<String> {
        self.is_on("commons").then(|| format!("Demo-{}.webm", self.number))
    }

    /// Its rating's Wikidata item, of Germany's board.
    fn board(&self) -> Option<&'static str> {
        Some(match self.age {
            6 => "Q20644795",
            12 => "Q20644796",
            16 => "Q20644797",
            _ => return None,
        })
    }

    fn row(&self) -> Value {
        let text = |said: String| json!({ "type": "literal", "value": said });
        let mut row = json!({
            "i": { "type": "uri", "value": format!("http://www.wikidata.org/entity/{}", self.item()) },
            "iLabel": text(self.name.into()),
            "iDescription": text(format!("{} {} by {}", self.year, if self.show { "series" } else { "film" }, self.by)),
            "day": text(format!("{}-05-01T00:00:00Z", self.year)),
            "imdb": text(self.imdb()),
        });
        row[if self.show { "show" } else { "movie" }] = text(self.number.to_string());
        if self.show {
            row["maze"] = text(self.number.to_string());
        }
        if let Some(film) = self.film() {
            row["film"] = text(format!("http://commons.wikimedia.org/wiki/Special:FilePath/{film}"));
        }
        if let Some(board) = self.board() {
            row["german"] = text(format!("http://www.wikidata.org/entity/{board}"));
        }
        row
    }

    fn entity(&self) -> Value {
        let claim = |value: Value| json!([{ "rank": "normal", "mainsnak": { "datavalue": { "value": value } } }]);
        let mut claims = json!({
            "P345": claim(json!(self.imdb())),
            "P136": claim(json!({ "id": person(self.genre) })),
            "P161": self.cast.iter().map(|name| claim(json!({ "id": person(name) }))[0].clone()).collect::<Vec<_>>(),
        });
        let day = claim(json!({ "time": format!("+{}-05-01T00:00:00Z", self.year), "precision": 11 }));
        let amount = |number: u32| claim(json!({ "amount": format!("+{number}"), "unit": "1" }));
        if self.show {
            claims["P4983"] = claim(json!(self.number.to_string()));
            claims["P8600"] = claim(json!(self.number.to_string()));
            claims["P580"] = day;
            claims["P170"] = claim(json!({ "id": person(self.by) }));
            claims["P2437"] = amount(self.long);
        } else {
            claims["P4947"] = claim(json!(self.number.to_string()));
            claims["P577"] = day;
            claims["P57"] = claim(json!({ "id": person(self.by) }));
            claims["P2047"] = amount(self.long);
        }
        if self.is_on("netflix") {
            claims["P1874"] = claim(json!(self.number.to_string()));
        }
        if let Some(film) = self.film() {
            claims["P10"] = claim(json!(film));
            claims["P10"][0]["qualifiers"] =
                json!({ "P3831": [{ "datavalue": { "value": { "id": crate::watch::services::WHOLE_FILM } } }] });
        }
        if let Some(board) = self.board() {
            claims["P1981"] = claim(json!({ "id": board }));
        }
        json!({ "id": self.item(), "labels": { "en": { "value": self.name } }, "claims": claims, "sitelinks": {},
                "descriptions": { "en": { "value": self.about } } })
    }

    /// As TVmaze has a show.
    fn at_tvmaze(&self) -> Value {
        let channel = self.on.first().and_then(|(on, _, _)| SERVICES.iter().find(|(id, _, _, _)| id == on));
        json!({
            "id": self.number, "url": format!("https://www.tvmaze.com/shows/{}/demo", self.number), "name": self.name,
            "type": "Scripted", "genres": [self.genre], "premiered": format!("{}-05-01", self.year), "averageRuntime": 48,
            "rating": { "average": f64::from(self.score) / 10.0 }, "weight": self.score,
            "webChannel": { "name": channel.map(|(_, name, _, _)| *name) },
            "externals": { "thetvdb": self.number, "imdb": self.imdb() },
            "image": { "medium": format!("https://static.tvmaze.com/uploads/demo/{}.jpg", self.number),
                       "original": format!("https://static.tvmaze.com/uploads/demo/{}.jpg", self.number) },
            "summary": format!("<p>{}</p>", self.about) })
    }

    /// As the Streaming Availability API has it, in any country.
    fn at_streaming(&self, country: &str) -> Value {
        let ways = self.on.iter().filter_map(|(on, how, price)| {
            let (id, name, at, _) = SERVICES.iter().find(|(id, _, _, _)| id == on)?;
            let mut way = json!({ "service": { "id": id, "name": name }, "type": how, "link": format!("{at}{}", self.number),
                "audios": [], "subtitles": [], "expiresSoon": false, "availableSince": 1_790_000_000 });
            if !price.is_empty() {
                way["price"] = json!({ "amount": price, "currency": "USD", "formatted": format!("{price} USD") });
            }
            if *how == "addon" {
                way["addon"] = json!({ "id": "mubi", "name": "MUBI" }); // (not shown)
            }
            Some(way)
        });
        let picture = |kind: &str| format!("https://cdn.movieofthenight.com/show/{}/{kind}/demo.jpg", self.number);
        let mut show = json!({
            "itemType": "show", "showType": if self.show { "series" } else { "movie" }, "id": self.number.to_string(),
            "imdbId": self.imdb(), "tmdbId": format!("{}/{}", if self.show { "tv" } else { "movie" }, self.number),
            "title": self.name, "originalTitle": self.name, "overview": self.about, "cast": self.cast,
            "genres": [{ "id": "demo", "name": self.genre }], "rating": self.score,
            "imageSet": { "verticalPoster": { "w360": picture("poster"), "w480": picture("poster") },
                          "horizontalBackdrop": { "w1080": picture("backdrop") } },
            "streamingOptions": {} });
        show["streamingOptions"][country] = ways.collect();
        if self.show {
            show["firstAirYear"] = json!(self.year);
            show["seasonCount"] = json!(self.long);
            show["episodeCount"] = json!(self.long * 8);
            show["creators"] = json!([self.by]);
        } else {
            show["releaseYear"] = json!(self.year);
            show["runtime"] = json!(self.long);
            show["directors"] = json!([self.by]);
        }
        show
    }
}

/// The made-up item of somebody's name (or of a genre's).
fn person(name: &str) -> String {
    let number = name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b.into())) % 1_000_000;
    format!("Q{}", 8_000_000 + number)
}

fn named(item: &str) -> Option<Value> {
    let all = MADE.iter().flat_map(|made| made.cast.iter().chain([&made.by, &made.genre]));
    let name = all.copied().find(|name| person(name) == item)?;
    Some(json!({ "labels": { "en": { "value": name } } }))
}

/// The value of `name` in an address.
fn asked(url: &str, name: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    let value = query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))?;
    Some(url_decode(value))
}

fn matching(words: &str) -> impl Iterator<Item = &'static Made> {
    let words: Vec<String> = words.to_lowercase().split_whitespace().map(str::to_string).collect();
    let has = move |made: &&Made| {
        let name = made.name.to_lowercase();
        !words.is_empty() && words.iter().all(|word| name.contains(word.as_str()))
    };
    MADE.iter().filter(has)
}

/// What this module has at an address, or `None` for one that is none of its own.
pub(super) fn get(url: &str) -> Option<Result<String>> {
    let said = |value: Value| Some(Ok(value.to_string()));
    let missing = || Some(Err(Error::NotFound(format!("Nothing was found at {url}"))));
    if url.starts_with("https://query.wikidata.org/sparql?") {
        let query = asked(url, "query").unwrap_or_default();
        let shows = query.contains("?i wdt:P4983 []; wikibase") || query.contains("?i wdt:P4983 []; wdt:P5");
        let by: Vec<&str> = LISTED_BY.iter().filter(|(by, _)| query.contains(by)).map(|(_, on)| *on).collect();
        let has = |made: &&Made| {
            if query.contains("?number") {
                query.contains(&format!("\"{}\"", made.number))
            } else if query.contains("VALUES ?i {") {
                query.contains(&format!("wd:{} ", made.item()))
            } else if query.contains("AS ?same") {
                !query.contains(&format!("wd:{})", made.item())) && query.contains(&person(made.by))
            } else {
                made.show == shows && by.iter().any(|on| made.is_on(on))
            }
        };
        let rows: Vec<Value> = MADE.iter().filter(has).map(Made::row).collect();
        return said(json!({ "head": {}, "results": { "bindings": rows } }));
    }
    if url.starts_with(crate::meta::wikidata::API) {
        if let Some(search) = asked(url, "srsearch") {
            let by_id = |made: &&Made| {
                let property = if made.show { "P4983" } else { "P4947" };
                // (Shows go by TVmaze's own number too, P8600.)
                let at_tvmaze = made.show.then(|| format!("P8600={}", made.number));
                [format!("{property}={}", made.number), format!("P345={}", made.imdb())]
                    .iter()
                    .chain(&at_tvmaze)
                    .any(|id| search.ends_with(id.as_str()))
            };
            let words: Vec<&str> = search.split(' ').take_while(|word| !word.contains("haswbstatement")).collect();
            let mut found: Vec<&Made> = MADE.iter().filter(by_id).collect();
            if !words.is_empty() {
                found.extend(matching(&words.join(" ")));
            }
            // (Any other question of this kind is about apps, and not this module's.)
            let ours = search.contains("P4947|P4983") || !found.is_empty();
            let hits: Vec<Value> = found.iter().map(|made| json!({ "title": made.item() })).collect();
            return if ours { said(json!({ "query": { "search": hits } })) } else { None };
        }
        let ids = asked(url, "ids")?;
        let entities: serde_json::Map<String, Value> = ids
            .split('|')
            .filter_map(|id| {
                let made = MADE.iter().find(|made| made.item() == id).map(Made::entity);
                Some((id.to_string(), made.or_else(|| named(id))?))
            })
            .collect();
        return if entities.is_empty() { None } else { said(json!({ "entities": entities })) };
    }
    if let Some(at) = url.strip_prefix("https://api.tvmaze.com/") {
        let shows = || MADE.iter().filter(|made| made.show);
        if let Some(words) = asked(url, "q") {
            let hits = matching(&words).filter(|made| made.show);
            return said(hits.map(|made| json!({ "score": 0.9, "show": made.at_tvmaze() })).collect());
        }
        if at.starts_with("schedule/web") {
            // (A country's own services have nothing new.)
            let new = shows().filter(|_| asked(url, "country").is_none_or(|country| country.is_empty())).take(4);
            let new = new.enumerate().map(|(n, made)| {
                json!({ "id": made.number, "name": "The next one", "season": made.long, "number": n + 2,
                        "_embedded": { "show": made.at_tvmaze() } })
            });
            return said(new.collect());
        }
        let imdb = asked(url, "imdb");
        let found = shows().find(|made| match &imdb {
            Some(id) => *id == made.imdb(),
            None => at == format!("shows/{}", made.number),
        });
        return match found {
            Some(made) => said(made.at_tvmaze()),
            None => missing(),
        };
    }
    if let Some(at) = url.strip_prefix(SERVER) {
        return match at.split('?').next().unwrap_or_default() {
            "/System/Info/Public" => said(
                json!({ "ServerName": "Attic", "Id": "a771c0000000", "Version": "12.4.0", "ProductName": "Jellyfin Server" }),
            ),
            "/QuickConnect/Enabled" => Some(Ok("true".into())),
            // Let in the second time it is asked: the first is while the person types.
            "/QuickConnect/Connect" => {
                static ASKED: AtomicU32 = AtomicU32::new(0);
                said(json!({ "Authenticated": ASKED.fetch_add(1, Ordering::Relaxed) % 2 == 1 }))
            }
            _ => missing(),
        };
    }
    None
}

/// The same for a question with a key in a header.
pub(super) fn with_key(url: &str, key: &str) -> Option<Result<String>> {
    let at = url.strip_prefix("https://api.movieofthenight.com/v4/")?;
    if key != KEY {
        return Some(Err(Error::Status { code: 401, url: url.to_string() }));
    }
    let country = asked(url, "country").unwrap_or_else(|| "us".into());
    let path = at.split('?').next().unwrap_or_default();
    let said = |value: Value| Some(Ok(value.to_string()));
    match path {
        "genres" => said(json!([])),
        "shows/search/title" => said(matching(&asked(url, "title")?).map(|made| made.at_streaming(&country)).collect()),
        "shows/search/filters" => {
            let (catalogs, kind) = (asked(url, "catalogs")?, asked(url, "show_type")?);
            let on = |made: &&Made| {
                let listed = |(on, how, _): &(&str, &str, &str)| {
                    catalogs.split(',').any(|catalog| catalog == format!("{on}.{how}"))
                };
                made.show == (kind == "series") && made.on.iter().any(listed)
            };
            let mut all: Vec<&Made> = MADE.iter().filter(on).collect();
            match asked(url, "order_by").as_deref() {
                Some("release_date") => all.sort_by_key(|made| std::cmp::Reverse(made.year)), // (not shown)
                _ => all.sort_by_key(|made| std::cmp::Reverse(made.score)),
            }
            let shows: Vec<Value> = all.iter().map(|made| made.at_streaming(&country)).collect();
            said(json!({ "shows": shows, "hasMore": false }))
        }
        _ if path.starts_with("countries/") => {
            let services: Vec<Value> = SERVICES
                .iter()
                .map(|(id, name, _, ways)| {
                    let ways: serde_json::Map<String, Value> =
                        ways.iter().map(|way| (way.to_string(), json!(true))).collect();
                    json!({ "id": id, "name": name, "streamingOptionTypes": ways })
                })
                .collect();
            said(json!({ "countryCode": "us", "name": "Demo", "services": services }))
        }
        _ => {
            let id = path.strip_prefix("shows/")?;
            let is = |made: &&Made| {
                id == made.imdb() || id == format!("{}/{}", if made.show { "tv" } else { "movie" }, made.number)
            };
            match MADE.iter().find(is) {
                Some(made) => said(made.at_streaming(&country)),
                None => Some(Err(Error::NotFound(format!("Nothing was found at {url}")))),
            }
        }
    }
}

const TOKEN: &str = "demoservertoken";

/// The person's own server, shown the sign-in to it.
pub(super) fn signed(url: &str, authorization: &str) -> Option<Result<String>> {
    let at = url.strip_prefix(SERVER)?;
    if !authorization.contains(TOKEN) {
        return Some(Err(Error::Status { code: 401, url: url.to_string() }));
    }
    if let Some(music) = super::music::on_server(at) {
        return Some(Ok(music));
    }
    if !at.contains("/Items?") {
        return Some(Err(Error::Status { code: 404, url: url.to_string() }));
    }
    let items = MADE.iter().filter(|made| made.own).map(|made| {
        json!({ "Name": made.name, "Id": format!("d{}", made.number), "Type": if made.show { "Series" } else { "Movie" },
                "ProductionYear": made.year, "ProviderIds": { "Tmdb": made.number.to_string(), "Imdb": made.imdb() },
                "RecursiveItemCount": made.show.then_some(made.long * 8), "ImageTags": { "Primary": "demo" } })
    });
    Some(Ok(json!({ "Items": items.collect::<Vec<_>>() }).to_string()))
}

/// The same for what is sent to it.
pub(super) fn sent(url: &str, body: &str) -> Option<Result<String>> {
    let at = url.strip_prefix(SERVER)?;
    let body: Value = serde_json::from_str(body).unwrap_or_default();
    let let_in = || Some(Ok(json!({ "AccessToken": TOKEN, "User": { "Id": "ana1", "Name": "Ana" } }).to_string()));
    match at {
        "/QuickConnect/Initiate" => {
            Some(Ok(json!({ "Secret": "demosecret", "Code": SERVER_CODE, "Authenticated": false }).to_string()))
        }
        "/Users/AuthenticateWithQuickConnect" => let_in(),
        "/Users/AuthenticateByName" if body["Username"] == SERVER_NAME && body["Pw"] == SERVER_PASSWORD => let_in(),
        "/Sessions/Logout" => Some(Ok(String::new())),
        _ => Some(Err(Error::Status { code: 401, url: url.to_string() })),
    }
}

/// The frames of the films at Wikimedia Commons.
const FRAMES: &str = "https://commons.wikimedia.org/wiki/Special:FilePath/Demo-"; // (not shown)

/// A poster or a wide picture of one of these: drawn, a moon over hills in the title's own
/// colours.
pub(super) fn picture(url: &str) -> Option<Vec<u8>> {
    let ours = ["https://static.tvmaze.com/uploads/demo/", "https://cdn.movieofthenight.com/show/", SERVER, FRAMES];
    if !ours.iter().any(|at| url.starts_with(at)) {
        return None;
    }
    let made = MADE.iter().find(|made| url.contains(&made.number.to_string()))?;
    let (w, h) = if url.contains("/backdrop/") || url.starts_with(FRAMES) { (960usize, 540usize) } else { (300, 450) };
    let seed = made.number as usize;
    // A sky in one of eight colours, dark above and light at the horizon.
    const SKIES: [[(f32, f32, f32); 2]; 8] = [
        [(24.0, 32.0, 72.0), (236.0, 150.0, 110.0)],
        [(58.0, 24.0, 78.0), (246.0, 178.0, 140.0)],
        [(10.0, 40.0, 52.0), (110.0, 200.0, 180.0)],
        [(92.0, 40.0, 30.0), (250.0, 206.0, 120.0)],
        [(20.0, 26.0, 40.0), (120.0, 150.0, 200.0)],
        [(30.0, 60.0, 40.0), (200.0, 220.0, 140.0)],
        [(70.0, 20.0, 40.0), (240.0, 120.0, 120.0)],
        [(26.0, 22.0, 60.0), (170.0, 140.0, 230.0)],
    ];
    let [high, low] = SKIES[seed % SKIES.len()];
    let mut pixels = Vec::with_capacity(w * h * 3);
    let (moon_x, moon_y) = (w as f32 * (0.25 + 0.08 * (seed % 7) as f32), h as f32 * (0.2 + 0.04 * (seed % 5) as f32));
    let moon = w.min(h) as f32 * 0.13;
    for y in 0..h {
        let (fx, fy) = (y as f32 / h as f32, y as f32);
        for x in 0..w {
            let along = x as f32 / w as f32 * 6.3 + seed as f32;
            let hill = |height: f32, wide: f32| h as f32 * (height + 0.06 * (along * wide).sin());
            let mix = |a: f32, b: f32| a + (b - a) * (fx * 1.4).min(1.0);
            let mut c = (mix(high.0, low.0), mix(high.1, low.1), mix(high.2, low.2));
            if (x as f32 - moon_x).powi(2) + (fy - moon_y).powi(2) < moon * moon {
                c = (250.0, 240.0, 220.0);
            }
            for (height, wide, shade) in [(0.68, 1.3, 0.62), (0.8, 2.1, 0.38)] {
                if fy > hill(height, wide) {
                    c = (high.0 * shade + low.0 * 0.12, high.1 * shade + low.1 * 0.12, high.2 * shade + low.2 * 0.12);
                }
            }
            pixels.extend([c.0 as u8, c.1 as u8, c.2 as u8]);
        }
    }
    Some(encode_png(w, h, &pixels))
}

#[cfg(test)]
mod tests {
    use super::super::DemoHttp;
    use super::*;
    use crate::http::Http;
    use crate::watch::{self, open, streaming, Ask, How, Kind, TitleId, Wanted};

    fn ask(key: &str) -> Ask {
        let name = format!("crumpet-demo-watch-{}-{}", std::process::id(), key.len());
        let cache = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&cache);
        Ask { key: key.into(), language: "en".into(), country: "US".into(), cache, ..Ask::default() }
    }

    #[test]
    fn the_demo_has_movies_and_shows_without_a_key_and_with_one() {
        let http = DemoHttp;
        assert!(streaming::check(&http, KEY).is_ok());
        assert!(streaming::check(&http, "some-other-key-0000").is_err());
        for key in ["", KEY] {
            let ask = ask(key);
            let netflix = watch::services(&http, &ask).remove(0);
            for kind in Kind::BOTH {
                let page = watch::on(&http, &ask, &netflix, Wanted::first(kind)).unwrap();
                assert!(page.titles.len() >= 2, "{key} {kind:?} {page:?}");
                assert_eq!((page.here, page.note), (!key.is_empty(), None));
            }
            assert_eq!(watch::find(&http, &ask, "harbour").unwrap().titles.len(), 1);
            for id in ["movie:9000011", "show:9000031"] {
                let page = watch::details(&http, &ask, TitleId::parse(id).unwrap()).unwrap().unwrap();
                assert!(!page.by.is_empty() && page.cast.len() == 3 && !page.title.about.is_empty(), "{page:?}");
                assert_eq!(page.offers[0].service, "netflix");
                assert!(page.title.min_age.is_some());
                assert!(!open::similar(&http, &ask, &page.title).unwrap().iter().any(|other| other.is(&page.title)));
            }
            let free = watch::services(&http, &ask).into_iter().find(|on| on.id == "wikimedia-commons").unwrap();
            let page = watch::on(&http, &ask, &free, Wanted::first(Kind::Movie)).unwrap();
            assert_eq!((page.titles.len(), page.here), (1, true));
            let film = watch::details(&http, &ask, page.titles[0].id).unwrap().unwrap();
            assert_eq!(film.offers[0].deals[0].how, How::Free);
            assert_eq!(open::new_episodes(&http, &ask, 1_798_545_600).unwrap().len(), 4);
        }
        let page = watch::details(&http, &ask(KEY), TitleId::parse("movie:9000013").unwrap()).unwrap().unwrap();
        let rent = page.offers.iter().find(|offer| offer.service == "apple-tv").unwrap();
        assert_eq!((rent.deals[0].how, rent.deals[0].price.clone()), (How::Rent, Some(("3.99".into(), "USD".into()))));
    }

    #[test]
    fn its_pictures_are_drawn() {
        let at = std::env::temp_dir().join(format!("crumpet-demo-poster-{}.png", std::process::id()));
        for url in [
            "https://static.tvmaze.com/uploads/demo/9000031.jpg",
            "https://cdn.movieofthenight.com/show/9000012/backdrop/demo.jpg",
            "https://commons.wikimedia.org/wiki/Special:FilePath/Demo-9000019.webm?width=500",
        ] {
            DemoHttp.download(url, &at, &mut |_, _| true).unwrap();
            assert!(std::fs::read(&at).unwrap().starts_with(b"\x89PNG"));
        }
        std::fs::remove_file(&at).unwrap();
    }
}
