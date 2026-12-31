//! Scoop's lists ("buckets"): Windows programs that go in a folder of the person's own
//! and need no administrator. <https://scoop.sh>
//!
//! A list is a repository of small files, one per program, which say where its maker
//! serves it, what its checksum is and what in it is started. The lists read are the
//! ones Scoop itself knows by name and that are free to use for anything (the Unlicense,
//! CC0 and MIT); they are read whole, once a day (see [`KeptList`]).
//!
//! Scoop does the installing, so that a program is unpacked, updated and taken off as
//! its entry says, and one the person installed with Scoop themselves is the same as
//! one installed here. Where Scoop is missing it is set up first (see the installing
//! crate's `scoop`).

use super::kept_list::{best, each_file, KeptList, Part};
use super::{OnDevice, Source};
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Arch, Os, Platform};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The lists, by the names Scoop gives them (its `buckets.json`), the first the most
/// looked through. Its `nirsoft`, `nonportable`, `php` and `nerd-fonts` are left out:
/// passwords read out of other programs, installers that need an administrator, one
/// language's builds by the hundred, and fonts, which are a source of their own.
const LISTS: [(&str, &str); 6] = [
    ("main", "ScoopInstaller/Main"),
    ("extras", "ScoopInstaller/Extras"),
    ("games", "ScoopInstaller/Games"),
    ("sysinternals", "ScoopInstaller/Sysinternals"),
    ("java", "ScoopInstaller/Java"),
    ("versions", "ScoopInstaller/Versions"),
];

/// The repository a list is in, on GitHub, where it is one that is read.
pub fn repository_of(list: &str) -> Option<&'static str> {
    LISTS.iter().find(|(name, _)| *name == list).map(|(_, repository)| *repository)
}

/// What is kept of a program's entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    list: String,
    /// Its name on the list, which is what Scoop is asked for.
    name: String,
    /// What its entry in the Start menu is called, where it gets one: a program with a
    /// window. One without is for the command line.
    title: String,
    version: String,
    about: String,
    homepage: String,
    license: String,
    /// The processors it is built for as Scoop names them; empty: the same file for all.
    arches: Vec<String>,
    /// Projects on code hosts its files come from or its newest version is read from.
    projects: Vec<String>,
}

/// An entry as Scoop's lists write it.
#[derive(Deserialize)]
struct Manifest {
    version: String,
    #[serde(default)]
    description: serde_json::Value,
    #[serde(default)]
    homepage: String,
    #[serde(default)]
    license: serde_json::Value,
    #[serde(default)]
    architecture: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    url: serde_json::Value,
    #[serde(default)]
    shortcuts: serde_json::Value,
    #[serde(default)]
    checkver: serde_json::Value,
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

/// The texts in a value: one, or a list of them.
fn texts(value: &serde_json::Value) -> Vec<&str> {
    match value {
        serde_json::Value::String(text) => vec![text],
        serde_json::Value::Array(list) => list.iter().flat_map(texts).collect(),
        _ => Vec::new(),
    }
}

/// Does any step of its install or its removal ask for an administrator? Then Scoop
/// stops half way for a person who is not one, and it is not listed: such a program
/// is had from winget, whose installers can ask Windows for permission.
fn wants_administrator(manifest: &Manifest) -> bool {
    let steps = ["pre_install", "post_install", "installer", "uninstaller", "pre_uninstall", "post_uninstall"]; // (not shown)
    let asks = |value: &serde_json::Value| value.to_string().to_lowercase().contains("is_admin"); // (not shown)
    steps.iter().filter_map(|step| manifest.rest.get(*step)).any(asks)
        || manifest.architecture.values().any(|of| steps.iter().filter_map(|step| of.get(*step)).any(asks))
}

/// Does Scoop check every file of it against the sum its entry gives? It does not where
/// the entry gives none, nor for a version called "nightly", whose sums it passes over:
/// those are not listed, since every program from Scoop is said to be checked.
/// <https://github.com/ScoopInstaller/Scoop/wiki/App-Manifests>
fn is_checked(manifest: &Manifest) -> bool {
    let whole = |url: &serde_json::Value, hash: &serde_json::Value| {
        let sums = texts(hash);
        let given = sums.iter().filter(|sum| !sum.trim().is_empty()).count();
        given == sums.len() && texts(url).len() <= given
    };
    let nothing = serde_json::Value::Null;
    let hash = manifest.rest.get("hash").unwrap_or(&nothing); // (not shown)
    manifest.version != "nightly" // (not shown)
        && whole(&manifest.url, hash)
        // (What a processor's own part does not say, the entry says for all.)
        && manifest.architecture.values().all(|of| {
            whole(of.get("url").unwrap_or(&manifest.url), of.get("hash").unwrap_or(hash))
        })
}

/// The names its entries in the Start menu get: each shortcut is a program, a name, and
/// sometimes what it is started with and its picture.
fn shortcuts(value: &serde_json::Value) -> Vec<String> {
    let each = value.as_array().into_iter().flatten();
    each.filter_map(|one| one.as_array()?.get(1)?.as_str())
        // (In a folder of the Start menu: "Sysinternals\\Autoruns".)
        .map(|name| name.rsplit(['\\', '/']).next().unwrap_or(name).trim().to_string())
        .filter(|name| !name.is_empty())
        .collect()
}

/// Of several, the one the program is known by: named like it, else the first.
fn known_by(names: &[String], key: &str) -> String {
    let bare =
        |text: &str| text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let wanted = bare(key);
    let like = |name: &&String| bare(name) == wanted;
    let near = |name: &&String| bare(name).contains(&wanted) || wanted.contains(&bare(name));
    names.iter().find(like).or_else(|| names.iter().find(near)).or(names.first()).cloned().unwrap_or_default()
}

/// The projects on code hosts an entry's addresses lead to (`https://github.com/a/b`).
fn projects(manifest: &Manifest) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let of_arches = manifest.architecture.values().filter_map(|of| of.get("url"));
    let checked = manifest.checkver.get("github"); // (not shown)
    for url in std::iter::once(&manifest.url).chain(of_arches).chain(checked).flat_map(texts) {
        let project = super::hosts::project_at(url).and_then(|id| crate::model::source_page(&id, ""));
        if let Some(project) = project.filter(|project| !found.contains(project)) {
            found.push(project);
        }
    }
    found.truncate(3);
    found
}

