//! Flatpak stores the person added: places beside Flathub that publish Flatpak apps
//! (a desktop's test builds, a maker's or a company's own).
//!
//! Flatpak calls such a place a remote. Its makers publish a small file that
//! describes it (`.flatpakrepo`: <https://docs.flatpak.org/en/latest/hosting-a-repository.html>),
//! with its address and the key it signs with. Crumpet reads that file and shows the
//! person what it says ([`read`]); once they agree, Flatpak itself is told of the
//! place, for this person alone, so no password is needed (`install::flatpak`). From
//! then on Flatpak fetches its catalog, checks every signature, and installs and
//! updates its apps. All this module does afterwards is read what Flatpak keeps.
//!
//! An app here is `flatpak:<remote>/<app id>`, and is always from the store it was
//! found in: never put together with the app of that id on Flathub, which is
//! somebody else's build of it.
//!
//! What a store has to have to be added at all: an `https://` address and a key.
//! Without a key nothing says who made what comes from it.
//!
//! [Run for real with Flathub Beta and Flatpak 1.14.6 on 2026-12-24: added, searched,
//! installed from and removed.]

use super::Source;
use crate::appstream::component::{self, Component};
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::model::{valid_key, AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Arch, Os, Platform};
use crate::told::Told;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// What the address of an asset begins with when it comes from a Flatpak remote that
/// is not Flathub: the remote's name follows, then what to install from it.
pub const REMOTE: &str = "flatpak-remote:"; // (not shown)

/// How often a store's catalog is fetched again, at most.
const ASK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// A store the person added: what a client keeps of it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Added {
    /// What Flatpak calls it on this device, and app ids with it.
    pub remote: String,
    pub name: String,
    pub address: String,
    /// The fingerprint of the key it signs with.
    pub fingerprint: String,
    /// Switched off: its apps are in no search and on no page of lists. One can still be
    /// opened by its link, and what is installed from it still gets its updates.
    pub off: bool,
    /// Flatpak knew it before the person added it here, so it stays Flatpak's when they
    /// take it out here.
    pub was_here: bool,
}

/// What a store's `.flatpakrepo` file says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Described {
    pub name: String,
    pub about: String,
    pub homepage: String,
    pub address: String,
    /// The key, as it is written in the file.
    pub key: String,
    pub fingerprint: String,
}

/// Is this the text of a `.flatpakrepo` file?
pub fn is_description(text: &str) -> bool {
    text.trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .is_some_and(|line| line == "[Flatpak Repo]") // (not shown)
}

/// The fields of one group of a key file (`[Flatpak Repo]`, `[Context]`), as written.
fn group<'a>(text: &'a str, name: &str) -> Vec<(&'a str, &'a str)> {
    let mut inside = false;
    let mut fields = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) == Some(name);
        } else if inside && !line.starts_with('#') {
            fields.extend(line.split_once('=').map(|(key, value)| (key.trim(), value.trim())));
        }
    }
    fields
}

/// What a field says. Where it is written twice the last one holds, as it does for
/// Flatpak, which reads these files with GLib: anything else would have the person shown
/// one thing and Flatpak told another.
fn field<'a>(fields: &[(&'a str, &'a str)], key: &str) -> Option<&'a str> {
    fields.iter().rfind(|(name, _)| *name == key).map(|(_, value)| *value)
}

/// One packet of a binary OpenPGP key: its kind, what is in it, and what follows it
/// (RFC 4880, 4.2). None for one whose length is not said in front, which no key has.
fn packet(key: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let tag = *key.first()?;
    if tag & 0x80 == 0 {
        return None;
    }
    let number = |from: usize, len: usize| {
        Some(key.get(from..from + len)?.iter().fold(0usize, |sum, byte| sum << 8 | usize::from(*byte)))
    };
    let (kind, len, start) = match tag & 0x40 {
        0 => match tag & 3 {
            0 => (tag >> 2 & 15, number(1, 1)?, 2),
            1 => (tag >> 2 & 15, number(1, 2)?, 3),
            2 => (tag >> 2 & 15, number(1, 4)?, 5),
            _ => return None,
        },
        _ => match number(1, 1)? {
            short @ 0..=191 => (tag & 63, short, 2),
            first @ 192..=223 => (tag & 63, ((first - 192) << 8) + number(2, 1)? + 192, 3),
            255 => (tag & 63, number(2, 4)?, 6),
            _ => return None,
        },
    };
    let end = usize::checked_add(start, len)?;
    Some((kind, key.get(start..end)?, &key[end..]))
}

