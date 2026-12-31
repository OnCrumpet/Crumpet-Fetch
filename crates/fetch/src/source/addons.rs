//! What other players made for a game: add-ons for World of Warcraft, from their
//! projects on GitHub, and mods for games on Steam, from Thunderstore and from lists that a
//! game's players keep. Each has a page of its own here, and says which game it is for. (Which
//! games there are is in [`crate::addons::games`]; the lists, each with what it allows, are in
//! the modules below: `balatro`, `hollow_knight`, `kerbal`, `luanti`.)
//!
//! **Thunderstore is switched off** (see `AddOns::asking_thunderstore`): it says nowhere
//! whether an app that earns money may read its lists, and its `robots.txt` asks programs to
//! keep out of `/api/` [read on 2026-12-29]. No request goes there until it has said yes.
//!
//! Endpoints used, none of them asked with a sign-in of the person's to Thunderstore,
//! which needs none [seen on 2026-12-29]:
//! * `GET /search/repositories?q=...` at GitHub, and what [`super::github`] asks of a
//!   project.
//! * `GET github.com/<owner>/<repo>/releases/latest/download/release.json`: what
//!   BigWigs' packager, which most add-ons on GitHub are put together with, says of a
//!   release's files. It is a download and not a request to GitHub's API, whose sixty an
//!   hour would not last for one list.
//! * `GET /api/cyberstorm/listing/<community>/?ordering=most-downloaded&q=...`, twenty at a
//!   time, `/api/cyberstorm/listing/<community>/<whose>/<name>/` and
//!   `/api/cyberstorm/package/<whose>/<name>/...` at Thunderstore. They are what its own
//!   website asks, and are not among the documented ones. Those can't be searched by name
//!   (`/api/experimental/package/` takes no notice of `q`), and answer a handful of
//!   requests with a check for browsers.

mod balatro;
mod hollow_knight;
mod kerbal;
mod luanti;

use super::github::{GitHub, Repo, SearchResponse};
use super::Source;
use crate::addons::games::{self, Game, Key, Site, GAMES};
use crate::addons::{is_meant, is_whole, Community, Package, Place, Warcraft};
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::model::{AppId, AppSummary, Asset, Beside, Release, SourceKind};
use crate::platform::{FormFactor, Os, Platform};
use crate::told::Told;
use serde::Deserialize;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

const GITHUB_SITE: &str = "https://github.com"; // (not shown)
const THUNDERSTORE: &str = "https://thunderstore.io"; // (not shown)

/// Well-known add-ons for World of Warcraft that publish on GitHub what is needed to
/// install them, with their names where the project is called something else. Most could
/// not be found otherwise: their owners filed them under no topic.
/// [Each one's `release.json` was read on 2026-12-29.]
const WELL_KNOWN: &[(&str, &str)] = &[
    // (not shown)
    ("BigWigsMods/BigWigs", ""),
    ("BigWigsMods/LittleWigs", ""),
    ("DeadlyBossMods/DeadlyBossMods", "Deadly Boss Mods"), // (not shown)
    ("WeakAuras/WeakAuras2", "WeakAuras"),
    ("Tercioo/Plater-Nameplates", ""),
    ("Nevcairiel/Bartender4", ""),
    ("Nevcairiel/Quartz", ""),
    ("Nevcairiel/Mapster", ""),
    ("Nevcairiel/GatherMate2", ""),
    ("Nevcairiel/HandyNotes", ""),
    ("Nnoggie/MythicDungeonTools", "Mythic Dungeon Tools"), // (not shown)
    ("RaiderIO/raiderio-addon", "Raider.IO"),
    ("simulationcraft/simc-addon", "SimulationCraft"),
    ("ATTWoWAddon/AllTheThings", "All The Things"), // (not shown)
    ("Total-RP/Total-RP-3", ""),
    ("kemayo/wow-silverdragon", "SilverDragon"),
    ("funkydude/BugSack", ""),
    ("Xruptor/BagSync", ""),
    ("teelolws/EditModeExpanded", "Edit Mode Expanded"), // (not shown)
    ("NumyAddon/TalentTreeTweaks", "Talent Tree Tweaks"), // (not shown)
    ("p3lim-wow/QuickQuest", ""),
    ("p3lim-wow/ExtraQuestButton", "Extra Quest Button"), // (not shown)
    ("tullamods/OmniCC", ""),
    ("tullamods/Dominos", ""),
    ("Questie/Questie", ""),
    ("enderneko/Cell", ""),
    ("michaelnpsp/Grid2", ""),
    ("kesava-wow/kuinameplates2", "Kui Nameplates"), // (not shown)
    ("ascott18/TellMeWhen", ""),
    ("SavedInstances/SavedInstances", ""),
    ("SFX-WoW/Masque", ""),
    ("0xbs/premade-groups-filter", ""),
];

/// The topics the owners of such projects use, the commonest first.
/// [2954 and 982 projects on 2026-12-29, with none at all that has only
/// `world-of-warcraft` and is well known.]
const TOPICS: [&str; 2] = ["wow-addon", "world-of-warcraft-addon"]; // (not shown)

/// What marks a project as made for somebody else's copy of the game's servers, or as
/// something other than an add-on. World of Warcraft as Blizzard runs it has no use for it.
const NOT_FOR_IT: &[&str] = &[
    // (not shown)
    "private-server",
    "warmane",
    "turtle-wow",
    "wotlk-backport",
    "mop-backport",
    "wotlk-335a",
    "wow-335a",
    "dll-injection",
];
const NOT_FOR_IT_IN_WORDS: &[&str] = &["3.3.5", "private server", "turtle wow", "warmane", "ascension"]; // (not shown)

/// Programs that people at Thunderstore manage their mods with, listed in every community.
const MANAGERS: [(&str, &str); 2] = [("ebkr", "r2modman"), ("Kesomannen", "GaleModManager")]; // (not shown)

/// How many of Thunderstore's pages of twenty a list goes through.
const PAGES: usize = 3;
const PER_PAGE: usize = 20;
/// How many projects GitHub is asked to name at a time.
const ON_A_PAGE: usize = 50;
/// How many projects are asked at once what they publish.
const ASKED_AT_ONCE: usize = 12;
/// How many releases, newest first, are looked into for one that can be installed.
const LOOKED_INTO: usize = 3;
/// What says which file of a release is for which version of the game.
const PACKED: &str = "release.json"; // (not shown)

const NOT_FOR_THESE: &str =
    "This add-on is for versions of World of Warcraft that add-ons can't be put into from here yet.";

/// Said where nothing its maker published can be put into the game from here.
pub const NOT_FROM_HERE: &str = "This add-on can't be installed from here.";

/// How many stars a project has that a search shows without having looked into it. [A
/// guess: of those with fewer, most are somebody's own.]
const STARS: u32 = 5;

/// What a search has besides the name: "wow addons", "mods for valheim".
pub(super) const GENERIC: &[&str] =
    &["addon", "addons", "add", "on", "ons", "mod", "mods", "plugin", "plugins", "for", "the"]; // (not shown)

pub struct AddOns {
    http: Arc<dyn Http>,
    github: GitHub,
    api: String,
    /// Projects that turned out to publish nothing to install here. (That something is not
    /// there is no answer that the cache keeps.)
    without: Mutex<HashSet<String>>,
    thunderstore: bool,
    /// The sites that are one list each.
    lists: Vec<(Site, Box<dyn OneList>)>,
}

/// A site that is one list of one game's add-ons, which is had whole and looked through
/// here. (An add-on's key says `whose` it is, and its `name`.)
trait OneList: Send + Sync {
    /// Everything on it that can be installed from here, the most used first, where the list
    /// says that. Asked for where it is not here yet, or is old.
    fn all(&self) -> Result<Vec<AppSummary>>;
    /// The same as far as it is here already. Nobody is asked.
    fn known(&self) -> Vec<AppSummary>;
    /// Does it come with Crumpet Fetch, so that `known` has it on every device? (The others
    /// are only where somebody looked at their game.)
    fn is_everywhere(&self) -> bool {
        false
    }
    /// The newest version of one.
    fn version(&self, whose: &str, name: &str) -> Option<String>;
    fn package(&self, id: AppId, whose: &str, name: &str, wanted: Option<&str>) -> Result<Package>;
    /// More about it than its summary.
    fn about(&self, whose: &str, name: &str) -> Result<Option<String>>;
}

/// These lists have the newest version of each add-on, and no other.
fn only_the_newest(wanted: Option<&str>, newest: &str) -> Result<()> {
    match wanted.filter(|wanted| *wanted != newest) {
        Some(wanted) => Err(Error::NotFound(format!("Version {wanted} of this add-on can no longer be downloaded."))),
        None => Ok(()),
    }
}

/// `release.json`, as BigWigs' packager attaches it to a release.
#[derive(Deserialize)]
struct Packed {
    #[serde(deserialize_with = "super::each")]
    releases: Vec<Zip>,
}

#[derive(Deserialize, Clone)]
struct Zip {
    #[serde(default)]
    version: Option<String>,
    filename: String,
    /// Without the libraries it needs, for those who have them already.
    #[serde(default)]
    nolib: bool,
    #[serde(default, deserialize_with = "super::each")]
    metadata: Vec<MadeFor>,
}

#[derive(Deserialize, Clone)]
struct MadeFor {
    flavor: String,
}

/// The version of the game that the packager means by this word. It has a word for each
/// expansion. Only one of them is what `_classic_` holds now, Mists of Pandaria: an add-on
/// for an earlier one is not loaded there. [The words are those of its own script, read on
/// 2026-12-29. `bcc` and `forever` are played in folders of their own, `_anniversary_` and
/// `_forever_`, which are not known here yet; `titan` is played in China alone.]
fn warcraft(flavor: &str) -> Option<Warcraft> {
    match flavor {
        "mainline" | "retail" => Some(Warcraft::Retail),
        "mists" => Some(Warcraft::Classic),
        "classic" | "classic_era" | "vanilla" => Some(Warcraft::ClassicEra), // (not shown)
        _ => None,
    }
}

impl Zip {
    fn made_for(&self) -> Vec<Warcraft> {
        let said: Vec<Warcraft> = self.metadata.iter().filter_map(|made| warcraft(&made.flavor)).collect();
        Warcraft::ALL.into_iter().filter(|version| said.contains(version)).collect()
    }
}

impl Packed {
    /// The file to install, and the versions of the game it is for: one for the game as it
    /// is today before one for the others (some projects make a file for each), then
    /// the one that is for the most of them. `None` where none is for a version known here.
    fn best(&self) -> Option<(&Zip, Vec<Warcraft>)> {
        self.releases
            .iter()
            .enumerate()
            .filter(|(_, zip)| !zip.nolib && zip.filename.to_ascii_lowercase().ends_with(".zip"))
            .map(|(at, zip)| (at, zip, zip.made_for()))
            .filter(|(_, _, made_for)| !made_for.is_empty())
            .max_by_key(|(at, _, made_for)| {
                (made_for.contains(&Warcraft::Retail), made_for.len(), std::cmp::Reverse(*at))
            })
            .map(|(_, zip, made_for)| (zip, made_for))
    }
}

#[derive(Deserialize)]
struct Listing {
    #[serde(default)]
    count: usize,
    #[serde(deserialize_with = "super::each")]
    results: Vec<Listed>,
}

/// A package at Thunderstore, in a list or on its own page.
#[derive(Deserialize)]
struct Listed {
    namespace: String,
    name: String,
    #[serde(default, deserialize_with = "super::or_nothing")]
    description: String,
    icon_url: Option<String>,
    download_count: Option<u64>,
    /// How many people like it.
    rating_count: Option<u64>,
    #[serde(default)]
    is_deprecated: bool,
    #[serde(default)]
    is_nsfw: bool,
    /// Of the newest version's file.
    size: Option<u64>,
    /// When its first version came out: in a list, and on its page.
    datetime_created: Option<String>,
    package_created: Option<String>,
    /// Only on its page.
    latest_version_number: Option<String>,
    website_url: Option<String>,
    #[serde(default, deserialize_with = "super::each")]
    dependencies: Vec<Needed>,
    #[serde(default)]
    dependency_count: usize,
}

#[derive(Deserialize)]
struct Needed {
    namespace: String,
    name: String,
    version_number: String,
}

#[derive(Deserialize)]
struct NeededPage {
    next: Option<String>,
    #[serde(deserialize_with = "super::each")]
    results: Vec<Needed>,
}

#[derive(Deserialize)]
struct Published {
    version_number: String,
    #[serde(default, deserialize_with = "super::or_nothing")]
    datetime_created: String,
    download_count: Option<u64>,
}

#[derive(Deserialize)]
struct Written {
    html: String,
}