/// Read one entry, where it is one that can be offered.
fn entry(list: &str, name: &str, text: &str) -> Option<Entry> {
    let manifest: Manifest = serde_json::from_str(text).ok()?;
    let key = format!("{list}/{name}");
    if !crate::model::valid_key(SourceKind::Scoop, &key) || wants_administrator(&manifest) || !is_checked(&manifest) {
        return None;
    }
    let license = match &manifest.license {
        serde_json::Value::Object(said) => said.get("identifier").and_then(|v| v.as_str()).unwrap_or_default(),
        said => said.as_str().unwrap_or_default(),
    };
    Some(Entry {
        title: known_by(&shortcuts(&manifest.shortcuts), name),
        projects: projects(&manifest),
        arches: manifest.architecture.keys().cloned().collect(),
        about: super::kept_list::one_line(texts(&manifest.description).first().copied().unwrap_or_default()),
        homepage: Some(manifest.homepage).filter(|url| url.starts_with("https://")).unwrap_or_default(),
        license: license.split(['|', ',']).next().unwrap_or_default().trim().to_string(),
        version: manifest.version,
        list: list.to_string(),
        name: name.to_string(),
    })
}

/// Read a list as it was fetched.
fn read(list: &str, fetched: &Path) -> Result<Vec<Entry>> {
    let mut found = Vec::new();
    let name_of = |path: &str| -> Option<String> {
        let file = path.strip_prefix("bucket/")?.strip_suffix(".json")?; // (not shown)
                                                                         // (A list may file its entries in folders; Scoop goes by the file's name alone.)
        Some(file.rsplit('/').next().unwrap_or(file).to_string())
    };
    each_file(fetched, &|path| name_of(path).is_some(), &mut |path, text| {
        found.extend(name_of(path).and_then(|name| entry(list, &name, text)));
    })?;
    Ok(found)
}

impl Entry {
    fn key(&self) -> String {
        format!("{}/{}", self.list, self.name)
    }

    fn shown_name(&self) -> &str {
        if self.title.is_empty() {
            &self.name
        } else {
            &self.title
        }
    }

    /// Can Scoop install it for this processor? It takes the build for it, or one the
    /// processor also runs: 32-bit on 64, and on ARM the ones for Intel's.
    fn fits(&self, arch: Arch) -> bool {
        let built = |name: &str| self.arches.iter().any(|arch| arch == name);
        self.arches.is_empty()
            || match arch {
                Arch::X86_64 => built("64bit") || built("32bit"), // (not shown)
                Arch::X86 => built("32bit"),                      // (not shown)
                Arch::Aarch64 => built("arm64") || built("64bit") || built("32bit"), // (not shown)
                _ => false,
            }
    }

