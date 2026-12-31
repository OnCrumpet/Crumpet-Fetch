//! The person's library, shared by every Crumpet client on the device: the apps they
//! got through one (and where each is), and the apps they marked to come back to. Kept
//! apart from any one client's settings, so that the accounts and installing layers
//! can use it without the settings of a store.

use crate::error::Result;
use crate::model::{names_itself, same_app, AppId, AppSummary};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// An app obtained through the store.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledApp {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub summary: String,
    pub version: String,
    /// What was installed, e.g. "AppImage · x86_64".
    #[serde(default)]
    pub label: String,
    /// File name of the asset.
    #[serde(default)]
    pub file: String,
    /// Where the store put it, when the store owns the file (AppImages, downloads).
    #[serde(default)]
    pub path: Option<String>,
    /// True when deleting `path` uninstalls the app (AppImage). Packages handed to the
    /// system installer are not ours to remove.
    #[serde(default)]
    pub store_managed: bool,
    /// The Flatpak app this became, when it was installed from a downloaded bundle:
    /// Flatpak runs and removes it by this name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub flatpak: String,
    /// The system package it became, when it was installed from a package file
    /// (`apt:google-chrome-stable`): the package manager keeps it from then on, and
    /// whether it is still there, its version, how it is started and how it is taken
    /// off are that package's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub package: String,
    /// The software source that package set up for itself (`dl.google.com`): looked
    /// for once it is taken off, to say if any of it is left.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// Seconds since the Unix epoch.
    #[serde(default)]
    pub installed_at: u64,
    /// A newer version the person chose not to be told about. Later versions are
    /// announced as usual.
    #[serde(default)]
    pub skipped_version: String,
    /// The file the store found on the computer and took on, for an app it did not
    /// install: where it is kept, and where its updates are written over it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub found_at: String,
    /// The person asked to stay at the version that is installed: no newer one is
    /// offered or installed until they say otherwise. (Installing a version by hand
    /// from its page is still theirs to do, and ends this.)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
    /// Whether it is updated with nobody asked: `None` as the setting for every app
    /// says, or always, or never, for this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_update: Option<bool>,
    /// Who published it and what its build did when it was installed, so that a
    /// change of hands is noticed before the next install (see `guard`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<crate::guard::Seen>,
    /// For extra content that was put into a game (GOG's DLC): that game's id. Its
    /// files are among the game's, and go when the game goes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub inside: String,
    /// How long it has run, in seconds, when started from the store; and when it
    /// was last started from here (seconds since the Unix epoch). Nothing is known
    /// of time it ran when started any other way.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub played: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub last_played: u64,
    /// Its source said it is for adults, when it was installed: it is then kept off
    /// the home page as anything for adults is (see `parental`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub adult: bool,
    /// How long its file was when it was put in place, and its SHA-256: kept for
    /// the store's own newer copy, which an older copy hands over to and must
    /// first know to be whole (see [`InstalledApp::file_is_whole`]).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sha256: String,
    /// Files the store placed for this app under another entry, before the two were
    /// found to be one (its project had been renamed): nothing starts them any more,
    /// and they are taken away once the entry's own file is known to be there (see
    /// `install::clear_left_behind`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_behind: Vec<String>,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// An app marked to come back to. Enough is kept to show it without the network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Favourite {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub summary: String,
    /// It came by a list (a file brought in, another device's), and its page has not
    /// been opened here yet: "Install them all" leaves it for that page where nobody
    /// vets its source, since whoever wrote the list chose it, not the person.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub brought: bool,
    /// Its source, or its entry in the library until that was removed, said it is for adults
    /// (see [`InstalledApp::adult`]): of a game from a place that is no source any more,
    /// nothing else says so (see `source::theirs`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub adult: bool,
}

impl Favourite {
    pub fn of(app: &AppSummary) -> Favourite {
        Favourite {
            id: app.id.to_string(),
            name: app.name.clone(),
            author: app.author.clone(),
            summary: app.summary.clone(),
            brought: false,
            adult: app.adult,
        }
    }
}

/// Write a file only the person can read, atomically: a crash, or the power going,
/// mid-write leaves the previous file whole, and the new one is private from the moment
/// it exists.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Named for this process: the CLI and the app may save at the same moment.
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let tmp = path.with_file_name(name);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = (|| -> Result<()> {
        let mut file = options.open(&tmp)?;
        file.write_all(bytes)?;
        // On the disk before it takes the old file's place.
        file.sync_all()?;
        Ok(())
    })();
    if let Err(e) = written.and_then(|()| std::fs::rename(&tmp, path).map_err(Into::into)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    // The rename itself on the disk too, where the system allows asking.
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        let _ = std::fs::File::open(parent).and_then(|folder| folder.sync_all());
    }
    Ok(())
}

