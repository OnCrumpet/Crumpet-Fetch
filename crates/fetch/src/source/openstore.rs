//! OpenStore, the app store of Ubuntu Touch, through its public API.
//! <https://open-store.io/>
//!
//! Its apps are "click" packages, installed for the person by the phone's own service
//! (see `Format::Click`) without a password. Asked the way OpenStore's own app asks:
//! for this processor, and only for what is built for a system this phone still runs.
//! [Written to the API's answers of 2026-12-22 and to the source of OpenStore's app.]

use super::{OnDevice, Source};
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Arch, Os, Platform};
use serde::Deserialize;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const OPENSTORE: &str = "https://open-store.io";
/// What OpenStore calls everything since Ubuntu Touch 20.04, 24.04 included.
const CHANNEL: &str = "focal"; // (not shown)

pub struct OpenStore {
    http: Arc<dyn Http>,
    site: String,
    /// This device's processor, as click packages name it.
    arch: &'static str,
    /// The systems this phone can run apps of ("ubuntu-sdk-20.04"), as it says itself.
    frameworks: Vec<String>,
    /// Where click keeps what is installed: what the person added, then what came with
    /// the phone.
    databases: Vec<PathBuf>,
    /// Where click puts the menu entries, as `package_app_version.desktop`.
    entries: PathBuf,
}

impl OpenStore {
    pub fn new(http: Arc<dyn Http>, arch: Arch, home: &Path) -> OpenStore {
        OpenStore::with_site(http, OPENSTORE, arch).on_phone(Path::new("/"), &home.join(".local/share/applications"))
    }

    pub fn with_site(http: Arc<dyn Http>, site: &str, arch: Arch) -> OpenStore {
        OpenStore {
            http,
            site: site.trim_end_matches('/').to_string(),
            arch: match arch {
                Arch::X86_64 => "amd64",
                Arch::Aarch64 => "arm64",
                Arch::X86 => "i386",
                Arch::Arm32 => "armhf",
                Arch::Riscv64 => "riscv64",
            },
            frameworks: Vec::new(),
            databases: Vec::new(),
            entries: PathBuf::new(),
        }
    }

