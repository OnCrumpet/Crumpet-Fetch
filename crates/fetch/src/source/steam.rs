//! Steam, through the storefront's public JSON.
//!
//! * `GET https://store.steampowered.com/api/storesearch/?term=...`
//! * `GET https://store.steampowered.com/api/appdetails?appids=...`
//!
//! The store does not install anything from Steam itself. It hands over to the Steam
//! app with Steam's own links (`steam://install/620`, `steam://rungameid/620`), and
//! Steam does the rest: signing in, payment, downloading, running. What is installed is
//! read from the files Steam keeps beside its library.

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::model::{AddsTo, AppId, AppSummary, Asset, Beside, Controls, Discount, Rating, Release, SourceKind, Video};
use crate::platform::{FormFactor, Os, Platform};
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const STEAM_API: &str = "https://store.steampowered.com/api";

/// A language of Crumpet Market's (`de`) as Steam names it (`german`): `None` for one Steam
/// has nothing in. \[Each asked of the real service on 2026-12-05; it has none in
/// Arabic or Hindi.\]
/// The language Steam's own words (a game's description, its genres) are asked in:
/// the person's, as Steam names it, English where Steam has no name for theirs.
static LANGUAGE: std::sync::RwLock<&str> = std::sync::RwLock::new("english");

/// Ask Steam for its own words in this language (one of Crumpet Market's, by its code).
pub fn speak(code: &str) {
    *LANGUAGE.write().unwrap() = language_name(code).unwrap_or("english");
}

pub fn language_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "en" => "english",   // (not shown)
        "es" => "spanish",   // (not shown)
        "fr" => "french",    // (not shown)
        "de" => "german",    // (not shown)
        "pt" => "brazilian", // (not shown)
        "it" => "italian",   // (not shown)
        "ru" => "russian",   // (not shown)
        "zh" => "schinese",  // (not shown)
        "ja" => "japanese",  // (not shown)
        "ko" => "koreana",   // (not shown)
        _ => return None,
    })
}

pub struct Steam {
    http: Arc<dyn Http>,
    api: String,
    /// Where Steam answers questions about many apps at once.
    browse: String,
    protondb: String,
    store: String,
    /// Whose prices to ask for.
    country: String,
    /// Family mode is on with an age: a game's rating is then looked for harder, and
    /// one that cannot be learnt is not shown. Shared with the catalog, which sets it.
    ages_matter: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Whether Steam is here is not to be told: every device is answered as one without
    /// it. Shared with the catalog too (see [`crate::Catalog::answer_anybody`]).
    for_anybody: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The person switched ProtonDB off: it is not asked. Shared with the catalog (see
    /// `Catalog::ask_protondb`).
    no_protondb: std::sync::Arc<std::sync::atomic::AtomicBool>,
    os: Os,
    /// A gaming handheld: Valve's test on the Steam Deck is then always asked for.
    handheld: bool,
    /// This machine's processor: Steam's games are built for x86 processors.
    arch: crate::platform::Arch,
    /// Steam's `steamapps` folders on this machine.
    libraries: Vec<PathBuf>,
    /// Whether the Steam app is there to hand over to.
    /// Is Steam on this device? `None`: looked up each time it is asked.
    present: Option<bool>,
}

/// The folders the Steam app itself may live in, for the person running the store:
/// those of them that are Steam's.
pub fn roots(os: Os) -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    roots_at(os, home)
}

fn roots_at(os: Os, home: Option<PathBuf>) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = match (os, home) {
        (Os::Linux, Some(home)) => vec![
            home.join(".local/share/Steam"),
            home.join(".steam/steam"),
            // Steam installed as a Flatpak.
            home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
            // And as a Snap, whose own folder is a home to it.
            home.join("snap/steam/common/.local/share/Steam"),
        ],
        (Os::MacOs, Some(home)) => vec![home.join("Library/Application Support/Steam")],
        (Os::Windows, _) => {
            vec![PathBuf::from(r"C:\Program Files (x86)\Steam"), PathBuf::from(r"C:\Program Files\Steam")]
        }
        _ => Vec::new(),
    };
    // Only where Steam keeps games. The folder alone is not Steam: Proton, fetched to
    // run a Windows program, puts its files in a folder of the same name.
    roots.retain(|root| root.join("steamapps").is_dir()); // (not shown)
    roots
}

/// Where Steam keeps its library, for the person running the store.
pub fn default_libraries(os: Os) -> Vec<PathBuf> {
    libraries_of(&roots(os))
}

/// The same for a Steam in one of these folders.
pub fn libraries_of(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut libraries: Vec<PathBuf> = Vec::new();
    for root in roots {
        libraries.push(root.join("steamapps"));
        // Games on other drives: each is a "path" line in this file.
        let listed = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")).unwrap_or_default();
        libraries.extend(other_libraries(&listed));
    }
    libraries.dedup();
    libraries
}

/// The `"path"  "D:\\Games"` lines of Steam's list of library folders.
fn other_libraries(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|line| {
            let mut quoted = line.split('"').skip(1).step_by(2);
            (quoted.next()? == "path").then(|| quoted.next())?
        })
        .map(|path| PathBuf::from(path.replace("\\\\", "\\")).join("steamapps"))
        .collect()
}

/// Is Steam on this device, by what can start it? Not by a folder of its name: Proton,
/// fetched to run a Windows program, makes one on Linux, and a Steam installed but
/// never started has no library yet (it stayed "Install Steam" on Windows and Linux
/// until it had been run once).
/// - Linux: its own program (`steam` on the PATH, in `/usr/games` as Debian puts it,
///   or the Snap's), or its Flatpak, for everyone or for the person.
/// - Windows: `steam.exe` where its installer puts it. macOS: `Steam.app`.
///
/// [The Windows and macOS places are those their installers use by default; not
/// tried on either. A Steam installed elsewhere is still found by its library.]
pub fn installed_here(os: Os) -> bool {
    if let Some(said) = ASSUMED.with(std::cell::Cell::get) {
        return said;
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    match os {
        Os::Linux => {
            let path = std::env::var_os("PATH").unwrap_or_default();
            let program = std::env::split_paths(&path)
                .chain([PathBuf::from("/usr/games"), PathBuf::from("/snap/bin")])
                .any(|folder| folder.join("steam").is_file()); // (not shown)
            let flatpak = "app/com.valvesoftware.Steam"; // (not shown)
            let user = home.map(|home| home.join(".local/share/flatpak").join(flatpak));
            program || Path::new("/var/lib/flatpak").join(flatpak).is_dir() || user.is_some_and(|place| place.is_dir())
        }
        Os::Windows => {
            let folders = ["ProgramFiles(x86)", "ProgramFiles"]; // (not shown)
            folders
                .iter()
                .filter_map(std::env::var_os)
                .map(PathBuf::from)
                .chain([PathBuf::from(r"C:\Program Files (x86)"), PathBuf::from(r"C:\Program Files")])
                .any(|folder| folder.join("Steam").join("steam.exe").is_file()) // (not shown)
                || !default_libraries(os).is_empty()
        }
        Os::MacOs => {
            Path::new("/Applications/Steam.app").exists()
                || home.is_some_and(|home| home.join("Applications/Steam.app").exists())
                || !default_libraries(os).is_empty()
        }
        _ => false,
    }
}

thread_local! {
    /// Whether Steam is on this device, as a caller on this thread said it is (a
    /// test's stand-in Steam), in place of looking (see [`assume_installed`]).
    static ASSUMED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Take Steam to be on this device, or not, for what this thread asks from now on;
/// `None` looks again. For a test with a Steam library of its own, which must not
/// depend on whether the computer it runs on has Steam.
pub fn assume_installed(here: Option<bool>) {
    ASSUMED.with(|assumed| assumed.set(here));
}

/// A value of Steam's manifest of an app (`"StateFlags" "4"`), by its key.
fn manifest_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let mut parts = line.split('"').skip(1).step_by(2);
        (parts.next()?.eq_ignore_ascii_case(key)).then(|| parts.next().map(str::to_string))?
    })
}

/// What Steam's manifest of an app says of it: whether it is wholly installed, and
/// how much of what it is fetching has come (bytes done, of bytes to come; nothing
/// to come is `(0, 0)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManifestState {
    pub installed: bool,
    pub downloaded: u64,
    pub to_download: u64,
}

impl ManifestState {
    /// From the text of `appmanifest_<id>.acf`. Steam writes the manifest when an
    /// install begins, with `StateFlags` saying how far it is: 4 is "fully installed"
    /// (with 2, an update waiting, still installed); 1026 is an install begun and
    /// nothing of it there yet. A manifest without the flags is taken as installed,
    /// as before it was read.
    /// [Read from manifests Steam wrote on a Debian VM (1026 mid-download, 4 done);
    /// the other flags are not relied on.]
    pub fn read(text: &str) -> ManifestState {
        let number = |key| manifest_value(text, key).and_then(|v| v.trim().parse::<u64>().ok());
        let installed = number("StateFlags").is_none_or(|flags| flags & 4 != 0);
        ManifestState {
            installed,
            downloaded: number("BytesDownloaded").unwrap_or(0),
            to_download: number("BytesToDownload").unwrap_or(0),
        }
    }

    /// How far its download has come, in thousandths, where Steam is fetching it.
    pub fn progress(&self) -> Option<u64> {
        (!self.installed && self.to_download > 0)
            .then(|| (self.downloaded.min(self.to_download) * 1000) / self.to_download)
    }
}

/// What Steam's manifest says of app `id`, in the first library that has one.
pub fn manifest_state(libraries: &[PathBuf], id: &str) -> Option<ManifestState> {
    if !crate::model::valid_key(SourceKind::Steam, id) {
        return None;
    }
    libraries
        .iter()
        .find_map(|library| std::fs::read_to_string(library.join(format!("appmanifest_{id}.acf"))).ok())
        .map(|text| ManifestState::read(&text))
}

/// Has Steam wholly installed `id`? It writes `appmanifest_<id>.acf` as soon as an
/// install begins: a manifest alone is a game still coming (see `ManifestState`).
pub fn is_installed(libraries: &[PathBuf], id: &str) -> bool {
    manifest_state(libraries, id).is_some_and(|state| state.installed)
}

/// Where Steam has put game `id`, wholly installed, and its name: the folder its manifest
/// names under `common`, beside that manifest. Only a plain name is followed: one that
/// led out of the library would be somebody else's writing.
pub fn installed_folder(libraries: &[PathBuf], id: &str) -> Option<(PathBuf, String)> {
    if !crate::model::valid_key(SourceKind::Steam, id) {
        return None;
    }
    libraries.iter().find_map(|library| {
        let text = std::fs::read_to_string(library.join(format!("appmanifest_{id}.acf"))).ok()?;
        let named = manifest_value(&text, "installdir")?;
        let plain = !matches!(named.as_str(), "" | "." | "..") && !named.contains(['/', '\\', ':']);
        let folder = library.join("common").join(&named);
        (plain && ManifestState::read(&text).installed && folder.is_dir())
            .then(|| (folder, manifest_value(&text, "name").unwrap_or(named)))
    })
}

/// Everything Steam has installed: its number at Steam and its name, read from the
/// files Steam keeps beside its library. Steam's own tools and runtimes are left out.
pub fn installed_games(libraries: &[PathBuf]) -> Vec<(String, String)> {
    let quoted = |text: &str, key: &str| -> Option<String> {
        text.lines().find_map(|line| {
            let mut parts = line.split('"').skip(1).step_by(2);
            (parts.next()? == key).then(|| parts.next().map(str::to_string))?
        })
    };
    let mut games: Vec<(String, String)> = Vec::new();
    for library in libraries {
        let Ok(entries) = std::fs::read_dir(library) else { continue };
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().to_string();
            let Some(id) = file.strip_prefix("appmanifest_").and_then(|rest| rest.strip_suffix(".acf")) else {
                continue;
            };
            if !crate::model::valid_key(SourceKind::Steam, id) || games.iter().any(|(seen, _)| seen == id) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
            // Begun, not yet there: not among what is installed.
            if !ManifestState::read(&text).installed {
                continue;
            }
            let Some(name) = quoted(&text, "name").filter(|n| !n.is_empty()) else { continue };
            let lower = name.to_lowercase();
            // Names of Steam's own tools, not of games.
            let tools = ["steam linux runtime", "proton ", "steamworks common"]; // (not shown)
            if tools.iter().any(|tool| lower.starts_with(tool)) {
                continue;
            }
            games.push((id.to_string(), name));
        }
    }
    games.sort_by_key(|(_, name)| name.to_lowercase());
    games
}

impl Steam {
    pub fn new(http: Arc<dyn Http>, platform: &Platform) -> Steam {
        let libraries = default_libraries(platform.os);
        let mut steam = Steam::with_api(http, STEAM_API, platform, libraries, false);
        // Whether Steam is here is looked up each time it is asked (see
        // `installed_here`): installed while the store is open, it is here at once.
        steam.present = None;
        steam
    }

    /// Is Steam on this device? As given (a test, a made-up device), else as found now.
    fn present(&self) -> bool {
        !self.for_anybody() && self.present.unwrap_or_else(|| installed_here(self.os))
    }