/// The fingerprint of a binary OpenPGP key, as `gpg` shows it: forty capital hex digits.
/// Only version 4 keys, which is what everyone signs with (RFC 4880, 12.2: the SHA-1 of
/// 0x99, the length, and the key's own packet). None where it is more than one key:
/// Flatpak would trust each of them, and only one can be shown and compared. So only what
/// belongs to one key may follow it: a second can also come packed, or as a secret one.
fn fingerprint(key: &[u8]) -> Option<String> {
    const PUBLIC_KEY: u8 = 6;
    /// Signatures, names, subkeys, pictures.
    const PARTS_OF_ONE: [u8; 4] = [2, 13, 14, 17];
    let (kind, first, mut rest) = packet(key)?;
    if kind != PUBLIC_KEY || first.first() != Some(&4) {
        return None;
    }
    while !rest.is_empty() {
        let (kind, _, after) = packet(rest)?;
        if !PARTS_OF_ONE.contains(&kind) {
            return None;
        }
        rest = after;
    }
    use sha1::Digest;
    let mut sum = sha1::Sha1::new();
    sum.update([0x99]);
    sum.update(u16::try_from(first.len()).ok()?.to_be_bytes());
    sum.update(first);
    Some(crate::http::hex(&sum.finalize()).to_uppercase())
}

/// Read a store's `.flatpakrepo` file, and refuse one that could not be added safely.
pub fn read(text: &str) -> Result<Described> {
    let fields = group(text, "Flatpak Repo"); // (not shown)
    let said = |key: &str| {
        let value = field(&fields, key).unwrap_or_default();
        value.chars().filter(|c| !c.is_control()).take(400).collect::<String>().trim().to_string()
    };
    let address = said("Url").trim_end_matches('/').to_string();
    if !crate::source::own::valid_address(&address) || !address.starts_with("https://") {
        return Err(Told::new("This store can't be added.")
            .detail(
                "Its file gives no address that starts with https://. Crumpet Market adds a Flatpak store only at such an address.",
            )
            .into());
    }
    if address == "https://dl.flathub.org/repo" {
        return Err(Told::new("Crumpet Market already has Flathub.")
            .detail("Its apps are in every search. Flathub can be switched on and off under Plugins.")
            .into());
    }
    // (Not through `said`, which cuts long texts short.)
    let key = field(&fields, "GPGKey").unwrap_or_default().to_string(); // (not shown)
    if key.is_empty() {
        return Err(Told::new("This store doesn't sign its apps, so it can't be added.")
            .detail("Its file names no key. Without one, nothing shows that an app really comes from this store.")
            .into());
    }
    let fingerprint = crate::b64::decode(&key).and_then(|key| fingerprint(&key)).ok_or_else(|| {
        Error::from(Told::new("This store's key can't be read, so it can't be added.").detail(
            "Its file holds a key Crumpet Market can't make sense of, or more than one. Ask whoever runs the store.",
        ))
    })?;
    let host = address.trim_start_matches("https://").split('/').next().unwrap_or("").to_string();
    let homepage = Some(said("Homepage")).filter(|page| page.starts_with("https://")).unwrap_or_default();
    Ok(Described {
        name: Some(said("Title").chars().take(60).collect::<String>()).filter(|name| !name.is_empty()).unwrap_or(host),
        about: Some(said("Comment")).filter(|text| !text.is_empty()).unwrap_or_else(|| said("Description")),
        homepage,
        address,
        key,
        fingerprint,
    })
}

impl Described {
    /// The file Flatpak is given: only what was read here and shown to the person,
    /// so that nothing else in the store's own file takes effect unseen.
    pub fn written(&self) -> String {
        let mut text = format!("[Flatpak Repo]\nTitle={}\nUrl={}\n", self.name, self.address); // (not shown)
        for (key, value) in [("Homepage", &self.homepage), ("Comment", &self.about)] {
            if !value.is_empty() {
                text.push_str(&format!("{key}={value}\n")); // (not shown)
            }
        }
        text.push_str(&format!("GPGKey={}\n", self.key)); // (not shown)
        text
    }

