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
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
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
    /// The file could not be made sense of, and was put aside here: for the person to be told.
    #[serde(skip)]
    pub set_aside: Option<PathBuf>,
}

/// What the file has, as it is written. Another app may be newer, and keep more in it than
/// this one knows: whatever this one does not know, or cannot read, stays as it is.
type Written = Map<String, Value>;

/// A list of things in the file, each read by itself: one that cannot be read does not cost
/// the others.
fn each<T: DeserializeOwned>(written: &Written, name: &str) -> Vec<T> {
    let all = written.get(name).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    all.iter().filter_map(read_one).collect()
}

fn read_one<T: DeserializeOwned>(one: &Value) -> Option<T> {
    // (Something that is not there is written in two ways: by leaving it out, or as `null`.)
    fn said(one: &Value) -> Value {
        match one {
            Value::Object(fields) => {
                fields.iter().filter(|(_, value)| !value.is_null()).map(|(k, v)| (k.clone(), said(v))).collect()
            }
            other => other.clone(),
        }
    }
    serde_json::from_value(said(one)).ok()
}

/// What tells a thing in one of the lists apart from the others there.
fn id_of(name: &str, one: &Value) -> [String; 2] {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    match name {
        "stations" => [text(&one["id"]), String::new()],
        "shows" => [text(&one["feed"]), String::new()],
        _ => [text(&one["episode"]["id"]), text(&one["show"]["feed"])],
    }
}

/// Add to `now` what only `was` has.
fn add_unknown(now: &mut Value, was: &Value) {
    if let (Value::Object(now), Value::Object(was)) = (now, was) {
        for (name, value) in was {
            match now.get_mut(name) {
                Some(known) => add_unknown(known, value),
                None => _ = now.insert(name.clone(), value.clone()),
            }
        }
    }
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
        match std::fs::read(file) {
            // (Put aside only in turn: another app may be writing there.)
            Ok(bytes) if serde_json::from_slice::<Written>(&bytes).is_err() => {
                let _turn = Turn::wait(file);
                Kept::written(file).map_or_else(|_| Kept::default(), |(kept, _)| kept)
            }
            Ok(bytes) => Kept::of(&serde_json::from_slice(&bytes).unwrap_or_default()),
            Err(_) => Kept::default(),
        }
    }

    /// The file as it is read and as it is written. For whoever has the turn.
    fn written(file: &Path) -> Result<(Kept, Written)> {
        match library::read::<Written>(file) {
            Ok(written) => {
                let written = written.unwrap_or_default();
                Ok((Kept::of(&written), written))
            }
            Err(Opened::Unreadable(why)) => Err(Error::Unsupported(why)),
            Err(Opened::SetAside(aside)) => Ok((Kept { set_aside: Some(aside), ..Kept::default() }, Map::new())),
            Err(_) => Ok(Default::default()),
        }
    }

    fn of(written: &Written) -> Kept {
        Kept {
            stations: each(written, "stations"),
            shows: each(written, "shows"),
            episodes: each(written, "episodes"),
            plain: each(written, "plain"),
            off: each(written, "off"),
            set_aside: None,
        }
    }

    /// As it is to be written, over what was there.
    fn over(&self, was: &Written) -> Result<Value> {
        let mut now = serde_json::to_value(self)?;
        for name in ["stations", "shows", "episodes"] {
            let Some(now) = now[name].as_array_mut() else { continue };
            let Some(was) = was.get(name).and_then(Value::as_array) else { continue };
            for one in now.iter_mut() {
                let id = id_of(name, one);
                if let Some(was) = was.iter().find(|was| id_of(name, was) == id) {
                    add_unknown(one, was);
                }
            }
            let known = |one: &Value| match name {
                "stations" => read_one::<Station>(one).is_some(),
                "shows" => read_one::<Show>(one).is_some(),
                _ => read_one::<Begun>(one).is_some(),
            };
            for (at, one) in was.iter().enumerate().filter(|(_, one)| !known(one)) {
                // (Where it was. One that was kept anew since can be read now.)
                let id = id_of(name, one);
                if id == [String::new(), String::new()] || now.iter().all(|now| id_of(name, now) != id) {
                    now.insert(at.min(now.len()), one.clone());
                }
            }
        }
        for name in ["stations", "shows", "episodes", "plain", "off"] {
            match (now[name].as_array_mut(), was.get(name)) {
                (Some(now), Some(Value::Array(was))) if name == "plain" || name == "off" => {
                    now.extend(was.iter().filter(|one| !one.is_string()).cloned());
                }
                (_, None | Some(Value::Array(_))) => {}
                // (A list that has become something else is only written over by what is new.)
                (Some(nothing), Some(other)) if nothing.is_empty() => now[name] = other.clone(),
                _ => {}
            }
        }
        if let Value::Object(now) = &mut now {
            for (name, value) in was {
                now.entry(name.clone()).or_insert_with(|| value.clone());
            }
        }
        Ok(now)
    }

    /// Change what is in the file, and give what it says then. It is read anew each time:
    /// another app may have written there since. One that is there and cannot be read is
    /// not written over.
    pub fn change(file: &Path, change: impl FnOnce(&mut Kept)) -> Result<Kept> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let _turn = Turn::wait(file);
        let (mut kept, was) = Kept::written(file)?;
        change(&mut kept);
        library::write_private(file, serde_json::to_string(&kept.over(&was)?)?.as_bytes())?;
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