/// Make a file only the person can read of one written before it was kept so. (Whatever
/// writes it anew uses [`write_private`].)
pub fn keep_private(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let open = |file: &std::fs::Metadata| file.is_file() && file.permissions().mode() & 0o077 != 0;
        if std::fs::symlink_metadata(path).is_ok_and(|file| open(&file)) {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

impl InstalledApp {
    /// Leave out what belongs to this device alone, for a backup moved to another:
    /// where its file is and whether deleting that removes it, the file found and
    /// taken on, the Flatpak it became, and the publisher and build seen when it was
    /// installed. Elsewhere the paths point at nothing or at something else, Open and
    /// an update would act on them, and a baseline from a file would hide a change of
    /// hands. What is lost is learnt again at the next install.
    pub fn forget_this_device(&mut self) {
        self.path = None;
        self.store_managed = false;
        self.found_at.clear();
        self.flatpak.clear();
        // The package it was installed as, by the system's own package manager: here that
        // name may be another program's, and Remove would take that one.
        self.package.clear();
        self.source.clear();
        self.inside.clear();
        self.seen = None;
        // Nor does a list from elsewhere decide what updates here with nobody asked:
        // that is said on this device, by its person. (What was kept at its version
        // stays kept: that only ever holds an update back.)
        self.auto_update = None;
        // How long something was played here, and when, is this device's own: a
        // list for another device says what is installed, not what was done.
        self.played = 0;
        self.last_played = 0;
        self.bytes = 0;
        self.sha256.clear();
        self.left_behind.clear();
    }

    /// Does nobody here look for newer versions of it? So of what is from a place that is no
    /// source any more (see [`crate::model::SourceKind::lists_nothing`]): a client leaves it
    /// out when it looks for updates, offers no choice of them, and does not say that it is up
    /// to date.
    pub fn without_updates(&self) -> bool {
        AppId::parse(&self.id).is_some_and(|id| id.source.lists_nothing())
    }

    /// Its version, to be shown; empty where what was noted down is none ("latest", "web").
    pub fn version_to_show(&self) -> &str {
        match self.without_updates() {
            true => "",
            false => &self.version,
        }
    }

    /// Did the store put a file in place for it?
    fn placed(&self) -> bool {
        self.store_managed && self.path.is_some()
    }

    /// `other` is a second entry for this same app, and goes: what the person chose
    /// there is kept, and so is what is known only there. The file it names, where
    /// the store placed one and it is not this entry's, is left behind.
    fn take_over(&mut self, other: InstalledApp) {
        if other.placed() && other.path != self.path {
            self.left_behind.extend(other.path);
        }
        self.left_behind.extend(other.left_behind);
        let own = self.path.clone();
        self.left_behind.retain(|left| Some(left) != own.as_ref());
        self.left_behind.sort();
        self.left_behind.dedup();
        self.held |= other.held;
        self.auto_update = self.auto_update.or(other.auto_update);
        self.seen = self.seen.take().or(other.seen);
        if self.skipped_version.is_empty() {
            self.skipped_version = other.skipped_version;
        }
        self.played = self.played.max(other.played);
        self.last_played = self.last_played.max(other.last_played);
    }

    pub fn new(summary: &AppSummary, version: &str, label: &str, file: &str, now: u64) -> InstalledApp {
        InstalledApp {
            id: summary.id.to_string(),
            name: summary.name.clone(),
            author: summary.author.clone(),
            summary: summary.summary.clone(),
            version: version.to_string(),
            label: label.to_string(),
            file: file.to_string(),
            path: None,
            store_managed: false,
            flatpak: String::new(),
            package: String::new(),
            source: String::new(),
            installed_at: now,
            skipped_version: String::new(),
            found_at: String::new(),
            held: false,
            seen: None,
            auto_update: None,
            inside: String::new(),
            played: 0,
            last_played: 0,
            adult: summary.adult,
            bytes: 0,
            sha256: String::new(),
            left_behind: Vec::new(),
        }
    }

    /// Keep how long the file at `path` is and what it sums to, as it is now.
    pub fn remember_file(&mut self, path: &Path) {
        if let Some((bytes, sha256)) = measured(path) {
            (self.bytes, self.sha256) = (bytes, sha256);
        }
    }

    /// Is the file still what was put in place? The power going just after a
    /// download can leave a file of the right name that is cut short or empty,
    /// though the library, written through to the disk, already names it. Where
    /// nothing was kept of it (an entry from before this was), it is taken as whole.
    pub fn file_is_whole(&self) -> bool {
        if self.sha256.is_empty() {
            return true;
        }
        let Some(path) = self.path.as_deref().map(Path::new) else { return true };
        // (Its length first: that costs nothing, and a file cut short fails it.)
        std::fs::metadata(path).is_ok_and(|file| file.len() == self.bytes)
            && measured(path).is_some_and(|(_, sha256)| sha256 == self.sha256)
    }
}

/// A file's length and SHA-256.
fn measured(path: &Path) -> Option<(u64, String)> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let (mut hasher, mut buffer, mut bytes) = (Sha256::new(), vec![0u8; 1 << 16], 0u64);
    loop {
        match file.read(&mut buffer).ok()? {
            0 => break,
            count => {
                hasher.update(&buffer[..count]);
                bytes += count as u64;
            }
        }
    }
    Some((bytes, crate::http::hex(&hasher.finalize())))
}

/// Is this what starts a Windows program set up on Linux (`Windows/<its folder>/run`)?
fn starts_in_windows(path: &str) -> bool {
    starts_in(path, "Windows") // (not shown)
}

/// Is this what starts an Android app set up on Linux (`Android/<its package>/run`)?
fn starts_in_android(path: &str) -> bool {
    starts_in(path, "Android") // (not shown)
}

fn starts_in(path: &str, folder: &str) -> bool {
    let path = Path::new(path);
    path.ends_with("run") && path.ancestors().nth(2).is_some_and(|is| is.ends_with(folder))
    // (not shown)
}

/// Have a file that was just written, and its place in its folder, on the disk
/// itself and not only in memory waiting to be written. Without this the power going
/// a moment after a download "finished" can leave a file of the right name and no
/// content, which everything written before it (the library, kept this way already)
/// then points at. As far as the system allows asking; a failure is not one of the
/// download's.
pub fn on_disk(path: &Path) {
    let _ = std::fs::File::open(path).and_then(|file| file.sync_all());
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        let _ = std::fs::File::open(parent).and_then(|folder| folder.sync_all());
    }
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// What every Crumpet client on the device shares, kept in one file of its own
/// (`library.json` in Crumpet's settings folder): what the person has, what they
/// marked, and what is kept of their accounts at other stores. A client's own
/// settings are another file, the client's (see [`Files`]).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    /// Licence agreements the person accepted for an install, and when.
    pub accepted: Vec<crate::agreements::Accepted>,
    /// What the person is signed in to with a token, key or password (see `SignIns`).
    #[serde(skip_serializing_if = "crate::account::SignIns::is_empty")]
    pub sign_ins: crate::account::SignIns,
    /// The Steam account the person signed in to, and what it owns.
    pub steam: Option<crate::account::SteamAccount>,
    /// The GOG account the person signed in to, and what it owns.
    pub gog: Option<crate::account::GogAccount>,
    /// The Epic account the person signed in to, and what it owns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub epic: Option<crate::account::EpicAccount>,
    /// The itch.io account the person signed in to, and what it owns. (Its key is in the
    /// system's keyring: see `secrets`. Written also where there is none: see `take_in`.)
    pub itch: Option<crate::account::ItchAccount>,
    /// An Amazon account the person signed in to once, until it is forgotten.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amazon: Option<crate::account::AmazonAccount>,
    pub library: Vec<InstalledApp>,
    pub favourites: Vec<Favourite>,
    /// Apps already brought in from the person's other devices.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub synced: Vec<String>,
    /// Torrents the person has brought, so that their pages are still there.
    pub torrents: Vec<crate::torrent::Torrent>,
}

/// The two files a client keeps: its own settings, and the library it shares with
/// every other Crumpet client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    pub settings: PathBuf,
    pub library: PathBuf,
}

impl Files {
    /// For the client called `client` ("store"), under Crumpet's settings folder:
    /// `<config>/<client>/settings.json` and `<config>/library.json`. A demo keeps
    /// files of its own beside them, so that it never touches the real ones.
    pub fn of(config: &Path, client: &str, demo: bool) -> Files {
        let named = |name: &str| if demo { format!("demo-{name}") } else { name.to_string() };
        Files {
            settings: config.join(client).join(named("settings.json")),
            library: config.join(named("library.json")),
        }
    }

    /// A client that was renamed keeps its settings: `<config>/<from>` becomes
    /// `<config>/<to>`, once, where the new one is not there yet (Crumpet Store's
    /// `store` became Crumpet Market's `market` in 0.10). `true` when it moved. To
    /// be called before the client's files are opened.
    pub fn move_client(config: &Path, from: &str, to: &str) -> bool {
        let (old, new) = (config.join(from), config.join(to));
        old.is_dir() && !new.exists() && std::fs::rename(&old, &new).is_ok()
    }

    /// For a settings file somewhere of its own (a test's, or one named on the
    /// command line): its library is `library.json` in the same folder.
    pub fn beside(settings: &Path) -> Files {
        Files { settings: settings.to_path_buf(), library: settings.with_file_name("library.json") }
    }

    /// Before each client had a file of its own, one file (`state.json`, in Crumpet's
    /// settings folder) held a store's settings and the library together. It becomes
    /// this client's settings file, and the client shares the library out of it when
    /// it opens it. Once: nothing happens where the settings file is there already.
    pub fn take_over_the_old_file(&self, config: &Path, demo: bool) {
        let old = config.join(if demo { "demo-state.json" } else { "state.json" });
        if old.is_file() && !self.settings.exists() {
            if let Some(folder) = self.settings.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            let _ = std::fs::rename(old, &self.settings);
        }
    }
}

/// What `export` writes and `import` reads: the library and favourites, no settings
/// (the file is meant to be shared or moved, and settings can hold a token).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Backup {
    /// (Written as `bilby_backup` up to 0.7: such a file is still read.)
    #[serde(alias = "bilby_backup")]
    pub crumpet_backup: u32,
    pub library: Vec<InstalledApp>,
    pub favourites: Vec<Favourite>,
}

/// What became of the file when the state was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opened {
    /// It was read.
    Read,
    /// There was none: a first start.
    Fresh,
    /// It was not a state, and was moved here; the state is fresh.
    SetAside(PathBuf),
    /// It is there and could not be read, for this reason. It must not be saved over.
    Unreadable(String),
}

pub(crate) fn corrupt_path(path: &Path, now: u64) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".corrupt-{now}"));
    path.with_file_name(name)
}

/// Read one of the two files. `Ok(None)` where it is not there. A file that is there
/// but cannot be read is left alone, and one that reads but is not what it should be
/// is set aside under a name with the time in it; either way what to say comes back.
pub fn read<T: serde::de::DeserializeOwned>(path: &Path) -> std::result::Result<Option<T>, Opened> {
    let text = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(Opened::Unreadable(e.to_string())),
    };
    match serde_json::from_slice::<T>(&text) {
        Ok(read) => Ok(Some(read)),
        Err(_) => {
            let aside = corrupt_path(path, now_unix());
            Err(match std::fs::rename(path, &aside) {
                Ok(()) => Opened::SetAside(aside),
                Err(e) => Opened::Unreadable(e.to_string()),
            })
        }
    }
}

