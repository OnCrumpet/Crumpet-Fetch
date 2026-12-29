//! How widely each app is used, by what the stores themselves count.
//!
//! What the home page puts forward was a list written by hand. It is worked out here
//! instead, on the device, from numbers anybody may look up:
//!
//! * Flathub's installs in the last month, for its most used apps (asked once a day);
//! * Homebrew's installs of Mac apps in the last thirty and ninety days (once a week);
//! * Google Play's installs, a round figure that hardly moves, for the apps the bundled
//!   lists name (`data/play-installs.txt`, made at a release by `scripts/play-installs.py`:
//!   a page of over a megabyte for each app is not for every device to fetch);
//! * whether a service's website is among the thousand most visited (`data/web-top.txt`);
//! * for a service, the installs of the apps others make for it. YouTube has no app on
//!   Flathub, and tens of thousands a month install one to watch it there.
//!
//! An app's number at one store counts on every device: what Mac users install says
//! something of an app's Windows build, too. That two ids are the same app is a fact the
//! hand-kept lists hold (`essentials`, `related`); how high it stands is never in them.
//!
//! The numbers do not compare: a thousand million installs is a lot on Google Play, and a
//! hundred thousand is on Flathub. So each is set against its own store's tenth highest,
//! on a scale where ten times as many is one step up, and an app's best store counts
//! most (`score`). Debian's and Arch's counts are left out on purpose: they count what
//! came with the system.
//!
//! Nothing about the person or the device is sent: the same lists are asked for by all.

use crate::essentials::Essential;
use crate::http::Http;
use crate::model::{AppId, AppSummary, SourceKind};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

const DAY: u64 = 24 * 60 * 60;
/// The form of the file kept on the device. Another is not read, and fetched anew.
const FORM: u32 = 1;
/// How many of Flathub's most used are asked for: one answer, some 130 KB as sent.
/// [250 on 2026-12-28 went down to six thousand installs a month.]
const FLATHUB_MOST: usize = 250;
/// How many of Homebrew's are kept, of some seventeen thousand it counts.
const HOMEBREW_MOST: usize = 3_000;

/// One app of Flathub's most used, as kept on the device.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Charted {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub verified: bool,
    pub installs: u64,
    /// What Flathub files it under, in its own words ("audiovideo", "Player").
    #[serde(default)]
    pub filed: Vec<String>,
    /// The processors it is built for.
    #[serde(default)]
    pub arches: Vec<String>,
    /// Flathub's own word that it fits a phone's screen.
    #[serde(default)]
    pub touch: bool,
}

/// One of Homebrew's, with its installs in thirty days and in ninety.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Cask {
    pub name: String,
    pub month: u64,
    pub quarter: u64,
}

impl Cask {
    /// This month's installs beside a usual month's of the last three.
    fn rise(&self) -> Option<f32> {
        const ENOUGH: u64 = 1_000;
        (self.month >= ENOUGH && self.quarter > 0).then(|| self.month as f32 * 3.0 / self.quarter as f32)
    }
}

/// What is kept on the device between starts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Kept {
    form: u32,
    #[serde(default)]
    language: String,
    #[serde(default)]
    flathub_read: u64,
    #[serde(default)]
    flathub: Vec<Charted>,
    #[serde(default)]
    homebrew_read: u64,
    #[serde(default)]
    homebrew: Vec<Cask>,
}

/// The file it is kept in, among what can be fetched again.
const KEPT_AS: &str = "charts.json";

impl Kept {
    /// Nothing, where there is no such file or it is not one this version can read.
    fn read(dir: &Path) -> Kept {
        std::fs::read_to_string(dir.join(KEPT_AS))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .filter(|kept: &Kept| kept.form == FORM)
            .unwrap_or_default()
    }
}

/// Which stores may be asked: one the person has turned off is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ask {
    pub flathub: bool,
    pub homebrew: bool,
}

/// How widely an app is used.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Standing {
    /// 0 (nobody says) to 1 (among the ten most used wherever it is counted).
    pub score: f32,
    /// At how many of the stores it is much used.
    pub stores: usize,
}

