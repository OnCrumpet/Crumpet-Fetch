//! Project Gutenberg: tens of thousands of books whose copyright has run out in America.
//!
//! * The list: `https://www.gutenberg.org/cache/epub/feeds/pg_catalog.csv.gz` (6 MB, made
//!   anew every week), fetched once a month when somebody searches for a book. "The catalog
//!   data are granted to the public domain" (read on 2026-12-29).
//! * A book is opened at its page, never at one of its files: Project Gutenberg asks for
//!   that, and to be let alone by apps that put its books behind their own front.
//!
//! What is free to read in America may not be in the person's country yet, which its pages
//! say and a client says too.

use super::{librivox, Ask, BookId, Details, Form, Kind, Place, Title, Way, HOUR};
use crate::error::{Error, Result};
use crate::http::Http;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

const LIST: &str = "https://www.gutenberg.org/cache/epub/feeds/pg_catalog.csv.gz";
/// The list is 22 MB unpacked. One ten times that is not it.
const MOST: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Book {
    number: u64,
    name: String,
    by: Vec<String>,
    language: String,
}

/// Where a list was read from, when that was written, and what was in it.
type Known = (PathBuf, SystemTime, Arc<Vec<Book>>);
/// The list as it was last read, so that a search does not unpack it again; held while it
/// is fetched, so that two searches fetch it once.
static READ: Mutex<Option<Known>> = Mutex::new(None);

fn all(http: &dyn Http, ask: &Ask) -> Result<Arc<Vec<Book>>> {
    let file = ask.cache.join("gutenberg.csv.gz");
    let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
    let written = |file: &Path| std::fs::metadata(file).and_then(|meta| meta.modified()).ok();
    let old = written(&file).is_none_or(|at| at.elapsed().is_ok_and(|age| age > 30 * 24 * HOUR));
    if old {
        // Beside it first, and in its place only once it reads as a list. Where that
        // fails, the old one is still there.
        let fresh = ask.cache.join("gutenberg.part");
        let fetched = std::fs::create_dir_all(&ask.cache)
            .map_err(Error::from)
            .and_then(|()| http.download_for_cache(LIST, &fresh, &mut |_, _| true))
            .and_then(|_| parse(&fresh));
        match fetched {
            Ok(_) => std::fs::rename(&fresh, &file)?,
            Err(e) => {
                let _ = std::fs::remove_file(&fresh);
                if written(&file).is_none() {
                    return Err(e);
                }
            }
        }
    }
    let at = written(&file).unwrap_or(SystemTime::UNIX_EPOCH);
    if let Some((_, _, books)) = read.as_ref().filter(|(known, when, _)| *known == file && *when == at) {
        return Ok(books.clone());
    }
    let books = Arc::new(parse(&file)?);
    *read = Some((file, at, books.clone()));
    Ok(books)
}

fn parse(file: &Path) -> Result<Vec<Book>> {
    let mut text = Vec::new();
    flate2::read::GzDecoder::new(std::fs::File::open(file)?).take(MOST).read_to_end(&mut text)?;
    let list = books(&String::from_utf8_lossy(&text));
    let odd = "Project Gutenberg's list was not one"; // (not shown)
    list.ok_or_else(|| Error::Parse(odd.into()))
}

/// The rows of a CSV: cells in quotes may hold commas and line breaks.
fn rows(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut cell)),
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            '\r' => {}
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

fn books(text: &str) -> Option<Vec<Book>> {
    let mut rows = rows(text).into_iter();
    let head = rows.next()?;
    let at = |name: &str| head.iter().position(|cell| cell.trim_start_matches('\u{feff}') == name);
    let (number, kind, name, language, by) = (at("Text#")?, at("Type")?, at("Title")?, at("Language")?, at("Authors")?);
    let book = |row: Vec<String>| {
        let cell = |at: usize| row.get(at).map(|cell| cell.trim());
        // (It lists sound recordings, pictures and data too.)
        (cell(kind)? == "Text").then_some(())?; // (not shown)
        Some(Book {
            number: cell(number)?.parse().ok()?,
            // A subtitle stands on a line of its own.
            name: cell(name)?.split_whitespace().collect::<Vec<_>>().join(" "),
            by: cell(by)?.split(';').filter_map(person).collect(),
            language: cell(language)?.split(';').next().unwrap_or_default().trim().to_string(),
        })
    };
    let books: Vec<Book> = rows.filter_map(book).filter(|book| !book.name.is_empty()).collect();
    (!books.is_empty()).then_some(books)
}

/// "Jefferson, Thomas, 1743-1826" is Thomas Jefferson. Who only translated or drew has
/// that in brackets, and is not a writer of it.
fn person(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.ends_with(']') {
        return None;
    }
    let mut parts: Vec<&str> = text.split(',').map(str::trim).collect();
    if parts.len() > 1 && parts.last().is_some_and(|last| last.chars().any(|c| c.is_ascii_digit())) {
        parts.pop();
    }
    // (The full first names stand in brackets after their letters: "Wells, H. G. (Herbert George)".)
    let first = parts.get(1).map(|first| first.split('(').next().unwrap_or_default().trim());
    Some(match first.filter(|first| !first.is_empty()) {
        Some(first) => format!("{first} {}", parts[0]),
        None => parts[0].to_string(),
    })
}

impl Book {
    fn title(&self) -> Title {
        Title {
            id: BookId { kind: Kind::Book, place: Place::Gutenberg, number: self.number },
            form: Form::Book,
            name: self.name.clone(),
            by: self.by.clone(),
            // (The list has the day it was put up, which is not the book's.)
            year: None,
            about: String::new(),
            cover: None,
            score: None,
            min_age: None,
        }
    }
}

/// The page of a book there.
pub(super) fn way(number: u64, language: &str) -> Way {
    Way {
        name: Place::Gutenberg.label().into(),
        url: format!("https://www.gutenberg.org/ebooks/{number}"),
        language: language.to_string(),
    }
}

pub(super) fn find(http: &dyn Http, ask: &Ask, words: &str, most: usize) -> Result<Vec<Title>> {
    // (The demo's books are all in the other list.)
    if ask.made_up || !ask.uses(Place::Gutenberg) {
        return Ok(Vec::new());
    }
    let own = crate::meta::wikidata::language_code(&ask.language);
    let books = all(http, ask)?;
    let mut found: Vec<(u8, bool, &Book)> = books
        .iter()
        .filter_map(|book| Some((super::fits(&book.name, &book.by, words)?, book.language != own, book)))
        .collect();
    found.sort_by_key(|(fit, foreign, _)| (*fit, *foreign));
    Ok(found.into_iter().take(most).map(|(_, _, book)| book.title()).collect())
}

pub fn details(http: &dyn Http, ask: &Ask, id: BookId) -> Result<Details> {
    let books = all(http, ask)?;
    let book = books.iter().find(|book| book.number == id.number).ok_or_else(|| super::gone(id))?;
    let way = way(book.number, &book.language);
    let page = way.url.clone();
    let mut ways = vec![way];
    ways.extend(librivox::of(ask, &book.name, &book.by, &book.language));
    Ok(Details {
        title: book.title(),
        also: Vec::new(),
        genres: Vec::new(),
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

#[cfg(test)]
pub(super) fn parsed(text: &str) -> Vec<(u64, String, Vec<String>, String)> {
    let books = books(text).unwrap_or_default();
    books.into_iter().map(|book| (book.number, book.name, book.by, book.language)).collect()
}
