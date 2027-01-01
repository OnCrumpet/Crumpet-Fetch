//! What the person likes, for the suggestions put in front of them: worked out and kept on
//! the device, and sent to nobody.
//!
//! It is one file (`taste.json`, beside the shared library) that every Crumpet app on the
//! device goes by: something liked in one is liked in the others. The person can see all of
//! it, change it, and delete it. What the library says already (what is installed, for how
//! long a game was played, the favourites) is not copied here: it is read when it is
//! needed ([`Taste::signs`]), so that what leaves the library stops counting.
//!
//! Never kept here: what was searched for, torrents, anything for adults or not
//! recommended at all, and the pages of apps on somebody's own list.
//!
//! In Family mode nothing is learnt and nothing personal is suggested.

use crate::error::Result;
use crate::library::Library;
use crate::model::{AppId, AppSummary, SourceKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const DAY: u64 = 24 * 60 * 60;
/// How long a look at a page, or something removed at once, counts at all.
const FORGOTTEN: u64 = 180 * DAY;
/// How long until a look at a page counts half.
const HALF: f64 = (30 * DAY) as f64;
/// No more pages than this are remembered, the latest first.
const PAGES: usize = 300;

// How much each counts. [Chosen, not measured: to be tried on real libraries.]
const LIKED: f64 = 5.0;
const WANTED: f64 = 3.0;
const HAS: f64 = 1.0;
/// Ten hours of a game count one more, up to this many more.
const PLAYED_AT_MOST: f64 = 4.0;
const LOOKED_AT_MOST: f64 = 2.0;
/// What one hidden thing, or one removed at once, takes from its kind.
const AGAINST: f64 = 0.5;
/// From here a sign is strong: liked, or a game played for thirty hours.
const STRONG: f64 = 4.0;

/// Something the person said a word about, with enough to show it without the network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    pub id: String,
    pub name: String,
    /// What it is, as [`kind_of`] has it; empty where nobody says.
    #[serde(default)]
    pub kind: String,
    /// When, in seconds since the Unix epoch.
    #[serde(default)]
    pub at: u64,
}

/// A page the person opened, and how often.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Looked {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub times: u32,
    /// The last time, in seconds since the Unix epoch.
    #[serde(default)]
    pub last: u64,
}

/// What the person said of a whole kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leaning {
    Never,
    Less,
    /// Nothing said: what they do decides.
    Normal,
    More,
}

impl Leaning {
    /// As a number in the file. (One this version does not know is the nearest it does.)
    fn of(number: i64) -> Leaning {
        match number {
            i64::MIN..=-2 => Leaning::Never,
            -1 => Leaning::Less,
            0 => Leaning::Normal,
            _ => Leaning::More,
        }
    }

    fn number(self) -> i64 {
        match self {
            Leaning::Never => -2,
            Leaning::Less => -1,
            Leaning::Normal => 0,
            Leaning::More => 1,
        }
    }

    fn times(self) -> f64 {
        match self {
            Leaning::Never => 0.0,
            Leaning::Less => 0.35,
            Leaning::Normal => 1.0,
            Leaning::More => 1.8,
        }
    }
}

/// The file.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Taste {
    /// Whether to learn and suggest, once the person has chosen; until then the client's own
    /// beginning holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// Somebody else is using the device for now: nothing is learnt or suggested.
    pub paused: bool,
    pub liked: Vec<Known>,
    /// Not to be suggested again. Holds with the rest switched off, too.
    pub hidden: Vec<Known>,
    pub looked: Vec<Looked>,
    /// Removed within a day of being installed.
    pub left: Vec<Known>,
    /// What was said of whole kinds, as numbers (see [`Leaning`]).
    pub kinds: BTreeMap<String, i64>,
    /// What a newer app wrote here, kept for it.
    #[serde(flatten)]
    more: serde_json::Map<String, serde_json::Value>,
}

/// What an app is, in one word to compare by: a game's kind ("games/racing"), else the most
/// telling of its categories; empty where its source says neither.
pub fn kind_of(app: &AppSummary) -> String {
    match (app.game_kind, app.categories.first()) {
        (Some(game), _) => format!("games/{game}"),
        (None, Some(kind)) => kind.to_string(),
        (None, None) => String::new(),
    }
}