/// The numbers in use.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Charts {
    kept: Kept,
    flathub: HashMap<String, u64>,
    homebrew: HashMap<String, u64>,
    /// Each store's tenth highest number, which is a full mark there.
    full_flathub: u64,
    full_homebrew: u64,
    /// How the app in the middle of Homebrew's rose this month.
    usual_rise: Option<f32>,
}

/// Google Play's installs, from the bundled list, and its tenth highest.
fn play() -> &'static (HashMap<String, u64>, u64) {
    static LIST: OnceLock<(HashMap<String, u64>, u64)> = OnceLock::new();
    LIST.get_or_init(|| {
        let list: HashMap<String, u64> = include_str!("../data/play-installs.txt")
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split_once(' '))
            .filter_map(|(package, installs)| Some((package.to_ascii_lowercase(), installs.trim().parse().ok()?)))
            .collect();
        let full = tenth(list.values().copied());
        (list, full)
    })
}

/// The tenth highest of these numbers (the lowest, where there are fewer).
fn tenth(numbers: impl Iterator<Item = u64>) -> u64 {
    let mut numbers: Vec<u64> = numbers.collect();
    numbers.sort_unstable_by(|a, b| b.cmp(a));
    numbers.get(9).or(numbers.last()).copied().unwrap_or(0)
}

/// How a store's number stands beside that store's tenth highest, 0 to 1.
fn mark(number: u64, full: u64) -> f32 {
    if number == 0 || full == 0 {
        return 0.0;
    }
    ((number as f64).ln_1p() / (full as f64).ln_1p()).min(1.0) as f32
}

/// A store where an app is about as much used as that store's best counts as one where it
/// is popular.
const POPULAR: f32 = 0.7;

/// The marks as one: the best counts most, the next two bear it out, and the rest add
/// nothing. An app loved in one place is not held back by the places that do not count it.
fn score(marks: &[f32]) -> f32 {
    let mut marks: Vec<f32> = marks.to_vec();
    marks.sort_by(|a, b| b.total_cmp(a));
    [0.7, 0.2, 0.1].iter().zip(marks).map(|(share, mark)| share * mark).sum()
}

/// Is this one of the thousand websites most visited, by itself or by an address under it
/// (Spotify's is there as open.spotify.com)?
fn much_visited(host: &str) -> bool {
    let is_it = |top: &&str| *top == host || top.strip_suffix(host).is_some_and(|under| under.ends_with('.'));
    crate::source::web::top_hosts().iter().any(is_it)
}

/// The place of a known app, and of a service, in their lists.
type Places = (Option<usize>, Option<usize>);

/// Where each id is in the lists: which of the known apps goes by it, and which service it
/// is a maker's own app of.
fn listed() -> &'static HashMap<String, Places> {
    static LIST: OnceLock<HashMap<String, Places>> = OnceLock::new();
    LIST.get_or_init(|| {
        let mut list: HashMap<String, Places> = HashMap::new();
        for (at, app) in crate::essentials::all().iter().enumerate() {
            for id in &app.ids {
                list.entry(id.to_ascii_lowercase()).or_default().0.get_or_insert(at);
            }
        }
        for (at, family) in crate::related::families().iter().enumerate() {
            for member in family.members.iter().filter(|member| !member.shared && makers_own(member)) {
                list.entry(member.id.to_ascii_lowercase()).or_default().1.get_or_insert(at);
            }
        }
        list
    })
}

fn makers_own(member: &crate::related::Member) -> bool {
    member.official || !member.same_as.is_empty()
}

