//! The books most people keep on their shelves at Open Library, from a list that comes with
//! Fetch (`data/books.tsv.gz`, made by `scripts/books.py`). Its web service is not asked by
//! anybody's device: it is "not intended to serve as a data backend for third-party
//! services" (read on 2026-12-29). Only its covers are, by their numbers.
//!
//! What is said about a book is Wikipedia's, through the item Wikidata has for it, in the
//! person's language. Open Library's own descriptions are publishers' words, and are left
//! where they are.

use super::shelf::Name;
use super::{gutenberg, librivox, Ask, BookId, Details, Form, Kind, Page, Place, Title, Way, HOUR};
use crate::error::Result;
use crate::http::Http;
use crate::meta::{wikidata, wikipedia};
use std::collections::BTreeMap;
use std::sync::OnceLock;

const AT_ONCE: usize = 40;

struct Row {
    number: u64,
    name: &'static str,
    by: &'static str,
    year: Option<u16>,
    cover: &'static str,
    /// Its number at Project Gutenberg, where it is there.
    gutenberg: Option<u64>,
    /// The youngest age it is for, by what its subjects say.
    age: Option<u8>,
    /// What it is called in other languages: `de=Der Vorleser|fr=Le liseur`.
    called: &'static str,
}

fn all(ask: &Ask) -> &'static [Row] {
    static LIST: OnceLock<Vec<Row>> = OnceLock::new();
    static MADE_UP: OnceLock<Vec<Row>> = OnceLock::new();
    if ask.made_up {
        return MADE_UP.get_or_init(|| crate::demo::books::BOOKS.lines().filter_map(row).collect());
    }
    LIST.get_or_init(|| super::table(include_bytes!("../../data/books.tsv.gz")).filter_map(row).collect())
}

fn row(line: &'static str) -> Option<Row> {
    let mut parts = line.split('\t');
    let mut next = || parts.next();
    Some(Row {
        number: next()?.parse().ok()?,
        name: next()?,
        by: next()?,
        year: next()?.parse().ok(),
        cover: next()?,
        gutenberg: next()?.parse().ok(),
        age: next()?.parse().ok(),
        called: next()?,
    })
}

impl Row {
    fn makers(&self) -> Vec<String> {
        self.by.split(';').filter(|by| !by.is_empty()).map(str::to_string).collect()
    }

    fn names(&self) -> impl Iterator<Item = (&'static str, &'static str)> {
        self.called.split('|').filter_map(|one| one.split_once('='))
    }

    /// Its name in this language, where it has come out in it.
    fn name_in(&self, language: &str) -> &'static str {
        self.names().find(|(code, _)| *code == language).map_or(self.name, |(_, name)| name)
    }

    fn title(&self, language: &str) -> Title {
        Title {
            id: BookId { kind: Kind::Book, place: Place::OpenLibrary, number: self.number },
            form: Form::Book,
            name: self.name_in(language).to_string(),
            by: self.makers(),
            year: self.year,
            about: String::new(),
            cover: (!self.cover.is_empty())
                .then(|| format!("https://covers.openlibrary.org/b/id/{}-L.jpg", self.cover)),
            score: None,
            min_age: self.age,
        }
    }

    fn page(&self) -> String {
        format!("https://openlibrary.org/works/OL{}W", self.number)
    }
}

/// Without those for adults, which are found by name. In Family mode only what is known to be
/// for children or young people: nobody says for whom most books are.
pub fn popular(ask: &Ask, page: u32) -> Page {
    let language = wikidata::language_code(&ask.language);
    let family = ask.policy.family_mode;
    let fits = |row: &&Row| row.age.map_or(!family, |age| age < 18);
    let start = (page as usize - 1).saturating_mul(AT_ONCE);
    let mut rows = all(ask).iter().filter(fits).skip(start).peekable();
    let titles = rows.by_ref().take(AT_ONCE).map(|row| row.title(&language)).collect();
    Page::of(titles, ask, page, rows.peek().is_some())
}