impl Library {
    /// Read the shared library from `path`, with what went wrong where something did
    /// (see [`Opened`]): a file that cannot be read must not be saved over.
    pub fn open(path: &Path) -> (Library, Opened) {
        let (mut library, opened) = match read::<Library>(path) {
            Ok(Some(library)) => (library, Opened::Read),
            Ok(None) => (Library::default(), Opened::Fresh),
            Err(wrong) => (Library::default(), wrong),
        };
        library.settle();
        (library, opened)
    }

    /// Does the file at `path` still say what an earlier version wrote, where opening
    /// it says something else (see [`Library::settle`])? Then it is worth saving as it
    /// was opened: an older copy of a client reads the file as it stands, and one that
    /// finds the store there twice starts the wrong one.
    pub fn unsettled(path: &Path) -> bool {
        let Ok(text) = std::fs::read(path) else { return false };
        // A key an earlier version left in a torrent's address is gone from what was
        // read, and is to go from the file too.
        let keys = serde_json::from_slice::<serde_json::Value>(&text).is_ok_and(|raw| {
            let torrents = raw["torrents"].as_array().map(Vec::as_slice).unwrap_or_default();
            let mut files = torrents.iter().filter_map(|torrent| torrent["file"].as_str());
            files.any(|file| crate::torrent::without_key(file) != file)
        });
        let read = serde_json::from_slice::<Library>(&text).ok();
        read.is_some_and(|read| {
            if keys {
                return true;
            }
            let mut settled = read.clone();
            settled.settle();
            settled != read
        })
    }

    /// What every opening does to what was read, wherever it was read from: torrents
    /// known again, entries that moved home following there, and none twice.
    pub fn settle(&mut self) {
        // At most what a person would ever bring by hand; then known again.
        self.torrents.truncate(500);
        for torrent in &self.torrents {
            if crate::torrent::valid_hash(&torrent.hash) {
                crate::torrent::remember(torrent.clone());
            }
        }
        self.follow_moves();
        self.merge_duplicates();
    }

    /// Write atomically, private to the person from the moment the file exists.
    pub fn save(&self, path: &Path) -> Result<()> {
        write_private(path, serde_json::to_string_pretty(self)?.as_bytes())
    }

    /// Save, keeping what another Crumpet client wrote to the file meanwhile. `was`
    /// is the library as this client last read or wrote it: whatever the file now
    /// has that differs from it is the other client's doing, and is taken in (see
    /// [`Library::joined`]) before anything is written. Afterwards this library and
    /// `was` are both what the file holds. Says whether something was taken in, for
    /// a client that shows the library to show it again.
    ///
    /// The two clients take turns through a lock on a file beside the library, so
    /// that neither reads while the other is between its reading and its writing.
    /// Where the lock cannot be had (a folder that keeps no locks), the save goes
    /// ahead without it, as it always did.
    pub fn save_beside(&mut self, path: &Path, was: &mut Library) -> Result<bool> {
        let _turn = crate::turn::Turn::wait(path);
        let took_in = self.take_in(path, was);
        self.save(path)?;
        *was = self.clone();
        Ok(took_in)
    }

    /// Without saving: what another client wrote to the file since `was`, taken in.
    /// Says whether there was anything. A file that is gone or cannot be read
    /// changes nothing: it is not another client's word that the library is empty.
    pub fn take_in(&mut self, path: &Path, was: &mut Library) -> bool {
        let text = std::fs::read(path).unwrap_or_default();
        let Ok(mut theirs) = serde_json::from_slice::<Library>(&text) else {
            return false;
        };
        theirs.settle();
        // A client from before there was itch.io here knows of no account there and drops it.
        // That is not the person signing out, for which `null` is written.
        let said: HashMap<String, serde::de::IgnoredAny> = serde_json::from_slice(&text).unwrap_or_default();
        if !said.contains_key("itch") {
            theirs.itch = was.itch.clone();
        }
        // A client from before a mark said what is for adults (0.14) drops that from every mark
        // it writes. It is no word that one is not: of an app that is no longer installed,
        // nothing else says it is.
        for mark in &mut theirs.favourites {
            mark.adult |= was.favourites.iter().any(|before| before.adult && before.id == mark.id);
        }
        if theirs == *was {
            return false;
        }
        *self = Library::joined(was, self, &theirs);
        *was = theirs;
        true
    }

    /// Two clients started from `was`; one now has `mine`, the other wrote `theirs`.
    /// What each changed is kept: an app either installed is there, one either
    /// removed is gone, and so for favourites, torrents and the rest. Where both
    /// changed the same thing, `mine` stands (it is the later word), except that an
    /// app changed by one and removed by the other stays, since the change says it
    /// is on the device, and that time played is never less than either says.
    pub fn joined(was: &Library, mine: &Library, theirs: &Library) -> Library {
        fn one<T: Clone + PartialEq>(was: &T, mine: &T, theirs: &T) -> T {
            if mine == was {
                theirs.clone()
            } else {
                mine.clone()
            }
        }
        fn list<T: Clone + PartialEq>(
            was: &[T],
            mine: &[T],
            theirs: &[T],
            key: impl Fn(&T) -> String,
            both: impl Fn(&mut T, &T),
        ) -> Vec<T> {
            // Only one of the two touched this list: it is that one's, order and all.
            if mine == was {
                return theirs.to_vec();
            }
            if theirs == was {
                return mine.to_vec();
            }
            let find = |among: &[T], wanted: &str| among.iter().find(|one| key(one) == wanted).cloned();
            // Theirs that neither had come first, as a new entry does in either
            // client; then mine, in my order.
            let mut joined: Vec<T> = Vec::new();
            for their in theirs {
                let name = key(their);
                if find(mine, &name).is_some() {
                    continue;
                }
                match find(was, &name) {
                    // I removed it. They changed it meanwhile: it stays.
                    Some(before) if before == *their => {}
                    _ => joined.push(their.clone()),
                }
            }
            for my in mine {
                let name = key(my);
                match (find(was, &name), find(theirs, &name)) {
                    (Some(before), Some(their)) if *my == before => joined.push(their),
                    (Some(before), Some(their)) if their != before => {
                        let mut kept = my.clone();
                        both(&mut kept, &their);
                        joined.push(kept);
                    }
                    // They removed it, and I had not touched it.
                    (Some(before), None) if *my == before => {}
                    (None, Some(their)) if *my != their => {
                        let mut kept = my.clone();
                        both(&mut kept, &their);
                        joined.push(kept);
                    }
                    _ => joined.push(my.clone()),
                }
            }
            joined
        }
        let mut joined = Library {
            accepted: list(&was.accepted, &mine.accepted, &theirs.accepted, |a| format!("{a:?}"), |_, _| {}),
            sign_ins: one(&was.sign_ins, &mine.sign_ins, &theirs.sign_ins),
            steam: one(&was.steam, &mine.steam, &theirs.steam),
            gog: one(&was.gog, &mine.gog, &theirs.gog),
            epic: one(&was.epic, &mine.epic, &theirs.epic),
            itch: one(&was.itch, &mine.itch, &theirs.itch),
            amazon: one(&was.amazon, &mine.amazon, &theirs.amazon),
            library: list(
                &was.library,
                &mine.library,
                &theirs.library,
                |app| app.id.to_ascii_lowercase(),
                |kept, their| {
                    kept.played = kept.played.max(their.played);
                    kept.last_played = kept.last_played.max(their.last_played);
                },
            ),
            favourites: list(&was.favourites, &mine.favourites, &theirs.favourites, |f| f.id.clone(), |_, _| {}),
            synced: list(&was.synced, &mine.synced, &theirs.synced, |id| id.clone(), |_, _| {}),
            torrents: list(&was.torrents, &mine.torrents, &theirs.torrents, |t| t.hash.clone(), |_, _| {}),
        };
        // What was put into an app either removed went with it (see `remove`).
        let there: Vec<String> = joined.library.iter().map(|app| app.id.to_ascii_lowercase()).collect();
        joined.library.retain(|app| app.inside.is_empty() || there.contains(&app.inside.to_ascii_lowercase()));
        joined
    }