/// What was typed, as this source reads it.
struct Asked {
    /// The game that is named in it.
    game: Option<&'static Game>,
    /// The rest, in small letters: what an add-on's name has to hold.
    words: Vec<String>,
}

/// Its words, in small letters, apart at everything that is no letter or digit.
pub(crate) fn words(text: &str) -> Vec<String> {
    let text = super::searched(text);
    text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_string).collect()
}

impl Asked {
    fn read(query: &str) -> Asked {
        let typed = words(query);
        let generic = |word: &String| GENERIC.contains(&word.as_str());
        for game in GAMES {
            for name in std::iter::once(game.name).chain(game.short.iter().copied()) {
                let name = words(name);
                let Some(at) = typed.windows(name.len()).position(|some| some == name.as_slice()) else { continue };
                let rest: Vec<String> = typed[..at].iter().chain(&typed[at + name.len()..]).cloned().collect();
                if game.everyday && !rest.iter().any(generic) {
                    continue;
                }
                // (The game's name and no more asks for the game: there is nothing to find.)
                return match rest.is_empty() {
                    true => Asked { game: None, words: Vec::new() },
                    false => {
                        Asked { game: Some(game), words: rest.into_iter().filter(|word| !generic(word)).collect() }
                    }
                };
            }
        }
        Asked { game: None, words: typed }
    }

    /// What was typed, without the game.
    fn typed(&self) -> String {
        self.words.join(" ")
    }

    /// Is it in this name? ("big wigs" is in "BigWigs", "quick slots" in
    /// "EquipmentAndQuickSlots".)
    fn is_in(&self, name: &str) -> bool {
        let name: String = words(name).concat();
        self.words.iter().all(|word| name.contains(word.as_str()))
    }
}

/// What a project is called, from its repository's name: "premade-groups-filter" is
/// Premade Groups Filter, and BigWigs is BigWigs.
fn title(repository: &str) -> String {
    if let Some((_, name)) =
        WELL_KNOWN.iter().find(|(project, name)| !name.is_empty() && project.eq_ignore_ascii_case(repository))
    {
        return name.to_string();
    }
    let name = repository.rsplit('/').next().unwrap_or(repository);
    let parts: Vec<&str> = name.split(['-', '_']).filter(|part| !part.is_empty()).collect();
    let says_nothing = |part: &&&str| !matches!(part.to_ascii_lowercase().as_str(), "wow" | "addon"); // (not shown)
    let telling: Vec<&str> = parts.iter().filter(says_nothing).copied().collect();
    let kept = if telling.is_empty() { parts } else { telling };
    let small = !name.contains(|c: char| c.is_ascii_uppercase());
    let said = |part: &str| match small {
        true => part[..1].to_ascii_uppercase() + &part[1..],
        false => part.to_string(),
    };
    kept.iter().map(|part| said(part)).collect::<Vec<_>>().join(" ")
}

/// A release's version, from its tag: some put a word before it ("bundle/v12.23.0").
fn version(tag: &str) -> &str {
    tag.rsplit('/').next().filter(|last| !last.is_empty()).unwrap_or(tag)
}

pub(super) fn day(stamp: Option<&str>) -> Option<String> {
    let day = stamp?.get(..10)?;
    (day.len() == 10 && day.chars().all(|c| c.is_ascii_digit() || c == '-')).then(|| day.to_string())
}

/// Is it for the game as Blizzard runs it, by the project's own words?
fn for_the_game(repo: &Repo) -> bool {
    let said = format!("{} {}", repo.full_name, repo.description.as_deref().unwrap_or_default()).to_lowercase();
    !repo.topics.iter().any(|topic| NOT_FOR_IT.contains(&topic.as_str()))
        && !NOT_FOR_IT_IN_WORDS.iter().any(|word| said.contains(word))
}

fn well_known_query() -> String {
    let all: Vec<String> = WELL_KNOWN.iter().map(|(project, _)| format!("repo:{project}")).collect(); // (not shown)
    all.join(" ")
}

fn topic_query(topic: &str) -> String {
    format!("topic:{topic} fork:false archived:false") // (not shown)
}

fn nothing_there(id: &AppId) -> Error {
    Error::NotFound(format!("“{}” is not an add-on that is known here.", id.key))
}

/// The game an add-on for World of Warcraft is for.
fn world_of_warcraft() -> &'static Game {
    &GAMES[0]
}

impl AddOns {
    pub fn new(http: Arc<dyn Http>) -> AddOns {
        AddOns::with_api(http, &crate::http::github_api())
    }

    /// With another address for GitHub's API (a test server).
    pub fn with_api(http: Arc<dyn Http>, api: &str) -> AddOns {
        AddOns {
            github: GitHub::with_api(http.clone(), api).without_lists(),
            api: api.trim_end_matches('/').to_string(),
            lists: vec![
                (Site::BalatroIndex, Box::new(balatro::Balatro::new(http.clone()))),
                (Site::ModLinks, Box::new(hollow_knight::HollowKnight::new(http.clone()))),
                (Site::Ckan, Box::new(kerbal::Kerbal::new(http.clone(), None))),
                (Site::ContentDb, Box::new(luanti::Luanti::new(http.clone()))),
            ],
            http,
            without: Mutex::default(),
            thunderstore: false,
        }
    }

    /// Keep the lists that are large in this folder (the cache's), from one time to the next.
    pub fn kept_in(mut self, folder: &std::path::Path) -> AddOns {
        let kept = kerbal::Kerbal::new(self.http.clone(), Some(folder.join("ckan-kept.json"))); // (not shown)
        self.lists.retain(|(site, _)| *site != Site::Ckan);
        self.lists.push((Site::Ckan, Box::new(kept)));
        self
    }

    /// With Thunderstore too, which has to agree to it first (see above).
    #[cfg_attr(not(test), allow(dead_code))]
    fn asking_thunderstore(mut self) -> AddOns {
        self.thunderstore = true;
        self
    }

    /// Is this game's site one that is asked?
    fn asks_for(&self, game: &Game) -> bool {
        !matches!(game.site, Site::Thunderstore { .. }) || self.thunderstore
    }

    /// The one list this site is.
    fn list(&self, site: Site) -> Option<&dyn OneList> {
        self.lists.iter().find(|(one, _)| *one == site).map(|(_, list)| list.as_ref())
    }

    /// Those of the lists that are here already which somebody who named no game means by
    /// this (see `addons::is_meant`). A list that everybody has holds names that begin with
    /// "Reddit" and "Minecraft", and some that are "Solar" and "Soup": of one of those, the
    /// whole name, and from six letters on. ("Blueprint" is one of them, and may be meant. An
    /// app of the same name goes before it: see `addons::make_way_for_apps`.)
    fn known_on_lists(&self, typed: &str) -> Vec<AppSummary> {
        let of_one = |list: &dyn OneList| -> Vec<AppSummary> {
            let telling = words(typed).concat().chars().count() >= crate::addons::TELLING;
            let is_it = |name: &str| match list.is_everywhere() {
                true => telling && is_whole(typed, name),
                false => is_meant(typed, name),
            };
            list.known().into_iter().filter(|app| is_it(&app.name)).collect()
        };
        self.lists.iter().flat_map(|(_, list)| of_one(list.as_ref())).collect()
    }

