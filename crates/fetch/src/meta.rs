//! What other places know of an app, beside the source it comes from: who made a
//! game and when, a few lines about it from Wikipedia, known vulnerabilities in the
//! version on offer, how a project keeps its house (OpenSSF Scorecard), F-Droid's
//! anti-features, when a version stops being supported, the newest version anyone
//! packages, what ProtonDB says of a game on Linux, how an app runs on Apple's chips,
//! pictures for a game whose store has none, what it costs and has cost, where its
//! makers take donations, and how many people look it up.
//!
//! How an app is tied to another place's page is the whole difficulty: a wrong match
//! shows the person facts about something else. So an app is matched by an id it
//! already has (its Steam app id, GOG page, Flathub id, the address of its code, its
//! winget or F-Droid id), through Wikidata, which holds the ids of most places side
//! by side. Without one, two separate facts must agree (its name and its developer,
//! its name and its website, its name and the year it came out), or nothing is
//! attached and up to three [`Candidate`]s are offered for the person to choose from
//! ([`choose`]). An edition with its own store id is its own game, and downloadable
//! content, soundtracks and demos are never taken for the game; a fork has its own
//! address, so it never takes the original's facts.
//!
//! Every fact carries a [`Credit`]: where it came from, a link to the page, the
//! licence it is under, and how the app was matched. Several licences ask for this
//! (Wikipedia's CC BY-SA, ProtonDB's ODbL), and a person should be able to check a
//! fact at its source anyway.
//!
//! None of it decides anything about safety: sandboxing, review status, checksums and
//! Family mode's ages stay with the sources the app comes from. Age ratings here are
//! shown, never obeyed. Some are facts about safety all the same, and said as such: known
//! vulnerabilities and which of them attackers use ([`security`], [`attacked`]), the end
//! of support ([`eol`]), what is known of the service an app belongs to ([`breaches`],
//! [`terms`], [`two_step`], [`leaving`]) and of an Android app's file ([`rebuilt`],
//! [`crate::trackers`]). Nothing found there never means that an app is safe.
//!
//! Asked only when an app's page is opened ([`gather`]), straight from the device,
//! sending nothing about the person; kept on the device ([`kept`]), and each part asked
//! again only once its own interval has passed ([`Section::every`]) or what it was
//! asked for has changed (another version on offer, another language).
//!
//! Two places are left out on purpose, because Crumpet means to offer optional
//! affiliate links to stores: CheapShark's terms forbid using its API at all where the
//! app has its own affiliate links at any store it follows, and PCGamingWiki's content
//! is CC BY-NC-SA, for no commercial use (its tables also answer only a signed-in
//! account now). What PCGamingWiki would have said of a controller, cloud saves and
//! wide screens comes, where it comes at all, from the stores themselves.

pub mod antifeatures;
pub mod arm;
pub mod attacked;
pub mod breaches;
pub mod eol;
pub mod leaving;
mod lists;
pub mod prices;
pub mod protondb;
pub mod rebuilt;
pub mod recommended;
pub mod repology;
pub mod scorecard;
pub mod security;
pub mod service;
pub mod steamgriddb;
pub mod terms;
pub mod two_step;
pub mod wikidata;
pub mod wikipedia;

pub mod funding;
pub mod pageviews;

use crate::http::Http;
use crate::model::{AppSummary, SourceKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// How an app was tied to what another place says of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Matched {
    SteamId,
    GogId,
    FlathubId,
    /// The address of its code (`https://github.com/owner/repo`).
    Repository,
    WingetId,
    FDroidId,
    /// A package of this name in a repository the other place follows (the AUR, Arch).
    Package,
    NameAndDeveloper,
    NameAndWebsite,
    NameAndYear,
    /// The person chose it among the candidates.
    Chosen,
    /// Through the Wikidata item the app was matched to, which names the other
    /// place's own id for it.
    Wikidata,
    /// The other place's record of this very app, under the id the app has there
    /// (F-Droid's own metadata of an F-Droid app).
    Itself,
    /// A list that people keep names the app.
    Named,
    /// The website its listing names.
    Website,
    /// The very file on offer.
    File,
}

impl Matched {
    /// How the match was made, in words for a person: "By its Steam app id".
    pub fn describe(self) -> &'static str {
        match self {
            Matched::SteamId => "By its Steam app id",
            Matched::GogId => "By its GOG id",
            Matched::FlathubId => "By its Flathub id",
            Matched::Repository => "By the address of its code",
            Matched::WingetId => "By its winget id",
            Matched::FDroidId => "By its F-Droid id",
            Matched::Package => "By its package name",
            Matched::NameAndDeveloper => "By its name and developer",
            Matched::NameAndWebsite => "By its name and website",
            Matched::NameAndYear => "By its name and the year it came out",
            Matched::Chosen => "You chose it",
            Matched::Wikidata => "Through Wikidata",
            Matched::Itself => "From its own entry there",
            Matched::Named => "By its name on the list",
            Matched::Website => "By its website",
            Matched::File => "By the file itself",
        }
    }

    /// Made by comparing names and one other fact, not by an id: worth saying so,
    /// with a way to say it is wrong.
    pub fn by_name(self) -> bool {
        matches!(self, Matched::NameAndDeveloper | Matched::NameAndWebsite | Matched::NameAndYear)
    }
}

/// Where a borrowed fact came from, and under what terms it may be shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credit {
    /// The place's name, as it calls itself: "Wikidata", "OpenSSF Scorecard".
    pub source: String,
    /// The page the fact is on, for the person to read more and check it.
    pub link: String,
    /// The licence or terms it is shown under ("CC BY-SA 4.0"), and where they are.
    pub licence: String,
    pub licence_link: String,
    pub matched: Matched,
    /// Whoever made it, where the place names them (a picture's uploader).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
}

impl Credit {
    pub(crate) fn new(source: &str, link: impl Into<String>, licence: Licence, matched: Matched) -> Credit {
        Credit {
            source: source.to_string(),
            link: link.into(),
            licence: licence.name.to_string(),
            licence_link: licence.link.to_string(),
            matched,
            by: String::new(),
        }
    }

