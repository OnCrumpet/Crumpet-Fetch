//! A game's or app's newest videos on YouTube, and what its makers have live there now.
//!
//! * They come from the channel Wikidata has for it ([`crate::meta::wikidata::OtherIds::youtube`]),
//!   never from a search: anybody's video can have any title, and YouTube lets everybody
//!   who uses a key together search a hundred times a day. Where a game has no channel of
//!   its own, its maker's or publisher's is read, and only the videos that name the game
//!   are given.
//! * YouTube answers nobody without a key, and a key cannot be kept in a program whose code
//!   everybody can read. So Crumpet's server asks ([`crate::server`]):
//!   `GET {server}/v1/videos?channel=UC...`. It learns the channel, and nothing of who asks
//!   but their network address.
//!
//! What YouTube's rules (read on 2026-12-29,
//! <https://developers.google.com/youtube/terms/developer-policies>) ask, and what is done
//! here: nobody is shown any before agreeing to YouTube's terms ([`agreements`]), with
//! Google's privacy policy beside them, which can be taken back; they are said to be YouTube's, never mixed with those of others, and
//! each leads to its page there, whose own player is the only one that may play it; nothing
//! of an answer is written to disk.
//!
//! [Written from YouTube's published description of its interface, and never run with
//! videos from YouTube itself: that takes a key, which only the maintainer can ask for.]

use crate::absent::{squash, words};
use crate::agreements::{not_yet, Accepted, Agreement};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::live::line;
use crate::meta::{
    wikidata::{Channel, Identity},
    Matched,
};
use serde::Deserialize;
use serde_json::Value;

/// The most videos given.
pub const MOST: usize = 12;
/// The longest answer read: far more than the fifty videos the server gives are.
const MOST_BYTES: usize = 256 * 1024;
/// The largest picture fetched: one of 320 by 180 is about 15 kB.
const MOST_PICTURE: u64 = 1024 * 1024;
/// The most letters of a video's title (YouTube takes a hundred) and of a channel's name.
const LONGEST_TITLE: usize = 100;
const LONGEST_NAME: usize = 60;
/// Where YouTube keeps the pictures of videos.
const PICTURES: &str = "https://i.ytimg.com/";

/// One video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Video {
    pub title: String,
    /// The day it was put up (`2026-12-20`); empty where nobody says.
    pub published: String,
    /// How long it is; None while it is live.
    pub seconds: Option<u64>,
    /// It is going on right now.
    pub live: bool,
    /// How many watch it now, where it is live and the channel lets that be seen.
    pub viewers: Option<u64>,
    /// 320 by 180. Empty for none.
    pub picture: String,
    /// Its page, where it plays.
    pub link: String,
}

/// The videos, and whose they are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The channel's name, as YouTube has it.
    pub channel: String,
    pub videos: Vec<Video>,
}

/// Whether videos may be asked for at all: not in Family mode, as YouTube does not say
/// what is in one beyond "for adults only", and those are left out for everybody.
pub fn allowed(family_mode: bool) -> bool {
    !family_mode
}

/// What the person agrees to before the first are shown, to be read there.
pub fn agreements() -> Vec<Agreement> {
    vec![one("youtube:terms", "YouTube's terms of service", "https://www.youtube.com/t/terms")]
}

/// What they can read beside it, as YouTube wants it: nobody is asked to agree to this.
pub fn also_to_read() -> Agreement {
    one("youtube:privacy", "Google's privacy policy", "https://www.google.com/policies/privacy")
}

fn one(key: &str, name: &str, url: &str) -> Agreement {
    Agreement { key: key.into(), name: name.into(), url: url.into() }
}

/// Whether they agreed to that. Nothing is asked for before they have.
pub fn agreed(accepted: &[Accepted]) -> bool {
    not_yet(&agreements(), accepted).is_empty()
}

/// They take that back: no video is asked for until they agree again.
pub fn no_longer_agreed(accepted: &mut Vec<Accepted>) {
    let ours = agreements();
    accepted.retain(|done| !ours.iter().any(|one| one.key == done.agreement.key));
}

