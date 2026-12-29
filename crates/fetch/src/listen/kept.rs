//! What the person keeps: stations, the shows they follow, how far they are in an episode,
//! and which of the two they have switched off.
//!
//! In one file for every Crumpet app on the device, beside the library they share: what is
//! begun in one goes on in another.

use super::feed::Episode;
use super::podcasts::Show;
use super::radio::Station;
use super::{left_out, podcasts, Ask};
use crate::error::{Error, Result};
use crate::library::{self, Opened};
use crate::turn::Turn;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Of episodes, so many are remembered: the ones listened to last.
const EPISODES: usize = 500;

/// So near its end an episode counts as heard: what is left is mostly thanks and
/// advertisements. For a short one, a tenth of it.
const NEARLY: f64 = 60.0;

/// Not worth going on with: somebody only tried it.
const TRIED: f64 = 15.0;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    /// The one added last comes first, here and below.
    pub stations: Vec<Station>,
    pub shows: Vec<Show>,
    pub episodes: Vec<Begun>,
    /// The stations that may be played over a connection that is not encrypted, because the
    /// person said so. By address.
    pub plain: Vec<String>,
    /// What is switched off, by its plugin's id ([`super::RADIO`], [`super::PODCASTS`]).
    pub off: Vec<String>,
    /// What a newer app wrote here, which this one does not know: kept as it is.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

/// An episode that somebody began to listen to.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Begun {
    pub episode: Episode,
    /// The show it is from, to go there and to say whose it is.
    pub show: Show,
    /// How far, in seconds, and how long it is.
    pub at: f64,
    pub seconds: f64,
    /// Heard to its end.
    pub heard: bool,
}

impl Kept {
    /// Where it is kept, for a library kept at `library`.
    pub fn file(library: &Path) -> PathBuf {
        // (A demonstration's is its own, as its library is: `demo-library.json`.)
        let name = library.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        library.with_file_name(name.strip_suffix("library.json").unwrap_or_default().to_string() + "listening.json")
    }

    /// What is in the file. Nothing, where there is none or it cannot be read.
    pub fn read(file: &Path) -> Kept {
        library::read(file).ok().flatten().unwrap_or_default()
    }

    /// Change what is in the file, and give what it says then. It is read anew each time:
    /// another app may have written there since. One that is there and cannot be read is
    /// not written over.
    pub fn change(file: &Path, change: impl FnOnce(&mut Kept)) -> Result<Kept> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let _turn = Turn::wait(file);
        let mut kept = match library::read::<Kept>(file) {
            Ok(kept) => kept.unwrap_or_default(),
            Err(Opened::Unreadable(why)) => return Err(Error::Unsupported(why)),
            Err(_) => Kept::default(),
        };
        change(&mut kept);
        library::write_private(file, serde_json::to_string(&kept)?.as_bytes())?;
        Ok(kept)
    }

    pub fn is_on(&self, plugin: &str) -> bool {
        !self.off.iter().any(|off| off == plugin)
    }

    pub fn switch(&mut self, plugin: &str, on: bool) {
        self.off.retain(|off| off != plugin);
        if !on {
            self.off.push(plugin.to_string());
        }
    }

    pub fn has_station(&self, id: &str) -> bool {
        self.stations.iter().any(|station| station.id == id)
    }

    pub fn follows(&self, feed: &str) -> bool {
        self.shows.iter().any(|show| show.feed == feed)
    }

    /// Keep it, or let go of it where it is kept. Is it kept now?
    pub fn turn_station(&mut self, station: &Station) -> bool {
        let had = self.stations.len();
        self.stations.retain(|kept| kept.id != station.id);
        let keeps = self.stations.len() == had;
        if keeps {
            self.stations.insert(0, station.clone());
        }
        keeps
    }

    /// Follow it, or stop where it is followed. Is it followed now?
    pub fn turn_show(&mut self, show: &Show) -> bool {
        let had = self.shows.len();
        self.shows.retain(|kept| kept.feed != show.feed);
        let keeps = self.shows.len() == had;
        if keeps {
            self.shows.insert(0, show.clone());
        }
        keeps
    }

    pub fn may_be_plain(&self, address: &str) -> bool {
        self.plain.iter().any(|agreed| agreed == address)
    }

    /// The person agreed to hear this address over a connection that is not encrypted.
    pub fn agree_to_plain(&mut self, address: &str) {
        if !self.may_be_plain(address) {
            self.plain.push(address.to_string());
        }
    }

    /// What is known of an episode of a show. (Its name for itself is only its own within
    /// the show.)
    pub fn begun(&self, feed: &str, episode: &str) -> Option<&Begun> {
        self.episodes.iter().find(|begun| begun.episode.id == episode && begun.show.feed == feed)
    }

    /// Where to go on with it: the beginning, for one that was not begun or was heard.
    pub fn place(&self, feed: &str, episode: &str) -> f64 {
        self.begun(feed, episode).filter(|begun| !begun.heard).map_or(0.0, |begun| begun.at)
    }

    /// It is being listened to, and is so far.
    pub fn listened(&mut self, show: &Show, episode: &Episode, at: f64, seconds: Option<f64>) {
        let seconds = seconds.or(episode.seconds.map(f64::from)).unwrap_or(0.0).max(0.0);
        let at = at.max(0.0);
        let left = seconds - at;
        let heard = seconds > 0.0 && left <= NEARLY.min(seconds / 10.0);
        let now = Begun { episode: episode.clone(), show: show.clone(), at, seconds, heard };
        self.put(now);
    }

    /// Say that it was heard, or that it was not.
    pub fn mark(&mut self, show: &Show, episode: &Episode, heard: bool) {
        let seconds = f64::from(episode.seconds.unwrap_or(0));
        self.put(Begun { episode: episode.clone(), show: show.clone(), at: 0.0, seconds, heard });
    }

    fn put(&mut self, mut now: Begun) {
        // (What it says of itself is long, and is in the show's feed.)
        now.episode.about.clear();
        now.show.about.clear();
        self.episodes.retain(|one| one.episode.id != now.episode.id || one.show.feed != now.show.feed);
        self.episodes.insert(0, now);
        self.episodes.truncate(EPISODES);
    }

    /// The episodes to go on with, the last one first.
    pub fn to_go_on_with<'a>(&'a self, ask: &'a Ask) -> impl Iterator<Item = &'a Begun> {
        self.episodes.iter().filter(move |one| {
            !one.heard
                && one.at >= TRIED
                && !podcasts::hidden(ask, &one.show)
                && !(ask.policy.family_mode && one.episode.explicit)
                && !left_out(ask, [one.episode.title.as_str()])
        })
    }
}
