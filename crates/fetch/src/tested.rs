//! Which apps Crumpet's own testers have tried, on what, and how it went.
//!
//! A test is one small file, written once and never edited: the app at one source, its
//! version, the device and system it was tried on, the day, and how it went. A failed
//! test is kept like any other. They are gathered in public and published as one list
//! (`LIST`), which a client fetches once a day (`load`); a copy comes with Crumpet
//! Market (`data/tested.json`). Nobody can pay for one, so a test has no word for it.
//!
//! A test counts for the copy it was done with: Flathub's says nothing of the `.deb`.
//! How much it says to a person depends on how like theirs the device was (`Reach`),
//! and on its age (`Known::mark`):
//!
//! * a pass on a device like theirs is a mark, and lifts the app a little in a search
//!   (`rank`), for `COUNTS_FOR` days;
//! * a pass on another kind of Linux is a mark without the lift;
//! * a failure counts only against the very version that failed, so where a source
//!   does not say in a search which version it has (Flathub), only the page, which
//!   knows, can tell of it;
//! * all else is told on the app's page alone (`Known::told`).
//!
//! Others' tests (Valve's for the Steam Deck, LinuxPhoneApps.org's) are not kept here:
//! they stay theirs, by name.

use crate::http::Http;
use crate::model::{days_since, AppId, SourceKind};
use crate::platform::{Os, Platform, PRESETS};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cmp::{Ordering, Reverse};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime};

/// Where the list is published.
pub const LIST: &str = "https://raw.githubusercontent.com/OnCrumpet/Crumpet-Fetch-Recipes/published/tested.json";
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// The newest form of one test this copy reads.
pub const FORMAT: u32 = 1;
/// How many days a pass counts for. (Not tied to the version: a browser has a new one
/// every other week, and its mark would hardly ever be seen.)
pub const COUNTS_FOR: i64 = 183;
/// More than any list of ours will be: what is longer is something else.
const LONGEST_LIST: usize = 4 * 1024 * 1024;
const LONGEST_NOTE: usize = 280;

/// How a test went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Works,
    /// It works, and there is something to know, which the note says.
    WorksWithNotes,
    Fails,
}

/// Who did it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tester {
    Person,
    Ai,
}

/// What it was done on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Machine {
    Real,
    Virtual,
}

/// One test, as its file holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Test {
    pub format: u32,
    /// Its file's name: see [`Test::id_for`].
    pub id: String,
    /// The app at the source it was installed from: `flathub:org.mozilla.firefox`.
    pub app: String,
    /// The app's name, for whoever reads the file.
    pub name: String,
    /// The version tried.
    pub version: String,
    /// The kind of device, as one of [`PRESETS`].
    pub device: String,
    /// The system, as it calls itself: "Fedora Linux 43".
    pub system: String,
    pub machine: Machine,
    pub by: Tester,
    /// `YYYY-MM-DD`.
    pub date: String,
    pub result: Outcome,
    /// What to know, in English, in the tester's words.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// Why it no longer holds, where it was found to be wrong. It then counts for
    /// nothing, and stays in the list so that this can be seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub withdrawn: Option<String>,
    /// The versions of Crumpet Fetch it is for, where not every one (`published`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetch: Option<String>,
}

/// Every word a test's file may hold: what is not one of them is a slip of the pen.
const KEYS: [&str; 14] = [
    "format",
    "id",
    "app",
    "name",
    "version",
    "device",
    "system",
    "machine",
    "by",
    "date",
    "result",
    "notes",
    "withdrawn",
    "fetch",
];

/// How like the person's device the one of a test was. In order: the nearest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reach {
    /// The same system, processor and kind of device, and on Linux the same family.
    Like,
    /// The same but for the family of Linux, the edition of Windows, or the mode a
    /// handheld is in.
    Near,
    Elsewhere,
}

/// What a tile says of an app's test, and what a search makes of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mark {
    /// It worked on a device like this one: what to call that ("Fedora Linux").
    Tested(String),
    /// It worked on another kind of Linux: "Linux".
    TestedNear(String),
    /// The version offered here did not work on a device like this one.
    Failed,
}