    /// The add-on a key is of, and its game.
    fn read<'a>(&self, key: &'a str) -> Result<(Key<'a>, &'static Game)> {
        let key_of = Key::read(key).and_then(|read| Some((read, read.game()?)));
        key_of
            .filter(|(_, game)| self.asks_for(game))
            .ok_or_else(|| nothing_there(&AppId::new(SourceKind::AddOns, key)))
    }

    // World of Warcraft, on GitHub.

    /// The address of a search on GitHub, the most starred first.
    fn found_at(&self, query: &str, count: usize) -> String {
        format!("{}/search/repositories?q={}&sort=stars&order=desc&per_page={count}", self.api, url_encode(query))
    }

    /// The three searches a list of add-ons is made of, and which holds the well-known.
    fn lists(&self) -> [String; 3] {
        let topics = TOPICS.map(|topic| self.found_at(&topic_query(topic), ON_A_PAGE));
        let [first, second] = topics;
        [self.found_at(&well_known_query(), ON_A_PAGE), first, second]
    }

    fn read_projects(&self, answer: &str) -> Vec<AppSummary> {
        serde_json::from_str(answer).map(|found| self.projects(found)).unwrap_or_default()
    }

    fn projects(&self, found: SearchResponse) -> Vec<AppSummary> {
        found.items.into_iter().filter(for_the_game).filter_map(|repo| self.project(repo.into())).collect()
    }

    /// A project on GitHub as an add-on for World of Warcraft.
    fn project(&self, mut app: AppSummary) -> Option<AppSummary> {
        let game = world_of_warcraft();
        let id = games::on_github(game, &app.id.key);
        if !crate::model::valid_key(id.source, &id.key) {
            return None;
        }
        app.name = title(&app.id.key);
        app.id = id;
        // (Some have an address there and no word: MacroToolkit's, 2026-12-29.)
        if app.summary.starts_with("https://") && !app.summary.contains(' ') {
            app.summary.clear();
        }
        Some(made_for(app, game, "GitHub"))
    }

    fn packed_at(&self, project: &str) -> String {
        format!("{GITHUB_SITE}/{project}/releases/latest/download/release.json")
    }

    /// Can its newest release be installed here, as far as is known without asking?
    fn known_to_fit(&self, project: &str) -> Option<bool> {
        if self.without.lock().unwrap_or_else(|gone| gone.into_inner()).contains(&project.to_lowercase()) {
            return Some(false);
        }
        let packed = serde_json::from_str::<Packed>(&self.http.kept(&self.packed_at(project))?).ok()?;
        Some(packed.best().is_some())
    }

    /// The same, asking: with its version, where it can.
    fn fits(&self, mut app: AppSummary) -> Result<Option<AppSummary>> {
        let Some(Key::GitHub { project, .. }) = Key::read(&app.id.key) else { return Ok(None) };
        if self.known_to_fit(project) == Some(false) {
            return Ok(None);
        }
        let packed = match self.http.get(&self.packed_at(project)) {
            Ok(text) => serde_json::from_str::<Packed>(&text).ok(),
            Err(Error::NotFound(_)) => None,
            // (Nothing is known of it now. It is asked about again next time.)
            Err(e) => return Err(e),
        };
        let Some((zip, _)) = packed.as_ref().and_then(Packed::best) else {
            self.without.lock().unwrap_or_else(|gone| gone.into_inner()).insert(project.to_lowercase());
            return Ok(None);
        };
        app.version = zip.version.clone().filter(|version| !version.is_empty());
        Ok(Some(app))
    }

    /// Add-ons for World of Warcraft that can be installed from here, most starred first.
    /// None at all is an error where something was not answered: it may have been the answer
    /// that had some.
    fn for_warcraft(&self, limit: usize) -> Result<Community> {
        let ask = |url: String| -> Result<SearchResponse> { Ok(serde_json::from_str(&self.http.get(&url)?)?) };
        let answers: Vec<Result<SearchResponse>> = std::thread::scope(|scope| {
            let asked: Vec<_> = self.lists().into_iter().map(|url| scope.spawn(move || ask(url))).collect();
            asked.into_iter().filter_map(|one| one.join().ok()).collect()
        });
        let mut all: Vec<AppSummary> = Vec::new();
        let (mut failed, mut more, mut cut_short) = (None, false, false);
        for answer in answers {
            match answer {
                Ok(answer) => {
                    more |= answer.total_count > ON_A_PAGE;
                    cut_short |= answer.incomplete_results;
                    all.extend(self.projects(answer));
                }
                Err(e) => failed = failed.or(Some(e)),
            }
        }
        all.sort_by_key(|app| std::cmp::Reverse(app.popularity));
        let mut seen = HashSet::new();
        all.retain(|app| seen.insert(app.id.key.to_lowercase()));
        let mut fitting = Vec::new();
        for some in all.chunks(ASKED_AT_ONCE) {
            if fitting.len() >= limit {
                more = true;
                break;
            }
            std::thread::scope(|scope| {
                let asked: Vec<_> = some.iter().map(|app| scope.spawn(|| self.fits(app.clone()))).collect();
                for answer in asked.into_iter().filter_map(|one| one.join().ok()) {
                    match answer {
                        Ok(app) => fitting.extend(app),
                        Err(e) => failed = failed.take().or(Some(e)),
                    }
                }
            });
        }
        let whole = failed.is_none() && !cut_short;
        if let (true, Some(e)) = (fitting.is_empty(), failed) {
            return Err(e);
        }
        let first = Community::first_of(fitting, limit);
        Ok(Community { whole, more: more || first.more, ..first })
    }

    /// A well-known project as far as it is known without asking anybody.
    fn well_known(&self, project: &str) -> Option<AppSummary> {
        let mut app = AppSummary::new(AppId::new(SourceKind::GitHub, project), project);
        app.author = project.split('/').next().unwrap_or_default().to_string();
        app.homepage = format!("{GITHUB_SITE}/{project}");
        self.project(app)
    }

    /// Those for World of Warcraft that somebody who did not name it means by this: of what
    /// its page has listed before, and of the well-known. Nobody is asked: such a search is
    /// mostly for something else, and GitHub is asked for that already.
    fn known_for_warcraft(&self, typed: &str) -> Vec<AppSummary> {
        let kept = self.lists().iter().filter_map(|url| self.http.kept(url)).collect::<Vec<_>>();
        let listed = kept.iter().flat_map(|answer| self.read_projects(answer));
        let well_known = WELL_KNOWN.iter().filter_map(|(project, _)| self.well_known(project));
        let mut found: Vec<AppSummary> = listed.chain(well_known).collect();
        let is_it = |app: &AppSummary| {
            project_of(app).is_some_and(|project| {
                let repository = project.rsplit('/').next().unwrap_or_default();
                (is_meant(typed, &app.name) || is_meant(typed, repository)) && self.known_to_fit(project) != Some(false)
            })
        };
        found.retain(is_it);
        found.sort_by_key(|app| std::cmp::Reverse(app.popularity));
        let mut seen = HashSet::new();
        found.retain(|app| seen.insert(app.id.key.to_lowercase()));
        found
    }

    /// Those whose name holds what was typed beside the game: of the ones known already, else
    /// by one search on GitHub. And whether it answered.
    fn search_warcraft(&self, asked: &Asked) -> (Vec<AppSummary>, bool) {
        let named = |app: &AppSummary| {
            asked.is_in(&app.name)
                || project_of(app).is_some_and(|project| asked.is_in(project.rsplit('/').next().unwrap_or_default()))
        };
        let lists = self.lists();
        let mut found: Vec<AppSummary> =
            lists.iter().filter_map(|url| self.http.kept(url)).flat_map(|answer| self.read_projects(&answer)).collect();
        found.retain(named);
        let mut heard = true;
        if found.is_empty() {
            let well_known = |(project, _): &(&str, &str)| {
                asked.is_in(&title(project)) || asked.is_in(project.rsplit('/').next().unwrap_or_default())
            };
            let url = match WELL_KNOWN.iter().any(well_known) {
                true => lists[0].clone(),
                false => self.found_at(
                    &format!("{} in:name {} stars:>={STARS}", asked.typed(), topic_query(TOPICS[0])), // (not shown)
                    20,
                ),
            };
            match self.http.get(&url) {
                Ok(answer) => {
                    found = self.read_projects(&answer);
                    found.retain(named);
                }
                Err(_) => heard = false,
            }
        }
        // What is known to have nothing to install is left out. What was not looked into
        // yet is not: a request for each would make a search wait, and its page says it.
        found.retain(|app| project_of(app).is_some_and(|project| self.known_to_fit(project) != Some(false)));
        found.sort_by_key(|app| std::cmp::Reverse(app.popularity));
        (found, heard)
    }

    /// Its releases, newest first, those without anything to install among them. In each,
    /// the file that would be. Of the newest it is known what the file is for.
    fn project_releases(&self, project: &str) -> Result<Vec<Release>> {
        let mut releases = self.github.releases(project)?;
        let mut looked_into = 0;
        let mut found = false;
        for release in &mut releases {
            release.version = version(&release.version).to_string();
            let packed = release.assets.iter().any(|asset| asset.name == PACKED);
            let mut zip = None;
            if packed && (found || looked_into < LOOKED_INTO) {
                zip = match found {
                    // (Of an older one, by the file's name alone.)
                    true => plain_zip(&release.assets).cloned(),
                    false => match self.packed_in(release) {
                        Ok(asset) => asset.map(|(asset, _)| asset),
                        Err(e) if looked_into == 0 => return Err(e),
                        Err(_) => None,
                    },
                };
                looked_into += usize::from(!found);
                found |= zip.is_some();
            }
            release.assets = zip.map(|zip| to_install(zip.name, zip.size, zip.url, zip.digest)).into_iter().collect();
        }
        Ok(releases)
    }

    /// The file of a release to install, by its `release.json`, and what it is for.
    fn packed_in(&self, release: &Release) -> Result<Option<(Asset, Vec<Warcraft>)>> {
        let Some(said) = release.assets.iter().find(|asset| asset.name == PACKED) else { return Ok(None) };
        if !from_github(&said.url) {
            return Ok(None);
        }
        let Ok(packed) = serde_json::from_str::<Packed>(&self.http.get(&said.url)?) else { return Ok(None) };
        let Some((zip, made_for)) = packed.best() else { return Ok(None) };
        // (GitHub puts a dot where a file's name had a space.)
        let file =
            release.assets.iter().find(|asset| asset.name == zip.filename.replace(' ', ".") && from_github(&asset.url));
        Ok(file.map(|file| (file.clone(), made_for)))
    }

    fn project_package(&self, id: AppId, project: &str, wanted: Option<&str>) -> Result<Package> {
        let releases = self.github.releases(project)?;
        let mut why = None;
        let named: Vec<&Release> = match wanted {
            Some(wanted) => releases.iter().filter(|release| version(&release.version) == version(wanted)).collect(),
            // (Finished ones before test versions, as for any other app.)
            None => {
                let (test, finished): (Vec<_>, Vec<_>) = releases.iter().partition(|release| release.prerelease);
                finished.into_iter().chain(test).filter(|release| has_packed(release)).take(LOOKED_INTO).collect()
            }
        };
        if let (Some(wanted), true) = (wanted, named.is_empty()) {
            return Err(Error::NotFound(format!("Version {wanted} of this add-on is no longer among its releases.")));
        }
        for release in named {
            if !has_packed(release) {
                break;
            }
            match self.packed_in(release)? {
                Some((file, made_for)) => {
                    let sha256 = file.digest.as_deref().and_then(|digest| digest.strip_prefix("sha256:")); // (not shown)
                    let whole = |hex: &&str| hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit());
                    return Ok(Package {
                        id,
                        name: title(project),
                        version: version(&release.version).to_string(),
                        size: (file.size > 0).then_some(file.size),
                        sha256: sha256.filter(whole).map(str::to_ascii_lowercase),
                        url: file.url,
                        file_name: file.name,
                        place: Place::Warcraft(made_for),
                        needs: Vec::new(),
                        others: Vec::new(),
                    });
                }
                None => why = Some(NOT_FOR_THESE),
            }
        }
        Err(why.map_or_else(not_said, |why| Told::new(why).into()))
    }

    // Games on Steam, at Thunderstore.

    fn listing_at(&self, game: &Game, typed: &str, page: usize) -> String {
        let asked = match typed.is_empty() {
            true => String::new(),
            false => format!("&q={}", url_encode(typed)), // (not shown)
        };
        let page = if page > 1 { format!("&page={page}") } else { String::new() }; // (not shown)
        format!("{THUNDERSTORE}/api/cyberstorm/listing/{}/?ordering=most-downloaded{asked}{page}", game.word)
    }

    /// The packages of one page, without what is no longer looked after, what is for
    /// adults and what is no add-on, and how many there are on all pages.
    fn read_listing(&self, game: &'static Game, answer: &str) -> Result<(Vec<AppSummary>, usize)> {
        let listing: Listing = serde_json::from_str(answer)?;
        let apps = listing.results.into_iter().filter(|one| !one.is_deprecated && !one.is_nsfw && !one.is_a_manager());
        Ok((apps.filter_map(|one| one.shown(game)).collect(), listing.count))
    }

    fn community(&self, game: &'static Game, limit: usize) -> Result<Community> {
        let mut all: Vec<AppSummary> = Vec::new();
        let (mut whole, mut more) = (true, false);
        for page in 1..=PAGES {
            let read = self.http.get(&self.listing_at(game, "", page));
            match read.and_then(|answer| self.read_listing(game, &answer)) {
                Ok((some, count)) => {
                    all.extend(some);
                    more = count > page * PER_PAGE;
                    if all.len() >= limit || !more {
                        break;
                    }
                }
                // (What was found so far is better than nothing.)
                Err(_) if page > 1 => {
                    whole = false;
                    break;
                }
                Err(e) => return Err(e),
            }
        }
        // (Something published between two of the requests moves the rest along.)
        let mut seen = HashSet::new();
        all.retain(|app| seen.insert(app.id.clone()));
        let first = Community::first_of(all, limit);
        Ok(Community { whole, more: more || first.more, ..first })
    }

    /// The same among the lists that a game's page has fetched already. Nobody is asked: each
    /// game's list is a request of its own.
    fn known_at_thunderstore(&self, typed: &str) -> Vec<AppSummary> {
        let mut found: Vec<AppSummary> = Vec::new();
        for game in GAMES.iter().filter(|game| matches!(game.site, Site::Thunderstore { .. }) && self.asks_for(game)) {
            for page in 1..=PAGES {
                let Some(answer) = self.http.kept(&self.listing_at(game, "", page)) else { break };
                let some = self.read_listing(game, &answer).map(|(some, _)| some).unwrap_or_default();
                found.extend(some.into_iter().filter(|app| is_meant(typed, &app.name)));
            }
        }
        let mut seen = HashSet::new();
        found.retain(|app| seen.insert(app.id.clone()));
        found.sort_by_key(|app| std::cmp::Reverse(app.downloads));
        found
    }

    fn package_page(&self, game: &Game, namespace: &str, name: &str) -> Result<Listed> {
        let url = format!("{THUNDERSTORE}/api/cyberstorm/listing/{}/{namespace}/{name}/", game.word);
        Ok(serde_json::from_str(&self.http.get(&url)?)?)
    }

    /// Everything a version says it needs.
    fn needed(&self, namespace: &str, name: &str, version: &str) -> Result<Vec<Needed>> {
        let mut all = Vec::new();
        for page in 1..=10 {
            let url = format!(
                "{THUNDERSTORE}/api/cyberstorm/package/{namespace}/{name}/v/{version}/dependencies/?page={page}"
            );
            let some: NeededPage = serde_json::from_str(&self.http.get(&url)?)?;
            all.extend(some.results);
            if some.next.is_none() {
                return Ok(all);
            }
        }
        // (Only some of them would be an add-on that does not work.)
        Err(Told::new("This add-on needs too many others to be installed from here.").into())
    }

    fn thunderstore_package(
        &self,
        id: AppId,
        game: &'static Game,
        (namespace, name): (&str, &str),
        wanted: Option<&str>,
    ) -> Result<Package> {
        let (Some(steam), Site::Thunderstore { loader }) = (game.steam(), game.site) else {
            return Err(nothing_there(&id));
        };
        if is(&MANAGERS, namespace, name) {
            return Err(Told::new("This is a program for managing mods, not an add-on for the game.").into());
        }
        let page = self.package_page(game, namespace, name)?;
        let newest = page.latest_version_number.clone().unwrap_or_default();
        let version = wanted.unwrap_or(&newest).to_string();
        if version.is_empty() || !version.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return Err(Error::NotFound(format!("This add-on has no version “{version}”.")));
        }
        let whole = version == newest && page.dependencies.len() >= page.dependency_count;
        let needed = if whole { page.dependencies } else { self.needed(namespace, name, &version)? };
        let itself = (namespace, name) == loader;
        let mut needs: Vec<(AppId, String)> = Vec::new();
        if !itself {
            // The loader first, named or not: nothing works without it. A package that is
            // listed for several games names the loader of one of them: in PEAK's community
            // some ask for Lethal Company's. This game's own takes its place.
            // [Seen on 2026-12-29.]
            let named = needed.iter().find(|one| (one.namespace.as_str(), one.name.as_str()) == loader);
            let version = match named {
                Some(named) => named.version_number.clone(),
                None => self.package_page(game, loader.0, loader.1)?.latest_version_number.unwrap_or_default(),
            };
            needs.push((games::at_thunderstore(game, loader.0, loader.1), version));
        }
        for one in needed {
            let id = games::at_thunderstore(game, &one.namespace, &one.name);
            if is_a_loader(&one.namespace, &one.name) || is(&MANAGERS, &one.namespace, &one.name) {
                continue;
            }
            if !crate::model::valid_key(id.source, &id.key) {
                return Err(Told::new("This add-on needs something that cannot be installed from here.").into());
            }
            if !needs.iter().any(|(known, _)| *known == id) {
                needs.push((id, one.version_number));
            }
        }
        Ok(Package {
            id,
            name: spaced(name),
            url: format!("{THUNDERSTORE}/package/download/{namespace}/{name}/{version}/"),
            file_name: format!("{namespace}-{name}-{version}.zip"),
            size: page.size.filter(|_| version == newest),
            // (Thunderstore says none.)
            sha256: None,
            place: if itself { Place::BepInExItself(steam) } else { Place::BepInEx(steam) },
            needs,
            others: Vec::new(),
            version,
        })
    }
}

