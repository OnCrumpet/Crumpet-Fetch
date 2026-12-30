//! Flathub, through its public API.
//!
//! Endpoints used, as read from the service's source code
//! (<https://github.com/flathub-infra/website>, `backend/app/routes`); they have not
//! been tried against the live service from where this was written:
//! * `POST /api/v2/search?locale=en` with `{"query": ..., "hits_per_page": N}`
//! * `GET /api/v2/appstream/{app_id}`
//! * `GET /api/v2/summary/{app_id}`
//! * `GET /api/v2/stats/{app_id}`: installs in total and in the last month
//! * `GET /api/v2/addon/{app_id}`: the ids of an app's add-ons (this one was read
//!   from the live service, for Steam and for VLC)
//!
//! Flathub apps arrive with what release pages lack: a proper icon, screenshots, and
//! an id that ratings services know.

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{valid_key, AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Os, Platform};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::Arc;

/// An app of Flathub's that Fedora's own Flatpak remote has too, on a Fedora where
/// Flathub is off: its asset's address is this and its id, and it is installed from
/// the `fedora` remote ("Fedora Flatpaks"), which needs nothing turned on.
pub const FEDORA_REMOTE: &str = "flatpak-remote:fedora/"; // (not shown)

pub const FLATHUB_API: &str = "https://flathub.org/api/v2";

pub struct Flathub {
    http: Arc<dyn Http>,
    api: String,
    /// Where Flatpak keeps installed apps (`.../app/<id>`), to mark what is installed.
    roots: Vec<PathBuf>,
    /// The language names and descriptions are asked for in, as Flathub names it.
    locale: String,
    /// This device's processor as Flathub names it ("x86_64", "aarch64"): a search
    /// leaves out apps not built for it. None keeps every one.
    arch: Option<&'static str>,
    /// How each app is used, from Flatpak's copy of the catalog (see [`Flathub::declared`]).
    declared: std::sync::OnceLock<std::collections::HashMap<String, crate::model::Controls>>,
    /// Whether that is of any use on this device (see `Platform::tells_fit`).
    tells_fit: bool,
    /// The stores the person added: an app from one of those is not Flathub's, though it
    /// has the same id.
    added: Arc<std::sync::RwLock<Vec<super::flatpaks::Added>>>,
}

/// The app a `.flatpakref` file is for, where it is one of Flathub's: its `Name=`,
/// when its `Url=` is Flathub's repository. (A file for any other repository is not
/// Flathub's to vouch for, and is not taken as such.)
pub fn app_of_flatpakref(text: &str) -> Option<String> {
    let field = |key: &str| text.lines().find_map(|line| line.strip_prefix(key).map(|value| value.trim().to_string()));
    let header = "[Flatpak Ref]"; // (not shown)
    if !text.trim_start().starts_with(header) || field("IsRuntime=").as_deref() == Some("true") {
        return None;
    }
    let url = field("Url=")?;
    let name = field("Name=")?;
    (url.trim_end_matches('/') == "https://dl.flathub.org/repo" && valid_key(SourceKind::Flathub, &name))
        .then_some(name)
}

/// How many apps are asked for at a time.
const PAGE: usize = 50;

/// Flathub's subcategories of Game for a kind of game, as freedesktop names them.
/// Racing has none of its own there.
fn game_subcategories(kind: &str) -> &'static [&'static str] {
    match kind {
        "action" => &["ActionGame"],
        "adventure" => &["AdventureGame"],
        "arcade" => &["ArcadeGame"],
        "puzzle" => &["LogicGame", "BlocksGame"],
        "board" => &["BoardGame", "CardGame"],
        "rpg" => &["RolePlaying"],
        "shooter" => &["Shooter"],
        "strategy" => &["StrategyGame"],
        "simulation" => &["Simulation"],
        "sports" => &["SportsGame"],
        "kids" => &["KidsGame"],
        "emulators" => &["Emulator"],
        "launchers" => &["PackageManager", "GameTool", "LauncherStore"],
        _ => &[],
    }
}

impl Flathub {
    /// The copies of Flathub's catalog Flatpak keeps, for every installation and for
    /// this processor: `<root>/appstream/flathub/<arch>/active/appstream.xml`.
    fn catalog_files(&self) -> Vec<PathBuf> {
        let arch = self.arch.unwrap_or("x86_64");
        self.roots
            .iter()
            .map(|root| root.join("appstream").join("flathub").join(arch).join("active").join("appstream.xml"))
            .collect()
    }

    /// How this app is used, as its makers declare it in the catalog Flatpak keeps on
    /// this device. A search's answer has only whether an app fits a phone; what needs
    /// a mouse, or works with a remote, is otherwise known only once its page is read.
    /// Read once a run. [54 MB on Fedora: Slack requires a keyboard and a mouse.]
    fn declared(&self, id: &str) -> crate::model::Controls {
        if !self.tells_fit {
            return Default::default();
        }
        let all = self.declared.get_or_init(|| {
            let mut all = std::collections::HashMap::new();
            for file in self.catalog_files() {
                let text = crate::appstream::read_maybe_gz(&file)
                    .or_else(|| crate::appstream::read_maybe_gz(&file.with_extension("xml.gz")));
                all.extend(text.map(|text| crate::appstream::controls_by_id(&text)).unwrap_or_default());
            }
            all
        });
        all.get(id).copied().unwrap_or_default()
    }

    /// This kind of app, as the catalog on this computer has it, A to Z.
    /// [Read from Arch's /var/lib/flatpak: 4,874 apps.]
    fn on_disk(&self, key: &str, game: Option<&str>, limit: usize) -> Vec<AppSummary> {
        let mut apps: Vec<AppSummary> = Vec::new();
        for file in self.catalog_files() {
            let Some(text) = crate::appstream::read_maybe_gz(&file)
                .or_else(|| crate::appstream::read_maybe_gz(&file.with_extension("xml.gz")))
            else {
                continue;
            };
            let found =
                crate::appstream::listed_in(&text, |names| crate::categories::map::freedesktop_holds(names, key, game));
            for listed in found.into_iter().filter(|listed| valid_key(SourceKind::Flathub, &listed.id)) {
                if apps.iter().any(|seen| seen.id.key == listed.id) {
                    continue;
                }
                let mut app = AppSummary::new(AppId::new(SourceKind::Flathub, listed.id.clone()), listed.name);
                app.controls = self.declared(&listed.id);
                app.summary = listed.summary;
                app.author = listed.developer;
                app.homepage = format!("https://flathub.org/apps/{}", listed.id);
                app.icon_url = listed.icon_url.filter(|url| url.starts_with("https://dl.flathub.org/"));
                crate::categories::map::file_freedesktop(&mut app, &listed.categories);
                if self.installed(&listed.id) {
                    app.installed_version = Some("installed".to_string());
                }
                apps.push(app);
            }
        }
        apps.sort_by_key(|app| app.name.to_lowercase());
        apps.truncate(limit);
        apps
    }

    /// A category's apps, the most installed first: from Flathub's lists of it, and those
    /// that say of themselves that they are of the kind, for which it has no list.
    fn of_category(&self, category: &crate::categories::Category, limit: usize) -> Vec<AppSummary> {
        // Flathub's lists are wider than a category (its Utility holds the password
        // managers and the wallpapers), so what is filed elsewhere is left there, and a
        // page or two more is read to make up for it.
        let own = |app: &AppSummary| app.categories.is_empty() || app.categories.contains(&category.key);
        let paths: Vec<String> = category.flathub.iter().map(|path| path.to_string()).collect();
        let mut apps = match paths.is_empty() {
            true => Vec::new(),
            false => self.pages_with(&paths, limit, limit.div_ceil(PAGE).max(1) + 2, &own),
        };
        for said in super::read_lists(category.words, |word| self.saying(word, &[word.to_string()])) {
            for mut app in said {
                // (A browser with an assistant in it is a browser, and a game about
                // cooking a game.)
                let other = app.categories.iter().any(|key| matches!(*key, "browsers" | "games"));
                if other || apps.iter().any(|seen| seen.id == app.id) {
                    continue;
                }
                app.categories.retain(|key| *key != category.key);
                app.categories.insert(0, category.key);
                app.categories.truncate(2);
                apps.push(app);
            }
        }
        // Several lists, each in the order of installs, as one in that order.
        if paths.len() + category.words.len() > 1 {
            apps.sort_by_key(|app| std::cmp::Reverse(app.popularity));
        }
        apps.truncate(limit);
        apps
    }

    /// What Flathub finds for `query` that says one of `words` of itself, in its name, its
    /// line or its keywords, the most installed first.
    fn saying(&self, query: &str, words: &[String]) -> Vec<AppSummary> {
        /// Installed by fewer than this in a month, nothing speaks for an app: Flathub has
        /// no ratings.
        const SOME: u64 = 250;
        let body = serde_json::json!({ "query": query, "hits_per_page": 50, "page": 1 }).to_string();
        let ask = |locale: &str| -> Vec<Hit> {
            let answer = self.http.post_json(&format!("{}/search?locale={locale}", self.api), &body).ok();
            let answer = answer.and_then(|text| serde_json::from_str::<SearchResponse>(&text).ok());
            answer.map(|answer| answer.hits).unwrap_or_default()
        };
        let says = |hit: &Hit| {
            let keywords = hit.keywords.as_array().into_iter().flatten().filter_map(serde_json::Value::as_str);
            let said: Vec<String> =
                [hit.name.as_str(), hit.summary.as_str()].into_iter().chain(keywords).map(said_plainly).collect();
            words.iter().any(|word| said.iter().any(|text| format!(" {text} ").contains(&format!(" {word} "))))
        };
        let mut hits: Vec<Hit> = ask("en").into_iter().filter(says).collect();
        if self.locale != "en" && !hits.is_empty() {
            // (One missing there keeps its English words.)
            for theirs in ask(&self.locale) {
                if let Some(hit) = hits.iter_mut().find(|hit| hit.app_id == theirs.app_id) {
                    *hit = theirs;
                }
            }
        }
        let mut apps = self.summaries_of(hits);
        apps.retain(|app| app.popularity.is_some_and(|installs| installs >= SOME));
        apps.sort_by_key(|app| std::cmp::Reverse(app.popularity));
        apps
    }