    /// What to keep of it once the person has agreed. It is named so that no other
    /// place Flatpak knows on this device has that name: adding would then do
    /// nothing, and its apps would come from the other.
    pub fn accept(&self, roots: &[PathBuf]) -> Added {
        let taken: Vec<String> = roots.iter().flat_map(|root| remotes(root)).map(|remote| remote.name).collect();
        let plain = super::own::slug(&self.name);
        let named = |n: usize| if n == 1 { plain.clone() } else { format!("{plain}-{n}") };
        let free = |name: &String| !taken.contains(name) && !["flathub", "fedora"].contains(&name.as_str());
        Added {
            remote: (1..).map(named).find(free).unwrap_or(plain.clone()),
            name: self.name.clone(),
            address: self.address.clone(),
            fingerprint: self.fingerprint.clone(),
            off: false,
            was_here: false,
        }
    }
}

/// A place one of Flatpak's installations knows (`<root>/repo/config`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    pub address: String,
    pub title: String,
    /// Flatpak was told not to check what comes from it.
    pub unchecked: bool,
}

/// The places this installation of Flatpak knows.
pub fn remotes(root: &Path) -> Vec<Remote> {
    let Ok(config) = std::fs::read_to_string(root.join("repo").join("config")) else { return Vec::new() };
    let names = config.lines().filter_map(|line| line.trim().strip_prefix("[remote \"")?.strip_suffix("\"]"));
    names
        .map(|name| {
            let fields = group(&config, &format!("remote \"{name}\"")); // (not shown)
            let said = |key: &str| field(&fields, key).unwrap_or_default().to_string();
            let unchecked = said("gpg-verify").eq_ignore_ascii_case("false") || said("gpg-verify") == "0"; // (not shown)
            Remote { name: name.to_string(), address: said("url"), title: said("xa.title"), unchecked }
        })
        .collect()
}

/// What a store is called, by the name Flatpak has for it on this device.
pub fn title(roots: &[PathBuf], remote: &str) -> String {
    let known = roots.iter().flat_map(|root| remotes(root)).find(|known| known.name == remote);
    known.map(|known| known.title).filter(|title| !title.is_empty()).unwrap_or_else(|| remote.to_string())
}

/// The place an installed Flatpak app came from, by Flatpak's name for it. It is the
/// first thing in the file Flatpak keeps beside the app (`deploy`, a GVariant that
/// begins with it), which anybody may read and which costs no run of Flatpak.
pub fn origin(roots: &[PathBuf], id: &str) -> Option<String> {
    if !valid_key(SourceKind::Flathub, id) {
        return None;
    }
    // The person's own copy is the one Flatpak starts where there are two.
    roots.iter().rev().find_map(|root| origin_of(&root.join("app").join(id).join("current")))
}

/// Where one branch of an app, in this folder, came from.
fn origin_of(branch: &Path) -> Option<String> {
    use std::io::Read;
    let mut start = Vec::new();
    std::fs::File::open(branch.join("active/deploy")).ok()?.take(300).read_to_end(&mut start).ok()?;
    let end = start.iter().position(|byte| *byte == 0)?;
    String::from_utf8(start[..end].to_vec()).ok().filter(|name| !name.is_empty())
}

/// Where every copy of an app (`kind` is "app"), or of an add-on ("runtime"), in this installation came from: it can have several
/// branches of one, each from another place, of which `current` is the one started.
pub(super) fn origins(root: &Path, kind: &str, id: &str) -> Vec<String> {
    let app = root.join(kind).join(id);
    let inside = |folder: &Path| std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    // (By processor, then by branch.)
    let branches = inside(&app).flat_map(|processor| inside(&processor).collect::<Vec<_>>());
    std::iter::once(app.join("current")).chain(branches).filter_map(|branch| origin_of(&branch)).collect()
}

/// The app's id among the stores the person added, for one Flatpak installed: `None`
/// where it is from Flathub or anywhere else.
pub fn id_of_installed(roots: &[PathBuf], stores: &[Added], id: &str) -> Option<AppId> {
    let from = origin(roots, id)?;
    stores
        .iter()
        .any(|store| store.remote == from)
        .then(|| AppId::new(SourceKind::FlatpakStore, format!("{from}/{id}")))
}