    /// Bilby became Crumpet Store, and Crumpet Store became Crumpet Market: the
    /// store's own entry in the library (and as a favourite, where someone made it
    /// one) goes by the one id ([`crate::model::ITSELF`]) and Crumpet Market's name.
    pub fn follow_moves(&mut self) {
        self.join_own();
        let own = |id: &str| id.eq_ignore_ascii_case(crate::model::ITSELF);
        let old_names = ["Bilby", "Crumpet Store", "Crumpet-Store", "Crumpet-Market"]; // (not shown)
        let (before, now) = ("AndrewGBest", "OnCrumpet"); // (not shown)
        for app in self.library.iter_mut().filter(|app| own(&app.id)) {
            if old_names.contains(&app.name.as_str()) {
                app.name = "Crumpet Market".to_string();
            }
            if app.author == before {
                app.author = now.to_string();
            }
        }
        for favourite in self.favourites.iter_mut().filter(|one| names_itself(&one.id)) {
            favourite.id = crate::model::ITSELF.to_string();
            favourite.name = "Crumpet Market".to_string();
            if favourite.author == before {
                favourite.author = now.to_string();
            }
        }
        // Longboard became Crumpet Browser, the same way. (Its maker's name follows
        // also where an earlier version moved the id and left the name behind.)
        let (was, is) = ("github:AndrewGBest/Longboard", format!("github:{}", crate::source::web::BROWSER));
        for app in self.library.iter_mut().filter(|app| app.id.eq_ignore_ascii_case(was)) {
            app.id = is.clone();
            if app.name == "Longboard" {
                app.name = "Crumpet Browser".to_string();
            }
        }
        for favourite in self.favourites.iter_mut().filter(|one| one.id.eq_ignore_ascii_case(was)) {
            favourite.id = is.clone();
            favourite.name = "Crumpet Browser".to_string();
        }
        let browser = |id: &str, author: &str| id.eq_ignore_ascii_case(&is) && author == before;
        for app in self.library.iter_mut().filter(|app| browser(&app.id, &app.author)) {
            app.author = now.to_string();
        }
        for favourite in self.favourites.iter_mut().filter(|one| browser(&one.id, &one.author)) {
            favourite.author = now.to_string();
        }
        self.favourites_once();
    }