    /// For a list that comes with Crumpet Fetch, under the name it calls itself.
    pub(crate) fn of_list(source: &str, link: &str, licence: Licence, matched: Matched) -> Credit {
        Credit::new(source, link, licence, matched)
    }
}

/// A licence or the terms a place gives, and where they are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Licence {
    pub name: &'static str,
    pub link: &'static str,
}

/// Wikidata's facts: public domain.
pub const CC0: Licence = Licence { name: "CC0 1.0", link: "https://creativecommons.org/publicdomain/zero/1.0/" }; // (not shown)
/// Wikipedia's text: credited to its authors (the article's link) and shared alike.
pub const CC_BY_SA_4: Licence =
    Licence { name: "CC BY-SA 4.0", link: "https://creativecommons.org/licenses/by-sa/4.0/" }; // (not shown)
/// The GitHub Advisory Database, most of what OSV.dev gathers, and Does It ARM's list.
pub const CC_BY_4: Licence = Licence { name: "CC BY 4.0", link: "https://creativecommons.org/licenses/by/4.0/" }; // (not shown)
/// ProtonDB's reports.
pub const ODBL: Licence = Licence { name: "ODbL 1.0", link: "https://opendatacommons.org/licenses/odbl/1-0/" }; // (not shown)
/// OpenSSF Scorecard's results: the agreement's text goes with the data, which a
/// link beside it does.
pub const CDLA_PERMISSIVE_2: Licence =
    Licence { name: "CDLA-Permissive-2.0", link: "https://cdla.dev/permissive-2-0/" }; // (not shown)

/// ToS;DR's grades.
pub const CC_BY_SA_3: Licence =
    Licence { name: "CC BY-SA 3.0", link: "https://creativecommons.org/licenses/by-sa/3.0/" }; // (not shown)
/// 2FA Directory's and JustDeleteMe's lists.
pub const MIT: Licence = Licence { name: "MIT", link: "https://opensource.org/license/mit" }; // (not shown)
/// IzzyOnDroid's log of what it built again.
pub const AGPL_3: Licence = Licence { name: "AGPL-3.0", link: "https://www.gnu.org/licenses/agpl-3.0.html" }; // (not shown)

/// What the app already is, by the ids and facts its own sources give: what it is
/// matched by. Made with [`Known::of`] from its listing, and [`Known::also`] for each
/// other source the app is listed in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known {
    /// The app's own id (`steam:1091500`): what its facts are kept under, and its
    /// choice among candidates.
    pub app: String,
    pub name: String,
    /// Who made it, as its source names them.
    pub developer: String,
    /// The year it came out, where its source says.
    pub year: Option<u16>,
    /// The version on offer: what vulnerabilities and support are looked up for.
    pub version: String,
    pub steam: Option<String>,
    /// GOG's product id (a number), and its page's name (`game/cyberpunk_2077`).
    pub gog: Option<String>,
    pub gog_page: Option<String>,
    pub flathub: Option<String>,
    /// The address of its code: `https://github.com/owner/repo`.
    pub repository: Option<String>,
    pub winget: Option<String>,
    pub fdroid: Option<String>,
    /// Its own website, not a store's page of it.
    pub website: Option<String>,
    /// Packages of it in repositories Repology follows: (Repology's name for the
    /// repository, such as `aur` or `arch`, and the package's name).
    pub packages: Vec<(String, String)>,
    /// Packages of it in a database of vulnerabilities, by OSV.dev's name for that
    /// ecosystem ("Debian:12", "PyPI") and the package's name, with the version
    /// installed or offered there.
    pub ecosystems: Vec<(String, String, String)>,
    /// Its store already has the kind of pictures SteamGridDB would add.
    pub has_art: bool,
    /// The Android app on offer, where one is: what is looked for in the file itself.
    pub apk: Option<Apk>,
}

/// An Android app's file, as its source gives it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Apk {
    pub url: String,
    pub size: u64,
    /// Sixty-four letters and digits, where its source says.
    pub sha256: Option<String>,
    /// The app's Android name (`org.schabi.newpipe`), where its source goes by it.
    pub package: Option<String>,
}

impl Apk {
    /// The Android app a release offers, or `None` where what it offers is no APK.
    pub fn of(app: &AppSummary, asset: &crate::model::Asset, info: &crate::asset::AssetInfo) -> Option<Apk> {
        if info.format != crate::asset::Format::Apk || !asset.url.starts_with("https://") {
            return None;
        }
        // F-Droid and the repositories like it go by it; the others by a project's name.
        let package = match app.id.source {
            SourceKind::FDroid => Some(app.id.key.clone()),
            SourceKind::Repo => app.id.key.split_once('/').map(|(_, package)| package.to_string()),
            _ => None,
        };
        let sha256 = asset.digest.as_deref().and_then(|digest| digest.strip_prefix("sha256:")); // (not shown)
        let sha256 = sha256.filter(|hex| hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()));
        Some(Apk { url: asset.url.clone(), size: asset.size, sha256: sha256.map(str::to_ascii_lowercase), package })
    }
}

impl Known {
    /// What an app's listing says of it.
    pub fn of(app: &AppSummary) -> Known {
        let mut known = Known { app: app.id.to_string(), name: app.name.clone(), ..Known::default() };
        known.also(app);
        known
    }

