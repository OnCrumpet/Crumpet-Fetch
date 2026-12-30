//! A list a source publishes whole (every program Scoop knows, every font Fontsource has),
//! kept on this device and fetched again about once a day.
//!
//! These sources have no search to ask. Their list is a folder of small files, or one
//! long file, and it is read here once: what is kept is only what a search and a page
//! need of it. A search never waits for a list to come. It reads the copy from before,
//! however old, while a newer one is fetched beside it; where there is none yet it finds
//! nothing and says that this was not all (see [`super::Source::search_in_full`]).

use crate::error::{Error, Result};
use crate::http::Http;
use serde::{de::DeserializeOwned, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// How old a kept list may be before a newer one is fetched.
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// How long to wait after asking for a newer list before asking again.
const ASK_AGAIN: Duration = Duration::from_secs(30 * 60);
/// The most a list may unpack to, and the most of one file in it that is read. The
/// largest there is today unpacks to about 10 MB.
const MOST: u64 = 256 * 1024 * 1024;
const MOST_OF_ONE: u64 = 1024 * 1024;

/// One part of a list: where it is, and what it is called here (which is also the name
/// it is kept under, and what its reader is told it is reading).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub name: &'static str,
    pub url: String,
}

/// Reads a part, as it was fetched, into what it lists.
pub type Reader<T> = fn(part: &str, fetched: &Path) -> Result<Vec<T>>;

pub struct KeptList<T>(Arc<Kept<T>>);

impl<T> Clone for KeptList<T> {
    fn clone(&self) -> Self {
        KeptList(self.0.clone())
    }
}

struct Kept<T> {
    http: Arc<dyn Http>,
    dir: PathBuf,
    parts: Vec<Part>,
    read: Reader<T>,
    items: Mutex<Option<Arc<Vec<T>>>>,
    fetching: AtomicBool,
    /// Held while the parts are fetched, so that two who wait for them fetch them once.
    one_at_a_time: Mutex<()>,
    /// When a newer list was last asked for: a server that does not answer is not asked
    /// again by every search.
    asked: Mutex<Option<Instant>>,
}

impl<T: Serialize + DeserializeOwned + Send + Sync + 'static> KeptList<T> {
    /// The list made of `parts`, each kept in `dir`.
    pub fn new(http: Arc<dyn Http>, dir: PathBuf, parts: Vec<Part>, read: Reader<T>) -> KeptList<T> {
        KeptList(Arc::new(Kept {
            http,
            dir,
            parts,
            read,
            items: Mutex::new(None),
            fetching: AtomicBool::new(false),
            one_at_a_time: Mutex::new(()),
            asked: Mutex::new(None),
        }))
    }

    /// The list, waiting for it to be fetched where none has been kept yet.
    pub fn all(&self) -> Result<Arc<Vec<T>>> {
        if let Some(items) = self.here() {
            return Ok(items);
        }
        self.0.fetch()?;
        self.0.kept().ok_or_else(|| Error::NotFound("the list could not be read".to_string()))
        // (not shown)
    }

    /// The list as it is here now, without waiting for anything to be fetched: `None`
    /// where it has never been. A newer one is sent for where this one is old.
    pub fn at_hand(&self) -> Option<Arc<Vec<T>>> {
        let items = self.here();
        if items.is_none() {
            self.fetch_aside();
        }
        items
    }

    /// What is here, with a newer one sent for where it is old.
    fn here(&self) -> Option<Arc<Vec<T>>> {
        let known = self.0.items.lock().unwrap().clone();
        let items = known.or_else(|| self.0.kept())?;
        if !self.0.is_fresh() {
            self.fetch_aside();
        }
        Some(items)
    }

    /// Is the list read already? Then asking for it costs nothing.
    pub fn is_read(&self) -> bool {
        self.0.items.lock().unwrap().is_some()
    }

    /// Is every part here, so that what is not in the list is not to be had?
    pub fn is_whole(&self) -> bool {
        self.0.parts.iter().all(|part| self.0.file(part).is_file())
    }

    fn fetch_aside(&self) {
        {
            let mut asked = self.0.asked.lock().unwrap();
            if asked.is_some_and(|at| at.elapsed() < ASK_AGAIN) {
                return;
            }
            *asked = Some(Instant::now());
        }
        if self.0.fetching.swap(true, Ordering::SeqCst) {
            return;
        }
        let kept = self.0.clone();
        std::thread::spawn(move || {
            let _ = kept.fetch();
            kept.fetching.store(false, Ordering::SeqCst);
        });
    }
}

impl<T: Serialize + DeserializeOwned> Kept<T> {
    fn file(&self, part: &Part) -> PathBuf {
        self.dir.join(format!("{}.json", part.name)) // (not shown)
    }

    fn part_is_fresh(&self, part: &Part) -> bool {
        std::fs::metadata(self.file(part))
            .and_then(|meta| meta.modified())
            .is_ok_and(|at| SystemTime::now().duration_since(at).is_ok_and(|age| age < MAX_AGE))
    }

    fn is_fresh(&self) -> bool {
        self.parts.iter().all(|part| self.part_is_fresh(part))
    }

    /// What is kept on the disk, read into memory.
    fn kept(&self) -> Option<Arc<Vec<T>>> {
        let mut items = Vec::new();
        let mut any = false;
        for part in &self.parts {
            let Ok(text) = std::fs::read(self.file(part)) else { continue };
            // (One that cannot be read, from a version that kept it otherwise or cut
            // short, is as good as none: it goes, and is fetched again.)
            match serde_json::from_slice::<Vec<T>>(&text) {
                Ok(found) => {
                    any = true;
                    items.extend(found);
                }
                Err(_) => {
                    let _ = std::fs::remove_file(self.file(part));
                }
            }
        }
        if !any {
            return None;
        }
        let items = Arc::new(items);
        *self.items.lock().unwrap() = Some(items.clone());
        Some(items)
    }