    /// Flathub's lists at these paths under `collection/`, taken in turn, page after
    /// page, until there are `limit` apps or no more.
    fn pages_of(&self, paths: &[String], limit: usize) -> Vec<AppSummary> {
        self.pages_with(paths, limit, limit.div_ceil(PAGE).max(1), &|_| true)
    }

    /// The same, of those apps that are to be kept, from this many pages at most.
    fn pages_with(
        &self,
        paths: &[String],
        limit: usize,
        pages: usize,
        keep: &dyn Fn(&AppSummary) -> bool,
    ) -> Vec<AppSummary> {
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        let mut apps: Vec<AppSummary> = Vec::new();
        for page in 1..=pages {
            // (Several at a time: a category is up to seven of Flathub's lists.)
            let mut lists = super::read_lists(&paths, |path| {
                let url = format!("{}/collection/{path}page={page}&per_page={PAGE}&locale={}", self.api, self.locale);
                let hits = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<SearchResponse>(&text).ok());
                hits.map(|resp| self.summaries_of(resp.hits)).unwrap_or_default()
            });
            if lists.iter().all(|list| list.len() == 0) {
                break;
            }
            while lists.iter().any(|list| list.len() > 0) {
                for app in lists.iter_mut().filter_map(Iterator::next) {
                    if keep(&app) && !apps.iter().any(|seen| seen.id == app.id) {
                        apps.push(app);
                    }
                }
            }
            if apps.len() >= limit {
                break;
            }
        }
        apps.truncate(limit);
        apps
    }

    /// Is Flathub set up here but turned off? Stock Fedora ships it so, until its
    /// third-party sources are turned on: installing from it then fails ("Can't fetch
    /// summary from disabled remote"). Read from each installation's own settings
    /// (`<root>/repo/config`, `xa.disable=true` under `[remote "flathub"]`), which
    /// anybody may read. Off only where no installation has it on.
    /// [The setting as Flatpak writes it; read here from stand-in files, not on Fedora.]
    pub fn turned_off(roots: &[PathBuf]) -> bool {
        let mut off = false;
        for root in roots {
            let Ok(config) = std::fs::read_to_string(root.join("repo").join("config")) else { continue };
            let mut inside = false;
            let mut disabled = false;
            let mut seen = false;
            for line in config.lines().map(str::trim) {
                if line.starts_with('[') {
                    inside = line == "[remote \"flathub\"]"; // (not shown)
                    seen |= inside;
                    continue;
                }
                if inside && line.replace(' ', "") == "xa.disable=true" {
                    disabled = true;
                }
            }
            match (seen, disabled) {
                (true, false) => return false,
                (true, true) => off = true,
                _ => {}
            }
        }
        off
    }

    /// Does Fedora's own Flatpak remote (`fedora`, which a stock Fedora has on) list
    /// the app, by its catalog on this computer?
    /// [Where Flatpak keeps a remote's catalog, as for Flathub's; not read on Fedora.]
    fn in_fedora_remote(&self, key: &str) -> bool {
        let arch = self.arch.unwrap_or("x86_64");
        self.roots.iter().any(|root| {
            let file = root.join("appstream").join("fedora").join(arch).join("active").join("appstream.xml");
            let text = crate::appstream::read_maybe_gz(&file)
                .or_else(|| crate::appstream::read_maybe_gz(&file.with_extension("xml.gz")));
            text.is_some_and(|text| {
                text.contains(&format!("<id>{key}</id>")) || text.contains(&format!("<id>{key}.desktop</id>"))
            })
        })
    }

    pub fn new(http: Arc<dyn Http>, roots: Vec<PathBuf>) -> Flathub {
        Flathub::with_api(http, FLATHUB_API, roots)
    }

    pub fn with_api(http: Arc<dyn Http>, api: &str, roots: Vec<PathBuf>) -> Flathub {
        Flathub {
            http,
            api: api.trim_end_matches('/').to_string(),
            roots,
            locale: "en".to_string(),
            arch: None,
            declared: Default::default(),
            tells_fit: true,
            added: Arc::default(),
        }
    }

    /// Tell its apps from those of the stores the person added.
    pub fn beside(mut self, added: Arc<std::sync::RwLock<Vec<super::flatpaks::Added>>>) -> Flathub {
        self.added = added;
        self
    }

    /// Read what apps declare about devices only where it is said (`Platform::tells_fit`).
    pub fn telling_fit(mut self, tells: bool) -> Flathub {
        self.tells_fit = tells;
        self
    }

    /// Search only for what is built for this processor.
    pub fn for_arch(mut self, arch: crate::platform::Arch) -> Flathub {
        self.arch = Some(arch_here(arch));
        self
    }

    /// Ask for names and descriptions in this language (a code such as `fr`), where
    /// an app's makers have published them in it; English otherwise.
    pub fn in_language(mut self, code: &str) -> Flathub {
        self.locale = locale_of(code).to_string();
        self
    }

    fn installed(&self, id: &str) -> bool {
        is_here(&self.roots, &self.added.read().unwrap_or_else(|held| held.into_inner()), id)
    }
}

/// Is this Flatpak app on the device, and not only from stores the person `added`? Those
/// can have an app of any id, which is no copy of Flathub's.
pub fn is_here(roots: &[PathBuf], added: &[super::flatpaks::Added], id: &str) -> bool {
    let here = |root: &PathBuf, kind: &str| {
        let from = super::flatpaks::origins(root, kind, id);
        let theirs = !from.is_empty() && from.iter().all(|from| added.iter().any(|store| store.remote == *from));
        root.join(kind).join(id).is_dir() && !theirs
    };
    valid_key(SourceKind::Flathub, id) && roots.iter().any(|root| here(root, "app") || here(root, "runtime"))
}

/// Is this Flatpak app on the device, in the system-wide or the per-user installation?
/// An add-on is kept among the runtimes, and is looked for there too.
pub fn is_installed(roots: &[PathBuf], id: &str) -> bool {
    valid_key(SourceKind::Flathub, id)
        && roots.iter().any(|root| root.join("app").join(id).is_dir() || root.join("runtime").join(id).is_dir())
}

/// Is it on the device as something that can be started? An add-on is there to be
/// used by its app, and has nothing to open.
pub fn can_be_started(roots: &[PathBuf], id: &str) -> bool {
    valid_key(SourceKind::Flathub, id) && roots.iter().any(|root| root.join("app").join(id).is_dir())
}

/// Every Flatpak app on the device, however it got there: its id and the name its own
/// menu entry gives it. Runtimes are not apps and are not listed.
pub fn installed_apps(roots: &[PathBuf]) -> Vec<(String, String)> {
    let mut apps: Vec<(String, String)> = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root.join("app")) else { continue };
        for entry in entries.flatten() {
            let id = entry.file_name().to_string_lossy().to_string();
            if !valid_key(SourceKind::Flathub, &id) || apps.iter().any(|(seen, _)| *seen == id) {
                continue;
            }
            let menu = entry.path().join("current/active/export/share/applications").join(format!("{id}.desktop"));
            let name = std::fs::read_to_string(menu)
                .ok()
                .and_then(|text| text.lines().find_map(|line| line.strip_prefix("Name=").map(|n| n.trim().to_string())))
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| id.rsplit('.').next().unwrap_or(&id).to_string());
            apps.push((id, name));
        }
    }
    apps.sort_by_key(|(_, name)| name.to_lowercase());
    apps
}

/// Programs that are filed under games and are not one: what starts, sells or streams
/// other games. (Those that say so themselves, as an emulator does, are filed as
/// launchers, and Steam's menu entry says that it moves files: they are known by that.)
const NOT_A_GAME: &[&str] = &[
    "com.valvesoftware.Steam",
    "com.valvesoftware.SteamLink",
    "com.heroicgameslauncher.hgl",
    "net.lutris.Lutris",
    "com.usebottles.bottles",
    "com.moonlight_stream.Moonlight",
    "page.kramo.Cartridges",
];

/// The picture of an app that gives its own only as a drawing (SVG), as many of GNOME's
/// games do: the PNG that was made of it for Flathub's catalog when the app was built,
/// which is kept among the app's own files.
fn picture_in_app_info(roots: &[PathBuf], id: &str) -> Option<PathBuf> {
    let made =
        roots.iter().map(|root| root.join("app").join(id).join("current/active/files/share/app-info/icons/flatpak"));
    made.flat_map(|icons| ["128x128@2", "128x128", "64x64"].map(|size| icons.join(size).join(format!("{id}.png"))))
        .find(|picture| picture.is_file())
}

/// The Flatpak apps on the device that are games, as their own menu entries file them:
/// each one's id, its name, and the largest picture of it on the disk.
pub fn installed_games(roots: &[PathBuf]) -> Vec<(String, String, Option<PathBuf>)> {
    let mut apps = installed_apps(roots);
    apps.retain(|(id, _)| !NOT_A_GAME.iter().any(|not| not.eq_ignore_ascii_case(id)));
    apps.into_iter()
        .filter_map(|(id, name)| {
            let share = roots.iter().map(|root| root.join("app").join(&id).join("current/active/export/share"));
            let share = share.into_iter().find(|share| share.is_dir())?;
            let menu = std::fs::read_to_string(share.join("applications").join(format!("{id}.desktop"))).ok()?;
            let filed = menu.lines().find_map(|line| line.strip_prefix("Categories="))?;
            let filed: Vec<&str> = filed.trim().split(';').collect();
            let is = |kind: &str| filed.contains(&kind);
            let starts_others = crate::categories::is_no_game(crate::categories::map::freedesktop(&filed).1);
            if !is("Game") || starts_others || is("FileTransfer") {
                return None;
            }
            let icons = share.join("icons/hicolor");
            let picture = ["512x512", "256x256", "192x192", "128x128", "64x64"]
                .iter()
                .map(|size| icons.join(size).join("apps").join(format!("{id}.png")))
                .find(|picture| picture.is_file())
                .or_else(|| picture_in_app_info(roots, &id));
            Some((id, name, picture))
        })
        .collect()
}

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(default, deserialize_with = "super::each")]
    hits: Vec<Hit>,
    /// How many pages the list has at the size asked for; 0 where it does not say.
    #[serde(default, rename = "totalPages")]
    pages: usize,
}