    /// Add what another listing of the same app says: its id there, and whatever is
    /// not known yet.
    pub fn also(&mut self, app: &AppSummary) {
        let key = app.id.key.clone();
        let fill = |slot: &mut Option<String>, value: String| {
            if slot.is_none() && !value.is_empty() {
                *slot = Some(value);
            }
        };
        match app.id.source {
            SourceKind::Steam => fill(&mut self.steam, key),
            SourceKind::Gog => {
                fill(&mut self.gog, key);
                // GOG's page goes by a name, which its listing's home page carries.
                let page = app.homepage.split_once("gog.com/").map(|(_, rest)| rest).unwrap_or("");
                let page = page.split(['?', '#']).next().unwrap_or("");
                let page = page.split_once("game/").map(|(_, slug)| format!("game/{}", slug.trim_end_matches('/')));
                fill(&mut self.gog_page, page.unwrap_or_default());
            }
            SourceKind::Flathub => fill(&mut self.flathub, key),
            SourceKind::GitHub => fill(&mut self.repository, format!("https://github.com/{}", app.id.project())),
            SourceKind::GitLab => fill(&mut self.repository, format!("https://gitlab.com/{key}")),
            SourceKind::Codeberg => fill(&mut self.repository, format!("https://codeberg.org/{key}")),
            SourceKind::Winget => fill(&mut self.winget, key),
            SourceKind::FDroid => {
                self.packages.push(("fdroid".to_string(), key.clone()));
                fill(&mut self.fdroid, key);
            }
            SourceKind::Aur => self.packages.push(("aur".to_string(), key)),
            SourceKind::Pacman => self.packages.push(("arch".to_string(), key)),
            SourceKind::Homebrew if key.starts_with("formula/") => {
                self.packages.push(("homebrew".to_string(), key["formula/".len()..].to_string()))
            }
            SourceKind::Homebrew => self.packages.push(("homebrew_casks".to_string(), key)),
            _ => {}
        }
        if self.developer.is_empty() {
            self.developer = app.author.clone();
        }
        if self.version.is_empty() {
            self.version = app.version.clone().unwrap_or_default();
        }
        // A website is the makers' own, never a store's page or the code's.
        let theirs = std::iter::once(app.homepage.as_str())
            .chain(app.links.iter().filter(|(kind, _)| *kind == "website").map(|(_, url)| url.as_str())); // (not shown)
        for url in theirs {
            let web = url.starts_with("https://") || url.starts_with("http://");
            let a_store =
                |host: String| STORES.iter().any(|store| host == *store || host.ends_with(&format!(".{store}")));
            if web && domain(url).is_some_and(|host| !a_store(host)) {
                fill(&mut self.website, url.to_string());
            }
        }
        // The address of its code, where a package names it.
        for (kind, url) in &app.links {
            if *kind == "source" && self.repository.is_none() {
                if let Some(code) = code_address(url) {
                    self.repository = Some(code);
                }
            }
        }
    }

    /// The GitHub project, as `owner/repo`, where its code is on GitHub.
    pub fn github(&self) -> Option<String> {
        let rest = self.repository.as_deref()?.strip_prefix("https://github.com/")?;
        let mut parts = rest.split('/').filter(|part| !part.is_empty());
        Some(format!("{}/{}", parts.next()?, parts.next()?))
    }
}

/// Pages that are a store's or a code host's, not an app's own website.
const STORES: [&str; 15] = [
    "store.steampowered.com",
    "steampowered.com",
    "steamcommunity.com",
    "gog.com",
    "flathub.org",
    "github.com",
    "gitlab.com",
    "codeberg.org",
    "f-droid.org",
    "snapcraft.io",
    "open-store.io",
    "aur.archlinux.org",
    "apps.microsoft.com",
    "play.google.com",
    "winget.run",
];

/// The host of an address, in lower case and without `www.`.
pub fn domain(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#', ':']).next()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    (host.contains('.') && !host.is_empty()).then_some(host)
}

/// `https://github.com/owner/repo` from an address on a code host, however it is
/// written (`http://`, `.git`, a page inside the project).
pub fn code_address(url: &str) -> Option<String> {
    let host = domain(url)?;
    if !["github.com", "gitlab.com", "codeberg.org"].contains(&host.as_str()) {
        return None;
    }
    let path = url.split_once("://")?.1.split_once('/')?.1;
    let mut parts = path.split(['?', '#']).next()?.split('/').filter(|part| !part.is_empty());
    let (owner, repo) = (parts.next()?, parts.next()?.trim_end_matches(".git"));
    Some(format!("https://{host}/{owner}/{repo}"))
}

/// What the person's device and choices add to a request: the language to read in,
/// the country whose prices matter, and the keys the person gave for places that
/// will not answer without one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ask {
    /// The interface's language, as two letters (`de`).
    pub language: String,
    /// The country whose prices are wanted, as two capital letters.
    pub country: String,
    /// The person's own SteamGridDB key: without one SteamGridDB is not asked.
    pub steamgriddb_key: Option<String>,
    /// The person's own IsThereAnyDeal key: without one, no prices are asked for (the
    /// record of what favourites cost is the device's own).
    pub itad_key: Option<String>,
    /// Say how an app runs on Macs with Apple's chips on other devices too. On such a Mac
    /// it is always asked for.
    pub apple_chips: bool,
    /// The file the person's choices among candidates are kept in, in Crumpet's
    /// settings folder (it is theirs, not a cache to be cleared).
    pub choices: PathBuf,
    /// The file the prices seen of the person's favourites are kept in
    /// (see [`prices::note`]).
    pub price_record: PathBuf,
    /// The places the person switched off, each by the part it is asked for: none of
    /// these is asked, and nothing it said before is given.
    pub leave_out: Vec<Section>,
}

