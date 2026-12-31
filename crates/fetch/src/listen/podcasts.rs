//! Which podcasts there are, from a list made of Podcast Index's whole index.
//!
//! Podcast Index publishes everything it knows once a week, for any use: five gigabytes and
//! 4.6 million feeds, most of them long silent. `scripts/podcasts.py` makes a list of it that
//! a device can hold: the shows that are still made and that the index itself follows
//! closely, without copies of other people's shows. A client fetches that one file
//! ([`fetch`]) and looks through it on the device, so nobody learns what is searched for.
//!
//! The file is lines of text, packed with gzip. The first says what it is; each of the
//! others is one show, its fields apart by tabs:
//!
//! `number  standing  language  flags  kinds  title  author  feed  picture  about`
//!
//! * `standing` – how well known it is: the higher, the further up
//! * `flags` – `e` for a show its maker calls explicit
//! * `kinds` – letters, each one of [`KINDS`]
//!
//! A new form goes into a file of its own (docs/VERSIONING.md); a field added at the end is
//! passed over by older readers.

use super::{left_out, line, may_ask, over_https, picture, Ask};
use crate::error::{Error, Result};
use crate::http::Http;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::time::Duration;

/// What the first line of a list begins with. The day it was made follows.
const FIRST: &str = "crumpet podcasts 1"; // (not shown)

/// Where the list is: made and put there once a week, by a program that runs on GitHub.
pub const ADDRESS: &str = "https://raw.githubusercontent.com/OnCrumpet/Crumpet-Lists/published-podcasts/podcasts-1.gz";

/// How often a client asks for a newer one: it is made once a week.
pub const EVERY: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// The most the file may be, and unpacked. (It has about ten megabytes, and thirty.)
const LARGEST: u64 = 40 << 20;
const LARGEST_UNPACKED: u64 = 200 << 20;

/// What shows are about, with the letter the list has for each.
pub const KINDS: &[(char, &str)] = &[
    ('n', "The news"),
    ('c', "Comedy"),
    ('t', "True crime"),
    ('s', "Society"),
    ('h', "History"),
    ('i', "Science"),
    ('w', "Technology"),
    ('b', "Business"),
    ('l', "Health"),
    ('e', "Education"),
    ('a', "Arts"),
    ('f', "Stories"),
    ('p', "Sports"),
    ('m', "Music"),
    ('v', "Movies and TV"),
    ('g', "Hobbies and games"),
    ('k', "Children"),
    ('r', "Religion"),
    ('o', "Government"),
];

/// A show, as a list has it and as it is remembered when somebody follows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Show {
    /// Where its episodes are read from: what tells it apart from every other.
    pub feed: String,
    pub title: String,
    pub author: String,
    pub picture: Option<String>,
    /// The start of what it says of itself.
    pub about: String,
    /// `en`, `de`; empty where it does not say.
    pub language: String,
    /// Letters out of [`KINDS`].
    pub kinds: String,
    pub explicit: bool,
    pub standing: u32,
}

/// The whole list, the best known first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct List {
    /// The day the index was made that this comes from, as `YYYY-MM-DD`.
    pub made: String,
    shows: Vec<Show>,
}

/// Which shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wanted {
    /// In the title, or of its makers.
    pub words: String,
    pub kind: Option<char>,
    /// Only those in this language: its first two letters count.
    pub language: Option<String>,
}

fn show(text: &str) -> Option<Show> {
    let mut fields = text.split('\t');
    let mut next = || fields.next();
    let _number = next()?;
    let standing = next()?.parse().ok()?;
    let language = next()?.to_ascii_lowercase();
    let flags = next()?;
    let kinds = next()?.chars().filter(|c| KINDS.iter().any(|(letter, _)| letter == c)).collect();
    let title = line(next()?, 200);
    let author = line(next()?, 120);
    let feed = over_https(next()?);
    let shown = picture(next()?);
    let about = line(next()?, 300);
    (!title.is_empty() && may_ask(&feed)).then(|| Show {
        feed,
        title,
        author,
        picture: shown,
        about,
        language,
        kinds,
        explicit: flags.contains('e'),
        standing,
    })
}

impl List {
    /// Read one, packed. A line that cannot be read costs that show.
    pub fn read(packed: impl Read) -> Result<List> {
        let not_one = || Error::Parse("The list of podcasts could not be read. Try again later.".into());
        let lines = BufReader::new(flate2::read::GzDecoder::new(packed).take(LARGEST_UNPACKED));
        let mut lines = lines.lines();
        let first = lines.next().ok_or_else(not_one)??;
        let made = first.strip_prefix(FIRST).filter(|rest| rest.starts_with(' ')).ok_or_else(not_one)?;
        let mut list = List { made: made.trim().to_string(), shows: Vec::new() };
        for text in lines {
            // (A file cut short ends in an error: what is there of it is not the list.)
            list.shows.extend(show(&text?));
        }
        // (In the order the file has them, where two are as well known.)
        list.shows.sort_by_key(|show| std::cmp::Reverse(show.standing));
        Ok(list)
    }

    pub fn open(file: &Path) -> Result<List> {
        List::read(std::fs::File::open(file)?)
    }

    pub fn len(&self) -> usize {
        self.shows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.shows.is_empty()
    }