#[derive(Deserialize)]
struct Hit {
    app_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    summary: String,
    icon: Option<String>,
    developer_name: Option<String>,
    project_license: Option<String>,
    installs_last_month: Option<u64>,
    /// What it is filed under: its main category (one, or several, in lower case) and
    /// its narrower ones ("Player").
    #[serde(default)]
    main_categories: serde_json::Value,
    #[serde(default)]
    sub_categories: Vec<String>,
    /// Its makers' own words for it ("roguelike", "turn-based"), a list or nothing.
    #[serde(default)]
    keywords: serde_json::Value,
    /// The developer has proved to Flathub that the app is theirs.
    #[serde(default)]
    verification_verified: bool,
    /// Flathub's own trend score. Its scale is not documented, so only its sign is used:
    /// above zero means the app is being installed more than it was.
    trending: Option<f64>,
    /// The processors it is built for.
    #[serde(default)]
    arches: Vec<String>,
    /// Flathub's own word that it fits a phone's screen.
    #[serde(default, rename = "isMobileFriendly", deserialize_with = "super::or_nothing")]
    mobile_friendly: bool,
}

/// What a game says of itself, for finding a tag in it word by word: "A sandbox
/// tower-defense game!" as "a sandbox tower defense game".
fn said_plainly(text: &str) -> String {
    let words: String =
        text.replace('\'', "").chars().map(|c| if c.is_alphanumeric() || c == '&' { c } else { ' ' }).collect();
    crate::tags::plain(&words)
}

#[derive(Deserialize)]
struct Appstream {
    id: String,
    // (An add-on has `null` where an app has a list or a text: see `or_nothing`.)
    #[serde(default, deserialize_with = "super::or_nothing")]
    name: String,
    #[serde(default, deserialize_with = "super::or_nothing")]
    summary: String,
    #[serde(default, deserialize_with = "super::or_nothing")]
    description: String,
    developer_name: Option<String>,
    icon: Option<String>,
    project_license: Option<String>,
    /// For an add-on: the app it adds to.
    extends: Option<String>,
    /// What kind of thing it is, as desktops file apps: "AudioVideo", "Player".
    #[serde(default, deserialize_with = "super::or_nothing")]
    categories: Vec<String>,
    /// The words its makers expect it to be searched by: "Player", "DVD".
    #[serde(default)]
    keywords: Option<Vec<String>>,
    /// Flathub says it is at the end of its life: no more updates come.
    #[serde(default, deserialize_with = "super::or_nothing")]
    is_eol: bool,
    #[serde(default, deserialize_with = "super::or_nothing")]
    releases: Vec<AppRelease>,
    #[serde(default, deserialize_with = "super::or_nothing")]
    screenshots: Vec<Screenshot>,
    urls: Option<Urls>,
    /// Extra facts Flathub adds, among them whether the developer is verified.
    metadata: Option<serde_json::Value>,
    /// The app's own statement of what is in it, worked out by Flathub into a
    /// youngest suitable age, per language.
    content_rating_details: Option<serde_json::Value>,
    /// How it can be used, as its makers declare it (AppStream's `<supports>`,
    /// `<recommends>`, `<requires>`): `{"type": "control", "value": "tv-remote"}`.
    #[serde(default, deserialize_with = "super::or_nothing")]
    supports: Vec<Relation>,
    #[serde(default, deserialize_with = "super::or_nothing")]
    recommends: Vec<Relation>,
    #[serde(default, deserialize_with = "super::or_nothing")]
    requires: Vec<Relation>,
    /// Flathub's own word that it fits a phone's screen.
    #[serde(default, rename = "isMobileFriendly", deserialize_with = "super::or_nothing")]
    mobile_friendly: bool,
}

/// One of what an app supports, recommends or requires.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Relation {
    #[serde(rename = "type")]
    kind: String,
    value: String,
}

impl Appstream {
    /// How it is used, from what its makers declare: a TV remote, a gamepad, a
    /// phone's screen. [Read from Flathub's answers for Kodi (recommends tv-remote and
    /// gamepad) and SuperTuxKart (gamepad), saved on 2026-12-13.]
    fn controls(&self) -> crate::model::Controls {
        let declared = |value: &str| {
            self.supports
                .iter()
                .chain(&self.recommends)
                .chain(&self.requires)
                .any(|r| r.kind == "control" && r.value == value)
        };
        // Several required controls: any one will do (see `appstream::relations`).
        let required: Vec<&str> =
            self.requires.iter().filter(|r| r.kind == "control").map(|r| r.value.as_str()).collect();
        let only = |allowed: &[&str]| !required.is_empty() && required.iter().all(|c| allowed.contains(c));
        crate::model::Controls {
            remote: declared("tv-remote"),
            gamepad: declared("gamepad"),
            partly: false,
            touch: self.mobile_friendly,
            needs_mouse: only(&["pointing", "keyboard"]),
            needs_big_screen: false,
            needs_touch: only(&["touch"]),
            phone_tested: false,
            deck_playable: false,
            deck_unsupported: false,
        }
    }

    /// For people of 18 or over, by the app's own content rating.
    fn adult(&self) -> bool {
        let Some(details) = self.content_rating_details.as_ref().and_then(|d| d.as_object()) else { return false };
        details.values().any(|language| language["minimumAge"].as_u64().is_some_and(|age| age >= 18))
    }

    /// The youngest age it is for, by its own content rating: the oldest of the ages
    /// Flathub works out for each language's rating system, to be on the safe side.
    fn min_age(&self) -> Option<u8> {
        let details = self.content_rating_details.as_ref().and_then(|d| d.as_object())?;
        details.values().filter_map(|language| language["minimumAge"].as_u64()).max().map(|age| age.min(18) as u8)
    }

    fn verified(&self) -> bool {
        let value = self.metadata.as_ref().map(|m| &m["flathub::verification::verified"]);
        value.is_some_and(|v| v.as_bool() == Some(true) || v.as_str() == Some("true"))
    }
}

#[derive(Deserialize)]
struct Stats {
    installs_total: Option<u64>,
    installs_last_month: Option<u64>,
}

#[derive(Deserialize)]
struct AppRelease {
    version: Option<String>,
    /// Seconds since 1970, as a number or as text depending on the entry.
    timestamp: Option<serde_json::Value>,
    description: Option<String>,
}

#[derive(Deserialize)]
struct Screenshot {
    #[serde(default, deserialize_with = "super::or_nothing")]
    sizes: Vec<ScreenshotSize>,
}