    /// The store's own entries, one for each name an earlier version recorded it by,
    /// become one. An update asked for as Crumpet-Store was recorded as
    /// Crumpet-Market, beside the entry there was. Of two files the store placed, the
    /// one recorded under the newest name is the newest: the other entry's version is
    /// whatever was running, which says nothing of the file it names.
    fn join_own(&mut self) {
        let itself = crate::model::ITSELF;
        let Some(first) = self.library.iter().position(|app| names_itself(&app.id)) else { return };
        let (mut own, rest): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.library).into_iter().partition(|app| names_itself(&app.id));
        self.library = rest;
        let newest_name = |app: &InstalledApp| app.id.eq_ignore_ascii_case(crate::model::ITSELF_AS_MARKET);
        // (Sorted stably: among equals the first, which was recorded last, stays first.)
        own.sort_by_key(|app| (!app.placed(), !newest_name(app)));
        let mut own = own.into_iter();
        if let Some(mut kept) = own.next() {
            own.for_each(|other| kept.take_over(other));
            kept.id = itself.to_string();
            self.library.insert(first, kept);
        }
    }

    /// The project `from` answered as `to`: it was renamed, or moved to another
    /// owner, where it is published. Its entry and its place among the favourites
    /// follow it, and where an update was already recorded under the new name, the
    /// two become one. Only on the sites that send a request for the old name on to
    /// the new one; an app of a project that publishes several gets its own id the same
    /// way (see `Catalog::details_for`); the store itself stays under its own id (see `join_own`). Says
    /// whether anything changed. Who published it is kept as it was seen
    /// ([`crate::guard`]), so a change of hands is still asked about.
    pub fn follow_rename(&mut self, from: &AppId, to: &AppId) -> bool {
        let (old, new) = (from.to_string(), to.to_string());
        if !from.source.is_forge() || from.source != to.source || same_app(&old, &new) || names_itself(&new) {
            return false;
        }
        let parts = |id: &AppId| {
            let (owner, name) = id.project().rsplit_once('/').unwrap_or(("", id.project()));
            (owner.to_string(), name.to_string())
        };
        let ((old_owner, old_name), (new_owner, new_name)) = (parts(from), parts(to));
        let rename = |name: &mut String, author: &mut String| {
            if name.eq_ignore_ascii_case(&old_name) && old_name != new_name {
                *name = new_name.clone();
            }
            if author.eq_ignore_ascii_case(&old_owner) {
                *author = new_owner.clone();
            }
        };
        let mut changed = false;
        if let Some(at) = self.library.iter().position(|app| app.id.eq_ignore_ascii_case(&old)) {
            let mut moved = self.library.remove(at);
            moved.id = new.clone();
            rename(&mut moved.name, &mut moved.author);
            // Installed before the owner was kept as who published it: the old one is
            // known here for the last time.
            if !old_owner.is_empty() && !old_owner.eq_ignore_ascii_case(&new_owner) {
                let seen = moved.seen.get_or_insert_with(Default::default);
                if seen.publisher.is_empty() {
                    seen.publisher = old_owner.clone();
                }
            }
            match self.library.iter_mut().find(|app| app.id.eq_ignore_ascii_case(&new)) {
                Some(have) => {
                    let better = match (moved.placed(), have.placed()) {
                        (true, false) => true,
                        (false, true) => false,
                        _ => crate::version::is_newer(&moved.version, &have.version),
                    };
                    if better {
                        std::mem::swap(have, &mut moved);
                    }
                    have.take_over(moved);
                }
                None => self.library.insert(at, moved),
            }
            changed = true;
        }
        for favourite in self.favourites.iter_mut().filter(|one| one.id.eq_ignore_ascii_case(&old)) {
            favourite.id = new.clone();
            rename(&mut favourite.name, &mut favourite.author);
            changed = true;
        }
        self.favourites_once();
        changed
    }

    /// Each favourite once, the first of any that turn out to be the same app.
    fn favourites_once(&mut self) {
        let mut kept: Vec<Favourite> = Vec::new();
        for favourite in std::mem::take(&mut self.favourites) {
            if !kept.iter().any(|one| same_app(&one.id, &favourite.id)) {
                kept.push(favourite);
            }
        }
        self.favourites = kept;
    }

    /// Files left behind have been dealt with: they are not looked for again.
    pub fn forget_left_behind(&mut self, done: &[String]) {
        for app in &mut self.library {
            app.left_behind.retain(|left| !done.contains(left));
        }
    }

    /// An app's entry. Ids are compared without regard to capitals: the sources do
    /// not tell `owner/App` from `owner/app`, and an app must not be in the library
    /// twice because two places spelt it differently.
    pub fn installed(&self, id: &str) -> Option<&InstalledApp> {
        self.library.iter().find(|a| same_app(&a.id, id))
    }

    /// An app's entry as [`installed`](Self::installed) finds it, or, for one of the apps
    /// that a project publishes, the entry it has under the project's own id from before
    /// each had one, where its version says that it is that app. For a list, where nothing
    /// is asked of a store; `Catalog::details_here` finds the rest.
    pub fn installed_as(&self, id: &AppId) -> Option<&InstalledApp> {
        self.installed(&id.to_string()).or_else(|| {
            let word = id.program()?;
            let entry = self.installed(&id.of_whole_project().to_string())?;
            crate::version::label(&entry.version).eq_ignore_ascii_case(word).then_some(entry)
        })
    }

    /// What is here of the project that `id` is of, each with its version: `id` itself,
    /// and where the project publishes several apps, any other of them.
    pub fn of_project(&self, id: &AppId) -> Vec<(AppId, String)> {
        let ids = self.library.iter().filter_map(|app| Some((AppId::parse(&app.id)?, app.version.clone())));
        ids.filter(|(known, _)| known.of_whole_project().same(&id.of_whole_project())).collect()
    }

    /// Say whether an app is updated with nobody asked (`None`: as the setting says).
    pub fn set_auto_update(&mut self, id: &str, auto: Option<bool>) -> bool {
        match self.library.iter_mut().find(|app| same_app(&app.id, id)) {
            Some(app) => {
                app.auto_update = auto;
                true
            }
            None => false,
        }
    }

    pub fn record_install(&mut self, mut app: InstalledApp) {
        // A newer version of something that was here is the same thing to whoever
        // plays it: how long, and when last, stay.
        if let Some(before) = self.installed(&app.id) {
            app.played = app.played.max(before.played);
            app.last_played = app.last_played.max(before.last_played);
            // What an entry joined to this one left behind is still to be taken away.
            let left = before.left_behind.iter().filter(|left| Some(*left) != app.path.as_ref());
            let left: Vec<String> = left.cloned().collect();
            app.left_behind.extend(left);
            // A Windows program's version that this one took the place of, with the Windows
            // it ran in: that stays while the app does, and goes with it. So does an Android
            // app, which Teacake has.
            let kept_with_it = |path: &&String| starts_in_windows(path) || starts_in_android(path);
            let ran_in = before.path.as_ref().filter(|path| before.placed() && kept_with_it(path));
            app.left_behind.extend(ran_in.filter(|path| Some(*path) != app.path.as_ref()).cloned());
            app.left_behind.sort();
            app.left_behind.dedup();
        }
        self.library.retain(|a| !same_app(&a.id, &app.id));
        // (The store is kept under one id, whichever its page came back with.)
        if names_itself(&app.id) {
            app.id = crate::model::ITSELF.to_string();
        }
        // One Flatpak app is one entry's: this install took the other's place, whose
        // updates must not put it back, nor its removal take this one away.
        if !app.flatpak.is_empty() {
            for other in self.library.iter_mut().filter(|other| other.flatpak == app.flatpak) {
                other.flatpak.clear();
            }
        }
        // Nor is one Android app two entries': the same app from another source (the same
        // people signed both) is this one from here on, and the other's updates, which count
        // differently, would go over it.
        if let Some(run) = app.path.clone().filter(|path| starts_in_android(path)) {
            for other in self.library.iter().filter(|other| other.path.as_ref() == Some(&run)) {
                app.played = app.played.saturating_add(other.played);
                app.last_played = app.last_played.max(other.last_played);
                app.left_behind.extend(other.left_behind.iter().filter(|left| **left != run).cloned());
            }
            self.library.retain(|other| other.path.as_ref() != Some(&run));
        }
        self.library.insert(0, app);
    }

    /// Something in the library was started from the store, or has run `seconds`
    /// more since: when it was last started and how long it has run are kept.
    /// Says whether it is in the library.
    pub fn note_played(&mut self, id: &str, seconds: u64, now: u64) -> bool {
        let Some(entry) = self.library.iter_mut().find(|a| same_app(&a.id, id)) else { return false };
        entry.played = entry.played.saturating_add(seconds);
        entry.last_played = entry.last_played.max(now);
        true
    }

    /// Forget an app. Returns the entry so the caller can delete a store-managed file.
    pub fn remove(&mut self, id: &str) -> Option<InstalledApp> {
        let index = self.library.iter().position(|a| same_app(&a.id, id))?;
        let removed = self.library.remove(index);
        // Still marked: that it is for adults is not forgotten with the entry.
        for favourite in self.favourites.iter_mut().filter(|marked| removed.adult && same_app(&marked.id, id)) {
            favourite.adult = true;
        }
        // What was put into it went with it: no longer in the library either.
        self.library.retain(|a| a.inside.is_empty() || !a.inside.eq_ignore_ascii_case(id));
        Some(removed)
    }

    /// One entry per app. A library written by an earlier version could hold the same
    /// app twice, under two spellings of its id (the store itself, after updating):
    /// the copy the store placed is the one kept, else the first.
    pub fn merge_duplicates(&mut self) {
        let mut kept: Vec<InstalledApp> = Vec::new();
        for app in std::mem::take(&mut self.library) {
            match kept.iter_mut().find(|k| k.id.eq_ignore_ascii_case(&app.id)) {
                Some(have) => {
                    let placed = |a: &InstalledApp| a.store_managed && a.path.is_some();
                    if placed(&app) && !placed(have) {
                        *have = app;
                    }
                }
                None => kept.push(app),
            }
        }
        self.library = kept;
    }

    pub fn is_favourite(&self, id: &str) -> bool {
        self.favourites.iter().any(|f| same_app(&f.id, id))
    }

    /// Mark or unmark an app. Returns whether it is a favourite afterwards.
    pub fn toggle_favourite(&mut self, favourite: Favourite) -> bool {
        if self.is_favourite(&favourite.id) {
            self.favourites.retain(|f| !same_app(&f.id, &favourite.id));
            return false;
        }
        self.favourites.insert(0, favourite);
        true
    }

    /// Stop announcing `version` of a library app. Returns false if it is not installed.
    /// Stay at the version of an app that is installed, or stop doing so. Says
    /// whether the app is in the library.
    pub fn hold(&mut self, id: &str, held: bool) -> bool {
        match self.library.iter_mut().find(|app| same_app(&app.id, id)) {
            Some(app) => {
                app.held = held;
                true
            }
            None => false,
        }
    }

    pub fn skip_version(&mut self, id: &str, version: &str) -> bool {
        match self.library.iter_mut().find(|a| same_app(&a.id, id)) {
            Some(app) => {
                app.skipped_version = version.to_string();
                true
            }
            None => false,
        }
    }

    pub fn backup(&self) -> Backup {
        let mut library = self.library.clone();
        library.iter_mut().for_each(InstalledApp::forget_this_device);
        Backup { crumpet_backup: 1, library, favourites: self.favourites.clone() }
    }

    /// The backup as the text of a file.
    pub fn backup_json(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(&self.backup())?)
    }

    /// Merge a backup in. What is already here wins; returns `(apps, favourites)` added.
    pub fn restore(&mut self, text: &str) -> Result<(usize, usize)> {
        let backup: Backup = serde_json::from_str(text)?;
        if backup.crumpet_backup == 0 {
            return Err(crate::error::Error::Parse("this is not a Crumpet Market backup file".into()));
        }
        let ok = |id: &str| crate::model::AppId::parse(id).is_some_and(|i| crate::model::valid_key(i.source, &i.key));
        let (mut apps, mut favourites) = (0, 0);
        for mut app in backup.library {
            // A backup may have been written by anyone: whatever in it says where a
            // file is, or what to run, would be trusted as this device's own.
            app.forget_this_device();
            // Nor may it call a package by another program's name: that is what is read
            // when it is removed.
            app.name = named_as_its_package(&app.name, &app.id);
            if ok(&app.id) && self.installed(&app.id).is_none() {
                self.library.push(app);
                apps += 1;
            }
        }
        for favourite in backup.favourites {
            if ok(&favourite.id) && !self.is_favourite(&favourite.id) {
                // It came by a list: see `Favourite::brought`.
                let favourite = Favourite { brought: true, ..favourite };
                self.favourites.push(favourite);
                favourites += 1;
            }
        }
        Ok((apps, favourites))
    }
}