    /// The phone whose files begin at `root`.
    pub fn on_phone(mut self, root: &Path, entries: &Path) -> OpenStore {
        self.frameworks = std::fs::read_dir(root.join("usr/share/click/frameworks"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|file| file.file_name().into_string().ok())
            .filter_map(|file| file.strip_suffix(".framework").map(str::to_string)) // (not shown)
            .filter(|name| plain(name))
            .collect();
        self.frameworks.sort();
        self.databases = ["opt/click.ubuntu.com", "custom/click", "usr/share/click/preinstalled"]
            .iter()
            .map(|at| root.join(at))
            .collect();
        self.entries = entries.to_path_buf();
        self
    }

    /// This phone, for a question: without it OpenStore answers with the newest file for
    /// each processor, which may be for a newer system than this one.
    fn phone(&self) -> String {
        format!("channel={CHANNEL}&architecture={}&frameworks={}", self.arch, self.frameworks.join(","))
    }

    /// A list of its apps: those that run on this phone, none that are for adults.
    fn list(&self, what: &str, limit: usize) -> Result<Vec<Package>> {
        let url = format!("{}/api/v4/apps?{what}&limit={limit}&nsfw=false&{}", self.site, self.phone());
        let answer: Answer<Listed> = serde_json::from_str(&self.http.get(&url)?)?;
        let listed = answer.data.map(|data| data.packages).unwrap_or_default();
        Ok(listed
            .into_iter()
            .filter(|app| crate::model::valid_key(SourceKind::OpenStore, &app.id) && !app.nsfw)
            .collect())
    }

    fn package(&self, key: &str) -> Result<Package> {
        let unknown = || Error::NotFound(format!("OpenStore has no app called \"{key}\""));
        if !crate::model::valid_key(SourceKind::OpenStore, key) {
            return Err(unknown());
        }
        let answer: Answer<Package> =
            serde_json::from_str(&self.http.get(&format!("{}/api/v4/apps/{key}?{}", self.site, self.phone()))?)?;
        answer.data.filter(|app| app.id == key).ok_or_else(unknown)
    }

    /// The newest file of an app that this phone runs: for its processor or any, made
    /// for a system it has. Of one version made for several systems, the newest system's.
    fn file<'a>(&self, app: &'a Package) -> Option<&'a Download> {
        let from = format!("{}/", self.site);
        app.downloads
            .iter()
            .filter(|file| file.architecture == self.arch || file.architecture == "all") // (not shown)
            .filter(|file| self.frameworks.contains(&file.framework))
            // (The other channel is the system of 2016: this phone still names its
            // frameworks, but OpenStore no longer offers those files to it.)
            .filter(|file| file.channel == CHANNEL)
            .filter(|file| file.download_url.as_deref().is_some_and(|url| url.starts_with(&from)))
            .max_by(|a, b| match crate::version::compare(main(&a.version), main(&b.version)) {
                Some(Ordering::Equal) => {
                    numbers(&a.framework).cmp(&numbers(&b.framework)).then(a.revision.cmp(&b.revision))
                }
                Some(newer) => newer,
                None => a.revision.cmp(&b.revision),
            })
    }

    fn summary_of(&self, app: &Package) -> AppSummary {
        let mut found = AppSummary::new(AppId::new(SourceKind::OpenStore, &app.id), app.name.trim());
        found.summary = app.tagline.clone().unwrap_or_default().trim().to_string();
        found.license = app.license.clone().filter(|license| !license.is_empty());
        found.author = app.publisher.clone().unwrap_or_default();
        found.homepage = format!("{}/app/{}", self.site, app.id);
        // (Lists leave these out; one can still be come to by its link.)
        found.adult = app.nsfw;
        crate::categories::map::file(&mut found, app.category.iter().map(|c| crate::categories::map::openstore(c)));
        found.version = self.file(app).map(|file| file.version.clone());
        // Only pictures OpenStore itself serves. (Many icons are SVGs, which are drawn:
        // see `icons::draw_svg_with`.)
        found.icon_url = app.icon.clone().filter(|url| self.picture(&url.replace(".svg", ".png"))); // (not shown)
        found.downloads = app.total_downloads.filter(|n| *n > 0);
        found.installed_version = self.installed(&app.id).map(|here| here.version);
        found
    }

    fn picture(&self, url: &str) -> bool {
        let small = url.to_ascii_lowercase();
        url.starts_with(&format!("{}/", self.site)) && [".png", ".jpg", ".jpeg"].iter().any(|end| small.ends_with(end))
    }

    /// What is installed of one package. Each database has a folder of links per
    /// person and one for everybody (`@all`); a link that leads nowhere (`@hidden`) is
    /// how click remembers that an app that came with the phone was removed.
    fn installed(&self, name: &str) -> Option<Manifest> {
        for database in &self.databases {
            let Ok(people) = std::fs::read_dir(database.join(".click/users")) else { continue };
            let mut people: Vec<PathBuf> = people.flatten().map(|entry| entry.path()).collect();
            // ("@all" sorts before any name, and is asked last.)
            people.sort_by_key(|path| (path.ends_with("@all"), path.clone())); // (not shown)
            for person in people {
                let link = person.join(name);
                if std::fs::symlink_metadata(&link).is_err() {
                    continue;
                }
                let said = std::fs::read_to_string(link.join(format!(".click/info/{name}.manifest"))).ok()?;
                let here: Manifest = serde_json::from_str(&said).ok()?;
                return (here.name == name).then_some(here);
            }
        }
        None
    }

    /// The menu entry of an installed package: the one its first app has.
    fn entry(&self, here: &Manifest) -> Option<PathBuf> {
        here.hooks
            .iter()
            .filter(|(_, hook)| hook.get("desktop").is_some()) // (not shown)
            .map(|(app, _)| self.entries.join(format!("{}_{app}_{}.desktop", here.name, here.version)))
            .find(|path| path.is_file())
    }
}