/// Every id of the app that goes by these: what the list of known apps has for it, and
/// where it is a service's, its maker's other apps for that. And apart from them, the apps
/// others make for the service: these say that people want it. (Not the other way round:
/// that YouTube is much visited says nothing of how many use FreeTube.)
pub(crate) fn whole_app<'a>(ids: impl IntoIterator<Item = &'a str>) -> (Vec<String>, Vec<String>) {
    let mut own: Vec<String> = ids.into_iter().map(str::to_ascii_lowercase).collect();
    let mut others: Vec<String> = Vec::new();
    let mut at = 0;
    while at < own.len() {
        let (app, service) = listed().get(&own[at]).copied().unwrap_or_default();
        let named = app.iter().flat_map(|app| &crate::essentials::all()[*app].ids).map(|id| (id, true));
        let members = service.iter().flat_map(|service| &crate::related::families()[*service].members);
        let members = members.filter(|member| !member.shared).map(|member| (&member.id, makers_own(member)));
        for (id, is_own) in named.chain(members) {
            let (id, list) = (id.to_ascii_lowercase(), if is_own { &mut own } else { &mut others });
            if !list.contains(&id) {
                list.push(id);
            }
        }
        at += 1;
    }
    (own, others)
}

impl Charts {
    /// What is known without asking anybody: a first start, or one with no network.
    pub fn bundled() -> Charts {
        Charts::from_kept(Kept::default())
    }

    fn from_kept(kept: Kept) -> Charts {
        let flathub: HashMap<String, u64> =
            kept.flathub.iter().map(|app| (app.id.to_ascii_lowercase(), app.installs)).collect();
        let homebrew: HashMap<String, u64> =
            kept.homebrew.iter().map(|cask| (cask.name.to_ascii_lowercase(), cask.month)).collect();
        let mut rises: Vec<f32> = kept.homebrew.iter().filter_map(Cask::rise).collect();
        rises.sort_by(f32::total_cmp);
        Charts {
            usual_rise: rises.get(rises.len() / 2).copied(),
            full_flathub: tenth(flathub.values().copied()),
            full_homebrew: tenth(homebrew.values().copied()),
            flathub,
            homebrew,
            kept,
        }
    }

    /// The numbers as last fetched, however old, without asking anybody: for the first
    /// look at the home page, which would else be put in another order moments later.
    pub fn last_kept(dir: &Path) -> Charts {
        Charts::from_kept(Kept::read(dir))
    }