    /// The languages shows are in, by how many are, with that number.
    pub fn languages(&self) -> Vec<(String, usize)> {
        let mut count = std::collections::HashMap::new();
        for show in self.shows.iter().filter(|show| !show.language.is_empty()) {
            *count.entry(two(&show.language).to_string()).or_insert(0) += 1;
        }
        let mut all: Vec<(String, usize)> = count.into_iter().collect();
        all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        all
    }

    /// Up to `most` shows that fit, passing over the first `from`, and whether there are more.
    pub fn find(&self, ask: &Ask, wanted: &Wanted, from: usize, most: usize) -> (Vec<Show>, bool) {
        let words = folded(&wanted.words);
        let words: Vec<&str> = words.split_whitespace().collect();
        // (A name of nothing but signs, such as "!!!", is looked for as it is.)
        let signs = Some(wanted.words.trim()).filter(|typed| words.is_empty() && !typed.is_empty());
        let language = wanted.language.as_deref().map(|language| two(language).to_ascii_lowercase());
        let fits = |show: &&Show| {
            let spoken = language.as_deref().is_none_or(|language| two(&show.language) == language);
            let about = wanted.kind.is_none_or(|kind| show.kinds.contains(kind));
            spoken && about && !hidden(ask, show)
        };
        let mut found: Vec<(u8, &Show)> = self
            .shows
            .iter()
            .filter(fits)
            .filter(|show| signs.is_none_or(|signs| show.title.contains(signs)))
            .filter_map(|show| Some((if words.is_empty() { 0 } else { nearness(show, &words)? }, show)))
            .collect();
        // (The nearest first; among those, the best known, which is how the list is kept.)
        found.sort_by_key(|(near, _)| *near);
        let more = found.len() > from.saturating_add(most);
        (found.into_iter().skip(from).take(most).map(|(_, show)| show.clone()).collect(), more)
    }
}

/// Does Family mode leave this show out? One that calls itself explicit, or speaks of what
/// is for adults.
pub fn hidden(ask: &Ask, show: &Show) -> bool {
    ask.policy.family_mode && (show.explicit || left_out(ask, [show.title.as_str(), &show.author, &show.about]))
}

/// Does it leave this episode out? With its whole show, or by itself.
pub fn hidden_episode(ask: &Ask, show: &Show, episode: &super::feed::Episode) -> bool {
    hidden(ask, show) || (ask.policy.family_mode && episode.explicit) || left_out(ask, [episode.title.as_str()])
}

fn two(language: &str) -> &str {
    language.split(['-', '_']).next().unwrap_or_default()
}

/// Letters without what is above or below them, in small ones, and nothing between words but
/// a space: "Les Grosses Têtes" is found by "grosses tetes".
fn folded(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    let mut out = String::with_capacity(text.len());
    // (Taken apart: a letter, then what is above it. A wide letter becomes the plain one.)
    for c in text.nfkd().flat_map(char::to_lowercase) {
        match c {
            // What is above and below, and an apostrophe, which is part of its word in some
            // spellings and left out in others.
            '\u{300}'..='\u{36f}' | '\'' | '’' => {}
            'ı' => out.push('i'),
            'ł' => out.push('l'),
            'ø' => out.push('o'),
            'đ' => out.push('d'),
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            c if c.is_alphanumeric() || unicode_normalization::char::is_combining_mark(c) => out.push(c),
            _ => out.push(' '),
        }
    }
    out
}

/// How near a show is to what was typed, 0 the nearest. `None` where it is not what was
/// meant: every word has to be in its title or its makers' name.
fn nearness(show: &Show, words: &[&str]) -> Option<u8> {
    let title = folded(&show.title);
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let typed = words.join(" ");
    if title == typed || title.strip_prefix("the ") == Some(&typed) {
        return Some(0);
    }
    if title.starts_with(&typed) {
        return Some(1);
    }
    if words.iter().all(|word| title.contains(word)) {
        return Some(2);
    }
    let author = folded(&show.author);
    words.iter().all(|word| title.contains(word) || author.contains(word)).then_some(3)
}

/// Fetch the list to `file`, where the one there is older than [`EVERY`] or missing. One
/// that cannot be read never takes the place of one that can. `progress` is told how much
/// has come, and says whether to go on.
pub fn fetch(
    http: &dyn Http,
    address: &str,
    file: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<List> {
    let age = std::fs::metadata(file).and_then(|meta| meta.modified()).ok().and_then(|at| at.elapsed().ok());
    let had = List::open(file).ok();
    if let Some(list) = had.clone().filter(|_| age.is_some_and(|age| age < EVERY)) {
        return Ok(list);
    }
    let coming = file.with_extension("coming"); // (not shown)
    let fetched = (|| {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        http.download(address, &coming, &mut |so_far, whole| {
            so_far <= LARGEST && whole.is_none_or(|whole| whole <= LARGEST) && progress(so_far, whole)
        })?;
        let list = List::open(&coming)?;
        if list.is_empty() {
            return Err(Error::Parse("The list of podcasts is empty. Try again later.".into()));
        }
        std::fs::rename(&coming, file)?;
        Ok(list)
    })();
    if fetched.is_err() {
        let _ = std::fs::remove_file(&coming);
    }
    // An old list is better than none.
    match (fetched, had) {
        (Err(Error::Cancelled), _) => Err(Error::Cancelled),
        (Err(_), Some(list)) => Ok(list),
        (fetched, _) => fetched,
    }
}