/// Everything borrowed about one app, each part there only where it was found.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Meta {
    /// Who made it, when, its series, website, age ratings, and the ids of other
    /// places, from Wikidata.
    pub identity: Option<wikidata::Identity>,
    /// A few lines about it from Wikipedia.
    pub about: Option<wikipedia::About>,
    /// Known vulnerabilities in the version on offer.
    pub security: Option<security::Security>,
    pub scorecard: Option<scorecard::Scorecard>,
    pub anti_features: Option<antifeatures::AntiFeatures>,
    /// Whether the version on offer is still supported, and until when.
    pub support: Option<eol::Support>,
    /// The newest version any repository packages.
    pub newest: Option<repology::Newest>,
    /// ProtonDB's summary of how a game runs on Linux.
    pub proton: Option<protondb::Proton>,
    /// Whether it runs natively on Apple's chips, through Rosetta 2, or was reported not to.
    pub apple_chips: Option<arm::Report>,
    /// Pictures from SteamGridDB, for a game whose store has none.
    pub art: Option<steamgriddb::Art>,
    pub prices: Option<prices::Prices>,
    /// What the person has seen it cost, where it is a favourite (see [`prices::note`]).
    pub seen: Option<prices::Seen>,
    /// Where its makers take money for it, by their own word.
    pub funding: Option<funding::Funding>,
    /// How many people looked it up on Wikipedia last month.
    pub views: Option<pageviews::Views>,
    /// Leaks of accounts at its service.
    pub breaches: Option<breaches::Breaches>,
    /// How its service's terms are graded.
    pub terms: Option<terms::Terms>,
    /// Whether an account at its service can have a second step.
    pub two_step: Option<two_step::TwoStep>,
    /// How hard an account at its service is to delete.
    pub leaving: Option<leaving::Leaving>,
    /// Whether attackers are known to have used a flaw in it.
    pub attacked: Option<attacked::Attacked>,
    /// Whether IzzyOnDroid built the file on offer again from its code.
    pub rebuilt: Option<rebuilt::Rebuilt>,
    /// The trackers whose code the file on offer names, seen without fetching it whole.
    pub trackers: Option<crate::trackers::Trackers>,
    /// What was seen in the file itself when it was last fetched here (see
    /// [`crate::looked`]): who signed it, and the trackers in it. The device's own word.
    pub looked: Option<crate::looked::Looked>,
    /// Privacy Guides recommends it.
    pub recommended: Option<recommended::Recommended>,
    /// Nothing was matched by an id or by two facts: these may be it, for the person
    /// to choose from (at most three). Empty once matched or chosen.
    pub candidates: Vec<Candidate>,
}

impl Meta {
    /// Take away what these places said: for what is [`kept`], where the person has
    /// switched some of them off since.
    pub fn leave_out(&mut self, places: &[Section]) {
        for place in places {
            clear(self, *place);
        }
    }
}

/// One thing the app might be, for "Which of these is it?".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    /// Its Wikidata item (`Q3182559`): what [`choose`] keeps.
    pub item: String,
    pub name: String,
    /// Wikidata's line about it ("2020 video game").
    pub description: String,
    pub year: Option<u16>,
    /// Its Wikidata page, for the person to look at.
    pub link: String,
}

/// The parts of [`Meta`], each fetched and kept by itself, and each asked of one place:
/// Wikidata, Wikipedia, OSV.dev, OpenSSF Scorecard, F-Droid's records, endoflife.date,
/// Repology, ProtonDB, SteamGridDB, IsThereAnyDeal and others (`data/SOURCES.md` has them all).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Section {
    Identity,
    About,
    Security,
    Scorecard,
    AntiFeatures,
    Support,
    Newest,
    Proton,
    AppleChips,
    Art,
    Prices,
    Funding,
    Views,
    Breaches,
    Terms,
    TwoStep,
    Leaving,
    Attacked,
    Rebuilt,
    Trackers,
}

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;

impl Section {
    pub const ALL: [Section; 20] = [
        Section::Identity,
        Section::About,
        Section::Security,
        Section::Scorecard,
        Section::AntiFeatures,
        Section::Support,
        Section::Newest,
        Section::Proton,
        Section::AppleChips,
        Section::Art,
        Section::Prices,
        Section::Funding,
        Section::Views,
        Section::Breaches,
        Section::Terms,
        Section::TwoStep,
        Section::Leaving,
        Section::Attacked,
        Section::Rebuilt,
        Section::Trackers,
    ];

    fn key(self) -> &'static str {
        match self {
            Section::Identity => "identity",
            Section::About => "about",
            Section::Security => "security",
            Section::Scorecard => "scorecard",
            Section::AntiFeatures => "anti-features",
            Section::Support => "support",
            Section::Newest => "newest",
            Section::Proton => "proton",
            Section::AppleChips => "apple-chips",
            Section::Art => "art",
            Section::Prices => "prices",
            Section::Funding => "funding",
            Section::Views => "views",
            Section::Breaches => "breaches",
            Section::Terms => "terms",
            Section::TwoStep => "two-step",
            Section::Leaving => "leaving",
            Section::Attacked => "attacked",
            Section::Rebuilt => "rebuilt",
            Section::Trackers => "trackers",
        }
    }

    /// How long what was found (or that nothing was) is believed before asking again.
    /// Vulnerabilities, versions and prices change within days; who made a game and
    /// what Wikipedia says of it seldom do; Scorecard scans once a week.
    pub fn every(self) -> u64 {
        match self {
            Section::Identity | Section::About => 7 * DAY,
            Section::Scorecard | Section::Support | Section::AppleChips => 3 * DAY,
            Section::Security | Section::AntiFeatures | Section::Newest | Section::Proton => DAY,
            Section::Art => 30 * DAY,
            Section::Prices => 6 * HOUR,
            Section::Funding => 7 * DAY,
            // (And whenever another month is over, see `inputs_of`.)
            Section::Views => 7 * DAY,
            // (The lists these are looked up in are themselves fetched once a day.)
            Section::Breaches | Section::Attacked | Section::Rebuilt => DAY,
            Section::Terms | Section::TwoStep | Section::Leaving => 7 * DAY,
            // A file does not change: another one on offer is asked about at once.
            Section::Trackers => 30 * DAY,
        }
    }
}

/// After a place could not be asked (offline, refused, too busy), how long before it
/// is asked again: not at every page opened meanwhile.
const AFTER_FAILING: u64 = HOUR;

/// What is kept of one app: its [`Meta`], and for each part when it was asked, what
/// it was asked for, and when asking last failed.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Record {
    meta: Meta,
    checked: BTreeMap<String, u64>,
    asked_for: BTreeMap<String, String>,
    failed: BTreeMap<String, u64>,
}