    /// The numbers as last fetched, asked for again where they are old: Flathub's after a
    /// day, or where they were in another language, and Homebrew's after a week. A store
    /// that does not answer keeps the numbers it had; one the person turned off is neither
    /// asked nor counted.
    pub fn load(http: &dyn Http, dir: &Path, language: &str, ask: Ask, now: u64) -> Charts {
        // (One at a time: a setting switched to and fro asks twice, and both write the file.)
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|held| held.into_inner());
        let mut kept = Kept::read(dir);
        let before = kept.clone();
        kept.form = FORM;
        // (A clock put back leaves a time still to come: old, too.)
        let old = |read: u64, days: u64| now < read || now - read >= days * DAY;
        if ask.flathub && (old(kept.flathub_read, 1) || kept.language != language) {
            if let Ok(apps) = crate::source::flathub::most_used(http, language, FLATHUB_MOST) {
                if !apps.is_empty() {
                    (kept.flathub, kept.flathub_read, kept.language) = (apps, now, language.to_string());
                }
            }
        }
        if ask.homebrew && old(kept.homebrew_read, 7) {
            if let Ok(casks) = crate::source::homebrew::most_used(http, HOMEBREW_MOST) {
                if !casks.is_empty() {
                    (kept.homebrew, kept.homebrew_read) = (casks, now);
                }
            }
        }
        if kept != before {
            // (Written beside it and put in its place: a start cut short leaves the old one.)
            let (path, fresh) = (dir.join(KEPT_AS), dir.join("charts.json.new"));
            let _ = std::fs::create_dir_all(dir)
                .and_then(|_| std::fs::write(&fresh, serde_json::to_string(&kept).unwrap_or_default()))
                .and_then(|_| std::fs::rename(&fresh, &path));
        }
        if !ask.flathub {
            kept.flathub.clear();
        }
        if !ask.homebrew {
            kept.homebrew.clear();
        }
        Charts::from_kept(kept)
    }

    /// Flathub's most used, the most used first.
    pub fn flathub(&self) -> &[Charted] {
        &self.kept.flathub
    }

    /// How widely the app is used that goes by these ids, or by others that the lists know
    /// it by.
    pub fn of_ids<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> Standing {
        let (own, others) = whole_app(ids);
        let highest = |prefix: &str, count: &dyn Fn(&str) -> Option<u64>| {
            own.iter().filter_map(|id| id.strip_prefix(prefix)).filter_map(count).max().unwrap_or(0)
        };
        let (installs, full_play) = play();
        let flathub = mark(highest("flathub:", &|id| self.flathub.get(id).copied()), self.full_flathub);
        let homebrew = mark(highest("brew:", &|id| self.homebrew.get(id).copied()), self.full_homebrew);
        let play = mark(highest("play:", &|id| installs.get(id).copied()), *full_play);
        let visited = own.iter().filter_map(|id| id.strip_prefix("web:")).any(much_visited);
        let through_others = others.iter().filter_map(|id| self.flathub.get(id.strip_prefix("flathub:")?)).sum();
        let marks = [flathub, homebrew, play, f32::from(visited), mark(through_others, self.full_flathub)];
        Standing {
            score: score(&marks),
            stores: [flathub, homebrew, play].iter().filter(|mark| **mark >= POPULAR).count(),
        }
    }

    /// How widely a website is used, or the service it is of.
    pub fn of_site(&self, host: &str) -> Standing {
        self.of(&AppId::new(SourceKind::Web, host))
    }

    pub fn of_known(&self, app: &Essential) -> Standing {
        self.of_ids(app.ids.iter().map(String::as_str))
    }

    /// The same for an app of a list kept by hand, which may name it by an id of its own: a
    /// known app of exactly that name is it.
    pub fn of_listed(&self, app: &AppSummary) -> Standing {
        let known = crate::essentials::all().iter().find(|known| known.name == app.name);
        let (by_id, by_name) = (self.of(&app.id), known.map(|known| self.of_known(known)).unwrap_or_default());
        if by_id.score >= by_name.score {
            by_id
        } else {
            by_name
        }
    }

    /// How widely an app is used that has one id: by all the ids it goes by, where the
    /// lists know it.
    pub fn of(&self, id: &AppId) -> Standing {
        match crate::essentials::all().iter().find(|app| app.goes_by(id)) {
            Some(known) => self.of_known(known),
            None => self.of_ids([id.to_string().as_str()]),
        }
    }

    /// How much faster an app is being installed by Homebrew's count this month than over
    /// the last three, beside how all the others are: 2 is twice as much as the usual app.
    /// (Some months all of them go up.) `None` where too few install it to say.
    pub fn rise_of(&self, id: &AppId) -> Option<f32> {
        let (ids, _) = whole_app([id.to_string().as_str()]);
        let name = ids.iter().find_map(|id| id.strip_prefix("brew:"))?;
        let cask = self.kept.homebrew.iter().find(|known| known.name == name)?;
        Some(cask.rise()? / self.usual_rise?)
    }
}

impl Charted {
    /// As an app on a page, where it is built for this processor.
    pub fn summary(&self, arch: Option<&str>) -> Option<AppSummary> {
        if !crate::model::valid_key(SourceKind::Flathub, &self.id)
            || !(self.arches.is_empty() || arch.is_none_or(|arch| self.arches.iter().any(|built| built == arch)))
        {
            return None;
        }
        let mut app = AppSummary::new(AppId::new(SourceKind::Flathub, &*self.id), self.name.clone());
        app.author = self.author.clone();
        app.summary = self.summary.clone();
        app.icon_url = self.icon.clone();
        app.license = self.license.clone();
        app.verified = self.verified;
        app.install_label = Some(crate::asset::Format::FlathubApp.label().to_string());
        app.popularity = Some(self.installs);
        app.homepage = format!("https://flathub.org/apps/{}", self.id);
        app.controls.touch = self.touch;
        crate::categories::map::file_freedesktop(&mut app, &self.filed);
        Some(app)
    }
}

#[cfg(test)]
pub(crate) mod tests;
