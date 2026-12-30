//! MangaUpdates: manga, webcomics and light novels, with who made them, what people make
//! of them, and links to their official translations.
//!
//! * `POST https://api.mangaupdates.com/v1/series/search`, 25 at a time
//! * `GET …/v1/series/{id}`
//!
//! Its rules (read on 2026-12-29): name the app that asks, keep answers, credit it with a
//! link, no copy of the whole. "Commercial use is discouraged but not prohibited."
//!
//! It also lists who puts up translations without leave. Those lists are never asked for,
//! and a link in a description is only taken where it leads to one of [`official`]'s
//! places.
//!
//! [Tried on 2026-12-29: 23 of the 25 most read series had such links, 12 of them to
//! WEBTOON.]

use super::{official, webtoon, Ask, BookId, Details, Form, Kind, Page, Place, Score, Title, HOUR};
use crate::error::Result;
use crate::http::Http;
use serde::Deserialize;
use serde_json::{json, Value};

const API: &str = "https://api.mangaupdates.com/v1/series";
/// It gives no more at once, whatever is asked for.
const AT_ONCE: usize = 25;
/// A score from fewer people than this says little, and a series fewer have scored is on
/// the week's list by chance.
const ENOUGH: u32 = 30;
/// What is never shown, whatever the person has chosen: drawings of children for adults,
/// and pornography.
const NEVER: [&str; 3] = ["Lolicon", "Shotacon", "Hentai"]; // (not shown)

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Record {
    series_id: u64,
    title: String,
    url: String,
    description: Option<String>,
    image: Option<Image>,
    #[serde(rename = "type")]
    kind: Option<String>,
    year: Option<String>,
    bayesian_rating: Option<f32>,
    rating_votes: Option<u32>,
    genres: Vec<Genre>,
    // Only on a series' own page:
    associated: Vec<Name>,
    status: Option<String>,
    completed: Option<bool>,
    authors: Vec<Person>,
    publishers: Vec<Publisher>,
    recommendations: Vec<Other>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Image {
    url: Pictures,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Pictures {
    original: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Genre {
    genre: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Name {
    title: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Person {
    name: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Publisher {
    publisher_name: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Other {
    series_id: u64,
}

impl Image {
    fn address(&self) -> Option<String> {
        self.url.original.clone().filter(|url| url.starts_with("https://cdn.mangaupdates.com/"))
    }
}

impl Record {
    fn is(&self, genre: &str) -> bool {
        self.genres.iter().any(|known| known.genre == genre)
    }

    /// The youngest age its genres say it is for.
    fn min_age(&self) -> Option<u8> {
        if self.is("Adult") || self.is("Smut") {
            Some(18)
        } else if self.is("Mature") {
            Some(17)
        } else if self.is("Ecchi") {
            Some(16)
        } else {
            None
        }
    }

    fn title(&self) -> Option<Title> {
        let form = match self.kind.as_deref().unwrap_or_default() {
            "Manga" => Form::Manga,      // (not shown)
            "Manhwa" => Form::Manhwa,    // (not shown)
            "Manhua" => Form::Manhua,    // (not shown)
            "Novel" => Form::LightNovel, // (not shown)
            // (Made by fans, mostly of others' characters.)
            "Doujinshi" => return None, // (not shown)
            _ => Form::Comic,
        };
        let name = unescaped(self.title.trim());
        if self.series_id == 0 || name.is_empty() || NEVER.iter().any(|genre| self.is(genre)) {
            return None;
        }
        let voted = self.rating_votes.unwrap_or_default() >= ENOUGH;
        let score = self.bayesian_rating.filter(|of_ten| voted && (0.1..=10.0).contains(of_ten));
        let mut by: Vec<String> = Vec::new();
        for person in &self.authors {
            // (Who writes and draws a series is listed twice.)
            if !person.name.is_empty() && !by.contains(&person.name) {
                by.push(person.name.clone());
            }
        }
        Some(Title {
            id: BookId { kind: Kind::Comic, place: Place::MangaUpdates, number: self.series_id },
            form,
            name,
            by,
            year: self.year.as_deref().and_then(super::year),
            about: about(self.description.as_deref().unwrap_or_default()),
            cover: self.image.as_ref().and_then(Image::address),
            score: score.map(|of_ten| Score { of_100: (of_ten * 10.0).round() as u8, from: Place::MangaUpdates }),
            min_age: self.min_age(),
        })
    }
}

fn unescaped(text: &str) -> String {
    text.replace("&quot;", "\"").replace("&#039;", "'").replace("&#39;", "'").replace("&lt;", "<").replace("&amp;", "&")
}

/// The words of a description: up to where its links and notes begin, without the marks it
/// is written with and without the line that says whose words they are.
fn about(description: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for line in description.lines() {
        let line = line.trim();
        let heading = line.starts_with("**") && line.contains(':');
        if heading || line.starts_with('#') || line.contains("](http") || line.starts_with("---") {
            if words.iter().any(|line| !line.is_empty()) {
                break;
            }
            continue;
        }
        let from = words.iter().all(String::is_empty) && line.starts_with("From ") && line.ends_with(':'); // (not shown)
        if !from {
            words.push(unescaped(&line.replace("**", "").replace("__", "").replace('\\', "")));
        }
    }
    let mut text = words.join("\n").trim().to_string();
    while text.contains("\n\n\n") {
        text = text.replace("\n\n\n", "\n\n");
    }
    text
}

fn search(http: &dyn Http, ask: &Ask, body: Value) -> Result<Vec<Record>> {
    #[derive(Deserialize)]
    struct Answer {
        results: Vec<Hit>,
    }
    #[derive(Deserialize)]
    struct Hit {
        record: Value,
    }
    let answer = ask.keeping(http, 24 * HOUR).post_json(&format!("{API}/search"), &body.to_string())?;
    let answer: Answer = serde_json::from_str(&answer)?;
    // (One entry that is not as expected does not lose the others.)
    Ok(answer.results.into_iter().filter_map(|hit| serde_json::from_value(hit.record).ok()).collect())
}

/// The series most read this week that have an official translation. Without the suggestive
/// ones: this is on a home page, which on a TV is anybody's. A search finds them.
pub fn popular(http: &dyn Http, ask: &Ask, page: u32) -> Result<Page> {
    let body = json!({
        "orderby": "week_pos",
        "licensed": "yes",
        "filter_types": ["Novel", "Doujinshi", "Artbook"],
        "exclude_genre": [NEVER[0], NEVER[1], NEVER[2], "Adult", "Smut", "Ecchi"],
        "page": page,
        "perpage": AT_ONCE,
    });
    let records = search(http, ask, body)?;
    let more = records.len() == AT_ONCE;
    let known = records.iter().filter(|record| record.rating_votes.unwrap_or_default() >= ENOUGH);
    Ok(Page::of(known.filter_map(Record::title).collect(), ask, page, more))
}

pub fn find(http: &dyn Http, ask: &Ask, words: &str) -> Result<Page> {
    let body = json!({ "search": words, "filter_types": ["Doujinshi"], "perpage": AT_ONCE });
    let mut titles: Vec<Title> = search(http, ask, body)?.iter().filter_map(Record::title).collect();
    // The ones called exactly that first; its own order is kept otherwise, as it also
    // finds a series by its other names.
    titles.sort_by_key(|title| super::fits(&title.name, &[], words).unwrap_or(2));
    Ok(Page::of(titles, ask, 1, false))
}

fn record(http: &dyn Http, ask: &Ask, number: u64) -> Result<Record> {
    Ok(serde_json::from_str(&ask.keeping(http, 24 * HOUR).get(&format!("{API}/{number}"))?)?)
}

pub fn details(http: &dyn Http, ask: &Ask, id: BookId) -> Result<Details> {
    let record = record(http, ask, id.number)?;
    let title = record.title().ok_or_else(|| super::gone(id))?;
    let ways = official::ways(record.description.as_deref().unwrap_or_default(), &ask.language);
    let mut publishers: Vec<String> = Vec::new();
    // (Its translation's first.)
    let mut all: Vec<&Publisher> = record.publishers.iter().collect();
    all.sort_by_key(|publisher| publisher.kind != "English"); // (not shown)
    for publisher in all {
        if !publisher.publisher_name.is_empty() && !publishers.contains(&publisher.publisher_name) {
            publishers.push(publisher.publisher_name.clone());
        }
    }
    Ok(Details {
        also: record.associated.iter().map(|name| unescaped(&name.title)).filter(|name| !name.is_empty()).collect(),
        genres: record.genres.iter().map(|genre| genre.genre.clone()).collect(),
        publishers,
        status: record.status.as_deref().and_then(|status| status.lines().next()).unwrap_or_default().trim().into(),
        complete: record.completed,
        minutes: None,
        feed: ways.iter().find_map(|way| webtoon::feed_of(&way.url)),
        ways,
        from: Vec::new(),
        page: Some(record.url).filter(|url| url.starts_with("https://www.mangaupdates.com/")).unwrap_or_default(),
        title,
    })
}

/// What people who read this read too, each asked for on its own: for the bottom of a
/// page, once the rest of it is there.
pub fn similar(http: &dyn Http, ask: &Ask, id: BookId, most: usize) -> Result<Vec<Title>> {
    let others = record(http, ask, id.number)?.recommendations;
    let numbers = others.iter().map(|other| other.series_id).filter(|number| *number > 0).take(most);
    let titles = numbers.filter_map(|number| record(http, ask, number).ok()?.title());
    Ok(titles.filter(|title| !ask.leaves_out(title.min_age)).collect())
}
