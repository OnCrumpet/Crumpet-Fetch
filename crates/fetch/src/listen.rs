//! Radio and podcasts: stations that are on the air now, and shows with their episodes.
//!
//! * [`radio`]    – stations, from Radio Browser, a directory anybody can add to
//! * [`podcasts`] – shows, from a list made of Podcast Index's public download
//! * [`feed`]     – a show's own feed, read from whoever makes it
//! * [`stream`]   – what is behind an address that is to be played: the sound itself, or a
//!   playlist that leads to it
//! * [`kept`]     – the stations and shows somebody keeps, and how far they are in an episode
//!
//! Nothing here decodes or plays: `crumpet-fetch-listen` does, or a client hands the address
//! to another player.
//!
//! # Whose data this is, and what it may be used for
//!
//! Crumpet Market may earn money one day, so no place is asked whose terms forbid that.
//! [Read on 2026-12-29.]
//!
//! * Radio Browser "can be used in free and non free software", and what it has collected
//!   is in the public domain (<https://api.radio-browser.info>).
//! * Podcast Index promises that "the core, categorized index will always be available for
//!   free, for any use" (<https://podcastindex.org>). Its search is not asked: a key for it
//!   may not be in an open source project. Nor does Crumpet have a server that could hold
//!   one. The list comes from the whole index, which it publishes once a week.
//! * Apple's podcast search is not used: what it answers may only promote Apple's store.
//!
//! # For a client
//!
//! 1. [`radio::stations`] and [`podcasts::List`] for what to show, each switched off by
//!    its own plugin ([`RADIO`], [`PODCASTS`]).
//! 2. [`feed::show`] when somebody opens a show.
//! 3. [`stream::open`] to play. A station whose sound only comes over plain http fails with
//!    [`Error::PlainHttp`](crate::Error::PlainHttp), for the client to ask about, as
//!    with a download.
//! 4. The words in [`credits`] wherever any of it is shown.

pub mod feed;
pub mod kept;
pub mod podcasts;
pub mod radio;
pub mod stream;

use crate::error::Result;
use crate::http::{CachedHttp, Http};
use crate::parental::Policy;
use std::path::PathBuf;
use std::time::Duration;

/// The plugins these are to a client, each switched off on its own.
pub const RADIO: &str = "listen:radio"; // (not shown)
pub const PODCASTS: &str = "listen:podcasts"; // (not shown)

/// What a client has to show with either: the words, and where they lead.
pub fn credits(plugin: &str) -> Option<(&'static str, &'static str)> {
    match plugin {
        RADIO => Some(("Stations come from Radio Browser.", "https://www.radio-browser.info/")),
        PODCASTS => Some(("Shows come from Podcast Index.", "https://podcastindex.org/")),
        _ => None,
    }
}

/// What the person's device and choices add to a question.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ask {
    /// The language they read (`de`, `pt-BR`).
    pub language: String,
    /// Their country, as two capital letters.
    pub country: String,
    /// What Family mode leaves out.
    pub policy: Policy,
    /// Where answers are kept: a folder of their own in Crumpet's cache.
    pub cache: PathBuf,
}

impl Ask {
    /// The same connection, with answers kept for so long.
    fn keeping<'a>(&self, http: &'a dyn Http, long: Duration) -> CachedHttp<Lent<'a>> {
        CachedHttp::new(Lent(http), self.cache.clone(), long)
    }
}

/// What nobody has looked at for this long is dropped.
const FORGOTTEN: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const HOUR: Duration = Duration::from_secs(60 * 60);

/// Somebody else's connection, for a [`CachedHttp`] of this module's own.
struct Lent<'a>(&'a dyn Http);

impl Http for Lent<'_> {
    fn get(&self, url: &str) -> Result<String> {
        self.0.get(url)
    }

    fn get_only(&self, url: &str, fits: &dyn Fn(&str) -> bool) -> Result<(String, String)> {
        self.0.get_only(url, fits)
    }

    fn download(
        &self,
        url: &str,
        dest: &std::path::Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        self.0.download(url, dest, progress)
    }
}

/// The longest address that is asked. (Where an episode's leads to is often signed and has
/// everything in it its advertisements are chosen by: more than 2,000 letters.)
const LONGEST: usize = 8 << 10;

/// May this address be asked, which a stranger wrote into a directory or a feed? One on the
/// internet, never on the person's own network, where being asked is enough to change
/// something, and not where their GitHub sign-in would go along. A port is fine: many
/// stations have one.
pub(crate) fn may_ask(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // (A name and password in front of the host are how an address is made to look like
    // another. None is needed to listen.)
    if authority.contains('@') || !url.chars().all(|c| c.is_ascii_graphic()) || url.len() > LONGEST {
        return false;
    }
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => host,
        Some(_) => return false,
        None => authority,
    };
    matches!(scheme.to_ascii_lowercase().as_str(), "https" | "http") // (not shown)
        && crate::recipe::on_a_website(&format!("https://{host}/"))
}

/// The same address over https. (Port 80 is plain http's own: where it is written out, the
/// one of https takes its place.)
pub fn over_https(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => {
            let (host, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
            format!("https://{}{path}", host.strip_suffix(":80").unwrap_or(host))
        }
        _ => url.to_string(),
    }
}

/// A picture's address, where it is one a client may fetch: over https, which most sites
/// that are written down with http answer to as well.
pub(crate) fn picture(url: &str) -> Option<String> {
    let url = over_https(url.trim());
    may_ask(&url).then_some(url)
}

/// How large a picture may be. (Some shows have one of several megabytes.)
const PICTURE: u64 = 6 << 20;

/// Fetch the picture of a station or a show, from wherever it is, and keep it. `None` where
/// there is none.
pub fn fetch_picture(http: &dyn Http, ask: &Ask, address: &str) -> Option<PathBuf> {
    use sha2::Digest;
    if !may_ask(address) {
        return None;
    }
    let key: String = sha2::Sha256::digest(address).iter().take(16).map(|byte| format!("{byte:02x}")).collect();
    crate::icons::fetch_picture(http, &ask.cache.join("pictures"), &key, address, PICTURE).ok().flatten()
}

/// Words from outside, in one line, and no more than so many letters. What a show says of an
/// episode often comes in many short paragraphs: in a list it is told like this.
pub fn line(words: &str, most: usize) -> String {
    crate::stores::in_a_line(words, most)
}

/// Is this for adults by its own words, where Family mode is on?
fn left_out<'a>(ask: &Ask, texts: impl IntoIterator<Item = &'a str>) -> bool {
    ask.policy.family_mode && crate::parental::speaks_of_adult_things(texts)
}

#[cfg(test)]
mod tests;
