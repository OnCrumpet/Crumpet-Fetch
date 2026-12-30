//! One app, several sources.
//!
//! The same program is often in a distribution's repository, on Flathub and on its
//! own release page. Shown as three results it looks like three apps. This groups
//! what a search found so each app appears once, with its sources to choose between.
//!
//! No source says "this is the same app as that one over there", so it is judged from
//! names, cautiously: two entries are the same app when their names agree and nothing
//! suggests otherwise. A project on a code host is held to a stricter test than an entry
//! of a curated catalog: anyone can make one, and chooses its name, its owner's name,
//! its description and the website it says it has. It is an app's own project only
//! where something else says so: the catalog's entry names it, or the store's own lists
//! do (see `same_project`, `vouched`). Any other is a result of its own.

use crate::model::{AppId, AppSummary, SourceKind};

/// An app as one result: the entry to show, and the same app from other sources.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub lead: AppSummary,
    pub others: Vec<AppSummary>,
    /// Why `lead` is the one shown, kept as the choice is made so that the page
    /// can say it and not guess at it afterwards.
    pub why: Why,
}

/// Why one source of an app is shown ahead of its others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Why {
    /// It stood highest in the search's ranking.
    #[default]
    Ranked,
    /// It stood lower, but installs the app, where the one above it would have
    /// left the person a file to unpack and set up.
    Easier,
    /// It stood lower, but is made for this system, where the one above it is a
    /// Windows build that would run through Proton.
    Native,
    /// The same, where the one above it is an Android app that would run through Teacake.
    NotAndroid,
    /// It stood lower, but does more to keep the person safe (see `safety::merit`):
    /// it reviews what it lists, keeps apps in a sandbox, or is updated with the system.
    Safer,
    /// It stood lower, but nothing is the matter with it, where the one above it is
    /// closed, unmaintained or out of date there.
    Current,
    /// It stood lower, but is a game to have, where the one above it streams the same
    /// game to a browser with a membership.
    ToHave,
    /// The app is here already, installed from it.
    Installed,
    /// The person owns it there.
    Owned,
    /// It costs least there, where that is what the person asked to go by.
    Cheapest,
    /// It is the maker's own: their website, or their project's own releases.
    Makers,
    /// What it suits best by the store's other rules (one that is free before one that is
    /// paid for).
    Best,
}

impl Why {
    /// The reason in a sentence, for the page of the app.
    pub fn sentence(self) -> &'static str {
        match self {
            Why::Ranked => "This source is shown first because it matched your search best: how close its name is, and how many people use it there. That is an order, not a verdict on the others.",
            Why::Easier => "This source is shown first because it installs the app for you. Another came higher in the search, but would have left you a file to unpack and set up yourself.",
            Why::Native => "This source is shown first because it is made for this system. Another came higher in the search, but is made for Windows and would run here through Proton.",
            Why::NotAndroid => "This source is shown first because it is made for this system. Another came higher in the search, but is made for Android and would run here through Teacake.",
            Why::ToHave => "This source is shown first because the game is then on your device. Another came higher in the search, but plays it in a browser and needs a membership.",
            Why::Current => "This source is shown first because nothing is the matter with it. Another came higher in the search, but is out of date or no longer maintained there.",
            Why::Safer => "This source is shown first because it does more to keep you safe: it reviews what it lists, keeps apps in a sandbox, or is updated with your system. Another came higher in the search.",
            Why::Installed => "This source is shown first because you have the app from it.",
            Why::Owned => "This source is shown first because you own the app there.",
            Why::Cheapest => "This source is shown first because the app costs least there.",
            Why::Makers => "This source is shown first because it is the app's own maker. Another came higher in the search.",
            Why::Best => "This source is shown first because it suits this device best. Another came higher in the search.",
        }
    }
}

/// What is said instead where the store's own list of well-known apps names this
/// source as the one for a system like this.
pub const RECOMMENDED: &str = "This source is shown first because it is the one Crumpet Market's own list of well-known apps names for a system like this.";

impl Group {
    /// Every entry, the one shown first.
    pub fn members(&self) -> impl Iterator<Item = &AppSummary> {
        std::iter::once(&self.lead).chain(self.others.iter())
    }

    /// Have another of the entries lead, the one at `other` in `others`, for the reason
    /// `safety::best_here_on` gave for it; and say why anew. The reason the entry before
    /// it led by is about that entry, and is not this one's. `windows`: this device runs
    /// Windows.
    pub fn lead_with(&mut self, other: usize, because: crate::safety::BestBecause, windows: bool) {
        use crate::safety::{merit, BestBecause};
        if other >= self.others.len() {
            return;
        }
        std::mem::swap(&mut self.lead, &mut self.others[other]);
        let (now, before) = (&self.lead, &self.others[other]);
        let kind = now.id.source;
        self.why = match because {
            BestBecause::Installed => Why::Installed,
            BestBecause::Owned => Why::Owned,
            BestBecause::LowestPrice => Why::Cheapest,
            BestBecause::Merit if !windows && windows_build(before) && !windows_build(now) => Why::Native,
            BestBecause::Merit if by_hand(before) && !by_hand(now) => Why::Easier,
            BestBecause::Merit if merit(kind) > merit(before.id.source) => Why::Safer,
            BestBecause::Merit if kind.is_forge() || kind == SourceKind::Recipe => Why::Makers,
            BestBecause::Merit => Why::Best,
        };
    }
}

/// Letters and digits only, lower-cased: "VLC media player" and "vlc" differ, but
/// "Free-Tube" and "freetube" do not.
fn squash(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Last parts of an id that say what kind of thing it is, never what it is called:
/// `com.dropbox.android` and `nextcloud/android` are not two sources of "android".
const KINDS_OF_THING: &[&str] = &[
    // (not shown)
    "android",
    "app",
    "apps",
    "beta",
    "browser",
    "client",
    "desktop",
    "dev",
    "editor",
    "free",
    "game",
    "gui",
    "ios",
    "launcher",
    "linux",
    "lite",
    "macos",
    "mail",
    "main",
    "meet",
    "messenger",
    "mobile",
    "music",
    "nightly",
    "player",
    "pro",
    "server",
    "stable",
    "studio",
    "terminal",
    "web",
    "windows",
];

fn kind_of_thing(word: &str) -> bool {
    KINDS_OF_THING.contains(&word.to_lowercase().as_str())
}

/// Does this source name its apps by Android's package ids?
fn android_store(kind: SourceKind) -> bool {
    matches!(kind, SourceKind::GooglePlay | SourceKind::FDroid | SourceKind::Repo | SourceKind::Obtainium)
}

/// Words that say a program is the one with a window, or for which devices it is.
const WINDOWED: [&str; 5] = ["app", "client", "desktop", "gui", "mobile"]; // (not shown)

/// The names an app goes by: what it is called, and the last part of its id
/// (`org.videolan.VLC`, `VideoLAN.VLC` and `videolan/vlc` all end in "vlc").
fn names(app: &AppSummary) -> Vec<String> {
    // One of several programs of a project goes by its own name, never the project's,
    // which the others have as well. The one with the window is what the catalogs call
    // the app: "Bitwarden Desktop" is their Bitwarden.
    if app.id.program().is_some() {
        let words = app.name.split_whitespace();
        let bare: Vec<&str> = words.filter(|word| !WINDOWED.contains(&word.to_lowercase().as_str())).collect();
        let mut names = vec![squash(&app.name), squash(&bare.concat())];
        names.retain(|n| n.chars().count() >= 3);
        names.dedup();
        return names;
    }
    // A code host's project is named whole: "lazy.nvim" is not "nvim". One named only
    // for the system it is for is called what its owner is: `nextcloud/android`.
    let project = app.id.key.rsplit_once('/').map(|(owner, name)| if kind_of_thing(name) { owner } else { name });
    if let (true, Some(project)) = (app.id.source.is_forge(), project) {
        let called = if kind_of_thing(app.name.trim()) { project } else { &app.name };
        let mut names = vec![squash(called), squash(project)];
        names.retain(|n| n.chars().count() >= 3);
        names.dedup();
        return names;
    }
    // An Android id ends in whatever its maker liked (".android", ".music", ".signal"):
    // there the whole id says which app it is (see `likeness`), and its end nothing.
    // Most of OpenStore's are the other way round, "notes.nextcloud": the end is the
    // maker. (Its older ones are not: "com.ubuntu.calculator".)
    let key = match app.id.key.split_once('.') {
        Some((name, maker)) if app.id.source == SourceKind::OpenStore && (name.len() > 3 || !maker.contains('.')) => {
            name
        }
        _ => &app.id.key,
    };
    let tail = Some(key.rsplit(['/', '.']).next().unwrap_or(key))
        .filter(|tail| !android_store(app.id.source) && !kind_of_thing(tail))
        // (Epic's are code words, "ginger", that another program may be called by.)
        .filter(|_| app.id.source != SourceKind::Epic)
        .unwrap_or("");
    // An AUR package is named for how it is packaged as well: "heroic-games-launcher-bin"
    // is Heroic Games Launcher as its makers built it, "-git" the same from their newest
    // code (which never leads: see `best_packages_first`). So is one of a repository's:
    // CachyOS's "brave-bin" is Brave.
    // [Not looked into: whether a repository names a package "-bin" for anything else.]
    let packaged = |name: &str| -> String {
        let lower = name.trim().to_lowercase();
        match arch_package(app.id.source) {
            true => without_packaging(&lower).0.to_string(),
            false => lower,
        }
    };
    let mut names = vec![squash(&packaged(&app.name)), squash(&packaged(tail))];
    names.retain(|n| n.chars().count() >= 3);
    names.dedup();
    names
}

/// Ends of an Arch package's name that say how the program is packaged, and what each is
/// called beside the app's others: ready to use as its makers built it, or built from
/// their code as it is today.
const PACKAGINGS: &[(&str, &str)] = &[
    ("-bin", "prebuilt"),
    ("-appimage", "AppImage"),
    ("-git", "newest code"),
    ("-svn", "newest code"),
    ("-hg", "newest code"),
];

/// Editions of an app that its makers publish beside it, for a few apps on the list
/// below ([`ONE_APP`]): what each is called beside the app's others. (WowUp's makers have
/// one that can also fetch addons from CurseForge.)
const EDITIONS_OF: &[(&str, &str)] = &[
    ("aur:wowup-cf", "CurseForge"),               // (not shown)
    ("aur:wowup-cf-bin", "CurseForge"),           // (not shown)
    ("aur:wowup-cf-beta-bin", "CurseForge beta"), // (not shown)
    ("aur:wowup-native", "system Electron"),
    ("github:WowUp/WowUp.CF", "CurseForge"),    // (not shown)
    ("winget:WowUp.Wowup.Beta", "beta"),        // (not shown)
    ("winget:WowUp.CF", "CurseForge"),          // (not shown)
    ("winget:WowUp.CFbeta", "CurseForge beta"), // (not shown)
];

/// Does this source name its packages the way Arch does?
fn arch_package(kind: SourceKind) -> bool {
    matches!(kind, SourceKind::Aur | SourceKind::Pacman)
}

/// An Arch package's name without the ends that say how it is packaged, and what those
/// say: "brave-bin" is "brave", prebuilt.
fn without_packaging(name: &str) -> (&str, Vec<&'static str>) {
    let (mut name, mut said) = (name, Vec::new());
    while let Some((rest, what)) =
        PACKAGINGS.iter().find_map(|(end, what)| Some((name.strip_suffix(end).filter(|rest| !rest.is_empty())?, *what)))
    {
        name = rest;
        if !said.contains(&what) {
            said.insert(0, what);
        }
    }
    (name, said)
}

/// Which of an app's packages from one source this is, in a few words for each thing that
/// sets it apart ("CurseForge", "prebuilt"); empty for the plain one. The words are
/// English: a client passes each through its translations.
pub fn which_package(id: &AppId) -> Vec<&'static str> {
    let text = id.to_string();
    let edition = EDITIONS_OF.iter().find(|(known, _)| known.eq_ignore_ascii_case(&text)).map(|(_, name)| *name);
    let packaged = match arch_package(id.source) {
        true => without_packaging(&id.key.to_lowercase()).1,
        false => Vec::new(),
    };
    edition.into_iter().chain(packaged).collect()
}

/// The words that [`which_package`] may say and that are the same in no other language.
pub const PACKAGE_WORDS: [&str; 3] = ["prebuilt", "newest code", "system Electron"];

/// The other names this Arch package's app may be packaged under, for asking a source
/// whether it has them.
pub(crate) fn other_packagings(id: &AppId) -> Vec<String> {
    if !arch_package(id.source) {
        return Vec::new();
    }
    let own = id.key.to_lowercase();
    let stem = without_packaging(&own).0;
    let mut found = vec![stem.to_string()];
    found.extend(PACKAGINGS.iter().map(|(end, _)| format!("{stem}{end}")));
    let text = id.to_string();
    let listed = ONE_APP.iter().filter(|app| app.iter().any(|known| known.eq_ignore_ascii_case(&text)));
    found.extend(listed.flat_map(|app| app.iter()).filter_map(|known| {
        let known = AppId::parse(known)?;
        (known.source == id.source).then_some(known.key)
    }));
    let mut seen = std::collections::HashSet::new();
    found.retain(|name| *name != own && seen.insert(name.clone()));
    found
}

/// Two packages of one app in the AUR, or in a system's repositories: "wowup" and
/// "wowup-bin". The name alone does not say it (the AUR's "parsec" is a library for
/// scheduling and its "parsec-bin" a remote desktop), so one more thing must: the same
/// home page, the same packager, the same description, the same owner at a code host, or
/// a website named like the other's project and words in common.
/// [Read on 2026-12-29 in the AUR's own list: of 20,000 such pairs, three in four name the
/// same home page, and of those looked at that agree on none of these, most were two
/// programs.]
fn arch_siblings(a: &AppSummary, b: &AppSummary) -> Likeness {
    if a.id.source != b.id.source || !arch_package(a.id.source) || something_else(a) != something_else(b) {
        return Likeness::No;
    }
    let (one, other) = (a.id.key.to_lowercase(), b.id.key.to_lowercase());
    if without_packaging(&one).0 != without_packaging(&other).0 {
        return Likeness::No;
    }
    let same = |x: &str, y: &str| x.trim().chars().count() >= 3 && x.trim().eq_ignore_ascii_case(y.trim());
    if same_packager(a, b) || (a.summary.split_whitespace().count() >= 3 && same(&a.summary, &b.summary)) {
        return Likeness::Yes;
    }
    let (Some(one_home), Some(other_home)) = (home(a), home(b)) else { return Likeness::Unsure };
    if one_home == other_home {
        // (At a code host of somebody's own, "gitlab.gnome.org", every project has that
        // home: there the whole address says it, or that of a page under the other's.)
        let shared = home_page(a).zip(home_page(b)).is_none_or(|(x, y)| {
            let under = |x: &str, y: &str| x == y || x.strip_prefix(y).is_some_and(|rest| rest.starts_with('/'));
            under(&x, &y) || under(&y, &x)
        });
        return if one_home.contains('/') || shared { Likeness::Yes } else { Likeness::Unsure };
    }
    let (x, y): (Vec<&str>, Vec<&str>) = (one_home.split('/').collect(), other_home.split('/').collect());
    let (site, project) = match (x.as_slice(), y.as_slice()) {
        ([host, owner, _], [host_b, owner_b, _]) => {
            // (SourceForge has every project under "projects", which is no owner.)
            return (host == host_b && owner == owner_b && !["projects", "p"].contains(owner)).into();
            // (not shown)
        }
        ([site], [_, owner, project]) | ([_, owner, project], [site]) => (*site, [squash(owner), squash(project)]),
        _ => return Likeness::No,
    };
    let labels: Vec<String> = site.split('.').rev().skip(1).map(squash).collect();
    let named_alike = project.iter().any(|name| {
        labels.iter().any(|label| {
            label.chars().count() >= 4 && name.chars().count() >= 4 && (label.contains(name) || name.contains(label))
        })
    });
    let told = |app: &AppSummary| crate::similar::telling_words(&app.summary);
    let own = squash(without_packaging(&one).0);
    let theirs = told(b);
    let in_common = told(a).iter().any(|word| !own.contains(&squash(word)) && theirs.contains(word));
    // (Named alike and nothing more: another of the app's packages may say it.)
    match (named_alike, in_common) {
        (true, true) => Likeness::Yes,
        (true, false) => Likeness::Unsure,
        (false, _) => Likeness::No,
    }
}

/// What the AUR's packages that nobody looks after have for an author.
pub(crate) const NOBODY: &str = "orphaned";

/// Does one person look after both of these packages of the AUR? (The AUR says who does,
/// not the package: nobody can write another's name there.)
fn same_packager(a: &AppSummary, b: &AppSummary) -> bool {
    let of_the_aur = a.id.source == SourceKind::Aur && b.id.source == SourceKind::Aur;
    of_the_aur && a.author != NOBODY && a.author.len() >= 3 && a.author.eq_ignore_ascii_case(&b.author)
}

fn votes(app: &AppSummary) -> u64 {
    app.popularity.unwrap_or(0)
}

/// More votes than a stranger gets for a package that is not what it says.
const MANY: u64 = 20;

/// Packages of an app that may not stand for it. Anyone may give the AUR a package named
/// like a well-known one ("wowup-bin" where there is only "wowup"), with its description
/// and home page: it is offered beside that one, and never in front of it. So a package
/// stands for the app only if it has at least half the votes of the one most people voted
/// for, or the same packager, or is on the list below ([`ONE_APP`]) with it. Before its
/// makers' newest code, which is for those who choose it, a release may stand that a fair
/// number of people voted for ([`MANY`]).
fn unproven(all: &[AppSummary]) -> Vec<AppId> {
    let packages = || all.iter().filter(|app| app.id.source == SourceKind::Aur);
    let Some(most) = packages().map(votes).max() else { return Vec::new() };
    let proven = |app: &AppSummary| {
        let newest = |app: &AppSummary| crate::rank::from_newest_code(app);
        let tops = || packages().filter(|top| votes(top) == most);
        votes(app).saturating_mul(2) >= most
            || tops().any(|top| same_packager(top, app) || listed_as_one(&top.id, &app.id))
            || (votes(app) >= MANY && !newest(app) && tops().all(newest))
    };
    packages().filter(|app| !proven(app)).map(|app| app.id.clone()).collect()
}

/// Put an app's Arch packages in the order they suit most people, in the places they have
/// among its other entries: the ones that may stand for the app first (see [`unproven`]),
/// then the makers' own release before their newest code or a test version, one that is
/// kept up to date before one that is not, the app itself before an edition of it, then
/// the one more people use.
pub(crate) fn best_packages_first(all: &mut [AppSummary]) {
    let unproven = unproven(all);
    for kind in [SourceKind::Aur, SourceKind::Pacman] {
        let places: Vec<usize> = (0..all.len()).filter(|&at| all[at].id.source == kind).collect();
        let mut packages: Vec<AppSummary> = places.iter().map(|&at| all[at].clone()).collect();
        let last = |app: &AppSummary| {
            let which = which_package(&app.id);
            let unfinished = which.iter().any(|what| what.ends_with("beta")); // (not shown)
            let edition = EDITIONS_OF.iter().any(|(known, _)| known.eq_ignore_ascii_case(&app.id.to_string()));
            let newest = crate::rank::from_newest_code(app);
            (unproven.contains(&app.id), newest, unfinished, app.warning.is_some(), edition)
        };
        let used = |app: &AppSummary| (app.momentum.unwrap_or(0.0), votes(app));
        packages.sort_by(|a, b| {
            let ((now_a, votes_a), (now_b, votes_b)) = (used(a), used(b));
            last(a).cmp(&last(b)).then(now_b.total_cmp(&now_a)).then(votes_b.cmp(&votes_a))
        });
        for (&at, package) in places.iter().zip(packages) {
            all[at] = package;
        }
    }
}

/// These other packages of the AUR's that are one app with `package`, as a search puts them
/// together (see [`grouped`]): none that is there may say no and one must say yes, the most
/// voted first, so that which of them a page happened to begin with does not decide.
pub(crate) fn packages_with(package: &AppSummary, mut others: Vec<AppSummary>) -> Vec<AppSummary> {
    others.sort_by_key(|other| std::cmp::Reverse(votes(other)));
    let mut taken: Vec<AppSummary> = Vec::new();
    // (Twice: one that says too little to tell may be known by another that comes after it.)
    for _ in 0..2 {
        for other in std::mem::take(&mut others) {
            let said: Vec<Likeness> = std::iter::once(package).chain(&taken).map(|one| likeness(one, &other)).collect();
            let agreed = said.contains(&Likeness::Yes) && !said.contains(&Likeness::No);
            match agreed || listed_as_one(&package.id, &other.id) {
                true => taken.push(other),
                false => others.push(other),
            }
        }
    }
    taken
}

/// The entries that say this code host's `project` is their app. A package of the AUR,
/// which anyone may write, says it for itself, and for the app's other packages only where
/// it may speak for them: they have one packager, are on the list below together, or it is
/// one that many people chose, twice as many as the other. ("freetube" names FreeTube's
/// website and "freetube-bin" its project. A stranger's "-bin" would bring a project of
/// their own to the app's page.)
pub(crate) fn that_name<'a>(project: &AppSummary, entries: &[&'a AppSummary]) -> Vec<&'a AppSummary> {
    let says_so = |entry: &&AppSummary| entry.id != project.id && same_app(project, entry);
    let mut found: Vec<&AppSummary> = entries.iter().copied().filter(says_so).collect();
    let named: Vec<&AppSummary> = found.iter().copied().filter(|one| one.id.source == SourceKind::Aur).collect();
    for entry in entries.iter().copied().filter(|entry| entry.id.source == SourceKind::Aur) {
        let speaks_for_it = |one: &&AppSummary| {
            same_app(one, entry)
                && (same_packager(one, entry)
                    || listed_as_one(&one.id, &entry.id)
                    || (votes(one) >= MANY && votes(one) >= votes(entry).saturating_mul(2)))
        };
        if !found.iter().any(|known| known.id == entry.id) && named.iter().any(speaks_for_it) {
            found.push(entry);
        }
    }
    found
}

