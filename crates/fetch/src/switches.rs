//! What is switched on and off: the sources, the places asked about an app beside its
//! source, and whether apps made for other systems are offered.
//!
//! It is one file (`switches.json`, beside the shared library) that every Crumpet app on
//! the device goes by. A source switched off in one is off in the others, and a place the
//! person does not want asked is asked by none of them.

use crate::error::Result;
use crate::library::Opened;
use crate::meta::Section;
use crate::model::SourceKind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub const WIKIDATA: &str = "wikidata";
pub const WIKIPEDIA: &str = "wikipedia";
pub const OSV: &str = "osv";
pub const SCORECARD: &str = "scorecard";
pub const FDROID: &str = "fdroid";
pub const ENDOFLIFE: &str = "endoflife";
pub const REPOLOGY: &str = "repology";
pub const PROTONDB: &str = "protondb";
/// How an app runs on Apple's chips.
pub const DOESITARM: &str = "doesitarm";
pub const STEAMGRIDDB: &str = "steamgriddb";
pub const ISTHEREANYDEAL: &str = "isthereanydeal";
/// How apps and games run on Apple's own chips.
pub const DOES_IT_ARM: &str = "doesitarm";
/// Where a project takes donations, as it says itself at GitHub.
pub const FUNDING: &str = "funding";
/// Leaks of accounts, by Have I Been Pwned.
pub const BREACHES: &str = "haveibeenpwned";
/// How the terms of an app's service are graded, by ToS;DR.
pub const TERMS: &str = "tosdr";
/// Whether an account can have a second step, by 2FA Directory.
pub const TWO_STEP: &str = "2fa-directory";
/// How an account is deleted, by JustDeleteMe.
pub const LEAVING: &str = "justdeleteme";
/// Flaws that attackers use, by CISA.
pub const ATTACKED: &str = "cisa";
/// Android apps built again from their code, by IzzyOnDroid.
pub const REBUILT: &str = "izzyondroid-rebuilt";
/// The trackers in an Android app, seen in the file its source offers.
pub const TRACKERS: &str = "trackers";
/// The star ratings and reviews shared with the app stores of GNOME and KDE.
pub const RATINGS: &str = "ratings";
/// Which games' anti-cheat stops them on Linux.
pub const ANTICHEAT: &str = "anticheat";
/// How apps did when Crumpet's testers tried them.
pub const OWN_TESTS: &str = "tests";

/// The place a part of an app's facts is asked of.
pub fn place_of(section: Section) -> &'static str {
    match section {
        Section::Identity => WIKIDATA,
        Section::About => WIKIPEDIA,
        Section::Security => OSV,
        Section::Scorecard => SCORECARD,
        Section::AntiFeatures => FDROID,
        Section::Support => ENDOFLIFE,
        Section::Newest => REPOLOGY,
        Section::Proton => PROTONDB,
        Section::AppleChips => DOESITARM,
        Section::Art => STEAMGRIDDB,
        Section::Prices => ISTHEREANYDEAL,
        Section::AppleChips => DOES_IT_ARM,
        Section::Funding => FUNDING,
        // (How often its article was opened.)
        Section::Views => WIKIPEDIA,
        Section::Breaches => BREACHES,
        Section::Terms => TERMS,
        Section::TwoStep => TWO_STEP,
        Section::Leaving => LEAVING,
        Section::Attacked => ATTACKED,
        Section::Rebuilt => REBUILT,
        Section::Trackers => TRACKERS,
    }
}

/// What is switched on and off on this device. A name an app does not know (a newer
/// app's) stays as it is.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Switches {
    /// The sources that are off, by their short names (see [`SourceKind::prefix`]).
    pub sources_off: BTreeSet<String>,
    /// The places that are not asked, by the names above.
    pub not_asked: BTreeSet<String>,
    /// Offer Windows apps on Linux, set up to run through Proton.
    pub windows_apps: bool,
    /// Offer Android apps on Linux, set up to run through Teacake. Off until the person
    /// asks for them: they are made for touch, and need about 2 GB of room.
    pub android_apps: bool,
    /// What a newer app has switches for and this one does not: written back as the file
    /// has it, and otherwise left out of account.
    #[serde(flatten)]
    others: serde_json::Map<String, serde_json::Value>,
}

