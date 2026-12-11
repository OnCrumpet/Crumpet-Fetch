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
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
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
    /// this client's settings file; opening it shares the library out (see
    /// `State::open`). Once: nothing happens where the settings file is there already.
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