/// A game's name as both game stores would have it, squashed. One store sells "The
/// Witcher 3: Wild Hunt", the other "The Witcher® 3: Wild Hunt - Game of the Year
/// Edition": the same game, which a plain comparison of names keeps apart. What is
/// taken off is only what says which printing of the game it is (an edition, the
/// year in brackets, a trademark sign), and only from the end. What says it is
/// another thing stays: a number ("Hades II" is not "Hades"), a subtitle after a
/// colon (extra content is named "Game: Something").
fn game_stem(name: &str) -> String {
    // The longer wordings first, so that "game of the year edition" is not left
    // as "game of the year" by the plain "edition".
    const EDITIONS: &[&str] = &[
        "game of the year edition", // (not shown)
        "game of the year",         // (not shown)
        "goty edition",             // (not shown)
        "goty",                     // (not shown)
        "definitive edition",       // (not shown)
        "complete edition",         // (not shown)
        "enhanced edition",         // (not shown)
        "ultimate edition",         // (not shown)
        "deluxe edition",           // (not shown)
        "gold edition",             // (not shown)
        "special edition",          // (not shown)
        "anniversary edition",      // (not shown)
        "standard edition",         // (not shown)
        "directors cut",            // (not shown)
        "complete",                 // (not shown)
        "remastered",               // (not shown)
    ];
    let mut text: String = name.chars().filter(|c| !matches!(c, '™' | '®' | '©')).collect::<String>().to_lowercase();
    text = text.replace(['\'', '’'], "");
    loop {
        let trimmed = text.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '–' | '—' | ':' | ','));
        // A year in brackets at the end: "Game (2019)".
        let without_year = trimmed.strip_suffix(')').and_then(|rest| {
            let (before, year) = rest.rsplit_once('(')?;
            (year.len() == 4 && year.chars().all(|c| c.is_ascii_digit())).then_some(before)
        });
        let without_edition = EDITIONS.iter().find_map(|edition| {
            let before = trimmed.strip_suffix(edition)?;
            // A whole word or words, not the tail of one ("Incomplete").
            before.ends_with(|c: char| !c.is_alphanumeric()).then_some(before)
        });
        match without_year.or(without_edition) {
            Some(shorter) if !squash(shorter).is_empty() => text = shorter.to_string(),
            _ => return squash(trimmed),
        }
    }
}

/// Is it opened in a browser, and nothing of it is on the device?
fn in_a_browser(app: &AppSummary) -> bool {
    matches!(app.id.source, SourceKind::Web | SourceKind::XboxCloud)
}

/// Is this one of the stores that sell games (and so name them with editions)?
fn game_store(kind: SourceKind) -> bool {
    matches!(
        kind,
        SourceKind::Steam
            | SourceKind::Gog
            | SourceKind::Epic
            | SourceKind::Amazon
            | SourceKind::Launchers
            | SourceKind::XboxCloud
    )
}

/// What two entries must share to be one game at two stores: the game's name without
/// its printing. `None` for anything that is not a game store's.
pub fn game_key(app: &AppSummary) -> Option<String> {
    game_store(app.id.source).then(|| game_stem(&app.name)).filter(|stem| stem.chars().count() >= 2)
}

/// The same of a name that is known to be a game's.
pub(crate) fn game_key_of(name: &str) -> String {
    game_stem(name)
}

/// A name as names are compared: its letters and digits, whatever stands between them.
pub(crate) fn squashed(name: &str) -> String {
    squash(name)
}

/// One piece of software at one of its sources, as the index below keeps it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Member {
    pub id: String,
    /// What to call this source beside the others (see [`source_label`]).
    pub label: String,
    /// For a code host's project: the ids of the other sources whose entry, or the
    /// store's own lists, say it is this app's (see `vouched`). Kept with it, so that
    /// what is taken back after a restart still stands on that and not on a name.
    /// Empty in what versions before this one kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named_by: Vec<String>,
}

/// Does anyone publish here under any name they like, with nobody to look at it
/// first (or only the keeper of a repository the person added)? What such an entry
/// says of a project holds for that entry alone.
fn open_to_all(kind: SourceKind) -> bool {
    matches!(kind, SourceKind::Aur | SourceKind::Snap | SourceKind::Repo | SourceKind::Own | SourceKind::AppImageHub)
}

/// Does something other than the code host's `project` itself say it is the software
/// of these `entries` (none of them a code host's or a torrent)? One entry of a
/// catalog that is looked after is enough to say it for all of them, which are one
/// app already. What an entry anyone may write says (an AUR package's, a snap's)
/// goes for that entry only: a stranger could otherwise tie a project to a
/// shop's app by publishing a package of that name too.
fn vouched<T>(entries: &[T], says_so: impl Fn(&T) -> bool, kind: impl Fn(&T) -> Option<SourceKind>) -> bool {
    entries.iter().any(|entry| kind(entry).is_some_and(|kind| !open_to_all(kind)) && says_so(entry))
        || entries.iter().all(says_so)
}

/// These members without the code hosts' projects that nothing ties to the others.
fn settled(members: Vec<Member>) -> Vec<Member> {
    let kind = |member: &&Member| AppId::parse(&member.id).map(|id| id.source);
    let ties = |project: &Member, project_id: &AppId| {
        let says_so = |entry: &&Member| {
            project.named_by.iter().any(|id| id.eq_ignore_ascii_case(&entry.id))
                || AppId::parse(&entry.id)
                    .is_some_and(|id| known_same(project_id, &id) || by_flathubs_id(project_id, &id))
        };
        let others =
            || members.iter().filter(|other| other.id != project.id && kind(other) != Some(SourceKind::Torrent));
        let entries: Vec<&Member> = others().filter(|other| kind(other).is_none_or(|kind| !kind.is_forge())).collect();
        match entries.is_empty() {
            true => others().all(|other| says_so(&other)),
            false => vouched(&entries, says_so, kind),
        }
    };
    let stays: Vec<bool> = members
        .iter()
        .map(|member| match AppId::parse(&member.id) {
            Some(id) if id.source.is_forge() => ties(member, &id),
            _ => true,
        })
        .collect();
    members.into_iter().zip(stays).filter_map(|(member, stays)| stays.then_some(member)).collect()
}

/// Which entries have been found to be one piece of software, for as long as the
/// program runs: by any member's id (lower-cased), every member, in the order they
/// were found. A search fills it as it groups its results, a page as it asks the
/// other game stores, a list as it folds its cards. It is kept here, and not with
/// whichever page did the finding, so that what one page learnt is there for every
/// other: a game opened from the home page still has its second store after the
/// search page was drawn again. (That was the fault it was made for: the list was
/// the search page's own, and each new search threw away what an app's page had
/// found.)
static SAME: std::sync::Mutex<Option<std::collections::HashMap<String, std::sync::Arc<Vec<Member>>>>> =
    std::sync::Mutex::new(None);

/// The AUR's packages as they were last listed this run, by their ids (lower-cased): what
/// [`best_packages_first`] goes by, where a search finds only some of an app's.
static LISTED: std::sync::Mutex<Option<std::collections::HashMap<String, AppSummary>>> = std::sync::Mutex::new(None);

/// These entries are one piece of software. Whatever was known of any of them
/// before is joined to it, so that a game found at a second store by a search and
/// at a third by its page has all three. A code host's project joins only what
/// something other than itself ties it to (see `vouched`), also where what was known
/// before would have brought it along.
pub fn remember<'a>(members: impl IntoIterator<Item = &'a AppSummary>) {
    let mut members: Vec<AppSummary> = members.into_iter().cloned().collect();
    best_packages_first(&mut members);
    let members: Vec<&AppSummary> = members.iter().collect();
    let mut joined: Vec<Member> = Vec::new();
    let mut before: Vec<String> = Vec::new();
    let mut add = |member: Member| match joined.iter_mut().find(|known| known.id.eq_ignore_ascii_case(&member.id)) {
        Some(known) => {
            for id in member.named_by {
                if !known.named_by.contains(&id) {
                    known.named_by.push(id);
                }
            }
        }
        None => joined.push(member),
    };
    let mut index = SAME.lock().unwrap();
    let index = index.get_or_insert_with(Default::default);
    for app in &members {
        let id = app.id.to_string();
        let mut said = app.controls;
        said.phone_tested |= crate::phoneapps::tested(app);
        if said != crate::model::Controls::default() {
            let mut noted = DRIVEN.lock().unwrap();
            noted.get_or_insert_with(Default::default).entry(id.to_lowercase()).or_default().join(said);
        }
        // (Two of them are never one app for what a project says of itself.)
        let named_by = match app.id.source.is_forge() {
            true => that_name(app, &members).iter().map(|other| other.id.to_string()).collect(),
            false => Vec::new(),
        };
        add(Member { label: source_label(app), id: id.clone(), named_by });
        for known in index.get(&id.to_lowercase()).map(|known| known.to_vec()).unwrap_or_default() {
            before.push(known.id.to_lowercase());
            add(known);
        }
    }
    // Which of an app's packages comes first was worked out where all of them were seen
    // (see `best_packages_first`): a search that found one of them does not change it.
    let of_the_aur = |id: &str| AppId::parse(id).is_some_and(|id| id.source == SourceKind::Aur);
    let places: Vec<usize> = (0..joined.len()).filter(|&at| of_the_aur(&joined[at].id)).collect();
    // Where each was seen this run, by one search or another, it is worked out anew.
    let mut listed = LISTED.lock().unwrap();
    let listed = listed.get_or_insert_with(Default::default);
    for app in members.iter().filter(|app| app.id.source == SourceKind::Aur) {
        listed.insert(app.id.to_string().to_lowercase(), (*app).clone());
    }
    let mut packages: Vec<Member> = places.iter().map(|&at| joined[at].clone()).collect();
    let seen: Option<Vec<AppSummary>> =
        packages.iter().map(|one| listed.get(&one.id.to_lowercase()).cloned()).collect();
    let order: Vec<String> = match seen {
        Some(mut seen) => {
            best_packages_first(&mut seen);
            seen.iter().map(|app| app.id.to_string().to_lowercase()).collect()
        }
        None => before,
    };
    packages.sort_by_key(|one| order.iter().position(|id| *id == one.id.to_lowercase()).unwrap_or(usize::MAX));
    for (&at, package) in places.iter().zip(packages) {
        joined[at] = package;
    }
    let all = joined.clone();
    let joined = settled(joined);
    // A project that some of the app's packages in the AUR name, and that nothing says is
    // the app of them all, is not on their page; those that name it are still on its own.
    for project in
        all.iter().filter(|one| members.iter().any(|app| app.id.source.is_forge() && app.id.to_string() == one.id))
    {
        if joined.iter().any(|kept| kept.id == project.id) {
            continue;
        }
        let naming = all.iter().filter(|one| of_the_aur(&one.id) && project.named_by.contains(&one.id));
        let own = settled(std::iter::once(project).chain(naming).cloned().collect());
        if own.len() > 1 {
            index.insert(project.id.to_lowercase(), std::sync::Arc::new(own));
        }
    }
    if joined.len() < 2 {
        return;
    }
    let joined = std::sync::Arc::new(joined);
    for member in joined.iter() {
        index.insert(member.id.to_lowercase(), joined.clone());
    }
}

/// How each entry seen this run is driven, by its id (lower-cased): what its own
/// source says of remotes and controllers. Kept so that what one shop says of a
/// piece of software holds for its copy at another (see [`driven`]).
static DRIVEN: std::sync::Mutex<Option<std::collections::HashMap<String, crate::model::Controls>>> =
    std::sync::Mutex::new(None);

/// How this piece of software is driven, by the word of any of its sources known
/// this run. A game is played with a controller or it is not: that is a fact about
/// the game, not about the shop, and GOG says nothing of controllers where Steam
/// does. (Cyberpunk 2077 read "TV workable" on its Steam page and "Desktop app" on
/// its GOG page.) Nothing is asked of anybody: what `app` says of itself is noted,
/// and joined to what was noted of the others it is one with (see [`remember`]).
/// A copy whose other source has not been seen yet says less, and catches up once
/// it has.
pub fn driven(app: &AppSummary) -> crate::model::Controls {
    let own = app.id.to_string().to_lowercase();
    let mut all = app.controls;
    let members = sources_of(&own);
    let mut noted = DRIVEN.lock().unwrap();
    let noted = noted.get_or_insert_with(Default::default);
    if all != crate::model::Controls::default() {
        // What was said once stands: a shorter listing of the same entry (a search
        // result, which carries less than the page) does not take it back.
        noted.entry(own.clone()).or_default().join(all);
    }
    for id in members.iter().map(|member| member.id.to_lowercase()).chain(std::iter::once(own)) {
        if let Some(other) = noted.get(&id) {
            all.join(*other);
        }
    }
    // Somebody tried it on a phone (LinuxPhoneApps.org): known of every copy it lists.
    all.phone_tested |= crate::phoneapps::tested(app);
    all
}

/// What players think of each game asked about this run, by its id (lower-cased).
static RATED: std::sync::Mutex<Option<std::collections::HashMap<String, crate::model::Rating>>> =
    std::sync::Mutex::new(None);

/// Note what a store said of a game's rating, for whoever knows the game from the
/// person's library alone (see [`rating_noted`]).
pub fn note_rating(id: &crate::model::AppId, rating: &crate::model::Rating) {
    let mut noted = RATED.lock().unwrap();
    noted.get_or_insert_with(Default::default).insert(id.to_string().to_lowercase(), *rating);
}

/// What this game's own store said of its rating this run. A game in the library, or
/// installed by the store's own app, comes with a name and nothing else: this is how
/// its tile says what players think of it. Nothing is asked of anybody.
pub fn rating_noted(id: &crate::model::AppId) -> Option<crate::model::Rating> {
    RATED.lock().unwrap().as_ref()?.get(&id.to_string().to_lowercase()).copied()
}

/// Everything found to be one piece of software so far, each once: for a client to
/// keep, so that a page opened after a restart (from the Library, where no search
/// has run) still has every source it was found at. See [`restore`].
pub fn known() -> Vec<Vec<Member>> {
    let index = SAME.lock().unwrap();
    let mut groups: Vec<std::sync::Arc<Vec<Member>>> = Vec::new();
    for group in index.iter().flat_map(|index| index.values()) {
        if !groups.iter().any(|kept| std::sync::Arc::ptr_eq(kept, group)) {
            groups.push(group.clone());
        }
    }
    groups.into_iter().map(|group| group.to_vec()).collect()
}

/// Take back what [`known`] gave, from before a restart. What was found this run
/// stands: a kept group joins nothing that is already known. A code host's project
/// comes back only with what ties it to the rest (see [`Member::named_by`]): one that
/// was kept for its name alone is a result of its own again, until a search finds an
/// entry that names it.
pub fn restore(groups: Vec<Vec<Member>>) {
    let mut index = SAME.lock().unwrap();
    let index = index.get_or_insert_with(Default::default);
    // (A project's own few come after all that is known of an app's packages, and are
    // known by the project alone: see `remember`.)
    let forge = |member: &Member| AppId::parse(&member.id).is_some_and(|id| id.source.is_forge());
    let mut groups: Vec<Vec<Member>> = groups.into_iter().map(settled).filter(|group| group.len() > 1).collect();
    groups.sort_by_key(|group| (std::cmp::Reverse(group.len()), group.iter().any(forge)));
    let mut back = std::collections::HashSet::new();
    for group in groups {
        let known = |member: &Member| index.contains_key(&member.id.to_lowercase());
        if group.iter().any(known) {
            let others = group.iter().skip(1).all(|member| back.contains(&member.id.to_lowercase()));
            if forge(&group[0]) && !known(&group[0]) && others {
                index.insert(group[0].id.to_lowercase(), std::sync::Arc::new(group));
            }
            continue;
        }
        back.extend(group.iter().map(|member| member.id.to_lowercase()));
        let group = std::sync::Arc::new(group);
        for member in group.iter() {
            index.insert(member.id.to_lowercase(), group.clone());
        }
    }
}

/// Every source this piece of software is known at, itself among them; empty where
/// it is known at one only.
pub fn sources_of(id: &str) -> Vec<Member> {
    let index = SAME.lock().unwrap();
    let members = index
        .as_ref()
        .and_then(|index| index.get(&id.to_lowercase()))
        .map(|members| members.to_vec())
        .unwrap_or_default();
    drop(index);
    told_apart(members)
}

/// Several of one source's packages each say which they are: "AUR", "AUR · prebuilt",
/// "AUR · CurseForge · prebuilt". Said as it is read, and not kept with them.
fn told_apart(mut members: Vec<Member>) -> Vec<Member> {
    let ids: Vec<Option<AppId>> = members.iter().map(|member| AppId::parse(&member.id)).collect();
    for (member, id) in members.iter_mut().zip(&ids) {
        let Some(id) = id else { continue };
        if ids.iter().flatten().filter(|other| other.source == id.source).count() > 1 {
            for what in which_package(id) {
                member.label.push_str(" · ");
                member.label.push_str(what);
            }
        }
    }
    members
}

/// What a torrent's title calls the app, squashed: the words before its version,
/// a bracket, or a word about the build (`VLC.Media.Player.3.0.20.x64 [VideoLAN]` is
/// "vlcmediaplayer", "Blender 4.2 Linux" is "blender").
fn torrent_stem(title: &str) -> String {
    squash(&torrent_words(title).join(" "))
}