/// An app's name from a list somebody else may have written, with the package it stands
/// for behind it where the two have nothing in common: "Firefox (libreoffice)".
fn named_as_its_package(name: &str, id: &str) -> String {
    use crate::model::SourceKind as S;
    let Some(id) = AppId::parse(id) else { return name.to_string() };
    let by_package = matches!(
        id.source,
        S::Pacman
            | S::Apt
            | S::Dnf
            | S::Zypper
            | S::Apk
            | S::Aur
            | S::Flathub
            | S::Snap
            | S::OpenStore
            | S::Winget
            | S::Homebrew
            | S::Scoop
            | S::DebGet
            | S::Obtainium
    );
    let plain = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    let (whole, key): (String, String) = (plain(name), plain(&id.key));
    let word = |word: &str| word.len() > 2 && key.contains(&word.to_lowercase());
    let alike = (!whole.is_empty() && (key.contains(&whole) || whole.contains(&key)))
        || name.split(|c: char| !c.is_alphanumeric()).any(word);
    if by_package && !alike {
        format!("{name} ({})", id.key)
    } else {
        name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_from_elsewhere_names_no_package_to_remove() {
        let text = r#"{"crumpet_backup":1,"library":[
            {"id":"github:mozilla/firefox","name":"Firefox","version":"1","package":"apt:libreoffice","source":"x","inside":"y"},
            {"id":"apt:libreoffice","name":"Firefox","version":"1"},
            {"id":"apt:vlc","name":"VLC media player","version":"1"},
            {"id":"openstore:tool.somebody","name":"Signal","version":"1"},
            {"id":"flathub:org.mozilla.Thunderbird","name":"Thunderbird","version":"1"}]}"#;
        let mut library = Library::default();
        assert_eq!(library.restore(text).unwrap(), (5, 0));
        let first = &library.library[0];
        assert!(first.package.is_empty() && first.source.is_empty() && first.inside.is_empty());
        let names: Vec<&str> = library.library.iter().map(|app| app.name.as_str()).collect();
        assert_eq!(
            names,
            ["Firefox", "Firefox (libreoffice)", "VLC media player", "Signal (tool.somebody)", "Thunderbird"]
        );
    }

    /// A Windows program whose next version runs here by itself: the Windows it had is
    /// still known, to go when the app is removed.
    #[test]
    fn the_windows_a_program_ran_in_is_not_forgotten() {
        let mut library = Library::default();
        let at = |path: &str| InstalledApp { store_managed: true, path: Some(path.into()), ..app("github:a/b", "v1") };
        library.record_install(at("/apps/Windows/harbor/run"));
        library.record_install(at("/apps/Windows/harbor/run"));
        assert!(library.library[0].left_behind.is_empty());
        library.record_install(at("/apps/Harbor-2.AppImage"));
        library.record_install(at("/apps/Harbor-3.AppImage"));
        assert_eq!(library.library[0].left_behind, ["/apps/Windows/harbor/run"]);
    }

    /// The same of an Android app, which Teacake has with what was saved in it.
    #[test]
    fn an_android_app_that_a_linux_version_took_the_place_of_is_not_forgotten() {
        let mut library = Library::default();
        let at = |path: &str| InstalledApp { store_managed: true, path: Some(path.into()), ..app("github:a/b", "v1") };
        library.record_install(at("/apps/Android/org.example.mines/run"));
        library.record_install(at("/apps/Mines-2.AppImage"));
        library.record_install(at("/apps/Mines-3.AppImage"));
        assert_eq!(library.library[0].left_behind, ["/apps/Android/org.example.mines/run"]);
    }

    /// One Android app that two sources have is one thing on this computer: whichever was
    /// installed last has it.
    #[test]
    fn an_android_app_from_another_source_is_not_there_twice() {
        let mut library = Library::default();
        let run = "/apps/Android/org.example.mines/run";
        let at = |id: &str, path: &str, played: u64| InstalledApp {
            store_managed: true,
            path: Some(path.into()),
            played,
            ..app(id, "v1")
        };
        library.record_install(at("repo:izzyondroid/org.example.mines", run, 60));
        library.record_install(at("github:c/d", "/apps/Android/org.example.other/run", 5));
        library.record_install(at("github:a/b", run, 0));
        let left: Vec<_> = library.library.iter().map(|app| (app.id.as_str(), app.played)).collect();
        assert_eq!(left, [("github:a/b", 60), ("github:c/d", 5)]);
        // (Any other file two entries name is theirs both: an earlier version could do that.)
        library.record_install(at("github:e/f", "/apps/lamp", 0));
        library.record_install(at("github:g/h", "/apps/lamp", 0));
        assert_eq!(library.library.len(), 4);
    }

    /// Two projects' files for the same Flatpak app: whichever was installed last has
    /// it, and the other can neither update over it nor take it away.
    #[test]
    fn one_flatpak_app_is_one_entrys() {
        let mut library = Library::default();
        let flatpak = |id: &str, name: &str| InstalledApp { flatpak: name.into(), ..app(id, "v1") };
        library.record_install(flatpak("github:a/one", "org.example.Harbor"));
        library.record_install(flatpak("github:b/other", "org.example.Other"));
        library.record_install(flatpak("github:c/fork", "org.example.Harbor"));
        let has = |id: &str| library.installed(id).unwrap().flatpak.clone();
        assert_eq!(has("github:a/one"), "");
        assert_eq!(
            (has("github:b/other").as_str(), has("github:c/fork").as_str()),
            ("org.example.Other", "org.example.Harbor")
        );
    }

    fn folder(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("crumpet-library-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn app(id: &str, version: &str) -> InstalledApp {
        serde_json::from_value(serde_json::json!({"id": id, "name": id, "version": version})).unwrap()
    }

    #[test]
    fn the_library_is_kept_whole_private_and_once_per_app() {
        let path = folder("kept").join("library.json");
        assert_eq!(Library::open(&path), (Library::default(), Opened::Fresh));
        let mut library = Library::default();
        library.record_install(app("github:a/b", "v1"));
        library.record_install(app("github:A/B", "v2"));
        library.sign_ins.github_token = "token".into();
        library.save(&path).unwrap();
        let (read, opened) = Library::open(&path);
        assert_eq!((read.library.len(), read.library[0].version.as_str(), opened), (1, "v2", Opened::Read));
        assert_eq!(read.sign_ins.github_token, "token");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // Nobody signed in: the file does not say so.
        Library::default().save(&path).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("sign_ins"));
    }

    #[test]
    fn a_file_cut_short_since_it_was_put_in_place_is_known() {
        let file = folder("whole").join("store.AppImage");
        std::fs::write(&file, b"all of the new store").unwrap();
        on_disk(&file);
        let mut entry = app("github:OnCrumpet/Crumpet-Store", "v9");
        // Nothing kept of it (an entry from before): taken as it is.
        entry.path = Some(file.display().to_string());
        assert!(entry.file_is_whole());
        entry.remember_file(&file);
        assert_eq!((entry.bytes, entry.sha256.len()), (20, 64));
        assert!(entry.file_is_whole());
        // The same length with other content, shorter, empty, gone.
        std::fs::write(&file, b"all of the old store").unwrap();
        assert!(!entry.file_is_whole());
        std::fs::write(&file, b"all of").unwrap();
        assert!(!entry.file_is_whole());
        std::fs::write(&file, b"").unwrap();
        assert!(!entry.file_is_whole());
        std::fs::remove_file(&file).unwrap();
        assert!(!entry.file_is_whole());
        // A backup for another device says nothing of this one's file.
        entry.forget_this_device();
        assert_eq!((entry.bytes, entry.sha256.as_str()), (0, ""));
    }

    /// One app has forgotten the sign-in to Amazon; another that is open still has it in memory.
    #[test]
    fn an_account_one_app_forgot_is_not_brought_back_by_another() {
        let had = Library { amazon: Some(Default::default()), ..Default::default() };
        let gone = Library::default();
        assert!(Library::joined(&had, &had, &gone).amazon.is_none(), "the other saves something");
        assert!(Library::joined(&had, &gone, &had).amazon.is_none(), "the one that forgot it does");
        let played = Library { library: vec![app("github:a/b", "v1")], ..had.clone() };
        assert!(Library::joined(&had, &played, &gone).amazon.is_none(), "after a change of its own");
    }

    #[test]
    fn two_clients_saving_keep_what_each_changed() {
        let path = folder("beside").join("library.json");
        let mut start = Library::default();
        for id in ["github:a/kept", "github:a/theirs-removed", "github:a/mine-removed", "github:a/both"] {
            start.record_install(app(id, "v1"));
        }
        start.save(&path).unwrap();
        // Two clients open it.
        let (mut mine, mut theirs) = (Library::open(&path).0, Library::open(&path).0);
        let (mut my_was, mut their_was) = (mine.clone(), theirs.clone());
        // The other one installs, removes, updates and plays, and saves.
        theirs.record_install(app("github:t/new", "v1"));
        theirs.remove("github:a/theirs-removed");
        theirs.record_install(app("github:a/both", "v2"));
        theirs.note_played("github:a/both", 90, 5);
        theirs.note_played("github:a/mine-removed", 60, 5);
        assert!(!theirs.save_beside(&path, &mut their_was).unwrap());
        // This one did other things meanwhile, and saves after.
        mine.record_install(app("github:m/new", "v1"));
        mine.remove("github:a/mine-removed");
        mine.hold("github:a/both", true);
        let favourite = serde_json::json!({"id": "github:m/fav", "name": "fav"});
        mine.toggle_favourite(serde_json::from_value(favourite).unwrap());
        assert!(mine.save_beside(&path, &mut my_was).unwrap());
        let ids: Vec<&str> = mine.library.iter().map(|app| app.id.as_str()).collect();
        // Theirs and mine are both there; what they removed is gone; what I removed
        // and they played meanwhile stays, since it was in use.
        assert_eq!(ids, ["github:t/new", "github:a/mine-removed", "github:m/new", "github:a/both", "github:a/kept"]);
        // Changed by both: mine stands, with the time they played.
        let both = mine.installed("github:a/both").unwrap();
        assert_eq!((both.version.as_str(), both.held, both.played), ("v1", true, 90));
        assert!(mine.is_favourite("github:m/fav"));
        // The file, this library and what it remembers of the file are one.
        assert_eq!((Library::open(&path).0, &my_was), (mine.clone(), &mine));
        // Nothing new in the file: nothing is taken in, and nothing I do is undone.
        mine.remove("github:a/kept");
        assert!(!mine.save_beside(&path, &mut my_was).unwrap());
        assert!(Library::open(&path).0.installed("github:a/kept").is_none());
        // The other client, saving last with nothing of its own to say, takes mine in.
        assert!(theirs.save_beside(&path, &mut their_was).unwrap());
        assert_eq!(theirs, mine);
        // A file that is gone or damaged is nobody saying the library is empty.
        std::fs::write(&path, "[not a library").unwrap();
        assert!(!mine.take_in(&path, &mut my_was));
        assert!(mine.installed("github:m/new").is_some());
    }

    #[test]
    fn a_sign_in_to_itch_is_shared_and_no_older_client_undoes_it() {
        let path = folder("itch-shared").join("library.json");
        Library::default().save(&path).unwrap();
        let (mut mine, mut theirs) = (Library::open(&path).0, Library::open(&path).0);
        let (mut my_was, mut their_was) = (mine.clone(), theirs.clone());
        let ada = Some(crate::account::ItchAccount { name: "Ada".into(), owned: Vec::new() });
        theirs.itch = ada.clone();
        theirs.save_beside(&path, &mut their_was).unwrap();
        assert!(mine.take_in(&path, &mut my_was));
        assert_eq!(mine.itch, ada, "signed in to in the other");
        // One from before there was itch.io leaves it out of what it writes.
        let mut old: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        old.as_object_mut().unwrap().remove("itch");
        std::fs::write(&path, old.to_string()).unwrap();
        mine.record_install(app("github:t/new", "v1"));
        mine.save_beside(&path, &mut my_was).unwrap();
        assert_eq!((&mine.itch, &Library::open(&path).0.itch), (&ada, &ada));
        // And signing out in one that knows it is signing out in all.
        assert!(theirs.take_in(&path, &mut their_was));
        theirs.itch = None;
        theirs.save_beside(&path, &mut their_was).unwrap();
        assert!(mine.take_in(&path, &mut my_was));
        assert_eq!(mine.itch, None);
    }

    #[test]
    fn a_damaged_library_is_set_aside_and_what_moved_home_follows() {
        let path = folder("damaged").join("library.json");
        std::fs::write(&path, "[not a library").unwrap();
        let (library, opened) = Library::open(&path);
        assert_eq!(library, Library::default());
        let Opened::SetAside(aside) = opened else { panic!("{opened:?}") };
        assert_eq!(std::fs::read_to_string(aside).unwrap(), "[not a library");

        let was = r#"{"library":[{"id":"github:andrewgbest/longboard","name":"Longboard","version":"v0.3.46"},
            {"id":"github:AndrewGBest/Bilby","name":"Bilby","version":"v0.5.2"}]}"#;
        // (And as 0.9 named it, once Bilby was Crumpet Store.)
        std::fs::write(&path, was).unwrap();
        let ids: Vec<(String, String)> =
            Library::open(&path).0.library.into_iter().map(|app| (app.id, app.name)).collect();
        assert!(ids.contains(&("github:OnCrumpet/Crumpet-Browser".into(), "Crumpet Browser".into())), "{ids:?}");
        assert!(ids.contains(&("github:OnCrumpet/Crumpet-Store".into(), "Crumpet Market".into())), "{ids:?}");
        let was = r#"{"library":[{"id":"github:OnCrumpet/Crumpet-Store","name":"Crumpet Store","version":"v0.9.0"}]}"#; // (not shown)
        std::fs::write(&path, was).unwrap();
        assert_eq!(Library::open(&path).0.library[0].name, "Crumpet Market");
    }

    /// What the released versions wrote, updating themselves after the repository was
    /// renamed (seen on a Kinoite TV with 0.9.0 and 0.10.1): one entry, the file it
    /// names the new one, the old one left behind, the person's choices kept.
    #[test]
    fn the_stores_two_entries_become_one() {
        let placed = r#"{"library":[
            {"id":"github:OnCrumpet/Crumpet-Market","name":"Crumpet-Store","author":"OnCrumpet","version":"v0.10.2","path":"/apps/market-0.10.2","store_managed":true},
            {"id":"github:a/b","name":"b","version":"v1"},
            {"id":"github:OnCrumpet/Crumpet-Store","name":"Crumpet-Store","author":"OnCrumpet","version":"v0.10.2","path":"/apps/store-0.9.0","store_managed":true,"held":true,"auto_update":true}]}"#; // (not shown)

        // In either order.
        for turned in [false, true] {
            let mut library: Library = serde_json::from_str(placed).unwrap();
            if turned {
                library.library.reverse();
            }
            library.settle();
            assert_eq!(library.library.len(), 2);
            let own = library.installed("github:oncrumpet/crumpet-market").unwrap().clone();
            assert_eq!((own.id.as_str(), own.name.as_str()), (crate::model::ITSELF, "Crumpet Market"));
            assert_eq!((own.path.as_deref(), own.version.as_str()), (Some("/apps/market-0.10.2"), "v0.10.2"));
            assert_eq!(own.left_behind, ["/apps/store-0.9.0"]);
            assert!(own.held && own.auto_update == Some(true));
            let once = library.clone();
            library.settle();
            assert_eq!(library, once, "settled once is settled");
            // The next update, under either name, stays one entry and forgets nothing
            // that is still to be taken away.
            let mut next = app(crate::model::ITSELF_AS_MARKET, "v0.10.4");
            next.path = Some("/apps/market-0.10.4".into());
            library.record_install(next);
            assert_eq!(library.library.len(), 2);
            assert_eq!(library.library[0].id, crate::model::ITSELF);
            assert_eq!(library.library[0].left_behind, ["/apps/store-0.9.0"]);
        }
        // The copy the person started from their own folder is theirs: not left behind.
        let theirs = r#"{"library":[
            {"id":"github:OnCrumpet/Crumpet-Store","name":"Crumpet Market","author":"This store","version":"v0.10.1","path":"/home/me/market-0.10.1"},
            {"id":"github:OnCrumpet/Crumpet-Market","name":"Crumpet Market","version":"v0.10.2","path":"/apps/market-0.10.2","store_managed":true}],
            "favourites":[{"id":"github:OnCrumpet/Crumpet-Market","name":"Crumpet-Market"},
            {"id":"github:OnCrumpet/Crumpet-Store","name":"Crumpet-Store"},
            {"id":"github:OnCrumpet/Crumpet-Browser","name":"Crumpet Browser","author":"AndrewGBest"}]}"#; // (not shown)
        let mut library: Library = serde_json::from_str(theirs).unwrap();
        library.settle();
        assert_eq!(library.library.len(), 1);
        assert_eq!(library.library[0].path.as_deref(), Some("/apps/market-0.10.2"));
        assert!(library.library[0].left_behind.is_empty());
        let favourites: Vec<_> = library.favourites.iter().map(|f| (f.name.as_str(), f.author.as_str())).collect();
        assert_eq!(favourites, [("Crumpet Market", ""), ("Crumpet Browser", "OnCrumpet")]);
    }

    #[test]
    fn an_older_client_does_not_take_from_a_mark_that_it_is_for_adults() {
        let path = folder("adult-mark").join("library.json");
        let mark = |id: &str, adult: bool| {
            let mut mark = serde_json::json!({ "id": id, "name": "Tidewater" });
            if adult {
                mark["adult"] = true.into();
            }
            mark
        };
        let write = |marks: &[serde_json::Value]| {
            std::fs::write(&path, serde_json::json!({ "favourites": marks }).to_string()).unwrap();
        };
        write(&[mark("amazon:tide-1", true)]);
        let mut mine = Library::open(&path).0;
        let mut was = mine.clone();
        // The older one marks something else, and writes what it knows of this one.
        write(&[mark("github:a/b", false), mark("amazon:tide-1", false)]);
        assert!(mine.take_in(&path, &mut was));
        let adult = |library: &Library| -> Vec<(String, bool)> {
            library.favourites.iter().map(|mark| (mark.id.clone(), mark.adult)).collect()
        };
        let both = [("github:a/b".to_string(), false), ("amazon:tide-1".to_string(), true)];
        assert_eq!(adult(&mine), both);
        // Saved, it is in the file again, also where this client changed its marks meanwhile.
        write(&[mark("github:a/b", false), mark("amazon:tide-1", false)]);
        mine.favourites[0].summary = "Changed here".into();
        mine.save_beside(&path, &mut was).unwrap();
        assert_eq!(adult(&Library::open(&path).0), both);
        // Unmarked there, it is unmarked here.
        write(&[mark("github:a/b", false)]);
        assert!(mine.take_in(&path, &mut was));
        assert_eq!(adult(&mine), both[..1]);
    }

    #[test]
    fn a_file_an_earlier_version_wrote_is_worth_saving_again_once() {
        let path = folder("unsettled").join("library.json");
        assert!(!Library::unsettled(&path), "there is none");
        std::fs::write(&path, r#"{"library":[{"id":"github:OnCrumpet/Crumpet-Market","name":"b","version":"v1"}]}"#)
            .unwrap(); // (not shown)
        assert!(Library::unsettled(&path));
        Library::open(&path).0.save(&path).unwrap();
        assert!(!Library::unsettled(&path));
        std::fs::write(&path, "[not a library").unwrap();
        assert!(!Library::unsettled(&path), "nothing is known of it");
        // A key an earlier version wrote down is a reason too, once.
        let kept = r#"{"torrents":[{"hash":"","file":"http://nas:9117/dl/x/?jackett_apikey=SECRET&path=a"}]}"#;
        std::fs::write(&path, kept).unwrap();
        assert!(Library::unsettled(&path));
        Library::open(&path).0.save(&path).unwrap();
        assert!(!Library::unsettled(&path));
        assert!(!std::fs::read_to_string(&path).unwrap().contains("SECRET"));
    }

    #[test]
    fn an_entry_follows_its_project_to_its_new_name() {
        let id = |text: &str| AppId::parse(text).unwrap();
        let (old, new) = (id("github:ann/lamp"), id("github:lamp-org/Lantern"));
        let entry = |id: &str, version: &str, path: &str| {
            let mut entry = app(id, version);
            (entry.path, entry.store_managed) = (Some(path.to_string()), true);
            entry
        };
        let mut library = Library::default();
        let mut lamp = entry("github:ann/lamp", "v1", "/apps/lamp-1");
        (lamp.name, lamp.author, lamp.held) = ("lamp".into(), "ann".into(), true);
        lamp.seen = Some(crate::guard::Seen { publisher: "ann".into(), ..Default::default() });
        library.library = vec![app("github:c/d", "v1"), lamp];
        library.favourites = vec![Favourite {
            id: "github:ann/lamp".into(),
            name: "My lamp".into(),
            author: "ann".into(),
            summary: String::new(),
            brought: false,
            adult: false,
        }];
        let before = library.clone();
        assert!(library.follow_rename(&old, &new));
        let moved = &library.library[1];
        assert_eq!((moved.id.as_str(), moved.name.as_str()), ("github:lamp-org/Lantern", "Lantern"));
        assert_eq!((moved.author.as_str(), moved.held), ("lamp-org", true));
        // Who published it stays as it was seen: that it changed hands is asked about.
        assert_eq!(moved.seen.as_ref().unwrap().publisher, "ann");
        assert!(library.is_favourite("github:lamp-org/Lantern") && library.favourites[0].name == "My lamp");
        assert!(!library.follow_rename(&old, &new), "nothing is left under the old name");

        // One of its project's several apps now has an id of its own.
        let mut one =
            Library { library: vec![entry("github:ann/lamp", "desk-v1", "/apps/lamp")], ..Default::default() };
        one.library[0].name = "Lamp".into();
        assert!(one.follow_rename(&old, &id("github:ann/lamp#desk")));
        let moved = &one.library[0];
        assert_eq!((moved.id.as_str(), moved.name.as_str()), ("github:ann/lamp#desk", "Lamp"));
        // Until then a list knows it by its version, and never takes another app for it.
        let as_it_was =
            Library { library: vec![entry("github:Ann/lamp", "desk-v1", "/apps/lamp")], ..Default::default() };
        let here = |key: &str| as_it_was.installed_as(&id(key)).is_some();
        assert!(here("github:ann/lamp#desk") && here("github:ann/lamp"));
        assert!(!here("github:ann/lamp#cli") && !here("github:ann/lamps#desk") && !one.installed_as(&old).is_some());
        for project in ["github:ann/lamp", "github:ann/lamp#cli"] {
            assert_eq!(one.of_project(&id(project)), [(id("github:ann/lamp#desk"), "desk-v1".to_string())]);
        }
        assert_eq!(one.of_project(&id("github:ann/lamps")), []);

        // One installed before that was kept: its owner until now is put down as it moves,
        // and only where the owner is another.
        for seen in [None, Some(crate::guard::Seen::default())] {
            let mut early = before.clone();
            early.library[1].seen = seen.clone();
            assert!(early.follow_rename(&old, &new));
            assert_eq!(early.library[1].seen.as_ref().unwrap().publisher, "ann");
            let now = crate::guard::now(&AppSummary::new(new.clone(), "Lantern"), None);
            let said = crate::guard::changes(new.source, early.library[1].seen.as_ref().unwrap(), &now);
            assert_eq!(said, ["Its publisher is now listed as lamp-org. It was ann when you installed it."]);
            let mut early = before.clone();
            early.library[1].seen = seen.clone();
            assert!(early.follow_rename(&old, &id("github:ann/lantern")));
            assert_eq!(early.library[1].seen, seen, "the same owner, under a new name");
        }

        // An earlier version recorded the update beside it: one entry, the newer file.
        for turned in [false, true] {
            let mut both = before.clone();
            both.library.push(entry("github:lamp-org/lantern", "v2", "/apps/lantern-2"));
            if turned {
                both.library.reverse();
            }
            assert!(both.follow_rename(&old, &new));
            assert_eq!(both.library.len(), 2);
            let one = both.installed("github:lamp-org/Lantern").unwrap();
            assert_eq!((one.version.as_str(), one.path.as_deref()), ("v2", Some("/apps/lantern-2")));
            assert_eq!(one.left_behind, ["/apps/lamp-1"]);
            assert!(one.held && one.seen.is_some());
        }

        // Not between sources, not for a difference of capitals, never the store.
        let mut library = before.clone();
        assert!(!library.follow_rename(&old, &id("codeberg:lamp-org/Lantern")));
        assert!(!library.follow_rename(&old, &id("github:Ann/Lamp")));
        assert!(!library.follow_rename(&old, &id(crate::model::ITSELF)));
        assert_eq!(library, before);
    }

    /// The Market keeps its settings under `market`, where the Store kept them under
    /// `store`: moved once, and never over a folder the Market made already.
    #[test]
    fn a_clients_settings_move_with_its_new_name() {
        let config = std::env::temp_dir().join(format!("crumpet-client-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&config);
        std::fs::create_dir_all(config.join("store")).unwrap();
        std::fs::write(config.join("store").join("settings.json"), "{}").unwrap();
        assert!(Files::move_client(&config, "store", "market"));
        assert!(config.join("market").join("settings.json").is_file() && !config.join("store").exists());
        // Once only: with both there, nothing moves.
        std::fs::create_dir_all(config.join("store")).unwrap();
        std::fs::write(config.join("store").join("settings.json"), "{\"old\":1}").unwrap();
        assert!(!Files::move_client(&config, "store", "market"));
        assert_eq!(std::fs::read_to_string(config.join("market").join("settings.json")).unwrap(), "{}");
        let _ = std::fs::remove_dir_all(&config);
    }
}