    /// How much it is wanted among those that answer a search equally well: from the
    /// lists in their order, a program with a window first. An older version kept for
    /// those who need it ("python27") comes last.
    fn wanted(&self) -> u64 {
        let place = LISTS.iter().position(|(name, _)| *name == self.list).unwrap_or(LISTS.len());
        // (Main and Extras are one list cut in two: with a window or without.)
        2 * (LISTS.len() - place.max(1)) as u64 + u64::from(!self.title.is_empty())
    }

    fn summary(&self) -> AppSummary {
        let mut app = AppSummary::new(AppId::new(SourceKind::Scoop, self.key()), self.shown_name());
        app.summary = self.about.clone();
        app.homepage = match self.homepage.is_empty() {
            true => crate::model::source_page(&app.id, "").unwrap_or_default(),
            false => self.homepage.clone(),
        };
        app.restricted = crate::parental::speaks_of_adult_things([self.name.as_str(), &self.title, &self.about]);
        app.license = Some(self.license.clone()).filter(|l| !l.is_empty() && l != "Unknown");
        app.version = Some(self.version.clone());
        app.origin = Some(self.list.clone());
        app.links = self.projects.iter().map(|url| (crate::merge::NAMED, url.clone())).collect();
        if self.list == "games" && !self.title.is_empty() {
            app.categories.push("games");
        }
        app
    }
}

/// Where Scoop keeps what it installed: where it was told to be, by its own setting
/// (`SCOOP`, or `root_path` in its settings), else a folder in the person's.
pub fn root_here() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
    if let Some(root) = std::env::var_os("SCOOP").filter(|root| !root.is_empty()) {
        return Some(PathBuf::from(root));
    }
    let settings = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config")); // (not shown)
    let chosen = std::fs::read_to_string(settings.join("scoop").join("config.json")) // (not shown)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}')).ok())
        .and_then(|said| said.get("root_path")?.as_str().map(PathBuf::from)); // (not shown)
    Some(chosen.unwrap_or_else(|| home.join("scoop"))) // (not shown)
}

/// The version of `name` that Scoop, set up at `root`, has in use, and the list it came
/// from. `None` where it is not installed, or an install of it was cut short.
pub fn installed_at(root: &Path, name: &str) -> Option<(String, Option<String>)> {
    if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
        return None;
    }
    let here = root.join("apps").join(name).join("current"); // (not shown)
                                                             // (Named "scoop-…" since version 0.6; what an older Scoop installed keeps its names.)
    let read = |file: &str| -> Option<serde_json::Value> {
        let names = [format!("scoop-{file}"), file.to_string()];
        let text = names.iter().find_map(|name| std::fs::read_to_string(here.join(name)).ok())?;
        serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
    };
    let version = read("manifest.json")?.get("version")?.as_str()?.to_string(); // (not shown)
    let list = read("install.json").and_then(|said| Some(said.get("bucket")?.as_str()?.to_string())); // (not shown)
    Some((version, list))
}

pub struct Scoop {
    list: KeptList<Entry>,
    arch: Arch,
    root: Option<PathBuf>,
    /// The Start menu's folder for the person's own programs.
    menu: Option<PathBuf>,
}

impl Scoop {
    /// The lists kept in `dir`, for a device like `platform`.
    pub fn new(http: Arc<dyn Http>, dir: PathBuf, platform: &Platform) -> Scoop {
        let parts = LISTS
            .iter()
            .map(|(name, repository)| Part {
                name,
                url: format!("https://codeload.github.com/{repository}/tar.gz/HEAD"), // (not shown)
            })
            .collect();
        let windows = platform.os == Os::Windows;
        let menu = std::env::var_os("APPDATA")
            .map(|at| PathBuf::from(at).join("Microsoft").join("Windows").join("Start Menu").join("Programs")); // (not shown)
        Scoop {
            list: KeptList::new(http, dir, parts, read),
            arch: platform.arch,
            root: root_here().filter(|_| windows),
            menu: menu.filter(|_| windows),
        }
    }

    /// Look for what is installed somewhere else (a test's folders).
    pub fn installed_under(mut self, root: &Path, menu: &Path) -> Scoop {
        (self.root, self.menu) = (Some(root.to_path_buf()), Some(menu.to_path_buf()));
        self
    }

    fn entry(&self, key: &str) -> Result<Entry> {
        if !crate::model::valid_key(SourceKind::Scoop, key) {
            return Err(Error::NotFound(format!("\"{key}\" is not on one of Scoop's lists")));
        }
        let all = self.list.all()?;
        all.iter()
            .find(|entry| entry.key().eq_ignore_ascii_case(key))
            .cloned()
            .ok_or_else(|| Error::NotFound(format!("Scoop's lists have nothing called \"{key}\".")))
    }

