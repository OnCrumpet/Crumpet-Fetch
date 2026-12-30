//! OPDS, the way book servers and free libraries hand out what they have: a page of
//! titles, or of folders with more pages in them, each at an address of its own.
//! <https://specs.opds.io/opds-1.2>
//!
//! Version 1 is read, which is Atom (XML): Calibre, Calibre-Web, Kavita, Komga, Kiwix and
//! most others speak it. Version 2 (JSON) is not.
//!
//! What is behind an entry (its file) is never fetched here: a client opens the title's page
//! where there is one, and else the file's address in the browser.
//!
//! [Read for real on 2026-12-29: Calibre-Web 0.6 and Kavita 0.9.2 in containers, Kiwix's
//! library, and Standard Ebooks' newest books. Not Calibre's own server.]

use super::{Ask, Kind, HOUR};
use crate::error::{Error, Result};
use crate::http::{address_from, Http};

/// A catalogue anybody may look through, without a sign-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Public {
    /// What a client's list of plugins calls it: `books:kiwix`.
    pub plugin: &'static str,
    pub name: &'static str,
    pub feed: &'static str,
    pub page: &'static str,
}

/// * Standard Ebooks: its fifteen newest are for everyone; the rest of its feeds are for
///   its members, and are not asked for.
/// * Kiwix: Wikipedia and others, whole, to read without a connection.
pub const PUBLIC: [Public; 2] = [
    Public {
        plugin: "books:standard-ebooks", // (not shown)
        name: "Standard Ebooks",         // (not shown)
        feed: "https://standardebooks.org/feeds/atom/new-releases",
        page: "https://standardebooks.org/",
    },
    Public {
        plugin: "books:kiwix", // (not shown)
        name: "Kiwix",
        feed: "https://library.kiwix.org/catalog/v2/entries?count=60",
        page: "https://library.kiwix.org/",
    },
];

/// A page of a catalogue.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Feed {
    pub title: String,
    pub entries: Vec<Entry>,
    /// The page after this one.
    pub next: Option<String>,
    /// Where it lists what came last, if it says.
    pub newest: Option<String>,
    /// Where to search it, with `{searchTerms}` for the words.
    pub search: Option<String>,
}

/// A title, or a folder with more in it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub by: Vec<String>,
    pub year: Option<u16>,
    pub about: String,
    pub cover: Option<String>,
    /// `en`, `deu`: as the catalogue writes it.
    pub language: String,
    /// The feed this leads to, for a folder (or a series).
    pub inside: Option<String>,
    /// Its page, to be opened in a browser.
    pub page: Option<String>,
    pub files: Vec<File>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub url: String,
    /// `application/epub+zip`.
    pub sort: String,
}

impl Entry {
    /// By what its files are. A folder has none.
    pub fn kind(&self) -> Option<Kind> {
        let sorts = || self.files.iter().map(|file| file.sort.as_str());
        let comic = |sort: &str| ["cbz", "cbr", "cb7", "comicbook"].iter().any(|part| sort.contains(part)); // (not shown)
        if self.files.is_empty() {
            None
        } else if sorts().any(comic) {
            Some(Kind::Comic)
        } else if sorts().all(|sort| sort.starts_with("audio/") || sort.contains("audiobook")) {
            Some(Kind::Audiobook)
        } else {
            Some(Kind::Book)
        }
    }
}

/// A piece of XML: its name without what is before the colon, and what is in it. Words are
/// a piece without a name, so that they stay in their places between the others.
#[derive(Default)]
struct Node<'a> {
    name: &'a str,
    given: Vec<(&'a str, String)>,
    text: String,
    inside: Vec<Node<'a>>,
}