    /// Fetch every part that is missing or old. One that cannot be had leaves the copy
    /// from before in place, and only where there is nothing at all is it an error.
    fn fetch(&self) -> Result<()> {
        let _alone = self.one_at_a_time.lock().unwrap_or_else(|held| held.into_inner());
        std::fs::create_dir_all(&self.dir)?;
        let mut failed = None;
        for part in self.parts.iter().filter(|part| !self.part_is_fresh(part)) {
            if let Err(why) = self.fetch_part(part) {
                failed = Some(why);
            }
        }
        match (self.kept(), failed) {
            (None, Some(why)) => Err(why),
            _ => Ok(()),
        }
    }

    fn fetch_part(&self, part: &Part) -> Result<()> {
        let fetched = self.dir.join(format!("{}.fetched", part.name)); // (not shown)
        let read = self.http.download_for_cache(&part.url, &fetched, &mut |so_far, _| so_far < MOST);
        let items = read.and_then(|_| (self.read)(part.name, &fetched));
        let _ = std::fs::remove_file(&fetched);
        let items = items?;
        // An empty list is a server's mistake or a change of shape, not news that
        // everything is gone.
        if items.is_empty() {
            return Err(Error::NotFound(format!("nothing in {}", part.url))); // (not shown)
        }
        let new = self.dir.join(format!("{}.json.new", part.name)); // (not shown)
        std::fs::write(&new, serde_json::to_vec(&items)?)?;
        std::fs::rename(&new, self.file(part))?;
        Ok(())
    }
}

/// Go through the files of a fetched `.tar.gz`, giving `each` its path below the folder
/// GitHub puts everything in, and its text. Only plain files, none of them long, and
/// nothing is ever written where the archive says.
pub(crate) fn each_file(fetched: &Path, wanted: &dyn Fn(&str) -> bool, each: &mut dyn FnMut(&str, &str)) -> Result<()> {
    let unpacked = flate2::read::GzDecoder::new(std::io::BufReader::new(std::fs::File::open(fetched)?));
    let mut archive = tar::Archive::new(unpacked.take(MOST));
    for entry in archive.entries()? {
        let mut entry = entry?;
        if !entry.header().entry_type().is_file() || entry.size() > MOST_OF_ONE {
            continue;
        }
        let path = entry.path()?.to_string_lossy().replace('\\', "/");
        let Some((_, below)) = path.split_once('/') else { continue };
        if !wanted(below) {
            continue;
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        // (Some of Scoop's begin with the mark Windows' Notepad puts there.)
        let text = String::from_utf8_lossy(&bytes);
        each(below, text.trim_start_matches('\u{feff}'));
    }
    Ok(())
}

/// A description on one line, whatever the list wrote it on: a search shows one.
pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How well something called `name`, with `key` as its short name, answers `words` typed
/// in the search; lower is better, `None` not at all. What it says of itself counts
/// last, and only where every word is in it.
pub(crate) fn fits(query: &str, name: &str, key: &str, about: &str) -> Option<u8> {
    let asked = super::searched(query.trim());
    if asked.chars().count() < 2 {
        return None;
    }
    let (name, key) = (super::searched(name), super::searched(key));
    let words: Vec<&str> = asked.split([' ', '-', '_']).filter(|word| !word.is_empty()).collect();
    let run_together = words.concat();
    let bare = |text: &str| text.chars().filter(|c| c.is_alphanumeric() || *c == '+').collect::<String>();
    let is_word = |text: &str, word: &str| text.split(|c: char| !c.is_alphanumeric() && c != '+').any(|w| w == word);
    Some(if name == asked || key == asked || bare(&name) == run_together || bare(&key) == run_together {
        0
    } else if name.starts_with(&asked) || bare(&key).starts_with(&run_together) {
        1
    } else if words.iter().all(|word| is_word(&name, word) || is_word(&key, word)) {
        2
    } else if words.iter().all(|word| name.contains(word) || key.contains(word)) {
        3
    } else {
        let about = super::searched(about);
        if !words.iter().all(|word| word.chars().count() > 2 && is_word(&about, word)) {
            return None;
        }
        4
    })
}

/// The best answers to a search among `items`, best first: `of` says what of an item is
/// looked at (its name, its short name, what it says of itself) and how much it is
/// wanted among those that answer equally well (higher first).
pub(crate) fn best<'a, T>(
    items: &'a [T],
    query: &str,
    limit: usize,
    of: impl Fn(&'a T) -> (&'a str, &'a str, &'a str, u64),
) -> Vec<&'a T> {
    // (Then the shorter names: of two called "Firefox", `firefox` before
    // `firefox-eme-free`.)
    let length = |text: &str| text.chars().count();
    let mut found: Vec<(u8, std::cmp::Reverse<u64>, usize, usize, usize)> = items
        .iter()
        .enumerate()
        .filter_map(|(at, item)| {
            let (name, key, about, wanted) = of(item);
            Some((fits(query, name, key, about)?, std::cmp::Reverse(wanted), length(name), length(key), at))
        })
        .collect();
    found.sort_unstable();
    found.into_iter().take(limit).map(|(.., at)| &items[at]).collect()
}

#[cfg(test)]
mod tests;
