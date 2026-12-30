//! A show's own feed: what it is and its episodes, read from whoever makes it. RSS 2.0,
//! with the names Apple added (`itunes:`), which is what every podcast app reads.
//!
//! A feed is text a stranger wrote, and may be large, broken or hostile: only so much of it
//! is read, an episode without a sound to play is passed over, and every address in it is
//! one on the internet (`may_ask`).

use super::podcasts::Show;
use super::{line, may_ask, over_https, picture};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::news::moment;
use quick_xml::events::{BytesStart, Event};
use serde::{Deserialize, Serialize};

/// The most a feed may be. (A daily show with ten years of notes has some twenty megabytes.)
const LARGEST: u64 = 48 << 20;
/// The most episodes kept of one.
const MOST: usize = 5000;
/// How much of what an episode says of itself is kept.
const ABOUT: usize = 6000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Episode {
    /// What tells it apart in its show: its own id, or its sound's address.
    pub id: String,
    pub title: String,
    pub about: String,
    /// Seconds since 1970.
    pub published: Option<i64>,
    /// How long it lasts, as the feed says.
    pub seconds: Option<u32>,
    /// Where its sound is.
    pub address: String,
    pub picture: Option<String>,
    pub explicit: bool,
    pub season: Option<u32>,
    pub number: Option<u32>,
}

/// A show's page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Feed {
    pub show: Show,
    /// Its website.
    pub site: Option<String>,
    /// All it says of itself.
    pub about: String,
    /// The newest first.
    pub episodes: Vec<Episode>,
}

/// Fetch a show's feed and read it. `Err(NotFound)` for what is not a show.
pub fn show(http: &dyn Http, feed: &str) -> Result<Feed> {
    let feed = over_https(feed.trim());
    let bytes = http.get_only_now(&feed, &|url| may_ask(url) && url.starts_with("https://"), LARGEST)?; // (not shown)
    read(&text_of(&bytes), &feed).ok_or_else(|| Error::NotFound("There is no podcast at this address.".into()))
}

/// The text, whatever its letters are written in: nearly always UTF-8, and in old feeds
/// what Western Europe had before it.
fn text_of(bytes: &[u8]) -> String {
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).to_lowercase();
    let first = start.split("?>").next().unwrap_or_default();
    let old = ["iso-8859-1", "iso-8859-15", "windows-1252"].iter().any(|name| first.contains(name)); // (not shown)
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) if old => bytes.iter().map(|byte| char::from(*byte)).collect(),
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// One thing's words: those of its show, or of the episode being read.
#[derive(Default)]
struct Said {
    title: String,
    author: String,
    owner: String,
    language: String,
    link: String,
    /// The longest of the several places a feed has for it.
    about: String,
    picture: String,
    explicit: String,
    guid: String,
    published: String,
    duration: String,
    season: String,
    number: String,
    sound: String,
}

impl Said {
    fn episode(self) -> Option<Episode> {
        // (Kept as written: some stations' addresses only answer over http, which is asked
        // about when it is played.)
        let address = self.sound.trim().to_string();
        if !may_ask(&address) {
            return None;
        }
        let about = plain(&self.about);
        let title = Some(line(&self.title, 300)).filter(|title| !title.is_empty());
        let guid = line(&self.guid, 500);
        Some(Episode {
            id: if guid.is_empty() { address.clone() } else { guid },
            // (One without a title is known by how what it says begins, or by its day.)
            title: title.unwrap_or_else(|| line(about.lines().next().unwrap_or_default(), 80)),
            about,
            published: day(&self.published),
            seconds: seconds(&self.duration),
            address,
            picture: picture(&self.picture),
            explicit: is_yes(&self.explicit),
            season: self.season.trim().parse().ok().filter(|n| *n > 0),
            number: self.number.trim().parse().ok().filter(|n| *n > 0),
        })
    }
}

fn is_yes(text: &str) -> bool {
    ["yes", "true", "explicit"].contains(&text.trim().to_lowercase().as_str()) // (not shown)
}