impl Default for Switches {
    fn default() -> Switches {
        Switches {
            sources_off: BTreeSet::new(),
            not_asked: BTreeSet::new(),
            windows_apps: true,
            android_apps: false,
            others: Default::default(),
        }
    }
}

/// By the switches this app knows.
impl PartialEq for Switches {
    fn eq(&self, other: &Switches) -> bool {
        let known = |all: &Switches| (all.windows_apps, all.android_apps);
        known(self) == known(other) && self.sources_off == other.sources_off && self.not_asked == other.not_asked
    }
}

impl Eq for Switches {}

impl Switches {
    pub fn source_on(&self, kind: SourceKind) -> bool {
        !self.sources_off.contains(kind.prefix())
    }

    pub fn set_source(&mut self, kind: SourceKind, on: bool) {
        set(&mut self.sources_off, kind.prefix(), on);
    }

    /// Is this place asked?
    pub fn asks(&self, place: &str) -> bool {
        !self.not_asked.contains(place)
    }

    pub fn set_asks(&mut self, place: &str, on: bool) {
        set(&mut self.not_asked, place, on);
    }

    /// The parts of an app's facts that are not asked for (`Ask::leave_out`).
    pub fn left_out(&self) -> Vec<Section> {
        Section::ALL.into_iter().filter(|section| !self.asks(place_of(*section))).collect()
    }

    /// Where it is kept, for a library kept at `library`.
    pub fn file(library: &Path) -> PathBuf {
        // (A demonstration's is its own, as its library is: `demo-library.json`.)
        let name = library.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        library.with_file_name(name.strip_suffix("library.json").unwrap_or_default().to_string() + "switches.json")
    }

    /// What is chosen on this device, and what became of the file. Where no app has
    /// written it down yet, or it cannot be read, it is what Crumpet Market's own settings
    /// say, which is where all of this was kept up to 0.12: another app opened before the
    /// newer Market must not ask places the person switched off there.
    pub fn open(library: &Path) -> (Switches, Opened) {
        let of_market = || Switches::of_market(library).unwrap_or_default();
        match crate::library::read::<Switches>(&Switches::file(library)) {
            Ok(Some(switches)) => (switches, Opened::Read),
            Ok(None) => (of_market(), Opened::Fresh),
            Err(told) => (of_market(), told),
        }
    }

    /// What counts just now, for a program that has no window to tell of a damaged file in:
    /// nothing is set aside or written.
    pub fn look(library: &Path) -> Switches {
        Switches::read(&Switches::file(library)).or_else(|| Switches::of_market(library)).unwrap_or_default()
    }

    /// The sources that are off, for `Catalog::disabled`.
    pub fn disabled(&self) -> Vec<SourceKind> {
        SourceKind::ALL.into_iter().filter(|kind| !self.source_on(*kind)).collect()
    }

    /// The file itself: `None` where there is none, or it cannot be read.
    pub fn read(file: &Path) -> Option<Switches> {
        serde_json::from_slice(&std::fs::read(file).ok()?).ok()
    }

    fn of_market(library: &Path) -> Option<Switches> {
        #[derive(Deserialize)]
        struct Market {
            settings: OfMarket,
        }
        // (A demonstration goes by nothing real.)
        library.file_name().filter(|name| *name == "library.json")?;
        let settings = library.with_file_name("market").join("settings.json");
        Some(serde_json::from_slice::<Market>(&std::fs::read(settings).ok()?).ok()?.settings.switches())
    }

    /// Write it down, keeping what another app changed since `was`, which is the file as
    /// this app last read or wrote it. Each switch counts by itself, and the one worked
    /// last counts. Afterwards this and `was` are both what the file holds. Says whether
    /// anything of another app's was taken in.
    pub fn save_beside(&mut self, file: &Path, was: &mut Switches) -> Result<bool> {
        // Nothing to say, or nothing new: no file is made or written anew for it.
        if *self == *was && (file.exists() || *self == Switches::default()) {
            return Ok(false);
        }
        let _turn = crate::turn::Turn::wait(file);
        let took_in = self.take_in(file, was);
        if let Some(theirs) = Switches::read(file) {
            self.others = theirs.others;
        }
        crate::library::write_private(file, serde_json::to_string_pretty(self)?.as_bytes())?;
        *was = self.clone();
        Ok(took_in)
    }