    fn for_anybody(&self) -> bool {
        self.for_anybody.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn with_api(
        http: Arc<dyn Http>,
        api: &str,
        platform: &Platform,
        libraries: Vec<PathBuf>,
        present: bool,
    ) -> Steam {
        let api = api.trim_end_matches('/').to_string();
        // The lookup of descriptors lives on another of Steam's addresses.
        let browse =
            if api == STEAM_API { "https://api.steampowered.com".to_string() } else { format!("{api}/browse") };
        // What players report about Windows games on Linux is kept by ProtonDB.
        let protondb =
            if api == STEAM_API { "https://www.protondb.com/api/v1".to_string() } else { format!("{api}/protondb") };
        // What Valve found when it tested a game on SteamOS is on the store's own address.
        let store =
            if api == STEAM_API { "https://store.steampowered.com".to_string() } else { format!("{api}/store") };
        Steam {
            http,
            api,
            browse,
            protondb,
            store,
            country: "US".to_string(),
            ages_matter: Default::default(),
            for_anybody: Default::default(),
            no_protondb: Default::default(),
            os: platform.os,
            handheld: platform.handheld,
            arch: platform.arch,
            libraries,
            present: Some(present),
        }
    }

    /// Ask for the prices of this country (two letters, as in `CA`); anything that is
    /// not a country code leaves it as it was.
    pub fn in_country(mut self, code: &str) -> Self {
        if let Some(country) = crate::region::country(code) {
            self.country = country;
        }
        self
    }

    /// Share the catalog's word on whether ages matter (see `ages_matter`).
    pub fn rating_for(mut self, ages_matter: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Self {
        self.ages_matter = ages_matter;
        self
    }

    /// Share the catalog's word on whether anybody is answered (see `for_anybody`).
    pub fn answering(mut self, for_anybody: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Self {
        self.for_anybody = for_anybody;
        self
    }

    /// Share the catalog's word on whether ProtonDB is asked (see `no_protondb`).
    pub fn leaving_out_protondb(mut self, no_protondb: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Self {
        self.no_protondb = no_protondb;
        self
    }

    /// What Steam says of each of these apps' age: whether it is for adults only, and
    /// the youngest age its rating in the person's country is for. One request for the
    /// lot; if it fails, nothing is marked, and each is still checked when its page is
    /// opened. [Run against Steam with GB, US, DE, AU and BR on 2026-12-03.]
    fn rated_among(&self, ids: &[u64]) -> std::collections::HashMap<u64, Rated> {
        if ids.is_empty() {
            return Default::default();
        }
        let ages_matter = self.ages_matter.load(std::sync::atomic::Ordering::Relaxed);
        // The country decides whose rating it is (PEGI, ESRB, USK...).
        let country: String = self.country.chars().filter(char::is_ascii_alphabetic).take(2).collect();
        let Some(mut rated) = self.rated_in(ids, &country) else {
            // Steam did not say. Where Family mode goes by age, what cannot be
            // vouched for is taken to be for adults, not waved through.
            // Nor where anybody is answered, who may be a child.
            if self.for_anybody() {
                return ids.iter().map(|id| (*id, Rated { adult: true, ..Rated::default() })).collect();
            }
            return match ages_matter {
                true => ids.iter().map(|id| (*id, Rated { age: Some(18), ..Rated::default() })).collect(),
                false => Default::default(),
            };
        };
        // Many games have no rating in many countries; Germany's are required by law,
        // so where ages matter, the ones left over are asked for there. [Checked
        // 2026-12-03: of eight well-known games the US rated four and Germany all.]
        if ages_matter && !country.eq_ignore_ascii_case(FALLBACK_RATINGS) {
            let unrated: Vec<u64> =
                ids.iter().copied().filter(|id| rated.get(id).is_none_or(|r| r.age.is_none())).collect();
            if !unrated.is_empty() {
                match self.rated_in(&unrated, FALLBACK_RATINGS) {
                    Some(elsewhere) => {
                        for (id, there) in elsewhere {
                            rated.entry(id).or_default().age = there.age;
                        }
                    }
                    // No answer there either: not vouched for, as above.
                    None => {
                        for id in unrated {
                            rated.entry(id).or_default().age = Some(18);
                        }
                    }
                }
            }
        }
        rated
    }

    /// The same, as one country rates them. `None` where Steam gave no answer.
    fn rated_in(&self, ids: &[u64], country: &str) -> Option<std::collections::HashMap<u64, Rated>> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Items {
            #[serde(deserialize_with = "super::each")]
            store_items: Vec<Item>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Item {
            appid: u64,
            /// What it is, as a number (see [`beside`]).
            #[serde(rename = "type")]
            kind: Option<serde_json::Value>,
            name: String,
            release: Out,
            related_items: Related,
            content_descriptorids: Vec<u32>,
            game_rating: Option<GameRating>,
            assets: Option<Assets>,
            categories: Categories,
            platforms: On,
            basic_info: BasicInfo,
            reviews: Reviews,
            is_free: bool,
            best_purchase_option: Option<Purchase>,
        }
        // (Its prices come as strings of cents.)
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Purchase {
            formatted_final_price: Option<String>,
            formatted_original_price: Option<String>,
            discount_pct: Option<u8>,
            final_price_in_cents: Option<String>,
            original_price_in_cents: Option<String>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct BasicInfo {
            short_description: String,
            developers: Vec<Named>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Named {
            name: String,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Reviews {
            summary_filtered: ReviewSummary,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct ReviewSummary {
            review_count: u32,
            percent_positive: u32,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Categories {
            controller_categoryids: Vec<u32>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct On {
            steam_deck_compat_category: u8,
            windows: bool,
            mac: bool,
            steamos_linux: bool,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Out {
            steam_release_date: Option<serde_json::Value>,
            is_coming_soon: Option<serde_json::Value>,
            /// How exactly it says when: `date_full` is a day, the rest a month, a
            /// quarter, a year or nothing.
            coming_soon_display: Option<serde_json::Value>,
        }
        /// The game an add-on or a soundtrack is sold beside. [Seen on 2026-12-29 for
        /// Cyberpunk 2077's three add-ons, which all say 1091500.]
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Related {
            parent_appid: Option<serde_json::Value>,
        }
        // (Each field on its own: one odd value must not lose the rating beside it.)
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct GameRating {
            rating: Option<serde_json::Value>,
            agency: Option<serde_json::Value>,
            required_age: Option<serde_json::Value>,
        }
        #[derive(Deserialize)]
        struct Answer {
            response: Items,
        }
        let wanted: Vec<String> = ids.iter().map(|id| format!("{{\"appid\":{id}}}")).collect();
        // (In the person's language: the one-line description is shown on tiles.)
        let language = *LANGUAGE.read().unwrap();
        let input = format!(
            "{{\"ids\":[{}],\"context\":{{\"language\":\"{language}\",\"country_code\":\"{}\"}},\"data_request\":{{\"include_basic_info\":true,\"include_ratings\":true,\"include_assets\":true,\"include_platforms\":true,\"include_reviews\":true,\"include_release\":true,\"include_all_purchase_options\":true}}}}",
            wanted.join(","),
            country.to_ascii_uppercase()
        );
        let url = format!("{}/IStoreBrowseService/GetItems/v1?input_json={}", self.browse, url_encode(&input));
        let text = self.http.get(&url).ok()?;
        let answer = serde_json::from_str::<Answer>(&text).ok()?;
        let number = |value: &Option<serde_json::Value>| value.as_ref().and_then(serde_json::Value::as_u64);
        Some(
            answer
                .response
                .store_items
                .into_iter()
                .map(|item| {
                    let rating = item.game_rating.unwrap_or_default();
                    let agency = number(&rating.agency).unwrap_or(0) as u32;
                    let rated = rating
                        .rating
                        .as_ref()
                        .and_then(serde_json::Value::as_str)
                        .and_then(|said| crate::parental::age_of_rating(agency, said));
                    let required = number(&rating.required_age).filter(|age| *age > 0).map(|age| age.min(18) as u8);
                    let art = item.assets.as_ref().and_then(Assets::art);
                    let controls = controls_from(
                        &item.categories.controller_categoryids,
                        item.platforms.steam_deck_compat_category,
                    );
                    let said = &item.reviews.summary_filtered;
                    let bought = item.best_purchase_option.unwrap_or_default();
                    let cents = |text: &Option<String>| text.as_deref().and_then(|t| t.parse::<u64>().ok());
                    let price = match (item.is_free, bought.formatted_final_price.clone()) {
                        (true, _) => Some("Free".to_string()), // (not shown)
                        (false, Some(price)) if !price.is_empty() => Some(price),
                        _ => None,
                    };
                    let discount = match (cents(&bought.original_price_in_cents), cents(&bought.final_price_in_cents)) {
                        (Some(usual), Some(now)) => Discount::between(
                            usual,
                            now,
                            bought.discount_pct.unwrap_or(0),
                            bought.formatted_original_price.clone().unwrap_or_default(),
                        ),
                        _ => None,
                    };
                    let to_come =
                        item.release.is_coming_soon.as_ref().and_then(serde_json::Value::as_bool).unwrap_or(false);
                    let to_the_day = item.release.coming_soon_display.as_ref().and_then(serde_json::Value::as_str)
                        == Some("date_full"); // (not shown)
                    let released = item
                        .release
                        .steam_release_date
                        .as_ref()
                        .and_then(serde_json::Value::as_i64)
                        .filter(|at| *at > 0 && (!to_come || to_the_day))
                        .map(crate::model::date_from_unix);
                    (
                        item.appid,
                        Rated {
                            name: super::flathub::strip_html(&item.name).trim().to_string(),
                            released,
                            to_come,
                            parent: number(&item.related_items.parent_appid).filter(|game| *game != item.appid),
                            platforms: Platforms {
                                windows: item.platforms.windows,
                                mac: item.platforms.mac,
                                linux: item.platforms.steamos_linux,
                            },
                            beside: number(&item.kind).and_then(beside),
                            adult: adult_only(&item.content_descriptorids),
                            age: rated.max(required),
                            art,
                            controls,
                            summary: in_a_line(&item.basic_info.short_description),
                            author: item
                                .basic_info
                                .developers
                                .first()
                                .map(|d| super::flathub::strip_html(&d.name))
                                .unwrap_or_default(),
                            price,
                            discount,
                            rating: (said.review_count > 0).then(|| Rating {
                                stars: 5.0 * said.percent_positive.min(100) as f32 / 100.0,
                                count: said.review_count,
                                spread: [0; 5],
                            }),
                        },
                    )
                })
                .collect(),
        )
    }

    /// Mark what another store has as Steam rates it: each with its number at Steam, if it
    /// has one. One request for the lot.
    pub(super) fn rate(&self, apps: &mut [(AppSummary, String)]) {
        let ids: Vec<u64> = apps.iter().filter_map(|(_, number)| number.parse().ok()).collect();
        let rated = self.rated_among(&ids);
        for (app, number) in apps {
            if let Some(rated) = number.parse().ok().and_then(|id: u64| rated.get(&id)) {
                (app.adult, app.min_age) = (rated.adult, rated.age);
            }
        }
    }

    /// Mark an app as Steam rates it, where it does.
    fn mark_rated(app: &mut AppSummary, id: u64, rated: &std::collections::HashMap<u64, Rated>) {
        if let Some(rated) = rated.get(&id) {
            app.beside = rated.beside;
            app.released.clone_from(&rated.released);
            app.to_come = rated.to_come;
            app.adult = rated.adult;
            app.min_age = rated.age;
            // How it is played, so that a tile in a list says what its page will.
            app.controls.gamepad |= rated.controls.gamepad;
            app.controls.partly |= rated.controls.partly && !app.controls.gamepad;
            // And what a list leaves out (Steam's new releases carry only a name and
            // a price): what it is, who made it, what players think of it.
            if app.summary.is_empty() {
                app.summary.clone_from(&rated.summary);
            }
            if app.author.is_empty() {
                app.author.clone_from(&rated.author);
            }
            if app.rating.is_none() {
                app.rating.clone_from(&rated.rating);
            }
            // What it costs, where the list did not say (Steam's top sellers page
            // carries no price we read).
            if app.price.is_none() {
                app.price.clone_from(&rated.price);
                if app.discount.is_none() {
                    app.discount.clone_from(&rated.discount);
                }
            }
        }
    }

    /// An entry as the answer about many at once has it. `None` where that says too
    /// little of it to be listed.
    fn listed(&self, id: u64, rated: &std::collections::HashMap<u64, Rated>) -> Option<AppSummary> {
        let said = rated.get(&id).filter(|said| !said.name.is_empty())?;
        let mut app = AppSummary::new(AppId::new(SourceKind::Steam, id.to_string()), said.name.clone());
        app.homepage = format!("https://store.steampowered.com/app/{id}");
        app.categories = vec!["games"];
        Self::mark_rated(&mut app, id, rated);
        app.icon_url = art_or(rated, id, None);
        app.through_proton = self.runs_here(&said.platforms) == Some(false);
        Some(app)
    }

    /// An add-on as its own page has it.
    fn add_on_by_itself(&self, id: u64, rated: &std::collections::HashMap<u64, Rated>) -> Option<AppSummary> {
        let d = self.details(&id.to_string()).ok()?;
        let mut app = AppSummary::new(AppId::new(SourceKind::Steam, d.steam_appid.to_string()), d.name);
        app.summary = in_a_line(d.short_description.as_deref().unwrap_or(""));
        app.price = price_text(d.price_overview.as_ref(), d.is_free);
        app.discount = discount_of(d.price_overview.as_ref());
        app.icon_url = own_picture(d.header_image);
        app.homepage = format!("https://store.steampowered.com/app/{}", d.steam_appid);
        app.categories = vec!["games"];
        app.beside = beside_named(&d.kind);
        app.adult = adult_only(&d.content_descriptors.ids);
        if let Some(out) = &d.release_date {
            // (In words of the person's language: a day only where it can be read.)
            app.released = Some(day_of(&out.date)).filter(|day| !day.is_empty());
            app.to_come = out.coming_soon;
        }
        if let Some(rated) = rated.get(&id) {
            app.adult |= rated.adult;
            app.min_age = rated.age;
        }
        Some(app)
    }

    /// Say of each add-on and soundtrack among a search's hits which game it is for,
    /// and have that game among them, just before the first of its own: "blood and
    /// wine" finds The Witcher 3's soundtrack and not The Witcher 3. One request more,
    /// and only where a game is missing.
    fn with_their_games(
        &self,
        apps: Vec<AppSummary>,
        rated: &std::collections::HashMap<u64, Rated>,
    ) -> Vec<AppSummary> {
        let game_of = |app: &AppSummary| -> Option<u64> {
            let added = matches!(app.beside, Some(Beside::AddOn | Beside::Soundtrack));
            rated.get(&app.id.key.parse::<u64>().ok()?)?.parent.filter(|_| added)
        };
        let found = |id: u64| apps.iter().find(|app| app.id.key == id.to_string());
        let mut missing: Vec<u64> = Vec::new();
        for game in apps.iter().filter_map(game_of) {
            if found(game).is_none() && !missing.contains(&game) {
                missing.push(game);
            }
        }
        let asked = self.rated_among(&missing);
        // (Not one that this system has no version of, as with any other hit.)
        let mut games: Vec<AppSummary> = missing
            .iter()
            .filter(|id| asked.get(id).is_some_and(|said| self.runs_here(&said.platforms).is_some()))
            .filter_map(|id| Some(self.mark_installed(self.listed(*id, &asked)?)))
            .collect();
        let names: std::collections::HashMap<String, String> =
            apps.iter().chain(&games).map(|app| (app.id.key.clone(), app.name.clone())).collect();
        let mut all = Vec::with_capacity(apps.len() + games.len());
        for mut app in apps.iter().cloned() {
            if let Some(game) = game_of(&app).map(|game| game.to_string()) {
                if let Some(at) = games.iter().position(|one| one.id.key == game) {
                    all.push(games.remove(at));
                }
                app.adds_to = names
                    .get(&game)
                    .map(|name| AddsTo { id: AppId::new(SourceKind::Steam, game.clone()), name: name.clone() });
            }
            all.push(app);
        }
        all
    }

    fn details(&self, key: &str) -> Result<Details> {
        if !crate::model::valid_key(SourceKind::Steam, key) {
            return Err(Error::NotFound(format!("\"{key}\" is not a Steam app number")));
        }
        // (Let go of before the request: a change of language would wait for all of it.)
        let language = *LANGUAGE.read().unwrap();
        self.details_in(key, language)
    }

    /// The same in one language, by Steam's name for it.
    fn details_in(&self, key: &str, language: &str) -> Result<Details> {
        let text = self.http.get(&format!("{}/appdetails?appids={key}&l={language}&cc={}", self.api, self.country))?;
        let mut answer: std::collections::HashMap<String, Envelope> = serde_json::from_str(&text)?;
        answer
            .remove(key)
            .filter(|envelope| envelope.success)
            .and_then(|envelope| envelope.data)
            .ok_or_else(|| Error::NotFound(format!("Steam has nothing under number {key}.")))
    }

    /// How well a Windows game runs on Linux through Proton, as players report it at
    /// ProtonDB (`GET /reports/summaries/<id>.json`: a tier, and how many reports it
    /// rests on). One sentence for the page, or nothing when ProtonDB has too little
    /// to say or cannot be reached: the page then says only that Proton is used.
    /// ProtonDB does not document this for others; it is read loosely and never needed.
    fn on_linux(&self, id: u64) -> Option<[String; 2]> {
        #[derive(serde::Deserialize)]
        struct Reports {
            #[serde(default)]
            tier: String,
            #[serde(default)]
            total: u64,
        }
        if self.no_protondb.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        let text = self.http.get(&format!("{}/reports/summaries/{id}.json", self.protondb)).ok()?;
        let reports: Reports = serde_json::from_str(&text).ok()?;
        let verdict = match reports.tier.as_str() {
            "native" | "platinum" => PROTON[0],
            "gold" => PROTON[1],
            "silver" => PROTON[2],
            "bronze" => PROTON[3],
            "borked" => PROTON[4],
            _ => return None,
        };
        (reports.total >= 5).then(|| [verdict.to_string(), format!("{}{REPORTED}", reports.total)])
    }

    /// What Valve found when it tested the game: on SteamOS, its own Linux (that it
    /// works, that its anti-cheat refuses Linux, or that it does not work), and on the
    /// Steam Deck. Valve's word comes before players' (`advice::runs_line`): it is a
    /// test, made by those who make Proton. Nothing when Valve has not tested it or
    /// cannot be reached.
    /// (`GET /saleaction/ajaxgetdeckappcompatibilityreport`: undocumented, the address
    /// Steam's own store page and other launchers read; read loosely and never needed.)
    fn by_valve(&self, id: u64) -> Option<Tested> {
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct Answer {
            results: Report,
        }
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct Report {
            resolved_category: u8,
            steamos_resolved_category: u8,
            steamos_resolved_items: Vec<Item>,
        }
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct Item {
            loc_token: String,
        }
        let address = format!("{}/saleaction/ajaxgetdeckappcompatibilityreport?nAppID={id}&l=english", self.store);
        let answer: Answer = serde_json::from_str(&self.http.get(&address).ok()?).ok()?;
        let report = answer.results;
        let anticheat = report.steamos_resolved_items.iter().any(|item| item.loc_token.contains("AntiCheat")); // (not shown)
        let on_linux = match (report.steamos_resolved_category, anticheat) {
            (2, _) => Some(VALVE[0]),
            (1, true) => Some(VALVE[1]),
            (1, false) => Some(VALVE[2]),
            _ => None,
        };
        // The Deck is a gamepad: a game Valve verified on it plays with a controller,
        // whatever its own page says (see [`controls_from`]).
        let deck = controls_from(&[], report.resolved_category);
        Some(Tested { on_linux, deck })
    }

    /// Does Steam run it on this system? Windows games run on Linux through Proton.
    fn runs_here(&self, on: &Platforms) -> Option<bool> {
        match self.os {
            Os::Windows => on.windows.then_some(true),
            Os::MacOs => on.mac.then_some(true),
            // Steam's games for Linux and for Windows alike are built for x86 processors.
            // On another (arm64), only a Steam that is installed there can run them, by
            // translating them as it goes, so none is offered without one.
            Os::Linux if self.arch != crate::platform::Arch::X86_64 && !self.present() => None,
            // `true` is native; `false` is "through Proton".
            Os::Linux => (on.linux || on.windows).then_some(on.linux),
            _ => None,
        }
    }

    /// An app's summary from the details Steam gave for it.
    /// (`players`: with what players report on ProtonDB, which is another's site.)
    fn summary_from(&self, key: &str, d: Details, players: bool) -> Result<AppSummary> {
        let mut app = AppSummary::new(AppId::new(SourceKind::Steam, d.steam_appid.to_string()), d.name.clone());
        app.author = d.developers.first().map(|name| super::flathub::strip_html(name)).unwrap_or_default();
        app.summary = in_a_line(d.short_description.as_deref().unwrap_or(""));
        app.homepage = format!("https://store.steampowered.com/app/{}", d.steam_appid);
        app.popularity = d.recommendations.as_ref().map(|r| r.total).filter(|n| *n > 0);
        app.price = price_text(d.price_overview.as_ref(), d.is_free);
        app.discount = discount_of(d.price_overview.as_ref());
        app.controls = controls_of(d.controller_support.as_deref());
        app.space = space_asked(&d);
        app.icon_url = own_picture(d.header_image.clone());
        app.adult = adult_only(&d.content_descriptors.ids);
        app.beside = beside_named(&d.kind);
        // Its age in the person's country (the page's own details give every country's).
        // And what players make of it, as a search's tile says it: the page said
        // 87% of 1.0M (every review, in every language, bought anywhere) where the
        // tile said 89% of 409k (the search page's, in English). Steam's own count
        // where it has one, asked for by itself only where not.
        let rated = self.rated_among(&[d.steam_appid]);
        if let Some(rated) = rated.get(&d.steam_appid) {
            app.adult |= rated.adult;
            app.beside = app.beside.or(rated.beside);
            app.min_age = rated.age;
            app.rating.clone_from(&rated.rating);
        }
        if app.rating.is_none() {
            app.rating = self.verdict(key);
        }
        // A game's kind, or what kind of software it is, from its genres.
        crate::categories::map::file(
            &mut app,
            d.genres.iter().map(|genre| crate::categories::map::steam(genre.in_english())),
        );
        // What the person should know before pressing the button, most important first.
        let mut notices: Vec<String> = Vec::new();
        if d.release_date.as_ref().is_some_and(|r| r.coming_soon) {
            notices.push("Not released yet.".to_string());
        }
        if !self.present() && !self.for_anybody() {
            notices.push("Steam is not installed on this device.".to_string());
        }
        // Asked once, where it says something the page has not: how it runs through
        // Proton, or how it plays where its makers did not say.
        let through_proton = self.runs_here(&d.platforms) == Some(false);
        let tested = (through_proton || self.handheld || app.controls == Controls::default())
            .then(|| self.by_valve(d.steam_appid))
            .flatten();
        if let Some(tested) = &tested {
            app.controls.gamepad |= tested.deck.gamepad;
            app.controls.partly |= tested.deck.partly && !app.controls.gamepad;
            app.controls.deck_playable |= tested.deck.deck_playable;
            app.controls.deck_unsupported |= tested.deck.deck_unsupported;
        }
        app.through_proton = through_proton;
        if through_proton {
            notices.extend(tested.as_ref().and_then(|t| t.on_linux).map(str::to_string));
            match players.then(|| self.on_linux(d.steam_appid)).flatten() {
                Some(reported) => notices.extend(reported),
                None => notices.push(PROTON[5].to_string()),
            }
        }
        // An account at another company, and the launcher it plays through, that the
        // game needs as well as Steam, as Steam says it.
        app.also_needs = also_needs(d.ext_user_account_notice.as_deref(), d.drm_notice.as_deref());
        // Its saves follow the person from one computer to the next: Steam Cloud.
        // [Read from store.steampowered.com's appdetails for Hades, 2026-12-14.]
        app.cloud_saves = cloud_saved(&d);
        if !notices.is_empty() {
            app.warning = Some(notices.join(" "));
        }
        Ok(self.mark_installed(app))
    }

    /// The day a game came out. Its record has it in words of the person's language,
    /// read only in English: else Steam's other answer has it as a number (the very one
    /// the page asks for what `standing` says, so it is one request for both).
    fn came_out(&self, d: &Details, language: &str) -> String {
        let Some(said) = d.release_date.as_ref() else { return String::new() };
        let day = day_of(&said.date);
        if !day.is_empty() || said.coming_soon || language == "english" {
            return day;
        }
        let answer = self.http.get(&self.standing_address(&d.steam_appid.to_string())).ok();
        let answer = answer.and_then(|text| serde_json::from_str::<Value>(&text).ok());
        answer
            .and_then(|answer| answer.pointer("/response/store_items/0/release/steam_release_date")?.as_i64()) // (not shown)
            .filter(|day| *day > 0)
            .map(crate::model::date_from_unix)
            .unwrap_or_default()
    }

    /// Where Steam says when a game came out, how long its price lasts and which
    /// languages it speaks.
    fn standing_address(&self, key: &str) -> String {
        let input = format!(
            "{{\"ids\":[{{\"appid\":{key}}}],\"context\":{{\"language\":\"english\",\"country_code\":\"{}\"}},\"data_request\":{{\"include_basic_info\":true,\"include_release\":true,\"include_supported_languages\":true}}}}",
            self.country.to_ascii_uppercase()
        );
        format!("{}/IStoreBrowseService/GetItems/v1?input_json={}", self.browse, url_encode(&input))
    }

    fn mark_installed(&self, mut app: AppSummary) -> AppSummary {
        if is_installed(&self.libraries, &app.id.key) {
            app.installed_version = Some("installed".to_string());
        }
        app
    }
}

/// What Steam's search page says players think of each game on it: by the game's
/// number, how many in a hundred liked it and how many reviewed it. The page is made
/// for people, so this reads only the one sentence it needs ("89% of the 405,495
/// user reviews", asked for in English) and gives nothing for a game whose entry
/// does not have it. [Run against store.steampowered.com on 2026-11-29.]
fn reviewed(html: &str) -> std::collections::HashMap<u64, (u32, u32)> {
    const SENTENCE: &str = "% of the "; // (not shown)
    let mut found = std::collections::HashMap::new();
    // Each result begins with its number; what follows, up to the next, is its own.
    for entry in html.split("data-ds-appid=\"").skip(1) {
        let Some(id) = entry.split('"').next().and_then(|id| id.parse::<u64>().ok()) else { continue };
        let Some(at) = entry.find(SENTENCE) else { continue };
        let liked: String =
            entry[..at].chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
        let count: String = entry[at + SENTENCE.len()..]
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == ',')
            .filter(char::is_ascii_digit)
            .collect();
        if let (Ok(liked), Ok(count)) = (liked.parse::<u32>(), count.parse::<u32>()) {
            found.insert(id, (liked, count));
        }
    }
    found
}

/// Steam's tag for a kind of game (its numbers, from `tagdata/populartags`; Steam
/// filters on one tag at a time here, so each kind is its plainest tag).
fn tag_of_kind(kind: &str) -> Option<u32> {
    Some(match kind {
        "action" => 19,
        "adventure" => 21,
        "arcade" => 1773,
        "puzzle" => 1664,
        "board" => 1770,
        "rpg" => 122,
        "shooter" => 1774,
        "strategy" => 9,
        "simulation" => 599,
        "racing" => 699,
        "sports" => 701,
        "fighting" => 1743,
        "horror" => 1667,
        "survival" => 1662,
        "novel" => 3799,
        "casual" => 597,
        "kids" => 5350,
        _ => return None,
    })
}

/// A game on a page of Steam's search: number, name, the systems it is made for, its
/// wide picture, and its tags, the weightiest first.
type ListedGame = (u64, String, Platforms, Option<String>, Vec<u32>);

/// The games on a page of Steam's search, in its order. A bundle (several numbers)
/// is left out.
fn listed_in(html: &str) -> Vec<ListedGame> {
    let mut found: Vec<ListedGame> = Vec::new();
    for entry in html.split("data-ds-appid=\"").skip(1) {
        let Some(id) = entry.split('"').next().and_then(|id| id.parse::<u64>().ok()) else { continue };
        let entry = entry.split("</a>").next().unwrap_or(entry);
        let Some(name) = entry
            .split("<span class=\"title\">")
            .nth(1)
            .and_then(|rest| rest.split('<').next())
            .map(|name| super::flathub::strip_html(name).trim().to_string())
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        let on = Platforms {
            windows: entry.contains("platform_img win"), // (not shown)
            mac: entry.contains("platform_img mac"),     // (not shown)
            linux: entry.contains("platform_img linux"), // (not shown)
        };
        // The page names one of Steam's picture hosts, as it pleases; the same picture
        // is on the one Crumpet Market takes most of Steam's pictures from (tried on
        // 2026-12-02). Any other of its own hosts is taken as it is (see
        // `own_picture`): on 2026-12-07 a list came back with a picture Crumpet Market passed
        // over.
        let picture = entry.split("<img src=\"").nth(1).and_then(|rest| rest.split('"').next()).map(|url| {
            match url.strip_prefix("https://shared.fastly.steamstatic.com/") {
                Some(path) => format!("https://shared.akamai.steamstatic.com/{path}"),
                None => url.to_string(),
            }
        });
        let tags: Vec<u32> = entry
            .split("data-ds-tagids=\"[")
            .nth(1)
            .and_then(|rest| rest.split(']').next())
            .map(|list| list.split(',').filter_map(|tag| tag.trim().parse().ok()).collect())
            .unwrap_or_default();
        if !found.iter().any(|(seen, ..)| *seen == id) {
            found.push((id, name, on, picture, tags));
        }
    }
    found
}

/// The same page inside the Steam app, for a link to one player's review of a game
/// as this store builds it (`https://steamcommunity.com/profiles/<number>/recommended/<number>/`),
/// or to one of a game's announcements:
/// someone with Steam installed is signed in there, and can answer or rate the
/// review. `None` for any other address, which is opened as it is.
pub fn in_steam(url: &str) -> Option<String> {
    let number = |text: &str| (1..=20).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
    // An announcement of a game's makers, as `news` builds its address.
    if let Some(rest) = url.strip_prefix("https://store.steampowered.com/news/app/") {
        let (game, post) = rest.split_once("/view/")?;
        return (number(game) && number(post)).then(|| format!("steam://openurl/{url}"));
    }
    let rest = url.strip_prefix("https://steamcommunity.com/profiles/")?;
    let (profile, rest) = rest.split_once("/recommended/")?;
    let game = rest.trim_end_matches('/');
    (number(profile) && number(game)).then(|| format!("steam://openurl/{url}"))
}

const WEBSITE: &str = "https://store.steampowered.com/app/"; // (not shown)

/// Put a game's page in Steam (on its website, where there is no Steam here) ahead of "Install with Steam", for a game that costs
/// money and is not known to be the person's. Asked to install a game its account
/// does not own, Steam only answers with an error; its page there is where the
/// game is bought, and says "Play" or "Install" for one that is owned after all.
/// A free game, and one known to be owned, are installed straight away as before.
pub fn lead_with_its_page(details: &mut crate::model::AppDetails, owned: bool) {
    let app = &details.summary;
    let free = app.price.as_deref() == Some("Free");
    if app.id.source != SourceKind::Steam || owned || free || app.installed_version.is_some() {
        return;
    }
    let is_page = |url: &str| url.starts_with("steam://store/") || url.starts_with(WEBSITE); // (not shown)
    let reorder = |release: &mut crate::model::ResolvedRelease| {
        if let Some(at) = release.options.iter().position(|option| is_page(&option.asset.url)) {
            let page = release.options.remove(at);
            release.options.insert(0, page);
        }
    };
    details.release.iter_mut().for_each(reorder);
    details.versions.iter_mut().for_each(reorder);
}

/// What is said of a Windows game on Linux, by how well players say Steam's Proton
/// runs it: perfectly, well, with small problems, badly, not at all; and last,
/// what is said when nobody has reported on it. A page shows these as its answer
/// to "will it run here?" (see `advice::runs_here`).
pub const PROTON: [&str; 6] = [
    "Runs perfectly on Linux, players say. It is made for Windows, and Steam runs it through Proton.",
    "Runs well on Linux, players say. It is made for Windows, and Steam runs it through Proton.",
    "Runs on Linux with small problems, players say. It is made for Windows, and Steam runs it through Proton.",
    "Runs badly on Linux, players say. It is made for Windows, and Steam runs it through Proton.",
    "Does not run on Linux, players say. It is made for Windows, and Steam's Proton does not manage it.",
    "Made for Windows. On Linux, Steam runs it through Proton, which works for most games but not all.",
];

/// What Valve found when it tested a Windows game on SteamOS, its own Linux: it works;
/// its anti-cheat is not supported; it does not work. Valve's word leads the answer to
/// "will it run here?" (see `advice::runs_line`).
pub const VALVE: [&str; 3] = [
    "Valve tested it on SteamOS, its own Linux, and found that it works.",
    "Valve reports that it does not work on SteamOS or Linux because its anti-cheat is not supported.",
    "Valve tested it on SteamOS, its own Linux, and found that it does not work.",
];

/// How the count of reports those rest on is worded, after the number.
pub const REPORTED: &str = " players reported on it at ProtonDB."; // (not shown)

#[derive(Deserialize)]
struct Found {
    #[serde(default, deserialize_with = "super::each")]
    items: Vec<Hit>,
}

#[derive(Deserialize)]
struct Hit {
    #[serde(rename = "type", default)]
    kind: String,
    name: String,
    id: u64,
    price: Option<Price>,
    #[serde(default)]
    platforms: Platforms,
    tiny_image: Option<String>,
    /// A critics' score out of 100, as text; empty when there is none. (Steam also
    /// writes it as a bare number for some entries, and one entry must not cost the
    /// whole search.)
    #[serde(default, deserialize_with = "text_or_number")]
    metascore: Option<String>,
    /// "full" or "partial", when the game says it works with a controller.
    #[serde(default)]
    controller_support: Option<String>,
}

/// A value Steam writes sometimes as text and sometimes as a number, as text.
fn text_or_number<'de, D: serde::Deserializer<'de>>(to: D) -> std::result::Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(to)? {
        Value::String(text) => Some(text),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    })
}

#[derive(Debug, Deserialize, Default, Clone, Copy)]
struct Platforms {
    #[serde(default)]
    windows: bool,
    #[serde(default)]
    mac: bool,
    #[serde(default)]
    linux: bool,
}

#[derive(Deserialize)]
struct Price {
    #[serde(default)]
    currency: String,
    #[serde(rename = "final", default)]
    amount: u64,
    final_formatted: Option<String>,
    /// The usual price, where this one is a sale's.
    #[serde(default)]
    initial: u64,
    #[serde(default)]
    discount_percent: u8,
    initial_formatted: Option<String>,
}

#[derive(Deserialize)]
struct Envelope {
    #[serde(default)]
    success: bool,
    data: Option<Details>,
}

#[derive(Deserialize)]
struct Details {
    /// "game", "dlc", "music" (see [`beside_named`]).
    #[serde(rename = "type", default)]
    kind: String,
    name: String,
    steam_appid: u64,
    #[serde(default)]
    is_free: bool,
    short_description: Option<String>,
    /// What the game is, at length, as its page on Steam says it (HTML).
    #[serde(default)]
    about_the_game: Option<String>,
    #[serde(default)]
    developers: Vec<String>,
    #[serde(default)]
    platforms: Platforms,
    price_overview: Option<Price>,
    release_date: Option<ReleaseDate>,
    header_image: Option<String>,
    /// "full" or "partial", when the game says it works with a controller.
    #[serde(default)]
    controller_support: Option<String>,
    #[serde(default)]
    movies: Vec<Movie>,
    recommendations: Option<Recommendations>,
    /// Steam's own notes on what is in it; see [`adult_only`].
    #[serde(default)]
    content_descriptors: Descriptors,
    #[serde(default)]
    screenshots: Vec<Screenshot>,
    /// What kind of game it is, in Steam's words: "RPG", "Simulation".
    #[serde(default)]
    genres: Vec<Genre>,
    /// What Steam files it under besides: 23 is "Steam Cloud".
    #[serde(default)]
    categories: Vec<Category>,
    /// The numbers of what is sold to add to it.
    #[serde(default)]
    dlc: Vec<u64>,
    /// The game this is an add-on to, when it is one.
    #[serde(default)]
    fullgame: Option<FullGame>,
    /// Another account or launcher the game needs: "EA Account (Supports Linking to
    /// Steam Account)".
    #[serde(default)]
    ext_user_account_notice: Option<String>,
    /// What else watches over it: "EA online activation and EA app software
    /// installation and background use required. Denuvo Anti-tamper".
    #[serde(default)]
    drm_notice: Option<String>,
    /// What it needs to run, on Windows and on Linux, as HTML; Steam writes `[]`
    /// for a system it says nothing of, hence read loosely.
    #[serde(default)]
    pc_requirements: serde_json::Value,
    #[serde(default)]
    mac_requirements: serde_json::Value,
    #[serde(default)]
    linux_requirements: serde_json::Value,
}

/// What a game asks of a computer with this system. On Linux what its Linux version asks
/// for, and where it has none (or says nothing of it) what Windows' does, which is what
/// Proton runs. On a Mac only what its Mac version asks for. A phone runs neither, and is
/// told what the game asks of a computer.
fn needs_of(d: &Details, os: Os) -> Option<crate::needs::Needs> {
    let read = |of: &serde_json::Value, for_os: Os| {
        let part = |which: &str| of.get(which).and_then(|html| html.as_str()).unwrap_or("");
        crate::needs::read(for_os, part("minimum"), part("recommended")) // (not shown)
    };
    match os {
        Os::MacOs => d.platforms.mac.then(|| read(&d.mac_requirements, os)).flatten(),
        Os::Linux if d.platforms.linux => {
            read(&d.linux_requirements, os).or_else(|| read(&d.pc_requirements, Os::Windows))
        }
        _ => read(&d.pc_requirements, Os::Windows),
    }
}

/// The disk space a game's requirements ask for, in bytes: their "Storage:" (or,
/// on older pages, "Hard Drive:") line, the minimum's first. The Linux version's
/// where the page has one, else Windows', which is what Proton runs.
/// [Run against store.steampowered.com for Portal 2: "8 GB available space".]
fn space_asked(d: &Details) -> Option<u64> {
    let said = |of: &serde_json::Value| -> Option<u64> {
        let html = of.get("minimum").or_else(|| of.get("recommended"))?.as_str()?;
        let rest = ["Storage:", "Hard Drive:", "Hard Disk Space:"] // (not shown)
            .iter()
            .find_map(|label| html.split_once(label).map(|(_, rest)| rest))?;
        // What follows the label, its tags left out: "8 GB available space".
        let text: String =
            rest.split("<br").next()?.split('>').map(|part| part.split('<').next().unwrap_or("")).collect();
        let mut words = text.split_whitespace();
        let number: f64 = words.next()?.replace(',', ".").parse().ok()?;
        let unit = match words.next()?.to_ascii_uppercase().as_str() {
            "MB" => 1e6,
            "GB" => 1e9,
            "TB" => 1e12,
            _ => return None,
        };
        Some((number * unit) as u64).filter(|bytes| *bytes > 0)
    };
    said(&d.linux_requirements).or_else(|| said(&d.pc_requirements))
}

/// The account a notice names, without Steam's remarks in brackets, on one short line.
/// What Steam's notice of another account says the game needs: whose account, and
/// for the companies whose launcher is known, that launcher and its page. ("Ubisoft
/// Connect account (Supports Linking to Steam Account)" is Ubisoft's account and
/// Ubisoft Connect; "EA Account", with "EA app software installation … required" in
/// the DRM notice, EA's and the EA app.) [Notices read from Steam on 2026-12-13 for
/// Assassin's Creed Valhalla, EA SPORTS FC 25, GTA V and Red Dead Redemption 2.]
fn also_needs(account: Option<&str>, drm: Option<&str>) -> Option<crate::model::AlsoNeeds> {
    let said = account.map(account_named).unwrap_or_default();
    let drm = drm.unwrap_or_default().to_lowercase();
    let lower = said.to_lowercase();
    // (whose, launcher, its page), by what the notice names. [Pages as of 2026-12-13.]
    const KNOWN: [(&str, &str, &str, &str); 4] = [
        ("ubisoft", "Ubisoft", "Ubisoft Connect", "https://www.ubisoft.com/en-us/ubisoft-connect"), // (not shown)
        ("ea ", "EA", "EA app", "https://www.ea.com/ea-app"),                                       // (not shown)
        ("rockstar", "Rockstar Games", "Rockstar Games Launcher", "https://www.rockstargames.com/downloads"), // (not shown)
        ("battle.net", "Battle.net", "Battle.net", "https://download.battle.net/"), // (not shown)
    ];
    let named = |key: &str| format!("{lower} ").contains(key) || (key == "ea " && drm.contains("ea app")); // (not shown)
    if let Some((_, whose, launcher, page)) = KNOWN.iter().find(|(key, ..)| named(key)) {
        return Some(crate::model::AlsoNeeds {
            account: whose.to_string(),
            launcher: Some(launcher.to_string()),
            page: Some(page.to_string()),
        });
    }
    // Another company's: by the name Steam gives, without "account".
    let whose = said.trim_end_matches(" Account").trim_end_matches(" account").trim().to_string();
    (!whose.is_empty()).then_some(crate::model::AlsoNeeds { account: whose, launcher: None, page: None })
}

fn account_named(notice: &str) -> String {
    let name = notice.split(" (").next().unwrap_or("");
    name.chars().filter(|c| !c.is_control()).take(60).collect::<String>().trim().to_string()
}

#[derive(Deserialize)]
struct FullGame {
    /// Steam writes this number in quotes.
    #[serde(default)]
    appid: Value,
    #[serde(default)]
    name: String,
}

/// How many of a game's add-ons are shown: some games sell hundreds.
const ADD_ONS: usize = 12;

#[derive(Deserialize)]
struct Genre {
    /// Steam's number for it, which is the same in every language.
    #[serde(default)]
    id: Value,
    #[serde(default)]
    description: String,
}

impl Genre {
    /// Its name in English, whatever language Steam answered in: what other stores'
    /// words for a kind are compared with. As Steam wrote it where the number is not
    /// one known here.
    /// [The numbers are those appdetails gives beside its English names.]
    fn in_english(&self) -> &str {
        let id = match &self.id {
            Value::String(id) => id.parse().unwrap_or(0),
            id => id.as_u64().unwrap_or(0),
        };
        match id {
            1 => "Action",
            2 => "Strategy",
            3 => "RPG",
            4 => "Casual",
            9 => "Racing",
            18 => "Sports",
            23 => "Indie",
            25 => "Adventure",
            28 => "Simulation",
            29 => "Massively Multiplayer",
            37 => "Free To Play",
            50 => "Accounting",
            51 => "Animation & Modeling",
            52 => "Audio Production",
            53 => "Design & Illustration",
            54 => "Education",
            55 => "Photo Editing",
            56 => "Software Training",
            57 => "Utilities",
            58 => "Video Production",
            59 => "Web Publishing",
            60 => "Game Development",
            70 => "Early Access",
            _ => &self.description,
        }
    }
}

#[derive(Deserialize, Default)]
struct Category {
    #[serde(default)]
    id: u32,
}

/// Steam files it under "Steam Cloud" (23): its saves follow the person.
fn cloud_saved(d: &Details) -> bool {
    d.categories.iter().any(|category| category.id == 23)
}

#[derive(Deserialize, Default)]
struct Descriptors {
    #[serde(default)]
    ids: Vec<u32>,
}

/// Steam marks what is in a game with numbered descriptors. 3 is "adult only sexual
/// content" and 4 "gratuitous sexual content"; either makes it something for people of
/// 18 or over. The others (nudity, violence, mature themes in general) do not: they
/// cover half the catalog. [The meanings are from the SteamDatabase project's reading
/// of Steam's own definitions, not a page Valve publishes. Checked 2026-11-21 against
/// three games: Portal 2 has none, Cyberpunk 2077 has 1, 2 and 5, and an adult-only
/// title has all five.]
pub fn adult_only(descriptors: &[u32]) -> bool {
    descriptors.iter().any(|id| matches!(id, 3 | 4))
}

#[derive(Deserialize)]
struct ReleaseDate {
    #[serde(default)]
    coming_soon: bool,
    /// In words, as Steam shows it in English: "26 Feb, 2016" or "Feb 26, 2016".
    #[serde(default)]
    date: String,
}

/// The day a game came out, as `YYYY-MM-DD`, from Steam's words for it. Empty for
/// what is not a day ("Q1 2027", "Coming soon", a year alone).
fn day_of(words: &str) -> String {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"]; // (not shown)
    let parts: Vec<String> = words.replace(',', " ").split_whitespace().map(str::to_lowercase).collect();
    let [a, b, year] = parts.as_slice() else { return String::new() };
    let month_of = |word: &str| MONTHS.iter().position(|m| word.len() >= 3 && word.starts_with(m)).map(|at| at + 1);
    let (day, month) = match (a.parse::<u32>(), month_of(b), month_of(a), b.parse::<u32>()) {
        (Ok(day), Some(month), _, _) => (day, month),
        (_, _, Some(month), Ok(day)) => (day, month),
        _ => return String::new(),
    };
    match year.parse::<u32>() {
        Ok(year) if (1980..=2100).contains(&year) && (1..=31).contains(&day) => {
            format!("{year:04}-{month:02}-{day:02}")
        }
        _ => String::new(),
    }
}

#[derive(Deserialize)]
struct Recommendations {
    #[serde(default)]
    total: u64,
}

#[derive(Deserialize)]
struct Screenshot {
    path_full: Option<String>,
}

/// "$9.99", from Steam's own wording where it gives one.
fn price_text(price: Option<&Price>, free: bool) -> Option<String> {
    match price {
        Some(p) if p.amount == 0 => Some("Free".to_string()),
        Some(p) => Some(
            p.final_formatted
                .clone()
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| crate::region::money(p.amount, &p.currency)),
        ),
        None if free => Some("Free".to_string()),
        None => None,
    }
}

/// A trailer. Steam has given these as files, and now gives them as streams.
#[derive(Deserialize)]
struct Movie {
    #[serde(default)]
    name: String,
    thumbnail: Option<String>,
    hls_h264: Option<String>,
    dash_h264: Option<String>,
    mp4: Option<Sizes>,
}

#[derive(Deserialize)]
struct Sizes {
    max: Option<String>,
}

/// Only videos Steam itself serves.
fn own_video(url: Option<String>) -> Option<String> {
    url.map(|u| u.replacen("http://", "https://", 1)).filter(|u| {
        u.strip_prefix("https://")
            .and_then(|rest| rest.split('/').next())
            .is_some_and(|host| host == "video.akamai.steamstatic.com" || host == "cdn.akamai.steamstatic.com")
    })
}

/// What Valve's own tests found (see `SteamSource::by_valve`).
struct Tested {
    on_linux: Option<&'static str>,
    deck: Controls,
}

/// A game Steam says plays fully with a controller is known to work with a gamepad.
fn controls_of(support: Option<&str>) -> Controls {
    Controls { gamepad: support == Some("full"), partly: support == Some("partial"), ..Default::default() }
}

/// What is off the price right now, where Steam says it is on sale.
fn discount_of(price: Option<&Price>) -> Option<Discount> {
    let p = price?;
    let was = p
        .initial_formatted
        .clone()
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| crate::region::money(p.initial, &p.currency));
    Discount::between(p.initial, p.amount, p.discount_percent, was)
}

/// The country whose ratings fill in where the person's own has none.
const FALLBACK_RATINGS: &str = "DE"; // (not shown)

/// Whether a game is for adults only, and the youngest age its rating is for.
#[derive(Debug, Clone, Default)]
struct Rated {
    name: String,
    /// The day it came out, or is to: only where Steam says a day.
    released: Option<String>,
    to_come: bool,
    /// The number of the game it is sold beside.
    parent: Option<u64>,
    platforms: Platforms,
    /// What it is, where it is not a game (see [`beside`]).
    beside: Option<Beside>,
    adult: bool,
    age: Option<u8>,
    /// The game's picture, which the same answer carries (see [`Assets`]).
    art: Option<String>,
    /// How it is played, which the same answer carries too (see [`controls_from`]).
    controls: Controls,
    /// What it is, who made it, and what players think of it, for a list that
    /// carries only names and prices.
    summary: String,
    author: String,
    rating: Option<Rating>,
    price: Option<String>,
    discount: Option<Discount>,
}

/// What an entry is, where Steam says that it is not a game, by the number its answers
/// about many at once give as `type`. A mod (2) and a playtest (12) are played like a
/// game, and a number not known here says nothing.
/// [0 is a game, 4 an add-on and 6 a program in live answers (see `steam_titles`); the
/// others are from a published list of Steam's own names for them (`EStoreAppType`, in
/// the crate steam-enums 0.1.2), and were not seen in an answer. That storesearch calls
/// a soundtrack "app", as it does a game, was: Hades', 2026-12-24.]
fn beside(kind: u64) -> Option<Beside> {
    Some(match kind {
        1 => Beside::Demo,
        3 | 7 | 8 | 9 => Beside::Video,
        4 => Beside::AddOn,
        5 | 10 | 14 => Beside::Other,
        6 | 13 => Beside::Program,
        11 => Beside::Soundtrack,
        _ => return None,
    })
}

/// The same from the word on an entry's own page. [Seen on 2026-12-24: "game", "demo",
/// "dlc", "music" and "mod". A program may say "game" there: Wallpaper Engine does.]
fn beside_named(kind: &str) -> Option<Beside> {
    Some(match kind {
        "demo" => Beside::Demo,
        "dlc" => Beside::AddOn,
        "music" => Beside::Soundtrack,
        "movie" | "video" | "series" | "episode" => Beside::Video, // (not shown)
        "hardware" | "advertising" => Beside::Other,               // (not shown)
        _ => return None,
    })
}

/// How a game is played, from what Steam says of it: the controller support its
/// makers declared (Steam's categories 28, full, and 18, partial) and Valve's test
/// on the Steam Deck, where "verified" means it plays with the Deck's controls as
/// they come. "Playable" is not taken as a word for a controller: Civilization VI
/// and Cities: Skylines are both "playable" on the Deck, with its trackpads
/// standing in for a mouse, and a TV has no trackpad. [Category numbers read off
/// live answers, 2026-12-12: Cyberpunk 2077 and Path of Exile 2 carry 28;
/// Civilization VI carries none.]
fn controls_from(controller_categories: &[u32], deck: u8) -> Controls {
    let full = controller_categories.contains(&28) || deck == 3;
    Controls {
        gamepad: full,
        partly: !full && controller_categories.contains(&18),
        deck_playable: matches!(deck, 2 | 3),
        deck_unsupported: deck == 1,
        ..Default::default()
    }
}

/// Where Steam keeps a game's pictures, as `IStoreBrowseService/GetItems` says with
/// `include_assets`: a pattern for the address, and each picture's file. Newer games
/// keep each file in a folder named after it, so the address cannot be made from the
/// game's number. [As Steam answered on 2026-12-11 for Half-Life (plain names),
/// Cyberpunk 2077, Hades II and Marvel Rivals (folders).]
#[derive(Deserialize, Default)]
#[serde(default)]
pub(crate) struct Assets {
    asset_url_format: String,
    main_capsule: String,
    header: String,
    small_capsule: String,
    library_hero: String,
    library_hero_2x: String,
    library_capsule: String,
    library_capsule_2x: String,
    community_icon: String,
}

impl Assets {
    /// The game's picture, the largest of the wide ones there is: its 616×353
    /// capsule, else its 460×215 header, else the 231×87 strip.
    fn art(&self) -> Option<String> {
        [&self.main_capsule, &self.header, &self.small_capsule]
            .into_iter()
            .find(|file| !file.is_empty())
            .and_then(|file| self.at(file))
    }

    /// The artwork of its page in Steam's own library: the wide picture, at two
    /// sizes, and the tall cover. Each only where Steam names it.
    pub(crate) fn library(&self) -> crate::model::Art {
        crate::model::Art {
            hero: self.at(&self.library_hero),
            hero_large: self.at(&self.library_hero_2x),
            poster: self.at(&self.library_capsule_2x).or_else(|| self.at(&self.library_capsule)),
        }
    }

    /// The small square icon Steam's own library lists it with, named by its checksum.
    pub(crate) fn icon(&self, id: u64) -> Option<String> {
        let sum = &self.community_icon;
        let plain = sum.len() == 40 && sum.bytes().all(|b| b.is_ascii_hexdigit());
        plain.then(|| format!("https://shared.akamai.steamstatic.com/community_assets/images/apps/{id}/{sum}.jpg"))
        // (not shown)
    }

    /// The address of one of its files; `None` where Steam names no such file.
    fn at(&self, file: &str) -> Option<String> {
        // Only letters, digits and the few marks Steam's own names have: nothing
        // that could lead the address anywhere else.
        let plain = |text: &str| {
            !text.contains("..") && text.chars().all(|c| c.is_ascii_alphanumeric() || "/._-?=${}".contains(c))
        };
        if file.is_empty()
            || !plain(&self.asset_url_format)
            || !plain(file)
            || !self.asset_url_format.contains("${FILENAME}")
        {
            return None;
        }
        own_picture(Some(format!("{PICTURES}/{}", self.asset_url_format.replace("${FILENAME}", file))))
    }
}

/// Where Steam serves a game's pictures from.
const PICTURES: &str = "https://shared.akamai.steamstatic.com/store_item_assets"; // (not shown)

/// What a list from Steam shows for a game: the picture Steam named for it when its
/// rating was asked, else the one the list itself came with (smaller).
fn art_or(rated: &std::collections::HashMap<u64, Rated>, id: u64, given: Option<String>) -> Option<String> {
    rated.get(&id).and_then(|rated| rated.art.clone()).or(own_picture(given))
}

/// One of the games Steam has on sale or has just brought out, as its front page lists them.
#[derive(Deserialize)]
struct Special {
    id: u64,
    name: String,
    /// 0 for a game; a bundle or a package of several is another number.
    #[serde(default, rename = "type")]
    kind: u8,
    #[serde(default)]
    discount_percent: u8,
    #[serde(default)]
    original_price: Option<u64>,
    #[serde(default)]
    final_price: u64,
    #[serde(default)]
    currency: String,
    #[serde(default)]
    windows_available: bool,
    #[serde(default)]
    mac_available: bool,
    #[serde(default)]
    linux_available: bool,
    header_image: Option<String>,
}

/// Only pictures Steam itself serves.
/// The opening of a long review: up to 700 letters, ending where a sentence or a
/// paragraph does when one ends in the last part of that, and not mid-word.
fn opening(whole: &str) -> String {
    let cut: String = whole.chars().take(700).collect();
    let mut ends =
        cut.char_indices().filter(|(_, c)| matches!(c, '.' | '!' | '?' | '\n')).map(|(at, c)| at + c.len_utf8());
    let kept = match ends.rfind(|at| *at >= cut.len() / 2) {
        Some(at) => &cut[..at],
        None => cut.rsplit_once(char::is_whitespace).map_or(cut.as_str(), |(before, _)| before),
    };
    format!("{} …", kept.trim_end())
}

fn own_picture(url: Option<String>) -> Option<String> {
    url.filter(|u| {
        let Some(rest) = u.strip_prefix("https://") else { return false };
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        // One of Steam's own picture hosts, named plainly: nothing before an "@" or
        // after a ":" that could make the address lead somewhere else.
        rest.contains('/')
            && host.ends_with(".steamstatic.com")
            && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    })
}

/// What a game is, in one line: some are written in several, with empty ones between
/// (Vampire Survivors'), which pushed the row of a list out of place.
fn in_a_line(text: &str) -> String {
    super::flathub::strip_html(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The number of the tag that goes by this name, or by another word for it.
fn number_of(names: &std::collections::HashMap<u64, String>, tag: &str) -> Option<u64> {
    crate::tagged::words_for(tag)
        .iter()
        .find_map(|word| names.iter().find(|(_, name)| crate::tags::plain(name) == *word).map(|(number, _)| *number))
}

/// The names of Steam's tags by number, for each language asked (see
/// `Steam::tag_names`): asked once while Crumpet Market runs.
static TAG_NAMES: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<String, std::collections::HashMap<u64, String>>>,
> = std::sync::OnceLock::new();

impl Steam {
    /// Steam's tags' names in a language, by number (`IStoreService/GetTagList`).
    /// Empty where Steam did not answer, which is asked again the next time.
    fn tag_names(&self, language: &str) -> std::collections::HashMap<u64, String> {
        #[derive(Deserialize)]
        struct Answer {
            response: List,
        }
        #[derive(Deserialize)]
        struct List {
            #[serde(default)]
            tags: Vec<Named>,
        }
        #[derive(Deserialize)]
        struct Named {
            tagid: u64,
            name: String,
        }
        let all = TAG_NAMES.get_or_init(Default::default);
        if let Some(known) = all.lock().unwrap().get(language) {
            return known.clone();
        }
        let url = format!("{}/IStoreService/GetTagList/v1/?language={language}", self.browse);
        let names: std::collections::HashMap<u64, String> = self
            .http
            .get(&url)
            .ok()
            .and_then(|text| serde_json::from_str::<Answer>(&text).ok())
            .map(|answer| answer.response.tags.into_iter().map(|tag| (tag.tagid, tag.name)).collect())
            .unwrap_or_default();
        if !names.is_empty() {
            all.lock().unwrap().insert(language.to_string(), names.clone());
        }
        names
    }
}

impl Steam {
    /// What players make of a game, all told. Steam asks each only whether they
    /// recommend it, so the share who do is put on the five-star scale every other
    /// store uses (nine in ten is four and a half stars), with how many answered.
    /// Asked only where `rated_among` did not say, and as near to what it says as
    /// Steam lets it be: by those who bought it on Steam (it counts 919k of
    /// Cyberpunk 2077's, where with keys bought elsewhere it was 1.0M).
    /// [Read from the same answer the written reviews come from; seen for one game.]
    fn verdict(&self, key: &str) -> Option<Rating> {
        #[derive(Deserialize)]
        struct Answer {
            query_summary: Summary,
        }
        #[derive(Deserialize)]
        struct Summary {
            #[serde(default)]
            total_positive: u32,
            #[serde(default)]
            total_negative: u32,
        }
        if !crate::model::valid_key(SourceKind::Steam, key) {
            return None;
        }
        let store = self.api.trim_end_matches("/api"); // (not shown)
        let url =
            format!("{store}/ajaxappreviews/{key}?json=1&language=all&num_per_page=0&filter=all&purchase_type=steam");
        let answer: Answer = serde_json::from_str(&self.http.get(&url).ok()?).ok()?;
        let (yes, no) = (answer.query_summary.total_positive, answer.query_summary.total_negative);
        let all = yes.checked_add(no).filter(|all| *all >= 5)?;
        // No spread: "five stars" and "one star" are not what players were asked.
        let _ = no;
        Some(Rating { stars: 5.0 * yes as f32 / all as f32, count: all, spread: [0; 5] })
    }
}

/// Steam's lists for the end of the home page, each with what its search is asked:
/// its top sellers (after the home page's own row of them), those of each kind,
/// what is new and selling, and what is on sale. A kind is one of Steam's tags, by
/// its number.
const SHELVES: [(crate::shelves::Shelf, &str); 19] = {
    use crate::shelves::Shelf;
    const fn tag(key: &'static str, title: &'static str, asked: &'static str) -> (Shelf, &'static str) {
        (Shelf { key, title, per: 50, first: 1 }, asked)
    }
    [
        (Shelf { key: "top", title: "Top sellers on Steam", per: 50, first: 3 }, "filter=topsellers"),
        tag("rpg", "Role-playing games selling well on Steam", "tags=122&filter=topsellers"),
        tag("strategy", "Strategy games selling well on Steam", "tags=9&filter=topsellers"),
        tag("new", "New and trending on Steam", "filter=popularnew"),
        tag("simulation", "Simulation games selling well on Steam", "tags=599&filter=topsellers"),
        tag("action", "Action games selling well on Steam", "tags=19&filter=topsellers"),
        tag("sale", "On sale on Steam", "specials=1"),
        tag("adventure", "Adventure games selling well on Steam", "tags=21&filter=topsellers"),
        tag("racing", "Racing games selling well on Steam", "tags=699&filter=topsellers"),
        tag("puzzle", "Puzzle games selling well on Steam", "tags=1664&filter=topsellers"),
        tag("indie", "Indie games selling well on Steam", "tags=492&filter=topsellers"),
        tag("sports", "Sports games selling well on Steam", "tags=701&filter=topsellers"),
        tag("co-op", "Co-op games selling well on Steam", "tags=1685&filter=topsellers"),
        tag("shooter", "Shooters selling well on Steam", "tags=1774&filter=topsellers"),
        tag("casual", "Casual games selling well on Steam", "tags=597&filter=topsellers"),
        tag("arcade", "Platformers selling well on Steam", "tags=1625&filter=topsellers"),
        tag("survival", "Survival games selling well on Steam", "tags=1662&filter=topsellers"),
        tag("horror", "Horror games selling well on Steam", "tags=1667&filter=topsellers"),
        tag("open-world", "Open-world games selling well on Steam", "tags=1695&filter=topsellers"),
    ]
};

impl Source for Steam {
    fn kind(&self) -> SourceKind {
        SourceKind::Steam
    }

    /// Computers, including one used as a TV. Steam has no phone store to hand over to.
    fn available_on(&self, platform: &Platform) -> bool {
        matches!(platform.os, Os::Windows | Os::MacOs | Os::Linux) && platform.form_factor != FormFactor::Mobile
    }

    fn readable_on(&self, _: &Platform) -> bool {
        true
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        if query.trim().chars().count() < 2 {
            return Ok(Vec::new());
        }
        let url = format!("{}/storesearch/?term={}&l=english&cc={}", self.api, url_encode(query.trim()), self.country);
        let found: Found = serde_json::from_str(&self.http.get(&url)?)?;
        let hits: Vec<_> = found
            .items
            .into_iter()
            .filter(|hit| hit.kind == "app" && self.runs_here(&hit.platforms).is_some())
            .take(limit)
            .collect();
        let rated = self.rated_among(&hits.iter().map(|hit| hit.id).collect::<Vec<u64>>());
        // How many players reviewed each, and how many of them liked it: the search
        // above does not say, and without it a game a million people play would be
        // placed below one from another store that three hundred reviewed. Steam's
        // own search page says it for every result in one answer. Not needed: a
        // search without it is still a search.
        // (The store's pages are beside its services: `…/api` without the last part.)
        let page = format!(
            "{}/search/results/?term={}&infinite=1&count=25&start=0&cc={}&l=english&category1=998",
            self.api.strip_suffix("/api").unwrap_or(&self.api),
            url_encode(query.trim()),
            self.country
        );
        #[derive(Deserialize)]
        struct Page {
            #[serde(default)]
            results_html: String,
        }
        let thought: std::collections::HashMap<u64, (u32, u32)> = self
            .http
            .get(&page)
            .ok()
            .and_then(|text| serde_json::from_str::<Page>(&text).ok())
            .map(|page| reviewed(&page.results_html))
            .unwrap_or_default();
        let apps = hits
            .into_iter()
            .map(|hit| {
                let mut app = AppSummary::new(AppId::new(SourceKind::Steam, hit.id.to_string()), hit.name);
                Self::mark_rated(&mut app, hit.id, &rated);
                app.homepage = format!("https://store.steampowered.com/app/{}", hit.id);
                // A hit without a price is free, or not out yet, or no longer sold: it
                // keeps what Steam's other answer says of it, just above, which is
                // "Free" only for what is.
                if hit.price.is_some() {
                    app.price = price_text(hit.price.as_ref(), false);
                    app.discount = discount_of(hit.price.as_ref());
                }
                let listed = controls_of(hit.controller_support.as_deref());
                app.controls.gamepad |= listed.gamepad;
                app.controls.partly = (app.controls.partly || listed.partly) && !app.controls.gamepad;
                app.icon_url = art_or(&rated, hit.id, hit.tiny_image);
                // (Its rating from the search page only where Steam's count, as its
                // page has it, did not come: the page's sentence is of reviews in
                // English, and said 89% of 409k beside the page's 87% of 918k.)
                if let Some((liked, count)) = thought.get(&hit.id).copied().filter(|(_, count)| *count > 0) {
                    app.popularity = Some(u64::from(count));
                    if app.rating.is_none() {
                        app.rating = Some(Rating { stars: 5.0 * liked.min(100) as f32 / 100.0, count, spread: [0; 5] });
                    }
                }
                // What the search itself says about it, so its tile is not blank.
                let mut on: Vec<&str> = Vec::new();
                if hit.platforms.windows {
                    on.push("Windows");
                }
                if hit.platforms.mac {
                    on.push("macOS");
                }
                if hit.platforms.linux {
                    on.push("Linux");
                }
                app.through_proton = self.runs_here(&hit.platforms) == Some(false);
                let mut says = vec![format!("On Steam for {}.", on.join(", "))];
                if let Some(score) = hit.metascore.as_deref().filter(|s| !s.is_empty() && *s != "0") {
                    says.push(format!("Metascore {score}."));
                }
                match hit.controller_support.as_deref() {
                    Some("full") => says.push("Plays fully with a controller.".to_string()),
                    Some("partial") => says.push("Plays partly with a controller.".to_string()),
                    _ => {}
                }
                app.summary = says.join(" ");
                app.author = "Steam".to_string();
                self.mark_installed(app)
            })
            .collect();
        Ok(self.with_their_games(apps, &rated))
    }

    /// [Run against store.steampowered.com for Cyberpunk 2077, whose three add-ons
    /// it lists, and for Phantom Liberty, which names the game it is for. That one
    /// request says all this of all three was seen on 2026-12-29.]
    fn add_ons(&self, key: &str) -> Vec<AppSummary> {
        let Ok(game) = self.details(key) else { return Vec::new() };
        let ids: Vec<u64> = game.dlc.iter().take(ADD_ONS).copied().collect();
        // What each is, costs and looks like, when it came out, what players think of it
        // and whether it is for adults: all in one request.
        let rated = self.rated_among(&ids);
        let of = AddsTo { id: AppId::new(SourceKind::Steam, key), name: game.name.trim().to_string() };
        ids.iter()
            .filter_map(|id| {
                let mut app = match self.listed(*id, &rated) {
                    Some(app) => app,
                    // One that answer leaves out is asked for by itself.
                    None => self.add_on_by_itself(*id, &rated)?,
                };
                app.adds_to = Some(of.clone());
                Some(self.mark_installed(app))
            })
            .collect()
    }

    fn add_on_to(&self, key: &str) -> Option<AppSummary> {
        let full = self.details(key).ok()?.fullgame?;
        let id = match &full.appid {
            Value::String(text) => text.parse::<u64>().ok()?,
            other => other.as_u64()?,
        };
        (!full.name.trim().is_empty()).then(|| {
            let mut app = AppSummary::new(AppId::new(SourceKind::Steam, id.to_string()), full.name.trim().to_string());
            app.homepage = format!("https://store.steampowered.com/app/{id}");
            self.mark_installed(app)
        })
    }

    /// The game's own announcements: what its makers posted for its players, and
    /// not what the press wrote about it, which the same feed also carries.
    /// [Run against api.steampowered.com for Stardew Valley, with no key.]
    fn news(&self, key: &str) -> Vec<crate::model::News> {
        #[derive(Deserialize)]
        struct Answer {
            appnews: Feed,
        }
        #[derive(Deserialize)]
        struct Feed {
            #[serde(default)]
            newsitems: Vec<Item>,
        }
        #[derive(Deserialize)]
        struct Item {
            #[serde(default)]
            gid: String,
            #[serde(default)]
            title: String,
            #[serde(default)]
            author: String,
            #[serde(default)]
            contents: String,
            #[serde(default)]
            date: i64,
            #[serde(default)]
            tags: Option<Vec<String>>,
        }
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_digit()) {
            return Vec::new();
        }
        // (Asked for whole, not cut at a length: a post's picture or video is named
        // in its text, often past where a cut would fall. The words are cut here.)
        let url = format!(
            "{}/ISteamNews/GetNewsForApp/v2/?appid={key}&count=8&maxlength=0&feeds=steam_community_announcements&format=json",
            self.browse
        );
        let Some(answer) = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<Answer>(&text).ok()) else {
            return Vec::new();
        };
        answer
            .appnews
            .newsitems
            .into_iter()
            .filter(|item| {
                !item.title.trim().is_empty() && item.gid.bytes().all(|b| b.is_ascii_digit()) && !item.gid.is_empty()
            })
            .map(|item| {
                let Seen { picture, video, video_url, pictures } = news_picture(&item.contents);
                let notes = item.tags.as_ref().is_some_and(|tags| tags.iter().any(|tag| tag == "patchnotes"));
                // Written with BBCode, and now and then with HTML.
                // (A video's mark is not words: `[previewyoutube=…][/previewyoutube]`,
                // `[video mp4=… poster=…][/video]`.)
                let mut words = item.contents.clone();
                for (open, close) in [("[previewyoutube", "[/previewyoutube]"), ("[video ", "[/video]")] {
                    while let Some(at) = words.find(open) {
                        let Some(end) = words[at..].find(close).map(|end| at + end) else { break };
                        words.replace_range(at..end + close.len(), "");
                    }
                }
                let text: String =
                    crate::bbcode::plain(&super::flathub::strip_html(&words)).chars().take(1500).collect();
                crate::model::News {
                    kind: crate::model::NewsKind::of(&item.title, notes),
                    title: item.title.trim().to_string(),
                    date: crate::model::date_from_unix(item.date),
                    by: item.author.trim().to_string(),
                    text,
                    link: format!("https://store.steampowered.com/news/app/{key}/view/{}", item.gid),
                    picture,
                    video,
                    video_url,
                    pictures,
                    version: String::new(),
                }
            })
            .collect()
    }

    fn tags(&self, key: &str) -> Vec<String> {
        self.details(key)
            .map(|d| d.genres.iter().map(|genre| genre.in_english().to_string()).collect())
            .unwrap_or_default()
    }

    /// Its players' tags, most voted first, in the person's language: what says it is a
    /// roguelike, which no genre of Steam's does. The tags are asked by number
    /// (`IStoreBrowseService/GetItems`, `include_tag_count`), their names once for each
    /// language (`IStoreService/GetTagList`); neither needs a sign-in. Its genres where
    /// either did not answer. [Run against api.steampowered.com for Hades (1145360)
    /// on 2026-12-14: "Action Roguelike", "Roguelite", "Hack and Slash"…, and in
    /// German.]
    fn shown_tags(&self, key: &str) -> Vec<String> {
        #[derive(Deserialize)]
        struct Answer {
            response: Items,
        }
        #[derive(Deserialize)]
        struct Items {
            #[serde(default)]
            store_items: Vec<Item>,
        }
        #[derive(Deserialize)]
        struct Item {
            #[serde(default)]
            tags: Vec<Tag>,
        }
        #[derive(Deserialize)]
        struct Tag {
            tagid: u64,
            #[serde(default)]
            weight: u64,
        }
        if !crate::model::valid_key(SourceKind::Steam, key) {
            return Vec::new();
        }
        let language = *LANGUAGE.read().unwrap();
        let input = format!(
            "{{\"ids\":[{{\"appid\":{key}}}],\"context\":{{\"language\":\"{language}\",\"country_code\":\"{}\"}},\"data_request\":{{\"include_tag_count\":20}}}}",
            self.country.to_ascii_uppercase()
        );
        let url = format!("{}/IStoreBrowseService/GetItems/v1?input_json={}", self.browse, url_encode(&input));
        let tags = self
            .http
            .get(&url)
            .ok()
            .and_then(|text| serde_json::from_str::<Answer>(&text).ok())
            .and_then(|answer| answer.response.store_items.into_iter().next())
            .map(|item| item.tags)
            .unwrap_or_default();
        let names = self.tag_names(language);
        let mut tags = tags;
        tags.sort_by_key(|tag| std::cmp::Reverse(tag.weight));
        let named: Vec<String> = tags.iter().filter_map(|tag| names.get(&tag.tagid).cloned()).collect();
        match named.is_empty() {
            true => self.tags(key),
            false => named,
        }
    }

    /// Steam's own "more like this": the games its players tagged most alike. Read
    /// from the page Steam shows for it, which lists them by number; each is then
    /// asked for by that number. One that does not run here is left out.
    /// [Run against store.steampowered.com for Stardew Valley. The page is made
    /// for people, not programs, and may change: then there are simply none.]
    fn similar(&self, key: &str, limit: usize) -> Vec<AppSummary> {
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_digit()) {
            return Vec::new();
        }
        let store = self.api.trim_end_matches("/api"); // (not shown)
        let Ok(page) = self.http.get(&format!("{store}/recommended/morelike/app/{key}/")) else { return Vec::new() };
        let mark = "data-ds-appid=\""; // (not shown)
        let mut ids: Vec<String> = Vec::new();
        for piece in page.split(mark).skip(1) {
            let id: String = piece.chars().take_while(char::is_ascii_digit).collect();
            if !id.is_empty() && id != key && id.len() <= 10 && !ids.contains(&id) {
                ids.push(id);
            }
            if ids.len() >= limit + 2 {
                break;
            }
        }
        // One that does not run here is left out: the details asked for once serve both.
        let found: Vec<AppSummary> = std::thread::scope(|scope| {
            let asked: Vec<_> = ids
                .iter()
                .map(|id| {
                    scope.spawn(move || {
                        let d = self.details(id).ok()?;
                        self.runs_here(&d.platforms)?;
                        self.summary_from(id, d, true).ok()
                    })
                })
                .collect();
            asked.into_iter().filter_map(|answer| answer.join().ok().flatten()).collect()
        });
        found.into_iter().take(limit).collect()
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let d = self.details(key)?;
        self.summary_from(key, d, true)
    }

    fn glance(&self, key: &str) -> Result<(AppSummary, String)> {
        let d = self.details(key)?;
        let day = self.came_out(&d, &LANGUAGE.read().unwrap().to_string());
        Ok((self.summary_from(key, d, false)?, day))
    }

    /// Fifty at a time: Steam answers for many games at once when asked only for
    /// prices. A free game is answered with no price, and one Steam does not know
    /// with `success: false`; an answer of `null` (as when it asks for a pause) is no
    /// answer for any. [Run against store.steampowered.com on 2026-12-06 with five
    /// numbers, one free and one unknown.]
    fn prices(&self, keys: &[String]) -> Vec<(String, Option<String>, Option<Discount>)> {
        #[derive(Deserialize)]
        struct Priced {
            success: bool,
            #[serde(default)]
            data: serde_json::Value,
        }
        let keys: Vec<&String> = keys.iter().filter(|key| crate::model::valid_key(SourceKind::Steam, key)).collect();
        let mut found = Vec::new();
        for some in keys.chunks(50) {
            let numbers = some.iter().map(|key| key.as_str()).collect::<Vec<_>>().join(",");
            let asked = format!("{}/appdetails?appids={numbers}&filters=price_overview&cc={}", self.api, self.country);
            let Ok(text) = self.http.get(&asked) else { continue };
            let Ok(answer) = serde_json::from_str::<std::collections::HashMap<String, Priced>>(&text) else { continue };
            for key in some {
                let Some(priced) = answer.get(key.as_str()).filter(|priced| priced.success) else { continue };
                let price: Option<Price> =
                    priced.data.get("price_overview").and_then(|price| serde_json::from_value(price.clone()).ok());
                found.push(((*key).clone(), price_text(price.as_ref(), false), discount_of(price.as_ref())));
            }
        }
        found
    }

    /// Many at once, from the same place Steam's ratings come from.
    fn names(&self, keys: &[String]) -> Vec<(String, String)> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Items {
            #[serde(deserialize_with = "super::each")]
            store_items: Vec<Item>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Item {
            appid: u64,
            name: String,
        }
        #[derive(Deserialize)]
        struct Answer {
            response: Items,
        }
        let keys: Vec<&String> = keys.iter().filter(|key| crate::model::valid_key(SourceKind::Steam, key)).collect();
        let mut found = Vec::new();
        for some in keys.chunks(50) {
            let wanted: Vec<String> = some.iter().map(|key| format!("{{\"appid\":{key}}}")).collect();
            let input = format!(
                "{{\"ids\":[{}],\"context\":{{\"language\":\"english\",\"country_code\":\"{}\"}},\"data_request\":{{\"include_basic_info\":true}}}}",
                wanted.join(","),
                self.country.to_ascii_uppercase()
            );
            let url = format!("{}/IStoreBrowseService/GetItems/v1?input_json={}", self.browse, url_encode(&input));
            let Ok(answer) = self.http.get(&url).map(|text| serde_json::from_str::<Answer>(&text)) else { continue };
            let items = answer.map(|answer| answer.response.store_items).unwrap_or_default();
            // With nothing in it, it is not taken for Steam knowing none of the fifty.
            if items.is_empty() {
                continue;
            }
            for key in some {
                let item = items.iter().find(|item| item.appid.to_string() == **key);
                found.push(((*key).clone(), item.map(|item| item.name.clone()).unwrap_or_default()));
            }
        }
        found
    }

    /// Fifty at a time, in the batch that rates games (its categories 28 and 18, and
    /// Valve's Deck test: see `controls_from`).
    fn note_controls(&self, keys: &[String]) -> usize {
        let ids: Vec<u64> = keys.iter().filter_map(|key| key.parse().ok()).collect();
        let mut noted = 0;
        for some in ids.chunks(50) {
            for (id, rated) in self.rated_among(some) {
                // (The same answer says what players think of it.)
                if let Some(rating) = &rated.rating {
                    crate::merge::note_rating(&AppId::new(SourceKind::Steam, id.to_string()), rating);
                    noted += usize::from(rated.controls == Controls::default());
                }
                if rated.controls == Controls::default() {
                    continue;
                }
                let mut app = AppSummary::new(AppId::new(SourceKind::Steam, id.to_string()), "");
                app.controls = rated.controls;
                crate::merge::driven(&app);
                noted += 1;
            }
        }
        noted
    }

    /// Many at once, the same way: each game's picture, at the address only Steam
    /// can give for it.
    fn art(&self, keys: &[String]) -> Vec<(String, String)> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Items {
            #[serde(deserialize_with = "super::each")]
            store_items: Vec<Item>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Item {
            appid: u64,
            assets: Option<Assets>,
        }
        #[derive(Deserialize)]
        struct Answer {
            response: Items,
        }
        let keys: Vec<&String> = keys.iter().filter(|key| crate::model::valid_key(SourceKind::Steam, key)).collect();
        let mut found = Vec::new();
        for some in keys.chunks(50) {
            let wanted: Vec<String> = some.iter().map(|key| format!("{{\"appid\":{key}}}")).collect();
            let input = format!(
                "{{\"ids\":[{}],\"context\":{{\"language\":\"english\",\"country_code\":\"{}\"}},\"data_request\":{{\"include_assets\":true}}}}",
                wanted.join(","),
                self.country.to_ascii_uppercase()
            );
            let url = format!("{}/IStoreBrowseService/GetItems/v1?input_json={}", self.browse, url_encode(&input));
            let Ok(answer) = self.http.get(&url).map(|text| serde_json::from_str::<Answer>(&text)) else { continue };
            for item in answer.map(|answer| answer.response.store_items).unwrap_or_default() {
                let key = item.appid.to_string();
                if let (true, Some(art)) =
                    (some.iter().any(|asked| **asked == key), item.assets.as_ref().and_then(Assets::art))
                {
                    found.push((key, art));
                }
            }
        }
        found
    }

    fn lists_kind(&self, key: &str) -> bool {
        key == "games"
    }

    /// Steam's top sellers that run here, of a kind of game (by its tag) or of every
    /// kind, from its own search page. [Run against store.steampowered.com:
    /// `search/results/?tags=9&filter=topsellers` answered with 2,510 games.]
    fn browse(&self, key: &str, game: Option<&str>, limit: usize) -> Option<super::Browsed> {
        if key != "games" {
            return None;
        }
        let tag = game.map(tag_of_kind);
        if tag == Some(None) {
            return None;
        }
        let tag = tag.flatten();
        let asked = tag.map(|tag| format!("&tags={tag}")).unwrap_or_default();
        // Some do not run here, and some are only a little of the kind, so more are
        // asked for than are wanted.
        let page = format!(
            "{}/search/results/?infinite=1&count={}&start=0&cc={}&l=english&category1=998&filter=topsellers{asked}",
            self.api.strip_suffix("/api").unwrap_or(&self.api),
            (limit * 4).clamp(10, 100),
            self.country
        );
        #[derive(Deserialize)]
        struct Page {
            #[serde(default)]
            results_html: String,
        }
        let html = self.http.get(&page).ok().and_then(|text| serde_json::from_str::<Page>(&text).ok())?.results_html;
        let thought = reviewed(&html);
        // Players tag games, and a tag far down a game's list says little: Counter-Strike
        // is tagged "Strategy". A game is of the kind when the tag is among its first
        // three, as the page lists them (by weight).
        let telling = |tags: &[u32]| tag.is_none_or(|tag| tags.iter().take(3).any(|t| *t == tag));
        let listed: Vec<(u64, String, Platforms, Option<String>)> = listed_in(&html)
            .into_iter()
            .filter(|(_, _, on, _, tags)| self.runs_here(on).is_some() && telling(tags))
            .map(|(id, name, on, picture, _)| (id, name, on, picture))
            .take(limit)
            .collect();
        let rated = self.rated_among(&listed.iter().map(|(id, ..)| *id).collect::<Vec<u64>>());
        let apps: Vec<AppSummary> = listed
            .into_iter()
            .map(|(id, name, _, picture)| {
                let mut app = AppSummary::new(AppId::new(SourceKind::Steam, id.to_string()), name);
                Self::mark_rated(&mut app, id, &rated);
                app.homepage = format!("https://store.steampowered.com/app/{id}");
                app.icon_url = art_or(&rated, id, picture);
                app.categories = vec!["games"];
                app.game_kind =
                    game.and_then(|kind| crate::categories::GAME_KINDS.iter().find(|k| k.key == kind)).map(|k| k.key);
                if let Some((liked, count)) = thought.get(&id).copied().filter(|(_, count)| *count > 0) {
                    app.popularity = Some(u64::from(count));
                    app.rating = Some(Rating { stars: 5.0 * liked.min(100) as f32 / 100.0, count, spread: [0; 5] });
                }
                self.mark_installed(app)
            })
            .collect();
        (!apps.is_empty()).then(|| super::Browsed { order: "Top sellers on Steam".to_string(), apps })
    }

    /// The best of what its players tag so, from the hundred of them that sell best.
    /// [Run against store.steampowered.com on 2026-12-26 with 20 tags.]
    fn filed_under(&self, tag: &str, limit: usize) -> Vec<AppSummary> {
        let names = self.tag_names("english"); // (not shown)
        let Some(tag) = number_of(&names, tag).and_then(|tag| u32::try_from(tag).ok()) else { return Vec::new() };
        let page = format!(
            "{}/search/results/?infinite=1&count=100&start=0&cc={}&l=english&category1=998&filter=topsellers&tags={tag}",
            self.api.strip_suffix("/api").unwrap_or(&self.api),
            self.country
        );
        #[derive(Deserialize)]
        struct Page {
            #[serde(default)]
            results_html: String,
        }
        let answer = self.http.get(&page).ok().and_then(|text| serde_json::from_str::<Page>(&text).ok());
        let Some(html) = answer.map(|page| page.results_html) else { return Vec::new() };
        let thought = reviewed(&html);
        // The page names each game's first seven tags, the most voted first: a tag that is
        // not among them says little of it (Portal 2 and Elden Ring are "Fantasy" too).
        let found: Vec<(f32, ListedGame)> = listed_in(&html)
            .into_iter()
            .filter(|(_, _, on, ..)| self.runs_here(on).is_some())
            .filter_map(|game| {
                let place = game.4.iter().position(|given| *given == tag)?;
                let (liked, count) = thought.get(&game.0).copied().unwrap_or_default();
                let worth = crate::tagged::worth(Some(place), liked as f32 / 100.0, count, 200_000);
                Some((worth, game))
            })
            .collect();
        let mut best = crate::tagged::best_first(found);
        best.truncate(limit);
        let rated = self.rated_among(&best.iter().map(|(id, ..)| *id).collect::<Vec<u64>>());
        best.into_iter()
            .map(|(id, name, _, picture, _)| {
                let mut app = AppSummary::new(AppId::new(SourceKind::Steam, id.to_string()), name);
                Self::mark_rated(&mut app, id, &rated);
                app.homepage = format!("https://store.steampowered.com/app/{id}");
                app.icon_url = art_or(&rated, id, picture);
                app.categories = vec!["games"];
                if let Some((liked, count)) = thought.get(&id).copied().filter(|(_, count)| *count > 0) {
                    app.popularity = Some(u64::from(count));
                    app.rating = Some(Rating { stars: 5.0 * liked.min(100) as f32 / 100.0, count, spread: [0; 5] });
                }
                self.mark_installed(app)
            })
            .collect()
    }

    fn tag_in_english(&self, tag: &str) -> Option<String> {
        let language = *LANGUAGE.read().unwrap();
        let number = number_of(&self.tag_names(language), tag)?;
        self.tag_names("english").remove(&number) // (not shown)
    }

    fn shelves(&self) -> Vec<crate::shelves::Shelf> {
        SHELVES.iter().map(|(shelf, _)| *shelf).collect()
    }

    /// A page of one of Steam's lists of what runs here, fifty at a time, from its
    /// store's own search (the same answer the page of a search shows). [Run against
    /// store.steampowered.com on 2026-12-12: the tags' numbers are its own; 1,731
    /// strategy games among its top sellers, 383 new and trending, 10,396 on sale.]
    fn shelf(&self, key: &str, page: usize) -> Result<Option<(Vec<AppSummary>, bool)>> {
        let Some((shelf, asked)) = SHELVES.iter().find(|(shelf, _)| shelf.key == key) else { return Ok(None) };
        let start = (page.max(1) - 1) * shelf.per;
        let url = format!(
            "{}/search/results/?infinite=1&count={}&start={start}&cc={}&l=english&category1=998&{asked}",
            self.api.strip_suffix("/api").unwrap_or(&self.api),
            shelf.per,
            self.country
        );
        #[derive(Deserialize)]
        struct Page {
            #[serde(default)]
            results_html: String,
            #[serde(default)]
            total_count: usize,
        }
        let answer: Page = serde_json::from_str(&self.http.get(&url)?)?;
        let all = listed_in(&answer.results_html);
        if all.is_empty() || (answer.total_count > 0 && start >= answer.total_count) {
            return Ok(None);
        }
        let last = answer.total_count > 0 && start + shelf.per >= answer.total_count;
        let thought = reviewed(&answer.results_html);
        let listed: Vec<(u64, String, Option<String>)> = all
            .into_iter()
            .filter(|(_, _, on, _, _)| self.runs_here(on).is_some())
            .map(|(id, name, _, picture, _)| (id, name, picture))
            .collect();
        let rated = self.rated_among(&listed.iter().map(|(id, ..)| *id).collect::<Vec<u64>>());
        let kind = crate::categories::GAME_KINDS.iter().find(|k| k.key == key).map(|k| k.key);
        let apps: Vec<AppSummary> = listed
            .into_iter()
            .map(|(id, name, picture)| {
                let mut app = AppSummary::new(AppId::new(SourceKind::Steam, id.to_string()), name);
                Self::mark_rated(&mut app, id, &rated);
                app.homepage = format!("https://store.steampowered.com/app/{id}");
                app.icon_url = art_or(&rated, id, picture);
                app.categories = vec!["games"];
                app.game_kind = kind;
                if let Some((liked, count)) = thought.get(&id).copied().filter(|(_, count)| *count > 0) {
                    app.popularity = Some(u64::from(count));
                    app.rating = Some(Rating { stars: 5.0 * liked.min(100) as f32 / 100.0, count, spread: [0; 5] });
                }
                self.mark_installed(app)
            })
            .collect();
        Ok(Some((apps, last)))
    }

    /// The games whose whole price is taken off, to keep. (Not those that may be played for a
    /// weekend: Steam counts them as free too, at a price that is not nothing.)
    /// [Run against api.steampowered.com on 2026-12-29, when two add-ons were given away and
    /// no game: their answer's shape is what is read here.]
    fn giveaways(&self, limit: usize) -> Vec<crate::giveaways::Giveaway> {
        #[derive(Deserialize)]
        struct Answer {
            response: Items,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Items {
            #[serde(deserialize_with = "super::each")]
            store_items: Vec<Item>,
        }
        #[derive(Deserialize)]
        struct Item {
            appid: u64,
            name: String,
            #[serde(rename = "type")]
            kind: u32,
            #[serde(default)]
            platforms: On,
            best_purchase_option: Offered,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct On {
            windows: bool,
            mac: bool,
            steamos_linux: bool,
        }
        // (Its prices come as strings of cents.)
        #[derive(Deserialize)]
        struct Offered {
            final_price_in_cents: String,
            original_price_in_cents: String,
            formatted_original_price: String,
            #[serde(default)]
            free_to_keep_ends: Option<u64>,
            #[serde(default)]
            active_discounts: Vec<Cut>,
        }
        #[derive(Deserialize)]
        struct Cut {
            #[serde(default)]
            discount_end_date: Option<u64>,
        }
        let country: String = self.country.chars().filter(char::is_ascii_alphabetic).take(2).collect();
        let input = format!(
            "{{\"query\":{{\"start\":0,\"count\":50,\"filters\":{{\"type_filters\":{{\"include_games\":true}},\"price_filters\":{{\"only_free_items\":true,\"min_discount_percent\":99}}}}}},\"context\":{{\"language\":\"english\",\"country_code\":\"{}\"}},\"data_request\":{{\"include_basic_info\":true,\"include_platforms\":true}}}}",
            country.to_ascii_uppercase()
        );
        let url = format!("{}/IStoreQueryService/Query/v1?input_json={}", self.browse, url_encode(&input));
        let Ok(text) = self.http.get(&url) else { return Vec::new() };
        let Ok(answer) = serde_json::from_str::<Answer>(&text) else { return Vec::new() };
        let given: Vec<(Item, Discount)> = answer
            .response
            .store_items
            .into_iter()
            .filter(|item| item.kind == 0 && !item.name.trim().is_empty())
            .filter(|item| {
                let on = &item.platforms;
                let on = Platforms { windows: on.windows, mac: on.mac, linux: on.steamos_linux };
                self.runs_here(&on).is_some()
            })
            .filter_map(|item| {
                let offered = &item.best_purchase_option;
                let now = offered.final_price_in_cents.parse::<u64>().ok().filter(|now| *now == 0)?;
                let usual = offered.original_price_in_cents.parse().ok()?;
                let cut = Discount::between(usual, now, 100, offered.formatted_original_price.clone())?;
                Some((item, cut))
            })
            .collect();
        let ids: Vec<u64> = given.iter().map(|(item, _)| item.appid).collect();
        let rated = self.rated_among(&ids);
        let mut given: Vec<crate::giveaways::Giveaway> = given
            .into_iter()
            .map(|(item, cut)| {
                let id = item.appid;
                let mut app = AppSummary::new(AppId::new(SourceKind::Steam, id.to_string()), item.name);
                app.price = Some("Free".to_string()); // (not shown)
                app.discount = Some(cut);
                Self::mark_rated(&mut app, id, &rated);
                app.homepage = format!("https://store.steampowered.com/app/{id}");
                app.icon_url = art_or(&rated, id, None);
                app.categories = vec!["games"]; // (not shown)
                let offered = item.best_purchase_option;
                let ends = offered.active_discounts.iter().filter_map(|cut| cut.discount_end_date).min();
                crate::giveaways::Giveaway {
                    app: self.mark_installed(app),
                    until: offered.free_to_keep_ends.or(ends),
                    keeps: crate::giveaways::Keeps::ForGood,
                }
            })
            .collect();
        // What most have an opinion of, first.
        given.sort_by_key(|one| std::cmp::Reverse(one.app.rating.as_ref().map_or(0, |rating| rating.count)));
        given.truncate(limit);
        given
    }

    /// What Steam has on sale today, and its new games, that run here: from its own
    /// front page, one request for both.
    fn collections(&self, limit: usize) -> Vec<(String, Vec<AppSummary>)> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Featured {
            specials: Specials,
            new_releases: Specials,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Specials {
            #[serde(deserialize_with = "super::each")]
            items: Vec<Special>,
        }
        let url = format!("{}/featuredcategories?l=english&cc={}", self.api, self.country);
        let Ok(text) = self.http.get(&url) else { return Vec::new() };
        let Ok(featured) = serde_json::from_str::<Featured>(&text) else { return Vec::new() };
        // Games only (a bundle is another kind of thing), and only what runs here.
        let runs_here = |items: Vec<Special>| -> Vec<Special> {
            items
                .into_iter()
                .filter(|special| special.kind == 0)
                .filter(|special| {
                    let on = Platforms {
                        windows: special.windows_available,
                        mac: special.mac_available,
                        linux: special.linux_available,
                    };
                    self.runs_here(&on).is_some()
                })
                .take(limit)
                .collect()
        };
        let (on_sale, new) = (runs_here(featured.specials.items), runs_here(featured.new_releases.items));
        let ids: Vec<u64> = on_sale.iter().chain(&new).map(|special| special.id).collect();
        let rated = self.rated_among(&ids);
        let game = |special: Special, discount: Option<Discount>| {
            let mut app = AppSummary::new(AppId::new(SourceKind::Steam, special.id.to_string()), special.name);
            app.price = Some(match special.final_price {
                0 => "Free".to_string(), // (not shown)
                cost => crate::region::money(cost, &special.currency),
            });
            app.discount = discount;
            Self::mark_rated(&mut app, special.id, &rated);
            app.homepage = format!("https://store.steampowered.com/app/{}", special.id);
            app.icon_url = art_or(&rated, special.id, special.header_image);
            if app.author.is_empty() {
                app.author = "Steam".to_string(); // (not shown)
            }
            app.categories = vec!["games"]; // (not shown)
            self.mark_installed(app)
        };
        let sale_of = |special: &Special| {
            let usual = special.original_price?;
            let was = crate::region::money(usual, &special.currency);
            Discount::between(usual, special.final_price, special.discount_percent, was)
        };
        let on_sale: Vec<AppSummary> = on_sale
            .into_iter()
            .filter_map(|special| {
                let discount = sale_of(&special)?;
                Some(game(special, Some(discount)))
            })
            .collect();
        let new: Vec<AppSummary> = new
            .into_iter()
            .map(|special| {
                let discount = sale_of(&special);
                game(special, discount)
            })
            .collect();
        [("On sale", on_sale), ("New on Steam", new)]
            .into_iter()
            .filter(|(_, apps)| !apps.is_empty())
            .map(|(title, apps)| (title.to_string(), apps))
            .collect()
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some("Steam")
    }

    fn marks(&self, key: &str) -> Vec<crate::marks::Mark> {
        let Ok(d) = self.details(key) else { return Vec::new() };
        crate::marks::of_steam(&d.categories.iter().map(|category| category.id).collect::<Vec<_>>())
    }

    /// Asked for in English whatever the person reads: the lines are told by their names
    /// ("Memory:"), which Steam translates.
    fn needs(&self, key: &str, os: Os) -> Option<crate::needs::Needs> {
        if !crate::model::valid_key(SourceKind::Steam, key) {
            return None;
        }
        needs_of(&self.details_in(key, "english").ok()?, os)
    }

    fn videos(&self, key: &str) -> Vec<Video> {
        let Ok(d) = self.details(key) else { return Vec::new() };
        d.movies
            .into_iter()
            .filter_map(|movie| {
                // A file plays anywhere; of the streams, HLS is the one most players read.
                let url = own_video(movie.mp4.and_then(|sizes| sizes.max))
                    .or_else(|| own_video(movie.hls_h264))
                    .or_else(|| own_video(movie.dash_h264))?;
                Some(Video { name: movie.name, thumbnail: own_picture(movie.thumbnail)?, url })
            })
            .take(4)
            .collect()
    }

    /// What people who own the game wrote of it. Steam has no stars: a review either
    /// recommends the game or does not, which is its title here.
    fn reviews(&self, key: &str) -> Vec<crate::ratings::Review> {
        self.reviews_spoken(key, "en")
    }

    fn reviews_in(&self, key: &str, language: &str) -> Vec<crate::ratings::Review> {
        crate::ratings::own_language_first(language, |code| self.reviews_spoken(key, code))
    }

    /// The reviews after those already shown. With no mark yet, the first page is
    /// asked for again (it is kept, so it costs nothing) only to learn where the
    /// second begins.
    fn reviews_after(&self, key: &str, language: &str, mark: &str) -> (Vec<crate::ratings::Review>, String) {
        let code = if language_name(language).is_some() { language } else { "en" };
        let from = if mark.is_empty() { self.reviews_page(key, code, "*", false).1 } else { mark.to_string() };
        if from.is_empty() {
            return (Vec::new(), String::new());
        }
        self.reviews_page(key, code, &from, false)
    }

    /// Steam is asked for these alone: of a well liked game's most helpful reviews, none
    /// may be against it.
    fn reviews_against(&self, key: &str, language: &str) -> Vec<crate::ratings::Review> {
        crate::ratings::own_language_first(language, |code| self.reviews_page(key, code, "*", true).0)
    }

    /// [Run against the real services for Portal 2 (620) on 2026-12-23.]
    fn standing(&self, key: &str, language: &str) -> crate::standing::Standing {
        if !crate::model::valid_key(SourceKind::Steam, key) {
            return Default::default();
        }
        let (mut standing, playing, (yes, no)) = std::thread::scope(|scope| {
            let playing = scope.spawn(|| self.playing_now(key));
            let month = scope.spawn(|| self.last_month(key));
            let said = self.standing_said(key, language);
            (said, playing.join().unwrap_or_default(), month.join().unwrap_or_default())
        });
        standing.playing = playing;
        standing.hear(yes, no, crate::library::now_unix());
        standing
    }

    /// The game's own description, from the answer its page is already made of.
    fn about(&self, key: &str) -> Result<Option<String>> {
        let d = self.details(key)?;
        let text = super::flathub::strip_html(d.about_the_game.as_deref().unwrap_or(""));
        let text = text.trim();
        // Not the short line over again.
        let short = super::flathub::strip_html(d.short_description.as_deref().unwrap_or(""));
        Ok((text.chars().count() > short.trim().chars().count() + 40).then(|| text.to_string()))
    }

    /// Steam's library artwork: its hero (1920x620, and 3840x1240), the wide picture
    /// behind a game in Steam's own library, and its 600x900 cover. Steam is asked where
    /// they are. (They were looked for at addresses made from the game's number, where
    /// newer games have nothing. [On 2026-12-22 that missed the hero of 35 of the 40
    /// newest games and 8 of the 40 top sellers; Steam named 39 and 40 of them.])
    fn page_art(&self, key: &str) -> crate::model::Art {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Items {
            #[serde(deserialize_with = "super::each")]
            store_items: Vec<Item>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Item {
            appid: u64,
            assets: Option<Assets>,
        }
        #[derive(Deserialize)]
        struct Answer {
            response: Items,
        }
        if !crate::model::valid_key(SourceKind::Steam, key) {
            return crate::model::Art::default();
        }
        let input = format!(
            "{{\"ids\":[{{\"appid\":{key}}}],\"context\":{{\"language\":\"english\",\"country_code\":\"{}\"}},\"data_request\":{{\"include_assets\":true}}}}",
            self.country.to_ascii_uppercase()
        );
        let url = format!("{}/IStoreBrowseService/GetItems/v1?input_json={}", self.browse, url_encode(&input));
        let named = self
            .http
            .get(&url)
            .ok()
            .and_then(|text| serde_json::from_str::<Answer>(&text).ok())
            .and_then(|answer| answer.response.store_items.into_iter().find(|item| item.appid.to_string() == key))
            .and_then(|item| item.assets);
        if let Some(assets) = named {
            return assets.library();
        }
        // Steam could not be asked, or no longer lists the game: an older game's are at
        // plain addresses, and ones kept from before are still shown without a network.
        let at = |file: &str| Some(format!("{PICTURES}/steam/apps/{key}/{file}"));
        crate::model::Art {
            hero: at("library_hero.jpg"),
            hero_large: at("library_hero_2x.jpg"),
            poster: at("library_600x900_2x.jpg"),
        }
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        let Ok(d) = self.details(key) else { return Vec::new() };
        d.screenshots
            .into_iter()
            .filter_map(|s| own_picture(s.path_full))
            // The size is a query on the address; the file itself is a JPEG.
            .filter(|url| url.split('?').next().is_some_and(|path| path.ends_with(".jpg")))
            .take(crate::screenshots::MAX_PICTURES)
            .collect()
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let d = self.details(key)?;
        if self.runs_here(&d.platforms).is_none() {
            return Ok(Vec::new());
        }
        let id = d.steam_appid;
        let link = |name: &str, url: String| Asset {
            name: name.to_string(),
            size: 0,
            url,
            digest: None,
            info: Some(AssetInfo {
                format: Format::StoreApp,
                os: TargetOs::Known(self.os),
                arch: TargetArch::Unknown,
                libc: None,
                tv: false,
                debug: false,
                android: None,
            }),
            adds_source: None,
            classic: false,
        };
        // Ask Steam to install it; its store page is the second choice. Without Steam here
        // the page is the one on the web, which needs none, and what installs the game says
        // that Steam goes in first (`needs`). [On an Ubuntu without Steam, the page on the
        // web was all there was, before and after Steam was put in for it.]
        let on_the_web = || link("Its page on Steam's website", format!("{WEBSITE}{id}"));
        let assets = match self.present() {
            _ if self.for_anybody() => vec![on_the_web()],
            true => vec![
                link("Install with Steam", format!("steam://install/{id}")),
                link("Its page in Steam", format!("steam://store/{id}")),
            ],
            false => vec![link("Install with Steam", format!("steam://install/{id}")), on_the_web()],
        };
        // Steam keeps games up to date itself and publishes no version here. The
        // day is the one the game came out, not the day it last changed.
        Ok(vec![Release {
            version: String::new(),
            published: self.came_out(&d, &LANGUAGE.read().unwrap().to_string()),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets,
        }])
    }
}

/// Where this device would get the Steam app itself from, among the sources it has.
pub fn steam_itself(platform: &Platform, sources: &[SourceKind]) -> Option<AppId> {
    use crate::platform::LinuxFamily;
    let has = |kind: SourceKind| sources.contains(&kind);
    let id = match platform.os {
        Os::Windows if has(SourceKind::Winget) => AppId::new(SourceKind::Winget, "Valve.Steam"),
        Os::MacOs if has(SourceKind::Homebrew) => AppId::new(SourceKind::Homebrew, "steam"),
        Os::Linux if has(SourceKind::Flathub) => AppId::new(SourceKind::Flathub, "com.valvesoftware.Steam"),
        Os::Linux if has(SourceKind::Pacman) => AppId::new(SourceKind::Pacman, "steam"),
        // Debian's own needs a second kind of processor switched on for the whole system
        // (`dpkg --add-architecture i386`), and is refused without: Flathub's, with Flatpak
        // before it. [Seen on Ubuntu 26.04.]
        Os::Linux if has(SourceKind::Apt) && !platform.linux.as_ref().is_some_and(|l| l.flatpak || l.image) => {
            AppId::new(SourceKind::Flathub, "com.valvesoftware.Steam")
        }
        Os::Linux if has(SourceKind::Apt) => AppId::new(SourceKind::Apt, "steam-installer"),
        Os::Linux if has(SourceKind::Dnf) || has(SourceKind::Zypper) => {
            let suse = platform.linux.as_ref().is_some_and(|l| l.family == LinuxFamily::Suse);
            AppId::new(if suse { SourceKind::Zypper } else { SourceKind::Dnf }, "steam")
        }
        _ => return None,
    };
    Some(id)
}

/// The link that asks Steam to start something.
pub fn run_link(id: &str) -> Option<PathBuf> {
    crate::model::valid_key(SourceKind::Steam, id).then(|| Path::new(&format!("steam://rungameid/{id}")).to_path_buf())
}

impl Steam {
    /// How many are in the game now (`ISteamUserStats/GetNumberOfCurrentPlayers`).
    fn playing_now(&self, key: &str) -> Option<u64> {
        #[derive(Deserialize)]
        struct Answer {
            response: Count,
        }
        #[derive(Deserialize)]
        struct Count {
            player_count: Option<u64>,
        }
        let url = format!("{}/ISteamUserStats/GetNumberOfCurrentPlayers/v1/?appid={key}", self.browse);
        serde_json::from_str::<Answer>(&self.http.get(&url).ok()?).ok()?.response.player_count
    }

    /// How many reviewed it for and against in the last thirty days: what Steam's own
    /// page draws its graph from, a day at a time.
    fn last_month(&self, key: &str) -> (u32, u32) {
        #[derive(Deserialize)]
        struct Answer {
            results: Graph,
        }
        #[derive(Deserialize)]
        struct Graph {
            #[serde(default)]
            recent: Vec<Day>,
        }
        #[derive(Deserialize)]
        struct Day {
            #[serde(default)]
            recommendations_up: u32,
            #[serde(default)]
            recommendations_down: u32,
        }
        let store = self.api.trim_end_matches("/api"); // (not shown)
        let answer = self.http.get(&format!("{store}/appreviewhistogram/{key}?l=english")).ok();
        let Some(answer) = answer.and_then(|text| serde_json::from_str::<Answer>(&text).ok()) else { return (0, 0) };
        answer.results.recent.iter().fold((0u32, 0u32), |(yes, no), day| {
            (yes.saturating_add(day.recommendations_up), no.saturating_add(day.recommendations_down))
        })
    }

    /// Who can play, when it came out, when its price goes up again and what languages
    /// it is in, from the one answer that has them all.
    fn standing_said(&self, key: &str, language: &str) -> crate::standing::Standing {
        use crate::standing::{Standing, Translated};
        #[derive(Deserialize)]
        struct Answer {
            response: Items,
        }
        #[derive(Deserialize)]
        struct Items {
            #[serde(deserialize_with = "super::each")]
            store_items: Vec<Item>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Item {
            categories: Categories,
            release: Released,
            best_purchase_option: Option<Purchase>,
            supported_languages: Vec<Language>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Categories {
            supported_player_categoryids: Vec<u32>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Released {
            steam_release_date: i64,
            is_coming_soon: bool,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Purchase {
            active_discounts: Vec<Cut>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Cut {
            discount_end_date: Option<u64>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Language {
            elanguage: i32,
            supported: bool,
            full_audio: bool,
        }
        let url = self.standing_address(key);
        let answer = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<Answer>(&text).ok());
        let Some(item) = answer.and_then(|answer| answer.response.store_items.into_iter().next()) else {
            return Standing::default();
        };
        // Steam's numbers for languages. [Matched on 2026-12-23 with the names its store
        // page lists for the same game, in the same order.]
        let numbers: &[i32] = match language {
            "en" => &[0],
            "de" => &[1],
            "fr" => &[2],
            "it" => &[3],
            "ko" => &[4],
            // (Spain's and Latin America's; Portugal's and Brazil's.)
            "es" => &[5, 27],
            "pt" => &[11, 22],
            "zh" => &[6],
            "ru" => &[8],
            "ja" => &[10],
            _ => &[],
        };
        let theirs = |language: &&Language| language.supported && numbers.contains(&language.elanguage);
        let language = match item.supported_languages.iter().filter(theirs).map(|l| l.full_audio).max() {
            Some(true) => Some(Translated::Spoken),
            Some(false) => Some(Translated::Written),
            // (No number is known for Arabic, Hindi and the like: Steam lists none.)
            None => (!item.supported_languages.is_empty()).then_some(Translated::No),
        };
        Standing {
            players: crate::steam_titles::Players::from(&item.categories.supported_player_categoryids),
            released: match item.release.is_coming_soon {
                true => String::new(),
                false => crate::model::date_from_unix(item.release.steam_release_date),
            },
            // (Of more than one cut, the first to end changes the price.)
            sale_ends: item
                .best_purchase_option
                .and_then(|option| option.active_discounts.iter().filter_map(|cut| cut.discount_end_date).min()),
            language,
            ..Standing::default()
        }
    }

    /// The game's reviews written in one language (one of Crumpet Market's, by its code). None
    /// for a language Steam has no reviews in.
    fn reviews_spoken(&self, key: &str, code: &str) -> Vec<crate::ratings::Review> {
        self.reviews_page(key, code, "*", false).0
    }

    /// One page of them, and the mark Steam gives for asking for the page after it
    /// (`*` asks for the first). An empty mark back: there are no more.
    /// With `against`, only those that do not recommend the game.
    /// [The mark was seen to carry on from page to page for one game, 2026-12-11.]
    fn reviews_page(&self, key: &str, code: &str, mark: &str, against: bool) -> (Vec<crate::ratings::Review>, String) {
        #[derive(Deserialize)]
        struct Answer {
            #[serde(default)]
            reviews: Vec<Written>,
            #[serde(default)]
            cursor: String,
        }
        #[derive(Deserialize)]
        struct Written {
            #[serde(default)]
            review: String,
            #[serde(default)]
            voted_up: bool,
            #[serde(default)]
            timestamp_created: i64,
            #[serde(default)]
            author: Player,
        }
        #[derive(Deserialize, Default)]
        struct Player {
            /// Who wrote it, as Steam numbers its accounts.
            #[serde(default)]
            steamid: String,
            /// Minutes played, all told.
            #[serde(default)]
            playtime_forever: u64,
        }
        if !crate::model::valid_key(SourceKind::Steam, key) {
            return (Vec::new(), String::new());
        }
        // Beside the store's other answers, not under "/api".
        let store = self.api.trim_end_matches("/api"); // (not shown)

        let Some(said) = language_name(code) else { return (Vec::new(), String::new()) };
        // Every copy's reviews, not only those of copies bought on Steam (Steam's
        // own default), which for a free game is next to none: SWTOR, with 76,000
        // reviews, showed two. The most helpful of the last year, as its store page
        // ranks them. [Measured on 2026-12-13: SWTOR's first page in English, 2
        // reviews as asked before; 20 with `purchase_type=all`, 239 votes for the
        // most helpful with `day_range=365`; its cursor pages on, with no repeats.]
        // (The address is not what it was, so an answer kept from before is not
        // used for it: it is asked anew.)
        let from = if mark == "*" { String::new() } else { format!("&cursor={}", url_encode(mark)) };
        let only = if against { "&review_type=negative" } else { "" };
        let url = format!(
            "{store}/ajaxappreviews/{key}?json=1&language={said}&num_per_page=20&filter=all&purchase_type=all&day_range=365{only}{from}"
        );
        let answer: Option<Answer> = self.http.get(&url).ok().and_then(|body| serde_json::from_str(&body).ok());
        let Some(answer) = answer else { return (Vec::new(), String::new()) };
        // The same mark back, or none written: that was the last page.
        let next =
            if answer.reviews.is_empty() || answer.cursor == mark { String::new() } else { answer.cursor.clone() };
        let reviews = answer
            .reviews
            .into_iter()
            .filter(|written| !written.review.trim().is_empty())
            .map(|written| {
                let hours = written.author.playtime_forever / 60;
                // Written with BBCode marks ([h1], [list], [spoiler]): read as plain text.
                let whole = crate::bbcode::plain(&written.review);
                let whole = whole.as_str();
                // People write at length on Steam: the opening of a long one is
                // shown, with the way to the whole of it on Steam's own page.
                let long = whole.chars().count() > 700;
                let account = &written.author.steamid;
                let numbered = !account.is_empty() && account.bytes().all(|b| b.is_ascii_digit());
                crate::ratings::Review {
                    stars: 0,
                    title: match written.voted_up {
                        true => crate::ratings::RECOMMENDED,
                        false => crate::ratings::NOT_RECOMMENDED,
                    }
                    .to_string(),
                    text: match long {
                        true => opening(whole),
                        false => whole.to_string(),
                    },
                    author: match hours {
                        0 => String::new(),
                        1 => "1 hour played".to_string(),
                        hours => format!("{hours} hours played"),
                    },
                    date: crate::model::date_from_unix(written.timestamp_created),
                    version: String::new(),
                    // Each review has a page of its own on Steam, long or short.
                    link: match numbered {
                        true => format!("https://steamcommunity.com/profiles/{account}/recommended/{key}/"),
                        false => String::new(),
                    },
                    cut: long && numbered,
                    language: code.to_string(),
                }
            })
            .collect();
        (reviews, next)
    }
}

/// The picture to show with a Steam post before it is opened, whether it stands
/// for a video, and how many pictures the post has: a video it carries first (its
/// still, from YouTube, which is where Steam's posts keep them), else its first
/// picture. Steam writes a picture as `[img]address[/img]` or `[img src="address"]`,
/// with `{STEAM_CLAN_IMAGE}` for its own picture server.
/// [The video form was read from live posts of Cyberpunk 2077 on 2026-12-11; no
/// post with a picture was among them, so that form is as Steam documents it.]
/// What a post shows before it is opened (see [`news_picture`]).
struct Seen {
    picture: String,
    video: bool,
    video_url: String,
    pictures: usize,
}

/// A clip a post carries in Steam's own way, `[video webm=… mp4=… poster=…]`: the
/// MP4 file and its still, where both are on Steam's own servers. (The WebM beside
/// it is VP9, which Crumpet Market cannot decode; the MP4 is H.264, which it can.)
/// [Seen in Counter-Strike 2's posts, 2026-12-12: silent clips of 15-20 seconds,
/// 1280×720, H.264, the index at the front of the file.]
fn steam_clip(contents: &str) -> Option<(String, String)> {
    let at = contents.find("[video ")?;
    let tag = contents[at..].split(']').next()?;
    let said = |name: &str| -> Option<String> {
        let value = tag.split(&format!("{name}=\"")).nth(1)?.split('"').next()?;
        let value = value.replace("{STEAM_CLAN_IMAGE}", "https://clan.akamai.steamstatic.com/images");
        clan_file(&value)
    };
    Some((said("mp4")?, said("poster").unwrap_or_default()))
}

/// A file a game's makers put on Steam with a post, and only such a file: on one of
/// the hosts Steam serves those from (`clan.akamai.steamstatic.com`,
/// `clan.fastly.steamstatic.com`, `clan.cloudflare.steamstatic.com`), whole and
/// plain.
pub fn clan_file(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let host = rest.split('/').next()?;
    let own = host.starts_with("clan.") && host.ends_with(".steamstatic.com") && host.matches('.').count() == 3;
    (own && !url.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '<' || c == '>'))
        .then(|| url.to_string())
}

fn news_picture(contents: &str) -> Seen {
    let mut pictures: Vec<String> = Vec::new();
    let mut rest = contents;
    while let Some(at) = rest.find("[img") {
        let after = &rest[at + 4..];
        let address = if let Some(inside) = after.strip_prefix(']') {
            inside.split("[/img]").next().unwrap_or_default().trim().to_string()
        } else {
            after
                .split(']')
                .next()
                .and_then(|tag| tag.split("src=\"").nth(1))
                .and_then(|s| s.split('"').next())
                .unwrap_or_default()
                .to_string()
        };
        let address = address.replace("{STEAM_CLAN_IMAGE}", "https://clan.akamai.steamstatic.com/images");
        if address.starts_with("https://") && !address.contains(char::is_whitespace) {
            pictures.push(address);
        }
        rest = after;
    }
    let video = contents.split("[previewyoutube=").nth(1).and_then(|rest| {
        let id: String = rest
            .trim_start_matches('"')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        (id.len() >= 6).then_some(id)
    });
    let count = pictures.len();
    // Steam's own clip first: it plays in the store, where a YouTube video cannot.
    if let Some((clip, poster)) = steam_clip(contents) {
        let picture = if poster.is_empty() { pictures.first().cloned().unwrap_or_default() } else { poster };
        return Seen { picture, video: true, video_url: clip, pictures: count };
    }
    match video {
        Some(id) => Seen {
            picture: format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"),
            video: true,
            video_url: format!("https://www.youtube.com/watch?v={id}"),
            pictures: count,
        },
        None => Seen {
            picture: pictures.first().cloned().unwrap_or_default(),
            video: false,
            video_url: String::new(),
            pictures: count,
        },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_game_is_played_with_a_controller_by_its_makers_word_or_valves_test() {
        let said = |categories: &[u32], deck: u8| {
            let c = controls_from(categories, deck);
            (c.gamepad, c.partly)
        };
        assert_eq!(said(&[28, 55, 57], 0), (true, false), "full support declared");
        assert_eq!(said(&[18], 0), (false, true), "partial support declared");
        assert_eq!(said(&[], 3), (true, false), "verified on the Deck");
        assert_eq!(said(&[], 2), (false, false), "playable on the Deck: with its trackpads");
        assert_eq!(said(&[18], 3), (true, false), "the stronger word stands");
        assert_eq!(said(&[], 0), (false, false));
        // Valve's test itself: 1 unsupported, 2 playable, 3 verified, 0 not tested.
        let deck = |category| {
            let c = controls_from(&[], category);
            (c.deck_playable, c.deck_unsupported)
        };
        assert_eq!([0, 1, 2, 3].map(deck), [(false, false), (false, true), (true, false), (true, false)]);
    }

    use super::*;

    /// Another company's account, and its launcher, as Steam's notices say them.
    #[test]
    fn another_companys_account_and_launcher_are_read_from_steams_notices() {
        let ubisoft =
            also_needs(Some("Ubisoft Connect account (Supports Linking to Steam Account)"), Some("Denuvo Anti-tamper"))
                .unwrap();
        assert_eq!((ubisoft.account.as_str(), ubisoft.launcher.as_deref()), ("Ubisoft", Some("Ubisoft Connect")));
        let ea = also_needs(
            Some("EA Account "),
            Some("EA online activation and EA app software installation and background use required."),
        )
        .unwrap();
        assert_eq!((ea.account.as_str(), ea.launcher.as_deref()), ("EA", Some("EA app")));
        let rockstar = also_needs(Some("Rockstar Games (Supports Linking to Steam Account)"), None).unwrap();
        assert_eq!(rockstar.launcher.as_deref(), Some("Rockstar Games Launcher"));
        let other = also_needs(Some("2K Account"), None).unwrap();
        assert_eq!((other.account.as_str(), other.launcher), ("2K", None));
        assert_eq!(also_needs(None, Some("Denuvo Anti-tamper")), None);
    }

    /// Answers by what an address contains, and with nothing for the rest.
    struct Answers(&'static [(&'static str, &'static str)]);
    impl Http for Answers {
        fn get(&self, url: &str) -> Result<String> {
            let url = url.replace("%22", "\"").replace("%3A", ":").replace("%7D", "}");
            let found = self.0.iter().find(|(part, _)| url.contains(part));
            found.map(|(_, body)| body.to_string()).ok_or(Error::NotFound(url))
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

    fn steam_that_says(answers: &'static [(&'static str, &'static str)]) -> Steam {
        let linux = Platform::preset("linux-x64-debian").unwrap();
        Steam::with_api(Arc::new(Answers(answers)), "https://st/api", &linux, vec![], true)
    }

    #[test]
    fn a_kind_and_a_day_are_read_in_every_language() {
        let steam = steam_that_says(&[(
            "include_release",
            r#"{"response":{"store_items":[{"appid":5,"release":{"steam_release_date":1456506000}}]}}"#,
        )]);
        let german: Details = serde_json::from_str(
            r#"{"name":"Tal","steam_appid":5,"genres":[{"id":"3","description":"Rollenspiel"},{"id":"999","description":"Neu"}],
                "release_date":{"coming_soon":false,"date":"26. Feb. 2016"}}"#,
        )
        .unwrap();
        let words: Vec<&str> = german.genres.iter().map(Genre::in_english).collect();
        assert_eq!(words, ["RPG", "Neu"]);
        assert_eq!(crate::categories::map::steam(words[0]).game, Some("rpg"));
        assert_eq!(steam.came_out(&german, "german"), "2016-02-26");
        // In English the words say it, and nothing more is asked.
        assert_eq!(steam.came_out(&german, "english"), "");
    }

    /// An add-on may be for adults where its game is not.
    #[test]
    fn an_add_on_for_adults_is_marked_so_and_left_out_in_family_mode() {
        let answers = &[
            ("appids=10&", r#"{"10":{"success":true,"data":{"name":"Cafe","steam_appid":10,"dlc":[11,12,13]}}}"#),
            (
                "appids=11&",
                r#"{"11":{"success":true,"data":{"name":"Cafe 18+","steam_appid":11,"content_descriptors":{"ids":[3]}}}}"#,
            ),
            ("appids=12&", r#"{"12":{"success":true,"data":{"name":"Cafe Music","steam_appid":12}}}"#),
            ("appids=13&", r#"{"13":{"success":true,"data":{"name":"Cafe Noir","steam_appid":13}}}"#),
            (
                "include_ratings",
                r#"{"response":{"store_items":[{"appid":13,"game_rating":{"rating":"16","agency":3}}]}}"#,
            ),
        ];
        let steam = steam_that_says(answers);
        let told: Vec<_> = steam.add_ons("10").into_iter().map(|a| (a.name, a.adult, a.min_age)).collect();
        assert_eq!(
            told,
            [
                ("Cafe 18+".to_string(), true, None),
                ("Cafe Music".to_string(), false, None),
                ("Cafe Noir".to_string(), false, Some(16))
            ]
        );
        let listed = |parental: crate::parental::Policy| -> Vec<String> {
            let http: Arc<dyn Http> = Arc::new(Answers(answers));
            let linux = Platform::preset("linux-x64-debian").unwrap();
            let sources: Vec<Arc<dyn Source>> = vec![Arc::new(steam_that_says(answers))];
            let mut catalog = crate::catalog::Catalog::with_sources(linux, http, sources, Default::default());
            catalog.parental = parental;
            catalog.add_ons(&AppId::new(SourceKind::Steam, "10")).into_iter().map(|app| app.name).collect()
        };
        use crate::parental::Policy;
        assert_eq!(listed(Policy::default()).len(), 3);
        let family = Policy { family_mode: true, up_to_age: Some(12), ..Policy::default() };
        assert_eq!(listed(family), ["Cafe Music"]);
    }

    /// One answer says all of a game's add-ons: nothing is asked of each by itself.
    /// [As Steam answered for Cyberpunk 2077's on 2026-12-29, shortened, with one made
    /// up that is to come.]
    #[test]
    fn a_games_add_ons_say_what_they_are_when_they_came_out_and_what_they_cost() {
        let steam = steam_that_says(&[
            (
                "appids=1091500&",
                r#"{"1091500":{"success":true,"data":{"name":"Cyberpunk 2077","steam_appid":1091500,"dlc":[2138330,9,10]}}}"#,
            ),
            (
                "include_release\":true",
                r#"{"response":{"store_items":[
                    {"appid":2138330,"name":"Cyberpunk 2077: Phantom Liberty","type":4,"related_items":{"parent_appid":1091500},
                     "platforms":{"windows":true},
                     "release":{"steam_release_date":1695683076},
                     "assets":{"asset_url_format":"steam/apps/2138330/${FILENAME}?t=1","main_capsule":"ab/capsule_616x353.jpg","header":"cd/header.jpg"},
                     "basic_info":{"short_description":"A spy-thriller\r\nexpansion."},
                     "reviews":{"summary_filtered":{"review_count":23132,"percent_positive":89}},
                     "best_purchase_option":{"formatted_final_price":"$17.99","formatted_original_price":"$29.99","discount_pct":40,"final_price_in_cents":"1799","original_price_in_cents":"2999"}},
                    {"appid":9,"name":"Soon","type":11,"platforms":{"windows":true,"steamos_linux":true},"release":{"steam_release_date":1798704000,"is_coming_soon":true,"coming_soon_display":"date_year"}},
                    {"appid":10,"name":"Sooner","type":4,"release":{"steam_release_date":1798549200,"is_coming_soon":true,"coming_soon_display":"date_full"}}
                ]}}"#,
            ),
        ]);
        let add_ons = steam.add_ons("1091500");
        let [liberty, soon, sooner] = add_ons.as_slice() else { panic!("{add_ons:?}") };
        assert_eq!(liberty.summary, "A spy-thriller expansion.");
        assert_eq!((liberty.released.as_deref(), liberty.to_come), (Some("2023-09-25"), false));
        assert_eq!(liberty.price.as_deref(), Some("$17.99"));
        assert_eq!(liberty.discount, Some(Discount { percent: 40, was: "$29.99".into() }));
        assert_eq!(liberty.rating.map(|rating| rating.count), Some(23_132));
        assert!(
            liberty.icon_url.as_deref().is_some_and(|url| url.contains("capsule_616x353")),
            "{:?}",
            liberty.icon_url
        );
        assert!(liberty.through_proton && !soon.through_proton, "as its game: for Windows alone, or for Linux too");
        let of = liberty.adds_to.as_ref().map(|to| (to.id.to_string(), to.name.as_str()));
        assert_eq!(of, Some(("steam:1091500".to_string(), "Cyberpunk 2077")));
        // A year is not a day: only that it is to come is said.
        assert_eq!((soon.released.as_deref(), soon.to_come, soon.beside), (None, true, Some(Beside::Soundtrack)));
        assert_eq!((sooner.released.as_deref(), sooner.to_come), (Some("2026-12-29"), true));
    }

    /// Steam's search finds a game's soundtrack by its name and not the game. [It did for
    /// "blood and wine" on 2026-12-29.]
    #[test]
    fn a_search_that_finds_an_add_on_has_its_game_before_it() {
        let steam = steam_that_says(&[
            (
                "storesearch",
                r#"{"total":3,"items":[
                    {"id":7,"type":"app","name":"Wine Maker","platforms":{"windows":true}},
                    {"id":21,"type":"app","name":"Blood and Wine Soundtrack","platforms":{"windows":true}},
                    {"id":22,"type":"app","name":"Blood and Wine","platforms":{"windows":true}}]}"#,
            ),
            (
                "\"appid\":7}",
                r#"{"response":{"store_items":[{"appid":7,"name":"Wine Maker","type":0},
                    {"appid":21,"name":"Blood and Wine Soundtrack","type":11,"related_items":{"parent_appid":20}},
                    {"appid":22,"name":"Blood and Wine","type":4,"related_items":{"parent_appid":20}}]}}"#,
            ),
            (
                "\"appid\":20}",
                r#"{"response":{"store_items":[{"appid":20,"name":"The Hunt","type":0,"platforms":{"windows":true},
                    "basic_info":{"short_description":"Hunt monsters."}}]}}"#,
            ),
        ]);
        let found = steam.search("blood and wine", 10).unwrap();
        let named: Vec<(&str, Option<&str>)> =
            found.iter().map(|app| (app.name.as_str(), app.adds_to.as_ref().map(|to| to.name.as_str()))).collect();
        assert_eq!(
            named,
            [
                ("Wine Maker", None),
                ("The Hunt", None),
                ("Blood and Wine Soundtrack", Some("The Hunt")),
                ("Blood and Wine", Some("The Hunt")),
            ]
        );
        assert_eq!(found[1].summary, "Hunt monsters.");
        // The game is one more than was asked for, and pushes nothing off the list.
        let http: Arc<dyn Http> = Arc::new(Answers(&[]));
        let linux = Platform::preset("linux-x64-debian").unwrap();
        let mut catalog = crate::catalog::Catalog::with_sources(linux, http, vec![Arc::new(steam)], Default::default());
        catalog.check_limit = 3;
        let mut listed: Vec<String> = catalog.search("blood and wine").apps.into_iter().map(|app| app.name).collect();
        listed.sort();
        assert_eq!(listed, ["Blood and Wine", "Blood and Wine Soundtrack", "The Hunt", "Wine Maker"]);
    }

    /// No price in a search says nothing by itself: a game that is not out has none.
    #[test]
    fn a_hit_without_a_price_is_free_only_where_steam_says_so() {
        let steam = steam_that_says(&[
            (
                "storesearch",
                r#"{"total":3,"items":[
                    {"type":"app","name":"Soon","id":1,"platforms":{"windows":true}},
                    {"type":"app","name":"Gratis","id":2,"platforms":{"windows":true}},
                    {"type":"app","name":"Unknown","id":3,"platforms":{"windows":true}}]}"#,
            ),
            (
                "include_ratings",
                r#"{"response":{"store_items":[{"appid":1,"is_free":false,"platforms":{"steam_deck_compat_category":3}},{"appid":2,"is_free":true}]}}"#,
            ),
        ]);
        let hits = steam.search("game", 5).unwrap();
        let prices: Vec<Option<&str>> = hits.iter().map(|hit| hit.price.as_deref()).collect();
        assert_eq!(prices, [None, Some("Free"), None]);
        assert!(hits[0].controls.gamepad || hits[0].controls.partly, "what Valve's test says is kept: {:?}", hits[0]);
    }

    /// A game Steam files under "Steam Cloud" keeps its saves there; one it does not,
    /// is not said to. (Hades' categories, as appdetails gave them on 2026-12-14.)
    #[test]
    fn steam_cloud_is_read_from_its_categories() {
        let hades: Details = serde_json::from_str(
            r#"{"name":"Hades","steam_appid":1145360,"categories":[{"id":2,"description":"Single-player"},{"id":23,"description":"Steam Cloud"},{"id":28,"description":"Full controller support"}]}"#,
        )
        .unwrap();
        assert!(cloud_saved(&hades));
        let other: Details =
            serde_json::from_str(r#"{"name":"Other","steam_appid":1,"categories":[{"id":2}]}"#).unwrap();
        assert!(!cloud_saved(&other));
    }

    /// Which of a game's lists is meant, as real pages have them: on Linux its own where it
    /// has a Linux version, else Windows', and on a Mac nothing where it has none for it.
    #[test]
    fn a_games_needs_are_those_of_the_version_that_would_run_here() {
        let samples = include_str!("../../tests/fixtures/steam_requirements.json");
        let samples: std::collections::HashMap<String, Details> = serde_json::from_str(samples).unwrap();
        let of = |app: &str, os: Os| needs_of(&samples[app], os).map(|needs| needs.of);
        let (cyberpunk, portal) = ("1091500", "620");
        assert_eq!(of(cyberpunk, Os::Linux), Some(Os::Windows), "through Proton");
        assert_eq!(of(cyberpunk, Os::MacOs), Some(Os::MacOs));
        assert_eq!(of(portal, Os::Linux), Some(Os::Linux));
        assert_eq!(of(portal, Os::Windows), Some(Os::Windows));
        assert_eq!(of(portal, Os::MacOs), None, "its page lists needs for a Mac version that is no longer there");
        assert_eq!(of(cyberpunk, Os::Android), Some(Os::Windows), "read on a phone");
    }

    /// The marks come with the page. The needs are asked for in English, which is the
    /// language their lines are told by, whatever the person reads.
    #[test]
    fn a_pages_marks_and_needs_are_read_from_steams_answer() {
        const ANSWER: &str = r#"{"10":{"success":true,"data":{"name":"Harbor","steam_appid":10,
            "categories":[{"id":61,"description":"HDR"},{"id":23},{"id":56},{"id":55},{"id":64}],
            "platforms":{"windows":true},"pc_requirements":{"minimum":"<li><strong>Memory:</strong> 8 GB RAM</li>"}}}}"#;
        let steam = steam_that_says(&[("l=english", ANSWER)]);
        let http: Arc<dyn Http> = Arc::new(Answers(&[("l=english", ANSWER)]));
        let sources: Vec<Arc<dyn Source>> = vec![Arc::new(steam)];
        let linux = Platform::preset("linux-x64-debian").unwrap();
        let catalog = crate::catalog::Catalog::with_sources(linux, http, sources, Default::default());
        let id = AppId::new(SourceKind::Steam, "10");
        use crate::marks::Mark;
        assert_eq!(catalog.details(&id).unwrap().marks, [Mark::TextSize, Mark::DualShock, Mark::Hdr]);
        assert_eq!(catalog.needs(&id).unwrap().minimum.memory, Some(8 << 30));
        assert_eq!(catalog.needs(&AppId::new(SourceKind::Steam, "10&l=german")), None);
    }

    #[test]
    fn a_games_size_is_the_space_its_requirements_ask_for() {
        // As Steam wrote Portal 2's, the Linux version's on a page that has one.
        let details = |pc: &str, linux: serde_json::Value| -> Details {
            serde_json::from_value(serde_json::json!({
                "name": "Game", "steam_appid": 620,
                "pc_requirements": { "minimum": pc },
                "linux_requirements": linux,
            }))
            .unwrap()
        };
        let line = |storage: &str| {
            format!("<ul><li><strong>DirectX:</strong> Version 9.0c<br></li><li><strong>{storage}</strong> 8 GB available space<br></li></ul>")
        };
        assert_eq!(space_asked(&details(&line("Storage:"), serde_json::json!([]))), Some(8_000_000_000));
        assert_eq!(space_asked(&details(&line("Hard Drive:"), serde_json::json!([]))), Some(8_000_000_000));
        let linux = serde_json::json!({ "minimum": "<li><strong>Storage:</strong> 500 MB available space<br></li>" });
        assert_eq!(space_asked(&details(&line("Storage:"), linux)), Some(500_000_000));
        assert_eq!(space_asked(&details("<li>Nothing about disks</li>", serde_json::json!([]))), None);
    }

    #[test]
    fn a_page_of_steams_search_gives_each_games_number_name_systems_picture_and_tags() {
        let html = r#"<a href="x" data-ds-appid="281990" data-ds-tagids="[9,1676,1685]" class="search_result_row">
            <div class="search_capsule"><img src="https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/281990/capsule_231x87.jpg?t=1" ></div>
            <span class="title">Stellaris &amp; more</span><span class="platform_img win"></span><span class="platform_img linux"></span></a>
            <a href="y" data-ds-appid="1,2" data-ds-tagids="[9]"><span class="title">A bundle</span></a>
            <a href="z" data-ds-appid="730" data-ds-tagids="[1663,1774,3859,9]"><span class="title">Counter-Strike 2</span><span class="platform_img win"></span></a>"#;
        let found = listed_in(html);
        assert_eq!(found.len(), 2, "the bundle is left out");
        let (id, name, on, picture, tags) = &found[0];
        assert_eq!((*id, name.as_str(), on.windows, on.mac, on.linux), (281990, "Stellaris & more", true, false, true));
        assert_eq!(
            picture.as_deref(),
            Some("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/281990/capsule_231x87.jpg?t=1"),
            "on the host Crumpet Market takes Steam's pictures from"
        );
        assert_eq!(tags, &[9, 1676, 1685]);
        assert_eq!(found[1].4.iter().position(|t| *t == 9), Some(3), "Strategy, but far down");
        // Steam's other picture hosts are its own too; another site's is not.
        for (url, kept) in [
            ("https://cdn.cloudflare.steamstatic.com/steam/apps/1/capsule.jpg", true),
            ("https://shared.akamai.steamstatic.com/a.jpg", true),
            ("https://steamstatic.com.example.org/a.jpg", false),
            ("https://evil.example/x.steamstatic.com/a.jpg", false),
            ("https://user@x.steamstatic.com/a.jpg", false),
            ("http://cdn.akamai.steamstatic.com/a.jpg", false),
            ("https://cdn.akamai.steamstatic.com", false),
        ] {
            assert_eq!(own_picture(Some(url.into())).is_some(), kept, "{url}");
        }
        assert_eq!(tag_of_kind("strategy"), Some(9));
        assert_eq!(tag_of_kind("launchers"), None, "not a kind Steam tags");
    }

    /// Each review leads to its own page on Steam, long or short; only a long one
    /// is cut, and says so.
    #[test]
    fn a_review_leads_to_its_own_page_on_steam() {
        struct Reviews;
        impl Http for Reviews {
            fn get(&self, url: &str) -> Result<String> {
                if !url.contains("/ajaxappreviews/620?") {
                    return Err(Error::NotFound(url.to_string()));
                }
                // Every copy's reviews, the most helpful of the last year (a free
                // game's copies are not bought).
                assert!(url.contains("&purchase_type=all") && url.contains("&day_range=365"), "{url}");
                let long = "A long one. ".repeat(100);
                Ok(format!(
                    r#"{{"reviews":[
                        {{"review":"Short and good","voted_up":true,"timestamp_created":1700000000,"author":{{"steamid":"76561198000000001","playtime_forever":600}}}},
                        {{"review":"{long}","voted_up":false,"timestamp_created":1700000000,"author":{{"steamid":"76561198000000002","playtime_forever":60}}}},
                        {{"review":"By nobody known","voted_up":true,"timestamp_created":1700000000,"author":{{"steamid":"../x"}}}}]}}"#
                ))
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let reviews = Steam::new(Arc::new(Reviews), &linux).reviews("620");
        assert_eq!(reviews.len(), 3);
        assert_eq!(reviews[0].link, "https://steamcommunity.com/profiles/76561198000000001/recommended/620/");
        assert!(!reviews[0].cut && reviews[0].text == "Short and good");
        assert_eq!(reviews[1].link, "https://steamcommunity.com/profiles/76561198000000002/recommended/620/");
        assert!(reviews[1].cut && reviews[1].text.chars().count() < 1200);
        // An account that is not a number makes no address.
        assert!(reviews[2].link.is_empty() && !reviews[2].cut);
        // Each says which language it is in: the one that was asked for.
        assert!(reviews.iter().all(|r| r.language == "en"));
        // A language Steam has no reviews in is not asked for.
        let steam = Steam::new(Arc::new(Reviews), &linux);
        assert!(steam.reviews_spoken("620", "hi").is_empty());
        // Someone who reads Hindi gets the English ones.
        assert_eq!(steam.reviews_in("620", "hi").len(), 3);
    }

    #[test]
    fn a_games_page_learns_how_it_is_liked_lately_who_plays_and_when_its_price_ends() {
        struct Asked;
        impl Http for Asked {
            fn get(&self, url: &str) -> Result<String> {
                Ok(if url.contains("/GetNumberOfCurrentPlayers/v1/?appid=620") {
                    r#"{"response":{"player_count":1607,"result":1}}"#
                } else if url.contains("/appreviewhistogram/620") {
                    r#"{"success":1,"results":{"recent":[{"date":1,"recommendations_up":30,"recommendations_down":2},
                        {"date":2,"recommendations_up":15,"recommendations_down":3}]}}"#
                } else if url.contains("/GetItems/v1") {
                    r#"{"response":{"store_items":[{"appid":620,
                        "categories":{"supported_player_categoryids":[2,1,9,39]},
                        "release":{"steam_release_date":1303186800},
                        "best_purchase_option":{"active_discounts":[{"discount_end_date":1799085600}]},
                        "supported_languages":[{"elanguage":0,"supported":true,"full_audio":true},
                            {"elanguage":22,"supported":true,"full_audio":false}]}]}}"#
                } else if url.contains("/ajaxappreviews/620") && url.contains("&review_type=negative") {
                    r#"{"reviews":[{"review":"Not for me","voted_up":false}]}"#
                } else {
                    return Err(Error::NotFound(url.to_string()));
                }
                .to_string())
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        use crate::standing::Translated;
        let steam = Steam::new(Arc::new(Asked), &Platform::preset("linux-x64-arch").unwrap());
        let standing = steam.standing("620", "pt");
        assert_eq!(standing.playing, Some(1607));
        let lately = standing.lately.unwrap();
        assert_eq!(((lately.stars * 20.0).round(), lately.count), (90.0, 50));
        assert!(standing.players.alone && standing.players.together && standing.players.same_screen);
        assert_eq!((standing.released.as_str(), standing.sale_ends), ("2011-04-19", Some(1_799_085_600)));
        assert_eq!(standing.language, Some(Translated::Written));
        assert_eq!(steam.standing("620", "en").language, Some(Translated::Spoken));
        assert_eq!(steam.standing("620", "ar").language, Some(Translated::No));
        assert_eq!(steam.reviews_against("620", "en")[0].likes_it(), Some(false));
        // Nothing answers for this one: nothing is said.
        assert_eq!(steam.standing("../x", "en"), Default::default());
    }

    #[test]
    fn steams_front_page_gives_its_sale_and_its_new_games_that_run_here() {
        struct Front;
        impl Http for Front {
            fn get(&self, url: &str) -> Result<String> {
                let item = |id: u64, name: &str, kind: u8, usual: u64, now: u64, linux: bool| {
                    format!(
                        r#"{{"id":{id},"type":{kind},"name":"{name}","discounted":{},"discount_percent":0,"original_price":{usual},"final_price":{now},"currency":"USD","windows_available":true,"mac_available":false,"linux_available":{linux},"header_image":"https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{id}/header.jpg"}}"#,
                        now < usual
                    )
                };
                if url.contains("featuredcategories") {
                    return Ok(format!(
                        r#"{{"specials":{{"id":"cat_specials","name":"Specials","items":[{},{}]}},
                            "new_releases":{{"id":"cat_newreleases","name":"New Releases","items":[{},{},{},{}]}},
                            "top_sellers":{{"items":[]}},"genres":{{"items":[]}}}}"#,
                        item(10, "Sale Game", 0, 1999, 999, true),
                        item(11, "Full Price", 0, 1999, 1999, true),
                        item(20, "Brand New", 0, 5999, 5999, true),
                        item(21, "New And Cheaper", 0, 499, 399, true),
                        item(22, "A Bundle", 2, 9406, 7655, true),
                        item(23, "Free New", 0, 0, 0, true),
                    ));
                }
                Err(Error::NotFound(url.to_string()))
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let steam = Steam::with_api(Arc::new(Front), STEAM_API, &linux, Vec::new(), false);
        let lists = steam.collections(10);
        let names = |title: &str| -> Vec<String> {
            lists
                .iter()
                .find(|(t, _)| t == title)
                .map(|(_, apps)| apps.iter().map(|a| a.name.clone()).collect())
                .unwrap_or_default()
        };
        assert_eq!(names("On sale"), ["Sale Game"], "only what is cheaper than usual");
        assert_eq!(names("New on Steam"), ["Brand New", "New And Cheaper", "Free New"], "games, not a bundle");
        let new = &lists[1].1;
        assert_eq!(new[0].price.as_deref(), Some("$59.99"));
        assert!(new[0].discount.is_none() && new[1].discount.is_some(), "a new game on sale says so");
        assert_eq!(new[2].price.as_deref(), Some("Free"));
        assert_eq!(new[0].id.to_string(), "steam:20");
    }

    /// As Steam answered on 2026-12-29 for "The Holiday Express", an add-on given away, and
    /// "Train Simulator Classic", a game that could be played for a while; the names made up.
    #[test]
    fn what_steam_gives_away_to_keep_is_told_from_what_is_only_cheaper() {
        struct Given;
        impl Http for Given {
            fn get(&self, url: &str) -> Result<String> {
                if !url.contains("/IStoreQueryService/Query/v1?input_json=") {
                    return Err(Error::NotFound(url.to_string()));
                }
                assert!(crate::demo::url_decode(url).contains(r#""country_code":"CA""#));
                let item = |id: u64, name: &str, kind: u8, on: &str, now: u64, ends: &str| {
                    format!(
                        r#"{{"item_type":0,"id":{id},"appid":{id},"name":"{name}","type":{kind},"is_free":true,"is_free_temporarily":true,
                        "platforms":{{"{on}":true,"vr_support":{{}}}},
                        "best_purchase_option":{{"final_price_in_cents":"{now}","original_price_in_cents":"699","formatted_original_price":"CDN$ 6.99","discount_pct":100{ends}}}}}"#
                    )
                };
                let keep = r#","is_free_to_keep":true,"free_to_keep_ends":1799085600"#;
                let cut = r#","active_discounts":[{"discount_amount":"699","discount_end_date":1799085700}]"#;
                Ok(format!(
                    r#"{{"response":{{"metadata":{{}},"store_items":[{},{},{},{},{},{{"id":6,"appid":6,"name":"Never Sold","type":0}}]}}}}"#,
                    item(1, "Kept", 0, "windows", 0, keep),
                    item(2, "An Add-on", 4, "windows", 0, keep),
                    item(3, "For A Weekend", 0, "windows", 599, cut),
                    item(4, "All Off", 0, "steamos_linux", 0, cut),
                    item(5, "Mac Only", 0, "mac", 0, keep),
                ))
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let steam = Steam::with_api(Arc::new(Given), STEAM_API, &linux, Vec::new(), false).in_country("ca");
        let given = steam.giveaways(10);
        let said: Vec<(&str, Option<u64>)> = given.iter().map(|one| (one.app.name.as_str(), one.until)).collect();
        assert_eq!(said, [("Kept", Some(1_799_085_600)), ("All Off", Some(1_799_085_700))]);
        let app = &given[0].app;
        assert_eq!((app.id.to_string().as_str(), app.price.as_deref()), ("steam:1", Some("Free")));
        assert_eq!(app.discount, Some(Discount { percent: 100, was: "CDN$ 6.99".to_string() }));
    }

    #[test]
    fn a_games_picture_is_at_the_address_steam_gives_for_it() {
        // As Steam answered for Hades II and Half-Life on 2026-12-11, shortened.
        let folders: Assets = serde_json::from_str(
            r#"{"asset_url_format":"steam/apps/1145350/${FILENAME}?t=1779901265",
                "main_capsule":"65e1c51cf2950d70209d63e288d1c5ba3f86044b/capsule_616x353.jpg",
                "small_capsule":"10c9138570a8d7ac9144f601ab0f2ccbc820337e/capsule_231x87.jpg",
                "header":"91ac334a2c137d08968ccc0bc474a02579602100/header.jpg","community_icon":"621d"}"#,
        )
        .unwrap();
        assert_eq!(
            folders.art().as_deref(),
            Some("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/1145350/65e1c51cf2950d70209d63e288d1c5ba3f86044b/capsule_616x353.jpg?t=1779901265")
        );
        // Without a capsule, its header; and nothing made of an answer that would
        // lead the address somewhere else.
        let plain: Assets =
            serde_json::from_str(r#"{"asset_url_format":"steam/apps/70/${FILENAME}?t=1","header":"header.jpg"}"#)
                .unwrap();
        assert!(plain.art().unwrap().ends_with("/steam/apps/70/header.jpg?t=1"));
        for (format, file) in [
            ("steam/apps/70/${FILENAME}", "../../x.jpg"),
            ("@evil.example/${FILENAME}", "a.jpg"),
            ("steam/apps/70/", "a.jpg"),
        ] {
            let odd = Assets { asset_url_format: format.into(), main_capsule: file.into(), ..Assets::default() };
            assert_eq!(odd.art(), None, "{format} {file}");
        }
        assert_eq!(Assets::default().art(), None);
        // A list shows the picture Steam named over the smaller one it came with.
        let rated = std::collections::HashMap::from([(9, Rated { art: folders.art(), ..Rated::default() })]);
        let given = Some(
            "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/9/x/capsule_231x87.jpg".to_string(),
        );
        assert!(art_or(&rated, 9, given.clone()).unwrap().contains("capsule_616x353"));
        assert_eq!(art_or(&rated, 8, given.clone()), given);
    }

    /// A game's page artwork is where Steam says, not where its number suggests; and
    /// what Steam does not name is not made up.
    #[test]
    fn a_pages_artwork_is_at_the_addresses_steam_gives() {
        struct Named;
        impl Http for Named {
            fn get(&self, url: &str) -> Result<String> {
                // As Steam answers, shortened; the folders' names are made up.
                if url.contains("GetItems") && url.contains("include_assets") && url.contains("%3A10%7D") {
                    return Ok(r#"{"response":{"store_items":[{"appid":10,"assets":{
                        "asset_url_format":"steam/apps/10/${FILENAME}?t=5","library_hero":"aa/library_hero.jpg",
                        "library_hero_2x":"bb/library_hero_2x.jpg","library_capsule":"cc/library_capsule.jpg",
                        "library_capsule_2x":"dd/library_capsule_2x.jpg"}}]}}"#
                        .into());
                }
                if url.contains("%3A20%7D") {
                    return Ok(r#"{"response":{"store_items":[{"appid":20,"assets":{
                        "asset_url_format":"steam/apps/20/${FILENAME}?t=5","library_hero":"aa/library_hero.jpg",
                        "library_capsule":"cc/library_capsule.jpg"}}]}}"#
                        .into());
                }
                Err(Error::NotFound(url.to_string()))
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let steam = Steam::with_api(Arc::new(Named), STEAM_API, &linux, Vec::new(), false);
        let at = |rest: &str| Some(format!("{PICTURES}/steam/apps/{rest}"));
        let art = steam.page_art("10");
        assert_eq!(art.hero, at("10/aa/library_hero.jpg?t=5"));
        assert_eq!(art.hero_large, at("10/bb/library_hero_2x.jpg?t=5"));
        assert_eq!(art.poster, at("10/dd/library_capsule_2x.jpg?t=5"));
        let art = steam.page_art("20");
        assert_eq!(art.hero_large, None, "Steam names no larger one");
        assert_eq!(art.poster, at("20/cc/library_capsule.jpg?t=5"));
        // Steam not to be asked: the plain addresses, which older games still have.
        assert_eq!(steam.page_art("30").hero, at("30/library_hero.jpg"));
        assert_eq!(steam.page_art("../30"), crate::model::Art::default());
    }

    #[test]
    fn a_list_of_names_and_prices_is_filled_from_steams_batch() {
        struct Batch;
        impl Http for Batch {
            fn get(&self, url: &str) -> Result<String> {
                if !url.contains("GetItems")
                    || !url.contains("include_reviews")
                    || !url.contains("include_all_purchase_options")
                {
                    return Err(Error::NotFound(url.to_string()));
                }
                // As Steam answered on 2026-12-12, shortened.
                Ok(r#"{"response":{"store_items":[
                    {"appid":892970,"is_free":false,
                     "basic_info":{"short_description":"A collaborative exploration\n\nand survival game for 1-10 players.","developers":[{"name":"Iron Gate AB"}]},
                     "reviews":{"summary_filtered":{"review_count":503915,"percent_positive":93,"review_score":8}},
                     "best_purchase_option":{"formatted_final_price":"$9.99","formatted_original_price":"$19.99","discount_pct":50,"final_price_in_cents":"999","original_price_in_cents":"1999"}},
                    {"appid":4,"basic_info":{"developers":[{"name":"Kattwinkel IT &amp; Games"}]},
                     "reviews":{"summary_filtered":{"review_count":0,"percent_positive":0,"review_score":0}},
                     "best_purchase_option":{"formatted_final_price":"$2.99","final_price_in_cents":"299"}},
                    {"appid":730,"is_free":true}]}}"#
                    .to_string())
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let steam = Steam::with_api(Arc::new(Batch), STEAM_API, &linux, Vec::new(), false);
        let rated = steam.rated_among(&[892970, 4, 730]);
        let filled = |id: u64| {
            let mut app = AppSummary::new(AppId::new(SourceKind::Steam, id.to_string()), "Listed");
            Steam::mark_rated(&mut app, id, &rated);
            app
        };
        let valheim = filled(892970);
        assert_eq!(valheim.author, "Iron Gate AB");
        assert_eq!(valheim.summary, "A collaborative exploration and survival game for 1-10 players.");
        assert_eq!(valheim.rating.as_ref().map(|r| (r.count, (r.stars * 100.0).round() as u32)), Some((503915, 465)));
        assert_eq!(valheim.price.as_deref(), Some("$9.99"));
        assert_eq!(valheim.discount, Some(Discount { percent: 50, was: "$19.99".into() }));
        let new = filled(4);
        assert_eq!(new.author, "Kattwinkel IT & Games", "its entities read");
        assert_eq!((new.rating, new.discount), (None, None), "no reviews yet is no rating, not none in five");
        assert_eq!(filled(730).price.as_deref(), Some("Free"));
        // What the list said itself stands.
        let mut listed = AppSummary::new(AppId::new(SourceKind::Steam, "892970"), "Valheim");
        listed.price = Some("£7.49".into());
        Steam::mark_rated(&mut listed, 892970, &rated);
        assert_eq!((listed.price.as_deref(), listed.discount), (Some("£7.49"), None));

        // A game known from the library alone: what players think of it is noted from the
        // answer that says how it is played, and one nobody reviewed has nothing noted.
        let id = |key: &str| AppId::new(SourceKind::Steam, key);
        assert_eq!(steam.note_controls(&["892970".into(), "4".into()]), 1);
        let noted = crate::merge::rating_noted(&id("892970")).unwrap();
        assert_eq!((noted.count, noted.stars), (503_915, valheim.rating.unwrap().stars));
        assert_eq!(crate::merge::rating_noted(&id("4")), None);
    }

    #[test]
    fn what_a_search_finds_beside_the_games_is_told_apart() {
        struct Shop(bool);
        impl Http for Shop {
            fn get(&self, url: &str) -> Result<String> {
                if url.contains("/storesearch/") {
                    // Steam calls each of them "app" here.
                    let names = ["Moss", "Moss Soundtrack", "Moss Demo", "Moss: The Bog", "Moss Studio", "Moss Remade"];
                    let items: Vec<String> = (1..)
                        .zip(names)
                        .map(|(id, name)| {
                            format!(r#"{{"type":"app","id":{id},"name":"{name}","platforms":{{"linux":true}}}}"#)
                        })
                        .collect();
                    return Ok(format!(r#"{{"items":[{}]}}"#, items.join(",")));
                }
                if url.contains("GetItems") && self.0 {
                    return Ok(r#"{"response":{"store_items":[{"appid":1,"type":0},{"appid":2,"type":11},
                        {"appid":3,"type":1},{"appid":4,"type":4},{"appid":5,"type":6},{"appid":6}]}}"#
                        .to_string());
                }
                Err(Error::NotFound(url.to_string()))
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let found = |says: bool| {
            let steam = Steam::with_api(Arc::new(Shop(says)), STEAM_API, &linux, Vec::new(), false);
            steam.search("moss", 10).unwrap().into_iter().map(|app| app.beside).collect::<Vec<_>>()
        };
        use Beside::*;
        assert_eq!(found(true), [None, Some(Soundtrack), Some(Demo), Some(AddOn), Some(Program), None]);
        // Without that answer nothing is said of any, and all are still found.
        assert_eq!(found(false), [None; 6]);
        assert_eq!(["game", "mod", ""].map(beside_named), [None; 3]);
        assert_eq!(["music", "dlc"].map(beside_named), [Some(Soundtrack), Some(AddOn)]);
    }

    #[test]
    fn a_games_age_is_its_rating_in_the_persons_country() {
        struct Ratings;
        impl Http for Ratings {
            fn get(&self, url: &str) -> Result<String> {
                // As Steam answered for the UK and the US, shortened.
                let uk = url.contains("%22GB%22");
                if !url.contains("GetItems") || !url.contains("include_ratings") || url.contains("%22XX%22") {
                    return Err(Error::NotFound(url.to_string()));
                }
                if url.contains("%22DE%22") {
                    return Ok(r#"{"response":{"store_items":[{"appid":1145360,"game_rating":{"rating":"12","agency":4,"required_age":"0"}}]}}"#.to_string());
                }
                Ok(if uk {
                    r#"{"response":{"store_items":[
                        {"appid":1174180,"content_descriptorids":[5],"game_rating":{"rating":"18","agency":2,"required_age":0}},
                        {"appid":413150,"game_rating":{"rating":"12","agency":2,"required_age":0}},
                        {"appid":1145360},
                        {"appid":99,"content_descriptorids":[3,4]}]}}"#
                } else {
                    r#"{"response":{"store_items":[
                        {"appid":1174180,"content_descriptorids":[5],"game_rating":{"rating":"m","agency":1,"required_age":17}},
                        {"appid":413150,"game_rating":{"rating":"e10","agency":1,"required_age":0}}]}}"#
                }
                .to_string())
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let mut steam = Steam::with_api(Arc::new(Ratings), STEAM_API, &linux, Vec::new(), false);
        steam.country = "gb".to_string();
        let uk = steam.rated_among(&[1174180, 413150, 1145360, 99]);
        assert_eq!(uk[&1174180].age, Some(18));
        assert_eq!(uk[&413150].age, Some(12));
        assert_eq!(uk[&1145360].age, None, "no rating given");
        assert!(uk[&99].adult && !uk[&413150].adult);
        steam.country = "US".to_string();
        let us = steam.rated_among(&[1174180, 413150]);
        assert_eq!((us[&1174180].age, us[&413150].age), (Some(17), Some(10)), "the ESRB's M and E10+");
        // Where Family mode goes by age: a game its own country does not rate is asked
        // about in Germany, and when Steam does not answer at all, nothing is waved through.
        steam.ages_matter.store(true, std::sync::atomic::Ordering::Relaxed);
        steam.country = "gb".to_string();
        assert_eq!(steam.rated_among(&[1174180, 413150, 1145360, 99])[&1145360].age, Some(12), "Germany's USK 12");
        steam.country = "xx".to_string();
        assert_eq!(steam.rated_among(&[5])[&5].age, Some(18), "no answer: taken to be for adults");
        // Nor when it is not known who is answered.
        steam.ages_matter.store(false, std::sync::atomic::Ordering::Relaxed);
        assert!(steam.rated_among(&[5]).is_empty());
        steam.for_anybody.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(steam.rated_among(&[5])[&5].adult);
    }

    #[test]
    fn many_names_are_asked_for_at_once() {
        struct Names;
        impl Http for Names {
            fn get(&self, url: &str) -> Result<String> {
                if !url.contains("GetItems") || !url.contains("include_basic_info") {
                    return Err(Error::NotFound(url.to_string()));
                }
                // As Steam answered for Portal 2 and Team Fortress 2, shortened; and
                // with one it did not ask about, and one with no name.
                Ok(r#"{"response":{"store_items":[{"appid":620,"name":"Portal 2"},{"appid":440,"name":"Team Fortress 2"},
                    {"appid":1,"name":"Not asked"},{"appid":10,"success":2}]}}"#
                    .to_string())
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let steam = Steam::with_api(Arc::new(Names), STEAM_API, &linux, Vec::new(), false);
        let asked: Vec<String> = ["620", "440", "10", "not a number"].map(String::from).to_vec();
        assert_eq!(
            steam.names(&asked),
            [("620", "Portal 2"), ("440", "Team Fortress 2"), ("10", "")]
                .map(|(key, name)| (key.to_string(), name.to_string())),
            "one it answered about without a name is said to have none; what is no number is not asked about"
        );
    }

    #[test]
    fn an_answer_for_anybody_is_the_same_whether_steam_is_here_or_not() {
        const PAGE: &[(&str, &str)] = &[(
            "appdetails", // (not shown)
            r#"{"620":{"success":true,"data":{"type":"game","name":"A game","steam_appid":620,
                "platforms":{"windows":true,"linux":true}}}}"#,
        )];
        let told = |present: bool, for_anybody: bool| {
            let linux = Platform::preset("linux-x64-debian").unwrap();
            let steam = Steam::with_api(Arc::new(Answers(PAGE)), "https://st/api", &linux, vec![], present)
                .answering(Arc::new(for_anybody.into()));
            let files = steam.releases("620").unwrap().remove(0).assets;
            let files: Vec<String> = files.into_iter().map(|file| file.name).collect();
            (files, steam.summary("620").unwrap().warning)
        };
        assert_ne!(told(true, false), told(false, false));
        assert_eq!(told(true, true), told(false, true));
        assert_eq!(told(true, true).1, None, "and nothing says that it is missing");
    }

    #[test]
    fn on_an_arm_computer_a_game_runs_only_through_a_steam_installed_there() {
        struct Nowhere;
        impl Http for Nowhere {
            fn get(&self, url: &str) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let arm = Platform::preset("linux-arm64-debian").unwrap();
        let both = Platforms { windows: true, mac: false, linux: true };
        let without = Steam::with_api(Arc::new(Nowhere), STEAM_API, &arm, Vec::new(), false);
        assert_eq!(without.runs_here(&both), None, "its games are built for x86: none is offered");
        let with = Steam::with_api(Arc::new(Nowhere), STEAM_API, &arm, Vec::new(), true);
        assert_eq!(with.runs_here(&both), Some(true), "Steam on the machine runs them");
        let x86 = Platform::preset("linux-x64-arch").unwrap();
        let usual = Steam::with_api(Arc::new(Nowhere), STEAM_API, &x86, Vec::new(), false);
        assert_eq!(
            usual.runs_here(&Platforms { windows: true, mac: false, linux: false }),
            Some(false),
            "through Proton"
        );
    }

    #[test]
    fn a_search_answer_with_a_number_where_text_was_expected_is_still_read() {
        let found: Found = serde_json::from_str(
            r#"{"total":2,"items":[
              {"type":"app","name":"A","id":1,"metascore":"86","platforms":{"windows":true}},
              {"type":"sub","name":"B","id":2,"metascore":0,"platforms":{"windows":true}}]}"#,
        )
        .unwrap();
        let scores: Vec<Option<String>> = found.items.into_iter().map(|hit| hit.metascore).collect();
        assert_eq!(scores, [Some("86".to_string()), Some("0".to_string())]);
    }

    #[test]
    fn what_players_think_is_read_from_steams_search_page() {
        let page = r#"<a href="https://store.steampowered.com/app/1091500/" data-ds-appid="1091500" class="search_result_row">
            <span class="title">Cyberpunk 2077</span>
            <span class="search_review_summary positive" data-tooltip-html="Very Positive&lt;br&gt;89% of the 405,495 user reviews for this game are positive."></span></a>
          <a data-ds-appid="3014650" class="search_result_row"><span class="title">Not reviewed yet</span></a>
          <a data-ds-appid="447530" class="search_result_row"><span class="title">99% of the fun</span>
            <span data-tooltip-html="Overwhelmingly Positive&lt;br&gt;96% of the 12,115 user reviews"></span></a>
          <a data-ds-appid="1,2" class="search_result_row"><span data-tooltip-html="50% of the 10 user reviews"></span></a>"#;
        let thought = reviewed(page);
        assert_eq!(thought.get(&1091500), Some(&(89, 405_495)));
        assert_eq!(thought.get(&3014650), None);
        // A title that happens to read like the sentence gives no count, and is not one.
        assert_eq!(thought.get(&447530), None);
        assert_eq!(thought.len(), 1, "a bundle of several numbers is not a game");
    }

    #[test]
    fn a_long_review_is_cut_where_a_sentence_ends() {
        let long = format!("{} The end is far off. {}", "Good game.".repeat(60), "word ".repeat(40));
        let cut = opening(&long);
        assert!(cut.ends_with(". …"), "{cut}");
        assert!(cut.chars().count() <= 702);
        // Without a sentence to end on, it ends between two words.
        let cut = opening(&"word ".repeat(300));
        assert!(cut.ends_with("word …"), "{cut}");
    }

    #[test]
    fn library_folders_on_other_drives_are_read() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"/home/me/.local/share/Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Games\"\n\t}\n}\n";
        assert_eq!(
            other_libraries(vdf),
            [PathBuf::from("/home/me/.local/share/Steam/steamapps"), PathBuf::from("D:\\Games").join("steamapps")]
        );
        assert!(other_libraries("").is_empty());
    }

    #[test]
    fn steams_own_folder_is_found_however_it_was_installed() {
        let home = std::env::temp_dir().join(format!("crumpet-steam-roots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let all = [
            ".local/share/Steam",
            ".var/app/com.valvesoftware.Steam/.local/share/Steam",
            "snap/steam/common/.local/share/Steam",
        ];
        for one in all {
            std::fs::create_dir_all(home.join(one)).unwrap();
            assert!(!roots_at(Os::Linux, Some(home.clone())).contains(&home.join(one)), "nothing of Steam's in it yet");
            std::fs::create_dir_all(home.join(one).join("steamapps")).unwrap();
        }
        assert_eq!(roots_at(Os::Linux, Some(home.clone())), all.map(|one| home.join(one)));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn installed_is_what_steam_has_a_manifest_for() {
        let root = std::env::temp_dir().join(format!("bilby-steam-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("appmanifest_620.acf"), "\"AppState\"{}").unwrap();
        assert!(is_installed(std::slice::from_ref(&root), "620"));
        assert!(!is_installed(std::slice::from_ref(&root), "400"));
        assert!(!is_installed(std::slice::from_ref(&root), "../620"), "only numbers are looked up");
        // Begun but not yet there, as Steam writes it the moment an install starts.
        let coming = "\"AppState\"\n{\n\t\"appid\"\t\t\"380840\"\n\t\"name\"\t\t\"Teeworlds\"\n\t\"StateFlags\"\t\t\"1026\"\n\t\"BytesToDownload\"\t\t\"84000000\"\n\t\"BytesDownloaded\"\t\t\"21000000\"\n}\n";
        std::fs::write(root.join("appmanifest_380840.acf"), coming).unwrap();
        assert!(!is_installed(std::slice::from_ref(&root), "380840"));
        assert!(installed_games(std::slice::from_ref(&root)).is_empty(), "not listed while it comes");
        let state = manifest_state(std::slice::from_ref(&root), "380840").unwrap();
        assert_eq!(state.progress(), Some(250));
        // Done: Steam says 4.
        std::fs::write(root.join("appmanifest_380840.acf"), coming.replace("1026", "4")).unwrap();
        assert!(is_installed(std::slice::from_ref(&root), "380840"));
        assert_eq!(installed_games(std::slice::from_ref(&root)), [("380840".to_string(), "Teeworlds".to_string())]);
        assert_eq!(manifest_state(std::slice::from_ref(&root), "380840").unwrap().progress(), None);
        // With an update waiting (2), still installed.
        std::fs::write(root.join("appmanifest_380840.acf"), coming.replace("1026", "6")).unwrap();
        assert!(is_installed(&[root], "380840"));
        assert_eq!(run_link("620").unwrap().to_str(), Some("steam://rungameid/620"));
        assert_eq!(run_link("620; rm"), None);
    }

    #[test]
    fn a_games_folder_is_the_one_steams_manifest_names() {
        let root = std::env::temp_dir().join(format!("crumpet-steam-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // On the second of two drives; a manifest whose folder is gone is on the first.
        let libraries = [root.join("a"), root.join("b")];
        std::fs::create_dir_all(&libraries[0]).unwrap();
        std::fs::create_dir_all(libraries[1].join("common").join("Portal 2").join("bin")).unwrap();
        let manifest = |flags: u32, folder: &str| {
            format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"620\"\n\t\"StateFlags\"\t\t\"{flags}\"\n\t\"installdir\"\t\t\"{folder}\"\n}}\n")
        };
        let put = |at: usize, text: String| std::fs::write(libraries[at].join("appmanifest_620.acf"), text).unwrap();
        put(0, manifest(4, "Portal 2"));
        put(1, manifest(4, "Portal 2"));
        let folder = libraries[1].join("common").join("Portal 2");
        assert_eq!(installed_folder(&libraries, "620"), Some((folder.clone(), "Portal 2".to_string())));
        assert_eq!(installed_folder(&libraries, "400"), None);
        std::fs::write(libraries[1].join("appmanifest_x.acf"), manifest(4, "Portal 2")).unwrap();
        assert_eq!(installed_folder(&libraries, "x"), None, "only numbers are looked up");
        // Still coming: what is there is not the game yet.
        put(1, manifest(1026, "Portal 2"));
        assert_eq!(installed_folder(&libraries, "620"), None);
        // Nothing but a folder of games' own is looked in.
        let whole = folder.to_string_lossy().replace('\\', "\\\\");
        for elsewhere in ["", ".", "..", "../common/Portal 2", "Portal 2/../..", whole.as_str()] {
            put(1, manifest(4, elsewhere));
            assert_eq!(installed_folder(&libraries, "620"), None, "{elsewhere}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn trailers_are_read_whichever_way_steam_gives_them() {
        // As now: streams. A file, as before, is preferred where there is one.
        let stream: Movie = serde_json::from_str(
            r#"{"name":"Launch","thumbnail":"https://shared.akamai.steamstatic.com/a/movie_600x337.jpg?t=1",
                "hls_h264":"https://video.akamai.steamstatic.com/store_trailers/1/hls_264_master.m3u8?t=1",
                "dash_h264":"https://video.akamai.steamstatic.com/store_trailers/1/dash_h264.mpd?t=1"}"#,
        )
        .unwrap();
        assert_eq!(
            own_video(stream.hls_h264).as_deref(),
            Some("https://video.akamai.steamstatic.com/store_trailers/1/hls_264_master.m3u8?t=1")
        );
        let file: Movie = serde_json::from_str(
            r#"{"name":"Old","thumbnail":"x","mp4":{"480":"a","max":"http://cdn.akamai.steamstatic.com/steam/apps/1/movie_max.mp4"}}"#,
        )
        .unwrap();
        assert_eq!(
            own_video(file.mp4.and_then(|sizes| sizes.max)).as_deref(),
            Some("https://cdn.akamai.steamstatic.com/steam/apps/1/movie_max.mp4"),
            "asked for safely"
        );
        // Nothing from anywhere else is handed to a player.
        assert_eq!(own_video(Some("https://video.akamai.steamstatic.com.evil.example/x.m3u8".into())), None);
        assert_eq!(own_video(Some("file:///etc/passwd".into())), None);
        assert!(
            controls_of(Some("full")).gamepad && !controls_of(Some("partial")).gamepad && !controls_of(None).gamepad
        );
    }

    #[test]
    fn a_players_review_opens_inside_steam_and_nothing_else_does() {
        let review = "https://steamcommunity.com/profiles/76561198000000001/recommended/413150/";
        assert_eq!(in_steam(review), Some(format!("steam://openurl/{review}")));
        let post = "https://store.steampowered.com/news/app/413150/view/1849827110433709";
        assert_eq!(in_steam(post), Some(format!("steam://openurl/{post}")));
        for other in [
            "https://steamcommunity.com/profiles/someone/recommended/413150/",
            "https://steamcommunity.com/profiles/7656/recommended/413150/../x",
            "https://example.com/profiles/7656/recommended/413150/",
            "https://store.steampowered.com/app/413150",
        ] {
            assert_eq!(in_steam(other), None, "{other}");
        }
    }

    #[test]
    fn a_game_that_costs_money_and_is_not_owned_leads_with_its_page_in_steam() {
        use crate::model::{AppDetails, AppId, AppSummary, Asset, InstallOption, ResolvedRelease};
        let option = |url: &str| {
            let info = crate::asset::AssetInfo {
                format: Format::StoreApp,
                os: TargetOs::Known(Os::Linux),
                arch: TargetArch::Unknown,
                libc: None,
                tv: false,
                debug: false,
                android: None,
            };
            let asset = Asset {
                name: url.to_string(),
                size: 0,
                url: url.to_string(),
                digest: None,
                info: Some(info.clone()),
                adds_source: None,
                classic: false,
            };
            let platform = crate::platform::Platform::preset("linux-x64-arch").unwrap();
            let plan = crate::plan::plan(&asset, &info, &platform);
            let verdict = crate::compat::evaluate(&info, &platform);
            InstallOption { asset, info, verdict, plan }
        };
        let game = |price: Option<&str>| {
            let mut summary = AppSummary::new(AppId::parse("steam:413150").unwrap(), "Stardew Valley");
            summary.price = price.map(str::to_string);
            let release = ResolvedRelease {
                version: String::new(),
                published: String::new(),
                prerelease: false,
                notes: String::new(),
                options: vec![option("steam://install/413150"), option("steam://store/413150")],
                hidden: Vec::new(),
            };
            AppDetails {
                summary,
                release: Some(release.clone()),
                unavailable_reason: None,
                versions: vec![release],
                history: Vec::new(),
                marks: Vec::new(),
            }
        };
        let first = |details: &AppDetails| details.release.as_ref().unwrap().options[0].plan.verb.clone();
        // Not known to be owned, and it costs money: its page, where it is bought.
        let mut paid = game(Some("$14.99"));
        lead_with_its_page(&mut paid, false);
        assert_eq!(first(&paid), "See it in Steam");
        assert_eq!(paid.versions[0].options[1].plan.verb, "Install with Steam", "still there, second");
        // Where there is no Steam, its page is the one on the web.
        let mut web = game(Some("$14.99"));
        web.release.as_mut().unwrap().options[1] = option(&format!("{WEBSITE}413150"));
        lead_with_its_page(&mut web, false);
        assert_eq!(first(&web), "Open its store page");
        // Owned, or free: installed straight away.
        let mut owned = game(Some("$14.99"));
        lead_with_its_page(&mut owned, true);
        assert_eq!(first(&owned), "Install with Steam");
        let mut free = game(Some("Free"));
        lead_with_its_page(&mut free, false);
        assert_eq!(first(&free), "Install with Steam");
    }

    #[test]
    fn the_day_a_game_came_out_is_read_from_steams_words() {
        assert_eq!(day_of("26 Feb, 2016"), "2016-02-26");
        assert_eq!(day_of("Feb 26, 2016"), "2016-02-26");
        assert_eq!(day_of("9 December, 2020"), "2020-12-09");
        for none in ["", "Coming soon", "Q1 2027", "2027", "To be announced", "40 Feb, 2016", "Feb 2016"] {
            assert_eq!(day_of(none), "", "{none}");
        }
    }

    #[test]
    fn a_sale_is_read_from_a_price_and_from_the_front_page() {
        let on_sale: Price =
            serde_json::from_str(r#"{"currency":"USD","initial":5999,"final":1799,"discount_percent":70}"#).unwrap();
        assert_eq!(discount_of(Some(&on_sale)), Some(Discount { percent: 70, was: "$59.99".into() }));
        // A search hit gives the two prices and no figure: it is worked out.
        let hit: Price = serde_json::from_str(r#"{"currency":"USD","initial":2000,"final":1500}"#).unwrap();
        assert_eq!(discount_of(Some(&hit)).map(|d| d.percent), Some(25));
        let usual: Price = serde_json::from_str(r#"{"currency":"USD","initial":999,"final":999}"#).unwrap();
        assert_eq!(discount_of(Some(&usual)), None);
        assert_eq!(discount_of(None), None);
    }

    #[test]
    fn prices_read_as_steam_words_them() {
        let price = |amount, formatted: Option<&str>| Price {
            currency: "USD".into(),
            amount,
            final_formatted: formatted.map(String::from),
            initial: 0,
            discount_percent: 0,
            initial_formatted: None,
        };
        assert_eq!(price_text(Some(&price(999, Some("$9.99"))), false).as_deref(), Some("$9.99"));
        assert_eq!(price_text(Some(&price(999, None)), false).as_deref(), Some("$9.99"));
        assert_eq!(price_text(Some(&price(0, None)), false).as_deref(), Some("Free"));
        assert_eq!(price_text(None, true).as_deref(), Some("Free"));
        assert_eq!(price_text(None, false), None, "no price given and not free: say nothing");
    }

    #[test]
    fn a_posts_picture_is_its_video_or_its_first_picture() {
        let seen = |contents: &str| {
            let s = news_picture(contents);
            (s.picture, s.video, s.video_url, s.pictures)
        };
        let with_video =
            "Hello [previewyoutube=mRmIINaUnmg;full][/previewyoutube] [img]{STEAM_CLAN_IMAGE}/1/a.png[/img]";
        assert_eq!(
            seen(with_video),
            (
                "https://i.ytimg.com/vi/mRmIINaUnmg/mqdefault.jpg".to_string(),
                true,
                "https://www.youtube.com/watch?v=mRmIINaUnmg".to_string(),
                1
            )
        );
        // Quoted, as Steam writes it now.
        assert_eq!(
            seen("[previewyoutube=\"EwfX5zjHy5s;full\"][/previewyoutube]").2,
            "https://www.youtube.com/watch?v=EwfX5zjHy5s"
        );
        let two = "[img]{STEAM_CLAN_IMAGE}/1/a.png[/img] words [img src=\"https://example.org/b.jpg\"][/img]";
        assert_eq!(
            seen(two),
            ("https://clan.akamai.steamstatic.com/images/1/a.png".to_string(), false, String::new(), 2)
        );
        // Neither, or an address that is not one: no picture.
        assert_eq!(seen("Only words. [img]javascript:x[/img]"), (String::new(), false, String::new(), 0));
        // Steam's own clip, as Counter-Strike 2's posts carry it: its MP4 plays, its
        // still is the picture; the VP9 file beside it is passed over.
        let clip = "[video webm=\"https://clan.fastly.steamstatic.com/images/3381077/c.webm\" mp4=\"https://clan.fastly.steamstatic.com/images/3381077/d.mp4\" poster=\"https://clan.fastly.steamstatic.com/images/3381077/e.png\" autoplay=\"true\" controls=\"false\"][/video] Today's update";
        assert_eq!(
            seen(clip),
            (
                "https://clan.fastly.steamstatic.com/images/3381077/e.png".to_string(),
                true,
                "https://clan.fastly.steamstatic.com/images/3381077/d.mp4".to_string(),
                0
            )
        );
        // Anywhere but Steam's own servers, it is not taken.
        assert_eq!(
            seen("[video mp4=\"https://example.org/x.mp4\" poster=\"https://example.org/x.png\"][/video]").2,
            ""
        );
        assert!(clan_file("https://clan.evil.example.com/x.mp4").is_none());
        assert!(clan_file("https://clan.akamai.steamstatic.com.evil.example/x.mp4").is_none());
        use crate::model::NewsKind;
        assert_eq!(NewsKind::of("Patch 2.31 is out", false), NewsKind::Update);
        assert_eq!(NewsKind::of("What is coming", true), NewsKind::Update);
        assert_eq!(NewsKind::of("Half price in the Winter Sale", false), NewsKind::Event);
        assert_eq!(NewsKind::of("Five years of the game", false), NewsKind::Announcement);
    }
}
