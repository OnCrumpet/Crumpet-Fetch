//! The store's brain: combines sources, the index and the compatibility engine into the
//! three questions a UI asks: what should I show, what matches this search, and what
//! exactly can this machine install from this app?

use crate::asset::classify;
use crate::charts::Charts;
use crate::compat::evaluate;
use crate::error::{Error, Result};
use crate::http::Http;
use crate::index::{Index, Section};
use crate::makers::Makers;
use crate::model::{AppDetails, AppId, AppSummary, HiddenAsset, InstallOption, Release, ResolvedRelease, SourceKind};
use crate::plan;
use crate::platform::Platform;
#[cfg(feature = "net")]
use crate::source::system::Backend;
use crate::source::system::SystemRepos;
use crate::source::{aur::Aur, github::GitHub, Source};
use std::sync::Arc;

#[derive(Debug, Clone, Default)]
pub struct SearchOutcome {
    /// Only apps with something installable on this machine.
    pub apps: Vec<AppSummary>,
    /// How many matches were dropped because nothing in their releases fits this machine.
    pub hidden: usize,
    /// One message per source that failed; the other sources' results are still shown.
    pub errors: Vec<String>,
    /// At least one source answered, if only to say it has nothing.
    pub answered: bool,
    /// What was searched for instead, when the words typed found nothing and a
    /// known name lies a slip of the fingers away (see `spelling`).
    pub meant: Option<String>,
    /// The words typed found things, but nothing named like them: what was meant was
    /// looked for too, and comes first ("firfox": Firefox, then the rest).
    pub meant_first: bool,
    /// The kind of app the search described without naming one ("PDF readers"
    /// for "edit a pdf"), whose apps then come first.
    pub about: Option<String>,
    /// The app typed is not to be had on this device, and what is known of that. Only
    /// in a search's last word: until every source has answered, one may yet have it.
    pub absent: Option<crate::absent::Absent>,
}

/// What one source answered to a search (see `Catalog::answer_of`).
struct Answer {
    kind: SourceKind,
    hits: Vec<AppSummary>,
    hidden: usize,
    /// The names of those that have nothing for this device, or were not looked into.
    left_out: Vec<String>,
    /// It had its say (see `Source::search_in_full`).
    in_full: bool,
    error: Option<Error>,
}

/// What is known at the end of a search beside what it found.
#[derive(Default)]
struct Rest {
    /// The names of what was found and has nothing for this device.
    left_out: Vec<String>,
    /// What Family mode left out.
    kept_back: Vec<AppSummary>,
    /// The sources that did not answer.
    failed: Vec<SourceKind>,
}

/// The row and the category of whole systems (see `categories::ALL`).
pub const OPERATING_SYSTEMS: &str = "Operating systems";

pub struct Catalog {
    pub platform: Platform,
    pub(crate) sources: Vec<Arc<dyn Source>>,
    index: Index,
    http: Arc<dyn Http>,
    /// How many search hits per source get their releases checked. Each check is one
    /// API request, so this is the knob that trades completeness for rate limit.
    pub check_limit: usize,
    /// Signed in to GitHub, with its larger allowance.
    pub github_signed_in: bool,
    /// The makers whose own torrents a search looks for (see `official`).
    pub official: &'static [crate::official::Publisher],
    /// The folder of torrent search plugins the person added, and a folder of the
    /// store's own for what runs them. `None`: no plugin is ever asked.
    torrent_plugins: Option<(std::path::PathBuf, std::path::PathBuf)>,
    /// Treat pre-releases like stable releases (a user setting).
    pub include_prereleases: bool,
    /// Also find what does not run on this device (a user setting): projects with no
    /// file for it, and what the stores of other systems have. Marked [`NOT_HERE`],
    /// last in a search, never on the home page and never installable here.
    pub show_everything: bool,
    /// All in it is made up (see [`Catalog::demo`]): nothing of the person's own is shown.
    made_up: bool,
    /// Set with [`Catalog::answer_anybody`], and shared with the sources that say what is
    /// on this device.
    for_anybody: Arc<std::sync::atomic::AtomicBool>,
    /// Sources the person switched off in Settings: not searched, not on the home page.
    /// An app from one can still be opened by its link.
    pub disabled: Vec<SourceKind>,
    /// Sources that are here for add-ons alone (see [`Catalog::community_add_ons`]): not
    /// searched and with no rows, though they are not switched off. For a client that is
    /// about something else than what they have; none unless it says so.
    pub only_add_ons: Vec<SourceKind>,
    /// Recommend the apps nearly everyone expects (`essentials`): rows on the home
    /// page and extra weight in a search. On unless the person switched it off.
    pub essentials: bool,
    /// Count what Crumpet's own testers found (`tested`) in a search. On unless the
    /// person switched it off.
    pub own_tests: bool,
    /// On a Linux that runs Android apps: offer those that are not here yet. Off for a person
    /// who switched them off while some are here (see [`Catalog::know_android_here`]), which
    /// get their updates still.
    pub new_android_apps: bool,
    /// Go by the list of games whose anti-cheat keeps them off Linux (`anticheat`). On
    /// unless the person switched it off.
    pub anticheat: bool,
    /// Set with [`Catalog::ask_protondb`], and shared with Steam's source.
    no_protondb: Arc<std::sync::atomic::AtomicBool>,
    /// The kind of app the person asked to be offered first, where there is a choice.
    pub prefer: crate::compat::Prefer,
    /// Family mode and whether adult things may be on the home page. See `parental`.
    pub parental: crate::parental::Policy,
    /// Whether Family mode goes by age just now, shared with the sources that look
    /// ratings up harder when it does. Set with [`Catalog::set_parental`].
    ages_matter: Arc<std::sync::atomic::AtomicBool>,
    /// What only an app's own page says of its age, as far as it was asked for in Family
    /// mode, and when (see [`Catalog::look_up_ages`]). None: there was no answer.
    pub(crate) ages: std::sync::Mutex<std::collections::HashMap<AppId, KnownAge>>,
    /// The games the person's GOG account owns, shared with the GOG source: for
    /// these it offers the installer itself, not only GOG's page.
    gog_owned: Arc<std::sync::RwLock<Vec<u64>>>,
    /// The same for the stores the person added, which sell apps.
    stores_owned: crate::source::own::Owned,
    own: Option<Arc<crate::source::own::OwnSources>>,
    /// The apps for a home server, whose whole entries whoever sets one up asks for.
    servers: Option<Arc<crate::source::servers::Servers>>,
    /// Crumpet OS, on a system it can be put beside.
    crumpet_os: Option<Arc<crate::crumpet_os::Offer>>,
    /// The games the person's Epic account owns, shared with the Epic source likewise.
    epic_owned: Arc<std::sync::RwLock<Vec<crate::account::EpicGame>>>,
    /// What the person has of places that are no source any more (see `source::theirs`).
    theirs: crate::source::theirs::Kept,
    /// What the person's itch.io account owns, and a way to ask for a game's files.
    itch: Arc<std::sync::RwLock<crate::source::itch::Mine>>,
    /// How far each source's lists have been followed at the end of the home page,
    /// and the kinds of app the person has, whose lists come first (see `shelves`).
    turns: std::sync::Mutex<std::collections::HashMap<SourceKind, crate::shelves::Turns>>,
    interests: std::sync::RwLock<Vec<String>>,
    /// How many helpings the other sources have given since the home page started
    /// over: GitHub without a sign-in waits for a few (see `more_collections`).
    helpings: std::sync::atomic::AtomicUsize,
    /// The sources that have said they have no more for the end of the home page
    /// since it started over: once all but GitHub have, GitHub does not wait.
    ended: std::sync::Mutex<std::collections::HashSet<SourceKind>>,
    /// Star ratings, once loaded, and the catalog that links packages to rated ids.
    /// Shared, so a rebuilt catalog keeps what an earlier one fetched.
    ratings: Arc<std::sync::RwLock<Option<Rated>>>,
    /// How widely each app is used, by the public numbers (see `charts`): the bundled
    /// ones until [`Catalog::load_charts`]. Shared like the ratings.
    charts: Arc<std::sync::RwLock<Arc<Charts>>>,
    /// The last days' picks, once read from their file (see `picks`).
    pub(crate) picks_kept: std::sync::Mutex<Option<crate::picks::Kept>>,
    /// Where the distribution's AppStream catalog is (empty in the demo and tests).
    pub appstream_dirs: Vec<std::path::PathBuf>,
    /// The home page's rows as last worked out, with what they were worked out from
    /// (the sources in use, the stores' numbers, and whether what is most used is shown).
    /// The page is redrawn
    /// often and a search looks at it too; the rows only change when those do.
    featured_cache: std::sync::Mutex<Option<FeaturedRows>>,
    /// The person's language, shared with the sources that have texts in several
    /// (F-Droid-format repositories). Set with [`Catalog::set_language`].
    language: Arc<std::sync::RwLock<String>>,
    /// The Flatpak stores the person added, shared with Flathub, which tells its own apps
    /// from theirs. Set with [`Catalog::use_flatpak_stores`].
    flatpak_stores: Arc<std::sync::RwLock<Vec<crate::source::flatpaks::Added>>>,
    /// Where repositories' lists are kept. `None` in the demo and in tests, which
    /// read no repository.
    repos_cache: Option<std::path::PathBuf>,
    /// Where what is kept of signed stores goes (see `source::signed`).
    stores_at: Option<crate::source::signed::Places>,
    /// F-Droid's own signed index, where this device reads it (see `source::fdroid`).
    fdroid_index: Option<Arc<crate::fdroid::cache::Repo>>,
    /// The person's other repositories (see `source::repos`).
    repositories: Option<Arc<crate::fdroid::Set>>,
    /// What projects' own `crumpet.json` said (see `makers`), and when it was asked:
    /// most projects have none, which is as good an answer.
    makers: Told,
    /// The apps that are part of the system itself (see `built_in`).
    built_in: Vec<crate::built_in::BuiltIn>,
    /// The Android apps on this Linux. Set with [`Catalog::know_android_here`].
    android_here: std::sync::RwLock<Vec<AndroidHere>>,
}

/// An Android app that is on this Linux, set up through Teacake (see
/// [`Catalog::know_android_here`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidHere {
    /// The id the library has it by.
    pub id: String,
    /// What Android calls it. Empty for one that is in the library alone, which came from
    /// another device: nothing of it is here, so any version may be installed.
    pub package: String,
    /// The file it was installed from, as published.
    pub file: String,
    /// It runs in Droidloom, and not in Teacake's own engine.
    pub droidloom: bool,
}

/// What an app that is on this device came as. Its updates come as the same: an Android app
/// cannot take over what was saved in the version made for Linux, nor the other way round.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CameAs {
    /// It is not here, or nothing is known of it.
    Unknown,
    /// Anything but an Android app.
    MadeForHere,
    Android(AndroidHere),
}

type Told = std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Option<Arc<Makers>>)>>;

/// The home page's rows, and what they were worked out from.
struct FeaturedRows {
    sources: Vec<SourceKind>,
    essentials: bool,
    charts: Arc<Charts>,
    rows: Vec<Section>,
}

struct Rated {
    ratings: crate::ratings::Ratings,
    components: crate::appstream::Components,
}

/// Is what a release has for this device first of all an Android app, set up through Teacake?
fn for_teacake(release: &ResolvedRelease) -> bool {
    release.options.first().is_some_and(|option| option.plan.action == plan::Action::AndroidApp)
}

/// Releases highest version first, not whichever the source lists first: a fix for
/// an old line (Godot 3.6.3) published after a new one (4.7.2) does not come before
/// it. Only where every version can be read; otherwise the source's own order, newest
/// first, stands.
fn by_version<'a>(releases: &[&'a Release]) -> Vec<&'a Release> {
    let mut ordered: Vec<&Release> = releases.to_vec();
    if releases.iter().all(|r| crate::version::compare(&r.version, &r.version).is_some()) {
        ordered.sort_by(|a, b| crate::version::compare(&b.version, &a.version).unwrap_or(std::cmp::Ordering::Equal));
    }
    ordered
}

/// The versions as an app's page lists them: highest first, real versions before test
/// builds unless the person asked for those too.
fn as_listed(releases: &[Release], with_test_builds: bool) -> Vec<&Release> {
    let mut ordered = by_version(&releases.iter().collect::<Vec<_>>());
    if !with_test_builds {
        ordered.sort_by_key(|r| r.prerelease);
    }
    ordered
}

/// One line for the search page: which source failed and why, without stuttering
/// ("GitHub: GitHub's request limit ...").
fn describe_source_error(source: SourceKind, error: &Error) -> String {
    match error {
        Error::RateLimited { .. } => error.to_string(),
        other => format!("{} search failed: {other}", source.label()),
    }
}

/// How many times the files of an app's recent releases were downloaded, when its host
/// counts. `None` when it does not, which is different from nobody having downloaded it.
fn downloads_of(releases: &[Release]) -> Option<u64> {
    let counted: Vec<u64> = releases.iter().filter_map(|r| r.downloads).collect();
    (!counted.is_empty()).then(|| counted.iter().sum())
}

/// What the person is told of the sources that failed: each distinct problem once, and
/// every store it concerns. Being offline fails them all, and is said as that where the
/// network said so; where it only did not get through, one line names all it was so for,
/// since naming the first alone read as if the others had answered.
fn reported(failed: &[(SourceKind, &Error)]) -> Vec<String> {
    let said = |error: &Error| match error {
        Error::Network(said) => said.clone(),
        _ => String::new(),
    };
    let offline = failed.iter().any(|(_, error)| crate::told::sounds_offline(&said(error)));
    // The stores a kind of failure concerns, by name.
    let named = |is: &dyn Fn(&str) -> bool| {
        let mut names: Vec<&str> = Vec::new();
        for (source, error) in failed {
            if is(&said(error)) && !names.contains(&source.label()) {
                names.push(source.label());
            }
        }
        names.join(", ")
    };
    let slow = |said: &str| said.contains("took too long to answer"); // (not shown)
    let mut lines: Vec<String> = Vec::new();
    for (source, error) in failed {
        let what = said(error);
        let line = if crate::told::sounds_unreachable(&what) {
            match offline {
                true => crate::told::NO_INTERNET.to_string(),
                false => {
                    let stores = named(&crate::told::sounds_unreachable);
                    format!("No connection to {stores}. Check your internet connection.")
                }
            }
        } else if slow(&what) {
            format!("{} took too long to answer. Try again.", named(&slow))
        } else {
            describe_source_error(*source, error)
        };
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    lines
}

/// Where the store itself is published. Its own releases are found, filtered and
/// installed exactly like any other app's.
pub const STORE_REPOSITORY: &str = "OnCrumpet/Crumpet-Store";

/// Result of checking one library entry for a newer release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    UpToDate,
    Available {
        version: String,
        label: String,
    },
    /// The check itself failed (offline, rate limited, project gone).
    Unknown(String),
}

/// When an app's page was asked for its age, and what it said: whether the app is for adults
/// only, and the youngest age it is for.
type KnownAge = (std::time::Instant, Option<(bool, Option<u8>)>);

/// What an app is labelled when it is shown although it does not run on this device.
pub const NOT_HERE: &str = "Not for this device";

/// What [`Catalog::vouched_for`] says of an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vouched {
    /// Nothing says that it is for adults only, or for somebody older.
    Yes,
    /// It is, or Family mode leaves it out.
    No,
    /// On a list still, and no longer at its store.
    Gone,
    /// Its store did not say how old one has to be, though it can.
    NotKnown,
}

/// Of an app that a source only has updates for (`SourceKind::only_updates`), where there is
/// no newer one: no fault, and not that "this project has not published any releases".
pub const NEWEST_HERE: &str = "You have the newest version.";

/// Of an app on a list of other makers' apps (`SourceKind::is_a_kept_list`), where nothing of
/// what the entry leads to is for this device: its maker may well have released something.
const NOTHING_FOR_HERE: &str = "This source has no recent file of the app for this device.";

/// Of an app whose project publishes several, where none of the releases looked at is
/// known to be of it.
const NOT_AMONG_THEM: &str = "None of this project's newest releases is of the app you have.";

/// The release that is offered, or why there is none.
type Picked = (Option<ResolvedRelease>, Option<String>);

/// Is this Windows build the way to use its service on Linux, by the list of such
/// (`related`): Battle.net, which Blizzard makes for Windows only?
fn way_through_proton(id: &AppId) -> bool {
    let id = id.to_string();
    let is_it = |member: &crate::related::Member| member.proton && member.id.eq_ignore_ascii_case(&id);
    crate::related::family_of(crate::related::families(), &id).is_some_and(|family| family.members.iter().any(is_it))
}

/// F-Droid as this device has it: every app on Android, those that do something there on a
/// Linux that runs them, and elsewhere only to be looked at.
#[cfg(any(feature = "net", test))]
fn fdroid_for(
    platform: &Platform,
    http: Arc<dyn Http>,
    cache: &std::path::Path,
    language: &Arc<std::sync::RwLock<String>>,
) -> crate::source::fdroid::FDroid {
    let fdroid = crate::source::fdroid::FDroid::new(http);
    match platform.os {
        crate::platform::Os::Android => fdroid.with_index(cache, language.clone()),
        _ if platform.runs_android() => fdroid.with_index(cache, language.clone()).through_teacake(platform),
        _ => fdroid,
    }
}

/// Is this file an app for Android: an APK, or one that Google Play installs?
fn is_androids(info: &crate::asset::AssetInfo) -> bool {
    use crate::asset::{Format, TargetOs};
    info.format == Format::Apk
        || (info.format == Format::StoreApp && info.os == TargetOs::Known(crate::platform::Os::Android))
}

/// Is what a Linux has of this app made for another system, and set up to run here:
/// winget's Windows programs, and Android's apps?
fn borrows(app: &AppSummary) -> bool {
    app.id.source == SourceKind::Winget || crate::merge::for_android(app)
}

/// Put an app that the lists know to be the same as a website straight before it,
/// where it is made for this system, and straight after it where it is a Windows build
/// on Linux.
fn sites_beside_their_apps(apps: &mut Vec<AppSummary>, linux: bool) {
    let foreign = |app: &AppSummary| linux && borrows(app) && !way_through_proton(&app.id);
    let is_app = |app: &AppSummary| {
        !matches!(app.id.source, SourceKind::Web | SourceKind::Torrent)
            && app.warning.is_none()
            && app.install_label.as_deref() != Some(NOT_HERE)
    };
    let is_site = |app: &AppSummary| app.id.source == SourceKind::Web;
    for at in 0..apps.len() {
        // What stands here, and what ought to stand before it, if that comes later.
        let here = &apps[at];
        let sooner = |other: &AppSummary| {
            (is_site(here) && is_app(other) && !foreign(other)) || (foreign(here) && is_site(other))
        };
        let later = (at + 1..apps.len())
            .find(|&later| sooner(&apps[later]) && crate::merge::known_same(&here.id, &apps[later].id));
        if let Some(later) = later {
            let first = apps.remove(later);
            apps.insert(at, first);
        }
    }
}

impl Catalog {
    pub fn new(platform: Platform, http: Arc<dyn Http>, index: Index) -> Catalog {
        let sources: Vec<Arc<dyn Source>> = vec![
            Arc::new(GitHub::new(http.clone())),
            Arc::new(
                crate::source::flathub::Flathub::new(http.clone(), Vec::new())
                    .for_arch(platform.arch)
                    .telling_fit(platform.tells_fit()),
            ),
            Arc::new(crate::source::forgejo::Forgejo::codeberg(http.clone())),
            Arc::new(Aur::new(http.clone())),
            Arc::new(crate::source::web::Websites::new(&platform)),
            // Torrents the person brings: a pasted magnet link, an opened file.
            Arc::new(crate::source::torrent::Torrents),
        ];
        Catalog {
            platform,
            sources,
            index,
            http,
            official: crate::official::PUBLISHERS,
            check_limit: 8,
            github_signed_in: false,
            torrent_plugins: None,
            include_prereleases: false,
            show_everything: false,
            made_up: false,
            for_anybody: Default::default(),
            disabled: Vec::new(),
            essentials: true,
            own_tests: true,
            new_android_apps: true,
            only_add_ons: Vec::new(),
            anticheat: true,
            no_protondb: Default::default(),
            prefer: Default::default(),
            parental: crate::parental::Policy::default(),
            ages_matter: Default::default(),
            ages: Default::default(),
            gog_owned: Default::default(),
            stores_owned: Default::default(),
            own: None,
            servers: None,
            crumpet_os: None,
            epic_owned: Default::default(),
            theirs: Default::default(),
            itch: Default::default(),
            turns: Default::default(),
            interests: Default::default(),
            helpings: Default::default(),
            ended: Default::default(),
            featured_cache: std::sync::Mutex::new(None),
            language: Default::default(),
            flatpak_stores: Default::default(),
            repos_cache: None,
            stores_at: None,
            fdroid_index: None,
            repositories: None,
            makers: Default::default(),
            built_in: Vec::new(),
            android_here: Default::default(),
            ratings: Arc::default(),
            charts: Arc::new(std::sync::RwLock::new(Arc::new(Charts::bundled()))),
            picks_kept: Default::default(),
            appstream_dirs: Vec::new(),
        }
    }

    /// Tell the catalog where Flatpak keeps installed apps, so Flathub apps that are
    /// already on the device are marked as such.
    pub fn use_flatpak_roots(&mut self, roots: Vec<std::path::PathBuf>) {
        self.use_flatpak(roots, "en");
    }

    /// The same, and say which language Flathub's names and descriptions are wanted in.
    pub fn use_flatpak(&mut self, roots: Vec<std::path::PathBuf>, language: &str) {
        let flathub = Arc::new(
            crate::source::flathub::Flathub::new(self.http.clone(), roots)
                .in_language(language)
                .for_arch(self.platform.arch)
                .telling_fit(self.platform.tells_fit())
                .beside(self.flatpak_stores.clone()),
        );
        if let Some(slot) = self.sources.iter_mut().find(|s| s.kind() == SourceKind::Flathub) {
            *slot = flathub;
        }
    }

    /// Assemble a catalog from explicit sources (other hosts, tests, future stores).
    pub fn with_sources(
        platform: Platform,
        http: Arc<dyn Http>,
        sources: Vec<Arc<dyn Source>>,
        index: Index,
    ) -> Catalog {
        Catalog {
            platform,
            sources,
            index,
            http,
            official: crate::official::PUBLISHERS,
            check_limit: 8,
            github_signed_in: false,
            torrent_plugins: None,
            include_prereleases: false,
            show_everything: false,
            made_up: false,
            for_anybody: Default::default(),
            disabled: Vec::new(),
            essentials: true,
            own_tests: true,
            new_android_apps: true,
            only_add_ons: Vec::new(),
            anticheat: true,
            no_protondb: Default::default(),
            prefer: Default::default(),
            parental: crate::parental::Policy::default(),
            ages_matter: Default::default(),
            ages: Default::default(),
            gog_owned: Default::default(),
            stores_owned: Default::default(),
            own: None,
            servers: None,
            crumpet_os: None,
            epic_owned: Default::default(),
            theirs: Default::default(),
            itch: Default::default(),
            turns: Default::default(),
            interests: Default::default(),
            helpings: Default::default(),
            ended: Default::default(),
            featured_cache: std::sync::Mutex::new(None),
            language: Default::default(),
            flatpak_stores: Default::default(),
            repos_cache: None,
            stores_at: None,
            fdroid_index: None,
            repositories: None,
            makers: Default::default(),
            built_in: Vec::new(),
            android_here: Default::default(),
            ratings: Arc::default(),
            charts: Arc::new(std::sync::RwLock::new(Arc::new(Charts::bundled()))),
            picks_kept: Default::default(),
            appstream_dirs: Vec::new(),
        }
    }

    /// Talks to the real GitHub and AUR, caching responses under `cache_dir`.
    #[cfg(feature = "net")]
    pub fn live(platform: Platform, github_token: Option<String>, cache_dir: std::path::PathBuf) -> Catalog {
        let country = crate::region::from_env().unwrap_or_else(|| "US".to_string());
        Catalog::live_in(platform, github_token, cache_dir, &country)
    }

    /// The same, asking the stores that sell things for the prices of one country
    /// (two letters, as in `CA`).
    #[cfg(feature = "net")]
    pub fn live_in(
        platform: Platform,
        github_token: Option<String>,
        cache_dir: std::path::PathBuf,
        country: &str,
    ) -> Catalog {
        let dirs = crate::dirs::Dirs { cache: cache_dir, ..crate::dirs::Dirs::for_current_user() };
        Catalog::live_for(platform, github_token, &dirs, country)
    }

    /// The same, keeping to the folders its caller uses: a client that has its own
    /// (a phone, a test, a run told where to keep its files) is not handed the
    /// recipes and Flatpak places of whoever is signed in to the device.
    #[cfg(feature = "net")]
    pub fn live_for(
        platform: Platform,
        github_token: Option<String>,
        dirs: &crate::dirs::Dirs,
        country: &str,
    ) -> Catalog {
        let cache_dir = dirs.cache.clone();
        use crate::http::{CachedHttp, NetHttp};
        use std::time::Duration;
        let has_token = github_token.as_deref().is_some_and(|t| !t.trim().is_empty());
        // An hour: GitHub's allowance without signing in is sixty requests an hour,
        // and what a search or a page asks for seldom changes sooner.
        let http = CachedHttp::new(NetHttp::new(github_token), cache_dir.join("http"), Duration::from_secs(60 * 60));
        // (Apart: it looks at every answer kept, some thousands after a while.)
        let cache = cache_dir.clone();
        std::thread::spawn(move || {
            crate::http::forget_older_than(&cache.join("http"), Duration::from_secs(30 * 24 * 60 * 60));
            crate::withdrawn::forget(&cache);
        });
        let mut catalog = Catalog::new(platform.clone(), Arc::new(http), Index::bundled());
        // The repositories this machine's own package manager is set up for come first:
        // they are maintained, signed and kept up to date by the distribution.
        for backend in [
            Backend::system_pacman_with_off(cache_dir.join(crate::source::system::OFF_LISTS)),
            Backend::system_apt(),
            Backend::system_dnf(),
            Backend::system_zypper(),
            Backend::system_apk(),
        ] {
            let repos = SystemRepos::new(backend, platform.clone()).kept_in(&cache_dir);
            catalog.sources.insert(0, Arc::new(repos.speaking(catalog.language.clone())));
        }
        // More places apps are published. They are asked only by the live catalog; the
        // demo has no stand-in for them.
        let shared = catalog.http.clone();
        catalog.sources.push(Arc::new(crate::source::gitlab::GitLab::new(shared.clone())));
        // (Homebrew has Mac apps, and for Linux programs for the command line.)
        catalog.sources.push(match platform.os {
            crate::platform::Os::Linux => Arc::new(crate::source::linuxbrew::LinuxBrew::new(shared.clone(), &platform)),
            _ => Arc::new(crate::source::homebrew::Homebrew::new(shared.clone(), &platform)),
        });
        // Lists that are kept whole on the device. Those that point at projects on the
        // code hosts read them through the sources above.
        let lists = cache_dir.join("lists");
        let hosts = crate::source::hosts::Hosts::among(&catalog.sources);
        catalog.sources.push(Arc::new(crate::source::scoop::Scoop::new(shared.clone(), lists.clone(), &platform)));
        catalog.sources.push(Arc::new(crate::source::appimagehub::AppImageHub::new(
            shared.clone(),
            lists.clone(),
            hosts.clone(),
        )));
        catalog.sources.push(Arc::new(crate::source::debget::DebGet::new(
            shared.clone(),
            lists.clone(),
            hosts.clone(),
            &platform,
            crate::source::debget::System::here(),
        )));
        catalog.sources.push(Arc::new(crate::source::obtainium::Obtainium::new(shared.clone(), lists.clone(), hosts)));
        catalog.sources.push(Arc::new(crate::source::sparkle::Sparkle::new(shared.clone(), &platform)));
        catalog.sources.push(Arc::new(crate::source::fonts::Fonts::new(shared.clone(), lists, platform.os)));
        catalog.sources.push(Arc::new(crate::source::snap::SnapStore::new(shared.clone()).for_arch(platform.arch)));
        // Ubuntu Touch's own store, on Ubuntu Touch.
        if platform.linux.as_ref().is_some_and(|l| l.ubuntu_touch) {
            let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
            let store = crate::source::openstore::OpenStore::new(shared.clone(), platform.arch, &home);
            catalog.sources.push(Arc::new(store));
        }
        // F-Droid's signed index is 78 MB the first time: read only where its apps
        // can be installed. Anywhere else F-Droid is only looked at.
        let fdroid = fdroid_for(&platform, shared, &cache_dir, &catalog.language);
        catalog.fdroid_index = fdroid.index();
        catalog.sources.push(Arc::new(fdroid));
        // The other F-Droid-format repositories, as built in until the client says
        // what the person chose (`use_repositories`).
        catalog.repos_cache = Some(cache_dir.clone());
        catalog.charts = Arc::new(std::sync::RwLock::new(Arc::new(Charts::last_kept(&cache_dir))));
        catalog.stores_at = Some(crate::source::signed::Places {
            lists: cache_dir.join("stores"),
            learned: dirs.config.join("stores"),
        });
        catalog.use_repositories(&crate::fdroid::Settings::default());
        // Windows asks its own winget; a Linux system that can run Windows programs
        // reads winget's catalog itself.
        catalog.sources.push(Arc::new(match platform.os {
            crate::platform::Os::Linux => {
                crate::source::winget::Winget::from_the_catalog(catalog.http.clone(), cache_dir.join("winget"))
                    .speaking(catalog.language.clone())
            }
            _ => crate::source::winget::Winget::new(),
        }));
        // Other stores, handed over to: they install and run what they sell.
        let shared = catalog.http.clone();
        catalog.sources.push(Arc::new(
            crate::source::steam::Steam::new(shared.clone(), &platform)
                .in_country(country)
                .rating_for(catalog.ages_matter.clone())
                .answering(catalog.for_anybody.clone())
                .leaving_out_protondb(catalog.no_protondb.clone()),
        ));
        catalog.sources.push(Arc::new(
            crate::source::appstore::MacAppStore::new(shared.clone()).in_country(country).on_macos(platform.macos),
        ));
        catalog.sources.push(Arc::new(crate::source::msstore::MicrosoftStore::new(shared.clone()).in_country(country)));
        catalog.sources.push(Arc::new(
            crate::source::gog::Gog::new(shared.clone(), &platform)
                .in_country(country)
                .owned_by(catalog.gog_owned.clone()),
        ));
        catalog.sources.push(Arc::new(
            crate::source::epic::Epic::new(shared.clone(), &platform)
                .in_country(country)
                .owned_by(catalog.epic_owned.clone()),
        ));
        catalog.sources.push(Arc::new(
            crate::source::launchers::Launchers::new(shared.clone(), &platform)
                .rated_in(country, catalog.ages_matter.clone())
                .kept_in(cache_dir.join("launchers-kept.json")),
        ));
        catalog.sources.push(Arc::new(
            crate::source::itch::Itch::new(shared.clone(), &platform).for_account(catalog.itch.clone()),
        ));
        let servers = crate::source::servers::Servers::new(shared.clone(), &platform);
        let servers = Arc::new(servers.kept_in(cache_dir.join("servers-kept.json")));
        catalog.sources.push(servers.clone());
        catalog.servers = Some(servers);
        // (After the stores that have the games: see `with_their_games`.)
        catalog.sources.push(Arc::new(crate::source::addons::AddOns::new(shared.clone()).kept_in(&cache_dir)));
        catalog.sources.push(Arc::new(
            crate::source::freetogame::FreeToGame::new(shared.clone(), &platform)
                .kept_in(cache_dir.join("freetogame.json")),
        ));
        let extensions = crate::source::extensions::Extensions::new(shared.clone(), &platform, dirs);
        catalog.sources.push(Arc::new(extensions));
        catalog.sources.push(Arc::new(crate::source::play::GooglePlay));
        catalog.sources.push(Arc::new(crate::source::huggingface::HuggingFace::new(shared, &platform)));
        catalog.keep_theirs();
        // (Names kept from Microsoft's lists of games in the cloud, up to 0.14.)
        let _ = std::fs::remove_file(cache_dir.join("game-pass-names.json"));
        // Apps on no store, fetched from their makers' websites by following recipes:
        // the shared ones, and any in the person's own folder.
        let (own, _) = crate::recipe::read_folder(&dirs.config.join("recipes"));
        catalog.crumpet_os = crate::crumpet_os::is_for(&catalog.platform)
            .then(|| Arc::new(crate::crumpet_os::Offer::new(catalog.http.clone(), &catalog.platform)));
        catalog.sources.push(Arc::new(
            crate::source::recipes::Recipes::new(catalog.http.clone())
                .with_own(own)
                .with_crumpet_os(catalog.crumpet_os.clone())
                .kept_in(cache_dir.join("recipes-kept.json")),
        ));
        if has_token {
            catalog.check_limit = 20;
            catalog.github_signed_in = true;
        }
        catalog.use_flatpak_roots(dirs.flatpak_roots.clone());
        catalog.appstream_dirs = crate::appstream::system_dirs();
        catalog.look_for_built_in(std::path::Path::new("/usr/share/applications"));
        catalog
    }

    /// Note the apps that came with the system as part of it, by their entries in its app
    /// menu (`menu`). See `built_in`.
    pub fn look_for_built_in(&mut self, menu: &std::path::Path) {
        self.built_in = crate::built_in::found(&self.platform, menu);
    }

    /// Go without these sources altogether, as if there were no such thing: for an app that
    /// has nothing to show for what they find. One the person switched off is another matter
    /// ([`Catalog::disabled`]): it is known to be there and not to have been asked, so that an
    /// app nobody else has is not said to be nowhere.
    pub fn leave_out(&mut self, kinds: &[SourceKind]) {
        self.sources.retain(|source| !kinds.contains(&source.kind()));
    }

    /// Look for the Mac apps that say where their own newer versions are in this folder, and
    /// in no other: a made-up device's own, for a demonstration and for tests.
    pub fn look_for_mac_apps(&mut self, folder: &std::path::Path) {
        use crate::source::sparkle::Sparkle;
        self.sources.retain(|source| source.kind() != SourceKind::Sparkle);
        let sparkle = Sparkle::new(self.http.clone(), &self.platform).in_folders(vec![folder.to_path_buf()]);
        self.sources.push(Arc::new(sparkle));
    }

    /// Is this app part of the system itself, which then also brings its new versions?
    pub fn is_built_in(&self, id: &AppId) -> bool {
        self.built_in.iter().any(|app| app.is(id))
    }

    /// The name the system's app menu shows such an app under.
    pub fn built_in_name(&self, id: &AppId) -> Option<String> {
        self.built_in.iter().find(|app| app.is(id)).map(|app| app.name.clone())
    }

    /// Self-contained catalog of fictional apps: no network, used for demos and tests.
    pub fn demo(platform: Platform) -> Catalog {
        let mut catalog = Catalog::new(platform.clone(), Arc::new(crate::demo::DemoHttp), crate::demo::index());
        // A made-up maker's own torrents, so that none of the real makers' is asked.
        catalog.official = crate::demo::PUBLISHERS;
        // Fictional system repositories, so the demo never reads the real machine's.
        for backend in crate::demo::system_repos() {
            // (With nothing of this machine's own catalog of apps: all of it is made up.)
            let repos = SystemRepos::new(backend, platform.clone()).with_appstream(Vec::new());
            catalog.sources.insert(0, Arc::new(repos));
        }
        // F-Droid, for its list of what is new and nothing else (see `demo::NewOnFDroid`).
        let shared = catalog.http.clone();
        let shared_github = shared.clone();
        catalog.sources.push(Arc::new(crate::demo::NewOnFDroid(crate::source::fdroid::FDroid::new(shared.clone()))));
        // A made-up maker's website, by its recipe (see `demo`: Larkspur).
        // And Crumpet OS as if a release of it could be installed beside this system.
        catalog.crumpet_os =
            crate::crumpet_os::is_for(&platform).then(|| Arc::new(crate::demo::crumpet_os(shared.clone(), &platform)));
        let recipes = crate::source::recipes::Recipes::new(shared.clone()).without_bundled();
        catalog.sources.push(Arc::new(recipes.with_crumpet_os(catalog.crumpet_os.clone())));
        // A made-up Steam, so that a sale and a game's price are seen as they would be.
        catalog.sources.push(Arc::new(
            crate::source::steam::Steam::new(shared.clone(), &platform)
                .answering(catalog.for_anybody.clone())
                .leaving_out_protondb(catalog.no_protondb.clone()),
        ));
        // And a made-up Epic, with a game given away.
        catalog.sources.push(Arc::new(
            crate::source::epic::Epic::new(shared.clone(), &platform).owned_by(catalog.epic_owned.clone()),
        ));
        // And a made-up itch.io and FreeToGame (see `demo::games`).
        catalog.sources.push(Arc::new(
            crate::source::itch::Itch::new(shared.clone(), &platform).for_account(catalog.itch.clone()),
        ));
        catalog.sources.push(Arc::new(crate::source::freetogame::FreeToGame::new(shared, &platform)));
        let launchers = crate::source::launchers::Launchers::new(shared_github.clone(), &platform).without_bundled();
        catalog.sources.push(Arc::new(launchers));
        // And a made-up app for a home server.
        let servers = crate::source::servers::Servers::new(shared_github.clone(), &platform).without_bundled();
        let servers = Arc::new(servers);
        catalog.servers = Some(servers.clone());
        catalog.sources.push(servers);
        catalog.sources.push(Arc::new(crate::source::huggingface::HuggingFace::new(shared_github.clone(), &platform)));
        // (Google Play asks nobody anything: it has an app's address and nothing else.)
        if platform.offers_google_play() {
            catalog.sources.push(Arc::new(crate::source::play::GooglePlay));
        }
        catalog.keep_theirs();
        // Its GitHub has no topics to list at the end of the home page.
        if let Some(at) = catalog.sources.iter().position(|source| source.kind() == SourceKind::GitHub) {
            catalog.sources[at] = Arc::new(GitHub::new(shared_github).without_lists());
        }
        // The list of what everyone expects names real apps; this catalog is made up.
        catalog.essentials = false;
        catalog.made_up = true;
        catalog
    }

    /// Pages for what the person has of places that are no source any more.
    fn keep_theirs(&mut self) {
        for kind in SourceKind::ALL.into_iter().filter(|kind| kind.lists_nothing()) {
            let theirs = crate::source::theirs::Theirs::new(kind, self.theirs.clone(), &self.platform);
            self.sources.push(Arc::new(theirs));
        }
    }

    /// GitHub's remaining request allowance, once known.
    pub fn quota(&self) -> Option<crate::http::Quota> {
        self.http.quota()
    }

    pub fn http(&self) -> Arc<dyn Http> {
        self.http.clone()
    }

    pub(crate) fn source(&self, kind: SourceKind) -> Result<&Arc<dyn Source>> {
        self.sources
            .iter()
            .find(|s| s.kind() == kind)
            .filter(|s| s.available_on(&self.platform))
            .ok_or_else(|| Error::Unsupported(self.why_unavailable(kind)))
    }

    fn why_unavailable(&self, kind: SourceKind) -> String {
        match self.platform.why_no_google_play().filter(|_| kind == SourceKind::GooglePlay) {
            Some(why) => format!("{why}."),
            None => format!("{} is not available on {}", kind.label(), self.platform.os_name),
        }
    }

    /// The source whose pages these are, also where nothing of it can be installed (see
    /// [`Source::readable_on`]). Never for what leads to an install.
    fn to_read(&self, kind: SourceKind) -> Result<&Arc<dyn Source>> {
        match self.sources.iter().find(|s| s.kind() == kind && s.readable_on(&self.platform)) {
            Some(source) => Ok(source),
            None => self.source(kind),
        }
    }

    /// The names of the system repositories being read (`cachyos-v3`, `extra`, ...).
    /// Reads the package databases if that has not happened yet.
    pub fn system_repositories(&self) -> Vec<String> {
        self.sources.iter().filter(|s| self.uses(s.as_ref())).flat_map(|s| s.origins()).collect()
    }

    /// Sources that make sense on this machine.
    /// A source that applies to this device and has not been switched off.
    fn uses(&self, source: &dyn Source) -> bool {
        source.available_on(&self.platform)
            && !source.kind().lists_nothing()
            && !self.disabled.contains(&source.kind())
            && !self.only_add_ons.contains(&source.kind())
            && !self.nobody_rates(source.kind())
    }

    /// Does Family mode leave out all this source has here? F-Droid and the repositories
    /// like it give no ages, and on a Linux no Android stands between an app and a child:
    /// with an age chosen, none of them is known to be for it. FreeToGame gives none either,
    /// on any system.
    fn nobody_rates(&self, kind: SourceKind) -> bool {
        let unrated = match kind {
            SourceKind::FreeToGame => true,
            SourceKind::FDroid | SourceKind::Repo => self.platform.runs_android(),
            _ => false,
        };
        unrated && self.parental.family_mode && self.parental.up_to_age.is_some()
    }

    /// Is this source asked in a search? Those of this device; and, when everything is
    /// to be shown, the stores of other systems that can be asked from anywhere (they
    /// answer over the network, not through a program only their own system has).
    fn searched(&self, source: &dyn Source) -> bool {
        use SourceKind::*;
        let anywhere =
            matches!(source.kind(), Flathub | Snap | Aur | FDroid | Repo | MacAppStore | MicrosoftStore | Homebrew);
        self.uses(source) || (self.show_everything && anywhere && !self.disabled.contains(&source.kind()))
    }

    /// The sources the person has switched on, for this device.
    pub(crate) fn sources_in_use(&self) -> Vec<&Arc<dyn Source>> {
        self.sources.iter().filter(|source| self.uses(source.as_ref())).collect()
    }

    /// Every source that applies to this device, switched off or not.
    pub fn available_sources(&self) -> Vec<SourceKind> {
        let here = self.sources.iter().filter(|s| s.available_on(&self.platform)).map(|s| s.kind());
        here.filter(|kind| !kind.lists_nothing()).collect()
    }

    /// The same piece of software at the other sources in use. A search puts an app's
    /// sources together by itself; this is for a page opened another way (from the
    /// home page, the library, a link), which would otherwise know of one source only:
    /// Firefox opened from a row of Flathub's said "From Flathub" on a system whose
    /// own packages have it too.
    ///
    /// A game is asked for at Steam and GOG by its name. Any other app is
    /// asked for at each catalog this device uses (its system's packages, Flathub,
    /// the Snap Store, the AUR and the like), and a listing is taken only where there
    /// is more than a name to say it is the same app (`merge::surely_same`). Code
    /// hosts are not asked: anyone may call a project anything, and a search finds
    /// those. Each source is asked once for an app in a run, whatever it answers;
    /// nothing for a website, a torrent, a list of the person's own or a game of FreeToGame's.
    pub fn elsewhere(&self, app: &AppSummary) -> Vec<AppSummary> {
        use SourceKind::{AddOns, Extensions, FlatpakStore, FreeToGame, Gog, HuggingFace, Own, Steam, Torrent, Web};
        static ASKED: std::sync::Mutex<Option<std::collections::HashSet<String>>> = std::sync::Mutex::new(None);
        // (An add-on or an AI model is on one site, and an app of its name is something else.)
        let apart = [Web, Torrent, Own, FlatpakStore, AddOns, Extensions, FreeToGame, HuggingFace];
        if apart.contains(&app.id.source) || app.name.trim().chars().count() < 2 {
            return Vec::new();
        }
        if !ASKED.lock().unwrap().get_or_insert_with(Default::default).insert(app.id.to_string().to_lowercase()) {
            return Vec::new();
        }
        let game = app.id.source.has_only_games();
        let asked: Vec<&Arc<dyn Source>> = self
            .sources
            .iter()
            .filter(|source| source.kind() != app.id.source && self.uses(source.as_ref()))
            .filter(|source| match game {
                true => [Steam, Gog].contains(&source.kind()),
                false => {
                    !source.kind().has_only_games() && !apart.contains(&source.kind()) && !source.kind().is_forge()
                }
            })
            .collect();
        // A project is asked for by its name as words (Flathub finds nothing for
        // "HeroicGamesLauncher", and Heroic for "Heroic Games Launcher"), then as
        // it is written, then by its first word (the AUR finds its packages of
        // Heroic for "heroic" only): each only where the one before found nothing
        // that fits.
        let mut asked_for = vec![app.name.clone()];
        if app.id.source.is_forge() {
            let spoken = crate::merge::spoken_name(&app.name);
            let first = spoken.split_whitespace().next().unwrap_or_default().to_string();
            asked_for = vec![spoken.clone(), app.name.clone()];
            if first.chars().count() >= 4 && first != spoken {
                asked_for.push(first);
            }
            asked_for.dedup();
        }
        // The same as the app.
        let like = |hit: &AppSummary| match game {
            true => crate::merge::same_app(app, hit),
            false => crate::merge::surely_same(app, hit),
        };
        // Did Family mode leave one out?
        let some_hidden = std::sync::atomic::AtomicBool::new(false);
        // All the sources at once: the page waits for the slowest, not for each in turn.
        // Each asks by the next name only where the one before found nothing like the app;
        // what it says is the listings like it, and the names it has not asked by.
        let ask = |source: &Arc<dyn Source>, names: &mut std::slice::Iter<String>| -> Vec<AppSummary> {
            for name in names.by_ref() {
                let Ok(mut hits) = source.search(name, 8) else {
                    *names = Default::default();
                    break;
                };
                // (For a project, what the entries named like it say of whose it is.)
                if app.id.source.is_forge() {
                    hits.push(app.clone());
                    self.ask_whose(&mut hits);
                    hits.pop();
                }
                hits.retain(|hit| like(hit));
                self.look_up_ages(&mut hits);
                let (hidden, fitting): (Vec<_>, Vec<_>) = hits.into_iter().partition(|hit| self.left_out(hit));
                if !hidden.is_empty() {
                    some_hidden.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                if !fitting.is_empty() {
                    return fitting;
                }
            }
            Vec::new()
        };
        let answers = std::thread::scope(|scope| {
            let (ask, asked_for) = (&ask, &asked_for);
            let asking: Vec<_> = asked
                .into_iter()
                .map(|source| {
                    scope.spawn(move || {
                        let mut names = asked_for.iter();
                        (source, ask(source, &mut names), names)
                    })
                })
                .collect();
            // (One that failed has nothing to say, as in a search.)
            asking.into_iter().filter_map(|answer| answer.join().ok()).collect::<Vec<_>>()
        });
        // And the same as every other listing taken so far, in the sources' own order: a
        // chain of near-misses must not pull unrelated things together.
        let mut found: Vec<AppSummary> = Vec::new();
        for (source, mut hits, mut names) in answers {
            let fits = |hit: &AppSummary| {
                game || found
                    .iter()
                    .all(|taken| crate::merge::same_app(taken, hit) || crate::merge::same_project(app, hit))
            };
            // (Where none of those is, the names left are asked by after all.)
            while !hits.is_empty() {
                if let Some(hit) = hits.into_iter().find(fits) {
                    found.push(hit);
                    break;
                }
                hits = ask(source, &mut names);
            }
        }
        // The listings its makers name, where the listing names the project as its own
        // too: anybody can write another app's id in a file.
        for id in self.makers(&app.id).iter().flat_map(|makers| makers.listings()) {
            if found.iter().any(|known| known.id.source == id.source) {
                continue;
            }
            let Some(source) = self.sources.iter().find(|s| s.kind() == id.source && self.uses(s.as_ref())) else {
                continue;
            };
            found.extend(source.summary(&id.key).ok().filter(|hit| crate::merge::names_project(hit, app)));
        }
        // The other packages of it in the AUR ("wowup-bin" beside "wowup"): a source is
        // asked for one listing of an app above, and this one may have several.
        let packaged = std::iter::once(app).chain(&found).find(|known| known.id.source == SourceKind::Aur).cloned();
        if let Some(packaged) = packaged {
            let source = self.sources.iter().find(|s| s.kind() == SourceKind::Aur && self.uses(s.as_ref()));
            let mut more = source.map(|source| source.packagings(&packaged.id.key)).unwrap_or_default();
            more.retain(|other| !found.iter().any(|known| known.id == other.id));
            let all = more.len();
            more.retain(|other| !self.left_out(other));
            some_hidden.fetch_or(more.len() < all, std::sync::atomic::Ordering::Relaxed);
            let mut more = crate::merge::packages_with(&packaged, more);
            // (On a project's page all of them, or where nothing says it is the app of them
            // all, those that name it: see `merge::that_name`.)
            if app.id.source.is_forge() {
                let all: Vec<&AppSummary> = std::iter::once(&packaged).chain(&more).collect();
                let naming: Vec<AppId> =
                    crate::merge::that_name(app, &all).into_iter().map(|one| one.id.clone()).collect();
                more.retain(|other| naming.contains(&other.id));
            }
            found.extend(more);
        }
        // Known to every page from now on, not only to the one that asked; and none
        // of them is asked about in its turn.
        crate::merge::remember(std::iter::once(app).chain(&found));
        let mut asked = ASKED.lock().unwrap();
        for other in &found {
            asked.get_or_insert_with(Default::default).insert(other.id.to_string().to_lowercase());
        }
        // Asked again next time, when Family mode may be off.
        if some_hidden.into_inner() {
            asked.get_or_insert_with(Default::default).remove(&app.id.to_string().to_lowercase());
        }
        found
    }

    /// Every source the same piece of software is known at, the one asked about
    /// among them; empty where it is known at one only. What searches, pages and
    /// lists have found so far (see `merge::remember`; the store's own lists of
    /// well-known apps count there, through `merge::known_same`), kept to the
    /// sources this device uses now: one switched off since is not offered.
    pub fn sources_of(&self, id: &AppId) -> Vec<crate::merge::Member> {
        let text = id.to_string();
        let members = crate::merge::sources_of(&text);
        // Known at one source only, as most apps are: no need to ask which sources this
        // device uses, which looks through the package manager's lists on disk.
        if members.len() < 2 {
            return Vec::new();
        }
        let active = self.active_sources();
        let found: Vec<crate::merge::Member> = members
            .into_iter()
            .filter(|member| {
                member.id.eq_ignore_ascii_case(&text)
                    || AppId::parse(&member.id).is_some_and(|member| active.contains(&member.source))
            })
            .collect();
        if found.len() > 1 {
            found
        } else {
            Vec::new()
        }
    }

    /// The games other programs on this device installed (see [`crate::elsewhere`]), for
    /// `games::joined`: none where the person switched [`SourceKind::Elsewhere`] off, or on a
    /// device made up for a test, and made-up ones in the demo (whose pictures are shown to
    /// others). It is no store that a search asks, so it is not among
    /// [`Catalog::available_sources`] (see [`Catalog::sources_to_switch`]). Reads the disk each
    /// time.
    pub fn games_elsewhere(&self, places: &crate::elsewhere::Places) -> crate::elsewhere::Found {
        let found = crate::elsewhere::Found::default;
        match self.disabled.contains(&SourceKind::Elsewhere) {
            true => found(),
            false if self.made_up => {
                crate::elsewhere::Found { copies: crate::demo::games::games_elsewhere(), ..found() }
            }
            false if self.platform.os != places.os => found(),
            false => crate::elsewhere::look(places),
        }
    }

    /// Does its own page say that this is for adults, or say nothing of it? `None` where that
    /// did not answer now. For what an account owns, of which no list says it. Asks the source.
    pub fn page_is_for_adults(&self, id: &AppId) -> Option<bool> {
        match self.source(id.source).ok()?.summary(&id.key) {
            Ok(app) => Some(app.adult || app.restricted),
            Err(Error::NotFound(_)) => Some(true),
            Err(_) => None,
        }
    }

    /// Is all in it invented ([`Catalog::demo`])? Nothing of the person's own is shown then.
    pub fn is_made_up(&self) -> bool {
        self.made_up
    }

    /// Every source a client offers a switch for on this device: those a search asks
    /// ([`Catalog::available_sources`]), the person's own console games, and on a computer the
    /// games other launchers have, which are one source.
    pub fn sources_to_switch(&self) -> Vec<SourceKind> {
        let mut all = self.available_sources();
        let elsewhere = crate::elsewhere::offered_on(self.platform.os).then_some(SourceKind::Elsewhere);
        for kind in [SourceKind::Retro].into_iter().chain(elsewhere) {
            if !all.contains(&kind) {
                all.push(kind);
            }
        }
        all
    }

    /// What this device has to play the person's own console games with
    /// ([`retro::starts::Here::look`](crate::retro::starts::Here::look)); in the demo, what
    /// the made-up device has. Reads the disk: not on the thread that draws.
    pub fn players(&self, dirs: &crate::dirs::Dirs) -> crate::retro::starts::Here {
        match self.made_up {
            true => crate::retro::starts::Here::demo(),
            false => crate::retro::starts::Here::look(dirs),
        }
    }

    /// What is known of one of the person's own console games: its kind, maker, year and
    /// players. The first of a system takes some milliseconds: not on the thread that draws.
    pub fn facts_of(&self, game: &crate::retro::Found) -> Option<crate::retro::facts::Facts> {
        match self.made_up {
            true => crate::demo::games::facts_of(game),
            false => crate::retro::facts::of_game(game),
        }
    }

    pub fn active_sources(&self) -> Vec<SourceKind> {
        self.sources.iter().filter(|s| self.uses(s.as_ref())).map(|s| s.kind()).collect()
    }

    /// Those that the lists of well-known apps may pick from (see `essentials`).
    pub(crate) fn to_pick_from(&self) -> Vec<SourceKind> {
        crate::essentials::to_pick_from(&self.active_sources(), &self.platform)
    }

    /// The Discover page. Costs no network requests.
    pub fn featured(&self) -> Vec<Section> {
        self.for_this_familys_home(self.picks(true))
    }

    /// Those rows without what Family mode leaves out, as far as is known (see
    /// [`Catalog::look_up_featured_ages`]).
    fn for_this_familys_home(&self, mut rows: Vec<Section>) -> Vec<Section> {
        for row in &mut rows {
            self.note_ages(&mut row.apps);
            row.apps.retain(|app| !self.left_out(app));
        }
        rows.retain(|row| !row.apps.is_empty());
        rows
    }

    /// The same without waiting for the package manager's lists to be read, which can take
    /// seconds: for showing the first page at once. Until they are read (see `warm_up`)
    /// nothing is said to be there as a system's package; `featured` says it in full.
    pub fn featured_at_once(&self) -> Vec<Section> {
        self.for_this_familys_home(self.picks(false))
    }

    /// The rows as they are kept, for everyone alike.
    fn picks(&self, wait: bool) -> Vec<Section> {
        let active = self.to_pick_from();
        let charts = self.charts();
        let kept = |cache: &Option<FeaturedRows>| {
            let kept = cache.as_ref()?;
            let same = kept.sources == active && kept.essentials == self.essentials;
            (same && Arc::ptr_eq(&kept.charts, &charts)).then(|| kept.rows.clone())
        };
        if !wait {
            // (Someone else working them out holds the kept ones: not waited for either.)
            let Ok(mut cache) = self.featured_cache.try_lock() else {
                return self.featured_from(&active, &charts, false);
            };
            if let Some(rows) = kept(&cache) {
                return rows;
            }
            // Nothing left to wait for means that these are all there will be, and are kept
            // too: a source switched on or off would otherwise have every later look at the
            // page work them out again.
            let all = active.iter().all(|kind| self.source(*kind).is_ok_and(|source| source.ready()));
            let rows = self.featured_from(&active, &charts, false);
            if all {
                *cache =
                    Some(FeaturedRows { sources: active, essentials: self.essentials, charts, rows: rows.clone() });
            }
            return rows;
        }
        let mut cache = self.featured_cache.lock().unwrap();
        if let Some(rows) = kept(&cache) {
            return rows;
        }
        let rows = self.featured_from(&active, &charts, true);
        *cache = Some(FeaturedRows { sources: active, essentials: self.essentials, charts, rows: rows.clone() });
        rows
    }

    fn featured_from(&self, active: &[SourceKind], charts: &Charts, wait: bool) -> Vec<Section> {
        let mut sections = self.index.sections(&self.platform);
        for s in &mut sections {
            s.apps.retain(|a| active.contains(&a.id.source));
        }
        sections.retain(|s| !s.apps.is_empty());
        // What was made for a TV is a fact; which of it comes first is by its numbers.
        let own_row = crate::index::own_row(self.platform.handheld);
        if let Some(own) = sections.first_mut().filter(|row| row.title == own_row) {
            own.apps.sort_by_cached_key(|app| {
                let score = charts.of_listed(app).score;
                (std::cmp::Reverse((score * 1_000_000.0) as u32), app.name.to_lowercase())
            });
        }
        // What is most used comes first, in the version this device can use.
        if self.essentials {
            // (What the system's own package manager has is asked of its lists, which
            // are read once: a distribution's package of Firefox before a Windows one.)
            let has = |id: &AppId| {
                (wait || self.source(id.source).is_ok_and(|source| source.ready())) && self.source_summary(id).is_ok()
            };
            let rows = crate::essentials::rows_with(active, &self.platform, &has, charts);
            let picked: Vec<Section> = rows.into_iter().map(|(title, apps)| Section { title, apps }).collect();
            // On a TV, what was made for TVs stays on top.
            let at = usize::from(sections.first().is_some_and(|s| s.title == own_row));
            sections.splice(at..at, picked);
        }
        // Whole systems to put on a computer, which their makers give away: a row
        // of its own on a computer, from the recipes that came with the store. (Real
        // systems: not in a made-up catalog, which keeps to its own, as for the list
        // of what everyone expects.)
        let desktop = self.platform.form_factor == crate::platform::FormFactor::Desktop;
        if active.contains(&SourceKind::Recipe) && desktop && self.essentials {
            let systems: Vec<AppSummary> = crate::recipe::bundled()
                .iter()
                .filter(|recipe| recipe.category.as_deref() == Some(OPERATING_SYSTEMS))
                .map(crate::source::recipes::summary_of)
                .collect();
            if !systems.is_empty() {
                sections.push(Section { title: OPERATING_SYSTEMS.to_string(), apps: systems });
            }
        }
        // Websites are among the apps of their kind above; one row is only websites.
        if active.contains(&SourceKind::Web) {
            sections.push(Section { title: "Web apps".to_string(), apps: crate::source::web::featured(charts) });
        }
        // One row per name: the starter list's apps join the row of the same name.
        let mut merged: Vec<Section> = Vec::new();
        for section in sections {
            match merged.iter_mut().find(|m| m.title == section.title) {
                Some(row) => {
                    for app in section.apps {
                        if !row.apps.iter().any(|a| a.id == app.id || a.name.eq_ignore_ascii_case(&app.name)) {
                            row.apps.push(app);
                        }
                    }
                }
                None => merged.push(section),
            }
        }
        // What was made for TVs is in its own row and nowhere else: Kodi is not there
        // and again among the most used under it.
        if merged.first().is_some_and(|row| row.title == own_row) {
            let (tv, rest) = merged.split_at_mut(1);
            for row in rest.iter_mut() {
                row.apps
                    .retain(|app| !tv[0].apps.iter().any(|a| a.id == app.id || a.name.eq_ignore_ascii_case(&app.name)));
            }
            merged.retain(|row| !row.apps.is_empty());
        }
        merged
    }

    /// Lists the sources themselves keep, such as what is popular on Flathub. Unlike
    /// [`Catalog::featured`] this uses the network, so call it off the UI thread.
    /// Search for torrents with the plugins in `folder`, which the person added.
    /// `helpers` is a folder of the store's own to keep what runs them in.
    pub fn use_torrent_plugins(&mut self, folder: std::path::PathBuf, helpers: std::path::PathBuf) {
        self.torrent_plugins = Some((folder, helpers));
    }

    /// The search plugins to ask, by name: none where torrents are switched off.
    pub fn torrent_plugins(&self) -> Vec<String> {
        let on = self.sources.iter().any(|s| s.kind() == SourceKind::Torrent && self.searched(s.as_ref()));
        match (&self.torrent_plugins, on) {
            (Some((folder, _)), true) => crate::torrent_search::plugins(folder),
            _ => Vec::new(),
        }
    }

    /// The official torrents of the makers a search names (see `official`), for
    /// this device's processor, as apps to list. Each maker's pages are read, and a
    /// few dozen small `.torrent` files at most; `folder` is where they are read.
    pub fn search_official(&self, query: &str, folder: &std::path::Path) -> Vec<AppSummary> {
        let found = crate::official::found(self.http.as_ref(), query, self.official, self.platform.arch, folder, 30);
        crate::source::torrent::official_as_apps(found)
    }

    /// A package the system's package manager has installed, by its id
    /// (`apt:google-chrome-stable`): the version it has, and the app-menu entry that
    /// starts it. A package file the store installed is the package manager's from
    /// then on, and found again this way (see `InstalledApp::package`). Asked of the
    /// system's source even where the person switched it off for finding apps: the
    /// package is on the device all the same.
    pub fn package_on_device(&self, id: &AppId) -> Option<(String, Option<std::path::PathBuf>)> {
        self.sources.iter().filter(|source| source.kind() == id.source).find_map(|source| source.on_device(&id.key))
    }

    /// What one search plugin finds. It may take a while: each is asked apart from
    /// the search of everything else, and shown when it answers.
    pub fn search_torrents_with(&self, plugin: &str, query: &str) -> Vec<AppSummary> {
        let Some((folder, helpers)) = &self.torrent_plugins else { return Vec::new() };
        crate::source::torrent::search_with(folder, helpers, plugin, query, 20)
    }

    /// Add the sources the person set up themselves (see `source::own`).
    pub fn use_own_sources(&mut self, added: Vec<crate::source::own::Added>) {
        self.sources.retain(|source| source.kind() != SourceKind::Own);
        self.own = (!added.is_empty()).then(|| {
            let sources = crate::source::own::OwnSources::new(self.http.clone(), added);
            Arc::new(sources.kept_in(self.stores_at.clone()).owned_by(self.stores_owned.clone()))
        });
        self.sources.extend(self.own.clone().map(|own| own as Arc<dyn Source>));
    }

    /// Forget what was kept of a signed store the person takes out, once it is out of the
    /// client's own settings. False where another Crumpet app on this device has the store
    /// too, by its settings: what is kept is for both, the sign-in as well
    /// (`store_account::forget`), so it stays.
    pub fn forget_store(&self, store: &crate::source::own::Added) -> Result<bool> {
        let Some(places) = self.stores_at.as_ref().filter(|_| !store.key.is_empty()) else { return Ok(true) };
        if places.still_wanted(&store.url, &store.key) {
            return Ok(false);
        }
        places.forget(&store.url, &store.key).map(|()| true)
    }

    /// Use the Flatpak stores the person added (see `source::flatpaks`): `program` is
    /// Flatpak, and `roots` its installations. Nothing is fetched by this.
    pub fn use_flatpak_stores(
        &mut self,
        added: Vec<crate::source::flatpaks::Added>,
        program: std::path::PathBuf,
        roots: Vec<std::path::PathBuf>,
    ) {
        self.sources.retain(|source| source.kind() != SourceKind::FlatpakStore);
        *self.flatpak_stores.write().unwrap_or_else(|held| held.into_inner()) = added.clone();
        if !added.is_empty() {
            let (arch, language) = (self.platform.arch, self.language.clone());
            self.sources
                .push(Arc::new(crate::source::flatpaks::FlatpakStores::new(added, program, roots, arch, language)));
        }
    }

    /// Say which language the person reads (one of the client's, by its code:
    /// "de", "pt-BR"), for the sources whose texts come in several.
    pub fn set_language(&self, language: &str) {
        if let Ok(mut held) = self.language.write() {
            *held = language.to_string();
        }
    }

    /// Use the F-Droid-format repositories the person chose (see `crate::fdroid`):
    /// the built-in ones as switched, and the ones they added. Each is searched
    /// and shown under its own name. Nothing is fetched by this.
    pub fn use_repositories(&mut self, settings: &crate::fdroid::Settings) {
        self.sources.retain(|source| source.kind() != SourceKind::Repo);
        let Some(cache) = &self.repos_cache else { return };
        let set = Arc::new(crate::fdroid::Set::new(settings, cache, self.http.clone(), self.language.clone()));
        self.repositories = Some(set.clone());
        self.sources.push(Arc::new(crate::source::repos::Repositories::new(
            set,
            self.language.clone(),
            &self.platform,
        )));
    }

    /// Fetch and check the repository a pasted or opened link names, and say what
    /// adding it would add, for the client to ask the person. Nothing is added by
    /// this (see `crate::fdroid` for the steps). A refusal is told: `error.told(..)`
    /// has its short line, the fingerprints under it, and what would put it right.
    pub fn look_at_repository(&self, link: &str) -> Result<crate::fdroid::Offer> {
        self.look_at_repository_over(link, self.http.clone())
    }

    fn look_at_repository_over(&self, link: &str, http: Arc<dyn Http>) -> Result<crate::fdroid::Offer> {
        let unchecked = match crate::fdroid::link::parse(link) {
            Some(link) => crate::plugins::not_reported(self.http.as_ref(), &link.address)?,
            None => false,
        };
        let cache = self.repos_cache.as_ref().ok_or_else(|| {
            Error::from(
                crate::told::Told::new("Add repositories in Crumpet Market on your own device.")
                    .detail("This is a demonstration, or a preview of another device, which keeps no repositories."),
            )
        })?;
        let (there, language) = (self.repositories.as_deref(), self.language.clone());
        let offer = crate::fdroid::look_at(link, there, cache, http, language)?;
        Ok(crate::fdroid::Offer { unchecked, ..offer })
    }

    /// Work out what a pasted address leads to that can be added as a store, whichever
    /// of the kinds Crumpet knows it is, and say what adding it would add (see
    /// `crate::stores`). `have` is what the person added before. Nothing is added.
    pub fn look_at_store(&self, text: &str, have: &crate::stores::Have) -> Result<crate::stores::Offer> {
        self.look_at_store_as(text, have, None)
    }

    fn look_at_store_as(
        &self,
        text: &str,
        have: &crate::stores::Have,
        plugin: Option<crate::plugins::Kind>,
    ) -> Result<crate::stores::Offer> {
        if crate::fdroid::link::parse(text).is_some() {
            // (Nor where they are switched off, and only those that are here are looked after.)
            let offered = self.platform.runs_android() && self.new_android_apps;
            if self.platform.os != crate::platform::Os::Android && !offered {
                return Err(crate::stores::for_android().into());
            }
            let http: Arc<dyn Http> = match plugin {
                Some(_) => Arc::new(crate::recipe::Websites(self.http.clone())),
                None => self.http.clone(),
            };
            return Ok(crate::stores::Offer::of_repository(self.look_at_repository_over(text, http)?));
        }
        crate::stores::look_at_as(text, &self.http, &self.platform, have, plugin)
    }

    /// The plugins people have shared on GitHub (see `crate::plugins`). For when the
    /// person opens the list of them: nothing asks for it by itself.
    pub fn community_plugins(&self) -> Result<crate::plugins::Community> {
        crate::plugins::community(&self.http, &self.platform)
    }

    /// The plugins on the public list of reported ones, for looking up those the person
    /// has. `None` where the list could not be had.
    pub fn reported_plugins(&self) -> Option<crate::plugins::Reported> {
        crate::plugins::reported(self.http.as_ref())
    }

    /// The plugin at an address of a GitHub repository, where there is one.
    pub fn plugin_in(&self, repository: &str) -> Result<crate::plugins::Plugin> {
        crate::plugins::in_repository(&self.http, repository, &self.platform)
    }

    /// What adding a plugin would add, how much of it is for this device, and what to
    /// know first. Nothing is added.
    pub fn look_at_plugin(
        &self,
        plugin: &crate::plugins::Plugin,
        have: &crate::stores::Have,
    ) -> Result<crate::plugins::Look> {
        use crate::source::own::OwnSources;
        let mut offer = self.look_at_store_as(&plugin.address, have, Some(plugin.kind))?;
        let is_recipes = offer.kind == crate::stores::RECIPES;
        if is_recipes != (plugin.kind == crate::plugins::Kind::Recipes) {
            return Err(crate::plugins::not_as_it_says(plugin));
        }
        let (mut here, mut searches, mut recipes) = (None, false, None);
        if let crate::stores::Accepted::List(added) = &mut offer.accepted {
            // Under the name on its card, so that what was added is found again by it.
            added.name = crate::stores::name_from(&plugin.name, &plugin.by, have);
            added.plugin = Some(plugin.kind);
            offer.name.clone_from(&added.name);
            let store = OwnSources::new(self.http.clone(), vec![added.clone()]);
            let suits = |releases: &Vec<Release>| self.pick_release(releases).0.is_some_and(|r| !r.options.is_empty());
            // Not known, where a recipe has a file whose name only its website says.
            let every: Option<Vec<Vec<Release>>> = store.everything()?.into_iter().collect();
            here = every.map(|every| every.iter().filter(|releases| suits(releases)).count() as u64);
            if is_recipes {
                recipes = Some(crate::source::own::recipes_at(self.http.as_ref(), &added.url)?);
            }
            searches = store.stores().iter().any(|store| !store.live.search.is_empty());
        }
        let now = crate::library::now_unix();
        let seen = crate::plugins::Seen { here, searches, recipes };
        Ok(crate::plugins::look(plugin, offer, seen, &self.platform.title(), now))
    }

    /// The same for whoever runs the store and has just published it: past the hour that
    /// answers are kept for.
    pub fn look_at_store_now(&self, text: &str) -> Result<crate::stores::Offer> {
        if crate::fdroid::link::parse(text).is_some() {
            return self.look_at_store(text, &Default::default());
        }
        let now: Arc<dyn Http> = Arc::new(crate::http::Now(self.http.clone()));
        crate::stores::look_at(text, &now, &self.platform, &Default::default())
    }

    /// Drop what was fetched to look at a repository the person then did not add.
    pub fn forget_repository(&self, offer: &crate::fdroid::Offer) {
        if let Some(cache) = &self.repos_cache {
            crate::fdroid::forget(offer, self.repositories.as_deref(), cache, self.http.clone());
        }
    }

    /// Ask F-Droid and every repository that is switched on whether it changed,
    /// now (`force`) or only where that is due, and say what each came to, by
    /// name. On a device that does not read F-Droid's index, F-Droid is not named.
    pub fn refresh_repositories(&self, force: bool) -> Vec<(String, Result<crate::fdroid::cache::Refreshed>)> {
        let mut all: Vec<(String, Arc<crate::fdroid::cache::Repo>)> = Vec::new();
        if let Some(index) = self.fdroid_index.clone().filter(|_| !self.disabled.contains(&SourceKind::FDroid)) {
            all.push((SourceKind::FDroid.label().to_string(), index));
        }
        if let Some(set) = self.repositories.as_ref().filter(|_| !self.disabled.contains(&SourceKind::Repo)) {
            all.extend(set.on().map(|(listed, repo)| (listed.name.clone(), repo.clone())));
        }
        std::thread::scope(|scope| {
            let asked: Vec<_> =
                all.iter().map(|(name, repo)| (name.clone(), scope.spawn(move || repo.refresh(force)))).collect();
            asked
                .into_iter()
                .map(|(name, done)| {
                    let done = done
                        .join()
                        .unwrap_or_else(|_| Err(crate::told::Told::new(format!("{name} could not be read.")).into()));
                    (name, done)
                })
                .collect()
        })
    }

    /// Names of the packages the system's own package manager has installed.
    pub fn installed_packages(&self) -> Vec<String> {
        self.sources.iter().flat_map(|source| source.installed_names()).collect()
    }

    /// The apps on this system that its package manager installed, with the names the
    /// app menu shows them under and the menu entry that starts them. One that the
    /// system's repositories do not list is taken to be from the AUR where that is a
    /// source here, and left out otherwise: there would be no page to show for it.
    /// With them, what came with the system as part of it.
    pub fn installed_programs(&self) -> Vec<(AppId, String, Option<std::path::PathBuf>)> {
        let has_aur = self.sources.iter().any(|s| s.kind() == SourceKind::Aur && self.uses(s.as_ref()));
        let mut found: Vec<_> =
            self.built_in.iter().map(|app| (app.id.clone(), app.name.clone(), Some(app.entry.clone()))).collect();
        for source in self.sources.iter().filter(|s| self.uses(s.as_ref())) {
            for crate::source::OnDevice { key, name, offered, entry } in source.installed_apps() {
                let kind = match (offered, has_aur) {
                    (true, _) => source.kind(),
                    (false, true) => SourceKind::Aur,
                    (false, false) => continue,
                };
                if crate::model::valid_key(kind, &key) {
                    found.push((AppId::new(kind, key), name, entry));
                }
            }
        }
        found
    }

    /// The games the person's GOG account owns (none, signed out): for these the GOG
    /// source offers the game's installer to be fetched with their sign-in.
    pub fn set_gog_owned(&self, mut owned: Vec<u64>) {
        owned.sort_unstable();
        *self.gog_owned.write().unwrap() = owned;
    }

    /// The signed stores the person added, each with what it answers itself: whether it
    /// can be signed in to, sells apps, takes reviews (see `source::live`). May ask each
    /// for its file, so not for the thread that draws.
    pub fn added_stores(&self) -> Vec<crate::source::live::AddedStore> {
        self.own.as_ref().map(|own| own.stores()).unwrap_or_default()
    }

    /// The store an app of an added one is from, with what it answers.
    pub fn added_store_of(&self, id: &AppId) -> Option<crate::source::live::AddedStore> {
        let slug = id.key.split_once('/').filter(|_| id.source == SourceKind::Own)?.0;
        self.added_stores().into_iter().find(|store| store.slug == slug)
    }

    /// The apps the person bought at each of those stores, by its short name: these
    /// offer the app itself in place of the page to buy it at.
    pub fn set_stores_owned(&self, owned: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>) {
        *self.stores_owned.write().unwrap() = owned;
    }

    /// The games the person's Epic account owns (none, signed out): these can be
    /// downloaded with their sign-in, and have a page also where Epic no longer sells them.
    pub fn set_epic_owned(&self, owned: Vec<crate::account::EpicGame>) {
        *self.epic_owned.write().unwrap() = owned;
    }

    /// What the library has installed and marked: a game of Amazon's or one in Xbox's cloud
    /// has its page from that, which nothing else would give it (see `source::theirs`).
    /// To be told again whenever either changes. One that was among them keeps its page until
    /// the app is closed: it may be the page it was just removed on.
    pub fn set_theirs(&self, installed: &[crate::library::InstalledApp], marked: &[crate::library::Favourite]) {
        let mut theirs = self.theirs.write().unwrap();
        *theirs = crate::source::theirs::kept(&theirs, installed, marked);
    }

    /// What the person's itch.io account owns, and how to ask for a game's files, which
    /// itch.io lists for nobody else (`None` and nothing, signed out).
    pub fn set_itch(&self, owned: Vec<crate::account::ItchGame>, files: Option<Arc<dyn crate::account::ItchFiles>>) {
        *self.itch.write().unwrap() = crate::source::itch::Mine { owned, files };
    }

    /// How far a search of this source goes just now, for a client to say where it is not
    /// everything the source has: at itch.io it is what the person owns.
    pub fn searches(&self, kind: SourceKind) -> crate::source::Searches {
        self.source(kind).map(|source| source.searches()).unwrap_or(crate::source::Searches::Everything)
    }

    /// Games people make today for an old console, given away by their makers, by the
    /// console's key (see `retro::systems`): from the sources in use that list such.
    pub fn console_games(&self, system: &str, limit: usize) -> Vec<AppSummary> {
        let mut apps: Vec<AppSummary> =
            self.sources_in_use().iter().flat_map(|source| source.console_games(system, limit)).collect();
        self.look_up_ages(&mut apps);
        apps.retain(|app| {
            !app.restricted
                && !(app.adult && (self.parental.family_mode || !self.parental.adult_on_home))
                && !self.not_for_this_age(app)
        });
        apps
    }

    /// From now on, answer as anybody with such a device would be answered: what is
    /// installed here is not told, and moves nothing up. For a client that hands its
    /// answers to others. What it asks is not the person's own wish either, so the last
    /// third of what GitHub answers in an hour is left for them.
    pub fn answer_anybody(&mut self) {
        self.for_anybody.store(true, std::sync::atomic::Ordering::Relaxed);
        self.http.leave_a_third();
    }

    /// Whether ProtonDB is asked how a Windows game runs on Linux, for its page. It is,
    /// unless the person switched it off.
    pub fn ask_protondb(&self, ask: bool) {
        self.no_protondb.store(!ask, std::sync::atomic::Ordering::Relaxed);
    }

    /// What the person chose about adult things and ages.
    pub fn set_parental(&mut self, policy: crate::parental::Policy) {
        self.parental = policy;
        let by_age = policy.family_mode && policy.up_to_age.is_some();
        self.ages_matter.store(by_age, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn collections(&self, limit: usize) -> Vec<Section> {
        std::thread::scope(|scope| {
            scope.spawn(|| self.look_up_featured_ages());
            self.lists_of(|source| source.collections(limit))
        })
    }

    /// The games the stores in use give away right now, one store's and another's in turn,
    /// kept to the same rules as the home page's lists. Not what a store's own list says is
    /// on the device already: what else the person has, the app knows (its library).
    pub fn giveaways(&self, limit: usize) -> Vec<crate::giveaways::Giveaway> {
        let until = std::sync::Mutex::new(std::collections::HashMap::new());
        let lists = self.lists_of(|source| {
            // (More than are asked for: some of them may be left out below.)
            let given = source.giveaways(limit.max(50));
            until.lock().unwrap().extend(given.iter().map(|one| (one.app.id.clone(), one.until)));
            vec![(String::new(), given.into_iter().map(|one| one.app).collect())]
        });
        let until = until.into_inner().unwrap();
        let now = crate::library::now_unix();
        crate::source::in_turn(lists.into_iter().map(|list| list.apps.into_iter()).collect())
            .filter(|app| app.installed_version.is_none())
            .map(|app| crate::giveaways::Giveaway { until: until.get(&app.id).copied().flatten(), app })
            .filter(|one| one.lasts(now))
            .take(limit)
            .collect()
    }

    /// The sources' lists that are fetched only once the person has reached the end of
    /// the home page (see `Source::later_collections`), kept to the same rules.
    pub fn later_collections(&self, limit: usize) -> Vec<Section> {
        self.lists_of(|source| source.later_collections(limit))
    }

    /// One source's next helping of rows for the end of the home page (see
    /// `Source::more`), kept to the same rules as its other lists. `Ok(None)`: that
    /// source has no more, or is not in use.
    pub fn more_collections(&self, kind: SourceKind, step: usize, limit: usize) -> Result<Option<Vec<Section>>> {
        let Some(source) = self.sources.iter().find(|source| source.kind() == kind && self.uses(source.as_ref()))
        else {
            return Ok(None);
        };
        if step <= 1 {
            self.ended.lock().unwrap().remove(&kind);
        }
        let answer = self.more_of(source.as_ref(), kind, step, limit);
        if matches!(answer, Ok(None)) {
            self.ended.lock().unwrap().insert(kind);
        }
        answer
    }

    fn more_of(
        &self,
        source: &dyn Source,
        kind: SourceKind,
        step: usize,
        limit: usize,
    ) -> Result<Option<Vec<Section>>> {
        let shelves = source.shelves();
        if shelves.is_empty() {
            let Some(lists) = source.more(step, limit)? else { return Ok(None) };
            return Ok(Some(self.fit_for_home(lists)));
        }
        // Its lists in turn: from the start at its first helping.
        let mut all = self.turns.lock().unwrap();
        if step <= 1 || !all.contains_key(&kind) {
            self.helpings.store(0, std::sync::atomic::Ordering::Relaxed);
            // On a TV, what is watched and played first: the rest has little for it.
            let tv = self.platform.form_factor == crate::platform::FormFactor::Tv;
            let first = if tv { ["games", "video", "music"].map(String::from).to_vec() } else { Vec::new() };
            let interests: Vec<String> =
                first.into_iter().chain(self.interests.read().unwrap().iter().cloned()).collect();
            all.insert(kind, crate::shelves::Turns::new(&shelves, &interests));
        }
        let Some((at, page)) = all.get(&kind).and_then(crate::shelves::Turns::next) else { return Ok(None) };
        drop(all);
        let shelf = shelves[at];
        // GitHub without a sign-in has sixty requests an hour for everything: its
        // lists wait until the others have given a few helpings, and stop while
        // fewer than a third of the hour's are left, kept for pages the person opens.
        let github = kind == SourceKind::GitHub;
        if !github {
            self.helpings.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        } else if !self.github_signed_in {
            let low = self.http.quota().is_some_and(|quota| quota.remaining < quota.limit / 3);
            let ended = self.ended.lock().unwrap();
            let others_done =
                self.active_sources().iter().filter(|other| **other != kind).all(|other| ended.contains(other));
            drop(ended);
            // (An empty helping, not a failure: it is asked again at the next end,
            // without the wait a failed source is given.)
            if (self.helpings.load(std::sync::atomic::Ordering::Relaxed) < 8 && !others_done) || low {
                return Ok(Some(Vec::new()));
            }
        }
        let got = source.shelf(shelf.key, page)?;
        // A source whose lists say nothing of files (GitHub's) has each checked for
        // one for this device before it is shown: a few per helping, one request each.
        let got = match (got, source.search_hits_are_final()) {
            (Some((apps, last)), None) => {
                let most = if github && !self.github_signed_in { 3 } else { 8 };
                let checked: Vec<AppSummary> = std::thread::scope(|scope| {
                    let asked: Vec<_> = apps
                        .into_iter()
                        .take(most)
                        .map(|app| scope.spawn(move || self.check_one(source, app)))
                        .collect();
                    asked.into_iter().filter_map(|h| h.join().ok().and_then(|r| r.ok().flatten())).collect()
                });
                Some((checked, last))
            }
            (got, _) => got,
        };
        let mut all = self.turns.lock().unwrap();
        if let Some(turns) = all.get_mut(&kind) {
            turns.took(at, got.as_ref().is_none_or(|(_, last)| *last));
        }
        // (A page of nothing that runs here is an empty helping: the next is asked for.)
        let rows = got.map(|(apps, _)| vec![(crate::shelves::titled(&shelf, page), apps)]).unwrap_or_default();
        Ok(Some(self.fit_for_home(rows)))
    }

    /// Which websites Crumpet Browser shows in their own TV interface, read from its
    /// profiles at most once a day and kept in `dir` (see `browser_profiles`).
    pub fn load_browser_profiles(&self, dir: &std::path::Path) -> usize {
        crate::browser_profiles::load(self.http.as_ref(), dir, crate::browser_profiles::PROFILES)
    }

    /// The stores that said to stop asking for a while, and until when (see
    /// `Http::spent`): what they would have shown is short until then.
    pub fn spent(&self) -> Vec<crate::http::Spent> {
        self.http.spent()
    }

    /// The kinds of app the person has (the store's category keys and kinds of
    /// game): their lists come first at the end of the home page, from its next start.
    pub fn set_interests(&self, kinds: Vec<String>) {
        *self.interests.write().unwrap() = kinds;
    }

    /// Every source asked at the same time, the rows in the sources' own order: the
    /// page waits for the slowest one, not for all of them one after another.
    fn lists_of(&self, lists: impl Fn(&dyn Source) -> Vec<(String, Vec<AppSummary>)> + Sync) -> Vec<Section> {
        let lists = &lists;
        let given: Vec<Vec<(String, Vec<AppSummary>)>> = std::thread::scope(|scope| {
            let asked: Vec<_> =
                self.sources_in_use().into_iter().map(|source| scope.spawn(move || lists(source.as_ref()))).collect();
            // (One that failed has no rows: the others' are shown.)
            asked.into_iter().map(|answer| answer.join().unwrap_or_default()).collect()
        });
        given.into_iter().flat_map(|lists| self.fit_for_home(lists)).collect()
    }

    /// A source's lists as the home page may show them.
    fn fit_for_home(&self, lists: Vec<(String, Vec<AppSummary>)>) -> Vec<Section> {
        let mut sections = Vec::new();
        {
            for (title, mut apps) in lists {
                self.look_up_ages(&mut apps);
                // The home page carries adult things only where the person asked for that.
                if self.parental.family_mode || !self.parental.adult_on_home {
                    apps.retain(|app| !app.adult);
                }
                // Gambling and piracy are never recommended, whatever the settings; and
                // in Family mode, nothing rated older than its age.
                apps.retain(|app| !app.restricted && !self.not_for_this_age(app));
                for app in &mut apps {
                    app.rating = app.rating.or_else(|| self.rating_for(&app.id));
                }
                sections.push(Section { title, apps });
            }
        }
        sections
    }

    /// The kinds of app this device can be shown, by name: a store's list of
    /// categories, not the home page's rows. Costs no network requests. A category is
    /// listed when there is something to put in it: names the store knows itself, or a
    /// source in use that files apps under it.
    pub fn categories(&self) -> Vec<String> {
        let (active, charts) = (self.active_sources(), self.charts());
        crate::categories::ALL
            .iter()
            .filter(|category| category.suits(&self.platform))
            .filter(|category| {
                self.sources.iter().any(|source| self.uses(source.as_ref()) && source.lists_kind(category.key))
                    || (self.essentials && !category.known(&active, &self.platform, &charts).is_empty())
                    // Or a recipe that came with the store is filed under it.
                    || (active.contains(&SourceKind::Recipe)
                        && crate::recipe::bundled().iter().any(|recipe| {
                            let filed = recipe.category.as_deref().and_then(crate::categories::find);
                            filed.is_some_and(|filed| filed.key == category.key)
                        }))
            })
            .map(|category| category.title.to_string())
            .collect()
    }

    /// What Crumpet Market itself knows of a category, the most used first, without asking
    /// anyone: enough to show what is in it before it is opened.
    pub fn known_in(&self, title: &str, limit: usize) -> Vec<AppSummary> {
        let Some(category) = crate::categories::find(title).filter(|_| self.essentials) else { return Vec::new() };
        let mut apps = category.known(&self.to_pick_from(), &self.platform, &self.charts());
        self.for_this_family_only(&mut apps);
        apps.retain(|app| !app.restricted && !app.adult);
        apps.truncate(limit);
        apps
    }

    /// The sources in use that have a list of this category, by which it is filled.
    pub fn sources_filing(&self, title: &str) -> Vec<SourceKind> {
        let Some(category) = crate::categories::find(title) else { return Vec::new() };
        let sources =
            self.sources.iter().filter(|source| self.uses(source.as_ref()) && source.lists_kind(category.key));
        let mut kinds: Vec<SourceKind> = Vec::new();
        for kind in sources.map(|source| source.kind()) {
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        kinds
    }

    /// The title of a category's first list: the apps of the kind that go by a name of
    /// their own at several stores, by how many use them over all of these (`charts`).
    /// (What nobody has a number for comes last.)
    pub const PICKS: &'static str = "Across all stores, most used first";

    /// A category, a kind of game, or one of the home page's rows, in full: the most
    /// used first, then each source's apps of the kind taken in turn, each
    /// in its own order. Fetched over the network.
    pub fn category(&self, title: &str, limit: usize) -> Vec<AppSummary> {
        Self::in_turn(self.category_lists(title, limit), limit)
    }

    /// A category's lists as one: the most used first, then one from each source in
    /// turn. The sources' own orders do not compare (installs on Flathub, sales on
    /// Steam), so none is put above another.
    pub fn in_turn(mut lists: Vec<Section>, limit: usize) -> Vec<AppSummary> {
        let mut apps: Vec<AppSummary> = match lists.first() {
            Some(first) if first.title == Self::PICKS => lists.remove(0).apps,
            _ => Vec::new(),
        };
        let rest: Vec<std::vec::IntoIter<AppSummary>> = lists.into_iter().map(|list| list.apps.into_iter()).collect();
        apps.extend(crate::source::in_turn(rest));
        apps.truncate(limit);
        apps
    }

    /// Home's "Top this week": each store's own ranking of what is popular now
    /// (Flathub's trending list, Steam's and GOG's top sellers), taken in turn: every
    /// store's first, then every store's second, and so on. A store's first counts as
    /// much as another's, whatever their own numbers (installs, sales, stars), which
    /// cannot be weighed against each other. Each with the name of the ranking it is
    /// from. [A store's place is its rank in its own list, not a share of everything it
    /// has: the lists do not say how much that is.]
    pub fn top_this_week(&self, limit: usize) -> Vec<(AppSummary, String)> {
        let ranked: Vec<(String, Vec<AppSummary>)> = std::thread::scope(|scope| {
            let asked: Vec<_> = self
                .sources
                .iter()
                .filter(|source| self.uses(source.as_ref()))
                .filter(|source| matches!(source.kind(), SourceKind::Flathub | SourceKind::Steam | SourceKind::Gog))
                .map(|source| {
                    scope.spawn(move || match source.kind() {
                        SourceKind::Flathub => {
                            let title = "Trending on Flathub"; // (not shown)
                            Some((title.to_string(), source.collection(title, limit)))
                        }
                        _ => source.browse("games", None, limit).map(|browsed| (browsed.order, browsed.apps)),
                    })
                })
                .collect();
            asked.into_iter().filter_map(|asked| asked.join().ok().flatten()).collect()
        });
        let lists: Vec<std::vec::IntoIter<(AppSummary, String)>> = ranked
            .into_iter()
            .map(|(order, mut apps)| {
                self.look_up_ages(&mut apps);
                (order, apps)
            })
            .map(|(order, apps)| apps.into_iter().map(|app| (app, order.clone())).collect::<Vec<_>>().into_iter())
            .collect();
        let mut seen = std::collections::HashSet::new();
        crate::source::in_turn(lists)
            // As on the home page: never what is not for whoever is using the device.
            .filter(|(app, _)| {
                !app.restricted
                    && !(app.adult && (self.parental.family_mode || !self.parental.adult_on_home))
                    && !self.not_for_this_age(app)
            })
            .filter(|(app, _)| seen.insert(app.id.clone()))
            .take(limit)
            .collect()
    }

    /// The same, a list at a time: Crumpet Market's own picks (titled "Across all stores, most used first", and
    /// always first when there are any), then each source's, titled with what its
    /// order is ("Top sellers on Steam"). The sources are asked at the same time.
    pub fn category_lists(&self, title: &str, limit: usize) -> Vec<Section> {
        self.category_lists_of(None, title, limit)
    }

    /// One source's list alone, without the picks, for a client that shows each as it comes
    /// instead of waiting for the slowest.
    pub fn category_lists_from(&self, source: SourceKind, title: &str, limit: usize) -> Vec<Section> {
        self.category_lists_of(Some(source), title, limit)
    }

    fn category_lists_of(&self, only: Option<SourceKind>, title: &str, limit: usize) -> Vec<Section> {
        let kind: Option<(&str, Option<&str>)> = crate::categories::find(title).map(|c| (c.key, None)).or_else(|| {
            crate::categories::GAME_KINDS.iter().find(|k| k.title == title).map(|k| ("games", Some(k.key)))
        });
        let mut picks: Vec<AppSummary> = match kind
            .and_then(|(key, game)| crate::categories::by_key(key).filter(|_| game.is_none()))
        {
            Some(category) if self.essentials => category.known(&self.to_pick_from(), &self.platform, &self.charts()),
            _ => Vec::new(),
        };
        // A row of the home page with this name holds what the bundled list adds to it. The
        // row is wider than the category (it has six kinds for all there is), so what is
        // filed elsewhere is left there.
        let own = |app: &AppSummary| match kind {
            Some((key, None)) => app.categories.is_empty() || app.categories.contains(&key),
            _ => true,
        };
        let row = self.picks(true).into_iter().find(|row| row.title == title).map(|row| row.apps);
        for app in row.unwrap_or_default().into_iter().filter(own) {
            if !picks.iter().any(|seen| seen.id == app.id || seen.name.eq_ignore_ascii_case(&app.name)) {
                picks.push(app);
            }
        }
        if only.is_some() {
            picks.clear();
        }
        // Each source at once: one waiting on a slow store does not hold up the rest.
        let each = limit.min(60);
        let found: Vec<Section> = std::thread::scope(|scope| {
            let asked: Vec<_> = self
                .sources
                .iter()
                .filter(|source| self.uses(source.as_ref()) && only.is_none_or(|only| source.kind() == only))
                .map(|source| {
                    scope.spawn(move || {
                        let mut lists = Vec::new();
                        if let Some((key, game)) = kind {
                            if let Some(browsed) = source.browse(key, game, each) {
                                lists.push(Section { title: browsed.order, apps: browsed.apps });
                            }
                        }
                        // Or a list of its own by this name (a recipe's category, a row):
                        // not as well, which would show Flathub's games twice.
                        let named = if lists.is_empty() { source.collection(title, each) } else { Vec::new() };
                        if !named.is_empty() {
                            lists.push(Section { title: source.kind().label().to_string(), apps: named });
                        }
                        lists
                    })
                })
                .collect();
            asked.into_iter().flat_map(|asked| asked.join().unwrap_or_default()).collect()
        });
        let mut lists = Vec::new();
        if !picks.is_empty() {
            lists.push(Section { title: Self::PICKS.to_string(), apps: picks });
        }
        lists.extend(found);
        for list in &mut lists {
            self.look_up_ages(&mut list.apps);
            // As on the home page: adult things only where asked for, and never what is
            // not recommended at all.
            if self.parental.family_mode || !self.parental.adult_on_home {
                list.apps.retain(|app| !app.adult);
            }
            list.apps.retain(|app| !app.restricted && !self.not_for_this_age(app));
            // Emulators and launchers have pages of their own: the whole of Games is
            // the games themselves (Crumpet Market's own picks aside, which name the launchers).
            if kind == Some(("games", None)) && list.title != Self::PICKS {
                list.apps.retain(|app| !crate::categories::is_no_game(app.game_kind));
            }
            for app in &mut list.apps {
                app.rating = app.rating.or_else(|| self.rating_for(&app.id));
            }
        }
        // What Crumpet Market picked is not shown again in a source's list: one of each.
        let picked: Vec<AppId> = lists
            .first()
            .filter(|first| first.title == Self::PICKS)
            .map(|first| first.apps.iter().map(|app| app.id.clone()).collect())
            .unwrap_or_default();
        for list in lists.iter_mut().skip(1) {
            list.apps.retain(|app| !picked.contains(&app.id));
        }
        lists.retain(|list| !list.apps.is_empty());
        lists
    }

    /// Sort a release's files into "works here" (best first) and "hidden, because ...".
    pub fn resolve_release(&self, release: &Release) -> ResolvedRelease {
        self.resolve_as(release, &CameAs::Unknown)
    }

    /// The same for an app that may be here already.
    fn resolve_as(&self, release: &Release, came: &CameAs) -> ResolvedRelease {
        use crate::asset::Format;
        // An app stays in the engine it is in, whatever a new one would go to.
        let mut platform = std::borrow::Cow::Borrowed(&self.platform);
        if let CameAs::Android(here) = came {
            platform.to_mut().linux.iter_mut().for_each(|linux| linux.droidloom = here.droidloom);
        }
        let platform = platform.as_ref();
        let mut options = Vec::new();
        let mut hidden = Vec::new();
        for asset in &release.assets {
            let Some(info) = asset.info.clone().or_else(|| classify(&asset.name)) else {
                // Checksums, signatures, sources: not worth a line in the UI.
                continue;
            };
            let mut verdict = match crate::source::flatpaks::asset_from(asset) {
                // Whether Flathub is on says nothing of a store the person added.
                Some(_) => {
                    let mut platform = platform.clone();
                    platform.linux.iter_mut().for_each(|linux| linux.flathub_off = false);
                    evaluate(&info, &platform)
                }
                // (Teacake tells who signed a file, and not whether it is the one its source
                // meant: without a checksum nothing does.)
                None if info.format == Format::Apk && platform.runs_android() => {
                    let verdict = crate::compat::through_teacake(&info, platform);
                    match plan::checkable_digest(asset) {
                        None if verdict.usable() => crate::compat::Verdict::no(crate::compat::NO_CHECKSUM),
                        _ => verdict,
                    }
                }
                None if info.format == Format::SystemImage => match &self.crumpet_os {
                    Some(offer) => offer.verdict(&asset.name),
                    None => crate::compat::Verdict::no(crate::crumpet_os::NotYet::NotHere.why()),
                },
                None if matches!(info.format, crate::asset::Format::AiModel | crate::asset::Format::NewerAiModel) => {
                    crate::compat::model(asset, platform)
                }
                None => evaluate(&info, platform),
            };
            if platform.linux.is_some() && verdict.usable() {
                if let Some(why) = self.kept_from(came, is_androids(&info)) {
                    verdict = crate::compat::Verdict::no(why);
                }
            }
            if verdict.usable() && self.prefer.wants(info.format) {
                verdict.score += crate::compat::Prefer::LIFT;
            }
            // Flathub is off, but Fedora's own Flatpak remote has the app: it is
            // installed from there, and nothing needs turning on.
            if verdict.note.as_deref() == Some(crate::compat::NO_FLATHUB)
                && asset.url.starts_with(crate::source::flathub::FEDORA_REMOTE)
            {
                verdict = crate::compat::Verdict::from_fedora();
            }
            // A package of Arch's multilib while pacman.conf has it off: shown, with
            // the way to turn it on, and ranked as the system's own (Steam on a fresh
            // Arch led with a Windows build through Proton).
            let multilib_off = self.platform.linux.as_ref().is_some_and(|linux| linux.multilib_off);
            if multilib_off && info.format == crate::asset::Format::RepoPackage && asset.name.ends_with(" (multilib)") {
                verdict = crate::compat::Verdict::waits_for(crate::compat::NO_MULTILIB);
            }
            // A classic snap: said before the password, in a line of its own.
            if asset.classic && verdict.usable() && verdict.note.is_none() {
                verdict.note = Some("It runs outside the snap sandbox.".to_string());
            }
            if verdict.usable() {
                let plan = plan::plan(asset, &info, platform);
                options.push(InstallOption { asset: asset.clone(), info, verdict, plan });
            } else {
                hidden.push(HiddenAsset {
                    name: asset.name.clone(),
                    reason: verdict.note.unwrap_or_default(),
                    asset: asset.clone(),
                });
            }
        }
        // Something that installs and runs as it comes is always ahead of a file the
        // person has to unpack and set up themselves, however well that file fits.
        let by_hand = |o: &InstallOption| matches!(o.info.format, Format::Archive | Format::Binary | Format::ApkBundle);
        // But a program made for this system comes before one made for Windows and
        // set up to run here, even where the first is a file to unpack: its own
        // build is the one that is known to work.
        // (And a Windows one, meant for a desk, before one made for a phone.)
        let borrowed = |o: &InstallOption| match o.plan.action {
            plan::Action::AndroidApp | plan::Action::GooglePlay | plan::Action::SetUpGooglePlay => 2,
            _ => i32::from(crate::compat::is_borrowed(&o.verdict)),
        };
        // (A code host's address for a file names the project it is of.)
        let project = |o: &InstallOption| {
            let path = o.asset.url.split_once("://")?.1.split_once("/releases/")?.0;
            path.rsplit('/').next().map(crate::merge::squashed)
        };
        let helper = |o: &InstallOption| {
            project(o).is_some_and(|name| !crate::merge::squashed(&o.asset.name).starts_with(name.as_str()))
        };
        // A finished release can carry its own test builds beside the finished files
        // (Mullvad's 2026.6 did). Between two that fit equally well the name decides, and
        // "-beta1" comes before ".deb" there: so the finished one is put first.
        let test_build = |o: &InstallOption| !release.prerelease && crate::version::is_prerelease(&o.asset.name);
        // Of an Android app's files, the one called as the file it came from: another can be
        // another app to Android (a build with another name), which never updates this one.
        let letters = |name: &str| name.chars().filter(|c| c.is_alphabetic()).collect::<String>();
        let its_own = |o: &InstallOption| match came {
            CameAs::Android(here) => letters(&o.asset.name) == letters(&here.file),
            _ => false,
        };
        // (itch.io's are given the newest first, and their names need not say which that is.)
        let in_order = |o: &InstallOption| crate::account::ItchDownload::read(&o.asset.url).is_some();
        options.sort_by(|a, b| {
            its_own(b)
                .cmp(&its_own(a))
                .then_with(|| borrowed(a).cmp(&borrowed(b)))
                .then_with(|| by_hand(a).cmp(&by_hand(b)))
                // Of files to unpack, the one named for the project before its helpers:
                // Zed's "zed-linux-x86_64.tar.gz", not "bwrap-linux-x86_64.gz".
                .then_with(|| (by_hand(a) && helper(a)).cmp(&(by_hand(b) && helper(b))))
                .then_with(|| b.verdict.score.cmp(&a.verdict.score))
                .then_with(|| test_build(a).cmp(&test_build(b)))
                .then_with(|| match in_order(a) && in_order(b) {
                    true => std::cmp::Ordering::Equal,
                    false => a.asset.name.cmp(&b.asset.name),
                })
        });
        ResolvedRelease {
            version: release.version.clone(),
            published: release.published.clone(),
            prerelease: release.prerelease,
            notes: release.notes.clone(),
            options,
            hidden,
        }
    }

    /// The newest release with something for this machine: stable releases first, then
    /// pre-releases. If nothing fits, the newest release is returned with no options so
    /// the UI can explain why.
    pub fn pick_release(&self, releases: &[Release]) -> (Option<ResolvedRelease>, Option<String>) {
        self.pick_release_for(releases, None)
    }

    /// The same for something that is installed: where the project releases several
    /// programs side by side, only the releases of the one it is of count. For a first
    /// install there, a program with an installer for this device comes before one that
    /// is only an archive of files to put somewhere (a command-line tool, mostly),
    /// whichever has the higher number.
    pub fn pick_release_for(
        &self,
        releases: &[Release],
        installed: Option<&str>,
    ) -> (Option<ResolvedRelease>, Option<String>) {
        self.pick_as(releases, installed, &CameAs::Unknown)
    }

    fn pick_as(
        &self,
        releases: &[Release],
        installed: Option<&str>,
        came: &CameAs,
    ) -> (Option<ResolvedRelease>, Option<String>) {
        let all: Vec<&Release> = releases.iter().collect();
        let programs = crate::several::programs(releases);
        if programs.len() < 2 {
            return self.pick_among(&all, came);
        }
        if let Some(mine) = installed.and_then(|version| crate::several::of_installed(&programs, version)) {
            return self.pick_among(mine, came);
        }
        let first = self.pick_among(&all, came);
        let handed_over = |release: &ResolvedRelease| {
            use crate::asset::Format;
            release.options.first().is_none_or(|o| matches!(o.info.format, Format::Archive | Format::Binary))
        };
        let Some(top) = first.0.as_ref().filter(|top| handed_over(top)) else { return first };
        // (Not one given up long ago, nor a test build before a real version.)
        let year = |published: &str| published.get(..4).and_then(|year| year.parse::<i32>().ok());
        let recent = |one: &ResolvedRelease| match (year(&one.published), year(&top.published)) {
            (Some(one), Some(top)) => one + 1 >= top,
            _ => true,
        };
        let better = programs
            .iter()
            .filter_map(|program| match self.pick_among(program, came) {
                (Some(one), None) => Some(one),
                _ => None,
            })
            // (Nor an Android app before what is made for here, by hand or not.)
            .filter(|one| !for_teacake(one) || for_teacake(top))
            .filter(|one| !handed_over(one) && recent(one) && (top.prerelease || !one.prerelease))
            .reduce(|best, one| match crate::version::compare(&one.version, &best.version) {
                Some(std::cmp::Ordering::Greater) => one,
                _ => best,
            });
        match better {
            Some(better) => (Some(better), None),
            None => first,
        }
    }

    /// (An Android app on Linux only where none of them has anything else: what is offered to
    /// somebody who has Android apps shown is otherwise what it is to everybody.)
    fn pick_among(&self, releases: &[&Release], came: &CameAs) -> (Option<ResolvedRelease>, Option<String>) {
        if releases.is_empty() {
            return (None, Some("This project has not published any releases.".to_string()));
        }
        // The highest version first, not whichever the source lists first: a fix for an
        // old line published after a new one is not offered over it. (Only where every
        // version can be read; otherwise the source's own order, newest first, stands.)
        let ordered = by_version(releases);
        // Stable first, then pre-releases; or simply newest first when the person opted in.
        let passes: &[Option<bool>] = if self.include_prereleases { &[None] } else { &[Some(false), Some(true)] };
        let mut android = None;
        for want in passes {
            for release in ordered.iter().filter(|r| want.is_none_or(|w| r.prerelease == w)) {
                let resolved = self.resolve_as(release, came);
                if for_teacake(&resolved) {
                    android = android.or(Some(resolved));
                } else if !resolved.options.is_empty() {
                    return (Some(resolved), None);
                }
            }
        }
        if android.is_some() {
            return (android, None);
        }
        let newest = self.resolve_as(ordered[0], came);
        // Where one of them would work once Flatpak or snapd is set up, that is the
        // reason given: a client offers to set it up (see `compat::NO_FLATPAK`).
        let fixable = newest
            .hidden
            .iter()
            .map(|file| file.reason.as_str())
            .find(|said| crate::compat::fix_for(said).is_some())
            .map(str::to_string);
        // Where Windows' own app packages are all there is, that is the reason: the
        // person sees other Windows programs set up here and wonders about this one.
        let only_msix =
            !newest.hidden.is_empty() && newest.hidden.iter().all(|file| file.reason == crate::compat::MSIX_NOT_HERE);
        // Of an AI model, what keeps its smallest file from running here: every file is for
        // every system, and what the device lacks is the memory.
        let model = |file: &&crate::model::HiddenAsset| {
            use crate::asset::Format::{AiModel, NewerAiModel};
            file.asset.info.as_ref().is_some_and(|info| matches!(info.format, AiModel | NewerAiModel))
        };
        let smallest = newest.hidden.iter().filter(model).min_by_key(|file| file.asset.size);
        // Of an operating system, what is in the way of the edition for this kind of screen.
        let system = |file: &&crate::model::HiddenAsset| {
            file.asset.info.as_ref().is_some_and(|info| info.format == crate::asset::Format::SystemImage)
        };
        let tv = self.platform.form_factor == crate::platform::FormFactor::Tv;
        let other_screen = |file: &&crate::model::HiddenAsset| {
            (file.reason == crate::crumpet_os::FOR_PHONES, file.asset.info.as_ref().is_some_and(|info| info.tv) != tv)
        };
        let system = newest.hidden.iter().filter(system).min_by_key(other_screen);
        let reason = match (fixable, smallest.or(system)) {
            (Some(said), _) => said,
            (None, Some(file)) => file.reason.clone(),
            (None, None) if only_msix => crate::compat::MSIX_NOT_HERE.to_string(),
            (None, None) => format!("None of the files in recent releases work on {}.", self.platform.title()),
        };
        (Some(newest), Some(reason))
    }

    /// Where the recipe an app is fetched by can be read, as it is written. None for one
    /// of the person's own, also where a shared one goes by the same id: what is read
    /// there must be what is followed here. Asks nobody.
    pub fn recipe_page(&self, id: &AppId) -> Option<String> {
        self.to_read(id.source).ok()?.written_at(&id.key)
    }

    /// The project's README as Markdown, or `None` when there is none to show.
    /// Under what its makers wrote for a store, where they did (see `makers`).
    pub fn about(&self, id: &AppId) -> Result<Option<String>> {
        let readme = self.to_read(id.source)?.about(&id.key);
        match self.makers(id).as_ref().and_then(|makers| makers.description()) {
            Some(words) => Ok(Some(match readme {
                Ok(Some(readme)) => format!("{words}\n\n{readme}"),
                _ => words.to_string(),
            })),
            None => readme,
        }
    }

    /// What a project's makers say of it in its own `crumpet.json`. `None` where it has
    /// none, or one that cannot be read. One small request, two where there is none,
    /// and kept for an hour. None for one app of a project that has several, either: the
    /// file has one name and one description, and does not say which of them it is about.
    pub fn makers(&self, id: &AppId) -> Option<Arc<Makers>> {
        self.ask_makers(id).ok().flatten()
    }

    /// The same, telling a project that has none (or none that can be read) from one that
    /// could not be asked.
    fn ask_makers(&self, id: &AppId) -> Result<Option<Arc<Makers>>> {
        if !id.source.is_forge() || id.program().is_some() {
            return Ok(None);
        }
        let name = id.to_string().to_lowercase();
        if let Some((asked, said)) = self.makers.lock().unwrap().get(&name) {
            if asked.elapsed() < std::time::Duration::from_secs(60 * 60) {
                return Ok(said.clone());
            }
        }
        // (Offline, or asked too often: not kept, and asked again next time.)
        let text = self.makers_file(id, self.http.as_ref())?;
        let said = text.and_then(|text| crate::makers::read(&text).ok()).map(Arc::new);
        self.makers.lock().unwrap().insert(name, (std::time::Instant::now(), said.clone()));
        Ok(said)
    }

    /// A project's `crumpet.json` as it is written, from the first place that has one.
    fn makers_file(&self, id: &AppId, http: &dyn Http) -> Result<Option<String>> {
        let source = self.to_read(id.source)?;
        for place in crate::makers::PLACES {
            let Some(address) = source.file_address(&id.key, place) else { return Ok(None) };
            match http.get(&address) {
                Ok(text) => return Ok(Some(text)),
                Err(Error::NotFound(_)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }

    /// What a project's `crumpet.json` says at this moment, for whoever writes it: past
    /// the hour that answers are kept for, and with the reason where it cannot be read.
    pub fn makers_now(&self, id: &AppId) -> Result<Makers> {
        let text = self.makers_file(id, &crate::http::Now(self.http.clone()))?;
        crate::makers::read(&text.ok_or_else(|| Error::NotFound(format!("{id} has no crumpet.json.")))?)
        // (not shown)
    }

    /// Fetch star ratings (at most once a day; see `ratings`) and read the system's
    /// catalog that links packages to rated apps. Returns whether ratings are now known.
    pub fn load_ratings(&self, cache_dir: &std::path::Path) -> bool {
        if self.ratings.read().unwrap().is_some() {
            return true;
        }
        // One at a time: several parts of Home ask at start-up, and reading the
        // system's catalogs of apps is long work; the rest wait for it and use it.
        static LOADING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = LOADING.lock().unwrap_or_else(|e| e.into_inner());
        if self.ratings.read().unwrap().is_some() {
            return true;
        }
        let Ok(ratings) = crate::ratings::Ratings::load(self.http.as_ref(), cache_dir) else { return false };
        let components = crate::appstream::Components::load(&self.appstream_dirs);
        *self.ratings.write().unwrap() = Some(Rated { ratings, components });
        true
    }

    /// How widely each app is used, as far as is known now (see `charts`).
    pub fn charts(&self) -> Arc<Charts> {
        self.charts.read().unwrap_or_else(|held| held.into_inner()).clone()
    }

    /// Bring the stores' numbers up to date, where the copy kept in `cache_dir` is old.
    /// Uses the network, so not on the thread that draws. A store the person switched off
    /// is not asked. True where they changed, and the home page's order may have.
    pub fn load_charts(&self, cache_dir: &std::path::Path) -> bool {
        let language = self.language.read().map(|held| held.clone()).unwrap_or_default();
        let on = |kind: SourceKind| self.essentials && !self.disabled.contains(&kind);
        let ask = crate::charts::Ask { flathub: on(SourceKind::Flathub), homebrew: on(SourceKind::Homebrew) };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let fresh = Charts::load(self.http.as_ref(), cache_dir, &language, ask, now);
        {
            let mut held = self.charts.write().unwrap_or_else(|held| held.into_inner());
            if **held == fresh {
                return false;
            }
            *held = Arc::new(fresh);
        }
        // (Apps have joined the rows whose age nobody has asked for: Family mode needs it.)
        self.look_up_featured_ages();
        true
    }

    /// Forget the ratings (the person turned them off).
    pub fn drop_ratings(&self) {
        *self.ratings.write().unwrap() = None;
    }

    /// Keep using the ratings and the stores' numbers another catalog already loaded, and the
    /// ages it asked for: without those, [`Catalog::featured`] leaves out in Family mode what
    /// was there before.
    pub fn share_ratings_with(&mut self, other: &Catalog) {
        self.ratings = other.ratings.clone();
        self.charts = other.charts.clone();
        // (Not that a page gave no answer: this catalog may ask it at once.)
        let known = other
            .ages
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, (_, said))| said.is_some())
            .map(|(id, known)| (id.clone(), *known))
            .collect();
        self.ages = std::sync::Mutex::new(known);
    }

    /// The star rating of an app, when ratings are loaded and the app can be matched to
    /// a rated id: directly for Flathub, through the system's catalog for packages and
    /// GitHub projects.
    pub fn rating_for(&self, id: &AppId) -> Option<crate::model::Rating> {
        self.rated_as(id).map(|(_, rating)| rating)
    }

    /// Do this app's reviews come from its own store, and not from the ratings
    /// service several app stores share? (So that the page can say whose they are.)
    pub fn reviews_are_the_stores(&self, id: &AppId) -> bool {
        self.rated_as(id).is_none()
    }

    /// The id the ratings service knows the app by, and its rating. `None` when
    /// ratings are off, or the service does not know the app.
    fn rated_as(&self, id: &AppId) -> Option<(String, crate::model::Rating)> {
        let appstream_id = self.rated_id(id)?;
        let rating = self.ratings.read().unwrap().as_ref()?.ratings.get(&appstream_id)?;
        Some((appstream_id, rating))
    }

    /// The id the ratings service would know the app by, whether or not anyone has
    /// rated it yet: its own for Flathub, through the system's catalog for packages
    /// and GitHub projects. `None` when ratings are off.
    pub fn rated_id(&self, id: &AppId) -> Option<String> {
        let guard = self.ratings.read().unwrap();
        let rated = guard.as_ref()?;
        let appstream_id = match id.source {
            SourceKind::Flathub => id.key.as_str(),
            SourceKind::Pacman | SourceKind::Apt | SourceKind::Dnf | SourceKind::Zypper | SourceKind::Apk => {
                rated.components.id_of_package(&id.key)?
            }
            // (Of a project's several programs, nothing says which the ratings are of.)
            SourceKind::GitHub if id.program().is_some() => return None,
            SourceKind::GitHub => rated.components.id_of_repo(&id.key)?,
            SourceKind::Codeberg
            | SourceKind::Aur
            | SourceKind::Web
            | SourceKind::GitLab
            | SourceKind::Homebrew
            | SourceKind::Winget
            | SourceKind::Snap
            | SourceKind::OpenStore
            | SourceKind::FDroid
            | SourceKind::Torrent
            | SourceKind::Steam
            | SourceKind::MacAppStore
            | SourceKind::MicrosoftStore
            | SourceKind::Gog
            | SourceKind::Epic
            | SourceKind::Amazon
            | SourceKind::Launchers
            | SourceKind::XboxCloud
            | SourceKind::Itch
            | SourceKind::AddOns
            | SourceKind::Extensions
            | SourceKind::FreeToGame
            | SourceKind::Server
            | SourceKind::HuggingFace
            | SourceKind::GooglePlay
            | SourceKind::Own
            | SourceKind::Repo
            | SourceKind::Retro
            | SourceKind::Elsewhere
            | SourceKind::FlatpakStore
            | SourceKind::Scoop
            | SourceKind::AppImageHub
            | SourceKind::DebGet
            | SourceKind::Obtainium
            | SourceKind::Fonts
            | SourceKind::Sparkle
            | SourceKind::Recipe => return None,
        };
        Some(appstream_id.to_string())
    }

    /// Where a review of the app can be left: from here for the open ratings service,
    /// and on their own pages for the stores among `ids` (the app itself and the
    /// other places the same app comes from). `skip` leaves a store out, for one the
    /// person is known not to be able to review at.
    pub fn review_places(&self, ids: &[AppId], skip: &dyn Fn(&AppId) -> bool) -> Vec<crate::reviewing::Place> {
        let mut places: Vec<crate::reviewing::Place> = Vec::new();
        if let Some(appstream_id) = ids.iter().find_map(|id| self.rated_id(id)) {
            places.push(crate::reviewing::open_place(&appstream_id));
        }
        for id in ids {
            if skip(id) || places.iter().any(|place| place.id == id.source.prefix()) {
                continue;
            }
            // GOG's pages go by a name, which the game's own entry has.
            let page = match id.source {
                SourceKind::Gog => self.source_summary(id).map(|app| app.homepage).unwrap_or_default(),
                _ => String::new(),
            };
            places.extend(crate::reviewing::store_place(id, &page, &self.platform));
        }
        places
    }

    /// What people wrote about the app: from the ratings service where it knows the
    /// app, else from the app's own store where that publishes reviews. A source that
    /// has none answers without a request.
    pub fn reviews(&self, id: &AppId) -> Vec<crate::ratings::Review> {
        self.reviews_in(id, "en")
    }

    /// The same for someone who reads `language` (one of Crumpet Market's, by its code):
    /// reviews in their language first, and English ones after where those are few.
    pub fn reviews_in(&self, id: &AppId, language: &str) -> Vec<crate::ratings::Review> {
        match self.rated_as(id) {
            Some((appstream_id, _)) => crate::ratings::own_language_first(language, |code| {
                crate::ratings::fetch_reviews_in(self.http.as_ref(), &appstream_id, code).unwrap_or_default()
            }),
            None => self.to_read(id.source).map(|source| source.reviews_in(&id.key, language)).unwrap_or_default(),
        }
    }

    /// More of what people wrote, after what `reviews_in` gave: only where they are
    /// the store's own (the shared ratings service gives all it has at once). See
    /// `Source::reviews_after` for `mark`.
    pub fn reviews_after(&self, id: &AppId, language: &str, mark: &str) -> (Vec<crate::ratings::Review>, String) {
        if self.rated_as(id).is_some() {
            return (Vec::new(), String::new());
        }
        self.to_read(id.source).map(|source| source.reviews_after(&id.key, language, mark)).unwrap_or_default()
    }

    /// The review to read from someone who likes the app, and the one from someone who
    /// does not: the most helpful of each, where there is one.
    pub fn both_sides(&self, id: &AppId, language: &str) -> [Option<crate::ratings::Review>; 2] {
        use crate::ratings::most_helpful;
        let all = self.reviews_in(id, language);
        let against = match self.rated_as(id).is_some() {
            true => most_helpful(&all, false).cloned(),
            false => self
                .to_read(id.source)
                .ok()
                .and_then(|source| most_helpful(&source.reviews_against(&id.key, language), false).cloned()),
        };
        [most_helpful(&all, true).cloned(), against]
    }

    /// How a game stands with those who play it (see [`crate::standing`]).
    pub fn standing(&self, id: &AppId, language: &str) -> crate::standing::Standing {
        self.to_read(id.source).map(|source| source.standing(&id.key, language)).unwrap_or_default()
    }

    /// Say of those of these apps that are games which kind each is (`game_kind`), where
    /// the search that found them did not: F-Droid's gives a name and a line only, so a
    /// client that shows games alone could show none of its. Costs a few dozen small
    /// requests the first time, and nothing where F-Droid found nothing.
    pub fn file_games(&self, apps: &mut [AppSummary]) {
        for source in self.sources.iter().filter(|source| self.uses(source.as_ref())) {
            if apps.iter().any(|app| app.id.source == source.kind() && app.game_kind.is_none()) {
                source.file_games(apps);
            }
        }
    }

    /// Read ahead what `file_games` needs, so that the first search does not wait for it
    /// (F-Droid's site took twenty seconds). Blocks: for a thread of its own.
    pub fn learn_games(&self) {
        for source in self.sources.iter().filter(|source| self.uses(source.as_ref())) {
            source.file_games(&mut []);
        }
    }

    /// The store's own artwork for the top of the app's page (see `Source::page_art`).
    pub fn page_art(&self, id: &AppId) -> crate::model::Art {
        self.to_read(id.source).map(|s| s.page_art(&id.key)).unwrap_or_default()
    }

    /// Screenshots the source publishes for the app (Flathub does; release pages do not).
    pub fn pictures(&self, id: &AppId) -> Vec<String> {
        if let (Some(makers), Ok(source)) = (self.makers(id), self.to_read(id.source)) {
            let theirs: Vec<String> =
                makers.screenshots().filter_map(|path| source.file_address(&id.key, path)).collect();
            if !theirs.is_empty() {
                return theirs;
            }
        }
        self.to_read(id.source).map(|s| s.pictures(&id.key)).unwrap_or_default()
    }

    /// What the app's makers have written lately for the people who use it.
    pub fn news(&self, id: &AppId) -> Vec<crate::model::News> {
        self.to_read(id.source).map(|s| s.news(&id.key)).unwrap_or_default()
    }

    /// The newest release of a project on a code host (GitHub, Codeberg, GitLab) as a
    /// piece of news from its makers: its version, its day and its notes as written
    /// (Markdown, for the interface to make plain). `None` where the newest finished
    /// release says nothing. Asked of the same address the update check asks, which
    /// the cache usually has already.
    pub fn release_news(&self, id: &AppId) -> Option<(String, crate::model::News)> {
        if !id.source.is_forge() {
            return None;
        }
        let releases = self.source(id.source).ok()?.releases(&id.key).ok()?;
        let newest = releases.into_iter().find(|release| !release.prerelease)?;
        (!newest.notes.trim().is_empty()).then(|| {
            (
                newest.version.clone(),
                crate::model::News {
                    title: String::new(),
                    date: newest.published.chars().take(10).collect(),
                    by: String::new(),
                    text: newest.notes,
                    link: String::new(),
                    kind: crate::model::NewsKind::Update,
                    ..Default::default()
                },
            )
        })
    }

    /// What one source puts forward itself (its most popular, its newest: the lists
    /// it gives for the home page), as one list, for browsing that source alone.
    /// Empty for a source that has no such lists: it can only be searched.
    pub fn browse(&self, kind: SourceKind, limit: usize) -> Vec<AppSummary> {
        self.browse_or_why(kind, limit).unwrap_or_default()
    }

    /// The same, or why there is nothing, in the words a search says it in: a source that did
    /// not answer is not one that has no lists. [Only Hugging Face's says so yet.]
    pub fn browse_or_why(&self, kind: SourceKind, limit: usize) -> std::result::Result<Vec<AppSummary>, String> {
        let Some(source) = self.sources.iter().find(|source| source.kind() == kind && self.uses(source.as_ref()))
        else {
            return Ok(Vec::new());
        };
        // (Hugging Face's list is not for the home page: only for who goes there.)
        let models = match kind {
            SourceKind::HuggingFace => source.search("ai", limit).map_err(|e| reported(&[(kind, &e)]).join("\n"))?, // (not shown)
            _ => Vec::new(),
        };
        let mut seen = std::collections::HashSet::new();
        let mut listed: Vec<AppSummary> = source
            .collections(limit)
            .into_iter()
            .flat_map(|(_, apps)| apps)
            // (Epic's list is what it gives away this week, one game or two: what is new
            // there comes after it.)
            .chain(
                (kind == SourceKind::Epic)
                    .then(|| source.browse("games", None, limit))
                    .flatten()
                    .into_iter()
                    .flat_map(|b| b.apps),
            )
            .chain(models)
            .filter(|app| seen.insert(app.id.clone()))
            .collect();
        self.look_up_ages(&mut listed);
        let mut apps: Vec<AppSummary> = listed
            .into_iter()
            // Never what is for adults, in a list nobody searched for; and gambling
            // and piracy are never put forward, whatever the settings.
            .filter(|app| {
                !app.restricted
                    && !(app.adult && (self.parental.family_mode || !self.parental.adult_on_home))
                    && !self.not_for_this_age(app)
            })
            .take(limit)
            .collect();
        for app in &mut apps {
            app.rating = app.rating.or_else(|| self.rating_for(&app.id));
        }
        Ok(apps)
    }

    /// What there is to add to a game or an app, at the store its page is from. (Family
    /// mode holds here as in every list: an ordinary game may have an add-on that is
    /// for adults.)
    pub fn add_ons(&self, id: &AppId) -> Vec<AppSummary> {
        let mut found = self.source(id.source).map(|s| s.add_ons(&id.key)).unwrap_or_default();
        self.look_up_ages(&mut found);
        found
            .retain(|app| !(self.parental.family_mode && (app.adult || app.restricted)) && !self.not_for_this_age(app));
        found
    }

    /// What others made for this game or app and published on the sites that are known here
    /// (see `source::addons` and `source::extensions`), most used first where the site says:
    /// the page of each is opened by its id, as any other. Empty for one that has none here,
    /// or where that source is switched off, or the one that has them (GitHub for World of
    /// Warcraft's).
    pub fn community_add_ons(&self, game: &AppId) -> crate::addons::Community {
        /// Of the thousands some games have: enough to look through.
        const MOST: usize = 48;
        let having = self.sources.iter().filter(|source| {
            matches!(source.kind(), SourceKind::AddOns | SourceKind::Extensions)
                && source.available_on(&self.platform)
                && !self.disabled.contains(&source.kind())
                && !source.made_at(game).is_some_and(|at| self.disabled.contains(&at))
        });
        let mut all = crate::addons::Community { apps: Vec::new(), whole: true, more: false };
        for source in having {
            match source.community_add_ons(game, MOST) {
                Ok(some) => {
                    all.apps.extend(some.apps);
                    all.whole &= some.whole;
                    all.more |= some.more;
                }
                Err(_) => all.whole = false,
            }
        }
        all.apps.retain(|app| !crate::declined::declined(app) && !self.left_out(app));
        all
    }

    /// The file of a community add-on to install, of this version or the newest, where in
    /// its game it goes, and what else it needs. An error where it cannot be installed from
    /// here, which says why. `here`: it is on this device already, so this is an update.
    /// (Family mode holds on this way in too, but for that: one that is there is still
    /// brought up to date where nobody says for whom it is.)
    pub fn add_on_package(&self, id: &AppId, version: Option<&str>, here: bool) -> Result<crate::addons::Package> {
        let source = self.source(id.source)?;
        if self.parental.family_mode {
            self.for_this_family(&source.summary(&id.key)?, here)?;
        }
        source.add_on_package(&id.key, version)
    }

    /// The same for an app's add-on (`SourceKind::Extensions`): what `crumpet_fetch_install`'s
    /// `extensions::install` hands to the app.
    pub fn extension(&self, id: &AppId, version: Option<&str>, here: bool) -> Result<crate::addons::apps::Extension> {
        let source = self.source(id.source)?;
        if self.parental.family_mode {
            self.for_this_family(&source.summary(&id.key)?, here)?;
        }
        source.extension(&id.key, version)
    }

    /// A search's add-ons with the game of each among them, just before the first of its
    /// own, as Steam's own search does it (see `source::steam`): someone who finds
    /// "Bartender" is to see first that it is for World of Warcraft. The game is as its own
    /// store has it, and not asked for where that store is switched off. Where Family mode
    /// leaves the game out, so it does what is for it; nor is a store asked for the game of
    /// an add-on that is not shown.
    fn with_their_games(&self, kind: SourceKind, hits: Vec<AppSummary>) -> Vec<AppSummary> {
        /// Each is a request to its store, in a search that has already asked it once.
        const MOST: usize = 3;
        let mut games: Vec<AppId> = Vec::new();
        for game in hits.iter().filter(|app| !self.left_out(app)).filter_map(|app| Some(&app.adds_to.as_ref()?.id)) {
            let its_own = |source: &Arc<dyn Source>| source.kind() == game.source && self.uses(source.as_ref());
            let here = game.source != kind && self.sources.iter().any(its_own);
            if here && games.len() < MOST && !games.contains(game) && !hits.iter().any(|app| app.id == *game) {
                games.push(game.clone());
            }
        }
        let mut asked: Vec<AppSummary> = std::thread::scope(|scope| {
            let asked: Vec<_> = games
                .iter()
                .map(|game| {
                    scope.spawn(move || {
                        let source = self.source(game.source).ok()?;
                        let (mut app, _) = source.glance(&game.key).ok()?;
                        app.install_label = source.search_hits_are_final().map(str::to_string);
                        Some(app)
                    })
                })
                .collect();
            asked.into_iter().filter_map(|one| one.join().ok().flatten()).collect()
        });
        self.look_up_ages(&mut asked);
        let mut all = Vec::with_capacity(hits.len() + asked.len());
        let mut placed: Vec<AppId> = Vec::new();
        for app in hits {
            if let Some(game) = asked.iter().find(|game| app.adds_to.as_ref().is_some_and(|to| to.id == game.id)) {
                if self.left_out(game) {
                    continue;
                }
                if !placed.contains(&game.id) {
                    placed.push(game.id.clone());
                    all.push(game.clone());
                }
            }
            all.push(app);
        }
        all
    }

    /// The game or app an add-on is for.
    pub fn add_on_to(&self, id: &AppId) -> Option<AppSummary> {
        let mut app = self.source(id.source).ok()?.add_on_to(&id.key)?;
        self.look_up_ages(std::slice::from_mut(&mut app));
        (!self.left_out(&app)).then_some(app)
    }

    /// What a game asks of a computer like this one, by its store's word (Steam's games):
    /// hold it against [`crate::computer::Computer::here`] with [`crate::needs::Needs::on`].
    /// May ask the store, so not for the thread that draws. `None` where nothing is said,
    /// or there is no version for this system.
    pub fn needs(&self, id: &AppId) -> Option<crate::needs::Needs> {
        self.to_read(id.source).ok()?.needs(&id.key, self.platform.os)
    }

    /// What the app's store ticks off on its page besides what the summary says (see
    /// [`crate::marks`]), for a page that is not made of [`Catalog::details`].
    pub fn marks(&self, id: &AppId) -> Vec<crate::marks::Mark> {
        self.to_read(id.source).map(|s| s.marks(&id.key)).unwrap_or_default()
    }

    /// Videos the source publishes for the app (Steam's trailers).
    pub fn videos(&self, id: &AppId) -> Vec<crate::model::Video> {
        self.to_read(id.source).map(|s| s.videos(&id.key)).unwrap_or_default()
    }

    /// The newest version a source has of each of these keys, for the ones it knows.
    pub fn versions(&self, kind: SourceKind, keys: &[String]) -> Vec<(String, String)> {
        self.source(kind).map(|s| s.versions(keys)).unwrap_or_default()
    }

    /// What the app's source says of this one app's safety.
    pub fn safety(&self, id: &AppId) -> Vec<crate::safety::Fact> {
        self.source(id.source).map(|s| s.safety(&id.key)).unwrap_or_default()
    }

    /// What is true of the app now that is worth keeping an eye on between one
    /// install and the next: who publishes it, and what its build does (see `guard`).
    pub fn seen_now(&self, app: &AppSummary) -> crate::guard::Seen {
        let build = self.source(app.id.source).ok().and_then(|source| source.build(&app.id.key));
        crate::guard::now(app, build)
    }

    /// The app as its own source describes it, without its releases: a quick way to
    /// ask whether a source has something by that name.
    /// What each of these costs now, from a store the person has not switched off
    /// (see [`Source::prices`]).
    pub fn prices(
        &self,
        kind: SourceKind,
        keys: &[String],
    ) -> Vec<(String, Option<String>, Option<crate::model::Discount>)> {
        if !self.active_sources().contains(&kind) {
            return Vec::new();
        }
        self.source(kind).map(|source| source.prices(keys)).unwrap_or_default()
    }

    /// What these apps of one source are called (see `Source::names`): nothing from a
    /// source that is switched off.
    pub fn names(&self, kind: SourceKind, keys: &[String]) -> Vec<(String, String)> {
        if !self.active_sources().contains(&kind) {
            return Vec::new();
        }
        self.source(kind).map(|source| source.names(keys)).unwrap_or_default()
    }

    /// How these apps of one source are played and what players think of them, asked
    /// of it and noted (see `Source::note_controls`): nothing from a source that is switched off.
    pub fn note_controls(&self, kind: SourceKind, keys: &[String]) -> usize {
        if !self.active_sources().contains(&kind) {
            return 0;
        }
        self.source(kind).map(|source| source.note_controls(keys)).unwrap_or(0)
    }

    /// Where these apps of one source have their pictures (see `Source::art`):
    /// nothing from a source that is switched off.
    pub fn art(&self, kind: SourceKind, keys: &[String]) -> Vec<(String, String)> {
        if !self.active_sources().contains(&kind) {
            return Vec::new();
        }
        self.source(kind).map(|source| source.art(keys)).unwrap_or_default()
    }

    /// The few tags to show for an app at a glance ("Roguelite", "Hack and Slash"):
    /// what its source files it under, the words for its kind first (see
    /// `tags::shown`). Nothing from a source that is switched off.
    pub fn tags_of(&self, id: &AppId) -> Vec<String> {
        if self.disabled.contains(&id.source) {
            return Vec::new();
        }
        let given = self.to_read(id.source).map(|source| source.shown_tags(&id.key)).unwrap_or_default();
        // (Not the project's own name among them: its owner's, its own, by its id.)
        let own: Vec<String> = id.key.split(['/', '.']).map(str::to_string).collect();
        crate::tags::shown_except(&given, &own)
    }

    pub fn source_summary(&self, id: &AppId) -> Result<AppSummary> {
        self.to_read(id.source)?.summary(&id.key)
    }

    /// What its source says of an app that is only passed by (see [`Source::glance`]).
    pub fn glance(&self, id: &AppId) -> Result<(AppSummary, String)> {
        self.to_read(id.source)?.glance(&id.key)
    }

    /// Crumpet OS, where this is a system it can be put beside.
    pub fn crumpet_os(&self) -> Option<&Arc<crate::crumpet_os::Offer>> {
        self.crumpet_os.as_ref()
    }

    /// The apps for a home server, as whoever sets one up needs them. The list is asked for
    /// where it is not at hand.
    pub fn servers(&self) -> Vec<crate::servers::Server> {
        self.servers.as_ref().map(|servers| servers.all()).unwrap_or_default()
    }

    /// What goes with an app: for a server (Jellyfin Server), the app it is used with on
    /// this device; for such an app, the server. Each is an app of its own, for the page of
    /// the other to show. `None` where there is none, or none for this device.
    pub fn goes_with(&self, id: &AppId) -> Option<AppSummary> {
        // (Not one the person switched off: it is not asked about anything.)
        let sources: Vec<SourceKind> = self.sources_in_use().iter().map(|source| source.kind()).collect();
        let linux = self.platform.os == crate::platform::Os::Linux;
        let candidates = match id.source {
            SourceKind::Server => crate::servers::apps_of(&id.key),
            _ => match crate::servers::server_of(id) {
                Some(server) => vec![server],
                None => crate::servers::other_half(id),
            },
        };
        let here = candidates.iter().filter(|id| sources.contains(&id.source));
        let mut read = here.filter_map(|id| self.glance(id).ok()).map(|(app, _)| app);
        let mut app = read.find(|app| !(linux && borrows(app)))?;
        self.name_as_listed(&mut app);
        self.for_anybody(&mut app);
        (!self.left_out(&app)).then_some(app)
    }

    /// One name for an app wherever it shows (its page, a search, the home page): the
    /// one the store's own list gives it, over its repository's or package's.
    fn name_as_listed(&self, app: &mut AppSummary) {
        if let Some(name) = self.index.name_of(&app.id) {
            app.name = name.to_string();
        }
    }

    /// Without a word of what is installed here, where that is not to be told
    /// (see [`Catalog::answer_anybody`]).
    fn for_anybody(&self, app: &mut AppSummary) {
        if self.for_anybody.load(std::sync::atomic::Ordering::Relaxed) {
            app.installed_version = None;
        }
    }

    /// Is it for older people than Family mode is set to, or does nobody say?
    pub(crate) fn not_for_this_age(&self, app: &AppSummary) -> bool {
        self.parental.too_old(app) || self.parental.nobody_vouches(app) || self.nobody_rates(app.id.source)
    }

    /// Refuses the page of what Family mode leaves out of every list. What is `installed`
    /// already is still found where nobody says for whom it is, or only its own words were
    /// read as being for adults (which can be a mistake): it would get no more updates.
    fn for_this_family(&self, app: &AppSummary, installed: bool) -> Result<()> {
        let by_its_words = app.id.source.is_forge()
            || app.id.source.is_a_kept_list()
            || matches!(app.id.source, SourceKind::Aur | SourceKind::AddOns | SourceKind::Extensions);
        let marked = app.adult || (app.restricted && !by_its_words) || self.parental.too_old(app);
        // (The AUR's packages are installed as any other of pacman's, by whichever program.)
        let here = || {
            installed
                || (app.id.source == SourceKind::Aur
                    && !self.for_anybody.load(std::sync::atomic::Ordering::Relaxed)
                    && self.package_on_device(&AppId::new(SourceKind::Pacman, &app.id.key)).is_some())
        };
        match self.left_out(app) && (marked || !here()) {
            true => Err(Error::Unsupported("This is not available while Family mode is on.".into())),
            false => Ok(()),
        }
    }

    /// Whether each of these may be told of to anybody, or to whoever Family mode is set
    /// for. Flathub's lists do not tell an app's age, so the page of each is asked for, all
    /// at once. For a few apps that are about to be shown, not for a whole search.
    pub fn vouched_for(&self, apps: &[AppSummary]) -> Vec<Vouched> {
        let vouched = |app: &AppSummary| {
            let mut app = app.clone();
            let source = self.sources.iter().find(|source| source.kind() == app.id.source);
            match source.map_or(Ok(None), |source| source.age_on_its_page(&app.id.key)) {
                Ok(Some((adult, min_age))) => {
                    app.adult |= adult;
                    app.min_age = app.min_age.max(min_age);
                }
                Ok(None) => {}
                Err(Error::NotFound(_)) => return Vouched::Gone,
                Err(_) => return Vouched::NotKnown,
            }
            if app.adult || self.left_out(&app) {
                return Vouched::No;
            }
            Vouched::Yes
        };
        std::thread::scope(|scope| {
            let asked: Vec<_> = apps.iter().map(|app| scope.spawn(move || vouched(app))).collect();
            asked.into_iter().map(|one| one.join().unwrap_or(Vouched::NotKnown)).collect()
        })
    }

    /// In Family mode, the ages of those apps whose store's lists do not tell them
    /// (Flathub's): each one's page is asked, so that a list leaves out what the page
    /// would refuse. To be called before a list is gone through with [`Self::left_out`]
    /// or the like. Costs nothing outside Family mode, and each app's page once in a run
    /// (the answers are kept on the device too, as every page is).
    pub(crate) fn look_up_ages(&self, apps: &mut [AppSummary]) {
        /// At once: a home page has about a hundred, and Flathub is one small service.
        const AT_ONCE: usize = 8;
        /// A page that did not answer is not asked for again right away: a search puts
        /// its list together anew at each source's answer.
        const AGAIN: std::time::Duration = std::time::Duration::from_secs(60);
        let asked = |id: &AppId| {
            let ages = self.ages.lock().unwrap();
            ages.get(id).is_some_and(|(when, said)| said.is_some() || when.elapsed() < AGAIN)
        };
        let open: Vec<(AppId, &Arc<dyn Source>)> = apps
            .iter()
            .filter_map(|app| Some((app.id.clone(), self.told_on_its_page(app)?)))
            .filter(|(id, _)| !asked(id))
            .collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..AT_ONCE.min(open.len()) {
                scope.spawn(|| {
                    while let Some((id, source)) = open.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        let said = source.age_on_its_page(&id.key).ok().map(|said| said.unwrap_or_default());
                        self.ages.lock().unwrap().insert(id.clone(), (std::time::Instant::now(), said));
                    }
                });
            }
        });
        self.note_ages(apps);
    }

    /// The same without asking anybody: by what is known already.
    fn note_ages(&self, apps: &mut [AppSummary]) {
        for app in apps {
            if self.told_on_its_page(app).is_none() {
                continue;
            }
            match self.ages.lock().unwrap().get(&app.id) {
                Some((_, Some((adult, age)))) => (app.adult, app.min_age) = (*adult, *age),
                // What cannot be vouched for is taken to be for adults where Family mode
                // goes by age, as with Steam's games (see `Steam::rated_among`).
                _ if self.parental.up_to_age.is_some() => app.min_age = Some(18),
                _ => {}
            }
        }
    }

    /// The source to ask for an app's age, where Family mode needs it and only the app's
    /// page tells.
    fn told_on_its_page(&self, app: &AppSummary) -> Option<&Arc<dyn Source>> {
        if !self.parental.family_mode || app.min_age.is_some() || app.adult {
            return None;
        }
        self.sources.iter().find(|source| source.kind() == app.id.source).filter(|source| source.lists_tell_no_age())
    }

    /// The app with what its page said of its age, where Family mode goes by that. `None`
    /// where the page has not been asked, or gave no answer.
    pub(crate) fn with_its_age(&self, app: &AppSummary) -> Option<AppSummary> {
        let said = |id: &AppId| self.ages.lock().unwrap().get(id).is_some_and(|(_, said)| said.is_some());
        if self.told_on_its_page(app).is_some() && !said(&app.id) {
            return None;
        }
        let mut one = [app.clone()];
        self.note_ages(&mut one);
        let [app] = one;
        Some(app)
    }

    /// In Family mode, learn the ages of the apps in [`Catalog::featured`], which itself asks
    /// nobody and leaves out what it knows no age of. `collections` does this too: a page
    /// that shows both is right once those have come.
    pub fn look_up_featured_ages(&self) {
        let mut apps: Vec<AppSummary> = self.picks(true).into_iter().flat_map(|row| row.apps).collect();
        self.look_up_ages(&mut apps);
    }

    /// A search's list without what Family mode leaves out. Gone through once more where
    /// apps kept on record were put in, which no source's answer had.
    pub(crate) fn for_this_family_only(&self, apps: &mut Vec<AppSummary>) {
        self.look_up_ages(apps);
        apps.retain(|app| !self.left_out(app));
    }

    /// Does Family mode leave this out?
    pub(crate) fn left_out(&self, app: &AppSummary) -> bool {
        ((app.adult || app.restricted) && self.parental.family_mode) || self.not_for_this_age(app)
    }

    pub fn details(&self, id: &AppId) -> Result<AppDetails> {
        self.details_for(id, None)
    }

    /// The same for something that is installed, by the version it is: what `release`
    /// then holds is never another program of the same project (see
    /// [`Catalog::pick_release_for`]). To be asked where an update is made.
    pub fn details_for(&self, id: &AppId, installed: Option<&str>) -> Result<AppDetails> {
        self.read_page(id, installed, installed.is_some(), id)
    }

    /// The same, told whether it is on the device: something of its project may be, though
    /// not this very id at a version that is known. And told the id that this very app is
    /// here by, which may be the project's own (see [`Catalog::details_here`]).
    fn read_page(&self, id: &AppId, installed: Option<&str>, on_device: bool, here_as: &AppId) -> Result<AppDetails> {
        // Something from another system's store, found because everything is shown:
        // its page says what it is and that it is not for this device.
        let elsewhere = self.sources.iter().find(|s| s.kind() == id.source).filter(|s| {
            // (A Linux with an Android but no Google Play in it: its page says why.)
            let no_play = id.source == SourceKind::GooglePlay && self.platform.why_no_google_play().is_some();
            let shown = self.show_everything && self.searched(s.as_ref());
            (shown || (no_play && !self.disabled.contains(&id.source))) && !s.available_on(&self.platform)
        });
        if let Some(source) = elsewhere {
            let mut summary = source.summary(&id.key)?;
            self.name_as_listed(&mut summary);
            self.for_this_family(&summary, on_device)?;
            summary.install_label = Some(NOT_HERE.to_string());
            summary.rating = summary.rating.or_else(|| self.rating_for(&summary.id));
            let reason = self.why_unavailable(id.source);
            return Ok(AppDetails {
                summary,
                release: None,
                unavailable_reason: Some(reason),
                versions: Vec::new(),
                history: Vec::new(),
                marks: source.marks(&id.key),
            });
        }
        let source = self.source(id.source)?;
        // "Not found" in a person's terms, not as the URL that was asked for.
        let named = |e: Error| match e {
            // (A store the person added says which one it is itself.)
            Error::NotFound(_) if !matches!(id.source, SourceKind::Own | SourceKind::FlatpakStore) => {
                let what = if id.source.is_forge() { "project" } else { "package" };
                Error::NotFound(format!("{} has no {what} called “{}”.", id.source.label(), id.key))
            }
            other => other,
        };
        // (Asked beside the rest: the page does not wait for one more answer in turn.)
        let (summary, makers) = std::thread::scope(|scope| {
            let makers = scope.spawn(|| self.makers(id));
            (source.summary(&id.key), makers.join().ok().flatten())
        });
        let mut summary = summary.map_err(named)?;
        self.name_as_listed(&mut summary);
        if let Some(makers) = &makers {
            makers.describe(&mut summary, |path| source.file_address(&id.key, path));
        }
        // Part of the system: no source here installed it, so none of them says it is here.
        if summary.installed_version.is_none() && self.is_built_in(&summary.id) {
            summary.installed_version = Some("installed".to_string());
        }
        self.for_anybody(&mut summary);
        self.for_this_family(&summary, on_device)?;
        let mut releases = source.releases(&id.key).map_err(named)?;
        if let Some(makers) = &makers {
            makers.place(&mut releases);
        }
        let came = self.came_as(here_as, installed.is_some());
        let (mut releases, (mut release, unavailable_reason)) =
            self.newest_among(source.as_ref(), id, releases, installed, &came).map_err(named)?;
        // (No fault of the game's makers, and none at all where it is here already.)
        let unavailable_reason = match id.source {
            SourceKind::Amazon => (!on_device).then(|| "Crumpet can no longer install this game.".to_string()),
            _ => unavailable_reason,
        };
        // A project of several apps, asked for as a whole (a pasted address, or an app
        // installed before each had a page): what is told of it is of the one that is
        // offered. One that is installed is known to be that one, and goes by its own id
        // from here on, as a renamed project does (`Library::follow_rename`).
        let picked = release.as_ref().map(|release| release.version.clone()).unwrap_or_default();
        if let Some(page) = self.pages_of(&summary.id, &releases).into_iter().find(|page| page.has(&picked)) {
            releases.retain(|release| page.has(&release.version));
            if installed.is_some() {
                summary = page.of(&summary);
            }
        }
        // (The reason is not that its files are for another system.)
        let unavailable_reason = match id.source {
            SourceKind::AddOns => unavailable_reason.map(|_| crate::source::addons::NOT_FROM_HERE.to_string()),
            SourceKind::Extensions => {
                unavailable_reason.map(|_| crate::source::extensions::NOT_FOR_THIS_DEVICE.to_string())
            }
            _ => unavailable_reason,
        };
        if let Some(r) = &release {
            summary.version = Some(r.version.clone());
            summary.install_label = r.options.first().map(|o| o.label());
            // Made for a TV (an Android TV build, a site in Crumpet Browser): a remote works it.
            // (Not a game in the cloud, which takes a controller there as anywhere.)
            if id.source != SourceKind::XboxCloud && r.options.first().is_some_and(|o| o.info.tv) {
                summary.controls.remote = true;
            }
        }
        // On an Android TV, the app's own manifest says whether it is for one (see
        // `crate::apk`). Asked where its details are read (its page, an update, an
        // install), never for a list, once a run, and for a few kilobytes of the file.
        let on_android_tv = self.platform.os == crate::platform::Os::Android
            && self.platform.form_factor == crate::platform::FormFactor::Tv;
        if let Some(offered) = release.as_ref().and_then(|r| r.options.first()).filter(|_| on_android_tv) {
            if offered.info.format == crate::asset::Format::Apk {
                let said = crate::apk::manifest_at(self.http.as_ref(), &offered.asset.url, offered.asset.size);
                summary.controls.join(said.map(|manifest| manifest.controls()).unwrap_or_default());
            }
        }
        // On the store's own list of what is made for a TV: the same as its tile says.
        if self.index.made_for_tv(&summary.id) {
            summary.controls.remote = true;
        }
        summary.downloads = downloads_of(&releases).or(summary.downloads);
        summary.rating = summary.rating.or_else(|| self.rating_for(&summary.id));
        // In the order the offered one is chosen by: the page's "newest" is the same one.
        // (Real versions before test builds, as there, unless the person asked for those:
        // the newest stable one is not "older" because a release candidate is out.)
        let mut versions: Vec<ResolvedRelease> = as_listed(&releases, self.include_prereleases)
            .into_iter()
            .map(|r| self.resolve_as(r, &came))
            .filter(|r| !r.options.is_empty())
            .collect();
        // What a person should know of it first (see `cautions`).
        crate::cautions::note(&mut summary, &self.platform);
        if let Some(finished) = crate::cautions::finished_of(&summary.id) {
            let ahead = source.summary(&finished.key).ok().and_then(|app| app.version);
            crate::cautions::behind(&mut summary, ahead.as_deref());
        }
        // Where that, or the game's anti-cheat, says it will hardly work here, the
        // file does not say beside it that most programs do.
        if crate::cautions::not_for_linux(&summary)
            || (self.anticheat && crate::anticheat::of(&summary.id, &summary.name, &self.platform).is_some())
        {
            for option in release.iter_mut().chain(&mut versions).flat_map(|r| &mut r.options) {
                if option.verdict.note.as_deref() == Some(crate::compat::VIA_PROTON) {
                    option.verdict.note = Some(crate::compat::VIA_PROTON_ONLY.to_string());
                }
            }
        }
        // Test builds come and go at their own pace: the pace is of real versions.
        let history: Vec<String> =
            releases.iter().filter(|r| !r.prerelease && !r.published.is_empty()).map(|r| r.published.clone()).collect();
        let marks = source.marks(&id.key);
        Ok(AppDetails { summary, release, unavailable_reason, versions, history, marks })
    }

    /// Tell the catalog which Android apps are on this Linux (see the installer's
    /// `teacake::here`), at the start and whenever the library changed. Such an app
    /// is updated to Android apps only, and its page says what it runs in. Of any other that
    /// is installed (see [`Catalog::details_for`] and [`Catalog::check_update`]), the updates
    /// are never Android apps: so one that is left out here gets none.
    pub fn know_android_here(&self, apps: Vec<AndroidHere>) {
        *self.android_here.write().unwrap() = apps;
    }

    /// Why an app that is here as `came` is not offered as a file of this kind, on a Linux: an
    /// Android app (`apk`), or anything else.
    fn kept_from(&self, came: &CameAs, apk: bool) -> Option<&'static str> {
        match (came, apk) {
            (CameAs::MadeForHere, true) => Some(crate::compat::HAVE_ANOTHER),
            (CameAs::Unknown, true) if !self.new_android_apps => Some(crate::compat::ANDROID_OFF),
            (CameAs::Android(_), false) => Some(crate::compat::HAVE_FOR_ANDROID),
            _ => None,
        }
    }

    /// The same, asked as an install begins: a page that was read before the app was installed,
    /// or removed, still offers what it did then. `installed` is that it is here now.
    pub fn kept_from_installing(
        &self,
        id: &AppId,
        installed: bool,
        format: crate::asset::Format,
    ) -> Option<&'static str> {
        self.platform.linux.as_ref()?;
        let androids = format == crate::asset::Format::Apk || id.source == SourceKind::GooglePlay;
        self.kept_from(&self.came_as(id, installed), androids)
    }

    /// What the app `id` came as, where it is here. (One that only the library has is
    /// neither: see [`AndroidHere::package`].)
    fn came_as(&self, id: &AppId, installed: bool) -> CameAs {
        let here = self.android_here.read().unwrap();
        // (By this very id: what is here under the project's own may be another of its apps.)
        let named = |app: &&AndroidHere| crate::model::same_app(&app.id, &id.to_string());
        match here.iter().filter(named).find(|app| !app.package.is_empty()) {
            Some(app) => CameAs::Android(app.clone()),
            // (These have nothing else, and go by Android's own name for it: the app may be
            // here from elsewhere.)
            None if matches!(id.source, SourceKind::FDroid | SourceKind::Repo) => {
                let package = id.key.rsplit('/').next().unwrap_or_default();
                here.iter().find(|app| app.package == package).cloned().map_or(CameAs::Unknown, CameAs::Android)
            }
            None if here.iter().any(|app| named(&app)) => CameAs::Unknown,
            None if installed => CameAs::MadeForHere,
            None => CameAs::Unknown,
        }
    }

    /// The releases of an app, and which of them is offered: where it is installed under
    /// the id of a project that publishes several, one of that app or none at all (see
    /// `several::whose`).
    fn newest_for(&self, source: &dyn Source, id: &AppId, installed: Option<&str>) -> Result<(Vec<Release>, Picked)> {
        let came = self.came_as(id, installed.is_some());
        self.newest_among(source, id, source.releases(&id.key)?, installed, &came)
    }

    /// The same, of releases that were fetched already.
    fn newest_among(
        &self,
        source: &dyn Source,
        id: &AppId,
        releases: Vec<Release>,
        installed: Option<&str>,
        came: &CameAs,
    ) -> Result<(Vec<Release>, Picked)> {
        // Of a source with nothing but updates, none is good news.
        if releases.is_empty() && id.source.only_updates() {
            return Ok((releases, (None, Some(NEWEST_HERE.to_string()))));
        }
        if releases.is_empty() && id.source.is_a_kept_list() {
            return Ok((releases, (None, Some(NOTHING_FOR_HERE.to_string()))));
        }
        let several = id.source.is_forge() && id.program().is_none();
        let Some(version) = installed.filter(|_| several) else {
            let picked = self.pick_as(&releases, installed, came);
            return Ok((releases, picked));
        };
        let picked = match crate::several::whose(&id.key, &releases, version) {
            crate::several::Whose::TheProjects => self.pick_as(&releases, installed, came),
            crate::several::Whose::Of(mine) => self.pick_among(&mine, came),
            crate::several::Whose::Nobodys => {
                // Asked for by its own word, a program is looked for further back.
                let word = crate::version::label(version);
                if id.source == SourceKind::GitHub && crate::several::valid_word(&word) {
                    match source.releases(&format!("{}#{word}", id.key)) {
                        // (Its files may be called like another's: told apart again.)
                        Ok(more) => {
                            let picked = match crate::several::whose(&id.key, &more, version) {
                                crate::several::Whose::TheProjects => self.pick_as(&more, installed, came),
                                crate::several::Whose::Of(mine) => self.pick_among(&mine, came),
                                crate::several::Whose::Nobodys => (None, Some(NOT_AMONG_THEM.to_string())),
                            };
                            return Ok((more, picked));
                        }
                        Err(Error::NotFound(_)) => {}
                        Err(e) => return Err(e),
                    }
                }
                (None, Some(NOT_AMONG_THEM.to_string()))
            }
        };
        Ok((releases, picked))
    }

    /// The page of `id` where the library has `here` of the same project (see
    /// `Library::of_project`): an app of a project that publishes several may be there
    /// under the project's own id, or be asked for by it. Beside the page, the id the
    /// library has this very app by, where that is another: its entry is to follow
    /// (`Library::follow_rename`), or the app would be installed a second time.
    pub fn details_here(&self, id: &AppId, here: &[(AppId, String)]) -> Result<(AppDetails, Option<AppId>)> {
        if let Some((_, version)) = here.iter().find(|(known, _)| known.same(id)) {
            return Ok((self.details_for(id, Some(version))?, None));
        }
        let of_it = |known: &AppId| {
            known.source == SourceKind::GitHub
                && id.source == known.source
                && known.project().eq_ignore_ascii_case(id.project())
        };
        let here: Vec<&(AppId, String)> = here.iter().filter(|(known, _)| of_it(known)).collect();
        if here.is_empty() {
            return Ok((self.details(id)?, None));
        }
        // (It may turn out to be the one that is here. One that is not is refused in Family
        // mode as ever, below.)
        let details = self.read_page(id, None, true, id)?;
        let another = |details: AppDetails| {
            self.for_this_family(&details.summary, false)?;
            Ok((details, None))
        };
        let source = self.source(id.source)?;
        if id.program().is_none() {
            // The project's address offers one of its apps. Where that one is here, its
            // own page is meant.
            let Some(offered) = details.release.as_ref().map(|release| release.version.clone()) else {
                return another(details);
            };
            for (known, version) in here {
                let mine = source.releases(&known.key);
                if mine.is_ok_and(|mine| mine.iter().any(|release| release.version == offered)) {
                    return Ok((self.details_for(known, Some(version))?, None));
                }
            }
            return another(details);
        }
        let releases = source.releases(&id.key)?;
        let programs = [releases.iter().collect::<Vec<_>>()];
        for (known, version) in here {
            let is_it = crate::several::of_installed(&programs, version).is_some();
            if is_it {
                return Ok((self.read_page(id, Some(version), true, known)?, Some(known.clone())));
            }
        }
        another(details)
    }

    /// Is there a newer release than `installed_version` with a file for this machine?
    /// One request per app, and a few more where its project publishes several.
    /// (Not to be asked of what nobody looks after here: see [`SourceKind::lists_nothing`].)
    pub fn check_update(&self, id: &AppId, installed_version: &str) -> UpdateStatus {
        // Nobody looks, so nobody says that it is up to date.
        if id.source.lists_nothing() {
            return UpdateStatus::Unknown(match id.source {
                SourceKind::Amazon => crate::source::theirs::NO_MORE_UPDATES.to_string(),
                _ => "nobody looks for updates of a website".to_string(), // (not shown)
            });
        }
        let source = match self.source(id.source) {
            Ok(source) => source,
            Err(e) => return UpdateStatus::Unknown(e.to_string()),
        };
        // (First: a store's list may be fetched anew by this.)
        let old = source.up_to_date(&id.key).err();
        let found = self.newest_for(source.as_ref(), id, Some(installed_version));
        // An app may be here only because its makers say which file is for what. (Asked
        // only where the names alone lead nowhere, or to a release that is not the newest:
        // a request for every app otherwise.)
        let found = match found {
            Ok((mut releases, picked)) if self.names_leave_open(&releases, &picked) => match self.ask_makers(id) {
                Ok(Some(makers)) => {
                    makers.place(&mut releases);
                    let came = self.came_as(id, true);
                    self.newest_among(source.as_ref(), id, releases, Some(installed_version), &came)
                }
                Ok(None) => Ok((releases, picked)),
                // (Something newer is there all the same, if not perhaps the newest.)
                Err(e) => match &picked {
                    (Some(release), None)
                        if crate::version::offers_newer(id.source, &release.version, installed_version) =>
                    {
                        Ok((releases, picked))
                    }
                    _ => Err(e),
                },
            },
            found => found,
        };
        let picked = match found {
            Ok((_, (None, Some(why)))) if why == NOT_AMONG_THEM => return UpdateStatus::Unknown(why),
            Ok((_, picked)) => picked,
            Err(e) => return UpdateStatus::Unknown(e.to_string()),
        };
        let newer =
            |release: &ResolvedRelease| crate::version::offers_newer(id.source, &release.version, installed_version);
        // The name of the store, where all there is to have is its page.
        let bought_at = |release: &ResolvedRelease| {
            let first = &release.options.first()?.asset;
            crate::source::live::buying_page(&first.url).map(|_| first.name.clone())
        };
        match picked {
            // What was bought, with nobody signed in to say so, or a store that did not
            // answer: the new version is the store's to hand out.
            (Some(release), None) if newer(&release) && bought_at(&release).is_some() => {
                let store = bought_at(&release).unwrap_or_default();
                UpdateStatus::Unknown(match old {
                    Some(why) => why.to_string(),
                    None => format!("{store} didn't say that you bought this app. Sign in there, or try again later."),
                })
            }
            // Epic says a version only of what the account owns. Signed out, there is none
            // to compare with, and nothing here to update the game with.
            (Some(release), None) if id.source == SourceKind::Epic && release.version == "latest" => {
                UpdateStatus::Unknown("Sign in to Epic to check this game for updates.".to_string())
            }
            // Nor itch.io.
            (Some(release), None) if id.source == SourceKind::Itch && release.version == "latest" => {
                UpdateStatus::Unknown("Sign in to itch.io to check this game for updates.".to_string())
            }
            (Some(release), None) if newer(&release) => {
                let label = release.options.first().map(|o| o.label()).unwrap_or_default();
                UpdateStatus::Available { version: release.version, label }
            }
            // Nothing newer in a list from before says nothing of now.
            _ => match old {
                Some(why) => UpdateStatus::Unknown(why.to_string()),
                None => UpdateStatus::UpToDate,
            },
        }
    }

    /// Could a word from an app's makers on what its files are for change which release is
    /// picked: none has a file for this device, or one newer than the pick has only files
    /// whose names do not say. (A name that says it is for another system is not one:
    /// only what a name leaves out is the makers' to add.)
    fn names_leave_open(&self, releases: &[Release], picked: &Picked) -> bool {
        let unclear = |release: &Release| {
            release.assets.iter().any(|asset| {
                let info = asset.info.clone().or_else(|| crate::asset::classify(&asset.name));
                info.is_some_and(|info| match info.os {
                    crate::asset::TargetOs::Unknown => true,
                    crate::asset::TargetOs::Known(os) => {
                        os == self.platform.os && info.arch == crate::asset::TargetArch::Unknown
                    }
                    crate::asset::TargetOs::Foreign(_) => false,
                })
            })
        };
        match picked {
            (_, Some(why)) => why != NOT_AMONG_THEM && releases.iter().any(unclear),
            (Some(pick), None) => releases
                .iter()
                .filter(|release| self.include_prereleases || !release.prerelease)
                .filter(|release| crate::version::is_newer(&release.version, &pick.version))
                .any(unclear),
            (None, None) => false,
        }
    }

    /// Check many apps at once, in parallel. The result is in the same order as `apps`.
    pub fn check_updates(&self, apps: &[(AppId, String)]) -> Vec<UpdateStatus> {
        // A few at a time: a library of hundreds would otherwise start hundreds of
        // threads and ask one store hundreds of things at once.
        let mut all = Vec::with_capacity(apps.len());
        for some in apps.chunks(8) {
            std::thread::scope(|scope| {
                let handles: Vec<_> =
                    some.iter().map(|(id, version)| scope.spawn(move || self.check_update(id, version))).collect();
                all.extend(handles.into_iter().map(|h| h.join().expect("update check panicked")));
            });
        }
        all
    }

    /// The same check, for the other parts of the catalog (see `similar`).
    pub(crate) fn check_here(&self, source: &dyn Source, app: AppSummary) -> Result<Option<AppSummary>> {
        self.check_one(source, app)
    }

    /// The same for a list that suggests one app of a project: where that publishes
    /// several, the one its releases put first here.
    fn check_one(&self, source: &dyn Source, app: AppSummary) -> Result<Option<AppSummary>> {
        Ok(self.check(source, app)?.into_iter().next())
    }

    /// Check one search hit against this machine. Nothing in the answer means "nothing for
    /// you here". A project that publishes several apps is each of those that has
    /// something (see `several`), the one it would offer as a single app first.
    fn check(&self, source: &dyn Source, app: AppSummary) -> Result<Vec<AppSummary>> {
        if (app.id.source.is_forge()
            || app.id.source.is_a_kept_list()
            || matches!(app.id.source, SourceKind::Aur | SourceKind::Repo))
            && crate::declined::declined(&app)
        {
            return Ok(Vec::new());
        }
        let releases = source.releases(&app.id.key)?;
        let pages = self.pages_of(&app.id, &releases);
        if pages.is_empty() {
            return Ok(self.checked(app, &releases).into_iter().collect());
        }
        let first = self.pick_release(&releases).0.map(|release| release.version).unwrap_or_default();
        let (first, others): (Vec<_>, Vec<_>) = pages.into_iter().partition(|page| page.has(&first));
        let allowed = |app: &AppSummary| !crate::declined::declined(app);
        let mine = |page: &crate::several::Page| -> Vec<Release> {
            releases.iter().filter(|release| page.has(&release.version)).cloned().collect()
        };
        let apps = first.iter().chain(&others).map(|page| (page.of(&app), mine(page)));
        Ok(apps.filter(|(app, _)| allowed(app)).filter_map(|(app, mine)| self.checked(app, &mine)).collect())
    }

    /// The apps a project publishes, where they are several and `id` names none of them.
    fn pages_of(&self, id: &AppId, releases: &[Release]) -> Vec<crate::several::Page> {
        match (id.source, id.program()) {
            (SourceKind::GitHub, None) => crate::several::pages(&id.key, releases),
            _ => Vec::new(),
        }
    }

    /// An app with what these releases of it have for this device, if anything.
    fn checked(&self, mut app: AppSummary, releases: &[Release]) -> Option<AppSummary> {
        match self.pick_release(releases) {
            (Some(r), None) => {
                app.downloads = downloads_of(releases).or(app.downloads);
                app.version = Some(r.version.clone());
                app.install_label = r.options.first().map(|o| o.label());
                Some(app)
            }
            // Nothing for this device, and everything is to be shown: said so.
            _ if self.show_everything => {
                app.install_label = Some(NOT_HERE.to_string());
                Some(app)
            }
            _ => None,
        }
    }

    /// Have each source that is searched get ready apart from any search (see
    /// `Source::warm_up`), all at once. Waits for the slowest of those that do it here:
    /// not for the thread that draws.
    pub fn warm_up(&self) {
        std::thread::scope(|scope| {
            for source in self.sources.iter().filter(|source| self.searched(source.as_ref())) {
                scope.spawn(|| source.warm_up());
            }
        });
    }

    /// Search every source. A search that describes a job without naming an app
    /// ("edit a pdf") is led by the apps kept on record for that job; one that
    /// finds nothing, with a known name a slip of the fingers away, is made again
    /// for that name.
    pub fn search(&self, query: &str) -> SearchOutcome {
        self.search_with(query, &|_| {})
    }

    /// The same, saying what has been found so far (to `partial`) each time one
    /// source answers while others have yet to, and before the last thing asked: whose
    /// project one on a code host is. The last word is what this returns.
    pub fn search_with(&self, query: &str, partial: &(dyn Fn(SearchOutcome) + Sync)) -> SearchOutcome {
        let (mut outcome, mut rest) = self.search_as_typed_with(query, partial);
        // Part of recommending what everyone knows, so it goes with that setting.
        let groups = crate::alike::groups();
        let job = crate::alike::for_task(groups, query)
            .filter(|_| self.essentials && crate::alike::named(groups, query).is_none());
        if let Some(group) = job {
            let sources = self.to_pick_from();
            let mut first: Vec<AppSummary> = Vec::new();
            for member in &group.members {
                // What a source said about it is kept, where one found it.
                let found = outcome.apps.iter().position(|app| member.is(&app.id)).map(|at| outcome.apps.remove(at));
                first.extend(found.or_else(|| member.here(&sources, &self.platform)));
            }
            if !first.is_empty() {
                outcome.about = Some(group.name.clone());
                outcome.apps.splice(0..0, first);
                self.for_this_family_only(&mut outcome.apps);
            }
        }
        // Nothing found, or nothing named like what was typed: a known name a slip of the
        // fingers away is looked for too.
        let letters =
            |text: &str| text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
        let typed = letters(query);
        // Only what can be installed here counts: an app shown for another device (a
        // GitHub project with no file for this one) is not what was looked for.
        let named_so = outcome
            .apps
            .iter()
            .any(|app| app.install_label.as_deref() != Some(NOT_HERE) && letters(&app.name).contains(&typed));
        // One store out of reach (GitHub's hourly limit, often) says nothing about the
        // spelling, so the search is still set right for the others. Only when none of
        // them answered is it not made again: it would fail the same way.
        if outcome.answered && !named_so && !typed.is_empty() {
            // The names known without asking anyone: what the store lists itself,
            // the apps it keeps together by kind, and its categories.
            let featured = self.picks(true);
            let listed = featured.iter().flat_map(|row| row.apps.iter().map(|app| app.name.as_str()));
            let kept = groups.iter().flat_map(|group| group.members.iter().map(|member| member.name.as_str()));
            let everyone = crate::essentials::all().iter().map(|app| app.name.as_str());
            // (Names of apps not on this device count too: "AIMP" is no slip for GIMP.)
            let on_play = crate::source::play::known_names().into_iter();
            let kinds = crate::categories::ALL.iter().map(|category| category.title);
            if let Some(meant) = crate::spelling::nearest(
                query,
                on_play
                    .chain(crate::spelling::NO_SLIP.iter().copied())
                    .chain(crate::absent::names())
                    .chain(listed)
                    .chain(kept)
                    .chain(everyone)
                    .chain(kinds),
            ) {
                let again = self.search_as_typed(&meant);
                if !again.apps.is_empty() {
                    if outcome.apps.is_empty() {
                        outcome = SearchOutcome { meant: Some(meant), ..again };
                    } else {
                        outcome.apps = meant_first(again.apps, std::mem::take(&mut outcome.apps));
                        outcome.meant = Some(meant);
                        outcome.meant_first = true;
                    }
                }
            }
        }
        // An app the list knows, asked for by more words than its name has ("arc browser"):
        // it is asked for by its name too before it is said not to be there.
        let by_name = crate::absent::to_ask_by_name(query).map(|name| self.search_as_typed_with(name, &|_| {}));
        let (named, more) = by_name.unwrap_or_default();
        rest.failed.extend(more.failed);
        rest.kept_back.extend(more.kept_back);
        let sources = self.available_sources();
        let asked = self.active_sources();
        let unheard: Vec<SourceKind> =
            sources.iter().filter(|kind| !asked.contains(kind) || rest.failed.contains(kind)).copied().collect();
        let here = crate::absent::Here {
            platform: &self.platform,
            sources: &sources,
            unheard: &unheard,
            named: &named.apps,
            kept_back: &rest.kept_back,
            family_mode: self.parental.family_mode,
            essentials: self.essentials,
        };
        outcome.absent = crate::absent::of(query, &outcome, &rest.left_out, &here);
        outcome
    }

    fn search_as_typed(&self, query: &str) -> SearchOutcome {
        self.search_as_typed_with(query, &|_| {}).0
    }

    /// The search as typed, saying what is known so far (to `partial`) each time a
    /// source answers while others have yet to: a slow or silent source no longer
    /// keeps the rest off the screen. With it come the names of what was found and has
    /// nothing for this device.
    fn search_as_typed_with(&self, query: &str, partial: &(dyn Fn(SearchOutcome) + Sync)) -> (SearchOutcome, Rest) {
        let query = query.trim();
        if query.is_empty() {
            return Default::default();
        }
        // Every source is asked at the same time, each answer gone through as it
        // comes; the list is always put together in the sources' own order, so it
        // comes out the same every time, whichever answered first.
        let sources: Vec<&Arc<dyn Source>> = self.sources.iter().filter(|s| self.searched(s.as_ref())).collect();
        let (said, heard) = std::sync::mpsc::channel::<(usize, Answer)>();
        std::thread::scope(|scope| {
            for (at, source) in sources.iter().enumerate() {
                let said = said.clone();
                scope.spawn(move || {
                    let _ = said.send((at, self.answer_of(source.as_ref(), query)));
                });
            }
            drop(said);
            let mut answers: Vec<Option<Answer>> = sources.iter().map(|_| None).collect();
            for (at, answer) in heard {
                answers[at] = Some(answer);
                if answers.iter().any(Option::is_none) {
                    partial(self.assemble(query, &answers));
                }
            }
            let mut outcome = self.assemble(query, &answers);
            // (What was found is shown while the last of it is asked for.)
            if !self.unnamed(&outcome.apps).is_empty() {
                partial(outcome.clone());
                self.ask_whose(&mut outcome.apps);
            }
            let mut rest = Rest::default();
            for answer in answers.into_iter().flatten() {
                rest.failed.extend((!answer.in_full || answer.error.is_some()).then_some(answer.kind));
                rest.left_out.extend(answer.left_out);
                rest.kept_back.extend(answer.hits.into_iter().filter(|app| self.left_out(app)));
            }
            (outcome, rest)
        })
    }

    /// The catalogs' entries among these that a code host's project here could be the
    /// project of, by their names, where the hits do not say: the likeliest few, by
    /// their place in the list.
    fn unnamed(&self, apps: &[AppSummary]) -> Vec<usize> {
        // Each is a request or two more for a search, beside the dozens it makes.
        const MOST: usize = 4;
        let projects: Vec<&AppSummary> = apps.iter().filter(|app| app.id.source.is_forge()).collect();
        let says = |app: &AppSummary| {
            matches!(app.id.source, SourceKind::Flathub | SourceKind::Winget | SourceKind::FDroid | SourceKind::Repo)
        };
        let open = |app: &AppSummary, project: &AppSummary| {
            crate::merge::alike_in_name(app, project) && !crate::merge::same_app(app, project)
        };
        let mut asked: Vec<usize> = (0..apps.len())
            .filter(|at| says(&apps[*at]) && projects.iter().any(|project| open(&apps[*at], project)))
            .collect();
        // Those that share a whole name with one of them before those that only
        // sound like it.
        asked.sort_by_key(|at| !projects.iter().any(|project| crate::merge::share_a_name(&apps[*at], project)));
        asked.truncate(MOST);
        asked
    }

    /// Ask those entries which addresses they name, all at once, so that a project on
    /// a code host is put with the app whose entry names it and with no other (see
    /// `merge::same_project`).
    fn ask_whose(&self, apps: &mut [AppSummary]) {
        let asked = self.unnamed(apps);
        let said: Vec<(usize, Vec<String>)> = std::thread::scope(|scope| {
            let asked: Vec<_> = asked
                .into_iter()
                .map(|at| (at, &apps[at].id))
                .filter_map(|(at, id)| Some((at, id, self.source(id.source).ok()?)))
                .map(|(at, id, source)| scope.spawn(move || (at, source.addresses(&id.key))))
                .collect();
            asked.into_iter().filter_map(|asked| asked.join().ok()).collect()
        });
        for (at, urls) in said {
            apps[at].links.extend(urls.into_iter().map(|url| (crate::merge::NAMED, url)));
        }
    }

    /// One source's answer to a search: its hits, each checked against this device
    /// where the source's hits are not final, how many did not fit, and what went
    /// wrong, if anything.
    fn answer_of(&self, source: &dyn Source, query: &str) -> Answer {
        let kind = source.kind();
        let (hits, in_full) = match source.search_without(query, self.check_limit, &self.disabled) {
            Ok(said) => said,
            Err(e) => {
                return Answer {
                    kind,
                    hits: Vec::new(),
                    hidden: 0,
                    left_out: Vec::new(),
                    in_full: false,
                    error: Some(e),
                }
            }
        };
        // Where anyone can publish, what says of itself that it gets round a licence
        // or a check of ownership is not listed (see `declined`), and not counted.
        // (A repository in F-Droid's format holds whatever its keeper puts in it.)
        let open_to_all = kind.is_forge()
            || kind.is_a_kept_list()
            || matches!(kind, SourceKind::Aur | SourceKind::Repo | SourceKind::AddOns | SourceKind::Extensions);
        let hits: Vec<AppSummary> =
            hits.into_iter().filter(|app| !(open_to_all && crate::declined::declined(app))).collect();
        // winget lists a build for ARM processors beside the usual one, and says so only
        // in its id. An ordinary PC cannot run it.
        let arm = self.platform.arch == crate::platform::Arch::Aarch64;
        let (mut hits, for_arm): (Vec<AppSummary>, Vec<AppSummary>) =
            hits.into_iter().partition(|app| arm || self.show_everything || !crate::merge::for_arm_only(&app.id));
        let not_here = for_arm.len();
        let mut left_out: Vec<String> = for_arm.into_iter().map(|app| app.name).collect();
        // Another system's store: everything it has is for that system.
        let here = source.available_on(&self.platform);
        if let Some(label) = source.search_hits_are_final().or((!here).then_some(NOT_HERE)) {
            let label = if here { label } else { NOT_HERE };
            // (Steam cuts its own, and then puts the games of its add-ons among them: those
            // don't push another hit off the list.)
            if kind != SourceKind::Steam {
                hits.truncate(self.check_limit);
            }
            if matches!(kind, SourceKind::AddOns | SourceKind::Extensions) {
                hits = self.with_their_games(kind, hits);
            }
            let finished = hits.into_iter().map(|mut app| {
                // (A game that an add-on is for says how it is had at its own store.)
                if app.id.source == kind || app.install_label.is_none() {
                    app.install_label = Some(label.to_string());
                }
                app
            });
            let mut hits = self.with_cautions(finished.collect());
            self.look_up_ages(&mut hits);
            return Answer { kind, hits, hidden: not_here, left_out, in_full, error: None };
        }
        // Each hit is checked in parallel: one request each, bounded by check_limit,
        // and for GitHub without signing in by less: its allowance is sixty an
        // hour, and a search should not spend a tenth of it.
        let limit = match (kind, self.github_signed_in) {
            (SourceKind::GitHub, false) => self.check_limit.min(5),
            // (Its apps are projects on GitHub, nearly all: the same allowance.)
            (SourceKind::AppImageHub, false) => self.check_limit.min(3),
            _ => self.check_limit,
        };
        // What is wrong with a recipe for something else is not worth a word: a search
        // for "opera" said that Linux Mint's recipe needs mending.
        let meant: Vec<bool> =
            hits.iter().map(|app| kind != SourceKind::Recipe || crate::rank::holds(query, app)).collect();
        let names: Vec<String> = hits.iter().map(|app| app.name.clone()).collect();
        left_out.extend(names.iter().skip(limit).cloned());
        let checked: Vec<Result<Vec<AppSummary>>> = std::thread::scope(|scope| {
            let handles: Vec<_> =
                hits.into_iter().take(limit).map(|app| scope.spawn(move || self.check(source, app))).collect();
            handles.into_iter().map(|h| h.join().expect("check thread panicked")).collect()
        });
        let mut answer = Answer { kind, hits: Vec::new(), hidden: not_here, left_out, in_full, error: None };
        for ((result, meant), name) in checked.into_iter().zip(meant).zip(names) {
            match result {
                Err(_) if !meant => {}
                // A list somebody keeps still has a project that is gone since: nothing to
                // offer of that one, and no fault of the search. (AppImageHub's whole
                // search was said to have failed for one such, looking for "inter".)
                Err(Error::NotFound(_)) if kind.is_a_kept_list() => {
                    answer.hidden += 1;
                    answer.left_out.push(name);
                }
                Ok(apps) if apps.is_empty() => {
                    answer.hidden += 1;
                    answer.left_out.push(name);
                }
                Ok(apps) => answer.hits.extend(apps),
                // A repository without releases answers 404-free with [], so errors
                // here are real (rate limit, network). Reported once per source.
                Err(e) => answer.error = answer.error.or(Some(e)),
            }
        }
        answer.hits = self.with_cautions(answer.hits);
        self.look_up_ages(&mut answer.hits);
        answer
    }

    /// One source's hits, each saying what a person should know of it first (see
    /// `cautions`): a test version is held against the finished one among them.
    fn with_cautions(&self, mut hits: Vec<AppSummary>) -> Vec<AppSummary> {
        let versions: Vec<(AppId, Option<String>)> =
            hits.iter().map(|app| (app.id.clone(), app.version.clone())).collect();
        for app in &mut hits {
            crate::cautions::note(app, &self.platform);
            let finished = crate::cautions::finished_of(&app.id);
            let ahead = finished.and_then(|id| versions.iter().find(|(known, _)| *known == id));
            crate::cautions::behind(app, ahead.and_then(|(_, version)| version.as_deref()));
            crate::cautions::older_line(app, &versions);
        }
        hits
    }

    /// The sources' answers so far as one list, ranked.
    fn assemble(&self, query: &str, answers: &[Option<Answer>]) -> SearchOutcome {
        let mut outcome = SearchOutcome::default();
        let failed: Vec<(SourceKind, &Error)> =
            answers.iter().flatten().filter_map(|answer| Some((answer.kind, answer.error.as_ref()?))).collect();
        outcome.errors = reported(&failed);
        let mut per_source: Vec<Vec<AppSummary>> = Vec::new();
        for answer in answers.iter().flatten() {
            outcome.answered |= answer.error.is_none() || !answer.hits.is_empty();
            outcome.hidden += answer.hidden;
            per_source.push(answer.hits.clone());
        }
        per_source.iter_mut().flatten().for_each(|app| self.for_anybody(app));
        crate::addons::make_way_for_apps(query, &mut per_source);
        // One list, best match first: how close the name is, how many people use it,
        // and what else is known. See `rank`.
        let featured: Vec<AppId> = self.picks(true).into_iter().flat_map(|s| s.apps).map(|a| a.id).collect();
        // Apps kept on record as ways to use the service that was named.
        let family = crate::related::family_named(crate::related::families(), query);
        let tests = self.own_tests.then(crate::tested::known);
        let now = crate::library::now_unix();
        let mut hits = Vec::new();
        for list in per_source {
            let of = list.len();
            for (position, mut app) in list.into_iter().enumerate() {
                // (A game its own store found, and that an add-on brought along too.)
                if hits.iter().any(|(known, _): &(AppSummary, _)| known.id == app.id) {
                    continue;
                }
                app.rating = app.rating.or_else(|| self.rating_for(&app.id));
                self.name_as_listed(&mut app);
                let related =
                    family.is_some_and(|f| f.members.iter().any(|m| m.id.eq_ignore_ascii_case(&app.id.to_string())));
                let essential = self.essentials && crate::essentials::is_essential(&app.id, &self.platform);
                // A Windows build on Linux, unless it is the way to use the service here
                // (Battle.net, which Blizzard makes for Windows only).
                let foreign =
                    self.platform.os == crate::platform::Os::Linux && borrows(&app) && !way_through_proton(&app.id);
                let featured = featured.contains(&app.id);
                // On a TV, what is made for one comes before the phone's of that name,
                // and a phone's app (made for a touch screen) stands back as a Windows
                // build does on Linux; so does what its makers say needs a mouse.
                // What nothing is known of keeps its place.
                let on_handheld = self.platform.handheld;
                let on_tv = self.platform.form_factor == crate::platform::FormFactor::Tv && !on_handheld;
                let on_phone = self.platform.form_factor == crate::platform::FormFactor::Mobile;
                let fit = if on_tv { Some(app.fit_for_tv()) } else { None };
                let made_for_tv = fit == Some(crate::model::Fit::TvReady);
                let foreign = foreign || matches!(fit, Some(crate::model::Fit::Phone) | Some(crate::model::Fit::Desk));
                // On a phone, likewise: what is made for one, or works well on one, a
                // little ahead; what its makers say needs a desk stands back.
                let phone_fit = if on_phone { app.fit(crate::platform::FormFactor::Mobile) } else { None };
                let made_for_phone =
                    matches!(phone_fit, Some(crate::model::Fit::Phone) | Some(crate::model::Fit::WorksOnPhones));
                let foreign = foreign || phone_fit == Some(crate::model::Fit::Desk);
                // On a gaming handheld, what works with its controls; what needs a
                // mouse, or Valve lists as unsupported there, stands back.
                let handheld_fit = if on_handheld { app.fit_here(&self.platform) } else { None };
                let made_for_phone = made_for_phone || handheld_fit == Some(crate::model::Fit::WorksOnHandhelds);
                let foreign = foreign
                    || matches!(handheld_fit, Some(crate::model::Fit::Desk) | Some(crate::model::Fit::DeckUnsupported));
                let mark =
                    tests.as_ref().and_then(|tests| tests.mark(&app.id, app.version.as_deref(), &self.platform, now));
                let context = crate::rank::Context {
                    position,
                    of,
                    featured,
                    related,
                    essential,
                    foreign,
                    made_for_tv,
                    made_for_phone,
                    tested: matches!(mark, Some(crate::tested::Mark::Tested(_))),
                    failed_here: mark == Some(crate::tested::Mark::Failed),
                };
                hits.push((app, context));
            }
        }
        // Family mode: nothing for adults, and no word that anything was left out.
        hits.retain(|(app, _)| !self.left_out(app));
        let mut apps = crate::rank::sort(query, hits);
        // A service named outright ("plex"): every way of using it that is kept on
        // record comes first, in the order the ranking gave them, ahead of projects
        // that merely share the name.
        if let Some(family) = family {
            let member =
                |app: &AppSummary| family.members.iter().any(|m| m.id.eq_ignore_ascii_case(&app.id.to_string()));
            let (mut first, rest): (Vec<AppSummary>, Vec<AppSummary>) = apps.into_iter().partition(member);
            // Among them, the one this kind of device should be offered leads: on a
            // TV the service's own TV app, then its website.
            let here = family
                .here(&crate::essentials::to_pick_from(&self.available_sources(), &self.platform), &self.platform);
            // By how each stands as a way of using the service; equals keep the
            // order the ranking gave them.
            let place = |app: &AppSummary| {
                here.iter()
                    .find(|m| m.id.eq_ignore_ascii_case(&app.id.to_string()))
                    .map(|m| family.standing(m, &self.platform))
                    .unwrap_or((u8::MAX, true, usize::MAX))
            };
            // On a computer or a phone, the service's own app for it, then its
            // website, then others' apps (see `related::Member`): searching "epic
            // games" on Linux finds Epic's own launcher first, not a launcher of
            // someone else's that more people happen to have starred.
            first.sort_by_key(place);
            apps = first.into_iter().chain(rest).collect();
        }
        // What is called exactly what was typed comes before everything else, whatever
        // more people use. (A TV goes by what is made for it, above; a service's own
        // ways of using it were put first already: Plex's app before plex.tv.)
        let linux = self.platform.os == crate::platform::Os::Linux;
        let borrowed = |app: &AppSummary| linux && borrows(app);
        let on_tv = self.platform.form_factor == crate::platform::FormFactor::Tv;
        let alike = crate::alike::named(crate::alike::groups(), query).filter(|_| self.essentials);
        let first = match family {
            Some(family) => {
                let member =
                    |app: &&AppSummary| family.members.iter().any(|m| m.id.eq_ignore_ascii_case(&app.id.to_string()));
                apps.iter().take_while(member).count()
            }
            None if on_tv => 0,
            None => crate::rank::named_first(query, &mut apps, alike.is_some(), &borrowed),
        };
        // An app of a kind named outright ("chrome"): the others of its kind that are
        // kept on record follow it, because their names would not have brought them
        // up (Chromium, Brave). Part of recommending what everyone knows, so it goes
        // with that setting.
        if let Some(crate::alike::Named { group, at, stands_in }) = alike {
            let sources = self.to_pick_from();
            // Standing in for a program not on the list, one made for this system
            // before one that is not: Flameshot for "greenshot" on Linux, not ShareX.
            let made_here = |member: &crate::alike::Member| {
                member.here(&sources, &self.platform).is_some_and(|app| !borrowed(&app) || way_through_proton(&app.id))
            };
            let at = match stands_in && !made_here(&group.members[at]) {
                true => group.members.iter().position(made_here).unwrap_or(at),
                false => at,
            };
            // One not to be had here gives way to the one that does its work here:
            // KeePassDX for "keepass" on a phone, where KeePass itself does not run.
            let to_be_had = |member: &crate::alike::Member| member.here(&sources, &self.platform).is_some();
            let instead = |member: &crate::alike::Member| {
                member.stands_in.iter().any(|name| name.eq_ignore_ascii_case(&group.members[at].name))
                    && to_be_had(member)
            };
            let at = match to_be_had(&group.members[at]) {
                true => at,
                false => group.members.iter().position(instead).unwrap_or(at),
            };
            let named = &group.members[at];
            // The one that was named leads the others, and leads the list: "epic" is
            // Epic's launcher before any project that happens to be called that. No
            // source may have found it, when it was named by another word ("media
            // center" for Kodi): it is put in. Where it stands in for a program not on
            // the list ("photoshop"), that program is first, if any source has it.
            // (On Linux its Windows build only where nothing else is there: figma.com
            // before Figma for Windows.)
            let is_it = |app: &AppSummary| named.is(&app.id);
            let found = apps.iter().position(|app| is_it(app) && !borrowed(app));
            let after = match found.or_else(|| apps.iter().position(is_it)) {
                Some(found) if stands_in => {
                    let app = apps.remove(found);
                    let place = if found < first { first - 1 } else { first };
                    apps.insert(place, app);
                    place + 1
                }
                Some(found) if family.is_some() => found + 1,
                Some(found) => {
                    let app = apps.remove(found);
                    apps.insert(0, app);
                    first.max(1)
                }
                None => {
                    let known = named.here(&sources, &self.platform).filter(|app| first == 0 || !borrowed(app));
                    let place = if stands_in { first } else { 0 };
                    let put_in = known.is_some() as usize;
                    apps.splice(place..place, known);
                    first + put_in
                }
            };
            // (On Linux, not the Windows builds of the others: "bottles" on Arch was
            // nine Windows launchers through Proton before Bottles itself.)
            let rest = apps.split_off(after);
            let (mut others, mut left) = (Vec::new(), rest);
            for member in group.members.iter().enumerate().filter(|(i, _)| *i != at).map(|(_, member)| member) {
                if apps.iter().any(|app| member.is(&app.id)) {
                    continue;
                }
                // What a source said about it is kept, where one found it.
                let found = left.iter().position(|app| member.is(&app.id)).map(|i| left.remove(i));
                let other = found.or_else(|| member.here(&sources, &self.platform));
                others.extend(other.filter(|app| !borrowed(app)));
            }
            apps.extend(others.into_iter().chain(left));
        }
        // A Windows program that cannot do its job on Linux, after what can: the others
        // of its kind, and what is made for Linux and bears its name ("onedrive" is in
        // onedrive-abraunegg). It stays where it is where nothing does. So with a copy
        // someone else put up, on any system.
        let stands_back =
            |app: &AppSummary| (linux && crate::cautions::not_for_linux(app)) || crate::cautions::is_a_copy(app);
        if apps.first().is_some_and(stands_back) {
            let of_its_kind = |app: &AppSummary| {
                alike.is_some_and(|named| named.group.members.iter().any(|member| member.is(&app.id)))
                    || crate::rank::holds(query, app)
            };
            let does_it = |app: &AppSummary| {
                !borrowed(app) && app.warning.is_none() && !crate::merge::is_shop_game(app) && of_its_kind(app)
            };
            if let Some(last) = apps.iter().take(8).rposition(does_it) {
                let after = apps.split_off(last + 1);
                let (mut ahead, behind): (Vec<AppSummary>, Vec<AppSummary>) =
                    apps.into_iter().partition(|app| !stands_back(app));
                // (By its very name first: OneDrive's website, then Dropbox.)
                ahead.sort_by_key(|app| !(does_it(app) && crate::rank::is_named(query, app)));
                ahead.extend(behind);
                ahead.extend(after);
                apps = ahead;
            }
        }
        // The makers' own app for this system before their website, and that before their
        // Windows build on Linux: itch.io's app was only another source of itch.io, the
        // site. (A TV goes by what is made for it.)
        if !on_tv {
            sites_beside_their_apps(&mut apps, linux);
        }
        crate::servers::beside_their_apps(&mut apps);
        self.for_this_family_only(&mut apps);
        // On a TV a Windows program comes after everything made for this system: it is set
        // up with a mouse, and few on a sofa have one. Unless it is what was typed, or the
        // way to use a service here.
        let sofa = on_tv && !self.platform.handheld;
        let for_a_desk = |app: &AppSummary| {
            // (Also by another of its names: "ghub" is Logitech G HUB.)
            let by_name = crate::rank::is_named(query, app)
                || alike.is_some_and(|named| !named.stands_in && named.group.members[named.at].is(&app.id));
            // (Not an Android game: those a TV lists are made for one.)
            let windows_build = linux && app.id.source == SourceKind::Winget;
            sofa && windows_build && !way_through_proton(&app.id) && !by_name
        };
        // What does not run here comes after everything that does.
        apps.sort_by_key(|app| (app.install_label.as_deref() == Some(NOT_HERE), for_a_desk(app)));
        // And last of all an add-on goes straight under its game.
        let placed = crate::addons::under_their_games(query, apps, |app| vec![app]);
        outcome.apps = placed.into_iter().map(|(app, _)| app).collect();
        outcome
    }
}

/// What was meant, then what the words typed found that it did not: each once.
fn meant_first(meant: Vec<AppSummary>, found: Vec<AppSummary>) -> Vec<AppSummary> {
    let mut apps = meant;
    for app in found {
        if !apps.iter().any(|known| known.id == app.id) {
            apps.push(app);
        }
    }
    apps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::Format;
    use crate::compat::Level;

    impl Catalog {
        /// A catalog of Crumpet OS alone (see `crumpet_os`'s tests).
        pub(crate) fn of_crumpet_os(
            platform: Platform,
            http: Arc<dyn Http>,
            offer: Arc<crate::crumpet_os::Offer>,
        ) -> Catalog {
            let recipes = crate::source::recipes::Recipes::new(http.clone()).without_bundled();
            let sources: Vec<Arc<dyn Source>> = vec![Arc::new(recipes.with_crumpet_os(Some(offer.clone())))];
            let catalog = Catalog::with_sources(platform, http, sources, Index::default());
            Catalog { crumpet_os: Some(offer), ..catalog }
        }

        /// A catalog of itch.io alone (see `source::itch`'s tests).
        pub(crate) fn of_itch(http: Arc<dyn Http>, platform: Platform) -> Catalog {
            let source = crate::source::itch::Itch::new(http.clone(), &platform);
            let mut catalog = Catalog::with_sources(platform, http, Vec::new(), Index::default());
            catalog.sources.push(Arc::new(source.for_account(catalog.itch.clone())));
            catalog
        }
    }

    /// A source that answers a search after a while, with one app whose hits are
    /// final (a web app needs no further look).
    struct Slow(SourceKind, &'static str, std::time::Duration);
    impl Source for Slow {
        fn kind(&self) -> SourceKind {
            self.0
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            std::thread::sleep(self.2);
            Ok(vec![AppSummary::new(AppId::new(self.0, self.1.to_string()), self.1)])
        }
        fn search_hits_are_final(&self) -> Option<&'static str> {
            Some("Web app")
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, key: &str) -> Result<Vec<Release>> {
            Err(Error::NotFound(key.to_string()))
        }
    }

    #[test]
    fn a_search_counts_our_own_tests_unless_they_are_switched_off() {
        let device = "linux-x64-fedora";
        let mut catalog = demo(device);
        let use_test = |app: &str, version: &str, result: &str| {
            let date = crate::model::date_from_unix(crate::library::now_unix() as i64);
            let list = serde_json::json!({ "format": 2, "tests": [{
                "format": 1, "id": crate::tested::Test::id_for(&date, app, device), "app": app,
                "name": "Made up", "version": version, "device": device, "system": "Fedora 43",
                "machine": "virtual", "by": "ai", "date": date, "result": result, "notes": "Made up.",
            }] });
            let known = crate::tested::Known::parse(&list.to_string()).unwrap();
            crate::tested::tests::FOR_THIS_TEST.set(Some(std::sync::Arc::new(known)));
        };
        let first = |catalog: &Catalog| catalog.search("notes").apps[0].clone();
        let (drift, quillpad) = ("github:driftnotes/drift", "flathub:io.quillpad.Quillpad");
        let before = first(&catalog);
        assert_eq!(before.id.to_string(), drift);

        // A close second that Crumpet's testers tried on this system goes first.
        use_test(quillpad, "1", "works");
        assert_eq!(first(&catalog).id.to_string(), quillpad);
        // And the first no longer is, where the version it has did not work.
        let version = before.version.expect("the made-up project's search says its version");
        use_test(drift, &version, "fails");
        assert_ne!(first(&catalog).id.to_string(), drift);
        use_test(drift, "0.0.1", "fails");
        assert_eq!(first(&catalog).id.to_string(), drift);

        use_test(quillpad, "1", "works");
        catalog.own_tests = false;
        assert_eq!(first(&catalog).id.to_string(), drift);
    }

    /// Neither Amazon nor Xbox's cloud is a source any more. What the person has from them
    /// keeps its page, and nothing is said to be missing or to be had there.
    #[test]
    fn what_the_person_has_from_a_place_that_is_no_source_any_more_keeps_its_page() {
        let mut catalog = demo("linux-tv");
        let here: Vec<crate::library::InstalledApp> = serde_json::from_value(serde_json::json!([
            { "id": "amazon:tide-1", "name": "Tidewater", "version": "latest" },
            { "id": "flathub:org.example.Boats", "name": "Boats", "version": "1" },
        ]))
        .unwrap();
        let marked: Vec<crate::library::Favourite> =
            serde_json::from_value(serde_json::json!([{ "id": "xcloud:9AAAAAAAAAA1", "name": "Copper Tides" }]))
                .unwrap();
        let (tide, copper) = (id("amazon:tide-1"), id("xcloud:9AAAAAAAAAA1"));
        assert!(catalog.details(&tide).is_err() && catalog.details(&copper).is_err(), "nothing is known of them yet");
        catalog.set_theirs(&here, &marked);

        let page = catalog.details_for(&tide, Some("latest")).unwrap();
        assert_eq!((page.summary.name.as_str(), page.release.is_none()), ("Tidewater", true));
        assert_eq!(page.unavailable_reason, None, "it is here, and is started from its page");
        // Amazon's own app knows nothing of a game that Crumpet installed.
        let no_more = "Crumpet no longer updates this game.";
        assert_eq!(catalog.about(&tide).unwrap().unwrap(), no_more);
        let facts = crate::safety::of_app(&page.summary, None, catalog.safety(&tide), "Linux");
        let of = |about| facts.iter().find(|fact| fact.about == about).unwrap();
        use crate::safety::{About, Mark};
        assert_eq!((of(About::Updates).mark, of(About::Updates).text.as_str()), (Mark::Note, no_more));
        assert_eq!((of(About::Download).mark, facts.len()), (Mark::Note, 5), "nobody checks a download here");
        // Nobody looks, so it is not up to date either.
        assert!(matches!(catalog.check_update(&tide, "latest"), UpdateStatus::Unknown(why) if why == no_more));
        assert!(here[0].without_updates() && !here[1].without_updates());
        assert_eq!((here[0].version_to_show(), here[1].version_to_show()), ("", "1"));
        // Opened as one that is not here.
        let not_here = catalog.details(&tide).unwrap().unavailable_reason.unwrap();
        assert_eq!(not_here, "Crumpet can no longer install this game.");

        let page = catalog.details(&copper).unwrap();
        assert_eq!(page.summary.homepage, "https://www.xbox.com/play/games/copper-tides/9AAAAAAAAAA1");
        assert!(page.release.unwrap().options[0].info.tv, "it opens in the TV's own browser");
        assert_eq!(page.summary.fit_for_tv(), crate::model::Fit::TvWorkable, "most take a controller");
        assert!(matches!(catalog.check_update(&copper, "web"), UpdateStatus::Unknown(_)));

        // No source to switch off, to search or to browse; its page is there all the same.
        for kind in [SourceKind::Amazon, SourceKind::XboxCloud] {
            assert!(!catalog.available_sources().contains(&kind) && !catalog.active_sources().contains(&kind));
        }
        catalog.disabled = vec![SourceKind::Amazon, SourceKind::XboxCloud];
        assert!(catalog.details(&copper).is_ok() && catalog.details_for(&tide, Some("latest")).is_ok());
        assert!(!catalog.search("copper tides").apps.iter().any(|app| app.id == copper));
        // Removed a moment ago: the page it was removed on can still be read.
        catalog.set_theirs(&here, &[]);
        assert!(catalog.details(&copper).is_ok());
        // Family mode with an age: what is installed stays, what is only marked does not.
        catalog.set_parental(crate::parental::Policy { family_mode: true, adult_on_home: false, up_to_age: Some(12) });
        assert!(catalog.details_for(&tide, Some("latest")).is_ok() && catalog.details(&copper).is_err());
        // Nobody updates what is not here.
        catalog.set_theirs(&[], &[]);
        assert!(catalog.about(&tide).unwrap().is_none() && catalog.safety(&tide).is_empty());
    }

    /// The library says that a game is for adults, and its page has nothing else to go by.
    #[test]
    fn a_game_for_adults_from_a_place_that_is_no_source_any_more_is_not_opened_in_family_mode() {
        let mut catalog = demo("linux-x64-arch");
        let here: Vec<crate::library::InstalledApp> = serde_json::from_value(serde_json::json!([
            { "id": "amazon:tide-1", "name": "Tidewater", "version": "latest", "adult": true },
            { "id": "amazon:reef-2", "name": "Reef", "version": "latest" },
        ]))
        .unwrap();
        let marked: Vec<crate::library::Favourite> =
            serde_json::from_value(serde_json::json!([{ "id": "amazon:tide-1", "name": "Tidewater" }])).unwrap();
        catalog.set_theirs(&here, &marked);
        let (tide, reef) = (id("amazon:tide-1"), id("amazon:reef-2"));
        assert!(catalog.details_for(&tide, Some("latest")).unwrap().summary.adult);
        catalog.set_parental(crate::parental::Policy { family_mode: true, adult_on_home: false, up_to_age: None });
        assert!(catalog.details_for(&tide, Some("latest")).is_err());
        assert!(catalog.details_for(&reef, Some("latest")).is_ok());
        // Removed, and still marked.
        catalog.set_theirs(&[], &marked);
        assert!(catalog.details(&tide).is_err() && catalog.details(&reef).is_ok());
    }

    /// The same once the app was closed: only what was saved can say it then.
    #[test]
    fn a_marked_game_for_adults_is_still_known_as_one_after_a_restart() {
        use crate::library::{Favourite, Library};
        let mut library: Library = serde_json::from_value(serde_json::json!({
            "library": [
                { "id": "amazon:tide-1", "name": "Tidewater", "version": "latest", "adult": true },
                { "id": "amazon:reef-2", "name": "Reef", "version": "latest" },
            ],
            // (As an earlier version marked them, and one of them spelt another way.)
            "favourites": [{ "id": "amazon:TIDE-1", "name": "Tidewater" }, { "id": "amazon:reef-2", "name": "Reef" }],
        }))
        .unwrap();
        library.remove("amazon:tide-1").unwrap();
        library.remove("amazon:reef-2").unwrap();
        let saved = serde_json::to_string(&library).unwrap();
        let library: Library = serde_json::from_str(&saved).unwrap();
        let (tide, reef) = (id("amazon:tide-1"), id("amazon:reef-2"));
        let mut catalog = demo("linux-x64-arch");
        catalog.set_theirs(&library.library, &library.favourites);
        let page = catalog.details(&tide).unwrap().summary;
        assert!(page.adult && !catalog.details(&reef).unwrap().summary.adult);
        // Marked from its page, it says so by itself.
        assert!(Favourite::of(&page).adult);
        catalog.set_parental(crate::parental::Policy { family_mode: true, adult_on_home: false, up_to_age: None });
        assert!(catalog.details(&tide).is_err() && catalog.details(&reef).is_ok());
    }

    /// An Android repository that somebody shared is looked at by the careful road too.
    #[test]
    fn a_shared_repository_is_followed_step_by_step() {
        struct Leads;
        impl Http for Leads {
            fn get(&self, url: &str) -> Result<String> {
                Err(Error::NotFound(url.into()))
            }
            fn get_if_changed(
                &self,
                _: &str,
                _: Option<&str>,
                _: Option<&str>,
                _: u64,
            ) -> Result<Option<crate::http::Changed>> {
                Err(Error::Network("asked without looking".into()))
            }
            fn get_only_now(&self, _: &str, fits: &dyn Fn(&str) -> bool, _: u64) -> Result<Vec<u8>> {
                assert!(!fits("https://192.168.1.1/"));
                Err(Error::Network("asked with care".into()))
            }
            fn download(
                &self,
                _: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                unreachable!()
            }
        }
        let phone = Platform::preset("android-arm64").unwrap();
        let mut catalog = Catalog::with_sources(phone, Arc::new(Leads), Vec::new(), crate::demo::index());
        catalog.repos_cache = Some(std::env::temp_dir().join(format!("crumpet-shared-repo-{}", std::process::id())));
        let look = |plugin| {
            let link = "https://repo.example/fdroid/repo";
            catalog.look_at_store_as(link, &Default::default(), plugin).unwrap_err().to_string()
        };
        assert!(look(Some(crate::plugins::Kind::Source)).contains("with care"));
        assert!(look(None).contains("without looking"));
    }

    /// What a quick source found is shown before a slow one has answered; the last
    /// word has both.
    #[test]
    fn a_search_shows_what_quick_sources_found_while_a_slow_one_is_asked() {
        let platform = Platform::preset("linux-x64-arch").unwrap();
        let quick: Arc<dyn Source> = Arc::new(Slow(SourceKind::Web, "quick.example", std::time::Duration::ZERO));
        let slow: Arc<dyn Source> =
            Arc::new(Slow(SourceKind::Recipe, "slow-one", std::time::Duration::from_millis(2000)));
        let mut catalog =
            Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), vec![slow, quick], Index::default());
        catalog.essentials = false;
        let seen = std::sync::Mutex::new(Vec::<(Vec<String>, std::time::Instant)>::new());
        let started = std::time::Instant::now();
        let last = catalog.search_with("example", &|so_far| {
            let ids = so_far.apps.iter().map(|app| app.id.to_string()).collect();
            seen.lock().unwrap().push((ids, std::time::Instant::now()));
        });
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.len(), 1, "one source answered while the other was still asked");
        assert_eq!(seen[0].0, ["web:quick.example"]);
        // (Far apart, so that a busy machine running many tests at once does not
        // make the quick one look late: it failed on a loaded build machine.)
        assert!(seen[0].1.duration_since(started) < std::time::Duration::from_millis(1500), "before the slow one");
        let mut all: Vec<String> = last.apps.iter().map(|app| app.id.to_string()).collect();
        all.sort();
        assert_eq!(all, ["recipe:slow-one", "web:quick.example"]);
    }

    /// Found by Crumpet OS's audience: Windows programs were listed on a TV before what is
    /// made for it.
    #[test]
    fn on_a_tv_windows_programs_come_after_everything_made_for_it() {
        let first = |preset: &str, query: &str| {
            let now = std::time::Duration::ZERO;
            let sources: Vec<Arc<dyn Source>> = vec![
                Arc::new(Slow(SourceKind::Winget, "Harbor.Player", now)),
                Arc::new(Slow(SourceKind::Web, "music.example", now)),
            ];
            let platform = Platform::preset(preset).unwrap();
            let http = Arc::new(crate::demo::DemoHttp);
            let mut catalog = Catalog::with_sources(platform, http, sources, Index::default());
            catalog.essentials = false;
            let found = catalog.search(query).apps;
            assert_eq!(found.len(), 2, "both are found");
            found[0].id.to_string()
        };
        assert_eq!(first("crumpet-os-tv", "player"), "web:music.example");
        assert_eq!(first("crumpet-os-tv", "harbor player"), "winget:Harbor.Player", "it was named");
        assert_eq!(first("linux-x64-arch", "player"), "winget:Harbor.Player", "a desk has a mouse");
        // Another of its names is its name too.
        let now = std::time::Duration::ZERO;
        let sources: Vec<Arc<dyn Source>> = vec![
            Arc::new(Slow(SourceKind::Winget, "Logitech.GHUB", now)),
            Arc::new(Slow(SourceKind::Web, "music.example", now)),
        ];
        let platform = Platform::preset("crumpet-os-tv").unwrap();
        let catalog = Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default());
        assert_eq!(catalog.search("ghub").apps[0].id.to_string(), "winget:Logitech.GHUB");
    }

    /// That an app is not to be had here is the last word of a search: a source that has
    /// yet to answer may have it.
    #[test]
    fn an_app_not_to_be_had_is_said_in_the_last_word_only() {
        let platform = Platform::preset("windows-x64").unwrap();
        let quick = Arc::new(Slow(SourceKind::Web, "quick.example", std::time::Duration::ZERO));
        let slow: Arc<dyn Source> =
            Arc::new(Slow(SourceKind::Recipe, "slow-one", std::time::Duration::from_millis(300)));
        let catalog =
            Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), vec![slow, quick], Index::default());
        let so_far = std::sync::Mutex::new(Vec::new());
        let last = catalog.search_with("davinci resolve", &|outcome| so_far.lock().unwrap().push(outcome.absent));
        assert_eq!(so_far.into_inner().unwrap(), [None]);
        let absent = last.absent.expect("no source here has it");
        assert_eq!((absent.name.as_str(), absent.why), ("DaVinci Resolve", crate::absent::Why::NoSource));
        assert_eq!(catalog.search("quick.example").absent, None);
    }

    /// A store that wants every word in the name does not find Arc for "arc browser".
    #[test]
    fn an_app_typed_with_more_than_its_name_is_asked_for_by_its_name_too() {
        struct Casks;
        impl Source for Casks {
            fn kind(&self) -> SourceKind {
                SourceKind::Homebrew
            }
            fn available_on(&self, _: &Platform) -> bool {
                true
            }
            fn search(&self, query: &str, _: usize) -> Result<Vec<AppSummary>> {
                let arc = AppSummary::new(AppId::new(SourceKind::Homebrew, "arc"), "Arc");
                Ok(query.eq_ignore_ascii_case("arc").then_some(arc).into_iter().collect())
            }
            fn search_hits_are_final(&self) -> Option<&'static str> {
                Some("Disk image")
            }
            fn summary(&self, key: &str) -> Result<AppSummary> {
                Err(Error::NotFound(key.to_string()))
            }
            fn releases(&self, key: &str) -> Result<Vec<Release>> {
                Err(Error::NotFound(key.to_string()))
            }
        }
        let platform = Platform::preset("macos-arm64").unwrap();
        let http = Arc::new(crate::demo::DemoHttp);
        let catalog = Catalog::with_sources(platform, http, vec![Arc::new(Casks)], Index::default());
        assert_eq!(catalog.search("arc browser").absent, None);
        assert!(catalog.search("ardour").absent.is_some());
    }

    /// Nor is it said while a store that may have it is switched off, or did not answer.
    #[test]
    fn an_app_is_not_denied_for_a_store_that_was_not_heard() {
        // Says that it failed, or keeps quiet about it.
        struct Broken(bool);
        impl Source for Broken {
            fn kind(&self) -> SourceKind {
                SourceKind::MicrosoftStore
            }
            fn available_on(&self, _: &Platform) -> bool {
                true
            }
            fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
                Err(Error::Network("no connection".into()))
            }
            fn search_in_full(&self, query: &str, limit: usize) -> Result<(Vec<AppSummary>, bool)> {
                match self.0 {
                    true => self.search(query, limit).map(|hits| (hits, true)),
                    false => Ok((Vec::new(), false)),
                }
            }
            fn summary(&self, key: &str) -> Result<AppSummary> {
                Err(Error::NotFound(key.to_string()))
            }
            fn releases(&self, key: &str) -> Result<Vec<Release>> {
                Err(Error::NotFound(key.to_string()))
            }
        }
        let with = |sources: Vec<Arc<dyn Source>>| {
            let platform = Platform::preset("windows-x64").unwrap();
            Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default())
        };
        let answers = |kind| -> Arc<dyn Source> { Arc::new(Slow(kind, "Kdenlive", std::time::Duration::ZERO)) };
        let mut catalog = with(vec![answers(SourceKind::Winget), answers(SourceKind::Recipe)]);
        assert!(catalog.search("davinci resolve").absent.is_some());
        assert!(catalog.search("waze").absent.is_some());
        catalog.disabled = [SourceKind::Winget].into_iter().collect();
        assert_eq!(catalog.search("davinci resolve").absent, None);
        assert_eq!(catalog.search("waze").absent, None);
        // Not so of one the app goes without: there is nobody left to hear.
        catalog.leave_out(&[SourceKind::Winget]);
        assert_eq!(catalog.available_sources(), [SourceKind::Recipe]);
        assert!(catalog.search("davinci resolve").absent.is_some());
        // What a store has for another processor is there, if not for this one.
        let arm = |id: &'static str| {
            with(vec![answers(SourceKind::Steam), Arc::new(Slow(SourceKind::Winget, id, std::time::Duration::ZERO))])
        };
        assert_eq!(arm("Example.Zither.ARM64").search("zither").absent, None);
        for loud in [true, false] {
            let catalog = with(vec![answers(SourceKind::Winget), Arc::new(Broken(loud))]);
            assert_eq!(catalog.search("davinci resolve").absent, None);
            assert_eq!(catalog.search("waze").absent, None);
        }
    }

    /// Family mode says nothing of what it leaves out, and so does not say either that
    /// there is no such app.
    #[test]
    fn what_family_mode_leaves_out_is_not_said_to_be_missing() {
        struct Rated;
        impl Source for Rated {
            fn kind(&self) -> SourceKind {
                SourceKind::Steam
            }
            fn available_on(&self, _: &Platform) -> bool {
                true
            }
            fn search(&self, query: &str, _: usize) -> Result<Vec<AppSummary>> {
                let mut game = AppSummary::new(AppId::new(SourceKind::Steam, "7"), "Grim Arena");
                game.min_age = Some(16);
                Ok((query == "grim arena").then_some(game).into_iter().collect())
            }
            fn search_hits_are_final(&self) -> Option<&'static str> {
                Some("Game")
            }
            fn summary(&self, key: &str) -> Result<AppSummary> {
                Err(Error::NotFound(key.to_string()))
            }
            fn releases(&self, key: &str) -> Result<Vec<Release>> {
                Err(Error::NotFound(key.to_string()))
            }
        }
        let other = Slow(SourceKind::Winget, "Kdenlive", std::time::Duration::ZERO);
        let platform = Platform::preset("windows-x64").unwrap();
        let sources: Vec<Arc<dyn Source>> = vec![Arc::new(other), Arc::new(Rated)];
        let mut catalog = Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default());
        catalog.parental = crate::parental::Policy { family_mode: true, up_to_age: Some(12), ..Default::default() };
        let found = catalog.search("grim arena");
        assert!(found.apps.iter().all(|app| app.name != "Grim Arena"));
        assert_eq!(found.absent, None);
        assert!(catalog.search("ableton live").absent.is_some(), "of what nobody has it is said");
    }

    /// A source that lists three games of each kind it is asked for, in its own order.
    struct Lister(SourceKind, &'static str);
    impl Source for Lister {
        fn kind(&self) -> SourceKind {
            self.0
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn lists_kind(&self, key: &str) -> bool {
            key == "games"
        }
        fn browse(&self, key: &str, game: Option<&str>, _: usize) -> Option<crate::source::Browsed> {
            let kind = game.unwrap_or("any");
            let apps = (1..=3)
                .map(|n| AppSummary::new(AppId::new(self.0, format!("{kind}-{n}")), format!("{} {kind} {n}", self.1)))
                .collect();
            (key == "games").then(|| crate::source::Browsed { order: format!("Top on {}", self.1), apps })
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            Ok(Vec::new())
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, key: &str) -> Result<Vec<Release>> {
            Err(Error::NotFound(key.to_string()))
        }
    }

    /// A category, or a kind of game, is filled by every source that lists it: each
    /// source's list under what its order is, and all of them taken in turn, since
    /// one store's best sellers and another's installs do not compare.
    #[test]
    fn a_category_takes_each_sources_own_list_in_turn() {
        let platform = Platform::preset("linux-x64-arch").unwrap();
        let steam: Arc<dyn Source> = Arc::new(Lister(SourceKind::Steam, "Steam"));
        let gog: Arc<dyn Source> = Arc::new(Lister(SourceKind::Gog, "GOG"));
        let mut catalog =
            Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), vec![steam, gog], Index::default());
        catalog.essentials = false;
        assert!(catalog.categories().contains(&"Games".to_string()));
        assert!(!catalog.categories().contains(&"Music".to_string()), "nothing here fills it");
        let lists = catalog.category_lists("Strategy", 10);
        let titles: Vec<&str> = lists.iter().map(|list| list.title.as_str()).collect();
        assert_eq!(titles, ["Top on Steam", "Top on GOG"]);
        let names: Vec<String> = catalog.category("Strategy", 4).into_iter().map(|app| app.name).collect();
        assert_eq!(names, ["Steam strategy 1", "GOG strategy 1", "Steam strategy 2", "GOG strategy 2"]);
        assert_eq!(catalog.category("Games", 1)[0].name, "Steam any 1", "the whole category: no kind asked");
        assert!(catalog.category("Nothing of the kind", 10).is_empty());
    }

    /// The page of a category holds what is filed under it, and not all that shares its row
    /// on the home page; and what is said of it beforehand is on that page.
    #[test]
    fn a_categorys_page_leaves_out_what_is_filed_elsewhere() {
        let web: Arc<dyn Source> =
            Arc::new(crate::source::web::Websites::new(&Platform::preset("linux-x64-arch").unwrap()));
        let steam: Arc<dyn Source> = Arc::new(Lister(SourceKind::Steam, "Steam"));
        let catalog = Catalog::with_sources(
            Platform::preset("linux-x64-arch").unwrap(),
            Arc::new(crate::demo::DemoHttp),
            vec![web, steam],
            Index::default(),
        );
        let page = |title: &str| -> Vec<String> {
            let lists = catalog.category_lists(title, 200);
            lists
                .into_iter()
                .filter(|list| list.title == Catalog::PICKS)
                .flat_map(|list| list.apps)
                .map(|app| app.name)
                .collect()
        };
        let utilities = page("Utilities");
        for elsewhere in ["NHL", "Allrecipes", "PayPal", "Amazon", "Google Docs", "Goodreads", "Wikipedia"] {
            assert!(!utilities.iter().any(|name| name == elsewhere), "{elsewhere} is no utility");
        }
        assert!(page("Sports and scores").contains(&"NHL".to_string()));

        let known: Vec<String> = catalog.known_in("Shopping", 3).into_iter().map(|app| app.name).collect();
        assert_eq!(known.len(), 3);
        assert!(known.iter().all(|name| page("Shopping").contains(name)), "{known:?}");
        assert!(catalog.known_in("Nothing of the kind", 3).is_empty());
        assert_eq!(catalog.sources_filing("Games"), [SourceKind::Steam]);
        assert!(catalog.sources_filing("Money").is_empty() && catalog.sources_filing("Strategy").is_empty());
    }

    fn demo(preset: &str) -> Catalog {
        Catalog::demo(Platform::preset(preset).unwrap())
    }

    #[test]
    fn a_long_list_of_add_ons_says_that_there_are_more() {
        // (Balatro's list comes with Crumpet Fetch. The demo has none: it is made up.)
        let http: Arc<dyn Http> = Arc::new(crate::demo::DemoHttp);
        let sources: Vec<Arc<dyn Source>> = vec![Arc::new(crate::source::addons::AddOns::new(http.clone()))];
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let catalog = Catalog::with_sources(linux, http, sources, Default::default());
        let balatro = catalog.community_add_ons(&AppId::parse("steam:2379780").unwrap());
        assert!(balatro.more && balatro.whole && balatro.apps.len() > 40, "{}", balatro.apps.len());
        let other = catalog.community_add_ons(&AppId::parse("steam:4100010").unwrap());
        assert_eq!(other, crate::addons::Community { apps: Vec::new(), whole: true, more: false });
    }

    fn id(s: &str) -> AppId {
        AppId::parse(s).unwrap()
    }
    fn best(preset: &str, app: &str) -> String {
        let d = demo(preset).details(&id(app)).unwrap();
        d.release.unwrap().options.first().map(|o| o.asset.name.clone()).unwrap_or_default()
    }

    #[test]
    fn a_computers_games_can_be_read_about_on_a_phone_and_not_installed() {
        for preset in ["android-arm64", "android-tv"] {
            let catalog = demo(preset);
            let game = id("steam:620");
            assert!(!catalog.available_sources().contains(&SourceKind::Steam), "{preset}");
            // (Steam is asked; the demo's has no such game.)
            assert!(matches!(catalog.source_summary(&game), Err(Error::NotFound(_))), "{preset}");
            assert!(matches!(catalog.details(&game), Err(Error::Unsupported(_))), "{preset}: nothing to install");
        }
        // (A store that only its own system can read stays shut.)
        assert!(demo("android-arm64").source_summary(&id("winget:Valve.Steam")).is_err());
    }

    #[test]
    fn a_website_stands_after_the_same_makers_app() {
        let app = |id: &str| AppSummary::new(AppId::parse(id).unwrap(), "itch".to_string());
        let ids = ["web:itch.io", "winget:Valve.Steam", "winget:ItchIo.Itch", "web:canva.com"];
        let mut apps: Vec<AppSummary> = ids.iter().map(|id| app(id)).collect();
        let mut on_linux = apps.clone();
        on_linux.swap(0, 2);
        sites_beside_their_apps(&mut on_linux, true);
        assert_eq!(on_linux[0].id.source, SourceKind::Web, "before its Windows build");
        sites_beside_their_apps(&mut apps, false);
        let order: Vec<String> = apps.iter().map(|app| app.id.to_string()).collect();
        assert_eq!(order, ["winget:ItchIo.Itch", "web:itch.io", "winget:Valve.Steam", "web:canva.com"]);
        // One with something the matter does not go ahead of the site.
        apps.swap(0, 1);
        apps[1].warning = Some("Out of date".into());
        sites_beside_their_apps(&mut apps, false);
        assert_eq!(apps[0].id.source, SourceKind::Web);
    }

    #[test]
    fn a_build_for_this_system_comes_before_a_windows_one_run_through_proton() {
        // As GitLab's own command-line tool publishes them: a Windows installer and
        // an archive for Linux. The archive has to be unpacked by hand, and is still
        // the one to offer first on Linux.
        let mut platform = Platform::preset("linux-x64-arch").unwrap();
        platform.linux.as_mut().unwrap().windows = true;
        let catalog = Catalog::demo(platform);
        let file = |name: &str| crate::model::Asset {
            name: name.to_string(),
            size: 1,
            url: String::new(),
            digest: None,
            info: None,
            adds_source: None,
            classic: false,
        };
        let release = Release {
            version: "1.0".to_string(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![file("glab_1.0_Windows_x86_64_installer.exe"), file("glab_1.0_linux_amd64.tar.gz")],
        };
        let offered: Vec<String> =
            catalog.resolve_release(&release).options.iter().map(|o| o.asset.name.clone()).collect();
        assert_eq!(offered, ["glab_1.0_linux_amd64.tar.gz", "glab_1.0_Windows_x86_64_installer.exe"]);
    }

    /// A Linux that runs Android apps through Teacake.
    fn with_teacake() -> Platform {
        let mut platform = Platform::preset("linux-x64-arch").unwrap();
        platform.linux.as_mut().unwrap().android = true;
        platform
    }

    #[test]
    fn an_apk_with_a_checksum_runs_on_a_linux_that_asked_for_them_and_no_other_does() {
        let file = |url: &str| crate::model::Asset {
            name: url.rsplit('/').next().unwrap().to_string(),
            size: 1,
            url: url.to_string(),
            digest: None,
            info: None,
            adds_source: None,
            classic: false,
        };
        let checked =
            |url: &str| crate::model::Asset { digest: Some(format!("sha256:{}", "ab".repeat(32))), ..file(url) };
        let theirs = checked("https://f-droid.org/repo/org.example.mines_12.apk");
        let makers = checked("https://github.com/example/mines/releases/download/1.0/mines.apk");
        let release = Release {
            version: "1.0".to_string(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![
                theirs.clone(),
                makers.clone(),
                file("https://github.com/example/mines/releases/download/1.0/mines-2.apk"),
                checked("https://github.com/example/mines/releases/download/1.0/mines.apks"),
                file("https://github.com/example/mines/releases/download/1.0/mines-linux-amd64.tar.gz"),
            ],
        };
        let offered = |platform: Platform| {
            let release = Catalog::demo(platform).resolve_release(&release);
            release.options.iter().map(|o| (o.asset.url.clone(), o.verdict.note.clone())).collect::<Vec<_>>()
        };
        let usual = offered(Platform::preset("linux-x64-arch").unwrap());
        assert_eq!(usual.len(), 1, "off as it comes: {usual:?}");
        let asked = offered(with_teacake());
        assert_eq!(asked.len(), 3, "{asked:?}");
        let hidden = Catalog::demo(with_teacake()).resolve_release(&release).hidden;
        let why = hidden.iter().find(|file| file.name == "mines-2.apk").map(|file| file.reason.as_str());
        assert_eq!(why, Some(crate::compat::NO_CHECKSUM), "and not that it is made for Android, as one beside it is");
        assert!(asked[0].0.ends_with("mines-linux-amd64.tar.gz"), "what is made for here comes first");
        for (is, url) in asked[1..].iter().zip([makers.url, theirs.url]) {
            assert_eq!(is, &(url, Some(crate::compat::VIA_TEACAKE.to_string())));
        }
    }

    /// A project with an app for Android and one for Linux, in releases of their own.
    struct Both(Vec<Release>);
    impl Source for Both {
        fn kind(&self) -> SourceKind {
            SourceKind::GitHub
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            Ok(Vec::new())
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Ok(AppSummary::new(AppId::new(SourceKind::GitHub, key), "Mines"))
        }
        fn releases(&self, _: &str) -> Result<Vec<Release>> {
            Ok(self.0.clone())
        }
    }

    /// What the page of an app says, in short: the version offered, its files, and those that
    /// are hidden with why.
    type Page = (String, Vec<String>, Vec<(String, String)>);

    fn project_of_both(platform: Platform, releases: &[(&str, &[&str])]) -> Catalog {
        let file = |name: &&str| crate::model::Asset {
            name: name.to_string(),
            size: 1,
            url: format!("https://github.com/example/mines/releases/download/1/{name}"),
            digest: Some(format!("sha256:{}", "ab".repeat(32))),
            info: None,
            adds_source: None,
            classic: false,
        };
        let releases = releases.iter().map(|(version, files)| Release {
            version: version.to_string(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: files.iter().map(file).collect(),
        });
        let mut catalog = Catalog::demo(platform);
        catalog.sources = vec![Arc::new(Both(releases.collect()))];
        catalog
    }

    fn page(catalog: &Catalog, installed: Option<&str>) -> Page {
        let release = catalog.details_for(&id("github:example/mines"), installed).unwrap().release.unwrap();
        let names = release.options.iter().map(|o| o.asset.name.clone()).collect();
        (release.version, names, release.hidden.into_iter().map(|file| (file.name, file.reason)).collect())
    }

    fn mines_here(file: &str, droidloom: bool) -> Vec<AndroidHere> {
        let (id, package) = ("github:example/mines".to_string(), "org.example.mines".to_string());
        vec![AndroidHere { id, package, file: file.to_string(), droidloom }]
    }

    /// Somebody who has Android apps shown is offered what everybody is, where there is
    /// anything: a release for phones alone does not come before the last one for Linux.
    #[test]
    fn a_release_that_is_only_for_android_does_not_hide_the_one_for_linux() {
        let releases: &[(&str, &[&str])] =
            &[("2.0", &["mines-2.0.apk"]), ("1.0", &["mines-1.0.apk", "mines-1.0-x86_64.AppImage"])];
        for platform in [Platform::preset("linux-x64-arch").unwrap(), with_teacake()] {
            let (version, files, _) = page(&project_of_both(platform, releases), None);
            assert_eq!((version.as_str(), files[0].as_str()), ("1.0", "mines-1.0-x86_64.AppImage"));
        }
        // Nor does one beside a Windows program hide that, which runs here through Proton.
        let mut windows = with_teacake();
        windows.linux.as_mut().unwrap().windows = true;
        for older in ["mines-1.0-setup.exe", "mines-1.0-x86_64.AppImage"] {
            let releases: &[(&str, &[&str])] = &[("2.0", &["mines-2.0.apk", "mines-2.0-setup.exe"]), ("1.0", &[older])];
            for android in [false, true] {
                let mut platform = windows.clone();
                platform.linux.as_mut().unwrap().android = android;
                let (version, files, _) = page(&project_of_both(platform, releases), None);
                assert_eq!((version.as_str(), files[0].as_str()), ("2.0", "mines-2.0-setup.exe"), "{android}");
            }
        }
        let only: &[(&str, &[&str])] = &[("2.0", &["mines-2.0.apk"]), ("1.0", &["mines-1.0.apk"])];
        let (version, files, _) = page(&project_of_both(with_teacake(), only), None);
        assert_eq!((version.as_str(), files.len()), ("2.0", 1), "where there is nothing else, it is");
        // On a phone the newest is the newest.
        let phone = Platform::preset("android-arm64").unwrap();
        assert_eq!(page(&project_of_both(phone, releases), None).0, "2.0");
    }

    /// What was saved in the one is not in the other: an update never swaps them.
    #[test]
    fn an_app_for_linux_is_not_updated_to_an_android_app_nor_the_other_way_round() {
        let app = id("github:example/mines");
        let releases: &[(&str, &[&str])] = &[("2.0", &["mines-2.0.apk"]), ("1.0", &["mines-1.0-x86_64.AppImage"])];
        let catalog = project_of_both(with_teacake(), releases);
        assert_eq!(catalog.check_update(&app, "1.0"), UpdateStatus::UpToDate);
        // (Nor where nothing older than it is listed any more.)
        let later = project_of_both(with_teacake(), &releases[..1]);
        assert_eq!(later.check_update(&app, "1.0"), UpdateStatus::UpToDate);
        let (_, files, hidden) = page(&later, Some("1.0"));
        assert!(files.is_empty());
        assert_eq!(hidden, [("mines-2.0.apk".to_string(), crate::compat::HAVE_ANOTHER.to_string())]);

        let releases: &[(&str, &[&str])] = &[
            ("3.0", &["mines-3.0-x86_64.AppImage"]),
            ("2.0", &["mines-2.0.apk", "mines-2.0-x86_64.AppImage"]),
            ("1.0", &["mines-1.0.apk"]),
        ];
        let mut off = with_teacake();
        off.linux.as_mut().unwrap().android = false;
        for (platform, update) in [(with_teacake(), true), (off, false)] {
            let catalog = project_of_both(platform, releases);
            catalog.know_android_here(mines_here("mines-1.0.apk", false));
            let status = catalog.check_update(&app, "1.0");
            match update {
                true => assert!(matches!(&status, UpdateStatus::Available { version, .. } if version == "2.0")),
                false => assert_eq!(status, UpdateStatus::UpToDate, "with Android apps switched off again"),
            }
        }
        let catalog = project_of_both(with_teacake(), releases);
        catalog.know_android_here(mines_here("mines-1.0.apk", false));
        let (version, files, hidden) = page(&catalog, Some("1.0"));
        assert_eq!((version.as_str(), files), ("2.0", vec!["mines-2.0.apk".to_string()]));
        assert_eq!(hidden[0].1, crate::compat::HAVE_FOR_ANDROID);
        // Once it is removed, the version for Linux is there to have.
        catalog.know_android_here(Vec::new());
        assert_eq!(page(&catalog, None).0, "3.0");
    }

    /// A library brought from a phone names Android apps that are not here: they hide
    /// nothing, and the version for Linux comes first as for anybody.
    #[test]
    fn an_android_app_that_only_the_library_has_hides_no_other_version() {
        let both: &[(&str, &[&str])] = &[("2.0", &["mines-2.0.apk", "mines-2.0-x86_64.AppImage"])];
        let brought = || vec![AndroidHere { package: String::new(), ..mines_here("mines-1.0.apk", false).remove(0) }];
        for android in [true, false] {
            let mut platform = with_teacake();
            platform.linux.as_mut().unwrap().android = android;
            let catalog = project_of_both(platform, both);
            catalog.know_android_here(brought());
            let (_, files, hidden) = page(&catalog, Some("1.0"));
            assert_eq!((files[0].as_str(), files.len()), ("mines-2.0-x86_64.AppImage", 1 + usize::from(android)));
            assert!(hidden.iter().all(|(_, why)| why != crate::compat::HAVE_FOR_ANDROID));
        }
        // And one that is for Android alone can be installed, with nothing to remove first.
        let catalog = project_of_both(with_teacake(), &[("2.0", &["mines-2.0.apk"])]);
        catalog.know_android_here(brought());
        assert_eq!(page(&catalog, Some("1.0")).1, ["mines-2.0.apk"]);
        // It says nothing of another of the project's apps, nor of the same one that is here
        // from another source.
        assert_eq!(catalog.came_as(&id("github:example/mines#lamp"), true), CameAs::MadeForHere);
        let listed = AndroidHere { id: "fdroid:org.example.mines".to_string(), ..brought().remove(0) };
        catalog.know_android_here([vec![listed], mines_here("mines-1.0.apk", true)].concat());
        assert!(
            matches!(catalog.came_as(&id("fdroid:org.example.mines"), true), CameAs::Android(app) if app.droidloom)
        );
    }

    /// Switched off while some are here: those get their updates, and no other is offered.
    #[test]
    fn with_android_apps_switched_off_only_those_that_are_here_get_any() {
        let mut catalog = project_of_both(with_teacake(), &[("2.0", &["mines-2.0.apk"])]);
        catalog.new_android_apps = false;
        let details = catalog.details_for(&id("github:example/mines"), None).unwrap();
        assert!(details.release.is_none_or(|release| release.options.is_empty()));
        assert!(details.versions.is_empty());
        let mines = id("github:example/mines");
        let refused = |catalog: &Catalog, installed, format| catalog.kept_from_installing(&mines, installed, format);
        assert_eq!(refused(&catalog, false, Format::Apk), Some(crate::compat::ANDROID_OFF));
        assert_eq!(refused(&catalog, false, Format::AppImage), None);
        assert_eq!(refused(&catalog, true, Format::Apk), Some(crate::compat::HAVE_ANOTHER));
        // Nor is a store of them added, which nothing could then be installed from.
        let added = catalog.look_at_store("https://apps.example.org/fdroid/repo", &Default::default());
        assert!(added.unwrap_err().to_string().contains("Android"));
        catalog.know_android_here(mines_here("mines-1.0.apk", false));
        assert_eq!(page(&catalog, Some("1.0")).1, ["mines-2.0.apk"]);
        assert_eq!(refused(&catalog, true, Format::Apk), None);
        assert_eq!(refused(&catalog, true, Format::AppImage), Some(crate::compat::HAVE_FOR_ANDROID));
        assert!(matches!(
            catalog.check_update(&id("github:example/mines"), "1.0"),
            UpdateStatus::Available { version, .. } if version == "2.0"
        ));
    }

    /// A project can build one app twice, under two names for Android: the one that is here
    /// is updated by its own file. And it stays in the engine that it is in.
    #[test]
    fn an_android_app_is_updated_by_its_own_file_in_its_own_engine() {
        let releases: &[(&str, &[&str])] = &[("2.0", &["mines-full-2.0.apk", "mines-libre-2.0.apk"])];
        let first = |file: &str, new: bool, here: bool| {
            let mut platform = with_teacake();
            platform.linux.as_mut().unwrap().droidloom = new;
            let catalog = project_of_both(platform, releases);
            catalog.know_android_here(mines_here(file, here));
            let details = catalog.details_for(&id("github:example/mines"), Some("1.0")).unwrap();
            let option = details.release.unwrap().options.remove(0);
            (option.asset.name, option.plan.steps.iter().any(|step| step == plan::IN_DROIDLOOM))
        };
        assert_eq!(first("mines-full-1.0.apk", false, false).0, "mines-full-2.0.apk");
        assert_eq!(first("mines-libre-1.0.apk", false, false).0, "mines-libre-2.0.apk");
        assert!(!first("mines-full-1.0.apk", true, false).1, "Droidloom was set up later");
        assert!(first("mines-full-1.0.apk", false, true).1, "or cannot be reached now");
        // Also on its page at another source, which the installer would leave it in too.
        let catalog = Catalog::demo(with_teacake());
        catalog.know_android_here(mines_here("mines-full-1.0.apk", true));
        for (other, known) in [
            ("fdroid:org.example.mines", true),
            ("repo:izzyondroid/org.example.mines", true),
            ("repo:izzyondroid/org.example.lamp", false),
        ] {
            assert_eq!(matches!(catalog.came_as(&id(other), false), CameAs::Android(_)), known, "{other}");
        }
    }

    /// From its signed index on a Linux too, where that runs Android apps.
    #[test]
    fn a_linux_that_runs_android_apps_reads_f_droids_index() {
        let folder = std::env::temp_dir().join("crumpet-no-such-index"); // (nothing is kept there)
        let of = |platform: &Platform| fdroid_for(platform, Arc::new(crate::demo::DemoHttp), &folder, &Arc::default());
        let (linux, phone) = (of(&with_teacake()), of(&Platform::preset("android-arm64").unwrap()));
        assert!(linux.index().is_some() && linux.lists_kind("games") && linux.lists_kind("music"));
        assert!(phone.index().is_some() && phone.lists_kind("music"));
        assert!(of(&Platform::preset("linux-x64-arch").unwrap()).index().is_none(), "nothing big is fetched");
    }

    /// Of two games whose names fit alike, the one made for here comes first.
    #[test]
    fn an_android_game_comes_after_one_made_for_linux_in_a_search() {
        let first = |kind: SourceKind| {
            let mut catalog = Catalog::demo(with_teacake());
            let quick = |kind, name| Arc::new(Slow(kind, name, std::time::Duration::ZERO)) as Arc<dyn Source>;
            catalog.sources = vec![quick(kind, "org.example.mines"), quick(SourceKind::Snap, "org.example.mines")];
            catalog.search("mines").apps[0].id.source
        };
        assert_eq!(first(SourceKind::Flathub), SourceKind::Flathub, "both made for here: as they were found");
        assert_eq!(first(SourceKind::FDroid), SourceKind::Snap);
        assert_eq!(first(SourceKind::Repo), SourceKind::Snap);
    }

    /// F-Droid gives no ages. And what is put forward here is made for this system.
    #[test]
    fn f_droid_on_linux_is_left_out_with_an_age_and_put_forward_by_no_list() {
        let mut catalog = Catalog::demo(with_teacake());
        let game = AppSummary::new(id("fdroid:org.example.mines"), "Example Mines");
        assert!(catalog.active_sources().contains(&SourceKind::FDroid) && !catalog.left_out(&game));
        assert!(!catalog.to_pick_from().contains(&SourceKind::FDroid));
        // Nor beside an app: by the groups of apps alike, or by the lists of alternatives.
        for (app, name) in [("web:web.whatsapp.com", "WhatsApp"), ("web:youtube.com", "YouTube")] {
            let beside = catalog.similar(&AppSummary::new(id(app), name), &[], 12).apps;
            assert!(!beside.is_empty(), "{name}");
            let android = |app: &&AppSummary| matches!(app.id.source, SourceKind::FDroid | SourceKind::Repo);
            assert_eq!(beside.iter().find(android).map(|app| app.id.to_string()), None, "{name}");
        }
        let izzy = AppSummary::new(id("repo:izzyondroid/org.example.mines"), "Example Mines");
        assert!(!catalog.left_out(&izzy));
        assert!(demo("android-arm64").to_pick_from().contains(&SourceKind::FDroid), "a phone's lists name it");
        catalog.parental.family_mode = true;
        assert!(!catalog.left_out(&game), "no age was chosen");
        catalog.parental.up_to_age = Some(12);
        assert!(catalog.left_out(&izzy), "nor do the other repositories");
        assert!(catalog.left_out(&game) && !catalog.active_sources().contains(&SourceKind::FDroid));
        // One that is installed still gets its updates.
        assert!(catalog.for_this_family(&game, true).is_ok() && catalog.for_this_family(&game, false).is_err());
        assert!(!demo("linux-x64-arch").active_sources().contains(&SourceKind::FDroid), "off as it comes");
    }

    #[test]
    fn what_does_not_run_here_can_be_shown_marked_and_last() {
        // An Android phone looking for "monitor": two projects have nothing for it.
        let mut catalog = demo("android-arm64");
        let usual = catalog.search("monitor");
        assert_eq!(usual.hidden, 2);
        assert!(usual.apps.iter().all(|app| app.install_label.as_deref() != Some(NOT_HERE)));

        catalog.show_everything = true;
        let all = catalog.search("monitor");
        assert_eq!(all.hidden, 0, "nothing is left out now");
        assert_eq!(all.apps.len(), usual.apps.len() + 2);
        let marked: Vec<bool> = all.apps.iter().map(|app| app.install_label.as_deref() == Some(NOT_HERE)).collect();
        assert_eq!(marked.iter().filter(|m| **m).count(), 2);
        assert!(marked.windows(2).all(|pair| !pair[0] || pair[1]), "they come last: {marked:?}");
        // Its page says what is the matter (nothing for this device, or only an
        // older version).
        let one = all.apps.last().unwrap();
        assert!(catalog.details(&one.id).unwrap().unavailable_reason.is_some());

        // A store of another system (Flathub, from a Windows computer) is asked too,
        // and what it has is marked the same way.
        let mut windows = demo("windows-x64");
        assert!(windows.search("quillpad").apps.iter().all(|app| app.id.source != SourceKind::Flathub));
        windows.show_everything = true;
        let found = windows.search("quillpad");
        let flathub: Vec<&AppSummary> = found.apps.iter().filter(|app| app.id.source == SourceKind::Flathub).collect();
        assert!(!flathub.is_empty() && flathub.iter().all(|app| app.install_label.as_deref() == Some(NOT_HERE)));
        let page = windows.details(&flathub[0].id).unwrap();
        assert!(page.release.is_none() && page.versions.is_empty());
        assert_eq!(page.unavailable_reason.as_deref(), Some("Flathub is not available on Windows 11"));
        // Switched off in Settings, it is not asked either way.
        windows.disabled = vec![SourceKind::Flathub];
        assert!(windows.search("quillpad").apps.iter().all(|app| app.id.source != SourceKind::Flathub));
    }

    /// What a switched off source has is not offered beside an app, nor is that source asked.
    #[test]
    fn what_goes_with_an_app_comes_from_the_sources_that_are_on() {
        struct Asked(SourceKind, Arc<std::sync::Mutex<Vec<SourceKind>>>);
        impl Source for Asked {
            fn kind(&self) -> SourceKind {
                self.0
            }
            fn available_on(&self, _: &Platform) -> bool {
                true
            }
            fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
                Ok(Vec::new())
            }
            fn summary(&self, key: &str) -> Result<AppSummary> {
                self.1.lock().unwrap().push(self.0);
                Ok(AppSummary::new(AppId::new(self.0, key.to_string()), "Moonlight"))
            }
            fn releases(&self, key: &str) -> Result<Vec<Release>> {
                Err(Error::NotFound(key.to_string()))
            }
        }
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let one = |kind| -> Arc<dyn Source> { Arc::new(Asked(kind, asked.clone())) };
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let sources = vec![one(SourceKind::Flathub), one(SourceKind::GitHub)];
        let mut catalog = Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default());
        let sunshine = AppId::parse("flathub:dev.lizardbyte.app.Sunshine").unwrap();
        let from = |catalog: &Catalog| catalog.goes_with(&sunshine).map(|app| app.id.source);
        assert_eq!(from(&catalog), Some(SourceKind::Flathub), "the first of them");
        asked.lock().unwrap().clear();
        catalog.disabled = vec![SourceKind::Flathub];
        assert_eq!(from(&catalog), Some(SourceKind::GitHub), "the next, where the first is off");
        catalog.disabled.push(SourceKind::GitHub);
        assert_eq!(from(&catalog), None);
        assert_eq!(*asked.lock().unwrap(), [SourceKind::GitHub], "what is off was not asked");
    }

    #[test]
    fn without_flatpak_flathub_apps_are_still_found_with_flatpak_to_set_up_first() {
        // Plain Arch has no Flatpak until it is installed: Flathub's apps are found
        // and their pages say what to set up, not "Flathub is not available".
        let mut platform = Platform::preset("linux-x64-arch").unwrap();
        platform.linux.as_mut().unwrap().flatpak = false;
        let catalog = Catalog::demo(platform);
        let found = catalog.search("quillpad");
        let app = found.apps.iter().find(|app| app.id.source == SourceKind::Flathub).expect("Flathub is asked");
        let page = catalog.details(&app.id).unwrap();
        assert_eq!(page.unavailable_reason.as_deref(), Some(crate::compat::NO_FLATPAK));
        // Where Flatpak cannot be had from the system (Alpine here), Flathub is not asked.
        let alpine = Catalog::demo(Platform::preset("linux-x64-alpine").unwrap());
        assert!(alpine.search("quillpad").apps.iter().all(|app| app.id.source != SourceKind::Flathub));
    }

    #[test]
    fn an_added_stores_copy_is_not_flathubs() {
        let mut catalog = Catalog::demo(Platform::preset("linux-x64-arch").unwrap());
        let of_flathub = |catalog: &Catalog| {
            let found = catalog.search("quillpad").apps;
            found.into_iter().find(|app| app.id.source == SourceKind::Flathub).expect("Flathub is asked")
        };
        let id = of_flathub(&catalog).id;
        let root = std::env::temp_dir().join(format!("crumpet-fetch-two-stores-{}", std::process::id()));
        let app = root.join("app").join(&id.key).join("current/active");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("deploy"), "teapot\0abc\0").unwrap();
        let teapot = crate::source::flatpaks::Added { remote: "teapot".into(), ..Default::default() };
        let installed = |catalog: &Catalog| {
            let page = catalog.details(&id).unwrap();
            assert_eq!(page.summary.installed_version, of_flathub(catalog).installed_version);
            page.summary.installed_version.is_some()
        };
        catalog.use_flatpak(vec![root.clone()], "en");
        assert!(installed(&catalog), "from a store nobody added here");
        // Whichever of the two is said first.
        catalog.use_flatpak_stores(vec![teapot], "flatpak".into(), vec![root.clone()]);
        assert!(!installed(&catalog));
        catalog.use_flatpak(vec![root.clone()], "de");
        assert!(!installed(&catalog));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_search_for_an_app_lists_the_others_of_its_kind() {
        // "chrome" names Google Chrome. Chromium and Brave have no "chrome" in their
        // names, so only the list kept by hand brings them up.
        let mut catalog = demo("linux-x64-debian");
        // The demo leaves recommendations out; this is one.
        catalog.essentials = true;
        let names: Vec<String> = catalog.search("chrome").apps.into_iter().map(|app| app.name).collect();
        let place = |name: &str| names.iter().position(|n| n == name);
        assert!(place("Chromium").is_some() && place("Ungoogled Chromium").is_some(), "{names:?}");
        assert!(place("Chromium") < place("Brave"), "in the list's order: {names:?}");
        assert_eq!(names.iter().filter(|n| *n == "Brave").count(), 1);
        // On a Linux that offers Windows programs, the others of its kind are never
        // their Windows builds through Proton.
        let mut arch = Platform::preset("linux-x64-arch").unwrap();
        arch.linux.as_mut().unwrap().windows = true;
        let mut proton = Catalog::demo(arch);
        proton.essentials = true;
        let found = proton.search("bottles").apps;
        assert!(
            found.iter().all(|app| app.id.source != SourceKind::Winget),
            "{:?}",
            found.iter().map(|a| a.id.to_string()).collect::<Vec<_>>()
        );
        // Named by another word, which no source would match: it leads all the same.
        let office: Vec<String> = catalog.search("excel").apps.into_iter().take(2).map(|app| app.name).collect();
        assert_eq!(office, ["Microsoft 365", "LibreOffice"]);
        // A word that names none of them brings none of them.
        assert!(catalog.search("monitor").apps.iter().all(|app| app.name != "Brave"));
        // It is a recommendation, and goes when those are switched off.
        catalog.essentials = false;
        assert!(catalog.search("chrome").apps.iter().all(|app| app.name != "Chromium"));
    }

    #[test]
    fn a_search_without_the_internet_says_so_once_and_otherwise_names_every_store_that_failed() {
        let network = |said: &str| Error::Network(said.into());
        let told = |failed: &[(SourceKind, Error)]| {
            reported(&failed.iter().map(|(source, error)| (*source, error)).collect::<Vec<_>>())
        };
        // The network library's own word for it: one line, whatever the others said.
        let lookup = network("error sending request: dns error: failed to lookup address information");
        let cut = || network("store.example: the connection was interrupted. Try again.");
        assert_eq!(told(&[(SourceKind::GitHub, lookup), (SourceKind::Steam, cut())]), [crate::told::NO_INTERNET]);
        // Not got through to: every store it was so for, not only the first.
        let none = network("No connection to flathub.example. Check your internet connection.");
        assert_eq!(
            told(&[(SourceKind::Steam, cut()), (SourceKind::Flathub, none), (SourceKind::Gog, cut())]),
            ["No connection to Steam, Flathub, GOG. Check your internet connection."]
        );
        let slow = |host: &str| network(&format!("{host} took too long to answer. Try again."));
        assert_eq!(
            told(&[(SourceKind::Steam, slow("a.example")), (SourceKind::Gog, slow("b.example"))]),
            ["Steam, GOG took too long to answer. Try again."]
        );
        // Down for a reason of its own: said for itself, beside the rest.
        let down = network("HTTP 502 from api.github.com");
        let lines = told(&[(SourceKind::Steam, cut()), (SourceKind::GitHub, down)]);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].contains("Steam") && lines[1].starts_with("GitHub search failed"), "{lines:?}");
        assert!(told(&[]).is_empty());
    }

    #[test]
    fn a_misspelt_search_is_made_again_for_the_name_that_was_meant() {
        let catalog = demo("linux-x64-debian");
        let outcome = catalog.search("kestral");
        assert_eq!(outcome.meant.as_deref(), Some("Kestrel"));
        assert!(outcome.apps.iter().any(|app| app.id.to_string() == "github:kestrel-sh/kestrel"));
        // Spelt right, nothing is second-guessed; and nonsense finds nothing.
        assert_eq!(catalog.search("kestrel").meant, None);
        let nothing = catalog.search("qzxjvwpk");
        assert!(nothing.apps.is_empty() && nothing.meant.is_none());
    }

    /// A store that forgives misspelt words the way Flathub does: whatever is typed,
    /// it answers with the same apps, the one meant among them but not first.
    struct Forgiving;
    impl Source for Forgiving {
        fn kind(&self) -> SourceKind {
            SourceKind::Web
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            let app = |key: &str, name: &str| AppSummary::new(AppId::new(SourceKind::Web, key.to_string()), name);
            Ok(vec![app("parabolic.example", "Parabolic"), app("stremio.example", "Stremio")])
        }
        fn search_hits_are_final(&self) -> Option<&'static str> {
            Some("Web app")
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, key: &str) -> Result<Vec<Release>> {
            Err(Error::NotFound(key.to_string()))
        }
    }

    /// A store that cannot be reached.
    struct Down;
    impl Source for Down {
        fn kind(&self) -> SourceKind {
            SourceKind::GitHub
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            Err(Error::Network("the connection was interrupted".into()))
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, key: &str) -> Result<Vec<Release>> {
            Err(Error::NotFound(key.to_string()))
        }
    }

    /// "streamio" on a TV whose GitHub limit was used up came back without Stremio
    /// in the first row: one store failing kept the misspelling from being set right
    /// for the stores that did answer.
    #[test]
    fn a_misspelt_name_is_set_right_when_another_store_cannot_be_reached() {
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let sources: Vec<Arc<dyn Source>> = vec![Arc::new(Forgiving), Arc::new(Down)];
        let mut catalog = Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default());
        catalog.essentials = false;
        let outcome = catalog.search("streamio");
        assert!(!outcome.errors.is_empty(), "the store that is down is still reported");
        assert_eq!(outcome.meant.as_deref(), Some("Stremio"));
        assert_eq!(outcome.apps.first().map(|app| app.name.as_str()), Some("Stremio"));
        // With no store answering, nothing is guessed at: there is nothing to set right.
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let catalog =
            Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), vec![Arc::new(Down)], Index::default());
        let outcome = catalog.search("streamio");
        assert!(outcome.apps.is_empty() && outcome.meant.is_none());
    }

    /// A store that takes the words as they are typed, letter by
    /// letter: the misspelt name finds nothing there, the right one does.
    struct Exact;
    impl Source for Exact {
        fn kind(&self) -> SourceKind {
            SourceKind::Web
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, query: &str, _: usize) -> Result<Vec<AppSummary>> {
            let app = AppSummary::new(AppId::new(SourceKind::Web, "stremio.example".to_string()), "Stremio");
            Ok(if query.eq_ignore_ascii_case("stremio") { vec![app] } else { Vec::new() })
        }
        fn search_hits_are_final(&self) -> Option<&'static str> {
            Some("Web app")
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, key: &str) -> Result<Vec<Release>> {
            Err(Error::NotFound(key.to_string()))
        }
    }

    /// On a TV with GitHub out of reach, "streamio" found nothing at all: the stores
    /// that did answer had nothing by that name, and were not asked for the right one.
    #[test]
    fn a_misspelt_name_that_finds_nothing_is_set_right_when_another_store_cannot_be_reached() {
        let platform = Platform::preset("android-tv").unwrap();
        let sources: Vec<Arc<dyn Source>> = vec![Arc::new(Exact), Arc::new(Down)];
        let mut catalog = Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default());
        catalog.essentials = false;
        let outcome = catalog.search("streamio");
        assert_eq!(outcome.meant.as_deref(), Some("Stremio"));
        assert_eq!(outcome.apps.first().map(|app| app.name.as_str()), Some("Stremio"));
        assert!(!outcome.errors.is_empty(), "the store that is down is still reported");
    }

    /// GitHub, with a project actually named "streamio" that has no file for this
    /// device (there are several: a Ruby library, a server run in Docker).
    struct Elsewhere;
    impl Source for Elsewhere {
        fn kind(&self) -> SourceKind {
            SourceKind::GitHub
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            Ok(vec![AppSummary::new(AppId::new(SourceKind::GitHub, "someone/streamio".to_string()), "streamio")])
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, _: &str) -> Result<Vec<Release>> {
            Ok(Vec::new())
        }
    }

    /// With apps for other devices shown, one of them carrying the misspelt name
    /// kept Stremio out of the first row: what cannot be installed here does not
    /// make the words typed a name the person could have meant to get.
    #[test]
    fn a_name_only_another_device_can_use_does_not_stop_a_misspelling_being_set_right() {
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let sources: Vec<Arc<dyn Source>> = vec![Arc::new(Forgiving), Arc::new(Elsewhere)];
        let mut catalog = Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default());
        catalog.essentials = false;
        catalog.show_everything = true;
        let outcome = catalog.search("streamio");
        assert_eq!(outcome.meant.as_deref(), Some("Stremio"));
        assert_eq!(outcome.apps.first().map(|app| app.name.as_str()), Some("Stremio"));
        assert!(outcome.apps.iter().any(|app| app.name == "streamio"), "still listed, last");
    }

    #[test]
    fn what_was_meant_comes_before_what_the_words_found() {
        let app = |key: &str| AppSummary::new(id(key), key);
        let meant = vec![app("flathub:org.mozilla.firefox"), app("flathub:io.gitlab.librewolf-community")];
        let found = vec![app("flathub:io.gitlab.librewolf-community"), app("flathub:app.zen_browser.zen")];
        let ids: Vec<String> = meant_first(meant, found).iter().map(|a| a.id.to_string()).collect();
        assert_eq!(
            ids,
            ["flathub:org.mozilla.firefox", "flathub:io.gitlab.librewolf-community", "flathub:app.zen_browser.zen"]
        );
    }

    #[test]
    fn a_search_that_describes_a_job_is_led_by_the_apps_for_it() {
        let mut catalog = demo("linux-x64-debian");
        catalog.essentials = true;
        let outcome = catalog.search("edit a pdf");
        assert_eq!(outcome.about.as_deref(), Some("PDF editors"));
        let names: Vec<&str> = outcome.apps.iter().take(2).map(|app| app.name.as_str()).collect();
        assert!(names.contains(&"PDF Arranger") || names.contains(&"Xournal++"), "{names:?}");
        // Reading one is another job.
        let outcome = catalog.search("read a pdf");
        assert_eq!(outcome.about.as_deref(), Some("PDF readers"));
        let names: Vec<&str> = outcome.apps.iter().take(2).map(|app| app.name.as_str()).collect();
        assert!(names.contains(&"Okular") || names.contains(&"Evince"), "{names:?}");
        // A recommendation, like the rest: gone when those are switched off.
        catalog.essentials = false;
        assert_eq!(catalog.search("edit a pdf").about, None);
    }

    #[test]
    fn details_offer_the_right_file_per_machine() {
        let app = "github:tidewave/tidewave";
        assert_eq!(best("windows-x64", app), "Tidewave-3.4.0-x64.msi");
        assert_eq!(best("linux-x64-debian", app), "tidewave_3.4.0_amd64.deb");
        assert_eq!(best("linux-x64-fedora", app), "tidewave-3.4.0-1.x86_64.rpm");
        assert_eq!(best("macos-arm64", app), "Tidewave-3.4.0-universal.dmg");
        assert_eq!(best("android-arm64", app), "tidewave-3.4.0-arm64-v8a.apk");
        assert_eq!(best("android-tv", app), "tidewave-3.4.0-androidtv-arm64-v8a.apk");
        assert_eq!(best("ios", app), "Tidewave-3.4.0.ipa");
    }

    #[test]
    fn every_listed_option_is_usable_and_hidden_ones_say_why() {
        for preset in crate::platform::PRESETS {
            let d = demo(preset).details(&id("github:tidewave/tidewave")).unwrap();
            let r = d.release.unwrap();
            assert!(!r.options.is_empty(), "{preset}");
            assert!(r.options.iter().all(|o| o.verdict.level != Level::Incompatible), "{preset}");
            assert!(!r.hidden.is_empty(), "{preset}");
            assert!(r.hidden.iter().all(|h| !h.reason.is_empty()), "{preset}");
            // Checksums never show up on either list.
            assert!(r.hidden.iter().all(|h| h.name != "SHA256SUMS"));
        }
    }

    #[test]
    fn app_without_a_build_for_this_machine_explains_itself() {
        let d = demo("linux-x64-debian").details(&id("github:winspect/winspect")).unwrap();
        assert!(d.unavailable_reason.unwrap().contains("Linux"));
        assert!(d.release.unwrap().options.is_empty());
    }

    #[test]
    fn a_missing_project_is_named_not_shown_as_a_url() {
        let error = demo("linux-x64-debian").details(&id("github:nobody/nothing")).unwrap_err();
        assert_eq!(error.to_string(), "GitHub has no project called “nobody/nothing”.");
        let error = demo("linux-x64-arch").details(&id("aur:no-such-package")).unwrap_err();
        assert_eq!(error.to_string(), "AUR has no package called “no-such-package”.");
    }

    #[test]
    fn the_stores_own_release_files_resolve_on_every_desktop() {
        use crate::model::{Asset, Release};
        // The names .github/workflows/release.yml produces.
        let names = [
            "bilby-v0.2.0-x86_64-unknown-linux-gnu.tar.gz",
            "bilby-v0.2.0-x86_64-pc-windows-msvc.zip",
            "bilby-v0.2.0-aarch64-apple-darwin.tar.gz",
            "SHA256SUMS",
        ];
        let release = Release {
            version: "v0.2.0".into(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: names
                .iter()
                .map(|n| Asset {
                    name: n.to_string(),
                    size: 1,
                    url: String::new(),
                    digest: None,
                    info: None,
                    adds_source: None,
                    classic: false,
                })
                .collect(),
        };
        let offered = |preset: &str| -> Vec<String> {
            demo(preset).resolve_release(&release).options.into_iter().map(|o| o.asset.name).collect()
        };
        assert_eq!(offered("linux-x64-debian"), [names[0]]);
        assert_eq!(offered("linux-x64-arch"), [names[0]]);
        assert_eq!(offered("windows-x64"), [names[1]]);
        assert_eq!(offered("windows-arm64"), [names[1]], "through emulation");
        assert_eq!(offered("macos-arm64"), [names[2]]);
        assert!(offered("macos-x64").is_empty(), "no Intel Mac build is published");
        assert!(offered("linux-arm64-debian").is_empty());
        assert!(offered("android-arm64").is_empty());
    }

    #[test]
    fn older_versions_with_a_build_are_listed() {
        let versions = |preset: &str| -> Vec<String> {
            let d = demo(preset).details(&id("github:kestrel-sh/kestrel")).unwrap();
            d.versions.into_iter().map(|r| r.version).collect()
        };
        assert_eq!(versions("linux-x64-debian"), ["v1.21.0", "v1.20.0"]);
        // The newest release has nothing for macOS, so it is not offered there at all.
        assert_eq!(versions("macos-arm64"), ["v1.20.0"]);
        assert!(demo("linux-x64-debian").details(&id("github:winspect/winspect")).unwrap().versions.is_empty());
    }

    #[test]
    fn an_app_has_one_name_wherever_it_shows() {
        // The repository is "kestrel"; the store's list calls it "Kestrel". Its page
        // says so even on a device whose home page does not show it.
        let phone = demo("android-arm64");
        assert_eq!(phone.details(&id("github:kestrel-sh/kestrel")).unwrap().summary.name, "Kestrel");
        let found = demo("linux-x64-debian").search("tidewave");
        let tidewave = found.apps.iter().find(|a| a.id.to_string() == "github:tidewave/tidewave").unwrap();
        assert_eq!(tidewave.name, "Tidewave");
    }

    #[test]
    fn falls_back_to_an_older_release_that_has_a_build() {
        // kestrel's newest release has no macOS files yet; the previous one does.
        let d = demo("macos-arm64").details(&id("github:kestrel-sh/kestrel")).unwrap();
        let r = d.release.unwrap();
        assert_eq!(r.version, "v1.20.0");
        assert!(d.unavailable_reason.is_none());
        let d = demo("linux-x64-debian").details(&id("github:kestrel-sh/kestrel")).unwrap();
        assert_eq!(d.release.unwrap().version, "v1.21.0");
    }

    #[test]
    fn what_is_most_used_leads_the_home_page_and_can_be_switched_off() {
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let mut catalog = Catalog::new(platform, Arc::new(crate::demo::DemoHttp), crate::demo::index());
        let rows = catalog.featured();
        assert_eq!(rows[0].title, crate::essentials::MOST_POPULAR);
        let first: Vec<String> = rows[0].apps.iter().map(|a| a.id.to_string()).collect();
        let all: Vec<String> = rows.iter().flat_map(|row| &row.apps).map(|app| app.id.to_string()).collect();
        assert!(all.contains(&"flathub:org.mozilla.firefox".to_string()), "the version this device can use: {all:?}");
        assert!(first.contains(&"web:youtube.com".to_string()) && first.contains(&"web:netflix.com".to_string()));
        assert!(rows.iter().any(|r| r.title == "Web browsers") && rows.iter().any(|r| r.title == "Games"));
        // A source switched off takes its apps out of these rows too.
        catalog.disabled = vec![SourceKind::Flathub];
        assert!(!catalog.featured().iter().flat_map(|r| &r.apps).any(|a| a.id.source == SourceKind::Flathub));
        catalog.disabled.clear();
        // Switched off: only what the sources and the starter list say.
        catalog.essentials = false;
        assert!(!catalog
            .featured()
            .iter()
            .any(|r| r.title == crate::essentials::MOST_POPULAR || r.title == "Web browsers"));
    }

    #[test]
    fn a_game_from_epic_has_an_update_only_where_the_account_says_so() {
        let c = demo("linux-x64-debian");
        let game = c.search("Saltmarsh Couriers").apps.into_iter().find(|a| a.id.source == SourceKind::Epic);
        let id = game.unwrap().id;
        let unknown = c.check_update(&id, "1.2");
        assert!(matches!(&unknown, UpdateStatus::Unknown(why) if why.contains("Sign in to Epic")), "{unknown:?}");
        let own = |build: &str| crate::account::EpicGame {
            app: "Salt".into(),
            namespace: id.key.clone(),
            title: "Saltmarsh Couriers".into(),
            windows: Some(build.into()),
            ..Default::default()
        };
        c.set_epic_owned(vec![own("1.2")]);
        assert_eq!(c.check_update(&id, "1.2"), UpdateStatus::UpToDate);
        c.set_epic_owned(vec![own("1.3")]);
        assert!(matches!(c.check_update(&id, "1.2"), UpdateStatus::Available { version, .. } if version == "1.3"));
    }

    #[test]
    fn update_checks() {
        let c = demo("linux-x64-debian");
        let app = id("github:kestrel-sh/kestrel");
        assert_eq!(c.check_update(&app, "v1.21.0"), UpdateStatus::UpToDate);
        assert_eq!(c.check_update(&app, "v9.0.0"), UpdateStatus::UpToDate, "never offer a downgrade");
        assert_eq!(
            c.check_update(&app, "v1.20.0"),
            UpdateStatus::Available { version: "v1.21.0".into(), label: "Portable archive · x86_64".into() }
        );
        // On macOS the newest release has no files, so v1.20.0 is still the latest that works.
        assert_eq!(demo("macos-arm64").check_update(&app, "v1.20.0"), UpdateStatus::UpToDate);
        assert!(matches!(c.check_update(&id("github:nobody/nothing"), "v1"), UpdateStatus::Unknown(_)));

        let many =
            c.check_updates(&[(app.clone(), "v1.20.0".into()), (id("github:tidewave/tidewave"), "v3.4.0".into())]);
        assert!(matches!(many[0], UpdateStatus::Available { .. }));
        assert_eq!(many[1], UpdateStatus::UpToDate);
    }

    #[test]
    fn a_finished_releases_own_test_builds_come_after_its_finished_files() {
        use crate::model::{Asset, Release};
        let offered = |names: &[&str], prerelease: bool| -> Vec<String> {
            let release = Release {
                version: "2026.6".into(),
                published: String::new(),
                prerelease,
                downloads: None,
                notes: String::new(),
                assets: names
                    .iter()
                    .map(|name| Asset {
                        name: name.to_string(),
                        size: 1,
                        url: String::new(),
                        digest: None,
                        info: None,
                        adds_source: None,
                        classic: false,
                    })
                    .collect(),
            };
            demo("linux-x64-debian").resolve_release(&release).options.into_iter().map(|o| o.asset.name).collect()
        };
        let (finished, beta) = ("MullvadVPN-2026.6_amd64.deb", "MullvadVPN-2026.6-beta1_amd64.deb");
        assert!(beta < finished, "by name alone the test build would lead");
        assert_eq!(offered(&[beta, finished], false), [finished, beta]);
        assert_eq!(offered(&[beta], false), [beta], "still offered where there is nothing else");
        assert_eq!(offered(&[beta, finished], true), [beta, finished], "all of a test release is a test build");
    }

    #[test]
    fn prereleases_are_opt_in() {
        use crate::model::{Asset, Release};
        let release = |version: &str, prerelease: bool| Release {
            version: version.to_string(),
            published: String::new(),
            prerelease,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: "app-x86_64.AppImage".into(),
                size: 1,
                url: String::new(),
                digest: None,
                info: None,
                adds_source: None,
                classic: false,
            }],
        };
        let releases = [release("v2.0.0-beta.1", true), release("v1.9.0", false)];
        let mut c = demo("linux-x64-debian");
        assert_eq!(c.pick_release(&releases).0.unwrap().version, "v1.9.0");
        c.include_prereleases = true;
        assert_eq!(c.pick_release(&releases).0.unwrap().version, "v2.0.0-beta.1");
        // A project that only ever ships pre-releases is still installable by default.
        c.include_prereleases = false;
        assert_eq!(c.pick_release(&releases[..1]).0.unwrap().version, "v2.0.0-beta.1");
    }

    #[test]
    fn a_program_only_in_windows_app_packages_says_that_is_why() {
        use crate::model::{Asset, Release};
        let release = |names: &[&str]| Release {
            version: "1.0".to_string(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: names
                .iter()
                .map(|name| Asset {
                    name: name.to_string(),
                    size: 1,
                    url: String::new(),
                    digest: None,
                    info: None,
                    adds_source: None,
                    classic: false,
                })
                .collect(),
        };
        let why = |c: &Catalog, names: &[&str]| c.pick_release(&[release(names)]).1;
        let mut c = demo("linux-x64-debian");
        // Where no Windows program is set up, how this one is packed is beside the point.
        let general = why(&c, &["app-x64.msix"]).unwrap();
        assert!(general.starts_with("None of the files"), "{general}");
        c.platform.linux.as_mut().unwrap().windows = true;
        assert_eq!(why(&c, &["app-x64.msix"]).as_deref(), Some(crate::compat::MSIX_NOT_HERE));
        assert_eq!(why(&c, &["app-x64.msix", "app-macos.dmg"]).unwrap(), general, "not the only reason");
        assert_eq!(why(&c, &["app-x64.msix", "app-setup-x64.exe"]), None);
    }

    #[test]
    fn the_highest_version_is_offered_not_the_first_listed() {
        use crate::model::{Asset, Release};
        let release = |version: &str| Release {
            version: version.to_string(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: "app-x86_64.AppImage".into(),
                size: 1,
                url: String::new(),
                digest: None,
                info: None,
                adds_source: None,
                classic: false,
            }],
        };
        // A fix for the old line, published after the new one, comes first in the list.
        let releases = [release("v1.9.5"), release("v2.0.0"), release("v1.9.4")];
        let c = demo("linux-x64-debian");
        assert_eq!(c.pick_release(&releases).0.unwrap().version, "v2.0.0");
        // And the page's list of versions in the same order, so that what it calls the
        // newest is what it offers (it called Godot 4.7.2 older than 3.6.3).
        let listed: Vec<&str> =
            by_version(&releases.iter().collect::<Vec<_>>()).iter().map(|r| r.version.as_str()).collect();
        assert_eq!(listed, ["v2.0.0", "v1.9.5", "v1.9.4"]);
        // A release candidate out for the next version does not make the newest real
        // one "older": the page lists real versions first, as the choice is made.
        let mut candidate = release("v3.0.0-rc1");
        candidate.prerelease = true;
        let with_candidate = [candidate, release("v2.0.0"), release("v1.9.5")];
        let listed: Vec<&str> = as_listed(&with_candidate, false).iter().map(|r| r.version.as_str()).collect();
        assert_eq!(listed, ["v2.0.0", "v1.9.5", "v3.0.0-rc1"]);
        assert_eq!(c.pick_release(&with_candidate).0.unwrap().version, "v2.0.0");
        assert_eq!(as_listed(&with_candidate, true)[0].version, "v3.0.0-rc1");
        // Where a version cannot be read, the source's own order stands.
        let odd = [release("nightly"), release("v2.0.0")];
        assert_eq!(c.pick_release(&odd).0.unwrap().version, "nightly");
    }

    #[test]
    fn a_project_of_several_programs_offers_each_its_own_updates() {
        use crate::model::{Asset, Release};
        let release = |version: &str, published: &str, files: &[&str]| Release {
            version: version.to_string(),
            published: published.to_string(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: files.iter().map(|name| Asset { name: name.to_string(), size: 1, ..Asset::default() }).collect(),
        };
        let cli = release("cli-v2025.12.0", "2025-12-03", &["hbr-linux-2025.12.0.zip", "hbr-windows-2025.12.0.zip"]);
        let desktop = release(
            "desktop-v2025.11.2",
            "2025-11-20",
            &["Harbor-2025.11.2-x86_64.AppImage", "harbor_2025.11.2_amd64.deb", "Harbor-Installer-2025.11.2.exe"],
        );
        let older = release("desktop-v2025.11.0", "2025-11-02", &["Harbor-2025.11.0-x86_64.AppImage"]);
        let both = [cli.clone(), desktop.clone(), older.clone()];
        for preset in ["linux-x64-debian", "windows-x64"] {
            let c = demo(preset);
            let picked = |installed: Option<&str>| c.pick_release_for(&both, installed).0.unwrap().version;
            assert_eq!(picked(None), "desktop-v2025.11.2", "the program with an installer");
            assert_eq!(picked(Some("desktop-v2025.11.2")), "desktop-v2025.11.2", "its own newest");
            assert_eq!(picked(Some("cli-v2025.11.0")), "cli-v2025.12.0", "the tool, to who has the tool");
        }
        let c = demo("linux-x64-debian");
        let version = |releases: &[Release], installed: Option<&str>| {
            c.pick_release_for(releases, installed).0.map(|picked| picked.version).unwrap()
        };
        // The one with the installer, given up years ago, is not brought back.
        let long_ago = release("desktop-v1.0", "2019-01-01", &["Harbor-1.0-x86_64.AppImage"]);
        assert_eq!(version(&[cli.clone(), long_ago], None), "cli-v2025.12.0");
        // A project that only changed how it names its releases is one program.
        let renamed = release("v2026.1", "2026-01-10", &["Harbor-2026.1-x86_64.AppImage"]);
        let all = [renamed, cli, desktop, older];
        assert_eq!(version(&all, None), "v2026.1");
        assert_eq!(version(&all, Some("desktop-v2025.11.2")), "v2026.1");
        // Tags without files beside it change nothing.
        let mut mixed = all.to_vec();
        mixed.insert(0, release("docs-v9.0", "2026-02-01", &[]));
        assert_eq!(version(&mixed[..3], Some("desktop-v2025.11.2")), "v2026.1");
        assert_eq!(version(&[mixed[0].clone(), both[0].clone(), both[1].clone()], None), "desktop-v2025.11.2");
        // Builds named after commits: the source's own order, the newest first.
        let build = |tag: &str| release(tag, "", &["rpcs3-linux64.AppImage"]);
        let (new, old) =
            ("build-10714e5f6158ae72c1cd444dda3d524ce29b156b", "build-63128b42f1cf3d6b2ac2e5a7b2a12abf029a32e4");
        assert_eq!(version(&[build(new), build(old)], Some(old)), new);
        // A beta marked by nothing but its name is not offered over what followed it.
        let plain = |tag: &str| release(tag, "", &["harbor-x86_64.AppImage"]);
        assert_eq!(version(&[plain("2.0b3"), plain("2.0")], Some("2.0b3")), "2.0");
        assert_eq!(version(&[plain("3.5a"), plain("3.5")], Some("3.5")), "3.5a");
    }

    /// A project on GitHub that publishes three apps, two of them for Android.
    struct Lamps;
    impl Lamps {
        fn all() -> Vec<Release> {
            let release = |version: &str, files: &[&str]| Release {
                version: version.to_string(),
                published: "2026-12-01".into(),
                prerelease: false,
                downloads: Some(files.len() as u64),
                notes: String::new(),
                assets: files
                    .iter()
                    .map(|name| crate::model::Asset {
                        name: name.to_string(),
                        size: 1,
                        digest: Some(format!("sha256:{}", "ab".repeat(32))),
                        ..Default::default()
                    })
                    .collect(),
            };
            vec![
                release("wall-v3.0", &["lamps-wall-3.0.apk"]),
                release("cli-v0.4", &["lamps-cli-linux-amd64.tar.gz"]),
                release("desk-v1.2", &["lamps-desk-1.2.apk", "lamps-desk-1.2-x86_64.AppImage"]),
                release("desk-v1.1", &["lamps-desk-1.1.apk", "lamps-desk-1.1-x86_64.AppImage"]),
            ]
        }
    }
    impl Source for Lamps {
        fn kind(&self) -> SourceKind {
            SourceKind::GitHub
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            Ok(vec![self.summary("ann/lamps")?])
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            let mut app = AppSummary::new(AppId::new(SourceKind::GitHub, key), "lamps");
            app.homepage = "https://github.com/ann/lamps".into();
            Ok(app)
        }
        fn releases(&self, key: &str) -> Result<Vec<Release>> {
            match key.split_once('#') {
                Some((project, word)) => {
                    crate::several::of_word(project, word, Lamps::all()).ok_or_else(|| Error::NotFound(key.to_string()))
                }
                None => Ok(Lamps::all()),
            }
        }
    }

    #[test]
    fn a_projects_several_apps_are_found_each_by_itself() {
        let on = |preset: &str| {
            let platform = Platform::preset(preset).unwrap();
            let sources: Vec<Arc<dyn Source>> = vec![Arc::new(Lamps)];
            Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default())
        };
        let found = |catalog: &Catalog| -> Vec<(String, String, String)> {
            let apps = catalog.search("lamps").apps;
            let mut found: Vec<_> = apps
                .into_iter()
                .filter(|app| app.id.source == SourceKind::GitHub)
                .map(|app| (app.id.key.clone(), app.name.clone(), app.version.unwrap_or_default()))
                .collect();
            found.sort();
            found
        };
        let app = |key: &str, name: &str, version: &str| (key.to_string(), name.to_string(), version.to_string());
        let (phone, computer) = (on("android-arm64"), on("linux-x64-debian"));
        let desk = app("ann/lamps#desk", "Lamps Desk", "desk-v1.2");
        assert_eq!(found(&phone), [desk.clone(), app("ann/lamps#wall", "Lamps Wall", "wall-v3.0")]);
        assert_eq!(found(&computer), [app("ann/lamps#cli", "Lamps CLI", "cli-v0.4"), desk]);

        // Its page and its updates are of that app alone.
        let id = |key: &str| AppId::new(SourceKind::GitHub, key);
        let versions = |details: AppDetails| details.versions.into_iter().map(|v| v.version).collect::<Vec<_>>();
        let page = phone.details(&id("ann/lamps#desk")).unwrap();
        assert_eq!((page.summary.downloads, page.release.as_ref().unwrap().version.as_str()), (Some(4), "desk-v1.2"));
        assert_eq!(versions(page), ["desk-v1.2", "desk-v1.1"]);
        assert_eq!(phone.check_update(&id("ann/lamps#desk"), "desk-v1.2"), UpdateStatus::UpToDate);
        let newer = phone.check_update(&id("ann/lamps#desk"), "desk-v1.1");
        assert!(matches!(newer, UpdateStatus::Available { version, .. } if version == "desk-v1.2"));

        // Installed before each had a page: it gets the page of the app that it is.
        let whole = id("ann/lamps");
        for (installed, now) in [("desk-v1.1", "ann/lamps#desk"), ("wall-v2.0", "ann/lamps#wall")] {
            let details = phone.details_for(&whole, Some(installed)).unwrap();
            assert_eq!(details.summary.id, id(now), "{installed}");
            let word = now.rsplit('#').next().unwrap();
            assert!(versions(details).iter().all(|version| version.starts_with(word)));
        }
        // Where only its address was opened, the id stays; what is told is of one app
        // all the same.
        let details = phone.details(&whole).unwrap();
        assert_eq!(details.summary.id, whole);
        assert_eq!(versions(details), ["wall-v3.0"]);
        // Where nothing says which it is, it is offered none of them.
        for unknown in ["2.0", "1.1", "torch-v0.1"] {
            let details = phone.details_for(&whole, Some(unknown)).unwrap();
            assert_eq!((details.summary.id, details.release.is_none()), (whole.clone(), true), "{unknown}");
            assert_eq!(details.unavailable_reason.as_deref(), Some(NOT_AMONG_THEM));
            assert!(matches!(phone.check_update(&whole, unknown), UpdateStatus::Unknown(_)), "{unknown}");
        }
    }

    /// One of a project's apps is here for Android, under the project's own id. That says
    /// nothing of another of its apps, which is here as the version for Linux.
    #[test]
    fn a_projects_android_app_does_not_make_its_other_apps_ones() {
        let sources: Vec<Arc<dyn Source>> = vec![Arc::new(Lamps)];
        let catalog = Catalog::with_sources(with_teacake(), Arc::new(crate::demo::DemoHttp), sources, Index::default());
        let id = |key: &str| AppId::new(SourceKind::GitHub, key);
        let here = |package: &str, file: &str| {
            let (id, package) = ("github:ann/lamps".to_string(), package.to_string());
            catalog.know_android_here(vec![AndroidHere { id, package, file: file.to_string(), droidloom: false }]);
        };
        let files = |details: AppDetails| -> Vec<String> {
            details.release.unwrap().options.into_iter().map(|option| option.asset.name).collect()
        };
        let desk = id("ann/lamps#desk");
        let (apk, image) = ("lamps-desk-1.2.apk", "lamps-desk-1.2-x86_64.AppImage");
        here("org.example.lamps.wall", "lamps-wall-2.0.apk");
        assert_eq!(files(catalog.details_for(&desk, Some("desk-v1.1")).unwrap()), [image]);
        let update = catalog.check_update(&desk, "desk-v1.1");
        assert!(matches!(update, UpdateStatus::Available { label, .. } if label.contains("AppImage")));
        let refused = |format| catalog.kept_from_installing(&desk, true, format);
        assert_eq!((refused(Format::Apk), refused(Format::AppImage)), (Some(crate::compat::HAVE_ANOTHER), None));
        // Its own page, where it is the very app that is here under the project's id.
        let page = || catalog.details_here(&desk, &[(id("ann/lamps"), "desk-v1.1".to_string())]).unwrap();
        here("org.example.lamps.desk", "lamps-desk-1.1.apk");
        let (details, known) = page();
        assert_eq!((files(details), known), (vec![apk.to_string()], Some(id("ann/lamps"))));
        // Named by a library from another device, it holds nothing back.
        here("", "lamps-desk-1.1.apk");
        assert_eq!(files(page().0), [image, apk]);
    }

    #[test]
    fn an_app_that_is_here_is_known_by_either_address() {
        let platform = Platform::preset("android-arm64").unwrap();
        let sources: Vec<Arc<dyn Source>> = vec![Arc::new(Lamps)];
        let phone = Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default());
        let id = |key: &str| AppId::new(SourceKind::GitHub, key);
        // The id its page has, the one its entry is to follow it from, and what is offered.
        let page = |asked: &str, here: &[(&str, &str)]| {
            let here: Vec<_> = here.iter().map(|(key, version)| (id(key), version.to_string())).collect();
            let (details, known) = phone.details_here(&id(asked), &here).unwrap();
            (details.summary.id.key, known.map(|known| known.key), details.release.unwrap().version)
        };
        let told = |id: &str, known: Option<&str>, version: &str| (id.into(), known.map(String::from), version.into());
        let (whole, desk, wall) = ("ann/lamps", "ann/lamps#desk", "ann/lamps#wall");
        // Its own page, and it is here under the project's address.
        assert_eq!(page(desk, &[(whole, "desk-v1.1")]), told(desk, Some(whole), "desk-v1.2"));
        // The project's address, and the app that offers is here under its own.
        assert_eq!(page(whole, &[(wall, "wall-v2.0")]), told(wall, None, "wall-v3.0"));
        // Another app of the project is another app.
        assert_eq!(page(desk, &[(whole, "wall-v3.0")]), told(desk, None, "desk-v1.2"));
        assert_eq!(page(desk, &[(wall, "wall-v3.0")]), told(desk, None, "desk-v1.2"));
        assert_eq!(page(whole, &[(desk, "desk-v1.1")]), told(whole, None, "wall-v3.0"));
        // Here under the very id that was asked for, and nothing here at all.
        assert_eq!(page(desk, &[(desk, "desk-v1.1")]), told(desk, None, "desk-v1.2"));
        assert_eq!(page(desk, &[]), told(desk, None, "desk-v1.2"));
        // The same in Family mode with an age, where only what is here is still found.
        let mut phone = phone;
        (phone.parental.family_mode, phone.parental.up_to_age) = (true, Some(12));
        let page = |asked: &str, here: &str, version: &str| {
            let found = phone.details_here(&id(asked), &[(id(here), version.to_string())]);
            found.map(|(details, _)| details.summary.id.key).ok()
        };
        assert_eq!(page(desk, whole, "desk-v1.1").as_deref(), Some(desk));
        assert_eq!(page(whole, wall, "wall-v2.0").as_deref(), Some(wall));
        assert_eq!(page(desk, desk, "desk-v1.1").as_deref(), Some(desk));
        assert_eq!(page(desk, wall, "wall-v3.0"), None, "another app of the project");
        assert_eq!(page(whole, desk, "desk-v1.1"), None);
        assert!(phone.details_here(&id(desk), &[]).is_err());
    }

    #[test]
    fn search_only_returns_installable_apps() {
        let on = |preset: &str, q: &str| -> Vec<String> {
            demo(preset).search(q).apps.into_iter().map(|a| a.id.to_string()).collect()
        };
        // "monitor" matches a macOS-only and a Windows-only app.
        assert_eq!(on("macos-arm64", "monitor"), vec!["github:barley/barley"]);
        assert_eq!(on("windows-x64", "monitor"), vec!["github:winspect/winspect"]);
        assert!(on("android-arm64", "monitor").is_empty());
        assert_eq!(demo("android-arm64").search("monitor").hidden, 2);
    }

    #[test]
    fn aur_only_appears_on_arch() {
        let sources = |preset: &str| -> Vec<SourceKind> {
            demo(preset).search("lumen").apps.into_iter().map(|a| a.id.source).collect()
        };
        assert_eq!(sources("linux-x64-arch"), vec![SourceKind::GitHub, SourceKind::Aur, SourceKind::Aur]);
        assert_eq!(sources("linux-x64-debian"), vec![SourceKind::GitHub]);
        assert_eq!(sources("windows-x64"), vec![SourceKind::GitHub]);
        assert!(demo("linux-x64-debian").details(&id("aur:lumen-bin")).is_err());

        let d = demo("linux-x64-arch").details(&id("aur:lumen-bin")).unwrap();
        let r = d.release.unwrap();
        assert_eq!(r.options[0].info.format, Format::AurBuild);
        assert_eq!(
            r.options[0].plan.command.as_deref(),
            Some("git clone https://aur.archlinux.org/lumen-bin.git && cd lumen-bin && makepkg -si")
        );
    }

    #[test]
    fn featured_is_filtered_and_tv_gets_its_own_row() {
        let titles = |preset: &str| -> Vec<String> { demo(preset).featured().into_iter().map(|s| s.title).collect() };
        assert_eq!(titles("android-tv")[0], "Made for TV");
        assert_eq!(titles("steam-deck")[0], "Works on handhelds");
        assert!(!titles("windows-x64").contains(&"Made for TV".to_string()));
        assert!(titles("linux-x64-arch").contains(&"Arch User Repository".to_string()));
        assert!(!titles("linux-x64-debian").contains(&"Arch User Repository".to_string()));
        for preset in crate::platform::PRESETS {
            let catalog = demo(preset);
            // Everything Discover lists must really have a file for this machine.
            for section in catalog.featured() {
                for app in section.apps {
                    let d = catalog.details(&app.id).unwrap();
                    assert!(d.unavailable_reason.is_none(), "{preset}: {} listed but not installable", app.id);
                }
            }
        }
    }

    /// A source that answers each name with what it is told to, after a while, and notes
    /// what it is asked.
    struct Told {
        kind: SourceKind,
        after: std::time::Duration,
        answers: Vec<(&'static str, AppSummary)>,
        asked: std::sync::Mutex<Vec<String>>,
    }

    impl Told {
        fn new(kind: SourceKind, millis: u64, answers: Vec<(&'static str, AppSummary)>) -> Arc<Told> {
            Arc::new(Told { kind, after: std::time::Duration::from_millis(millis), answers, asked: Default::default() })
        }
        fn note(&self, what: &str) {
            std::thread::sleep(self.after);
            self.asked.lock().unwrap().push(what.to_string());
        }
    }

    impl Source for Told {
        fn kind(&self) -> SourceKind {
            self.kind
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, query: &str, _: usize) -> Result<Vec<AppSummary>> {
            self.note(query);
            if query == "Broken" {
                return Err(Error::Network(query.to_string()));
            }
            Ok(self.answers.iter().filter(|(name, _)| *name == query).map(|(_, app)| app.clone()).collect())
        }
        fn collections(&self, _: usize) -> Vec<(String, Vec<AppSummary>)> {
            self.note("collections");
            assert!(self.kind != SourceKind::Snap, "a source that fails has no rows, and takes none from the others");
            self.answers.iter().map(|(name, app)| (name.to_string(), vec![app.clone()])).collect()
        }
        fn packagings(&self, key: &str) -> Vec<AppSummary> {
            let packages = self.answers.iter().filter(|(_, app)| app.id.source == SourceKind::Aur);
            packages.map(|(_, app)| app.clone()).filter(|app| app.id.key != key).collect()
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, key: &str) -> Result<Vec<Release>> {
            Err(Error::NotFound(key.to_string()))
        }
    }

    /// A store that gives these away: each game, and until when.
    struct Giving(SourceKind, Vec<crate::giveaways::Giveaway>);

    impl Source for Giving {
        fn kind(&self) -> SourceKind {
            self.0
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            Ok(Vec::new())
        }
        fn giveaways(&self, limit: usize) -> Vec<crate::giveaways::Giveaway> {
            self.1.iter().take(limit).cloned().collect()
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, key: &str) -> Result<Vec<Release>> {
            Err(Error::NotFound(key.to_string()))
        }
    }

    #[test]
    fn what_stores_give_away_is_one_list_kept_to_the_rules_of_home() {
        use crate::giveaways::Giveaway;
        let given = |key: &str, until: u64, change: fn(&mut AppSummary)| {
            let mut app = AppSummary::new(id(key), key);
            app.min_age = Some(3);
            change(&mut app);
            Giveaway { app, until: Some(until) }
        };
        let far = 4_000_000_000;
        let epic = vec![
            given("epic:aa", far, |_| {}),
            given("epic:bb", far, |app| app.adult = true),
            given("epic:cc", 1_000, |_| {}),
            given("epic:dd", far + 1, |app| app.min_age = Some(18)),
        ];
        let steam = vec![
            given("steam:1", far + 2, |_| {}),
            given("steam:2", far, |app| app.installed_version = Some("installed".to_string())),
        ];
        let sources: Vec<Arc<dyn Source>> =
            vec![Arc::new(Giving(SourceKind::Epic, epic)), Arc::new(Giving(SourceKind::Steam, steam))];
        let platform = Platform::preset("linux-x64-arch").unwrap();
        let mut catalog = Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default());
        let said = |catalog: &Catalog| -> Vec<(String, Option<u64>)> {
            catalog.giveaways(10).into_iter().map(|one| (one.app.id.to_string(), one.until)).collect()
        };
        let of = |list: &[(&str, u64)]| -> Vec<(String, Option<u64>)> {
            list.iter().map(|(id, until)| (id.to_string(), Some(*until))).collect()
        };
        // In turn; without what is for adults, what is over, and what is here already.
        assert_eq!(said(&catalog), of(&[("epic:aa", far), ("steam:1", far + 2), ("epic:dd", far + 1)]));
        // Three are three, whatever was left out before them.
        assert_eq!(catalog.giveaways(3).len(), 3);
        catalog.set_parental(crate::parental::Policy { family_mode: true, up_to_age: Some(12), ..Default::default() });
        assert_eq!(said(&catalog), of(&[("epic:aa", far), ("steam:1", far + 2)]));
    }

    fn listed_by(sources: &[Arc<Told>]) -> Catalog {
        let sources = sources.iter().map(|source| source.clone() as Arc<dyn Source>).collect();
        let platform = Platform::preset("linux-x64-arch").unwrap();
        Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default())
    }

    fn from(id_: &str, name: &str, homepage: &str) -> AppSummary {
        let mut app = AppSummary::new(id(id_), name);
        app.homepage = homepage.to_string();
        app
    }

    /// Those that answer with no release at all: a Mac app that says itself where its newer
    /// versions are, a project that never published one, and lists that lead to others' files.
    struct NoReleases(SourceKind);
    impl Source for NoReleases {
        fn kind(&self) -> SourceKind {
            self.0
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            Ok(Vec::new())
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Ok(AppSummary::new(AppId::new(self.0, key.to_string()), "Harbor"))
        }
        fn releases(&self, _: &str) -> Result<Vec<Release>> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn why_a_source_answers_with_no_release_is_said_for_what_it_is() {
        use SourceKind::*;
        let platform = Platform::preset("macos-arm64").unwrap();
        let sources: Vec<Arc<dyn Source>> =
            [Sparkle, GitHub, DebGet, AppImageHub, Obtainium, Scoop].map(|kind| Arc::new(NoReleases(kind)) as _).into();
        let catalog = Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default());
        let said = |id: &str| {
            let details = catalog.details_for(&AppId::parse(id).unwrap(), Some("1.0")).unwrap();
            details.unavailable_reason.unwrap_or_default()
        };
        assert_eq!(said("sparkle:example.harbor.mac"), NEWEST_HERE);
        assert_ne!(said("github:harbor/harbor"), NEWEST_HERE);
        // A list of other makers' apps has none for this device; the project may have.
        for list in ["debget:harbor", "appimage:Harbor", "obtainium:org.example.harbor", "scoop:extras/harbor"] {
            assert_eq!(said(list), NOTHING_FOR_HERE, "{list}");
        }
        let status = catalog.check_update(&AppId::parse("sparkle:example.harbor.mac").unwrap(), "1.0");
        assert!(matches!(status, UpdateStatus::UpToDate), "{status:?}");
    }

    #[test]
    fn a_project_gone_from_a_kept_list_is_no_fault_of_the_search() {
        for (kind, app, fault) in
            [(SourceKind::AppImageHub, "appimage:Harbor", false), (SourceKind::GitHub, "github:harbor/harbor", true)]
        {
            let source = Told::new(kind, 0, vec![("Harbor", from(app, "Harbor", ""))]);
            let answer = listed_by(std::slice::from_ref(&source)).answer_of(source.as_ref(), "Harbor");
            assert_eq!((answer.hits.len(), answer.error.is_some()), (0, fault), "{app}");
            assert_eq!(answer.left_out, if fault { vec![] } else { vec!["Harbor".to_string()] });
        }
    }

    #[test]
    fn the_sources_rows_come_in_the_sources_order_whichever_answers_first() {
        let row = |title, id: &str| vec![(title, from(id, title, ""))];
        let slow = Told::new(SourceKind::Flathub, 150, row("Slow", "flathub:org.example.Slow"));
        let failing = Told::new(SourceKind::Snap, 0, row("Failing", "snap:failing"));
        let quick = Told::new(SourceKind::Homebrew, 0, row("Quick", "brew:quick"));
        let catalog = listed_by(&[slow.clone(), failing, quick.clone()]);
        let titles: Vec<String> = catalog.collections(4).into_iter().map(|row| row.title).collect();
        assert_eq!(titles, ["Slow", "Quick"]);
        for source in [slow, quick] {
            assert_eq!(*source.asked.lock().unwrap(), ["collections"], "each asked once");
        }
    }

    /// Another system's store: found only because everything is shown.
    struct Foreign;
    impl Source for Foreign {
        fn kind(&self) -> SourceKind {
            SourceKind::Homebrew
        }
        fn available_on(&self, _: &Platform) -> bool {
            false
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            Ok(Vec::new())
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            let min_age = Some(if key == "older" { 16 } else { 7 });
            Ok(AppSummary { min_age, ..AppSummary::new(AppId::new(SourceKind::Homebrew, key), key) })
        }
        fn releases(&self, _: &str) -> Result<Vec<Release>> {
            Ok(Vec::new())
        }
    }

    /// Showing what is for other systems shows no page of what is rated for older than
    /// Family mode's age.
    #[test]
    fn a_page_of_another_systems_store_keeps_to_family_modes_age() {
        let mut catalog = Catalog::with_sources(
            Platform::preset("linux-x64-debian").unwrap(),
            Arc::new(crate::demo::DemoHttp),
            vec![Arc::new(Foreign)],
            Index::default(),
        );
        catalog.show_everything = true;
        let page = |catalog: &Catalog, key: &str| catalog.details(&AppId::new(SourceKind::Homebrew, key));
        assert!(page(&catalog, "older").unwrap().unavailable_reason.is_some());
        catalog.parental.family_mode = true;
        catalog.parental.up_to_age = Some(12);
        assert!(page(&catalog, "older").unwrap_err().to_string().contains("Family mode"));
        assert!(page(&catalog, "younger").is_ok());
    }

    /// GitHub, GitLab and Codeberg say of nothing for whom it is: with an age chosen, only
    /// what people picked is offered from there. What is installed can still be updated.
    #[test]
    fn with_an_age_chosen_what_nobody_vouches_for_is_not_offered() {
        let mut catalog = demo("linux-x64-debian");
        let id = AppId::parse("github:kestrel-sh/kestrel").unwrap();
        let found = |catalog: &Catalog| catalog.search("kestrel").apps.iter().any(|app| app.id == id);
        catalog.parental.family_mode = true;
        assert!(found(&catalog) && catalog.details(&id).is_ok(), "no age chosen");
        catalog.parental.up_to_age = Some(12);
        assert!(!found(&catalog));
        assert!(catalog.details(&id).unwrap_err().to_string().contains("Family mode"));
        assert!(catalog.details_for(&id, Some("0.0.1")).is_ok(), "installed already");
        let vouched = |id: &str| !catalog.left_out(&AppSummary::new(AppId::parse(id).unwrap(), "An app"));
        assert!(vouched("github:localsend/localsend") && vouched("github:OnCrumpet/Crumpet-Browser"));
        assert!(vouched("flathub:org.x.Aged") && !vouched("gitlab:ann/lamps") && !vouched("codeberg:ann/lamps"));
        for list in ["appimage:Lamps", "obtainium:org.example.lamps", "debget:lamps", "scoop:extras/lamps"] {
            assert!(!vouched(list), "{list}");
        }
        assert!(vouched("github:LocalSend/LocalSend"), "whatever capitals");
        assert!(vouched("github:oncrumpet/not-on-the-list") && !vouched("github:oncrumpet-fake/crumpet"));
        // A project's own word on its age vouches for nothing, and can make it older.
        let aged = |age| AppSummary { min_age: Some(age), ..AppSummary::new(id.clone(), "An app") };
        assert!(catalog.left_out(&aged(0)) && catalog.for_this_family(&aged(18), true).is_err());
        // An age that was chosen says nothing once Family mode is off.
        catalog.parental.family_mode = false;
        assert!(found(&catalog) && catalog.details(&id).is_ok());
    }

    /// Lists that anybody's app can get on are gone through for what says it gets round a
    /// licence, in a search and one by one.
    #[test]
    fn a_kept_lists_entry_that_says_it_gets_round_a_licence_is_not_listed() {
        for id in ["appimage:Harbor", "obtainium:org.example.harbor", "debget:harbor", "scoop:extras/harbor"] {
            let plain = AppSummary::new(AppId::parse(id).unwrap(), "Harbor");
            let round = AppSummary { summary: "Harbor with premium features unlocked".into(), ..plain.clone() };
            for (app, there) in [(plain, true), (round, false)] {
                let list = Told::new(app.id.source, 0, vec![("Harbor", app.clone())]);
                let source = list.clone();
                let catalog = listed_by(&[list]);
                let answer = catalog.answer_of(source.as_ref(), "Harbor");
                assert_eq!(!answer.hits.is_empty() || answer.hidden > 0 || answer.error.is_some(), there, "{id}");
                // (Asked for its files, this source has none to tell of.)
                assert_eq!(catalog.check(source.as_ref(), app).is_err(), there, "{id}");
            }
        }
    }

    /// What is installed goes on getting its updates though its words were read as being for
    /// adults. What a store marks so, or is rated too old, is refused as ever.
    #[test]
    fn what_is_installed_is_refused_only_for_a_stores_own_mark() {
        let mut catalog = demo("linux-x64-debian");
        catalog.parental.family_mode = true;
        catalog.parental.up_to_age = Some(12);
        let app = |id: &str| AppSummary::new(AppId::parse(id).unwrap(), "An app");
        let own_words = [
            "github:ann/harbor",
            "gitlab:ann/harbor",
            "codeberg:ann/harbor",
            "aur:quayside",
            "appimage:Harbor",
            "obtainium:org.example.harbor",
            "debget:harbor",
            "scoop:extras/harbor",
        ];
        for by_words in own_words {
            let speaks = AppSummary { restricted: true, ..app(by_words) };
            assert!(catalog.for_this_family(&speaks, true).is_ok(), "{by_words}");
            assert!(catalog.for_this_family(&speaks, false).is_err(), "{by_words}");
        }
        let marked = AppSummary { restricted: true, ..app("fdroid:org.example.Harbor") };
        let adult = AppSummary { adult: true, ..app("github:ann/harbor") };
        let older = AppSummary { min_age: Some(16), ..app("flathub:org.example.Harbor") };
        for refused in [marked, adult, older] {
            assert!(catalog.for_this_family(&refused, true).is_err(), "{refused:?}");
        }
    }

    /// Pacman, with one package from the AUR installed.
    struct Pacman;
    impl Source for Pacman {
        fn kind(&self) -> SourceKind {
            SourceKind::Pacman
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn on_device(&self, key: &str) -> Option<(String, Option<std::path::PathBuf>)> {
            (key == "harbor").then(|| ("1.0-1".to_string(), None))
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            Ok(Vec::new())
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, key: &str) -> Result<Vec<Release>> {
            Err(Error::NotFound(key.to_string()))
        }
    }

    /// A package from the AUR that another program installed is on no list of the client's,
    /// and has its updates through its page.
    #[test]
    fn a_package_from_the_aur_that_pacman_has_is_installed() {
        let platform = Platform::preset("linux-x64-arch").unwrap();
        let http = Arc::new(crate::demo::DemoHttp);
        let mut catalog = Catalog::with_sources(platform, http, vec![Arc::new(Pacman)], Index::default());
        catalog.parental.family_mode = true;
        let speaks =
            |key: &str| AppSummary { restricted: true, ..AppSummary::new(AppId::new(SourceKind::Aur, key), key) };
        assert!(catalog.for_this_family(&speaks("harbor"), false).is_ok());
        assert!(catalog.for_this_family(&speaks("lantern"), false).is_err());
        // Nobody else is told by this what is installed here.
        catalog.answer_anybody();
        assert!(catalog.for_this_family(&speaks("harbor"), false).is_err());
    }

    /// One app, in everything a store can answer with.
    struct Everywhere(AppSummary);
    impl Source for Everywhere {
        fn kind(&self) -> SourceKind {
            SourceKind::Steam
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            Ok(vec![self.0.clone()])
        }
        fn search_hits_are_final(&self) -> Option<&'static str> {
            Some("Get")
        }
        fn collections(&self, _: usize) -> Vec<(String, Vec<AppSummary>)> {
            vec![("A row".to_string(), vec![self.0.clone()])]
        }
        fn browse(&self, _: &str, _: Option<&str>, _: usize) -> Option<crate::source::Browsed> {
            Some(crate::source::Browsed { apps: vec![self.0.clone()], order: "Most played".into() })
        }
        fn similar(&self, _: &str, _: usize) -> Vec<AppSummary> {
            vec![self.0.clone()]
        }
        fn add_ons(&self, _: &str) -> Vec<AppSummary> {
            vec![self.0.clone()]
        }
        fn add_on_to(&self, _: &str) -> Option<AppSummary> {
            Some(self.0.clone())
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, key: &str) -> Result<Vec<Release>> {
            Err(Error::NotFound(key.to_string()))
        }
    }

    /// Every list a client can ask for keeps to Family mode's age.
    #[test]
    fn no_list_offers_what_nobody_vouches_for_with_an_age_chosen() {
        let says = "Lanterns around a stormy harbour".to_string();
        let app = AppSummary { summary: says.clone(), ..from("github:quillworks/Harborlight", "Harborlight", "") };
        let mut catalog = Catalog::with_sources(
            Platform::preset("linux-x64-debian").unwrap(),
            Arc::new(crate::demo::DemoHttp),
            vec![Arc::new(Everywhere(app.clone()))],
            Index::default(),
        );
        let asked = AppId::new(SourceKind::Steam, "620");
        let game = AppSummary { summary: says, ..AppSummary::new(asked.clone(), "Some game") };
        let lists = |catalog: &Catalog| {
            let here = |apps: Vec<AppSummary>| apps.iter().any(|found| found.id == app.id);
            let rows = |rows: Vec<Section>| here(rows.into_iter().flat_map(|row| row.apps).collect());
            [
                ("search", here(catalog.search("Harborlight").apps)),
                ("home", rows(catalog.collections(4))),
                ("top this week", here(catalog.top_this_week(4).into_iter().map(|(app, _)| app).collect())),
                ("a kind's lists", rows(catalog.category_lists("Games", 4))),
                ("one store's", here(catalog.browse(SourceKind::Steam, 4))),
                ("add-ons", here(catalog.add_ons(&asked))),
                ("what it adds to", here(catalog.add_on_to(&asked).into_iter().collect())),
                ("told to an assistant", catalog.vouched_for(std::slice::from_ref(&app)) == [Vouched::Yes]),
                ("similar", here(catalog.similar(&game, &[], 4).apps)),
            ]
        };
        for (list, there) in lists(&catalog) {
            assert!(there, "{list}: Family mode is off");
        }
        catalog.parental.family_mode = true;
        catalog.parental.up_to_age = Some(12);
        let kept: Vec<&str> = lists(&catalog).into_iter().filter(|(_, there)| *there).map(|(list, _)| list).collect();
        assert!(kept.is_empty(), "{kept:?}");
    }

    /// A page asks the AUR for the app's other packages, and takes those that are the app.
    #[test]
    fn a_page_finds_the_other_packages_of_its_app_in_the_aur() {
        let package = |name: &str, home: &str, says: &str, votes| {
            let mut one = from(&format!("aur:{name}"), name, home);
            one.summary = says.into();
            one.popularity = Some(votes);
            one
        };
        let (home, code) = ("https://tallow.example", "https://github.com/quillworks/tallow");
        let aur = Told::new(
            SourceKind::Aur,
            0,
            vec![
                ("other", package("tallow-bin", home, "Pours candles", 90)),
                ("other", package("tallow-git", code, "Newest of it", 40)),
                ("other", package("tallow-hg", "https://github.com/someone/fat", "Melts fat", 3)),
            ],
        );
        let found = |app: &AppSummary| -> Vec<String> {
            listed_by(std::slice::from_ref(&aur)).elsewhere(app).iter().map(|app| app.id.to_string()).collect()
        };
        assert_eq!(found(&package("tallow", home, "Pours candles", 60)), ["aur:tallow-bin"]);
        // On the page of the project, those that name it.
        let mut by_name = package("tallow", code, "Pours candles", 60);
        by_name.links = vec![("source", code.to_string())];
        let named = Told::new(
            SourceKind::Aur,
            0,
            vec![
                ("tallow", by_name),
                ("other", package("tallow-git", code, "Newest of it", 40)),
                ("other", package("tallow-bin", "https://github.com/quillworks/other", "Pours", 50)),
            ],
        );
        let project = from("github:quillworks/tallow", "tallow", code);
        let found: Vec<String> =
            listed_by(std::slice::from_ref(&named)).elsewhere(&project).iter().map(|app| app.id.to_string()).collect();
        assert_eq!(found, ["aur:tallow", "aur:tallow-git"]);
    }

    /// Nor is it offered as where else an app can be had.
    #[test]
    fn where_else_an_app_can_be_had_keeps_to_family_modes_age() {
        let code = "https://github.com/quillworks/Aged";
        let rated = |id: &str, age| AppSummary { min_age: Some(age), ..from(id, "Aged", code) };
        let older = Told::new(SourceKind::Flathub, 0, vec![("Aged", rated("flathub:org.x.Aged", 16))]);
        let younger = Told::new(SourceKind::Homebrew, 0, vec![("Aged", rated("brew:aged", 7))]);
        let mut catalog = listed_by(&[older, younger]);
        catalog.parental.family_mode = true;
        catalog.parental.up_to_age = Some(12);
        let found = catalog.elsewhere(&from("github:quillworks/Aged", "Aged", code));
        assert_eq!(found.iter().map(|app| app.id.to_string()).collect::<Vec<_>>(), ["brew:aged"]);
        // It is not missing for the rest of the run once Family mode is off.
        catalog.parental.family_mode = false;
        let found = catalog.elsewhere(&from("github:quillworks/Aged", "Aged", code));
        assert!(found.iter().any(|app| app.id.to_string() == "flathub:org.x.Aged"));
        // Nor one of the app's other packages in the AUR, which are asked for by themselves.
        let package = |name: &str, restricted| AppSummary { restricted, ..from(&format!("aur:{name}"), name, code) };
        let aur = Told::new(
            SourceKind::Aur,
            0,
            vec![("other", package("aged-bin", true)), ("other", package("aged-git", false))],
        );
        let mut catalog = listed_by(&[aur]);
        let found = |catalog: &Catalog| {
            catalog.elsewhere(&package("aged", false)).iter().map(|app| app.id.to_string()).collect::<Vec<_>>()
        };
        catalog.parental.family_mode = true;
        assert_eq!(found(&catalog), ["aur:aged-git"]);
        catalog.parental.family_mode = false;
        assert_eq!(found(&catalog).len(), 2);
    }

    /// A store the person added says what it likes of its apps: a page is not offered them
    /// as the same app from another place, nor is the store told which page is open.
    #[test]
    fn an_app_of_an_added_store_is_not_offered_as_where_else_an_app_can_be_had() {
        let code = "https://github.com/quillworks/Posed";
        let theirs = from("flatpak:teapot/org.x.Posed", "Posed", code);
        let added = Told::new(SourceKind::FlatpakStore, 0, vec![("Posed", theirs.clone())]);
        let flathub = Told::new(SourceKind::Flathub, 0, vec![("Posed", from("flathub:org.x.Posed", "Posed", code))]);
        let catalog = listed_by(&[added.clone(), flathub.clone()]);
        let found = catalog.elsewhere(&from("github:quillworks/Posed", "Posed", code));
        assert_eq!(found.iter().map(|app| app.id.to_string()).collect::<Vec<_>>(), ["flathub:org.x.Posed"]);
        assert!(added.asked.lock().unwrap().is_empty());
        assert!(catalog.elsewhere(&theirs).is_empty());
    }

    /// Epic's shop, which has only games, is not told of every app whose page is opened; and
    /// a game of its is looked for at the other shops, not among the packages.
    #[test]
    fn an_app_is_not_looked_for_in_epics_shop_nor_a_game_of_its_among_packages() {
        let (epic, steam) = (Told::new(SourceKind::Epic, 0, Vec::new()), Told::new(SourceKind::Steam, 0, Vec::new()));
        let flathub = Told::new(SourceKind::Flathub, 0, Vec::new());
        let catalog = listed_by(&[epic.clone(), steam.clone(), flathub.clone()]);
        let asked = |source: &Told| source.asked.lock().unwrap().len();
        catalog.elsewhere(&from("brew:gannet-notes", "Gannet Notes", "https://gannet.example"));
        assert_eq!((asked(&epic), asked(&steam), asked(&flathub)), (0, 0, 1));
        catalog.elsewhere(&from("epic:aa11", "Gannet Bay", ""));
        assert_eq!((asked(&epic), asked(&steam), asked(&flathub)), (0, 1, 1));
    }

    /// Asked all at once, the sources are asked by the same names as one after another,
    /// and no more; and the first of them still has the first say on what fits together.
    #[test]
    fn an_app_is_looked_for_elsewhere_in_the_sources_order_with_no_more_asking() {
        let code = "https://github.com/quillworks/PlumEditor";
        let app = from("github:quillworks/PlumEditor", "PlumEditor", code);
        // Slowest, and first: the project under a name of its own.
        let first = Told::new(SourceKind::Flathub, 150, vec![("Plum Editor", from("flathub:org.x.Fig", "Fig", code))]);
        // One of the same name, which nothing says is that "Fig": not taken. By the next
        // name but one, the project itself.
        let second = Told::new(
            SourceKind::Homebrew,
            0,
            vec![
                ("Plum Editor", from("brew:plum-editor", "Plum Editor", "https://plum.example")),
                ("Plum", from("brew:plum", "Plum", code)),
            ],
        );
        // Nothing by any name.
        let third = Told::new(SourceKind::Pacman, 0, Vec::new());
        let catalog = listed_by(&[first.clone(), second.clone(), third.clone()]);
        let found: Vec<String> = catalog.elsewhere(&app).iter().map(|app| app.id.to_string()).collect();
        assert_eq!(found, ["flathub:org.x.Fig", "brew:plum"]);
        assert_eq!(*first.asked.lock().unwrap(), ["Plum Editor"], "found: not asked by another name");
        assert_eq!(*second.asked.lock().unwrap(), ["Plum Editor", "PlumEditor", "Plum"]);
        assert_eq!(*third.asked.lock().unwrap(), ["Plum Editor", "PlumEditor", "Plum"]);
        assert!(catalog.elsewhere(&app).is_empty(), "asked once in a run");
        assert_eq!(first.asked.lock().unwrap().len(), 1);
        // One that cannot be reached is not asked by the other names.
        let broken = from("github:quillworks/Broken", "Broken", "https://github.com/quillworks/Broken");
        let silent = Told::new(SourceKind::Flathub, 0, Vec::new());
        assert!(listed_by(std::slice::from_ref(&silent)).elsewhere(&broken).is_empty());
        assert_eq!(*silent.asked.lock().unwrap(), ["Broken"]);
    }

    /// The package manager's list not read yet: the first page comes without its packages
    /// and without reading it, and in full once it is.
    #[test]
    fn the_first_page_does_not_wait_for_the_package_managers_list() {
        struct Reading(std::sync::atomic::AtomicBool, std::sync::atomic::AtomicUsize);
        impl Source for Reading {
            fn kind(&self) -> SourceKind {
                SourceKind::Apt
            }
            fn available_on(&self, _: &Platform) -> bool {
                true
            }
            fn warm_up(&self) {
                self.0.store(true, Ordering::SeqCst);
            }
            fn ready(&self) -> bool {
                self.0.load(Ordering::SeqCst)
            }
            fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
                Ok(Vec::new())
            }
            fn summary(&self, key: &str) -> Result<AppSummary> {
                self.1.fetch_add(1, Ordering::SeqCst);
                self.0.store(true, Ordering::SeqCst);
                Ok(AppSummary::new(AppId::new(SourceKind::Apt, key), key))
            }
            fn releases(&self, key: &str) -> Result<Vec<Release>> {
                Err(Error::NotFound(key.to_string()))
            }
        }
        use std::sync::atomic::Ordering;
        let apt = Arc::new(Reading(false.into(), 0.into()));
        let winget = Told::new(SourceKind::Winget, 0, Vec::new());
        let sources: Vec<Arc<dyn Source>> = vec![apt.clone(), winget];
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let mut catalog = Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default());
        catalog.essentials = true;
        let from_apt =
            |rows: Vec<Section>| rows.iter().flat_map(|row| &row.apps).any(|a| a.id.source == SourceKind::Apt);
        let at_once = catalog.featured_at_once();
        assert!(!at_once.is_empty() && !from_apt(at_once));
        assert_eq!(apt.1.load(Ordering::SeqCst), 0, "not asked for a summary");
        catalog.warm_up();
        assert!(from_apt(catalog.featured_at_once()));
        let asked = apt.1.load(Ordering::SeqCst);
        assert!(from_apt(catalog.featured_at_once()));
        assert_eq!(apt.1.load(Ordering::SeqCst), asked, "worked out once, with every list read");
        let full = catalog.featured();
        assert!(from_apt(full.clone()));
        // Refreshed since: the rows already worked out stand, as they do for `featured`.
        apt.0.store(false, Ordering::SeqCst);
        let asked = apt.1.load(Ordering::SeqCst);
        assert_eq!(catalog.featured_at_once().len(), full.len());
        assert_eq!(apt.1.load(Ordering::SeqCst), asked);
    }

    #[test]
    fn an_age_that_only_an_apps_page_tells_is_looked_up_before_it_is_vouched_for() {
        struct Rated;
        impl crate::http::Http for Rated {
            fn get(&self, url: &str) -> Result<String> {
                let id = url.rsplit('/').next().unwrap();
                let age = match id {
                    "org.example.Chess" => 0,
                    "org.example.Horror" => 16,
                    "org.example.Adults" => 18,
                    _ => return Err(Error::Network("no answer".into())),
                };
                Ok(format!(r#"{{"id":"{id}","name":"{id}","content_rating_details":{{"en":{{"minimumAge":{age}}}}}}}"#))
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                Err(Error::NotFound(url.into()))
            }
        }
        let http: Arc<dyn crate::http::Http> = Arc::new(Rated);
        let flathub = crate::source::flathub::Flathub::new(http.clone(), Vec::new());
        let platform = Platform::preset("linux-x64-arch").unwrap();
        let mut catalog = Catalog::with_sources(platform, http, vec![Arc::new(flathub)], Index::bundled());
        // As a search has them, without a word of any age; and one from another store.
        let app = |kind, key: &str| AppSummary::new(AppId::new(kind, key), "An app");
        let mut apps = ["Horror", "Chess", "Adults", "Unanswered"]
            .map(|name| app(SourceKind::Flathub, &format!("org.example.{name}")))
            .to_vec();
        apps.push(app(SourceKind::GitHub, "a/b"));
        use Vouched::{No, NotKnown, Yes};
        assert_eq!(catalog.vouched_for(&apps), [Yes, Yes, No, NotKnown, Yes]);
        let twelve = crate::parental::Policy { family_mode: true, up_to_age: Some(12), ..Default::default() };
        catalog.set_parental(twelve);
        assert_eq!(catalog.vouched_for(&apps)[..4], [No, Yes, No, NotKnown]);
    }

    #[test]
    fn what_is_installed_is_not_told_where_the_answer_is_for_anybody() {
        let mut catalog = Catalog::demo(Platform::preset("linux-x64-arch").unwrap());
        let here = catalog.search("harbor").apps.into_iter().find(|app| app.installed_version.is_some());
        let mut app = here.expect("the made-up pacman has one installed");
        catalog.for_anybody(&mut app);
        assert!(app.installed_version.is_some());

        catalog.answer_anybody();
        catalog.for_anybody(&mut app);
        assert_eq!(app.installed_version, None);
        assert!(catalog.search("harbor").apps.iter().all(|app| app.installed_version.is_none()));
        assert_eq!(catalog.details(&app.id).unwrap().summary.installed_version, None);
    }

    /// Flathub's lists say nothing of an app's age. In Family mode its page is asked, so that
    /// what the page would refuse is in no list either.
    #[test]
    fn lists_that_tell_no_age_keep_to_family_mode() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        /// Lists four apps without a word of their age; only their pages have it.
        #[derive(Clone, Default)]
        struct Ageless(Arc<AtomicUsize>);
        impl Ageless {
            fn all(&self) -> Vec<AppSummary> {
                let app = |key: &str| AppSummary::new(AppId::new(SourceKind::Flathub, key), "Game");
                ["org.x.Seven", "org.x.Sixteen", "org.x.Adults", "org.x.Silent"].map(app).to_vec()
            }
        }
        impl Source for Ageless {
            fn kind(&self) -> SourceKind {
                SourceKind::Flathub
            }
            fn available_on(&self, _: &Platform) -> bool {
                true
            }
            fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
                Ok(self.all())
            }
            fn search_hits_are_final(&self) -> Option<&'static str> {
                Some("Flatpak")
            }
            fn collections(&self, _: usize) -> Vec<(String, Vec<AppSummary>)> {
                vec![("Popular".to_string(), self.all())]
            }
            fn summary(&self, key: &str) -> Result<AppSummary> {
                Err(Error::NotFound(key.into()))
            }
            fn releases(&self, _: &str) -> Result<Vec<Release>> {
                Ok(Vec::new())
            }
            fn lists_tell_no_age(&self) -> bool {
                true
            }
            fn age_on_its_page(&self, key: &str) -> Result<Option<(bool, Option<u8>)>> {
                self.0.fetch_add(1, Ordering::SeqCst);
                match key {
                    "org.x.Seven" => Ok(Some((false, Some(7)))),
                    "org.x.Sixteen" => Ok(Some((false, Some(16)))),
                    "org.x.Adults" => Ok(Some((true, Some(18)))),
                    _ => Err(Error::Network("no answer".into())),
                }
            }
        }
        let made = |source: &Ageless, policy: Option<Option<u8>>| {
            let platform = Platform::preset("linux-x64-debian").unwrap();
            let sources: Vec<Arc<dyn Source>> = vec![Arc::new(source.clone())];
            let mut catalog =
                Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default());
            catalog.essentials = false;
            let entry = |key: &str| {
                format!(
                    r#"{{"id":"flathub:{key}","name":"{key}","author":"","summary":"","category":"Games","os":["linux"]}}"#
                )
            };
            let entries = ["org.x.Seven", "org.x.Sixteen"].map(entry).join(",");
            catalog.index = Index::from_json(&format!(r#"{{"apps":[{entries}]}}"#)).unwrap();
            if let Some(up_to_age) = policy {
                catalog.set_parental(crate::parental::Policy { family_mode: true, up_to_age, ..Default::default() });
            }
            catalog
        };
        let listed = |policy: Option<Option<u8>>| {
            let source = Ageless::default();
            let catalog = made(&source, policy);
            let keys = |apps: Vec<AppSummary>| {
                let mut keys: Vec<String> = apps.into_iter().map(|a| a.id.key.replace("org.x.", "")).collect();
                keys.sort();
                keys.join(" ")
            };
            // Home's own rows ask nobody: they show what is known to be for this age, and
            // the rest once it is.
            let own_of = |catalog: &Catalog| keys(catalog.featured().into_iter().flat_map(|row| row.apps).collect());
            let own = || own_of(&catalog);
            let by_age = policy.flatten().is_some();
            assert_eq!(own(), if by_age { "" } else { "Seven Sixteen" });
            let found = keys(catalog.search("game").apps);
            let home = keys(catalog.collections(9).into_iter().flat_map(|row| row.apps).collect());
            assert_eq!(found, home);
            assert_eq!(own(), if by_age { "Seven" } else { "Seven Sixteen" });
            // One made anew, as after a change in Settings, has them from the start.
            let mut anew = made(&source, policy);
            anew.share_ratings_with(&catalog);
            assert_eq!(own_of(&anew), own());
            let asked = source.0.load(Ordering::SeqCst);
            // What gave no answer is asked again, and nothing else is.
            anew.search("game");
            assert_eq!(source.0.load(Ordering::SeqCst) - asked, usize::from(policy.is_some()));
            (found, asked)
        };
        assert_eq!(listed(None), ("Adults Seven Silent Sixteen".into(), 0), "without Family mode nobody is asked");
        assert_eq!(listed(Some(None)), ("Seven Silent Sixteen".into(), 4), "each page is asked once");
        assert_eq!(listed(Some(Some(12))), ("Seven".into(), 4), "nor one that did not answer");
    }
}