/// Whether this is a channel's id as YouTube writes them.
pub fn is_channel(id: &str) -> bool {
    id.len() == 24 && id.starts_with("UC") && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The channels to ask, of the item an app was matched to. None where only its name and
/// the year it came out say that it is this one: it would be given another's videos.
pub fn channels(identity: &Identity) -> &[Channel] {
    match identity.credit.matched {
        Matched::NameAndYear => &[],
        _ => &identity.ids.youtube,
    }
}

/// The newest videos of the first of these channels that has any, those live now first.
/// `names` are what the game or app goes by: a maker's videos are only given where they
/// name it. Empty where there is none.
///
/// `server` is the address of Crumpet's server. An error is one of not having been able to
/// ask, never "there are none".
pub fn newest(http: &dyn Http, server: &str, channels: &[Channel], names: &[&str]) -> Result<Found> {
    let server = server.trim_end_matches('/');
    if server.is_empty() {
        return Ok(Found::default());
    }
    let mut trouble = None;
    for channel in channels.iter().filter(|channel| is_channel(&channel.id)).take(3) {
        match one_channel(http, server, channel, names) {
            Ok(found) if !found.videos.is_empty() => return Ok(found),
            Ok(_) => {}
            // (The next may be one the server remembers.)
            Err(e) => trouble = trouble.or(Some(e)),
        }
    }
    trouble.map_or(Ok(Found::default()), |error| Err(said(error)))
}

/// What to say when the server gave no videos.
fn said(error: Error) -> Error {
    use crate::told::Told;
    match error {
        // (Its own words for "not possible here": it has no key, or one that was refused.
        // Asking again does not help, so nobody is told to.)
        Error::Status { code: 501, .. } => {
            Told::new("This server has no key that works, so it cannot ask YouTube.").into()
        }
        Error::Status { code: 429 | 500..=599, .. } => error,
        // (One that is older than this, or is not Crumpet's.)
        Error::Status { .. } | Error::NotFound(_) => {
            Told::new("This server gives no videos.").detail(error.to_string()).into()
        }
        other => other,
    }
}

fn one_channel(http: &dyn Http, server: &str, channel: &Channel, names: &[&str]) -> Result<Found> {
    // Never kept on disk: what is live is over soon.
    let text = http.get_private(&format!("{server}/v1/videos?channel={}", channel.id))?;
    if text.len() > MOST_BYTES {
        let what = "The list of videos was far too long."; // (not shown)
        return Err(Error::Parse(what.into()));
    }
    read(&text, if channel.makers { Some(names) } else { None })
}

#[derive(Deserialize)]
struct Told {
    id: String,
    title: String,
    #[serde(default)]
    channel: String,
    #[serde(default)]
    published: String,
    #[serde(default)]
    picture: String,
    #[serde(default)]
    live: bool,
    seconds: Option<u64>,
    viewers: Option<u64>,
}

fn read(text: &str, only: Option<&[&str]>) -> Result<Found> {
    let answer: Value = serde_json::from_str(text)?;
    let all = answer
        .get("videos")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::Parse("The server did not answer with a list of videos.".into()))?; // (not shown)
    let mut found = Found::default();
    // One that cannot be read is passed over, and the rest are still shown.
    for told in all.iter().filter_map(|one| Told::deserialize(one).ok()) {
        if only.is_some_and(|names| !names.iter().any(|name| names_it(&told.title, name))) {
            continue;
        }
        let channel = line(&told.channel, LONGEST_NAME);
        let Some(video) = video(told) else { continue };
        if found.videos.iter().all(|known| known.link != video.link) {
            found.videos.push(video);
            if found.channel.is_empty() {
                found.channel = channel;
            }
        }
    }
    // (Otherwise as the channel has them: the newest first.)
    found.videos.sort_by_key(|video| !video.live);
    found.videos.truncate(MOST);
    Ok(found)
}

fn video(told: Told) -> Option<Video> {
    // The address is made here of the video's id alone, so that an answer can lead nowhere
    // but to a video on YouTube.
    let id = told.id.len() == 11 && told.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    let title = line(&told.title, LONGEST_TITLE);
    if !id || title.is_empty() {
        return None;
    }
    let day = told.published.get(..10).filter(|day| is_day(day)).unwrap_or_default();
    let own = told.picture.len() < 500
        && told.picture.starts_with(PICTURES)
        && told.picture.bytes().all(|b| b.is_ascii_graphic());
    Some(Video {
        title,
        published: day.to_string(),
        seconds: told.seconds.filter(|_| !told.live),
        live: told.live,
        viewers: told.viewers.filter(|_| told.live),
        picture: if own { told.picture } else { String::new() },
        link: format!("https://www.youtube.com/watch?v={}", told.id),
    })
}

/// "2026-12-20", and not some other ten letters.
fn is_day(text: &str) -> bool {
    text.bytes().enumerate().all(|(at, b)| if at == 4 || at == 7 { b == b'-' } else { b.is_ascii_digit() })
}

/// Whether a title names the game: all the words of its name, one after the other, whatever
/// their accents. ("Hades" is not in "Shades of blue".) What is written without spaces
/// between words, as Japanese and Chinese are, is looked for as it stands.
fn names_it(title: &str, name: &str) -> bool {
    // (Thai, then kana, Chinese characters and Korean.)
    let unspaced = |c: char| matches!(c, '\u{e00}'..='\u{e7f}' | '\u{3040}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}');
    if name.chars().any(unspaced) {
        let name = squash(name);
        return name.chars().count() > 1 && squash(title).contains(&name);
    }
    let straight = |text: &str| words(&text.replace(['\'', '’'], ""));
    let (title, name) = (straight(title), straight(name));
    !name.is_empty() && title.windows(name.len()).any(|part| part == name)
}

/// The picture itself, to be decoded by whoever shows it. Kept nowhere. None where there
/// is none or it did not come.
pub fn picture_of(http: &dyn Http, video: &Video) -> Option<Vec<u8>> {
    if video.picture.is_empty() {
        return None;
    }
    http.get_only_now(&video.picture, &|url| url.starts_with(PICTURES), MOST_PICTURE).ok()
}

#[cfg(test)]
mod tests;