/// The remote and what to install from it, where an asset comes from one of these
/// stores (and not from Flathub or Fedora's own).
pub fn asset_from(asset: &Asset) -> Option<(&str, &str)> {
    if asset.url.starts_with(super::flathub::FEDORA_REMOTE) {
        return None;
    }
    asset.url.strip_prefix(REMOTE)?.split_once('/')
}

/// Have a program say what it says in English, for its words are read here. Only its
/// messages: Flatpak also goes by the person's language to choose which translations
/// to fetch, and with `LC_ALL` set to English it fetches every language there is.
fn in_english(command: &mut std::process::Command) {
    if let Some(all) = std::env::var_os("LC_ALL").filter(|all| !all.is_empty()) {
        command.env("LANG", all);
    }
    command.env_remove("LC_ALL").env("LC_MESSAGES", "C").env("LC_NUMERIC", "C");
}

/// What is held of each app for a search and for lists.
#[derive(Debug, Clone)]
struct Row {
    summary: AppSummary,
    /// What a search looks in, in small letters.
    words: String,
    updated: String,
    /// Where its entry is in the catalog.
    at: std::ops::Range<usize>,
}

/// One store's catalog as it was last read: which copy, in which language, and its apps.
type Kept = (PathBuf, String, Arc<Vec<Row>>);

/// What Flatpak itself says of one app: its permissions, and its sizes in bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Asked {
    permissions: Option<String>,
    download: u64,
    installed: u64,
}

/// When a store's catalog was fetched last in this run, and whether it came.
type Refreshed = Arc<Mutex<Option<(Instant, bool)>>>;

pub struct FlatpakStores {
    stores: Vec<Added>,
    program: PathBuf,
    roots: Vec<PathBuf>,
    arch: Arch,
    language: Arc<RwLock<String>>,
    kept: Mutex<HashMap<String, Kept>>,
    asked: Mutex<HashMap<String, Asked>>,
    /// The stores whose catalog was asked for on being asked whether it is from now, when,
    /// and whether it came.
    refreshed: Mutex<HashMap<String, Refreshed>>,
}

/// How long a store whose catalog did not come is left alone.
const AGAIN_AFTER: Duration = Duration::from_secs(60);
/// How long fetching a store's catalog may take.
const REFRESH_WITHIN: Duration = Duration::from_secs(3 * 60);

/// A processor as Flatpak names it.
fn arch_name(arch: Arch) -> &'static str {
    match arch {
        Arch::X86_64 => "x86_64",
        Arch::Aarch64 => "aarch64",
        Arch::X86 => "i386",
        Arch::Arm32 => "arm",
        Arch::Riscv64 => "riscv64",
    }
}

/// "102.7 MB" in bytes, as Flatpak writes sizes (GLib's: thousands, and a space that
/// does not break).
fn bytes(said: &str) -> u64 {
    let said = said.replace(['\u{a0}', '\u{202f}'], " ");
    let mut parts = said.split_whitespace();
    let number = parts.next().and_then(|n| n.replace(',', ".").parse::<f64>().ok()).unwrap_or(0.0);
    let unit = match parts.next().unwrap_or("") {
        "kB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        _ => 1.0,
    };
    (number * unit) as u64
}

impl FlatpakStores {
    /// `program` is Flatpak, and `roots` its installations.
    pub fn new(
        stores: Vec<Added>,
        program: PathBuf,
        roots: Vec<PathBuf>,
        arch: Arch,
        language: Arc<RwLock<String>>,
    ) -> FlatpakStores {
        // (A name out of a settings file ends up in a path and on a command line.)
        let stores = stores.into_iter().filter(|store| valid_remote(&store.remote)).collect();
        FlatpakStores {
            stores,
            program,
            roots,
            arch,
            language,
            kept: Mutex::default(),
            asked: Mutex::default(),
            refreshed: Mutex::default(),
        }
    }

    fn language(&self) -> String {
        self.language.read().map(|language| language.clone()).unwrap_or_default()
    }

    /// Where Flatpak keeps this store's catalog, in the installation that has it.
    fn folder(&self, remote: &str) -> Option<PathBuf> {
        let folder = |root: &PathBuf| root.join("appstream").join(remote).join(arch_name(self.arch));
        self.roots.iter().rev().map(folder).find(|folder| folder.join("active").is_dir())
    }

    fn catalog_text(active: &Path) -> Option<String> {
        let read = |name: &str| crate::appstream::read_maybe_gz(&active.join(name));
        read("appstream.xml").or_else(|| read("appstream.xml.gz"))
    }