impl Mark {
    pub fn label(&self) -> String {
        match self {
            Mark::Tested(on) | Mark::TestedNear(on) => format!("Tested on {on}"),
            Mark::Failed => "Did not work in our test".to_string(),
        }
    }
}

/// A test as an app's page tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    pub test: Test,
    pub reach: Reach,
    /// It is a pass too old to count, or a failure of a version since replaced.
    pub past: bool,
}

impl Told {
    /// What the page says of it, a sentence at a time (each is put into the person's
    /// language by itself). The day and the tester's note are the page's to add.
    pub fn sentences(&self) -> Vec<String> {
        let (version, system) = (&self.test.version, &self.test.system);
        let mut said = vec![match (self.test.by, self.test.machine) {
            (Tester::Ai, Machine::Virtual) => {
                format!("An AI tester tried version {version} on a virtual machine with {system}.")
            }
            (Tester::Ai, Machine::Real) => format!("An AI tester tried version {version} on a device with {system}."),
            (Tester::Person, Machine::Virtual) => {
                format!("A person tried version {version} on a virtual machine with {system}.")
            }
            (Tester::Person, Machine::Real) => format!("A person tried version {version} on a device with {system}."),
        }];
        said.push(
            match self.test.result {
                Outcome::Works => "It worked.",
                Outcome::WorksWithNotes => "It worked, with something to know.",
                Outcome::Fails => "It did not work.",
            }
            .to_string(),
        );
        if self.past {
            said.push(
                match self.test.result {
                    Outcome::Fails => "Another version is offered now, which may work.",
                    _ => "That is over six months ago.",
                }
                .to_string(),
            );
        }
        said.push(
            match self.reach {
                Reach::Like => "Your own device was not part of the test.",
                Reach::Near => "Your system is a little different.",
                Reach::Elsewhere => "That is another kind of device or system than yours.",
            }
            .to_string(),
        );
        said
    }
}

/// What an app's page says of its tests: see [`Known::page`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub mark: Option<Mark>,
    /// The one short line: who did the test the mark goes by, or what there is without one.
    pub line: String,
    /// All of them, the nearest to this device first; never empty.
    pub told: Vec<Told>,
}

impl Test {
    /// The name of the file for a test: the day, the app and the device. A second one of
    /// that day has `-2` after it, and so on.
    pub fn id_for(date: &str, app: &str, device: &str) -> String {
        let mut slug = String::new();
        for letter in app.chars() {
            match letter.is_ascii_alphanumeric() {
                true => slug.push(letter.to_ascii_lowercase()),
                false if !slug.ends_with('-') => slug.push('-'),
                false => {}
            }
        }
        format!("{date}-{}-{device}", slug.trim_matches('-'))
    }