impl<'a> Node<'a> {
    fn all<'b>(&'b self, name: &'b str) -> impl Iterator<Item = &'b Node<'a>> {
        self.inside.iter().filter(move |node| node.name == name)
    }

    fn given(&self, name: &str) -> &str {
        self.given.iter().find(|(known, _)| *known == name).map_or("", |(_, value)| value.as_str())
    }

    /// All the words in it, also those in the pieces inside.
    fn words(&self) -> String {
        let mut said = self.text.clone();
        self.inside.iter().for_each(|node| said.push_str(&node.words()));
        // (These end a line; the others stand in the middle of one.)
        if ["p", "br", "div", "li", "h1", "h2", "h3", "h4", "tr"].contains(&self.name) {
            said.push(' ');
        }
        said
    }

    fn first(&self, name: &str) -> String {
        let said = self.all(name).next().map(Node::words).unwrap_or_default();
        said.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// How deep pieces may be in one another. (What is deeper is a text's own, and is read flat.)
const DEEPEST: usize = 40;
/// How many pieces are read of one page. A page of five hundred books has some fifteen
/// thousand; millions of empty ones would fill a phone's memory.
const PIECES: usize = 500_000;

/// Read XML forgivingly: these feeds are written by hand-made templates, and one odd entry
/// is no reason to lose the page.
fn read_xml(text: &str) -> Node<'_> {
    let mut open: Vec<Node> = vec![Node::default()];
    let mut rest = text;
    let mut pieces = 0;
    while let Some(at) = rest.find('<').filter(|_| pieces < PIECES) {
        pieces += 1;
        let (before, tag) = rest.split_at(at);
        say(&mut open, unescape(before));
        // ("a < b" in a description is no tag.)
        if !tag[1..].starts_with(|c: char| c.is_alphabetic() || "/!?_".contains(c)) {
            say(&mut open, "<".into());
            rest = &tag[1..];
            continue;
        }
        let until = |end: &str| tag.find(end).map_or("", |at| &tag[at + end.len()..]);
        if let Some(raw) = tag.strip_prefix("<![CDATA[") {
            say(&mut open, raw.split("]]>").next().unwrap_or_default().to_string());
            rest = until("]]>");
            continue;
        }
        if tag.starts_with("<!--") {
            rest = until("-->");
            continue;
        }
        let Some(end) = end_of(tag) else { break };
        let said = &tag[1..end];
        rest = &tag[end + 1..];
        if said.starts_with(['?', '!']) {
            continue;
        }
        let short = |name: &'_ str| name.rfind(':').map_or(0, |at| at + 1);
        if let Some(name) = said.strip_prefix('/') {
            let name = name.trim();
            let name = &name[short(name)..];
            // (One that was never opened closes nothing.)
            if open.iter().skip(1).any(|node| node.name == name) {
                while open.len() > 1 {
                    let done = close(&mut open);
                    if done == name {
                        break;
                    }
                }
            }
            continue;
        }
        let alone = said.ends_with('/');
        let said = said.trim_end_matches('/');
        let (name, with) = said.split_once(char::is_whitespace).unwrap_or((said, ""));
        let node = Node { name: &name[short(name)..], given: given(with), ..Node::default() };
        open.push(node);
        if alone || open.len() > DEEPEST {
            close(&mut open);
        }
    }
    // (What comes after the last tag, unless that is one cut off.)
    if !rest.contains('<') {
        say(&mut open, unescape(rest));
    }
    while open.len() > 1 {
        close(&mut open);
    }
    open.pop().unwrap_or_default()
}

fn say(open: &mut [Node], text: String) {
    if let Some(node) = open.last_mut().filter(|_| !text.is_empty()) {
        node.inside.push(Node { text, ..Node::default() });
    }
}

/// Put the innermost piece into the one around it.
fn close<'a>(open: &mut Vec<Node<'a>>) -> &'a str {
    let Some(done) = open.pop() else { return "" };
    let name = done.name;
    if let Some(around) = open.last_mut() {
        around.inside.push(done);
    }
    name
}

/// Where a tag ends: the first `>` outside of quotes.
fn end_of(tag: &str) -> Option<usize> {
    let mut quote = None;
    tag.char_indices().find_map(|(at, c)| {
        match (quote, c) {
            (None, '>') => return Some(at),
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), _) if open == c => quote = None,
            _ => {}
        }
        None
    })
}

/// `href="/opds" rel='self'`
fn given(mut said: &str) -> Vec<(&str, String)> {
    let mut all = Vec::new();
    while let Some((name, rest)) = said.split_once('=') {
        let rest = rest.trim_start();
        let Some(quote @ ('"' | '\'')) = rest.chars().next() else { break };
        let Some((value, rest)) = rest[1..].split_once(quote) else { break };
        all.push((name.trim(), unescape(value)));
        said = rest;
    }
    all
}