    /// Without saving: what another app changed since `was`, taken in. A file that is
    /// gone or cannot be read changes nothing: it is no word that all is as at first.
    pub fn take_in(&mut self, file: &Path, was: &mut Switches) -> bool {
        let Some(theirs) = Switches::read(file).filter(|theirs| theirs != was) else { return false };
        self.sources_off = joined(&self.sources_off, &was.sources_off, &theirs.sources_off);
        self.not_asked = joined(&self.not_asked, &was.not_asked, &theirs.not_asked);
        if self.windows_apps == was.windows_apps {
            self.windows_apps = theirs.windows_apps;
        }
        if self.android_apps == was.android_apps {
            self.android_apps = theirs.android_apps;
        }
        *was = theirs;
        true
    }
}

fn set(off: &mut BTreeSet<String>, name: &str, on: bool) {
    if on {
        off.remove(name);
    } else {
        off.insert(name.to_string());
    }
}

/// Theirs, with what was switched here since on top.
fn joined(ours: &BTreeSet<String>, was: &BTreeSet<String>, theirs: &BTreeSet<String>) -> BTreeSet<String> {
    let (off, on) = (ours - was, was - ours);
    &(theirs | &off) - &on
}

/// These switches as Crumpet Market keeps them among its own settings, under the names
/// they have had there. It goes on writing them, so that an older Crumpet Market gone back
/// to finds them.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OfMarket {
    pub disabled_sources: Vec<String>,
    /// None of the places asked app by app: how it was before each had a switch.
    pub no_look_ups: bool,
    pub not_asked: Vec<String>,
    pub hide_ratings: bool,
    pub hide_own_tests: bool,
    pub hide_windows_apps: bool,
    pub show_android_apps: bool,
}

impl OfMarket {
    pub fn switches(&self) -> Switches {
        let by_app = || Section::ALL.into_iter().map(place_of);
        let mut not_asked: BTreeSet<String> = self.not_asked.iter().cloned().collect();
        // (With one of them named, each has had its own switch since.)
        if self.no_look_ups && !by_app().any(|place| not_asked.contains(place)) {
            not_asked.extend(by_app().map(str::to_string));
        }
        set(&mut not_asked, RATINGS, !self.hide_ratings);
        set(&mut not_asked, OWN_TESTS, !self.hide_own_tests);
        Switches {
            sources_off: self.disabled_sources.iter().cloned().collect(),
            not_asked,
            windows_apps: !self.hide_windows_apps,
            android_apps: self.show_android_apps,
            ..Switches::default()
        }
    }
}