    /// What is wrong with it, in words for whoever wrote it.
    pub fn problem(&self) -> Option<String> {
        let plain = |text: &str, longest: usize| {
            !text.trim().is_empty() && text.chars().count() <= longest && !text.chars().any(unseen)
        };
        if self.format == 0 || self.format > FORMAT {
            let why = format!("its format is {}, and this copy reads up to {FORMAT}", self.format); // (not shown)
            return Some(why);
        }
        if AppId::parse(&self.app).is_none_or(|id| id.to_string() != self.app) {
            let why = format!("\"{}\" is no app's id, such as flathub:org.mozilla.firefox", self.app); // (not shown)
            return Some(why);
        }
        if !PRESETS.contains(&self.device.as_str()) {
            let why = format!("\"{}\" is not a device --list-platforms names", self.device); // (not shown)
            return Some(why);
        }
        if !real_date(&self.date) {
            let why = format!("\"{}\" is not a day, as 2026-12-25", self.date); // (not shown)
            return Some(why);
        }
        if !self.named_right() {
            let id = Test::id_for(&self.date, &self.app, &self.device);
            let why = format!("its id should be {id}"); // (not shown)
            return Some(why);
        }
        if !plain(&self.name, 100) || !plain(&self.version, 60) || !plain(&self.system, 60) {
            let why = "its name, version and system are to be a few plain words".into(); // (not shown)
            return Some(why);
        }
        if !self.notes.is_empty() && !plain(&self.notes, LONGEST_NOTE) {
            let why = format!("its notes are to be one line of at most {LONGEST_NOTE} letters"); // (not shown)
            return Some(why);
        }
        if self.notes.is_empty() && self.result != Outcome::Works {
            let why = "it did not simply work: its notes are to say what happened".into(); // (not shown)
            return Some(why);
        }
        if self.withdrawn.as_ref().is_some_and(|why| !plain(why, LONGEST_NOTE)) {
            let why = "it is withdrawn without a reason".into(); // (not shown)
            return Some(why);
        }
        if self.fetch.as_deref().is_some_and(|range| crate::published::Range::parse(range).is_none()) {
            let why = "its \"fetch\" must be a range of versions such as \">=0.11.0\"".into(); // (not shown)
            return Some(why);
        }
        None
    }

    fn named_right(&self) -> bool {
        let first = Test::id_for(&self.date, &self.app, &self.device);
        let Some(rest) = self.id.strip_prefix(&first) else { return false };
        rest.is_empty() || (2..100).any(|n| rest == format!("-{n}"))
    }

    /// Whether it was done on a device like this one.
    pub fn reach(&self, platform: &Platform) -> Reach {
        Platform::preset(&self.device).map_or(Reach::Elsewhere, |device| reach(&device, platform))
    }

    /// Is it of a package made by the system's own people, whose version has more in it than
    /// the app says of itself?
    fn packaged(&self) -> bool {
        use SourceKind::{Apk, Apt, Aur, Dnf, Pacman, Zypper};
        AppId::parse(&self.app).is_some_and(|id| matches!(id.source, Apk | Apt | Aur | Dnf | Pacman | Zypper))
    }

    /// Is it of the very version offered? `None` where nobody can say: the source does not
    /// tell its version, or calls every build the same ("nightly", "latest").
    fn of_version(&self, offered: Option<&str>) -> Option<bool> {
        let offered = offered.filter(|offered| offered.contains(|c: char| c.is_ascii_digit()))?;
        let same = |offered: &str| {
            offered == self.version || crate::version::compare(offered, &self.version) == Some(Ordering::Equal)
        };
        Some(same(offered) || self.packaged() && same(upstream(offered)))
    }

    /// Does it still say something of what is offered now?
    fn holds(&self, offered: Option<&str>, now: u64) -> bool {
        match self.result {
            Outcome::Fails => self.of_version(offered) == Some(true),
            // (A day still to come is a clock that is behind.)
            _ => days_since(&self.date, now).unwrap_or(0) <= COUNTS_FOR,
        }
    }
}

/// The app's own version in a package's: "1.4.0" of "2:1.4.0+dfsg1-3.fc43". What makes it
/// another build stays in: a snapshot ("+git20260101"), or a release that says it comes
/// before the real one ("-0.1.rc1").
fn upstream(version: &str) -> &str {
    let mut rest = match version.split_once(':') {
        Some((epoch, rest)) if epoch.chars().all(|c| c.is_ascii_digit()) => rest,
        _ => version,
    };
    if let Some((own, release)) = rest.rsplit_once('-') {
        if ["rc", "beta", "alpha", "pre"].iter().any(|early| release.contains(early)) {
            return rest;
        }
        rest = own;
    }
    match rest.split_once('+') {
        Some((own, more)) if !["git", "svn", "hg", "bzr"].iter().any(|from| more.contains(from)) => own,
        _ => rest,
    }
}