/// May it be remembered at all?
pub fn may_be_kept(app: &AppSummary) -> bool {
    !app.adult && !app.restricted && !matches!(app.id.source, SourceKind::Torrent | SourceKind::Own)
}

/// Is `other` what was set aside of a damaged file of this name, or what a write that was cut
/// short left of it (`library::write_private`)?
fn is_copy_of(name: &str, other: &str) -> bool {
    let rest = other.strip_prefix(name).unwrap_or_default();
    rest.starts_with(".corrupt-") || rest.starts_with('.') && rest.ends_with(".tmp")
}

impl Known {
    fn of(app: &AppSummary, now: u64) -> Known {
        Known { id: app.id.to_string(), name: app.name.clone(), kind: kind_of(app), at: now }
    }
}

impl Taste {
    /// Where it is kept, for a library kept at `library`.
    pub fn file(library: &Path) -> PathBuf {
        // (A demonstration's is its own, as its library is: `demo-library.json`.)
        let name = library.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        library.with_file_name(name.strip_suffix("library.json").unwrap_or_default().to_string() + "taste.json")
    }

    /// What is kept now. A file that is there and cannot be read may have said "off", so it
    /// counts as that until the person chooses again.
    pub fn read(library: &Path) -> Taste {
        let off = || Taste { on: Some(false), ..Taste::default() };
        match std::fs::read(Taste::file(library)) {
            Ok(text) => serde_json::from_slice(&text).unwrap_or_else(|_| off()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Taste::default(),
            Err(_) => off(),
        }
    }

    /// Change it, with what another app wrote a moment ago kept. A damaged file is kept
    /// beside it under another name; one that cannot be read just now is left alone, and
    /// nothing is changed. A change that changes nothing writes nothing.
    pub fn change(library: &Path, change: impl FnOnce(&mut Taste)) -> Result<Taste> {
        let file = Taste::file(library);
        let _turn = crate::turn::Turn::wait(&file);
        match std::fs::read(&file) {
            Ok(text) if serde_json::from_slice::<Taste>(&text).is_err() => {
                // (Copied, not moved: until the new one is written, this one says "off".)
                std::fs::copy(&file, crate::library::corrupt_path(&file, crate::library::now_unix()))?;
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        let before = Taste::read(library);
        let mut taste = before.clone();
        change(&mut taste);
        if taste != before {
            crate::library::write_private(&file, serde_json::to_string_pretty(&taste)?.as_bytes())?;
        }
        Ok(taste)
    }

    /// Delete everything that was learnt or said, whatever state the file is in, and the
    /// copies set aside of damaged ones. Only whether it is on stays.
    pub fn delete_all(library: &Path) -> Result<Taste> {
        let file = Taste::file(library);
        let _turn = crate::turn::Turn::wait(&file);
        let before = Taste::read(library);
        let bare = Taste { on: before.on, paused: before.paused, ..Taste::default() };
        crate::library::write_private(&file, serde_json::to_string_pretty(&bare)?.as_bytes())?;
        let (Some(folder), Some(name)) = (file.parent(), file.file_name().and_then(|name| name.to_str())) else {
            return Ok(bare);
        };
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            if entry.file_name().to_str().is_some_and(|other| is_copy_of(name, other)) {
                std::fs::remove_file(entry.path())?;
            }
        }
        Ok(bare)
    }

    /// Is there anything for [`Taste::delete_all`] to delete? A damaged file and the copies
    /// of one hold what was learnt as well, though nothing of it can be shown.
    pub fn anything_kept(library: &Path) -> bool {
        let file = Taste::file(library);
        let kept = match std::fs::read(&file) {
            Ok(text) => serde_json::from_slice::<Taste>(&text)
                .map_or(true, |taste| taste != Taste { on: taste.on, paused: taste.paused, ..Taste::default() }),
            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
        };
        let name = file.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        kept || file.parent().and_then(|folder| std::fs::read_dir(folder).ok()).is_some_and(|all| {
            all.flatten().any(|entry| entry.file_name().to_str().is_some_and(|other| is_copy_of(name, other)))
        })
    }

    /// Is anything learnt and suggested now? `from_the_start` is how the client begins,
    /// before the person has chosen.
    pub fn is_on(&self, family_mode: bool, from_the_start: bool) -> bool {
        !family_mode && !self.paused && self.on.unwrap_or(from_the_start)
    }

    pub fn likes(&self, id: &AppId) -> bool {
        self.liked.iter().any(|known| known.id == id.to_string())
    }

    pub fn hides(&self, id: &AppId) -> bool {
        self.hidden.iter().any(|known| known.id == id.to_string())
    }

    /// The person pressed Like. (Their own word, so it is kept with learning paused or off.)
    pub fn like(&mut self, app: &AppSummary, now: u64) {
        if may_be_kept(app) && !self.likes(&app.id) {
            self.hidden.retain(|known| known.id != app.id.to_string());
            self.liked.insert(0, Known::of(app, now));
        }
    }

    /// The person pressed Not interested.
    pub fn hide(&mut self, app: &AppSummary, now: u64) {
        if may_be_kept(app) && !self.hides(&app.id) {
            self.liked.retain(|known| known.id != app.id.to_string());
            self.hidden.insert(0, Known::of(app, now));
        }
    }

    /// Like or Not interested was pressed again: neither is said of it now.
    pub fn take_back(&mut self, id: &str) {
        for list in [&mut self.liked, &mut self.hidden] {
            list.retain(|known| known.id != id);
        }
    }

    /// That its page was opened. What the person said of it themselves stays.
    pub fn forget_page(&mut self, id: &str) {
        self.looked.retain(|looked| looked.id != id);
    }

    /// That it was removed soon after it came.
    pub fn forget_removal(&mut self, id: &str) {
        self.left.retain(|known| known.id != id);
    }

    pub fn lean(&mut self, kind: &str, leaning: Leaning) {
        match leaning {
            Leaning::Normal => self.kinds.remove(kind),
            _ => self.kinds.insert(kind.to_string(), leaning.number()),
        };
    }

    /// What was said of this kind, or of games as a whole where nothing was of a game's.
    pub fn leaning(&self, kind: &str) -> Leaning {
        let whole = kind.split('/').next().unwrap_or(kind);
        let said = self.kinds.get(kind).or_else(|| self.kinds.get(whole));
        said.map_or(Leaning::Normal, |number| Leaning::of(*number))
    }

    /// The person opened its page. To be called only while it is on ([`Taste::is_on`]).
    pub fn opened(&mut self, app: &AppSummary, now: u64) {
        self.let_go(now);
        if !may_be_kept(app) {
            return;
        }
        let id = app.id.to_string();
        let before = self.looked.iter().position(|looked| looked.id == id).map(|at| self.looked.remove(at));
        let times = before.map_or(0, |looked| looked.times).saturating_add(1);
        self.looked.insert(0, Looked { id, name: app.name.clone(), kind: kind_of(app), times, last: now });
        self.looked.truncate(PAGES);
    }

    /// The person removed it. Counts against its kind where that was within a day. To be
    /// called only while it is on.
    pub fn removed(&mut self, app: &AppSummary, installed_at: u64, now: u64) {
        self.let_go(now);
        let soon = installed_at > 0 && installed_at <= now && now - installed_at < DAY;
        if soon && may_be_kept(app) {
            self.left.retain(|known| known.id != app.id.to_string());
            self.left.insert(0, Known::of(app, now));
        }
    }

    /// What is too old to count goes. (And what is from days to come, by a clock that was
    /// since put right: it would stay for as long as the clock had been wrong.)
    fn let_go(&mut self, now: u64) {
        let counts = |at: u64| at <= now + DAY && now.saturating_sub(at) < FORGOTTEN;
        self.looked.retain(|looked| counts(looked.last));
        self.left.retain(|known| counts(known.at));
    }

    /// Everything that speaks for something, from here and from the library, for the day's
    /// picks. `played` is how long games ran elsewhere than from here, in seconds, by id.
    pub fn signs(&self, on: bool, library: &Library, played: &[(AppId, u64)], now: u64) -> Signs {
        let mut signs = Signs { on, taste: self.clone(), all: Vec::new() };
        signs.taste.let_go(now);
        if !on {
            return signs;
        }
        let mut all: Vec<Told> = Vec::new();
        let mut add = |id: &str, name: &str, kind: &str, why: Sign, weight: f64| {
            let Some(id) = AppId::parse(id).filter(|id| !self.hides(id)) else { return };
            let mut told = Told { id, name: name.to_string(), kind: kind.to_string(), why, weight };
            // (One app is one sign, its strongest, with the kind whichever of them knows.)
            match all.iter_mut().find(|other| other.id == told.id) {
                Some(other) => {
                    if told.kind.is_empty() {
                        told.kind = other.kind.clone();
                    }
                    if told.weight > other.weight {
                        *other = told;
                    } else {
                        other.kind = told.kind;
                    }
                }
                None => all.push(told),
            }
        };
        for known in &self.liked {
            add(&known.id, &known.name, &known.kind, Sign::Liked, LIKED);
        }
        for app in library.library.iter().filter(|app| !app.adult && app.inside.is_empty()) {
            let elsewhere = |id: AppId| played.iter().find(|(other, _)| *other == id).map_or(0, |(_, time)| *time);
            // (The larger, not both: a store's own count holds what was started from here.)
            let time = AppId::parse(&app.id).map_or(0, elsewhere).max(app.played);
            let more = (time as f64 / 36_000.0).min(PLAYED_AT_MOST);
            let why = if time >= 3_600 { Sign::Played } else { Sign::Has };
            add(&app.id, &app.name, "", why, HAS + more);
        }
        for wanted in library.favourites.iter().filter(|wanted| !wanted.adult && !wanted.brought) {
            add(&wanted.id, &wanted.name, "", Sign::Wanted, WANTED);
        }
        for looked in signs.taste.looked.iter().filter(|looked| looked.times >= 2) {
            let age = now.saturating_sub(looked.last) as f64;
            let weight = (f64::from(looked.times) * 0.5).min(LOOKED_AT_MOST) * 0.5_f64.powf(age / HALF);
            add(&looked.id, &looked.name, &looked.kind, Sign::Looked, weight);
        }
        signs.all = all;
        signs
    }
}

/// What speaks for something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Liked,
    Played,
    /// It is among the favourites.
    Wanted,
    Looked,
    Has,
}

/// One thing that says what the person likes.
#[derive(Debug, Clone, PartialEq)]
pub struct Told {
    pub id: AppId,
    pub name: String,
    /// Empty where it is not known here; the lists may say.
    pub kind: String,
    pub why: Sign,
    pub weight: f64,
}

/// All of them, as the day's picks go by them (`picks::From::taste`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Signs {
    /// Switched off, only what is hidden counts.
    pub on: bool,
    pub all: Vec<Told>,
    taste: Taste,
}

impl Signs {
    /// May it be suggested at all? Not what the person hid, by any id it goes by, nor, while
    /// it is on, a kind they want none of.
    pub fn allow(&self, app: &AppSummary) -> bool {
        let hidden = || {
            let ids = crate::charts::whole_app([app.id.to_string().as_str()]).0;
            self.taste
                .hidden
                .iter()
                .any(|known| known.id == app.id.to_string() || ids.contains(&known.id.to_ascii_lowercase()))
        };
        !(self.on && self.taste.leaning(&kind_of(app)) == Leaning::Never) && !hidden()
    }

    /// How much one counts, for something of this kind, with what was said of the kind and
    /// what speaks against it.
    pub fn weight(&self, told: &Told, kind: &str) -> f64 {
        let of_it = |known: &&Known| !kind.is_empty() && known.kind == kind;
        let against = self.taste.hidden.iter().chain(&self.taste.left).filter(of_it).count();
        (told.weight - AGAINST * against as f64).max(0.0) * self.taste.leaning(kind).times()
    }
}

/// Is that enough for the big banner?
pub fn is_strong(weight: f64) -> bool {
    weight >= STRONG
}

#[cfg(test)]
mod tests;