#[derive(Deserialize)]
struct ScreenshotSize {
    src: Option<String>,
    /// Width in pixels, as a number or as text.
    width: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Urls {
    homepage: Option<String>,
    bugtracker: Option<String>,
    donation: Option<String>,
    vcs_browser: Option<String>,
    help: Option<String>,
}

#[derive(Deserialize)]
struct Summary {
    download_size: Option<u64>,
    /// How much room it takes once installed.
    #[serde(default)]
    installed_size: Option<u64>,
    #[serde(default)]
    arches: Vec<String>,
    #[serde(default)]
    metadata: Option<Metadata>,
}

#[derive(Deserialize, Default)]
struct Metadata {
    #[serde(default)]
    permissions: Permissions,
}

/// What the app asks to reach outside its sandbox. Only the lists Crumpet Market reads.
#[derive(Deserialize, Default)]
struct Permissions {
    #[serde(default)]
    filesystems: Vec<String>,
    #[serde(default)]
    devices: Vec<String>,
    #[serde(default)]
    shared: Vec<String>,
    #[serde(default)]
    sockets: Vec<String>,
    /// The programs of the person's session it may talk to.
    #[serde(default, rename = "session-bus", alias = "session_bus")] // (not shown)
    session: serde_json::Value,
}

impl Permissions {
    /// The names it may talk to or go by. Read leniently: this list being written some
    /// other way must not cost the others.
    fn talks(&self) -> Vec<String> {
        ["talk", "own"] // (not shown)
            .iter()
            .filter_map(|how| self.session.get(how)?.as_array())
            .flatten()
            .filter_map(|name| name.as_str().map(str::to_string))
            .collect()
    }
}

/// Flathub serves pictures from its own media host; nothing else is ever fetched.
fn own_media(url: Option<String>) -> Option<String> {
    url.filter(|u| u.starts_with("https://dl.flathub.org/") || u.starts_with("https://flathub.org/"))
}

fn number(value: &Option<serde_json::Value>) -> Option<u64> {
    match value.as_ref()? {
        serde_json::Value::Number(n) => n.as_u64(),
        serde_json::Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

impl Flathub {
    fn summary_from(&self, id: String, name: String, summary: String, developer: Option<String>) -> AppSummary {
        AppSummary {
            project: None,
            name: if name.is_empty() { id.rsplit('.').next().unwrap_or(&id).to_string() } else { name },
            author: developer.unwrap_or_default(),
            summary,
            popularity: None,
            homepage: format!("https://flathub.org/apps/{id}"),
            license: None,
            categories: Vec::new(),
            game_kind: None,
            version: None,
            install_label: Some(Format::FlathubApp.label().to_string()),
            warning: None,
            origin: None,
            installed_version: self.installed(&id).then(|| "installed".to_string()),
            installed_size: None,
            links: Vec::new(),
            agreements: Vec::new(),
            rating: None,
            icon_url: None,
            downloads: None,
            verified: false,
            momentum: None,
            price: None,
            discount: None,
            controls: Default::default(),
            adult: false,
            min_age: None,
            restricted: false,
            space: None,
            also_needs: None,
            cloud_saves: false,
            through_proton: false,
            beside: None,
            released: None,
            to_come: false,
            adds_to: None,
            owned: false,
            id: AppId::new(SourceKind::Flathub, id),
        }
    }

    fn appstream(&self, key: &str) -> Result<Appstream> {
        if !valid_key(SourceKind::Flathub, key) {
            return Err(Error::NotFound(format!("\"{key}\" is not a Flathub app id")));
        }
        Ok(serde_json::from_str(&self.http.get(&match self.locale.as_str() {
            "en" => format!("{}/appstream/{key}", self.api),
            locale => format!("{}/appstream/{key}?locale={locale}", self.api),
        })?)?)
    }

    /// Up to four screenshot addresses for an app, each the size nearest to what a page shows.
    pub fn screenshots(&self, key: &str) -> Vec<String> {
        let Ok(app) = self.appstream(key) else { return Vec::new() };
        app.screenshots
            .into_iter()
            .filter_map(|shot| {
                let mut sizes: Vec<(u64, String)> =
                    shot.sizes.into_iter().filter_map(|s| Some((number(&s.width)?, own_media(s.src)?))).collect();
                // The smallest that is still at least 600 wide; else the largest there is.
                sizes.sort_by_key(|(width, _)| *width);
                // Wide enough to stay sharp when shown large (on a TV a picture fills
                // the screen): the first of about 1,200 pixels or more, else the widest.
                let pick = sizes.iter().find(|(width, _)| *width >= 1200).or(sizes.last()).cloned();
                pick.map(|(_, src)| src)
            })
            .filter(|src| {
                let path = src.split('?').next().unwrap_or(src).to_ascii_lowercase();
                path.ends_with(".png") || path.ends_with(".jpg") || path.ends_with(".jpeg")
            })
            .take(crate::screenshots::MAX_PICTURES)
            .collect()
    }
}

impl Flathub {
    fn summaries_of(&self, hits: Vec<Hit>) -> Vec<AppSummary> {
        hits.into_iter()
            .filter(|h| valid_key(SourceKind::Flathub, &h.app_id))
            // Not built for this processor: Flatpak would not install it here.
            .filter(|h| h.arches.is_empty() || self.arch.is_none_or(|arch| h.arches.iter().any(|a| a == arch)))
            .map(|h| {
                let filed = h.filed();
                let mut controls = self.declared(&h.app_id);
                controls.touch |= h.mobile_friendly;
                let mut app = self.summary_from(h.app_id, h.name, h.summary, h.developer_name);
                app.controls = controls;
                app.popularity = h.installs_last_month;
                app.license = h.project_license;
                app.icon_url = own_media(h.icon);
                app.verified = h.verification_verified;
                app.momentum = h.trending.map(|t| if t > 0.0 { 0.75 } else { 0.25 });
                crate::categories::map::file_freedesktop(&mut app, &filed);
                app
            })
            .collect()
    }
}

/// The titles of its lists that the day's picks go by (see `picks`).
pub(crate) const TRENDING: &str = "Trending on Flathub";
pub(crate) const UPDATED: &str = "New and updated on Flathub";

const LISTS: [(&str, &str); 3] =
    [("Popular on Flathub", "popular"), (TRENDING, "trending"), (UPDATED, "recently-updated")];
// Flathub files every app under what it is for. Those lists, most used first,
// fill the home page's rows of the same kind: the row is then everything of
// that kind worth having, not only the handful the store names itself.
const KINDS: [(&str, &[&str]); 7] = [
    ("Web browsers", &["category/Network/subcategories?subcategory=WebBrowser&"]),
    ("Music and video", &["category/AudioVideo?"]),
    (
        "Chat and social",
        &[
            "category/Network/subcategories?subcategory=Chat&",
            "category/Network/subcategories?subcategory=InstantMessaging&",
            "category/Network/subcategories?subcategory=Email&",
            "category/Network/subcategories?subcategory=VideoConference&",
        ],
    ),
    ("Games", &["category/Game?"]),
    ("Work and create", &["category/Office?", "category/Graphics?"]),
    ("Utilities", &["category/Utility?"]),
    ("Developer tools", &["category/Development?"]),
];

/// Flathub's lists for the end of the home page, each with its place in Flathub's
/// collections: what is popular, trending and recently updated (after the home
/// page's own rows of them), what is new, and what is most used in each category.
const SHELVES: [(crate::shelves::Shelf, &str); 14] = {
    use crate::shelves::Shelf;
    const fn kind(key: &'static str, title: &'static str, path: &'static str) -> (Shelf, &'static str) {
        (Shelf { key, title, per: 50, first: 1 }, path)
    }
    [
        (Shelf { key: "top", title: "Popular on Flathub", per: 50, first: 2 }, "popular"),
        kind("video", "Popular on Flathub: Audio and video", "category/AudioVideo"),
        kind("games", "Popular on Flathub: Games", "category/Game"),
        kind("new", "New on Flathub", "recently-added"),
        kind("graphics", "Popular on Flathub: Graphics", "category/Graphics"),
        (Shelf { key: "trending", title: TRENDING, per: 50, first: 2 }, "trending"),
        kind("office", "Popular on Flathub: Office", "category/Office"),
        kind("develop", "Popular on Flathub: Development", "category/Development"),
        (Shelf { key: "updated", title: UPDATED, per: 50, first: 2 }, "recently-updated"),
        kind("learning", "Popular on Flathub: Education", "category/Education"),
        kind("science", "Popular on Flathub: Science", "category/Science"),
        kind("chat", "Popular on Flathub: Networking", "category/Network"),
        kind("system", "Popular on Flathub: System", "category/System"),
        kind("utilities", "Popular on Flathub: Utilities", "category/Utility"),
    ]
};

/// A processor as Flathub names it.
pub(crate) fn arch_here(arch: crate::platform::Arch) -> &'static str {
    use crate::platform::Arch;
    match arch {
        Arch::X86_64 => "x86_64",
        Arch::Aarch64 => "aarch64",
        // Flathub builds for those two alone.
        Arch::X86 => "i386",
        Arch::Arm32 => "arm",
        Arch::Riscv64 => "riscv64",
    }
}

/// Flathub's own name for a language, which it wants the region with for two of them.
fn locale_of(code: &str) -> &str {
    match code {
        "" => "en",
        "pt" => "pt-BR",
        "zh" => "zh-Hans-CN",
        other => other,
    }
}

impl Hit {
    /// What Flathub files it under, in its own words. (The main ones come as one word or
    /// as a list.)
    fn filed(&self) -> Vec<String> {
        let main: Vec<String> = match &self.main_categories {
            serde_json::Value::String(one) => vec![one.clone()],
            serde_json::Value::Array(all) => all.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
            _ => Vec::new(),
        };
        main.into_iter().chain(self.sub_categories.iter().cloned()).collect()
    }
}

/// Flathub's most used apps, for `charts`: the first `most` of its list of what is popular,
/// each with its installs in the last month. One request.
pub(crate) fn most_used(http: &dyn Http, language: &str, most: usize) -> Result<Vec<crate::charts::Charted>> {
    let locale = locale_of(language);
    let url = format!("{FLATHUB_API}/collection/popular?page=1&per_page={most}&locale={locale}");
    let said: SearchResponse = serde_json::from_str(&http.get(&url)?)?;
    let charted = said.hits.into_iter().filter_map(|hit| {
        let filed = hit.filed();
        Some(crate::charts::Charted {
            installs: hit.installs_last_month.filter(|installs| *installs > 0)?,
            name: if hit.name.is_empty() { return None } else { hit.name },
            id: hit.app_id,
            author: hit.developer_name.unwrap_or_default(),
            summary: hit.summary,
            icon: own_media(hit.icon),
            license: hit.project_license,
            verified: hit.verification_verified,
            filed,
            arches: hit.arches,
            touch: hit.mobile_friendly,
        })
    });
    Ok(charted.filter(|app| valid_key(SourceKind::Flathub, &app.id)).collect())
}

/// The end of 11 November 2011. Flathub's builder sets the clock to that day, so that a
/// build comes out the same each time, and an app whose own build writes the day into
/// its listing "came out" then: KiCad 10 and Prism Launcher 12 did.
/// [discourse.flathub.org/t/10054, read as a search result on 2026-12-24.]
const BUILD_DATE: i64 = 1_321_056_000;

impl Source for Flathub {
    fn kind(&self) -> SourceKind {
        SourceKind::Flathub
    }

    /// Wherever Flatpak is set up, or can be from the system's own packages (which no
    /// system that is one read-only image takes). (Where
    /// it is not set up yet, or Flathub is turned off in it, its apps are still shown,
    /// each with the way to set it up or turn it on: see `compat::NO_FLATPAK` and
    /// `compat::NO_FLATHUB`. They are no option to install until then, so never
    /// "Best here" either.)
    fn available_on(&self, platform: &Platform) -> bool {
        use crate::platform::LinuxFamily;
        let can_have = |l: &crate::platform::LinuxInfo| {
            l.flatpak || !(l.image || matches!(l.family, LinuxFamily::Alpine | LinuxFamily::Other))
        };
        platform.os == Os::Linux && platform.linux.as_ref().is_some_and(can_have)
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let body = serde_json::json!({ "query": query, "hits_per_page": limit.clamp(1, 50), "page": 1 }).to_string();
        let resp: SearchResponse =
            serde_json::from_str(&self.http.post_json(&format!("{}/search?locale={}", self.api, self.locale), &body)?)?;
        Ok(self.summaries_of(resp.hits))
    }

    /// Its games that say the tag of themselves, in their name, their line or their
    /// keywords, the most installed first: Flathub has no list of a tag, and its search
    /// answers "City Builder" with a weather app too. [Its answers read on 2026-12-26.]
    /// Asked in English, which the tag is in; then in the person's language, for what is
    /// shown of those found.
    fn filed_under(&self, tag: &str, limit: usize) -> Vec<AppSummary> {
        let mut games = self.saying(tag, &crate::tagged::words_for(tag));
        games.retain(|app| app.categories.contains(&"games") && !crate::categories::is_no_game(app.game_kind));
        games.truncate(limit);
        games
    }

    fn tags(&self, key: &str) -> Vec<String> {
        let Ok(app) = self.appstream(key) else { return Vec::new() };
        app.categories.into_iter().chain(app.keywords.unwrap_or_default()).collect()
    }

    /// Flathub lists an app's add-ons by id (each twice over: once is kept), and has
    /// for each what it has for an app. One it cannot describe is left out.
    /// [Read from the real answers for Steam on 2026-12-04: six add-ons.]
    fn add_ons(&self, key: &str) -> Vec<AppSummary> {
        // (More than any app has: Steam, with the most seen, has six.)
        let limit = 40;
        if !valid_key(SourceKind::Flathub, key) {
            return Vec::new();
        }
        let Ok(body) = self.http.get(&format!("{}/addon/{key}", self.api)) else { return Vec::new() };
        let mut ids: Vec<String> = serde_json::from_str(&body).unwrap_or_default();
        ids.retain(|id| valid_key(SourceKind::Flathub, id) && id != key);
        ids.sort();
        ids.dedup();
        ids.truncate(limit);
        let mut found: Vec<AppSummary> = ids
            .iter()
            .filter_map(|id| {
                // (Under the id that was asked for and checked, whatever the answer
                // calls itself.)
                let a = self.appstream(id).ok()?;
                let mut app = self.summary_from(id.clone(), a.name, a.summary, a.developer_name);
                app.icon_url = own_media(a.icon);
                Some(app)
            })
            .collect();
        found.sort_by_key(|app| app.name.to_lowercase());
        found
    }

    /// An add-on says which app it extends.
    fn add_on_to(&self, key: &str) -> Option<AppSummary> {
        let extends = self.appstream(key).ok()?.extends.filter(|id| id != key)?;
        let a = self.appstream(&extends).ok()?;
        let mut app = self.summary_from(extends, a.name, a.summary, a.developer_name);
        app.icon_url = own_media(a.icon);
        Some(app)
    }

    /// What Flathub files under the same kind as this app, most installed first:
    /// its narrowest kind where it names one ("Player"), else its broad one.
    /// [Run against flathub.org for VLC: Spotify, FreeTube, Kodi and mpv came back.]
    fn similar(&self, key: &str, limit: usize) -> Vec<AppSummary> {
        const BROAD: [&str; 11] = [
            "AudioVideo",
            "Development",
            "Education",
            "Game",
            "Graphics",
            "Network",
            "Office",
            "Science",
            "System",
            "Utility",
            "HealthFitness",
        ]; // (not shown)
        let Ok(app) = self.appstream(key) else { return Vec::new() };
        let plain = |name: &&String| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric());
        let Some(broad) = app.categories.iter().filter(plain).find(|name| BROAD.contains(&name.as_str())) else {
            return Vec::new();
        };
        let narrow = app.categories.iter().filter(plain).find(|name| !BROAD.contains(&name.as_str()));
        let path = match narrow {
            Some(narrow) => format!("category/{broad}/subcategories?subcategory={narrow}&"),
            None => format!("category/{broad}?"),
        };
        let url = format!(
            "{}/collection/{path}page=1&per_page={}&locale={}",
            self.api,
            (limit + 1).clamp(2, 50),
            self.locale
        );
        let hits = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<SearchResponse>(&text).ok());
        let mut apps = hits.map(|resp| self.summaries_of(resp.hits)).unwrap_or_default();
        apps.retain(|other| other.id.key != key);
        apps.truncate(limit);
        apps
    }