/// A letter that shows nothing and can change how what follows is read: a line's end, or
/// a mark that turns the direction of writing.
fn unseen(letter: char) -> bool {
    let marks = [
        '\u{61c}'..='\u{61c}',
        '\u{200b}'..='\u{200f}',
        '\u{2028}'..='\u{202e}',
        '\u{2060}'..='\u{206f}',
        '\u{feff}'..='\u{feff}',
    ];
    letter.is_control() || marks.iter().any(|some| some.contains(&letter))
}

/// `YYYY-MM-DD`, and a day there is.
fn real_date(date: &str) -> bool {
    let days = days_since(date, u64::from(u32::MAX) * 4);
    let back = days.map(|days| (i64::from(u32::MAX) * 4 / 86_400 - days) * 86_400);
    back.is_some_and(|secs| crate::model::date_from_unix(secs) == date)
}

/// How like this device another is.
fn reach(tested: &Platform, here: &Platform) -> Reach {
    // A handheld is the same one in its gaming mode and on its desktop.
    let both_ways = tested.handheld && here.handheld;
    let same = tested.os == here.os
        && tested.arch == here.arch
        && (tested.form_factor == here.form_factor || both_ways)
        && tested.handheld == here.handheld;
    if !same {
        return Reach::Elsewhere;
    }
    match (&tested.linux, &here.linux) {
        // What is built for one C library does not start with the other, and Ubuntu
        // Touch has apps of its own.
        (Some(a), Some(b)) if a.libc != b.libc || a.ubuntu_touch != b.ubuntu_touch => Reach::Elsewhere,
        (Some(a), Some(b)) if a.family != b.family => Reach::Near,
        _ if tested.windows_store != here.windows_store => Reach::Near,
        _ if tested.form_factor != here.form_factor => Reach::Near,
        _ => Reach::Like,
    }
}

/// Which of [`PRESETS`] this device is like, to write a test done on it.
pub fn device_of(platform: &Platform) -> Option<&'static str> {
    PRESETS
        .iter()
        .copied()
        .find(|name| Platform::preset(name).is_some_and(|device| reach(&device, platform) == Reach::Like))
}

/// The system's name without its number: "Fedora Linux 43" is "Fedora Linux" to someone
/// who has 44. (Windows' number is part of its name.)
fn system_name(test: &Test, os: Os) -> String {
    if os == Os::Windows {
        return test.system.clone();
    }
    let words: Vec<&str> =
        test.system.split_whitespace().take_while(|word| !word.starts_with(|c: char| c.is_ascii_digit())).collect();
    if words.is_empty() {
        test.system.clone()
    } else {
        words.join(" ")
    }
}

/// The tests in use.
#[derive(Debug, Default, PartialEq)]
pub struct Known {
    tests: Vec<Test>,
}

impl Known {
    /// The published list, each test this copy cannot use left out alone. `None` for
    /// what is not such a list.
    pub fn parse(text: &str) -> Option<Known> {
        if text.len() > LONGEST_LIST {
            return None;
        }
        let entries = crate::published::entries(text, "tests")?; // (not shown)
        let tests = crate::published::choose(entries, crate::published::VERSION, |entry| read_value(entry).ok()).chosen;
        Some(Known { tests })
    }

    /// The tests of one app that stand: the nearest device first, then what holds of the
    /// very version offered, then the newest, and of one day a failure first.
    fn of(&self, id: &AppId, offered: Option<&str>, platform: &Platform, now: u64) -> Vec<(Reach, &Test)> {
        let id = id.to_string();
        let mut found: Vec<(Reach, &Test)> = self
            .tests
            .iter()
            .filter(|test| test.withdrawn.is_none() && test.app.eq_ignore_ascii_case(&id))
            .map(|test| (test.reach(platform), test))
            .collect();
        found.sort_by_cached_key(|(reach, test)| {
            let of_this = test.of_version(offered) == Some(true) && test.holds(offered, now);
            (*reach, !of_this, Reverse(test.date.clone()), test.result != Outcome::Fails)
        });
        found
    }