fn is(some: &[(&str, &str)], namespace: &str, name: &str) -> bool {
    some.contains(&(namespace, name))
}

/// Is it the mod loader of any of these games?
fn is_a_loader(namespace: &str, name: &str) -> bool {
    GAMES.iter().any(|game| matches!(game.site, Site::Thunderstore { loader } if loader == (namespace, name)))
}

/// A package's name as Thunderstore itself shows it.
fn spaced(name: &str) -> String {
    name.replace('_', " ")
}

fn from_github(url: &str) -> bool {
    url.strip_prefix(GITHUB_SITE).is_some_and(|rest| rest.starts_with('/'))
}

fn has_packed(release: &Release) -> bool {
    release.assets.iter().any(|asset| asset.name == PACKED)
}

/// The project on GitHub that this add-on is.
fn project_of(app: &AppSummary) -> Option<&str> {
    match Key::read(&app.id.key)? {
        Key::GitHub { project, .. } => Some(project),
        Key::Thunderstore { .. } | Key::Listed { .. } => None,
    }
}

/// The likeliest file of a release for the game as it is today, by the names alone: the
/// others have more to say in theirs ("-nolib", "-classic").
fn plain_zip(assets: &[Asset]) -> Option<&Asset> {
    let zip = |asset: &&Asset| asset.name.to_ascii_lowercase().ends_with(".zip") && from_github(&asset.url);
    assets.iter().filter(zip).min_by_key(|asset| asset.name.len())
}

/// Why a project whose releases have no `release.json` is not installed from here, even
/// where they have one zip and no more: it does not say for which versions of the game
/// that is, and one put into the wrong folder does not work.
fn not_said() -> Error {
    Told::new(NOT_FROM_HERE)
        .detail(
            "Its releases don't say which versions of the game their files are for. Its page on GitHub has the files.",
        )
        .into()
}

/// The file of a version, as a page of it shows it.
fn to_install(name: String, size: u64, url: String, digest: Option<String>) -> Asset {
    Asset {
        name,
        size,
        url,
        digest,
        info: Some(AssetInfo {
            format: Format::AddOn,
            os: TargetOs::Unknown,
            arch: TargetArch::Unknown,
            libc: None,
            tv: false,
            debug: false,
            android: None,
        }),
        adds_source: None,
        classic: false,
    }
}

/// What every add-on here says of itself.
fn made_for(mut app: AppSummary, game: &Game, site: &str) -> AppSummary {
    app.origin = Some(site.to_string());
    app.categories = vec!["games"];
    app.game_kind = None;
    app.beside = Some(Beside::AddOn);
    app.adds_to = Some(game.adds_to());
    app
}

impl Listed {
    fn is_a_manager(&self) -> bool {
        is(&MANAGERS, &self.namespace, &self.name)
    }

    /// As it is shown. `None` for one that no id can be made of.
    fn shown(self, game: &'static Game) -> Option<AppSummary> {
        let id = games::at_thunderstore(game, &self.namespace, &self.name);
        if !crate::model::valid_key(id.source, &id.key) {
            return None;
        }
        let homepage = games::page(&id.key).unwrap_or_default();
        let https = |url: &String| url.starts_with("https://") && !url.contains(char::is_whitespace);
        let mut app = made_for(AppSummary::new(id, spaced(&self.name)), game, "Thunderstore");
        app.restricted = crate::parental::speaks_of_adult_things([app.name.as_str(), self.description.as_str()]);
        app.author = self.namespace;
        app.summary = self.description;
        app.popularity = self.rating_count;
        app.downloads = self.download_count;
        app.homepage = homepage;
        app.icon_url = self.icon_url.filter(https);
        app.released = day(self.package_created.as_deref().or(self.datetime_created.as_deref()));
        app.version = self.latest_version_number.filter(|version| !version.is_empty());
        app.adult = self.is_nsfw;
        app.links = self.website_url.filter(https).map(|url| vec![("website", url)]).unwrap_or_default(); // (not shown)
        app.warning =
            self.is_deprecated.then(|| "Its maker has marked it as deprecated: it is no longer looked after.".into());
        Some(app)
    }
}

impl Source for AddOns {
    fn kind(&self) -> SourceKind {
        SourceKind::AddOns
    }

    /// Where the games are played.
    fn available_on(&self, platform: &Platform) -> bool {
        matches!(platform.os, Os::Windows | Os::MacOs | Os::Linux) && platform.form_factor != FormFactor::Mobile
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        self.search_in_full(query, limit).map(|(found, _)| found)
    }

    fn search_in_full(&self, query: &str, limit: usize) -> Result<(Vec<AppSummary>, bool)> {
        self.search_without(query, limit, &[])
    }