    /// Flathub's own lists, for a home page with more on it than the bundled few.
    fn collections(&self, limit: usize) -> Vec<(String, Vec<AppSummary>)> {
        let fetch = |path: &str| -> Result<Vec<AppSummary>> {
            let url =
                format!("{}/collection/{path}?page=1&per_page={}&locale={}", self.api, limit.clamp(1, 50), self.locale);
            let resp: SearchResponse = serde_json::from_str(&self.http.get(&url)?)?;
            Ok(self.summaries_of(resp.hits))
        };
        let of_kind = |paths: &[&str]| -> Result<Vec<AppSummary>> {
            let per_list = (limit * 2 / paths.len()).clamp(1, 50);
            let mut lists = Vec::new();
            for path in paths {
                let url = format!("{}/collection/{path}page=1&per_page={per_list}&locale={}", self.api, self.locale);
                let resp: SearchResponse = serde_json::from_str(&self.http.get(&url)?)?;
                lists.push(self.summaries_of(resp.hits).into_iter());
            }
            // Two lists for one row (documents, pictures) take turns.
            let mut apps = Vec::new();
            while lists.iter().any(|list| list.len() > 0) {
                apps.extend(lists.iter_mut().filter_map(Iterator::next));
            }
            Ok(apps)
        };
        // Asked all at once: the page waits as long as the slowest list, not their sum.
        // A list that cannot be fetched is left out; the rest does not wait on it.
        let (kinds, lists) = std::thread::scope(|scope| {
            let kinds: Vec<_> = KINDS.iter().map(|(title, paths)| (title, scope.spawn(|| of_kind(paths)))).collect();
            let lists: Vec<_> = LISTS.iter().map(|(title, path)| (title, scope.spawn(|| fetch(path)))).collect();
            let done = |all: Vec<(&&str, std::thread::ScopedJoinHandle<Result<Vec<AppSummary>>>)>| {
                all.into_iter()
                    .filter_map(|(title, list)| Some((title.to_string(), list.join().ok()?.ok()?)))
                    .filter(|(_, apps)| !apps.is_empty())
                    .collect::<Vec<_>>()
            };
            (done(kinds), done(lists))
        });
        kinds.into_iter().chain(lists).collect()
    }
    fn shelves(&self) -> Vec<crate::shelves::Shelf> {
        SHELVES.iter().map(|(shelf, _)| *shelf).collect()
    }

    /// A page of one of Flathub's lists, fifty at a time. [Run against flathub.org
    /// on 2026-12-12: 69 pages of 50 in its popular, trending and new lists; its
    /// categories from 2 pages (Science) to 15 (Utility).]
    fn shelf(&self, key: &str, page: usize) -> Result<Option<(Vec<AppSummary>, bool)>> {
        let Some((shelf, path)) = SHELVES.iter().find(|(shelf, _)| shelf.key == key) else { return Ok(None) };
        let url = format!("{}/collection/{path}?page={page}&per_page={}&locale={}", self.api, shelf.per, self.locale);
        let resp: SearchResponse = serde_json::from_str(&self.http.get(&url)?)?;
        let pages = resp.pages;
        if resp.hits.is_empty() || (pages > 0 && page > pages) {
            return Ok(None);
        }
        Ok(Some((self.summaries_of(resp.hits), pages > 0 && page >= pages)))
    }

    /// One list in full: page after page of it, until there is enough or no more.
    fn collection(&self, title: &str, limit: usize) -> Vec<AppSummary> {
        let kind = KINDS.iter().find(|(name, _)| *name == title).map(|(_, paths)| paths.to_vec());
        let list = LISTS.iter().find(|(name, _)| *name == title).map(|(_, path)| vec![format!("{path}?")]);
        // (A category of Crumpet Market's is `browse`'s.)
        let Some(paths) = kind.map(|paths| paths.iter().map(|p| p.to_string()).collect::<Vec<_>>()).or(list) else {
            return Vec::new();
        };
        self.pages_of(&paths, limit)
    }

    fn lists_kind(&self, key: &str) -> bool {
        crate::categories::by_key(key)
            .is_some_and(|category| !category.flathub.is_empty() || !category.words.is_empty())
    }

    fn browse(&self, key: &str, game: Option<&str>, limit: usize) -> Option<super::Browsed> {
        let apps = match game {
            Some(kind) => {
                let names = game_subcategories(kind);
                if names.is_empty() {
                    return None;
                }
                // One list each: of several in one address Flathub reads only the first.
                // [2026-12-24: "BlocksGame" with "LogicGame" gave the four of the first.]
                let paths: Vec<String> =
                    names.iter().map(|name| format!("category/Game/subcategories?subcategory={name}&")).collect();
                // (An emulator is filed under the kind of game it plays, too: it has its own list.)
                let own = |app: &AppSummary| match crate::categories::is_no_game(Some(kind)) {
                    true => app.game_kind == Some(kind),
                    false => !crate::categories::is_no_game(app.game_kind),
                };
                self.pages_with(&paths, limit, limit.div_ceil(PAGE).max(1), &own)
            }
            None => self.of_category(crate::categories::by_key(key)?, limit),
        };
        if !apps.is_empty() {
            // Flathub orders a category by how many installed it in the last month.
            return Some(super::Browsed { order: "Most installed on Flathub".to_string(), apps });
        }
        // When Flathub's service does not answer (or has no list of this kind), the copy
        // of its catalog Flatpak keeps on this computer still says what there is. It
        // has no order of its own, so it comes A to Z, and only as the second choice.
        let apps = self.on_disk(key, game, limit);
        (!apps.is_empty())
            .then(|| super::Browsed { order: "Flathub's catalogue on this computer, A to Z".to_string(), apps })
    }

    fn addresses(&self, key: &str) -> Vec<String> {
        let urls = self.appstream(key).ok().and_then(|app| app.urls);
        let urls = urls.map(|urls| [urls.homepage, urls.vcs_browser, urls.bugtracker, urls.help]);
        urls.into_iter().flatten().flatten().collect()
    }

    fn age_on_its_page(&self, key: &str) -> Result<Option<(bool, Option<u8>)>> {
        self.appstream(key).map(|app| Some((app.adult(), app.min_age())))
    }