/// Safe to be a part of an address and of a file's name.
fn plain(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// A version without what a maker adds to it, which may only say the system that file is
/// for: "1.23-20.04".
fn main(version: &str) -> &str {
    version.split(['-', '~', '+']).next().unwrap_or(version)
}

/// The numbers in a system's name, by which the newer one is known.
fn numbers(framework: &str) -> Vec<u32> {
    framework.split(|c: char| !c.is_ascii_digit()).filter_map(|part| part.parse().ok()).collect()
}

#[derive(Deserialize)]
struct Answer<T> {
    data: Option<T>,
}

#[derive(Deserialize)]
struct Listed {
    #[serde(default, deserialize_with = "super::each")]
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    tagline: Option<String>,
    description: Option<String>,
    changelog: Option<String>,
    category: Option<String>,
    publisher: Option<String>,
    license: Option<String>,
    icon: Option<String>,
    #[serde(rename = "totalDownloads")]
    total_downloads: Option<u64>,
    #[serde(default)]
    nsfw: bool,
    #[serde(default)]
    screenshots: Vec<String>,
    /// What it may do beyond its own files, "unconfined" being anything. (One processor's
    /// file's, and not always the one for this phone: see `Download`.)
    permissions: Option<Vec<String>>,
    #[serde(default, deserialize_with = "super::each")]
    downloads: Vec<Download>,
}

#[derive(Deserialize)]
struct Download {
    revision: i64,
    version: String,
    download_url: Option<String>,
    download_sha512: Option<String>,
    channel: String,
    architecture: String,
    framework: String,
    #[serde(rename = "downloadSize")]
    size: Option<u64>,
    created_date: Option<String>,
    permissions: Option<Vec<String>>,
}

/// What a click package says of itself.
#[derive(Deserialize)]
struct Manifest {
    name: String,
    version: String,
    title: Option<String>,
    #[serde(default)]
    hooks: std::collections::BTreeMap<String, serde_json::Value>,
}

/// This store's own kinds of app, as lists for the end of the home page.
const KINDS_ON_OPENSTORE: [(&str, &str); 9] = [
    ("utilities", "On OpenStore: Utilities"),
    ("games", "On OpenStore: Games"),
    ("chat", "On OpenStore: Chat and social"),
    ("music", "On OpenStore: Music"),
    ("video", "On OpenStore: Video"),
    ("office", "On OpenStore: Office"),
    ("news", "On OpenStore: News and weather"),
    ("reading", "On OpenStore: Books and comics"),
    ("travel", "On OpenStore: Maps and travel"),
];

impl Source for OpenStore {
    fn kind(&self) -> SourceKind {
        SourceKind::OpenStore
    }

    fn available_on(&self, platform: &Platform) -> bool {
        platform.os == Os::Linux && platform.linux.as_ref().is_some_and(|l| l.ubuntu_touch)
    }

    fn installed_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .databases
            .iter()
            .filter_map(|database| std::fs::read_dir(database.join(".click/users")).ok())
            .flat_map(|people| people.flatten())
            .filter_map(|person| std::fs::read_dir(person.path()).ok())
            .flat_map(|links| links.flatten())
            .filter_map(|link| link.file_name().into_string().ok())
            .filter(|name| crate::model::valid_key(SourceKind::OpenStore, name) && self.installed(name).is_some())
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// The apps on this phone that a person opens.
    fn installed_apps(&self) -> Vec<OnDevice> {
        let here = self.installed_names().into_iter().filter_map(|name| self.installed(&name));
        here.filter_map(|here| {
            let entry = self.entry(&here)?;
            let shown = std::fs::read_to_string(&entry).ok().and_then(|text| super::system::menu_entry_name(&text));
            let name = shown.or(here.title).unwrap_or_else(|| here.name.clone());
            Some(OnDevice { key: here.name, name, offered: true, entry: Some(entry) })
        })
        .collect()
    }

    fn on_device(&self, key: &str) -> Option<(String, Option<PathBuf>)> {
        let here = self.installed(key)?;
        let entry = self.entry(&here);
        Some((here.version, entry))
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let found = self.list(&format!("search={}", url_encode(query.trim())), limit)?;
        Ok(found.iter().take(limit).map(|app| self.summary_of(app)).collect())
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::Click.label())
    }

    fn shelves(&self) -> Vec<crate::shelves::Shelf> {
        super::kind_shelves(self, &KINDS_ON_OPENSTORE)
    }

    fn shelf(&self, key: &str, page: usize) -> Result<Option<(Vec<AppSummary>, bool)>> {
        super::kind_shelf(self, key, page)
    }

    fn lists_kind(&self, key: &str) -> bool {
        use crate::categories::map;
        !map::names_under(&map::OPENSTORE, map::openstore, key, None).is_empty()
    }

    fn browse(&self, key: &str, game: Option<&str>, limit: usize) -> Option<super::Browsed> {
        use crate::categories::map;
        let mut lists = Vec::new();
        for name in map::names_under(&map::OPENSTORE, map::openstore, key, game) {
            let what = format!("category={}&sort=-calculated_rating", url_encode(name));
            lists.push(self.list(&what, limit).unwrap_or_default().into_iter());
        }
        let apps: Vec<AppSummary> = super::in_turn(lists).map(|app| self.summary_of(&app)).take(limit).collect();
        (!apps.is_empty()).then(|| super::Browsed { order: "Best rated on OpenStore first".to_string(), apps })
    }

    fn tags(&self, key: &str) -> Vec<String> {
        self.package(key).ok().and_then(|app| app.category).into_iter().collect()
    }

    fn similar(&self, key: &str, limit: usize) -> Vec<AppSummary> {
        let Some(category) = self.tags(key).pop() else { return Vec::new() };
        let what = format!("category={}&sort=-calculated_rating", url_encode(&category));
        let found = self.list(&what, limit + 1).unwrap_or_default();
        found.iter().filter(|app| app.id != key).take(limit).map(|app| self.summary_of(app)).collect()
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        Ok(self.summary_of(&self.package(key)?))
    }

    /// (One question each: its lists cannot be asked for certain apps. What is asked for
    /// is what is on the phone, a dozen or two.)
    fn art(&self, keys: &[String]) -> Vec<(String, String)> {
        let asked = keys.iter().take(60).filter_map(|key| self.package(key).ok());
        asked.filter_map(|app| Some((app.id.clone(), self.summary_of(&app).icon_url?))).collect()
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        Ok(self.package(key)?.description.filter(|text| !text.trim().is_empty()))
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        let shown = self.package(key).map(|app| app.screenshots).unwrap_or_default();
        shown.into_iter().filter(|url| self.picture(url)).take(crate::screenshots::MAX_PICTURES).collect()
    }

    fn safety(&self, key: &str) -> Vec<crate::safety::Fact> {
        let Ok(app) = self.package(key) else { return Vec::new() };
        // What the file asks for that would be installed: another processor's may be older
        // and ask for less.
        let asked = self.file(&app).and_then(|file| file.permissions.as_ref()).or(app.permissions.as_ref());
        asked.map(|asked| crate::safety::of_click(asked)).unwrap_or_default()
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let app = self.package(key)?;
        let Some(file) = self.file(&app) else { return Ok(Vec::new()) };
        Ok(vec![Release {
            version: file.version.clone(),
            published: file.created_date.clone().unwrap_or_default().chars().take(10).collect(),
            prerelease: false,
            // (Counted for one processor's file of one version: a well-used app would
            // read "53 downloads". The page gives those of the app as a whole.)
            downloads: None,
            notes: app.changelog.clone().unwrap_or_default(),
            assets: vec![Asset {
                name: format!("{}_{}_{}.click", app.id, file.version, file.architecture), // (not shown)
                size: file.size.unwrap_or(0),
                url: file.download_url.clone().unwrap_or_default(),
                digest: file
                    .download_sha512
                    .as_deref()
                    .filter(|sum| !sum.is_empty())
                    .map(|sum| format!("sha512:{sum}")), // (not shown)
                info: Some(AssetInfo {
                    format: Format::Click,
                    os: TargetOs::Known(Os::Linux),
                    // (Chosen above: a file for this processor, or for any.)
                    arch: TargetArch::Any,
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