/// When it came out. (The seconds are often left out, and the hour has one digit in some.)
fn day(text: &str) -> Option<i64> {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|word| match word.split(':').collect::<Vec<_>>()[..] {
            [hour, minute] => format!("{hour:0>2}:{minute}:00"),
            [hour, minute, second] if hour.len() == 1 => format!("0{hour}:{minute}:{second}"),
            _ => word.to_string(),
        })
        .collect();
    // (Zones of North America, which the standard names, and the way they are said in numbers.)
    let zone = match words.last().map(String::as_str) {
        Some("EDT") => "-0400",
        Some("EST" | "CDT") => "-0500",
        Some("CST" | "MDT") => "-0600",
        Some("MST" | "PDT") => "-0700",
        Some("PST") => "-0800",
        _ => return moment(&words.join(" ")).filter(|at| *at > 0),
    };
    moment(&format!("{} {zone}", words[..words.len() - 1].join(" "))).filter(|at| *at > 0)
}

/// "3723", "62:03" or "1:02:03".
fn seconds(text: &str) -> Option<u32> {
    let mut all = 0u32;
    for part in text.trim().split(':') {
        // (Some write parts of a second.)
        let part: u32 = part.split('.').next()?.trim().parse().ok()?;
        all = all.checked_mul(60)?.checked_add(part)?;
    }
    Some(all).filter(|all| (1..=7 * 24 * 60 * 60).contains(all))
}

/// What a feed says, without its HTML.
fn plain(html: &str) -> String {
    let text = crate::source::flathub::unwrapped(html);
    let text: String = text.chars().filter(|c| *c == '\n' || !c.is_control()).take(ABOUT).collect();
    text.trim().to_string()
}

/// An attribute's value, by its name.
fn of(tag: &BytesStart, name: &str) -> Option<String> {
    let found = tag.attributes().with_checks(false).flatten().find(|a| a.key.as_ref() == name.as_bytes())?;
    Some(unescape(&String::from_utf8_lossy(&found.value)))
}

/// `&amp;` and the like, once.
fn unescape(text: &str) -> String {
    quick_xml::escape::unescape(text).map_or_else(|_| text.replace("&amp;", "&"), |text| text.into_owned())
}