    /// What a tile says of the app, by the test of the version offered on a device like
    /// this one, or else by the newest there; where there is none, or only a pass too old
    /// to count, by those on another kind of the same system. (A failure here, also of
    /// another version, promises nothing by what worked elsewhere.)
    pub fn mark(&self, id: &AppId, offered: Option<&str>, platform: &Platform, now: u64) -> Option<Mark> {
        self.marked(id, offered, platform, now).map(|(mark, _)| mark)
    }

    /// The mark, and the test it goes by.
    fn marked(&self, id: &AppId, offered: Option<&str>, platform: &Platform, now: u64) -> Option<(Mark, &Test)> {
        let mut found = self.of(id, offered, platform, now);
        // (Only the first of each kind: a failure that a later pass answered is over.)
        found.dedup_by_key(|(reach, _)| *reach);
        let (reach, test) =
            found.into_iter().find(|(_, test)| test.result == Outcome::Fails || test.holds(offered, now))?;
        if reach == Reach::Elsewhere || !test.holds(offered, now) {
            return None;
        }
        let mark = match (test.result, reach) {
            (Outcome::Fails, Reach::Like) => Mark::Failed,
            (Outcome::Fails, _) => return None,
            (_, Reach::Like) => Mark::Tested(system_name(test, platform.os)),
            (_, _) => Mark::TestedNear(platform.os.label().to_string()),
        };
        Some((mark, test))
    }

    /// Everything an app's page tells: for each kind of device the test that says most
    /// (as for [`Known::mark`]), the nearest to this one first.
    pub fn told(&self, id: &AppId, offered: Option<&str>, platform: &Platform, now: u64) -> Vec<Told> {
        let mut seen: Vec<&str> = Vec::new();
        let mut told = Vec::new();
        for (reach, test) in self.of(id, offered, platform, now) {
            if seen.contains(&test.device.as_str()) {
                continue;
            }
            seen.push(&test.device);
            // (A failure is only called past where another version is known to be offered.)
            let unknown = test.result == Outcome::Fails && test.of_version(offered).is_none();
            told.push(Told { test: test.clone(), reach, past: !unknown && !test.holds(offered, now) });
        }
        told
    }

    /// All there is to say of an app on its page; `None` for one nobody tried.
    pub fn page(&self, id: &AppId, offered: Option<&str>, platform: &Platform, now: u64) -> Option<Page> {
        let told = self.told(id, offered, platform, now);
        let first = told.first()?;
        let marked = self.marked(id, offered, platform, now);
        // Else the nearest that still says something, also when that is a failure; of other
        // kinds of device, rather one it worked on.
        let holds = |told: &&Told| !told.past;
        let near = told.iter().find(|told| told.reach != Reach::Elsewhere && !told.past);
        let worked = || told.iter().filter(holds).find(|told| told.test.result != Outcome::Fails);
        let line = match (&marked, near.or_else(worked).or_else(|| told.iter().find(holds))) {
            (Some((_, test)), _) => match (test.by, test.result) {
                (Tester::Person, Outcome::WorksWithNotes) => "Tried by a person, who left a note".to_string(),
                (Tester::Person, _) => "Tried by a person".to_string(),
                (Tester::Ai, Outcome::WorksWithNotes) => "Tried by an AI tester, who left a note".to_string(),
                (Tester::Ai, _) => "Tried by an AI tester".to_string(),
            },
            // Of another version, or nobody knows whether it is: no mark, and no silence.
            (None, _) if first.reach == Reach::Like && first.test.result == Outcome::Fails => {
                format!("Version {} did not work on a device like yours", first.test.version)
            }
            (None, Some(on)) if on.test.result == Outcome::Fails => format!("It did not work on {}", on.test.system),
            (None, Some(on)) => format!("It worked on {}", on.test.system),
            (None, None) => "Not on a device like yours lately".to_string(),
        };
        Some(Page { mark: marked.map(|(mark, _)| mark), line, told })
    }
}

fn now_in_use() -> &'static RwLock<Option<Arc<Known>>> {
    static NOW: RwLock<Option<Arc<Known>>> = RwLock::new(None);
    &NOW
}

