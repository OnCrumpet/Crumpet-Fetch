//! WEBTOON's own feed of a series: `https://www.webtoons.com/en/fantasy/tower-of-god/rss?title_no=95`,
//! what the RSS button on every series' page leads to.
//!
//! WEBTOON's terms (read on 2026-12-29) allow no program to go through its site, and say
//! nothing of the feeds. So only a feed is ever asked for, only of a series the person
//! follows or has given the address of, and at most every three hours. Its pictures are
//! left where they are: an episode is its name, its day, and a link to it at WEBTOON.

use super::{official, Ask, HOUR};
use crate::error::{Error, Result};
use crate::http::Http;
use serde::{Deserialize, Serialize};

const SITE: &str = "www.webtoons.com"; // (not shown)

/// One episode, as the feed has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Episode {
    pub name: String,
    pub url: String,
    /// Seconds since 1970.
    pub published: i64,
}

/// A series, as its feed has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Series {
    pub name: String,
    pub about: String,
    /// The newest first.
    pub episodes: Vec<Episode>,
}

/// The parts of a series' address: language, genre, name, and its number.
fn parts(url: &str) -> Option<(&str, &str, &str, u64)> {
    let host = official::host(url)?;
    if !host.eq_ignore_ascii_case(SITE) && !host.eq_ignore_ascii_case("webtoons.com") {
        return None;
    }
    let (_, rest) = url.strip_prefix("https://")?.split_once('/')?;
    let (path, query) = rest.split_once('?')?;
    let mut path = path.split('/');
    let (language, genre, name, page) = (path.next()?, path.next()?, path.next()?, path.next()?);
    let plain = |part: &str| {
        !part.is_empty() && part.len() <= 200 && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_%".contains(&b))
    };
    if !matches!(page, "list" | "rss") || path.next().is_some() || ![language, genre, name].into_iter().all(plain) {
        return None;
    }
    let number = query.split('#').next()?.split('&').find_map(|pair| pair.strip_prefix("title_no="))?;
    let number = number.parse().ok().filter(|_| number.bytes().all(|b| b.is_ascii_digit()))?;
    Some((language, genre, name, number))
}

/// The language a series' address is for: `en`, `zh-hant`.
pub(super) fn language(url: &str) -> Option<String> {
    parts(url).map(|(language, ..)| language.to_ascii_lowercase())
}

/// The feed of a series, from the address of its page.
pub fn feed_of(url: &str) -> Option<String> {
    let (language, genre, name, number) = parts(url.trim())?;
    Some(format!("https://{SITE}/{language}/{genre}/{name}/rss?title_no={number}"))
}

/// The page of a series, from its feed's address.
pub fn page_of(feed: &str) -> Option<String> {
    let (language, genre, name, number) = parts(feed)?;
    Some(format!("https://{SITE}/{language}/{genre}/{name}/list?title_no={number}"))
}

/// Read a series' feed.
pub fn read(http: &dyn Http, ask: &Ask, feed: &str) -> Result<Series> {
    // (Whatever address was kept or typed, only a feed of WEBTOON's is asked for.)
    let feed = feed_of(feed).ok_or_else(|| Error::Unsupported("That is not a series at WEBTOON.".into()))?;
    parse(&ask.keeping(http, 3 * HOUR).get(&feed)?)
}

fn parse(text: &str) -> Result<Series> {
    let odd = || Error::Parse("WEBTOON's feed was not one".into()); // (not shown)
                                                                    // (A page that says no is not a series without episodes.)
    let channel = text.split_once("<channel>").ok_or_else(odd)?.1;
    let head = channel.split("<item>").next().unwrap_or(channel);
    let name = crate::news::unescape(&crate::news::element("title", head));
    if name.is_empty() {
        return Err(odd());
    }
    let mut episodes: Vec<Episode> = crate::news::items(text)
        .into_iter()
        .filter(|(_, url, ..)| official::host(url).is_some_and(|host| host == SITE))
        .map(|(name, url, _, published)| Episode { name, url, published })
        .collect();
    episodes.sort_by_key(|episode| std::cmp::Reverse(episode.published));
    Ok(Series { name, about: crate::news::unescape(&crate::news::element("description", head)), episodes })
}

#[cfg(test)]
pub(super) fn parsed(text: &str) -> Result<Series> {
    parse(text)
}