/// Books by name or writer: the well-known ones, then Project Gutenberg's.
pub fn find(http: &dyn Http, ask: &Ask, words: &str) -> Result<Page> {
    let language = wikidata::language_code(&ask.language);
    let fit = |row: &Row| {
        let names = std::iter::once(row.name).chain(row.names().map(|(_, name)| name));
        names.filter_map(|name| super::fits(name, &row.makers(), words)).min()
    };
    let list = if ask.uses(Place::OpenLibrary) { all(ask) } else { &[] };
    let mut found: Vec<(u8, &Row)> = list.iter().filter_map(|row| Some((fit(row)?, row))).collect();
    found.sort_by_key(|(fit, _)| *fit);
    found.truncate(AT_ONCE);
    let known: Vec<u64> = found.iter().filter_map(|(_, row)| row.gutenberg).collect();
    let mut titles: Vec<Title> = found.iter().map(|(_, row)| row.title(&language)).collect();
    match gutenberg::find(http, ask, words, AT_ONCE) {
        Ok(free) => titles.extend(free.into_iter().filter(|title| !known.contains(&title.id.number))),
        // (Without a connection the well-known ones are found all the same. That there is
        // none of them says nothing of what could not be looked in.)
        Err(e) if titles.is_empty() => return Err(e),
        Err(_) => {}
    }
    Ok(Page::of(titles, ask, 1, false))
}

pub fn details(http: &dyn Http, ask: &Ask, id: BookId) -> Result<Details> {
    let row = all(ask).iter().find(|row| row.number == id.number).ok_or_else(|| super::gone(id))?;
    let mut details = Details {
        title: row.title(&wikidata::language_code(&ask.language)),
        also: Vec::new(),
        genres: Vec::new(),
        publishers: Vec::new(),
        status: String::new(),
        complete: None,
        minutes: None,
        ways: Vec::new(),
        feed: None,
        from: Vec::new(),
        page: row.page(),
    };
    details.ways.extend(row.gutenberg.map(|number| gutenberg::way(number, "")));
    details.ways.extend(librivox::of(ask, row.name, &row.makers(), &ask.language));
    details.ways.push(Way { name: Place::OpenLibrary.label().into(), url: row.page(), language: String::new() });
    // Its name and what it is about in the person's language. Without an answer the page is
    // there all the same.
    let _ = tell(http, ask, row, &mut details);
    if details.title.name != row.name {
        details.also.push(row.name.to_string());
    }
    Ok(details)
}

fn tell(http: &dyn Http, ask: &Ask, row: &Row, details: &mut Details) -> Result<()> {
    let kept = ask.keeping(http, 7 * 24 * HOUR);
    let language = wikidata::language_code(&ask.language);
    // (P648: Open Library's number.)
    let items = wikidata::holding(&kept, &[format!("P648=OL{}W", row.number)])?;
    let [item] = items.as_slice() else { return Ok(()) };
    let entities = wikidata::entities(&kept, std::slice::from_ref(item), &language)?;
    let Some(entity) = entities.first() else { return Ok(()) };
    // (Some of the numbers there are at the wrong book: a sequel's at the first one, a
    // translation's at the translation. The names have to be the same in some language.)
    let label = |code: &str| wikidata::text_in(entity, "labels", code);
    let same = |code: &str, name: &str| label(code).is_some_and(|label| Name::of(&label).is(&Name::of(name)));
    if !same("en", row.name) && !row.names().any(|(code, name)| same(code, name)) {
        return Ok(());
    }
    // (Asked for a language it does not have, it answers in English.)
    if row.name_in(&language) == row.name {
        if let Some(name) = label(&language) {
            details.title.name = name;
        }
    }
    let of = |code: &str| Some(entity.pointer(&format!("/sitelinks/{code}wiki/title"))?.as_str()?.to_string());
    let articles: BTreeMap<String, String> =
        [language.as_str(), "en"].iter().filter_map(|code| Some((code.to_string(), of(code)?))).collect(); // (not shown)
    if let Some(about) = wikipedia::opening(&kept, &articles, &language)? {
        details.title.about = about.text;
        details.from.push(about.credit);
    }
    // (P136: its genres.)
    let genres = wikidata::items(entity, "P136");
    let names = wikidata::labels(&kept, &genres, &language)?;
    details.genres = genres.iter().filter_map(|genre| names.get(genre).cloned()).collect();
    Ok(())
}
