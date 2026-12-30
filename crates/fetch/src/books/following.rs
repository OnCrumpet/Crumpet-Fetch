//! The series the person follows, kept in one file on this device, and which of their
//! episodes are new to them. WEBTOON is told nothing of it but that a feed was read.

use super::webtoon::{self, Episode};
use super::{Ask, BookId};
use crate::error::Result;
use crate::http::Http;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

/// Held while the file is changed.
static CHANGING: Mutex<()> = Mutex::new(());

/// A series the person follows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Followed {
    /// WEBTOON's feed of it, which is what it is told apart by.
    pub feed: String,
    pub name: String,
    #[serde(default)]
    pub cover: Option<String>,
    /// Its page here, where it was followed from one.
    #[serde(default)]
    pub id: Option<BookId>,
    /// The youngest age it is for, as its page said when it was followed.
    #[serde(default)]
    pub min_age: Option<u8>,
    /// Episodes up to this moment are not new to the person, in seconds since 1970.
    #[serde(default)]
    pub seen: i64,
}

/// New episodes of one series.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct New {
    pub series: Followed,
    /// The newest first.
    pub episodes: Vec<Episode>,
}

/// The series followed. An error where the file is there but cannot be read, so that
/// nobody writes an empty one over it.
pub fn all(file: &Path) -> Result<Vec<Followed>> {
    match std::fs::read(file) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

fn change(file: &Path, with: impl FnOnce(&mut Vec<Followed>)) -> Result<()> {
    let _alone = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    let before = all(file)?;
    let mut after = before.clone();
    with(&mut after);
    if after == before {
        return Ok(());
    }
    crate::library::write_private(file, &serde_json::to_vec_pretty(&after)?)
}

/// Follow a series from now on. Following it again changes nothing.
pub fn follow(file: &Path, series: Followed) -> Result<()> {
    change(file, |all| {
        if all.iter().all(|known| known.feed != series.feed) {
            all.push(series);
        }
    })
}

pub fn unfollow(file: &Path, feed: &str) -> Result<()> {
    change(file, |all| all.retain(|known| known.feed != feed))
}

/// Those of them that Family mode does not leave out.
pub fn shown<'a>(ask: &'a Ask, followed: &'a [Followed]) -> impl Iterator<Item = &'a Followed> {
    followed.iter().filter(|series| !ask.leaves_out(series.min_age))
}

/// The person has seen what was new up to this moment.
pub fn seen(file: &Path, feed: &str, until: i64) -> Result<()> {
    change(file, |all| {
        if let Some(known) = all.iter_mut().find(|known| known.feed == feed) {
            known.seen = known.seen.max(until);
        }
    })
}

/// What is new in the series followed, the newest first, and the names of those whose feed
/// could not be read. Asks for one feed at a time.
pub fn new(http: &dyn Http, ask: &Ask, followed: &[Followed]) -> (Vec<New>, Vec<String>) {
    let (mut found, mut failed) = (Vec::new(), Vec::new());
    for series in shown(ask, followed) {
        match webtoon::read(http, ask, &series.feed) {
            Ok(read) => {
                let episodes: Vec<Episode> =
                    read.episodes.into_iter().filter(|episode| episode.published > series.seen).collect();
                if !episodes.is_empty() {
                    found.push(New { series: series.clone(), episodes });
                }
            }
            Err(_) => failed.push(series.name.clone()),
        }
    }
    found.sort_by_key(|new| std::cmp::Reverse(new.episodes[0].published));
    (found, failed)
}
