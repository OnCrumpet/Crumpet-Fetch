//! Hardcover: every book, new ones too, with the person's own key from
//! `https://hardcover.app/account/api`.
//!
//! * `POST https://api.hardcover.app/v1/graphql`, `Authorization: Bearer <key>`:
//!   `search(query:, query_type: "Book", per_page:, page:) { results }`
//!
//! Its rules (read on 2026-12-29): an app that earns money may use what it says of books,
//! and people's ratings only added up and named as Hardcover's; no reviews, lists or
//! shelves of theirs. Covers were put up by its users. 60 requests a minute, 5,000 a day.
//!
//! [Written from its documentation on 2026-12-29. Nobody had a key: not tried for real.]

use super::{gutenberg, librivox, Ask, BookId, Details, Form, Kind, Page, Place, Score, Title, Way};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::told::Told;
use serde::Deserialize;
use serde_json::{json, Value};

const API: &str = "https://api.hardcover.app/v1/graphql";
const AT_ONCE: u32 = 25;
/// A score from fewer people than this says little.
const ENOUGH: u32 = 20;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Book {
    /// (A number, or one in quotes.)
    id: Value,
    title: String,
    slug: String,
    author_names: Vec<String>,
    release_year: Option<u16>,
    description: Option<String>,
    rating: Option<f32>,
    ratings_count: Option<u32>,
    genres: Vec<String>,
    image: Option<Image>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Image {
    url: Option<String>,
}

impl Book {
    fn number(&self) -> Option<u64> {
        let number = self.id.as_u64().or_else(|| self.id.as_str()?.parse().ok())?;
        (number > 0).then_some(number)
    }

    fn title(&self) -> Option<Title> {
        let name = Some(self.title.trim()).filter(|name| !name.is_empty())?;
        let voted = self.ratings_count.unwrap_or_default() >= ENOUGH;
        let score = self.rating.filter(|of_five| voted && (0.1..=5.0).contains(of_five));
        let adult = |genre: &String| genre.eq_ignore_ascii_case("erotica"); // (not shown)
        Some(Title {
            id: BookId { kind: Kind::Book, place: Place::Hardcover, number: self.number()? },
            form: Form::Book,
            name: name.to_string(),
            by: self.author_names.clone(),
            year: self.release_year,
            about: self.description.clone().unwrap_or_default().trim().to_string(),
            cover: self
                .image
                .as_ref()
                .and_then(|image| image.url.clone())
                .filter(|url| super::official::host(url).is_some_and(|host| host.ends_with(".hardcover.app"))),
            score: score.map(|of_five| Score { of_100: (of_five * 20.0).round() as u8, from: Place::Hardcover }),
            min_age: self.genres.iter().any(adult).then_some(18),
        })
    }

    /// Its page there. (The name of it goes into the address, so it has to be a plain one.)
    fn page(&self) -> String {
        let plain = !self.slug.is_empty() && self.slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        if plain {
            format!("https://hardcover.app/books/{}", self.slug)
        } else {
            "https://hardcover.app/".into()
        }
    }
}

fn ask_it(http: &dyn Http, ask: &Ask, query: &str, variables: Value) -> Result<Value> {
    // (What is copied from its page begins with the word already.)
    let key = ask.key.trim();
    let key = key.strip_prefix("Bearer ").unwrap_or(key).trim();
    let body = json!({ "query": query, "variables": variables }).to_string();
    let text = http.post_signed(API, &format!("Bearer {key}"), &body).map_err(|e| match e {
        Error::Status { code: 401 | 403, .. } => {
            Told::new("Hardcover doesn't accept your key. It may have run out: make a new one.").into()
        }
        e => e,
    })?;
    let answer: Value = serde_json::from_str(&text)?;
    // (A question it could not answer comes back as a success with errors in it.)
    answer.get("data").filter(|data| !data.is_null()).cloned().ok_or_else(|| {
        Error::Parse("Hardcover did not answer as it does".into()) // (not shown)
    })
}

fn search(http: &dyn Http, ask: &Ask, words: &str) -> Result<Vec<Book>> {
    let query = "query Books($words: String!, $most: Int!) { \
                 search(query: $words, query_type: \"Book\", per_page: $most, page: 1) { results } }";
    let data = ask_it(http, ask, query, json!({ "words": words, "most": AT_ONCE }))?;
    let hits = data.pointer("/search/results/hits").and_then(Value::as_array);
    let hits = hits.ok_or_else(|| Error::Parse("Hardcover's search did not answer as it does".into()))?; // (not shown)
    Ok(hits.iter().filter_map(|hit| serde_json::from_value(hit.get("document")?.clone()).ok()).collect())
}

pub fn find(http: &dyn Http, ask: &Ask, words: &str) -> Result<Page> {
    let titles = search(http, ask, words)?.iter().filter_map(Book::title).collect();
    Ok(Page::of(titles, ask, 1, false))
}

pub fn details(http: &dyn Http, ask: &Ask, id: BookId) -> Result<Details> {
    let query = "query Book($id: Int!) { books_by_pk(id: $id) { id title slug release_year description rating \
                 ratings_count image { url } contributions { author { name } } } }";
    let data = ask_it(http, ask, query, json!({ "id": id.number }))?;
    let found = data.get("books_by_pk").filter(|book| !book.is_null()).ok_or_else(|| super::gone(id))?;
    let mut book: Book = serde_json::from_value(found.clone())?;
    let writers = found.get("contributions").and_then(Value::as_array).into_iter().flatten();
    book.author_names = writers.filter_map(|one| Some(one.pointer("/author/name")?.as_str()?.to_string())).collect();
    // What it is about, and so whom it is for, only its search says.
    let known = search(http, ask, &book.title).ok();
    let known = known.and_then(|all| all.into_iter().find(|other| other.number() == Some(id.number)));
    let rated = known.is_some();
    book.genres = known.map(|other| other.genres).unwrap_or_default();
    let mut title = book.title().ok_or_else(|| super::gone(id))?;
    if !rated && ask.policy.family_mode {
        // (Not known is not taken for harmless.)
        title.min_age = Some(18);
    }
    let page = book.page();
    // Free to read or hear, where it is old enough; no connection is no reason to have no page.
    let same = |other: &Title| {
        super::plain(&other.name) == super::plain(&title.name)
            && other.by.iter().any(|by| title.by.iter().any(|own| super::plain(by) == super::plain(own)))
    };
    let old = title.year.is_none_or(|year| year < 1932);
    let free = if old { gutenberg::find(http, ask, &title.name, 10).unwrap_or_default() } else { Vec::new() };
    let mut ways: Vec<Way> =
        free.iter().find(|other| same(other)).map(|other| gutenberg::way(other.id.number, "")).into_iter().collect();
    ways.extend(librivox::of(ask, &title.name, &title.by, &ask.language));
    ways.push(Way { name: Place::Hardcover.label().into(), url: page.clone(), language: String::new() });
    Ok(Details {
        title,
        also: Vec::new(),
        genres: book.genres,
        publishers: Vec::new(),
        status: String::new(),
        complete: None,
        minutes: None,
        ways,
        feed: None,
        from: Vec::new(),
        page,
    })
}
