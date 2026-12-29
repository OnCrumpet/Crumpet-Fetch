//! LibriVox: audiobooks of older books, read by volunteers. The recordings, the texts
//! about them and the covers are in the public domain, "to use however they wish (even to
//! sell them)" (read on 2026-12-29).
//!
//! The list of them all comes with Fetch (`data/librivox.tsv.gz`, made by
//! `scripts/books.py`): LibriVox's own search finds a title only by how it begins. It is in
//! the order of how many people keep the book on their shelves at Open Library.
//!
//! * One of them: `https://librivox.org/api/feed/audiobooks/?id=47&format=json&extended=1`

use super::{Ask, BookId, Details, Form, Kind, Page, Place, Title, Way, HOUR};
use crate::error::Result;
use crate::http::Http;
use crate::meta::wikidata::language_code;
use serde::Deserialize;
use serde_json::Value;
use std::sync::OnceLock;

const AT_ONCE: usize = 40;
const SITE: &str = "https://librivox.org/";

struct Row {
    number: u64,
    name: &'static str,
    by: &'static str,
    language: &'static str,
    minutes: u32,
    year: Option<u16>,
    page: &'static str,
    cover: &'static str,
}

fn all(ask: &Ask) -> &'static [Row] {
    static LIST: OnceLock<Vec<Row>> = OnceLock::new();
    static MADE_UP: OnceLock<Vec<Row>> = OnceLock::new();
    if ask.made_up {
        return MADE_UP.get_or_init(|| crate::demo::books::AUDIOBOOKS.lines().filter_map(row).collect());
    }
    LIST.get_or_init(|| super::table(include_bytes!("../../data/librivox.tsv.gz")).filter_map(row).collect())
}

fn row(line: &'static str) -> Option<Row> {
    let mut parts = line.split('\t');
    let mut next = || parts.next();
    Some(Row {
        number: next()?.parse().ok()?,
        name: next()?,
        by: next()?,
        language: next()?,
        minutes: next()?.parse().ok()?,
        year: next()?.parse().ok(),
        page: next()?,
        cover: next()?,
    })
}

impl Row {
    fn makers(&self) -> Vec<String> {
        self.by.split(';').filter(|by| !by.is_empty()).map(str::to_string).collect()
    }

    fn title(&self) -> Title {
        Title {
            id: BookId { kind: Kind::Audiobook, place: Place::LibriVox, number: self.number },
            form: Form::Audiobook,
            name: self.name.to_string(),
            by: self.makers(),
            year: self.year,
            about: String::new(),
            cover: (!self.cover.is_empty()).then(|| format!("https://archive.org/download/{}", self.cover)),
            score: None,
            min_age: None,
        }
    }

    fn way(&self) -> Way {
        Way {
            name: Place::LibriVox.label().into(),
            url: format!("{SITE}{}", self.page),
            language: self.language.to_string(),
        }
    }
}

/// Those in the person's language first, then those in English: the others are not theirs
/// to listen to, and are found by name.
pub fn popular(ask: &Ask, page: u32) -> Page {
    let own = language_code(&ask.language);
    let english = (own != "en").then_some("en"); // (not shown)
    let spoken = |language: &'static str| all(ask).iter().filter(move |row| row.language == language);
    let theirs = all(ask).iter().filter(|row| row.language == own);
    let rows: Vec<&Row> = theirs.chain(english.into_iter().flat_map(spoken)).collect();
    let start = (page as usize - 1).saturating_mul(AT_ONCE);
    let titles = rows.iter().skip(start).take(AT_ONCE).map(|row| row.title()).collect();
    Page::of(titles, ask, page, rows.len() > start.saturating_add(AT_ONCE))
}

pub fn find(ask: &Ask, words: &str) -> Page {
    let own = language_code(&ask.language);
    let fit = |row: &&'static Row| super::fits(row.name, &row.makers(), words);
    let mut found: Vec<(u8, bool, &Row)> =
        all(ask).iter().filter_map(|row| Some((fit(&row)?, row.language != own, row))).collect();
    // (What fits equally well stays in the list's order, the best known first.)
    found.sort_by_key(|(fit, foreign, _)| (*fit, *foreign));
    let more = found.len() > AT_ONCE;
    Page::of(found.iter().take(AT_ONCE).map(|(_, _, row)| row.title()).collect(), ask, 1, more)
}

/// A recording of this book, by its name and one of its writers.
pub(super) fn of(ask: &Ask, name: &str, by: &[String], language: &str) -> Option<Way> {
    if !ask.uses(Place::LibriVox) {
        return None;
    }
    let (name, own) = (crate::meta::plain_name(name), language_code(language));
    let writers: Vec<String> = by.iter().map(|by| crate::meta::plain_name(by)).collect();
    let same = |row: &&Row| {
        crate::meta::plain_name(row.name) == name
            && row.makers().iter().any(|by| writers.contains(&crate::meta::plain_name(by)))
    };
    let mut found: Vec<&Row> = all(ask).iter().filter(same).collect();
    found.sort_by_key(|row| (row.language != own, row.language != "en")); // (not shown)
    found.first().map(|row| row.way())
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Book {
    description: String,
    genres: Vec<Genre>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Genre {
    name: String,
}

pub fn details(http: &dyn Http, ask: &Ask, id: BookId) -> Result<Details> {
    let row = all(ask).iter().find(|row| row.number == id.number).ok_or_else(|| super::gone(id))?;
    // What is said about it is asked for. Without an answer the page is there all the same.
    let url = format!("{SITE}api/feed/audiobooks/?id={}&format=json&extended=1", id.number);
    let answer = ask.keeping(http, 7 * 24 * HOUR).get(&url).ok();
    let answer = answer.and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let book = answer.and_then(|answer| serde_json::from_value(answer.pointer("/books/0")?.clone()).ok());
    let book: Book = book.unwrap_or_default();
    let way = row.way();
    Ok(Details {
        title: Title { about: crate::source::flathub::strip_html(&book.description).trim().into(), ..row.title() },
        also: Vec::new(),
        genres: book.genres.into_iter().map(|genre| genre.name).collect(),
        publishers: Vec::new(),
        status: String::new(),
        complete: None,
        minutes: Some(row.minutes).filter(|minutes| *minutes > 0),
        page: way.url.clone(),
        ways: vec![way],
        feed: None,
        from: Vec::new(),
    })
}