/// Fetch the list again where the copy kept in `dir` is more than a day old, and use it.
/// Whether that changed what is known, and a client has something to show anew: it may
/// ask as often as it likes. A client whose person switched the tests off does not call
/// this, and nothing is fetched.
pub fn load(http: &dyn Http, dir: &Path) -> bool {
    let Some(read) = read_list(http, dir) else { return false };
    if read == *known() {
        return false;
    }
    *now_in_use().write().unwrap() = Some(Arc::new(read));
    true
}

fn read_list(http: &dyn Http, dir: &Path) -> Option<Known> {
    let path = dir.join("tested.json"); // (not shown)
    let fresh = std::fs::metadata(&path)
        .and_then(|about| about.modified())
        .ok()
        .and_then(|then| SystemTime::now().duration_since(then).ok())
        .is_some_and(|age| age < MAX_AGE);
    let kept = || std::fs::read_to_string(&path).ok().and_then(|text| Known::parse(&text));
    if fresh {
        if let Some(known) = kept() {
            return Some(known);
        }
    }
    let fetched = http.get(LIST).ok().and_then(|text| Some((Known::parse(&text)?, text)));
    match fetched {
        Some((known, text)) => {
            let _ = crate::published::keep(&path, &text);
            Some(known)
        }
        None => kept(),
    }
}

fn read_value(entry: Value) -> Result<Test, String> {
    let test: Test = serde_json::from_value(entry).map_err(|e| e.to_string())?;
    match test.problem() {
        Some(why) => Err(why),
        None => Ok(test),
    }
}

/// Read one test's file, whose name is its id. For whoever writes one: a day still to
/// come is refused too, which a reader with a slow clock must not do.
pub fn read_file(path: &Path, now: u64) -> Result<Test, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let value: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    // (Whoever reads the published list passes such a word by: a newer copy may know it.)
    if let Some(key) = value.as_object().and_then(|all| all.keys().find(|key| !KEYS.contains(&key.as_str()))) {
        return Err(format!("\"{key}\" is not a word a test has")); // (not shown)
    }
    let test = read_value(value)?;
    if path.file_stem().is_none_or(|name| name.to_string_lossy() != test.id) {
        return Err(format!("its file should be called {}.json", test.id)); // (not shown)
    }
    if days_since(&test.date, now).is_none() {
        return Err(format!("{} is still to come", test.date)); // (not shown)
    }
    Ok(test)
}

/// A file that is not in shape, and what is wrong with it.
pub type Unusable = (PathBuf, String);

/// Every test in a folder, by name, and what is wrong with those that cannot be used.
pub fn read_folder(folder: &Path, now: u64) -> std::io::Result<(Vec<Test>, Vec<Unusable>)> {
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "json") {
            paths.push(path);
        }
    }
    paths.sort();
    let (mut good, mut bad) = (Vec::new(), Vec::new());
    for path in paths {
        match read_file(&path, now) {
            Ok(test) => good.push(test),
            Err(why) => bad.push((path, why)),
        }
    }
    Ok((good, bad))
}

/// The one list that is published.
pub fn as_list(tests: &[Test]) -> String {
    let list = serde_json::json!({ "format": crate::published::LIST_FORMAT, "tests": tests });
    serde_json::to_string_pretty(&list).unwrap_or_default() + "\n"
}

/// The tests in use: those fetched last, or those that came with Crumpet Market.
/// (Last in the file: the script that gathers the texts stops at the first `cfg(test)`.)
pub fn known() -> Arc<Known> {
    #[cfg(test)]
    if let Some(known) = tests::FOR_THIS_TEST.with_borrow(Clone::clone) {
        return known;
    }
    if let Some(known) = now_in_use().read().unwrap().clone() {
        return known;
    }
    let bundled = Arc::new(Known::parse(include_str!("../data/tested.json")).unwrap_or_default());
    now_in_use().write().unwrap().get_or_insert(bundled).clone()
}

#[cfg(test)]
pub(crate) mod tests;