impl Record {
    fn read(file: &Path) -> Record {
        std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    fn write(&self, file: &Path) {
        write_whole(file, self);
    }

    /// Whether `section` should be asked now: never asked for this, or long enough ago.
    fn due(&self, section: Section, inputs: &str, now: u64) -> bool {
        let key = section.key();
        if self.failed.get(key).is_some_and(|at| now.saturating_sub(*at) < AFTER_FAILING) {
            return false;
        }
        if self.asked_for.get(key).map(String::as_str) != Some(inputs) {
            return true;
        }
        self.checked.get(key).is_none_or(|at| now.saturating_sub(*at) >= section.every())
    }

    fn done(&mut self, section: Section, inputs: &str, now: u64) {
        self.checked.insert(section.key().to_string(), now);
        self.asked_for.insert(section.key().to_string(), inputs.to_string());
        self.failed.remove(section.key());
    }

    /// It was answered, but not all of it: asked again as though it had failed, not only
    /// when it has grown old.
    fn soon_again(&mut self, section: Section, now: u64) {
        // (Not as failed: another question, as after the person said which app it is, does not
        // wait.)
        self.checked.insert(section.key().to_string(), (now + AFTER_FAILING).saturating_sub(section.every()));
    }

    fn failed(&mut self, section: Section, now: u64) {
        self.failed.insert(section.key().to_string(), now);
    }

    /// Take away what a section held, and that it was ever asked: when there is something to
    /// ask it by again, it is asked, and does not pass for having found nothing.
    fn forget(&mut self, section: Section) {
        clear(&mut self.meta, section);
        self.checked.remove(section.key());
        self.asked_for.remove(section.key());
    }

    /// Take away what was found of another file or version than the one on offer. The rest
    /// of what is kept says which version it is of, or is of none; these say "this file" and
    /// "this version", so an older one's are not shown while the new one is asked about.
    fn only_of_offer(&mut self, known: &Known) {
        for section in [Section::Rebuilt, Section::Trackers, Section::Attacked] {
            let inputs = match section {
                Section::Attacked => Some(attacked::inputs(known, self.meta.security.as_ref())),
                _ => file_inputs(section, known),
            };
            if self.asked_for.get(section.key()) != inputs.as_ref() {
                self.forget(section);
            }
        }
    }
}

/// Keep `what` in `file`: written beside it, then put into place, so that what is there is
/// always whole.
pub(crate) fn write_whole(file: &Path, what: &impl Serialize) {
    let Ok(text) = serde_json::to_vec(what) else { return };
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let partial = file.with_extension("part");
    if std::fs::write(&partial, text).is_ok() && std::fs::rename(&partial, file).is_err() {
        let _ = std::fs::remove_file(&partial);
    }
}

/// The folder what is borrowed is kept in, in Crumpet's cache folder: `dir` of [`gather`]
/// and [`kept`].
pub fn folder(cache: &Path) -> PathBuf {
    cache.join("meta")
}

/// The file one app's facts are kept in, in `dir`.
pub(crate) fn record_file(dir: &Path, app: &str) -> PathBuf {
    use sha2::{Digest, Sha256};
    dir.join(format!("{}.json", &crate::http::hex(&Sha256::digest(app.as_bytes()))[..32]))
}

/// What was found of an app before, from the device alone: nothing is asked, so a
/// page can show it at once. `dir` is the folder [`gather`] keeps it in.
pub fn kept(dir: &Path, known: &Known) -> Option<Meta> {
    let file = record_file(dir, &known.app);
    let own = own(dir, known);
    let any = own.looked.is_some() || own.recommended.is_some();
    (any || file.exists()).then(|| Meta {
        looked: own.looked,
        recommended: own.recommended,
        ..{
            let mut record = Record::read(&file);
            record.only_of_offer(known);
            record.meta
        }
    })
}

/// What is known without asking anyone: what was seen in the app's own file, and the list
/// that comes with Crumpet Fetch.
fn own(dir: &Path, known: &Known) -> Meta {
    let mut looked = crate::looked::kept(dir, &known.app);
    // The trackers in the file that was fetched are not those in another on offer now.
    if let (Some(looked), Some(apk)) = (&mut looked, &known.apk) {
        let same = match &apk.sha256 {
            Some(sha256) => looked.sha256.eq_ignore_ascii_case(sha256),
            // (Some put a new file in the place of the last, at the same address.)
            None => looked.url == apk.url && (looked.size == apk.size || looked.size == 0 || apk.size == 0),
        };
        if !same {
            looked.trackers = None;
        }
    }
    Meta { looked, recommended: recommended::of(known), ..Meta::default() }
}

/// Everything there is about an app: what is kept, with each part that is due asked
/// again (see [`Section::every`]). `partial` is told the whole as it is each time a
/// part comes in, so a page can show the first while the rest are asked. A part whose
/// place could not be asked keeps what was found before.
///
/// It takes as long as the places take to answer: call it away from the interface,
/// when the app's page is opened. Nothing is asked of a place that said to wait
/// (see `Http::spent`).
pub fn gather(http: &dyn Http, dir: &Path, known: &Known, ask: &Ask, partial: &(dyn Fn(&Meta) + Sync)) -> Meta {
    let ask = &Ask { apple_chips: ask.apple_chips || arm::here(), ..ask.clone() };
    gather_at(http, dir, known, ask, crate::library::now_unix(), partial)
}

fn gather_at(
    http: &dyn Http,
    dir: &Path,
    known: &Known,
    ask: &Ask,
    now: u64,
    partial: &(dyn Fn(&Meta) + Sync),
) -> Meta {
    let file = record_file(dir, &known.app);
    let mut record = Record::read(&file);
    // Kept on the device by the price watch, not asked of anyone.
    record.meta.seen = prices::seen(&ask.price_record, &known.app);
    // Nothing is kept of a place the person switched off, not even that it once could not be
    // reached: switched on again, it is asked at once.
    for section in &ask.leave_out {
        record.forget(*section);
        record.failed.remove(section.key());
    }
    let own = own(dir, known);
    (record.meta.looked, record.meta.recommended) = (own.looked, own.recommended);
    record.only_of_offer(known);
    let choice = chosen(&ask.choices, &known.app);
    let ask_repology = !ask.leave_out.contains(&Section::Newest);
    // What Repology could have helped to find (by a package of the app) is looked for again
    // once it may be asked.
    let missed = !ask_repology && !known.packages.is_empty();
    let without = |inputs: String| if missed { format!("{inputs}|without Repology") } else { inputs }; // (not shown)
    let inputs = without(wikidata::inputs(known, &ask.language, choice.as_ref()));
    if !ask.leave_out.contains(&Section::Identity) && record.due(Section::Identity, &inputs, now) {
        match wikidata::identify(http, known, &ask.language, choice.as_ref(), ask_repology) {
            Ok(mut found) => {
                let unsure =
                    found.identity.as_mut().is_some_and(|identity| std::mem::take(&mut identity.channels_unsure));
                // (Its makers' channels known from before stay where they did not all come.)
                if let (true, Some(now), Some(before)) = (unsure, &mut found.identity, &record.meta.identity) {
                    if now.item == before.item && before.ids.youtube.len() > now.ids.youtube.len() {
                        now.ids.youtube = before.ids.youtube.clone();
                    }
                }
                record.meta.identity = found.identity;
                record.meta.candidates = found.candidates;
                record.done(Section::Identity, &inputs, now);
                if unsure {
                    record.soon_again(Section::Identity, now);
                }
            }
            Err(_) => record.failed(Section::Identity, now),
        }
        partial(&record.meta);
    }
    let ids = Ids::of(known, record.meta.identity.as_ref());
    let identity = record.meta.identity.clone();
    let site = service::site_of(known, identity.as_ref());
    let shared = std::sync::Mutex::new(record);
    let place = Place { http, dir, now, site: site.as_ref() };
    std::thread::scope(|scope| {
        // (Whether attackers use a flaw is asked last, of the flaws found here.)
        let asked = |section: &Section| *section != Section::Attacked && !ask.leave_out.contains(section);
        for section in Section::ALL.into_iter().skip(1).filter(asked) {
            let inputs = inputs_of(section, known, &ids, identity.as_ref(), ask, site.as_ref());
            let by_package = section == Section::Support && ids.repology.is_none();
            let inputs = if by_package { inputs.map(without) } else { inputs };
            let Some(inputs) = inputs else {
                // Nothing to ask it with: whatever was there is not this app's. (Forgotten, and
                // not only cleared: known again by the same item, the app is asked about at once.)
                shared.lock().unwrap_or_else(|e| e.into_inner()).forget(section);
                continue;
            };
            if !shared.lock().unwrap_or_else(|e| e.into_inner()).due(section, &inputs, now) {
                continue;
            }
            let (shared, ids, identity, place) = (&shared, &ids, identity.as_ref(), &place);
            scope.spawn(move || {
                let found = fetch(section, place, known, ids, identity, ask);
                let mut record = shared.lock().unwrap_or_else(|e| e.into_inner());
                match found {
                    Ok(found) => {
                        found.put(&mut record.meta);
                        record.done(section, &inputs, now);
                        // (Which flaws attackers use was asked of the ones known before.)
                        record.only_of_offer(known);
                    }
                    Err(_) => record.failed(section, now),
                }
                partial(&record.meta);
            });
        }
    });
    let mut record = shared.into_inner().unwrap_or_else(|e| e.into_inner());
    // Last, because it goes by the vulnerabilities just found.
    let cves = attacked::cves(known, record.meta.security.as_ref());
    let inputs = attacked::inputs(known, record.meta.security.as_ref());
    if !ask.leave_out.contains(&Section::Attacked) && record.due(Section::Attacked, &inputs, now) {
        match attacked::fetch(http, dir, now, known, &cves) {
            Ok(found) => {
                record.meta.attacked = found;
                record.done(Section::Attacked, &inputs, now);
            }
            Err(_) => record.failed(Section::Attacked, now),
        }
        partial(&record.meta);
    }
    record.write(&file);
    record.meta
}

/// The ids every place after Wikidata is asked by: the app's own first, then those
/// Wikidata's item gave, each with how it was come by.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ids {
    pub steam: Option<(String, Matched)>,
    pub gog: Option<(String, Matched)>,
    pub repository: Option<(String, Matched)>,
    pub fdroid: Option<(String, Matched)>,
    pub repology: Option<(String, Matched)>,
    pub steamgriddb: Option<(String, Matched)>,
    pub itad: Option<(String, Matched)>,
}