/// What a store says of an app, for `torrent_match`.
fn listed_of(app: &AppSummary) -> crate::torrent_match::Listed {
    use crate::platform::Os;
    // A store's search line says which systems it is for: "On Steam for Windows,
    // macOS." (see the Steam and GOG sources).
    let systems = app
        .summary
        .split_once(" for ")
        .filter(|(on, _)| on.starts_with("On "))
        .map(|(_, rest)| rest.split('.').next().unwrap_or(""))
        .map(|list| {
            list.split(", ")
                .filter_map(|os| match os.trim() {
                    "Windows" => Some(Os::Windows),
                    "macOS" => Some(Os::MacOs),
                    "Linux" => Some(Os::Linux),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    // (A search hit's maker is sometimes only its store's name: "Steam".)
    let maker = Some(app.author.clone()).filter(|maker| !maker.is_empty() && maker != app.id.source.label());
    crate::torrent_match::Listed {
        names: names(app),
        makers: maker.into_iter().collect(),
        size: app.space.or(app.installed_size),
        year: None,
        systems,
        steam_app: (app.id.source == SourceKind::Steam).then(|| app.id.key.clone()),
    }
}

/// A torrent as `torrent_match` reads it: its name, and its size where known.
fn offered_of(torrent: &AppSummary) -> crate::torrent_match::Offered {
    crate::torrent_match::Offered {
        name: torrent.name.clone(),
        size: torrent.space.filter(|size| *size > 0),
        steam_app: torrent.links.iter().find(|(what, _)| *what == "steam-app").map(|(_, id)| id.clone()),
    }
}

/// The words of a torrent's title before its version, a bracket, or a word about the build.
fn torrent_words(title: &str) -> Vec<String> {
    const BUILD_WORDS: &[&str] = &[
        "setup",
        "installer",
        "install",
        "portable",
        "x64",
        "x86",
        "x86_64",
        "amd64",
        "arm64",
        "64bit",
        "32bit",
        "win",
        "win32",
        "win64",
        "windows",
        "linux",
        "mac",
        "macos",
        "osx",
        "final",
        "patch",
        "multilingual",
        "multi",
        "full",
        "iso",
        "appimage",
        "deb",
        "rpm",
        "flatpak",
        "snap",
    ];
    let lower = title.to_lowercase();
    let before = lower.split(['(', '[', '{']).next().unwrap_or("");
    let mut words = Vec::new();
    for word in
        before.split(|c: char| c.is_whitespace() || matches!(c, '_' | '.' | '-' | '+')).filter(|w| !w.is_empty())
    {
        let version = word.starts_with(|c: char| c.is_ascii_digit())
            || (word.starts_with('v') && word[1..].starts_with(|c: char| c.is_ascii_digit()));
        if version || BUILD_WORDS.contains(&word) {
            break;
        }
        words.push(word.to_string());
    }
    words
}

/// The store's own lists say these two are one app at two sources: both are ids of
/// one well-known app (`essentials`), of one app of a kind (`alike`), or carry the
/// same name among the ways to use one service (`related`). A person's judgement,
/// which no likeness of names is needed for: "heroic-games-launcher-bin" on the
/// AUR and "Heroic" on Flathub.
pub fn known_same(a: &crate::model::AppId, b: &crate::model::AppId) -> bool {
    // (A distribution's package of a well-known app, by the names the list has for
    // it: Debian's `firefox-esr` and winget's "Mozilla Firefox" are one app.)
    if crate::essentials::all().iter().any(|app| app.goes_by(a) && app.goes_by(b)) {
        return true;
    }
    if listed_as_one(a, b) {
        return true;
    }
    // Microsoft numbers a game once, to have and in the cloud.
    let microsofts = |id: &crate::model::AppId| matches!(id.source, SourceKind::MicrosoftStore | SourceKind::XboxCloud);
    if microsofts(a) && microsofts(b) && a.key.eq_ignore_ascii_case(&b.key) {
        return true;
    }
    let (a, b) = (a.to_string(), b.to_string());
    let both = |ids: &mut dyn Iterator<Item = &String>| {
        let mut found = (false, false);
        for id in ids {
            found.0 |= id.eq_ignore_ascii_case(&a);
            found.1 |= id.eq_ignore_ascii_case(&b);
        }
        found.0 && found.1
    };
    crate::alike::groups().iter().flat_map(|group| &group.members).any(|member| both(&mut member.ids.iter()))
        || crate::related::families().iter().any(|family| {
            let label_of = |id: &str| family.members.iter().find(|m| m.id.eq_ignore_ascii_case(id)).map(|m| &m.label);
            matches!((label_of(&a), label_of(&b)), (Some(one), Some(other)) if one == other)
        })
}

/// Are these two on the list below as one app?
fn listed_as_one(a: &crate::model::AppId, b: &crate::model::AppId) -> bool {
    let (a, b) = (a.to_string(), b.to_string());
    let has = |app: &&[&str], id: &str| app.iter().any(|known| known.eq_ignore_ascii_case(id));
    ONE_APP.iter().any(|app| has(app, &a) && has(app, &b))
}

/// Apps whose listings go by names too far apart for a rule that would not also join
/// what is two apps ("Norton VPN" and "Norton Password Manager"), each with its ids.
/// Kept by hand. [Found among 501 well-known apps looked up on 2026-12-24: the same
/// makers in every listing.]
const ONE_APP: &[&[&str]] = &[
    // (not shown)
    &[
        "winget:Bitwarden.Bitwarden",
        "msstore:9PJSDV0VPK04",
        "flathub:com.bitwarden.desktop",
        "github:bitwarden/clients#desktop",
    ],
    &["winget:Surfshark.Surfshark", "msstore:XP9KN848DQPDK9"],
    &["winget:Windscribe.Windscribe", "msstore:XPFCNGM8SGZZXM"],
    &["winget:XBMCFoundation.Kodi", "msstore:9NBLGGH4T892"],
    &["winget:Cloudflare.Warp", "aur:cloudflare-warp-bin"],
    &["winget:Daum.PotPlayer", "msstore:XP8BSBGQW2DKS0"],
    &["winget:7zip.7zip", "github:ip7z/7zip", "pacman:7zip"],
    &["winget:Audacity.Audacity", "msstore:XP8K0J757HHRDW"],
    &["winget:Amazon.Music", "msstore:9NMS233VM4Z9"],
    &["winget:AIMP.AIMP", "msstore:9PCLLLH15SMT"],
    &["winget:WinSCP.WinSCP", "msstore:9P0PQ8B65N8X"],
    &["winget:ExpressVPN.ExpressVPN", "msstore:XP9M14XF781P6R"],
    &["winget:Rufus.Rufus", "msstore:9PC3H3V7Q9CH", "github:pbatard/rufus"],
    &["winget:rocksdanister.LivelyWallpaper", "msstore:9NTM2QC6QWS7", "github:rocksdanister/lively"],
    &["winget:KeePassXCTeam.KeePassXC", "github:keepassxreboot/keepassxc", "msstore:XP8K2L36VP0QMB"],
    &["winget:ONLYOFFICE.DesktopEditors", "github:ONLYOFFICE/DesktopEditors", "msstore:XPDLH3XBZXQV23"],
    &["winget:RaspberryPiFoundation.RaspberryPiImager", "github:raspberrypi/rpi-imager", "pacman:rpi-imager"],
    &["winget:Klocman.BulkCrapUninstaller", "github:BCUninstaller/Bulk-Crap-Uninstaller"],
    &["fdroid:net.mullvad.mullvadvpn", "recipe:mullvad-vpn-android", "play:net.mullvad.mullvadvpn"],
    &["winget:Rakuten.Viber", "msstore:XPFM5P5KDWF0JP"],
    &["winget:DeepL.DeepL", "msstore:XPDNX7G06BLH2G"],
    &["winget:Deezer.Deezer", "msstore:9NBLGGH6J7VV"],
    &["winget:TuneIn.TuneIn", "msstore:9WZDNCRFJ3SF"],
    &["winget:Ditto.Ditto", "msstore:9NBLGGH3ZBJQ", "github:sabrogden/Ditto"],
    &["winget:TeamViewer.TeamViewer", "msstore:XPDM17HK323C4X"],
    &["winget:Musescore.Musescore", "msstore:XP89BN2QWZXG3T"],
    &["winget:FilesCommunity.Files", "msstore:9NGHP3DX8HDX"],
    &["winget:EpicGames.EpicGamesLauncher", "msstore:XP99VR1BPSBQJ2"],
    &["winget:Mega.MEGASync", "msstore:XP9CJJF2V0TDWD"],
    &["winget:Kingsoft.WPSOffice", "msstore:XP8M1ZJCZ99QJW"],
    &["winget:Kingsoft.WPSOffice", "msstore:9NSGM705MQWC"],
    &[
        "msstore:9PNKDR50694P",
        "flathub:io.dbeaver.DBeaverCommunity",
        "winget:DBeaver.DBeaver.Community",
        "pacman:dbeaver",
        "aur:dbeaver-ce-bin",
    ],
    &["flathub:cc.arduino.IDE2", "winget:ArduinoSA.IDE.stable", "msstore:XPDDTBJ80F8PC9", "aur:arduino-ide-bin"],
    &["flathub:org.wireshark.Wireshark", "winget:WiresharkFoundation.Wireshark", "pacman:wireshark-qt"],
    &["flathub:com.protonvpn.www", "winget:Proton.ProtonVPN", "pacman:proton-vpn-gtk-app"],
    &["flathub:org.raspberrypi.rpi-imager", "winget:RaspberryPiFoundation.RaspberryPiImager", "pacman:rpi-imager"],
    &["flathub:network.loki.Session", "winget:Session.Session"],
    &["web:canva.com", "winget:Canva.Canva", "msstore:XP8K17RNMM8MTN"],
    &["web:onenote.cloud.microsoft", "msstore:XPFFZHVGQWWLHB", "play:com.microsoft.office.onenote"],
    &["web:wikipedia.org", "msstore:9WZDNCRFHWM4", "play:org.wikipedia", "fdroid:org.wikipedia"],
    &[
        "flathub:org.torproject.torbrowser-launcher",
        "aur:tor-browser-bin",
        "recipe:tor-browser",
        "winget:TorProject.TorBrowser",
    ],
    &["winget:Microsoft.PowerToys", "github:microsoft/PowerToys", "msstore:XP89DCGQ3K6VLD"],
    &["winget:Canva.Affinity", "msstore:9NW9CX6H2JGL"],
    &["winget:CharlesMilette.TranslucentTB", "msstore:9PF4KZ2VN4W9"],
    &["winget:OpenTTD.OpenTTD", "msstore:9NCJG5RVRR1C"],
    &["winget:Apache.OpenOffice", "msstore:XP89J5462CMGJD"],
    &["winget:geeksoftwareGmbH.PDF24Creator", "msstore:XPFD51H3VQZFM0"],
    &["winget:PuTTY.PuTTY", "msstore:XPFNZKSKLBP7RJ"],
    // (GitHub's is KDE's own mirror, and says so.)
    &["winget:KDE.Krita", "msstore:9N6X57ZGRW96", "steam:280680", "flathub:org.kde.krita", "github:KDE/krita"],
    &["flathub:org.wezfurlong.wezterm", "github:wezterm/wezterm", "winget:wez.wezterm"],
    &["flathub:org.zotero.Zotero", "github:zotero/zotero", "winget:DigitalScholar.Zotero"],
    &["flathub:org.bleachbit.BleachBit", "github:bleachbit/bleachbit", "winget:BleachBit.BleachBit"],
    &["flathub:io.mpv.Mpv", "github:mpv-player/mpv"],
    &["winget:SoftFever.OrcaSlicer", "msstore:9MV6GL23XM59"],
    &["winget:M2Team.NanaZip", "msstore:9N8G7TSCL18R"],
    &["winget:M2Team.NanaZip.Preview", "msstore:9NZL0LRP1BNL"],
    &["flathub:org.apache.netbeans", "winget:FriendsOfApacheNetBeans.NetBeans"],
    // (Its makers publish one with CurseForge's addons beside the one without: see
    // `EDITIONS_OF`. Andrew, 2026-12-29: "all these should be 1 app".)
    &[
        "github:WowUp/WowUp",
        "github:WowUp/WowUp.CF",
        "winget:WowUp.Wowup",
        "winget:WowUp.Wowup.Beta",
        "winget:WowUp.CF",
        "winget:WowUp.CFbeta",
        "aur:wowup",
        "aur:wowup-bin",
        "aur:wowup-native",
        "aur:wowup-cf",
        "aur:wowup-cf-bin",
        "aur:wowup-cf-beta-bin",
    ],
];

/// Regions a game is published for one by one in winget ("RiotGames.LeagueOfLegends.EUW"):
/// one game, which Crumpet Market shows once.
const REGIONS: &[&str] = &[
    "EUW", "EUNE", "NA", "BR", "LAN", "LAS", "OCE", "RU", "TR", "JP", "KR", "PBE", "SG", "PH", "TW", "VN", "TH", "ME",
    "EU", "AP", "LATAM", "LA1", "LA2", "CN",
];

/// Last parts of a winget id that say how the same program is packed, for which
/// processor, or that it is the version kept going for longer: "Mozilla.Firefox.MSIX",
/// "Discord.Discord.Canary.x86", "OpenJS.NodeJS.LTS".
const PACKINGS: &[&str] = &[
    // (not shown)
    "msix",
    "x64",
    "x86",
    "arm64",
    "64-bit",
    "32-bit",
    "lts",
    "universal",
    "inno",
    "slim",
    "bundle",
];

/// The language a winget package of Mozilla's is for: Firefox is there once in each
/// ("Mozilla.Firefox.ach", "Mozilla.Firefox.en-GB"; not "ESR" or "Beta", which are
/// other programs).
pub(crate) fn only_language(id: &str) -> Option<&str> {
    let mozilla = id.starts_with("Mozilla."); // (not shown)
    let (_, last) = id.rsplit_once('.').filter(|(stem, _)| mozilla && stem.contains('.'))?;
    let short = |part: &str| (2..=3).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_lowercase());
    last.split('-').next().is_some_and(short).then_some(last)
}

/// The winget id without what only says which package of the app it is: its region
/// ("RiotGames.LeagueOfLegends.EUW"), its version line ("GIMP.GIMP.3",
/// "Python.Python.3.12", "Trimble.SketchUp.2026"), its packing, or, for Mozilla, its
/// language. `None` where nothing is left out. At least the publisher and one part of
/// the app's own name stay.
fn regional_stem(app: &AppSummary) -> Option<&str> {
    if app.id.source != SourceKind::Winget {
        return None;
    }
    let language = only_language(&app.id.key);
    let which_package = |last: &str| {
        let line = !last.is_empty() && last.len() <= 4 && last.bytes().all(|c| c.is_ascii_digit());
        line || language == Some(last) || REGIONS.contains(&last) || PACKINGS.contains(&last.to_lowercase().as_str())
    };
    let mut stem = app.id.key.as_str();
    while let Some((before, last)) = stem.rsplit_once('.') {
        if !before.contains('.') || !which_package(last) {
            break;
        }
        stem = before;
    }
    (stem.len() < app.id.key.len()).then_some(stem)
}

/// The winget id as the app it is one package of: its stem where it has one, else
/// itself ("GIMP.GIMP" is the app "GIMP.GIMP.3" is a version line of).
pub(crate) fn winget_app(app: &AppSummary) -> Option<&str> {
    (app.id.source == SourceKind::Winget).then(|| regional_stem(app).unwrap_or(&app.id.key))
}

/// Two packages of one app in winget.
fn winget_siblings(a: &AppSummary, b: &AppSummary) -> bool {
    (regional_stem(a).is_some() || regional_stem(b).is_some())
        && winget_app(a).is_some_and(|stem| winget_app(b).is_some_and(|other| stem.eq_ignore_ascii_case(other)))
}

/// An app's name as winget and the Microsoft Store would both have it: without what
/// follows a dash, a colon or a comma ("Spotify - Music and Podcasts"), and without
/// words at the end that name no other app of its makers ("Brave Browser", "Opera
/// Stable").
fn plain_name(name: &str) -> String {
    const SAYS_NOTHING: &[&str] = &["browser", "stable", "app", "desktop", "official", "dc", "pc"]; // (not shown)
    let mut name = name.trim();
    for cut in [" - ", " – ", ": ", ", ", " | ", " ("] {
        name = name.split(cut).next().unwrap_or(name);
    }
    let lower = name.to_lowercase();
    let lower = lower.strip_suffix(" for windows").unwrap_or(&lower); // (not shown)
    let mut words: Vec<&str> = lower.split_whitespace().collect();
    while words.len() > 1 && words.last().is_some_and(|word| SAYS_NOTHING.contains(word)) {
        words.pop();
    }
    squash(&words.concat())
}

/// Where an app's makers keep it, as two listings of it would both say: the host of
/// its home page, and for a code host (where one host is everybody's) the project
/// too. `None` where the listing gives no home page.
fn home(app: &AppSummary) -> Option<String> {
    homes(app).find_map(home_at)
}

/// The whole address that [`home`] is taken from, without what only says how to fetch it.
fn home_page(app: &AppSummary) -> Option<String> {
    let url = homes(app).find(|url| home_at(url).is_some())?;
    let rest = url.trim().split_once("://").map_or(url.trim(), |(_, rest)| rest);
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    Some(rest.trim_start_matches("www.").trim_end_matches('/').to_lowercase())
}

fn homes(app: &AppSummary) -> impl Iterator<Item = &str> {
    // A listing's own page at its store says nothing of its makers; where that is all
    // the home page is, the website it names among its links is taken.
    let named = |kind: &str| app.links.iter().find(|(what, _)| *what == kind).map(|(_, url)| url.as_str());
    std::iter::once(app.homepage.as_str())
        .chain(named("website")) // (not shown)
        .chain(named("source")) // (not shown)
}

/// Hosts of the stores' own pages, one of which is every app's there.
const STORE_PAGES: &[&str] = &[
    // (not shown)
    "flathub.org",
    "winget.run",
    "aur.archlinux.org",
    "store.steampowered.com",
    "gog.com",
    "apps.microsoft.com",
    "microsoft.com/store",
    "xbox.com/play",
    "snapcraft.io",
    "play.google.com",
    "f-droid.org",
    "apt.izzysoft.de",
    "android.izzysoft.de",
    "formulae.brew.sh",
    "apps.apple.com",
];

fn home_at(url: &str) -> Option<String> {
    let rest = url.trim().split_once("://").map(|(_, rest)| rest).unwrap_or(url.trim());
    let bare = rest.trim_start_matches("www.").to_lowercase();
    if STORE_PAGES.iter().any(|page| bare.starts_with(page)) {
        return None;
    }
    let mut parts = rest.trim_end_matches('/').split('/');
    let host = parts.next()?.trim_start_matches("www.").to_lowercase();
    if !host.contains('.') {
        return None;
    }
    let shared = ["github.com", "gitlab.com", "codeberg.org", "sourceforge.net", "sr.ht", "bitbucket.org"]; // (not shown)
    if shared.iter().any(|one| host == *one || host.ends_with(&format!(".{one}"))) {
        let (owner, project) = (parts.next()?, parts.next()?);
        return Some(format!("{host}/{}/{}", owner.to_lowercase(), project.to_lowercase()));
    }
    Some(host)
}

/// Is there more than a shared name to say these two are one app: the store's own
/// lists, the same home page, or the same makers by name? What a page asks before it
/// offers, unasked, a second source for an app from a place where anyone may take a
/// name (a snap, an OpenStore app, an AUR package): a search shows both and lets the person judge, a
/// page that says "also from the Snap Store" has judged for them.
pub fn surely_same(a: &AppSummary, b: &AppSummary) -> bool {
    if same_project(a, b) {
        return true;
    }
    if !same_app(a, b) {
        return false;
    }
    let open = |kind: SourceKind| {
        matches!(kind, SourceKind::Snap | SourceKind::OpenStore | SourceKind::Aur | SourceKind::AppImageHub)
    };
    if !open(a.id.source) && !open(b.id.source) {
        return true;
    }
    if known_same(&a.id, &b.id) {
        return true;
    }
    if let (Some(one), Some(other)) = (home(a), home(b)) {
        return one == other;
    }
    // No home page to compare on one side: the makers' names, where both give one,
    // or a publisher the Snap Store itself vouches for.
    let makers = |app: &AppSummary| squash(&app.author);
    let (one, other) = (makers(a), makers(b));
    let agree =
        one.chars().count() >= 3 && other.chars().count() >= 3 && (one.contains(&other) || other.contains(&one));
    agree || (a.verified && a.id.source == SourceKind::Snap) || (b.verified && b.id.source == SourceKind::Snap)
}

/// An address as plain words to compare: no scheme, "www.", ".git" or slash at the end.
fn plain(url: &str) -> Option<String> {
    let url = url.trim().to_lowercase();
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let rest = rest.split(['?', '#']).next().unwrap_or(rest).trim_end_matches('/');
    Some(rest.strip_suffix(".git").unwrap_or(rest).to_string())
}

/// Is it from a list or a Flatpak store the person added themselves?
fn from_an_added_store(id: &AppId) -> bool {
    matches!(id.source, SourceKind::Own | SourceKind::FlatpakStore)
}

/// Is this Flathub's id for that very GitHub project (`io.github.owner.repo`)?
/// Flathub gives such an id only to whoever has the project.
fn by_flathubs_id(project: &AppId, entry: &AppId) -> bool {
    project.source == SourceKind::GitHub
        && entry.source == SourceKind::Flathub
        && entry.key.to_lowercase() == format!("io.github.{}", project.key.to_lowercase().replace('/', "."))
}

/// How a link is marked that a catalog's entry names for something other than its
/// home page or its code: where its licence is, or its file comes from. It says whose
/// project it is only together with the name: an entry may give the address of a
/// licence that is kept in somebody else's project.
pub(crate) const NAMED: &str = "named"; // (not shown)

/// Are these called alike: one name in common, or one within the other ("Heroic" and
/// "HeroicGamesLauncher")? Never enough to say they are one app; enough to ask.
pub(crate) fn alike_in_name(a: &AppSummary, b: &AppSummary) -> bool {
    let (one, other) = (names(a), names(b));
    one.iter().any(|name| other.iter().any(|theirs| name.contains(theirs.as_str()) || theirs.contains(name.as_str())))
}

/// Have these two a whole name in common?
pub(crate) fn share_a_name(a: &AppSummary, b: &AppSummary) -> bool {
    let theirs = names(b);
    names(a).iter().any(|name| theirs.contains(name))
}

/// Where a project's code is: "github.com/owner/repo".
fn code_of(forge: &AppSummary) -> Option<String> {
    plain(&forge.homepage).filter(|code| code.matches('/').count() == 2)
}

/// Does a catalog's entry name this code host's project as its home page or among its
/// links? (See `NAMED` for the links that count only together with the name.)
pub(crate) fn names_project(entry: &AppSummary, forge: &AppSummary) -> bool {
    let Some(code) = code_of(forge) else { return false };
    let names_code = |url: &str| plain(url).is_some_and(|url| url == code || url.starts_with(&format!("{code}/")));
    names_code(&entry.homepage)
        || entry.links.iter().any(|(kind, url)| names_code(url) && (*kind != NAMED || alike_in_name(forge, entry)))
}

/// Is one of these a code host's project and the other a catalog's entry for that
/// very project, by something that ties the two for certain, not by their names:
/// the entry names the project's code as its home page or among its links, or it is
/// Flathub's, with the id GitHub's projects are given there (`io.github.owner.repo`).
/// Heroic's project on GitHub, "HeroicGamesLauncher", and Flathub's "Heroic" share no
/// name. (Of a project's several programs, the entry must bear the program's name too.)
/// What the project says of itself counts for nothing, the website it names
/// least of all: its owner can write any address there.
pub fn same_project(a: &AppSummary, b: &AppSummary) -> bool {
    if a_server(a) || a_server(b) {
        return false;
    }
    let (forge, other) = match (a.id.source.is_forge(), b.id.source.is_forge()) {
        (true, false) => (a, b),
        (false, true) => (b, a),
        _ => return false,
    };
    // What a store the person added says of an app is that store's word alone: naming
    // somebody's project there makes it no part of that project's page.
    if from_an_added_store(&other.id) {
        return false;
    }
    if by_flathubs_id(&forge.id, &other.id) {
        return true;
    }
    // An entry that names the code of several programs is of the one it is named like.
    if forge.id.program().is_some() && !share_a_name(forge, other) {
        return false;
    }
    names_project(other, forge)
}

/// Is this code host's project in the store's own index of apps? Then a person has
/// looked at whose it is, and the name counts as it does between catalogs. (The
/// other lists have an app under each of its ids: see `known_same`. A project there
/// can be somebody else's program for a service, as YouTube Music's are, and is not
/// the service's own app of that name.)
fn listed(project: &AppId) -> bool {
    static INDEX: std::sync::OnceLock<crate::index::Index> = std::sync::OnceLock::new();
    INDEX.get_or_init(crate::index::Index::bundled).name_of(project).is_some()
}

/// A project's name as words, as a person would write it: "HeroicGamesLauncher" and
/// "heroic-games-launcher" are "Heroic Games Launcher" and "heroic games launcher".
/// A name with spaces already is as it is.
pub fn spoken_name(name: &str) -> String {
    let name = name.trim();
    if name.contains(' ') {
        return name.to_string();
    }
    let mut out = String::new();
    let mut before: Option<char> = None;
    for c in name.chars() {
        match c {
            '-' | '_' | '.' => {
                out.push(' ');
                before = None;
                continue;
            }
            _ if c.is_uppercase() && before.is_some_and(|b| b.is_lowercase() || b.is_ascii_digit()) => out.push(' '),
            _ => {}
        }
        out.push(c);
        before = Some(c);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Words so common in the names of makers and in addresses that sharing one says
/// nothing.
const ANYONES: &[&str] = &[
    // (not shown)
    "com",
    "org",
    "net",
    "app",
    "dev",
    "github",
    "gitlab",
    "codeberg",
    "sourceforge",
    "flathub",
    "page",
    "www",
    "the",
    "inc",
    "llc",
    "ltd",
    "gmbh",
    "corp",
    "corporation",
    "limited",
    "team",
    "project",
    "projects",
    "software",
    "group",
    "games",
    "studio",
    "studios",
    "foundation",
    "community",
    "developers",
    "contributors",
    "authors",
    "technologies",
    "labs",
    "media",
    "open",
    "source",
    "android",
    "steam",
    "gog",
    "aur",
    "winget",
];

/// Words that name whoever makes an app, from all its listing says: its author, the
/// maker's part of its id, and the host of its home page.
fn makers(app: &AppSummary) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut add = |word: &str| {
        let word = squash(word);
        if word.chars().count() >= 3 && !ANYONES.contains(&word.as_str()) && !words.contains(&word) {
            words.push(word);
        }
    };
    let key = app.id.key.as_str();
    match app.id.source {
        // Backwards, a maker's address: `org.mozilla.firefox`. One of the code hosts'
        // own (`io.github.owner.app`) names the owner next.
        SourceKind::Flathub
        | SourceKind::GooglePlay
        | SourceKind::FDroid
        | SourceKind::Repo
        | SourceKind::Obtainium => {
            let id = key.rsplit('/').next().unwrap_or(key);
            let parts: Vec<&str> = id.split('.').collect();
            let end = parts.len().saturating_sub(1);
            parts[1.min(end)..end].iter().for_each(|part| add(part));
        }
        SourceKind::Winget => add(key.split('.').next().unwrap_or("")),
        source if source.is_forge() => add(key.split('/').next().unwrap_or("")),
        _ => {}
    }
    // (An AUR package's author is who packaged it, and a store's hit sometimes names
    // only the store.)
    if app.id.source != SourceKind::Aur && app.author != app.id.source.label() {
        add(&app.author);
        app.author.split(|c: char| !c.is_alphanumeric()).for_each(&mut add);
    }
    if let Some(home) = home(app) {
        let mut parts = home.split('/');
        let host = parts.next().unwrap_or("");
        let labels: Vec<&str> = host.split('.').collect();
        labels[..labels.len().saturating_sub(1)].iter().for_each(|label| add(label));
        parts.next().into_iter().for_each(&mut add);
    }
    words
}

/// Do these two listings name the same makers? `None` where one of them names none.
fn makers_agree(a: &AppSummary, b: &AppSummary) -> Option<bool> {
    if let (Some(one), Some(other)) = (home(a), home(b)) {
        if one == other {
            return Some(true);
        }
    }
    let (one, other) = (makers(a), makers(b));
    if one.is_empty() || other.is_empty() {
        return None;
    }
    // "audacityteam" and "audacity" are one maker's; three letters inside a longer
    // word are chance.
    let alike = |x: &String, y: &String| {
        x == y
            || (x.chars().count() >= 4 && y.contains(x.as_str()))
            || (y.chars().count() >= 4 && x.contains(y.as_str()))
    };
    Some(one.iter().any(|x| other.iter().any(|y| alike(x, y))))
}

/// A game at a store that sells games, as opposed to one of the programs Steam also
/// has (Blender, OBS Studio), which Steam says of each it lists.
pub fn is_shop_game(app: &AppSummary) -> bool {
    match app.id.source {
        SourceKind::Gog | SourceKind::Epic | SourceKind::Amazon | SourceKind::Launchers | SourceKind::XboxCloud => true,
        SourceKind::Steam => {
            app.beside != Some(crate::model::Beside::Program) && !STEAMS_PROGRAMS.contains(&&*app.id.key)
        }
        _ => false,
    }
}

/// Programs at Steam that are also had elsewhere, for when Steam's word on what each
/// entry is did not come: Blender, OBS Studio, ShareX, Godot Engine, Krita, Aseprite,
/// RetroArch.
/// [Read on 2026-12-24 at store.steampowered.com.]
const STEAMS_PROGRAMS: &[&str] = &["365670", "1905180", "400040", "404790", "280680", "431730", "1118310"]; // (not shown)

/// Is this website by the makers of this program: "reddit.com" and the Microsoft
/// Store's Reddit by Reddit Inc.?
pub fn made_by_site(app: &AppSummary, site: &AppSummary) -> bool {
    if app.id.source == SourceKind::Web || site.id.source != SourceKind::Web {
        return false;
    }
    let host = site.id.key.split('/').next().unwrap_or("");
    let labels: Vec<&str> = host.split('.').collect();
    let site_name = squash(labels.iter().rev().nth(1).unwrap_or(&""));
    known_same(&app.id, &site.id)
        || (site_name.chars().count() >= 3
            && !matches!(
                app.id.source,
                SourceKind::Aur
                    | SourceKind::Snap
                    | SourceKind::Torrent
                    | SourceKind::OpenStore
                    | SourceKind::AppImageHub
                    | SourceKind::Fonts
            )
            && makers(app).contains(&site_name))
}

/// Entries that share a name with a better-known app and are something else, which
/// nothing in the two listings says: a server beside the app that connects to it, a
/// tool for programmers beside a program for everyone. Kept by hand; each was seen
/// offered as another source of the other. [Found among 501 well-known apps looked up
/// on 2026-12-24.]
const SOMETHING_ELSE: &[&str] = &[
    // (not shown)
    "pacman:notion",                  // A window manager, not the notes app.
    "pacman:hwinfo",                  // openSUSE's command, not REALiX's HWiNFO.
    "pacman:nextcloud",               // The server.
    "pacman:mattermost",              // The server.
    "aur:owncloud",                   // The server.
    "aur:jitsi-meet",                 // The part a server gives to browsers.
    "aur:jitsi-meet-bin",             // The same.
    "aur:slack",                      // Sets a program's timer slack.
    "aur:ditto",                      // Draws a keyboard in the terminal.
    "winget:Warp.Warp",               // The terminal, not GNOME's file sender.
    "winget:Cloudflare.Warp",         // The VPN, not that one either.
    "winget:DolphinEmulator.Dolphin", // The emulator, not KDE's file manager.
    "winget:avborup.kitty",
    "steam:2234230", // A game of asteroids called Parsec, not the remote desktop.
    // Goes by Google Photos' own package id, and only stands in for it for a camera app.
    "repo:izzyondroid/com.google.android.apps.photos",
    "winget:CE-Programming.CEmu",
    "winget:Momocrackcorp.JANUS",
    "winget:itsnateai.SyncthingTray",
    "winget:StanleyProjects.Insomnia",
];

fn something_else(app: &AppSummary) -> bool {
    let (id, project) = (app.id.to_string(), app.id.of_whole_project().to_string());
    // (The newest code of one is that same thing, in the AUR as in a repository:
    // "nextcloud-git" is the server too.)
    let key = app.id.key.to_lowercase();
    let newest =
        PACKAGINGS.iter().filter(|(_, what)| *what == "newest code").find_map(|(end, _)| key.strip_suffix(end));
    let of_newest = |one: &str| {
        let known = AppId::parse(one).filter(|known| arch_package(known.source) && arch_package(app.id.source));
        known.is_some_and(|known| newest == Some(known.key.as_str()))
    };
    SOMETHING_ELSE
        .iter()
        .any(|one| one.eq_ignore_ascii_case(&id) || one.eq_ignore_ascii_case(&project) || of_newest(one))
}

/// A Linux package's name without the word that says it is the part with a window:
/// "slack-desktop" is Slack, "owncloud-client" ownCloud.
fn window_part(app: &AppSummary) -> Option<String> {
    if app.id.source != SourceKind::Aur && !crate::essentials::distribution(app.id.source) {
        return None;
    }
    let name = app.id.key.rsplit('/').next()?.to_lowercase();
    let name = name.strip_suffix("-bin").unwrap_or(&name); // (not shown)
    let part = name.strip_suffix("-desktop").or_else(|| name.strip_suffix("-client"))?; // (not shown)
    Some(squash(part)).filter(|part| part.chars().count() >= 3)
}

/// How sure it is that two entries are one app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Likeness {
    /// Two things.
    No,
    /// They share a name, and nothing either listing says settles it.
    Unsure,
    Yes,
}

impl From<bool> for Likeness {
    fn from(same: bool) -> Likeness {
        if same {
            Likeness::Yes
        } else {
            Likeness::No
        }
    }
}

/// Could these two entries be one app from two sources?
pub fn same_app(a: &AppSummary, b: &AppSummary) -> bool {
    likeness(a, b) == Likeness::Yes
}

/// A server is a thing by itself, whatever shares its name: Jellyfin Server is installed at
/// one place in the house, Jellyfin's app wherever somebody watches. The two are shown
/// beside each other instead (see `servers`).
fn a_server(app: &AppSummary) -> bool {
    app.id.source == SourceKind::Server
}

fn likeness(a: &AppSummary, b: &AppSummary) -> Likeness {
    // What was made for a game is never the app that has the same name ("Details", "Cell").
    if [a, b].iter().any(|app| matches!(app.id.source, SourceKind::AddOns | SourceKind::Extensions)) {
        return Likeness::No;
    }
    if a_server(a) || a_server(b) {
        return Likeness::No;
    }
    // A source lists each app once; two entries from it are two apps, but for one
    // game published once per region, and one program packaged in several ways.
    if a.id.source == b.id.source {
        // Torrents of one app, as their titles call it: one card with each as a source.
        if a.id.source == SourceKind::Torrent {
            // (A maker's own are of its one system, whatever each image is
            // called: Debian's netinst and its live GNOME.)
            if a.verified || b.verified {
                return (a.verified && b.verified && a.author == b.author).into();
            }
            let stem = torrent_stem(&a.name);
            return (stem.chars().count() >= 3 && stem == torrent_stem(&b.name)).into();
        }
        // (Or one that is on the list below as one app of several packages.)
        if winget_siblings(a, b) || listed_as_one(&a.id, &b.id) {
            return Likeness::Yes;
        }
        return arch_siblings(a, b);
    }
    // What the store's own lists say comes before any guessing from names.
    if known_same(&a.id, &b.id) {
        return Likeness::Yes;
    }
    if something_else(a) || something_else(b) {
        return Likeness::No;
    }
    // A font has a word for its name, and so has everything else.
    if a.id.source == SourceKind::Fonts || b.id.source == SourceKind::Fonts {
        return Likeness::No;
    }
    // A list of the person's own is its own thing, whatever it calls its entries. So is
    // a Flatpak store they added: its build of an app Flathub has is another's work.
    if from_an_added_store(&a.id) || from_an_added_store(&b.id) {
        return Likeness::No;
    }
    // An AI model is no program either, whatever is called the same: Phoenix, Falcon.
    if a.id.source == SourceKind::HuggingFace || b.id.source == SourceKind::HuggingFace {
        return Likeness::No;
    }
    // A website is not a program: Plex's site and Plex's desktop app are two things to
    // choose between, not one app from two places.
    if a.id.source == SourceKind::Web || b.id.source == SourceKind::Web {
        return Likeness::No;
    }
    // A project and a catalog's entry that is certainly it, whatever each calls it.
    if same_project(a, b) {
        return Likeness::Yes;
    }
    // A torrent is one more source of an app only on evidence (see `torrent_match`):
    // its name names the app and one more fact agrees, or its indexer gave the app's
    // id. By its name alone a 25 MB torrent was offered as a 2 GB app. It never
    // leads the card (see `group`), and its page says anyone can name one anything.
    if a.id.source == SourceKind::Torrent || b.id.source == SourceKind::Torrent {
        let (torrent, other) = if a.id.source == SourceKind::Torrent { (a, b) } else { (b, a) };
        // A maker's own torrent (see `official`) is of the maker's own entry among
        // the makers' websites, by name: Debian's of debian.org's "Debian". Of
        // nothing else: anyone may call a project "Debian".
        if torrent.verified {
            return (other.id.source == SourceKind::Recipe
                && other.name.trim().eq_ignore_ascii_case(torrent.author.trim()))
            .into();
        }
        return crate::torrent_match::joins(&listed_of(other), &offered_of(torrent)).is_some().into();
    }
    // A launcher's game with a number at Steam is that one there, and no other of its name:
    // the EA app's "Dead Space" is the new one, and Steam has the old one too.
    for (one, other) in [(a, b), (b, a)] {
        if one.id.source == SourceKind::Launchers && other.id.source == SourceKind::Steam {
            if let Some(number) = crate::launchers::at_steam(&one.id.key) {
                return (number == other.id.key).into();
            }
        }
    }
    // Two game stores: one game, whichever printing of it each sells.
    if game_store(a.id.source) && game_store(b.id.source) {
        let stem = game_stem(&a.name);
        return (stem.chars().count() >= 2 && stem == game_stem(&b.name)).into();
    }
    // Android names every app with an id of its own, which is the same wherever the app
    // is had. Two ids are one app only where the names are the same in full and so are
    // the makers (F-Droid's build of an app sometimes has an id of its own).
    if android_store(a.id.source) && android_store(b.id.source) {
        let package = |app: &AppSummary| app.id.key.rsplit('/').next().unwrap_or("").to_lowercase();
        let one_name = squash(&a.name) == squash(&b.name) && squash(&a.name).chars().count() >= 3;
        return (package(a) == package(b) || (one_name && makers_agree(a, b) == Some(true))).into();
    }
    // Windows' two catalogs: one maker's app, whatever more either name says of it.
    let windows = |app: &AppSummary| matches!(app.id.source, SourceKind::Winget | SourceKind::MicrosoftStore);
    if windows(a) && windows(b) && makers_agree(a, b) == Some(true) {
        let (one, other) = (plain_name(&a.name), plain_name(&b.name));
        // (Two versions of a test one are not the app: "Threema Beta" keeps its word.)
        if one == other && one.chars().count() >= 3 {
            return Likeness::Yes;
        }
    }
    let (names_a, names_b) = (names(a), names(b));
    // A Linux package named for its window ("slack-desktop") goes by the app's name
    // where the other entry is a program for the desk, not another package or a project.
    let named_for_window = |package: &AppSummary, names: &[String], other: &AppSummary| {
        let desk = matches!(
            other.id.source,
            SourceKind::Flathub
                | SourceKind::Winget
                | SourceKind::Scoop
                | SourceKind::AppImageHub
                | SourceKind::DebGet
                | SourceKind::Snap
                | SourceKind::Recipe
                | SourceKind::MicrosoftStore
        );
        desk && window_part(package).is_some_and(|part| names.contains(&part))
    };
    let shared = names_a.iter().any(|n| names_b.contains(n))
        || named_for_window(a, &names_b, b)
        || named_for_window(b, &names_a, a);
    if !shared {
        return Likeness::No;
    }
    // A game at a game store and a program that is not a game: one name, two things
    // (Steam's game "Audacity" and the sound editor, "Rust" and the language). Where the
    // other listing does not say what it is, its makers must be the game's.
    let game = |app: &AppSummary| app.categories.contains(&"games") || app.game_kind.is_some(); // (not shown)
    for (one, other) in [(a, b), (b, a)] {
        if is_shop_game(one) && !game(other) {
            // (A code host's project names its own makers: that is only its word.)
            if other.id.source.is_forge() {
                return Likeness::No;
            }
            return match (other.categories.is_empty(), makers_agree(one, other)) {
                (true, Some(true)) => Likeness::Yes,
                (true, _) => Likeness::Unsure,
                (false, _) => Likeness::No,
            };
        }
    }
    match (a.id.source.is_forge(), b.id.source.is_forge()) {
        // Catalogs are curated: one app per name. Agreement on the name is enough, but
        // for the Microsoft Store, where anyone may publish: there the makers must not
        // be two.
        (false, false) => {
            let open = [a, b].iter().any(|app| app.id.source == SourceKind::MicrosoftStore);
            match open && makers_agree(a, b) == Some(false) {
                true => Likeness::No,
                false => Likeness::Yes,
            }
        }
        // Two code hosts: the owner's name, the project's and a description that says
        // "mirror" are all the projects' own words. Only the lists (above) join them.
        (true, true) => Likeness::No,
        // A project and a catalog's entry that does not name it: anyone can call a
        // repository "vlc", as "vlc-official", and have it starred. Its name counts
        // only where the store's own lists have the project.
        _ => listed(if a.id.source.is_forge() { &a.id } else { &b.id }).into(),
    }
}

/// Group results, keeping their order: each group stands where its best-placed entry
/// stood, and that entry leads it.
pub fn group(apps: Vec<AppSummary>) -> Vec<Group> {
    group_on(apps, cfg!(windows))
}

/// [`group`], for a device that runs Windows or one that does not.
pub fn group_on(apps: Vec<AppSummary>, windows: bool) -> Vec<Group> {
    grouped(apps, windows, false)
}

/// [`group`], for this device, whose system may also run Android apps through Teacake.
pub fn group_for(apps: Vec<AppSummary>, platform: &crate::platform::Platform) -> Vec<Group> {
    grouped(apps, platform.os == crate::platform::Os::Windows, platform.runs_android())
}

/// Is this an app made for Android: from a store that has no others, or a project's whose
/// file for this device is an APK (see `Catalog::checked`)?
pub fn for_android(app: &AppSummary) -> bool {
    let is_apk = |label: &str| label.split(" · ").next() == Some(crate::asset::Format::Apk.label());
    matches!(app.id.source, SourceKind::FDroid | SourceKind::Repo | SourceKind::Obtainium)
        || app.install_label.as_deref().is_some_and(is_apk)
}

/// `teacake`: this is a Linux that runs Android apps through it.
fn grouped(apps: Vec<AppSummary>, windows: bool, teacake: bool) -> Vec<Group> {
    // Made for another system than this one, which is set up to run it here. (An app of
    // F-Droid's on a phone is at home there, and gives way to none.)
    let android = |app: &AppSummary| teacake && for_android(app);
    let borrowed = |app: &AppSummary| windows_build(app) || android(app);
    // Each with its place among the results. The catalogs' entries are put together
    // first, then the code hosts' projects with those that name them, then the
    // torrents: which of an app's entries came first does not change what is one app.
    let torrent = |app: &AppSummary| app.id.source == SourceKind::Torrent;
    let mut placed: Vec<(usize, AppSummary)> = apps.into_iter().enumerate().collect();
    placed.sort_by_key(|(at, app)| (torrent(app), app.id.source.is_forge(), *at));
    // (The AUR's by votes, in the places they have: a package that two others could each
    // take, which are not one app with each other, goes to the one most people use.)
    let slots: Vec<usize> = (0..placed.len()).filter(|&i| placed[i].1.id.source == SourceKind::Aur).collect();
    let mut packages: Vec<(usize, AppSummary)> = slots.iter().map(|&i| placed[i].clone()).collect();
    packages.sort_by_key(|(at, app)| (std::cmp::Reverse(votes(app)), *at));
    for (&slot, package) in slots.iter().zip(packages) {
        placed[slot] = package;
    }
    let mut found: Vec<Vec<(usize, AppSummary)>> = Vec::new();
    let mut placed = std::collections::VecDeque::from(placed);
    let mut put_off = std::collections::HashSet::new();
    while let Some((at, app)) = placed.pop_front() {
        // The same app must agree with everything already in the group, so a chain of
        // near-misses cannot pull unrelated things together.
        // (A torrent goes by the stores' entries alone: one store's entry that it is
        // a copy of, on evidence, is enough, where every other store's entry of the
        // app would have had to say so too, and none of them says what systems it is
        // for. A code host's project goes by the catalogs' entries: see `vouched`.)
        // (Where one member's listing says too little to tell, another that says enough
        // speaks for it: none may say no, and one must say yes.)
        let agree = |members: &[&AppSummary]| {
            let said: Vec<Likeness> = members.iter().map(|m| likeness(m, &app)).collect();
            let yes = |at: usize| said[at] == Likeness::Yes;
            // (What a person wrote down as one app settles it over names that differ:
            // the Microsoft Store's "Ditto Clipboard" is winget's Ditto, and so the
            // project's, which it would not have been known for.)
            let written_down = |at: usize| {
                members[at].id.source != app.id.source
                    && (0..said.len()).any(|i| yes(i) && listed_as_one(&members[i].id, &members[at].id))
            };
            if members.iter().any(|m| listed_as_one(&m.id, &app.id)) {
                return true;
            }
            (0..said.len()).any(yes) && (0..said.len()).all(|at| said[at] != Likeness::No || written_down(at))
        };
        let home = found.iter_mut().find(|group| {
            // Another package of what winget already has in this group belongs beside
            // it, whatever its own name says: "Blender 4.2 LTS" beside Blender.
            if group.iter().any(|(_, m)| winget_siblings(m, &app)) {
                return true;
            }
            let members = || group.iter().map(|(_, member)| member);
            let stores: Vec<&AppSummary> = members().filter(|member| !torrent(member)).collect();
            let entries: Vec<&AppSummary> = stores.iter().copied().filter(|m| !m.id.source.is_forge()).collect();
            if torrent(&app) && !stores.is_empty() {
                stores.iter().any(|m| same_app(m, &app))
            } else if app.id.source.is_forge() && !entries.is_empty() {
                let naming = that_name(&app, &entries);
                vouched(&entries, |entry| naming.contains(entry), |entry| Some(entry.id.source))
            } else {
                agree(&members().collect::<Vec<_>>())
            }
        });
        match home {
            Some(group) => group.push((at, app)),
            None => {
                // (A package that says too little to tell is asked again after the other
                // packages: one of them may know it. "freetube-git" says only that it is
                // the newest FreeTube.)
                let package = app.id.source == SourceKind::Aur;
                let unsure = |member: &AppSummary| likeness(member, &app) == Likeness::Unsure;
                let after = placed.iter().rposition(|(_, other)| !torrent(other) && !other.id.source.is_forge());
                match after.filter(|_| package && found.iter().flatten().any(|(_, m)| unsure(m)) && put_off.insert(at))
                {
                    Some(last) => placed.insert(last + 1, (at, app)),
                    None => found.push(vec![(at, app)]),
                }
            }
        }
    }
    for group in &mut found {
        group.sort_by_key(|(at, _)| *at);
    }
    found.sort_by_key(|group| group[0].0);
    let mut groups: Vec<Group> = Vec::new();
    for group in found {
        let mut members = group.into_iter().map(|(_, app)| app);
        if let Some(lead) = members.next() {
            groups.push(Group { lead, others: members.collect(), why: Why::Ranked });
        }
    }
    // One app's card is of the kinds any of its sources files it under: Steam may say
    // what kind of game it is where Flathub does not.
    for group in &mut groups {
        let said: Vec<crate::categories::map::Filed> = group
            .others
            .iter()
            .flat_map(|other| {
                let game = other.game_kind;
                other.categories.iter().map(move |key| crate::categories::map::Filed { category: Some(key), game })
            })
            .collect();
        crate::categories::map::file(&mut group.lead, said);
    }
    // Of one app's packages in winget the newest stands before the rest: SketchUp 2027
    // before 2023, whichever of them the search put first.
    // (And of its packages in the AUR, the one that suits most people. One that may not
    // stand for the app is put before no other below either.)
    let mut behind: Vec<AppId> = Vec::new();
    for group in &mut groups {
        newest_first(group);
        let mut all: Vec<AppSummary> = vec![group.lead.clone()];
        all.append(&mut group.others);
        best_packages_first(&mut all);
        behind.extend(unproven(&all));
        group.lead = all.remove(0);
        group.others = all;
    }
    // What was found to be one piece of software is known to every page from now on.
    for group in groups.iter().filter(|group| !group.others.is_empty()) {
        remember(group.members());
    }
    let may_lead = |app: &AppSummary| runs_here(app) && !behind.contains(&app.id);
    // A Windows build does not lead where the same app is made for this system: GIMP
    // from Flathub, not GIMP's Windows installer through Proton. (On Windows it is made
    // for this system.) Nor does an Android app on Linux.
    for group in groups.iter_mut().filter(|_| !windows) {
        if borrowed(&group.lead) {
            // (Not the website: whether it or the Windows app comes first is for the
            // system to say, which `Catalog` knows and this does not.)
            // (Before an Android app also one to unpack by hand: that one is at least made
            // for a computer's screen and keys.)
            let unpacked = android(&group.lead);
            let native = |other: &&AppSummary| {
                !in_a_browser(other)
                    && !borrowed(other)
                    && may_lead(other)
                    && (!by_hand(other) || unpacked)
                    && other.id.source != SourceKind::Torrent
            };
            if let Some(native) = group.others.iter().position(|other| native(&other)) {
                std::mem::swap(&mut group.lead, &mut group.others[native]);
                group.why = if android(&group.others[native]) { Why::NotAndroid } else { Why::Native };
            }
        }
    }
    // A game to have does not come after the same game streamed to a browser, which takes
    // a membership.
    for group in &mut groups {
        if group.lead.id.source == SourceKind::XboxCloud {
            let to_have = |other: &AppSummary| {
                may_lead(other) && !in_a_browser(other) && !by_hand(other) && other.id.source != SourceKind::Torrent
            };
            if let Some(one) = group.others.iter().position(to_have) {
                std::mem::swap(&mut group.lead, &mut group.others[one]);
                group.why = Why::ToHave;
            }
        }
    }
    // An entry that only hands over a file to unpack and set up by hand does not lead
    // when the same app can be installed properly from another source: Jellyfin's own
    // page has a zip for Linux, Flathub has the app.
    for group in &mut groups {
        if by_hand(&group.lead) || group.lead.id.source == SourceKind::Torrent {
            // (Never a torrent: it is not installed for the person either.)
            // (Nor an Android app before what is made for this system.)
            let torrent = group.lead.id.source == SourceKind::Torrent;
            let easier = |other: &&AppSummary| {
                !by_hand(other)
                    && may_lead(other)
                    && other.id.source != SourceKind::Torrent
                    && (torrent || !android(other))
            };
            if let Some(easier) = group.others.iter().position(|other| easier(&other)) {
                std::mem::swap(&mut group.lead, &mut group.others[easier]);
                group.why = Why::Easier;
            }
        }
    }
    // Then the one that does most to keep the person safe, of those that install the
    // app here as well as the lead does: Flathub's Heroic before the project's own
    // AppImage. (A Windows build never leads one made for here, nor the website the app
    // itself; the first found wins a tie.)
    for group in &mut groups {
        let lead = (crate::safety::merit(group.lead.id.source), borrowed(&group.lead));
        let fits = |other: &AppSummary| {
            may_lead(other)
                && !by_hand(other)
                && other.id.source != SourceKind::Torrent
                && !in_a_browser(other)
                && (!borrowed(other) || lead.1)
                && crate::safety::merit(other.id.source) > lead.0
        };
        let safer = group
            .others
            .iter()
            .enumerate()
            .filter(|(_, other)| fits(other))
            .max_by_key(|(at, other)| (crate::safety::merit(other.id.source), std::cmp::Reverse(*at)))
            .map(|(at, _)| at);
        if let Some(at) = safer {
            std::mem::swap(&mut group.lead, &mut group.others[at]);
            group.why = Why::Safer;
        }
    }
    // And one that is out of date or has closed at the source that would lead does not,
    // where another source has the app as it is today: Arduino IDE in the Microsoft
    // Store is the old one, winget's is the new.
    for group in &mut groups {
        if group.lead.warning.is_none() {
            continue;
        }
        let elsewhere = borrowed(&group.lead);
        let current = |other: &AppSummary| {
            other.warning.is_none()
                && may_lead(other)
                && !by_hand(other)
                && other.id.source != SourceKind::Torrent
                && (elsewhere || !borrowed(other))
        };
        if let Some(at) = group.others.iter().position(current) {
            std::mem::swap(&mut group.lead, &mut group.others[at]);
            group.why = Why::Current;
        }
    }
    groups
}

/// Put a group's winget packages of one app in the order of their versions, newest
/// first, in the places they have among the others.
fn newest_first(group: &mut Group) {
    let mut all: Vec<AppSummary> = vec![group.lead.clone()];
    all.append(&mut group.others);
    let places: Vec<usize> = (0..all.len()).filter(|&at| all[at].id.source == SourceKind::Winget).collect();
    let mut packages: Vec<AppSummary> = places.iter().map(|&at| all[at].clone()).collect();
    let of_one_app = packages.windows(2).all(|pair| winget_siblings(&pair[0], &pair[1]));
    // (Only where every version can be read as one: an order needs them all.)
    let version = |app: &AppSummary| app.version.clone().unwrap_or_default();
    let readable = |app: &AppSummary| crate::version::compare(&version(app), &version(app)).is_some();
    if of_one_app && packages.iter().all(readable) {
        packages.sort_by(|a, b| {
            // (The plain package of a version before another packing of the same.)
            let plain = regional_stem(a).is_some().cmp(&regional_stem(b).is_some());
            crate::version::compare(&version(b), &version(a)).unwrap_or(std::cmp::Ordering::Equal).then(plain)
        });
        for (&at, package) in places.iter().zip(packages) {
            all[at] = package;
        }
    }
    group.lead = all.remove(0);
    group.others = all;
}

/// Is this winget package one that its app has a newer one of among these (each an id
/// and a version)? Not one of a region, which has its own pace, nor one its makers
/// keep going for longer ("LTS").
pub(crate) fn has_newer_sibling(app: &AppSummary, all: &[(crate::model::AppId, Option<String>)]) -> bool {
    let (Some(stem), Some(version)) = (regional_stem(app), app.version.as_deref()) else { return false };
    let mut which = app.id.key.get(stem.len() + 1..).unwrap_or("").split('.');
    if which.any(|part| REGIONS.contains(&part) || part.eq_ignore_ascii_case("lts")) {
        return false;
    }
    all.iter().any(|(id, other)| {
        let sibling = AppSummary::new(id.clone(), "");
        winget_app(&sibling).is_some_and(|other| other.eq_ignore_ascii_case(stem))
            && other
                .as_deref()
                .is_some_and(|other| crate::version::compare(other, version) == Some(std::cmp::Ordering::Greater))
    })
}

/// Is this winget package made for ARM processors alone, by its id ("Postman.Postman.arm64")?
pub(crate) fn for_arm_only(id: &crate::model::AppId) -> bool {
    id.source == SourceKind::Winget && id.key.to_lowercase().split('.').any(|part| part == "arm64")
    // (not shown)
}

/// Does installing this entry leave the person with a file to unpack and set up
/// themselves?
fn by_hand(app: &AppSummary) -> bool {
    use crate::asset::Format;
    let label = app.install_label.as_deref().unwrap_or("");
    [Format::Archive, Format::Binary, Format::ApkBundle].iter().any(|format| label.starts_with(format.label()))
}

/// Is this entry a Windows program (a winget package, an installer)?
fn windows_build(app: &AppSummary) -> bool {
    use crate::asset::Format;
    let label = app.install_label.as_deref().unwrap_or("");
    matches!(app.id.source, SourceKind::Winget | SourceKind::MicrosoftStore | SourceKind::Scoop)
        || [Format::Exe, Format::Msi, Format::Msix, Format::WingetPackage].iter().any(|f| label.starts_with(f.label()))
}

/// Does it install here? (Never said of one built from its makers' newest code, where this
/// is asked to put one entry before another: that one is for those who choose it.)
fn runs_here(app: &AppSummary) -> bool {
    app.install_label.as_deref() != Some(crate::catalog::NOT_HERE) && !crate::rank::from_newest_code(app)
}

/// How to say where an entry comes from when choosing between sources.
pub fn source_label(app: &AppSummary) -> String {
    match app.id.source {
        // A repository package says whose it is and which repository: "extra" alone,
        // on a tab beside "Flathub", said nothing to anyone who does not know Arch.
        SourceKind::Pacman | SourceKind::Apt | SourceKind::Dnf | SourceKind::Zypper | SourceKind::Apk => {
            let tool = match app.id.source {
                SourceKind::Pacman => "pacman", // (not shown)
                SourceKind::Apk => "apk",       // (not shown)
                SourceKind::Apt => "apt",       // (not shown)
                SourceKind::Dnf => "dnf",       // (not shown)
                _ => "zypper",                  // (not shown)
            };
            match app.origin.as_deref().map(str::trim).filter(|origin| !origin.is_empty()) {
                Some(origin) if !origin.eq_ignore_ascii_case(tool) => format!("{tool} · {origin}"),
                _ => tool.to_string(),
            }
        }
        // One of a game's regional packages says which region; one of an app's version
        // lines, which version.
        SourceKind::Winget => match regional_stem(app).and_then(|stem| app.id.key.get(stem.len() + 1..)) {
            Some(which) => format!("{} · {which}", SourceKind::Winget.label()),
            _ => SourceKind::Winget.label().to_string(),
        },
        // Several torrents of one app are told apart by the version their titles
        // give, else by where they were found.
        SourceKind::Torrent => match (torrent_version(&app.name), app.author.trim()) {
            (Some(version), _) => format!("Torrent · {version}"),
            (None, "") => "Torrent".to_string(),
            (None, site) => format!("Torrent · {site}"),
        },
        // A website, and an app fetched from its makers' website, say which: its
        // address ("netflix.com", "discord.com"), not "Web apps".
        SourceKind::Web => app.id.key.trim_start_matches("www.").to_string(),
        SourceKind::Recipe => match app.origin.as_deref().map(str::trim).filter(|origin| !origin.is_empty()) {
            Some(origin) => origin.to_string(),
            None => SourceKind::Recipe.label().to_string(),
        },
        // A repository says which: "IzzyOnDroid", "Guardian Project".
        // So does a Flatpak store: "GNOME Nightly". And an add-on for a game says its site.
        SourceKind::Repo | SourceKind::FlatpakStore | SourceKind::AddOns | SourceKind::Extensions => {
            match app.origin.as_deref().map(str::trim).filter(|origin| !origin.is_empty()) {
                Some(origin) => origin.to_string(),
                None => app.id.source.label().to_string(),
            }
        }
        other => other.label().to_string(),
    }
}

/// The version a torrent's title gives: "Audacity 2.4.2 (x64)" is 2.4.2.
fn torrent_version(title: &str) -> Option<String> {
    // Some titles join their words with dots ("VLC.Media.Player.3.0.20.x64"): the
    // version is the first run of two or more numbers among the parts.
    let number = |part: &str| {
        let part = part.strip_prefix(['v', 'V']).unwrap_or(part);
        !part.is_empty() && part.chars().all(|c| c.is_ascii_digit())
    };
    title.split(|c: char| c.is_whitespace() || matches!(c, '_' | '-' | '(' | ')' | '[' | ']')).find_map(|word| {
        let parts: Vec<&str> = word.split('.').collect();
        let start = (0..parts.len()).find(|&i| number(parts[i]) && parts.get(i + 1).is_some_and(|p| number(p)))?;
        let run: Vec<&str> = parts[start..].iter().take_while(|p| number(p)).copied().collect();
        Some(run.join(".").trim_start_matches(['v', 'V']).to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_of_a_store_somebody_added_is_no_part_of_a_projects_page() {
        let at = "https://github.com/quill/quill";
        let entry = |id: &str| {
            let mut app = AppSummary::new(AppId::parse(id).unwrap(), "Quill");
            app.homepage = at.into();
            app
        };
        let project = entry("github:quill/quill");
        assert!(same_project(&project, &entry("flathub:org.quill.Quill")));
        for theirs in ["flatpak:teapot/org.quill.Quill", "flatpak:teapot/io.github.quill.quill", "own:workshop/quill"] {
            let theirs = entry(theirs);
            assert!(!same_project(&project, &theirs) && !same_project(&theirs, &project), "{}", theirs.id);
            assert!(!surely_same(&project, &theirs) && !same_app(&project, &theirs), "{}", theirs.id);
        }
    }

    #[test]
    fn what_is_out_of_date_does_not_lead_the_same_app_as_it_is_today() {
        let mut old = app("aur:gimp", "gimp");
        old.warning = Some("Flagged out of date on the AUR".into());
        let groups = group(vec![old, app("flathub:org.gimp.GIMP", "GIMP")]);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].lead.id.to_string(), "flathub:org.gimp.GIMP");
        let mut store = app("msstore:9NBLGGH4RSD8", "Arduino IDE");
        store.author = "Arduino LLC".into();
        store.warning = Some("Out of date".into());
        let groups = group(vec![store, app("winget:ArduinoSA.IDE.stable", "Arduino IDE")]);
        assert_eq!((groups.len(), groups[0].why), (1, Why::Current));
        assert_eq!(groups[0].lead.id.to_string(), "winget:ArduinoSA.IDE.stable");
    }

    /// A maker's own torrents (see `official`) are one app, whatever each image is
    /// called, and of its entry among the makers' websites; not of a project anyone
    /// may call by its name, nor of a torrent from anywhere.
    #[test]
    fn a_makers_own_torrents_are_its_app() {
        let official = |hash: &str, image: &str| {
            let mut app = AppSummary::new(AppId::new(SourceKind::Torrent, hash), image);
            app.name = "Debian".into();
            app.author = "Debian".into();
            app.verified = true;
            app
        };
        let (netinst, live) = (official(&"a".repeat(40), "netinst"), official(&"b".repeat(40), "live"));
        let site = AppSummary::new(AppId::new(SourceKind::Recipe, "debian"), "Debian");
        let project = AppSummary::new(AppId::new(SourceKind::GitHub, "someone/debian"), "Debian");
        let anyones = AppSummary::new(AppId::new(SourceKind::Torrent, "c".repeat(40)), "Debian");
        assert!(same_app(&netinst, &live));
        assert!(same_app(&site, &netinst) && same_app(&live, &site));
        assert!(!same_app(&project, &netinst) && !same_app(&netinst, &anyones));
        let groups = group(vec![site, netinst, project, live]);
        assert_eq!(groups.len(), 2);
        assert_eq!((groups[0].lead.id.source, groups[0].others.len()), (SourceKind::Recipe, 2));
    }

    /// Heroic's project on GitHub and Flathub's Heroic are one project, by the code
    /// Flathub's entry names; another app is not, nor is the website a project names
    /// for itself anything to go by.
    #[test]
    fn a_project_and_a_catalogs_entry_for_it_are_one_project() {
        let mut project = AppSummary::new(
            AppId::new(SourceKind::GitHub, "Heroic-Games-Launcher/HeroicGamesLauncher"),
            "HeroicGamesLauncher",
        );
        project.homepage = "https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher".into();
        project.links = vec![("website", "https://heroicgameslauncher.com/".into())];
        let mut flathub = AppSummary::new(AppId::new(SourceKind::Flathub, "com.heroicgameslauncher.hgl"), "Heroic");
        flathub.homepage = "https://heroicgameslauncher.com".into();
        assert!(!same_project(&project, &flathub) && !same_app(&project, &flathub));
        flathub.links = vec![(NAMED, "https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher".into())];
        assert!(same_project(&project, &flathub) && same_project(&flathub, &project));
        let lutris = AppSummary::new(AppId::new(SourceKind::Flathub, "net.lutris.Lutris"), "Lutris");
        assert!(!same_project(&project, &lutris));
        // By Flathub's id for a GitHub project, and by the entry naming its code.
        let mut localsend = AppSummary::new(AppId::new(SourceKind::GitHub, "localsend/localsend"), "localsend");
        localsend.homepage = "https://github.com/localsend/localsend".into();
        let flathub = AppSummary::new(AppId::new(SourceKind::Flathub, "io.github.localsend.localsend"), "LocalSend");
        assert!(same_project(&localsend, &flathub));
        let mut named = AppSummary::new(AppId::new(SourceKind::Flathub, "org.localsend.localsend_app"), "Other");
        named.links = vec![("source", "https://github.com/localsend/localsend.git".into())];
        assert!(same_project(&localsend, &named));
        // Two projects are not this (that is `same_app`'s to say).
        assert!(!same_project(&localsend, &project));
    }

    /// An AUR package of a project is the project where it names its code; a
    /// downloader made for it and another program built for it, which name their own,
    /// are not.
    #[test]
    fn a_packaged_listing_of_a_project_is_the_project_and_its_parts_are_not() {
        let mut project = AppSummary::new(
            AppId::new(SourceKind::GitHub, "Heroic-Games-Launcher/HeroicGamesLauncher"),
            "HeroicGamesLauncher",
        );
        project.homepage = "https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher".into();
        project.links = vec![("website", "https://heroicgameslauncher.com".into())];
        project.popularity = Some(10_000);
        let mut bin =
            AppSummary::new(AppId::new(SourceKind::Aur, "heroic-games-launcher-bin"), "heroic-games-launcher-bin");
        bin.homepage = "https://aur.archlinux.org/packages/heroic-games-launcher-bin".into();
        // (A package that gives the makers' website says nothing of whose project it is.)
        bin.links = vec![("website", "https://heroicgameslauncher.com/".into())];
        assert!(!same_app(&project, &bin) && !surely_same(&project, &bin));
        bin.links = vec![("website", "https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher".into())];
        assert!(same_app(&project, &bin) && surely_same(&project, &bin));
        let mut gogdl = AppSummary::new(AppId::new(SourceKind::Aur, "heroic-gogdl"), "heroic-gogdl");
        gogdl.links = vec![("website", "https://github.com/Heroic-Games-Launcher/heroic-gogdl".into())];
        let mut legendary =
            AppSummary::new(AppId::new(SourceKind::Aur, "legendary-heroic-bin"), "legendary-heroic-bin");
        legendary.links = vec![("website", "https://github.com/Heroic-Games-Launcher/legendary".into())];
        for part in [&gogdl, &legendary] {
            assert!(!same_app(&project, part) && !surely_same(&project, part), "{}", part.name);
        }
        let flathub = AppSummary::new(AppId::new(SourceKind::Flathub, "com.heroicgameslauncher.hgl"), "Heroic");
        assert!(!same_app(&flathub, &gogdl) && !same_app(&flathub, &legendary));
        assert_eq!(spoken_name("HeroicGamesLauncher"), "Heroic Games Launcher");
        assert_eq!(spoken_name("yt-dlp"), "yt dlp");
        assert_eq!(spoken_name("VLC media player"), "VLC media player");
    }
    fn app(id: &str, name: &str) -> AppSummary {
        AppSummary::new(AppId::parse(id).unwrap(), name)
    }

    #[test]
    fn an_apps_page_offers_a_second_source_only_for_the_same_app() {
        let with = |id: &str, name: &str, author: &str, home: &str| {
            let mut one = app(id, name);
            one.author = author.into();
            one.homepage = home.into();
            one
        };
        // Firefox, wherever it is had: Flathub, the system's own packages, and the
        // snap its makers publish.
        let flathub = with("flathub:org.mozilla.firefox", "Firefox", "Mozilla", "https://www.mozilla.org/firefox/");
        let pacman = with("pacman:firefox", "firefox", "", "https://www.mozilla.org/firefox/");
        let mut snap = with("snap:firefox", "firefox", "Mozilla", "");
        snap.verified = true;
        assert!(surely_same(&flathub, &pacman) && surely_same(&flathub, &snap) && surely_same(&pacman, &snap));
        // VLC: the names differ in their wording, the ids end alike.
        let vlc = with("flathub:org.videolan.VLC", "VLC", "VideoLAN et al.", "https://www.videolan.org/vlc/");
        assert!(surely_same(&vlc, &with("pacman:vlc", "vlc", "", "https://www.videolan.org/vlc/")));
        assert!(surely_same(&vlc, &with("aur:vlc", "vlc", "", "https://videolan.org/vlc")));
        // Chromium is not Google Chrome, whoever asks.
        let chromium =
            with("flathub:org.chromium.Chromium", "Chromium", "The Chromium Authors", "https://www.chromium.org/");
        let chrome = with("flathub:com.google.Chrome", "Google Chrome", "Google", "https://www.google.com/chrome/");
        assert!(
            !surely_same(&chromium, &chrome) && !surely_same(&with("pacman:chromium", "chromium", "", ""), &chrome)
        );
        // Signal is one app at Flathub and in the system's packages; a snap or an AUR
        // package somebody else named "signal" is not it, and neither is its library.
        let signal = with("flathub:org.signal.Signal", "Signal", "Signal Foundation", "https://signal.org/");
        assert!(surely_same(&signal, &with("snap:signal", "signal", "Signal Foundation", "")));
        assert!(!surely_same(&signal, &with("snap:signal", "signal", "somebody", "https://example.org/signal")));
        let listed = with("appimage:Signal", "Signal", "somebody", "https://example.org/signal");
        assert!(same_app(&signal, &listed) && !surely_same(&signal, &listed));
        assert!(!surely_same(&signal, &with("aur:signal", "signal", "", "https://github.com/someone/signal")));
        assert!(!surely_same(
            &signal,
            &with("openstore:signal.somebody", "signal", "somebody", "https://open-store.io/app/x")
        ));
        // OpenStore's ids end in the maker, who is not the app.
        let client = with("flathub:com.nextcloud.desktopclient.nextcloud", "Nextcloud", "Nextcloud", "");
        let notes =
            with("openstore:notes.nextcloud", "Notes", "Nextcloud", "https://open-store.io/app/notes.nextcloud");
        assert!(!same_app(&client, &notes) && !surely_same(&client, &notes));
        assert_eq!(names(&notes), ["notes"]);
        assert_eq!(names(&with("openstore:com.nextcloud.notes", "Notes", "", "")), ["notes"]);
        // Nor is what a stranger there writes as the maker a proof of being the website's own.
        let site = with("web:reddit.com", "Reddit", "", "https://reddit.com");
        let by = |id: &str| made_by_site(&with(id, "Reddit", "Reddit", ""), &site);
        assert!(by("winget:Reddit.Reddit") && !by("openstore:reddit.somebody"));
        assert!(!surely_same(
            &signal,
            &with("pacman:signal-cli", "signal-cli", "", "https://github.com/AsamK/signal-cli")
        ));
        // One code host is everybody's: the project decides, not the host.
        let hx = with("aur:helix-git", "helix", "", "https://github.com/helix-editor/helix");
        assert!(surely_same(&hx, &with("pacman:helix", "helix", "", "https://github.com/helix-editor/helix/")));
        assert!(!surely_same(&hx, &with("flathub:io.example.Helix", "Helix", "", "https://github.com/other/helix")));
    }

    #[test]
    fn a_torrent_of_an_app_on_evidence_is_one_more_source_of_it_and_never_leads() {
        let mut vlc = app("flathub:org.videolan.VLC", "VLC");
        vlc.install_label = Some("Flathub app".into());
        vlc.installed_size = Some(80_000_000);
        // The torrent with most people stands first among the results, yet the card is
        // led by the store's own entry. Its size could be VLC's: it is one more source.
        let mut torrent = app("torrent:abc", "VLC.Media.Player.3.0.20.x64 [VideoLAN]");
        torrent.space = Some(45_000_000);
        // By its name alone, another is a result of its own (see `torrent_match`).
        let another = app("torrent:def", "vlc media player v3.0.21 Linux");
        let skins = app("torrent:ghi", "VLC skins pack 2024");
        let own = app("own:workshop/vlc", "VLC");
        let groups = group(vec![torrent, vlc.clone(), another, skins, own]);
        let ids = |g: &Group| g.members().map(|m| m.id.to_string()).collect::<Vec<_>>();
        assert_eq!(groups.len(), 4, "{:?}", groups.iter().map(ids).collect::<Vec<_>>());
        assert_eq!(groups[0].lead.id, vlc.id);
        assert_eq!(ids(&groups[0]), ["flathub:org.videolan.VLC", "torrent:abc"]);
        // Something else with the name in it, and one's own list, stand by themselves.
        assert_eq!(ids(&groups[1]), ["torrent:def"]);
        assert_eq!(ids(&groups[2]), ["torrent:ghi"]);
        assert_eq!(ids(&groups[3]), ["own:workshop/vlc"]);
        // What a title calls the app.
        assert_eq!(torrent_stem("Blender 4.2 Linux x64"), "blender");
        assert_eq!(torrent_stem("GIMP_Portable_2.10"), "gimp");
        assert_eq!(torrent_stem("2048 the game"), "");
        // Told apart on the card by their versions, else by where they were found.
        assert_eq!(source_label(&groups[0].others[0]), "Torrent · 3.0.20");
        let mut archive = app("torrent:jkl", "VLC for old Macs");
        archive.author = "Internet Archive".into();
        assert_eq!(source_label(&archive), "Torrent · Internet Archive");
        // A plugin for Neovim, much starred, is not Neovim: its name is "lazy.nvim".
        let neovim = app("flathub:io.neovim.nvim", "Neovim");
        let mut lazy = app("github:folke/lazy.nvim", "lazy.nvim");
        lazy.popularity = Some(16_000);
        assert_eq!(group(vec![neovim, lazy]).len(), 2);
    }

    #[test]
    fn a_game_is_one_game_at_both_stores_whichever_printing_each_sells() {
        let same = |steam: &str, gog: &str| same_app(&app("steam:1", steam), &app("gog:2", gog));
        assert!(same("Cyberpunk 2077", "Cyberpunk 2077"));
        assert!(same("The Witcher® 3: Wild Hunt", "The Witcher 3: Wild Hunt - Game of the Year Edition"));
        assert!(same("The Witcher 3: Wild Hunt", "The Witcher 3: Wild Hunt - Complete Edition"));
        assert!(same("Baldur's Gate 3", "Baldur’s Gate 3"));
        assert!(same("Divinity: Original Sin 2 - Definitive Edition", "Divinity: Original Sin 2"));
        assert!(same("Mafia (2002)", "Mafia"));
        assert!(same("Disco Elysium - The Final Cut", "Disco Elysium - The Final Cut"));
        // Another game, however alike the names: a sequel, extra content, a word
        // that only ends like an edition.
        assert!(!same("Hades", "Hades II"));
        assert!(!same("Cyberpunk 2077", "Cyberpunk 2077: Phantom Liberty"));
        assert!(!same("The Witcher 3: Wild Hunt", "The Witcher 3: Wild Hunt - Blood and Wine"));
        assert!(!same("Mafia", "Mafia II: Definitive Edition"));
        assert!(!same("Incomplete", "In"));
        assert!(!same("Complete", "Definitive Edition"));
        // Only between the two game stores: an app elsewhere keeps its whole name.
        assert!(!same_app(&app("flathub:org.x.Paint", "Krita Gold Edition"), &app("snap:kr", "Krita")));
    }

    #[test]
    fn what_was_found_to_be_one_app_can_be_kept_and_taken_back() {
        let member = |id: &str, label: &str| Member { id: id.into(), label: label.into(), named_by: Vec::new() };
        let kept = vec![member("steam:77001", "Steam"), member("flathub:org.example.Kept", "Flathub")];
        restore(vec![kept.clone(), vec![member("steam:77002", "Steam")]]);
        assert_eq!(sources_of("STEAM:77001"), kept, "by any member, in any case");
        assert!(sources_of("steam:77002").is_empty(), "one source alone is nothing to keep");
        assert!(known().contains(&kept));
        // What is known this run is not joined to or overwritten by what was kept.
        restore(vec![vec![member("steam:77001", "Steam"), member("gog:9", "GOG")]]);
        assert_eq!(sources_of("steam:77001"), kept);
        assert!(sources_of("gog:9").is_empty());
    }

    #[test]
    fn a_game_at_a_game_store_is_not_a_program_of_the_same_name() {
        let mut game = app("steam:3", "Audacity");
        game.categories = vec!["games"];
        let mut editor = app("winget:Audacity.Audacity", "Audacity");
        editor.categories = vec!["music"];
        assert!(!same_app(&game, &editor), "a game and a sound editor");
        assert!(!same_app(&editor, &game));
        // Steam's copy of a program is filed as that program, and is the same app.
        let mut blender = app("steam:365670", "Blender");
        blender.categories = vec!["graphics"];
        let mut theirs = app("winget:BlenderFoundation.Blender", "Blender");
        theirs.categories = vec!["graphics"];
        assert!(same_app(&blender, &theirs));
        // And a game filed as a game elsewhere too, or not filed at all, still goes by name.
        let mut flathub = app("flathub:com.example.Audacity", "Audacity");
        flathub.categories = vec!["games"];
        assert!(same_app(&game, &flathub));
        // Where the other says nothing of its kind, its makers tell: a search at Steam
        // files most games as nothing, and "Everything" was led by a game of that name.
        let mut game = app("steam:3", "Audacity");
        game.author = "Catastrophe Games".into();
        assert!(!same_app(&game, &app("winget:Some.Audacity", "Audacity")));
        assert!(same_app(&game, &app("winget:CatastropheGames.Audacity", "Audacity")));
        let rust = app("steam:252490", "Rust");
        assert!(!same_app(&rust, &app("pacman:rust", "rust")));
        // What Steam says is a program goes by its name, as anywhere else.
        let mut program = app("steam:9301", "Wallpaper");
        program.beside = Some(crate::model::Beside::Program);
        assert!(same_app(&program, &app("winget:Some.Wallpaper", "Wallpaper")));
        // One listing that says it is a game speaks for a package that says nothing.
        let mut flathub = app("flathub:org.openttd.OpenTTD", "OpenTTD");
        flathub.categories = vec!["games"];
        let all = vec![flathub, app("pacman:openttd", "openttd"), app("steam:1536610", "OpenTTD")];
        assert_eq!(group(all).len(), 1);
    }

    #[test]
    fn epics_games_are_told_apart_and_joined_as_the_other_shops_are() {
        let editor = app("flathub:org.audacityteam.Audacity", "Audacity");
        for shop in ["steam:3", "gog:3", "epic:0a1b", "amazon:0a1b2c3d-0a1b-0a1b-0a1b-0a1b2c3d4e5f"] {
            assert!(!same_app(&app(shop, "Audacity"), &editor), "{shop}: a game and a sound editor");
        }
        assert!(same_app(&app("epic:0a1b", "Tall Tale"), &app("steam:77", "Tall Tale")));
        assert!(same_app(&app("epic:0a1b", "Tall Tale"), &app("gog:78", "Tall Tale - Gold Edition")));
        assert!(!same_app(&app("epic:0a1b", "Tall Tale"), &app("steam:79", "Tall Tale 2")));
        // Epic's own code word for a game is not its name.
        let mut other = app("flathub:com.example.Ginger", "Ginger");
        other.categories = vec!["games"];
        assert!(!same_app(&app("epic:ginger", "Night Harbor"), &other));
    }

    #[test]
    fn what_was_found_to_be_one_thing_is_kept_for_every_page() {
        let (steam, gog) = (app("steam:9101", "Tall Tale"), app("gog:9102", "Tall Tale - Gold Edition"));
        assert!(sources_of("steam:9101").is_empty());
        // A search groups them, and they are known from then on, by either id.
        group(vec![steam.clone(), gog.clone()]);
        let ids = |id: &str| sources_of(id).into_iter().map(|member| member.id).collect::<Vec<_>>();
        assert_eq!(ids("STEAM:9101"), ["steam:9101", "gog:9102"]);
        assert_eq!(ids("gog:9102"), ["steam:9101", "gog:9102"]);
        // A page finds a third source later: it joins the two, and nothing is lost
        // by a search that finds only one of them since.
        remember([&gog, &app("flathub:org.tall.Tale", "Tall Tale")]);
        group(vec![steam]);
        assert_eq!(ids("steam:9101"), ["gog:9102", "steam:9101", "flathub:org.tall.Tale"]);
        // One alone is nothing to remember.
        remember([&app("steam:9109", "Alone")]);
        assert!(sources_of("steam:9109").is_empty());
    }

    #[test]
    fn how_a_game_is_driven_is_known_at_every_shop_that_sells_it() {
        use crate::model::Fit;
        let mut steam = app("steam:9201", "Night Drive");
        let gog = app("gog:9202", "Night Drive");
        let other = app("gog:9203", "Paper Ledger");
        // Before the two are known to be one, GOG's copy says nothing of controllers.
        assert_eq!(gog.fit_for_tv(), Fit::NotChecked);
        steam.controls.gamepad = true;
        remember([&steam, &gog]);
        // Steam says a controller drives it: so it does the copy from GOG.
        assert_eq!((steam.fit_for_tv(), gog.fit_for_tv()), (Fit::TvWorkable, Fit::TvWorkable));
        // A shorter listing of the Steam copy (a search result) does not take it back.
        assert_eq!(app("steam:9201", "Night Drive").fit_for_tv(), Fit::TvWorkable);
        // Something else from the same shop is as it was.
        assert_eq!(other.fit_for_tv(), Fit::NotChecked);
        // Found to be one only after its page was read: it catches up.
        let (mut made, copy) = (app("steam:9204", "Sofa Quiz"), app("gog:9205", "Sofa Quiz"));
        made.controls.remote = true;
        assert_eq!(made.fit_for_tv(), Fit::TvReady);
        assert_eq!(copy.fit_for_tv(), Fit::NotChecked);
        remember([&copy, &made]);
        assert_eq!(copy.fit_for_tv(), Fit::TvReady);
    }

    #[test]
    fn what_one_source_says_of_phones_holds_for_the_other_copies() {
        use crate::{model::Fit, platform::FormFactor::Mobile};
        let (mut made, copy) = (app("flathub:org.example.Pocket", "Pocket"), app("apt:pocket-notes", "Pocket"));
        made.controls.touch = true;
        assert_eq!(copy.fit(Mobile), None);
        remember([&made, &copy]);
        assert_eq!(copy.fit(Mobile), Some(Fit::Phone));
        // Tested on a phone under its Flathub id: so was the copy no list names.
        let (tried, copy) = (app("flathub:app.briar.gtk", "Briar"), app("apt:some-briar", "Briar"));
        assert_eq!(copy.fit(Mobile), None);
        remember([&tried, &copy]);
        assert_eq!(copy.fit(Mobile), Some(Fit::WorksOnPhones));
    }

    #[test]
    fn a_new_entry_must_agree_with_every_member_of_a_group() {
        // A (Flathub "Bar", id ending "Foo") and B (winget "Bar") are one app. C (a snap
        // called "Foo") shares a name with A only: it does not join through A.
        let a = app("flathub:org.app.Foo", "Bar");
        let b = app("winget:Someone.Bar", "Bar");
        let c = app("snap:foo", "Foo");
        let groups = group(vec![a, b, c]);
        assert_eq!(groups.len(), 2, "{:?}", groups.iter().map(|g| g.members().count()).collect::<Vec<_>>());
    }

    #[test]
    fn a_game_published_once_per_region_is_one_result() {
        let regions = ["EUW", "NA", "JP", "KR", "BR", "TR"];
        let apps: Vec<AppSummary> = regions
            .iter()
            .map(|r| app(&format!("winget:RiotGames.LeagueOfLegends.{r}"), "League of Legends"))
            .collect();
        let groups = group(apps);
        assert_eq!(groups.len(), 1, "six regional packages, one game");
        assert_eq!(source_label(&groups[0].others[0]), format!("{} · NA", SourceKind::Winget.label()));
        // A version line is one app too: GIMP and GIMP 3.
        let gimp = group(vec![
            app("winget:GIMP.GIMP", "GIMP"),
            app("winget:GIMP.GIMP.3", "GIMP"),
            app("winget:GIMP.GIMP.2", "GIMP"),
        ]);
        assert_eq!(gimp.len(), 1);
        // A channel is not a region: Firefox's ESR is its own thing.
        assert_eq!(
            group(vec![app("winget:Mozilla.Firefox", "Firefox"), app("winget:Mozilla.Firefox.ESR", "Firefox ESR")])
                .len(),
            2
        );
    }

    #[test]
    fn a_windows_build_does_not_lead_where_the_app_is_made_for_this_system() {
        let mut windows = app("winget:GIMP.GIMP", "GIMP");
        windows.install_label = Some("winget package".into());
        let mut flathub = app("flathub:org.gimp.GIMP", "GIMP");
        flathub.install_label = Some("Flathub app".into());
        let groups = group_on(vec![windows, flathub], false);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].lead.id.to_string(), "flathub:org.gimp.GIMP");
        assert_eq!(groups[0].why, Why::Native);
    }

    /// Nor does an Android app on a Linux that runs it through Teacake. On a phone it is
    /// the one at home.
    #[test]
    fn an_android_app_gives_way_on_linux_and_not_on_a_phone() {
        let found = || {
            let mut flathub = app("flathub:org.example.Mines", "Example Mines");
            flathub.install_label = Some("Flathub app".into());
            vec![app("fdroid:org.example.mines", "Example Mines"), flathub]
        };
        let mut linux = crate::platform::Platform::preset("linux-x64-arch").unwrap();
        linux.linux.as_mut().unwrap().android = true;
        let groups = group_for(found(), &linux);
        assert_eq!(groups.len(), 1);
        assert_eq!((groups[0].lead.id.source, groups[0].why), (SourceKind::Flathub, Why::NotAndroid));
        // The same of a project whose file for here is an APK.
        let mut project = found();
        project[0] = app("github:harbor/harbor", "Harbor");
        project[0].install_label = Some("APK · Universal".into());
        project[1] = app("flathub:io.github.harbor.harbor", "Harbor");
        project[1].install_label = Some("Flathub app".into());
        let groups = group_for(project, &linux);
        assert_eq!((groups[0].lead.id.source, groups[0].why), (SourceKind::Flathub, Why::NotAndroid));
        // One that carries a warning still stands before it.
        let mut warned = found();
        warned[1].warning = Some("Out of date".into());
        warned.reverse();
        assert_eq!(group_for(warned, &linux)[0].lead.id.source, SourceKind::Flathub);
        // Nor does it stand before a build for Linux that is only a file to unpack.
        for turned in [false, true] {
            let mut archive = app("github:TeamNewPipe/NewPipe", "NewPipe");
            archive.install_label = Some("Portable archive · x86_64".into());
            let mut both = vec![app("fdroid:org.schabi.newpipe", "NewPipe"), archive];
            if turned {
                both.reverse();
            }
            assert_eq!(group_for(both, &linux)[0].lead.id.source, SourceKind::GitHub, "{turned}");
        }
        let project =
            || vec![app("fdroid:org.schabi.newpipe", "NewPipe"), app("github:TeamNewPipe/NewPipe", "NewPipe")];
        let phone = crate::platform::Platform::preset("android-arm64").unwrap();
        for groups in [group_for(project(), &phone), group_on(project(), false)] {
            assert_eq!((groups.len(), groups[0].lead.id.source), (1, SourceKind::FDroid));
        }
    }

    /// On Windows a Windows build is made for the system, and the Microsoft Store's
    /// entry of the app is no more so.
    #[test]
    fn on_windows_a_windows_build_is_not_led_for_being_one() {
        let mut windows = app("winget:GIMP.GIMP", "GIMP");
        windows.install_label = Some("winget package".into());
        let mut store = app("msstore:9PNSJCLXDZ0V", "GIMP");
        store.install_label = Some("Microsoft Store".into());
        assert_ne!(group_on(vec![windows.clone(), store], true)[0].why, Why::Native);
        let mut flathub = app("flathub:org.gimp.GIMP", "GIMP");
        flathub.install_label = Some("Flathub app".into());
        assert_eq!(group_on(vec![windows, flathub], false)[0].why, Why::Native);
    }

    #[test]
    fn the_reason_is_that_of_the_source_that_leads() {
        use crate::safety::BestBecause;
        let mut project = app("github:harbor/harbor", "Harbor");
        project.homepage = "https://github.com/harbor/harbor".into();
        let mut brew = app("brew:harbor", "Harbor");
        brew.links = vec![("source", "https://github.com/harbor/harbor".into())];
        let mut groups = group_on(vec![project, brew], false);
        assert_eq!((groups.len(), groups[0].why), (1, Why::Safer));
        groups[0].lead_with(0, BestBecause::Merit, false);
        assert_eq!((groups[0].lead.id.to_string().as_str(), groups[0].why), ("github:harbor/harbor", Why::Makers));
        groups[0].lead_with(0, BestBecause::Installed, false);
        assert_eq!((groups[0].lead.id.to_string().as_str(), groups[0].why), ("brew:harbor", Why::Installed));
        groups[0].lead_with(7, BestBecause::Merit, false);
        assert_eq!(groups[0].why, Why::Installed, "there is no such entry");
    }

    #[test]
    fn a_game_to_have_leads_the_same_game_played_in_a_browser() {
        use crate::safety::{best_here_on, Candidate};
        let game = |kind: SourceKind, key: &str| {
            let mut app = AppSummary::new(AppId::new(kind, key), "Copper Tides");
            app.categories = vec!["games"];
            app
        };
        let cloud = game(SourceKind::XboxCloud, "9AAAAAAAAAA1");
        let groups = group(vec![cloud.clone(), game(SourceKind::Steam, "4000")]);
        assert_eq!(groups.len(), 1);
        assert_eq!((groups[0].lead.id.source, groups[0].why), (SourceKind::Steam, Why::ToHave));
        // Nor is it the best here, whatever is said of each: an app asks this of every group.
        let steam = Candidate { kind: Some(SourceKind::Steam), price: "$19.99".into(), ..Default::default() };
        let streamed = Candidate {
            kind: Some(SourceKind::XboxCloud),
            price: "Included with Xbox Game Pass".into(),
            ..Default::default()
        };
        for lowest_price in [false, true] {
            let best = best_here_on(&[steam.clone(), streamed.clone()], lowest_price, false).unwrap();
            assert_eq!(best.0, 0, "{lowest_price}");
        }
        // Alone, or beside a torrent, it is what there is.
        assert_eq!(group(vec![cloud])[0].why, Why::Ranked);
    }

    /// Microsoft's own number says it, though its page for playing is no page of the maker's.
    #[test]
    fn a_game_in_microsofts_store_and_in_its_cloud_is_one() {
        let game = |kind: SourceKind, key: &str| {
            let mut app = AppSummary::new(AppId::new(kind, key), "Copper Tides");
            app.author = "Lamplight Works".into();
            app.categories = vec!["games"];
            app
        };
        let mut cloud = game(SourceKind::XboxCloud, "9AAAAAAAAAA1");
        // (A search there says no maker.)
        cloud.author = String::new();
        cloud.homepage = "https://www.xbox.com/play/games/copper-tides/9AAAAAAAAAA1".into();
        let groups = group_on(vec![cloud.clone(), game(SourceKind::MicrosoftStore, "9AAAAAAAAAA1")], true);
        assert_eq!((groups.len(), groups[0].lead.id.source), (1, SourceKind::MicrosoftStore));
        // Another number of the same makers' and the same name: by its makers, then.
        assert_eq!(group_on(vec![cloud, game(SourceKind::MicrosoftStore, "9AAAAAAAAAA7")], true).len(), 1);
    }

    #[test]
    fn a_launchers_game_is_the_one_of_its_number_at_steam_and_no_other_of_its_name() {
        crate::launchers::note_at_steam("ea-app/tide-of-old", "1693980");
        let game = |kind: SourceKind, key: &str| AppSummary::new(AppId::new(kind, key), "Tide of Old");
        let launcher = game(SourceKind::Launchers, "ea-app/tide-of-old");
        assert!(!same_app(&launcher, &game(SourceKind::Steam, "17470")));
        assert!(same_app(&game(SourceKind::Steam, "1693980"), &launcher));
        assert!(same_app(&launcher, &game(SourceKind::Epic, "tide")), "by its name elsewhere");
    }

    /// Debian's Firefox is `firefox-esr`, which no comparing of names joins to
    /// winget's "Mozilla Firefox": the list of what everyone expects says it is.
    #[test]
    fn a_distributions_package_under_another_name_leads_the_windows_build() {
        let mut windows = app("winget:Mozilla.Firefox", "Mozilla Firefox");
        windows.install_label = Some("winget package".into());
        let mut apt = app("apt:firefox-esr", "firefox-esr");
        apt.install_label = Some("apt package".into());
        let groups = group_on(vec![windows, apt], false);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].lead.id.to_string(), "apt:firefox-esr");
        assert_eq!(groups[0].why, Why::Native);
    }

    #[test]
    fn an_entry_goes_with_the_one_of_a_projects_apps_it_is_named_like() {
        let program = |word: &str, name: &str| {
            let mut app = AppSummary::new(AppId::new(SourceKind::GitHub, format!("ann/lamps#{word}")), name);
            app.homepage = "https://github.com/ann/lamps".into();
            app
        };
        let entry = |source: SourceKind, key: &str, name: &str| {
            let mut app = AppSummary::new(AppId::new(source, key), name);
            app.homepage = "https://github.com/ann/lamps".into();
            app
        };
        let apps = vec![
            program("desktop", "Lamps Desktop"),
            program("wall", "Lamps Wall"),
            program("cli", "Lamps CLI"),
            entry(SourceKind::Flathub, "example.ann.Wall", "Lamps Wall"),
            entry(SourceKind::Winget, "Ann.Lamps", "Lamps"),
            entry(SourceKind::Pacman, "lamps-cli", "lamps-cli"),
        ];
        let mut found: Vec<Vec<String>> = group(apps)
            .iter()
            .map(|group| {
                let mut ids: Vec<String> = group.members().map(|app| app.id.to_string()).collect();
                ids.sort();
                ids
            })
            .collect();
        found.sort();
        let one = [
            ["github:ann/lamps#cli", "pacman:lamps-cli"],
            ["flathub:example.ann.Wall", "github:ann/lamps#wall"],
            ["github:ann/lamps#desktop", "winget:Ann.Lamps"],
        ];
        let mut one: Vec<Vec<String>> = one.iter().map(|ids| ids.iter().map(|id| id.to_string()).collect()).collect();
        one.sort();
        assert_eq!(found, one);
    }

    #[test]
    fn one_app_from_several_catalogs_is_one_result() {
        let found = vec![
            app("apt:vlc", "vlc"),
            app("flathub:org.videolan.VLC", "VLC"),
            app("snap:vlc", "VLC"),
            app("winget:VideoLAN.VLC", "VLC media player"),
            app("flathub:org.videolan.VLC.Plugin.bdj", "BDJ plugin"),
            app("apt:vlc-plugin-qt", "vlc-plugin-qt"),
        ];
        let groups = group(found);
        assert_eq!(groups.len(), 3, "the plugins are their own things");
        // The one that does most to keep the person safe leads (Flathub reviews it and
        // keeps it in a sandbox), whichever came first; the rest keep their places.
        assert_eq!(groups[0].lead.id.to_string(), "flathub:org.videolan.VLC");
        assert_eq!(groups[0].why, Why::Safer);
        let others: Vec<String> = groups[0].others.iter().map(|a| a.id.to_string()).collect();
        assert_eq!(others, ["apt:vlc", "snap:vlc", "winget:VideoLAN.VLC"]);
    }

    #[test]
    fn a_file_to_set_up_by_hand_gives_way_to_a_proper_install() {
        let labelled = |id: &str, name: &str, label: &str| {
            let mut entry = app(id, name);
            entry.install_label = Some(label.to_string());
            if entry.id.source == SourceKind::GitHub {
                entry.homepage = format!("https://github.com/{}", entry.id.key);
            }
            entry
        };
        let zip = labelled("github:jellyfin/jellyfin-desktop", "jellyfin-desktop", "Portable archive · x86_64");
        let mut flatpak = labelled("flathub:org.jellyfin.JellyfinDesktop", "Jellyfin Desktop", "Flatpak");
        flatpak.links = vec![("source", "https://github.com/jellyfin/jellyfin-desktop".into())];
        let groups = group(vec![zip.clone(), flatpak.clone()]);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].lead.id.to_string(), "flathub:org.jellyfin.JellyfinDesktop");
        assert_eq!(groups[0].others[0].id.to_string(), "github:jellyfin/jellyfin-desktop");
        assert_eq!(groups[0].why, Why::Easier, "and why it leads is kept");
        // Not for one that does not run here, and not when the first entry installs itself.
        let mut elsewhere = flatpak.clone();
        elsewhere.install_label = Some(crate::catalog::NOT_HERE.to_string());
        assert_eq!(group(vec![zip, elsewhere])[0].lead.id.to_string(), "github:jellyfin/jellyfin-desktop");
        // An AppImage installs itself too; Flathub's still leads, for what it does to
        // keep the person safe.
        let appimage = labelled("github:jellyfin/jellyfin-desktop", "jellyfin-desktop", "AppImage · x86_64");
        let ranked = group(vec![appimage, flatpak]);
        assert_eq!(ranked[0].lead.id.to_string(), "flathub:org.jellyfin.JellyfinDesktop");
        assert_eq!(ranked[0].why, Why::Safer);
    }

    #[test]
    fn what_the_stores_own_lists_call_one_app_is_one_result_whatever_its_names() {
        let aur = app("aur:heroic-games-launcher-bin", "heroic-games-launcher-bin");
        let flathub = app("flathub:com.heroicgameslauncher.hgl", "Heroic");
        assert!(same_app(&aur, &flathub), "the list of ways to use Epic Games names both as Heroic");
        let groups = group(vec![flathub, aur, app("aur:rare", "rare")]);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].others.len(), 1);
        // Two apps of one service that are not the same app stay two.
        assert!(!same_app(&app("aur:rare", "rare"), &app("flathub:com.heroicgameslauncher.hgl", "Heroic")));
    }

    #[test]
    fn a_repositorys_bin_package_is_the_app_it_packages() {
        // CachyOS's "brave-bin" and Flathub's Brave.
        let bin = app("pacman:brave-bin", "brave-bin");
        assert!(same_app(&bin, &app("flathub:com.brave.Browser", "Brave")));
        // Its newest code as well, which is never what the app is installed from first.
        let mut git = app("pacman:brave-git", "brave-git");
        git.popularity = Some(9_000);
        let mut brave = app("github:brave/brave-browser", "Brave");
        brave.homepage = "https://github.com/brave/brave-browser".into();
        git.links = vec![("source", brave.homepage.clone())];
        let groups = group_on(vec![git, brave], false);
        assert_eq!(groups.len(), 1);
    }

    /// A package of the AUR as its search gives it: name, home page, description, packager, votes.
    fn aur(name: &str, home: &str, says: &str, packager: &str, votes: u64) -> AppSummary {
        let mut one = app(&format!("aur:{name}"), name);
        one.homepage = format!("https://aur.archlinux.org/packages/{name}");
        one.links = vec![("website", home.to_string())];
        one.summary = says.into();
        one.author = packager.into();
        one.popularity = Some(votes);
        one
    }

    fn ids(group: &Group) -> Vec<String> {
        group.members().map(|member| member.id.to_string()).collect()
    }

    /// As the AUR and GitHub had it on 2026-12-29, when Andrew saw four apps.
    fn wowup() -> Vec<AppSummary> {
        let (plain, cf) = ("https://github.com/WowUp/WowUp", "https://github.com/WowUp/WowUp.CF");
        let mut old = aur("wowup-bin", plain, "WowUp the World of Warcraft addon updater", "Gigas002", 4);
        old.warning = Some("Flagged out of date on the AUR".into());
        let mut most = aur(
            "wowup-cf-bin",
            cf,
            "WowUp the World of Warcraft addon updater (with CurseForge support)",
            "Gigas002",
            6,
        );
        most.momentum = Some(0.02);
        vec![
            most,
            aur("wowup", plain, "World of Warcraft addon updater", "cyano", 8),
            aur("wowup-cf", plain, "World of Warcraft addon updater", "cyano", 8),
            old,
            aur("wowup-native", plain, "World of Warcraft addon updater (system Electron)", "cyano", 1),
            aur("wowup-cf-beta-bin", cf, "WowUp the World of Warcraft addon updater - Beta version", "Edu4rdSHL", 1),
        ]
    }

    #[test]
    fn wowups_packages_are_one_app_that_says_which_is_which() {
        let groups = group_on(wowup(), false);
        assert_eq!(groups.len(), 1, "{groups:?}");
        // The app itself first, then its editions; what is out of date and the test
        // version last.
        let order = ["wowup", "wowup-cf-bin", "wowup-native", "wowup-cf", "wowup-bin", "wowup-cf-beta-bin"];
        let mut found = ids(&groups[0]);
        assert_eq!(found[0], "aur:wowup");
        assert_eq!(found[1], "aur:wowup-cf-bin", "the edition more people use");
        assert_eq!(found[4..], ["aur:wowup-bin", "aur:wowup-cf-beta-bin"]);
        found.sort();
        let mut all = order.map(|name| format!("aur:{name}"));
        all.sort();
        assert_eq!(found, all);
        // What each is called on the app's page.
        let labels: std::collections::HashMap<String, String> =
            sources_of("aur:wowup-cf").into_iter().map(|member| (member.id, member.label)).collect();
        for (name, label) in [
            ("wowup", "AUR"),
            ("wowup-bin", "AUR · prebuilt"),
            ("wowup-native", "AUR · system Electron"),
            ("wowup-cf", "AUR · CurseForge"),
            ("wowup-cf-bin", "AUR · CurseForge · prebuilt"),
            ("wowup-cf-beta-bin", "AUR · CurseForge beta · prebuilt"),
        ] {
            assert_eq!(labels[&format!("aur:{name}")], label);
        }
        // What is kept for the next run says none of it: it is worked out as it is read.
        let kept = known().into_iter().flatten().find(|member| member.id == "aur:wowup-cf-bin").unwrap();
        assert_eq!(kept.label, "AUR");
        // Its makers' two projects are the same app too, and both editions at winget.
        for (one, other) in [
            ("github:WowUp/WowUp", "github:WowUp/WowUp.CF"),
            ("github:WowUp/WowUp.CF", "aur:wowup"),
            ("winget:WowUp.Wowup", "winget:WowUp.CF"),
            ("winget:WowUp.Wowup", "winget:WowUp.Wowup.Beta"),
        ] {
            assert!(same_app(&app(one, "WowUp"), &app(other, "WowUp")), "{one} {other}");
        }
    }

    #[test]
    fn an_app_packaged_in_several_ways_is_one_app() {
        // The website of one is named like the other's project, and they say the same of it.
        let site = aur("freetube", "https://freetubeapp.io", "An open source desktop YouTube player", "a", 98);
        let code = "https://github.com/FreeTubeApp/FreeTube";
        let bin = aur("freetube-bin", code, "A desktop YouTube player built with privacy in mind", "b", 234);
        let git = aur("freetube-git", "https://freetubeapp.io", "Newest FreeTube", "c", 22);
        let groups = group_on(vec![git.clone(), site.clone(), bin.clone()], false);
        assert_eq!(
            groups.iter().map(ids).collect::<Vec<_>>(),
            [["aur:freetube-bin", "aur:freetube", "aur:freetube-git"]]
        );
        // Whichever is asked about first, and where the one that says least has most votes.
        let quill = |votes: [u64; 3]| {
            vec![
                aur("quill-git", "https://quillapp.example", "Newest Quill", "c", votes[2]),
                aur("quill-bin", "https://github.com/QuillApp/Quill", "A pen for long letters", "b", votes[1]),
                aur("quill", "https://quillapp.example", "Writes long letters", "a", votes[0]),
            ]
        };
        let mut flathub = app("flathub:example.quillapp.Quill", "Quill");
        flathub.homepage = "https://quillapp.example".into();
        for votes in [[3, 70, 900], [98, 234, 22], [900, 3, 70]] {
            for turn in 0..4 {
                let mut all = quill(votes);
                all.push(flathub.clone());
                all.rotate_left(turn);
                let groups = group_on(all, false);
                assert_eq!(groups.len(), 1, "{votes:?} {turn} {groups:?}");
            }
        }
        // The same packager, or the same description, is enough as well.
        let one = |home: &str, says: &str, who: &str| aur("lumen", home, says, who, 1);
        let two = |home: &str, says: &str, who: &str| aur("lumen-bin", home, says, who, 1);
        let (here, there) = ("https://lumen.example", "https://github.com/ada/light");
        assert!(same_app(&one(here, "Lights", "ada"), &two(there, "A lamp", "ada")));
        assert!(same_app(&one(here, "Dims the lights", "ada"), &two(there, "dims the lights", "bo")));
        assert!(
            !same_app(&one(here, "Dims the lights", NOBODY), &two(there, "A lamp", NOBODY)),
            "nobody is no packager"
        );
        // One that is the same as either of two that are not one app goes with the one more
        // people use, whichever a search found first.
        let three = [
            aur("ember", "https://ember.example", "Warms the hearth", "ada", 50),
            aur("ember-bin", "https://cinder.example", "Rakes the cold ashes", "bo", 10),
            aur("ember-git", "https://ash.example", "Rakes the cold ashes", "ada", 1),
        ];
        for turn in 0..3 {
            for backwards in [false, true] {
                let mut all = three.to_vec();
                all.rotate_left(turn);
                if backwards {
                    all.reverse();
                }
                let mut found: Vec<Vec<String>> = group_on(all, false).iter().map(ids).collect();
                found.sort_by_key(|group| std::cmp::Reverse(group.len()));
                assert_eq!(found, [vec!["aur:ember", "aur:ember-git"], vec!["aur:ember-bin"]], "{turn} {backwards}");
            }
        }
        // So does the page of one of them, which asks for the others by name.
        let with = |at: usize| -> Vec<String> {
            let others = three.iter().filter(|one| one.id != three[at].id).cloned().collect();
            packages_with(&three[at], others).iter().map(|one| one.id.to_string()).collect()
        };
        assert_eq!((with(0), with(2)), (vec!["aur:ember-git".to_string()], vec!["aur:ember".to_string()]));
        // Two names that differ by more than how they are packaged are two apps.
        assert!(!same_app(&aur("lumen", here, "Lights", "ada", 1), &aur("lumen-cli", here, "Lights", "ada", 1)));
    }

    #[test]
    fn two_programs_of_one_name_in_the_aur_stay_two() {
        // As the AUR has them: a library and a remote desktop; a shell and a system setup.
        let library = aur(
            "parsec",
            "https://github.com/ICLDisco/parsec",
            "Generic framework for architecture aware scheduling and management",
            "a",
            1,
        );
        let desktop = aur(
            "parsec-bin",
            "https://parsec.app",
            "Remotely connect to a gaming pc for a low latency remote computing experience",
            "b",
            200,
        );
        assert_eq!(group_on(vec![desktop, library], false).len(), 2);
        let setup = aur("oh", "https://github.com/otechdo/oh", "A archlinux setup and manager", "a", 1);
        let shell =
            aur("oh-git", "https://github.com/michaelmacinnis/oh", "A surprisingly powerful Unix shell.", "b", 1);
        assert_eq!(group_on(vec![setup, shell], false).len(), 2);
        // One of an address made to look like the makers'.
        let real = aur("skylark-ide", "https://skylark.example/", "A development platform", "a", 90);
        let look = aur("skylark-ide-bin", "https://official-skylark.example", "Skylark development IDE", "b", 90);
        assert_eq!(group_on(vec![real, look], false).len(), 2);
        // A website and a project: a word in common is not enough where neither is named like
        // the other, nor is the app's own name where they are.
        let two = |code: &str, one: &str, other: &str| {
            same_app(&aur("dims", "https://lumen.example", one, "a", 1), &aur("dims-bin", code, other, "b", 1))
        };
        let (pictures, desk) = ("A viewer for medical pictures", "Dims pictures on the desk");
        assert!(!two("https://github.com/quill/brightness", pictures, desk));
        assert!(two("https://github.com/quill/lumen", pictures, desk));
        assert!(!two("https://github.com/quill/lumen", "Dims views scans", "Dims darkens your screen"));
    }

    #[test]
    fn a_server_and_the_app_for_the_desk_stay_two() {
        // Andrew, 2026-12-29: shown side by side, each installed for itself.
        let home = "https://jellyfin.org/";
        let says = "The Free Software Media System";
        let server = aur("jellyfin-server-git", home, says, "a", 9);
        let desk = aur("jellyfin-desktop-git", home, says, "a", 9);
        let web = aur("jellyfin-web-git", home, says, "a", 9);
        assert_eq!(group_on(vec![server, desk, web], false).len(), 3);
        let flathub = app("flathub:com.nextcloud.desktopclient.nextcloud", "Nextcloud");
        for server in ["pacman:nextcloud", "aur:nextcloud-git"] {
            assert!(!same_app(&flathub, &app(server, server.split_once(':').unwrap().1)), "{server}");
        }
    }

    #[test]
    fn a_package_few_voted_for_brings_no_project_to_an_apps_page() {
        let project = |repo: &str| {
            let mut one = app(&format!("github:{repo}"), "lumen");
            one.homepage = format!("https://github.com/{repo}");
            one.popularity = Some(9_000);
            one
        };
        let real = aur("lumen", "https://lumen.example", "Dims the lights at night", "ada", 40);
        let strangers = aur("lumen-bin", "https://github.com/stranger/lumen", "Dims the lights at night", "eve", 2);
        let groups = group_on(vec![project("stranger/lumen"), strangers, real.clone()], false);
        assert_eq!(groups.len(), 2, "{groups:?}");
        assert!(sources_of("github:stranger/lumen").is_empty());
        // Not for five votes against two either, which cost a stranger five accounts.
        let few = aur("lumen", "https://lumen.example", "Dims the lights at night", "ada", 2);
        let five = aur("lumen-bin", "https://github.com/stranger/lumen", "Dims the lights at night", "eve", 5);
        assert_eq!(group_on(vec![project("stranger/lumen"), five, few], false).len(), 2);
        // One that many people voted for does, for all of them.
        let known = aur("lumen-bin", "https://github.com/lumen/lumen", "Dims the lights at night", "bo", 90);
        let groups = group_on(vec![project("lumen/lumen"), known, real], false);
        assert_eq!(groups.len(), 1, "{groups:?}");
        assert!(sources_of("aur:lumen").iter().any(|member| member.id == "github:lumen/lumen"));
    }

    /// Anyone may give the AUR a package named like a known one, with its description and
    /// home page. (From the review of 2026-12-29, which did each of these.)
    #[test]
    fn a_strangers_package_never_stands_for_the_app() {
        let (home, says) = ("https://lumen.example", "Dims the lights at night");
        let lead = |apps: Vec<AppSummary>| {
            let mut backwards = apps.clone();
            backwards.reverse();
            let leads: Vec<String> = [apps, backwards]
                .map(|apps| {
                    let groups = group_on(apps, false);
                    assert_eq!(groups.len(), 1, "{groups:?}");
                    groups[0].lead.id.to_string()
                })
                .into();
            assert_eq!(leads[0], leads[1], "whichever was found first");
            leads[0].clone()
        };
        let stranger = || aur("lumen-bin", home, says, "eve", 0);
        // The app is only there as its newest code.
        assert_eq!(lead(vec![stranger(), aur("lumen-git", home, says, "ada", 900)]), "aur:lumen-git");
        // Somebody reported the real one out of date, which anyone can.
        let mut flagged = aur("lumen", home, says, "ada", 900);
        flagged.warning = Some("Flagged out of date on the AUR".into());
        assert_eq!(lead(vec![stranger(), flagged.clone()]), "aur:lumen");
        // Two votes of this week against ninety old ones.
        let mut fresh = aur("lumen-bin", home, says, "eve", 2);
        fresh.momentum = Some(2.0);
        assert_eq!(lead(vec![fresh, aur("lumen", home, says, "ada", 90)]), "aur:lumen");
        // A release a fair number of people use comes before the newest code more do.
        assert_eq!(
            lead(vec![aur("lumen-git", home, says, "ada", 900), aur("lumen-bin", home, says, "bo", 100)]),
            "aur:lumen-bin"
        );
        // Nor does it come in front of another source that is out of date.
        let mut closed = app("flathub:org.lumen.Lumen", "Lumen");
        closed.homepage = home.into();
        closed.warning = Some("No longer updated".into());
        assert_ne!(lead(vec![closed, stranger(), flagged.clone()]), "aur:lumen-bin");
        // Nor in front of a Windows build or of one to unpack by hand, which any other would.
        let newest = || aur("lumen-git", home, says, "ada", 900);
        for (id, label) in [("winget:Lumen.Lumen", ""), ("recipe:lumen", crate::asset::Format::Archive.label())] {
            let mut lesser = app(id, "Lumen");
            lesser.homepage = home.into();
            lesser.install_label = Some(label.into());
            // (In the order a search has them: the newest code last.)
            let first = |bin: AppSummary| group_on(vec![lesser.clone(), bin, newest()], false)[0].lead.id.to_string();
            assert_eq!(first(stranger()), id);
            assert_eq!(first(aur("lumen-bin", home, says, "bo", 600)), "aur:lumen-bin");
        }
        // Some votes are enough before the newest code alone, not before the release.
        assert_eq!(lead(vec![flagged.clone(), aur("lumen-bin", home, says, "eve", 30)]), "aur:lumen");
        assert_eq!(lead(vec![newest(), aur("lumen-bin", home, says, "eve", 30)]), "aur:lumen-bin");
        // One of the same packager's does, and one that about as many people use.
        assert_eq!(lead(vec![flagged.clone(), aur("lumen-bin", home, says, "ada", 3)]), "aur:lumen-bin");
        assert_eq!(lead(vec![flagged, aur("lumen-bin", home, says, "bo", 600)]), "aur:lumen-bin");
        // A search that finds only the stranger's does not put it first among them.
        let mine = |name: &str, who: &str, votes| aur(name, "https://lanternfish.example", says, who, votes);
        remember([&mine("lanternfish-bin", "eve", 0), &mine("lanternfish", "ada", 90)]);
        remember([&mine("lanternfish-bin", "eve", 0), &app("flathub:org.lanternfish.App", "Lanternfish")]);
        let mut order: Vec<String> = sources_of("aur:lanternfish").into_iter().map(|member| member.id).collect();
        order.retain(|id| id.starts_with("aur:"));
        assert_eq!(order, ["aur:lanternfish", "aur:lanternfish-bin"]);
        // Nor where the app's own is found after it.
        let mine = |name: &str, who: &str, votes| aur(name, "https://viperfish.example", says, who, votes);
        let flathub = app("flathub:org.viperfish.App", "Viperfish");
        remember([&mine("viperfish-bin", "eve", 0), &flathub]);
        remember([&flathub, &mine("viperfish", "ada", 90)]);
        let mut order: Vec<String> = sources_of("aur:viperfish").into_iter().map(|member| member.id).collect();
        order.retain(|id| id.starts_with("aur:"));
        assert_eq!(order, ["aur:viperfish", "aur:viperfish-bin"]);
        // One kept from before a restart, whose votes are not known: the order it had.
        restore(vec![["aur:hatchetfish", "aur:hatchetfish-bin"]
            .map(|id| Member { id: id.into(), label: "AUR".into(), named_by: Vec::new() })
            .to_vec()]);
        remember([
            &aur("hatchetfish-bin", "https://hatchetfish.example", says, "eve", 0),
            &app("flathub:org.hatchetfish.App", "Hatchetfish"),
        ]);
        let mut order: Vec<String> = sources_of("aur:hatchetfish").into_iter().map(|member| member.id).collect();
        order.retain(|id| id.starts_with("aur:"));
        assert_eq!(order, ["aur:hatchetfish", "aur:hatchetfish-bin"]);
    }

    #[test]
    fn a_newest_code_package_never_comes_before_another_source() {
        for end in ["-git", "-svn", "-hg"] {
            let mut windows = app("winget:Dimmer.Dimmer", "Dimmer");
            windows.homepage = "https://dimmer.example".into();
            let newest = aur(&format!("dimmer{end}"), "https://dimmer.example", "Dims", "ada", 90);
            let groups = group_on(vec![windows.clone(), newest], false);
            assert_eq!((groups.len(), groups[0].lead.id.clone()), (1, windows.id), "{end}");
        }
    }

    #[test]
    fn packages_of_one_name_at_one_host_are_not_one_app_for_that() {
        let two = |one: &str, other: &str| {
            same_app(&aur("lumen", one, "Lights", "ada", 1), &aur("lumen-bin", other, "A lamp", "bo", 1))
        };
        // The same owner at a code host, or a page under the other's.
        assert!(two("https://github.com/lumen/lumen", "https://github.com/Lumen/lumen-desktop"));
        assert!(two("https://lumen.example", "https://www.lumen.example/download/"));
        assert!(two("https://gitlab.gnome.org/ada/lumen", "https://gitlab.gnome.org/ada/lumen/"));
        // Two projects at a code host of somebody's own; SourceForge's "projects".
        assert!(!two("https://gitlab.gnome.org/ada/lumen", "https://gitlab.gnome.org/bo/lamp"));
        assert!(!two("https://sourceforge.net/projects/lumen", "https://sourceforge.net/projects/lamp"));
        // One listed as something else than the app of its name, and one that is not.
        let of = |name: &str| aur(name, "https://ditto.example", "Copies and pastes things", "ada", 1);
        assert!(something_else(&of("ditto")) && !something_else(&of("ditto-bin")));
        assert!(!same_app(&of("ditto"), &of("ditto-bin")) && !same_app(&of("ditto-bin"), &of("ditto")));
        assert!(same_app(&of("ditto-bin"), &of("ditto-appimage")));
    }

    /// The page of a project that one of an app's packages names keeps that package, also
    /// where nothing says the project is the app of the others.
    #[test]
    fn a_projects_page_keeps_the_package_that_names_it() {
        let says = "Trims the wicks of the lamps";
        let plain = aur("wickfield", "https://wickfield.example", says, "ada", 9);
        let bin = aur("wickfield-bin", "https://github.com/wick/wickfield", says, "bo", 9);
        let mut project = app("github:wick/wickfield", "wickfield");
        project.homepage = "https://github.com/wick/wickfield".into();
        remember([&plain, &bin]);
        remember([&project, &bin]);
        let of = |id: &str| -> Vec<String> { sources_of(id).into_iter().map(|member| member.id).collect() };
        assert_eq!(of("github:wick/wickfield"), ["github:wick/wickfield", "aur:wickfield-bin"]);
        assert_eq!(of("aur:wickfield-bin").len(), 2, "the project is not on the app's page");
        assert!(!of("aur:wickfield").contains(&"github:wick/wickfield".to_string()));
        // And so after a restart, whichever comes first of what was kept.
        let kept = |id: &str| Member { id: id.into(), label: "x".into(), named_by: Vec::new() };
        let named = |id: &str, by: &str| Member { named_by: vec![by.to_string()], ..kept(id) };
        for (turn, name) in ["cresset", "sconce"].into_iter().enumerate() {
            let (plain, bin) = (format!("aur:{name}"), format!("aur:{name}-bin"));
            let project = format!("github:wick/{name}");
            let mut groups = vec![vec![kept(&plain), kept(&bin)], vec![named(&project, &bin), kept(&bin)]];
            groups.rotate_left(turn);
            restore(groups);
            assert_eq!(of(&project), [project.clone(), bin.clone()]);
            assert_eq!((of(&plain).len(), of(&bin)), (2, vec![plain.clone(), bin.clone()]));
        }
    }

    #[test]
    fn a_website_is_never_one_of_a_programs_sources() {
        let site = app("web:plex.tv", "Plex");
        let program = app("flathub:tv.plex.PlexDesktop", "Plex");
        assert!(!same_app(&site, &program) && !same_app(&program, &site));
        assert_eq!(group(vec![site, program]).len(), 2, "two things to choose between, both listed");
    }

    #[test]
    fn a_repository_that_merely_shares_a_name_is_not_merged() {
        let package = app("apt:notes", "notes");
        let stranger = app("github:someone/notes", "notes");
        assert!(!same_app(&package, &stranger), "anyone can call a repository 'notes'");
        // Nor does what whoever made it chose or could have had done: the owner's name,
        // the stars, the website it names.
        let mut dressed = app("github:notes-app/notes", "notes");
        dressed.popularity = Some(12_000);
        dressed.links = vec![("website", "https://notes.example".into())];
        let mut cask = app("brew:notes", "Notes");
        cask.homepage = "https://notes.example/".into();
        assert!(!same_app(&package, &dressed) && !same_app(&cask, &dressed));
        // The entry's own word does, wherever it names the code.
        dressed.homepage = "https://github.com/notes-app/notes".into();
        for link in ["https://github.com/Notes-App/notes.git", "https://www.github.com/notes-app/notes/issues"] {
            cask.links = vec![("source", link.into())];
            assert!(same_app(&cask, &dressed), "{link}");
        }
        for link in ["https://github.com/notes-app/notes-server", "https://github.com/notes-app"] {
            cask.links = vec![("source", link.into())];
            assert!(!same_app(&cask, &dressed), "{link}");
        }
        // Where its licence is kept, or its file comes from, only with the name: a
        // licence may be kept in somebody else's project.
        cask.links = vec![(NAMED, "https://github.com/notes-app/notes/releases/download/v1/notes.dmg".into())];
        assert!(same_app(&cask, &dressed));
        let mut other = app("brew:paperlark", "Paperlark");
        other.links = cask.links.clone();
        assert!(!same_app(&other, &dressed));
        // And the store's own list does: Helix's project is on it.
        assert!(same_app(&app("snap:helix", "Helix"), &app("github:helix-editor/helix", "Helix")));
        assert!(!same_app(&app("snap:helix", "Helix"), &app("github:helix-app/helix", "Helix")));
        // As are these, whose entries do not name the project.
        for (entry, project, name) in [
            ("flathub:org.wezfurlong.wezterm", "github:wezterm/wezterm", "WezTerm"),
            ("winget:wez.wezterm", "github:wezterm/wezterm", "WezTerm"),
            ("flathub:org.zotero.Zotero", "github:zotero/zotero", "Zotero"),
            ("flathub:org.bleachbit.BleachBit", "github:bleachbit/bleachbit", "BleachBit"),
            ("flathub:org.kde.krita", "github:KDE/krita", "Krita"),
            ("flathub:io.mpv.Mpv", "github:mpv-player/mpv", "mpv"),
        ] {
            assert!(same_app(&app(entry, name), &app(project, name)), "{entry}");
            assert!(!same_app(&app(entry, name), &app("github:someone/else", name)), "{entry}");
        }
        // Somebody's own program for a service is on a list too, and is not the
        // service's app.
        let googles = app("play:com.google.android.apps.youtube.music", "YouTube Music");
        assert!(!same_app(&googles, &app("github:th-ch/youtube-music", "YouTube Music")));

        // Two code hosts: anyone may take the owner's name at the other, and write
        // "mirror".
        let mut mirror = app("github:veloren/veloren", "veloren");
        mirror.summary = "[mirror of https://gitlab.com/veloren/veloren]".into();
        assert!(!same_app(&app("gitlab:veloren/veloren", "veloren"), &mirror));
    }

    /// A project joins a card where an entry that is looked after names it, whichever
    /// of them was found first; not on the word of an entry anyone may publish.
    #[test]
    fn a_project_joins_the_card_of_the_app_whose_entry_names_it() {
        let ids = |groups: &[Group]| -> Vec<Vec<String>> {
            groups.iter().map(|group| group.members().map(|m| m.id.to_string()).collect()).collect()
        };
        let mut project = app("github:harbour/tern", "Tern");
        project.homepage = "https://github.com/harbour/tern".into();
        let mut flathub = app("flathub:org.harbour.Tern", "Tern");
        flathub.links = vec![("source", "https://github.com/harbour/tern".into())];
        let apt = app("apt:tern", "tern");
        let stranger = app("github:tern-app/tern", "Tern");
        let groups = group(vec![project.clone(), stranger, apt.clone(), flathub]);
        let found = ids(&groups);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[1], ["github:tern-app/tern"]);
        for id in ["flathub:org.harbour.Tern", "apt:tern", "github:harbour/tern"] {
            assert!(found[0].iter().any(|one| one == id), "{id}: {found:?}");
        }

        // A shop's app, and an AUR package by the name with a project of its own: the
        // package and its project may be one thing, but that project is not the game.
        let mut package = app("aur:night-ferry-bin", "night-ferry-bin");
        package.links = vec![("website", "https://github.com/ferry-dev/night-ferry".into())];
        let mut theirs = app("github:ferry-dev/night-ferry", "night-ferry");
        theirs.homepage = "https://github.com/ferry-dev/night-ferry".into();
        assert_eq!(ids(&group(vec![package.clone(), theirs.clone()])).len(), 1);
        let game = app("steam:9301", "Night Ferry");
        let groups = group(vec![theirs.clone(), game.clone(), package.clone()]);
        assert_eq!(ids(&groups), [vec!["github:ferry-dev/night-ferry", "aur:night-ferry-bin"], vec!["steam:9301"]]);
        // Nor through what was found on two different days.
        assert!(sources_of("steam:9301").iter().all(|member| !member.id.starts_with("github:")));
        remember([&package, &theirs]);
        remember([&game, &package]);
        assert!(sources_of("steam:9301").iter().all(|member| !member.id.starts_with("github:")));
    }

    /// What was kept by a version that went by names is looked at again: a project
    /// stays with an app only on something kept with it or known by the ids alone.
    #[test]
    fn a_project_kept_for_its_name_alone_does_not_come_back() {
        let kept = r#"[
            [{"id":"github:quill-app/quill","label":"GitHub"},{"id":"msstore:9QUILL000001","label":"Microsoft Store"},{"id":"winget:Quill.Quill","label":"winget"}],
            [{"id":"github:sandpiper/sandpiper","label":"GitHub"},{"id":"brew:sandpiper","label":"Homebrew"}],
            [{"id":"github:avocet/Avocet","label":"GitHub"},{"id":"flathub:io.github.avocet.Avocet","label":"Flathub"}],
            [{"id":"github:dunlin/dunlin","label":"GitHub","named_by":["brew:dunlin"]},{"id":"brew:dunlin","label":"Homebrew"}],
            [{"id":"github:TeamNewPipe/NewPipe","label":"GitHub"},{"id":"fdroid:org.schabi.newpipe","label":"F-Droid"}]
        ]"#;
        restore(serde_json::from_str(kept).unwrap());
        let ids = |id: &str| sources_of(id).into_iter().map(|member| member.id).collect::<Vec<_>>();
        // The shops' entries stay together without it.
        assert_eq!(ids("msstore:9QUILL000001"), ["msstore:9QUILL000001", "winget:Quill.Quill"]);
        assert!(ids("github:quill-app/quill").is_empty());
        assert!(ids("github:sandpiper/sandpiper").is_empty() && ids("brew:sandpiper").is_empty());
        // By Flathub's id, by what was kept with it, by the store's own list.
        assert_eq!(ids("github:avocet/Avocet").len(), 2);
        assert_eq!(ids("brew:dunlin"), ["github:dunlin/dunlin", "brew:dunlin"]);
        assert_eq!(ids("github:TeamNewPipe/NewPipe").len(), 2);
        // And what ties a project is kept for the next time.
        let mut project = app("github:whimbrel/whimbrel", "Whimbrel");
        project.homepage = "https://github.com/whimbrel/whimbrel".into();
        let mut cask = app("brew:whimbrel", "Whimbrel");
        cask.homepage = project.homepage.clone();
        remember([&project, &cask]);
        let known = known().into_iter().find(|group| group.iter().any(|m| m.id == "brew:whimbrel")).unwrap();
        assert_eq!(known[0].named_by, ["brew:whimbrel"]);
        assert_eq!(settled(known.clone()), known);
    }

    /// Android ids end in ".android", ".music", ".signal": Dropbox had Nextcloud's
    /// project as a source, Signal a health tracker, Plex a messenger.
    #[test]
    fn one_apps_packages_in_winget_are_one_card_newest_first() {
        let app = |id: &str, name: &str, version: &str| {
            let mut app = AppSummary::new(AppId::parse(id).unwrap(), name);
            app.author = app.id.key.split('.').next().unwrap_or("").to_string();
            app.version = Some(version.to_string());
            app
        };
        let ids = |groups: &[Group]| -> Vec<Vec<String>> {
            groups.iter().map(|group| group.members().map(|m| m.id.key.clone()).collect()).collect()
        };
        let years = group(vec![
            app("winget:Trimble.SketchUp.2023", "SketchUp 2023", "23.1.340"),
            app("winget:Trimble.SketchUp.2027", "SketchUp 2027", "27.0.300"),
            app("winget:Trimble.SketchUpViewer", "SketchUp Viewer", "22.0.316"),
            app("winget:Trimble.SketchUp.2026", "SketchUp 2026", "26.2.243"),
        ]);
        let want = [
            vec!["Trimble.SketchUp.2027", "Trimble.SketchUp.2026", "Trimble.SketchUp.2023"],
            vec!["Trimble.SketchUpViewer"],
        ];
        assert_eq!(ids(&years), want);
        assert_eq!(source_label(&years[0].lead), "winget · 2027");
        // A version line of what Flathub has too, whatever it calls itself.
        let blender = group(vec![
            app("flathub:org.blender.Blender", "Blender", "5.2"),
            app("winget:BlenderFoundation.Blender", "Blender", "5.2.0"),
            app("winget:BlenderFoundation.Blender.LTS.4.5", "Blender 4.5 LTS", "4.5.9"),
        ]);
        assert_eq!(blender.len(), 1);
        assert_eq!(source_label(&blender[0].others[1]), "winget · LTS.4.5");
        // Its language, for Mozilla; and what is another program stays one.
        let same = |a: &str, b: &str| same_app(&app(a, "x", "1"), &app(b, "x", "1"));
        assert!(same("winget:Mozilla.Firefox", "winget:Mozilla.Firefox.ach"));
        assert!(same("winget:Mozilla.Firefox", "winget:Mozilla.Firefox.en-GB"));
        assert!(!same("winget:Mozilla.Firefox", "winget:Mozilla.Firefox.Beta"));
        assert!(!same("winget:Vivaldi.Vivaldi", "winget:Vivaldi.Vivaldi.Snapshot"));
        assert!(!same("winget:Discord.Discord", "winget:Discord.Discord.Canary"));
        // One that has a newer one beside it, and one that is kept going on purpose.
        let all: Vec<_> = [("winget:OpenJS.NodeJS", "26.12.1"), ("winget:OpenJS.NodeJS.LTS", "26.15.1")]
            .map(|(id, version)| (AppId::parse(id).unwrap(), Some(version.to_string())))
            .to_vec();
        assert!(has_newer_sibling(&app("winget:OpenJS.NodeJS.14", "Node.js", "14.21.3"), &all));
        assert!(!has_newer_sibling(&app("winget:OpenJS.NodeJS", "Node.js", "26.12.1"), &all));
        assert!(!has_newer_sibling(&app("winget:OpenJS.NodeJS.LTS", "Node.js", "24.1.0"), &all));
    }

    #[test]
    fn windows_two_catalogs_have_one_makers_app_once() {
        let app = |id: &str, name: &str, author: &str| {
            let mut app = AppSummary::new(AppId::parse(id).unwrap(), name);
            app.author = author.to_string();
            app
        };
        let same = |winget: (&str, &str), store: (&str, &str)| {
            let maker = winget.0.split('.').next().unwrap();
            same_app(
                &app(&format!("winget:{}", winget.0), winget.1, maker),
                &app("msstore:9ZZZZZZZZZZZ", store.0, store.1),
            )
        };
        assert!(same(("Brave.Brave", "Brave"), ("Brave Browser", "Brave")));
        assert!(same(("Opera.Opera", "Opera Stable"), ("Opera Browser", "Opera Norway AS")));
        assert!(same(("Spotify.Spotify", "Spotify"), ("Spotify - Music and Podcasts", "Spotify AB")));
        assert!(same(("Doist.Todoist", "Todoist"), ("Todoist: To Do List & Calendar", "Doist Inc.")));
        assert!(!same(("Opera.Opera", "Opera Stable"), ("Opera GX", "Opera Norway AS")));
        assert!(!same(("Spotify.Spotify", "Spotify"), ("Spotify - Player", "Somebody Else")));
        assert!(!same(("Mozilla.Thunderbird", "Mozilla Thunderbird (en-US)"), ("Mozilla Thunderbird Beta", "Mozilla")));
        assert!(!same(("Norton.VPN", "Norton VPN"), ("Norton Password Manager", "Norton")));
    }

    #[test]
    fn the_end_of_an_android_id_is_not_a_name() {
        let apart = [
            (("play:com.dropbox.android", "Dropbox"), ("github:nextcloud/android", "android")),
            (("play:ch.protonmail.android", "Proton Mail"), ("fdroid:net.thunderbird.android", "Thunderbird")),
            (("play:org.thoughtcrime.securesms", "Signal"), ("fdroid:com.avizitrx.sunrise.signal", "Sunrise Signal")),
            (("fdroid:org.fdroid.fdroid", "F-Droid"), ("repo:izzyondroid/com.machiav3lli.fdroid", "Neo Store")),
            (("play:im.vector.app", "Element"), ("repo:izzyondroid/com.signalsense.app", "SignalSense")),
        ];
        for ((id, name), (other, called)) in apart {
            let (mut one, mut two) = (app(id, name), app(other, called));
            (one.popularity, two.popularity) = (Some(1_000_000), Some(10_000));
            assert!(!same_app(&one, &two) && !same_app(&two, &one), "{id} and {other}");
        }
        // One id is one app, whatever each store calls it; and a project named only
        // for the system is its owner's.
        let signal = app("play:org.thoughtcrime.securesms", "Signal Private Messenger");
        assert!(same_app(&signal, &app("repo:guardian/org.thoughtcrime.securesms", "Signal")));
        let nextcloud = app("play:com.nextcloud.client", "Nextcloud");
        assert!(share_a_name(&nextcloud, &app("github:nextcloud/android", "android")));
    }

    #[test]
    fn a_name_in_common_is_not_enough_where_the_makers_are_two() {
        // A much-starred project of another person's is not the notes app.
        let notes = app("winget:Obsidian.Obsidian", "Obsidian");
        let mut tool = app("github:Crauzer/Obsidian", "Obsidian");
        tool.popularity = Some(2_000);
        assert!(!same_app(&notes, &tool));
        // Anyone may publish at the Microsoft Store.
        let mut game = app("msstore:9WZDNCRFJ4VZ", "Reaper");
        game.author = "Hexage".into();
        let mut audio = app("winget:Cockos.REAPER", "REAPER");
        audio.author = "Cockos Incorporated".into();
        assert!(!same_app(&game, &audio));
        let mut sound = app("msstore:XP8K0J757HHRDW", "Audacity");
        sound.author = "Audacity Team".into();
        assert!(same_app(&sound, &app("winget:Audacity.Audacity", "Audacity")));
        // Seen, and kept apart by hand; the package with the window is the app.
        let chat = app("flathub:com.slack.Slack", "Slack");
        assert!(!same_app(&chat, &app("aur:slack", "slack")));
        assert!(same_app(&chat, &app("aur:slack-desktop", "slack-desktop")));
        assert!(!same_app(&app("pacman:docker", "docker"), &app("aur:docker-desktop", "docker-desktop")));
    }

    #[test]
    fn short_and_different_names_stay_apart() {
        assert!(!same_app(&app("apt:fd", "fd"), &app("flathub:org.example.fd", "fd")), "two letters say too little");
        assert!(!same_app(&app("apt:fd-find", "fd-find"), &app("brew:fd", "fd")));
        assert!(!same_app(
            &app("flathub:net.veloren.veloren", "Veloren"),
            &app("flathub:net.veloren.airshipper", "Airshipper")
        ));
        // What was written down as one app holds a third entry that only one of them knows.
        let mut store = app("msstore:9NBLGGH3ZBJQ", "Ditto Clipboard");
        store.author = "Scott Brogden".into();
        let mut project = app("github:sabrogden/Ditto", "Ditto");
        project.popularity = Some(5_100);
        let winget = app("winget:Ditto.Ditto", "Ditto");
        for order in [[&store, &winget, &project], [&project, &winget, &store]] {
            assert_eq!(group(order.into_iter().cloned().collect()).len(), 1);
        }
        // A group takes one entry per source.
        let groups = group(vec![app("apt:vlc", "vlc"), app("snap:vlc", "VLC"), app("snap:vlc-other", "VLC")]);
        assert_eq!(groups.len(), 2);
    }

    #[test]
    fn a_server_is_never_one_app_with_what_shares_its_name() {
        let one = |id: &str, name: &str| {
            let mut app = AppSummary::new(AppId::parse(id).unwrap(), name);
            app.author = "Jellyfin".into();
            app.homepage = "https://github.com/jellyfin/jellyfin".into();
            app
        };
        let server = one("server:jellyfin", "Jellyfin");
        for id in ["flathub:org.jellyfin.JellyfinDesktop", "github:jellyfin/jellyfin", "pacman:jellyfin-server"] {
            let other = one(id, "Jellyfin");
            assert!(!same_app(&server, &other) && !same_app(&other, &server), "{id}");
            assert!(!surely_same(&server, &other) && !same_project(&other, &server), "{id}");
        }
    }

    /// A font called Signal is not the messenger, nor is a word a stranger put on a list
    /// enough to tie a project to a shop's app.
    #[test]
    fn a_font_and_a_strangers_entry_are_not_taken_for_an_app() {
        let font = app("font:signal", "Signal");
        for other in ["flathub:org.signal.Signal", "appimage:Signal", "github:signalapp/Signal", "winget:Signal.Signal"]
        {
            assert!(!same_app(&font, &app(other, "Signal")), "{other}");
        }
        let ties = |said_by: &str| {
            let entries = [app(said_by, "Harbor"), app("apt:harbor", "harbor")];
            let says_so = |entry: &AppSummary| entry.id.to_string() == said_by;
            vouched(&entries, says_so, |entry| Some(entry.id.source))
        };
        assert!(ties("flathub:org.example.Harbor") && !ties("appimage:Harbor") && !ties("snap:harbor"));
        assert!(windows_build(&app("scoop:extras/harbor", "Harbor")));
        assert!(!windows_build(&app("appimage:Harbor", "Harbor")));
    }
}