    /// The store's apps, from the copy of its catalog on this device: read once, and
    /// again only when Flatpak has fetched another or the language changed.
    fn rows(&self, store: &Added) -> Option<(PathBuf, Arc<Vec<Row>>)> {
        // `active` is a link to a folder named for the copy.
        let active = std::fs::canonicalize(self.folder(&store.remote)?.join("active")).ok()?;
        let language = self.language();
        let mut kept = self.kept.lock().unwrap();
        if let Some((copy, spoken, rows)) = kept.get(&store.remote) {
            if *copy == active && *spoken == language {
                return Some((active, rows.clone()));
            }
        }
        let text = FlatpakStores::catalog_text(&active)?;
        let mut rows: Vec<Row> = component::apps(&text)
            .filter_map(|entry| {
                let app = Component::read(entry, &language)?;
                if !valid_key(SourceKind::Flathub, &app.id) {
                    return None;
                }
                let start = entry.as_ptr() as usize - text.as_ptr() as usize;
                let words = [&app.name, &app.id, &app.summary, &app.developer].map(|s| s.to_lowercase()).join(" ")
                    + " "
                    + &app.keywords.join(" ").to_lowercase();
                Some(Row {
                    summary: self.summary_of(store, &app, &active),
                    words,
                    updated: app.versions.first().map(|v| v.date.clone()).unwrap_or_default(),
                    at: start..start + entry.len(),
                })
            })
            .collect();
        // One app a store has in two versions is listed once, as its first.
        let mut seen = std::collections::HashSet::new();
        rows.retain(|row| seen.insert(row.summary.id.key.clone()));
        let rows = Arc::new(rows);
        kept.insert(store.remote.clone(), (active.clone(), language, rows.clone()));
        Some((active, rows))
    }

    fn summary_of(&self, store: &Added, app: &Component, active: &Path) -> AppSummary {
        let id = AppId::new(SourceKind::FlatpakStore, format!("{}/{}", store.remote, app.id));
        let mut summary = AppSummary::new(id, app.name.clone());
        summary.summary = app.summary.clone();
        summary.author = app.developer.clone();
        summary.license = app.license.clone();
        summary.version = app.versions.first().map(|v| v.version.clone());
        summary.origin = Some(store.name.clone());
        summary.controls = app.controls;
        summary.min_age = app.min_age;
        summary.adult = app.min_age.is_some_and(|age| age >= 18);
        // Many a store publishes its icons only within its catalog.
        summary.icon_url = app.icon_url.clone().or_else(|| {
            let files =
                ["128x128", "64x64"].map(|size| active.join("icons").join(size).join(format!("{}.png", app.id)));
            files.into_iter().find(|file| file.is_file()).map(|file| format!("file://{}", file.display()))
            // (not shown)
        });
        for (kind, url) in &app.urls {
            match kind.as_str() {
                "homepage" => summary.homepage = url.clone(),                 // (not shown)
                "bugtracker" => summary.links.push(("bugs", url.clone())),    // (not shown)
                "donation" => summary.links.push(("donate", url.clone())),    // (not shown)
                "vcs-browser" => summary.links.push(("source", url.clone())), // (not shown)
                "help" => summary.links.push(("help", url.clone())),          // (not shown)
                _ => {}
            }
        }
        crate::categories::map::file_freedesktop(&mut summary, &app.categories);
        summary
    }

    /// Marked as installed where it is, which changes while the catalog does not.
    fn as_it_is(&self, row: &Row) -> AppSummary {
        let mut app = row.summary.clone();
        if let Some((remote, id)) = app.id.key.split_once('/') {
            if origin(&self.roots, id).as_deref() == Some(remote) {
                app.installed_version = Some("installed".to_string()); // (not shown)
            }
        }
        app
    }

    fn store(&self, key: &str) -> Result<&Added> {
        let gone = || Error::NotFound(format!("“{key}” isn't from a store you have in Crumpet Market."));
        let (remote, _) = Some(key)
            .filter(|key| valid_key(SourceKind::FlatpakStore, key))
            .ok_or_else(gone)?
            .split_once('/')
            .ok_or_else(gone)?;
        self.stores.iter().find(|store| store.remote == remote).ok_or_else(gone)
    }