    /// The version that is on the device, where what is there came from this list. (Two
    /// lists can have a program of one name, and Scoop has room for one of them.)
    fn version_here(&self, key: &str) -> Option<String> {
        let (list, name) = key.split_once('/')?;
        let (version, from) = installed_at(self.root.as_deref()?, name)?;
        from.is_none_or(|from| from == list).then_some(version)
    }

    fn found(&self, entry: &Entry) -> AppSummary {
        let mut app = entry.summary();
        app.installed_version = self.version_here(&entry.key());
        app
    }

    /// The Start-menu entry Scoop made for it.
    fn menu_entry(&self, entry: &Entry) -> Option<PathBuf> {
        let file = self.menu.as_ref()?.join("Scoop Apps").join(format!("{}.lnk", entry.title)); // (not shown)
        (!entry.title.is_empty() && file.is_file()).then_some(file)
    }
}

impl Source for Scoop {
    fn kind(&self) -> SourceKind {
        SourceKind::Scoop
    }

    fn available_on(&self, platform: &Platform) -> bool {
        platform.os == Os::Windows
    }

    fn installed_apps(&self) -> Vec<OnDevice> {
        let (Some(root), Some(all)) = (self.root.as_deref(), self.list.at_hand()) else { return Vec::new() };
        let folders = std::fs::read_dir(root.join("apps")).into_iter().flatten().flatten(); // (not shown)
        let mut found: Vec<OnDevice> = folders
            .filter_map(|folder| {
                let name = folder.file_name().into_string().ok()?;
                let (_, list) = installed_at(root, &name)?;
                let named = |entry: &&Entry| entry.name.eq_ignore_ascii_case(&name);
                let entry = all.iter().find(|e| named(e) && list.as_ref().is_none_or(|list| *list == e.list))?;
                // Only what is opened from a menu: what else is there came along for it
                // (7-Zip, git), or is for the command line.
                let menu = self.menu_entry(entry)?;
                Some(OnDevice {
                    key: entry.key(),
                    name: entry.shown_name().to_string(),
                    offered: true,
                    entry: Some(menu),
                })
            })
            .collect();
        found.sort_by(|a, b| a.key.cmp(&b.key));
        found
    }

    fn on_device(&self, key: &str) -> Option<(String, Option<PathBuf>)> {
        let version = self.version_here(key)?;
        let entry = self.list.at_hand().and_then(|all| all.iter().find(|entry| entry.key() == key).cloned());
        Some((version, entry.and_then(|entry| self.menu_entry(&entry))))
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        self.search_in_full(query, limit).map(|(hits, _)| hits)
    }

    fn search_in_full(&self, query: &str, limit: usize) -> Result<(Vec<AppSummary>, bool)> {
        let Some(all) = self.list.at_hand() else { return Ok((Vec::new(), false)) };
        let mut taken: Vec<&str> = Vec::new();
        let hits = best(&all, query, usize::MAX, |e| (e.shown_name(), &e.name, &e.about, e.wanted()))
            .into_iter()
            .filter(|entry| entry.fits(self.arch))
            // One of each name: the first list's.
            .filter(|entry| {
                let new = !taken.contains(&entry.name.as_str());
                taken.push(&entry.name);
                new
            })
            .take(limit)
            .map(|entry| self.found(entry))
            .collect();
        Ok((hits, self.list.is_whole()))
    }

    fn warm_up(&self) {
        let _ = self.list.all();
    }

    fn ready(&self) -> bool {
        self.list.is_read()
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::ScoopPackage.label())
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        self.entry(key).map(|entry| self.found(&entry))
    }

    fn versions(&self, keys: &[String]) -> Vec<(String, String)> {
        let Ok(all) = self.list.all() else { return Vec::new() };
        let version = |key: &String| all.iter().find(|entry| entry.key() == *key).map(|entry| entry.version.clone());
        keys.iter().filter_map(|key| Some((key.clone(), version(key)?))).collect()
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let entry = self.entry(key)?;
        if !entry.fits(self.arch) {
            return Ok(Vec::new());
        }
        Ok(vec![Release {
            version: entry.version.clone(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: entry.key(),
                size: 0,
                url: crate::model::source_page(&AppId::new(SourceKind::Scoop, entry.key()), "").unwrap_or_default(),
                digest: None,
                info: Some(AssetInfo {
                    format: Format::ScoopPackage,
                    os: TargetOs::Known(Os::Windows),
                    // Scoop takes the build for this processor.
                    arch: TargetArch::Unknown,
                    libc: None,
                    tv: false,
                    debug: false,
                    android: None,
                }),
                adds_source: None,
                classic: false,
            }],
        }])
    }
}

#[cfg(test)]
mod tests;