/// Read a feed that came from `address`. `None` for what is no feed of a podcast. What can be
/// read of one that breaks off is kept: the newest episodes come first.
pub fn read(text: &str, address: &str) -> Option<Feed> {
    let mut reader = quick_xml::Reader::from_str(text.trim_start_matches('\u{feff}'));
    let config = reader.config_mut();
    config.check_end_names = false;
    config.allow_unmatched_ends = true;
    config.allow_dangling_amp = true;
    let mut show = Said::default();
    let mut item: Option<Said> = None;
    let mut episodes: Vec<Episode> = Vec::new();
    // The elements around the place being read, and the words so far in the innermost.
    let mut inside: Vec<String> = Vec::new();
    let mut words = String::new();
    let mut a_feed = false;
    loop {
        let event = match reader.read_event() {
            Ok(Event::Eof) | Err(_) => break,
            Ok(event) => event,
        };
        match event {
            Event::Start(tag) | Event::Empty(tag) if is_named(&tag, "enclosure") => {
                // (An `Empty` has no end; a `Start` of one is never filled.)
                let kind = of(&tag, "type").unwrap_or_default().to_lowercase(); // (not shown)
                let video = kind.starts_with("video/") || kind.starts_with("image/"); // (not shown)
                if let Some(item) = item.as_mut().filter(|item| item.sound.is_empty() && !video) {
                    item.sound = of(&tag, "url").unwrap_or_default(); // (not shown)
                }
            }
            Event::Start(tag) | Event::Empty(tag) if is_named(&tag, "itunes:image") => {
                let shown = of(&tag, "href").unwrap_or_default(); // (not shown)
                item.as_mut().unwrap_or(&mut show).picture = shown;
            }
            Event::Start(tag) => {
                let name = String::from_utf8_lossy(tag.name().as_ref()).to_lowercase();
                match name.as_str() {
                    "rss" | "rdf:rdf" => a_feed = true, // (not shown)
                    // (What is on live at some hour is announced as if it were an episode.)
                    "item" | "podcast:liveitem" => item = Some(Said::default()), // (not shown)
                    _ => {}
                }
                // (Nothing real is this deep.)
                if inside.len() < 64 {
                    inside.push(name);
                }
                words.clear();
            }
            Event::Text(text) => words.push_str(&String::from_utf8_lossy(&text)),
            Event::CData(text) => words.push_str(&String::from_utf8_lossy(&text)),
            Event::GeneralRef(name) => {
                words.push_str(&unescape(&format!("&{};", String::from_utf8_lossy(&name))));
            }
            Event::End(tag) => {
                let name = String::from_utf8_lossy(tag.name().as_ref()).to_lowercase();
                if name == "podcast:liveitem" {
                    // (not shown)
                    item = None;
                    inside.truncate(inside.iter().rposition(|open| *open == name).unwrap_or(inside.len()));
                    continue;
                }
                if name == "item" {
                    // (not shown)
                    episodes.extend(item.take().and_then(Said::episode));
                    if episodes.len() >= MOST {
                        break;
                    }
                }
                let Some(at) = inside.iter().rposition(|open| *open == name) else { continue };
                let parent = at.checked_sub(1).map(|at| inside[at].clone()).unwrap_or_default();
                inside.truncate(at);
                let said = std::mem::take(&mut words);
                keep(item.as_mut().unwrap_or(&mut show), &parent, &name, said);
            }
            _ => {}
        }
    }
    let title = line(&show.title, 200);
    if !a_feed || title.is_empty() {
        return None;
    }
    // (Most feeds are in this order already. One without a day stays with the one before it,
    // and at the beginning with the one after it.)
    let mut before = episodes.iter().find_map(|episode| episode.published).unwrap_or_default();
    let mut dated: Vec<(i64, Episode)> = Vec::with_capacity(episodes.len());
    for episode in episodes {
        before = episode.published.unwrap_or(before);
        dated.push((before, episode));
    }
    dated.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let episodes = dated.into_iter().map(|(_, episode)| episode).collect();
    let about = plain(&show.about);
    let author = if show.author.trim().is_empty() { &show.owner } else { &show.author };
    let site = over_https(show.link.trim());
    Some(Feed {
        show: Show {
            feed: address.to_string(),
            title,
            author: line(author, 120),
            picture: picture(&show.picture),
            about: line(&about, 300),
            language: line(&show.language, 12).to_lowercase(),
            explicit: is_yes(&show.explicit),
            ..Show::default()
        },
        site: may_ask(&site).then_some(site),
        about,
        episodes,
    })
}

fn is_named(tag: &BytesStart, name: &str) -> bool {
    tag.name().as_ref().eq_ignore_ascii_case(name.as_bytes())
}

/// Put an element's words where they belong. Only what is directly in a show or an episode
/// counts, and a show's picture and owner, which are one deeper.
fn keep(said: &mut Said, parent: &str, name: &str, words: String) {
    let first = |place: &mut String, words: String| {
        if place.trim().is_empty() {
            *place = words;
        }
    };
    match (parent, name) {
        ("channel" | "item", "title") => said.title = words, // (not shown)
        ("channel" | "item", "itunes:title") => first(&mut said.title, words), // (not shown)
        ("channel" | "item", "itunes:author") => said.author = words, // (not shown)
        ("channel" | "item", "itunes:explicit") => said.explicit = words, // (not shown)
        ("channel" | "item", "link") => first(&mut said.link, words), // (not shown)
        ("channel" | "item", "description" | "itunes:summary" | "content:encoded") => {
            // (not shown)
            if words.len() > said.about.len() {
                said.about = words;
            }
        }
        ("channel", "language") => said.language = words, // (not shown)
        ("image", "url") => first(&mut said.picture, words), // (not shown)
        ("itunes:owner", "itunes:name") => said.owner = words, // (not shown)
        ("item", "guid") => said.guid = words,            // (not shown)
        ("item", "pubdate") => said.published = words,    // (not shown)
        ("item", "itunes:duration") => said.duration = words, // (not shown)
        ("item", "itunes:season") => said.season = words, // (not shown)
        ("item", "itunes:episode") => said.number = words, // (not shown)
        _ => {}
    }
}