    fn row(&self, key: &str) -> Result<(PathBuf, Row)> {
        let store = self.store(key)?;
        let (active, rows) = self.rows(store).ok_or_else(|| {
            Error::NotFound(format!(
                "The list of apps from {} isn't on this device yet. Try again in a moment.",
                store.name
            ))
        })?;
        let row = rows.iter().find(|row| row.summary.id.key == key).cloned();
        let row = row.ok_or_else(|| Error::NotFound(format!("{} no longer has this app.", store.name)))?;
        Ok((active, row))
    }

    /// Is the copy of its catalog here more than a day old?
    fn due(&self, remote: &str) -> bool {
        let asked = self.folder(remote).map(|folder| folder.join(".timestamp"));
        let age = asked.and_then(|file| std::fs::metadata(file).ok()?.modified().ok()?.elapsed().ok());
        age.is_none_or(|age| age > ASK_EVERY)
    }

    /// Everything the catalog says of one app.
    fn whole(&self, key: &str) -> Result<Component> {
        let (active, row) = self.row(key)?;
        FlatpakStores::catalog_text(&active)
            .and_then(|text| Component::read(text.get(row.at)?, &self.language()))
            .ok_or_else(|| Error::NotFound(format!("“{key}” could not be read from the store's catalog.")))
    }

    /// The name Flatpak installs the app by. A store may have an app in two branches,
    /// and Flatpak would ask which; its catalog says which one it lists.
    fn whole_name(app: &Component) -> String {
        let named = app.flatpak.as_deref().filter(|whole| {
            let parts: Vec<&str> = whole.split('/').collect();
            let plain = |part: &&str| !part.is_empty() && !part.starts_with(['-', '.']);
            parts.len() == 4 && parts[0] == "app" && parts[1] == app.id && parts.iter().all(plain)
        });
        named.unwrap_or(&app.id).to_string()
    }