impl Ids {
    pub fn of(known: &Known, identity: Option<&wikidata::Identity>) -> Ids {
        let own = |value: &Option<String>, how: Matched| value.clone().map(|value| (value, how));
        let theirs = |value: Option<&String>| value.cloned().map(|value| (value, Matched::Wikidata));
        let ids = identity.map(|identity| &identity.ids);
        Ids {
            steam: own(&known.steam, Matched::SteamId).or_else(|| theirs(ids.and_then(|ids| ids.steam.as_ref()))),
            gog: own(&known.gog, Matched::GogId).or_else(|| theirs(ids.and_then(|ids| ids.gog.as_ref()))),
            repository: own(&known.repository, Matched::Repository)
                .or_else(|| theirs(ids.and_then(|ids| ids.repository.as_ref()))),
            fdroid: own(&known.fdroid, Matched::Itself),
            repology: theirs(ids.and_then(|ids| ids.repology.as_ref())),
            steamgriddb: theirs(ids.and_then(|ids| ids.steamgriddb.as_ref())),
            itad: theirs(ids.and_then(|ids| ids.itad.as_ref())),
        }
    }
}

/// What every section is asked through: the network, where whole lists are kept, the time,
/// and the website of the app's service.
struct Place<'a> {
    http: &'a dyn Http,
    dir: &'a Path,
    now: u64,
    site: Option<&'a (String, Matched)>,
}

