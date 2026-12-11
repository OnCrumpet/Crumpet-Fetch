//! The person's library, shared by every Crumpet client on the device: the apps they
//! got through one (and where each is), and the apps they marked to come back to. Kept
//! apart from any one client's settings, so that the accounts and installing layers
//! can use it without the settings of a store.

use crate::error::Result;
use crate::model::AppSummary;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// An app obtained through the store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
}

impl Favourite {
    pub fn of(app: &AppSummary) -> Favourite {
        Favourite {
            id: app.id.to_string(),
            name: app.name.clone(),
            author: app.author.clone(),
            summary: app.summary.clone(),
            brought: false,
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
        self.seen = None;
        // Nor does a list from elsewhere decide what updates here with nobody asked:
        // that is said on this device, by its person. (What was kept at its version
        // stays kept: that only ever holds an update back.)
        self.auto_update = None;
        // How long something was played here, and when, is this device's own: a
        // list for another device says what is installed, not what was done.
        self.played = 0;
        self.last_played = 0;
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
        }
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

fn corrupt_path(path: &Path, now: u64) -> PathBuf {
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

    /// Bilby became Crumpet Store: the store's own entry in the library (and as a
    /// favourite, where someone made it one) goes by Crumpet Store's id and name.
    pub fn follow_moves(&mut self) {
        let old = crate::model::ITSELF_AS_BILBY;
        for app in self.library.iter_mut().filter(|app| app.id.eq_ignore_ascii_case(old)) {
            app.id = crate::model::ITSELF.to_string();
            if app.name == "Bilby" {
                app.name = "Crumpet Store".to_string();
            }
        }
        for favourite in self.favourites.iter_mut().filter(|one| one.id.eq_ignore_ascii_case(old)) {
            favourite.id = crate::model::ITSELF.to_string();
            favourite.name = "Crumpet Store".to_string();
        }
        // Longboard became Crumpet Browser, the same way.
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
    }

    /// An app's entry. Ids are compared without regard to capitals: the sources do
    /// not tell `owner/App` from `owner/app`, and an app must not be in the library
    /// twice because two places spelt it differently.
    pub fn installed(&self, id: &str) -> Option<&InstalledApp> {
        self.library.iter().find(|a| a.id.eq_ignore_ascii_case(id))
    }

    /// Say whether an app is updated with nobody asked (`None`: as the setting says).
    pub fn set_auto_update(&mut self, id: &str, auto: Option<bool>) -> bool {
        match self.library.iter_mut().find(|app| app.id.eq_ignore_ascii_case(id)) {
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
        }
        self.library.retain(|a| !a.id.eq_ignore_ascii_case(&app.id));
        self.library.insert(0, app);
    }

    /// Something in the library was started from the store, or has run `seconds`
    /// more since: when it was last started and how long it has run are kept.
    /// Says whether it is in the library.
    pub fn note_played(&mut self, id: &str, seconds: u64, now: u64) -> bool {
        let Some(entry) = self.library.iter_mut().find(|a| a.id.eq_ignore_ascii_case(id)) else { return false };
        entry.played = entry.played.saturating_add(seconds);
        entry.last_played = entry.last_played.max(now);
        true
    }

    /// Forget an app. Returns the entry so the caller can delete a store-managed file.
    pub fn remove(&mut self, id: &str) -> Option<InstalledApp> {
        let index = self.library.iter().position(|a| a.id.eq_ignore_ascii_case(id))?;
        let removed = self.library.remove(index);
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
        self.favourites.iter().any(|f| f.id == id)
    }

    /// Mark or unmark an app. Returns whether it is a favourite afterwards.
    pub fn toggle_favourite(&mut self, favourite: Favourite) -> bool {
        if self.is_favourite(&favourite.id) {
            self.favourites.retain(|f| f.id != favourite.id);
            return false;
        }
        self.favourites.insert(0, favourite);
        true
    }

    /// Stop announcing `version` of a library app. Returns false if it is not installed.
    /// Stay at the version of an app that is installed, or stop doing so. Says
    /// whether the app is in the library.
    pub fn hold(&mut self, id: &str, held: bool) -> bool {
        match self.library.iter_mut().find(|app| app.id.eq_ignore_ascii_case(id)) {
            Some(app) => {
                app.held = held;
                true
            }
            None => false,
        }
    }

    pub fn skip_version(&mut self, id: &str, version: &str) -> bool {
        match self.library.iter_mut().find(|a| a.id.eq_ignore_ascii_case(id)) {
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
            return Err(crate::error::Error::Parse("this is not a Crumpet Store backup file".into()));
        }
        let ok = |id: &str| crate::model::AppId::parse(id).is_some_and(|i| crate::model::valid_key(i.source, &i.key));
        let (mut apps, mut favourites) = (0, 0);
        for mut app in backup.library {
            // A backup may have been written by anyone: whatever in it says where a
            // file is, or what to run, would be trusted as this device's own.
            app.forget_this_device();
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_damaged_library_is_set_aside_and_what_moved_home_follows() {
        let path = folder("damaged").join("library.json");
        std::fs::write(&path, "[not a library").unwrap();
        let (library, opened) = Library::open(&path);
        assert_eq!(library, Library::default());
        let Opened::SetAside(aside) = opened else { panic!("{opened:?}") };
        assert_eq!(std::fs::read_to_string(aside).unwrap(), "[not a library");

        let was = r#"{"library":[{"id":"github:andrewgbest/longboard","name":"Longboard","version":"v0.3.46"},
            {"id":"github:AndrewGBest/Bilby","name":"Bilby","version":"v0.5.2"}]}"#;
        std::fs::write(&path, was).unwrap();
        let ids: Vec<(String, String)> =
            Library::open(&path).0.library.into_iter().map(|app| (app.id, app.name)).collect();
        assert!(ids.contains(&("github:OnCrumpet/Crumpet-Browser".into(), "Crumpet Browser".into())), "{ids:?}");
        assert!(ids.contains(&("github:OnCrumpet/Crumpet-Store".into(), "Crumpet Store".into())), "{ids:?}");
    }
}