impl From<&Switches> for OfMarket {
    fn from(switches: &Switches) -> OfMarket {
        let own = |place: &&String| *place != RATINGS && *place != OWN_TESTS;
        OfMarket {
            disabled_sources: switches.sources_off.iter().cloned().collect(),
            // (An older Crumpet Market knows only this one: it then asks none of them
            // rather than one that is off.)
            no_look_ups: !switches.left_out().is_empty(),
            not_asked: switches.not_asked.iter().filter(own).cloned().collect(),
            hide_ratings: !switches.asks(RATINGS),
            hide_own_tests: !switches.asks(OWN_TESTS),
            hide_windows_apps: !switches.windows_apps,
            show_android_apps: switches.android_apps,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(tag: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("crumpet-switches-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("market")).unwrap();
        folder.join("library.json")
    }

    fn names(of: &[&str]) -> BTreeSet<String> {
        of.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn what_is_switched_in_one_app_holds_in_the_others() {
        let library = library("others");
        let file = Switches::file(&library);
        assert_eq!(file.file_name().unwrap(), "switches.json");
        assert_eq!(Switches::file(Path::new("/x/demo-library.json")), Path::new("/x/demo-switches.json"));
        let mut market = Switches::default();
        let mut was = market.clone();
        assert!(!market.save_beside(&file, &mut was).unwrap() && !file.exists(), "nothing chosen, nothing written");
        market.set_source(SourceKind::Flathub, false);
        market.set_asks(PROTONDB, false);
        market.save_beside(&file, &mut was).unwrap();

        let (mut games, opened) = Switches::open(&library);
        assert_eq!((opened, &games), (Opened::Read, &market));
        assert!(!games.source_on(SourceKind::Flathub) && games.source_on(SourceKind::Steam));
        assert_eq!(games.left_out(), [Section::Proton]);

        // Each works a switch while the other has not looked: both hold.
        let mut games_was = games.clone();
        games.set_source(SourceKind::Flathub, true);
        games.android_apps = true;
        games.save_beside(&file, &mut games_was).unwrap();
        market.set_source(SourceKind::Snap, false);
        market.windows_apps = false;
        assert!(market.save_beside(&file, &mut was).unwrap(), "the other's was taken in");
        assert_eq!(market.sources_off, names(&["snap"]));
        assert_eq!(market.not_asked, names(&["protondb"]));
        assert!(market.android_apps && !market.windows_apps);
        assert!(games.take_in(&file, &mut games_was) && games == market);
        // A file that is gone says nothing.
        std::fs::remove_file(&file).unwrap();
        assert!(!games.take_in(&file, &mut games_was) && games == market);
    }

    #[test]
    fn a_newer_apps_own_switches_stay_as_they_are() {
        let library = library("newer");
        let file = Switches::file(&library);
        std::fs::write(&file, r#"{"windows_apps":false,"mac_apps":false}"#).unwrap();
        let (mut ours, _) = Switches::open(&library);
        let mut was = ours.clone();
        assert_eq!(ours, Switches { windows_apps: false, ..Switches::default() });
        // Changed by the newer one since: what the file holds counts.
        std::fs::write(&file, r#"{"windows_apps":false,"mac_apps":true}"#).unwrap();
        ours.android_apps = true;
        ours.save_beside(&file, &mut was).unwrap();
        let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!((&kept["mac_apps"], &kept["android_apps"]), (&true.into(), &true.into()));
    }

    #[test]
    fn crumpet_markets_settings_count_until_the_file_is_there() {
        let library = library("market");
        let settings = library.with_file_name("market").join("settings.json");
        let keep = |text: &str| std::fs::write(&settings, text).unwrap();
        keep(
            r#"{"settings":{"disabled_sources":["snap"],"no_look_ups":true,"hide_ratings":true,
                "hide_windows_apps":true,"show_android_apps":true}}"#,
        );
        let (switches, opened) = Switches::open(&library);
        assert_eq!(opened, Opened::Fresh);
        assert_eq!(switches.left_out().len(), Section::ALL.len(), "the one switch there was before");
        assert!(!switches.asks(RATINGS) && switches.asks(OWN_TESTS) && switches.asks(ANTICHEAT));
        assert!(!switches.source_on(SourceKind::Snap) && !switches.windows_apps && switches.android_apps);
        // With switches of their own, those that are off by themselves.
        keep(r#"{"settings":{"no_look_ups":true,"not_asked":["wikipedia"]}}"#);
        assert_eq!(Switches::open(&library).0.left_out(), [Section::About, Section::Views]);
        // A damaged file does not switch everything on.
        std::fs::write(Switches::file(&library), "{").unwrap();
        let (switches, opened) = Switches::open(&library);
        assert!(matches!(opened, Opened::SetAside(_)), "{opened:?}");
        assert_eq!(switches.left_out(), [Section::About, Section::Views]);
        // Only looked at, it stays where it is.
        std::fs::write(Switches::file(&library), "{").unwrap();
        assert_eq!(Switches::look(&library).left_out(), [Section::About, Section::Views]);
        assert!(Switches::file(&library).exists());
        std::fs::write(Switches::file(&library), r#"{"sources_off":["snap","a newer one"]}"#).unwrap();
        assert_eq!(Switches::look(&library).disabled(), [SourceKind::Snap]);
        assert!(Switches::look(&library).windows_apps, "what is not said is as at first");
    }

    #[test]
    fn crumpet_market_keeps_them_under_their_old_names_too() {
        let mut switches = Switches { sources_off: names(&["steam"]), android_apps: true, ..Default::default() };
        for place in [WIKIPEDIA, RATINGS, OWN_TESTS, ANTICHEAT, "a newer app's"] {
            switches.set_asks(place, false);
        }
        let old = OfMarket::from(&switches);
        assert!(old.no_look_ups && old.hide_ratings && old.hide_own_tests && !old.hide_windows_apps);
        assert_eq!(old.not_asked, ["a newer app's", "anticheat", "wikipedia"]);
        assert_eq!(old.switches(), switches);
        assert!(!OfMarket::from(&Switches::default()).no_look_ups);
    }
}