/// What a section is asked with, as words to compare with last time's: `None` where
/// the app has nothing to ask it by (no Steam id for ProtonDB).
fn inputs_of(
    section: Section,
    known: &Known,
    ids: &Ids,
    identity: Option<&wikidata::Identity>,
    ask: &Ask,
    site: Option<&(String, Matched)>,
) -> Option<String> {
    let id = |slot: &Option<(String, Matched)>| slot.as_ref().map(|(id, _)| id.clone());
    match section {
        Section::Identity => None,
        Section::About => identity.map(|identity| format!("{}|{}", identity.item, ask.language)),
        Section::Security => {
            let repository = id(&ids.repository).unwrap_or_default();
            let ecosystems: Vec<String> = known.ecosystems.iter().map(|(e, n, v)| format!("{e}/{n}@{v}")).collect();
            (!known.version.is_empty() && (!repository.is_empty() || !ecosystems.is_empty()))
                .then(|| format!("{}|{repository}|{}", known.version, ecosystems.join(",")))
                .or_else(|| (!ecosystems.is_empty()).then(|| ecosystems.join(",")))
        }
        Section::Scorecard => id(&ids.repository).filter(|url| url.starts_with("https://github.com/")),
        Section::AntiFeatures => id(&ids.fdroid),
        Section::Support => {
            let name =
                id(&ids.repology).or_else(|| repology::guessable(known).map(|(repo, name)| format!("{repo}/{name}")));
            name.map(|name| format!("{name}|{}", known.version))
        }
        Section::Newest => {
            id(&ids.repology).or_else(|| repology::guessable(known).map(|(repo, name)| format!("{repo}/{name}")))
        }
        Section::Proton => id(&ids.steam),
        Section::AppleChips => arm::inputs(known, ids, identity).filter(|_| ask.apple_chips),
        Section::Art => {
            let key = ask.steamgriddb_key.as_deref().filter(|key| !key.trim().is_empty())?;
            let game = id(&ids.steamgriddb).or_else(|| id(&ids.steam))?;
            // Only for a game whose store has no such pictures of its own.
            (!known.has_art).then(|| format!("{game}|{}", key.len()))
        }
        Section::Prices => {
            // Only with the person's own IsThereAnyDeal key.
            let key = ask.itad_key.as_deref().filter(|key| !key.trim().is_empty())?;
            let game = id(&ids.steam)?;
            Some(format!("{game}|{}|{}", ask.country, key.len()))
        }
        Section::Funding => id(&ids.repository).filter(|url| url.starts_with("https://github.com/")),
        Section::Views => {
            let (code, title) = pageviews::article(identity?, &ask.language)?;
            Some(format!("{code}|{title}|{}", pageviews::last_month(crate::library::now_unix())))
        }
        Section::Breaches | Section::Terms | Section::TwoStep | Section::Leaving => site.map(|(host, _)| host.clone()),
        // Asked by itself, after the rest.
        Section::Attacked => None,
        Section::Rebuilt | Section::Trackers => file_inputs(section, known),
    }
}

/// The same for what goes by the file on offer alone.
fn file_inputs(section: Section, known: &Known) -> Option<String> {
    let apk = known.apk.as_ref()?;
    match section {
        Section::Rebuilt => apk.sha256.clone(),
        Section::Trackers => Some(apk).filter(|apk| apk.size > 0).map(|apk| {
            // (By its checksum too: some put a new file in the place of the last.)
            format!("{}|{}|{}", apk.url, apk.size, apk.sha256.as_deref().unwrap_or_default())
        }),
        _ => None,
    }
}

/// Take away what a section held.
fn clear(meta: &mut Meta, section: Section) {
    match section {
        Section::Identity => {
            meta.identity = None;
            meta.candidates.clear();
        }
        Section::About => meta.about = None,
        Section::Security => meta.security = None,
        Section::Scorecard => meta.scorecard = None,
        Section::AntiFeatures => meta.anti_features = None,
        Section::Support => meta.support = None,
        Section::Newest => meta.newest = None,
        Section::Proton => meta.proton = None,
        Section::AppleChips => meta.apple_chips = None,
        Section::Art => meta.art = None,
        Section::Prices => meta.prices = None,
        Section::Funding => meta.funding = None,
        Section::Views => meta.views = None,
        Section::Breaches => meta.breaches = None,
        Section::Terms => meta.terms = None,
        Section::TwoStep => meta.two_step = None,
        Section::Leaving => meta.leaving = None,
        Section::Attacked => meta.attacked = None,
        Section::Rebuilt => meta.rebuilt = None,
        Section::Trackers => meta.trackers = None,
    }
}

/// One section's answer: what it found, `None` where the place has nothing of the app.
enum Found {
    About(Option<wikipedia::About>),
    Security(Option<security::Security>),
    Scorecard(Option<scorecard::Scorecard>),
    AntiFeatures(Option<antifeatures::AntiFeatures>),
    Support(Option<eol::Support>),
    Newest(Option<repology::Newest>),
    Proton(Option<protondb::Proton>),
    AppleChips(Option<arm::Report>),
    Art(Option<Box<steamgriddb::Art>>),
    Prices(Option<prices::Prices>),
    Funding(Option<funding::Funding>),
    Views(Option<pageviews::Views>),
    Breaches(Option<breaches::Breaches>),
    Terms(Option<terms::Terms>),
    TwoStep(Option<two_step::TwoStep>),
    Leaving(Option<leaving::Leaving>),
    Rebuilt(Option<rebuilt::Rebuilt>),
    Trackers(Option<crate::trackers::Trackers>),
}

impl Found {
    fn put(self, meta: &mut Meta) {
        match self {
            Found::About(found) => meta.about = found,
            Found::Security(found) => meta.security = found,
            Found::Scorecard(found) => meta.scorecard = found,
            Found::AntiFeatures(found) => meta.anti_features = found,
            Found::Support(found) => meta.support = found,
            Found::Newest(found) => meta.newest = found,
            Found::Proton(found) => meta.proton = found,
            Found::AppleChips(found) => meta.apple_chips = found,
            Found::Art(found) => meta.art = found.map(|art| *art),
            Found::Prices(found) => meta.prices = found,
            Found::Funding(found) => meta.funding = found,
            Found::Views(found) => meta.views = found,
            Found::Breaches(found) => meta.breaches = found,
            Found::Terms(found) => meta.terms = found,
            Found::TwoStep(found) => meta.two_step = found,
            Found::Leaving(found) => meta.leaving = found,
            Found::Rebuilt(found) => meta.rebuilt = found,
            Found::Trackers(found) => meta.trackers = found,
        }
    }
}