    /// Where a game is named too ("valheim inventory"), one request to the site that has its
    /// add-ons, or none where the list is here: all whose name holds the rest. Where none is,
    /// no request: of what is known already, only what was plainly meant (see
    /// `addons::is_meant`), since most searches are for something else. That something was
    /// not heard is no word for the person: they searched for apps. (For what is found, the
    /// catalog may ask the store of each game for the game itself, to put it before its
    /// add-ons: see `Catalog::with_their_games`.)
    fn search_without(&self, query: &str, limit: usize, off: &[SourceKind]) -> Result<(Vec<AppSummary>, bool)> {
        let asked = Asked::read(query);
        let github = !off.contains(&SourceKind::GitHub);
        let letters = asked.words.iter().map(|word| word.chars().count()).sum::<usize>();
        let (mut found, heard) = match asked.game {
            Some(game) if !self.asks_for(game) => (Vec::new(), true),
            Some(game) if game.site == Site::GitHub && !github => (Vec::new(), true),
            Some(game) if game.site.is_one_list() => {
                let all = self.list(game.site).map(|list| list.all());
                match all {
                    Some(Ok(all)) => (all.into_iter().filter(|app| asked.is_in(&app.name)).collect(), true),
                    _ => (Vec::new(), false),
                }
            }
            Some(game) if game.site != Site::GitHub => {
                let answer = self.http.get(&self.listing_at(game, &asked.typed(), 1));
                match answer.and_then(|answer| self.read_listing(game, &answer)) {
                    Ok((some, _)) => (some, true),
                    Err(_) => (Vec::new(), false),
                }
            }
            Some(_) if asked.words.is_empty() => match self.http.get(&self.lists()[0]) {
                Ok(answer) => (self.read_projects(&answer), true),
                Err(_) => (Vec::new(), false),
            },
            // (Two letters are in hundreds of names, and five words are a question.)
            _ if letters < 3 || asked.words.len() > 4 => (Vec::new(), true),
            Some(_) => self.search_warcraft(&asked),
            None if letters < 4 => (Vec::new(), true),
            None => {
                let typed = asked.typed();
                let mut found = if github { self.known_for_warcraft(&typed) } else { Vec::new() };
                found.extend(self.known_on_lists(&typed));
                found.extend(self.known_at_thunderstore(&typed));
                (found, true)
            }
        };
        found.truncate(limit);
        Ok((found, heard))
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::AddOn.label())
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        match self.read(key)? {
            (Key::GitHub { project, .. }, _) => {
                let app = self.github.summary(project)?;
                let mut app = self.project(app).ok_or_else(|| nothing_there(&AppId::new(SourceKind::AddOns, key)))?;
                // (The same request that its releases are read with next.)
                let releases = self.project_releases(project).unwrap_or_default();
                let to_have = |release: &&Release| !release.assets.is_empty();
                let newest = releases.iter().filter(to_have).min_by_key(|release| release.prerelease);
                app.version = newest.map(|release| release.version.clone());
                app.downloads = super::counted(releases.iter().map(|release| release.downloads));
                Ok(app)
            }
            (Key::Thunderstore { namespace, name, .. }, game) => self
                .package_page(game, namespace, name)?
                .shown(game)
                .ok_or_else(|| nothing_there(&AppId::new(SourceKind::AddOns, key))),
            (Key::Listed { site, whose, name, .. }, _) => {
                let id = AppId::new(SourceKind::AddOns, key);
                let list = self.list(site).ok_or_else(|| nothing_there(&id))?;
                let mut app = list.all()?.into_iter().find(|app| app.id == id).ok_or_else(|| nothing_there(&id))?;
                app.version = list.version(whose, name).or(app.version);
                Ok(app)
            }
        }
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let (namespace, name, game) = match self.read(key)? {
            (Key::GitHub { project, .. }, _) => return self.project_releases(project),
            (Key::Thunderstore { namespace, name, .. }, game) => (namespace, name, game),
            (Key::Listed { .. }, _) => {
                let package = self.add_on_package(key, None)?;
                let (size, sum) = (package.size.unwrap_or(0), package.sha256.map(|sum| format!("sha256:{sum}"))); // (not shown)
                return Ok(vec![Release {
                    version: package.version,
                    published: String::new(),
                    prerelease: false,
                    downloads: None,
                    notes: String::new(),
                    assets: vec![to_install(package.file_name, size, package.url, sum)],
                }]);
            }
        };
        if is(&MANAGERS, namespace, name) {
            return Ok(Vec::new());
        }
        let url = format!("{THUNDERSTORE}/api/cyberstorm/package/{namespace}/{name}/versions/");
        let mut versions: Vec<Published> = super::each(&mut serde_json::Deserializer::from_str(&self.http.get(&url)?))?;
        // (They come in no order.)
        versions.sort_by(|a, b| b.datetime_created.cmp(&a.datetime_created));
        // The list does not say how large each is. The page, which was just read, does of
        // the newest.
        let page = self.package_page(game, namespace, name).ok();
        let size = |version: &str| {
            page.as_ref()
                .filter(|page| page.latest_version_number.as_deref() == Some(version))
                .and_then(|page| page.size)
                .unwrap_or(0)
        };
        Ok(versions
            .into_iter()
            .map(|one| Release {
                published: day(Some(&one.datetime_created)).unwrap_or_default(),
                prerelease: false,
                downloads: one.download_count,
                notes: String::new(),
                assets: vec![to_install(
                    format!("{namespace}-{name}-{}.zip", one.version_number),
                    size(&one.version_number),
                    format!("{THUNDERSTORE}/package/download/{namespace}/{name}/{}/", one.version_number),
                    None,
                )],
                version: one.version_number,
            })
            .collect())
    }

    /// A project's newest version is where its "latest" address leads, if what can be put
    /// into the game is there too: none of GitHub's sixty requests an hour are spent on a
    /// list of add-ons.
    fn versions(&self, keys: &[String]) -> Vec<(String, String)> {
        let newest = |key: &String| match self.read(key).ok()? {
            (Key::GitHub { project, .. }, _) => {
                let there = self.http.lands_at(&format!("{GITHUB_SITE}/{project}/releases/latest")).ok()?;
                let tag = there.split_once("/releases/tag/")?.1;
                // (A release without it can't be installed from here: see `project_package`.)
                let packed =
                    self.http.get(&format!("{GITHUB_SITE}/{project}/releases/download/{tag}/{PACKED}")).ok()?;
                serde_json::from_str::<Packed>(&packed).ok()?.best()?;
                // (A plus is written as it is there.)
                Some(version(&crate::torrent::percent_decoded(&tag.replace('+', "%2B"))).to_string())
            }
            (Key::Thunderstore { namespace, name, .. }, game) => {
                self.package_page(game, namespace, name).ok()?.latest_version_number
            }
            (Key::Listed { site, whose, name, .. }, _) => self.list(site)?.version(whose, name),
        };
        keys.iter().filter_map(|key| Some((key.clone(), newest(key)?))).collect()
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        match self.read(key)?.0 {
            Key::GitHub { project, .. } => self.github.about(project),
            Key::Thunderstore { namespace, name, .. } => {
                let url = format!("{THUNDERSTORE}/api/cyberstorm/package/{namespace}/{name}/latest/readme/");
                let written: Written = match self.http.get(&url) {
                    Ok(answer) => serde_json::from_str(&answer)?,
                    Err(Error::NotFound(_)) => return Ok(None),
                    Err(e) => return Err(e),
                };
                Ok(Some(super::flathub::strip_html(&written.html)).filter(|text| !text.is_empty()))
            }
            Key::Listed { site, whose, name, .. } => self.list(site).map_or(Ok(None), |list| list.about(whose, name)),
        }
    }

    fn file_address(&self, key: &str, path: &str) -> Option<String> {
        match self.read(key).ok()?.0 {
            Key::GitHub { project, .. } => self.github.file_address(project, path),
            Key::Thunderstore { .. } | Key::Listed { .. } => None,
        }
    }

    fn add_on_to(&self, key: &str) -> Option<AppSummary> {
        let (_, game) = self.read(key).ok()?;
        Some(AppSummary::new(game.id(), game.name))
    }

    fn made_at(&self, game: &AppId) -> Option<SourceKind> {
        games::game(game).filter(|game| game.site == Site::GitHub).map(|_| SourceKind::GitHub)
    }

    fn community_add_ons(&self, game: &AppId, limit: usize) -> Result<Community> {
        let all = |all| Community::first_of(all, limit);
        match games::game(game) {
            Some(game) if game.site == Site::GitHub => self.for_warcraft(limit),
            Some(game) if game.site.is_one_list() => {
                self.list(game.site).map_or(Ok(Vec::new()), |list| list.all()).map(all)
            }
            Some(game) if self.asks_for(game) => self.community(game, limit),
            _ => Ok(all(Vec::new())),
        }
    }

    fn add_on_package(&self, key: &str, version: Option<&str>) -> Result<Package> {
        let id = AppId::new(SourceKind::AddOns, key);
        match self.read(key)? {
            (Key::GitHub { project, .. }, _) => self.project_package(id, project, version),
            (Key::Thunderstore { namespace, name, .. }, game) => {
                self.thunderstore_package(id, game, (namespace, name), version)
            }
            (Key::Listed { site, whose, name, .. }, _) => match self.list(site) {
                Some(list) => list.package(id, whose, name, version),
                None => Err(nothing_there(&id)),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers by how an address ends, the first that fits; a 404 for the rest. What it was
    /// asked is written down, and what it has kept from before is told without asking.
    #[derive(Default)]
    struct Web {
        answers: Vec<(&'static str, String)>,
        kept: Vec<&'static str>,
        asked: Mutex<Vec<String>>,
    }

    impl Web {
        fn with(answers: &[(&'static str, &str)]) -> Web {
            Web { answers: answers.iter().map(|(end, body)| (*end, body.to_string())).collect(), ..Web::default() }
        }
        fn answer(&self, url: &str) -> Option<(&'static str, String)> {
            let url = url.replace("%3A", ":").replace("%2F", "/").replace("%20", " ").replace("%3E%3D", ">=");
            self.answers.iter().find(|(part, _)| url.contains(part)).cloned()
        }
        fn asked(&self) -> Vec<String> {
            std::mem::take(&mut *self.asked.lock().unwrap())
        }
    }

    impl Http for Web {
        fn get(&self, url: &str) -> Result<String> {
            self.asked.lock().unwrap().push(url.to_string());
            match self.answer(url) {
                Some((_, body)) if body == "offline" => Err(Error::Network("no route".into())),
                Some((_, body)) => Ok(body),
                None => Err(Error::NotFound(url.to_string())),
            }
        }
        fn kept(&self, url: &str) -> Option<String> {
            self.answer(url).filter(|(part, _)| self.kept.contains(part)).map(|(_, body)| body)
        }
        fn lands_at(&self, url: &str) -> Result<String> {
            match url {
                "https://github.com/Questie/Questie/releases/latest" => {
                    Ok("https://github.com/Questie/Questie/releases/tag/bundle/v12.23.0+v1.1.18".to_string())
                }
                _ => Err(Error::NotFound(url.to_string())),
            }
        }
        fn download(
            &self,
            _: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            Err(Error::Cancelled)
        }
    }

    /// As GitHub answers a search, cut down: Bartender4 and BigWigs as they were on
    /// 2026-12-29, one that publishes nothing to install, and one for old copies of the
    /// game's servers.
    const PROJECTS: &str = r#"{"total_count":4,"incomplete_results":false,"items":[
        {"id":1,"name":"Bartender4","full_name":"Nevcairiel/Bartender4","owner":{"login":"Nevcairiel"},
         "description":"ActionBar AddOn for World of Warcraft","html_url":"https://github.com/Nevcairiel/Bartender4",
         "stargazers_count":76,"license":null,"topics":[]},
        {"id":2,"name":"BigWigs","full_name":"BigWigsMods/BigWigs","owner":{"login":"BigWigsMods"},
         "description":"Modular and lightweight approach.","html_url":"https://github.com/BigWigsMods/BigWigs",
         "stargazers_count":281,"license":{"spdx_id":"NOASSERTION"},"topics":["world-of-warcraft"]},
        {"id":3,"name":"Pawn","full_name":"VgerMods/Pawn","owner":{"login":"VgerMods"},
         "description":"https://example.org/pawn","html_url":"https://github.com/VgerMods/Pawn",
         "stargazers_count":35,"license":null,"topics":["wow-addon"]},
        {"id":4,"name":"Bars-Old","full_name":"ann/Bars-Old","owner":{"login":"ann"},
         "description":"Bars for 3.3.5a","html_url":"https://github.com/ann/Bars-Old",
         "stargazers_count":900,"license":null,"topics":["wow-addon"]}]}"#;

    /// BigWigs' own, of 2026-12-29, with fewer interface numbers.
    const BIGWIGS: &str = r#"{"releases":[{"name":"BigWigs","version":"v433","filename":"BigWigs-v433.zip","nolib":false,
        "metadata":[{"flavor":"mists","interface":50503},{"flavor":"titan","interface":38002},
        {"flavor":"mainline","interface":120200},{"flavor":"classic","interface":11508},
        {"flavor":"bcc","interface":20505},{"flavor":"forever","interface":16001}]}]}"#;

    const SHA: &str = "45b7654845f7e49340cc74ecb290051d114ce7b46835d1245422eea5f8268e9d";

    /// One release at GitHub with these files.
    fn release(project: &str, tag: &str, test: bool, files: &[&str]) -> String {
        let assets: Vec<_> = files
            .iter()
            .map(|file| {
                serde_json::json!({"name": file, "size": 4687706, "digest": format!("sha256:{SHA}"), "download_count": 5,
                "browser_download_url": format!("https://github.com/{project}/releases/download/{tag}/{file}")})
            })
            .collect();
        serde_json::json!({"tag_name": tag, "prerelease": test, "published_at": "2026-12-24T16:37:20Z", "assets": assets})
            .to_string()
    }

    fn package(files: &[(&'static str, &str)], project: &str, version: Option<&str>) -> Result<Package> {
        let source = AddOns::with_api(Arc::new(Web::with(files)), "https://api").asking_thunderstore();
        source.add_on_package(&format!("github/world-of-warcraft/{project}"), version)
    }

    /// Thunderstore has not said that it may be asked: nothing here does, by any way in.
    #[test]
    fn thunderstore_is_not_asked() {
        let web = Arc::new(Web::with(&[("/listing/valheim/", VALHEIM)]));
        let source = AddOns::new(web.clone());
        assert_eq!(source.community_add_ons(&valheim(), 10).unwrap().apps, Vec::new());
        assert_eq!(source.search("valheim inventory", 10).unwrap(), Vec::new());
        let key = "thunderstore/valheim/RandyKnapp/EpicLoot";
        assert!(source.summary(key).is_err() && source.releases(key).is_err() && source.about(key).is_err());
        assert!(source.add_on_package(key, None).is_err());
        assert!(source.versions(&[key.to_string()]).is_empty());
        assert!(web.asked().is_empty(), "{:?}", web.asked());
    }

    fn valheim() -> AppId {
        AppId::new(SourceKind::Steam, "892970")
    }

    /// As Thunderstore lists Valheim's, cut down to what is read. [2026-12-29; the
    /// deprecated one and the one for adults are made up.]
    const VALHEIM: &str = r#"{"count":5,"next":null,"previous":null,"results":[
        {"community_identifier":"valheim","description":"A simple and easy to use mod manager","download_count":11050035,"icon_url":null,"is_deprecated":false,"is_nsfw":false,"name":"r2modman","namespace":"ebkr","rating_count":1516,"size":365138089,"datetime_created":"2021-02-15T21:20:41.015648Z"},
        {"community_identifier":"valheim","description":"Give equipped items their own dedicated inventory slots.","download_count":1710931,"icon_url":"https://ccdn.thunderstore.io/live/repository/icons/RandyKnapp-EquipmentAndQuickSlots-3.2.3.png","is_deprecated":false,"is_nsfw":false,"name":"EquipmentAndQuickSlots","namespace":"RandyKnapp","rating_count":354,"size":495496,"datetime_created":"2021-02-23T06:15:09.480324Z"},
        {"name":"Broken","namespace":"ann","rating_count":"many"},
        {"description":"Old","download_count":9,"is_deprecated":true,"is_nsfw":false,"name":"OldSlots","namespace":"ann","rating_count":0,"size":1,"datetime_created":"2021-02-23T06:15:09Z"},
        {"description":"x","download_count":8,"is_deprecated":false,"is_nsfw":true,"name":"OtherSlots","namespace":"ann","rating_count":0,"size":1,"datetime_created":"2021-02-23T06:15:09Z"}]}"#;

    /// Epic Loot's page there, cut down in the same way.
    const EPIC_LOOT: &str = r#"{"name":"EpicLoot","namespace":"RandyKnapp","description":"Adds loot drops, magic items, and enchanting to Valheim.",
        "dependencies":[{"name":"BepInExPack_Valheim","namespace":"denikson","version_number":"5.4.2360","is_removed":false},
            {"name":"Jotunn","namespace":"ValheimModding","version_number":"2.30.3","is_removed":false}],
        "dependency_count":2,"download_count":2542104,"icon_url":"https://ccdn.thunderstore.io/live/repository/icons/RandyKnapp-EpicLoot-0.16.4.png",
        "is_deprecated":false,"is_nsfw":false,"latest_version_number":"0.16.4","package_created":"2021-03-09T23:46:36.287279Z",
        "rating_count":379,"size":42352240,"website_url":"https://discord.gg/ZNhYeavv3C"}"#;

    /// The loader's page.
    const LOADER: &str = r#"{"name":"BepInExPack_Valheim","namespace":"denikson","description":"BepInEx pack for Valheim.",
        "dependencies":[],"dependency_count":0,"download_count":7954109,"is_deprecated":false,"is_nsfw":false,
        "latest_version_number":"5.4.2360","package_created":"2021-02-14T18:07:34.498403Z","rating_count":744,"size":726409}"#;

    #[test]
    fn a_list_has_what_can_be_installed_the_most_used_first() {
        let web = Arc::new(Web::with(&[
            ("q=repo:", PROJECTS),
            ("q=topic:", PROJECTS),
            ("BigWigsMods/BigWigs/releases/latest/download/release.json", BIGWIGS),
            (
                "Bartender4/releases/latest/download/release.json",
                r#"{"releases":[{"version":"4.19.3","filename":"Bartender4-4.19.3.zip","nolib":false,"metadata":[{"flavor":"mainline","interface":120200}]}]}"#,
            ),
        ]));
        let source = AddOns::with_api(web.clone(), "https://api").asking_thunderstore();
        let warcraft = AppId::parse("launcher:battle-net/world-of-warcraft").unwrap();
        let found = source.community_add_ons(&warcraft, 10).unwrap().apps;
        let told: Vec<_> = found.iter().map(|app| (app.name.as_str(), app.version.as_deref())).collect();
        assert_eq!(told, [("BigWigs", Some("v433")), ("Bartender4", Some("4.19.3"))]);
        let first = &found[0];
        assert_eq!(first.id.to_string(), "addon:github/world-of-warcraft/BigWigsMods/BigWigs");
        assert_eq!((first.origin.as_deref(), first.beside), (Some("GitHub"), Some(Beside::AddOn)));
        assert_eq!(first.adds_to.as_ref().map(|to| (&to.id, to.name.as_str())), Some((&warcraft, "World of Warcraft")));
        assert!(web.asked().iter().any(|url| url.contains("/VgerMods/Pawn/releases/latest/")));
        // The one that publishes nothing to install is not asked about a second time.
        assert_eq!(source.community_add_ons(&warcraft, 10).unwrap().apps.len(), 2);
        assert!(!web.asked().iter().any(|url| url.contains("Pawn") || url.contains("Bars-Old")));
        // GitHub not to be reached is said, and is no empty list.
        let offline = Web::with(&[("search/repositories", "offline")]);
        assert!(AddOns::with_api(Arc::new(offline), "https://api")
            .asking_thunderstore()
            .community_add_ons(&warcraft, 10)
            .is_err());
        assert!(source.community_add_ons(&AppId::new(SourceKind::Steam, "10"), 10).unwrap().apps.is_empty());
    }

    #[test]
    fn a_games_mods_are_listed_without_the_old_ones_and_the_managers() {
        let source = AddOns::with_api(Arc::new(Web::with(&[("/listing/valheim/", VALHEIM)])), "https://api")
            .asking_thunderstore();
        let found = source.community_add_ons(&valheim(), 10).unwrap().apps;
        let [slots] = found.as_slice() else { panic!("{found:?}") };
        assert_eq!(slots.id.to_string(), "addon:thunderstore/valheim/RandyKnapp/EquipmentAndQuickSlots");
        assert_eq!((slots.author.as_str(), slots.origin.as_deref()), ("RandyKnapp", Some("Thunderstore")));
        assert_eq!((slots.downloads, slots.popularity), (Some(1_710_931), Some(354)));
        assert_eq!(slots.released.as_deref(), Some("2021-02-23"));
        assert_eq!(slots.homepage, "https://thunderstore.io/c/valheim/p/RandyKnapp/EquipmentAndQuickSlots/");
        assert_eq!(slots.adds_to.as_ref().map(|to| to.id.clone()), Some(valheim()));
    }

    #[test]
    fn an_add_on_for_warcraft_says_which_versions_of_the_game_its_file_is_for() {
        let releases = format!("[{}]", release("BigWigsMods/BigWigs", "v433", false, &["BigWigs-v433.zip", PACKED]));
        let files =
            [("BigWigsMods/BigWigs/releases?per_page", releases.as_str()), ("download/v433/release.json", BIGWIGS)];
        for version in [None, Some("v433")] {
            let package = package(&files, "BigWigsMods/BigWigs", version).unwrap();
            assert_eq!(package.version, "v433");
            assert_eq!(package.url, "https://github.com/BigWigsMods/BigWigs/releases/download/v433/BigWigs-v433.zip");
            assert_eq!((package.file_name.as_str(), package.size), ("BigWigs-v433.zip", Some(4_687_706)));
            assert_eq!(package.sha256.as_deref(), Some(SHA));
            assert_eq!(package.place, Place::Warcraft(Warcraft::ALL.to_vec()));
            assert!(package.needs.is_empty());
        }
        assert!(matches!(package(&files, "BigWigsMods/BigWigs", Some("v1")), Err(Error::NotFound(_))));
        // Its page says the same version, and has that file.
        let mut files = files.to_vec();
        files.push(("repos/BigWigsMods/BigWigs", r#"{"id":2,"name":"BigWigs","full_name":"BigWigsMods/BigWigs","owner":{"login":"BigWigsMods"},"description":"Modular.","html_url":"https://github.com/BigWigsMods/BigWigs","stargazers_count":281,"license":null}"#));
        let source = AddOns::with_api(Arc::new(Web::with(&files)), "https://api").asking_thunderstore();
        let app = source.summary("github/world-of-warcraft/BigWigsMods/BigWigs").unwrap();
        assert_eq!(
            (app.version.as_deref(), app.downloads, app.author.as_str()),
            (Some("v433"), Some(10), "BigWigsMods")
        );
        let releases = source.releases("github/world-of-warcraft/BigWigsMods/BigWigs").unwrap();
        assert_eq!(releases[0].assets.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["BigWigs-v433.zip"]);
    }

    #[test]
    fn of_several_files_the_whole_one_for_the_game_of_today_is_taken() {
        // (As Kui Nameplates and AdiButtonAuras have them, 2026-12-29.)
        let packed = r#"{"releases":[
            {"version":"2","filename":"Bars-2-classic.zip","nolib":false,"metadata":[{"flavor":"classic"},{"flavor":"mists"}]},
            {"version":"2","filename":"Bars-2-nolib.zip","nolib":true,"metadata":[{"flavor":"mainline"},{"flavor":"mists"}]},
            {"version":"2","filename":"Bars-2.zip","nolib":false,"metadata":[{"flavor":"mainline"}]}]}"#;
        let releases = format!(
            "[{}]",
            release("ann/Bars", "bundle/2", false, &["Bars-2-classic.zip", "Bars-2-nolib.zip", "Bars-2.zip", PACKED])
        );
        let files = [("ann/Bars/releases?per_page", releases.as_str()), ("bundle/2/release.json", packed)];
        let package = package(&files, "ann/Bars", None).unwrap();
        assert_eq!((package.file_name.as_str(), package.version.as_str()), ("Bars-2.zip", "2"));
        assert_eq!(package.place, Place::Warcraft(vec![Warcraft::Retail]));
    }

    #[test]
    fn a_zip_that_does_not_say_what_it_is_for_is_not_installed() {
        let releases = format!("[{}]", release("ann/Bars", "v1", false, &["Bars-v1.zip"]));
        let error = package(&[("ann/Bars/releases?per_page", releases.as_str())], "ann/Bars", None).unwrap_err();
        let told = error.told("");
        assert_eq!(told.summary, NOT_FROM_HERE);
        assert!(told.detail.contains("which versions of the game"), "{}", told.detail);
        // Nor is its page offered a file.
        let web = Web::with(&[("ann/Bars/releases?per_page", releases.as_str())]);
        let source = AddOns::with_api(Arc::new(web), "https://api").asking_thunderstore();
        assert!(source.releases("github/world-of-warcraft/ann/Bars").unwrap()[0].assets.is_empty());
        // One that says it is for an expansion that is played nowhere now.
        let releases = format!("[{}]", release("ann/Bars", "v1", false, &["Bars-v1.zip", PACKED]));
        let old = r#"{"releases":[{"filename":"Bars-v1.zip","nolib":false,"metadata":[{"flavor":"wrath","interface":30405}]}]}"#;
        let files = [("ann/Bars/releases?per_page", releases.as_str()), ("v1/release.json", old)];
        assert_eq!(package(&files, "ann/Bars", None).unwrap_err().told("").summary, NOT_FOR_THESE);
    }

    #[test]
    fn a_mod_names_the_loader_and_what_else_it_needs() {
        let web = Arc::new(Web::with(&[
            ("/listing/valheim/RandyKnapp/EpicLoot/", EPIC_LOOT),
            ("/listing/valheim/denikson/BepInExPack_Valheim/", LOADER),
            (
                "/package/RandyKnapp/EpicLoot/v/0.12.0/dependencies/?page=1",
                r#"{"count":3,"next":"https://thunderstore.io/more","results":[
                    {"name":"BepInExPack","namespace":"BepInEx","version_number":"5.4.2100"},
                    {"name":"r2modman","namespace":"ebkr","version_number":"3.2.23"}]}"#,
            ),
            (
                "/package/RandyKnapp/EpicLoot/v/0.12.0/dependencies/?page=2",
                r#"{"count":3,"next":null,"results":[{"name":"Jotunn","namespace":"ValheimModding","version_number":"2.27.0"}]}"#,
            ),
        ]));
        let source = AddOns::with_api(web.clone(), "https://api").asking_thunderstore();
        let needs = |package: &Package| -> Vec<(String, String)> {
            package.needs.iter().map(|(id, version)| (id.key.clone(), version.clone())).collect()
        };
        let said = |loader: &str, jotunn: &str| {
            vec![
                ("thunderstore/valheim/denikson/BepInExPack_Valheim".to_string(), loader.to_string()),
                ("thunderstore/valheim/ValheimModding/Jotunn".to_string(), jotunn.to_string()),
            ]
        };
        let newest = source.add_on_package("thunderstore/valheim/RandyKnapp/EpicLoot", None).unwrap();
        assert_eq!(newest.url, "https://thunderstore.io/package/download/RandyKnapp/EpicLoot/0.16.4/");
        assert_eq!((newest.version.as_str(), newest.size), ("0.16.4", Some(42_352_240)));
        assert_eq!(newest.place, Place::BepInEx(892970));
        assert_eq!(needs(&newest), said("5.4.2360", "2.30.3"));
        assert_eq!(web.asked().len(), 1, "its page says it all");
        // An older one says its own, on two pages. The loader of another game gives way to
        // this one's, and the program for managing mods is left out.
        let older = source.add_on_package("thunderstore/valheim/RandyKnapp/EpicLoot", Some("0.12.0")).unwrap();
        assert_eq!((older.file_name.as_str(), older.size), ("RandyKnapp-EpicLoot-0.12.0.zip", None));
        assert_eq!(needs(&older), said("5.4.2360", "2.27.0"));
        // The loader itself needs nothing, and goes beside the game.
        let loader = source.add_on_package("thunderstore/valheim/denikson/BepInExPack_Valheim", None).unwrap();
        assert_eq!((loader.place, loader.needs), (Place::BepInExItself(892970), Vec::new()));
        for wrong in ["../../other", "0.12.0/x", ""] {
            let asked = source.add_on_package("thunderstore/valheim/RandyKnapp/EpicLoot", Some(wrong));
            assert!(matches!(asked, Err(Error::NotFound(_))), "{wrong}");
        }
        assert!(source.add_on_package("thunderstore/some-game/a/b", None).is_err());
        assert!(source.add_on_package("thunderstore/valheim/ebkr/r2modman", None).is_err());
    }

    #[test]
    fn a_mods_page_has_its_versions_the_newest_first() {
        let versions = r#"[
            {"version_number":"0.8.9","datetime_created":"2022-06-25T16:47:43.336106Z","download_count":40727},
            {"version_number":"0.16.4","datetime_created":"2026-12-24T17:12:58.607801Z","download_count":10694}]"#;
        let web = Web::with(&[
            ("/listing/valheim/RandyKnapp/EpicLoot/", EPIC_LOOT),
            ("/package/RandyKnapp/EpicLoot/versions/", versions),
            ("Questie/Questie/releases/download/bundle/v12.23.0+v1.1.18/release.json", BIGWIGS),
            (
                "/EpicLoot/latest/readme/",
                r#"{"html":"<h1>Epic Loot</h1>\n<p>Author: <a href=\"x\">RandyKnapp</a></p>"}"#,
            ),
        ]);
        let source = AddOns::with_api(Arc::new(web), "https://api").asking_thunderstore();
        let key = "thunderstore/valheim/RandyKnapp/EpicLoot";
        let releases = source.releases(key).unwrap();
        let told: Vec<_> =
            releases.iter().map(|r| (r.version.as_str(), r.published.as_str(), r.assets[0].size)).collect();
        assert_eq!(told, [("0.16.4", "2026-12-24", 42_352_240), ("0.8.9", "2022-06-25", 0)]);
        let app = source.summary(key).unwrap();
        assert_eq!((app.name.as_str(), app.version.as_deref()), ("EpicLoot", Some("0.16.4")));
        assert_eq!(app.released.as_deref(), Some("2021-03-09"));
        assert_eq!(source.about(key).unwrap().as_deref(), Some("Epic Loot\n\nAuthor: RandyKnapp"));
        let questie = "github/world-of-warcraft/Questie/Questie";
        assert_eq!(
            source.versions(&[key.to_string(), questie.to_string(), "github/world-of-warcraft/a/b".to_string()]),
            [(key.to_string(), "0.16.4".to_string()), (questie.to_string(), "v12.23.0+v1.1.18".to_string())]
        );
        // One that can't be installed from here is no newer version.
        let old = r#"{"releases":[{"filename":"a.zip","metadata":[{"flavor":"wrath"}]}]}"#;
        for answers in [&[][..], &[("/release.json", old)], &[("/release.json", "offline")]] {
            let source = AddOns::with_api(Arc::new(Web::with(answers)), "https://api");
            assert_eq!(source.versions(&[questie.to_string()]), []);
        }
    }

    #[test]
    fn a_search_asks_once_or_not_at_all() {
        let names = |source: &AddOns, query: &str| -> Vec<String> {
            source.search(query, 10).unwrap().into_iter().map(|app| app.name).collect()
        };
        let web = || {
            Web::with(&[
                ("q=repo:", PROJECTS),
                ("q=pawn in:name topic:wow-addon", PROJECTS),
                ("/listing/valheim/", VALHEIM),
            ])
        };
        let answers = Arc::new(web());
        let source = AddOns::with_api(answers.clone(), "https://api").asking_thunderstore();
        assert_eq!(names(&source, "wow big wigs"), ["BigWigs"]);
        assert_eq!(answers.asked().len(), 1, "GitHub alone");
        assert_eq!(names(&source, "wow pawn"), ["Pawn"]);
        assert_eq!(source.search("wow pawn", 10).unwrap()[0].summary, "", "an address says nothing of it");
        assert_eq!(answers.asked().len(), 2);
        assert_eq!(names(&source, "wow addons"), ["Bartender4", "BigWigs", "Pawn"]);
        assert_eq!(answers.asked().len(), 1);
        assert_eq!(names(&source, "valheim quick slots"), ["EquipmentAndQuickSlots"]);
        assert!(
            matches!(answers.asked().as_slice(), [url] if url.contains("/listing/valheim/?ordering=most-downloaded&q=quick%20slots"))
        );
        // A game by its name alone, a question, two letters, an everyday word: nobody is asked.
        for query in ["World of Warcraft", "valheim", "how do i edit a pdf file", "ab", ""] {
            assert!(names(&source, query).is_empty() && answers.asked().is_empty(), "{query}");
        }
        assert_eq!(Asked::read("peak design").game, None);
        assert_eq!(Asked::read("peak mods").game.map(|game| game.name), Some("PEAK"));
        // What a game's page has listed is found without asking Thunderstore.
        let kept = Arc::new(Web { kept: vec!["/listing/valheim/"], ..web() });
        let source = AddOns::with_api(kept.clone(), "https://api").asking_thunderstore();
        assert_eq!(names(&source, "equipment and quick slots"), ["EquipmentAndQuickSlots"]);
        assert!(names(&source, "quick slots").is_empty(), "a part of a name, and no game");
        assert!(kept.asked().is_empty());
        // A site that does not answer is no word for the person, but it is not "nothing there".
        let offline = AddOns::with_api(Arc::new(Web::with(&[("search/repositories", "offline")])), "https://api")
            .asking_thunderstore();
        assert_eq!(offline.search_in_full("warcraft bartender", 10).unwrap(), (Vec::new(), false));
    }

    /// Most searches are for something else than a mod.
    #[test]
    fn a_search_that_names_no_game_asks_nobody_and_finds_only_what_was_meant() {
        let web = Arc::new(Web::with(&[("search/repositories", PROJECTS)]));
        let source = AddOns::with_api(web.clone(), "https://api");
        let names = |query: &str| -> Vec<String> {
            source.search(query, 10).unwrap().into_iter().map(|app| app.name).collect()
        };
        // Each is in the names of some of Balatro's mods, and some begin one.
        for query in ["steam", "video", "clock", "art", "reddit", "minecraft", "twitch", "mobile", "solar", "soup"] {
            assert_eq!(names(query), Vec::<String>::new(), "{query}");
        }
        assert_eq!(names("steamodded"), ["Steamodded"]);
        assert_eq!(names("Talisman"), ["Talisman"]);
        assert_eq!(names("blueprint"), ["Blueprint"], "an everyday word, and all of a mod's name");
        // World of Warcraft's best known, by the list that is in this file.
        let [bartender] = source.search("bartender", 10).unwrap().try_into().unwrap();
        assert_eq!(bartender.id.to_string(), "addon:github/world-of-warcraft/Nevcairiel/Bartender4");
        assert_eq!((bartender.author.as_str(), bartender.beside), ("Nevcairiel", Some(Beside::AddOn)));
        assert_eq!(names("deadly boss mods"), ["Deadly Boss Mods"]);
        assert_eq!(web.asked(), Vec::<String>::new());
        // With the game named, whatever holds the word is found.
        let clocks = names("balatro clock");
        assert!(!clocks.is_empty() && clocks.iter().all(|name| name.to_lowercase().contains("clock")), "{clocks:?}");
        assert_eq!(web.asked(), Vec::<String>::new());
    }

    #[test]
    fn github_switched_off_is_not_asked_for_add_ons_either() {
        let web = Arc::new(Web::with(&[("search/repositories", PROJECTS), ("/release.json", BIGWIGS)]));
        let store = Arc::new(Shop::default());
        let sources: Vec<Arc<dyn Source>> = vec![store, Arc::new(AddOns::with_api(web.clone(), "https://api"))];
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let mut catalog = crate::Catalog::with_sources(linux, web.clone(), sources, Default::default());
        let warcraft = world_of_warcraft().id();
        assert!(!catalog.search("wow big wigs").apps.is_empty() && !web.asked().is_empty());
        assert!(!catalog.community_add_ons(&warcraft).apps.is_empty() && !web.asked().is_empty());
        catalog.disabled = vec![SourceKind::GitHub];
        for query in ["wow big wigs", "wow addons", "bigwigs"] {
            assert_eq!(catalog.search(query).apps, Vec::new(), "{query}");
        }
        assert_eq!(catalog.community_add_ons(&warcraft).apps, Vec::new());
        assert_eq!(web.asked(), Vec::<String>::new());
        assert_eq!(catalog.search("steamodded").apps.len(), 2, "what is on no other source is still there");
    }

    /// An app that is about games, and not about what is added to them, has these on a game's
    /// page and nowhere else.
    #[test]
    fn sources_kept_for_add_ons_alone_are_not_searched() {
        let web = Arc::new(Web::with(&[("search/repositories", PROJECTS), ("/release.json", BIGWIGS)]));
        let sources: Vec<Arc<dyn Source>> = vec![Arc::new(AddOns::with_api(web.clone(), "https://api"))];
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let mut catalog = crate::Catalog::with_sources(linux, web.clone(), sources, Default::default());
        catalog.only_add_ons = vec![SourceKind::AddOns, SourceKind::GitHub];
        assert_eq!(catalog.search("wow big wigs").apps, Vec::new());
        assert_eq!(catalog.active_sources(), Vec::new());
        assert_eq!(web.asked(), Vec::<String>::new());
        let found = catalog.community_add_ons(&world_of_warcraft().id());
        assert!(!found.apps.is_empty());
        // And switched off by the person, they are off.
        catalog.disabled = vec![SourceKind::GitHub];
        assert_eq!(catalog.community_add_ons(&world_of_warcraft().id()).apps, Vec::new());
    }

    #[test]
    fn what_is_said_below_add_ons_is_true_of_them() {
        let some = |whole, more| Community { apps: vec![AppSummary::new(valheim(), "One")], whole, more };
        assert_eq!(some(true, false).note(true), "");
        assert!(some(true, true).note(true).contains("Search for one"));
        assert!(!some(true, true).note(false).contains("Search"), "where none would find it");
        assert!(some(false, true).note(true).contains("may be more"));
        assert_eq!(Community { apps: Vec::new(), whole: false, more: false }.note(true), "");
    }

    /// A store that has an app of any name, and writes down what it was asked.
    #[derive(Default)]
    struct Shop(Mutex<Vec<String>>);
    impl Shop {
        fn asked(&self) -> Vec<String> {
            std::mem::take(&mut *self.0.lock().unwrap())
        }
    }
    impl Source for Shop {
        fn kind(&self) -> SourceKind {
            SourceKind::Steam
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, query: &str, _: usize) -> Result<Vec<AppSummary>> {
            self.0.lock().unwrap().push(query.to_string());
            Ok(Vec::new())
        }
        fn search_hits_are_final(&self) -> Option<&'static str> {
            Some("Steam")
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            self.0.lock().unwrap().push(key.to_string());
            Ok(AppSummary::new(AppId::new(SourceKind::Steam, key), "Balatro"))
        }
        fn releases(&self, _: &str) -> Result<Vec<Release>> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn the_store_is_asked_for_a_game_only_where_one_of_its_mods_is_shown() {
        let shop = Arc::new(Shop::default());
        let web = Arc::new(Web::default());
        let sources: Vec<Arc<dyn Source>> = vec![shop.clone(), Arc::new(AddOns::new(web.clone()))];
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let mut catalog = crate::Catalog::with_sources(linux, web, sources, Default::default());
        let names = |catalog: &crate::Catalog, query: &str| -> Vec<String> {
            catalog.search(query).apps.into_iter().map(|app| app.name).collect()
        };
        assert_eq!(names(&catalog, "steam"), Vec::<String>::new());
        assert_eq!(shop.asked(), ["steam"]);
        assert_eq!(names(&catalog, "steamodded"), ["Balatro", "Steamodded"]);
        assert_eq!(shop.asked(), ["steamodded", "2379780"]);
        // Left out by Family mode, it needs no game either.
        catalog.set_parental(crate::parental::Policy { family_mode: true, adult_on_home: false, up_to_age: Some(12) });
        assert_eq!(names(&catalog, "steamodded"), Vec::<String>::new());
        assert_eq!(shop.asked(), ["steamodded"]);
    }

    /// A store that sells a game of a mod's name, and Balatro, which may be installed.
    struct Sells(Option<String>);
    impl Source for Sells {
        fn kind(&self) -> SourceKind {
            SourceKind::Steam
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            let sold = |key: &str, name: &str| AppSummary::new(AppId::new(SourceKind::Steam, key), name);
            let balatro = AppSummary { installed_version: self.0.clone(), ..sold("2379780", "Balatro") };
            Ok(vec![sold("5", "Talisman"), balatro])
        }
        fn search_hits_are_final(&self) -> Option<&'static str> {
            Some("Steam")
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, _: &str) -> Result<Vec<Release>> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn what_makes_way_for_an_app_does_not_tell_what_is_installed() {
        let found = |installed: Option<&str>, for_anybody: bool| -> Vec<String> {
            let web = Arc::new(Web::default());
            let store = Arc::new(Sells(installed.map(str::to_string)));
            let sources: Vec<Arc<dyn Source>> = vec![store, Arc::new(AddOns::new(web.clone()))];
            let linux = Platform::preset("linux-x64-arch").unwrap();
            let mut catalog = crate::Catalog::with_sources(linux, web, sources, Default::default());
            if for_anybody {
                catalog.answer_anybody();
            }
            catalog.search("talisman").apps.iter().map(|app| app.id.to_string()).collect()
        };
        assert_ne!(found(Some("1"), false), found(None, false), "whoever has the game is shown its mod");
        assert_eq!(found(Some("1"), true), found(None, true));
    }

    #[test]
    fn no_answer_is_not_no_add_ons() {
        let warcraft = world_of_warcraft().id();
        let list = |answers: &[(&'static str, &str)]| {
            let community = catalog(false, answers).community_add_ons(&warcraft);
            (community.apps.into_iter().map(|app| app.name).collect::<Vec<_>>(), community.whole)
        };
        let known = ("BigWigsMods/BigWigs/releases/latest/download/release.json", BIGWIGS);
        let silent = ("/releases/latest/download/release.json", "offline");
        let found = ("search/repositories", PROJECTS);
        assert_eq!(list(&[("search/repositories", "offline")]), (Vec::new(), false));
        assert_eq!(list(&[found, silent]), (Vec::new(), false), "found, and none could be looked into");
        assert_eq!(list(&[found, known, silent]), (vec!["BigWigs".to_string()], false), "the others may be more");
        assert_eq!(list(&[found]), (Vec::new(), true), "none of them has anything to install");
        assert_eq!(list(&[("search/repositories", "<html>")]), (Vec::new(), false), "not a list at all");
        // GitHub ran out of time, and says so.
        let some = PROJECTS.replace(r#""incomplete_results":false"#, r#""incomplete_results":true"#);
        assert_eq!(list(&[("search/repositories", &some), known]), (vec!["BigWigs".to_string()], false));
        // One of the three lists was not heard, and the others had nothing.
        let nothing = ("search/repositories", r#"{"items":[]}"#);
        assert_eq!(list(&[("q=repo:", "offline"), nothing]), (Vec::new(), false));
        assert!(catalog(false, &[]).community_add_ons(&AppId::new(SourceKind::Steam, "10")).whole);
    }

    #[test]
    fn a_site_that_has_more_than_was_asked_for_says_so() {
        let warcraft = world_of_warcraft().id();
        let more = |found: &str, limit: usize| {
            let web = Web::with(&[("search/repositories", found), ("/release.json", BIGWIGS)]);
            let all = AddOns::with_api(Arc::new(web), "https://api").community_add_ons(&warcraft, limit).unwrap();
            (all.apps.len(), all.whole, all.more)
        };
        assert_eq!((more(PROJECTS, 3), more(PROJECTS, 2)), ((3, true, false), (2, true, true)));
        let of_many = PROJECTS.replace(r#""total_count":4"#, r#""total_count":2954"#);
        assert_eq!(more(&of_many, 3), (3, true, true));
        // Thunderstore counts them, and its second page may not come.
        let valheims = |answers: &[(&'static str, &str)]| {
            let source = AddOns::with_api(Arc::new(Web::with(answers)), "https://api").asking_thunderstore();
            let all = source.community_add_ons(&valheim(), 10).unwrap();
            (all.apps.len(), all.whole, all.more)
        };
        let many = VALHEIM.replace(r#""count":5"#, r#""count":500"#);
        assert_eq!(valheims(&[("/listing/valheim/", VALHEIM)]), (1, true, false));
        assert_eq!(valheims(&[("/listing/valheim/", &many)]), (1, true, true));
        assert!(!valheims(&[("page=2", "offline"), ("/listing/valheim/", &many)]).1);
    }

    /// Something on GitHub, as a source of add-ons shows it: one like any other, and one
    /// that says of itself what is not listed.
    struct Made;
    impl Source for Made {
        fn kind(&self) -> SourceKind {
            SourceKind::AddOns
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            let bars = AppSummary::new(AppId::new(SourceKind::AddOns, "github/world-of-warcraft/ann/Bars"), "Bars");
            let mut round =
                AppSummary::new(AppId::new(SourceKind::AddOns, "github/world-of-warcraft/b/Bars"), "Bars B");
            round.summary = "Bypasses the licence check.".to_string();
            assert!(crate::declined::declined(&round));
            Ok(vec![bars, round])
        }
        fn community_add_ons(&self, _: &AppId, limit: usize) -> Result<Community> {
            Ok(Community::first_of(self.search("", limit)?, limit))
        }
        fn search_hits_are_final(&self) -> Option<&'static str> {
            Some("Game add-on")
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, _: &str) -> Result<Vec<Release>> {
            Ok(Vec::new())
        }
    }

    fn with_made(shop: Arc<Shop>) -> crate::Catalog {
        let sources: Vec<Arc<dyn Source>> = vec![shop, Arc::new(Made)];
        let linux = Platform::preset("linux-x64-arch").unwrap();
        crate::Catalog::with_sources(linux, Arc::new(Web::default()), sources, Default::default())
    }

    #[test]
    fn a_search_leaves_out_an_add_on_that_says_it_gets_round_a_check() {
        let found = with_made(Arc::default()).search("bars").apps;
        assert_eq!(found.into_iter().map(|app| app.name).collect::<Vec<_>>(), ["Bars"]);
    }

    #[test]
    fn a_games_list_leaves_out_an_add_on_that_says_it_gets_round_a_check() {
        let listed = with_made(Arc::default()).community_add_ons(&world_of_warcraft().id()).apps;
        assert_eq!(listed.into_iter().map(|app| app.name).collect::<Vec<_>>(), ["Bars"]);
    }

    /// An everyday word that a mod of Balatro is called by finds it, on purpose: somebody may
    /// mean it. It makes way for an app of that name.
    #[test]
    fn a_mod_called_by_an_everyday_word_makes_way_for_an_app_of_that_name() {
        /// A store with one app, which a search finds or does not.
        struct One(AppSummary, bool);
        impl Source for One {
            fn kind(&self) -> SourceKind {
                self.0.id.source
            }
            fn available_on(&self, _: &Platform) -> bool {
                true
            }
            fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
                Ok(self.1.then(|| self.0.clone()).into_iter().collect())
            }
            fn search_hits_are_final(&self) -> Option<&'static str> {
                Some("App")
            }
            fn summary(&self, _: &str) -> Result<AppSummary> {
                Ok(self.0.clone())
            }
            fn releases(&self, _: &str) -> Result<Vec<Release>> {
                Ok(Vec::new())
            }
        }
        let found = |app: &str, name: &str, installed: bool, query: &str| -> Vec<String> {
            let app = AppSummary::new(AppId::parse(app).unwrap(), name);
            let mut game = AppSummary::new(AppId::new(SourceKind::Steam, "2379780"), "Balatro");
            game.installed_version = installed.then(|| "installed".to_string());
            let web: Arc<dyn Http> = Arc::new(Web::default());
            let add_ons = Arc::new(AddOns::new(web.clone()));
            let sources: Vec<Arc<dyn Source>> = vec![Arc::new(One(game, false)), Arc::new(One(app, true)), add_ons];
            let linux = Platform::preset("linux-x64-arch").unwrap();
            let catalog = crate::Catalog::with_sources(linux, web, sources, Default::default());
            let mut names: Vec<String> = catalog.search(query).apps.into_iter().map(|app| app.name).collect();
            names.sort();
            names
        };
        let (other, app) = ("flathub:org.example.Other", "flathub:org.example.Blueprint");
        assert_eq!(found(other, "Other", false, "blueprint"), ["Balatro", "Blueprint", "Other"]);
        assert_eq!(found(app, "Blueprint", false, "blueprint"), ["Blueprint"]);
        assert_eq!(found(app, "Blueprint", true, "blueprint"), ["Balatro", "Blueprint", "Blueprint"]);
        assert!(found(app, "Blueprint", false, "balatro blueprint").len() >= 3, "the game is named");
    }

    #[test]
    fn a_project_goes_by_a_name_people_would_say() {
        for (project, name) in [
            ("0xbs/premade-groups-filter", "Premade Groups Filter"),
            ("kemayo/wow-appearancetooltip", "Appearancetooltip"),
            ("Tercioo/Plater-Nameplates", "Plater Nameplates"),
            ("WeakAuras/WeakAuras2", "WeakAuras"),
            ("ann/wow-addon", "Wow Addon"),
        ] {
            assert_eq!(title(project), name);
        }
        for (project, _) in WELL_KNOWN {
            assert!(Key::read(&games::on_github(world_of_warcraft(), project).key).is_some(), "{project}");
        }
    }

    /// A game's own store: it knows Valheim, for everybody or for adults only.
    struct Store(bool);
    impl Source for Store {
        fn kind(&self) -> SourceKind {
            SourceKind::Steam
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, query: &str, _: usize) -> Result<Vec<AppSummary>> {
            Ok(if query.contains("inventory") { vec![self.summary("892970")?] } else { Vec::new() })
        }
        fn search_hits_are_final(&self) -> Option<&'static str> {
            Some("Steam")
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            let mut app = AppSummary::new(AppId::new(SourceKind::Steam, key), "Valheim");
            app.adult = self.0;
            Ok(app)
        }
        fn releases(&self, _: &str) -> Result<Vec<Release>> {
            Ok(Vec::new())
        }
    }

    fn catalog(for_adults: bool, answers: &[(&'static str, &str)]) -> crate::Catalog {
        let web: Arc<dyn Http> = Arc::new(Web::with(answers));
        let sources: Vec<Arc<dyn Source>> = vec![
            Arc::new(Store(for_adults)),
            Arc::new(AddOns::with_api(web.clone(), "https://api").asking_thunderstore()),
        ];
        crate::Catalog::with_sources(Platform::preset("linux-x64-arch").unwrap(), web, sources, Default::default())
    }

    #[test]
    fn a_search_has_the_game_before_what_was_made_for_it() {
        let answers = [("/listing/valheim/", VALHEIM)];
        let found = |catalog: &crate::Catalog, query: &str| -> Vec<(String, Option<String>)> {
            catalog.search(query).apps.into_iter().map(|app| (app.name, app.install_label)).collect()
        };
        let both = [
            ("Valheim".to_string(), Some("Steam".to_string())),
            ("EquipmentAndQuickSlots".to_string(), Some("Game add-on".to_string())),
        ];
        let mut catalog = catalog(false, &answers);
        assert_eq!(found(&catalog, "valheim quick slots"), both);
        // Found by its own store as well, it is there once.
        assert_eq!(found(&catalog, "valheim inventory"), both);
        // Where that store is switched off, the add-on is there by itself.
        catalog.disabled = vec![SourceKind::Steam];
        assert_eq!(found(&catalog, "valheim quick slots"), both[1..]);
    }

    #[test]
    fn family_mode_holds_on_every_way_to_an_add_on() {
        let for_adults = EPIC_LOOT.replace(r#""is_nsfw":false"#, r#""is_nsfw":true"#);
        let answers = [
            ("/listing/valheim/RandyKnapp/EpicLoot/", for_adults.as_str()),
            ("/listing/valheim/denikson/BepInExPack_Valheim/", LOADER),
            ("/listing/valheim/", VALHEIM),
        ];
        let loot = AppId::parse("addon:thunderstore/valheim/RandyKnapp/EpicLoot").unwrap();
        let loader = AppId::parse("addon:thunderstore/valheim/denikson/BepInExPack_Valheim").unwrap();
        let mut catalog = catalog(true, &answers);
        assert_eq!(catalog.community_add_ons(&valheim()).apps.len(), 1);
        assert!(catalog.add_on_package(&loot, None, false).is_ok());
        let family = |up_to_age| crate::parental::Policy { family_mode: true, adult_on_home: false, up_to_age };
        catalog.set_parental(family(None));
        assert!(catalog.add_on_package(&loot, None, false).is_err() && catalog.details(&loot).is_err());
        assert!(catalog.add_on_package(&loot, None, true).is_err(), "marked for adults by the site");
        assert!(catalog.add_on_package(&loader, None, false).is_ok());
        // What is for a game that is left out is left out with it, and not shown alone.
        assert!(catalog.search("valheim quick slots").apps.is_empty());
        // With an age chosen, nobody says for whom any of these is.
        catalog.set_parental(family(Some(12)));
        assert!(catalog.community_add_ons(&valheim()).apps.is_empty());
        assert!(catalog.details(&loader).is_err());
        assert!(catalog.add_on_package(&loader, None, false).is_err(), "a new one is refused");
        assert!(catalog.add_on_package(&loader, None, true).is_ok(), "one that is there is still brought up to date");
    }

    #[test]
    fn an_add_ons_page_offers_its_file_or_says_that_there_is_none() {
        let versions =
            r#"[{"version_number":"0.16.4","datetime_created":"2026-12-24T17:12:58.607801Z","download_count":10694}]"#;
        let releases = format!("[{}]", release("ann/Bars", "v1", false, &["Bars-v1.zip"]));
        let catalog = catalog(
            false,
            &[
                ("/listing/valheim/RandyKnapp/EpicLoot/", EPIC_LOOT),
                ("/package/RandyKnapp/EpicLoot/versions/", versions),
                ("ann/Bars/releases?per_page", releases.as_str()),
                (
                    "repos/ann/Bars",
                    r#"{"id":4,"name":"Bars","full_name":"ann/Bars","owner":{"login":"ann"},"html_url":"https://github.com/ann/Bars"}"#,
                ),
            ],
        );
        let loot = AppId::parse("addon:thunderstore/valheim/RandyKnapp/EpicLoot").unwrap();
        let page = catalog.details(&loot).unwrap();
        let offered = page.release.unwrap().options.remove(0);
        assert_eq!((offered.label().as_str(), offered.plan.action), ("Game add-on", crate::plan::Action::AddOn));
        assert_eq!(page.unavailable_reason, None);
        assert_eq!(catalog.add_on_to(&loot).map(|game| game.id), Some(valheim()));
        use crate::catalog::UpdateStatus;
        assert!(
            matches!(catalog.check_update(&loot, "0.16.3"), UpdateStatus::Available { version, .. } if version == "0.16.4")
        );
        assert_eq!(catalog.check_update(&loot, "0.16.4"), UpdateStatus::UpToDate);
        let bars = catalog.details(&AppId::parse("addon:github/world-of-warcraft/ann/Bars").unwrap()).unwrap();
        assert_eq!(bars.unavailable_reason.as_deref(), Some(NOT_FROM_HERE));
        // An app of the same name is another thing.
        let mut same = AppSummary::new(AppId::new(SourceKind::Flathub, "org.example.Bars"), "Bars");
        same.homepage = bars.summary.homepage.clone();
        assert!(!crate::merge::same_app(&bars.summary, &same) && !crate::merge::is_shop_game(&bars.summary));
    }

    /// What an add-on is called is asked at no store, and an app's name not among add-ons
    /// or AI models.
    #[test]
    fn an_add_on_and_an_app_of_its_name_are_not_looked_for_at_each_other() {
        struct Apps(SourceKind, Mutex<Vec<String>>);
        impl Source for Apps {
            fn kind(&self) -> SourceKind {
                self.0
            }
            fn available_on(&self, _: &Platform) -> bool {
                true
            }
            fn search(&self, query: &str, _: usize) -> Result<Vec<AppSummary>> {
                self.1.lock().unwrap().push(query.to_string());
                Ok(Vec::new())
            }
            fn summary(&self, key: &str) -> Result<AppSummary> {
                Err(Error::NotFound(key.to_string()))
            }
            fn releases(&self, _: &str) -> Result<Vec<Release>> {
                Ok(Vec::new())
            }
        }
        use SourceKind::{AddOns, Extensions, Flathub, HuggingFace, Snap, Steam};
        let all =
            [AddOns, Extensions, HuggingFace, Flathub, Snap, Steam].map(|kind| Arc::new(Apps(kind, Mutex::default())));
        let asked = || -> Vec<SourceKind> {
            all.iter().filter(|one| !std::mem::take(&mut *one.1.lock().unwrap()).is_empty()).map(|one| one.0).collect()
        };
        let sources = all.iter().map(|one| one.clone() as Arc<dyn Source>).collect();
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let catalog = crate::Catalog::with_sources(linux, Arc::new(Web::default()), sources, Default::default());
        // (Each id is asked for once in a run: these are in no other test.)
        for add_on in ["addon:github/world-of-warcraft/apart/Bars", "ext:open-vsx/apart/bars", "hf:apart/bars"] {
            catalog.elsewhere(&AppSummary::new(AppId::parse(add_on).unwrap(), "Bars"));
            assert_eq!(asked(), [], "{add_on}");
        }
        catalog.elsewhere(&AppSummary::new(AppId::parse("flathub:org.apart.Bars").unwrap(), "Bars"));
        assert_eq!(asked(), [Snap]);
        // Nor what it does, for others like it.
        let mut app = AppSummary::new(AppId::parse("flathub:org.apart.Bars").unwrap(), "Bars");
        app.summary = "Tiling panels with weather widgets".into();
        catalog.similar(&app, &[], 6);
        assert_eq!(asked(), [Flathub, Snap]);
    }
}