    fn lists_tell_no_age(&self) -> bool {
        true
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let a = self.appstream(key)?;
        let verified = a.verified();
        let adult = a.adult();
        let min_age = a.min_age();
        let ended = a.is_eol;
        let filed = a.categories.clone();
        let controls = a.controls();
        let mut app = self.summary_from(a.id, a.name, a.summary, a.developer_name);
        app.controls = controls;
        crate::categories::map::file_freedesktop(&mut app, &filed);
        app.verified = verified;
        app.adult = adult;
        app.min_age = min_age;
        if ended {
            app.warning = Some("Flathub says this app is at the end of its life. It gets no more updates.".to_string());
        }
        // How much it is installed comes from a separate small document. Without it the
        // page simply has no such figures.
        let stats = self.http.get(&format!("{}/stats/{key}", self.api)).ok();
        if let Some(stats) = stats.and_then(|text| serde_json::from_str::<Stats>(&text).ok()) {
            app.popularity = stats.installs_last_month;
            app.downloads = stats.installs_total;
        }
        // And the room it takes, from another. [Run against flathub.org for Krita:
        // 642954752, about 643 MB.]
        let summary = self.http.get(&format!("{}/summary/{key}", self.api)).ok();
        app.space = summary.and_then(|text| serde_json::from_str::<Summary>(&text).ok()).and_then(|s| s.installed_size);
        app.license = a.project_license;
        app.icon_url = own_media(a.icon);
        if let Some(urls) = a.urls {
            let safe = |url: Option<String>| url.filter(|u| u.starts_with("https://") && u.len() < 400);
            if let Some(homepage) = safe(urls.homepage) {
                app.homepage = homepage;
            }
            // The other pages its makers name, for whoever wants to say something is
            // broken, give something, read the code, or read how it is used.
            let named = [
                ("bugs", urls.bugtracker),    // (not shown)
                ("donate", urls.donation),    // (not shown)
                ("source", urls.vcs_browser), // (not shown)
                ("help", urls.help),          // (not shown)
            ];
            for (kind, url) in named {
                if let Some(url) = safe(url) {
                    app.links.push((kind, url));
                }
            }
        }
        Ok(app)
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let app = self.appstream(key)?;
        // Size and processors come from a second, small document. Without it the app is
        // still listed, just with no size.
        let summary: Option<Summary> = self
            .http
            .get(&format!("{}/summary/{key}", self.api))
            .ok()
            .and_then(|body| serde_json::from_str(&body).ok());
        let (size, arches) = summary.map(|s| (s.download_size.unwrap_or(0), s.arches)).unwrap_or_default();
        let latest = app.releases.first();
        let published = latest
            .and_then(|r| number(&r.timestamp))
            .filter(|secs| *secs as i64 > BUILD_DATE)
            .map(|secs| crate::model::date_from_unix(secs as i64))
            .unwrap_or_default();
        // Many releases say nothing about what changed. Then there is no "What's new":
        // repeating the app's description under that heading would be untrue.
        let notes = unwrapped(latest.and_then(|r| r.description.as_deref()).unwrap_or(""));
        // The versions before it, by name and day only: Flathub installs the newest,
        // but when the others came out says how often the app is worked on.
        let earlier: Vec<Release> = app
            .releases
            .iter()
            .skip(1)
            .take(12)
            .filter_map(|r| {
                Some(Release {
                    version: r.version.clone()?,
                    published: crate::model::date_from_unix(number(&r.timestamp)? as i64),
                    prerelease: false,
                    downloads: None,
                    notes: String::new(),
                    assets: Vec::new(),
                })
            })
            .collect();
        let mut releases = vec![Release {
            version: latest.and_then(|r| r.version.clone()).unwrap_or_else(|| "latest".to_string()),
            published,
            prerelease: false,
            downloads: None,
            notes,
            assets: vec![Asset {
                name: key.to_string(),
                size,
                // From Fedora's own Flatpak remote where Flathub is off here and that
                // has the app: nothing needs turning on (see `FEDORA_REMOTE`).
                url: match Flathub::turned_off(&self.roots) && self.in_fedora_remote(key) {
                    true => format!("{FEDORA_REMOTE}{key}"),
                    false => String::new(),
                },
                digest: None,
                info: Some(AssetInfo {
                    format: Format::FlathubApp,
                    os: TargetOs::Known(Os::Linux),
                    arch: arch_for(&arches),
                    libc: None,
                    tv: false,
                    debug: false,
                    android: None,
                }),
                adds_source: None,
                classic: false,
            }],
        }];
        releases.extend(earlier);
        Ok(releases)
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        Ok(self.appstream(key).ok().map(|a| unwrapped(&a.description)).filter(|text| !text.is_empty()))
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        self.screenshots(key)
    }

    fn safety(&self, key: &str) -> Vec<crate::safety::Fact> {
        let summary: Option<Summary> = self
            .http
            .get(&format!("{}/summary/{key}", self.api))
            .ok()
            .and_then(|body| serde_json::from_str(&body).ok());
        // Nothing is said of an app whose permissions could not be read.
        let Some(asked) = summary.and_then(|summary| summary.metadata).map(|metadata| metadata.permissions) else {
            return Vec::new();
        };
        crate::safety::of_flatpak(
            key,
            &asked.filesystems,
            &asked.devices,
            &asked.shared,
            &asked.sockets,
            &asked.talks(),
        )
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::FlathubApp.label())
    }
}

/// Which processors the app is built for. When Flathub lists none, it is not second-guessed.
fn arch_for(arches: &[String]) -> TargetArch {
    use crate::platform::Arch;
    let known: Vec<Arch> = arches
        .iter()
        .filter_map(|a| match a.as_str() {
            "x86_64" => Some(Arch::X86_64),
            "aarch64" => Some(Arch::Aarch64),
            _ => None,
        })
        .collect();
    match known.as_slice() {
        [only] => TargetArch::One(*only),
        _ => TargetArch::Any,
    }
}

/// An AppStream description as text. Makers wrap its paragraphs as they wrap their code,
/// and Flathub passes the breaks on ("that plays most\n      multimedia files"): in HTML
/// they are spaces, and kept they ended VLC's and GIMP's lines in mid-sentence.
pub(crate) fn unwrapped(html: &str) -> String {
    // (Without a tag it is no HTML, and its breaks are all the shape it has.)
    match html.contains('<') {
        true => strip_html(&html.replace(['\n', '\r'], " ")),
        false => strip_html(html),
    }
}

/// AppStream descriptions are a small subset of HTML: paragraphs and lists.
pub fn strip_html(html: &str) -> String {
    let mut out = String::new();
    let mut after_heading = false;
    let mut item_opened = false;
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        // (A comment ends at its own mark, not at the first `>` in it.)
        if rest[open..].starts_with("<!--") {
            rest = rest[open..].find("-->").map_or("", |end| &rest[open + end + 3..]);
            continue;
        }
        let Some(close) = rest[open..].find('>') else {
            rest = "";
            break;
        };
        let tag = rest[open + 1..open + close].trim().to_ascii_lowercase();
        // By its name alone: Steam writes `<p class="bb_paragraph">` and
        // `<h2 class="bb_tag">`, which read as nothing at all ran a heading into the
        // paragraph after it ("BUILD YOUR OWN VIKING LEGENDBecome Eivor").
        let name = tag.split(|c: char| c.is_whitespace() || c == '/' && !tag.starts_with('/')).next().unwrap_or("");
        let heading = |name: &str| {
            name.len() == 2 && name.starts_with('h') && name[1..].chars().all(|c| ('1'..='6').contains(&c))
        };
        // (What follows a heading starts right under it, not after a blank line.)
        let under_heading = std::mem::take(&mut after_heading);
        // (And an item's own paragraph starts beside its bullet: Steam writes
        // `<li><p class="bb_paragraph">`, which left the "•" alone on its line.)
        let in_item = std::mem::take(&mut item_opened);
        match name {
            "li" => {
                out.push_str("\n•  ");
                item_opened = true;
            }
            "p" | "div" if under_heading || in_item => {}
            "/p" | "/ul" | "/ol" | "/div" | "br" | "p" | "div" => out.push('\n'),
            // A heading is a line of its own, after a blank one.
            name if heading(name) => out.push_str("\n\n"),
            name if name.strip_prefix('/').is_some_and(heading) => {
                out.push('\n');
                after_heading = true;
            }
            _ => {}
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    let text = decode_entities(&out);
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        // Spaces run together as a browser runs them (GOG pads with `&nbsp;`), all
        // but the room kept after a list's bullet.
        let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let line = match line.trim_start().strip_prefix('•') {
            Some(item) => format!("•  {}", words(item)),
            None => words(line),
        };
        // One blank line between paragraphs at most.
        if line.is_empty() && lines.last().is_none_or(|l| l.is_empty()) {
            continue;
        }
        lines.push(line);
    }
    lines.join("\n").trim().to_string()
}