fn fetch(
    section: Section,
    place: &Place,
    known: &Known,
    ids: &Ids,
    identity: Option<&wikidata::Identity>,
    ask: &Ask,
) -> crate::Result<Found> {
    let http = place.http;
    Ok(match section {
        Section::Identity | Section::Attacked => {
            return Err(crate::Error::Unsupported("asked by itself".into())); // (not shown)
        }
        // Wikipedia's article is found through the item, which is read first.
        Section::About => match identity {
            Some(identity) => Found::About(wikipedia::about(http, identity, &ask.language)?),
            None => Found::About(None),
        },
        Section::Security => Found::Security(security::check(http, known, ids)?),
        Section::Scorecard => Found::Scorecard(scorecard::fetch(http, ids)?),
        Section::AntiFeatures => Found::AntiFeatures(antifeatures::fetch(http, ids)?),
        Section::Support => {
            // (Which project it is may have to be asked of Repology.)
            Found::Support(eol::support(http, known, ids, !ask.leave_out.contains(&Section::Newest))?)
        }
        Section::Newest => Found::Newest(repology::newest(http, known, ids)?),
        Section::Proton => Found::Proton(protondb::summary(http, ids)?),
        Section::AppleChips => Found::AppleChips(arm::report(http, place.dir, known, ids, identity, place.now)?),
        Section::Art => {
            Found::Art(steamgriddb::art(http, ids, ask.steamgriddb_key.as_deref().unwrap_or(""))?.map(Box::new))
        }
        Section::Prices => Found::Prices(prices::prices(http, ids, ask)?),
        Section::Funding => Found::Funding(funding::fetch(http, ids)?),
        Section::Views => match identity {
            Some(identity) => {
                Found::Views(pageviews::fetch(http, identity, &ask.language, crate::library::now_unix())?)
            }
            None => Found::Views(None),
        },
        Section::Breaches => Found::Breaches(match place.site {
            Some(site) => breaches::fetch(http, place.dir, place.now, site)?,
            None => None,
        }),
        Section::Terms => Found::Terms(match place.site {
            Some(site) => terms::fetch(http, site)?,
            None => None,
        }),
        Section::TwoStep => Found::TwoStep(match place.site {
            Some(site) => two_step::fetch(http, place.dir, place.now, site)?,
            None => None,
        }),
        Section::Leaving => Found::Leaving(match place.site {
            Some(site) => leaving::fetch(http, place.dir, place.now, site)?,
            None => None,
        }),
        Section::Rebuilt => Found::Rebuilt(match &known.apk {
            Some(apk) => rebuilt::fetch(http, apk)?,
            None => None,
        }),
        Section::Trackers => Found::Trackers(match &known.apk {
            Some(apk) => {
                let contents = crate::apk::contents_at(http, &apk.url, apk.size, apk.sha256.as_deref())?;
                contents.and_then(|contents| crate::trackers::in_parts(&contents))
            }
            None => None,
        }),
    })
}

/// The person's choice among the candidates for an app: a Wikidata item, or that it
/// is none of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Item(String),
    None,
}

/// Where the person's choices among candidates are kept: in Crumpet's settings folder,
/// shared by every client, since they are the person's word and not a cache.
pub fn choices_file(config: &Path) -> PathBuf {
    config.join("meta-choices.json")
}

/// Where what the person's favourites were seen to cost is kept (see [`prices::note`]).
pub fn price_record_file(config: &Path) -> PathBuf {
    config.join("prices-seen.json")
}

/// What the person chose for `app`, if they did.
pub fn chosen(file: &Path, app: &str) -> Option<Choice> {
    let all: BTreeMap<String, String> =
        std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    all.get(app).map(|item| if item.is_empty() { Choice::None } else { Choice::Item(item.clone()) })
}

/// Keep the person's choice for `app`: one of its candidates' items, `Choice::None`
/// for "none of these", or `None` to forget the choice and match afresh. The next
/// [`gather`] goes by it.
pub fn choose(file: &Path, app: &str, choice: Option<Choice>) -> crate::Result<()> {
    let mut all: BTreeMap<String, String> =
        std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    match choice {
        Some(Choice::Item(item)) if wikidata::is_item(&item) => {
            all.insert(app.to_string(), item);
        }
        Some(Choice::Item(item)) => return Err(crate::Error::Parse(format!("\"{item}\" is not a Wikidata item"))), // (not shown)
        Some(Choice::None) => {
            all.insert(app.to_string(), String::new());
        }
        None => {
            all.remove(app);
        }
    }
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let partial = file.with_extension("part");
    std::fs::write(&partial, serde_json::to_vec_pretty(&all)?)?;
    std::fs::rename(&partial, file)?;
    Ok(())
}

/// Whether a place said to wait and has not yet said it may be asked again (see
/// `Http::spent`), by the host or the name it is known under.
fn waiting(http: &dyn Http, url: &str) -> bool {
    // Named as the client names it: "ProtonDB", or the host where it knows no name.
    let named = crate::http::store_at(url);
    let now = crate::library::now_unix();
    http.spent().iter().any(|spent| spent.until > now && spent.source == named)
}

/// GET through `http` unless the place said to wait.
fn get(http: &dyn Http, url: &str) -> crate::Result<String> {
    if waiting(http, url) {
        let source = "a metadata source"; // (not shown)
        return Err(crate::Error::RateLimited { source, hint: String::new() });
    }
    http.get(url)
}

/// Letters and digits only, in lower case, for comparing names as people write them
/// ("Heroes of Might & Magic III" and "heroes of might and magic iii").
pub fn plain_name(name: &str) -> String {
    let lower = name.to_lowercase().replace('&', " and ");
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty() && !["the", "tm", "r"].contains(word))
        .collect();
    words.concat()
}

#[cfg(test)]
mod tests;