/// The five names XML knows, and letters by their number.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.char_indices().take(12).find(|(_, c)| *c == ';').map(|(at, _)| at);
        let letter = end.and_then(|end| {
            let said = &rest[1..end];
            match said {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                _ => {
                    let number = said.strip_prefix('#')?;
                    let hex = number.strip_prefix(['x', 'X']);
                    let number = hex.map_or_else(|| number.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok());
                    char::from_u32(number?).filter(|c| !c.is_control() || c.is_whitespace())
                }
            }
        });
        match (letter, end) {
            (Some(letter), Some(end)) => {
                out.push(letter);
                rest = &rest[end + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A description as plain words: many put HTML in it, some of them twice wrapped.
fn plain(said: &str) -> String {
    let said = if said.contains("&lt;") { unescape(said) } else { said.to_string() };
    let said = if said.contains('<') { read_xml(&said).words() } else { said };
    super::short(&said)
}

/// Read a page of a catalogue that was found at `here`.
pub fn parse(text: &str, here: &str) -> Result<Feed> {
    let whole = read_xml(text);
    let feed = whole.all("feed").next().ok_or_else(|| Error::Parse("That is not a catalogue of books.".into()))?;
    // (Only a page of the web: an address may be of any kind.)
    let to = |link: &Node| {
        let to = address_from(here, link.given("href"))?;
        (to.starts_with("https://") || to.starts_with("http://")).then_some(to)
    };
    let by_rel = |rel: &str| feed.all("link").find(|link| link.given("rel") == rel);
    let search = feed.all("link").find(|link| {
        link.given("rel") == "search" && link.given("href").contains("{searchTerms}")
        // (not shown)
    });
    let mut read = Feed {
        title: feed.first("title"),
        next: by_rel("next").and_then(to),
        newest: by_rel("http://opds-spec.org/sort/new").and_then(to),
        search: search.and_then(to),
        entries: Vec::new(),
    };
    for entry in feed.all("entry") {
        let mut one = Entry {
            id: entry.first("id"),
            name: entry.first("title"),
            by: entry.all("author").map(|author| author.first("name")).filter(|name| !name.is_empty()).collect(),
            year: ["issued", "published"].iter().find_map(|name| super::year(&entry.first(name))),
            language: entry.first("language"),
            about: ["content", "summary", "description"]
                .iter()
                .map(|name| plain(&entry.first(name)))
                .find(|said| !said.is_empty())
                .unwrap_or_default(),
            ..Entry::default()
        };
        if one.name.is_empty() {
            continue;
        }
        for link in entry.all("link") {
            let Some(url) = to(link) else { continue };
            let (rel, sort) = (link.given("rel"), link.given("type"));
            if rel == "http://opds-spec.org/sort/new" && read.newest.is_none() {
                read.newest = Some(url.clone());
            }
            match rel {
                "http://opds-spec.org/image/thumbnail" | "http://opds-spec.org/thumbnail" => one.cover = Some(url),
                "http://opds-spec.org/image" | "http://opds-spec.org/cover" => {
                    one.cover.get_or_insert(url);
                }
                _ if rel.starts_with("http://opds-spec.org/acquisition") || rel == "enclosure" => {
                    one.files.push(File { url, sort: sort.to_ascii_lowercase() })
                }
                // (Not one entry by itself, which is written `type=entry`.)
                _ if sort.starts_with("application/atom+xml") => {
                    if !sort.contains("type=entry") && rel != "related" {
                        one.inside.get_or_insert(url);
                    }
                }
                "" | "alternate" if sort.starts_with("text/html") || sort.contains("xhtml") => {
                    one.page.get_or_insert(url);
                }
                _ => {}
            }
        }
        if !one.files.is_empty() {
            one.inside = None;
        }
        read.entries.push(one);
    }
    Ok(read)
}

/// The titles of a public catalogue, as rows show them. Kept for six hours.
pub fn public(http: &dyn Http, ask: &Ask, catalogue: &Public) -> Result<Feed> {
    parse(&ask.keeping(http, 6 * HOUR).get(catalogue.feed)?, catalogue.feed)
}