    fn says(&self, args: &[&str]) -> Option<String> {
        let mut command = std::process::Command::new(&self.program);
        in_english(&mut command);
        let out =
            command.args(args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// Ask Flatpak what the catalog does not say. Two small requests, once a run.
    fn ask(&self, key: &str) -> Asked {
        if let Some(known) = self.asked.lock().unwrap().get(key) {
            return known.clone();
        }
        let (Ok(app), Ok(store)) = (self.whole(key), self.store(key)) else { return Asked::default() };
        let whole = FlatpakStores::whole_name(&app);
        let info = |more: &[&str]| {
            let mut args = vec!["remote-info", "--user"];
            args.extend(more);
            args.extend([store.remote.as_str(), whole.as_str()]);
            self.says(&args)
        };
        let (permissions, facts) = std::thread::scope(|scope| {
            let permissions = scope.spawn(|| info(&["--show-metadata"]));
            (permissions.join().ok().flatten(), info(&[]))
        });
        let size = |name: &str| {
            let facts = facts.as_deref().unwrap_or("");
            facts.lines().find_map(|line| line.trim().strip_prefix(name)).map_or(0, bytes)
        };
        let asked = Asked { download: size("Download:"), installed: size("Installed:"), permissions }; // (not shown)
        if asked.permissions.is_some() {
            self.asked.lock().unwrap().insert(key.to_string(), asked.clone());
        }
        asked
    }

    fn lists(&self) -> Vec<(&Added, Vec<AppSummary>)> {
        let of = |store| {
            let (_, rows) = self.rows(store)?;
            let mut rows: Vec<&Row> = rows.iter().collect();
            rows.sort_by(|a, b| b.updated.cmp(&a.updated));
            Some((store, rows.into_iter().map(|row| self.as_it_is(row)).collect()))
        };
        self.stores.iter().filter(|store| !store.off).filter_map(of).collect()
    }
}

/// A name Flatpak may have for a remote, which is neither a path nor an option.
pub fn valid_remote(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 40
        && !name.starts_with(['-', '.'])
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

impl Source for FlatpakStores {
    fn kind(&self) -> SourceKind {
        SourceKind::FlatpakStore
    }

    fn available_on(&self, platform: &Platform) -> bool {
        platform.os == Os::Linux
            && platform.linux.as_ref().is_some_and(|linux| linux.flatpak)
            && !self.stores.is_empty()
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        self.search_in_full(query, limit).map(|(hits, _)| hits)
    }

    /// (Not in full where a store's catalog has not been fetched yet, or cannot be read, or
    /// where one has more of that name than were asked for.)
    fn search_in_full(&self, query: &str, limit: usize) -> Result<(Vec<AppSummary>, bool)> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return Ok((Vec::new(), true));
        }
        let on: Vec<_> = self.stores.iter().filter(|store| !store.off).collect();
        let catalogs: Vec<_> = on.iter().filter_map(|store| self.rows(store)).collect();
        let named = |row: &&Row| words.iter().all(|word| row.summary.name.to_lowercase().contains(word.as_str()));
        let of_that_name: usize = catalogs.iter().map(|(_, rows)| rows.iter().filter(named).count()).sum();
        let in_full = catalogs.len() == on.len() && of_that_name * catalogs.len() <= limit;
        let found = catalogs.iter().map(|(_, rows)| {
            let mut hits: Vec<&Row> =
                rows.iter().filter(|row| words.iter().all(|word| row.words.contains(word.as_str()))).collect();
            // By its name first; the rest only mentions it.
            hits.sort_by_key(|row| !named(row));
            hits.into_iter().take(limit).map(|row| self.as_it_is(row)).collect::<Vec<_>>().into_iter()
        });
        Ok((super::in_turn(found.collect()).take(limit).collect(), in_full))
    }

    /// Flatpak fetches a store's catalog when told to, and otherwise only now and then:
    /// told here, once a day at most.
    fn warm_up(&self) {
        let due: Vec<String> = self
            .stores
            .iter()
            .filter(|store| !store.off && self.due(&store.remote))
            .map(|store| store.remote.clone())
            .collect();
        if due.is_empty() {
            return;
        }
        let program = self.program.clone();
        std::thread::spawn(move || {
            for remote in due {
                let _ = refresh(&program, &remote);
            }
        });
    }

    fn up_to_date(&self, key: &str) -> Result<()> {
        let store = self.store(key)?;
        if !self.due(&store.remote) {
            return Ok(());
        }
        // (Held while Flatpak fetches: several of a store's apps are asked about at once.
        // One store at a time, so that a slow one holds up only its own.)
        let of_store =
            self.refreshed.lock().unwrap_or_else(|e| e.into_inner()).entry(store.remote.clone()).or_default().clone();
        let mut refreshed = of_store.lock().unwrap_or_else(|e| e.into_inner());
        let came =
            match refreshed.as_ref().filter(|(at, came)| at.elapsed() < if *came { ASK_EVERY } else { AGAIN_AFTER }) {
                Some((_, came)) => *came,
                None => {
                    let came = refresh(&self.program, &store.remote);
                    *refreshed = Some((Instant::now(), came));
                    came
                }
            };
        match came {
            true => Ok(()),
            false => Err(Error::Network(format!("The list of apps from {} could not be fetched.", store.name))),
        }
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let (_, row) = self.row(key)?;
        let mut app = self.as_it_is(&row);
        app.space = Some(self.ask(key).installed).filter(|size| *size > 0);
        Ok(app)
    }

    /// (What each is called and its version is in the catalog: Flatpak is not asked.)
    fn versions(&self, keys: &[String]) -> Vec<(String, String)> {
        keys.iter().filter_map(|key| Some((key.clone(), self.row(key).ok()?.1.summary.version?))).collect()
    }

    fn names(&self, keys: &[String]) -> Vec<(String, String)> {
        keys.iter().filter_map(|key| Some((key.clone(), self.row(key).ok()?.1.summary.name))).collect()
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let store = self.store(key)?;
        let app = self.whole(key)?;
        let asset = Asset {
            name: app.id.clone(),
            size: self.ask(key).download,
            url: format!("{REMOTE}{}/{}", store.remote, FlatpakStores::whole_name(&app)),
            digest: None,
            info: Some(AssetInfo {
                format: Format::FlathubApp,
                os: TargetOs::Known(Os::Linux),
                // The catalog read is the one for this processor.
                arch: TargetArch::One(self.arch),
                libc: None,
                tv: false,
                debug: false,
                android: None,
            }),
            adds_source: None,
            classic: false,
        };
        let release = |version: component::Version, assets| Release {
            version: version.version,
            published: version.date,
            prerelease: false,
            downloads: None,
            notes: version.notes,
            assets,
        };
        // Only the newest can be installed; when the others came out says how often
        // the app is worked on.
        let mut versions = app.versions.into_iter().take(13);
        let newest =
            versions.next().unwrap_or(component::Version { version: "latest".to_string(), ..Default::default() }); // (not shown)
        let earlier: Vec<Release> = versions.map(|version| release(version, Vec::new())).collect();
        Ok(std::iter::once(release(newest, vec![asset])).chain(earlier).collect())
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        Ok(Some(self.whole(key)?.description).filter(|text| !text.is_empty()))
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        self.whole(key).map(|app| app.screenshots).unwrap_or_default()
    }

    fn tags(&self, key: &str) -> Vec<String> {
        self.whole(key).map(|app| app.categories.into_iter().chain(app.keywords).collect()).unwrap_or_default()
    }

    fn safety(&self, key: &str) -> Vec<crate::safety::Fact> {
        // Nothing is said of an app whose permissions could not be read.
        let Some(said) = self.ask(key).permissions else { return Vec::new() };
        let context = group(&said, "Context");
        let list = |key: &str| -> Vec<String> {
            let value = field(&context, key).unwrap_or_default();
            value.split(';').filter(|entry| !entry.is_empty()).map(str::to_string).collect()
        };
        // Who in the person's session it may give orders to ("see" only looks).
        let talks: Vec<String> = group(&said, "Session Bus Policy") // (not shown)
            .into_iter()
            .filter(|(_, how)| ["talk", "own"].contains(how)) // (not shown)
            .map(|(name, _)| name.to_string())
            .collect();
        let id = key.split_once('/').map_or(key, |(_, id)| id);
        crate::safety::of_flatpak(id, &list("filesystems"), &list("devices"), &list("shared"), &list("sockets"), &talks)
    }

    fn lists_kind(&self, key: &str) -> bool {
        let holds = |rows: &Vec<Row>| rows.iter().any(|row| row.summary.categories.contains(&key));
        // (Only what has been read: this is asked by the thread that draws.)
        self.kept.try_lock().is_ok_and(|kept| kept.values().any(|(_, _, rows)| holds(rows)))
    }

    fn browse(&self, key: &str, game: Option<&str>, limit: usize) -> Option<super::Browsed> {
        let of_kind =
            |app: &AppSummary| app.categories.contains(&key) && game.is_none_or(|wanted| app.game_kind == Some(wanted));
        let lists = self.lists().into_iter().map(|(_, apps)| apps.into_iter().filter(of_kind).collect::<Vec<_>>());
        let apps: Vec<AppSummary> = super::in_turn(lists.map(Vec::into_iter).collect()).take(limit).collect();
        (!apps.is_empty()).then(|| super::Browsed { order: "Newest in the stores you added".to_string(), apps })
    }

    /// Each store is a row on the home page, under its own name: what it changed last.
    fn collections(&self, limit: usize) -> Vec<(String, Vec<AppSummary>)> {
        let lists = self.lists().into_iter();
        lists
            .map(|(store, mut apps)| {
                apps.truncate(limit);
                (store.name.clone(), apps)
            })
            .filter(|(_, apps)| !apps.is_empty())
            .collect()
    }

    fn origins(&self) -> Vec<String> {
        self.stores.iter().filter(|store| !store.off).map(|store| store.name.clone()).collect()
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::FlathubApp.label())
    }
}

/// Have Flatpak fetch a store's catalog now. It changes nothing that is installed.
pub fn refresh(program: &Path, remote: &str) -> bool {
    refresh_within(program, remote, REFRESH_WITHIN)
}

/// The same, stopping Flatpak where it takes longer: it waits for a server that stalls
/// as long as that likes.
fn refresh_within(program: &Path, remote: &str, limit: Duration) -> bool {
    if !valid_remote(remote) {
        return false;
    }
    let mut command = std::process::Command::new(program);
    in_english(&mut command);
    let quiet = std::process::Stdio::null;
    command
        .args(["update", "--user", "--appstream", remote]) // (not shown)
        .stdin(quiet())
        .stdout(quiet())
        .stderr(quiet());
    let Ok(mut child) = command.spawn() else { return false };
    let until = Instant::now() + limit;
    while Instant::now() < until {
        match child.try_wait() {
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            ended => return ended.is_ok_and(|status| status.is_some_and(|status| status.success())),
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

#[cfg(test)]
mod tests;