/// HTML's character references as the characters they stand for: the named ones
/// stores use (`&nbsp;`, `&amp;`, `&mdash;`) and numbered ones (`&#39;`, `&#x1F430;`).
/// In one pass, so `&amp;nbsp;` stays the text "&nbsp;". One not known is left as it is.
pub fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // (Looked for only as far as a name is long: a text of nothing but `&` would be
        // gone through again for each.)
        let end = rest.bytes().skip(1).take(10).position(|byte| byte == b';').map(|i| i + 1);
        let decoded = end.and_then(|end| {
            let name = &rest[1..end];
            let character = match name {
                "nbsp" => Some('\u{a0}'),
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "mdash" => Some('—'),
                "ndash" => Some('–'),
                "hellip" => Some('…'),
                "lsquo" => Some('‘'),
                "rsquo" => Some('’'),
                "ldquo" => Some('“'),
                "rdquo" => Some('”'),
                "copy" => Some('©'),
                "reg" => Some('®'),
                "trade" => Some('™'),
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => number.parse().ok(),
                    };
                    code.and_then(char::from_u32)
                }
            }?;
            Some((character, end))
        });
        match decoded {
            Some((character, end)) => {
                out.push(character);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_games_among_the_flatpaks_are_known_by_their_menu_entries() {
        let root = std::env::temp_dir().join(format!("crumpet-flathub-games-{}", std::process::id()));
        let put = |id: &str, categories: &str| {
            let share = root.join("app").join(id).join("current/active/export/share");
            std::fs::create_dir_all(share.join("applications")).unwrap();
            let menu = format!("[Desktop Entry]\nName={}\nCategories={categories}\n", id.rsplit('.').next().unwrap());
            std::fs::write(share.join("applications").join(format!("{id}.desktop")), menu).unwrap();
            share
        };
        let share = put("org.example.Moss", "Game;StrategyGame;");
        let icons = share.join("icons/hicolor/128x128/apps");
        std::fs::create_dir_all(&icons).unwrap();
        std::fs::write(icons.join("org.example.Moss.png"), b"png").unwrap();
        put("org.example.Editor", "Utility;TextEditor;");
        put("org.example.Console", "Game;Emulator;");
        // (As Steam's own menu entry files it.)
        put("com.valvesoftware.Steam", "Network;FileTransfer;Game;");
        put("net.lutris.Lutris", "Game;");
        // One with its picture as a drawing only, and the PNG its build made of it.
        let share = put("org.example.Pebbles", "GNOME;Game;LogicGame;");
        std::fs::create_dir_all(share.join("icons/hicolor/scalable/apps")).unwrap();
        std::fs::write(share.join("icons/hicolor/scalable/apps/org.example.Pebbles.svg"), b"svg").unwrap();
        let made = root.join("app/org.example.Pebbles/current/active/files/share/app-info/icons/flatpak/128x128");
        std::fs::create_dir_all(&made).unwrap();
        std::fs::write(made.join("org.example.Pebbles.png"), b"png").unwrap();
        let games = installed_games(std::slice::from_ref(&root));
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(games.len(), 2, "{games:?}");
        assert_eq!(games[1].2, Some(made.join("org.example.Pebbles.png")));
        assert_eq!((games[0].0.as_str(), games[0].1.as_str()), ("org.example.Moss", "Moss"));
        assert_eq!(games[0].2, Some(icons.join("org.example.Moss.png")));
    }

    #[test]
    fn flathub_turned_off_in_flatpak_is_known() {
        let root = std::env::temp_dir().join(format!("bilby-flathub-off-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("repo")).unwrap();
        let config = |text: &str| std::fs::write(root.join("repo/config"), text).unwrap();
        let roots = vec![root.clone()];
        // Fedora's, before its third-party sources are on.
        config("[core]\nrepo_version=1\n\n[remote \"fedora\"]\nurl=oci+https://registry.fedoraproject.org\n\n[remote \"flathub\"]\nurl=https://dl.flathub.org/repo/\nxa.disable=true\n");
        assert!(Flathub::turned_off(&roots));
        config("[remote \"flathub\"]\nurl=https://dl.flathub.org/repo/\n");
        assert!(!Flathub::turned_off(&roots));
        // Not there at all: not "turned off" (it is set up by other means).
        config("[core]\nrepo_version=1\n");
        assert!(!Flathub::turned_off(&roots));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Fedora with Flathub off: an app its own remote has too is installed from there
    /// ("Fedora Flatpaks"), with nothing to turn on.
    #[test]
    fn an_app_fedoras_own_remote_has_is_installed_from_it() {
        let root = std::env::temp_dir().join(format!("bilby-fedora-remote-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let catalog = root.join("appstream/fedora/x86_64/active");
        std::fs::create_dir_all(&catalog).unwrap();
        std::fs::write(
            catalog.join("appstream.xml"),
            "<components><component type=\"desktop-application\"><id>org.gnome.Calculator</id></component></components>",
        )
        .unwrap();
        let flathub =
            Flathub::new(Arc::new(crate::demo::DemoHttp), vec![root.clone()]).for_arch(crate::platform::Arch::X86_64);
        assert!(flathub.in_fedora_remote("org.gnome.Calculator"));
        assert!(!flathub.in_fedora_remote("com.spotify.Client"));
        let asset = Asset {
            name: "org.gnome.Calculator".into(),
            url: format!("{FEDORA_REMOTE}org.gnome.Calculator"),
            info: Some(AssetInfo {
                format: Format::FlathubApp,
                os: TargetOs::Known(Os::Linux),
                arch: TargetArch::Unknown,
                libc: None,
                tv: false,
                debug: false,
                android: None,
            }),
            ..Asset::default()
        };
        let plan =
            crate::plan::plan(&asset, asset.info.as_ref().unwrap(), &Platform::preset("linux-x64-fedora").unwrap());
        assert_eq!(plan.command.as_deref(), Some("flatpak install fedora org.gnome.Calculator"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Steam's headings and paragraphs, with their classes, each on lines of their own.
    #[test]
    fn a_heading_is_a_line_of_its_own() {
        let html = r#"<h2 class="bb_tag" >BUILD YOUR OWN VIKING LEGEND</h2><p class="bb_paragraph" >Become Eivor.</p><h2 class="bb_tag">EXPLORE</h2><p class="bb_paragraph">Sail.<br>Fight.</p><ul class="bb_ul"><li>One</li><li>Two</li></ul>"#;
        assert_eq!(
            strip_html(html),
            "BUILD YOUR OWN VIKING LEGEND\nBecome Eivor.\n\nEXPLORE\nSail.\nFight.\n\n•  One\n•  Two"
        );
    }

    /// Steam's list items, each a paragraph with a title: the title beside its bullet,
    /// not on a line under a bullet alone (as Path of Exile 2's page has them).
    #[test]
    fn an_items_paragraph_starts_beside_its_bullet() {
        let html = r#"<h2 class="bb_tag" >Key Features</h2><ul class="bb_ul"><li><p class="bb_paragraph" ><strong>Ten Character Classes</strong><br>Two for each pair.</p></li><li><p class="bb_paragraph" ><strong>New Skill Gems</strong><br>Socket them.</p></li></ul><p>After.</p>"#;
        assert_eq!(
            strip_html(html),
            "Key Features\n\n•  Ten Character Classes\nTwo for each pair.\n\n•  New Skill Gems\nSocket them.\n\nAfter."
        );
    }

    #[test]
    fn a_flatpakref_from_flathub_names_its_app() {
        let gimp = "[Flatpak Ref]\nName=org.gimp.GIMP\nBranch=stable\nTitle=org.gimp.GIMP from flathub\nIsRuntime=false\nUrl=https://dl.flathub.org/repo/\nSuggestRemoteName=flathub\nGPGKey=mQINBFlD\n";
        assert_eq!(app_of_flatpakref(gimp).as_deref(), Some("org.gimp.GIMP"));
        let elsewhere = gimp.replace("https://dl.flathub.org/repo/", "https://example.org/repo/");
        assert_eq!(app_of_flatpakref(&elsewhere), None, "another repository is not Flathub's to vouch for");
        assert_eq!(app_of_flatpakref(&gimp.replace("IsRuntime=false", "IsRuntime=true")), None);
        assert_eq!(app_of_flatpakref("Name=org.gimp.GIMP\nUrl=https://dl.flathub.org/repo/"), None, "not a flatpakref");
    }

    #[test]
    fn a_description_shows_the_characters_its_html_stands_for() {
        // As GOG writes them: padding, a rabbit by number, an ampersand.
        let gog = "<p>A&nbsp;&nbsp;&nbsp;game &amp; its comic &#x1F430; &#39;n&#39; more&hellip;</p>";
        assert_eq!(strip_html(gog), "A game & its comic 🐰 'n' more…");
        // Decoded once: what was written as "&amp;nbsp;" is the text "&nbsp;".
        assert_eq!(decode_entities("&amp;nbsp; &unknown; & ; &#xZZ;"), "&nbsp; &unknown; & ; &#xZZ;");
    }

    /// As Flathub sends VLC's: wrapped where its makers wrapped it.
    #[test]
    fn a_wrapped_paragraph_is_one_line() {
        let vlc = "<p>A media player that plays most\n      multimedia files.</p>\n    <p>It has:</p>\n    <ul>\n      <li>Many\r\n        codecs</li>\n      <li>Skins</li>\n    </ul>\n    ";
        assert_eq!(
            unwrapped(vlc),
            "A media player that plays most multimedia files.\n\nIt has:\n\n•  Many codecs\n•  Skins"
        );
        assert_eq!(unwrapped("One.\nTwo."), "One.\nTwo.", "no HTML: its breaks are meant");
        // What an app's page is given: Kodi's two paragraphs, as Flathub answered.
        struct Kodi;
        impl Http for Kodi {
            fn get(&self, _: &str) -> crate::error::Result<String> {
                Ok(include_str!("../../tests/fixtures/flathub_appstream_kodi.json").replacen(
                    r#""description":null"#,
                    r#""description":"<p>Mends\n  a crash.</p>""#,
                    1,
                ))
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> crate::error::Result<String> {
                Err(crate::error::Error::NotFound(url.to_string()))
            }
        }
        let flathub = Flathub::with_api(Arc::new(Kodi), FLATHUB_API, Vec::new());
        let about = flathub.about("tv.kodi.Kodi").unwrap().unwrap();
        assert_eq!(about.lines().filter(|line| !line.is_empty()).count(), 2, "{about}");
        assert_eq!(flathub.releases("tv.kodi.Kodi").unwrap()[0].notes, "Mends a crash.");
    }

    #[test]
    fn descriptions_lose_their_markup_and_keep_their_shape() {
        let html = "<p>A &amp; B make notes.</p><p>Features:</p><ul><li>Fast</li><li>Works &lt;offline&gt;</li></ul><p>Enjoy</p>";
        assert_eq!(strip_html(html), "A & B make notes.\n\nFeatures:\n\n•  Fast\n•  Works <offline>\n\nEnjoy");
        assert_eq!(strip_html("plain"), "plain");
        assert_eq!(strip_html("broken <p"), "broken");
        assert_eq!(strip_html("a<!-- 1 > 0, <b>unseen</b> -->b<!-- never ended > c"), "ab");
        assert_eq!(strip_html(""), "");
    }

    /// How an app is used comes from what its makers declare on Flathub: Kodi a TV
    /// remote and a gamepad, SuperTuxKart a gamepad. (Flathub's own answers.)
    #[test]
    fn how_an_app_is_used_is_read_from_what_its_makers_declare() {
        let kodi: Appstream =
            serde_json::from_str(include_str!("../../tests/fixtures/flathub_appstream_kodi.json")).unwrap();
        let controls = kodi.controls();
        assert!(controls.remote && controls.gamepad && !controls.touch);
        let kart: Appstream =
            serde_json::from_str(include_str!("../../tests/fixtures/flathub_appstream_supertuxkart.json")).unwrap();
        let controls = kart.controls();
        assert!(!controls.remote && controls.gamepad);
    }

    /// Each of Flathub's lists is followed page by page to its last, the home page's
    /// own rows from their second page.
    #[test]
    fn flathubs_lists_are_followed_to_their_last_page() {
        struct Pages;
        impl Http for Pages {
            fn get(&self, url: &str) -> crate::error::Result<String> {
                let hit = r#"{"app_id":"org.example.Paint","name":"Paint","summary":"Paints"}"#;
                let page = |n: usize| url.contains(&format!("?page={n}&"));
                Ok(match url.rsplit_once("/collection/").map_or("", |(_, rest)| rest.split('?').next().unwrap_or("")) {
                    "category/Graphics" if page(1) || page(2) => format!(r#"{{"hits":[{hit}],"totalPages":2}}"#),
                    "category/Graphics" => r#"{"hits":[],"totalPages":2}"#.to_string(),
                    "popular" if page(2) => format!(r#"{{"hits":[{hit}],"totalPages":69}}"#),
                    _ => return Err(crate::error::Error::NotFound(url.to_string())),
                })
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> crate::error::Result<String> {
                Err(crate::error::Error::NotFound(url.to_string()))
            }
        }
        let flathub = Flathub::with_api(Arc::new(Pages), FLATHUB_API, Vec::new());
        let shelves = flathub.shelves();
        assert!(shelves.len() >= 10 && shelves.iter().any(|s| s.title == "Popular on Flathub: Graphics"));
        let (apps, last) = flathub.shelf("graphics", 1).unwrap().unwrap();
        assert_eq!((apps[0].name.as_str(), last), ("Paint", false));
        assert!(flathub.shelf("graphics", 2).unwrap().unwrap().1, "its last page says so");
        assert!(flathub.shelf("graphics", 3).unwrap().is_none());
        let popular = shelves.iter().find(|s| s.key == "top").unwrap();
        assert_eq!((popular.title, popular.first), ("Popular on Flathub", 2), "the home page's row, continued");
        assert!(flathub.shelf("top", 2).unwrap().is_some());
    }

    /// An app's add-ons are listed once each, by name, and an add-on's own details
    /// are read though Flathub sends nothing where an app has lists.
    #[test]
    fn an_apps_add_ons_are_listed_and_can_be_read() {
        struct Flathubs;
        impl Http for Flathubs {
            fn get(&self, url: &str) -> crate::error::Result<String> {
                // As Flathub answered for Steam: every id twice.
                let answer = match url.rsplit_once("/api/v2/").map_or("", |(_, path)| path) {
                    "addon/com.example.Game" => {
                        r#"["com.example.Game.Tool.Zed","com.example.Game.Tool.Ay","../x","com.example.Game.Tool.Zed","com.example.Game.Tool.Ay","com.example.Game.Gone"]"#
                    }
                    "appstream/com.example.Game.Tool.Zed" => {
                        r#"{"id":"com.example.Game.Tool.Zed","name":"Zed tool","summary":"Does zed","type":"addon","extends":"com.example.Game","categories":null,"icon":null,"icons":null,"releases":[],"screenshots":null,"description":null,"developer_name":null}"#
                    }
                    "appstream/com.example.Game.Tool.Ay" => {
                        r#"{"id":"com.example.Game.Tool.Ay","name":"Ay tool","summary":"Does ay","type":"addon","extends":"com.example.Base","categories":null,"releases":null}"#
                    }
                    "appstream/com.example.Base" => {
                        r#"{"id":"com.example.Base","name":"Ay tool's game","summary":"A game"}"#
                    }
                    "addon/com.example.Plain" => "[]",
                    _ => return Err(crate::error::Error::NotFound(url.to_string())),
                };
                Ok(answer.to_string())
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> crate::error::Result<String> {
                Err(crate::error::Error::NotFound(url.to_string()))
            }
        }
        let root = std::env::temp_dir().join(format!("bilby-flathub-addons-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("runtime").join("com.example.Game.Tool.Zed")).unwrap();
        let flathub = Flathub::new(Arc::new(Flathubs), vec![root.clone()]);
        let found = flathub.add_ons("com.example.Game");
        let names: Vec<&str> = found.iter().map(|app| app.name.as_str()).collect();
        assert_eq!(names, ["Ay tool", "Zed tool"]);
        assert_eq!(found[1].id, AppId::new(SourceKind::Flathub, "com.example.Game.Tool.Zed"));
        // An add-on is kept among the runtimes: the one that is there is known to be.
        assert!(is_installed(std::slice::from_ref(&root), "com.example.Game.Tool.Zed"));
        assert!(!is_installed(std::slice::from_ref(&root), "com.example.Game.Tool.Ay"));
        // There to be used by its app: nothing of its own to start.
        assert!(!can_be_started(std::slice::from_ref(&root), "com.example.Game.Tool.Zed"));
        // Its own page can be made of what Flathub has for it.
        assert_eq!(flathub.summary("com.example.Game.Tool.Zed").unwrap().name, "Zed tool");
        assert_eq!(flathub.releases("com.example.Game.Tool.Zed").unwrap().len(), 1);
        assert!(flathub.add_ons("com.example.Plain").is_empty());
        assert!(flathub.add_ons("com.example.Unknown").is_empty());
        assert!(flathub.add_ons("../x").is_empty());
        // An add-on names the app it is for; one that names none, or one Flathub
        // does not have, has none.
        assert_eq!(
            flathub.add_on_to("com.example.Game.Tool.Ay").map(|app| app.name).as_deref(),
            Some("Ay tool's game")
        );
        assert!(flathub.add_on_to("com.example.Game.Tool.Zed").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_search_keeps_to_what_is_built_for_this_processor() {
        struct Nowhere;
        impl Http for Nowhere {
            fn get(&self, url: &str) -> crate::error::Result<String> {
                Err(crate::error::Error::NotFound(url.to_string()))
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> crate::error::Result<String> {
                Err(crate::error::Error::NotFound(url.to_string()))
            }
        }
        // As Flathub answered a search for "spotify": its own client is x86_64 only.
        let answer = r#"{"hits": [
            {"app_id": "com.spotify.Client", "name": "Spotify", "arches": ["x86_64"]},
            {"app_id": "io.github.hrkfdn.ncspot", "name": "ncspot", "arches": ["aarch64", "x86_64"]},
            {"app_id": "org.example.Old", "name": "Old"}]}"#;
        let names = |arch| {
            let found: SearchResponse = serde_json::from_str(answer).unwrap();
            let flathub = Flathub::new(Arc::new(Nowhere), Vec::new()).for_arch(arch);
            flathub.summaries_of(found.hits).into_iter().map(|app| app.name).collect::<Vec<_>>()
        };
        use crate::platform::Arch;
        assert_eq!(
            names(Arch::Aarch64),
            ["ncspot", "Old"],
            "not built for arm64: left out (and one that does not say, kept)"
        );
        assert_eq!(names(Arch::X86_64), ["Spotify", "ncspot", "Old"]);
    }

    #[test]
    fn a_search_says_how_each_app_is_used_by_the_catalog_on_this_device() {
        use crate::{model::Fit, platform::FormFactor::Mobile};
        struct Nowhere;
        impl Http for Nowhere {
            fn get(&self, url: &str) -> crate::error::Result<String> {
                Err(crate::error::Error::NotFound(url.to_string()))
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> crate::error::Result<String> {
                Err(crate::error::Error::NotFound(url.to_string()))
            }
        }
        let root = std::env::temp_dir().join(format!("fetch-flathub-declared-{}", std::process::id()));
        let folder = root.join("appstream/flathub/x86_64/active");
        std::fs::create_dir_all(&folder).unwrap();
        // As Flathub's catalog has them (2026-12-21), shortened.
        std::fs::write(
            folder.join("appstream.xml"),
            r#"<components><component type="desktop-application"><id>com.slack.Slack</id><name>Slack</name>
<requires><control>keyboard</control><control>pointing</control><display_length>768</display_length></requires></component>
<component type="desktop-application"><id>io.sourceforge.pysolfc.PySolFC</id><name>PySolFC</name>
<requires><control>pointing</control><control>tablet</control><control>touch</control></requires></component>
<component type="runtime"><id>org.example.Runtime</id><requires><control>pointing</control></requires></component></components>"#,
        )
        .unwrap();
        let answer = r#"{"hits": [
            {"app_id": "com.slack.Slack", "name": "Slack", "isMobileFriendly": false},
            {"app_id": "io.sourceforge.pysolfc.PySolFC", "name": "PySolFC"},
            {"app_id": "org.example.Pocketable", "name": "Pocketable", "isMobileFriendly": true}]}"#;
        let found: SearchResponse = serde_json::from_str(answer).unwrap();
        let apps = Flathub::new(Arc::new(Nowhere), vec![root.clone()]).summaries_of(found.hits);
        assert_eq!(apps[0].fit_for_tv(), Fit::Desk, "it requires a mouse and a keyboard");
        assert_ne!(apps[1].fit_for_tv(), Fit::Desk, "touch does as well as a mouse");
        assert_eq!(apps[2].fit(Mobile), Some(Fit::Phone));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn processors_are_only_narrowed_when_flathub_names_exactly_one() {
        assert_eq!(arch_for(&["x86_64".into()]), TargetArch::One(crate::platform::Arch::X86_64));
        assert_eq!(arch_for(&["x86_64".into(), "aarch64".into()]), TargetArch::Any);
        assert_eq!(arch_for(&[]), TargetArch::Any);
    }

    #[test]
    fn pictures_come_only_from_flathubs_own_host() {
        assert!(own_media(Some("https://dl.flathub.org/media/a/icon.png".into())).is_some());
        assert!(own_media(Some("https://evil.example/icon.png".into())).is_none());
        assert!(own_media(Some("http://dl.flathub.org/a.png".into())).is_none());
        assert!(own_media(None).is_none());
    }
}
